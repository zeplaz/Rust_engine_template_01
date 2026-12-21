//! Headless test world. A depot serves two terminals via alternating edge orientations.
//! Each edge is 10 m. Check the road solver independently before feeding the order clock.
use super::*;
use crate::economy::logistics::routes::dijkstra_path_between_nodes;
use crate::systems::transport::TransportEdgeId;
use std::collections::{HashMap, VecDeque};

fn network(n: usize, layout: &str) -> Distances {
    let mut edges = HashMap::new();
    let mut adj = vec![vec![]; n * n];
    let node = |i: usize| format!("t{}_{}", i % n, i / n);
    let mut blocked = std::collections::HashSet::new();
    let mut link = |a: usize, b: usize, closed: bool| {
        let id = TransportEdgeId(edges.len() as u64 + 1);
        let endpoints = if a % 2 == 0 {
            (node(a), node(b))
        } else {
            (node(b), node(a))
        };
        edges.insert(id, endpoints);
        if closed {
            blocked.insert(id);
        } else {
            adj[a].push(b);
            adj[b].push(a);
        }
    };
    for i in 0..n * n {
        let (x, y) = (i % n, i / n);
        if x + 1 < n {
            let closed = x == n / 2 - 1
                && match layout {
                    "bridge" => y != n / 2,
                    "cut" => true,
                    "bypass" => y != n - 1,
                    _ => false,
                };
            link(i, i + 1, closed);
        }
        if y + 1 < n && (layout != "snake" || x == if y % 2 == 0 { n - 1 } else { 0 }) {
            link(i, i + n, false);
        }
    }
    let sites = [(DEPOT, 0), (SITE, n - 1), (FRONT, n * (n - 1))];
    let mut d = Distances::default();
    for (a, start) in sites {
        let mut hops = vec![None; n * n];
        hops[start] = Some(0usize);
        let mut q = VecDeque::from([start]);
        while let Some(i) = q.pop_front() {
            for &j in &adj[i] {
                if hops[j].is_none() {
                    hops[j] = Some(hops[i].unwrap() + 1);
                    q.push_back(j);
                }
            }
        }
        for (b, end) in sites {
            if a == b {
                continue;
            }
            let path = dijkstra_path_between_nodes(&edges, &node(start), &node(end), |id| {
                if blocked.contains(&id) {
                    f32::INFINITY
                } else {
                    1.0
                }
            });
            assert_eq!(
                path.as_ref().map(Vec::len),
                hops[end],
                "{layout}/{n} {a:?}->{b:?}"
            );
            if let Some(path) = path {
                let mut pos = node(start);
                for id in &path {
                    assert!(!blocked.contains(id));
                    let (u, v) = &edges[id];
                    pos = if &pos == u {
                        v.clone()
                    } else {
                        assert_eq!(&pos, v);
                        u.clone()
                    };
                }
                assert_eq!(pos, node(end));
                d.0.insert((a, b), path.len() as f32 * 10.);
            }
        }
    }
    d
}

#[test]
fn road_lab_batch() {
    for n in [2, 5, 12, 32] {
        for layout in ["grid", "snake", "bridge", "bypass", "cut"] {
            let d = network(n, layout);
            for fleet in [1, 4, 32] {
                for priority in [1, 8, 15] {
                    let (mut sim, _) = world();
                    for _ in 0..fleet {
                        truck(&mut sim, OwnerId::PLAYER, 10);
                    }
                    stock(&mut sim, DEPOT, cement(), 1_000_000);
                    let a = run(&mut sim, cement(), SITE, 400_000);
                    let b = run(&mut sim, cement(), FRONT, 400_000);
                    let label = format!("{layout}/{n} fleet={fleet} priority={priority}");
                    for (phase, p) in [priority, 16 - priority].into_iter().enumerate() {
                        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
                            site: SITE,
                            priority: p,
                        }));
                        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
                            site: FRONT,
                            priority: 16 - p,
                        }));
                        sim.tick(&d);
                        if phase == 0 {
                            let (left, right) = (sim.vehicles_on(a), sim.vehicles_on(b));
                            assert_eq!(left + right, fleet, "{label}");
                            if layout == "cut" {
                                assert_eq!(left, 0, "{label}");
                            } else if p == 15 {
                                assert!(left > right, "{label}");
                            } else if p == 1 {
                                assert!(right > left, "{label}");
                            } else {
                                assert!(left.abs_diff(right) <= 1, "{label}");
                            }
                        }
                        step(
                            &mut sim,
                            &d,
                            if layout == "snake" {
                                (3 * n * n + 100) as u32
                            } else {
                                12 * n as u32 + 100
                            },
                        );
                    }
                    let x = sim.orders[&a].stats.trips_done;
                    let y = sim.orders[&b].stats.trips_done;
                    assert_eq!(x == 0, layout == "cut", "{label} {x}/{y}");
                    assert!(y > 0, "{label} {x}/{y}");
                    eprintln!("{label} trips={x}/{y}");
                }
            }
        }
    }
}

#[test]
fn road_lab_reopen_backlog() {
    let cut = network(12, "cut");
    let open = network(12, "bridge");
    for count in [8, 32, 128] {
        let (mut sim, _) = world();
        for _ in 0..16 {
            truck(&mut sim, OwnerId::PLAYER, 10);
        }
        stock(&mut sim, DEPOT, cement(), count * 25);
        let mut ids = Vec::new();
        for i in 0..count {
            let sink = if i % 2 == 0 { SITE } else { FRONT };
            let priority = [
                Priority::Low,
                Priority::Normal,
                Priority::High,
                Priority::Critical,
            ][(i / 2 % 4) as usize];
            let CommandOutcome::CreatedOrder(id) =
                ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                    owner: OwnerId::PLAYER,
                    source: DEPOT,
                    sink,
                    cargo: cement(),
                    quantity: 25,
                    priority,
                    vehicle_cap: Some(2),
                }))
            else {
                panic!("order rejected")
            };
            ids.push(id);
        }
        // Completed orders age out of the sim. Verify each completion while still visible.
        let mut pending = ids;
        let observe = |sim: &LogisticsOrderSim, pending: &mut Vec<OrderId>| {
            pending.retain(|id| {
                let order = &sim.orders[id];
                assert!(sim.vehicles_on(*id) <= 2);
                if order.status.is_terminal() {
                    assert_eq!(order.status, OrderStatus::Completed);
                    assert_eq!(order.stats.delivered, 25, "{count} {id:?}");
                    false
                } else {
                    true
                }
            });
        };
        for _ in 0..80 {
            sim.tick(&cut);
            observe(&sim, &mut pending);
        }
        assert_eq!(sim.stock.get(SITE, &cement()).on_hand, 0);
        assert!(sim.stock.get(FRONT, &cement()).on_hand > 0);
        let start = std::time::Instant::now();
        let mut ticks = 0;
        while ticks < 4000 && !pending.is_empty() {
            sim.tick(&open);
            ticks += 1;
            observe(&sim, &mut pending);
        }
        assert!(
            pending.is_empty(),
            "{count} orders: {pending:?} still pending"
        );
        eprintln!(
            "backlog={count} ticks={ticks} elapsed={:?}",
            start.elapsed()
        );
        for sink in [SITE, FRONT] {
            let stock = sim.stock.get(sink, &cement());
            assert_eq!(stock.on_hand, count / 2 * 25);
            assert_eq!(stock.inbound, 0);
        }
        assert_eq!(sim.stock.get(DEPOT, &cement()).reserved_out, 0);
        assert_eq!(sim.stock.get(DEPOT, &cement()).on_hand, 0);
    }
}

// Two work zones share one depot and a single pass. Each zone has two yards.
// A zone policy here is a batch of existing site commands, not a new sim owner.
#[test]
fn road_lab_districts() {
    use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
    use crate::construction::site_staging::{
        choose_staging_area, road_over_yard, track_tiles, yard_has_way_in,
    };
    use crate::strategic::BuildSiteTile;
    use crate::systems::navigation::offroad_speed::{offroad_cell_mul, tile_grade};
    use bevy::prelude::{IVec2, Vec2};
    let tile = |x, z| BuildSiteTile { x, z };
    let gravel = CorridorKind::Road {
        tier: crate::infrastructure::RoadTier::Gravel,
        lanes: 1,
    };
    for size in [2, 16] {
        for wooded in [false, true] {
            for mountain in [false, true] {
                let mut sim = LogisticsOrderSim::new(cfg());
                let mut net = CorridorNetwork::default();
                let mut edges = HashMap::new();
                let mut node = BTreeMap::new();
                let mut lengths = HashMap::new();
                let mut add = |a: BuildSiteTile, b: BuildSiteTile| {
                    let key = |p: BuildSiteTile| format!("t{}_{}", p.x, p.z);
                    let id = TransportEdgeId(edges.len() as u64 + 1);
                    lengths.insert(id, a.x.abs_diff(b.x) + a.z.abs_diff(b.z));
                    edges.insert(id, (key(a), key(b)));
                    net.add_segment(gravel.clone(), a, b).unwrap();
                };
                let ridge = [[57, 0, 3, 48], [57, 57, 3, 71]];
                let forest = [[69, 0, 3, 74], [69, 79, 3, 49]];
                let water = [[62, 0, 4, 64], [62, 65, 4, 63]];
                let inside = |rects: &[[i32; 4]], x: i32, y: i32| {
                    rects
                        .iter()
                        .any(|&[u, v, w, h]| (u..u + w).contains(&x) && (v..v + h).contains(&y))
                };
                let mut elev = vec![0.; 128 * 128];
                for z in 0..128 {
                    for x in 0..128 {
                        // A ridge with a pass, and a river crossed only by the trunk.
                        if mountain && inside(&ridge, x as i32, z as i32) {
                            elev[z * 128 + x] = 1.;
                        }
                    }
                }
                let mut sites = vec![(DEPOT, tile(8, 64))];
                // Select passable road alignments before laying gravel. The bridge stays clear.
                let blocked = |t: IVec2| {
                    let trees = wooded && inside(&forest, t.x, t.y);
                    let river = inside(&water, t.x, t.y);
                    let steep = tile_grade(&elev, 128, 128, t.x, t.y, 80.) > 0.35;
                    offroad_cell_mul(
                        1.,
                        trees || steep,
                        if river { 5. } else { 0. },
                        false,
                        0.45,
                        0.,
                        &Default::default(),
                    ) <= 0.
                };
                let mut trunk: Vec<(i32, i32)> = vec![(8, 64), (32, 64), (48, 64)];
                if blocked(IVec2::new(56, 64)) {
                    trunk.extend([(50, 64), (50, 52), (61, 52), (61, 64)]);
                }
                if blocked(IVec2::new(71, 64)) {
                    trunk.extend([(68, 64), (68, 76), (76, 76), (76, 64)]);
                }
                trunk.extend([(80, 64), (96, 64)]);
                assert!(blocked(IVec2::new(63, 61)));
                for pair in trunk.windows(2) {
                    let [(x, y), (u, v)] = [pair[0], pair[1]];
                    for i in x.min(u)..=x.max(u) {
                        for j in y.min(v)..=y.max(v) {
                            assert!(!blocked(IVec2::new(i, j)));
                        }
                    }
                    add(tile(x as u32, y as u32), tile(u as u32, v as u32));
                }
                for (i, x) in [32, 48, 80, 96].into_iter().enumerate() {
                    let z = if i % 2 == 0 { 36 } else { 92 };
                    sites.push((SiteId(i as u32 + 2), tile(x, z)));
                }
                // A disconnected yard must not become reachable by proximity alone.
                drop(add);
                let mut yards = Vec::new();
                let bounds = |tiles: &[IVec2]| {
                    let lo = tiles.iter().copied().reduce(IVec2::min).unwrap();
                    let hi = tiles.iter().copied().reduce(IVec2::max).unwrap();
                    [lo.x, lo.y, hi.x - lo.x + 1, hi.y - lo.y + 1]
                };
                for &(id, p) in &sites {
                    ok(sim.apply(LogisticsOrderCommand::RegisterSite {
                        site: id,
                        name: format!("yard {}", id.0),
                    }));
                    node.insert(id, format!("t{}_{}", p.x, p.z));
                    if id == DEPOT {
                        continue;
                    }
                    let sign = if p.z < 64 { -1 } else { 1 };
                    let lo =
                        Vec2::new(p.x as f32 - 1., p.z as f32 - if sign < 0 { 2. } else { 0. });
                    let hi = lo + Vec2::splat(3.);
                    assert!(!yard_has_way_in(lo, hi, &net));
                    let j = tile(p.x, 64);
                    let footprint: Vec<_> = (0..size)
                        .flat_map(|dx| {
                            (0..size).map(move |dz| {
                                IVec2::new(p.x as i32 + dx - size / 2, p.z as i32 + sign * (9 + dz))
                            })
                        })
                        .collect();
                    assert!(footprint.iter().all(|t| !blocked(*t)));
                    let yard = Vec2::new(p.x as f32 + 0.5, p.z as f32 + 0.5);
                    let pad = choose_staging_area(&footprint, Some(yard), blocked).unwrap();
                    assert!(
                        pad.tiles
                            .iter()
                            .all(|t| !blocked(*t) && !footprint.contains(t))
                    );
                    assert!(
                        track_tiles(pad.centre, yard)
                            .iter()
                            .all(|t| !blocked(*t) && !footprint.contains(t))
                    );
                    yards.push(serde_json::json!({
                        "footprint":bounds(&footprint),"pad":bounds(&pad.tiles),
                        "yard":[lo.x,lo.y,3,3],"drive":[[p.x,p.z],[j.x,j.z]],
                        "track":track_tiles(pad.centre,yard).iter().map(|t|t.to_array()).collect::<Vec<_>>()
                    }));
                    net.add_segment(gravel.clone(), p, j).unwrap();
                    lengths.insert(TransportEdgeId(edges.len() as u64 + 1), 28);
                    assert!(yard_has_way_in(lo, hi, &net) && !road_over_yard(lo, hi, &net));
                    edges.insert(
                        TransportEdgeId(edges.len() as u64 + 1),
                        (node[&id].clone(), format!("t{}_64", p.x)),
                    );
                }
                let mut d = Distances::default();
                for (&a, u) in &node {
                    for (&b, v) in &node {
                        if a == b {
                            continue;
                        }
                        let path =
                            dijkstra_path_between_nodes(&edges, u, v, |id| lengths[&id] as f32)
                                .unwrap();
                        let tiles: u32 = path.iter().map(|id| lengths[id]).sum();
                        if a == DEPOT && b == SiteId(5) {
                            assert_eq!(tiles, 116 + 24 * (wooded as u32 + mountain as u32));
                        }
                        d.0.insert(
                            (a, b),
                            tiles as f32
                                * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY,
                        );
                    }
                }
                for _ in 0..32 {
                    truck(&mut sim, OwnerId::PLAYER, 10);
                }
                stock(&mut sim, DEPOT, cement(), 1_000_000);
                let orders: Vec<_> = sites[1..]
                    .iter()
                    .map(|(s, _)| run(&mut sim, cement(), *s, 200_000))
                    .collect();
                let mut phases = Vec::new();
                for high in [0usize, 1] {
                    for (i, &(site, _)) in sites[1..].iter().enumerate() {
                        ok(sim.apply(LogisticsOrderCommand::SetSitePriority {
                            site,
                            priority: if i / 2 == high { 15 } else { 4 },
                        }));
                    }
                    let totals = |s: &LogisticsOrderSim| {
                        orders
                            .chunks(2)
                            .map(|pair| {
                                pair.iter()
                                    .map(|id| s.orders[id].stats.trips_done)
                                    .sum::<u32>()
                            })
                            .collect::<Vec<_>>()
                    };
                    let before = totals(&sim);
                    step(&mut sim, &d, 2000);
                    let after = totals(&sim);
                    let delta = [after[0] - before[0], after[1] - before[1]];
                    eprintln!(
                        "size={size} woods={wooded} ridge={mountain} high={high} trips={delta:?}"
                    );
                    assert!(delta[high] > delta[1 - high] && delta[1 - high] > 0);
                    phases.push(delta);
                }
                eprintln!(
                    "ROAD_LAB {}",
                    serde_json::json!({
                        "terrain":[ridge,forest,water],"size":size,"woods":wooded,"ridge":mountain,"trunk":trunk,"yards":yards,"trips":phases
                    })
                );
            }
        }
    }
}

// Scale harness is test-only; each module owns its fixture and assertions.
#[path = "road_lab/disruptions.rs"]
mod disruptions;
#[path = "road_lab/motion.rs"]
mod motion;
#[path = "road_lab/oracle.rs"]
mod oracle;
#[path = "road_lab/topology.rs"]
mod topology;
#[path = "road_lab/workloads.rs"]
mod workloads;

fn emit_scale(
    kind: &str,
    seed: u64,
    tier: &str,
    mode: &str,
    case: &str,
    tick: u64,
    mut data: serde_json::Value,
) {
    use std::sync::OnceLock;
    static IDENTITY: OnceLock<(String, String)> = OnceLock::new();
    let (run, revision) = IDENTITY.get_or_init(|| {
        let run = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let revision = std::env::var("ROAD_LAB_REVISION").unwrap_or_else(|_| {
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_else(|| "unknown".to_owned())
        });
        (run, revision)
    });
    // Process peak includes the Rust harness; isolated runs make it attributable.
    if kind == "complete" {
        if let Some(bytes) = scale_peak_working_set() {
            data["peak_working_set_bytes"] = serde_json::json!(bytes);
        }
    }
    eprintln!(
        "ROAD_LAB_SCALE {}",
        serde_json::json!({
            "version": 1, "run": run, "revision": revision, "seed": seed,
            "tier": tier, "mode": mode, "case": case, "kind": kind, "tick": tick, "data": data
        })
    );
}

fn scale_peak_working_set() -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        let query = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
        let result = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &query])
            .output()
            .ok()?;
        if result.status.success() {
            return String::from_utf8_lossy(&result.stdout).trim().parse().ok();
        }
        None
    }
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        status.lines().find_map(|line| {
            let value = line.strip_prefix("VmHWM:")?.split_whitespace().next()?;
            value.parse::<u64>().ok()?.checked_mul(1024)
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    None
}
