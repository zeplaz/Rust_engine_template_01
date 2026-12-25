//! DF-2 / WM-1 â€” `SurfaceWaterField` sole writer: one map-sized field, 2D virtual pipes solved
//! over active tiles only ([`super::tiles`], [`super::step_kernel`]) plus a level pool for the
//! reservoir window of the primary dam.
//!
//! No GPU readback. Render/UI read snapshots only (DF-3).

use std::sync::Arc;

use rayon::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::dam_faces::{DamAxis, DamFlows, DamOps, DamSite, FaceFlows};
use super::rain::RainSoil;
use super::sources::RiverSources;
use super::step_kernel::{wave_substeps, StepScratch};
use super::tiles::WaterTileGrid;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

pub const G_MPS2: f32 = 9.81;
pub const SURFACE_WATER_SCHEMA_V1: u32 = 1;

/// Solve mode of the current step (WM-3: the 2D solver is the only truth).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Reflect, Serialize, Deserialize)]
pub enum SurfaceWaterMode {
    /// Time-skip far-field fill: the primary dam's reservoir window is one flat level pool; the
    /// rest of the map still steps in 2D at a capped dt (see [`FAR_FIELD_2D_DT_CAP_S`]).
    #[default]
    LevelPool,
    /// 2D virtual-pipes shallow water everywhere (real time).
    VirtualPipes,
}

/// Level-pool storage while the dam is intact.
#[derive(Clone, Debug, Reflect, Serialize, Deserialize, PartialEq)]
pub struct ReservoirLevelPool {
    pub stage_m: f32,
    pub storage_m3: f64,
    pub area_m2: f64,
    pub bed_min_m: f32,
}

impl Default for ReservoirLevelPool {
    fn default() -> Self {
        Self {
            stage_m: 0.0,
            storage_m3: 0.0,
            area_m2: 0.0,
            bed_min_m: 0.0,
        }
    }
}

/// Spillway sill below the dam crest (m): the freeboard a full reservoir keeps (real dams
/// spill here; the embankment crest is never the spill crest).
pub const SPILLWAY_FREEBOARD_M: f32 = 3.0;
/// Emergency (ungated) spillway width as a share of the gated spillway length.
/// Sized so the design inflow passes with ~1.5 m head over the sill: a full pool keeps
/// ~1.5 m freeboard under the crest (0.8 m let the first 2D wave overtop).
pub const EMERGENCY_SPILLWAY_SHARE: f32 = 2.0;
/// Design flood for spillway sizing, as a multiple of the river's inflow at the dam.
pub const SPILLWAY_DESIGN_FLOOD_FACTOR: f32 = 1.25;
/// Head over the sill (m) at which the emergency bay alone passes the design flood.
pub const SPILLWAY_DESIGN_HEAD_M: f32 = 2.0;

/// Barrier / outlet / spillway params â€” player dam, hydro plant, or scenario-fed.
#[derive(Clone, Debug, Default, Reflect, Serialize, Deserialize, PartialEq)]
pub struct BarrierHydraulics {
    /// Crest elevation along barrier cells (world metres). 0 = no barrier.
    pub barrier_crest_m: Vec<f32>,
    pub spillway_length_m: f32,
    pub outlet_area_m2: f32,
    /// Mid-level outlet orifice area (augment / irrigation path).
    #[serde(default)]
    pub mid_outlet_area_m2: f32,
    pub turbine_design_m3s: f32,
    pub min_release_m3s: f32,
    pub spillway_c: f32,
    pub orifice_cd: f32,
    /// Installed footprint barrier: lowest bed under it and the dam height above that bed
    /// (metres). Per-column damage lowers a column's crest from `invert + height` (DW-3).
    #[serde(default)]
    pub barrier_invert_m: f32,
    #[serde(default)]
    pub barrier_height_m: f32,
    /// Some column stands below the full crest (damaged / breached notch): flow must route in
    /// 2D through the notch, never the level pool.
    #[serde(default)]
    pub barrier_damaged: bool,
    /// Save payload only (empty on a live field): every installed dam, broken columns included.
    /// Filled by [`SurfaceWaterField::hydraulics_for_save`], taken by `rebuild_runtime`.
    #[serde(default)]
    pub barrier_sites: Vec<SavedDamSite>,
}

/// One installed dam as saved: its footprint cells and as-built numbers.
#[derive(Clone, Debug, Default, Reflect, Serialize, Deserialize, PartialEq)]
pub struct SavedDamSite {
    pub cells: Vec<u32>,
    pub invert_m: f32,
    pub height_m: f32,
}

impl BarrierHydraulics {
    #[must_use]
    pub fn default_earth_fill(outlet_area_m2: f32) -> Self {
        Self {
            barrier_crest_m: Vec::new(),
            spillway_length_m: 40.0,
            outlet_area_m2,
            mid_outlet_area_m2: (outlet_area_m2 * 0.55).max(1.0),
            turbine_design_m3s: 80.0,
            min_release_m3s: 15.0,
            spillway_c: 1.7,
            orifice_cd: 0.6,
            barrier_invert_m: 0.0,
            barrier_height_m: 0.0,
            barrier_damaged: false,
            barrier_sites: Vec::new(),
        }
    }

    /// Size the spillways to the river a dam is built on: the ungated emergency bay alone passes
    /// the design flood ([`SPILLWAY_DESIGN_FLOOD_FACTOR`] x the river's inflow) at
    /// [`SPILLWAY_DESIGN_HEAD_M`] over the sill, so a full pool behind shut gates keeps freeboard
    /// under the crest. Never shrinks below the stock length. A fixed 40 m spillway on a
    /// ~1100 m3/s river needed ~4 m over a 3 m-freeboard sill: every impound overtopped and
    /// washed the earth dam out before it ran (12-10 runs).
    pub fn size_spillways_for_inflow(&mut self, inflow_m3s: f32) {
        let q = inflow_m3s.max(0.0) * SPILLWAY_DESIGN_FLOOD_FACTOR;
        let per_m = self.spillway_c * EMERGENCY_SPILLWAY_SHARE * SPILLWAY_DESIGN_HEAD_M.powf(1.5);
        if per_m > 0.0 {
            self.spillway_length_m = self.spillway_length_m.max(q / per_m);
        }
    }

    /// Ungated emergency spillway over the sill ([`SPILLWAY_FREEBOARD_M`] below the crest): a
    /// full reservoir passes its inflow here even with every gate shut, so the embankment only
    /// overtops (and erodes) in a flood larger than the spillway.
    #[must_use]
    pub fn emergency_spillway_flow_m3s(&self, head_over_sill_m: f32) -> f32 {
        let h = head_over_sill_m.max(0.0);
        if h <= 0.0 {
            return 0.0;
        }
        self.spillway_c * self.spillway_length_m * EMERGENCY_SPILLWAY_SHARE * h.powf(1.5)
    }

    /// Gated spillway weir: Q = CÂ·LÂ·gateÂ·H^1.5 (`head_m` = stage âˆ’ sill).
    #[must_use]
    pub fn spillway_flow_m3s(&self, head_m: f32, gate_open01: f32) -> f32 {
        let h = head_m.max(0.0);
        if h <= 0.0 || gate_open01 <= 0.0 {
            return 0.0;
        }
        self.spillway_c * self.spillway_length_m * gate_open01.clamp(0.0, 1.0) * h.powf(1.5)
    }

    /// Uncontrolled crest overflow when stage exceeds the embankment / freeboard crest â€”
    /// fires even with gates shut (force-close / hack / experiment path).
    #[must_use]
    pub fn overtopping_flow_m3s(&self, head_above_crest_m: f32) -> f32 {
        let h = head_above_crest_m.max(0.0);
        if h <= 0.0 {
            return 0.0;
        }
        // Slightly higher C than gated bay: sheet flow over the embankment crest.
        self.spillway_c * 1.05 * self.spillway_length_m * h.powf(1.5)
    }

    /// Orifice / bottom outlet: Q = CdÂ·AÂ·âˆš(2gh)
    #[must_use]
    pub fn outlet_flow_m3s(&self, head_m: f32, outlet_open01: f32) -> f32 {
        Self::orifice_flow_m3s(self.orifice_cd, self.outlet_area_m2, head_m, outlet_open01)
    }

    /// Mid-level outlet orifice (same formula, separate area).
    #[must_use]
    pub fn mid_outlet_flow_m3s(&self, head_m: f32, mid_open01: f32) -> f32 {
        let area = if self.mid_outlet_area_m2 > 0.0 {
            self.mid_outlet_area_m2
        } else {
            self.outlet_area_m2 * 0.55
        };
        Self::orifice_flow_m3s(self.orifice_cd, area, head_m, mid_open01)
    }

    #[must_use]
    fn orifice_flow_m3s(cd: f32, area_m2: f32, head_m: f32, open01: f32) -> f32 {
        let h = head_m.max(0.0);
        if h <= 0.0 || open01 <= 0.0 || area_m2 <= 0.0 {
            return 0.0;
        }
        cd * area_m2 * open01.clamp(0.0, 1.0) * (2.0 * G_MPS2 * h).sqrt()
    }
}

/// Hypsometric curve of the cells a level pool can fill: stage <-> stored volume over the real bed.
#[derive(Debug)]
struct PoolCurve {
    beds: Vec<f32>,
    /// `prefix[k]` = sum of the lowest `k` beds (f64).
    prefix: Vec<f64>,
    cell_a: f64,
}

impl PoolCurve {
    /// `beds` ascending.
    fn new(beds: Vec<f32>, cell_a: f64) -> Self {
        let mut prefix = Vec::with_capacity(beds.len() + 1);
        prefix.push(0.0);
        let mut acc = 0.0_f64;
        for b in &beds {
            acc += f64::from(*b);
            prefix.push(acc);
        }
        Self { beds, prefix, cell_a }
    }

    fn is_empty(&self) -> bool {
        self.beds.is_empty()
    }

    /// Volume held at `stage` (m3): every cell below it holds `stage - bed`.
    fn volume_at(&self, stage: f64) -> f64 {
        let k = self.beds.partition_point(|b| f64::from(*b) < stage);
        self.cell_a * (k as f64 * stage - self.prefix[k]).max(0.0)
    }

    /// Wet area at `stage` (m2).
    fn wet_area_m2(&self, stage: f32) -> f64 {
        self.beds.partition_point(|b| *b < stage) as f64 * self.cell_a
    }

    /// Stage whose volume equals `volume`; `None` for an empty curve.
    fn stage_for(&self, volume: f64) -> Option<f32> {
        let n = self.beds.len();
        if n == 0 {
            return None;
        }
        let v = volume.max(0.0);
        if v <= 0.0 {
            return Some(self.beds[0]);
        }
        // Smallest k >= 1 such that a lake exactly reaching bed k already holds >= `v`.
        let (mut lo, mut hi) = (1_usize, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.volume_at(f64::from(self.beds[mid])) >= v {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let k = lo.min(n);
        Some(((v / self.cell_a + self.prefix[k]) / k as f64) as f32)
    }
}

/// The last [`PoolCurve`] and the beds, in field order, it was sorted from. Reused while the pool
/// reads the same beds, so no writer of beds, crests or the window has to invalidate it.
#[derive(Clone, Debug)]
struct PoolBedCache {
    beds_in_field_order: Vec<f32>,
    curve: Arc<PoolCurve>,
}

/// Level-pool window padding around a dam's footprint (cells): the reservoir the pool paints.
/// `_X` across the river (along the dam), `_Z` along the river; named for the north-south
/// river they were tuned on and swapped for a river running along x.
pub const POOL_WINDOW_PAD_X: u32 = 48;
pub const POOL_WINDOW_PAD_Z: u32 = 64;

/// Local cell rectangle `[x0, x1) x [z0, z1)` where the primary dam's level pool lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolWindow {
    pub x0: u32,
    pub z0: u32,
    pub x1: u32,
    pub z1: u32,
}

/// Longest 2D span (s) a far-field fill step still solves for the rest of the map: the reach below
/// the dam and every other river keep flowing at this capped dt while the reservoir window is
/// filled in one reduction.
pub const FAR_FIELD_2D_DT_CAP_S: f32 = 4.0;
/// A time-skip step shorter than this is solved in 2D end to end.
pub const FAR_FIELD_MIN_DT_S: f32 = 30.0;

/// A real-time [`SurfaceWaterField::advance`] under way: its sub-steps can be spread over frames.
#[derive(Clone, Copy, Debug)]
pub struct WaterAdvance {
    dt_s: f32,
    sub_dt_s: f32,
    left: u32,
    mass_before_m3: f64,
    net_m3: f64,
    ms: f32,
    /// Water clock of the field it belongs to (another value = the field was replaced).
    flow_elapsed_s: f64,
}

impl WaterAdvance {
    /// Sub-steps still to run.
    #[must_use]
    pub fn left(&self) -> u32 {
        self.left
    }

    /// Wall time spent on it so far (ms).
    #[must_use]
    pub fn ms(&self) -> f32 {
        self.ms
    }
}

/// Map-sized surface-water field â€” sole sim water depth/flux authority (DF-2, WM-1).
#[derive(Resource, Clone, Debug, Reflect)]
#[reflect(Resource)]
pub struct SurfaceWaterField {
    pub schema_version: u32,
    pub wired: bool,
    pub mode: SurfaceWaterMode,
    /// World-tile origin (inclusive) of the field (0,0 for the map-sized field).
    pub origin_x: i32,
    pub origin_z: i32,
    pub width: u32,
    pub height: u32,
    pub dx_m: f32,
    pub depth_m: Vec<f32>,
    pub bed_m: Vec<f32>,
    /// DW-4: top (world metres) of a standing structure on the cell; 0 = none. Water passes a
    /// face only when its stage clears the higher of the two tops, like the dam crest â€” but kept
    /// apart from `barrier_crest_m` so a building never becomes the dam's spill crest.
    pub obstacle_top_m: Vec<f32>,
    pub qx_m3s: Vec<f32>,
    pub qy_m3s: Vec<f32>,
    pub wet_since_s: Vec<f32>,
    /// Baseline river depth per cell (the world's static river the field was seeded from). Open
    /// map edges drain only down to this depth and the level-pool downstream reach hands over to
    /// it without a step (OP-10); north-edge river cells are the inflow cells. Empty = none.
    pub ref_depth_m: Vec<f32>,
    pub pool: ReservoirLevelPool,
    pub hydraulics: BarrierHydraulics,
    /// Total river inflow (m3/s): the sum of the river sources' injection (`sources.rs`).
    pub inflow_m3s: f32,
    /// Rain the ground did not take in the latest rain pass, over the whole map (m3/s); 0 when dry.
    pub rain_runoff_m3s: f32,
    /// Seconds of sim time the field has been advanced (the solver's own clock).
    pub elapsed_s: f64,
    /// Seconds the 2D flow has actually run: equal to `elapsed_s` in real time, but a time skip
    /// adds only its capped 2D step. Processes driven by the flow (dam scour) count these.
    pub flow_elapsed_s: f64,
    pub outlet_flow_m3s: f32,
    pub mid_outlet_flow_m3s: f32,
    pub spillway_flow_m3s: f32,
    /// Free overflow when stage > crest (gates closed still overtop).
    pub overtopping_flow_m3s: f32,
    /// Turbine penstock flow that actually left the pool (availability-capped).
    pub turbine_flow_m3s: f32,
    pub breach_flow_m3s: f32,
    /// Which side of the primary dam is upstream (`None` until install).
    pub barrier_axis: Option<DamAxis>,
    pub mass_m3: f64,
    pub mass_error_frac: f64,
    pub solver_ms: f32,
    /// Chunks whose water moved since the last [`Self::take_dirty_chunks`].
    pub dirty_chunks: Vec<IVec2>,
    /// Tile activity (which tiles are stepped / asleep).
    #[reflect(ignore)]
    pub(super) tiles: WaterTileGrid,
    /// Reused flux / limiter buffers.
    #[reflect(ignore)]
    pub(super) scratch: StepScratch,
    /// River headwater sources (WM-2).
    #[reflect(ignore)]
    pub(super) river: RiverSources,
    /// Rain, soil store and the slow pass state (WM-2).
    #[reflect(ignore)]
    pub(super) rain: RainSoil,
    /// Installed dams, each with its own control and faces (the first is the primary: its
    /// reservoir window is the far-field fill).
    #[reflect(ignore)]
    pub(super) dams: Vec<DamSite>,
    /// Far-field step in progress: the primary dam's release, fed to its toe as a source.
    #[reflect(ignore)]
    pub(super) far_release: Option<FaceFlows>,
    /// Level-pool window of the primary dam (`None` = whole field).
    #[reflect(ignore)]
    pub(super) pool_window: Option<PoolWindow>,
    /// Sorted pool beds of the latest step (derived, not saved).
    #[reflect(ignore)]
    pool_cache: Option<PoolBedCache>,
}

impl Default for SurfaceWaterField {
    fn default() -> Self {
        Self {
            schema_version: SURFACE_WATER_SCHEMA_V1,
            wired: false,
            mode: SurfaceWaterMode::VirtualPipes,
            origin_x: 0,
            origin_z: 0,
            width: 0,
            height: 0,
            dx_m: TILE_METRES_GAMEPLAY,
            depth_m: Vec::new(),
            bed_m: Vec::new(),
            obstacle_top_m: Vec::new(),
            qx_m3s: Vec::new(),
            qy_m3s: Vec::new(),
            wet_since_s: Vec::new(),
            ref_depth_m: Vec::new(),
            pool: ReservoirLevelPool::default(),
            hydraulics: BarrierHydraulics::default_earth_fill(8.0),
            inflow_m3s: 0.0,
            rain_runoff_m3s: 0.0,
            elapsed_s: 0.0,
            flow_elapsed_s: 0.0,
            outlet_flow_m3s: 0.0,
            mid_outlet_flow_m3s: 0.0,
            spillway_flow_m3s: 0.0,
            overtopping_flow_m3s: 0.0,
            turbine_flow_m3s: 0.0,
            breach_flow_m3s: 0.0,
            barrier_axis: None,
            mass_m3: 0.0,
            mass_error_frac: 0.0,
            solver_ms: 0.0,
            dirty_chunks: Vec::new(),
            tiles: WaterTileGrid::default(),
            scratch: StepScratch::default(),
            river: RiverSources::default(),
            rain: RainSoil::default(),
            dams: Vec::new(),
            far_release: None,
            pool_window: None,
            pool_cache: None,
        }
    }
}

impl SurfaceWaterField {
    #[inline]
    #[must_use]
    pub fn cell_count(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    #[inline]
    #[must_use]
    pub fn idx(&self, lx: u32, lz: u32) -> usize {
        (lz as usize) * (self.width as usize) + (lx as usize)
    }

    /// Centre of the primary dam's cells in world metres (x east, y = z rows), if one is
    /// installed. Read-only helper for presentation / capture.
    #[must_use]
    pub fn primary_dam_centre_m(&self) -> Option<Vec2> {
        let dam = self.dams.first()?;
        if dam.cells.is_empty() || self.width == 0 {
            return None;
        }
        let w = self.width as usize;
        let sum = dam.cells.iter().fold(Vec2::ZERO, |acc, &i| {
            acc + Vec2::new((self.origin_x + (i % w) as i32) as f32, (self.origin_z + (i / w) as i32) as f32)
        });
        Some((sum / dam.cells.len() as f32 + Vec2::splat(0.5)) * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY)
    }

    #[inline]
    #[must_use]
    pub fn contains_world(&self, wx: i32, wz: i32) -> bool {
        wx >= self.origin_x
            && wz >= self.origin_z
            && wx < self.origin_x + self.width as i32
            && wz < self.origin_z + self.height as i32
    }

    /// DW-1: the ground under world tile `(wx, wz)` moved by `delta_m` (crater / rim / rubble /
    /// fill). Lowered ground keeps its water column (the surface follows the bed down and the
    /// neighbours flow in). Raised ground takes the place of the water it is laid into: that
    /// volume is pushed to the lower neighbours (mass conserved) instead of being lifted on top
    /// of the fill to pour off it. Returns false when the tile is outside the ROI. Barrier
    /// crests stay absolute.
    pub fn apply_bed_delta(&mut self, wx: i32, wz: i32, delta_m: f32) -> bool {
        if !self.wired || !self.contains_world(wx, wz) || self.bed_m.len() != self.cell_count() {
            return false;
        }
        let i = self.idx((wx - self.origin_x) as u32, (wz - self.origin_z) as u32);
        self.bed_m[i] += delta_m;
        if delta_m > 0.0 {
            self.displace_water_from_fill(i, delta_m);
        }
        self.pool.bed_min_m = self.pool.bed_min_m.min(self.bed_m[i]);
        // The ground moved under (possibly) standing water: wake the tile so the surface re-levels.
        self.tiles.touch_cell(i as u32 % self.width, i as u32 / self.width);
        true
    }

    /// Fill `raise_m` laid into cell `i`'s water: the displaced volume (up to the depth there)
    /// goes to the 4-neighbours whose surface lies below this cell's, shared by how far below.
    /// With no lower neighbour the water stays on the fill. A cell left dry loses its face flux.
    fn displace_water_from_fill(&mut self, i: usize, raise_m: f32) {
        let depth = self.depth_m.get(i).copied().unwrap_or(0.0);
        let moved = depth.min(raise_m);
        if moved <= 0.0 {
            return;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let (x, z) = (i % w, i / w);
        let here = self.bed_m[i] + depth - moved;
        let mut sinks = [(0usize, 0.0f32); 4];
        let mut k = 0;
        let mut total = 0.0;
        for (ok, j) in [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < w, i + 1),
            (z > 0, i.wrapping_sub(w)),
            (z + 1 < h, i + w),
        ] {
            if !ok {
                continue;
            }
            let drop = here - self.surface_at(j);
            if drop > 0.0 {
                sinks[k] = (j, drop);
                k += 1;
                total += drop;
            }
        }
        if total <= 0.0 {
            return;
        }
        self.depth_m[i] = depth - moved;
        for &(j, drop) in &sinks[..k] {
            self.depth_m[j] += moved * drop / total;
            self.tiles.touch_cell((j % w) as u32, (j / w) as u32);
        }
        if self.depth_m[i] <= 0.0 {
            self.depth_m[i] = 0.0;
            if let Some(q) = self.qx_m3s.get_mut(i) {
                *q = 0.0;
            }
            if let Some(q) = self.qy_m3s.get_mut(i) {
                *q = 0.0;
            }
            if x > 0 {
                self.qx_m3s[i - 1] = 0.0;
            }
            if z > 0 {
                self.qy_m3s[i - w] = 0.0;
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn depth_at_world(&self, wx: i32, wz: i32) -> Option<f32> {
        if !self.contains_world(wx, wz) || !self.wired {
            return None;
        }
        let lx = (wx - self.origin_x) as u32;
        let lz = (wz - self.origin_z) as u32;
        self.depth_m.get(self.idx(lx, lz)).copied()
    }

    #[inline]
    #[must_use]
    pub fn surface_at(&self, i: usize) -> f32 {
        self.bed_m.get(i).copied().unwrap_or(0.0) + self.depth_m.get(i).copied().unwrap_or(0.0)
    }

    /// Allocate / reset the field buffers. Topology from bed; depths cleared.
    pub fn allocate(
        &mut self,
        origin_x: i32,
        origin_z: i32,
        width: u32,
        height: u32,
        bed: Vec<f32>,
        inflow_m3s: f32,
    ) {
        let n = (width as usize).saturating_mul(height as usize);
        assert_eq!(bed.len(), n, "bed length must match ROI");
        self.schema_version = SURFACE_WATER_SCHEMA_V1;
        self.wired = true;
        self.origin_x = origin_x;
        self.origin_z = origin_z;
        self.width = width;
        self.height = height;
        self.dx_m = TILE_METRES_GAMEPLAY;
        self.bed_m = bed;
        self.depth_m = vec![0.0; n];
        self.qx_m3s = vec![0.0; n];
        self.qy_m3s = vec![0.0; n];
        self.wet_since_s = vec![0.0; n];
        self.ref_depth_m = vec![0.0; n];
        self.inflow_m3s = inflow_m3s;
        self.rain_runoff_m3s = 0.0;
        self.elapsed_s = 0.0;
        self.breach_flow_m3s = 0.0;
        self.overtopping_flow_m3s = 0.0;
        self.mid_outlet_flow_m3s = 0.0;
        self.turbine_flow_m3s = 0.0;
        self.barrier_axis = None;
        self.hydraulics.barrier_crest_m = vec![0.0; n];
        self.obstacle_top_m = vec![0.0; n];
        self.pool.bed_min_m = self
            .bed_m
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        if !self.pool.bed_min_m.is_finite() {
            self.pool.bed_min_m = 0.0;
        }
        self.pool.stage_m = self.pool.bed_min_m;
        self.pool.storage_m3 = 0.0;
        self.recompute_mass();
        self.mass_error_frac = 0.0;
        self.dirty_chunks.clear();
        self.tiles = WaterTileGrid::new(width, height, origin_x, origin_z);
        self.scratch = StepScratch::default();
        self.river = RiverSources::default();
        self.reset_rain_soil();
        self.dams.clear();
        self.far_release = None;
        self.pool_window = None;
        self.mark_all_chunks_dirty();
    }

    /// Queue every chunk of the field for the substrate projection (no tile is woken).
    pub fn mark_all_chunks_dirty(&mut self) {
        self.tiles.mark_all_dirty();
        let mut tg = std::mem::take(&mut self.tiles);
        tg.flush_dirty_into(&mut self.dirty_chunks);
        self.tiles = tg;
    }

    /// True when some chunk's water moved and is waiting for [`Self::take_dirty_chunks`].
    #[must_use]
    pub fn has_pending_dirty(&self) -> bool {
        !self.dirty_chunks.is_empty() || self.tiles.has_pending_dirty()
    }

    /// Take the chunks whose water moved (tile-level changes + touches), clearing the queue.
    pub fn take_dirty_chunks(&mut self) -> Vec<IVec2> {
        let mut tg = std::mem::take(&mut self.tiles);
        tg.flush_dirty_into(&mut self.dirty_chunks);
        let taken = std::mem::take(&mut self.dirty_chunks);
        tg.clear_chunk_mask(&taken);
        self.tiles = tg;
        taken
    }

    /// Tiles in the field / tiles stepped by the latest step / tiles still awake.
    #[must_use]
    pub fn tile_stats(&self) -> (usize, usize, usize) {
        (self.tiles.tile_count(), self.tiles.active_count(), self.tiles.awake_count())
    }

    /// Wake every tile (tests, tools that wrote depth directly).
    pub fn wake_all_tiles(&mut self) {
        self.tiles.touch_all();
    }

    /// Wake the tile of a world cell (anything that changed water or ground there).
    pub fn touch_world(&mut self, wx: i32, wz: i32) {
        if self.contains_world(wx, wz) {
            self.tiles.touch_cell((wx - self.origin_x) as u32, (wz - self.origin_z) as u32);
        }
    }

    /// Rebuild the runtime state that is not saved (tile activity, dam sites, boundary cells)
    /// from the field arrays. Call after the arrays were replaced (load).
    pub fn rebuild_runtime(&mut self) {
        let (w, h) = (self.width, self.height);
        self.tiles = WaterTileGrid::new(w, h, self.origin_x, self.origin_z);
        self.scratch = StepScratch::default();
        self.river = RiverSources::default();
        self.river.stale = true;
        self.reset_rain_soil();
        self.dams.clear();
        self.pool_window = None;
        let n = self.hydraulics.barrier_crest_m.len();
        for saved in std::mem::take(&mut self.hydraulics.barrier_sites) {
            let cells: Vec<usize> = saved.cells.iter().map(|&i| i as usize).filter(|&i| i < n).collect();
            let axis = self.dam_axis_of(&cells);
            let mut site = DamSite::new(cells, saved.invert_m, saved.height_m, axis, None);
            site.damaged = self.below_built_crest(&site);
            self.dams.push(site);
        }
        // Saves without a dam list: one dam from the standing crest cells.
        let cells: Vec<usize> = self
            .hydraulics
            .barrier_crest_m
            .iter()
            .enumerate()
            .filter(|(_, c)| **c > 0.0)
            .map(|(i, _)| i)
            .collect();
        if !self.dams.is_empty() {
            self.adopt_primary_dam();
        } else if !cells.is_empty() {
            // The river's direction is read again from the bed (it is not saved).
            let axis = self.dam_axis_of(&cells);
            let (invert_m, height_m) = (self.hydraulics.barrier_invert_m, self.hydraulics.barrier_height_m);
            let damaged = self.hydraulics.barrier_damaged;
            self.dams.push(DamSite { damaged, ..DamSite::new(cells, invert_m, height_m, axis, None) });
            self.adopt_primary_dam();
        }
        self.tiles.touch_wet(&self.depth_m);
        self.mark_all_chunks_dirty();
    }

    /// The hydraulics as written to a save: with the dam list, which the crest cells alone cannot
    /// give back (a broken column has no crest).
    #[must_use]
    pub fn hydraulics_for_save(&self) -> BarrierHydraulics {
        let mut h = self.hydraulics.clone();
        h.barrier_sites = self
            .dams
            .iter()
            .map(|d| SavedDamSite {
                cells: d.cells.iter().map(|&i| i as u32).collect(),
                invert_m: d.invert_m,
                height_m: d.height_m,
            })
            .collect();
        h
    }

    /// Does any column of `dam` stand below the crest it was built to?
    fn below_built_crest(&self, dam: &DamSite) -> bool {
        let built = dam.invert_m + dam.height_m * 0.999;
        dam.height_m > 0.0
            && dam.cells.iter().any(|&i| self.hydraulics.barrier_crest_m.get(i).is_some_and(|c| *c < built))
    }

    /// A loaded dam has no owner yet. Its re-committed site installs again: take ownership and
    /// keep the saved crest, so broken columns stay open. False when no loaded dam is there.
    fn bind_loaded_dam(&mut self, cells: &[usize], owner: Option<Entity>) -> bool {
        if owner.is_none() {
            return false;
        }
        // Subset, not equality: a save without a dam list only knew the standing columns.
        let Some(k) = self.dams.iter().position(|d| {
            d.owner.is_none() && d.height_m > 0.0 && d.cells.iter().all(|c| cells.contains(c))
        }) else {
            return false;
        };
        self.dams[k].owner = owner;
        self.dams[k].cells = cells.to_vec();
        self.dams[k].damaged = self.below_built_crest(&self.dams[k]);
        self.hydraulics.barrier_damaged = self.dams.iter().any(|d| d.damaged);
        if k == 0 {
            self.adopt_primary_dam();
        }
        true
    }

    /// The dam body is solid: water standing in `cells` moves to the first non-barrier cell
    /// upstream (against the river), volume kept. Otherwise the crest traps it and a water
    /// column pokes through the dam forever.
    fn push_water_upstream(&mut self, cells: &[usize], axis: DamAxis) {
        let (w, h) = (self.width as i32, self.height as i32);
        let up = -axis.downstream;
        for &i in cells {
            let d = self.depth_m[i];
            if d <= 0.0 {
                continue;
            }
            let mut p = IVec2::new(i as i32 % w, i as i32 / w) + up;
            while p.x >= 0 && p.y >= 0 && p.x < w && p.y < h {
                let j = (p.y * w + p.x) as usize;
                if self.hydraulics.barrier_crest_m[j] <= 0.0 {
                    self.depth_m[j] += d;
                    self.depth_m[i] = 0.0;
                    self.tiles.touch_cell(p.x as u32, p.y as u32);
                    break;
                }
                p += up;
            }
        }
    }

    /// Is any dam crest standing (> 0.5 m)?
    #[must_use]
    pub fn has_barrier(&self) -> bool {
        self.dams
            .iter()
            .any(|d| d.cells.iter().any(|&i| self.hydraulics.barrier_crest_m.get(i).is_some_and(|c| *c > 0.5)))
    }

    /// The level-pool window (the whole field until a dam is installed).
    #[must_use]
    pub fn window(&self) -> PoolWindow {
        self.pool_window.unwrap_or(PoolWindow { x0: 0, z0: 0, x1: self.width, z1: self.height })
    }

    /// Wet cells (>= [`super::WET_DEPTH_M`]) inside the pool window: the dam's own neighbourhood,
    /// what scene counters mean by "inundated".
    #[must_use]
    pub fn wet_cells_in_pool_window(&self) -> u32 {
        let (win, w) = (self.window(), self.width as usize);
        let mut n = 0;
        for z in win.z0..win.z1 {
            let row = z as usize * w;
            n += self.depth_m[row + win.x0 as usize..row + win.x1 as usize]
                .iter()
                .filter(|d| **d >= super::WET_DEPTH_M)
                .count() as u32;
        }
        n
    }

    fn touch_window(&mut self) {
        let win = self.window();
        self.tiles.touch_rect(win.x0, win.z0, win.x1, win.z1);
    }

    /// Record a dam (replacing one with the same owner / cells) and adopt the first as primary.
    fn register_dam(&mut self, cells: Vec<usize>, invert_m: f32, height_m: f32, axis: DamAxis, owner: Option<Entity>) {
        let w = self.width.max(1);
        for &i in &cells {
            self.tiles.touch_cell(i as u32 % w, i as u32 / w);
        }
        let site = DamSite::new(cells, invert_m, height_m, axis, owner);
        let at = self
            .dams
            .iter()
            .position(|d| (owner.is_some() && d.owner == owner) || d.cells == site.cells);
        let primary = match at {
            Some(k) => {
                // A re-installed dam keeps its control.
                let ops = self.dams[k].ops;
                self.dams[k] = site;
                self.dams[k].ops = ops;
                k == 0
            }
            None => {
                self.dams.push(site);
                self.dams.len() == 1
            }
        };
        if primary {
            self.adopt_primary_dam();
        }
        self.place_springs();
    }

    /// The first dam drives the level pool, the outlets and the hydraulics mirror.
    fn adopt_primary_dam(&mut self) {
        let Some(site) = self.dams.first() else {
            return;
        };
        let (w, h) = (self.width.max(1), self.height);
        let (mut x0, mut z0, mut x1, mut z1) = (u32::MAX, u32::MAX, 0_u32, 0_u32);
        for &i in &site.cells {
            let (x, z) = (i as u32 % w, i as u32 / w);
            x0 = x0.min(x);
            z0 = z0.min(z);
            x1 = x1.max(x);
            z1 = z1.max(z);
        }
        // Pad more along the river (the reservoir reaches upstream) than across it.
        let (pad_x, pad_z) = if site.axis.river_along_x() {
            (POOL_WINDOW_PAD_Z, POOL_WINDOW_PAD_X)
        } else {
            (POOL_WINDOW_PAD_X, POOL_WINDOW_PAD_Z)
        };
        let win = PoolWindow {
            x0: x0.saturating_sub(pad_x),
            z0: z0.saturating_sub(pad_z),
            x1: (x1 + pad_x + 1).min(w),
            z1: (z1 + pad_z + 1).min(h),
        };
        self.hydraulics.barrier_invert_m = site.invert_m;
        self.hydraulics.barrier_height_m = site.height_m;
        self.hydraulics.barrier_damaged = self.dams.iter().any(|d| d.damaged);
        self.barrier_axis = Some(site.axis);
        self.pool_window = Some(win);
        // Stage readouts are measured from the lowest ground of the reservoir window.
        let wu = w as usize;
        let mut lo = f32::INFINITY;
        for z in win.z0..win.z1 {
            for b in &self.bed_m[z as usize * wu + win.x0 as usize..z as usize * wu + win.x1 as usize] {
                lo = lo.min(*b);
            }
        }
        if lo.is_finite() {
            self.pool.bed_min_m = lo;
            self.pool.stage_m = self.pool.stage_m.max(lo);
        }
    }

    pub fn recompute_mass(&mut self) {
        let cell_a = (self.dx_m as f64) * (self.dx_m as f64);
        // Part sums added in order: the same total whatever the threads.
        let parts: Vec<f64> =
            self.depth_m.par_chunks(1 << 16).map(|c| c.iter().map(|h| f64::from(*h)).sum::<f64>()).collect();
        self.mass_m3 = parts.iter().sum::<f64>() * cell_a;
    }

    /// Copy world static water depth into the field (one fluid, CLOSE-W3). Returns wet cells seeded.
    pub fn seed_from_static_depth(&mut self, st: &super::WorldStaticWaterDepth) -> u32 {
        if !self.wired || st.width == 0 {
            return 0;
        }
        let mut wet = 0;
        for lz in 0..self.height {
            for lx in 0..self.width {
                let wx = self.origin_x + lx as i32;
                let wz = self.origin_z + lz as i32;
                if wx < 0 || wz < 0 || wx as u32 >= st.width || wz as u32 >= st.height {
                    continue;
                }
                let d = st.depth_m.get(wz as usize * st.width as usize + wx as usize).copied().unwrap_or(0.0);
                if d > 0.05 {
                    let i = self.idx(lx, lz);
                    self.depth_m[i] = d.max(self.depth_m[i]);
                    if let Some(r) = self.ref_depth_m.get_mut(i) {
                        *r = d;
                    }
                    wet += 1;
                }
            }
        }
        self.recompute_mass();
        self.tiles.touch_wet(&self.depth_m);
        wet
    }

    /// Level standing water at rest, so seeded still water does not slosh the moment the solver
    /// runs. The sea (any body with an `ocean` cell) sits at `sea_level_m`. A lake sits at its own
    /// outlet: the lowest water surface on its rim (a dry bank's ground, or the surface of the
    /// river leaving it, so run [`Self::seed_from_static_depth`] first). An upland lake far above
    /// the sea is full, not dry. Lake cells whose bed lies above that level stay dry (the DEM
    /// says the basin is shallower there). Baseline depth follows. Returns cells set.
    pub fn seed_standing_water(&mut self, standing: &[bool], ocean: &[bool], sea_level_m: f32) -> u32 {
        let n_cells = self.depth_m.len();
        if !self.wired || standing.len() != n_cells || ocean.len() != n_cells {
            return 0;
        }
        let (w, h) = (self.width as i32, self.height as i32);
        let mut seen = vec![false; n_cells];
        let mut body: Vec<usize> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut n = 0;
        for start in 0..n_cells {
            if !standing[start] || seen[start] {
                continue;
            }
            // One 4-connected body: its cells, whether it is sea, and its outlet surface.
            body.clear();
            stack.push(start);
            seen[start] = true;
            let mut sea = false;
            let mut outlet = f32::INFINITY;
            while let Some(i) = stack.pop() {
                body.push(i);
                sea |= ocean[i];
                let (x, z) = ((i % w as usize) as i32, (i / w as usize) as i32);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    if nx < 0 || nz < 0 || nx >= w || nz >= h {
                        continue;
                    }
                    let j = nz as usize * w as usize + nx as usize;
                    if standing[j] {
                        if !seen[j] {
                            seen[j] = true;
                            stack.push(j);
                        }
                    } else {
                        outlet = outlet.min(self.bed_m[j] + self.depth_m[j].max(0.0));
                    }
                }
            }
            let surface = if sea || !outlet.is_finite() { sea_level_m } else { outlet };
            for &i in &body {
                let d = (surface - self.bed_m[i]).max(0.0);
                self.depth_m[i] = d;
                if let Some(r) = self.ref_depth_m.get_mut(i) {
                    *r = d;
                }
                n += 1;
            }
        }
        self.recompute_mass();
        self.tiles.touch_wet(&self.depth_m);
        n
    }

    /// Seed a northâ†’south river corridor with baseflow depth.
    pub fn seed_river_corridor(&mut self, center_x_world: i32, half_width: u32, depth_m: f32) {
        if !self.wired {
            return;
        }
        let half = half_width.max(1) as i32;
        for lz in 0..self.height {
            for lx in 0..self.width {
                let wx = self.origin_x + lx as i32;
                if (wx - center_x_world).abs() <= half {
                    let i = self.idx(lx, lz);
                    self.depth_m[i] = depth_m.max(self.depth_m[i]);
                    if let Some(r) = self.ref_depth_m.get_mut(i) {
                        *r = depth_m;
                    }
                }
            }
        }
        self.recompute_mass();
        self.tiles.touch_wet(&self.depth_m);
    }

    /// Spill crest of the primary dam: the LOWEST positive crest cell (water leaves over the
    /// lowest point â€” the channel). Cells under the dam's ends keep their bank ground as crest, so
    /// the max was bank height and the spillway / overtopping head was never reached. With no
    /// dam recorded, the lowest crest cell anywhere. 0 = none.
    #[must_use]
    pub fn channel_crest_m(&self) -> f32 {
        if let Some(d) = self.dams.first() {
            return d.crest_m(&self.hydraulics.barrier_crest_m);
        }
        let c = self
            .hydraulics
            .barrier_crest_m
            .iter()
            .copied()
            .filter(|c| *c > 0.0)
            .fold(f32::INFINITY, f32::min);
        if c.is_finite() { c } else { 0.0 }
    }

    /// Install a barrier across a world-z row (dam at narrows).
    /// `crest_height_m` is the dam's height above the lowest bed in the span; the stored crest
    /// is that absolute elevation (level crest), never below a cell's own bed. Absolute crest
    /// values broke once the bed became real terrain metres (CLOSE-W3): a "40 m" crest sat under
    /// a 300 m valley floor and blocked nothing.
    /// `center_world_x` defaults to the field's mid-x when `None`.
    pub fn install_barrier_row(
        &mut self,
        world_z: i32,
        crest_height_m: f32,
        half_span: u32,
        center_world_x: Option<i32>,
    ) {
        if !self.wired || !self.contains_world(self.origin_x, world_z) {
            return;
        }
        let lz = (world_z - self.origin_z) as u32;
        let cx_world = center_world_x.unwrap_or(self.origin_x + (self.width as i32) / 2);
        let cx = cx_world - self.origin_x;
        let half = half_span.max(1) as i32;
        let span: Vec<usize> = (0..self.width as i32)
            .filter(|lx| (lx - cx).abs() <= half)
            .map(|lx| self.idx(lx as u32, lz))
            .collect();
        let invert = span.iter().map(|&i| self.bed_m[i]).fold(f32::INFINITY, f32::min);
        if !invert.is_finite() {
            return;
        }
        let crest_abs = invert + crest_height_m.max(0.0);
        for &i in &span {
            self.hydraulics.barrier_crest_m[i] = crest_abs.max(self.bed_m[i]);
        }
        let axis = self.dam_axis_of(&span);
        // A bare row has no column damage model (height 0).
        self.register_dam(span, invert, 0.0, axis, None);
    }

    /// Install the barrier on explicit world tiles (a dam's footprint â€” DF-4.4 crest profile).
    /// Level crest at `crest_height_m` above the lowest footprint bed; never below a cell's bed.
    /// Upstream for the level pool starts above the footprint's highest row.
    pub fn install_barrier_tiles(&mut self, tiles: &[IVec2], crest_height_m: f32) {
        self.install_barrier_tiles_for(tiles, crest_height_m, None);
    }

    /// [`Self::install_barrier_tiles`] for a dam owned by `owner` (several dams may stand on the
    /// map; each keeps its own crest cells and damage state).
    pub fn install_barrier_tiles_for(&mut self, tiles: &[IVec2], crest_height_m: f32, owner: Option<Entity>) {
        if !self.wired {
            return;
        }
        let cells: Vec<(usize, u32)> = tiles
            .iter()
            .filter(|t| self.contains_world(t.x, t.y))
            .map(|t| {
                let lz = (t.y - self.origin_z) as u32;
                (self.idx((t.x - self.origin_x) as u32, lz), lz)
            })
            .collect();
        let invert = cells.iter().map(|&(i, _)| self.bed_m[i]).fold(f32::INFINITY, f32::min);
        if !invert.is_finite() {
            return;
        }
        let idxs: Vec<usize> = cells.iter().map(|&(i, _)| i).collect();
        if self.bind_loaded_dam(&idxs, owner) {
            return;
        }
        let crest_abs = invert + crest_height_m.max(0.0);
        for &i in &idxs {
            self.hydraulics.barrier_crest_m[i] = crest_abs.max(self.bed_m[i]);
        }
        let axis = self.dam_axis_of(&idxs);
        self.push_water_upstream(&idxs, axis);
        self.register_dam(idxs, invert, crest_height_m.max(0.0), axis, owner);
        self.recompute_mass();
    }

    /// Which way the river crosses the dam on `cells`. First the bed on either side
    /// ([`crate::terrain::valley_axis::downstream_by_ground`]): the same ground the solver moves
    /// the river over, so the dam and the water agree on which way is downhill. On ground too
    /// flat to tell, the way the water is already flowing through the footprint; else -z.
    fn dam_axis_of(&self, cells: &[usize]) -> DamAxis {
        use crate::terrain::valley_axis::{downstream_by_ground, span_normal};
        /// Net discharge (m3/s) across the footprint below which the flow cannot tell either.
        const FLOW_MIN_M3S: f32 = 0.1;
        let w = self.width.max(1) as usize;
        let tiles: Vec<IVec2> = cells.iter().map(|&i| IVec2::new((i % w) as i32, (i / w) as i32)).collect();
        let by_ground = downstream_by_ground(&tiles, |t| {
            (t.x >= 0 && t.y >= 0 && (t.x as u32) < self.width && (t.y as u32) < self.height)
                .then(|| self.bed_m[t.y as usize * w + t.x as usize])
        });
        let by_flow = || {
            let normal = span_normal(&tiles)?;
            let q: f32 = cells
                .iter()
                .map(|&i| {
                    let qx = self.qx_m3s.get(i).copied().unwrap_or(0.0);
                    let qy = self.qy_m3s.get(i).copied().unwrap_or(0.0);
                    qx * normal.x as f32 + qy * normal.y as f32
                })
                .sum();
            (q.abs() > FLOW_MIN_M3S).then(|| if q > 0.0 { normal } else { -normal })
        };
        let down = by_ground.or_else(by_flow).unwrap_or(IVec2::NEG_Y);
        DamAxis::of_cells(cells, w, down)
    }

    /// Upstream of the primary dam (local cell). With no dam: the upper half in z.
    #[inline]
    #[must_use]
    pub fn is_upstream(&self, lx: u32, lz: u32) -> bool {
        match self.barrier_axis {
            Some(a) => a.is_upstream(lx, lz),
            None => lz >= self.height / 2,
        }
    }

    /// [`Self::is_upstream`] for a cell index.
    #[inline]
    #[must_use]
    pub fn is_upstream_cell(&self, i: usize) -> bool {
        let w = self.width.max(1) as usize;
        self.is_upstream((i % w) as u32, (i / w) as u32)
    }

    /// Downstream direction of the dam standing on `tiles` (world tiles): the dam that owns the
    /// first footprint cell inside the field, else the primary dam, else -z.
    #[must_use]
    pub fn dam_downstream_of_tiles(&self, tiles: &[IVec2]) -> IVec2 {
        let cell = tiles
            .iter()
            .find(|t| self.contains_world(t.x, t.y))
            .map(|t| self.idx((t.x - self.origin_x) as u32, (t.y - self.origin_z) as u32));
        cell.and_then(|i| self.dams.iter().find(|d| d.cells.contains(&i)))
            .or(self.dams.first())
            .map_or(IVec2::NEG_Y, |d| d.axis.downstream)
    }

    /// Wall top on cell `i` for the face flux: dam crest or standing structure, whichever is higher.
    #[inline]
    #[must_use]
    pub fn wall_top_m(&self, i: usize) -> f32 {
        let o = self.obstacle_top_m.get(i).copied().unwrap_or(0.0);
        self.hydraulics.barrier_crest_m[i].max(o)
    }

    /// DW-4: set / clear structure tops (`top_above_ground_m` <= 0 clears). Water standing in a
    /// newly walled cell moves to its lowest open neighbour (volume kept).
    pub fn set_obstacles(&mut self, cells: &[(IVec2, f32)]) {
        if !self.wired {
            return;
        }
        if self.obstacle_top_m.len() != self.bed_m.len() {
            self.obstacle_top_m = vec![0.0; self.bed_m.len()];
        }
        let (w, h) = (self.width as i32, self.height as i32);
        for &(t, top) in cells {
            if !self.contains_world(t.x, t.y) {
                continue;
            }
            let (lx, lz) = (t.x - self.origin_x, t.y - self.origin_z);
            let i = self.idx(lx as u32, lz as u32);
            if top <= 0.0 {
                self.obstacle_top_m[i] = 0.0;
                self.tiles.touch_cell(lx as u32, lz as u32);
                continue;
            }
            self.obstacle_top_m[i] = self.bed_m[i] + top;
            self.tiles.touch_cell(lx as u32, lz as u32);
            let d = self.depth_m[i];
            if d > 0.0 {
                let open = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .map(|(dx, dz)| (lx + dx, lz + dz))
                    .filter(|&(x, z)| x >= 0 && z >= 0 && x < w && z < h)
                    .map(|(x, z)| self.idx(x as u32, z as u32))
                    .filter(|&j| self.obstacle_top_m[j] <= 0.0 && self.hydraulics.barrier_crest_m[j] <= 0.0)
                    .min_by(|&a, &b| self.surface_at(a).total_cmp(&self.surface_at(b)));
                if let Some(j) = open {
                    self.depth_m[j] += d;
                    self.depth_m[i] = 0.0;
                    self.tiles.touch_cell((j % self.width as usize) as u32, (j / self.width as usize) as u32);
                }
            }
        }
        self.recompute_mass();
    }

    /// DW-3: per-column crest from damage. `frac` = remaining height fraction of each dam
    /// column (1 = intact, 0 = gone). A column's crest is `invert + height * frac`, never below
    /// its own bed; a gone column holds nothing (crest 0), so water pours through the notch
    /// and the face velocity there erodes it further. Each column belongs to the dam whose
    /// footprint holds it (several dams may stand on the map). Returns true if any crest changed.
    pub fn set_barrier_column_fractions(&mut self, cols: &[(IVec2, f32)]) -> bool {
        if !self.wired || self.dams.iter().all(|d| d.height_m <= 0.0) {
            return false;
        }
        let mut changed = false;
        let mut raised: Vec<(usize, usize)> = Vec::new();
        for &(t, frac) in cols {
            if !self.contains_world(t.x, t.y) {
                continue;
            }
            let (lx, lz) = ((t.x - self.origin_x) as u32, (t.y - self.origin_z) as u32);
            let i = self.idx(lx, lz);
            let Some(k) = self.dams.iter().position(|d| d.height_m > 0.0 && d.cells.contains(&i)) else {
                continue;
            };
            let (invert, height) = (self.dams[k].invert_m, self.dams[k].height_m);
            let f = frac.clamp(0.0, 1.0);
            let crest = if f <= 0.0 { 0.0 } else { (invert + height * f).max(self.bed_m[i]) };
            if (self.hydraulics.barrier_crest_m[i] - crest).abs() > 1e-3 {
                if crest > self.hydraulics.barrier_crest_m[i] {
                    raised.push((i, k));
                }
                self.hydraulics.barrier_crest_m[i] = crest;
                self.tiles.touch_cell(lx, lz);
                changed = true;
            }
        }
        // After every column of the batch stands again, so water does not stop in a gap about to close.
        for (i, k) in raised {
            let axis = self.dams[k].axis;
            self.push_water_upstream(&[i], axis);
        }
        if changed {
            // Any column below full makes the barrier a notch; a full repair ends that.
            for k in 0..self.dams.len() {
                if self.dams[k].height_m > 0.0 {
                    self.dams[k].damaged = self.below_built_crest(&self.dams[k]);
                }
            }
            self.hydraulics.barrier_damaged = self.dams.iter().any(|d| d.damaged);
        }
        changed
    }

    /// Clear crest and/or arm a breach outflow (destroy cascade â†’ stage falls).
    /// Sole writer path for crest tear-down; coolers trip via stage, not scene hacks.
    pub fn apply_barrier_breach(&mut self, clear_crest: bool, breach_flow_m3s: f32) {
        self.apply_barrier_breach_for(None, clear_crest, breach_flow_m3s);
    }

    /// Breach of the dam owned by `owner` (`None` = every dam). A crest clear that names one of
    /// several dams tears down only that dam; the rest keep holding.
    pub fn apply_barrier_breach_for(&mut self, owner: Option<Entity>, clear_crest: bool, breach_flow_m3s: f32) {
        if !self.wired {
            return;
        }
        let only = owner
            .filter(|_| self.dams.len() > 1)
            .and_then(|o| self.dams.iter().position(|d| d.owner == Some(o)));
        if clear_crest {
            // A cleared crest is a breach: the barrier no longer holds (notch flag drives the
            // 2D mode and the S7 breach clock even when no breach flow was given).
            self.hydraulics.barrier_damaged = true;
            let w = self.width.max(1);
            match only {
                Some(k) => {
                    let site = self.dams.remove(k);
                    for i in site.cells {
                        self.hydraulics.barrier_crest_m[i] = 0.0;
                        self.tiles.touch_cell(i as u32 % w, i as u32 / w);
                    }
                    if k == 0 {
                        self.adopt_primary_dam();
                    }
                }
                None => {
                    self.hydraulics.barrier_crest_m.fill(0.0);
                    self.dams.clear();
                    // Immediate storage dump so reservoir-pool intakes see stage collapse.
                    let pulse = (breach_flow_m3s.max(0.0) as f64) * 120.0;
                    let dump = self.pool.storage_m3 * 0.85 + pulse;
                    self.pool.storage_m3 = (self.pool.storage_m3 - dump).max(0.0);
                    let area = self.pool.area_m2.max(1.0);
                    self.pool.stage_m = self.pool.bed_min_m + (self.pool.storage_m3 / area) as f32;
                    // The wall is gone: the whole reservoir window must run again.
                    self.touch_window();
                }
            }
            self.place_springs();
            if self.dams.is_empty() {
                // No dam left to release anything: the river is no longer controlled.
                self.outlet_flow_m3s = 0.0;
                self.mid_outlet_flow_m3s = 0.0;
                self.spillway_flow_m3s = 0.0;
                self.overtopping_flow_m3s = 0.0;
                self.turbine_flow_m3s = 0.0;
            }
        }
        self.breach_flow_m3s = breach_flow_m3s.max(0.0);
        // Wave / drain needs 2D routing once the wall is gone.
        if clear_crest || breach_flow_m3s > 0.0 {
            self.mode = SurfaceWaterMode::VirtualPipes;
        }
    }

    /// Beds of the cells the level pool can fill (upstream of the barrier, no dam body), in
    /// field order.
    fn pool_beds(&self) -> Vec<f32> {
        let (win, w) = (self.window(), self.width.max(1) as usize);
        let mut beds: Vec<f32> = Vec::new();
        for lz in win.z0..win.z1 {
            let row = lz as usize * w;
            beds.extend(
                (win.x0..win.x1)
                    .filter(|&x| self.is_upstream(x, lz))
                    .map(|x| row + x as usize)
                    .filter(|&i| self.hydraulics.barrier_crest_m[i] <= 0.0)
                    .map(|i| self.bed_m[i]),
            );
        }
        beds
    }

    /// The pool curve over [`Self::pool_beds`]; sorted again only when those beds changed.
    fn pool_curve(&mut self, cell_a: f64) -> Arc<PoolCurve> {
        let beds = self.pool_beds();
        if let Some(c) = &self.pool_cache {
            // Bit compare: exactly the input the cached curve was built from.
            if c.curve.cell_a == cell_a
                && c.beds_in_field_order.len() == beds.len()
                && c.beds_in_field_order.iter().zip(&beds).all(|(a, b)| a.to_bits() == b.to_bits())
            {
                return Arc::clone(&c.curve);
            }
        }
        let mut sorted = beds.clone();
        sorted.sort_by(f32::total_cmp);
        let curve = Arc::new(PoolCurve::new(sorted, cell_a));
        self.pool_cache = Some(PoolBedCache { beds_in_field_order: beds, curve: Arc::clone(&curve) });
        curve
    }

    /// Re-derive the level-pool state (storage, stage, wet area) from the painted depth so the
    /// pool starts from the water the virtual-pipes field really holds when the outlets close
    /// (OP-11: it used to restart at 0 and zeroed the whole reservoir).
    pub fn sync_pool_from_depth(&mut self) {
        if !self.wired || self.barrier_axis.is_none() {
            return;
        }
        let cell_a = f64::from(self.dx_m) * f64::from(self.dx_m);
        let (win, w) = (self.window(), self.width.max(1) as usize);
        let mut stored = 0.0_f64;
        for lz in win.z0..win.z1 {
            let row = lz as usize * w;
            stored += (win.x0..win.x1)
                .filter(|&x| self.is_upstream(x, lz))
                .map(|x| row + x as usize)
                .filter(|&i| self.hydraulics.barrier_crest_m[i] <= 0.0)
                .map(|i| f64::from(self.depth_m[i]) * cell_a)
                .sum::<f64>();
        }
        let curve = self.pool_curve(cell_a);
        self.pool.storage_m3 = stored;
        self.pool.stage_m = curve.stage_for(stored).unwrap_or(self.pool.bed_min_m);
        self.pool.area_m2 = curve.wet_area_m2(self.pool.stage_m).max(cell_a);
    }

    /// Level pool (far-field fill): the stage is the surface of a flat lake holding `storage_m3`
    /// over the real bed (hypsometric curve of the upstream cells), so it spreads over every cell
    /// below the stage, floodplain included, and volume is conserved. Releases come from the same
    /// face laws as the 2D solver's dam faces ([`BarrierHydraulics::face_flows`]), sub-stepped so a
    /// long (time-skip) `dt_s` cannot overshoot the crest. Only the reservoir window is painted
    /// (upstream of the dam): nothing is painted below it. [`Self::advance`] feeds the release to
    /// the toe as a source of the 2D solve, so the river below gets what actually left the dam.
    pub fn step_level_pool(
        &mut self,
        dt_s: f32,
        gate_open01: f32,
        outlet_open01: f32,
        mid_outlet_open01: f32,
        turbine_setpoint_m3s: f32,
    ) -> f64 {
        let ops = DamOps {
            gate_open01,
            outlet_open01,
            mid_outlet_open01,
            turbine_m3s: turbine_setpoint_m3s.max(0.0),
        };
        let q_in = f64::from(self.inflow_m3s);
        self.integrate_level_pool(dt_s, &ops, q_in).0
    }

    /// Integrate the reservoir pool over `dt_s` with `q_in` m3/s arriving and `ops` releasing.
    /// Returns the storage change (m3) and the release rate at the end of the step.
    fn integrate_level_pool(&mut self, dt_s: f32, ops: &DamOps, q_in: f64) -> (f64, FaceFlows) {
        let dt = dt_s.max(0.0) as f64;
        if dt <= 0.0 || !self.wired {
            return (0.0, FaceFlows::default());
        }
        let cell_a = (self.dx_m as f64) * (self.dx_m as f64);
        let mut curve = self.pool_curve(cell_a);
        if curve.is_empty() {
            // No upstream cells (degenerate ROI): spread over the nominal upstream block.
            let up_cells = (0..self.depth_m.len()).filter(|&i| self.is_upstream_cell(i)).count().max(1);
            curve = Arc::new(PoolCurve::new(vec![self.pool.bed_min_m; up_cells], cell_a));
        }

        let crest = self.channel_crest_m();
        let bed_min = self.pool.bed_min_m;
        let (invert, height) = self.dams.first().map_or((bed_min, 0.0), |d| (d.invert_m, d.height_m));
        let geo = DamSite::new(Vec::new(), invert, height, DamAxis::default(), None).geometry(crest);
        let q_breach = self.breach_flow_m3s.max(0.0) as f64;
        // A full pool spills over the sill (crest minus freeboard) through the gated and the
        // ungated emergency spillway; the embankment only overtops â€” and erodes â€” when a flood
        // beats the spillways. (Spilling at the crest itself made every closed-gate fill overtop
        // and wash the earth dam out.)
        // Stability: the weir response dQ/dh over the wet area bounds the explicit step.
        let n_sub = (dt / 30.0).ceil().clamp(1.0, 2048.0) as u32;
        let sub_dt = dt / f64::from(n_sub);

        let mut storage = self.pool.storage_m3.max(0.0);
        let start_storage = storage;
        let hyd = &self.hydraulics;
        let mut flows = FaceFlows::default();
        let mut stage = curve.stage_for(storage).unwrap_or(bed_min);
        for _ in 0..n_sub {
            stage = curve.stage_for(storage).unwrap_or(bed_min);
            flows = hyd.face_flows(ops, &geo, stage, f32::NEG_INFINITY, 1.0);
            flows.over = if crest > 0.0 { hyd.overtopping_flow_m3s((stage - crest).max(0.0)) } else { 0.0 };
            storage = (storage + (q_in - f64::from(flows.total()) - q_breach) * sub_dt).max(0.0);
        }
        let stage = curve.stage_for(storage).unwrap_or(stage);
        self.outlet_flow_m3s = flows.outlet;
        self.mid_outlet_flow_m3s = flows.mid;
        self.spillway_flow_m3s = flows.spill;
        self.overtopping_flow_m3s = flows.over;
        self.turbine_flow_m3s = flows.turbine;
        let d_storage = storage - start_storage;
        self.pool.storage_m3 = storage;
        self.pool.stage_m = stage;
        self.pool.area_m2 = curve.wet_area_m2(stage).max(cell_a);
        if let Some(d) = self.dams.first_mut() {
            d.flows = DamFlows {
                outlet_m3s: flows.outlet,
                mid_outlet_m3s: flows.mid,
                spillway_m3s: flows.spill,
                overtop_m3s: flows.over,
                turbine_m3s: flows.turbine,
                up_surface_m: stage,
                head_m: (stage - invert).max(0.0),
            };
        }

        // Paint the reservoir: flat stage over the real bed, upstream of the dam only.
        let w = self.width.max(1) as usize;
        let win = self.window();
        for lz in win.z0..win.z1 {
            for lx in win.x0..win.x1 {
                if !self.is_upstream(lx, lz) {
                    continue;
                }
                let i = lz as usize * w + lx as usize;
                if self.hydraulics.barrier_crest_m.get(i).is_some_and(|c| *c > 0.0) {
                    continue;
                }
                self.depth_m[i] = (stage - self.bed_m[i]).max(0.0);
                self.qx_m3s[i] = 0.0;
                self.qy_m3s[i] = 0.0;
                if self.depth_m[i] > 0.05 {
                    self.wet_since_s[i] += dt_s;
                } else {
                    self.wet_since_s[i] = 0.0;
                }
            }
        }
        self.recompute_mass();
        // The painted window must run again in the 2D solver.
        self.touch_window();
        (d_storage, flows)
    }

    /// Advance `dt_s` game seconds with one control for every dam (tests, tools). The simulation
    /// gives each dam its own control ([`Self::set_dam_ops`]) and calls [`Self::advance`].
    pub fn step(
        &mut self,
        dt_s: f32,
        gate_open01: f32,
        outlet_open01: f32,
        mid_outlet_open01: f32,
        turbine_setpoint_m3s: f32,
    ) {
        let ops = DamOps {
            gate_open01,
            outlet_open01,
            mid_outlet_open01,
            turbine_m3s: turbine_setpoint_m3s.max(0.0),
        };
        self.set_dam_ops(|_| ops);
        self.advance(dt_s);
    }

    /// Advance `dt_s` game seconds under each dam's own control.
    ///
    /// Real time: the 2D solver is the only truth. Every dam passes water through its own channel
    /// faces (outlets, spillways, turbines from the local head) and over its crest by the wall
    /// flux. Time skip (`mode == LevelPool`, a huge `dt_s`, the primary dam shut in): its reservoir
    /// window is filled by the level pool in one reduction, while the rest of the map keeps
    /// stepping in 2D at a capped dt and the pool's release enters the river at the dam's toe.
    pub fn advance(&mut self, dt_s: f32) {
        if !self.wired || dt_s <= 0.0 {
            return;
        }
        let far = self.mode == SurfaceWaterMode::LevelPool
            && dt_s >= FAR_FIELD_MIN_DT_S
            && self.far_field_eligible();
        if !far {
            let mut step = self.begin_advance(dt_s);
            while step.left > 0 {
                self.run_advance(&mut step);
            }
            self.finish_advance(step);
            return;
        }
        let t0 = std::time::Instant::now();
        let mass_before = self.mass_m3;
        self.elapsed_s += f64::from(dt_s);
        // Rain falls, the ground drinks, puddles dry (before the pool sync: rain over the reservoir
        // window joins the pool).
        let rained = self.apply_surface_sources(dt_s);
        self.refresh_dam_faces();
        self.begin_dam_tally();

        let dt_2d = dt_s.min(FAR_FIELD_2D_DT_CAP_S);
        self.flow_elapsed_s += f64::from(dt_2d);
        self.sync_pool_from_depth();
        let ops = self.dams.first().map_or_else(DamOps::default, |d| d.ops);
        // The 2D boundary delivers `dt_2d` worth of the river inflow itself; the pool takes the
        // rest of the skipped span.
        let q_in = f64::from(self.inflow_m3s) * f64::from((dt_s - dt_2d) / dt_s);
        let (d_storage, release) = self.integrate_level_pool(dt_s, &ops, q_in);
        self.far_release = Some(release);
        let applied = self.run_2d(dt_2d);
        self.far_release = None;
        if let Some(d) = self.dams.first_mut() {
            d.acc = DamFlows {
                outlet_m3s: release.outlet * dt_2d,
                mid_outlet_m3s: release.mid * dt_2d,
                spillway_m3s: release.spill * dt_2d,
                overtop_m3s: release.over * dt_2d,
                turbine_m3s: release.turbine * dt_2d,
                ..DamFlows::default()
            };
        }
        self.publish_dam_flows(dt_2d);
        self.check_mass(mass_before, d_storage + applied + rained);
        self.solver_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// Start a real-time advance of `dt_s`: sources, dam faces, active tiles. Run its sub-steps with
    /// [`Self::run_advance`], then [`Self::finish_advance`]; [`Self::advance`] does all three.
    pub fn begin_advance(&mut self, dt_s: f32) -> WaterAdvance {
        #[cfg(feature = "perf_spans")]
        let _part = tracing::info_span!("system", name = "water_step::begin").entered();
        let t0 = std::time::Instant::now();
        let mass_before_m3 = self.mass_m3;
        self.elapsed_s += f64::from(dt_s);
        // Rain falls, the ground drinks, puddles dry (before the pool sync: rain over the reservoir
        // window joins the pool).
        let net_m3 = self.apply_surface_sources(dt_s);
        self.refresh_dam_faces();
        self.begin_dam_tally();
        self.flow_elapsed_s += f64::from(dt_s);
        let left = self.begin_2d(dt_s);
        WaterAdvance {
            dt_s,
            sub_dt_s: dt_s / left as f32,
            left,
            mass_before_m3,
            net_m3,
            ms: t0.elapsed().as_secs_f32() * 1000.0,
            flow_elapsed_s: self.flow_elapsed_s,
        }
    }

    /// Is `step` a step of this field (not of one that was since replaced)?
    #[must_use]
    pub fn owns_advance(&self, step: &WaterAdvance) -> bool {
        self.wired && self.flow_elapsed_s == step.flow_elapsed_s
    }

    /// Run one sub-step of `step`.
    pub fn run_advance(&mut self, step: &mut WaterAdvance) {
        #[cfg(feature = "perf_spans")]
        let _part = tracing::info_span!("system", name = "water_step::sub_step").entered();
        let t0 = std::time::Instant::now();
        if step.left > 0 {
            step.left -= 1;
            step.net_m3 += self.step_active_substep(step.sub_dt_s);
        }
        step.ms += t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// Close `step`: tiles settle, pool, dam flows and mass are published.
    pub fn finish_advance(&mut self, step: WaterAdvance) {
        #[cfg(feature = "perf_spans")]
        let _part = tracing::info_span!("system", name = "water_step::finish").entered();
        let t0 = std::time::Instant::now();
        self.settle_active_tiles();
        self.sync_pool_from_depth();
        self.publish_dam_flows(step.dt_s);
        if self.mass_m3 == step.mass_before_m3 {
            // CLOSE-W2: conservation vs what the boundaries really applied.
            self.check_mass(step.mass_before_m3, step.net_m3);
        } else {
            // Something else put water in or took it out between the sub-steps: no books to check.
            self.recompute_mass();
        }
        self.solver_ms = step.ms + t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// Recount the mass and compare its change with what was put in (`expected_net`, m3).
    fn check_mass(&mut self, mass_before: f64, expected_net: f64) {
        self.recompute_mass();
        let actual_net = self.mass_m3 - mass_before;
        // Relative to the water in play: the field's mass, or the volume this step moved when it
        // started (nearly) empty and f32 depth rounding would otherwise dominate.
        let denom = mass_before.abs().max(actual_net.abs()).max(1.0);
        self.mass_error_frac = ((actual_net - expected_net).abs() / denom).min(10.0);
    }

    /// Pick the active tiles and the number of sub-steps `dt_s` needs.
    fn begin_2d(&mut self, dt_s: f32) -> u32 {
        // Step only where water can move; CFL from the deepest active cell, not the map.
        self.refresh_active_tiles();
        let h_max = self.active_depth_max().max(0.1);
        // Sub-steps hold the momentum kernel under its wave Courant number (`step_kernel`).
        wave_substeps(self.dx_m, h_max, dt_s)
    }

    /// Solve the active tiles in 2D for `dt_s`, sub-stepped by the gravity-wave CFL. Returns the
    /// volume the boundaries (and any far-field source) added to the field (m3).
    fn run_2d(&mut self, dt_s: f32) -> f64 {
        let sub = self.begin_2d(dt_s);
        let sub_dt = dt_s / sub as f32;
        let mut applied = 0.0;
        for _ in 0..sub {
            applied += self.step_active_substep(sub_dt);
        }
        self.settle_active_tiles();
        applied
    }

    /// Water actually crossing the cross-section of `half` cells either side of `wx` at world row
    /// `wz` (m3/s): the sum of the solver's face fluxes there, no conveyance estimate. Zero where
    /// nothing flows (dry or off the map).
    #[must_use]
    pub fn gauge_flux_m3s(&self, wx: i32, wz: i32, half: u32) -> f32 {
        if !self.wired || !self.contains_world(wx, wz) {
            return 0.0;
        }
        let lz = (wz - self.origin_z) as u32;
        let cx = wx - self.origin_x;
        let (lo, hi) = ((cx - half as i32).max(0), (cx + half as i32).min(self.width as i32 - 1));
        (lo..=hi).map(|lx| self.qy_m3s[self.idx(lx as u32, lz)].abs()).sum()
    }

    /// Cross-section discharge (mÂ³/s) along a world-z row near `wx`.
    #[must_use]
    pub fn gauge_discharge(&self, wx: i32, wz: i32, half: u32) -> (f32, f32, f32) {
        if !self.wired || !self.contains_world(wx, wz) {
            return (0.0, 0.0, 0.0);
        }
        let lz = (wz - self.origin_z) as u32;
        let cx = wx - self.origin_x;
        let half = half as i32;
        let mut q = 0.0_f32;
        let mut stage = 0.0_f32;
        let mut vel = 0.0_f32;
        let mut n = 0_u32;
        let lo = (cx - half).max(0);
        let hi = (cx + half).min(self.width as i32 - 1);
        for lx in lo..=hi {
            let i = self.idx(lx as u32, lz);
            let h = self.depth_m[i];
            let face = self.qy_m3s[i].abs().max(self.qx_m3s[i].abs());
            q += face.max(h * self.dx_m * 0.5); // fallback conveyance when flux quiet
            stage += h;
            if h > 1e-3 {
                vel += face / (h * self.dx_m).max(1e-3);
            }
            n += 1;
        }
        if n == 0 {
            return (0.0, 0.0, 0.0);
        }
        (q, stage / n as f32, vel / n as f32)
    }
}

/// Analytic Ritter dam-break front speed on a flat dry channel: `2Â·âˆš(gÂ·hâ‚€)`.
#[must_use]
pub fn ritter_front_speed_mps(h0_m: f32) -> f32 {
    2.0 * (G_MPS2 * h0_m.max(0.0)).sqrt()
}

/// Turbine electrical power [MW]: `P = Î·Â·ÏÂ·gÂ·QÂ·H / 1e6`.
#[must_use]
pub fn hydro_power_mw(eta: f32, q_m3s: f32, head_m: f32) -> f32 {
    const RHO: f32 = 1000.0;
    let p_w = eta.clamp(0.0, 1.0) * RHO * G_MPS2 * q_m3s.max(0.0) * head_m.max(0.0);
    (p_w / 1.0e6).max(0.0)
}

/// Build a flat dry channel, remove a mid barrier, and measure how far the wet front advances south.
/// Returns (distance_m, duration_s). Used to check dam-break propagation on the general solver.
/// Upstream reservoir depth is held (classic Ritter BC) so finite-tank depletion does not skew celerity.
#[must_use]
pub fn measure_dam_break_front_distance(h0_m: f32, duration_s: f32) -> (f32, f32) {
    // Fine dx so the front can resolve Ritter celerity on the general virtual-pipes kernel.
    // Channel columns 1..width-1 between two tall banks (the map edges are open boundaries, so a
    // bare 3-wide strip would drain sideways).
    let width = 5_u32;
    let height = 320_u32;
    let dx = 1.0_f32;
    let n = (width * height) as usize;
    let mut bed = vec![0.0_f32; n];
    for lz in 0..height {
        bed[(lz * width) as usize] = 1.0e4;
        bed[(lz * width + width - 1) as usize] = 1.0e4;
    }
    let mut field = SurfaceWaterField::default();
    field.allocate(0, 0, width, height, bed, 0.0);
    field.dx_m = dx;
    field.mode = SurfaceWaterMode::VirtualPipes;
    field.hydraulics.min_release_m3s = 0.0;
    field.outlet_flow_m3s = 0.0;
    let mid = height / 2;
    for lz in 0..height {
        for lx in 0..width {
            let i = field.idx(lx, lz);
            if lz == mid {
                field.hydraulics.barrier_crest_m[i] = h0_m + 5.0;
            }
            if lz > mid && lx > 0 && lx + 1 < width {
                field.depth_m[i] = h0_m;
            }
        }
    }
    field.recompute_mass();
    field.hydraulics.barrier_crest_m.fill(0.0);
    // The solver's own sub-step: the wave-CFL split `run_2d` uses for water `h0_m` deep.
    let steps = wave_substeps(dx, h0_m, duration_s);
    let dt = duration_s / steps as f32;
    for _ in 0..steps {
        field.step_virtual_pipes_sub(dt);
        // Hold infinite upstream reservoir (Ritter idealization).
        for lz in (mid + 1)..height {
            for lx in 1..width - 1 {
                let i = field.idx(lx, lz);
                field.depth_m[i] = h0_m;
            }
        }
    }
    let mut front_z = mid;
    for lz in (0..mid).rev() {
        let wet = (0..width).any(|lx| field.depth_m[field.idx(lx, lz)] > 0.02 * h0_m);
        if wet {
            front_z = lz;
        } else if front_z < mid {
            break;
        }
    }
    let dist_m = (mid.saturating_sub(front_z)) as f32 * field.dx_m;
    (dist_m, duration_s.max(1e-3))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL_A: f64 = 100.0;

    /// Valley falling toward -z with the primary dam on row 8 and a second dam upstream on row 16.
    fn two_dam_field() -> SurfaceWaterField {
        let (w, h) = (16_u32, 24_u32);
        let bed = (0..w * h).map(|i| (i / w) as f32 * 0.5 + (i % w) as f32 * 0.01).collect();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, bed, 0.0);
        for z in [8, 16] {
            let row: Vec<IVec2> = (2..14).map(|x| IVec2::new(x, z)).collect();
            field.install_barrier_tiles(&row, 6.0);
        }
        field
    }

    /// The cached curve equals one built from nothing, and is kept while the beds stay.
    fn assert_cached_is_fresh(field: &mut SurfaceWaterField) -> Arc<PoolCurve> {
        let cached = field.pool_curve(CELL_A);
        let mut fresh = field.pool_beds();
        fresh.sort_by(f32::total_cmp);
        let fresh = PoolCurve::new(fresh, CELL_A);
        assert_eq!(cached.beds, fresh.beds);
        assert_eq!(cached.prefix, fresh.prefix);
        assert!(Arc::ptr_eq(&cached, &field.pool_curve(CELL_A)), "unchanged beds are not sorted again");
        cached
    }

    #[test]
    fn cached_pool_beds_equal_fresh_after_breach_and_repair() {
        let mut field = two_dam_field();
        let standing = assert_cached_is_fresh(&mut field);

        assert!(field.set_barrier_column_fractions(&[(IVec2::new(5, 16), 0.0)]));
        let breached = assert_cached_is_fresh(&mut field);
        assert_eq!(breached.beds.len(), standing.beds.len() + 1);

        assert!(field.set_barrier_column_fractions(&[(IVec2::new(5, 16), 1.0)]));
        let repaired = assert_cached_is_fresh(&mut field);
        assert_eq!(repaired.beds, standing.beds);

        field.apply_barrier_breach(true, 0.0);
        let cleared = assert_cached_is_fresh(&mut field);
        assert_eq!(cleared.beds.len(), standing.beds.len() + 12);
    }

    #[test]
    fn cached_pool_beds_equal_fresh_after_bed_change() {
        let mut field = two_dam_field();
        let before = assert_cached_is_fresh(&mut field);
        assert!(field.apply_bed_delta(4, 12, -3.0));
        let after = assert_cached_is_fresh(&mut field);
        assert_ne!(after.beds, before.beds);
    }

    #[test]
    fn water_mass_conserved_steady_inflow() {
        // Steady Qin = Qout on level-pool: storage must hold within 0.5% over 24 game hours.
        let w = 20_u32;
        let h = 20_u32;
        let n = (w * h) as usize;
        let bed = vec![0.0_f32; n];
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, bed, 100.0);
        field.mode = SurfaceWaterMode::LevelPool;
        // Seed an initial pool, then run with outlet sized so release â‰ˆ inflow at that head.
        field.pool.storage_m3 = 200_000.0;
        field.pool.stage_m = 5.0;
        field.hydraulics.outlet_area_m2 = 0.0;
        field.hydraulics.min_release_m3s = 100.0;
        field.outlet_flow_m3s = 100.0;
        let mass0 = field.pool.storage_m3;
        let mut t = 0.0_f32;
        while t < 86_400.0 {
            // Fully open outlet path that enforces min_release = inflow.
            field.step_level_pool(60.0, 0.0, 1.0, 0.0, 0.0);
            // Force release equal to inflow for the conservation check (steady ops).
            field.hydraulics.min_release_m3s = field.inflow_m3s;
            t += 60.0;
        }
        let err = ((field.pool.storage_m3 - mass0).abs() / mass0.max(1.0)) as f32;
        assert!(
            err < 0.005,
            "mass err frac={err} storage={} vs {}",
            field.pool.storage_m3,
            mass0
        );
    }

    #[test]
    fn level_pool_fill_matches_volume() {
        let w = 20_u32;
        let h = 20_u32;
        let n = (w * h) as usize;
        let bed = vec![0.0_f32; n];
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, bed, 100.0);
        field.mode = SurfaceWaterMode::LevelPool;
        field.hydraulics.min_release_m3s = 0.0;
        field.hydraulics.outlet_area_m2 = 0.0;
        // Close outlets fully â€” only inflow fills.
        let cell_a = (TILE_METRES_GAMEPLAY as f64).powi(2);
        let area = cell_a * (w as f64) * ((h / 2) as f64);
        let target_storage = 50_000.0_f64;
        let fill_s = (target_storage / 100.0) as f32;
        field.step_level_pool(fill_s, 0.0, 0.0, 0.0, 0.0);
        let ratio = field.pool.storage_m3 / target_storage;
        assert!(
            (ratio - 1.0).abs() < 0.02,
            "storage {} vs target {} (area used {})",
            field.pool.storage_m3,
            target_storage,
            area
        );
    }

    #[test]
    fn dam_break_wave_ritter_front() {
        let h0 = 10.0_f32;
        let analytic = ritter_front_speed_mps(h0);
        assert!((analytic - 2.0 * (G_MPS2 * h0).sqrt()).abs() < 1e-4);
        // 4 s: the front has left the dam row and run many cells, not yet reached the channel end.
        let (dist_m, dur) = measure_dam_break_front_distance(h0, 4.0);
        let measured = dist_m / dur;
        assert!(dist_m >= 10.0, "front must leave the dam row dist={dist_m}");
        let rel = ((measured / analytic) - 1.0).abs();
        assert!(
            rel <= 0.20,
            "Ritter +-20% failed measured={measured} analytic={analytic} rel={rel} dist={dist_m}"
        );
    }

    /// A 40 m reservoir behind a removed crest (100 m wide channel) drains as a breach wave: the
    /// outflow at the dam peaks at order 10^4 m3/s, then the reservoir empties and the flood recedes.
    #[test]
    fn a_breached_40m_reservoir_peaks_in_the_thousands_of_m3s_then_recedes() {
        let (width, height, mid) = (12_u32, 200_u32, 150_u32);
        let (dx, h0) = (10.0_f32, 40.0_f32);
        let reservoir_rows = mid + 1..=mid + 40;
        let n = (width * height) as usize;
        let mut bed = vec![0.0_f32; n];
        for lz in 0..height {
            for lx in 0..width {
                // Tall banks either side; a headwall closes the reservoir's far end.
                if lx == 0 || lx == width - 1 || lz > mid + 40 {
                    bed[(lz * width + lx) as usize] = 1.0e4;
                }
            }
        }
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, width, height, bed, 0.0);
        field.dx_m = dx;
        field.mode = SurfaceWaterMode::VirtualPipes;
        field.hydraulics.min_release_m3s = 0.0;
        field.outlet_flow_m3s = 0.0;
        for lz in reservoir_rows.clone() {
            for lx in 1..width - 1 {
                let i = field.idx(lx, lz);
                field.depth_m[i] = h0;
            }
        }
        field.recompute_mass();
        field.wake_all_tiles();
        let mean_reservoir = |f: &SurfaceWaterField| -> f32 {
            let (mut sum, mut cells) = (0.0_f32, 0.0_f32);
            for lz in reservoir_rows.clone() {
                for lx in 1..width - 1 {
                    sum += f.depth_m[f.idx(lx, lz)];
                    cells += 1.0;
                }
            }
            sum / cells
        };
        // Discharge through the dam row (south = -z), summed over the channel's width.
        let outflow = |f: &SurfaceWaterField| -> f32 { (1..width - 1).map(|lx| -f.qy_m3s[f.idx(lx, mid)]).sum() };
        let mut peak = 0.0_f32;
        for _ in 0..600 {
            field.advance(1.0);
            peak = peak.max(outflow(&field));
        }
        let last = outflow(&field);
        assert!(peak > 1.0e3 && peak < 1.0e5, "breach peak {peak} m3/s, order 10^4 for 40 m over 100 m");
        assert!(last < 0.1 * peak, "the flood recedes: {last} m3/s left of a {peak} m3/s peak");
        assert!(mean_reservoir(&field) < 0.4 * h0, "the reservoir emptied: {} m", mean_reservoir(&field));
        assert!(field.mass_error_frac < 1e-3, "books balance: {}", field.mass_error_frac);
    }

    #[test]
    fn barrier_closed_outlets_fill_level_pool() {
        let w = 24_u32;
        let h = 24_u32;
        let n = (w * h) as usize;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, vec![0.0; n], 80.0);
        field.install_barrier_row(12, 25.0, 8, Some(12));
        field.mode = SurfaceWaterMode::LevelPool;
        field.hydraulics.min_release_m3s = 0.0;
        field.hydraulics.outlet_area_m2 = 0.0;
        let before = field.pool.storage_m3;
        field.step_level_pool(600.0, 0.0, 0.0, 0.0, 0.0);
        assert!(
            field.pool.storage_m3 > before + 10_000.0,
            "closed barrier must impound storage {} â†’ {}",
            before,
            field.pool.storage_m3
        );
        assert!(field.pool.stage_m > field.pool.bed_min_m + 0.5);
    }

    #[test]
    fn shut_gates_overtop_when_stage_exceeds_crest() {
        let w = 24_u32;
        let h = 24_u32;
        let n = (w * h) as usize;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, vec![0.0; n], 200.0);
        field.install_barrier_row(12, 10.0, 8, Some(12));
        field.mode = SurfaceWaterMode::LevelPool;
        field.hydraulics.min_release_m3s = 15.0;
        field.hydraulics.outlet_area_m2 = 4.0;
        // Force pool above crest with valves shut â€” free overflow must fire.
        // Stage derives from storage over the real bed (900k m3 over ~68k m2 = ~13 m > 10 m crest).
        field.pool.storage_m3 = 900_000.0;
        field.step_level_pool(30.0, 0.0, 0.0, 0.0, 0.0);
        assert!(
            field.overtopping_flow_m3s > 5.0,
            "stage above crest with shut gates must overtop (got {})",
            field.overtopping_flow_m3s
        );
        assert!(field.outlet_flow_m3s < 0.5, "controlled outlet stays shut during force-close overtop");
        assert!(field.spillway_flow_m3s > 5.0, "the ungated emergency spillway carries the flood too");
        // The level pool paints the reservoir only: whatever it releases reaches the river through
        // the dam's toe in the 2D solve (`advance`), never as a painted sheet.
        let down: f32 = (0..n)
            .filter(|&i| !field.is_upstream_cell(i))
            .map(|i| field.depth_m[i])
            .fold(0.0, f32::max);
        assert_eq!(down, 0.0, "nothing is painted below the dam");
    }

    #[test]
    fn shut_gates_hold_back_the_pool_and_paint_nothing_below() {
        let w = 24_u32;
        let h = 24_u32;
        let n = (w * h) as usize;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, vec![0.0; n], 120.0);
        field.install_barrier_row(12, 30.0, 8, Some(12));
        field.mode = SurfaceWaterMode::LevelPool;
        field.hydraulics.min_release_m3s = 15.0;
        field.hydraulics.outlet_area_m2 = 4.0;
        // ~6 m of head over the bed (stage derives from storage, not from a stale field).
        field.pool.storage_m3 = 400_000.0;
        field.step_level_pool(30.0, 0.85, 1.0, 0.0, 0.0);
        assert!(
            field.outlet_flow_m3s + field.spillway_flow_m3s > 20.0,
            "open release must be visible"
        );
        let storage_open = field.pool.storage_m3;
        field.step_level_pool(120.0, 0.0, 0.0, 0.0, 0.0);
        assert!(
            field.outlet_flow_m3s + field.spillway_flow_m3s < 0.5,
            "shut must zero published release"
        );
        assert!(
            field.pool.storage_m3 > storage_open,
            "shut must hold back vs open release"
        );
        let below: f32 = (0..n)
            .filter(|&i| !field.is_upstream_cell(i))
            .map(|i| field.depth_m[i])
            .fold(0.0, f32::max);
        assert_eq!(below, 0.0, "no painted depth below the dam, open or shut");
    }

    #[test]
    fn repair_clears_the_damaged_state_and_empties_the_column() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 9, 9, vec![100.0; 81], 0.0);
        let tiles: Vec<IVec2> = (0..9).map(|x| IVec2::new(x, 4)).collect();
        f.install_barrier_tiles(&tiles, 10.0);
        let gap = IVec2::new(4, 4);
        assert!(f.set_barrier_column_fractions(&[(gap, 0.0)]));
        assert!(f.hydraulics.barrier_damaged);
        let i = f.idx(4, 4);
        f.depth_m[i] = 3.0;
        f.recompute_mass();
        let mass = f.mass_m3;
        assert!(f.set_barrier_column_fractions(&[(gap, 1.0)]));
        assert!(!f.hydraulics.barrier_damaged && f.dams.iter().all(|d| !d.damaged));
        assert_eq!(f.depth_m[i], 0.0, "no water left inside the restored column");
        f.recompute_mass();
        assert!((f.mass_m3 - mass).abs() < 1e-6, "water is moved, not removed");
    }

    #[test]
    fn breach_drains_pool_and_clears_crest() {
        let w = 16_u32;
        let h = 16_u32;
        let n = (w * h) as usize;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, w, h, vec![0.0; n], 0.0);
        field.install_barrier_row(8, 20.0, 6, None);
        assert!(field.hydraulics.barrier_crest_m.iter().any(|c| *c > 0.0));
        field.mode = SurfaceWaterMode::LevelPool;
        field.pool.area_m2 = 10_000.0;
        field.pool.storage_m3 = 100_000.0;
        field.pool.stage_m = 10.0;
        let before = field.pool.storage_m3;
        field.apply_barrier_breach(true, 500.0);
        assert!(field.hydraulics.barrier_crest_m.iter().all(|c| *c == 0.0));
        assert!((field.breach_flow_m3s - 500.0).abs() < 1e-3);
        assert_eq!(field.mode, SurfaceWaterMode::VirtualPipes);
        assert!(
            field.pool.storage_m3 < before * 0.3,
            "breach must dump most storage {} â†’ {}",
            before,
            field.pool.storage_m3
        );
        assert!(field.pool.stage_m < 3.0);
    }

    #[test]
    fn spillways_are_sized_to_the_river() {
        let mut h = BarrierHydraulics::default_earth_fill(40.0);
        let stock = h.spillway_length_m;
        h.size_spillways_for_inflow(10.0);
        assert_eq!(h.spillway_length_m, stock, "a creek keeps the stock spillway");
        h.size_spillways_for_inflow(1100.0);
        let shut = h.emergency_spillway_flow_m3s(SPILLWAY_DESIGN_HEAD_M);
        assert!(shut >= 1100.0 * SPILLWAY_DESIGN_FLOOD_FACTOR * 0.99, "shut gates pass the design flood: {shut}");
        assert!(SPILLWAY_DESIGN_HEAD_M < SPILLWAY_FREEBOARD_M, "with freeboard to spare");
    }

    #[test]
    fn hydro_power_scales_with_qh() {
        let p = hydro_power_mw(0.9, 40.0, 50.0);
        // 0.9*1000*9.81*40*50 / 1e6 â‰ˆ 17.658 MW
        assert!((p - 17.658).abs() < 0.05);
        assert_eq!(hydro_power_mw(0.9, 0.0, 50.0), 0.0);
    }

    /// A valley: channel column bed 0, terrace 5 m, walls 100 m; dam across row `dam_z`.
    fn terrace_valley(width: u32, height: u32, dam_z: i32) -> SurfaceWaterField {
        let n = (width * height) as usize;
        let mut bed = vec![5.0_f32; n];
        for z in 0..height {
            for x in 0..width {
                let i = (z * width + x) as usize;
                bed[i] = if x == width / 2 {
                    0.0
                } else if x < 2 || x + 2 >= width {
                    100.0
                } else {
                    5.0
                };
            }
        }
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, width, height, bed, 100.0);
        f.hydraulics.min_release_m3s = 0.0;
        let tiles: Vec<IVec2> = (0..width as i32).map(|x| IVec2::new(x, dam_z)).collect();
        f.install_barrier_tiles(&tiles, 40.0);
        f
    }

    /// A full reservoir switched to operate (2D, gates + outlet + turbine open) keeps its water
    /// below the crest: releases pass through the dam, nothing flows over the intact crest, so
    /// nothing erodes it.
    #[test]
    fn operating_a_full_dam_does_not_flow_over_the_crest() {
        let (w, h) = (24_u32, 40_u32);
        let mut f = terrace_valley(w, h, 10);
        f.mode = SurfaceWaterMode::LevelPool;
        for _ in 0..40 {
            f.step_level_pool(24_000.0, 0.0, 0.0, 0.0, 0.0);
        }
        let crest = f.channel_crest_m();
        assert!(f.pool.stage_m < crest, "full pool {} under crest {crest}", f.pool.stage_m);
        let tiles: Vec<IVec2> = (0..w as i32).map(|x| IVec2::new(x, 10)).collect();
        let mut worst = 0.0_f32;
        let mut worst_step = 0;
        for k in 0..600 {
            f.mode = SurfaceWaterMode::VirtualPipes;
            f.step(1.0, 0.2, 0.35, 0.0, 40.0);
            let v = crate::construction::dam_face_velocities_m_s(&f, &tiles)
                .into_iter()
                .fold(0.0_f32, f32::max);
            if v > worst {
                worst = v;
                worst_step = k;
            }
        }
        assert!(worst < 0.5, "flow over the intact crest: {worst} m/s at step {worst_step}");
    }

    #[test]
    fn level_pool_covers_the_terrace_and_conserves_volume() {
        let (w, h) = (24_u32, 40_u32);
        let mut f = terrace_valley(w, h, 10);
        f.mode = SurfaceWaterMode::LevelPool;
        let cell_a = f64::from(f.dx_m) * f64::from(f.dx_m);
        let crest = f.channel_crest_m();
        assert!((crest - 40.0).abs() < 1e-3, "crest {crest}");
        // Fill 20 coarse steps (time skip): enough for the 40 m pool to reach the crest.
        let mut reached = false;
        for _ in 0..40 {
            f.step_level_pool(24_000.0, 0.0, 0.0, 0.0, 0.0);
            // Painted volume equals storage (no mass lost to a stale area).
            let painted: f64 = (0..f.cell_count())
                .filter(|i| f.is_upstream_cell(*i))
                .map(|i| f64::from(f.depth_m[i]) * cell_a)
                .sum();
            assert!(
                (painted - f.pool.storage_m3).abs() <= 1e-4 * f.pool.storage_m3.max(1.0),
                "painted {painted} vs storage {}",
                f.pool.storage_m3
            );
            if f.pool.stage_m >= crest - SPILLWAY_FREEBOARD_M {
                reached = true;
                // The spillway holds a full pool over its sill, below the crest: a closed dam fills
                // and spills; the embankment is never overtopped by its own inflow.
                assert!(f.pool.stage_m < crest, "stage {} overtops the crest", f.pool.stage_m);
            }
        }
        assert!(reached, "pool never reached the spillway sill: stage {}", f.pool.stage_m);
        // Terrace (5 m bed) is under ~35 m of water; walls (100 m) are dry.
        let up = (h - 2) as usize * w as usize + 5;
        assert!(f.depth_m[up] > 20.0, "terrace depth {}", f.depth_m[up]);
        let wall = (h - 2) as usize * w as usize;
        assert_eq!(f.depth_m[wall], 0.0);
        // At equilibrium the spillway carries the inflow and nothing overtops the embankment.
        assert!(
            (f.spillway_flow_m3s - f.inflow_m3s).abs() < 0.05 * f.inflow_m3s,
            "spill {} vs inflow {}",
            f.spillway_flow_m3s,
            f.inflow_m3s
        );
        assert!(f.overtopping_flow_m3s < 1e-3, "overtop {}", f.overtopping_flow_m3s);
    }

    #[test]
    fn level_pool_entry_keeps_the_water_the_field_holds() {
        let (w, h) = (24_u32, 40_u32);
        let mut f = terrace_valley(w, h, 10);
        let cell_a = f64::from(f.dx_m) * f64::from(f.dx_m);
        // Virtual-pipes state: 3 m of water on every upstream cell.
        for i in 0..f.cell_count() {
            if f.is_upstream_cell(i) {
                f.depth_m[i] = 3.0;
            }
        }
        f.sync_pool_from_depth();
        let held: f64 = (0..f.cell_count())
            .filter(|i| f.is_upstream_cell(*i))
            .map(|i| f64::from(f.depth_m[i]) * cell_a)
            .sum();
        assert!((f.pool.storage_m3 - held).abs() < 1e-6 * held);
        // A zero-length-ish level-pool step must not erase the reservoir (it used to restart at 0).
        f.mode = SurfaceWaterMode::LevelPool;
        f.inflow_m3s = 0.0;
        f.step_level_pool(1.0, 0.0, 0.0, 0.0, 0.0);
        let after: f64 = (0..f.cell_count())
            .filter(|i| f.is_upstream_cell(*i))
            .map(|i| f64::from(f.depth_m[i]) * cell_a)
            .sum();
        assert!((after - held).abs() < 1e-3 * held, "held {held} after {after}");
    }

    /// The far-field fill never paints the river below the dam (no `ref_depth * rating` sheet): its
    /// depth there is whatever the 2D solve has put in it.
    #[test]
    fn level_pool_paints_nothing_below_the_dam_even_with_a_baseline_river() {
        let (w, h) = (24_u32, 40_u32);
        let mut f = terrace_valley(w, h, 10);
        let c = (w / 2) as usize;
        for z in 0..10_usize {
            f.ref_depth_m[z * w as usize + c] = 3.5;
        }
        f.mode = SurfaceWaterMode::LevelPool;
        for _ in 0..40 {
            f.step_level_pool(24_000.0, 0.0, 0.0, 0.0, 0.0);
        }
        assert!(f.spillway_flow_m3s > 1.0, "a full pool spills");
        assert!(
            (0..10_usize).all(|z| f.depth_m[z * w as usize + c] == 0.0),
            "the reach below the dam is not painted by the pool"
        );
    }

    #[test]
    fn south_boundary_holds_the_static_river_depth() {
        // River column already at the static depth on a flat bed: nothing may drain out of the
        // ROI edge (the old dry ghost cell pulled it to ~0.1 m, leaving a step at the seam).
        let (w, h) = (5_u32, 8_u32);
        let n = (w * h) as usize;
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, h, vec![0.0; n], 0.0);
        f.mode = SurfaceWaterMode::VirtualPipes;
        for i in 0..n {
            f.depth_m[i] = 2.0;
            f.ref_depth_m[i] = 2.0;
        }
        f.recompute_mass();
        for _ in 0..50 {
            f.step_virtual_pipes_sub(0.05);
        }
        assert!((f.depth_m[2] - 2.0).abs() < 1e-3, "south edge depth {}", f.depth_m[2]);
        // Without a baseline the edge is the old free overfall.
        let mut g = SurfaceWaterField::default();
        g.allocate(0, 0, w, h, vec![0.0; n], 0.0);
        g.mode = SurfaceWaterMode::VirtualPipes;
        g.depth_m.iter_mut().for_each(|d| *d = 2.0);
        g.step_virtual_pipes_sub(0.05);
        assert!(g.depth_m[2] < 2.0);
    }

    #[test]
    fn upland_lake_fills_to_its_outlet_and_the_sea_to_sea_level() {
        // Row of 9: sea (bed -5, -3) | beach 2 | bank 104 | lake floor 100, 98, 101 | river outlet
        // (bed 102, 1 m deep) | bank 110.
        let mut f = SurfaceWaterField::default();
        let bed = vec![-5.0, -3.0, 2.0, 104.0, 100.0, 98.0, 101.0, 102.0, 110.0];
        f.allocate(0, 0, 9, 1, bed, 0.0);
        f.depth_m[7] = 1.0;
        let standing = [true, true, false, false, true, true, true, false, false];
        let ocean = [true, true, false, false, false, false, false, false, false];
        assert_eq!(f.seed_standing_water(&standing, &ocean, 0.0), 5);
        assert!((f.depth_m[0] - 5.0).abs() < 1e-5 && (f.depth_m[1] - 3.0).abs() < 1e-5, "sea at sea level");
        // Lake surface = river surface at the outlet (103 m), not sea level (that left it dry).
        assert!((f.depth_m[4] - 3.0).abs() < 1e-5);
        assert!((f.depth_m[5] - 5.0).abs() < 1e-5);
        assert!((f.depth_m[6] - 2.0).abs() < 1e-5);
        assert!((f.ref_depth_m[5] - 5.0).abs() < 1e-5, "baseline follows");
    }
}
