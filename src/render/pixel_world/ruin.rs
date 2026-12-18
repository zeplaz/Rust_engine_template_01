//! Voxel-view ruins (RUIN-1): a destroyed building's footprint drawn as a rubble pile, a low slab
//! of broken material per tile with chunks on it. The pile shrinks as the ruin is cleared and is
//! gone when the ruin entity is. Presentation only: reads `Ruin` components when the
//! [`RuinBook`] revision moves, writes nothing back.

use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, pixel_world_on, LayerAssets};
use super::rubble::{tile_chunks, LOOKS, RUBBLE_MIN_LOOSE_M};
use crate::construction::destruction::SiteMaterial;
use crate::construction::ruin::{Ruin, RuinBook};
use crate::gui::WorldPresentationMode;

/// Slab height as a share of the pile height (the chunks stand on it).
const SLAB_SHARE: f32 = 0.45;
/// Lowest pile (m) a ruin with any rubble left still shows.
const MIN_PILE_M: f32 = 0.6;

/// Slab colour (top, side) of a ruin of `material`.
fn slab_look(material: SiteMaterial) -> ([f32; 4], [f32; 4]) {
    let [r, g, b] = material.dust_rgb();
    let lift = |k: f32| [(r * k).min(1.0), (g * k).min(1.0), (b * k).min(1.0), 1.0];
    (lift(1.45), lift(1.1))
}

/// Pile height (m) of a ruin with `left_fraction` of its rubble on it (0 when empty).
#[must_use]
pub(crate) fn ruin_pile_m(pile_height_m: f32, left_fraction: f32) -> f32 {
    if left_fraction <= 0.0 {
        return 0.0;
    }
    (pile_height_m * left_fraction.sqrt()).max(MIN_PILE_M)
}

#[derive(Default)]
pub(crate) struct RuinLayerState {
    revision: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

#[derive(Component)]
pub struct PixelWorldRuinLayer;

/// Rebuild the ruin mesh when a ruin appears, shrinks or goes, or the drawn ground changes.
pub(crate) fn sync_pixel_world_ruins(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    book: Option<Res<RuinBook>>,
    ruins: Query<&Ruin>,
    mut assets: LayerAssets,
    mut state: Local<RuinLayerState>,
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
    for ruin in &ruins {
        let pile = ruin_pile_m(ruin.pile_height_m, ruin.left_fraction());
        if pile <= 0.0 {
            continue;
        }
        let (slab_top, slab_side) = slab_look(ruin.material);
        for t in &ruin.tiles {
            let Some(i) = field.index(t.x, t.y) else { continue };
            let base = field.ground[i];
            let p3 = |p: Vec2, h: f32| Vec3::new(p.x, h, -p.y);
            // Inset slab so neighbouring tiles of one ruin still read as one broken mass.
            let (a, b) = (p3(t.as_vec2() + Vec2::splat(0.04), base - 0.2 * upm), p3(t.as_vec2() + Vec2::splat(0.96), base + pile * SLAB_SHARE * upm));
            buf.open_box(a.min(b), a.max(b), slab_top, slab_side);
            let slab_top_m = pile * SLAB_SHARE;
            for c in tile_chunks(*t, pile.max(RUBBLE_MIN_LOOSE_M)) {
                let (top, side) = LOOKS[c.look];
                let h = (c.height_m * (pile / ruin.pile_height_m.max(1e-3)).clamp(0.3, 1.0)).max(0.3);
                let (a, b) = (p3(c.at - c.half, base + (slab_top_m - 0.1) * upm), p3(c.at + c.half, base + (slab_top_m + h) * upm));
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
                    .spawn((PixelWorldRuinLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pile_shrinks_as_the_ruin_is_cleared_and_goes_when_empty() {
        let full = ruin_pile_m(4.0, 1.0);
        let half = ruin_pile_m(4.0, 0.5);
        let nearly = ruin_pile_m(4.0, 0.01);
        assert!((full - 4.0).abs() < 1e-5);
        assert!(half < full && half > nearly);
        assert!(nearly >= MIN_PILE_M, "a last load still shows");
        assert_eq!(ruin_pile_m(4.0, 0.0), 0.0);
    }
}
