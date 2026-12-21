//! Sparse road-only fixtures. Coordinates are gameplay tiles, not terrain allocations.
use crate::systems::transport::TransportEdgeId;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub(super) enum Tier {
    Small,
    City,
    Region,
    Soak,
}
#[derive(Clone, Copy)]
pub(super) struct Caps {
    pub tiles: usize,
    pub nodes: usize,
    pub depots: usize,
    pub sites: usize,
    pub fleet: usize,
    pub orders: usize,
    pub ticks: usize,
}
impl Tier {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::City => "city",
            Self::Region => "region",
            Self::Soak => "soak",
        }
    }
    pub(super) fn caps(self) -> Caps {
        let (tiles, nodes, depots, sites, fleet, orders, ticks) = match self {
            Self::Small => (256, 2_000, 3, 24, 64, 256, 6_000),
            Self::City => (1_024, 16_000, 12, 240, 512, 4_096, 30_000),
            Self::Region => (4_096, 100_000, 48, 1_200, 2_048, 16_384, 100_000),
            Self::Soak => (8_192, 250_000, 96, 3_000, 8_192, 65_536, 250_000),
        };
        Caps {
            tiles,
            nodes,
            depots,
            sites,
            fleet,
            orders,
            ticks,
        }
    }
}
pub(super) struct Node {
    pub name: String,
    pub x: u32,
    pub z: u32,
    pub district: usize,
}
#[derive(Clone, Copy)]
pub(super) struct Arc {
    pub to: usize,
    pub edge: TransportEdgeId,
}
#[derive(Clone, Copy)]
pub(super) struct Rect {
    pub x: u32,
    pub z: u32,
    pub w: u32,
    pub h: u32,
}
impl Rect {
    pub(super) fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.z < other.z + other.h
            && other.z < self.z + self.h
    }
}
pub(super) struct Plot {
    pub node: usize,
    pub footprint: Rect,
    pub pad: Rect,
    pub access: Vec<(u32, u32)>,
    pub rotated: bool,
    pub gates: Vec<(u32, u32)>,
}
pub(super) struct District {
    pub name: &'static str,
    pub bounds: Rect,
    pub start: usize,
    pub count: usize,
}
pub(super) struct Fixture {
    pub ends: HashMap<TransportEdgeId, (String, String)>,
    pub costs: HashMap<TransportEdgeId, f32>,
    pub nodes: Vec<Node>,
    pub adjacency: Vec<Vec<Arc>>,
    pub depots: Vec<usize>,
    pub sites: Vec<usize>,
    pub crossings: Vec<TransportEdgeId>,
    pub districts: Vec<District>,
    pub plots: Vec<Plot>,
    pub woods: Vec<Rect>,
    pub ridges: Vec<Rect>,
    pub river: Rect,
    pub grade_separated: [usize; 4],
    pub true_junction: [usize; 5],
    links: HashSet<(usize, usize)>,
}
// SplitMix64, independent of std hashing and iteration order.
pub(super) fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut x = *seed;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
impl Fixture {
    fn node(&mut self, x: u32, z: u32, district: usize) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Node {
            name: format!("d{district}n{i}"),
            x,
            z,
            district,
        });
        self.adjacency.push(Vec::new());
        i
    }
    fn link(&mut self, a: usize, b: usize, seed: &mut u64) -> TransportEdgeId {
        assert_ne!(a, b);
        assert!(
            self.links.insert((a.min(b), a.max(b))),
            "duplicate edge {a}/{b}"
        );
        let id = TransportEdgeId(self.ends.len() as u64 + 1);
        let (u, v) = (&self.nodes[a], &self.nodes[b]);
        // Stored orientation is not the allowed direction. Production road traversal is two-way.
        let ends = if next(seed) & 1 == 0 {
            (u.name.clone(), v.name.clone())
        } else {
            (v.name.clone(), u.name.clone())
        };
        self.ends.insert(id, ends);
        let length =
            ((u.x.abs_diff(v.x) as f32).powi(2) + (u.z.abs_diff(v.z) as f32).powi(2)).sqrt();
        let cost = length
            * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY
            * (1.0 + (next(seed) % 4) as f32 * 0.125);
        assert!(cost.is_finite() && cost > 0.);
        self.costs.insert(id, cost);
        self.adjacency[a].push(Arc { to: b, edge: id });
        self.adjacency[b].push(Arc { to: a, edge: id });
        id
    }
    fn ensure_link(&mut self, a: usize, b: usize, seed: &mut u64) {
        if !self.links.contains(&(a.min(b), a.max(b))) {
            self.link(a, b, seed);
        }
    }
    pub(super) fn counts(&self, tier: Tier) -> serde_json::Value {
        serde_json::json!({"tiles":tier.caps().tiles,"nodes":self.nodes.len(),"edges":self.ends.len(),"directed_edges":self.adjacency.iter().map(Vec::len).sum::<usize>(),"depots":self.depots.len(),"sites":self.sites.len(),"fleet":0,"orders":0})
    }
    pub(super) fn overview(&self) -> serde_json::Value {
        let rect = |r: Rect| [r.x, r.z, r.w, r.h];
        serde_json::json!({"districts":self.districts.iter().map(|d| serde_json::json!({"name":d.name,"bounds":rect(d.bounds),"nodes":d.count})).collect::<Vec<_>>(),
            "river":rect(self.river),"forest_regions":self.woods.len(),"ridge_regions":self.ridges.len(),
            "crossings":self.crossings.iter().map(|e| {let (a,b)=&self.ends[e]; let u=self.nodes.iter().find(|n| &n.name==a).unwrap(); let v=self.nodes.iter().find(|n| &n.name==b).unwrap(); serde_json::json!({"edge":e.0,"from":[u.x,u.z],"to":[v.x,v.z],"cost":self.costs[e]})}).collect::<Vec<_>>()})
    }
    /// Bounded geometry sample. Never present this as full region edge coverage.
    pub(super) fn map(&self) -> serde_json::Value {
        let stride = self.ends.len().div_ceil(1800).max(1);
        let mut included = vec![false; self.nodes.len()];
        let mut edges = vec![];
        for (i, arcs) in self.adjacency.iter().enumerate() {
            for arc in arcs {
                if i < arc.to
                    && (arc.edge.0 as usize % stride == 0 || self.crossings.contains(&arc.edge))
                {
                    included[i] = true;
                    included[arc.to] = true;
                    edges.push(serde_json::json!({"id":arc.edge.0,"from":i,"to":arc.to}));
                }
            }
        }
        serde_json::json!({"nodes":self.nodes.iter().enumerate().filter(|(i,_)| included[*i]).map(|(i,n)|serde_json::json!({"id":i,"x":n.x,"y":n.z,"district":NAMES.get(n.district).copied().unwrap_or("crossing-controls")})).collect::<Vec<_>>(),
            "edges":edges,"districts":self.districts.iter().map(|d|serde_json::json!({"id":d.name,"name":d.name,"x":d.bounds.x,"y":d.bounds.z,"width":d.bounds.w,"height":d.bounds.h})).collect::<Vec<_>>()})
    }
}

const NAMES: [&str; 8] = [
    "medieval-ring",
    "industrial-cul-de-sac",
    "parallel-arterials",
    "river-delta",
    "ridge-switchback",
    "rural-feeders",
    "wooded-island",
    "open-island",
];

pub(super) fn generate(seed: u64, tier: Tier) -> Fixture {
    let caps = tier.caps();
    let extent = caps.tiles as u32;
    let river_w = (extent / 24).max(8);
    let half = extent / 2;
    let mut rng = seed;
    let mut f = Fixture {
        ends: HashMap::new(),
        costs: HashMap::new(),
        nodes: Vec::with_capacity(caps.nodes),
        adjacency: Vec::with_capacity(caps.nodes),
        depots: vec![],
        sites: vec![],
        crossings: vec![],
        districts: vec![],
        plots: vec![],
        woods: vec![],
        ridges: vec![],
        river: Rect {
            x: half - river_w / 2,
            z: 0,
            w: river_w,
            h: extent,
        },
        grade_separated: [0; 4],
        true_junction: [0; 5],
        links: HashSet::new(),
    };
    let mut inner = vec![];
    let mut north = vec![];
    let mut south = vec![];
    let mut candidates: Vec<Vec<(usize, Rect)>> = vec![];
    // Reserve the top margin for the explicit crossing controls. The rest is eight sparse districts.
    let ordinary = caps.nodes - 9;
    for d in 0..8 {
        let count = ordinary / 8 + usize::from(d < ordinary % 8);
        let x0 = if d % 2 == 0 {
            4
        } else {
            f.river.x + river_w + 4
        };
        let x1 = if d % 2 == 0 {
            f.river.x - 4
        } else {
            extent - 4
        };
        let z0 = 12 + (extent - 12) * (d as u32 / 2) / 4 + 3;
        let z1 = 12 + (extent - 12) * (d as u32 / 2 + 1) / 4 - 3;
        let width = x1 - x0;
        let height = z1 - z0;
        let cols = ((count as f64 * width as f64 / height as f64).sqrt().ceil() as usize).max(2);
        let rows = count.div_ceil(cols);
        let start = f.nodes.len();
        let dx = width / (cols as u32 - 1);
        let dz = height / (rows as u32 - 1);
        assert!(dx >= 3 && dz >= 3, "undersized grid cells {dx}x{dz}");
        for i in 0..count {
            f.node(x0 + (i % cols) as u32 * dx, z0 + (i / cols) as u32 * dz, d);
        }
        f.districts.push(District {
            name: NAMES[d],
            bounds: Rect {
                x: x0,
                z: z0,
                w: width + 1,
                h: height + 1,
            },
            start,
            count,
        });
        let depth = |x: usize, y: usize| x.min(cols - 1 - x).min(y.min(rows - 1 - y));
        for i in 0..count {
            let (x, y) = (i % cols, i / cols);
            let rnd = next(&mut rng) % 17;
            if x + 1 < cols && i + 1 < count {
                let allowed = match d {
                    0 => depth(x, y) == depth(x + 1, y) || y == rows / 2 || y == rows / 2 - 1,
                    2 => y == 0 || y == rows - 1 || (y % 5 == 0 && x % 3 == 0) || rnd == 0,
                    _ => true,
                };
                if allowed {
                    f.link(start + i, start + i + 1, &mut rng);
                }
            }
            if i + cols < count {
                let allowed = match d {
                    0 => depth(x, y) == depth(x, y + 1) || x == cols / 2 || x == cols / 2 - 1,
                    1 => x == cols / 2 || (y % 5 == 0 && x == 0),
                    2 => true,
                    3 => x == (y * 3) % cols || x == cols / 2 || x == cols - 1,
                    4 => {
                        x == if y % 2 == 0 { cols - 1 } else { 0 }
                            || (i + cols + 1 >= count && x == 0)
                    }
                    5 => x == cols / 2 || (i + cols + 1 >= count && x == 0),
                    6 => x == 0 || x == cols / 2,
                    _ => true,
                };
                if allowed {
                    f.link(start + i, start + i + cols, &mut rng);
                }
            }
        }
        // Repair only truncated rows or incomplete innermost rings; use the same local grid,
        // never a nongeographic link. A BFS with a frontier joins all local components once.
        let mut seen = vec![false; count];
        seen[0] = true;
        let mut q = std::collections::VecDeque::from([0usize]);
        while let Some(i) = q.pop_front() {
            let neighbors: Vec<_> = f.adjacency[start + i]
                .iter()
                .map(|a| a.to - start)
                .collect();
            for j in neighbors {
                if !seen[j] {
                    seen[j] = true;
                    q.push_back(j);
                }
            }
        }
        for i in 1..count {
            if seen[i] {
                continue;
            }
            let p = if i % cols != 0 { i - 1 } else { i - cols };
            assert!(seen[p]);
            f.ensure_link(start + p, start + i, &mut rng);
            seen[i] = true;
            q.push_back(i);
            while let Some(j) = q.pop_front() {
                for arc in &f.adjacency[start + j] {
                    let k = arc.to - start;
                    if !seen[k] {
                        seen[k] = true;
                        q.push_back(k);
                    }
                }
            }
        }
        let iy = if d % 2 == 0 {
            rows / 2
        } else {
            (rows / 2 + d / 2).min(rows - 2)
        };
        inner.push(start + iy * cols + if d % 2 == 0 { cols - 1 } else { 0 });
        north.push(start);
        south.push(start + (rows - 1) * cols);
        let mut slots = vec![];
        for i in 0..count {
            let x = i % cols;
            if x + 1 >= cols || i + cols + 1 >= count {
                continue;
            }
            let node = &f.nodes[start + i];
            let r = Rect {
                x: node.x + 1,
                z: node.z + 1,
                w: dx - 1,
                h: dz - 1,
            };
            // Terrain occupies open cells, never road edges. Seeded patches favor woods in
            // rural/wooded districts, and ridges at the switchbacks. Areas otherwise stay open.
            let rnum = next(&mut rng) % 100;
            if rnum
                < if d == 6 || d == 5 {
                    40
                } else if d == 7 {
                    0
                } else {
                    8
                }
            {
                f.woods.push(r);
            } else if d == 4 && rnum < 38 {
                f.ridges.push(r);
            } else {
                slots.push((start + i, r));
            }
        }
        // Shuffle candidates without random iteration, preserving the deterministic input order.
        for j in (1..slots.len()).rev() {
            let k = (next(&mut rng) % (j as u64 + 1)) as usize;
            slots.swap(j, k);
        }
        candidates.push(slots);
    }
    for d in [0, 1, 2, 3] {
        f.link(south[d], north[d + 2], &mut rng);
    }
    // Three visually distinct river crossings, with nonidentical costs and lengths. Endpoints
    // on the banks are geographically offset by the underlying grid. Bridge closures are cost walls.
    for d in [0, 2, 4] {
        let a = inner[d];
        let b = inner[d + 1];
        let e = f.link(a, b, &mut rng);
        let cost = f.costs[&e] * (1.0 + d as f32 * 0.25);
        f.costs.insert(e, cost);
        f.crossings.push(e);
    }
    // Two grade-separated links cross on the map, not in the graph. A separate junction has
    // exactly the same geometric pattern but is split at the centre, sharing that node.
    let grade = [
        f.node(3, 6, 8),
        f.node(11, 6, 8),
        f.node(7, 2, 8),
        f.node(7, 10, 8),
    ];
    f.link(grade[0], grade[1], &mut rng);
    f.link(grade[2], grade[3], &mut rng);
    f.grade_separated = grade;
    let junction = [
        f.node(17, 6, 9),
        f.node(25, 6, 9),
        f.node(21, 2, 9),
        f.node(21, 10, 9),
        f.node(21, 6, 9),
    ];
    for &v in &junction[..4] {
        f.link(v, junction[4], &mut rng);
    }
    f.true_junction = junction;
    // Distinct cells; depots are assigned to the six connected districts, sites to all eight.
    for (num, is_depot) in [(caps.depots, true), (caps.sites, false)] {
        for i in 0..num {
            let d = i % if is_depot { 6 } else { 8 };
            let (node, r) = candidates[d]
                .pop()
                .expect("fixture has no available plot cell");
            let rotated = next(&mut rng) & 1 == 1;
            let large = i % 3 == 0;
            let long = if large { r.w.min(r.h) - 1 } else { 1 };
            // Same footprint envelope rotated 90 degrees, with a yard/pad on the long face.
            let (pad, footprint) = if rotated {
                (
                    Rect {
                        x: r.x,
                        z: r.z,
                        w: 1,
                        h: long,
                    },
                    Rect {
                        x: r.x + 1,
                        z: r.z,
                        w: 1,
                        h: long,
                    },
                )
            } else {
                (
                    Rect {
                        x: r.x,
                        z: r.z,
                        w: long,
                        h: 1,
                    },
                    Rect {
                        x: r.x,
                        z: r.z + 1,
                        w: long,
                        h: 1,
                    },
                )
            };
            let mut gates = vec![(footprint.x, footprint.z)];
            if long > 1 {
                gates.push((footprint.x + footprint.w - 1, footprint.z + footprint.h - 1));
            }
            assert!(
                footprint.x + footprint.w <= r.x + r.w && footprint.z + footprint.h <= r.z + r.h
            );
            assert!(!footprint.overlaps(pad));
            // Node -> apron edge -> pad -> occupied physical footprint. The apron may be a
            // road edge or a local access track; only passable cells inside or on the parcel.
            let access = vec![
                (f.nodes[node].x, f.nodes[node].z),
                (r.x, r.z - 1),
                (r.x, r.z),
            ];
            for pair in access.windows(2) {
                assert_eq!(
                    pair[0].0.abs_diff(pair[1].0) + pair[0].1.abs_diff(pair[1].1),
                    1
                );
            }
            for b in [&f.river] {
                assert!(!footprint.overlaps(*b) && !pad.overlaps(*b));
            }
            f.plots.push(Plot {
                node,
                footprint,
                pad,
                access,
                rotated,
                gates,
            });
            if is_depot {
                f.depots.push(node);
            } else {
                f.sites.push(node);
            }
        }
    }
    assert_eq!(f.nodes.len(), caps.nodes);
    assert_eq!(f.depots.len(), caps.depots);
    assert_eq!(f.sites.len(), caps.sites);
    assert!(f.nodes.iter().all(|n| n.x < extent && n.z < extent));
    f
}
