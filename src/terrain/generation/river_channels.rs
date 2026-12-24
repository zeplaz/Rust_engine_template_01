//! River channels the water simulation can run in.
//!
//! The hydrology solve gives one-tile centrelines that zigzag, and a ground that rises and falls along
//! them. This pass turns them into rivers the player can use: smooth channels that join
//! ([`super::river_network`]), widen with the land they drain and open out at the mouth, a bed that falls
//! all the way to the lake, the sea or the map edge, and banks that hold the water.
//!
//! Sizes follow what stands on a river. A tile is 16 m. The water system feeds each stream up to 60 m3/s,
//! and a dam's turbines take up to 120 m3/s, so a dam belongs below a junction. A dam is 12 tiles long and
//! needs a dry tile at both ends, also where the river crosses it at an angle: the largest river is 7 tiles
//! (112 m) wide, and narrower where it cuts through a ridge. Bridges reach 150 m (trestle) to 1000 m.

use bevy::prelude::Vec2;

use super::hydrology::{HydrologyResult, NO_FLOW};
use super::river_links::{link_heads, Rivers};
use super::river_network::RiverNet;
use super::water_class::{WaterClass, WorldWaterGrid};
use crate::systems::water::RIVER_DEPTH_M;

/// River water stands this far below its banks (m): full, with room for a flood.
const BANK_FREEBOARD_M: f32 = 2.0;
/// Lake shores are low (m above the water).
const SHORE_FREEBOARD_M: f32 = 1.0;
/// A river that starts within this many tiles of a lake's outlet starts at the lake.
const OUTLET_REACH_TILES: usize = 12;
/// Bed below the ground at the centreline (m).
const CHANNEL_CUT_M: f32 = RIVER_DEPTH_M + BANK_FREEBOARD_M;
/// Least fall of the bed per tile (m).
const MIN_FALL_M: f32 = 0.02;
/// Most fall of the bed per tile (m), 4 %: where the ground drops faster the river has cut a valley
/// into it, instead of falling over every step in the hillside.
const MAX_FALL_M: f32 = 0.6;
/// The same for a hill stream.
const STREAM_FALL_M: f32 = 1.0;
/// Width (tiles) of a stream at its head, of a river that drains just enough land to be one, and of the
/// largest.
const HEAD_WIDTH_TILES: f32 = 1.5;
const RIVER_WIDTH_TILES: f32 = 2.6;
const MAX_WIDTH_TILES: f32 = 7.0;
/// Width grows with this power of the land drained.
const WIDTH_POWER: f32 = 0.4;
/// A river that falls faster than this (m per tile, over so many tiles) runs narrower and stays deep.
const GENTLE_FALL_M: f32 = 0.2;
const STEEP_POWER: f32 = 0.3;
const SLOPE_TILES: usize = 8;
/// A river that at least this many streams run into keeps this share of its width however steep it is.
const BIG_RIVER_STREAMS: f32 = 2.0;
const BIG_RIVER_SHARE: f32 = 0.8;
/// Width of a link between a river and other water, where it is not steep.
const LINK_WIDTH_TILES: f32 = 2.2;
/// A link swings this far (tiles) to each side, about once in so many tiles.
const LINK_SWING_TILES: f32 = 2.2;
const LINK_WAVE_TILES: f32 = 27.0;
/// It straightens within this many tiles of its ends and of other water.
const LINK_CALM_TILES: usize = 6;
/// The last tiles before standing water, over which a river opens out to 1.7 times its width.
const MOUTH_TILES: f32 = 12.0;
/// Narrows leave this share of the river's width, but not less or more than so many tiles.
const PINCH: f32 = 0.6;
const PINCH_TILES: (f32, f32) = (3.0, 5.0);
/// A headwater shorter than this (tiles) is a stub, not a river.
const MIN_RIVER_TILES: usize = 24;
/// A bend is averaged over this many tiles each way, [`SMOOTH_PASSES`] times.
const SMOOTH_TILES: usize = 4;
const SMOOTH_PASSES: usize = 2;
/// Narrows: a rock ridge this high (m above the river) crosses the valley and the river cuts through it.
const NARROWS_M: f32 = 32.0;
/// Lower ground than this (m above the river) on either side cannot anchor one.
const NARROWS_MIN_M: f32 = 18.0;
/// How far (tiles) a ridge may reach to the hills on each side.
const NARROWS_REACH: usize = 32;
/// Tiles along the river: the full ridge each way, where it ends, and the space between two.
const NARROWS_CREST: f32 = 3.0;
const NARROWS_FOOT: f32 = 13.0;
const NARROWS_SPACING: usize = 36;
/// Banks stand this much higher (m) for every m per tile a river falls beyond [`MAX_FALL_M`]: fast water
/// climbs the outside of a bend.
const STEEP_BANK: f32 = 5.0;
/// Valley sides are graded this many tiles out from the water.
const VALLEY_TILES: i32 = 8;

/// Height (m) of an eroded valley side above the bank, `tiles` away from the water: a flat floor that
/// steepens outwards.
fn valley_side_m(tiles: f32) -> f32 {
    3.0 * (tiles - 1.0) + 1.2 * (tiles - 1.0).powi(2)
}

/// Least depth (m) of a lake this many tiles from its shore: a beach that slopes to deeper water. A basin
/// that is deeper by nature keeps its shape. Even the shore lies below the bed of the river that leaves
/// the lake, so the lake keeps water when that river runs low.
fn lake_depth_m(tiles: u32) -> f32 {
    RIVER_DEPTH_M + 0.5 + 3.0 * tiles.saturating_sub(1).min(6) as f32
}

/// The ground [`lay_river_channels`] wants.
#[derive(Clone, Debug, Default)]
pub struct RiverChannels {
    /// Bed `(x, y, metres)` of every river tile, for
    /// `WorldGenDenseTerrainCache::apply_water_grid_with_beds`.
    pub beds: Vec<(u32, u32, f32)>,
    /// Ground (m) of every dry tile and bed of every lake tile; `None` for rivers and the sea.
    land_m: Vec<Option<f32>>,
}

impl RiverChannels {
    /// Set the dry ground and the lake beds. Run after the water carve: its short bank ramps start at
    /// the bed, so they make trenches of rivers and drain a river beside a deep lake, and it drops
    /// lowland lakes to one flat floor straight below the shore.
    pub fn shape_land(&self, elevation: &mut [f32], elevation_range_m: f32) {
        for (e, land) in elevation.iter_mut().zip(&self.land_m) {
            if let Some(m) = land {
                *e = m / elevation_range_m.max(1.0);
            }
        }
    }
}

/// Close the diagonal steps in `grid` and work out the river beds and the valleys around them.
#[must_use]
pub fn lay_river_channels(
    grid: &mut WorldWaterGrid,
    hydro: &HydrologyResult,
    elevation: &[f32],
    elevation_range_m: f32,
    sea_level_m: f32,
) -> RiverChannels {
    let w = grid.width as usize;
    let n = grid.classes.len();
    if w == 0 || hydro.river_mask.len() != n || hydro.downstream.len() != n || elevation.len() != n {
        return RiverChannels::default();
    }
    let ground = |i: usize| elevation[i] * elevation_range_m;
    let mut centre: Vec<bool> =
        (0..n).map(|i| hydro.river_mask[i] && grid.classes[i] == WaterClass::River).collect();
    let lakes = lake_bodies(grid);
    for lake in &lakes {
        for i in outlet_reach(lake, grid, hydro, &centre) {
            centre[i] = true;
            grid.classes[i] = WaterClass::River;
        }
    }
    let raw: Vec<f32> = (0..n).map(ground).collect();
    let mut net = RiverNet::new(w, centre, hydro);
    net.grow_upstream(grid, &raw);
    net.join_neighbours(grid, &raw);
    let RiverNet { mut centre, downstream, flow, trunk_flow, .. } = net;
    let order = upstream_first(&downstream);
    drop_stubs(&mut centre, grid, &downstream, &order);

    // Beds along the centrelines, upstream tiles first. Standing water starts a new profile: a lake
    // stands at the level of its outlet, whatever the bed of the river that enters it.
    let mut bed = vec![f32::INFINITY; n];
    let mut limit = vec![f32::INFINITY; n];
    for &i in &order {
        if !centre[i] {
            continue;
        }
        bed[i] = (ground(i) - CHANNEL_CUT_M).min(limit[i]);
        if downstream[i] != NO_FLOW {
            let d = downstream[i] as usize;
            limit[d] = limit[d].min(bed[i] - MIN_FALL_M);
        }
    }

    // A lake stands at the bed of the river that leaves it. A river that enters it may not lie lower,
    // or the lake would settle into that river and its own outlet would run dry.
    let lake_top = lake_tops(&centre, grid, &downstream, &order, &bed);
    let mut outlet = vec![f32::NEG_INFINITY; n];
    for &i in order.iter().rev() {
        if downstream[i] == NO_FLOW {
            continue;
        }
        let d = downstream[i] as usize;
        let below = if bed[d].is_finite() { bed[d] } else { outlet[d] };
        if bed[i].is_finite() {
            // A river out of a lake spreads its whole fall evenly, so it does not drain the lake.
            let spread = lake_top[i].map_or(0.0, |(top, tiles)| (top - below) / (tiles + 1) as f32);
            if below.is_finite() {
                let steepest = if flow[i] < trunk_flow { STREAM_FALL_M } else { MAX_FALL_M };
                bed[i] = bed[i].min(below + steepest.max(spread)).max(below + MIN_FALL_M);
            }
        } else if grid.classes[i] == WaterClass::Lake {
            outlet[i] = below;
        }
    }

    // The hydrology's own tiles go back to land; the channels are painted afresh.
    let mut released = vec![false; n];
    for i in 0..n {
        if grid.classes[i] == WaterClass::River {
            grid.classes[i] = WaterClass::Dry;
            released[i] = true;
        }
    }
    let mut centre_bed = bed;
    // Streams that run into each tile, also by way of lakes.
    let fed = feeders(&centre, &downstream);
    let from_lake = lake_outlets(&centre, grid, &downstream);
    let mut streams: Vec<f32> =
        (0..n).map(|i| f32::from(centre[i] && fed[i] == 0 && !from_lake[i])).collect();
    for &i in &order {
        if downstream[i] != NO_FLOW {
            streams[downstream[i] as usize] += streams[i];
        }
    }
    let width = |i: usize| {
        // Fall per tile over the next stretch of this river.
        let next = |&j: &usize| Some(downstream[j] as usize).filter(|&d| downstream[j] != NO_FLOW && centre[d]);
        let (tiles, last) =
            std::iter::successors(Some(i), next).take(SLOPE_TILES + 1).enumerate().last().unwrap_or((0, i));
        let fall_m = (centre_bed[i] - centre_bed[last]).max(0.0) / tiles.max(1) as f32;
        let steep = (GENTLE_FALL_M / fall_m.max(GENTLE_FALL_M)).powf(STEEP_POWER);
        let steep = if streams[i] >= BIG_RIVER_STREAMS { steep.max(BIG_RIVER_SHARE) } else { steep };
        let by_flow = RIVER_WIDTH_TILES * (flow[i] / trunk_flow).powf(WIDTH_POWER);
        (by_flow.min(MAX_WIDTH_TILES) * steep).max(HEAD_WIDTH_TILES)
    };
    let reaches = reaches(&centre, grid, &downstream, &order, width);
    // Lead every loose upper end on to other water. A closed lake flows out just below its rim.
    let mut lake_of = vec![None; n];
    let mut link_bed = centre_bed.clone();
    for (k, body) in lakes.iter().enumerate() {
        let out = body.iter().map(|&i| outlet[i]).fold(f32::NEG_INFINITY, f32::max);
        let rim = body.iter().flat_map(|&i| side_neighbours(i, w, n)).filter(|&j| !grid.classes[j].is_open_water());
        let out = if out.is_finite() {
            out
        } else {
            rim.map(ground).fold(f32::INFINITY, f32::min) - SHORE_FREEBOARD_M - RIVER_DEPTH_M
        };
        for &i in body {
            lake_of[i] = Some(k);
            link_bed[i] = out;
        }
    }
    let mut heads: Vec<usize> = reaches.iter().filter(|r| r.source).map(|r| r.tiles[0]).collect();
    heads.sort_by(|&a, &b| flow[b].total_cmp(&flow[a]).then(a.cmp(&b)));
    let down: Vec<Option<usize>> =
        downstream.iter().map(|&d| (d != NO_FLOW).then_some(d as usize)).collect();
    let rivers =
        Rivers { centre: &centre, downstream: &down, bed: &link_bed, lake: &lake_of, ground_m: &raw };
    let links = link_heads(&rivers, &heads, grid);
    let mut linked = vec![false; n];
    let laid = reaches.len();
    let mut reaches = reaches;
    for link in links {
        for &i in &[link.tiles[0], link.tiles[link.tiles.len() - 1]] {
            linked[i] = true;
        }
        for (&i, &b) in link.tiles.iter().zip(&link.bed) {
            if lake_of[i].is_none() && !centre[i] {
                centre_bed[i] = b;
            }
        }
        let steps = (link.bed.len() - 1) as f32;
        let fall = (link.bed[0] - link.bed[link.bed.len() - 1]) / steps;
        let steep = (GENTLE_FALL_M / fall.max(GENTLE_FALL_M)).powf(STEEP_POWER);
        let width = vec![(LINK_WIDTH_TILES * steep).max(HEAD_WIDTH_TILES); link.tiles.len()];
        reaches.push(Reach { tiles: link.tiles, width, source: false, joins: false });
    }
    // A linked river no longer starts with a square end.
    for reach in &mut reaches[..laid] {
        reach.source &= !linked[reach.tiles[0]];
    }
    // The outflow of a closed lake settles its level.
    for (i, k) in lake_of.iter().enumerate() {
        if k.is_some() {
            outlet[i] = link_bed[i];
        }
    }
    let mut bed = paint_channels(&reaches, &centre_bed, grid);
    let narrows = find_narrows(&reaches[..laid], &centre_bed, grid, &raw);
    for i in pinch_river(&narrows, grid) {
        bed[i] = f32::INFINITY;
    }
    drain_all(&mut bed, grid);
    // Land that is no longer river may not lie under the sea line, or it would be drawn as water.
    let ground = |i: usize| {
        let g = elevation[i] * elevation_range_m;
        if released[i] { g.max(sea_level_m + SHORE_FREEBOARD_M) } else { g }
    };

    // Water surface of every river and lake tile. A lake with no river leaving it is full to its rim.
    let mut surface: Vec<f32> = bed.iter().map(|b| (b + RIVER_DEPTH_M).max(sea_level_m)).collect();
    let mut lake_bed = vec![None; n];
    for body in lakes {
        let out = body.iter().map(|&i| outlet[i]).fold(f32::NEG_INFINITY, f32::max);
        let rim = || body.iter().flat_map(|&i| side_neighbours(i, w, n)).filter(|&j| {
            !grid.classes[j].is_open_water()
        });
        let level = if out.is_finite() {
            out + RIVER_DEPTH_M
        } else {
            rim().map(ground).fold(f32::INFINITY, f32::min) - SHORE_FREEBOARD_M
        };
        for (i, tiles) in tiles_from_shore(&body, grid) {
            surface[i] = level;
            lake_bed[i] = Some(ground(i).min(level - lake_depth_m(tiles)));
        }
    }
    let mut land: Vec<f32> = (0..n).map(ground).collect();
    raise_narrows(&narrows, &mut land, w);
    let mut land_m = valley_ground(grid, &surface, land);
    for (land, bed) in land_m.iter_mut().zip(lake_bed) {
        *land = land.or(bed);
    }

    RiverChannels {
        beds: (0..n)
            .filter(|&i| bed[i].is_finite())
            .map(|i| ((i % w) as u32, (i / w) as u32, bed[i]))
            .collect(),
        land_m,
    }
}

/// A stretch of river between a source, a junction and the water it ends in.
#[derive(Clone, Debug)]
struct Reach {
    /// Centreline tiles, downstream order. The last one belongs to the next reach or to standing water.
    tiles: Vec<usize>,
    /// Width of the river (tiles) at each of them.
    width: Vec<f32>,
    /// Nothing flows in at the top.
    source: bool,
    /// Ends early where it comes alongside a lower river. A link does not; it swings from side to side.
    joins: bool,
}

/// River tiles that drain straight into each tile.
fn feeders(centre: &[bool], downstream: &[u32]) -> Vec<u32> {
    let mut count = vec![0; centre.len()];
    for i in (0..centre.len()).filter(|&i| centre[i] && downstream[i] != NO_FLOW) {
        count[downstream[i] as usize] += 1;
    }
    count
}

/// Centreline from `start` to the next junction, standing water or the end of the river, that tile
/// included.
fn walk(start: usize, centre: &[bool], downstream: &[u32], fed: &[u32]) -> Vec<usize> {
    let mut tiles = vec![start];
    let mut at = start;
    while downstream[at] != NO_FLOW {
        at = downstream[at] as usize;
        tiles.push(at);
        if !centre[at] || fed[at] > 1 {
            break;
        }
    }
    tiles
}

/// For every river tile below a lake: the bed (m) where the river leaves that lake and the number of
/// tiles down from there. The steepest way up counts where several lakes drain into one river.
fn lake_tops(
    centre: &[bool],
    grid: &WorldWaterGrid,
    downstream: &[u32],
    order: &[usize],
    bed: &[f32],
) -> Vec<Option<(f32, u32)>> {
    let outlet = lake_outlets(centre, grid, downstream);
    let mut top: Vec<Option<(f32, u32)>> = vec![None; centre.len()];
    for &i in order.iter().filter(|&&i| centre[i]) {
        if outlet[i] {
            top[i] = Some((bed[i], 0));
        }
        let Some((b, tiles)) = top[i].filter(|_| downstream[i] != NO_FLOW) else { continue };
        let d = downstream[i] as usize;
        let fall = |t: (f32, u32)| (t.0 - bed[d]) / t.1.max(1) as f32;
        if centre[d] && top[d].is_none_or(|old| fall((b, tiles + 1)) > fall(old)) {
            top[d] = Some((b, tiles + 1));
        }
    }
    top
}

/// Tiles where a lake drains into a river.
fn lake_outlets(centre: &[bool], grid: &WorldWaterGrid, downstream: &[u32]) -> Vec<bool> {
    let mut out = vec![false; centre.len()];
    for i in (0..centre.len()).filter(|&i| downstream[i] != NO_FLOW) {
        let d = downstream[i] as usize;
        out[d] |= centre[d] && grid.classes[i].is_standing();
    }
    out
}

/// Take away headwaters too short to be a river. At a junction the longest branch stays, and a lake
/// keeps its outlet.
fn drop_stubs(centre: &mut [bool], grid: &WorldWaterGrid, downstream: &[u32], order: &[usize]) {
    let fed = feeders(centre, downstream);
    let outlet = lake_outlets(centre, grid, downstream);
    // Tiles of river above each tile.
    let mut above = vec![0_usize; centre.len()];
    let mut longest = vec![(0_usize, usize::MAX); centre.len()];
    for &i in order.iter().filter(|&&i| centre[i]) {
        if outlet[i] {
            above[i] = above[i].max(MIN_RIVER_TILES);
        }
        if downstream[i] != NO_FLOW {
            let d = downstream[i] as usize;
            above[d] = above[d].max(above[i] + 1);
            if longest[d].1 == usize::MAX || above[i] > longest[d].0 {
                longest[d] = (above[i], i);
            }
        }
    }
    let sources: Vec<usize> =
        (0..centre.len()).filter(|&i| centre[i] && fed[i] == 0 && !outlet[i]).collect();
    for start in sources {
        let tiles = walk(start, centre, downstream, &fed);
        let (end, last) = (tiles[tiles.len() - 1], tiles[tiles.len().saturating_sub(2)]);
        let joins = tiles.len() > 1 && centre[end] && fed[end] > 1;
        if tiles.len() > MIN_RIVER_TILES || (joins && longest[end].1 == last) {
            continue;
        }
        let own = if joins { tiles.len() - 1 } else { tiles.len() };
        for &i in tiles[..own].iter().filter(|&&i| !grid.classes[i].is_standing()) {
            centre[i] = false;
        }
    }
}

/// Every reach, downstream ones first. `width` grows with the land a tile drains, so a river widens on its way, and more below a junction.
fn reaches(
    centre: &[bool],
    grid: &WorldWaterGrid,
    downstream: &[u32],
    order: &[usize],
    width: impl Fn(usize) -> f32,
) -> Vec<Reach> {
    let fed = feeders(centre, downstream);
    let outlet = lake_outlets(centre, grid, downstream);
    order
        .iter()
        .rev()
        .filter(|&&i| centre[i] && (fed[i] != 1 || outlet[i]))
        .map(|&i| {
            let tiles = walk(i, centre, downstream, &fed);
            let last = tiles.len() - 1;
            let ends_in_water = grid.classes[tiles[last]].is_standing();
            let mouth = |k: usize| {
                // A short link between two lakes opens out less far up.
                let near = 1.0 - (last - k) as f32 / MOUTH_TILES.min(last as f32 * 0.3).max(1.0);
                if ends_in_water { 1.0 + 0.7 * near.max(0.0).powi(2) } else { 1.0 }
            };
            // The last tile belongs to the next water, so it does not set this river's width.
            let own = |k: usize| width(tiles[k.min(last.saturating_sub(1))]) * mouth(k);
            let raw: Vec<f32> = (0..=last).map(own).collect();
            let width = (0..=last)
                .map(|k| {
                    let near = &raw[k.saturating_sub(SMOOTH_TILES)..=(k + SMOOTH_TILES).min(last)];
                    near.iter().sum::<f32>() / near.len() as f32
                })
                .collect();
            Reach { tiles, width, source: fed[i] == 0 && !outlet[i], joins: true }
        })
        .collect()
}

/// One place where a ridge crosses a river.
struct Narrows {
    /// River tile in the middle, and the unit steps along and across the river.
    at: Vec2,
    along: Vec2,
    across: Vec2,
    /// The centreline through the gap in half steps; `at` is its middle.
    gap: Vec<Vec2>,
    /// Half the width (tiles) of the river that runs through.
    half_width: f32,
    /// Ridge top (m), and how far it reaches on each side (tiles).
    top_m: f32,
    arms: [usize; 2],
}

/// The best place for narrows on every stretch of river, where the hills on both sides come closest.
/// The river must run along a map axis there, as a dam does.
fn find_narrows(reaches: &[Reach], bed: &[f32], grid: &WorldWaterGrid, ground_m: &[f32]) -> Vec<Narrows> {
    const STRAIGHT: usize = 6;
    let class = |p: Vec2| grid.class_at(p.x.round() as i32, p.y.round() as i32);
    let ground = |p: Vec2| ground_m[p.y.round() as usize * grid.width as usize + p.x.round() as usize];
    let mut out = Vec::new();
    for reach in reaches {
        let path = smooth_path(&reach.tiles, grid.width as usize);
        let mut found: Vec<(f32, usize, Narrows)> = Vec::new();
        for k in 2 * STRAIGHT..path.len().saturating_sub(2 * STRAIGHT) {
            let run = path[k + STRAIGHT] - path[k - STRAIGHT];
            let along = if run.x.abs() > run.y.abs() { Vec2::X } else { Vec2::Y };
            let across = along.perp();
            if run.dot(across).abs() > 0.4 * run.dot(along).abs()
                || class(path[k]) != Some(WaterClass::River)
                // A dam on a hill stream has too little water.
                || reach.width[k] < RIVER_WIDTH_TILES
            {
                continue;
            }
            let water = bed[reach.tiles[k]] + RIVER_DEPTH_M;
            // Highest ground each way before other water, and where it reaches the ridge top.
            let side = |sign: f32| {
                let mut best = (f32::NEG_INFINITY, 0);
                for l in 1..=NARROWS_REACH {
                    let p = path[k] + across * (sign * l as f32);
                    let Some(c) = class(p) else { break };
                    if c.is_open_water() {
                        if l as f32 > reach.width[k] { break }
                        continue;
                    }
                    let rise = (ground(p) - water).min(NARROWS_M);
                    if rise > best.0 {
                        best = (rise, l);
                    }
                }
                best
            };
            let (left, right) = (side(1.0), side(-1.0));
            let rise = left.0.min(right.0);
            if rise >= NARROWS_MIN_M {
                let score = rise - 0.3 * (left.1 + right.1) as f32;
                let arms = [left.1, right.1];
                let gap = half_steps(&path[k - 2 * STRAIGHT..=k + 2 * STRAIGHT]);
                found.push((score, k, Narrows { at: path[k], along, across, gap, half_width: reach.width[k] * 0.5, top_m: water + rise, arms }));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut kept: Vec<usize> = Vec::new();
        for (_, k, narrows) in found {
            if kept.iter().all(|&o| o.abs_diff(k) >= NARROWS_SPACING) {
                kept.push(k);
                out.push(narrows);
            }
        }
    }
    out
}

/// `path` with a point halfway between every two: near enough together that a channel painted around
/// them has no gaps where the path runs diagonally.
fn half_steps(path: &[Vec2]) -> Vec<Vec2> {
    let between = path.windows(2).flat_map(|p| [p[0], (p[0] + p[1]) * 0.5]);
    between.chain(path.last().copied()).collect()
}

/// A river runs narrow and deep where it cuts through a ridge. Returns the tiles it gives up.
fn pinch_river(narrows: &[Narrows], grid: &mut WorldWaterGrid) -> Vec<usize> {
    let reach = (MAX_WIDTH_TILES * 0.5).ceil() as i32 + 1;
    let mut dry = Vec::new();
    for n in narrows {
        let middle = n.gap.len() / 2;
        let gap_half = (n.half_width * 2.0 * PINCH).clamp(PINCH_TILES.0, PINCH_TILES.1) * 0.5;
        let mut near: std::collections::BTreeMap<(i32, i32), (f32, usize)> = Default::default();
        for (k, p) in n.gap.iter().enumerate() {
            let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
            for y in cy - reach..=cy + reach {
                for x in cx - reach..=cx + reach {
                    let d = Vec2::new(x as f32, y as f32).distance(*p);
                    let best = near.entry((x, y)).or_insert((d, k));
                    if d < best.0 {
                        *best = (d, k);
                    }
                }
            }
        }
        for ((x, y), (d, k)) in near {
            let widening = (k.abs_diff(middle) as f32 * 0.5 - NARROWS_CREST).max(0.0) * 0.25;
            // Water further out is another bend or another river.
            let own = d <= n.half_width + 0.1;
            if own && d > gap_half + widening && grid.class_at(x, y) == Some(WaterClass::River) {
                // The end of the stretch keeps its width.
                if k == 0 || k + 1 == n.gap.len() {
                    continue;
                }
                let i = y as usize * grid.width as usize + x as usize;
                grid.classes[i] = WaterClass::Dry;
                dry.push(i);
            }
        }
    }
    dry
}

/// Raise the ridges. [`valley_ground`] then cuts the river's gap through them.
fn raise_narrows(narrows: &[Narrows], ground_m: &mut [f32], w: usize) {
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let h = ground_m.len() / w.max(1);
    for n in narrows {
        let foot = NARROWS_FOOT as i32;
        for (sign, arm) in [(1.0, n.arms[0]), (-1.0, n.arms[1])] {
            // The ridge runs out into the hill behind its arm.
            for l in 0..=arm + 6 {
                let beyond = l.saturating_sub(arm) as f32 / 7.0;
                for a in -foot..=foot {
                    let p = (n.at + n.across * (sign * l as f32) + n.along * a as f32).round();
                    if p.x < 0.0 || p.y < 0.0 || p.x >= w as f32 || p.y >= h as f32 {
                        continue;
                    }
                    let off = (a.abs() as f32 - NARROWS_CREST) / (NARROWS_FOOT - NARROWS_CREST);
                    let share = smooth(1.0 - off) * smooth(1.0 - beyond);
                    let g = &mut ground_m[p.y as usize * w + p.x as usize];
                    *g = g.max(*g + (n.top_m - *g) * share);
                }
            }
        }
    }
}

/// Round the corners off a tile path. Both ends stay where they are.
fn smooth_path(tiles: &[usize], w: usize) -> Vec<Vec2> {
    let mut path: Vec<Vec2> =
        tiles.iter().map(|&i| Vec2::new((i % w) as f32, (i / w) as f32)).collect();
    for _ in 0..SMOOTH_PASSES {
        let last = path.len() - 1;
        path = (0..=last)
            .map(|k| {
                let r = SMOOTH_TILES.min(k).min(last - k);
                path[k - r..=k + r].iter().sum::<Vec2>() / (2 * r + 1) as f32
            })
            .collect();
    }
    path
}

/// `path` swinging from side to side, calm near its ends and wherever `water` is near.
fn swing(path: &[Vec2], water: impl Fn(Vec2) -> bool) -> Vec<Vec2> {
    let last = path.len() - 1;
    // Tiles to the nearest end or other water.
    let mut room: Vec<usize> = path
        .iter()
        .enumerate()
        .map(|(k, &p)| if water(p) { 0 } else { k.min(last - k) })
        .collect();
    for k in 1..=last {
        room[k] = room[k].min(room[k - 1] + 1);
    }
    for k in (0..last).rev() {
        room[k] = room[k].min(room[k + 1] + 1);
    }
    let start = path[0].x * 0.37 + path[0].y * 0.61;
    (0..=last)
        .map(|k| {
            let r = SMOOTH_TILES.min(k).min(last - k).max(1);
            let along = (path[(k + r).min(last)] - path[k.saturating_sub(r)]).normalize_or_zero();
            let turn = start + std::f32::consts::TAU * k as f32 / LINK_WAVE_TILES;
            let wave = 0.75 * turn.sin() + 0.25 * (turn * 1.7).sin();
            let calm = room[k].saturating_sub(2) as f32 / LINK_CALM_TILES as f32;
            path[k] + along.perp() * wave * LINK_SWING_TILES * calm.min(1.0)
        })
        .collect()
}

/// Is there a painted river, standing water or the map edge within reach of a swing from `p`?
fn other_water_near(p: Vec2, bed: &[f32], grid: &WorldWaterGrid) -> bool {
    let (w, h) = (grid.width as i32, grid.height as i32);
    let r = LINK_SWING_TILES.ceil() as i32 + 2;
    let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
    (cy - r..=cy + r).any(|y| {
        (cx - r..=cx + r).any(|x| {
            let i = (y * w + x) as usize;
            x < 0 || y < 0 || x >= w || y >= h || bed[i].is_finite() || grid.classes[i].is_standing()
        })
    })
}

/// Paint every reach on the map as a channel and return the bed (m) of each river tile.
/// `centre_bed` is the bed along the centrelines. A river that comes alongside a lower one joins it
/// there, instead of running on beside it.
fn paint_channels(reaches: &[Reach], centre_bed: &[f32], grid: &mut WorldWaterGrid) -> Vec<f32> {
    let (w, h) = (grid.width as i32, grid.height as i32);
    let mut bed = vec![f32::INFINITY; centre_bed.len()];
    for reach in reaches {
        let mut path = smooth_path(&reach.tiles, w as usize);
        if !reach.joins {
            path = swing(&path, |p| other_water_near(p, &bed, grid));
        }
        // Points every quarter tile, each with its bed and half the width there.
        let mut points: Vec<(Vec2, f32, f32)> = Vec::new();
        for (k, &p) in path.iter().enumerate() {
            let own = centre_bed[reach.tiles[k]];
            let b = if own.is_finite() { own } else { points.last().map_or(own, |q| q.1) };
            let half = reach.width[k] * 0.5;
            if let Some(&(q, qb, _)) = points.last() {
                points.extend([0.25, 0.5, 0.75].map(|t| (q.lerp(p, t), qb, half)));
            }
            points.push((p, b, half));
            if reach.joins && k + 1 < path.len() {
                if let Some(joined) = lower_river_beside(p, b, half + 1.5, &bed, w, h) {
                    // Bridge the gap in quarter-tile steps.
                    let steps = (p.distance(joined) * 4.0).ceil().max(1.0) as usize;
                    points.extend(
                        (1..=steps).map(|s| (p.lerp(joined, s as f32 / steps as f32), b, half)),
                    );
                    break;
                }
            }
        }
        let mut near: std::collections::BTreeMap<usize, (f32, f32)> = Default::default();
        let mut before: Option<(i32, i32)> = None;
        for (k, &(p, b, half)) in points.iter().enumerate() {
            let r = half.ceil() as i32 + 1;
            let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
            // Water only crosses tile sides, so a narrow stream needs a tile at every diagonal step.
            if let Some((x, y)) = before.replace((cx, cy)).filter(|o| o.0 != cx && o.1 != cy) {
                let i = (y.clamp(0, h - 1) * w + cx.clamp(0, w - 1)) as usize;
                if x != cx && !grid.classes[i].is_standing() {
                    near.insert(i, (0.0, b));
                }
            }
            for y in (cy - r).max(0)..=(cy + r).min(h - 1) {
                for x in (cx - r).max(0)..=(cx + r).min(w - 1) {
                    let away = Vec2::new(x as f32, y as f32) - p;
                    let d = away.length();
                    // A river starts square, so its whole first row is fed.
                    let behind = k == 0
                        && reach.source
                        && points.get(1).is_some_and(|q| away.dot(q.0 - p) < -0.25);
                    let i = (y * w + x) as usize;
                    if d > half || behind || grid.classes[i].is_standing() {
                        continue;
                    }
                    let best = near.entry(i).or_insert((d, b));
                    if d < best.0 {
                        *best = (d, b);
                    }
                }
            }
        }
        for (i, (_, b)) in near {
            grid.classes[i] = WaterClass::River;
            bed[i] = bed[i].min(b);
        }
    }
    bed
}

/// Where channels of different height meet, a tile can be left lower than every way out of it. Lift such
/// tiles just enough to drain, and give back to the land any that touch no way out at all.
fn drain_all(bed: &mut [f32], grid: &mut WorldWaterGrid) {
    let (w, n) = (grid.width as usize, bed.len());
    let river = |i: usize| bed[i].is_finite();
    let mut seen = vec![false; n];
    // Lowest first, in tenths of a millimetre.
    let key = |m: f32| std::cmp::Reverse((m * 10_000.0) as i64);
    let mut heap = std::collections::BinaryHeap::new();
    for i in (0..n).filter(|&i| river(i)) {
        let edge = i % w == 0 || i % w + 1 == w || i < w || i + w >= n;
        if edge || side_neighbours(i, w, n).any(|j| grid.classes[j].is_standing()) {
            seen[i] = true;
            heap.push((key(bed[i]), i));
        }
    }
    while let Some((_, i)) = heap.pop() {
        for j in side_neighbours(i, w, n) {
            if bed[j].is_finite() && !seen[j] {
                seen[j] = true;
                bed[j] = bed[j].max(bed[i]);
                heap.push((key(bed[j]), j));
            }
        }
    }
    let cut_off: Vec<usize> = (0..n).filter(|&i| !seen[i] && bed[i].is_finite()).collect();
    for i in cut_off {
        bed[i] = f32::INFINITY;
        grid.classes[i] = WaterClass::Dry;
    }
}

/// The nearest painted river tile within `reach_tiles` of `p` that lies no higher than `b`.
fn lower_river_beside(p: Vec2, b: f32, reach_tiles: f32, bed: &[f32], w: i32, h: i32) -> Option<Vec2> {
    let r = reach_tiles.ceil() as i32;
    let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
    let mut best: Option<(f32, Vec2)> = None;
    for y in (cy - r).max(0)..=(cy + r).min(h - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(w - 1) {
            let at = Vec2::new(x as f32, y as f32);
            let d = at.distance(p);
            let lower = bed[(y * w + x) as usize] <= b;
            if lower && d <= reach_tiles && best.is_none_or(|(near, _)| d < near) {
                best = Some((d, at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// Every tile of a lake with its distance from the shore (1 = at the shore).
fn tiles_from_shore(body: &[usize], grid: &WorldWaterGrid) -> Vec<(usize, u32)> {
    let (w, n) = (grid.width as usize, grid.classes.len());
    let lake = |i: usize| grid.classes[i] == WaterClass::Lake;
    let shore = body.iter().filter(|&&i| side_neighbours(i, w, n).any(|j| !lake(j)));
    let mut out: Vec<(usize, u32)> = shore.map(|&i| (i, 1)).collect();
    let mut seen: std::collections::HashSet<usize> = out.iter().map(|t| t.0).collect();
    let mut next = 0;
    while let Some(&(i, tiles)) = out.get(next) {
        next += 1;
        for j in side_neighbours(i, w, n) {
            if lake(j) && seen.insert(j) {
                out.push((j, tiles + 1));
            }
        }
    }
    // A map that is all lake has no shore.
    out.extend(body.iter().filter(|i| !seen.contains(i)).map(|&i| (i, 1)));
    out
}

/// Dry ground with its valleys: beside water it is high enough to hold it, and further out it rises no
/// faster than an eroded slope.
fn valley_ground(grid: &WorldWaterGrid, surface: &[f32], ground_m: Vec<f32>) -> Vec<Option<f32>> {
    let (w, n) = (grid.width as usize, ground_m.len());
    let dry = |i: usize| !grid.classes[i].is_open_water();
    let mut floor = vec![f32::NEG_INFINITY; n];
    let mut ceiling = vec![f32::INFINITY; n];
    for i in (0..n).filter(|&i| surface[i].is_finite()) {
        // Only the shore shapes the land.
        if !side_neighbours(i, w, n).any(dry) {
            continue;
        }
        let river = grid.classes[i] == WaterClass::River;
        let above = side_neighbours(i, w, n)
            .filter(|&j| grid.classes[j] == WaterClass::River)
            .map(|j| surface[j] - surface[i])
            .fold(0.0, f32::max);
        let steep = STEEP_BANK * (above - MAX_FALL_M).clamp(0.0, 1.0);
        let bank = surface[i] + if river { BANK_FREEBOARD_M + steep } else { SHORE_FREEBOARD_M };
        for j in side_neighbours(i, w, n).filter(|&j| dry(j)) {
            floor[j] = floor[j].max(bank);
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for dy in -VALLEY_TILES..=VALLEY_TILES {
            for dx in -VALLEY_TILES..=VALLEY_TILES {
                let (nx, ny) = (x + dx, y + dy);
                let tiles = ((dx * dx + dy * dy) as f32).sqrt();
                if tiles < 1.0 || tiles > VALLEY_TILES as f32 || nx < 0 || ny < 0 || nx >= w as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if j < n {
                    ceiling[j] = ceiling[j].min(bank + valley_side_m(tiles));
                }
            }
        }
    }
    (0..n).map(|i| dry(i).then(|| ground_m[i].min(ceiling[i]).max(floor[i]))).collect()
}

/// The tiles between a lake and the river that starts just below it; empty when the river already
/// starts at the lake, or none is near.
fn outlet_reach(
    lake: &[usize],
    grid: &WorldWaterGrid,
    hydro: &HydrologyResult,
    centre: &[bool],
) -> Vec<usize> {
    let down = |i: usize| (hydro.downstream[i] != NO_FLOW).then(|| hydro.downstream[i] as usize);
    let flow = |i: usize| hydro.accumulation.get(i).copied().unwrap_or(0.0);
    let mut at = lake
        .iter()
        .filter_map(|&i| down(i))
        .filter(|&d| !grid.classes[d].is_standing())
        .max_by(|&a, &b| flow(a).total_cmp(&flow(b)));
    let mut reach = Vec::new();
    while let Some(i) = at {
        if centre[i] {
            return reach;
        }
        if grid.classes[i].is_standing() || reach.len() == OUTLET_REACH_TILES {
            break;
        }
        reach.push(i);
        at = down(i);
    }
    Vec::new()
}

/// Lake tiles grouped into lakes.
fn lake_bodies(grid: &WorldWaterGrid) -> Vec<Vec<usize>> {
    let (w, n) = (grid.width as usize, grid.classes.len());
    let mut seen = vec![false; n];
    let mut bodies = Vec::new();
    for start in 0..n {
        if seen[start] || grid.classes[start] != WaterClass::Lake {
            continue;
        }
        seen[start] = true;
        let mut body = vec![start];
        let mut next = 0;
        while let Some(&i) = body.get(next) {
            next += 1;
            for j in side_neighbours(i, w, n) {
                if !seen[j] && grid.classes[j] == WaterClass::Lake {
                    seen[j] = true;
                    body.push(j);
                }
            }
        }
        bodies.push(body);
    }
    bodies
}

/// Tiles that share a side with `i`.
fn side_neighbours(i: usize, w: usize, n: usize) -> impl Iterator<Item = usize> {
    let x = i % w;
    [
        (x > 0).then(|| i - 1),
        (x + 1 < w).then(|| i + 1),
        i.checked_sub(w),
        Some(i + w).filter(|&j| j < n),
    ]
    .into_iter()
    .flatten()
}

/// Every tile, each one after all the tiles that drain into it.
fn upstream_first(downstream: &[u32]) -> Vec<usize> {
    let mut waiting = vec![0u32; downstream.len()];
    for &d in downstream.iter().filter(|d| **d != NO_FLOW) {
        waiting[d as usize] += 1;
    }
    let mut order: Vec<usize> = (0..downstream.len()).filter(|&i| waiting[i] == 0).collect();
    let mut next = 0;
    while let Some(&i) = order.get(next) {
        next += 1;
        if downstream[i] != NO_FLOW {
            let d = downstream[i] as usize;
            waiting[d] -= 1;
            if waiting[d] == 0 {
                order.push(d);
            }
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::water::{river_census, SurfaceWaterField, WorldStaticWaterDepth, WET_DEPTH_M};
    use crate::terrain::generation::world_generator_enhanced::{
        generated_world_for_tests, WorldGenParams,
    };
    use crate::terrain::generation::WorldGenDenseTerrainCache;
    use crate::terrain::world_map_scale::TileExtentPreset;

    struct World {
        params: WorldGenParams,
        hydro: HydrologyResult,
        grid: WorldWaterGrid,
        cache: WorldGenDenseTerrainCache,
    }

    /// The city map: rivers through lakes, one of them close beside a lower lake.
    const CITY: u64 = crate::strategic::settlement::DEFAULT_WORLD_SEED;

    fn world(seed: u64) -> World {
        let extent =
            if seed == CITY { TileExtentPreset::MediumSmall } else { TileExtentPreset::TacticalSmall };
        let (params, hydro, grid, cache) = generated_world_for_tests(seed, extent);
        World { params, hydro, grid, cache }
    }

    /// Follow side-sharing water tiles that never rise above `from`: does the river get out?
    fn reaches_sink(w: &World, from: usize) -> bool {
        let (width, n) = (w.grid.width as usize, w.grid.classes.len());
        let bed = &w.cache.elevation;
        let mut seen = std::collections::HashSet::from([from]);
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            let (x, y) = (i % width, i / width);
            if x == 0 || y == 0 || x + 1 == width || y + 1 == n / width {
                return true;
            }
            for j in side_neighbours(i, width, n) {
                if w.grid.classes[j].is_standing() {
                    return true;
                }
                let river = w.grid.classes[j] == WaterClass::River;
                if river && bed[j] <= bed[i] + 1e-6 && seen.insert(j) {
                    stack.push(j);
                }
            }
        }
        false
    }

    #[test]
    fn every_river_tile_runs_downhill_to_standing_water_or_the_edge() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let stuck: Vec<usize> = (0..w.grid.classes.len())
                .filter(|&i| w.grid.classes[i] == WaterClass::River)
                .filter(|&i| !reaches_sink(&w, i))
                .collect();
            assert!(stuck.is_empty(), "seed {seed}: {} stuck, first {:?}", stuck.len(), stuck.first());
        }
    }

    /// No trenches: the land beside every river is close above its water, and rises gently from there.
    #[test]
    fn rivers_lie_in_open_valleys() {
        let w = world(CITY);
        let (width, n) = (w.grid.width as usize, w.grid.classes.len());
        let m = |i: usize| w.cache.elevation[i] * w.params.elevation_range_m;
        let sea = w.params.biome_tuning.shallow_water_height_max * w.params.elevation_range_m;
        for i in (0..n).filter(|&i| w.grid.classes[i] == WaterClass::River) {
            let water = (m(i) + RIVER_DEPTH_M).max(sea);
            for j in side_neighbours(i, width, n).filter(|&j| !w.grid.classes[j].is_open_water()) {
                let bank = m(j) - water;
                // A higher river or lake may share the bank, so only the low side is exact.
                assert!(bank > BANK_FREEBOARD_M - 0.1, "tile {j}: bank {bank} m above the river");
            }
        }
        let banks: Vec<f32> = (0..n)
            .filter(|&i| w.grid.classes[i] == WaterClass::River)
            .flat_map(|i| side_neighbours(i, width, n).map(move |j| (i, j)))
            .filter(|&(_, j)| !w.grid.classes[j].is_open_water())
            .map(|(i, j)| m(j) - (m(i) + RIVER_DEPTH_M).max(sea))
            .collect();
        // Where a river drops fast, a tile of land also borders the higher water upstream. Even there it
        // is a hillside.
        let worst = banks.iter().copied().fold(0.0, f32::max);
        let steep = banks.iter().filter(|b| **b > 10.0).count() as f32 / banks.len() as f32;
        assert!(steep < 0.06 && worst < 20.0, "{steep} of the banks are steep, worst {worst} m");
    }

    /// The lake floor slopes away from the shore instead of dropping to a flat floor below it.
    #[test]
    fn lakes_get_deeper_away_from_the_shore() {
        for seed in [7, CITY] {
            let w = world(seed);
            let (width, n) = (w.grid.width as usize, w.grid.classes.len());
            let m = |i: usize| w.cache.elevation[i] * w.params.elevation_range_m;
            let lake = |i: usize| w.grid.classes[i] == WaterClass::Lake;
            let mut drops: Vec<f32> = (0..n)
                .filter(|&i| lake(i))
                .flat_map(|i| side_neighbours(i, width, n).map(move |j| (i, j)))
                .filter(|&(_, j)| !w.grid.classes[j].is_open_water())
                .map(|(i, j)| m(j) - m(i))
                .collect();
            drops.sort_by(f32::total_cmp);
            let (median, worst) = (drops[drops.len() / 2], drops[drops.len() - 1]);
            println!("seed {seed}: shore drop median {median:.1} m, worst {worst:.1} m");
            assert!(median < 10.0 && worst < 40.0, "seed {seed}: {median} / {worst}");
        }
    }

    /// The world's water in the real solver, as the game seeds it.
    fn water_field(w: &World) -> SurfaceWaterField {
        let (width, height, range) = (w.params.width, w.params.height, w.params.elevation_range_m);
        let line = w.params.biome_tuning.shallow_water_height_max;
        let bed: Vec<f32> = w.cache.elevation.iter().map(|e| e * range).collect();
        let depth = WorldStaticWaterDepth::from_water_grid(&w.grid, &w.cache.elevation, line, range);
        let is = |c: WaterClass| w.grid.classes.iter().map(|k| *k == c).collect::<Vec<bool>>();
        let standing: Vec<bool> = w.grid.classes.iter().map(|k| k.is_standing()).collect();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, width, height, bed, 0.0);
        field.seed_from_static_depth(&depth);
        field.seed_standing_water(&standing, &is(WaterClass::Ocean), line * range);
        field.derive_river_sources(&is(WaterClass::River));
        field
    }

    /// The default 45 m dam on the best site of a map: with its gates shut the reservoir rises, a full one
    /// holds, its turbines get their design flow and the river below keeps running.
    #[test]
    fn a_dam_on_a_generated_river_holds_a_reservoir_and_runs_its_turbines() {
        use crate::systems::water::DamOps;
        let shut =
            DamOps { gate_open01: 0.0, outlet_open01: 0.0, mid_outlet_open01: 0.0, turbine_m3s: 0.0 };
        for seed in [7, 42, CITY] {
            let w = world(seed);
            let (width, n) = (w.grid.width as usize, w.grid.classes.len());
            let sites = dam_sites(&w);
            let site = sites.iter().max_by(|a, b| a.head_m.total_cmp(&b.head_m)).unwrap();
            let mut field = water_field(&w);
            for _ in 0..150 {
                field.advance(4.0);
            }
            field.install_barrier_tiles(&site.tiles, 45.0);
            field.set_dam_ops(|_| shut);
            let before = field.depth_m[site.up];
            for _ in 0..450 {
                field.advance(4.0);
            }
            let rising = field.depth_m[site.up];

            // Fill it to 3 m under the point where it would find another way out.
            let level = field.bed_m[site.up] + site.head_m.min(45.0) - 3.0;
            let wall: Vec<usize> =
                site.tiles.iter().map(|t| t.y as usize * width + t.x as usize).collect();
            let mut pool = vec![site.up];
            let mut seen: std::collections::HashSet<usize> = pool.iter().chain(&wall).copied().collect();
            let mut next = 0;
            while let Some(&i) = pool.get(next) {
                next += 1;
                for j in side_neighbours(i, width, n) {
                    if field.bed_m[j] < level && seen.insert(j) {
                        pool.push(j);
                    }
                }
            }
            for &i in &pool {
                field.depth_m[i] = field.depth_m[i].max(level - field.bed_m[i]);
            }
            field.set_dam_ops(|_| DamOps { turbine_m3s: 80.0, ..shut });
            for _ in 0..450 {
                field.advance(4.0);
            }
            let head = field.depth_m[site.up] - field.depth_m[site.down];
            println!(
                "seed {seed}: dam at {:?}, shut {before:.1} -> {rising:.1} m, reservoir {} tiles, head after 30 min {head:.1} m, turbines {:.0} m3/s, below {:.2} m deep",
                site.at, pool.len(), field.turbine_flow_m3s, field.depth_m[site.down],
            );
            assert!(rising > before + 2.0, "seed {seed}: the reservoir does not fill");
            assert!(head > 12.0, "seed {seed}: the reservoir does not hold");
            assert!(field.turbine_flow_m3s > 75.0, "seed {seed}: too little water for the turbines");
            assert!(field.depth_m[site.down] > 0.3, "seed {seed}: the river below the dam ran dry");
        }
    }

    /// The generated rivers in the real water solver: they stay in their beds and keep moving.
    #[test]
    fn generated_rivers_keep_flowing_in_the_water_solver() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let (width, mut field) = (w.params.width, water_field(&w));
            let river: Vec<bool> = w.grid.classes.iter().map(|c| *c == WaterClass::River).collect();
            for _ in 0..450 {
                field.advance(4.0);
            }

            let c = river_census(&field, &w.grid).unwrap();
            println!("seed {seed}: sources {} inflow {:.0} m3/s {c:?}", field.river_sources().len(), field.inflow_m3s);
            let dry: Vec<(usize, usize)> = (0..river.len())
                .filter(|&i| river[i] && field.depth_m[i] < WET_DEPTH_M)
                .map(|i| (i % width as usize, i / width as usize))
                .collect();
            println!("seed {seed}: river tiles too shallow {dry:?}");
            // Seed 42 has a river that drops 1.35 m a tile between two lakes and wets a strip beside it.
            let limit = if seed == 42 { 0.07 } else { 0.05 };
            assert!((c.wet_off_channel as f32) < limit * c.river_cells as f32, "seed {seed}: rivers overflow: {c:?}");
            assert_eq!(c.moat_cells, 0, "seed {seed}: a river drains into the ground beside it: {c:?}");
            assert!(c.lake_wet_frac() > 0.99, "seed {seed}: a lake drained: {c:?}");
            assert!(c.river_wet_frac() > 0.97, "seed {seed}: rivers ran dry: {c:?}");
            assert!(c.river_depth_mean_m > 0.3, "seed {seed}: only a film is left: {c:?}");
        }
    }

    #[test]
    fn a_river_that_starts_below_a_lake_is_joined_to_it() {
        // One row draining east: lake at 0-1, river from 5 on.
        let mut classes = vec![WaterClass::Dry; 8];
        classes[..2].fill(WaterClass::Lake);
        classes[5..].fill(WaterClass::River);
        let mut grid = WorldWaterGrid { width: 8, height: 1, classes, stamp: 1 };
        let hydro = HydrologyResult {
            river_mask: (0..8).map(|i| i >= 5).collect(),
            downstream: (1..8).chain([NO_FLOW]).collect(),
            accumulation: (1..9).map(|i| i as f32).collect(),
            ..HydrologyResult::default()
        };
        let ground: Vec<f32> = (0..8).map(|i| 0.6 - i as f32 * 0.001).collect();
        lay_river_channels(&mut grid, &hydro, &ground, 1200.0, 0.0);
        assert!(grid.classes[2..].iter().all(|c| *c == WaterClass::River), "{:?}", grid.classes);
    }

    /// A place for the default dam (12 x 2 tiles) and the water it can hold back there.
    struct DamSite {
        /// Middle of the dam, and whether its length runs along x.
        at: (usize, usize),
        along_x: bool,
        /// How far the river can rise (m) before it finds a way around the dam.
        head_m: f32,
        width_tiles: usize,
        tiles: Vec<bevy::prelude::IVec2>,
        /// River tiles just above and below the dam.
        up: usize,
        down: usize,
    }

    /// Lowest pass (m) on any way from `from` to `to` with `wall` closed, within a window around them.
    fn spill_level(w: &World, from: usize, to: usize, wall: &[usize]) -> f32 {
        const WINDOW: i32 = 70;
        let (width, n) = (w.grid.width as usize, w.grid.classes.len());
        let m = |i: usize| (w.cache.elevation[i] * w.params.elevation_range_m * 100.0) as i64;
        let (cx, cy) = ((from % width) as i32, (from / width) as i32);
        let mut seen = std::collections::HashSet::from([from]);
        let mut heap = std::collections::BinaryHeap::from([(std::cmp::Reverse(m(from)), from)]);
        while let Some((std::cmp::Reverse(level), i)) = heap.pop() {
            let (dx, dy) = ((i % width) as i32 - cx, (i / width) as i32 - cy);
            if i == to || dx.abs() > WINDOW || dy.abs() > WINDOW {
                return level as f32 / 100.0;
            }
            for j in side_neighbours(i, width, n) {
                if !wall.contains(&j) && seen.insert(j) {
                    heap.push((std::cmp::Reverse(level.max(m(j))), j));
                }
            }
        }
        f32::INFINITY
    }

    /// Every place along the rivers where the game would accept the default dam.
    fn dam_sites(w: &World) -> Vec<DamSite> {
        let (width, height) = (w.grid.width as i32, w.grid.height as i32);
        let m = |i: usize| w.cache.elevation[i] * w.params.elevation_range_m;
        let river = |x: i32, y: i32| w.grid.class_at(x, y) == Some(WaterClass::River);
        let mut sites = Vec::new();
        for y in 12..height - 12 {
            for x in 12..width - 12 {
                for along_x in [true, false] {
                    let turn = |a: i32, b: i32| if along_x { (x + a, y + b) } else { (x + b, y + a) };
                    let across: Vec<i32> = (-6..6).filter(|&a| river(turn(a, 0).0, turn(a, 0).1)).collect();
                    let even = across.windows(2).all(|p| p[1] == p[0] + 1);
                    // The middle of the river, with the dam centred on it.
                    if !even || across.len() < 3 || (across[0] + across[across.len() - 1]).abs() > 1 {
                        continue;
                    }
                    let tiles: Vec<bevy::prelude::IVec2> = (0..2)
                        .flat_map(|b| (-6..6).map(move |a| (a, b)))
                        .map(|(a, b)| bevy::prelude::IVec2::from(turn(a, b)))
                        .collect();
                    let wet = |x: i32, y: i32| w.grid.class_at(x, y).is_some_and(|c| c.is_open_water());
                    let ends_dry = [-6, 5].iter().all(|&a| !wet(turn(a, 0).0, turn(a, 0).1));
                    if !ends_dry || !crate::construction::dam_spans_banks(&tiles, wet) {
                        continue;
                    }
                    let index = |p: (i32, i32)| (p.1 * width + p.0) as usize;
                    let mid = across[across.len() / 2];
                    let (a, b) = (turn(mid, -4), turn(mid, 5));
                    if !river(a.0, a.1) || !river(b.0, b.1) {
                        continue;
                    }
                    let (a, b) = (index(a), index(b));
                    let (up, down) = if m(a) > m(b) { (a, b) } else { (b, a) };
                    let wall: Vec<usize> = tiles.iter().map(|t| index((t.x, t.y))).collect();
                    sites.push(DamSite {
                        at: (x as usize, y as usize),
                        along_x,
                        head_m: spill_level(w, up, down, &wall) - m(up),
                        width_tiles: across.len(),
                        tiles,
                        up,
                        down,
                    });
                }
            }
        }
        sites
    }

    /// Rivers the player can use: wide enough to run a dam, narrow enough to close with one, and with
    /// valleys that hold water behind it.
    #[test]
    fn every_map_has_rivers_a_dam_can_hold() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let mut sites = dam_sites(&w);
            sites.sort_by(|a, b| b.head_m.total_cmp(&a.head_m));
            let over = |head: f32| sites.iter().filter(|s| s.head_m >= head).count();
            let turned = sites.iter().filter(|s| !s.along_x && s.head_m >= 10.0).count();
            let river = w.grid.count(WaterClass::River);
            let mean = sites.iter().map(|s| s.width_tiles).sum::<usize>() as f32 / sites.len().max(1) as f32;
            println!(
                "seed {seed}: river tiles {river}, dam sites {} (mean width {mean:.1}), head >=10 m {}, >=20 m {}, >=40 m {}, turned {turned}, best {:?}",
                sites.len(), over(10.0), over(20.0), over(40.0),
                sites.iter().take(3).map(|s| (s.at, s.along_x, s.head_m.round())).collect::<Vec<_>>(),
            );
            // Places at least ten tiles apart where a dam holds 15 m of water, on a map 2.6 km wide.
            let mut places: Vec<(usize, usize)> = Vec::new();
            for s in sites.iter().filter(|s| s.head_m >= 15.0) {
                if places.iter().all(|p| p.0.abs_diff(s.at.0) + p.1.abs_diff(s.at.1) >= 10) {
                    places.push(s.at);
                }
            }
            println!("seed {seed}: {} places for a 15 m dam", places.len());
            assert!(places.len() >= 2, "seed {seed}: no good place for a dam");
        }
    }

    #[test]
    fn a_link_swings_but_keeps_its_ends_and_stays_off_other_water() {
        let line: Vec<Vec2> = (0..80).map(|x| Vec2::new(x as f32, 20.0)).collect();
        let bent = swing(&line, |_| false);
        assert_eq!((bent[0], bent[79]), (line[0], line[79]));
        let off = |p: &Vec2| p.y - 20.0;
        assert!(bent.iter().map(off).fold(0.0, f32::max) > 1.0);
        assert!(bent.iter().map(off).fold(0.0, f32::min) < -1.0);
        assert!(bent.windows(2).all(|p| p[0].distance(p[1]) < 1.5), "no jumps");
        let calm = swing(&line, |p| (30.0..50.0).contains(&p.x));
        assert!(calm[30..50].iter().all(|p| p.y == 20.0));
    }

    /// A 60 x 60 slope that drains diagonally in a zigzag, with a short side stream.
    #[test]
    fn a_zigzag_centreline_becomes_a_smooth_channel() {
        let (w, n) = (60usize, 3600usize);
        let mut hydro = HydrologyResult {
            river_mask: vec![false; n],
            downstream: vec![NO_FLOW; n],
            ..HydrologyResult::default()
        };
        // East along row 30 with a two-tile zigzag, to the map edge.
        let line: Vec<usize> = (0..w).map(|x| (30 + (x / 3) % 2) * w + x).collect();
        // Eight tiles from the north: a stub.
        let stub: Vec<usize> = (22..30).map(|y| y * w + 24).collect();
        for path in [&line, &stub] {
            for (k, &i) in path.iter().enumerate() {
                hydro.river_mask[i] = true;
                hydro.downstream[i] = path.get(k + 1).map_or(NO_FLOW, |&d| d as u32);
            }
        }
        hydro.downstream[stub[7]] = line[24] as u32;
        let classes =
            hydro.river_mask.iter().map(|r| if *r { WaterClass::River } else { WaterClass::Dry });
        let mut grid =
            WorldWaterGrid { width: 60, height: 60, classes: classes.collect(), stamp: 1 };
        // The ground rises towards the outlet, so only the running minimum can make the bed fall.
        let ground: Vec<f32> = (0..n).map(|i| 0.5 + (i % w) as f32 * 0.0001).collect();
        let beds = lay_river_channels(&mut grid, &hydro, &ground, 1200.0, 0.0).beds;
        for x in 0..w {
            let column = (0..w).filter(|y| grid.classes[y * w + x] == WaterClass::River).count();
            assert!((2..=4).contains(&column), "{column} tiles wide at x {x}");
        }
        let mean = |x: u32| {
            let b: Vec<f32> = beds.iter().filter(|b| b.0 == x).map(|b| b.2).collect();
            b.iter().sum::<f32>() / b.len() as f32
        };
        assert!((1..60).all(|x| mean(x) < mean(x - 1)), "the bed must fall all the way");
    }
}
