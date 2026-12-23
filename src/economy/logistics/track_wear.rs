//! RD-5 worn tracks (PLAN-ROADS-v1): traffic off the road network wears the ground, wear fades
//! without traffic, and a well-worn run along a truck leg becomes a **Track** road (graph edges,
//! faster than open ground). A track is not construction: no bill, nobody ordered it; it is
//! placed through the normal construction funnel like any uncharged road, so the player or AI can
//! later upgrade it to a built tier.
//!
//! - [`accumulate_track_wear_system`]: sole writer of [`TrackWearBook::wear`]. Trucks add passes to
//!   the off-road tiles of the legs they drive (vehicles on the leg ÷ trip time, per second);
//!   moving formations add wear at their tile by unit class. Everything decays by a half-life.
//! - [`form_worn_tracks_system`]: walks each planned leg's off-road tiles in order; a connected run
//!   of at least `min_run_tiles` tiles (`gap_run_tiles` where it joins two roads: the mud road over
//!   a gap in the network) at `passes_to_form` becomes Track road segments (enqueued on
//!   [`ConstructionPlanQueue`]); those tiles are marked formed (sole writer of `formed`).
//!
//! Tuning: `road_tiers.ron` `worn_tracks`.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;

use super::orders::model::SiteId;
use super::orders::plugin::LogisticsOrderSimRes;
use super::orders::SiteLegRouteBook;
use super::routes::{RoadSpan, TruckRoute};
use crate::combat::balance::UnitKind;
use crate::combat::formation::Formation;
use crate::construction::{ConstructionIntent, ConstructionPlanQueue, ConstructionType};
use crate::infrastructure::road_tier::WornTrackTuning;
use crate::infrastructure::RoadTier;
use crate::strategic::BuildSiteTile;
use crate::systems::sim_control::SimStepClock;

/// Truck speed (m/s) trip times are taken at when spreading passes over a leg.
const WEAR_REF_TRUCK_MPS: f32 = 12.0;
/// Track forming is checked this often (sim steps).
const FORM_EVERY_STEPS: u64 = 5;
/// Wear below this many passes is dropped.
const WEAR_FLOOR: f32 = 0.05;

/// Ground wear (passes) per tile, and tiles already turned into track.
#[derive(Resource, Debug, Default, Clone)]
pub struct TrackWearBook {
    pub wear: HashMap<IVec2, f32>,
    pub formed: HashSet<IVec2>,
    /// Track runs formed so far (dump).
    pub tracks_formed: u32,
    pub revision: u64,
}

/// A connected off-road part of a route.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OffroadRun {
    /// Tiles in driving order.
    pub tiles: Vec<IVec2>,
    /// The route comes off one road and drives on along another: a gap in the road network.
    pub gap: bool,
}

/// Off-road parts of a route in driving order: stretches that are not a road, or, for a route
/// without provenance, those at or below the off-road speed.
#[must_use]
pub fn offroad_runs(route: &TruckRoute, offroad_mps: f32) -> Vec<OffroadRun> {
    let mut runs: Vec<OffroadRun> = Vec::new();
    let mut cur: Vec<IVec2> = Vec::new();
    let mut off_a_road = false;
    for (i, (w, cap)) in route.points.windows(2).zip(&route.caps_mps).enumerate() {
        let on_road = route.provenance.get(i).map_or(*cap > offroad_mps + 1e-3, |p| matches!(p, RoadSpan::Edge { .. }));
        if on_road {
            if !cur.is_empty() {
                runs.push(OffroadRun { tiles: std::mem::take(&mut cur), gap: off_a_road });
            }
            off_a_road = true;
            continue;
        }
        let n = (w[0].distance(w[1]).ceil() as usize).max(1) * 2;
        for i in 0..=n {
            let t = w[0].lerp(w[1], i as f32 / n as f32).floor().as_ivec2();
            if cur.last() != Some(&t) {
                cur.push(t);
            }
        }
    }
    if !cur.is_empty() {
        runs.push(OffroadRun { tiles: cur, gap: false });
    }
    runs
}

/// Wear a moving formation of `kind` leaves per second on its tile (passes).
#[must_use]
pub fn formation_wear_per_s(kind: UnitKind, t: &WornTrackTuning) -> f32 {
    match kind {
        UnitKind::Infantry => t.infantry_per_s,
        UnitKind::Recon | UnitKind::Engineer => t.light_per_s,
        UnitKind::Mechanized | UnitKind::Artillery | UnitKind::AirDefense => t.wheeled_per_s,
        UnitKind::Armor => t.tracked_per_s,
    }
}

/// Decay all wear by `dt` seconds of half-life `half_life_s`; drops faint tiles.
pub fn decay_wear(wear: &mut HashMap<IVec2, f32>, dt: f32, half_life_s: f32) {
    let k = 0.5_f32.powf(dt / half_life_s.max(1.0));
    wear.retain(|_, w| {
        *w *= k;
        *w >= WEAR_FLOOR
    });
}

/// Trucks and formations wear the ground; wear fades.
pub fn accumulate_track_wear_system(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    legs: Option<Res<SiteLegRouteBook>>,
    formations: Query<&Formation>,
    mut book: ResMut<TrackWearBook>,
) {
    let Some(clock) = clock else {
        return;
    };
    if clock.due == 0 {
        return;
    }
    let dt = clock.due as f32 * clock.step_secs();
    let table = crate::infrastructure::road_tier_table();
    let t = &table.worn_tracks;
    decay_wear(&mut book.wear, dt, t.half_life_s);
    let offroad = table.offroad_speed_mps();
    if let (Some(sim), Some(legs)) = (sim.as_deref(), legs.as_deref()) {
        let mut on_leg: BTreeMap<(SiteId, SiteId), u32> = BTreeMap::new();
        for v in sim.sim.vehicles.values() {
            if v.driving().is_none() {
                continue;
            }
            if let Some(pair) = crate::systems::navigation::vehicle_leg_pair(v) {
                *on_leg.entry(pair).or_insert(0) += 1;
            }
        }
        for (pair, n) in on_leg {
            let Some(leg) = legs.legs.get(&pair) else {
                continue;
            };
            let trip_s = leg.route.time_s(WEAR_REF_TRUCK_MPS).max(1.0);
            let passes = n as f32 * dt / trip_s;
            for run in offroad_runs(&leg.route, offroad) {
                for tile in run.tiles {
                    *book.wear.entry(tile).or_insert(0.0) += passes;
                }
            }
        }
    }
    for f in &formations {
        if f.target.is_some() {
            *book.wear.entry(f.tile).or_insert(0.0) += formation_wear_per_s(f.kind, t) * dt;
        }
    }
}

/// Straight pieces a track takes along a tile chain: the chain's 1-tile staircase is pulled
/// straight (Douglas–Peucker, every tile within [`TRACK_STRAIGHTEN_TILES`] of its piece), so a
/// worn track reads as a few straight runs and bends, not a comb of 1-tile steps with a junction
/// at each.
#[must_use]
pub fn chain_to_straight_pieces(chain: &[IVec2]) -> Vec<(IVec2, IVec2)> {
    if chain.len() < 2 {
        return Vec::new();
    }
    let mut keep = vec![false; chain.len()];
    keep[0] = true;
    keep[chain.len() - 1] = true;
    let mut stack = vec![(0usize, chain.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (a, b) = (chain[i].as_vec2(), chain[j].as_vec2());
        let d = b - a;
        let len = d.length().max(1e-6);
        let (mut far, mut at) = (0.0f32, i);
        for (k, t) in chain.iter().enumerate().take(j).skip(i + 1) {
            let off = (t.as_vec2() - a).perp_dot(d).abs() / len;
            if off > far {
                far = off;
                at = k;
            }
        }
        if far > TRACK_STRAIGHTEN_TILES {
            keep[at] = true;
            stack.push((i, at));
            stack.push((at, j));
        }
    }
    let kept: Vec<IVec2> = chain.iter().zip(&keep).filter(|(_, k)| **k).map(|(t, _)| *t).collect();
    kept.windows(2).map(|w| (w[0], w[1])).collect()
}

/// Most a straightened track strays from the tiles that wore it (tiles).
pub const TRACK_STRAIGHTEN_TILES: f32 = 1.0;
/// A worn run this close (tiles) to a road or track for most of its length runs beside it: it
/// is the trucks' path along a road still being built, not a new way, so no track forms there.
pub const TRACK_BESIDE_ROAD_TILES: i32 = 2;

/// Tiles within [`TRACK_BESIDE_ROAD_TILES`] of any corridor line (built or being built).
#[must_use]
pub fn tiles_beside_lines(network: &crate::construction::CorridorNetwork) -> HashSet<IVec2> {
    let r = TRACK_BESIDE_ROAD_TILES;
    let mut near = HashSet::new();
    for seg in &network.segments {
        for w in seg.nodes.windows(2) {
            let (a, b) = (Vec2::new(w[0].x as f32, w[0].z as f32), Vec2::new(w[1].x as f32, w[1].z as f32));
            let n = (a.distance(b) * 2.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                let p = a.lerp(b, k as f32 / n as f32);
                let c = IVec2::new(p.x.round() as i32, p.y.round() as i32);
                for dx in -r..=r {
                    for dy in -r..=r {
                        near.insert(c + IVec2::new(dx, dy));
                    }
                }
            }
        }
    }
    near
}

/// Straight pieces covering a tile chain: a new piece starts where the chain turns.
#[must_use]
pub fn chain_to_pieces(chain: &[IVec2]) -> Vec<(IVec2, IVec2)> {
    let mut pieces = Vec::new();
    if chain.len() < 2 {
        return pieces;
    }
    let mut start = chain[0];
    let mut dir = chain[1] - chain[0];
    for w in chain.windows(2).skip(1) {
        let d = w[1] - w[0];
        if d != dir {
            pieces.push((start, w[0]));
            start = w[0];
            dir = d;
        }
    }
    pieces.push((start, *chain.last().expect("len >= 2")));
    pieces
}

/// Sub-runs of `run` where every tile has `passes` and is not yet track, at least `shortest` tiles
/// long.
#[must_use]
pub fn worn_sub_runs(run: &[IVec2], book: &TrackWearBook, passes: f32, shortest: usize) -> Vec<Vec<IVec2>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for tile in run {
        let worn = book.wear.get(tile).copied().unwrap_or(0.0) >= passes && !book.formed.contains(tile);
        if worn {
            cur.push(*tile);
        } else if !cur.is_empty() {
            if cur.len() >= shortest {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= shortest {
        out.push(cur);
    }
    out
}

/// Well-worn runs along planned legs become Track roads.
pub fn form_worn_tracks_system(
    clock: Option<Res<SimStepClock>>,
    legs: Option<Res<SiteLegRouteBook>>,
    network: Option<Res<crate::construction::CorridorNetwork>>,
    mut book: ResMut<TrackWearBook>,
    mut queue: ResMut<ConstructionPlanQueue>,
    mut last: Local<u64>,
    mut beside: Local<(u64, HashSet<IVec2>)>,
) {
    let (Some(clock), Some(legs)) = (clock, legs) else {
        return;
    };
    if clock.steps < *last + FORM_EVERY_STEPS {
        return;
    }
    *last = clock.steps;
    if let Some(net) = network.as_deref() {
        if beside.0 != net.revision.wrapping_add(1) {
            *beside = (net.revision.wrapping_add(1), tiles_beside_lines(net));
        }
    }
    let table = crate::infrastructure::road_tier_table();
    let offroad = table.offroad_speed_mps();
    let mut formed = 0;
    for leg in legs.legs.values() {
        for run in offroad_runs(&leg.route, offroad) {
            let shortest = if run.gap { table.worn_tracks.gap_run_tiles } else { table.worn_tracks.min_run_tiles };
            for sub in worn_sub_runs(&run.tiles, &book, table.worn_tracks.passes_to_form, shortest) {
                let along = sub.iter().filter(|t| beside.1.contains(t)).count();
                // A gap has a road at both ends; it is needed however short it is.
                if !run.gap && along * 2 > sub.len() {
                    // Trucks driving beside a road (being built): mark it so it is not re-tried.
                    for tile in &sub {
                        book.formed.insert(*tile);
                    }
                    continue;
                }
                for (a, b) in chain_to_straight_pieces(&sub) {
                    if a.x < 0 || a.y < 0 || b.x < 0 || b.y < 0 {
                        continue;
                    }
                    let head = BuildSiteTile { x: a.x as u32, z: a.y as u32 };
                    let tail = BuildSiteTile { x: b.x as u32, z: b.y as u32 };
                    queue.enqueue(ConstructionIntent {
                        entity_type: ConstructionType::RoadSegment { head, tail, tier: RoadTier::Track },
                        world_position: (a.as_vec2() + b.as_vec2()) * 0.5,
                        rotation: 0.0,
                    });
                }
                for tile in &sub {
                    book.formed.insert(*tile);
                }
                formed += 1;
            }
        }
    }
    if formed > 0 {
        book.tracks_formed += formed;
        book.revision = book.revision.wrapping_add(1);
        bevy::log::debug!(target: "logistics::tracks", runs = formed, "worn tracks formed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuning() -> WornTrackTuning {
        WornTrackTuning::default()
    }

    #[test]
    fn only_off_road_stretches_are_worn() {
        // off-road (cap 5) → road (cap 10) → off-road (cap 5)
        let route = TruckRoute {
            points: vec![Vec2::new(0.5, 0.5), Vec2::new(4.5, 0.5), Vec2::new(10.5, 0.5), Vec2::new(10.5, 4.5)],
            caps_mps: vec![5.0, 10.0, 5.0],
            provenance: Vec::new(),
        };
        let runs = offroad_runs(&route, 5.0);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].tiles.first(), Some(&IVec2::new(0, 0)));
        assert_eq!(runs[0].tiles.last(), Some(&IVec2::new(4, 0)));
        assert!(runs[1].tiles.iter().all(|t| t.x == 10), "{:?}", runs[1]);
        assert!(runs.iter().all(|r| !r.gap), "the way to and from the road is not a gap in it");
        // Road → off-road → road: the gap a mud road closes.
        let gap = TruckRoute { caps_mps: vec![10.0, 5.0, 10.0], ..route };
        let runs = offroad_runs(&gap, 5.0);
        assert_eq!((runs.len(), runs[0].gap), (1, true));
    }

    #[test]
    fn a_run_needs_enough_wear_over_enough_tiles_and_forms_once() {
        let t = tuning();
        let run: Vec<IVec2> = (0..10).map(|x| IVec2::new(x, 0)).collect();
        let mut book = TrackWearBook::default();
        for tile in &run[..4] {
            book.wear.insert(*tile, t.passes_to_form + 1.0);
        }
        let worn = |book: &TrackWearBook, shortest| worn_sub_runs(&run, book, t.passes_to_form, shortest);
        assert!(worn(&book, t.min_run_tiles).is_empty(), "4 tiles is too short");
        assert_eq!(worn(&book, t.gap_run_tiles), vec![run[..4].to_vec()], "but not between two roads");
        for tile in &run {
            book.wear.insert(*tile, t.passes_to_form + 1.0);
        }
        let subs = worn(&book, t.min_run_tiles);
        assert_eq!(subs, vec![run.clone()]);
        book.formed.extend(run.iter().copied());
        assert!(worn(&book, t.min_run_tiles).is_empty(), "formed tiles are not formed again");
    }

    #[test]
    fn wear_fades_without_traffic() {
        let mut wear = HashMap::from([(IVec2::ZERO, 10.0), (IVec2::ONE, 0.06)]);
        decay_wear(&mut wear, 3600.0, 3600.0);
        assert!((wear[&IVec2::ZERO] - 5.0).abs() < 1e-3, "one half-life halves it");
        assert!(!wear.contains_key(&IVec2::ONE), "faint wear is dropped");
    }

    #[test]
    fn armour_wears_more_than_infantry_and_chains_split_at_turns() {
        let t = tuning();
        assert!(formation_wear_per_s(UnitKind::Armor, &t) > formation_wear_per_s(UnitKind::Infantry, &t));
        let chain = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0), IVec2::new(2, 1), IVec2::new(2, 2)];
        assert_eq!(chain_to_pieces(&chain), vec![(IVec2::new(0, 0), IVec2::new(2, 0)), (IVec2::new(2, 0), IVec2::new(2, 2))]);
    }

    /// A staircase (diagonal drive on the tile grid) becomes one straight track, not 1-tile steps.
    #[test]
    fn worn_staircase_becomes_one_straight_track() {
        let mut chain = vec![IVec2::ZERO];
        for k in 0..12 {
            let last = *chain.last().unwrap();
            chain.push(last + if k % 2 == 0 { IVec2::X } else { IVec2::Y });
        }
        assert_eq!(chain_to_pieces(&chain).len(), 12, "the old split: a piece per step");
        assert_eq!(chain_to_straight_pieces(&chain), vec![(IVec2::ZERO, IVec2::new(6, 6))]);
        // A real bend stays a bend.
        let l = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0), IVec2::new(3, 0), IVec2::new(3, 1), IVec2::new(3, 2), IVec2::new(3, 3)];
        assert_eq!(chain_to_straight_pieces(&l).len(), 2);
    }
}
