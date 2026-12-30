//! Per-frame CPU timings for Stage 5 / representation spine diagnosis (`PERF=1` or slow frames).
//!
//! **Wall vs instrumented:** `Time::delta_secs()` is the full frame (includes GPU present/wait).
//! Spine slots (`graph`, `merge`, `atm`, …) are scoped CPU in Update/PostUpdate. Phase stamps
//! (`cpu_pre_egui`, `cpu_egui`, `cpu_post_egui`) bracket the main schedule; `gpu_gap ≈ wall − cpu_*` isolates
//! render/extract/present. HUD buckets come from [`crate::gui::hud::FrameBudgetDiagnostics`].

use std::time::Instant;

use bevy::prelude::*;

use crate::dev::test_run_instrumentation::env_flag_once;

const PERF_SLOW_MS: f32 = 16.0;

/// Wall-clock phase stamps for the current frame (see module docs).
#[derive(Resource, Clone, Debug, Default)]
pub struct FrameWallClock {
    frame_start: Option<Instant>,
    pre_egui: Option<Instant>,
    post_egui: Option<Instant>,
    last: Option<Instant>,
    /// First → before egui pass (Update + early PostUpdate).
    pub cpu_pre_egui_ms: f32,
    /// Egui context pass + texture upload in PostUpdate.
    pub cpu_egui_ms: f32,
    /// After egui → end of Last (late PostUpdate hooks not in egui set).
    pub cpu_post_egui_ms: f32,
    /// `wall − (pre_egui + egui + post_egui)` — render extract, GPU, present, idle.
    pub gpu_gap_ms: f32,
}

impl FrameWallClock {
    fn reset_stamps(&mut self) {
        self.frame_start = Some(Instant::now());
        self.pre_egui = None;
        self.post_egui = None;
        self.last = None;
        self.cpu_pre_egui_ms = 0.0;
        self.cpu_egui_ms = 0.0;
        self.cpu_post_egui_ms = 0.0;
        self.gpu_gap_ms = 0.0;
    }

    fn ms_between(from: Option<Instant>, to: Option<Instant>) -> f32 {
        match (from, to) {
            (Some(a), Some(b)) => b.duration_since(a).as_secs_f32() * 1000.0,
            _ => 0.0,
        }
    }

    #[must_use]
    pub fn stamped_wall_ms(&self) -> f32 {
        Self::ms_between(self.frame_start, self.last)
    }

    pub(super) fn phase_samples(&self) -> Option<(f32, f32, f32)> {
        self.frame_start?;
        self.pre_egui?;
        self.post_egui?;
        self.last?;
        Some((
            Self::ms_between(self.frame_start, self.pre_egui),
            Self::ms_between(self.pre_egui, self.post_egui),
            Self::ms_between(self.post_egui, self.last),
        ))
    }

    fn finalize_phases(&mut self, wall_ms: f32, instrumented_ms: f32) {
        self.cpu_pre_egui_ms = Self::ms_between(self.frame_start, self.pre_egui);
        self.cpu_egui_ms = Self::ms_between(self.pre_egui, self.post_egui);
        self.cpu_post_egui_ms = Self::ms_between(self.post_egui, self.last);
        let stamped_wall_ms = self.stamped_wall_ms();
        // Bevy `Time::delta` caps near 250ms; instant stamps can exceed shell delta when
        // present/GPU blocks the main thread inside the pre-egui bracket.
        let effective_wall_ms = wall_ms.max(stamped_wall_ms);
        self.gpu_gap_ms = (effective_wall_ms - instrumented_ms).max(0.0);
    }
}

/// Sub-update CPU timings (preview / fire / streaming / map fit). Reset each frame in [`reset_frame_perf_counters`].
///
/// These explain otherwise-unattributed `cpu_pre_egui` without disturbing schedule-level [`FrameStallWatch`] checkpoints.
#[derive(Resource, Clone, Debug, Default)]
pub struct FrameUpdateAttrib {
    pub preview_cpu_raster_ms: f32,
    pub preview_gpu_present_ms: f32,
    /// BuildProfiles chain only (`attrib_fire_pipeline_before` → `after` at commit). Does **not**
    /// include Clusters/ProjectGpu/particles or unrelated Update work scheduled between fire sets.
    pub fire_pipeline_ms: f32,
    pub streaming_reconstruct_ms: f32,
    pub map_fit_validate_ms: f32,
    pub tile_storage_apply_ms: f32,
    pub viewport_sync_ms: f32,
    pub map_fit_sync_ms: f32,
    pub hud_egui_ms: f32,
    pub world_gen_ui_ms: f32,
    // PERF-INSTR-VFX-001: fire-pipeline constituent sub-timers (subdivide `fire_pipeline_ms`).
    // Measurement only — see `attrib_fire_build_view_*` / `attrib_fire_project_*` /
    // `attrib_fire_particles_*` markers in `fire_visual_extract.rs`.
    /// [`crate::render::build_fire_visual_frames_by_view`] (per-view extract / LOD rebuild).
    pub fire_build_view_ms: f32,
    /// [`crate::render::extraction::run_render_projection_graph`] (fire node CPU projection).
    pub fire_project_ms: f32,
    /// [`crate::render::pipelines::gpu_particles::emit_world_fire_particles_from_projection`] (WorldFireParticleFrame build).
    pub fire_particles_ms: f32,
}

/// RAII scope — always adds its time to the per-frame table the hitch detector reads
/// ([`crate::dev::perf_scope_frame_log`]); logs a `perf_scope` line only with `PERF=1`.
pub struct PerfScope {
    label: &'static str,
    start: Instant,
}

impl PerfScope {
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            label,
            start: Instant::now(),
        }
    }

    #[must_use]
    pub fn elapsed_ms(&self) -> f32 {
        self.start.elapsed().as_secs_f32() * 1000.0
    }
}

impl Drop for PerfScope {
    fn drop(&mut self) {
        let ms = self.elapsed_ms();
        crate::dev::perf_scope_frame_log::record_perf_scope(self.label, ms);
        // Slow scopes are reported once per hitch frame by `frame_hitch`, not one line per scope.
        if frame_perf_verbose() {
            info!(target: "perf_scope", "{} {ms:.2}ms", self.label);
            intra_update_stall_log(self.label, ms);
        }
    }
}

#[derive(Resource, Debug, Default)]
pub struct FrameAttribScratch {
    preview_cpu: Option<Instant>,
    preview_gpu: Option<Instant>,
    fire: Option<Instant>,
    streaming: Option<Instant>,
    // PERF-INSTR-VFX-001: fire-pipeline constituent start stamps.
    fire_build_view: Option<Instant>,
    fire_project: Option<Instant>,
    fire_particles: Option<Instant>,
}

#[inline]
pub fn intra_update_stall_log(label: &'static str, ms: f32) {
    if ms < PERF_SLOW_MS {
        return;
    }
    if !crate::dev::test_run_instrumentation::stall_terminal_logging_enabled() {
        return;
    }
    if !(frame_perf_verbose() || env_flag_once!("STALL")) {
        return;
    }
    info!(target: "stall", "STALL {label}: {ms:.2}ms");
}

pub fn attrib_preview_cpu_raster_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.preview_cpu = Some(Instant::now());
}

pub fn attrib_preview_cpu_raster_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.preview_cpu.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.preview_cpu_raster_ms = ms;
    intra_update_stall_log("upd_preview_cpu_raster", ms);
}

pub fn attrib_preview_gpu_present_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.preview_gpu = Some(Instant::now());
}

pub fn attrib_preview_gpu_present_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.preview_gpu.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.preview_gpu_present_ms = ms;
    intra_update_stall_log("upd_preview_gpu_present", ms);
}

pub fn attrib_fire_pipeline_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.fire = Some(Instant::now());
}

pub fn attrib_fire_pipeline_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.fire.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.fire_pipeline_ms = ms;
    intra_update_stall_log("upd_fire_pipeline", ms);
}

// --- PERF-INSTR-VFX-001: fire-pipeline constituent sub-timers ----------------------------------
// Mirror the `attrib_fire_pipeline_before/after` pattern, but bracket each constituent system so
// the `upd_attrib` line names WHICH fire sub-step owns the cost when many cells are active.
// Measurement only: these are pure marker systems (read/write scratch + attrib resources).

pub fn attrib_fire_build_view_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.fire_build_view = Some(Instant::now());
}

pub fn attrib_fire_build_view_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.fire_build_view.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.fire_build_view_ms = ms;
    intra_update_stall_log("upd_fire_build_view", ms);
}

pub fn attrib_fire_project_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.fire_project = Some(Instant::now());
}

pub fn attrib_fire_project_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.fire_project.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.fire_project_ms = ms;
    intra_update_stall_log("upd_fire_project", ms);
}

pub fn attrib_fire_particles_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.fire_particles = Some(Instant::now());
}

pub fn attrib_fire_particles_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.fire_particles.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.fire_particles_ms = ms;
    intra_update_stall_log("upd_fire_particles", ms);
}

pub fn attrib_streaming_reconstruct_before(scratch: Option<ResMut<FrameAttribScratch>>) {
    let Some(mut s) = scratch else {
        return;
    };
    s.streaming = Some(Instant::now());
}

pub fn attrib_streaming_reconstruct_after(
    scratch: Option<ResMut<FrameAttribScratch>>,
    attrib: Option<ResMut<FrameUpdateAttrib>>,
) {
    let (Some(mut s), Some(mut a)) = (scratch, attrib) else {
        return;
    };
    let Some(t0) = s.streaming.take() else {
        return;
    };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    a.streaming_reconstruct_ms = ms;
    intra_update_stall_log("upd_streaming_reconstruct", ms);
}

impl FrameUpdateAttrib {
    #[must_use]
    pub fn attrib_sum_ms(&self) -> f32 {
        // NOTE: `fire_build_view_ms` / `fire_project_ms` / `fire_particles_ms` are SUB-spans of
        // `fire_pipeline_ms` (already counted); do not add them here or the sum double-counts.
        self.preview_cpu_raster_ms
            + self.preview_gpu_present_ms
            + self.fire_pipeline_ms
            + self.streaming_reconstruct_ms
            + self.map_fit_validate_ms
            + self.tile_storage_apply_ms
            + self.viewport_sync_ms
            + self.map_fit_sync_ms
            + self.hud_egui_ms
            + self.world_gen_ui_ms
    }
}

fn record_attrib_ms(
    attrib: Option<ResMut<FrameUpdateAttrib>>,
    ms: f32,
    write: impl FnOnce(&mut FrameUpdateAttrib, f32),
    stall_label: &'static str,
) {
    if let Some(mut a) = attrib {
        write(&mut a, ms.max(0.0));
        intra_update_stall_log(stall_label, ms);
    }
}

/// Record elapsed ms into [`FrameUpdateAttrib::tile_storage_apply_ms`] when resources exist.
pub fn record_tile_storage_apply_ms(
    attrib: Option<ResMut<FrameUpdateAttrib>>,
    ms: f32,
) {
    record_attrib_ms(
        attrib,
        ms,
        |a, v| a.tile_storage_apply_ms = v,
        "streaming_tile_storage_apply",
    );
}

pub fn record_viewport_sync_ms(attrib: Option<ResMut<FrameUpdateAttrib>>, ms: f32) {
    record_attrib_ms(attrib, ms, |a, v| a.viewport_sync_ms = v, "viewport_sync");
}

pub fn record_map_fit_sync_ms(attrib: Option<ResMut<FrameUpdateAttrib>>, ms: f32) {
    record_attrib_ms(attrib, ms, |a, v| a.map_fit_sync_ms = v, "map_fit_sync");
}

/// Scoped timings accumulated each frame; emitted by [`emit_frame_perf_summary`].
#[derive(Resource, Clone, Debug, Default)]
pub struct FramePerf {
    pub frame_index: u64,
    pub world_repr_ms: f32,
    pub projection_graph_ms: f32,
    pub domain_merge_ms: f32,
    pub atmosphere_gpu_extract_ms: f32,
    pub readiness_ms: f32,
    pub tile_raster_ms: f32,
    /// Last tile raster pass only (0 when raster did not run this frame).
    pub tile_raster_ran: bool,
}

impl FramePerf {
    pub fn reset_frame_counters(&mut self) {
        self.world_repr_ms = 0.0;
        self.projection_graph_ms = 0.0;
        self.domain_merge_ms = 0.0;
        self.atmosphere_gpu_extract_ms = 0.0;
        self.readiness_ms = 0.0;
        self.tile_raster_ms = 0.0;
        self.tile_raster_ran = false;
    }

    #[must_use]
    pub fn spine_instr_ms(&self) -> f32 {
        self.projection_graph_ms + self.domain_merge_ms + self.atmosphere_gpu_extract_ms
    }

    #[must_use]
    pub fn instrumented_ms(&self) -> f32 {
        self.world_repr_ms
            + self.spine_instr_ms()
            + self.readiness_ms
            + if self.tile_raster_ran {
                self.tile_raster_ms
            } else {
                0.0
            }
    }
}

#[must_use]
pub fn frame_perf_verbose() -> bool {
    env_flag_once!("PERF") || env_flag_once!("STAGE5_VERBOSE")
}

/// When sim-spectrum quiet mode is on, structured capture goes to disk only.
#[must_use]
fn perf_terminal_suppressed() -> bool {
    crate::dev::test_run_instrumentation::instrumentation_quiet_terminal()
}





/// PERF-INSTR-VFX-001: gate for the minimap-panel-size writer trace (`MINIMAP_TRACE=1` or `PERF=1`).
/// Off by default so normal runs are not spammed.
#[must_use]
pub fn minimap_size_trace_enabled() -> bool {
    frame_perf_verbose() || env_flag_once!("MINIMAP_TRACE")
}

thread_local! {
    /// PERF-INSTR-VFX-001: per-writer-label last-seen `(x, y)` for the on-change minimap trace.
    static MINIMAP_SIZE_LAST: std::cell::RefCell<std::collections::HashMap<&'static str, (f32, f32)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// PERF-INSTR-VFX-001: log a minimap panel logical-size write, throttled to *on-change* per writer
/// label (a tiny thread-local cache of the last value seen for each label). Each line carries the
/// writer label so the next `--test vfx` run reveals which writer still grows the panel +2px/frame.
///
/// Measurement only — no behavior change. Callers do not manage state; the cache is internal.
pub fn trace_minimap_size_writer(writer: &'static str, x: f32, y: f32) {
    if !minimap_size_trace_enabled() {
        return;
    }
    let delta = MINIMAP_SIZE_LAST.with(|cell| {
        let mut map = cell.borrow_mut();
        let prev = map.get(writer).copied();
        let changed = match prev {
            Some((px, py)) => (px - x).abs() > 0.01 || (py - y).abs() > 0.01,
            None => true,
        };
        if !changed {
            return None;
        }
        map.insert(writer, (x, y));
        Some(prev.map(|(px, py)| (x - px, y - py)))
    });
    let Some(delta) = delta else {
        return;
    };
    match delta {
        Some((dx, dy)) => info!(
            target: "minimap_size",
            "MINIMAP_SIZE writer={writer} logical=({x:.2},{y:.2}) delta=({dx:.2},{dy:.2})"
        ),
        None => info!(
            target: "minimap_size",
            "MINIMAP_SIZE writer={writer} logical=({x:.2},{y:.2}) delta=init"
        ),
    }
}

pub fn record_frame_perf_ms(perf: &mut FramePerf, ms: f32, slot: FramePerfSlot) {
    let v = ms.max(0.0);
    match slot {
        FramePerfSlot::WorldRepr => perf.world_repr_ms = v,
        FramePerfSlot::ProjectionGraph => perf.projection_graph_ms = v,
        FramePerfSlot::DomainMerge => perf.domain_merge_ms = v,
        FramePerfSlot::AtmosphereExtract => perf.atmosphere_gpu_extract_ms = v,
        FramePerfSlot::Readiness => perf.readiness_ms = v,
        FramePerfSlot::TileRaster => perf.tile_raster_ms = v,
    }
    // Slots join the per-frame scope table so hitch lines can name them (WorldRepr already has a PerfScope).
    let label = match slot {
        FramePerfSlot::WorldRepr => return,
        FramePerfSlot::ProjectionGraph => "slot_projection_graph",
        FramePerfSlot::DomainMerge => "slot_domain_merge",
        FramePerfSlot::AtmosphereExtract => "slot_atmosphere_extract",
        FramePerfSlot::Readiness => "slot_readiness",
        FramePerfSlot::TileRaster => "slot_tile_raster",
    };
    crate::dev::perf_scope_frame_log::record_perf_scope(label, v);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramePerfSlot {
    WorldRepr,
    ProjectionGraph,
    DomainMerge,
    AtmosphereExtract,
    Readiness,
    TileRaster,
}

#[must_use]
pub fn scoped_ms<F: FnOnce()>(f: F) -> f32 {
    let t0 = Instant::now();
    f();
    t0.elapsed().as_secs_f32() * 1000.0
}

/// Run `f`, record elapsed ms into `perf` for `slot`, and return `f`'s value.
pub fn timed<F, R>(slot: FramePerfSlot, perf: &mut FramePerf, f: F) -> R
where
    F: FnOnce() -> R,
{
    let t0 = Instant::now();
    let out = f();
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    record_frame_perf_ms(perf, ms, slot);
    if slot == FramePerfSlot::TileRaster {
        perf.tile_raster_ran = true;
    }
    out
}

/// Like [`timed`] when `FramePerf` is optional (systems without `ResMut<FramePerf>`).
pub fn timed_opt<F, R>(slot: FramePerfSlot, perf: Option<&mut FramePerf>, f: F) -> R
where
    F: FnOnce() -> R,
{
    let t0 = Instant::now();
    let out = f();
    if let Some(perf) = perf {
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        record_frame_perf_ms(perf, ms, slot);
        if slot == FramePerfSlot::TileRaster {
            perf.tile_raster_ran = true;
        }
    }
    out
}

pub fn log_perf_phase(label: &str, ms: f32) {
    if frame_perf_verbose() {
        info!(target: "perf", "{label} {ms:.2}ms");
    }
}

pub fn reset_frame_perf_counters(
    mut perf: ResMut<FramePerf>,
    mut wall: ResMut<FrameWallClock>,
    mut attrib: ResMut<FrameUpdateAttrib>,
    mut scratch: ResMut<FrameAttribScratch>,
) {
    perf.reset_frame_counters();
    wall.reset_stamps();
    *attrib = FrameUpdateAttrib::default();
    *scratch = FrameAttribScratch::default();
}

pub fn stamp_frame_wall_pre_egui(mut wall: ResMut<FrameWallClock>) {
    wall.pre_egui = Some(Instant::now());
}

pub fn stamp_frame_wall_post_egui(mut wall: ResMut<FrameWallClock>) {
    wall.post_egui = Some(Instant::now());
}

pub(crate) fn stamp_frame_wall_last(mut wall: ResMut<FrameWallClock>) {
    wall.last = Some(Instant::now());
}

fn bucket_ms(budget: &crate::gui::hud::FrameBudgetDiagnostics, bucket: crate::gui::hud::FrameBudgetBucket) -> f32 {
    budget.buckets[bucket.index()].last_ms
}

/// `PERF_FRAME_CSV=<path>`: append one real (wall) frame delta per line, flushed every 120 frames.
/// Lightweight honest frame pacing for before/after runs — unlike the sim-spectrum JSONL it does not
/// perturb the frames it measures.
fn record_frame_csv(real_delta_secs: f32, frame_index: u64) {
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};
    static SINK: OnceLock<Option<Mutex<std::io::BufWriter<std::fs::File>>>> = OnceLock::new();
    let sink = SINK.get_or_init(|| {
        let path = std::env::var("PERF_FRAME_CSV").ok()?;
        std::fs::File::create(path)
            .ok()
            .map(|f| Mutex::new(std::io::BufWriter::new(f)))
    });
    let Some(sink) = sink else {
        return;
    };
    if let Ok(mut w) = sink.lock() {
        let _ = writeln!(w, "{frame_index},{:.3}", real_delta_secs * 1000.0);
        if frame_index.is_multiple_of(120) {
            let _ = w.flush();
        }
    }
}

pub fn emit_frame_perf_summary(
    real_time: Res<Time<Real>>,
    mut perf: ResMut<FramePerf>,
    mut wall: ResMut<FrameWallClock>,
    update_attrib: Option<Res<FrameUpdateAttrib>>,
    stall: Option<Res<crate::render::FrameStallWatch>>,
    shell: Option<Res<crate::gui::hud::ProductShellDiagnostics>>,
    budget: Option<Res<crate::gui::hud::FrameBudgetDiagnostics>>,
    raster_policy: Option<Res<crate::render::TileFallbackRasterPolicy>>,
) {
    perf.frame_index = perf.frame_index.wrapping_add(1);
    record_frame_csv(real_time.delta_secs(), perf.frame_index);
    let shell_wall_ms = shell
        .as_deref()
        .map(|d| d.last_frame_delta_secs.max(0.0) * 1000.0)
        .unwrap_or(0.0);
    let stamped_wall_ms = FrameWallClock::ms_between(wall.frame_start, wall.last);
    // Stamped wall ends at Last (before render/present). Prefer shell delta when GPU-bound.
    let wall_ms = if shell_wall_ms > stamped_wall_ms + 8.0 {
        shell_wall_ms
    } else if stamped_wall_ms > 0.05 {
        stamped_wall_ms
    } else {
        shell_wall_ms
    };
    let effective_wall_ms = wall_ms.max(stamped_wall_ms);

    let attrib_snap = update_attrib
        .as_deref()
        .cloned()
        .unwrap_or_default();
    let instrumented = perf.instrumented_ms();
    wall.finalize_phases(wall_ms, instrumented);
    let attrib_sum = attrib_snap.attrib_sum_ms();
    let budget_sum = budget.as_deref().map(budget_accounted_ms).unwrap_or(0.0);
    let gap_ms = (effective_wall_ms - instrumented).max(0.0);

    // The per-frame PERF breakdown is opt-in (`PERF=1`). Without it, slow frames are reported by
    // the rate-limited hitch detector (`frame_hitch`), so a slow build never logs every frame.
    if !frame_perf_verbose() || perf_terminal_suppressed() {
        return;
    }

    let raster_ms = if perf.tile_raster_ran {
        perf.tile_raster_ms
    } else {
        0.0
    };

    let mut line = format!(
        "PERF wall={:.2} instr={:.2} gap={:.2} | cpu_pre_egui={:.2} cpu_egui={:.2} cpu_post_egui={:.2} gpu_gap={:.2} | spine={:.2} world_repr={:.2} graph={:.2} merge={:.2} atm={:.2} readiness={:.2} raster={:.2}{} | upd_attrib sum={:.2} pv_cpu={:.2} pv_gpu={:.2} fire={:.2} stream={:.2} map_fit={:.2} hud={:.2} wgen={:.2} | fire_sub build_view={:.2} project={:.2} particles={:.2}",
        wall_ms,
        instrumented,
        gap_ms,
        wall.cpu_pre_egui_ms,
        wall.cpu_egui_ms,
        wall.cpu_post_egui_ms,
        wall.gpu_gap_ms,
        perf.spine_instr_ms(),
        perf.world_repr_ms,
        perf.projection_graph_ms,
        perf.domain_merge_ms,
        perf.atmosphere_gpu_extract_ms,
        perf.readiness_ms,
        raster_ms,
        if perf.tile_raster_ran { "" } else { " (idle)" },
        attrib_sum,
        attrib_snap.preview_cpu_raster_ms,
        attrib_snap.preview_gpu_present_ms,
        attrib_snap.fire_pipeline_ms,
        attrib_snap.streaming_reconstruct_ms,
        attrib_snap.map_fit_validate_ms,
        attrib_snap.hud_egui_ms,
        attrib_snap.world_gen_ui_ms,
        attrib_snap.fire_build_view_ms,
        attrib_snap.fire_project_ms,
        attrib_snap.fire_particles_ms,
    );

    if let Some(b) = budget.as_deref() {
        line.push_str(&format!(
            " | budget_sum={:.2} hud={:.2} overlay={:.2} raster_b={:.2} particles={:.2} residency={:.2} tex_reg={:.2} render_x={:.2}",
            budget_sum,
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::HudShell),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::OverlayComposition),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::MinimapRaster),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::ParticleUpload),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::ResidencyUpdates),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::GpuTextureRegistration),
            bucket_ms(b, crate::gui::hud::FrameBudgetBucket::RenderExtraction),
        ));
        let unbudgeted_egui = (wall.cpu_egui_ms - bucket_ms(b, crate::gui::hud::FrameBudgetBucket::HudShell)).max(0.0);
        if unbudgeted_egui >= 1.0 {
            line.push_str(&format!(" | egui_unbudgeted={:.2}", unbudgeted_egui));
        }
    }

    if let Some(p) = raster_policy.as_deref() {
        line.push_str(&format!(
            " | raster_cap={} minimap_cpu={}",
            p.chunks_per_frame,
            if p.cpu_minimap_pass { 1 } else { 0 }
        ));
    }

    if let Some(s) = stall.as_deref() {
        let sp = &s.spans;
        line.push_str(&format!(
            " | stall first+preupd={:.2} update={:.2} merge={:.2} post_main={:.2} post_vt={:.2} post→ready={:.2} ready={:.2} post_vt→egui={:.2} post→egui={:.2} egui={:.2} post_egui={:.2}",
            sp.first_to_preupdate_ms,
            sp.update_ms,
            sp.domain_merge_ms,
            sp.postupdate_main_ms,
            sp.postupdate_vt_ci_ms,
            sp.postupdate_to_readiness_ms,
            sp.readiness_ms,
            sp.post_vt_to_pre_egui_ms,
            sp.post_readiness_to_pre_egui_ms,
            sp.egui_ms,
            sp.post_egui_to_last_ms,
        ));
        if !s.segments.is_empty() {
            let detail: String = s
                .segments
                .iter()
                .map(|(l, ms)| format!("{l}:{ms:.1}"))
                .collect::<Vec<_>>()
                .join(",");
            line.push_str(&format!(" | stall_hits=[{detail}]"));
        }
        let to_map_ms = if sp.update_pre_map_camera_ms > 0.0 || sp.map_camera_chain_ms > 0.0 {
            sp.update_pre_map_camera_ms + sp.map_camera_chain_ms
        } else {
            sp.after_map_camera_smooth_ms
        };
        if sp.first_to_preupdate_ms > 0.5
            || to_map_ms > 0.5
            || sp.update_pre_map_camera_ms > 0.5
            || sp.map_camera_chain_ms > 0.5
            || sp.after_view_sync_ms > 0.5
            || sp.after_fire_build_ms > 0.5
            || sp.before_world_repr_ms > 0.5
            || sp.post_world_repr_ms > 0.5
            || sp.post_fire_project_ms > 0.5
            || sp.post_streaming_spine_ms > 0.5
        {
            line.push_str(&format!(
                " | upd_span preupd={:.2} pre_map={:.2} map_cam={:.2} to_map={:.2} map_view={:.2} view_fire={:.2} fire_repr={:.2} repr={:.2} fire_proj={:.2} stream_late={:.2}",
                sp.first_to_preupdate_ms,
                sp.update_pre_map_camera_ms,
                sp.map_camera_chain_ms,
                to_map_ms,
                sp.after_view_sync_ms,
                sp.after_fire_build_ms,
                sp.before_world_repr_ms,
                sp.post_world_repr_ms,
                sp.post_fire_project_ms,
                sp.post_streaming_spine_ms,
            ));
        }
    }


    info!(target: "perf", "{line}");

    const UX_SPIKE_MS: f32 = 250.0;
    if frame_perf_verbose() || wall_ms >= UX_SPIKE_MS {
        let preview_ms = attrib_snap.preview_cpu_raster_ms + attrib_snap.preview_gpu_present_ms;
        let streaming_ms = attrib_snap.streaming_reconstruct_ms;
        let repr_ms = perf.world_repr_ms + perf.spine_instr_ms();
        let raster_ms = if perf.tile_raster_ran {
            perf.tile_raster_ms
        } else {
            0.0
        };
        let update_ms = wall.cpu_pre_egui_ms;
        let egui_ms = wall.cpu_egui_ms;
        info!(
            target: "perf",
            "PERF frame={:.1}ms update={:.1}ms egui={:.1}ms preview={:.1}ms streaming={:.1}ms tile_apply={:.1}ms viewport={:.1}ms map_fit={:.1}ms repr={:.1}ms raster={:.1}ms",
            wall_ms,
            update_ms,
            egui_ms,
            preview_ms,
            streaming_ms,
            attrib_snap.tile_storage_apply_ms,
            attrib_snap.viewport_sync_ms,
            attrib_snap.map_fit_sync_ms,
            repr_ms,
            raster_ms,
        );
        let stall_hit = stall.and_then(|s| {
            let sp = &s.spans;
            let to_map_ms = if sp.update_pre_map_camera_ms > 0.0 || sp.map_camera_chain_ms > 0.0 {
                sp.update_pre_map_camera_ms + sp.map_camera_chain_ms
            } else {
                sp.after_map_camera_smooth_ms
            };
            s.segments
                .iter()
                .filter(|(label, _)| {
                    // Wall segment can include unordered Update work before map camera; prefer upd_span total.
                    *label != "after_map_camera_smooth"
                        || sp.update_pre_map_camera_ms <= 0.0
                        || sp.map_camera_chain_ms <= 0.0
                })
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                .map(|(label, ms)| {
                    if *label == "after_map_camera_smooth" && to_map_ms > *ms {
                        ("to_map_unordered".to_string(), to_map_ms)
                    } else {
                        (label.to_string(), *ms)
                    }
                })
        });
        let attrib_hit = [
            ("preview_cpu", attrib_snap.preview_cpu_raster_ms),
            ("preview_gpu", attrib_snap.preview_gpu_present_ms),
            ("streaming_apply", attrib_snap.streaming_reconstruct_ms),
            ("fire_pipeline", attrib_snap.fire_pipeline_ms),
            ("map_fit", attrib_snap.map_fit_validate_ms),
            ("tile_apply", attrib_snap.tile_storage_apply_ms),
            ("viewport_sync", attrib_snap.viewport_sync_ms),
            ("map_fit_sync", attrib_snap.map_fit_sync_ms),
            ("world_repr", perf.world_repr_ms),
            ("readiness", perf.readiness_ms),
        ]
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .filter(|(_, ms)| *ms >= UX_SPIKE_MS)
        .map(|(label, ms)| (label.to_string(), ms));
        if let Some((label, ms)) = stall_hit.or(attrib_hit) {
            info!(
                target: "stall",
                "STALL culprit={label} duration={ms:.1}ms frame={wall_ms:.1}ms",
            );
        }
    }
}

fn budget_accounted_ms(budget: &crate::gui::hud::FrameBudgetDiagnostics) -> f32 {
    crate::gui::hud::FrameBudgetBucket::ALL
        .iter()
        .map(|b| bucket_ms(budget, *b))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finalize_phases_attributes_gpu_when_delta_capped() {
        let t0 = Instant::now();
        let mut wall = FrameWallClock {
            frame_start: Some(t0),
            pre_egui: Some(t0 + std::time::Duration::from_millis(220)),
            post_egui: Some(t0 + std::time::Duration::from_millis(222)),
            last: Some(t0 + std::time::Duration::from_millis(224)),
            ..Default::default()
        };
        wall.finalize_phases(250.0, 1.5);
        assert!(
            wall.gpu_gap_ms > 200.0,
            "expected GPU/present wait, got gpu_gap_ms={}",
            wall.gpu_gap_ms
        );
    }

    #[test]
    fn update_attrib_sum_aggregates_buckets() {
        let a = FrameUpdateAttrib {
            preview_cpu_raster_ms: 1.0,
            preview_gpu_present_ms: 2.0,
            fire_pipeline_ms: 3.0,
            streaming_reconstruct_ms: 4.0,
            map_fit_validate_ms: 5.0,
            tile_storage_apply_ms: 1.0,
            viewport_sync_ms: 0.5,
            map_fit_sync_ms: 0.5,
            hud_egui_ms: 6.0,
            world_gen_ui_ms: 7.0,
            // Fire sub-spans are slices of `fire_pipeline_ms` and intentionally excluded from the sum.
            fire_build_view_ms: 1.5,
            fire_project_ms: 1.0,
            fire_particles_ms: 0.5,
        };
        assert!((a.attrib_sum_ms() - 30.0).abs() < f32::EPSILON);
    }
}

pub struct FramePerfPlugin;

impl Plugin for FramePerfPlugin {
    fn build(&self, app: &mut App) {
        // `GPU_PASS_DIAG=1`: per-render-pass GPU/CPU time (timestamp queries) logged once a second.
        // Measurement only — answers "is a GPU pass the real cost behind the present wait?".
        let log_passes = env_flag_once!("GPU_PASS_DIAG");
        let dump_passes = crate::dev::test_run_instrumentation::env_flag("RUST_ENGINE_SIM_DUMP");
        if log_passes || dump_passes {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
            if log_passes {
                app.add_plugins(bevy::diagnostic::LogDiagnosticsPlugin::default());
            }
            if !app.is_plugin_added::<bevy::diagnostic::FrameTimeDiagnosticsPlugin>() {
                app.add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default());
            }
        }
        app.init_resource::<FramePerf>()
            .init_resource::<FrameWallClock>()
            .init_resource::<super::frame_hitch::FrameHitchLog>()
            .init_resource::<super::frame_hitch::ScopeMsAccum>()
            .init_resource::<FrameUpdateAttrib>()
            .init_resource::<FrameAttribScratch>()
            .add_systems(First, reset_frame_perf_counters)
            .add_systems(
                PostUpdate,
                (
                    stamp_frame_wall_pre_egui
                        .after(crate::render::stall_pre_egui)
                        ,
                    stamp_frame_wall_post_egui,
                ),
            )
            .add_systems(
                Last,
                (
                    stamp_frame_wall_last,
                    crate::gui::hud::finalize_frame_budget_diagnostics,
                    emit_frame_perf_summary,
                    super::frame_hitch::detect_frame_hitches,
                )
                    .chain(),
            );
    }
}
