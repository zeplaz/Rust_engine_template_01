//! Bounded frame observations for opt-in simulation dumps.
//!
//! Wall intervals end at the hitch detector. Main stamps cover the current
//! First-to-Last interval. The remainder includes render synchronization and OS
//! time. Scope durations may overlap and are never subtracted from wall time.

use std::collections::VecDeque;
use std::time::Instant;

use serde::Serialize;

const WINDOW: usize = 300;
const RETAINED_WINDOWS: usize = 12;
const PRECEDING: usize = 30;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct FrameObservation {
    pub frame: u64,
    pub tick: Option<u64>,
    pub wall_ms: f32,
    pub main_ms: Option<f32>,
    pub outside_main_ms: Option<f32>,
    pub pre_egui_ms: Option<f32>,
    pub egui_ms: Option<f32>,
    pub post_egui_ms: Option<f32>,
    /// Sum of retained scope durations, which can overlap.
    pub scope_ms: f32,
    pub scope_labels: usize,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct PhaseTotal {
    pub samples: usize,
    pub total_ms: f64,
}

impl PhaseTotal {
    fn add(&mut self, value: Option<f32>) {
        if let Some(value) = value.filter(|v| v.is_finite() && *v >= 0.0) {
            self.samples += 1;
            self.total_ms += f64::from(value);
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FrameWindow {
    pub first_frame: u64,
    pub last_frame: u64,
    pub first_tick: Option<u64>,
    pub last_tick: Option<u64>,
    pub samples: usize,
    /// Frame IDs not represented by a valid sample within these boundaries.
    pub missing_frames: u64,
    pub wall_total_ms: f64,
    pub wall_mean_ms: f64,
    pub wall_p50_ms: f32,
    pub wall_p95_ms: f32,
    pub wall_p99_ms: f32,
    pub wall_max_ms: f32,
    pub main: PhaseTotal,
    pub outside_main: PhaseTotal,
    pub pre_egui: PhaseTotal,
    pub egui: PhaseTotal,
    pub post_egui: PhaseTotal,
    /// Non-additive scope coverage, retained separately from phase totals.
    pub scopes: PhaseTotal,
}

impl FrameWindow {
    fn from_samples(samples: &[FrameObservation]) -> Option<Self> {
        let first = samples.first()?;
        let last = samples.last()?;
        let mut wall: Vec<_> = samples.iter().map(|s| s.wall_ms).collect();
        wall.sort_unstable_by(f32::total_cmp);
        let quantile = |q: f32| wall[((wall.len() - 1) as f32 * q) as usize];
        let wall_total_ms = wall.iter().map(|v| f64::from(*v)).sum::<f64>();
        let mut result = Self {
            first_frame: first.frame,
            last_frame: last.frame,
            first_tick: first.tick,
            last_tick: last.tick,
            samples: samples.len(),
            missing_frames: last.frame.saturating_sub(first.frame).saturating_add(1).saturating_sub(samples.len() as u64),
            wall_total_ms,
            wall_mean_ms: wall_total_ms / samples.len() as f64,
            wall_p50_ms: quantile(0.50),
            wall_p95_ms: quantile(0.95),
            wall_p99_ms: quantile(0.99),
            wall_max_ms: *wall.last()?,
            main: PhaseTotal::default(),
            outside_main: PhaseTotal::default(),
            pre_egui: PhaseTotal::default(),
            egui: PhaseTotal::default(),
            post_egui: PhaseTotal::default(),
            scopes: PhaseTotal::default(),
        };
        for sample in samples {
            result.main.add(sample.main_ms);
            result.outside_main.add(sample.outside_main_ms);
            result.pre_egui.add(sample.pre_egui_ms);
            result.egui.add(sample.egui_ms);
            result.post_egui.add(sample.post_egui_ms);
            if sample.scope_labels > 0 {
                result.scopes.add(Some(sample.scope_ms));
            }
        }
        Some(result)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct StallHistory {
    pub preceding: Vec<FrameObservation>,
    pub stall: FrameObservation,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FramePerformanceSnapshot {
    pub accepted_samples: u64,
    pub rejected_samples: u64,
    pub completed_windows: u64,
    pub evicted_windows: u64,
    /// Most recent completed windows, oldest first.
    pub windows: Vec<FrameWindow>,
    /// Highest mean among completed windows.
    pub worst_window: Option<FrameWindow>,
    /// In-progress window, which can have fewer than 300 samples.
    pub current_window: Option<FrameWindow>,
    pub worst_stall: Option<StallHistory>,
}

#[derive(Debug)]
pub(super) struct FramePerformanceCapture {
    started: Instant,
    current: Vec<FrameObservation>,
    windows: VecDeque<FrameWindow>,
    worst_window: Option<FrameWindow>,
    preceding: VecDeque<FrameObservation>,
    worst_stall: Option<StallHistory>,
    accepted_samples: u64,
    rejected_samples: u64,
    completed_windows: u64,
}

impl FramePerformanceCapture {
    pub(super) fn new(started: Instant) -> Self {
        Self {
            started,
            current: Vec::with_capacity(WINDOW),
            windows: VecDeque::with_capacity(RETAINED_WINDOWS),
            worst_window: None,
            preceding: VecDeque::with_capacity(PRECEDING),
            worst_stall: None,
            accepted_samples: 0,
            rejected_samples: 0,
            completed_windows: 0,
        }
    }

    pub(super) fn warmed_up(&self, frame: u64, now: Instant) -> bool {
        frame > 120 && now.duration_since(self.started).as_secs_f32() >= 10.0
    }

    pub(super) fn push(&mut self, sample: FrameObservation) {
        if !sample.wall_ms.is_finite() || sample.wall_ms <= 0.0 {
            self.rejected_samples += 1;
            return;
        }
        self.accepted_samples += 1;
        if sample.wall_ms >= super::frame_hitch::STALL_MS
            && self
                .worst_stall
                .as_ref()
                .is_none_or(|s| sample.wall_ms > s.stall.wall_ms)
        {
            self.worst_stall = Some(StallHistory {
                preceding: self.preceding.iter().copied().collect(),
                stall: sample,
            });
        }
        if self.preceding.len() == PRECEDING {
            self.preceding.pop_front();
        }
        self.preceding.push_back(sample);
        self.current.push(sample);
        if self.current.len() == WINDOW {
            self.completed_windows += 1;
            let window = FrameWindow::from_samples(&self.current).unwrap();
            if self
                .worst_window
                .as_ref()
                .is_none_or(|w| window.wall_mean_ms > w.wall_mean_ms)
            {
                self.worst_window = Some(window.clone());
            }
            if self.windows.len() == RETAINED_WINDOWS {
                self.windows.pop_front();
            }
            self.windows.push_back(window);
            self.current.clear();
        }
    }

    pub(super) fn snapshot(&self) -> FramePerformanceSnapshot {
        FramePerformanceSnapshot {
            accepted_samples: self.accepted_samples,
            rejected_samples: self.rejected_samples,
            completed_windows: self.completed_windows,
            evicted_windows: self.completed_windows.saturating_sub(self.windows.len() as u64),
            windows: self.windows.iter().cloned().collect(),
            worst_window: self.worst_window.clone(),
            current_window: FrameWindow::from_samples(&self.current),
            worst_stall: self.worst_stall.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sample(frame: u64, wall_ms: f32) -> FrameObservation {
        FrameObservation {
            frame,
            tick: Some(frame / 2),
            wall_ms,
            main_ms: Some(wall_ms / 2.0),
            outside_main_ms: Some(wall_ms / 2.0),
            pre_egui_ms: None,
            egui_ms: None,
            post_egui_ms: None,
            scope_ms: 2.0,
            scope_labels: 1,
        }
    }

    #[test]
    fn warmup_requires_frames_and_time_and_empty_is_unavailable() {
        let now = Instant::now();
        let mut capture = FramePerformanceCapture::new(now);
        assert!(!capture.warmed_up(120, now + Duration::from_secs(10)));
        assert!(!capture.warmed_up(121, now + Duration::from_secs(9)));
        assert!(capture.warmed_up(121, now + Duration::from_secs(10)));
        capture.push(sample(1, 0.0));
        capture.push(sample(2, f32::NAN));
        let empty = capture.snapshot();
        assert_eq!(empty.rejected_samples, 2);
        assert!(empty.current_window.is_none());
        assert!(empty.worst_stall.is_none());
    }

    #[test]
    fn windows_wrap_and_preserve_worst_with_partial_and_reset() {
        let now = Instant::now();
        let mut capture = FramePerformanceCapture::new(now);
        for frame in 1..=(WINDOW * (RETAINED_WINDOWS + 2) + 1) {
            capture.push(sample(
                frame as u64,
                if frame <= WINDOW { 20.0 } else { 10.0 },
            ));
        }
        let snapshot = capture.snapshot();
        assert_eq!(snapshot.windows.len(), RETAINED_WINDOWS);
        assert_eq!(snapshot.completed_windows, (RETAINED_WINDOWS + 2) as u64);
        assert_eq!(snapshot.evicted_windows, 2);
        assert_eq!(snapshot.worst_window.unwrap().first_frame, 1);
        let partial = snapshot.current_window.unwrap();
        assert_eq!(partial.samples, 1);
        assert_eq!(partial.wall_p95_ms, 10.0);
        assert_eq!(partial.pre_egui.samples, 0);
        assert_eq!(partial.main.samples, 1);
        assert!(FramePerformanceCapture::new(now)
            .snapshot()
            .windows
            .is_empty());
    }

    #[test]
    fn invalid_samples_and_missing_frame_ids_are_explicit() {
        let mut capture = FramePerformanceCapture::new(Instant::now());
        capture.push(sample(10, 10.0));
        capture.push(sample(11, f32::NAN));
        let mut valid = sample(14, 20.0);
        valid.main_ms = Some(f32::NAN);
        capture.push(valid);
        let snapshot = capture.snapshot();
        assert_eq!((snapshot.accepted_samples, snapshot.rejected_samples), (2, 1));
        let window = snapshot.current_window.unwrap();
        assert_eq!((window.samples, window.missing_frames, window.main.samples), (2, 3, 1));
        assert_eq!(window.wall_total_ms, 30.0);
    }

    #[test]
    fn adjacent_stalls_keep_their_own_preceding_frames() {
        let mut capture = FramePerformanceCapture::new(Instant::now());
        for frame in 1..=40 {
            capture.push(sample(frame, 10.0));
        }
        capture.push(sample(41, 999.0));
        capture.push(sample(42, 1000.0));
        capture.push(sample(43, 1100.0));
        capture.push(sample(44, 1100.0));
        let history = capture.snapshot().worst_stall.unwrap();
        assert_eq!(history.stall.frame, 43);
        assert_eq!(history.preceding.len(), PRECEDING);
        assert_eq!(history.preceding.first().unwrap().frame, 13);
        assert_eq!(history.preceding.last().unwrap().frame, 42);
    }
}
