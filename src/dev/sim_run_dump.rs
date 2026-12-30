//! One sim-run dump. Counts only — no `green` field.
//!
//! Score with `python tools/sim_review/score_dump.py`. Do not treat `*_live.json`
//! refresh writers as a run. Every number is read from the authoritative resource or
//! component that owns it; the only state kept here is run-over-run accumulation
//! (first/last/min/max series, AI decision tallies, frame times).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::app::AppExit;
use bevy::prelude::*;
use serde_json::{json, Value};

use crate::engine::EngineLaunchArgs;
use crate::render::probes::frame_hitch::STALL_MS;
use crate::render::{FrameHitchLog, HitchRecord};
use crate::systems::sim_control::SimTick;

pub const SIM_RUN_DUMP_JSON: &str = "debug_runs/sim_run_dump.json";
pub const SIM_RUN_DUMP_SCHEMA: &str = "sim_run_dump_v2";

/// Per-domain dump sections (CQ-68). Reporters write keys; the JSON writer reads only this.
#[derive(Resource, Debug, Default)]
pub struct SimRunDump {
    pub sections: BTreeMap<&'static str, Value>,
}

impl SimRunDump {
    pub fn put_value(&mut self, key: &'static str, value: Value) {
        self.sections.insert(key, value);
    }

    pub fn take(&mut self, key: &str) -> Option<Value> {
        self.sections.remove(key)
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.sections.get(key)
    }

    pub fn clear(&mut self) {
        self.sections.clear();
    }
}

/// Armed when a dump sample is due this frame (CQ-68).
#[derive(Resource, Debug, Default)]
pub struct SimDumpArm {
    pub due: bool,
    pub exiting: bool,
    pub tick: u64,
}

/// Debug-only set for per-domain dump reporters (CQ-68).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimDumpSet;

/// Ticks between dumps early in a run, and at most.
const DUMP_STRIDE_TICKS: u64 = 30;
const DUMP_STRIDE_MAX_TICKS: u64 = 300;

/// Ticks to the next dump. The recorded tracks grow with the run, so a dump costs more the longer
/// it has run; spacing them out keeps the measured frames about the game, not about the dump.
fn dump_stride_ticks(tick: u64) -> u64 {
    (tick / 20).clamp(DUMP_STRIDE_TICKS, DUMP_STRIDE_MAX_TICKS)
}
/// Frames skipped before frame-time sampling starts (world gen / shader warm-up) ...
const PERF_WARMUP_FRAMES: u64 = 120;
/// ... and at least this much wall time, so a fast release build is not sampled while still loading.
const PERF_WARMUP_SECS: f32 = 10.0;
const PERF_SAMPLE_CAP: usize = 50_000;
/// Worst hitch frames kept for the dump (by frame time).
const PERF_WORST_HITCHES: usize = 12;
/// Points in the downsampled frame-time series the dashboard draws.
const PERF_SERIES_POINTS: usize = 240;
const HISTORY_CAP: usize = 400;
/// A cell counts as held by the slot with the highest control when it exceeds this.
pub(crate) const TERRITORY_CONTROL_MIN: f32 = 0.5;

/// first / last / min / max of one counter across the run.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Series {
    first: Option<f64>,
    last: f64,
    min: f64,
    max: f64,
}

impl Series {
    fn push(&mut self, v: f64) {
        if self.first.is_none() {
            self.first = Some(v);
            self.min = v;
            self.max = v;
        }
        self.last = v;
        self.min = self.min.min(v);
        self.max = self.max.max(v);
    }

    fn json(&self) -> Value {
        json!({ "first": self.first.unwrap_or(0.0), "last": self.last, "min": self.min, "max": self.max })
    }
}

/// What one AI slot has done so far, tallied from newly logged decision records.
#[derive(Clone, Debug, Default)]
pub(crate) struct AiTally {
    pub(crate) last_seen_tick: Option<u64>,
    pub(crate) decisions: u64,
    pub(crate) orders_logistics: u64,
    pub(crate) orders_deployment: u64,
    pub(crate) orders_build: u64,
    pub(crate) last_goal: String,
}

#[derive(Resource, Debug)]
pub struct SimRunDumpState {
    pub(crate) last_tick: u64,
    pub(crate) series: BTreeMap<&'static str, Series>,
    pub(crate) territory_first: BTreeMap<u8, u32>,
    pub(crate) prev_ever_burning: u64,
    pub(crate) ignited_cells_cum: u64,
    pub(crate) ai: BTreeMap<u8, AiTally>,
    pub(crate) frame_ms: Vec<f32>,
    pub(crate) measured_frame_count: u64,
    pub(crate) measured_wall_ms: f64,
    pub(crate) frames_seen: u64,
    pub(crate) first_frame_at: Option<std::time::Instant>,
    pub(crate) hitches: u64,
    pub(crate) stalls: u64,
    pub(crate) worst_hitches: Vec<HitchRecord>,
    pub(crate) history: Vec<Value>,
}

impl Default for SimRunDumpState {
    fn default() -> Self {
        Self {
            last_tick: u64::MAX,
            series: BTreeMap::new(),
            territory_first: BTreeMap::new(),
            prev_ever_burning: 0,
            ignited_cells_cum: 0,
            ai: BTreeMap::new(),
            frame_ms: Vec::new(),
            measured_frame_count: 0,
            measured_wall_ms: 0.0,
            frames_seen: 0,
            first_frame_at: None,
            hitches: 0,
            stalls: 0,
            worst_hitches: Vec::new(),
            history: Vec::new(),
        }
    }
}

impl SimRunDumpState {
    pub(crate) fn track(&mut self, key: &'static str, v: f64) {
        self.series.entry(key).or_default().push(v);
    }

    pub(crate) fn series_json(&self, key: &str) -> Value {
        self.series.get(key).map_or_else(|| Series::default().json(), Series::json)
    }

    /// One frame, `elapsed_secs` after the first one seen. Past [`PERF_SAMPLE_CAP`] only the
    /// retained percentile samples stop growing; wall time, frames and hitches keep counting.
    fn record_frame(&mut self, elapsed_secs: f32, wall_ms: f32, hitch: Option<HitchRecord>) {
        self.frames_seen += 1;
        if self.frames_seen <= PERF_WARMUP_FRAMES || elapsed_secs < PERF_WARMUP_SECS {
            return;
        }
        self.measured_frame_count += 1;
        self.measured_wall_ms += f64::from(wall_ms);
        if self.frame_ms.len() < PERF_SAMPLE_CAP {
            self.frame_ms.push(wall_ms);
        }
        let Some(rec) = hitch else {
            return;
        };
        self.hitches += 1;
        if rec.dt_ms >= STALL_MS {
            self.stalls += 1;
        }
        let worst = &mut self.worst_hitches;
        if worst.len() < PERF_WORST_HITCHES {
            worst.push(rec);
        } else if let Some(min) = worst.iter_mut().min_by(|a, b| a.dt_ms.total_cmp(&b.dt_ms)) {
            if rec.dt_ms > min.dt_ms {
                *min = rec;
            }
        }
        worst.sort_by(|a, b| b.dt_ms.total_cmp(&a.dt_ms));
    }

    /// Frame-time stats after warm-up, hitch counts (threshold from [`FrameHitchLog`]), the worst
    /// hitch frames with their top `PerfScope`s, and a downsampled series for the dashboard.
    pub(crate) fn perf_json(&self, hitch: Option<&FrameHitchLog>) -> Value {
        let build = if cfg!(debug_assertions) { "debug" } else { "release" };
        let threshold = hitch.map_or(0.0, |h| h.threshold_ms);
        if self.frame_ms.is_empty() {
            return json!({ "build": build, "samples": 0, "measured_frames": 0, "dropped_samples": 0, "avg_ms": 0.0, "p50_ms": 0.0, "p95_ms": 0.0,
                "p99_ms": 0.0, "max_ms": 0.0,
                "frame_ms": hitch.map_or(0.0, |h| h.last_frame_ms),
                "hitch_threshold_ms": threshold, "hitches": 0, "stalls": 0,
                "hitches_per_min": 0.0, "worst_hitches": [], "series_avg_ms": [], "series_max_ms": [],
                "performance_windows_enabled": hitch.map(|_| crate::render::probes::frame_hitch::performance_windows_enabled()),
                "performance_windows": hitch.and_then(FrameHitchLog::performance_snapshot) });
        }
        let mut s = self.frame_ms.clone();
        s.sort_by(f32::total_cmp);
        let total_ms = s.iter().sum::<f32>();
        let avg = total_ms / s.len() as f32;
        let q = |f: f32| s[((s.len() - 1) as f32 * f) as usize];
        let bin = self.frame_ms.len().div_ceil(PERF_SERIES_POINTS).max(1);
        let (series_avg, series_max): (Vec<f32>, Vec<f32>) = self
            .frame_ms
            .chunks(bin)
            .map(|c| (c.iter().sum::<f32>() / c.len() as f32, c.iter().copied().fold(0.0, f32::max)))
            .unzip();
        let worst: Vec<Value> = self
            .worst_hitches
            .iter()
            .map(|h| {
                json!({
                    "frame": h.frame,
                    "dt_ms": h.dt_ms,
                    "main_ms": h.main_ms,
                    "outside_main_ms": h.outside_main_ms,
                    "tick": h.sim_tick,
                    "scoped_sum_ms": h.scoped_sum_ms,
                    "unscoped_main_ms": h.unscoped_main_ms,
                    "cpu_pre_egui_ms": h.cpu_pre_egui_ms,
                    "cpu_egui_ms": h.cpu_egui_ms,
                    "cpu_post_egui_ms": h.cpu_post_egui_ms,
                    "gpu_gap_ms": h.gpu_gap_ms,
                    "post_render_gap_ms": h.post_render_gap_ms,
                    "unattributed_gap_ms": h.unattributed_gap_ms,
                    "update_ms": h.update_ms,
                    "before_world_repr_ms": h.before_world_repr_ms,
                    "scopes": h.scopes.iter().filter(|(l, _)| !l.is_empty())
                        .map(|(l, ms)| json!({ "label": l, "ms": ms })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "build": build,
            "samples": s.len(),
            "measured_frames": self.measured_frame_count,
            "dropped_samples": self.measured_frame_count.saturating_sub(s.len() as u64),
            "measured_wall_ms": self.measured_wall_ms,
            "avg_ms": avg,
            "p50_ms": q(0.50),
            "p95_ms": q(0.95),
            "p99_ms": q(0.99),
            "max_ms": s[s.len() - 1],
            // DX-1: last wall frame (always filled after the first hitch sample, even when history is empty).
            "frame_ms": hitch.map_or(0.0, |h| h.last_frame_ms),
            "hitch_threshold_ms": threshold,
            "hitches": self.hitches,
            "stalls": self.stalls,
            "hitches_per_min": self.hitches as f64 / (self.measured_wall_ms / 60_000.0).max(1e-3),
            "worst_hitches": worst,
            "series_avg_ms": series_avg,
            "series_max_ms": series_max,
            "performance_windows_enabled": hitch.map(|_| crate::render::probes::frame_hitch::performance_windows_enabled()),
            "performance_windows": hitch.and_then(FrameHitchLog::performance_snapshot),
        })
    }
}

/// Dump writes **only** in debug builds (or release built with the non-default `sim_dump` feature,
/// for `playcheck.py --release`) when `RUST_ENGINE_SIM_DUMP=1`. Shipped release binaries never
/// collect or write a dump. The env var is read once.
#[must_use]
pub fn sim_dump_enabled(_launch: Option<&EngineLaunchArgs>) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    (cfg!(debug_assertions) || cfg!(feature = "sim_dump"))
        && *ON.get_or_init(|| env_on("RUST_ENGINE_SIM_DUMP"))
}

fn env_on(key: &str) -> bool {
    std::env::var(key)
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}


pub(crate) fn push_history(state: &mut SimRunDumpState, entry: Value) {
    state.history.push(entry);
    if state.history.len() > HISTORY_CAP {
        let mut i = 0usize;
        state.history.retain(|_| {
            i += 1;
            i % 2 == 1
        });
    }
}

/// The write in progress, if any.
static DUMP_WRITER: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// Write the dump on its own thread, so the game does not stand still for it. `wait`: the game is
/// closing, so the file must be complete before this returns. While a write is still going the new
/// dump is skipped (`false`), unless waiting.
pub(crate) fn write_dump_in_background(body: Value, wait: bool) -> bool {
    let mut writer = DUMP_WRITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(busy) = writer.take() {
        if !wait && !busy.is_finished() {
            *writer = Some(busy);
            return false;
        }
        let _ = busy.join();
    }
    if wait {
        return write_dump_files(body);
    }
    *writer = Some(std::thread::spawn(move || {
        write_dump_files(body);
    }));
    true
}

fn write_dump_files(mut stamped: Value) -> bool {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let seed = stamped.get("seed").and_then(|v| v.as_u64()).unwrap_or(0);
    let tick = stamped.get("tick").and_then(|v| v.as_u64()).unwrap_or(0);
    let run_id = format!("{epoch}-s{seed}-t{tick}");
    if let Some(obj) = stamped.as_object_mut() {
        obj.insert("run_id".into(), json!(run_id));
        obj.insert("written_at_epoch_secs".into(), json!(epoch));
    }
    let Ok(text) = serde_json::to_string(&stamped) else {
        return false;
    };
    let root = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let latest = root.join(SIM_RUN_DUMP_JSON);
    if let Some(dir) = latest.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::write(&latest, &text).is_err() {
        return false;
    }
    // One archive file per run (overwritten each dump), not one per 30-tick write.
    static RUN_START: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let start = *RUN_START.get_or_init(|| epoch);
    let archive_dir = root.join("debug_runs").join("sim_runs");
    let _ = fs::create_dir_all(&archive_dir);
    let _ = fs::write(archive_dir.join(format!("{start}-s{seed}.json")), text);
    true
}


/// Frame wall time from the hitch detector (end of `Last` to end of `Last`, uncapped); counted after
/// warm-up. Sampled every frame, not per dump. Hitch frames after warm-up are counted and the
/// worst ones kept with their top `PerfScope`s.
fn sample_frame_time(hitch: Option<Res<FrameHitchLog>>, mut state: ResMut<SimRunDumpState>) {
    if !sim_dump_enabled(None) {
        return;
    }
    let Some(hitch) = hitch else {
        return;
    };
    let elapsed = state.first_frame_at.get_or_insert_with(std::time::Instant::now).elapsed();
    state.record_frame(elapsed.as_secs_f32(), hitch.last_frame_ms, hitch.this_frame);
}

fn arm_sim_dump(
    tick: Res<SimTick>,
    launch: Option<Res<EngineLaunchArgs>>,
    exit: MessageReader<AppExit>,
    mut arm: ResMut<SimDumpArm>,
    mut dump: ResMut<SimRunDump>,
    state: Res<SimRunDumpState>,
) {
    arm.due = false;
    arm.exiting = false;
    arm.tick = tick.0;
    if !sim_dump_enabled(launch.as_deref()) {
        return;
    }
    let exiting = !exit.is_empty();
    let due = exiting
        || (tick.0 >= 8
            && (state.last_tick == u64::MAX
                || tick.0.saturating_sub(state.last_tick) >= dump_stride_ticks(tick.0)));
    if !due {
        return;
    }
    arm.due = true;
    arm.exiting = exiting;
    dump.clear();
}

pub struct SimRunDumpPlugin;

impl Plugin for SimRunDumpPlugin {
    fn build(&self, app: &mut App) {
        if !cfg!(debug_assertions) && !cfg!(feature = "sim_dump") {
            return;
        }
        #[cfg(debug_assertions)]
        {
            super::refinery_attack::install(app);
            super::cargo_attack::install(app);
        }
        use super::sim_run_dump_reporters as r;
        #[cfg(feature = "perf_spans")]
        app.add_systems(
            Last,
            super::sim_run_dump_reporters::dump_asset_churn_section.in_set(SimDumpSet).after(arm_sim_dump),
        );
        app.add_systems(Last, r::dump_control_relax_section.in_set(SimDumpSet).after(arm_sim_dump));
        app.add_plugins(super::sim_run_dump_weather::WeatherDumpPlugin);
        app.add_plugins(super::sim_run_dump_trucks::TruckTrackDumpPlugin);
        app.add_plugins(super::sim_run_dump_rail::RailTrackDumpPlugin);
        app.add_plugins(super::sim_run_dump_fidelity::FidelityDumpPlugin);
        app.add_plugins(super::sim_run_dump_massing::PresentationDumpPlugin);
        if super::sim_run_dump_save::dump_save_enabled() {
            use super::sim_run_dump_save as save;
            app.add_plugins(save::PlaySaveDumpPlugin);
            app.add_systems(
                Last,
                save::dump_play_save_section.in_set(SimDumpSet).after(arm_sim_dump),
            );
        }
        app.init_resource::<SimRunDumpState>()
            .init_resource::<SimRunDump>()
            .init_resource::<SimDumpArm>()
            .add_systems(Startup, super::sim_run_dump_water_layers::clear_water_layers_dir_system)
            .init_resource::<super::sim_run_dump_power::PowerStageSnapBook>()
            .init_resource::<super::sim_run_dump_operations::OperationsStageSnapBook>()
            .init_resource::<super::sim_run_dump_chain::ChainHistory>()
            .add_systems(
                Last,
                (
                    sample_frame_time
                        .after(crate::render::probes::frame_hitch::detect_frame_hitches),
                    arm_sim_dump.after(sample_frame_time),
                    (
                        (r::dump_series_sections, super::sim_run_dump_operations::dump_operations),
                        r::dump_construction_section,
                        r::dump_vegetation_section,
                        r::dump_canopy_section,
                        r::dump_voxel_camera_section,
                        r::dump_economy_section,
                        r::dump_logistics_section,
                        r::dump_ai_section,
                        r::dump_combat_section,
                        r::dump_fire_section,
                        r::dump_fire_chain_section,
                        super::sim_run_dump_dam_flood::dump_dam_flood_section,
                        super::sim_run_dump_dam_flood::dump_dam_sites_section,
                        (
                            super::sim_run_dump_dam_flood::dump_dam_flood_history_section,
                            super::sim_run_dump_dam_flood::dump_dam_flood_extended_section,
                        ),
                        super::sim_run_dump_fire_strike::dump_fire_strike_section,
                        super::sim_run_dump_quadrants::dump_quadrants_section,
                        super::sim_run_dump_roads::dump_roads_section,
                        super::sim_run_dump_roads::dump_corridor_links_section,
                        super::sim_run_dump_roads::dump_truck_yards_section,
                        super::sim_run_dump_rubble::dump_rubble_section,
                    )
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    // Roads, traffic and rail (PLAN-ROADS-v1): one system per domain.
                    (
                        super::sim_run_dump_traffic::dump_corridor_works_section,
                        super::sim_run_dump_traffic::dump_road_flow_section,
                        super::sim_run_dump_traffic::dump_offroad_field_section,
                        super::sim_run_dump_traffic::dump_track_wear_section,
                        super::sim_run_dump_traffic::dump_rail_section,
                        super::sim_run_dump_legs::dump_logistics_legs_section,
                        super::sim_run_dump_legs::dump_road_graph_section,
                        super::sim_run_dump_trucks::dump_truck_track_section,
                        super::sim_run_dump_trucks::dump_truck_stuck_section,
                        super::sim_run_dump_rail::dump_rail_track_section,
                        dump_studio_package,
                        super::sim_run_dump_power::dump_power_section,
                        super::sim_run_dump_power::dump_power_flow_section,
                        super::sim_run_dump_power::dump_power_stages_section,
                        super::sim_run_dump_operations::dump_operations_stages_section,
                    )
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    super::sim_run_dump_traffic::dump_blocked_haul_section
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    super::sim_run_dump_power::snap_power_stages_on_mark_system,
                    super::sim_run_dump_power::dump_ai_plant_spots_section
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    super::sim_run_dump_operations::snap_operations_stages_on_mark_system,
                    super::sim_run_dump_ecology_flood::dump_ecology_flood_section
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    (
                        super::sim_run_dump_construction::dump_construction_sites_section,
                        super::sim_run_dump_construction::dump_site_repairs_section,
                        super::sim_run_dump_ground_jobs::dump_ground_jobs_section,
                        super::sim_run_dump_air_defense::dump_air_defense_section,
                        r::dump_faction_looks_section,
                        r::dump_drone_inventory_section,
                        super::sim_run_dump_evidence::dump_road_sections_section,
                        super::sim_run_dump_evidence::dump_road_route_times_section,
                        super::sim_run_dump_evidence::dump_water_release_flows_section,
                    )
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    (
                        super::sim_run_dump_roads::dump_ai_road_actions_section,
                        super::sim_run_dump_trucks::dump_truck_activity_section,
                        super::sim_run_dump_trucks::dump_yard_occupancy_section,
                        super::sim_run_dump_trucks::dump_truck_standing_section,
                        super::sim_run_dump_trucks::dump_ai_lot_requests_section,
                        super::sim_run_dump_trucks::dump_truck_flicker_section,
                    )
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    super::sim_run_dump_power_lights::dump_power_lights_section
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    dump_day_clock.in_set(SimDumpSet).after(arm_sim_dump),
                    super::sim_run_dump_front::dump_front_supply_section
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    // Chain timeline reads the sections above (collected dump only).
                    super::sim_run_dump_chain::dump_chain_history_section
                        .in_set(SimDumpSet)
                        .after(super::sim_run_dump_front::dump_front_supply_section)
                        .after(super::sim_run_dump_power::dump_power_section)
                        .after(super::sim_run_dump_power::dump_power_flow_section)
                        .after(super::sim_run_dump_traffic::dump_road_flow_section)
                        .after(super::sim_run_dump_rubble::dump_rubble_section)
                        .after(r::dump_economy_section)
                        .after(r::dump_logistics_section)
                        .after(r::dump_combat_section),
                    // Lane M measure (DX-1 / PH-0).
                    (
                        r::dump_pixel_world_measure_section,
                        (
                            super::sim_run_dump_water_layers::dump_water_layers_sim_system,
                            super::sim_run_dump_water_layers::dump_water_layers_ground_system,
                            super::sim_run_dump_water_layers::dump_water_layers_view_system,
                            super::sim_run_dump_water_layers::dump_dam_line_section,
                            super::sim_run_dump_water_layers::dump_minimap_water_peak_section,
                        ),
                        r::dump_water_render_section,
                        r::dump_water_rivers_section,
                        r::dump_terrain_sync_section,
                        r::dump_system_ms_section,
                        r::dump_system_span_section,
                    )
                        .in_set(SimDumpSet)
                        .after(arm_sim_dump),
                    r::dump_world_envelope_section
                        .in_set(SimDumpSet)
                        .after(r::dump_construction_section)
                        .after(r::dump_economy_section)
                        .after(r::dump_logistics_section)
                        .after(r::dump_combat_section)
                        .after(r::dump_fire_section)
                        .after(r::dump_series_sections),
                    r::flush_sim_run_dump.after(SimDumpSet),
                ),
            );
    }
}

fn dump_studio_package(
    arm: Res<SimDumpArm>,
    packages: Option<Res<crate::render::pixel_world::studio_package::StudioPackageBook>>,
    plot: Option<Res<crate::scenario::studio_plot::StudioPlotScene>>,
    sites: Query<(
        &crate::strategic::PlannedSite,
        &crate::strategic::SiteFootprint,
        Option<&crate::strategic::SitePackagePin>,
        Option<&crate::construction::studio_entrance::SiteEntrances>,
    )>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due { return; }
    if let Some(plot) = plot {
        dump.put_value("studio_plot_placements", json!(plot.placements));
    }
    if let Some(packages) = packages {
        dump.put_value("studio_package", serde_json::json!(packages.reports));
        let mut placed = BTreeMap::new();
        for (site, footprint, pin, entrances) in &sites {
            let Some(catalog_id) = &site.catalog_id else { continue };
            let package_id = crate::construction::building_definitions::studio_package_id(catalog_id);
            if !packages.reports.contains_key(package_id) && entrances.is_none() {
                continue;
            }
            let mut tiles: Vec<_> = footprint.tiles.iter().map(|tile| [tile.x, tile.y]).collect();
            tiles.sort_unstable();
            let authored_access = entrances.and_then(|entrances| entrances.authored_access()).map(|access| {
                json!({
                    "doors": access.doors.len(),
                    "ties": access.ties.len(),
                    "routes": access.routes.len(),
                    "pads": access.pads.len(),
                })
            });
            placed.insert(site.site_id.0, json!({
                "site_id": site.site_id.0,
                "catalog_id": catalog_id,
                "package_id": package_id,
                "revision": pin.map(|pin| pin.package_revision),
                "origin": [site.origin.x, site.origin.z],
                "occupied_tiles": tiles,
                "quarter_turns": site.placement.as_ref().map(|pose| pose.rotation_quarter_turns),
                "mirror_x": site.placement.as_ref().map(|pose| pose.mirror_x),
                "authored_access": authored_access,
            }));
        }
        dump.put_value("studio_placements", json!(placed.into_values().collect::<Vec<_>>()));
    }
}

/// Section `day_clock`: the game clock the HUD, sun and lamps read, so a capture can prove which
/// hour it shows (e.g. after the Studio plot's accelerated feed startup).
fn dump_day_clock(
    arm: Res<SimDumpArm>,
    clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due { return; }
    if let Some(clock) = clock {
        dump.put_value("day_clock", day_clock_section(&clock));
    }
}

fn day_clock_section(clock: &crate::systems::sim_control::SimDayClock) -> serde_json::Value {
    serde_json::json!({
        "clock_secs_of_day": clock.clock_secs() % crate::systems::sim_control::SIM_DAY_SECS,
        "day": clock.day(),
        "day_length_secs": clock.day_length_secs(),
    })
}

#[cfg(test)]
mod day_clock_tests {
    use super::day_clock_section;
    use crate::systems::sim_control::SimDayClock;

    #[test]
    fn day_clock_section_reports_the_face_reading() {
        // 2 h day: 50 min of sim time after the 08:00 start is 18:00 on day 1.
        let clock = SimDayClock::at(3_000_000_000, 7_200);
        let v = day_clock_section(&clock);
        // The 08:00 start (1/3 day) is not exact in f64; the face reading truncates.
        let secs = v["clock_secs_of_day"].as_u64().unwrap();
        assert!(secs.abs_diff(18 * 3600) <= 1, "{secs}");
        assert_eq!(v["day"], 1);
        assert_eq!(v["day_length_secs"], 7_200);
        // 18 h later: 12:00 on day 2.
        let v = day_clock_section(&SimDayClock::at(3_000_000_000 + 5_400_000_000, 7_200));
        assert!(v["clock_secs_of_day"].as_u64().unwrap().abs_diff(12 * 3600) <= 1);
        assert_eq!(v["day"], 2);
    }
}

#[cfg(test)]
mod perf_sample_tests {
    use super::*;

    fn hitch(frame: u64, dt_ms: f32) -> HitchRecord {
        HitchRecord { frame, dt_ms, ..Default::default() }
    }

    #[test]
    fn warmup_needs_both_frames_and_time() {
        let mut state = SimRunDumpState::default();
        for frame in 1..=PERF_WARMUP_FRAMES {
            state.record_frame(PERF_WARMUP_SECS, 2000.0, Some(hitch(frame, 2000.0)));
        }
        state.record_frame(PERF_WARMUP_SECS - 1.0, 2000.0, Some(hitch(0, 2000.0)));
        assert_eq!((state.measured_frame_count, state.hitches, state.stalls), (0, 0, 0));
        assert_eq!(state.measured_wall_ms, 0.0);
        state.record_frame(PERF_WARMUP_SECS, 10.0, None);
        assert_eq!((state.measured_frame_count, state.frame_ms.len()), (1, 1));
    }

    #[test]
    fn capped_samples_still_count_wall_time_and_stalls() {
        let mut state = SimRunDumpState { frames_seen: PERF_WARMUP_FRAMES, ..Default::default() };
        for _ in 0..PERF_SAMPLE_CAP {
            state.record_frame(PERF_WARMUP_SECS, 10.0, None);
        }
        state.record_frame(PERF_WARMUP_SECS, 1500.0, Some(hitch(1, 1500.0)));
        assert_eq!(state.frame_ms.len(), PERF_SAMPLE_CAP);
        assert_eq!(state.measured_frame_count, PERF_SAMPLE_CAP as u64 + 1);
        assert_eq!(state.measured_wall_ms, PERF_SAMPLE_CAP as f64 * 10.0 + 1500.0);
        assert_eq!((state.hitches, state.stalls), (1, 1));
        let perf = state.perf_json(None);
        assert_eq!(perf["dropped_samples"], 1);
        assert_eq!(perf["measured_wall_ms"], state.measured_wall_ms);
    }
}
