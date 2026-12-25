//! DamFlood **example scenario** harness (PLAN-DAM-FLOOD-BENCHMARK-v1).
//!
//! Lives under [`crate::scenario`] — not a sim domain. Configures general water / gauge /
//! barrier / time-skip so a player-style dam → flood chain can be scored.
//! Does **not** own water truth. See [`crate::dev::plan_scenario_vs_systems_and_research_v1`].

mod author_valley;
mod fixture;
mod scene_seed;

pub use author_valley::{
    author_dam_flood_valley_catalog_look_system, author_dam_flood_valley_rearm_water_system,
    author_dam_flood_valley_system, dry_dam_water_grid_system, DamFloodValleyAuthorLatch,
};
pub use fixture::{
    load_dam_valley_fixture, resolve_dam_flood_extended_sites, DamFloodExtendedSite,
    DamFloodExtendedSiteRejection, DamFloodExtendedSiteResolve, DamValleyFixture,
    DAM_VALLEY_FIXTURE_REL,
};
pub use scene_seed::{
    enqueue_dam_flood_water_config_system, mirror_dam_integrity_into_book_system,
    mirror_stands_into_dam_book_system, mirror_water_into_dam_book_system,
};

use bevy::prelude::*;


/// Benchmark narrative stage (counts-only dump). Sole writer: scenario / harness ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Reflect)]
#[reflect(Default)]
pub enum DamFloodStage {
    #[default]
    S0River,
    S1Build,
    S2Impound,
    S3Drown,
    S4Operate,
    S5Strike,
    S6Leak,
    S7Collapse,
    S8Recede,
    S9DryBurn,
}

impl DamFloodStage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::S0River => "S0River",
            Self::S1Build => "S1Build",
            Self::S2Impound => "S2Impound",
            Self::S3Drown => "S3Drown",
            Self::S4Operate => "S4Operate",
            Self::S5Strike => "S5Strike",
            Self::S6Leak => "S6Leak",
            Self::S7Collapse => "S7Collapse",
            Self::S8Recede => "S8Recede",
            Self::S9DryBurn => "S9DryBurn",
        }
    }

    #[must_use]
    pub fn from_mark_name(name: &str) -> Option<Self> {
        match name {
            "S0River" => Some(Self::S0River),
            "S1Build" => Some(Self::S1Build),
            "S2Impound" => Some(Self::S2Impound),
            "S3Drown" => Some(Self::S3Drown),
            "S4Operate" => Some(Self::S4Operate),
            "S5Strike" => Some(Self::S5Strike),
            "S6Leak" => Some(Self::S6Leak),
            "S7Collapse" => Some(Self::S7Collapse),
            "S8Recede" => Some(Self::S8Recede),
            "S9DryBurn" => Some(Self::S9DryBurn),
            _ => None,
        }
    }
}

/// Benchmark dump counters + stage clock (mirrors general water; not a second water writer).
#[derive(Resource, Debug, Clone, Reflect)]
#[reflect(Resource)]
pub struct DamFloodBenchmarkBook {
    pub stage: DamFloodStage,
    pub stage_entry_tick: [u64; 10],
    pub water_mass_m3: f64,
    pub inundated_tiles: u32,
    pub dam_integrity_mean: f32,
    pub outlet_flow_m3s: f32,
    pub spillway_flow_m3s: f32,
    pub breach_flow_m3s: f32,
    pub stand_live: u32,
    pub stand_drowned: u32,
    pub stand_dead: u32,
    pub fuel_moisture_mean: f32,
    pub hydro_mw: f32,
    pub thermal_mw: f32,
    pub solver_ms: f32,
    pub fixture_id: String,
    pub seeded: bool,
    /// Latched while stage == S0 (DF-2 matrix).
    pub s0_gauge_balance_err: f32,
    /// Latched while stage == S2Impound (DF-2 matrix).
    pub s2_downstream_ratio: f32,
    /// Peak drowned stand count (S3).
    pub s3_drowned_peak: u32,
    /// Peak hydro MW seen at/after S4Operate (DF-6 matrix).
    pub s4_hydro_mw_peak: f32,
    /// DF-7: metres between strike impact and aim (latched on first impact).
    pub s5_impact_err_m: f32,
    /// DF-8/9: water-solver seconds from the breach to the breach wave's arrival at G3 (the first
    /// time G3's real cross-section flux stays above its operate-stage level by a wave's margin).
    pub s7_wave_arrival_g3_s: f32,
    /// DF-5/S9: dead-stand burn rate / live-stand burn rate (latched when > 1).
    pub s9_burn_rate_dead_over_live: f32,
    /// Water-solver clock (`SurfaceWaterField::elapsed_s`) when the dam broke (-1 = intact). The
    /// solver clock, not sim time + time skip: skipped hours are not water that travelled.
    pub breach_sim_s: f32,
    /// G3 flux (m3/s) before the breach: its level during the operate stage with the gates open.
    pub breach_g3_baseline_m3s: f32,
    /// Running level of G3's flux while the dam operates (-1 = not sampled yet).
    pub g3_flux_operate_m3s: f32,
    /// Consecutive frames G3's flux stood above the wave margin.
    pub g3_wave_hits: u8,
}

impl Default for DamFloodBenchmarkBook {
    fn default() -> Self {
        Self {
            stage: DamFloodStage::S0River,
            stage_entry_tick: [0; 10],
            water_mass_m3: 0.0,
            inundated_tiles: 0,
            dam_integrity_mean: 0.0,
            outlet_flow_m3s: 0.0,
            spillway_flow_m3s: 0.0,
            breach_flow_m3s: 0.0,
            stand_live: 0,
            stand_drowned: 0,
            stand_dead: 0,
            fuel_moisture_mean: 0.0,
            hydro_mw: 0.0,
            thermal_mw: 0.0,
            solver_ms: 0.0,
            fixture_id: String::new(),
            seeded: false,
            s0_gauge_balance_err: 1.0,
            s2_downstream_ratio: 1.0,
            s3_drowned_peak: 0,
            s4_hydro_mw_peak: 0.0,
            s5_impact_err_m: 999.0,
            s7_wave_arrival_g3_s: 0.0,
            s9_burn_rate_dead_over_live: 0.0,
            breach_sim_s: -1.0,
            breach_g3_baseline_m3s: 0.0,
            g3_flux_operate_m3s: -1.0,
            g3_wave_hits: 0,
        }
    }
}

impl DamFloodBenchmarkBook {
    pub fn enter_stage(&mut self, stage: DamFloodStage, tick: u64) {
        self.stage = stage;
        let i = stage as usize;
        if i < self.stage_entry_tick.len() && self.stage_entry_tick[i] == 0 {
            self.stage_entry_tick[i] = tick;
        }
    }
}

/// Latch [`DamFloodStage`] from generic [`crate::scenario::ScenarioStageMarked`] steps.
fn observe_mark_stage_system(
    mut marks: MessageReader<crate::scenario::ScenarioStageMarked>,
    mut book: ResMut<DamFloodBenchmarkBook>,
) {
    for m in marks.read() {
        if let Some(stage) = DamFloodStage::from_mark_name(&m.name) {
            book.enter_stage(stage, m.tick);
        }
    }
}

/// D1 extended-fixture sites: resolved anchors + stage cues, recorded when the opt-in scenario runs.
#[derive(Resource, Debug, Clone, Default)]
pub struct DamFloodExtendedSitesBook {
    pub active: bool,
    pub resolved: Vec<DamFloodExtendedSite>,
    pub rejected: Vec<DamFloodExtendedSiteRejection>,
}

/// True when this launch opts into the extended DamFlood fixture (a `dam_flood_ext*` scenario
/// path). The default DF-1 timeline and the AD band scenarios never match this.
#[must_use]
pub fn dam_flood_extended_active(launch: Option<&crate::engine::EngineLaunchArgs>) -> bool {
    launch
        .and_then(|l| l.scenario_path.as_deref())
        .is_some_and(|p| p.contains("dam_flood_ext"))
}

/// D1: resolve the 5 extended sites from the valley geometry once, record their coordinates and
/// stage cues, and reject unsuitable sites explicitly (opt-in only; no-op on the default path).
fn resolve_dam_flood_extended_sites_system(
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut book: ResMut<DamFloodExtendedSitesBook>,
    mut done: Local<bool>,
) {
    if *done || !dam_flood_extended_active(launch.as_deref()) {
        return;
    }
    *done = true;
    let fixture = load_dam_valley_fixture();
    for r in resolve_dam_flood_extended_sites(&fixture) {
        match r {
            DamFloodExtendedSiteResolve::Resolved(s) => {
                info!(
                    target: "dam_flood::extended",
                    "site={} label={} tile={:?} alt={:?} cue={} — {}",
                    s.id, s.label, s.tile, s.alt_tile, s.stage_cue, s.player_action
                );
                book.resolved.push(s);
            }
            DamFloodExtendedSiteResolve::Rejected(rej) => {
                warn!(
                    target: "dam_flood::extended",
                    "rejected extended site {} — {}",
                    rej.id,
                    rej.reason
                );
                book.rejected.push(rej);
            }
        }
    }
    book.active = true;
    info!(
        target: "dam_flood::extended",
        "EXTENDED_SITES fixture={} resolved={} rejected={} — {}",
        fixture.id,
        book.resolved.len(),
        book.rejected.len(),
        book.resolved
            .iter()
            .map(|s| {
                s.alt_tile.map_or_else(
                    || format!("{}={:?}", s.id, s.tile),
                    |a| format!("{}={:?} alt={a:?}", s.id, s.tile),
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    );
}

/// Registers scenario harness resources + systems. Water truth stays in [`crate::systems::water`].
pub struct DamFloodPlugin;

impl Plugin for DamFloodPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DamFloodBenchmarkBook>()
            .add_message::<crate::scenario::ScenarioStageMarked>()
            // Faction start: generic `apply_scenario_map_faction_start_system` (P3).
            .init_resource::<scene_seed::DamFloodWaterConfigLatch>()
            .init_resource::<DamFloodValleyAuthorLatch>()
            .init_resource::<DamFloodExtendedSitesBook>()
            .add_systems(
                Update,
                (
                    // The valley replaces the generated ground before any water fills it: the start
                    // depot already stands there, and a frame of the old lake sweeps its fleet away.
                    dry_dam_water_grid_system.before(author_dam_flood_valley_system),
                    author_dam_flood_valley_system
                        .after(crate::terrain::generation::hydrate_chunk_matrices_from_dense_terrain)
                        .before(crate::systems::water::seed_surface_water_system)
                        // New chunks are then built once, from the valley ground.
                        .before(crate::systems::terrain::material_plugin::ChunkMaterializeSet),
                    author_dam_flood_valley_catalog_look_system
                        .after(author_dam_flood_valley_system),
                    author_dam_flood_valley_rearm_water_system
                        .after(author_dam_flood_valley_system)
                        .after(crate::terrain::stamp::react_terrain_edited_rearm_water_system),
                    enqueue_dam_flood_water_config_system
                        .after(author_dam_flood_valley_rearm_water_system),
                    resolve_dam_flood_extended_sites_system,
                    observe_mark_stage_system,
                    mirror_water_into_dam_book_system,
                    mirror_stands_into_dam_book_system.after(mirror_water_into_dam_book_system),
                    // CLOSE-S1: strike failsafe + breach-on-impact removed — the script's
                    // StrikeOrder flies a real warhead; blast → DamBody → leak/breach owns damage.
                    mirror_dam_integrity_into_book_system,
                ),
            )
            .register_type::<DamFloodStage>()
            .register_type::<DamFloodBenchmarkBook>();
    }
}

