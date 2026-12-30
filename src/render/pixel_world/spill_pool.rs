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

/// Side of one cell of the pool's surface (m).
const CELL_M: f32 = 1.6;
/// How far apart two bodies of liquid already flow together (m).
const JOIN_M: f32 = 3.0;
/// The rim thins out over this width (m).
const RIM_M: f32 = 2.2;
const DROP_POINTS: u32 = 14;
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

/// Fire foam covers the liquid with an off-white blanket.
fn under_foam(tint: [f32; 4], foam: f32) -> [f32; 4] {
    const FOAM: [f32; 4] = [0.78, 0.77, 0.70, 0.92];
    std::array::from_fn(|i| tint[i] + (FOAM[i] - tint[i]) * foam.clamp(0.0, 1.0))
}

/// Uneven outline by direction, fixed per patch.
fn edge(seed: u32, turn: f32) -> f32 {
    let wave = |n: f32, s: u32| (turn * n + hash01(seed, s) * std::f32::consts::TAU).sin();
    1.0 + 0.10 * wave(3.0, 1) + 0.07 * wave(5.0, 2) + 0.04 * wave(9.0, 3)
}

/// Distance (m) of `p` to the rim of all the liquid, negative inside. Patches flow into one another.
fn rim_distance(patches: &[(Vec2, f32, u32)], p: Vec2) -> f32 {
    patches.iter().fold(f32::MAX, |near, &(centre, radius, seed)| {
        let off = p - centre;
        let d = off.length() - radius * edge(seed, off.to_angle());
        if near == f32::MAX {
            return d;
        }
        let blend = (0.5 + 0.5 * (near - d) / JOIN_M).clamp(0.0, 1.0);
        near + (d - near) * blend - JOIN_M * blend * (1.0 - blend)
    })
}

/// The pool, its stream and lobes as one body with a soft rim.
fn pool_mesh(patches: &[(Vec2, f32, u32)], origin: Vec2, tint: [f32; 4], field: &PixelWorldTerrainField, buf: &mut MeshBuf) {
    let reach = |r: f32| Vec2::splat(r * 1.25 + RIM_M + JOIN_M);
    let Some((lo, hi)) = patches
        .iter()
        .map(|&(c, r, _)| (c - reach(r), c + reach(r)))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    else {
        return;
    };
    let size = ((hi - lo) / CELL_M).ceil().as_uvec2() + UVec2::ONE;
    let [r, g, b, cover] = tint;
    let mut row_of = vec![None; (size.x * size.y) as usize];
    for (i, slot) in row_of.iter_mut().enumerate() {
        let p = lo + UVec2::new(i as u32 % size.x, i as u32 / size.x).as_vec2() * CELL_M;
        let inside = ((RIM_M * 0.5 - rim_distance(patches, p)) / RIM_M).clamp(0.0, 1.0);
        let at = origin + p / TILE_METRES_GAMEPLAY;
        *slot = field.surface_at(at).map(|h| (tile_to_world3(at, h + LIFT), cover * inside * inside * (3.0 - 2.0 * inside)));
    }
    let mut index = vec![u32::MAX; row_of.len()];
    for y in 0..size.y - 1 {
        for x in 0..size.x - 1 {
            let k = y * size.x + x;
            let corners = [k, k + 1, k + size.x + 1, k + size.x].map(|k| k as usize);
            let [Some(a), Some(b1), Some(c), Some(d)] = corners.map(|k| row_of[k]) else { continue };
            if a.1 + b1.1 + c.1 + d.1 <= 0.0 {
                continue;
            }
            let [a, b1, c, d] = corners.map(|k| {
                if index[k] == u32::MAX {
                    let (at, alpha) = row_of[k].expect("checked");
                    index[k] = buf.positions.len() as u32;
                    buf.positions.push(at.to_array());
                    buf.normals.push([0.0, 1.0, 0.0]);
                    buf.uvs.push([0.5, 0.5]);
                    buf.colors.push([r, g, b, alpha]);
                }
                index[k]
            });
            buf.indices.extend([a, b1, c, a, c, d]);
        }
    }
}

/// One drop thrown clear of the pool, thin at its rim.
fn drop_mesh((centre, radius, seed): (Vec2, f32, u32), origin: Vec2, tint: [f32; 4], field: &PixelWorldTerrainField, buf: &mut MeshBuf) {
    let at = |p: Vec2| {
        let p = origin + p / TILE_METRES_GAMEPLAY;
        field.surface_at(p).map(|h| tile_to_world3(p, h + LIFT))
    };
    let rim = |k: u32, share: f32| {
        let turn = k as f32 / DROP_POINTS as f32 * std::f32::consts::TAU;
        at(centre + Vec2::from_angle(turn) * radius * share * edge(seed, turn))
    };
    let points: Option<Vec<Vec3>> = std::iter::once(at(centre))
        .chain((0..DROP_POINTS).map(|k| rim(k, 0.55)))
        .chain((0..DROP_POINTS).map(|k| rim(k, 1.15)))
        .collect();
    let Some(points) = points else { return };
    let base = buf.positions.len() as u32;
    let [r, g, b, cover] = tint;
    for (i, p) in points.iter().enumerate() {
        buf.positions.push(p.to_array());
        buf.normals.push([0.0, 1.0, 0.0]);
        buf.uvs.push([0.5, 0.5]);
        buf.colors.push([r, g, b, if i as u32 <= DROP_POINTS { cover } else { 0.0 }]);
    }
    for k in 0..DROP_POINTS {
        let next = (k + 1) % DROP_POINTS;
        let (inner, inner_next) = (base + 1 + k, base + 1 + next);
        let (outer, outer_next) = (inner + DROP_POINTS, inner_next + DROP_POINTS);
        buf.indices.extend([base, inner, inner_next, inner, outer, outer_next, inner, outer_next, inner_next]);
    }
}

pub(crate) fn build_spill_mesh(spills: &[ContentsSpill], field: &PixelWorldTerrainField) -> MeshBuf {
    let mut buf = MeshBuf::default();
    for spill in spills {
        let origin = spill.tile.as_vec2() + Vec2::splat(0.5);
        let tint = under_foam(liquid_tint(spill.fuel), spill.foam);
        let (mut pool, mut drops) = (Vec::new(), Vec::new());
        for (i, patch) in spill.patches().iter().enumerate() {
            let seed = spill.seed() ^ (i as u32 + 1).wrapping_mul(2_654_435_761);
            if patch.splash { &mut drops } else { &mut pool }.push((patch.offset_m, patch.radius_m, seed));
        }
        pool_mesh(&pool, origin, tint, field, &mut buf);
        for drop in drops {
            drop_mesh(drop, origin, tint, field, &mut buf);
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
        let thin = buf.colors.iter().filter(|c| c[3] < 0.05).count();
        assert!(thin > 8, "the rim fades out");
    }

    #[test]
    fn two_patches_close_together_are_one_pool() {
        let two = [(Vec2::ZERO, 5.0, 1), (Vec2::new(11.5, 0.0), 5.0, 2)];
        let between = Vec2::new(5.75, 0.0);
        let alone = two.iter().map(|one| rim_distance(&[*one], between)).fold(f32::MAX, f32::min);
        assert!(rim_distance(&two, between) < alone);
        assert!(rim_distance(&two, Vec2::new(40.0, 0.0)) > 0.0);
    }
}
