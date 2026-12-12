//! Water layer rasters + dam line (debug dump only; PLAN-FLOOD-AFTERMATH-v1 FA-5).
//!
//! Every [`WATER_LAYER_EVERY_DUMPS`] dump samples each layer of the water chain writes one
//! per-tile raster (`.npy`, f32, row = tile row) into `debug_runs/water_layers/t<tick>/`, so
//! `tools/sim_review/water_layers_chart.py` can show, tile by tile and over time, what the sim
//! holds, what the 3D view draws, what the GPU texture carries, what the minimap paints, and how
//! the ground was cut or filled. One system per domain, each writing its own files:
//!
//! - [`dump_water_layers_sim_system`] — water sim: depth, bed, barrier crest, obstacle top;
//! - [`dump_water_layers_ground_system`] — terrain: ground delta (cut < 0, fill > 0);
//! - [`dump_water_layers_view_system`] — presentation: 3D drawn depth, GPU texel depth, minimap;
//! - [`dump_dam_line_section`] — per dam tile: column integrity, the sim's barrier there, water
//!   on it and just upstream / downstream (dump section `dam_line` + `dam_line.json`).
//!
//! Dry cells are NaN in depth rasters. Reads only; never writes gameplay.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde_json::json;

use super::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::construction::DamBody;
use crate::strategic::SiteFootprint;
use crate::systems::water::{SurfaceWaterField, DEPTH_SCALE_M, WET_DEPTH_M};

/// Folder of the rasters (under the repo root, gitignored with the rest of `debug_runs`).
pub const WATER_LAYERS_DIR: &str = "debug_runs/water_layers";
/// Dump samples (30 ticks each) between raster snapshots: every 600 ticks.
pub const WATER_LAYER_EVERY_DUMPS: u64 = 20;

/// Snapshot folder for this dump sample, or `None` when no snapshot is due.
fn snapshot_dir(arm: &SimDumpArm) -> Option<PathBuf> {
    if !arm.due || (arm.tick / 30) % WATER_LAYER_EVERY_DUMPS != 0 {
        return None;
    }
    let dir = Path::new(WATER_LAYERS_DIR).join(format!("t{:07}", arm.tick));
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Write a row-major `h x w` f32 raster as a `.npy` file (NumPy format 1.0).
pub fn write_npy_f32(path: &Path, w: u32, h: u32, data: &[f32]) -> std::io::Result<()> {
    let dict = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({h}, {w}), }}");
    // Magic (6) + version (2) + header length (2) + header, padded with spaces to 64, ends '\n'.
    let unpadded = 10 + dict.len() + 1;
    let pad = (64 - unpadded % 64) % 64;
    let header = format!("{dict}{}\n", " ".repeat(pad));
    let mut out = Vec::with_capacity(10 + header.len() + data.len() * 4);
    out.extend_from_slice(b"\x93NUMPY\x01\x00");
    out.extend_from_slice(&(header.len() as u16).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    for v in data {
        out.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::File::create(path)?.write_all(&out)
}

fn put(dir: &Path, name: &str, w: u32, h: u32, data: &[f32]) {
    if data.len() == (w as usize) * (h as usize) {
        if let Err(e) = write_npy_f32(&dir.join(format!("{name}.npy")), w, h, data) {
            warn!("water layers: {name}: {e}");
        }
    }
}

/// Clear last run's rasters once at start, so a folder holds one run only.
pub fn clear_water_layers_dir_system() {
    let _ = std::fs::remove_dir_all(WATER_LAYERS_DIR);
}

/// Water sim layers. Wet = depth >= [`WET_DEPTH_M`] (the gameplay rule); drier cells are NaN.
pub fn dump_water_layers_sim_system(arm: Res<SimDumpArm>, field: Option<Res<SurfaceWaterField>>) {
    let Some(dir) = snapshot_dir(&arm) else { return };
    let Some(f) = field.filter(|f| f.wired && f.origin_x == 0 && f.origin_z == 0) else { return };
    let (w, h) = (f.width, f.height);
    let depth: Vec<f32> = f.depth_m.iter().map(|d| if *d >= WET_DEPTH_M { *d } else { f32::NAN }).collect();
    put(&dir, "sim_depth_m", w, h, &depth);
    put(&dir, "sim_bed_m", w, h, &f.bed_m);
    put(&dir, "sim_barrier_crest_m", w, h, &f.hydraulics.barrier_crest_m);
    put(&dir, "sim_obstacle_top_m", w, h, &f.obstacle_top_m);
    let mut speed = vec![f32::NAN; depth.len()];
    for z in 0..h as usize {
        for x in 0..w as usize {
            let i = z * w as usize + x;
            if !depth[i].is_nan() {
                speed[i] = crate::systems::water::sediment::cell_flow(&f, x, z).2;
            }
        }
    }
    put(&dir, "sim_speed_m_s", w, h, &speed);
}

/// Terrain layer: ground change since world gen (m; scour / slump cut < 0, rubble / fill > 0).
pub fn dump_water_layers_ground_system(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::terrain::ground_deform::GroundDeltaBook>>,
) {
    let Some(dir) = snapshot_dir(&arm) else { return };
    let Some(b) = book.filter(|b| !b.delta_m.is_empty()) else { return };
    put(&dir, "ground_delta_m", b.width, b.height, &b.delta_m);
    put(&dir, "ground_compacted_m", b.width, b.height, &b.compacted_m);
}

/// Presentation layers: what each view shows as water, in metres of depth.
/// - `view3d_depth_m`: the 3D field's drawn surface over its exact ground;
/// - `gpu_depth_m`: the GPU water texture the 3D sheet samples (sqrt-coded R, texel = step cells);
/// - `minimap_depth_m`: the minimap water texture (r = depth / 12 m, a = wet), at its own size.
pub fn dump_water_layers_view_system(
    arm: Res<SimDumpArm>,
    field: Option<Res<crate::render::pixel_world::PixelWorldTerrainField>>,
    gpu: Option<Res<crate::systems::water::SurfaceWaterGpuField>>,
    minimap: Option<Res<crate::render::minimap_compositor::MinimapWaterTexture>>,
    images: Res<Assets<Image>>,
) {
    let Some(dir) = snapshot_dir(&arm) else { return };
    if let Some(f) = field.filter(|f| f.is_ready() && f.water.len() == f.ground_exact.len()) {
        let upm = f.units_per_metre.max(1e-6);
        let d: Vec<f32> = f
            .water
            .iter()
            .zip(&f.ground_exact)
            .map(|(w, g)| if w.is_finite() { ((w - g) / upm).max(0.0) } else { f32::NAN })
            .collect();
        put(&dir, "view3d_depth_m", f.width, f.height, &d);
        let col: Vec<f32> = f.ground.iter().zip(&f.ground_exact).map(|(c, g)| (c - g) / upm).collect();
        put(&dir, "view3d_column_over_exact_m", f.width, f.height, &col);
    }
    if let Some(g) = gpu.filter(|g| g.wired) {
        if let Some(data) = images.get(&g.image).and_then(|i| i.data.as_deref()) {
            let wet_r = 0.054_f32; // shaders' WET_R
            let d: Vec<f32> = (0..(g.width * g.height) as usize)
                .map(|k| {
                    let r = data.get(k * 4).map_or(0.0, |r| f32::from(*r) / 255.0);
                    if r >= wet_r { r * r * DEPTH_SCALE_M } else { f32::NAN }
                })
                .collect();
            put(&dir, "gpu_depth_m", g.width, g.height, &d);
        }
    }
    if let Some(m) = minimap {
        if let Some(data) = images.get(&m.image).and_then(|i| i.data.as_deref()) {
            let n = (m.extent.x * m.extent.y) as usize;
            let d: Vec<f32> = (0..n)
                .map(|k| match (data.get(k * 4), data.get(k * 4 + 3)) {
                    (Some(r), Some(255)) => f32::from(*r) / 255.0 * 12.0,
                    _ => f32::NAN,
                })
                .collect();
            put(&dir, "minimap_depth_m", m.extent.x, m.extent.y, &d);
        }
    }
}

/// One dam tile as the sim sees it.
fn dam_tile_row(f: &SurfaceWaterField, t: IVec2, integrity: f32, up: IVec2, down: IVec2) -> serde_json::Value {
    let at = |p: IVec2| -> Option<usize> {
        let (x, z) = (p.x - f.origin_x, p.y - f.origin_z);
        (x >= 0 && z >= 0 && (x as u32) < f.width && (z as u32) < f.height).then(|| f.idx(x as u32, z as u32))
    };
    let surf = |p: IVec2| at(p).map(|i| f.bed_m[i] + f.depth_m[i]);
    let i = at(t);
    json!({
        "tile": [t.x, t.y],
        "integrity": integrity,
        "crest_fraction": crate::construction::dam_column_crest_fraction(integrity),
        "sim_crest_m": i.and_then(|i| f.hydraulics.barrier_crest_m.get(i).copied()),
        "sim_obstacle_top_m": i.and_then(|i| f.obstacle_top_m.get(i).copied()),
        "bed_m": i.map(|i| f.bed_m[i]),
        "depth_m": i.map(|i| f.depth_m[i]),
        "up_tile": [up.x, up.y],
        "up_surface_m": surf(up),
        "up_depth_m": at(up).map(|i| f.depth_m[i]),
        "down_tile": [down.x, down.y],
        "down_surface_m": surf(down),
        "down_depth_m": at(down).map(|i| f.depth_m[i]),
    })
}

/// Per dam: every footprint tile with the sim's barrier on it and the water across it.
pub fn dump_dam_line_section(
    arm: Res<SimDumpArm>,
    field: Option<Res<SurfaceWaterField>>,
    dams: Query<(Entity, &DamBody, &SiteFootprint)>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(f) = field.filter(|f| f.wired) else { return };
    let mut out = Vec::new();
    for (e, dam, fp) in &dams {
        if fp.tiles.is_empty() {
            continue;
        }
        let down = f.dam_downstream_of_tiles(&fp.tiles);
        let tiles: std::collections::HashSet<IVec2> = fp.tiles.iter().copied().collect();
        // First cell off the footprint each way along the downstream axis.
        let off = |t: IVec2, d: IVec2| {
            let mut p = t + d;
            while tiles.contains(&p) {
                p += d;
            }
            p
        };
        let rows: Vec<serde_json::Value> = fp
            .tiles
            .iter()
            .zip(dam.column_integrity.iter().copied().chain(std::iter::repeat(f32::NAN)))
            .map(|(t, i)| dam_tile_row(&f, *t, i, off(*t, -down), off(*t, down)))
            .collect();
        out.push(json!({
            "dam": e.to_bits(),
            "crest_m": dam.crest_m,
            "barrier_installed": dam.barrier_installed,
            "integrity_01": dam.integrity_01,
            "damage_stage": format!("{:?}", dam.damage_stage),
            "downstream": [down.x, down.y],
            "breach_flow_m3s": f.breach_flow_m3s,
            "tiles": rows,
        }));
    }
    let v = json!({ "tick": arm.tick, "dams": out });
    if let Some(dir) = snapshot_dir(&arm) {
        let _ = std::fs::write(dir.join("dam_line.json"), serde_json::to_vec(&v).unwrap_or_default());
    }
    dump.put_value("dam_line", v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npy_header_is_aligned_and_holds_the_shape() {
        let dir = std::env::temp_dir().join(format!("npy_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.npy");
        write_npy_f32(&p, 3, 2, &[1.0, 2.0, 3.0, 4.0, 5.0, f32::NAN]).unwrap();
        let b = std::fs::read(&p).unwrap();
        assert_eq!(&b[..8], b"\x93NUMPY\x01\x00");
        let hl = u16::from_le_bytes([b[8], b[9]]) as usize;
        assert_eq!((10 + hl) % 64, 0, "data starts 64-aligned");
        let header = std::str::from_utf8(&b[10..10 + hl]).unwrap();
        assert!(header.contains("'shape': (2, 3)") && header.ends_with('\n'));
        assert_eq!(b.len(), 10 + hl + 6 * 4);
        let v0 = f32::from_le_bytes(b[10 + hl..14 + hl].try_into().unwrap());
        assert_eq!(v0, 1.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
