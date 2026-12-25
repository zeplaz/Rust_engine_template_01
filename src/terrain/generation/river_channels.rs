//! River channels the water simulation can run in.
//!
//! [`super::river_template`] draws one network of rivers and lakes for the whole map. This pass digs it:
//! smooth channels that widen with their water and open out at the mouth, a bed that falls all the way to the
//! lake, the sea or the map edge, and banks that hold the water.
//!
//! Sizes follow what stands on a river. A tile is 16 m. The water system feeds each stream up to 60 m3/s,
//! and a dam's turbines take up to 120 m3/s, so a dam belongs below a junction. A dam is 12 tiles long and
//! needs a dry tile at both ends, also where the river crosses it at an angle: the largest river is 7 tiles
//! (112 m) wide, and narrower where it cuts through a ridge. Bridges reach 150 m (trestle) to 1000 m.

use bevy::prelude::Vec2;

use super::hydrology::{HydrologyResult, NO_FLOW};
pub use super::river_template::RiverWish;
use super::river_template::{draw_template, Template};
use super::water_class::{WaterClass, WorldWaterGrid};
use crate::systems::water::RIVER_DEPTH_M;

/// River water stands this far below its banks (m): full, with room for a flood.
const BANK_FREEBOARD_M: f32 = 3.0;
/// Lake shores are low (m above the water).
const SHORE_FREEBOARD_M: f32 = 2.0;
/// One in so many tiles of a lake's shore may lie lower than the lake, and is raised to hold it.
const LOW_SHORE: usize = 8;
/// Bed below the ground at the centreline (m).
const CHANNEL_CUT_M: f32 = RIVER_DEPTH_M + BANK_FREEBOARD_M;
/// Least fall of the bed per tile (m).
const MIN_FALL_M: f32 = 0.02;
/// Most fall of the bed per tile (m), 5 %: where the ground drops faster the river has cut a valley
/// into it, instead of falling over every step in the hillside.
const MAX_FALL_M: f32 = 0.8;
/// The same for a hill stream.
const STREAM_FALL_M: f32 = 1.0;
/// Width (tiles) of a stream at its head and of the largest river.
const HEAD_WIDTH_TILES: f32 = 1.5;
const MAX_WIDTH_TILES: f32 = 7.0;
/// Width (tiles) of a river that carries the water of one spring; it grows with this power of the water.
const SPRING_WIDTH_TILES: f32 = 3.2;
const WIDTH_POWER: f32 = 0.6;
/// A river that falls faster than this (m per tile, over so many tiles) runs narrower and stays deep.
const GENTLE_FALL_M: f32 = 0.2;
const STEEP_POWER: f32 = 0.5;
const SLOPE_TILES: usize = 8;
/// A river with less water than this (springs) is a hill stream. Any other keeps at least this share of its
/// width on moderate slopes; the share fades to nothing over this last part (m) of [`STREAM_FALL_M`].
const STREAM_SPRINGS: f32 = 1.0;
const STEEP_SHARE: f32 = 0.78;
const STEEP_FADE_M: f32 = 0.4;
/// Rounds of evening out the bed along a river: no steps with still pools between them.
const GRADE_ROUNDS: usize = 40;
/// Beds are worked out this many times, until both outlets of a shared lake lie at one level.
const BED_PASSES: usize = 4;
/// A river leaves its spring this much narrower, and has its full width after so many tiles.
const HEAD_SHARE: f32 = 0.75;
const HEAD_TILES: f32 = 10.0;
/// The last tiles before standing water, over which a river opens out to 1.7 times its width.
const MOUTH_TILES: f32 = 12.0;
/// A bend is averaged over this many tiles each way, [`SMOOTH_PASSES`] times.
const SMOOTH_TILES: usize = 4;
const SMOOTH_PASSES: usize = 2;
/// A river ends where it touches one that lies no more than this (m) lower.
const JOIN_DROP_M: f32 = 2.0;
/// Banks stand this much higher (m) for every m per tile a river falls beyond the second value, up to the third:
/// fast water climbs the outside of a bend.
const STEEP_BANK: (f32, f32, f32) = (4.0, 0.5, 2.0);
/// Valley sides are graded this many tiles out from the water.
const VALLEY_TILES: i32 = 8;

/// Width (tiles) of a river on gentle ground that carries the water of so many springs.
pub(super) fn width_tiles(springs: f32) -> f32 {
    (SPRING_WIDTH_TILES * springs.max(0.0).powf(WIDTH_POWER)).clamp(HEAD_WIDTH_TILES, MAX_WIDTH_TILES)
}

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
    /// Centrelines `(x, y)`, each from its start or a junction down.
    pub courses: Vec<Vec<(u32, u32)>>,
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

/// Draw the rivers of a map in `grid` and work out their beds and the valleys around them. The rivers the
/// hydrology put there go back to land.
#[must_use]
pub fn lay_river_channels(
    grid: &mut WorldWaterGrid,
    hydro: &HydrologyResult,
    elevation: &[f32],
    elevation_range_m: f32,
    sea_level_m: f32,
    wish: RiverWish,
) -> RiverChannels {
    let n = grid.classes.len();
    if grid.width == 0 || hydro.river_mask.len() != n || elevation.len() != n {
        return RiverChannels::default();
    }
    let ground_m: Vec<f32> = elevation.iter().map(|e| e * elevation_range_m).collect();
    // The hydrology's own tiles go back to land.
    let mut released = vec![false; n];
    for (class, released) in grid.classes.iter_mut().zip(&mut released) {
        if *class == WaterClass::River {
            *class = WaterClass::Dry;
            *released = true;
        }
    }
    let template = draw_template(grid, hydro, &ground_m, wish);
    dig_channels(grid, template, &ground_m, &released, sea_level_m)
}

/// Dig the rivers of `template`. `released` land may not lie under the sea line.
fn dig_channels(
    grid: &mut WorldWaterGrid,
    template: Template,
    ground_m: &[f32],
    released: &[bool],
    sea_level_m: f32,
) -> RiverChannels {
    let w = grid.width as usize;
    let n = grid.classes.len();
    let ground = |i: usize| ground_m[i];
    let Template { centre, downstream, flow, shared } = template;
    let lakes = lake_bodies(grid);
    let order = upstream_first(&downstream);
    let mut from_lake = lake_outlets(&centre, grid, &downstream);
    for &(top, _) in &shared {
        from_lake[top] = true;
    }

    // A lake does not stand above its own shore: highest bed (m) of the river that leaves it.
    let mut shore = vec![f32::INFINITY; n];
    for body in &lakes {
        let rim = body.iter().flat_map(|&i| side_neighbours(i, w, n)).filter(|&j| !grid.classes[j].is_open_water());
        let mut rim: Vec<f32> = rim.map(ground).collect();
        rim.sort_by(f32::total_cmp);
        if let Some(low) = rim.get(rim.len() / LOW_SHORE) {
            for &i in body {
                shore[i] = low - SHORE_FREEBOARD_M - RIVER_DEPTH_M;
            }
        }
    }

    let (mut bed, mut outlet) = (vec![f32::INFINITY; n], vec![f32::NEG_INFINITY; n]);
    // Highest bed of the first tile below a shared lake.
    let mut cap = vec![f32::INFINITY; n];
    for _ in 0..BED_PASSES {
        // Beds along the centrelines, upstream tiles first. A lake stands at the level of its outlet, and that
        // lies no higher than its shore or any river that enters it.
        bed.fill(f32::INFINITY);
        let mut limit = cap.clone();
        for &i in &order {
            if !centre[i] {
                if grid.classes[i] == WaterClass::Lake && downstream[i] != NO_FLOW {
                    let d = downstream[i] as usize;
                    limit[d] = limit[d].min(limit[i]).min(shore[i]);
                }
                continue;
            }
            bed[i] = (ground(i) - CHANNEL_CUT_M).min(limit[i]);
            if downstream[i] != NO_FLOW {
                let d = downstream[i] as usize;
                limit[d] = limit[d].min(bed[i] - MIN_FALL_M);
            }
        }

        grade_beds(&mut bed, &order, &downstream, &from_lake);

        // A lake stands at the bed of the river that leaves it. A river that enters it may not lie lower,
        // or the lake would settle into that river and its own outlet would run dry.
        let lake_top = lake_tops(&centre, &from_lake, &downstream, &order, &bed);
        outlet.fill(f32::NEG_INFINITY);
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
                    let steepest = if flow[i] < STREAM_SPRINGS { STREAM_FALL_M } else { MAX_FALL_M };
                    bed[i] = bed[i].min(below + steepest.max(spread)).max(below + MIN_FALL_M);
                }
            } else if grid.classes[i] == WaterClass::Lake {
                outlet[i] = below;
            }
        }
        for &(top, lake) in &shared {
            let down = |&i: &usize| Some(downstream[i] as usize).filter(|_| downstream[i] != NO_FLOW);
            let Some(first) = std::iter::successors(Some(lake), down).find(|&i| centre[i]) else { continue };
            let level = bed[top].min(bed[first]);
            (cap[top], cap[first]) = (level, level);
        }
    }

    let centre_bed = bed;
    let width = |i: usize| {
        // Fall per tile over the next stretch of this river.
        let next = |&j: &usize| Some(downstream[j] as usize).filter(|&d| downstream[j] != NO_FLOW && centre[d]);
        let (tiles, last) =
            std::iter::successors(Some(i), next).take(SLOPE_TILES + 1).enumerate().last().unwrap_or((0, i));
        let fall_m = (centre_bed[i] - centre_bed[last]).max(0.0) / tiles.max(1) as f32;
        let steep = (GENTLE_FALL_M / fall_m.max(GENTLE_FALL_M)).powf(STEEP_POWER);
        let share = STEEP_SHARE * ((STREAM_FALL_M - fall_m) / STEEP_FADE_M).clamp(0.0, 1.0);
        let steep = if flow[i] >= STREAM_SPRINGS { steep.max(share) } else { steep };
        (width_tiles(flow[i]) * steep).max(HEAD_WIDTH_TILES)
    };
    // A spring lake has no river above it.
    let spring: Vec<bool> = (0..n).map(|i| from_lake[i] && flow[i] <= STREAM_SPRINGS).collect();
    let reaches = reaches(&centre, grid, &from_lake, &spring, &downstream, &order, width);
    let mut bed = paint_channels(&reaches, &centre_bed, grid);
    drain_all(&mut bed, grid);
    // Land that is no longer river may not lie under the sea line, or it would be drawn as water.
    let ground = |i: usize| {
        let g = ground_m[i];
        if released[i] { g.max(sea_level_m + SHORE_FREEBOARD_M) } else { g }
    };

    // Water surface of every water tile. A lake with no river leaving it is full to its rim.
    let mut surface: Vec<f32> = (0..n)
        .map(|i| match grid.classes[i] {
            WaterClass::Ocean => sea_level_m,
            _ => (bed[i] + RIVER_DEPTH_M).max(sea_level_m),
        })
        .collect();
    let mut lake_bed = vec![None; n];
    for body in lakes {
        let out = body.iter().map(|&i| outlet[i]).fold(f32::NEG_INFINITY, f32::max);
        let rim = || body.iter().flat_map(|&i| side_neighbours(i, w, n)).filter(|&j| {
            !grid.classes[j].is_open_water()
        });
        let low = rim().map(ground).fold(f32::INFINITY, f32::min) - SHORE_FREEBOARD_M;
        let level = if out.is_finite() {
            out + RIVER_DEPTH_M
        } else if low.is_finite() {
            low
        } else {
            // No shore at all: it stands with the lowest water beside it.
            let beside = body.iter().flat_map(|&i| side_neighbours(i, w, n)).map(|j| surface[j]);
            let beside = beside.fold(f32::INFINITY, f32::min);
            if beside.is_finite() { beside } else { sea_level_m }
        };
        for (i, tiles) in tiles_from_shore(&body, grid) {
            surface[i] = level;
            lake_bed[i] = Some(ground(i).min(level - lake_depth_m(tiles)));
        }
    }
    let mut land_m = valley_ground(grid, &surface, (0..n).map(ground).collect());
    fill_hollows(grid, &surface, &mut land_m);
    for (land, bed) in land_m.iter_mut().zip(lake_bed) {
        *land = land.or(bed);
    }

    RiverChannels {
        beds: (0..n)
            .filter(|&i| bed[i].is_finite())
            .map(|i| ((i % w) as u32, (i / w) as u32, bed[i]))
            .collect(),
        land_m,
        courses: reaches
            .iter()
            .map(|r| r.tiles.iter().map(|&i| ((i % w) as u32, (i / w) as u32)).collect())
            .collect(),
    }
}

/// A stretch of river between a source, a junction and the water it ends in.
#[derive(Clone, Debug)]
struct Reach {
    /// Centreline tiles, downstream order. The last one belongs to the next reach or to standing water.
    tiles: Vec<usize>,
    /// The course through them with its corners rounded off, one point for each tile.
    path: Vec<Vec2>,
    /// Width of the river (tiles) at each of them.
    width: Vec<f32>,
    /// Nothing flows in at the top.
    source: bool,
}

/// Even out the fall of every river. Lake outlets, heads and river ends keep their level.
fn grade_beds(bed: &mut [f32], order: &[usize], downstream: &[u32], from_lake: &[bool]) {
    let centre = |bed: &[f32], i: usize| bed[i].is_finite();
    // The higher feeder of a junction is a tributary; the river itself comes from the lower one.
    let mut above = vec![usize::MAX; bed.len()];
    for &i in order.iter().filter(|&&i| centre(bed, i) && downstream[i] != NO_FLOW) {
        let d = downstream[i] as usize;
        if centre(bed, d) && (above[d] == usize::MAX || bed[i] < bed[above[d]]) {
            above[d] = i;
        }
    }
    let inner: Vec<(usize, usize, usize)> = order
        .iter()
        .filter(|&&i| above[i] != usize::MAX && !from_lake[i] && downstream[i] != NO_FLOW)
        .map(|&i| (i, above[i], downstream[i] as usize))
        .filter(|&(_, _, d)| centre(bed, d))
        .collect();
    let mut next = bed.to_vec();
    for _ in 0..GRADE_ROUNDS {
        for &(i, up, down) in &inner {
            next[i] = (bed[up] + bed[i] + bed[down]) / 3.0;
        }
        bed.copy_from_slice(&next);
    }
    // A tributary still comes in from above.
    for &i in order.iter().rev().filter(|&&i| downstream[i] != NO_FLOW) {
        let d = downstream[i] as usize;
        if bed[i].is_finite() && bed[d].is_finite() {
            bed[i] = bed[i].max(bed[d] + MIN_FALL_M);
        }
    }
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
    outlet: &[bool],
    downstream: &[u32],
    order: &[usize],
    bed: &[f32],
) -> Vec<Option<(f32, u32)>> {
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

/// Every reach, downstream ones first. `width` grows with the water a tile carries, so a river widens on its way, and more below a junction.
fn reaches(
    centre: &[bool],
    grid: &WorldWaterGrid,
    outlet: &[bool],
    spring: &[bool],
    downstream: &[u32],
    order: &[usize],
    width: impl Fn(usize) -> f32,
) -> Vec<Reach> {
    let fed = feeders(centre, downstream);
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
            let head = |k: usize| {
                let grown = (k as f32 / HEAD_TILES).min(1.0);
                if spring[i] { HEAD_SHARE + (1.0 - HEAD_SHARE) * grown } else { 1.0 }
            };
            // The last tile belongs to the next water, so it does not set this river's width.
            let own = |k: usize| width(tiles[k.min(last.saturating_sub(1))]) * mouth(k) * head(k);
            let raw: Vec<f32> = (0..=last).map(own).collect();
            let width = (0..=last)
                .map(|k| {
                    let near = &raw[k.saturating_sub(SMOOTH_TILES)..=(k + SMOOTH_TILES).min(last)];
                    near.iter().sum::<f32>() / near.len() as f32
                })
                .collect();
            let path = smooth_path(&tiles, grid.width as usize);
            Reach { tiles, path, width, source: fed[i] == 0 && !outlet[i] }
        })
        .collect()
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

/// Paint every reach on the map as a channel and return the bed (m) of each river tile.
/// `centre_bed` is the bed along the centrelines. A river that comes alongside a lower one joins it
/// there, instead of running on beside it.
fn paint_channels(reaches: &[Reach], centre_bed: &[f32], grid: &mut WorldWaterGrid) -> Vec<f32> {
    let (w, h) = (grid.width as i32, grid.height as i32);
    let mut bed = vec![f32::INFINITY; centre_bed.len()];
    for reach in reaches {
        let path = &reach.path;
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
            if k + 1 < path.len() {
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

/// The nearest painted river tile within `reach_tiles` of `p` that lies at `b` or just below.
fn lower_river_beside(p: Vec2, b: f32, reach_tiles: f32, bed: &[f32], w: i32, h: i32) -> Option<Vec2> {
    let r = reach_tiles.ceil() as i32;
    let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
    let mut best: Option<(f32, Vec2)> = None;
    for y in (cy - r).max(0)..=(cy + r).min(h - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(w - 1) {
            let at = Vec2::new(x as f32, y as f32);
            let d = at.distance(p);
            let lower = (b - JOIN_DROP_M..=b).contains(&bed[(y * w + x) as usize]);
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
    // The coast keeps its shape.
    for i in (0..n).filter(|&i| surface[i].is_finite() && grid.classes[i] != WaterClass::Ocean) {
        // Only the shore shapes the land.
        if !side_neighbours(i, w, n).any(dry) {
            continue;
        }
        let river = grid.classes[i] == WaterClass::River;
        let above = side_neighbours(i, w, n)
            .filter(|&j| grid.classes[j] == WaterClass::River)
            .map(|j| surface[j] - surface[i])
            .fold(0.0, f32::max);
        let steep = STEEP_BANK.0 * (above - STEEP_BANK.1).clamp(0.0, STEEP_BANK.2 - STEEP_BANK.1);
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

/// Fill the hollows beside rivers to where they would run over, as floods do with their silt. Water that comes
/// over a bank then runs back to the river instead of making a pool.
fn fill_hollows(grid: &WorldWaterGrid, surface: &[f32], land_m: &mut [Option<f32>]) {
    let (w, n) = (grid.width as usize, land_m.len());
    let key = |m: f32| std::cmp::Reverse((m * 1000.0) as i64);
    // Height to which water would stand on each tile.
    let mut level: Vec<Option<f32>> = vec![None; n];
    let mut heap = std::collections::BinaryHeap::new();
    for i in 0..n {
        let edge = i % w == 0 || i % w + 1 == w || i < w || i + w >= n;
        let out = if grid.classes[i].is_open_water() { Some(surface[i]) } else { land_m[i].filter(|_| edge) };
        if let Some(m) = out {
            level[i] = Some(m);
            heap.push((key(m), i));
        }
    }
    while let Some((_, i)) = heap.pop() {
        let from = level[i].unwrap_or(f32::NEG_INFINITY);
        for j in side_neighbours(i, w, n) {
            if let (None, Some(land)) = (level[j], land_m[j]) {
                level[j] = Some(land.max(from));
                heap.push((key(land.max(from)), j));
            }
        }
    }
    let depth = |land_m: &[Option<f32>], i: usize| level[i].zip(land_m[i]).map_or(0.0, |(l, g)| l - g);
    let r = VALLEY_TILES as usize;
    let mut open: Vec<usize> = Vec::new();
    for i in (0..n).filter(|&i| grid.classes[i] == WaterClass::River) {
        let (x, y) = (i % w, i / w);
        for y in y.saturating_sub(r)..=(y + r).min(n / w - 1) {
            open.extend((x.saturating_sub(r)..=(x + r).min(w - 1)).map(|x| y * w + x));
        }
    }
    while let Some(i) = open.pop() {
        let hollow = !grid.classes[i].is_open_water() && depth(land_m, i) > 0.0;
        if !hollow {
            continue;
        }
        land_m[i] = level[i];
        open.extend(side_neighbours(i, w, n));
    }
}

/// Lake tiles grouped into lakes.
pub(super) fn lake_bodies(grid: &WorldWaterGrid) -> Vec<Vec<usize>> {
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
pub(super) fn side_neighbours(i: usize, w: usize, n: usize) -> impl Iterator<Item = usize> {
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
pub(super) fn upstream_first(downstream: &[u32]) -> Vec<usize> {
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
    use bevy::prelude::IVec2;
    use crate::construction::dam_site_plan::{plan_dam_site, DamSitePlan, DamWish, FREEBOARD_M};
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

    /// Rivers lie in the land they were given, not on a wall across it.
    #[test]
    fn no_river_stands_above_its_land() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let made = crate::terrain::generation::world_generator_enhanced::made_ground_for_tests(&w.params);
            let river = |i: &usize| w.grid.classes[*i] == WaterClass::River;
            let mut above: Vec<f32> = (0..w.grid.classes.len())
                .filter(river)
                .map(|i| (w.cache.elevation[i] - made.height_grid[i]) * w.params.elevation_range_m)
                .collect();
            above.sort_by(f32::total_cmp);
            let (high, deep) = (above[above.len() * 99 / 100], above[above.len() / 100]);
            println!("seed {seed}: beds from {deep:.1} to {high:.1} m above the land there before");
            assert!(high < 3.0, "seed {seed}: a river {high:.0} m above its land");
        }
    }

    /// The large map of the city and test scenes has a sea, too. Its rivers run out, and its land has a height.
    #[test]
    fn large_maps_with_a_sea_get_their_rivers() {
        let mut seas = 0;
        for seed in [CITY, 7, 42, 77] {
            let (params, hydro, grid, cache) = generated_world_for_tests(seed, TileExtentPreset::Standard);
            let w = World { params, hydro, grid, cache };
            let rivers: Vec<usize> =
                (0..w.grid.classes.len()).filter(|&i| w.grid.classes[i] == WaterClass::River).collect();
            let sea = w.grid.classes.iter().filter(|c| **c == WaterClass::Ocean).count();
            seas += usize::from(sea > 0);
            println!("seed {seed}: large map with {} river and {sea} sea tiles", rivers.len());
            assert!(!rivers.is_empty(), "seed {seed}: no river");
            assert!(w.cache.elevation.iter().all(|e| (-1.0..=2.0).contains(e)), "seed {seed}: ground without a height");
            let stuck = rivers.iter().filter(|&&i| !reaches_sink(&w, i)).count();
            assert_eq!(stuck, 0, "seed {seed}: river tiles that do not run out");
        }
        assert!(seas > 0, "none of these maps has a sea");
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

    /// Dams at random places, each with the land work planned for it, in the real water solver: with its gates
    /// shut the reservoir rises, and a full one holds.
    #[test]
    fn dams_at_random_places_hold_their_reservoirs() {
        use crate::systems::water::DamOps;
        let shut = DamOps { gate_open01: 0.0, outlet_open01: 0.0, mid_outlet_open01: 0.0, turbine_m3s: 0.0 };
        for seed in [7, 42, CITY] {
            let mut w = world(seed);
            let (width, range) = (w.grid.width as usize, w.params.elevation_range_m);
            let index = |t: IVec2| t.y as usize * width + t.x as usize;
            let natural = w.cache.elevation.clone();
            let planned: Vec<_> = dams_at_random(&w, 12).into_iter().filter_map(|p| p.1.ok()).take(3).collect();
            for (tiles, plan) in planned {
                w.cache.elevation.clone_from(&natural);
                for (t, change) in &plan.works {
                    w.cache.elevation[index(*t)] += change / range;
                }
                let mut field = water_field(&w);
                for _ in 0..75 {
                    field.advance(4.0);
                }
                field.install_barrier_tiles(&tiles, plan.crest_m());
                field.set_dam_ops(|_| shut);
                let deepest = |p: &DamSitePlan| {
                    p.flooded.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|f| index(f.0)).unwrap()
                };
                let at = deepest(&plan);
                // Water (m3) in the reservoir.
                let stored = |f: &crate::systems::water::SurfaceWaterField| -> f32 {
                    plan.flooded.iter().map(|t| f.depth_m[index(t.0)] * 256.0).sum()
                };
                let before = stored(&field);
                for _ in 0..150 {
                    field.advance(4.0);
                }
                let rising = stored(&field);
                for (t, depth) in &plan.flooded {
                    field.depth_m[index(*t)] = field.depth_m[index(*t)].max(depth - 1.0);
                }
                for _ in 0..150 {
                    field.advance(4.0);
                }
                let level = field.bed_m[at] + field.depth_m[at];
                println!(
                    "seed {seed}: dam at {}, planned {:.1} m deep over {} tiles, shut {before:.0} -> {rising:.0} m3, ten minutes after filling {:.1} m under the plan",
                    tiles[6], plan.pool_m - plan.bed_m, plan.flooded.len(), plan.pool_m - level,
                );
                assert!(rising > before + 5_000.0, "seed {seed}: the reservoir does not fill");
                // Shut off, a full reservoir runs over the crest.
                assert!((-FREEBOARD_M - 1.0..3.0).contains(&(plan.pool_m - level)), "seed {seed}: the reservoir does not hold");
            }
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
            // Water beside the channels, by blocks of 16 tiles.
            let mut beside: std::collections::BTreeMap<(usize, usize), u32> = Default::default();
            for i in (0..river.len()).filter(|&i| !w.grid.classes[i].is_open_water() && field.depth_m[i] >= WET_DEPTH_M) {
                *beside.entry((i % width as usize / 16 * 16, i / width as usize / 16 * 16)).or_default() += 1;
            }
            println!("seed {seed}: beside the channels {beside:?}");
            assert!((c.wet_off_channel as f32) < 0.05 * c.river_cells as f32, "seed {seed}: rivers overflow: {c:?}");
            assert_eq!(c.moat_cells, 0, "seed {seed}: a river drains into the ground beside it: {c:?}");
            assert!(c.lake_wet_frac() > 0.99, "seed {seed}: a lake drained: {c:?}");
            assert!(c.river_wet_frac() > 0.97, "seed {seed}: rivers ran dry: {c:?}");
            assert!(c.river_depth_mean_m > 0.3, "seed {seed}: only a film is left: {c:?}");
        }
    }

    #[test]
    fn a_lake_with_two_outlets_feeds_both() {
        // One row: a lake at 9-11 that drains west and east, over ground that lies 5 m higher in the east.
        let n = 21;
        let mut classes = vec![WaterClass::Dry; n];
        classes[9..12].fill(WaterClass::Lake);
        let mut grid = WorldWaterGrid { width: 21, height: 1, classes, stamp: 1 };
        let next = |i: usize| match i {
            0 | 20 => NO_FLOW,
            1..=11 => i as u32 - 1,
            _ => i as u32 + 1,
        };
        let template = Template {
            centre: (0..n).map(|i| !(9..12).contains(&i)).collect(),
            downstream: (0..n).map(next).collect(),
            flow: vec![1.0; n],
            shared: vec![(12, 11)],
        };
        let ground: Vec<f32> =
            (0..n).map(|i| 600.0 - (i as f32 - 10.0).abs() * 0.1 + if i > 11 { 5.0 } else { 0.0 }).collect();
        let channels = dig_channels(&mut grid, template, &ground, &vec![false; n], 0.0);
        let bed = |x: u32| channels.beds.iter().find(|b| b.0 == x).unwrap().2;
        assert!((bed(8) - bed(12)).abs() < 0.01, "{} / {}", bed(8), bed(12));
        assert!(bed(0) < bed(8) && bed(20) < bed(12));
    }


    /// Water runs from the start of every river to its end without leaving its course.
    #[test]
    fn no_river_is_cut_in_two() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let (width, n) = (w.grid.width as usize, w.grid.classes.len());
            for course in &w.hydro.rivers {
                let tiles: Vec<(usize, usize)> = course.iter().map(|t| (t.0 as usize, t.1 as usize)).collect();
                let wet = |i: usize| w.grid.classes[i].is_open_water();
                let beside = |i: usize, t: (usize, usize), reach: usize| {
                    (i % width).abs_diff(t.0).max((i / width).abs_diff(t.1)) <= reach
                };
                let near_course = |i: usize| tiles.iter().any(|t| beside(i, *t, 6));
                let mut stack: Vec<usize> = (0..n).filter(|&i| wet(i) && beside(i, tiles[0], 3)).collect();
                let mut seen: std::collections::HashSet<usize> = stack.iter().copied().collect();
                while let Some(i) = stack.pop() {
                    stack.extend(side_neighbours(i, width, n).filter(|&j| wet(j) && near_course(j) && seen.insert(j)));
                }
                let end = tiles[tiles.len() - 1];
                assert!(seen.iter().any(|&i| beside(i, end, 3)), "seed {seed}: cut between {:?} and {end:?}", tiles[0]);
            }
        }
    }

    /// The default dam at about `count` places spread at random along the rivers, as a player might ask for it:
    /// turned the way that suits the river, in the middle of the water. The reason where there cannot be one.
    fn dams_at_random(w: &World, count: usize) -> Vec<((usize, usize), Result<(Vec<IVec2>, DamSitePlan), String>)> {
        let (width, height) = (w.grid.width as i32, w.grid.height as i32);
        let range = w.params.elevation_range_m;
        let ground = |t: IVec2| {
            let inside = t.x >= 0 && t.y >= 0 && t.x < width && t.y < height;
            inside.then(|| w.cache.elevation[(t.y * width + t.x) as usize] * range)
        };
        let wet = |x: i32, y: i32| w.grid.class_at(x, y).is_some_and(|c| c.is_open_water());
        // The water as the player finds it: five minutes into the game.
        let mut field = water_field(w);
        for _ in 0..75 {
            field.advance(4.0);
        }
        let water = |t: IVec2| {
            let i = (t.y * width + t.x) as usize;
            let river = |i: usize| w.grid.classes[i].is_open_water() || field.depth_m[i] >= WET_DEPTH_M;
            (ground(t).is_some() && river(i)).then(|| field.bed_m[i] + field.depth_m[i])
        };
        let inner = |i: &usize| {
            let (x, y) = (*i as i32 % width, *i as i32 / width);
            x.min(y).min(width - 1 - x).min(height - 1 - y) >= 10
        };
        let mut river: Vec<usize> =
            (0..w.grid.classes.len()).filter(|&i| w.grid.classes[i] == WaterClass::River).filter(inner).collect();
        // Any mixing of the bits will do, as long as it is the same every time.
        river.sort_by_key(|&i| (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23));
        let plan_at = |i: usize| {
            let at = IVec2::new(i as i32 % width, i as i32 / width);
            let turned = |along: IVec2| {
                let run = |sign: i32| (1..8).take_while(|k| { let t = at + along * (sign * k); wet(t.x, t.y) }).count() as i32;
                let middle = at + along * ((run(1) - run(-1)) / 2);
                let across = IVec2::new(along.y, along.x);
                // A wide river takes a longer dam.
                let long = |half: i32| -> Vec<IVec2> {
                    (0..2).flat_map(|b| (-half..half).map(move |a| middle + along * a + across * b)).collect()
                };
                let plans = [6, 8, 10].map(long).into_iter().map(|tiles| {
                    if !crate::construction::dam_spans_banks(&tiles, wet) {
                        return Err("no banks".to_string());
                    }
                    let plan = plan_dam_site(&tiles, 45.0, DamWish::default(), ground, water);
                    plan.map(|p| (tiles, p)).map_err(|e| format!("{e:?}"))
                });
                let mut why = Err(String::new());
                for plan in plans {
                    // Only a dam that does not reach across is worth making longer.
                    let short = matches!(&plan, Err(e) if e == "no banks" || e == "NotAcross");
                    why = plan;
                    if !short {
                        break;
                    }
                }
                why
            };
            let rise = |p: &(Vec<IVec2>, DamSitePlan)| p.1.pool_m - p.1.river_m;
            match (turned(IVec2::X), turned(IVec2::Y)) {
                (Ok(a), Ok(b)) => Ok(if rise(&a) >= rise(&b) { a } else { b }),
                (Ok(a), _) | (_, Ok(a)) => Ok(a),
                (Err(a), Err(b)) => Err(format!("{a}/{b}")),
            }
        };
        river
            .into_iter()
            .take(count)
            .map(|i| ((i % width as usize, i / width as usize), plan_at(i)))
            .collect()
    }

    /// A player may ask for a dam nearly anywhere on a river: the ground and the works planned for it hold water.
    #[test]
    fn a_dam_can_stand_almost_anywhere_on_a_river() {
        for seed in [7, 42, 77, 1234, CITY] {
            let w = world(seed);
            let started = std::time::Instant::now();
            let places = dams_at_random(&w, 80);
            println!("seed {seed}: random {:.0} ms for each place", started.elapsed().as_secs_f32() * 1000.0 / 80.0);
            let mut rise: Vec<f32> =
                places.iter().map(|p| p.1.as_ref().map_or(0.0, |(_, plan)| plan.pool_m - plan.river_m)).collect();
            rise.sort_by(f32::total_cmp);
            let mut earth: Vec<f32> = places.iter().filter_map(|p| p.1.as_ref().ok()).map(|(_, p)| p.earth_m3().0 + p.earth_m3().1).collect();
            earth.sort_by(f32::total_cmp);
            let good = rise.iter().filter(|r| **r >= 8.0).count();
            let poor: Vec<_> = places
                .iter()
                .filter_map(|(at, p)| match p {
                    Ok((_, p)) if p.pool_m - p.river_m >= 8.0 => None,
                    Ok((_, p)) => Some(format!("{at:?} {:.0}<{:.0}", p.pool_m - p.river_m, p.highest_pool_m - p.river_m)),
                    Err(why) => Some(format!("{at:?} {why}")),
                })
                .collect();
            println!(
                "seed {seed}: 8 m of water at {good} of {} random places, rise p10 {:.1} median {:.1} p90 {:.1} m, earth median {:.0} m3; poor: {poor:?}",
                rise.len(), rise[rise.len() / 10], rise[rise.len() / 2], rise[rise.len() * 9 / 10],
                earth.get(earth.len() / 2).copied().unwrap_or(0.0),
            );
            assert!(good * 5 >= rise.len() * 4, "seed {seed}: a dam works at only {good} of {} places", rise.len());
        }
    }

    /// A 60 x 60 slope with a river along row 30 that zigzags two tiles, to the map edge.
    #[test]
    fn a_zigzag_centreline_becomes_a_smooth_channel() {
        let (w, n) = (60usize, 3600usize);
        let mut template = Template {
            centre: vec![false; n],
            downstream: vec![NO_FLOW; n],
            flow: vec![1.0; n],
            shared: Vec::new(),
        };
        let line: Vec<usize> = (0..w).map(|x| (30 + (x / 3) % 2) * w + x).collect();
        for (k, &i) in line.iter().enumerate() {
            template.centre[i] = true;
            template.downstream[i] = line.get(k + 1).map_or(NO_FLOW, |&d| d as u32);
        }
        let mut grid = WorldWaterGrid { width: 60, height: 60, classes: vec![WaterClass::Dry; n], stamp: 1 };
        // The ground rises towards the outlet, so only the running minimum can make the bed fall.
        let ground: Vec<f32> = (0..n).map(|i| 600.0 + (i % w) as f32 * 0.12).collect();
        let beds = dig_channels(&mut grid, template, &ground, &vec![false; n], 0.0).beds;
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
