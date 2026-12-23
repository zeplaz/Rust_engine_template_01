//! Production road-route closure fixture. Road directory and off-road terrain are injected
//! snapshots; flood solver and bridge structural physics are intentionally not simulated.
use super::*;
use crate::economy::logistics::routes::{RoadRouteWorld, TruckRoute, truck_road_route};
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeMeta, TransportNavExport};
use crate::systems::water::FloodRouteBlockBook;
use bevy::prelude::*;

pub(super) const WEST: Vec2 = Vec2::new(4.5, 12.5);
pub(super) const EAST: Vec2 = Vec2::new(60.5, 12.5);
pub(super) const LOCAL: Vec2 = Vec2::new(4.5, 20.5);
pub(super) const PRIMARY: TransportEdgeId = TransportEdgeId(2);
pub(super) const BYPASS: TransportEdgeId = TransportEdgeId(5);
pub(super) const SIDE: usize = 64;

pub(super) fn directory() -> TransportEdgeDirectory {
    let mut dir = TransportEdgeDirectory::default();
    for (id, a, b) in [
        (1, (4, 12), (29, 12)),
        (2, (29, 12), (35, 12)),
        (3, (35, 12), (60, 12)),
        (4, (29, 12), (29, 40)),
        (5, (29, 40), (35, 40)),
        (6, (35, 40), (35, 12)),
        (7, (4, 12), (4, 20)),
    ] {
        dir.by_edge.insert(
            TransportEdgeId(id),
            TransportEdgeMeta {
                profile: "default_road".into(),
                head_key: format!("t{}_{}", a.0, a.1),
                tail_key: format!("t{}_{}", b.0, b.1),
                ..Default::default()
            },
        );
    }
    dir
}

pub(super) fn terrain() -> OffroadSpeedField {
    let mut field = OffroadSpeedField {
        width: SIDE as u32,
        height: SIDE as u32,
        mul: vec![1.0; SIDE * SIDE],
        ..Default::default()
    };
    // A river traverses the entire map; cross-country ramps cannot cross it.
    for y in 0..SIDE {
        for x in 30..35 {
            field.mul[y * SIDE + x] = 0.0;
        }
    }
    field.walls = (SIDE * 5) as u32;
    field
}

pub(super) fn flood_bypass() -> FloodRouteBlockBook {
    let tile = IVec2::new(29, 40);
    let mut flips = crate::economy::logistics::types::BlockFlipLog::default();
    flips.push(1, vec![tile], false);
    FloodRouteBlockBook {
        blocked: [format!("t{}_{}", tile.x, tile.y)].into_iter().collect(),
        revision: 1,
        flips,
    }
}

pub(super) fn drive(
    dir: &TransportEdgeDirectory,
    field: &OffroadSpeedField,
    flood: Option<&FloodRouteBlockBook>,
    a: Vec2,
    b: Vec2,
) -> Option<TruckRoute> {
    let nav = TransportNavExport::default();
    truck_road_route(
        &RoadRouteWorld {
            nav: &nav,
            directory: dir,
            graph: None,
            cache: None,
            forecast: None,
            nav_field: None,
            flood,
            debris: None,
            bridges: None,
            flow: None,
            depart_tick: 0,
            offroad_field: Some(field),
        },
        a,
        b,
        10.0,
    )
}

fn routed_distances(
    dir: &TransportEdgeDirectory,
    field: &OffroadSpeedField,
    flood: Option<&FloodRouteBlockBook>,
) -> Distances {
    let mut d = Distances::default();
    let sites = [(DEPOT, WEST), (SITE, EAST), (FRONT, LOCAL)];
    for (a, p) in sites {
        for (b, q) in sites {
            if a != b {
                if let Some(route) = drive(dir, field, flood, p, q) {
                    // This is an order-clock case, with a fixed 10m/s truck. The distance
                    // model uses equivalent travel metres; route geometry is checked separately.
                    d.0.insert((a, b), route.time_s(10.0) * 10.0);
                }
            }
        }
    }
    d
}

#[test]
fn road_lab_scale_bridge_disruption() {
    let full = directory();
    let field = terrain();
    let mut cut = directory();
    cut.by_edge.remove(&PRIMARY);
    let flood = flood_bypass();
    let mut no_crossing = directory();
    no_crossing.by_edge.remove(&PRIMARY);
    no_crossing.by_edge.remove(&BYPASS);

    let start = std::time::Instant::now();
    let report = |kind, tick, data| {
        emit_scale(
            kind,
            77,
            "fixture",
            "order_clock",
            "bridge_disruption",
            tick,
            data,
        )
    };
    report(
        "manifest",
        0,
        serde_json::json!({
            "expected_windows": 4, "window_ticks":[1,2,200,2200],
            "replay_command":"powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_bridge_disruption -- --nocapture",
            "actual": {"nodes":7,"edges":7,"directed_edges":14,"depots":1,"sites":2,"fleet":16,"orders":2,"tiles":SIDE},
            "targets": {"fleet":16,"orders":2},
            "limitations": ["fixed hand-authored fixture; not a city/region", "injected flood block, not flood physics", "closure precedes truck departure; no active edge occupancy assertion"]
        }),
    );
    let direct = drive(&full, &field, None, WEST, EAST).expect("primary route");
    let alternate = drive(&cut, &field, None, WEST, EAST).expect("bypass");
    assert!(alternate.points.iter().any(|p| p.y > 39.0));
    assert!(alternate.time_s(10.0) > direct.time_s(10.0));
    assert!(drive(&no_crossing, &field, None, WEST, EAST).is_none());
    // Flood is sampled at the road edge endpoint; test the published block contract, not hydrology.
    assert!(drive(&cut, &field, Some(&flood), WEST, EAST).is_none());
    assert!(drive(&cut, &field, Some(&flood), WEST, LOCAL).is_some());
    report(
        "window",
        1,
        serde_json::json!({"phase":"primary","route_points":direct.points.iter().map(|p| [p.x,p.y]).collect::<Vec<_>>(), "route_seconds":direct.time_s(10.0),"reachable_pairs":1,"sampled_pairs":1}),
    );
    report(
        "window",
        2,
        serde_json::json!({"phase":"bypass","route_points":alternate.points.iter().map(|p| [p.x,p.y]).collect::<Vec<_>>(), "route_seconds":alternate.time_s(10.0),"reachable_pairs":1,"sampled_pairs":1}),
    );

    let (mut sim, _) = world();
    for _ in 0..16 {
        truck(&mut sim, OwnerId::PLAYER, 10);
    }
    stock(&mut sim, DEPOT, cement(), 320);
    let east = run(&mut sim, cement(), SITE, 160);
    let local = run(&mut sim, cement(), FRONT, 160);
    let restricted = routed_distances(&cut, &field, Some(&flood));
    for _ in 0..200 {
        sim.tick(&restricted);
    }
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 0);
    assert!(sim.stock.get(FRONT, &cement()).on_hand > 0);
    assert_eq!(sim.orders[&east].stats.delivered, 0);
    report(
        "window",
        200,
        serde_json::json!({"phase":"total cut before departure", "east_delivered":0,"local_delivered":sim.stock.get(FRONT,&cement()).on_hand, "route_wait_orders":1}),
    );
    let restored = routed_distances(&full, &field, None);
    let mut recovery_ticks = 0;
    for elapsed in 1..=2_000 {
        sim.tick(&restored);
        if recovery_ticks == 0 && sim.stock.get(SITE, &cement()).on_hand == 160 {
            recovery_ticks = elapsed;
        }
    }
    assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 160);
    assert_eq!(
        sim.stock.get(FRONT, &cement()).on_hand,
        160,
        "local order {local:?}"
    );
    let src = sim.stock.get(DEPOT, &cement());
    assert_eq!((src.on_hand, src.reserved_out), (0, 0));
    assert_eq!(sim.stock.get(SITE, &cement()).inbound, 0);
    assert_eq!(sim.stock.get(FRONT, &cement()).inbound, 0);
    assert!(sim.vehicles.values().all(Vehicle::is_free));
    let tick = 2200;
    report(
        "window",
        tick,
        serde_json::json!({"phase":"restored","east_delivered":160,"local_delivered":160,"recovery_ticks":recovery_ticks,"reserved_out":0,"inbound":0,"host_ms":start.elapsed().as_secs_f64()*1000.0}),
    );
    report("complete", tick, serde_json::json!({"status":"pass"}));
}

/// Representative connection geometry, not a generated City or a terrain simulation.
/// Every grid street connects; the river splits the lattice except at two crossings.
pub(super) fn city_directory() -> TransportEdgeDirectory {
    let mut dir = TransportEdgeDirectory::default();
    let mut next = 100u64;
    for y in (2..128).step_by(4) {
        for x in (2..128).step_by(4) {
            for (nx, ny) in [(x + 4, y), (x, y + 4)] {
                if nx >= 128 || ny >= 128 || (nx == 66 && x == 62 && y != 18 && y != 98) {
                    continue;
                }
                let id = if x == 62 && nx == 66 {
                    if y == 18 { PRIMARY } else { BYPASS }
                } else {
                    next += 1;
                    TransportEdgeId(next)
                };
                dir.by_edge.insert(
                    id,
                    TransportEdgeMeta {
                        profile: "default_road".into(),
                        head_key: format!("t{x}_{y}"),
                        tail_key: format!("t{nx}_{ny}"),
                        ..Default::default()
                    },
                );
            }
        }
    }
    dir
}

/// Published mobility snapshot: building/yard obstacles between streets, with a
/// fenced approach beside each terminal. These are injected walls, not buildings
/// extracted by the terrain owner; roads remain open. Vegetation is not inferred.
pub(super) fn city_terrain(dense: bool) -> OffroadSpeedField {
    let mut field = OffroadSpeedField {
        width: 128,
        height: 128,
        mul: vec![1.0; 128 * 128],
        ..Default::default()
    };
    for y in 0..128usize {
        for x in 0..128usize {
            let river = (63..66).contains(&x);
            let block = x % 4 != 2 && y % 4 != 2 && (dense || (x / 4 + y / 4) % 4 == 0);
            let yard = ((3..10).contains(&x) || (119..126).contains(&x))
                && (19..23).contains(&y)
                && y != 22;
            if river || block || yard {
                field.mul[y * 128 + x] = 0.0;
                field.walls += 1;
            }
        }
    }
    field
}
