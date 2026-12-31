//! Edges of areas in the voxel view, a fire call's and the search of the works yard on the card:
//! one solid line on the ground, nothing inside.
//!
//! It lies flat on the land and is drawn opaque with depth, so buildings, trucks, flames and smoke
//! stand in front of it. Read only: [`FireCallRings`] and [`YardSearchRing`] say where.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::field::PixelWorldTerrainField;
use super::layers::layer;
use super::terrain::MeshBuf;
use super::tile_to_world3;
use crate::gui::hud::emergency_panel::FireCallRings;
use crate::gui::hud::yard_search_card::YardSearchRing;
use crate::gui::WorldPresentationMode;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const WIDTH_M: f32 = 1.6;
/// Clear of road surfaces and markings (tiles).
const LIFT: f32 = 0.05;
/// Length of one piece of the line (m): short enough to follow the land.
const PIECE_M: f32 = 4.0;
/// Most pieces in one line: a very wide one has longer pieces.
const MOST_PIECES: f32 = 4096.0;
/// Share of its radius a wide line is thick, to be seen from as far as it takes to see all of it.
const WIDTH_SHARE: f32 = 0.003;
const CALL_RGB: [f32; 3] = [0.95, 0.16, 0.05];
const SEARCH_RGB: [f32; 3] = [0.98, 0.78, 0.12];

fn ring_mesh(rings: impl Iterator<Item = (Vec2, f32, [f32; 3])>, field: &PixelWorldTerrainField) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for (centre_m, radius_m, [r, g, b]) in rings {
        let color = [r, g, b, 1.0];
        let half = WIDTH_M.max(radius_m * WIDTH_SHARE) * 0.5;
        let pieces = (std::f32::consts::TAU * radius_m / PIECE_M).ceil().clamp(16.0, MOST_PIECES) as u32;
        let at = |k: u32, r: f32| {
            let p = (centre_m + Vec2::from_angle(k as f32 / pieces as f32 * std::f32::consts::TAU) * r) / TILE_METRES_GAMEPLAY;
            field.surface_at(p).map(|h| tile_to_world3(p, h + LIFT))
        };
        let (inner, outer) = (radius_m - half, radius_m + half);
        for k in 0..pieces {
            // Off the map there is no ground to draw on.
            let (Some(a), Some(b), Some(c), Some(d)) = (at(k, inner), at(k, outer), at(k + 1, outer), at(k + 1, inner)) else { continue };
            buf.quad([a, b, c, d], Vec3::Y, [Vec2::ZERO; 4], color);
        }
    }
    buf
}

/// Sole writer of the ring entity. Redraws when a ring or the ground changes.
pub(crate) fn sync_area_rings(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    field: Res<PixelWorldTerrainField>,
    (calls, search): (Option<Res<FireCallRings>>, Option<Res<YardSearchRing>>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<(Option<Handle<Mesh>>, Option<Entity>, bool)>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && field.is_ready();
    let some = calls.as_ref().is_some_and(|c| !c.0.is_empty()) || search.as_ref().is_some_and(|s| s.0.is_some());
    if !on || !some {
        if let (Some(e), true) = (state.1, state.2) {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.2 = false;
        return;
    }
    let changed = calls.as_ref().is_some_and(|c| c.is_changed()) || search.as_ref().is_some_and(|s| s.is_changed());
    if state.2 && !changed && !field.is_changed() {
        return;
    }
    let calls = calls.iter().flat_map(|c| &c.0).map(|&(at, r)| (at, r, CALL_RGB));
    let search = search.iter().filter_map(|s| s.0).map(|(at, r)| (at, r, SEARCH_RGB));
    let buf = ring_mesh(calls.chain(search), &field);
    if buf.is_empty() {
        // Every edge lies off the map.
        state.2 = true;
        if let Some(e) = state.1 {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        return;
    }
    if !crate::render::upload_layer_mesh(&mut meshes, &mut state.0, buf.into_mesh()) {
        return;
    }
    let Some(mesh) = state.0.clone() else { return };
    state.2 = true;
    if let Some(e) = state.1 {
        commands.entity(e).try_insert((Mesh3d(mesh), Visibility::Inherited));
        return;
    }
    let material = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, double_sided: true, cull_mode: None, ..default() });
    let ring = (Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, Visibility::Inherited);
    state.1 = Some(commands.spawn((ring, NoFrustumCulling, NotShadowCaster, layer(), Pickable::IGNORE, Name::new("area_rings"))).id());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_a_solid_line_at_its_radius_with_nothing_inside() {
        let mut field = PixelWorldTerrainField::default();
        (field.width, field.height) = (24, 24);
        field.ground = vec![1.0; 576];
        field.water = vec![f32::NEG_INFINITY; 576];
        field.class = vec![Default::default(); 576];
        let centre = Vec2::splat(12.0 * TILE_METRES_GAMEPLAY);
        let buf = ring_mesh([(centre, 80.0, CALL_RGB)].into_iter(), &field);
        let middle = tile_to_world3(centre / TILE_METRES_GAMEPLAY, 0.0);
        let tile = tile_to_world3(Vec2::X, 0.0).distance(tile_to_world3(Vec2::ZERO, 0.0));
        assert!(!buf.positions.is_empty());
        for (p, c) in buf.positions.iter().zip(&buf.colors) {
            let away = Vec2::new(p[0] - middle.x, p[2] - middle.z).length() / tile * TILE_METRES_GAMEPLAY;
            assert!((away - 80.0).abs() <= WIDTH_M, "{away}");
            assert_eq!(c[3], 1.0);
        }
    }
}
