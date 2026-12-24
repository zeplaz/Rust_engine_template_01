//! D8 flow direction, priority-flood–style depression fill, accumulation, river/lake masks.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::HydrologyParams;
use crate::terrain::generation::glacial::GlacialHistory;

/// One connected lake / depression region (local tile coordinates).
#[derive(Clone, Debug, Default)]
pub struct LakeRegion {
    pub cells: Vec<(u32, u32)>,
}

/// [`HydrologyResult::downstream`] of a cell with no lower neighbour.
pub const NO_FLOW: u32 = u32::MAX;

/// Raster hydrology products for a `width × height` grid (row-major `dem`).
#[derive(Clone, Debug, Default)]
pub struct HydrologyResult {
    pub rivers: Vec<Vec<(u32, u32)>>,
    pub lakes: Vec<LakeRegion>,
    /// Upstream area count per cell (includes self).
    pub accumulation: Vec<f32>,
    pub river_mask: Vec<bool>,
    pub lake_mask: Vec<bool>,
    /// Filled DEM after depression processing (for debugging / downstream use).
    pub filled_dem: Vec<f32>,
    /// DEM after PCG-03 thermal→hydraulic (before flood fill). Empty when input invalid.
    pub eroded_dem: Vec<f32>,
    /// Cell each cell drains into, or [`NO_FLOW`].
    pub downstream: Vec<u32>,
}

#[inline]
fn idx(w: usize, x: u32, y: u32) -> usize {
    y as usize * w + x as usize
}

/// Neighbor offsets — D8, order is deterministic for tie-breaking.
const D8: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OrdF32(u32);

impl OrdF32 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        Self(v.to_bits())
    }
}

impl PartialOrd for OrdF32 {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrdF32 {
    fn cmp(&self, other: &Self) -> Ordering {
        f32::from_bits(self.0).total_cmp(&f32::from_bits(other.0))
    }
}

/// Barnes-style priority flood: raises interior pits so drainage reaches the border.
pub(crate) fn priority_flood_fill(dem: &[f32], w: usize, h: usize) -> Vec<f32> {
    let n = w * h;
    let mut filled = dem.to_vec();
    let mut visited = vec![false; n];
    let mut heap: BinaryHeap<std::cmp::Reverse<(OrdF32, usize)>> = BinaryHeap::new();

    let push_border = |x: usize, y: usize, heap: &mut BinaryHeap<_>, visited: &mut [bool]| {
        let i = y * w + x;
        if !visited[i] {
            visited[i] = true;
            heap.push(std::cmp::Reverse((OrdF32::from_f32(dem[i]), i)));
        }
    };

    if w == 0 || h == 0 {
        return filled;
    }
    if w == 1 && h == 1 {
        return filled;
    }

    for x in 0..w {
        push_border(x, 0, &mut heap, &mut visited);
        push_border(x, h - 1, &mut heap, &mut visited);
    }
    for y in 0..h {
        push_border(0, y, &mut heap, &mut visited);
        push_border(w - 1, y, &mut heap, &mut visited);
    }

    while let Some(std::cmp::Reverse((_, ci))) = heap.pop() {
        let cx = ci % w;
        let cy = ci / w;
        for (dx, dy) in D8 {
            let nx = cx as i32 + dx;
            let ny = cy as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let nx = nx as usize;
            let ny = ny as usize;
            let ni = ny * w + nx;
            if !visited[ni] {
                visited[ni] = true;
                filled[ni] = filled[ni].max(filled[ci]).max(dem[ni]);
                heap.push(std::cmp::Reverse((OrdF32::from_f32(filled[ni]), ni)));
            }
        }
    }

    filled
}

/// Priority flood that also records how each cell was reached: `(filled, parent, visit order)`.
///
/// The parent is the neighbour the flood came from, so following parents always leads to the border.
/// Equal heights are visited first in, first out, which gives short paths across flat fill.
fn priority_flood_routes(dem: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<Option<usize>>, Vec<u32>) {
    let n = w * h;
    let mut filled = dem.to_vec();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut order = vec![0u32; n];
    let mut seen = vec![false; n];
    let mut heap = BinaryHeap::new();
    let mut queued = 0u32;
    for i in 0..n {
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
            seen[i] = true;
            heap.push(std::cmp::Reverse((OrdF32::from_f32(dem[i]), queued, i)));
            queued += 1;
        }
    }
    let mut visited = 0u32;
    while let Some(std::cmp::Reverse((_, _, i))) = heap.pop() {
        order[i] = visited;
        visited += 1;
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (dx, dy) in D8 {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = idx(w, nx as u32, ny as u32);
            if !seen[j] {
                seen[j] = true;
                filled[j] = dem[j].max(filled[i]);
                parent[j] = Some(i);
                heap.push(std::cmp::Reverse((OrdF32::from_f32(filled[j]), queued, j)));
                queued += 1;
            }
        }
    }
    (filled, parent, order)
}

/// Where each cell drains, and the cells ordered from upstream to downstream.
struct FlowRoutes {
    filled: Vec<f32>,
    down: Vec<Option<usize>>,
    upstream_first: Vec<usize>,
}

/// Steepest descent on the filled surface. With `drain_basins`, cells on flat fill follow the flood
/// back to the outlet. Every hop lowers `(filled height, visit order)`, so routes cannot loop.
fn route_flow(eroded: &[f32], w: usize, h: usize, drain_basins: bool) -> FlowRoutes {
    let mut upstream_first: Vec<usize> = (0..w * h).collect();
    if !drain_basins {
        let filled = priority_flood_fill(eroded, w, h);
        let down = d8_downstream(&filled, w, h);
        upstream_first.sort_by(|&a, &b| filled[b].total_cmp(&filled[a]));
        return FlowRoutes { filled, down, upstream_first };
    }
    let (filled, parent, order) = priority_flood_routes(eroded, w, h);
    let mut down = d8_downstream(&filled, w, h);
    for (d, p) in down.iter_mut().zip(parent) {
        *d = d.or(p);
    }
    upstream_first
        .sort_by(|&a, &b| filled[b].total_cmp(&filled[a]).then(order[b].cmp(&order[a])));
    FlowRoutes { filled, down, upstream_first }
}

fn d8_downstream(filled: &[f32], w: usize, h: usize) -> Vec<Option<usize>> {
    let mut down: Vec<Option<usize>> = vec![None; w * h];
    for y in 0..h as u32 {
        for x in 0..w as u32 {
            let i = idx(w, x, y);
            let z = filled[i];
            let mut best_z = z;
            let mut best_j: Option<usize> = None;
            for (dx, dy) in D8 {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = idx(w, nx as u32, ny as u32);
                let nz = filled[j];
                match nz.total_cmp(&best_z) {
                    Ordering::Less => {
                        best_z = nz;
                        best_j = Some(j);
                    }
                    Ordering::Equal => {}
                    Ordering::Greater => {}
                }
            }
            if best_j.is_some_and(|j| filled[j] < z) {
                down[i] = best_j;
            }
        }
    }
    down
}

/// Per-cell runoff input into flow accumulation. Uniform when `moisture` is `None` or wrong length.
/// Wet cells (high moisture / rainfall proxy) inject more water, shaping channel hierarchy.
fn accumulation_inputs(moisture: Option<&[f32]>, n: usize) -> Vec<f32> {
    let uniform = |i: usize| {
        moisture
            .and_then(|m| m.get(i).copied())
            .map(|mv| {
                let m = mv.clamp(0.0, 1.0);
                // Dry ~0.12, wet ~1.35 — keeps arid Interiors from dominating catchments.
                0.12 + m * 1.23
            })
            .unwrap_or(1.0)
    };
    (0..n).map(uniform).collect()
}

fn accumulate(routes: &FlowRoutes, runoff: Vec<f32>) -> Vec<f32> {
    let mut acc = runoff;
    for &i in &routes.upstream_first {
        if let Some(ds) = routes.down[i] {
            acc[ds] += acc[i];
        }
    }
    acc
}

fn max_slice(s: &[f32]) -> f32 {
    s.iter().copied().fold(0.0f32, f32::max)
}

fn trace_downstream_path(
    start: usize,
    river_mask: &[bool],
    down: &[Option<usize>],
    w: usize,
    _h: usize,
    max_len: usize,
) -> Vec<(u32, u32)> {
    let mut path = Vec::new();
    let mut cur = Some(start);
    let mut guard = 0usize;
    while let Some(i) = cur {
        if guard >= max_len {
            break;
        }
        guard += 1;
        let x = (i % w) as u32;
        let y = (i / w) as u32;
        path.push((x, y));
        if !river_mask.get(i).copied().unwrap_or(false) && path.len() > 1 {
            break;
        }
        cur = down[i];
    }
    path
}

fn extract_river_traces(
    w: usize,
    h: usize,
    acc: &[f32],
    river_mask: &[bool],
    down: &[Option<usize>],
    river_traces: u32,
) -> Vec<Vec<(u32, u32)>> {
    if river_traces == 0 {
        return Vec::new();
    }
    let n = w * h;
    let mut seeds: Vec<(usize, f32)> = river_mask
        .iter()
        .enumerate()
        .filter_map(|(i, &m)| m.then_some((i, acc[i])))
        .collect();
    seeds.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));

    let mut used = vec![false; n];
    let mut paths = Vec::new();
    for (i, _) in seeds {
        if paths.len() >= river_traces as usize {
            break;
        }
        if used[i] {
            continue;
        }
        let path = trace_downstream_path(i, river_mask, down, w, h, w * h * 2);
        if path.len() < 2 {
            continue;
        }
        for &(x, y) in &path {
            used[idx(w, x, y)] = true;
        }
        paths.push(path);
    }
    paths
}

fn label_lakes(
    w: usize,
    h: usize,
    _dem: &[f32],
    _filled: &[f32],
    lake_mask: &[bool],
) -> Vec<LakeRegion> {
    let n = w * h;
    let mut visited = vec![false; n];
    let mut regions = Vec::new();
    for y in 0..h as u32 {
        for x in 0..w as u32 {
            let i = idx(w, x, y);
            if visited[i] || !lake_mask[i] {
                continue;
            }
            let mut stack = vec![i];
            let mut cells = Vec::new();
            visited[i] = true;
            while let Some(ci) = stack.pop() {
                let cx = ci % w;
                let cy = ci / w;
                cells.push((cx as u32, cy as u32));
                for (dx, dy) in D8 {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let ni = ny as usize * w + nx as usize;
                    if visited[ni] || !lake_mask[ni] {
                        continue;
                    }
                    visited[ni] = true;
                    stack.push(ni);
                }
            }
            if !cells.is_empty() {
                regions.push(LakeRegion { cells });
            }
        }
    }
    regions
}

/// Full hydrology for a single rectangle (`dem.len() == width * height`).
///
/// When `moisture` matches the grid length, it scales per-cell runoff into accumulation (rainfall proxy).
pub fn compute_hydrology_rect(
    width: u32,
    height: u32,
    dem: &[f32],
    params: &HydrologyParams,
    river_traces: u32,
    moisture: Option<&[f32]>,
) -> HydrologyResult {
    let mut r = solve_rect(width, height, dem, params, river_traces, moisture, None);
    if params.drain_basins {
        separate_rivers_and_lakes(&mut r, width as usize, params.water_line);
    }
    r
}

/// The solve behind [`compute_hydrology_rect`]. With `drain_basins` the river and lake masks still
/// overlap; [`separate_rivers_and_lakes`] settles them once the kept lakes are known.
fn solve_rect(
    width: u32,
    height: u32,
    dem: &[f32],
    params: &HydrologyParams,
    river_traces: u32,
    moisture: Option<&[f32]>,
    extra_runoff: Option<&[f32]>,
) -> HydrologyResult {
    let w = width as usize;
    let h = height as usize;
    let n = w.saturating_mul(h);
    if n == 0 || dem.len() != n {
        return HydrologyResult {
            rivers: Vec::new(),
            lakes: Vec::new(),
            accumulation: Vec::new(),
            river_mask: Vec::new(),
            lake_mask: Vec::new(),
            filled_dem: dem.to_vec(),
            eroded_dem: dem.to_vec(),
            downstream: Vec::new(),
        };
    }

    let moisture = moisture.filter(|m| m.len() == n);

    // PCG-03: thermal → hydraulic incision, then D8 on the eroded surface.
    let eroded = super::erosion::erode_dem(dem, w, h, params);
    let routes = route_flow(&eroded, w, h, params.drain_basins);
    let mut runoff = accumulation_inputs(moisture, n);
    if let Some(extra) = extra_runoff.filter(|e| e.len() == n) {
        for (r, e) in runoff.iter_mut().zip(extra) {
            *r += e;
        }
    }
    let acc = accumulate(&routes, runoff);
    let FlowRoutes { filled, down, .. } = routes;
    let mx = max_slice(&acc).max(1.0);
    let acc_th_by_max = params.river_acc_quantile * mx;
    let q = params.river_acc_quantile.clamp(0.0, 1.0);
    let (acc_th_by_rank, acc_floor) = if n <= 1 {
        (acc[0], acc[0])
    } else {
        // With draining basins the largest flows cross lakes and the sea, where no channel shows, so
        // the share counts land only.
        let on_land = |i: usize| {
            eroded[i] > params.water_line && filled[i] - eroded[i] <= params.max_breach_depth
        };
        let mut sorted: Vec<f32> =
            (0..n).filter(|&i| !params.drain_basins || on_land(i)).map(|i| acc[i]).collect();
        if sorted.is_empty() {
            sorted.clone_from(&acc);
        }
        sorted.sort_by(|a, b| a.total_cmp(b));
        let last = sorted.len() - 1;
        let idx = ((1.0 - q) * last as f32).round() as usize;
        (sorted[idx.min(last)], sorted[0])
    };
    // Rank threshold: the channel mask is the top `river_acc_quantile` of cells by drainage, i.e. the
    // trunks of the largest basins. (Taking the *lower* of this and `quantile × max` doubled the mask
    // into a web of 1-cell creeks over the land.) Fall back to the max-relative threshold only when
    // the rank threshold sits on the baseline (flat / tiny grids where most cells tie).
    let acc_th = if acc_th_by_rank > acc_floor {
        acc_th_by_rank
    } else {
        acc_th_by_max.max(acc_floor + f32::EPSILON)
    };

    let mut river_mask = vec![false; n];
    for i in 0..n {
        if acc[i] >= acc_th {
            river_mask[i] = true;
        }
    }

    let mut lake_mask = vec![false; n];
    for i in 0..n {
        let is_dep = filled[i] > eroded[i] + 1e-6;
        let is_low = eroded[i] <= params.water_line;
        if is_dep || is_low {
            lake_mask[i] = true;
        }
    }
    if !params.drain_basins {
        for i in 0..n {
            if river_mask[i] {
                lake_mask[i] = false;
            }
        }
    }
    if params.min_pit_depth > 0.0 {
        // A basin holds water as a whole, up to its rim, or not at all. Cutting off its shallow margin
        // would leave a gutter beside the lake for the river to run in.
        for pit in label_lakes(w, h, &eroded, &filled, &lake_mask) {
            let cells = || pit.cells.iter().map(|&(x, y)| idx(w, x, y));
            let holds = cells()
                .any(|i| filled[i] - eroded[i] > params.min_pit_depth || eroded[i] <= params.water_line);
            if !holds {
                cells().for_each(|i| lake_mask[i] = false);
            }
        }
    }

    let rivers = extract_river_traces(w, h, &acc, &river_mask, &down, river_traces);
    let lakes = label_lakes(w, h, &eroded, &filled, &lake_mask);

    HydrologyResult {
        rivers,
        lakes,
        accumulation: acc,
        river_mask,
        lake_mask,
        filled_dem: filled,
        eroded_dem: eroded,
        downstream: down.iter().map(|d| d.map_or(NO_FLOW, |j| j as u32)).collect(),
    }
}

/// Give every cell one kind of water: kept lakes and ground under the water line are standing water,
/// and a river elsewhere cuts through the pit it crosses.
fn separate_rivers_and_lakes(r: &mut HydrologyResult, w: usize, water_line: f32) {
    let mut standing: Vec<bool> = r.eroded_dem.iter().map(|z| *z <= water_line).collect();
    for &(x, y) in r.lakes.iter().flat_map(|l| &l.cells) {
        standing[idx(w, x, y)] = true;
    }
    for i in 0..standing.len() {
        if standing[i] {
            r.river_mask[i] = false;
        } else if r.river_mask[i] {
            r.lake_mask[i] = false;
        }
    }
}

/// Share of river cells whose water reaches the map edge, the sea or a kept lake without leaving
/// the channel. `1.0` for a world without rivers.
#[must_use]
pub fn river_sink_fraction(r: &HydrologyResult, w: usize, h: usize, params: &HydrologyParams) -> f32 {
    let n = w * h;
    if n == 0 || r.river_mask.len() != n || r.eroded_dem.len() != n {
        return 1.0;
    }
    let mut reaches: Vec<bool> = (0..n)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            r.eroded_dem[i] <= params.water_line || (edge && r.river_mask[i])
        })
        .collect();
    for &(x, y) in r.lakes.iter().flat_map(|l| &l.cells) {
        reaches[idx(w, x, y)] = true;
    }
    let routes = route_flow(&r.eroded_dem, w, h, params.drain_basins);
    let (mut rivers, mut connected) = (0usize, 0usize);
    for &i in routes.upstream_first.iter().rev() {
        if r.river_mask[i] {
            reaches[i] |= routes.down[i].is_some_and(|d| reaches[d]);
            rivers += 1;
            connected += usize::from(reaches[i]);
        }
    }
    if rivers == 0 { 1.0 } else { connected as f32 / rivers as f32 }
}

/// True when any cell of `lake` has a `river_mask` cell within Chebyshev distance `radius` (grid `w × h`).
#[must_use]
pub fn lake_touches_river(
    lake: &LakeRegion,
    river_mask: &[bool],
    w: usize,
    h: usize,
    radius: u32,
) -> bool {
    if radius == 0 || river_mask.len() != w * h {
        return false;
    }
    let r = radius as i32;
    lake.cells.iter().any(|&(cx, cy)| {
        for dy in -r..=r {
            for dx in -r..=r {
                let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                if river_mask[ny as usize * w + nx as usize] {
                    return true;
                }
            }
        }
        false
    })
}

/// Order lake regions best-first: score = `cells`, times `(1 + attach_weight)` when river-attached.
/// Stable sort, so equal scores keep the deterministic scan order of [`label_lakes`]. With radius `0` or
/// weight `0` this is the legacy size-only ordering.
fn rank_lakes_by_river_attachment(
    lakes: &mut [LakeRegion],
    river_mask: &[bool],
    w: usize,
    h: usize,
    radius: u32,
    weight: f32,
) {
    let bonus = 1.0 + weight.max(0.0);
    let mut scored: Vec<(f32, LakeRegion)> = lakes
        .iter()
        .map(|l| {
            let base = l.cells.len() as f32;
            let attached = weight > 0.0 && lake_touches_river(l, river_mask, w, h, radius);
            (if attached { base * bonus } else { base }, l.clone())
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (slot, (_, lake)) in lakes.iter_mut().zip(scored) {
        *slot = lake;
    }
}

/// World-map hydrology using full `height_grid` and `WorldGenParams` feature counts.
///
/// `lake_count` limits how many lake regions are returned — ranked by river attachment then size (see
/// [`HydrologyParams::lake_attach_radius_tiles`]); `0` clears the `lakes` list (river / lake masks and
/// accumulation are unchanged).
pub fn compute_hydrology_world(
    width: u32,
    height: u32,
    height_grid: &[f32],
    moisture_grid: Option<&[f32]>,
    params: &HydrologyParams,
    river_count: u32,
    lake_count: u32,
) -> HydrologyResult {
    let mut r =
        solve_rect(width, height, height_grid, params, river_count, moisture_grid, None);
    let mut river_lakes = take_lakes(&mut r, |r, lake| is_river_filled(r, lake, width as usize, params));
    if lake_count == 0 {
        r.lakes.clear();
    } else if r.lakes.len() > lake_count as usize {
        rank_lakes_by_river_attachment(
            &mut r.lakes,
            &r.river_mask,
            width as usize,
            height as usize,
            params.lake_attach_radius_tiles,
            params.lake_attach_weight,
        );
        r.lakes.truncate(lake_count as usize);
    }
    r.lakes.append(&mut river_lakes);
    if params.drain_basins {
        separate_rivers_and_lakes(&mut r, width as usize, params.water_line);
    }
    r
}

/// Smallest mean depth (m) and size (cells) of a basin that counts as a lake left by ice.
const GLACIAL_LAKE_MIN_DEPTH_M: f32 = 2.0;
const GLACIAL_LAKE_MIN_CELLS: usize = 4;
/// Retreat melt (m) that adds half of the largest extra runoff.
const HALF_MELT_RUNOFF_M: f32 = 60.0;

/// [`compute_hydrology_world`] on ground shaped by ice: retreat meltwater adds to runoff, and basins
/// the ice dug stay lakes on top of `lake_count`.
pub fn compute_hydrology_world_after_ice(
    width: u32,
    height: u32,
    height_grid: &[f32],
    moisture_grid: Option<&[f32]>,
    params: &HydrologyParams,
    river_count: u32,
    lake_count: u32,
    ice: &GlacialHistory,
) -> HydrologyResult {
    let (w, h) = (width as usize, height as usize);
    let melt: Vec<f32> = ice.meltwater_m.iter().map(|m| m / (m + HALF_MELT_RUNOFF_M)).collect();
    let mut r =
        solve_rect(width, height, height_grid, params, river_count, moisture_grid, Some(&melt));
    let mut kept = take_lakes(&mut r, |r, lake| {
        is_glacial_lake(lake, &ice.overdeepening_m, w) || is_river_filled(r, lake, w, params)
    });
    let mut others = std::mem::take(&mut r.lakes);
    rank_lakes_by_river_attachment(
        &mut others,
        &r.river_mask,
        w,
        h,
        params.lake_attach_radius_tiles,
        params.lake_attach_weight,
    );
    others.truncate(lake_count as usize);
    kept.append(&mut others);
    r.lakes = kept;
    if params.drain_basins {
        separate_rivers_and_lakes(&mut r, w, params.water_line);
    }
    r
}

/// Move the lakes that match out of `r`.
fn take_lakes(
    r: &mut HydrologyResult,
    matches: impl Fn(&HydrologyResult, &LakeRegion) -> bool,
) -> Vec<LakeRegion> {
    let (taken, left) =
        std::mem::take(&mut r.lakes).into_iter().partition(|lake| matches(r, lake));
    r.lakes = left;
    taken
}

/// A river crosses this basin and it is too deep to cut through.
fn is_river_filled(r: &HydrologyResult, lake: &LakeRegion, w: usize, params: &HydrologyParams) -> bool {
    let cells = || lake.cells.iter().map(|&(x, y)| idx(w, x, y));
    params.drain_basins
        && cells().any(|i| r.river_mask[i])
        && cells().any(|i| r.filled_dem[i] - r.eroded_dem[i] > params.max_breach_depth)
}

fn is_glacial_lake(lake: &LakeRegion, overdeepening_m: &[f32], w: usize) -> bool {
    let depth: f32 = lake
        .cells
        .iter()
        .filter_map(|&(x, y)| overdeepening_m.get(idx(w, x, y)))
        .sum();
    lake.cells.len() >= GLACIAL_LAKE_MIN_CELLS
        && depth / lake.cells.len() as f32 >= GLACIAL_LAKE_MIN_DEPTH_M
}

/// D8 downstream unit flow vectors per cell (presentation-only; `[0,0]` where no downstream).
pub fn flow_direction_grid(filled_dem: &[f32], w: usize, h: usize) -> Vec<[f32; 2]> {
    let n = w.saturating_mul(h);
    if filled_dem.len() != n || n == 0 {
        return Vec::new();
    }
    let down = d8_downstream(filled_dem, w, h);
    let mut out = vec![[0.0f32; 2]; n];
    for y in 0..h as u32 {
        for x in 0..w as u32 {
            let i = idx(w, x, y);
            let Some(j) = down[i] else {
                continue;
            };
            let nx = (j % w) as i32;
            let ny = (j / w) as i32;
            let dx = nx - x as i32;
            let dy = ny - y as i32;
            let len = ((dx * dx + dy * dy) as f32).sqrt();
            if len > 1e-5 {
                out[i] = [dx as f32 / len, dy as f32 / len];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane_dem(w: u32, h: u32) -> Vec<f32> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let fx = x as f32 / (w.saturating_sub(1).max(1) as f32);
                let fy = y as f32 / (h.saturating_sub(1).max(1) as f32);
                v.push(fx * 0.6 + fy * 0.4);
            }
        }
        v
    }

    #[test]
    fn priority_flood_raises_enclosed_pit() {
        let w = 5usize;
        let h = 5usize;
        let mut dem = vec![1.0f32; w * h];
        dem[2 * w + 2] = 0.0;
        let filled = priority_flood_fill(&dem, w, h);
        assert!(
            (filled[2 * w + 2] - 1.0).abs() < 1e-4,
            "center pit should spill up to rim height"
        );
    }

    #[test]
    fn flow_accumulation_deterministic() {
        let w = 8u32;
        let h = 8u32;
        let dem = plane_dem(w, h);
        let p = HydrologyParams::default();
        let a = compute_hydrology_rect(w, h, &dem, &p, 2, None);
        let b = compute_hydrology_rect(w, h, &dem, &p, 2, None);
        assert_eq!(a.accumulation, b.accumulation);
        assert_eq!(a.river_mask, b.river_mask);
        assert_eq!(a.lake_mask, b.lake_mask);
    }

    #[test]
    fn priority_flood_no_pits() {
        let w = 6u32;
        let h = 6u32;
        let dem = plane_dem(w, h);
        let filled = priority_flood_fill(&dem, w as usize, h as usize);
        for i in 0..dem.len() {
            assert!(
                (filled[i] - dem[i]).abs() < 1e-4,
                "planar dem should not change materially at {}",
                i
            );
        }
    }

    #[test]
    fn attached_lake_outranks_larger_detached_lake() {
        let (w, h) = (16usize, 8usize);
        let mut river = vec![false; w * h];
        // Channel column at x = 4, rows 0..8.
        for y in 0..h {
            river[y * w + 4] = true;
        }
        let rect = |x0: u32, y0: u32, ww: u32, hh: u32| LakeRegion {
            cells: (y0..y0 + hh)
                .flat_map(|y| (x0..x0 + ww).map(move |x| (x, y)))
                .collect(),
        };
        let attached = rect(6, 2, 2, 2); // 4 cells, 2 tiles from the channel
        let detached = rect(11, 2, 3, 3); // 9 cells, far from the channel
        assert!(lake_touches_river(&attached, &river, w, h, 2));
        assert!(!lake_touches_river(&detached, &river, w, h, 2));

        let mut lakes = vec![detached.clone(), attached.clone()];
        rank_lakes_by_river_attachment(&mut lakes, &river, w, h, 2, 2.0);
        assert_eq!(lakes[0].cells, attached.cells, "attached ranks first (4 × 3 > 9)");

        // Legacy size-only ordering when the bonus is off.
        let mut lakes = vec![attached, detached.clone()];
        rank_lakes_by_river_attachment(&mut lakes, &river, w, h, 2, 0.0);
        assert_eq!(lakes[0].cells, detached.cells);
    }

    /// A slope to the east edge with a deep closed pit across its middle.
    fn slope_with_pit(w: usize, h: usize) -> Vec<f32> {
        (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let mid = (y - h as f32 * 0.5).abs();
                let slope = 0.9 - x * 0.01 + mid * 0.004;
                let pit = (x - w as f32 * 0.5).abs() < 5.0 && mid < 5.0;
                if pit { slope - 0.2 } else { slope }
            })
            .collect()
    }

    fn draining() -> HydrologyParams {
        HydrologyParams { apply_erosion: false, ..HydrologyParams::default() }.draining_basins(1200.0)
    }

    #[test]
    fn draining_routes_never_climb_and_all_reach_the_edge() {
        let (w, h) = (48usize, 32usize);
        let routes = route_flow(&slope_with_pit(w, h), w, h, true);
        for start in 0..w * h {
            let (mut i, mut hops) = (start, 0);
            while let Some(j) = routes.down[i] {
                assert!(routes.filled[j] <= routes.filled[i], "flow climbs at {i}");
                i = j;
                hops += 1;
                assert!(hops <= w * h, "loop from {start}");
            }
            let (x, y) = (i % w, i / w);
            assert!(x == 0 || y == 0 || x + 1 == w || y + 1 == h, "{start} stops inland at {i}");
        }
    }

    #[test]
    fn all_runoff_leaves_through_the_edge_when_basins_drain() {
        let (w, h) = (48usize, 32usize);
        let routes = route_flow(&slope_with_pit(w, h), w, h, true);
        let acc = accumulate(&routes, vec![1.0; w * h]);
        let out: f32 = (0..w * h).filter(|&i| routes.down[i].is_none()).map(|i| acc[i]).sum();
        assert_eq!(out, (w * h) as f32);
    }

    #[test]
    fn river_leaves_a_lake_and_the_lake_stays_whole() {
        let (w, h) = (48u32, 32u32);
        let dem = slope_with_pit(w as usize, h as usize);
        let p = HydrologyParams { river_acc_quantile: 0.03, ..draining() };
        let r = compute_hydrology_world(w, h, &dem, None, &p, 2, 1);
        assert_eq!(r.lakes.len(), 1);
        for &(x, y) in &r.lakes[0].cells {
            let i = idx(w as usize, x, y);
            assert!(r.lake_mask[i] && !r.river_mask[i], "river cuts the lake at {x},{y}");
        }
        assert!((0..h).any(|y| r.river_mask[idx(w as usize, w - 2, y)]), "no river past the lake");
        assert_eq!(river_sink_fraction(&r, w as usize, h as usize, &p), 1.0);
    }

    #[test]
    fn lakes_dug_by_ice_are_kept_beyond_the_lake_count() {
        let (w, h) = (48u32, 32u32);
        let dem = slope_with_pit(w as usize, h as usize);
        let n = dem.len();
        let ice = |depth: f32| GlacialHistory {
            overdeepening_m: vec![depth; n],
            meltwater_m: vec![0.0; n],
            ..GlacialHistory::default()
        };
        let lakes = |i: &GlacialHistory| {
            compute_hydrology_world_after_ice(w, h, &dem, None, &draining(), 2, 0, i).lakes.len()
        };
        assert_eq!(lakes(&ice(30.0)), 1);
        assert_eq!(lakes(&ice(0.0)), 0);
    }

    #[test]
    fn river_threshold_count() {
        let w = 12u32;
        let h = 12u32;
        let dem = plane_dem(w, h);
        let p = HydrologyParams::default();
        let r = compute_hydrology_rect(w, h, &dem, &p, 3, None);
        let river_cells = r.river_mask.iter().filter(|x| **x).count();
        assert!(river_cells > 0, "expected some high-accumulation channels");
        assert!(r.rivers.len() <= 3);
    }
}
