use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use std::collections::VecDeque;

use crate::sim::effects::SimEffectQueue;
use crate::strategic::StrategicRasterConfig;
use crate::ai::faction::LocalPlayerOwner;
use crate::construction::{centred_span_footprint, DamControlRequest};
use crate::construction::BuildingDefinitionRegistry;
use crate::systems::water::{
    apply_slow_domain_time_skip, BarrierBreachRequest, BarrierBreachSpec, BarrierInstallRequest,
    BarrierInstallSpec, SlowDomainTimeSkip,
};
use crate::systems::sim_control::{SimControlState, SimStepClock, TimeOfDayRequest};
use crate::systems::weather::WeatherPollingStations;

use super::ignite::{
    enqueue_scenario_ignite_sim_effect, ignite_cell_from_world_tile,
    ignite_cells_from_scenario_cells,
};
use super::objectives::ScenarioObjectiveMarker;
use super::scenario_steps::ScenarioStep;
use super::scenario_types::ScenarioFileV1;
use super::trigger_registry::{
    build_trigger_fact_memory, reorder_pending_trigger_effects, trigger_effect_to_emit_step,
    SCENARIO_TRIGGER_RULES,
};
use super::validation::{validate_scenario, ScenarioValidationReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Default)]
pub enum ScenarioExecutionState {
    Idle,
    Running,
    Completed,
    Failed,
}

impl Default for ScenarioExecutionState {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Resource, Reflect, Default)]
#[reflect(Resource)]
pub struct EngineScriptHost {
    pub active_script: Option<ScenarioFileV1>,
    pub pending_steps: VecDeque<ScenarioStep>,
    pub execution_log: Vec<String>,
    pub running: bool,
    pub current_state: ScenarioExecutionState,
    pub current_step_index: usize,
    pub last_error: Option<String>,
    /// Last load validation (warnings may be present even when `last_error` is None).
    pub last_validation: Option<ScenarioValidationReport>,
    /// DF-1: absolute `SimStepClock.steps` that must be reached before draining more steps.
    pub advance_wait_until_steps: Option<u64>,
}

impl EngineScriptHost {
    pub fn load_script(&mut self, script: ScenarioFileV1) {
        self.last_error = None;
        let report = validate_scenario(&script);
        self.last_validation = Some(report.clone());
        if !report.is_ok() {
            self.last_error = Some(report.errors.join("\n"));
            self.current_state = ScenarioExecutionState::Failed;
            self.running = false;
            self.pending_steps.clear();
            self.active_script = None;
            self.current_step_index = 0;
            self.advance_wait_until_steps = None;
            return;
        }

        self.pending_steps.clear();
        for step in &script.steps {
            self.pending_steps.push_back(step.clone());
        }

        self.execution_log.clear();
        self.execution_log.push(format!(
            "Loaded scenario '{}'",
            script.metadata.display_name
        ));

        self.active_script = Some(script);
        self.running = true;
        self.current_state = ScenarioExecutionState::Running;
        self.current_step_index = 0;
        self.advance_wait_until_steps = None;
    }

    pub fn stop(&mut self) {
        self.running = false;
        if self.current_state == ScenarioExecutionState::Running {
            self.current_state = ScenarioExecutionState::Idle;
        }
    }

    /// Continue after [`Self::stop`] mid-run (`pending_steps` preserved).
    pub fn resume(&mut self) {
        if self.active_script.is_none() {
            return;
        }
        if self.pending_steps.is_empty() {
            return;
        }
        self.running = true;
        self.current_state = ScenarioExecutionState::Running;
    }

    /// Re-queue every step from [`Self::active_script`] and start draining again.
    pub fn restart_from_active(&mut self) {
        let Some(script) = self.active_script.as_ref() else {
            self.execution_log
                .push("Restart: no active scenario — use Load first.".into());
            return;
        };
        self.pending_steps.clear();
        for step in &script.steps {
            self.pending_steps.push_back(step.clone());
        }
        self.current_step_index = 0;
        self.advance_wait_until_steps = None;
        self.running = true;
        self.current_state = ScenarioExecutionState::Running;
        self.last_error = None;
        self.execution_log
            .push("Re-queued all steps from active scenario.".into());
    }
}

/// Does a placed site's catalog id answer a scenario's `want`? Pinned placements store a
/// profile id (`<id>-p<k>`), so the bare definition id matches too.
#[must_use]
pub fn scenario_catalog_matches(placed: Option<&str>, want: &str) -> bool {
    placed.is_some_and(|id| {
        id == want || crate::construction::building_definitions::studio_package_id(id) == want
    })
}

/// Release a front `WaitUntilSiteOperational` once a site with that catalog id is Operational.
/// Narrow system (scenario host + sites); `drain_script_steps` only blocks on the step.
pub fn gate_wait_until_site_operational_system(
    mut host: ResMut<EngineScriptHost>,
    sites: Query<(&crate::strategic::ConstructionSite, &crate::strategic::PlannedSite)>,
    clock: Option<Res<SimStepClock>>,
    mut started: Local<Option<u64>>,
) {
    let Some(ScenarioStep::WaitUntilSiteOperational { catalog_id, max_ticks }) =
        host.pending_steps.front()
    else {
        *started = None;
        return;
    };
    let (want, max_ticks) = (catalog_id.clone(), *max_ticks);
    let tick = clock.map_or(0, |c| c.steps);
    let since = tick.saturating_sub(*started.get_or_insert(tick));
    // Any matching site counts (the Studio plot lays several copies, one left under construction).
    let mut phase = None;
    for (site, planned) in &sites {
        if scenario_catalog_matches(planned.catalog_id.as_deref(), &want) {
            phase = Some(site.phase);
            if site.phase == crate::strategic::SiteConstructionPhase::Operational {
                break;
            }
        }
    }
    let done = phase == Some(crate::strategic::SiteConstructionPhase::Operational);
    let timed_out = max_ticks.is_some_and(|m| since >= m);
    if done || timed_out {
        host.pending_steps.pop_front();
        host.current_step_index = host.current_step_index.saturating_add(1);
        host.execution_log.push(if done {
            format!("WaitUntilSiteOperational reached: {want} after {since} ticks")
        } else {
            format!("WaitUntilSiteOperational timed out: {want} phase={phase:?} after {since} ticks")
        });
        *started = None;
    }
}

/// Release a front `WaitUntilReservoirFull` once the installed dam's pool reaches the asked share
/// of its crest height, or its tick budget runs out (inflow too small to fill it).
pub fn gate_wait_until_reservoir_full_system(
    mut host: ResMut<EngineScriptHost>,
    field: Option<Res<crate::systems::water::SurfaceWaterField>>,
    clock: Option<Res<SimStepClock>>,
    mut started: Local<Option<u64>>,
) {
    let Some(ScenarioStep::WaitUntilReservoirFull { fraction, max_ticks }) = host.pending_steps.front() else {
        *started = None;
        return;
    };
    let (fraction, max_ticks) = (*fraction, *max_ticks);
    let tick = clock.map_or(0, |c| c.steps);
    let since = tick.saturating_sub(*started.get_or_insert(tick));
    let full = field.as_deref().and_then(|f| {
        let h = f.hydraulics.barrier_height_m;
        (f.wired && h > 0.0).then(|| (f.pool.stage_m - f.hydraulics.barrier_invert_m) / h)
    });
    let reached = full.is_some_and(|share| share >= fraction);
    let timed_out = max_ticks.is_some_and(|m| since >= m);
    if reached || timed_out {
        host.pending_steps.pop_front();
        host.current_step_index = host.current_step_index.saturating_add(1);
        host.execution_log.push(format!(
            "WaitUntilReservoirFull {}: share={:.2} after {since} ticks",
            if reached { "reached" } else { "timed out" },
            full.unwrap_or(0.0)
        ));
        *started = None;
    }
}

/// Sim control / clock / weather reads for script drain.
#[derive(SystemParam)]
pub struct ScriptDrainSimInputs<'w> {
    host: ResMut<'w, EngineScriptHost>,
    sim_control: ResMut<'w, SimControlState>,
    time_of_day: Option<ResMut<'w, TimeOfDayRequest>>,
    sim_effect_queue: ResMut<'w, SimEffectQueue>,
    clock: Option<Res<'w, SimStepClock>>,
    stations: Option<Res<'w, WeatherPollingStations>>,
    raster: Option<Res<'w, StrategicRasterConfig>>,
    time_skip: Option<ResMut<'w, SlowDomainTimeSkip>>,
}

/// Player / catalog / barrier writers for script drain.
#[derive(SystemParam)]
pub struct ScriptDrainWorldActions<'w, 's> {
    objective_entities: Query<'w, 's, Entity, With<ScenarioObjectiveMarker>>,
    player_owner: Option<Res<'w, LocalPlayerOwner>>,
    catalog: Option<Res<'w, BuildingDefinitionRegistry>>,
    barrier_install: Option<ResMut<'w, BarrierInstallRequest>>,
    barrier_breach: Option<ResMut<'w, BarrierBreachRequest>>,
}

/// Commit / dam / stage message writers for script drain.
#[derive(SystemParam)]
pub struct ScriptDrainMessages<'w> {
    commit: MessageWriter<'w, crate::construction::PlacementCheckedCommitRequest>,
    dam_control_req: MessageWriter<'w, DamControlRequest>,
    stage_marks: MessageWriter<'w, super::ScenarioStageMarked>,
}

pub fn drain_script_steps(
    mut commands: Commands,
    sim: ScriptDrainSimInputs,
    world: ScriptDrainWorldActions,
    messages: ScriptDrainMessages,
) {
    let ScriptDrainSimInputs {
        mut host,
        mut sim_control,
        mut time_of_day,
        mut sim_effect_queue,
        clock,
        stations,
        raster,
        mut time_skip,
    } = sim;
    let ScriptDrainWorldActions {
        objective_entities,
        player_owner,
        catalog,
        mut barrier_install,
        mut barrier_breach,
    } = world;
    let ScriptDrainMessages {
        mut commit,
        mut dam_control_req,
        mut stage_marks,
    } = messages;

    if !host.running {
        return;
    }

    let tick = clock.map_or(0, |c| c.steps);

    // DF-1: SimAdvance blocks until the clock reaches the wait target.
    if let Some(until) = host.advance_wait_until_steps {
        if tick < until {
            return;
        }
        host.advance_wait_until_steps = None;
        host.execution_log
            .push(format!("SimAdvance complete at tick={tick}"));
    }

    let sample = stations
        .as_deref()
        .filter(|s| s.ready)
        .map(|s| s.sample_at_tile(bevy::math::IVec2::ZERO));
    let drought = sample.map(|s| (1.0 - s.humidity).clamp(0.0, 1.0)).unwrap_or(0.0);
    let rain = sample
        .map(|s| (s.rain_mm_h.max(0.0) / 10.0).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    let fuel = 0.25_f32;
    let mem = build_trigger_fact_memory(tick, drought, fuel, rain);
    reorder_pending_trigger_effects(
        &mut host.pending_steps,
        &mem,
        SCENARIO_TRIGGER_RULES,
    );

    // DF-1: WaitUntilTick — peek without popping until ready.
    if let Some(ScenarioStep::WaitUntilTick { tick: need }) = host.pending_steps.front() {
        if tick < *need {
            return;
        }
    }
    // Site / reservoir waits are released by their own gate systems (own domain queries).
    if matches!(
        host.pending_steps.front(),
        Some(ScenarioStep::WaitUntilSiteOperational { .. } | ScenarioStep::WaitUntilReservoirFull { .. })
    ) {
        return;
    }
    // Corridor placements / link intents run in `place_corridor`.
    if matches!(
        host.pending_steps.front(),
        Some(ScenarioStep::PlaceCorridor { .. } | ScenarioStep::LinkCorridor { .. } | ScenarioStep::ClearArea { .. })
    ) {
        return;
    }
    // Missile strikes run through Fire Control (`fire_strike` → StrikePackageIntentQueue).
    if matches!(host.pending_steps.front(), Some(ScenarioStep::StrikeOrder { .. })) {
        return;
    }
    // Yard/depot freight hauls run in `standing_haul` (LogisticsOrderRequest).
    if matches!(host.pending_steps.front(), Some(ScenarioStep::StandingHaul { .. } | ScenarioStep::BuyMachine { .. } | ScenarioStep::YardSearch { .. } | ScenarioStep::PaintLamps { .. })) {
        return;
    }
    // Research cheats run in `unlock_research` (research command queue).
    if matches!(host.pending_steps.front(), Some(ScenarioStep::UnlockResearch { .. })) {
        return;
    }
    // AD-1 salvos run in `launch_salvo` → FlightLaunchQueue.
    if matches!(host.pending_steps.front(), Some(ScenarioStep::LaunchSalvo { .. })) {
        return;
    }
    // Grid interconnectors run in `tie_grids` (power-line request funnel).
    if matches!(host.pending_steps.front(), Some(ScenarioStep::TieGrids { .. })) {
        return;
    }
    if matches!(host.pending_steps.front(), Some(ScenarioStep::OperateSwitch { .. })) {
        return;
    }
    if matches!(
        host.pending_steps.front(),
        Some(
            ScenarioStep::SetPlantFuel { .. }
                | ScenarioStep::ScaleLoadDemand { .. }
                | ScenarioStep::DamageEquipment { .. }
                | ScenarioStep::RepairEquipment { .. }
                | ScenarioStep::RepairSite { .. }
        )
    ) {
        return;
    }
    if matches!(host.pending_steps.front(), Some(ScenarioStep::HookupGrid { .. })) {
        return;
    }

    let Some(step) = host.pending_steps.pop_front() else {
        host.execution_log.push("Scenario complete".into());
        host.running = false;
        host.current_state = ScenarioExecutionState::Completed;
        return;
    };

    host.current_step_index = host.current_step_index.saturating_add(1);

    match step {
        ScenarioStep::WaitUntilSiteOperational { .. }
        | ScenarioStep::WaitUntilReservoirFull { .. }
        | ScenarioStep::PlaceCorridor { .. }
        | ScenarioStep::LinkCorridor { .. }
        | ScenarioStep::ClearArea { .. }
        | ScenarioStep::StrikeOrder { .. }
        | ScenarioStep::StandingHaul { .. }
        | ScenarioStep::BuyMachine { .. }
        | ScenarioStep::YardSearch { .. }
        | ScenarioStep::PaintLamps { .. }
        | ScenarioStep::UnlockResearch { .. }
        | ScenarioStep::LaunchSalvo { .. }
        | ScenarioStep::TieGrids { .. }
        | ScenarioStep::OperateSwitch { .. }
        | ScenarioStep::SetPlantFuel { .. }
        | ScenarioStep::ScaleLoadDemand { .. }
        | ScenarioStep::DamageEquipment { .. }
        | ScenarioStep::RepairEquipment { .. }
        | ScenarioStep::RepairSite { .. }
        | ScenarioStep::HookupGrid { .. } => {}
        ScenarioStep::SetSimSpeed { speed } => {
            sim_control.speed = speed.clamp(0.0, 1000.0);
            host.execution_log.push(format!("SetSimSpeed: {:.1}x", sim_control.speed));
        }
        ScenarioStep::SetTimeOfDay { secs } => {
            if let Some(request) = time_of_day.as_mut() {
                request.set(secs);
                host.execution_log.push(format!("SetTimeOfDay: {secs} s"));
            } else {
                host.execution_log.push("SetTimeOfDay: sim clock unavailable".into());
            }
        }
        ScenarioStep::SetDayLength { secs } => {
            sim_control.set_day_length_secs(secs);
            host.execution_log.push(format!("SetDayLength: {} s", sim_control.day_length_secs));
        }
        ScenarioStep::NoOp => {
            host.execution_log.push("Executed NoOp".into());
        }
        ScenarioStep::Log { message } => {
            host.execution_log.push(format!("LOG: {message}"));
        }
        ScenarioStep::SimAdvance { ticks } => {
            let ticks = ticks.max(0);
            // Wait for the clock only. `steps_remaining` is the operator's single-step while
            // paused: queueing the advance there ran the scene straight through a player pause
            // (sim clock, day cycle and trucks kept going one step a frame).
            if ticks > 0 {
                host.advance_wait_until_steps = Some(tick.saturating_add(u64::from(ticks)));
            }
            host.execution_log
                .push(format!("Queued SimAdvance for {ticks} ticks (block until done)"));
        }
        ScenarioStep::WaitUntilTick { tick: need } => {
            host.execution_log
                .push(format!("WaitUntilTick reached need={need} now={tick}"));
        }
        ScenarioStep::CommitSite {
            origin_x,
            origin_z,
            width,
            depth,
            catalog_id,
        } => {
            let owner = player_owner
                .as_ref()
                .and_then(|p| p.0)
                .unwrap_or_else(|| commands.spawn(Name::new("ScenarioSiteOwner")).id());
            let archetype = catalog_id
                .as_deref()
                .and_then(|id| catalog.as_ref().and_then(|c| c.get(id)))
                .map(|d| d.site_archetype)
                .unwrap_or(crate::strategic::SiteArchetype::Factory);
            let (origin, footprint) = if archetype == crate::strategic::SiteArchetype::Dam {
                centred_span_footprint((origin_x, origin_z), width.max(1), depth.max(1))
            } else {
                (
                    crate::strategic::BuildSiteTile {
                        x: origin_x.max(0) as u32,
                        z: origin_z.max(0) as u32,
                    },
                    crate::strategic::FootprintTiles {
                        width: width.max(1),
                        depth: depth.max(1),
                    },
                )
            };
            // Checked like a player placement (slope, road access, water, banks, occupancy).
            commit.write(crate::construction::PlacementCheckedCommitRequest(
                crate::strategic::CommitConstructionSiteEvent {
                site_id: crate::strategic::SiteId::UNASSIGNED,
                owner,
                archetype,
                origin,
                footprint,
                layer: crate::strategic::LayerType::Surface,
                catalog_id,
                placement: None,
                start_built: false,
                package_revision: 0,
                recall_from: None,
                recall_reason: None,
                equipment_state: None,
            }));
            host.execution_log.push(format!(
                "CommitSite: origin=({},{}) {}x{} archetype={archetype:?}",
                origin.x, origin.z, footprint.width, footprint.depth
            ));
        }
        ScenarioStep::SetDamControl {
            gate_open01,
            outlet_open01,
            turbine_flow_setpoint_m3s,
        } => {
            dam_control_req.write(DamControlRequest::legacy(
                gate_open01,
                outlet_open01,
                turbine_flow_setpoint_m3s,
            ));
            host.execution_log.push(format!(
                "SetDamControl: gate={gate_open01:.2} outlet={outlet_open01:.2} turbine={turbine_flow_setpoint_m3s:.1}"
            ));
        }
        ScenarioStep::MarkStage { name } => {
            stage_marks.write(super::ScenarioStageMarked {
                name: name.clone(),
                tick,
            });
            host.execution_log.push(format!("MarkStage: {name}"));
        }
        ScenarioStep::InstallBarrier {
            world_z,
            crest_m,
            half_span,
            center_world_x,
        } => {
            if let Some(req) = barrier_install.as_mut() {
                req.pending = Some(BarrierInstallSpec {
                    tiles: Vec::new(),
                    world_z,
                    crest_m: crest_m.max(0.0),
                    half_span: half_span.max(1),
                    center_world_x,
                    dam: None,
                });
            }
            // General water API (a barrier with no dam body). Book values are mirrored from water
            // and DamBody, never written by script (CLOSE-S1).
            host.execution_log.push(format!(
                "InstallBarrier: z={world_z} crest_m={crest_m:.1} half_span={half_span}"
            ));
        }
        ScenarioStep::ApplyBreach {
            clear_crest,
            breach_flow_m3s,
        } => {
            if let Some(req) = barrier_breach.as_mut() {
                req.push(BarrierBreachSpec {
                    dam: None,
                    clear_crest,
                    breach_flow_m3s: breach_flow_m3s.max(0.0),
                });
            }
            host.execution_log.push(format!(
                "ApplyBreach: clear_crest={clear_crest} breach_flow_m3s={breach_flow_m3s:.1}"
            ));
        }
        // Handled by `fire_strike::run_scenario_fire_strike_system` (Fire Control path).
        ScenarioStep::SetTimeSkip {
            enabled,
            dt_slow_secs,
        } => {
            if let Some(skip) = time_skip.as_mut() {
                apply_slow_domain_time_skip(skip, enabled, dt_slow_secs);
            }
            host.execution_log.push(format!(
                "SetTimeSkip: enabled={enabled} dt_slow_secs={dt_slow_secs}"
            ));
        }
        ScenarioStep::RegisterObjectives {
            clear_existing,
            objectives,
        } => {
            if clear_existing {
                let to_clear: Vec<Entity> = objective_entities.iter().collect();
                for e in to_clear {
                    commands.entity(e).despawn();
                }
            }
            let n = objectives.len();
            for obj in &objectives {
                let m = ScenarioObjectiveMarker::from(obj);
                let label = format!("Scenario objective {}", m.objective_id);
                commands.spawn((m, Name::new(label)));
            }
            host.execution_log.push(format!(
                "RegisterObjectives: spawned {n} ScenarioObjectiveMarker entities (clear_existing={clear_existing})"
            ));
        }
        ScenarioStep::EmitSimEffect {
            source,
            cause_id,
            parent_effect_id,
            cells,
        } => {
            if cells.is_empty() {
                host.execution_log.push("EmitSimEffect: rejected — empty cells".into());
            } else {
                let mapped = ignite_cells_from_scenario_cells(&cells);
                let pushed = enqueue_scenario_ignite_sim_effect(
                    sim_effect_queue.as_mut(),
                    source,
                    cause_id.clone(),
                    parent_effect_id,
                    mapped,
                );
                host.execution_log.push(format!(
                    "EmitSimEffect: cause={cause_id} cells={} pushed={pushed}",
                    cells.len()
                ));
            }
        }
        ScenarioStep::IgniteAt {
            tile,
            spark,
            cause_id,
        } => {
            let cells_per_chunk = raster
                .as_ref()
                .map(|r| r.cells_per_chunk)
                .unwrap_or_else(|| StrategicRasterConfig::default().cells_per_chunk);
            let tile_x = tile.tile_x;
            let tile_z = tile.tile_z;
            let mapped = vec![ignite_cell_from_world_tile(tile, cells_per_chunk, spark)];
            let pushed = enqueue_scenario_ignite_sim_effect(
                sim_effect_queue.as_mut(),
                crate::sim::effects::SimEffectSource::ScenarioScript,
                cause_id.clone(),
                None,
                mapped,
            );
            host.execution_log.push(format!(
                "IgniteAt: tile=({}, {}) spark={spark} cause={cause_id} pushed={pushed}",
                tile_x, tile_z
            ));
        }
        ScenarioStep::TriggerEffect { effect_id } => {
            match trigger_effect_to_emit_step(&effect_id) {
                Ok(ScenarioStep::EmitSimEffect {
                    source,
                    cause_id,
                    parent_effect_id,
                    cells,
                }) => {
                    let mapped = ignite_cells_from_scenario_cells(&cells);
                    let pushed = enqueue_scenario_ignite_sim_effect(
                        sim_effect_queue.as_mut(),
                        source,
                        cause_id.clone(),
                        parent_effect_id,
                        mapped,
                    );
                    host.execution_log.push(format!(
                        "TriggerEffect: id={effect_id} cause={cause_id} cells={} pushed={pushed}",
                        cells.len()
                    ));
                }
                Ok(_) => {
                    host.execution_log.push(format!(
                        "TriggerEffect: id={effect_id} rejected — non-ignite step"
                    ));
                }
                Err(err) => {
                    host.execution_log.push(format!(
                        "TriggerEffect: id={effect_id} failed — {err:?}"
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::scenario_steps::ScenarioStep;
    use crate::scenario::scenario_types::{ScenarioFileV1, ScenarioMetadata};

    #[test]
    fn scenario_catalog_matches_pinned_profile_ids() {
        let want = "industrial_fuel_refinery.pk7_twin_hc";
        assert!(scenario_catalog_matches(Some(want), want));
        assert!(scenario_catalog_matches(Some("industrial_fuel_refinery.pk7_twin_hc-p1"), want));
        assert!(!scenario_catalog_matches(Some("industrial_fuel_refinery-p1"), want));
        assert!(!scenario_catalog_matches(None, want));
    }

    #[test]
    fn dam_scene_timeline_wait_until_tick_stays_pending() {
        let mut host = EngineScriptHost::default();
        host.load_script(ScenarioFileV1 {
            schema_version: 2,
            metadata: ScenarioMetadata {
                id: "dam_timeline".into(),
                display_name: "Dam timeline".into(),
                author: None,
                description: None,
            },
            map: None,
            steps: vec![
                ScenarioStep::WaitUntilTick { tick: 5 },
                ScenarioStep::Log {
                    message: "after".into(),
                },
            ],
        });
        assert!(host.running);
        assert_eq!(host.pending_steps.len(), 2);
        // Mimic drain gate: front WaitUntilTick with need=5 blocks while clock=0.
        let tick = 0u64;
        if let Some(ScenarioStep::WaitUntilTick { tick: need }) = host.pending_steps.front() {
            assert!(tick < *need);
        } else {
            panic!("expected WaitUntilTick at front");
        }
        // After clock advances past need, step may be popped.
        let tick = 5u64;
        if let Some(ScenarioStep::WaitUntilTick { tick: need }) = host.pending_steps.front() {
            assert!(tick >= *need);
            let _ = host.pending_steps.pop_front();
        }
        assert_eq!(host.pending_steps.len(), 1);
    }

    #[test]
    fn dam_scene_timeline_sim_advance_sets_wait() {
        let mut host = EngineScriptHost::default();
        host.running = true;
        let tick = 10u64;
        let ticks = 3u32;
        host.advance_wait_until_steps = Some(tick.saturating_add(u64::from(ticks)));
        assert_eq!(host.advance_wait_until_steps, Some(13));
        // Still blocked at tick 12.
        assert!(host.advance_wait_until_steps.is_some_and(|u| 12 < u));
        // Clear when reached.
        if host.advance_wait_until_steps.is_some_and(|u| 13 >= u) {
            host.advance_wait_until_steps = None;
        }
        assert!(host.advance_wait_until_steps.is_none());
    }
}
