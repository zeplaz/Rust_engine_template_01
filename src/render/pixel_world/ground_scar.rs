//! VD-6 — ground scar field: crater / rubble tint from [`GroundDeltaBook`] (presentation only).
//!
//! Terrain owns height deltas. This module reads them and uploads a single-channel R8 image the
//! voxel ground shader samples for surface colour (crater soot vs rubble brown). Never writes
//! sim height or the destruction mask.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};

use super::destruction_mask::PresentationUploadRing;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::ground_deform::{GroundDeltaBook, GroundDeltaJournal};

/// |delta| (m) that fully saturates scar tint.
pub const GROUND_SCAR_FULL_M: f32 = 2.5;

/// Presentation GPU scar map (R = packed signed delta). Sole writer: [`sync_ground_scar_field`].
#[derive(Resource, Debug, Clone)]
pub struct GroundScarGpu {
    pub image: Handle<Image>,
    pub width: u32,
    pub height: u32,
    pub uploaded_revision: u64,
}

impl Default for GroundScarGpu {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            width: 0,
            height: 0,
            uploaded_revision: 0,
        }
    }
}

/// Pack signed delta_m into 0..=255 with 128 = flat (presentation only).
#[must_use]
pub fn pack_scar_u8(delta_m: f32) -> u8 {
    let t = (delta_m / GROUND_SCAR_FULL_M).clamp(-1.0, 1.0);
    ((t * 127.0) + 128.0).round().clamp(0.0, 255.0) as u8
}

/// Height change (m) at cell `i` that shows as a scar: craters, rubble and washed ground. Built cut
/// and fill (yard and road slopes) keeps the ground's own look.
#[must_use]
fn scar_m(book: &GroundDeltaBook, i: usize) -> f32 {
    book.delta_m[i] - book.compacted_m.get(i).copied().unwrap_or(0.0)
}

/// Inverse of [`pack_scar_u8`] for tests / CPU consumers.
#[must_use]
#[cfg(test)]
pub fn unpack_scar_m(v: u8) -> f32 {
    (v as f32 - 128.0) / 127.0 * GROUND_SCAR_FULL_M
}

fn make_scar_image(w: u32, h: u32) -> Image {
    let width = w.max(1);
    let height = h.max(1);
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let mut image = Image {
        texture_descriptor: TextureDescriptor {
            label: Some("ground_scar_vd6"),
            size,
            dimension: TextureDimension::D2,
            format: TextureFormat::R8Unorm,
            mip_level_count: 1,
            sample_count: 1,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        },
        ..default()
    };
    // Flat = 128/255 ≈ 0.5
    image.data = Some(vec![128u8; width as usize * height as usize]);
    image.asset_usage = RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD;
    image
}

/// Keep the scar image sized to the live world and filled from [`GroundDeltaBook`].
pub fn sync_ground_scar_field(
    book: Option<Res<GroundDeltaBook>>,
    journal: Option<Res<GroundDeltaJournal>>,
    params: Res<WorldGenParams>,
    field: Option<Res<super::PixelWorldTerrainField>>,
    ring: Option<ResMut<PresentationUploadRing>>,
    mut gpu: ResMut<GroundScarGpu>,
    mut images: ResMut<Assets<Image>>,
    mut cursor: Local<(u64, u64, u32, u32)>,
) {
    let w = field
        .as_ref()
        .map(|f| f.width)
        .unwrap_or(0)
        .max(params.width)
        .max(1);
    let h = field
        .as_ref()
        .map(|f| f.height)
        .unwrap_or(0)
        .max(params.height)
        .max(1);
    let needs_alloc = gpu.image == Handle::default() || gpu.width != w || gpu.height != h;
    if needs_alloc {
        gpu.image = images.add(make_scar_image(w, h));
        gpu.width = w;
        gpu.height = h;
        gpu.uploaded_revision = 0;
        *cursor = (0, 0, 0, 0);
    }
    let Some(book) = book else {
        return;
    };
    if book.width == 0 || book.height == 0 || book.delta_m.is_empty() {
        return;
    }
    let journal_changed = journal
        .as_ref()
        .is_some_and(|j| j.seq != cursor.0 || j.epoch != cursor.1);
    // The book can be smaller than the map (a preview): redraw when its size changes, not every frame.
    let resized = (book.width, book.height) != (cursor.2, cursor.3);
    if !journal_changed && !resized && gpu.uploaded_revision > 0 {
        return;
    }
    // VD-7 Tier 2: defer scar refreshes when the frame budget is already spent (first fill always runs).
    if gpu.uploaded_revision > 0
        && ring
            .as_ref()
            .is_some_and(|r| r.tier2_budget_exhausted)
    {
        return;
    }
    let Some(mut img) = images.get_mut(&gpu.image) else {
        return;
    };
    let Some(data) = img.data.as_mut() else {
        return;
    };
    let bw = book.width as usize;
    let bh = book.height as usize;
    let gw = gpu.width as usize;
    let gh = gpu.height as usize;
    if data.len() != gw * gh {
        return;
    }
    let mut written = 0u32;
    for y in 0..gh.min(bh) {
        for x in 0..gw.min(bw) {
            data[y * gw + x] = pack_scar_u8(scar_m(book.as_ref(), y * bw + x));
            written = written.saturating_add(1);
        }
    }
    let (seq, epoch) = journal.as_ref().map_or((0, 0), |j| (j.seq, j.epoch));
    *cursor = (seq, epoch, book.width, book.height);
    gpu.uploaded_revision = gpu.uploaded_revision.wrapping_add(1);
    if let Some(mut ring) = ring {
        ring.charge(written);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_levelled_yard_is_no_scar_but_a_crater_in_it_is() {
        let book = GroundDeltaBook {
            width: 3,
            height: 1,
            delta_m: vec![1.5, -1.0, -0.5],
            compacted_m: vec![1.5, -1.0, 1.5],
            ..Default::default()
        };
        assert_eq!([0, 1, 2].map(|i| scar_m(&book, i)), [0.0, 0.0, -2.0]);
        let unsized_fill = GroundDeltaBook { delta_m: vec![-1.0], ..Default::default() };
        assert_eq!(scar_m(&unsized_fill, 0), -1.0);
    }

    #[test]
    fn pack_round_trip_flat_and_extremes() {
        assert_eq!(pack_scar_u8(0.0), 128);
        assert!((unpack_scar_m(pack_scar_u8(2.5)) - 2.5).abs() < 0.05);
        assert!((unpack_scar_m(pack_scar_u8(-2.5)) + 2.5).abs() < 0.05);
        assert!(pack_scar_u8(1.0) > 128);
        assert!(pack_scar_u8(-1.0) < 128);
    }
}
