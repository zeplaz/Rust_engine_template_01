//! Resource flow graph — nodes, edges, propagation, starvation (Phase 4 I2 / I4).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::BuildingDefinition;
use crate::economy::facility_inputs::FacilityInputs;
use crate::economy::production_metrics::RefineryTickMeasurement;
use crate::economy::supply_chain::IndustrialSupplyChainMembership;
use crate::entities::production::aluminum::AluminumSmelterRuntime;
use crate::entities::types::p_enumz::ResourceType;
use crate::economy::logistics::RouteHandle;
use crate::systems::sim_control::{sim_step_due, SimControlState, SimControlSystemSet, SimStepClock};

/// How material moves between facilities (I4 enforces `path_open`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransportMode {
    Truck,
    Rail,
    Pipeline,
    Conveyor,
}

/// One produce/consume rate from catalog JSON.
#[derive(Debug, Clone)]
pub struct ResourceRate {
    pub tag: String,
    pub resource: Option<ResourceType>,
    pub rate_per_tick: f32,
}

/// Per-facility flow health (starvation → downstream runtime scaling).
#[derive(Component, Clone, Debug, Default)]
pub struct FacilityFlowState {
    pub starved: bool,
    pub output_scale: f32,
    /// Every output buffer is at the node's `output_buffer_cap`: production and input draw are paused until
    /// logistics (or a downstream edge) moves product out.
    pub output_full: bool,
}

/// Default output buffer capacity per produced tag (t, or m3 for liquids). A node's own cap is
/// [`ResourceFlowNode::output_buffer_cap`] (Storage studio tag raises it; APS-TAG-SIM).
pub const OUTPUT_BUFFER_CAP: f32 = 200.0;
/// Input buffer a plant asks logistics to keep per consumed tag (its draw demand `buffer_target`).
pub const INPUT_BUFFER_TARGET: f32 = 50.0;

/// Per-facility economic node (attached as ECS component at activation).
#[derive(Component, Clone, Debug)]
pub struct ResourceFlowNode {
    pub catalog_id: String,
    pub inventory: HashMap<ResourceType, f32>,
    /// Unmapped designer tags (Bauxite, Alumina, Cement, …).
    pub buffer_by_tag: HashMap<String, f32>,
    pub throughput_limit: f32,
    pub production: Vec<ResourceRate>,
    pub consumption: Vec<ResourceRate>,
    /// Output buffer cap per produced tag (t, or m3), from
    /// [`BuildingDefinition::output_buffer_cap`]; [`OUTPUT_BUFFER_CAP`] by default.
    pub output_buffer_cap: f32,
}

impl ResourceFlowNode {
    /// A power plant. What it makes goes out over the grid the moment it is made
    /// ([`PowerFlowBook`](crate::entities::production::power::PowerFlowBook)), so nothing is stored
    /// or hauled.
    #[must_use]
    pub fn feeds_grid(&self) -> bool {
        !self.production.is_empty()
            && self.production.iter().all(|r| {
                matches!(r.resource, Some(ResourceType::Electricity | ResourceType::Energy))
            })
    }
}

/// Directed transfer between two operational facilities.
#[derive(Debug, Clone)]
pub struct ResourceFlowEdge {
    pub from: Entity,
    pub to: Entity,
    pub transport_mode: TransportMode,
    pub max_rate: f32,
    pub latency_ticks: f32,
    /// When false, propagation skips this edge (LOG-A-04 nav reachability).
    pub path_open: bool,
    pub route_handle: Option<RouteHandle>,
    /// Prefer moving this buffer tag when set; else first matching typed resource.
    pub buffer_tag: Option<String>,
}

/// Idempotent marker — node registered from catalog.
#[derive(Component, Clone, Copy, Debug)]
pub struct ResourceFlowNodeRegistered;

#[derive(Component, Clone, Copy, Debug)]
pub struct SupplyChainEdgesLinked;

#[derive(Resource, Debug, Default)]
pub struct ResourceFlowRegistry {
    pub edges: Vec<ResourceFlowEdge>,
}

impl ResourceFlowRegistry {
    pub fn add_edge(&mut self, edge: ResourceFlowEdge) {
        self.edges.push(edge);
    }
}

/// Runtime counters for industrial witness / proof JSON.
#[derive(Resource, Debug, Default)]
pub struct ResourceFlowSimStats {
    pub ticks_propagated: u32,
    pub starvation_events: u32,
    pub overload_events_this_frame: u32,
    /// IND-E03 — cumulative `GridOverloadEvent` count for live proof JSON.
    pub overload_events_total: u64,
    /// Cumulative units produced per output tag (t, or m3 for liquids) since the run started.
    pub produced_by_tag: std::collections::BTreeMap<String, f32>,
}

/// Map designer JSON resource strings to sim `ResourceType` where names align.
#[must_use]
pub fn resource_type_from_tag(tag: &str) -> Option<ResourceType> {
    match tag.trim() {
        "Wood" => Some(ResourceType::Wood),
        "Coal" => Some(ResourceType::Coal),
        "Oil" => Some(ResourceType::Oil),
        "RareEarth" => Some(ResourceType::RareEarth),
        "Metal" => Some(ResourceType::Metal),
        "Steel" => Some(ResourceType::Steel),
        "Concrete" => Some(ResourceType::Concrete),
        "Fertilizer" => Some(ResourceType::Fertilizer),
        "Chemicals" => Some(ResourceType::Chemicals),
        "Electronics" => Some(ResourceType::Electronics),
        "Energy" => Some(ResourceType::Energy),
        "Fuel" | "fuel" | "Diesel" => Some(ResourceType::Diesel),
        "Gasoline" => Some(ResourceType::Gasoline),
        "JetFuel" => Some(ResourceType::JetFuel),
        "Ammunition" => Some(ResourceType::Ammunition),
        "WarSupply" => Some(ResourceType::WarSupply),
        "Knowledge" => Some(ResourceType::Knowledge),
        "Labour" => Some(ResourceType::Labour),
        "Food" => Some(ResourceType::Food),
        "Water" => Some(ResourceType::Water),
        "Paper" => Some(ResourceType::Paper),
        "Electricity" => Some(ResourceType::Electricity),
        "Aluminum" => Some(ResourceType::Metal),
        "Alumina" => None,
        "Bauxite" | "Gravel" | "Limestone" | "Cement" => None,
        _ => None,
    }
}

/// One canonical material slot. `Fuel`, `fuel` and `Diesel` share [`ResourceType::Diesel`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CanonicalSlot {
    Typed(ResourceType),
    Tag(String),
}

impl PartialOrd for CanonicalSlot {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for CanonicalSlot {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Typed(a), Self::Typed(b)) => format!("{a:?}").cmp(&format!("{b:?}")),
            (Self::Typed(_), Self::Tag(_)) => Ordering::Less,
            (Self::Tag(_), Self::Typed(_)) => Ordering::Greater,
            (Self::Tag(a), Self::Tag(b)) => a.cmp(b),
        }
    }
}

/// Map a designer or order tag onto the one physical slot that owns it.
#[must_use]
pub fn canonical_slot_from_tag(tag: &str) -> CanonicalSlot {
    match resource_type_from_tag(tag) {
        Some(resource) => CanonicalSlot::Typed(resource),
        // Older saves and configs wrote natural gas under two names; both are LNG stock.
        None if matches!(tag.trim(), "Gas" | "NaturalGas") => CanonicalSlot::Tag(LNG_TAG.to_owned()),
        None => CanonicalSlot::Tag(tag.trim().to_owned()),
    }
}

/// Stable compartment identity inside one owner slot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CompartmentId(pub String);

/// Persistent incident identity: owner, instance generation and sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IncidentId {
    pub owner: u64,
    pub instance_generation: u32,
    pub sequence: u64,
}

/// Whether compartment quantities are known for this slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacementState {
    Known,
    Unknown,
}

/// Why a release was refused. A refusal never changes the balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseReject {
    UnknownPlacement,
    UnknownCompartment,
    InvalidAmount,
    StaleTarget,
    Conflict,
    InconsistentBalance,
}

/// One accepted or capped release. Identical retries return this same receipt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseReceipt {
    pub incident: IncidentId,
    pub compartment: CompartmentId,
    pub requested: f32,
    pub accepted: f32,
    pub physical_after: f32,
    pub compartment_after: f32,
}

/// Request to release stock from one compartment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReleaseRequest {
    pub incident: IncidentId,
    pub compartment: CompartmentId,
    pub requested: f32,
}

/// Partitions of one authoritative slot. These quantities are not extra inventory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlotBalance {
    pub owner: u64,
    pub generation: u32,
    pub slot: CanonicalSlot,
    pub physical: f32,
    pub compartments: BTreeMap<CompartmentId, f32>,
    pub unplaced: f32,
    pub placement: PlacementState,
    #[serde(default)]
    receipts: BTreeMap<(CompartmentId, u64), ReleaseReceipt>,
}

impl SlotBalance {
    /// Known placement. Compartment quantities plus the unplaced remainder equal `physical`.
    pub fn known(
        owner: u64,
        generation: u32,
        slot: CanonicalSlot,
        physical: f32,
        compartments: BTreeMap<CompartmentId, f32>,
    ) -> Result<Self, ReleaseReject> {
        if !physical.is_finite() || physical < 0.0 {
            return Err(ReleaseReject::InvalidAmount);
        }
        let mut placed = 0.0;
        for amount in compartments.values() {
            if !amount.is_finite() || *amount < 0.0 {
                return Err(ReleaseReject::InvalidAmount);
            }
            placed += *amount;
        }
        if placed - physical > 1e-4 {
            return Err(ReleaseReject::InconsistentBalance);
        }
        Ok(Self {
            owner,
            generation,
            slot,
            physical,
            compartments,
            unplaced: (physical - placed).max(0.0),
            placement: PlacementState::Known,
            receipts: BTreeMap::new(),
        })
    }

    /// Legacy or missing allocation. The physical amount stays unplaced and cannot be released.
    #[must_use]
    pub fn unknown(owner: u64, generation: u32, slot: CanonicalSlot, physical: f32) -> Self {
        let physical = if physical.is_finite() { physical.max(0.0) } else { 0.0 };
        Self {
            owner,
            generation,
            slot,
            physical,
            compartments: BTreeMap::new(),
            unplaced: physical,
            placement: PlacementState::Unknown,
            receipts: BTreeMap::new(),
        }
    }

    /// Compartment quantities plus the unplaced remainder equal the physical balance.
    #[must_use]
    pub fn conserved(&self) -> bool {
        let placed: f32 = self.compartments.values().copied().sum();
        (placed + self.unplaced - self.physical).abs() <= 1e-4
    }

    /// Settle one release. The node stays authoritative when a node is supplied.
    pub fn release(
        &mut self,
        request: &ReleaseRequest,
        node: Option<&mut ResourceFlowNode>,
    ) -> Result<ReleaseReceipt, ReleaseReject> {
        if request.incident.owner != self.owner || request.incident.instance_generation != self.generation {
            return Err(ReleaseReject::StaleTarget);
        }
        if !request.requested.is_finite() || request.requested < 0.0 {
            return Err(ReleaseReject::InvalidAmount);
        }
        if self.placement == PlacementState::Unknown {
            return Err(ReleaseReject::UnknownPlacement);
        }
        if let Some(node) = node.as_ref() {
            let held = node_slot_amount(node, &self.slot);
            if (held - self.physical).abs() > 1e-4 {
                return Err(ReleaseReject::InconsistentBalance);
            }
        }
        let key = (request.compartment.clone(), request.incident.sequence);
        if let Some(prior) = self.receipts.get(&key) {
            if prior.incident == request.incident
                && prior.compartment == request.compartment
                && (prior.requested - request.requested).abs() <= 1e-4
            {
                return Ok(prior.clone());
            }
            return Err(ReleaseReject::Conflict);
        }
        let Some(available) = self.compartments.get(&request.compartment).copied() else {
            return Err(ReleaseReject::UnknownCompartment);
        };
        let accepted = request.requested.min(available);
        let compartment_after = available - accepted;
        self.compartments.insert(request.compartment.clone(), compartment_after);
        self.physical -= accepted;
        let receipt = ReleaseReceipt {
            incident: request.incident,
            compartment: request.compartment.clone(),
            requested: request.requested,
            accepted,
            physical_after: self.physical,
            compartment_after,
        };
        self.receipts.insert(key, receipt.clone());
        if let Some(node) = node {
            set_node_slot_amount(node, &self.slot, self.physical);
        }
        debug_assert!(self.conserved());
        Ok(receipt)
    }

    /// Follow a later physical balance after production, use or transfer.
    /// New stock goes to the unplaced remainder. A drop drains unplaced stock first,
    /// then compartments from the last stable ID. Closed tanks are not refilled here.
    pub fn follow_physical(&mut self, physical: f32) -> Result<(), ReleaseReject> {
        if !physical.is_finite() || physical < 0.0 {
            return Err(ReleaseReject::InvalidAmount);
        }
        if self.placement == PlacementState::Unknown {
            self.physical = physical;
            self.unplaced = physical;
            self.compartments.clear();
            return Ok(());
        }
        if physical > self.physical {
            self.unplaced += physical - self.physical;
            self.physical = physical;
            debug_assert!(self.conserved());
            return Ok(());
        }
        let mut drop = self.physical - physical;
        let from_unplaced = drop.min(self.unplaced);
        self.unplaced -= from_unplaced;
        drop -= from_unplaced;
        let ids: Vec<CompartmentId> = self.compartments.keys().rev().cloned().collect();
        for id in ids {
            if drop <= 1e-6 {
                break;
            }
            let have = self.compartments.get(&id).copied().unwrap_or(0.0);
            let take = drop.min(have);
            self.compartments.insert(id, have - take);
            drop -= take;
        }
        self.physical = physical;
        if drop > 1e-4 {
            return Err(ReleaseReject::InconsistentBalance);
        }
        debug_assert!(self.conserved());
        Ok(())
    }

    /// Move unplaced stock into the open tanks. Closed tanks keep what they hold and take nothing.
    /// The physical amount and the settled receipts are untouched.
    pub fn place(&mut self, tanks: &[(CompartmentId, f32)], closed: &BTreeSet<CompartmentId>) {
        let same_tanks = self.compartments.len() == tanks.len()
            && tanks.iter().all(|(id, _)| self.compartments.contains_key(id));
        if self.placement == PlacementState::Known && same_tanks && self.unplaced <= 1e-4 {
            return;
        }
        self.compartments = allocate_by_stable_ids(self.physical, tanks, closed, &self.compartments);
        let placed: f32 = self.compartments.values().copied().sum();
        self.unplaced = (self.physical - placed).max(0.0);
        self.placement = PlacementState::Known;
        debug_assert!(self.conserved());
    }

    /// Move up to `amount` out of one tank into the plant's unplaced stock. Returns what is left in it.
    pub fn pump_out(&mut self, id: &CompartmentId, amount: f32) -> f32 {
        let Some(held) = self.compartments.get_mut(id) else {
            return 0.0;
        };
        let moved = amount.clamp(0.0, *held);
        *held -= moved;
        self.unplaced += moved;
        *held
    }

    /// Mark tanks that may no longer receive new stock. Existing contents stay put.
    pub fn close_compartment(&mut self, id: &CompartmentId) {
        self.compartments.entry(id.clone()).or_insert(0.0);
    }

    #[must_use]
    pub fn has_receipt(&self, compartment: &CompartmentId, sequence: u64) -> bool {
        self.receipts.contains_key(&(compartment.clone(), sequence))
    }
}

/// Fill healthy compartments in stable ID order. Closed tanks keep `held` and take nothing new.
#[must_use]
pub fn allocate_by_stable_ids(
    physical: f32,
    tanks: &[(CompartmentId, f32)],
    closed: &BTreeSet<CompartmentId>,
    held: &BTreeMap<CompartmentId, f32>,
) -> BTreeMap<CompartmentId, f32> {
    let physical = if physical.is_finite() { physical.max(0.0) } else { 0.0 };
    let mut out = BTreeMap::new();
    let mut reserved = 0.0;
    for (id, _) in tanks {
        if closed.contains(id) {
            let keep = held.get(id).copied().unwrap_or(0.0).max(0.0);
            reserved += keep;
            out.insert(id.clone(), keep);
        }
    }
    let mut remain = (physical - reserved).max(0.0);
    let open: Vec<&(CompartmentId, f32)> = tanks.iter().filter(|(id, _)| !closed.contains(id)).collect();
    let weight: f32 = open.iter().map(|(_, cap)| cap.max(0.0)).sum();
    for (id, cap) in open {
        let share = if weight > 0.0 {
            remain.min(physical * (cap.max(0.0) / weight)).min(remain)
        } else {
            0.0
        };
        let qty = share.min(remain);
        out.insert(id.clone(), qty);
        remain -= qty;
    }
    out
}

/// Game materials that can feed a local spill fire.
#[must_use]
pub fn slot_feeds_fire(slot: &CanonicalSlot) -> bool {
    match slot {
        CanonicalSlot::Typed(
            ResourceType::Oil
            | ResourceType::Diesel
            | ResourceType::Gasoline
            | ResourceType::JetFuel
            | ResourceType::Coal
            | ResourceType::Wood,
        ) => true,
        CanonicalSlot::Tag(tag) => matches!(
            tag.as_str(),
            "Fuel" | "fuel" | "Diesel" | "Oil" | "Gasoline" | "JetFuel" | "Residue" | "Coal" | "Wood"
        ),
        _ => false,
    }
}

/// Natural gas in every form the economy moves: fuel for gas turbines, never gasoline.
pub const LNG_TAG: &str = "LNG";

/// Liquid products a general product tank may be given, in the order tanks are shared out.
pub const PRODUCT_TANK_TAGS: [&str; 4] = ["Diesel", "Gasoline", "JetFuel", "Residue"];

/// What an authored storage piece can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageRole {
    /// Built for one material.
    Fixed(CanonicalSlot),
    /// Holds the one product the plant assigned to it ([`PlantContentsBook::assign_product_tanks`]).
    Product,
}

/// Authored storage that may hold plant stock. A decorative or unlisted piece grants none.
#[must_use]
pub fn storage_role_for_piece(piece_id: &str) -> Option<StorageRole> {
    match piece_id {
        "crude_tank_floating" | "crude_tank_large" | "tank_battery" => {
            Some(StorageRole::Fixed(CanonicalSlot::Typed(ResourceType::Oil)))
        }
        "bullet_tank" | "pressure_sphere" => {
            Some(StorageRole::Fixed(CanonicalSlot::Tag(LNG_TAG.to_owned())))
        }
        "product_tank_pen" | "product_tank_large" | "prop_tank" => Some(StorageRole::Product),
        _ => None,
    }
}

/// Pending containment releases. Construction writes requests; the stock owner drains them.
#[derive(Resource, Debug, Default)]
pub struct ContentsReleaseQueue {
    pub pending: Vec<ContentsReleaseRequest>,
}

impl ContentsReleaseQueue {
    pub fn push(&mut self, request: ContentsReleaseRequest) {
        self.pending.push(request);
    }

    pub fn drain(&mut self) -> Vec<ContentsReleaseRequest> {
        std::mem::take(&mut self.pending)
    }
}

/// What opened a vessel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EscapeCause {
    /// Broken by a hit: the contents are thrown clear.
    #[default]
    Struck,
    /// The hot shell gave way: the contents pour out through the tear.
    Split,
}

/// How contents left their vessel. Decides where they land.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Escape {
    pub cause: EscapeCause,
    /// Unit direction on the ground: away from the hit, or out through the tear. Zero when the
    /// middle was struck or nothing is known.
    pub toward: Vec2,
    /// 0..1: weight of the hit and of the liquid behind it.
    pub force: f32,
}

impl Default for Escape {
    fn default() -> Self {
        Self { cause: EscapeCause::Struck, toward: Vec2::ZERO, force: 0.5 }
    }
}

/// One live request, including the site tile that will receive a positive spill.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentsReleaseRequest {
    pub site_id: u64,
    pub slot: CanonicalSlot,
    pub tile: IVec2,
    /// Where in the tile it escapes, in metres from the tile's centre.
    pub place_m: Vec2,
    pub escape: Escape,
    pub request: ReleaseRequest,
}

/// Accepted positive releases waiting for the next fire tick.
#[derive(Resource, Debug, Default)]
pub struct AcceptedReleaseInbox {
    pub pending: Vec<AcceptedReleaseEvent>,
}

/// A release that actually removed stock. Fire consumes this once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AcceptedReleaseEvent {
    pub receipt: ReleaseReceipt,
    pub site_id: u64,
    pub slot: CanonicalSlot,
    pub tile: IVec2,
    /// Where in the tile it escaped, in metres from the tile's centre.
    pub place_m: Vec2,
    pub escape: Escape,
}

/// Compartment partitions keyed by construction site and canonical slot.
#[derive(Resource, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlantContentsBook {
    pub slots: BTreeMap<(u64, CanonicalSlot), SlotBalance>,
    pub next_sequence: BTreeMap<(u64, String), u64>,
    pub breached: BTreeSet<(u64, String)>,
    pub closed: BTreeSet<(u64, String)>,
    /// Slots whose saved partitions disagree with physical stock. Settlement stays blocked.
    #[serde(default)]
    pub blocked: BTreeSet<(u64, CanonicalSlot)>,
    /// The one product each general product tank holds, by site and tank.
    #[serde(default)]
    pub assigned: BTreeMap<(u64, String), CanonicalSlot>,
    /// Tanks being pumped empty, with the product they take next.
    #[serde(default)]
    pub changing: BTreeMap<(u64, String), CanonicalSlot>,
}

/// Units per simulated second pumped out of a tank that is changing product.
pub const TANK_PUMP_PER_SEC: f32 = 1.0;

/// Player order: the tank is pumped empty, then takes `product`. Asking for the product it holds
/// calls a running change off.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct TankProductRequest {
    pub site: Entity,
    pub instance_id: String,
    pub product: CanonicalSlot,
}

/// Products a general tank at this plant may hold: those it makes, uses or has in stock.
#[must_use]
pub fn tank_products(node: &ResourceFlowNode) -> Vec<CanonicalSlot> {
    PRODUCT_TANK_TAGS
        .iter()
        .map(|tag| canonical_slot_from_tag(tag))
        .filter(|slot| {
            node.production.iter().chain(&node.consumption).any(|r| canonical_slot_from_tag(&r.tag) == *slot)
                || node_slot_amount(node, slot) > 0.0
        })
        .collect()
}

impl PlantContentsBook {
    /// Material a storage piece holds. A product tank without a product yet holds none.
    #[must_use]
    pub fn slot_of_tank(&self, site_id: u64, instance_id: &str, piece_id: &str) -> Option<CanonicalSlot> {
        match storage_role_for_piece(piece_id)? {
            StorageRole::Fixed(slot) => Some(slot),
            StorageRole::Product => self.assigned.get(&(site_id, instance_id.to_owned())).cloned(),
        }
    }

    /// Give every product tank without a product the one with the fewest tanks so far.
    /// A tank keeps its product afterwards. Only products the plant makes, uses or holds count.
    pub fn assign_product_tanks(&mut self, site_id: u64, node: &ResourceFlowNode, tanks: &[String]) {
        let mut offers: Vec<(CanonicalSlot, usize)> = tank_products(node)
            .into_iter()
            .map(|slot| {
                let held = tanks.iter().filter(|t| self.assigned.get(&(site_id, (*t).clone())) == Some(&slot)).count();
                (slot, held)
            })
            .collect();
        for tank in tanks {
            let key = (site_id, tank.clone());
            if self.assigned.contains_key(&key) {
                continue;
            }
            let Some(offer) = offers.iter_mut().min_by_key(|(_, tanks)| *tanks) else {
                return;
            };
            offer.1 += 1;
            self.assigned.insert(key, offer.0.clone());
        }
    }

    /// Start, redirect or call off a product change. False when the tank has no product yet or the
    /// plant does not handle the one asked for.
    pub fn request_product(&mut self, site_id: u64, node: &ResourceFlowNode, tank: &str, product: &CanonicalSlot) -> bool {
        let key = (site_id, tank.to_owned());
        let Some(now) = self.assigned.get(&key) else {
            return false;
        };
        if now == product {
            self.changing.remove(&key);
            return true;
        }
        if !tank_products(node).contains(product) {
            return false;
        }
        self.changing.insert(key, product.clone());
        true
    }

    /// Pump changing tanks out and switch each one that has run empty.
    pub fn pump_changing_tanks(&mut self, site_id: u64, secs: f32) {
        let due: Vec<_> = self.changing.iter().filter(|((site, _), _)| *site == site_id).map(|(k, v)| (k.clone(), v.clone())).collect();
        for (key, next) in due {
            let from = self.assigned.get(&key).map(|slot| (site_id, slot.clone()));
            if from.as_ref().is_some_and(|slot| self.blocked.contains(slot)) {
                continue;
            }
            let tank = CompartmentId(key.1.clone());
            let left = from.and_then(|slot| self.slots.get_mut(&slot)).map_or(0.0, |b| b.pump_out(&tank, secs * TANK_PUMP_PER_SEC));
            if left <= 1e-3 {
                self.assigned.insert(key.clone(), next);
                self.changing.remove(&key);
            }
        }
    }

    /// Number of the next rupture at a site. Unique across its tanks: an incident is named by site
    /// and number only, so tanks that burst in the same step must not share one.
    pub fn take_incident_sequence(&mut self, site_id: u64, tank: &str) -> u64 {
        let sequence = self.next_sequence.iter().filter(|((site, _), _)| *site == site_id).map(|(_, next)| *next).max().unwrap_or(1);
        self.next_sequence.insert((site_id, tank.to_owned()), sequence.saturating_add(1));
        sequence
    }

    /// A repaired tank takes stock again, and can spill again.
    pub fn reopen_repaired(&mut self, site_id: u64, holds: impl Fn(&str) -> bool) {
        let repaired: Vec<_> = self.breached.iter().filter(|(site, tank)| *site == site_id && holds(tank)).cloned().collect();
        for key in repaired {
            self.closed.remove(&key);
            self.breached.remove(&key);
        }
    }
}

/// Physical quantity of one canonical slot on the authoritative node.
#[must_use]
pub fn node_slot_amount(node: &ResourceFlowNode, slot: &CanonicalSlot) -> f32 {
    match slot {
        CanonicalSlot::Typed(resource) => node.inventory.get(resource).copied().unwrap_or(0.0),
        CanonicalSlot::Tag(tag) => node.buffer_by_tag.get(tag).copied().unwrap_or(0.0),
    }
}

fn set_node_slot_amount(node: &mut ResourceFlowNode, slot: &CanonicalSlot, value: f32) {
    match slot {
        CanonicalSlot::Typed(resource) => {
            node.inventory.insert(*resource, value);
        }
        CanonicalSlot::Tag(tag) => {
            node.buffer_by_tag.insert(tag.clone(), value);
        }
    }
}

fn rates_from_tags(tags: &[String], default_rate: f32) -> Vec<ResourceRate> {
    tags.iter()
        .map(|tag| ResourceRate {
            tag: tag.clone(),
            resource: resource_type_from_tag(tag),
            rate_per_tick: default_rate,
        })
        .collect()
}

/// Build a flow node from an authoritative building definition.
#[must_use]
pub fn flow_node_from_definition(def: &BuildingDefinition) -> ResourceFlowNode {
    // Throughput follows the catalog's base draw: a Utility room share (APS-TAG-SIM) raises
    // demand only, so divide it back out.
    let base_power = def.power_consumption / (1.0 + def.utility_share.clamp(0.0, 1.0));
    let throughput_limit = def.installed_capacity_per_tick
        .map(|capacity| if capacity.is_finite() { capacity.max(0.0) } else { 0.0 })
        .unwrap_or_else(|| (base_power / 10.0).max(1.0));
    ResourceFlowNode {
        catalog_id: def.base_catalog_id.clone(),
        inventory: HashMap::new(),
        buffer_by_tag: HashMap::new(),
        throughput_limit,
        production: rates_from_tags(&def.produces,
            if def.installed_capacity_per_tick.is_some() { throughput_limit } else { 1.0 }),
        consumption: rates_from_tags(&def.consumes,
            if def.installed_capacity_per_tick.is_some() { throughput_limit } else { 1.0 }),
        output_buffer_cap: sanitize_output_buffer_cap(def.output_buffer_cap),
    }
}

/// A non-finite or non-positive cap would make every plant permanently full: fall back to the default.
fn sanitize_output_buffer_cap(cap: f32) -> f32 {
    if cap.is_finite() && cap > 0.0 {
        cap
    } else {
        OUTPUT_BUFFER_CAP
    }
}

fn chain_catalog_order(chain_id: &str) -> &'static [&'static str] {
    match chain_id {
        "aluminum_primary" => &[
            "aluminum_bauxite_mine",
            "aluminum_alumina_refinery",
            "aluminum_smelter1",
            "aluminum_fabrication_plant",
        ],
        "concrete_portland" => &[
            "concrete_aggregate_mine",
            "concrete_cement_kiln",
            "concrete_mixer_plant",
        ],
        // Distinct kiln/mixer catalog ids — do not alias portland (TRADE-SC-RUNTIME).
        "concrete_geopolymer" => &[
            "concrete_aggregate_mine",
            "concrete_cement_kiln_geopolymer",
            "concrete_mixer_geopolymer",
        ],
        "petroleum" => &["industrial_oil_well", "industrial_fuel_refinery"],
        // UAS discrete plants use ManufacturingNode + order-sim bridge (no ResourceFlow edges).
        "uas_assembly" => &[],
        _ => &[],
    }
}

fn infer_edge_buffer_tag(up: &ResourceFlowNode, down: &ResourceFlowNode) -> Option<String> {
    for c in &down.consumption {
        if up
            .production
            .iter()
            .any(|p| p.tag.eq_ignore_ascii_case(&c.tag))
        {
            return Some(c.tag.clone());
        }
    }
    None
}

pub fn register_resource_flow_nodes_system(
    registry_buildings: Res<crate::construction::BuildingDefinitionRegistry>,
    mut commands: Commands,
    q: Query<
        (Entity, &crate::economy::activation::BuildingDefinitionRef),
        (
            With<crate::economy::activation::IndustrialFacilityActivated>,
            Without<ResourceFlowNodeRegistered>,
        ),
    >,
) {
    for (entity, def_ref) in &q {
        let Some(def) = registry_buildings.get(def_ref.catalog_id.as_str()) else {
            continue;
        };
        // P2/P3: discrete UAS plants use ManufacturingOutputBuffers — skip flow double-count.
        if crate::entities::production::core::catalog_is_discrete_mfg_plant(
            crate::economy::supply_chain::production_catalog_id_for_def(def)) {
            continue;
        }
        let node = flow_node_from_definition(def);
        commands.entity(entity).insert((
            node,
            ResourceFlowNodeRegistered,
            FacilityFlowState {
                starved: false,
                output_scale: 1.0,
                output_full: false,
            },
        ));
    }
}

fn flow_edge_exists(flow: &ResourceFlowRegistry, from: Entity, to: Entity) -> bool {
    flow.edges
        .iter()
        .any(|e| e.from == from && e.to == to)
}

pub fn link_supply_chain_edges_system(
    mut flow: ResMut<ResourceFlowRegistry>,
    mut commands: Commands,
    pending: Query<
        Entity,
        (
            With<ResourceFlowNodeRegistered>,
            With<IndustrialSupplyChainMembership>,
            Without<SupplyChainEdgesLinked>,
        ),
    >,
    nodes: Query<
        (
            Entity,
            &ResourceFlowNode,
            &IndustrialSupplyChainMembership,
        ),
        With<ResourceFlowNodeRegistered>,
    >,
) {
    let pending: Vec<Entity> = pending.iter().collect();
    if pending.is_empty() {
        return;
    }

    // Catalog id → entity (shared steps e.g. aggregate mine may carry portland membership
    // while geopolymer kiln/mixer sit on concrete_geopolymer).
    let mut catalog_to_entity: HashMap<String, Entity> = HashMap::new();
    let mut node_snap: HashMap<Entity, ResourceFlowNode> = HashMap::new();
    let mut active_chains: HashMap<String, ()> = HashMap::new();

    for (entity, node, membership) in &nodes {
        node_snap.insert(entity, node.clone());
        catalog_to_entity.insert(node.catalog_id.clone(), entity);
        active_chains.insert(membership.chain_id.clone(), ());
    }

    for chain_id in active_chains.keys() {
        let order = chain_catalog_order(chain_id);
        for pair in order.windows(2) {
            let (from_id, to_id) = (pair[0], pair[1]);
            let (Some(&from_e), Some(&to_e)) =
                (catalog_to_entity.get(from_id), catalog_to_entity.get(to_id))
            else {
                continue;
            };
            if flow_edge_exists(&flow, from_e, to_e) {
                continue;
            }
            let buffer_tag = node_snap
                .get(&from_e)
                .and_then(|up| node_snap.get(&to_e).map(|down| infer_edge_buffer_tag(up, down)))
                .flatten();
            flow.add_edge(ResourceFlowEdge {
                from: from_e,
                to: to_e,
                transport_mode: TransportMode::Truck,
                max_rate: 4.0,
                latency_ticks: 1.0,
                path_open: false,
                route_handle: None,
                buffer_tag,
            });
        }
    }

    for entity in pending {
        let linked = flow
            .edges
            .iter()
            .any(|e| e.from == entity || e.to == entity);
        if linked {
            commands.entity(entity).insert(SupplyChainEdgesLinked);
        }
    }
}

/// Produce up to the throughput cap, never past the node's `output_buffer_cap` per tag.
/// Returns `true` when every output buffer is full (backpressure: the plant is idle).
fn add_production(
    node: &mut ResourceFlowNode,
    scale: f32,
    produced_by_tag: &mut std::collections::BTreeMap<String, f32>,
) -> bool {
    let cap = node.throughput_limit * scale;
    let buffer_cap = node.output_buffer_cap;
    let mut produced = 0.0f32;
    let mut full = 0usize;
    for i in 0..node.production.len() {
        let (tag, resource, rate) = {
            let r = &node.production[i];
            (r.tag.clone(), r.resource, r.rate_per_tick)
        };
        let have = match resource {
            Some(rt) => node.inventory.get(&rt).copied().unwrap_or(0.0),
            None => node.buffer_by_tag.get(&tag).copied().unwrap_or(0.0),
        };
        let room = (buffer_cap - have).max(0.0);
        if room <= f32::EPSILON {
            full += 1;
            continue;
        }
        if produced >= cap {
            continue;
        }
        let amount = rate.min(cap - produced).min(room);
        produced += amount;
        if amount > 0.0 {
            *produced_by_tag.entry(tag.clone()).or_insert(0.0) += amount;
        }
        if let Some(rt) = resource {
            *node.inventory.entry(rt).or_insert(0.0) += amount;
        } else {
            *node.buffer_by_tag.entry(tag).or_insert(0.0) += amount;
        }
    }
    !node.production.is_empty() && full == node.production.len()
}

/// Output tags in the order of `RefineryOperation::shares_permille`.
pub const REFINERY_OUTPUT_TAGS: [&str; 4] = ["Gasoline", "Diesel", "JetFuel", "Residue"];

struct RefineryStep {
    /// Some output with a positive share has no room left: the plant stands idle.
    full: bool,
    /// Crude was not the limit (a starved plant decays its output scale).
    fed: bool,
    measurement: Option<RefineryTickMeasurement>,
}

/// One refinery step. Batch = cap * capacity, scaled down to the tightest output buffer and to the
/// crude on hand. Crude drawn equals the product written, so mass is conserved; nothing is discarded.
/// No shares (all zero) means no output and no draw.
fn refinery_batch_step(
    node: &mut ResourceFlowNode,
    scale: f32,
    inputs: Option<&FacilityInputs>,
    op: &crate::economy::refinery_operation::RefineryOperation,
    produced_by_tag: &mut std::collections::BTreeMap<String, f32>,
    tick: u64,
) -> RefineryStep {
    if op.shares_permille == [0; 4] {
        return RefineryStep { full: false, fed: true, measurement: None };
    }
    let throughput_limit = node.throughput_limit;
    let capacity_permille = f32::from(op.capacity_permille.min(1000));
    let capacity_at_supply = |supply: f32| {
        (throughput_limit * (scale * supply) * capacity_permille / 1000.0).max(0.0)
    };
    let process_capacity = capacity_at_supply(1.0);
    let staffed_capacity = inputs
        .map(|inputs| inputs.workforce.clamp(0.0, 1.0))
        .filter(|ratio| *ratio < 1.0)
        .map(capacity_at_supply);
    let powered_capacity = inputs
        .map(|inputs| inputs.power.clamp(0.0, 1.0))
        .filter(|ratio| *ratio < 1.0)
        .map(capacity_at_supply);
    let cap = process_capacity
        .min(staffed_capacity.unwrap_or(process_capacity))
        .min(powered_capacity.unwrap_or(process_capacity));
    let buffer_cap = node.output_buffer_cap;
    let mut room_batch = f32::INFINITY;
    for (tag, share) in REFINERY_OUTPUT_TAGS.iter().zip(op.shares_permille) {
        if share == 0 {
            continue;
        }
        let have = match resource_type_from_tag(tag) {
            Some(rt) => node.inventory.get(&rt).copied().unwrap_or(0.0),
            None => node.buffer_by_tag.get(*tag).copied().unwrap_or(0.0),
        };
        room_batch = room_batch.min((buffer_cap - have).max(0.0) * 1000.0 / f32::from(share));
    }
    let full = room_batch <= f32::EPSILON;
    let room_batch = if full { 0.0 } else { room_batch };
    let oil = node.inventory.get(&ResourceType::Oil).copied().unwrap_or(0.0);
    let want = cap.min(room_batch);
    let batch = want.min(oil.max(0.0));
    let mut products = [0.0; 4];
    if batch > 0.0 {
        node.inventory.insert(ResourceType::Oil, oil - batch);
        for ((tag, share), product) in REFINERY_OUTPUT_TAGS.iter().zip(op.shares_permille).zip(&mut products) {
            let amount = batch * f32::from(share) / 1000.0;
            if amount <= 0.0 {
                continue;
            }
            *product = amount;
            *produced_by_tag.entry((*tag).to_owned()).or_insert(0.0) += amount;
            match resource_type_from_tag(tag) {
                Some(rt) => *node.inventory.entry(rt).or_insert(0.0) += amount,
                None => *node.buffer_by_tag.entry((*tag).to_owned()).or_insert(0.0) += amount,
            }
        }
    }
    RefineryStep {
        full,
        fed: full || oil + f32::EPSILON >= want,
        measurement: Some(RefineryTickMeasurement {
            tick,
            processed: batch,
            products,
            process_capacity,
            crude_supply: oil.max(0.0),
            staffed_capacity,
            powered_capacity,
            output_room: room_batch,
        }),
    }
}

fn try_consume(node: &mut ResourceFlowNode, scale: f32) -> bool {
    let mut ok = true;
    for rate in &node.consumption {
        // Labour / electricity come from `FacilityInputs`, not from a stocked buffer.
        if crate::economy::facility_inputs::is_supply_input_tag(&rate.tag) {
            continue;
        }
        let need = rate.rate_per_tick * scale;
        if let Some(rt) = rate.resource {
            let have = node.inventory.get(&rt).copied().unwrap_or(0.0);
            if have >= need {
                node.inventory.insert(rt, have - need);
            } else {
                ok = false;
            }
        } else {
            let have = node.buffer_by_tag.get(&rate.tag).copied().unwrap_or(0.0);
            if have >= need {
                node.buffer_by_tag.insert(rate.tag.clone(), have - need);
            } else {
                ok = false;
            }
        }
    }
    ok
}

/// Move buffer along an open edge. Geography cut (`path_open == false`) transfers nothing.
/// Freight production path uses [`InTransitLedger`](crate::economy::logistics::InTransitLedger);
/// this helper is the resource-flow gate for trade-geography proofs and unit checks.
#[must_use]
pub fn transfer_along_edge(
    edge: &ResourceFlowEdge,
    from: &mut ResourceFlowNode,
    to: &mut ResourceFlowNode,
) -> f32 {
    if !edge.path_open {
        return 0.0;
    }
    let mut moved = 0.0f32;
    if let Some(tag) = edge.buffer_tag.as_ref() {
        let available = from.buffer_by_tag.get(tag).copied().unwrap_or(0.0);
        let amount = available.min(edge.max_rate);
        if amount > 0.0 {
            from.buffer_by_tag.insert(tag.clone(), available - amount);
            *to.buffer_by_tag.entry(tag.clone()).or_insert(0.0) += amount;
            moved += amount;
        }
        return moved;
    }
    moved
}

/// One production / consumption step per [`SimStepClock`] step (`rate_per_tick` is per sim second).
pub fn propagate_resource_flow_system(
    clock: Res<SimStepClock>,
    mut witness: ResMut<ResourceFlowSimStats>,
    mut measurements: Option<ResMut<crate::economy::production_metrics::FlowProductionMeasurements>>,
    mut nodes: Query<(
        Entity,
        &mut ResourceFlowNode,
        &mut FacilityFlowState,
        Option<&crate::economy::facility_inputs::FacilityInputs>,
        Option<&crate::economy::refinery_operation::RefineryOperation>,
    )>,
) {
    if clock.due == 0 { return; }
    if let Some(metrics) = measurements.as_deref_mut() {
        metrics.by_entity.clear();
        metrics.refinery_by_entity.clear();
    }
    for remaining in (0..clock.due).rev() {
        let tick = clock.steps.saturating_sub(u64::from(remaining));
        propagate_resource_flow_step(&mut witness, &mut nodes, measurements.as_deref_mut(), tick, clock.due);
    }
}

fn propagate_resource_flow_step(
    witness: &mut ResourceFlowSimStats,
    nodes: &mut Query<(
        Entity,
        &mut ResourceFlowNode,
        &mut FacilityFlowState,
        Option<&crate::economy::facility_inputs::FacilityInputs>,
        Option<&crate::economy::refinery_operation::RefineryOperation>,
    )>,
    mut measurements: Option<&mut crate::economy::production_metrics::FlowProductionMeasurements>,
    tick: u64,
    ticks: u32,
) {
    // Freight moves via [`InTransitLedger`](crate::economy::logistics::InTransitLedger) — no teleport.
    for (entity, mut node, mut state, inputs, refinery) in nodes.iter_mut() {
        if node.feeds_grid() {
            // Its output is the grid's megawatts, not stock. Fuel cover is `thermal_fuel_cover`.
            *state = FacilityFlowState { starved: false, output_scale: 1.0, output_full: false };
            continue;
        }
        let mut produced = std::collections::BTreeMap::new();
        // Workforce and power cap output; material starvation decays `output_scale` on top.
        let supply = inputs.map_or(1.0, crate::economy::facility_inputs::FacilityInputs::factor);
        let snapshot = |node: &ResourceFlowNode| -> Vec<(String, f32)> {
            node.consumption.iter()
                .filter(|rate| !crate::economy::facility_inputs::is_supply_input_tag(&rate.tag))
                .map(|rate| (rate.tag.clone(), crate::economy::facility_report::node_amount(node, &rate.tag)))
                .collect()
        };
        let (before, fed) = if let Some(op) = refinery {
            // Refinery with shares: crude is drawn inside the batch so Oil in equals product out.
            let before = snapshot(&node);
            let step = refinery_batch_step(&mut node, state.output_scale, inputs, op, &mut produced, tick);
            if let Some((metrics, measurement)) = measurements.as_deref_mut().zip(step.measurement) {
                metrics.refinery_by_entity.insert(entity, measurement);
            }
            state.output_full = step.full;
            (before, step.fed)
        } else {
            state.output_full = add_production(
                &mut node,
                state.output_scale * supply,
                &mut produced,
            );
            // A plant with nowhere to put product stands idle: it draws no inputs and does not starve.
            // Inputs are drawn at the rate output runs: an unstaffed / unpowered plant (supply 0)
            // makes nothing and must not burn its buffer either.
            let before = snapshot(&node);
            let fed = state.output_full || try_consume(&mut node, state.output_scale * supply);
            (before, fed)
        };
        for (tag, amount) in &produced {
            *witness.produced_by_tag.entry(tag.clone()).or_default() += amount;
        }
        if let Some(metrics) = measurements.as_deref_mut() {
            let row = metrics.by_entity.entry(entity).or_default();
            row.tick = tick;
            row.ticks = ticks;
            for (tag, amount) in produced {
                *row.produced_by_tag.entry(tag).or_default() += amount;
            }
            let consumed = row.consumed_by_tag.get_or_insert_with(Default::default);
            for (tag, amount) in before {
                let debit = (amount - crate::economy::facility_report::node_amount(&node, &tag)).max(0.0);
                *consumed.entry(tag).or_default() += debit;
            }
        }
        state.starved = !fed;
        if !fed {
            state.output_scale = (state.output_scale * 0.85).max(0.1);
            witness.starvation_events = witness.starvation_events.saturating_add(1);
        } else {
            state.output_scale = 1.0;
        }
    }

    witness.ticks_propagated = witness.ticks_propagated.saturating_add(1);
}

pub fn apply_starvation_to_smelter_system(
    clock: Res<SimStepClock>,
    mut q: Query<(&FacilityFlowState, &mut AluminumSmelterRuntime)>,
) {
    let decay = 0.55f32.powi(clock.due as i32);
    for (flow, mut smelter) in &mut q {
        if flow.starved {
            smelter.current_efficiency = (smelter.current_efficiency * decay).max(0.05);
        }
    }
}

pub fn collect_grid_overload_witness_system(
    mut reader: MessageReader<crate::entities::production::power::GridOverloadEvent>,
    mut witness: ResMut<ResourceFlowSimStats>,
) {
    witness.overload_events_this_frame = 0;
    for _ in reader.read() {
        witness.overload_events_this_frame = witness.overload_events_this_frame.saturating_add(1);
        witness.overload_events_total = witness.overload_events_total.saturating_add(1);
    }
}

pub fn transformer_thermal_stress_system(
    clock: Res<SimStepClock>,
    flow: Option<Res<crate::entities::production::power::PowerFlowBook>>,
    mut q: Query<
        (
            Entity,
            &mut crate::entities::production::power::ThermalComponent,
        ),
        With<crate::entities::production::power::TransformerComponent>,
    >,
) {
    let steps = clock.due as f32;
    let Some(flow) = flow else {
        return;
    };
    for (entity, mut thermal) in &mut q {
        let ratio = flow
            .yard_loading
            .get(&entity)
            .map(|l| l.mw / l.rating_mw.max(f32::EPSILON))
            .unwrap_or(0.0);
        if ratio > 1.0 {
            thermal.current_temperature = (thermal.current_temperature + (ratio - 1.0) * 2.5 * steps)
                .min(thermal.max_temperature);
        } else {
            thermal.current_temperature = (thermal.current_temperature - 0.05 * steps).max(25.0);
        }
    }
}

pub fn economy_sim_running(ctrl: Res<SimControlState>) -> bool {
    ctrl.should_tick()
}

pub struct ResourceFlowPlugin;

impl Plugin for ResourceFlowPlugin {
    fn build(&self, app: &mut App) {
        crate::systems::sim_control::ensure_sim_step_clock(app);
        app.add_plugins(crate::economy::refinery_operation::RefineryOperationPlugin);
        app.init_resource::<crate::economy::production_metrics::FlowProductionMeasurements>()
            .init_resource::<ResourceFlowRegistry>()
            .init_resource::<ResourceFlowSimStats>()
            .add_message::<crate::entities::production::power::GridOverloadEvent>()
            .add_systems(
                Update,
                (
                    register_resource_flow_nodes_system,
                    link_supply_chain_edges_system,
                    crate::economy::backup_power::fit_backup_power_system,
                )
                    .chain()
                    .after(crate::economy::activation::activate_industrial_facilities_system),
            )
            .add_systems(
                Update,
                (
                    crate::economy::backup_power::update_backup_power_system
                        .after(crate::construction::studio_equipment_state::StudioEquipmentSet::Apply)
                        .after(crate::entities::production::power::compute_power_flow_system),
                    crate::economy::facility_inputs::update_facility_inputs_system,
                    propagate_resource_flow_system,
                    apply_starvation_to_smelter_system,
                    transformer_thermal_stress_system,
                )
                    .chain()
                    .after(crate::economy::logistics::LogisticsSimulationSet::FreightDispatch)
                    .after(SimControlSystemSet::AdvanceSimTick)
                    .run_if(sim_step_due),
            )
            .add_systems(
                Update,
                collect_grid_overload_witness_system
                    .after(crate::entities::production::power::grid_topology::emit_grid_overload_from_flow_system)
                    .run_if(economy_sim_running),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::economy::activation::{
        activate_industrial_facilities_system, BuildingDefinitionRef,
    };
    use crate::entities::production::aluminum::AluminumSmelterRuntime;
    use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase};
    use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, SiteId};

    fn spawn_operational(app: &mut App, catalog_id: &str, site_id: u64, origin: BuildSiteTile) -> Entity {
        app.world_mut()
            .spawn((
                ConstructionSite {
                    site_id,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                PlannedSite {
                    site_id: SiteId(site_id),
                    origin,
                    footprint: FootprintTiles { width: 3, depth: 2 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some(catalog_id.into()),
                    placement: None,
                },
                BuildingDefinitionRef {
                    catalog_id: catalog_id.into(),
                },
                Transform::from_translation(crate::economy::site_placement::site_world_position(
                    origin,
                )),
                GlobalTransform::default(),
            ))
            .id()
    }

    fn flow_test_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(crate::economy::logistics::LogisticsThroughputPlugin);
        app.insert_resource(load_building_definitions_from_dir(default_buildings_dir()));
        app.insert_resource(SimControlState::default());
        app.insert_resource(crate::strategic::LogisticsGraph::default());
        app.insert_resource(crate::systems::transport::TransportNavExport::default());
        app.insert_resource(crate::systems::transport::TransportEdgeDirectory::default());
        app.insert_resource(crate::systems::transport::TransportFieldStore::default());
        app.init_resource::<ResourceFlowRegistry>();
        app.init_resource::<ResourceFlowSimStats>();
        app.add_systems(
            Update,
            (
                activate_industrial_facilities_system,
                register_resource_flow_nodes_system,
                link_supply_chain_edges_system,
                propagate_resource_flow_system,
                apply_starvation_to_smelter_system,
            )
                .chain()
                .after(SimControlSystemSet::AdvanceSimTick),
        );
        app
    }

    /// One gameplay step: advance the sim clock one step, then run a frame.
    fn step(app: &mut App) {
        app.world_mut()
            .resource_mut::<crate::systems::sim_control::SimTimeMicros>()
            .0 += crate::systems::sim_control::SIM_STEP_MICROS;
        app.update();
    }

    #[test]
    fn refinery_batch_scales_to_tightest_buffer_and_balances_oil() {
        use crate::economy::refinery_operation::RefineryOperation;
        let mut node = ResourceFlowNode {
            catalog_id: "industrial_fuel_refinery".into(),
            inventory: HashMap::from([(ResourceType::Oil, 100.0)]),
            buffer_by_tag: HashMap::from([("Residue".to_owned(), 190.0)]),
            throughput_limit: 40.0,
            production: Vec::new(),
            consumption: Vec::new(),
            output_buffer_cap: 200.0,
        };
        let op = RefineryOperation { shares_permille: [300, 250, 120, 330], ..Default::default() };
        let mut produced = std::collections::BTreeMap::new();
        let step = refinery_batch_step(&mut node, 1.0, None, &op, &mut produced, 1);
        // Residue room 10 at a 330 share limits the batch to 10 * 1000 / 330.
        let batch = 10.0 * 1000.0 / 330.0;
        let made: f32 = produced.values().sum();
        assert!(!step.full && step.fed);
        assert!((made - batch).abs() < 1e-3, "made {made}");
        let oil_drawn = 100.0 - node.inventory[&ResourceType::Oil];
        assert!((oil_drawn - made).abs() < 1e-3, "oil {oil_drawn} vs {made}");
        assert!(node.buffer_by_tag["Residue"] <= 200.0 + 1e-3);
        let sample = step.measurement.unwrap();
        assert_eq!(sample.tick, 1);
        assert_eq!(sample.processed, batch);
        assert!((sample.products.iter().sum::<f32>() - made).abs() < 1e-3);
        assert!(sample
            .limiting_stages()
            .eq([crate::economy::production_metrics::RefineryLimit::OutputRoom]));
        // A completely full Residue buffer idles the plant and draws no crude.
        node.buffer_by_tag.insert("Residue".into(), 200.0);
        let oil = node.inventory[&ResourceType::Oil];
        let step = refinery_batch_step(&mut node, 1.0, None, &op, &mut produced, 2);
        assert!(step.full);
        assert_eq!(node.inventory[&ResourceType::Oil], oil);
        assert_eq!(step.measurement.unwrap().processed, 0.0);
    }

    #[test]
    fn refinery_measurement_reports_tied_supply_and_staffing_limits() {
        use crate::economy::production_metrics::RefineryLimit;
        use crate::economy::refinery_operation::RefineryOperation;

        let mut node = ResourceFlowNode {
            catalog_id: "industrial_fuel_refinery".into(),
            inventory: HashMap::from([(ResourceType::Oil, 20.0)]),
            buffer_by_tag: HashMap::new(),
            throughput_limit: 40.0,
            production: Vec::new(),
            consumption: Vec::new(),
            output_buffer_cap: 200.0,
        };
        let op = RefineryOperation { shares_permille: [300, 250, 120, 330], ..Default::default() };
        let inputs = FacilityInputs { workforce: 0.5, power: 0.75, ..Default::default() };
        let mut produced = std::collections::BTreeMap::new();
        let step = refinery_batch_step(&mut node, 1.0, Some(&inputs), &op, &mut produced, 42);
        let sample = step.measurement.unwrap();
        assert_eq!(sample.processed, 20.0);
        assert_eq!(sample.powered_capacity, Some(30.0));
        assert!(sample.limiting_stages().eq([RefineryLimit::CrudeSupply, RefineryLimit::Workforce]));
        assert_eq!(node.inventory[&ResourceType::Oil], 0.0);
    }

    #[test]
    fn refinery_readout_publishes_the_final_tick_of_a_catchup_frame() {
        use crate::economy::production_metrics::{FlowProductionMeasurements, RefineryLimit};
        use crate::economy::refinery_operation::RefineryOperation;

        let mut app = App::new();
        app.insert_resource(SimStepClock { steps: 42, due: 2, ..Default::default() })
            .init_resource::<ResourceFlowSimStats>()
            .init_resource::<FlowProductionMeasurements>()
            .add_systems(Update, propagate_resource_flow_system);
        let site = app.world_mut().spawn((
            ResourceFlowNode {
                catalog_id: "industrial_fuel_refinery".into(),
                inventory: HashMap::from([(ResourceType::Oil, 25.0)]),
                buffer_by_tag: HashMap::new(),
                throughput_limit: 20.0,
                production: Vec::new(),
                consumption: Vec::new(),
                output_buffer_cap: 200.0,
            },
            FacilityFlowState { output_scale: 1.0, ..Default::default() },
            RefineryOperation { shares_permille: [300, 250, 120, 330], ..Default::default() },
        )).id();

        app.update();

        let metrics = app.world().resource::<FlowProductionMeasurements>();
        let sample = &metrics.refinery_by_entity[&site];
        assert_eq!((sample.tick, sample.processed, sample.products[1]), (42, 5.0, 1.25));
        assert!(sample.limiting_stages().eq([RefineryLimit::CrudeSupply]));
        assert_eq!(metrics.by_entity[&site].produced_by_tag["Diesel"], 6.25);
    }

    #[test]
    fn maps_concrete_and_electricity_tags() {
        assert_eq!(resource_type_from_tag("Concrete"), Some(ResourceType::Concrete));
        assert_eq!(
            resource_type_from_tag("Electricity"),
            Some(ResourceType::Electricity)
        );
        assert_eq!(resource_type_from_tag("Bauxite"), None);
    }

    #[test]
    fn legacy_fuel_tag_maps_to_diesel() {
        assert_eq!(resource_type_from_tag("Fuel"), Some(ResourceType::Diesel));
        assert_eq!(resource_type_from_tag("fuel"), Some(ResourceType::Diesel));
        assert_eq!(resource_type_from_tag("Diesel"), Some(ResourceType::Diesel));
        assert_eq!(resource_type_from_tag("Gasoline"), Some(ResourceType::Gasoline));
        assert_eq!(resource_type_from_tag("JetFuel"), Some(ResourceType::JetFuel));
    }

    #[test]
    fn smelter_node_lists_alumina_consume_and_aluminum_produce() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let def = reg.get("aluminum_smelter1").expect("smelter def");
        let node = flow_node_from_definition(def);
        assert!(node.consumption.iter().any(|r| r.tag == "Alumina"));
        assert!(node.production.iter().any(|r| r.tag == "Aluminum"));
    }

    #[test]
    fn refinery_variant_links_to_its_base_process_chain() {
        const VARIANT: &str = "industrial_fuel_refinery.compact";
        let mut app = flow_test_app();
        let mut registry = app
            .world_mut()
            .resource_mut::<crate::construction::BuildingDefinitionRegistry>();
        let mut def = registry.get("industrial_fuel_refinery").unwrap().clone();
        def.id = VARIANT.into();
        def.supply_chain_role = None;
        registry.by_id.insert(def.id.clone(), def);

        let well = spawn_operational(&mut app, "industrial_oil_well", 1, BuildSiteTile { x: 0, z: 0 });
        let refinery = spawn_operational(&mut app, VARIANT, 2, BuildSiteTile { x: 5, z: 0 });
        step(&mut app);
        let membership = app.world()
            .get::<crate::economy::supply_chain::IndustrialSupplyChainMembership>(refinery)
            .unwrap();
        assert_eq!(membership.chain_id, "petroleum");
        assert!(flow_edge_exists(app.world().resource::<ResourceFlowRegistry>(), well, refinery));
    }

    #[test]
    fn aluminum_chain_links_edges() {
        let mut app = flow_test_app();
        spawn_operational(&mut app, "aluminum_bauxite_mine", 1, BuildSiteTile { x: 0, z: 0 });
        spawn_operational(
            &mut app,
            "aluminum_alumina_refinery",
            2,
            BuildSiteTile { x: 1, z: 0 },
        );
        spawn_operational(&mut app, "aluminum_smelter1", 3, BuildSiteTile { x: 2, z: 0 });
        step(&mut app);
        assert!(
            app.world().resource::<ResourceFlowRegistry>().edges.len() >= 2,
            "expected mine→refinery→smelter edges"
        );
    }

    #[test]
    fn geopolymer_chain_links_edges() {
        let mut app = flow_test_app();
        spawn_operational(
            &mut app,
            "concrete_aggregate_mine",
            21,
            BuildSiteTile { x: 0, z: 0 },
        );
        spawn_operational(
            &mut app,
            "concrete_cement_kiln_geopolymer",
            22,
            BuildSiteTile { x: 1, z: 0 },
        );
        spawn_operational(
            &mut app,
            "concrete_mixer_geopolymer",
            23,
            BuildSiteTile { x: 2, z: 0 },
        );
        step(&mut app);
        assert!(
            app.world().resource::<ResourceFlowRegistry>().edges.len() >= 2,
            "expected geopolymer mine→kiln→mixer edges"
        );
    }

    #[test]
    fn starved_smelter_drops_efficiency_when_upstream_empty() {
        let mut app = flow_test_app();
        spawn_operational(&mut app, "aluminum_smelter1", 10, BuildSiteTile { x: 0, z: 0 });
        step(&mut app);
        for _ in 0..8 {
            step(&mut app);
        }
        let mut smelter_e = None;
        let mut q = app
            .world_mut()
            .query::<(Entity, &ResourceFlowNode, &AluminumSmelterRuntime)>();
        for (entity, node, smelter) in q.iter(app.world()) {
            if node.catalog_id == "aluminum_smelter1" {
                smelter_e = Some((entity, smelter.current_efficiency));
                break;
            }
        }
        let (entity, eff) = smelter_e.expect("smelter entity");
        assert!(
            app.world().get::<FacilityFlowState>(entity).is_some_and(|f| f.starved),
            "smelter should be starved without upstream alumina"
        );
        assert!(eff < 0.88, "starvation should reduce efficiency from 0.88");
    }

    #[test]
    fn blocked_edge_transfers_nothing() {
        let mut from = ResourceFlowNode {
            catalog_id: "a".into(),
            inventory: HashMap::new(),
            buffer_by_tag: HashMap::from([("Bauxite".into(), 10.0)]),
            throughput_limit: 5.0,
            production: vec![],
            consumption: vec![],
            output_buffer_cap: OUTPUT_BUFFER_CAP,
        };
        let mut to = flow_node_from_definition(
            load_building_definitions_from_dir(default_buildings_dir())
                .get("aluminum_alumina_refinery")
                .expect("def"),
        );
        let edge = ResourceFlowEdge {
            from: Entity::PLACEHOLDER,
            to: Entity::PLACEHOLDER,
            transport_mode: TransportMode::Truck,
            max_rate: 5.0,
            latency_ticks: 0.0,
            path_open: false,
            route_handle: None,
            buffer_tag: Some("Bauxite".into()),
        };
        let moved = transfer_along_edge(&edge, &mut from, &mut to);
        assert_eq!(moved, 0.0);
        assert_eq!(to.buffer_by_tag.get("Bauxite").copied().unwrap_or(0.0), 0.0);
    }

    fn producer(cap: f32) -> ResourceFlowNode {
        ResourceFlowNode {
            catalog_id: "store".into(),
            inventory: HashMap::new(),
            buffer_by_tag: HashMap::from([("Cement".to_string(), OUTPUT_BUFFER_CAP - 1.0)]),
            throughput_limit: 10.0,
            production: rates_from_tags(&["Cement".to_string()], 5.0),
            consumption: vec![],
            output_buffer_cap: cap,
        }
    }

    #[test]
    fn power_plants_store_no_electricity_and_a_dam_orders_no_water() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let mut app = App::new();
        app.init_resource::<ResourceFlowSimStats>()
            .insert_resource(SimStepClock { due: 5, steps: 5, ..SimStepClock::default() })
            .add_systems(Update, propagate_resource_flow_system);
        for id in ["dam_embankment_hydro_v1", "dam_gravity_hydro_v1", "utilities_coal_plant", "wind_turbine_class_iii"] {
            let node = flow_node_from_definition(reg.get(id).expect(id));
            assert!(node.feeds_grid(), "{id}");
            if id.starts_with("dam_") {
                assert!(node.consumption.iter().all(|r| crate::economy::facility_inputs::is_supply_input_tag(&r.tag)), "{id}");
            }
            let e = app.world_mut().spawn((node, FacilityFlowState { output_scale: 1.0, ..Default::default() })).id();
            app.update();
            let state = app.world().get::<FacilityFlowState>(e).unwrap();
            assert!(!state.output_full && !state.starved, "{id}");
            assert!(app.world().get::<ResourceFlowNode>(e).unwrap().inventory.is_empty(), "{id}");
        }
        let mill = flow_node_from_definition(reg.get("industrial_steel_mill").unwrap());
        assert!(!mill.feeds_grid(), "goods are still stored and hauled");
    }

    #[test]
    fn storage_cap_lets_output_pass_default_cap() {
        let mut stats = std::collections::BTreeMap::new();
        let mut plain = producer(OUTPUT_BUFFER_CAP);
        let mut stored = producer(crate::construction::studio_output_buffer_cap(1.0));
        for _ in 0..4 {
            let _ = add_production(&mut plain, 1.0, &mut stats);
            let _ = add_production(&mut stored, 1.0, &mut stats);
        }
        let plain_have = plain.buffer_by_tag["Cement"];
        let stored_have = stored.buffer_by_tag["Cement"];
        assert!((plain_have - OUTPUT_BUFFER_CAP).abs() < 1e-3, "default cap holds at 200: {plain_have}");
        assert!(add_production(&mut plain, 1.0, &mut stats), "default node is full");
        assert!(stored_have > OUTPUT_BUFFER_CAP + 10.0, "storage node passes 200: {stored_have}");
        assert!(!add_production(&mut stored, 1.0, &mut stats), "storage node still has room");
    }

    #[test]
    fn flow_node_takes_cap_from_definition() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let mut def = reg.get("aluminum_smelter1").expect("smelter def").clone();
        assert!((flow_node_from_definition(&def).output_buffer_cap - OUTPUT_BUFFER_CAP).abs() < 1e-3);
        def.output_buffer_cap = 450.0;
        assert!((flow_node_from_definition(&def).output_buffer_cap - 450.0).abs() < 1e-3);
        def.output_buffer_cap = f32::NAN;
        assert!((flow_node_from_definition(&def).output_buffer_cap - OUTPUT_BUFFER_CAP).abs() < 1e-3);
    }

    #[test]
    fn utility_share_raises_demand_not_throughput() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let mut def = reg.get("aluminum_smelter1").expect("smelter def").clone();
        let base = flow_node_from_definition(&def).throughput_limit;
        def.utility_share = 0.5;
        def.power_consumption *= 1.5;
        assert!((flow_node_from_definition(&def).throughput_limit - base).abs() < 1e-3);
    }

    fn diesel_node(amount: f32) -> ResourceFlowNode {
        ResourceFlowNode {
            catalog_id: "store".into(),
            inventory: HashMap::from([(ResourceType::Diesel, amount)]),
            buffer_by_tag: HashMap::new(),
            throughput_limit: 10.0,
            production: vec![],
            consumption: vec![],
            output_buffer_cap: OUTPUT_BUFFER_CAP,
        }
    }

    fn tanks_60_40() -> BTreeMap<CompartmentId, f32> {
        BTreeMap::from([
            (CompartmentId("A".into()), 60.0),
            (CompartmentId("B".into()), 40.0),
        ])
    }

    fn incident(sequence: u64) -> IncidentId {
        IncidentId { owner: 7, instance_generation: 1, sequence }
    }

    #[test]
    fn haz_alloc_empty_over_request_and_conservation() {
        let slot = CanonicalSlot::Typed(ResourceType::Diesel);
        let mut empty = SlotBalance::known(7, 1, slot.clone(), 0.0, BTreeMap::from([(CompartmentId("A".into()), 0.0)])).unwrap();
        let mut node = diesel_node(0.0);
        let receipt = empty.release(&ReleaseRequest { incident: incident(1), compartment: CompartmentId("A".into()), requested: 10.0 }, Some(&mut node)).unwrap();
        assert_eq!(receipt.accepted, 0.0);
        assert!(empty.conserved());
        assert_eq!(node.inventory[&ResourceType::Diesel], 0.0);

        let mut balance = SlotBalance::known(7, 1, slot, 100.0, tanks_60_40()).unwrap();
        let mut node = diesel_node(100.0);
        let receipt = balance.release(&ReleaseRequest { incident: incident(2), compartment: CompartmentId("A".into()), requested: 80.0 }, Some(&mut node)).unwrap();
        assert_eq!(receipt.accepted, 60.0);
        assert_eq!(balance.compartments[&CompartmentId("A".into())], 0.0);
        assert_eq!(balance.compartments[&CompartmentId("B".into())], 40.0);
        assert!((balance.physical - 40.0).abs() < 1e-4);
        assert!(balance.conserved());
        assert!((node.inventory[&ResourceType::Diesel] - 40.0).abs() < 1e-4);
    }

    #[test]
    fn haz_alloc_duplicate_and_conflicting_retries() {
        let slot = CanonicalSlot::Typed(ResourceType::Diesel);
        let mut balance = SlotBalance::known(7, 1, slot, 100.0, tanks_60_40()).unwrap();
        let mut node = diesel_node(100.0);
        let request = ReleaseRequest { incident: incident(3), compartment: CompartmentId("A".into()), requested: 30.0 };
        let first = balance.release(&request, Some(&mut node)).unwrap();
        assert_eq!(first.accepted, 30.0);
        assert!((first.physical_after - 70.0).abs() < 1e-4);
        let retry = balance.release(&request, Some(&mut node)).unwrap();
        assert_eq!(retry, first);
        assert!((node.inventory[&ResourceType::Diesel] - 70.0).abs() < 1e-4);
        let conflict = balance.release(&ReleaseRequest { incident: incident(3), compartment: CompartmentId("A".into()), requested: 10.0 }, Some(&mut node));
        assert_eq!(conflict, Err(ReleaseReject::Conflict));
        assert!((balance.physical - 70.0).abs() < 1e-4);
        assert!(balance.conserved());
    }

    #[test]
    fn haz_alloc_unknown_placement_and_aliases() {
        let mut unknown = SlotBalance::unknown(7, 1, CanonicalSlot::Typed(ResourceType::Diesel), 100.0);
        let mut node = diesel_node(100.0);
        let rejected = unknown.release(&ReleaseRequest { incident: incident(4), compartment: CompartmentId("A".into()), requested: 30.0 }, Some(&mut node));
        assert_eq!(rejected, Err(ReleaseReject::UnknownPlacement));
        assert!((node.inventory[&ResourceType::Diesel] - 100.0).abs() < 1e-4);
        assert!(unknown.conserved());
        assert_eq!(canonical_slot_from_tag("Fuel"), CanonicalSlot::Typed(ResourceType::Diesel));
        assert_eq!(canonical_slot_from_tag("fuel"), CanonicalSlot::Typed(ResourceType::Diesel));
        assert_eq!(canonical_slot_from_tag("Diesel"), CanonicalSlot::Typed(ResourceType::Diesel));
        let stale = unknown.release(&ReleaseRequest { incident: IncidentId { owner: 7, instance_generation: 2, sequence: 4 }, compartment: CompartmentId("A".into()), requested: 1.0 }, None);
        assert_eq!(stale, Err(ReleaseReject::StaleTarget));
    }

    #[test]
    fn haz_alloc_sixty_forty_split_survives_release() {
        let slot = CanonicalSlot::Typed(ResourceType::Diesel);
        let mut balance = SlotBalance::known(7, 1, slot, 100.0, tanks_60_40()).unwrap();
        assert_eq!(balance.compartments[&CompartmentId("A".into())], 60.0);
        assert_eq!(balance.compartments[&CompartmentId("B".into())], 40.0);
        assert!(balance.conserved());
        let mut node = diesel_node(100.0);
        let receipt = balance.release(&ReleaseRequest { incident: incident(5), compartment: CompartmentId("A".into()), requested: 30.0 }, Some(&mut node)).unwrap();
        assert_eq!(receipt.accepted, 30.0);
        assert_eq!(balance.compartments[&CompartmentId("A".into())], 30.0);
        assert_eq!(balance.compartments[&CompartmentId("B".into())], 40.0);
        assert!((balance.physical - 70.0).abs() < 1e-4);
        assert!(balance.conserved());
        let allocated = allocate_by_stable_ids(
            100.0,
            &[(CompartmentId("A".into()), 60.0), (CompartmentId("B".into()), 40.0)],
            &BTreeSet::new(),
            &BTreeMap::new(),
        );
        assert!((allocated[&CompartmentId("A".into())] - 60.0).abs() < 1e-3);
        assert!((allocated[&CompartmentId("B".into())] - 40.0).abs() < 1e-3);
    }

    #[test]
    fn each_product_tank_gets_its_own_product_and_keeps_it() {
        let node = ResourceFlowNode {
            production: rates_from_tags(&REFINERY_OUTPUT_TAGS.map(String::from), 1.0),
            consumption: rates_from_tags(&["Oil".into()], 1.0),
            ..diesel_node(0.0)
        };
        let mut book = PlantContentsBook::default();
        let tanks: Vec<String> = (1..=5).map(|i| format!("t{i}")).collect();
        book.assign_product_tanks(7, &node, &tanks[..4]);
        let held: BTreeSet<_> = tanks[..4]
            .iter()
            .map(|t| book.slot_of_tank(7, t, "product_tank_pen").expect("assigned"))
            .collect();
        assert_eq!(held, REFINERY_OUTPUT_TAGS.iter().map(|t| canonical_slot_from_tag(t)).collect());
        let before = book.assigned.clone();
        book.assign_product_tanks(7, &node, &tanks);
        assert!(before.iter().all(|(tank, slot)| book.assigned.get(tank) == Some(slot)));
        assert!(book.slot_of_tank(7, "t5", "product_tank_pen").is_some());
        assert_eq!(
            book.slot_of_tank(7, "x", "crude_tank_floating"),
            Some(CanonicalSlot::Typed(ResourceType::Oil))
        );
    }

    #[test]
    fn stock_made_later_reaches_open_tanks_only() {
        let id = |s: &str| CompartmentId(s.into());
        let tanks = [(id("a"), 1.0), (id("b"), 1.0)];
        let mut balance = SlotBalance::unknown(7, 1, CanonicalSlot::Typed(ResourceType::Diesel), 0.0);
        balance.place(&tanks, &BTreeSet::new());
        balance.follow_physical(40.0).unwrap();
        balance.place(&tanks, &BTreeSet::new());
        assert_eq!((balance.compartments[&id("a")], balance.compartments[&id("b")]), (20.0, 20.0));
        balance.follow_physical(60.0).unwrap();
        balance.place(&tanks, &BTreeSet::from([id("a")]));
        assert_eq!((balance.compartments[&id("a")], balance.compartments[&id("b")]), (20.0, 30.0 + 10.0));
        assert!(balance.conserved());
    }

    #[test]
    fn natural_gas_is_lng_and_gasoline_is_not() {
        let lng = CanonicalSlot::Tag(LNG_TAG.into());
        for tag in ["LNG", "Gas", "NaturalGas"] {
            assert_eq!(canonical_slot_from_tag(tag), lng, "{tag}");
        }
        assert_eq!(canonical_slot_from_tag("Gasoline"), CanonicalSlot::Typed(ResourceType::Gasoline));
        for piece in ["bullet_tank", "pressure_sphere"] {
            assert_eq!(storage_role_for_piece(piece), Some(StorageRole::Fixed(lng.clone())));
        }
    }

    /// Two tanks, diesel and gasoline; the diesel tank is told to take gasoline.
    fn changing_book(secs: f32) -> (PlantContentsBook, ResourceFlowNode) {
        let node = ResourceFlowNode {
            production: rates_from_tags(&["Diesel".into(), "Gasoline".into()], 1.0),
            ..diesel_node(30.0)
        };
        let diesel = canonical_slot_from_tag("Diesel");
        let mut book = PlantContentsBook::default();
        book.assign_product_tanks(7, &node, &["a".into(), "b".into()]);
        let mut held = SlotBalance::unknown(7, 1, diesel.clone(), 30.0);
        held.place(&[(CompartmentId("a".into()), 1.0)], &BTreeSet::new());
        book.slots.insert((7, diesel), held);
        assert!(book.request_product(7, &node, "a", &canonical_slot_from_tag("Gasoline")));
        book.pump_changing_tanks(7, secs);
        (book, node)
    }

    #[test]
    fn a_tank_runs_empty_before_it_takes_another_product() {
        let (book, _) = changing_book(20.0);
        let diesel = canonical_slot_from_tag("Diesel");
        assert_eq!(book.slot_of_tank(7, "a", "product_tank_pen"), Some(diesel.clone()), "still pumping");
        assert!(book.slots[&(7, diesel.clone())].conserved());
        let (book, _) = changing_book(40.0);
        assert_eq!(book.slot_of_tank(7, "a", "product_tank_pen"), Some(canonical_slot_from_tag("Gasoline")));
        assert!(book.changing.is_empty());
        assert_eq!(book.slots[&(7, diesel)].physical, 30.0, "no stock is lost");
    }

    #[test]
    fn a_product_change_can_be_called_off_and_foreign_products_are_refused() {
        let (mut book, node) = changing_book(1.0);
        assert!(book.request_product(7, &node, "a", &canonical_slot_from_tag("Diesel")));
        assert!(book.changing.is_empty());
        assert!(!book.request_product(7, &node, "a", &canonical_slot_from_tag("JetFuel")));
        assert!(!book.request_product(7, &node, "nowhere", &canonical_slot_from_tag("Diesel")));
    }

    #[test]
    fn ruptures_at_one_site_never_share_a_number() {
        let mut book = PlantContentsBook::default();
        let numbers = ["a", "b", "a", "c"].map(|tank| book.take_incident_sequence(7, tank));
        assert_eq!(numbers, [1, 2, 3, 4]);
        assert_eq!(book.take_incident_sequence(8, "a"), 1);
    }

    #[test]
    fn only_a_repaired_tank_reopens() {
        let mut book = PlantContentsBook::default();
        for tank in ["whole", "torn"] {
            book.closed.insert((7, tank.into()));
            book.breached.insert((7, tank.into()));
        }
        book.reopen_repaired(7, |tank| tank == "whole");
        assert_eq!(book.closed, BTreeSet::from([(7, "torn".to_owned())]));
        assert_eq!(book.breached, book.closed);
    }
}
