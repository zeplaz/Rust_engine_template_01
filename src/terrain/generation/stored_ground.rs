//! Ground of a ready-made map, kept on disk between launches.
//!
//! A fixed scene always asks for the same ground, and making it is nearly all of its start-up time.
//! The first launch makes the ground and writes it here; later launches read it back. A file is only
//! used while the map settings, the code that makes ground and a sample of fresh ground all match
//! what wrote it. Anything else makes the ground again.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use sha2::{Digest, Sha256};

use super::polygon_world_semantics::MacroStrategicKind;
use super::world_generator_enhanced::{
    sample_fields_at_world_tile, PrecomputedTiling, TileSpawnData, WorldGenParams, WorldNoiseKernels,
};
use crate::terrain::family::TerrainFamilyId;

const MAGIC: &[u8; 8] = b"GROUND01";
const HASH_LEN: usize = 32;
/// Height, moisture, temperature, family, region, kind.
const CELL_BYTES: usize = 4 + 4 + 4 + 2 + 4 + 1;
const SAMPLES_PER_SIDE: u32 = 12;

/// Code that decides the ground after the noise is sampled.
const GROUND_CODE: [&str; 7] = [
    include_str!("world_generator_enhanced.rs"),
    include_str!("glacial.rs"),
    include_str!("coast.rs"),
    include_str!("terrain_noise.rs"),
    include_str!("polygon_world_semantics.rs"),
    include_str!("../family.rs"),
    include_str!("../voronoi_enhanced.rs"),
];

fn stored_maps_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("debug_runs").join("premade_maps")
}

fn file_name(params: &WorldGenParams) -> String {
    let hash = Sha256::digest(format!("{params:?}").as_bytes());
    let id: String = hash.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("{}x{}_{id}.ground", params.width, params.height)
}

/// Identifies the settings, the code and what the code gives now.
fn ground_key(params: &WorldGenParams, kernels: &WorldNoiseKernels) -> [u8; HASH_LEN] {
    let mut h = Sha256::new();
    h.update(format!("{params:?}").as_bytes());
    for code in GROUND_CODE {
        h.update(code.as_bytes());
    }
    for j in 0..SAMPLES_PER_SIDE {
        for i in 0..SAMPLES_PER_SIDE {
            let x = (params.width * i / SAMPLES_PER_SIDE) as i32;
            let y = (params.height * j / SAMPLES_PER_SIDE) as i32;
            let (e, m, t) = sample_fields_at_world_tile(x, y, params, kernels, &params.noise_sampling);
            for v in [e, m, t] {
                h.update(v.to_le_bytes());
            }
        }
    }
    h.finalize().into()
}

fn encode(key: &[u8; HASH_LEN], ground: &PrecomputedTiling) -> Vec<u8> {
    let mut out = Vec::with_capacity(MAGIC.len() + HASH_LEN + ground.cells.len() * CELL_BYTES);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(key);
    for (cell, height) in ground.cells.iter().zip(&ground.height_grid) {
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&cell.moisture.to_le_bytes());
        out.extend_from_slice(&cell.temperature.to_le_bytes());
        out.extend_from_slice(&cell.terrain_family.0.to_le_bytes());
        out.extend_from_slice(&(cell.region_index as u32).to_le_bytes());
        out.push(cell.strategic_kind as u8);
    }
    out
}

/// `None` when the bytes are not this ground: another key, another size or an unknown kind.
fn decode(key: &[u8; HASH_LEN], tiles: usize, bytes: &[u8]) -> Option<PrecomputedTiling> {
    let cells_at = MAGIC.len() + HASH_LEN;
    if bytes.len() != cells_at + tiles * CELL_BYTES
        || &bytes[..MAGIC.len()] != MAGIC
        || &bytes[MAGIC.len()..cells_at] != key
    {
        return None;
    }
    let mut ground = PrecomputedTiling {
        height_grid: Vec::with_capacity(tiles),
        moisture_grid: Vec::with_capacity(tiles),
        cells: Vec::with_capacity(tiles),
        ice: None,
    };
    for c in bytes[cells_at..].chunks_exact(CELL_BYTES) {
        let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
        let moisture = f(4);
        ground.height_grid.push(f(0));
        ground.moisture_grid.push(moisture);
        ground.cells.push(TileSpawnData {
            moisture,
            temperature: f(8),
            terrain_family: TerrainFamilyId(u16::from_le_bytes([c[12], c[13]])),
            region_index: u32::from_le_bytes([c[14], c[15], c[16], c[17]]) as usize,
            strategic_kind: MacroStrategicKind::from_u8(c[18])?,
        });
    }
    Some(ground)
}

/// Written beside the target first, so a stopped launch cannot leave half a map.
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!("part{}", std::process::id()));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

/// The stored ground for these settings, or `make`'s, stored for the next launch.
pub(super) fn stored_or_made(
    params: &WorldGenParams,
    kernels: &WorldNoiseKernels,
    make: impl FnOnce() -> PrecomputedTiling,
) -> PrecomputedTiling {
    stored_or_made_in(&stored_maps_dir(), params, kernels, make)
}

fn stored_or_made_in(
    dir: &Path,
    params: &WorldGenParams,
    kernels: &WorldNoiseKernels,
    make: impl FnOnce() -> PrecomputedTiling,
) -> PrecomputedTiling {
    let path = dir.join(file_name(params));
    let key = ground_key(params, kernels);
    let tiles = params.width as usize * params.height as usize;
    if let Some(ground) = std::fs::read(&path).ok().and_then(|b| decode(&key, tiles, &b)) {
        info!(target: "world_gen", "ready-made map: ground loaded from disk");
        return ground;
    }
    let ground = make();
    // What the ice left behind feeds the rivers and is not stored.
    if ground.ice.is_none() {
        match write_file(&path, &encode(&key, &ground)) {
            Ok(()) => info!(target: "world_gen", "ready-made map: ground made and stored for the next launch"),
            Err(e) => warn!(target: "world_gen", "ready-made map: ground not stored: {e}"),
        }
    }
    ground
}

#[cfg(test)]
mod tests {
    use super::super::world_generator_enhanced::{build_world_noise_kernels, made_ground_for_tests};
    use super::*;

    fn small(seed: u64) -> WorldGenParams {
        WorldGenParams { width: 48, height: 40, seed, ..default() }
    }

    fn open(dir: &Path, p: &WorldGenParams, made: &mut u32) -> PrecomputedTiling {
        let kernels = build_world_noise_kernels(p, &p.noise_sampling);
        stored_or_made_in(dir, p, &kernels, || {
            *made += 1;
            made_ground_for_tests(p)
        })
    }

    #[test]
    fn a_map_is_made_once_and_reads_back_the_same() {
        let dir = std::env::temp_dir().join(format!("stored_ground_{}", std::process::id()));
        let mut made = 0;
        let first = open(&dir, &small(7), &mut made);
        let again = open(&dir, &small(7), &mut made);
        assert_eq!(made, 1);
        assert_eq!(first.height_grid, again.height_grid);
        assert_eq!(first.moisture_grid, again.moisture_grid);
        for (a, b) in first.cells.iter().zip(&again.cells) {
            assert_eq!(
                (a.moisture, a.temperature, a.terrain_family, a.region_index, a.strategic_kind),
                (b.moisture, b.temperature, b.terrain_family, b.region_index, b.strategic_kind)
            );
        }
        // Other settings are another map, and a damaged file is made again.
        open(&dir, &small(8), &mut made);
        assert_eq!(made, 2);
        let path = dir.join(file_name(&small(7)));
        std::fs::write(&path, b"half a map").unwrap();
        open(&dir, &small(7), &mut made);
        assert_eq!(made, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
