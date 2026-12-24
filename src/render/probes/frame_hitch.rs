//! Frame hitch / hang detector. Ships in release; per frame it costs one `Instant::now`, a few
//! compares and draining a fixed-size scope table — no allocation unless it logs.
//!
//! A frame is a **hitch** when its wall interval (end of `Last` to end of `Last`) exceeds
//! [`FrameHitchLog::threshold_ms`] (50 ms release, 500 ms debug, `HITCH_MS=<ms>` overrides), and a
//! **stall** when it exceeds [`STALL_MS`]. Hitches log at most one `WARN hitch` line per
//! [`LOG_COOLDOWN_SECS`] (later ones are counted into the next line); stalls always log.
//!
//! Each line carries frame #, dt, sim tick, main-schedule CPU vs time outside it (render sync,
//! present / swapchain wait, OS), and the costliest [`PerfScope`](crate::render::PerfScope) labels
//! of that frame. Grep `hitch` in a log to find them; the sim dump keeps the worst ones.

use std::time::Instant;

use bevy::prelude::*;

use crate::dev::perf_scope_frame_log::take_frame_scopes;
use crate::systems::sim_control::SimTick;

use super::frame_perf::FrameWallClock;
use super::frame_performance::{FrameObservation, FramePerformanceCapture, FrameStages};
pub use super::frame_performance::FramePerformanceSnapshot;

pub const HITCH_MS_RELEASE: f32 = 50.0;
/// Debug frames run ~10x slower than release; scale the bar so a hitch still means "much worse
/// than usual" rather than "every frame".
pub const HITCH_MS_DEBUG: f32 = 500.0;
pub const STALL_MS: f32 = 1000.0;
const LOG_COOLDOWN_SECS: f32 = 5.0;
pub const HITCH_TOP_SCOPES: usize = 4;

/// One flagged frame. `scopes` are the costliest `PerfScope` labels (empty label = unused slot).
#[derive(Clone, Copy, Debug, Default)]
pub struct HitchRecord {
    pub frame: u64,
    pub dt_ms: f32,
    /// First → Last of the main schedule this frame.
    pub main_ms: f32,
    /// `dt − main`: render-app sync, present / swapchain wait, OS / window events.
    pub outside_main_ms: f32,
    pub sim_tick: u64,
    pub scopes: [(&'static str, f32); HITCH_TOP_SCOPES],
    /// Sum of `scopes` ms (instrumented hotspots only).
    pub scoped_sum_ms: f32,
    /// `main − scoped_sum`: schedule time with no PerfScope (often the real stall body).
    pub unscoped_main_ms: f32,
    pub cpu_pre_egui_ms: f32,
    pub cpu_egui_ms: f32,
    pub cpu_post_egui_ms: f32,
    pub gpu_gap_ms: f32,
    /// Frame-boundary gap (Last → next First): present / GPU / OS.
    pub post_render_gap_ms: f32,
    /// Large schedule gaps that no scope owns (see stall_watch).
    pub unattributed_gap_ms: f32,
    pub update_ms: f32,
    pub before_world_repr_ms: f32,
}

/// PH-0: cumulative `PerfScope` ms across frames (label → (sum_ms, hits)).
#[derive(Resource, Debug, Default, Clone)]
pub struct ScopeMsAccum {
    pub totals: std::collections::BTreeMap<&'static str, (f64, u64)>,
}

impl ScopeMsAccum {
    pub fn add_frame(&mut self, scopes: &crate::dev::perf_scope_frame_log::FrameScopes) {
        for i in 0..scopes.len {
            let (label, ms) = scopes.entries[i];
            if label.is_empty() || !(ms.is_finite() && ms > 0.0) {
                continue;
            }
            let e = self.totals.entry(label).or_insert((0.0, 0));
            e.0 += ms as f64;
            e.1 = e.1.saturating_add(1);
        }
    }

    #[must_use]
    pub fn avg_ms(&self, label: &str) -> f32 {
        self.totals
            .get(label)
            .map(|(sum, n)| if *n > 0 { (*sum / *n as f64) as f32 } else { 0.0 })
            .unwrap_or(0.0)
    }
}

#[derive(Resource, Debug)]
pub struct FrameHitchLog {
    pub threshold_ms: f32,
    pub frame: u64,
    /// Wall interval of the frame that just ended (ms).
    pub last_frame_ms: f32,
    pub hitches: u64,
    pub stalls: u64,
    /// Set for the frame that just ended when it was a hitch; cleared otherwise.
    pub this_frame: Option<HitchRecord>,
    last_end: Option<Instant>,
    next_log_at: Option<Instant>,
    unreported: u32,
    unreported_worst_ms: f32,
    performance: Option<FramePerformanceCapture>,
}

impl Default for FrameHitchLog {
    fn default() -> Self {
        let default_ms = if cfg!(debug_assertions) {
            HITCH_MS_DEBUG
        } else {
            HITCH_MS_RELEASE
        };
        let threshold_ms = std::env::var("HITCH_MS")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| *v > 0.0)
            .unwrap_or(default_ms);
        Self {
            threshold_ms,
            frame: 0,
            last_frame_ms: 0.0,
            hitches: 0,
            stalls: 0,
            this_frame: None,
            last_end: None,
            next_log_at: None,
            unreported: 0,
            unreported_worst_ms: 0.0,
            performance: None,
        }
    }
}

impl FrameHitchLog {
    /// Snapshot of opt-in dump observations. Disabled captures are unavailable.
    #[must_use]
    pub fn performance_snapshot(&self) -> Option<FramePerformanceSnapshot> {
        self.performance.as_ref().map(FramePerformanceCapture::snapshot)
    }
}

/// Independent A/B switch for window aggregation; the existing hitch detector,
/// sample_frame_time and dump stay enabled in both runs. Read once per process.
pub(crate) fn performance_windows_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| performance_windows_setting(std::env::var("RUST_ENGINE_PERF_WINDOWS").ok().as_deref()))
}

fn performance_windows_setting(value: Option<&str>) -> bool {
    !value.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
}

#[cfg(test)]
mod window_switch_tests {
    use super::*;

    #[test]
    fn performance_windows_default_on_and_explicit_off() {
        for setting in [None, Some("1"), Some("true"), Some("unexpected")] {
            assert!(performance_windows_setting(setting));
        }
        for setting in ["0", "false", " OFF "] {
            assert!(!performance_windows_setting(Some(setting)));
        }
    }
}

/// Runs at the end of `Last`, after the frame-perf summary.
pub fn detect_frame_hitches(
    mut log: ResMut<FrameHitchLog>,
    wall: Res<FrameWallClock>,
    tick: Option<Res<SimTick>>,
    mut scope_ms: Option<ResMut<ScopeMsAccum>>,
    stall_watch: Option<Res<super::stall_watch::FrameStallWatch>>,
) {
    let now = Instant::now();
    let scopes = take_frame_scopes();
    if let Some(accum) = scope_ms.as_mut() {
        accum.add_frame(&scopes);
    }
    log.frame = log.frame.wrapping_add(1);
    log.this_frame = None;
    let capture_enabled = crate::dev::sim_run_dump::sim_dump_enabled(None) && performance_windows_enabled();
    if capture_enabled && log.performance.is_none() {
        log.performance = Some(FramePerformanceCapture::new(now));
    }
    let Some(prev) = log.last_end.replace(now) else {
        return;
    };
    let dt_ms = now.duration_since(prev).as_secs_f32() * 1000.0;
    log.last_frame_ms = dt_ms;
    let frame = log.frame;
    if let Some(capture) = log.performance.as_mut() {
        if capture.warmed_up(frame, now) {
            let main = (wall.stamped_wall_ms() > 0.0).then(|| wall.stamped_wall_ms().min(dt_ms));
            let phases = wall.phase_samples();
            let scope_ms = scopes.entries[..scopes.len].iter().map(|(_, ms)| *ms).sum();
            capture.push(FrameObservation {
                frame,
                tick: tick.as_ref().map(|t| t.0),
                wall_ms: dt_ms,
                main_ms: main,
                outside_main_ms: main.map(|ms| (dt_ms - ms).max(0.0)),
                pre_egui_ms: phases.map(|p| p.0),
                egui_ms: phases.map(|p| p.1),
                post_egui_ms: phases.map(|p| p.2),
                scope_ms,
                scope_labels: scopes.len,
                stages: FrameStages::new(
                    &scopes.entries[..scopes.len],
                    phases.map(|_| wall.gpu_gap_ms),
                ),
            });
        }
    }
    if dt_ms < log.threshold_ms {
        return;
    }
    let main_ms = wall.stamped_wall_ms().min(dt_ms);
    let top = scopes.top::<HITCH_TOP_SCOPES>();
    let scoped_sum_ms = top.iter().map(|(_, ms)| *ms).sum::<f32>();
    let spans = stall_watch.as_ref().map(|w| w.spans.clone());
    let record = HitchRecord {
        frame: log.frame,
        dt_ms,
        main_ms,
        outside_main_ms: (dt_ms - main_ms).max(0.0),
        sim_tick: tick.map_or(0, |t| t.0),
        scopes: top,
        scoped_sum_ms,
        unscoped_main_ms: (main_ms - scoped_sum_ms).max(0.0),
        cpu_pre_egui_ms: wall.cpu_pre_egui_ms,
        cpu_egui_ms: wall.cpu_egui_ms,
        cpu_post_egui_ms: wall.cpu_post_egui_ms,
        gpu_gap_ms: wall.gpu_gap_ms,
        post_render_gap_ms: spans.as_ref().map(|s| s.post_render_gap_ms).unwrap_or(0.0),
        unattributed_gap_ms: spans.as_ref().map(|s| s.unattributed_gap_ms).unwrap_or(0.0),
        update_ms: spans.as_ref().map(|s| s.update_ms).unwrap_or(0.0),
        before_world_repr_ms: spans.as_ref().map(|s| s.before_world_repr_ms).unwrap_or(0.0),
    };
    log.this_frame = Some(record);
    log.hitches += 1;
    let stall = dt_ms >= STALL_MS;
    if stall {
        log.stalls += 1;
    }
    if !stall && log.next_log_at.is_some_and(|t| now < t) {
        log.unreported += 1;
        log.unreported_worst_ms = log.unreported_worst_ms.max(dt_ms);
        return;
    }
    log.next_log_at = Some(now + std::time::Duration::from_secs_f32(LOG_COOLDOWN_SECS));
    let [s0, s1, s2, s3] = record.scopes;
    let kind = if stall { "STALL" } else { "HITCH" };
    warn!(
        target: "hitch",
        "{kind} frame={} dt={:.1}ms (>{:.0}) main={:.1}ms outside_main={:.1}ms tick={} scoped={:.1} unscoped={:.1} phases=[pre={:.1} egui={:.1} post={:.1} gpu_gap={:.1}] spans=[update={:.1} pre_repr={:.1} post_render={:.1} unattr={:.1}] top=[{} {:.1} | {} {:.1} | {} {:.1} | {} {:.1}] +{} unreported (worst {:.1}ms) total={}",
        record.frame,
        dt_ms,
        log.threshold_ms,
        main_ms,
        record.outside_main_ms,
        record.sim_tick,
        record.scoped_sum_ms,
        record.unscoped_main_ms,
        record.cpu_pre_egui_ms,
        record.cpu_egui_ms,
        record.cpu_post_egui_ms,
        record.gpu_gap_ms,
        record.update_ms,
        record.before_world_repr_ms,
        record.post_render_gap_ms,
        record.unattributed_gap_ms,
        s0.0, s0.1, s1.0, s1.1, s2.0, s2.1, s3.0, s3.1,
        log.unreported,
        log.unreported_worst_ms,
        log.hitches,
    );
    log.unreported = 0;
    log.unreported_worst_ms = 0.0;
}
