//! Burnt-out vehicles that stay where they were lost, and how traffic passes them.
//!
//! The order sim owns the wrecks ([`VehicleWreck`], saved with it). [`publish_road_narrows_system`]
//! works out from the road and the ground beside it how each place can be passed, and [`RoadWrecks`]
//! gives the two directions their turns. A wreck shuts its own lane only: traffic squeezes through
//! the other one, one direction at a time. With no lane left it goes round over open ground, very
//! slowly; where that is closed as well the road counts as blocked, like one under rubble.
//!
//! Work on an open road closes a lane in the same way ([`LaneClosure`], named by construction). It
//! never shuts the road: where no way past would be left, the lane stays open.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::model::{CargoClassMask, OwnerId, RoadTrip, Tick, Vehicle, VehicleId, VehicleMode};
use super::plugin::LogisticsOrderSimRes;
use crate::construction::corridor_works::lane_closure::{LaneClosure, RoadLaneClosures};
use crate::construction::{CorridorKind, CorridorNetwork};
use super::fire_station::StationBays;
use crate::strategic::SiteFootprint;
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::water::WaterTileProbe;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sideways distance (m) of a truck in its lane from the road's centre line.
pub const LANE_M: f32 = 2.8;
/// Sideways distance (m) of a vehicle on the open ground beside the road.
pub const ROADSIDE_M: f32 = 10.0;
/// A wreck farther out than this (m) stands beside the road and shuts no lane.
const OFF_ROAD_M: f32 = 6.0;
/// Road before and after a wreck that belongs to the narrow place (m).
const HALF_M: f64 = 24.0;
/// Wrecks this close together (m) are passed as one place.
const SAME_PLACE_M: f32 = 32.0;
/// Road over which a truck changes lane beside a wreck (m).
const LANE_CHANGE_M: f64 = 14.0;
const WIDE_ROAD_MPS: f64 = 8.0;
const SQUEEZE_MPS: f64 = 3.0;
const ROUND_MPS: f64 = 1.5;
/// Trucks this near the narrow place (m) are waiting for a turn.
const WAIT_NEAR_M: f64 = 60.0;
/// Farthest a truck looks along its way for one (m).
const LOOK_AHEAD_M: f64 = 160.0;
/// Ticks one direction may keep driving in while the other waits.
const TURN_TICKS: Tick = 20;
/// Gap (m) between the stop line and the narrow place.
const STOP_LINE_M: f64 = 0.1;
/// Ticks a wreck burns out before anyone works on it.
pub const BURN_OUT_TICKS: Tick = 60;

/// One lost vehicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleWreck {
    pub id: VehicleId,
    pub owner: OwnerId,
    pub mode: VehicleMode,
    pub class_mask: CargoClassMask,
    pub capacity_units: u32,
    /// Point on the road's centre line (m) it was lost at.
    pub at_m: [f32; 2],
    /// Way it was driving.
    pub heading: [f32; 2],
    /// Metres to the right of that point it stands.
    pub off_m: f32,
    pub lost_tick: Tick,
}

impl VehicleWreck {
    /// Where the husk itself stands (m).
    #[must_use]
    pub fn place_m(&self) -> Vec2 {
        Vec2::from(self.at_m) + right_of(Vec2::from(self.heading)) * self.off_m
    }
}

fn right_of(dir: Vec2) -> Vec2 {
    Vec2::new(dir.y, -dir.x)
}

/// What narrows a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NarrowId {
    Wreck(VehicleId),
    /// Work on the road, by its row in the works book.
    Works(u32),
}

/// Something that shuts a lane.
#[derive(Clone, Copy, Debug)]
struct Obstacle {
    id: NarrowId,
    /// On the road's centre line (m).
    at: Vec2,
    way: Vec2,
    /// Metres to the right of `way` it lies.
    off_m: f32,
    /// Road it takes up before and past `at` (m).
    half_m: f32,
}

impl Obstacle {
    fn is_works(&self) -> bool {
        matches!(self.id, NarrowId::Works(_))
    }
}

impl From<&VehicleWreck> for Obstacle {
    fn from(w: &VehicleWreck) -> Self {
        let id = NarrowId::Wreck(w.id);
        Self { id, at: Vec2::from(w.at_m), way: Vec2::from(w.heading), off_m: w.off_m, half_m: 0.0 }
    }
}

impl From<&LaneClosure> for Obstacle {
    fn from(c: &LaneClosure) -> Self {
        Self { id: NarrowId::Works(c.works), at: c.at_m, way: c.way, off_m: LANE_M, half_m: c.half_m }
    }
}

/// How a narrow place is passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WreckPass {
    /// A wide road: each direction still has a lane of its own.
    Beside,
    /// One lane left: the directions take turns.
    Turns,
    /// No lane left: round it over the ground beside the road, in turns.
    Round,
    /// No way past.
    Closed,
}

impl WreckPass {
    const fn speed_mps(self) -> f64 {
        match self {
            Self::Beside => WIDE_ROAD_MPS,
            Self::Turns => SQUEEZE_MPS,
            Self::Round | Self::Closed => ROUND_MPS,
        }
    }
}

/// A stretch of road narrowed by wrecks or by work on it.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadNarrow {
    /// The first wreck of it, or the work.
    pub id: NarrowId,
    pub at: Vec2,
    pub axis: Vec2,
    pub half_m: f64,
    pub pass: WreckPass,
    /// Metres to the right of `axis` traffic passes at. On a wide road only for the shut side.
    pub through_m: f32,
    /// Work has closed the lane on the right of this way.
    pub works_way: Option<Vec2>,
}

impl RoadNarrow {
    #[must_use]
    pub fn tile(&self) -> IVec2 {
        (self.at / TILE_METRES_GAMEPLAY).floor().as_ivec2()
    }

    /// Metres along the road from the middle to `at`; `None` when that is not on this stretch.
    fn along_m(&self, at: Vec2) -> Option<f64> {
        let from = at - self.at;
        let along = f64::from(from.dot(self.axis).abs());
        (along < self.half_m && from.dot(right_of(self.axis)).abs() <= OFF_ROAD_M).then_some(along)
    }

    /// Metres to its own right a vehicle at `at` driving `dir` keeps; `None` when it is not here.
    fn lane_m(&self, at: Vec2, dir: Vec2) -> Option<f32> {
        let along = self.along_m(at)?;
        let through = if dir.dot(self.axis) >= 0.0 { self.through_m } else { -self.through_m };
        if self.pass == WreckPass::Beside && through < 0.0 {
            return None;
        }
        let k = ((self.half_m - along) / LANE_CHANGE_M).min(1.0) as f32;
        Some(LANE_M + (through - LANE_M) * k * k * (3.0 - 2.0 * k))
    }
}

/// The narrow places wrecks and `closures` make. `lanes(at)`: lanes of the road at `at` (m), `None`
/// off the road. `open(at)`: whether a truck can drive on the ground there.
#[must_use]
pub fn road_narrows<'a>(
    wrecks: impl Iterator<Item = &'a VehicleWreck>,
    closures: &[LaneClosure],
    lanes: impl Fn(Vec2) -> Option<u8>,
    open: impl Fn(Vec2) -> bool,
) -> Vec<RoadNarrow> {
    let (on_road, beside): (Vec<_>, Vec<_>) = wrecks.partition(|w| w.off_m.abs() <= OFF_ROAD_M);
    let mut places: Vec<Vec<Obstacle>> = Vec::new();
    // Works after the wrecks: they give way from the end of the list.
    for o in on_road.into_iter().map(Obstacle::from).chain(closures.iter().map(Obstacle::from)) {
        let near = |p: &&mut Vec<Obstacle>| {
            p.iter().any(|q| q.at.distance(o.at) <= SAME_PLACE_M + q.half_m + o.half_m)
        };
        match places.iter_mut().find(near) {
            Some(place) => place.push(o),
            None => places.push(vec![o]),
        }
    }
    let mut out = Vec::new();
    for mut place in places {
        while let Some(first) = place.first().copied() {
            let Some((narrow, lanes)) = narrow_at(&place, first, &beside, &lanes, &open) else { break };
            // Work leaves a road of two lanes one of them, and any road a way past.
            let gives_way = match narrow.pass {
                WreckPass::Beside | WreckPass::Turns => false,
                WreckPass::Round => lanes >= 2 && place.iter().all(Obstacle::is_works),
                WreckPass::Closed => true,
            };
            if gives_way && place.last().is_some_and(Obstacle::is_works) {
                place.pop();
                continue;
            }
            out.push(narrow);
            break;
        }
    }
    out
}

/// How the place these obstacles lie at is passed, and the lanes of its road.
fn narrow_at(
    place: &[Obstacle],
    first: Obstacle,
    beside: &[&VehicleWreck],
    lanes: &impl Fn(Vec2) -> Option<u8>,
    open: &impl Fn(Vec2) -> bool,
) -> Option<(RoadNarrow, u8)> {
    let works = place.iter().find(|o| o.is_works());
    // Trucks drive to the work and away from it, so its own place is the middle.
    let at = works.map_or_else(|| place.iter().map(|o| o.at).sum::<Vec2>() / place.len() as f32, |w| w.at);
    let lanes = lanes(at)?;
    let axis = first.way.try_normalize().unwrap_or(Vec2::X);
    let right = right_of(axis);
    let spread = place.iter().map(|o| o.at.distance(at) + o.half_m).fold(0.0, f32::max);
    // Which side of the centre line each obstacle lies on.
    let side = |o: &Obstacle| (o.at + right_of(o.way) * o.off_m - at).dot(right);
    let shut_right = lanes < 2 || place.iter().any(|o| side(o) >= 0.0);
    let shut_left = lanes < 2 || place.iter().any(|o| side(o) < 0.0);
    let reach = HALF_M as f32 * 0.5 + spread;
    let round = || {
        [1.0, -1.0].into_iter().find(|s| {
            let clear = |along: f32| {
                let p = at + axis * along + right * (s * ROADSIDE_M);
                open(p) && beside.iter().all(|w| w.place_m().distance(p) > 8.0)
            };
            [-reach, 0.0, reach].into_iter().all(clear)
        })
    };
    let (pass, through_m) = if lanes >= 4 && !(shut_right && shut_left) {
        (WreckPass::Beside, if shut_right { OFF_ROAD_M } else { -OFF_ROAD_M })
    } else if !(shut_right && shut_left) {
        (WreckPass::Turns, if shut_right { -LANE_M } else { LANE_M })
    } else if let Some(s) = round() {
        (WreckPass::Round, s * ROADSIDE_M)
    } else {
        (WreckPass::Closed, LANE_M)
    };
    let half_m = HALF_M + f64::from(spread);
    Some((RoadNarrow { id: first.id, at, axis, half_m, pass, through_m, works_way: works.map(|w| w.way) }, lanes))
}

/// Which direction may drive into a narrow place now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Turn {
    forward: bool,
    since: Tick,
    open: bool,
}

/// A truck and the next narrow place on its way: metres left to the middle of it (negative once
/// past), and whether it drives along the axis.
#[derive(Clone, Copy, Debug)]
struct Ahead {
    place: usize,
    left_m: f64,
    forward: bool,
}

/// The narrow places and whose turn it is at each. Not saved: worked out again after a load.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoadWrecks {
    pub narrows: Vec<RoadNarrow>,
    turns: BTreeMap<NarrowId, Turn>,
    /// Metres before the middle of its narrow place a truck without a turn must stop at.
    stops: BTreeMap<VehicleId, f64>,
    /// Wrecks still in a fire.
    pub hot: BTreeSet<VehicleId>,
}

impl RoadWrecks {
    /// Metres to its right a vehicle at `at` (on the centre line) driving `dir` keeps.
    #[must_use]
    pub fn lane_m(&self, at: Vec2, dir: Vec2) -> f32 {
        self.narrows.iter().find_map(|n| n.lane_m(at, dir)).unwrap_or(LANE_M)
    }

    /// The place on the lane that work has closed beside `at` (m, on the centre line), and the way
    /// trucks stand on it. `None` where no work is going on.
    #[must_use]
    pub fn closed_lane(&self, at: Vec2) -> Option<(Vec2, Vec2)> {
        let way = self.narrows.iter().filter(|n| n.along_m(at).is_some()).find_map(|n| n.works_way)?;
        Some((at + right_of(way) * LANE_M, way))
    }

    fn ahead(&self, trip: &RoadTrip) -> Option<Ahead> {
        if self.narrows.is_empty() || trip.segment + 1 >= trip.points_m.len() {
            return None;
        }
        let ends = |i: usize| (Vec2::from(trip.points_m[i]), Vec2::from(trip.points_m[i + 1]));
        let len = |i: usize| f64::from(ends(i).0.distance(ends(i).1));
        // Start behind the truck: it may be past the middle and still inside.
        let mut i = trip.segment;
        let mut start = -trip.segment_offset_m;
        while i > 0 && start > -LOOK_AHEAD_M {
            i -= 1;
            start -= len(i);
        }
        // Per place: (metres off the line, metres left to it, forward).
        let mut best: Vec<Option<(f32, f64, bool)>> = vec![None; self.narrows.len()];
        while i + 1 < trip.points_m.len() && start < LOOK_AHEAD_M {
            let ((a, b), l) = (ends(i), len(i));
            if l > 1e-3 {
                let way = (b - a) / l as f32;
                for (n, best) in self.narrows.iter().zip(&mut best) {
                    let along = f64::from((n.at - a).dot(way)).clamp(0.0, l);
                    let off = n.at.distance(a + way * along as f32);
                    if off <= OFF_ROAD_M && best.is_none_or(|b| off < b.0) {
                        *best = Some((off, start + along, way.dot(n.axis) >= 0.0));
                    }
                }
            }
            start += l;
            i += 1;
        }
        best.into_iter()
            .enumerate()
            .filter_map(|(place, b)| b.map(|(_, left_m, forward)| Ahead { place, left_m, forward }))
            .filter(|a| a.left_m > -self.narrows[a.place].half_m)
            .min_by(|a, b| a.left_m.total_cmp(&b.left_m))
    }

    /// Give every narrow place its turn for this tick, from where the trucks stand as it begins.
    /// `gap_m`: room one waiting truck takes.
    pub fn begin_tick<'a>(&mut self, tick: Tick, gap_m: f64, trucks: impl Iterator<Item = (&'a VehicleId, &'a Vehicle)>) {
        self.stops.clear();
        if self.narrows.is_empty() {
            self.turns.clear();
            return;
        }
        let mut near: Vec<(VehicleId, Ahead)> = trucks
            .filter_map(|(id, v)| Some((*id, v.road_trip.as_ref().filter(|t| !t.is_held() && !t.waiting_to_pull_out())?)))
            .filter_map(|(id, trip)| Some((id, self.ahead(trip)?)))
            .collect();
        near.sort_by(|a, b| a.1.left_m.total_cmp(&b.1.left_m).then(a.0.cmp(&b.0)));
        let mut turns = BTreeMap::new();
        for (k, n) in self.narrows.iter().enumerate() {
            let here = || near.iter().filter(move |(_, a)| a.place == k);
            let inside = |forward: bool| here().any(|(_, a)| a.forward == forward && a.left_m <= n.half_m + STOP_LINE_M * 0.5);
            let waits = |forward: bool| {
                here().any(|(_, a)| a.forward == forward && a.left_m > n.half_m && a.left_m <= n.half_m + WAIT_NEAR_M)
            };
            let old = self.turns.get(&n.id).copied();
            let turn = match (inside(true), inside(false)) {
                (true, true) => Some(Turn { open: false, ..old.unwrap_or(Turn { forward: true, since: tick, open: false }) }),
                (false, false) => {
                    // The direction in turn keeps it until its time is up and the other one waits.
                    let keeps = old.filter(|t| waits(t.forward) && (tick - t.since < TURN_TICKS || !waits(!t.forward)));
                    let first = here().find(|(_, a)| waits(a.forward) && old.is_none_or(|t| !waits(!t.forward) || a.forward != t.forward));
                    keeps.map(|t| Turn { open: true, ..t }).or_else(|| first.map(|(_, a)| Turn { forward: a.forward, since: tick, open: true }))
                }
                (forward, _) => {
                    let t = old.filter(|t| t.forward == forward).unwrap_or(Turn { forward, since: tick, open: true });
                    Some(Turn { open: tick - t.since < TURN_TICKS || !waits(!forward), ..t })
                }
            };
            turns.extend(turn.map(|t| (n.id, t)));
        }
        self.turns = turns;
        let mut queued: BTreeMap<(usize, bool), u32> = BTreeMap::new();
        for (id, a) in near {
            let n = &self.narrows[a.place];
            if a.left_m > n.half_m + STOP_LINE_M * 0.5 && !self.may_enter(a) {
                let rank = queued.entry((a.place, a.forward)).or_default();
                self.stops.insert(id, n.half_m + STOP_LINE_M + f64::from(*rank) * gap_m);
                *rank += 1;
            }
        }
    }

    fn may_enter(&self, a: Ahead) -> bool {
        let n = &self.narrows[a.place];
        match n.pass {
            WreckPass::Beside => true,
            WreckPass::Closed => false,
            WreckPass::Turns | WreckPass::Round => {
                self.turns.get(&n.id).is_some_and(|t| t.open && t.forward == a.forward)
            }
        }
    }

    /// Fastest speed (m/s) of a truck where it is now, and how far (m) that holds. No distance: it
    /// waits here.
    #[must_use]
    pub fn limit(&self, id: VehicleId, trip: &RoadTrip) -> (f64, f64) {
        let Some(a) = self.ahead(trip) else { return (f64::INFINITY, f64::INFINITY) };
        let n = &self.narrows[a.place];
        let to_line = a.left_m - n.half_m;
        if to_line <= STOP_LINE_M * 0.5 {
            return (n.pass.speed_mps(), a.left_m + n.half_m + 0.01);
        }
        if self.may_enter(a) {
            return (f64::INFINITY, to_line);
        }
        let stop = self.stops.get(&id).copied().unwrap_or(n.half_m + STOP_LINE_M);
        let room = a.left_m - stop;
        (f64::INFINITY, if room > 0.01 { room } else { 0.0 })
    }
}

/// The wreck `v` leaves, with the lane it was in; `stop`: the tile it was sent to and stands at,
/// `came`: the way it drove there. None for trains, and for a vehicle lost inside a site.
#[must_use]
pub fn wreck_of(v: &Vehicle, tick: Tick, stop: Option<[i32; 2]>, came: Option<[f32; 2]>, roads: &RoadWrecks) -> Option<VehicleWreck> {
    if v.mode.is_rail() {
        return None;
    }
    let (at_m, heading, off_m) = match v.road_trip.as_ref().filter(|t| t.points_m.len() >= 2) {
        Some(trip) => {
            let way = trip_way(trip)?;
            let at = trip.confirmed_pose_m();
            let off = if trip.waiting_to_pull_out() { ROADSIDE_M } else { roads.lane_m(Vec2::from(at), way) };
            (at, way.to_array(), off)
        }
        None => {
            let centre = |t: [i32; 2]| t.map(|c| (c as f32 + 0.5) * TILE_METRES_GAMEPLAY);
            (v.stands_m.or(stop.map(centre)).filter(|_| stop.is_some())?, came.unwrap_or([1.0, 0.0]), ROADSIDE_M)
        }
    };
    Some(VehicleWreck {
        id: v.id,
        owner: v.owner,
        mode: v.mode,
        class_mask: v.class_mask,
        capacity_units: v.capacity_units,
        at_m,
        heading,
        off_m,
        lost_tick: tick,
    })
}

/// Way a trip is heading where it is: along its stretch, or the last one it drove.
#[must_use]
pub fn trip_way(trip: &RoadTrip) -> Option<Vec2> {
    let way = |i: usize| (Vec2::from(trip.points_m[i + 1]) - Vec2::from(trip.points_m[i])).try_normalize();
    let last = trip.points_m.len().checked_sub(2)?;
    let from = trip.segment.min(last);
    (from..=last).chain((0..from).rev()).find_map(way)
}

/// How each place with wrecks or a closed lane can be passed, from the road and the ground beside it.
pub fn publish_road_narrows_system(
    network: Option<Res<CorridorNetwork>>,
    ground: Option<Res<OffroadSpeedField>>,
    water: WaterTileProbe,
    buildings: Query<(&SiteFootprint, Option<&StationBays>)>,
    closures: Option<Res<RoadLaneClosures>>,
    mut res: ResMut<LogisticsOrderSimRes>,
) {
    let closures = closures.as_ref().map_or(&[][..], |c| c.closed.as_slice());
    if res.sim.wrecks.is_empty() && closures.is_empty() && res.sim.road_wrecks.narrows.is_empty() {
        return;
    }
    let Some(network) = network else { return };
    let tile = |p: Vec2| (p / TILE_METRES_GAMEPLAY).floor().as_ivec2();
    let open = |p: Vec2| {
        let t = tile(p);
        !water.is_wet(t, 0.05)
            && ground.as_ref().is_none_or(|g| g.mul_at(t) > 0.0)
            // A fire station's apron is open ground; its hall is not.
            && !buildings.iter().any(|(b, station)| {
                b.tiles.contains(&t) && station.is_none_or(|s| s.hall.contains(p / TILE_METRES_GAMEPLAY))
            })
    };
    let narrows = road_narrows(res.sim.wrecks.values(), closures, |p| lanes_at(&network, p), open);
    if res.sim.road_wrecks.narrows != narrows {
        res.sim.road_wrecks.narrows = narrows;
    }
}

/// Lanes of the nearest road within a tile of `p` (m).
fn lanes_at(network: &CorridorNetwork, p: Vec2) -> Option<u8> {
    let centre = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5) * TILE_METRES_GAMEPLAY;
    let mut best: Option<(f32, u8)> = None;
    for s in &network.segments {
        let CorridorKind::Road { lanes, .. } = s.kind else { continue };
        for w in s.nodes.windows(2) {
            let (a, d) = (centre(w[0]), centre(w[1]) - centre(w[0]));
            let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let off = p.distance(a + d * t);
            if off <= TILE_METRES_GAMEPLAY * 0.5 && best.is_none_or(|b| off < b.0) {
                best = Some((off, lanes));
            }
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wreck(id: u32, x: f32, east: bool) -> VehicleWreck {
        VehicleWreck {
            id: VehicleId(id),
            owner: OwnerId(0),
            mode: VehicleMode::Road,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            at_m: [x, 0.0],
            heading: [if east { 1.0 } else { -1.0 }, 0.0],
            off_m: LANE_M,
            lost_tick: 0,
        }
    }

    fn pass(wrecks: &[VehicleWreck], lanes: u8, open: impl Fn(Vec2) -> bool) -> Vec<(WreckPass, f32)> {
        pass_works(wrecks, &[], lanes, open)
    }

    fn pass_works(wrecks: &[VehicleWreck], works: &[LaneClosure], lanes: u8, open: impl Fn(Vec2) -> bool) -> Vec<(WreckPass, f32)> {
        road_narrows(wrecks.iter(), works, |_| Some(lanes), open).iter().map(|n| (n.pass, n.through_m)).collect()
    }

    /// Work at `x` that closes the lane on the right of trucks driving east, or west.
    fn work(id: u32, x: f32, east: bool) -> LaneClosure {
        LaneClosure { works: id, at_m: Vec2::new(x, 0.0), way: if east { Vec2::X } else { Vec2::NEG_X }, half_m: 16.0 }
    }

    #[test]
    fn a_wreck_shuts_its_own_lane_and_two_shut_the_road() {
        let (east, west) = (wreck(1, 200.0, true), wreck(2, 205.0, false));
        assert_eq!(pass(&[east.clone()], 2, |_| true), [(WreckPass::Turns, -LANE_M)]);
        assert_eq!(pass(&[east.clone()], 4, |_| true), [(WreckPass::Beside, OFF_ROAD_M)]);
        assert_eq!(pass(&[east.clone(), wreck(3, 215.0, true)], 2, |_| true).len(), 1, "same lane, one place");
        let both = [east.clone(), west];
        assert_eq!(pass(&both, 2, |_| true), [(WreckPass::Round, ROADSIDE_M)]);
        assert_eq!(pass(&both, 2, |p| p.y > 0.0), [(WreckPass::Round, -ROADSIDE_M)], "the other side is open");
        assert_eq!(pass(&both, 2, |_| false)[0].0, WreckPass::Closed);
        assert_eq!(pass(&[east.clone()], 1, |_| true)[0].0, WreckPass::Round, "a single track has no other lane");
        assert!(pass(&[VehicleWreck { off_m: ROADSIDE_M, ..east }], 2, |_| true).is_empty(), "beside the road");
    }

    #[test]
    fn traffic_keeps_clear_of_the_husk_in_both_directions() {
        let husk = wreck(1, 200.0, true);
        let roads = RoadWrecks { narrows: road_narrows([&husk].into_iter(), &[], |_| Some(2), |_| true), ..Default::default() };
        for (dir, start) in [(Vec2::X, 100.0), (Vec2::NEG_X, 300.0)] {
            let mut last = LANE_M;
            for step in 0..200 {
                let at = Vec2::new(start, 0.0) + dir * step as f32;
                let lane = roads.lane_m(at, dir);
                assert!((lane - last).abs() < 0.8, "no hop sideways");
                last = lane;
                let drawn = at + right_of(dir) * lane;
                let gap = (drawn - husk.place_m()).abs();
                assert!(gap.x >= 8.5 || gap.y >= 2.6, "{dir} at {at}: {gap}");
            }
            assert_eq!(last, LANE_M, "back in its own lane");
        }
    }

    fn truck(id: u32, from: f32, to: f32) -> Vehicle {
        let mut sim = super::super::sim::LogisticsOrderSim::default();
        let home = super::super::model::SiteId(1);
        sim.sites.insert(home, "Depot".into());
        sim.apply(super::super::sim::LogisticsOrderCommand::AddVehicle {
            owner: OwnerId(0),
            home,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 15.0,
        });
        let mut v = sim.vehicles.into_values().next().expect("a truck");
        v.id = VehicleId(id);
        v.road_trip = Some(RoadTrip {
            points_m: vec![[from, 0.0], [to, 0.0]],
            accepted_revision: 0,
            pair: (home, home),
            pose_m: [from, 0.0],
            segment: 0,
            segment_offset_m: 0.0,
            driven_m: 0.0,
            length_m: f64::from((to - from).abs()),
            delay_ticks: 0,
            held: false,
            generation: 0,
            provenance: Vec::new(),
            caps_mps: vec![15.0],
            is_suffix: false,
            prior_driven_m: 0.0,
            hold_reason: None,
            at_wreck: false,
        });
        v
    }

    /// A second of driving for every truck, all at up to 15 m/s.
    fn drive(roads: &mut RoadWrecks, tick: Tick, trucks: &mut BTreeMap<VehicleId, Vehicle>) {
        roads.begin_tick(tick, 13.0, trucks.iter());
        for v in trucks.values_mut() {
            let trip = v.road_trip.as_mut().expect("driving");
            let mut secs = 1.0_f64;
            while secs > 1e-6 {
                let (cap, reach) = roads.limit(v.id, trip);
                if reach <= 0.0 {
                    break;
                }
                let speed = cap.min(15.0);
                let step = (speed * secs).min(reach).min(trip.length_m - trip.segment_offset_m);
                if step <= 0.0 {
                    break;
                }
                trip.segment_offset_m += step;
                secs -= step / speed;
            }
            let k = (trip.segment_offset_m / trip.length_m) as f32;
            trip.pose_m[0] = trip.points_m[0][0] + (trip.points_m[1][0] - trip.points_m[0][0]) * k;
        }
    }

    fn x_of(trucks: &BTreeMap<VehicleId, Vehicle>, id: u32) -> Option<f32> {
        Some(trucks.get(&VehicleId(id))?.road_trip.as_ref()?.pose_m[0])
    }

    fn fleet(trucks: impl IntoIterator<Item = Vehicle>) -> BTreeMap<VehicleId, Vehicle> {
        trucks.into_iter().map(|v| (v.id, v)).collect()
    }

    /// Road work at x = 400 on a road of two lanes.
    fn at_work() -> RoadWrecks {
        RoadWrecks { narrows: road_narrows([].iter(), &[work(7, 400.0, true)], |_| Some(2), |_| true), ..Default::default() }
    }

    #[test]
    fn work_closes_one_lane_and_never_the_whole_road() {
        let (east, west) = (work(1, 200.0, true), work(2, 230.0, false));
        let all = |_: Vec2| true;
        assert_eq!(pass_works(&[], &[east], 2, all), [(WreckPass::Turns, -LANE_M)]);
        assert_eq!(pass_works(&[], &[east], 4, all), [(WreckPass::Beside, OFF_ROAD_M)]);
        assert_eq!(pass_works(&[], &[east, west], 2, all), [(WreckPass::Turns, -LANE_M)], "the second work leaves the other lane");
        assert_eq!(pass_works(&[], &[east], 1, all), [(WreckPass::Round, ROADSIDE_M)], "a single track is passed beside it");
        assert!(pass_works(&[], &[east], 1, |_| false).is_empty(), "no way round: it stays open");
        let husk = [wreck(3, 210.0, false)];
        assert_eq!(pass_works(&husk, &[east], 2, all)[0].0, WreckPass::Round);
        assert_eq!(pass_works(&husk, &[east], 2, |_| false), pass(&husk, 2, |_| false), "only the wreck shuts a lane");
        assert_eq!(at_work().closed_lane(Vec2::new(405.0, 0.0)), Some((Vec2::new(405.0, -LANE_M), Vec2::X)));
        assert_eq!(at_work().closed_lane(Vec2::new(500.0, 0.0)), None);
    }

    #[test]
    fn two_trucks_from_opposite_sides_pass_a_repair_one_after_the_other() {
        let mut roads = at_work();
        let half = roads.narrows[0].half_m as f32;
        let mut trucks = fleet([truck(1, 200.0, 900.0), truck(2, 600.0, -100.0)]);
        let mut waited = false;
        for tick in 0..200 {
            drive(&mut roads, tick, &mut trucks);
            let at = [1, 2].map(|id| x_of(&trucks, id).expect("on the road"));
            let inside = at.map(|x| (x - 400.0).abs() < half - 0.5);
            assert!(inside != [true, true], "head on at tick {tick}: {at:?}");
            waited |= inside[0] && at[1] > 400.0 + half;
        }
        assert!(waited, "the second one waited for the first");
        assert!(x_of(&trucks, 1) > Some(500.0) && x_of(&trucks, 2) < Some(300.0), "both got through");
    }

    /// A truck that brings material stops in the middle of the closed lane to unload.
    #[test]
    fn a_truck_that_unloads_at_the_work_leaves_the_other_lane_to_traffic() {
        let mut roads = at_work();
        let mut trucks = fleet([truck(1, 200.0, 400.0), truck(2, 600.0, -100.0)]);
        for tick in 0..200 {
            drive(&mut roads, tick, &mut trucks);
            if x_of(&trucks, 1).is_some_and(|x| x >= 399.9) {
                trucks.remove(&VehicleId(1));
            }
        }
        assert!(x_of(&trucks, 1).is_none(), "it got there");
        assert!(x_of(&trucks, 2) < Some(300.0), "the other one is through");
    }

    #[test]
    fn waiting_trucks_drive_on_when_the_work_ends() {
        let mut roads = at_work();
        let mut trucks = fleet([truck(1, 200.0, 900.0), truck(2, 600.0, -100.0)]);
        let mut tick = 0;
        while roads.limit(VehicleId(2), trucks[&VehicleId(2)].road_trip.as_ref().expect("driving")).1 > 0.0 {
            drive(&mut roads, tick, &mut trucks);
            tick += 1;
            assert!(tick < 100, "never had to wait");
        }
        roads.narrows.clear();
        for tick in tick..tick + 30 {
            drive(&mut roads, tick, &mut trucks);
        }
        assert!(x_of(&trucks, 2) < Some(100.0), "at full speed again");
        assert_eq!(roads, RoadWrecks::default(), "nothing of it is left");
    }

    /// Two streams meet at one wreck: they pass in turns, never head on, and all get through.
    #[test]
    fn two_directions_take_turns_and_nobody_waits_for_ever() {
        for (wrecks, slow) in [(vec![wreck(90, 400.0, true)], SQUEEZE_MPS), (vec![wreck(90, 400.0, true), wreck(91, 400.0, false)], ROUND_MPS)] {
            let mut roads = RoadWrecks { narrows: road_narrows(wrecks.iter(), &[], |_| Some(2), |_| true), ..Default::default() };
            let mut trucks: BTreeMap<VehicleId, Vehicle> = (0..40u32)
                .map(|k| {
                    let back = 40.0 * (k / 2) as f32;
                    let v = if k % 2 == 0 { truck(k, 200.0 - back, 900.0) } else { truck(k, 600.0 + back, -100.0) };
                    (v.id, v)
                })
                .collect();
            let mut through = Vec::new();
            for tick in 0..2000 {
                drive(&mut roads, tick, &mut trucks);
                let inside = |east: bool| {
                    trucks.values().any(|v| {
                        let x = v.road_trip.as_ref().expect("driving").pose_m[0];
                        (v.id.0 % 2 == 0) == east && (x - 400.0).abs() < 23.5
                    })
                };
                assert!(!(inside(true) && inside(false)), "head on at tick {tick}");
                for v in trucks.values() {
                    let x = v.road_trip.as_ref().expect("driving").pose_m[0];
                    if (x - 400.0) * (if v.id.0 % 2 == 0 { 1.0 } else { -1.0 }) > 30.0 && !through.contains(&v.id) {
                        through.push(v.id);
                    }
                }
            }
            assert_eq!(through.len(), 40, "all through at {slow} m/s: {through:?}");
            let first_east = through.iter().take_while(|v| v.0 % 2 == 0).count();
            assert!(first_east < 20, "the other direction got a turn before all of the first had gone");
        }
    }
}
