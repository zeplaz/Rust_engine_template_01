//! Spilled fuel lying on the voxel ground: a dark, wet pool with its stream and splashes.
//!
//! Read only: the shape is [`ContentsSpill::patches`], so the fire stands on the liquid drawn here.

use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::field::PixelWorldTerrainField;
use super::terrain::MeshBuf;
use super::{tile_to_world3, PIXEL_WORLD_RENDER_LAYER};
use crate::gui::WorldPresentationMode;
use crate::systems::fire::contents_spill::{ContentsSpill, ContentsSpillBook, SpillFuel};
use crate::systems::fire::ember_physics::hash01;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const EDGE_POINTS: u32 = 28;
const RINGS: u32 = 5;
const LIFT: f32 = 0.012;
const REDRAWS_PER_SEC: f32 = 15.0;

#[derive(Component)]
pub(crate) struct SpillPoolLayer;

/// Linear colour and cover: gasoline is a thin pale sheen, crude a thick black slick.
fn liquid_tint(fuel: SpillFuel) -> [f32; 4] {
    match fuel {
        SpillFuel::Gasoline => [0.62, 0.56, 0.30, 0.42],
        SpillFuel::JetFuel => [0.40, 0.44, 0.36, 0.52],
        SpillFuel::Diesel => [0.30, 0.13, 0.025, 0.80],
        SpillFuel::Crude => [0.010, 0.008, 0.007, 0.97],
        SpillFuel::Solid => [0.03, 0.028, 0.026, 0.9],
    }
}

/// Uneven outline, fixed per patch.
fn edge(seed: u32, k: u32) -> f32 {
    let a = k as f32 / EDGE_POINTS as f32 * std::f32::consts::TAU;
    let wave = |n: f32, s: u32| (a * n + hash01(seed, s) * std::f32::consts::TAU).sin();
    1.0 + 0.10 * wave(3.0, 1) + 0.07 * wave(5.0, 2) + 0.04 * wave(9.0, 3)
}

pub(crate) fn build_spill_mesh(spills: &[ContentsSpill], field: &PixelWorldTerrainField) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for spill in spills {
        let origin = spill.tile.as_vec2() + Vec2::splat(0.5);
        let [r, g, b, cover] = liquid_tint(spill.fuel);
        for (i, patch) in spill.patches().iter().enumerate() {
            let seed = spill.seed() ^ (i as u32 + 1).wrapping_mul(2_654_435_761);
            let centre = origin + patch.offset_m / TILE_METRES_GAMEPLAY;
            let half = patch.radius_m / TILE_METRES_GAMEPLAY;
            // A hair of height per patch: overlapping patches must not flicker.
            let lift = LIFT + i as f32 * 0.0008;
            let at = |k: u32, ring: u32| {
                let k = k % EDGE_POINTS;
                let turn = k as f32 / EDGE_POINTS as f32 * std::f32::consts::TAU;
                let out = ring as f32 / RINGS as f32;
                let p = centre + Vec2::from_angle(turn) * half * out * (1.0 + (edge(seed, k) - 1.0) * out);
                field.surface_at(p).map(|h| tile_to_world3(p, h + lift))
            };
            for ring in 0..RINGS {
                // The rim is thinner than the middle.
                let alpha = cover * if ring + 1 == RINGS { 0.75 } else { 1.0 };
                for k in 0..EDGE_POINTS {
                    let corners = (at(k, ring), at(k, ring + 1), at(k + 1, ring + 1), at(k + 1, ring));
                    let (Some(a), Some(b1), Some(c), Some(d)) = corners else {
                        continue;
                    };
                    buf.quad([a, b1, c, d], Vec3::Y, [Vec2::splat(0.5); 4], [r, g, b, alpha]);
                }
            }
        }
    }
    buf
}

/// Redraw the pools when the spill book or the ground changes; hidden outside the voxel view.
pub(crate) fn sync_spill_pools(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    field: Res<PixelWorldTerrainField>,
    spills: Option<Res<ContentsSpillBook>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    clock: Option<Res<SimStepClock>>,
    mut state: Local<(Option<Handle<Mesh>>, Option<Entity>, bool, u32)>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && field.is_ready();
    let Some(book) = spills.filter(|book| on && !book.spills.is_empty()) else {
        if let (Some(e), true) = (state.1, state.2) {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.2 = false;
        return;
    };
    // While liquid spreads the pool is redrawn several times a step, or it grows in jerks.
    let part_secs = clock.map_or(0.0, |c| c.part_secs());
    let beat = (part_secs * REDRAWS_PER_SEC) as u32;
    let spreading = beat != state.3 && book.spills.iter().any(ContentsSpill::still_spreading);
    if state.2 && !spreading && !book.is_changed() && !field.is_changed() {
        return;
    }
    state.3 = beat;
    let drawn: Vec<ContentsSpill> = book.spills.iter().map(|s| s.drawn_ahead(part_secs)).collect();
    let buf = build_spill_mesh(&drawn, &field);
    if buf.is_empty() || !crate::render::upload_layer_mesh(&mut meshes, &mut state.0, buf.into_mesh()) {
        return;
    }
    let Some(mesh) = state.0.clone() else { return };
    state.2 = true;
    if let Some(e) = state.1 {
        commands.entity(e).try_insert((Mesh3d(mesh), Visibility::Inherited));
        return;
    }
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.12,
        reflectance: 0.6,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    state.1 = Some(
        commands
            .spawn((
                SpillPoolLayer,
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                Visibility::Inherited,
                NoFrustumCulling,
                NotShadowCaster,
                RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER),
                Pickable::IGNORE,
            ))
            .id(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::IncidentId;

    #[test]
    fn a_spill_is_drawn_on_the_ground_and_none_draws_nothing() {
        let mut field = PixelWorldTerrainField::default();
        (field.width, field.height) = (24, 24);
        field.ground = vec![1.0; 576];
        field.water = vec![f32::NEG_INFINITY; 576];
        field.class = vec![Default::default(); 576];
        let id = IncidentId { owner: 3, instance_generation: 1, sequence: 1 };
        let mut spill = ContentsSpill::new(id, 3, IVec2::splat(12), SpillFuel::Crude, 200.0);
        spill.age_secs = 60.0;
        let buf = build_spill_mesh(&[spill], &field);
        assert!(!buf.is_empty());
        assert!(buf.positions.iter().all(|p| p[1] > 1.0 && p[1] < 1.05), "lies on the surface");
        assert!(build_spill_mesh(&[], &field).is_empty());
    }
}
