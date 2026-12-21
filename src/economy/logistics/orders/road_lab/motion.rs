//! Headless Bevy schedule with actual planner, order step and watchdog systems.
//! It samples managed trips' confirmed simulation pose, not a rigid-body contact pose.
//! No physics, rendering, damage, or world generation is implied by this fixture.
use super::disruptions::{
    BYPASS, EAST, LOCAL, PRIMARY, SIDE, WEST, directory, flood_bypass, terrain,
};
use super::*;
use crate::economy::logistics::orders::plugin::step_logistics_orders_system;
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

fn frame(app: &mut App) {
    app.world_mut().resource_mut::<SimStepClock>().steps += 1;
    app.update();
}

fn position(app: &App, id: VehicleId) -> Option<Vec2> {
    let world = app.world();
    let v = &world.resource::<LogisticsOrderSimRes>().sim.vehicles[&id];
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
            "expected_windows":1,"window_ticks":[1200],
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
    while ticks < 1200 {
        frame(&mut app);
        ticks += 1;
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
    assert_eq!(src.on_hand + dst.on_hand + loaded, 160, "cargo conservation");
    assert_eq!(src.reserved_out, reserved, "source reservations");
    assert_eq!(dst.inbound, loaded + reserved, "sink inbound");
}

#[test]
fn road_lab_scale_active_closure_motion() {
    let (mut app, ids) = app(16, false);
    let report = |kind, tick, data| {
        emit_scale(kind, 77, "fixture", "motion_fixture", "active_closure", tick, data);
    };
    report(
        "manifest",
        0,
        serde_json::json!({
            "expected_windows": 3, "window_ticks": [160, 240, 840],
            "replay_command":"powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_active_closure_motion -- --nocapture",
            "actual":{"nodes":7,"edges":7,"directed_edges":14,"depots":1,"sites":2,"fleet":16,"orders":1,"tiles":SIDE},
            "targets":{"fleet":16},
            "limitations":["published input injection","confirmed simulation pose, no physical tyre contact"]
        }),
    );
    let mut ticks = 0u64;
    let before = loop {
        assert!(ticks < 300, "fleet should approach the crossing while loaded");
        frame(&mut app);
        ticks += 1;
        assert_closure_conservation(&app);
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        let ready = ids.iter().all(|id| {
            let v = &sim.vehicles[id];
            matches!(v.phase, VehiclePhase::Hauling(_)) && v.road_trip.is_some()
        });
        if ready {
            let poses: Vec<_> = ids.iter().map(|id| position(&app, *id).expect("confirmed pose")).collect();
            let tile = poses[0] / TILE_METRES_GAMEPLAY;
            if tile.x >= 20.0 && tile.x < 29.0 {
                break poses;
            }
        }
    };
    let original = app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)].route.points.clone();
    assert!(ticks < 80, "closure must leave a sustained hold window");
    assert_eq!(awaiting_delivery(&app), 0);
    app.world_mut().resource_mut::<TransportEdgeDirectory>().by_edge.remove(&PRIMARY);
    app.world_mut().resource_mut::<TransportEdgeDirectory>().by_edge.remove(&BYPASS);
    app.world_mut().insert_resource(flood_bypass());
    report("event", ticks, serde_json::json!({"event":"both crossings closed","position_m":before[0].to_array()}));

    let assert_held = |app: &App| {
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        for (id, pos) in ids.iter().zip(&before) {
            let v = &sim.vehicles[id];
            let trip = v.road_trip.as_ref().expect("loaded trip retained");
            assert!(matches!(v.phase, VehiclePhase::Hauling(_)), "phase for {id:?}");
            assert!(trip.is_held(), "hold for {id:?}");
            assert_eq!(position(app, *id), Some(*pos), "confirmed pose for {id:?}");
        }
        assert_eq!(awaiting_delivery(app), 0);
        assert_closure_conservation(app);
    };
    while ticks < 160 {
        frame(&mut app);
        ticks += 1;
        assert_held(&app);
    }
    assert!(!app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)].is_reachable());
    report("window", ticks, serde_json::json!({"phase":"total cut","held":ids.len(),"east_delivered":0}));

    // The bypass is reachable, but its different geometry cannot reseat a loaded truck.
    let mut bypass = directory();
    bypass.by_edge.remove(&PRIMARY);
    app.world_mut().insert_resource(bypass);
    app.world_mut().insert_resource(FloodRouteBlockBook::default());
    while ticks < 240 {
        frame(&mut app);
        ticks += 1;
        assert_held(&app);
    }
    let plan = &app.world().resource::<SiteLegRouteBook>().legs[&(DEPOT, SITE)];
    assert!(plan.is_reachable(), "bypass planner should find a route");
    assert_ne!(plan.route.points, original, "bypass must have different geometry");
    report("window", ticks, serde_json::json!({"phase":"changed geometry","held":ids.len(),"east_delivered":0}));

    // Restoring the original geometry permits continuation from the confirmed cursor.
    app.world_mut().insert_resource(directory());
    let mut previous = before.clone();
    let end_tick = 840;
    while ticks < end_tick {
        frame(&mut app);
        ticks += 1;
        assert_closure_conservation(&app);
        for (i, id) in ids.iter().enumerate() {
            if let Some(pos) = position(&app, *id) {
                let distance = previous[i].distance(pos);
                assert!(distance <= 10.01, "vehicle {id:?} tick {ticks} moved {distance} m");
                previous[i] = pos;
            }
        }
    }
    assert_eq!(awaiting_delivery(&app), 160, "identical geometry must resume delivery");
    let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
    assert_eq!(sim.stock.get(DEPOT, &cement()), StockEntry::default());
    assert_eq!(sim.stock.get(SITE, &cement()), StockEntry { on_hand: 160, ..Default::default() });
    assert!(sim.vehicles.values().all(Vehicle::is_free));
    report("window", ticks, serde_json::json!({"phase":"original restored","east_delivered":160,"source_reserved":0,"sink_inbound":0}));
    report("complete", ticks, serde_json::json!({"status":"pass"}));
}
