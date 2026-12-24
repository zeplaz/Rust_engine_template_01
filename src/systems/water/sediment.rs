//! DW-5 — fast water washes loose material (rubble, crater rims, dam debris) downstream.
//!
//! Water domain reader of terrain truth: loose material is the positive part of the DW-1 ground
//! delta (heaps and rims laid on the DEM). FA-4: faster water also scours the natural ground
//! itself (down to [`SCOUR_MAX_DEPTH_M`] below the original surface), and a bank cut steeper
//! than [`SLUMP_MAX_STEP_M`] above scoured channel slumps into it. Where the cell velocity
//! exceeds [`WASH_THRESHOLD_M_S`] the flow picks material up and moves it one tile along the
//! flow; it settles where the water slows, because nothing is picked up there. Moves go back
//! to terrain as `GroundDeformOp::Transfer` (volume conserved), so the voxel ground, the bed and
//! ecology all follow the one owner.

use bevy::prelude::*;

use super::surface_water::SurfaceWaterField;
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue, GroundDeltaBook};

/// Velocity above which loose debris moves (m/s).
pub const WASH_THRESHOLD_M_S: f32 = 1.2;
/// Metres of loose material moved per second per m/s above the threshold.
pub const WASH_RATE_M_PER_S: f32 = 0.004;
/// Engineered, compacted fill (graded embankments, road / rail fill) resists far more: bare
/// compacted earth starts to erode near 2.5 m/s (loose gravel / rubble near 1.2 m/s) and at a
/// fraction of the rate, so it goes by overtopping and breach flow, not by a river at its toe.
pub const COMPACTED_WASH_THRESHOLD_M_S: f32 = 2.5;
/// Erodibility of compacted fill relative to loose material.
pub const COMPACTED_WASH_RATE_FACTOR: f32 = 0.25;
/// FA-4: natural ground (no loose cover, no fill) scours above this velocity (m/s): firm soil
/// and gravel beds hold a normal river and go in a flood or a breach.
pub const SCOUR_THRESHOLD_M_S: f32 = 3.0;
/// Metres of natural ground scoured per second per m/s above [`SCOUR_THRESHOLD_M_S`].
pub const SCOUR_RATE_M_PER_S: f32 = 0.0005;
/// Deepest scour (m below the world-gen surface) a cell reaches: past it is rock.
pub const SCOUR_MAX_DEPTH_M: f32 = 4.0;
/// A cell standing more than this (m) over a scoured neighbour with water in it sheds the excess
/// into it (wet bank slump), so a cut channel has slopes, not vertical walls.
pub const SLUMP_MAX_STEP_M: f32 = 4.0;
/// A neighbour counts as scoured channel once cut this far (m) below its original surface.
const SLUMP_SCOURED_M: f32 = 0.25;
/// Share of the excess step shed per wash pass.
const SLUMP_SHARE_PER_PASS: f32 = 0.25;

/// FA-4b lateral bank erosion: a bank standing over fast water is undercut and falls in. The
/// flow drives it with half its speed along the bank (shear) plus its full speed into it (an
/// outer bend, a corner the flood is thrown against); above [`SCOUR_THRESHOLD_M_S`] the bank
/// face retreats at this rate (m per s per m/s of excess). Faster than bed scour: an undercut
/// face falls in blocks.
pub const BANK_RATE_M_PER_S: f32 = 0.002;
/// Deepest a bank is cut back (m below its world-gen surface).
pub const BANK_MAX_CUT_M: f32 = 24.0;
/// A neighbour counts as a bank when its ground stands this far (m) over the fast cell's bed.
const BANK_MIN_STEP_M: f32 = 0.5;

/// Cap per cell per tick (m) so a time-skip step can't teleport a heap.
const WASH_MAX_PER_TICK_M: f32 = 0.5;
/// Cells processed per tick at most (bounded cost on a flood).
const WASH_MAX_CELLS: usize = 4096;

/// Cell-centred flow at grid cell `(x, z)`: `(qx, qz, speed m/s)` from the two faces of the cell
/// and of its west / south neighbour. Speed is 0 on a dry cell.
#[must_use]
pub fn cell_flow(field: &SurfaceWaterField, x: usize, z: usize) -> (f32, f32, f32) {
    let w = field.width as usize;
    let i = z * w + x;
    let qx = 0.5 * (field.qx_m3s[i] + if x > 0 { field.qx_m3s[i - 1] } else { field.qx_m3s[i] });
    let qz = 0.5 * (field.qy_m3s[i] + if z > 0 { field.qy_m3s[i - w] } else { field.qy_m3s[i] });
    let d = field.depth_m[i];
    let v = if d < 0.05 { 0.0 } else { (qx * qx + qz * qz).sqrt() / (d * field.dx_m.max(1e-3)) };
    // Face flux over this cell's own depth overstates speed at a wet front (a deep cell's flux
    // into a thin one read 25-230 m/s, Froude 6-30, at the seed-77 breach front). Flood flow
    // stays near Froude 2 (99th percentile of the same run: 1.96).
    let v = v.min(CELL_FLOW_MAX_FROUDE * (9.81 * d.max(0.0)).sqrt());
    (qx, qz, v)
}

/// Highest Froude number [`cell_flow`] reports.
pub const CELL_FLOW_MAX_FROUDE: f32 = 2.0;

/// A dam barrier or a standing building is on cell `i`. Wash, slump and bank erosion leave its
/// ground alone: the structure's own failure rules own it.
fn structure_on(field: &SurfaceWaterField, i: usize) -> bool {
    let crest = field.hydraulics.barrier_crest_m.get(i).copied().unwrap_or(0.0);
    let obstacle = field.obstacle_top_m.get(i).copied().unwrap_or(0.0);
    crest > 0.0 || obstacle > 0.0
}

/// One wash step: `(from tile, to tile, metres)` for every cell fast enough to carry debris.
#[must_use]
pub fn wash_moves(field: &SurfaceWaterField, delta: &GroundDeltaBook, dt_s: f32) -> Vec<(IVec2, IVec2, f32)> {
    let mut out = Vec::new();
    if !field.wired || dt_s <= 0.0 || delta.delta_m.is_empty() {
        return out;
    }
    let (w, h) = (field.width as usize, field.height as usize);
    for z in 0..h {
        for x in 0..w {
            let i = z * w + x;
            let d = field.depth_m[i];
            if d < 0.05 || structure_on(field, i) {
                continue;
            }
            let t = IVec2::new(field.origin_x + x as i32, field.origin_z + z as i32);
            let loose = delta.loose_at(t.x, t.y);
            let compacted = delta.compacted_at(t.x, t.y);
            let (qx, qz, v) = cell_flow(field, x, z);
            if v <= WASH_THRESHOLD_M_S {
                continue;
            }
            // Loose cover first; compacted fill below it only under faster water, and slower.
            let mut take = ((v - WASH_THRESHOLD_M_S) * WASH_RATE_M_PER_S * dt_s).min(loose);
            if (take < loose || loose <= 0.01)
                && v > COMPACTED_WASH_THRESHOLD_M_S && compacted > 0.0 {
                    let core = (v - COMPACTED_WASH_THRESHOLD_M_S)
                        * WASH_RATE_M_PER_S
                        * COMPACTED_WASH_RATE_FACTOR
                        * dt_s;
                    take += core.min(compacted);
                }
            // FA-4: bare natural ground scours under faster water, down to the scour floor.
            if take < 1e-4 && loose <= 0.01 && compacted <= 0.01 && v > SCOUR_THRESHOLD_M_S {
                let room = (SCOUR_MAX_DEPTH_M + delta.delta_at(t.x, t.y)).max(0.0);
                take = ((v - SCOUR_THRESHOLD_M_S) * SCOUR_RATE_M_PER_S * dt_s).min(room);
            }
            let take = take.min(WASH_MAX_PER_TICK_M);
            if take <= 1e-4 {
                continue;
            }
            let step = if qx.abs() >= qz.abs() {
                IVec2::new(qx.signum() as i32, 0)
            } else {
                IVec2::new(0, qz.signum() as i32)
            };
            out.push((t, t + step, take));
            if out.len() >= WASH_MAX_CELLS {
                return out;
            }
        }
    }
    out
}

/// FA-4 wet bank slump: `(from, to, metres)` for every cell standing more than
/// [`SLUMP_MAX_STEP_M`] over a wet neighbour that the water has scoured (or that holds loose
/// debris washed against it). Only cut banks move: a natural gorge wall over an unscoured river
/// stays put. Volume is kept (it lands in the channel as loose material the flow carries on).
#[must_use]
pub fn slump_moves(field: &SurfaceWaterField, delta: &GroundDeltaBook) -> Vec<(IVec2, IVec2, f32)> {
    let mut out = Vec::new();
    if !field.wired || delta.delta_m.is_empty() || field.bed_m.len() != field.depth_m.len() {
        return out;
    }
    let (w, h) = (field.width as i32, field.height as i32);
    for z in 0..h {
        for x in 0..w {
            let j = (z * w + x) as usize;
            if field.depth_m[j] < 0.05 {
                continue;
            }
            let low = IVec2::new(field.origin_x + x, field.origin_z + z);
            if delta.delta_at(low.x, low.y) > -SLUMP_SCOURED_M {
                continue;
            }
            for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                let (nx, nz) = (x + d.x, z + d.y);
                if nx < 0 || nz < 0 || nx >= w || nz >= h {
                    continue;
                }
                let i = (nz * w + nx) as usize;
                let step = field.bed_m[i] - field.bed_m[j];
                if step <= SLUMP_MAX_STEP_M || structure_on(field, i) {
                    continue;
                }
                let high = low + d;
                // The bank never cuts below its own scour floor.
                let room = (SCOUR_MAX_DEPTH_M + delta.delta_at(high.x, high.y)).max(0.0);
                let m = ((step - SLUMP_MAX_STEP_M) * 0.5 * SLUMP_SHARE_PER_PASS).min(room).min(WASH_MAX_PER_TICK_M);
                if m > 1e-3 {
                    out.push((high, low, m));
                }
            }
            if out.len() >= WASH_MAX_CELLS {
                return out;
            }
        }
    }
    out
}

/// FA-4b lateral bank erosion: `(bank tile, channel tile, metres)` for every bank standing over
/// fast water. The bank's ground is cut back (down to [`BANK_MAX_CUT_M`] below its world-gen
/// surface, never below the channel bed) and lands in the channel as loose material the flow
/// carries on. Structures (dam barrier, buildings) are not banks: their own failure rules own them.
#[must_use]
pub fn bank_moves(field: &SurfaceWaterField, delta: &GroundDeltaBook, dt_s: f32) -> Vec<(IVec2, IVec2, f32)> {
    let mut out = Vec::new();
    if !field.wired || dt_s <= 0.0 || delta.delta_m.is_empty() || field.bed_m.len() != field.depth_m.len() {
        return out;
    }
    let (w, h) = (field.width as i32, field.height as i32);
    let dx = field.dx_m.max(1e-3);
    for z in 0..h {
        for x in 0..w {
            let j = (z * w + x) as usize;
            let d = field.depth_m[j];
            if d < 0.05 {
                continue;
            }
            let (qx, qz, v) = cell_flow(field, x as usize, z as usize);
            if v <= SCOUR_THRESHOLD_M_S * 0.5 {
                continue;
            }
            let low = IVec2::new(field.origin_x + x, field.origin_z + z);
            for n in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                let (nx, nz) = (x + n.x, z + n.y);
                if nx < 0 || nz < 0 || nx >= w || nz >= h {
                    continue;
                }
                let i = (nz * w + nx) as usize;
                let step = field.bed_m[i] - field.bed_m[j];
                if step <= BANK_MIN_STEP_M {
                    continue;
                }
                if structure_on(field, i) {
                    continue;
                }
                let into = ((qx * n.x as f32 + qz * n.y as f32) / (d * dx)).max(0.0);
                let drive = 0.5 * v + into;
                if drive <= SCOUR_THRESHOLD_M_S {
                    continue;
                }
                let high = low + n;
                let room = (BANK_MAX_CUT_M + delta.delta_at(high.x, high.y)).max(0.0);
                let m = ((drive - SCOUR_THRESHOLD_M_S) * BANK_RATE_M_PER_S * dt_s)
                    .min(step * 0.5)
                    .min(room)
                    .min(WASH_MAX_PER_TICK_M);
                if m > 1e-4 {
                    out.push((high, low, m));
                }
            }
            if out.len() >= WASH_MAX_CELLS {
                return out;
            }
        }
    }
    out
}

/// Sim seconds between wash passes. Transport is rate x dt, so batching keeps the same rate; per
/// step it was sub-millimetre dribbles, each one a ground edit every terrain reader reacted to.
/// Each pass is one combined ground edit (a breached dam's rubble fan put up to 2048 separate
/// transfers per pass into the terrain journal).
const WASH_PERIOD_S: f32 = 5.0;

/// Once per [`WASH_PERIOD_S`] of sim time, queue the wash moves to terrain (the sole height writer).
pub fn wash_debris_downstream_system(
    field: Res<SurfaceWaterField>,
    delta: Option<Res<GroundDeltaBook>>,
    clock: Res<crate::systems::sim_control::SimStepClock>,
    mut queue: ResMut<GroundDeformQueue>,
    mut banked_s: Local<f32>,
) {
    let Some(delta) = delta else {
        return;
    };
    if clock.due == 0 {
        return;
    }
    *banked_s += clock.step_secs() * clock.due as f32;
    if *banked_s < WASH_PERIOD_S {
        return;
    }
    let dt = std::mem::take(&mut *banked_s);
    // Net per-tile change of the whole pass (volume kept: every take lands one tile on).
    let mut net: std::collections::HashMap<IVec2, f32> = std::collections::HashMap::new();
    for (from, to, depth_m) in wash_moves(&field, &delta, dt).into_iter().chain(slump_moves(&field, &delta))
        .chain(bank_moves(&field, &delta, dt))
    {
        *net.entry(from).or_insert(0.0) -= depth_m;
        *net.entry(to).or_insert(0.0) += depth_m;
    }
    let mut cells: Vec<(IVec2, f32)> = net.into_iter().filter(|(_, d)| *d != 0.0).collect();
    if !cells.is_empty() {
        cells.sort_unstable_by_key(|(t, _)| (t.y, t.x));
        queue.push(GroundDeformOp::Loose { cells });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(n: usize) -> GroundDeltaBook {
        let side = (n as f32).sqrt() as u32;
        GroundDeltaBook { width: side, height: side, delta_m: vec![0.0; n], compacted_m: vec![0.0; n], revision: 0 }
    }

    /// FA-4: a flood cuts bare natural ground; a normal river and still water do not, and the
    /// cut stops at the scour floor.
    #[test]
    fn scour_cuts_natural_ground_under_fast_water_only() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, vec![100.0; 16], 0.0);
        let mut b = book(16);
        let i = f.idx(1, 1);
        f.depth_m[i] = 2.0;
        // 2 m deep, 16 m wide: 2.0 m/s (river) vs 8 m/s (flood).
        let dx = f.dx_m;
        let q = |v: f32| -v * 2.0 * dx;
        let set = |f: &mut SurfaceWaterField, q: f32| {
            f.qy_m3s[i] = q;
            f.qy_m3s[i - 4] = q;
        };
        let qr = q(2.0);
        set(&mut f, qr);
        assert!(wash_moves(&f, &b, 10.0).is_empty(), "a normal river leaves its bed");
        let qf = q(8.0);
        set(&mut f, qf);
        let m = wash_moves(&f, &b, 10.0);
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].0, m[0].1), (IVec2::new(1, 1), IVec2::new(1, 0)), "carried downstream");
        assert!(m[0].2 > 0.0);
        // At the scour floor nothing more goes.
        b.delta_m[4 + 1] = -SCOUR_MAX_DEPTH_M;
        assert!(wash_moves(&f, &b, 10.0).is_empty(), "rock under the scour floor");
    }

    /// FA-4: a bank standing high over a scoured, wet channel sheds into it; the same bank over
    /// an unscoured river (a natural gorge) stays.
    #[test]
    fn a_cut_bank_slumps_into_the_channel() {
        let mut bed = vec![100.0; 16];
        bed[4 + 1] = 90.0; // channel cell, 10 m under its bank at (2,1)
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, bed, 0.0);
        let i = f.idx(1, 1);
        f.depth_m[i] = 3.0;
        let mut b = book(16);
        assert!(slump_moves(&f, &b).is_empty(), "natural gorge wall holds");
        b.delta_m[4 + 1] = -2.0; // the flood cut the channel
        let m = slump_moves(&f, &b);
        assert!(m.iter().any(|(from, to, d)| *from == IVec2::new(2, 1) && *to == IVec2::new(1, 1) && *d > 0.0), "{m:?}");
        assert!(m.iter().all(|(_, _, d)| *d <= WASH_MAX_PER_TICK_M));
    }

    /// FA-4b: a flood thrown against a bank cuts it back into the channel; the same bank beside
    /// a normal river, or a dam / building cell, stays. The cut never takes the bank below the bed.
    #[test]
    fn fast_water_cuts_back_the_bank_it_runs_into() {
        let mut bed = vec![120.0; 16];
        bed[4 + 1] = 100.0; // channel cell (1,1); bank (2,1) stands 20 m over it
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, bed, 0.0);
        let i = f.idx(1, 1);
        f.depth_m[i] = 2.0;
        let b = book(16);
        let dx = f.dx_m;
        let set = |f: &mut SurfaceWaterField, v: f32| {
            f.qx_m3s[i] = v * 2.0 * dx;
            f.qx_m3s[i - 1] = v * 2.0 * dx;
        };
        set(&mut f, 2.0);
        assert!(bank_moves(&f, &b, 10.0).is_empty(), "a normal river leaves its banks");
        set(&mut f, 8.0);
        let m = bank_moves(&f, &b, 10.0);
        let hit = m.iter().find(|(from, to, _)| *from == IVec2::new(2, 1) && *to == IVec2::new(1, 1));
        let cut = hit.expect("the bank the flood runs into is cut").2;
        assert!(cut > 0.0 && cut <= WASH_MAX_PER_TICK_M, "{cut}");
        // The bank at its back (0,1) gets the flow along it only, less than the bank it hits.
        let behind = m.iter().find(|(from, _, _)| *from == IVec2::new(0, 1)).map_or(0.0, |x| x.2);
        assert!(behind < cut, "{behind} vs {cut}");
        // A dam cell is not a bank.
        let k = f.idx(2, 1);
        f.hydraulics.barrier_crest_m[k] = 125.0;
        assert!(bank_moves(&f, &b, 10.0).iter().all(|(from, _, _)| *from != IVec2::new(2, 1)));
    }

    /// FA-4: the ground under a dam barrier or a building is not washed, loose, filled or bare.
    #[test]
    fn wash_leaves_the_ground_under_structures() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, vec![100.0; 16], 0.0);
        let i = f.idx(1, 1);
        f.depth_m[i] = 2.0;
        let q = -8.0 * 2.0 * f.dx_m;
        f.qy_m3s[i] = q;
        f.qy_m3s[i - 4] = q;
        // Bare ground, loose cover, compacted fill.
        for (delta_m, compacted_m) in [(0.0, 0.0), (2.0, 0.0), (6.0, 6.0)] {
            let mut b = book(16);
            b.delta_m[i] = delta_m;
            b.compacted_m[i] = compacted_m;
            assert!(!wash_moves(&f, &b, 10.0).is_empty(), "open ground washes");
            f.hydraulics.barrier_crest_m[i] = 101.0;
            assert!(wash_moves(&f, &b, 10.0).is_empty(), "under a dam");
            f.hydraulics.barrier_crest_m[i] = 0.0;
            f.obstacle_top_m[i] = 106.0;
            assert!(wash_moves(&f, &b, 10.0).is_empty(), "under a building");
            f.obstacle_top_m[i] = 0.0;
        }
    }

    /// FA-4: a dam or building cell standing over a scoured channel does not slump into it.
    #[test]
    fn structures_do_not_slump_into_a_cut_channel() {
        let mut bed = vec![100.0; 16];
        bed[4 + 1] = 90.0;
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, bed, 0.0);
        let i = f.idx(1, 1);
        f.depth_m[i] = 3.0;
        let mut b = book(16);
        b.delta_m[i] = -2.0;
        let k = f.idx(2, 1);
        let sheds = |f: &SurfaceWaterField| slump_moves(f, &b).iter().any(|m| m.0 == IVec2::new(2, 1));
        assert!(sheds(&f));
        f.hydraulics.barrier_crest_m[k] = 105.0;
        assert!(!sheds(&f), "a dam holds");
        f.hydraulics.barrier_crest_m[k] = 0.0;
        f.obstacle_top_m[k] = 106.0;
        assert!(!sheds(&f), "a building holds");
    }

    /// A deep cell's flux arriving in a thin front cell is not a 50 m/s current.
    #[test]
    fn front_cell_speed_stays_physical() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, vec![100.0; 16], 0.0);
        let i = f.idx(1, 1);
        f.depth_m[i] = 0.3;
        f.qx_m3s[i] = 300.0;
        f.qx_m3s[i - 1] = 300.0;
        let v = cell_flow(&f, 1, 1).2;
        assert!(v <= CELL_FLOW_MAX_FROUDE * (9.81_f32 * 0.3).sqrt() + 1e-4, "{v}");
    }

    #[test]
    fn dw5_fast_water_moves_rubble_downstream_slow_water_leaves_it() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, vec![100.0; 16], 0.0);
        let mut book = GroundDeltaBook { width: 4, height: 4, delta_m: vec![0.0; 16], compacted_m: vec![0.0; 16], revision: 0 };
        book.delta_m[4 + 1] = 2.0; // rubble heap at (1,1)
        let i = f.idx(1, 1);
        f.depth_m[i] = 1.0;
        // Strong flow toward -z (downstream): north-face fluxes negative.
        f.qy_m3s[i] = -60.0;
        f.qy_m3s[i - 4] = -60.0;
        let moves = wash_moves(&f, &book, 10.0);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0, IVec2::new(1, 1));
        assert_eq!(moves[0].1, IVec2::new(1, 0), "carried downstream along the flow");
        assert!(moves[0].2 > 0.0 && moves[0].2 <= 0.5);
        f.qy_m3s[i] = -1.0;
        f.qy_m3s[i - 4] = -1.0;
        assert!(wash_moves(&f, &book, 10.0).is_empty(), "slow water deposits, never picks up");
    }

    /// Compacted fill (a graded embankment) holds against river flow that moves loose rubble,
    /// and only erodes, slower, under overtopping-speed water.
    #[test]
    fn compacted_fill_resists_flow_that_moves_loose_rubble() {
        let mut f = SurfaceWaterField::default();
        f.allocate(0, 0, 4, 4, vec![100.0; 16], 0.0);
        let mut book = GroundDeltaBook { width: 4, height: 4, delta_m: vec![0.0; 16], compacted_m: vec![0.0; 16], revision: 0 };
        let c = 4 + 1;
        book.delta_m[c] = 6.0;
        book.compacted_m[c] = 6.0; // embankment, no loose cover
        let i = f.idx(1, 1);
        f.depth_m[i] = 1.0;
        let set_v = |f: &mut SurfaceWaterField, v: f32| {
            let q = -v * 1.0 * f.dx_m;
            f.qy_m3s[i] = q;
            f.qy_m3s[i - 4] = q;
        };
        set_v(&mut f, 2.0);
        assert!(wash_moves(&f, &book, 10.0).is_empty(), "2 m/s: rubble would move, embankment holds");
        book.compacted_m[c] = 4.0; // 2 m of loose cover on top
        let loose = wash_moves(&f, &book, 10.0);
        assert_eq!(loose.len(), 1, "loose cover still washes");
        book.compacted_m[c] = 6.0;
        set_v(&mut f, 4.0);
        let core = wash_moves(&f, &book, 10.0);
        assert_eq!(core.len(), 1, "overtopping speed erodes the fill");
        let rubble_rate = (4.0 - WASH_THRESHOLD_M_S) * WASH_RATE_M_PER_S * 10.0;
        assert!(core[0].2 < 0.5 * rubble_rate, "and slower than loose material");
    }
}
