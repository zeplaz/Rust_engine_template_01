//! Manufacturing-core runtime plugin — closes the manifest gap.
//!
//! `ProductionManifest` lists `manufacturing_core` (`src/systems/production/manifest.rs`)
//! but no plugin previously registered systems for `ManufacturingNode`. This plugin
//! gives that row a real owner without changing semantics yet.
//!
//! Designer:
//! - `prompts/designer_questions/production_economy/spec/01_data_model_manifest.md`
//! - `prompts/designer_questions/production_economy/implementation_questions_v1.md` §12–13.

use crate::entities::damages as entity_damages;
use bevy::prelude::*;
use std::collections::HashMap;

use crate::entities::components::{MaintenanceTimer, Operational};
use crate::entities::production::core::manufacturing::{
    ManufacturingBlueprint, ManufacturingDomain, ManufacturingNode, ManufacturingOutputBuffers,
    BUFFER_TAG_DRAGON_TEETH_UNIT, BUFFER_TAG_MINE_UNIT, MFG_DRAGON_TEETH_V1, MFG_MINE_UNIT_V1,
};
use crate::systems::production::default_production_manifest;
use crate::systems::sim_control::{SimControlState, SimControlSystemSet, SimStepClock};

/// In-memory blueprints keyed by id (**INDUSTRIAL-MFG-01** + **COD-DEPLOYABLE-RECIPE-001**).
#[derive(Resource, Debug, Clone)]
pub struct ManufacturingBlueprintRegistry {
    pub by_id: HashMap<String, ManufacturingBlueprint>,
}

impl Default for ManufacturingBlueprintRegistry {
    fn default() -> Self {
        let mut by_id = HashMap::new();
        for bp in [
            ManufacturingBlueprint {
                id: "mfg_concrete_batch_v1".into(),
                domain: ManufacturingDomain::Concrete,
                process_tags: vec!["batch".into(), "aggregate".into()],
                throughput_target: 12.0,
                output_buffer_tag: None,
            },
            ManufacturingBlueprint {
                id: "mfg_aluminum_cast_v1".into(),
                domain: ManufacturingDomain::Aluminum,
                process_tags: vec!["cast".into(), "smelt".into()],
                throughput_target: 4.5,
                output_buffer_tag: None,
            },
            ManufacturingBlueprint {
                id: "mfg_power_aux_v1".into(),
                domain: ManufacturingDomain::Power,
                process_tags: vec!["aux".into()],
                throughput_target: 1.0,
                output_buffer_tag: None,
            },
            // Deployable prefabs — same Custom domain; heavy vs light = throughput only.
            ManufacturingBlueprint {
                id: MFG_DRAGON_TEETH_V1.into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["deployable".into(), "heavy_unit".into()],
                throughput_target: 1.0,
                output_buffer_tag: Some(BUFFER_TAG_DRAGON_TEETH_UNIT.into()),
            },
            ManufacturingBlueprint {
                id: MFG_MINE_UNIT_V1.into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["deployable".into(), "light_unit".into()],
                throughput_target: 3.0,
                output_buffer_tag: Some(BUFFER_TAG_MINE_UNIT.into()),
            },
            // D4b — UAS assembly line (drone subsystem fit).
            ManufacturingBlueprint {
                id: "mfg_uas_final_assembly_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["uas".into(), "assembly".into()],
                throughput_target: 2.0,
                output_buffer_tag: Some("drone_airframe".into()),
            },
            ManufacturingBlueprint {
                id: "mfg_uas_battery_line_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["uas".into(), "battery".into()],
                throughput_target: 6.0,
                output_buffer_tag: Some("drone_battery".into()),
            },
            ManufacturingBlueprint {
                id: "mfg_fiber_draw_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["uas".into(), "fiber".into()],
                throughput_target: 4.0,
                output_buffer_tag: Some("fiber_spool_km".into()),
            },
            // MISSILE-CATALOG-1 — seeker / warhead / body discrete lines.
            ManufacturingBlueprint {
                id: "mfg_missile_seeker_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["missile".into(), "seeker".into()],
                throughput_target: 3.0,
                output_buffer_tag: Some("missile_seeker".into()),
            },
            ManufacturingBlueprint {
                id: "mfg_missile_warhead_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["missile".into(), "warhead".into()],
                throughput_target: 2.5,
                output_buffer_tag: Some("missile_warhead".into()),
            },
            ManufacturingBlueprint {
                id: "mfg_missile_body_v1".into(),
                domain: ManufacturingDomain::Custom,
                process_tags: vec!["missile".into(), "body".into()],
                throughput_target: 1.5,
                output_buffer_tag: Some("missile_body".into()),
            },
        ] {
            by_id.insert(bp.id.clone(), bp);
        }
        Self { by_id }
    }
}

impl ManufacturingBlueprintRegistry {
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ManufacturingBlueprint> {
        self.by_id.get(id)
    }
}

/// Catalog → blueprint id for industrial activation (**MFG-03-DOMAIN-WIRE**).
///
/// Mirrors `IndustrialSupplyChainRole::from_catalog_id` without importing `construction`
/// (construction already depends on `entities` — avoid a cycle).
#[must_use]
pub fn manufacturing_blueprint_id_for_catalog(catalog_id: &str) -> Option<&'static str> {
    match catalog_id {
        "concrete_aggregate_mine"
        | "concrete_cement_kiln"
        | "concrete_cement_kiln_geopolymer"
        | "concrete_mixer_plant"
        | "concrete_mixer_geopolymer"
        | "concrete_basic_production_plant"
        | "concrete_production_plant_copy" => Some("mfg_concrete_batch_v1"),
        "aluminum_bauxite_mine"
        | "aluminum_alumina_refinery"
        | "aluminum_smelter1"
        | "aluminum_fabrication_plant" => Some("mfg_aluminum_cast_v1"),
        "utilities_coal_plant"
        | "grid_substation"
        | "grid_distribution_transformer" => Some("mfg_power_aux_v1"),
        "uas_final_assembly" | "uas_assembly_plant" => Some("mfg_uas_final_assembly_v1"),
        "battery_cell_line" | "uas_battery_plant" => Some("mfg_uas_battery_line_v1"),
        "fiber_draw" | "uas_fiber_plant" => Some("mfg_fiber_draw_v1"),
        "missile_seeker_plant" => Some("mfg_missile_seeker_v1"),
        "missile_warhead_plant" => Some("mfg_missile_warhead_v1"),
        "missile_body_plant" | "missile_assembly" => Some("mfg_missile_body_v1"),
        _ => None,
    }
}

/// Build a fresh [`ManufacturingNode`] for a catalog building, if the id is in-domain.
#[must_use]
pub fn manufacturing_node_for_catalog(catalog_id: &str) -> Option<ManufacturingNode> {
    manufacturing_blueprint_id_for_catalog(catalog_id).map(|blueprint_id| ManufacturingNode {
        blueprint_id: blueprint_id.into(),
        local_efficiency: 1.0,
        current_throughput: 0.0,
    })
}

/// Catalog activation bundle: node + output buffers when the blueprint has an `output_buffer_tag`.
#[must_use]
pub fn manufacturing_bundle_for_catalog(
    catalog_id: &str,
    blueprints: &ManufacturingBlueprintRegistry,
) -> Option<(ManufacturingNode, Option<ManufacturingOutputBuffers>)> {
    let node = manufacturing_node_for_catalog(catalog_id)?;
    let buffers = blueprints
        .get(node.blueprint_id.as_str())
        .and_then(|bp| bp.output_buffer_tag.as_ref())
        .map(|_| ManufacturingOutputBuffers::default());
    Some((node, buffers))
}

/// Discrete UAS / missile / fiber plants — ManufacturingNode is authority (no ResourceFlow double-count).
#[must_use]
pub fn catalog_is_discrete_mfg_plant(catalog_id: &str) -> bool {
    matches!(
        manufacturing_blueprint_id_for_catalog(catalog_id),
        Some(
            "mfg_uas_final_assembly_v1"
                | "mfg_uas_battery_line_v1"
                | "mfg_fiber_draw_v1"
                | "mfg_missile_seeker_v1"
                | "mfg_missile_warhead_v1"
                | "mfg_missile_body_v1",
        )
    )
}

/// P7: ManufacturingNode may only attach through a real catalog id (never empty / builtin).
#[must_use]
pub fn catalog_id_allows_manufacturing_node(catalog_id: &str) -> bool {
    !catalog_id.is_empty()
        && !catalog_id.starts_with("builtin:")
        && manufacturing_blueprint_id_for_catalog(catalog_id).is_some()
}

pub struct ManufacturingCorePlugin;

impl Plugin for ManufacturingCorePlugin {
    fn build(&self, app: &mut App) {
        crate::systems::sim_control::ensure_sim_step_clock(app);
        app.insert_resource(default_production_manifest())
            .init_resource::<ManufacturingBlueprintRegistry>()
            .init_resource::<crate::economy::production_metrics::ManufacturingProductionMeasurements>()
            .add_systems(
                Update,
                (
                    super::uas_line::tick_uas_assembly_retool_system
                        .after(SimControlSystemSet::AdvanceSimTick),
                    tick_manufacturing_nodes
                        // Reads last tick's `FacilityInputs` factor: manufacturing runs before
                        // FreightDispatch, which runs before `update_facility_inputs_system`, so
                        // ordering it after facility inputs would close a schedule cycle.
                        .after(super::uas_line::tick_uas_assembly_retool_system),
                    operational_maintenance_timer_tick,
                ),
            );
    }
}

/// Drive node throughput toward blueprint target, once per [`SimStepClock`] step (fixed rate:
/// pause and sim speed act through the clock, frame rate does not).
///
/// When the blueprint has `output_buffer_tag` and the entity has [`ManufacturingOutputBuffers`],
/// credits that tag by `current_throughput` per step (plant-local stock for COD-P3 haul).
pub fn tick_manufacturing_nodes(
    clock: Res<SimStepClock>,
    blueprints: Res<ManufacturingBlueprintRegistry>,
    attention: Option<Res<crate::systems::sim_attention::SimAttentionFrame>>,
    research: Option<Res<crate::research::ResearchCapabilityBook>>,
    mut design_points: Option<ResMut<crate::research::DesignPointBook>>,
    mut measurements: Option<ResMut<crate::economy::production_metrics::ManufacturingProductionMeasurements>>,
    owners: Query<&crate::economy::logistics::orders::FactionSlot>,
    mut nodes: Query<(
        Entity,
        &mut ManufacturingNode,
        Option<&mut ManufacturingOutputBuffers>,
        Option<&super::uas_line::UasAssemblyLine>,
        Option<&super::manufacturing::InstalledProductionCapacity>,
        Option<&crate::economy::facility_inputs::FacilityInputs>,
        Option<&Operational>,
        Option<&entity_damages::BuildingDamageInfo>,
        Option<&crate::strategic::ConstructionSite>,
    )>,
) {
    let mut scale = clock.due as f32;
    if scale <= 0.0 {
        return;
    }
    if let Some(metrics) = measurements.as_deref_mut() { metrics.by_entity.clear(); }
    // FIDELITY-1: throttle MFG when player theater inactive.
    if let Some(a) = attention.as_ref() {
        let tier = if a.player_theater_active {
            crate::systems::sim_attention::AttentionTier::Full
        } else {
            crate::systems::sim_attention::AttentionTier::Aggregate
        };
        scale *= tier.work_scale().max(0.25);
    }
    let first_step = clock.steps.saturating_sub(u64::from(clock.due));
    for (entity, mut node, buffers, uas_line, installed_capacity, inputs, operational, damage, site) in nodes.iter_mut() {
        // A plant works to its owner's designs and research. Without an owner it is the player's.
        let slot = site
            .and_then(|site| owners.get(site.owner).ok())
            .map_or(0, |owner| owner.0);
        if let Some(metrics) = measurements.as_deref_mut() {
            metrics.by_entity.insert(entity, crate::economy::production_metrics::ProductionMeasurement {
                tick: clock.steps, ticks: clock.due, ..Default::default()
            });
        }
        // DR-3: retool pauses output (line still exists; active id switches after countdown).
        if uas_line.is_some_and(|l| l.is_retooling()) {
            node.current_throughput = 0.0;
            continue;
        }
        let bp = blueprints.get(node.blueprint_id.as_str());
        let target = installed_capacity.map(|capacity| capacity.0)
            .unwrap_or_else(|| bp.map(|b| b.throughput_target).unwrap_or(1.0));
        let stream =
            crate::research::EngineeringStream::from_blueprint_id(node.blueprint_id.as_str());
        let recipe = design_points
            .as_ref()
            .map(|b| b.recipe_for(slot, node.blueprint_id.as_str()))
            .unwrap_or_default();
        let yield_mul = if node.blueprint_id.contains("uas") {
            research
                .as_ref()
                .map_or(1.0, |b| b.yield_mul_for(slot, crate::research::ids::MANUF_UAS_ASSEMBLY))
        } else {
            1.0
        } * recipe.throughput_mul
            / recipe.time_mul.max(0.25);
        // Efficiency drifts toward 1.0; throughput = target × efficiency × research/recipe.
        let eff = node.local_efficiency.clamp(0.05, 1.25);
        let toward = 1.0;
        node.local_efficiency = eff + (toward - eff) * 0.02 * scale;
        node.current_throughput =
            target * node.local_efficiency.clamp(0.05, 1.25) * yield_mul
                * inputs.map_or(1.0, crate::economy::facility_inputs::FacilityInputs::factor)
                * operational.map_or(1.0, |op| {
                    if matches!(op.operational_status,
                        crate::entities::components::OperationalStatus::Standby
                        | crate::entities::components::OperationalStatus::Operational) {
                        op.maintenance_level.clamp(0.0, 1.0)
                    } else { 0.0 }
                })
                * damage.map_or(1.0, |damage| {
                    damage.structural_integrity.clamp(0.0, 1.0)
                        .min((1.0 - damage.machinery_damage).clamp(0.0, 1.0))
                        .min(damage.electrical_connection_quality.clamp(0.0, 1.0))
                });

        let Some(tag) = bp.and_then(|b| b.output_buffer_tag.as_deref()) else {
            continue;
        };
        let Some(mut buffers) = buffers else {
            continue;
        };
        let credit = node.current_throughput.max(0.0) * scale;
        // Fail bias bleeds a fraction of credit (parts/quality loss).
        let kept = credit * (1.0 - recipe.failure_rate * 0.35).clamp(0.2, 1.0);
        buffers.credit(tag, kept);
        if let Some(row) = measurements.as_deref_mut().and_then(|metrics| metrics.by_entity.get_mut(&entity)) {
            row.produced_by_tag.insert(tag.to_string(), kept);
        }
        // DR-3: also credit the active air-vehicle catalog id so generations mix in plant stock.
        if let Some(line) = uas_line {
            if !line.active_catalog_id.is_empty() {
                buffers.credit(&line.active_catalog_id, kept);
                // Product identity is an alias of the same output, not a second produced quantity.
            }
        }
        // Learning curve: record step by step, so a fast game speed stamps the same batches as a
        // slow one instead of a few big ones.
        if let Some(book) = design_points.as_mut() {
            let per_step = kept / clock.due as f32;
            for step in 1..=u64::from(clock.due) {
                book.record_output(slot, node.blueprint_id.as_str(), stream, first_step + step, per_step);
            }
        }
    }
}

/// Spawn helpers for Custom deployable recipes (no catalog plant mapping — DR-MIL-MUNITIONS-INDUSTRY).
#[must_use]
pub fn manufacturing_deployable_bundle(
    blueprint_id: &str,
) -> Option<(ManufacturingNode, ManufacturingOutputBuffers)> {
    match blueprint_id {
        MFG_DRAGON_TEETH_V1 | MFG_MINE_UNIT_V1 => Some((
            ManufacturingNode {
                blueprint_id: blueprint_id.into(),
                local_efficiency: 1.0,
                current_throughput: 0.0,
            },
            ManufacturingOutputBuffers::default(),
        )),
        _ => None,
    }
}

/// Interval maintenance for entities with [`Operational`] + [`MaintenanceTimer`].
fn operational_maintenance_timer_tick(
    time: Res<Time>,
    ctrl: Res<SimControlState>,
    mut q: Query<(&mut Operational, &mut MaintenanceTimer)>,
) {
    if !ctrl.should_tick() {
        return;
    }
    let dt = time.delta_secs() * ctrl.dt_scale();
    if dt <= 0.0 {
        return;
    }
    for (mut op, mut mt) in &mut q {
        mt.check.tick(std::time::Duration::from_secs_f32(dt));
        if mt.check.just_finished()
            && op.emergencies.is_empty() && op.malfunctions.is_empty() {
                op.maintenance_level =
                    (op.maintenance_level + 0.04 * (1.0 - op.maintenance_level)).min(1.0);
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headless app on the fixed step clock; [`step`] advances one sim second.
    fn step_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::systems::sim_control::SimTimeMicros>()
            .add_plugins(crate::systems::sim_control::SimStepClockPlugin)
            .init_resource::<ManufacturingBlueprintRegistry>()
            .add_systems(
                Update,
                (
                    crate::entities::production::core::tick_uas_assembly_retool_system
                        .after(SimControlSystemSet::AdvanceSimTick),
                    tick_manufacturing_nodes.after(
                        crate::entities::production::core::tick_uas_assembly_retool_system,
                    ),
                ),
            );
        app.update();
        app
    }

    fn step(app: &mut App) {
        app.world_mut()
            .resource_mut::<crate::systems::sim_control::SimTimeMicros>()
            .0 += crate::systems::sim_control::SIM_STEP_MICROS;
        app.update();
    }

    fn step_many(app: &mut App, steps: u64) {
        app.world_mut()
            .resource_mut::<crate::systems::sim_control::SimTimeMicros>()
            .0 += steps * crate::systems::sim_control::SIM_STEP_MICROS;
        app.update();
    }

    /// A finished plant; `slot` is its owner's faction, `None` an owner without one.
    fn plant(app: &mut App, catalog_id: &str, slot: Option<u8>) -> Entity {
        let owner = match slot {
            Some(slot) => app
                .world_mut()
                .spawn(crate::economy::logistics::orders::FactionSlot(slot))
                .id(),
            None => Entity::PLACEHOLDER,
        };
        let (node, buffers) =
            manufacturing_bundle_for_catalog(catalog_id, &ManufacturingBlueprintRegistry::default())
                .expect("catalog plant");
        app.world_mut()
            .spawn((
                node,
                buffers.expect("buffers"),
                crate::strategic::ConstructionSite {
                    site_id: 1,
                    owner,
                    archetype: crate::strategic::SiteArchetype::Factory,
                    phase: crate::strategic::SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
            ))
            .id()
    }

    fn rate(app: &App, plant: Entity) -> f32 {
        app.world().get::<ManufacturingNode>(plant).unwrap().current_throughput
    }

    #[test]
    fn manufacturing_plant_uses_its_own_factions_doctrine_and_book() {
        use crate::research::{DesignPointBook, EngineeringStream, ProductionDoctrine};

        const BODY: &str = "mfg_missile_body_v1";
        let mut book = DesignPointBook::default();
        book.set_doctrine(0, BODY, EngineeringStream::Military, ProductionDoctrine::Prototype);
        let mut app = step_app();
        app.insert_resource(book);
        let player = plant(&mut app, "missile_body_plant", Some(0));
        let rival = plant(&mut app, "missile_body_plant", Some(1));
        let ownerless = plant(&mut app, "missile_body_plant", None);

        step(&mut app);
        // Player: 1.5 x 0.45 / (1.55 x 1.25). Rival: no doctrine set, so the plain target of 1.5.
        assert!((rate(&app, player) - 0.348).abs() < 0.01, "player {}", rate(&app, player));
        assert!((rate(&app, rival) - 1.5).abs() < 0.01, "rival {}", rate(&app, rival));
        assert_eq!(rate(&app, ownerless), rate(&app, player), "ownerless plants stay the player's");

        for _ in 0..9 {
            step(&mut app);
        }
        let made = |plant: Entity| {
            app.world().get::<ManufacturingOutputBuffers>(plant).unwrap().get("missile_body")
        };
        let book = app.world().resource::<DesignPointBook>();
        let recorded = |slot: u8| {
            let d = &book.faction(slot).unwrap().designs[BODY];
            d.units_produced as f32 + d.unrecorded_units
        };
        assert!((recorded(0) - made(player) - made(ownerless)).abs() < 0.01);
        assert!((recorded(1) - made(rival)).abs() < 0.01);
        assert!(book.faction(1).unwrap().recent_batches.iter().all(|b| b.faction_slot == 1));
    }

    #[test]
    fn manufacturing_drone_plant_uses_its_own_factions_research() {
        use crate::research::{ids::MANUF_UAS_ASSEMBLY, ResearchCapabilityBook};

        let mut research = ResearchCapabilityBook::default();
        research.set_multiplier_for(1, MANUF_UAS_ASSEMBLY, 2.0);
        let mut app = step_app();
        app.insert_resource(research);
        let player = plant(&mut app, "uas_final_assembly", Some(0));
        let rival = plant(&mut app, "uas_final_assembly", Some(1));
        step(&mut app);
        assert!((rate(&app, player) - 2.0).abs() < 0.01);
        assert!((rate(&app, rival) - 4.0).abs() < 0.01);
    }

    #[test]
    fn manufacturing_slow_line_records_all_output_and_finishes_its_retool() {
        use crate::research::{DesignPointBook, EngineeringStream, ProductionDoctrine};

        const DRONE: &str = "mfg_uas_final_assembly_v1";
        let mut book = DesignPointBook::default();
        book.set_doctrine(0, DRONE, EngineeringStream::Military, ProductionDoctrine::Iterate);
        let mut app = step_app();
        app.insert_resource(book).add_systems(
            Update,
            crate::research::engineering::tick_engineering_retool_system
                .after(SimControlSystemSet::AdvanceSimTick)
                .before(tick_manufacturing_nodes),
        );
        let line = plant(&mut app, "uas_final_assembly", Some(0));
        for _ in 0..100 {
            step(&mut app);
        }
        let made = app.world().get::<ManufacturingOutputBuffers>(line).unwrap().get("drone_airframe");
        let d = &app.world().resource::<DesignPointBook>().faction(0).unwrap().designs[DRONE];
        assert_eq!(d.retool_ticks_remaining, 0);
        assert!(d.units_produced > 80, "recorded {}", d.units_produced);
        assert!((d.units_produced as f32 + d.unrecorded_units - made).abs() < 0.05, "made {made}");
    }

    #[test]
    fn manufacturing_batches_do_not_depend_on_game_speed() {
        use crate::research::DesignPointBook;

        let batches = |frames: u32, steps_per_frame: u64| {
            let mut app = step_app();
            app.init_resource::<DesignPointBook>();
            plant(&mut app, "missile_body_plant", Some(0));
            for _ in 0..frames {
                step_many(&mut app, steps_per_frame);
            }
            app.world().resource::<DesignPointBook>().faction(0).unwrap().next_batch_id
        };
        // At least 1.4 units a step, so each of the 12 steps stamps one batch.
        assert_eq!((batches(12, 1), batches(1, 12)), (12, 12));
    }

    #[test]
    fn manufacturing_tick_mutates_throughput() {
        let mut app = step_app();

        let e = app
            .world_mut()
            .spawn(ManufacturingNode {
                blueprint_id: "mfg_concrete_batch_v1".into(),
                local_efficiency: 0.5,
                current_throughput: 0.0,
            })
            .id();

        step(&mut app);
        let node = app.world().get::<ManufacturingNode>(e).unwrap();
        assert!(node.current_throughput > 0.0);
        assert!(node.local_efficiency > 0.5);
    }

    #[test]
    fn catalog_maps_to_domain_blueprints() {
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("aluminum_smelter1"),
            Some("mfg_aluminum_cast_v1")
        );
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("concrete_mixer_plant"),
            Some("mfg_concrete_batch_v1")
        );
        assert!(manufacturing_blueprint_id_for_catalog("builtin:road").is_none());
    }

    #[test]
    fn missile_catalog_maps_to_discrete_blueprints() {
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("missile_seeker_plant"),
            Some("mfg_missile_seeker_v1")
        );
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("missile_warhead_plant"),
            Some("mfg_missile_warhead_v1")
        );
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("missile_body_plant"),
            Some("mfg_missile_body_v1")
        );
        assert_eq!(
            manufacturing_blueprint_id_for_catalog("missile_assembly"),
            Some("mfg_missile_body_v1")
        );
        assert!(catalog_is_discrete_mfg_plant("missile_body_plant"));
        assert!(!catalog_id_allows_manufacturing_node(""));
        assert!(!catalog_id_allows_manufacturing_node("builtin:road"));
        assert!(catalog_id_allows_manufacturing_node("missile_body_plant"));
    }

    #[test]
    fn missile_body_tick_credits_missile_body_buffer() {
        let mut app = step_app();
        let (node, buffers) =
            manufacturing_bundle_for_catalog("missile_body_plant", &ManufacturingBlueprintRegistry::default())
                .expect("missile body bundle");
        let e = app.world_mut().spawn((node, buffers.expect("buffers"))).id();
        step(&mut app);
        let buf = app
            .world()
            .get::<ManufacturingOutputBuffers>(e)
            .expect("buffers");
        assert!(
            buf.get("missile_body") > 0.0,
            "body plant must credit missile_body"
        );
    }

    #[test]
    fn deployable_recipes_registered_custom_domain() {
        let reg = ManufacturingBlueprintRegistry::default();
        let teeth = reg.get(MFG_DRAGON_TEETH_V1).expect("dragon teeth recipe");
        assert_eq!(teeth.domain, ManufacturingDomain::Custom);
        assert_eq!(
            teeth.output_buffer_tag.as_deref(),
            Some(BUFFER_TAG_DRAGON_TEETH_UNIT)
        );
        let mines = reg.get(MFG_MINE_UNIT_V1).expect("mine unit recipe");
        assert_eq!(mines.domain, ManufacturingDomain::Custom);
        assert_eq!(
            mines.output_buffer_tag.as_deref(),
            Some(BUFFER_TAG_MINE_UNIT)
        );
        // Heavy vs light = throughput only (same domain, no authority fork).
        assert!(teeth.throughput_target < mines.throughput_target);
    }

    #[test]
    fn deployable_tick_credits_tagged_buffers() {
        let mut app = step_app();

        let (node, buffers) = manufacturing_deployable_bundle(MFG_DRAGON_TEETH_V1).unwrap();
        let e = app.world_mut().spawn((node, buffers)).id();
        let (node_m, buffers_m) = manufacturing_deployable_bundle(MFG_MINE_UNIT_V1).unwrap();
        let e_m = app.world_mut().spawn((node_m, buffers_m)).id();

        step(&mut app);

        let teeth = app.world().get::<ManufacturingOutputBuffers>(e).unwrap();
        let mines = app.world().get::<ManufacturingOutputBuffers>(e_m).unwrap();
        assert!(
            teeth.get(BUFFER_TAG_DRAGON_TEETH_UNIT) > 0.0,
            "dragon_teeth_unit must credit on tick"
        );
        assert!(
            mines.get(BUFFER_TAG_MINE_UNIT) > 0.0,
            "mine_unit must credit on tick"
        );
        // Light throughput should credit more per tick at equal efficiency.
        assert!(mines.get(BUFFER_TAG_MINE_UNIT) > teeth.get(BUFFER_TAG_DRAGON_TEETH_UNIT));
    }

    #[test]
    fn dr3_uas_line_retool_mixes_catalog_generations() {
        use crate::entities::production::core::{
            UasAssemblyLine, UAS_DEFAULT_PRODUCT_ID, UAS_G2_PRODUCT_ID,
        };

        let mut app = step_app();
        let (node, buffers) = manufacturing_bundle_for_catalog(
            "uas_final_assembly",
            &ManufacturingBlueprintRegistry::default(),
        )
        .expect("uas bundle");
        let e = app
            .world_mut()
            .spawn((
                node,
                buffers.expect("buffers"),
                UasAssemblyLine::new(UAS_DEFAULT_PRODUCT_ID),
            ))
            .id();

        step(&mut app);
        let g1_after = {
            let buf = app.world().get::<ManufacturingOutputBuffers>(e).unwrap();
            assert!(buf.get("drone_airframe") > 0.0);
            let g1 = buf.get(UAS_DEFAULT_PRODUCT_ID);
            assert!(g1 > 0.0, "g1 catalog stock credited");
            g1
        };

        {
            let mut line = app.world_mut().get_mut::<UasAssemblyLine>(e).unwrap();
            assert!(line.request_retool(UAS_G2_PRODUCT_ID, 2));
        }
        step(&mut app); // still retooling — no catalog credit
        {
            let line = app.world().get::<UasAssemblyLine>(e).unwrap();
            assert!(line.is_retooling());
            let buf = app.world().get::<ManufacturingOutputBuffers>(e).unwrap();
            assert!(
                (buf.get(UAS_DEFAULT_PRODUCT_ID) - g1_after).abs() < 1e-4,
                "g1 stock frozen during retool"
            );
            assert_eq!(buf.get(UAS_G2_PRODUCT_ID), 0.0);
        }
        step(&mut app); // retool commits, then manufacturing may credit g2 same tick
        {
            let line = app.world().get::<UasAssemblyLine>(e).unwrap();
            assert_eq!(line.active_catalog_id, UAS_G2_PRODUCT_ID);
            assert!(!line.is_retooling());
        }
        // Ensure at least one produce tick on g2 if commit tick was empty.
        if app
            .world()
            .get::<ManufacturingOutputBuffers>(e)
            .unwrap()
            .get(UAS_G2_PRODUCT_ID)
            <= 0.0
        {
            step(&mut app);
        }
        let buf = app.world().get::<ManufacturingOutputBuffers>(e).unwrap();
        assert!(buf.get(UAS_G2_PRODUCT_ID) > 0.0, "g2 stock after retool");
        assert!(
            buf.get(UAS_DEFAULT_PRODUCT_ID) > 0.0 && buf.get(UAS_G2_PRODUCT_ID) > 0.0,
            "plant stock mixes generations"
        );
    }
}
