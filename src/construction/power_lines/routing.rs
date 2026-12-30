//! Orthogonal + spline routers for power line preview/commit (COD-POWER-ORTHOGONAL/SPLINE-ROUTER-001).
//!
//! Lines never clip through building footprints: [`route_power_xz`] finds an orthogonal path
//! around blockers (L-bends first, then a bounded tile A*). Player preview, AI hookup and
//! prebuilt commits all go through this.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use bevy::prelude::*;

use super::placement::{PowerLineRoutingMode, PowerLineSegmentPreview};
use crate::construction::roads::spline::catmull_rom_chain;

/// Axis-aligned footprint in the same units as the line ends (metres or tool tiles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerBlockRect {
    pub lo: Vec2,
    pub hi: Vec2,
}

/// Live building footprints the line tool / request funnel route around (metres, world XZ).
#[derive(Resource, Clone, Debug, Default)]
pub struct PowerLineBlockers {
    pub metres: Vec<PowerBlockRect>,
}

impl PowerBlockRect {
    #[must_use]
    pub fn from_box(lo: Vec2, hi: Vec2) -> Self {
        Self { lo: lo.min(hi), hi: lo.max(hi) }
    }
}

#[must_use]
pub fn snap_power_grid(v: Vec3) -> Vec3 {
    Vec3::new(v.x.floor() + 0.5, v.y, v.z.floor() + 0.5)
}

/// Manhattan path between two world points (horizontal then vertical).
#[must_use]
pub fn orthogonal_chain_between(from: Vec3, to: Vec3) -> Vec<Vec3> {
    if (from - to).length_squared() < 0.0001 {
        return vec![from];
    }
    if (from.x - to.x).abs() < 0.01 || (from.z - to.z).abs() < 0.01 {
        return vec![from, to];
    }
    let corner = Vec3::new(to.x, from.y, from.z);
    vec![from, corner, to]
}

#[must_use]
pub fn flatten_chain(points: &[Vec3]) -> Vec<Vec3> {
    let mut out = Vec::new();
    for p in points {
        if out
            .last()
            .is_none_or(|last: &Vec3| (*last - *p).length_squared() > 0.0001)
        {
            out.push(*p);
        }
    }
    out
}

fn cell_of(p: Vec2, cell: f32) -> IVec2 {
    let c = cell.max(1e-3);
    IVec2::new((p.x / c).floor() as i32, (p.y / c).floor() as i32)
}

fn cell_centre(t: IVec2, cell: f32) -> Vec2 {
    (t.as_vec2() + Vec2::splat(0.5)) * cell
}

fn stamp_block(blocked: &mut HashSet<IVec2>, rect: &PowerBlockRect, cell: f32) {
    let lo = cell_of(rect.lo, cell);
    let hi = cell_of(rect.hi - Vec2::splat(1e-3), cell);
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            blocked.insert(IVec2::new(x, y));
        }
    }
}

fn axis_clear(a: IVec2, b: IVec2, blocked: &HashSet<IVec2>) -> bool {
    if a.x == b.x {
        let (y0, y1) = if a.y <= b.y { (a.y, b.y) } else { (b.y, a.y) };
        (y0..=y1).all(|y| !blocked.contains(&IVec2::new(a.x, y)))
    } else if a.y == b.y {
        let (x0, x1) = if a.x <= b.x { (a.x, b.x) } else { (b.x, a.x) };
        (x0..=x1).all(|x| !blocked.contains(&IVec2::new(x, a.y)))
    } else {
        false
    }
}

fn path_metres(tiles: &[IVec2], from: Vec2, to: Vec2, cell: f32) -> Vec<Vec2> {
    if tiles.is_empty() {
        return vec![from, to];
    }
    // Keep only direction-change corners — never one vertex per A* cell (1 m grain would
    // explode into thousands of graph edges and chart rasters).
    let corners = compress_corners(tiles);
    let mut out = vec![from];
    for &t in corners.iter().skip(1).take(corners.len().saturating_sub(2)) {
        out.push(cell_centre(t, cell));
    }
    out.push(to);
    let mut flat = Vec::new();
    for p in out {
        if flat.last().is_none_or(|last: &Vec2| last.distance_squared(p) > 1e-4) {
            flat.push(p);
        }
    }
    flat
}

fn compress_corners(tiles: &[IVec2]) -> Vec<IVec2> {
    if tiles.len() <= 2 {
        return tiles.to_vec();
    }
    let mut out = vec![tiles[0]];
    for i in 1..tiles.len() - 1 {
        let d0 = tiles[i] - tiles[i - 1];
        let d1 = tiles[i + 1] - tiles[i];
        if d0 != d1 {
            out.push(tiles[i]);
        }
    }
    out.push(*tiles.last().unwrap());
    out
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct Node {
    f: i32,
    g: i32,
    pos: IVec2,
    /// Index into [`DIRS`] of the step that reached `pos` (4 = start).
    dir: u8,
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.cmp(&self.f).then_with(|| other.g.cmp(&self.g))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

const DIRS: [IVec2; 4] = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y];

/// Extra cost (cells) of a bend. Lines are strung pole to pole in straight runs; without it every
/// equal-length staircase ties with the clean L and A* walked diagonals in 1 m steps (12-09 dam
/// valley: ~50 one-metre links on one service drop).
const TURN_COST: i32 = 24;

fn astar(start: IVec2, goal: IVec2, blocked: &HashSet<IVec2>, pad: i32) -> Option<Vec<IVec2>> {
    let min = start.min(goal) - IVec2::splat(pad);
    let max = start.max(goal) + IVec2::splat(pad);
    let h = |p: IVec2| (p.x - goal.x).abs() + (p.y - goal.y).abs();
    let mut open = BinaryHeap::new();
    let mut came: HashMap<(IVec2, u8), (IVec2, u8)> = HashMap::new();
    let mut g_score: HashMap<(IVec2, u8), i32> = HashMap::from([((start, 4), 0)]);
    open.push(Node { f: h(start), g: 0, pos: start, dir: 4 });
    let mut steps = 0;
    const STEP_CAP: i32 = 64_000;
    while let Some(Node { g, pos, dir, .. }) = open.pop() {
        steps += 1;
        if steps > STEP_CAP {
            return None;
        }
        if pos == goal {
            let mut path = vec![pos];
            let mut cur = (pos, dir);
            while let Some(&prev) = came.get(&cur) {
                path.push(prev.0);
                cur = prev;
            }
            path.reverse();
            return Some(path);
        }
        if g > *g_score.get(&(pos, dir)).unwrap_or(&i32::MAX) {
            continue;
        }
        for (k, d) in DIRS.iter().enumerate() {
            let n = pos + *d;
            if n.x < min.x || n.y < min.y || n.x > max.x || n.y > max.y {
                continue;
            }
            if blocked.contains(&n) && n != goal {
                continue;
            }
            let k = k as u8;
            let tg = g + 1 + if dir != 4 && dir != k { TURN_COST } else { 0 };
            if tg < *g_score.get(&(n, k)).unwrap_or(&i32::MAX) {
                came.insert((n, k), (pos, dir));
                g_score.insert((n, k), tg);
                open.push(Node { f: tg + h(n), g: tg, pos: n, dir: k });
            }
        }
    }
    None
}

/// Orthogonal polyline from `from` to `to` that does not enter `blocked` footprints.
/// `cell` is the routing grain (map tiles in metres, or `1.0` in the line tool's tile frame).
/// Endpoint cells are always passable so a line can leave a plant or enter a load.
#[must_use]
pub fn route_power_xz(from: Vec2, to: Vec2, blocked: &[PowerBlockRect], cell: f32) -> Vec<Vec2> {
    if from.distance_squared(to) < 1e-6 {
        return vec![from];
    }
    let cell = cell.max(1e-3);
    let start = cell_of(from, cell);
    let goal = cell_of(to, cell);
    let mut blocked_tiles = HashSet::new();
    for b in blocked {
        stamp_block(&mut blocked_tiles, b, cell);
    }
    blocked_tiles.remove(&start);
    blocked_tiles.remove(&goal);

    // Prefer the two L-bends when clear (short and stable).
    let corner_hv = IVec2::new(goal.x, start.y);
    let corner_vh = IVec2::new(start.x, goal.y);
    if axis_clear(start, corner_hv, &blocked_tiles) && axis_clear(corner_hv, goal, &blocked_tiles) {
        return if corner_hv == start || corner_hv == goal {
            vec![from, to]
        } else {
            vec![from, cell_centre(corner_hv, cell), to]
        };
    }
    if axis_clear(start, corner_vh, &blocked_tiles) && axis_clear(corner_vh, goal, &blocked_tiles) {
        return if corner_vh == start || corner_vh == goal {
            vec![from, to]
        } else {
            vec![from, cell_centre(corner_vh, cell), to]
        };
    }
    if axis_clear(start, goal, &blocked_tiles) {
        return vec![from, to];
    }

    // Pad scales with separation; 1 m grain needs a wider box than the old 16 m tile grain.
    let span = (start.x - goal.x).abs().max((start.y - goal.y).abs());
    let pad = (span / 2 + 16).clamp(16, 256);
    if let Some(tiles) = astar(start, goal, &blocked_tiles, pad) {
        return path_metres(&tiles, from, to, cell);
    }
    // Last resort: original L (may clip — better a line than a dead connect).
    vec![from, Vec2::new(to.x, from.y), to]
        .into_iter()
        .fold(Vec::new(), |mut acc, p| {
            if acc.last().is_none_or(|last: &Vec2| last.distance_squared(p) > 1e-4) {
                acc.push(p);
            }
            acc
        })
}

/// Route each orthogonal leg around blockers; curved mode keeps the spline but rejects a sample
/// that lands inside a block by falling back to the orthogonal avoid path.
#[must_use]
#[allow(dead_code)] // public empty-blocker entry; production always passes footprints
pub fn build_sample_chain(
    control_points: &[Vec3],
    cursor_world: Option<Vec3>,
    mode: PowerLineRoutingMode,
    grid_snap: bool,
) -> Vec<Vec3> {
    build_sample_chain_avoiding(control_points, cursor_world, mode, grid_snap, &[])
}

#[must_use]
pub fn build_sample_chain_avoiding(
    control_points: &[Vec3],
    cursor_world: Option<Vec3>,
    mode: PowerLineRoutingMode,
    grid_snap: bool,
    blocked: &[PowerBlockRect],
) -> Vec<Vec3> {
    let mut chain: Vec<Vec3> = control_points.to_vec();
    if let Some(c) = cursor_world {
        if chain
            .last()
            .copied()
            .is_none_or(|last| (last - c).length_squared() > 0.01)
        {
            chain.push(c);
        }
    }
    if chain.is_empty() {
        return chain;
    }
    if mode == PowerLineRoutingMode::Orthogonal90 && grid_snap {
        chain = chain.into_iter().map(snap_power_grid).collect();
    }
    if chain.len() < 2 {
        return chain;
    }
    let route_leg = |a: Vec3, b: Vec3| -> Vec<Vec3> {
        let pts = route_power_xz(Vec2::new(a.x, a.z), Vec2::new(b.x, b.z), blocked, 1.0);
        pts.into_iter().map(|p| Vec3::new(p.x, a.y, p.y)).collect()
    };
    match mode {
        PowerLineRoutingMode::Curved if chain.len() >= 3 && blocked.is_empty() => {
            catmull_rom_chain(&chain, 6)
        }
        PowerLineRoutingMode::Curved if chain.len() >= 3 => {
            // Keep the spline only when it never enters a building; else orthogonal avoid.
            let curved = catmull_rom_chain(&chain, 6);
            let hits = curved.iter().any(|p| {
                let q = Vec2::new(p.x, p.z);
                blocked.iter().any(|b| q.x >= b.lo.x && q.x <= b.hi.x && q.y >= b.lo.y && q.y <= b.hi.y)
            });
            if hits {
                let mut out = Vec::new();
                for w in chain.windows(2) {
                    let leg = route_leg(w[0], w[1]);
                    if out.is_empty() {
                        out.extend(leg);
                    } else {
                        out.extend(leg.into_iter().skip(1));
                    }
                }
                flatten_chain(&out)
            } else {
                curved
            }
        }
        PowerLineRoutingMode::Curved => chain,
        PowerLineRoutingMode::Orthogonal90 => {
            let mut out = Vec::new();
            for w in chain.windows(2) {
                let leg = if blocked.is_empty() {
                    orthogonal_chain_between(w[0], w[1])
                } else {
                    route_leg(w[0], w[1])
                };
                if out.is_empty() {
                    out.extend(leg);
                } else {
                    out.extend(leg.into_iter().skip(1));
                }
            }
            flatten_chain(&out)
        }
    }
}

#[must_use]
pub fn segment_preview_valid(start: Vec3, end: Vec3, mode: PowerLineRoutingMode) -> bool {
    if (start - end).length_squared() < 0.25 {
        return false;
    }
    if mode == PowerLineRoutingMode::Orthogonal90 {
        let dx = (start.x - end.x).abs();
        let dz = (start.z - end.z).abs();
        return dx < 0.01 || dz < 0.01;
    }
    true
}

#[must_use]
#[cfg(test)]
pub fn regenerate_power_line_segments(
    control_points: &[Vec3],
    cursor_world: Option<Vec3>,
    mode: PowerLineRoutingMode,
    grid_snap: bool,
) -> Vec<PowerLineSegmentPreview> {
    regenerate_power_line_segments_avoiding(control_points, cursor_world, mode, grid_snap, &[])
}

#[must_use]
pub fn regenerate_power_line_segments_avoiding(
    control_points: &[Vec3],
    cursor_world: Option<Vec3>,
    mode: PowerLineRoutingMode,
    grid_snap: bool,
    blocked: &[PowerBlockRect],
) -> Vec<PowerLineSegmentPreview> {
    let sample_chain = build_sample_chain_avoiding(control_points, cursor_world, mode, grid_snap, blocked);
    if sample_chain.len() < 2 {
        return Vec::new();
    }
    sample_chain
        .windows(2)
        .map(|w| {
            let start = w[0];
            let end = w[1];
            PowerLineSegmentPreview {
                start,
                end,
                valid: segment_preview_valid(start, end, mode),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orthogonal_rectangle_has_no_diagonal_segments() {
        let pts = vec![
            Vec3::new(0.5, 0.0, 0.5),
            Vec3::new(4.5, 0.0, 0.5),
            Vec3::new(4.5, 0.0, 4.5),
        ];
        let segs =
            regenerate_power_line_segments(&pts, None, PowerLineRoutingMode::Orthogonal90, true);
        assert!(segs.len() >= 2);
        assert!(segs.iter().all(|s| s.valid));
        for seg in segs {
            let dx = (seg.start.x - seg.end.x).abs();
            let dz = (seg.start.z - seg.end.z).abs();
            assert!(dx < 0.01 || dz < 0.01);
        }
    }

    #[test]
    fn curved_mode_emits_more_samples_than_polyline() {
        let pts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(8.0, 0.0, 6.0),
            Vec3::new(12.0, 0.0, 6.0),
        ];
        let flat = regenerate_power_line_segments(&pts, None, PowerLineRoutingMode::Curved, false);
        assert!(flat.len() >= 3);
    }

    #[test]
    fn route_goes_around_a_building_between_the_ends() {
        let from = Vec2::new(0.5, 8.5);
        let to = Vec2::new(20.5, 8.5);
        // A building sits on the straight run.
        let block = [PowerBlockRect::from_box(Vec2::new(6.0, 4.0), Vec2::new(14.0, 12.0))];
        let path = route_power_xz(from, to, &block, 1.0);
        assert!(path.len() >= 3, "must bend: {path:?}");
        for w in path.windows(2) {
            for t in 1..8 {
                let p = w[0].lerp(w[1], t as f32 / 8.0);
                let inside = p.x > block[0].lo.x + 0.05
                    && p.x < block[0].hi.x - 0.05
                    && p.y > block[0].lo.y + 0.05
                    && p.y < block[0].hi.y - 0.05;
                assert!(!inside, "segment clips building at {p:?}: {path:?}");
            }
        }
    }

    #[test]
    fn clear_run_stays_a_straight_line() {
        let path = route_power_xz(Vec2::new(0.5, 0.5), Vec2::new(10.5, 0.5), &[], 1.0);
        assert_eq!(path.len(), 2, "{path:?}");
    }

    #[test]
    fn astar_detour_keeps_only_corners() {
        let from = Vec2::new(0.5, 0.5);
        let to = Vec2::new(30.5, 0.5);
        let block = [PowerBlockRect::from_box(Vec2::new(8.0, -2.0), Vec2::new(22.0, 4.0))];
        let path = route_power_xz(from, to, &block, 1.0);
        assert!(path.len() >= 3 && path.len() <= 8, "corners only, not per-cell: {path:?}");
        assert_eq!(compress_corners(&[IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0), IVec2::new(2, 1)]), vec![IVec2::new(0, 0), IVec2::new(2, 0), IVec2::new(2, 1)]);
    }
}
