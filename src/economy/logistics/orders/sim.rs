//! Deterministic order simulation (PLAN-LOGISTICS-ORDERS-v1 §3.5, §4, §5).
//!
//! [`LogisticsOrderSim`] is the sole owner of order, vehicle, stock and demand state.
//! Writes arrive only through [`LogisticsOrderSim::apply`]; time advances only through
//! [`LogisticsOrderSim::tick`]. No Bevy types — tested headless in `tests.rs`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use serde::{Deserialize, Serialize};

use super::access::{OrderEnd, OrderRefusal, SiteAccess};
use super::model::*;
use super::truck_parts::TruckDamage;

/// Free vehicles of one tick's allocation: owner → current site → ids ascending.
type FreePool = BTreeMap<OwnerId, BTreeMap<SiteId, Vec<VehicleId>>>;

const ALLOCATION_SHARE_SCALE: u64 = 1 << 20;
const ALLOCATION_SEND: u64 = 1000;

fn allocation_key(mixed: bool, recent: u64, now: u64, share: u64) -> u64 {
    if mixed {
        (recent + (now + 1) * ALLOCATION_SEND) * ALLOCATION_SHARE_SCALE / share
    } else {
        now
    }
}

/// An untouched order's key cannot change when other orders receive vehicles.
/// Keep those orders in a heap; only orders with send history need live rescoring.
/// A rank is unique, so comparing (key, rank) exactly preserves the old scan order.
struct AllocationCandidates {
    untouched: BinaryHeap<Reverse<(u64, usize, OrderId)>>,
    dynamic: Vec<(usize, OrderId)>,
}

impl AllocationCandidates {
    fn new(ids: &[OrderId], share: &BTreeMap<OrderId, u64>, recent: &BTreeMap<OrderId, u64>, mixed: bool) -> Self {
        let mut untouched = Vec::with_capacity(ids.len());
        let mut dynamic = Vec::new();
        for (rank, &id) in ids.iter().enumerate() {
            if mixed && recent.get(&id).copied().unwrap_or(0) > 0 {
                dynamic.push((rank, id));
            } else {
                untouched.push(Reverse((allocation_key(mixed, 0, 0, share[&id]), rank, id)));
            }
        }
        Self { untouched: BinaryHeap::from(untouched), dynamic }
    }

    fn pop(&mut self, free: bool, mixed: bool, share: &BTreeMap<OrderId, u64>, recent: &BTreeMap<OrderId, u64>, sent: &BTreeMap<OrderId, u64>) -> Option<(usize, OrderId)> {
        if !free {
            // No later attempt can assign; drain without heap maintenance.
            if !self.untouched.is_empty() {
                self.dynamic.extend(std::mem::take(&mut self.untouched).into_vec().into_iter().map(|Reverse((_, rank, id))| (rank, id)));
            }
            return self.dynamic.pop();
        }
        let dynamic = self.dynamic.iter().enumerate().map(|(pos, &(rank, id))| {
            let key = allocation_key(mixed, recent.get(&id).copied().unwrap_or(0), sent.get(&id).copied().unwrap_or(0), share[&id]);
            ((key, rank), pos)
        }).min_by_key(|(key, _)| *key);
        let untouched = self.untouched.peek().map(|Reverse((key, rank, _))| (*key, *rank));
        if let Some((key, pos)) = dynamic {
            if untouched.is_none_or(|other| key < other) {
                return Some(self.dynamic.swap_remove(pos));
            }
        }
        self.untouched.pop().map(|Reverse((_, rank, id))| (rank, id))
    }

    fn requeue(&mut self, rank: usize, id: OrderId) {
        self.dynamic.push((rank, id));
    }
}

#[cfg(test)]
mod allocation_candidates_tests {
    use super::*;

    #[test]
    fn split_candidates_match_full_priority_scan() {
        for mixed in [false, true] {
            for seed in 0..32u64 {
                let ids: Vec<_> = (1..=97).map(OrderId).collect();
                let share: BTreeMap<_, _> = ids.iter().map(|&id| {
                    (id, if mixed { 1 + (u64::from(id.0) * 13 + seed) % 17 } else { 8 })
                }).collect();
                let mut recent: BTreeMap<_, _> = ids.iter().copied().filter(|id| (u64::from(id.0) + seed) % 5 == 0)
                    .map(|id| (id, 1 + (u64::from(id.0) * 37 + seed) % 3000)).collect();
                let mut sent = BTreeMap::<OrderId, u64>::new();
                let mut old: Vec<_> = ids.iter().copied().enumerate().collect();
                let mut candidates = AllocationCandidates::new(&ids, &share, &recent, mixed);
                let mut rng = seed;
                for _ in 0..120 {
                    let Some(pos) = old.iter().enumerate().min_by_key(|(_, (rank, id))| {
                        let now = sent.get(id).copied().unwrap_or(0);
                        let key = if mixed {
                            (recent.get(id).copied().unwrap_or(0) + (now + 1) * 1000) * (1 << 20) / share[id]
                        } else { now };
                        (key, *rank)
                    }).map(|(pos, _)| pos) else { break; };
                    let expected = old.swap_remove(pos);
                    assert_eq!(candidates.pop(true, mixed, &share, &recent, &sent), Some(expected));
                    // A successful allocation changes history; rejection drops this order.
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                    if (rng >> 32) % 3 != 0 {
                        *sent.entry(expected.1).or_default() += 1;
                        if mixed {
                            for v in recent.values_mut() { *v = *v * 15 / 16; }
                            *recent.entry(expected.1).or_default() += 1000;
                        }
                        old.push(expected);
                        candidates.requeue(expected.0, expected.1);
                    }
                }
                // At pool exhaustion the order of independent reason checks is immaterial,
                // but every pending order must remain present exactly once.
                let mut drained = Vec::new();
                while let Some(row) = candidates.pop(false, mixed, &share, &recent, &sent) { drained.push(row); }
                old.sort_unstable();
                drained.sort_unstable();
                assert_eq!(old, drained);
            }
        }
    }
}

/// Sim ticks between two trucks leaving a gate: the time the one leaving needs to drive `gap_m`
/// along its own way, plus the time drivers keep to each other, so the next one need not slow down
/// and bunch up the queue behind it. An empty first stretch (a yard on the road itself) costs nothing. Slow ground
/// further on is handled where it is, by the trucks queueing behind each other.
fn gate_gap_ticks(points_m: &[[f32; 2]], caps_mps: &[f32], speed_mps: f32, secs_per_tick: f32, gap_m: f32) -> u32 {
    if gap_m <= 0.0 {
        return 0;
    }
    // At least 0.1 m a tick, so the time stays finite.
    let slowest = 0.1 / f64::from(secs_per_tick);
    let mut at = f64::from(speed_mps).max(slowest);
    let mut left = f64::from(gap_m);
    let mut seconds = 0.0;
    for (ends, cap) in points_m.windows(2).zip(caps_mps) {
        let length = road_distance(ends[0], ends[1]).min(left);
        if length <= 0.0 {
            continue;
        }
        at = f64::from(cap.min(speed_mps)).max(slowest);
        seconds += length / at;
        left -= length;
    }
    // A way shorter than the gap: the rest at its last speed.
    seconds += left.max(0.0) / at + super::road_queue::HEADWAY_S;
    ((seconds / f64::from(secs_per_tick)).ceil() as u32).min(ROAD_EXIT_WAIT_MAX_TICKS)
}

/// The first stretch from `segment` on that has a length (the last one if none has). A truck on an
/// empty stretch is in no lane, so it would not see the truck ahead on its first step.
fn first_real_stretch(points_m: &[[f32; 2]], mut segment: usize) -> usize {
    while segment + 2 < points_m.len() && road_distance(points_m[segment], points_m[segment + 1]) <= 1e-3 {
        segment += 1;
    }
    segment
}

#[cfg(test)]
mod gate_tests {
    /// Gap for a way east from the gate: (length m, cap m/s) per stretch.
    fn gap(way: &[(f32, f32)]) -> u32 {
        let mut points = vec![[0.0f32, 0.0]];
        let mut x = 0.0;
        for (length, _) in way {
            x += length;
            points.push([x, 0.0]);
        }
        let caps: Vec<f32> = way.iter().map(|s| s.1).collect();
        super::gate_gap_ticks(&points, &caps, 12.0, 1.0, 13.0)
    }

    #[test]
    fn slow_ground_far_away_does_not_hold_trucks_at_the_gate() {
        assert_eq!(gap(&[(100.0, 12.0), (100.0, 12.0), (100.0, 2.2)]), gap(&[(100.0, 12.0)]), "off-road at the far end");
        assert_eq!(gap(&[(100.0, 12.0)]), 3);
        assert_eq!(gap(&[(100.0, 2.2), (100.0, 12.0)]), 8, "a muddy gate");
        assert_eq!(gap(&[]), 3);
    }

    #[test]
    fn an_empty_first_stretch_does_not_slow_the_gate() {
        assert_eq!(gap(&[(0.0, 1.85), (100.0, 12.0)]), gap(&[(100.0, 12.0)]), "yard on the road");
        // 13 m at 1.85 m/s, 1.5 s behind: 8.5 s, over the longest wait.
        assert_eq!(gap(&[(100.0, 1.85), (100.0, 12.0)]), super::ROAD_EXIT_WAIT_MAX_TICKS, "a real ramp");
        // 5 m at 1.85 m/s, then 8 m at 12 m/s, 1.5 s behind: 4.9 s.
        assert_eq!(gap(&[(5.0, 1.85), (100.0, 12.0)]), 5, "a short ramp");
    }

    #[test]
    fn a_truck_starts_on_the_first_stretch_with_a_length() {
        let points = [[0.0, 0.0], [0.0, 0.0], [20.0, 0.0], [20.0, 0.0]];
        assert_eq!(super::first_real_stretch(&points, 0), 1);
        assert_eq!(super::first_real_stretch(&points, 1), 1);
        assert_eq!(super::first_real_stretch(&points[..2], 0), 0, "nothing else to drive");
    }
}

fn road_distance(a: [f32; 2], b: [f32; 2]) -> f64 {
    (f64::from(b[0]) - f64::from(a[0])).hypot(f64::from(b[1]) - f64::from(a[1]))
}

/// Immutable navigation output; only the order sim owns the accepted cursor.
pub struct ReadyRoadPlan<'a> {
    pub leg: &'a super::travel::PlannedLeg,
    pub seconds_per_tick: f32,
}

pub enum RoadPlan<'a> {
    Unmanaged,
    Pending { origin_m: Option<[f32; 2]> },
    Cut { origin_m: Option<[f32; 2]> },
    Ready(ReadyRoadPlan<'a>),
}

/// Travel time source. `None` = unreachable. Same-site travel should return `Some(0)`.
pub trait TravelModel {
    fn travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32>;

    fn suffix_result(&self, _id: VehicleId) -> Option<&super::suffix::SuffixResult> { None }

    fn suffix_seconds(&self, _id: VehicleId, _generation: u64, _revision: u64) -> Option<f32> { None }

    fn road_plan(&self, from: SiteId, to: SiteId) -> RoadPlan<'_> {
        let _ = (from, to);
        RoadPlan::Unmanaged
    }

    /// Travel by rail between two yards (RD-7); `None` = no rail route (default: no rail).
    fn rail_travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        let _ = (from, to, speed_mps);
        None
    }

    /// Do two rail trips share track? `Some(true)` same direction, `Some(false)` head-on, `None`
    /// no shared track. Default: the same pair, or the same pair reversed.
    /// Planned blocks for a yard pair. `None` means the sim treats the pair as one whole-line block.
    fn rail_path(&self, from: SiteId, to: SiteId) -> Option<&crate::economy::logistics::rail_dispatch::RailPath> {
        let _ = (from, to);
        None
    }

    fn rail_conflict(&self, a: (SiteId, SiteId), b: (SiteId, SiteId)) -> Option<bool> {
        if a == b {
            Some(true)
        } else if a == (b.1, b.0) {
            Some(false)
        } else {
            None
        }
    }
}

/// Travel ticks for a vehicle of `mode` (rail vehicles only move on rail).
fn mode_travel_ticks(travel: &dyn TravelModel, mode: VehicleMode, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
    if mode.is_rail() {
        travel.rail_travel_ticks(from, to, speed_mps)
    } else {
        travel.travel_ticks(from, to, speed_mps)
    }
}

/// Ticks a loaded vehicle waits at its source before re-checking a leg with no route.
const UNREACHABLE_RETRY_TICKS: u32 = 30;
/// Failed route checks (x [`UNREACHABLE_RETRY_TICKS`]) before a loaded vehicle gives up: the
/// load goes back into the source's stock and the vehicle is free again. Without it a washed-out
/// bridge parks every truck of a class at its source for good and starves reachable orders.
pub const NO_ROUTE_GIVE_UP: u16 = 10;
/// The same for a truck: the order waits by itself until its road is there, so holding the truck
/// longer only keeps it from other work.
pub const TRUCK_NO_ROUTE_GIVE_UP: u16 = 2;

/// A truck this close (m) to the start of a planned leg takes the leg from its start.
const LEG_START_SNAP_M: f32 = 4.0;
/// Longest wait (ticks) one truck ahead costs, however slow the ground.
const ROAD_EXIT_WAIT_MAX_TICKS: u32 = 8;

/// Tunables. Defaults assume one sim tick per simulated second.
fn default_rail_headway_ticks() -> u32 {
    60
}

fn default_road_exit_gap_m() -> f32 {
    13.0
}

fn default_priority_reserve_vehicles() -> u32 {
    2
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimConfig {
    pub load_ticks: u32,
    pub unload_ticks: u32,
    /// Ticks per simulated minute (converts `draw_rate_per_min`).
    pub ticks_per_minute: u32,
    /// Ticks of unmet waiting per +1 aging weight.
    pub aging_interval_ticks: u32,
    pub aging_cap: u32,
    /// Extra weight for orders feeding a starving demand.
    pub starving_bonus: u32,
    /// How long finished orders stay listed before pruning.
    pub keep_finished_ticks: u64,
    /// RD-7 signals: ticks a train must be ahead before the next one may follow it onto the
    /// same track (block headway).
    #[serde(default = "default_rail_headway_ticks")]
    pub rail_headway_ticks: u32,
    /// Road a truck leaves between itself and the next one out of the same site (m): its length
    /// plus a gap. 0 = trucks may leave together.
    #[serde(default = "default_road_exit_gap_m")]
    pub road_exit_gap_m: f32,
    /// Free vehicles per owner that orders below `High` may not take while one of the owner's
    /// `High`+ orders feeds a sink that is short (fronts): a truck is free the moment the front
    /// needs it, instead of after a long construction haul ends.
    #[serde(default = "default_priority_reserve_vehicles")]
    pub priority_reserve_vehicles: u32,
    /// A truck without work for this long drives back to its home depot instead of standing where
    /// it last unloaded. 0 = it waits there.
    #[serde(default = "default_idle_return_ticks")]
    pub idle_return_ticks: u32,
    pub max_events: usize,
}

/// One simulated minute: the next job of a running line goes out well before that.
fn default_idle_return_ticks() -> u32 {
    60
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            // 20 s each way per stop (gameplay-compressed; a real dump truck takes minutes):
            // enough that a stop costs something, so bigger loads and rail pay off.
            load_ticks: 20,
            unload_ticks: 20,
            ticks_per_minute: 60,
            aging_interval_ticks: 30,
            aging_cap: 150,
            starving_bonus: 120,
            keep_finished_ticks: 600,
            rail_headway_ticks: default_rail_headway_ticks(),
            road_exit_gap_m: default_road_exit_gap_m(),
            priority_reserve_vehicles: default_priority_reserve_vehicles(),
            idle_return_ticks: default_idle_return_ticks(),
            max_events: 64,
        }
    }
}

/// Shared write API for player UI, AI and fronts (§5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LogisticsOrderCommand {
    RegisterSite {
        site: SiteId,
        name: String,
    },
    RemoveSite {
        site: SiteId,
    },
    AddVehicle {
        owner: OwnerId,
        home: SiteId,
        class_mask: CargoClassMask,
        capacity_units: u32,
        speed_mps: f32,
    },
    /// A depot builds a vehicle from its own stock: `cost` is debited atomically (all or nothing)
    /// and the vehicle joins the owner's fleet at `home`.
    BuildVehicle {
        owner: OwnerId,
        home: SiteId,
        class_mask: CargoClassMask,
        capacity_units: u32,
        speed_mps: f32,
        cost: Vec<(CargoKind, u32)>,
    },
    /// A depot buys a construction machine at the price of [`machines::MachineSpecs`], into two
    /// bays of its yard (all or nothing).
    BuyMachine {
        owner: OwnerId,
        home: SiteId,
        kind: MachineKind,
    },
    /// A fire station's engine, free with the building.
    AddFireEngine { owner: OwnerId, home: SiteId },
    /// Send a machine by road to a tile; it waits there until called back or sent on.
    SendMachine {
        owner: OwnerId,
        vehicle: VehicleId,
        tile: [i32; 2],
    },
    /// A wreck was dragged off and is gone.
    ClearWreck { wreck: VehicleId },
    CallBackMachine {
        owner: OwnerId,
        vehicle: VehicleId,
    },
    /// A yard builds a train from its own stock (RD-7): `cost` is debited atomically (all or
    /// nothing), then the train joins the owner's fleet at `home` like [`Self::AddTrain`].
    BuildTrain {
        owner: OwnerId,
        home: SiteId,
        wagons: u8,
        wagon_capacity: u32,
        speed_mps: f32,
        cost: Vec<(CargoKind, u32)>,
    },
    /// A freight train homed at a yard (RD-7): `wagons` × `wagon_capacity` units, bulk and liquid
    /// wagons, rail only.
    AddTrain {
        owner: OwnerId,
        home: SiteId,
        wagons: u8,
        wagon_capacity: u32,
        speed_mps: f32,
    },
    SetStock {
        site: SiteId,
        cargo: CargoKind,
        on_hand: u32,
    },
    /// Adds to on-hand stock (production output, bridge import).
    AddStock {
        site: SiteId,
        cargo: CargoKind,
        amount: u32,
    },
    /// Removes from on-hand stock, saturating at zero (a site consuming what it holds).
    ConsumeStock {
        site: SiteId,
        cargo: CargoKind,
        amount: u32,
    },
    /// Moves everything unpromised at `from` into `to`'s stock (a cancelled works order gives its
    /// material back). Asking twice moves nothing twice.
    ReturnStock {
        from: SiteId,
        to: SiteId,
    },
    CreateStandingLine {
        owner: OwnerId,
        source: SiteId,
        sink: SiteId,
        cargo: CargoKind,
        priority: Priority,
        vehicle_cap: Option<u32>,
    },
    CreateOneOffRun {
        owner: OwnerId,
        source: SiteId,
        sink: SiteId,
        cargo: CargoKind,
        quantity: u32,
        priority: Priority,
        vehicle_cap: Option<u32>,
    },
    Cancel {
        order: OrderId,
    },
    Pause {
        order: OrderId,
    },
    Resume {
        order: OrderId,
    },
    SetPriority {
        order: OrderId,
        priority: Priority,
    },
    /// Player delivery priority of a receiving site, 1..=15 (clamped). Trucks are shared out by
    /// [`site_priority_share`]: a higher site gets more of the fleet, a lower one still some.
    SetSitePriority {
        site: SiteId,
        priority: u8,
    },
    /// Upsert keyed by `(site, cargo)` — fronts may republish every tick.
    PublishDemand {
        site: SiteId,
        cargo: CargoKind,
        consumer: ConsumerKind,
        buffer_target: u32,
        reorder_point: u32,
        draw_rate_per_min: u32,
        priority: Priority,
    },
    RetractDemand {
        site: SiteId,
        cargo: CargoKind,
    },
    /// The wrapped create command comes from auto supply, which may later change that order.
    Automatic(Box<LogisticsOrderCommand>),
}

impl LogisticsOrderCommand {
    /// Mark an order-creating command as auto supply's.
    #[must_use]
    pub fn automatic(cmd: Self) -> Self {
        Self::Automatic(Box::new(cmd))
    }

    /// `Fuel` and `fuel` share the Diesel order key.
    pub fn canonicalize_cargo(&mut self) {
        fn fix(cargo: &mut CargoKind) {
            if let Some(next) = cargo.legacy_catalog_spelling() {
                *cargo = next;
            }
        }
        match self {
            Self::BuildVehicle { cost, .. } | Self::BuildTrain { cost, .. } => {
                for (cargo, _) in cost {
                    fix(cargo);
                }
            }
            Self::SetStock { cargo, .. }
            | Self::AddStock { cargo, .. }
            | Self::ConsumeStock { cargo, .. }
            | Self::CreateStandingLine { cargo, .. }
            | Self::CreateOneOffRun { cargo, .. }
            | Self::PublishDemand { cargo, .. }
            | Self::RetractDemand { cargo, .. } => fix(cargo),
            Self::Automatic(inner) => inner.canonicalize_cargo(),
            _ => {}
        }
    }
}

/// Result of [`LogisticsOrderSim::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    Ok,
    CreatedOrder(OrderId),
    CreatedVehicle(VehicleId),
    Rejected(String),
    /// An order turned down for a reason the player can act on.
    Refused(OrderRefusal),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderEventKind {
    Completed,
    Cancelled,
    Failed(FailReason),
    /// A demand entered `Starving`.
    DemandStarving { site: SiteId, cargo: CargoKind },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderEvent {
    pub tick: Tick,
    pub order: Option<OrderId>,
    pub kind: OrderEventKind,
}

#[path = "machines.rs"]
pub mod machines;

#[path = "flood_shelter.rs"]
pub mod flood_shelter;

#[path = "train_care.rs"]
mod train_care;
pub use train_care::IdleReason;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LogisticsOrderSim {
    pub config: SimConfig,
    pub tick: Tick,
    pub sites: BTreeMap<SiteId, String>,
    /// Player delivery priority per site; a missing row is [`SITE_PRIORITY_DEFAULT`].
    #[serde(default)]
    pub site_priority: BTreeMap<SiteId, u8>,
    /// Vehicles recently sent per order (×1000, all rows decay ×15/16 per vehicle sent): the
    /// weighted-fair memory that spreads trucks by site priority across ticks, independent of
    /// trip length. Not persisted.
    #[serde(skip)]
    pub recent_sends: BTreeMap<OrderId, u64>,
    pub stock: StockLedger,
    pub vehicles: BTreeMap<VehicleId, Vehicle>,
    /// Trucks promised to a depot that has no truck yard to stand in yet
    /// ([`super::fleet_arrival`]). Saved beside the vehicles, so no truck is lost or given twice.
    #[serde(default)]
    pub waiting_fleets: BTreeMap<SiteId, Vec<super::fleet_arrival::WaitingTrucks>>,
    pub orders: BTreeMap<OrderId, Order>,
    pub demands: BTreeMap<(SiteId, CargoKind), DrawDemand>,
    pub events: Vec<OrderEvent>,
    pub rejected: Vec<(Tick, String)>,
    /// Bumped by every [`Self::apply`] — with `tick` it fingerprints state for snapshot rebuilds.
    #[serde(default)]
    pub command_seq: u64,
    /// W4: haul speed scale from weather (1.0 = dry). Not persisted — reset each session.
    #[serde(skip)]
    pub weather_haul_mul: f32,
    /// FIRE-ENTITY-1: cumulative heat×suscept per vehicle (fleet loss ladder).
    #[serde(skip)]
    pub vehicle_fire_accum: BTreeMap<VehicleId, f32>,
    /// Vehicles whose aboard cargo has already been released once.
    #[serde(default)]
    pub cargo_release_done: BTreeSet<VehicleId>,
    #[serde(skip)]
    pub fire_delayed_trips: u64,
    #[serde(skip)]
    pub vehicles_lost_to_fire: u64,
    #[serde(skip)]
    pub cargo_lost_to_fire: u64,
    /// Vehicles (and, in `cargo_lost_to_blast`, their loads) destroyed by detonations. Not persisted.
    #[serde(skip)]
    pub vehicles_lost_to_blast: u64,
    #[serde(skip)]
    pub cargo_lost_to_blast: u64,
    /// Flood wear per truck (0..1, 1 = ruined); a missing row is a sound truck.
    #[serde(default)]
    pub vehicle_flood_wear: BTreeMap<VehicleId, f32>,
    /// Driving trucks that wait short of water, published by
    /// [`super::vehicle_flood::apply_order_sim_vehicle_flood_system`]. Not persisted.
    #[serde(skip)]
    pub vehicle_water_wait: BTreeSet<VehicleId>,
    /// Trucks that left for higher ground ([`flood_shelter`]).
    #[serde(default)]
    pub flood_shelters: BTreeMap<VehicleId, flood_shelter::ShelterStay>,
    /// Orders whose free trucks are all cut off from the pickup, as of the last allocation; fleet
    /// growth reads it from the snapshot. Not persisted.
    #[serde(skip)]
    pub pickup_cut: BTreeSet<OrderId>,
    /// Trucks whose job ended out on the road: they go home from where they stand, however near.
    #[serde(default)]
    left_on_road: BTreeSet<VehicleId>,
    /// Lost parts per truck; a missing row is a sound truck.
    #[serde(default)]
    pub truck_damage: BTreeMap<VehicleId, TruckDamage>,
    /// Parts lost to blasts this session, and the last truck hit (player report). Not persisted.
    #[serde(skip)]
    pub truck_parts_lost: u64,
    #[serde(skip)]
    pub last_truck_hit: Option<VehicleId>,
    /// Damaged trucks a depot is working on this tick. Not persisted.
    #[serde(skip)]
    pub(super) in_workshop: BTreeSet<VehicleId>,
    /// Trucks (and their loads) floods and falling bridges took. Not persisted.
    #[serde(skip)]
    pub vehicles_lost_to_flood: u64,
    #[serde(skip)]
    pub cargo_lost_to_flood: u64,
    /// The machines among them, in the order they were lost. Not persisted.
    #[serde(skip)]
    pub machines_lost_to_flood: Vec<MachineKind>,
    /// HAUL-AMPLIFY-1: per-owner capacity scale from formations (1.0 default). Not persisted.
    #[serde(skip)]
    pub haul_capacity_mul_by_owner: BTreeMap<OwnerId, f32>,
    /// RL-2: block occupancy, rebuilt each tick from where the trains are. Not persisted.
    #[serde(skip)]
    pub rail_board: crate::economy::logistics::rail_dispatch::RailBoard,
    /// First tick at which the next truck may pull out of a site: trucks loaded together leave
    /// one after another instead of driving the whole way inside each other. Not persisted.
    #[serde(skip)]
    road_exit_free: BTreeMap<SiteId, Tick>,
    /// Sites whose truck yard is paved, published by
    /// [`super::yard_surface::sync_paved_yards_system`]. Not persisted.
    #[serde(skip)]
    pub paved_yards: BTreeSet<SiteId>,
    /// Road works yards standing now; sole writer [`super::yard_surface::sync_works_yards_system`].
    /// Not persisted.
    #[serde(skip)]
    pub works_yards: BTreeMap<SiteId, super::yard_surface::WorksYardRow>,
    /// Trucks on each stretch of road as this tick began: a truck slows for the one ahead of it.
    /// Not persisted.
    #[serde(skip)]
    road_queue: super::road_queue::RoadQueue,
    /// Burnt-out vehicles, by the id they had.
    #[serde(default)]
    pub wrecks: BTreeMap<VehicleId, super::wrecks::VehicleWreck>,
    /// The places they narrow and whose turn it is there. Not persisted.
    #[serde(skip)]
    pub road_wrecks: super::wrecks::RoadWrecks,
    /// Way each vehicle drove at the end of its last trip. Not persisted.
    #[serde(skip)]
    came_way: BTreeMap<VehicleId, [f32; 2]>,
    /// Ticks each truck has stood without work. Not persisted.
    #[serde(skip)]
    idle_ticks: BTreeMap<VehicleId, u32>,
    /// Where machines were sent: stop id → tile.
    #[serde(default)]
    pub machine_stops: BTreeMap<SiteId, [i32; 2]>,
    #[serde(default)]
    next_stop: u32,
    /// Machine prices and speeds, and the bays of each depot's yard, published by
    /// [`machines::sync_machine_yards_system`]. Not persisted.
    #[serde(skip)]
    pub machine_specs: machines::MachineSpecs,
    #[serde(skip)]
    pub yard_bays: BTreeMap<SiteId, usize>,
    next_order: u32,
    next_vehicle: u32,
    /// Who holds each site, published by the adapter. Not persisted.
    #[serde(skip)]
    pub site_access: SiteAccess,
    /// `site_access` changed since the trips under way were last checked.
    #[serde(skip)]
    access_changed: bool,
}

impl LogisticsOrderSim {
    #[must_use]
    pub fn new(config: SimConfig) -> Self {
        Self {
            config,
            weather_haul_mul: 1.0,
            ..Default::default()
        }
    }

    /// Effective trip capacity after HAUL-AMPLIFY-1 owner mul.
    #[must_use]
    pub fn effective_capacity_units(&self, owner: OwnerId, base: u32) -> u32 {
        let mul = self
            .haul_capacity_mul_by_owner
            .get(&owner)
            .copied()
            .unwrap_or(1.0)
            .clamp(1.0, 1.5);
        ((base as f32) * mul).round().max(1.0) as u32
    }

    /// Apply mid-leg fire hits: delay → cargo dump → fleet remove (deterministic thresholds).
    /// `hits` are `(vehicle, heat01)` sampled at interpolated trip xz.
    pub fn apply_vehicle_fire_hits(&mut self, hits: &[(VehicleId, f32)], suscept: f32) {
        let suscept = suscept.clamp(0.05, 1.0);
        let mut lost: Vec<VehicleId> = Vec::new();
        for &(vid, heat) in hits {
            let exposure = (heat * suscept).clamp(0.0, 1.0);
            if exposure < 0.08 {
                continue;
            }
            let Some(v) = self.vehicles.get_mut(&vid) else {
                continue;
            };
            if v.unknown_legacy_held { continue; }
            let travel = matches!(
                v.phase,
                VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) | VehiclePhase::Returning(_)
            );
            let parked_or_held = v.signal_hold
                || matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_));
            if !travel && !parked_or_held {
                continue;
            }
            if travel {
            if let VehiclePhase::ToPickup(leg) | VehiclePhase::Hauling(leg) | VehiclePhase::Returning(leg) = &mut v.phase {
                // The order step runs after this and subtracts 1 from `remaining`. A
                // guaranteed +1 cancelled that step, so a truck in mild front-line heat
                // sat at one route fraction and never delivered. Only real heat
                // (exposure ≥ 1/3) stretches the leg, and the stretch is on both
                // counters so the fraction does not run backwards.
                let add = (exposure * 3.0) as u32;
                if add > 0 {
                    leg.remaining = leg.remaining.saturating_add(add);
                    leg.total = leg.total.saturating_add(add);
                    if let Some(trip) = &mut v.road_trip {
                        trip.delay_ticks = trip.delay_ticks.saturating_add(add);
                    }
                    self.fire_delayed_trips = self.fire_delayed_trips.saturating_add(1);
                }
            }
            }
            let dump_asg = if exposure >= 0.28 && v.phase.is_loaded() {
                v.assignment.clone()
            } else {
                None
            };
            if let Some(a) = dump_asg {
                let dump = a.load;
                if dump > 0 {
                    if let Some(asg) = self.vehicles.get_mut(&vid).and_then(|v| v.assignment.as_mut())
                    {
                        asg.load = 0;
                    }
                    let dst = self.stock.entry_mut(a.sink, &a.cargo);
                    dst.inbound = dst.inbound.saturating_sub(dump);
                    if let Some(o) = self.orders.get_mut(&a.order) {
                        o.stats.in_flight = o.stats.in_flight.saturating_sub(dump);
                        o.stats.lost = o.stats.lost.saturating_add(dump);
                    }
                    self.cargo_lost_to_fire =
                        self.cargo_lost_to_fire.saturating_add(u64::from(dump));
                }
            }
            let accum = self.vehicle_fire_accum.entry(vid).or_insert(0.0);
            *accum = (*accum + exposure * 0.35).min(2.0);
            if *accum >= 0.9 {
                lost.push(vid);
            }
        }
        for vid in lost {
            if let Some(cargo) = self.remove_destroyed_vehicle(vid) {
                self.cargo_lost_to_fire = self.cargo_lost_to_fire.saturating_add(u64::from(cargo));
                self.vehicles_lost_to_fire = self.vehicles_lost_to_fire.saturating_add(1);
            }
        }
    }

    /// Detonation losses: every listed vehicle is destroyed, with the same cargo / reservation
    /// bookkeeping as a fire loss. The caller decides who is inside the blast.
    pub fn apply_vehicle_blast_losses(&mut self, victims: &[VehicleId]) {
        for &vid in victims {
            if let Some(cargo) = self.remove_destroyed_vehicle(vid) {
                self.cargo_lost_to_blast = self.cargo_lost_to_blast.saturating_add(u64::from(cargo));
                self.vehicles_lost_to_blast = self.vehicles_lost_to_blast.saturating_add(1);
            }
        }
    }

    /// One step of flood on the fleet: `hits` are the trucks in the water. Trucks out of it that
    /// stand at a stop are repaired (idle trucks wait where they last unloaded, not at home).
    pub fn apply_vehicle_flood(&mut self, hits: &[(VehicleId, super::vehicle_flood::FloodEffect)], dt_s: f32) {
        use super::vehicle_flood::{FloodEffect, REPAIR_S};
        let mut lost = Vec::new();
        for &(vid, effect) in hits {
            if !self.vehicles.contains_key(&vid) {
                continue;
            }
            let wear = self.vehicle_flood_wear.entry(vid).or_insert(0.0);
            match effect {
                FloodEffect::Dry => {}
                FloodEffect::Wear(per_s) => *wear += per_s * dt_s,
                FloodEffect::Swept => *wear = 1.0,
            }
            if *wear >= 1.0 {
                lost.push(vid);
            }
        }
        for vid in lost {
            let machine = self.vehicles.get(&vid).and_then(|v| match v.mode {
                VehicleMode::Machine { kind, .. } => Some(kind),
                _ => None,
            });
            if let Some(cargo) = self.remove_destroyed_vehicle(vid) {
                self.machines_lost_to_flood.extend(machine);
                self.cargo_lost_to_flood = self.cargo_lost_to_flood.saturating_add(u64::from(cargo));
                self.vehicles_lost_to_flood = self.vehicles_lost_to_flood.saturating_add(1);
            }
        }
        let vehicles = &self.vehicles;
        self.vehicle_flood_wear.retain(|vid, wear| {
            let Some(v) = vehicles.get(vid) else { return false };
            let at_a_stop = v.driving().is_none();
            if at_a_stop && !hits.iter().any(|(h, _)| h == vid) {
                *wear -= dt_s / REPAIR_S;
            }
            *wear > 0.0
        });
    }

    /// Remove a destroyed vehicle and release what it held. Returns the cargo units lost with it
    /// (0 when it was empty), or `None` when it is already gone.
    fn remove_destroyed_vehicle(&mut self, vid: VehicleId) -> Option<u32> {
        if self.vehicles.get(&vid)?.unknown_legacy_held { return None; }
        let v = self.vehicles.remove(&vid)?;
        let stop = v.mode.is_machine().then(|| self.machine_stops.get(&v.at).copied()).flatten();
        let came = self.came_way.remove(&vid);
        if let Some(wreck) = super::wrecks::wreck_of(&v, self.tick, stop, came, &self.road_wrecks) {
            self.wrecks.insert(vid, wreck);
        }
        self.vehicle_fire_accum.remove(&vid);
        self.vehicle_flood_wear.remove(&vid);
        self.truck_damage.remove(&vid);
        let mut cargo_lost = 0u32;
        if let Some(a) = v.assignment {
            if v.phase.is_loaded() {
                let dst = self.stock.entry_mut(a.sink, &a.cargo);
                dst.inbound = dst.inbound.saturating_sub(a.load);
                if let Some(o) = self.orders.get_mut(&a.order) {
                    o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                    o.stats.lost = o.stats.lost.saturating_add(a.load);
                    o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                }
                cargo_lost = a.load;
            } else {
                let src = self.stock.entry_mut(a.source, &a.cargo);
                src.reserved_out = src.reserved_out.saturating_sub(a.load);
                let dst = self.stock.entry_mut(a.sink, &a.cargo);
                dst.inbound = dst.inbound.saturating_sub(a.load);
                if let Some(o) = self.orders.get_mut(&a.order) {
                    o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                    o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                }
            }
        }
        Some(cargo_lost)
    }

    // ── commands ────────────────────────────────────────────────────────────────

    /// Take a new picture of who holds what; the next tick rechecks the trips under way.
    pub fn set_site_access(&mut self, access: SiteAccess) {
        if self.site_access != access {
            self.site_access = access;
            self.access_changed = true;
            self.command_seq = self.command_seq.wrapping_add(1);
        }
    }

    fn hostile_order(&self, o: &Order) -> bool {
        [o.source, o.sink].iter().any(|&s| self.site_access.hostile_holder(o.owner, s).is_some())
    }

    /// Call off pickups to or from a hostile site. Loads on board are turned by
    /// [`Self::care_for_vehicles`].
    fn recheck_access(&mut self) {
        let ids: Vec<VehicleId> = self.vehicles.keys().copied().collect();
        for vid in ids {
            let v = &self.vehicles[&vid];
            let Some(a) = v.assignment.as_ref().filter(|_| !v.unknown_legacy_held) else {
                continue;
            };
            let hostile = |site| self.site_access.hostile_holder(v.owner, site).is_some();
            if !v.phase.is_loaded() && (hostile(a.source) || hostile(a.sink)) {
                self.abort_unloaded_trip(vid);
            }
        }
    }

    /// The rail line to `goal` that passes where the train is, and how far along it the train
    /// already stands. `None`: no such line.
    fn rail_way_back(&self, vid: VehicleId, goal: SiteId, travel: &dyn TravelModel) -> Option<((SiteId, SiteId), Leg)> {
        let v = self.vehicles.get(&vid)?;
        let Some((pair, leg)) = v.driving() else {
            // Standing in a yard.
            let ticks = travel.rail_travel_ticks(v.at, goal, v.speed_mps)?;
            return Some(((v.at, goal), Leg::new(ticks.max(1))));
        };
        if goal == pair.0 {
            return Some(((pair.1, pair.0), leg.turned()));
        }
        if goal == pair.1 {
            return Some((pair, leg));
        }
        // Another yard: a line from either end of this one that runs through the train's block.
        let path = self.rail_path_of(pair.0, pair.1, travel);
        let pos = leg.fraction() * path.length_m();
        let here = path.spans.get(path.span_at(pos).unwrap_or(0))?;
        let into = pos - here.start_m;
        [pair.1, pair.0].into_iter().find_map(|from| {
            let path = travel.rail_path(from, goal)?;
            let s = path.spans.iter().find(|s| s.block == here.block)?;
            let at = if s.dir == here.dir { s.start_m + into } else { s.end_m - into };
            let left = 1.0 - (at.max(s.start_m).min(s.end_m) / path.length_m().max(1e-3)).clamp(0.0, 1.0);
            let total = travel.rail_travel_ticks(from, goal, v.speed_mps)?.max(1);
            Some(((from, goal), Leg { remaining: ((left * total as f32).ceil() as u32).clamp(1, total), total }))
        })
    }

    /// A train called back that meets one coming the other way on the same track can never pass
    /// it: it clears the line to the yard at the other end and sets out again from there.
    fn rail_give_way(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        let Some(hold) = self.rail_board.hold_of(vid) else { return };
        let Some(v) = self.vehicles.get(&vid) else { return };
        let Some(line) = v.turned_back.filter(|l| l.1 == v.called_back_to()) else { return };
        let path = self.rail_path_of(line.0, line.1, travel);
        if !self.rail_board.head_on(vid, &path, hold.at) {
            return;
        }
        let v = self.vehicles.get_mut(&vid).expect("read above");
        let (VehiclePhase::Hauling(leg) | VehiclePhase::Returning(leg)) = &mut v.phase else { return };
        if leg.remaining >= leg.total {
            return; // still in the yard, in nobody's way
        }
        *leg = leg.turned();
        let frac = leg.fraction();
        v.turned_back = Some((line.1, line.0));
        // The next train this tick must see it facing its new way.
        let path = self.rail_path_of(line.1, line.0, travel);
        self.rail_board.release(vid);
        self.rail_board.claim_train(vid, &path, frac * path.length_m(), self.train_m(vid));
    }

    /// Book a load on board to `goal` instead. `source == sink` marks a load on its way back: no
    /// order starts out like that, and unloading it is not a delivery.
    fn rebook_load(&mut self, vid: VehicleId, goal: SiteId) {
        let Some(a) = self.vehicles.get_mut(&vid).and_then(|v| v.assignment.as_mut()) else {
            return;
        };
        let old_sink = std::mem::replace(&mut a.sink, goal);
        a.source = goal;
        let (cargo, load) = (a.cargo.clone(), a.load);
        let dst = self.stock.entry_mut(old_sink, &cargo);
        dst.inbound = dst.inbound.saturating_sub(load);
        let back = self.stock.entry_mut(goal, &cargo);
        back.inbound = back.inbound.saturating_add(load);
    }

    pub fn apply(&mut self, mut cmd: LogisticsOrderCommand) -> CommandOutcome {
        cmd.canonicalize_cargo();
        self.command_seq = self.command_seq.wrapping_add(1);
        let out = self.apply_inner(cmd);
        let why = match &out {
            CommandOutcome::Rejected(why) => Some(why.clone()),
            CommandOutcome::Refused(why) => Some(why.to_string()),
            _ => None,
        };
        if let Some(why) = why {
            self.rejected.push((self.tick, why));
            if self.rejected.len() > 32 {
                self.rejected.drain(0..16);
            }
        }
        out
    }

    fn apply_inner(&mut self, cmd: LogisticsOrderCommand) -> CommandOutcome {
        use LogisticsOrderCommand as C;
        match cmd {
            C::Automatic(inner) => {
                let out = self.apply_inner(*inner);
                if let CommandOutcome::CreatedOrder(id) = out {
                    if let Some(o) = self.orders.get_mut(&id) {
                        o.auto_made = true;
                    }
                }
                out
            }
            C::RegisterSite { site, name } => {
                self.sites.insert(site, name);
                CommandOutcome::Ok
            }
            C::RemoveSite { site } => {
                // The entity may disappear; retain its ledger identity while a legacy held
                // vehicle still has claims. Never silently erase those balances.
                if self.vehicles.values().any(|v| v.unknown_legacy_held && v.assignment.as_ref().is_some_and(|a| a.source == site || a.sink == site)) {
                    return CommandOutcome::Rejected(format!("site {} has an unknown-position legacy trip", site.0));
                }
                if self.sites.remove(&site).is_none() {
                    return CommandOutcome::Rejected(format!("unknown site {}", site.0));
                }
                self.fail_orders_touching(site);
                self.site_priority.remove(&site);
                self.waiting_fleets.remove(&site);
                self.demands.retain(|(s, _), _| *s != site);
                self.stock.entries.retain(|(s, _), _| *s != site);
                CommandOutcome::Ok
            }
            C::BuildVehicle {
                owner,
                home,
                class_mask,
                capacity_units,
                speed_mps,
                cost,
            } => {
                if !self.sites.contains_key(&home) {
                    return CommandOutcome::Rejected(format!("vehicle home {} unknown", home.0));
                }
                if capacity_units == 0 || !(speed_mps > 0.0) {
                    return CommandOutcome::Rejected("vehicle needs capacity and speed".into());
                }
                if let Some((cargo, need)) = cost
                    .iter()
                    .find(|(cargo, need)| self.stock.get(home, cargo).available() < *need)
                {
                    return CommandOutcome::Rejected(format!(
                        "site {} lacks {} {} to build a vehicle",
                        home.0, need, cargo.0
                    ));
                }
                for (cargo, need) in &cost {
                    let e = self.stock.entry_mut(home, cargo);
                    e.on_hand -= *need;
                }
                self.apply_inner(C::AddVehicle {
                    owner,
                    home,
                    class_mask,
                    capacity_units,
                    speed_mps,
                })
            }
            C::BuyMachine { owner, home, kind } => self.buy_machine(owner, home, kind),
            C::AddFireEngine { owner, home } => self.park_new_machine(owner, home, MachineKind::FireEngine),
            C::SendMachine { owner, vehicle, tile } => self.send_machine(owner, vehicle, tile),
            C::ClearWreck { wreck } => {
                self.wrecks.remove(&wreck);
                CommandOutcome::Ok
            }
            C::CallBackMachine { owner, vehicle } => self.set_machine_goal(owner, vehicle, None),
            C::BuildTrain { owner, home, wagons, wagon_capacity, speed_mps, cost } => {
                if !self.sites.contains_key(&home) {
                    return CommandOutcome::Rejected(format!("train home {} unknown", home.0));
                }
                // Everything `AddTrain` refuses is checked here first: after the debit it is too late.
                if wagons == 0 || wagon_capacity == 0 || !(speed_mps > 0.0) {
                    return CommandOutcome::Rejected("train needs wagons and speed".into());
                }
                if let Some((cargo, need)) = cost.iter().find(|(cargo, need)| self.stock.get(home, cargo).available() < *need) {
                    return CommandOutcome::Rejected(format!("yard {} lacks {} {} to build a train", home.0, need, cargo.0));
                }
                for (cargo, need) in &cost {
                    self.stock.entry_mut(home, cargo).on_hand -= *need;
                }
                self.apply_inner(C::AddTrain { owner, home, wagons, wagon_capacity, speed_mps })
            }
            C::AddTrain { owner, home, wagons, wagon_capacity, speed_mps } => {
                if wagons == 0 || wagon_capacity == 0 {
                    return CommandOutcome::Rejected("train needs wagons".into());
                }
                let out = self.apply_inner(C::AddVehicle {
                    owner,
                    home,
                    class_mask: CargoClassMask(CargoClassMask::FREIGHT.0 | CargoClassMask::TANKER.0),
                    capacity_units: u32::from(wagons) * wagon_capacity,
                    speed_mps,
                });
                if let CommandOutcome::CreatedVehicle(id) = out {
                    if let Some(v) = self.vehicles.get_mut(&id) {
                        v.mode = VehicleMode::Rail { wagons };
                    }
                }
                out
            }
            C::AddVehicle {
                owner,
                home,
                class_mask,
                capacity_units,
                speed_mps,
            } => {
                if !self.sites.contains_key(&home) {
                    return CommandOutcome::Rejected(format!("vehicle home {} unknown", home.0));
                }
                if capacity_units == 0 || !(speed_mps > 0.0) {
                    return CommandOutcome::Rejected("vehicle needs capacity and speed".into());
                }
                self.next_vehicle += 1;
                let id = VehicleId(self.next_vehicle);
                self.vehicles.insert(
                    id,
                    Vehicle {
                        id,
                        owner,
                        class_mask,
                        capacity_units,
                        speed_mps,
                        home,
                        at: home,
                        phase: VehiclePhase::Idle,
                        assignment: None,
                        mode: VehicleMode::Road,
                        signal_hold: false,
                        no_route_retries: 0,
                        road_trip: None,
                        stands_m: None,
                        unknown_legacy_held: false,
                        turned_back: None,
                    },
                );
                CommandOutcome::CreatedVehicle(id)
            }
            C::SetStock {
                site,
                cargo,
                on_hand,
            } => {
                if !self.sites.contains_key(&site) {
                    return CommandOutcome::Rejected(format!("unknown site {}", site.0));
                }
                self.stock.entry_mut(site, &cargo).on_hand = on_hand;
                CommandOutcome::Ok
            }
            C::AddStock {
                site,
                cargo,
                amount,
            } => {
                if !self.sites.contains_key(&site) {
                    return CommandOutcome::Rejected(format!("unknown site {}", site.0));
                }
                let e = self.stock.entry_mut(site, &cargo);
                e.on_hand = e.on_hand.saturating_add(amount);
                CommandOutcome::Ok
            }
            C::ReturnStock { from, to } => {
                if from == to || !self.sites.contains_key(&from) || !self.sites.contains_key(&to) {
                    return CommandOutcome::Rejected(format!("no stock to move from {} to {}", from.0, to.0));
                }
                let rows: Vec<(CargoKind, u32)> = self
                    .stock
                    .entries
                    .iter()
                    .filter(|((s, _), e)| *s == from && e.available() > 0)
                    .map(|((_, cargo), e)| (cargo.clone(), e.available()))
                    .collect();
                for (cargo, n) in rows {
                    self.stock.entry_mut(from, &cargo).on_hand -= n;
                    let e = self.stock.entry_mut(to, &cargo);
                    e.on_hand = e.on_hand.saturating_add(n);
                }
                CommandOutcome::Ok
            }
            C::ConsumeStock {
                site,
                cargo,
                amount,
            } => {
                if !self.sites.contains_key(&site) {
                    return CommandOutcome::Rejected(format!("unknown site {}", site.0));
                }
                let e = self.stock.entry_mut(site, &cargo);
                let take = amount.min(e.on_hand);
                e.on_hand -= take;
                // Self-metered consumers (plants, sites, fronts) report draw through here.
                if let Some(d) = self.demands.get_mut(&(site, cargo)) {
                    d.consumed_total += u64::from(take);
                    d.shortfall_total += u64::from(amount - take);
                }
                CommandOutcome::Ok
            }
            C::CreateStandingLine {
                owner,
                source,
                sink,
                cargo,
                priority,
                vehicle_cap,
            } => self.create_order(
                owner,
                OrderKind::StandingLine,
                source,
                sink,
                cargo,
                priority,
                vehicle_cap,
            ),
            C::CreateOneOffRun {
                owner,
                source,
                sink,
                cargo,
                quantity,
                priority,
                vehicle_cap,
            } => {
                if quantity == 0 {
                    return CommandOutcome::Rejected("run quantity must be > 0".into());
                }
                self.create_order(
                    owner,
                    OrderKind::OneOffRun { quantity },
                    source,
                    sink,
                    cargo,
                    priority,
                    vehicle_cap,
                )
            }
            C::Cancel { order } => self.cancel(order),
            C::Pause { order } => self.with_live_order(order, |o| {
                if o.status != OrderStatus::Cancelling {
                    o.status = OrderStatus::Paused;
                }
            }),
            C::Resume { order } => self.with_live_order(order, |o| {
                if o.status == OrderStatus::Paused {
                    o.status = OrderStatus::Pending;
                    o.waiting_ticks = 0;
                }
            }),
            C::SetPriority { order, priority } => {
                self.with_live_order(order, |o| o.priority = priority)
            }
            C::SetSitePriority { site, priority } => {
                if !self.sites.contains_key(&site) {
                    return CommandOutcome::Rejected(format!("unknown site {}", site.0));
                }
                let p = priority.clamp(SITE_PRIORITY_MIN, SITE_PRIORITY_MAX);
                if p == SITE_PRIORITY_DEFAULT {
                    self.site_priority.remove(&site);
                } else {
                    self.site_priority.insert(site, p);
                }
                CommandOutcome::Ok
            }
            C::PublishDemand {
                site,
                cargo,
                consumer,
                buffer_target,
                reorder_point,
                draw_rate_per_min,
                priority,
            } => {
                if !self.sites.contains_key(&site) {
                    return CommandOutcome::Rejected(format!("demand site {} unknown", site.0));
                }
                let reorder_point = reorder_point.min(buffer_target);
                let d = self
                    .demands
                    .entry((site, cargo.clone()))
                    .or_insert_with(|| DrawDemand {
                        site,
                        cargo,
                        consumer,
                        buffer_target,
                        reorder_point,
                        draw_rate_per_min,
                        priority,
                        health: DemandHealth::Satisfied,
                        starved_ticks: 0,
                        unmet_ticks: 0,
                        consumed_total: 0,
                        shortfall_total: 0,
                        draw_accum: 0,
                    });
                d.consumer = consumer;
                d.buffer_target = buffer_target;
                d.reorder_point = reorder_point;
                d.draw_rate_per_min = draw_rate_per_min;
                d.priority = priority;
                CommandOutcome::Ok
            }
            C::RetractDemand { site, cargo } => {
                if self.demands.remove(&(site, cargo)).is_none() {
                    return CommandOutcome::Rejected("no such demand".into());
                }
                CommandOutcome::Ok
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn create_order(
        &mut self,
        owner: OwnerId,
        kind: OrderKind,
        source: SiteId,
        sink: SiteId,
        cargo: CargoKind,
        priority: Priority,
        vehicle_cap: Option<u32>,
    ) -> CommandOutcome {
        if !self.sites.contains_key(&source) || !self.sites.contains_key(&sink) {
            return CommandOutcome::Rejected("order source/sink site unknown".into());
        }
        if source == sink {
            return CommandOutcome::Rejected("order source and sink are the same site".into());
        }
        if vehicle_cap == Some(0) {
            return CommandOutcome::Rejected("vehicle cap must be > 0".into());
        }
        for (end, site) in [(OrderEnd::Source, source), (OrderEnd::Destination, sink)] {
            if let Some(holder) = self.site_access.hostile_holder(owner, site) {
                let name = self.sites.get(&site).cloned().unwrap_or_default();
                return CommandOutcome::Refused(OrderRefusal::HostileSite { end, site, name, holder });
            }
        }
        self.next_order += 1;
        let id = OrderId(self.next_order);
        self.orders.insert(
            id,
            Order {
                id,
                owner,
                kind,
                source,
                sink,
                cargo,
                priority,
                vehicle_cap,
                status: OrderStatus::Pending,
                created_tick: self.tick,
                finished_tick: None,
                stats: OrderStats::default(),
                waiting_ticks: 0,
                refilling: false,
                auto_made: false,
            },
        );
        CommandOutcome::CreatedOrder(id)
    }

    fn with_live_order(&mut self, id: OrderId, f: impl FnOnce(&mut Order)) -> CommandOutcome {
        match self.orders.get_mut(&id) {
            Some(o) if !o.status.is_terminal() => {
                f(o);
                CommandOutcome::Ok
            }
            Some(_) => CommandOutcome::Rejected(format!("order {} already finished", id.0)),
            None => CommandOutcome::Rejected(format!("unknown order {}", id.0)),
        }
    }

    /// Orders the sim will not cancel, because one of their trucks is held at an unknown position.
    /// The snapshot publishes this same set, so no surface offers a command that is refused.
    pub fn uncancellable_orders(&self) -> impl Iterator<Item = OrderId> + '_ {
        self.vehicles
            .values()
            .filter(|v| v.unknown_legacy_held)
            .filter_map(|v| v.assignment.as_ref().map(|a| a.order))
    }

    /// Cancel: abort unloaded pickups (release reservations); loaded trips finish delivering.
    fn cancel(&mut self, id: OrderId) -> CommandOutcome {
        match self.orders.get(&id) {
            None => return CommandOutcome::Rejected(format!("unknown order {}", id.0)),
            Some(o) if o.status.is_terminal() => {
                return CommandOutcome::Rejected(format!("order {} already finished", id.0))
            }
            Some(_) => {}
        }
        if self.uncancellable_orders().any(|held| held == id) {
            return CommandOutcome::Rejected(format!("order {} has an unknown-position legacy trip; keep held or load a verified earlier save", id.0));
        }
        let vids: Vec<VehicleId> = self
            .vehicles
            .values()
            .filter(|v| {
                v.assignment.as_ref().is_some_and(|a| a.order == id) && !v.phase.is_loaded()
            })
            .map(|v| v.id)
            .collect();
        for vid in vids {
            self.abort_unloaded_trip(vid);
        }
        let tick = self.tick;
        let o = self.orders.get_mut(&id).expect("checked above");
        o.status = OrderStatus::Cancelling;
        if o.stats.trips_in_flight == 0 {
            o.status = OrderStatus::Cancelled;
            o.finished_tick = Some(tick);
            self.push_event(Some(id), OrderEventKind::Cancelled);
        }
        CommandOutcome::Ok
    }

    /// Release a vehicle whose cargo is not yet on board; undo reservations. A train already out
    /// on the line runs back along it to the yard it left.
    fn abort_unloaded_trip(&mut self, vid: VehicleId) {
        self.note_left_on_road(vid);
        let Some(v) = self.vehicles.get_mut(&vid) else {
            return;
        };
        if v.unknown_legacy_held { return; }
        let Some(a) = v.assignment.take() else {
            return;
        };
        let was_loading = matches!(v.phase, VehiclePhase::Loading(_));
        v.phase = match v.phase {
            VehiclePhase::ToPickup(l) if v.mode.is_rail() && v.at != a.source && l.remaining < l.total => {
                v.turned_back = Some((a.source, v.at));
                v.signal_hold = false;
                VehiclePhase::Returning(l.turned())
            }
            _ => VehiclePhase::Idle,
        };
        v.stop_trip();
        if was_loading {
            // Loading is the pickup site; the deadhead leg already finished.
            v.at = a.source;
        }
        let src = self.stock.entry_mut(a.source, &a.cargo);
        src.reserved_out = src.reserved_out.saturating_sub(a.load);
        let dst = self.stock.entry_mut(a.sink, &a.cargo);
        dst.inbound = dst.inbound.saturating_sub(a.load);
        if let Some(o) = self.orders.get_mut(&a.order) {
            o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
            o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
        }
    }

    /// Drop newest unpicked reservations until `reserved_out` fits `on_hand`. Loaded trips stay.
    pub fn trim_unpicked_reservations(&mut self, site: SiteId, cargo: &CargoKind, on_hand: u32) {
        let reserved = self.stock.get(site, cargo).reserved_out;
        if reserved <= on_hand {
            return;
        }
        let mut trips: Vec<VehicleId> = self
            .vehicles
            .values()
            .filter(|v| {
                v.assignment
                    .as_ref()
                    .is_some_and(|a| a.source == site && &a.cargo == cargo)
                    && !v.phase.is_loaded()
            })
            .map(|v| v.id)
            .collect();
        trips.sort_by_key(|id| id.0);
        let mut keep = 0u32;
        let mut abort = Vec::new();
        for id in trips {
            let load = self.vehicles[&id].assignment.as_ref().map(|a| a.load).unwrap_or(0);
            if keep.saturating_add(load) <= on_hand {
                keep = keep.saturating_add(load);
            } else {
                abort.push(id);
            }
        }
        for id in abort {
            self.abort_unloaded_trip(id);
        }
    }

    /// Call before a job's trip is dropped: a truck that has driven some of it is out on the road,
    /// not parked at the site it was booked from.
    fn note_left_on_road(&mut self, vid: VehicleId) {
        let out = self.vehicles.get(&vid).is_some_and(|v| {
            !v.mode.is_rail() && v.road_trip.as_ref().is_some_and(|t| t.prior_driven_m + t.driven_m > 0.0)
        });
        if out {
            self.left_on_road.insert(vid);
        }
    }

    /// Stuck-truck recovery, last rung: the vehicle drops its trip and stands where it is (never
    /// moved: it is free to take a job it can reach from there). Its task goes
    /// back to the order (reservations / in-flight released, so the allocator re-issues it); cargo
    /// already on board returns to the source's stock. Returns `false` when there is nothing to
    /// release (no such vehicle, or it is not on a trip).
    pub fn release_stuck_trip(&mut self, vid: VehicleId) -> bool {
        let Some(v) = self.vehicles.get(&vid) else {
            return false;
        };
        if v.unknown_legacy_held || v.assignment.is_none() || v.road_trip.is_some() {
            return false;
        }
        if v.phase.is_loaded() {
            let v = self.vehicles.get_mut(&vid).expect("listed");
            let a = v.assignment.take().expect("checked");
            v.phase = VehiclePhase::Idle;
            let src = self.stock.entry_mut(a.source, &a.cargo);
            src.on_hand = src.on_hand.saturating_add(a.load);
            let dst = self.stock.entry_mut(a.sink, &a.cargo);
            dst.inbound = dst.inbound.saturating_sub(a.load);
            if let Some(o) = self.orders.get_mut(&a.order) {
                o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
            }
        } else {
            self.abort_unloaded_trip(vid);
        }
        let v = self.vehicles.get_mut(&vid).expect("listed");
        v.phase = VehiclePhase::Idle;
        v.turned_back = None;
        true
    }

    /// The road ahead of a truck is cut and no other way was found. An empty truck gives the job
    /// back and drives home; a loaded one brings its load back to the source. It keeps its place
    /// on the road, so nothing jumps. `false` when it has nowhere to turn to.
    pub fn turn_back(&mut self, vid: VehicleId) -> bool {
        let Some(v) = self.vehicles.get_mut(&vid).filter(|v| v.can_turn_back()) else {
            return false;
        };
        let goal = if v.phase.is_loaded() { v.assignment.as_ref().expect("checked").source } else { v.home };
        if !self.sites.contains_key(&goal) {
            return false;
        }
        let mut trip = v.road_trip.take().expect("checked");
        if v.phase.is_loaded() {
            v.phase = VehiclePhase::Hauling(Leg::new(1));
            self.rebook_load(vid, goal);
        } else {
            self.abort_unloaded_trip(vid);
            self.vehicles.get_mut(&vid).expect("listed").phase = VehiclePhase::Returning(Leg::new(1));
        }
        let v = self.vehicles.get_mut(&vid).expect("listed");
        trip.pair = v.driving().expect("driving back").0;
        trip.accepted_revision = 0;
        trip.held = true;
        trip.hold_reason = None;
        v.road_trip = Some(trip);
        true
    }

    /// Stuck-truck recovery: re-time a vehicle's current trip leg to `total_ticks`, keeping the
    /// share already driven (the route was re-planned under it). `false` if it is not on a trip.
    pub fn retime_trip(&mut self, vid: VehicleId, total_ticks: u32) -> bool {
        let Some(v) = self.vehicles.get_mut(&vid) else {
            return false;
        };
        if v.unknown_legacy_held || v.road_trip.is_some() {
            return false;
        }
        let (VehiclePhase::ToPickup(l) | VehiclePhase::Hauling(l) | VehiclePhase::Returning(l)) = &mut v.phase else {
            return false;
        };
        let total = total_ticks.max(1);
        let f = l.fraction();
        l.total = total;
        l.remaining = ((1.0 - f) * total as f32).ceil().max(1.0) as u32;
        true
    }

    fn fail_orders_touching(&mut self, site: SiteId) {
        let ids: Vec<OrderId> = self
            .orders
            .values()
            .filter(|o| !o.status.is_terminal() && (o.source == site || o.sink == site))
            .map(|o| o.id)
            .collect();
        for id in &ids {
            let vids: Vec<VehicleId> = self
                .vehicles
                .values()
                .filter(|v| v.assignment.as_ref().is_some_and(|a| a.order == *id))
                .map(|v| v.id)
                .collect();
            for vid in vids {
                let loaded = self.vehicles[&vid].phase.is_loaded();
                if loaded {
                    // Cargo on board with nowhere to go: written off.
                    self.note_left_on_road(vid);
                    let v = self.vehicles.get_mut(&vid).expect("listed");
                    let a = v.assignment.take().expect("filtered");
                    v.phase = VehiclePhase::Idle;
                    v.stop_trip();
                    v.turned_back = None;
                    v.at = a.source;
                    let dst = self.stock.entry_mut(a.sink, &a.cargo);
                    dst.inbound = dst.inbound.saturating_sub(a.load);
                    let o = self.orders.get_mut(id).expect("listed");
                    o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                    o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                    o.stats.lost += a.load;
                } else {
                    self.abort_unloaded_trip(vid);
                }
            }
            let tick = self.tick;
            let o = self.orders.get_mut(id).expect("listed");
            o.status = OrderStatus::Failed(FailReason::SiteRemoved);
            o.finished_tick = Some(tick);
            self.push_event(Some(*id), OrderEventKind::Failed(FailReason::SiteRemoved));
        }
        for v in self.vehicles.values_mut() {
            // The line an empty train was running back along went with the yard at its end.
            if v.assignment.is_none() && v.turned_back.is_some_and(|l| l.0 == site || l.1 == site) {
                v.turned_back = None;
                v.phase = VehiclePhase::Idle;
            }
            if v.home == site && v.turned_back.is_none() && matches!(v.phase, VehiclePhase::Returning(_)) {
                v.phase = VehiclePhase::Idle;
                v.stop_trip();
            }
            if v.at == site {
                v.at = v.home;
                // Already driving off to another job: it goes on from where it is.
                if let Some(trip) = v.road_trip.as_mut().filter(|t| t.pair.0 == site) {
                    trip.pair.0 = v.home;
                }
            }
        }
    }

    fn push_event(&mut self, order: Option<OrderId>, kind: OrderEventKind) {
        self.events.push(OrderEvent {
            tick: self.tick,
            order,
            kind,
        });
        let max = self.config.max_events.max(1);
        if self.events.len() > max {
            let drop = self.events.len() - max;
            self.events.drain(0..drop);
        }
    }

    // ── tick ────────────────────────────────────────────────────────────────────

    /// Advance one sim tick: trips → consumption → order closure → allocation → prune.
    pub fn tick(&mut self, travel: &dyn TravelModel) {
        if std::mem::take(&mut self.access_changed) {
            self.recheck_access();
        }
        self.care_for_vehicles(travel);
        self.advance_vehicles(travel);
        self.repair_trucks(travel);
        self.consume_demands();
        self.close_finished_orders();
        self.advance_demand_adverts();
        self.allocate(travel);
        self.send_idle_trucks_home(travel);
        self.dispatch_machines(travel);
        self.prune_finished();
        self.tick += 1;
    }

    /// Trucks nobody has needed for [`SimConfig::idle_return_ticks`] set off for their home depot.
    /// They stay in the free pool all the way, so a new order can still take them.
    fn send_idle_trucks_home(&mut self, travel: &dyn TravelModel) {
        let after = self.config.idle_return_ticks;
        let vehicles = &self.vehicles;
        self.idle_ticks.retain(|id, _| vehicles.get(id).is_some_and(|v| matches!(v.phase, VehiclePhase::Idle)));
        // A new job takes it from where it stands.
        self.left_on_road.retain(|id| vehicles.get(id).is_some_and(|v| matches!(v.phase, VehiclePhase::Idle)));
        if after == 0 {
            return;
        }
        let mut leaving = Vec::new();
        for v in self.vehicles.values() {
            if v.mode.is_rail() || !v.is_free() || !matches!(v.phase, VehiclePhase::Idle) || self.truck_out_of_service(v.id) {
                continue;
            }
            // At home, unless its job site vanished and left it standing out on the road.
            // One left out on the road does not wait for a job there.
            let left_out = self.left_on_road.contains(&v.id);
            let at_home = !left_out && v.at == v.home && !match travel.road_plan(v.home, v.home) {
                RoadPlan::Pending { origin_m: Some(m) } | RoadPlan::Cut { origin_m: Some(m) } => v.stands_away_from(m).is_some(),
                _ => false,
            };
            if at_home || !self.sites.contains_key(&v.home) {
                continue;
            }
            let idle = self.idle_ticks.entry(v.id).or_insert(if left_out { after - 1 } else { 0 });
            *idle += 1;
            if *idle >= after {
                *idle = 0; // no way home right now: ask again after another wait
                if let Some(t) = travel.travel_ticks(v.at, v.home, v.speed_mps) {
                    leaving.push((v.id, t));
                }
            }
        }
        for (vid, ticks) in leaving {
            self.vehicles.get_mut(&vid).expect("listed").phase = VehiclePhase::Returning(Leg::new(ticks));
            let _ = self.advance_road_vehicle(vid, travel, false);
            self.left_on_road.remove(&vid);
        }
    }

    /// The way home closed before the truck pulled out: it waits where it stands.
    fn call_off_return(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        let Some(v) = self.vehicles.get_mut(&vid).filter(|v| !v.mode.is_machine()) else { return };
        let not_left = v.road_trip.as_ref().is_some_and(|t| t.points_m.is_empty());
        if matches!(v.phase, VehiclePhase::Returning(_)) && not_left && travel.travel_ticks(v.at, v.home, v.speed_mps).is_none() {
            v.phase = VehiclePhase::Idle;
            v.stop_trip();
        }
    }

    fn advance_vehicles(&mut self, travel: &dyn TravelModel) {
        self.claim_rail_positions(travel);
        // A stopped truck, one waiting on higher ground, or one with nowhere to take its load, is off
        // the carriageway: nobody queues behind it. A flood moves the last kind all the same.
        let parked: BTreeSet<VehicleId> = self
            .vehicles
            .values()
            .filter(|v| {
                self.truck_stopped(v.id) || v.in_shelter() || (self.load_stranded(v.id) && v.shelter_stop().is_none())
            })
            .map(|v| v.id)
            .collect();
        self.road_queue.rebuild(self.vehicles.iter().filter(|(id, _)| !parked.contains(id)));
        let gap_m = f64::from(self.config.road_exit_gap_m);
        self.road_wrecks.begin_tick(self.tick, gap_m, self.vehicles.iter().filter(|(id, _)| !parked.contains(id)));
        let ids: Vec<VehicleId> = self.vehicles.keys().copied().collect();
        for vid in ids {
            // It keeps its phase, load and claims until it is repaired or a way opens.
            if parked.contains(&vid) {
                continue;
            }
            // Zero-length legs chain within the same tick (bounded: four phases).
            let mut steps = 0;
            let mut counted = false;
            loop {
                steps += 1;
                if steps > 5 {
                    break;
                }
                let (idle, remaining, rail_travel) = {
                    let v = self.vehicles.get(&vid).expect("listed");
                    let remaining = match &v.phase {
                        VehiclePhase::Idle => None,
                        VehiclePhase::ToPickup(l)
                        | VehiclePhase::Loading(l)
                        | VehiclePhase::Hauling(l)
                        | VehiclePhase::Unloading(l)
                        | VehiclePhase::Returning(l) => Some(l.remaining),
                    };
                    let rail_travel = v.mode.is_rail()
                        && matches!(v.phase, VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) | VehiclePhase::Returning(_));
                    (remaining.is_none(), remaining.unwrap_or(0), rail_travel)
                };
                if idle {
                    break;
                }
                // Managed movement gates even a zero countdown before arrival.
                if let Some(arrived) = self.advance_road_vehicle(vid, travel, !counted) {
                    if counted || !arrived {
                        self.call_off_return(vid, travel);
                        break;
                    }
                    counted = true;
                    self.finish_leg(vid, travel);
                    continue;
                }
                if remaining > 0 {
                    if counted {
                        break;
                    }
                    // A timed leg on flat tyres counts down every other tick.
                    if self.tick % 2 == 1
                        && self.truck_damage.contains_key(&vid)
                        && !matches!(self.vehicles[&vid].phase, VehiclePhase::Loading(_) | VehiclePhase::Unloading(_))
                    {
                        break;
                    }
                    if rail_travel && !self.rail_may_step(vid, travel) {
                        self.vehicles.get_mut(&vid).expect("listed").signal_hold = true;
                        self.rail_give_way(vid, travel);
                        break;
                    }
                    if rail_travel {
                        self.rail_commit_step(vid, travel);
                        self.vehicles.get_mut(&vid).expect("listed").signal_hold = false;
                    }
                    let v = self.vehicles.get_mut(&vid).expect("listed");
                    if let VehiclePhase::ToPickup(l)
                    | VehiclePhase::Loading(l)
                    | VehiclePhase::Hauling(l)
                    | VehiclePhase::Unloading(l)
                    | VehiclePhase::Returning(l) = &mut v.phase
                    {
                        l.remaining -= 1;
                        counted = true;
                        if l.remaining > 0 {
                            break;
                        }
                    }
                }
                self.finish_leg(vid, travel);
            }
        }
    }

    /// `Some` denotes managed road motion; `true` permits arrival this tick.
    fn advance_road_vehicle(&mut self, vid: VehicleId, travel: &dyn TravelModel, step: bool) -> Option<bool> {
        use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let left_out = self.left_on_road.contains(&vid);
        let v = self.vehicles.get_mut(&vid)?;
        if v.unknown_legacy_held { return Some(false); }
        if v.mode.is_rail() {
            return None;
        }
        let suffix_key = super::suffix::SuffixKey::of(v);
        let (pair, _) = v.driving()?;
        let (VehiclePhase::ToPickup(leg) | VehiclePhase::Hauling(leg) | VehiclePhase::Returning(leg)) = &mut v.phase else {
            return None;
        };
        let plan = travel.road_plan(pair.0, pair.1);
        if pair.0 == pair.1 && v.road_trip.is_none() {
            // Booked to the pickup site: load at once, unless it still stands out on the road.
            let site_m = match &plan {
                RoadPlan::Pending { origin_m } | RoadPlan::Cut { origin_m } => *origin_m,
                _ => None,
            };
            site_m.and_then(|m| {
                if left_out {
                    v.stands_m.filter(|s| (s[0] - m[0]).hypot(s[1] - m[1]) > LEG_START_SNAP_M)
                } else {
                    super::model::stands_away(v.stands_m, m)
                }
            })?;
        }
        if matches!(plan, RoadPlan::Unmanaged) && v.road_trip.is_none() {
            return None;
        }
        let origin = match &plan {
            RoadPlan::Pending { origin_m } | RoadPlan::Cut { origin_m } => *origin_m,
            RoadPlan::Ready(p) => p.leg.route.points.first().map(|p| [p.x * TILE_METRES_GAMEPLAY, p.y * TILE_METRES_GAMEPLAY]),
            RoadPlan::Unmanaged => None,
        };
        if v.road_trip.is_none() {
            // Elapsed countdown without accepted geometry is not historical position evidence.
            if pair.0 != pair.1 && (leg.remaining < leg.total || leg.total == 0) {
                v.unknown_legacy_held = true;
                return Some(false);
            }
            let Some(pose) = v.stands_m.or(origin) else { return Some(false); };
            v.road_trip = Some(RoadTrip {
                points_m: Vec::new(), accepted_revision: 0, pair, pose_m: pose,
                segment: 0, segment_offset_m: 0.0,
                driven_m: 0.0, length_m: 0.0, delay_ticks: 0, held: true,
                generation: self.tick, provenance: Vec::new(), caps_mps: Vec::new(),
                is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
            });
        }
        let trip = v.road_trip.as_mut().expect("initialized");
        // The planned leg starts somewhere else than the truck stands: ask for a way from here
        // (a stretch of no length, which the exact-position planner continues) instead of
        // jumping to the start of the leg.
        if trip.points_m.is_empty() && v.stands_m.is_some_and(|s| {
            let from_leg = |o: [f32; 2]| (s[0] - o[0]).hypot(s[1] - o[1]) > LEG_START_SNAP_M;
            match &plan {
                RoadPlan::Ready(_) => origin.is_some_and(from_leg),
                RoadPlan::Cut { .. } => true,
                RoadPlan::Pending { .. } => pair.0 == pair.1,
                RoadPlan::Unmanaged => false,
            }
        }) {
            let here = trip.pose_m.map(|m| m / TILE_METRES_GAMEPLAY);
            trip.points_m = vec![trip.pose_m; 2];
            trip.provenance = vec![crate::economy::logistics::routes::RoadSpan::Offroad { from: here, to: here }];
            trip.caps_mps = vec![v.speed_mps];
            return Some(false);
        }
        trip.held = true;
        trip.hold_reason = travel.suffix_result(vid).filter(|r| suffix_key.as_ref() == Some(&r.key)).and_then(|r| r.failure);
        if trip.pair != pair || trip.driven_m < 0.0 {
            return Some(false);
        }
        let point_m = |p: &bevy::math::Vec2| [p.x * TILE_METRES_GAMEPLAY, p.y * TILE_METRES_GAMEPLAY];
        let valid_route = |route: &crate::economy::logistics::routes::TruckRoute| {
            route.points.len() >= 2 && route.caps_mps.len() + 1 == route.points.len()
                && route.points.iter().all(|p| p.is_finite())
                && route.caps_mps.iter().all(|c| c.is_finite() && *c > 0.0)
        };
        let pair_plan = match plan {
            RoadPlan::Ready(plan) if !trip.is_suffix && valid_route(&plan.leg.route)
                && (trip.points_m.is_empty() || (trip.points_m.len() == plan.leg.route.points.len()
                    && trip.points_m.iter().zip(&plan.leg.route.points).all(|(a, b)| *a == point_m(b)))) => Some(plan),
            _ => None,
        };
        let weather = if self.weather_haul_mul <= 0.0 { 1.0 } else { self.weather_haul_mul.clamp(0.25, 1.0) };
        let worn = self.vehicle_flood_wear.get(&vid).map_or(1.0, |w| super::vehicle_flood::worn_speed_mul(*w));
        let parts = self.truck_damage.get(&vid).map_or(1.0, TruckDamage::speed_mul);
        let speed = v.speed_mps * weather * worn * parts;
        let seconds_per_tick = if let Some(plan) = pair_plan {
            let route = &plan.leg.route;
            if trip.points_m.is_empty() {
                trip.points_m = route.points.iter().map(point_m).collect();
                trip.pose_m = trip.points_m[0];
                trip.length_m = trip.points_m.windows(2).map(|w| road_distance(w[0], w[1])).sum();
                // One at a time out of the gate.
                let gap = gate_gap_ticks(&trip.points_m, &route.caps_mps, speed, plan.seconds_per_tick, self.config.road_exit_gap_m);
                let free = self.road_exit_free.entry(pair.0).or_insert(self.tick);
                let leaves = (*free).max(self.tick);
                trip.delay_ticks = trip.delay_ticks.saturating_add(u32::try_from(leaves - self.tick).unwrap_or(0));
                *free = leaves + Tick::from(gap);
            }
            // Also for the same path: roads merged or rebuilt under it carry other edge ids.
            if route.provenance.len() == route.caps_mps.len() { trip.provenance.clone_from(&route.provenance); }
            trip.caps_mps.clone_from(&route.caps_mps);
            trip.accepted_revision = plan.leg.version;
            plan.seconds_per_tick
        } else if trip.is_suffix && travel.suffix_seconds(vid, trip.generation, trip.accepted_revision).is_some() {
            travel.suffix_seconds(vid, trip.generation, trip.accepted_revision).unwrap()
        } else {
            let Some(result) = travel.suffix_result(vid).filter(|r| suffix_key.as_ref() == Some(&r.key)) else { return Some(false); };
            let Some(route) = &result.route else { return Some(false); };
            let Some(seconds) = travel.suffix_seconds(vid, trip.generation, result.revision) else { return Some(false); };
            if trip.provenance.len() + 1 != trip.points_m.len() || result.revision == trip.accepted_revision
                || result.failure.is_some() || !valid_route(route) || route.provenance.len() != route.caps_mps.len()
                || point_m(&route.points[0]).map(f32::to_bits) != trip.pose_m.map(f32::to_bits) {
                return Some(false);
            }
            trip.prior_driven_m += trip.driven_m;
            trip.driven_m = 0.0;
            trip.segment = 0;
            trip.segment_offset_m = 0.0;
            trip.points_m = route.points.iter().map(point_m).collect();
            trip.length_m = trip.points_m.windows(2).map(|w| road_distance(w[0], w[1])).sum();
            trip.provenance.clone_from(&route.provenance);
            trip.caps_mps.clone_from(&route.caps_mps);
            trip.is_suffix = true;
            trip.accepted_revision = result.revision;
            seconds
        };
        if !seconds_per_tick.is_finite() || seconds_per_tick <= 0.0 || trip.caps_mps.len() + 1 != trip.points_m.len() {
            return Some(false);
        }
        trip.held = false;
        trip.hold_reason = None;
        if self.vehicle_water_wait.contains(&vid) {
            trip.held = true;
            trip.hold_reason = Some(super::suffix::SuffixFailure::BlockedSuffix);
            return Some(false);
        }
        if !step {
            return Some(false);
        }
        if trip.delay_ticks > 0 {
            trip.delay_ticks -= 1;
            leg.remaining = leg.remaining.saturating_sub(1).max(1);
            return Some(false);
        }
        let speed = f64::from(speed);
        let mut seconds = f64::from(seconds_per_tick);
        if trip.segment_offset_m == 0.0 {
            trip.segment = first_real_stretch(&trip.points_m, trip.segment);
        }
        let gap = self.road_queue.gap_ahead(vid, trip);
        let stand_m = f64::from(self.config.road_exit_gap_m);
        // Not off yet and the truck ahead still stands right outside: wait at the gate.
        if trip.driven_m == 0.0 && trip.prior_driven_m == 0.0 && gap.is_some_and(|g| g < stand_m) {
            trip.delay_ticks = 1;
            leg.remaining = leg.remaining.saturating_sub(1).max(1);
            return Some(false);
        }
        trip.at_wreck = false;
        while trip.segment + 1 < trip.points_m.len() {
            let (cap, reach) = self.road_wrecks.limit(vid, trip);
            if reach <= 0.0 {
                trip.at_wreck = true;
                break;
            }
            let start = trip.points_m[trip.segment];
            let end = trip.points_m[trip.segment + 1];
            let length = road_distance(start, end);
            if length <= 1e-3 {
                // Nothing to drive, so nobody ahead can hold it up here.
                trip.pose_m = end;
                trip.segment += 1;
                trip.segment_offset_m = 0.0;
                continue;
            }
            let left = (length - trip.segment_offset_m).max(0.0);
            let free = speed.min(f64::from(trip.caps_mps[trip.segment])).min(cap);
            let velocity = super::road_queue::following_speed(free, gap, stand_m, f64::from(seconds_per_tick));
            if !velocity.is_finite() || velocity <= 0.0 {
                trip.held = true;
                return Some(false);
            }
            let distance = (velocity * seconds).min(left).min(reach);
            trip.segment_offset_m += distance;
            trip.driven_m += distance;
            if distance < left {
                let t = (trip.segment_offset_m / length) as f32;
                trip.pose_m = [start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t];
                seconds -= distance / velocity;
                if distance < reach || seconds <= 1e-6 {
                    break;
                }
                continue;
            }
            seconds = (seconds - left / velocity).max(0.0);
            trip.pose_m = end;
            trip.segment += 1;
            trip.segment_offset_m = 0.0;
        }
        let arrived = trip.segment + 1 >= trip.points_m.len();
        if arrived {
            self.came_way.extend(super::wrecks::trip_way(trip).map(|w| (vid, w.to_array())));
        }
        leg.remaining = if arrived { 0 } else { leg.remaining.saturating_sub(1).max(1) };
        Some(arrived)
    }

    fn rail_path_of(&self, from: SiteId, to: SiteId, travel: &dyn TravelModel) -> crate::economy::logistics::rail_dispatch::RailPath {
        use crate::economy::logistics::rail_dispatch::RailPath;
        travel.rail_path(from, to).cloned().unwrap_or_else(|| RailPath::whole_line(from.0, to.0, 1.0))
    }

    fn rail_trip(&self, vid: VehicleId) -> Option<((SiteId, SiteId), f32, u32, u32)> {
        let v = self.vehicles.get(&vid)?;
        if !v.mode.is_rail() {
            return None;
        }
        let (pair, l) = v.driving()?;
        Some((pair, l.fraction(), l.remaining, l.total))
    }

    /// Length of this train, metres.
    fn train_m(&self, vid: VehicleId) -> f32 {
        match self.vehicles.get(&vid).map(|v| v.mode) {
            Some(VehicleMode::Rail { wagons }) => crate::economy::logistics::rail_dispatch::train_length_m(wagons),
            _ => 0.0,
        }
    }

    /// Record every rail train already on a trip, before anyone moves this tick.
    fn claim_rail_positions(&mut self, travel: &dyn TravelModel) {
        self.rail_board.begin_tick();
        let ids: Vec<VehicleId> = self.vehicles.keys().copied().collect();
        for vid in ids {
            let Some((pair, frac, _, _)) = self.rail_trip(vid) else {
                continue;
            };
            let path = self.rail_path_of(pair.0, pair.1, travel);
            self.rail_board.claim_train(vid, &path, frac * path.length_m(), self.train_m(vid));
        }
    }

    /// The block(s) one tick of travel would enter. `false` holds the train where it is.
    fn rail_may_step(&mut self, vid: VehicleId, travel: &dyn TravelModel) -> bool {
        let Some((pair, frac, remaining, total)) = self.rail_trip(vid) else {
            return true;
        };
        let path = self.rail_path_of(pair.0, pair.1, travel);
        let len = path.length_m().max(1e-3);
        let from_m = frac * len;
        let total = total.max(1);
        let next = 1.0 - (remaining.saturating_sub(1) as f32 / total as f32);
        let to_m = next.clamp(0.0, 1.0) * len;
        if let Some(i) = path.span_at(from_m) {
            if let Err(h) = self.rail_board.check_enter(vid, &path, i) {
                self.rail_board.hold(vid, h);
                return false;
            }
        }
        let start = path.span_at(from_m).map(|i| i as i32).unwrap_or(-1);
        let Some(end) = path.span_at(to_m) else {
            return true;
        };
        for i in (start + 1) as usize..=end {
            if let Err(h) = self.rail_board.check_enter(vid, &path, i) {
                self.rail_board.hold(vid, h);
                return false;
            }
        }
        true
    }

    fn rail_commit_step(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        let Some((pair, frac, remaining, total)) = self.rail_trip(vid) else {
            return;
        };
        let path = self.rail_path_of(pair.0, pair.1, travel);
        let len = path.length_m().max(1e-3);
        let total = total.max(1);
        let next = 1.0 - (remaining.saturating_sub(1) as f32 / total as f32);
        let _ = frac;
        self.rail_board.release(vid);
        self.rail_board.claim_train(vid, &path, next.clamp(0.0, 1.0) * len, self.train_m(vid));
    }

    fn rail_span_clear(&self, vid: VehicleId, pair: (SiteId, SiteId), travel: &dyn TravelModel, span: usize) -> bool {
        let path = self.rail_path_of(pair.0, pair.1, travel);
        self.rail_board.check_enter(vid, &path, span).is_ok()
    }

    /// May this train leave the yard onto the first block?
    fn rail_departure_clear(&mut self, vid: VehicleId, pair: (SiteId, SiteId), travel: &dyn TravelModel) -> bool {
        let path = self.rail_path_of(pair.0, pair.1, travel);
        match self.rail_board.check_enter(vid, &path, 0) {
            Ok(()) => {
                // Take the block before the next train in this tick is considered. The step
                // that follows may not claim until a later iteration, and two departures
                // would otherwise both see an empty board.
                let pos = path.spans.first().map(|s| s.start_m + (s.end_m - s.start_m) * 0.5).unwrap_or(0.5);
                self.rail_board.claim_train(vid, &path, pos, self.train_m(vid));
                true
            }
            Err(h) => {
                self.rail_board.hold(vid, h);
                false
            }
        }
    }

    /// Why a train is held this tick, if the board stopped it.
    #[must_use]
    pub fn rail_hold(&self, vid: VehicleId) -> Option<crate::economy::logistics::rail_dispatch::RailHold> {
        self.rail_board.hold_of(vid)
    }

    /// Transition a vehicle whose current leg reached zero.
    fn finish_leg(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        // On higher ground: it waits there, load and all, until `flood_shelter` lets it go on.
        if self.vehicles.get(&vid).is_some_and(|v| v.shelter_stop().is_some()) {
            return;
        }
        let (load_ticks, unload_ticks) = (self.config.load_ticks, self.config.unload_ticks);
        let (loading_rail, pair) = {
            let v = self.vehicles.get(&vid).expect("caller checked");
            let pair = v.assignment.as_ref().map(|a| (a.source, a.sink));
            (matches!(v.phase, VehiclePhase::Loading(_)) && v.mode.is_rail(), pair)
        };
        if loading_rail {
            if let Some(pair) = pair {
                if !self.rail_departure_clear(vid, pair, travel) {
                    let v = self.vehicles.get_mut(&vid).expect("listed");
                    v.phase = VehiclePhase::Loading(Leg::new(1));
                    v.signal_hold = true;
                    return;
                }
            }
        }
        let v = self.vehicles.get_mut(&vid).expect("caller checked");
        let mode = v.mode;
        let goal = v.called_back_to();
        let drive_goal = mode.drive_goal(v.home);
        if let (Some((from, to)), VehiclePhase::Hauling(l) | VehiclePhase::Returning(l)) = (v.turned_back, &mut v.phase) {
            if to != goal {
                // It only cleared the line for another train: back again, by the signals.
                *l = Leg::new(l.total.max(1));
                v.turned_back = Some((to, from));
                return;
            }
        }
        let called_back = v.turned_back.take().is_some();
        let Some(a) = v.assignment.clone() else {
            if matches!(v.phase, VehiclePhase::Returning(_)) {
                v.stop_trip();
                v.at = if called_back { goal } else { drive_goal };
            }
            v.phase = VehiclePhase::Idle;
            return;
        };
        // A paved yard is quicker at either end of the trip.
        let load_ticks = self.handling_ticks(a.source, mode, load_ticks);
        let unload_ticks = self.handling_ticks(a.sink, mode, unload_ticks);
        let v = self.vehicles.get_mut(&vid).expect("listed");
        match v.phase {
            VehiclePhase::ToPickup(_) => {
                v.stop_trip();
                v.at = a.source;
                v.phase = VehiclePhase::Loading(Leg::new(load_ticks));
            }
            VehiclePhase::Loading(_) => {
                // A loaded train already cleared the first block above, or it is a truck.
                let v = self.vehicles.get_mut(&vid).expect("listed");
                v.signal_hold = false;
                // A way being checked again is waited for, unless the last check found none: roads
                // change all the time, and waiting each of them out held the truck for good.
                if !mode.is_rail() && a.source != a.sink
                    && matches!(travel.road_plan(a.source, a.sink), RoadPlan::Pending { .. })
                    && travel.travel_ticks(a.source, a.sink, v.speed_mps).is_some() {
                    v.phase = VehiclePhase::Loading(Leg::new(1));
                    return;
                }
                // No way to the sink right now (leg planned unreachable, route washed out): stay
                // loading at the source and retry, instead of departing on a one-tick
                // straight-line "teleport" across whatever lies between.
                if mode_travel_ticks(travel, mode, a.source, a.sink, v.speed_mps).is_none() {
                    v.no_route_retries = v.no_route_retries.saturating_add(1);
                    let give_up = if mode.is_rail() { NO_ROUTE_GIVE_UP } else { TRUCK_NO_ROUTE_GIVE_UP };
                    if v.no_route_retries < give_up {
                        v.phase = VehiclePhase::Loading(Leg::new(UNREACHABLE_RETRY_TICKS));
                        return;
                    }
                    // Give up the trip: nothing left the source yet (stock is taken at departure),
                    // so only the reservation and the sink's inbound / order in-flight go back.
                    v.no_route_retries = 0;
                    v.assignment = None;
                    v.phase = VehiclePhase::Idle;
                    let src = self.stock.entry_mut(a.source, &a.cargo);
                    src.reserved_out = src.reserved_out.saturating_sub(a.load);
                    let dst = self.stock.entry_mut(a.sink, &a.cargo);
                    dst.inbound = dst.inbound.saturating_sub(a.load);
                    if let Some(o) = self.orders.get_mut(&a.order) {
                        o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                        o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                    }
                    return;
                }
                v.no_route_retries = 0;
                let mul = if self.weather_haul_mul <= 0.0 {
                    1.0
                } else {
                    self.weather_haul_mul.clamp(0.25, 1.0)
                };
                let speed = v.speed_mps * mul;
                let src = self.stock.entry_mut(a.source, &a.cargo);
                let actual = a.load.min(src.on_hand);
                src.on_hand -= actual;
                src.reserved_out = src.reserved_out.saturating_sub(a.load);
                let short = a.load - actual;
                if short > 0 {
                    let dst = self.stock.entry_mut(a.sink, &a.cargo);
                    dst.inbound = dst.inbound.saturating_sub(short);
                    if let Some(o) = self.orders.get_mut(&a.order) {
                        o.stats.in_flight = o.stats.in_flight.saturating_sub(short);
                    }
                }
                let v = self.vehicles.get_mut(&vid).expect("listed");
                if actual == 0 {
                    v.assignment = None;
                    v.phase = VehiclePhase::Idle;
                    if let Some(o) = self.orders.get_mut(&a.order) {
                        o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                    }
                    return;
                }
                if let Some(asg) = v.assignment.as_mut() {
                    asg.load = actual;
                }
                // Reachability checked just above (same tick, same travel model).
                let t = mode_travel_ticks(travel, mode, a.source, a.sink, speed).unwrap_or(UNREACHABLE_RETRY_TICKS);
                v.phase = VehiclePhase::Hauling(Leg::new(t));
                // A new load is a new cargo identity on this vehicle.
                self.cargo_release_done.remove(&vid);
            }
            VehiclePhase::Hauling(_) => {
                v.stop_trip();
                v.at = a.sink;
                v.phase = VehiclePhase::Unloading(Leg::new(unload_ticks));
            }
            VehiclePhase::Unloading(_) => {
                v.phase = VehiclePhase::Idle;
                v.assignment = None;
                v.at = a.sink;
                let dst = self.stock.entry_mut(a.sink, &a.cargo);
                dst.on_hand = dst.on_hand.saturating_add(a.load);
                dst.inbound = dst.inbound.saturating_sub(a.load);
                if let Some(o) = self.orders.get_mut(&a.order) {
                    o.stats.in_flight = o.stats.in_flight.saturating_sub(a.load);
                    // A load brought back is not a delivery.
                    if a.source != a.sink {
                        o.stats.delivered += a.load;
                        o.stats.trips_done += 1;
                    }
                    o.stats.trips_in_flight = o.stats.trips_in_flight.saturating_sub(1);
                }
            }
            VehiclePhase::Idle | VehiclePhase::Returning(_) => {}
        }
        // Accept geometry at departure before another planner revision or fire hit.
        let _ = self.advance_road_vehicle(vid, travel, false);
    }

    fn advance_demand_adverts(&mut self) {
        let keys: Vec<(SiteId, CargoKind)> = self
            .demands
            .values()
            .map(|d| (d.site, d.cargo.clone()))
            .collect();
        for (site, cargo) in keys {
            let served = self
                .orders
                .values()
                .filter(|o| {
                    o.kind.is_standing()
                        && o.sink == site
                        && o.cargo == cargo
                        && o.status.accepts_trips()
                })
                .count() as u32;
            if let Some(d) = self.demands.get_mut(&(site, cargo)) {
                if served == 0 {
                    d.unmet_ticks = d.unmet_ticks.saturating_add(1);
                } else {
                    d.unmet_ticks = 0;
                }
            }
        }
    }

    fn consume_demands(&mut self) {
        let tpm = u64::from(self.config.ticks_per_minute.max(1));
        let mut newly_starving = Vec::new();
        for d in self.demands.values_mut() {
            let e = self.stock.entries.entry((d.site, d.cargo.clone())).or_default();
            // Plants / construction sites draw their own stock (see `ConsumerKind::drawn_by_order_sim`).
            if d.draw_rate_per_min > 0 && d.consumer.drawn_by_order_sim() {
                d.draw_accum += u64::from(d.draw_rate_per_min);
                let want = d.draw_accum / tpm;
                d.draw_accum %= tpm;
                if want > 0 {
                    let avail = u64::from(e.available());
                    let take = want.min(avail);
                    e.on_hand -= take as u32;
                    d.consumed_total += take;
                    d.shortfall_total += want - take;
                }
            }
            let prev = d.health;
            d.health = if d.draw_rate_per_min > 0 && e.on_hand == 0 {
                DemandHealth::Starving
            } else if e.projected() < d.reorder_point {
                DemandHealth::Low
            } else {
                DemandHealth::Satisfied
            };
            if d.health == DemandHealth::Starving {
                d.starved_ticks += 1;
                if prev != DemandHealth::Starving {
                    newly_starving.push((d.site, d.cargo.clone()));
                }
            }
        }
        for (site, cargo) in newly_starving {
            self.push_event(None, OrderEventKind::DemandStarving { site, cargo });
        }
    }

    fn close_finished_orders(&mut self) {
        let tick = self.tick;
        let mut done = Vec::new();
        for o in self.orders.values_mut() {
            if o.status.is_terminal() || o.stats.trips_in_flight > 0 {
                continue;
            }
            if o.status == OrderStatus::Cancelling {
                o.status = OrderStatus::Cancelled;
                o.finished_tick = Some(tick);
                done.push((o.id, OrderEventKind::Cancelled));
            } else if let OrderKind::OneOffRun { quantity } = o.kind {
                if o.stats.delivered >= quantity {
                    o.status = OrderStatus::Completed;
                    o.finished_tick = Some(tick);
                    done.push((o.id, OrderEventKind::Completed));
                }
            }
        }
        for (id, kind) in done {
            self.push_event(Some(id), kind);
        }
    }

    /// Units this order still wants assigned right now (0 = nothing to do).
    fn need(&mut self, id: OrderId) -> Result<u32, WaitReason> {
        let o = &self.orders[&id];
        if self.hostile_order(o) {
            return Err(WaitReason::HostileSite);
        }
        match o.kind {
            OrderKind::OneOffRun { .. } => Ok(o.run_remaining()),
            OrderKind::StandingLine => {
                let Some(d) = self.demands.get(&(o.sink, o.cargo.clone())) else {
                    return Err(WaitReason::NoDemand);
                };
                let projected = self.stock.get(o.sink, &o.cargo).projected();
                let (target, reorder) = (d.buffer_target, d.reorder_point);
                let o = self.orders.get_mut(&id).expect("listed");
                if !o.refilling && projected < reorder.max(1) {
                    o.refilling = true;
                }
                if o.refilling {
                    let deficit = target.saturating_sub(projected);
                    if deficit == 0 {
                        o.refilling = false;
                    }
                    Ok(deficit)
                } else {
                    Ok(0)
                }
            }
        }
    }

    /// Batching: a truck leaves with less than its capacity only when that is worth a trip.
    ///
    /// - Deficit smaller than a truck (`need < capacity`): a one-off run's last trip goes; a
    ///   standing line tops up only once the sink is short (projected below its reorder point, or
    ///   starving). Otherwise the line waits until a full truck's worth is missing, instead of
    ///   sending a truck per unit of draw.
    /// - Source holds less than the load (`available < min(capacity, need)`): wait for the source to
    ///   fill the truck, unless the sink is short and drawing (or the order is a one-off run) and no
    ///   other truck of this order is already on the way. At most one part-load per order is in
    ///   flight, so a trickling source never ties up the fleet one unit at a time.
    fn load_worth_a_trip(&self, id: OrderId, capacity: u32, need: u32, available: u32, held: u32) -> bool {
        let full = capacity.min(need);
        let need_limited = need < capacity;
        let source_limited = available < full;
        if !need_limited && !source_limited {
            return true;
        }
        let o = &self.orders[&id];
        match o.kind {
            OrderKind::OneOffRun { .. } => !source_limited || held == 0,
            OrderKind::StandingLine => {
                let Some(d) = self.demands.get(&(o.sink, o.cargo.clone())) else {
                    return false;
                };
                let projected = self.stock.get(o.sink, &o.cargo).projected();
                let short = d.health == DemandHealth::Starving || projected < d.reorder_point;
                if source_limited {
                    short && d.draw_rate_per_min > 0 && held == 0
                } else {
                    short
                }
            }
        }
    }

    /// Priority weight before aging: a standing line serves its sink's demand at least at the
    /// priority the sink declared (fronts publish High), so lines made before a demand's priority
    /// rose, or by hand at Normal, do not leave a front behind construction.
    fn base_weight(&self, o: &Order) -> u32 {
        match (o.kind, self.demands.get(&(o.sink, o.cargo.clone()))) {
            (OrderKind::StandingLine, Some(d)) => o.priority.weight().max(d.priority.weight()),
            _ => o.priority.weight(),
        }
    }

    fn effective_weight(&self, o: &Order) -> u32 {
        let aging = (o.waiting_ticks / self.config.aging_interval_ticks.max(1))
            .min(self.config.aging_cap);
        let starving = self
            .demands
            .get(&(o.sink, o.cargo.clone()))
            .is_some_and(|d| d.health == DemandHealth::Starving);
        self.base_weight(o) + aging + if starving { self.config.starving_bonus } else { 0 }
    }

    /// Player delivery priority of `site` (1..=15).
    #[must_use]
    pub fn site_priority(&self, site: SiteId) -> u8 {
        self.site_priority.get(&site).copied().unwrap_or(SITE_PRIORITY_DEFAULT)
    }

    /// Fleet share of an order: its sink's priority curve. Orders are served weighted-fair on
    /// this share (see [`Self::allocate`]), so trucks spread over every order that wants one, with
    /// more going to higher sites; order weight (priority, aging, starving) breaks ties.
    fn order_share(&self, o: &Order) -> u64 {
        u64::from(site_priority_share(self.site_priority(o.sink)))
    }

    /// Cargo classes per owner that the truck reserve guards: those of `High`+ orders whose sink
    /// is short (demand Low / Starving), or that have no demand (one-off runs).
    fn reserve_guarded_classes(&self) -> BTreeMap<OwnerId, BTreeSet<CargoClass>> {
        let mut out: BTreeMap<OwnerId, BTreeSet<CargoClass>> = BTreeMap::new();
        if self.config.priority_reserve_vehicles == 0 {
            return out;
        }
        for o in self.orders.values().filter(|o| o.status.accepts_trips() && !self.hostile_order(o)) {
            if self.base_weight(o) < Priority::High.weight() {
                continue;
            }
            let short = self
                .demands
                .get(&(o.sink, o.cargo.clone()))
                .is_none_or(|d| d.health != DemandHealth::Satisfied);
            if short {
                out.entry(o.owner).or_default().insert(o.cargo.class());
            }
        }
        out
    }

    /// Would taking `vid` for a below-`High` order eat into the owner's reserve?
    fn breaks_reserve(
        &self,
        pool: &FreePool,
        guarded: &BTreeMap<OwnerId, BTreeSet<CargoClass>>,
        owner: OwnerId,
        vid: VehicleId,
    ) -> bool {
        let Some(classes) = guarded.get(&owner) else {
            return false;
        };
        let serves = |id: &VehicleId| classes.iter().any(|&c| self.vehicles[id].class_mask.accepts(c));
        if !serves(&vid) {
            return false;
        }
        let free = pool
            .get(&owner)
            .map_or(0, |sites| sites.values().flatten().filter(|id| serves(id)).count());
        free <= self.config.priority_reserve_vehicles as usize
    }

    /// Free vehicles by owner → current site → ids (ascending), plus every `(owner, class)`
    /// any vehicle of the owner can carry (free or busy) for wait reasons.
    fn free_pool(&self) -> (FreePool, BTreeSet<(OwnerId, CargoClass)>) {
        let mut pool: FreePool = BTreeMap::new();
        let mut compatible = BTreeSet::new();
        for v in self.vehicles.values() {
            for class in CargoClass::ALL {
                if v.class_mask.accepts(class) {
                    compatible.insert((v.owner, class));
                }
            }
            if v.is_free() && !v.boxed_in() && !self.truck_out_of_service(v.id) {
                pool.entry(v.owner)
                    .or_default()
                    .entry(v.at)
                    .or_default()
                    .push(v.id);
            }
        }
        // Trucks still to arrive count too: an order they can carry waits, it is not hopeless.
        for w in self.waiting_fleets.values().flatten() {
            compatible.extend(CargoClass::ALL.into_iter().filter(|c| w.class_mask.accepts(*c)).map(|c| (w.owner, c)));
        }
        (pool, compatible)
    }

    /// Does the owner have a free truck for `class`, wherever it stands?
    fn has_free_truck(&self, pool: &FreePool, owner: OwnerId, class: CargoClass) -> bool {
        pool.get(&owner).is_some_and(|sites| {
            sites.values().flatten().any(|id| {
                let v = &self.vehicles[id];
                !v.mode.is_rail() && v.class_mask.accepts(class)
            })
        })
    }

    /// Free vehicle for `owner` carrying `class` from `source` to `sink`.
    ///
    /// Trucks: per site the lowest compatible id stands in; sites compete on `(deadhead, id)`.
    /// Trains (RD-7) only run where rail joins the deadhead and the trip; the best train is taken
    /// when its time per unit (deadhead + trip, over its capacity) beats the best truck's.
    /// Cost is O(sites holding free vehicles), not O(fleet).
    fn pick_from_pool(
        &self,
        pool: &FreePool,
        owner: OwnerId,
        class: CargoClass,
        (source, sink): (SiteId, SiteId),
        travel: &dyn TravelModel,
    ) -> Option<(SiteId, VehicleId, u32)> {
        let mut best: Option<(u32, VehicleId, SiteId)> = None;
        let mut best_rail: Option<(u64, VehicleId, SiteId, u32)> = None;
        for (&at, ids) in pool.get(&owner)? {
            if let Some(&vid) = ids
                .iter()
                .find(|id| !self.vehicles[id].mode.is_rail() && self.vehicles[id].class_mask.accepts(class))
            {
                if let Some(dead) = travel.travel_ticks(at, source, self.vehicles[&vid].speed_mps) {
                    if best.is_none_or(|(bd, bid, _)| (dead, vid) < (bd, bid)) {
                        best = Some((dead, vid, at));
                    }
                }
            }
            for &vid in ids.iter().filter(|id| self.vehicles[id].mode.is_rail() && self.vehicles[id].class_mask.accepts(class)) {
                let v = &self.vehicles[&vid];
                let (Some(dead), Some(trip)) = (
                    travel.rail_travel_ticks(at, source, v.speed_mps),
                    travel.rail_travel_ticks(source, sink, v.speed_mps),
                ) else {
                    continue;
                };
                if dead > 0 && !self.rail_span_clear(vid, (at, source), travel, 0) {
                    continue;
                }
                let per_unit = (u64::from(dead) + u64::from(trip)) * 1000 / u64::from(v.capacity_units.max(1));
                if best_rail.is_none_or(|(bp, bid, _, _)| (per_unit, vid) < (bp, bid)) {
                    best_rail = Some((per_unit, vid, at, dead));
                }
            }
        }
        let road_per_unit = best.and_then(|(dead, vid, _)| {
            let v = &self.vehicles[&vid];
            let trip = travel.travel_ticks(source, sink, v.speed_mps)?;
            Some((u64::from(dead) + u64::from(trip)) * 1000 / u64::from(v.capacity_units.max(1)))
        });
        match (best_rail, road_per_unit) {
            (Some((rail_pu, vid, at, dead)), road) if road.is_none_or(|r| rail_pu < r) => Some((at, vid, dead)),
            _ => best.map(|(dead, vid, at)| (at, vid, dead)),
        }
    }

    fn allocate(&mut self, travel: &dyn TravelModel) {
        self.pickup_cut.clear();
        // Deterministic service order: weight desc, then id asc.
        let mut ranked: Vec<(u32, OrderId)> = self
            .orders
            .values()
            .filter(|o| o.status.accepts_trips())
            .map(|o| (self.effective_weight(o), o.id))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let order_ids: Vec<OrderId> = ranked.into_iter().map(|(_, id)| id).collect();

        let mut served: BTreeSet<OrderId> = BTreeSet::new();
        let mut reason: BTreeMap<OrderId, Option<WaitReason>> = BTreeMap::new();
        let mut held: BTreeMap<OrderId, u32> = BTreeMap::new();
        for v in self.vehicles.values() {
            if let Some(a) = &v.assignment {
                *held.entry(a.order).or_default() += 1;
            }
        }
        let (mut pool, compatible) = self.free_pool();
        let mut free_count: usize = pool.values().flat_map(|sites| sites.values()).map(Vec::len).sum();
        let guarded = self.reserve_guarded_classes();

        // Equal site priorities: round-robin, one vehicle per order per round in rank order (as
        // before priorities). Mixed priorities: weighted-fair on vehicles sent recently,
        // `(recent + 1) / share` (ties: rank), so a higher site draws more of the fleet, never all
        // of it, and trucks freeing one per tick still split by the curve. The memory counts
        // sends, not vehicles on the road, and decays per send, so long hauls are not punished.
        // Within a tick vehicles and stock only get consumed, so an order that could not be
        // served drops out of the tick.
        let share: BTreeMap<OrderId, u64> = order_ids
            .iter()
            .map(|id| (*id, self.order_share(&self.orders[id]).max(1)))
            .collect();
        let mixed = share.values().any(|v| Some(v) != share.values().next());
        self.recent_sends.retain(|id, v| share.contains_key(id) && *v > 0);
        let mut sent_now: BTreeMap<OrderId, u64> = BTreeMap::new();
        let mut pending = AllocationCandidates::new(&order_ids, &share, &self.recent_sends, mixed);
        while let Some((rank, id)) = pending.pop(free_count != 0, mixed, &share, &self.recent_sends, &sent_now) {
            {
                let need = match self.need(id) {
                    Ok(n) => n,
                    Err(r) => {
                        reason.insert(id, Some(r));
                        continue;
                    }
                };
                if need == 0 {
                    reason.entry(id).or_insert(None);
                    continue;
                }
                let (owner, source, sink, cap_limit) = {
                    let o = &self.orders[&id];
                    (o.owner, o.source, o.sink, o.vehicle_cap)
                };
                let cargo = self.orders[&id].cargo.clone();
                if cap_limit.is_some_and(|cap| held.get(&id).copied().unwrap_or(0) >= cap) {
                    reason.insert(id, Some(WaitReason::VehicleCap));
                    continue;
                }
                if travel.travel_ticks(source, sink, 1.0).is_none() && travel.rail_travel_ticks(source, sink, 1.0).is_none() {
                    reason.insert(id, Some(WaitReason::Unreachable));
                    continue;
                }
                let available = self.stock.get(source, &cargo).available();
                if available == 0 {
                    reason.insert(id, Some(WaitReason::SourceEmpty));
                    continue;
                }
                let class = cargo.class();
                let Some((at, vid, deadhead)) =
                    self.pick_from_pool(&pool, owner, class, (source, sink), travel)
                else {
                    let cut = self.has_free_truck(&pool, owner, class);
                    // A trip only rail can make is no case for a new truck.
                    if cut && travel.travel_ticks(source, sink, 1.0).is_some() {
                        self.pickup_cut.insert(id);
                    }
                    reason.insert(
                        id,
                        Some(if cut {
                            // Trucks are free, but the road to the pickup is cut for all of them.
                            WaitReason::Unreachable
                        } else if compatible.contains(&(owner, class)) {
                            WaitReason::NoVehicles
                        } else {
                            WaitReason::NoCompatibleVehicle
                        }),
                    );
                    continue;
                };
                if self.base_weight(&self.orders[&id]) < Priority::High.weight()
                    && self.breaks_reserve(&pool, &guarded, owner, vid)
                {
                    // Counts as "no free vehicles" so fleet growth still buys trucks for it.
                    reason.insert(id, Some(WaitReason::NoVehicles));
                    continue;
                }
                let base_cap = self.vehicles[&vid].capacity_units;
                let capacity = self.effective_capacity_units(owner, base_cap);
                let held_now = held.get(&id).copied().unwrap_or(0);
                if !self.load_worth_a_trip(id, capacity, need, available, held_now) {
                    reason.insert(id, Some(WaitReason::FillingLoad));
                    continue;
                }
                if let Some(sites) = pool.get_mut(&owner) {
                    if let Some(ids) = sites.get_mut(&at) {
                        let before = ids.len();
                        ids.retain(|v| *v != vid);
                        free_count -= before - ids.len();
                        if ids.is_empty() {
                            sites.remove(&at);
                        }
                    }
                }
                let load = capacity.min(need).min(available);
                self.stock.entry_mut(source, &cargo).reserved_out += load;
                self.stock.entry_mut(sink, &cargo).inbound += load;
                let v = self.vehicles.get_mut(&vid).expect("picked");
                v.assignment = Some(Assignment {
                    order: id,
                    source,
                    sink,
                    cargo,
                    load,
                });
                v.phase = VehiclePhase::ToPickup(Leg::new(deadhead));
                // On its way home: it turns off to the job from where it is now.
                v.stop_trip();
                let _ = self.advance_road_vehicle(vid, travel, false);
                let om = self.orders.get_mut(&id).expect("listed");
                om.stats.in_flight += load;
                om.stats.trips_in_flight += 1;
                *held.entry(id).or_default() += 1;
                served.insert(id);
                reason.insert(id, None);
                *sent_now.entry(id).or_default() += 1;
                if mixed {
                    for v in self.recent_sends.values_mut() {
                        *v = *v * 15 / 16;
                    }
                    *self.recent_sends.entry(id).or_default() += ALLOCATION_SEND;
                }
                pending.requeue(rank, id);
            }
        }

        // Status + aging.
        for &id in &order_ids {
            let o = self.orders.get_mut(&id).expect("listed");
            let r = reason.get(&id).copied().flatten();
            if served.contains(&id) {
                o.waiting_ticks = 0;
            }
            o.status = match r {
                // Shown even while loads are still coming home.
                Some(WaitReason::HostileSite) => OrderStatus::Waiting(WaitReason::HostileSite),
                Some(r) if o.stats.trips_in_flight == 0 => {
                    if r != WaitReason::NoDemand {
                        o.waiting_ticks = o.waiting_ticks.saturating_add(1);
                    }
                    OrderStatus::Waiting(r)
                }
                Some(_) => {
                    o.waiting_ticks = o.waiting_ticks.saturating_add(1);
                    OrderStatus::Active
                }
                None if o.stats.trips_in_flight > 0 => OrderStatus::Active,
                None => match o.kind {
                    OrderKind::StandingLine => OrderStatus::Idle,
                    // Run with zero need and nothing in flight closes next tick.
                    OrderKind::OneOffRun { .. } => OrderStatus::Active,
                },
            };
        }
    }

    fn prune_finished(&mut self) {
        let keep = self.config.keep_finished_ticks;
        let now = self.tick;
        self.orders.retain(|_, o| match o.finished_tick {
            Some(t) => now.saturating_sub(t) < keep,
            None => true,
        });
    }

    // ── queries ─────────────────────────────────────────────────────────────────

    /// Rewrite legacy lowercase construction cargo tags (stock, demands, orders, trips) to the
    /// catalog spelling. Idempotent; merges stock if both spellings exist.
    pub fn migrate_legacy_cargo_tags(&mut self) {
        let old = std::mem::take(&mut self.stock.entries);
        for ((site, cargo), e) in old {
            let cargo = cargo.legacy_catalog_spelling().unwrap_or(cargo);
            let slot = self.stock.entries.entry((site, cargo)).or_default();
            slot.on_hand = slot.on_hand.saturating_add(e.on_hand);
            slot.reserved_out = slot.reserved_out.saturating_add(e.reserved_out);
            slot.inbound = slot.inbound.saturating_add(e.inbound);
        }
        let old = std::mem::take(&mut self.demands);
        for ((site, cargo), mut d) in old {
            let cargo = cargo.legacy_catalog_spelling().unwrap_or(cargo);
            d.cargo = cargo.clone();
            self.demands.insert((site, cargo), d);
        }
        for o in self.orders.values_mut() {
            if let Some(c) = o.cargo.legacy_catalog_spelling() {
                o.cargo = c;
            }
        }
        for a in self.vehicles.values_mut().filter_map(|v| v.assignment.as_mut()) {
            if let Some(c) = a.cargo.legacy_catalog_spelling() {
                a.cargo = c;
            }
        }
    }

    /// Display estimate of total trips for a one-off run (done + in flight + still needed).
    #[must_use]
    pub fn planned_trips(&self, o: &Order) -> u32 {
        let base = o.stats.trips_done + o.stats.trips_in_flight;
        let remaining = o.run_remaining();
        if remaining == 0 {
            return base;
        }
        let class = o.cargo.class();
        let typical = self
            .vehicles
            .values()
            .filter(|v| v.owner == o.owner && v.class_mask.accepts(class))
            .map(|v| v.capacity_units)
            .max()
            .unwrap_or(0);
        if typical == 0 {
            return base;
        }
        base + remaining.div_ceil(typical)
    }

    #[must_use]
    pub fn vehicles_on(&self, id: OrderId) -> u32 {
        self.vehicles
            .values()
            .filter(|v| v.assignment.as_ref().is_some_and(|a| a.order == id))
            .count() as u32
    }
}
