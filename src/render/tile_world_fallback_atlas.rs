//! RPC-3-001 — landscape atlas stamp queue (split from `tile_world_fallback.rs`).
//!
//! PixelWorld LG-5 flat stamps only; voxel cover stays geometry.

use bevy::prelude::*;

use super::tile_world_fallback::{TileWorldFallbackRasterCtrl, TileWorldFallbackRasterDirty};

/// PixelWorld only — stamp real LG-5 landscape atlas tiles into the same RTT hole.
pub(crate) fn queue_pixel_world_landscape_atlas_stamps(
    mode: Option<Res<crate::gui::WorldPresentationMode>>,
    intent: Option<Res<crate::gui::PixelWorldLandscapeIntent>>,
    landscape: Option<Res<crate::systems::ecology::LandscapeAtlasRegistry>>,
    asset_server: Res<AssetServer>,
    mut atlas_cache: ResMut<crate::gui::map_tile_atlas_stamp::TileAtlasGpuCache>,
    mut raster_ctrl: ResMut<TileWorldFallbackRasterCtrl>,
    mut dirty: ResMut<TileWorldFallbackRasterDirty>,
    mut consume: Option<ResMut<crate::gui::PixelWorldLandscapeConsume>>,
    chunks: Query<(
        &crate::terrain::generation::Chunk,
        &crate::terrain::generation::ChunkCellMatrix,
        Option<&crate::systems::ecology::LandscapeProgramOnChunk>,
        Option<&crate::systems::ecology::VegetationField>,
        Option<&crate::systems::ecology::ActiveBurn>,
        Option<&crate::systems::ecology::SuccessionState>,
    )>,
    mut last_stamp_count: Local<usize>,
) {
    // Flat LG-5 chunk art only when the intent asks for it; the voxel view draws cover as geometry.
    let pixel = mode.as_ref().is_some_and(|m| m.is_pixel_world())
        && intent.as_deref().is_some_and(|i| i.flat_landscape_stamps);
    if !pixel {
        if !raster_ctrl.landscape_atlas_stamps.is_empty() {
            raster_ctrl.landscape_atlas_stamps.clear();
            dirty.bump();
            *last_stamp_count = 0;
        }
        if let Some(ref mut c) = consume {
            c.active_band = crate::gui::PixelWorldLandscapeBand::LandformRelief;
            c.stamped_chunk_count = 0;
            c.veg_modulated_stamp_count = 0;
        }
        return;
    }

    crate::gui::landscape_chunk_atlas_stamp::preload_landscape_atlas_gpu_cache(
        landscape.as_deref(),
        asset_server.as_ref(),
        atlas_cache.as_mut(),
    );

    let Some(registry) = landscape.as_deref() else {
        raster_ctrl.landscape_atlas_stamps.clear();
        return;
    };
    if registry.lg5_entry().is_none() {
        raster_ctrl.landscape_atlas_stamps.clear();
        return;
    }

    let stamps =
        crate::gui::landscape_chunk_atlas_stamp::build_pixel_world_landscape_tile_stamps(
            registry,
            chunks.iter().map(|(chunk, matrix, program, veg, burn, succ)| {
                (
                    chunk,
                    matrix,
                    program,
                    crate::gui::landscape_chunk_atlas_stamp::PixelWorldVegStampInputs {
                        veg,
                        burn,
                        succession: succ,
                    },
                )
            }),
        );
    let count = stamps.len();
    let veg_modulated = stamps
        .iter()
        .filter(|s| {
            s.variant_key.contains("burn")
                || s.variant_key.contains("scar")
                || s.variant_key.contains("regrowth")
        })
        .count();
    if count != *last_stamp_count {
        dirty.bump();
        raster_ctrl.chunk_grid.mark_all_dirty();
        *last_stamp_count = count;
    }
    raster_ctrl.landscape_atlas_stamps = stamps;

    if let Some(ref mut c) = consume {
        c.pixel_world_active = true;
        c.stamped_chunk_count = count;
        c.veg_modulated_stamp_count = veg_modulated;
        c.active_band = if count > 0 {
            crate::gui::PixelWorldLandscapeBand::LandscapeAtlasStamp
        } else {
            crate::gui::PixelWorldLandscapeBand::LandformRelief
        };
        c.primary_pack_id = Some(crate::systems::ecology::LG5_ATLAS_ID.to_string());
    }
}
