//! Read-only snapshot of the order sim for UI, map overlay and AI (plan §2, §6).
//!
//! Built by one system per frame from [`LogisticsOrderSim`]; consumers never read the sim.
//! Pure Rust — site placement arrives as [`SiteMeta`] from the adapter.
//!
//! **ANIM-03** (gea4v2 13.8.2–13.8.4 · LEGACY `animation_compression` gea_v2_e4 §13.8 p306):
//! telemetry float keys are quantized before compare; redundant fill/throughput keys are omitted
//! (one-off orders drop fill; zero-delivery lines drop throughput). No AnimationCurve host —
//! save/telemetry is the compression surface until a curve module lands.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::systems::navigation::LogisticsCostForecastBook;

use super::model::*;
use super::sim::machines::MachineRefusal;
use super::sim::{LogisticsOrderSim, OrderEventKind, TravelModel};
use super::source_pick::{build_site_adjacency, build_site_adjacency_forecast};

/// What a site is for — lets the UI group pickers and the AI find depots vs fronts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SiteRole {
    #[default]
    Depot,
    Front,
    Construction,
    Plant,
    Unit,
    /// Rail freight yard (RD-7): trains load and unload here.
    Yard,
    /// A ruin being cleared (RUIN-1): its rubble is hauled off to a depot.
    Ruin,
    /// Land being cleared: its felled wood is hauled to a depot.
    Clearing,
    /// Base of fire engines.
    FireStation,
}

impl SiteRole {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Depot => "depot",
            Self::Front => "front",
            Self::Construction => "construction",
            Self::Plant => "plant",
            Self::Unit => "unit",
            Self::Yard => "yard",
            Self::Ruin => "ruin",
            Self::Clearing => "clearing",
            Self::FireStation => "fire station",
        }
    }
}

/// Adapter-supplied placement for one site (world XZ in metres; tile = 16 m).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SiteMeta {
    pub name: String,
    pub owner: OwnerId,
    pub role: SiteRole,
    pub world_xz: [f32; 2],
}

/// World metres per tile ([`crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY`]).
pub const METRES_PER_TILE: f32 = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Clone, Debug, PartialEq)]
pub struct StockRow {
    pub cargo: String,
    pub unit: &'static str,
    pub on_hand: u32,
    pub reserved_out: u32,
    pub inbound: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteRow {
    pub id: SiteId,
    pub name: String,
    pub owner: OwnerId,
    pub role: SiteRole,
    pub world_xz: [f32; 2],
    pub tile: [i32; 2],
    pub stock: Vec<StockRow>,
    /// Player delivery priority, 1..=15 (default 8).
    pub priority: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderRow {
    pub id: OrderId,
    pub owner: OwnerId,
    pub standing: bool,
    pub source: SiteId,
    pub sink: SiteId,
    pub source_name: String,
    pub sink_name: String,
    pub cargo: String,
    pub unit: &'static str,
    pub priority: Priority,
    pub status: OrderStatus,
    pub status_label: String,
    /// One-off quantity; `None` for standing lines.
    pub quantity: Option<u32>,
    pub delivered: u32,
    pub in_flight: u32,
    /// One-off: not yet delivered (includes in flight). Line: current deficit to buffer target.
    pub remaining: u32,
    pub trips_done: u32,
    pub trips_planned: u32,
    pub vehicles: u32,
    pub vehicle_cap: Option<u32>,
    /// Ticks until the next truck of this order unloads.
    pub next_eta_ticks: Option<u32>,
    /// Standing line: sink on-hand / buffer target.
    pub fill_ratio: Option<f32>,
    /// Average delivered units per sim minute since creation.
    pub throughput_per_min: f32,
    pub lost: u32,
    pub created_tick: Tick,
    pub finished_tick: Option<Tick>,
}

/// ANIM-03 telemetry quantize scale — pinned to save-wire `SAVE_FLOAT_QUANT_SCALE` (×10000).
pub const TELEMETRY_FLOAT_QUANT_SCALE: f32 = 10_000.0;

/// Quantize a unit-interval telemetry float (gea4v2 13.8.2).
#[must_use]
pub fn quantize_telemetry_unit_f32(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * TELEMETRY_FLOAT_QUANT_SCALE).round() as u32
}

/// Quantize a non-negative rate (units/min) to hundredths.
#[must_use]
pub fn quantize_telemetry_rate_f32(v: f32) -> u32 {
    (v.max(0.0) * 100.0).round() as u32
}

impl OrderRow {
    /// 0..1 progress for the run bar (lines: fill ratio).
    #[must_use]
    pub fn progress(&self) -> f32 {
        match self.quantity {
            Some(q) if q > 0 => (self.delivered as f32 / q as f32).clamp(0.0, 1.0),
            Some(_) => 1.0,
            None => self.fill_ratio.unwrap_or(0.0).clamp(0.0, 1.0),
        }
    }

    /// ANIM-03 key omission: fill_ratio wire key — `None` for one-off runs (no standing buffer).
    #[must_use]
    pub fn fill_ratio_wire_key(&self) -> Option<u32> {
        self.fill_ratio.map(quantize_telemetry_unit_f32)
    }

    /// ANIM-03 key omission: throughput wire key — omit when nothing has been delivered.
    #[must_use]
    pub fn throughput_wire_key(&self) -> Option<u32> {
        if self.delivered == 0 && self.throughput_per_min <= 0.0 {
            None
        } else {
            Some(quantize_telemetry_rate_f32(self.throughput_per_min))
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DemandRow {
    pub site: SiteId,
    pub site_name: String,
    pub owner: OwnerId,
    pub cargo: String,
    pub unit: &'static str,
    pub consumer: ConsumerKind,
    pub on_hand: u32,
    pub inbound: u32,
    pub buffer_target: u32,
    pub reorder_point: u32,
    pub draw_rate_per_min: u32,
    pub priority: Priority,
    pub health: DemandHealth,
    /// Live standing lines feeding this `(site, cargo)`.
    pub served_by: u32,
    pub starved_ticks: u64,
    pub unmet_ticks: u64,
    pub shortfall_total: u64,
    /// Ticks until on-hand runs out at the draw rate (ignores inbound); `None` when not drawing.
    pub time_to_empty_ticks: Option<u32>,
    /// Round trip of the first serving line with the owner's largest compatible vehicle.
    pub round_trip_ticks: Option<u32>,
    /// Trucks that line needs running continuously to match the draw rate.
    pub trucks_needed: Option<u32>,
}

impl DemandRow {
    #[must_use]
    pub fn fill_ratio(&self) -> f32 {
        if self.buffer_target == 0 {
            1.0
        } else {
            (self.on_hand as f32 / self.buffer_target as f32).clamp(0.0, 1.0)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VehicleRow {
    pub id: VehicleId,
    pub owner: OwnerId,
    pub class_mask: CargoClassMask,
    pub capacity_units: u32,
    pub phase: &'static str,
    pub order: Option<OrderId>,
    pub cargo: Option<String>,
    pub load: u32,
    pub at: SiteId,
    /// Map interpolation: the vehicle sits `fraction` of the way `from → to`.
    pub from: SiteId,
    pub to: SiteId,
    pub fraction: Option<f32>,
    /// Explicit unknown legacy hold; no map position or progression is known.
    pub unknown_legacy_held: bool,
    /// Confirmed managed road position in metres; avoids site-to-site map interpolation.
    pub confirmed_pose_m: Option<[f32; 2]>,
    /// The road owner is holding this trip pending a usable continuation.
    pub road_held: bool,
    /// A train (RD-7).
    pub rail: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineState {
    InYard,
    Outbound,
    OnSite,
    Returning,
}

/// A construction machine. Machines are not in [`LogisticsOrdersSnapshot::vehicles`] or the fleet
/// rows, so nothing takes them for trucks.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineRow {
    pub id: VehicleId,
    pub owner: OwnerId,
    pub kind: MachineKind,
    pub home: SiteId,
    pub state: MachineState,
    /// The tile it was sent to; `None` when it is home or on its way there.
    pub tile: Option<[i32; 2]>,
    pub confirmed_pose_m: Option<[f32; 2]>,
    /// Stopped by damage, or waiting for a way.
    pub held: bool,
}

/// A burnt-out vehicle that stays where it was lost.
#[derive(Clone, Debug, PartialEq)]
pub struct WreckRow {
    pub wreck: super::wrecks::VehicleWreck,
    /// Burnt out and out of the fire, so a crew can work on it.
    pub cold: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineOffer {
    pub kind: MachineKind,
    /// `(cargo, units)` from the depot's stock.
    pub price: Vec<(String, u32)>,
    /// Why it cannot be bought now; `None` when it can.
    pub refusal: Option<MachineRefusal>,
}

/// What a depot's yard card needs about machines.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineYardRow {
    pub site: SiteId,
    pub owner: OwnerId,
    /// Machines based here, wherever they are.
    pub machines: u32,
    pub offers: Vec<MachineOffer>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FleetRow {
    pub owner: OwnerId,
    pub total: u32,
    pub free: u32,
    pub busy: u32,
    pub capacity_total: u32,
    /// Trucks still waiting for their depot's yard; not part of `total`.
    pub arriving: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventRow {
    pub tick: Tick,
    pub order: Option<OrderId>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogisticsOrdersSnapshot {
    pub tick: Tick,
    pub sites: Vec<SiteRow>,
    /// Symmetric site travel edges (one Dijkstra from sink for source pick, NAV-09).
    pub site_adjacency: super::source_pick::SiteTravelAdjacency,
    pub orders: Vec<OrderRow>,
    pub demands: Vec<DemandRow>,
    pub vehicles: Vec<VehicleRow>,
    pub fleets: Vec<FleetRow>,
    pub machines: Vec<MachineRow>,
    pub wrecks: Vec<WreckRow>,
    /// One row per depot with a truck yard.
    pub machine_yards: Vec<MachineYardRow>,
    pub events: Vec<EventRow>,
    pub rejected: Vec<String>,
    /// `(order owner, site holder)` pairs that may not haul to or from each other.
    pub hostile: std::collections::BTreeSet<(OwnerId, OwnerId)>,
    /// Orders whose Cancel the sim refuses, with the sentence the player reads.
    pub cancel_refused: BTreeMap<OrderId, &'static str>,
    /// Orders auto supply made; all others were made by hand.
    pub auto_made: std::collections::BTreeSet<OrderId>,
    /// Orders no free truck can reach the pickup of ([`LogisticsOrderSim::pickup_cut`]).
    pub pickup_cut: std::collections::BTreeSet<OrderId>,
}

/// Player wording for [`LogisticsOrderSim::uncancellable_orders`].
pub const CANCEL_HELD_REASON: &str =
    "This order cannot be cancelled, because an old save did not record where one of its trucks is.";

impl LogisticsOrdersSnapshot {
    /// Whether a truck stands in `site`'s yard now (one that has left still counts it as its last stop).
    #[must_use]
    pub fn truck_standing_at(&self, site: SiteId) -> bool {
        self.vehicles.iter().any(|v| v.at == site && v.from == v.to && v.confirmed_pose_m.is_none())
    }

    #[must_use]
    pub fn site(&self, id: SiteId) -> Option<&SiteRow> {
        self.sites.iter().find(|s| s.id == id)
    }

    /// Sites of one owner with a role (AI: "my depots", "my front supply points").
    pub fn sites_of(&self, owner: OwnerId, role: SiteRole) -> impl Iterator<Item = &SiteRow> {
        self.sites
            .iter()
            .filter(move |s| s.owner == owner && s.role == role)
    }

    /// Demands of `owner`'s sites that no standing line serves (UI call-to-action, AI auto-lines).
    pub fn unserved_demands(&self, owner: OwnerId) -> impl Iterator<Item = &DemandRow> {
        self.demands
            .iter()
            .filter(move |d| d.owner == owner && d.served_by == 0)
    }

    pub fn standing_lines(&self) -> impl Iterator<Item = &OrderRow> {
        self.orders.iter().filter(|o| o.standing)
    }

    pub fn one_off_runs(&self) -> impl Iterator<Item = &OrderRow> {
        self.orders.iter().filter(|o| !o.standing)
    }

    #[must_use]
    pub fn fleet(&self, owner: OwnerId) -> FleetRow {
        self.fleets
            .iter()
            .find(|f| f.owner == owner)
            .cloned()
            .unwrap_or(FleetRow {
                owner,
                ..Default::default()
            })
    }
}

/// Site rows whose names a player can tell apart: plants that share a name get their tile added.
fn with_distinct_plant_names(meta: &BTreeMap<SiteId, SiteMeta>) -> std::borrow::Cow<'_, BTreeMap<SiteId, SiteMeta>> {
    let plants = || meta.iter().filter(|(_, m)| m.role == SiteRole::Plant);
    let mut count: BTreeMap<&str, u32> = BTreeMap::new();
    for (_, m) in plants() {
        *count.entry(m.name.as_str()).or_default() += 1;
    }
    let shared: Vec<SiteId> = plants().filter(|(_, m)| count[m.name.as_str()] > 1).map(|(id, _)| *id).collect();
    let mut out = std::borrow::Cow::Borrowed(meta);
    for id in shared {
        if let Some(m) = out.to_mut().get_mut(&id) {
            let [x, z] = m.world_xz.map(|v| (v / METRES_PER_TILE).floor() as i32);
            m.name = format!("{} ({x}, {z})", m.name);
        }
    }
    out
}

fn site_name(meta: &BTreeMap<SiteId, SiteMeta>, sim: &LogisticsOrderSim, id: SiteId) -> String {
    meta.get(&id)
        .map(|m| m.name.clone())
        .or_else(|| sim.sites.get(&id).cloned())
        .unwrap_or_else(|| format!("site {}", id.0))
}

/// Claims a held legacy trip still owns. Shared by the truck card and the fleet tab so both show
/// the same balances; a loaded truck's cargo has already left the source, so nothing stays reserved.
#[must_use]
pub fn held_claim_line(load: u32, loaded: bool) -> String {
    format!("inbound claim {load} · source reservation {}", if loaded { 0 } else { load })
}

/// Remaining ticks until this busy vehicle finishes unloading.
fn vehicle_eta(sim: &LogisticsOrderSim, v: &Vehicle, travel: &dyn TravelModel) -> Option<u32> {
    if v.unknown_legacy_held || v.shelter_stop().is_some() || sim.load_stranded(v.id) || v.road_trip.as_ref().is_some_and(|t| t.is_held()) {
        return None;
    }
    let a = v.assignment.as_ref()?;
    let load = sim.handling_ticks(a.source, v.mode, sim.config.load_ticks);
    let unload = sim.handling_ticks(a.sink, v.mode, sim.config.unload_ticks);
    let haul = || travel.travel_ticks(a.source, a.sink, v.speed_mps).unwrap_or(0);
    Some(match v.phase {
        VehiclePhase::Idle | VehiclePhase::Returning(_) => return None,
        VehiclePhase::ToPickup(l) => l.remaining + load + haul() + unload,
        VehiclePhase::Loading(l) => l.remaining + haul() + unload,
        VehiclePhase::Hauling(l) => l.remaining + unload,
        VehiclePhase::Unloading(l) => l.remaining,
    })
}

fn machine_yard_row(sim: &LogisticsOrderSim, site: SiteId, owner: OwnerId) -> MachineYardRow {
    MachineYardRow {
        site,
        owner,
        machines: sim.vehicles.values().filter(|v| v.home == site && v.mode.is_machine()).count() as u32,
        offers: MachineKind::ALL
            .into_iter()
            .map(|kind| MachineOffer {
                kind,
                price: sim.machine_specs.get(kind).price.clone(),
                refusal: sim.machine_refusal(owner, site, kind),
            })
            .collect(),
    }
}

/// Build the full snapshot. Deterministic: rows follow id order.
#[must_use]
pub fn build_snapshot(
    sim: &LogisticsOrderSim,
    meta: &BTreeMap<SiteId, SiteMeta>,
    travel: &dyn TravelModel,
) -> LogisticsOrdersSnapshot {
    build_snapshot_with_forecast(sim, meta, travel, None)
}

/// Snapshot with optional NAV-13 forecast-scaled site adjacency.
#[must_use]
pub fn build_snapshot_with_forecast(
    sim: &LogisticsOrderSim,
    meta: &BTreeMap<SiteId, SiteMeta>,
    travel: &dyn TravelModel,
    forecast: Option<&LogisticsCostForecastBook>,
) -> LogisticsOrdersSnapshot {
    let named = with_distinct_plant_names(meta);
    let meta = &*named;
    let mut snap = LogisticsOrdersSnapshot {
        tick: sim.tick,
        cancel_refused: sim.uncancellable_orders().map(|id| (id, CANCEL_HELD_REASON)).collect(),
        auto_made: sim.orders.values().filter(|o| o.auto_made).map(|o| o.id).collect(),
        pickup_cut: sim.pickup_cut.clone(),
        wrecks: sim
            .wrecks
            .values()
            .map(|w| WreckRow {
                cold: sim.tick.saturating_sub(w.lost_tick) >= super::wrecks::BURN_OUT_TICKS && !sim.road_wrecks.hot.contains(&w.id),
                wreck: w.clone(),
            })
            .collect(),
        ..Default::default()
    };

    for (&id, name) in &sim.sites {
        let m = meta.get(&id).cloned().unwrap_or(SiteMeta {
            name: name.clone(),
            ..Default::default()
        });
        let stock = sim
            .stock
            .entries
            .range((id, CargoKind(String::new()))..)
            .take_while(|((s, _), _)| *s == id)
            .filter(|(_, e)| e.on_hand > 0 || e.inbound > 0 || e.reserved_out > 0)
            .map(|((_, c), e)| StockRow {
                cargo: c.0.clone(),
                unit: c.unit_label(),
                on_hand: e.on_hand,
                reserved_out: e.reserved_out,
                inbound: e.inbound,
            })
            .collect();
        snap.sites.push(SiteRow {
            id,
            tile: [
                (m.world_xz[0] / METRES_PER_TILE).floor() as i32,
                (m.world_xz[1] / METRES_PER_TILE).floor() as i32,
            ],
            name: m.name,
            owner: m.owner,
            role: m.role,
            world_xz: m.world_xz,
            stock,
            priority: sim.site_priority(id),
        });
    }
    let site_ids: Vec<SiteId> = snap.sites.iter().map(|s| s.id).collect();
    snap.site_adjacency = if forecast.is_some_and(|f| f.ready) {
        build_site_adjacency_forecast(&site_ids, travel, forecast, sim.tick)
    } else {
        build_site_adjacency(&site_ids, travel)
    };

    let mut next_eta: BTreeMap<OrderId, u32> = BTreeMap::new();
    let mut fleets: BTreeMap<OwnerId, FleetRow> = BTreeMap::new();
    for v in sim.vehicles.values() {
        if let VehicleMode::Machine { kind, job } = v.mode {
            let standing = matches!(v.phase, VehiclePhase::Idle);
            snap.machines.push(MachineRow {
                id: v.id,
                owner: v.owner,
                kind,
                home: v.home,
                state: match job {
                    Some(stop) if standing && v.at == stop => MachineState::OnSite,
                    Some(_) => MachineState::Outbound,
                    None if standing && v.at == v.home => MachineState::InYard,
                    None => MachineState::Returning,
                },
                tile: job.and_then(|stop| sim.machine_stops.get(&stop).copied()),
                confirmed_pose_m: v.road_trip.as_ref().map(|t| t.confirmed_pose_m()),
                held: sim.truck_stopped(v.id) || v.road_trip.as_ref().is_some_and(|t| t.is_held()),
            });
            continue;
        }
        let f = fleets.entry(v.owner).or_insert(FleetRow {
            owner: v.owner,
            ..Default::default()
        });
        f.total += 1;
        f.capacity_total += v.capacity_units;
        if v.is_free() && !sim.truck_out_of_service(v.id) {
            f.free += 1;
        } else {
            f.busy += 1;
        }
        if let (Some(a), Some(eta)) = (&v.assignment, vehicle_eta(sim, v, travel)) {
            let e = next_eta.entry(a.order).or_insert(eta);
            *e = (*e).min(eta);
        }
        // Moving: the way it really drives (a called-back train is not on its booked ends).
        let (from, to, fraction) = match (v.driving(), &v.phase, &v.assignment) {
            (Some(((from, to), l)), ..) => (from, to, l.fraction()),
            (None, VehiclePhase::Loading(_), Some(a)) => (a.source, a.source, 0.0),
            (None, VehiclePhase::Unloading(_), Some(a)) => (a.sink, a.sink, 0.0),
            _ => (v.at, v.at, 0.0),
        };
        snap.vehicles.push(VehicleRow {
            id: v.id,
            owner: v.owner,
            class_mask: v.class_mask,
            capacity_units: v.capacity_units,
            phase: if v.unknown_legacy_held {
                if v.phase.is_loaded() { "Position unknown · legacy save (loaded)" } else { "Position unknown · legacy save (pickup)" }
            } else if let Some(reason) = sim.vehicle_hold(v.id) {
                reason
            } else if let Some(d) = sim.truck_damage.get(&v.id) {
                d.label()
            } else if v.road_trip.as_ref().is_some_and(|t| t.is_held()) {
                match v.phase {
                    VehiclePhase::Returning(_) => "driving home (road held)",
                    p if p.is_loaded() => "hauling (road held)",
                    _ => "to pickup (road held)",
                }
            } else if matches!((v.phase, &v.assignment), (VehiclePhase::Hauling(_), Some(a)) if a.source == a.sink) {
                "bringing its load back"
            } else { v.phase.label() },
            order: v.assignment.as_ref().map(|a| a.order),
            cargo: v.assignment.as_ref().map(|a| a.cargo.0.clone()),
            load: v.assignment.as_ref().map_or(0, |a| a.load),
            at: v.at,
            from,
            to,
            fraction: (!v.unknown_legacy_held).then(|| v.road_trip.as_ref().map_or(fraction, |t| t.fraction())),
            unknown_legacy_held: v.unknown_legacy_held,
            confirmed_pose_m: v.road_trip.as_ref().map(|t| t.confirmed_pose_m()),
            road_held: v.unknown_legacy_held || v.road_trip.as_ref().is_some_and(|t| t.is_held()),
            rail: v.mode.is_rail(),
        });
    }
    for w in sim.waiting_fleets.values().flatten() {
        fleets.entry(w.owner).or_insert(FleetRow { owner: w.owner, ..Default::default() }).arriving += w.count;
    }
    snap.fleets = fleets.into_values().collect();
    for &site in sim.yard_bays.keys() {
        // A site without placement (headless tests) is the player's.
        let owner = meta.get(&site).map_or(OwnerId::PLAYER, |m| m.owner);
        snap.machine_yards.push(machine_yard_row(sim, site, owner));
    }

    // One pass over vehicles/orders instead of per-row scans (O(orders × vehicles) before).
    let mut vehicles_per_order: BTreeMap<OrderId, u32> = BTreeMap::new();
    let mut max_capacity: BTreeMap<(OwnerId, CargoClass), (u32, VehicleId)> = BTreeMap::new();
    for v in sim.vehicles.values() {
        if let Some(a) = &v.assignment {
            *vehicles_per_order.entry(a.order).or_default() += 1;
        }
        for class in CargoClass::ALL {
            if v.class_mask.accepts(class) {
                let e = max_capacity.entry((v.owner, class)).or_insert((v.capacity_units, v.id));
                if v.capacity_units > e.0 {
                    *e = (v.capacity_units, v.id);
                }
            }
        }
    }
    let planned_trips = |o: &Order| -> u32 {
        let base = o.stats.trips_done + o.stats.trips_in_flight;
        let remaining = o.run_remaining();
        match max_capacity.get(&(o.owner, o.cargo.class())) {
            Some(&(cap, _)) if remaining > 0 && cap > 0 => base + remaining.div_ceil(cap),
            _ => base,
        }
    };
    let mut first_serving_line: BTreeMap<(SiteId, CargoKind), OrderId> = BTreeMap::new();
    let mut lines_per_demand: BTreeMap<(SiteId, CargoKind), u32> = BTreeMap::new();
    let tpm = sim.config.ticks_per_minute.max(1) as f32;
    for o in sim.orders.values() {
        if o.kind.is_standing() && !o.status.is_terminal() {
            first_serving_line
                .entry((o.sink, o.cargo.clone()))
                .or_insert(o.id);
            *lines_per_demand
                .entry((o.sink, o.cargo.clone()))
                .or_default() += 1;
        }
        let sink_stock = sim.stock.get(o.sink, &o.cargo);
        let demand = sim.demands.get(&(o.sink, o.cargo.clone()));
        let (quantity, remaining, fill_ratio) = match o.kind {
            OrderKind::OneOffRun { quantity } => (
                Some(quantity),
                quantity.saturating_sub(o.stats.delivered),
                None,
            ),
            OrderKind::StandingLine => (
                None,
                demand.map_or(0, |d| d.buffer_target.saturating_sub(sink_stock.projected())),
                demand.map(|d| {
                    if d.buffer_target == 0 {
                        1.0
                    } else {
                        sink_stock.on_hand as f32 / d.buffer_target as f32
                    }
                }),
            ),
        };
        let age = o
            .finished_tick
            .unwrap_or(sim.tick)
            .saturating_sub(o.created_tick)
            .max(1) as f32;
        snap.orders.push(OrderRow {
            id: o.id,
            owner: o.owner,
            standing: o.kind.is_standing(),
            source: o.source,
            sink: o.sink,
            source_name: site_name(meta, sim, o.source),
            sink_name: site_name(meta, sim, o.sink),
            cargo: o.cargo.0.clone(),
            unit: o.cargo.unit_label(),
            priority: o.priority,
            status: o.status,
            status_label: o.status.label(),
            quantity,
            delivered: o.stats.delivered,
            in_flight: o.stats.in_flight,
            remaining,
            trips_done: o.stats.trips_done,
            trips_planned: planned_trips(o),
            vehicles: vehicles_per_order.get(&o.id).copied().unwrap_or(0),
            vehicle_cap: o.vehicle_cap,
            next_eta_ticks: next_eta.get(&o.id).copied(),
            fill_ratio,
            throughput_per_min: o.stats.delivered as f32 * tpm / age,
            lost: o.stats.lost,
            created_tick: o.created_tick,
            finished_tick: o.finished_tick,
        });
    }

    for d in sim.demands.values() {
        let e = sim.stock.get(d.site, &d.cargo);
        let time_to_empty_ticks = (d.draw_rate_per_min > 0).then(|| {
            (u64::from(e.on_hand) * u64::from(sim.config.ticks_per_minute.max(1))
                / u64::from(d.draw_rate_per_min))
            .min(u64::from(u32::MAX)) as u32
        });
        let serving = first_serving_line
            .get(&(d.site, d.cargo.clone()))
            .and_then(|id| sim.orders.get(id));
        let best_vehicle = serving.and_then(|o| {
            max_capacity
                .get(&(o.owner, o.cargo.class()))
                .and_then(|(_, vid)| sim.vehicles.get(vid))
        });
        let round_trip_ticks = serving.zip(best_vehicle).and_then(|(o, v)| {
            let leg = travel.travel_ticks(o.source, o.sink, v.speed_mps)?;
            Some(2 * leg + sim.config.load_ticks + sim.config.unload_ticks)
        });
        let trucks_needed = round_trip_ticks.zip(best_vehicle).and_then(|(rt, v)| {
            (d.draw_rate_per_min > 0).then(|| {
                let per_truck = u64::from(v.capacity_units) * u64::from(sim.config.ticks_per_minute.max(1));
                (u64::from(d.draw_rate_per_min) * u64::from(rt)).div_ceil(per_truck.max(1)) as u32
            })
        });
        snap.demands.push(DemandRow {
            site: d.site,
            site_name: site_name(meta, sim, d.site),
            owner: meta.get(&d.site).map(|m| m.owner).unwrap_or_default(),
            cargo: d.cargo.0.clone(),
            unit: d.cargo.unit_label(),
            consumer: d.consumer,
            on_hand: e.on_hand,
            inbound: e.inbound,
            buffer_target: d.buffer_target,
            reorder_point: d.reorder_point,
            draw_rate_per_min: d.draw_rate_per_min,
            priority: d.priority,
            health: d.health,
            served_by: lines_per_demand
                .get(&(d.site, d.cargo.clone()))
                .copied()
                .unwrap_or(0),
            starved_ticks: d.starved_ticks,
            unmet_ticks: d.unmet_ticks,
            shortfall_total: d.shortfall_total,
            time_to_empty_ticks,
            round_trip_ticks,
            trucks_needed,
        });
    }

    for e in &sim.events {
        let describe = |id: OrderId| -> String {
            sim.orders.get(&id).map_or_else(
                || format!("order #{}", id.0),
                |o| {
                    let kind = if o.kind.is_standing() { "Line" } else { "Run" };
                    format!(
                        "{kind} #{} {} {} {} → {}",
                        id.0,
                        o.stats.delivered,
                        o.cargo.unit_label(),
                        o.cargo.0,
                        site_name(meta, sim, o.sink)
                    )
                },
            )
        };
        let text = match (&e.kind, e.order) {
            (OrderEventKind::Completed, Some(id)) => format!("{} — completed", describe(id)),
            (OrderEventKind::Cancelled, Some(id)) => format!("{} — cancelled", describe(id)),
            (OrderEventKind::Failed(_), Some(id)) => format!("{} — failed: site removed", describe(id)),
            (OrderEventKind::DemandStarving { site, cargo }, _) => {
                format!("{} is out of {}", site_name(meta, sim, *site), cargo.0)
            }
            (_, None) => "order event".into(),
        };
        snap.events.push(EventRow {
            tick: e.tick,
            order: e.order,
            text,
        });
    }

    snap.hostile = sim.site_access.hostile.clone();
    snap.rejected = sim
        .rejected
        .iter()
        .map(|(t, why)| format!("t{t}: {why}"))
        .collect();
    snap
}

#[cfg(test)]
mod anim03_tests {
    use super::*;

    #[test]
    fn held_claim_line_keeps_source_reservation_only_before_loading() {
        assert_eq!(held_claim_line(40, false), "inbound claim 40 · source reservation 40");
        assert_eq!(held_claim_line(40, true), "inbound claim 40 · source reservation 0");
    }

    fn blank_order() -> OrderRow {
        OrderRow {
            id: OrderId(1),
            owner: OwnerId(0),
            standing: false,
            source: SiteId(0),
            sink: SiteId(1),
            source_name: "a".into(),
            sink_name: "b".into(),
            cargo: "fuel".into(),
            unit: "L",
            priority: Priority::Normal,
            status: OrderStatus::Pending,
            status_label: "pending".into(),
            quantity: Some(10),
            delivered: 0,
            in_flight: 0,
            remaining: 10,
            trips_done: 0,
            trips_planned: 1,
            vehicles: 0,
            vehicle_cap: None,
            next_eta_ticks: None,
            fill_ratio: None,
            throughput_per_min: 0.0,
            lost: 0,
            created_tick: 0,
            finished_tick: None,
        }
    }

    /// ANIM-03 tripwire: one-off runs omit fill_ratio; standing lines keep a quantized key.
    #[test]
    fn anim03_snapshot_omits_none_fill_ratio() {
        let one_off = blank_order();
        assert!(one_off.fill_ratio_wire_key().is_none());

        let mut standing = blank_order();
        standing.standing = true;
        standing.quantity = None;
        standing.fill_ratio = Some(0.5);
        assert_eq!(standing.fill_ratio_wire_key(), Some(5_000));
    }

    /// ANIM-03 tripwire: zero-delivery throughput is omitted; delivered lines quantize the rate.
    #[test]
    fn anim03_snapshot_omits_zero_throughput() {
        let idle = blank_order();
        assert!(idle.throughput_wire_key().is_none());

        let mut moving = blank_order();
        moving.delivered = 4;
        moving.throughput_per_min = 1.25;
        assert_eq!(moving.throughput_wire_key(), Some(125));
    }

    /// ANIM-03 tripwire: unit quantize collapses sub-quantum noise before compare.
    #[test]
    fn anim03_snapshot_floats_quantize_before_compare() {
        assert_eq!(TELEMETRY_FLOAT_QUANT_SCALE, 10_000.0);
        assert_eq!(
            quantize_telemetry_unit_f32(0.50001),
            quantize_telemetry_unit_f32(0.50004)
        );
        assert_ne!(
            quantize_telemetry_unit_f32(0.50),
            quantize_telemetry_unit_f32(0.51)
        );
    }
}
