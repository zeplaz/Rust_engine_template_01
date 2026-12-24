//! Truck track dump series (debug only, counts no verdicts): where each road truck is drawn, how
//! far its order-sim leg has got, and what the card would say, sampled over sim ticks, so a truck
//! that stands still while it "has a speed" can be charted (`tools/sim_review/chart_trucks.py`).
//! Presentation domain only: reads truck proxies and the order sim, writes its own series.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::ai::faction::truck_yard::ai_extend_yard_for_waiting_trucks_system;
use crate::construction::site_staging::{
    ai_extend_full_yards_system, lay_lot_plans_system, site_bays, DepotYard, LotPlan, LotPlanQueue, TruckLot,
};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::plugin::LogisticsOrderSimRes;
use crate::economy::logistics::orders::model::{Vehicle, VehiclePhase};
use crate::economy::logistics::orders::suffix::SuffixFailure;
use crate::economy::logistics::orders::{FactionSlot, LogisticsOrderSim, LogisticsSiteRegistry};
use crate::entities::components::Waypoints;
use crate::presentation::{InDepotShed, TruckPresentation};
use crate::systems::navigation::{polyline_length, TruckMotionLeg};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim steps between samples.
const SAMPLE_EVERY_STEPS: u64 = 2;
/// Samples kept per truck (oldest dropped).
const SAMPLES_KEPT: usize = 5_000;
/// Trucks tracked (lowest vehicle ids).
const TRUCKS_TRACKED: usize = 32;

/// Per-truck samples: `[tick, x_tiles, z_tiles, draw_f, order_f, leg_total, route_m, version, phase]`.
#[derive(Resource, Debug, Default)]
pub struct TruckTrackDumpSeries {
    last_tick: Option<u64>,
    by_vehicle: BTreeMap<u32, VecDeque<Value>>,
}

fn sample_truck_track(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    trucks: Query<(&TruckPresentation, &Transform, &Waypoints, &TruckMotionLeg)>,
    mut s: ResMut<TruckTrackDumpSeries>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let (Some(clock), Some(sim)) = (clock, sim) else {
        return;
    };
    let tick = clock.steps;
    if s.last_tick.is_some_and(|t| tick < t + SAMPLE_EVERY_STEPS) {
        return;
    }
    s.last_tick = Some(tick);
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut rows: Vec<_> = trucks.iter().filter(|(p, ..)| p.wagons == 0).collect();
    rows.sort_by_key(|(p, ..)| p.vehicle_id.0);
    for (p, tf, wp, leg) in rows.into_iter().take(TRUCKS_TRACKED) {
        let Some(v) = sim.sim.vehicles.get(&p.vehicle_id) else {
            continue;
        };
        let (order_f, total) = match &v.phase {
            VehiclePhase::ToPickup(l) | VehiclePhase::Hauling(l) | VehiclePhase::Returning(l) => (l.fraction(), l.total),
            VehiclePhase::Loading(l) | VehiclePhase::Unloading(l) => (l.fraction(), l.total),
            VehiclePhase::Idle => (0.0, 0),
        };
        let q = s.by_vehicle.entry(p.vehicle_id.0).or_default();
        let row = json!([
            tick,
            tf.translation.x / tm,
            tf.translation.y / tm,
            leg.draw_fraction,
            order_f,
            total,
            polyline_length(&wp.points),
            leg.route_version,
            v.phase.label(),
        ]);
        // A parked truck keeps the first and the latest sample of its stay.
        let parked = |r: &Value| r[8] == "idle" && (1..=2usize).all(|c| r[c] == row[c]);
        if row[8] == "idle" && q.len() >= 2 && q.range(q.len() - 2..).all(parked) {
            q.pop_back();
        } else if q.len() >= SAMPLES_KEPT {
            q.pop_front();
        }
        q.push_back(row);
    }
}

/// Writes the `truck_track` section.
pub fn dump_truck_track_section(arm: Res<SimDumpArm>, s: Res<TruckTrackDumpSeries>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "truck_track",
        json!({
            "columns": ["tick", "x_tiles", "z_tiles", "draw_f", "order_f", "leg_total_ticks", "route_m", "route_version", "phase"],
            "sample_every_steps": SAMPLE_EVERY_STEPS,
            "trucks": s.by_vehicle.iter().map(|(id, q)| (id.to_string(), Value::Array(q.iter().cloned().collect()))).collect::<serde_json::Map<_, _>>(),
        }),
    );
}

/// Writes the `truck_stuck` section: the stuck-truck watchdog's ladder counts and recent rungs, and
/// every truck held by its road trip with the reason and the stretch it stands on.
pub fn dump_truck_stuck_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::economy::logistics::orders::stuck_watchdog::TruckStuckBook>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(book) = book else {
        return;
    };
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let held: Vec<Value> = sim.iter().flat_map(|s| s.sim.vehicles.values()).filter_map(|v| {
        let trip = v.road_trip.as_ref().filter(|t| t.is_held())?;
        let p = trip.confirmed_pose_m();
        Some(json!({
            "id": v.id.0, "from": trip.pair().0.0, "to": trip.pair().1.0, "tile": [p[0] / tm, p[1] / tm],
            "reason": trip.hold_reason.map_or("waiting for a route", |r| r.label()),
            "span": trip.provenance.get(trip.segment).map(|s| format!("{s:?}")),
        }))
    }).collect();
    dump.put_value(
        "truck_stuck",
        json!({
            "watching": book.tracks.len(),
            "replans": book.replans,
            "reseats": book.reseats,
            "recalls": book.recalls,
            "reseat_failed": book.reseat_failed,
            "held": held,
            "events": book.events.iter().map(|(t, v, r)| json!([t, v.0, r.label()])).collect::<Vec<_>>(),
        }),
    );
}

/// Sim steps between road-activity samples at the start of a run.
const ACTIVITY_EVERY_STEPS: u64 = 30;
/// Activity rows kept; when full every other row is dropped and the stride doubles.
const ACTIVITY_ROWS: usize = 1_024;
/// Sim steps between yard occupancy samples.
const YARD_EVERY_STEPS: u64 = 10;
/// AI lot requests kept (oldest dropped).
const LOT_REQUESTS_KEPT: usize = 256;

/// Road trucks over the whole run:
/// `[tick, trucks, driving, held, loading_or_unloading, idle, hidden_in_shed]`.
#[derive(Resource, Debug, Default)]
pub struct TruckActivitySeries {
    last_tick: Option<u64>,
    stride: u64,
    rows: Vec<[u64; 7]>,
}

impl TruckActivitySeries {
    fn due(&self, tick: u64) -> bool {
        self.last_tick.is_none_or(|t| tick >= t + self.stride.max(ACTIVITY_EVERY_STEPS))
    }

    fn push(&mut self, row: [u64; 7]) {
        self.last_tick = Some(row[0]);
        if self.rows.len() >= ACTIVITY_ROWS {
            let mut i = 0;
            self.rows.retain(|_| {
                i += 1;
                i % 2 == 1
            });
            self.stride = self.stride.max(ACTIVITY_EVERY_STEPS) * 2;
        }
        self.rows.push(row);
    }
}

fn sample_truck_activity(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    hidden: Query<&TruckPresentation, With<InDepotShed>>,
    mut s: ResMut<TruckActivitySeries>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let (Some(clock), Some(sim)) = (clock, sim) else {
        return;
    };
    if !s.due(clock.steps) {
        return;
    }
    let mut row = [clock.steps, 0, 0, 0, 0, 0, 0];
    for v in sim.sim.vehicles.values().filter(|v| !v.mode.is_rail()) {
        row[1] += 1;
        let trip = v.road_trip.as_ref();
        if trip.is_some_and(|t| t.is_held()) {
            row[3] += 1;
            continue;
        }
        match v.phase {
            VehiclePhase::Loading(_) | VehiclePhase::Unloading(_) => row[4] += 1,
            VehiclePhase::Idle => row[5] += 1,
            // Queued to pull out is neither driving nor in another column.
            _ if trip.is_some_and(|t| t.waiting_to_pull_out()) => {}
            _ => row[2] += 1,
        }
    }
    row[6] = hidden.iter().filter(|p| p.wagons == 0).count() as u64;
    s.push(row);
}

/// Writes the `truck_activity` section.
pub fn dump_truck_activity_section(arm: Res<SimDumpArm>, s: Res<TruckActivitySeries>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "truck_activity",
        json!({
            "columns": ["tick", "trucks", "driving", "held", "loading_or_unloading", "idle", "hidden_in_shed"],
            "sample_every_steps": s.stride.max(ACTIVITY_EVERY_STEPS),
            "rows": s.rows,
        }),
    );
}

/// Trucks at one depot yard: in a bay (lots touching it included) and hidden in the shed.
#[derive(Debug, Default)]
struct YardOccupancy {
    row: [f32; 4],
    owner: u8,
    bays: usize,
    parked: u32,
    hidden: u32,
    /// Trucks still waiting for a bay here.
    waiting: u32,
    parked_max: u32,
    hidden_max: u32,
}

#[derive(Resource, Debug, Default)]
pub struct YardOccupancyBook {
    last_tick: Option<u64>,
    by_yard: BTreeMap<u64, YardOccupancy>,
}

/// Whether a truck drawn at `pos` (tile units) stands in one of `bays`.
fn in_bay(pos: Vec2, bays: &[Vec2]) -> bool {
    bays.iter().any(|b| b.distance(pos) < 0.05)
}

fn sample_yard_occupancy(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    yards: Query<(&DepotYard, Option<&FactionSlot>), Without<TruckLot>>,
    lots: Query<&DepotYard, With<TruckLot>>,
    trucks: Query<(&TruckPresentation, &Transform, Has<InDepotShed>)>,
    mut book: ResMut<YardOccupancyBook>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let (Some(clock), Some(sim), Some(registry)) = (clock, sim, registry) else {
        return;
    };
    if book.last_tick.is_some_and(|t| clock.steps < t + YARD_EVERY_STEPS) {
        return;
    }
    book.last_tick = Some(clock.steps);
    for y in book.by_yard.values_mut() {
        (y.parked, y.hidden, y.waiting) = (0, 0, 0);
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut bays: BTreeMap<u64, Vec<Vec2>> = BTreeMap::new();
    for (site, entity) in &registry.entity_of {
        let Ok((yard, slot)) = yards.get(*entity) else {
            continue;
        };
        let all = site_bays(yard, lots.iter());
        let y = book.by_yard.entry(entity.to_bits()).or_default();
        y.row = [yard.lo.x, yard.lo.y, yard.hi.x, yard.hi.y];
        y.owner = slot.map_or(0, |s| s.0);
        y.bays = all.len();
        y.waiting = sim.sim.trucks_waiting_at(*site);
        bays.insert(entity.to_bits(), all);
    }
    for (p, tf, in_shed) in &trucks {
        let Some(key) = sim
            .sim
            .vehicles
            .get(&p.vehicle_id)
            .and_then(|v| registry.entity_of.get(&v.at))
            .map(|e| e.to_bits())
        else {
            continue;
        };
        let (Some(all), Some(y)) = (bays.get(&key), book.by_yard.get_mut(&key)) else {
            continue;
        };
        if in_shed {
            y.hidden += 1;
        } else if in_bay(tf.translation.truncate() / tm, all) {
            y.parked += 1;
        }
    }
    for y in book.by_yard.values_mut() {
        y.parked_max = y.parked_max.max(y.parked);
        y.hidden_max = y.hidden_max.max(y.hidden);
    }
}

/// Writes the `yard_occupancy` section (TY-4).
pub fn dump_yard_occupancy_section(arm: Res<SimDumpArm>, book: Res<YardOccupancyBook>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "yard_occupancy",
        json!(book
            .by_yard
            .values()
            .map(|y| json!({
                "lo": [y.row[0], y.row[1]], "hi": [y.row[2], y.row[3]], "owner": y.owner, "bays": y.bays,
                "parked": y.parked, "hidden": y.hidden, "waiting": y.waiting, "parked_max": y.parked_max, "hidden_max": y.hidden_max,
            }))
            .collect::<Vec<_>>()),
    );
}

/// Why a road truck stands, in the order sim's own words; `None` while it is not standing. An
/// order's reason is published per order, so an idle truck gets one only when every open order it
/// could carry reads the same.
fn standing_reason(sim: &LogisticsOrderSim, v: &Vehicle) -> Option<String> {
    if let Some(damage) = sim.truck_damage.get(&v.id).filter(|d| d.stopped()) {
        return Some(damage.label().into());
    }
    if let Some(trip) = v.road_trip.as_ref().filter(|t| t.is_held()) {
        return Some(format!("held: {}", trip.hold_reason.map_or("waiting for a route", |r| r.label())));
    }
    if v.unknown_legacy_held {
        return Some(format!("held: {}", SuffixFailure::UnknownProvenance.label()));
    }
    if !matches!(v.phase, VehiclePhase::Idle) {
        return None;
    }
    let mut open = sim.orders.values().filter(|o| o.owner == v.owner && o.status.accepts_trips()).peekable();
    if open.peek().is_none() {
        return Some("no open order".into());
    }
    let labels: BTreeSet<String> =
        open.filter(|o| v.class_mask.accepts(o.cargo.class())).map(|o| o.status.label()).collect();
    Some(match labels.len() {
        0 => "cargo class does not fit".into(),
        1 => labels.into_iter().collect(),
        _ => "open orders disagree".into(),
    })
}

/// One faction's road trucks now.
#[derive(Debug, Default)]
struct FactionStanding {
    trucks: u32,
    waiting_for_bay: u32,
    standing: BTreeMap<String, u32>,
    open_orders: BTreeMap<String, u32>,
}

fn faction_standing(sim: &LogisticsOrderSim) -> BTreeMap<u8, FactionStanding> {
    let mut out: BTreeMap<u8, FactionStanding> = BTreeMap::new();
    for v in sim.vehicles.values().filter(|v| !v.mode.is_rail()) {
        let f = out.entry(v.owner.0).or_default();
        f.trucks += 1;
        if let Some(reason) = standing_reason(sim, v) {
            *f.standing.entry(reason).or_default() += 1;
        }
    }
    for w in sim.waiting_fleets.values().flatten() {
        out.entry(w.owner.0).or_default().waiting_for_bay += w.count;
    }
    for o in sim.orders.values().filter(|o| o.status.accepts_trips()) {
        if let Some(f) = out.get_mut(&o.owner.0) {
            *f.open_orders.entry(o.status.label()).or_default() += 1;
        }
    }
    out
}

/// Writes the `truck_standing` section (TY-4): per faction, why its trucks stand now.
pub fn dump_truck_standing_section(arm: Res<SimDumpArm>, sim: Option<Res<LogisticsOrderSimRes>>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    let Some(sim) = sim else {
        return;
    };
    dump.put_value(
        "truck_standing",
        Value::Object(
            faction_standing(&sim.sim)
                .into_iter()
                .map(|(slot, f)| {
                    let row = json!({
                        "trucks": f.trucks, "waiting_for_bay": f.waiting_for_bay,
                        "standing": f.standing, "open_orders": f.open_orders,
                    });
                    (slot.to_string(), row)
                })
                .collect(),
        ),
    );
}

/// Yard extensions the AI asked for (TY-4), read off the plan queue before its owner drains it.
#[derive(Resource, Debug, Default)]
pub struct AiLotRequestLog {
    total: u64,
    /// `(sim step, plan)`.
    recent: VecDeque<(u64, LotPlan)>,
}

fn sample_ai_lot_requests(
    clock: Option<Res<SimStepClock>>,
    queue: Option<Res<LotPlanQueue>>,
    mut log: ResMut<AiLotRequestLog>,
    mut waiting: Local<Vec<LotPlan>>,
) {
    let (Some(clock), Some(queue)) = (clock, queue) else {
        return;
    };
    // Slot 0 is the player, who paints their own lots. A plan still queued is counted once.
    for plan in queue.pending.iter().filter(|p| p.owner_slot != 0 && !waiting.contains(p)) {
        log.total += 1;
        if log.recent.len() >= LOT_REQUESTS_KEPT {
            log.recent.pop_front();
        }
        log.recent.push_back((clock.steps, *plan));
    }
    waiting.clone_from(&queue.pending);
}

/// Writes the `ai_lot_requests` section.
pub fn dump_ai_lot_requests_section(arm: Res<SimDumpArm>, log: Res<AiLotRequestLog>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "ai_lot_requests",
        json!({
            "total": log.total,
            "rows": log.recent.iter().map(|(tick, p)| json!({
                "tick": tick, "owner": p.owner_slot, "lo": [p.lo.x, p.lo.y], "hi": [p.hi.x, p.hi.y],
            })).collect::<Vec<_>>(),
        }),
    );
}

/// Events kept of trucks that appear, vanish or hop on screen.
const FLICKER_EVENTS: usize = 600;
/// A move this long (m) between two frames is a hop, not driving.
const HOP_M: f32 = 12.0;

/// Trucks drawn from one frame to the next: when one is hidden, shown again or hops, and what its
/// order says at that moment (TRK-1).
#[derive(Resource, Debug, Default)]
pub struct TruckFlickerLog {
    last: BTreeMap<u32, (bool, Vec2)>,
    counts: BTreeMap<u32, [u32; 2]>,
    events: VecDeque<Value>,
}

fn sample_truck_flicker(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    trucks: Query<(&TruckPresentation, &Transform, Has<InDepotShed>)>,
    mut log: ResMut<TruckFlickerLog>,
) {
    let (Some(clock), Some(sim)) = (clock, sim) else {
        return;
    };
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let log = &mut *log;
    for (p, tf, in_shed) in &trucks {
        let id = p.vehicle_id.0;
        let (shown, at) = (!in_shed, tf.translation.truncate());
        let Some((was_shown, was_at)) = log.last.insert(id, (shown, at)) else {
            continue;
        };
        let hop = shown && was_shown && at.distance(was_at) > HOP_M;
        if shown == was_shown && !hop {
            continue;
        }
        log.counts.entry(id).or_default()[usize::from(hop)] += 1;
        if log.events.len() >= FLICKER_EVENTS {
            log.events.pop_front();
        }
        let v = sim.sim.vehicles.get(&p.vehicle_id);
        let what = if hop { "hop" } else if shown { "shown" } else { "hidden" };
        log.events.push_back(json!([
            clock.steps, id, what, [was_at.x, was_at.y], [at.x, at.y],
            v.map(|v| format!("{:?}", v.phase)),
            v.and_then(|v| v.road_trip.as_ref()).map(|t| t.is_held()),
        ]));
    }
}

/// Writes the `truck_flicker` section.
pub fn dump_truck_flicker_section(arm: Res<SimDumpArm>, log: Res<TruckFlickerLog>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "truck_flicker",
        json!({
            "columns": ["tick", "truck", "what", "from_m", "to_m", "phase", "held"],
            "hidden_or_shown_and_hops_per_truck": log.counts,
            "events": log.events,
        }),
    );
}

/// Collector; registered by `SimRunDumpPlugin` (which owns the debug / feature gate).
pub struct TruckTrackDumpPlugin;

impl Plugin for TruckTrackDumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TruckTrackDumpSeries>()
            .init_resource::<TruckActivitySeries>()
            .init_resource::<YardOccupancyBook>()
            .init_resource::<AiLotRequestLog>()
            .init_resource::<TruckFlickerLog>()
            .add_systems(Last, (sample_truck_track, sample_truck_activity, sample_yard_occupancy, sample_truck_flicker))
            .add_systems(
                Update,
                sample_ai_lot_requests
                    .after(ai_extend_full_yards_system)
                    .after(ai_extend_yard_for_waiting_trucks_system)
                    .before(lay_lot_plans_system),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_series_stays_bounded_and_keeps_the_start() {
        let mut s = TruckActivitySeries::default();
        for i in 0..(ACTIVITY_ROWS as u64 + 1) {
            s.push([i * ACTIVITY_EVERY_STEPS, 1, 1, 0, 0, 0, 0]);
        }
        assert_eq!(s.rows.len(), ACTIVITY_ROWS / 2 + 1);
        assert_eq!(s.rows[0][0], 0);
        assert_eq!(s.stride, ACTIVITY_EVERY_STEPS * 2);
        let last = s.rows[s.rows.len() - 1][0];
        assert!(!s.due(last + ACTIVITY_EVERY_STEPS));
        assert!(s.due(last + 2 * ACTIVITY_EVERY_STEPS));
    }

    #[test]
    fn a_truck_counts_as_parked_only_on_a_bay() {
        let bays = [Vec2::new(3.0, 4.5)];
        assert!(in_bay(Vec2::new(3.0, 4.5), &bays));
        assert!(!in_bay(Vec2::new(3.4, 4.5), &bays));
    }

    #[test]
    fn standing_trucks_are_counted_by_the_order_sims_own_reason() {
        use crate::economy::logistics::orders::{
            CargoClassMask, CargoKind, LogisticsOrderCommand, OrderStatus, OwnerId, Priority, SiteId, TruckDamage,
            WaitReason,
        };
        let (home, sink, owner) = (SiteId(1), SiteId(2), OwnerId(1));
        let mut sim = LogisticsOrderSim::default();
        sim.sites.insert(home, "HQ".into());
        sim.sites.insert(sink, "Site".into());
        sim.expect_fleet(owner, home, &[(CargoClassMask::BULK, 10, 12.0, 2), (CargoClassMask::TANKER, 10, 12.0, 2)]);
        for _ in 0..3 {
            assert!(sim.admit_waiting_truck(home));
        }
        let broken = *sim.vehicles.keys().next().expect("truck");
        sim.truck_damage.insert(broken, TruckDamage { engine: true, ..Default::default() });
        let count = |sim: &LogisticsOrderSim, reason: &str| faction_standing(sim)[&1].standing.get(reason).copied();

        assert_eq!(count(&sim, "no open order"), Some(2));
        assert_eq!(count(&sim, "stopped: engine destroyed"), Some(1));
        assert_eq!(faction_standing(&sim)[&1].waiting_for_bay, 1);

        sim.apply(LogisticsOrderCommand::CreateStandingLine {
            owner,
            source: home,
            sink,
            cargo: CargoKind::new("Gravel"),
            priority: Priority::Normal,
            vehicle_cap: None,
        });
        for o in sim.orders.values_mut() {
            o.status = OrderStatus::Waiting(WaitReason::SourceEmpty);
        }
        assert_eq!(count(&sim, "waiting: source empty"), Some(1));
        assert_eq!(count(&sim, "cargo class does not fit"), Some(1));
        assert_eq!(faction_standing(&sim)[&1].open_orders.get("waiting: source empty"), Some(&1));
    }

    #[test]
    fn a_queued_ai_lot_plan_is_counted_once_and_the_players_are_not() {
        let mut app = App::new();
        let mut queue = LotPlanQueue::default();
        queue.pending.push(LotPlan { lo: IVec2::ZERO, hi: IVec2::ONE, owner_slot: 0 });
        queue.pending.push(LotPlan { lo: IVec2::ZERO, hi: IVec2::ONE, owner_slot: 2 });
        app.insert_resource(queue)
            .insert_resource(SimStepClock::default())
            .init_resource::<AiLotRequestLog>()
            .add_systems(Update, sample_ai_lot_requests);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<AiLotRequestLog>().total, 1);
    }
}
