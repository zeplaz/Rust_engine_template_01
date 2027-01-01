//! Automated **test worlds** (`--test weather|fire|atmosphere|visual|playquad|…`): drive world-gen flow,
//! seed sim chunk slabs + debug defaults, and frame the map camera for fire / atmosphere / precip checks.
//!
//! **PlayQuad review recipe** (voxel view + weather + massing dump → score): set `VFX_CAPTURE_VIEW=voxel`,
//! `RUST_ENGINE_STUDIO_MASSING=fixture`, then `python tools/sim_review/playcheck.py --scene playquad`
//! (see [`tools/sim_review/README.md`](../../tools/sim_review/README.md) § PlayQuad). StormFront arms
//! after [`PLAYQUAD_RAIN_DELAY_FRAMES`] (~1800 sim frames); use playcheck `--frame 2400` and
//! `--min-secs 420` so `weather.*` and precip have ticked before capture/score.

use bevy::diagnostic::FrameCount;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::engine::launch_args::{EngineLaunchArgs, TestScene};
use crate::engine::playquad::{
    quadrant_aabb, quadrant_tile_rect, rank_land_chunks, PlayQuadrant, TileAabb, TileRect,
    PLAYTEST_EXTENT_PRESET,
};
use crate::strategic::BuildSiteTile;
// @orchestrator-status: ACTIVE — VSS-001 trip: $ref:src/dev/TRIP_VSS_TEST_HARNESS.md
// @orchestrator-owner: @coder
// Harness seeds are NOT product fire proof — scenario/save parity required (VSS-T2).
use crate::engine::vfx_fire_test_focus::{publish_vfx_fire_test_region, VfxFireTestRegion};
use crate::render::TileWorldFallbackRasterDirty;
use crate::engine::debug_maneuver::{
    DebugManeuver, FrameLayoutDebugSession, UnittestWorldFixture,
};
use crate::gui::editor::scenario_script_panel::ScenarioScriptPanelState;
use crate::engine::states::{BaseState, WorldGenFlowState};
use crate::engine::ux_orchestration::{ux_begin_world_gen_from_menu, UxBridgeSet};
use crate::engine::{
    ux_enter_world_from_world_gen, AppState, PauseState, WorldGenChromeLatch, WorldGenState,
};
use crate::render::WeatherFireFieldDebugOverlay;
use crate::systems::chunk_environment_set::ChunkEnvironmentSet;
use crate::systems::fire::{
    ChunkFireOverlay, ChunkFuelProfile, ChunkSmokeField, ChunkSurfaceFire, FireLightEmission,
};
use crate::systems::terrain::materialize_chunks;
use crate::systems::weather::{WeatherPresetId, WeatherPresetRequest, WeatherVisualSettings};
use crate::terrain::fire::fuel_depot_profile;
use crate::terrain::world_map_scale::TileExtentPreset;
use crate::terrain::world_map_scale::TerrainFieldStorage;
use crate::terrain::generation::world_generator_enhanced::{
    despawn_generated_world_entities, GenerateWorldEvent, OpenPremadeMap, WorldGenJobSlot, WorldGenParams,
    WorldGenPhase, WorldGenProgress, WorldMarker,
};
use crate::terrain::generation::{chunk_world_origin, Chunk, ChunkCellMatrix};
use crate::terrain::material::ChunkDependency;
use crate::economy::logistics::ThroughputSolverState;
use crate::strategic::{
    rebuild_logistics_graph_from_transport, CorridorConstructionBook, LogisticsGraph,
    StrategicRasterConfig,
};
use crate::strategic::StrategicFieldPipeline;
use crate::systems::transport::{
    bake_snapshot_from_ordered_tile_markers, edge_traversal_cost, hydrate_transport_from_snapshot,
    refresh_transport_nav_export, TransportCostCache, TransportCostWeights,
    TransportEdgeDirectory, TransportFieldStore, TransportNavExport, TransportTopology,
};

/// Marks chunk entities spawned only for CLI `--test` sim coverage; despawned before regen.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct TestSceneSimChunk;

/// Set when a CLI test world has finished generating and the app entered [`BaseState::Simulation`].
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveTestScene(pub TestScene);

/// One-shot: seed transport + logistics graph after `--test visual` enter-world (LOG-E01).
#[derive(Resource, Clone, Copy, Debug, Default)]
struct VisualLogisticsProofPending;

#[derive(Resource, Debug)]
pub struct TestWorldHarness {
    pub active: bool,
    pub phase: u8,
    pub finished: bool,
    /// Cleared when a new CLI world gen starts (`phase == 0`); set after [`apply_test_scene_defaults`] runs.
    pub defaults_applied: bool,
    /// LOG-E01: transport + graph proof for `--test visual` (independent of scene defaults latch).
    pub logistics_visual_seeded: bool,
    /// IND-E01/E02: Portland concrete chain proof (commit path + operational).
    pub concrete_chain_e2e_seeded: bool,
    /// 0 = enqueue commits, 1 = wait for commit entities, 2 = complete.
    pub concrete_chain_seed_phase: u8,
    /// **S7P-LOG-001**: aluminum chain + throughput witness (visual / play seed).
    pub s7p_logistics_throughput_seeded: bool,
    pub s7p_logistics_finalize_pending: bool,
    pub s7p_logistics_seed_phase: u8,
    pub s7p_logistics_seed_ticks: u32,
    /// **UI-P3-M2-CODER-A**: construction + ecology minimap overlay witness seed.
    pub minimap_m2_overlay_seeded: bool,
    /// Frames since `BaseState::Simulation` — spreads heavy seeds across ticks (VISUAL-STALL-SURFACE-001).
    pub post_enter_sim_frame: u32,
    /// Last `FrameCount` when harness re-armed fire (0 = never). Prevents per-frame reseed thrash.
    pub last_fire_rearm_frame: u32,
    /// Consecutive re-arms that still left burning=0 — stop spam when fire cannot stick.
    pub fire_rearm_fail_streak: u32,
    /// VSS-T2-001: harness-injected fire is **debug fallback** — never sole product proof.
    /// Witness: `debug_runs/spectator_parity_live.json` · trip: `TRIP_VSS_TEST_HARNESS.md`.
    pub harness_fire_debug_fallback: bool,
    /// PLAYTEST-QUADRANT-WORLD-001: NE build sites committed (one-shot latch).
    pub playquad_ne_seeded: bool,
    /// PLAYTEST-QUADRANT-WORLD-001: wet (StormFront) phase requested after the dry opening (one-shot latch).
    pub playquad_rain_requested: bool,
    /// PLAN-DAM-FLOOD-BENCHMARK-v1: valley fixture + stub sites seeded (one-shot latch).
    pub dam_flood_seeded: bool,
    /// DamFlood play props: authored river inject, road, formations, camera (one-shot).
    pub dam_flood_play_props: bool,
    /// `--scenario <non-dam path>`: file loaded into the script host (one-shot latch).
    pub launch_scenario_loaded: bool,
}

impl TestWorldHarness {
    /// Re-arm the PlayQuad one-shots when a new test world starts.
    pub fn reset_playquad_latches(&mut self) {
        self.playquad_ne_seeded = false;
        self.playquad_rain_requested = false;
    }

    pub fn reset_dam_flood_latches(&mut self) {
        self.dam_flood_seeded = false;
        self.dam_flood_play_props = false;
        self.launch_scenario_loaded = false;
        // DamFloodValleyAuthorLatch is a separate resource — cleared where scene swaps.
    }
}

/// Min frames between [`preserve_test_scene_fire_after_sim_tick`] full rearms.
const FIRE_REARM_COOLDOWN_FRAMES: u32 = 2400;
/// Stop re-arm spam when fire cannot stick (stands/fuel/weather wipe heat immediately).
const FIRE_REARM_MAX_FAIL_STREAK: u32 = 3;

/// PlayQuad dry opening: frames after sim enter before the wet (StormFront) preset is requested, so the NW
/// fire can burn briefly first. Weather stays one world-wide preset; `WeatherField` stays the only writer.
pub const PLAYQUAD_RAIN_DELAY_FRAMES: u32 = 1800;

/// NE yard: max catalog pilots committed, and the gap between footprints (tiles).
const PLAYQUAD_NE_MAX_SITES: usize = 3;
const PLAYQUAD_NE_SITE_GAP_TILES: u32 = 2;
/// Land fraction for the NE yard chunk (first choice, then fallback).
const PLAYQUAD_NE_LAND_FRACTION: f32 = 0.9;
const PLAYQUAD_NE_LAND_FRACTION_FALLBACK: f32 = 0.5;

impl Default for TestWorldHarness {
    fn default() -> Self {
        Self {
            active: false,
            phase: 0,
            finished: true,
            defaults_applied: false,
            logistics_visual_seeded: false,
            concrete_chain_e2e_seeded: false,
            concrete_chain_seed_phase: 0,
            s7p_logistics_throughput_seeded: false,
            s7p_logistics_finalize_pending: false,
            s7p_logistics_seed_phase: 0,
            s7p_logistics_seed_ticks: 0,
            minimap_m2_overlay_seeded: false,
            post_enter_sim_frame: 0,
            last_fire_rearm_frame: 0,
            fire_rearm_fail_streak: 0,
            harness_fire_debug_fallback: true,
            playquad_ne_seeded: false,
            playquad_rain_requested: false,
            dam_flood_seeded: false,
            dam_flood_play_props: false,
            launch_scenario_loaded: false,
        }
    }
}

fn reset_post_enter_sim_frame_on_enter(mut harness: ResMut<TestWorldHarness>) {
    harness.post_enter_sim_frame = 0;
}

fn advance_post_enter_sim_frame(mut harness: ResMut<TestWorldHarness>) {
    harness.post_enter_sim_frame = harness.post_enter_sim_frame.saturating_add(1);
}

fn post_enter_sim_frame_at_least(n: u32) -> impl Fn(Res<TestWorldHarness>) -> bool + Clone {
    move |harness: Res<TestWorldHarness>| harness.post_enter_sim_frame >= n
}

/// Road chain tiles for LOG-E01 / **S7P-LOG-001** (matches logistics live_proof harness).
pub const S7P_LOGISTICS_CHAIN_TILES: [(u32, u32); 3] = [(0, 0), (1, 0), (2, 0)];

/// Menu debug maneuver bootstrap — make the world → enter it (UI stays open unless mode ② CLI).
#[derive(Resource, Debug, Default)]
pub struct DebugQuickWorldGenPending {
    pub active: bool,
    pub phase: u8,
    pub maneuver: DebugManeuver,
    /// VFX / fire / weather scene seeding after enter (mirrors CLI `--test fire|weather|…`).
    pub test_scene: TestScene,
}

/// Arm menu debug flow: world → sim. Caller should despawn world roots first.
pub fn arm_debug_quick_world_gen(
    pending: &mut DebugQuickWorldGenPending,
    harness: &mut TestWorldHarness,
    maneuver: DebugManeuver,
    test_scene: TestScene,
) {
    pending.active = true;
    pending.phase = 0;
    pending.maneuver = maneuver;
    pending.test_scene = test_scene;
    // CLI `--test` owns `TestWorldHarness.active`; menu path uses `DebugQuickWorldGenPending` only.
    if test_scene.menu_vfx_bootstrap() {
        harness.defaults_applied = false;
        harness.last_fire_rearm_frame = 0;
        harness.fire_rearm_fail_streak = 0;
    }
}

/// Inactive harness resources for menu debug + optional CLI `--test` (DEHACK-ENG-001).
pub struct TestHarnessStatePlugin;

impl Plugin for TestHarnessStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TestWorldHarness>()
            .init_resource::<DebugQuickWorldGenPending>();
    }
}

/// Main-menu debug maneuver bootstrap only (make the world → enter it).
pub struct TestHarnessMenuPlugin;

impl Plugin for TestHarnessMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, debug_quick_world_bootstrap.after(UxBridgeSet));
    }
}

/// CLI `--test` seeds, scene slabs, and proof wiring (not registered in default ship launch).
pub struct TestHarnessPlugin;

impl Plugin for TestHarnessPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::dev::TestRunInstrumentationPlugin);
        app.add_systems(
                Startup,
                (
                    startup_seed_visual_logistics_when_cli_visual,
                    startup_seed_visual_minimap_m2_overlays_when_cli_visual,
                ),
            )
            .add_systems(
                OnEnter(BaseState::Simulation),
                (
                    reset_post_enter_sim_frame_on_enter,
                    bootstrap_test_scene_tactical_raster,
                    clear_construction_visuals_on_test_sim_enter,
                ),
            )
            .add_systems(
                Update,
                advance_post_enter_sim_frame.run_if(in_state(BaseState::Simulation)),
            )
            .add_systems(
                Update,
                test_world_bootstrap.after(UxBridgeSet),
            )
            .add_systems(
                Update,
                spawn_test_scene_chunk_slabs_once
                    .before(materialize_chunks)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(post_enter_sim_frame_at_least(1)),
            )
            .add_systems(
                Update,
                (
                    apply_visual_logistics_proof_pending,
                    seed_visual_test_logistics_proof,
                )
                    .chain()
                    .after(StrategicFieldPipeline::GraphSync)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(post_enter_sim_frame_at_least(3)),
            )
            .add_systems(
                Update,
                (
                    seed_visual_minimap_m2_overlay_proof,
                    refresh_visual_transport_nav_after_seed,
                )
                    .chain()
                    .after(StrategicFieldPipeline::GraphSync)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(post_enter_sim_frame_at_least(2)),
            )
            .add_systems(
                Update,
                seed_visual_concrete_chain_e2e
                    .after(StrategicFieldPipeline::GraphSync)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(post_enter_sim_frame_at_least(4)),
            )
            .add_systems(
                Update,
                publish_vfx_fire_test_region_after_defaults
                    .after(apply_test_scene_defaults)
                    .run_if(in_state(BaseState::Simulation)),
            )
            .add_systems(
                Update,
                apply_test_scene_defaults
                    .after(spawn_test_scene_chunk_slabs_once)
                    .after(ChunkEnvironmentSet::Fire)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(post_enter_sim_frame_at_least(2)),
            )
            .add_systems(
                Update,
                crate::construction::build_readability_harness::seed_build_readability_harness_once
                    .after(apply_test_scene_defaults)
                    .run_if(in_state(BaseState::Simulation)),
            )
            .add_systems(
                Update,
                (
                    seed_playquad_ne_build_order_once,
                    request_playquad_wet_phase_once,
                    seed_dam_flood_valley_once,
                    seed_dam_flood_play_props_once.after(seed_dam_flood_valley_once),
                    load_launch_scenario_once,
                )
                    .after(apply_test_scene_defaults)
                    .run_if(in_state(BaseState::Simulation)),
            )
            .add_systems(
                Update,
                preserve_test_scene_fire_after_sim_tick
                    .after(ChunkEnvironmentSet::Fire)
                    .before(crate::render::extraction::FireVisualFrameSet::BuildProfiles)
                    .run_if(in_state(BaseState::Simulation))
                    .run_if(rain_lets_fires_burn),
            );
    }
}

#[derive(SystemParam)]
struct TestHarnessEnterWorld<'w> {
    latch: ResMut<'w, WorldGenChromeLatch>,
    world_gen_ui: ResMut<'w, crate::gui::editor::world_gen_ui::WorldGenUiState>,
    preview_ui: ResMut<'w, crate::gui::editor::world_preview::WorldPreviewUiState>,
    lifecycle: ResMut<'w, crate::gui::editor::world_preview::WorldPreviewLifecycle>,
    next_app: ResMut<'w, NextState<AppState>>,
    next_wg: ResMut<'w, NextState<WorldGenState>>,
    next_pause: ResMut<'w, NextState<PauseState>>,
    next_base: ResMut<'w, NextState<BaseState>>,
    open_map: MessageWriter<'w, OpenPremadeMap>,
}

/// Largest map whose ground is kept on disk (about 20 MB); the stress maps above it are made fresh.
const KEPT_GROUND_MAX_TILES: u32 = 1024 * 1024;

impl TestHarnessEnterWorld<'_> {
    /// Make a fixed map the world in one pass, without the generator's panels or its preview.
    fn open_premade_map(
        &mut self,
        next_flow: &mut NextState<WorldGenFlowState>,
        params: &WorldGenParams,
        fixed_scene: bool,
    ) {
        self.latch.reset_for_new_flow();
        self.next_app.set(AppState::WorldGen);
        self.next_wg.set(WorldGenState::Ready);
        NextState::set_if_different(&mut *self.next_base, BaseState::Editor);
        next_flow.set(WorldGenFlowState::PreviewReady);
        self.world_gen_ui.visible = false;
        self.preview_ui.window_open = false;
        self.open_map.write(OpenPremadeMap {
            params: params.clone(),
            keep_ground: fixed_scene
                && params.width.saturating_mul(params.height) <= KEPT_GROUND_MAX_TILES,
        });
    }
}

/// UI menu path: drive world-gen after **Debug: quick world gen** (does not use CLI `--test visual`).
fn debug_quick_world_bootstrap(
    launch: Option<Res<EngineLaunchArgs>>,
    mut pending: ResMut<DebugQuickWorldGenPending>,
    mut harness: ResMut<TestWorldHarness>,
    flow: Res<State<WorldGenFlowState>>,
    progress: Res<WorldGenProgress>,
    job: Res<WorldGenJobSlot>,
    params: Res<WorldGenParams>,
    mut next_flow: ResMut<NextState<WorldGenFlowState>>,
    mut enter_world: TestHarnessEnterWorld,
    mut script_panel: ResMut<ScenarioScriptPanelState>,
    test_scene_chunks: Query<Entity, With<TestSceneSimChunk>>,
    mut commands: Commands,
) {
    if launch.is_some_and(|l| l.test_mode()) || !pending.active {
        return;
    }
    let busy = progress.running || job.is_busy();
    match pending.phase {
        0 => {
            if busy {
                return;
            }
            let flow_state = *flow.get();
            if !matches!(flow_state, WorldGenFlowState::NewWorldSetup) {
                if matches!(
                    flow_state,
                    WorldGenFlowState::FullReady
                        | WorldGenFlowState::PreviewReady
                        | WorldGenFlowState::Idle
                ) {
                    next_flow.set(WorldGenFlowState::NewWorldSetup);
                    info!(
                        target: "app_shell",
                        ?flow_state,
                        "Debug bootstrap: re-arming world-gen flow to NewWorldSetup"
                    );
                } else {
                    bevy::log::debug!(
                        target: "app_shell",
                        flow = ?flow_state,
                        phase = pending.phase,
                        "Debug bootstrap waiting for NewWorldSetup before preview gen"
                    );
                }
                return;
            }
            for e in &test_scene_chunks {
                commands.entity(e).despawn();
            }
            script_panel.window_open = false;
            script_panel.tools_entry_visible = false;
            if pending.test_scene != TestScene::None {
                harness.defaults_applied = false;
        harness.last_fire_rearm_frame = 0;
        harness.fire_rearm_fail_streak = 0;
            }
            enter_world.open_premade_map(&mut next_flow, &params, pending.test_scene != TestScene::None);
            pending.phase = 1;
            info!(
                target: "app_shell",
                test_scene = pending.test_scene.menu_label(),
                "Debug bootstrap: world generation started"
            );
        }
        1 => {
            if *flow.get() != WorldGenFlowState::FullReady || busy {
                return;
            }
            let scene = pending.test_scene;
            let maneuver = pending.maneuver;
            ux_enter_world_from_world_gen(
                &mut enter_world.latch,
                &mut enter_world.next_app,
                &mut enter_world.next_wg,
                &mut enter_world.next_pause,
                &mut enter_world.next_base,
                &mut enter_world.world_gen_ui,
                &mut enter_world.preview_ui,
                &mut enter_world.lifecycle,
            );
            if scene != TestScene::None {
                commands.insert_resource(ActiveTestScene(scene));
                harness.defaults_applied = false;
        harness.last_fire_rearm_frame = 0;
        harness.fire_rearm_fail_streak = 0;
                harness.reset_playquad_latches();
                harness.reset_dam_flood_latches();
                commands.insert_resource(
                    crate::scenario::dam_flood::DamFloodValleyAuthorLatch::default(),
                );
                harness.finished = true;
            } else {
                commands.remove_resource::<ActiveTestScene>();
            }
            pending.active = false;
            pending.test_scene = TestScene::None;
            info!(
                target: "app_shell",
                maneuver = maneuver.menu_label(),
                test_scene = scene.menu_label(),
                fire_seeded = scene.seeds_fire_overlay(),
                "Debug maneuver: entered simulation — World Generator dismissed; \
                 test scene defaults apply next sim tick"
            );
        }
        _ => {
            pending.active = false;
        }
    }
}

/// Map size of the general test scenes. Big enough that rivers can meet before they reach the sea.
const HARNESS_EXTENT_PRESET: TileExtentPreset = TileExtentPreset::Standard;

fn world_gen_params_for_maneuver(
    launch: &EngineLaunchArgs,
    maneuver: DebugManeuver,
) -> WorldGenParams {
    let mut p = WorldGenParams::default();
    match maneuver {
        DebugManeuver::FrameScreen => {
            p.apply_tile_extent_preset(TileExtentPreset::TacticalSmall);
        }
        DebugManeuver::UnittestWorld => {
            let fixture = UnittestWorldFixture::load_resolved(
                launch.unittest_fixture_path.as_deref(),
            );
            fixture.apply_to_params(&mut p);
            p.recompute_symbolic_land_features();
        }
        DebugManeuver::FullCapture | DebugManeuver::DemoOpen | DebugManeuver::None => {
            p.apply_tile_extent_preset(HARNESS_EXTENT_PRESET);
            p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
        }
    }
    // PLAYTEST-QUADRANT-WORLD-001 P2: quadrant world on Standard (512²), chunk matrix authoritative.
    // FrameScreen keeps its TacticalSmall world.
    if launch.test_scene.is_playquad() && maneuver != DebugManeuver::FrameScreen {
        p.apply_tile_extent_preset(PLAYTEST_EXTENT_PRESET);
        p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
        if let Some(seed) = launch.test_scene.isolation_world_seed() {
            p.seed = seed;
        }
        // NE builds an industrial yard from the pilot catalog — no generated town book competing for it.
        p.settlement_count = 0;
        // P4: SW lake basin (river-attached lakes rank first) + SE marsh belt. Rhythm data only, PlayQuad-only;
        // the SE region comes from the shared partition so terrain never defines its own quadrants.
        let se = quadrant_aabb(PlayQuadrant::Se, p.width, p.height);
        let (fw, fh) = (p.width as f32, p.height as f32);
        p.feature_rhythm = crate::terrain::LandFeatureRhythm::playquad_hydrology([
            se.min.x / fw,
            se.min.y / fh,
            se.max.x / fw,
            se.max.y / fh,
        ]);
        p.recompute_symbolic_land_features();
    }
    // PLAN-DAM-FLOOD-BENCHMARK-v1 DF-1: Medium 640² valley (2× MediumSmall for perspective).
    if crate::scenario::dam_flood_session_active(Some(launch))
        && maneuver != DebugManeuver::FrameScreen
    {
        p.apply_tile_extent_preset(TileExtentPreset::Medium);
        p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
        if let Some(seed) = launch.test_scene.isolation_world_seed() {
            p.seed = seed;
        }
        p.settlement_count = 0;
        p.recompute_symbolic_land_features();
        // The valley replaces all generated water, so skip hydrology. The job start would derive
        // the counts again unless automatic features are off.
        p.auto_symbolic_land_features = false;
        p.river_count = 0;
        p.lake_count = 0;
    }
    // WS-0: bigmap 1248² (base ~400 km²) / hugemap 3424² (large ~3,000 km²) stress extents (chunk-aligned; multi-front residual).
    if let Some(n) = launch.test_scene.stress_map_tiles() {
        if maneuver != DebugManeuver::FrameScreen {
            p.width = n;
            p.height = n;
            p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
            p.settlement_count = 0;
            p.recompute_symbolic_land_features();
        }
    }
    // Studio test plot and road lab: no water features; the scene stamps its own ground
    // at fixed tiles. The lab sets its size above.
    if matches!(launch.test_scene, TestScene::StudioPlot | TestScene::RoadLab) && maneuver != DebugManeuver::FrameScreen {
        if launch.test_scene == TestScene::StudioPlot {
            p.apply_tile_extent_preset(TileExtentPreset::MediumSmall);
        }
        p.river_count = 0;
        p.lake_count = 0;
        p.island_mode = false;
        p.settlement_count = 0;
        p.seed = 42;
        p.recompute_symbolic_land_features();
    }
    // Isolation play entries. Each gets its own fixed seed.
    if matches!(
        launch.test_scene,
        TestScene::City | TestScene::Vfx | TestScene::SubFx
    ) {
        // Effects are judged close up, so those two scenes stay small and quick to load.
        p.apply_tile_extent_preset(if launch.test_scene == TestScene::City {
            HARNESS_EXTENT_PRESET
        } else {
            TileExtentPreset::MediumSmall
        });
        p.field_storage = TerrainFieldStorage::ChunkCellMatrixAuthoritative;
        if let Some(seed) = launch.test_scene.isolation_world_seed() {
            p.seed = seed;
        }
        p.settlement_count = if launch.test_scene.seeds_towns() {
            crate::strategic::settlement::EMPTY_TOWN_BOOK_COUNT
        } else {
            0
        };
    }
    p
}

fn test_world_bootstrap(
    launch: Option<Res<EngineLaunchArgs>>,
    mut harness: ResMut<TestWorldHarness>,
    flow: Res<State<WorldGenFlowState>>,
    progress: Res<WorldGenProgress>,
    job: Res<WorldGenJobSlot>,
    mut params: ResMut<WorldGenParams>,
    mut gen_ev: MessageWriter<GenerateWorldEvent>,
    mut next_flow: ResMut<NextState<WorldGenFlowState>>,
    mut enter_world: TestHarnessEnterWorld,
    mut commands: Commands,
    mut layout_session: ResMut<FrameLayoutDebugSession>,
    world_roots: Query<Entity, With<WorldMarker>>,
    test_scene_chunks: Query<Entity, With<TestSceneSimChunk>>,
    mut stall: Local<(u8, u32)>,
) {
    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.test_mode() || harness.finished || !harness.active {
        return;
    }

    let busy = progress.running || job.is_busy();

    if stall.0 != harness.phase {
        *stall = (harness.phase, 0);
    } else {
        stall.1 = stall.1.saturating_add(1);
        if stall.1 > 0 && stall.1.is_multiple_of(180) {
            info!(
                target: "test_harness::bootstrap",
                phase = harness.phase,
                flow = ?flow.get(),
                busy,
                finished = harness.finished,
                maneuver = ?launch.maneuver,
                auto_exit = launch.visual_auto_exit,
                "CLI test world-gen bootstrap still in progress (not frozen — world-gen or proof gate)"
            );
        }
    }

    match harness.phase {
        0 => {
            for e in &test_scene_chunks {
                commands.entity(e).despawn();
            }
            despawn_generated_world_entities(&mut commands, &world_roots);
            let maneuver = if launch.maneuver != DebugManeuver::None {
                launch.maneuver
            } else {
                DebugManeuver::FullCapture
            };
            *params = world_gen_params_for_maneuver(launch, maneuver);
            harness.defaults_applied = false;
            harness.reset_playquad_latches();
            harness.reset_dam_flood_latches();
            commands.insert_resource(
                crate::scenario::dam_flood::DamFloodValleyAuthorLatch::default(),
            );
        harness.last_fire_rearm_frame = 0;
        harness.fire_rearm_fail_streak = 0;
            harness.logistics_visual_seeded = false;
            harness.s7p_logistics_throughput_seeded = false;
            harness.s7p_logistics_finalize_pending = false;
            harness.s7p_logistics_seed_phase = 0;
            harness.s7p_logistics_seed_ticks = 0;
            harness.minimap_m2_overlay_seeded = false;
            layout_session.active = maneuver == DebugManeuver::FrameScreen;
            match maneuver {
                DebugManeuver::FullCapture | DebugManeuver::UnittestWorld => {
                    info!(
                        target: "stage5_full_app_harness",
                        label = maneuver.menu_label(),
                        min_frames = launch.min_capture_frames,
                        auto_exit = launch.visual_auto_exit,
                        "--test capture: auto world-gen → sim → proof → graceful exit"
                    );
                }
                DebugManeuver::FrameScreen => {
                    info!(
                        target: "app_shell",
                        label = maneuver.menu_label(),
                        "Frame layout test: UI_LAYOUT_DEBUG active, window stays open"
                    );
                }
                DebugManeuver::DemoOpen => {
                    info!(
                        target: "app_shell",
                        label = maneuver.menu_label(),
                        "Demo world: auto world-gen, no proof auto-exit"
                    );
                }
                DebugManeuver::None => {}
            }
            // Only the panel layout check wants the generator on screen.
            if maneuver != DebugManeuver::FrameScreen {
                enter_world.open_premade_map(&mut next_flow, &params, true);
                harness.phase = 3;
                return;
            }
            ux_begin_world_gen_from_menu(
                &mut enter_world.next_app,
                &mut enter_world.next_wg,
                &mut enter_world.next_base,
                &mut next_flow,
                &mut enter_world.latch,
                &mut enter_world.world_gen_ui,
                &mut enter_world.preview_ui,
            );
            harness.phase = 1;
        }
        1 => {
            if *flow.get() != WorldGenFlowState::NewWorldSetup || busy {
                return;
            }
            gen_ev.write(GenerateWorldEvent {
                params: params.clone(),
                phase: WorldGenPhase::Preview,
            });
            harness.phase = 2;
        }
        2 => {
            if *flow.get() != WorldGenFlowState::PreviewReady || busy {
                return;
            }
            gen_ev.write(GenerateWorldEvent {
                params: params.clone(),
                phase: WorldGenPhase::Full,
            });
            harness.phase = 3;
        }
        3 => {
            if *flow.get() != WorldGenFlowState::FullReady || busy {
                return;
            }
            ux_enter_world_from_world_gen(
                &mut enter_world.latch,
                &mut enter_world.next_app,
                &mut enter_world.next_wg,
                &mut enter_world.next_pause,
                &mut enter_world.next_base,
                &mut enter_world.world_gen_ui,
                &mut enter_world.preview_ui,
                &mut enter_world.lifecycle,
            );
            commands.insert_resource(ActiveTestScene(launch.test_scene));
            if launch.full_capture_active() {
                commands.insert_resource(VisualLogisticsProofPending);
            }
            harness.finished = true;
        }
        _ => {}
    }
}

/// Dry/warm slab cells so surface-fire tick does not zero heat on empty moisture/temperature grids.
fn test_scene_chunk_matrix(size: bevy::math::UVec2) -> ChunkCellMatrix {
    let mut matrix = ChunkCellMatrix::new(size);
    for i in 0..matrix.moisture.len() {
        matrix.moisture[i] = 0.06;
        matrix.temperature[i] = 0.24;
    }
    matrix
}

fn test_scene_fire_seed_count(scene: TestScene) -> u32 {
    match scene {
        TestScene::Fire | TestScene::Vfx => 6,
        TestScene::Atmosphere => 8,
        // Small burn cluster — not a world-center ocean flood of markers.
        TestScene::Visual | TestScene::VfxSandbox => 8,
        // Contained NW wildland burn (quadrant AABB pick).
        TestScene::PlayQuad => 6,
        TestScene::None
        | TestScene::Weather
        | TestScene::City
        | TestScene::BuildReadability
        | TestScene::StudioPlot
        | TestScene::SubFx
        | TestScene::DamFlood
        | TestScene::WaterLab
        | TestScene::RoadLab
        | TestScene::BigMap
        | TestScene::HugeMap => 0,
    }
}

/// Inject ECS heat/smoke for CLI `--test` worlds — **debug fallback only** (VSS-T2-001).
///
/// Product fire proof must come from scenario (`play_scenario`), save hydrate, or interactive
/// SimEffect ignition — not this helper alone. See `spectator_parity_live.json` `entry_path`.
fn apply_test_scene_fire_seeds(
    scene: TestScene,
    params: &WorldGenParams,
    fire_q: &mut Query<(
        Entity,
        &Chunk,
        &mut ChunkCellMatrix,
        &mut ChunkSurfaceFire,
        Option<&mut ChunkFireOverlay>,
        &mut ChunkSmokeField,
    )>,
    commands: &mut Commands,
    region: Option<&mut VfxFireTestRegion>,
) {
    // PlayQuad keeps its whole-map camera: the burn-cluster focus region is not armed for it.
    let region = region.filter(|_| scene.arms_fire_camera_focus());
    let count = test_scene_fire_seed_count(scene);
    if count == 0 {
        return;
    }
    let (heat, fuel) = match scene {
        TestScene::Fire | TestScene::Vfx => (0.78, 0.65),
        TestScene::Atmosphere => (0.55, 0.5),
        TestScene::Visual | TestScene::VfxSandbox => (0.92, 0.75),
        TestScene::PlayQuad => (0.85, 0.7),
        TestScene::None
        | TestScene::Weather
        | TestScene::City
        | TestScene::BuildReadability
        | TestScene::StudioPlot
        | TestScene::SubFx
        | TestScene::DamFlood
        | TestScene::WaterLab
        | TestScene::RoadLab
        | TestScene::BigMap
        | TestScene::HugeMap => (0.0, 0.0),
    };
    // P3: playquad confines ignition to the NW quadrant; every other scene keeps the world-center pick.
    let fire_region = scene
        .fire_seeds_in_quadrant()
        .then(|| quadrant_aabb(PlayQuadrant::Nw, params.width, params.height));
    let bounds = seed_test_fire_in_region(params, fire_q, count, heat, fuel, fire_region);
    if bounds.is_none() && fire_region.is_some() {
        warn!(
            target: "test_harness::playquad",
            "NW fire: no burnable land chunk with live fuel in the NW quadrant — nothing ignited"
        );
    }
    attach_fire_light_emission_for_seeded_chunks(fire_q, commands);
    if let (Some(region), Some((min, max, n))) = (region, bounds) {
        if region.is_valid() {
            region.update_bounds_keep_focus(min, max, n);
        } else {
            region.set_bounds(min, max, n);
        }
    }
}

fn attach_fire_light_emission_for_seeded_chunks(
    fire_q: &Query<(
        Entity,
        &Chunk,
        &mut ChunkCellMatrix,
        &mut ChunkSurfaceFire,
        Option<&mut ChunkFireOverlay>,
        &mut ChunkSmokeField,
    )>,
    commands: &mut Commands,
) {
    for (entity, chunk, _, fire, _, _) in fire_q.iter() {
        if fire.heat <= 0.02 {
            continue;
        }
        let flicker_phase =
            (chunk.coord.x as f32 * 0.37 + chunk.coord.y as f32 * 0.91).fract() * std::f32::consts::TAU;
        let base_intensity = (fire.heat * 1.2).clamp(0.0, 2.5);
        commands.entity(entity).insert(FireLightEmission {
            radius: 120.0 + fire.heat * 180.0,
            base_intensity,
            current_intensity: base_intensity,
            flicker_strength: 0.12,
            flicker_phase,
            extract_priority: 0.5 + fire.heat * 2.0,
        });
    }
}

/// Strip settlement/construction debug overlays on CLI `--test` sim enter.
fn clear_construction_visuals_on_test_sim_enter(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<EngineLaunchArgs>>,
    mut requests: Option<ResMut<crate::construction::ConstructionVisualRequests>>,
) {
    if scene.is_none() && !launch.as_deref().is_some_and(|l| l.test_mode()) {
        return;
    }
    if let Some(requests) = requests.as_mut() {
        requests.clear();
    }
}

/// Force overworld/minimap CPU raster on sim enter for CLI `--test` worlds.
fn bootstrap_test_scene_tactical_raster(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<EngineLaunchArgs>>,
    mut raster_dirty: ResMut<TileWorldFallbackRasterDirty>,
    mut raster_ctrl: ResMut<crate::render::TileWorldFallbackRasterCtrl>,
    mut raster_policy: ResMut<crate::render::TileFallbackRasterPolicy>,
) {
    if scene.is_none() && !launch.as_deref().is_some_and(|l| l.test_mode()) {
        return;
    }
    raster_policy.test_harness_boost = true;
    raster_ctrl.chunk_grid.mark_all_dirty();
    raster_ctrl.reset_paint_bookkeeping();
    raster_dirty.bump();
    info!(
        target: "test_harness::raster",
        "test scene sim enter — tactical raster marked all dirty"
    );
}

/// Spawns [`Chunk`] + [`ChunkCellMatrix`] slabs so weather / ecology / fire / atmosphere have ECS targets
/// (tiles alone do not run chunk sim). World-gen only spawns tiles — CLI `--test` always needs these slabs.
fn spawn_test_scene_chunk_slabs_once(
    scene: Option<Res<ActiveTestScene>>,
    params: Res<WorldGenParams>,
    mut commands: Commands,
    tagged: Query<(), With<TestSceneSimChunk>>,
    mut raster_dirty: ResMut<TileWorldFallbackRasterDirty>,
    mut raster_ctrl: ResMut<crate::render::TileWorldFallbackRasterCtrl>,
    mut raster_policy: ResMut<crate::render::TileFallbackRasterPolicy>,
    mut hydration_gate: Option<ResMut<crate::terrain::generation::DenseTerrainHydrationGate>>,
) {
    if scene.is_none() {
        return;
    }
    if params.width == 0 || params.height == 0 {
        return;
    }
    if !tagged.is_empty() {
        return;
    }

    const SLAB: u32 = crate::terrain::world_scale_contract::CHUNK_TILES_SIM;
    let slab_x = SLAB.min(params.width.max(1));
    let slab_y = SLAB.min(params.height.max(1));
    let nx = params.width.div_ceil(slab_x);
    let ny = params.height.div_ceil(slab_y);

    for cy in 0i32..ny as i32 {
        for cx in 0i32..nx as i32 {
            let coord = IVec2::new(cx, cy);
            commands.spawn((
                TestSceneSimChunk,
                Chunk { coord },
                test_scene_chunk_matrix(UVec2::new(slab_x, slab_y)),
                ChunkSurfaceFire {
                    heat: 0.0,
                    fuel: 1.0,
                },
                FireLightEmission {
                    radius: 200.0,
                    base_intensity: 0.0,
                    current_intensity: 0.0,
                    flicker_strength: 0.12,
                    flicker_phase: 0.0,
                    extract_priority: 0.5,
                },
                ChunkDependency {
                    source_noise_id: 0,
                    registry_hash: 0,
                    families_hash: 0,
                    rules_hash: 0,
                    tags_hash: 0,
                    tuning_hash: 0,
                    preview_hash: 0,
                },
            ));
        }
    }
    info!(
        target: "test_harness::fire",
        "spawned test scene chunk slabs nx={nx} ny={ny} (world {}x{})",
        params.width,
        params.height
    );
    if let Some(gate) = hydration_gate.as_mut() {
        gate.reset();
    }
    raster_policy.test_harness_boost = true;
    raster_ctrl.chunk_grid.mark_all_dirty();
    raster_ctrl.reset_paint_bookkeeping();
    raster_dirty.bump();
}

/// Direct graph seed for unit tests (no transport directory).
#[cfg(test)]
fn seed_test_logistics_graph_fallback(graph: &mut LogisticsGraph, solver: &mut ThroughputSolverState) {
    use crate::strategic::{LogisticsEdge, LogisticsNodeId};
    use crate::systems::transport::TransportEdgeId;

    if !graph.edges.is_empty() {
        return;
    }
    graph.revision = graph.revision.saturating_add(1).max(1);
    graph.nodes = vec![
        crate::strategic::LogisticsNode {
            id: LogisticsNodeId(0),
            throughput: 0.0,
            stockpile: 0.0,
            anchor: None,
        },
        crate::strategic::LogisticsNode {
            id: LogisticsNodeId(1),
            throughput: 0.0,
            stockpile: 0.0,
            anchor: None,
        },
        crate::strategic::LogisticsNode {
            id: LogisticsNodeId(2),
            throughput: 0.0,
            stockpile: 0.0,
            anchor: None,
        },
    ];
    graph.edges = vec![
        LogisticsEdge {
            from: LogisticsNodeId(0),
            to: LogisticsNodeId(1),
            transport_edge: Some(TransportEdgeId(1)),
            capacity: 12.0,
            disruption: 0.0,
            traversal_cost: 1.0,
        },
        LogisticsEdge {
            from: LogisticsNodeId(1),
            to: LogisticsNodeId(2),
            transport_edge: Some(TransportEdgeId(2)),
            capacity: 10.0,
            disruption: 0.05,
            traversal_cost: 1.2,
        },
    ];
    solver.topology_revision = graph.revision as u32;
    solver.ensure_len(4);
    solver.load[1] = 5.0;
    solver.capacity[1] = 12.0;
    solver.load[2] = 3.5;
    solver.capacity[2] = 10.0;
}

fn seed_test_logistics_visual_proof_into(
    graph: &mut LogisticsGraph,
    solver: &mut ThroughputSolverState,
    topology: &mut TransportTopology,
    fields: &mut TransportFieldStore,
    directory: &mut TransportEdgeDirectory,
    weights: &TransportCostWeights,
    cells: &StrategicRasterConfig,
    book: &CorridorConstructionBook,
    nav: Option<&mut TransportNavExport>,
    cache: Option<&mut TransportCostCache>,
) {
    if !directory.by_edge.is_empty() && !graph.edges.is_empty() {
        return;
    }
    let snap = bake_snapshot_from_ordered_tile_markers(
        &S7P_LOGISTICS_CHAIN_TILES,
        |_, _| 0.5_f32,
        20.0,
        0.25,
    );
    hydrate_transport_from_snapshot(topology, fields, directory, &snap)
        .expect("visual proof transport hydrate");
    let mut built_cache = TransportCostCache::default();
    for (id, st) in &fields.by_edge {
        built_cache.by_edge.insert(
            *id,
            edge_traversal_cost(st, weights, st.travel_time_base),
        );
    }
    let mut built_nav = TransportNavExport::default();
    refresh_transport_nav_export(topology, &built_cache, directory, &mut built_nav);
    if let Some(nav_res) = nav {
        *nav_res = built_nav;
    }
    if let Some(cache_res) = cache {
        *cache_res = built_cache;
    }
    *graph = rebuild_logistics_graph_from_transport(directory, fields, weights, cells, book, 1);
    solver.topology_revision = graph.revision as u32;
    let max_idx = directory
        .by_edge
        .keys()
        .map(|id| id.0 as usize)
        .max()
        .unwrap_or(3);
    solver.ensure_len(max_idx + 1);
    for edge in &graph.edges {
        let Some(tid) = edge.transport_edge else {
            continue;
        };
        let idx = tid.0 as usize;
        solver.load[idx] = edge.capacity * 0.45;
        solver.capacity[idx] = edge.capacity;
    }
    for (id, st) in fields.by_edge.iter_mut() {
        let idx = id.0 as usize;
        if idx < solver.capacity.len() && solver.capacity[idx] > 0.01 {
            st.congestion = (solver.load[idx] / solver.capacity[idx]).clamp(0.08, 1.0);
        }
    }
}

/// LOG-A-04: publish `TransportNavExport` after visual transport hydrate (≤16 system params).
fn refresh_visual_transport_nav_after_seed(
    launch: Option<Res<EngineLaunchArgs>>,
    topology: Option<Res<TransportTopology>>,
    fields: Option<Res<TransportFieldStore>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    weights: Option<Res<TransportCostWeights>>,
    cache: Option<ResMut<TransportCostCache>>,
    nav: Option<ResMut<TransportNavExport>>,
) {
    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    let (Some(top), Some(fields), Some(dir), Some(weights), Some(mut cache), Some(mut nav)) =
        (topology, fields, directory, weights, cache, nav)
    else {
        return;
    };
    if dir.by_edge.is_empty() {
        return;
    }
    for (id, st) in &fields.by_edge {
        cache.by_edge.insert(
            *id,
            edge_traversal_cost(st, &weights, st.travel_time_base),
        );
    }
    refresh_transport_nav_export(&top, &cache, &dir, &mut nav);
}

fn fill_visual_logistics_snapshot_from_seed(
    fire: &crate::render::FireSimulationSnapshot,
    graph: &LogisticsGraph,
    solver: &ThroughputSolverState,
    logistics_snap: &mut crate::render::LogisticsVisualSnapshot,
) -> u32 {
    crate::render::fill_logistics_snapshot(fire, Some(graph), Some(solver), None, logistics_snap);
    logistics_snap.active_overlay_rows
}

fn seed_visual_minimap_m2_overlay_into(
    fire: &crate::render::FireSimulationSnapshot,
    book: &mut CorridorConstructionBook,
    climate: &mut crate::render::ClimateVisualAggregate,
    ecology: &mut crate::render::EcologyVisualSnapshot,
) {
    crate::render::seed_minimap_m2_overlay_witness(fire, book, climate, ecology);
}

fn startup_seed_visual_minimap_m2_overlays_when_cli_visual(
    launch: Option<Res<EngineLaunchArgs>>,
    fire: Option<Res<crate::render::FireSimulationSnapshot>>,
    book: Option<ResMut<CorridorConstructionBook>>,
    climate: Option<ResMut<crate::render::ClimateVisualAggregate>>,
    ecology: Option<ResMut<crate::render::EcologyVisualSnapshot>>,
    operational: Option<ResMut<crate::render::MinimapOperationalSnapshot>>,
    mut harness: ResMut<TestWorldHarness>,
) {
    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    let (Some(fire), Some(mut book), Some(mut climate), Some(mut ecology)) =
        (fire, book, climate, ecology)
    else {
        return;
    };
    if harness.minimap_m2_overlay_seeded {
        return;
    }
    seed_visual_minimap_m2_overlay_into(&fire, &mut book, &mut climate, &mut ecology);
    // FoW/EW: no fake 8×8 lattice (W2 #7) — leave MinimapOperationalSnapshot empty until real writers.
    let _ = operational;
    harness.minimap_m2_overlay_seeded = true;
    info!(
        target: "test_harness::minimap_m2",
        construction_rows = book.rows.len(),
        ecology_rows = ecology.chunk_rows.len(),
        "UI-P3-M2-CODER-A: seeded minimap M2 construction + ecology witness"
    );
}

fn seed_visual_minimap_m2_overlay_proof(
    launch: Option<Res<EngineLaunchArgs>>,
    fire: Option<Res<crate::render::FireSimulationSnapshot>>,
    book: Option<ResMut<CorridorConstructionBook>>,
    climate: Option<ResMut<crate::render::ClimateVisualAggregate>>,
    ecology: Option<ResMut<crate::render::EcologyVisualSnapshot>>,
    mut harness: ResMut<TestWorldHarness>,
) {
    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    if harness.minimap_m2_overlay_seeded {
        return;
    }
    let (Some(fire), Some(mut book), Some(mut climate), Some(mut ecology)) =
        (fire, book, climate, ecology)
    else {
        return;
    };
    seed_visual_minimap_m2_overlay_into(&fire, &mut book, &mut climate, &mut ecology);
    harness.minimap_m2_overlay_seeded = true;
}

fn apply_visual_logistics_minimap_defaults(
    graph: &LogisticsGraph,
    policy: Option<&mut crate::gui::RepresentationResult>,
    map_views: Option<&mut crate::gui::MapViewInstances>,
    overlay_tray: Option<&mut crate::gui::hud::HudOverlayTrayState>,
    full_capture: bool,
) {
    if !graph.edges.is_empty() {
        if let Some(policy) = policy {
            policy.overlay_matrix.logistics = true;
        }
    }
    if let Some(map_views) = map_views {
        map_views.minimap.overlays = if full_capture {
            crate::gui::minimap_overlay_witness_harness()
        } else {
            crate::gui::simulation_minimap_overlay_defaults()
        };
        map_views.minimap.bump_revision();
    }
    if let Some(tray) = overlay_tray {
        tray.logistics_stress_visible = true;
    }
}

/// Transport optionals for CLI visual logistics seed (startup path).
#[derive(SystemParam)]
struct VisualLogisticsSeedTransport<'w> {
    launch: Option<Res<'w, EngineLaunchArgs>>,
    topology: Option<ResMut<'w, TransportTopology>>,
    fields: Option<ResMut<'w, TransportFieldStore>>,
    directory: Option<ResMut<'w, TransportEdgeDirectory>>,
    weights: Option<Res<'w, TransportCostWeights>>,
    cells: Option<Res<'w, StrategicRasterConfig>>,
    book: Option<ResMut<'w, CorridorConstructionBook>>,
}

/// Immediate seed for `--test visual` so projection graph has `log_rows > 0` even before enter-world.
fn startup_seed_visual_logistics_when_cli_visual(
    transport: VisualLogisticsSeedTransport,
    runtime: VisualLogisticsProofRuntime,
    presentation: VisualLogisticsProofPresentation,
) {
    let VisualLogisticsSeedTransport {
        launch,
        topology,
        fields,
        directory,
        weights,
        cells,
        book,
    } = transport;
    let VisualLogisticsProofRuntime {
        graph,
        solver,
        mut harness,
        fire,
        mut logistics_snap,
    } = runtime;
    let VisualLogisticsProofPresentation {
        mut overlay_tray,
        mut policy,
        mut map_views,
    } = presentation;

    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    let (
        Some(mut topology),
        Some(mut fields),
        Some(mut directory),
        Some(weights),
        Some(cells),
        Some(mut book),
        Some(mut graph),
        Some(mut solver),
    ) = (
        topology, fields, directory, weights, cells, book, graph, solver,
    )
    else {
        return;
    };
    seed_test_logistics_visual_proof_into(
        &mut graph,
        &mut solver,
        &mut topology,
        &mut fields,
        &mut directory,
        &weights,
        &cells,
        &book,
        None,
        None,
    );
    if book.rows.is_empty() {
        book.plan_edge(crate::systems::transport::TransportEdgeId(1));
    }
    let mut overlay_rows = 0u32;
    if let (Some(fire), Some(logistics_snap)) = (fire, logistics_snap.as_mut()) {
        overlay_rows = fill_visual_logistics_snapshot_from_seed(
            &fire,
            &graph,
            &solver,
            logistics_snap,
        );
    }
    apply_visual_logistics_minimap_defaults(
        &graph,
        policy.as_deref_mut(),
        map_views.as_deref_mut(),
        overlay_tray.as_deref_mut(),
        launch.full_capture_active(),
    );
    harness.logistics_visual_seeded = !graph.edges.is_empty() && overlay_rows > 0;
    info!(
        target: "test_harness::logistics",
        "LOG-E01 startup seed: transport_edges={} logistics_edges={} overlay_rows={overlay_rows}",
        directory.by_edge.len(),
        graph.edges.len()
    );
}

/// Transport topology optionals for logistics proof pending.
#[derive(SystemParam)]
struct VisualLogisticsProofTransport<'w> {
    pending: Option<Res<'w, VisualLogisticsProofPending>>,
    topology: Option<ResMut<'w, TransportTopology>>,
    fields: Option<ResMut<'w, TransportFieldStore>>,
    directory: Option<ResMut<'w, TransportEdgeDirectory>>,
    weights: Option<Res<'w, TransportCostWeights>>,
    cells: Option<Res<'w, StrategicRasterConfig>>,
    book: Option<Res<'w, CorridorConstructionBook>>,
}

/// Graph / solver / harness writers for logistics proof pending.
#[derive(SystemParam)]
struct VisualLogisticsProofRuntime<'w> {
    graph: Option<ResMut<'w, LogisticsGraph>>,
    solver: Option<ResMut<'w, ThroughputSolverState>>,
    harness: ResMut<'w, TestWorldHarness>,
    fire: Option<Res<'w, crate::render::FireSimulationSnapshot>>,
    logistics_snap: Option<ResMut<'w, crate::render::LogisticsVisualSnapshot>>,
}

/// Overlay / policy / map-view writers for logistics proof pending.
#[derive(SystemParam)]
struct VisualLogisticsProofPresentation<'w> {
    overlay_tray: Option<ResMut<'w, crate::gui::hud::HudOverlayTrayState>>,
    policy: Option<ResMut<'w, crate::gui::RepresentationResult>>,
    map_views: Option<ResMut<'w, crate::gui::MapViewInstances>>,
}

fn apply_visual_logistics_proof_pending(
    transport: VisualLogisticsProofTransport,
    runtime: VisualLogisticsProofRuntime,
    presentation: VisualLogisticsProofPresentation,
    mut commands: Commands,
) {
    let VisualLogisticsProofTransport {
        pending,
        topology,
        fields,
        directory,
        weights,
        cells,
        book,
    } = transport;
    let VisualLogisticsProofRuntime {
        graph,
        solver,
        mut harness,
        fire,
        mut logistics_snap,
    } = runtime;
    let VisualLogisticsProofPresentation {
        mut overlay_tray,
        mut policy,
        mut map_views,
    } = presentation;

    if pending.is_none() {
        return;
    }
    let (
        Some(mut topology),
        Some(mut fields),
        Some(mut directory),
        Some(weights),
        Some(cells),
        Some(book),
        Some(mut graph),
        Some(mut solver),
    ) = (
        topology, fields, directory, weights, cells, book, graph, solver,
    )
    else {
        return;
    };
    seed_test_logistics_visual_proof_into(
        &mut graph,
        &mut solver,
        &mut topology,
        &mut fields,
        &mut directory,
        &weights,
        &cells,
        &book,
        None,
        None,
    );
    harness.logistics_visual_seeded = true;
    let overlay_rows = if let (Some(fire), Some(logistics_snap)) =
        (fire.as_deref(), logistics_snap.as_mut())
    {
        fill_visual_logistics_snapshot_from_seed(fire, &graph, &solver, logistics_snap)
    } else {
        0
    };
    apply_visual_logistics_minimap_defaults(
        &graph,
        policy.as_deref_mut(),
        map_views.as_deref_mut(),
        overlay_tray.as_deref_mut(),
        true,
    );
    info!(
        target: "test_harness::logistics",
        "LOG-E01 visual proof: seeded transport_edges={} logistics_edges={} overlay_rows={overlay_rows}",
        directory.by_edge.len(),
        graph.edges.len()
    );
    commands.remove_resource::<VisualLogisticsProofPending>();
}

/// Corridor book as shared read for fallback logistics seed.
#[derive(SystemParam)]
struct VisualLogisticsSeedFallbackTransport<'w> {
    launch: Option<Res<'w, EngineLaunchArgs>>,
    topology: Option<ResMut<'w, TransportTopology>>,
    fields: Option<ResMut<'w, TransportFieldStore>>,
    directory: Option<ResMut<'w, TransportEdgeDirectory>>,
    weights: Option<Res<'w, TransportCostWeights>>,
    cells: Option<Res<'w, StrategicRasterConfig>>,
    book: Option<Res<'w, CorridorConstructionBook>>,
}

/// Fallback seed when pending resource missed (LOG-E01 / VIS-08).
fn seed_visual_test_logistics_proof(
    transport: VisualLogisticsSeedFallbackTransport,
    runtime: VisualLogisticsProofRuntime,
    presentation: VisualLogisticsProofPresentation,
) {
    let VisualLogisticsSeedFallbackTransport {
        launch,
        topology,
        fields,
        directory,
        weights,
        cells,
        book,
    } = transport;
    let VisualLogisticsProofRuntime {
        graph,
        solver,
        mut harness,
        fire,
        mut logistics_snap,
    } = runtime;
    let VisualLogisticsProofPresentation {
        mut overlay_tray,
        mut policy,
        mut map_views,
    } = presentation;

    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    let graph_empty = graph.as_ref().is_none_or(|g| g.edges.is_empty());
    if harness.logistics_visual_seeded && !graph_empty {
        return;
    }
    let (
        Some(mut topology),
        Some(mut fields),
        Some(mut directory),
        Some(weights),
        Some(cells),
        Some(book),
        Some(mut graph),
        Some(mut solver),
    ) = (
        topology,
        fields,
        directory,
        weights,
        cells,
        book,
        graph,
        solver,
    )
    else {
        return;
    };
    seed_test_logistics_visual_proof_into(
        &mut graph,
        &mut solver,
        &mut topology,
        &mut fields,
        &mut directory,
        &weights,
        &cells,
        &book,
        None,
        None,
    );
    harness.logistics_visual_seeded = !graph.edges.is_empty();
    let overlay_rows = if let (Some(fire), Some(logistics_snap)) =
        (fire.as_deref(), logistics_snap.as_mut())
    {
        fill_visual_logistics_snapshot_from_seed(fire, &graph, &solver, logistics_snap)
    } else {
        0
    };
    apply_visual_logistics_minimap_defaults(
        &graph,
        policy.as_deref_mut(),
        map_views.as_deref_mut(),
        overlay_tray.as_deref_mut(),
        launch.full_capture_active(),
    );
    info!(
        target: "test_harness::logistics",
        "LOG-E01 visual proof: seeded transport_edges={} logistics_edges={} overlay_rows={overlay_rows}",
        directory.by_edge.len(),
        graph.edges.len()
    );
}







/// IND-E01/E02: Portland chain via construction commit → operational (visual / capture proof).
fn seed_visual_concrete_chain_e2e(
    launch: Option<Res<EngineLaunchArgs>>,
    base: Option<Res<State<BaseState>>>,
    mut harness: ResMut<TestWorldHarness>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    mut chain_witness: ResMut<crate::economy::activation::ConcreteChainE2eStats>,
    portland_sites: Query<&crate::economy::activation::BuildingDefinitionRef, With<crate::strategic::ConstructionSite>>,
) {
    let Some(launch) = launch.as_ref() else {
        return;
    };
    if !launch.full_capture_active() {
        return;
    }
    if !matches!(base.as_deref().map(|s| s.get()), Some(BaseState::Simulation)) {
        return;
    }
    if harness.concrete_chain_e2e_seeded {
        return;
    }
    if chain_witness.in_play_green() {
        harness.concrete_chain_e2e_seeded = true;
        harness.concrete_chain_seed_phase = 2;
        return;
    }

    const ORIGIN: crate::strategic::BuildSiteTile = crate::strategic::BuildSiteTile { x: 48, z: 48 };

    match harness.concrete_chain_seed_phase {
        0 => {
            let owner = commands.spawn_empty().id();
            crate::economy::activation::commit_concrete_portland_chain_in_play(
                &mut commit,
                chain_witness.as_mut(),
                owner,
                ORIGIN,
            );
            harness.concrete_chain_seed_phase = 1;
            info!(
                target: "test_harness::industrial",
                "IND-E02 visual seed: committed concrete_portland chain (mine → kiln → mixer)"
            );
        }
        1 => {
            let committed = portland_sites
                .iter()
                .filter(|r| {
                    crate::economy::activation::CONCRETE_PORTLAND_STEPS.contains(&r.catalog_id.as_str())
                })
                .count();
            if committed < 3 {
                return;
            }
            if !chain_witness.production_green() {
                return;
            }
            harness.concrete_chain_seed_phase = 2;
            harness.concrete_chain_e2e_seeded = true;
            info!(
                target: "test_harness::industrial",
                "IND-E01/E02 visual seed: portland chain production_green (construction commit path)"
            );
        }
        _ => {}
    }
}

/// Weather scenes ask the weather field for a RON preset; the field stays the only weather writer.
fn request_weather_preset(req: &mut WeatherPresetRequest, preset: WeatherPresetId) {
    if req.0.is_none() {
        req.0 = Some(preset);
    }
}

fn seed_weather_scene(req: &mut WeatherPresetRequest, gpu: &mut WeatherFireFieldDebugOverlay) {
    gpu.show = true;
    request_weather_preset(req, WeatherPresetId::StormFront);
}

fn seed_atmosphere_wind(req: &mut WeatherPresetRequest) {
    request_weather_preset(req, WeatherPresetId::Windy);
}

/// Pure NE yard layout: pilots side by side (`gap` tiles apart), centered on `yard_center`, every footprint
/// fully inside `ne`. Trailing pilots that cannot fit are dropped. Returns `(pilot index, origin)`.
#[must_use]
fn plan_playquad_ne_sites(
    footprints: &[(u32, u32)],
    yard_center: Vec2,
    ne: &TileRect,
    gap: u32,
) -> Vec<(usize, BuildSiteTile)> {
    let ne_w = ne.x1.saturating_sub(ne.x0);
    let ne_d = ne.y1.saturating_sub(ne.y0);
    let mut fit: Vec<(usize, u32, u32)> = Vec::new();
    let mut row_w = 0u32;
    for (i, &(w, d)) in footprints.iter().enumerate() {
        let (w, d) = (w.max(1), d.max(1));
        if d > ne_d {
            continue;
        }
        let next = row_w + w + if fit.is_empty() { 0 } else { gap };
        if next > ne_w {
            break;
        }
        row_w = next;
        fit.push((i, w, d));
    }
    let mut x = ((yard_center.x - row_w as f32 * 0.5).max(ne.x0 as f32) as u32)
        .min(ne.x1.saturating_sub(row_w));
    let mut out = Vec::with_capacity(fit.len());
    for (i, w, d) in fit {
        let z = ((yard_center.y - d as f32 * 0.5).max(ne.y0 as f32) as u32)
            .min(ne.y1.saturating_sub(d));
        out.push((i, BuildSiteTile { x, z }));
        x += w + gap;
    }
    out
}

/// PLAYTEST-QUADRANT-WORLD-001 P3: NE build order. Commits generic catalog-pilot sites through the one
/// construction funnel (`CommitConstructionSiteEvent` → `commit_construction_site_system`); the harness never
/// spawns sites directly. No archetype-named branches; no fire at t0 (fire seeds are NW-only).
/// Also switches presentation to PixelWorld3D so the (global) rain acceptance track reads there.
fn seed_playquad_ne_build_order_once(
    scene: Option<Res<ActiveTestScene>>,
    mut harness: ResMut<TestWorldHarness>,
    params: Res<WorldGenParams>,
    chunks: Query<(&Chunk, &ChunkCellMatrix)>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    mut world_mode: ResMut<crate::gui::WorldPresentationMode>,
) {
    if harness.playquad_ne_seeded || !harness.defaults_applied {
        return;
    }
    if !scene.is_some_and(|s| s.0.is_playquad()) || chunks.is_empty() {
        return;
    }
    harness.playquad_ne_seeded = true;
    world_mode.kind = crate::gui::WorldPresentationKind::PixelWorld3D;

    let (w, h) = (params.width, params.height);
    for q in PlayQuadrant::ALL {
        let r = quadrant_tile_rect(q, w, h);
        info!(
            target: "test_harness::playquad",
            "quadrant {:?} x[{},{}) y[{},{}) — {}",
            q, r.x0, r.x1, r.y0, r.y1, q.label()
        );
    }

    let catalog = crate::construction::pilot_catalog::PilotCatalog::shared();
    // Generic pick: grammar pilots first, then the rest; one site per catalog id.
    let mut pilots: Vec<&crate::construction::pilot_catalog::ResolvedPilotEntry> =
        catalog.grammar_pilots().collect();
    pilots.extend(
        catalog
            .pilots
            .iter()
            .filter(|p| p.pilot_kind != crate::construction::pilot_catalog::PilotKind::Grammar),
    );
    let mut seen = std::collections::HashSet::new();
    pilots.retain(|p| seen.insert(p.catalog_id.clone()));
    pilots.truncate(PLAYQUAD_NE_MAX_SITES);
    if pilots.is_empty() {
        warn!(target: "test_harness::playquad", "NE build order: pilot catalog empty — no sites committed");
        return;
    }

    let ne_rect = quadrant_tile_rect(PlayQuadrant::Ne, w, h);
    let ne = quadrant_aabb(PlayQuadrant::Ne, w, h);
    let water_line = params.biome_tuning.shallow_water_height_max;
    let candidates: Vec<(Vec2, f32)> = chunks
        .iter()
        .map(|(chunk, matrix)| {
            (
                chunk_center_world_tiles(chunk, matrix),
                chunk_land_burnable_fraction(matrix, water_line),
            )
        })
        .collect();
    let nearest = |min_land: f32| {
        rank_land_chunks(
            candidates.iter().enumerate().map(|(i, (c, land))| (i, *c, *land)),
            Some(&ne),
            ne.center(),
            min_land,
        )
        .first()
        .map(|(_, i)| candidates[*i].0)
    };
    let Some(yard_center) = nearest(PLAYQUAD_NE_LAND_FRACTION)
        .or_else(|| nearest(PLAYQUAD_NE_LAND_FRACTION_FALLBACK))
    else {
        warn!(target: "test_harness::playquad", "NE build order: no land chunk in NE — no sites committed");
        return;
    };

    let footprints: Vec<(u32, u32)> = pilots
        .iter()
        .map(|p| (p.footprint.width, p.footprint.depth))
        .collect();
    let owner = commands.spawn_empty().id();
    for (i, origin) in
        plan_playquad_ne_sites(&footprints, yard_center, &ne_rect, PLAYQUAD_NE_SITE_GAP_TILES)
    {
        let pilot = pilots[i];
        commit.write(crate::strategic::CommitConstructionSiteEvent {
            site_id: crate::strategic::SiteId::UNASSIGNED,
            owner,
            archetype: crate::strategic::SiteArchetype::Factory,
            origin,
            footprint: crate::strategic::FootprintTiles {
                width: pilot.footprint.width.max(1),
                depth: pilot.footprint.depth.max(1),
            },
            layer: crate::strategic::LayerType::Surface,
            catalog_id: Some(pilot.catalog_id.clone()),
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        info!(
            target: "test_harness::playquad",
            "NE build order: commit pilot={} catalog_id={} footprint={}x{} origin=({}, {})",
            pilot.id, pilot.catalog_id, pilot.footprint.width, pilot.footprint.depth, origin.x, origin.z
        );
    }
}

/// PLAN-DAM-FLOOD-BENCHMARK-v1 DF-1: load valley fixture, seed gauges, commit stub sites via funnel.
fn seed_dam_flood_valley_once(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut harness: ResMut<TestWorldHarness>,
    chunks: Query<&Chunk>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    mut world_mode: ResMut<crate::gui::WorldPresentationMode>,
    mut book: ResMut<crate::scenario::dam_flood::DamFloodBenchmarkBook>,
    mut script: ResMut<crate::scenario::script_host::EngineScriptHost>,
    mut loaded_map: ResMut<crate::scenario::LoadedScenarioMap>,
) {
    if harness.dam_flood_seeded || !harness.defaults_applied {
        return;
    }
    if (!crate::scenario::dam_flood_session_active(launch.as_deref())
        && !scene.is_some_and(|s| s.0.is_dam_flood()))
        || chunks.is_empty()
    {
        return;
    }
    harness.dam_flood_seeded = true;
    world_mode.kind = crate::gui::WorldPresentationKind::PixelWorld3D;

    let fixture = crate::scenario::dam_flood::load_dam_valley_fixture();
    // Gauges + river baseflow: dam_flood::scene_seed configures general `systems/water`.
    book.fixture_id = fixture.id.clone();
    book.outlet_flow_m3s = fixture.river_baseflow_m3s;
    book.seeded = true;
    book.enter_stage(crate::scenario::dam_flood::DamFloodStage::S0River, 0);

    // P3: load scenario file → map.initial_sites + timeline steps (no harness site literals).
    let scenario_path = launch
        .as_ref()
        .and_then(|l| l.scenario_path.as_deref())
        .unwrap_or("assets/scenarios/tests/dam_flood_df1.scenario.ron");
    if std::path::Path::new(scenario_path).exists() {
        load_scenario_file_session(
            scenario_path,
            &mut loaded_map,
            &mut commands,
            &mut commit,
            &mut script,
        );
    }

    info!(
        target: "test_harness::dam_flood",
        "seeded fixture={} baseflow_m3s={} (map water field seeded from the world)",
        fixture.id,
        fixture.river_baseflow_m3s
    );
}

/// Shared scenario-file load: parse RON, remember map, commit `initial_sites`, load the script.
/// Used by the DamFlood harness and [`load_launch_scenario_once`].
fn load_scenario_file_session(
    scenario_path: &str,
    loaded_map: &mut crate::scenario::LoadedScenarioMap,
    commands: &mut Commands,
    commit: &mut MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    script: &mut crate::scenario::script_host::EngineScriptHost,
) -> bool {
    let text = match std::fs::read_to_string(scenario_path) {
        Ok(t) => t,
        Err(err) => {
            warn!(target: "test_harness::scenario", "scenario read failed {scenario_path}: {err}");
            return false;
        }
    };
    match ron::from_str::<crate::scenario::ScenarioFileV1>(&text) {
        Ok(file) => {
            crate::scenario::remember_scenario_map(&file, loaded_map);
            if let Some(map) = loaded_map.0.clone() {
                crate::scenario::apply_scenario_map_initial_sites(&map, commands, commit);
            }
            script.load_script(file);
            info!(target: "test_harness::scenario", "loaded {scenario_path}");
            true
        }
        Err(err) => {
            warn!(target: "test_harness::scenario", "scenario parse failed {scenario_path}: {err}");
            false
        }
    }
}

/// `--scenario <non-dam path>` loads that file once on the Visual world or, with `--test studio`,
/// on the small Studio plot (steps only; the plot places its own sites). DamFlood and WaterLab load
/// their own. Same gate/schedule as the dam harness loader.
fn load_launch_scenario_once(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut harness: ResMut<TestWorldHarness>,
    chunks: Query<&Chunk>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    mut script: ResMut<crate::scenario::script_host::EngineScriptHost>,
    mut loaded_map: ResMut<crate::scenario::LoadedScenarioMap>,
) {
    if harness.launch_scenario_loaded || !harness.defaults_applied || chunks.is_empty() {
        return;
    }
    if !scene.is_some_and(|s| matches!(s.0, TestScene::Visual | TestScene::StudioPlot)) {
        return;
    }
    let Some(launch) = launch else { return };
    if crate::scenario::dam_flood_session_active(Some(&launch)) {
        return;
    }
    let Some(path) = launch.scenario_path.as_deref() else { return };
    // One attempt per world: a finished or failed script must never re-commit the initial sites.
    harness.launch_scenario_loaded = true;
    load_scenario_file_session(path, &mut loaded_map, &mut commands, &mut commit, &mut script);
}

/// DamFlood playability: map formations + camera (roads from scenario Place/LinkCorridor).
fn seed_dam_flood_play_props_once(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut harness: ResMut<TestWorldHarness>,
    mut commands: Commands,
    balance: Option<Res<crate::combat::balance::FrontBalance>>,
    mut region: Option<ResMut<VfxFireTestRegion>>,
    valley: Option<Res<crate::scenario::dam_flood::DamFloodValleyAuthorLatch>>,
    grid: Option<Res<crate::terrain::generation::water_class::WorldWaterGrid>>,
    loaded_map: Option<Res<crate::scenario::LoadedScenarioMap>>,
) {
    if harness.dam_flood_play_props || !harness.dam_flood_seeded {
        return;
    }
    if !crate::scenario::dam_flood_session_active(launch.as_deref())
        && !scene.is_some_and(|s| s.0.is_dam_flood())
    {
        return;
    }
    // Wait until authored valley wiped the ocean/lake world.
    if !valley.is_some_and(|v| v.done) {
        return;
    }
    harness.dam_flood_play_props = true;

    let fixture = crate::scenario::dam_flood::load_dam_valley_fixture();
    let (cx, cz, pad) = loaded_map
        .as_ref()
        .and_then(|m| m.0.as_ref())
        .and_then(|m| m.camera.as_ref())
        .map(|c| (c.center.0, c.center.1, c.pad_tiles))
        .unwrap_or((fixture.narrows_tile.0, fixture.narrows_tile.1, 36.0));

    if let Some(region) = region.as_mut() {
        region.set_bounds(
            Vec2::new((cx as f32 - pad).max(0.0), (cz as f32 - pad).max(0.0)),
            Vec2::new(cx as f32 + pad, cz as f32 + pad),
            1,
        );
    }

    if let (Some(balance), Some(map)) = (
        balance.as_ref(),
        loaded_map.as_ref().and_then(|m| m.0.as_ref()),
    ) {
        crate::scenario::apply_scenario_map_formations(
            map,
            &mut commands,
            balance,
            grid.as_deref(),
        );
    }

    info!(target: "test_harness::dam_flood", "play props: map formations + camera (roads from scenario RON)");
}

/// PlayQuad dry→wet: after [`PLAYQUAD_RAIN_DELAY_FRAMES`] request the StormFront preset once. The weather
/// field stays the only weather writer (this sends a `WeatherPresetRequest`, nothing else).
fn request_playquad_wet_phase_once(
    scene: Option<Res<ActiveTestScene>>,
    mut harness: ResMut<TestWorldHarness>,
    mut weather_preset: ResMut<WeatherPresetRequest>,
) {
    if harness.playquad_rain_requested || !harness.defaults_applied {
        return;
    }
    if !scene.is_some_and(|s| s.0.is_playquad()) {
        return;
    }
    if harness.post_enter_sim_frame < PLAYQUAD_RAIN_DELAY_FRAMES {
        return;
    }
    harness.playquad_rain_requested = true;
    weather_preset.0 = Some(WeatherPresetId::StormFront);
    info!(
        target: "test_harness::playquad",
        "wet phase: StormFront requested at sim frame {}",
        harness.post_enter_sim_frame
    );
}

fn apply_test_scene_defaults(
    scene: Option<Res<ActiveTestScene>>,
    mut harness: ResMut<TestWorldHarness>,
    params: Res<WorldGenParams>,
    mut wx: ResMut<WeatherVisualSettings>,
    mut gpu: ResMut<WeatherFireFieldDebugOverlay>,
    mut focus_debug: ResMut<crate::gui::CameraFocusDebug>,
    mut tile_debug: ResMut<crate::gui::TileGpuDebugSettings>,
    mut presentation: ResMut<crate::gui::MapViewPresentationStates>,
    mut raster_dirty: ResMut<crate::render::TileWorldFallbackRasterDirty>,
    mut weather_preset: ResMut<WeatherPresetRequest>,
    mut commands: Commands,
    mut fire_q: Query<(
        Entity,
        &Chunk,
        &mut ChunkCellMatrix,
        &mut ChunkSurfaceFire,
        Option<&mut ChunkFireOverlay>,
        &mut ChunkSmokeField,
    )>,
    mut fuel_q: Query<&mut ChunkFuelProfile>,
    mut vfx_region: Option<ResMut<VfxFireTestRegion>>,
) {
    let Some(kind) = scene.as_ref().map(|r| r.0) else {
        return;
    };
    if harness.defaults_applied {
        return;
    }
    let sim = presentation.get_mut(crate::gui::MapViewInstanceId::SimulationMap);
    sim.overlays.fire_heat = match kind {
        TestScene::None
        | TestScene::City
        | TestScene::BuildReadability
        | TestScene::StudioPlot
        | TestScene::SubFx => false,
        // `--test weather` keeps the heat overlay chrome it already had; it still does not seed fire.
        TestScene::Weather => true,
        other => other.seeds_fire_overlay(),
    };
    sim.bump_revision();

    let weather_chrome = !matches!(
        kind,
        TestScene::City | TestScene::BuildReadability | TestScene::StudioPlot | TestScene::Vfx
    );
    wx.enabled = weather_chrome;
    wx.overlay = weather_chrome;
    wx.particles = weather_chrome;
    gpu.show = false;

    match kind {
        TestScene::Weather => {
            seed_weather_scene(&mut weather_preset, &mut gpu);
        }
        TestScene::Fire | TestScene::Vfx => {
            tile_debug.use_batched_mesh_overlay = true;
            // Dry weather: these scenes show fire, and the seeded climate can open with rain that puts it out.
            request_weather_preset(&mut weather_preset, WeatherPresetId::Calm);
        }
        TestScene::Atmosphere => {
            seed_atmosphere_wind(&mut weather_preset);
            let mut fi = 0u32;
            for mut prof in &mut fuel_q {
                if fi >= 3 {
                    break;
                }
                prof.structure_overlay = Some(fuel_depot_profile().to_fuel_layer_overlay());
                fi += 1;
            }
        }
        TestScene::SubFx => {
            seed_weather_scene(&mut weather_preset, &mut gpu);
            seed_atmosphere_wind(&mut weather_preset);
            sim.overlays.fire_heat = false;
            sim.bump_revision();
        }
        TestScene::Visual => {
            wx.particles = true;
            wx.background_aesthetic = true;
            // LOD yellow/green chunk squares: hard OFF. Paint only with CAMERA_FOCUS_DEBUG=1
            // + CameraFocusDebug.enabled (see CameraFocusDebug::lod_paint_active).
            focus_debug.enabled = false;
            // Batched overlay may stay on for non-LOD instance channels (footprint/site) —
            // LOD FOCUS/TERRAIN emission is independently gated by lod_paint_active.
            tile_debug.use_batched_mesh_overlay = true;
            request_weather_preset(&mut weather_preset, WeatherPresetId::Windy);
            gpu.show = false;
            // Weather: windy preset so smoke/embers drift in play checks.
            let mut fi = 0u32;
            for mut prof in &mut fuel_q {
                if fi >= 4 {
                    break;
                }
                prof.structure_overlay = Some(fuel_depot_profile().to_fuel_layer_overlay());
                fi += 1;
            }
        }
        TestScene::VfxSandbox => {
            wx.particles = true;
            wx.background_aesthetic = true;
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = false;
            gpu.show = false;
            // Visible GPU precip streaks: a storm front from the weather presets.
            request_weather_preset(&mut weather_preset, WeatherPresetId::StormFront);
            let mut fi = 0u32;
            for mut prof in &mut fuel_q {
                if fi >= 4 {
                    break;
                }
                prof.structure_overlay = Some(fuel_depot_profile().to_fuel_layer_overlay());
                fi += 1;
            }
        }
        TestScene::PlayQuad => {
            // NW fire (seeded below, quadrant rect) · NE build sites (`seed_playquad_ne_build_order_once`) ·
            // rain is global and dry-first: Windy now, StormFront after `PLAYQUAD_RAIN_DELAY_FRAMES`
            // (`request_playquad_wet_phase_once`). Product WeatherVfx only — no harness test-particle chrome.
            wx.enabled = true;
            wx.overlay = true;
            wx.particles = false;
            wx.background_aesthetic = true;
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = true;
            gpu.show = false;
            seed_atmosphere_wind(&mut weather_preset);
        }
        TestScene::DamFlood => {
            // DF-1: valley fixture + gauges; weather on for later fuel-drying stages; no fire at t0.
            wx.enabled = true;
            wx.overlay = true;
            wx.particles = false;
            wx.background_aesthetic = true;
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = true;
            gpu.show = false;
            // Fire layer stays on: the scene burns vegetation (strikes, S9) and with `fire_heat`
            // off the fire extract drops every chunk, so flames never draw (CLOSE-F2).
            // Calm weather: Windy's storm lows brought lightning + 11 m/s ember spotting that burnt
            // ~25% of the valley before S1. Fire belongs to the strike and S9; calm still dries fuel.
            request_weather_preset(&mut weather_preset, WeatherPresetId::Calm);
        }
        TestScene::WaterLab | TestScene::RoadLab => {
            // Water lab: no weather (rain would muddy the river budgets); water overlay only.
            wx.enabled = false;
            wx.overlay = false;
            wx.particles = false;
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = true;
            gpu.show = false;
        }
        TestScene::BigMap | TestScene::HugeMap => {
            // WS-0: stress extent only (multi-front / paging content residual). Quiet chrome for measure.
            wx.enabled = false;
            wx.overlay = false;
            wx.particles = false;
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = false;
            gpu.show = false;
            sim.overlays.fire_heat = false;
            sim.bump_revision();
        }
        TestScene::City => {
            // Town stamps are the play raster. No fire overlay, weather particles, or wind field.
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = false;
            wx.enabled = false;
            wx.overlay = false;
            wx.particles = false;
            gpu.show = false;
            sim.overlays.fire_heat = false;
            sim.bump_revision();
        }
        TestScene::BuildReadability | TestScene::StudioPlot => {
            // Catalog pilots / studio plot + massing silhouette — construction chrome, no VFX.
            focus_debug.enabled = false;
            tile_debug.use_batched_mesh_overlay = true;
            wx.enabled = false;
            wx.overlay = false;
            wx.particles = false;
            gpu.show = false;
            sim.overlays.fire_heat = false;
            sim.bump_revision();
        }
        TestScene::None => {}
    }

    let needs_fire = kind.seeds_fire_overlay();
    if needs_fire && fire_q.is_empty() {
        raster_dirty.bump();
        return;
    }
    if needs_fire {
        // Seed ECS heat only — SharedOverlayFieldBuffers is owned by
        // `sync_shared_overlay_from_simulation` (VT-4). Dual-writing froze overlay hash.
        apply_test_scene_fire_seeds(
            kind,
            &params,
            &mut fire_q,
            &mut commands,
            vfx_region.as_deref_mut(),
        );
    }
    harness.defaults_applied = true;
    raster_dirty.bump();
}

/// Normalized zoom for VA2 macro icon probe (`--test visual` only).









/// False while rain heavy enough to put fires out covers the whole map: a fire it put out stays out.
fn rain_lets_fires_burn(weather: Query<&crate::systems::weather::ChunkWeather>) -> bool {
    weather.is_empty()
        || weather.iter().any(|w| !crate::systems::fire::rain_mm_h_blocks_neighbor_spread(w.rain_mm_h))
}

/// Re-arm harness fire after rain/fuel sim so extract always sees [`FireLightEmission`].
/// Only rewrites when burning chunk count drops — and at most every [`FIRE_REARM_COOLDOWN_FRAMES`].
/// Does **not** write [`SharedOverlayFieldBuffers`] (extract owns that — VT-4).
fn preserve_test_scene_fire_after_sim_tick(
    scene: Option<Res<ActiveTestScene>>,
    mut harness: ResMut<TestWorldHarness>,
    params: Res<WorldGenParams>,
    frame: Res<FrameCount>,
    mut commands: Commands,
    mut fire_q: Query<(
        Entity,
        &Chunk,
        &mut ChunkCellMatrix,
        &mut ChunkSurfaceFire,
        Option<&mut ChunkFireOverlay>,
        &mut ChunkSmokeField,
    )>,
    mut vfx_region: Option<ResMut<VfxFireTestRegion>>,
) {
    let Some(active) = scene else {
        return;
    };
    if !harness.defaults_applied || !active.0.seeds_fire_overlay() {
        return;
    }
    let want = test_scene_fire_seed_count(active.0) as usize;
    if want == 0 {
        return;
    }
    let burning = fire_q
        .iter()
        .filter(|(_, _, _, fire, _, _)| fire.heat >= crate::render::CHUNK_FIRE_OVERLAY_DISPLAY_MIN)
        .count();
    // Re-ignite only once the fire is entirely out (the stands then have the regrowth clock to show).
    if burning > 0 {
        harness.fire_rearm_fail_streak = 0;
        return;
    }
    if harness.fire_rearm_fail_streak >= FIRE_REARM_MAX_FAIL_STREAK {
        return;
    }
    let last = harness.last_fire_rearm_frame;
    if last > 0 && frame.0.saturating_sub(last) < FIRE_REARM_COOLDOWN_FRAMES {
        return;
    }
    harness.last_fire_rearm_frame = frame.0;
    apply_test_scene_fire_seeds(
        active.0,
        &params,
        &mut fire_q,
        &mut commands,
        vfx_region.as_deref_mut(),
    );
    harness.fire_rearm_fail_streak = harness.fire_rearm_fail_streak.saturating_add(1);
    if harness.fire_rearm_fail_streak >= FIRE_REARM_MAX_FAIL_STREAK {
        warn!(
            target: "test_harness::fire",
            "stopping fire re-arm after {FIRE_REARM_MAX_FAIL_STREAK} fails (burning=0 want={want}) — fire cannot stick"
        );
    } else {
        info!(
            target: "test_harness::fire",
            "re-armed test fire burning={burning} want={want} frame={} fail_streak={}",
            frame.0,
            harness.fire_rearm_fail_streak
        );
    }
}

/// Publish world-space fire test bounds once defaults + seeds have run.
fn publish_vfx_fire_test_region_after_defaults(
    scene: Option<Res<ActiveTestScene>>,
    harness: Res<TestWorldHarness>,
    params: Res<WorldGenParams>,
    fire_q: Query<(Entity, &Chunk, &ChunkCellMatrix, &ChunkSurfaceFire)>,
    mut region: ResMut<VfxFireTestRegion>,
) {
    if !harness.defaults_applied {
        return;
    }
    if !scene.is_some_and(|s| s.0.arms_fire_camera_focus()) {
        return;
    }
    if region.is_valid() {
        return;
    }
    publish_vfx_fire_test_region(params.as_ref(), &fire_q, region.as_mut());
}

pub(crate) fn chunk_center_world_tiles(chunk: &Chunk, matrix: &ChunkCellMatrix) -> Vec2 {
    let sx = matrix.size.x.max(1) as f32;
    let sy = matrix.size.y.max(1) as f32;
    Vec2::new(
        chunk.coord.x as f32 * sx + sx * 0.5,
        chunk.coord.y as f32 * sy + sy * 0.5,
    )
}

pub(crate) fn chunk_land_burnable_fraction(matrix: &ChunkCellMatrix, water_line: f32) -> f32 {
    let n = matrix.elevation.len();
    if n == 0 {
        return 0.0;
    }
    let mut land = 0u32;
    for i in 0..n {
        if matrix.elevation[i] > water_line {
            land += 1;
        }
    }
    land as f32 / n as f32
}

/// Prefer land near the anchor — ocean chunks extinguish heat and leave an empty gizmo over water.
///
/// `region = None`: nearest land to world center (legacy, all non-quadrant scenes).
/// `region = Some(aabb)`: only chunks whose center is inside the AABB, nearest its center
/// (PLAYTEST-QUADRANT-WORLD-001 P3: NW fire).
fn seed_test_fire_in_region(
    params: &WorldGenParams,
    fire_q: &mut Query<(
        Entity,
        &Chunk,
        &mut ChunkCellMatrix,
        &mut ChunkSurfaceFire,
        Option<&mut ChunkFireOverlay>,
        &mut ChunkSmokeField,
    )>,
    count: u32,
    heat: f32,
    fuel: f32,
    region: Option<TileAabb>,
) -> Option<(Vec2, Vec2, u32)> {
    if params.width == 0 || params.height == 0 || count == 0 {
        return None;
    }
    let anchor = region.as_ref().map_or_else(
        || Vec2::new(params.width as f32 * 0.5, params.height as f32 * 0.5),
        TileAabb::center,
    );
    let water_line = params.biome_tuning.shallow_water_height_max;
    // Land-only — no ocean fallback (water fire was an operator bug).
    let ranked = rank_land_chunks(
        fire_q.iter().map(|(e, chunk, matrix, _, _, _)| {
            (
                e,
                chunk_center_world_tiles(chunk, matrix),
                chunk_land_burnable_fraction(matrix, water_line),
            )
        }),
        region.as_ref(),
        anchor,
        0.5,
    );
    if ranked.is_empty() {
        return None;
    }
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    let mut seeded = 0u32;
    for (_, entity) in ranked.into_iter().take(count as usize) {
        if let Ok((_, chunk, matrix, mut f, ovl, mut smoke)) = fire_q.get_mut(entity) {
            // One ignition patch (a few cells) on live fuel near the chunk centre. The chunk itself is left as
            // world generation made it: the fire spreads through the forest by the sim, not by a seeded slab.
            let mut land_heat_sum = 0.0_f32;
            let mut land_cells = 0u32;
            if let Some(mut ovl) = ovl {
                let (sx, sy) = (matrix.size.x as i32, matrix.size.y as i32);
                let n = ovl.heat.len().min(matrix.elevation.len());
                if ovl.fuel.len() >= n {
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (x, y) = (sx / 2 + dx, sy / 2 + dy);
                            if x < 0 || y < 0 || x >= sx || y >= sy {
                                continue;
                            }
                            let i = (y * sx + x) as usize;
                            if i >= n
                                || matrix.elevation[i] <= water_line
                                || matrix.water.get(i).is_some_and(|c| c.is_open_water())
                                || ovl.fuel[i] < crate::systems::fire::combustion::MIN_CELL_FUEL_FOR_SPREAD
                            {
                                continue;
                            }
                            ovl.heat[i] = ovl.heat[i].max(heat);
                            land_heat_sum += ovl.heat[i];
                            land_cells = land_cells.saturating_add(1);
                        }
                    }
                }
            }
            if land_cells == 0 {
                continue;
            }
            f.heat = f.heat.max(land_heat_sum / land_cells as f32);
            let _ = fuel;
            // VFX sandbox: visible smoke column on burn chunks (Layer-B extract → gray puffs).
            smoke.density = smoke.density.max(0.78);
            smoke.toxicity = smoke.toxicity.max(0.22);
            smoke.visibility_penalty = smoke.visibility_penalty.max(0.45);
            seeded += 1;
            let origin = chunk_world_origin(chunk.coord, matrix.size);
            let extent = Vec2::new(matrix.size.x.max(1) as f32, matrix.size.y.max(1) as f32);
            min = min.min(origin);
            max = max.max(origin + extent);
        }
    }
    if seeded == 0 {
        return None;
    }
    let world_max = Vec2::new(params.width as f32, params.height as f32);
    min = (min - Vec2::splat(4.0)).max(Vec2::ZERO);
    max = (max + Vec2::splat(4.0)).min(world_max);
    Some((min, max, seeded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{fill_logistics_snapshot, FireSimulationSnapshot, LogisticsVisualSnapshot};
    use crate::systems::sim_control::SimStepStamp;

    #[test]
    fn arm_debug_quick_sets_test_scene_and_resets_defaults_latch() {
        let mut pending = DebugQuickWorldGenPending::default();
        let mut harness = TestWorldHarness {
            defaults_applied: true,
            ..Default::default()
        };
        arm_debug_quick_world_gen(
            &mut pending,
            &mut harness,
            DebugManeuver::DemoOpen,
            TestScene::VfxSandbox,
        );
        assert!(pending.active);
        assert_eq!(pending.test_scene, TestScene::VfxSandbox);
        assert!(!harness.active);
        assert!(!harness.defaults_applied);
    }

    fn launch_for(name: &str) -> (EngineLaunchArgs, DebugManeuver) {
        let l = EngineLaunchArgs::from_cli(Some(name.into()), false, None);
        let m = l.maneuver;
        (l, m)
    }

    /// PQ-S2: playquad → exactly Standard 512², chunk matrix authoritative, 0 towns.
    #[test]
    fn playquad_params_are_standard_512_chunk_authoritative() {
        let (l, m) = launch_for("playquad");
        let p = world_gen_params_for_maneuver(&l, m);
        assert_eq!((p.width, p.height), (512, 512));
        assert_eq!(p.field_storage, TerrainFieldStorage::ChunkCellMatrixAuthoritative);
        assert_eq!(p.settlement_count, 0);
        assert_eq!(p.seed, TestScene::PLAYQUAD_WORLD_SEED);
        assert_eq!(
            (p.width / 2) % crate::terrain::world_scale_contract::CHUNK_TILES_SIM,
            0,
            "quadrant split is chunk-aligned"
        );
    }

    /// DF-1: dam flood valley uses Medium 640² + fixed seed 77.
    #[test]
    fn dam_flood_params_are_medium_640() {
        let (l, m) = launch_for("dam");
        assert_eq!(l.test_scene, TestScene::DamFlood);
        let p = world_gen_params_for_maneuver(&l, m);
        assert_eq!((p.width, p.height), (640, 640));
        assert_eq!(p.seed, TestScene::DAM_FLOOD_WORLD_SEED);
    }

    /// WS-0: `--test bigmap` → 1248² (base) chunk-authoritative; `--test hugemap` → 3424² (large).
    #[test]
    fn stress_map_params_match_ws0_extents() {
        let (big_l, big_m) = launch_for("bigmap");
        assert_eq!(big_l.test_scene, TestScene::BigMap);
        assert_eq!(TestScene::BigMap.stress_map_tiles(), Some(1248));
        let big = world_gen_params_for_maneuver(&big_l, big_m);
        assert_eq!((big.width, big.height), (1248, 1248));
        assert_eq!(big.field_storage, TerrainFieldStorage::ChunkCellMatrixAuthoritative);
        assert_eq!(big.settlement_count, 0);
        assert_eq!(big.width % crate::terrain::world_scale_contract::CHUNK_TILES_SIM, 0);

        let (huge_l, huge_m) = launch_for("hugemap");
        assert_eq!(huge_l.test_scene, TestScene::HugeMap);
        assert_eq!(TestScene::HugeMap.stress_map_tiles(), Some(3424));
        let huge = world_gen_params_for_maneuver(&huge_l, huge_m);
        assert_eq!((huge.width, huge.height), (3424, 3424));
        assert_eq!(huge.field_storage, TerrainFieldStorage::ChunkCellMatrixAuthoritative);
        assert_eq!(huge.settlement_count, 0);
        assert_eq!(huge.width % crate::terrain::world_scale_contract::CHUNK_TILES_SIM, 0);

        // FrameScreen stays tactical-small even when the CLI scene is a stress map.
        let mut framed = launch_for("bigmap").0;
        framed.maneuver = DebugManeuver::FrameScreen;
        let p = world_gen_params_for_maneuver(&framed, DebugManeuver::FrameScreen);
        assert_eq!(p.width, TileExtentPreset::TacticalSmall.tiles_per_axis());
    }

    /// General scenes share the harness extent; hand-placed scenes and the frame test keep theirs.
    #[test]
    fn scenes_use_their_extents() {
        let harness = HARNESS_EXTENT_PRESET.tiles_per_axis();
        assert_eq!(harness, crate::terrain::world_scale_contract::WORLD_HARNESS_TILES_AXIS);
        for (name, side) in [("studio", 320), ("vfx", 320), ("subfx", 320), ("roads", 256), ("waterlab", 256)] {
            let (l, m) = launch_for(name);
            assert_eq!(world_gen_params_for_maneuver(&l, m).width, side, "--test {name}");
        }
        for name in ["city", "buildread", "visual", "demo", "sandbox", "unittest"] {
            let (l, m) = launch_for(name);
            if m == DebugManeuver::UnittestWorld {
                continue; // fixture-defined extent, untouched
            }
            let p = world_gen_params_for_maneuver(&l, m);
            assert_eq!((p.width, p.height), (harness, harness), "--test {name}");
        }
        let (l, m) = launch_for("frame");
        assert_eq!(m, DebugManeuver::FrameScreen);
        let p = world_gen_params_for_maneuver(&l, m);
        assert_eq!(p.width, TileExtentPreset::TacticalSmall.tiles_per_axis());
        // Even a playquad launch never widens the FrameScreen world.
        let mut pq = launch_for("playquad").0;
        pq.maneuver = DebugManeuver::FrameScreen;
        let p = world_gen_params_for_maneuver(&pq, DebugManeuver::FrameScreen);
        assert_eq!(p.width, TileExtentPreset::TacticalSmall.tiles_per_axis());
    }

    /// PQ-X1: buildread keeps its fire / weather chrome off while playquad opts in.
    #[test]
    fn buildread_chrome_stays_off_playquad_opts_in() {
        let br = TestScene::BuildReadability;
        assert!(!br.seeds_fire_overlay() && !br.seeds_weather() && !br.menu_vfx_bootstrap());
        assert_eq!(test_scene_fire_seed_count(br), 0);
        assert!(test_scene_fire_seed_count(TestScene::PlayQuad) > 0);
    }

    /// PQ-F1: playquad fire touches only land chunks inside NW (+Y north), nothing else.
    #[test]
    fn playquad_fire_seeds_only_inside_nw() {
        use crate::engine::playquad::{quadrant_of, PlayQuadrant};
        use bevy::ecs::system::RunSystemOnce;

        let mut params = WorldGenParams::default();
        params.apply_tile_extent_preset(TileExtentPreset::Standard);
        let slab = UVec2::splat(crate::terrain::world_scale_contract::CHUNK_TILES_SIM);
        let n = (params.width / slab.x) as i32;
        let mut world = World::new();
        for cy in 0..n {
            for cx in 0..n {
                let mut matrix = ChunkCellMatrix::new(slab);
                matrix.elevation.fill(0.9); // land everywhere
                let cells = matrix.elevation.len();
                world.spawn((
                    Chunk { coord: IVec2::new(cx, cy) },
                    matrix,
                    ChunkSurfaceFire { heat: 0.0, fuel: 1.0 },
                    ChunkFireOverlay {
                        heat: vec![0.0; cells],
                        fuel: vec![1.0; cells],
                        smoke: vec![0.0; cells],
                        toxic: vec![0.0; cells],
                        burn_hold: vec![0; cells],
                    },
                    ChunkSmokeField::default(),
                ));
            }
        }
        world.insert_resource(params.clone());
        let region = Some(quadrant_aabb(PlayQuadrant::Nw, params.width, params.height));
        let bounds = world
            .run_system_once(
                move |p: Res<WorldGenParams>,
                      mut q: Query<(
                    Entity,
                    &Chunk,
                    &mut ChunkCellMatrix,
                    &mut ChunkSurfaceFire,
                    Option<&mut ChunkFireOverlay>,
                    &mut ChunkSmokeField,
                )>| {
                    seed_test_fire_in_region(&p, &mut q, 6, 0.85, 0.7, region)
                },
            )
            .expect("system ran");
        assert_eq!(bounds.expect("NW has land").2, 6);

        let mut burning = 0;
        let mut q = world.query::<(&Chunk, &ChunkCellMatrix, &ChunkSurfaceFire)>();
        for (chunk, matrix, fire) in q.iter(&world) {
            if fire.heat <= 0.0 {
                continue;
            }
            burning += 1;
            let c = chunk_center_world_tiles(chunk, matrix);
            assert_eq!(
                quadrant_of(c, params.width, params.height),
                Some(PlayQuadrant::Nw),
                "burning chunk {:?} outside NW",
                chunk.coord
            );
        }
        assert_eq!(burning, 6);
    }

    #[test]
    fn ne_sites_fit_inside_ne_and_are_ordered() {
        use crate::engine::playquad::quadrant_tile_rect;
        let ne = quadrant_tile_rect(PlayQuadrant::Ne, 512, 512);
        let yard = Vec2::new(384.0, 384.0);
        let sites = plan_playquad_ne_sites(&[(10, 6), (8, 8), (12, 5)], yard, &ne, 2);
        assert_eq!(sites.len(), 3);
        let fps = [(10u32, 6u32), (8, 8), (12, 5)];
        let mut prev_end = 0;
        for (i, o) in &sites {
            let (w, d) = fps[*i];
            assert!(ne.contains(o.x, o.z) && ne.contains(o.x + w - 1, o.z + d - 1), "{o:?}");
            assert!(o.x >= prev_end, "footprints do not overlap");
            prev_end = o.x + w;
        }
        // Edge yard: shifted back inside NE, never past the world edge.
        let edge = plan_playquad_ne_sites(&[(10, 6), (8, 8)], Vec2::new(511.0, 511.0), &ne, 2);
        for (i, o) in &edge {
            let (w, d) = [(10u32, 6u32), (8, 8)][*i];
            assert!(o.x + w <= ne.x1 && o.z + d <= ne.y1);
        }
        // A pilot that cannot fit the NE quadrant is dropped, not clipped.
        assert!(plan_playquad_ne_sites(&[(300, 4)], yard, &ne, 2).is_empty());
    }

    /// Rain is dry-first: no StormFront request until the delay, then exactly one.
    #[test]
    fn playquad_wet_phase_waits_for_the_dry_opening() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(ActiveTestScene(TestScene::PlayQuad));
        world.insert_resource(TestWorldHarness {
            defaults_applied: true,
            post_enter_sim_frame: PLAYQUAD_RAIN_DELAY_FRAMES - 1,
            ..Default::default()
        });
        world.init_resource::<WeatherPresetRequest>();
        world.run_system_once(request_playquad_wet_phase_once).unwrap();
        assert!(world.resource::<WeatherPresetRequest>().0.is_none());
        world.resource_mut::<TestWorldHarness>().post_enter_sim_frame = PLAYQUAD_RAIN_DELAY_FRAMES;
        world.run_system_once(request_playquad_wet_phase_once).unwrap();
        assert_eq!(
            world.resource::<WeatherPresetRequest>().0,
            Some(WeatherPresetId::StormFront)
        );
        assert!(world.resource::<TestWorldHarness>().playquad_rain_requested);
        // Not a PlayQuad scene: never requests.
        world.insert_resource(ActiveTestScene(TestScene::BuildReadability));
        world.resource_mut::<WeatherPresetRequest>().0 = None;
        world.resource_mut::<TestWorldHarness>().reset_playquad_latches();
        world.run_system_once(request_playquad_wet_phase_once).unwrap();
        assert!(world.resource::<WeatherPresetRequest>().0.is_none());
    }

    #[test]
    fn seed_test_logistics_visual_proof_populates_graph_and_solver() {
        let mut graph = LogisticsGraph::default();
        let mut solver = ThroughputSolverState::default();
        seed_test_logistics_graph_fallback(&mut graph, &mut solver);
        assert_eq!(graph.edges.len(), 2);
        assert!(solver.load[1] > 0.0);

        let fire = FireSimulationSnapshot {
            stamp: SimStepStamp::new(1, 0),
            ..Default::default()
        };
        let mut snapshot = LogisticsVisualSnapshot::default();
        fill_logistics_snapshot(&fire, Some(&graph), Some(&solver), None, &mut snapshot);
        assert!(snapshot.active_overlay_rows >= 2);
    }
}
