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
}

/// Player request on one equipment instance of a placed site.
#[derive(Message, Clone, Debug)]
pub struct StudioEquipmentCommand {
    pub site: Entity,
    pub instance_id: String,
    pub action: StudioEquipmentAction,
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
        })
    }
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
}

/// Reads player commands: Isolate/Restore go to the equipment request queue, Repair opens a job.
pub fn handle_studio_equipment_commands_system(
    mut commands: MessageReader<StudioEquipmentCommand>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut book: ResMut<StudioEquipmentRepairBook>,
    specs: Option<Res<EquipmentSpecBook>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(&StudioEquipmentState, &BuildingDefinitionRef)>,
) {
    for command in commands.read() {
        match command.action {
            StudioEquipmentAction::Isolate | StudioEquipmentAction::Restore => {
                queue.push(StudioEquipmentRequest {
                    site: command.site,
                    instance_id: command.instance_id.clone(),
                    kind: StudioEquipmentRequestKind::Isolate(command.action == StudioEquipmentAction::Isolate),
                    mark: None,
                });
            }
            StudioEquipmentAction::Repair => {
                let Ok((state, def_ref)) = sites.get(command.site) else { continue };
                let Some(health) = state.health(&command.instance_id) else { continue };
                let piece = registry.as_deref().and_then(|r| {
                    r.equipment_instances(&def_ref.catalog_id)
                        .iter()
                        .find(|i| i.instance_id == command.instance_id)
                        .map(|i| i.piece_id.as_str())
                });
                let (cost, labour) = match (specs.as_deref(), piece) {
                    (Some(specs), Some(piece)) => specs.install_totals([piece]),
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
        if let Some(job) = book.jobs.remove(&key) {
            queue.push(StudioEquipmentRequest {
                site: key.0,
                instance_id: key.1,
                kind: StudioEquipmentRequestKind::Repair(job.missing_permille),
                mark: None,
            });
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
}
