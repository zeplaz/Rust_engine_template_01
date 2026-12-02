//! DX-1 — PixelWorld draw / remesh counters for the sim dump (presentation only).
//!
//! Sole writer: [`publish_pixel_world_measure_system`] (+ remesh increments from terrain sync).
//! Dump reporters read; never writes sim.

use bevy::prelude::*;

use super::layers::{PixelWorldSiteLayer, PixelWorldTreeChunk};
use super::terrain::PixelWorldTerrainChunk;
use crate::gui::WorldPresentationMode;

/// Live PixelWorld presentation counters (DX-1). Reset remesh_frame each publish.
#[derive(Resource, Debug, Clone, Default)]
pub struct PixelWorldMeasure {
    /// Terrain chunks remeshed this frame (capped by `CHUNKS_PER_FRAME`).
    pub remesh_chunks_frame: u32,
    /// Cumulative terrain remeshes since enter.
    pub remesh_chunks_cum: u64,
    /// Pending terrain chunk rebuilds after this frame's drain.
    pub remesh_pending: u32,
    /// Wall ms spent in the last terrain remesh drain (0 if none).
    pub remesh_ms_frame: f32,
    pub ground_chunks_live: u32,
    pub tree_chunks_live: u32,
    pub site_roots_live: u32,
    /// True when PixelWorld3D is the active presentation.
    pub pixel_world_active: bool,
}

impl PixelWorldMeasure {
    /// Called from terrain sync when a chunk is rebuilt.
    pub fn note_remesh(&mut self, chunks: u32, ms: f32, pending_after: u32) {
        self.remesh_chunks_frame = chunks;
        self.remesh_chunks_cum = self.remesh_chunks_cum.saturating_add(chunks as u64);
        self.remesh_ms_frame = ms;
        self.remesh_pending = pending_after;
    }
}

/// Refresh live entity counts + active flag (narrow: presentation → measure book).
pub fn publish_pixel_world_measure_system(
    mode: Option<Res<WorldPresentationMode>>,
    ground: Query<(), With<PixelWorldTerrainChunk>>,
    trees: Query<(), With<PixelWorldTreeChunk>>,
    sites: Query<(), With<PixelWorldSiteLayer>>,
    mut book: ResMut<PixelWorldMeasure>,
) {
    book.pixel_world_active = mode.is_some_and(|m| m.is_pixel_world());
    book.ground_chunks_live = ground.iter().count() as u32;
    book.tree_chunks_live = trees.iter().count() as u32;
    book.site_roots_live = sites.iter().count() as u32;
    // remesh_* filled by terrain sync; clear frame counter when nothing remeshed this tick.
    if book.remesh_chunks_frame == 0 {
        book.remesh_ms_frame = 0.0;
    }
}
