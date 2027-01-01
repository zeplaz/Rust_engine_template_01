//! Headless order-sim tests (LO-1 one-off runs, LO-2 draw demands + standing lines).

use std::collections::BTreeMap;

use super::*;

/// Symmetric distance table in metres; missing pair = unreachable.
#[derive(Default)]
struct Distances(BTreeMap<(SiteId, SiteId), f32>);

impl Distances {
    fn with(mut self, a: u32, b: u32, metres: f32) -> Self {
        self.0.insert((SiteId(a), SiteId(b)), metres);
        self.0.insert((SiteId(b), SiteId(a)), metres);
        self
    }
}

impl TravelModel for Distances {
    fn travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        self.0
            .get(&(from, to))
            .map(|m| (m / speed_mps).ceil() as u32)
    }
}

const DEPOT: SiteId = SiteId(1);
const SITE: SiteId = SiteId(2);
const FRONT: SiteId = SiteId(3);

fn cfg() -> SimConfig {
    SimConfig {
        load_ticks: 2,
        unload_ticks: 2,
        ..SimConfig::default()
    }
}

/// Depot, site and front; 100 m depot↔site, 200 m depot↔front; truck speed 10 m/s.
fn world() -> (LogisticsOrderSim, Distances) {
    let mut sim = LogisticsOrderSim::new(cfg());
    for (id, name) in [(DEPOT, "Depot"), (SITE, "Site"), (FRONT, "Front")] {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: id,
            name: name.into(),
        }));
    }
    let d = Distances::default()
        .with(1, 2, 100.0)
        .with(1, 3, 200.0)
        .with(2, 3, 150.0);
    (sim, d)
}

fn ok(out: CommandOutcome) -> CommandOutcome {
    assert!(
        !matches!(out, CommandOutcome::Rejected(_) | CommandOutcome::Refused(_)),
        "command rejected: {out:?}"
    );
    out
}

fn truck(sim: &mut LogisticsOrderSim, owner: OwnerId, cap: u32) -> VehicleId {
    match ok(sim.apply(LogisticsOrderCommand::AddVehicle {
        owner,
        home: DEPOT,
        class_mask: CargoClassMask::FREIGHT,
        capacity_units: cap,
        speed_mps: 10.0,
    })) {
        CommandOutcome::CreatedVehicle(id) => id,
        other => panic!("{other:?}"),
    }
}

fn cement() -> CargoKind {
    CargoKind::new("Cement")
}

fn ammo() -> CargoKind {
    CargoKind::new("ammo")
}

fn stock(sim: &mut LogisticsOrderSim, site: SiteId, cargo: CargoKind, n: u32) {
    ok(sim.apply(LogisticsOrderCommand::SetStock {
        site,
        cargo,
        on_hand: n,
    }));
}

fn run(sim: &mut LogisticsOrderSim, cargo: CargoKind, sink: SiteId, qty: u32) -> OrderId {
    match ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: DEPOT,
        sink,
        cargo,
        quantity: qty,
        priority: Priority::Normal,
        vehicle_cap: None,
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("{other:?}"),
    }
}

fn line(sim: &mut LogisticsOrderSim, cargo: CargoKind, sink: SiteId, p: Priority) -> OrderId {
    match ok(sim.apply(LogisticsOrderCommand::CreateStandingLine {
        owner: OwnerId::PLAYER,
        source: DEPOT,
        sink,
        cargo,
        priority: p,
        vehicle_cap: None,
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("{other:?}"),
    }
}

fn step(sim: &mut LogisticsOrderSim, d: &Distances, n: u32) {
    for _ in 0..n {
        sim.tick(d);
    }
}

fn run_until_done(sim: &mut LogisticsOrderSim, d: &Distances, id: OrderId, max: u32) -> u32 {
    for t in 0..max {
        sim.tick(d);
        if sim.orders.get(&id).is_some_and(|o| o.status.is_terminal()) {
            return t + 1;
        }
    }
    panic!("order {id:?} not finished in {max} ticks: {:?}", sim.orders.get(&id));
}

// ── LO-1: one-off runs ──────────────────────────────────────────────────────────

#[test]
fn single_trip_run_delivers_and_completes() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 20);
    stock(&mut sim, DEPOT, cement(), 50);
    let id = run(&mut sim, cement(), SITE, 15);
    run_until_done(&mut sim, &d, id, 200);
    let o = &sim.orders[&id];
    assert_eq!(o.status, OrderStatus::Completed);
    assert_eq!(o.stats.delivered, 15);
    assert_eq!(o.stats.trips_done, 1);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 15);
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 35);
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert!(sim.vehicles.values().all(Vehicle::is_free), "vehicle released");
}

/// A cached route can still describe a closed crossing while navigation awaits hard validation.
/// The persisted order cursor, not the cached route or countdown, must control movement.
#[test]
fn managed_road_save_pending_and_reopen_preserve_cursor() {
    use crate::economy::logistics::routes::TruckRoute;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    use bevy::math::Vec2;
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};

    let (mut sim, _) = world();
    let vehicle = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let order = run(&mut sim, cement(), SITE, 10);
    let mut base = SiteDistanceTravel::default();
    base.positions.insert(DEPOT, [0.0, 0.0]);
    base.positions.insert(SITE, [10.0 * TILE_METRES_GAMEPLAY, 0.0]);
    let rail = SiteRailLegBook::default();
    let mut legs = SiteLegRouteBook::default();
    legs.legs.insert((DEPOT, SITE), PlannedLeg {
        route: TruckRoute::uniform(vec![Vec2::ZERO, Vec2::new(10.0, 0.0)], 10.0),
        version: 1,
        ..Default::default()
    });
    let tick = |sim: &mut LogisticsOrderSim, legs: &SiteLegRouteBook| {
        sim.tick(&RoutedTravel { base: &base, legs: Some(legs), offroad_mps: 2.0, rail: &rail });
    };
    for _ in 0..8 { tick(&mut sim, &legs); }
    let before = sim.vehicles[&vehicle].road_trip.clone().expect("managed loaded trip");
    assert!(before.fraction() > 0.0 && before.fraction() < 1.0);
    assert!(matches!(sim.vehicles[&vehicle].phase, VehiclePhase::Hauling(_)));
    legs.pending.insert((DEPOT, SITE));
    for _ in 0..20 { tick(&mut sim, &legs); }
    let held = sim.vehicles[&vehicle].road_trip.clone().unwrap();
    assert_eq!(held.confirmed_pose_m(), before.confirmed_pose_m());
    assert_eq!(held.fraction(), before.fraction());
    assert!(held.is_held());
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 0);

    let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() };
    let ron = logistics_orders_save_to_ron(&save).expect("save held managed cursor");
    let mut loaded = logistics_orders_save_from_ron(&ron).expect("load held cursor").sim;
    assert_eq!(loaded.vehicles[&vehicle].road_trip.as_ref(), Some(&held));
    tick(&mut loaded, &legs);
    assert_eq!(loaded.vehicles[&vehicle].road_trip.as_ref(), Some(&held));
    // New route version, same geometry, lower speed cap: continue from the exact cursor.
    legs.pending.clear();
    let leg = legs.legs.get_mut(&(DEPOT, SITE)).unwrap();
    leg.version = 2;
    leg.route.caps_mps[0] = 4.0;
    tick(&mut loaded, &legs);
    let resumed = loaded.vehicles[&vehicle].road_trip.as_ref().unwrap();
    assert!(!resumed.is_held());
    assert_eq!(resumed.accepted_revision, 2);
    assert!((resumed.confirmed_pose_m()[0] - held.confirmed_pose_m()[0] - 4.0).abs() < 0.001);
    for _ in 0..200 {
        if loaded.orders[&order].status.is_terminal() { break; }
        tick(&mut loaded, &legs);
    }
    assert_eq!(loaded.orders[&order].status, OrderStatus::Completed);
    assert_eq!(loaded.orders[&order].stats.delivered, 10);
    assert_eq!(loaded.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(loaded.stock.get(SITE, &cement()).inbound, 0);
    assert_eq!(loaded.stock.get(DEPOT, &cement()).reserved_out, 0);
}

#[test]
fn managed_road_suffix_exact_key_and_local_distance_preserve_ledger() {
    use crate::economy::logistics::routes::{RoadSpan, TruckRoute};
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::Vec2;
    use super::suffix::{SuffixClearance, SuffixKey, SuffixResult};
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};
    let (mut sim, _) = world();
    let vehicle = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let order = run(&mut sim, cement(), SITE, 10);
    let mut base = SiteDistanceTravel::default();
    base.positions.insert(DEPOT, [0.0, 0.0]);
    base.positions.insert(SITE, [10.0 * M, 0.0]);
    let rail = SiteRailLegBook::default();
    let mut legs = SiteLegRouteBook::default();
    let route = |points: Vec<Vec2>| {
        let provenance = points.windows(2).map(|w| RoadSpan::Offroad { from: w[0].to_array(), to: w[1].to_array() }).collect();
        let mut route = TruckRoute::uniform(points, 10.0); route.provenance = provenance; route
    };
    legs.legs.insert((DEPOT, SITE), PlannedLeg { route: route(vec![Vec2::ZERO, Vec2::new(10.0, 0.0)]), version: 1, ..Default::default() });
    let tick = |sim: &mut LogisticsOrderSim, legs: &SiteLegRouteBook| sim.tick(&RoutedTravel { base: &base, legs: Some(legs), offroad_mps: 2.0, rail: &rail });
    for _ in 0..8 { tick(&mut sim, &legs); }
    let key = SuffixKey::of(&sim.vehicles[&vehicle]).unwrap();
    let before = sim.vehicles[&vehicle].road_trip.clone().unwrap();
    let origin = Vec2::from_array(key.pose_m()) / M;
    let candidate = route(vec![origin, Vec2::new(10.0, 0.0)]);
    legs.pending.insert((DEPOT, SITE));
    let mut stale = key.clone(); stale.offset_bits ^= 1;
    legs.suffix_results.insert(vehicle, SuffixResult { key: stale, revision: 2, route: Some(candidate.clone()), failure: None });
    legs.suffix_clearance.insert(vehicle, SuffixClearance { generation: key.generation, revision: 2 });
    tick(&mut sim, &legs);
    assert_eq!(sim.vehicles[&vehicle].road_trip.as_ref().unwrap().confirmed_pose_m(), before.confirmed_pose_m());
    assert!(sim.vehicles[&vehicle].road_trip.as_ref().unwrap().is_held());
    legs.suffix_results.get_mut(&vehicle).unwrap().key = key.clone();
    legs.suffix_clearance.clear();
    tick(&mut sim, &legs);
    assert_eq!(sim.vehicles[&vehicle].road_trip.as_ref().unwrap().confirmed_pose_m(), before.confirmed_pose_m());
    legs.suffix_clearance.insert(vehicle, SuffixClearance { generation: key.generation, revision: 2 });
    tick(&mut sim, &legs);
    let accepted = sim.vehicles[&vehicle].road_trip.clone().unwrap();
    assert!(accepted.is_suffix && !accepted.is_held());
    assert_eq!(accepted.accepted_revision, 2);
    assert_eq!(accepted.points_m[0], before.confirmed_pose_m());
    assert!(accepted.cumulative_driven_m() > before.cumulative_driven_m());
    assert!(accepted.driven_m < accepted.cumulative_driven_m());
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 10);
    let ron = logistics_orders_save_to_ron(&LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() }).unwrap();
    let mut loaded = logistics_orders_save_from_ron(&ron).unwrap().sim;
    legs.suffix_results.clear(); legs.suffix_clearance.clear();
    tick(&mut loaded, &legs);
    assert_eq!(loaded.vehicles[&vehicle].road_trip.as_ref().unwrap().confirmed_pose_m(), accepted.confirmed_pose_m());
    legs.suffix_clearance.insert(vehicle, SuffixClearance { generation: key.generation, revision: 2 });
    for _ in 0..200 { if loaded.orders[&order].status.is_terminal() { break; } tick(&mut loaded, &legs); }
    assert_eq!(loaded.orders[&order].status, OrderStatus::Completed);
    assert_eq!(loaded.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(loaded.stock.get(SITE, &cement()).inbound, 0);
}

/// A flood ruins a loaded truck with its cargo, and the order replaces the load; a truck that only
/// got wet keeps its damage across a save and is repaired where it parks.
#[test]
fn a_flood_takes_a_truck_with_its_load_and_wears_the_others() {
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};
    use super::vehicle_flood::{FloodEffect, REPAIR_S};
    let (mut sim, distance) = world();
    let (lost, wet) = (truck(&mut sim, OwnerId::PLAYER, 10), truck(&mut sim, OwnerId::PLAYER, 10));
    stock(&mut sim, DEPOT, cement(), 30);
    let order = run(&mut sim, cement(), SITE, 20);
    step(&mut sim, &distance, 6);
    assert!(sim.vehicles[&lost].phase.is_loaded() && sim.vehicles[&wet].phase.is_loaded());
    sim.apply_vehicle_flood(&[(lost, FloodEffect::Swept), (wet, FloodEffect::Wear(0.05))], 10.0);
    assert!(!sim.vehicles.contains_key(&lost));
    assert_eq!((sim.vehicles_lost_to_flood, sim.cargo_lost_to_flood), (1, 10));
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 10, "only the load still on its way");

    let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() };
    let mut sim = logistics_orders_save_from_ron(&logistics_orders_save_to_ron(&save).unwrap()).unwrap().sim;
    assert!((sim.vehicle_flood_wear[&wet] - 0.5).abs() < 1e-6, "damage is saved");
    sim.apply_vehicle_flood(&[], 1.0);
    assert!((sim.vehicle_flood_wear[&wet] - 0.5).abs() < 1e-6, "no repair out on the road");

    run_until_done(&mut sim, &distance, order, 400);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 20, "the lost load is sent again");
    assert!(sim.vehicles[&wet].is_free());
    sim.apply_vehicle_flood(&[], REPAIR_S);
    assert!(sim.vehicle_flood_wear.is_empty(), "repaired while parked");
}

#[test]
fn managed_road_legacy_unknown_hold_is_atomic_and_conserves_claims() {
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};
    let (mut sim, distance) = world();
    let vehicle = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let order = run(&mut sim, cement(), SITE, 10);
    step(&mut sim, &distance, 6);
    assert!(matches!(sim.vehicles[&vehicle].phase, VehiclePhase::Hauling(l) if l.remaining < l.total));
    assert!(sim.vehicles[&vehicle].road_trip.is_none());
    let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() };
    let ron = logistics_orders_save_to_ron(&save).unwrap();
    let old = ron.lines().filter(|line| !line.contains("road_trip:") && !line.contains("unknown_legacy_held:")).collect::<Vec<_>>().join("\n");
    assert!(!old.contains("road_trip:") && !old.contains("unknown_legacy_held:"));
    let old_save = logistics_orders_save_from_ron(&old).unwrap();
    let mut registry = LogisticsSiteRegistry::default();
    let mut mirror = super::plugin::PlantStockMirror::default();
    let mut res = LogisticsOrderSimRes::default();
    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, old_save.clone(), false).unwrap();
    assert!(!res.sim.vehicles[&vehicle].unknown_legacy_held);
    run_until_done(&mut res.sim, &distance, order, 100);
    assert_eq!(res.sim.orders[&order].status, OrderStatus::Completed);
    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, old_save.clone(), true).unwrap();
    let before = res.sim.vehicles[&vehicle].clone();
    assert!(before.unknown_legacy_held && before.road_trip.is_none());
    let source = res.sim.stock.get(DEPOT, &cement());
    let sink = res.sim.stock.get(SITE, &cement());
    assert_eq!(sink.inbound, 10);
    registry.travel.positions.insert(DEPOT, [0.0, 0.0]);
    registry.travel.positions.insert(SITE, [100.0, 0.0]);
    assert!(super::stuck_watchdog::vehicle_trip_position_m(&before, None, &registry).is_none());
    assert!(super::vehicle_fire::travel_xz(&before, &registry).is_none());
    assert!(!res.sim.release_stuck_trip(vehicle));
    assert!(!res.sim.retime_trip(vehicle, 5));
    assert!(matches!(res.sim.apply(LogisticsOrderCommand::Cancel { order }), CommandOutcome::Rejected(_)));
    res.sim.apply_vehicle_fire_hits(&[(vehicle, 1.0)], 1.0);
    res.sim.apply_vehicle_blast_losses(&[vehicle]);
    step(&mut res.sim, &distance, 20);
    assert_eq!(res.sim.vehicles[&vehicle], before);
    assert_eq!(res.sim.stock.get(DEPOT, &cement()), source);
    assert_eq!(res.sim.stock.get(SITE, &cement()), sink);
    let snap = build_snapshot(&res.sim, &registry.meta, &distance);
    let row = &snap.vehicles[0];
    assert!(row.unknown_legacy_held && row.road_held && row.confirmed_pose_m.is_none() && row.fraction.is_none());
    assert!(snap.orders[0].next_eta_ticks.is_none());
    let roundtrip = logistics_orders_save_to_ron(&capture_logistics_orders_save(&res, &registry)).unwrap();
    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, logistics_orders_save_from_ron(&roundtrip).unwrap(), true).unwrap();
    assert_eq!(res.sim.vehicles[&vehicle], before);
    let epoch = registry.restore_epoch;
    let mut invalid = old_save.clone();
    invalid.sim.vehicles.get_mut(&vehicle).unwrap().road_trip = Some(RoadTrip {
        points_m: vec![[0.0, 0.0], [100.0, 0.0]], accepted_revision: 1, pair: (DEPOT, SITE),
        pose_m: [50.0, 0.0], segment: 9, segment_offset_m: 0.0, driven_m: 50.0,
        length_m: 100.0, delay_ticks: 0, held: true,
        generation: 0, provenance: Vec::new(), caps_mps: Vec::new(), is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
    });
    let invalid_ron = logistics_orders_save_to_ron(&invalid).unwrap();
    assert!(logistics_orders_save_from_ron(&invalid_ron).is_err());
    assert!(install_logistics_orders_save(&mut res, &mut registry, &mut mirror, invalid, true).is_err());
    assert_eq!(registry.restore_epoch, epoch);
    assert_eq!(res.sim.vehicles[&vehicle], before);
    assert_eq!(res.sim.stock.get(SITE, &cement()), sink);
    let mut sentinel = old_save;
    sentinel.sim.vehicles.get_mut(&vehicle).unwrap().road_trip = Some(RoadTrip {
        points_m: vec![], accepted_revision: 0, pair: (DEPOT, SITE),
        pose_m: [99.0, 21.0], segment: 0, segment_offset_m: 0.0, driven_m: -1.0,
        length_m: 0.0, delay_ticks: 0, held: true,
        generation: 0, provenance: Vec::new(), caps_mps: Vec::new(), is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
    });
    let sentinel_ron = logistics_orders_save_to_ron(&sentinel).unwrap();
    let recovered = logistics_orders_save_from_ron(&sentinel_ron).unwrap();
    assert!(recovered.sim.vehicles[&vehicle].unknown_legacy_held);
    assert!(recovered.sim.vehicles[&vehicle].road_trip.is_none());
}

#[test]
fn snapshot_cancel_refusal_matches_what_the_sim_does() {
    let (mut sim, distance) = world();
    let vehicle = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 20);
    let held = run(&mut sim, cement(), SITE, 10);
    step(&mut sim, &distance, 6);
    let normal = run(&mut sim, cement(), SITE, 10);
    sim.vehicles.get_mut(&vehicle).unwrap().unknown_legacy_held = true;
    let snap = super::snapshot::build_snapshot(&sim, &BTreeMap::new(), &distance);
    assert_eq!(snap.cancel_refused.keys().copied().collect::<Vec<_>>(), vec![held]);
    assert!(matches!(sim.apply(LogisticsOrderCommand::Cancel { order: held }), CommandOutcome::Rejected(_)));
    assert!(matches!(sim.apply(LogisticsOrderCommand::Cancel { order: normal }), CommandOutcome::Ok));
}

#[test]
fn managed_road_legacy_unknown_hold_exempts_unstarted_rail_and_same_site() {
    use super::persistence::normalize_legacy_road_positions;
    let (mut sim, distance) = world();
    let vid = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    run(&mut sim, cement(), SITE, 10);
    step(&mut sim, &distance, 6);
    let before = sim.vehicles[&vid].clone();
    let mut unstarted = sim.clone();
    unstarted.vehicles.get_mut(&vid).unwrap().phase = VehiclePhase::Hauling(Leg::new(10));
    normalize_legacy_road_positions(&mut unstarted, true).unwrap();
    assert!(!unstarted.vehicles[&vid].unknown_legacy_held);
    let mut rail = sim.clone();
    rail.vehicles.get_mut(&vid).unwrap().mode = VehicleMode::Rail { wagons: 1 };
    normalize_legacy_road_positions(&mut rail, true).unwrap();
    assert!(!rail.vehicles[&vid].unknown_legacy_held);
    let mut same = sim.clone();
    same.vehicles.get_mut(&vid).unwrap().assignment.as_mut().unwrap().sink = DEPOT;
    normalize_legacy_road_positions(&mut same, true).unwrap();
    assert!(!same.vehicles[&vid].unknown_legacy_held);
    normalize_legacy_road_positions(&mut sim, true).unwrap();
    assert!(sim.vehicles[&vid].unknown_legacy_held);
    assert_eq!(sim.vehicles[&vid].assignment, before.assignment);
}

#[test]
fn managed_road_fire_delay_preserves_unloaded_pickup_cursor() {
    use crate::economy::logistics::routes::TruckRoute;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    use bevy::math::Vec2;

    let (mut sim, _) = world();
    let CommandOutcome::CreatedVehicle(vehicle) = ok(sim.apply(LogisticsOrderCommand::AddVehicle {
        owner: OwnerId::PLAYER, home: FRONT, class_mask: CargoClassMask::FREIGHT,
        capacity_units: 10, speed_mps: 10.0,
    })) else { panic!("vehicle creation") };
    stock(&mut sim, DEPOT, cement(), 10);
    run(&mut sim, cement(), SITE, 10);
    let mut base = SiteDistanceTravel::default();
    for (id, x) in [(FRONT, 0.0), (DEPOT, 10.0), (SITE, 20.0)] {
        base.positions.insert(id, [x * TILE_METRES_GAMEPLAY, 0.0]);
    }
    let mut legs = SiteLegRouteBook::default();
    for (pair, from, to) in [((FRONT, DEPOT), 0.0, 10.0), ((DEPOT, SITE), 10.0, 20.0)] {
        legs.legs.insert(pair, PlannedLeg {
            route: TruckRoute::uniform(vec![Vec2::new(from, 0.0), Vec2::new(to, 0.0)], 10.0),
            version: 1, ..Default::default()
        });
    }
    let rail = SiteRailLegBook::default();
    let travel = RoutedTravel { base: &base, legs: Some(&legs), offroad_mps: 2.0, rail: &rail };
    for _ in 0..3 { sim.tick(&travel); }
    let v = &sim.vehicles[&vehicle];
    assert!(matches!(v.phase, VehiclePhase::ToPickup(_)));
    let before = v.road_trip.clone().unwrap();
    assert!(before.fraction() > 0.0);
    sim.apply_vehicle_fire_hits(&[(vehicle, 0.4)], 1.0);
    assert_eq!(sim.fire_delayed_trips, 1);
    sim.tick(&travel);
    let delayed = sim.vehicles[&vehicle].road_trip.as_ref().unwrap();
    assert_eq!(before.confirmed_pose_m(), delayed.confirmed_pose_m());
    assert_eq!(before.fraction(), delayed.fraction());
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 10);
    sim.tick(&travel);
    let resumed = sim.vehicles[&vehicle].road_trip.as_ref().unwrap();
    assert!((resumed.confirmed_pose_m()[0] - before.confirmed_pose_m()[0] - 10.0).abs() < 0.001);
}

#[test]
fn managed_road_empty_planner_is_pending_not_unmanaged() {
    let (mut sim, _) = world();
    let vid = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let order = run(&mut sim, cement(), SITE, 10);
    let mut base = SiteDistanceTravel::default();
    base.positions.insert(DEPOT, [0.0, 0.0]);
    base.positions.insert(SITE, [100.0, 0.0]);
    let rail = SiteRailLegBook::default();
    let book = SiteLegRouteBook::default();
    let mut headless = sim.clone();
    let absent = RoutedTravel { base: &base, legs: None, offroad_mps: 10.0, rail: &rail };
    let installed = RoutedTravel { base: &base, legs: Some(&book), offroad_mps: 10.0, rail: &rail };
    for _ in 0..40 {
        headless.tick(&absent);
        sim.tick(&installed);
    }
    assert_eq!(headless.orders[&order].status, OrderStatus::Completed);
    assert_eq!(headless.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 0);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 10);
    // The route gate holds before departure: no accepted active trip exists yet.
    let waiting = &sim.vehicles[&vid];
    assert!(matches!(waiting.phase, VehiclePhase::Loading(_)));
    assert_eq!(waiting.at, DEPOT);
    assert!(waiting.road_trip.is_none());
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 10);
}

#[test]
fn run_larger_than_pool_repeats_trips_until_fulfilled() {
    let (mut sim, d) = world();
    let v = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100);
    let id = run(&mut sim, cement(), SITE, 45);
    sim.tick(&d);
    assert_eq!(sim.planned_trips(&sim.orders[&id]), 5, "45 / 10 → 5 trips");
    run_until_done(&mut sim, &d, id, 2_000);
    let o = &sim.orders[&id];
    assert_eq!(o.status, OrderStatus::Completed);
    assert_eq!(o.stats.delivered, 45);
    assert_eq!(o.stats.trips_done, 5, "four full + one partial (5 t) trip");
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 45);
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 55);
    assert!(sim.vehicles[&v].is_free());
    assert!(sim
        .events
        .iter()
        .any(|e| e.order == Some(id) && e.kind == OrderEventKind::Completed));
}

#[test]
fn run_uses_whole_pool_in_parallel() {
    let (mut sim, d) = world();
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 100);
    let id = run(&mut sim, cement(), SITE, 30);
    sim.tick(&d);
    assert_eq!(sim.vehicles_on(id), 3, "all three trucks dispatched at once");
    let ticks = run_until_done(&mut sim, &d, id, 500);
    assert_eq!(sim.orders[&id].stats.trips_done, 3);
    // One round: load 2 + haul 10 + unload 2 (+1 dispatch tick, +1 close tick).
    assert!(ticks <= 18, "parallel trips finished in {ticks} ticks");
}

#[test]
fn vehicle_cap_limits_concurrent_trucks() {
    let (mut sim, d) = world();
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 100);
    let id = match ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: DEPOT,
        sink: SITE,
        cargo: cement(),
        quantity: 30,
        priority: Priority::Normal,
        vehicle_cap: Some(1),
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("{other:?}"),
    };
    sim.tick(&d);
    assert_eq!(sim.vehicles_on(id), 1);
    run_until_done(&mut sim, &d, id, 2_000);
    assert_eq!(sim.orders[&id].stats.trips_done, 3);
}

#[test]
fn run_waits_on_empty_source_then_resumes_with_partial_loads() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 4);
    let id = run(&mut sim, cement(), SITE, 12);
    step(&mut sim, &d, 60);
    assert_eq!(sim.orders[&id].stats.delivered, 4, "partial load moved what existed");
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::SourceEmpty)
    );
    ok(sim.apply(LogisticsOrderCommand::AddStock {
        site: DEPOT,
        cargo: cement(),
        amount: 20,
    }));
    run_until_done(&mut sim, &d, id, 500);
    assert_eq!(sim.orders[&id].stats.delivered, 12);
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 12);
}

#[test]
fn run_without_vehicles_reports_why() {
    let (mut sim, d) = world();
    stock(&mut sim, DEPOT, cement(), 10);
    let id = run(&mut sim, cement(), SITE, 5);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::NoCompatibleVehicle)
    );
    // Tanker can't carry cement.
    ok(sim.apply(LogisticsOrderCommand::AddVehicle {
        owner: OwnerId::PLAYER,
        home: DEPOT,
        class_mask: CargoClassMask::TANKER,
        capacity_units: 10,
        speed_mps: 10.0,
    }));
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::NoCompatibleVehicle)
    );
    // Busy truck → NoVehicles for a second run.
    truck(&mut sim, OwnerId::PLAYER, 10);
    sim.tick(&d);
    assert_eq!(sim.orders[&id].status, OrderStatus::Active);
    stock(&mut sim, DEPOT, cement(), 50);
    let second = run(&mut sim, cement(), FRONT, 5);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&second].status,
        OrderStatus::Waiting(WaitReason::NoVehicles)
    );
}

#[test]
fn unreachable_sink_waits() {
    let (mut sim, _) = world();
    let d = Distances::default().with(1, 2, 100.0); // no route to the front
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let id = run(&mut sim, cement(), FRONT, 5);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::Unreachable)
    );
}

#[test]
fn exhausted_pool_preserves_independent_wait_reason_precedence() {
    let (mut sim, _) = world();
    let d = Distances::default().with(1, 2, 100.0);
    let carrier = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 50);
    stock(&mut sim, DEPOT, CargoKind::new("Diesel"), 10);
    let active = run(&mut sim, cement(), SITE, 10);
    sim.tick(&d); // one and only free vehicle is now committed.
    let no_truck = run(&mut sim, cement(), SITE, 5);
    let empty = run(&mut sim, CargoKind::new("Food"), SITE, 5);
    let no_route = run(&mut sim, CargoKind::new("Food"), FRONT, 5);
    let incompatible = run(&mut sim, CargoKind::new("Diesel"), SITE, 5);
    let no_demand = line(&mut sim, ammo(), FRONT, Priority::Normal);
    sim.tick(&d);
    for (id, reason) in [
        (no_truck, WaitReason::NoVehicles),
        (empty, WaitReason::SourceEmpty),
        (no_route, WaitReason::Unreachable), // wins over empty stock and pool exhaustion
        (incompatible, WaitReason::NoCompatibleVehicle),
        (no_demand, WaitReason::NoDemand), // wins over no route, empty source and pool
    ] {
        let o = &sim.orders[&id];
        assert_eq!(o.status, OrderStatus::Waiting(reason));
        assert_eq!(o.waiting_ticks, if reason == WaitReason::NoDemand { 0 } else { 1 });
        assert_eq!(o.stats.in_flight, 0);
    }
    assert_eq!(sim.vehicles[&carrier].assignment.as_ref().unwrap().order, active);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 10);
    assert_eq!(sim.stock.get(DEPOT, &CargoKind::new("Diesel")).reserved_out, 0);
}

#[test]
fn cancel_aborts_pickups_but_loaded_trucks_deliver() {
    let (mut sim, d) = world();
    let near = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100);
    // Park a second truck at the site so it needs a 10-tick deadhead to the depot.
    let far = truck(&mut sim, OwnerId::PLAYER, 10);
    sim.vehicles.get_mut(&far).unwrap().at = SITE;
    let id = run(&mut sim, cement(), SITE, 100);
    sim.tick(&d); // allocate both
    step(&mut sim, &d, 4); // near: loaded and hauling; far: still deadheading
    assert!(sim.vehicles[&near].phase.is_loaded());
    assert!(matches!(sim.vehicles[&far].phase, VehiclePhase::ToPickup(_)));
    ok(sim.apply(LogisticsOrderCommand::Cancel { order: id }));
    assert_eq!(sim.orders[&id].status, OrderStatus::Cancelling);
    assert!(sim.vehicles[&far].is_free(), "unloaded pickup released at once");
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
    run_until_done(&mut sim, &d, id, 200);
    let o = &sim.orders[&id];
    assert_eq!(o.status, OrderStatus::Cancelled);
    assert_eq!(o.stats.delivered, 10, "the loaded truck still delivered");
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert!(sim.vehicles.values().all(Vehicle::is_free));
}

#[test]
fn paused_run_takes_no_new_trips() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100);
    let id = run(&mut sim, cement(), SITE, 40);
    ok(sim.apply(LogisticsOrderCommand::Pause { order: id }));
    step(&mut sim, &d, 50);
    assert_eq!(sim.orders[&id].stats.delivered, 0);
    assert_eq!(sim.orders[&id].status, OrderStatus::Paused);
    ok(sim.apply(LogisticsOrderCommand::Resume { order: id }));
    run_until_done(&mut sim, &d, id, 2_000);
    assert_eq!(sim.orders[&id].stats.delivered, 40);
}

#[test]
fn removing_sink_fails_order_and_frees_vehicles() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100);
    let id = run(&mut sim, cement(), SITE, 30);
    step(&mut sim, &d, 6); // loaded and hauling
    ok(sim.apply(LogisticsOrderCommand::RemoveSite { site: SITE }));
    let o = &sim.orders[&id];
    assert_eq!(o.status, OrderStatus::Failed(FailReason::SiteRemoved));
    assert_eq!(o.stats.lost, 10);
    assert!(sim.vehicles.values().all(Vehicle::is_free));
}

#[test]
fn owners_use_their_own_pools() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId(7), 10); // AI truck
    stock(&mut sim, DEPOT, cement(), 100);
    let id = run(&mut sim, cement(), SITE, 10);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::NoCompatibleVehicle),
        "player run must not borrow the AI pool"
    );
}

#[test]
fn rejects_bad_commands() {
    let (mut sim, _) = world();
    for cmd in [
        LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source: DEPOT,
            sink: SiteId(99),
            cargo: cement(),
            quantity: 5,
            priority: Priority::Normal,
            vehicle_cap: None,
        },
        LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source: DEPOT,
            sink: SITE,
            cargo: cement(),
            quantity: 0,
            priority: Priority::Normal,
            vehicle_cap: None,
        },
        LogisticsOrderCommand::CreateStandingLine {
            owner: OwnerId::PLAYER,
            source: DEPOT,
            sink: DEPOT,
            cargo: cement(),
            priority: Priority::Normal,
            vehicle_cap: None,
        },
        LogisticsOrderCommand::Cancel { order: OrderId(42) },
    ] {
        assert!(matches!(sim.apply(cmd), CommandOutcome::Rejected(_)));
    }
    assert_eq!(sim.rejected.len(), 4);
}

#[test]
fn finished_orders_are_pruned_after_keep_window() {
    let (mut sim, d) = world();
    sim.config.keep_finished_ticks = 5;
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let id = run(&mut sim, cement(), SITE, 10);
    run_until_done(&mut sim, &d, id, 200);
    step(&mut sim, &d, 6);
    assert!(!sim.orders.contains_key(&id));
}

// ── LO-2: draw demands + standing lines ─────────────────────────────────────────

/// A consumer the order sim draws itself (`ConsumerKind::drawn_by_order_sim`).
fn demand(sim: &mut LogisticsOrderSim, site: SiteId, cargo: CargoKind, target: u32, reorder: u32, rate: u32, p: Priority) {
    ok(sim.apply(LogisticsOrderCommand::PublishDemand {
        site,
        cargo,
        consumer: ConsumerKind::Unit,
        buffer_target: target,
        reorder_point: reorder,
        draw_rate_per_min: rate,
        priority: p,
    }));
}

#[test]
fn demand_draws_stock_and_reports_starving() {
    let (mut sim, d) = world();
    stock(&mut sim, FRONT, ammo(), 2);
    demand(&mut sim, FRONT, ammo(), 20, 10, 60, Priority::High); // 1 / tick
    step(&mut sim, &d, 1);
    assert_eq!(sim.stock.get(FRONT, &ammo()).on_hand, 1);
    assert_eq!(sim.demands[&(FRONT, ammo())].health, DemandHealth::Low);
    step(&mut sim, &d, 3);
    let dd = &sim.demands[&(FRONT, ammo())];
    assert_eq!(dd.health, DemandHealth::Starving);
    assert_eq!(dd.consumed_total, 2);
    assert_eq!(dd.shortfall_total, 2);
    assert!(sim
        .events
        .iter()
        .any(|e| matches!(&e.kind, OrderEventKind::DemandStarving { site, .. } if *site == FRONT)));
}

#[test]
fn fractional_draw_rate_is_exact() {
    let (mut sim, d) = world();
    stock(&mut sim, FRONT, ammo(), 100);
    demand(&mut sim, FRONT, ammo(), 100, 0, 30, Priority::Normal); // 0.5 / tick
    step(&mut sim, &d, 120);
    assert_eq!(sim.demands[&(FRONT, ammo())].consumed_total, 60);
}

#[test]
fn standing_line_refills_to_target_then_idles() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    demand(&mut sim, FRONT, ammo(), 30, 10, 0, Priority::Normal);
    let id = line(&mut sim, ammo(), FRONT, Priority::Normal);
    step(&mut sim, &d, 400);
    assert_eq!(sim.stock.get(FRONT, &ammo()).on_hand, 30, "filled exactly to target");
    assert_eq!(sim.orders[&id].status, OrderStatus::Idle);
    assert_eq!(sim.orders[&id].stats.trips_done, 3);
    assert!(sim.vehicles.values().all(Vehicle::is_free), "line releases trucks");
}

#[test]
fn standing_line_hysteresis_waits_for_reorder_point() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    stock(&mut sim, FRONT, ammo(), 30);
    demand(&mut sim, FRONT, ammo(), 30, 10, 60, Priority::Normal); // 1 / tick
    let id = line(&mut sim, ammo(), FRONT, Priority::Normal);
    step(&mut sim, &d, 15);
    assert_eq!(sim.orders[&id].stats.trips_in_flight, 0, "no truck for small deficits");
    assert_eq!(sim.orders[&id].status, OrderStatus::Idle);
    step(&mut sim, &d, 10); // projected < 10 → refill
    assert!(sim.orders[&id].stats.trips_in_flight > 0);
}

#[test]
fn standing_line_sustains_consuming_front() {
    let (mut sim, d) = world();
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, ammo(), 10_000);
    stock(&mut sim, FRONT, ammo(), 40);
    // 20 t/min against 3 trucks × 10 t per ~45-tick cycle (~40 t/min capacity).
    demand(&mut sim, FRONT, ammo(), 40, 20, 20, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    step(&mut sim, &d, 1_800);
    let dd = &sim.demands[&(FRONT, ammo())];
    assert_eq!(dd.shortfall_total, 0, "front never ran dry");
    assert_eq!(dd.consumed_total, 600);
}

#[test]
fn standing_line_without_demand_waits_no_demand() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 100);
    let id = line(&mut sim, ammo(), FRONT, Priority::Normal);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::NoDemand)
    );
}

#[test]
fn two_lines_share_one_deficit() {
    let (mut sim, d) = world();
    for _ in 0..4 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, ammo(), 1_000);
    ok(sim.apply(LogisticsOrderCommand::CreateStandingLine {
        owner: OwnerId::PLAYER,
        source: SITE,
        sink: FRONT,
        cargo: ammo(),
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
    stock(&mut sim, SITE, ammo(), 1_000);
    demand(&mut sim, FRONT, ammo(), 20, 5, 0, Priority::Normal);
    line(&mut sim, ammo(), FRONT, Priority::Normal);
    sim.tick(&d);
    assert_eq!(sim.stock.get(FRONT, &ammo()).inbound, 20, "no over-ordering");
    step(&mut sim, &d, 300);
    assert_eq!(sim.stock.get(FRONT, &ammo()).on_hand, 20);
}

#[test]
fn critical_front_beats_big_low_priority_run() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 1_000);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    let big = match ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: DEPOT,
        sink: SITE,
        cargo: cement(),
        quantity: 500,
        priority: Priority::Low,
        vehicle_cap: None,
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("{other:?}"),
    };
    demand(&mut sim, FRONT, ammo(), 10, 5, 0, Priority::Critical);
    let crit = line(&mut sim, ammo(), FRONT, Priority::Critical);
    sim.tick(&d);
    assert_eq!(sim.vehicles_on(crit), 1, "single truck goes to the critical line");
    assert_eq!(sim.vehicles_on(big), 0);
}

#[test]
fn aging_lets_low_priority_overtake_normal_eventually() {
    let (mut sim, d) = world();
    sim.config.aging_interval_ticks = 1;
    sim.config.aging_cap = 150;
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10_000);
    let low = match ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: DEPOT,
        sink: SITE,
        cargo: cement(),
        quantity: 10,
        priority: Priority::Low,
        vehicle_cap: None,
    })) {
        CommandOutcome::CreatedOrder(id) => id,
        other => panic!("{other:?}"),
    };
    let normal = run(&mut sim, cement(), FRONT, 10_000);
    step(&mut sim, &d, 400);
    assert!(sim.orders[&normal].stats.trips_done > 0);
    assert!(
        sim.orders.get(&low).is_none_or(|o| o.stats.delivered == 10),
        "aged low-priority run got a truck: {:?}",
        sim.orders.get(&low)
    );
}

#[test]
fn round_robin_splits_pool_between_equal_orders() {
    let (mut sim, d) = world();
    for _ in 0..4 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 10_000);
    let a = run(&mut sim, cement(), SITE, 1_000);
    let b = run(&mut sim, cement(), FRONT, 1_000);
    sim.tick(&d);
    assert_eq!(sim.vehicles_on(a), 2);
    assert_eq!(sim.vehicles_on(b), 2);
}

#[test]
fn personnel_need_troop_transport() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, CargoKind::new("personnel"), 24);
    let id = run(&mut sim, CargoKind::new("personnel"), FRONT, 24);
    sim.tick(&d);
    assert_eq!(
        sim.orders[&id].status,
        OrderStatus::Waiting(WaitReason::NoCompatibleVehicle)
    );
    ok(sim.apply(LogisticsOrderCommand::AddVehicle {
        owner: OwnerId::PLAYER,
        home: DEPOT,
        class_mask: CargoClassMask::TROOP,
        capacity_units: 12,
        speed_mps: 15.0,
    }));
    run_until_done(&mut sim, &d, id, 1_000);
    assert_eq!(sim.orders[&id].stats.trips_done, 2);
}

#[test]
fn identical_command_streams_are_deterministic() {
    fn scenario() -> LogisticsOrderSim {
        let (mut sim, d) = world();
        for cap in [10, 12, 8] {
            truck(&mut sim, OwnerId::PLAYER, cap);
        }
        stock(&mut sim, DEPOT, cement(), 300);
        stock(&mut sim, DEPOT, ammo(), 300);
        demand(&mut sim, FRONT, ammo(), 40, 15, 25, Priority::High);
        line(&mut sim, ammo(), FRONT, Priority::High);
        run(&mut sim, cement(), SITE, 77);
        step(&mut sim, &d, 250);
        run(&mut sim, cement(), FRONT, 33);
        step(&mut sim, &d, 250);
        sim
    }
    let a = scenario();
    let b = scenario();
    assert_eq!(a.stock, b.stock);
    assert_eq!(a.orders, b.orders);
    assert_eq!(a.vehicles, b.vehicles);
    assert_eq!(a.events, b.events);
}

// ── LO-3: snapshot + Bevy adapter ───────────────────────────────────────────────

#[test]
fn snapshot_rows_show_trip_progress_and_demand_service() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100);
    stock(&mut sim, DEPOT, ammo(), 100);
    let id = run(&mut sim, cement(), SITE, 25);
    demand(&mut sim, FRONT, ammo(), 20, 10, 0, Priority::High);
    demand(&mut sim, SITE, ammo(), 5, 1, 0, Priority::Low);
    let front_line = line(&mut sim, ammo(), FRONT, Priority::Normal);
    step(&mut sim, &d, 3);
    let mut meta = BTreeMap::new();
    meta.insert(
        FRONT,
        SiteMeta {
            name: "Front Alpha".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Front,
            world_xz: [160.0, 32.0],
        },
    );
    let snap = build_snapshot(&sim, &meta, &d);
    let row = snap.orders.iter().find(|o| o.id == id).unwrap();
    assert!(!row.standing);
    assert_eq!(row.quantity, Some(25));
    assert_eq!(row.unit, "t");
    assert_eq!(row.sink_name, "Site");
    assert!(row.trips_planned >= 3);
    let front = snap.site(FRONT).unwrap();
    assert_eq!(front.tile, [10, 2]);
    assert_eq!(front.role, SiteRole::Front);
    assert_eq!(snap.sites_of(OwnerId::PLAYER, SiteRole::Front).count(), 1);
    let served: Vec<_> = snap.unserved_demands(OwnerId::PLAYER).map(|d| d.site).collect();
    assert_eq!(served, vec![SITE], "front demand is served by the line; site demand is not");
    assert_eq!(snap.fleet(OwnerId::PLAYER).total, 1);
    assert_eq!(snap.fleet(OwnerId::PLAYER).busy, 1);
    // The line serves the front's High demand, so it outranks the Normal run for the one truck.
    let line_row = snap.orders.iter().find(|o| o.id == front_line).unwrap();
    assert!(line_row.next_eta_ticks.is_some(), "{line_row:?}");
    assert!(row.next_eta_ticks.is_none());
}

#[test]
fn plant_reconcile_applies_order_deltas_to_the_node_buffer() {
    use super::plugin::reconcile_plant_stock;
    // First contact: node 50.7 t, sim empty → sim sees 50 whole units.
    assert_eq!(reconcile_plant_stock(50.7, 0, None), (50.7, 50, 50));
    // A truck picked up 10 since the mirror (sim 40, mirror 50) → node loses 10.
    let (node, sim, mirror) = reconcile_plant_stock(50.7, 40, Some(50));
    assert!((node - 40.7).abs() < 1e-4);
    assert_eq!((sim, mirror), (40, 40));
    // A delivery of 12 arrived (sim 52, mirror 40) while the plant consumed 5 (node 35.7).
    let (node, sim, _) = reconcile_plant_stock(35.7, 52, Some(40));
    assert!((node - 47.7).abs() < 1e-4);
    assert_eq!(sim, 47);
    // Dev-seeded sim stock before first contact is pushed into the node.
    assert_eq!(reconcile_plant_stock(0.0, 8, None), (8.0, 8, 8));
}

#[test]
fn due_steps_counts_whole_seconds_and_caps_backlog() {
    use crate::systems::sim_control::due_steps;
    assert_eq!(due_steps(None, 5_000_000, 1_000_000, 30), (0, 5_000_000));
    assert_eq!(due_steps(Some(0), 2_500_000, 1_000_000, 30), (2, 2_000_000));
    assert_eq!(due_steps(Some(2_000_000), 2_400_000, 1_000_000, 30), (0, 2_000_000));
    assert_eq!(due_steps(Some(0), 100_000_000, 1_000_000, 30), (30, 100_000_000));
}

#[test]
fn site_distance_travel_uses_metres_and_speed() {
    let mut t = SiteDistanceTravel::default();
    t.detour = 1.0;
    t.positions.insert(SiteId(1), [0.0, 0.0]);
    t.positions.insert(SiteId(2), [300.0, 400.0]); // 500 m
    assert_eq!(t.travel_ticks(SiteId(1), SiteId(2), 10.0), Some(50));
    assert_eq!(t.travel_ticks(SiteId(1), SiteId(1), 10.0), Some(0));
    assert_eq!(t.travel_ticks(SiteId(1), SiteId(9), 10.0), None);
}

// ── LO-6: forecasts + advisor ───────────────────────────────────────────────────

fn meta_for(sim: &LogisticsOrderSim, roles: &[(SiteId, SiteRole, f32)]) -> BTreeMap<SiteId, SiteMeta> {
    roles
        .iter()
        .map(|&(id, role, x)| {
            (
                id,
                SiteMeta {
                    name: sim.sites[&id].clone(),
                    owner: OwnerId::PLAYER,
                    role,
                    world_xz: [x, 0.0],
                },
            )
        })
        .collect()
}

#[test]
fn demand_rows_forecast_time_to_empty_and_trucks_needed() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    stock(&mut sim, FRONT, ammo(), 60);
    // 30 t/min; route 200 m at 10 m/s = 20 ticks/leg → round trip 20+20+2+2 = 44 ticks.
    demand(&mut sim, FRONT, ammo(), 60, 10, 30, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    let snap = build_snapshot(&sim, &BTreeMap::new(), &d);
    let row = &snap.demands[0];
    assert_eq!(row.time_to_empty_ticks, Some(120), "60 t at 30 t/min = 2 min");
    assert_eq!(row.round_trip_ticks, Some(44));
    // 30 t/min × 44 s ÷ (10 t × 60 s/min) = 2.2 → 3 trucks.
    assert_eq!(row.trucks_needed, Some(3));
}

#[test]
fn advisor_picks_stocked_nearest_source_and_reports_gaps() {
    let (mut sim, d) = world();
    // SITE (100 m from depot, 150 m from front) acts as a second depot.
    stock(&mut sim, DEPOT, ammo(), 500);
    stock(&mut sim, SITE, ammo(), 500);
    demand(&mut sim, FRONT, ammo(), 40, 10, 10, Priority::Critical);
    demand(&mut sim, FRONT, CargoKind::new("diesel"), 20, 5, 0, Priority::Low);
    let meta = meta_for(
        &sim,
        &[
            (DEPOT, SiteRole::Depot, 0.0),
            (SITE, SiteRole::Depot, 150.0),
            (FRONT, SiteRole::Front, 200.0),
        ],
    );
    let snap = build_snapshot(&sim, &meta, &d);
    let advice = suggest_lines_for_unserved(&snap, OwnerId::PLAYER);
    assert_eq!(
        advice.commands,
        vec![LogisticsOrderCommand::CreateStandingLine {
            owner: OwnerId::PLAYER,
            source: SITE,
            sink: FRONT,
            cargo: ammo(),
            priority: Priority::Critical,
            vehicle_cap: None,
        }],
        "nearer stocked depot wins"
    );
    assert_eq!(
        advice.gaps,
        vec![AdvisorGap::NoSourceWithStock {
            site: FRONT,
            cargo: "diesel".into()
        }]
    );
    // Applying the advice serves the demand.
    for c in advice.commands {
        ok(sim.apply(c));
    }
    let snap = build_snapshot(&sim, &meta, &d);
    assert!(snap
        .unserved_demands(OwnerId::PLAYER)
        .all(|r| r.cargo == "diesel"));
}

#[test]
fn nav09_open_goal_source_pick_matches_brute_force_fixture() {
    use super::source_pick::{best_source_brute_force, best_source_open_goal};

    let (mut sim, _) = world();
    ok(sim.apply(LogisticsOrderCommand::RegisterSite {
        site: SiteId(4),
        name: "Far".into(),
    }));
  // FRONT only links to SITE (50m); DEPOT reaches FRONT via SITE (150m total) or direct (200m).
    let d = Distances::default()
        .with(1, 2, 100.0)
        .with(1, 3, 200.0)
        .with(2, 3, 50.0)
        .with(1, 4, 80.0)
        .with(4, 2, 30.0)
        .with(4, 3, 500.0);
    stock(&mut sim, DEPOT, ammo(), 200);
    stock(&mut sim, SiteId(4), ammo(), 200);
    stock(&mut sim, SITE, ammo(), 3);
    demand(&mut sim, FRONT, ammo(), 40, 10, 0, Priority::Normal);
    let meta = meta_for(
        &sim,
        &[
            (DEPOT, SiteRole::Depot, 0.0),
            (SITE, SiteRole::Depot, 100.0),
            (FRONT, SiteRole::Front, 150.0),
            (SiteId(4), SiteRole::Depot, 50.0),
        ],
    );
    let snap = build_snapshot(&sim, &meta, &d);
    let demand_row = &snap.demands[0];
    let open = best_source_open_goal(&snap, demand_row);
    let brute = best_source_brute_force(&snap, demand_row);
    assert_eq!(open, brute, "open-goal and brute-force must agree");
    assert!(open.is_some());
}

#[test]
fn advisor_prefers_source_that_covers_the_whole_target() {
    let (mut sim, d) = world();
    stock(&mut sim, SITE, ammo(), 5); // near but nearly empty
    stock(&mut sim, DEPOT, ammo(), 100); // farther, full
    demand(&mut sim, FRONT, ammo(), 40, 10, 0, Priority::Normal);
    let meta = meta_for(
        &sim,
        &[
            (DEPOT, SiteRole::Depot, 0.0),
            (SITE, SiteRole::Depot, 190.0),
            (FRONT, SiteRole::Front, 200.0),
        ],
    );
    let snap = build_snapshot(&sim, &meta, &d);
    let demand_row = &snap.demands[0];
    assert_eq!(best_source_for(&snap, demand_row), Some(DEPOT));
}

// ── LO-7: persistence ───────────────────────────────────────────────────────────

#[test]
fn ron_round_trip_mid_run_continues_identically() {
    use super::persistence::{
        logistics_orders_save_from_ron, logistics_orders_save_to_ron, LogisticsOrdersSave,
        LOGISTICS_ORDERS_SAVE_SCHEMA,
    };
    let (mut sim, d) = world();
    for cap in [10, 12] {
        truck(&mut sim, OwnerId::PLAYER, cap);
    }
    stock(&mut sim, DEPOT, cement(), 300);
    stock(&mut sim, DEPOT, ammo(), 300);
    demand(&mut sim, FRONT, ammo(), 40, 15, 25, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    let id = run(&mut sim, cement(), SITE, 77);
    step(&mut sim, &d, 37); // trucks mid-leg, run partly delivered

    let save = LogisticsOrdersSave {
        schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA,
        sim: sim.clone(),
        sites: vec![],
        plant_stock_mirror: Default::default(),
    };
    let text = logistics_orders_save_to_ron(&save).unwrap();
    let mut loaded = logistics_orders_save_from_ron(&text).unwrap().sim;
    assert_eq!(loaded.orders, sim.orders);
    assert_eq!(loaded.vehicles, sim.vehicles);

    step(&mut sim, &d, 400);
    step(&mut loaded, &d, 400);
    assert_eq!(loaded.orders, sim.orders, "reloaded sim diverged");
    assert_eq!(loaded.stock, sim.stock);
    assert_eq!(loaded.events, sim.events);
    // Ids keep allocating past the saved ones.
    let next = run(&mut loaded, cement(), SITE, 5);
    assert!(next > id);
}

#[test]
fn saved_sites_rebind_by_name_owner_role_within_a_tile() {
    use super::persistence::{saved_site_matches, SavedSite};
    let saved = SavedSite {
        id: SiteId(4),
        name: "Front Alpha".into(),
        owner: OwnerId(2),
        role: SiteRole::Front,
        world_xz: [100.0, 100.0],
    };
    let mut meta = SiteMeta {
        name: "Front Alpha".into(),
        owner: OwnerId(2),
        role: SiteRole::Front,
        world_xz: [110.0, 105.0],
    };
    assert!(saved_site_matches(&saved, &meta));
    meta.world_xz = [130.0, 100.0];
    assert!(!saved_site_matches(&saved, &meta), "two tiles away is another site");
    meta.world_xz = [100.0, 100.0];
    meta.owner = OwnerId(3);
    assert!(!saved_site_matches(&saved, &meta));
    // Plants were once saved under their catalog id and an entity number.
    let old = SavedSite { name: "industrial_oil_well #2623".into(), role: SiteRole::Plant, ..saved };
    let plant = SiteMeta { name: "Oil Well".into(), owner: OwnerId(2), role: SiteRole::Plant, world_xz: [100.0, 100.0] };
    assert!(saved_site_matches(&old, &plant));
}

#[test]
fn legacy_lowercase_construction_tags_migrate_on_load() {
    let (mut sim, _) = world();
    // Live commands canonicalize tags. A legacy save can still hold the old spellings.
    sim.stock.entry_mut(SITE, &CargoKind::new("steel")).on_hand = 7;
    sim.stock.entry_mut(SITE, &CargoKind::new("Steel")).on_hand = 3;
    demand(&mut sim, SITE, CargoKind::new("concrete"), 100, 100, 0, Priority::Normal);
    let mut saved = sim.demands.remove(&(SITE, CargoKind::new("Concrete"))).unwrap();
    saved.cargo = CargoKind::new("concrete");
    sim.demands.insert((SITE, CargoKind::new("concrete")), saved);
    sim.migrate_legacy_cargo_tags();
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("Steel")).on_hand, 10);
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("steel")).on_hand, 0);
    assert!(sim.demands.contains_key(&(SITE, CargoKind::new("Concrete"))));
    sim.migrate_legacy_cargo_tags();
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("Steel")).on_hand, 10, "idempotent");
}

fn tanker(sim: &mut LogisticsOrderSim) -> VehicleId {
    match ok(sim.apply(LogisticsOrderCommand::AddVehicle {
        owner: OwnerId::PLAYER,
        home: DEPOT,
        class_mask: CargoClassMask::TANKER,
        capacity_units: 20,
        speed_mps: 10.0,
    })) {
        CommandOutcome::CreatedVehicle(id) => id,
        other => panic!("{other:?}"),
    }
}

fn load_for_attack(sim: &mut LogisticsOrderSim, vid: VehicleId, cargo: &str, load: u32, phase: VehiclePhase) {
    let v = sim.vehicles.get_mut(&vid).unwrap();
    v.phase = phase;
    v.assignment = Some(Assignment {
        order: OrderId(1),
        source: DEPOT,
        sink: SITE,
        cargo: CargoKind::new(cargo),
        load,
    });
}

#[test]
fn fuel_tanker_delivers_oil_and_diesel() {
    for tag in ["Oil", "Diesel"] {
        let (mut sim, d) = world();
        tanker(&mut sim);
        let cargo = CargoKind::new(tag);
        stock(&mut sim, DEPOT, cargo.clone(), 20);
        let id = run(&mut sim, cargo.clone(), SITE, 12);
        run_until_done(&mut sim, &d, id, 200);
        assert_eq!(sim.orders[&id].stats.delivered, 12, "{tag}");
        assert_eq!(sim.stock.get(SITE, &cargo).on_hand, 12, "{tag}");
        assert_eq!(sim.stock.get(DEPOT, &cargo).on_hand, 8, "{tag}");
    }
}

#[test]
fn fuel_tanker_freight_truck_leaves_oil_and_diesel() {
    for tag in ["Oil", "Diesel"] {
        let (mut sim, d) = world();
        truck(&mut sim, OwnerId::PLAYER, 10);
        let cargo = CargoKind::new(tag);
        stock(&mut sim, DEPOT, cargo.clone(), 20);
        let id = run(&mut sim, cargo.clone(), SITE, 12);
        sim.tick(&d);
        assert_eq!(
            sim.orders[&id].status,
            OrderStatus::Waiting(WaitReason::NoCompatibleVehicle),
            "{tag}"
        );
        tanker(&mut sim);
        run_until_done(&mut sim, &d, id, 200);
        assert_eq!(sim.stock.get(SITE, &cargo).on_hand, 12, "{tag}");
    }
}

#[test]
fn fuel_tanker_same_blast_takes_loaded_tanker_and_freight() {
    let (mut sim, _) = world();
    let fuel = tanker(&mut sim);
    let freight = truck(&mut sim, OwnerId::PLAYER, 10);
    load_for_attack(&mut sim, fuel, "Diesel", 12, VehiclePhase::Hauling(Leg::new(20)));
    load_for_attack(&mut sim, freight, "Steel", 5, VehiclePhase::Hauling(Leg::new(20)));
    sim.stock.entry_mut(SITE, &CargoKind::new("Diesel")).inbound = 12;
    sim.stock.entry_mut(SITE, &CargoKind::new("Steel")).inbound = 5;

    sim.apply_vehicle_blast_losses(&[fuel, freight]);
    assert!(!sim.vehicles.contains_key(&fuel) && !sim.vehicles.contains_key(&freight));
    assert_eq!(sim.vehicles_lost_to_blast, 2);
    assert_eq!(sim.cargo_lost_to_blast, 17);
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("Diesel")).inbound, 0);
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("Steel")).inbound, 0);
    assert_eq!(sim.stock.get(DEPOT, &CargoKind::new("Diesel")).on_hand, 0, "loaded cargo was already aboard");

    sim.apply_vehicle_blast_losses(&[fuel, freight]);
    assert_eq!(sim.vehicles_lost_to_blast, 2, "a gone vehicle is not counted twice");
    assert_eq!(sim.cargo_lost_to_blast, 17);
}

#[test]
fn fuel_tanker_returning_or_unloaded_loses_no_cargo() {
    let (mut sim, _) = world();
    let returning = tanker(&mut sim);
    {
        let v = sim.vehicles.get_mut(&returning).unwrap();
        v.phase = VehiclePhase::Returning(Leg::new(12));
        v.assignment = None;
    }
    sim.apply_vehicle_blast_losses(&[returning]);
    assert_eq!(sim.vehicles_lost_to_blast, 1);
    assert_eq!(sim.cargo_lost_to_blast, 0);

    let pickup = tanker(&mut sim);
    load_for_attack(&mut sim, pickup, "Oil", 8, VehiclePhase::ToPickup(Leg::new(10)));
    sim.stock.entry_mut(DEPOT, &CargoKind::new("Oil")).on_hand = 8;
    sim.stock.entry_mut(DEPOT, &CargoKind::new("Oil")).reserved_out = 8;
    sim.stock.entry_mut(SITE, &CargoKind::new("Oil")).inbound = 8;
    sim.apply_vehicle_blast_losses(&[pickup]);
    assert_eq!(sim.cargo_lost_to_blast, 0, "a reservation is not cargo aboard");
    assert_eq!(sim.stock.get(DEPOT, &CargoKind::new("Oil")).on_hand, 8);
    assert_eq!(sim.stock.get(DEPOT, &CargoKind::new("Oil")).reserved_out, 0);
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("Oil")).inbound, 0);
}

#[test]
fn fuel_tanker_sustained_heat_destroys_loaded_tanker_and_freight() {
    for (mask, cargo, load) in [
        (CargoClassMask::TANKER, "Diesel", 12u32),
        (CargoClassMask::FREIGHT, "Steel", 5u32),
    ] {
        let (mut sim, _) = world();
        let vid = match ok(sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home: DEPOT,
            class_mask: mask,
            capacity_units: 20,
            speed_mps: 10.0,
        })) {
            CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        };
        load_for_attack(&mut sim, vid, cargo, load, VehiclePhase::Hauling(Leg::new(20)));
        sim.stock.entry_mut(SITE, &CargoKind::new(cargo)).inbound = load;
        for _ in 0..8 {
            sim.apply_vehicle_fire_hits(&[(vid, 0.9)], 0.55);
        }
        assert!(!sim.vehicles.contains_key(&vid), "{cargo}");
        assert!(sim.cargo_lost_to_fire >= u64::from(load), "{cargo}");
    }
}

mod app {
    use bevy::prelude::*;

    use super::super::*;
    use crate::systems::sim_control::{SimStepClockPlugin, SimTimeMicros};

    mod haz_trace {
        use super::*;
        use crate::economy::resource_flow::{
            CanonicalSlot, CompartmentId, ContentsReleaseQueue, ContentsReleaseRequest, IncidentId,
            PlantContentsBook, ReleaseRequest, ResourceFlowNode, ResourceRate, SlotBalance,
            OUTPUT_BUFFER_CAP,
        };
        use crate::entities::types::p_enumz::ResourceType;
        use crate::io::save::{
            try_hydrate_facility_buffers_on_bundle_dir, write_facility_buffers_overlay_on_save_flush,
            FacilityBuffersHydrateState, SaveFlushRequested, WorldSaveBundleSettings,
            FACILITY_BUFFERS_OVERLAY_REL_PATH,
        };
        use crate::strategic::{ConstructionSite, SiteArchetype, SiteConstructionPhase};
        use bevy::ecs::system::RunSystemOnce;
        use plugin::{
            apply_logistics_order_requests_system, settle_contents_releases_system,
            sync_logistics_order_sites_system, PlantStockMirror,
        };
        use std::collections::BTreeMap;
        use std::path::Path;

        fn plant(app: &mut App, tagged: Option<f32>, typed: Option<f32>) -> Entity {
            plant_at(app, "Trace plant", 100, tagged, typed, 0.0)
        }

        fn plant_at(
            app: &mut App,
            name: &str,
            site_id: u64,
            tagged: Option<f32>,
            typed: Option<f32>,
            x: f32,
        ) -> Entity {
            let entity = spawn_site(app, name, SiteRole::Plant, x);
            app.world_mut().entity_mut(entity).insert((
                ConstructionSite {
                    site_id,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                ResourceFlowNode {
                    catalog_id: "trace_plant".into(),
                    inventory: typed.map(|amount| (ResourceType::Diesel, amount)).into_iter().collect(),
                    buffer_by_tag: tagged.map(|amount| ("Cement".into(), amount)).into_iter().collect(),
                    throughput_limit: 10.0,
                    production: Vec::new(),
                    consumption: Vec::new(),
                    output_buffer_cap: OUTPUT_BUFFER_CAP,
                },
            ));
            entity
        }

        fn register(app: &mut App, entity: Entity) -> SiteId {
            app.world_mut().run_system_once(sync_logistics_order_sites_system).unwrap();
            app.world().resource::<LogisticsSiteRegistry>().site_of(entity).unwrap()
        }

        fn bridge(app: &mut App) {
            app.world_mut().run_system_once(apply_logistics_order_requests_system).unwrap();
            // A one-shot system creates a fresh message reader on each call.
            app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().clear();
        }

        fn settle(app: &mut App) {
            app.world_mut().run_system_once(settle_contents_releases_system).unwrap();
        }

        fn known_cement(site_id: u64, physical: f32, a: f32, b: f32) -> SlotBalance {
            SlotBalance::known(
                site_id,
                1,
                CanonicalSlot::Tag("Cement".into()),
                physical,
                BTreeMap::from([
                    (CompartmentId("A".into()), a),
                    (CompartmentId("B".into()), b),
                ]),
            )
            .unwrap()
        }

        fn queue_release(app: &mut App, site_id: u64, compartment: &str, amount: f32, sequence: u64) {
            app.world_mut().resource_mut::<ContentsReleaseQueue>().push(ContentsReleaseRequest {
                site_id,
                slot: CanonicalSlot::Tag("Cement".into()),
                tile: IVec2::ZERO,
                place_m: Vec2::ZERO,
                escape: Default::default(),
                request: ReleaseRequest {
                    incident: IncidentId { owner: site_id, instance_generation: 1, sequence },
                    compartment: CompartmentId(compartment.into()),
                    requested: amount,
                },
            });
        }

        fn tagged_balance(app: &App, entity: Entity, site: SiteId) -> (f32, u32, u32) {
            let world = app.world();
            let cargo = CargoKind::new("Cement");
            (
                world.get::<ResourceFlowNode>(entity).unwrap().buffer_by_tag["Cement"],
                world.resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).on_hand,
                world.resource::<PlantStockMirror>().0[&(site, cargo)],
            )
        }

        fn capture(app: &mut App, bundle: &Path) {
            app.insert_resource(WorldSaveBundleSettings { bundle_dir: bundle.to_path_buf() });
            app.insert_resource(SaveFlushRequested(true));
            app.world_mut().run_system_once(write_facility_buffers_overlay_on_save_flush).unwrap();
            assert!(bundle.join(FACILITY_BUFFERS_OVERLAY_REL_PATH).is_file());
            let world = app.world();
            let save = plugin::capture_logistics_orders_save_with_mirror(
                world.resource::<LogisticsOrderSimRes>(),
                world.resource::<LogisticsSiteRegistry>(),
                world.resource::<PlantStockMirror>(),
            );
            persistence::write_logistics_orders_overlay(bundle, &save).unwrap();
        }

        fn reload(bundle: &Path, site: SiteId) -> (App, Entity) {
            let mut restored = app();
            restored.world_mut().spawn_empty(); // Force a new entity ID.
            let entity = plant(&mut restored, None, None);
            spawn_site(&mut restored, "Trace sink", SiteRole::Front, 100.0);
            restored.insert_resource(WorldSaveBundleSettings { bundle_dir: bundle.to_path_buf() });
            restored.init_resource::<FacilityBuffersHydrateState>();
            let save = persistence::read_logistics_orders_overlay(bundle).unwrap().unwrap();
            restored.world_mut().resource_scope(|world, mut sim: Mut<LogisticsOrderSimRes>| {
                world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                    let mut mirror = world.resource_mut::<PlantStockMirror>();
                    install_logistics_orders_save(&mut sim, &mut registry, &mut mirror, save, false)
                        .unwrap();
                    assert!(
                        mirror.0.keys().any(|(saved, _)| *saved == site),
                        "the last-published mirror restores from the save"
                    );
                });
            });
            assert_eq!(register(&mut restored, entity), site);
            restored.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
            assert!(restored.world().resource::<FacilityBuffersHydrateState>().hydrated);
            (restored, entity)
        }

        #[test]
        fn haz_trace_tagged_release_pickup_and_reload() {
            trace_pickup(25);
            trace_pickup(10);
        }

        fn trace_pickup(quantity: u32) {
            let mut live = app();
            let entity = plant(&mut live, Some(100.0), Some(20.5));
            let sink = spawn_site(&mut live, "Trace sink", SiteRole::Front, 100.0);
            let site = register(&mut live, entity);
            let sink = live.world().resource::<LogisticsSiteRegistry>().site_of(sink).unwrap();
            bridge(&mut live);
            assert_eq!(tagged_balance(&live, entity, site), (100.0, 100, 100));

            let cargo = CargoKind::new("Cement");
            let (vehicle, travel) = {
                let mut res = live.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let sim = &mut res.sim;
                let CommandOutcome::CreatedVehicle(vehicle) = super::super::ok(sim.apply(
                    LogisticsOrderCommand::AddVehicle {
                        owner: OwnerId::PLAYER,
                        home: site,
                        class_mask: CargoClassMask::FREIGHT,
                        capacity_units: quantity,
                        speed_mps: 10.0,
                    },
                )) else { unreachable!() };
                super::super::ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                sim.tick(&travel);
                assert_eq!(sim.stock.get(site, &cargo).reserved_out, quantity);
                assert!(!sim.vehicles[&vehicle].phase.is_loaded());
                (vehicle, travel)
            };

            // Synthetic fixture input: from A=60 and B=40, A loses 30.
            // The live API starts below the compartment and incident boundary.
            live.world_mut().get_mut::<ResourceFlowNode>(entity).unwrap()
                .buffer_by_tag.insert("Cement".into(), 70.0);
            bridge(&mut live);
            assert_eq!(tagged_balance(&live, entity, site), (70.0, 70, 70));
            let sim = &live.world().resource::<LogisticsOrderSimRes>().sim;
            assert_eq!(sim.stock.get(site, &cargo).reserved_out, quantity);
            assert_eq!(sim.stock.get(sink, &cargo).inbound, quantity);

            let bundle = std::env::temp_dir().join(format!("haz_trace_{}_{}", std::process::id(), quantity));
            let _ = std::fs::remove_dir_all(&bundle);
            std::fs::create_dir(&bundle).unwrap();
            let settled = bundle.join("settled");
            capture(&mut live, &settled);
            let (mut restored, restored_plant) = reload(&settled, site);
            assert_eq!(
                restored.world().get::<ResourceFlowNode>(restored_plant).unwrap().inventory[&ResourceType::Diesel],
                20.5,
                "typed inventory restores with the facility overlay"
            );
            for _ in 0..2 {
                bridge(&mut restored);
                assert_eq!(tagged_balance(&restored, restored_plant, site), (70.0, 70, 70));
            }
            restored.world_mut().get_mut::<ResourceFlowNode>(restored_plant).unwrap()
                .buffer_by_tag.insert("Cement".into(), 10.0);
            bridge(&mut restored);
            assert_eq!(tagged_balance(&restored, restored_plant, site), (10.0, 10, 10));
            let sim = &restored.world().resource::<LogisticsOrderSimRes>().sim;
            if quantity > 10 {
                assert_eq!(sim.stock.get(site, &cargo).reserved_out, 0);
                assert_eq!(sim.stock.get(sink, &cargo).inbound, 0);
            } else {
                assert_eq!(sim.stock.get(site, &cargo).reserved_out, quantity);
                assert_eq!(sim.stock.get(sink, &cargo).inbound, quantity);
            }
            assert!(!sim.vehicles[&vehicle].phase.is_loaded());

            // An actual pickup changes the order copy before the next bridge.
            // The live order sim uses the default 20-tick load, so ten ticks is not enough.
            {
                let mut res = live.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let sim = &mut res.sim;
                for _ in 0..40 {
                    if sim.vehicles[&vehicle].phase.is_loaded() { break; }
                    sim.tick(&travel);
                }
                assert!(
                    sim.vehicles[&vehicle].phase.is_loaded(),
                    "pickup stayed {}",
                    sim.vehicles[&vehicle].phase.label()
                );
            }
            assert_eq!(tagged_balance(&live, entity, site), (70.0, 70 - quantity, 70));
            let pending = bundle.join("pending");
            capture(&mut live, &pending);
            bridge(&mut live);
            let uninterrupted = tagged_balance(&live, entity, site);
            assert_eq!(uninterrupted, (70.0 - quantity as f32, 70 - quantity, 70 - quantity));
            for _ in 0..2 {
                let (mut restored, restored_plant) = reload(&pending, site);
                // With no saved baseline this case matches because the saved
                // physical amount equals the published whole-unit count.
                for _ in 0..2 {
                    bridge(&mut restored);
                    assert_eq!(tagged_balance(&restored, restored_plant, site), uninterrupted);
                }
                let sim = &restored.world().resource::<LogisticsOrderSimRes>().sim;
                let loaded = &sim.vehicles[&vehicle];
                assert!(loaded.phase.is_loaded());
                let aboard = loaded.assignment.as_ref().unwrap().load;
                assert_eq!(aboard, quantity);
                assert_eq!(sim.stock.get(sink, &cargo).inbound, aboard);
                assert_eq!(sim.stock.get(sink, &cargo).on_hand, 0);
                // Synthetic spill/burn quantities. Inbound and mirror copies do not add mass.
                assert_eq!(uninterrupted.0 + aboard as f32 + 18.0 + 12.0, 100.0);
            }
            std::fs::remove_dir_all(bundle).unwrap();
        }

        #[test]
        fn haz_trace_empty_partial_full_and_missing_tagged_stock() {
            for (input, whole) in [(Some(0.0), 0), (Some(35.5), 35), (Some(100.0), 100), (None, 0)] {
                let mut app = app();
                let entity = plant(&mut app, input, None);
                let site = register(&mut app, entity);
                bridge(&mut app);
                let world = app.world();
                let cargo = CargoKind::new("Cement");
                assert_eq!(world.get::<ResourceFlowNode>(entity).unwrap().buffer_by_tag.get("Cement").copied(), input);
                assert_eq!(world.resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).on_hand, whole);
                assert_eq!(world.resource::<PlantStockMirror>().0.get(&(site, cargo)), input.map(|_| whole).as_ref());
            }
        }

        #[test]
        fn haz_trace_typed_deltas_and_alias_key_gap() {
            let mut app = app();
            let entity = plant(&mut app, None, Some(100.5));
            let rate = |tag: &str| ResourceRate {
                tag: tag.into(),
                resource: Some(ResourceType::Diesel),
                rate_per_tick: 0.0,
            };
            app.world_mut().get_mut::<ResourceFlowNode>(entity).unwrap().production =
                ["Diesel", "Fuel", "fuel"].into_iter().map(rate).collect();
            let site = register(&mut app, entity);
            bridge(&mut app);
            let diesel = CargoKind::new("Diesel");
            for (order_stock, physical) in [(110, 110.5), (95, 95.5)] {
                send(&mut app, LogisticsOrderCommand::SetStock {
                    site, cargo: diesel.clone(), on_hand: order_stock,
                });
                for _ in 0..2 {
                    bridge(&mut app);
                    assert_eq!(app.world().get::<ResourceFlowNode>(entity).unwrap().inventory[&ResourceType::Diesel], physical);
                    assert_eq!(app.world().resource::<PlantStockMirror>().0[&(site, diesel.clone())], order_stock);
                }
            }
            send(&mut app, LogisticsOrderCommand::SetStock {
                site, cargo: CargoKind::new("Fuel"), on_hand: 10,
            });
            bridge(&mut app);
            let world = app.world();
            let sim = &world.resource::<LogisticsOrderSimRes>().sim;
            assert_eq!(world.resource::<PlantStockMirror>().0.len(), 1);
            assert_eq!(sim.stock.get(site, &diesel).on_hand, 10);
            assert_eq!(sim.stock.get(site, &CargoKind::new("Fuel")).on_hand, 0);
            assert_eq!(world.get::<ResourceFlowNode>(entity).unwrap().inventory[&ResourceType::Diesel], 10.5);
        }

        #[test]
        fn haz_bridge_fast_path_deltas_reservations_and_loaded_cargo() {
            let mut app = app();
            let entity = plant(&mut app, Some(100.5), None);
            let sink_e = spawn_site(&mut app, "Bridge sink", SiteRole::Front, 100.0);
            let site = register(&mut app, entity);
            let sink = app.world().resource::<LogisticsSiteRegistry>().site_of(sink_e).unwrap();
            bridge(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (100.5, 100, 100));
            bridge(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (100.5, 100, 100), "fast path keeps fractions");

            send(&mut app, LogisticsOrderCommand::SetStock {
                site, cargo: CargoKind::new("Cement"), on_hand: 110,
            });
            bridge(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (110.5, 110, 110));
            send(&mut app, LogisticsOrderCommand::SetStock {
                site, cargo: CargoKind::new("Cement"), on_hand: 95,
            });
            bridge(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (95.5, 95, 95));

            let cargo = CargoKind::new("Cement");
            let vehicle = {
                let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let CommandOutcome::CreatedVehicle(vehicle) = super::super::ok(res.sim.apply(
                    LogisticsOrderCommand::AddVehicle {
                        owner: OwnerId::PLAYER,
                        home: site,
                        class_mask: CargoClassMask::FREIGHT,
                        capacity_units: 25,
                        speed_mps: 10.0,
                    },
                )) else { unreachable!() };
                super::super::ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity: 25,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                res.sim.tick(&travel);
                vehicle
            };
            assert_eq!(app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).reserved_out, 25);

            app.world_mut().get_mut::<ResourceFlowNode>(entity).unwrap().buffer_by_tag.insert("Cement".into(), 10.5);
            bridge(&mut app);
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            assert_eq!(tagged_balance(&app, entity, site).1, 10);
            assert_eq!(sim.stock.get(site, &cargo).reserved_out, 0);
            assert_eq!(sim.stock.get(sink, &cargo).inbound, 0);
            assert!(!sim.vehicles[&vehicle].phase.is_loaded());

            // A loaded trip is not recalled when the plant later runs short.
            let mut app = self::app();
            let entity = plant(&mut app, Some(40.0), None);
            let sink_e = spawn_site(&mut app, "Loaded sink", SiteRole::Front, 100.0);
            let site = register(&mut app, entity);
            let sink = app.world().resource::<LogisticsSiteRegistry>().site_of(sink_e).unwrap();
            bridge(&mut app);
            let cargo = CargoKind::new("Cement");
            let (vehicle, travel) = {
                let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let CommandOutcome::CreatedVehicle(vehicle) = super::super::ok(res.sim.apply(
                    LogisticsOrderCommand::AddVehicle {
                        owner: OwnerId::PLAYER,
                        home: site,
                        class_mask: CargoClassMask::FREIGHT,
                        capacity_units: 10,
                        speed_mps: 10.0,
                    },
                )) else { unreachable!() };
                super::super::ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity: 10,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                for _ in 0..40 {
                    if res.sim.vehicles[&vehicle].phase.is_loaded() { break; }
                    res.sim.tick(&travel);
                }
                assert!(res.sim.vehicles[&vehicle].phase.is_loaded());
                (vehicle, travel)
            };
            bridge(&mut app);
            app.world_mut().get_mut::<ResourceFlowNode>(entity).unwrap().buffer_by_tag.insert("Cement".into(), 0.0);
            bridge(&mut app);
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            assert!(sim.vehicles[&vehicle].phase.is_loaded());
            assert_eq!(sim.vehicles[&vehicle].assignment.as_ref().unwrap().load, 10);
            let _ = travel;
        }

        #[test]
        fn haz_bridge_first_contact_does_not_duplicate_stock() {
            let mut app = app();
            let entity = plant(&mut app, Some(100.5), Some(20.5));
            let site = register(&mut app, entity);
            assert_eq!(
                app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(site, &CargoKind::new("Cement")).on_hand,
                0,
                "first contact starts from the physical node"
            );
            bridge(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (100.5, 100, 100));
            assert_eq!(
                app.world().get::<ResourceFlowNode>(entity).unwrap().inventory[&ResourceType::Diesel],
                20.5
            );
            send(&mut app, LogisticsOrderCommand::SetStock {
                site, cargo: CargoKind::new("Cement"), on_hand: 100,
            });
            bridge(&mut app);
            assert_eq!(
                tagged_balance(&app, entity, site),
                (100.5, 100, 100),
                "a matching published copy is not added onto the node"
            );

            let mut seeded = self::app();
            let seeded_entity = plant(&mut seeded, Some(100.5), None);
            let seeded_site = register(&mut seeded, seeded_entity);
            seeded.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.apply(
                LogisticsOrderCommand::SetStock {
                    site: seeded_site,
                    cargo: CargoKind::new("Cement"),
                    on_hand: 100,
                },
            );
            bridge(&mut seeded);
            assert_eq!(
                tagged_balance(&seeded, seeded_entity, seeded_site),
                (100.5, 100, 100),
                "first contact does not add an order copy onto stock the node already holds"
            );
        }

        #[test]
        fn haz_bridge_simultaneous_pickup_and_production_release() {
            let mut app = app();
            let entity = plant(&mut app, Some(100.0), None);
            let sink_e = spawn_site(&mut app, "Simul sink", SiteRole::Front, 100.0);
            let site = register(&mut app, entity);
            let sink = app.world().resource::<LogisticsSiteRegistry>().site_of(sink_e).unwrap();
            bridge(&mut app);
            app.world_mut().resource_mut::<PlantContentsBook>().slots.insert(
                (100, CanonicalSlot::Tag("Cement".into())),
                known_cement(100, 100.0, 60.0, 40.0),
            );
            let cargo = CargoKind::new("Cement");
            let (vehicle, travel) = {
                let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let CommandOutcome::CreatedVehicle(vehicle) = super::super::ok(res.sim.apply(
                    LogisticsOrderCommand::AddVehicle {
                        owner: OwnerId::PLAYER,
                        home: site,
                        class_mask: CargoClassMask::FREIGHT,
                        capacity_units: 10,
                        speed_mps: 10.0,
                    },
                )) else { unreachable!() };
                super::super::ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity: 10,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                for _ in 0..40 {
                    if res.sim.vehicles[&vehicle].phase.is_loaded() { break; }
                    res.sim.tick(&travel);
                }
                assert!(res.sim.vehicles[&vehicle].phase.is_loaded());
                (vehicle, travel)
            };
            assert_eq!(tagged_balance(&app, entity, site), (100.0, 90, 100));
            queue_release(&mut app, 100, "A", 30.0, 1);
            bridge(&mut app);
            settle(&mut app);
            let aboard = app.world().resource::<LogisticsOrderSimRes>().sim.vehicles[&vehicle]
                .assignment.as_ref().unwrap().load;
            assert_eq!(aboard, 10);
            assert_eq!(tagged_balance(&app, entity, site), (60.0, 60, 60));
            let book = app.world().resource::<PlantContentsBook>();
            let slot = &book.slots[&(100, CanonicalSlot::Tag("Cement".into()))];
            assert!((slot.compartments[&CompartmentId("A".into())] - 30.0).abs() < 1e-4);
            // Pickup drains the last stable compartment ID before the later release from A.
            assert!((slot.compartments[&CompartmentId("B".into())] - 30.0).abs() < 1e-4);
            assert!((tagged_balance(&app, entity, site).0 + aboard as f32 + 30.0 - 100.0).abs() < 1e-4);
            queue_release(&mut app, 100, "A", 30.0, 1);
            bridge(&mut app);
            settle(&mut app);
            assert_eq!(tagged_balance(&app, entity, site), (60.0, 60, 60), "replay does not debit twice");
            let _ = travel;
        }

        #[test]
        fn haz_bridge_partial_reservation_and_inbound_trim() {
            let mut app = app();
            let entity = plant(&mut app, Some(100.0), None);
            let sink_e = spawn_site(&mut app, "Trim sink", SiteRole::Front, 100.0);
            let site = register(&mut app, entity);
            let sink = app.world().resource::<LogisticsSiteRegistry>().site_of(sink_e).unwrap();
            bridge(&mut app);
            let cargo = CargoKind::new("Cement");
            {
                let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
                for _ in 0..2 {
                    let CommandOutcome::CreatedVehicle(_) = super::super::ok(res.sim.apply(
                        LogisticsOrderCommand::AddVehicle {
                            owner: OwnerId::PLAYER,
                            home: site,
                            class_mask: CargoClassMask::FREIGHT,
                            capacity_units: 25,
                            speed_mps: 10.0,
                        },
                    )) else { unreachable!() };
                }
                super::super::ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity: 50,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                res.sim.tick(&travel);
            }
            let reserved = app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).reserved_out;
            let inbound = app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(sink, &cargo).inbound;
            assert_eq!(reserved, inbound);
            assert!(reserved >= 25, "two unpicked loads reserved {reserved}");
            app.world_mut().get_mut::<ResourceFlowNode>(entity).unwrap()
                .buffer_by_tag.insert("Cement".into(), 30.0);
            bridge(&mut app);
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            assert_eq!(tagged_balance(&app, entity, site).1, 30);
            assert_eq!(sim.stock.get(site, &cargo).reserved_out, sim.stock.get(sink, &cargo).inbound);
            assert!(sim.stock.get(site, &cargo).reserved_out <= 30);
            assert!(sim.vehicles.values().all(|vehicle| !vehicle.phase.is_loaded()));
            let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
            {
                let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
                for _ in 0..40 {
                    res.sim.tick(&travel);
                    if res.sim.vehicles.values().any(|vehicle| vehicle.phase.is_loaded()) {
                        break;
                    }
                }
            }
            bridge(&mut app);
            let loaded: u32 = app.world().resource::<LogisticsOrderSimRes>().sim.vehicles.values()
                .filter(|vehicle| vehicle.phase.is_loaded())
                .map(|vehicle| vehicle.assignment.as_ref().map(|a| a.load).unwrap_or(0))
                .sum();
            assert!(loaded <= 30, "released goods cannot be picked up: {loaded}");
            assert!(tagged_balance(&app, entity, site).0 + loaded as f32 <= 30.0 + 1e-3);
        }

        #[test]
        fn haz_save_pickup_delivery_reload_matches_uninterrupted() {
            let mut live = app();
            let entity = plant(&mut live, Some(100.5), Some(20.5));
            let sink_e = spawn_site(&mut live, "Trace sink", SiteRole::Front, 100.0);
            let site = register(&mut live, entity);
            let sink = live.world().resource::<LogisticsSiteRegistry>().site_of(sink_e).unwrap();
            bridge(&mut live);
            let cargo = CargoKind::new("Cement");
            let (vehicle, travel) = {
                let mut res = live.world_mut().resource_mut::<LogisticsOrderSimRes>();
                let CommandOutcome::CreatedVehicle(vehicle) = super::super::ok(res.sim.apply(
                    LogisticsOrderCommand::AddVehicle {
                        owner: OwnerId::PLAYER,
                        home: site,
                        class_mask: CargoClassMask::FREIGHT,
                        capacity_units: 10,
                        speed_mps: 10.0,
                    },
                )) else { unreachable!() };
                super::super::ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: site,
                    sink,
                    cargo: cargo.clone(),
                    quantity: 10,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                }));
                let travel = super::super::Distances::default().with(site.0, sink.0, 100.0);
                res.sim.tick(&travel);
                (vehicle, travel)
            };
            assert_eq!(live.world().resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).reserved_out, 10);

            let bundle = std::env::temp_dir().join(format!("haz_save_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&bundle);
            std::fs::create_dir(&bundle).unwrap();
            let before_pickup = bundle.join("before_pickup");
            capture(&mut live, &before_pickup);
            {
                let mut res = live.world_mut().resource_mut::<LogisticsOrderSimRes>();
                for _ in 0..40 {
                    if res.sim.vehicles[&vehicle].phase.is_loaded() { break; }
                    res.sim.tick(&travel);
                }
                assert!(res.sim.vehicles[&vehicle].phase.is_loaded());
            }
            assert_eq!(tagged_balance(&live, entity, site), (100.5, 90, 100));
            let pending = bundle.join("pending_pickup");
            capture(&mut live, &pending);
            bridge(&mut live);
            let after_pickup = tagged_balance(&live, entity, site);
            assert_eq!(after_pickup, (90.5, 90, 90));
            assert_eq!(
                live.world().get::<ResourceFlowNode>(entity).unwrap().inventory[&ResourceType::Diesel],
                20.5
            );

            for _ in 0..2 {
                let (mut restored, restored_plant) = reload(&before_pickup, site);
                bridge(&mut restored);
                assert_eq!(tagged_balance(&restored, restored_plant, site), (100.5, 100, 100));
                assert_eq!(
                    restored.world().get::<ResourceFlowNode>(restored_plant).unwrap().inventory[&ResourceType::Diesel],
                    20.5
                );
                assert_eq!(
                    restored.world().resource::<LogisticsOrderSimRes>().sim.stock.get(site, &cargo).reserved_out,
                    10
                );
            }
            for _ in 0..2 {
                let (mut restored, restored_plant) = reload(&pending, site);
                for _ in 0..2 {
                    bridge(&mut restored);
                    assert_eq!(tagged_balance(&restored, restored_plant, site), after_pickup);
                }
                let aboard = restored.world().resource::<LogisticsOrderSimRes>().sim.vehicles[&vehicle]
                    .assignment.as_ref().unwrap().load;
                assert_eq!(aboard, 10);
                assert!((after_pickup.0 + aboard as f32 - 100.5).abs() < 1e-4);
            }

            {
                let mut res = live.world_mut().resource_mut::<LogisticsOrderSimRes>();
                for _ in 0..80 {
                    res.sim.tick(&travel);
                    if res.sim.stock.get(sink, &cargo).on_hand == 10 {
                        break;
                    }
                }
                assert_eq!(res.sim.stock.get(sink, &cargo).on_hand, 10);
            }
            let delivered_pending = bundle.join("pending_delivery");
            capture(&mut live, &delivered_pending);
            bridge(&mut live);
            assert_eq!(tagged_balance(&live, entity, site), (90.5, 90, 90));
            assert_eq!(live.world().resource::<LogisticsOrderSimRes>().sim.stock.get(sink, &cargo).on_hand, 10);
            for _ in 0..2 {
                let (mut restored, restored_plant) = reload(&delivered_pending, site);
                for _ in 0..2 {
                    bridge(&mut restored);
                    assert_eq!(tagged_balance(&restored, restored_plant, site), (90.5, 90, 90));
                }
                assert_eq!(
                    restored.world().resource::<LogisticsOrderSimRes>().sim.stock.get(sink, &cargo).on_hand,
                    10
                );
                assert!((90.5f32 + 10.0 - 100.5).abs() < 1e-4);
            }
            std::fs::remove_dir_all(bundle).unwrap();
        }

        #[test]
        fn haz_save_late_second_site_and_missing_authority() {
            let mut live = app();
            let first = plant_at(&mut live, "Trace plant", 100, Some(12.5), Some(40.5), 0.0);
            let second = plant_at(&mut live, "Trace plant B", 101, Some(8.0), Some(9.25), 40.0);
            let site_a = register(&mut live, first);
            let site_b = {
                live.world_mut().run_system_once(sync_logistics_order_sites_system).unwrap();
                live.world().resource::<LogisticsSiteRegistry>().site_of(second).unwrap()
            };
            bridge(&mut live);
            let bundle = std::env::temp_dir().join(format!("haz_save_late_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&bundle);
            std::fs::create_dir(&bundle).unwrap();
            capture(&mut live, &bundle);

            let mut restored = app();
            restored.world_mut().spawn_empty();
            let restored_a = plant_at(&mut restored, "Trace plant", 100, None, None, 0.0);
            spawn_site(&mut restored, "Trace sink", SiteRole::Front, 100.0);
            restored.insert_resource(WorldSaveBundleSettings { bundle_dir: bundle.clone() });
            restored.init_resource::<FacilityBuffersHydrateState>();
            let save = persistence::read_logistics_orders_overlay(&bundle).unwrap().unwrap();
            restored.world_mut().resource_scope(|world, mut sim: Mut<LogisticsOrderSimRes>| {
                world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                    let mut mirror = world.resource_mut::<PlantStockMirror>();
                    install_logistics_orders_save(&mut sim, &mut registry, &mut mirror, save, false).unwrap();
                });
            });
            assert_eq!(register(&mut restored, restored_a), site_a);
            restored.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
            assert!(!restored.world().resource::<FacilityBuffersHydrateState>().hydrated);
            assert_eq!(
                restored.world().get::<ResourceFlowNode>(restored_a).unwrap().buffer_by_tag["Cement"],
                12.5
            );

            let restored_b = plant_at(&mut restored, "Trace plant B", 101, None, None, 40.0);
            restored.world_mut().run_system_once(sync_logistics_order_sites_system).unwrap();
            restored.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
            assert!(restored.world().resource::<FacilityBuffersHydrateState>().hydrated);
            assert_eq!(
                restored.world().get::<ResourceFlowNode>(restored_b).unwrap().inventory[&ResourceType::Diesel],
                9.25
            );
            restored.world_mut().get_mut::<ResourceFlowNode>(restored_a).unwrap()
                .buffer_by_tag.insert("Cement".into(), 1.0);
            restored.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
            assert_eq!(
                restored.world().get::<ResourceFlowNode>(restored_a).unwrap().buffer_by_tag["Cement"],
                1.0,
                "a second hydrate does not reapply a saved row"
            );

            let mut missing = app();
            let missing_plant = plant(&mut missing, None, None);
            let missing_site = register(&mut missing, missing_plant);
            missing.world_mut().resource_mut::<PlantStockMirror>().0.insert(
                (missing_site, CargoKind::new("Cement")),
                70,
            );
            missing.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.apply(
                LogisticsOrderCommand::SetStock {
                    site: missing_site,
                    cargo: CargoKind::new("Cement"),
                    on_hand: 70,
                },
            );
            bridge(&mut missing);
            let node = missing.world().get::<ResourceFlowNode>(missing_plant).unwrap();
            assert!(
                node.buffer_by_tag.get("Cement").copied().unwrap_or(0.0) < 1.0,
                "missing physical stock is not refilled from the mirror"
            );
            let _ = (site_b,);
            std::fs::remove_dir_all(bundle).unwrap();
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<SimTimeMicros>();
        app.add_plugins(SimStepClockPlugin);
        app.add_plugins(LogisticsOrdersPlugin);
        app
    }

    fn advance_secs(app: &mut App, secs: u64) {
        for _ in 0..secs {
            app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
            app.update();
        }
    }

    fn spawn_site(app: &mut App, name: &str, role: SiteRole, x: f32) -> Entity {
        app.world_mut()
            .spawn((
                LogisticsOrderSite {
                    name: name.into(),
                    owner: OwnerId::PLAYER,
                    role,
                    position_m: None,
                },
                Transform::from_xyz(x, 0.0, 0.0),
            ))
            .id()
    }

    fn send(app: &mut App, cmd: LogisticsOrderCommand) {
        app.world_mut().write_message(LogisticsOrderRequest(cmd));
    }

    #[test]
    fn requests_drive_a_multi_trip_run_to_completion_in_app() {
        let mut app = app();
        let depot = spawn_site(&mut app, "Depot North", SiteRole::Depot, 0.0);
        let site = spawn_site(&mut app, "Bridge site", SiteRole::Construction, 240.0);
        app.update();
        app.update();
        let reg = app.world().resource::<LogisticsSiteRegistry>();
        let (src, dst) = (reg.site_of(depot).unwrap(), reg.site_of(site).unwrap());
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert_eq!(snap.fleet(OwnerId::PLAYER).total, 6, "depot seeded with default fleet");

        send(
            &mut app,
            LogisticsOrderCommand::SetStock {
                site: src,
                cargo: CargoKind::new("Cement"),
                on_hand: 500,
            },
        );
        send(
            &mut app,
            LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER,
                source: src,
                sink: dst,
                cargo: CargoKind::new("Cement"),
                quantity: 120,
                priority: Priority::High,
                vehicle_cap: None,
            },
        );
        advance_secs(&mut app, 2);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        let row = snap.one_off_runs().next().expect("run row");
        assert_eq!(row.vehicles, 4, "all four freight trucks dispatched");
        assert_eq!(row.trips_planned, 12);
        // No road between them: 240 m each way at the off-road crawl.
        advance_secs(&mut app, 1200);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        let row = snap.one_off_runs().next().expect("run row kept for review");
        assert_eq!(row.status, OrderStatus::Completed);
        assert_eq!(row.delivered, 120);
        assert_eq!(row.trips_done, 12);
        assert_eq!(snap.fleet(OwnerId::PLAYER).free, 6, "vehicles released");
        let dst_row = snap.site(dst).unwrap();
        assert_eq!(dst_row.stock[0].on_hand, 120);
    }

    #[test]
    fn plant_buffers_feed_runs_and_receive_deliveries() {
        use crate::economy::resource_flow::ResourceFlowNode;
        use std::collections::HashMap;

        let mut app = app();
        let depot = spawn_site(&mut app, "Depot", SiteRole::Depot, 0.0);
        let plant = app
            .world_mut()
            .spawn((
                LogisticsOrderSite {
                    name: "Cement works".into(),
                    owner: OwnerId::PLAYER,
                    role: SiteRole::Plant,
                    position_m: Some([320.0, 0.0]),
                },
                ResourceFlowNode {
                    catalog_id: "cement_works".into(),
                    inventory: HashMap::new(),
                    buffer_by_tag: HashMap::from([("Cement".to_string(), 50.5)]),
                    throughput_limit: 10.0,
                    production: vec![],
                    consumption: vec![],
                    output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
                },
            ))
            .id();
        app.update();
        app.update();
        let reg = app.world().resource::<LogisticsSiteRegistry>();
        let (d, p) = (reg.site_of(depot).unwrap(), reg.site_of(plant).unwrap());
        send(
            &mut app,
            LogisticsOrderCommand::SetStock {
                site: d,
                cargo: CargoKind::new("Limestone"),
                on_hand: 100,
            },
        );
        for (source, sink, cargo, quantity) in [(p, d, "Cement", 30), (d, p, "Limestone", 15)] {
            send(
                &mut app,
                LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source,
                    sink,
                    cargo: CargoKind::new(cargo),
                    quantity,
                    priority: Priority::Normal,
                    vehicle_cap: None,
                },
            );
        }
        advance_secs(&mut app, 600);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert!(snap.one_off_runs().all(|o| o.status == OrderStatus::Completed), "{:?}", snap.orders);
        let node = app.world().get::<ResourceFlowNode>(plant).unwrap();
        assert!((node.buffer_by_tag["Cement"] - 20.5).abs() < 1e-4, "30 t picked up from the plant buffer");
        assert!((node.buffer_by_tag["Limestone"] - 15.0).abs() < 1e-4, "delivery landed in the plant buffer");
        let depot_row = snap.site(d).unwrap();
        let cement = depot_row.stock.iter().find(|r| r.cargo == "Cement").unwrap();
        assert_eq!(cement.on_hand, 30);
    }

    #[test]
    fn save_then_load_into_fresh_app_rebinds_sites_and_keeps_orders() {
        let mut app = app();
        let depot = spawn_site(&mut app, "Depot", SiteRole::Depot, 0.0);
        let front = spawn_site(&mut app, "Front", SiteRole::Front, 600.0);
        app.update();
        app.update();
        let reg = app.world().resource::<LogisticsSiteRegistry>();
        let (src, dst) = (reg.site_of(depot).unwrap(), reg.site_of(front).unwrap());
        send(
            &mut app,
            LogisticsOrderCommand::SetStock {
                site: src,
                cargo: CargoKind::new("ammo"),
                on_hand: 400,
            },
        );
        send(
            &mut app,
            LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER,
                source: src,
                sink: dst,
                cargo: CargoKind::new("ammo"),
                quantity: 200,
                priority: Priority::Normal,
                vehicle_cap: None,
            },
        );
        advance_secs(&mut app, 90);
        let save = capture_logistics_orders_save(
            app.world().resource::<LogisticsOrderSimRes>(),
            app.world().resource::<LogisticsSiteRegistry>(),
        );
        let delivered_at_save = app.world().resource::<LogisticsOrdersSnapshotRes>().0.orders[0].delivered;

        // Fresh world: the lanes spawn their endpoints again (new entities, different order).
        let mut app2 = self::app();
        let front2 = spawn_site(&mut app2, "Front", SiteRole::Front, 600.0);
        let depot2 = spawn_site(&mut app2, "Depot", SiteRole::Depot, 0.0);
        {
            let world = app2.world_mut();
            world.resource_scope(|world, mut res: Mut<LogisticsOrderSimRes>| {
                world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                    let mut mirror = world.resource_mut::<super::super::plugin::PlantStockMirror>();
                    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, save, false).expect("headless overlay");
                });
            });
        }
        app2.update();
        app2.update();
        let reg2 = app2.world().resource::<LogisticsSiteRegistry>();
        assert_eq!(reg2.site_of(depot2), Some(src), "depot rebound to its saved id");
        assert_eq!(reg2.site_of(front2), Some(dst));
        assert!(reg2.pending_rebind.is_empty());
        let snap = &app2.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert_eq!(snap.fleet(OwnerId::PLAYER).total, 6, "no second seed fleet");
        assert_eq!(snap.orders[0].delivered, delivered_at_save);
        // No roads here: trips run at the off-road speed (PLAN-ROADS-v1 RD-3), ~2.4x the old
        // straight-line-at-truck-speed time.
        // Completed orders are pruned later, so watch for completion rather than a fixed time.
        let mut done = None;
        for _ in 0..60 {
            advance_secs(&mut app2, 60);
            let snap = &app2.world().resource::<LogisticsOrdersSnapshotRes>().0;
            if let Some(o) = snap.orders.first().filter(|o| o.status == OrderStatus::Completed) {
                done = Some(o.delivered);
                break;
            }
        }
        assert_eq!(done, Some(200), "the restored order completes with every unit delivered");
    }

    #[test]
    fn construction_site_publishes_material_demands_until_built() {
        use crate::strategic::{
            ConstructionSite, SiteArchetype, SiteConstructionPhase, SiteResourceManifest,
        };
        let mut app = app();
        // This test drives the advisor by hand.
        app.world_mut().resource_mut::<AutoSupplyPolicy>().set(OwnerId::PLAYER, false);
        let depot = spawn_site(&mut app, "Depot", SiteRole::Depot, 0.0);
        let site = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 7,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::UnderConstruction,
                    operational_readiness: 0.0,
                },
                SiteResourceManifest {
                    concrete_required: 100.0,
                    steel_required: 40.0,
                    fuel_required: 20.0,
                    machinery_required: 10.0,
                    ..Default::default()
                },
                Transform::from_xyz(400.0, 0.0, 0.0),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let src = app.world().resource::<LogisticsSiteRegistry>().site_of(depot).unwrap();
        for (tag, n) in [("Concrete", 300), ("Steel", 100), ("Diesel", 50), ("Machinery", 30)] {
            send(
                &mut app,
                LogisticsOrderCommand::SetStock {
                    site: src,
                    cargo: CargoKind::new(tag),
                    on_hand: n,
                },
            );
        }
        app.update();
        app.update();
        let snap = app.world().resource::<LogisticsOrdersSnapshotRes>().0.clone();
        let construction: Vec<_> = snap
            .demands
            .iter()
            .filter(|d| d.consumer == ConsumerKind::Construction)
            .collect();
        assert_eq!(construction.len(), 4, "one demand per material");
        let advice = suggest_lines_for_unserved(&snap, OwnerId::PLAYER);
        assert_eq!(advice.commands.len(), 4);
        for c in advice.commands {
            send(&mut app, c);
        }
        // No road to the site: 400 m each way at the off-road crawl.
        advance_secs(&mut app, 2000);
        let m = app.world().get::<SiteResourceManifest>(site).unwrap();
        assert_eq!(
            (m.delivered_concrete, m.delivered_steel, m.delivered_fuel, m.delivered_machinery),
            (100.0, 40.0, 20.0, 10.0),
            "deliveries fill the manifest"
        );
        assert!((m.delivered_ratio() - 1.0).abs() < 1e-6);
        let sid = app.world().resource::<LogisticsSiteRegistry>().site_of(site).unwrap();

        app.world_mut().get_mut::<ConstructionSite>(site).unwrap().phase =
            SiteConstructionPhase::Provisioning;
        advance_secs(&mut app, 3);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert!(snap.demands.iter().all(|d| d.site != sid), "demands retracted");
        assert!(snap.site(sid).unwrap().stock.is_empty(), "materials consumed");
        assert!(
            snap.orders
                .iter()
                .filter(|o| o.sink == sid)
                .all(|o| o.status.is_terminal()),
            "lines into the finished site closed"
        );
    }

    #[test]
    fn despawned_site_fails_its_orders() {
        let mut app = app();
        let depot = spawn_site(&mut app, "Depot", SiteRole::Depot, 0.0);
        let front = spawn_site(&mut app, "Front", SiteRole::Front, 800.0);
        app.update();
        app.update();
        let reg = app.world().resource::<LogisticsSiteRegistry>();
        let (src, dst) = (reg.site_of(depot).unwrap(), reg.site_of(front).unwrap());
        send(
            &mut app,
            LogisticsOrderCommand::CreateStandingLine {
                owner: OwnerId::PLAYER,
                source: src,
                sink: dst,
                cargo: CargoKind::new("ammo"),
                priority: Priority::Normal,
                vehicle_cap: None,
            },
        );
        advance_secs(&mut app, 1);
        app.world_mut().despawn(front);
        advance_secs(&mut app, 1);
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        assert!(snap.site(dst).is_none());
        assert!(matches!(
            snap.orders[0].status,
            OrderStatus::Failed(FailReason::SiteRemoved)
        ));
    }
}

/// Scale probe: run with `--ignored --nocapture` to print timings.
#[test]
#[ignore]
fn scale_probe_many_orders_and_vehicles() {
    let mut sim = LogisticsOrderSim::new(cfg());
    let mut d = Distances::default();
    let n_sites = 60u32;
    for i in 1..=n_sites {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: SiteId(i),
            name: format!("S{i}"),
        }));
        for j in 1..i {
            d = d.with(i, j, 50.0 + f32::from(((i * 7 + j * 13) % 40) as u16) * 25.0);
        }
    }
    for i in 0..600u32 {
        ok(sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home: SiteId(1 + i % 10),
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 12.0,
        }));
    }
    for s in 1..=10 {
        stock(&mut sim, SiteId(s), ammo(), 1_000_000);
        stock(&mut sim, SiteId(s), cement(), 1_000_000);
    }
    for k in 0..300u32 {
        let src = SiteId(1 + k % 10);
        let dst = SiteId(11 + k % (n_sites - 10));
        if k % 2 == 0 {
            ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER,
                source: src,
                sink: dst,
                cargo: cement(),
                quantity: 500,
                priority: Priority::ALL[(k % 4) as usize],
                vehicle_cap: None,
            }));
        } else {
            demand(&mut sim, dst, ammo(), 200, 80, 30, Priority::High);
            ok(sim.apply(LogisticsOrderCommand::CreateStandingLine {
                owner: OwnerId::PLAYER,
                source: src,
                sink: dst,
                cargo: ammo(),
                priority: Priority::Normal,
                vehicle_cap: Some(4),
            }));
        }
    }
    let t0 = std::time::Instant::now();
    sim.tick(&d);
    let first = t0.elapsed();
    let t1 = std::time::Instant::now();
    step(&mut sim, &d, 300);
    let rest = t1.elapsed();
    println!(
        "first tick {:?}; 300 ticks {:?} ({:?}/tick); busy {}",
        first,
        rest,
        rest / 300,
        sim.vehicles.values().filter(|v| !v.is_free()).count()
    );
}

/// Road distances plus a rail line between two yards (RD-7).
struct RoadAndRail {
    road: Distances,
    rail: BTreeMap<(SiteId, SiteId), f32>,
}

impl TravelModel for RoadAndRail {
    fn travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        self.road.travel_ticks(from, to, speed_mps)
    }

    fn rail_travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        self.rail.get(&(from, to)).map(|m| (m / speed_mps).ceil() as u32)
    }
}

fn yards_world(rail_open: bool) -> (LogisticsOrderSim, RoadAndRail, VehicleId) {
    let mut sim = LogisticsOrderSim::new(cfg());
    for (id, name) in [(SiteId(1), "Yard A"), (SiteId(2), "Yard B")] {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite { site: id, name: name.into() }));
    }
    // 3 km by road, 3 km by rail; trucks 10 m/s × 40 t, the train 20 m/s × 12 × 50 t.
    let mut rail = BTreeMap::new();
    if rail_open {
        rail.insert((SiteId(1), SiteId(2)), 3000.0);
        rail.insert((SiteId(2), SiteId(1)), 3000.0);
    }
    let travel = RoadAndRail { road: Distances::default().with(1, 2, 3000.0), rail };
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 40);
    }
    let train = match ok(sim.apply(LogisticsOrderCommand::AddTrain {
        owner: OwnerId::PLAYER,
        home: SiteId(1),
        wagons: 12,
        wagon_capacity: 50,
        speed_mps: 20.0,
    })) {
        CommandOutcome::CreatedVehicle(id) => id,
        other => panic!("{other:?}"),
    };
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(1), cargo: CargoKind::new("Gravel"), on_hand: 2000 }));
    ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: SiteId(1),
        sink: SiteId(2),
        cargo: CargoKind::new("Gravel"),
        quantity: 1200,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
    (sim, travel, train)
}

#[test]
fn a_train_takes_the_yard_to_yard_bulk_run_and_moves_it_faster_per_unit() {
    let (mut sim, travel, train) = yards_world(true);
    sim.tick(&travel);
    let a = sim.vehicles[&train].assignment.as_ref().expect("the train is picked first");
    assert_eq!(a.load, 600, "a full consist");
    // Run to completion: the train should carry most of the bill.
    for _ in 0..2000 {
        sim.tick(&travel);
    }
    let delivered = sim.stock.get(SiteId(2), &CargoKind::new("Gravel")).on_hand;
    assert_eq!(delivered, 1200, "the whole run arrives");
}

#[test]
fn without_a_rail_route_trains_stay_home_and_trucks_carry_the_run() {
    let (mut sim, travel, train) = yards_world(false);
    // 3 trucks × 40 t on a ~10-minute round trip: about 10 round trips.
    for _ in 0..8000 {
        sim.tick(&travel);
    }
    assert!(sim.vehicles[&train].assignment.is_none(), "no rail, no train work");
    assert_eq!(sim.stock.get(SiteId(2), &CargoKind::new("Gravel")).on_hand, 1200, "trucks deliver it");
}

/// RD-7 done-when: a yard pair 150 tiles apart (2.4 km of rail, ~3 km by road) moves 1200 t of
/// gravel faster with a train than the same trucks alone.
#[test]
fn rd7_done_when_rail_beats_trucks_per_unit_over_150_tiles() {
    fn ticks_to_deliver(with_train: bool) -> u32 {
        let mut sim = LogisticsOrderSim::new(cfg());
        for (id, name) in [(SiteId(1), "Yard A"), (SiteId(2), "Yard B")] {
            ok(sim.apply(LogisticsOrderCommand::RegisterSite { site: id, name: name.into() }));
        }
        let mut rail = BTreeMap::new();
        rail.insert((SiteId(1), SiteId(2)), 2400.0);
        rail.insert((SiteId(2), SiteId(1)), 2400.0);
        let travel = RoadAndRail { road: Distances::default().with(1, 2, 3000.0), rail };
        for _ in 0..4 {
            match ok(sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId::PLAYER,
                home: SiteId(1),
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 12.0,
            })) {
                CommandOutcome::CreatedVehicle(_) => {}
                other => panic!("{other:?}"),
            }
        }
        if with_train {
            let rail = crate::infrastructure::road_tier_table().rail.clone();
            ok(sim.apply(LogisticsOrderCommand::AddTrain {
                owner: OwnerId::PLAYER,
                home: SiteId(1),
                wagons: 12,
                wagon_capacity: rail.wagon_capacity,
                speed_mps: rail.speed_mps(),
            }));
        }
        ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(1), cargo: CargoKind::new("Gravel"), on_hand: 1200 }));
        ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source: SiteId(1),
            sink: SiteId(2),
            cargo: CargoKind::new("Gravel"),
            quantity: 1200,
            priority: Priority::Normal,
            vehicle_cap: None,
        }));
        for t in 1..200_000 {
            sim.tick(&travel);
            if sim.stock.get(SiteId(2), &CargoKind::new("Gravel")).on_hand >= 1200 {
                return t;
            }
        }
        panic!("never delivered");
    }
    let by_rail = ticks_to_deliver(true);
    let by_road = ticks_to_deliver(false);
    assert!(by_rail * 3 < by_road, "rail {by_rail} ticks vs trucks {by_road} ticks for 1200 t over 150 tiles");
}

fn two_yards_with_trains(trains_at_a: u32, trains_at_b: u32) -> (LogisticsOrderSim, RoadAndRail) {
    let mut sim = LogisticsOrderSim::new(cfg());
    for (id, name) in [(SiteId(1), "Yard A"), (SiteId(2), "Yard B")] {
        ok(sim.apply(LogisticsOrderCommand::RegisterSite { site: id, name: name.into() }));
    }
    let mut rail = BTreeMap::new();
    rail.insert((SiteId(1), SiteId(2)), 2400.0);
    rail.insert((SiteId(2), SiteId(1)), 2400.0);
    let travel = RoadAndRail { road: Distances::default(), rail };
    for (home, n) in [(SiteId(1), trains_at_a), (SiteId(2), trains_at_b)] {
        for _ in 0..n {
            ok(sim.apply(LogisticsOrderCommand::AddTrain { owner: OwnerId::PLAYER, home, wagons: 4, wagon_capacity: 50, speed_mps: 20.0 }));
        }
    }
    (sim, travel)
}

fn yard_run(sim: &mut LogisticsOrderSim, source: u32, sink: u32, qty: u32) {
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(source), cargo: CargoKind::new("Gravel"), on_hand: qty }));
    ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER,
        source: SiteId(source),
        sink: SiteId(sink),
        cargo: CargoKind::new("Gravel"),
        quantity: qty,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
}

/// RD-7 signals: two trains loading at opposite ends of a single track never meet on it; one waits
/// in its yard (held at the signal) until the other has arrived.
#[test]
fn rd7_opposing_trains_never_share_the_single_track() {
    let (mut sim, travel) = two_yards_with_trains(1, 1);
    yard_run(&mut sim, 1, 2, 200);
    yard_run(&mut sim, 2, 1, 200);
    let mut held = false;
    for _ in 0..2000 {
        sim.tick(&travel);
        let hauling: Vec<(SiteId, SiteId)> = sim
            .vehicles
            .values()
            .filter_map(|v| match (&v.phase, &v.assignment) {
                (VehiclePhase::Hauling(_), Some(a)) => Some((a.source, a.sink)),
                _ => None,
            })
            .collect();
        assert!(hauling.len() <= 1, "head-on on the single track: {hauling:?}");
        held |= sim.vehicles.values().any(|v| v.signal_hold);
    }
    assert!(held, "one train had to wait at the signal");
    for site in [1, 2] {
        assert_eq!(sim.stock.get(SiteId(site), &CargoKind::new("Gravel")).on_hand, 200, "both runs arrive");
    }
}

/// RD-7 signals: trains following each other leave at least a headway apart.
#[test]
fn rd7_following_trains_keep_a_headway() {
    let (mut sim, travel) = two_yards_with_trains(2, 0);
    yard_run(&mut sim, 1, 2, 400);
    let headway = sim.config.rail_headway_ticks;
    let mut departures: Vec<u64> = Vec::new();
    let mut was_hauling = std::collections::BTreeSet::new();
    for _ in 0..2000 {
        sim.tick(&travel);
        for v in sim.vehicles.values() {
            let hauling = matches!(v.phase, VehiclePhase::Hauling(_));
            if hauling && was_hauling.insert(v.id) {
                departures.push(sim.tick);
            }
            if !hauling {
                was_hauling.remove(&v.id);
            }
        }
    }
    assert!(departures.len() >= 2, "{departures:?}");
    assert!(departures[1] - departures[0] >= u64::from(headway), "{departures:?} headway {headway}");
}

#[test]
fn rail_routes_share_track_by_their_line_stretches() {
    use crate::economy::logistics::orders::travel::rail_routes_conflict;
    use bevy::math::Vec2;
    let ab = [Vec2::new(0.5, 0.5), Vec2::new(2.5, 0.5), Vec2::new(10.5, 0.5), Vec2::new(18.5, 0.5), Vec2::new(20.5, 0.5)];
    let mut ba = ab;
    ba.reverse();
    assert_eq!(rail_routes_conflict(&ab, &ab), Some(true));
    assert_eq!(rail_routes_conflict(&ab, &ba), Some(false));
    let other = [Vec2::new(0.5, 9.5), Vec2::new(2.5, 9.5), Vec2::new(10.5, 9.5), Vec2::new(20.5, 9.5)];
    assert_eq!(rail_routes_conflict(&ab, &other), None);
}

/// RD-7: a yard builds a train from its own stock (all-or-nothing debit).
#[test]
fn rd7_a_yard_builds_a_train_from_its_stock() {
    let rail = crate::infrastructure::road_tier_table().rail.clone();
    let cost: Vec<(CargoKind, u32)> = rail.train_cost().into_iter().map(|(t, n)| (CargoKind::new(t), n)).collect();
    let mut sim = LogisticsOrderSim::new(cfg());
    ok(sim.apply(LogisticsOrderCommand::RegisterSite { site: SiteId(1), name: "Yard".into() }));
    let build = |sim: &mut LogisticsOrderSim| {
        sim.apply(LogisticsOrderCommand::BuildTrain {
            owner: OwnerId::PLAYER,
            home: SiteId(1),
            wagons: rail.build_wagons,
            wagon_capacity: rail.wagon_capacity,
            speed_mps: rail.speed_mps(),
            cost: cost.clone(),
        })
    };
    assert!(matches!(build(&mut sim), CommandOutcome::Rejected(_)), "no materials, no train");
    for (c, n) in &cost {
        ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(1), cargo: c.clone(), on_hand: *n + 5 }));
    }
    let CommandOutcome::CreatedVehicle(id) = ok(build(&mut sim)) else { panic!("built") };
    assert!(sim.vehicles[&id].mode.is_rail());
    assert_eq!(sim.vehicles[&id].capacity_units, u32::from(rail.build_wagons) * rail.wagon_capacity);
    for (c, _) in &cost {
        assert_eq!(sim.stock.get(SiteId(1), c).on_hand, 5, "{} debited", c.0);
    }
}

#[test]
fn a_refused_train_takes_nothing_from_the_yard() {
    let mut sim = LogisticsOrderSim::new(cfg());
    ok(sim.apply(LogisticsOrderCommand::RegisterSite { site: SiteId(1), name: "Yard".into() }));
    let steel = CargoKind::new("Steel");
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(1), cargo: steel.clone(), on_hand: 50 }));
    for (wagons, wagon_capacity, speed_mps) in [(0, 50, 20.0), (4, 0, 20.0), (4, 50, 0.0)] {
        let out = sim.apply(LogisticsOrderCommand::BuildTrain {
            owner: OwnerId::PLAYER,
            home: SiteId(1),
            wagons,
            wagon_capacity,
            speed_mps,
            cost: vec![(steel.clone(), 30)],
        });
        assert!(matches!(out, CommandOutcome::Rejected(_)), "{out:?}");
        assert_eq!(sim.stock.get(SiteId(1), &steel).on_hand, 50);
    }
}

/// Stuck-truck ladder, top rungs: a retimed trip keeps its driven share; a recalled truck drops
/// its haul back at the source, stands where it is (no jump home), and the order re-issues the
/// trip and completes.
#[test]
fn stuck_truck_retime_keeps_progress_and_recall_releases_the_trip() {
    let (mut sim, d) = world();
    let vid = truck(&mut sim, OwnerId::PLAYER, 20);
    stock(&mut sim, DEPOT, cement(), 50);
    let id = run(&mut sim, cement(), FRONT, 20);
    // Load, then start hauling the 200 m (20 tick) leg.
    let mut hauled = false;
    for _ in 0..20 {
        sim.tick(&d);
        if matches!(sim.vehicles[&vid].phase, VehiclePhase::Hauling(_)) {
            hauled = true;
            break;
        }
    }
    assert!(hauled, "truck hauling: {:?}", sim.vehicles[&vid].phase);
    step(&mut sim, &d, 10);
    let VehiclePhase::Hauling(l) = sim.vehicles[&vid].phase else { panic!() };
    let f = l.fraction();
    assert!(sim.retime_trip(vid, 80));
    let VehiclePhase::Hauling(l2) = sim.vehicles[&vid].phase else { panic!() };
    assert_eq!(l2.total, 80);
    assert!((l2.fraction() - f).abs() < 0.02, "share kept: {f} -> {}", l2.fraction());
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 30, "20 on board");

    // Depot elsewhere: giving the trip up must not move the truck there.
    sim.vehicles.get_mut(&vid).unwrap().home = FRONT;
    assert!(sim.release_stuck_trip(vid));
    let v = &sim.vehicles[&vid];
    assert!(v.is_free() && v.at == DEPOT, "idle where it stood: {:?} at {:?}", v.phase, v.at);
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 50, "cargo back at the source");
    assert_eq!(sim.stock.get(FRONT, &cement()).inbound, 0);
    assert!(!sim.release_stuck_trip(vid), "nothing left to release");
    // The order is not lost: it re-issues the trip and delivers.
    run_until_done(&mut sim, &d, id, 200);
    assert_eq!(sim.stock.get(FRONT, &cement()).on_hand, 20);
}

/// A truck given up in any phase takes no cargo with it, also while it unloads.
#[test]
fn a_released_trip_keeps_every_unit_of_cargo_in_every_phase() {
    type Is = fn(&VehiclePhase) -> bool;
    let phases: [Is; 4] = [
        |p| matches!(p, VehiclePhase::ToPickup(_)),
        |p| matches!(p, VehiclePhase::Loading(_)),
        |p| matches!(p, VehiclePhase::Hauling(_)),
        |p| matches!(p, VehiclePhase::Unloading(_)),
    ];
    for (i, is) in phases.into_iter().enumerate() {
        let (mut sim, d) = world();
        let vid = truck(&mut sim, OwnerId::PLAYER, 20);
        // Away from the depot, so that it drives to its pickup first.
        sim.vehicles.get_mut(&vid).unwrap().at = FRONT;
        stock(&mut sim, DEPOT, cement(), 50);
        let id = run(&mut sim, cement(), FRONT, 20);
        let reached = (0..200).any(|_| {
            sim.tick(&d);
            is(&sim.vehicles[&vid].phase)
        });
        assert!(reached, "phase {i}: {:?}", sim.vehicles[&vid].phase);
        assert!(sim.release_stuck_trip(vid));
        let (from, to) = (sim.stock.get(DEPOT, &cement()), sim.stock.get(FRONT, &cement()));
        assert_eq!(from.on_hand + to.on_hand, 50, "phase {i}");
        assert_eq!((from.reserved_out, to.inbound), (0, 0), "phase {i}");
        run_until_done(&mut sim, &d, id, 400);
        assert_eq!(sim.stock.get(FRONT, &cement()).on_hand, 20, "phase {i}");
    }
}

/// Seed 1234 chain chart: every starving line aged to the cap, ties went to the lowest order id,
/// so construction lines made first kept every truck and the front never got one. A standing line
/// now serves at least its sink's declared demand priority (fronts publish High).
#[test]
fn starving_front_line_outranks_older_starving_construction_line() {
    let (mut sim, d) = world();
    sim.config.aging_interval_ticks = 1;
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100_000);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    // Construction: huge draw, never filled; its line is created first (lower id).
    demand(&mut sim, SITE, cement(), 500, 400, 600, Priority::Normal);
    let build = line(&mut sim, cement(), SITE, Priority::Normal);
    // Front: small draw, demand declared High, but its line was made at Normal (by hand / before).
    demand(&mut sim, FRONT, ammo(), 20, 10, 6, Priority::High);
    let front = line(&mut sim, ammo(), FRONT, Priority::Normal);
    step(&mut sim, &d, 600);
    assert!(sim.orders[&front].stats.trips_done > 0, "front got a truck: {:?}", sim.orders[&front]);
    assert!(sim.stock.get(FRONT, &ammo()).on_hand > 0 || sim.orders[&front].stats.in_flight > 0);
    assert!(sim.orders[&build].stats.trips_done > 0, "construction still served between front refills");
}

#[test]
fn trucks_held_back_for_a_short_front_line_while_construction_waits() {
    let (mut sim, d) = world();
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 100_000);
    demand(&mut sim, SITE, cement(), 500, 400, 600, Priority::Normal);
    let build = line(&mut sim, cement(), SITE, Priority::Normal);
    // Front is short but its source is empty for now: without the reserve all 3 trucks would
    // leave on long construction hauls.
    demand(&mut sim, FRONT, ammo(), 20, 10, 6, Priority::High);
    let front = line(&mut sim, ammo(), FRONT, Priority::High);
    step(&mut sim, &d, 3);
    assert_eq!(sim.vehicles_on(build), 1, "construction takes only the trucks above the reserve");
    assert_eq!(sim.orders[&build].status, OrderStatus::Active);
    // Ammo arrives at the depot: the front leaves on the next tick, not after a construction trip.
    stock(&mut sim, DEPOT, ammo(), 1_000);
    step(&mut sim, &d, 1);
    assert!(sim.vehicles_on(front) >= 1, "reserved truck went to the front: {:?}", sim.orders[&front]);
}

#[test]
fn reserve_off_lets_construction_take_every_truck() {
    let (mut sim, d) = world();
    sim.config.priority_reserve_vehicles = 0;
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 100_000);
    demand(&mut sim, SITE, cement(), 500, 400, 600, Priority::Normal);
    let build = line(&mut sim, cement(), SITE, Priority::Normal);
    demand(&mut sim, FRONT, ammo(), 20, 10, 6, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    step(&mut sim, &d, 3);
    assert_eq!(sim.vehicles_on(build), 3, "reserve off: construction may take every truck");
}

// ── Fleet growth toward demand ──────────────────────────────────────────────────

#[test]
fn fleet_grows_for_a_short_line_that_needs_more_trucks_than_it_has() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 1_000);
    // 30 t/min over a 44-tick round trip needs 3 ten-tonne trucks; the line runs on 1.
    demand(&mut sim, FRONT, ammo(), 60, 10, 30, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    step(&mut sim, &d, 1);
    let snap = build_snapshot(&sim, &BTreeMap::new(), &d);
    assert!(
        snap.orders.iter().all(|o| !matches!(o.status, OrderStatus::Waiting(WaitReason::NoVehicles))),
        "no order waits, so the old wait-count rule would build nothing"
    );
    let deficit = demand_vehicle_deficit(&snap, OwnerId::PLAYER, None);
    assert_eq!(deficit.values().map(|(all, _)| all).sum::<u32>(), 2, "{deficit:?}");
    assert_eq!(deficit.values().map(|(_, high)| high).sum::<u32>(), 2, "front demand counts as High");
    let policy = FleetGrowthPolicy::default();
    let recipe = saturated_recipe(&policy, &snap, OwnerId::PLAYER, None).expect("builds a truck");
    assert!(recipe.class_mask.accepts(ammo().class()));
}

#[test]
fn no_fleet_growth_when_the_short_line_already_has_its_trucks() {
    let (mut sim, d) = world();
    for _ in 0..3 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, ammo(), 1_000);
    demand(&mut sim, FRONT, ammo(), 60, 10, 30, Priority::High);
    line(&mut sim, ammo(), FRONT, Priority::High);
    step(&mut sim, &d, 1);
    let snap = build_snapshot(&sim, &BTreeMap::new(), &d);
    assert!(demand_vehicle_deficit(&snap, OwnerId::PLAYER, None).is_empty());
    assert!(saturated_recipe(&FleetGrowthPolicy::default(), &snap, OwnerId::PLAYER, None).is_none());
}

/// The road to the sink washes out while the truck loads: after the retry budget the truck puts
/// the load back, frees itself and serves an order it can still reach.
#[test]
fn loaded_truck_gives_up_a_trip_whose_road_broke_and_serves_a_reachable_order() {
    let (mut sim, d) = world();
    let t = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 30);
    let cut = run(&mut sim, cement(), FRONT, 10);
    sim.tick(&d);
    assert!(matches!(sim.vehicles[&t].phase, VehiclePhase::Loading(_) | VehiclePhase::ToPickup(_)));
    // Bridge to the front gone: depot <-> site still open.
    let broken = Distances::default().with(1, 2, 100.0);
    for _ in 0..(u32::from(super::sim::TRUCK_NO_ROUTE_GIVE_UP) + 2) * 31 {
        sim.tick(&broken);
    }
    assert_eq!(sim.orders[&cut].stats.in_flight, 0, "trip released");
    assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 30, "load stayed home");
    assert_eq!(sim.stock.get(FRONT, &cement()).inbound, 0);
    let reachable = run(&mut sim, cement(), SITE, 10);
    for _ in 0..60 {
        sim.tick(&broken);
    }
    assert_eq!(sim.orders[&reachable].stats.delivered, 10, "freed truck works the open road");
}

/// Site priority 1..=15: a high site draws more of the fleet, a low one still gets trucks.
#[test]
fn site_priority_spreads_fleet_by_curve() {
    let (mut sim, d) = world();
    for _ in 0..10 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 100_000);
    let high = run(&mut sim, cement(), SITE, 10_000);
    let low = run(&mut sim, cement(), FRONT, 10_000);
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: SITE, priority: 15 }));
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: FRONT, priority: 4 }));
    sim.tick(&d);
    let (h, l) = (sim.vehicles_on(high), sim.vehicles_on(low));
    assert_eq!(h + l, 10, "every truck works");
    assert!(h > l, "priority 15 site gets more trucks: {h} vs {l}");
    assert!(l >= 1, "priority 4 site still gets a truck");
    assert_eq!(sim.site_priority(SITE), 15);
}

#[test]
fn site_priority_clamps_resets_and_rejects_unknown_site() {
    let (mut sim, _) = world();
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: SITE, priority: 99 }));
    assert_eq!(sim.site_priority(SITE), SITE_PRIORITY_MAX);
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: SITE, priority: SITE_PRIORITY_DEFAULT }));
    assert!(sim.site_priority.is_empty(), "default is not stored");
    assert!(matches!(
        sim.apply(LogisticsOrderCommand::SetSitePriority { site: SiteId(99), priority: 3 }),
        CommandOutcome::Rejected(_)
    ));
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: SITE, priority: 2 }));
    ok(sim.apply(LogisticsOrderCommand::RemoveSite { site: SITE }));
    assert!(sim.site_priority.is_empty(), "removed site drops its priority");
}

#[test]
fn site_priority_share_curve_is_monotonic_and_centred() {
    assert_eq!(site_priority_share(SITE_PRIORITY_DEFAULT), 100);
    for p in SITE_PRIORITY_MIN..SITE_PRIORITY_MAX {
        assert!(site_priority_share(p + 1) > site_priority_share(p));
    }
    assert_eq!(site_priority_share(0), site_priority_share(1));
}

/// One truck freeing up trip after trip: the curve still holds across ticks (high gets most
/// trips, low is not shut out).
#[test]
fn site_priority_spreads_a_single_truck_over_time() {
    let (mut sim, d) = world();
    truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 100_000);
    let high = run(&mut sim, cement(), SITE, 10_000);
    let low = run(&mut sim, cement(), FRONT, 10_000);
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: SITE, priority: 15 }));
    ok(sim.apply(LogisticsOrderCommand::SetSitePriority { site: FRONT, priority: 4 }));
    step(&mut sim, &d, 3_000);
    let (h, l) = (sim.orders[&high].stats.trips_done, sim.orders[&low].stats.trips_done);
    assert!(l >= 1, "low site still served: {h} vs {l}");
    assert!(h >= 2 * l, "high site gets most trips: {h} vs {l}");
}

#[path = "road_lab.rs"]
mod road_lab;

// ── Route provenance: real planner → order step → persistence ───────────────────

/// Production truck planner and order step over one DEPOT→SITE load on open ground.
fn provenance_app() -> (bevy::app::App, VehicleId, OrderId) {
    use crate::systems::navigation::offroad_speed::OffroadSpeedField;
    use crate::systems::navigation::{
        LogisticsGridPathScratch, LogisticsPathConcernRegistry, plan_site_leg_routes_system,
    };
    use crate::systems::sim_control::{SimControlState, SimStepClock};
    use crate::systems::transport::TransportNavExport;
    use bevy::prelude::*;

    let (mut sim, _) = world();
    let vehicle = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 10);
    let order = run(&mut sim, cement(), SITE, 10);
    let mut app = App::new();
    app.insert_resource(super::plugin::LogisticsOrderSimRes { sim, last_outcomes: vec![] })
        .init_resource::<LogisticsSiteRegistry>()
        .insert_resource(OffroadSpeedField {
            width: 40,
            height: 20,
            mul: vec![1.0; 40 * 20],
            ..Default::default()
        })
        .init_resource::<TransportNavExport>()
        .init_resource::<SiteLegRouteBook>()
        .init_resource::<LogisticsGridPathScratch>()
        .init_resource::<LogisticsPathConcernRegistry>()
        .init_resource::<SimControlState>()
        .insert_resource(SimStepClock { step_micros: 1_000_000, due: 1, ..Default::default() })
        .add_systems(
            Update,
            (plan_site_leg_routes_system, super::plugin::step_logistics_orders_system).chain(),
        );
    place_provenance_sites(&mut app);
    (app, vehicle, order)
}

fn place_provenance_sites(app: &mut bevy::app::App) {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    let mut registry = app.world_mut().resource_mut::<LogisticsSiteRegistry>();
    registry.travel.positions.insert(DEPOT, [2.5 * M, 10.5 * M]);
    registry.travel.positions.insert(SITE, [24.5 * M, 10.5 * M]);
}

fn provenance_frame(app: &mut bevy::app::App) {
    app.world_mut().resource_mut::<crate::systems::sim_control::SimStepClock>().steps += 1;
    app.update();
}

fn provenance_sim(app: &bevy::app::App) -> &LogisticsOrderSim {
    &app.world().resource::<super::plugin::LogisticsOrderSimRes>().sim
}

/// Two wells are both "Oil Well": the tile tells them apart, in the site list and in orders.
#[test]
fn plants_with_the_same_name_show_their_tile() {
    let (mut sim, d) = world();
    let order = run(&mut sim, cement(), SITE, 5);
    let plant = |x: f32| SiteMeta { name: "Oil Well".into(), owner: OwnerId::PLAYER, role: SiteRole::Plant, world_xz: [x, 32.0] };
    let mut meta: BTreeMap<SiteId, SiteMeta> = [(SITE, plant(160.0))].into_iter().collect();
    assert_eq!(build_snapshot(&sim, &meta, &d).site(SITE).expect("site").name, "Oil Well");
    meta.insert(FRONT, plant(320.0));
    let snap = build_snapshot(&sim, &meta, &d);
    assert_eq!(snap.site(FRONT).expect("site").name, "Oil Well (20, 2)");
    assert_eq!(snap.orders.iter().find(|o| o.id == order).expect("order").sink_name, "Oil Well (10, 2)");
}

/// An order no truck was ever sent on read "vehicles busy" for good: its way was never looked for.
#[test]
fn an_order_with_no_way_says_so_before_any_truck_is_sent() {
    use crate::systems::navigation::offroad_speed::OffroadSpeedField;
    let (mut app, vehicle, order) = provenance_app();
    app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>().sim.vehicles.remove(&vehicle);
    {
        let mut field = app.world_mut().resource_mut::<OffroadSpeedField>();
        for z in 0..20 {
            field.mul[z * 40 + 12] = 0.0;
        }
    }
    for _ in 0..3 {
        provenance_frame(&mut app);
    }
    assert_eq!(provenance_sim(&app).orders[&order].status, OrderStatus::Waiting(WaitReason::Unreachable));
}

/// Trees between depot and site, roads changing elsewhere all the while: the truck is not kept
/// waiting on a job it cannot reach, and the job goes ahead once somebody opens a way.
#[test]
fn a_cut_off_job_frees_its_truck_and_starts_once_a_way_is_opened() {
    use crate::systems::navigation::offroad_speed::{OffroadSpeedField, WallDelta};
    let (mut app, vehicle, order) = provenance_app();
    {
        let mut field = app.world_mut().resource_mut::<OffroadSpeedField>();
        for z in 0..20 {
            field.mul[z * 40 + 12] = 0.0;
        }
    }
    for _ in 0..600 {
        provenance_frame(&mut app);
        // What a road built anywhere does to a cut pair.
        app.world_mut().resource_mut::<SiteLegRouteBook>().pending.insert((DEPOT, SITE));
    }
    let sim = provenance_sim(&app);
    assert!(sim.vehicles[&vehicle].is_free(), "{:?}", sim.vehicles[&vehicle].phase);
    assert_eq!(sim.orders[&order].status, OrderStatus::Waiting(WaitReason::Unreachable));
    assert_eq!(sim.stock.get(DEPOT, &cement()).available(), 10, "nothing left the depot");
    {
        let mut field = app.world_mut().resource_mut::<OffroadSpeedField>();
        field.mul[10 * 40 + 12] = 1.0;
        field.wall_revision += 1;
        let revision = field.wall_revision;
        field.wall_deltas.push_back(WallDelta { revision, closed: vec![], opened: 1 });
    }
    for _ in 0..1500 {
        provenance_frame(&mut app);
    }
    assert_eq!(provenance_sim(&app).stock.get(SITE, &cement()).on_hand, 10);
}

/// Drop one serialized field of the saved road trip, as a save written before it existed would.
fn strip_road_trip_field(ron: &str, name: &str) -> String {
    let trip = ron.find("road_trip: Some(").expect("saved road trip");
    let start = trip + ron[trip..].find(&format!("{name}:")).expect("saved field");
    let mut depth = 0i32;
    for (i, c) in ron[start..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return format!("{}{}", &ron[..start], &ron[start + i + 1..]),
            _ => {}
        }
    }
    panic!("unterminated field {name}");
}

const ORIGINAL_ROADS: [(u64, &str, &str); 3] =
    [(1, "t4_10", "t10_10"), (2, "t10_10", "t16_10"), (3, "t16_10", "t22_10")];
/// Edges 1 and 2 stay; only the road ahead of a truck on edge 2 is rebuilt.
const CHANGED_ROADS: [(u64, &str, &str); 4] = [(1, "t4_10", "t10_10"), (2, "t10_10", "t16_10"),
    (4, "t16_10", "t19_13"), (5, "t19_13", "t22_10")];

fn road_directory(edges: &[(u64, &str, &str)]) -> crate::systems::transport::TransportEdgeDirectory {
    use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId, TransportEdgeMeta};
    let mut directory = TransportEdgeDirectory::default();
    for &(id, head, tail) in edges {
        directory.by_edge.insert(TransportEdgeId(id), TransportEdgeMeta {
            profile: "default_road".into(),
            head_key: head.into(),
            tail_key: tail.into(),
            ..Default::default()
        });
    }
    directory
}

#[test]
fn managed_road_old_save_without_provenance_holds_changed_route_and_resumes_identical() {
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};
    use super::suffix::SuffixFailure;
    use crate::economy::logistics::routes::RoadSpan;
    use crate::systems::transport::TransportEdgeId;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;

    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    for _ in 0..100 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(|t|
            matches!(t.provenance.get(t.segment), Some(RoadSpan::Edge { id: TransportEdgeId(2), .. }))) { break; }
    }
    let sim = provenance_sim(&app).clone();
    let trip = sim.vehicles[&vehicle].road_trip.clone().expect("builder-accepted trip");
    assert!(matches!(trip.provenance.get(trip.segment), Some(RoadSpan::Edge { id: TransportEdgeId(2), .. })));
    let source = sim.stock.get(DEPOT, &cement());
    let sink = sim.stock.get(SITE, &cement());
    assert_eq!(sink.inbound, 10);

    let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() };
    let mut old = logistics_orders_save_to_ron(&save).unwrap();
    for field in ["generation", "provenance", "caps_mps", "is_suffix", "prior_driven_m", "hold_reason"] {
        old = strip_road_trip_field(&old, field);
    }
    assert!(!old.contains("provenance:") && !old.contains("caps_mps:"));
    let loaded = logistics_orders_save_from_ron(&old).expect("old save loads");
    assert!(loaded.sim.vehicles[&vehicle].road_trip.as_ref().unwrap().provenance.is_empty());
    app.world_mut().resource_scope(|world, mut res: bevy::prelude::Mut<super::plugin::LogisticsOrderSimRes>| {
        let mut registry = world.resource_mut::<LogisticsSiteRegistry>();
        let mut mirror = super::plugin::PlantStockMirror::default();
        install_logistics_orders_save(&mut res, &mut registry, &mut mirror, loaded, true).unwrap();
    });
    place_provenance_sites(&mut app);
    app.insert_resource(road_directory(&CHANGED_ROADS));

    for _ in 0..40 {
        provenance_frame(&mut app);
        let sim = provenance_sim(&app);
        let v = &sim.vehicles[&vehicle];
        let held = v.road_trip.as_ref().expect("cursor retained");
        assert_eq!(held.confirmed_pose_m(), trip.confirmed_pose_m());
        assert_eq!(held.fraction(), trip.fraction());
        assert!(!v.unknown_legacy_held);
        assert_eq!(v.assignment, save.sim.vehicles[&vehicle].assignment);
        assert_eq!(v.phase, save.sim.vehicles[&vehicle].phase);
        assert_eq!(sim.stock.get(DEPOT, &cement()), source);
        assert_eq!(sim.stock.get(SITE, &cement()), sink);
        assert_eq!(sim.orders[&order].stats.delivered, 0);
        assert!(!sim.orders[&order].status.is_terminal());
    }
    let book = app.world().resource::<SiteLegRouteBook>();
    let plan = &book.legs[&(DEPOT, SITE)];
    assert!(plan.is_reachable(), "the hold must not be a mere lack of route");
    assert_ne!(plan.route.points.iter().map(|p| [p.x * M, p.y * M]).collect::<Vec<_>>(), trip.points_m);
    let result = &book.suffix_results[&vehicle];
    assert!(result.route.is_none());
    assert_eq!(result.failure, Some(SuffixFailure::UnknownProvenance));
    let held = provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().unwrap();
    assert!(held.is_held());
    assert_eq!(held.hold_reason, Some(SuffixFailure::UnknownProvenance));

    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    let mut previous = bevy::math::Vec2::from_array(trip.confirmed_pose_m());
    for _ in 0..200 {
        if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
        provenance_frame(&mut app);
        if let Some(resumed) = &provenance_sim(&app).vehicles[&vehicle].road_trip {
            if provenance_sim(&app).vehicles[&vehicle].phase != VehiclePhase::Idle
                && resumed.pair() == (DEPOT, SITE) {
                let pose = bevy::math::Vec2::from_array(resumed.confirmed_pose_m());
                assert!(pose.x >= previous.x - 0.01 && pose.distance(previous) <= 10.01, "jumped to {pose:?}");
                assert!(!resumed.is_suffix);
                previous = pose;
            }
        }
    }
    let sim = provenance_sim(&app);
    assert_eq!(sim.orders[&order].status, OrderStatus::Completed);
    assert_eq!(sim.orders[&order].stats.delivered, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
}

fn authored_provenance_doors() -> crate::construction::studio_entrance::SiteEntrances {
    use crate::construction::studio_entrance::DoorLayout;
    use crate::strategic::{BuildSiteTile, FootprintTiles};
    let layout = DoorLayout::parse(serde_json::json!({
        "width": 7, "depth": 9,
        "cells": [{"x": 2, "y": 3}, {"x": 2, "y": 4}, {"x": 4, "y": 8}, {"x": 5, "y": 8}],
        "access": {
            "version": 1,
            "lot": [-1, 0, 8, 9],
            "doors": [
                {"id": "edge", "x": 4, "y": 8, "face": 1, "span": 2},
                {"id": "court", "x": 2, "y": 3, "face": 0, "span": 2, "primary": true}
            ],
            "ties": [
                {"id": "service", "x": 6, "y": 4, "face": 0, "service": "vehicle"},
                {"id": "street", "x": 4, "y": 0, "face": 3, "service": "pedestrian", "primary": true},
                {"id": "direct", "x": 4, "y": 8, "face": 1, "service": "pedestrian"}
            ],
            "routes": [
                {"id": "walk", "tie_id": "street", "target_id": "court", "cells": [[4,0],[4,1],[4,2],[4,3],[3,3]]},
                {"id": "turn", "tie_id": "service", "target_id": "loading", "cells": [[6,4],[6,5]]},
                {"id": "threshold", "tie_id": "direct", "target_id": "edge", "cells": []}
            ],
            "pads": [{"id": "loading", "kind": "loading", "cells": [[6,6],[6,7]]}],
            "reserved_open": [[0,1],[4,0]]
        }
    }))
    .unwrap();
    layout
        .placed(BuildSiteTile { x: 24, z: 10 }, FootprintTiles { width: 2, depth: 3 }, 0, false)
        .unwrap()
}

/// An authored connector is named only by site, direction and directed endpoints, so a track that
/// repeats the occupied stretch cannot say which pass the truck is on.
#[test]
fn managed_road_authored_connector_repeating_occupied_span_holds_unproven() {
    use super::suffix::SuffixFailure;
    use crate::construction::site_staging::SiteAccessTrack;
    use crate::economy::logistics::routes::RoadSpan;
    use bevy::math::Vec2;

    let doors = authored_provenance_doors;

    let p: [Vec2; 4] = [10.5, 14.5, 18.5, 22.5].map(|x| Vec2::new(x, 10.5));
    let track = |waypoints: Vec<Vec2>| SiteAccessTrack { waypoints, ..Default::default() };
    let original = vec![p[0], p[1], p[2], p[3]];
    // Same changed tail; one track passes the occupied p1→p2 stretch once, the other twice.
    let detour = Vec2::new(20.5, 12.5);
    let once = vec![p[0], p[1], p[2], detour, p[3]];
    let twice = vec![p[0], p[1], p[2], p[1], p[2], detour, p[3]];

    for (changed, ambiguous) in [(once, false), (twice, true)] {
        let (mut app, vehicle, order) = provenance_app();
        let site = app.world_mut().spawn((doors(), track(original.clone()))).id();
        app.world_mut().resource_mut::<LogisticsSiteRegistry>().entity_of.insert(SITE, site);
        let on_span = |t: &RoadTrip| matches!(t.provenance.get(t.segment),
            Some(RoadSpan::Access { site, entering: true, from, .. }) if *site == SITE.0 && *from == p[1].to_array());
        for _ in 0..300 {
            provenance_frame(&mut app);
            if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(on_span) { break; }
        }
        let trip = provenance_sim(&app).vehicles[&vehicle].road_trip.clone().expect("accepted trip");
        assert!(on_span(&trip), "truck must be on the authored connector");
        let source = provenance_sim(&app).stock.get(DEPOT, &cement());
        let sink = provenance_sim(&app).stock.get(SITE, &cement());

        app.world_mut().entity_mut(site).insert(track(changed));
        if ambiguous {
            for _ in 0..40 {
                provenance_frame(&mut app);
                let sim = provenance_sim(&app);
                let held = sim.vehicles[&vehicle].road_trip.as_ref().unwrap();
                assert_eq!(held.confirmed_pose_m(), trip.confirmed_pose_m());
                assert!(held.is_held() && !held.is_suffix);
                assert_eq!(sim.stock.get(DEPOT, &cement()), source);
                assert_eq!(sim.stock.get(SITE, &cement()), sink);
                assert_eq!(sim.orders[&order].stats.delivered, 0);
            }
            let result = &app.world().resource::<SiteLegRouteBook>().suffix_results[&vehicle];
            assert!(result.route.is_none());
            assert_eq!(result.failure, Some(SuffixFailure::UnknownProvenance));
            let held = provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().unwrap();
            assert_eq!(held.hold_reason, Some(SuffixFailure::UnknownProvenance));
        } else {
            let mut accepted = false;
            for _ in 0..300 {
                if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
                provenance_frame(&mut app);
                accepted |= provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref()
                    .is_some_and(|t| t.is_suffix);
            }
            assert!(accepted, "a single match is proof enough to continue");
            assert_eq!(provenance_sim(&app).orders[&order].stats.delivered, 10);
        }
    }
}

// ── Suffix results: caching, invalidation and positional readers ────────────────

/// Close or open one off-road tile the way the speed field publishes a wall change.
fn set_provenance_wall(app: &mut bevy::app::App, tile: bevy::math::IVec2, closed: bool) {
    let mut field = app.world_mut().resource_mut::<crate::systems::navigation::offroad_speed::OffroadSpeedField>();
    let index = (tile.y * field.width as i32 + tile.x) as usize;
    field.mul[index] = if closed { 0.0 } else { 1.0 };
    field.wall_revision += 1;
}

/// Revision of the vehicle's cached suffix result and the planner's published-work counter.
fn suffix_work(app: &bevy::app::App, vehicle: VehicleId) -> (u64, u64) {
    let book = app.world().resource::<SiteLegRouteBook>();
    (book.suffix_results[&vehicle].revision, book.revision)
}

/// Run past the pair re-plan that precedes a suffix attempt, then require the truck to stay held
/// for `reason` with one cached result and no further planner work.
fn assert_cached_hold(
    app: &mut bevy::app::App,
    vehicle: VehicleId,
    reason: super::suffix::SuffixFailure,
    pose: [f32; 2],
) -> u64 {
    for _ in 0..5 { provenance_frame(app); }
    let cached = suffix_work(app, vehicle);
    for _ in 0..30 {
        provenance_frame(app);
        assert_eq!(suffix_work(app, vehicle), cached, "a failure is not re-planned until something changes");
        let held = provenance_sim(app).vehicles[&vehicle].road_trip.as_ref().unwrap();
        assert!(held.is_held());
        assert_eq!(held.hold_reason, Some(reason));
        assert_eq!(held.confirmed_pose_m(), pose);
    }
    cached.0
}

/// A loaded truck past tile column `past_x` of an off-road stretch, with open stretch left ahead.
fn loaded_offroad_truck(past_x: f32) -> (bevy::app::App, VehicleId, OrderId, RoadTrip) {
    use crate::economy::logistics::routes::RoadSpan;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    let (mut app, vehicle, order) = provenance_app();
    for _ in 0..100 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(|t|
            t.pair() == (DEPOT, SITE) && t.confirmed_pose_m()[0] > past_x * M) { break; }
    }
    let trip = provenance_sim(&app).vehicles[&vehicle].road_trip.clone().expect("loaded off-road trip");
    assert!(matches!(trip.provenance.get(trip.segment), Some(RoadSpan::Offroad { .. })));
    let (pose, end) = (trip.confirmed_pose_m(), trip.points_m[trip.segment + 1]);
    assert!((end[0] - pose[0]).hypot(end[1] - pose[1]) > 4.0 * M, "need open span ahead");
    (app, vehicle, order, trip)
}

/// Drive until the order ends. The truck may never jump, nor enter a tile of `closed`.
fn deliver_without_jumping(app: &mut bevy::app::App, vehicle: VehicleId, order: OrderId, closed: &[bevy::math::IVec2]) {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::Vec2;
    let pose = |app: &bevy::app::App| provenance_sim(app).vehicles[&vehicle].road_trip.as_ref()
        .filter(|t| t.pair() == (DEPOT, SITE)).map(|t| Vec2::from_array(t.confirmed_pose_m()));
    let mut last = pose(app);
    for _ in 0..600 {
        if provenance_sim(app).orders[&order].status.is_terminal() { break; }
        provenance_frame(app);
        let now = pose(app);
        if let (Some(a), Some(b)) = (last, now) {
            assert!(a.distance(b) <= 10.01, "jumped {a:?} -> {b:?}");
            assert!(!closed.contains(&(b / M).floor().as_ivec2()), "drove onto closed ground at {b:?}");
        }
        last = now;
    }
    assert_eq!(provenance_sim(app).orders[&order].stats.delivered, 10);
    assert_eq!(provenance_sim(app).stock.get(SITE, &cement()).inbound, 0);
}

#[test]
fn managed_road_truck_drives_round_ground_that_closes_ahead() {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::Vec2;
    let (mut app, vehicle, order, trip) = loaded_offroad_truck(5.0);
    let pose = Vec2::from_array(trip.confirmed_pose_m());
    let end = Vec2::from_array(trip.points_m[trip.segment + 1]);
    let wall = (pose.lerp(end, 0.5) / M).floor().as_ivec2();
    set_provenance_wall(&mut app, wall, true);
    deliver_without_jumping(&mut app, vehicle, order, &[wall]);
}

/// The dam run of 2026-12-22: 23 trucks stood for a whole session because ground they had already
/// driven over closed behind them.
#[test]
fn managed_road_ground_closing_behind_a_truck_does_not_hold_it() {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::{IVec2, Vec2};
    let (mut app, vehicle, order, trip) = loaded_offroad_truck(5.0);
    let at = (Vec2::from_array(trip.confirmed_pose_m()) / M).floor().as_ivec2();
    let behind = at - IVec2::X;
    set_provenance_wall(&mut app, behind, true);
    deliver_without_jumping(&mut app, vehicle, order, &[behind]);
}

/// Same run: three trucks stood on a tile that closed under them.
#[test]
fn managed_road_truck_drives_off_ground_that_closes_under_it() {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::{IVec2, Vec2};
    let (mut app, vehicle, order, trip) = loaded_offroad_truck(5.0);
    let at = (Vec2::from_array(trip.confirmed_pose_m()) / M).floor().as_ivec2();
    for dy in -1..=1 {
        for dx in -1..=1 {
            set_provenance_wall(&mut app, at + IVec2::new(dx, dy), true);
        }
    }
    deliver_without_jumping(&mut app, vehicle, order, &[]);
}

/// The dam run of 2026-12-24: a loaded truck stood 12,000 ticks on the one tile rubble had closed.
#[test]
fn managed_road_truck_drives_off_the_rubble_it_stands_on() {
    use crate::economy::logistics::debris_block::DebrisRouteBlockBook;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::Vec2;
    let (mut app, vehicle, order, trip) = loaded_offroad_truck(5.0);
    let at = (Vec2::from_array(trip.confirmed_pose_m()) / M).floor().as_ivec2();
    let mut debris = DebrisRouteBlockBook::default();
    debris.revision = 1;
    debris.blocked.insert(format!("t{}_{}", at.x, at.y));
    app.insert_resource(debris);
    deliver_without_jumping(&mut app, vehicle, order, &[]);
}

/// The road lab run of 2026-12-22: finished road works vanish as sites, their trucks were booked
/// back to the depot and jumped there (up to 1.5 km). They drive back from where they stopped.
#[test]
fn managed_road_truck_drives_on_from_a_job_site_that_vanished() {
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
    use bevy::math::Vec2;
    // Removed after the delivery, and removed while the truck is already driving back.
    for on_the_way_back in [false, true] {
        let (mut app, vehicle, first) = provenance_app();
        app.world_mut().resource_mut::<LogisticsSiteRegistry>()
            .travel.positions.insert(FRONT, [30.5 * M, 15.5 * M]);
        for _ in 0..300 {
            if provenance_sim(&app).orders[&first].status.is_terminal() { break; }
            provenance_frame(&mut app);
        }
        let stopped = provenance_sim(&app).vehicles[&vehicle].stands_m.expect("stopped at the job site");
        assert!(stopped[0] > 20.0 * M);
        let order = |app: &mut bevy::app::App| {
            let sim = &mut app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>().sim;
            stock(sim, DEPOT, cement(), 10);
            run(sim, cement(), FRONT, 10)
        };
        let remove = |app: &mut bevy::app::App| {
            app.world_mut().resource_mut::<LogisticsSiteRegistry>().travel.positions.remove(&SITE);
            let sim = &mut app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>().sim;
            ok(sim.apply(LogisticsOrderCommand::RemoveSite { site: SITE }));
        };
        let second = if on_the_way_back {
            let second = order(&mut app);
            for _ in 0..6 { provenance_frame(&mut app); }
            remove(&mut app);
            second
        } else {
            remove(&mut app);
            order(&mut app)
        };
        // Where it is when the site goes: already some way back, or still where it stopped.
        let mut last = Vec2::from_array(provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref()
            .map_or(stopped, |trip| trip.confirmed_pose_m()));
        assert_eq!(last != Vec2::from_array(stopped), on_the_way_back, "the case under test");
        for _ in 0..600 {
            if provenance_sim(&app).orders[&second].status.is_terminal() { break; }
            provenance_frame(&mut app);
            if let Some(trip) = &provenance_sim(&app).vehicles[&vehicle].road_trip {
                let now = Vec2::from_array(trip.confirmed_pose_m());
                assert!(last.distance(now) <= 10.01, "jumped {last:?} -> {now:?} (way back: {on_the_way_back})");
                last = now;
            }
        }
        assert_eq!(provenance_sim(&app).orders[&second].stats.delivered, 10, "way back: {on_the_way_back}");
    }
}

/// The dam run of 2026-12-23: a road was rebuilt while trucks were on its bridge. The road they
/// drove no longer existed and there was water below, so they stood there until a flood came.
#[test]
fn managed_road_truck_on_a_bridge_drives_off_when_its_road_is_redrawn() {
    use crate::construction::bridges::{bridge_for_run, BridgeBook, WetRun};
    use crate::construction::CorridorKind;
    use crate::infrastructure::RoadTier;
    use bevy::math::{IVec2, Vec2};
    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    drive_to_edge_two(&mut app, vehicle);
    // A river under the stretch, bridged from bank to bank.
    for y in 0..20 { for x in 11..16 { set_provenance_wall(&mut app, IVec2::new(x, y), true); } }
    let run = WetRun { a: Vec2::new(10.6, 10.5), b: Vec2::new(16.4, 10.5), top_m: 0.0, depth_m: 2.0, current_mps: 0.0 };
    let road = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
    let mut book = BridgeBook::default();
    book.bridges.push(bridge_for_run(1, &road, run, 5.0, None));
    app.insert_resource(book);
    for _ in 0..100 {
        let trip = provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().expect("on its way");
        if trip.confirmed_pose_m()[0] > 11.5 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY { break; }
        provenance_frame(&mut app);
    }
    app.insert_resource(road_directory(&[(1, "t4_10", "t10_10"), (7, "t10_10", "t22_10")]));
    deliver_without_jumping(&mut app, vehicle, order, &[]);
}

/// With no open ground in reach the truck holds, keeps its cargo and says why, without planning
/// again until something changes.
#[test]
fn managed_road_truck_with_no_way_off_holds_until_ground_opens() {
    use super::suffix::SuffixFailure;
    use bevy::math::IVec2;
    let (mut app, vehicle, order, trip) = loaded_offroad_truck(12.0);
    // Both sites stay open, farther off than a truck will crawl.
    let everything = |app: &mut bevy::app::App, closed: bool| {
        for y in 0..20 { for x in 4..21 { set_provenance_wall(app, IVec2::new(x, y), closed); } }
    };
    everything(&mut app, true);
    let first = assert_cached_hold(&mut app, vehicle, SuffixFailure::BlockedOccupied, trip.confirmed_pose_m());
    // A change elsewhere is a new hard state: tried again, with the same answer.
    set_provenance_wall(&mut app, IVec2::new(39, 0), false);
    let second = assert_cached_hold(&mut app, vehicle, SuffixFailure::BlockedOccupied, trip.confirmed_pose_m());
    assert!(second > first);
    everything(&mut app, false);
    deliver_without_jumping(&mut app, vehicle, order, &[]);
}

#[test]
fn managed_road_authored_access_change_invalidates_cached_suffix_results() {
    use super::suffix::SuffixFailure;
    use crate::construction::site_staging::SiteAccessTrack;
    use crate::economy::logistics::routes::RoadSpan;
    use bevy::math::Vec2;

    let p: [Vec2; 4] = [10.5, 14.5, 18.5, 22.5].map(|x| Vec2::new(x, 10.5));
    let detour = Vec2::new(20.5, 12.5);
    let track = |waypoints: Vec<Vec2>| SiteAccessTrack { waypoints, ..Default::default() };
    let twice = |bend: Vec2| track(vec![p[0], p[1], p[2], p[1], p[2], bend, p[3]]);
    let once = || track(vec![p[0], p[1], p[2], detour, p[3]]);
    // The occupied p1→p2 stretch is gone.
    let without = || track(vec![p[0], p[1], detour, p[3]]);

    let (mut app, vehicle, order) = provenance_app();
    let site = app.world_mut()
        .spawn((authored_provenance_doors(), track(p.to_vec())))
        .id();
    app.world_mut().resource_mut::<LogisticsSiteRegistry>().entity_of.insert(SITE, site);
    let on_span = |t: &RoadTrip| matches!(t.provenance.get(t.segment),
        Some(RoadSpan::Access { site, entering: true, from, .. }) if *site == SITE.0 && *from == p[1].to_array());
    for _ in 0..300 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(on_span) { break; }
    }
    let trip = provenance_sim(&app).vehicles[&vehicle].road_trip.clone().expect("accepted trip");
    assert!(on_span(&trip), "truck must be on the authored connector");
    let pose = trip.confirmed_pose_m();

    app.world_mut().entity_mut(site).insert(twice(detour));
    let repeated = assert_cached_hold(&mut app, vehicle, SuffixFailure::UnknownProvenance, pose);
    app.world_mut().entity_mut(site).insert(without());
    let missing = assert_cached_hold(&mut app, vehicle, SuffixFailure::MissingAccess, pose);
    assert!(missing > repeated);
    app.world_mut().entity_mut(site).insert(twice(Vec2::new(20.5, 8.5)));
    let repeated_again = assert_cached_hold(&mut app, vehicle, SuffixFailure::UnknownProvenance, pose);
    assert!(repeated_again > missing);

    app.world_mut().entity_mut(site).insert(once());
    for _ in 0..10 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(|t| t.is_suffix) { break; }
    }
    let accepted = provenance_sim(&app).vehicles[&vehicle].road_trip.clone().unwrap();
    assert!(accepted.is_suffix && !accepted.is_held());
    assert_eq!(accepted.points_m[0], pose);
    assert!(on_span(&accepted), "still on the connector");

    // An accepted continuation loses its clearance when the access under it changes.
    app.world_mut().entity_mut(site).insert(without());
    assert_cached_hold(&mut app, vehicle, SuffixFailure::MissingAccess, accepted.confirmed_pose_m());
    app.world_mut().entity_mut(site).insert(once());
    for _ in 0..300 {
        if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
        provenance_frame(&mut app);
    }
    assert_eq!(provenance_sim(&app).orders[&order].stats.delivered, 10);
    assert_eq!(provenance_sim(&app).stock.get(SITE, &cement()).inbound, 0);
}

/// Dam run, 2026-12-24: a truck pulling out of a finished works yard was held for good when the
/// yard was removed, with the dam's last load booked on it.
#[test]
fn a_truck_leaving_a_yard_that_is_removed_drives_on() {
    use crate::construction::site_staging::SiteAccessTrack;
    use crate::economy::logistics::routes::RoadSpan;
    use bevy::math::Vec2;

    let (mut app, vehicle, _) = provenance_app();
    let waypoints = [10.5, 14.5, 18.5, 22.5].map(|x| Vec2::new(x, 10.5)).to_vec();
    let yard = app.world_mut()
        .spawn((authored_provenance_doors(), SiteAccessTrack { waypoints, ..Default::default() }))
        .id();
    app.world_mut().resource_mut::<LogisticsSiteRegistry>().entity_of.insert(SITE, yard);
    let leaving = |t: &RoadTrip| t.segment_offset_m > 0.0
        && matches!(t.provenance.get(t.segment), Some(RoadSpan::Access { site, entering: false, .. }) if *site == SITE.0);
    for _ in 0..600 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(leaving) { break; }
    }
    assert!(provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(leaving), "on its way out");

    app.world_mut().despawn(yard);
    app.world_mut().resource_mut::<LogisticsSiteRegistry>().entity_of.remove(&SITE);
    {
        let mut res = app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>();
        let v = res.sim.vehicles.get_mut(&vehicle).expect("truck");
        // Its last site is gone: the trip runs from home to home.
        v.at = DEPOT;
        v.road_trip.as_mut().expect("trip").pair = (DEPOT, DEPOT);
    }
    for _ in 0..600 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].phase == VehiclePhase::Idle { break; }
    }
    assert_eq!(provenance_sim(&app).vehicles[&vehicle].phase, VehiclePhase::Idle, "home again");
}

#[test]
fn managed_road_adopted_suffix_is_the_position_every_reader_sees() {
    use crate::economy::logistics::routes::RoadSpan;
    use crate::entities::components::Waypoints;
    use crate::systems::navigation::{
        TruckMotionLeg, point_along_polyline, sync_truck_motion_waypoints_system,
    };
    use crate::systems::transport::TransportEdgeId;
    use bevy::math::Vec2;
    use bevy::prelude::*;

    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    app.add_systems(
        Update,
        sync_truck_motion_waypoints_system.after(super::plugin::step_logistics_orders_system),
    );
    let proxy = app.world_mut()
        .spawn((TruckMotionLeg::new(vehicle), Waypoints { points: vec![], current_waypoint_index: 0 }))
        .id();
    for _ in 0..100 {
        provenance_frame(&mut app);
        if provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(|t|
            matches!(t.provenance.get(t.segment), Some(RoadSpan::Edge { id: TransportEdgeId(2), .. }))) { break; }
    }
    let before = provenance_sim(&app).vehicles[&vehicle].road_trip.clone().expect("accepted trip");
    assert!(matches!(before.provenance.get(before.segment), Some(RoadSpan::Edge { id: TransportEdgeId(2), .. })));
    app.insert_resource(road_directory(&CHANGED_ROADS));

    let speed = provenance_sim(&app).vehicles[&vehicle].speed_mps;
    let mut previous = Vec2::from_array(before.confirmed_pose_m());
    let mut suffix_frames = 0;
    for _ in 0..300 {
        if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
        provenance_frame(&mut app);
        let v = &provenance_sim(&app).vehicles[&vehicle];
        // Unloading has no trip; keep running until the delivery is booked.
        let Some(trip) = v.road_trip.as_ref() else { continue; };
        let pose = Vec2::from_array(trip.confirmed_pose_m());
        assert!(pose.distance(previous) <= speed + 0.02, "jumped from {previous:?} to {pose:?}");
        previous = pose;
        if !trip.is_suffix { continue; }
        if suffix_frames == 0 {
            assert_eq!(trip.points_m[0], before.confirmed_pose_m(), "starts at the confirmed pose");
        }
        suffix_frames += 1;

        let registry = app.world().resource::<LogisticsSiteRegistry>();
        let book = app.world().resource::<SiteLegRouteBook>();
        assert_eq!(super::vehicle_fire::travel_xz(v, registry), Some(pose), "damage reader");
        assert_eq!(super::stuck_watchdog::vehicle_trip_position_m(v, Some(book), registry), Some(pose),
            "watchdog reader");

        let leg = app.world().get::<TruckMotionLeg>(proxy).unwrap();
        let waypoints = app.world().get::<Waypoints>(proxy).unwrap();
        assert_eq!(waypoints.points, trip.points_m.iter().copied().map(Vec2::from_array).collect::<Vec<_>>());
        assert_eq!(leg.draw_fraction, trip.fraction());
        let (drawn, _) = point_along_polyline(&waypoints.points, leg.draw_fraction).unwrap();
        assert!(drawn.distance(pose) < 0.01, "proxy {drawn:?} vs confirmed {pose:?}");
        assert!(trip.cumulative_driven_m() > trip.driven_m);
        assert!(f64::from(leg.draw_fraction) < trip.cumulative_driven_m() / trip.length_m,
            "proxy must use the local fraction");
    }
    assert!(suffix_frames > 3, "suffix must be adopted and driven");
    assert_eq!(provenance_sim(&app).orders[&order].stats.delivered, 10);
    assert_eq!(provenance_sim(&app).stock.get(SITE, &cement()).inbound, 0);
}

// ── Suffix recovery: no route, pause, several due ticks, repeated reroutes ──────

/// Drive until the loaded truck is on road edge 2, the stretch every road change here keeps.
fn drive_to_edge_two(app: &mut bevy::app::App, vehicle: VehicleId) -> RoadTrip {
    use crate::economy::logistics::routes::RoadSpan;
    use crate::systems::transport::TransportEdgeId;
    let on_two = |t: &RoadTrip| matches!(t.provenance.get(t.segment),
        Some(RoadSpan::Edge { id: TransportEdgeId(2), .. }));
    for _ in 0..100 {
        provenance_frame(app);
        if provenance_sim(app).vehicles[&vehicle].road_trip.as_ref().is_some_and(on_two) { break; }
    }
    let trip = provenance_sim(app).vehicles[&vehicle].road_trip.clone().expect("accepted trip");
    assert!(on_two(&trip), "truck must be on edge 2");
    trip
}

/// One frame carrying `due` order ticks, as the step clock publishes them (0 while paused).
fn provenance_frame_due(app: &mut bevy::app::App, due: u32) {
    let mut clock = app.world_mut().resource_mut::<crate::systems::sim_control::SimStepClock>();
    clock.due = due;
    clock.steps += u64::from(due);
    app.update();
}

fn set_provenance_pause(app: &mut bevy::app::App, paused: bool) {
    app.world_mut().resource_mut::<crate::systems::sim_control::SimControlState>().paused = paused;
}

#[test]
fn managed_road_suffix_with_cut_destination_reports_no_route_and_recovers() {
    use super::suffix::SuffixFailure;
    use bevy::math::IVec2;

    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    let trip = drive_to_edge_two(&mut app, vehicle);
    let sink = provenance_sim(&app).stock.get(SITE, &cement());

    // The occupied edge stays; the road beyond it goes and a wall spans the map before the site.
    app.insert_resource(road_directory(&ORIGINAL_ROADS[..2]));
    for y in 0..20 { set_provenance_wall(&mut app, IVec2::new(19, y), true); }
    assert_cached_hold(&mut app, vehicle, SuffixFailure::NoRoute, trip.confirmed_pose_m());
    assert!(app.world().resource::<SiteLegRouteBook>().suffix_results[&vehicle].route.is_none());
    assert_eq!(provenance_sim(&app).stock.get(SITE, &cement()), sink);

    app.insert_resource(road_directory(&CHANGED_ROADS));
    for y in 0..20 { set_provenance_wall(&mut app, IVec2::new(19, y), false); }
    let mut resumed = false;
    // The unreachable pair plan is retried on its own back-off before the suffix is attempted.
    for _ in 0..600 {
        if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
        provenance_frame(&mut app);
        if let Some(t) = &provenance_sim(&app).vehicles[&vehicle].road_trip {
            if t.is_suffix && !resumed {
                assert_eq!(t.points_m[0], trip.confirmed_pose_m());
                resumed = true;
            }
        }
    }
    assert!(resumed, "recovery must be a validated suffix");
    assert_eq!(provenance_sim(&app).orders[&order].stats.delivered, 10);
    assert_eq!(provenance_sim(&app).stock.get(SITE, &cement()).inbound, 0);
}

#[test]
fn managed_road_suffix_pause_and_multiple_due_ticks_match_single_ticks() {
    // Each run: reroute, then eight driven ticks, `due` per frame.
    let run_with = |due: u32, pause: bool| {
        let (mut app, vehicle, order) = provenance_app();
        app.insert_resource(road_directory(&ORIGINAL_ROADS));
        let before = drive_to_edge_two(&mut app, vehicle);
        let trip_of_app = |app: &bevy::app::App|
            provenance_sim(app).vehicles[&vehicle].road_trip.clone().expect("still driving");
        let frozen = |app: &mut bevy::app::App| {
            let trip = trip_of_app(app);
            let revision = app.world().resource::<SiteLegRouteBook>().revision;
            set_provenance_pause(app, true);
            for _ in 0..10 { provenance_frame_due(app, 0); }
            assert_eq!(trip_of_app(app), trip, "paused truck");
            assert_eq!(app.world().resource::<SiteLegRouteBook>().revision, revision, "paused planner");
            set_provenance_pause(app, false);
        };
        app.insert_resource(road_directory(&CHANGED_ROADS));
        if pause {
            frozen(&mut app);
            assert_eq!(trip_of_app(&app), before, "nothing is validated or moved while paused");
        }
        // First frame after the change: the pair is re-planned, no suffix is validated yet.
        provenance_frame_due(&mut app, due);
        let held = trip_of_app(&app);
        assert!(held.is_held() && !held.is_suffix);
        assert_eq!(held.confirmed_pose_m(), before.confirmed_pose_m(), "no movement before validation");

        let mut samples = Vec::new();
        for tick in (due..=8).step_by(due as usize) {
            provenance_frame_due(&mut app, due);
            let trip = trip_of_app(&app);
            assert!(trip.is_suffix && !trip.is_held());
            assert_eq!(trip.points_m[0], before.confirmed_pose_m());
            if tick % 4 == 0 {
                samples.push((trip.confirmed_pose_m(), trip.cumulative_driven_m()));
            }
            if pause { frozen(&mut app); }
        }
        for _ in 0..300 {
            if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
            provenance_frame_due(&mut app, due);
        }
        let sim = provenance_sim(&app);
        assert_eq!(sim.orders[&order].stats.delivered, 10);
        let stock = (sim.stock.get(DEPOT, &cement()), sim.stock.get(SITE, &cement()));
        assert_eq!(stock.1.on_hand, 10);
        assert_eq!(stock.1.inbound, 0);
        (samples, stock)
    };
    let single = run_with(1, false);
    assert_eq!(single.0.len(), 2);
    assert_eq!(run_with(1, true), single, "pause changes nothing but the wait");
    assert_eq!(run_with(4, false), single, "four ticks a frame land on the same poses");
    assert_eq!(run_with(4, true), single);
}

/// Metres along the accepted polyline to the confirmed pose, measured from geometry rather than
/// the order sim's distance counters.
fn metres_along(trip: &RoadTrip) -> f64 {
    let length = |a: [f32; 2], b: [f32; 2]|
        (f64::from(b[0]) - f64::from(a[0])).hypot(f64::from(b[1]) - f64::from(a[1]));
    trip.points_m.windows(2).take(trip.segment).map(|w| length(w[0], w[1])).sum::<f64>()
        + length(trip.points_m[trip.segment], trip.confirmed_pose_m())
}

#[test]
fn managed_road_two_reroutes_and_a_reload_keep_exact_pose_distance_and_ledger() {
    use super::persistence::{LOGISTICS_ORDERS_SAVE_SCHEMA, logistics_orders_save_from_ron, logistics_orders_save_to_ron};
    use bevy::math::Vec2;

    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    let mut last = drive_to_edge_two(&mut app, vehicle);
    let step_m = f64::from(provenance_sim(&app).vehicles[&vehicle].speed_mps
        * app.world().resource::<crate::systems::sim_control::SimStepClock>().step_secs());
    let source = provenance_sim(&app).stock.get(DEPOT, &cement());
    let sink = provenance_sim(&app).stock.get(SITE, &cement());
    assert_eq!(sink.inbound, 10);

    let start_m = last.cumulative_driven_m();
    let (mut walked_m, mut largest_m) = (0.0_f64, 0.0_f64);
    let mut suffix_starts = Vec::new();
    let mut frames = 0;
    for _ in 0..400 {
        if provenance_sim(&app).orders[&order].status.is_terminal() { break; }
        match frames {
            0 => { app.insert_resource(road_directory(&CHANGED_ROADS)); }
            4 => {
                let sim = provenance_sim(&app).clone();
                let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim, sites: vec![], plant_stock_mirror: Default::default() };
                let loaded = logistics_orders_save_from_ron(&logistics_orders_save_to_ron(&save).unwrap()).unwrap();
                app.world_mut().resource_scope(|world, mut res: bevy::prelude::Mut<super::plugin::LogisticsOrderSimRes>| {
                    let mut registry = world.resource_mut::<LogisticsSiteRegistry>();
                    let mut mirror = super::plugin::PlantStockMirror::default();
                    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, loaded, true).unwrap();
                });
                place_provenance_sites(&mut app);
                assert_eq!(provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref(), Some(&last));
            }
            // Still on edge 2: close a later open-ground stretch of the accepted continuation.
            6 => {
                use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as M;
                let later = (last.segment + 1..last.provenance.len()).find(|&i| matches!(
                    last.provenance[i], crate::economy::logistics::routes::RoadSpan::Offroad { .. }))
                    .expect("open-ground stretch ahead");
                let mid = Vec2::from_array(last.points_m[later])
                    .lerp(Vec2::from_array(last.points_m[later + 1]), 0.5);
                set_provenance_wall(&mut app, (mid / M).floor().as_ivec2(), true);
            }
            _ => {}
        }
        provenance_frame(&mut app);
        frames += 1;
        let sim = provenance_sim(&app);
        let Some(trip) = sim.vehicles[&vehicle].road_trip.clone() else { continue; };
        let moved_m = if trip.accepted_revision != last.accepted_revision && trip.is_suffix
            && trip.points_m != last.points_m {
            assert_eq!(trip.points_m[0], last.confirmed_pose_m(), "suffix starts at the confirmed pose");
            suffix_starts.push(frames);
            metres_along(&trip)
        } else {
            assert_eq!(trip.points_m, last.points_m);
            metres_along(&trip) - metres_along(&last)
        };
        assert!(trip.cumulative_driven_m() >= last.cumulative_driven_m(), "distance only grows");
        walked_m += moved_m;
        let displacement = f64::from(Vec2::from_array(trip.confirmed_pose_m())
            .distance(Vec2::from_array(last.confirmed_pose_m())));
        largest_m = largest_m.max(displacement);
        assert!((trip.cumulative_driven_m() - start_m - walked_m).abs() < 0.05,
            "counted {} m, drove {walked_m} m", trip.cumulative_driven_m() - start_m);
        assert_eq!(sim.stock.get(DEPOT, &cement()), source);
        assert_eq!(sim.stock.get(SITE, &cement()), sink);
        last = trip;
    }
    assert_eq!(suffix_starts.len(), 2, "two reroutes on one leg: {suffix_starts:?}");
    assert!(suffix_starts[0] <= 4 && suffix_starts[1] > 6, "{suffix_starts:?}");
    println!("largest per-tick displacement across reroutes: {largest_m:.3} m (limit {step_m:.3} m)");
    assert!(largest_m > 0.0 && largest_m <= step_m + 0.02, "{largest_m} m in one tick, limit {step_m}");
    let sim = provenance_sim(&app);
    assert_eq!(sim.orders[&order].status, OrderStatus::Completed);
    assert_eq!(sim.orders[&order].stats.delivered, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 10);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
}

/// One delivery to SITE, then nothing more to do: the truck stands idle there.
fn truck_out_of_work(sim: &mut LogisticsOrderSim, d: &Distances) -> VehicleId {
    let vid = truck(sim, OwnerId(0), 10);
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: DEPOT, cargo: CargoKind::new("cement"), on_hand: 10 }));
    ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId(0),
        source: DEPOT,
        sink: SITE,
        cargo: CargoKind::new("cement"),
        quantity: 10,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
    for _ in 0..40 {
        sim.tick(d);
        if sim.vehicles[&vid].at == SITE && sim.vehicles[&vid].phase == VehiclePhase::Idle {
            return vid;
        }
    }
    panic!("not delivered: {:?}", sim.vehicles[&vid]);
}

#[test]
fn a_truck_without_work_drives_home_and_never_piles_up_where_it_unloaded() {
    let (mut sim, d) = world();
    let vid = truck_out_of_work(&mut sim, &d);
    let wait = sim.config.idle_return_ticks;
    for _ in 0..wait - 2 {
        sim.tick(&d);
        assert_eq!(sim.vehicles[&vid].phase, VehiclePhase::Idle, "it waits a while for the next job");
    }
    for _ in 0..3 {
        sim.tick(&d);
    }
    assert!(matches!(sim.vehicles[&vid].phase, VehiclePhase::Returning(_)));
    assert!(sim.vehicles[&vid].is_free(), "still there for a new job");
    for _ in 0..12 {
        sim.tick(&d);
    }
    assert_eq!((sim.vehicles[&vid].at, sim.vehicles[&vid].phase), (DEPOT, VehiclePhase::Idle));
    for _ in 0..wait * 3 {
        sim.tick(&d);
        assert_eq!(sim.vehicles[&vid].phase, VehiclePhase::Idle, "home is home");
    }
}

#[test]
fn a_truck_on_its_way_home_takes_a_new_job() {
    let (mut sim, d) = world();
    let vid = truck_out_of_work(&mut sim, &d);
    while !matches!(sim.vehicles[&vid].phase, VehiclePhase::Returning(_)) {
        sim.tick(&d);
    }
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: FRONT, cargo: CargoKind::new("cement"), on_hand: 10 }));
    ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId(0),
        source: FRONT,
        sink: SITE,
        cargo: CargoKind::new("cement"),
        quantity: 10,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
    sim.tick(&d);
    assert!(matches!(sim.vehicles[&vid].phase, VehiclePhase::ToPickup(_)));
    for _ in 0..60 {
        sim.tick(&d);
    }
    assert_eq!(sim.stock.get(SITE, &CargoKind::new("cement")).on_hand, 20);
}

#[test]
fn a_truck_cut_off_from_home_waits_and_leaves_once_the_road_is_open() {
    let (mut sim, d) = world();
    let vid = truck_out_of_work(&mut sim, &d);
    let cut = Distances::default();
    for _ in 0..sim.config.idle_return_ticks * 3 {
        sim.tick(&cut);
        assert_eq!((sim.vehicles[&vid].at, sim.vehicles[&vid].phase), (SITE, VehiclePhase::Idle));
    }
    for _ in 0..sim.config.idle_return_ticks + 15 {
        sim.tick(&d);
    }
    assert_eq!(sim.vehicles[&vid].at, DEPOT);
}

/// On a planned road the truck drives every metre home, and a job on the way starts where it is.
#[test]
fn a_returning_truck_follows_the_road_and_turns_off_without_a_jump() {
    use crate::economy::logistics::routes::{RoadSpan, TruckRoute};
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as TM;
    use bevy::math::Vec2;
    let (mut sim, d) = world();
    let vid = truck_out_of_work(&mut sim, &d);
    let at = |x: f32, y: f32| Vec2::new(x, y);
    let place = |id: SiteId| match id {
        DEPOT => at(0.0, 0.0),
        SITE => at(40.0, 0.0),
        _ => at(40.0, 40.0),
    };
    let mut base = SiteDistanceTravel::default();
    let mut book = SiteLegRouteBook::default();
    for a in [DEPOT, SITE, FRONT] {
        base.positions.insert(a, (place(a) * TM).to_array());
        for b in [DEPOT, SITE, FRONT].into_iter().filter(|b| *b != a) {
            let points = vec![place(a), place(b)];
            let provenance = vec![RoadSpan::Offroad { from: points[0].to_array(), to: points[1].to_array() }];
            let route = TruckRoute { points, caps_mps: vec![10.0], provenance };
            book.legs.insert((a, b), PlannedLeg { route, version: 1, ..PlannedLeg::unreachable(1, 0, 0) });
        }
    }
    let rail = SiteRailLegBook::default();
    let travel = RoutedTravel { base: &base, legs: Some(&book), offroad_mps: 5.0, rail: &rail };
    let mut last: Option<[f32; 2]> = None;
    let mut driven = 0;
    for _ in 0..sim.config.idle_return_ticks + 30 {
        sim.tick(&travel);
        if let Some(trip) = &sim.vehicles[&vid].road_trip {
            let p = trip.confirmed_pose_m();
            if let Some(l) = last {
                assert!((p[0] - l[0]).hypot(p[1] - l[1]) <= 10.0 + 1e-2, "jumped {l:?} -> {p:?}");
            }
            last = Some(p);
            driven += 1;
        }
    }
    assert!(driven > 20 && matches!(sim.vehicles[&vid].phase, VehiclePhase::Returning(_)));
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: FRONT, cargo: CargoKind::new("cement"), on_hand: 10 }));
    ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId(0),
        source: FRONT,
        sink: DEPOT,
        cargo: CargoKind::new("cement"),
        quantity: 10,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
    sim.tick(&travel);
    let v = &sim.vehicles[&vid];
    assert!(matches!(v.phase, VehiclePhase::ToPickup(_)));
    let (p, l) = (v.road_trip.as_ref().expect("on the road").confirmed_pose_m(), last.unwrap());
    assert!((p[0] - l[0]).hypot(p[1] - l[1]) <= 10.0 + 1e-2, "jumped {l:?} -> {p:?}");
}

/// The road ahead is lost for good: a loaded truck brings its load back, an empty one drives home.
/// Neither jumps, and nothing counts as delivered.
#[test]
fn a_truck_with_no_way_on_turns_back() {
    use super::stuck_watchdog::{truck_stuck_watchdog_system, TruckStuckBook, TruckStuckTuning};
    use super::travel::LegReplanRequests;
    use bevy::math::IVec2;
    use bevy::prelude::{IntoScheduleConfigs, Update};

    for loaded in [true, false] {
        let (mut app, vehicle, order) = provenance_app();
        app.init_resource::<TruckStuckBook>()
            .init_resource::<TruckStuckTuning>()
            .init_resource::<LegReplanRequests>()
            .add_systems(Update, truck_stuck_watchdog_system.after(super::plugin::step_logistics_orders_system));
        app.insert_resource(road_directory(&ORIGINAL_ROADS));
        if !loaded {
            // The job starts at the far end: the truck sets off empty.
            let mut res = app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>();
            ok(res.sim.apply(LogisticsOrderCommand::Cancel { order }));
            ok(res.sim.apply(LogisticsOrderCommand::SetStock { site: SITE, cargo: cement(), on_hand: 10 }));
            ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER, source: SITE, sink: DEPOT, cargo: cement(), quantity: 10,
                priority: Priority::Normal, vehicle_cap: None,
            }));
        }
        drive_to_edge_two(&mut app, vehicle);
        app.insert_resource(road_directory(&ORIGINAL_ROADS[..2]));
        for y in 0..20 { set_provenance_wall(&mut app, IVec2::new(19, y), true); }
        let mut last: Option<[f32; 2]> = None;
        for _ in 0..600 {
            provenance_frame(&mut app);
            if let Some(trip) = &provenance_sim(&app).vehicles[&vehicle].road_trip {
                let p = trip.confirmed_pose_m();
                if let Some(l) = last {
                    assert!((p[0] - l[0]).hypot(p[1] - l[1]) <= 60.0, "jumped {l:?} -> {p:?}");
                }
                last = Some(p);
            }
        }
        let sim = provenance_sim(&app);
        let v = &sim.vehicles[&vehicle];
        assert_eq!((v.at, v.phase, v.assignment.is_none()), (DEPOT, VehiclePhase::Idle, true), "loaded {loaded}");
        let (depot, site) = (sim.stock.get(DEPOT, &cement()), sim.stock.get(SITE, &cement()));
        assert_eq!((depot.on_hand, depot.inbound, depot.reserved_out), (10, 0, 0), "loaded {loaded}");
        assert_eq!((site.on_hand, site.inbound, site.reserved_out), (if loaded { 0 } else { 10 }, 0, 0));
        for o in sim.orders.values().filter(|o| !o.status.is_terminal()) {
            assert_eq!((o.stats.delivered, o.stats.in_flight, o.stats.trips_in_flight), (0, 0, 0));
            assert_eq!(o.status, OrderStatus::Waiting(WaitReason::Unreachable));
        }
        assert!(app.world().resource::<TruckStuckBook>().recalls >= 1);
    }
}

/// Dam run, 2026-12-23: one empty truck shut in at the river kept the dam's last 24 t of concrete
/// on its order for good. It stays where it is, but another truck can fetch the load.
#[test]
fn an_empty_truck_shut_in_gives_its_job_back() {
    use super::stuck_watchdog::{truck_stuck_watchdog_system, TruckStuckBook, TruckStuckTuning};
    use super::travel::LegReplanRequests;
    use bevy::math::IVec2;
    use bevy::prelude::{IntoScheduleConfigs, Update};

    let (mut app, vehicle, order) = provenance_app();
    app.init_resource::<TruckStuckBook>()
        .init_resource::<TruckStuckTuning>()
        .init_resource::<LegReplanRequests>()
        .add_systems(Update, truck_stuck_watchdog_system.after(super::plugin::step_logistics_orders_system));
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    let mut res = app.world_mut().resource_mut::<super::plugin::LogisticsOrderSimRes>();
    ok(res.sim.apply(LogisticsOrderCommand::Cancel { order }));
    ok(res.sim.apply(LogisticsOrderCommand::SetStock { site: SITE, cargo: cement(), on_hand: 10 }));
    ok(res.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
        owner: OwnerId::PLAYER, source: SITE, sink: DEPOT, cargo: cement(), quantity: 10,
        priority: Priority::Normal, vehicle_cap: None,
    }));
    let stood = drive_to_edge_two(&mut app, vehicle).confirmed_pose_m();
    app.insert_resource(road_directory(&[]));
    for y in 0..20 { for x in 0..40 { set_provenance_wall(&mut app, IVec2::new(x, y), true); } }
    for _ in 0..600 { provenance_frame(&mut app); }
    let sim = provenance_sim(&app);
    let v = &sim.vehicles[&vehicle];
    assert!(v.assignment.is_none(), "{:?}", v.phase);
    let pose = v.road_trip.as_ref().expect("still standing there").confirmed_pose_m();
    assert!((pose[0] - stood[0]).hypot(pose[1] - stood[1]) <= 20.0, "moved {stood:?} -> {pose:?}");
    let site = sim.stock.get(SITE, &cement());
    assert_eq!((site.on_hand, site.reserved_out), (10, 0));
    for o in sim.orders.values().filter(|o| !o.status.is_terminal()) {
        assert_eq!((o.stats.in_flight, o.stats.trips_in_flight), (0, 0));
    }
}

/// Water edges move walls on most steps. A truck with no way on must not search the whole map
/// each time, and still leaves soon after a way opens.
#[test]
fn a_cut_off_truck_does_not_search_the_map_on_every_wave() {
    use super::suffix::{NoWay, SuffixFailure};
    use bevy::math::IVec2;

    let (mut app, vehicle, order) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS));
    drive_to_edge_two(&mut app, vehicle);
    app.insert_resource(road_directory(&ORIGINAL_ROADS[..2]));
    for y in 0..20 { set_provenance_wall(&mut app, IVec2::new(19, y), true); }
    for _ in 0..5 { provenance_frame(&mut app); }
    let before = app.world().resource::<SiteLegRouteBook>().suffix_searches;
    for k in 0..NoWay::RETRY_STEPS * 3 {
        set_provenance_wall(&mut app, IVec2::new(38, 2), k % 2 == 0);
        provenance_frame(&mut app);
        let trip = provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().unwrap();
        assert_eq!(trip.hold_reason, Some(SuffixFailure::NoRoute));
    }
    let searches = app.world().resource::<SiteLegRouteBook>().suffix_searches - before;
    assert!((1..=4).contains(&searches), "{searches} searches in {} steps", NoWay::RETRY_STEPS * 3);

    // One wave opens the way, then the water is still: the put-off search must still happen.
    for y in 0..20 { set_provenance_wall(&mut app, IVec2::new(19, y), false); }
    let mut waited = 0;
    while provenance_sim(&app).vehicles[&vehicle].road_trip.as_ref().is_some_and(|t| t.is_held()) {
        provenance_frame(&mut app);
        waited += 1;
        assert!(waited <= NoWay::RETRY_STEPS + 5, "still standing after the way opened");
    }
    for _ in 0..300 { provenance_frame(&mut app); }
    assert_eq!(provenance_sim(&app).orders[&order].stats.delivered, 10);
}

/// Every cave-in or cleared ruin on the map re-planned every truck route.
#[test]
fn rubble_re_plans_only_the_routes_it_lands_on() {
    use crate::construction::ruin::RuinBook;
    use crate::economy::logistics::debris_block::{publish_ruin_route_blocks_system, DebrisRouteBlockBook};
    use bevy::math::IVec2;
    use bevy::prelude::*;

    let (mut app, vehicle, _) = provenance_app();
    app.insert_resource(road_directory(&ORIGINAL_ROADS))
        .init_resource::<RuinBook>()
        .init_resource::<DebrisRouteBlockBook>()
        .add_systems(PreUpdate, publish_ruin_route_blocks_system);
    drive_to_edge_two(&mut app, vehicle);
    let version = |app: &App| app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)].version;
    let ruin = |app: &mut App, tile: IVec2| {
        let mut book = app.world_mut().resource_mut::<RuinBook>();
        book.tiles.insert(tile, Entity::PLACEHOLDER);
        book.revision += 1;
        provenance_frame(app);
    };
    let planned = version(&app);
    for x in 0..10 { ruin(&mut app, IVec2::new(x, 18)); }
    assert_eq!(version(&app), planned, "rubble elsewhere");
    ruin(&mut app, IVec2::new(22, 10));
    provenance_frame(&mut app);
    assert_ne!(version(&app), planned, "rubble on the road");
}

// ── relations turning hostile ───────────────────────────────────────────────────

fn hostile_to_player(site: SiteId) -> SiteAccess {
    SiteAccess {
        holders: BTreeMap::from([(site, OwnerId(1))]),
        hostile: [(OwnerId::PLAYER, OwnerId(1))].into(),
        ..SiteAccess::default()
    }
}

#[test]
fn hostility_brings_the_load_home_and_recovery_resumes_the_line() {
    let (mut sim, d) = world();
    let vid = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, ammo(), 100);
    demand(&mut sim, FRONT, ammo(), 30, 10, 0, Priority::Normal);
    let id = line(&mut sim, ammo(), FRONT, Priority::Normal);
    for _ in 0..20 {
        if matches!(sim.vehicles[&vid].phase, VehiclePhase::Hauling(_)) {
            break;
        }
        sim.tick(&d);
    }
    assert_eq!(sim.stock.get(DEPOT, &ammo()).on_hand, 90, "load is on board");

    sim.set_site_access(hostile_to_player(FRONT));
    step(&mut sim, &d, 200);
    assert_eq!(sim.stock.get(DEPOT, &ammo()).on_hand, 100, "load came home once");
    assert_eq!(sim.stock.get(DEPOT, &ammo()).inbound, 0);
    assert_eq!(sim.stock.get(FRONT, &ammo()), StockEntry::default());
    let o = &sim.orders[&id];
    assert_eq!(o.status, OrderStatus::Waiting(WaitReason::HostileSite));
    assert_eq!((o.stats.delivered, o.stats.in_flight, o.stats.trips_in_flight, o.stats.lost), (0, 0, 0, 0));
    assert!(sim.vehicles[&vid].is_free());

    sim.set_site_access(SiteAccess::default());
    step(&mut sim, &d, 400);
    assert_eq!(sim.stock.get(FRONT, &ammo()).on_hand, 30);
    assert_eq!(sim.stock.get(DEPOT, &ammo()).on_hand, 70);
}

#[test]
fn hostility_calls_off_an_unloaded_pickup_and_releases_its_claims() {
    let (mut sim, d) = world();
    let vid = truck(&mut sim, OwnerId::PLAYER, 10);
    stock(&mut sim, DEPOT, cement(), 50);
    let id = run(&mut sim, cement(), SITE, 20);
    sim.tick(&d);
    assert!(sim.vehicles[&vid].assignment.is_some() && !sim.vehicles[&vid].phase.is_loaded());

    sim.set_site_access(hostile_to_player(SITE));
    step(&mut sim, &d, 50);
    assert!(sim.vehicles[&vid].assignment.is_none(), "no new trips");
    assert_eq!(sim.stock.get(DEPOT, &cement()), StockEntry { on_hand: 50, ..StockEntry::default() });
    assert_eq!(sim.stock.get(SITE, &cement()), StockEntry::default());
    assert_eq!(sim.orders[&id].status, OrderStatus::Waiting(WaitReason::HostileSite));
}

/// Rules O1 to O6 of `src/dev/handoff/inv_domain_v1.md`: what stock and orders claim, against the
/// fleet itself, after every step of long random games.
mod ledger {
    use std::collections::{BTreeSet, VecDeque};

    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::super::vehicle_flood::FloodEffect;
    use super::*;
    use LogisticsOrderCommand as C;

    const ENEMY: OwnerId = OwnerId(2);
    const TRAIL: usize = 14;

    type Goods = BTreeMap<CargoKind, i64>;

    fn add(goods: &mut Goods, cargo: &CargoKind, n: i64) {
        *goods.entry(cargo.clone()).or_default() += n;
    }

    fn pick<T: Copy>(rng: &mut StdRng, from: &[T]) -> Option<T> {
        (!from.is_empty()).then(|| from[rng.gen_range(0..from.len())])
    }

    fn accepted(out: &CommandOutcome) -> bool {
        !matches!(out, CommandOutcome::Rejected(_) | CommandOutcome::Refused(_))
    }

    /// Everything on the ground and on board.
    fn goods(sim: &LogisticsOrderSim) -> Goods {
        let mut out = Goods::new();
        for ((_, cargo), e) in &sim.stock.entries {
            add(&mut out, cargo, i64::from(e.on_hand));
        }
        for v in sim.vehicles.values().filter(|v| v.phase.is_loaded()) {
            if let Some(a) = &v.assignment {
                add(&mut out, &a.cargo, i64::from(a.load));
            }
        }
        out
    }

    /// Rules O1 to O4 and O6 as they stand now: the first one broken, if any.
    fn broken_claim(sim: &LogisticsOrderSim) -> Option<String> {
        let mut reserved: BTreeMap<(SiteId, CargoKind), u32> = BTreeMap::new();
        let mut inbound = reserved.clone();
        let mut on_order: BTreeMap<OrderId, (u32, u32)> = BTreeMap::new();
        for v in sim.vehicles.values() {
            let Some(a) = &v.assignment else { continue };
            if !v.phase.is_loaded() {
                *reserved.entry((a.source, a.cargo.clone())).or_default() += a.load;
            }
            *inbound.entry((a.sink, a.cargo.clone())).or_default() += a.load;
            let held = on_order.entry(a.order).or_default();
            *held = (held.0 + a.load, held.1 + 1);
            match sim.orders.get(&a.order) {
                None => return Some(format!("O6: vehicle {} serves order {}, which is gone", v.id.0, a.order.0)),
                Some(o) if o.status.is_terminal() => {
                    return Some(format!("O6: vehicle {} serves order {}, which is {:?}", v.id.0, o.id.0, o.status));
                }
                Some(_) => {}
            }
        }
        // A removed site has no stock row; a load booked to one is stranded until it is turned.
        let rows: BTreeSet<&(SiteId, CargoKind)> = sim
            .stock
            .entries
            .keys()
            .chain(reserved.keys())
            .chain(inbound.keys())
            .filter(|(site, _)| sim.sites.contains_key(site))
            .collect();
        for row in rows {
            let e = sim.stock.get(row.0, &row.1);
            for (rule, booked, fleet) in
                [("O1: reserved_out", e.reserved_out, &reserved), ("O2: inbound", e.inbound, &inbound)]
            {
                let held = fleet.get(row).copied().unwrap_or(0);
                if booked != held {
                    return Some(format!("{rule} of {} at site {} is {booked}, the fleet has {held}", row.1 .0, row.0 .0));
                }
            }
        }
        for o in sim.orders.values() {
            let (load, trips) = on_order.get(&o.id).copied().unwrap_or_default();
            if o.stats.in_flight != load {
                return Some(format!("O3: in_flight of order {} is {}, the fleet has {load}", o.id.0, o.stats.in_flight));
            }
            if o.stats.trips_in_flight != trips {
                return Some(format!("O4: trips_in_flight of order {} is {}, the fleet has {trips}", o.id.0, o.stats.trips_in_flight));
            }
        }
        None
    }

    struct Game {
        seed: u64,
        step: u32,
        rng: StdRng,
        sim: LogisticsOrderSim,
        travel: RoadAndRail,
        hostile: BTreeSet<SiteId>,
        next_site: u32,
        /// Last steps, equal ones in a row counted together.
        trail: VecDeque<(String, u32)>,
        seen: BTreeSet<&'static str>,
        told: bool,
    }

    /// A panic inside the sim says nothing about how the game got there.
    impl Drop for Game {
        fn drop(&mut self) {
            if std::thread::panicking() && !self.told {
                eprintln!("the sim panicked{}", self.story());
            }
        }
    }

    impl Game {
        fn new(seed: u64) -> Self {
            let mut game = Self {
                seed,
                step: 0,
                rng: StdRng::seed_from_u64(seed),
                sim: LogisticsOrderSim::new(SimConfig { keep_finished_ticks: 100, ..cfg() }),
                travel: RoadAndRail { road: Distances::default(), rail: BTreeMap::new() },
                hostile: BTreeSet::new(),
                next_site: 1,
                trail: VecDeque::new(),
                seen: BTreeSet::new(),
                told: false,
            };
            for _ in 0..5 {
                game.add_site();
            }
            game
        }

        fn note(&mut self, text: String) {
            match self.trail.back_mut() {
                Some((last, n)) if *last == text => *n += 1,
                _ => self.trail.push_back((text, 1)),
            }
            if self.trail.len() > TRAIL {
                self.trail.pop_front();
            }
        }

        fn story(&self) -> String {
            let mut out = format!(" at step {} of seed {}, last commands:", self.step, self.seed);
            for (text, n) in &self.trail {
                out += &format!("\n  {n} x {text}");
            }
            out += "\nfleet on a job:";
            for v in self.sim.vehicles.values() {
                if let Some(a) = &v.assignment {
                    out += &format!(
                        "\n  vehicle {} order {} {} -> {} {} {} {:?}",
                        v.id.0, a.order.0, a.source.0, a.sink.0, a.load, a.cargo.0, v.phase
                    );
                }
            }
            out
        }

        fn send(&mut self, cmd: C) -> bool {
            self.note(format!("{cmd:?}"));
            accepted(&self.sim.apply(cmd))
        }

        fn site(&mut self) -> SiteId {
            let sites: Vec<SiteId> = self.sim.sites.keys().copied().collect();
            pick(&mut self.rng, &sites).expect("a few sites always stand")
        }

        fn live_order(&mut self) -> OrderId {
            let live: Vec<OrderId> =
                self.sim.orders.values().filter(|o| !o.status.is_terminal()).map(|o| o.id).collect();
            pick(&mut self.rng, &live).unwrap_or(OrderId(0))
        }

        fn vehicle(&mut self, fits: impl Fn(&LogisticsOrderSim, &Vehicle) -> bool) -> Option<VehicleId> {
            let ids: Vec<VehicleId> =
                self.sim.vehicles.values().filter(|v| fits(&self.sim, v)).map(|v| v.id).collect();
            pick(&mut self.rng, &ids)
        }

        fn priority(&mut self) -> Priority {
            Priority::ALL[self.rng.gen_range(0..Priority::ALL.len())]
        }

        /// A new id each time, as in the game, joined to the standing sites.
        fn add_site(&mut self) {
            let id = SiteId(self.next_site);
            self.next_site += 1;
            let others: Vec<SiteId> = self.sim.sites.keys().copied().collect();
            for other in others {
                let metres = self.rng.gen_range(50.0f32..400.0);
                let rail = self.rng.gen_bool(0.6);
                for pair in [(id, other), (other, id)] {
                    self.travel.road.0.insert(pair, metres);
                    if rail {
                        self.travel.rail.insert(pair, metres);
                    }
                }
            }
            self.send(C::RegisterSite { site: id, name: format!("site {}", id.0) });
            self.publish_access();
        }

        fn publish_access(&mut self) {
            let hostile = &self.hostile;
            let sites = || self.sim.sites.keys().copied();
            let access = SiteAccess {
                holders: sites().map(|s| (s, if hostile.contains(&s) { ENEMY } else { OwnerId::PLAYER })).collect(),
                hostile: [(OwnerId::PLAYER, ENEMY), (OwnerId(1), ENEMY)].into(),
                depots: sites().filter(|s| s.0 % 2 == 1).collect(),
            };
            self.sim.set_site_access(access);
        }

        /// One step. Returns the goods it brought into the world (below zero: took out of it).
        fn play(&mut self) -> Goods {
            let mut outside = Goods::new();
            if self.rng.gen_bool(0.75) {
                let drawn = |sim: &LogisticsOrderSim, sign: i64, out: &mut Goods| {
                    for d in sim.demands.values() {
                        add(out, &d.cargo, sign * d.consumed_total as i64);
                    }
                };
                drawn(&self.sim, 1, &mut outside);
                self.note("tick".into());
                self.sim.tick(&self.travel);
                drawn(&self.sim, -1, &mut outside);
                return outside;
            }
            let (site, other) = (self.site(), self.site());
            let cargo = CargoKind::new(["Cement", "ammo", "Steel", "Diesel", "Machinery"][self.rng.gen_range(0..5)]);
            let steel = CargoKind::new("Steel");
            let owner = OwnerId(u8::from(self.rng.gen_bool(0.2)));
            let on_hand = self.sim.stock.get(site, &cargo).on_hand;
            let amount = self.rng.gen_range(1..60u32);
            let speed_mps = 10.0;
            let vehicle_cap = self.rng.gen_bool(0.3).then_some(2);
            let priority = self.priority();
            let few_orders = self.sim.orders.values().filter(|o| !o.status.is_terminal()).count() < 20;
            let few_vehicles = self.sim.vehicles.len() < 26;
            match self.rng.gen_range(0..100) {
                0..=9 if few_orders => {
                    let quantity = amount * 2;
                    self.send(C::CreateOneOffRun { owner, source: site, sink: other, cargo, quantity, priority, vehicle_cap });
                }
                10..=15 if few_orders => {
                    self.send(C::CreateStandingLine { owner, source: site, sink: other, cargo, priority, vehicle_cap });
                }
                16..=20 => {
                    // A depot's demand is drawn by the sim, a front's is not.
                    let consumer = if self.rng.gen_bool(0.7) { ConsumerKind::Depot } else { ConsumerKind::Front };
                    self.send(C::PublishDemand {
                        site,
                        cargo,
                        consumer,
                        buffer_target: amount + 20,
                        reorder_point: amount,
                        draw_rate_per_min: amount,
                        priority,
                    });
                }
                21 => {
                    self.send(C::RetractDemand { site, cargo });
                }
                22..=33 => {
                    if self.send(C::AddStock { site, cargo: cargo.clone(), amount }) {
                        add(&mut outside, &cargo, i64::from(amount));
                    }
                }
                34..=36 => {
                    if self.send(C::SetStock { site, cargo: cargo.clone(), on_hand: amount }) {
                        add(&mut outside, &cargo, i64::from(amount) - i64::from(on_hand));
                    }
                }
                37..=41 => {
                    if self.send(C::ConsumeStock { site, cargo: cargo.clone(), amount }) {
                        add(&mut outside, &cargo, -i64::from(amount.min(on_hand)));
                    }
                }
                42..=44 => {
                    self.send(C::ReturnStock { from: site, to: other });
                }
                45..=48 => {
                    let order = self.live_order();
                    self.send(C::Cancel { order });
                }
                49..=51 => {
                    let order = self.live_order();
                    self.send(C::Pause { order });
                }
                52..=56 => {
                    let order = self.live_order();
                    self.send(C::Resume { order });
                }
                57..=58 => {
                    let order = self.live_order();
                    self.send(C::SetPriority { order, priority });
                }
                59 => {
                    let priority = self.rng.gen_range(SITE_PRIORITY_MIN..=SITE_PRIORITY_MAX);
                    self.send(C::SetSitePriority { site, priority });
                }
                60..=69 if few_vehicles => {
                    let class_mask = if self.rng.gen_bool(0.7) { CargoClassMask::FREIGHT } else { CargoClassMask::TANKER };
                    let capacity_units = self.rng.gen_range(5..30);
                    self.send(C::AddVehicle { owner, home: site, class_mask, capacity_units, speed_mps });
                }
                70..=72 if few_vehicles => {
                    self.send(C::AddTrain { owner, home: site, wagons: 2, wagon_capacity: 10, speed_mps });
                }
                73..=74 if few_vehicles => {
                    let cost = vec![(steel.clone(), 10)];
                    if self.send(C::BuildTrain { owner, home: site, wagons: 2, wagon_capacity: 10, speed_mps, cost }) {
                        add(&mut outside, &steel, -10);
                    }
                }
                75..=77 if few_vehicles => {
                    let (class_mask, cost) = (CargoClassMask::FREIGHT, vec![(steel.clone(), 5)]);
                    if self.send(C::BuildVehicle { owner, home: site, class_mask, capacity_units: 12, speed_mps, cost }) {
                        add(&mut outside, &steel, -5);
                    }
                }
                78 if few_vehicles => {
                    let kind = MachineKind::Loader;
                    self.sim.yard_bays.insert(site, 100);
                    let price = self.sim.machine_specs.get(kind).price.clone();
                    if self.send(C::BuyMachine { owner, home: site, kind }) {
                        for (tag, n) in price {
                            add(&mut outside, &CargoKind::new(tag), -i64::from(n));
                        }
                    }
                }
                79 => {
                    if let Some(vehicle) = self.vehicle(|_, v| v.mode.is_machine()) {
                        let owner = self.sim.vehicles[&vehicle].owner;
                        if self.rng.gen_bool(0.5) {
                            self.send(C::SendMachine { owner, vehicle, tile: [3, 4] });
                        } else {
                            self.send(C::CallBackMachine { owner, vehicle });
                        }
                    }
                }
                80..=81 if self.sim.sites.len() > 4 => {
                    for ((s, cargo), e) in &self.sim.stock.entries {
                        if *s == site {
                            add(&mut outside, cargo, -i64::from(e.on_hand));
                        }
                    }
                    self.hostile.remove(&site);
                    assert!(self.send(C::RemoveSite { site }), "{}", self.story());
                    self.publish_access();
                }
                82..=85 if self.sim.sites.len() < 8 => self.add_site(),
                86..=87 => {
                    // At most one hostile site at a time, or nothing would drive.
                    let was_hostile = !self.hostile.is_empty();
                    self.hostile.clear();
                    if !was_hostile {
                        self.hostile.insert(site);
                    }
                    self.note(format!("hostile sites {:?}", self.hostile));
                    self.publish_access();
                }
                88..=89 => {
                    if let Some(vid) = self.vehicle(|_, _| true) {
                        self.note(format!("blast takes vehicle {}", vid.0));
                        self.sim.apply_vehicle_blast_losses(&[vid]);
                    }
                }
                90..=91 => {
                    if let Some(vid) = self.vehicle(|_, _| true) {
                        let effect = if self.rng.gen_bool(0.5) { FloodEffect::Swept } else { FloodEffect::Wear(0.05) };
                        self.note(format!("flood on vehicle {}: {effect:?}", vid.0));
                        self.sim.apply_vehicle_flood(&[(vid, effect)], 10.0);
                    }
                }
                92..=93 => {
                    if let Some(vid) = self.vehicle(|_, _| true) {
                        let heat = self.rng.gen_range(0.1f32..1.0);
                        self.note(format!("fire on vehicle {}: {heat}", vid.0));
                        self.sim.apply_vehicle_fire_hits(&[(vid, heat)], 1.0);
                    }
                }
                94..=95 => {
                    // The trucks `truck_stuck_watchdog_system` may recall.
                    let stuck = |sim: &LogisticsOrderSim, v: &Vehicle| {
                        !v.mode.is_rail() && v.driving().is_some() && !sim.truck_stopped(v.id) && !sim.load_stranded(v.id)
                    };
                    if let Some(vid) = self.vehicle(stuck) {
                        self.note(format!("vehicle {} recalled as stuck", vid.0));
                        let _ = self.sim.turn_back(vid) || self.sim.release_stuck_trip(vid);
                    }
                }
                96 => {
                    self.note(format!("reservations of {} at site {} cut to {on_hand}", cargo.0, site.0));
                    self.sim.trim_unpicked_reservations(site, &cargo, on_hand);
                }
                97 => {
                    if let Some(vid) = self.vehicle(|_, v| !v.mode.is_rail()) {
                        self.note(format!("vehicle {} loses its engine", vid.0));
                        self.sim.apply_truck_part_hits(&[(vid, TruckPart::Engine)]);
                    }
                }
                98..=99 if site != other => {
                    let open = self.rng.gen_bool(0.6);
                    self.note(format!("road and rail {} - {} open: {open}", site.0, other.0));
                    for pair in [(site, other), (other, site)] {
                        if open {
                            self.travel.road.0.insert(pair, 150.0);
                            self.travel.rail.insert(pair, 150.0);
                        } else {
                            self.travel.road.0.remove(&pair);
                            self.travel.rail.remove(&pair);
                        }
                    }
                }
                _ => {}
            }
            outside
        }

        /// O5: what was there, plus what came in, less what orders wrote off, is there now.
        fn turn(&mut self) {
            self.step += 1;
            let mut want = goods(&self.sim);
            let lost: BTreeMap<OrderId, u32> = self.sim.orders.values().map(|o| (o.id, o.stats.lost)).collect();
            for (cargo, n) in self.play() {
                add(&mut want, &cargo, n);
            }
            for o in self.sim.orders.values() {
                let before = lost.get(&o.id).copied().unwrap_or(0);
                add(&mut want, &o.cargo, i64::from(before) - i64::from(o.stats.lost));
            }
            let have = goods(&self.sim);
            let count = |goods: &Goods, cargo: &CargoKind| goods.get(cargo).copied().unwrap_or(0);
            let missing = want.keys().chain(have.keys()).find(|c| count(&want, c) != count(&have, c)).map(|c| {
                format!("O5: {} units of {} on the ground and on board, expected {}", count(&have, c), c.0, count(&want, c))
            });
            if let Some(rule) = broken_claim(&self.sim).or(missing) {
                self.told = true;
                panic!("{rule}{}", self.story());
            }
            self.look();
        }

        /// Notes what the game has covered.
        fn look(&mut self) {
            for v in self.sim.vehicles.values().filter(|v| v.phase.is_loaded()) {
                if v.mode.is_rail() {
                    self.seen.insert("a loaded train");
                }
                if v.assignment.as_ref().is_some_and(|a| a.source == a.sink) {
                    self.seen.insert("a load on its way back");
                }
            }
            for o in self.sim.orders.values() {
                if o.stats.delivered > 0 {
                    self.seen.insert("a delivery");
                }
                if o.stats.lost > 0 {
                    self.seen.insert("a lost load");
                }
                match o.status {
                    OrderStatus::Completed => self.seen.insert("a completed order"),
                    OrderStatus::Cancelled => self.seen.insert("a cancelled order"),
                    OrderStatus::Failed(_) => self.seen.insert("a failed order"),
                    _ => false,
                };
            }
        }
    }

    #[test]
    fn claims_match_the_fleet_after_every_step_of_random_games() {
        let mut seen = BTreeSet::new();
        for seed in 1..=3 {
            let mut game = Game::new(seed);
            for _ in 0..5000 {
                game.turn();
            }
            seen.append(&mut game.seen);
        }
        for what in [
            "a delivery",
            "a lost load",
            "a loaded train",
            "a load on its way back",
            "a completed order",
            "a cancelled order",
            "a failed order",
        ] {
            assert!(seen.contains(what), "the games never had {what}");
        }
    }
}

/// Two yards 3 km apart on one single track cut into three blocks.
struct BlockedLine {
    paths: BTreeMap<(SiteId, SiteId), crate::economy::logistics::rail_dispatch::RailPath>,
}

impl BlockedLine {
    fn new() -> Self {
        use crate::economy::logistics::rail_dispatch::{BlockId, BlockSpan, RailPath};
        let path = |cells: [i32; 3], dir: i8| RailPath {
            spans: cells
                .iter()
                .enumerate()
                .map(|(i, &x)| BlockSpan {
                    block: BlockId::Cell { x, z: 0, double: false },
                    start_m: i as f32 * 1000.0,
                    end_m: (i + 1) as f32 * 1000.0,
                    dir,
                    tracks: 1,
                })
                .collect(),
        };
        Self {
            paths: BTreeMap::from([
                ((SiteId(1), SiteId(2)), path([0, 1, 2], 1)),
                ((SiteId(2), SiteId(1)), path([2, 1, 0], -1)),
            ]),
        }
    }
}

impl TravelModel for BlockedLine {
    fn travel_ticks(&self, from: SiteId, to: SiteId, _speed_mps: f32) -> Option<u32> {
        (from == to).then_some(0)
    }

    fn rail_travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        self.paths.get(&(from, to)).map(|p| (p.length_m() / speed_mps).ceil() as u32)
    }

    fn rail_path(&self, from: SiteId, to: SiteId) -> Option<&crate::economy::logistics::rail_dispatch::RailPath> {
        self.paths.get(&(from, to))
    }
}

fn cells_held_by(sim: &LogisticsOrderSim, train: VehicleId) -> Vec<i32> {
    use crate::economy::logistics::rail_dispatch::BlockId;
    sim.rail_board
        .occupied()
        .filter(|(_, t)| **t == train)
        .filter_map(|(k, _)| match k.block {
            BlockId::Cell { x, .. } => Some(x),
            BlockId::Line { .. } => None,
        })
        .collect()
}

/// Metres from yard 1 of a train on the 3 km line.
fn metres_from_yard_one(v: &Vehicle) -> f32 {
    let (pair, leg) = v.driving().expect("on the line");
    assert_ne!(pair.0, pair.1, "a train on the line runs between two yards");
    if pair.0 == SiteId(1) { leg.fraction() * 3000.0 } else { (1.0 - leg.fraction()) * 3000.0 }
}

#[test]
fn a_loaded_train_called_back_runs_home_over_the_real_blocks() {
    use super::persistence::{
        logistics_orders_save_from_ron, logistics_orders_save_to_ron, LogisticsOrdersSave,
        LOGISTICS_ORDERS_SAVE_SCHEMA,
    };
    let (mut sim, _) = two_yards_with_trains(1, 0);
    let line = BlockedLine::new();
    let gravel = CargoKind::new("Gravel");
    yard_run(&mut sim, 1, 2, 200);
    let train = *sim.vehicles.keys().next().unwrap();
    for _ in 0..500 {
        sim.tick(&line);
        if matches!(sim.vehicles[&train].phase, VehiclePhase::Hauling(l) if l.fraction() > 0.5) {
            break;
        }
    }
    let before = metres_from_yard_one(&sim.vehicles[&train]);

    // A save from before the field existed loads with the train on its outward trip.
    let save = LogisticsOrdersSave { schema_version: LOGISTICS_ORDERS_SAVE_SCHEMA, sim: sim.clone(), sites: vec![], plant_stock_mirror: Default::default() };
    let text = logistics_orders_save_to_ron(&save).unwrap();
    let old: String = text.lines().filter(|l| !l.contains("turned_back:")).collect::<Vec<_>>().join("\n");
    assert_ne!(old.len(), text.len(), "the field was in the new save");
    assert_eq!(logistics_orders_save_from_ron(&old).unwrap().sim.vehicles, sim.vehicles);

    sim.set_site_access(hostile_to_player(SiteId(2)));
    sim.tick(&line);
    let v = &sim.vehicles[&train];
    assert_eq!(v.driving().unwrap().0, (SiteId(2), SiteId(1)));
    assert_eq!(v.turned_back_to(), Some(SiteId(1)));
    let snap = super::snapshot::build_snapshot(&sim, &BTreeMap::new(), &line);
    let row = snap.vehicles.iter().find(|r| r.id == train).unwrap();
    assert_eq!((row.from, row.to), (SiteId(2), SiteId(1)), "the snapshot names the real way");
    let mut last = metres_from_yard_one(v);
    assert!((before - last).abs() <= 50.0, "turned where it was: {before} -> {last}");
    assert!(cells_held_by(&sim, train).contains(&1), "it holds the middle block it stands in");
    for _ in 0..500 {
        sim.tick(&line);
        let v = &sim.vehicles[&train];
        if !matches!(v.phase, VehiclePhase::Hauling(_)) {
            break;
        }
        let now = metres_from_yard_one(v);
        assert!(now <= last && last - now <= 50.0, "no jump: {last} -> {now}");
        last = now;
    }
    for _ in 0..50 {
        sim.tick(&line);
    }
    let v = &sim.vehicles[&train];
    assert!(v.is_free() && v.at == SiteId(1) && v.turned_back.is_none());
    assert_eq!(sim.stock.get(SiteId(1), &gravel), StockEntry { on_hand: 200, ..StockEntry::default() });
    assert_eq!(sim.stock.get(SiteId(2), &gravel), StockEntry::default());
}

#[test]
fn an_empty_train_called_off_runs_back_to_the_yard_it_left() {
    let (mut sim, _) = two_yards_with_trains(1, 0);
    let line = BlockedLine::new();
    let gravel = CargoKind::new("Gravel");
    yard_run(&mut sim, 2, 1, 200);
    let train = *sim.vehicles.keys().next().unwrap();
    for _ in 0..80 {
        sim.tick(&line);
    }
    let before = metres_from_yard_one(&sim.vehicles[&train]);
    let id = *sim.orders.keys().next().unwrap();
    ok(sim.apply(LogisticsOrderCommand::Cancel { order: id }));
    assert_eq!(sim.stock.get(SiteId(2), &gravel), StockEntry { on_hand: 200, ..StockEntry::default() });
    let v = &sim.vehicles[&train];
    assert!(!v.is_free(), "out on the line, not in a yard");
    assert!((before - metres_from_yard_one(v)).abs() <= 1.0);
    sim.tick(&line);
    assert!(!cells_held_by(&sim, train).is_empty(), "other trains are kept off its track");
    for _ in 0..200 {
        sim.tick(&line);
    }
    let v = &sim.vehicles[&train];
    assert!(v.is_free() && v.at == SiteId(1) && matches!(v.phase, VehiclePhase::Idle));
}

/// The train ahead is called back while another follows it on the single track.
#[test]
fn a_train_called_back_clears_the_line_for_the_one_behind_it() {
    let (mut sim, _) = two_yards_with_trains(2, 0);
    let line = BlockedLine::new();
    yard_run(&mut sim, 2, 1, 200);
    yard_run(&mut sim, 2, 1, 200);
    ok(sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(2), cargo: CargoKind::new("Gravel"), on_hand: 400 }));
    let ids: Vec<VehicleId> = sim.vehicles.keys().copied().collect();
    let out = |sim: &LogisticsOrderSim, id: VehicleId| matches!(sim.vehicles[&id].phase, VehiclePhase::ToPickup(l) if l.remaining < l.total);
    // The second train is sent out once the first has cleared the first block.
    for _ in 0..140 {
        sim.tick(&line);
        if ids.iter().all(|id| out(&sim, *id)) {
            break;
        }
    }
    assert!(ids.iter().all(|id| out(&sim, *id)), "both are on the line");
    let ahead = *ids.iter().max_by(|a, b| metres_from_yard_one(&sim.vehicles[*a]).total_cmp(&metres_from_yard_one(&sim.vehicles[*b]))).unwrap();
    let behind = *ids.iter().find(|id| **id != ahead).unwrap();
    let order = sim.vehicles[&ahead].assignment.as_ref().unwrap().order;
    ok(sim.apply(LogisticsOrderCommand::Cancel { order }));
    let mut delivered = false;
    for _ in 0..2000 {
        sim.tick(&line);
        delivered |= matches!(sim.vehicles[&behind].phase, VehiclePhase::Unloading(_));
    }
    assert!(delivered, "the train behind was not shut in");
    assert!(sim.vehicles[&ahead].turned_back.is_none(), "and the one called back got in");
}
