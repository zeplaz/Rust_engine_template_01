//! One river network for the whole map, drawn before any channel is dug.
//!
//! Rivers grow on a coarse net of nodes. Every river starts at a spring or a lake and takes the easiest way
//! down to a river that is already there, a lake, the sea or the map edge, so none stops halfway. A lake is one node:
//! whatever reaches it has joined. Water is then added up from the springs down and sets each river's size.
//! Layers go on top of the finished net: spring lakes, a second outlet for some of them, side streams and bends.
//! [`super::river_channels`] digs the result.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use bevy::prelude::Vec2;
use noise::{NoiseFn, Perlin};
use rand::{rngs::StdRng, Rng, SeedableRng};

use super::hydrology::{HydrologyResult, NO_FLOW};
use super::river_channels::{side_neighbours, upstream_first, width_tiles};
use super::water_class::{WaterClass, WorldWaterGrid};

/// Tiles per node.
const NODE: usize = 4;
/// Share of the way still to go below a junction that counts when a river picks where to join.
const KEEP: f32 = 0.4;
/// Price (nodes of easy ground) of a mouth of its own in the sea and at the map edge.
const SEA_MOUTH: f32 = 24.0;
const EDGE_MOUTH: f32 = 34.0;
/// Price of each metre a river has to cut into rising ground, and of each metre it lies in such a cut, per node.
const CLIMB: f32 = 0.3;
const CUT: f32 = 0.08;
/// Cuts deeper than this (m) get dear fast, and no river takes a way that needs one of [`DEEPEST_CUT_M`]:
/// water goes round a ridge, not through it.
const DEEP_CUT_M: f32 = 8.0;
const DEEPEST_CUT_M: f32 = 18.0;
/// A pond lies on ground no more than this (m) higher or lower than its middle.
const POND_RELIEF_M: f32 = 5.0;
/// Price of each metre a river falls faster than so many metres per node: water keeps to gentle valleys.
const PLUNGE: f32 = 0.6;
const GENTLE_NODE_M: f32 = 2.4;
/// No river starts where its whole way falls faster than this (m per node).
const STEEPEST_NODE_M: f32 = 4.0;
/// A node this much (m) above the land around it, up to so many nodes away, costs one more a step; one as far
/// below it is as much cheaper. Rivers lie on valley floors.
const VALLEY_M: f32 = 8.0;
const VALLEY_NODES: i32 = 4;
const VALLEY_PRICE: (f32, f32) = (-1.0, 3.0);
/// Price of a step across a lake.
const LAKE_STEP: f32 = 0.35;
/// Least length (nodes) of a river from a spring, and of a lake's outlet.
const SPRING_RUN: usize = 7;
const LAKE_RUN: usize = 3;
/// Nodes between a new spring, or a new side stream, and every river there is.
const SPRING_GAP: f32 = 14.0;
const SIDE_GAP: f32 = 9.0;
/// Nodes of map for each place tried as a spring, or as a side stream.
const SPRING_TRIES: usize = 30;
const SIDE_TRIES: usize = 16;
/// Spring lakes that may also feed the river on the other side, one per this many nodes of map.
const SHARE_NODES: usize = 3300;
/// The way to that river costs no more than this.
const SHARE_REACH: f32 = 45.0;
/// Springs keep this many nodes from standing water and the map edge.
const SHORE_NODES: i32 = 3;
/// Radius (tiles) of a spring lake and of the pond a side stream starts in.
const SPRING_LAKE: (f32, f32) = (4.5, 7.0);
const SIDE_POND: (f32, f32) = (2.6, 3.6);
/// A river that comes this near (tiles) to another one has joined it.
const JOIN_TILES: i32 = 7;
/// A river that comes this near (tiles) to standing water runs through it: a wide one would touch it anyway.
const SHORE_TILES: i32 = 4;
/// A bend straightens within this many tiles of the river's ends and of standing water.
const CALM_TILES: usize = 14;
/// Bends halve where the ground falls this fast (m per tile).
const BEND_FALL_M: f32 = 0.9;
const NONE: usize = usize::MAX;

/// Where the rivers of a map come from.
#[derive(Clone, Copy, Debug)]
pub struct RiverWish {
    pub seed: u64,
    /// The world's river count; 0 = no rivers.
    pub rivers: u32,
}

impl RiverWish {
    /// More or fewer rivers than a map of this size (tiles) has by default.
    fn density(self, side: usize) -> f32 {
        let usual = (side as f32 * 5.0 / 320.0).round().clamp(1.0, 16.0);
        (self.rivers as f32 / usual).clamp(0.4, 2.5)
    }
}

/// River centrelines as tiles.
#[derive(Clone, Debug, Default)]
pub(super) struct Template {
    pub(super) centre: Vec<bool>,
    /// Tile each river tile runs into, or [`NO_FLOW`]. Every tile of a lake leads to its outlet.
    pub(super) downstream: Vec<u32>,
    /// Water (springs) that runs through each tile.
    pub(super) flow: Vec<f32>,
    /// First tile of every second outlet, with a tile of its lake.
    pub(super) shared: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    Spring,
    Side,
    Lake,
    /// Second outlet of a spring lake.
    Shared,
}

impl Start {
    fn water(self) -> f32 {
        match self {
            Self::Spring => 1.0,
            Self::Side | Self::Shared => 0.6,
            Self::Lake => 0.5,
        }
    }
}

/// Draw the river network of a map. Spring lakes are added to `grid`.
pub(super) fn draw_template(
    grid: &mut WorldWaterGrid,
    hydro: &HydrologyResult,
    ground_m: &[f32],
    wish: RiverWish,
) -> Template {
    let n = grid.classes.len();
    let empty = || Template {
        centre: vec![false; n],
        downstream: vec![NO_FLOW; n],
        flow: vec![0.0; n],
        shared: Vec::new(),
    };
    let (w, h) = (grid.width as usize, grid.height as usize);
    if wish.rivers == 0 || w < 8 * NODE || h < 8 * NODE {
        return empty();
    }
    // Lakes count with their water, not with the hollow they fill.
    let range = hydro.filled_dem.len() == n;
    let land: Vec<f32> = (0..n)
        .map(|i| if range && grid.classes[i].is_standing() { ground_m[i].max(hydro.filled_dem[i]) } else { ground_m[i] })
        .collect();
    let mut rng = StdRng::seed_from_u64(wish.seed ^ 0x51AE_77E1);
    let mut net = Net::new(grid, &land, &mut rng);
    let density = wish.density(w.max(h));
    net.springs(Start::Spring, SPRING_GAP / density.sqrt(), SPRING_TRIES, 1.0, &mut rng);
    net.drain_lakes();
    net.share_springs();
    net.springs(Start::Side, SIDE_GAP / density.sqrt(), SIDE_TRIES, 0.35, &mut rng);

    for &(p, kind) in &net.starts {
        let size = match kind {
            Start::Spring => SPRING_LAKE,
            Start::Side => SIDE_POND,
            Start::Lake | Start::Shared => continue,
        };
        paint_pond(grid, ground_m, net.at[p], rng.gen_range(size.0..size.1));
    }
    let mut tiles = Tiles::new(grid);
    for course in net.courses() {
        tiles.lay(&net, &course, &mut rng);
    }
    tiles.finish()
}

/// The coarse net.
struct Net {
    w: usize,
    h: usize,
    /// Ground (m), standing water with a way out of the map (the sea), and the lake each node belongs to.
    ground: Vec<f32>,
    sea: Vec<bool>,
    lake: Vec<Option<usize>>,
    lakes: Vec<Vec<usize>>,
    /// Price of a step; uneven, so that rivers wander.
    hard: Vec<f32>,
    /// Height (m) of the map's low ground.
    low: f32,
    /// Where each node lies (tiles).
    at: Vec<Vec2>,
    on: Vec<bool>,
    down: Vec<usize>,
    /// Nodes to go to the end of the river, and that end.
    left: Vec<f32>,
    root: Vec<usize>,
    starts: Vec<(usize, Start)>,
}

/// One river from its start to its end, or to the larger river it joins.
struct Course {
    nodes: Vec<usize>,
    /// Water at each of them.
    water: Vec<f32>,
    kind: Start,
}

impl Net {
    fn new(grid: &WorldWaterGrid, land: &[f32], rng: &mut StdRng) -> Self {
        let tw = grid.width as usize;
        let (w, h) = (tw / NODE, grid.height as usize / NODE);
        let n = w * h;
        let (mut ground, mut sea, mut wet) = (vec![0.0; n], vec![false; n], vec![false; n]);
        for p in 0..n {
            let (mut oceans, mut lakes) = (0, 0);
            for i in (0..NODE * NODE).map(|k| (p / w * NODE + k / NODE) * tw + p % w * NODE + k % NODE) {
                ground[p] += land[i] / (NODE * NODE) as f32;
                oceans += usize::from(grid.classes[i] == WaterClass::Ocean);
                lakes += usize::from(grid.classes[i] == WaterClass::Lake);
            }
            sea[p] = oceans * 5 > NODE * NODE * 2;
            wet[p] = !sea[p] && lakes * 5 > NODE * NODE * 2;
        }
        let mut net = Self {
            w,
            h,
            ground,
            sea,
            lake: vec![None; n],
            lakes: Vec::new(),
            hard: Vec::new(),
            low: 0.0,
            at: Vec::new(),
            on: vec![false; n],
            down: vec![NONE; n],
            left: vec![0.0; n],
            root: vec![NONE; n],
            starts: Vec::new(),
        };
        // Rivers follow the lie of the land, not its bumps.
        for _ in 0..2 {
            net.ground = (0..n)
                .map(|p| {
                    let (sum, count) = net.around(p).fold((net.ground[p], 1.0), |a, q| (a.0 + net.ground[q], a.1 + 1.0));
                    sum / count
                })
                .collect();
        }
        for p in 0..n {
            if !wet[p] || net.lake[p].is_some() {
                continue;
            }
            let k = net.lakes.len();
            let mut body = vec![p];
            net.lake[p] = Some(k);
            let mut next = 0;
            while let Some(&q) = body.get(next) {
                next += 1;
                for r in side_neighbours(q, w, n) {
                    if wet[r] && net.lake[r].is_none() {
                        net.lake[r] = Some(k);
                        body.push(r);
                    }
                }
            }
            net.lakes.push(body);
        }
        let mut dry: Vec<f32> = (0..n).filter(|&p| !net.sea[p]).map(|p| net.ground[p]).collect();
        dry.sort_by(f32::total_cmp);
        net.low = dry.get(dry.len() / 20).copied().unwrap_or(0.0);
        let (fine, broad) = (Perlin::new(rng.gen()), Perlin::new(rng.gen()));
        net.hard = (0..n)
            .map(|p| {
                let (x, y) = ((p % w) as f64 + 0.5, (p / w) as f64 + 0.5);
                let uneven = 2.0 * fine.get([x / 3.5, y / 3.5]) + 1.65 * broad.get([x / 11.0, y / 11.0]);
                // A river along the map edge is half a river.
                let rim = if net.rim(p) < 3 { 1.0 } else { 0.0 };
                let (sum, count) = net.within(p, VALLEY_NODES).fold((0.0, 0.0), |a, q| (a.0 + net.ground[q], a.1 + 1.0));
                let above = ((net.ground[p] - sum / count) / VALLEY_M).clamp(VALLEY_PRICE.0, VALLEY_PRICE.1);
                (1.3 + 0.6 * uneven as f32 + above).clamp(0.4, 5.0) + rim
            })
            .collect();
        net.at = (0..n)
            .map(|p| {
                let mut off = || (NODE as f32 - 1.0) * 0.5 + rng.gen_range(-1.5..1.5);
                Vec2::new((p % w * NODE) as f32 + off(), (p / w * NODE) as f32 + off())
            })
            .collect();
        net
    }

    /// Nodes between `p` and the map edge.
    fn rim(&self, p: usize) -> usize {
        let (x, y) = (p % self.w, p / self.w);
        x.min(y).min(self.w - 1 - x).min(self.h - 1 - y)
    }

    /// The nodes at most `r` away on either axis, `p` included.
    fn within(&self, p: usize, r: i32) -> impl Iterator<Item = usize> {
        let (w, h) = (self.w as i32, self.h as i32);
        let (x, y) = (p as i32 % w, p as i32 / w);
        ((y - r).max(0)..=(y + r).min(h - 1))
            .flat_map(move |j| ((x - r).max(0)..=(x + r).min(w - 1)).map(move |i| (j * w + i) as usize))
    }

    fn around(&self, p: usize) -> impl Iterator<Item = usize> {
        self.within(p, 1).filter(move |&q| q != p)
    }

    fn apart(&self, p: usize, q: usize) -> f32 {
        let (dx, dy) = ((p % self.w).abs_diff(q % self.w), (p / self.w).abs_diff(q / self.w));
        ((dx * dx + dy * dy) as f32).sqrt()
    }

    /// The easiest way from `start` to a river, the sea or the map edge. Rivers that end at `avoid` do not
    /// count, nor does anything dearer than `reach`.
    fn way(&self, start: usize, avoid: usize, reach: f32) -> Option<Vec<usize>> {
        // Costs in thousandths, so that the order is exact.
        let key = |c: f32| (c * 1000.0) as u32;
        // Cost, the node before, and the lowest ground on the way: a river never rises again.
        let mut best: HashMap<usize, (f32, usize, f32)> = HashMap::from([(start, (0.0, start, self.ground[start]))]);
        let mut heap = BinaryHeap::from([(Reverse(0u32), start)]);
        let mut end: Option<(f32, usize)> = None;
        while let Some((Reverse(k), p)) = heap.pop() {
            let (cost, _, lowest) = best[&p];
            if k > key(cost) {
                continue;
            }
            if cost > reach || end.is_some_and(|e| cost >= e.0) {
                break;
            }
            let mut finish = |total: f32| {
                if end.is_none_or(|e| total < e.0) {
                    end = Some((total, p));
                }
            };
            if self.on[p] {
                if self.root[p] != avoid {
                    finish(cost + KEEP * self.left[p]);
                }
                continue;
            }
            if self.sea[p] {
                finish(cost + SEA_MOUTH);
                continue;
            }
            if self.rim(p) == 0 {
                // Leave where the edge is low.
                let near = self.within(p, 6).map(|q| self.ground[q]).fold(f32::INFINITY, f32::min);
                let high = 0.25 * (self.ground[p] - near) + 0.12 * (self.ground[p] - self.low).max(0.0);
                finish(cost + EDGE_MOUTH + high);
            }
            for q in self.around(p) {
                let same_lake = self.lake[p].is_some() && self.lake[p] == self.lake[q];
                let step = if same_lake {
                    LAKE_STEP * self.apart(p, q)
                } else {
                    let (fall, far) = (self.ground[p] - self.ground[q], self.apart(p, q));
                    let cut = (self.ground[q] - lowest).max(0.0);
                    self.hard[q] * far + CLIMB * (-fall).max(0.0)
                        + CUT * far * cut * (1.0 + cut / DEEP_CUT_M)
                        + PLUNGE * (fall - GENTLE_NODE_M * far).max(0.0)
                };
                let next = cost + step;
                if best.get(&q).is_none_or(|b| next < b.0) {
                    best.insert(q, (next, p, lowest.min(self.ground[q])));
                    heap.push((Reverse(key(next)), q));
                }
            }
        }
        let back = |&p: &usize| Some(best[&p].1).filter(|&q| q != p);
        let mut way: Vec<usize> = std::iter::successors(Some(end?.1), back).collect();
        way.reverse();
        let mut lowest = f32::INFINITY;
        let shallow = way.iter().all(|&p| {
            lowest = lowest.min(self.ground[p]);
            self.ground[p] - lowest <= DEEPEST_CUT_M
        });
        shallow.then_some(way)
    }

    /// Add `way` to the net.
    fn add(&mut self, way: &[usize], kind: Start) {
        for pair in way.windows(2).rev() {
            let (a, b) = (pair[0], pair[1]);
            if !self.on[b] {
                self.on[b] = true;
                self.root[b] = b;
            }
            self.on[a] = true;
            self.down[a] = b;
            self.left[a] = self.left[b] + self.apart(a, b);
            self.root[a] = self.root[b];
        }
        // A lake on a river is one piece of water.
        let mut lakes: Vec<usize> = way.iter().filter_map(|&p| self.lake[p]).collect();
        lakes.dedup();
        for k in lakes {
            let on = self.lakes[k].iter().copied().filter(|&p| self.on[p]);
            let Some(out) = on.min_by(|&a, &b| self.left[a].total_cmp(&self.left[b])) else { continue };
            for p in self.lakes[k].clone() {
                if !self.on[p] {
                    self.on[p] = true;
                    self.down[p] = out;
                    self.left[p] = self.left[out] + 0.01;
                    self.root[p] = self.root[out];
                }
            }
        }
        self.starts.push((way[0], kind));
    }

    /// Start rivers all over the map, high ground first, `gap` nodes from every river there is.
    fn springs(&mut self, kind: Start, gap: f32, tries: usize, high: f32, rng: &mut StdRng) {
        let n = self.ground.len();
        let mut places: Vec<(f32, usize)> = (0..n.div_ceil(tries))
            .map(|_| {
                let p = rng.gen_range(0..n);
                (self.ground[p] * high + rng.gen_range(0.0..60.0), p)
            })
            .collect();
        places.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, p) in places {
            let shore = self.within(p, SHORE_NODES).any(|q| self.sea[q] || self.lake[q].is_some());
            let near = self.within(p, gap.ceil() as i32).any(|q| self.on[q] && self.apart(p, q) < gap);
            if shore || near || self.rim(p) < SHORE_NODES as usize {
                continue;
            }
            let gentle = |w: &[usize]| {
                let far: f32 = w.windows(2).map(|s| self.apart(s[0], s[1])).sum();
                self.ground[p] - self.ground[w[w.len() - 1]] <= STEEPEST_NODE_M * far
            };
            let way = self.way(p, NONE, f32::INFINITY).filter(|w| w.len() >= SPRING_RUN && gentle(w));
            if let Some(way) = way {
                self.add(&way, kind);
            }
        }
    }

    /// Give every lake no river has reached an outlet, the largest first.
    fn drain_lakes(&mut self) {
        let mut order: Vec<usize> = (0..self.lakes.len()).filter(|&k| self.lakes[k].len() >= 3).collect();
        order.sort_by_key(|&k| Reverse(self.lakes[k].len()));
        for k in order {
            let body = &self.lakes[k];
            if body.iter().any(|&p| self.on[p]) {
                continue;
            }
            let Some(&start) = body.iter().min_by(|&&a, &&b| self.ground[a].total_cmp(&self.ground[b])) else { continue };
            if let Some(way) = self.way(start, NONE, f32::INFINITY).filter(|w| w.len() >= LAKE_RUN) {
                self.add(&way, Start::Lake);
            }
        }
    }

    /// Let some spring lakes on a ridge feed the river on the other side as well.
    fn share_springs(&mut self) {
        let most = self.ground.len().div_ceil(SHARE_NODES);
        let springs: Vec<usize> = self.starts.iter().filter(|s| s.1 == Start::Spring).map(|s| s.0).collect();
        let mut done = 0;
        for p in springs {
            let free = self.around(p).filter(|&q| !self.on[q] && !self.sea[q] && self.lake[q].is_none());
            let Some(q) = free.max_by(|&a, &b| self.ground[a].total_cmp(&self.ground[b])) else { continue };
            let way = self.way(q, self.root[p], SHARE_REACH);
            let Some(way) = way.filter(|w| w.len() > 5 && self.on[w[w.len() - 1]]) else { continue };
            self.add(&way, Start::Shared);
            // It starts in the lake itself.
            self.at[q] = self.at[p];
            done += 1;
            if done == most {
                break;
            }
        }
    }

    /// Every river, larger ones before those that join them. At a junction the one with most water goes on.
    fn courses(&self) -> Vec<Course> {
        let mut water = vec![0.0; self.on.len()];
        for &(p, kind) in &self.starts {
            water[p] += kind.water();
        }
        let mut order: Vec<usize> = (0..self.on.len()).filter(|&p| self.down[p] != NONE).collect();
        order.sort_by(|&a, &b| self.left[b].total_cmp(&self.left[a]).then(a.cmp(&b)));
        let mut main = vec![NONE; self.on.len()];
        for &p in &order {
            let d = self.down[p];
            water[d] += water[p];
            let better = |o: usize| (water[p], self.left[p]) > (water[o], self.left[o]);
            if main[d] == NONE || better(main[d]) {
                main[d] = p;
            }
        }
        let mut courses: Vec<Course> = self
            .starts
            .iter()
            .filter(|s| main[s.0] == NONE)
            .map(|&(start, kind)| {
                let mut nodes = vec![start];
                let mut p = start;
                while self.down[p] != NONE {
                    let joined = main[self.down[p]] != p;
                    p = self.down[p];
                    nodes.push(p);
                    if joined {
                        break;
                    }
                }
                let water = nodes.iter().scan(0.0, |last, &p| {
                    // The last node may belong to a larger river.
                    *last = if main[p] == NONE || nodes.contains(&main[p]) { water[p] } else { *last };
                    Some(*last)
                });
                Course { water: water.collect(), nodes, kind }
            })
            .collect();
        courses.sort_by(|a, b| {
            let end = |c: &Course| self.left[c.nodes[c.nodes.len() - 1]];
            end(a).total_cmp(&end(b)).then(b.water[b.water.len() - 1].total_cmp(&a.water[a.water.len() - 1]))
        });
        courses
    }

    /// Ground (m) near tile `t`.
    fn ground_at(&self, t: Vec2) -> f32 {
        let node = |v: f32, n: usize| ((v / NODE as f32).max(0.0) as usize).min(n - 1);
        self.ground[node(t.y, self.h) * self.w + node(t.x, self.w)]
    }
}

/// Add a small lake with an uneven shore. On a slope it stretches along the hillside.
fn paint_pond(grid: &mut WorldWaterGrid, ground_m: &[f32], at: Vec2, radius: f32) {
    let (w, n) = (grid.width as usize, grid.classes.len());
    let r = (radius * 1.4).ceil() as i32;
    let (cx, cy) = (at.x.round() as i32, at.y.round() as i32);
    let mut inside = std::collections::HashSet::new();
    for (x, y) in (cy - r..=cy + r).flat_map(|y| (cx - r..=cx + r).map(move |x| (x, y))) {
        let to = Vec2::new(x as f32, y as f32) - at;
        let turn = to.y.atan2(to.x);
        let shore = radius * (1.0 + 0.25 * (2.0 * turn + at.x).sin() + 0.15 * (3.0 * turn + at.y).sin());
        if to.length() < shore && grid.class_at(x, y).is_some_and(|c| !c.is_open_water()) {
            inside.insert(y as usize * w + x as usize);
        }
    }
    let middle = cy as usize * w + cx as usize;
    let mut pond = vec![middle];
    while let Some(i) = pond.pop() {
        if inside.remove(&i) {
            grid.classes[i] = WaterClass::Lake;
            let level = |j: &usize| (ground_m[*j] - ground_m[middle]).abs() <= POND_RELIEF_M;
            pond.extend(side_neighbours(i, w, n).filter(level));
        }
    }
}

/// Round the corners off a line (Chaikin).
fn round_corners(mut line: Vec<Vec2>) -> Vec<Vec2> {
    for _ in 0..2 {
        let Some((&first, &last)) = line.first().zip(line.last()) else { break };
        let cut = line.windows(2).flat_map(|p| [p[0].lerp(p[1], 0.25), p[0].lerp(p[1], 0.75)]);
        line = std::iter::once(first).chain(cut).chain([last]).collect();
    }
    line
}

/// `path` (a point per tile or so) swinging from side to side, calm near its ends and wherever `water` is near.
/// `size` gives the reach of the bends at each point (tiles) and the length of a full one.
fn swing(
    path: &[Vec2],
    turn_from: f32,
    size: impl Fn(usize) -> (f32, f32),
    water: impl Fn(Vec2) -> bool,
) -> Vec<Vec2> {
    let last = path.len() - 1;
    // Tiles to the nearest end or standing water.
    let mut room: Vec<usize> =
        path.iter().enumerate().map(|(k, &p)| if water(p) { 0 } else { k.min(last - k) }).collect();
    for k in 1..=last {
        room[k] = room[k].min(room[k - 1] + 1);
    }
    for k in (0..last).rev() {
        room[k] = room[k].min(room[k + 1] + 1);
    }
    let mut turn = turn_from;
    (0..=last)
        .map(|k| {
            let along = (path[(k + 3).min(last)] - path[k.saturating_sub(3)]).normalize_or_zero();
            let (reach, length) = size(k);
            // No two bends alike.
            turn += std::f32::consts::TAU / length * (1.0 + 0.35 * (k as f32 * 0.045 + turn_from).sin());
            let uneven = 0.7 + 0.45 * (k as f32 * 0.031 + 2.0 * turn_from).sin();
            let calm = (room[k] as f32 / CALM_TILES as f32).min(1.0);
            path[k] + along.perp() * turn.sin() * reach * uneven * calm
        })
        .collect()
}

/// The net on the map's own tiles.
struct Tiles<'a> {
    grid: &'a WorldWaterGrid,
    out: Template,
    /// The lake each tile belongs to, and the lakes that have an outlet.
    lake: Vec<Option<usize>>,
    drained: Vec<bool>,
}

impl<'a> Tiles<'a> {
    fn new(grid: &'a WorldWaterGrid) -> Self {
        let n = grid.classes.len();
        let mut lake = vec![None; n];
        let bodies = super::river_channels::lake_bodies(grid);
        for (k, body) in bodies.iter().enumerate() {
            for &i in body {
                lake[i] = Some(k);
            }
        }
        let out = Template {
            centre: vec![false; n],
            downstream: vec![NO_FLOW; n],
            flow: vec![0.0; n],
            shared: Vec::new(),
        };
        Self { grid, out, lake, drained: vec![false; bodies.len()] }
    }

    fn at(&self, i: usize) -> Vec2 {
        let w = self.grid.width as usize;
        Vec2::new((i % w) as f32, (i / w) as f32)
    }

    fn tile(&self, p: Vec2) -> usize {
        let clamp = |v: f32, n: u32| v.round().clamp(0.0, n as f32 - 1.0) as usize;
        clamp(p.y, self.grid.height) * self.grid.width as usize + clamp(p.x, self.grid.width)
    }

    /// The nearest tile within `r` of `p` that `wanted` accepts.
    fn nearest(&self, p: Vec2, r: i32, wanted: impl Fn(usize) -> bool) -> Option<usize> {
        let (w, h) = (self.grid.width as i32, self.grid.height as i32);
        let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
        ((cy - r).max(0)..=(cy + r).min(h - 1))
            .flat_map(|y| ((cx - r).max(0)..=(cx + r).min(w - 1)).map(move |x| (y * w + x) as usize))
            .filter(|&i| wanted(i) && self.at(i).distance(p) <= r as f32)
            .min_by(|&a, &b| self.at(a).distance(p).total_cmp(&self.at(b).distance(p)))
    }

    /// Water that a river at tile `t` has reached.
    fn contact(&self, t: usize) -> Option<usize> {
        let standing = |i: usize| self.grid.classes[i].is_standing();
        if standing(t) {
            return Some(t);
        }
        self.nearest(self.at(t), SHORE_TILES, standing)
            .or_else(|| self.nearest(self.at(t), JOIN_TILES, |i| self.out.centre[i]))
    }

    /// Tiles on the straight line between two tiles, both left out.
    fn between(&self, a: usize, b: usize) -> Vec<usize> {
        let (from, to) = (self.at(a), self.at(b));
        let steps = (to - from).abs().max_element() as usize;
        (1..steps).map(|s| self.tile(from.lerp(to, s as f32 / steps as f32))).collect()
    }

    fn down(&self, i: usize) -> Option<usize> {
        Some(self.out.downstream[i] as usize).filter(|_| self.out.downstream[i] != NO_FLOW)
    }

    /// Lay a course from its end up, so that every tile knows where its water goes. Where the course touches
    /// other water on the way, it starts afresh from there.
    fn lay(&mut self, net: &Net, course: &Course, rng: &mut StdRng) {
        let end = course.nodes[course.nodes.len() - 1];
        let mut line: Vec<Vec2> = course.nodes.iter().map(|&p| net.at[p]).collect();
        // A lake may reach the outermost nodes; its river still has to leave the map.
        let edge = net.down[end] == NONE && !net.sea[end];
        if edge {
            line.push(self.to_edge(net.at[end]));
        } else {
            let water = |i: usize| self.out.centre[i] || self.grid.classes[i].is_standing();
            let Some(i) = self.nearest(net.at[end], 16, water) else { return };
            let last = line.len() - 1;
            line[last] = self.at(i);
        }
        let path = self.bends(net, &line, &course.water, rng);
        let source = self.lake[self.tile(path[0])];

        let mut own: Vec<usize> = Vec::new();
        let mut anchor: Option<usize> = None;
        let mut top = None;
        for (step, t) in self.up_the_line(&path).into_iter().enumerate() {
            // A lake beside the map edge still needs the last tile for its way out.
            let leaves = edge && step == 0;
            if let Some(c) = self.contact(t).filter(|_| !leaves) {
                let from = own.last().copied().or(anchor);
                let lake = self.lake[c].filter(|_| from.is_some());
                if let Some((k, from)) = lake.zip(from) {
                    let second = self.drained[k] && source == Some(k) && !own.is_empty() && !self.runs_into(anchor, k);
                    if second || (!self.drained[k] && !self.runs_into(anchor, k)) {
                        own.extend(self.between(from, t));
                        if t != c {
                            own.push(t);
                            own.extend(self.between(t, c));
                        }
                        // Water does not cross corners, so the last tile shares a side with the lake.
                        let last = own.iter().rev().copied().find(|&i| !self.grid.classes[i].is_standing());
                        let first = self.beside_lake(last.unwrap_or(from), c);
                        own.push(first);
                        self.commit(&mut own, anchor);
                        let first = if self.out.centre[first] { first } else { from };
                        if second {
                            self.out.shared.push((first, c));
                            top = Some(first);
                            break;
                        }
                        self.drain(c, first);
                    }
                }
                own.clear();
                anchor = Some(c);
                top = Some(c);
            } else if let Some(k) = own.iter().position(|&o| o == t) {
                own.truncate(k + 1);
            } else {
                if let Some(from) = own.last().copied().or(anchor) {
                    own.extend(self.between(from, t));
                }
                own.push(t);
            }
        }
        if let Some(&t) = own.last() {
            top = Some(t);
        }
        self.commit(&mut own, anchor);
        if let Some(t) = top {
            self.out.flow[t] += course.kind.water();
        }
    }

    /// The tile between `from` and the lake tile `t` next to it that shares a side with the lake.
    fn beside_lake(&self, from: usize, t: usize) -> usize {
        let w = self.grid.width as usize;
        // A corner step has a tile on either side of it; a straight one has only `from`.
        let corners = [from / w * w + t % w, t / w * w + from % w];
        corners.into_iter().find(|&i| !self.grid.classes[i].is_standing()).unwrap_or(from)
    }

    /// Does the water at `from` end up in lake `k`?
    fn runs_into(&self, from: Option<usize>, k: usize) -> bool {
        std::iter::successors(from, |&i| self.down(i)).any(|i| self.lake[i] == Some(k))
    }

    /// Make `own` (lowest tile first) a river that runs into `anchor`.
    fn commit(&mut self, own: &mut Vec<usize>, anchor: Option<usize>) {
        let mut below = anchor;
        for t in own.drain(..) {
            if self.out.centre[t] || self.grid.classes[t].is_standing() {
                continue;
            }
            self.out.centre[t] = true;
            self.out.downstream[t] = below.map_or(NO_FLOW, |b| b as u32);
            below = Some(t);
        }
    }

    /// Lead all of a lake to its tile `c`, and from there to `outlet`.
    fn drain(&mut self, c: usize, outlet: usize) {
        let Some(k) = self.lake[c] else { return };
        let (w, n) = (self.grid.width as usize, self.lake.len());
        self.drained[k] = true;
        self.out.downstream[c] = outlet as u32;
        let mut body = std::collections::VecDeque::from([c]);
        let mut seen = std::collections::HashSet::from([c]);
        while let Some(i) = body.pop_front() {
            for j in side_neighbours(i, w, n) {
                if self.lake[j] == Some(k) && seen.insert(j) {
                    self.out.downstream[j] = i as u32;
                    body.push_back(j);
                }
            }
        }
    }

    /// The point of the map edge nearest to `p`.
    fn to_edge(&self, p: Vec2) -> Vec2 {
        let (right, bottom) = (self.grid.width as f32 - 1.0, self.grid.height as f32 - 1.0);
        let ways = [Vec2::new(0.0, p.y), Vec2::new(right, p.y), Vec2::new(p.x, 0.0), Vec2::new(p.x, bottom)];
        ways.into_iter().min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))).unwrap_or(p)
    }

    /// The course as a smooth line with a point per tile, and bends where the ground is flat.
    fn bends(&self, net: &Net, line: &[Vec2], water: &[f32], rng: &mut StdRng) -> Vec<Vec2> {
        let line = round_corners(line.to_vec());
        let mut path = vec![line[0]];
        for p in line.windows(2) {
            let steps = p[0].distance(p[1]).ceil().max(1.0) as usize;
            path.extend((1..=steps).map(|s| p[0].lerp(p[1], s as f32 / steps as f32)));
        }
        let last = path.len() - 1;
        let size = |k: usize| {
            let node = k * (water.len() - 1) / last.max(1);
            let width = width_tiles(water[node]);
            let (a, b) = (k.saturating_sub(8), (k + 8).min(last));
            let fall = (net.ground_at(path[a]) - net.ground_at(path[b])).abs() / (b - a).max(1) as f32;
            let flat = 1.0 / (1.0 + (fall / BEND_FALL_M).powi(2));
            ((0.6 + 0.95 * width) * flat, 16.0 * width.powf(0.7))
        };
        let near_lake = |p: Vec2| self.nearest(p, 5, |i| self.grid.classes[i].is_standing()).is_some();
        swing(&path, rng.gen_range(0.0..std::f32::consts::TAU), size, near_lake)
    }

    /// Tiles under `path`, from its end to its start, each next to the one before.
    fn up_the_line(&self, path: &[Vec2]) -> Vec<usize> {
        let mut tiles: Vec<usize> = Vec::new();
        for &p in path.iter().rev() {
            let t = self.tile(p);
            if let Some(&before) = tiles.last() {
                tiles.extend(self.between(before, t));
            }
            tiles.push(t);
        }
        tiles.dedup();
        tiles
    }

    /// Add the water up from the springs down.
    fn finish(mut self) -> Template {
        for i in upstream_first(&self.out.downstream) {
            if let Some(d) = self.down(i) {
                self.out.flow[d] += self.out.flow[i];
            }
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 200;

    /// Ground that falls 1 m a tile to the south, sea along the southern edge, a lake in the middle.
    fn slope() -> (WorldWaterGrid, Vec<f32>) {
        let classes = (0..W * W).map(|i| {
            let (x, y) = (i % W, i / W);
            match (x, y) {
                (_, 188..) => WaterClass::Ocean,
                (90..=110, 90..=110) => WaterClass::Lake,
                _ => WaterClass::Dry,
            }
        });
        let grid = WorldWaterGrid { width: W as u32, height: W as u32, classes: classes.collect(), stamp: 1 };
        (grid, (0..W * W).map(|i| 400.0 - (i / W) as f32).collect())
    }

    fn drawn(seed: u64, rivers: u32) -> (WorldWaterGrid, Template) {
        let (mut grid, ground) = slope();
        let t = draw_template(&mut grid, &HydrologyResult::default(), &ground, RiverWish { seed, rivers });
        (grid, t)
    }

    #[test]
    fn every_river_ends_in_the_sea_or_at_the_map_edge_and_none_runs_in_a_ring() {
        for seed in 0..12 {
            let (grid, t) = drawn(seed, 3);
            assert!(t.centre.iter().any(|c| *c), "seed {seed}: no rivers");
            for start in (0..W * W).filter(|&i| t.centre[i]) {
                let mut at = start;
                let mut steps = 0;
                while t.downstream[at] != NO_FLOW {
                    at = t.downstream[at] as usize;
                    steps += 1;
                    assert!(steps < W * W, "seed {seed}: a ring at {start}");
                }
                let (x, y) = (at % W, at / W);
                let out = x == 0 || y == 0 || x + 1 == W || y + 1 == W || grid.classes[at].is_standing();
                assert!(out, "seed {seed}: the river from {start} stops at {x}, {y}");
            }
        }
    }

    #[test]
    fn rivers_start_in_a_lake_and_carry_more_water_on_the_way_down() {
        let (grid, t) = drawn(3, 3);
        let mut fed = vec![false; W * W];
        for i in (0..W * W).filter(|&i| t.downstream[i] != NO_FLOW) {
            let d = t.downstream[i] as usize;
            fed[d] = true;
            assert!(t.flow[d] >= t.flow[i], "water is lost at {d}");
        }
        for (top, _) in &t.shared {
            fed[*top] = true;
        }
        for i in (0..W * W).filter(|&i| t.centre[i] && !fed[i]) {
            let lake = side_neighbours(i, W, W * W).any(|j| grid.classes[j].is_standing());
            assert!(lake, "a river starts on dry land at {}, {}", i % W, i / W);
        }
        assert!(t.flow.iter().copied().fold(0.0, f32::max) >= 1.6, "no river has a second spring");
    }

    #[test]
    fn a_world_without_rivers_stays_without_and_more_rivers_are_more() {
        assert!(drawn(3, 0).1.centre.iter().all(|c| !c));
        let count = |rivers| (0..6).map(|s| drawn(s, rivers).1.centre.iter().filter(|c| **c).count()).sum::<usize>();
        assert!(count(8) > count(1));
    }

    #[test]
    fn bends_keep_the_ends_and_stay_off_standing_water() {
        let line: Vec<Vec2> = (0..100).map(|x| Vec2::new(x as f32, 20.0)).collect();
        let bent = swing(&line, 1.0, |_| (3.0, 27.0), |_| false);
        assert_eq!((bent[0], bent[99]), (line[0], line[99]));
        let off = |p: &Vec2| p.y - 20.0;
        assert!(bent.iter().map(off).fold(0.0, f32::max) > 1.0);
        assert!(bent.iter().map(off).fold(0.0, f32::min) < -1.0);
        assert!(bent.windows(2).all(|p| p[0].distance(p[1]) < 1.8), "no jumps");
        let calm = swing(&line, 1.0, |_| (3.0, 27.0), |p| (30.0..50.0).contains(&p.x));
        assert!(calm[30..50].iter().all(|p| p.y == 20.0));
    }
}
