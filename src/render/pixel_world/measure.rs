//! DX-1 — PixelWorld draw / remesh counters for the sim dump (presentation only).
//!
//! Live counts come from [`publish_pixel_world_measure_system`]. Terrain and tree sync write their
//! own rebuild counters.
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
    /// CPU tree chunks rebuilt this frame, including builds that produce empty geometry.
    pub tree_rebuild_chunks_frame: u32,
    /// Wall ms spent generating CPU tree chunk geometry this frame (0 if none).
    pub tree_rebuild_ms_frame: f32,
    /// Wanted tree chunks still unbuilt after this frame's budget; `None` when the tree pass
    /// did not run this frame.
    pub tree_chunks_pending: Option<u32>,
    pub ground_chunks_live: u32,
    pub tree_chunks_live: u32,
    pub site_roots_live: u32,
    /// True when PixelWorld3D is the active presentation.
    pub pixel_world_active: bool,
    /// Drawn water vs the water sim: cells whose drawn depth differs from the sim's by more than
    /// [`WATER_VIEW_TOLERANCE_M`], and the worst of them `(tile, sim depth m, drawn depth m)`.
    pub water_view_mismatch: u32,
    pub water_view_worst: Vec<(IVec2, f32, f32)>,
    /// Cells whose drawn ground differs from the water sim's bed by more than the tolerance
    /// (water drawn from the wrong floor), and the worst `(tile, sim bed m, drawn ground m)`.
    pub water_bed_mismatch: u32,
    pub water_bed_worst: Vec<(IVec2, f32, f32)>,
    /// Texels of the GPU water texture (what the 3D sheet draws) whose depth differs from the
    /// sim's by more than the tolerance plus the 8-bit code error, and the worst of them.
    pub water_gpu_mismatch: u32,
    pub water_gpu_worst: Vec<(IVec2, f32, f32)>,
}

/// Depth difference (m) between the drawn water and the sim that counts as a mismatch.
pub const WATER_VIEW_TOLERANCE_M: f32 = 1.0;
/// Frames between drawn-vs-sim water scans (a full-map pass).
const WATER_VIEW_SCAN_FRAMES: u32 = 120;

/// Compare the drawn water depth of every cell with the sim's (dump attribution of "the minimap
/// is right but the 3D water is not"). Presentation measure only.
pub fn measure_water_view_system(
    field: Res<super::field::PixelWorldTerrainField>,
    surface: Option<Res<crate::systems::water::SurfaceWaterField>>,
    gpu: Option<Res<crate::systems::water::SurfaceWaterGpuField>>,
    images: Res<Assets<Image>>,
    mut frames: Local<u32>,
    mut book: ResMut<PixelWorldMeasure>,
) {
    *frames += 1;
    if *frames % WATER_VIEW_SCAN_FRAMES != 0 || !field.is_ready() {
        return;
    }
    let Some(surface) = surface.filter(|s| s.wired) else { return };
    let upm = field.units_per_metre.max(1e-6);
    let mut worst: Vec<(IVec2, f32, f32)> = Vec::new();
    let mut beds: Vec<(IVec2, f32, f32)> = Vec::new();
    let mut n = 0u32;
    for y in 0..field.height as i32 {
        for x in 0..field.width as i32 {
            let Some(i) = field.index(x, y) else { continue };
            let sim = surface.depth_at_world(x, y).unwrap_or(0.0);
            let w = field.water[i];
            // Over the exact ground (the drawn surface is exact + depth; columns are terraced).
            let g = field.ground_exact.get(i).copied().unwrap_or(field.ground[i]);
            let drawn = shown_depth_m(w, field.ground[i], g, sim, upm);
            if (sim - drawn).abs() > WATER_VIEW_TOLERANCE_M {
                n += 1;
                worst.push((IVec2::new(x, y), sim, drawn));
            }
            if sim > 0.0 {
                let fi = surface.idx(x as u32, y as u32);
                if let (Some(bed), Some(g)) = (surface.bed_m.get(fi), field.ground_exact.get(i)) {
                    let drawn_ground = g / upm;
                    if (bed - drawn_ground).abs() > WATER_VIEW_TOLERANCE_M {
                        beds.push((IVec2::new(x, y), *bed, drawn_ground));
                    }
                }
            }
        }
    }
    worst.sort_by(|a, b| (b.1 - b.2).abs().total_cmp(&(a.1 - a.2).abs()));
    worst.truncate(24);
    book.water_view_mismatch = n;
    book.water_view_worst = worst;
    let (gn, gworst) = gpu
        .as_deref()
        .filter(|g| g.wired && g.step > 0)
        .and_then(|g| images.get(&g.image).and_then(|img| img.data.as_deref()).map(|d| gpu_vs_sim(g, d, &surface)))
        .unwrap_or_default();
    book.water_gpu_mismatch = gn;
    book.water_gpu_worst = gworst;
        book.water_bed_mismatch = beds.len() as u32;
    beds.sort_by(|a, b| (b.1 - b.2).abs().total_cmp(&(a.1 - a.2).abs()));
    beds.truncate(24);
    book.water_bed_worst = beds;
}

impl PixelWorldMeasure {
    /// The voxel view has its ground built and the tree pass has run, with no chunk build
    /// outstanding. A view with no trees to draw counts as built.
    #[must_use]
    pub fn visible_world_built(&self) -> bool {
        self.pixel_world_active
            && self.ground_chunks_live > 0
            && self.remesh_pending == 0
            && self.tree_chunks_pending == Some(0)
    }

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

/// Depth (m) the sheet shows on a cell, for comparison with the simulated `sim_m`. Where the
/// terraced column stands over the true ground the sheet rides a film on the column
/// ([`super::field::drawn_water_surface`]); the terrace's rise is ground, not water. So a wet
/// cell reads its sim depth plus how far `water` is from where that depth is drawn.
fn shown_depth_m(water: f32, column: f32, exact: f32, sim_m: f32, upm: f32) -> f32 {
    if !water.is_finite() {
        return 0.0;
    }
    let shown = if sim_m >= crate::systems::water::WET_DEPTH_M {
        sim_m + (water - super::field::drawn_water_surface(column, exact, sim_m, upm)) / upm
    } else {
        (water - column.max(exact)) / upm
    };
    shown.max(0.0)
}

/// GPU texel depth (sqrt-encoded R) vs the sim depth of the cell each texel samples.
fn gpu_vs_sim(
    g: &crate::systems::water::SurfaceWaterGpuField,
    data: &[u8],
    surface: &crate::systems::water::SurfaceWaterField,
) -> (u32, Vec<(IVec2, f32, f32)>) {
    use crate::systems::water::DEPTH_SCALE_M;
    let code_err = DEPTH_SCALE_M / 255.0;
    let mut worst: Vec<(IVec2, f32, f32)> = Vec::new();
    let mut n = 0u32;
    for tz in 0..g.height {
        for tx in 0..g.width {
            let o = ((tz * g.width + tx) * 4) as usize;
            let Some(&r) = data.get(o) else { continue };
            let r01 = f32::from(r) / 255.0;
            let drawn = r01 * r01 * DEPTH_SCALE_M;
            let (x, z) = (tx * g.step, tz * g.step);
            if x >= surface.width || z >= surface.height {
                continue;
            }
            let sim = surface.depth_m.get(surface.idx(x, z)).copied().unwrap_or(0.0).min(DEPTH_SCALE_M);
            // sqrt code: error grows with depth (d(depth)/dr = 2 r scale).
            let tol = WATER_VIEW_TOLERANCE_M + 2.0 * r01 * code_err;
            if (sim - drawn).abs() > tol {
                n += 1;
                worst.push((IVec2::new(surface.origin_x + x as i32, surface.origin_z + z as i32), sim, drawn));
            }
        }
    }
    worst.sort_by(|a, b| (b.1 - b.2).abs().total_cmp(&(a.1 - a.2).abs()));
    worst.truncate(24);
    (n, worst)
}

#[cfg(test)]
mod ready_tests {
    use super::*;

    #[test]
    fn world_is_built_only_with_ground_a_tree_pass_and_nothing_pending() {
        let built = PixelWorldMeasure {
            pixel_world_active: true,
            ground_chunks_live: 4,
            tree_chunks_live: 4,
            tree_chunks_pending: Some(0),
            ..Default::default()
        };
        assert!(built.visible_world_built());
        // No trees on the map, or none drawn at this zoom.
        assert!(PixelWorldMeasure { tree_chunks_live: 0, ..built.clone() }.visible_world_built());
        assert!(!PixelWorldMeasure { tree_chunks_pending: None, ..built.clone() }.visible_world_built());
        assert!(!PixelWorldMeasure { tree_chunks_pending: Some(1), ..built.clone() }.visible_world_built());
        assert!(!PixelWorldMeasure { remesh_pending: 1, ..built }.visible_world_built());
    }
}

#[cfg(test)]
mod shown_depth_tests {
    use super::shown_depth_m;
    use crate::render::pixel_world::field::drawn_water_surface;

    /// FA-5: shallow water on a column the terrace rounded 3.2 m up is not 3.5 m deep.
    #[test]
    fn a_film_over_a_raised_column_reads_the_sim_depth() {
        let upm = 0.1;
        let (exact, column) = (10.0, 10.0 + 3.2 * upm);
        let w = drawn_water_surface(column, exact, 0.4, upm);
        assert!((shown_depth_m(w, column, exact, 0.4, upm) - 0.4).abs() < 1e-3);
    }

    /// A sheet left at an old, deeper level still reads as a mismatch, wet or dry.
    #[test]
    fn a_stale_sheet_still_reads_deep() {
        let upm = 0.1;
        let (exact, column) = (10.0, 10.0 + 3.2 * upm);
        let stale = drawn_water_surface(column, exact, 6.0, upm);
        assert!(shown_depth_m(stale, column, exact, 0.4, upm) - 0.4 > 2.0);
        assert!(shown_depth_m(stale, column, exact, 0.0, upm) > 2.0);
    }
}
