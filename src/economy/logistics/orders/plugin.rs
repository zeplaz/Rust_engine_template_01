//! Bevy adapter for the order sim (plan §2, LO-3).
//!
//! Sole writers:
//! - [`step_logistics_orders_system`] → [`LogisticsOrderSimRes`], [`LogisticsSiteRegistry`]
//! - [`publish_logistics_orders_snapshot_system`] → [`LogisticsOrdersSnapshotRes`]
//!
//! Player UI, AI and fronts write only [`LogisticsOrderRequest`] messages and read only the
//! snapshot. Any system can make an entity a logistics endpoint by inserting
//! [`LogisticsOrderSite`]; the adapter assigns a [`SiteId`] ([`LogisticsOrderSiteId`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::prelude::*;

use crate::economy::resource_flow::{
    node_slot_amount, resource_type_from_tag, AcceptedReleaseEvent, AcceptedReleaseInbox,
    CanonicalSlot, ContentsReleaseQueue, PlantContentsBook, ResourceFlowNode, SlotBalance,
};
use crate::strategic::ConstructionSite;
use crate::entities::production::core::{
    LogisticsSiteRoot, ManufacturingNode, ManufacturingOutputBuffers,
};
use crate::entities::types::p_enumz::ResourceType;
use crate::systems::sim_control::{SimControlSystemSet, SimStepClock};

use super::fleet_arrival::HandLaidFirstYard;
use super::model::{CargoClassMask, CargoKind, OwnerId, SiteId};
use super::sim::{CommandOutcome, LogisticsOrderCommand, LogisticsOrderSim, SimConfig};
use super::snapshot::{LogisticsOrdersSnapshot, SiteMeta, SiteRole};
use super::persistence::{
    read_logistics_orders_overlay, saved_site_matches, write_logistics_orders_overlay,
    LogisticsOrdersSave, SavedSite, LOGISTICS_ORDERS_SAVE_SCHEMA,
};
use super::travel::SiteDistanceTravel;

/// Aggregate-tier order-sim step cadence (period 2; EXEC-01 phase 0 — even ticks vs pressure odd).
pub const LOGISTICS_ORDER_AGGREGATE_PERIOD: u64 = 2;
pub const LOGISTICS_ORDER_AGGREGATE_PHASE: u64 = 0;

/// Marks an entity as an order endpoint. Insert from any lane (fronts, construction, depots).
///
/// Position: `position_m` when set, else the entity's `Transform` translation XZ, which must be
/// in **metres** (16 m per tile, as `economy::site_placement::site_world_position` writes).
#[derive(Component, Clone, Debug, PartialEq, Default)]
pub struct LogisticsOrderSite {
    pub name: String,
    pub owner: OwnerId,
    pub role: SiteRole,
    /// Explicit world XZ in metres (for endpoints without a metre-space `Transform`).
    pub position_m: Option<[f32; 2]>,
}

/// Assigned by the adapter once the site is registered with the sim.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogisticsOrderSiteId(pub SiteId);

/// The only write path into the order sim (player UI, AI, fronts).
#[derive(Message, Clone, Debug, PartialEq)]
pub struct LogisticsOrderRequest(pub LogisticsOrderCommand);

/// Owner of the sim state. Read it only for tests/diagnostics — UI reads the snapshot.
///
/// One order-sim tick per [`SimStepClock`] step (one simulated second).
#[derive(Resource, Debug)]
pub struct LogisticsOrderSimRes {
    pub sim: LogisticsOrderSim,
    /// Outcomes of the last applied requests (most recent last, capped).
    pub last_outcomes: Vec<CommandOutcome>,
}

impl Default for LogisticsOrderSimRes {
    fn default() -> Self {
        Self {
            sim: LogisticsOrderSim::new(SimConfig::default()),
            last_outcomes: Vec::new(),
        }
    }
}

/// Entity ↔ site map plus placement for travel and snapshot.
#[derive(Resource, Debug, Default)]
pub struct LogisticsSiteRegistry {
    pub by_entity: HashMap<Entity, SiteId>,
    pub entity_of: BTreeMap<SiteId, Entity>,
    pub meta: BTreeMap<SiteId, SiteMeta>,
    pub travel: SiteDistanceTravel,
    next: u32,
    /// Saved sites awaiting their endpoint entity after a load (rebind by name/owner/role/tile).
    pub pending_rebind: Vec<SavedSite>,
    /// Frames left before unclaimed saved sites are removed from the sim.
    pub rebind_frames_left: u32,
    /// Bumped on every registry mutation (snapshot rebuild fingerprint).
    pub revision: u64,
    /// Load epoch: navigation invalidates transient vehicle results after successful restore.
    pub restore_epoch: u64,
}

/// Frames a loaded save waits for its endpoints to re-register (~10 s at 60 fps).
pub const REBIND_GRACE_FRAMES: u32 = 600;

impl LogisticsSiteRegistry {
    #[must_use]
    pub fn site_of(&self, entity: Entity) -> Option<SiteId> {
        self.by_entity.get(&entity).copied()
    }
}

/// Faction slot that owns the entity this is attached to (a construction-site owner, a hub).
/// Endpoints created for an entity take their logistics owner from it; no slot means the player.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactionSlot(pub u8);

/// Stock a depot starts with when it first registers: `(cargo, units)` in the cargo's own unit
/// (tonnes for bulk, m3 for liquids). Data-defined by the faction start config.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DepotStartingStock(pub Vec<(String, u32)>);

/// Fleet a depot starts with instead of the global [`DepotFleetSeed`]:
/// `(class_mask, capacity_units, speed_mps, count)`. It arrives once the depot has its truck yard
/// ([`super::fleet_arrival`]).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DepotStartingFleet(pub Vec<(CargoClassMask, u32, f32, u32)>);

/// Trains a freight yard starts with (RD-7): `(count, wagons)`, applied once when the yard first
/// registers. Wagon load and speed come from `road_tiers.ron` `rail`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct YardStartingTrains(pub u32, pub u8);

pub(super) fn owner_of(slots: &Query<&FactionSlot>, entity: Entity) -> OwnerId {
    slots.get(entity).map_or(OwnerId::PLAYER, |s| OwnerId(s.0))
}

/// Starting vehicles granted to each newly registered depot.
///
/// Interim until vehicle production feeds the pool (plan LO-5); `AddVehicle` requests work any time.
/// Given at once: these depots (built hubs, tools) are placed by a transform and never get a yard.
#[derive(Resource, Clone, Debug)]
pub struct DepotFleetSeed {
    pub enabled: bool,
    /// `(class_mask, capacity_units, speed_mps, count)`.
    pub vehicles: Vec<(CargoClassMask, u32, f32, u32)>,
}

impl Default for DepotFleetSeed {
    fn default() -> Self {
        Self {
            enabled: true,
            vehicles: vec![
                // 10 t box trucks at ~43 km/h.
                (CargoClassMask::FREIGHT, 10, 12.0, 4),
                // 20 m³ tanker at ~40 km/h.
                (CargoClassMask::TANKER, 20, 11.0, 1),
                // 12-seat troop transport at ~54 km/h.
                (CargoClassMask::TROOP, 12, 15.0, 1),
            ],
        }
    }
}

#[derive(Resource, Debug, Default, Clone)]
pub struct LogisticsOrdersSnapshotRes(pub LogisticsOrdersSnapshot);

/// Last order-sim on-hand written from a plant's [`ResourceFlowNode`] buffer, per `(site, tag)`.
///
/// Sole writer: [`apply_logistics_order_requests_system`] (via [`bridge_plant_stock`]).
/// The second field holds plant sites restored by a load and not yet bridged: their saved
/// stock replaces what the plant holds, instead of being added to it.
#[derive(Resource, Debug, Default, Clone)]
pub struct PlantStockMirror(pub BTreeMap<(SiteId, CargoKind), u32>, pub BTreeSet<SiteId>);

/// Mirror-delta reconcile for one plant buffer (plan LO-5b).
///
/// The node buffer is the physical warehouse. Order-sim changes since the last mirror
/// (deliveries add, pickups subtract) are applied to it as a delta; the sim then re-reads
/// the whole units on hand. First contact pushes any pre-existing sim stock into the node.
/// Returns `(node_amount, sim_on_hand, mirror)`.
#[must_use]
pub fn reconcile_plant_stock(node_amount: f32, sim_on_hand: u32, last_mirror: Option<u32>) -> (f32, u32, u32) {
    let delta = i64::from(sim_on_hand) - i64::from(last_mirror.unwrap_or(0));
    let node = (f64::from(node_amount.max(0.0)) + delta as f64).max(0.0) as f32;
    let whole = node.floor().min(u32::MAX as f32) as u32;
    (node, whole, whole)
}

/// Where a cargo tag physically lives on a [`ResourceFlowNode`]: typed resources (`Concrete`,
/// `Steel`, `Fuel`, ...) in `inventory`, designer tags (`Cement`, `Gravel`, ...) in `buffer_by_tag`.
#[derive(Clone, PartialEq, Eq, Hash)]
enum NodeSlot {
    Tag(String),
    Typed(ResourceType),
}

impl NodeSlot {
    fn of(tag: &str) -> Self {
        resource_type_from_tag(tag).map_or_else(|| Self::Tag(tag.to_string()), Self::Typed)
    }

    fn amount(&self, node: &ResourceFlowNode) -> f32 {
        match self {
            Self::Tag(t) => node.buffer_by_tag.get(t).copied().unwrap_or(0.0),
            Self::Typed(rt) => node.inventory.get(rt).copied().unwrap_or(0.0),
        }
    }

    fn set(&self, node: &mut ResourceFlowNode, value: f32) {
        match self {
            Self::Tag(t) => {
                node.buffer_by_tag.insert(t.clone(), value);
            }
            Self::Typed(rt) => {
                node.inventory.insert(*rt, value);
            }
        }
    }
}

/// Reconcile every plant site's buffers with the order sim (sole caller: apply_logistics_order_requests_system).
///
/// Tags that alias one typed resource (`Fuel` / `Diesel`) share a slot; the first tag the node
/// itself names (production, consumption, buffer) is the one the order sim sees.
pub fn bridge_plant_stock(
    sim: &mut LogisticsOrderSim,
    registry: &LogisticsSiteRegistry,
    mirror: &mut PlantStockMirror,
    nodes: &mut Query<&mut ResourceFlowNode>,
) {
    for (&site, meta) in &registry.meta {
        if meta.role != SiteRole::Plant {
            continue;
        }
        let Some(&entity) = registry.entity_of.get(&site) else {
            continue;
        };
        let Ok(mut node) = nodes.get_mut(entity) else {
            continue;
        };
        let mut buffer_tags: Vec<String> = node.buffer_by_tag.keys().cloned().collect();
        buffer_tags.sort();
        let candidates: Vec<String> = node
            .production
            .iter()
            .chain(node.consumption.iter())
            .map(|r| r.tag.clone())
            .chain(buffer_tags)
            .chain(
                sim.stock
                    .entries
                    .keys()
                    .filter(|(s, _)| *s == site)
                    .map(|(_, c)| c.0.clone()),
            )
            .collect();
        let mut slots: Vec<(String, NodeSlot)> = Vec::new();
        for tag in candidates {
            let slot = NodeSlot::of(&tag);
            if !slots.iter().any(|(_, s)| *s == slot) {
                slots.push((tag, slot));
            }
        }
        for (tag, slot) in slots {
            let cargo = match &slot {
                NodeSlot::Typed(ResourceType::Diesel) => CargoKind::new("Diesel"),
                _ => CargoKind::new(tag),
            };
            let key = (site, cargo.clone());
            let node_amount = slot.amount(&node);
            let sim_on_hand = sim.stock.get(site, &cargo).on_hand;
            let last = mirror.0.get(&key).copied();
            if last == Some(sim_on_hand) && node_amount.floor() as u32 == sim_on_hand {
                continue;
            }
            // First contact: a node that already holds stock is authoritative. An empty node
            // still accepts a pre-existing order copy. A restored plant rebases from the node.
            let base = last.or_else(|| {
                if mirror.1.contains(&site) {
                    Some(node_amount.max(0.0).floor() as u32)
                } else if node_amount > 0.0 {
                    Some(sim_on_hand)
                } else {
                    None
                }
            });
            let (node_new, sim_new, mirror_new) = reconcile_plant_stock(node_amount, sim_on_hand, base);
            if (node_new - node_amount).abs() > f32::EPSILON {
                slot.set(&mut node, node_new);
            }
            if sim_new != sim_on_hand {
                sim.apply(LogisticsOrderCommand::SetStock {
                    site,
                    cargo: cargo.clone(),
                    on_hand: sim_new,
                });
            }
            mirror.0.insert(key, mirror_new);
            if sim_new < sim.stock.get(site, &cargo).reserved_out {
                sim.trim_unpicked_reservations(site, &cargo, sim_new);
            }
        }
    }
}

fn publish_canonical_slot(
    sim: &mut LogisticsOrderSim,
    site: SiteId,
    cargo: &CargoKind,
    node_amount: f32,
    mirror: &mut PlantStockMirror,
) {
    let whole = node_amount.max(0.0).floor().min(u32::MAX as f32) as u32;
    if sim.stock.get(site, cargo).on_hand != whole {
        sim.apply(LogisticsOrderCommand::SetStock {
            site,
            cargo: cargo.clone(),
            on_hand: whole,
        });
    }
    mirror.0.insert((site, cargo.clone()), whole);
    if whole < sim.stock.get(site, cargo).reserved_out {
        sim.trim_unpicked_reservations(site, cargo, whole);
    }
}

fn cargo_for_slot(slot: &CanonicalSlot) -> CargoKind {
    match slot {
        CanonicalSlot::Typed(ResourceType::Diesel) => CargoKind::new("Diesel"),
        CanonicalSlot::Typed(resource) => CargoKind::new(format!("{resource:?}")),
        CanonicalSlot::Tag(tag) => CargoKind::new(tag.clone()),
    }
}

/// After the order delta is bridged, settle pending releases and republish surviving stock.
pub fn settle_contents_releases_system(
    mut book: ResMut<PlantContentsBook>,
    mut requests: Option<ResMut<ContentsReleaseQueue>>,
    mut inbox: ResMut<AcceptedReleaseInbox>,
    mut nodes: Query<(&ConstructionSite, &mut ResourceFlowNode)>,
    registry: Res<LogisticsSiteRegistry>,
    mut sim: ResMut<LogisticsOrderSimRes>,
    mut mirror: ResMut<PlantStockMirror>,
) {
    for (site, node) in &nodes {
        let keys: Vec<(u64, CanonicalSlot)> = book
            .slots
            .keys()
            .filter(|(owner, _)| *owner == site.site_id)
            .cloned()
            .collect();
        for key in keys {
            if book.blocked.contains(&key) {
                continue;
            }
            let physical = node_slot_amount(&node, &key.1);
            if let Some(balance) = book.slots.get_mut(&key) {
                let _ = balance.follow_physical(physical);
            }
        }
    }
    let mut logistics_of = BTreeMap::new();
    for (&sid, &entity) in &registry.entity_of {
        if let Ok((site, _)) = nodes.get(entity) {
            logistics_of.insert(site.site_id, sid);
        }
    }
    let pending = requests.as_mut().map(|queue| queue.drain()).unwrap_or_default();
    for queued in pending {
        let mut matched = false;
        for (site, mut node) in &mut nodes {
            if site.site_id != queued.site_id {
                continue;
            }
            matched = true;
            let key = (queued.site_id, queued.slot.clone());
            if book.blocked.contains(&key) {
                bevy::log::warn!("contents release blocked: inconsistent stock at site {}", queued.site_id);
                break;
            }
            let Some(balance) = book.slots.get_mut(&key) else {
                bevy::log::warn!("contents release with unknown placement at site {}", queued.site_id);
                break;
            };
            let replay = balance.has_receipt(&queued.request.compartment, queued.request.incident.sequence);
            match balance.release(&queued.request, Some(&mut node)) {
                Ok(receipt) => {
                    book.closed.insert((queued.site_id, queued.request.compartment.0.clone()));
                    book.breached.insert((queued.site_id, queued.request.compartment.0.clone()));
                    if receipt.accepted > 0.0 && !replay {
                        inbox.pending.push(AcceptedReleaseEvent {
                            receipt,
                            site_id: queued.site_id,
                            slot: queued.slot.clone(),
                            tile: queued.tile,
                            place_m: queued.place_m,
                            escape: queued.escape,
                        });
                        if let Some(&logistics) = logistics_of.get(&queued.site_id) {
                            let cargo = cargo_for_slot(&queued.slot);
                            let amount = node_slot_amount(&node, &queued.slot);
                            publish_canonical_slot(&mut sim.sim, logistics, &cargo, amount, &mut mirror);
                        }
                    }
                }
                Err(why) => {
                    bevy::log::warn!("contents release rejected at site {}: {why:?}", queued.site_id);
                }
            }
            break;
        }
        if !matched {
            bevy::log::warn!("contents release for unknown site {}", queued.site_id);
        }
    }
}

/// Take the player's product changes into the contents book.
pub fn apply_tank_product_requests_system(
    mut requests: MessageReader<crate::economy::resource_flow::TankProductRequest>,
    mut book: ResMut<PlantContentsBook>,
    sites: Query<(&ConstructionSite, &ResourceFlowNode)>,
) {
    for ask in requests.read() {
        let taken = sites
            .get(ask.site)
            .is_ok_and(|(site, node)| book.request_product(site.site_id, node, &ask.instance_id, &ask.product));
        if !taken {
            bevy::log::warn!("tank product change refused: {} to {:?}", ask.instance_id, ask.product);
        }
    }
}

/// Partition known plant stock onto authored storage identities.
pub fn allocate_plant_contents_system(
    mut book: ResMut<PlantContentsBook>,
    clock: Option<Res<SimStepClock>>,
    nodes: Query<(
        &ConstructionSite,
        &ResourceFlowNode,
        Option<&crate::construction::studio_equipment_state::StudioEquipmentState>,
        Option<&crate::economy::activation::BuildingDefinitionRef>,
        Option<&crate::construction::SiteEquipmentAdditions>,
    )>,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
) {
    let Some(registry) = registry else {
        return;
    };
    for (site, node, equipment, def, added) in &nodes {
        let Some(def) = def else {
            continue;
        };
        let instances = crate::construction::site_instances(registry.equipment_instances(&def.catalog_id), added);
        use crate::economy::resource_flow::{storage_role_for_piece, CompartmentId, StorageRole};
        let mut product_tanks: Vec<String> = instances
            .iter()
            .filter(|i| storage_role_for_piece(&i.piece_id) == Some(StorageRole::Product))
            .map(|i| i.instance_id.clone())
            .collect();
        product_tanks.sort();
        book.assign_product_tanks(site.site_id, node, &product_tanks);
        book.pump_changing_tanks(site.site_id, clock.as_deref().map_or(0.0, |c| c.due as f32));
        if let Some(equipment) = equipment {
            book.reopen_repaired(site.site_id, |tank| !equipment.containment_breached(tank));
        }
        let mut by_slot: BTreeMap<CanonicalSlot, Vec<(CompartmentId, f32)>> = BTreeMap::new();
        for instance in &instances {
            if let Some(slot) = book.slot_of_tank(site.site_id, &instance.instance_id, &instance.piece_id) {
                by_slot.entry(slot).or_default().push((CompartmentId(instance.instance_id.clone()), 1.0));
            }
        }
        // A product that lost its last tank (an older save) goes back to unplaced stock.
        let emptied = book.slots.keys().filter(|(owner, slot)| *owner == site.site_id && !by_slot.contains_key(slot));
        for (_, slot) in emptied.cloned().collect::<Vec<_>>() {
            by_slot.insert(slot, Vec::new());
        }
        for (slot, tanks) in by_slot {
            let key = (site.site_id, slot.clone());
            if book.blocked.contains(&key) {
                continue;
            }
            // Breached, shut-off and changing tanks take nothing new.
            let closed: BTreeSet<_> = tanks
                .iter()
                .filter(|(id, _)| {
                    let tank = (site.site_id, id.0.clone());
                    book.closed.contains(&tank)
                        || book.changing.contains_key(&tank)
                        || equipment.is_some_and(|e| e.is_isolated(&id.0) || e.containment_breached(&id.0))
                })
                .map(|(id, _)| id.clone())
                .collect();
            let physical = node_slot_amount(node, &slot);
            let balance = book.slots.entry(key).or_insert_with(|| SlotBalance::unknown(site.site_id, 1, slot, physical));
            if balance.follow_physical(physical).is_ok() {
                balance.place(&tanks, &closed);
            }
        }
    }
}

/// P2 — push [`ManufacturingOutputBuffers`] into order-sim plant stock (discrete UAS / munitions).
pub fn bridge_mfg_output_stock(
    sim: &mut LogisticsOrderSim,
    registry: &LogisticsSiteRegistry,
    mirror: &mut PlantStockMirror,
    buffers: &mut Query<&mut ManufacturingOutputBuffers>,
) {
    for (&site, meta) in &registry.meta {
        if meta.role != SiteRole::Plant {
            continue;
        }
        let Some(&entity) = registry.entity_of.get(&site) else {
            continue;
        };
        let Ok(mut buf) = buffers.get_mut(entity) else {
            continue;
        };
        let mut tags: Vec<String> = buf.amounts.keys().cloned().collect();
        for (s, c) in sim.stock.entries.keys() {
            if *s == site {
                tags.push(c.0.clone());
            }
        }
        tags.sort();
        tags.dedup();
        for tag in tags {
            if crate::entities::production::core::is_deployable_staging_buffer_tag(&tag) {
                continue; // deployables stay on ledger haul
            }
            let cargo = CargoKind::new(tag.clone());
            let key = (site, cargo.clone());
            let node_amount = buf.get(&tag);
            let sim_on_hand = sim.stock.get(site, &cargo).on_hand;
            let last = mirror.0.get(&key).copied();
            if last == Some(sim_on_hand) && node_amount.floor() as u32 == sim_on_hand {
                continue;
            }
            let base = last.or_else(|| mirror.1.contains(&site).then(|| node_amount.max(0.0).floor() as u32));
            let (node_new, sim_new, mirror_new) = reconcile_plant_stock(node_amount, sim_on_hand, base);
            if (node_new - node_amount).abs() > f32::EPSILON {
                let cur = buf.get(&tag);
                if node_new > cur {
                    buf.credit(&tag, node_new - cur);
                } else if node_new < cur {
                    buf.debit(&tag, cur - node_new);
                }
            }
            if sim_new != sim_on_hand {
                sim.apply(LogisticsOrderCommand::SetStock {
                    site,
                    cargo,
                    on_hand: sim_new,
                });
            }
            mirror.0.insert(key, mirror_new);
        }
    }
}

/// Snapshot the live order state for a save.
#[must_use]
pub fn capture_logistics_orders_save(
    res: &LogisticsOrderSimRes,
    registry: &LogisticsSiteRegistry,
) -> LogisticsOrdersSave {
    capture_logistics_orders_save_with_mirror(res, registry, &PlantStockMirror::default())
}

/// Capture order state together with the last published plant mirror.
#[must_use]
pub fn capture_logistics_orders_save_with_mirror(
    res: &LogisticsOrderSimRes,
    registry: &LogisticsSiteRegistry,
    mirror: &PlantStockMirror,
) -> LogisticsOrdersSave {
    let mut sites: Vec<SavedSite> = registry
        .meta
        .iter()
        .map(|(&id, meta)| SavedSite::from_meta(id, meta))
        .collect();
    // Sites still waiting for a rebind keep their saved identity.
    sites.extend(registry.pending_rebind.iter().cloned());
    sites.sort_by_key(|s| s.id);
    LogisticsOrdersSave {
        schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA,
        sim: res.sim.clone(),
        sites,
        plant_stock_mirror: mirror.0.clone(),
    }
}

/// Replace live order state with a save. Endpoint entities must re-register afterwards
/// (the hydrate system strips their [`LogisticsOrderSiteId`]); they rebind to saved ids.
pub fn install_logistics_orders_save(
    res: &mut LogisticsOrderSimRes,
    registry: &mut LogisticsSiteRegistry,
    mirror: &mut PlantStockMirror,
    mut save: LogisticsOrdersSave,
    managed_roads: bool,
) -> Result<(), String> {
    if save.schema_version != LOGISTICS_ORDERS_SAVE_SCHEMA { return Err(format!("unexpected logistics schema {}", save.schema_version)); }
    super::persistence::normalize_legacy_road_positions(&mut save.sim, managed_roads)?;
    res.sim = save.sim;
    res.sim.migrate_legacy_cargo_tags();
    registry.by_entity.clear();
    registry.entity_of.clear();
    registry.meta.clear();
    registry.travel.positions.clear();
    let max_saved = save.sites.iter().map(|s| s.id.0).max().unwrap_or(0);
    let max_sim = res.sim.sites.keys().map(|s| s.0).max().unwrap_or(0);
    registry.next = max_saved.max(max_sim);
    registry.pending_rebind = save.sites;
    registry.rebind_frames_left = REBIND_GRACE_FRAMES;
    registry.revision += 1;
    registry.restore_epoch = registry.restore_epoch.wrapping_add(1);
    if save.plant_stock_mirror.is_empty() {
        // Legacy save: rebase copies from physical stock after rebind. Do not invent a transfer.
        mirror.0.clear();
        mirror.1 = registry.pending_rebind.iter().filter(|s| s.role == SiteRole::Plant).map(|s| s.id).collect();
    } else {
        mirror.0 = save.plant_stock_mirror;
        let published: BTreeSet<SiteId> = mirror.0.keys().map(|(site, _)| *site).collect();
        mirror.1 = registry
            .pending_rebind
            .iter()
            .filter(|s| s.role == SiteRole::Plant && !published.contains(&s.id))
            .map(|s| s.id)
            .collect();
    }
    Ok(())
}

/// Tracks the once-per-bundle-dir hydrate, mirroring the transport/utility overlays.
#[derive(Resource, Debug, Default)]
pub struct LogisticsOrdersHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
    /// A play load happened and the requests still queued for the old world are not dropped yet.
    pub drop_queued_requests: bool,
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum LogisticsOrdersSet {
    TagSites,
    Step,
    Snapshot,
}

pub struct LogisticsOrdersPlugin;

impl Plugin for LogisticsOrdersPlugin {
    fn build(&self, app: &mut App) {
        crate::systems::sim_control::ensure_sim_step_clock(app);
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<DepotFleetSeed>()
            .init_resource::<LogisticsOrdersSnapshotRes>()
            .init_resource::<PlantStockMirror>()
            .init_resource::<PlantContentsBook>()
            .init_resource::<AcceptedReleaseInbox>()
            .init_resource::<ContentsReleaseQueue>()
            .init_resource::<LogisticsOrdersHydrateState>()
            .init_resource::<super::cargo_registry::CargoKindRegistry>()
            .init_resource::<super::construction_demand::ConstructionDemandBook>()
            .init_resource::<super::plant_demand::PlantDemandBook>()
            .init_resource::<super::plant_demand::DepotStockDemandBook>()
            .init_resource::<super::auto_supply::AutoSupplyPolicy>()
            .init_resource::<super::fleet_growth::FleetGrowthPolicy>()
            .init_resource::<super::sim::machines::MachineSpecs>()
            .add_systems(Startup, super::sim::machines::load_machine_specs_system)
            .init_resource::<super::sim::flood_shelter::FloodShelterTuning>()
            .add_systems(Startup, super::sim::flood_shelter::load_flood_shelter_tuning_system)
            .init_resource::<super::weather_haul::HaulWeatherDump>()
            .init_resource::<super::stuck_watchdog::TruckStuckTuning>()
            .init_resource::<super::stuck_watchdog::TruckStuckBook>()
            .init_resource::<super::travel::LegReplanRequests>()
            .init_resource::<crate::systems::navigation::LogisticsCostForecastBook>()
            .add_message::<LogisticsOrderRequest>()
            .add_message::<crate::economy::resource_flow::TankProductRequest>()
            .add_systems(Startup, super::cargo_registry::load_cargo_kind_registry_on_startup)
            .configure_sets(
                Update,
                (
                    LogisticsOrdersSet::TagSites,
                    LogisticsOrdersSet::Step
                        .after(LogisticsOrdersSet::TagSites)
                        .after(SimControlSystemSet::AdvanceSimTick)
                        .after(crate::io::save::try_hydrate_facility_buffers_on_bundle_dir),
                    LogisticsOrdersSet::Snapshot.after(LogisticsOrdersSet::Step),
                ),
            )
            .add_systems(
                Update,
                (
                    try_hydrate_logistics_orders_overlay_on_bundle_dir,
                    (
                        tag_logistics_hubs_as_order_sites,
                        tag_flow_facilities_as_order_sites,
                        tag_freight_yards_as_order_sites,
                        super::fire_station::tag_fire_stations_as_order_sites,
                        super::fire_station::lay_out_fire_stations_system,
                        super::fire_station::place_station_exits_system,
                        (super::road_depot::lay_out_road_depots_system, super::road_depot::tag_road_depots_as_order_sites).chain(),
                        grant_yard_handover_trains,
                        super::fire_station::staff_fire_stations_system,
                        tag_mfg_facilities_as_order_sites,
                        super::construction_demand::tag_construction_sites_as_order_sites,
                    ),
                )
                    .chain()
                    .in_set(LogisticsOrdersSet::TagSites),
            )
            .add_systems(
                Update,
                reset_logistics_orders_hydrate_on_play_load
                    .after(crate::io::save::drain_play_load_pending_system)
                    .before(crate::io::save::apply_play_hydrate_reset_b_system)
                    .before(try_hydrate_logistics_orders_overlay_on_bundle_dir),
            )
            .add_systems(
                Update,
                (
                    reset_demand_book_on_play_load::<super::construction_demand::ConstructionDemandBook>,
                    reset_demand_book_on_play_load::<super::plant_demand::PlantDemandBook>,
                    reset_demand_book_on_play_load::<super::plant_demand::DepotStockDemandBook>,
                )
                    .after(crate::io::save::drain_play_load_pending_system)
                    .before(crate::io::save::apply_play_hydrate_reset_b_system)
                    .before(try_hydrate_logistics_orders_overlay_on_bundle_dir),
            )
            .add_systems(
                Update,
                write_logistics_orders_overlay_on_save_flush
                    .after(LogisticsOrdersSet::Step)
                    .before(crate::io::save::flush_dirty_chunk_save_queue),
            )
            .add_systems(
                Update,
                (
                    crate::systems::navigation::sync_logistics_cost_forecast
                        .after(crate::systems::chunk_environment_set::ChunkEnvironmentSet::Weather),
                    super::weather_haul::sync_haul_weather_mul_system
                        .after(crate::systems::navigation::sync_logistics_cost_forecast),
                    super::haul_amplify::sync_haul_amplify_mul_system,
                    super::vehicle_fire::apply_order_sim_vehicle_fire_system
                        .after(super::weather_haul::sync_haul_weather_mul_system),
                    super::vehicle_fire::mark_hot_wrecks_system
                        .after(super::vehicle_fire::apply_order_sim_vehicle_fire_system)
                        .before(super::wrecks::publish_road_narrows_system),
                    super::vehicle_blast::apply_order_sim_vehicle_blast_system
                        .after(super::weather_haul::sync_haul_weather_mul_system),
                    super::vehicle_flood::apply_order_sim_vehicle_flood_system
                        .after(super::weather_haul::sync_haul_weather_mul_system),
                    super::sim::flood_shelter::send_trucks_to_flood_shelter_system
                        .after(super::vehicle_flood::apply_order_sim_vehicle_flood_system),
                    super::vehicle_blast::report_truck_part_losses_system
                        .after(super::vehicle_blast::apply_order_sim_vehicle_blast_system),
                    super::vehicle_flood::report_vehicle_flood_losses_system
                        .after(super::vehicle_flood::apply_order_sim_vehicle_flood_system),
                    (
                        sync_logistics_order_sites_system,
                        super::access::publish_order_site_access_system,
                        drop_queued_requests_on_play_load_system,
                        super::sim::machines::sync_machine_yards_system,
                        apply_logistics_order_requests_system,
                        (apply_tank_product_requests_system, allocate_plant_contents_system).chain(),
                        settle_contents_releases_system,
                        super::sim::machines::publish_machine_stops_system,
                        super::fleet_arrival::arrive_waiting_fleets_system,
                        super::fleet_arrival::report_waiting_trucks_system,
                        super::yard_surface::sync_paved_yards_system,
                        super::yard_surface::sync_works_yards_system,
                        super::wrecks::publish_road_narrows_system,
                        step_logistics_orders_system,
                        super::stuck_watchdog::truck_stuck_watchdog_system,
                    )
                        .chain()
                        .after(super::weather_haul::sync_haul_weather_mul_system)
                        .after(super::haul_amplify::sync_haul_amplify_mul_system)
                        .after(super::vehicle_fire::apply_order_sim_vehicle_fire_system)
                        .after(super::vehicle_blast::apply_order_sim_vehicle_blast_system)
                        .after(super::vehicle_flood::apply_order_sim_vehicle_flood_system)
                        .after(super::sim::flood_shelter::send_trucks_to_flood_shelter_system),
                )
                    .in_set(LogisticsOrdersSet::Step),
            )
            .add_systems(
                Update,
                (
                    publish_logistics_orders_snapshot_system,
                    super::construction_demand::sync_construction_site_demands_system,
                    super::plant_demand::sync_plant_input_demands_system,
                    super::plant_demand::sync_depot_stock_demands_system,
                    super::auto_supply::unattended_player_auto_supply_system,
                    super::auto_supply::auto_supply_unserved_system,
                    super::fleet_growth::grow_depot_fleets_system,
                    super::fleet_growth::grow_yard_trains_system,
                    super::front_roads::request_front_roads_system,
                    super::personnel_source::replenish_depot_personnel_system,
                )
                    .chain()
                    .in_set(LogisticsOrdersSet::Snapshot),
            );
    }
}

/// Logistics hubs (`LogisticsSiteRoot`) become player depots.
pub fn tag_logistics_hubs_as_order_sites(
    mut commands: Commands,
    hubs: Query<
        (Entity, Option<&Name>, Option<&FactionSlot>),
        (With<LogisticsSiteRoot>, Without<LogisticsOrderSite>),
    >,
) {
    for (entity, name, slot) in &hubs {
        commands.entity(entity).insert(LogisticsOrderSite {
            name: name.map_or_else(|| format!("Depot {}", entity.index()), |n| n.to_string()),
            owner: slot.map_or(OwnerId::PLAYER, |s| OwnerId(s.0)),
            role: SiteRole::Depot,
            position_m: None,
        });
    }
}

/// Buildings that are freight yards (RD-7): the train-loading endpoints of rail hauls.
pub const FREIGHT_YARD_CATALOG_IDS: [&str; 2] = ["freight_yard_v1", "logistics_rail_warehouse"];

/// A finished freight yard becomes a `Yard` site (keeping the site id it had while being built)
/// and gets the freight train it comes with.
pub fn tag_freight_yards_as_order_sites(
    mut commands: Commands,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    sites: Query<(
        Entity,
        &crate::strategic::ConstructionSite,
        &crate::economy::activation::BuildingDefinitionRef,
        Option<&mut LogisticsOrderSite>,
    )>,
    slots: Query<&FactionSlot>,
) {
    for (entity, site, def, existing) in sites {
        let process_id = registry.as_ref().map_or(def.catalog_id.as_str(), |registry| {
            registry.process_catalog_id(&def.catalog_id)
        });
        if site.phase != crate::strategic::SiteConstructionPhase::Operational
            || !FREIGHT_YARD_CATALOG_IDS.contains(&process_id)
        {
            continue;
        }
        let name = format!("Freight yard #{}", entity.index());
        match existing {
            None => {
                commands.entity(entity).insert((
                    LogisticsOrderSite { name, owner: owner_of(&slots, site.owner), role: SiteRole::Yard, position_m: None },
                    YardStartingTrains(1, 12),
                ));
            }
            Some(mut s) if s.role != SiteRole::Yard => {
                // Built in place: the construction endpoint becomes the yard. Its train comes with
                // the hand-over (the site is already registered, so add it directly).
                s.role = SiteRole::Yard;
                s.name = name;
                commands.entity(entity).insert(YardHandoverTrain);
            }
            Some(_) => {}
        }
    }
}

/// A yard that took over a registered construction endpoint still owes its train.
#[derive(Component, Clone, Copy, Debug)]
pub struct YardHandoverTrain;

/// Give a handed-over yard its train once (the site is registered already).
pub fn grant_yard_handover_trains(
    mut commands: Commands,
    mut res: ResMut<LogisticsOrderSimRes>,
    yards: Query<(Entity, &LogisticsOrderSiteId, &LogisticsOrderSite), With<YardHandoverTrain>>,
) {
    let rail = &crate::infrastructure::road_tier_table().rail;
    for (entity, id, site) in &yards {
        res.sim.apply(LogisticsOrderCommand::AddTrain {
            owner: site.owner,
            home: id.0,
            wagons: 12,
            wagon_capacity: rail.wagon_capacity,
            speed_mps: rail.speed_mps(),
        });
        commands.entity(entity).remove::<YardHandoverTrain>();
    }
}

/// What the player calls a plant: its catalog name, or its id in plain words when the catalog has
/// none. Never an entity number.
fn plant_name(registry: Option<&crate::construction::BuildingDefinitionRegistry>, id: &str) -> String {
    registry
        .and_then(|r| r.get(id))
        .map(|def| def.display_name.trim())
        .filter(|name| !name.is_empty())
        .map_or_else(|| id.replace('_', " "), str::to_owned)
}

/// Activated industrial facilities become plant endpoints (sources/sinks for runs and lines).
///
/// A finished building was a `Construction` endpoint while it was being built; it keeps its site
/// id and becomes the plant in place, so orders and stock identity survive the hand-over.
pub fn tag_flow_facilities_as_order_sites(
    mut commands: Commands,
    nodes: Query<
        (
            Entity,
            &ResourceFlowNode,
            Option<&mut LogisticsOrderSite>,
            Option<&crate::strategic::ConstructionSite>,
        ),
        Without<LogisticsSiteRoot>,
    >,
    slots: Query<&FactionSlot>,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
) {
    for (entity, node, existing, built) in nodes {
        let name = plant_name(registry.as_deref(), &node.catalog_id);
        match existing {
            None => {
                commands.entity(entity).insert(LogisticsOrderSite {
                    name,
                    owner: built.map_or(OwnerId::PLAYER, |b| owner_of(&slots, b.owner)),
                    role: SiteRole::Plant,
                    position_m: None,
                });
            }
            Some(mut site) if site.role == SiteRole::Construction => {
                site.role = SiteRole::Plant;
                site.name = name;
            }
            Some(_) => {}
        }
    }
}

/// Discrete MFG plants (UAS) without ResourceFlowNode still become Plant order sites.
pub fn tag_mfg_facilities_as_order_sites(
    mut commands: Commands,
    nodes: Query<
        (
            Entity,
            &ManufacturingNode,
            Option<&mut LogisticsOrderSite>,
            Option<&crate::strategic::ConstructionSite>,
        ),
        (
            With<ManufacturingOutputBuffers>,
            Without<ResourceFlowNode>,
            Without<LogisticsSiteRoot>,
        ),
    >,
    slots: Query<&FactionSlot>,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
) {
    for (entity, node, existing, built) in nodes {
        let name = plant_name(registry.as_deref(), &node.blueprint_id);
        match existing {
            None => {
                commands.entity(entity).insert(LogisticsOrderSite {
                    name,
                    owner: built.map_or(OwnerId::PLAYER, |b| owner_of(&slots, b.owner)),
                    role: SiteRole::Plant,
                    position_m: None,
                });
            }
            Some(mut site) if site.role == SiteRole::Construction => {
                site.role = SiteRole::Plant;
                site.name = name;
            }
            Some(_) => {}
        }
    }
}

fn site_xz(
    site: &LogisticsOrderSite,
    transform: Option<&Transform>,
    global: Option<&GlobalTransform>,
) -> Option<[f32; 2]> {
    if let Some(p) = site.position_m {
        return Some(p);
    }
    let p = transform
        .map(|t| t.translation)
        .or_else(|| global.map(GlobalTransform::translation))?;
    Some([p.x, p.z])
}

/// Where the stock of road depot `gone` goes when it is demolished: its owner's nearest other depot.
fn depot_stock_heir(sites: &BTreeMap<SiteId, SiteMeta>, gone: SiteId) -> Option<SiteId> {
    let depot = sites.get(&gone).filter(|m| super::road_depot::DepotSize::names(&m.name))?;
    let away = |m: &SiteMeta| Vec2::from(m.world_xz).distance(Vec2::from(depot.world_xz));
    sites
        .iter()
        .filter(|(id, m)| **id != gone && m.owner == depot.owner && m.role == SiteRole::Depot)
        .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))
        .map(|(id, _)| *id)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
/// Order-sim site bookkeeping (first of the three chained order-sim systems): sites removed,
/// new sites registered (with their starting stock and fleet, or rebound from a save), moved /
/// renamed sites updated, unclaimed saved sites dropped after the rebind window.
pub fn sync_logistics_order_sites_system(
    mut commands: Commands,
    mut res: ResMut<LogisticsOrderSimRes>,
    mut registry: ResMut<LogisticsSiteRegistry>,
    seed: Res<DepotFleetSeed>,
    new_sites: Query<
        (
            Entity,
            &LogisticsOrderSite,
            Option<&Transform>,
            Option<&GlobalTransform>,
            Option<&DepotStartingStock>,
            Option<&DepotStartingFleet>,
            Option<&YardStartingTrains>,
            Has<HandLaidFirstYard>,
        ),
        Without<LogisticsOrderSiteId>,
    >,
    known_sites: Query<
        (&LogisticsOrderSiteId, &LogisticsOrderSite, Option<&Transform>, Option<&GlobalTransform>),
        Or<(Changed<Transform>, Changed<LogisticsOrderSite>)>,
    >,
    mut removed: RemovedComponents<LogisticsOrderSiteId>,
    mut mirror: ResMut<PlantStockMirror>,
) {
    let res = &mut *res;
    let registry = &mut *registry;

    for entity in removed.read() {
        if let Some(site) = registry.by_entity.remove(&entity) {
            registry.revision += 1;
            registry.entity_of.remove(&site);
            if let Some(to) = depot_stock_heir(&registry.meta, site) {
                let orders: Vec<_> = res.sim.orders.values().filter(|o| o.source == site && !o.status.is_terminal()).map(|o| o.id).collect();
                for order in orders {
                    res.sim.apply(LogisticsOrderCommand::Cancel { order });
                }
                res.sim.apply(LogisticsOrderCommand::ReturnStock { from: site, to });
            }
            registry.meta.remove(&site);
            registry.travel.positions.remove(&site);
            res.sim.apply(LogisticsOrderCommand::RemoveSite { site });
            mirror.0.retain(|(s, _), _| *s != site);
        }
    }

    for (entity, site, t, g, start_stock, start_fleet, start_trains, by_hand) in &new_sites {
        let Some(xz) = site_xz(site, t, g) else {
            continue;
        };
        let meta = SiteMeta {
            name: site.name.clone(),
            owner: site.owner,
            role: site.role,
            world_xz: xz,
        };
        let rebound = registry
            .pending_rebind
            .iter()
            .position(|saved| saved_site_matches(saved, &meta))
            .map(|i| registry.pending_rebind.swap_remove(i).id);
        let id = rebound.unwrap_or_else(|| {
            registry.next += 1;
            SiteId(registry.next)
        });
        registry.revision += 1;
        registry.by_entity.insert(entity, id);
        registry.entity_of.insert(id, entity);
        registry.meta.insert(id, meta);
        registry.travel.positions.insert(id, xz);
        commands.entity(entity).insert(LogisticsOrderSiteId(id));
        res.sim.apply(LogisticsOrderCommand::RegisterSite {
            site: id,
            name: site.name.clone(),
        });
        // A rebound site already has its saved stock and fleet.
        if rebound.is_none() {
            for (cargo, units) in start_stock.map_or(&[][..], |s| s.0.as_slice()) {
                res.sim.apply(LogisticsOrderCommand::AddStock {
                    site: id,
                    cargo: CargoKind::new(cargo.clone()),
                    amount: *units,
                });
            }
        }
        if let (None, SiteRole::Depot, Some(fleet)) = (rebound, site.role, start_fleet) {
            res.sim.expect_fleet(site.owner, id, &fleet.0);
        } else if let (None, SiteRole::Yard, Some(&YardStartingTrains(count, wagons))) = (rebound, site.role, start_trains) {
            let rail = &crate::infrastructure::road_tier_table().rail;
            for _ in 0..count {
                res.sim.apply(LogisticsOrderCommand::AddTrain {
                    owner: site.owner,
                    home: id,
                    wagons,
                    wagon_capacity: rail.wagon_capacity,
                    speed_mps: rail.speed_mps(),
                });
            }
        } else if rebound.is_none() && seed.enabled && site.role == SiteRole::Depot {
            for &(class_mask, capacity_units, speed_mps, count) in &seed.vehicles {
                for _ in 0..count {
                    res.sim.apply(LogisticsOrderCommand::AddVehicle {
                        owner: site.owner,
                        home: id,
                        class_mask,
                        capacity_units,
                        speed_mps,
                    });
                }
            }
        }
        if by_hand {
            // A save from before trucks waited for a yard has its trucks: its yard lays itself.
            let needed = res.sim.trucks_waiting_at(id) > 0;
            commands.entity(entity).insert(HandLaidFirstYard { needed });
        }
    }

    for (sid, site, t, g) in &known_sites {
        registry.revision += 1;
        if let Some(meta) = registry.meta.get_mut(&sid.0) {
            meta.name = site.name.clone();
            meta.owner = site.owner;
            meta.role = site.role;
            if let Some(xz) = site_xz(site, t, g) {
                meta.world_xz = xz;
                registry.travel.positions.insert(sid.0, xz);
            }
        }
    }

    if !registry.pending_rebind.is_empty() {
        registry.rebind_frames_left = registry.rebind_frames_left.saturating_sub(1);
        if registry.rebind_frames_left == 0 {
            for saved in std::mem::take(&mut registry.pending_rebind) {
                res.sim.apply(LogisticsOrderCommand::RemoveSite { site: saved.id });
            }
        }
    }
}

/// Player / AI order requests applied, then plant and factory stock bridged into the order sim
/// (second of the three chained order-sim systems).
pub fn apply_logistics_order_requests_system(
    mut res: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    mut requests: MessageReader<LogisticsOrderRequest>,
    mut mirror: ResMut<PlantStockMirror>,
    mut flow_nodes: Query<&mut ResourceFlowNode>,
    mut mfg_buffers: Query<&mut ManufacturingOutputBuffers>,
) {
    let res = &mut *res;
    let registry = &*registry;
    for LogisticsOrderRequest(cmd) in requests.read() {
        let out = res.sim.apply(cmd.clone());
        res.last_outcomes.push(out);
    }
    if res.last_outcomes.len() > 32 {
        let drop = res.last_outcomes.len() - 32;
        res.last_outcomes.drain(0..drop);
    }

    bridge_plant_stock(&mut res.sim, registry, &mut mirror, &mut flow_nodes);
    bridge_mfg_output_stock(&mut res.sim, registry, &mut mirror, &mut mfg_buffers);
    mirror.1.retain(|site| !registry.entity_of.contains_key(site));
}

/// The order-sim ticks due this frame, trips timed by the planned leg routes (last of the three
/// chained order-sim systems).
pub fn step_logistics_orders_system(
    mut res: ResMut<LogisticsOrderSimRes>,
    mut registry: ResMut<LogisticsSiteRegistry>,
    clock: Res<SimStepClock>,
    attention: Option<Res<crate::systems::sim_attention::SimAttentionFrame>>,
    legs: Option<Res<super::travel::SiteLegRouteBook>>,
    rail_legs: Option<Res<super::travel::SiteRailLegBook>>,
) {
    let res = &mut *res;
    let registry = &mut *registry;
    registry.travel.seconds_per_tick = clock.step_secs();
    // FIDELITY-1: player theater Full → every due step; Aggregate → every 2nd; no theater → Aggregate.
    let tier = attention.as_ref().map_or(
        crate::systems::sim_attention::AttentionTier::Full,
        |a| {
            if a.player_theater_active {
                crate::systems::sim_attention::AttentionTier::Full
            } else if a.foci.is_empty() {
                crate::systems::sim_attention::AttentionTier::Aggregate
            } else {
                crate::systems::sim_attention::AttentionTier::Aggregate
            }
        },
    );
    let scale = tier.work_scale();
    for i in 0..clock.due {
        if scale <= 0.0 {
            break;
        }
        if scale < 1.0
            && !crate::systems::heavy_periodic::periodic_step_fires(
                clock.steps + u64::from(i),
                LOGISTICS_ORDER_AGGREGATE_PERIOD,
                LOGISTICS_ORDER_AGGREGATE_PHASE,
            )
        {
            continue;
        }
        // RD-3: trip time = the route the planner laid (roads at tier speed, else off-road).
        let no_rail = super::travel::SiteRailLegBook::default();
        let routed = super::travel::RoutedTravel {
            base: &registry.travel,
            legs: legs.as_deref(),
            offroad_mps: crate::infrastructure::road_tier_table().offroad_speed_mps(),
            rail: rail_legs.as_deref().unwrap_or(&no_rail),
        };
        res.sim.tick(&routed);
    }
}

/// Rebuilds only when the sim ticked, a command applied, or the registry changed.
pub fn publish_logistics_orders_snapshot_system(
    res: Res<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    forecast: Option<Res<crate::systems::navigation::LogisticsCostForecastBook>>,
    mut snap: ResMut<LogisticsOrdersSnapshotRes>,
    mut last: Local<Option<(u64, u64, u64, u64)>>,
) {
    let forecast_rev = forecast.as_ref().map(|f| f.revision).unwrap_or(0);
    let fingerprint = (res.sim.tick, res.sim.command_seq, registry.revision, forecast_rev);
    if *last == Some(fingerprint) {
        return;
    }
    *last = Some(fingerprint);
    snap.0 = super::snapshot::build_snapshot_with_forecast(
        &res.sim,
        &registry.meta,
        &registry.travel,
        forecast.as_deref(),
    );
}

/// Write `overlays/logistics_orders.ron` when a save flush is armed (before the manifest flush).
pub fn write_logistics_orders_overlay_on_save_flush(
    flush: Option<Res<crate::io::save::SaveFlushRequested>>,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    res: Res<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    mirror: Res<PlantStockMirror>,
) {
    let (Some(flush), Some(settings)) = (flush, settings) else {
        return;
    };
    if !flush.0 {
        return;
    }
    let save = capture_logistics_orders_save_with_mirror(&res, &registry, &mirror);
    if let Err(err) = write_logistics_orders_overlay(&settings.bundle_dir, &save) {
        bevy::log::warn!("logistics orders overlay write failed: {err}");
    }
}

/// A play load re-arms the hydrate, so loading the same folder again restores it.
pub fn reset_logistics_orders_hydrate_on_play_load(
    flag: Option<Res<crate::io::save::PlayHydrateResetRequested>>,
    mut state: ResMut<LogisticsOrdersHydrateState>,
) {
    if flag.is_some_and(|f| f.0) {
        *state = LogisticsOrdersHydrateState { drop_queued_requests: true, ..Default::default() };
    }
}

/// Requests queued before a play load name sites and orders of the replaced world; the loaded
/// order sim reuses those ids, so they are dropped before the first one is applied.
pub fn drop_queued_requests_on_play_load_system(
    mut state: ResMut<LogisticsOrdersHydrateState>,
    mut requests: ResMut<Messages<LogisticsOrderRequest>>,
) {
    if std::mem::take(&mut state.drop_queued_requests) {
        requests.clear();
    }
}

/// A demand book remembers what the replaced world was asked for. Emptied by a play load, so each
/// need of the loaded world is published again (publishing an existing demand only updates it).
pub fn reset_demand_book_on_play_load<B: Resource<Mutability = bevy::ecs::component::Mutable> + Default>(
    flag: Option<Res<crate::io::save::PlayHydrateResetRequested>>,
    mut book: ResMut<B>,
) {
    if flag.is_some_and(|f| f.0) {
        *book = B::default();
    }
}

/// Hydrate order state once per bundle dir (and again after a play load) when the bundle carries the orders overlay.
#[allow(clippy::too_many_arguments)]
pub fn try_hydrate_logistics_orders_overlay_on_bundle_dir(
    mut commands: Commands,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<LogisticsOrdersHydrateState>,
    mut res: ResMut<LogisticsOrderSimRes>,
    mut registry: ResMut<LogisticsSiteRegistry>,
    mut mirror: ResMut<PlantStockMirror>,
    bound: Query<Entity, With<LogisticsOrderSiteId>>,
    legs: Option<Res<super::travel::SiteLegRouteBook>>,
) {
    let Some(settings) = settings else {
        return;
    };
    if state.last_bundle_dir.as_deref() != Some(settings.bundle_dir.as_path()) {
        state.last_bundle_dir = Some(settings.bundle_dir.clone());
        state.hydrate_attempted = false;
        state.hydrated = false;
    }
    if state.hydrate_attempted {
        return;
    }
    state.hydrate_attempted = true;
    let save = match read_logistics_orders_overlay(&settings.bundle_dir) {
        Ok(Some(save)) => save,
        Ok(None) => return,
        Err(err) => {
            bevy::log::warn!("logistics orders overlay unreadable: {err}");
            return;
        }
    };
    if let Err(err) = install_logistics_orders_save(&mut res, &mut registry, &mut mirror, save, legs.is_some()) {
        bevy::log::warn!("logistics orders overlay rejected: {err}");
        return;
    }
    for entity in &bound {
        commands.entity(entity).remove::<LogisticsOrderSiteId>();
    }
    state.hydrated = true;
}

#[cfg(test)]
mod reload_tests {
    use super::*;

    #[test]
    fn a_plant_goes_by_its_catalog_name() {
        use crate::construction::building_definitions::{default_buildings_dir, load_building_definitions_from_dir};
        let registry = load_building_definitions_from_dir(default_buildings_dir());
        let name = plant_name(Some(&registry), "utilities_coal_plant");
        assert_eq!(name, registry.get("utilities_coal_plant").expect("catalog row").display_name);
        assert!(!name.contains('_') && !name.contains('#'), "{name}");
        assert_eq!(plant_name(None, "grid_substation"), "grid substation");
    }

    use crate::io::save::{PlayHydrateResetRequested, WorldSaveBundleSettings};

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
        app.update();
    }

    #[test]
    fn second_load_restores_orders_without_doubling() {
        let dir = std::env::temp_dir().join(format!("orders_reload_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<LogisticsOrdersHydrateState>()
            .init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<PlantStockMirror>()
            .init_resource::<DepotFleetSeed>()
            .add_message::<LogisticsOrderRequest>()
            .add_systems(
                Update,
                (
                    reset_logistics_orders_hydrate_on_play_load,
                    try_hydrate_logistics_orders_overlay_on_bundle_dir,
                    sync_logistics_order_sites_system,
                    drop_queued_requests_on_play_load_system,
                    apply_logistics_order_requests_system,
                )
                    .chain(),
            );
        let site = |name: &str, role, x| LogisticsOrderSite {
            name: name.into(),
            owner: OwnerId::PLAYER,
            role,
            position_m: Some([x, 0.0]),
        };
        app.world_mut().spawn((
            site("depot", SiteRole::Depot, 0.0),
            DepotStartingFleet(vec![(CargoClassMask::FREIGHT, 10, 10.0, 2)]),
        ));
        let plant = app
            .world_mut()
            .spawn((
                site("plant", SiteRole::Plant, 160.0),
                ResourceFlowNode {
                    catalog_id: "plant".into(),
                    inventory: Default::default(),
                    buffer_by_tag: [("Gravel".to_string(), 5.0)].into_iter().collect(),
                    throughput_limit: 1.0,
                    production: Vec::new(),
                    consumption: Vec::new(),
                    output_buffer_cap: 100.0,
                },
            ))
            .id();
        app.update();
        let save = capture_logistics_orders_save(
            app.world().resource::<LogisticsOrderSimRes>(),
            app.world().resource::<LogisticsSiteRegistry>(),
        );
        write_logistics_orders_overlay(&dir, &save).expect("write");

        let held = |app: &App| app.world().get::<ResourceFlowNode>(plant).unwrap().buffer_by_tag["Gravel"];
        for _ in 0..2 {
            load(&mut app);
            assert_eq!(held(&app), 5.0);
            assert_eq!(app.world().resource::<LogisticsSiteRegistry>().meta.len(), 2);
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            let waiting: u32 = sim.waiting_fleets.values().flatten().map(|w| w.count).sum();
            assert_eq!((sim.vehicles.len(), waiting), (0, 2), "no yard yet: the trucks still wait, once");
            // A later live change stays.
            app.world_mut().get_mut::<ResourceFlowNode>(plant).unwrap().buffer_by_tag.insert("Gravel".into(), 9.0);
            app.update();
            app.update();
            assert_eq!(held(&app), 9.0);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod demand_reload_tests {
    use super::super::construction_demand::{sync_construction_site_demands_system, ConstructionDemandBook};
    use super::super::plant_demand::{
        sync_depot_stock_demands_system, sync_plant_input_demands_system, DepotStockDemandBook, PlantDemandBook,
    };
    use super::*;
    use crate::economy::resource_flow::ResourceRate;
    use crate::io::save::{PlayHydrateResetRequested, WorldSaveBundleSettings};
    use crate::strategic::{ConstructionSite, SiteArchetype, SiteConstructionPhase, SiteResourceManifest};
    use bevy::ecs::message::MessageCursor;

    /// A depot, a plant and a building site: three needs. Returns the building site.
    fn world(dir: &std::path::Path) -> (App, Entity) {
        let _ = std::fs::remove_dir_all(dir);
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<LogisticsOrdersHydrateState>()
            .init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<LogisticsOrdersSnapshotRes>()
            .init_resource::<PlantStockMirror>()
            .init_resource::<DepotFleetSeed>()
            .init_resource::<ConstructionDemandBook>()
            .init_resource::<PlantDemandBook>()
            .init_resource::<DepotStockDemandBook>()
            .add_message::<LogisticsOrderRequest>()
            .add_systems(
                Update,
                (
                    reset_logistics_orders_hydrate_on_play_load,
                    reset_demand_book_on_play_load::<ConstructionDemandBook>,
                    reset_demand_book_on_play_load::<PlantDemandBook>,
                    reset_demand_book_on_play_load::<DepotStockDemandBook>,
                    try_hydrate_logistics_orders_overlay_on_bundle_dir,
                    sync_logistics_order_sites_system,
                    drop_queued_requests_on_play_load_system,
                    apply_logistics_order_requests_system,
                    publish_logistics_orders_snapshot_system,
                    sync_construction_site_demands_system,
                    sync_plant_input_demands_system,
                    sync_depot_stock_demands_system,
                )
                    .chain(),
            );
        let site = |name: &str, role, x| LogisticsOrderSite {
            name: name.into(),
            owner: OwnerId::PLAYER,
            role,
            position_m: Some([x, 0.0]),
        };
        let rate = |tag: &str| ResourceRate { tag: tag.into(), resource: None, rate_per_tick: 1.0 };
        app.world_mut().spawn(site("depot", SiteRole::Depot, 0.0));
        app.world_mut().spawn((
            site("plant", SiteRole::Plant, 160.0),
            ResourceFlowNode {
                catalog_id: "plant".into(),
                inventory: Default::default(),
                buffer_by_tag: Default::default(),
                throughput_limit: 1.0,
                production: vec![rate("Aluminum")],
                consumption: vec![rate("Water")],
                output_buffer_cap: 100.0,
            },
        ));
        let building = app
            .world_mut()
            .spawn((
                site("building", SiteRole::Construction, 320.0),
                ConstructionSite {
                    site_id: 1,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::UnderConstruction,
                    operational_readiness: 0.0,
                },
                SiteResourceManifest { concrete_required: 40.0, ..Default::default() },
            ))
            .id();
        (app, building)
    }

    fn save(app: &App, dir: &std::path::Path) {
        let save = capture_logistics_orders_save(
            app.world().resource::<LogisticsOrderSimRes>(),
            app.world().resource::<LogisticsSiteRegistry>(),
        );
        write_logistics_orders_overlay(dir, &save).expect("write");
    }

    /// Load, run a few frames, and return every demand asked for meanwhile.
    fn load(app: &mut App) -> Vec<(SiteId, CargoKind)> {
        let mut cursor: MessageCursor<LogisticsOrderRequest> =
            app.world().resource::<Messages<LogisticsOrderRequest>>().get_cursor_current();
        let mut asked = Vec::new();
        for frame in 0..3 {
            app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = frame == 0;
            app.update();
            for LogisticsOrderRequest(cmd) in cursor.read(app.world().resource::<Messages<LogisticsOrderRequest>>()) {
                if let LogisticsOrderCommand::PublishDemand { site, cargo, .. } = cmd {
                    asked.push((*site, cargo.clone()));
                }
            }
        }
        asked
    }

    #[test]
    fn after_a_load_each_need_is_asked_exactly_once() {
        let dir = std::env::temp_dir().join(format!("demand_reload_{}", std::process::id()));
        let (mut app, _) = world(&dir);
        app.update();
        // Saved before the order sim heard of any need.
        save(&app, &dir);
        app.update();
        app.update();
        let mut asked = load(&mut app);
        assert_eq!(asked.len(), 3, "{asked:?}");
        asked.sort();
        asked.dedup();
        assert_eq!(asked.len(), 3);
        assert_eq!(app.world().resource::<LogisticsOrderSimRes>().sim.demands.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn depot_demand(app: &App) -> Option<SiteId> {
        let demands = &app.world().resource::<LogisticsOrderSimRes>().sim.demands;
        demands.values().find(|d| d.consumer == super::super::model::ConsumerKind::Depot).map(|d| d.site)
    }

    #[test]
    fn a_request_of_the_old_world_has_no_effect_after_a_load() {
        let dir = std::env::temp_dir().join(format!("demand_stale_request_{}", std::process::id()));
        let (mut app, _) = world(&dir);
        for _ in 0..3 {
            app.update();
        }
        let depot = depot_demand(&app).expect("depot demand");
        save(&app, &dir);
        app.world_mut().write_message(LogisticsOrderRequest(LogisticsOrderCommand::AddStock {
            site: depot,
            cargo: CargoKind::new("Steel"),
            amount: 20,
        }));
        load(&mut app);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert!(snap.site(depot).unwrap().stock.iter().all(|r| r.cargo != "Steel"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_saved_depot_demand_goes_with_its_missing_plant() {
        let dir = std::env::temp_dir().join(format!("demand_orphan_{}", std::process::id()));
        let (mut app, _) = world(&dir);
        for _ in 0..3 {
            app.update();
        }
        assert!(depot_demand(&app).is_some());
        save(&app, &dir);
        let mut sites = app.world_mut().query::<(Entity, &LogisticsOrderSite)>();
        let plant = sites.iter(app.world()).find(|(_, s)| s.role == SiteRole::Plant).unwrap().0;
        app.world_mut().despawn(plant);
        load(&mut app);
        assert!(depot_demand(&app).is_some(), "the plant may still come back");
        app.world_mut().resource_mut::<LogisticsSiteRegistry>().rebind_frames_left = 1;
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(depot_demand(&app), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_load_does_not_remove_built_in_material_twice() {
        let dir = std::env::temp_dir().join(format!("demand_consumed_{}", std::process::id()));
        let (mut app, building) = world(&dir);
        app.update();
        app.update();
        let id = app.world().get::<LogisticsOrderSiteId>(building).unwrap().0;
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.apply(LogisticsOrderCommand::AddStock {
            site: id,
            cargo: CargoKind::new("Concrete"),
            amount: 20,
        });
        app.world_mut().get_mut::<SiteResourceManifest>(building).unwrap().consumed_concrete = 5.0;
        let on_hand = |app: &App| {
            let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
            snap.site(id).unwrap().stock.iter().find(|r| r.cargo == "Concrete").unwrap().on_hand
        };
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(on_hand(&app), 15);
        save(&app, &dir);
        load(&mut app);
        assert_eq!(on_hand(&app), 15);
        let _ = std::fs::remove_dir_all(dir);
    }
}
