//! Simulation control loop: pause, single-step, speed multiplier, monotonic tick.
//!
//! Ref-books **DBG-06** (gea4v1 10.5) · LEGACY keyword `debug_cameras_pause` (gea_v1_e4 p582) —
//! **V4-DBG06** formal ADOPT of D2 pause/step: freeze the **gameplay timeline** while the
//! **render and UI loop stay live** (Bevy `Time` / input / extract). Gameplay systems gate on
//! [`SimControlState::should_tick`] and scale sim dt with [`SimControlState::dt_scale`]; they
//! must **not** gate presentation or HUD on those flags.
//!
//! Ref-books **LOOP-03** · LEGACY `game_loop` / `time_measurement` (GEA 4e I §8.5.5, gea_v1_e4
//! p522 / p514): [`advance_sim_tick`] clamps wall-clock dt via
//! [`crate::systems::sim_frame_delta::clamp_sim_frame_delta_secs`] so a hitch/load never leaps
//! sim time past the catch-up budget.
//!
//! Ref-books **LOOP-04** · LEGACY `time_measurement` (GEA 4e I §8.5.4.4 / §3.3.1.4, p522 / p138):
//! [`SimTick`] and [`SimTimeMicros`] (**u64**) are sim-time truth — never cast to f32 for gameplay.
//!
//! **Studio / playcheck stills:** set `RUST_ENGINE_SIM_PAUSE=1` before launch so the sim starts
//! paused with gameplay dt frozen; the window still paints frames for capture (`tools/sim_review/`).
//!
//! Designer doc: `prompts/designer_questions/tools_ui/spec/01_plugin_schedule_patterns.md`.
//! UI driver:   `crate::gui::diagnostics_ui::DiagnosticsUiPlugin` (diagnostics panel).
//!
//! Pause hotkey: [`crate::gui::InputBindings::toggle_simulation_pause`] (Options → key bindings).
//! Single-step hotkey while paused: [`crate::gui::InputBindings::step_simulation_paused`].
//!
//! **Single step:** a queued step is latched in `First` ([`latch_sim_step`]), so every system in
//! that frame sees a running sim, whatever its schedule or order, and the next frame is paused
//! again.
//!
//! **Schedule:** [`SimControlSystemSet`] — transport and other gameplay should run **after**
//! [`SimControlSystemSet::AdvanceSimTick`] (see `TransportSimulationPlugin`).

/// Latched once at startup: start with [`SimControlState::paused`] so playcheck / Studio can grab
/// stills before the timeline advances.
pub const SIM_PAUSE_ENV: &str = "RUST_ENGINE_SIM_PAUSE";

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::gui::InputBindings;
use crate::systems::sim_frame_delta::clamp_sim_frame_delta_secs;

/// Ordering hooks for cross-plugin dependencies on `Update`.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimControlSystemSet {
    /// `First`, after Bevy time: decide whether this whole frame is a single step.
    LatchStep,
    /// Pause / step input before tick advances the same frame.
    ApplyOperatorInput,
    /// `SimTick` + `steps_remaining`; systems that read `SimControlState` for gameplay dt should run after this.
    AdvanceSimTick,
}

/// Operator controls; mutated by tools UI, read by gameplay systems.
#[derive(Resource, Debug, Clone)]
pub struct SimControlState {
    pub paused: bool,
    /// Single steps queued and not yet started; one starts per paused frame.
    pub steps_remaining: u32,
    /// Set while the current frame is a single step: the factor that turns this frame's delta
    /// into one sim step. Sole writer [`Self::begin_frame`].
    pub(crate) step_dt_scale: Option<f32>,
    /// 1.0 = real-time. Read by sim systems that want to scale `Time::delta_secs()`.
    pub speed: f32,
    /// Sim seconds in one day on the game clock (HUD, sun, sky, lamps). Operator option and
    /// scenario step; [`publish_sim_day_clock`] keeps the time of day when it changes.
    pub day_length_secs: u64,
}

impl Default for SimControlState {
    fn default() -> Self {
        Self {
            paused: false,
            steps_remaining: 0,
            step_dt_scale: None,
            speed: 1.0,
            day_length_secs: SIM_DAY_LENGTH_DEFAULT_SECS,
        }
    }
}

/// Day-length choices in sim seconds: 20 min, 1 h, 2 h, 6 h, 12 h, 24 h.
pub const SIM_DAY_LENGTH_LADDER: &[u64] = &[1_200, 3_600, 7_200, 21_600, 43_200, 86_400];
/// Default day: 2 h of sim time (12 real minutes at x10, 2 real hours at x1).
pub const SIM_DAY_LENGTH_DEFAULT_SECS: u64 = 7_200;
/// Shortest and longest day a scenario may set (sim seconds).
pub const SIM_DAY_LENGTH_MIN_SECS: u64 = 60;
pub const SIM_DAY_LENGTH_MAX_SECS: u64 = 86_400 * 7;
/// Fastest speed a scenario or a save may set.
pub const SIM_SPEED_MAX: f32 = 1_000.0;
/// Largest day count a save may carry (keeps [`SimDayClock::clock_secs`] exact).
pub const SIM_CLOCK_RESTORE_MAX_DAYS: f64 = 1e9;

/// Operator speed ladder for the ops strip / `[` `]` bindings (manual top: x50). Scenarios may
/// set faster speeds (a x120 build warp); the ladder steps from there without snapping back.
pub const SIM_SPEED_LADDER: &[f32] = &[0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 10.0, 15.0, 20.0, 30.0, 40.0, 50.0];

impl SimControlState {
    /// Whether the gameplay timeline should advance this frame.
    ///
    /// When `false`, [`Self::dt_scale`] is 0 — sim systems skip work, but the render/UI frame loop
    /// continues (DBG-06).
    #[inline]
    pub fn should_tick(&self) -> bool {
        !self.paused || self.step_dt_scale.is_some()
    }

    /// Effective dt scaler for **gameplay** systems only. Returns 0.0 when fully paused. In a
    /// single-step frame, frame delta times this is one sim step, whatever the speed.
    #[inline]
    pub fn dt_scale(&self) -> f32 {
        match (self.paused, self.step_dt_scale) {
            (false, _) => self.speed.max(0.0),
            (true, Some(step)) => step,
            (true, None) => 0.0,
        }
    }

    /// Start a frame of `frame_secs`: take one queued step if paused. Steps still queued when the
    /// sim runs again are dropped.
    pub fn begin_frame(&mut self, frame_secs: f32) {
        let step = self.paused && self.steps_remaining > 0;
        self.steps_remaining = if step { self.steps_remaining - 1 } else if self.paused { self.steps_remaining } else { 0 };
        self.step_dt_scale = step.then(|| {
            let step_secs = SIM_STEP_MICROS as f32 / 1_000_000.0;
            if frame_secs > 0.0 { step_secs / frame_secs } else { 1.0 }
        });
    }

    /// Queue single-step ticks consumed while paused (scenario `SimAdvance`, diagnostics step).
    #[inline]
    pub fn queue_steps(&mut self, ticks: u32) {
        self.steps_remaining = self.steps_remaining.saturating_add(ticks);
    }

    /// Step one rung down the operator speed ladder (floors at the slowest rung).
    pub fn nudge_speed_slower(&mut self) {
        self.speed = next_sim_speed(self.speed, -1);
        if self.speed > 0.0 {
            self.paused = false;
        }
    }

    /// Step one rung up the operator speed ladder (caps at the fastest rung; a faster scenario
    /// speed is kept, never lowered).
    pub fn nudge_speed_faster(&mut self) {
        self.speed = next_sim_speed(self.speed, 1);
        self.paused = false;
    }

    /// Step to the next shorter (`dir < 0`) or longer day on [`SIM_DAY_LENGTH_LADDER`].
    pub fn nudge_day_length(&mut self, dir: i8) {
        let cur = self.day_length_secs;
        self.day_length_secs = if dir > 0 {
            SIM_DAY_LENGTH_LADDER.iter().copied().find(|&s| s > cur).unwrap_or(cur.max(86_400))
        } else {
            SIM_DAY_LENGTH_LADDER.iter().rev().copied().find(|&s| s < cur).unwrap_or(SIM_DAY_LENGTH_LADDER[0])
        };
    }

    /// Set the day length from a scenario, kept inside the allowed band.
    pub fn set_day_length_secs(&mut self, secs: u64) {
        self.day_length_secs = secs.clamp(SIM_DAY_LENGTH_MIN_SECS, SIM_DAY_LENGTH_MAX_SECS);
    }

    /// Snap to 1× real-time and resume.
    pub fn reset_speed_1x(&mut self) {
        self.speed = 1.0;
        self.paused = false;
    }
}

/// Next rung from `current` in direction `dir`: up = the slowest rung above it, down = the
/// fastest rung below it. Off-ladder speeds (a scenario's x120, x6) step to their neighbour
/// rung instead of snapping to the nearest one, so "faster" never slows the sim down.
#[must_use]
pub fn next_sim_speed(current: f32, dir: i8) -> f32 {
    let cur = if current.is_finite() && current > 0.0 { current } else { 1.0 };
    let eps = 1e-3;
    match dir.cmp(&0) {
        std::cmp::Ordering::Greater => {
            SIM_SPEED_LADDER.iter().copied().find(|&s| s > cur + eps).unwrap_or(cur.max(SIM_SPEED_LADDER[SIM_SPEED_LADDER.len() - 1]))
        }
        std::cmp::Ordering::Less => {
            SIM_SPEED_LADDER.iter().rev().copied().find(|&s| s < cur - eps).unwrap_or(SIM_SPEED_LADDER[0])
        }
        std::cmp::Ordering::Equal => cur,
    }
}

/// Monotonic simulation tick counter; incremented when `SimControlState::should_tick()`.
///
/// **LOOP-04:** this `u64` (with [`SimTimeMicros`]) is sim-time truth — not f32 seconds.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimTick(pub u64);

/// Animation clock for presentation (water ripples, flow streaks): wall-clock frame time times
/// the game speed, so motion speeds up with the sim and stops on pause. Capped at
/// [`SIM_VISUAL_SPEED_CAP`] (faster reads as strobing, not motion) and wrapped at
/// [`SIM_VISUAL_WRAP_S`] so shaders keep f32 precision. Presentation only: never gameplay.
///
/// Sole writer: [`advance_sim_visual_time`].
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct SimVisualTime {
    pub secs: f32,
}

/// Fastest the presentation clock runs relative to wall time.
pub const SIM_VISUAL_SPEED_CAP: f32 = 20.0;
/// The presentation clock wraps here (periodic shader motion; keeps f32 precise).
pub const SIM_VISUAL_WRAP_S: f32 = 7_200.0;

/// Advance [`SimVisualTime`] by this frame's speed-scaled time (0 while paused).
pub(crate) fn advance_sim_visual_time(time: Res<Time>, ctrl: Res<SimControlState>, mut vis: ResMut<SimVisualTime>) {
    if !ctrl.should_tick() || ctrl.paused {
        return;
    }
    let rate = ctrl.speed.clamp(0.0, SIM_VISUAL_SPEED_CAP);
    vis.secs = (vis.secs + time.delta_secs().min(0.25) * rate) % SIM_VISUAL_WRAP_S;
}

/// Authoritative sim time in microseconds (monotonic while the sim advances).
///
/// **LOOP-04:** integer micros stay exact across multi-hour sessions; never cast to f32 for gameplay paths.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimTimeMicros(pub u64);

/// Calendar day in sim seconds, for durations measured in days (ecology recovery, flood
/// tolerance). The visible day/night length is [`SimControlState::day_length_secs`].
pub const SIM_DAY_SECS: u64 = 86_400;
/// A run opens at 08:00 on the game clock, in daylight.
pub const SIM_DAY_START_FRACTION: f64 = 8.0 / 24.0;

/// The game clock: which day it is and how far through it. Sole writer
/// [`publish_sim_day_clock`] (after the time advance); HUD, sun, sky and lamps read it.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct SimDayClock {
    /// Days elapsed since the run began, counting the 08:00 start (1.0 = one full day).
    days: f64,
    /// Sim time at the last advance, and the anchor the day count runs from.
    last_micros: u64,
    anchor_micros: u64,
    anchor_days: f64,
    day_length_secs: u64,
}

impl Default for SimDayClock {
    fn default() -> Self {
        Self::at(0, SIM_DAY_LENGTH_DEFAULT_SECS)
    }
}

impl SimDayClock {
    /// Clock for a run that has used one day length throughout.
    #[must_use]
    pub fn at(sim_time_micros: u64, day_length_secs: u64) -> Self {
        let len = day_length_secs.max(1);
        let days = SIM_DAY_START_FRACTION + sim_time_micros as f64 / (len as f64 * 1e6);
        Self {
            days,
            last_micros: sim_time_micros,
            anchor_micros: sim_time_micros,
            anchor_days: days,
            day_length_secs: len,
        }
    }

    /// Advance to `sim_time_micros`. A changed day length re-anchors at the last reading, so
    /// the time of day carries on instead of jumping. Time going backwards (a loaded save)
    /// restarts the count from that time.
    pub fn advance(&mut self, sim_time_micros: u64, day_length_secs: u64) {
        let len = day_length_secs.max(1);
        if sim_time_micros < self.last_micros {
            *self = Self::at(sim_time_micros, len);
            return;
        }
        if len != self.day_length_secs {
            self.anchor_days = self.days;
            self.anchor_micros = self.last_micros;
            self.day_length_secs = len;
        }
        let dt = (sim_time_micros - self.anchor_micros) as f64;
        self.days = self.anchor_days + dt / (len as f64 * 1e6);
        self.last_micros = sim_time_micros;
    }

    /// Day number on the clock, starting at 1.
    #[must_use]
    pub fn day(&self) -> u64 {
        self.days.floor() as u64 + 1
    }

    /// Time of day as a fraction: 0.0 midnight, 0.25 06:00, 0.5 noon, 0.75 18:00.
    #[must_use]
    pub fn time_of_day(&self) -> f64 {
        self.days.fract()
    }

    /// Clock reading in clock seconds (a 24 h face whatever the day length).
    #[must_use]
    pub fn clock_secs(&self) -> u64 {
        (self.days.max(0.0) * 86_400.0) as u64
    }

    /// Sim seconds in this day.
    #[must_use]
    pub fn day_length_secs(&self) -> u64 {
        self.day_length_secs
    }

    /// Days elapsed on the clock face: whole part is the day, fraction the time of day.
    #[must_use]
    pub fn elapsed_days(&self) -> f64 {
        self.days
    }

    /// Clock reading `days`, anchored at the current sim time so it carries on from there.
    fn anchored(sim_time_micros: u64, days: f64, day_length_secs: u64) -> Self {
        Self {
            days,
            last_micros: sim_time_micros,
            anchor_micros: sim_time_micros,
            anchor_days: days,
            day_length_secs: day_length_secs.max(1),
        }
    }
}

/// Clock state a load hands to the clock owner. Pause and sim time are not part of it: several
/// consumers integrate [`SimTimeMicros`] and cannot take a jump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimClockRestore {
    /// [`SimDayClock::elapsed_days`].
    pub days: f64,
    pub day_length_secs: u64,
    pub speed: f32,
}

impl Default for SimClockRestore {
    /// A fresh run: day 1 at 08:00, default day length, real time.
    fn default() -> Self {
        Self { days: SIM_DAY_START_FRACTION, day_length_secs: SIM_DAY_LENGTH_DEFAULT_SECS, speed: 1.0 }
    }
}

impl SimClockRestore {
    /// Every field finite and in range; a restore that is not is rejected as a whole.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (0.0..=SIM_CLOCK_RESTORE_MAX_DAYS).contains(&self.days)
            && (SIM_DAY_LENGTH_MIN_SECS..=SIM_DAY_LENGTH_MAX_SECS).contains(&self.day_length_secs)
            && (0.0..=SIM_SPEED_MAX).contains(&self.speed)
    }
}

/// Pending clock restore, drained by [`apply_sim_clock_restore`] (before the time advance).
#[derive(Resource, Debug, Default)]
pub struct SimClockRestoreRequest {
    pending: Option<SimClockRestore>,
}

impl SimClockRestoreRequest {
    /// Queue a restore; returns `false` (and queues nothing) when it is invalid.
    pub fn set(&mut self, restore: SimClockRestore) -> bool {
        let valid = restore.is_valid();
        if valid {
            self.pending = Some(restore);
        }
        valid
    }

    #[must_use]
    pub fn pending(&self) -> Option<SimClockRestore> {
        self.pending
    }
}

/// Apply a loaded clock. A time-of-day request from the world being left is dropped.
pub(crate) fn apply_sim_clock_restore(
    mut request: ResMut<SimClockRestoreRequest>,
    time: Res<SimTimeMicros>,
    mut ctrl: ResMut<SimControlState>,
    mut clock: ResMut<SimDayClock>,
    mut time_of_day: ResMut<TimeOfDayRequest>,
) {
    if request.pending.is_none() {
        return;
    }
    let Some(restore) = request.pending.take() else {
        return;
    };
    ctrl.day_length_secs = restore.day_length_secs;
    ctrl.speed = restore.speed;
    *time_of_day = TimeOfDayRequest::default();
    *clock = SimDayClock::anchored(time.0, restore.days, restore.day_length_secs);
}

/// Set the display clock using seconds on its 24-hour face.
#[derive(Resource, Default)]
pub struct TimeOfDayRequest {
    secs: Option<u64>,
    anchor: Option<(u64, u64)>,
}

impl TimeOfDayRequest {
    pub fn set(&mut self, secs: u64) {
        self.secs = Some(secs % SIM_DAY_SECS);
    }

    /// Clock-face seconds requested and not yet anchored by the clock owner.
    #[must_use]
    pub fn pending_secs(&self) -> Option<u64> {
        self.secs
    }
}

fn anchor_time_of_day_request(time: Res<SimTimeMicros>, mut request: ResMut<TimeOfDayRequest>) {
    if let Some(secs) = request.secs.take() {
        request.anchor = Some((time.0, secs));
    }
}

/// Publish [`SimDayClock`] from sim time and the operator's day length.
pub fn publish_sim_day_clock(
    time: Option<Res<SimTimeMicros>>,
    ctrl: Res<SimControlState>,
    mut clock: ResMut<SimDayClock>,
    mut request: ResMut<TimeOfDayRequest>,
) {
    if let Some((micros, secs)) = request.anchor.take() {
        clock.advance(micros, ctrl.day_length_secs);
        clock.days = clock.days.floor() + secs as f64 / SIM_DAY_SECS as f64;
        clock.anchor_days = clock.days;
        clock.anchor_micros = micros;
    }
    clock.advance(time.map_or(0, |t| t.0), ctrl.day_length_secs);
}

/// Wall-clock frame → sim micros for one Update, after LOOP-03 hitch clamp.
#[inline]
#[must_use]
pub fn sim_delta_micros_from_frame(delta_secs: f32, speed: f32) -> u64 {
    let clamped = clamp_sim_frame_delta_secs(delta_secs);
    let scaled = clamped * speed.max(0.0);
    if !scaled.is_finite() || scaled <= 0.0 {
        return 0;
    }
    (scaled * 1_000_000.0) as u64
}

/// Simulated microseconds per gameplay step: one step = one simulated second.
///
/// Every gameplay rate (`rate_per_tick`, order-sim ticks, construction phase steps, AI intervals)
/// is authored per step, so production, deliveries and combat run at the same sim speed at any
/// frame rate.
pub const SIM_STEP_MICROS: u64 = 1_000_000;

/// Catch-up cap: steps one frame may run (high sim speed at a low frame rate). Backlog beyond it
/// is dropped rather than spiralling.
pub const SIM_STEP_MAX_PER_FRAME: u32 = 30;

/// Fixed-rate gameplay clock, quantised from [`SimTimeMicros`] (the one time authority: speed
/// scaled, stops on pause). It adds no time source of its own.
///
/// Sole writer: [`advance_sim_step_clock`]. Gameplay systems either gate on [`sim_step_due`] and
/// run [`SimStepClock::due`] steps, or read [`SimStepClock::steps`] as their tick.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SimStepClock {
    pub step_micros: u64,
    pub max_steps_per_frame: u32,
    /// Steps completed since the clock started (monotonic).
    pub steps: u64,
    /// Steps completed this frame (0 on most frames at 1x and 60 fps).
    pub due: u32,
    /// Sim time since the last step (micros); see [`SimStepClock::part_secs`].
    pub part_micros: u64,
    /// Last sampled sim-time boundary (micros). `pub(crate)` so same-crate tests can FRU-construct
    /// the clock without a public setter (private fields block `..Default::default()`).
    pub(crate) last_micros: Option<u64>,
}

impl Default for SimStepClock {
    fn default() -> Self {
        Self {
            step_micros: SIM_STEP_MICROS,
            max_steps_per_frame: SIM_STEP_MAX_PER_FRAME,
            steps: 0,
            due: 0,
            part_micros: 0,
            last_micros: None,
        }
    }
}

impl SimStepClock {
    /// Seconds of sim time one step covers.
    #[must_use]
    pub fn step_secs(&self) -> f32 {
        self.step_micros as f32 / 1_000_000.0
    }

    /// Sim seconds since the last step. Presentation adds it to per-step ages so they run smoothly.
    #[must_use]
    pub fn part_secs(&self) -> f32 {
        self.part_micros.min(self.step_micros) as f32 / 1_000_000.0
    }
}

/// Number of whole steps elapsed between two sim-time readings, and the new step boundary.
#[must_use]
pub fn due_steps(last: Option<u64>, now: u64, step_micros: u64, cap: u32) -> (u32, u64) {
    let step = step_micros.max(1);
    let Some(last) = last else {
        return (0, now);
    };
    if now <= last {
        return (0, now.min(last));
    }
    let n = (now - last) / step;
    let steps = n.min(u64::from(cap)) as u32;
    // Drop the backlog beyond the cap rather than spiralling.
    let new_last = if n > u64::from(cap) { now } else { last + n * step };
    (steps, new_last)
}

/// Quantise [`SimTimeMicros`] into whole gameplay steps (runs in [`SimControlSystemSet::AdvanceSimTick`]).
pub fn advance_sim_step_clock(time: Option<Res<SimTimeMicros>>, mut clock: ResMut<SimStepClock>) {
    let now = time.map_or(0, |t| t.0);
    let (due, last) = due_steps(clock.last_micros, now, clock.step_micros, clock.max_steps_per_frame);
    clock.last_micros = Some(last);
    clock.part_micros = now.saturating_sub(last);
    clock.due = due;
    clock.steps = clock.steps.wrapping_add(u64::from(due));
}

/// Run condition: at least one gameplay step completed this frame.
#[must_use]
pub fn sim_step_due(clock: Option<Res<SimStepClock>>) -> bool {
    clock.is_some_and(|c| c.due > 0)
}

/// Fixed sub-step of the sim clock (sim micros): water, atmosphere advection and steering step
/// in these quanta so their state at a given sim time does not depend on the frame rate (PH-1).
pub const SIM_SUBSTEP_MICROS: u64 = 200_000;

/// Most sub-steps one fixed-step domain runs one by one in a frame (0.8 s of sim: exact up to
/// ~24x at 30 fps, ~48x at 60 fps). Beyond it (sim speed far above the frame rate) the whole
/// backlog folds into ONE step, as before PH-1: time-skip semantics, the one place frame timing
/// can still reach the result. Running each sub-step there would only multiply the domain's
/// per-frame cost (12 advect passes cost 7x one) with no determinism left to buy.
pub const SIM_SUBSTEPS_MAX_PER_FRAME: u32 = 4;

/// [`SimStepClock`]'s 0.2 s sibling, quantised from the same [`SimTimeMicros`]; never drops time.
/// Sole writer: [`advance_sim_substep_clock`].
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct SimSubStepClock {
    /// Sub-steps completed since the clock started.
    pub steps: u64,
    /// Sub-steps completed this frame.
    pub due: u32,
    pub(crate) last_micros: Option<u64>,
}

impl SimSubStepClock {
    #[must_use]
    pub fn step_secs(&self) -> f32 {
        SIM_SUBSTEP_MICROS as f32 / 1_000_000.0
    }
}

/// Quantise [`SimTimeMicros`] into whole sub-steps (no cap: consumers fold their own backlog).
pub fn advance_sim_substep_clock(time: Option<Res<SimTimeMicros>>, mut clock: ResMut<SimSubStepClock>) {
    let now = time.map_or(0, |t| t.0);
    let (due, last) = due_steps(clock.last_micros, now, SIM_SUBSTEP_MICROS, u32::MAX);
    clock.last_micros = Some(last);
    clock.due = due;
    clock.steps = clock.steps.wrapping_add(u64::from(due));
}

/// PH-1 — the fixed sim time a gameplay domain advances by this frame, read from the sim clocks
/// instead of frame `Time`. Apps without the clocks (headless tools, focused tests) fall back
/// to one step of speed-scaled frame time.
#[derive(bevy::ecs::system::SystemParam)]
pub struct FixedSimSteps<'w> {
    step: Option<Res<'w, SimStepClock>>,
    sub: Option<Res<'w, SimSubStepClock>>,
    ctrl: Option<Res<'w, SimControlState>>,
    time: Option<Res<'w, Time>>,
    tick: Option<Res<'w, SimTick>>,
}

impl FixedSimSteps<'_> {
    /// Sim seconds since the last whole step.
    #[must_use]
    pub fn part_secs(&self) -> f32 {
        self.step.as_deref().map_or(0.0, SimStepClock::part_secs)
    }

    fn frame_fallback(&self) -> Option<(u64, f32)> {
        let scale = self.ctrl.as_deref().map_or(1.0, SimControlState::dt_scale);
        let dt = self.time.as_deref().map_or(0.0, Time::delta_secs) * scale;
        (dt > 0.0).then(|| (self.tick.as_deref().map_or(0, |t| t.0), dt))
    }

    /// The whole gameplay steps (1 s) due this frame as one `(step index, dt)`: exact while at
    /// most one step falls in a frame (sim speed up to the frame rate), folded beyond.
    #[must_use]
    pub fn whole_steps(&self) -> Option<(u64, f32)> {
        match self.step.as_deref() {
            Some(c) => (c.due > 0).then(|| (c.steps, c.step_secs() * c.due as f32)),
            None => self.frame_fallback(),
        }
    }

    /// Each 0.2 s sub-step due this frame as `(sub-step index, dt)`, in order, while at most
    /// [`SIM_SUBSTEPS_MAX_PER_FRAME`] are due; a larger backlog is one folded step.
    #[must_use]
    pub fn sub_steps(&self) -> Vec<(u64, f32)> {
        let Some(c) = self.sub.as_deref() else {
            return self.frame_fallback().into_iter().collect();
        };
        if c.due == 0 {
            return Vec::new();
        }
        if c.due > SIM_SUBSTEPS_MAX_PER_FRAME {
            return vec![(c.steps.wrapping_sub(1), c.step_secs() * c.due as f32)];
        }
        let first = c.steps.wrapping_sub(u64::from(c.due));
        (0..u64::from(c.due)).map(|k| (first + k, c.step_secs())).collect()
    }
}

/// The step clock alone, for headless apps that drive [`SimTimeMicros`] themselves.
/// [`SimControlPlugin`] orders it after the time advance. Add it through
/// [`ensure_sim_step_clock`] from any plugin whose systems step on it.
pub struct SimStepClockPlugin;

impl Plugin for SimStepClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimTimeMicros>()
            .init_resource::<SimStepClock>()
            .init_resource::<SimSubStepClock>()
            .add_systems(
                Update,
                (advance_sim_step_clock, advance_sim_substep_clock)
                    .in_set(SimControlSystemSet::AdvanceSimTick),
            );
    }
}

/// Add [`SimStepClockPlugin`] unless the app already has it (gameplay plugins call this, so the
/// clock exists in every app that runs fixed-step systems).
pub fn ensure_sim_step_clock(app: &mut App) {
    if !app.is_plugin_added::<SimStepClockPlugin>() {
        app.add_plugins(SimStepClockPlugin);
    }
}

/// Phase **E1** cadence identity for render/compute snapshots (`base_visual_dev01_plan_status` § `phase-e-cadence-scale`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SimStepStamp {
    pub tick: u64,
    pub sim_time_micros: u64,
}

impl SimStepStamp {
    #[inline]
    #[must_use]
    pub const fn new(tick: u64, sim_time_micros: u64) -> Self {
        Self {
            tick,
            sim_time_micros,
        }
    }

    #[inline]
    #[must_use]
    pub fn from_tick(tick: SimTick, sim_time_micros: SimTimeMicros) -> Self {
        Self::new(tick.0, sim_time_micros.0)
    }
}

pub struct SimControlPlugin;

impl Plugin for SimControlPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimControlState>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .add_systems(PreStartup, apply_env_sim_pause_latch)
            .add_plugins(crate::systems::sim_frame_delta::SimFrameDeltaPlugin);
        ensure_sim_step_clock(app);
        app
            .configure_sets(First, SimControlSystemSet::LatchStep.after(bevy::time::TimeSystems))
            .add_systems(First, latch_sim_step.in_set(SimControlSystemSet::LatchStep))
            .configure_sets(
                Update,
                (
                    SimControlSystemSet::ApplyOperatorInput,
                    SimControlSystemSet::AdvanceSimTick.after(SimControlSystemSet::ApplyOperatorInput),
                ),
            )
            .add_systems(
                Update,
                keyboard_toggle_pause.in_set(SimControlSystemSet::ApplyOperatorInput),
            )
            .add_systems(
                Update,
                advance_sim_tick
                    .in_set(SimControlSystemSet::AdvanceSimTick)
                    .before(advance_sim_step_clock),
            )
            .init_resource::<SimVisualTime>()
            .add_systems(Update, advance_sim_visual_time.in_set(SimControlSystemSet::AdvanceSimTick))
            .init_resource::<SimDayClock>()
            .init_resource::<TimeOfDayRequest>()
            .init_resource::<SimClockRestoreRequest>()
            .add_systems(
                Update,
                apply_sim_clock_restore
                    .in_set(SimControlSystemSet::ApplyOperatorInput)
                    .after(anchor_time_of_day_request),
            )
            .add_systems(
                Update,
                anchor_time_of_day_request
                    .in_set(SimControlSystemSet::ApplyOperatorInput)
                    .after(crate::scenario::scenario_runner::ScenarioScriptSystemSet::DrainScenarioSteps),
            )
            .add_systems(
                Update,
                publish_sim_day_clock.in_set(SimControlSystemSet::AdvanceSimTick).after(advance_sim_tick),
            );
    }
}

/// CQ-22: pure parse for pause-env truthy values (tests must not `set_var`).
#[must_use]
pub fn sim_pause_env_flag(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn sim_pause_env_on() -> bool {
    sim_pause_env_flag(std::env::var(SIM_PAUSE_ENV).ok().as_deref())
}

fn apply_env_sim_pause_latch(mut ctrl: ResMut<SimControlState>) {
    if sim_pause_env_on() {
        ctrl.paused = true;
    }
}

fn keyboard_toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut ctrl: ResMut<SimControlState>,
) {
    if keys.just_pressed(bindings.toggle_simulation_pause) {
        ctrl.paused = !ctrl.paused;
    }
    if keys.just_pressed(bindings.sim_speed_slower) {
        ctrl.nudge_speed_slower();
    }
    if keys.just_pressed(bindings.sim_speed_faster) {
        ctrl.nudge_speed_faster();
    }
    if ctrl.paused && keys.just_pressed(bindings.step_simulation_paused) {
        ctrl.queue_steps(1);
    }
}

/// Latch this frame's single step before any schedule that reads the pause state.
pub(crate) fn latch_sim_step(time: Res<Time>, mut ctrl: ResMut<SimControlState>) {
    // Leave change detection alone on ordinary frames.
    if ctrl.steps_remaining > 0 || ctrl.step_dt_scale.is_some() {
        ctrl.begin_frame(time.delta_secs());
    }
}

pub(crate) fn advance_sim_tick(
    time: Res<Time>,
    mut tick: ResMut<SimTick>,
    mut sim_time: ResMut<SimTimeMicros>,
    ctrl: Res<SimControlState>,
) {
    if !ctrl.should_tick() {
        return;
    }
    tick.0 = tick.0.wrapping_add(1);
    // An operator single-step while paused advances exactly one gameplay step.
    // Running path clamps wall-clock dt (LOOP-03) so stalls/loads cannot leap sim time.
    let delta_micros = if ctrl.paused {
        SIM_STEP_MICROS
    } else {
        sim_delta_micros_from_frame(time.delta_secs(), ctrl.speed)
    };
    sim_time.0 = sim_time.0.wrapping_add(delta_micros);
}

#[cfg(test)]
mod day_cycle_tests {
    use super::*;

    #[test]
    fn requested_clock_face_wraps_and_continues_at_current_day_length() {
        let mut app = App::new();
        let len = SIM_DAY_LENGTH_DEFAULT_SECS;
        let micros = 2 * len * 1_000_000;
        app.init_resource::<SimControlState>()
            .init_resource::<TimeOfDayRequest>()
            .insert_resource(SimTimeMicros(micros))
            .insert_resource(SimDayClock::at(micros, len))
            .add_systems(Update, (anchor_time_of_day_request, publish_sim_day_clock).chain());
        app.world_mut().resource_mut::<TimeOfDayRequest>().set(SIM_DAY_SECS + 22 * 3600);
        app.update();
        app.world_mut().resource_mut::<SimTimeMicros>().0 += len * 1_000_000 / 24;
        app.update();
        let clock = app.world().resource::<SimDayClock>();
        assert_eq!(clock.day(), 3);
        assert!((clock.time_of_day() - 23.0 / 24.0).abs() < 1e-9);
        assert_eq!(app.world().resource::<TimeOfDayRequest>().pending_secs(), None);
    }

    #[test]
    fn setting_22_00_keeps_the_day_and_publishes_darkness() {
        let mut app = App::new();
        let micros = 2 * SIM_DAY_LENGTH_DEFAULT_SECS * 1_000_000;
        app.init_resource::<SimControlState>()
            .init_resource::<TimeOfDayRequest>()
            .insert_resource(SimTimeMicros(micros))
            .insert_resource(SimDayClock::at(micros, SIM_DAY_LENGTH_DEFAULT_SECS))
            .add_systems(Update, (anchor_time_of_day_request, publish_sim_day_clock).chain());
        app.world_mut().resource_mut::<TimeOfDayRequest>().set(22 * 3600);
        app.update();
        let clock = app.world().resource::<SimDayClock>();
        assert_eq!(clock.day(), 3);
        assert!((clock.time_of_day() - 22.0 / 24.0).abs() < 1e-9);
        assert!(crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(clock) < 0.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::{App, MinimalPlugins};

    #[test]
    fn speed_ladder_reaches_fifty_x_and_never_slows_a_faster_run() {
        assert_eq!(next_sim_speed(4.0, 1), 8.0);
        assert_eq!(next_sim_speed(10.0, 1), 15.0);
        assert_eq!(next_sim_speed(40.0, 1), 50.0);
        assert_eq!(next_sim_speed(50.0, 1), 50.0, "manual top");
        assert_eq!(next_sim_speed(10.0, -1), 8.0);
        // Off-ladder scenario speeds step to their neighbours.
        assert_eq!(next_sim_speed(120.0, 1), 120.0, "faster keeps a x120 warp");
        assert_eq!(next_sim_speed(120.0, -1), 50.0);
        assert_eq!(next_sim_speed(6.0, 1), 8.0);
        assert_eq!(next_sim_speed(6.0, -1), 4.0);
        assert_eq!(next_sim_speed(0.25, -1), 0.25);
    }

    #[test]
    fn paused_freezes_gameplay_dt_without_steps() {
        let ctrl = SimControlState {
            paused: true,
            steps_remaining: 0,
            speed: 2.0,
            ..Default::default()
        };
        assert!(!ctrl.should_tick());
        assert_eq!(ctrl.dt_scale(), 0.0);
    }

    #[test]
    fn single_step_while_paused_advances_once() {
        let mut ctrl = SimControlState {
            paused: true,
            steps_remaining: 0,
            speed: 1.0,
            ..Default::default()
        };
        ctrl.queue_steps(1);
        assert!(!ctrl.should_tick(), "queued: starts with the next frame");
        ctrl.begin_frame(0.02);
        assert!(ctrl.should_tick());
        assert!((ctrl.dt_scale() * 0.02 - 1.0).abs() < 1e-5, "one sim step");
        ctrl.begin_frame(0.02);
        assert!(!ctrl.should_tick());
        assert_eq!(ctrl.dt_scale(), 0.0);
    }

    #[derive(Resource, Default)]
    struct StepReads {
        early: u32,
        before: u32,
        after: u32,
        late: u32,
        dt: f32,
    }

    fn read_early(ctrl: Res<SimControlState>, mut reads: ResMut<StepReads>) {
        reads.early += u32::from(ctrl.should_tick());
    }
    fn read_before(ctrl: Res<SimControlState>, mut reads: ResMut<StepReads>) {
        reads.before += u32::from(ctrl.should_tick());
    }
    fn read_after(time: Res<Time>, ctrl: Res<SimControlState>, mut reads: ResMut<StepReads>) {
        reads.after += u32::from(ctrl.should_tick());
        reads.dt += time.delta_secs() * ctrl.dt_scale();
    }
    fn read_late(ctrl: Res<SimControlState>, mut reads: ResMut<StepReads>) {
        reads.late += u32::from(ctrl.should_tick());
    }

    fn step_reader_app() -> App {
        let mut app = App::new();
        app.insert_resource(SimControlState { paused: true, speed: 50.0, ..Default::default() })
            .init_resource::<Time>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .init_resource::<StepReads>()
            .add_systems(First, latch_sim_step)
            .add_systems(PreUpdate, read_early)
            .add_systems(Update, (read_before, advance_sim_tick, read_after).chain())
            .add_systems(PostUpdate, read_late);
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(16));
        app
    }

    fn read_counts(app: &App) -> [u32; 4] {
        let r = app.world().resource::<StepReads>();
        [r.early, r.before, r.after, r.late]
    }

    #[test]
    fn one_step_is_seen_once_by_every_reader_then_the_game_stays_frozen() {
        let mut app = step_reader_app();
        app.world_mut().resource_mut::<SimControlState>().queue_steps(1);
        app.update();
        assert_eq!(read_counts(&app), [1; 4]);
        let dt = app.world().resource::<StepReads>().dt;
        assert!((dt - 1.0).abs() < 1e-4, "one sim step even at x50: {dt}");
        app.update();
        app.update();
        assert_eq!(read_counts(&app), [1; 4]);
        assert_eq!(app.world().resource::<SimTick>().0, 1);
    }

    #[test]
    fn two_queued_steps_give_two_frames() {
        let mut app = step_reader_app();
        app.world_mut().resource_mut::<SimControlState>().queue_steps(2);
        for frame in [1, 2, 2] {
            app.update();
            assert_eq!(read_counts(&app), [frame; 4]);
        }
        assert_eq!(app.world().resource::<SimTick>().0, 2);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, 2 * SIM_STEP_MICROS);
    }

    #[test]
    fn step_key_advances_one_step_per_press_only_while_paused() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputBindings>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .insert_resource(SimControlState { paused: true, ..Default::default() })
            .add_systems(First, latch_sim_step)
            .add_systems(Update, (keyboard_toggle_pause, advance_sim_tick).chain());
        let key = app.world().resource::<InputBindings>().step_simulation_paused;

        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
        app.update();
        assert_eq!(app.world().resource::<SimTick>().0, 0);
        // The step runs on the next frame; a held key queues no second one.
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
        app.update();
        assert_eq!(app.world().resource::<SimTick>().0, 1);
        app.update();
        assert_eq!(app.world().resource::<SimTick>().0, 1);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, SIM_STEP_MICROS);

        app.world_mut().resource_mut::<SimControlState>().paused = false;
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        keys.press(key);
        app.update();
        assert_eq!(app.world().resource::<SimControlState>().steps_remaining, 0);
    }

    #[test]
    fn sim_pause_env_recognizes_truthy_values() {
        assert!(sim_pause_env_flag(Some("1")));
        assert!(sim_pause_env_flag(Some("true")));
        assert!(sim_pause_env_flag(Some("TRUE")));
        assert!(!sim_pause_env_flag(Some("0")));
        assert!(!sim_pause_env_flag(Some("false")));
        assert!(!sim_pause_env_flag(None));
    }

    #[test]
    fn advance_sim_tick_skips_while_paused() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(SimControlState {
            paused: true,
            steps_remaining: 0,
            speed: 1.0,
            ..Default::default()
        });
        app.insert_resource(SimTick::default());
        app.insert_resource(SimTimeMicros::default());
        app.add_systems(Update, advance_sim_tick);
        app.update();
        assert_eq!(app.world().resource::<SimTick>().0, 0);
    }

    #[test]
    fn hitch_frame_delta_clamps_before_sim_micros() {
        let max_micros = u64::from(SIM_STEP_MAX_PER_FRAME) * 1_000_000;
        assert_eq!(sim_delta_micros_from_frame(0.016, 1.0), 16_000);
        assert_eq!(sim_delta_micros_from_frame(120.0, 1.0), max_micros);
        assert_eq!(sim_delta_micros_from_frame(120.0, 2.0), max_micros * 2);
        assert_eq!(sim_delta_micros_from_frame(-1.0, 1.0), 0);
    }

    #[test]
    fn u64_tick_and_micros_remain_exact_when_f32_display_collapses() {
        // ~1 hour of sim: consecutive µs are distinct as u64, but identical as f32 seconds
        // (LOOP-04 / GEA 8.5.4.4 floating-point clock limits).
        let hour_micros = 3_600_000_000u64;
        assert_ne!(hour_micros, hour_micros + 1);
        let as_f32 = |micros: u64| (micros as f64 / 1_000_000.0) as f32;
        assert_eq!(as_f32(hour_micros), as_f32(hour_micros + 1));
        let tick = SimTick(1_000_000);
        assert_eq!(tick.0.wrapping_add(1), 1_000_001);
        assert_eq!(SimTimeMicros(hour_micros).0 + 1, hour_micros + 1);
    }

    /// DBG-06 / V4-DBG06 tripwire: paused gameplay clock stays frozen while Bevy `Time`
    /// (render/UI frame loop) keeps advancing.
    #[test]
    fn dbg06_pause_freezes_sim_tick_while_bevy_time_advances() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(SimControlState {
            paused: true,
            steps_remaining: 0,
            speed: 1.0,
            ..Default::default()
        });
        app.insert_resource(SimTick::default());
        app.insert_resource(SimTimeMicros::default());
        app.add_systems(Update, advance_sim_tick);

        app.update();
        let elapsed_a = app.world().resource::<Time>().elapsed_secs_f64();
        assert_eq!(app.world().resource::<SimTick>().0, 0);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, 0);

        std::thread::sleep(std::time::Duration::from_millis(25));
        app.update();
        let elapsed_b = app.world().resource::<Time>().elapsed_secs_f64();
        assert!(
            elapsed_b > elapsed_a,
            "Bevy Time must keep advancing while paused (DBG-06 render/UI live)"
        );
        assert_eq!(app.world().resource::<SimTick>().0, 0);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, 0);
        assert!(!app.world().resource::<SimControlState>().should_tick());
        assert_eq!(app.world().resource::<SimControlState>().dt_scale(), 0.0);
    }

    /// DBG-06 / V4-DBG06 tripwire: single-step while paused advances exactly one sim second,
    /// then refreezes (no further ticks without another queued step).
    #[test]
    fn dbg06_single_step_advances_one_sim_second_then_refreezes() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(SimControlState {
            paused: true,
            steps_remaining: 0,
            speed: 1.0,
            ..Default::default()
        });
        app.insert_resource(SimTick::default());
        app.insert_resource(SimTimeMicros::default());
        app.add_systems(First, latch_sim_step).add_systems(Update, advance_sim_tick);

        app.world_mut().resource_mut::<SimControlState>().queue_steps(1);
        app.update();
        assert_eq!(app.world().resource::<SimTick>().0, 1);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, SIM_STEP_MICROS);
        assert_eq!(app.world().resource::<SimControlState>().steps_remaining, 0);

        app.update();
        assert!(!app.world().resource::<SimControlState>().should_tick());
        assert_eq!(app.world().resource::<SimTick>().0, 1);
        assert_eq!(app.world().resource::<SimTimeMicros>().0, SIM_STEP_MICROS);
    }


    /// PH-1: sub-steps come out one per 0.2 s of sim time, in order; past the per-frame cap the
    /// backlog folds into one step; without the clocks, one step of scaled frame time.
    #[test]
    fn fixed_sim_steps_split_sub_steps_and_fold_only_past_the_cap() {
        #[derive(Resource, Default)]
        struct Seen(Vec<(u64, f32)>, Option<(u64, f32)>);
        fn read(steps: FixedSimSteps, mut seen: ResMut<Seen>) {
            seen.0 = steps.sub_steps();
            seen.1 = steps.whole_steps();
        }
        let mut app = App::new();
        app.init_resource::<Seen>().add_systems(Update, read);
        app.insert_resource(SimSubStepClock { steps: 13, due: 3, last_micros: None })
            .insert_resource(SimStepClock { steps: 4, due: 1, ..Default::default() });
        app.update();
        let seen = app.world().resource::<Seen>();
        assert_eq!(seen.0, vec![(10, 0.2), (11, 0.2), (12, 0.2)]);
        assert_eq!(seen.1, Some((4, 1.0)));
        let due = SIM_SUBSTEPS_MAX_PER_FRAME + 5;
        app.insert_resource(SimSubStepClock { steps: 100, due, last_micros: None });
        app.update();
        let seen = &app.world().resource::<Seen>().0;
        assert_eq!(seen.len(), 1, "past the cap: one folded step");
        assert_eq!(seen[0].0, 99);
        assert!((seen[0].1 - due as f32 * 0.2).abs() < 1e-4, "no sim time lost: {:?}", seen[0]);
        // The clocks quantise sim time without dropping any.
        let (mut sub, mut now) = (SimSubStepClock::default(), 0_u64);
        let mut total = 0_u64;
        for frame_us in [0, 70_000, 530_000, 3_000_000, 1, 199_999, 400_000] {
            now += frame_us;
            let (due, last) = due_steps(sub.last_micros, now, SIM_SUBSTEP_MICROS, u32::MAX);
            sub.last_micros = Some(last);
            total += u64::from(due);
        }
        assert_eq!(total, now / SIM_SUBSTEP_MICROS, "every whole sub-step counted once");
    }

    // CLOCK-DEBT / CLOCK-BOUNDARY: records of current clock behaviour (PH-1 baseline).

    /// What one update published. Whole-step IDs count from 1 and sub-step IDs from 0, as
    /// [`FixedSimSteps`] hands them to consumers.
    #[derive(Debug, Clone, Default)]
    struct ClockFrame {
        tick: u64,
        time_us: u64,
        whole: Vec<u64>,
        sub: Vec<u64>,
        /// Time past the (whole-step, sub-step) boundary.
        left_us: (u64, u64),
        seen_whole: Option<(u64, f32)>,
        seen_sub: Vec<(u64, f32)>,
    }

    #[derive(Resource, Default)]
    struct LastClockFrame(ClockFrame);

    fn record_clock_frame(
        tick: Res<SimTick>,
        time: Res<SimTimeMicros>,
        step: Res<SimStepClock>,
        sub: Res<SimSubStepClock>,
        consumer: FixedSimSteps,
        mut out: ResMut<LastClockFrame>,
    ) {
        out.0 = ClockFrame {
            tick: tick.0,
            time_us: time.0,
            whole: (step.steps - u64::from(step.due)..step.steps).map(|i| i + 1).collect(),
            sub: (sub.steps - u64::from(sub.due)..sub.steps).collect(),
            left_us: (time.0 - step.last_micros.unwrap_or(0), time.0 - sub.last_micros.unwrap_or(0)),
            seen_whole: consumer.whole_steps(),
            seen_sub: consumer.sub_steps(),
        };
    }

    /// The real clock systems, time write first. Both step clocks are anchored at 0 (tick 1).
    /// [`SimStepClockPlugin`] does not itself order the sub-step clock after the time write.
    fn clock_app(speed: f32) -> App {
        let mut app = App::new();
        app.insert_resource(SimControlState { speed, ..Default::default() })
            .init_resource::<Time>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .init_resource::<SimStepClock>()
            .init_resource::<SimSubStepClock>()
            .init_resource::<LastClockFrame>()
            .add_systems(First, latch_sim_step)
            .add_systems(
                Update,
                (advance_sim_tick, advance_sim_step_clock, advance_sim_substep_clock, record_clock_frame)
                    .chain(),
            );
        clock_frame(&mut app, 0.0);
        app
    }

    fn clock_frame(app: &mut App, wall_secs: f32) -> ClockFrame {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(wall_secs));
        app.update();
        app.world().resource::<LastClockFrame>().0.clone()
    }

    fn ids(range: std::ops::Range<u64>) -> Vec<u64> {
        range.collect()
    }

    fn assert_step(seen: (u64, f32), id: u64, dt: f32) {
        assert_eq!(seen.0, id);
        assert!((seen.1 - dt).abs() < 1e-4, "step {id}: dt {} != {dt}", seen.1);
    }

    /// CURRENT POLICY, which PH-1 has decided to replace: whole steps past the 30-step cap are
    /// dropped, so one 32.5 s jump and 30 s + 2.5 s end with different whole-step histories.
    /// The sub-step clock drops nothing.
    #[test]
    fn clock_record_current_policy_ph1_replaces_one_jump_drops_whole_steps_past_the_cap() {
        // x5, so each frame stays under the 30 s wall-time clamp.
        let mut app = clock_app(5.0);
        let jump = clock_frame(&mut app, 6.5);
        assert_eq!((jump.tick, jump.time_us), (2, 32_500_000));
        assert_eq!(jump.whole, ids(1..31));
        assert_eq!(jump.sub, ids(0..162));
        assert_eq!(jump.left_us, (0, 100_000), "2.5 s of whole-step time is gone");
        assert_step(jump.seen_whole.unwrap(), 30, 30.0);
        assert_eq!(jump.seen_sub.len(), 1);
        assert_step(jump.seen_sub[0], 161, 32.4);
        let next = clock_frame(&mut app, 0.1);
        assert_eq!(next.whole, ids(0..0), "the dropped steps never come back");
        assert_eq!(next.left_us.0, 500_000);

        let mut app = clock_app(5.0);
        let first = clock_frame(&mut app, 6.0);
        assert_eq!((first.tick, first.time_us), (2, 30_000_000));
        assert_eq!(first.whole, ids(1..31));
        assert_eq!(first.sub, ids(0..150));
        assert_eq!(first.left_us, (0, 0));
        let second = clock_frame(&mut app, 0.5);
        assert_eq!((second.tick, second.time_us), (3, 32_500_000));
        assert_eq!(second.whole, vec![31, 32]);
        assert_eq!(second.sub, ids(150..162));
        assert_eq!(second.left_us, (500_000, 100_000));
        assert_step(second.seen_whole.unwrap(), 32, 2.0);
        assert_eq!(second.seen_sub.len(), 1);
        assert_step(second.seen_sub[0], 161, 2.4);
    }

    /// Pause and one manual step leave the fractional remainder alone; IDs stay contiguous.
    /// The manual step's five sub-steps are past the per-frame cap, so consumers get one folded
    /// step (PH-1 has decided on five in order).
    #[test]
    fn clock_record_pause_manual_step_resume_keeps_ids_and_remainder() {
        let mut app = clock_app(1.0);
        let run = clock_frame(&mut app, 2.5);
        assert_eq!((run.tick, run.time_us), (2, 2_500_000));
        assert_eq!(run.whole, vec![1, 2]);
        assert_eq!(run.sub, ids(0..12));
        assert_eq!(run.left_us, (500_000, 100_000));

        app.world_mut().resource_mut::<SimControlState>().paused = true;
        let paused = clock_frame(&mut app, 10.0);
        assert_eq!((paused.tick, paused.time_us), (2, 2_500_000));
        assert_eq!((paused.whole, paused.sub), (ids(0..0), ids(0..0)));
        assert_eq!(paused.left_us, (500_000, 100_000));

        app.world_mut().resource_mut::<SimControlState>().queue_steps(1);
        let step = clock_frame(&mut app, 10.0);
        assert_eq!((step.tick, step.time_us), (3, 2_500_000 + SIM_STEP_MICROS));
        assert_eq!(step.whole, vec![3]);
        assert_eq!(step.sub, ids(12..17));
        assert_eq!(step.left_us, (500_000, 100_000));
        assert_step(step.seen_whole.unwrap(), 3, 1.0);
        assert_eq!(step.seen_sub.len(), 1);
        assert_step(step.seen_sub[0], 16, 1.0);

        let refrozen = clock_frame(&mut app, 10.0);
        assert_eq!((refrozen.tick, refrozen.time_us), (3, 3_500_000));
        assert_eq!((refrozen.whole, refrozen.sub), (ids(0..0), ids(0..0)));

        app.world_mut().resource_mut::<SimControlState>().paused = false;
        let resumed = clock_frame(&mut app, 0.75);
        assert_eq!((resumed.tick, resumed.time_us), (4, 4_250_000));
        assert_eq!(resumed.whole, vec![4]);
        assert_eq!(resumed.sub, ids(17..21));
        assert_eq!(resumed.left_us, (250_000, 50_000));
        assert_eq!(resumed.seen_sub.iter().map(|s| s.0).collect::<Vec<_>>(), ids(17..21));
    }

    fn day_clock_app() -> App {
        let mut app = App::new();
        app.init_resource::<SimControlState>()
            .init_resource::<SimTimeMicros>()
            .init_resource::<SimDayClock>()
            .init_resource::<TimeOfDayRequest>()
            .add_systems(Update, publish_sim_day_clock);
        app
    }

    /// Publish the day clock at `sim_secs` and return (day, time of day).
    fn day_reading(app: &mut App, sim_secs: u64) -> (u64, f64) {
        app.world_mut().resource_mut::<SimTimeMicros>().0 = sim_secs * 1_000_000;
        app.update();
        let clock = app.world().resource::<SimDayClock>();
        (clock.day(), clock.time_of_day())
    }

    fn assert_reading(got: (u64, f64), day: u64, time_of_day: f64) {
        assert_eq!(got.0, day, "{got:?}");
        assert!((got.1 - time_of_day).abs() < 1e-9, "{got:?} != {time_of_day}");
    }

    /// On the default 2 h day a run reaches 23:48 after 4,740 s.
    #[test]
    fn clock_record_midnight_raises_the_day_once_with_continuous_time() {
        let mut app = day_clock_app();
        assert_reading(day_reading(&mut app, 4_740), 1, 119.0 / 120.0);
        assert_reading(day_reading(&mut app, 4_770), 1, 239.0 / 240.0);
        assert_reading(day_reading(&mut app, 4_830), 2, 1.0 / 240.0);
        assert_reading(day_reading(&mut app, 4_860), 2, 1.0 / 120.0);
    }

    #[test]
    fn clock_record_day_length_change_before_midnight_neither_jumps_nor_skips() {
        for len in [86_400_u64, 1_200] {
            let mut app = day_clock_app();
            assert_reading(day_reading(&mut app, 4_740), 1, 119.0 / 120.0);
            app.world_mut().resource_mut::<SimControlState>().day_length_secs = len;
            assert_reading(day_reading(&mut app, 4_740), 1, 119.0 / 120.0);
            assert_reading(day_reading(&mut app, 4_740 + len / 240), 1, 239.0 / 240.0);
            assert_reading(day_reading(&mut app, 4_740 + len / 80), 2, 1.0 / 240.0);
            assert_reading(day_reading(&mut app, 4_740 + len / 60), 2, 1.0 / 120.0);
        }
    }
}
