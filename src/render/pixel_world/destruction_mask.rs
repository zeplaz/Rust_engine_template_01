//! DESTROY-T2 — presentation destruction mask (CPU book + GPU Image).
//!
//! Downstream of occupation / demolish / blast / dam collapse. Not save authority.
//! PixelWorld ground tints destroyed and damaged tiles from it; the ground keeps its height (craters
//! and heaps move it through the terrain field).

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};

use crate::render::TileWorldFallbackState;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// Intact column / tile.
pub const MASK_INTACT: u8 = 0;
/// Damaged but still drawn (future T2.1 / overlays).
pub const MASK_DAMAGED: u8 = 1;
/// Destroyed: the building column is not drawn, the ground under it shows rubble.
pub const MASK_DESTROYED: u8 = 2;

/// CPU presentation book — writers: demolish / blast / dam collapse mark DESTROYED;
/// site commit clears to INTACT (VD-0).
#[derive(Resource, Debug, Clone)]
pub struct DestructionMaskBook {
    pub width: u32,
    pub height: u32,
    /// Row-major `y * width + x`, values [`MASK_INTACT`] / [`MASK_DAMAGED`] / [`MASK_DESTROYED`].
    pub cells: Vec<u8>,
    pub revision: u64,
    /// Inclusive dirty bounds for GPU upload (empty when clean).
    pub dirty: Option<(UVec2, UVec2)>,
    /// DESTROY-T2b: terrain chunk coords `(cx, cy)` to rebuild ahead of the normal pending drain.
    pub remesh_priority: Vec<(u32, u32)>,
}

impl Default for DestructionMaskBook {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            cells: Vec::new(),
            revision: 0,
            dirty: None,
            remesh_priority: Vec::new(),
        }
    }
}

impl DestructionMaskBook {
    pub fn ensure_size(&mut self, w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.width == w && self.height == h && self.cells.len() == (w * h) as usize {
            return;
        }
        self.width = w;
        self.height = h;
        self.cells = vec![MASK_INTACT; (w * h) as usize];
        self.revision = self.revision.wrapping_add(1);
        self.dirty = Some((UVec2::ZERO, UVec2::new(w.saturating_sub(1), h.saturating_sub(1))));
    }

    #[inline]
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        Some(y as u32 as usize * self.width as usize + x as u32 as usize)
    }

    pub fn mark_tile(&mut self, x: i32, y: i32, state: u8) {
        let Some(i) = self.idx(x, y) else {
            return;
        };
        if self.cells[i] == state {
            return;
        }
        self.cells[i] = state;
        self.revision = self.revision.wrapping_add(1);
        let p = UVec2::new(x as u32, y as u32);
        self.dirty = Some(match self.dirty {
            None => (p, p),
            Some((lo, hi)) => (lo.min(p), hi.max(p)),
        });
        if state >= MASK_DESTROYED {
            // Match `terrain::TERRAIN_CHUNK` (64) — avoid sibling-mod path in this module.
            const CHUNK: u32 = 64;
            let cx = (x as u32) / CHUNK;
            let cy = (y as u32) / CHUNK;
            if !self.remesh_priority.contains(&(cx, cy)) {
                self.remesh_priority.push((cx, cy));
            }
        }
    }

    pub fn mark_destroyed_tiles(&mut self, tiles: impl IntoIterator<Item = IVec2>) {
        for t in tiles {
            self.mark_tile(t.x, t.y, MASK_DESTROYED);
        }
    }

    /// VD-0: site commit / rebuild restores columns — clear DESTROYED (and DAMAGED) to INTACT
    /// and queue a terrain remesh.
    pub fn clear_tiles(&mut self, tiles: impl IntoIterator<Item = IVec2>) {
        for t in tiles {
            let Some(i) = self.idx(t.x, t.y) else {
                continue;
            };
            let prev = self.cells[i];
            if prev == MASK_INTACT {
                continue;
            }
            self.cells[i] = MASK_INTACT;
            self.revision = self.revision.wrapping_add(1);
            let p = UVec2::new(t.x as u32, t.y as u32);
            self.dirty = Some(match self.dirty {
                None => (p, p),
                Some((lo, hi)) => (lo.min(p), hi.max(p)),
            });
            if prev >= MASK_DESTROYED {
                const CHUNK: u32 = 64;
                let cx = (t.x as u32) / CHUNK;
                let cy = (t.y as u32) / CHUNK;
                if !self.remesh_priority.contains(&(cx, cy)) {
                    self.remesh_priority.push((cx, cy));
                }
            }
        }
    }

    #[must_use]
    pub fn cell(&self, x: i32, y: i32) -> u8 {
        self.idx(x, y).map(|i| self.cells[i]).unwrap_or(MASK_INTACT)
    }

    /// Non-intact cells as sparse `(x, y, state)` rows, row-major order (save capture).
    #[must_use]
    pub fn sparse_non_intact(&self) -> Vec<(i32, i32, u8)> {
        if self.width == 0 {
            return Vec::new();
        }
        self.cells
            .iter()
            .enumerate()
            .filter(|(_, s)| **s != MASK_INTACT)
            .map(|(i, s)| ((i % self.width as usize) as i32, (i / self.width as usize) as i32, *s))
            .collect()
    }

    /// VD-2: replace the mask with a persisted sparse snapshot (save hydrate; this book's owner
    /// applies it). Cells absent from `rows` are cleared; destroyed rows queue terrain remesh.
    pub fn restore_sparse(&mut self, rows: &[(i32, i32, u8)]) {
        let keep: std::collections::HashSet<(i32, i32)> =
            rows.iter().map(|&(x, y, _)| (x, y)).collect();
        let stale: Vec<IVec2> = self
            .sparse_non_intact()
            .into_iter()
            .filter(|&(x, y, _)| !keep.contains(&(x, y)))
            .map(|(x, y, _)| IVec2::new(x, y))
            .collect();
        self.clear_tiles(stale);
        for &(x, y, state) in rows {
            self.mark_tile(x, y, state.min(MASK_DESTROYED));
        }
    }
}

/// Default per-frame byte budget for Tier 2+ presentation uploads (VD-7).
pub const PRESENTATION_TIER2_BYTES_BUDGET: u32 = 256 * 1024;

/// STAGE-RING — presentation upload tiers.
///
/// | Tier | Content | Gate |
/// |---|---|---|
/// | 0 | Destruction mask | always |
/// | 1 | On-frustum remesh priority (`CHUNKS_PER_FRAME`) | remesh drain |
/// | 2 | Scorch / ground scar / off-frustum | [`tier2_budget_exhausted`] |
/// | 3 | Bake / cold staging | deferred frames |
#[derive(Resource, Debug, Clone)]
pub struct PresentationUploadRing {
    /// When true, Tier 2+ field uploads may defer. Tier 0 ignores this.
    pub tier2_budget_exhausted: bool,
    pub tier0_mask_uploads: u64,
    /// Soft byte budget for Tier 2+ work this frame.
    pub bytes_budget: u32,
    /// Bytes attributed so far this frame (mask cells × 4 + scar cells).
    pub bytes_spent: u32,
    /// Cells written in the last Tier-0 dirty-rect upload.
    pub last_tier0_cells: u32,
}

impl Default for PresentationUploadRing {
    fn default() -> Self {
        Self {
            tier2_budget_exhausted: false,
            tier0_mask_uploads: 0,
            bytes_budget: PRESENTATION_TIER2_BYTES_BUDGET,
            bytes_spent: 0,
            last_tier0_cells: 0,
        }
    }
}

impl PresentationUploadRing {
    /// Charge bytes toward the Tier-2 soft budget (never blocks Tier 0).
    pub fn charge(&mut self, bytes: u32) {
        self.bytes_spent = self.bytes_spent.saturating_add(bytes);
        if self.bytes_spent >= self.bytes_budget {
            self.tier2_budget_exhausted = true;
        }
    }
}

/// Reset Tier-2 spend at the start of each presentation frame (VD-7).
pub fn begin_presentation_upload_frame(mut ring: ResMut<PresentationUploadRing>) {
    ring.bytes_spent = 0;
    ring.tier2_budget_exhausted = false;
    ring.last_tier0_cells = 0;
}

/// Inclusive dirty AABB cell count.
#[must_use]
#[cfg(test)]
pub fn dirty_rect_cell_count(dirty: (UVec2, UVec2)) -> u32 {
    let (lo, hi) = dirty;
    let w = hi.x.saturating_sub(lo.x).saturating_add(1);
    let h = hi.y.saturating_sub(lo.y).saturating_add(1);
    w.saturating_mul(h)
}

/// Fill RGBA8 mask pixels for an inclusive dirty AABB (CPU side of Tier-0 upload).
pub fn fill_mask_dirty_rect(data: &mut [u8], cells: &[u8], width: u32, dirty: (UVec2, UVec2)) -> u32 {
    let w = width as usize;
    if w == 0 || data.len() < w * 4 {
        return 0;
    }
    let (lo, hi) = dirty;
    let x0 = lo.x.min(width.saturating_sub(1)) as usize;
    let y0 = lo.y as usize;
    let x1 = hi.x.min(width.saturating_sub(1)) as usize;
    let y1 = hi.y as usize;
    let h = cells.len() / w.max(1);
    let mut written = 0u32;
    for y in y0..=y1.min(h.saturating_sub(1)) {
        for x in x0..=x1 {
            let s = cells[y * w + x];
            let i = (y * w + x) * 4;
            if i + 3 >= data.len() {
                return written;
            }
            data[i] = s;
            data[i + 1] = 0;
            data[i + 2] = 0;
            data[i + 3] = 255;
            written = written.saturating_add(1);
        }
    }
    written
}

/// GPU Image handle for the mask (sampled by [`super::ground_material::PixelWorldGroundMaterial`]).
#[derive(Resource, Debug, Clone)]
pub struct DestructionMaskGpu {
    pub image: Handle<Image>,
    pub width: u32,
    pub height: u32,
    pub uploaded_revision: u64,
}

impl Default for DestructionMaskGpu {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            width: 0,
            height: 0,
            uploaded_revision: 0,
        }
    }
}

fn make_mask_image(w: u32, h: u32) -> Image {
    let width = w.max(1);
    let height = h.max(1);
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    // R channel = state (0/1/2); RGBA8 for simple sampling in PBR materials.
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some("destruction_mask_t2"),
            size,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        ..default()
    };
    image.data = Some(vec![0u8; 4 * width as usize * height as usize]);
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    image
}

pub fn ensure_destruction_mask_size(
    mut book: ResMut<DestructionMaskBook>,
    mut gpu: ResMut<DestructionMaskGpu>,
    mut images: ResMut<Assets<Image>>,
    params: Res<WorldGenParams>,
    fallback: Option<Res<TileWorldFallbackState>>,
    field: Option<Res<super::PixelWorldTerrainField>>,
) {
    let fw = field.as_ref().map(|f| f.width).unwrap_or(0);
    let fh = field.as_ref().map(|f| f.height).unwrap_or(0);
    let bw = fallback.as_ref().map(|f| f.last_w).unwrap_or(0);
    let bh = fallback.as_ref().map(|f| f.last_h).unwrap_or(0);
    let w = fw.max(bw).max(params.width).max(1);
    let h = fh.max(bh).max(params.height).max(1);
    book.ensure_size(w, h);
    if gpu.image != Handle::default() && gpu.width == w && gpu.height == h {
        return;
    }
    gpu.image = images.add(make_mask_image(w, h));
    gpu.width = w;
    gpu.height = h;
    gpu.uploaded_revision = 0;
    book.dirty = Some((UVec2::ZERO, UVec2::new(w.saturating_sub(1), h.saturating_sub(1))));
}

pub fn upload_destruction_mask_gpu(
    mut book: ResMut<DestructionMaskBook>,
    mut gpu: ResMut<DestructionMaskGpu>,
    mut images: ResMut<Assets<Image>>,
    mut ring: ResMut<PresentationUploadRing>,
) {
    // STAGE-RING Tier 0: never gated by `tier2_budget_exhausted`.
    let _ = ring.tier2_budget_exhausted;
    let Some(dirty) = book.dirty else {
        return;
    };
    if book.width == 0 || book.height == 0 {
        return;
    }
    if gpu.image == Handle::default() {
        return;
    }
    let Some(mut img) = images.get_mut(&gpu.image) else {
        return;
    };
    let Some(data) = img.data.as_mut() else {
        return;
    };
    let w = book.width as usize;
    let h = book.height as usize;
    if data.len() < w * h * 4 {
        data.resize(w * h * 4, 0);
    }
    // VD-7: dirty-rect only — keep VS in sync without walking the whole map.
    let cells = fill_mask_dirty_rect(data, &book.cells, book.width, dirty);
    gpu.uploaded_revision = book.revision;
    book.dirty = None;
    ring.tier0_mask_uploads = ring.tier0_mask_uploads.saturating_add(1);
    ring.last_tier0_cells = cells;
    // Charge Tier-0 spend so Tier 2 knows the frame is already busy (never skips Tier 0).
    ring.charge(cells.saturating_mul(4));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destroy_t2_mark_destroyed_sets_cell_and_dirty() {
        let mut book = DestructionMaskBook::default();
        book.ensure_size(8, 8);
        book.mark_destroyed_tiles([IVec2::new(3, 4)]);
        assert_eq!(book.cell(3, 4), MASK_DESTROYED);
        assert_eq!(book.cell(0, 0), MASK_INTACT);
        assert!(book.dirty.is_some());
    }

    #[test]
    fn vd0_clear_tiles_restores_intact_and_queues_remesh() {
        let mut book = DestructionMaskBook::default();
        book.ensure_size(128, 128);
        book.mark_destroyed_tiles([IVec2::new(70, 10)]);
        book.remesh_priority.clear();
        book.clear_tiles([IVec2::new(70, 10)]);
        assert_eq!(book.cell(70, 10), MASK_INTACT);
        assert_eq!(book.remesh_priority, vec![(1, 0)]);
    }

    #[test]
    fn destroy_t2b_mark_queues_terrain_chunk_priority() {
        let mut book = DestructionMaskBook::default();
        book.ensure_size(128, 128);
        book.mark_destroyed_tiles([IVec2::new(70, 10)]);
        assert_eq!(book.remesh_priority, vec![(1, 0)]); // 70/64=1, 10/64=0
    }

    #[test]
    fn a_destroyed_tile_tints_the_ground_and_never_moves_its_merged_quads() {
        let src = include_str!("../../../assets/shaders/pixel_world/ground_mask.wesl");
        assert!(src.contains("mask >= MASK_DESTROYED"));
        assert!(!src.contains("floor(in.world_position"), "one colour per tile shows as squares");
        assert!(!src.contains("@vertex"), "one lowered corner tilts a strip up to 64 tiles long");
    }

    #[test]
    fn stage_ring_tier0_upload_ignores_budget_flag() {
        let src = include_str!("destruction_mask.rs");
        let prod = src.split_once("#[cfg(test)]").map_or(src, |(p, _)| p);
        assert!(
            prod.contains("tier2_budget_exhausted"),
            "STAGE-RING must name the Tier-2 gate"
        );
        assert!(
            prod.contains("Tier 0") || prod.contains("tier0_mask_uploads"),
            "STAGE-RING Tier 0 counter / comment required"
        );
        // Upload body must not early-return on the budget flag.
        let upload = prod
            .split("pub fn upload_destruction_mask_gpu")
            .nth(1)
            .unwrap_or("");
        assert!(
            !upload.contains("if ring.tier2_budget_exhausted"),
            "Tier 0 must not skip when Tier-2 budget is exhausted"
        );
    }

    #[test]
    fn vd7_dirty_rect_fill_only_touches_aabb() {
        let mut book = DestructionMaskBook::default();
        book.ensure_size(8, 8);
        book.dirty = None;
        book.mark_tile(2, 3, MASK_DAMAGED);
        book.mark_tile(3, 3, MASK_DESTROYED);
        let dirty = book.dirty.expect("dirty");
        assert_eq!(dirty_rect_cell_count(dirty), 2);
        let mut data = vec![9u8; 8 * 8 * 4];
        let n = fill_mask_dirty_rect(&mut data, &book.cells, 8, dirty);
        assert_eq!(n, 2);
        assert_eq!(data[(3 * 8 + 2) * 4], MASK_DAMAGED);
        assert_eq!(data[(3 * 8 + 3) * 4], MASK_DESTROYED);
        assert_eq!(data[0], 9, "outside dirty rect stays untouched");
    }

    #[test]
    fn vd7_charge_sets_tier2_exhausted() {
        let mut ring = PresentationUploadRing {
            bytes_budget: 100,
            ..Default::default()
        };
        ring.charge(50);
        assert!(!ring.tier2_budget_exhausted);
        ring.charge(50);
        assert!(ring.tier2_budget_exhausted);
    }
}
