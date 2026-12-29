//! Independent node-graph oracle. Production searches edge exits; the reference uses
//! node-indexed BFS and Dijkstra and never invokes production path reconstruction.
use super::{
    emit_scale,
    topology::{self, Fixture, Rect, Tier},
};
use crate::economy::logistics::routes::dijkstra_path_between_nodes;
use crate::systems::transport::TransportEdgeId;
use serde_json::json;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet, VecDeque};
use std::time::Instant;

#[derive(Debug)]
struct GraphStats {
    components: Vec<usize>,
    bridges: usize,
    articulation_points: usize,
    directed_edges: usize,
    dead_ends: usize,
    reachable_pairs: u64,
    unreachable_pairs: u64,
}
// Iterative low-link walk: a 250,000-node rural tree must not blow the stack.
fn graph_stats(f: &Fixture, closed: &HashSet<TransportEdgeId>) -> GraphStats {
    let n = f.nodes.len();
    let mut disc = vec![0usize; n];
    let mut low = vec![0usize; n];
    let mut cursor = vec![0usize; n];
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut children = vec![0usize; n];
    let mut cut = vec![false; n];
    let mut clock = 0usize;
    let mut bridges = 0usize;
    let mut components = vec![];
    for root in 0..n {
        if disc[root] != 0 {
            continue;
        }
        clock += 1;
        disc[root] = clock;
        low[root] = clock;
        let mut component = 1;
        let mut stack = vec![root];
        while let Some(&u) = stack.last() {
            if cursor[u] == f.adjacency[u].len() {
                stack.pop();
                if let Some(p) = parent[u] {
                    low[p] = low[p].min(low[u]);
                    if low[u] > disc[p] {
                        bridges += 1;
                    }
                    if parent[p].is_some() && low[u] >= disc[p] {
                        cut[p] = true;
                    }
                } else {
                    cut[u] = children[u] > 1;
                }
                continue;
            }
            let arc = f.adjacency[u][cursor[u]];
            cursor[u] += 1;
            if closed.contains(&arc.edge) {
                continue;
            }
            let v = arc.to;
            if disc[v] == 0 {
                children[u] += 1;
                parent[v] = Some(u);
                clock += 1;
                disc[v] = clock;
                low[v] = clock;
                component += 1;
                stack.push(v);
            } else if parent[u] != Some(v) {
                low[u] = low[u].min(disc[v]);
            }
        }
        components.push(component);
    }
    components.sort_unstable_by(|l, r| r.cmp(l));
    let reachable_pairs = components
        .iter()
        .map(|&c| (c as u64) * (c as u64 - 1))
        .sum::<u64>();
    let directed_edges = f
        .adjacency
        .iter()
        .flatten()
        .filter(|a| !closed.contains(&a.edge))
        .count();
    let dead_ends = f
        .adjacency
        .iter()
        .filter(|arcs| arcs.iter().filter(|a| !closed.contains(&a.edge)).count() == 1)
        .count();
    GraphStats {
        components,
        bridges,
        articulation_points: cut.iter().filter(|&&x| x).count(),
        directed_edges,
        dead_ends,
        reachable_pairs,
        unreachable_pairs: n as u64 * (n as u64 - 1) - reachable_pairs,
    }
}
fn bfs(f: &Fixture, start: usize, end: usize, closed: &HashSet<TransportEdgeId>) -> Option<f64> {
    let mut dist = vec![usize::MAX; f.nodes.len()];
    dist[start] = 0;
    let mut q = VecDeque::from([start]);
    while let Some(u) = q.pop_front() {
        if u == end {
            return Some(dist[u] as f64);
        }
        for a in &f.adjacency[u] {
            if !closed.contains(&a.edge) && dist[a.to] == usize::MAX {
                dist[a.to] = dist[u] + 1;
                q.push_back(a.to);
            }
        }
    }
    None
}
fn weighted(
    f: &Fixture,
    start: usize,
    end: usize,
    closed: &HashSet<TransportEdgeId>,
) -> Option<f64> {
    let mut dist = vec![f64::INFINITY; f.nodes.len()];
    dist[start] = 0.;
    // Finite, nonnegative float bit-order equals numeric order. Use a node-index heap,
    // not production's oriented-edge states or f32 arithmetic.
    let mut q = BinaryHeap::from([Reverse((0f64.to_bits(), start))]);
    while let Some(Reverse((bits, u))) = q.pop() {
        let d = f64::from_bits(bits);
        if d != dist[u] {
            continue;
        }
        if u == end {
            return Some(d);
        }
        for a in &f.adjacency[u] {
            if closed.contains(&a.edge) {
                continue;
            }
            let candidate = d + f.costs[&a.edge] as f64;
            if candidate < dist[a.to] {
                dist[a.to] = candidate;
                q.push(Reverse((candidate.to_bits(), a.to)));
            }
        }
    }
    None
}
fn check_pair(
    f: &Fixture,
    start: usize,
    end: usize,
    closed: &HashSet<TransportEdgeId>,
    use_weights: bool,
) -> Result<(Option<f64>, f64), String> {
    assert_ne!(start, end);
    let reference = if use_weights {
        weighted(f, start, end, closed)
    } else {
        bfs(f, start, end, closed)
    };
    let begin = Instant::now();
    let path =
        dijkstra_path_between_nodes(&f.ends, &f.nodes[start].name, &f.nodes[end].name, |e| {
            if closed.contains(&e) {
                f32::INFINITY
            } else if use_weights {
                f.costs[&e]
            } else {
                1.
            }
        });
    let elapsed = begin.elapsed().as_secs_f64() * 1_000.;
    let Some(path) = path else {
        return if reference.is_none() {
            Ok((None, elapsed))
        } else {
            Err(format!(
                "missing route {start}->{end}, reference={reference:?}"
            ))
        };
    };
    let mut at = start;
    let mut cost = 0f64;
    for e in path {
        let Some(a) = f.adjacency[at].iter().find(|a| a.edge == e) else {
            return Err(format!("noncontiguous edge {} at node {at}", e.0));
        };
        let (head, tail) = &f.ends[&e];
        let (u, v) = (&f.nodes[at].name, &f.nodes[a.to].name);
        if !((head == u && tail == v) || (head == v && tail == u)) || closed.contains(&e) {
            return Err(format!("forbidden traversal edge {} at {at}", e.0));
        }
        cost += if use_weights { f.costs[&e] as f64 } else { 1. };
        at = a.to;
    }
    if at != end {
        return Err(format!("route ended at {at}, expected {end}"));
    }
    let Some(expected) = reference else {
        return Err(format!("unexpected reachable {start}->{end}"));
    };
    let tolerance = if use_weights {
        0.005f64.max(expected * 1e-5)
    } else {
        0.
    };
    if (cost - expected).abs() > tolerance {
        return Err(format!(
            "route cost {cost} differs from reference {expected} > {tolerance}, {start}->{end}"
        ));
    }
    Ok((Some(cost), elapsed))
}

fn contains(r: Rect, x: u32, z: u32) -> bool {
    x >= r.x && z >= r.z && x < r.x + r.w && z < r.z + r.h
}
fn validate_geometry(f: &Fixture, tier: Tier) {
    let extent = tier.caps().tiles as u32;
    // Verify the generated parcel and terrain rectangles against one another without allocating
    // a full 8192-square raster. Sorted x sweep rejects all overlap, including between plots.
    let mut areas: Vec<_> = f.woods.iter().chain(f.ridges.iter()).copied().collect();
    for p in &f.plots {
        assert!(p.footprint.w > 0 && p.footprint.h > 0 && p.pad.w > 0 && p.pad.h > 0);
        assert_eq!(
            p.gates.len(),
            if p.footprint.w.max(p.footprint.h) > 1 {
                2
            } else {
                1
            }
        );
        assert_eq!(
            p.access.first().copied(),
            Some((f.nodes[p.node].x, f.nodes[p.node].z))
        );
        let (x, z) = *p.access.last().unwrap();
        assert!(contains(p.pad, x, z));
        for a in &p.access {
            assert!(!contains(p.footprint, a.0, a.1));
        }
        for ((x, z), (u, v)) in p.access.iter().zip(p.access.iter().skip(1)) {
            assert_eq!(x.abs_diff(*u) + z.abs_diff(*v), 1);
        }
        for &(x, z) in &p.gates {
            assert!(contains(p.footprint, x, z));
            assert!(if p.rotated {
                contains(p.pad, x - 1, z)
            } else {
                contains(p.pad, x, z - 1)
            });
        }
        let district = f.districts[f.nodes[p.node].district].bounds;
        for r in [p.footprint, p.pad] {
            assert!(
                contains(district, r.x, r.z) && contains(district, r.x + r.w - 1, r.z + r.h - 1)
            );
            areas.push(r);
        }
    }
    areas.sort_unstable_by_key(|r| (r.x, r.z));
    for (i, &a) in areas.iter().enumerate() {
        assert!(a.x + a.w <= extent && a.z + a.h <= extent && !a.overlaps(f.river));
        for &b in &areas[i + 1..] {
            if b.x >= a.x + a.w {
                break;
            }
            assert!(!a.overlaps(b), "parcel or terrain overlaps");
        }
    }
    // Every ordinary edge runs on a grid boundary, and river-crossing edges alone span the
    // water. Grade-separated and true crossing controls have explicit distinct graph identities.
    let mut count = 0;
    for (i, arcs) in f.adjacency.iter().enumerate() {
        for a in arcs {
            if i >= a.to {
                continue;
            }
            count += 1;
            let u = &f.nodes[i];
            let v = &f.nodes[a.to];
            let across = (u.x < f.river.x && v.x >= f.river.x + f.river.w)
                || (v.x < f.river.x && u.x >= f.river.x + f.river.w);
            assert_eq!(across, f.crossings.contains(&a.edge));
            assert!(
                across || u.x == v.x || u.z == v.z,
                "nonaxial road outside crossing"
            );
            assert!(
                f.adjacency[a.to]
                    .iter()
                    .any(|back| back.to == i && back.edge == a.edge)
            );
        }
    }
    assert_eq!(count, f.ends.len());
}

fn seed_from_env() -> u64 {
    std::env::var("ROAD_LAB_SEED")
        .map(|s| s.parse().expect("invalid ROAD_LAB_SEED"))
        .unwrap_or(77)
}

fn run_graph(tier: Tier) {
    let seed = seed_from_env();
    let begin = Instant::now();
    let f = topology::generate(seed, tier);
    let cap = tier.caps();
    let mode = "graph";
    let case = "districts";
    let tier_name = tier.name();
    emit_scale(
        "manifest",
        seed,
        tier_name,
        mode,
        case,
        0,
        json!({"expected_windows":1,"window_ticks":[1],
        "actual":f.counts(tier),"targets":{"tiles":cap.tiles,"nodes":cap.nodes,"depots":cap.depots,"sites":cap.sites},
        "workload_limits":{"fleet":cap.fleet,"orders":cap.orders,"ticks":cap.ticks},
        "overview":f.overview(),"map":f.map(),"limitations":["road graph only; no live terrain, one-way permissions, dynamic traffic, truck motion or flood physics","plots are abstract tile parcels; not Studio/engine spawn validation","reachable pair totals count ordered distinct node pairs from component sizes"],
        "replay_command":format!("$env:ROAD_LAB_SEED='{seed}'; powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib road_lab_scale_{}_graph -- --nocapture --test-threads=1{}",tier_name,if matches!(tier,Tier::Small){""}else{" --ignored"})}),
    );
    validate_geometry(&f, tier);
    let open = HashSet::new();
    let all: HashSet<_> = f.crossings.iter().copied().collect();
    let first = HashSet::from([f.crossings[0]]);
    let gs = graph_stats(&f, &open);
    let cut = graph_stats(&f, &all);
    assert_eq!(
        gs.components.len(),
        6,
        "mainland, two islands and three crossing controls"
    );
    assert_eq!(cut.components.len(), 7, "river cut must add a component");
    assert!(gs.bridges > 0 && gs.articulation_points > 0 && gs.dead_ends > 0);
    assert_eq!(gs.directed_edges, 2 * f.ends.len());
    assert!(
        gs.reachable_pairs > cut.reachable_pairs && gs.unreachable_pairs < cut.unreachable_pairs
    );
    let mut times = vec![];
    let mut outcomes = vec![];
    let mut reached = 0usize;
    let mut missed = 0usize;
    let mut verify =
        |start, end, closed: &HashSet<TransportEdgeId>, weighted: bool, label: &str| {
            match check_pair(&f, start, end, closed, weighted) {
                Ok((cost, ms)) => {
                    times.push(ms);
                    if cost.is_some() {
                        reached += 1;
                    } else {
                        missed += 1;
                    }
                    outcomes.push(
                        json!({"from":start,"to":end,"cost":cost,"weighted":weighted,"case":label}),
                    );
                    cost
                }
                Err(e) => {
                    emit_scale(
                        "failure",
                        seed,
                        tier_name,
                        mode,
                        case,
                        1,
                        json!({"from":start,"to":end,"case":label,"weighted":weighted,"reason":e}),
                    );
                    panic!("{e}");
                }
            }
        };
    let pair = f
        .adjacency
        .iter()
        .enumerate()
        .find_map(|(i, arcs)| {
            arcs.iter()
                .find(|a| a.edge == f.crossings[0])
                .map(|a| (i, a.to))
        })
        .unwrap();
    for weighted in [false, true] {
        let base = verify(pair.0, pair.1, &open, weighted, "bridge-open").unwrap();
        let bypass = verify(pair.0, pair.1, &first, weighted, "bridge-bypass").unwrap();
        assert!(bypass > base);
        assert!(verify(pair.0, pair.1, &all, weighted, "river-cut").is_none());
        let a = f.grade_separated;
        let j = f.true_junction;
        assert!(verify(a[0], a[2], &open, weighted, "grade-separated").is_none());
        assert!(verify(a[0], a[1], &open, weighted, "grade-through").is_some());
        assert!(verify(j[0], j[2], &open, weighted, "true-junction").is_some());
        assert!(
            verify(
                f.districts[0].start,
                f.districts[6].start,
                &open,
                weighted,
                "island"
            )
            .is_none()
        );
        // Exhaust the small explicit nine-node crossing fixture (ordered pairs).
        if matches!(tier, Tier::Small) {
            let control: Vec<_> = a.into_iter().chain(j).collect();
            for &u in &control {
                for &v in &control {
                    if u != v {
                        verify(u, v, &open, weighted, "control-exhaustive");
                    }
                }
            }
        }
    }
    let sample_count = match tier {
        Tier::Small => 20,
        Tier::City => 18,
        Tier::Region => 8,
        Tier::Soak => 4,
    };
    let mut rng = seed ^ 0xA13FE6;
    for i in 0..sample_count {
        let d = (topology::next(&mut rng) % 8) as usize;
        let dst = if i % 3 == 0 {
            d
        } else if i % 3 == 1 {
            (d + 1) % 8
        } else {
            (d + 4) % 8
        };
        let a = &f.districts[d];
        let b = &f.districts[dst];
        let start = a.start + topology::next(&mut rng) as usize % a.count;
        let end = if i % 3 == 0 {
            f.adjacency[start][0].to
        } else {
            b.start + topology::next(&mut rng) as usize % b.count
        };
        for weighted in [false, true] {
            verify(start, end, &open, weighted, "sample");
        }
    }
    let _ = verify;
    times.sort_by(f64::total_cmp);
    let quantile = |p: f64| times[((times.len() - 1) as f64 * p).ceil() as usize];
    emit_scale(
        "window",
        seed,
        tier_name,
        mode,
        case,
        1,
        json!({"samples":times.len(),"sample_reachable":reached,"sample_unreachable":missed,
        "reachable_pairs":gs.reachable_pairs,"unreachable_pairs":gs.unreachable_pairs,"components":gs.components.len(),"component_sizes":gs.components,"bridges":gs.bridges,"articulation_points":gs.articulation_points,"dead_ends":gs.dead_ends,"cut_components":cut.components.len(),"cut_reachable_pairs":cut.reachable_pairs,
        "route_latency_p50_ms":quantile(0.5),"route_latency_p95_ms":quantile(0.95),"route_latency_p99_ms":quantile(0.99),"host_elapsed_ms":begin.elapsed().as_secs_f64()*1_000.,"outcomes":outcomes}),
    );
    emit_scale(
        "complete",
        seed,
        tier_name,
        mode,
        case,
        1,
        json!({"status":"pass"}),
    );
}

#[test]
fn road_lab_scale_small_graph() {
    run_graph(Tier::Small);
}
#[test]
#[ignore = "opt-in scale benchmark"]
fn road_lab_scale_city_graph() {
    run_graph(Tier::City);
}
#[test]
#[ignore = "opt-in scale benchmark; profile city first"]
fn road_lab_scale_region_graph() {
    run_graph(Tier::Region);
}
#[test]
#[ignore = "optional upper bound; profile region and memory first"]
fn road_lab_scale_soak_graph() {
    run_graph(Tier::Soak);
}
