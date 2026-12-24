//! Glacial history: one cold period of ice advance and retreat, run on the noise elevation before
//! biomes are classified and before rivers are routed (PLAN-GLACIAL-HYDROLOGY-v1).
//!
//! Ice is simulated on ~400 m cells as a plastic sheet: it thickens above the snowline, melts below
//! it, and flows down its own surface once it is thicker than its yield thickness for that slope. It
//! abrades the bed where it moves, carries the debris and drops it where it melts. The bed change is
//! then interpolated back onto the tiles, so relief finer than an ice cell survives.
//!
//! The map is a bounded region, not a planet. Cold belts come from the world's own temperature field,
//! so there is no latitude, axial tilt or wrap-around. Off by default: existing seeds are unchanged.

use noise::NoiseFn;

use super::hydrology::priority_flood_fill;
use super::terrain_noise::build_fbm_perlin;
use crate::ai::faction::rng::derive_keyed_seed;

/// Tunables of the glacial pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlacialParams {
    pub enabled: bool,
    /// Share of the land that lies above the snowline at the height of the cold period. The snowline is
    /// taken from the map itself, so every map with land gets ice, low ones included.
    pub snow_covered_share: f32,
    /// How far (m) the snowline moves over the whole temperature range 0..1.
    pub snowline_temperature_span_m: f32,
    /// Bed abrasion (m) over the whole advance under the fastest ice on rock of middle hardness.
    pub max_abrasion_m: f32,
    pub advance_steps: u32,
    pub retreat_steps: u32,
}

impl Default for GlacialParams {
    fn default() -> Self {
        Self {
            enabled: false,
            snow_covered_share: 0.15,
            snowline_temperature_span_m: 500.0,
            max_abrasion_m: 160.0,
            advance_steps: 30,
            retreat_steps: 10,
        }
    }
}

/// What the ice left behind, per tile (row-major, metres unless noted).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlacialHistory {
    /// Thickest ice during the cold period.
    pub ice_max_m: Vec<f32>,
    /// Rock and till removed by the ice.
    pub erosion_m: Vec<f32>,
    /// Till left on the bed (moraines and ground till).
    pub till_m: Vec<f32>,
    /// Depth of closed basins that were not there before the ice.
    pub overdeepening_m: Vec<f32>,
    /// Ice melted in place during the retreat.
    pub meltwater_m: Vec<f32>,
    /// Rock hardness `0..=1`; soft rock is abraded faster.
    pub bedrock_hardness: Vec<f32>,
}

const ICE_CELL_M: f32 = 400.0;
const YEARS_PER_STEP: f32 = 40.0;
/// Mass balance gradient (m of ice per year, per m above the snowline) and its limits.
const BALANCE_PER_M: f32 = 0.005;
const MAX_SNOW_M_PER_YEAR: f32 = 0.4;
const MAX_MELT_M_PER_YEAR: f32 = 4.0;
/// Yield stress over ice weight, 100 kPa / (910 kg/m³ × 9.81 m/s²): thickness × slope that moves.
const YIELD_HEIGHT_M: f32 = 11.2;
const FLOW_SUBSTEPS: u32 = 4;
/// Ice moved through a cell per step (m) at which abrasion reaches half of its maximum.
const HALF_ABRASION_FLUX_M: f32 = 40.0;
/// Share of the ice in a map-edge cell that leaves the map per flow substep.
const EDGE_OUTFLOW: f32 = 0.5;
/// The snowline climbs this far during the retreat.
const RETREAT_RISE_M: f32 = 900.0;
/// Share of the debris that stays as till; meltwater carries the rest off the map.
const TILL_SHARE: f32 = 0.6;
/// How much relief finer than an ice cell is worn away under the strongest abrasion.
const FINE_RELIEF_WEAR: f32 = 0.5;
/// Ground this far (m) below its surroundings before the ice doubles the abrasion on it.
const VALLEY_DEPTH_M: f32 = 40.0;
/// Surroundings of a cell for that comparison, in ice cells.
const VALLEY_REACH_CELLS: i32 = 6;
const BEDROCK_SEED_KEY: u64 = 7919;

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

/// Inputs of [`glaciate`]: one world raster and its vertical and horizontal scale.
pub struct GlacialTerrain<'a> {
    pub width: usize,
    pub height: usize,
    /// Normalized elevation `0..=1`.
    pub elevation: &'a [f32],
    /// Normalized temperature, about `0..=1`.
    pub temperature: &'a [f32],
    pub meters_per_tile: f32,
    pub elevation_range_m: f32,
    /// Normalized sea level.
    pub water_line: f32,
    pub seed: u64,
    /// Base frequency of the bedrock field (the world's `noise_scale`).
    pub noise_scale: f32,
}

/// Row-major raster of ice cells, sampled bilinearly from tiles.
struct IceGrid {
    w: usize,
    h: usize,
    tiles_per_cell: usize,
}

impl IceGrid {
    fn new(t: &GlacialTerrain<'_>) -> Self {
        let tiles_per_cell = (ICE_CELL_M / t.meters_per_tile.max(1.0)).round().max(1.0) as usize;
        Self {
            w: t.width.div_ceil(tiles_per_cell),
            h: t.height.div_ceil(tiles_per_cell),
            tiles_per_cell,
        }
    }

    fn average(&self, tiles: &[f32], tile_w: usize, tile_h: usize, scale: f32) -> Vec<f32> {
        let k = self.tiles_per_cell;
        let mut out = Vec::with_capacity(self.w * self.h);
        for cy in 0..self.h {
            for cx in 0..self.w {
                let (mut sum, mut n) = (0.0f32, 0u32);
                for y in cy * k..((cy + 1) * k).min(tile_h) {
                    for v in &tiles[y * tile_w + cx * k..y * tile_w + ((cx + 1) * k).min(tile_w)] {
                        sum += v;
                        n += 1;
                    }
                }
                out.push(sum / n.max(1) as f32 * scale);
            }
        }
        out
    }

    /// Bilinear value at the centre of tile `(x, y)`.
    fn at_tile(&self, cells: &[f32], x: usize, y: usize) -> f32 {
        let k = self.tiles_per_cell as f32;
        let axis = |tile: usize, n: usize| {
            let c = ((tile as f32 + 0.5) / k - 0.5).clamp(0.0, (n - 1) as f32);
            let lo = c.floor() as usize;
            (lo, (lo + 1).min(n - 1), c - lo as f32)
        };
        let (x0, x1, fx) = axis(x, self.w);
        let (y0, y1, fy) = axis(y, self.h);
        let row = |r: usize| cells[r * self.w + x0] * (1.0 - fx) + cells[r * self.w + x1] * fx;
        row(y0) * (1.0 - fy) + row(y1) * fy
    }

    fn neighbours(&self, i: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let (x, y) = ((i % self.w) as i32, (i / self.w) as i32);
        D8.iter().filter_map(move |&(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= self.w as i32 || ny >= self.h as i32 {
                return None;
            }
            let dist = if dx != 0 && dy != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
            Some((ny as usize * self.w + nx as usize, dist))
        })
    }
}

/// Ice, bed and debris on the ice cells. All fields in metres.
struct IceSheet<'a> {
    grid: &'a IceGrid,
    bed: Vec<f32>,
    ice: Vec<f32>,
    ice_max: Vec<f32>,
    debris: Vec<f32>,
    till: Vec<f32>,
    eroded: Vec<f32>,
    washed: Vec<f32>,
    retreat_melt: Vec<f32>,
    /// Abrasion factor from the land before the ice: ice is thicker in a valley than on the ridges
    /// beside it and presses harder there. Following the ice itself would feed back on the bed it
    /// has just worn and cut stripes along the ice cells.
    press: Vec<f32>,
    /// Ice that left each cell during the current step.
    flux: Vec<f32>,
}

impl<'a> IceSheet<'a> {
    fn new(grid: &'a IceGrid, bed: Vec<f32>) -> Self {
        let zero = || vec![0.0f32; bed.len()];
        Self {
            grid,
            ice: zero(),
            ice_max: zero(),
            debris: zero(),
            till: zero(),
            eroded: zero(),
            washed: zero(),
            retreat_melt: zero(),
            flux: zero(),
            press: valley_press(grid, &bed),
            bed,
        }
    }

    fn drop_debris(&mut self, i: usize, amount: f32) {
        let till = amount * TILL_SHARE;
        self.debris[i] -= amount;
        self.till[i] += till;
        self.bed[i] += till;
        self.washed[i] += amount - till;
    }

    fn melt(&mut self, i: usize, amount: f32, retreat: bool) {
        let melted = amount.min(self.ice[i]);
        if melted <= 0.0 {
            return;
        }
        let share = melted / self.ice[i];
        self.ice[i] -= melted;
        self.drop_debris(i, self.debris[i] * share);
        if retreat {
            self.retreat_melt[i] += melted;
        }
    }

    /// Snow above the snowline, melt below it. Ice standing in the sea calves.
    fn balance(&mut self, snowline: &[f32], rise_m: f32, sea_m: f32, retreat: bool) {
        for i in 0..self.bed.len() {
            let per_year = if self.bed[i] < sea_m {
                -MAX_MELT_M_PER_YEAR
            } else {
                ((self.bed[i] + self.ice[i] - snowline[i] - rise_m) * BALANCE_PER_M)
                    .clamp(-MAX_MELT_M_PER_YEAR, MAX_SNOW_M_PER_YEAR)
            };
            if per_year > 0.0 {
                self.ice[i] += per_year * YEARS_PER_STEP;
                self.ice_max[i] = self.ice_max[i].max(self.ice[i]);
            } else {
                self.melt(i, -per_year * YEARS_PER_STEP, retreat);
            }
        }
    }

    /// Move ice above its yield thickness down the ice surface, with the debris it holds.
    fn flow(&mut self) {
        let n = self.bed.len();
        let mut ice_delta = vec![0.0f32; n];
        let mut debris_delta = vec![0.0f32; n];
        for i in 0..n {
            if self.ice[i] <= 0.0 {
                continue;
            }
            let surface = self.bed[i] + self.ice[i];
            let drop_to = |(j, dist): (usize, f32)| {
                let drop = surface - self.bed[j] - self.ice[j];
                (drop > 0.0).then_some((j, drop, drop / dist))
            };
            let (mut steepest, mut max_drop, mut total) = (0.0f32, 0.0f32, 0.0f32);
            for (_, drop, grade) in self.grid.neighbours(i).filter_map(drop_to) {
                steepest = steepest.max(grade);
                max_drop = max_drop.max(drop);
                total += grade;
            }
            if total <= 0.0 {
                continue;
            }
            let yield_thickness = YIELD_HEIGHT_M * ICE_CELL_M / steepest;
            let moved = ((self.ice[i] - yield_thickness) * 0.5).min(max_drop * 0.4);
            if moved <= 0.0 {
                continue;
            }
            let load = self.debris[i] * moved / self.ice[i];
            ice_delta[i] -= moved;
            debris_delta[i] -= load;
            for (j, _, grade) in self.grid.neighbours(i).filter_map(drop_to) {
                ice_delta[j] += moved * grade / total;
                debris_delta[j] += load * grade / total;
            }
            self.flux[i] += moved;
        }
        for i in 0..n {
            self.ice[i] = (self.ice[i] + ice_delta[i]).max(0.0);
            self.debris[i] = (self.debris[i] + debris_delta[i]).max(0.0);
            self.ice_max[i] = self.ice_max[i].max(self.ice[i]);
            let (x, y) = (i % self.grid.w, i / self.grid.w);
            if x == 0 || y == 0 || x + 1 == self.grid.w || y + 1 == self.grid.h {
                self.ice[i] *= 1.0 - EDGE_OUTFLOW;
                self.washed[i] += self.debris[i] * EDGE_OUTFLOW;
                self.debris[i] *= 1.0 - EDGE_OUTFLOW;
            }
        }
    }

    /// Wear the bed by the ice that passed. Half of the drive comes from the neighbours, which widens
    /// the trough floor instead of cutting a slot.
    fn abrade(&mut self, per_step_m: f32, hardness: &[f32]) {
        for i in 0..self.bed.len() {
            if self.ice[i] <= 0.0 {
                continue;
            }
            let (sum, n) = self
                .grid
                .neighbours(i)
                .fold((0.0f32, 0u32), |(s, n), (j, _)| (s + self.flux[j], n + 1));
            let drive = 0.5 * (self.flux[i] + sum / n.max(1) as f32);
            let wear = per_step_m * drive / (drive + HALF_ABRASION_FLUX_M) * (1.5 - hardness[i]) * self.press[i];
            let wear = wear.min(self.bed[i].max(0.0));
            self.bed[i] -= wear;
            self.till[i] = (self.till[i] - wear).max(0.0);
            self.eroded[i] += wear;
            self.debris[i] += wear;
        }
    }

    fn run(&mut self, snowline: &[f32], hardness: &[f32], sea_m: f32, p: &GlacialParams) {
        let per_step = p.max_abrasion_m / p.advance_steps.max(1) as f32;
        for step in 0..p.advance_steps + p.retreat_steps {
            let retreat = step >= p.advance_steps;
            let rise = if retreat {
                (step - p.advance_steps + 1) as f32 / p.retreat_steps as f32 * RETREAT_RISE_M
            } else {
                0.0
            };
            self.balance(snowline, rise, sea_m, retreat);
            self.flux.fill(0.0);
            for _ in 0..FLOW_SUBSTEPS {
                self.flow();
            }
            self.abrade(per_step, hardness);
        }
        // Whatever is left stagnates and melts where it lies.
        for i in 0..self.bed.len() {
            self.melt(i, f32::INFINITY, true);
            self.drop_debris(i, self.debris[i]);
        }
    }
}

/// Run the cold period. Returns the new normalized elevation and what the ice left behind, or `None`
/// when the pass is off or the rasters do not match the world size.
#[must_use]
pub fn glaciate(t: &GlacialTerrain<'_>, p: &GlacialParams) -> Option<(Vec<f32>, GlacialHistory)> {
    let n = t.width * t.height;
    if !p.enabled || n == 0 || t.elevation.len() != n || t.temperature.len() != n {
        return None;
    }
    let range = t.elevation_range_m.max(1.0);
    let grid = IceGrid::new(t);
    let bed0 = grid.average(t.elevation, t.width, t.height, range);
    let warmth: Vec<f32> = grid
        .average(t.temperature, t.width, t.height, 1.0)
        .iter()
        .map(|temp| (temp - 0.5) * p.snowline_temperature_span_m)
        .collect();
    let sea_m = t.water_line * range;
    let snowline_m = snowline_for_share(&bed0, &warmth, sea_m, p.snow_covered_share)?;
    let snowline: Vec<f32> = warmth.iter().map(|w| snowline_m + w).collect();
    let hardness = bedrock_hardness(&grid, t);

    let mut sheet = IceSheet::new(&grid, bed0.clone());
    sheet.run(&snowline, &hardness, sea_m, p);

    let mut elevation = Vec::with_capacity(n);
    let mut history = GlacialHistory::default();
    for y in 0..t.height {
        for x in 0..t.width {
            let old = t.elevation[y * t.width + x] * range;
            let base = grid.at_tile(&bed0, x, y);
            let eroded = grid.at_tile(&sheet.eroded, x, y);
            let wear = (eroded / p.max_abrasion_m.max(1.0)).min(1.0) * FINE_RELIEF_WEAR;
            let new = old + grid.at_tile(&sheet.bed, x, y) - base - (old - base) * wear;
            elevation.push((new / range).clamp(0.0, 1.0));
            history.erosion_m.push(eroded);
            history.ice_max_m.push(grid.at_tile(&sheet.ice_max, x, y));
            history.till_m.push(grid.at_tile(&sheet.till, x, y));
            history.meltwater_m.push(grid.at_tile(&sheet.retreat_melt, x, y));
            history.bedrock_hardness.push(grid.at_tile(&hardness, x, y));
        }
    }
    history.overdeepening_m = overdeepening(t, &elevation, range);
    Some((elevation, history))
}

/// See [`IceSheet::press`]: 1 on level ground, up to 2.5 in valleys and down to 0.25 on ridges.
fn valley_press(grid: &IceGrid, bed: &[f32]) -> Vec<f32> {
    let r = VALLEY_REACH_CELLS;
    (0..bed.len())
        .map(|i| {
            let (x, y) = ((i % grid.w) as i32, (i / grid.w) as i32);
            let (mut sum, mut n) = (0.0f32, 0u32);
            for ny in (y - r).max(0)..=(y + r).min(grid.h as i32 - 1) {
                for nx in (x - r).max(0)..=(x + r).min(grid.w as i32 - 1) {
                    if (nx - x).pow(2) + (ny - y).pow(2) <= r * r {
                        sum += bed[ny as usize * grid.w + nx as usize];
                        n += 1;
                    }
                }
            }
            (1.0 + (sum / n as f32 - bed[i]) / VALLEY_DEPTH_M).clamp(0.25, 2.5)
        })
        .collect()
}

/// Snowline (m, at the middle temperature) with `share` of the land above it. `None` without land.
fn snowline_for_share(bed: &[f32], warmth: &[f32], sea_m: f32, share: f32) -> Option<f32> {
    let mut above: Vec<f32> =
        bed.iter().zip(warmth).filter(|(b, _)| **b > sea_m).map(|(b, w)| b - w).collect();
    above.sort_by(|a, b| b.total_cmp(a));
    above.get((above.len() as f32 * share.clamp(0.0, 1.0)) as usize).copied()
}

fn bedrock_hardness(grid: &IceGrid, t: &GlacialTerrain<'_>) -> Vec<f32> {
    let seed = derive_keyed_seed(t.seed, BEDROCK_SEED_KEY);
    let rock = build_fbm_perlin(1.0, 3, seed, 2.0, 0.5);
    let step = f64::from(t.noise_scale) * 0.5 * grid.tiles_per_cell as f64;
    (0..grid.w * grid.h)
        .map(|i| {
            let (x, y) = ((i % grid.w) as f64 + 0.5, (i / grid.w) as f64 + 0.5);
            (rock.get([x * step, y * step, 0.0]) as f32 * 0.5 + 0.5).clamp(0.0, 1.0)
        })
        .collect()
}

fn overdeepening(t: &GlacialTerrain<'_>, after: &[f32], range: f32) -> Vec<f32> {
    let before_fill = priority_flood_fill(t.elevation, t.width, t.height);
    let after_fill = priority_flood_fill(after, t.width, t.height);
    (0..after.len())
        .map(|i| {
            let old_basin = before_fill[i] - t.elevation[i];
            ((after_fill[i] - after[i] - old_basin) * range).max(0.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 160;
    const H: usize = 120;

    /// A mountain block in the west with one valley running east to a plain.
    fn valley() -> Vec<f32> {
        (0..W * H)
            .map(|i| {
                let (x, y) = ((i % W) as f32, (i / W) as f32);
                let ridge = 0.95 - x * 0.0045;
                let side = ((y - H as f32 * 0.5).abs() / 30.0).min(1.0);
                (ridge - 0.25 * (1.0 - side)).max(0.3)
            })
            .collect()
    }

    fn terrain<'a>(elevation: &'a [f32], temperature: &'a [f32]) -> GlacialTerrain<'a> {
        GlacialTerrain {
            width: W,
            height: H,
            elevation,
            temperature,
            meters_per_tile: 100.0,
            elevation_range_m: 1200.0,
            water_line: 0.1,
            seed: 7,
            noise_scale: 0.025,
        }
    }

    fn on() -> GlacialParams {
        GlacialParams { enabled: true, ..GlacialParams::default() }
    }

    #[test]
    fn off_by_default() {
        let (e, t) = (valley(), vec![0.5; W * H]);
        assert!(glaciate(&terrain(&e, &t), &GlacialParams::default()).is_none());
    }

    #[test]
    fn same_seed_gives_same_ground() {
        let (e, t) = (valley(), vec![0.5; W * H]);
        assert_eq!(glaciate(&terrain(&e, &t), &on()), glaciate(&terrain(&e, &t), &on()));
    }

    /// The player asked for an ice age, so a low or warm map gets one too; a map that is all sea cannot.
    #[test]
    fn every_map_with_land_gets_ice() {
        let low: Vec<f32> = valley().iter().map(|e| e * 0.5).collect();
        for (e, warmth) in [(valley(), 2.0), (low, 0.5)] {
            let t = vec![warmth; W * H];
            let (_, history) = glaciate(&terrain(&e, &t), &on()).unwrap();
            let iced = history.ice_max_m.iter().filter(|v| **v > 5.0).count() as f32 / (W * H) as f32;
            assert!((0.1..0.8).contains(&iced), "{iced}");
        }
        assert!(glaciate(&terrain(&[0.05; W * H], &[0.5; W * H]), &on()).is_none());
    }

    #[test]
    fn rock_removed_equals_till_plus_washed_sediment() {
        let (e, t) = (valley(), vec![0.5; W * H]);
        let world = terrain(&e, &t);
        let grid = IceGrid::new(&world);
        let bed0 = grid.average(&e, W, H, 1200.0);
        let mut sheet = IceSheet::new(&grid, bed0.clone());
        let snowline = vec![700.0; bed0.len()];
        sheet.run(&snowline, &vec![0.5; bed0.len()], 120.0, &on());
        let sum = |v: &[f32]| v.iter().map(|x| f64::from(*x)).sum::<f64>();
        let washed = sum(&sheet.washed);
        let lowered = sum(&bed0) - sum(&sheet.bed);
        assert!(washed > 100.0, "the fixture must erode: {washed}");
        assert!((lowered - washed).abs() < washed * 0.01, "lowered {lowered}, washed {washed}");
        assert!(sheet.ice.iter().all(|v| *v == 0.0));
        assert!(sheet.debris.iter().all(|v| v.abs() < 1e-3));
    }

    #[test]
    fn ice_flows_below_the_snowline_and_leaves_till_there() {
        let (e, t) = (valley(), vec![0.5; W * H]);
        let (_, history) = glaciate(&terrain(&e, &t), &on()).unwrap();
        // Snow stays on the highest share of the land; look a little below that.
        let mut heights = e.clone();
        heights.sort_by(f32::total_cmp);
        let snowline = heights[((W * H) as f32 * (1.0 - on().snow_covered_share)) as usize];
        let below: Vec<usize> = (0..W * H).filter(|&i| e[i] < snowline - 0.02).collect();
        assert!(below.iter().any(|&i| history.ice_max_m[i] > 20.0), "no ice tongue");
        assert!(below.iter().any(|&i| history.till_m[i] > 2.0), "no moraine");
    }

    #[test]
    fn soft_rock_is_worn_faster() {
        let (e, t) = (valley(), vec![0.5; W * H]);
        let world = terrain(&e, &t);
        let grid = IceGrid::new(&world);
        let bed0 = grid.average(&e, W, H, 1200.0);
        let worn = |hardness: f32| {
            let mut sheet = IceSheet::new(&grid, bed0.clone());
            sheet.run(&vec![700.0; bed0.len()], &vec![hardness; bed0.len()], 120.0, &on());
            sheet.eroded.iter().sum::<f32>()
        };
        assert!(worn(0.1) > worn(0.9) * 1.5);
    }
}
