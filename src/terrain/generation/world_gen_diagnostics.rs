//! JSON debug dumps for world generation iteration (timings, height stats, biome counts, hydrology).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::Resource;
use serde::Serialize;

use super::glacial::GlacialHistory;
use super::hydrology::{river_sink_fraction, HydrologyParams, HydrologyResult};
use super::river_channels::lay_river_channels;
use super::water_class::{WaterClass, WorldWaterGrid};
use super::world_generator_enhanced::WorldGenParams;
use crate::dev::sim_run_dump_water_layers::write_npy_f32;

/// Latest run metadata for UI (path to JSON + one-line summary).
#[derive(Resource, Default)]
pub struct WorldGenLastDebugReport {
    pub path: Option<PathBuf>,
    pub summary_one_line: String,
}

#[derive(Serialize)]
pub struct WorldGenDebugReport {
    pub schema_version: u32,
    pub unix_time_secs: u64,
    pub phase: String,
    pub width: u32,
    pub height: u32,
    pub seed: u64,
    pub num_regions: u32,
    pub region_method: String,
    pub noise_scale: f32,
    pub noise_octaves: u32,
    pub height_noise_profile: String,
    pub island_mode: bool,
    pub island_falloff: f32,
    pub river_count: u32,
    pub lake_count: u32,
    pub meters_per_tile: f32,
    pub extent_km_w: f32,
    pub extent_km_h: f32,
    pub area_km2: f32,
    pub timings_ms: TimingsMs,
    pub height_field: HeightFieldStats,
    pub biomes: HashMap<String, u64>,
    pub hydrology: Option<HydroSummary>,
    /// Downsampled height (0–1), stride-based sample across full grid.
    pub height_sample: HeightSampleGrid,
    pub notes_for_iteration: &'static str,
}

#[derive(Serialize)]
pub struct TimingsMs {
    pub regions: f64,
    pub tiling: f64,
    pub hydrology_compute: f64,
    pub total_wall: f64,
}

#[derive(Serialize)]
pub struct HeightFieldStats {
    pub min: f32,
    pub max: f32,
    pub mean: f32,
    pub p10: f32,
    pub p90: f32,
}

#[derive(Serialize)]
pub struct HydroSummary {
    pub river_traces: usize,
    pub river_mask_cells: u64,
    pub lake_regions: usize,
    pub lake_mask_cells: u64,
    pub max_accumulation: f32,
}

#[derive(Serialize)]
pub struct HeightSampleGrid {
    pub stride: u32,
    pub width: u32,
    pub height: u32,
    /// Row-major: each row is one scanline in +x.
    pub values: Vec<Vec<f32>>,
}

pub struct WorldGenRunTiming {
    pub wall_start: Instant,
    pub regions_ms: f64,
    pub tiling_started: Instant,
    pub tiling_ms: f64,
    pub hydrology_compute_ms: f64,
}

impl WorldGenRunTiming {
    pub fn from_parts(wall_start: Instant, regions_ms: f64, tiling_started: Instant) -> Self {
        Self {
            wall_start,
            regions_ms,
            tiling_started,
            tiling_ms: 0.0,
            hydrology_compute_ms: 0.0,
        }
    }
}

const DEBUG_NOTES: &str = "Regions do not shape height (Voronoi is ECS grouping only). \
Blobby macro shapes → raise noise_scale, add domain_warp_strength / terrain_detail_mix, \
or switch height profile (e.g. Ridged). More biome variety → tune BiomeTuning bands or \
moisture/temperature sampling in Noise channels. Rivers → river_count > 0 and hydrology \
thresholds (HydrologyParams.river_acc_quantile) plus DEM variation; shallow river visuals \
use biome shallow_water_height_max.";

fn height_stats(grid: &[f32]) -> HeightFieldStats {
    if grid.is_empty() {
        return HeightFieldStats {
            min: 0.0,
            max: 0.0,
            mean: 0.0,
            p10: 0.0,
            p90: 0.0,
        };
    }
    let mut v = grid.to_vec();
    let n = v.len();
    let min = v.iter().copied().fold(f32::INFINITY, f32::min);
    let max = v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mean = v.iter().sum::<f32>() / n as f32;
    v.sort_by(|a, b| a.total_cmp(b));
    let p10 = v[((n as f32 * 0.1).floor() as usize).min(n.saturating_sub(1))];
    let p90 = v[((n as f32 * 0.9).floor() as usize).min(n.saturating_sub(1))];
    HeightFieldStats {
        min,
        max,
        mean,
        p10,
        p90,
    }
}

fn downsample_grid(grid: &[f32], w: u32, h: u32, out_w: u32, out_h: u32) -> HeightSampleGrid {
    if w == 0 || h == 0 {
        return HeightSampleGrid {
            stride: 0,
            width: 0,
            height: 0,
            values: vec![],
        };
    }
    let ow = out_w.max(1);
    let oh = out_h.max(1);
    let sx = w as f32 / ow as f32;
    let sy = h as f32 / oh as f32;
    let mut rows = Vec::with_capacity(oh as usize);
    for oy in 0..oh {
        let mut row = Vec::with_capacity(ow as usize);
        let y = ((oy as f32 + 0.5) * sy).floor() as u32;
        let y = y.min(h.saturating_sub(1));
        for ox in 0..ow {
            let x = ((ox as f32 + 0.5) * sx).floor() as u32;
            let x = x.min(w.saturating_sub(1));
            let i = (y * w + x) as usize;
            row.push(grid.get(i).copied().unwrap_or(0.0));
        }
        rows.push(row);
    }
    let stride_guess_x = w.div_ceil(ow);
    HeightSampleGrid {
        stride: stride_guess_x,
        width: ow,
        height: oh,
        values: rows,
    }
}

fn summarize_hydro(h: &HydrologyResult) -> HydroSummary {
    let river_mask_cells = h.river_mask.iter().filter(|x| **x).count() as u64;
    let lake_mask_cells = h.lake_mask.iter().filter(|x| **x).count() as u64;
    let max_accumulation = h
        .accumulation
        .iter()
        .copied()
        .fold(0.0_f32, |a, b| a.max(b));
    HydroSummary {
        river_traces: h.rivers.len(),
        river_mask_cells,
        lake_regions: h.lakes.len(),
        lake_mask_cells,
        max_accumulation,
    }
}

/// Inputs for [`write_world_gen_debug_report`] (helper — not a system).
pub struct WorldGenDebugReportArgs<'a> {
    pub phase: &'a str,
    pub seed: u64,
    pub num_regions: u32,
    pub region_method: &'a str,
    pub noise_scale: f32,
    pub noise_octaves: u32,
    pub height_noise_profile: &'a str,
    pub island_mode: bool,
    pub island_falloff: f32,
    pub river_count: u32,
    pub lake_count: u32,
    pub width: u32,
    pub height: u32,
    pub map_scale: &'a crate::terrain::WorldMapScale,
    pub timing: &'a WorldGenRunTiming,
    pub height_grid: &'a [f32],
    pub biome_counts: &'a HashMap<String, u64>,
    pub hydro: Option<&'a HydrologyResult>,
}

/// Writes `debug_runs/world_gen_<unix>_<phase>.json` under the crate root.
pub fn write_world_gen_debug_report(
    args: &WorldGenDebugReportArgs<'_>,
) -> std::io::Result<(PathBuf, WorldGenDebugReport)> {
    let unix_time_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let total_wall = args.timing.wall_start.elapsed().as_secs_f64() * 1000.0;

    let report = WorldGenDebugReport {
        schema_version: 1,
        unix_time_secs,
        phase: args.phase.to_string(),
        width: args.width,
        height: args.height,
        seed: args.seed,
        num_regions: args.num_regions,
        region_method: args.region_method.to_string(),
        noise_scale: args.noise_scale,
        noise_octaves: args.noise_octaves,
        height_noise_profile: args.height_noise_profile.to_string(),
        island_mode: args.island_mode,
        island_falloff: args.island_falloff,
        river_count: args.river_count,
        lake_count: args.lake_count,
        meters_per_tile: args.map_scale.meters_per_tile,
        extent_km_w: args.map_scale.extent_km(args.width),
        extent_km_h: args.map_scale.extent_km(args.height),
        area_km2: args.map_scale.area_km2(args.width, args.height),
        timings_ms: TimingsMs {
            regions: args.timing.regions_ms,
            tiling: args.timing.tiling_ms,
            hydrology_compute: args.timing.hydrology_compute_ms,
            total_wall,
        },
        height_field: height_stats(args.height_grid),
        biomes: args.biome_counts.clone(),
        hydrology: args.hydro.map(summarize_hydro),
        height_sample: downsample_grid(args.height_grid, args.width, args.height, 48, 48),
        notes_for_iteration: DEBUG_NOTES,
    };

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("debug_runs");
    std::fs::create_dir_all(&dir)?;
    let safe_phase: String = args
        .phase
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let name = format!("world_gen_{unix_time_secs}_{safe_phase}.json");
    let path = dir.join(name);
    let json = serde_json::to_string_pretty(&report)?;
    std::fs::write(&path, json)?;
    Ok((path, report))
}

/// Writes one `h × w` float raster per field and `meta.json` to
/// `debug_runs/world_tensors/seed<seed>_<width>_<ice|noice>/`. Fields a world does not have are left out.
pub fn write_world_tensors(
    params: &WorldGenParams,
    elevation: &[f32],
    ice: Option<&GlacialHistory>,
    hydro_params: &HydrologyParams,
    hydro: &HydrologyResult,
) -> std::io::Result<PathBuf> {
    let (w, h) = (params.width, params.height);
    let kind = if ice.is_some() { "ice" } else { "noice" };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("debug_runs/world_tensors")
        .join(format!("seed{}_{w}_{kind}", params.seed));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;

    let mask = |m: &[bool]| m.iter().map(|b| f32::from(u8::from(*b))).collect::<Vec<f32>>();
    let mut kept_lakes = vec![0.0f32; elevation.len()];
    for &(x, y) in hydro.lakes.iter().flat_map(|l| &l.cells) {
        kept_lakes[(y * w + x) as usize] = 1.0;
    }
    // The channels the game lays.
    let mut water = WorldWaterGrid::from_hydrology_on_terrain(
        hydro, w, h, 0, elevation, hydro_params.water_line,
    );
    let range = params.elevation_range_m;
    let _ = lay_river_channels(
        &mut water, hydro, elevation, range, hydro_params.water_line * range, params.river_wish(),
    );
    let channel: Vec<bool> = water.classes.iter().map(|c| *c == WaterClass::River).collect();
    let mut fields = vec![
        ("river_channel", mask(&channel)),
        ("elevation", elevation.to_vec()),
        ("log_discharge", hydro.accumulation.iter().map(|a| a.max(0.0).ln_1p()).collect()),
        ("river_mask", mask(&hydro.river_mask)),
        ("lake_mask", kept_lakes),
        ("standing_water", mask(&water.classes.iter().map(|c| c.is_standing()).collect::<Vec<_>>())),
    ];
    if let Some(ice) = ice {
        fields.extend([
            ("bedrock_hardness", ice.bedrock_hardness.clone()),
            ("glacial_erosion", ice.erosion_m.clone()),
            ("glacial_overdeepening", ice.overdeepening_m.clone()),
            ("till_thickness", ice.till_m.clone()),
            ("meltwater_flux", ice.meltwater_m.clone()),
            ("ice_max", ice.ice_max_m.clone()),
        ]);
    }
    for (name, data) in &fields {
        write_npy_f32(&dir.join(format!("{name}.npy")), w, h, data)?;
    }
    let meta = serde_json::json!({
        "schema_version": 1,
        "seed": params.seed,
        "width": w,
        "height": h,
        "meters_per_tile": params.map_scale.meters_per_tile,
        "elevation_range_m": params.elevation_range_m,
        "water_line": hydro_params.water_line,
        "lakes": hydro.lakes.len(),
        "river_sink_fraction":
            river_sink_fraction(hydro, w as usize, h as usize, hydro_params),
    });
    std::fs::write(dir.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;
    Ok(dir)
}

pub fn summary_line(path: &Path, report: &WorldGenDebugReport) -> String {
    format!(
        "{}×{} {} | total {:.0}ms (regions {:.0} | tiling {:.0} | hydro {:.0}) | {}",
        report.width,
        report.height,
        report.phase,
        report.timings_ms.total_wall,
        report.timings_ms.regions,
        report.timings_ms.tiling,
        report.timings_ms.hydrology_compute,
        path.display()
    )
}
