//! River sources of the map-wide field (WM-2): where rivers get their water.
//!
//! The world draws each river as a channel (`River` class cells held at a baseline depth in
//! `ref_depth_m`, width grown with the flow). The river is seeded at that depth, so its baseflow is
//! what keeps it there: the uniform-flow discharge of the channel at its baseline depth and its own
//! surface slope, by the Manning law the solver's friction settles to. Fed less it would drain to a film, fed more it would
//! pile up and flood its banks. Each headwater cell injects its column's share, bounded by what the
//! cross-section can carry at [`RIVER_MAX_SPEED_MPS`].
//!
//! A headwater is a river cell that nothing upstream feeds (no river neighbour with a higher water
//! surface) and that drains into a lower river cell: the top of a stream, a lake outlet, or the cell
//! where a river enters the map edge (its upstream lies off the map). Flat standing channels have
//! none. Every other map edge stays an open outflow.
//!
//! A dam on the headwater of a spring lake would stand on its own supply. While such a dam stands, the water
//! rises at the far end of the lake behind it ([`SurfaceWaterField::place_springs`]).
//!
//! A scene can pin the total (`SurfaceWaterBaseflow`): the pinned rate is shared over the derived
//! sources in proportion to their columns. Flow accumulation from world generation is not kept at
//! runtime; the channel mask and baseline depths it produced are, and they are all this needs.

use super::step_kernel::channel_baseflow_m3s;
use super::surface_water::SurfaceWaterField;

/// Fastest cross-section mean speed (m/s) a source may be given (steep mountain streams).
pub const RIVER_MAX_SPEED_MPS: f32 = 1.5;
/// A cell holds baseline water (river / lake / sea) above this depth.
pub const BASELINE_WATER_MIN_M: f32 = 0.05;
/// Water surfaces closer than this are level (no drop between the two cells).
const LEVEL_EPS_M: f32 = 1.0e-3;
/// A lake drains into a river whose surface stands no more than this above its own.
const LAKE_LEVEL_M: f32 = 0.1;

/// One headwater cell and the discharge its channel carries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RiverSource {
    /// Field-local cell index.
    pub cell: u32,
    /// Discharge (m3/s) derived from the headwater's baseline cross-section.
    pub derived_m3s: f32,
}

/// Where the water of one headwater comes from.
#[derive(Clone, Debug)]
struct Spring {
    headwater: u32,
    /// Far end of the lake the river drains; the headwater itself without one.
    lake_end: u32,
    /// Cells between the two: the lake and the level river cells at its outlet.
    reach: Vec<u32>,
}

/// Runtime source set of a field (not saved: re-derived from the world on load).
#[derive(Clone, Debug, Default)]
pub struct RiverSources {
    list: Vec<RiverSource>,
    /// The spring of each source in `list`; empty for explicit sources.
    springs: Vec<Spring>,
    /// Effective injection per cell (m3/s); empty = none.
    rate: Vec<f32>,
    pinned_m3s: Option<f32>,
    /// Arrays were replaced (load): sources must be derived again from the world.
    pub(super) stale: bool,
}

/// How far (cells, through any baseline water) a headwater must have nothing higher: a gap of
/// standing cells in a channel or a noise bump on its bed is not the top of a river.
const HEADWATER_REACH_CELLS: u32 = 8;

impl SurfaceWaterField {
    /// Is there baseline water (river or standing) within `reach` cells of `i`, walking through
    /// baseline water, whose surface stands above `s`? A lake counts as one cell: a river that enters it
    /// anywhere feeds the one that leaves it.
    fn fed_within(&self, i: usize, s: f32, reach: u32, river: &[bool]) -> bool {
        let w = self.width as usize;
        let n = self.ref_depth_m.len();
        let wet = |j: usize| self.ref_depth_m[j] > BASELINE_WATER_MIN_M;
        let mut seen = std::collections::HashSet::from([i]);
        let mut frontier = vec![i];
        for _ in 0..reach {
            let mut next = Vec::new();
            while let Some(c) = frontier.pop() {
                let (x, z) = (c % w, c / w);
                let nb = [
                    (x > 0).then(|| c - 1),
                    (x + 1 < w).then(|| c + 1),
                    (z > 0).then(|| c - w),
                    (c + w < n).then(|| c + w),
                ];
                for j in nb.into_iter().flatten() {
                    if !wet(j) || !seen.insert(j) {
                        continue;
                    }
                    if self.bed_m[j] + self.ref_depth_m[j] > s + LEVEL_EPS_M {
                        return true;
                    }
                    if river[j] {
                        next.push(j);
                    } else {
                        frontier.push(j);
                    }
                }
            }
            frontier = next;
        }
        false
    }

    /// The lake that headwater `i` drains. River cells level with the headwater may lie between the two.
    fn spring_of(&self, i: usize, river: &[bool]) -> Spring {
        let w = self.width as usize;
        let head = self.bed_m[i] + self.ref_depth_m[i];
        let level = |j: usize| {
            let slack = if river[j] { LEVEL_EPS_M } else { LAKE_LEVEL_M };
            self.ref_depth_m[j] > BASELINE_WATER_MIN_M && self.bed_m[j] + self.ref_depth_m[j] >= head - slack
        };
        let mut seen = std::collections::HashSet::from([i]);
        let mut reach = vec![i as u32];
        let mut lake_end = i;
        let mut at = 0;
        while let Some(&c) = reach.get(at) {
            at += 1;
            let c = c as usize;
            if !river[c] {
                lake_end = c;
            }
            let (x, z) = (c % w, c / w);
            let nb = [
                (x > 0).then(|| c - 1),
                (x + 1 < w).then(|| c + 1),
                (z > 0).then(|| c - w),
                (c + w < river.len()).then(|| c + w),
            ];
            reach.extend(nb.into_iter().flatten().filter(|&j| level(j) && seen.insert(j)).map(|j| j as u32));
        }
        Spring { headwater: i as u32, lake_end: lake_end as u32, reach }
    }

    /// Let each river rise at its headwater, or at the far end of its lake while a dam stands in between.
    pub(super) fn place_springs(&mut self) {
        if self.river.springs.is_empty() {
            return;
        }
        let dammed: std::collections::HashSet<u32> =
            self.dams.iter().flat_map(|d| d.cells.iter().map(|&c| c as u32)).collect();
        let mut moved = false;
        for (src, spring) in self.river.list.iter_mut().zip(&self.river.springs) {
            let under = !dammed.is_empty() && spring.reach.iter().any(|c| dammed.contains(c));
            let cell = if under { spring.lake_end } else { spring.headwater };
            moved |= std::mem::replace(&mut src.cell, cell) != cell;
        }
        if moved {
            self.apply_river_rates();
        }
    }

    /// The river neighbour of `i` with the lowest water surface (its downstream direction).
    fn lowest_wet_neighbour(&self, i: usize, river: &[bool]) -> Option<usize> {
        let w = self.width as usize;
        let n = river.len();
        let (x, z) = (i % w, i / w);
        [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (z > 0).then(|| i - w),
            (i + w < n).then(|| i + w),
        ]
        .into_iter()
        .flatten()
        .filter(|&j| river[j])
        .min_by(|&a, &b| {
            (self.bed_m[a] + self.ref_depth_m[a]).total_cmp(&(self.bed_m[b] + self.ref_depth_m[b]))
        })
    }
}

impl RiverSources {
    #[must_use]
    pub fn sources(&self) -> &[RiverSource] {
        &self.list
    }

    /// Injection rate (m3/s) at field cell `i`.
    #[inline]
    #[must_use]
    pub fn rate_at(&self, i: usize) -> f32 {
        self.rate.get(i).copied().unwrap_or(0.0)
    }
}

impl SurfaceWaterField {
    /// Injection rate (m3/s) of the river source at cell `i` (0 = not a source).
    #[inline]
    #[must_use]
    pub fn river_rate_at(&self, i: usize) -> f32 {
        self.river.rate_at(i)
    }

    /// The derived river sources.
    #[must_use]
    pub fn river_sources(&self) -> &[RiverSource] {
        self.river.sources()
    }

    /// Sources must be derived from the world again (arrays were replaced by a load).
    #[must_use]
    pub fn river_sources_stale(&self) -> bool {
        self.river.stale
    }

    /// Derive the headwater sources from the channel mask `river` (one flag per field cell) over
    /// the field's own bed and baseline depths, then publish their rates.
    pub fn derive_river_sources(&mut self, river: &[bool]) {
        let (w, h) = (self.width as usize, self.height as usize);
        let n = w * h;
        self.river.stale = false;
        self.river.list.clear();
        self.river.springs.clear();
        if n == 0 || river.len() != n || self.bed_m.len() != n || self.ref_depth_m.len() != n {
            self.apply_river_rates();
            return;
        }
        let surface = |i: usize| self.bed_m[i] + self.ref_depth_m[i];
        let mut list = Vec::new();
        for i in 0..n {
            if !river[i] || self.ref_depth_m[i] <= BASELINE_WATER_MIN_M {
                continue;
            }
            let (x, z) = (i % w, i / w);
            let s = surface(i);
            let mut neighbours = [usize::MAX; 4];
            if x > 0 {
                neighbours[0] = i - 1;
            }
            if x + 1 < w {
                neighbours[1] = i + 1;
            }
            if z > 0 {
                neighbours[2] = i - w;
            }
            if z + 1 < h {
                neighbours[3] = i + w;
            }
            let mut fed = false;
            let mut drop_m = 0.0_f32;
            for j in neighbours.into_iter().filter(|j| *j != usize::MAX) {
                if !river[j] {
                    continue;
                }
                let sj = surface(j);
                fed |= sj > s + LEVEL_EPS_M;
                if sj < s - LEVEL_EPS_M {
                    drop_m = drop_m.max(s - sj);
                }
            }
            if !fed && drop_m > 0.0 && !self.fed_within(i, s, HEADWATER_REACH_CELLS, river) {
                let h = self.ref_depth_m[i];
                let uniform = channel_baseflow_m3s(self.dx_m, h, drop_m);
                let section = h * self.dx_m * RIVER_MAX_SPEED_MPS;
                list.push(RiverSource { cell: i as u32, derived_m3s: uniform.min(section) });
            }
        }
        // A level run of candidates along the flow (two equal top rows) is one cross-section: keep
        // the most upstream cell of each run, so a channel is fed once, not once per level row.
        let is_cand: std::collections::HashSet<u32> = list.iter().map(|s| s.cell).collect();
        list.retain(|src| {
            let i = src.cell as usize;
            let Some(down) = self.lowest_wet_neighbour(i, river) else { return true };
            // The cell opposite the drop direction is upstream; a level candidate there wins.
            let (x, z, dx, dz) = ((i % w) as i64, (i / w) as i64, (down % w) as i64 - (i % w) as i64, (down / w) as i64 - (i / w) as i64);
            let (ux, uz) = (x - dx, z - dz);
            if ux < 0 || uz < 0 || ux >= w as i64 || uz >= h as i64 {
                return true;
            }
            let up = (uz as usize) * w + ux as usize;
            !(is_cand.contains(&(up as u32)) && surface(up) >= surface(i) - LEVEL_EPS_M)
        });
        self.river.springs = list.iter().map(|s| self.spring_of(s.cell as usize, river)).collect();
        self.river.list = list;
        self.apply_river_rates();
        self.place_springs();
    }

    /// Replace the sources with explicit `(cell, m3/s)` injections (tests, tools).
    pub fn set_river_sources(&mut self, sources: &[(u32, f32)]) {
        self.river.stale = false;
        self.river.pinned_m3s = None;
        self.river.springs.clear();
        self.river.list = sources
            .iter()
            .filter(|(c, q)| (*c as usize) < self.cell_count() && *q > 0.0)
            .map(|(c, q)| RiverSource { cell: *c, derived_m3s: *q })
            .collect();
        self.apply_river_rates();
    }

    /// Pin the total river inflow (m3/s) shared over the sources by cross-section; `None` / 0
    /// releases the pin and every source carries its own channel's discharge.
    pub fn pin_river_inflow(&mut self, pinned_m3s: Option<f32>) {
        let pin = pinned_m3s.filter(|q| *q > 0.0);
        if pin != self.river.pinned_m3s {
            self.river.pinned_m3s = pin;
            self.apply_river_rates();
        }
    }

    /// Publish the per-cell injection, the total (`inflow_m3s`) and the tiles that must run.
    fn apply_river_rates(&mut self) {
        let n = self.cell_count();
        let derived_total: f64 = self.river.list.iter().map(|s| f64::from(s.derived_m3s)).sum();
        let count = self.river.list.len().max(1) as f32;
        self.river.rate.clear();
        let mut total = 0.0_f64;
        if !self.river.list.is_empty() {
            self.river.rate.resize(n, 0.0);
            for k in 0..self.river.list.len() {
                let s = self.river.list[k];
                let q = match self.river.pinned_m3s {
                    Some(p) if derived_total > 0.0 => p * (f64::from(s.derived_m3s) / derived_total) as f32,
                    Some(p) => p / count,
                    None => s.derived_m3s,
                };
                self.river.rate[s.cell as usize] += q;
                total += f64::from(q);
            }
        }
        self.inflow_m3s = total as f32;
        let w = self.width.max(1);
        let mut tiles: Vec<u32> = Vec::new();
        for s in &self.river.list {
            let t = self.tiles.tile_of(s.cell % w, s.cell / w) as u32;
            if !tiles.contains(&t) {
                tiles.push(t);
            }
        }
        for &t in &tiles {
            self.tiles.touch_tile(t as usize);
        }
        self.tiles.inflow_tiles = tiles;
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec2;

    use super::*;

    /// `w x h` map, bed falling toward z = 0 by `fall` m per row; a river `x0..x1` wide at `depth`.
    fn stream(w: u32, h: u32, x0: u32, x1: u32, depth: f32, fall: f32) -> (SurfaceWaterField, Vec<bool>) {
        let n = (w * h) as usize;
        let mut bed = vec![0.0_f32; n];
        for z in 0..h {
            for x in 0..w {
                // Banks 20 m above the channel keep the river in its bed.
                let bank = if (x0..x1).contains(&x) { 0.0 } else { 20.0 };
                bed[(z * w + x) as usize] = fall * z as f32 + 5.0 + bank;
            }
        }
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, h, bed, 0.0);
        let mut river = vec![false; n];
        for z in 0..h {
            for x in x0..x1 {
                let i = f.idx(x, z);
                f.depth_m[i] = depth;
                f.ref_depth_m[i] = depth;
                river[i] = true;
            }
        }
        f.recompute_mass();
        (f, river)
    }

    /// The river that enters at the upstream map edge gets one source per channel cell there; a
    /// channel's discharge is its cross-section times the reference speed.
    #[test]
    fn a_river_entering_the_map_is_sourced_across_its_channel() {
        let (mut f, river) = stream(64, 64, 30, 34, 2.0, 0.05);
        f.derive_river_sources(&river);
        let cells: Vec<u32> = f.river_sources().iter().map(|s| s.cell).collect();
        assert_eq!(cells.len(), 4, "one source per channel cell at the entry: {cells:?}");
        assert!(cells.iter().all(|c| *c / 64 == 63), "all at the upstream edge");
        let want: f32 = f.river_sources().iter().map(|s| s.derived_m3s).sum();
        assert!(want > 0.0 && want <= 4.0 * 2.0 * f.dx_m * RIVER_MAX_SPEED_MPS + 1e-3, "rate {want} within the cross-section cap");
        assert!((f.inflow_m3s - want).abs() < 1e-3, "inflow {} vs derived {want}", f.inflow_m3s);
        assert!(f.tile_stats().2 > 0, "the source tiles are awake");
    }

    /// A gap in the channel mask (standing cells mid-river) does not start a new river below it,
    /// and two level rows at the top are one cross-section, not two.
    #[test]
    fn a_river_out_of_a_lake_has_a_source_only_when_no_river_feeds_the_lake() {
        // One channel falls from row 59 to row 0 through a lake 30 rows long that stands at its outlet's level.
        let feeds = |inflow: bool| {
            let (mut f, mut river) = stream(3, 60, 1, 2, 1.0, 0.1);
            let cell = |z: usize| z * 3 + 1;
            let level = f.bed_m[cell(19)] + f.ref_depth_m[cell(19)];
            for z in 20..60 {
                if z < 50 {
                    river[cell(z)] = false;
                    f.bed_m[cell(z)] = level - 2.0;
                    f.ref_depth_m[cell(z)] = 2.0;
                } else if !inflow {
                    river[cell(z)] = false;
                    f.ref_depth_m[cell(z)] = 0.0;
                }
            }
            f.derive_river_sources(&river);
            f.river_sources().iter().map(|s| s.cell as usize / 3).collect::<Vec<_>>()
        };
        assert_eq!(feeds(true), [59], "the river above the lake is the only source");
        assert_eq!(feeds(false), [19], "a spring lake feeds its own river");
    }

    /// A dam on the outlet of a spring lake, also where the river runs level at first, has the spring behind it.
    #[test]
    fn a_dam_on_a_spring_has_the_water_behind_it() {
        for level_top in [false, true] {
            let (mut f, mut river) = stream(3, 60, 1, 2, 1.0, 0.1);
            let cell = |z: usize| z * 3 + 1;
            let level = f.bed_m[cell(19)] + f.ref_depth_m[cell(19)];
            for z in 20..60 {
                river[cell(z)] = false;
                f.bed_m[cell(z)] = level - 2.0;
                f.ref_depth_m[cell(z)] = 2.0;
            }
            let head = if level_top { 18 } else { 19 };
            f.bed_m[cell(head)] = f.bed_m[cell(19)];
            f.wired = true;
            f.derive_river_sources(&river);
            let rows = |f: &SurfaceWaterField| f.river_sources().iter().map(|s| s.cell as usize / 3).collect::<Vec<_>>();
            let inflow = f.inflow_m3s;
            assert_eq!(rows(&f), [head]);
            let dam = |z: i32| [IVec2::new(0, z), IVec2::new(1, z), IVec2::new(2, z)];
            f.install_barrier_tiles(&dam(10), 5.0);
            assert_eq!(rows(&f), [head], "a dam further down leaves the spring alone");
            f.install_barrier_tiles(&dam(19), 5.0);
            assert_eq!((rows(&f), f.inflow_m3s), (vec![59], inflow));
            f.apply_barrier_breach(true, 0.0);
            assert_eq!(rows(&f), [head], "without the dam the river rises where it did");
        }
    }

    #[test]
    fn gaps_and_level_top_rows_do_not_add_sources() {
        let (mut f, mut river) = stream(64, 64, 30, 34, 2.0, 0.05);
        // Standing (not river) cells across the channel mid-way: still baseline water.
        for x in 30..34 {
            river[f.idx(x, 30)] = false;
        }
        // The top two rows level.
        for x in 30..34 {
            let (a, b) = (f.idx(x, 63), f.idx(x, 62));
            f.bed_m[a] = f.bed_m[b];
        }
        f.derive_river_sources(&river);
        let cells: Vec<u32> = f.river_sources().iter().map(|s| s.cell).collect();
        assert_eq!(cells.len(), 4, "one cross-section of sources: {cells:?}");
        // The level top row has no drop of its own: the first row that drops is the source.
        assert!(cells.iter().all(|c| *c / 64 >= 62), "sources at the top only: {cells:?}");
    }

    /// A flat channel (standing water) is nobody's headwater, and a pin is shared by cross-section.
    #[test]
    fn flat_channels_have_no_source_and_a_pin_is_shared_over_the_sources() {
        let (mut flat, river) = stream(32, 32, 10, 14, 2.0, 0.0);
        flat.derive_river_sources(&river);
        assert!(flat.river_sources().is_empty() && flat.inflow_m3s == 0.0);

        let (mut f, river) = stream(64, 64, 30, 34, 2.0, 0.05);
        f.derive_river_sources(&river);
        f.pin_river_inflow(Some(220.0));
        assert!((f.inflow_m3s - 220.0).abs() < 1e-2, "pinned total {}", f.inflow_m3s);
        let first = f.river_sources()[0].cell as usize;
        assert!((f.river_rate_at(first) - 55.0).abs() < 1e-2, "even cross-sections share evenly");
        f.pin_river_inflow(None);
        let derived: f32 = f.river_sources().iter().map(|s| s.derived_m3s).sum();
        assert!((f.inflow_m3s - derived).abs() < 1e-3, "released pin returns to the derived rate");
    }

    /// A river fed at its source reaches steady flow down its channel: the same discharge passes
    /// every cross-section below the source, and the river keeps what it is given (open map edges
    /// carry it away; nothing is lost on the way).
    #[test]
    fn a_river_fed_at_its_source_reaches_steady_flow_down_its_channel() {
        let (mut f, river) = stream(48, 48, 20, 24, 2.0, 0.2);
        f.derive_river_sources(&river);
        let q_in = f.inflow_m3s;
        assert!(q_in > 10.0);
        for _ in 0..1500 {
            f.advance(1.0);
        }
        let section = |f: &SurfaceWaterField, z: u32| -> f32 {
            (20..24).map(|x| f.qy_m3s[f.idx(x, z)].abs()).sum()
        };
        let (upper, mid, lower) = (section(&f, 40), section(&f, 24), section(&f, 8));
        for (name, q) in [("upper", upper), ("mid", mid), ("lower", lower)] {
            assert!((q - q_in).abs() < 0.15 * q_in, "{name} reach carries {q} of {q_in} m3/s");
        }
        assert!(f.mass_error_frac < 1e-3, "books balance: {}", f.mass_error_frac);
    }
}
