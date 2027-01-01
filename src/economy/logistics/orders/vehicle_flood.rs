//! Flood losses for order-sim trucks (moving, held or parked).
//!
//! Water a truck stands in wears its engine and running gear; deep or fast water sweeps it away
//! with its load. A bridge deck carries a truck above the water until the water comes over it, and
//! a section that falls takes the trucks on it along. On a washed-out road there is no footing, so
//! half the current is enough. A worn truck drives slower until it has stood at a stop for a while.
//! A driver stops short of water too deep or fast to drive through, and goes on when it falls.
//! One that rising water is about to reach leaves for higher ground ([`super::sim::flood_shelter`]).
//!
//! Only real positions count (a managed trip's confirmed pose, or where the truck parked): a trip
//! without a planned road has no place on the map, so it cannot drown in a river it never touched.
//! Trains are left out for the same reason.

use bevy::prelude::*;

use super::model::{RoadTrip, Vehicle, VehicleId, VehiclePhase};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use crate::construction::bridges::{structural_current_mps, BridgeBook};
use crate::economy::logistics::road_condition::RoadConditionBook;
use crate::economy::logistics::routes::RoadSpan;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::{WaterTileProbe, FLOOD_ROUTE_DEPTH_M};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Water shallower than this (m) does nothing: it stays under the axles.
pub(super) const WADE_M: f32 = 0.4;
/// Still water this deep (m) floats or drowns a truck outright.
const DROWN_M: f32 = 2.0;
/// Depth × current (m²/s) that pushes a truck off a sound road. Heavy vehicles lose their footing at
/// well above the 0.6 m²/s that moves a car.
const SWEEP_M2_S: f32 = 1.5;
/// Seconds in water just short of [`DROWN_M`] that ruin a truck.
const RUIN_S: f32 = 60.0;
/// Seconds parked at a stop that put a ruined truck right again.
pub const REPAIR_S: f32 = 240.0;
/// Share of its speed a truck about to be ruined has lost.
const WORN_SLOWDOWN: f32 = 0.6;
/// How far along its road (m) a driver looks for water.
const LOOK_M: f32 = 48.0;
/// Spacing of those looks (m).
const LOOK_STEP_M: f32 = 8.0;

/// What the water does to a truck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloodEffect {
    Dry,
    /// Wear per second (1 = ruined).
    Wear(f32),
    Swept,
}

/// Effect of water `depth_m` deep running at `current_mps`; `footing`: the road under it is sound.
#[must_use]
pub fn flood_effect(depth_m: f32, current_mps: f32, footing: bool) -> FloodEffect {
    if !(depth_m >= WADE_M) {
        return FloodEffect::Dry;
    }
    let sweep = if footing { SWEEP_M2_S } else { SWEEP_M2_S * 0.5 };
    let push = depth_m * current_mps.max(0.0) / sweep;
    if depth_m >= DROWN_M || push >= 1.0 {
        return FloodEffect::Swept;
    }
    let depth = (depth_m - WADE_M) / (DROWN_M - WADE_M);
    FloodEffect::Wear(depth.max(push * 0.5) / RUIN_S)
}

/// Speed factor of a truck with this much wear.
#[must_use]
pub fn worn_speed_mul(wear: f32) -> f32 {
    1.0 - WORN_SLOWDOWN * wear.clamp(0.0, 1.0)
}

/// Where a truck really is (m), or `None` when nothing proves it.
pub(super) fn real_position_m(v: &Vehicle, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    if v.unknown_legacy_held || v.mode.is_rail() {
        return None;
    }
    if let Some(trip) = &v.road_trip {
        return Some(Vec2::from(trip.confirmed_pose_m()));
    }
    let parked = matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_));
    let at_home = (v.at == v.home).then(|| registry.travel.positions.get(&v.home).copied()).flatten();
    v.stands_m.or(at_home).filter(|_| parked).map(Vec2::from)
}

/// The stretch a truck is on (tile units), and the road it belongs to.
pub(super) fn stretch(trip: &RoadTrip) -> Option<(Vec2, Vec2, Option<&RoadSpan>)> {
    let ends = trip.points_m.get(trip.segment..trip.segment + 2)?;
    let tile = |p: [f32; 2]| Vec2::from(p) / TILE_METRES_GAMEPLAY;
    Some((tile(ends[0]), tile(ends[1]), trip.provenance.get(trip.segment)))
}

/// Water at `at` (tile units) no driver takes a truck into: as deep as what closes a road, or fast
/// enough to sweep it off. A standing deck lifts the road above it; a fallen one is no road.
pub(super) fn cannot_pass(at: Vec2, stretch: Option<(Vec2, Vec2)>, water: &WaterTileProbe, bridges: Option<&BridgeBook>) -> bool {
    let tile = at.floor().as_ivec2();
    let deck = bridges.and_then(|book| match stretch {
        Some((a, b)) => book.deck_under(at, a, b),
        None => book.deck_at(at),
    });
    let depth = match deck {
        Some(deck) if deck.fallen => return true,
        Some(deck) => {
            let over = deck.top_m.and_then(|top| water.surface_m(tile).map(|s| s - top)).unwrap_or(0.0);
            over.min(water.depth_m(tile))
        }
        None => water.depth_m(tile),
    };
    let current = structural_current_mps(water.flow(tile).length(), depth);
    depth >= FLOOD_ROUTE_DEPTH_M || flood_effect(depth, current, true) == FloodEffect::Swept
}

/// The first answer `at` gives on the next `look_m` metres of a truck's road. It is asked every
/// [`LOOK_STEP_M`] with the place and the stretch it is on (tile units).
pub(super) fn look_along<T>(trip: &RoadTrip, look_m: f32, mut at: impl FnMut(Vec2, (Vec2, Vec2)) -> Option<T>) -> Option<T> {
    let tile = |p: Vec2| p / TILE_METRES_GAMEPLAY;
    let mut from = Vec2::from(trip.confirmed_pose_m());
    let mut left = look_m;
    for ends in trip.points_m.windows(2).skip(trip.segment) {
        let (a, to) = (Vec2::from(ends[0]), Vec2::from(ends[1]));
        let len = from.distance(to).min(left);
        let dir = (to - from).normalize_or_zero();
        for step in 1..=(len / LOOK_STEP_M).ceil() as u32 {
            let p = from + dir * (step as f32 * LOOK_STEP_M).min(len);
            if let Some(answer) = at(tile(p), (tile(a), tile(to))) {
                return Some(answer);
            }
        }
        left -= len;
        if left <= 0.0 {
            break;
        }
        from = to;
    }
    None
}

/// Whether a driving truck should wait: such water lies within [`LOOK_M`] along its road. A truck
/// already standing in it is not held, so it may still get out.
fn water_ahead(trip: &RoadTrip, water: &WaterTileProbe, bridges: Option<&BridgeBook>) -> bool {
    let at = Vec2::from(trip.confirmed_pose_m()) / TILE_METRES_GAMEPLAY;
    let here = stretch(trip).map(|(a, b, _)| (a, b));
    !cannot_pass(at, here, water, bridges)
        && look_along(trip, LOOK_M, |p, on| cannot_pass(p, Some(on), water, bridges).then_some(())).is_some()
}

/// Narrow: reads water, bridges and road condition, writes the logistics sim's fleet only.
pub fn apply_order_sim_vehicle_flood_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    water: WaterTileProbe,
    bridges: Option<Res<BridgeBook>>,
    roads: Option<Res<RoadConditionBook>>,
    time: Option<Res<SimTimeMicros>>,
    mut last: Local<Option<u64>>,
) {
    let Some(now) = time.map(|t| t.0) else {
        return;
    };
    let dt_s = last.map_or(0.0, |l| now.saturating_sub(l) as f32 / 1_000_000.0).min(60.0);
    *last = Some(now);
    if dt_s <= 0.0 || !water.seeded() {
        return;
    }
    // Trucks that wait short of water, whoever owns them.
    let waiting: std::collections::BTreeSet<VehicleId> = sim
        .sim
        .vehicles
        .iter()
        .filter(|(_, v)| !v.unknown_legacy_held && !v.mode.is_rail() && v.driving().is_some())
        .filter(|(_, v)| v.road_trip.as_ref().is_some_and(|t| water_ahead(t, &water, bridges.as_deref())))
        .map(|(id, _)| *id)
        .collect();
    if sim.sim.vehicle_water_wait != waiting {
        sim.sim.vehicle_water_wait = waiting;
    }
    let mut hits: Vec<(VehicleId, FloodEffect)> = Vec::new();
    // Where each hit truck stood, for the loss log.
    let mut seen: Vec<(VehicleId, Vec2, f32, f32, Option<bool>)> = Vec::new();
    for (id, v) in &sim.sim.vehicles {
        let Some(at) = real_position_m(v, &registry).map(|p| p / TILE_METRES_GAMEPLAY) else {
            continue;
        };
        let tile = at.floor().as_ivec2();
        let on = v.road_trip.as_ref().and_then(stretch);
        // A truck that gave up its job on a bridge has no stretch, but the deck still carries it.
        let deck = bridges.as_deref().and_then(|book| match on {
            Some((a, b, _)) => book.deck_under(at, a, b),
            None => book.deck_at(at),
        });
        let effect = match deck {
            Some(deck) if deck.fallen => FloodEffect::Swept,
            Some(deck) => {
                let over = deck.top_m.and_then(|top| water.surface_m(tile).map(|s| s - top)).unwrap_or(0.0);
                let over = over.min(water.depth_m(tile));
                flood_effect(over, structural_current_mps(water.flow(tile).length(), over), true)
            }
            None => {
                let depth = water.depth_m(tile);
                let washed_out = on.is_some_and(|(_, _, span)| {
                    matches!(span, Some(RoadSpan::Edge { id, .. }) if roads.as_deref().is_some_and(|r| r.washed_out(*id)))
                });
                flood_effect(depth, structural_current_mps(water.flow(tile).length(), depth), !washed_out)
            }
        };
        if effect != FloodEffect::Dry {
            hits.push((*id, effect));
            seen.push((*id, at, water.depth_m(tile), water.flow(tile).length(), deck.map(|d| d.fallen)));
        }
    }
    if !hits.is_empty() || !sim.sim.vehicle_flood_wear.is_empty() {
        sim.sim.apply_vehicle_flood(&hits, dt_s);
        for (id, at, depth, flow, fallen) in seen {
            if !sim.sim.vehicles.contains_key(&id) {
                let deck = fallen.map_or("no deck", |f| if f { "fallen deck" } else { "standing deck" });
                let tile = at.floor().as_ivec2();
                info!("flood took truck {} at tile {tile} ({:.2}, {:.2}): {depth:.1} m water, flow {flow:.2}, {deck}", id.0, at.x, at.y);
            }
        }
    }
}

/// `lost` vehicles went, `machines` of them construction machines.
fn flood_loss_label(lost: u64, machines: &[crate::economy::logistics::orders::model::MachineKind]) -> String {
    let trucks = lost.saturating_sub(machines.len() as u64);
    let mut parts = Vec::new();
    if trucks > 0 {
        parts.push(format!("{trucks} truck{}", if trucks == 1 { "" } else { "s" }));
    }
    if !machines.is_empty() {
        let kinds: Vec<&str> = machines.iter().map(|k| k.label()).collect();
        let s = if machines.len() == 1 { "" } else { "s" };
        parts.push(format!("{} machine{s} ({})", machines.len(), kinds.join(", ")));
    }
    format!("Flood took {}", parts.join(" and "))
}

/// Tells the player about trucks a flood took (one line per step, however many went).
pub fn report_vehicle_flood_losses_system(
    sim: Option<Res<LogisticsOrderSimRes>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
    log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    mut told: Local<Option<u64>>,
    mut told_machines: Local<usize>,
) {
    use crate::sim::effects::{push_player_event_row, PlayerEventCategory, PlayerEventRow, PlayerEventSeverity};
    let (Some(sim), Some(mut log)) = (sim, log) else {
        return;
    };
    let lost = sim.sim.vehicles_lost_to_flood;
    let new = lost.saturating_sub(told.replace(lost).unwrap_or(0));
    let machines = &sim.sim.machines_lost_to_flood;
    let from = std::mem::replace(&mut *told_machines, machines.len()).min(machines.len());
    if new == 0 {
        return;
    }
    push_player_event_row(
        &mut log,
        PlayerEventRow {
            tick: tick.map_or(0, |t| t.0),
            category: PlayerEventCategory::Weather,
            severity: PlayerEventSeverity::Crit,
            target_ref: format!("flood_trucks_{lost}"),
            label: flood_loss_label(new, &machines[from..]),
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_machine_is_named_as_one() {
        use crate::economy::logistics::orders::model::MachineKind;
        assert_eq!(flood_loss_label(1, &[]), "Flood took 1 truck");
        assert_eq!(flood_loss_label(1, &[MachineKind::Grader]), "Flood took 1 machine (Grader)");
        assert_eq!(flood_loss_label(3, &[MachineKind::Dozer]), "Flood took 2 trucks and 1 machine (Bulldozer)");
    }

    #[test]
    fn puddles_do_nothing_deep_water_wears_and_a_current_sweeps() {
        assert_eq!(flood_effect(0.0, 9.0, true), FloodEffect::Dry);
        assert_eq!(flood_effect(0.3, 2.0, true), FloodEffect::Dry, "under the axles");
        assert_eq!(flood_effect(f32::NAN, 2.0, true), FloodEffect::Dry);
        let wear = |d, v| match flood_effect(d, v, true) {
            FloodEffect::Wear(w) => w,
            other => panic!("{other:?} at {d} m, {v} m/s"),
        };
        assert!(wear(0.5, 0.0) < wear(1.0, 0.0) && wear(1.0, 0.0) < wear(1.8, 0.0), "deeper is worse");
        assert!(wear(1.0, 0.0) * RUIN_S < 0.5, "a metre of still water leaves time to get out");
        assert_eq!(flood_effect(0.6, 3.0, true), FloodEffect::Swept, "a dam-break front");
        assert_eq!(flood_effect(2.5, 0.0, true), FloodEffect::Swept, "under water");
    }

    #[test]
    fn a_washed_out_road_gives_no_footing() {
        assert!(matches!(flood_effect(0.5, 2.0, true), FloodEffect::Wear(_)));
        assert_eq!(flood_effect(0.5, 2.0, false), FloodEffect::Swept);
    }

    /// A road along one row of tiles, a truck at its west end, water `depth_m` deep on tile 4.
    fn ford(depth_m: f32) -> App {
        use super::super::model::{CargoClassMask, Leg, OwnerId, SiteId};
        use crate::systems::water::SurfaceWaterField;

        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 20, 1, vec![10.0; 20], 0.0);
        let i = field.idx(4, 0);
        field.depth_m[i] = depth_m;
        let pair = (SiteId(1), SiteId(2));
        let trip = RoadTrip {
            points_m: vec![[8.0, 8.0], [308.0, 8.0]], accepted_revision: 0, pair, pose_m: [8.0, 8.0],
            segment: 0, segment_offset_m: 0.0, driven_m: 0.0, length_m: 300.0, delay_ticks: 0,
            held: false, generation: 0, provenance: Vec::new(), caps_mps: vec![10.0],
            is_suffix: true, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
        };
        let mut sim = LogisticsOrderSimRes::default();
        sim.sim.vehicles.insert(VehicleId(1), Vehicle {
            id: VehicleId(1), owner: OwnerId::PLAYER, class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10, speed_mps: 10.0, home: pair.1, at: pair.0,
            phase: VehiclePhase::Returning(Leg::new(100)), assignment: None, mode: Default::default(),
            signal_hold: false, no_route_retries: 0, road_trip: Some(trip), stands_m: None,
            unknown_legacy_held: false, turned_back: None,
        });
        let mut app = App::new();
        app.insert_resource(sim)
            .insert_resource(LogisticsSiteRegistry::default())
            .insert_resource(field)
            .insert_resource(SimTimeMicros(0))
            .add_systems(Update, apply_order_sim_vehicle_flood_system);
        app
    }

    /// The accepted road stays good: only the water may stop the truck.
    struct OpenRoad;

    impl super::super::sim::TravelModel for OpenRoad {
        fn travel_ticks(&self, _: super::super::model::SiteId, _: super::super::model::SiteId, _: f32) -> Option<u32> {
            Some(100)
        }
        fn suffix_seconds(&self, _: VehicleId, _: u64, _: u64) -> Option<f32> {
            Some(1.0)
        }
    }

    /// Twelve one-second steps (up to 120 m of driving); returns how far east the truck is (m).
    fn drive(app: &mut App) -> f32 {
        for _ in 0..12 {
            app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
            app.update();
            app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.tick(&OpenRoad);
        }
        let sim = app.world().resource::<LogisticsOrderSimRes>();
        sim.sim.vehicles[&VehicleId(1)].road_trip.as_ref().expect("on the road").confirmed_pose_m()[0]
    }

    #[test]
    fn a_truck_stops_before_deep_water_and_goes_on_when_it_falls() {
        let mut app = ford(1.0);
        let x = drive(&mut app);
        assert!(x < 64.0, "stands short of the water, not at {x} m");
        let reason = app.world().resource::<LogisticsOrderSimRes>().sim.vehicles[&VehicleId(1)]
            .road_trip
            .as_ref()
            .and_then(|t| t.hold_reason);
        assert_eq!(reason, Some(super::super::suffix::SuffixFailure::BlockedSuffix));

        app.world_mut().resource_mut::<crate::systems::water::SurfaceWaterField>().depth_m.fill(0.0);
        let x = drive(&mut app);
        assert!(x > 80.0, "drives on, at {x} m");
    }

    #[test]
    fn shallow_water_does_not_stop_a_truck() {
        let mut app = ford(0.3);
        let x = drive(&mut app);
        assert!(x > 80.0, "through the ford, at {x} m");
    }

    /// The way back to a depot at the origin, once there is one.
    struct WayHome(Option<super::super::suffix::SuffixResult>);

    impl super::super::sim::TravelModel for WayHome {
        fn travel_ticks(&self, from: super::super::model::SiteId, to: super::super::model::SiteId, _: f32) -> Option<u32> {
            Some(if from == to { 0 } else { 100 })
        }
        fn road_plan(&self, _: super::super::model::SiteId, _: super::super::model::SiteId) -> super::super::sim::RoadPlan<'_> {
            super::super::sim::RoadPlan::Pending { origin_m: Some([0.0, 0.0]) }
        }
        fn suffix_result(&self, _: VehicleId) -> Option<&super::super::suffix::SuffixResult> {
            self.0.as_ref()
        }
        fn suffix_seconds(&self, _: VehicleId, _: u64, _: u64) -> Option<f32> {
            self.0.as_ref().map(|_| 1.0)
        }
    }

    /// A truck 160 m out from its depot (within the depot's own reach) whose job was just cancelled.
    fn left_on_the_road() -> (super::super::sim::LogisticsOrderSim, VehicleId) {
        use super::super::model::{CargoClassMask, CargoKind, OwnerId, Priority, SiteId};
        use super::super::sim::{LogisticsOrderCommand as C, LogisticsOrderSim};

        let (depot, pit) = (SiteId(1), SiteId(2));
        let mut sim = LogisticsOrderSim::default();
        for (site, name) in [(depot, "Depot"), (pit, "Pit")] {
            sim.apply(C::RegisterSite { site, name: name.into() });
        }
        sim.apply(C::AddVehicle {
            owner: OwnerId::PLAYER, home: depot, class_mask: CargoClassMask::FREIGHT, capacity_units: 10, speed_mps: 10.0,
        });
        sim.apply(C::SetStock { site: pit, cargo: CargoKind::new("cement"), on_hand: 10 });
        sim.apply(C::CreateOneOffRun {
            owner: OwnerId::PLAYER, source: pit, sink: depot, cargo: CargoKind::new("cement"), quantity: 10,
            priority: Priority::Normal, vehicle_cap: None,
        });
        sim.tick(&WayHome(None));
        let vid = *sim.vehicles.keys().next().expect("a truck");
        let order = *sim.orders.keys().next().expect("an order");
        let v = sim.vehicles.get_mut(&vid).expect("listed");
        assert!(v.assignment.is_some(), "on the job");
        v.road_trip = Some(RoadTrip {
            points_m: vec![[0.0, 0.0], [320.0, 0.0]], accepted_revision: 0, pair: (depot, pit), pose_m: [160.0, 0.0],
            segment: 0, segment_offset_m: 160.0, driven_m: 160.0, length_m: 320.0, delay_ticks: 0,
            held: false, generation: 0, provenance: Vec::new(), caps_mps: vec![10.0],
            is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
        });
        sim.apply(C::Cancel { order });
        assert!(sim.vehicles[&vid].assignment.is_none(), "job over");
        (sim, vid)
    }

    /// The route planner's answer for the truck as it now stands: straight to the depot.
    fn open_way_home(sim: &super::super::sim::LogisticsOrderSim, vid: VehicleId) -> WayHome {
        use super::super::suffix::{SuffixKey, SuffixResult};
        use crate::economy::logistics::routes::TruckRoute;

        let key = SuffixKey::of(&sim.vehicles[&vid]).expect("asking for a way");
        let points = vec![Vec2::new(160.0, 0.0) / TILE_METRES_GAMEPLAY, Vec2::ZERO];
        let provenance = vec![RoadSpan::Offroad { from: points[0].to_array(), to: points[1].to_array() }];
        let route = TruckRoute { points, caps_mps: vec![10.0], provenance };
        WayHome(Some(SuffixResult { key, revision: 1, route: Some(route), failure: None }))
    }

    #[test]
    fn a_truck_whose_job_ends_on_the_road_drives_home() {
        let (mut sim, vid) = left_on_the_road();
        sim.tick(&WayHome(None));
        assert!(matches!(sim.vehicles[&vid].phase, VehiclePhase::Returning(_)), "sets off");
        let way = open_way_home(&sim, vid);
        for _ in 0..40 {
            sim.tick(&way);
        }
        let v = &sim.vehicles[&vid];
        assert_eq!(v.phase, VehiclePhase::Idle);
        let at = v.stands_m.expect("parked");
        assert!(at[0].abs() < 1.0, "at the depot, not {at:?}");
    }

    #[test]
    fn with_no_road_home_it_waits_and_goes_when_one_opens() {
        let (mut sim, vid) = left_on_the_road();
        for _ in 0..200 {
            sim.tick(&WayHome(None));
        }
        let pose = sim.vehicles[&vid].road_trip.as_ref().expect("still out").confirmed_pose_m();
        assert_eq!(pose, [160.0, 0.0], "no jump, no drive");
        let way = open_way_home(&sim, vid);
        for _ in 0..40 {
            sim.tick(&way);
        }
        let at = sim.vehicles[&vid].stands_m.expect("parked");
        assert!(at[0].abs() < 1.0, "at the depot, not {at:?}");
    }

    #[test]
    fn wear_slows_a_truck_but_never_stops_it() {
        assert_eq!(worn_speed_mul(0.0), 1.0);
        assert!(worn_speed_mul(0.5) < 1.0 && worn_speed_mul(1.0) > 0.3 && worn_speed_mul(9.0) > 0.3);
    }
}
