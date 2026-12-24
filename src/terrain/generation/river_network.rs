//! Turns the hydrology's separate trunks into river systems.
//!
//! A flow solve on smooth ground gives every small coastal basin a river of its own: many short ones side
//! by side, each beginning in the middle of a slope. Here every trunk grows up its own valley into the
//! hills, with its side branches, and a river that passes near a larger one flows into it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use bevy::prelude::Vec2;

use super::hydrology::{HydrologyResult, NO_FLOW};
use super::water_class::{WaterClass, WorldWaterGrid};

/// A river is followed uphill until it drains less than this share of what makes a trunk.
const HEAD_SHARE: f32 = 0.1;
/// A side branch counts from this share on.
const BRANCH_SHARE: f32 = 0.35;
/// Uphill growth stops where the ground gets steeper than a stream bed (m per tile), with some slack (m).
const HEAD_RISE_M: f32 = 1.0;
const HEAD_SLACK_M: f32 = 8.0;
/// Longest way (tiles, more where it climbs) a river is led across land to reach a larger one.
const JOIN_COST: f32 = 80.0;
/// Highest ground (m above the river) such a way may cut through.
const JOIN_CUT_M: f32 = 15.0;
/// A way that falls less than this (m per tile) costs more, so it meets the larger river downstream.
const JOIN_FALL_M: f32 = 0.2;
/// The larger river runs on at least this far (tiles) below the junction.
const JOIN_ABOVE_MOUTH: usize = 15;
/// A river has at least this many tiles of its own.
const JOIN_BELOW_HEAD: usize = 12;
/// Tiles ahead that give a river's direction.
const AHEAD: usize = 8;

/// River centrelines and the flow that runs through them.
pub(super) struct RiverNet {
    w: usize,
    pub(super) centre: Vec<bool>,
    pub(super) downstream: Vec<u32>,
    /// Land drained through each tile (tiles).
    pub(super) flow: Vec<f32>,
    /// Least flow of a trunk, before it was grown.
    pub(super) trunk_flow: f32,
}

impl RiverNet {
    pub(super) fn new(w: usize, centre: Vec<bool>, hydro: &HydrologyResult) -> Self {
        let n = centre.len();
        let flow: Vec<f32> =
            (0..n).map(|i| hydro.accumulation.get(i).copied().unwrap_or(1.0).max(1.0)).collect();
        // A lake's outlet may be a trickle, so only the solver's own river tiles count.
        let trunk = |i: &usize| hydro.river_mask.get(*i).copied().unwrap_or(false);
        let trunk_flow = (0..n).filter(trunk).map(|i| flow[i]).fold(f32::INFINITY, f32::min);
        Self { w, centre, downstream: hydro.downstream.clone(), flow, trunk_flow }
    }

    fn down(&self, i: usize) -> Option<usize> {
        (self.downstream[i] != NO_FLOW).then(|| self.downstream[i] as usize)
    }

    fn at(&self, i: usize) -> Vec2 {
        Vec2::new((i % self.w) as f32, (i / self.w) as f32)
    }

    /// The eight tiles around `i`.
    fn around(&self, i: usize) -> impl Iterator<Item = usize> {
        let (w, h) = (self.w as i32, (self.centre.len() / self.w) as i32);
        let (x, y) = (i as i32 % w, i as i32 / w);
        (-1..=1)
            .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
            .filter(|d| *d != (0, 0))
            .map(move |(dx, dy)| (x + dx, y + dy))
            .filter(move |&(x, y)| x >= 0 && y >= 0 && x < w && y < h)
            .map(move |(x, y)| (y * w + x) as usize)
    }

    /// Tiles that drain straight into `i`, the largest flow first.
    fn feeders(&self, i: usize) -> Vec<usize> {
        let mut f: Vec<usize> =
            self.around(i).filter(|&j| self.downstream[j] == i as u32).collect();
        f.sort_by(|&a, &b| self.flow[b].total_cmp(&self.flow[a]).then(a.cmp(&b)));
        f
    }

    /// The river from `i` on, as long as it is one.
    fn course(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(i), |&j| self.down(j).filter(|&d| self.centre[d]))
    }

    /// Which way the river runs at `i`.
    fn heading(&self, i: usize) -> Vec2 {
        self.course(i).take(AHEAD + 1).last().map_or(Vec2::ZERO, |j| self.at(j) - self.at(i))
    }

    /// Follow every river up its valley, with the side branches that carry enough water.
    pub(super) fn grow_upstream(&mut self, grid: &mut WorldWaterGrid, ground_m: &[f32]) {
        // Each open end with the height a stream bed could have reached there.
        let mut open: Vec<(usize, f32)> =
            (0..self.centre.len()).filter(|&i| self.centre[i]).map(|i| (i, ground_m[i])).collect();
        while let Some((i, reach_m)) = open.pop() {
            for (k, j) in self.feeders(i).into_iter().enumerate() {
                let share = if k == 0 { HEAD_SHARE } else { BRANCH_SHARE };
                let reach_m = reach_m + HEAD_RISE_M;
                if self.centre[j]
                    || grid.classes[j].is_standing()
                    || self.flow[j] < share * self.trunk_flow
                    || ground_m[j] > reach_m + HEAD_SLACK_M
                {
                    continue;
                }
                self.centre[j] = true;
                grid.classes[j] = WaterClass::River;
                open.push((j, reach_m));
            }
        }
    }

    /// Lead every river that passes near a larger one into it, above the larger one's mouth.
    pub(super) fn join_neighbours(&mut self, grid: &mut WorldWaterGrid, ground_m: &[f32]) {
        let mut systems: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut end_of: HashMap<usize, usize> = HashMap::new();
        for i in (0..self.centre.len()).filter(|&i| self.centre[i]) {
            let mut way = Vec::new();
            let mut end = i;
            for j in self.course(i) {
                if let Some(&known) = end_of.get(&j) {
                    end = known;
                    break;
                }
                way.push(j);
                end = j;
            }
            end_of.extend(way.into_iter().map(|j| (j, end)));
            systems.entry(end).or_default().push(i);
        }
        let mut systems: Vec<(usize, Vec<usize>)> = systems.into_iter().collect();
        systems.sort_by(|a, b| self.flow[b.0].total_cmp(&self.flow[a.0]).then(a.0.cmp(&b.0)));
        // Rivers whose course is settled.
        let mut settled = vec![false; self.centre.len()];
        for (end, tiles) in systems {
            if let Some(way) = self.way_to_larger(end, &settled, grid, ground_m) {
                for &i in &way[1..way.len() - 1] {
                    settled[i] = true;
                    grid.classes[i] = WaterClass::River;
                }
                self.lead_along(&way);
            }
            for i in tiles {
                settled[i] = self.centre[i];
            }
        }
    }

    /// Main course of the river that ends at `end`, from its head down.
    fn stem(&self, end: usize) -> Vec<usize> {
        let up = |&i: &usize| self.feeders(i).into_iter().find(|&j| self.centre[j]);
        let mut stem: Vec<usize> = std::iter::successors(Some(end), up).collect();
        stem.reverse();
        stem
    }

    /// The easiest way from the river that ends at `end` to a settled one: first a tile of its main
    /// course, last a tile of the other river.
    fn way_to_larger(
        &self,
        end: usize,
        settled: &[bool],
        grid: &WorldWaterGrid,
        ground_m: &[f32],
    ) -> Option<Vec<usize>> {
        let stem = self.stem(end);
        let own: HashMap<usize, usize> = stem.iter().enumerate().map(|(k, &i)| (i, k)).collect();
        let r = JOIN_COST as usize;
        let h = self.centre.len() / self.w;
        let (xs, ys) = (stem.iter().map(|i| i % self.w), stem.iter().map(|i| i / self.w));
        let (x0, x1) = (xs.clone().min()?.saturating_sub(r), (xs.max()? + r).min(self.w - 1));
        let (y0, y1) = (ys.clone().min()?.saturating_sub(r), (ys.max()? + r).min(h - 1));

        // Search outwards from the settled rivers. Costs are in hundredths of a tile.
        let mut best: HashMap<usize, (u32, usize)> = HashMap::new();
        let mut heap = BinaryHeap::new();
        for i in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| y * self.w + x)) {
            if settled[i] && self.course(i).nth(JOIN_ABOVE_MOUTH).is_some() {
                best.insert(i, (0, i));
                heap.push(Reverse((0u32, i)));
            }
        }
        while let Some(Reverse((cost, i))) = heap.pop() {
            if best.get(&i).is_none_or(|b| b.0 < cost) {
                continue;
            }
            if let Some(&k) = own.get(&i) {
                let next = |&j: &usize| best.get(&j).map(|b| b.1).filter(|&n| n != j);
                let way: Vec<usize> = std::iter::successors(Some(i), next).collect();
                if k >= JOIN_BELOW_HEAD && self.runs_well(&way, ground_m) {
                    return Some(way);
                }
                continue;
            }
            for j in self.around(i) {
                let (x, y) = (j % self.w, j / self.w);
                let blocked = grid.classes[j].is_standing()
                    || (self.centre[j] && !own.contains_key(&j))
                    || x < x0 || x > x1 || y < y0 || y > y1;
                if blocked {
                    continue;
                }
                // The water will run from `j` to `i`.
                let fall = ground_m[j] - ground_m[i];
                let uphill = (JOIN_FALL_M - fall).max(0.0);
                let extra = (uphill / JOIN_FALL_M).min(1.0) + uphill * 0.3 + (fall - HEAD_RISE_M).max(0.0) * 0.3;
                let next = cost + ((self.at(i).distance(self.at(j)) + extra) * 100.0) as u32;
                if next as f32 <= JOIN_COST * 100.0 && best.get(&j).is_none_or(|b| next < b.0) {
                    best.insert(j, (next, i));
                    heap.push(Reverse((next, j)));
                }
            }
        }
        None
    }

    /// A natural junction: downhill, through no high ground, and both rivers keep their direction.
    fn runs_well(&self, way: &[usize], ground_m: &[f32]) -> bool {
        let (from, to) = (way[0], way[way.len() - 1]);
        let across = self.at(to) - self.at(from);
        way.len() > 2
            && ground_m[to] + 1.0 <= ground_m[from]
            && way.iter().all(|&i| ground_m[i] <= ground_m[from] + JOIN_CUT_M)
            && across.dot(self.heading(from)) >= 0.0
            && across.dot(self.heading(to)) >= 0.0
            && std::iter::successors(Some(to), |&i| self.down(i)).all(|i| !way[..way.len() - 1].contains(&i))
    }

    /// Turn the river at the first tile of `way` along it. Its old course below falls dry as far as
    /// the next river that still feeds it.
    fn lead_along(&mut self, way: &[usize]) {
        let moved = self.flow[way[0]];
        let (mut above, mut falls_dry) = (way[0], true);
        while let Some(i) = self.down(above) {
            self.flow[i] = (self.flow[i] - moved).max(1.0);
            falls_dry &= self.centre[i]
                && !self.feeders(i).into_iter().any(|j| j != above && self.centre[j]);
            if falls_dry {
                self.centre[i] = false;
            }
            above = i;
        }
        for pair in way.windows(2) {
            self.downstream[pair[0]] = pair[1] as u32;
            self.centre[pair[0]] = true;
        }
        let mut at = Some(way[1]);
        while let Some(i) = at {
            self.flow[i] += moved;
            at = self.down(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 80;

    /// Two rivers run south 20 tiles apart, the one at x = 40 larger, over ground that falls south.
    fn two_rivers(gap_ground_m: f32) -> (RiverNet, WorldWaterGrid, Vec<f32>) {
        let n = W * W;
        let (small, large) = (20usize, 40usize);
        let mut centre = vec![false; n];
        let mut hydro = HydrologyResult {
            downstream: (0..n).map(|i| if i + W < n { (i + W) as u32 } else { NO_FLOW }).collect(),
            accumulation: (0..n).map(|i| (i / W + 1) as f32).collect(),
            ..HydrologyResult::default()
        };
        for y in 10..W {
            for (x, more) in [(small, 100.0), (large, 200.0)] {
                centre[y * W + x] = true;
                hydro.accumulation[y * W + x] += more;
            }
        }
        hydro.river_mask.clone_from(&centre);
        let ground = (0..n)
            .map(|i| 300.0 - (i / W) as f32 * 0.5 + if (25..35).contains(&(i % W)) { gap_ground_m } else { 0.0 })
            .collect();
        let classes = centre.iter().map(|c| if *c { WaterClass::River } else { WaterClass::Dry });
        let grid = WorldWaterGrid { width: 80, height: 80, classes: classes.collect(), stamp: 1 };
        (RiverNet::new(W, centre, &hydro), grid, ground)
    }

    fn mouths(net: &RiverNet) -> usize {
        (W * (W - 1)..W * W).filter(|&i| net.centre[i]).count()
    }

    #[test]
    fn a_river_near_a_larger_one_flows_into_it() {
        let (mut net, mut grid, ground) = two_rivers(0.0);
        let before = net.flow[W * W - W + 40];
        net.join_neighbours(&mut grid, &ground);
        assert_eq!(mouths(&net), 1);
        let head = 10 * W + 20;
        assert_eq!(net.course(head).last(), Some(W * W - W + 40), "it runs on to the larger one's mouth");
        assert!(net.flow[W * W - W + 40] > before + 100.0, "the larger river carries both");
    }

    #[test]
    fn rivers_with_a_hill_between_them_stay_apart() {
        let (mut net, mut grid, ground) = two_rivers(40.0);
        net.join_neighbours(&mut grid, &ground);
        assert_eq!(mouths(&net), 2);
    }

    #[test]
    fn a_river_grows_up_its_valley_to_where_little_water_is_left() {
        let (mut net, mut grid, ground) = two_rivers(0.0);
        net.trunk_flow = 50.0;
        net.grow_upstream(&mut grid, &ground);
        // Tiles above row 10 drain 1..10 tiles; a tenth of a trunk is 5.
        assert!(net.centre[4 * W + 20] && !net.centre[3 * W + 20]);
    }
}
