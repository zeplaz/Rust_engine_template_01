// Terrain generation systems
pub mod chunk;
pub mod chunk_worldgen_scheduler;
pub mod cell_matrix;
pub mod tile_chunk_map;
mod editor_chunk_tile_sync;
pub mod derived;
mod geo_plugin;
mod world_generator;
mod bevy_terrain_gen;
pub mod passes;
pub mod glacial;
pub mod river_channels;
mod river_network;
mod river_links;
mod stored_ground;
mod coast;
pub mod edited_ground;
pub mod world_chunks;
pub mod hydrology;
pub mod water_class;
pub mod terrain_noise;
pub mod tuning_io;
pub mod polygon_world_semantics;
pub mod world_generator_enhanced;
mod world_gen_dense_cache;
pub mod world_gen_diagnostics;
mod world_generation_plugin;

pub use passes::{materialize, MaterializedChunkData};

// Public exports
pub use cell_matrix::ChunkCellMatrix;
pub use water_class::{classify_world_water, WaterClass, WorldWaterGrid};
pub use chunk_worldgen_scheduler::{
    dispatch_chunk_jobs, generate_chunk_cpu_height_moisture_temp, queue_mission_hint_jobs, queue_visible_chunks,
    ChunkGenCameraWindow, ChunkGenConfig, ChunkGenJob, ChunkGenMissionChunkHints, ChunkGenQueue, ChunkGenReason,
    ChunkTexturePatchQueue, ChunkWorldgenSchedulerPlugin, GpuChunkGenPipeline,
};
pub use tile_chunk_map::{
    brush_tile_inclusive_bounds, tile_rect_to_chunk_coords, tile_to_chunk_coord,
};
pub use editor_chunk_tile_sync::sync_tile_markers_into_affected_chunk_matrices;
pub use derived::{
    cell_canopy_scale, cell_canopy_scale_climate, cell_canopy_scales, compute_profile_curvature, compute_slope_grade,
    concealment_from_landform, drainage_accumulation, drainage_with_neighbor_inflow,
    erosion_from_slope_drainage,
    fill_landform_layers, flood_basin_ids,
    landform_means, stitch_all_chunk_slope_grades, stitch_chunk_landform,
    stitch_chunk_profile_curvature, stitch_chunk_slope_grades, support_from_slope,
    ChunkDerivedMetrics,
};
pub use chunk::{chunk_cell_world_center, chunk_world_center, chunk_world_origin, Chunk};
pub use geo_plugin::*;
pub use world_generator::*;
pub use bevy_terrain_gen::*;
pub use world_gen_diagnostics::WorldGenLastDebugReport;
pub use world_gen_dense_cache::{
    chunk_dense_elevation_gap,
    hydrate_chunk_matrices_from_dense_terrain, DenseTerrainHydrationGate, WorldGenDenseTerrainCache,
};
pub use world_generator_enhanced::*;
pub use world_generation_plugin::*;