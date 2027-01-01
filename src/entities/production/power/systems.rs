use bevy::prelude::*;

use crate::construction::{
    BuildingDefinitionRegistry, IndustrialSupplyChainRole, UtilityInfrastructureRole,
};
use crate::economy::IndustrialSupplyChainMembership;
use crate::entities::production::power::capabilities::attach_power_plant_capabilities;
use crate::entities::production::power::components::{
    ElectricalComponent, PowerPlant,
};
use crate::entities::production::power::failure_modes::{
    apply_containment_breach_radiation_hook_system, attach_nuclear_containment_runtime,
    nuclear_decay_heat_cooling_system, nuclear_loop_scram_system, nuclear_meltdown_breach_system,
    project_containment_breach_to_player_event_log, project_meltdown_to_player_event_log,
    project_nuclear_cooling_degraded_to_player_event_log,
    drain_nuclear_scram_requests_system, project_nuclear_scram_to_player_event_log,
    tick_steam_cycle_plants, sync_nuclear_offsite_from_utility, apply_variable_renewable_weather,
    ContainmentBreachEvent, MeltdownEvent, NuclearCoolingDegradedEvent, NuclearScramEvent,
    NuclearScramRequestQueue,
};
use crate::entities::production::power::grid_topology::{
    emit_grid_overload_from_flow_system, GridOverloadEvent,
};
use crate::entities::production::power::plant_profile::PlantArchetype;
use crate::entities::production::power::plant_registry::PlantDefinitionRegistry;
use crate::entities::production::power::power_states::PowerPlantType;
use crate::entities::types::OperationalStatus;
use crate::strategic::PlannedSite;
use crate::systems::sim_control::SimControlState;

pub struct PowerRuntimePlugin;

impl Plugin for PowerRuntimePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<super::flow::PowerFlowBook>()
            .init_resource::<super::frequency::GovernorInputs>()
            .init_resource::<super::trips::PowerTripBook>()
            .init_resource::<super::switches::PowerSwitchBook>()
            .init_resource::<super::events::PowerEventBook>()
            .init_resource::<super::dispatch::PlantStartBook>()
            .init_resource::<super::lamp_load::LampFeeds>()
            .init_resource::<super::lamp_load::StreetLampLoads>()
            .init_resource::<super::supply::GridSupplyBook>()
            .add_systems(
                Update,
                (
                    (
                        super::lamp_load::publish_lamp_feeds,
                        super::lamp_load::plan_lamp_loads,
                        super::lamp_load::switch_lamp_loads,
                    )
                        .chain()
                        .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick)
                        .after(crate::infrastructure::publish_power_attach_book_system)
                        .before(super::flow::compute_power_flow_system),
                    super::supply::publish_grid_supply.after(super::flow::compute_power_flow_system),
                ),
            )
            .add_message::<super::trips::PowerTripEvent>()
            .add_message::<super::switches::PowerSwitchRequest>()
            .add_systems(
                Update,
                (
                    super::switches::apply_power_switch_requests_system
                        .before(crate::infrastructure::publish_power_attach_book_system),
                    super::frequency::prepare_governors
                        .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick)
                        .after(crate::infrastructure::publish_power_attach_book_system)
                        .before(super::flow::compute_power_flow_system),
                    super::flow::compute_power_flow_system
                        .after(crate::infrastructure::publish_power_attach_book_system)
                        .before(update_electrical_load_system),
                    super::events::record_power_island_events_system
                        .after(super::flow::compute_power_flow_system)
                        .run_if(power_simulation_running),
                    super::events::record_grid_protection_events_system
                        .after(super::flow::compute_power_flow_system)
                        .run_if(power_simulation_running),
                    super::events::record_power_strike_events_system
                        .after(crate::construction::power_node_blast_damage_system)
                        .run_if(power_simulation_running),
                    super::trips::update_power_trips_system
                        .after(super::flow::compute_power_flow_system)
                        .run_if(power_simulation_running),
                    super::switches::sync_trips_into_switch_book_system
                        .after(super::trips::update_power_trips_system)
                        .run_if(power_simulation_running),
                    super::switches::join_waiting_switches_system
                        .after(super::flow::compute_power_flow_system)
                        .after(super::switches::sync_trips_into_switch_book_system),
                    emit_grid_overload_from_flow_system
                        .after(super::flow::compute_power_flow_system)
                        .run_if(power_simulation_running),
                    super::dispatch::dispatch_power_plants_system
                        .after(super::flow::compute_power_flow_system)
                        .before(update_power_output_system)
                        .run_if(power_simulation_running),
                ),
            )
            .init_resource::<PlantDefinitionRegistry>()
            .init_resource::<super::ratings::PowerRatings>()
            .init_resource::<crate::entities::production::power::failure_modes::RenewableWeatherFactors>()
            .init_resource::<NuclearScramRequestQueue>()
            .add_message::<GridOverloadEvent>()
            .add_message::<NuclearScramEvent>()
            .add_message::<NuclearCoolingDegradedEvent>()
            .add_message::<MeltdownEvent>()
            .add_message::<ContainmentBreachEvent>()
            .add_systems(
                Update,
                (
                    attach_power_plant_capabilities,
                    attach_nuclear_containment_runtime,
                    // PG-15: ElectricalGrid chain deleted — overload UX + districts
                    // read PowerFlowBook; emit_grid_overload_from_flow_system is the signal.
                    update_electrical_load_system,
                    update_power_output_system,
                    apply_hydro_generation_to_plants_system,
                )
                    .chain()
                    .run_if(power_simulation_running),
            )
            .add_systems(
                Update,
                (
                    tick_steam_cycle_plants,
                    sync_nuclear_offsite_from_utility,
                    drain_nuclear_scram_requests_system,
                    nuclear_loop_scram_system,
                    nuclear_decay_heat_cooling_system,
                    nuclear_meltdown_breach_system,
                    apply_containment_breach_radiation_hook_system,
                    project_nuclear_scram_to_player_event_log,
                    project_nuclear_cooling_degraded_to_player_event_log,
                    project_meltdown_to_player_event_log,
                    project_containment_breach_to_player_event_log,
                    apply_variable_renewable_weather
                        .after(crate::systems::chunk_environment_set::ChunkEnvironmentSet::Weather),
                )
                    .chain()
                    .after(apply_hydro_generation_to_plants_system)
                    .run_if(power_simulation_running),
            );
    }
}

/// Runs when the sim loop should advance (`SimControlState`), matching designer pause/step semantics.
/// When `BaseState` / `SimulationState` are initialized on the app, add them here for stricter editor parity;
/// see `power_legacy_functional_parity_v1.md` §1.
fn power_simulation_running(ctrl: Res<SimControlState>) -> bool {
    ctrl.should_tick()
}

/// Loads draw what the flow serves them ([`PowerFlowBook`]: shed by rank, rationed when short);
/// a load the flow does not cover draws its `base_load`. Plants keep their own reading.
fn update_electrical_load_system(
    flow: Res<super::flow::PowerFlowBook>,
    mut loads: Query<(Entity, &mut ElectricalComponent), Without<PowerPlant>>,
) {
    for (entity, mut electrical) in &mut loads {
        let want = match flow.building(entity) {
            Some(state) if !state.source => state.served_mw,
            _ => electrical.base_load,
        };
        let next = if want.is_finite() {
            want.clamp(0.0, electrical.max_transfer.max(f32::EPSILON))
        } else {
            0.0
        };
        if electrical.current_load != next {
            electrical.current_load = next;
        }
    }
}

/// Shed rank. Lower drops first. Unranked roles are omitted.
fn overload_shed_rank(
    supply: Option<IndustrialSupplyChainRole>,
    utility: Option<UtilityInfrastructureRole>,
) -> Option<u8> {
    if let Some(role) = supply {
        return match role {
            IndustrialSupplyChainRole::AluminumFabrication => Some(0),
            IndustrialSupplyChainRole::AluminumSmelter => Some(1),
            IndustrialSupplyChainRole::ConcreteMixer => Some(2),
            IndustrialSupplyChainRole::CementKiln => Some(3),
            IndustrialSupplyChainRole::AggregateMine => Some(4),
            IndustrialSupplyChainRole::BauxiteMine => Some(5),
            IndustrialSupplyChainRole::AluminaRefinery
            | IndustrialSupplyChainRole::IntegratedPlant
            | IndustrialSupplyChainRole::MaterialsProducer
            | IndustrialSupplyChainRole::OilWell
            | IndustrialSupplyChainRole::FuelRefinery
            | IndustrialSupplyChainRole::UasBattery
            | IndustrialSupplyChainRole::UasFiber
            | IndustrialSupplyChainRole::UasFinalAssembly
            | IndustrialSupplyChainRole::MissileSeeker
            | IndustrialSupplyChainRole::MissileWarhead
            | IndustrialSupplyChainRole::MissileBodyPlant => None,
        };
    }
    match utility {
        Some(UtilityInfrastructureRole::PowerPlant) => Some(6),
        Some(UtilityInfrastructureRole::Transformer)
        | Some(UtilityInfrastructureRole::Substation)
        | None => None,
    }
}

pub(crate) fn resolve_overload_shed_rank(
    registry: &BuildingDefinitionRegistry,
    planned: Option<&PlannedSite>,
    membership: Option<&IndustrialSupplyChainMembership>,
) -> Option<u8> {
    let catalog_id = planned
        .and_then(|site| site.catalog_id.as_deref())
        .filter(|id| !id.is_empty());
    let def = catalog_id.and_then(|id| registry.get(id));
    let catalog_id = catalog_id.map(|id| registry.process_catalog_id(id));
    let supply = catalog_id.and_then(|id| {
        IndustrialSupplyChainRole::resolve(id, def.and_then(|row| row.supply_chain_role))
    });
    let utility = catalog_id.and_then(|id| {
        UtilityInfrastructureRole::resolve(id, def.and_then(|row| row.utility_role))
    });
    let supply = supply.or_else(|| {
        if utility.is_some() {
            None
        } else {
            membership.map(|row| row.role)
        }
    });
    overload_shed_rank(supply, utility)
}

/// Thermal plants scale by fuel when a tank or a **stocked** haul buffer is present.
/// Empty map-start inventories (catalog lists Coal/LNG, no haul yet) stay at full cover —
/// PG-16 exit is "cut coal haul drops MW", which needs stock that then runs dry, not a cold empty.
#[must_use]
pub fn thermal_fuel_cover(
    plant_type: PowerPlantType,
    fuel: Option<&super::components::Fuel>,
    node: Option<&crate::economy::resource_flow::ResourceFlowNode>,
) -> f32 {
    use PowerPlantType::*;
    if !matches!(plant_type, Coal | Oil | Gas | Biomass) {
        return 1.0;
    }
    if let Some(f) = fuel {
        if f.max_fuel > f32::EPSILON {
            return (f.current_fuel / f.max_fuel).clamp(0.0, 1.0);
        }
    }
    let Some(node) = node else {
        return 1.0; // unmodelled supply chain
    };
    let tags: &[&str] = match plant_type {
        Coal => &["Coal"],
        Oil => &["Residue", "Oil", "Diesel"],
        // The older names stay readable. Diesel on site belongs to the backup sets, not the turbine.
        Gas => &["LNG", "Gas", "NaturalGas"],
        Biomass => &["Wood", "Biomass"],
        _ => return 1.0,
    };
    let need: f32 = node
        .consumption
        .iter()
        .filter(|r| tags.iter().any(|t| r.tag.eq_ignore_ascii_case(t)))
        .map(|r| r.rate_per_tick.max(0.0))
        .sum();
    let stock: f32 = tags
        .iter()
        .map(|tag| {
            let typed = crate::economy::resource_flow::resource_type_from_tag(tag)
                .and_then(|rt| node.inventory.get(&rt).copied())
                .unwrap_or(0.0);
            let tagged: f32 = node
                .buffer_by_tag
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(tag))
                .map(|(_, v)| *v)
                .sum();
            typed + tagged
        })
        .sum();
    if stock <= f32::EPSILON {
        // No deliveries yet → not dry; R6 haul-cut proof seeds stock then drains it.
        return 1.0;
    }
    if need <= f32::EPSILON {
        return 1.0;
    }
    (stock / need).clamp(0.0, 1.0)
}

pub fn update_power_output_system(
    defs: Res<PlantDefinitionRegistry>,
    mut query: Query<(
        &mut PowerPlant,
        Option<&super::components::Fuel>,
        Option<&crate::economy::resource_flow::ResourceFlowNode>,
    )>,
) {
    for (mut plant, fuel, node) in &mut query {
        // PG-15: dropped the inverted `(1 - load_ratio * 0.5)` derate — available MW must not
        // shrink as the island asks for more; dispatch / trips own loading.
        let arch = PlantArchetype::for_type(plant.plant_type);
        let type_modifier = arch.efficiency_factor;
        let def_eff = if plant.definition_id.is_empty() {
            type_modifier
        } else if let Some(d) = defs.get(plant.definition_id.as_str()) {
            d.base_efficiency_factor() * d.status_efficiency_mult(plant.status)
        } else {
            type_modifier
        };
        let status_cap = if plant.definition_id.is_empty() {
            if plant.status == OperationalStatus::Operational {
                1.0
            } else {
                0.0
            }
        } else if let Some(d) = defs.get(plant.definition_id.as_str()) {
            d.status_output_fraction(plant.status)
        } else if plant.status == OperationalStatus::Operational {
            1.0
        } else {
            0.0
        };

        let cover = thermal_fuel_cover(plant.plant_type, fuel, node);
        plant.fuel_cover = cover;
        let effective = def_eff * plant.efficiency.clamp(0.0, 1.0) * status_cap * cover;
        plant.current_output = (plant.max_output * effective).clamp(0.0, plant.max_output);
    }
}

/// DF-6 — hydro plants take `current_output` from general [`HydroGenerationState`] (P=ηρgQH).
/// The powerhouse is part of its dam, so each takes its own dam entity's output (two dams no
/// longer both report the sum).
fn apply_hydro_generation_to_plants_system(
    hydro: Option<Res<crate::systems::water::HydroGenerationState>>,
    mut query: Query<(Entity, &mut PowerPlant)>,
) {
    let Some(hydro) = hydro else {
        return;
    };
    for (e, mut plant) in &mut query {
        if plant.plant_type != PowerPlantType::Hydro {
            continue;
        }
        if plant.status != OperationalStatus::Operational {
            plant.current_output = 0.0;
            continue;
        }
        plant.current_output = hydro.mw_of(e).clamp(0.0, plant.max_output.max(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{BuildingDefinition, BuildingFamily, FootprintMatrix};
    use crate::entities::production::power::flow::PowerFlowBook;
    use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, SiteArchetype, SiteId};

    fn catalog_def(
        id: &str,
        supply: Option<IndustrialSupplyChainRole>,
        utility: Option<UtilityInfrastructureRole>,
    ) -> BuildingDefinition {
        BuildingDefinition {
            id: id.into(),
            base_catalog_id: id.into(),
            studio_height_m: None,
            display_name: id.into(),
            footprint: FootprintMatrix { width: 1, depth: 1, cells: vec![1] },
            construction_cost: 1,
            construction_materials: None,
            construction_time_ticks: 1,
            power_consumption: 1.0,
            backup_power: None,
            power_generation: 0.0,
            workers_required: 0,
            installed_capacity_per_tick: None,
            site_archetype: SiteArchetype::Factory,
            family: BuildingFamily::Industry,
            produces: Vec::new(),
            consumes: Vec::new(),
            supply_chain: None,
            supply_chain_role: supply,
            concrete_type: None,
            utility_role: utility,
            plant_definition_id: None,
            transfer_capacity_mva: 0.0,
            is_productive: true,
            procedural_module_id: None,
            procedural_glb_path: None,
            procedural_glb_asset: None,
            grammar_archetype_id: None,
            arch_dna_preset: None,
            site_json_path: None,
            pilot_hover_hint: None,
            district_style: None,
            crest_m: None,
            dam_kind: None,
            description: String::new(),
            power_kind: None,
            required_research_ids: Vec::new(),
            output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
            reinforced_share: 0.0,
            utility_share: 0.0,
            library_visibility: crate::construction::library_taxonomy::LibraryVisibility::Player,
            library_subcategory: None,
        }
    }

    fn planned(catalog_id: &str) -> PlannedSite {
        PlannedSite {
            site_id: SiteId(1),
            origin: BuildSiteTile { x: 0, z: 0 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            archetype: SiteArchetype::Factory,
            layer: LayerType::Surface,
            catalog_id: Some(catalog_id.into()),
            placement: None,
        }
    }

    #[test]
    fn shed_ranks_follow_the_supply_chain_order() {
        use IndustrialSupplyChainRole as R;
        let mut registry = BuildingDefinitionRegistry::default();
        let rows = [
            ("t_fab", Some(R::AluminumFabrication), None, Some(0)),
            ("t_smelter", Some(R::AluminumSmelter), None, Some(1)),
            ("t_mixer", Some(R::ConcreteMixer), None, Some(2)),
            ("t_kiln", Some(R::CementKiln), None, Some(3)),
            ("t_agg", Some(R::AggregateMine), None, Some(4)),
            ("t_bauxite", Some(R::BauxiteMine), None, Some(5)),
            ("t_plant", None, Some(UtilityInfrastructureRole::PowerPlant), Some(6)),
            ("t_alumina", Some(R::AluminaRefinery), None, None),
            ("t_xfmr", None, Some(UtilityInfrastructureRole::Transformer), None),
        ];
        for (id, supply, utility, _) in rows {
            registry.by_id.insert(id.into(), catalog_def(id, supply, utility));
        }
        for (id, _, _, rank) in rows {
            assert_eq!(resolve_overload_shed_rank(&registry, Some(&planned(id)), None), rank, "{id}");
        }
        let member = IndustrialSupplyChainMembership {
            chain_id: "aluminum_primary".into(),
            role: R::AluminumFabrication,
        };
        assert_eq!(resolve_overload_shed_rank(&registry, None, Some(&member)), Some(0));
    }

    #[test]
    fn variant_shed_rank_uses_base_role_fallback() {
        let mut registry = BuildingDefinitionRegistry::default();
        let variant_id = "aluminum_smelter1.compact";
        let mut row = catalog_def(variant_id, None, None);
        row.base_catalog_id = "aluminum_smelter1".into();
        registry.by_id.insert(row.id.clone(), row);
        assert_eq!(
            resolve_overload_shed_rank(&registry, Some(&planned(variant_id)), None),
            Some(1),
        );
    }

    #[test]
    fn loads_draw_what_the_flow_serves() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PowerFlowBook>()
            .add_systems(Update, update_electrical_load_system);
        let electrical = |mw: f32| ElectricalComponent {
            base_load: mw,
            current_load: mw,
            max_transfer: mw * 1.25,
            capacity: 0.0,
        };
        let shed = app.world_mut().spawn(electrical(4.0)).id();
        let rationed = app.world_mut().spawn(electrical(4.0)).id();
        let uncovered = app.world_mut().spawn(electrical(4.0)).id();
        {
            let mut flow = app.world_mut().resource_mut::<PowerFlowBook>();
            let state = |served| crate::entities::production::power::BuildingPowerState {
                island: Some(0),
                demand_mw: 4.0,
                served_mw: served,
                ..Default::default()
            };
            flow.buildings.insert(shed, state(0.0));
            flow.buildings.insert(rationed, state(1.0));
        }
        app.update();
        let load = |e| app.world().get::<ElectricalComponent>(e).unwrap().current_load;
        assert_eq!((load(shed), load(rationed), load(uncovered)), (0.0, 1.0, 4.0));
        // Supply back: the shed load returns (shedding is not sticky).
        app.world_mut().resource_mut::<PowerFlowBook>().buildings.get_mut(&shed).unwrap().served_mw = 4.0;
        app.update();
        assert_eq!(app.world().get::<ElectricalComponent>(shed).unwrap().current_load, 4.0);
    }

    #[test]
    fn thermal_fuel_cover_gates_coal_and_spares_renewables() {
        use crate::entities::production::power::components::Fuel;
        use crate::entities::production::power::PowerPlantType;
        use crate::entities::production::power::power_states::ResourceMechanism;
        let full = Fuel {
            name: "coal".into(),
            current_fuel: 80.0,
            max_fuel: 100.0,
            property: ResourceMechanism::Storable,
        };
        let dry = Fuel {
            name: "coal".into(),
            current_fuel: 0.0,
            max_fuel: 100.0,
            property: ResourceMechanism::Storable,
        };
        assert!((thermal_fuel_cover(PowerPlantType::Coal, Some(&full), None) - 0.8).abs() < 1e-4);
        assert_eq!(thermal_fuel_cover(PowerPlantType::Coal, Some(&dry), None), 0.0);
        assert_eq!(thermal_fuel_cover(PowerPlantType::Solar, Some(&dry), None), 1.0);
        assert_eq!(thermal_fuel_cover(PowerPlantType::Hydro, None, None), 1.0);
        // Empty haul buffer (map-start) is not dry — only a Fuel tank or a drained stock gates.
        assert_eq!(thermal_fuel_cover(PowerPlantType::Coal, None, None), 1.0);
    }

    #[test]
    fn a_gas_plant_runs_on_lng_and_not_on_its_backup_diesel() {
        use crate::economy::resource_flow::{ResourceFlowNode, ResourceRate};
        use crate::entities::types::p_enumz::ResourceType;
        let plant = |fuel: &str, stock: &str| ResourceFlowNode {
            catalog_id: "gas_turbine_cc".into(),
            inventory: std::collections::HashMap::from([(ResourceType::Diesel, 0.1)]),
            buffer_by_tag: std::collections::HashMap::from([(stock.to_owned(), 0.5)]),
            throughput_limit: 1.0,
            production: vec![],
            consumption: vec![ResourceRate { tag: fuel.into(), resource: None, rate_per_tick: 1.0 }],
            output_buffer_cap: 100.0,
        };
        let cover = |fuel, stock| thermal_fuel_cover(PowerPlantType::Gas, None, Some(&plant(fuel, stock)));
        let on_lng = cover("LNG", "LNG");
        assert!(on_lng < 1.0, "half a tick of fuel is short");
        assert_eq!(cover("Gas", "Gas"), on_lng, "older saves read the same");
        assert_eq!(cover("LNG", "Gasoline"), 1.0, "gasoline and backup diesel are not turbine fuel");
    }
}
