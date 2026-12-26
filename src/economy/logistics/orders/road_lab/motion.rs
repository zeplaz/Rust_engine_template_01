//! Headless Bevy schedule with actual planner, order step and watchdog systems.
//! It samples managed trips' confirmed simulation pose, not a rigid-body contact pose.
//! No physics, rendering, damage, or world generation is implied by this fixture.
use super::disruptions::{
    BYPASS, EAST, LOCAL, PRIMARY, SIDE, WEST, directory, flood_bypass, terrain,
};
use super::*;
use crate::economy::logistics::orders::plugin::step_logistics_orders_system;
use crate::economy::logistics::orders::suffix::SuffixFailure;
use crate::economy::logistics::orders::stuck_watchdog::{
    TruckStuckBook, TruckStuckTuning, trip_of, trip_position_m, truck_stuck_watchdog_system,
};
use crate::entities::components::Waypoints;
use crate::systems::navigation::{
    LogisticsGridPathScratch, LogisticsPathConcernRegistry, TruckMotionLeg,
    plan_site_leg_routes_system, sync_truck_motion_waypoints_system,
};
use crate::systems::sim_control::{SimControlState, SimStepClock};
use crate::systems::transport::{TransportEdgeDirectory, TransportNavExport};
use crate::systems::water::FloodRouteBlockBook;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use bevy::prelude::*;

fn app(fleet: usize, bypass_only: bool) -> (App, Vec<VehicleId>) {
    let (mut sim, _) = world();
    let ids = (0..fleet)
        .map(|_| truck(&mut sim, OwnerId::PLAYER, 10))
        .collect::<Vec<_>>();
    stock(&mut sim, DEPOT, cement(), fleet as u32 * 10);
    run(&mut sim, cement(), SITE, fleet as u32 * 10);
    let mut dir = directory();
    if bypass_only {
        dir.by_edge.remove(&PRIMARY);
    }
    let mut registry = LogisticsSiteRegistry::default();
    for (site, tile) in [(DEPOT, WEST), (SITE, EAST), (FRONT, LOCAL)] {
        registry
            .travel
            .positions
            .insert(site, (tile * TILE_METRES_GAMEPLAY).to_array());
    }
    let mut app = App::new();
    app.insert_resource(LogisticsOrderSimRes {
        sim,
        last_outcomes: vec![],
    })
    .insert_resource(registry)
    .insert_resource(dir)
    .insert_resource(terrain())
    .init_resource::<TransportNavExport>()
    .init_resource::<FloodRouteBlockBook>()
    .init_resource::<SiteLegRouteBook>()
    .init_resource::<LegReplanRequests>()
    .init_resource::<LogisticsGridPathScratch>()
    .init_resource::<LogisticsPathConcernRegistry>()
    .init_resource::<TruckStuckTuning>()
    .init_resource::<TruckStuckBook>()
    .init_resource::<SimControlState>()
    .insert_resource(SimStepClock {
        step_micros: 1_000_000,
        due: 1,
        ..Default::default()
    })
    // Production owner sets: planner/sync = NavSets::MotionCalculation; step/watchdog
    // = LogisticsOrdersSet::Step. In isolation we explicitly drive planner before step
    // to give the closure the strongest opportunity to take effect.
    .add_systems(
        Update,
        (
            plan_site_leg_routes_system,
            step_logistics_orders_system,
            truck_stuck_watchdog_system,
            sync_truck_motion_waypoints_system,
        )
            .chain(),
    );
    for &id in &ids {
        app.world_mut().spawn((
            TruckMotionLeg::new(id),
            Waypoints {
                points: vec![],
                current_waypoint_index: 0,
            },
        ));
    }
    (app, ids)
}

/// Closure tests need the whole fleet on one stretch: let the trucks leave together.
fn leave_together(app: &mut App) {
    app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.config.road_exit_gap_m = 0.0;
}

fn frame(app: &mut App) {
    app.world_mut().resource_mut::<SimStepClock>().steps += 1;
    app.update();
}

fn position(app: &App, id: VehicleId) -> Option<Vec2> {
    let world = app.world();
    let v = &world.resource::<LogisticsOrderSimRes>().sim.vehicles[&id];
    if v.unknown_legacy_held { return None; }
    if let Some(trip) = &v.road_trip {
        return Some(Vec2::from_array(trip.confirmed_pose_m()));
    }
    let (pair, fraction) = trip_of(v)?;
    trip_position_m(
        pair,
        fraction,
        Some(world.resource::<SiteLegRouteBook>()),
        world.resource::<LogisticsSiteRegistry>(),
    )
}

fn awaiting_delivery(app: &App) -> u32 {
    app.world()
        .resource::<LogisticsOrderSimRes>()
        .sim
        .stock
        .get(SITE, &cement())
        .on_hand
}

fn stable_motion(fleet: usize) {
    let (mut app, ids) = app(fleet, true);
    // Trucks leave the depot one at a time, 3 ticks apart here: the depot stands on the road.
    let window = 1200 + 3 * fleet as u64;
    let case = format!("stable_bypass_{fleet}");
    let replay = if fleet == 16 {
        "road_lab_scale_stable_motion -- --nocapture".to_string()
    } else {
        format!("road_lab_scale_{fleet}_motion -- --ignored --nocapture")
    };
    let report =
        |kind, tick, data| emit_scale(kind, 77, "fixture", "motion_fixture", &case, tick, data);
    report(
        "manifest",
        0,
        serde_json::json!({
            "expected_windows":1,"window_ticks":[window],
            "replay_command":format!("powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib {replay}"),
            "actual":{"nodes":7,"edges":6,"directed_edges":12,"depots":1,"sites":2,"fleet":fleet,"orders":1,"tiles":SIDE},
            "targets":{"fleet":fleet},
            "limitations":["managed positions are confirmed simulation poses; legacy trips use route projections","no collision/capacity claim","no full-world or render capture", "same route shared by this local fixture"]
        }),
    );
    let start = std::time::Instant::now();
    let mut last_pos = BTreeMap::<VehicleId, Vec2>::new();
    let mut crossed = std::collections::BTreeSet::new();
    let mut turned = std::collections::BTreeSet::new();
    let mut samples = 0;
    let mut max_step = 0.0f32;
    let mut ticks = 0;
    let mut delivery_tick = 0;
    while ticks < window {
        frame(&mut app);
        ticks += 1;
        // Loaded together, driving the same road: never inside each other once under way. Positions
        // are on the centre line, so a truck passing one that drives home the other way is no overlap.
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        let driving: Vec<_> = sim.vehicles.values()
            .filter_map(|v| {
                let t = v.road_trip.as_ref().filter(|t| t.fraction() > 0.0)?;
                Some((v.driving()?.0, Vec2::from_array(t.confirmed_pose_m())))
            })
            .collect();
        for (i, (way, a)) in driving.iter().enumerate() {
            assert!(
                driving[i + 1..].iter().all(|(w, b)| w != way || a.distance(*b) > 9.0),
                "tick {ticks}: trucks share a spot at {a:?}"
            );
        }
        if delivery_tick == 0 && awaiting_delivery(&app) == fleet as u32 * 10 {
            delivery_tick = ticks;
        }
        for &id in &ids {
            if let Some(pos) = position(&app, id) {
                samples += 1;
                let tile = pos / TILE_METRES_GAMEPLAY;
                if let Some(prior) = last_pos.insert(id, pos) {
                    let d = prior.distance(pos);
                    max_step = max_step.max(d);
                    // Speed bound for stable single-speed route (with generous float tolerance).
                    assert!(d <= 10.01, "vehicle {id:?} tick {ticks} jumped {d}m");
                }
                if (30.0..35.0).contains(&tile.x) {
                    assert!((tile.y - 40.5).abs() < 0.01, "river crossed off the bypass");
                    crossed.insert(id);
                }
                if tile.y > 39.0 {
                    turned.insert(id);
                }
            }
        }
    }
    assert_eq!(awaiting_delivery(&app), fleet as u32 * 10);
    assert_eq!(crossed.len(), fleet, "every truck must cross the bypass");
    assert_eq!(turned.len(), fleet);
    let world = app.world();
    let book = world.resource::<SiteLegRouteBook>();
    let plan = &book.legs[&(DEPOT, SITE)];
    assert!(plan.is_reachable());
    assert!(plan.route.points.iter().any(|p| p.y > 39.0));
    let sim = &world.resource::<LogisticsOrderSimRes>().sim;
    assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert!(sim.vehicles.values().all(Vehicle::is_free));
    report(
        "window",
        ticks,
        serde_json::json!({
            "phase":"bypass delivery","position_samples":samples,"trucks_crossed":crossed.len(),"trucks_turned":turned.len(),
        "delivered":awaiting_delivery(&app),"delivery_tick":delivery_tick,"max_projected_step_m":max_step,"route_revision":plan.version,
            "route_points":plan.route.points.iter().map(|p|[p.x,p.y]).collect::<Vec<_>>(),
            "host_ms":start.elapsed().as_secs_f64()*1000.0
        }),
    );
    report("complete", ticks, serde_json::json!({"status":"pass"}));
}

#[test]
fn road_lab_scale_stable_motion() {
    stable_motion(16);
}

#[test]
#[ignore = "opt-in 64 order-sim vehicles; not a rigid-body simulation"]
fn road_lab_scale_64_motion() {
    stable_motion(64);
}

#[test]
#[ignore = "opt-in 256 order-sim vehicles; not a rigid-body simulation"]
fn road_lab_scale_256_motion() {
    stable_motion(256);
}

/// Every truck is held, and each reports the same cause.
fn assert_hold_reason(app: &App, ids: &[VehicleId], reason: SuffixFailure) {
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    for id in ids {
        let trip = sim.vehicles[id].road_trip.as_ref().expect("held trip");
        assert!(trip.is_held(), "hold for {id:?}");
        assert_eq!(trip.hold_reason, Some(reason), "hold reason for {id:?}");
    }
}

// Check both physical stock and the bookkeeping for assigned and loaded cargo.
fn assert_closure_conservation(app: &App) {
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    let src = sim.stock.get(DEPOT, &cement());
    let dst = sim.stock.get(SITE, &cement());
    let mut loaded = 0;
    let mut reserved = 0;
    for v in sim.vehicles.values() {
        if let Some(a) = &v.assignment {
            assert_eq!((a.source, a.sink, &a.cargo), (DEPOT, SITE, &cement()));
            if v.phase.is_loaded() {
                loaded += a.load;
            } else {
                reserved += a.load;
            }
        }
    }
    assert_eq!(
        src.on_hand + dst.on_hand + loaded,
        sim.vehicles.len() as u32 * 10,
        "cargo conservation"
    );
    assert_eq!(src.reserved_out, reserved, "source reservations");
    assert_eq!(dst.inbound, loaded + reserved, "sink inbound");
}

fn active_closure_motion(city: Option<bool>) {
    let (mut app, ids) = app(16, false);
    leave_together(&mut app);
    let make_directory = || {
        if city.is_some() {
            super::disruptions::city_directory()
        } else {
            directory()
        }
    };
    if let Some(dense) = city {
        app.world_mut().insert_resource(make_directory());
        app.world_mut()
            .insert_resource(super::disruptions::city_terrain(dense));
        let mut registry = app.world_mut().resource_mut::<LogisticsSiteRegistry>();
        for (site, tile) in [
            (DEPOT, Vec2::new(2.5, 18.5)),
            (SITE, Vec2::new(126.5, 18.5)),
            (FRONT, Vec2::new(2.5, 98.5)),
        ] {
            registry
                .travel
                .positions
                .insert(site, (tile * TILE_METRES_GAMEPLAY).to_array());
        }
    }
    if city.is_some() {
        let directory = app.world().resource::<TransportEdgeDirectory>();
        let terrain = app
            .world()
            .resource::<crate::systems::navigation::offroad_speed::OffroadSpeedField>();
        let mut alternate = make_directory();
        alternate.by_edge.remove(&PRIMARY);
        // Exercise the street lattice at sixteen latitudes, in addition to the
        // actual managed delivery corridor; unused capacity is not a scale claim.
        for y in (2..128).step_by(8) {
            let a = Vec2::new(2.5, y as f32 + 0.5);
            let b = Vec2::new(126.5, y as f32 + 0.5);
            let direct =
                super::disruptions::drive(directory, terrain, None, a, b).expect("city connection");
            let bypass = super::disruptions::drive(&alternate, terrain, None, a, b)
                .expect("city alternative");
            assert!(direct.points.iter().any(|p| p.x > 66.0));
            assert!(bypass.points.iter().any(|p| (p.y - 98.5).abs() < 0.01));
        }
    }
    let case = match city {
        None => "active_closure",
        Some(false) => "city_sparse_closure",
        Some(true) => "city_dense_closure",
    };
    let dir = app.world().resource::<TransportEdgeDirectory>();
    let nodes = dir
        .by_edge
        .values()
        .flat_map(|e| [&e.head_key, &e.tail_key])
        .collect::<std::collections::HashSet<_>>()
        .len();
    let edges = dir.by_edge.len();
    let walls = app
        .world()
        .resource::<crate::systems::navigation::offroad_speed::OffroadSpeedField>()
        .walls;
    if let Some(dense) = city {
        assert_eq!((nodes, edges), (1024, 1954), "full connected city lattice");
        let sparse_walls = super::disruptions::city_terrain(false).walls;
        let dense_walls = super::disruptions::city_terrain(true).walls;
        assert!(dense_walls > sparse_walls && sparse_walls > 128 * 3);
        assert_eq!(walls, if dense { dense_walls } else { sparse_walls });
    }
    let report = |kind, tick, data| {
        emit_scale(kind, 77, "fixture", "motion_fixture", case, tick, data);
    };
    report(
        "manifest",
        0,
        serde_json::json!({
            "expected_windows": 3, "window_ticks": [160, 240, if city.is_some() { 2400 } else { 840 }],
            "replay_command":format!("powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib {} -- {}--nocapture", match city {None => "road_lab_scale_active_closure_motion", Some(false) => "road_lab_scale_city_sparse_closure_motion", Some(true) => "road_lab_scale_city_dense_closure_motion"}, if city.is_some() {"--ignored "} else {""}),
            "actual":{"nodes":nodes,"edges":edges,"directed_edges":edges*2,"depots":1,"sites":2,"fleet":16,"orders":1,"tiles":if city.is_some() {128} else {SIDE},"wall_tiles":walls,"dense_obstacles":city,"additional_cross_city_route_pairs":if city.is_some() {16} else {0}},
            "targets":{"fleet":16},
            "limitations":["published connection and mobility snapshot injection; not generated City","confirmed simulation pose, no physical tyre contact","building and yard wall masks are injected, no building collision owner","vegetation owner is not scheduled: no with/without vegetation claim","no hydrology, bridge structural physics, rendering or live player observation","16 managed trucks share one delivery corridor; 16 other pairs exercise routing only"]
        }),
    );
    let mut ticks = 0u64;
    let before = loop {
        assert!(
            ticks < 300,
            "fleet should approach the crossing while loaded"
        );
        frame(&mut app);
        ticks += 1;
        assert_closure_conservation(&app);
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        let ready = ids.iter().all(|id| {
            let v = &sim.vehicles[id];
            matches!(v.phase, VehiclePhase::Hauling(_)) && v.road_trip.is_some()
        });
        if ready {
            let poses: Vec<_> = ids
                .iter()
                .map(|id| position(&app, *id).expect("confirmed pose"))
                .collect();
            let tile = poses[0] / TILE_METRES_GAMEPLAY;
            if tile.x >= 20.0 && tile.x < 29.0 {
                break poses;
            }
        }
    };
    let original = app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)]
        .route
        .points
        .clone();
    let original_version = app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)].version;
    // The closed occupied span is a stronger constraint than just a closed downstream route.
    // Keep this control distinct from the exact-pose bypass recovery test.
    let occupied: std::collections::HashSet<_> = ids.iter().filter_map(|id| {
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        let trip = sim.vehicles[id].road_trip.as_ref()?;
        match trip.provenance.get(trip.segment)? {
            crate::economy::logistics::routes::RoadSpan::Edge { id, .. } => Some(*id),
            _ => None,
        }
    }).collect();
    // Closed, not removed: a truck leaves a road that is gone, but not one that is shut.
    let closed = crate::strategic::LogisticsGraph {
        edges: occupied.iter().map(|id| crate::strategic::LogisticsEdge {
            from: crate::strategic::LogisticsNodeId(0),
            to: crate::strategic::LogisticsNodeId(0),
            transport_edge: Some(*id),
            capacity: 1.0,
            disruption: 1.0,
            traversal_cost: 1.0,
        }).collect(),
        ..Default::default()
    };
    assert!(ticks < 80, "closure must leave a sustained hold window");
    assert_eq!(awaiting_delivery(&app), 0);
    app.world_mut()
        .resource_mut::<TransportEdgeDirectory>()
        .by_edge
        .remove(&PRIMARY);
    app.world_mut()
        .resource_mut::<TransportEdgeDirectory>()
        .by_edge
        .remove(&BYPASS);
    app.world_mut().insert_resource(closed);
    app.world_mut().insert_resource(flood_bypass());
    // The watchdog's four other pairs consume the planner's first-frame budget.
    // The active cached route must be marked pending even though it is not re-planned yet.
    app.world_mut().resource_mut::<LegReplanRequests>().0.extend([
        (SITE, DEPOT), (DEPOT, FRONT), (FRONT, DEPOT), (FRONT, SITE),
    ]);
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(100));
    app.insert_resource(time).add_systems(
        Update,
        crate::systems::navigation::advance_truck_draw_fraction_system
            .after(sync_truck_motion_waypoints_system),
    );
    report(
        "event",
        ticks,
        serde_json::json!({"event":"both crossings closed","position_m":before[0].to_array()}),
    );

    let assert_held = |app: &App| {
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        for (id, pos) in ids.iter().zip(&before) {
            let v = &sim.vehicles[id];
            let trip = v.road_trip.as_ref().expect("loaded trip retained");
            assert!(
                matches!(v.phase, VehiclePhase::Hauling(_)),
                "phase for {id:?}"
            );
            assert!(trip.is_held(), "hold for {id:?}");
            assert_eq!(position(app, *id), Some(*pos), "confirmed pose for {id:?}");
        }
        assert_eq!(awaiting_delivery(app), 0);
        assert_closure_conservation(app);
    };
    frame(&mut app);
    ticks += 1;
    {
        let book = app.world().resource::<SiteLegRouteBook>();
        assert!(book.pending.contains(&(DEPOT, SITE)), "budget-deferred active leg must be pending");
        assert_eq!(book.legs[&(DEPOT, SITE)].version, original_version);
    }
    assert_held(&app);
    // Read the presentation proxy after sync and its wall-time glide system, not the sim pose alone.
    let assert_proxy = |app: &mut App| {
        let world = app.world_mut();
        let registry = world.resource::<LogisticsSiteRegistry>();
        let sim = &world.resource::<LogisticsOrderSimRes>().sim;
        let snap = build_snapshot(sim, &registry.meta, &registry.travel);
        assert_eq!(snap.vehicles.len(), ids.len());
        assert!(!snap.orders.is_empty() && snap.orders.iter().all(|o| o.next_eta_ticks.is_none()));
        for row in &snap.vehicles {
            let idx = ids.iter().position(|id| *id == row.id).unwrap();
            assert!(row.road_held && !row.unknown_legacy_held);
            assert_eq!(row.confirmed_pose_m, Some(before[idx].to_array()));
        }
        let mut query = world.query::<(&TruckMotionLeg, &Waypoints)>();
        let mut seen = std::collections::BTreeSet::new();
        for (leg, wp) in query.iter(world) {
            assert!(seen.insert(leg.vehicle_id), "duplicate truck proxy");
            let idx = ids.iter().position(|id| *id == leg.vehicle_id).unwrap();
            // Truck view samples shown_fraction after the glide, independently of the cursor.
            for (layer, fraction) in [("confirmed", leg.draw_fraction), ("shown", leg.shown_fraction)] {
                let (pose, _) = crate::systems::navigation::point_along_polyline(
                    &wp.points, fraction,
                ).expect("held proxy geometry");
                assert!(pose.distance(before[idx]) < 0.01, "held {layer} drift: {pose:?} vs {:?}", before[idx]);
            }
        }
        assert_eq!(seen.len(), ids.len(), "missing held truck proxy");
    };
    assert_proxy(&mut app);
    while ticks < 160 {
        frame(&mut app);
        ticks += 1;
        assert_held(&app);
        assert_proxy(&mut app);
    }
    assert!(!app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)].is_reachable());
    // Policy: a truck standing on a shut road stays where it is, bypass or not.
    assert_hold_reason(&app, &ids, SuffixFailure::BlockedOccupied);
    report(
        "window",
        ticks,
        serde_json::json!({"phase":"total cut","held":ids.len(),"east_delivered":0}),
    );

    // The bypass is reachable, but its different geometry cannot reseat a loaded truck.
    let mut bypass = make_directory();
    bypass.by_edge.remove(&PRIMARY);
    app.world_mut().insert_resource(bypass);
    app.world_mut()
        .insert_resource(FloodRouteBlockBook::default());
    while ticks < 240 {
        frame(&mut app);
        ticks += 1;
        assert_held(&app);
        assert_proxy(&mut app);
    }
    let plan = &app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)];
    assert!(plan.is_reachable(), "bypass planner should find a route");
    assert_ne!(
        plan.route.points, original,
        "bypass must have different geometry"
    );
    assert_hold_reason(&app, &ids, SuffixFailure::BlockedOccupied);
    report(
        "window",
        ticks,
        serde_json::json!({"phase":"changed geometry","held":ids.len(),"east_delivered":0,"route_points":plan.route.points.iter().map(|p| [p.x,p.y]).collect::<Vec<_>>()}),
    );

    // Restoring the original geometry permits continuation from the confirmed cursor.
    app.world_mut().insert_resource(make_directory());
    app.world_mut().remove_resource::<crate::strategic::LogisticsGraph>();
    let mut previous = before.clone();
    let mut crossed = std::collections::BTreeSet::new();
    let end_tick = if city.is_some() { 2400 } else { 840 };
    while ticks < end_tick {
        frame(&mut app);
        ticks += 1;
        assert_closure_conservation(&app);
        for (i, id) in ids.iter().enumerate() {
            if let Some(pos) = position(&app, *id) {
                let distance = previous[i].distance(pos);
                assert!(
                    distance <= 10.01,
                    "vehicle {id:?} tick {ticks} moved {distance} m"
                );
                previous[i] = pos;
                if city.is_some() {
                    let tile = pos / TILE_METRES_GAMEPLAY;
                    if (63.0..66.0).contains(&tile.x) {
                        assert!(
                            (tile.y - 18.5).abs() < 0.01,
                            "confirmed pose left restored bridge"
                        );
                        crossed.insert(*id);
                    }
                }
            }
        }
    }
    assert_eq!(
        awaiting_delivery(&app),
        160,
        "identical geometry must resume delivery"
    );
    if city.is_some() {
        assert_eq!(
            crossed.len(),
            ids.len(),
            "all managed trucks crossed the restored bridge"
        );
    }
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    assert_eq!(sim.stock.get(DEPOT, &cement()), StockEntry::default());
    assert_eq!(
        sim.stock.get(SITE, &cement()),
        StockEntry {
            on_hand: 160,
            ..Default::default()
        }
    );
    assert!(sim.vehicles.values().all(Vehicle::is_free));
    report(
        "window",
        ticks,
        serde_json::json!({"phase":"original restored","east_delivered":160,"source_reserved":0,"sink_inbound":0,"trucks_observed_on_restored_bridge":crossed.len()}),
    );
    report("complete", ticks, serde_json::json!({"status":"pass"}));
}

#[test]
fn road_lab_scale_active_closure_motion() {
    active_closure_motion(None);
}

#[test]
fn road_lab_exact_pose_suffix_recovery_distinct_fleet() {
    use crate::economy::logistics::routes::RoadSpan;
    for fleet in [16, 64] {
        let (mut app, ids) = app(fleet, false);
        leave_together(&mut app);
        let cap = crate::infrastructure::road_tier_table().offroad_speed_mps();
        for (i, id) in ids.iter().enumerate() {
            app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.vehicles.get_mut(id).unwrap().speed_mps = cap * (0.60 + 0.30 * i as f32 / fleet as f32);
        }
        let before = loop {
            frame(&mut app);
            let world = app.world();
            assert!(world.resource::<SimStepClock>().steps < 150, "fleet must reach occupied road before closure");
            let sim = &world.resource::<LogisticsOrderSimRes>().sim;
            if ids.iter().all(|id| sim.vehicles[id].road_trip.as_ref().is_some_and(|t|
                matches!(t.provenance.get(t.segment), Some(RoadSpan::Edge { id: TransportEdgeId(1), .. }))
                && t.confirmed_pose_m()[0] > 8.0 * TILE_METRES_GAMEPLAY)) {
                break ids.iter().map(|id| position(&app,*id).unwrap()).collect::<Vec<_>>();
            }
        };
        assert!(before.windows(2).any(|w| w[0] != w[1]), "fleet must exercise distinct confirmed origins");
        {
            // Equal-count topology replacement must also invalidate the accepted pair plan.
            let mut directory = app.world_mut().resource_mut::<TransportEdgeDirectory>();
            let mut detached = directory.by_edge.remove(&PRIMARY).unwrap();
            detached.head_key = "t1_1".into(); detached.tail_key = "t1_2".into();
            directory.by_edge.insert(TransportEdgeId(9999), detached);
        }
        let mut previous = before;
        let mut accepted = std::collections::BTreeSet::new();
        let mut peak_work = 0;
        let mut max_step_m = 0.0_f32;
        let mut suffix_publications = 0;
        for _ in 0..3000 {
            let published = app.world().resource::<SiteLegRouteBook>().revision;
            let cleared = app.world().resource::<SiteLegRouteBook>().suffix_clearance.clone();
            frame(&mut app);
            assert_closure_conservation(&app);
            // Every planner item publishes a revision (pair plan or suffix result) or grants a
            // clearance; together they stay inside the shared per-frame budget of four.
            let book = app.world().resource::<SiteLegRouteBook>();
            let revalidated = book.suffix_clearance.iter()
                .filter(|(id, c)| c.revision <= published && cleared.get(id) != Some(c))
                .count() as u64;
            let work = book.revision - published + revalidated;
            suffix_publications += book.suffix_results.values().filter(|r| r.revision > published).count();
            assert!(work <= 4, "planner did {work} items in one frame for {fleet} trucks");
            peak_work = peak_work.max(work);
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            for (i,id) in ids.iter().enumerate() {
                let v = &sim.vehicles[id];
                if let Some(trip) = &v.road_trip {
                    let pose = Vec2::from_array(trip.confirmed_pose_m());
                    let step_m = pose.distance(previous[i]);
                    max_step_m = max_step_m.max(step_m);
                    assert!(step_m <= v.speed_mps + 0.02, "suffix jumped for {id:?}");
                    previous[i] = pose;
                    if trip.is_suffix { accepted.insert(*id); }
                    if (30.0..35.0).contains(&(pose.x / TILE_METRES_GAMEPLAY)) {
                        assert!((pose.y / TILE_METRES_GAMEPLAY - 40.5).abs() < 0.01, "crossed closed bridge");
                    }
                }
            }
            if awaiting_delivery(&app) == fleet as u32 * 10 { break; }
        }
        assert!(peak_work > 0, "recovery must be visible in published planner work");
        println!("fleet={fleet} suffix_publications={suffix_publications} peak_planner_items={peak_work} max_step_m={max_step_m:.3}");
        assert_eq!(accepted.len(), fleet, "all distinct vehicles require validated recovery");
        assert_eq!(awaiting_delivery(&app), fleet as u32 * 10);
        assert_eq!(app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(SITE, &cement()).inbound, 0);
    }
}

/// Dam run, 2026-12-24: 34 trucks stood in their own yard for good, "road held" on a way home of
/// no length, after the road to their job was cut before they pulled out.
#[test]
fn a_truck_called_back_before_it_left_its_yard_is_free_again() {
    let (mut app, ids) = app(8, false);
    let sim = |app: &App| app.world().resource::<LogisticsOrderSimRes>().sim.clone();
    while !sim(&app).vehicles.values().any(|v| v.road_trip.as_ref().is_some_and(|t| t.fraction() > 0.0)) {
        frame(&mut app);
        assert!(app.world().resource::<SimStepClock>().steps < 200, "a truck must leave");
    }
    let waiting: Vec<_> = ids
        .iter()
        .copied()
        .filter(|id| sim(&app).vehicles[id].road_trip.as_ref().is_some_and(|t| t.fraction() == 0.0))
        .collect();
    assert!(!waiting.is_empty(), "the others wait at the gate");
    let mut cut = directory();
    for edge in [TransportEdgeId(1), PRIMARY, BYPASS] {
        cut.by_edge.remove(&edge);
    }
    app.world_mut().insert_resource(cut);
    for _ in 0..600 {
        frame(&mut app);
        // Loads called back are bound for the depot again, so only the total is fixed.
        let now = sim(&app);
        let carried: u32 = now.vehicles.values().filter(|v| v.phase.is_loaded())
            .filter_map(|v| v.assignment.as_ref()).map(|a| a.load).sum();
        let stored = now.stock.get(DEPOT, &cement()).on_hand + now.stock.get(SITE, &cement()).on_hand;
        assert_eq!(stored + carried, 80, "no cargo lost or made");
    }
    let sim = sim(&app);
    for id in waiting {
        let v = &sim.vehicles[&id];
        assert!(v.is_free() && v.road_trip.is_none(), "{id:?} still held: {:?}", v.road_trip);
    }
}

/// Policy for a road removed (not shut) under a truck on dry ground: with no crossing it holds in
/// place; once a bypass exists it finishes the old stretch off-road, then follows the bypass.
#[test]
fn road_lab_removed_occupied_road_isolates_then_bypasses() {
    use crate::economy::logistics::routes::RoadSpan;
    let (mut app, ids) = app(16, false);
    leave_together(&mut app);
    let before = loop {
        frame(&mut app);
        assert!(app.world().resource::<SimStepClock>().steps < 150, "fleet must reach the approach road");
        assert_closure_conservation(&app);
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        if ids.iter().all(|id| sim.vehicles[id].road_trip.as_ref().is_some_and(|t|
            matches!(t.provenance.get(t.segment), Some(RoadSpan::Edge { id: TransportEdgeId(1), .. }))
            && t.confirmed_pose_m()[0] > 8.0 * TILE_METRES_GAMEPLAY)) {
            break ids.iter().map(|id| position(&app, *id).unwrap()).collect::<Vec<_>>();
        }
    };
    let mut removed = directory();
    removed.by_edge.remove(&TransportEdgeId(1));
    removed.by_edge.remove(&PRIMARY);
    let mut isolated = directory();
    isolated.by_edge.remove(&TransportEdgeId(1));
    isolated.by_edge.remove(&PRIMARY);
    isolated.by_edge.remove(&BYPASS);
    app.world_mut().insert_resource(isolated);
    for _ in 0..60 {
        frame(&mut app);
        assert_closure_conservation(&app);
        for (id, pos) in ids.iter().zip(&before) {
            assert_eq!(position(&app, *id), Some(*pos), "isolated truck moved: {id:?}");
        }
    }
    assert_eq!(awaiting_delivery(&app), 0);
    assert_hold_reason(&app, &ids, SuffixFailure::NoRoute);

    app.world_mut().insert_resource(removed);
    let mut previous = before;
    let mut crossed = std::collections::BTreeSet::new();
    let mut first_divergence = None;
    for elapsed in 1..=3000u64 {
        frame(&mut app);
        assert_closure_conservation(&app);
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        for (i, id) in ids.iter().enumerate() {
            let v = &sim.vehicles[id];
            // Once unloaded, the empty drive home is not part of this case.
            if !matches!(v.phase, VehiclePhase::Hauling(_)) { continue; }
            let Some(trip) = &v.road_trip else { continue; };
            let pose = Vec2::from_array(trip.confirmed_pose_m());
            assert!(pose.distance(previous[i]) <= v.speed_mps + 0.02, "jump after removal for {id:?}");
            previous[i] = pose;
            let tile = pose / TILE_METRES_GAMEPLAY;
            if (tile.y - 12.5).abs() > 0.01 && first_divergence.is_none() {
                first_divergence = Some((elapsed, *id, tile));
            }
            if (30.0..35.0).contains(&tile.x) {
                assert!((tile.y - 40.5).abs() < 0.01, "crossed the removed bridge");
                crossed.insert(*id);
            }
        }
        if awaiting_delivery(&app) == 160 { break; }
    }
    let (tick, id, tile) = first_divergence.expect("bypass leaves the original line");
    println!("first divergence: tick {tick} after bypass, {id:?}, tile {tile:?}");
    assert!((tile.x - 29.5).abs() < 0.01, "left the old stretch before its junction: {tile:?}");
    assert_eq!(crossed.len(), ids.len(), "every truck used the bypass");
    assert_eq!(awaiting_delivery(&app), 160);
    assert_eq!(app.world().resource::<LogisticsOrderSimRes>().sim.stock.get(SITE, &cement()).inbound, 0);
}

#[test]
#[ignore = "opt-in representative 1024-node geometry; 16 managed trucks, injected mobility walls"]
fn road_lab_scale_city_sparse_closure_motion() {
    active_closure_motion(Some(false));
}

#[test]
#[ignore = "opt-in representative 1024-node geometry; 16 managed trucks, injected mobility walls"]
fn road_lab_scale_city_dense_closure_motion() {
    active_closure_motion(Some(true));
}
