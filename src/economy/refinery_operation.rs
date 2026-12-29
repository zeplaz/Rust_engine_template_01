//! PK-7: refinery output shares from the stages a placed site's equipment provides.
//!
//! One writer of [`RefineryOperation`]. It runs after `StudioEquipmentSet::Apply` and before
//! resource flow, and recomputes only for sites whose equipment state or feed grade changed.
//! Resource flow reads the component read-only; nodes without it keep generic production.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use crate::construction::studio_entrance::{EquipmentSpecBook, KitStages};
use crate::construction::studio_equipment_state::{
    StudioEquipmentInstance, StudioEquipmentSet, StudioEquipmentState,
};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::petroleum_inventory::{CrudeGrade, Product};
use crate::economy::refinery_forecast::Scenarios;
use crate::economy::resource_flow::{
    propagate_resource_flow_system, register_resource_flow_nodes_system, ResourceFlowNode,
};
use crate::strategic::ConstructionSite;
use crate::systems::sim_control::sim_step_due;

/// Base catalog id of the refinery role.
pub const REFINERY_CATALOG_ID: &str = "industrial_fuel_refinery";
/// Mass the share forecast is computed over (kg); permille = kg / 1000.
const FORECAST_KG: u64 = 1_000_000;
const NO_PROCESS_DATA: &str = "No process data";

/// Output shares of one placed refinery. All-zero shares mean the plant makes nothing; `missing` says why.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RefineryOperation {
    pub feed: CrudeGrade,
    /// Gasoline, Diesel, JetFuel, Residue per 1000 kg of crude; sums to 1000 or is all zero.
    pub shares_permille: [u16; 4],
    /// Throughput multiplier from the weakest required stage (0..=1000).
    pub capacity_permille: u16,
    pub missing: Vec<String>,
    /// Equipment instance ids at capacity 0.
    pub offline: Vec<String>,
}

impl Default for RefineryOperation {
    fn default() -> Self {
        Self {
            feed: CrudeGrade::LightSweet,
            shares_permille: [0; 4],
            capacity_permille: 1000,
            missing: Vec::new(),
            offline: Vec::new(),
        }
    }
}

/// Scenario data loaded once. `None` after a load error (logged once).
#[derive(Resource)]
pub struct RefineryProcessData {
    scenarios: Option<Scenarios>,
}

impl RefineryProcessData {
    #[must_use]
    pub fn load() -> Self {
        match Scenarios::load() {
            Ok(scenarios) => Self { scenarios: Some(scenarios) },
            Err(error) => {
                warn!("refinery scenarios failed to load: {error}");
                Self { scenarios: None }
            }
        }
    }
}

/// Pure recompute. `equipment` is the site's state with its design instances; `None` = plain
/// catalog refinery (all required stages live at full capacity, no optional stages).
#[must_use]
pub fn compute_operation(
    data: &RefineryProcessData,
    feed: CrudeGrade,
    kit: Option<&KitStages>,
    equipment: Option<(&StudioEquipmentState, &[StudioEquipmentInstance])>,
) -> RefineryOperation {
    compute_operation_with(data, feed, kit, equipment, None)
}

/// Output shares (Gasoline, Diesel, JetFuel, Residue) if `offline_id` were also offline.
/// Pure what-if for the plant card; never touches state.
#[must_use]
pub fn preview_without(
    data: &RefineryProcessData,
    feed: CrudeGrade,
    kit: Option<&KitStages>,
    equipment: Option<(&StudioEquipmentState, &[StudioEquipmentInstance])>,
    offline_id: &str,
) -> [u16; 4] {
    compute_operation_with(data, feed, kit, equipment, Some(offline_id)).shares_permille
}

/// [`compute_operation`] with one extra instance treated as offline.
#[must_use]
pub fn compute_operation_with(
    data: &RefineryProcessData,
    feed: CrudeGrade,
    kit: Option<&KitStages>,
    equipment: Option<(&StudioEquipmentState, &[StudioEquipmentInstance])>,
    extra_offline: Option<&str>,
) -> RefineryOperation {
    let mut op = RefineryOperation { feed, ..RefineryOperation::default() };
    let Some(scenarios) = data.scenarios.as_ref() else {
        op.missing = vec![NO_PROCESS_DATA.into()];
        return op;
    };
    let required: Vec<String> = kit
        .map(|k| k.required.iter().map(|(name, _)| name.clone()).collect())
        .unwrap_or_default();
    let mut live: BTreeSet<String> = BTreeSet::new();
    match equipment {
        None => live.extend(required.iter().cloned()),
        Some((state, instances)) => {
            let Some(kit) = kit else {
                op.missing = vec![NO_PROCESS_DATA.into()];
                op.capacity_permille = 0;
                return op;
            };
            let mut best: BTreeMap<&str, u16> = BTreeMap::new();
            for instance in instances {
                let capacity = if extra_offline == Some(instance.instance_id.as_str()) {
                    0
                } else {
                    state.published_capacity_permille(&instance.instance_id).unwrap_or(0)
                };
                if capacity == 0 {
                    op.offline.push(instance.instance_id.clone());
                }
                if let Some(stage) = kit.stage_of(&instance.piece_id) {
                    let slot = best.entry(stage).or_insert(0);
                    *slot = (*slot).max(capacity);
                }
            }
            live.extend(best.iter().filter(|(_, c)| **c > 0).map(|(s, _)| (*s).to_owned()));
            op.capacity_permille = required
                .iter()
                .map(|name| best.get(name.as_str()).copied().unwrap_or(0))
                .min()
                .unwrap_or(1000);
        }
    }
    match scenarios.forecast(feed, FORECAST_KG, &required, &live) {
        Ok(batch) if batch.processed_kg > 0 => {
            let get = |p: Product| (batch.products_kg.get(&p).copied().unwrap_or(0) / 1000) as u16;
            let (gasoline, diesel, jet) = (get(Product::Gasoline), get(Product::Diesel), get(Product::JetFuel));
            let residue = 1000_u16.saturating_sub(gasoline + diesel + jet);
            op.shares_permille = [gasoline, diesel, jet, residue];
        }
        Ok(batch) => {
            op.missing = if batch.missing.is_empty() { vec![NO_PROCESS_DATA.into()] } else { batch.missing };
        }
        Err(error) => op.missing = vec![error],
    }
    op
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RefineryOperationSet;

/// Sole writer of [`RefineryOperation`]; writes only when the value changes.
pub fn update_refinery_operation_system(
    data: Res<RefineryProcessData>,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    specs: Option<Res<EquipmentSpecBook>>,
    mut pending: ResMut<PendingRefineryFeeds>,
    mut commands: Commands,
    mut sites: Query<
        (
            Entity,
            &ResourceFlowNode,
            &BuildingDefinitionRef,
            Option<&ConstructionSite>,
            Option<&StudioEquipmentState>,
            Option<&crate::construction::SiteEquipmentAdditions>,
            Option<&mut RefineryOperation>,
        ),
        Or<(
            Added<ResourceFlowNode>,
            Changed<StudioEquipmentState>,
            Changed<crate::construction::SiteEquipmentAdditions>,
            Changed<RefineryOperation>,
        )>,
    >,
) {
    let kit = specs.as_deref().and_then(|s| s.kit_stages(REFINERY_CATALOG_ID));
    for (entity, node, def_ref, site, state, sites_additions, current) in &mut sites {
        if node.catalog_id != REFINERY_CATALOG_ID {
            continue;
        }
        let feed = match current.as_deref() {
            Some(op) => op.feed,
            None => site
                .and_then(|site| pending.0.remove(&site.site_id))
                .unwrap_or(CrudeGrade::LightSweet),
        };
        let design = registry.as_deref().map_or(&[][..], |r| r.equipment_instances(&def_ref.catalog_id));
        let combined = crate::construction::site_instances(design, sites_additions);
        let next = compute_operation(&data, feed, kit, state.map(|s| (s, combined.as_slice())));
        match current {
            Some(mut current) => {
                if *current != next {
                    *current = next;
                }
            }
            None => {
                commands.entity(entity).insert(next);
            }
        }
    }
}

/// Player request: change a placed refinery's feed grade. Drained by the refinery owner.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefineryFeedRequest {
    pub site: Entity,
    pub feed: CrudeGrade,
}

/// Feed grades restored from a save, keyed by site id, applied when the refinery activates.
#[derive(Resource, Debug, Default)]
pub struct PendingRefineryFeeds(pub BTreeMap<u64, CrudeGrade>);

/// Drains feed requests and saved feeds into [`RefineryOperation`]; writes only on change.
/// The share recompute then runs in [`update_refinery_operation_system`] (Changed filter).
pub fn apply_refinery_feed_requests_system(
    mut requests: MessageReader<RefineryFeedRequest>,
    mut pending: ResMut<PendingRefineryFeeds>,
    mut ops: Query<(&mut RefineryOperation, Option<&ConstructionSite>)>,
) {
    for request in requests.read() {
        if let Ok((mut op, _)) = ops.get_mut(request.site) {
            if op.feed != request.feed {
                op.feed = request.feed;
            }
        }
    }
    if pending.0.is_empty() {
        return;
    }
    for (mut op, site) in &mut ops {
        let Some(feed) = site.and_then(|s| pending.0.remove(&s.site_id)) else { continue };
        if op.feed != feed {
            op.feed = feed;
        }
    }
}

pub struct RefineryOperationPlugin;

impl Plugin for RefineryOperationPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<RefineryFeedRequest>()
            .init_resource::<PendingRefineryFeeds>()
            .add_systems(
                Update,
                apply_refinery_feed_requests_system
                    .before(update_refinery_operation_system)
                    .after(StudioEquipmentSet::Apply),
            )
            .insert_resource(RefineryProcessData::load())
            .configure_sets(
                Update,
                RefineryOperationSet
                    .after(StudioEquipmentSet::Apply)
                    .after(register_resource_flow_nodes_system)
                    .before(propagate_resource_flow_system),
            )
            .add_systems(
                Update,
                update_refinery_operation_system
                    .in_set(RefineryOperationSet)
                    .run_if(sim_step_due),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(id: &str, piece: &str) -> StudioEquipmentInstance {
        StudioEquipmentInstance { instance_id: id.into(), piece_id: piece.into(), x: 0, y: 0, turn: 0 }
    }

    fn stage(name: &str, piece: &str) -> (String, Vec<String>) {
        (name.into(), vec![piece.into()])
    }

    fn kit() -> KitStages {
        KitStages {
            required: vec![stage("distillation", "cdu_column"), stage("heating", "fired_heater")],
            optional: vec![
                stage("hydrocracking", "hydrocracker"),
                stage("hydrotreating", "hydrotreater"),
                stage("sulfur_recovery", "sulfur_recovery"),
            ],
        }
    }

    fn site(extra: &[(&str, &str)]) -> Vec<StudioEquipmentInstance> {
        let mut rows = vec![inst("cdu", "cdu_column"), inst("fh", "fired_heater")];
        rows.extend(extra.iter().map(|(id, piece)| inst(id, piece)));
        rows
    }

    fn run(feed: CrudeGrade, rows: &[StudioEquipmentInstance], dead: &[&str]) -> RefineryOperation {
        let mut state = StudioEquipmentState::new(rows);
        for id in dead {
            state.apply_damage(id, 1000);
        }
        compute_operation(&RefineryProcessData::load(), feed, Some(&kit()), Some((&state, rows)))
    }

    #[test]
    fn storage_hit_keeps_sibling_stage_capacity() {
        let rows = site(&[("tank", "product_tank_pen"), ("hc1", "hydrocracker")]);
        let mut state = StudioEquipmentState::new(&rows);
        let rules = crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("product_tank_pen")
            .unwrap()
            .clone();
        state.apply_component_damage("tank", "Body", 800, &rules);
        assert!(state.containment_breached("tank"));
        assert_eq!(state.published_capacity_permille("cdu"), Some(1000));
        assert_eq!(state.published_capacity_permille("hc1"), Some(1000));
        let op = compute_operation(
            &RefineryProcessData::load(),
            CrudeGrade::LightSweet,
            Some(&kit()),
            Some((&state, &rows)),
        );
        assert_eq!(op.capacity_permille, 1000);
        assert!(op.missing.is_empty());
        assert!(!op.offline.iter().any(|id| id == "cdu" || id == "hc1"));
    }

    #[test]
    fn sibling_hydrocracker_keeps_stage_live() {
        let rows = site(&[("hc1", "hydrocracker"), ("hc2", "hydrocracker")]);
        let both = run(CrudeGrade::LightSweet, &rows, &[]);
        let one = run(CrudeGrade::LightSweet, &rows, &["hc1"]);
        let none = run(CrudeGrade::LightSweet, &rows, &["hc1", "hc2"]);
        assert_eq!(both.shares_permille, one.shares_permille);
        assert_eq!(one.offline, vec!["hc1".to_owned()]);
        assert_ne!(both.shares_permille, none.shares_permille);
        assert_eq!(both.shares_permille.iter().map(|s| u32::from(*s)).sum::<u32>(), 1000);
        assert_eq!(none.shares_permille.iter().map(|s| u32::from(*s)).sum::<u32>(), 1000);
        assert_eq!(none.capacity_permille, 1000);
    }

    #[test]
    fn preview_without_matches_real_offline_and_feed_request_changes_shares() {
        let rows = site(&[("hc1", "hydrocracker")]);
        let state = StudioEquipmentState::new(&rows);
        let data = RefineryProcessData::load();
        let preview = preview_without(&data, CrudeGrade::LightSweet, Some(&kit()), Some((&state, &rows)), "hc1");
        assert_eq!(preview, run(CrudeGrade::LightSweet, &rows, &["hc1"]).shares_permille);

        let mut app = App::new();
        app.add_message::<RefineryFeedRequest>()
            .init_resource::<PendingRefineryFeeds>()
            .add_systems(Update, apply_refinery_feed_requests_system);
        let sweet = run(CrudeGrade::LightSweet, &rows, &[]);
        let site_e = app.world_mut().spawn(sweet.clone()).id();
        app.world_mut().write_message(RefineryFeedRequest { site: site_e, feed: CrudeGrade::LightSour });
        app.update();
        assert_eq!(app.world().get::<RefineryOperation>(site_e).unwrap().feed, CrudeGrade::LightSour);
        let sour = run(CrudeGrade::LightSour, &site(&[("hc1", "hydrocracker")]), &[]);
        assert_ne!(sour.shares_permille, sweet.shares_permille);
    }

    #[test]
    fn required_stage_offline_stops_plant() {
        let rows = site(&[]);
        let op = run(CrudeGrade::LightSweet, &rows, &["fh"]);
        assert_eq!(op.shares_permille, [0; 4]);
        assert_eq!(op.capacity_permille, 0);
        assert_eq!(op.missing, vec!["heating".to_owned()]);
    }

    #[test]
    fn sour_feed_needs_hydrotreating() {
        let rows = site(&[]);
        let op = run(CrudeGrade::LightSour, &rows, &[]);
        assert_eq!(op.shares_permille, [0; 4]);
        assert!(op.missing.iter().any(|m| m == "hydrotreating"));
        let rows = site(&[("ht", "hydrotreater"), ("sr", "sulfur_recovery")]);
        let op = run(CrudeGrade::LightSour, &rows, &[]);
        assert_eq!(op.shares_permille.iter().map(|s| u32::from(*s)).sum::<u32>(), 1000);
        assert!(op.missing.is_empty());
    }

    #[test]
    fn catalog_site_without_equipment_uses_base_shares() {
        let op = compute_operation(&RefineryProcessData::load(), CrudeGrade::LightSweet, Some(&kit()), None);
        assert_eq!(op.shares_permille, [300, 250, 120, 330]);
        assert_eq!(op.capacity_permille, 1000);
        assert!(op.missing.is_empty() && op.offline.is_empty());
    }

    #[test]
    fn lost_drive_stops_the_stage_and_healthy_ports_keep_parity() {
        let rows = site(&[]);
        let healthy = run(CrudeGrade::LightSweet, &rows, &[]);
        let mut state = StudioEquipmentState::new(&rows);
        let rules = crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("cdu_column")
            .unwrap()
            .clone();
        state.apply_component_damage("cdu", "Drive", 800, &rules);
        let stopped = compute_operation(
            &RefineryProcessData::load(),
            CrudeGrade::LightSweet,
            Some(&kit()),
            Some((&state, &rows)),
        );
        assert_eq!(stopped.capacity_permille, 0);
        assert!(stopped.offline.iter().any(|id| id == "cdu"));
        assert_eq!(healthy.capacity_permille, 1000);
        assert_eq!(state.published_capacity_permille("fh"), Some(1000));
    }

    fn column_rules() -> crate::construction::studio_equipment_parts::PieceComponents {
        crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("cdu_column")
            .unwrap()
            .clone()
    }

    fn operate(state: &StudioEquipmentState, rows: &[StudioEquipmentInstance]) -> RefineryOperation {
        compute_operation(&RefineryProcessData::load(), CrudeGrade::LightSweet, Some(&kit()), Some((state, rows)))
    }

    #[test]
    fn lost_body_connection_controls_and_support_follow_published_capacity() {
        let rows = site(&[]);
        let rules = column_rules();
        let healthy = run(CrudeGrade::LightSweet, &rows, &[]);
        assert_eq!(healthy.capacity_permille, 1000);

        let mut body = StudioEquipmentState::new(&rows);
        body.apply_component_damage("cdu", "Body", 800, &rules);
        let wrecked = operate(&body, &rows);
        assert_eq!(wrecked.capacity_permille, 0);
        assert!(wrecked.offline.iter().any(|id| id == "cdu"));
        assert!(body.containment_breached("cdu"));

        let mut port = StudioEquipmentState::new(&rows);
        port.apply_component_damage("cdu", "feed", 800, &rules);
        let blocked = operate(&port, &rows);
        assert_eq!(port.published_capacity_permille("cdu"), Some(0));
        assert!(port.port_open("cdu", "products"));
        assert_eq!(blocked.capacity_permille, 0);

        let mut controls = StudioEquipmentState::new(&rows);
        controls.apply_component_damage("cdu", "Controls", 800, &rules);
        let slowed = operate(&controls, &rows);
        assert_eq!(controls.capacity_permille("cdu"), Some(900));
        assert_eq!(slowed.capacity_permille, 900);

        let mut support = StudioEquipmentState::new(&rows);
        support.apply_component_damage("cdu", "Support", 800, &rules);
        let blocked_bay = operate(&support, &rows);
        assert!(support.support_blocks_bay("cdu"));
        assert_eq!(blocked_bay.capacity_permille, 0);
        assert_eq!(operate(&StudioEquipmentState::new(&rows), &rows).capacity_permille, 1000);
    }

    #[test]
    fn newly_registered_refinery_uses_saved_feed_on_first_step() {
        use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
        use crate::economy::activation::IndustrialFacilityActivated;
        use crate::strategic::{SiteArchetype, SiteConstructionPhase};
        use crate::systems::sim_control::SimStepClock;

        let mut app = App::new();
        app.insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
            .insert_resource(SimStepClock {
                due: 1,
                ..Default::default()
            })
            .add_plugins(RefineryOperationPlugin)
            .add_systems(Update, register_resource_flow_nodes_system);
        app.world_mut()
            .resource_mut::<PendingRefineryFeeds>()
            .0
            .insert(1, CrudeGrade::LightSour);
        let site = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 1,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                BuildingDefinitionRef {
                    catalog_id: REFINERY_CATALOG_ID.into(),
                },
                IndustrialFacilityActivated,
            ))
            .id();

        app.update();

        let operation = app.world().get::<RefineryOperation>(site).unwrap();
        assert_eq!(operation.feed, CrudeGrade::LightSour);
        assert!(operation.missing.iter().any(|stage| stage == "hydrotreating"));
        assert!(app.world().resource::<PendingRefineryFeeds>().0.is_empty());
    }
}
