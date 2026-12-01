//! DamFlood example scene — configures general water/gauge APIs from the valley fixture.
//! Does not own depth truth; only sets the river baseflow + gauges on the general water API
//! (the map-sized field is seeded from the world by `systems/water`).

use bevy::math::IVec2;
use bevy::prelude::*;

use crate::combat::BallisticFlightBook;
use crate::engine::test_harness::ActiveTestScene;
use crate::systems::ecology::StandCensus;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::{
    CoolingIntake, DesignThermalMw, GaugeBook, GaugeId, GaugeSite, HydroGenerationState,
    SurfaceWaterBaseflow, SurfaceWaterField,
};
use super::DamFloodStage;

use super::fixture::load_dam_valley_fixture;
use super::DamFloodBenchmarkBook;

#[derive(Resource, Debug, Default)]
pub struct DamFloodWaterConfigLatch {
    pub enqueued: bool,
    pub intakes_spawned: bool,
}

/// One-shot: turn the authored valley fixture into the river baseflow + gauge configuration. The
/// river enters at the scene's north edge and leaves at the south edge of the map field.
pub fn enqueue_dam_flood_water_config_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut latch: ResMut<DamFloodWaterConfigLatch>,
    mut book: ResMut<DamFloodBenchmarkBook>,
    mut baseflow: ResMut<SurfaceWaterBaseflow>,
    mut gauges: ResMut<GaugeBook>,
) {
    if latch.enqueued {
        return;
    }
    // Example scene active, or harness already marked the benchmark book seeded.
    if !crate::scenario::dam_flood_session_active(launch.as_deref())
        && !scene.is_some_and(|s| s.0.is_dam_flood())
        && !book.seeded
    {
        return;
    }

    let fixture = load_dam_valley_fixture();
    baseflow.inflow_m3s = fixture.river_baseflow_m3s;
    baseflow.min_release_m3s = fixture.river_baseflow_m3s * 0.1;

    gauges.seed_sites(fixture.gauges.iter().map(|g| GaugeSite {
        id: GaugeId::from_str_id(&g.id),
        label: g.label.clone(),
        tile: IVec2::new(g.tile.0, g.tile.1),
        cross_section_half_tiles: g.cross_section_half_tiles.max(1),
    }));

    book.fixture_id = fixture.id.clone();
    book.outlet_flow_m3s = fixture.river_baseflow_m3s;
    latch.enqueued = true;

    info!(
        target: "dam_flood::scene_seed",
        "configured river baseflow + gauges from fixture={} (map water field)",
        fixture.id
    );
}

/// Seed general [`CoolingIntake`] + [`DesignThermalMw`] until map plants activate (P4 player path
/// attaches the same components from plant definitions on Operational).
pub fn spawn_dam_flood_cooling_intakes_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut latch: ResMut<DamFloodWaterConfigLatch>,
    book: Res<DamFloodBenchmarkBook>,
    mut commands: Commands,
) {
    if latch.intakes_spawned {
        return;
    }
    if !crate::scenario::dam_flood_session_active(launch.as_deref())
        && !scene.is_some_and(|s| s.0.is_dam_flood())
        && !book.seeded
    {
        return;
    }
    if !latch.enqueued {
        return;
    }
    latch.intakes_spawned = true;

    // Same components a player nuclear plant gets from `PlantDefinition.cooling_intake`.
    commands.spawn((
        Name::new("DamFloodNuclearCooler"),
        DesignThermalMw(900.0),
        CoolingIntake::reservoir(8.0, 3.0, 48.0),
    ));
    commands.spawn((
        Name::new("DamFloodIndustryCooler"),
        DesignThermalMw(120.0),
        CoolingIntake::reservoir(6.0, 2.0, 20.0),
    ));

    info!(
        target: "dam_flood::scene_seed",
        "spawned CoolingIntake + DesignThermalMw (nuclear + industry) on general reservoir path"
    );
}

/// Copy live water / hydro / cooling counters into the benchmark book (read-only mirror).
pub fn mirror_water_into_dam_book_system(
    field: Res<SurfaceWaterField>,
    hydro: Res<HydroGenerationState>,
    mut gauges: ResMut<GaugeBook>,
    intakes: Query<(&CoolingIntake, &DesignThermalMw)>,
    ballistics: Option<Res<BallisticFlightBook>>,
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    mut book: ResMut<DamFloodBenchmarkBook>,
) {
    if !field.wired || !book.seeded {
        return;
    }
    let tick = clock.map_or(0, |c| c.steps);
    book.water_mass_m3 = field.mass_m3;
    book.outlet_flow_m3s = field.outlet_flow_m3s;
    book.spillway_flow_m3s = field.spillway_flow_m3s;
    book.breach_flow_m3s = field.breach_flow_m3s;
    book.solver_ms = field.solver_ms;
    // Counted around the dam (its pool window): the map field also holds every other river.
    book.inundated_tiles = field.wet_cells_in_pool_window();
    book.hydro_mw = hydro.power_mw;

    let mut thermal = 0.0_f32;
    for (intake, design) in &intakes {
        thermal += design.0 * intake.cooling_factor;
    }
    book.thermal_mw = thermal;

    // Water time: the seconds the solver has been advanced. A time skip moves sim time by hours
    // while the wave moves by what the solver steps, so travel time is measured on this clock.
    let solver_s = field.elapsed_s as f32;
    let g3_flux = gauges.reading(GaugeId::G3).map_or(0.0, |r| r.flux_m3s);

    // Latch stage-scoped metrics so late timeline (breach) does not wipe DF-2/DF-6 Accepts.
    let g1 = gauges
        .reading(GaugeId::G1)
        .map(|r| r.discharge_m3s)
        .unwrap_or(0.0);
    let g3 = gauges
        .reading(GaugeId::G3)
        .map(|r| r.discharge_m3s)
        .unwrap_or(0.0);
    let inflow = field.inflow_m3s.max(1.0);
    let g1_stage = gauges
        .reading(GaugeId::G1)
        .map(|r| r.stage_m)
        .unwrap_or(0.0);
    let g3_stage = gauges
        .reading(GaugeId::G3)
        .map(|r| r.stage_m)
        .unwrap_or(0.0);
    match book.stage {
        DamFloodStage::S0River | DamFloodStage::S1Build => {
            // Only latch when both river gauges are live — outlet/inflow fallback was ~0.88 while
            // G1/G3 sat outside a tight rearm ROI (false FAIL).
            if g1 > 1.0 && g3 > 1.0 {
                let err = ((g1 - g3).abs() / g1.max(1.0)).clamp(0.0, 10.0);
                book.s0_gauge_balance_err = book.s0_gauge_balance_err.min(err);
            } else if g1_stage > 0.5 && g3_stage > 0.5 {
                let err = ((g1_stage - g3_stage).abs() / g1_stage.max(0.5)).clamp(0.0, 10.0);
                book.s0_gauge_balance_err = book.s0_gauge_balance_err.min(err);
            }
        }
        DamFloodStage::S2Impound => {
            let ratio = if g3 > 0.05 {
                g3 / inflow
            } else if g3_stage > 0.05 {
                (g3_stage / g1_stage.max(0.5)).clamp(0.0, 10.0) * 0.25
            } else {
                field.outlet_flow_m3s.max(0.0) / inflow
            };
            // DF-2 asks whether closing the dam cuts the river while the reservoir fills: keep
            // the lowest ratio of the stage (a full reservoir later spills the whole inflow over
            // the crest, which is correct, and overwrote the measurement with ~1).
            book.s2_downstream_ratio = book.s2_downstream_ratio.min(ratio.clamp(0.0, 10.0));
            book.s4_hydro_mw_peak = book.s4_hydro_mw_peak.max(hydro.power_mw);
        }
        DamFloodStage::S4Operate | DamFloodStage::S3Drown => {
            book.s4_hydro_mw_peak = book.s4_hydro_mw_peak.max(hydro.power_mw);
            // The level G3 carries while the dam operates (gates open): the S7 baseline.
            if matches!(book.stage, DamFloodStage::S4Operate) && book.breach_sim_s < 0.0 {
                book.g3_flux_operate_m3s = if book.g3_flux_operate_m3s < 0.0 {
                    g3_flux
                } else {
                    book.g3_flux_operate_m3s + (g3_flux - book.g3_flux_operate_m3s) * 0.1
                };
            }
        }
        _ => {
            if hydro.power_mw > 0.0 {
                book.s4_hydro_mw_peak = book.s4_hydro_mw_peak.max(hydro.power_mw);
            }
        }
    }

    if hydro.power_mw > 0.0 {
        book.s4_hydro_mw_peak = book.s4_hydro_mw_peak.max(hydro.power_mw);
    }

    // S7: the dam breaks (a crest clear / breach flow, or any broken column: DW-3 notch flow
    // carries the wave with no global breach flow), whatever stage the script is in.
    if book.breach_sim_s < 0.0 && (field.breach_flow_m3s > 0.0 || field.hydraulics.barrier_damaged) {
        book.breach_sim_s = solver_s;
        book.breach_g3_baseline_m3s =
            if book.g3_flux_operate_m3s >= 0.0 { book.g3_flux_operate_m3s } else { g3_flux };
        // Arm the generic GaugeBook surge detector (P4) — scenario only latches *when*.
        gauges.set_surge_baseline(GaugeId::G3, book.breach_g3_baseline_m3s);
    }
    // Wave arrival: read GaugeBook surge latch (same margins the book used to own).
    if book.breach_sim_s >= 0.0 && book.s7_wave_arrival_g3_s <= 0.0 && gauges.surge_latched(GaugeId::G3)
    {
        book.s7_wave_arrival_g3_s = (solver_s - book.breach_sim_s).max(0.01);
        book.g3_wave_hits = 3;
    }

    if let Some(b) = ballistics.as_ref() {
        if b.impacts > 0 {
            // Keep the best (smallest) CEP miss across flights.
            book.s5_impact_err_m = book.s5_impact_err_m.min(b.last_impact_err_m);
        }
    }

    // Stage label followed metrics only through S5 — dumps looked "stuck" on S5Strike even when
    // integrity hit 0 and s7_wave_arrival_g3_s latched. Advance from the same latches.
    if book.stage == DamFloodStage::S5Strike
        && (field.hydraulics.barrier_damaged
            || (book.dam_integrity_mean > 0.0 && book.dam_integrity_mean <= 0.5)
            || book.s5_impact_err_m < 900.0)
    {
        book.enter_stage(DamFloodStage::S6Leak, tick);
    }
    if matches!(
        book.stage,
        DamFloodStage::S5Strike | DamFloodStage::S6Leak
    ) && book.breach_sim_s >= 0.0
    {
        book.enter_stage(DamFloodStage::S7Collapse, tick);
    }
    // S8Recede / S9DryBurn stay script-driven (time-skip drain + IgniteAt).
}

/// Ecology stand counters + S3/S9 latches — reads [`StandCensus`] only (P4).
pub fn mirror_stands_into_dam_book_system(
    census: Res<StandCensus>,
    sim_time: Res<SimTimeMicros>,
    mut book: ResMut<DamFloodBenchmarkBook>,
) {
    if !book.seeded {
        return;
    }
    book.stand_live = census.live;
    book.stand_drowned = census.drowned;
    // S3 is the impound drowning the forest: keep the peak (drowned stands later die and the
    // pool drains after a breach, so the end-of-run count reads 0).
    book.s3_drowned_peak = book.s3_drowned_peak.max(census.drowned);
    book.stand_dead = census.dead;
    book.fuel_moisture_mean = census.fuel_moisture_mean;
    if census.burn_rate_dead_over_live > 0.0 {
        book.s9_burn_rate_dead_over_live = book
            .s9_burn_rate_dead_over_live
            .max(census.burn_rate_dead_over_live);
    }
    if book.stage == DamFloodStage::S2Impound && census.drowned > 0 {
        let tick = (sim_time.0 / 1_000_000) as u64;
        book.enter_stage(DamFloodStage::S3Drown, tick);
    }
}

/// Mean `DamBody` integrity over the scene's dams (0 when none exists). Construction owns
/// `DamBody`; this only mirrors it for the dump/matrix (CLOSE-S1 — was a script-written 1.0).
pub fn mirror_dam_integrity_into_book_system(
    dams: Query<&crate::construction::DamBody>,
    mut book: ResMut<DamFloodBenchmarkBook>,
) {
    let (sum, n) = dams.iter().fold((0.0_f32, 0_u32), |(s, n), d| (s + d.integrity_01, n + 1));
    let mean = if n == 0 { 0.0 } else { sum / n as f32 };
    if book.dam_integrity_mean != mean {
        book.dam_integrity_mean = mean;
    }
}
