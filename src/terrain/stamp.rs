//! Terrain stamp API — scenario valley, map editor brush, and world-gen patches share one writer.
//!
//! ```text
//! producer ──TerrainStampRequest──▶ apply_terrain_stamp_requests_system
//!                                         │ writes dense / water grid / static depth / chunks
//!                                         ▼
//!                                   TerrainEdited ──▶ water rearm, raster dirty, hydration reset
//! ```

use bevy::prelude::*;

use crate::render::TileWorldFallbackRasterDirty;
use crate::systems::water::{SurfaceWaterField, SurfaceWaterSeedLatch, WorldStaticWaterDepth};
use crate::terrain::family::TerrainFamilyId;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};
use crate::terrain::generation::{
    DenseTerrainHydrationGate, WorldGenDenseTerrainCache, WorldGenParams,
};

/// Full-grid (or same-size) replacement of terrain truth fields.
#[derive(Clone, Debug)]
pub struct TerrainStampBuffers {
    pub width: u32,
    pub height: u32,
    pub elevation: Vec<f32>,
    pub moisture: Vec<f32>,
    pub family: Vec<TerrainFamilyId>,
    pub water_class: Vec<WaterClass>,
    /// Optional static water depth (metres). `None` leaves [`WorldStaticWaterDepth`] untouched.
    pub static_depth_m: Option<Vec<f32>>,
    /// When set, restores these channel beds after [`WorldGenDenseTerrainCache::apply_water_grid`]
    /// (DamFlood valley: river cells sit in a cut above the global water-line shelf).
    pub restore_channel_beds: Option<Vec<(u32, u32, f32)>>,
}

impl TerrainStampBuffers {
    #[must_use]
    pub fn cell_count(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    #[must_use]
    pub fn is_consistent(&self) -> bool {
        let n = self.cell_count();
        n > 0
            && self.elevation.len() == n
            && self.moisture.len() == n
            && self.family.len() == n
            && self.water_class.len() == n
            && self
                .static_depth_m
                .as_ref()
                .is_none_or(|d| d.len() == n)
    }
}

/// Scenario / editor / tools enqueue a stamp; construction does not own terrain.
#[derive(Message, Clone, Debug)]
pub struct TerrainStampRequest {
    pub buffers: TerrainStampBuffers,
    pub sync_chunks: bool,
    pub reset_hydration: bool,
    /// Call `dense.apply_water_grid` after writing look-class (world-gen bank soften).
    pub apply_water_grid: bool,
}

/// Emitted after a stamp lands — water, render, and hydration react; producers do not.
#[derive(Message, Clone, Debug)]
pub struct TerrainEdited {
    pub stamp: u64,
    pub width: u32,
    pub height: u32,
}

/// Apply one stamp into world truth surfaces. Returns the new water-grid stamp id.
pub fn apply_terrain_stamp(
    buffers: &TerrainStampBuffers,
    sync_chunks: bool,
    reset_hydration: bool,
    apply_water_grid: bool,
    params: &WorldGenParams,
    dense: &mut WorldGenDenseTerrainCache,
    grid: &mut WorldWaterGrid,
    static_depth: Option<&mut WorldStaticWaterDepth>,
    chunks: &mut Query<(&Chunk, &mut ChunkCellMatrix)>,
    gate: Option<&mut DenseTerrainHydrationGate>,
) -> Option<u64> {
    if !buffers.is_consistent() {
        warn!(target: "terrain::stamp", "rejected inconsistent TerrainStampBuffers");
        return None;
    }
    let w = buffers.width;
    let h = buffers.height;
    let n = buffers.cell_count();
    if dense.width != w || dense.height != h || dense.elevation.len() < n {
        warn!(
            target: "terrain::stamp",
            "dense cache size mismatch (dense {}x{} vs stamp {}x{})",
            dense.width, dense.height, w, h
        );
        return None;
    }
    if grid.width != w || grid.height != h || grid.classes.len() < n {
        warn!(target: "terrain::stamp", "water grid size mismatch");
        return None;
    }

    dense.elevation[..n].copy_from_slice(&buffers.elevation);
    dense.moisture[..n].copy_from_slice(&buffers.moisture);
    dense.family[..n].copy_from_slice(&buffers.family);
    grid.classes[..n].copy_from_slice(&buffers.water_class);
    grid.stamp = grid.stamp.wrapping_add(0x57A_70001);

    if let Some(depth) = buffers.static_depth_m.as_ref() {
        if let Some(st) = static_depth {
            if st.width != w || st.height != h || st.depth_m.len() < n {
                st.width = w;
                st.height = h;
                st.depth_m = vec![0.0; n];
            }
            st.depth_m[..n].copy_from_slice(depth);
            st.stamp = grid.stamp;
            st.width = w;
            st.height = h;
        }
    }

    if apply_water_grid {
        dense.apply_water_grid(params, grid);
        if let Some(restores) = buffers.restore_channel_beds.as_ref() {
            let range_m = params.elevation_range_m.max(1.0);
            for &(x, z, bed_m) in restores {
                if x >= w || z >= h {
                    continue;
                }
                let i = (z as usize) * (w as usize) + (x as usize);
                dense.elevation[i] = (bed_m / range_m).clamp(0.02, 0.98);
            }
        }
    }

    if sync_chunks {
        for (chunk, mut matrix) in chunks.iter_mut() {
            let sx = matrix.size.x;
            let sy = matrix.size.y;
            if sx == 0 || sy == 0 {
                continue;
            }
            if matrix.water.len() != matrix.elevation.len() {
                matrix.water = vec![WaterClass::Dry; matrix.elevation.len()];
            }
            for y in 0..sy {
                for x in 0..sx {
                    let wx = chunk.coord.x * sx as i32 + x as i32;
                    let wy = chunk.coord.y * sy as i32 + y as i32;
                    if wx < 0 || wy < 0 || wx as u32 >= w || wy as u32 >= h {
                        continue;
                    }
                    let src = (wy as usize) * (w as usize) + (wx as usize);
                    let dst = matrix.idx(x, y);
                    matrix.elevation[dst] = dense.elevation[src];
                    matrix.moisture[dst] = dense.moisture[src];
                    matrix.family[dst] = dense.family[src];
                    matrix.water[dst] = grid.classes[src];
                }
            }
        }
    }

    if reset_hydration {
        if let Some(g) = gate {
            g.reset();
        }
    }

    Some(grid.stamp)
}

pub fn apply_terrain_stamp_requests_system(
    mut requests: MessageReader<TerrainStampRequest>,
    mut edited: MessageWriter<TerrainEdited>,
    params: Res<WorldGenParams>,
    mut dense: Option<ResMut<WorldGenDenseTerrainCache>>,
    mut grid: Option<ResMut<WorldWaterGrid>>,
    mut static_depth: Option<ResMut<WorldStaticWaterDepth>>,
    mut chunks: Query<(&Chunk, &mut ChunkCellMatrix)>,
    mut gate: Option<ResMut<DenseTerrainHydrationGate>>,
) {
    let Some(dense) = dense.as_mut() else {
        return;
    };
    let Some(grid) = grid.as_mut() else {
        return;
    };
    for req in requests.read() {
        let stamp = apply_terrain_stamp(
            &req.buffers,
            req.sync_chunks,
            req.reset_hydration,
            req.apply_water_grid,
            params.as_ref(),
            dense,
            grid,
            static_depth.as_deref_mut(),
            &mut chunks,
            gate.as_deref_mut(),
        );
        if let Some(stamp) = stamp {
            edited.write(TerrainEdited {
                stamp,
                width: req.buffers.width,
                height: req.buffers.height,
            });
        }
    }
}

/// Default reaction: bump raster, clear water field + seed latch so water rebuilds from stamped DEM.
pub fn react_terrain_edited_rearm_water_system(
    mut edited: MessageReader<TerrainEdited>,
    mut raster_dirty: Option<ResMut<TileWorldFallbackRasterDirty>>,
    mut water_field: Option<ResMut<SurfaceWaterField>>,
    mut seed_latch: Option<ResMut<SurfaceWaterSeedLatch>>,
) {
    let mut any = false;
    for _ in edited.read() {
        any = true;
    }
    if !any {
        return;
    }
    if let Some(d) = raster_dirty.as_mut() {
        d.bump();
    }
    if let Some(field) = water_field.as_mut() {
        **field = SurfaceWaterField::default();
    }
    if let Some(sl) = seed_latch.as_mut() {
        sl.seeded = false;
    }
}

pub struct TerrainStampPlugin;

impl Plugin for TerrainStampPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<TerrainStampRequest>()
            .add_message::<TerrainEdited>()
            .add_systems(
                Update,
                (
                    apply_terrain_stamp_requests_system,
                    react_terrain_edited_rearm_water_system
                        .after(apply_terrain_stamp_requests_system),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID;

    #[test]
    fn consistent_buffers_roundtrip_size() {
        let n = 4usize;
        let b = TerrainStampBuffers {
            width: 2,
            height: 2,
            elevation: vec![0.5; n],
            moisture: vec![0.3; n],
            family: vec![DEFAULT_TERRAIN_FAMILY_ID; n],
            water_class: vec![WaterClass::Dry; n],
            static_depth_m: Some(vec![0.0; n]),
            restore_channel_beds: None,
        };
        assert!(b.is_consistent());
    }
}
