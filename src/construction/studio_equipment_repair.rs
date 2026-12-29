//! Player commands and repair jobs for authored equipment.
//!
//! UI sends [`StudioEquipmentCommand`]; this module turns them into requests for the single
//! writer of [`StudioEquipmentState`] (`apply_studio_equipment_requests_system`). Repair jobs
//! take real Steel and Machinery from the site's `ResourceFlowNode` before work starts, never
//! conjure stock, and never restore product inventory. Jobs are not saved: a reload drops them,
//! which is consistent because no material is consumed until a job is Working.
//!
//! `publish_studio_equipment_repair_demands_system` asks logistics to deliver the missing
//! material for waiting jobs.

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::economy::logistics::orders::model::{CargoKind, ConsumerKind, Priority};
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrderSiteId};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;

use super::building_definitions::BuildingDefinitionRegistry;
use super::studio_entrance::EquipmentSpecBook;
use super::studio_equipment_parts::{ComponentRule, EquipmentComponentsTable, PieceComponents};
use super::studio_equipment_state::{
    StudioEquipmentRequest, StudioEquipmentRequestKind, StudioEquipmentRequestQueue, StudioEquipmentState,
};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::resource_flow::ResourceFlowNode;
use crate::entities::types::p_enumz::ResourceType;

const FULL_HEALTH: u16 = 1000;
/// Game value: share of a piece's install cost paid as Steel for a full rebuild.
const STEEL_COST_SHARE: f32 = 0.5;
/// Game value: share of a piece's install cost paid as Machinery for a full rebuild.
const MACHINERY_COST_SHARE: f32 = 0.25;
const MACHINERY_TAG: &str = "Machinery";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioEquipmentAction {
    Isolate,
    Restore,
    Repair,
    Cancel,
}

/// Player request on one equipment instance of a placed site.
#[derive(Message, Clone, Debug)]
pub struct StudioEquipmentCommand {
    pub site: Entity,
    pub instance_id: String,
    pub action: StudioEquipmentAction,
    /// Named component for a single repair. Absent means the default order, or whole-piece repair.
    pub component: Option<String>,
}

impl StudioEquipmentCommand {
    #[must_use]
    pub fn new(site: Entity, instance_id: impl Into<String>, action: StudioEquipmentAction) -> Self {
        Self { site, instance_id: instance_id.into(), action, component: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepairJobState {
    WaitingMaterials,
    Working,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepairJob {
    /// Health permille this job restores when done.
    pub missing_permille: u16,
    /// Sim steps of work left.
    pub remaining_work: f32,
    pub steel_needed: f32,
    pub machinery_needed: f32,
    pub state: RepairJobState,
    /// Component this job restores. Absent on a whole-piece job.
    pub component: Option<String>,
    /// Later components of a default-order repair, already billed.
    pub follow: Vec<RepairJob>,
}

impl RepairJob {
    /// Scale a piece's install numbers by the missing share of health. `None` when nothing is missing.
    #[must_use]
    pub fn for_missing(health: u16, install_cost: f32, install_labour: f32) -> Option<Self> {
        let missing = FULL_HEALTH.saturating_sub(health);
        if missing == 0 {
            return None;
        }
        let share = f32::from(missing) / f32::from(FULL_HEALTH);
        Some(Self {
            missing_permille: missing,
            remaining_work: (install_labour * share).max(1.0),
            steel_needed: install_cost * STEEL_COST_SHARE * share,
            machinery_needed: install_cost * MACHINERY_COST_SHARE * share,
            state: RepairJobState::WaitingMaterials,
            component: None,
            follow: Vec::new(),
        })
    }

    /// Time and bill for the missing share of one component. `None` when it is already full.
    #[must_use]
    pub fn for_component(health: u16, rule: &ComponentRule) -> Option<Self> {
        let missing = FULL_HEALTH.saturating_sub(health);
        if missing == 0 {
            return None;
        }
        let share = f32::from(missing) / f32::from(FULL_HEALTH);
        Some(Self {
            missing_permille: missing,
            remaining_work: (rule.repair_s * share).max(1.0),
            steel_needed: rule.bill.steel * share,
            machinery_needed: rule.bill.machinery * share,
            state: RepairJobState::WaitingMaterials,
            component: Some(rule.label().to_owned()),
            follow: Vec::new(),
        })
    }
}

/// Damaged components, with the one that stopped the unit first.
#[must_use]
pub fn default_repair_order(state: &StudioEquipmentState, instance_id: &str, rules: &PieceComponents) -> Vec<String> {
    let mut damaged: Vec<String> = rules
        .components
        .iter()
        .filter(|rule| state.component_health(instance_id, rule.label()).unwrap_or(FULL_HEALTH) < FULL_HEALTH)
        .map(|rule| rule.label().to_owned())
        .collect();
    if let Some(stop) = state.stopped_by(instance_id) {
        if let Some(index) = damaged.iter().position(|name| name == &stop) {
            let first = damaged.remove(index);
            damaged.insert(0, first);
        }
    }
    damaged
}

fn jobs_for_order(
    state: &StudioEquipmentState,
    instance_id: &str,
    rules: &PieceComponents,
    order: &[String],
) -> Option<RepairJob> {
    let mut jobs = Vec::new();
    for name in order {
        let Some(rule) = rules.components.iter().find(|rule| rule.label() == name) else { continue };
        let health = state.component_health(instance_id, name).unwrap_or(FULL_HEALTH);
        if let Some(job) = RepairJob::for_component(health, rule) {
            jobs.push(job);
        }
    }
    let mut first = jobs.first()?.clone();
    first.follow = jobs.into_iter().skip(1).collect();
    Some(first)
}

/// Owner of repair jobs. Read through [`Self::job`]; write only via commands.
#[derive(Resource, Default)]
pub struct StudioEquipmentRepairBook {
    jobs: BTreeMap<(Entity, String), RepairJob>,
}

impl StudioEquipmentRepairBook {
    #[must_use]
    pub fn job(&self, site: Entity, instance_id: &str) -> Option<&RepairJob> {
        self.jobs.get(&(site, instance_id.to_owned()))
    }

    /// Start a job unless one already exists for the instance. Returns true when added.
    pub fn start(&mut self, site: Entity, instance_id: &str, job: RepairJob) -> bool {
        let key = (site, instance_id.to_owned());
        if self.jobs.contains_key(&key) {
            return false;
        }
        self.jobs.insert(key, job);
        true
    }

    /// Drop a job. Materials already taken stay spent; undelivered demand is no longer published.
    pub fn cancel(&mut self, site: Entity, instance_id: &str) -> Option<RepairJob> {
        self.jobs.remove(&(site, instance_id.to_owned()))
    }
}

/// Reads player commands: Isolate/Restore go to the equipment request queue, Repair opens a job.
pub fn handle_studio_equipment_commands_system(
    mut commands: MessageReader<StudioEquipmentCommand>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut book: ResMut<StudioEquipmentRepairBook>,
    specs: Option<Res<EquipmentSpecBook>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    table: Option<Res<EquipmentComponentsTable>>,
    sites: Query<(&StudioEquipmentState, &BuildingDefinitionRef, Option<&crate::construction::SiteEquipmentAdditions>)>,
) {
    for command in commands.read() {
        match command.action {
            StudioEquipmentAction::Isolate | StudioEquipmentAction::Restore => {
                let Ok((state, _, _)) = sites.get(command.site) else { continue };
                if state.controls_lost(&command.instance_id) {
                    continue;
                }
                queue.push(StudioEquipmentRequest {
                    site: command.site,
                    instance_id: command.instance_id.clone(),
                    kind: StudioEquipmentRequestKind::Isolate(command.action == StudioEquipmentAction::Isolate),
                    mark: None,
                });
            }
            StudioEquipmentAction::Cancel => {
                book.cancel(command.site, &command.instance_id);
            }
            StudioEquipmentAction::Repair => {
                let Ok((state, def_ref, added)) = sites.get(command.site) else { continue };
                let Some(health) = state.health(&command.instance_id) else { continue };
                let piece = state.piece_id(&command.instance_id).map(str::to_owned).or_else(|| {
                    registry.as_deref().and_then(|r| {
                        r.equipment_instances(&def_ref.catalog_id)
                            .iter()
                            .chain(added.into_iter().flat_map(|a| a.instances.iter()))
                            .find(|i| i.instance_id == command.instance_id)
                            .map(|i| i.piece_id.clone())
                    })
                });
                let rules = piece.as_deref().and_then(|piece| table.as_deref().and_then(|table| table.piece(piece)));
                if let Some(rules) = rules {
                    let order = if let Some(name) = command.component.as_deref() {
                        vec![name.to_owned()]
                    } else {
                        default_repair_order(state, &command.instance_id, rules)
                    };
                    if let Some(job) = jobs_for_order(state, &command.instance_id, rules, &order) {
                        book.start(command.site, &command.instance_id, job);
                    }
                    continue;
                }
                let (cost, labour) = match (specs.as_deref(), piece) {
                    (Some(specs), Some(piece)) => specs.install_totals([piece.as_str()]),
                    _ => (0, 0),
                };
                if let Some(job) = RepairJob::for_missing(health, cost as f32, labour as f32) {
                    book.start(command.site, &command.instance_id, job);
                }
            }
        }
    }
}

/// One due sim step of repair work. Materials are taken only from the site's own stock.
pub fn progress_studio_equipment_repairs_system(
    mut book: ResMut<StudioEquipmentRepairBook>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut nodes: Query<&mut ResourceFlowNode>,
) {
    let mut finished = Vec::new();
    let mut orphaned = Vec::new();
    for (key, job) in &mut book.jobs {
        let Ok(mut node) = nodes.get_mut(key.0) else {
            orphaned.push(key.clone());
            continue;
        };
        if job.state == RepairJobState::WaitingMaterials {
            let steel = node.inventory.get(&ResourceType::Steel).copied().unwrap_or(0.0);
            let machinery = node.buffer_by_tag.get(MACHINERY_TAG).copied().unwrap_or(0.0);
            if steel + 1e-4 < job.steel_needed || machinery + 1e-4 < job.machinery_needed {
                continue;
            }
            if job.steel_needed > 0.0 {
                node.inventory.insert(ResourceType::Steel, (steel - job.steel_needed).max(0.0));
            }
            if job.machinery_needed > 0.0 {
                node.buffer_by_tag.insert(MACHINERY_TAG.to_owned(), (machinery - job.machinery_needed).max(0.0));
            }
            job.state = RepairJobState::Working;
        }
        job.remaining_work -= 1.0;
        if job.remaining_work <= 0.0 {
            finished.push(key.clone());
        }
    }
    for key in orphaned {
        book.jobs.remove(&key);
    }
    for key in finished {
        if let Some(mut job) = book.jobs.remove(&key) {
            let kind = if let Some(component) = job.component.clone() {
                StudioEquipmentRequestKind::RepairComponent { component }
            } else {
                StudioEquipmentRequestKind::Repair(job.missing_permille)
            };
            queue.push(StudioEquipmentRequest {
                site: key.0,
                instance_id: key.1.clone(),
                kind,
                mark: None,
            });
            if !job.follow.is_empty() {
                let mut next = job.follow.remove(0);
                next.follow = job.follow;
                next.state = RepairJobState::WaitingMaterials;
                book.jobs.insert(key, next);
            }
        }
    }
}

/// What to send for one site given the last published need and the current one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemandChange {
    Keep,
    Publish,
    Retract,
}

/// Pure change detector: whole-unit need, `(steel, machinery)`. Nothing is sent when unchanged
/// and nothing is retracted that was never published.
#[must_use]
pub fn demand_change(prev: Option<(f32, f32)>, now: (f32, f32)) -> DemandChange {
    let whole = |v: (f32, f32)| (v.0.ceil() as u32, v.1.ceil() as u32);
    let prev = prev.map_or((0, 0), whole);
    let now = whole(now);
    if prev == now {
        DemandChange::Keep
    } else if now == (0, 0) {
        DemandChange::Retract
    } else {
        DemandChange::Publish
    }
}

impl StudioEquipmentRepairBook {
    /// Summed `(steel, machinery)` still missing per site, over jobs waiting for materials.
    fn waiting_needs(&self) -> BTreeMap<Entity, (f32, f32)> {
        let mut out: BTreeMap<Entity, (f32, f32)> = BTreeMap::new();
        for ((site, _), job) in &self.jobs {
            if job.state == RepairJobState::WaitingMaterials {
                let e = out.entry(*site).or_default();
                e.0 += job.steel_needed;
                e.1 += job.machinery_needed;
            }
        }
        out
    }
}

/// Ask logistics to deliver the Steel and Machinery that waiting repair jobs lack.
///
/// Placed sites are not `ConstructionSite`s, so the manifest path in `construction_demand.rs`
/// does not apply; this publishes the same `ConsumerKind::Construction` demand directly (the
/// order sim delivers into the site stock, which the plugin mirrors into `ResourceFlowNode`).
/// Only changes are sent; a site with no waiting job gets its demand retracted.
pub fn publish_studio_equipment_repair_demands_system(
    book: Res<StudioEquipmentRepairBook>,
    site_ids: Query<&LogisticsOrderSiteId>,
    mut sent: Local<BTreeMap<Entity, (f32, f32)>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let mut needs = book.waiting_needs();
    for site in sent.keys() {
        needs.entry(*site).or_default();
    }
    for (site, now) in needs {
        let change = demand_change(sent.get(&site).copied(), now);
        if change == DemandChange::Keep {
            continue;
        }
        let Ok(id) = site_ids.get(site) else {
            if !site_ids.contains(site) && now == (0.0, 0.0) {
                sent.remove(&site);
            }
            continue;
        };
        for (tag, amount) in [("Steel", now.0), ("Machinery", now.1)] {
            let units = amount.ceil() as u32;
            requests.write(LogisticsOrderRequest(if change == DemandChange::Retract || units == 0 {
                LogisticsOrderCommand::RetractDemand { site: id.0, cargo: CargoKind::new(tag) }
            } else {
                LogisticsOrderCommand::PublishDemand {
                    site: id.0,
                    cargo: CargoKind::new(tag),
                    consumer: ConsumerKind::Construction,
                    buffer_target: units,
                    reorder_point: units,
                    draw_rate_per_min: 0,
                    priority: Priority::Normal,
                }
            }));
        }
        if change == DemandChange::Retract {
            sent.remove(&site);
        } else {
            sent.insert(site, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::studio_equipment_state::{
        apply_studio_equipment_requests_system, StudioEquipmentInstance,
    };
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::HashMap;

    fn node(steel: f32, machinery: f32) -> ResourceFlowNode {
        ResourceFlowNode {
            catalog_id: "t".into(),
            inventory: HashMap::from([(ResourceType::Steel, steel)]),
            buffer_by_tag: HashMap::from([(MACHINERY_TAG.to_owned(), machinery)]),
            throughput_limit: 0.0,
            production: Vec::new(),
            consumption: Vec::new(),
            output_buffer_cap: 200.0,
        }
    }

    fn world_with(node: ResourceFlowNode) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        world.init_resource::<StudioEquipmentRepairBook>();
        let inst = StudioEquipmentInstance { instance_id: "a".into(), piece_id: "p".into(), x: 0, y: 0, turn: 0 };
        let mut state = StudioEquipmentState::new(&[inst]);
        state.apply_damage("a", 500);
        let site = world.spawn((state, node)).id();
        (world, site)
    }

    #[test]
    fn demand_change_sends_only_on_change() {
        assert_eq!(demand_change(None, (0.0, 0.0)), DemandChange::Keep);
        assert_eq!(demand_change(None, (25.0, 12.5)), DemandChange::Publish);
        assert_eq!(demand_change(Some((25.0, 12.5)), (24.6, 12.1)), DemandChange::Keep);
        assert_eq!(demand_change(Some((25.0, 12.5)), (50.0, 12.5)), DemandChange::Publish);
        assert_eq!(demand_change(Some((25.0, 12.5)), (0.0, 0.0)), DemandChange::Retract);
    }

    #[test]
    fn job_scales_with_missing_health() {
        assert!(RepairJob::for_missing(1000, 100.0, 10.0).is_none());
        let job = RepairJob::for_missing(500, 100.0, 10.0).unwrap();
        assert_eq!((job.missing_permille, job.remaining_work), (500, 5.0));
        assert_eq!((job.steel_needed, job.machinery_needed), (25.0, 12.5));
        assert_eq!(RepairJob::for_missing(999, 0.0, 0.0).unwrap().remaining_work, 1.0);
    }

    #[test]
    fn repair_waits_without_materials_then_completes() {
        let (mut world, site) = world_with(node(0.0, 0.0));
        let job = RepairJob::for_missing(500, 100.0, 2.0).unwrap();
        world.resource_mut::<StudioEquipmentRepairBook>().start(site, "a", job);
        let _ = world.run_system_once(progress_studio_equipment_repairs_system);
        let _ = world.run_system_once(apply_studio_equipment_requests_system);
        assert_eq!(world.get::<StudioEquipmentState>(site).unwrap().health("a"), Some(500));
        let book = world.resource::<StudioEquipmentRepairBook>();
        assert_eq!(book.job(site, "a").unwrap().state, RepairJobState::WaitingMaterials);
        {
            let mut n = world.get_mut::<ResourceFlowNode>(site).unwrap();
            n.inventory.insert(ResourceType::Steel, 30.0);
            n.buffer_by_tag.insert(MACHINERY_TAG.into(), 20.0);
        }
        for _ in 0..3 {
            let _ = world.run_system_once(progress_studio_equipment_repairs_system);
            let _ = world.run_system_once(apply_studio_equipment_requests_system);
        }
        assert_eq!(world.get::<StudioEquipmentState>(site).unwrap().health("a"), Some(1000));
        assert!(world.resource::<StudioEquipmentRepairBook>().job(site, "a").is_none());
        let n = world.get::<ResourceFlowNode>(site).unwrap();
        assert_eq!(n.inventory[&ResourceType::Steel], 5.0);
        assert_eq!(n.buffer_by_tag[MACHINERY_TAG], 7.5); // 20 on hand - 12.5 drawn
    }

    fn column() -> StudioEquipmentInstance {
        StudioEquipmentInstance { instance_id: "c".into(), piece_id: "cdu_column".into(), x: 0, y: 0, turn: 0 }
    }

    fn column_world(steel: f32, machinery: f32) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<StudioEquipmentRequestQueue>();
        world.init_resource::<StudioEquipmentRepairBook>();
        world.insert_resource(crate::construction::studio_equipment_parts::EquipmentComponentsTable::default());
        world.init_resource::<Messages<StudioEquipmentCommand>>();
        let mut state = StudioEquipmentState::new(&[column()]);
        let rules = crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("cdu_column")
            .unwrap()
            .clone();
        state.apply_component_damage("c", "Drive", 800, &rules);
        state.apply_component_damage("c", "Body", 100, &rules);
        let site = world
            .spawn((
                state,
                node(steel, machinery),
                crate::economy::activation::BuildingDefinitionRef { catalog_id: "industrial_fuel_refinery".into() },
            ))
            .id();
        (world, site)
    }

    fn send(world: &mut World, site: Entity, action: StudioEquipmentAction, component: Option<&str>) {
        world.write_message(StudioEquipmentCommand {
            site,
            instance_id: "c".into(),
            action,
            component: component.map(str::to_owned),
        });
        let _ = world.run_system_once(handle_studio_equipment_commands_system);
    }

    #[test]
    fn one_component_repair_debits_once_and_restarts_before_the_rest() {
        let (mut world, site) = column_world(0.0, 0.0);
        send(&mut world, site, StudioEquipmentAction::Repair, Some("Drive"));
        let job = world.resource::<StudioEquipmentRepairBook>().job(site, "c").unwrap().clone();
        assert_eq!(job.component.as_deref(), Some("Drive"));
        assert!(job.follow.is_empty());
        let _ = world.run_system_once(progress_studio_equipment_repairs_system);
        assert_eq!(
            world.resource::<StudioEquipmentRepairBook>().job(site, "c").unwrap().state,
            RepairJobState::WaitingMaterials
        );
        {
            let mut n = world.get_mut::<ResourceFlowNode>(site).unwrap();
            n.buffer_by_tag.insert(MACHINERY_TAG.into(), 10.0);
        }
        let work = job.remaining_work.ceil() as i32;
        for _ in 0..work {
            let _ = world.run_system_once(progress_studio_equipment_repairs_system);
            let _ = world.run_system_once(apply_studio_equipment_requests_system);
        }
        let state = world.get::<StudioEquipmentState>(site).unwrap();
        assert_eq!(state.component_health("c", "Drive"), Some(1000));
        assert!(state.component_health("c", "Body").unwrap() < 1000);
        assert_ne!(state.operating("c"), Some(crate::construction::studio_equipment_state::OperatingState::Offline));
        let machinery = world.get::<ResourceFlowNode>(site).unwrap().buffer_by_tag[MACHINERY_TAG];
        assert!((machinery - (10.0 - job.machinery_needed)).abs() < 1e-3);
        assert!(world.resource::<StudioEquipmentRepairBook>().job(site, "c").is_none());
    }

    #[test]
    fn default_order_restarts_sooner_than_list_order() {
        let (world, site) = column_world(40.0, 20.0);
        let state = world.get::<StudioEquipmentState>(site).unwrap();
        let rules = crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("cdu_column")
            .unwrap()
            .clone();
        let default = default_repair_order(state, "c", &rules);
        assert_eq!(default.first().map(String::as_str), Some("Drive"));
        let list: Vec<String> = rules.components.iter().map(|rule| rule.label().to_owned()).collect();
        assert_eq!(list.first().map(String::as_str), Some("Body"));
        let drive = RepairJob::for_component(state.component_health("c", "Drive").unwrap(), rules.components.iter().find(|r| r.label() == "Drive").unwrap()).unwrap();
        let body = RepairJob::for_component(state.component_health("c", "Body").unwrap(), rules.components.iter().find(|r| r.label() == "Body").unwrap()).unwrap();
        assert!(drive.remaining_work < body.remaining_work + drive.remaining_work);
        let mut listed = state.clone();
        listed.repair_component("c", "Body", &rules);
        assert_eq!(listed.operating("c"), Some(crate::construction::studio_equipment_state::OperatingState::Offline));
        let mut restarted = state.clone();
        restarted.repair_component("c", "Drive", &rules);
        assert_ne!(restarted.operating("c"), Some(crate::construction::studio_equipment_state::OperatingState::Offline));
    }

    #[test]
    fn cancel_drops_undelivered_demand() {
        let (mut world, site) = column_world(0.0, 0.0);
        send(&mut world, site, StudioEquipmentAction::Repair, Some("Drive"));
        assert!(world.resource::<StudioEquipmentRepairBook>().job(site, "c").is_some());
        send(&mut world, site, StudioEquipmentAction::Cancel, None);
        assert!(world.resource::<StudioEquipmentRepairBook>().job(site, "c").is_none());
        assert_eq!(world.get::<ResourceFlowNode>(site).unwrap().buffer_by_tag[MACHINERY_TAG], 0.0);
    }
}
