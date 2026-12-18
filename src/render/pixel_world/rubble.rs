//! Voxel-view rubble: broken concrete and rock chunks scattered over every heap of loose material
//! the terrain holds (collapsed buildings, a breached dam's spill, crater rims). The heap itself
//! is a ground delta drawn as a smooth tinted mound; without chunks on it a dam's remains read as a
//! strange flat zone, not wreckage. Presentation only: reads [`GroundDeltaBook`], writes nothing.

use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, pixel_world_on, LayerAssets};
use crate::gui::WorldPresentationMode;
use crate::terrain::ground_deform::GroundDeltaBook;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Loose material (m) on a tile before chunks show on it.
pub const RUBBLE_MIN_LOOSE_M: f32 = 0.75;
/// Most chunks on one tile.
const RUBBLE_MAX_CHUNKS: u32 = 6;

/// Chunk colours: concrete, darker concrete, stone, earth-stained block (top, side).
pub(crate) const LOOKS: [([f32; 4], [f32; 4]); 4] = [
    ([0.62, 0.61, 0.58, 1.0], [0.48, 0.47, 0.45, 1.0]),
    ([0.50, 0.49, 0.47, 1.0], [0.38, 0.37, 0.36, 1.0]),
    ([0.55, 0.50, 0.44, 1.0], [0.42, 0.38, 0.33, 1.0]),
    ([0.45, 0.40, 0.34, 1.0], [0.34, 0.30, 0.26, 1.0]),
];

/// One chunk: centre (tile units), half size (tiles), height (m), look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Chunk {
    pub at: Vec2,
    pub half: Vec2,
    pub height_m: f32,
    pub look: usize,
}

fn unit(h: u64, k: u32) -> f32 {
    (mix64(h ^ u64::from(k).wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as f32 / (1u64 << 24) as f32
}

/// The chunks on tile `t` holding `loose_m` of loose material: more and bigger the deeper the heap,
/// placed and sized from the tile alone (same every rebuild).
#[must_use]
pub(crate) fn tile_chunks(t: IVec2, loose_m: f32) -> Vec<Chunk> {
    if loose_m < RUBBLE_MIN_LOOSE_M {
        return Vec::new();
    }
    let h = mix64((t.x as u64) << 32 ^ t.y as u64 ^ 0x5EED_0B1E);
    let n = ((loose_m * 1.5).round() as u32).clamp(2, RUBBLE_MAX_CHUNKS);
    (0..n)
        .map(|k| {
            let size_m = 1.5 + 3.0 * unit(h, 3 * k) * (loose_m / 3.0).min(1.0) + 0.5;
            let aspect = 0.6 + 0.8 * unit(h, 3 * k + 1);
            let half = Vec2::new(size_m, size_m * aspect) * 0.5 / TILE_METRES_GAMEPLAY;
            let at = t.as_vec2() + Vec2::new(0.15 + 0.7 * unit(h, 3 * k + 2), 0.15 + 0.7 * unit(h, 3 * k + 7));
            Chunk { at, half, height_m: (0.6 + 1.6 * unit(h, 3 * k + 5)).min(loose_m + 0.5), look: (mix64(h ^ u64::from(k)) % 4) as usize }
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct RubbleLayerState {
    revision: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

#[derive(Component)]
pub struct PixelWorldRubbleLayer;

/// Rebuild the chunk mesh when the ground deltas or the drawn ground change.
pub(crate) fn sync_pixel_world_rubble(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    book: Option<Res<GroundDeltaBook>>,
    mut assets: LayerAssets,
    mut state: Local<RubbleLayerState>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.revision = None;
        return;
    }
    let Some(book) = book else { return };
    let revision = mix64(book.revision ^ field.ground_revision << 20);
    if state.revision == Some(revision) {
        return;
    }
    state.revision = Some(revision);
    let upm = field.units_per_metre.max(1e-4);
    let mut buf = super::terrain::MeshBuf::default();
    for y in 0..book.height as i32 {
        for x in 0..book.width as i32 {
            let loose = book.loose_at(x, y);
            if loose < RUBBLE_MIN_LOOSE_M {
                continue;
            }
            let Some(i) = field.index(x, y) else { continue };
            // On the ground (under any flood): wreckage sits on the bed, not on the water.
            let base = field.ground[i];
            for c in tile_chunks(IVec2::new(x, y), loose) {
                let (top, side) = LOOKS[c.look];
                let p3 = |p: Vec2, h: f32| Vec3::new(p.x, h, -p.y);
                let (a, b) = (p3(c.at - c.half, base - 0.2 * upm), p3(c.at + c.half, base + c.height_m * upm));
                buf.open_box(a.min(b), a.max(b), top, side);
            }
        }
    }
    let material = state
        .material
        .get_or_insert_with(|| assets.materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, ..default() }))
        .clone();
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(&mut assets.meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), MeshMaterial3d(material), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((PixelWorldRubbleLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rubble_heap_gets_chunks_a_thin_spill_does_not() {
        assert!(tile_chunks(IVec2::new(4, 9), 0.3).is_empty(), "a thin spill is ground, not wreckage");
        let small = tile_chunks(IVec2::new(4, 9), 1.0);
        let big = tile_chunks(IVec2::new(4, 9), 6.0);
        assert!(small.len() >= 2 && big.len() > small.len(), "{} {}", small.len(), big.len());
        for c in &big {
            assert!(c.at.cmpge(Vec2::new(4.0, 9.0)).all() && c.at.cmple(Vec2::new(5.0, 10.0)).all(), "on its tile: {c:?}");
        }
        assert_eq!(big, tile_chunks(IVec2::new(4, 9), 6.0), "same every rebuild");
    }

    #[test]
    fn a_growing_heap_keeps_chunk_positions_and_caps_density() {
        let tile = IVec2::new(4, 9);
        let shallow = tile_chunks(tile, RUBBLE_MIN_LOOSE_M);
        let deep = tile_chunks(tile, 6.0);
        let very_deep = tile_chunks(tile, 100.0);

        assert_eq!(shallow.len(), 2);
        assert_eq!(deep.len(), RUBBLE_MAX_CHUNKS as usize);
        assert_eq!(very_deep, deep);
        for (before, after) in shallow.iter().zip(&deep) {
            assert_eq!(before.at, after.at);
            assert_eq!(before.look, after.look);
        }
    }
}
