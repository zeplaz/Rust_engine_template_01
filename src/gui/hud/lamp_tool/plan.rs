//! What a stroke of the lamp tool does, worked out without touching the game: the road under the
//! pointer, the way along the roads between two points, the changes to send, and which lamps come,
//! go or change.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use bevy::prelude::*;

use crate::infrastructure::road_lamps::{tier_takes_lamps, HandLamp, StreetLampStroke, SAME_SPOT_TILES};
use crate::render::pixel_world::power_lights::lamp_places::{lamp_foot, LampSpot};
use crate::render::pixel_world::street_lamps::StreetLampCorridor;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Longest way a drag follows (tiles).
const ROUTE_MAX_TILES: f32 = 128.0;
/// Two lamps of a pair stand this far apart along the road (tiles), so each can be taken by itself.
const PAIR_STEP_TILES: f32 = 0.01;

/// A place on a road the pointer is at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aim {
    pub edge: u64,
    /// On the middle of the road (tile XY), to the metre along it.
    pub at: Vec2,
    /// The pointer is right of the road as it was laid.
    pub right: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LampMode {
    #[default]
    Add,
    Remove,
    Move,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sides {
    /// The side the drag began on.
    #[default]
    One,
    Both,
    InTurn,
}

/// A piece of a way along the roads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Leg {
    /// Its road, in the corridor rows.
    pub row: usize,
    pub from: Vec2,
    pub to: Vec2,
    /// Against the way the road was laid.
    pub back: bool,
}

fn nearest_on(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0)
}

fn stands(row: &StreetLampCorridor) -> bool {
    tier_takes_lamps(row.seg.tier) && !row.washed_out && !row.seg.fallen
}

/// The road at `p`, within `reach` tiles of its edge.
pub(crate) fn aim_at(rows: &[StreetLampCorridor], p: Vec2, reach: f32) -> Option<Aim> {
    let (row, on) = rows
        .iter()
        .filter(|r| stands(r))
        .map(|r| (r, nearest_on(r.seg.a, r.seg.b, p)))
        .filter(|(r, on)| on.distance(p) <= r.seg.half_width + reach)
        .min_by(|x, y| x.1.distance(p).total_cmp(&y.1.distance(p)))?;
    let along = row.seg.b - row.seg.a;
    let length = along.length();
    let s = ((on.distance(row.seg.a) * TILE_METRES_GAMEPLAY).round() / TILE_METRES_GAMEPLAY).min(length);
    Some(Aim {
        edge: row.edge,
        at: row.seg.a + along.normalize_or_zero() * s,
        right: along.perp().dot(p - on) < 0.0,
    })
}

/// The drawn piece of its road an aim lies on.
fn row_of(rows: &[StreetLampCorridor], aim: &Aim) -> Option<usize> {
    let off = |r: &StreetLampCorridor| nearest_on(r.seg.a, r.seg.b, aim.at).distance(aim.at);
    (0..rows.len()).filter(|i| rows[*i].edge == aim.edge && off(&rows[*i]) < 0.1).min_by(|a, b| off(&rows[*a]).total_cmp(&off(&rows[*b])))
}

fn leg(rows: &[StreetLampCorridor], row: usize, from: Vec2, to: Vec2) -> Leg {
    let seg = &rows[row].seg;
    Leg { row, from, to, back: (to - from).dot(seg.b - seg.a) < 0.0 }
}

/// The shortest way along the roads between two places; empty when no road joins them.
pub(crate) fn route(rows: &[StreetLampCorridor], from: &Aim, to: &Aim) -> Vec<Leg> {
    let (Some(first), Some(last)) = (row_of(rows, from), row_of(rows, to)) else {
        return Vec::new();
    };
    if first == last {
        return vec![leg(rows, first, from.at, to.at)];
    }
    let node = |p: Vec2| (p * 64.0).round().as_ivec2();
    // Whole numbers, so that the queue has an order.
    let cost = |a: Vec2, b: Vec2| (a.distance(b) * 1024.0).round() as u32;
    let mut roads: HashMap<IVec2, Vec<(usize, Vec2)>> = HashMap::new();
    for (i, row) in rows.iter().enumerate().filter(|(_, r)| stands(r)) {
        roads.entry(node(row.seg.a)).or_default().push((i, row.seg.b));
        roads.entry(node(row.seg.b)).or_default().push((i, row.seg.a));
    }
    let limit = (ROUTE_MAX_TILES * 1024.0) as u32;
    let mut best: HashMap<IVec2, u32> = HashMap::new();
    // By the node reached: the road that led there, where that road was entered, and its own end.
    let mut came: HashMap<IVec2, (usize, Option<IVec2>, Vec2)> = HashMap::new();
    let mut open = BinaryHeap::new();
    for end in [rows[first].seg.a, rows[first].seg.b] {
        let c = cost(from.at, end);
        if best.get(&node(end)).is_none_or(|b| c < *b) {
            best.insert(node(end), c);
            came.insert(node(end), (first, None, end));
            open.push(Reverse((c, node(end).to_array())));
        }
    }
    while let Some(Reverse((c, at))) = open.pop() {
        let at = IVec2::from_array(at);
        if c > limit || best.get(&at).is_some_and(|b| c > *b) {
            continue;
        }
        let here = came[&at].2;
        for &(row, end) in roads.get(&at).into_iter().flatten() {
            let next = c + cost(here, end);
            if best.get(&node(end)).is_none_or(|b| next < *b) {
                best.insert(node(end), next);
                came.insert(node(end), (row, Some(at), end));
                open.push(Reverse((next, node(end).to_array())));
            }
        }
    }
    let goal = [rows[last].seg.a, rows[last].seg.b]
        .into_iter()
        .filter_map(|end| best.get(&node(end)).map(|c| (c + cost(end, to.at), node(end))))
        .filter(|(c, _)| *c <= limit)
        .min_by_key(|(c, n)| (*c, n.to_array()));
    let Some((_, mut at)) = goal else {
        return Vec::new();
    };
    let mut legs = vec![leg(rows, last, came[&at].2, to.at)];
    while let Some(&(row, before, end)) = came.get(&at) {
        let start = before.map_or(from.at, |b| came[&b].2);
        legs.push(leg(rows, row, start, end));
        let Some(before) = before else { break };
        at = before;
    }
    legs.reverse();
    legs.retain(|l| l.from.distance(l.to) > 1e-3);
    legs
}

/// Places every `gap` tiles along a way from its start, with the leg each lies on.
fn stations(legs: &[Leg], gap: f32) -> Vec<(Vec2, Leg)> {
    let mut out = Vec::new();
    let (mut start, mut next) = (0.0, 0.0);
    for l in legs {
        let length = l.from.distance(l.to);
        while next <= start + length + 1e-3 {
            out.push((l.from.lerp(l.to, ((next - start) / length.max(1e-6)).clamp(0.0, 1.0)), *l));
            next += gap.max(0.1);
        }
        start += length;
    }
    out
}

/// The lamp at `at` on `row` stands along this way.
fn on_way(legs: &[Leg], row: usize, at: Vec2) -> bool {
    legs.iter().any(|l| l.row == row && nearest_on(l.from, l.to, at).distance(at) < 0.02)
}

/// Everything the tool reads.
pub(crate) struct Scene<'a> {
    pub rows: &'a [StreetLampCorridor],
    pub now: &'a [LampSpot],
}

impl Scene<'_> {
    /// The lamps of one station. On a leg walked backwards, right of the way is left of the road.
    fn lamps_at(&self, at: Vec2, l: &Leg, right_of_way: bool, sides: Sides, n: usize) -> Vec<HandLamp> {
        let lamp = |at: Vec2, right_of_way: bool| HandLamp { at: at.to_array(), right: right_of_way != l.back };
        match sides {
            Sides::One => vec![lamp(at, right_of_way)],
            Sides::InTurn => vec![lamp(at, right_of_way != (n % 2 == 1))],
            Sides::Both => {
                let seg = &self.rows[l.row].seg;
                let inward = (seg.a.midpoint(seg.b) - at).normalize_or(seg.b - seg.a).normalize_or_zero();
                vec![lamp(at, right_of_way), lamp(at + inward * PAIR_STEP_TILES, !right_of_way)]
            }
        }
    }

    /// A lamp, or a row from `from` to `to`. Spots that have a lamp already stay as they are.
    pub(crate) fn add(&self, from: &Aim, to: &Aim, sides: Sides, gap_m: f32) -> Vec<StreetLampStroke> {
        let legs = route(self.rows, from, to);
        let (Some(first), Some(row)) = (legs.first(), row_of(self.rows, from)) else {
            return Vec::new();
        };
        // A drag from the very end of a road has its first leg on the next one.
        let seg = &self.rows[row].seg;
        let back = if first.row == row { first.back } else { from.at.distance(seg.a) < from.at.distance(seg.b) };
        let right_of_way = from.right != back;
        let spots = stations(&legs, gap_m / TILE_METRES_GAMEPLAY);
        let taken = |l: &Leg, lamp: &HandLamp| {
            let foot = lamp_foot(&self.rows[l.row].seg, lamp.place(), lamp.right);
            self.now.iter().any(|s| s.foot.distance(foot) <= SAME_SPOT_TILES)
        };
        spots
            .iter()
            .enumerate()
            .flat_map(|(n, (at, l))| self.lamps_at(*at, l, right_of_way, sides, n).into_iter().map(move |lamp| (l, lamp)))
            .filter(|(l, lamp)| !taken(*l, lamp))
            .map(|(_, lamp)| StreetLampStroke::AddLamp(lamp))
            .collect()
    }

    /// The lamp nearest to `p`, by its foot or its place on the road.
    pub(crate) fn lamp_near(&self, p: Vec2, reach: f32) -> Option<&LampSpot> {
        let off = |s: &LampSpot| s.foot.distance(p);
        self.now.iter().filter(|s| off(s) <= reach).min_by(|a, b| off(a).total_cmp(&off(b)))
    }

    /// Takes every lamp between two places away.
    pub(crate) fn remove_between(&self, from: &Aim, to: &Aim) -> Vec<StreetLampStroke> {
        let legs = route(self.rows, from, to);
        self.now.iter().filter(|s| on_way(&legs, s.row, s.at)).map(|s| StreetLampStroke::RemoveLamp { at: s.at }).collect()
    }

    /// Moves `lamp` to `to`, or to the other side of its road.
    pub(crate) fn move_lamp(&self, lamp: &LampSpot, to: Option<&Aim>) -> Vec<StreetLampStroke> {
        let to = match to {
            Some(aim) => HandLamp { at: aim.at.to_array(), right: aim.right },
            None => HandLamp { at: lamp.at.to_array(), right: !lamp.right },
        };
        if to.place().distance(lamp.at) < 1e-3 && to.right == lamp.right {
            return Vec::new();
        }
        vec![StreetLampStroke::MoveLamp { from: lamp.at, to }]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    Comes,
    Goes,
}

/// Lamps that would differ, those that go first.
pub(crate) fn compare(now: &[LampSpot], next: &[LampSpot]) -> Vec<(Fate, LampSpot)> {
    let key = |s: &LampSpot| (s.foot * 256.0).round().as_ivec2();
    let feet = |spots: &[LampSpot]| spots.iter().map(key).collect::<HashSet<IVec2>>();
    let (before, after) = (feet(now), feet(next));
    let goes = now.iter().filter(|s| !after.contains(&key(s))).map(|s| (Fate::Goes, *s));
    let comes = next.iter().filter(|s| !before.contains(&key(s))).map(|s| (Fate::Comes, *s));
    goes.chain(comes).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::infrastructure::road_lamps::{RoadLampCoverage, RoadLampPlan, StreetLampPaintBook};
    use crate::infrastructure::RoadTier;
    use crate::render::pixel_world::power_lights::lamp_places::{lamp_spots, LampBooks};
    use crate::render::pixel_world::street_lamps::StreetLampStyleBook;
    use crate::render::pixel_world::RoadSurfaceSeg;

    pub(crate) fn road(edge: u64, a: Vec2, b: Vec2) -> StreetLampCorridor {
        let (tile_a, tile_b) = (a.floor().as_ivec2(), b.floor().as_ivec2());
        let seg = RoadSurfaceSeg { a, b, half_width: 0.25, deck: None, lit: true, tier: RoadTier::Paved, tile_a, tile_b, fallen: false };
        StreetLampCorridor { seg, edge, damage: 0.0, washed_out: false, flooded: false, blocked: false }
    }

    /// East 10 tiles, then north 10; the second road was laid towards the bend.
    pub(crate) fn bend() -> Vec<StreetLampCorridor> {
        let corner = Vec2::new(10.5, 0.5);
        vec![road(1, Vec2::new(0.5, 0.5), corner), road(2, Vec2::new(10.5, 10.5), corner)]
    }

    struct World {
        rows: Vec<StreetLampCorridor>,
        paint: StreetLampPaintBook,
        plan: RoadLampPlan,
    }

    impl World {
        fn new(rows: Vec<StreetLampCorridor>) -> Self {
            Self { rows, paint: StreetLampPaintBook::default(), plan: RoadLampPlan::default() }
        }

        fn lay(&self, paint: &StreetLampPaintBook) -> Vec<LampSpot> {
            let styles = StreetLampStyleBook::default();
            lamp_spots(&self.rows, paint, LampBooks { plan: &self.plan, styles: &styles, residual: None, own_spacing_m: None })
        }

        /// What `plan` makes of the lamps that stand now, and the same done.
        fn act(&mut self, plan: impl FnOnce(&Scene) -> Vec<StreetLampStroke>) -> Vec<StreetLampStroke> {
            let now = self.lay(&self.paint);
            let strokes = plan(&Scene { rows: &self.rows, now: &now });
            self.paint = self.paint.with(&strokes, None);
            strokes
        }

        fn lamps(&self) -> Vec<LampSpot> {
            self.lay(&self.paint)
        }

        fn aim(&self, x: f32, y: f32) -> Aim {
            aim_at(&self.rows, Vec2::new(x, y), 0.5).expect("a road")
        }
    }

    #[test]
    fn a_click_puts_one_lamp_on_the_side_of_the_pointer() {
        let mut w = World::new(bend());
        let (left, right) = (w.aim(3.5, 0.9), w.aim(6.5, 0.1));
        assert!(!left.right && right.right);
        w.act(|s| s.add(&left, &left, Sides::One, 32.0));
        w.act(|s| s.add(&right, &right, Sides::One, 32.0));
        let lamps = w.lamps();
        assert_eq!(lamps.len(), 2);
        assert!(lamps[0].foot.y > 0.5 && lamps[1].foot.y < 0.5, "{lamps:?}");
        assert!(w.act(|s| s.add(&left, &left, Sides::One, 32.0)).is_empty(), "there is one already");
    }

    #[test]
    fn a_row_keeps_its_gap_and_its_side_round_a_bend() {
        let mut w = World::new(bend());
        let (from, to) = (w.aim(0.5, 0.9), w.aim(10.5, 9.5));
        w.act(|s| s.add(&from, &to, Sides::One, 48.0));
        let lamps = w.lamps();
        // 19 tiles of road, a lamp every 3.
        assert_eq!(lamps.len(), 7, "{lamps:?}");
        let along = |p: Vec2| if p.y < 0.51 { p.x - 0.5 } else { 10.0 + p.y - 0.5 };
        for (n, lamp) in lamps.iter().enumerate() {
            assert!((along(lamp.at) - 3.0 * n as f32).abs() < 1e-3, "{lamp:?}");
            let left = if w.rows[lamp.row].edge == 1 { lamp.foot.y > 0.5 } else { lamp.foot.x < 10.5 };
            assert!(left, "left of the way, also where the road was laid the other way: {lamp:?}");
        }
    }

    #[test]
    fn rows_stand_on_both_sides_or_in_turn() {
        for (sides, count) in [(Sides::Both, 6), (Sides::InTurn, 3)] {
            let mut w = World::new(bend());
            let (from, to) = (w.aim(1.5, 0.9), w.aim(5.5, 0.9));
            w.act(|s| s.add(&from, &to, sides, 32.0));
            let lamps = w.lamps();
            assert_eq!(lamps.len(), count, "{lamps:?}");
            let left = lamps.iter().filter(|l| l.foot.y > 0.5).count();
            assert_eq!(left, if sides == Sides::Both { 3 } else { 2 });
        }
    }

    #[test]
    fn one_lamp_of_a_pair_goes_and_a_drag_clears_the_rest() {
        let mut w = World::new(bend());
        let (from, to) = (w.aim(1.5, 0.9), w.aim(5.5, 0.9));
        w.act(|s| s.add(&from, &to, Sides::Both, 32.0));
        w.act(|s| s.lamp_near(Vec2::new(3.5, 0.2), 0.5).map(|l| StreetLampStroke::RemoveLamp { at: l.at }).into_iter().collect());
        let lamps = w.lamps();
        assert_eq!(lamps.len(), 5);
        assert!(lamps.iter().any(|l| (l.at.x - 3.5).abs() < 0.05 && l.foot.y > 0.5), "the other one stays: {lamps:?}");
        let (from, to) = (w.aim(1.0, 0.5), w.aim(4.0, 0.5));
        w.act(|s| s.remove_between(&from, &to));
        assert_eq!(w.lamps().len(), 2);
    }

    #[test]
    fn a_lamp_of_the_rule_moves_over_the_road_and_its_old_place_stays_empty() {
        let mut w = World::new(vec![road(7, Vec2::new(0.0, 0.5), Vec2::new(32.0, 0.5))]);
        let edge = 7;
        w.act(|_| vec![
            StreetLampStroke::SetCoverage { edge, coverage: Some(RoadLampCoverage::Full) },
            StreetLampStroke::SetSpacing { edge, spacing_m: Some(32.0) },
        ]);
        let now = w.lamps();
        assert_eq!(now.len(), 16);
        w.act(|s| s.move_lamp(s.lamp_near(Vec2::new(5.0, 0.8), 0.3).unwrap(), None));
        let after = w.lamps();
        let differs = compare(&now, &after);
        assert_eq!(differs.iter().map(|d| d.0).collect::<Vec<_>>(), [Fate::Goes, Fate::Comes], "{differs:?}");
        assert!(differs[0].1.foot.y > 0.5 && differs[1].1.foot.y < 0.5);
        // Another gap for the row leaves the moved lamp where it is.
        w.act(|_| vec![StreetLampStroke::SetSpacing { edge, spacing_m: Some(64.0) }]);
        assert!(w.lamps().iter().any(|l| l.foot == differs[1].1.foot));
    }

    #[test]
    fn roads_that_do_not_meet_have_no_way_between_them() {
        let mut rows = bend();
        rows.push(road(3, Vec2::new(0.5, 30.5), Vec2::new(9.5, 30.5)));
        let w = World::new(rows);
        assert!(route(&w.rows, &w.aim(1.0, 0.5), &w.aim(1.0, 30.5)).is_empty());
        assert!(aim_at(&w.rows, Vec2::new(5.0, 15.0), 0.5).is_none(), "off the road");
    }
}
