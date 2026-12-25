//! What it takes to build a dam at any place on a river: how high the water can stand, which banks have
//! to be raised, where the river has to be dug out, and which land the reservoir covers.
//!
//! Pure rules on the ground as it is. Nothing here knows a map, a seed or a prepared place, and nothing
//! is changed: the plan is a proposal the player sees, adjusts and then orders.
//!
//! 1. The river crosses the dam toward the lower side ([`downstream_by_ground`]).
//! 2. For a level, the river above the dam must end up under water. Land that is high enough holds it; where it
//!    is too low, earth banks close the gap. Of all lines of banks that would do, the one that takes the least
//!    earth is a minimum cut between the river and everywhere the water could run off to.
//!    Water that stands higher already (a lake further up) is no way out either.
//! 3. The highest level is the one whose banks are still affordable, or the height of the dam. The proposed
//!    level is a useful rise above the river, or as high as the valley holds with hardly any earth.
//! 4. Below the dam the bed is dug out as far as the river's own lower bed, so the outflow drains.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque};

use bevy::prelude::IVec2;

use crate::terrain::valley_axis::downstream_by_ground;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const TILE_AREA_M2: f32 = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;
/// Dam and banks stand this much (m) above the reservoir.
pub const FREEBOARD_M: f32 = 2.0;
/// Rise (m) above the river that is proposed where the banks for it take no more earth (m3) than this.
const PROPOSED_RISE_M: f32 = 8.0;
const BANK_BUDGET_M3: f32 = 100_000.0;
/// Banks this small (m3) are always worth a higher level.
const BANK_SMALL_M3: f32 = 10_000.0;
/// The most earth (m3) the player can ask for.
const BANK_MOST_M3: f32 = 400_000.0;
/// The reservoir is followed this far (tiles) from the dam.
pub const REACH_TILES: i32 = 96;
/// Lowest rise (m) above the river worth a dam, and the step between levels.
const LEAST_RISE_M: f32 = 2.0;
const LEVEL_STEP_M: f32 = 0.5;
/// The outflow is led back to the river within this many tiles.
const TAIL_TILES: usize = 16;
/// Changes smaller than this (m) are not worth a dig order.
const LEAST_WORK_M: f32 = 0.25;

/// What the player asks for. `None` leaves the level to the plan.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamWish {
    /// Reservoir level (m) above the river bed at the dam.
    pub rise_m: Option<f32>,
}

/// Why the reservoir cannot stand higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolLimit {
    /// The dam itself is no taller.
    Dam,
    /// The land around is too low: the banks would take too much earth.
    Banks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamSiteProblem {
    /// The ground does not tell which way the river runs here.
    NoFall,
    /// The river is not on both sides of the dam, or runs on past its end.
    NotAcross,
    /// The land is too low to hold a reservoir.
    TooFlat,
    /// The river falls further here than the dam is tall.
    TooSteep,
}

/// A proposal for one dam.
#[derive(Clone, Debug, PartialEq)]
pub struct DamSitePlan {
    pub downstream: IVec2,
    /// Lowest ground (m) under the dam.
    pub bed_m: f32,
    /// Water level (m) of the river above the dam as it is now.
    pub river_m: f32,
    /// Reservoir level (m), and the highest one this place can hold.
    pub pool_m: f32,
    pub highest_pool_m: f32,
    pub limit: PoolLimit,
    /// Change of ground (m) of every tile that needs work: banks up, river bed down.
    pub works: Vec<(IVec2, f32)>,
    /// Land and river the reservoir covers, with its depth (m).
    pub flooded: Vec<(IVec2, f32)>,
}

impl DamSitePlan {
    /// Height (m) of the dam above the river bed.
    #[must_use]
    pub fn crest_m(&self) -> f32 {
        self.pool_m + FREEBOARD_M - self.bed_m
    }

    /// Earth (m3) to bring in and to dig out.
    #[must_use]
    pub fn earth_m3(&self) -> (f32, f32) {
        self.works.iter().fold((0.0, 0.0), |(up, down), (_, d)| {
            (up + d.max(0.0) * TILE_AREA_M2, down + (-d).max(0.0) * TILE_AREA_M2)
        })
    }

    /// Water (m3) in the full reservoir.
    #[must_use]
    pub fn volume_m3(&self) -> f64 {
        self.flooded.iter().map(|(_, d)| f64::from(*d) * f64::from(TILE_AREA_M2)).sum()
    }
}

/// Largest flow through a network, for the cheapest line that cuts it.
#[derive(Default)]
struct FlowNet {
    /// Edges in pairs: `e ^ 1` runs the other way.
    to: Vec<u32>,
    room: Vec<i32>,
    out: Vec<Vec<u32>>,
}

impl FlowNet {
    /// More than any cut worth having.
    const OPEN: i32 = i32::MAX / 4;

    fn node(&mut self) -> usize {
        self.out.push(Vec::new());
        self.out.len() - 1
    }

    fn edge(&mut self, a: usize, b: usize, room: i32) {
        for (from, to, room) in [(a, b, room), (b, a, 0)] {
            self.out[from].push(self.to.len() as u32);
            self.to.push(to as u32);
            self.room.push(room);
        }
    }

    /// Steps from `start` along edges with room left; `back` walks against them.
    fn steps(&self, start: usize, back: bool) -> Vec<u32> {
        let mut steps = vec![u32::MAX; self.out.len()];
        steps[start] = 0;
        let mut queue = VecDeque::from([start]);
        while let Some(a) = queue.pop_front() {
            for &e in &self.out[a] {
                let (b, along) = (self.to[e as usize] as usize, e ^ u32::from(back));
                if self.room[along as usize] > 0 && steps[b] == u32::MAX {
                    steps[b] = steps[a] + 1;
                    queue.push_back(b);
                }
            }
        }
        steps
    }

    /// Fill the network from `source` to `sink` (Dinic). `None` once more than `most` gets through.
    fn fill(&mut self, source: usize, sink: usize, most: i32) -> Option<i32> {
        let mut total = 0;
        loop {
            let steps = self.steps(source, false);
            if steps[sink] == u32::MAX {
                return Some(total);
            }
            let mut tried = vec![0usize; self.out.len()];
            let mut way: Vec<u32> = Vec::new();
            let mut at = source;
            loop {
                if at == sink {
                    let room = way.iter().map(|&e| self.room[e as usize]).min().unwrap_or(0);
                    for &e in &way {
                        self.room[e as usize] -= room;
                        self.room[(e ^ 1) as usize] += room;
                    }
                    total += room;
                    if total > most {
                        return None;
                    }
                    way.clear();
                    at = source;
                    continue;
                }
                let next = self.out[at][tried[at]..].iter().position(|&e| {
                    self.room[e as usize] > 0 && steps[self.to[e as usize] as usize] == steps[at] + 1
                });
                if let Some(skip) = next {
                    tried[at] += skip;
                    let e = self.out[at][tried[at]];
                    way.push(e);
                    at = self.to[e as usize] as usize;
                } else if let Some(e) = way.pop() {
                    at = self.to[(e ^ 1) as usize] as usize;
                    tried[at] += 1;
                } else {
                    break;
                }
            }
        }
    }
}

struct Site<'a, G: Fn(IVec2) -> Option<f32>, W: Fn(IVec2) -> Option<f32>> {
    ground: &'a G,
    water: &'a W,
    dam: HashSet<IVec2>,
    lo: IVec2,
    hi: IVec2,
    down: IVec2,
}

impl<G: Fn(IVec2) -> Option<f32>, W: Fn(IVec2) -> Option<f32>> Site<'_, G, W> {
    fn wet(&self, t: IVec2) -> bool {
        (self.water)(t).is_some()
    }

    /// Height (m) of the ground, or of the water that stands on it.
    fn surface(&self, t: IVec2) -> Option<f32> {
        (self.ground)(t).map(|m| (self.water)(t).map_or(m, |w| w.max(m)))
    }

    /// Water level (m) of the river right above the dam.
    fn river_level(&self) -> Option<f32> {
        self.face(-1).filter(|t| self.wet(*t)).filter_map(|t| self.surface(t)).min_by(f32::total_cmp)
    }

    /// The row of tiles right behind (`-1`) or below (`1`) the dam.
    fn face(&self, side: i32) -> impl Iterator<Item = IVec2> + '_ {
        let step = self.down * side;
        self.dam.iter().map(move |t| *t + step).filter(|t| !self.dam.contains(t))
    }

    /// A river runs into an end of the dam: the dam lies along it, or is too short.
    fn open_at_an_end(&self) -> bool {
        let along = IVec2::new(self.down.y, self.down.x);
        self.dam.iter().flat_map(|t| [*t + along, *t - along]).any(|t| !self.dam.contains(&t) && self.wet(t))
    }

    fn lowest(&self, tiles: impl Iterator<Item = IVec2>) -> Option<IVec2> {
        let mut at: Vec<(f32, IVec2)> = tiles.filter_map(|t| Some(((self.ground)(t)?, t))).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1.y, a.1.x).cmp(&(b.1.y, b.1.x))));
        at.first().map(|a| a.1)
    }

    fn far(&self, t: IVec2) -> bool {
        (self.lo - t).max(t - self.hi).max_element() > REACH_TILES
    }

    /// Every open tile below `level` that can be reached from `from`.
    fn spread(&self, from: impl Iterator<Item = IVec2>, level: f32, open: impl Fn(IVec2) -> bool) -> HashSet<IVec2> {
        let free = |t: &IVec2| {
            !self.dam.contains(t) && !self.far(*t) && open(*t) && self.surface(*t).is_some_and(|m| m < level)
        };
        let mut stack: Vec<IVec2> = from.filter(free).collect();
        let mut seen: HashSet<IVec2> = stack.iter().copied().collect();
        while let Some(t) = stack.pop() {
            for n in sides(t) {
                if !seen.contains(&n) && free(&n) {
                    seen.insert(n);
                    stack.push(n);
                }
            }
        }
        seen
    }

    /// The river above the dam that a reservoir at `level` covers. `None` when it runs on past the dam.
    fn river_above(&self, level: f32) -> Option<HashSet<IVec2>> {
        let river = self.spread(self.face(-1).filter(|t| self.wet(*t)), level, |t| self.wet(t));
        (!river.is_empty() && !self.face(1).any(|t| river.contains(&t))).then_some(river)
    }

    /// The cheapest banks (height change in m of each tile) that keep a reservoir at `level` from running off,
    /// no more than `most_m3` of them.
    fn banks(&self, level: f32, most_m3: f32) -> Option<Vec<(IVec2, f32)>> {
        /// Units of height in a metre.
        const FINE: f32 = 10.0;
        let river = self.river_above(level)?;
        let top = level + FREEBOARD_M;
        // Height a bank on this tile would need. Water that stands higher already lets nothing through.
        let need = |t: IVec2, m: f32| if self.wet(t) && self.surface(t) >= Some(level) { 0.0 } else { top - m };
        let mut net = FlowNet::default();
        let (source, sink) = (net.node(), net.node());
        let mut nodes: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        let mut order: Vec<IVec2> = river.iter().copied().collect();
        order.sort_by_key(|t| (t.y, t.x));
        for t in &order {
            nodes.insert((t.y, t.x), source);
        }
        let mut queue = VecDeque::from(order);
        while let Some(t) = queue.pop_front() {
            // Water leaves a tile at its second node; the way between the two is what a bank closes.
            let here = nodes[&(t.y, t.x)];
            let leave = if here == source { source } else { here + 1 };
            for n in sides(t).filter(|n| !self.dam.contains(n)) {
                let known = nodes.get(&(n.y, n.x)).copied();
                if known == Some(source) {
                    continue;
                }
                let height = (self.ground)(n).filter(|_| !self.far(n));
                let Some(m) = height else {
                    // Beyond the map, or too far to follow: gone.
                    net.edge(leave, sink, FlowNet::OPEN);
                    continue;
                };
                let raise = need(n, m);
                if raise <= 0.0 {
                    continue;
                }
                // Other water is no place for a bank: it carries off what reaches it.
                if self.wet(n) {
                    net.edge(leave, sink, FlowNet::OPEN);
                    continue;
                }
                let into = known.unwrap_or_else(|| {
                    let (a, b) = (net.node(), net.node());
                    net.edge(a, b, (raise * FINE).ceil() as i32);
                    nodes.insert((n.y, n.x), a);
                    queue.push_back(n);
                    a
                });
                net.edge(leave, into, FlowNet::OPEN);
            }
        }
        net.fill(source, sink, (most_m3 / TILE_AREA_M2 * FINE) as i32)?;
        // Of all equally cheap lines the outermost one: the largest reservoir.
        let runs_off = net.steps(sink, true);
        let closed = |node: usize| runs_off[node] == u32::MAX && runs_off[node + 1] != u32::MAX;
        Some(
            nodes
                .iter()
                .filter(|(_, node)| **node != source && closed(**node))
                .filter_map(|((y, x), _)| {
                    let t = IVec2::new(*x, *y);
                    (self.ground)(t).map(|m| (t, top - m))
                })
                .collect(),
        )
    }

    /// Everything a reservoir at `level` covers, with its depth (m).
    fn pool(&self, level: f32, banks: &[(IVec2, f32)]) -> Vec<(IVec2, f32)> {
        let raised: HashSet<IVec2> = banks.iter().map(|b| b.0).collect();
        let river = self.river_above(level).unwrap_or_default();
        let mut out: Vec<(IVec2, f32)> = self
            .spread(river.into_iter(), level, |t| !raised.contains(&t))
            .into_iter()
            .filter_map(|t| (self.ground)(t).map(|m| (t, level - m)))
            .collect();
        out.sort_by_key(|(t, _)| (t.y, t.x));
        out
    }

    /// Dig the way from the dam's foot down to the first ground as low as its bed: water let out must drain.
    fn tail_works(&self, bed: f32) -> Vec<(IVec2, f32)> {
        let Some(foot) = self.lowest(self.face(1)) else { return Vec::new() };
        let key = |cut: f32| (cut * 100.0).round() as i64;
        let cut = |t: IVec2| (self.ground)(t).map(|m| (m - bed).max(0.0));
        let Some(first) = cut(foot) else { return Vec::new() };
        // The way that takes the least digging.
        let mut best: HashMap<IVec2, (i64, IVec2, usize)> = HashMap::from([(foot, (key(first), foot, 0))]);
        let mut heap = BinaryHeap::from([(Reverse(key(first)), foot.x, foot.y)]);
        while let Some((Reverse(cost), x, y)) = heap.pop() {
            let t = IVec2::new(x, y);
            let (known, _, steps) = best[&t];
            if cost > known {
                continue;
            }
            // Arrived: ground below the bed, or far enough down the river.
            if cut(t) == Some(0.0) && steps > 0 {
                let mut out = Vec::new();
                let mut at = t;
                while at != foot {
                    at = best[&at].1;
                    out.extend(cut(at).filter(|c| *c >= LEAST_WORK_M).map(|c| (at, -c)));
                }
                return out;
            }
            if steps >= TAIL_TILES {
                continue;
            }
            for next in sides(t) {
                // Not back past the dam.
                let ahead = self.face(1).any(|f| (next - f).dot(self.down) >= 0);
                let Some(more) = cut(next).filter(|_| ahead && !self.dam.contains(&next)) else { continue };
                let total = cost + key(more) + 1;
                if best.get(&next).is_none_or(|b| total < b.0) {
                    best.insert(next, (total, t, steps + 1));
                    heap.push((Reverse(total), next.x, next.y));
                }
            }
        }
        Vec::new()
    }
}

fn sides(t: IVec2) -> impl Iterator<Item = IVec2> {
    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y].into_iter().map(move |d| t + d)
}

/// Plan a dam on `tiles` that can be `tallest_m` high at most. `ground(tile)` = height (m), `None` off the map;
/// `water(tile)` = level (m) of the river, lake or sea there, also where a river runs
/// shallow or dry for now; `None` on land.
pub fn plan_dam_site(
    tiles: &[IVec2],
    tallest_m: f32,
    wish: DamWish,
    ground: impl Fn(IVec2) -> Option<f32>,
    water: impl Fn(IVec2) -> Option<f32>,
) -> Result<DamSitePlan, DamSiteProblem> {
    // The floor of a deep lake says nothing about the way the river runs: its level does.
    let surface = |t: IVec2| ground(t).map(|m| water(t).map_or(m, |w| w.max(m)));
    let down = downstream_by_ground(tiles, surface).ok_or(DamSiteProblem::NoFall)?;
    let first = tiles[0];
    let (lo, hi) = tiles.iter().fold((first, first), |(lo, hi), t| (lo.min(*t), hi.max(*t)));
    let site = Site { ground: &ground, water: &water, dam: tiles.iter().copied().collect(), lo, hi, down };
    let bed_m = tiles.iter().filter_map(|t| ground(*t)).fold(f32::INFINITY, f32::min);
    let river_m = site.river_level().ok_or(DamSiteProblem::NotAcross)?;
    let level = |step: i32| river_m + LEAST_RISE_M + step as f32 * LEVEL_STEP_M;
    let top = ((bed_m + tallest_m - FREEBOARD_M - level(0)) / LEVEL_STEP_M).floor() as i32;
    if top < 0 {
        return Err(DamSiteProblem::TooSteep);
    }
    if site.open_at_an_end() || site.river_above(level(0)).is_none() {
        return Err(DamSiteProblem::NotAcross);
    }
    // The highest step whose banks take no more earth than this: higher water always takes more.
    let highest = |most_m3: f32, top: i32| {
        let (mut good, mut bad) = (-1, top + 1);
        while bad - good > 1 {
            let step = (good + bad) / 2;
            if site.banks(level(step), most_m3).is_some() {
                good = step;
            } else {
                bad = step;
            }
        }
        good
    };
    let most = highest(BANK_MOST_M3, top);
    if most < 0 {
        return Err(DamSiteProblem::TooFlat);
    }
    let pool_m = match wish.rise_m {
        Some(rise) => (bed_m + rise).clamp(level(0), level(most)),
        None => {
            let useful = ((PROPOSED_RISE_M - LEAST_RISE_M) / LEVEL_STEP_M) as i32;
            level(highest(BANK_BUDGET_M3, most.min(useful)).max(highest(BANK_SMALL_M3, most)).max(0))
        }
    };
    let banks = site.banks(pool_m, BANK_MOST_M3).ok_or(DamSiteProblem::TooFlat)?;
    let flooded = site.pool(pool_m, &banks);
    let mut works: Vec<(IVec2, f32)> = banks.into_iter().filter(|b| b.1 >= LEAST_WORK_M).collect();
    works.extend(site.tail_works(bed_m));
    works.sort_by_key(|(t, _)| (t.y, t.x));
    let limit = if most == top { PoolLimit::Dam } else { PoolLimit::Banks };
    Ok(DamSitePlan { downstream: down, bed_m, river_m, pool_m, highest_pool_m: level(most), limit, works, flooded })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: i32 = 120;

    /// A valley that falls 0.4 m per tile toward low y. `side_m(d)` = height of the ground `d` tiles from
    /// the river, `turned` runs it along x instead.
    fn valley(side_m: impl Fn(i32) -> f32, turned: bool) -> impl Fn(IVec2) -> Option<f32> {
        move |t| {
            let inside = t.min_element() >= 0 && t.max_element() < SIDE;
            let (across, along) = if turned { (t.y, t.x) } else { (t.x, t.y) };
            inside.then(|| 100.0 + along as f32 * 0.4 + side_m((across - 60).abs()))
        }
    }

    /// A river 1 m deep along the middle of [`valley`].
    fn river(turned: bool) -> impl Fn(IVec2) -> Option<f32> {
        move |t| {
            let (across, along) = if turned { (t.y, t.x) } else { (t.x, t.y) };
            (across == 60 && (0..SIDE).contains(&along)).then(|| 101.0 + along as f32 * 0.4)
        }
    }

    fn dam(at: i32, turned: bool) -> Vec<IVec2> {
        (0..2)
            .flat_map(|d| (54..66).map(move |a| if turned { IVec2::new(at + d, a) } else { IVec2::new(a, at + d) }))
            .collect()
    }

    fn steep(d: i32) -> f32 {
        d as f32 * 3.0
    }

    fn ask(rise: f32) -> DamWish {
        DamWish { rise_m: Some(rise) }
    }

    /// Water at the planned level, poured in above the dam, covers what the plan says and gets no further.
    fn assert_holds(
        plan: &DamSitePlan,
        tiles: &[IVec2],
        ground: impl Fn(IVec2) -> Option<f32>,
        water: impl Fn(IVec2) -> Option<f32>,
    ) {
        let works: HashMap<IVec2, f32> = plan.works.iter().copied().collect();
        let mut stack = vec![plan.flooded[0].0];
        let mut seen: HashSet<IVec2> = stack.iter().copied().collect();
        while let Some(t) = stack.pop() {
            for n in sides(t).filter(|n| !tiles.contains(n)) {
                let m = ground(n).expect("ran off the map") + works.get(&n).copied().unwrap_or(0.0);
                let m = water(n).map_or(m, |w| w.max(m));
                if m < plan.pool_m && seen.insert(n) {
                    stack.push(n);
                }
            }
        }
        assert_eq!(seen, plan.flooded.iter().map(|f| f.0).collect::<HashSet<_>>());
    }

    #[test]
    fn a_steep_valley_holds_water_anywhere_along_it_whichever_way_it_runs() {
        for turned in [false, true] {
            for at in (20..80).step_by(7) {
                let tiles = dam(at, turned);
                let plan = plan_dam_site(&tiles, 20.0, DamWish::default(), valley(steep, turned), river(turned)).unwrap();
                assert_eq!(plan.downstream, if turned { IVec2::NEG_X } else { IVec2::NEG_Y });
                assert!(plan.pool_m - plan.river_m >= PROPOSED_RISE_M, "at {at}: {plan:?}");
                assert_holds(&plan, &tiles, valley(steep, turned), river(turned));
            }
        }
    }

    #[test]
    fn low_banks_are_raised_and_a_higher_wish_takes_more_earth() {
        let low = |d: i32| (d as f32 * 0.8).min(8.0);
        let tiles = dam(40, false);
        let plan = |rise: f32| plan_dam_site(&tiles, 45.0, ask(rise), valley(low, false), river(false)).unwrap();
        let (a, b) = (plan(5.0), plan(9.0));
        assert!((a.pool_m - a.bed_m - 5.0).abs() < 0.01 && (b.pool_m - b.bed_m - 9.0).abs() < 0.01);
        assert!(b.earth_m3().0 > a.earth_m3().0 && b.flooded.len() > a.flooded.len());
        assert_holds(&a, &tiles, valley(low, false), river(false));
        assert_holds(&b, &tiles, valley(low, false), river(false));
    }

    #[test]
    fn a_gap_in_the_hills_is_closed_where_it_is_narrow() {
        let hills = valley(|d| (d as f32 * 3.0).min(60.0), false);
        // A pass three tiles wide leads out of the reservoir to the side.
        let ground = |t: IVec2| hills(t).map(|m| if t.x > 60 && (60..63).contains(&t.y) { m.min(130.0) } else { m });
        let tiles = dam(40, false);
        let plan = plan_dam_site(&tiles, 45.0, ask(18.0), ground, river(false)).unwrap();
        assert!((plan.pool_m - plan.bed_m - 18.0).abs() < 0.01, "{plan:?}");
        let in_gap = plan.works.iter().filter(|w| w.1 > 0.0 && (59..64).contains(&w.0.y)).count();
        assert!((3..=5).contains(&in_gap), "{:?}", plan.works);
        assert_holds(&plan, &tiles, ground, river(false));
    }

    #[test]
    fn a_dam_never_stands_taller_than_its_kind() {
        let plan = plan_dam_site(&dam(40, false), 8.0, ask(99.0), valley(steep, false), river(false)).unwrap();
        assert!(plan.crest_m() <= 8.01 && plan.limit == PoolLimit::Dam);
    }

    #[test]
    fn a_sill_below_the_dam_is_dug_out() {
        let bare = valley(steep, false);
        // Rubble 3 m high lies across the river right below the dam.
        let ground = |t: IVec2| Some(bare(t)? + if (36..39).contains(&t.y) { 3.0 } else { 0.0 });
        let plan = plan_dam_site(&dam(40, false), 20.0, DamWish::default(), ground, river(false)).unwrap();
        let dug: Vec<_> = plan.works.iter().filter(|w| w.1 < 0.0).collect();
        assert_eq!(dug.len(), 3, "{dug:?}");
        assert!(dug.iter().all(|(t, d)| t.x == 60 && ground(*t).unwrap() + d <= plan.bed_m + 0.01));
    }

    /// A torrent that drops 2 m a tile stands far above the dam's foot: that is no reason to refuse.
    #[test]
    fn a_steep_river_can_be_dammed() {
        let steeper = |t: IVec2| valley(steep, false)(t).map(|m| m + t.y as f32 * 1.6);
        let water = |t: IVec2| river(false)(t).map(|m| m + t.y as f32 * 1.6);
        let tiles = dam(40, false);
        let plan = plan_dam_site(&tiles, 45.0, DamWish::default(), steeper, water).unwrap();
        assert!(plan.pool_m - plan.river_m >= PROPOSED_RISE_M, "{plan:?}");
        assert_holds(&plan, &tiles, steeper, water);
        assert_eq!(plan_dam_site(&tiles, 5.0, DamWish::default(), steeper, water), Err(DamSiteProblem::TooSteep));
    }

    /// The river leaves a lake whose floor lies far below the river's own bed.
    #[test]
    fn a_deep_lake_above_the_dam_does_not_turn_it_round() {
        let lake = |t: IVec2| (46..70).contains(&t.y) && (t.x - 60).abs() < 10;
        let ground = |t: IVec2| valley(steep, false)(t).map(|m| if lake(t) { 50.0 } else { m });
        let water = |t: IVec2| if lake(t) { Some(119.5) } else { river(false)(t) };
        let plan = plan_dam_site(&dam(40, false), 45.0, DamWish::default(), ground, water).unwrap();
        assert_eq!(plan.downstream, IVec2::NEG_Y);
    }

    /// The river turns and leaves the valley through the end of the dam.
    #[test]
    fn a_dam_that_lies_along_the_river_is_refused() {
        let ground = valley(steep, false);
        let bend = |t: IVec2| {
            let on = (t.x == 60 && t.y >= 41) || (t.y == 41 && t.x >= 60);
            ground(t).filter(|_| on).map(|m| m + 1.0)
        };
        let plan = plan_dam_site(&dam(40, false), 45.0, DamWish::default(), &ground, bend);
        assert_eq!(plan, Err(DamSiteProblem::NotAcross));
    }

    #[test]
    fn a_dam_beside_the_river_is_refused() {
        let aside: Vec<IVec2> = dam(40, false).iter().map(|t| *t + IVec2::X * 20).collect();
        let plan = plan_dam_site(&aside, 45.0, DamWish::default(), valley(steep, false), river(false));
        assert_eq!(plan, Err(DamSiteProblem::NotAcross));
    }
}
