//! Water lab **example scenario**: eight authored rivers on one map to test the surface-water
//! solver and barrier behaviour, not a sim domain (it owns no water truth).
//!
//! Each river lies in its own lane between high walls, so they never mix: straight, meandering,
//! S-bend, diagonal and L-shaped courses flowing N, S, E and W, narrow and wide, gentle and steep,
//! at different inflows. Some get an embankment across channel and floodplain partway down; some
//! of those are breached later. Barriers are ground (bed) edits and breaches go through the
//! same `apply_bed_delta` path crater / demolition damage uses, so the lab exercises the game's
//! own water-meets-terrain path.
//!
//! The layout is pure data ([`water_lab_layout`]); [`author_water_lab`] turns it into a bed, the
//! normal-depth starting river and the source cells. The headless recorder (tests) and the
//! in-game scene share it.

use bevy::prelude::*;

use crate::systems::water::{SurfaceWaterField, SurfaceWaterMode};

/// Lab map side (cells = gameplay tiles, 16 m): 4.1 km square.
pub const LAB_SIDE: u32 = 256;
/// Bed height (m) at every river's mouth (map edge); everything is above this.
const LAB_BASE_M: f32 = 100.0;
/// Floodplain width either side of the channel (cells) and its lip above the channel bed.
const FLOODPLAIN_CELLS: f32 = 7.0;
const BANK_M: f32 = 2.5;
/// Floodplain cross-slope away from the channel (m per cell).
const FLOODPLAIN_RISE_M: f32 = 0.15;
/// Lane walls above the channel bed (m): rivers never mix.
const WALL_M: f32 = 40.0;
/// Embankment thickness along the river (cells).
const BARRIER_CELLS: f32 = 3.0;

// Natural ground (deterministic value noise, so every run and the game see the same lab): the
// channel width wanders, banks rise and dip, the bed has pools and riffles, the floodplain has
// hollows and rises, and the valley edge is not a ruler line. Ideal prismatic channels hid what
// real ground does to a flood (uneven spill over the banks, backwaters, ponds left behind).
/// Channel half-width wander (fraction of the half-width).
const WIDTH_WANDER: f32 = 0.35;
/// Pool-riffle amplitude (m) and wavelength (in channel widths).
const POOL_RIFFLE_M: f32 = 0.3;
const POOL_RIFFLE_WIDTHS: f32 = 6.0;
/// Small-scale bed / ground roughness (m).
const BED_ROUGH_M: f32 = 0.12;
/// Bank-height variation (fraction of `BANK_M`) along each bank.
const BANK_WANDER: f32 = 0.45;
/// Floodplain hollows and rises (m) over ~10-cell features.
const FLOODPLAIN_RELIEF_M: f32 = 0.9;
/// Valley-edge wander (fraction of `FLOODPLAIN_CELLS`).
const VALLEY_WANDER: f32 = 0.35;

fn hash01(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (z as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Smooth value noise in [-1, 1] at `(x, z) / scale`.
fn vnoise(x: f32, z: f32, scale: f32, seed: u32) -> f32 {
    let (fx, fz) = (x / scale, z / scale);
    let (ix, iz) = (fx.floor() as i32, fz.floor() as i32);
    let (tx, tz) = (fx - ix as f32, fz - iz as f32);
    let (sx, sz) = (tx * tx * (3.0 - 2.0 * tx), tz * tz * (3.0 - 2.0 * tz));
    let a = hash01(ix, iz, seed) * (1.0 - sx) + hash01(ix + 1, iz, seed) * sx;
    let b = hash01(ix, iz + 1, seed) * (1.0 - sx) + hash01(ix + 1, iz + 1, seed) * sx;
    (a * (1.0 - sz) + b * sz) * 2.0 - 1.0
}

/// One embankment across a lab river: built at `place_s`, optionally breached at `breach_s`
/// (a notch `breach_half_cells` either side of the centre line, down to the original ground).
#[derive(Clone, Debug, PartialEq)]
pub struct LabBarrier {
    /// Position as a fraction of the river's course length from its source.
    pub at: f32,
    pub height_m: f32,
    pub place_s: f32,
    pub breach_s: Option<f32>,
    pub breach_half_cells: f32,
}

/// One lab river: a polyline course (cell coordinates, source first, mouth on the map edge).
#[derive(Clone, Debug, PartialEq)]
pub struct LabRiver {
    pub name: &'static str,
    pub course: Vec<Vec2>,
    /// Channel half-width (cells); the channel is `2 * half + 1` cells wide.
    pub half_width: f32,
    /// Bed fall along the course (m per cell).
    pub fall_m_per_cell: f32,
    pub inflow_m3s: f32,
    /// Lane rectangle (cells, inclusive min, exclusive max) the river owns.
    pub lane_min: UVec2,
    pub lane_max: UVec2,
    pub barrier: Option<LabBarrier>,
}

fn sine_course(from: Vec2, to: Vec2, amp: f32, wavelength: f32, steps: u32) -> Vec<Vec2> {
    let dir = (to - from).normalize();
    let normal = Vec2::new(-dir.y, dir.x);
    let len = from.distance(to);
    (0..=steps)
        .map(|k| {
            let t = k as f32 / steps as f32;
            let along = t * len;
            from + dir * along + normal * amp * (std::f32::consts::TAU * along / wavelength).sin()
        })
        .collect()
}

/// The eight lab rivers. Left half: four N/S lanes (32 cells). Right half: four E/W lanes
/// (64 cells). `z` grows north.
#[must_use]
pub fn water_lab_layout() -> Vec<LabRiver> {
    let s = LAB_SIDE as f32;
    let top = s - 1.0;
    let right = s - 1.0;
    vec![
        LabRiver {
            name: "straight_s_narrow",
            course: vec![Vec2::new(16.0, top - 4.0), Vec2::new(16.0, 0.0)],
            half_width: 1.0,
            fall_m_per_cell: 0.02,
            inflow_m3s: 40.0,
            lane_min: UVec2::new(0, 0),
            lane_max: UVec2::new(32, LAB_SIDE),
            barrier: None,
        },
        LabRiver {
            name: "straight_n_wide_fills",
            course: vec![Vec2::new(48.0, 4.0), Vec2::new(48.0, top)],
            half_width: 4.0,
            fall_m_per_cell: 0.01,
            inflow_m3s: 300.0,
            lane_min: UVec2::new(32, 0),
            lane_max: UVec2::new(64, LAB_SIDE),
            barrier: Some(LabBarrier { at: 0.5, height_m: 6.0, place_s: 1800.0, breach_s: None, breach_half_cells: 0.0 }),
        },
        LabRiver {
            name: "meander_s_breach",
            course: sine_course(Vec2::new(80.0, top - 4.0), Vec2::new(80.0, 0.0), 8.0, 96.0, 96),
            half_width: 2.0,
            fall_m_per_cell: 0.03,
            inflow_m3s: 120.0,
            lane_min: UVec2::new(64, 0),
            lane_max: UVec2::new(96, LAB_SIDE),
            barrier: Some(LabBarrier { at: 0.4, height_m: 5.0, place_s: 1800.0, breach_s: Some(7200.0), breach_half_cells: 3.0 }),
        },
        LabRiver {
            name: "steep_s_dambreak",
            course: vec![Vec2::new(112.0, top - 4.0), Vec2::new(112.0, 0.0)],
            half_width: 2.0,
            fall_m_per_cell: 0.08,
            inflow_m3s: 150.0,
            lane_min: UVec2::new(96, 0),
            lane_max: UVec2::new(128, LAB_SIDE),
            barrier: Some(LabBarrier { at: 0.6, height_m: 10.0, place_s: 1800.0, breach_s: Some(6000.0), breach_half_cells: 9.0 }),
        },
        LabRiver {
            name: "straight_e_notch",
            course: vec![Vec2::new(132.0, 224.0), Vec2::new(right, 224.0)],
            half_width: 3.0,
            fall_m_per_cell: 0.02,
            inflow_m3s: 250.0,
            lane_min: UVec2::new(128, 192),
            lane_max: UVec2::new(LAB_SIDE, LAB_SIDE),
            barrier: Some(LabBarrier { at: 0.5, height_m: 8.0, place_s: 1800.0, breach_s: Some(8400.0), breach_half_cells: 1.0 }),
        },
        LabRiver {
            name: "sbend_e",
            course: sine_course(Vec2::new(132.0, 160.0), Vec2::new(right, 160.0), 14.0, 124.0, 96),
            half_width: 2.0,
            fall_m_per_cell: 0.04,
            inflow_m3s: 80.0,
            lane_min: UVec2::new(128, 128),
            lane_max: UVec2::new(LAB_SIDE, 192),
            barrier: None,
        },
        LabRiver {
            name: "diagonal_se_overtop",
            course: vec![Vec2::new(134.0, 122.0), Vec2::new(right, 70.0)],
            half_width: 2.0,
            fall_m_per_cell: 0.02,
            inflow_m3s: 100.0,
            lane_min: UVec2::new(128, 64),
            lane_max: UVec2::new(LAB_SIDE, 128),
            barrier: Some(LabBarrier { at: 0.5, height_m: 3.0, place_s: 1800.0, breach_s: None, breach_half_cells: 0.0 }),
        },
        LabRiver {
            name: "west_then_south",
            course: vec![Vec2::new(248.0, 40.0), Vec2::new(180.0, 40.0), Vec2::new(180.0, 0.0)],
            half_width: 2.0,
            fall_m_per_cell: 0.03,
            inflow_m3s: 60.0,
            lane_min: UVec2::new(128, 0),
            lane_max: UVec2::new(LAB_SIDE, 64),
            barrier: None,
        },
    ]
}

/// Closest point on a polyline: (distance, arc length from the start, behind-the-source flag).
fn course_metrics(course: &[Vec2], p: Vec2) -> (f32, f32, bool) {
    let mut best = (f32::INFINITY, 0.0, false);
    let mut walked = 0.0;
    for (k, w) in course.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let len = ab.length().max(1e-6);
        let t_raw = (p - a).dot(ab) / (len * len);
        let t = t_raw.clamp(0.0, 1.0);
        let d = p.distance(a + ab * t);
        if d < best.0 {
            best = (d, walked + t * len, k == 0 && t_raw < 0.0);
        }
        walked += len;
    }
    best
}

/// Which side of the course `p` lies on: +1 left, -1 right (of the nearest segment's direction).
fn course_side(course: &[Vec2], p: Vec2) -> f32 {
    let mut best = (f32::INFINITY, 1.0);
    for w in course.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let d = p.distance(a + ab * t);
        if d < best.0 {
            best = (d, if ab.perp_dot(p - a) >= 0.0 { 1.0 } else { -1.0 });
        }
    }
    best.1
}

#[must_use]
pub fn course_length(course: &[Vec2]) -> f32 {
    course.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Uniform-flow (normal) depth of `q_m3s` in a `cells`-wide channel falling `fall_m_per_cell`
/// under the solver's Manning roughness — the depth a river fed this much settles to.
#[must_use]
pub fn normal_depth_m(q_m3s: f32, cells: f32, fall_m_per_cell: f32, dx_m: f32) -> f32 {
    let q_cell = q_m3s / cells.max(1.0);
    let slope = (fall_m_per_cell / dx_m).max(1e-6);
    let n = crate::systems::water::MANNING_CHANNEL;
    (q_cell * n / (dx_m * slope.sqrt())).powf(0.6)
}

/// What one cell is, for the bed and for analysis (`u8` codes in the recorded `cells` map).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LabCell {
    Wall = 0,
    Channel = 1,
    Floodplain = 2,
    Barrier = 3,
}

/// The authored lab: bed (before barriers), per-cell river index + role, source cells.
#[derive(Clone, Debug, Default)]
pub struct WaterLabAuthored {
    pub side: u32,
    pub bed_m: Vec<f32>,
    /// River index per cell (`u8::MAX` = none).
    pub river: Vec<u8>,
    pub role: Vec<u8>,
    /// Arc length from the source of the closest course point (cells).
    pub along: Vec<f32>,
    pub normal_depth_m: Vec<f32>,
    pub sources: Vec<(u32, f32)>,
}

/// Author the lab bed and river metadata from the layout.
#[must_use]
pub fn author_water_lab(rivers: &[LabRiver], dx_m: f32) -> WaterLabAuthored {
    let side = LAB_SIDE;
    let n = (side * side) as usize;
    let mut out = WaterLabAuthored {
        side,
        bed_m: vec![LAB_BASE_M + WALL_M + 50.0; n],
        river: vec![u8::MAX; n],
        role: vec![LabCell::Wall as u8; n],
        along: vec![0.0; n],
        normal_depth_m: vec![0.0; rivers.len()],
        sources: Vec::new(),
    };
    for (ri, r) in rivers.iter().enumerate() {
        let len = course_length(&r.course);
        let cells = 2.0 * r.half_width + 1.0;
        out.normal_depth_m[ri] = normal_depth_m(r.inflow_m3s, cells, r.fall_m_per_cell, dx_m);
        let q_cell = r.inflow_m3s / cells;
        let seed = 0x9e37_79b9_u32.wrapping_mul(ri as u32 + 1);
        let width_cells = 2.0 * r.half_width + 1.0;
        for z in r.lane_min.y..r.lane_max.y {
            for x in r.lane_min.x..r.lane_max.x {
                let i = (z * side + x) as usize;
                let (xf, zf) = (x as f32, z as f32);
                let (d, s, behind) = course_metrics(&r.course, Vec2::new(xf, zf));
                // Pools and riffles along the thalweg plus small roughness (the mouth stays at base).
                let riffle = POOL_RIFFLE_M
                    * (std::f32::consts::TAU * s / (POOL_RIFFLE_WIDTHS * width_cells)).sin()
                    * (1.0 - (s - len + 4.0).max(0.0) / 4.0).max(0.0);
                let rough = BED_ROUGH_M * vnoise(xf, zf, 2.5, seed ^ 0x51);
                let channel_bed = LAB_BASE_M + r.fall_m_per_cell * (len - s) + riffle + rough;
                out.river[i] = ri as u8;
                out.along[i] = s;
                // The channel wanders in width; source and mouth keep the nominal section.
                let ends = s < 3.0 || s > len - 3.0;
                let wander = if ends { 0.0 } else { WIDTH_WANDER * vnoise(s, 0.0, 9.0, seed ^ 0x77) };
                let ch = (r.half_width * (1.0 + wander)).max(0.6) + 0.5;
                // Each bank has its own height along the river; the plain its hollows and rises.
                let side_of = course_side(&r.course, Vec2::new(xf, zf));
                let bank = BANK_M * (1.0 + BANK_WANDER * vnoise(s, side_of, 7.0, seed ^ 0x33));
                let relief = FLOODPLAIN_RELIEF_M * (0.75 * vnoise(xf, zf, 10.0, seed ^ 0x11) + 0.25 * vnoise(xf, zf, 3.5, seed ^ 0x22));
                let valley = FLOODPLAIN_CELLS * (1.0 + VALLEY_WANDER * vnoise(s, side_of * 3.0, 12.0, seed ^ 0x44));
                // Lane edges are walls whatever the course does (rivers never share a cell edge).
                let edge = x == r.lane_min.x || z == r.lane_min.y || x + 1 == r.lane_max.x || z + 1 == r.lane_max.y;
                let on_edge_mouth = edge && d <= ch && s > len - 1.5;
                if behind || (edge && !on_edge_mouth) {
                    out.bed_m[i] = channel_bed + WALL_M;
                } else if d <= ch {
                    out.bed_m[i] = channel_bed;
                    out.role[i] = LabCell::Channel as u8;
                    if s < 0.75 {
                        out.sources.push((i as u32, 0.0));
                    }
                } else if d <= ch + valley {
                    // Relief fades in away from the bank so the bank top stays the spill level.
                    let fade = ((d - ch) / 3.0).min(1.0);
                    out.bed_m[i] = channel_bed - riffle + bank + FLOODPLAIN_RISE_M * (d - ch) + relief * fade;
                    out.role[i] = LabCell::Floodplain as u8;
                } else {
                    out.bed_m[i] = channel_bed + WALL_M;
                }
            }
        }
        // Share the inflow over this river's source cells.
        let mine: Vec<usize> = out
            .sources
            .iter()
            .enumerate()
            .filter(|(_, (c, q))| *q == 0.0 && out.river[*c as usize] == ri as u8)
            .map(|(k, _)| k)
            .collect();
        let each = r.inflow_m3s / mine.len().max(1) as f32;
        for k in mine {
            out.sources[k].1 = each;
        }
        let _ = q_cell;
    }
    out
}

/// A fresh field holding the lab: rivers at normal depth in their channels, sources set.
#[must_use]
pub fn water_lab_field(lab: &WaterLabAuthored, dx_m: f32) -> SurfaceWaterField {
    let mut f = SurfaceWaterField::default();
    f.allocate(0, 0, lab.side, lab.side, lab.bed_m.clone(), 0.0);
    f.mode = SurfaceWaterMode::VirtualPipes;
    debug_assert!((f.dx_m - dx_m).abs() < 1e-3);
    for i in 0..lab.bed_m.len() {
        if lab.role[i] == LabCell::Channel as u8 {
            let h = lab.normal_depth_m[lab.river[i] as usize];
            f.depth_m[i] = h;
            f.ref_depth_m[i] = h;
        }
    }
    f.set_river_sources(&lab.sources);
    f.recompute_mass();
    f
}

/// Cells an embankment covers: across channel and floodplain at `barrier.at` of the course.
#[must_use]
pub fn barrier_cells(lab: &WaterLabAuthored, rivers: &[LabRiver], ri: usize) -> Vec<usize> {
    let r = &rivers[ri];
    let Some(b) = r.barrier.as_ref() else { return Vec::new() };
    let s_b = b.at * course_length(&r.course);
    (0..lab.bed_m.len())
        .filter(|&i| {
            lab.river[i] == ri as u8
                && lab.role[i] != LabCell::Wall as u8
                && (lab.along[i] - s_b).abs() <= BARRIER_CELLS * 0.5
        })
        .collect()
}

/// Build the embankment: raise its cells to the crest through the game's ground-edit path. The
/// fill pushes the water it is laid into aside (`apply_bed_delta`), so no water leaves the books;
/// returns the volume (m³) that stood on the barrier cells before.
pub fn place_barrier(field: &mut SurfaceWaterField, lab: &WaterLabAuthored, rivers: &[LabRiver], ri: usize) -> f64 {
    let Some(b) = rivers[ri].barrier.as_ref() else { return 0.0 };
    let cells = barrier_cells(lab, rivers, ri);
    let crest = cells.iter().map(|&i| lab.bed_m[i]).fold(f32::NEG_INFINITY, f32::max) + b.height_m;
    let area = f64::from(field.dx_m * field.dx_m);
    let displaced = cells.iter().map(|&i| f64::from(field.depth_m[i]) * area).sum();
    for &i in &cells {
        let w = field.width;
        let (x, z) = (i as u32 % w, i as u32 / w);
        let up = crest - field.bed_m[i];
        field.apply_bed_delta(x as i32 + field.origin_x, z as i32 + field.origin_z, up);
    }
    field.recompute_mass();
    displaced
}

/// Breach the embankment: cut a notch back to the original ground around the centre line
/// through the game's ground-edit path (water kept, so a wet notch keeps its water).
pub fn breach_barrier(field: &mut SurfaceWaterField, lab: &WaterLabAuthored, rivers: &[LabRiver], ri: usize) -> usize {
    let r = &rivers[ri];
    let Some(b) = r.barrier.as_ref() else { return 0 };
    let mut cut = 0;
    for i in barrier_cells(lab, rivers, ri) {
        let w = field.width;
        let (x, z) = (i as u32 % w, i as u32 / w);
        let (d, _, _) = course_metrics(&r.course, Vec2::new(x as f32, z as f32));
        if d <= b.breach_half_cells + 0.5 {
            let down = lab.bed_m[i] - field.bed_m[i];
            field.apply_bed_delta(x as i32 + field.origin_x, z as i32 + field.origin_z, down);
            cut += 1;
        }
    }
    cut
}

mod scene;
pub use scene::{water_lab_active, WaterLabPlugin, WaterLabScene};

#[cfg(test)]
mod recorder;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as DX;

    #[test]
    fn every_river_has_sources_a_channel_to_the_edge_and_walls_between_lanes() {
        let rivers = water_lab_layout();
        let lab = author_water_lab(&rivers, DX);
        for (ri, r) in rivers.iter().enumerate() {
            let srcs: Vec<_> = lab.sources.iter().filter(|(c, _)| lab.river[*c as usize] == ri as u8).collect();
            assert!(!srcs.is_empty(), "{}: no sources", r.name);
            let q: f32 = srcs.iter().map(|(_, q)| q).sum();
            assert!((q - r.inflow_m3s).abs() < 1e-3, "{}: sources carry {q}", r.name);
            // The mouth reaches the map edge as channel.
            let mouth = r.course.last().unwrap().round();
            let i = (mouth.y.min(255.0) as u32 * LAB_SIDE + mouth.x.min(255.0) as u32) as usize;
            assert_eq!(lab.role[i], LabCell::Channel as u8, "{}: mouth not channel", r.name);
        }
        // Neighbouring cells in different rivers' lanes are separated by wall.
        let side = LAB_SIDE as usize;
        for z in 0..side {
            for x in 0..side - 1 {
                let (a, b) = (z * side + x, z * side + x + 1);
                if lab.river[a] != lab.river[b] {
                    assert!(lab.role[a] == 0 || lab.role[b] == 0, "lanes touch at ({x},{z})");
                }
            }
        }
    }

    #[test]
    fn a_barrier_spans_the_valley_and_a_breach_cuts_back_to_the_ground() {
        let rivers = water_lab_layout();
        let lab = author_water_lab(&rivers, DX);
        let mut f = water_lab_field(&lab, DX);
        let ri = rivers.iter().position(|r| r.name == "steep_s_dambreak").unwrap();
        let cells = barrier_cells(&lab, &rivers, ri);
        assert!(cells.iter().any(|&i| lab.role[i] == LabCell::Channel as u8));
        assert!(cells.iter().any(|&i| lab.role[i] == LabCell::Floodplain as u8));
        place_barrier(&mut f, &lab, &rivers, ri);
        assert!(cells.iter().all(|&i| f.bed_m[i] > lab.bed_m[i] + 1.0));
        let cut = breach_barrier(&mut f, &lab, &rivers, ri);
        assert!(cut > 0);
        assert!(cells.iter().any(|&i| (f.bed_m[i] - lab.bed_m[i]).abs() < 1e-3), "notch back to ground");
    }
}
