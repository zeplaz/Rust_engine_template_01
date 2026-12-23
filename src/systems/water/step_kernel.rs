//! Active-tile shallow-water kernel (WM-1): the one explicit step of [`SurfaceWaterField`].
//!
//! Momentum scheme: every cell face (east `qx`, north `qy`) carries a signed discharge that is
//! integrated, not recomputed from the head. Per face, per sub-step (per-width `q = Q/dx`):
//!
//! `q' = (q - dt (g h_f dÎ·/dx + d(qÂ²/h)/dx)) / (1 + g dt nÂ² |q| / h_f^(7/3))`
//!
//! the local-inertial law of Bates et al. 2010 (LISFLOOD-FP) with first-order upwind streamwise
//! advection (the pure local-inertial law tops out at `sqrt(g h)`, half a dam-break front) and
//! semi-implicit Manning friction (so a flood dissipates and recedes). `h_f` is the flow depth at
//! the face, clipped at walls and crests; a face whose depth is below [`FACE_DRY_M`] carries
//! nothing and loses its momentum. The donor limiter still stops a cell from sending more than it
//! holds, so volume is conserved exactly.
//!
//! Only tiles in [`WaterTileGrid::active`] are touched. A face is solved only when both of its
//! cells sit in active tiles, so a sleeping tile is never written. The flux / limiter buffers are
//! reused across sub-steps (no allocation per sub-step).

use super::dam_faces::{Pipe, NO_DONOR};
use super::surface_water::{SurfaceWaterField, G_MPS2};
use super::tiles::{WaterTileGrid, EDGE_DRY_M};
use rayon::prelude::*;

/// Reused per-sub-step buffers.
#[derive(Clone, Debug, Default)]
pub struct StepScratch {
    flux_x: Vec<f32>,
    flux_y: Vec<f32>,
    scale: Vec<f32>,
    /// Dam-face pipes of the sub-step ([`super::dam_faces`]).
    pipes: Vec<Pipe>,
    /// Pipe discharge leaving each donor cell (zero outside a sub-step).
    pipe_out: Vec<f32>,
    /// Per-face state of the sub-step, east (`_x`) and north (`_y`) face of each cell: flow depth
    /// (negative = shut), surface step across it, Manning n. Computed once per face per sub-step
    /// (the face law, and the upwind momentum terms of both neighbours, all read it).
    hf_x: Vec<f32>,
    de_x: Vec<f32>,
    n_x: Vec<f32>,
    hf_y: Vec<f32>,
    de_y: Vec<f32>,
    n_y: Vec<f32>,
}

/// Courant number of a sub-step on the gravity wave `sqrt(g h_max)`. The upwind advection needs
/// `(|u| + c) dt / dx < 1` and a dam-break front runs at `|u| + c = 2 sqrt(g h)`, so this sits well
/// under the pure local-inertial bound of ~0.7.
pub const WAVE_CFL: f32 = 0.25;

/// Manning roughness (s/m^(1/3)) of a face touching baseline water (river / lake channel).
pub const MANNING_CHANNEL: f32 = 0.035;
/// Manning roughness of a face over open ground (floodplain, fields, rubble).
pub const MANNING_LAND: f32 = 0.05;
/// Faces shallower than this carry no flow and reset their momentum (m).
pub const FACE_DRY_M: f32 = 1.0e-4;
/// Depth floor used to turn a face discharge into a speed for the advection term (m).
const ADVECTION_MIN_DEPTH_M: f32 = 0.01;
/// A face never runs faster than this many gravity-wave speeds of its deeper cell (the dam-break
/// tip is `2 sqrt(g h)`): a stability bound on the explicit step, not a flow law.
const FACE_SPEED_CAP: f32 = 3.0;
/// Baseline depth above which a cell counts as channel water for the roughness.
const CHANNEL_MIN_DEPTH_M: f32 = 0.05;

/// Sub-steps of `dt_s` so each stays under [`WAVE_CFL`] for water `h_max_m` deep.
#[must_use]
pub fn wave_substeps(dx_m: f32, h_max_m: f32, dt_s: f32) -> u32 {
    let wave = WAVE_CFL * dx_m / (G_MPS2 * h_max_m.max(0.1)).sqrt();
    (dt_s / wave.max(1e-3)).ceil().clamp(1.0, 256.0) as u32
}

/// Active tiles below which a sub-step stays on the calling thread.
const PARALLEL_MIN_TILES: usize = 48;

/// Baseline surface fall (m per cell) below which an edge counts as standing water.
const OUTFALL_MIN_DROP_M: f32 = 1.0e-4;

impl SurfaceWaterField {
    /// Fall (m over one cell) of the *baseline* water surface from the inner neighbour to edge
    /// cell `(x, z)` (largest over its inner neighbours at a corner): > 0 where a river runs out
    /// of the map, 0 for standing water (level baseline), dry ground or a non-edge cell.
    pub(super) fn edge_outfall_drop_m(&self, x: usize, z: usize) -> f32 {
        let (w, h) = (self.width as usize, self.height as usize);
        let i = z * w + x;
        let base = |c: usize| -> Option<f32> {
            let r = self.ref_depth_m.get(c).copied().unwrap_or(0.0);
            (r > CHANNEL_MIN_DEPTH_M).then(|| self.bed_m[c] + r)
        };
        let Some(eta) = base(i) else { return 0.0 };
        let mut inner = [None; 4];
        if x == 0 && w > 1 {
            inner[0] = Some(i + 1);
        }
        if x == w - 1 && w > 1 {
            inner[1] = Some(i - 1);
        }
        if z == 0 && h > 1 {
            inner[2] = Some(i + w);
        }
        if z == h - 1 && h > 1 {
            inner[3] = Some(i - w);
        }
        let drop = inner
            .iter()
            .flatten()
            .filter_map(|&j| base(j).map(|e| e - eta))
            .fold(0.0_f32, f32::max);
        if drop > OUTFALL_MIN_DROP_M { drop } else { 0.0 }
    }
}

/// Uniform-flow discharge (m3/s) of one `dx`-wide channel cell at depth `h_m` under a surface fall
/// of `drop_m` over `dx_m` (Manning, [`MANNING_CHANNEL`]): the steady state of the face law above,
/// so a river fed this much keeps its baseline depth.
#[must_use]
pub fn channel_baseflow_m3s(dx_m: f32, h_m: f32, drop_m: f32) -> f32 {
    if h_m <= 0.0 || drop_m <= 0.0 {
        return 0.0;
    }
    dx_m * h_m.powf(5.0 / 3.0) / MANNING_CHANNEL * (drop_m / dx_m).sqrt()
}

/// Does the edge of tile `t` facing `dir` (0=E, 1=W, 2=N(+z), 3=S) hold any water?
fn edge_wet(tg: &WaterTileGrid, depth: &[f32], w: usize, t: usize, dir: u8) -> bool {
    let (x0, z0, x1, z1) = tg.tile_rect(t);
    match dir {
        0 => (z0..z1).any(|z| depth[z * w + x1 - 1] > EDGE_DRY_M),
        1 => (z0..z1).any(|z| depth[z * w + x0] > EDGE_DRY_M),
        2 => depth[(z1 - 1) * w + x0..(z1 - 1) * w + x1].iter().any(|d| *d > EDGE_DRY_M),
        _ => depth[z0 * w + x0..z0 * w + x1].iter().any(|d| *d > EDGE_DRY_M),
    }
}

impl SurfaceWaterField {
    /// Pick this step's active tiles: awake tiles, tiles with boundary activity, and the neighbours
    /// water can actually cross into (a wet cell on either side of the shared edge).
    pub fn refresh_active_tiles(&mut self) {
        if !self.wired || self.width == 0 || self.height == 0 {
            return;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        if self.depth_m.len() != w * h {
            return;
        }
        let mut tg = std::mem::take(&mut self.tiles);
        if tg.tile_count() == 0 {
            tg = WaterTileGrid::new(self.width, self.height, self.origin_x, self.origin_z);
        }
        tg.begin_refresh();
        if self.inflow_m3s > 0.0 {
            for k in 0..tg.inflow_tiles.len() {
                let t = tg.inflow_tiles[k] as usize;
                tg.add_base(t);
            }
        }
        // Open boundary: an edge cell standing above its ghost drains, so its tile must run.
        let draining = |i: usize| {
            let (x, z) = (i % w, i / w);
            let ghost = if self.edge_outfall_drop_m(x, z) > 0.0 {
                0.0
            } else {
                self.ref_depth_m.get(i).copied().unwrap_or(0.0)
            };
            self.depth_m[i] > ghost + 1e-3 && self.river.rate_at(i) <= 0.0
        };
        for x in 0..w {
            for z in [0, h - 1] {
                if draining(z * w + x) {
                    let t = tg.tile_of(x as u32, z as u32);
                    tg.add_base(t);
                }
            }
        }
        for z in 0..h {
            for x in [0, w - 1] {
                if draining(z * w + x) {
                    let t = tg.tile_of(x as u32, z as u32);
                    tg.add_base(t);
                }
            }
        }
        // A dam passing water wakes the tiles on both sides of its faces.
        self.wake_dam_tiles(&mut tg);
        let base = tg.base_tiles();
        let (nx, nz) = (tg.nx as usize, tg.nz as usize);
        for &t in &base {
            let t = t as usize;
            let (tx, tz) = (t % nx, t / nx);
            let consider = |tg: &mut WaterTileGrid, n: usize, dir: u8, back: u8| {
                if !tg.is_active(n)
                    && (edge_wet(tg, &self.depth_m, w, t, dir) || edge_wet(tg, &self.depth_m, w, n, back))
                {
                    tg.add_halo(n);
                }
            };
            if tx + 1 < nx {
                consider(&mut tg, t + 1, 0, 1);
            }
            if tx > 0 {
                consider(&mut tg, t - 1, 1, 0);
            }
            if tz + 1 < nz {
                consider(&mut tg, t + nx, 2, 3);
            }
            if tz > 0 {
                consider(&mut tg, t - nx, 3, 2);
            }
        }
        tg.seal_active();
        self.tiles = tg;
    }

    /// Deepest water over the cells of the active tiles (CFL input; 0 when nothing is active).
    #[must_use]
    pub fn active_depth_max(&self) -> f32 {
        let w = self.width as usize;
        let mut m = 0.0_f32;
        for &t in &self.tiles.active {
            let (x0, z0, x1, z1) = self.tiles.tile_rect(t as usize);
            for z in z0..z1 {
                for d in &self.depth_m[z * w + x0..z * w + x1] {
                    m = m.max(*d);
                }
            }
        }
        m
    }

    /// One momentum sub-step over the active tiles. Conservative volume update; returns the
    /// boundary volume actually applied (inflow - open-edge drain, m3).
    pub fn step_active_substep(&mut self, dt_s: f32) -> f64 {
        if !self.wired || self.width < 2 || self.height < 2 || dt_s <= 0.0 {
            return 0.0;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let n = w * h;
        if self.depth_m.len() != n || self.tiles.active.is_empty() {
            return 0.0;
        }
        let dx = self.dx_m;
        let cell_a = dx * dx;
        let mut sc = std::mem::take(&mut self.scratch);
        if sc.flux_x.len() != n {
            sc.flux_x = vec![0.0; n];
            sc.flux_y = vec![0.0; n];
            sc.scale = vec![1.0; n];
        }
        if sc.pipe_out.len() != n {
            sc.pipe_out = vec![0.0; n];
        }
        if sc.hf_x.len() != n {
            for v in [&mut sc.hf_x, &mut sc.de_x, &mut sc.n_x, &mut sc.hf_y, &mut sc.de_y, &mut sc.n_y] {
                *v = vec![-1.0; n];
            }
        }
        let mut tg = std::mem::take(&mut self.tiles);
        let (nx, nz) = (tg.nx as usize, tg.nz as usize);
        // The passes run per band (one row of tiles) on all cores: a band writes only its own rows and
        // reads its neighbours' from the pass before, so the result does not depend on the threads.
        // Few tiles are not worth handing out.
        let edge = tg.edge as usize;
        let band = edge * w;
        let min_bands = if tg.active.len() < PARALLEL_MIN_TILES { usize::MAX } else { 1 };

        if self.qx_m3s.len() != n {
            self.qx_m3s = vec![0.0; n];
            self.qy_m3s = vec![0.0; n];
        }

        // Pass 1: face fluxes by the momentum law (module docs). `state` is the flow depth at the
        // face and the surface step across it, clipped at walls and crests: a wall shuts the face
        // unless the water clears its top, and over a crest the depth is the water above it.
        {
            let dt = dt_s;
            let state = |i: usize, j: usize| -> Option<(f32, f32)> {
                let raw_i = self.bed_m[i] + self.depth_m[i];
                let raw_j = self.bed_m[j] + self.depth_m[j];
                let crest = self.wall_top_m(i).max(self.wall_top_m(j));
                let (eta_i, eta_j, floor) = if crest > 0.0 {
                    if raw_i.max(raw_j) <= crest {
                        return None;
                    }
                    (raw_i.max(crest), raw_j.max(crest), self.bed_m[i].max(self.bed_m[j]).max(crest))
                } else {
                    (raw_i, raw_j, self.bed_m[i].max(self.bed_m[j]))
                };
                let hf = eta_i.max(eta_j) - floor;
                (hf >= FACE_DRY_M).then_some((hf, eta_j - eta_i))
            };
            let roughness = |i: usize, j: usize| -> f32 {
                let wet = |c: usize| self.ref_depth_m.get(c).is_some_and(|r| *r > CHANNEL_MIN_DEPTH_M);
                if wet(i) || wet(j) {
                    MANNING_CHANNEL
                } else {
                    MANNING_LAND
                }
            };
            // Pass 0: each face's state once per sub-step, over the active tiles plus a one-cell
            // border (the upwind momentum term reads the faces just outside a tile). A band writes
            // its own rows only, so it also does the border rows of the bands above and below.
            let tg = &tg;
            (sc.hf_x.par_chunks_mut(band), sc.de_x.par_chunks_mut(band), sc.n_x.par_chunks_mut(band))
                .into_par_iter()
                .zip((sc.hf_y.par_chunks_mut(band), sc.de_y.par_chunks_mut(band), sc.n_y.par_chunks_mut(band)))
                .enumerate()
                .with_min_len(min_bands)
                .for_each(|(tz, ((hf_x, de_x, n_x), (hf_y, de_y, n_y)))| {
                    let (b0, b1) = (tz * edge, ((tz + 1) * edge).min(h));
                    for r in tz.saturating_sub(1)..(tz + 2).min(nz) {
                        for &t in tg.active_row(r) {
                            let (x0, z0, x1, z1) = tg.tile_rect(t as usize);
                            for z in z0.saturating_sub(1).max(b0)..(z1 + 1).min(b1) {
                                for x in x0.saturating_sub(1)..(x1 + 1).min(w) {
                                    let i = z * w + x;
                                    let o = i - b0 * w;
                                    if x + 1 < w {
                                        let (hf, de) = state(i, i + 1).unwrap_or((-1.0, 0.0));
                                        hf_x[o] = hf;
                                        de_x[o] = de;
                                        n_x[o] = roughness(i, i + 1);
                                    }
                                    if z + 1 < h {
                                        let (hf, de) = state(i, i + w).unwrap_or((-1.0, 0.0));
                                        hf_y[o] = hf;
                                        de_y[o] = de;
                                        n_y[o] = roughness(i, i + w);
                                    }
                                }
                            }
                        }
                    }
                });
            // Streamwise momentum flux q^2/h (per-width units) through face `a` (its state `hfa`).
            let momentum_flux = |hfa: &[f32], a: usize, q_total: f32| -> f32 {
                let hk = hfa[a];
                if hk < 0.0 {
                    0.0
                } else {
                    let qw = q_total / dx;
                    qw * qw / hk.max(ADVECTION_MIN_DEPTH_M)
                }
            };
            // New discharge of the face between `i` and `j = i + stride` from the old ones `qs`.
            let depth = &self.depth_m;
            let new_q = |i: usize,
                         stride: usize,
                         qs: &[f32],
                         hfa: &[f32],
                         dea: &[f32],
                         na: &[f32],
                         has_prev: bool,
                         has_next: bool|
             -> f32 {
                let hf = hfa[i];
                if hf < 0.0 {
                    return 0.0;
                }
                let d_eta = dea[i];
                let j = i + stride;
                let qw = qs[i] / dx;
                let own = momentum_flux(hfa, i, qs[i]);
                let advect = if qw >= 0.0 {
                    if has_prev {
                        (own - momentum_flux(hfa, i - stride, qs[i - stride])) / dx
                    } else {
                        0.0
                    }
                } else if has_next {
                    (momentum_flux(hfa, j, qs[j]) - own) / dx
                } else {
                    0.0
                };
                let n_man = na[i];
                let drive = G_MPS2 * hf * d_eta / dx + advect;
                let friction = 1.0 + G_MPS2 * dt * n_man * n_man * qw.abs() / (hf * hf * hf.cbrt());
                let cap = FACE_SPEED_CAP * (G_MPS2 * depth[i].max(depth[j])).sqrt() * hf;
                ((qw - dt * drive) / friction).clamp(-cap, cap) * dx
            };
            let (hf_x, de_x, n_x) = (&sc.hf_x, &sc.de_x, &sc.n_x);
            let (hf_y, de_y, n_y) = (&sc.hf_y, &sc.de_y, &sc.n_y);
            sc.flux_x
                .par_chunks_mut(band)
                .zip(sc.flux_y.par_chunks_mut(band))
                .enumerate()
                .with_min_len(min_bands)
                .for_each(|(tz, (flux_x, flux_y))| {
                    let b0 = tz * band;
                    for &t in tg.active_row(tz) {
                        let t = t as usize;
                        let (x0, z0, x1, z1) = tg.tile_rect(t);
                        let tx = t % nx;
                        let east_ok = tx + 1 < nx && tg.is_active(t + 1);
                        let north_ok = tz + 1 < nz && tg.is_active(t + nx);
                        let west_on = tx > 0 && tg.is_active(t - 1);
                        for z in z0..z1 {
                            for x in x0..x1 {
                                let i = z * w + x;
                                if x + 1 < w {
                                    flux_x[i - b0] = if x + 1 < x1 || east_ok {
                                        new_q(i, 1, &self.qx_m3s, hf_x, de_x, n_x, x > 0, x + 2 < w)
                                    } else {
                                        0.0
                                    };
                                }
                                if z + 1 < h {
                                    flux_y[i - b0] = if z + 1 < z1 || north_ok {
                                        new_q(i, w, &self.qy_m3s, hf_y, de_y, n_y, z > 0, z + 2 < h)
                                    } else {
                                        0.0
                                    };
                                }
                                // Faces owned by a sleeping neighbour tile carry nothing.
                                if x == x0 && x > 0 && !west_on {
                                    flux_x[i - 1 - b0] = 0.0;
                                }
                            }
                        }
                    }
                    // Same for a sleeping tile of this band below an active one of the next.
                    if tz + 1 < nz {
                        for &t in tg.active_row(tz + 1) {
                            let t = t as usize;
                            if !tg.is_active(t - nx) {
                                let (x0, z0, x1, _) = tg.tile_rect(t);
                                let row = (z0 - 1) * w - b0;
                                flux_y[row + x0..row + x1].fill(0.0);
                            }
                        }
                    }
                });
        }

        // Dam faces: outlets, spillways and turbines pass water from the cell above the dam to the
        // cell below it by the local head. They draw on the same donor budget as the face fluxes.
        sc.pipes.clear();
        self.collect_dam_pipes(dt_s, &tg, self.far_release.as_ref(), &mut sc.pipes);
        for p in &sc.pipes {
            if p.from != NO_DONOR {
                sc.pipe_out[p.from] += p.q;
            }
        }

        // Pass 2: outflow limiter — each cell can't give more than it holds.
        {
            let (tg, flux_x, flux_y, pipe_out, depth) = (&tg, &sc.flux_x, &sc.flux_y, &sc.pipe_out, &self.depth_m);
            sc.scale.par_chunks_mut(band).enumerate().with_min_len(min_bands).for_each(|(tz, scale)| {
                for &t in tg.active_row(tz) {
                    let (x0, z0, x1, z1) = tg.tile_rect(t as usize);
                    for z in z0..z1 {
                        for x in x0..x1 {
                            let i = z * w + x;
                            let mut out = flux_x[i].max(0.0) + flux_y[i].max(0.0) + pipe_out[i];
                            if x > 0 {
                                out += (-flux_x[i - 1]).max(0.0);
                            }
                            if z > 0 {
                                out += (-flux_y[i - w]).max(0.0);
                            }
                            let vol = depth[i] * cell_a;
                            let want = out * dt_s;
                            scale[i - tz * band] = if want > vol && want > 0.0 { vol / want } else { 1.0 };
                        }
                    }
                }
            });
        }

        // Pass 3: apply the limiter to the faces (donor's scale), track per-tile peak flux.
        let peak_flux;
        {
            let mut max_flux = std::mem::take(&mut tg.max_flux);
            let (tg, scale) = (&tg, &sc.scale);
            (sc.flux_x.par_chunks_mut(band), sc.flux_y.par_chunks_mut(band), max_flux.par_chunks_mut(nx))
                .into_par_iter()
                .enumerate()
                .with_min_len(min_bands)
                .for_each(|(tz, (flux_x, flux_y, max_flux))| {
                    for &t in tg.active_row(tz) {
                        let t = t as usize;
                        let (x0, z0, x1, z1) = tg.tile_rect(t);
                        let mut peak = 0.0_f32;
                        for z in z0..z1 {
                            for x in x0..x1 {
                                let i = z * w + x;
                                for (on, stride, flux) in
                                    [(x + 1 < w, 1, &mut *flux_x), (z + 1 < h, w, &mut *flux_y)]
                                {
                                    let f = flux[i - tz * band];
                                    if on && f != 0.0 {
                                        let f = f * scale[if f >= 0.0 { i } else { i + stride }];
                                        flux[i - tz * band] = f;
                                        peak = peak.max(f.abs());
                                    }
                                }
                            }
                        }
                        max_flux[t - tz * nx] = max_flux[t - tz * nx].max(peak);
                    }
                });
            peak_flux = max_flux;
        }
        tg.max_flux = peak_flux;

        // The pipes take the donor's limiter too; flow over each crest is read off the final fluxes.
        for p in &mut sc.pipes {
            if p.from != NO_DONOR {
                p.q *= sc.scale[p.from];
                sc.pipe_out[p.from] = 0.0;
            }
        }
        self.tally_overtop(&tg, &sc.flux_x, &sc.flux_y, dt_s);

        // Pass 4: divergence + boundaries, depth updated in place (a cell reads only its own old
        // depth and the already-final face fluxes).
        let mut depth = std::mem::take(&mut self.depth_m);
        let mut qx = std::mem::take(&mut self.qx_m3s);
        let mut qy = std::mem::take(&mut self.qy_m3s);
        let mut wet_since = std::mem::take(&mut self.wet_since_s);
        let mut max_rate = std::mem::take(&mut tg.max_rate);
        let mut moved = std::mem::take(&mut tg.moved_m);
        let band_applied: Vec<f64> = {
            let (field, tg, flux_x, flux_y) = (&*self, &tg, &sc.flux_x, &sc.flux_y);
            (depth.par_chunks_mut(band), qx.par_chunks_mut(band), qy.par_chunks_mut(band))
                .into_par_iter()
                .zip((wet_since.par_chunks_mut(band), max_rate.par_chunks_mut(nx), moved.par_chunks_mut(nx)))
                .enumerate()
                .with_min_len(min_bands)
                .map(|(tz, ((depth, qx, qy), (wet_since, max_rate, moved)))| {
                    let b0 = tz * band;
                    let mut applied = 0.0_f64;
                    for &t in tg.active_row(tz) {
                        let t = t as usize;
                        let (x0, z0, x1, z1) = tg.tile_rect(t);
                        let mut peak_rate = 0.0_f32;
                        for z in z0..z1 {
                            for x in x0..x1 {
                                let i = z * w + x;
                                let mut div = flux_x[i] + flux_y[i];
                                if x > 0 {
                                    div -= flux_x[i - 1];
                                }
                                if z > 0 {
                                    div -= flux_y[i - w];
                                }
                                let mut dvol = -div * dt_s;
                                // River source: the headwater cell's baseflow (WM-2, `sources.rs`).
                                let q_src = field.river.rate_at(i);
                                if q_src > 0.0 {
                                    dvol += q_src * dt_s;
                                    applied += f64::from(q_src * dt_s);
                                }
                                // Open map edge. Where the baseline water surface falls out of the map (a
                                // river mouth) the river runs on past the edge: the outflow is the uniform
                                // flow of the cell's *current* depth on that fall (normal-depth boundary,
                                // capped at critical flow), so it hands over without a step at baseflow and
                                // drains the reach dry when the supply stops. Elsewhere (sea, lake, dry
                                // ground) a radiating boundary into a ghost cell that holds the baseline
                                // depth: the excess leaves at the gravity-wave speed, so standing water stays
                                // at the world's level and a flood wave leaves without reflecting.
                                if q_src <= 0.0 && (x == 0 || z == 0 || x == w - 1 || z == h - 1) {
                                    let h0 = depth[i - b0];
                                    let drop = field.edge_outfall_drop_m(x, z);
                                    let q_out = if drop > 0.0 {
                                        channel_baseflow_m3s(dx, h0, drop).min(dx * (G_MPS2 * h0).sqrt() * h0)
                                    } else {
                                        let h_ghost = field.ref_depth_m.get(i).copied().unwrap_or(0.0);
                                        if h0 > h_ghost { dx * (G_MPS2 * h0).sqrt() * (h0 - h_ghost) } else { 0.0 }
                                    };
                                    if q_out > 0.0 {
                                        let avail = (h0 * cell_a + dvol).max(0.0);
                                        let sink = (q_out * dt_s).clamp(0.0, avail);
                                        dvol -= sink;
                                        applied -= f64::from(sink);
                                    }
                                }
                                let dd = dvol / cell_a;
                                peak_rate = peak_rate.max(dd.abs() / dt_s);
                                let d = (depth[i - b0] + dd).max(0.0);
                                depth[i - b0] = d;
                                qx[i - b0] = flux_x[i];
                                qy[i - b0] = flux_y[i];
                                if d > 0.05 {
                                    wet_since[i - b0] += dt_s;
                                } else {
                                    wet_since[i - b0] = 0.0;
                                }
                            }
                        }
                        let k = t - tz * nx;
                        max_rate[k] = max_rate[k].max(peak_rate);
                        moved[k] += peak_rate * dt_s;
                    }
                    applied
                })
                .collect()
        };
        self.depth_m = depth;
        self.qx_m3s = qx;
        self.qy_m3s = qy;
        self.wet_since_s = wet_since;
        tg.max_rate = max_rate;
        tg.moved_m = moved;
        // Summed in band order, so the total does not depend on the threads.
        let mut applied: f64 = band_applied.iter().sum();

        // Apply the dam pipes (volume leaves the donor, arrives below the dam). A far-field source
        // has no donor: its volume is new to the field, so it counts as applied.
        for k in 0..sc.pipes.len() {
            let p = sc.pipes[k];
            let dvol = p.q * dt_s;
            if p.from != NO_DONOR {
                self.depth_m[p.from] = (self.depth_m[p.from] - dvol / cell_a).max(0.0);
            } else {
                applied += f64::from(dvol);
            }
            self.depth_m[p.to] += dvol / cell_a;
            for c in [p.from, p.to] {
                if c == NO_DONOR {
                    continue;
                }
                let t = tg.tile_of((c % w) as u32, (c / w) as u32);
                tg.max_rate[t] = tg.max_rate[t].max(p.q / cell_a);
                tg.moved_m[t] += p.q / cell_a * dt_s;
                tg.max_flux[t] = tg.max_flux[t].max(p.q);
            }
            self.tally_pipe(&p, dt_s);
        }

        self.scratch = sc;
        self.tiles = tg;
        applied
    }

    /// One momentum sub-step over the whole field (wakes every tile first). For callers that
    /// drive the kernel directly (benchmarks, unit tests); the simulation uses [`Self::step`].
    pub fn step_virtual_pipes_sub(&mut self, dt_s: f32) -> f64 {
        if !self.wired {
            return 0.0;
        }
        self.tiles.touch_all();
        self.refresh_active_tiles();
        let applied = self.step_active_substep(dt_s);
        self.settle_active_tiles();
        applied
    }

    /// Fold the step's tile stats (calm tiles sleep) and queue the changed chunks as dirty.
    pub fn settle_active_tiles(&mut self) {
        self.report_rained_tiles();
        self.tiles.settle();
        let mut tg = std::mem::take(&mut self.tiles);
        tg.flush_dirty_into(&mut self.dirty_chunks);
        self.tiles = tg;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::water::{SurfaceWaterMode, WATER_SLEEP_STEPS};
    use bevy::prelude::{Entity, IVec2};

    /// 128x128 map: dry ground at 30 m with a stone basin (x 30..80, z 30..70) whose bed is 10 m,
    /// holding a still 5 m lake (surface 15 m, well under the rim).
    fn lake_map() -> SurfaceWaterField {
        let (w, h) = (128_u32, 128_u32);
        let mut bed = vec![30.0_f32; (w * h) as usize];
        for z in 30..70 {
            for x in 30..80 {
                bed[(z * w + x) as usize] = 10.0;
            }
        }
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, w, h, bed, 0.0);
        f.mode = SurfaceWaterMode::VirtualPipes;
        for z in 30..70 {
            for x in 30..80 {
                let i = f.idx(x, z);
                f.depth_m[i] = 5.0;
            }
        }
        f.recompute_mass();
        f.tiles.touch_wet(&f.depth_m);
        f
    }

    #[test]
    fn a_still_lake_on_the_map_goes_to_sleep() {
        let mut f = lake_map();
        let mass0 = f.mass_m3;
        f.refresh_active_tiles();
        let (total, active, _) = f.tile_stats();
        assert!(active > 0 && active < total, "only the lake's tiles run: {active}/{total}");
        for _ in 0..(WATER_SLEEP_STEPS + 6) {
            f.step(1.0, 0.0, 1.0, 0.0, 0.0);
        }
        f.refresh_active_tiles();
        assert_eq!(f.tile_stats().1, 0, "a settled lake costs nothing");
        assert!((f.mass_m3 - mass0).abs() < 1e-6 * mass0, "mass kept: {} vs {mass0}", f.mass_m3);
        assert!(f.depth_m.iter().all(|d| *d <= 5.0 + 1e-3), "a lake at rest does not slosh");
    }

    #[test]
    fn a_crater_beside_a_sleeping_lake_wakes_it_and_the_water_flows_in() {
        let mut f = lake_map();
        for _ in 0..(WATER_SLEEP_STEPS + 6) {
            f.step(1.0, 0.0, 1.0, 0.0, 0.0);
        }
        f.refresh_active_tiles();
        assert_eq!(f.tile_stats().1, 0, "asleep before the strike");
        // The strike digs the dike just east of the lake (next tile over: x 80 is tile 5).
        assert!(f.apply_bed_delta(80, 50, -25.0));
        let pit = f.idx(80, 50);
        assert_eq!(f.depth_m[pit], 0.0);
        let mass0 = f.mass_m3;
        f.step(1.0, 0.0, 1.0, 0.0, 0.0);
        assert!(f.tile_stats().1 > 0, "the touch woke the tile and its wet neighbour");
        for _ in 0..20 {
            f.step(1.0, 0.0, 1.0, 0.0, 0.0);
        }
        assert!(f.depth_m[pit] > 1.0, "water ran into the crater: {}", f.depth_m[pit]);
        assert!((f.mass_m3 - mass0).abs() < 1e-6 * mass0, "volume conserved");
        assert!(!f.take_dirty_chunks().is_empty(), "the moved water queued its chunks");
    }

    #[test]
    fn active_tile_stepping_equals_the_full_field_step() {
        let make = || {
            let n = 96 * 96;
            let mut f = SurfaceWaterField::default();
            f.allocate(0, 0, 96, 96, vec![0.0; n], 0.0);
            for z in 40..56 {
                for x in 40..56 {
                    let i = f.idx(x, z);
                    f.depth_m[i] = 3.0;
                }
            }
            f.recompute_mass();
            f.tiles.touch_wet(&f.depth_m);
            f
        };
        let (mut full, mut active) = (make(), make());
        for _ in 0..30 {
            full.step_virtual_pipes_sub(0.05);
            active.refresh_active_tiles();
            active.step_active_substep(0.05);
            active.settle_active_tiles();
        }
        assert!(active.tile_stats().1 < active.tile_stats().0, "the far tiles never ran");
        let worst = full
            .depth_m
            .iter()
            .zip(&active.depth_m)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 1e-4, "active stepping drifted from the full solve by {worst} m");
        assert!(full.depth_m.iter().any(|d| *d > 0.5 && *d < 2.9), "the block really spread");
    }

    #[test]
    fn the_result_does_not_depend_on_the_number_of_threads() {
        // A sloping, bumpy map with a wall and a big block of water, all of it moving.
        let run = |threads: usize| {
            let (w, h) = (250_u32, 230_u32);
            let bed = (0..w * h).map(|i| ((i % w) as f32) * 0.02 + ((i * 7919) % 13) as f32 * 0.05).collect();
            let mut f = SurfaceWaterField::default();
            f.allocate(0, 0, w, h, bed, 0.0);
            for z in 20..200 {
                for x in 100..230 {
                    let i = f.idx(x, z);
                    f.depth_m[i] = 4.0 + (x % 5) as f32 * 0.3;
                }
            }
            f.recompute_mass();
            f.tiles.touch_wet(&f.depth_m);
            f.refresh_active_tiles();
            assert!(f.tile_stats().1 >= PARALLEL_MIN_TILES, "enough tiles to share out");
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            pool.install(|| (0..20).for_each(|_| f.advance(0.2)));
            f
        };
        let (one, many) = (run(1), run(6));
        assert!(one.depth_m == many.depth_m && one.qx_m3s == many.qx_m3s && one.qy_m3s == many.qy_m3s);
        assert_eq!(one.mass_m3, many.mass_m3);
        assert!(one.mass_error_frac < 1e-4, "volume kept: {}", one.mass_error_frac);
    }

    #[test]
    fn a_second_dam_far_from_the_first_gets_its_own_barrier() {
        let n = 256 * 256;
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 256, 256, vec![0.0; n], 0.0);
        let row = |x0: i32, x1: i32, z: i32| -> Vec<IVec2> { (x0..x1).map(|x| IVec2::new(x, z)).collect() };
        let (a, b) = (Entity::from_bits(1 << 32 | 7), Entity::from_bits(1 << 32 | 9));
        let (ta, tb) = (row(20, 40, 40), row(200, 220, 210));
        f.install_barrier_tiles_for(&ta, 12.0, Some(a));
        f.install_barrier_tiles_for(&tb, 20.0, Some(b));
        let crest = |f: &SurfaceWaterField, t: &IVec2| f.hydraulics.barrier_crest_m[f.idx(t.x as u32, t.y as u32)];
        assert!(ta.iter().all(|t| crest(&f, t) > 11.9), "first dam stands");
        assert!(tb.iter().all(|t| crest(&f, t) > 19.9), "the far dam stands too");
        // Each dam keeps its own damage state: a broken column of B leaves A intact.
        assert!(f.set_barrier_column_fractions(&[(IVec2::new(210, 210), 0.0)]));
        assert_eq!(f.hydraulics.barrier_crest_m[f.idx(210, 210)], 0.0);
        assert!(ta.iter().all(|t| crest(&f, t) > 11.9));
        // A breach of B clears B only; A keeps holding.
        f.apply_barrier_breach_for(Some(b), true, 0.0);
        assert!(tb.iter().all(|t| crest(&f, t) == 0.0));
        assert!(ta.iter().all(|t| crest(&f, t) > 11.9));
        assert!(f.has_barrier());
    }
}
