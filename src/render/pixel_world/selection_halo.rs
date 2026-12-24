//! Selection halo in the voxel view: a soft glowing ring on the ground around the truck the player
//! is tracking ([`HudVehicleFocus`]) and a soft outline around the focused site's footprint or road
//! works yard ([`HudLogisticsFocus`]), so it is clear which one the info card follows.
//!
//! Presentation only: reads the focus resources, the truck presentation entities and site
//! footprints; never writes either. The mesh is rebuilt when the halo moves (quantised); the gentle
//! pulse is the material's alpha, so a parked selection costs no remesh. Under Reduced motion the
//! halo holds its brightest alpha.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, p3, pixel_world_on};
use super::motion_still;
use super::terrain::MeshBuf;
use crate::construction::corridor_works::CorridorWorksSite;
use crate::construction::site_staging::SiteStagingArea;
use crate::gui::HudLogisticsFocus;
use crate::gui::selection_filter::HudVehicleFocus;
use crate::gui::{ReducedMotionSettings, WorldPresentationMode};
use crate::presentation::truck_view::TruckPresentationIndex;
use crate::strategic::SiteFootprint;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Halo colour (soft cool white) and its pulse range (material alpha).
const HALO_RGB: [f32; 3] = [0.80, 0.95, 1.0];
const PULSE_ALPHA: (f32, f32) = (0.45, 0.80);
const PULSE_HZ: f32 = 0.8;
/// Lift above the ground so the halo never z-fights the terrain or road (tiles).
const LIFT: f32 = 0.06;
/// Truck ring radii (tiles): bright inner band, faint outer glow band.
const RING_IN: f32 = 0.62;
const RING_MID: f32 = 0.78;
const RING_OUT: f32 = 1.05;
const RING_SEGMENTS: usize = 32;
/// Site outline: the bright band hugs the footprint edge, the glow fades outward (tiles).
const EDGE_BRIGHT: f32 = 0.16;
const EDGE_GLOW: f32 = 0.42;

/// View inputs (voxel view domain).
#[derive(SystemParam)]
pub(crate) struct HaloView<'w> {
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    time: Res<'w, Time>,
    motion: Option<Res<'w, ReducedMotionSettings>>,
}

/// What is selected (selection domain, read only).
#[derive(SystemParam)]
pub(crate) struct HaloFocus<'w, 's> {
    vehicle: Option<Res<'w, HudVehicleFocus>>,
    site: Option<Res<'w, HudLogisticsFocus>>,
    trucks: Option<Res<'w, TruckPresentationIndex>>,
    transforms: Query<'w, 's, &'static Transform>,
    footprints: Query<'w, 's, &'static SiteFootprint>,
    works_yards: Query<'w, 's, &'static SiteStagingArea, With<CorridorWorksSite>>,
}

#[derive(Default)]
pub(crate) struct HaloState {
    entity: Option<Entity>,
    mesh: Option<Handle<Mesh>>,
    material: Option<Handle<StandardMaterial>>,
    key: Option<u64>,
}

/// Halo alpha at `secs`; a resting halo stays at the top of its pulse.
fn pulse_alpha(secs: f32, still: bool) -> f32 {
    if still {
        return PULSE_ALPHA.1;
    }
    let s = (secs * PULSE_HZ * std::f32::consts::TAU).sin() * 0.5 + 0.5;
    PULSE_ALPHA.0 + (PULSE_ALPHA.1 - PULSE_ALPHA.0) * s
}

/// Annulus between radii `r0..r1` around `c` (tiles) at height `h`, alpha fading `a0 -> a1`.
fn push_ring(buf: &mut MeshBuf, c: Vec2, h: f32, (r0, r1): (f32, f32), (a0, a1): (f32, f32)) {
    let col = |a: f32| [HALO_RGB[0], HALO_RGB[1], HALO_RGB[2], a];
    for k in 0..RING_SEGMENTS {
        let t0 = k as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        let t1 = (k + 1) as f32 / RING_SEGMENTS as f32 * std::f32::consts::TAU;
        let (d0, d1) = (Vec2::from_angle(t0), Vec2::from_angle(t1));
        let (i0, i1, o0, o1) = (c + d0 * r0, c + d1 * r0, c + d0 * r1, c + d1 * r1);
        buf.quad_colors(
            [p3(i0.x, i0.y, h), p3(o0.x, o0.y, h), p3(o1.x, o1.y, h), p3(i1.x, i1.y, h)],
            Vec3::Y,
            [col(a0), col(a1), col(a1), col(a0)],
        );
    }
}

/// Footprint outline: for every footprint tile edge that faces a non-footprint tile, a bright
/// strip on the edge plus a glow strip fading outward, at that tile's ground height.
fn push_outline(buf: &mut MeshBuf, field: &PixelWorldTerrainField, tiles: &[IVec2]) {
    let set: std::collections::HashSet<IVec2> = tiles.iter().copied().collect();
    let col = |a: f32| [HALO_RGB[0], HALO_RGB[1], HALO_RGB[2], a];
    for &t in tiles {
        let h = field.surface_at(t.as_vec2() + Vec2::splat(0.5)).unwrap_or(0.0) + LIFT;
        for dir in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            if set.contains(&(t + dir)) {
                continue;
            }
            let n = dir.as_vec2();
            let side = Vec2::new(-n.y, n.x);
            let mid = t.as_vec2() + Vec2::splat(0.5) + n * 0.5;
            // Extend along the edge by the glow width so neighbouring edges meet at corners.
            let (a, b) = (mid - side * (0.5 + EDGE_GLOW), mid + side * (0.5 + EDGE_GLOW));
            let strip = |buf: &mut MeshBuf, d0: f32, d1: f32, a0: f32, a1: f32| {
                let (p0, p1, p2, p3_) = (a + n * d0, b + n * d0, b + n * d1, a + n * d1);
                buf.quad_colors(
                    [p3(p0.x, p0.y, h), p3(p1.x, p1.y, h), p3(p2.x, p2.y, h), p3(p3_.x, p3_.y, h)],
                    Vec3::Y,
                    [col(a0), col(a0), col(a1), col(a1)],
                );
            };
            strip(buf, -EDGE_BRIGHT * 0.5, EDGE_BRIGHT * 0.5, 0.9, 0.9);
            strip(buf, EDGE_BRIGHT * 0.5, EDGE_GLOW, 0.5, 0.0);
        }
    }
}

/// Builds and pulses the selection halo. Sole writer of the halo entity.
pub(crate) fn sync_pixel_world_selection_halo(
    mut commands: Commands,
    view: HaloView,
    focus: HaloFocus,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<HaloState>,
) {
    let hide = |state: &mut HaloState, commands: &mut Commands| {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
    };
    if !pixel_world_on(&view.mode, &view.cam, &view.field) {
        hide(&mut state, &mut commands);
        return;
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let truck_at: Option<Vec2> = focus
        .vehicle
        .as_deref()
        .and_then(|v| v.0)
        .and_then(|id| focus.trucks.as_deref()?.by_vehicle.get(&id).copied())
        .and_then(|e| focus.transforms.get(e).ok())
        .map(|t| t.translation.truncate() / tm);
    let site_tiles: Option<&[IVec2]> = focus
        .site
        .as_deref()
        .and_then(|s| s.tracked_entity)
        .and_then(|e| {
            let footprint = focus.footprints.get(e).map(|f| f.tiles.as_slice());
            footprint.or_else(|_| focus.works_yards.get(e).map(|y| y.tiles.as_slice())).ok()
        })
        .filter(|t| !t.is_empty());
    if truck_at.is_none() && site_tiles.is_none() {
        hide(&mut state, &mut commands);
        return;
    }

    let q = |v: f32| (v * 32.0).round() as i64 as u64;
    let mut key = mix64(view.field.ground_revision);
    if let Some(p) = truck_at {
        key = mix64(key ^ q(p.x) ^ q(p.y) << 24 ^ 1 << 60);
    }
    if let Some(tiles) = site_tiles {
        key = mix64(key ^ tiles.len() as u64 ^ 2 << 60);
        for t in tiles.iter().take(4) {
            key = mix64(key ^ (t.x as u32 as u64) ^ (t.y as u32 as u64) << 32);
        }
    }

    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, PULSE_ALPHA.1),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();
    // Gentle pulse: alpha only (no remesh).
    let alpha = pulse_alpha(view.time.elapsed_secs(), motion_still(view.motion.as_deref()));
    if let Some(mut m) = materials.get_mut(&material) {
        m.base_color.set_alpha(alpha);
    }

    if state.key == Some(key) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Inherited);
        }
        return;
    }
    state.key = Some(key);
    let mut buf = MeshBuf::default();
    if let Some(p) = truck_at {
        let h = view.field.surface_at(p).unwrap_or(0.0) + LIFT;
        push_ring(&mut buf, p, h, (RING_IN, RING_MID), (0.95, 0.95));
        push_ring(&mut buf, p, h, (RING_MID, RING_OUT), (0.55, 0.0));
    }
    if let Some(tiles) = site_tiles {
        push_outline(&mut buf, &view.field, tiles);
    }
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_holds_the_halo_at_full_brightness() {
        let samples = |still| (0..100).map(move |i| pulse_alpha(i as f32 * 0.05, still));
        assert!(samples(true).all(|a| a == PULSE_ALPHA.1));
        assert!(samples(false).any(|a| a < PULSE_ALPHA.0 + 0.05), "it still pulses with the option off");
    }

    #[test]
    fn a_ring_is_a_closed_band_fading_outward() {
        let mut buf = MeshBuf::default();
        push_ring(&mut buf, Vec2::new(10.0, 10.0), 2.0, (RING_MID, RING_OUT), (0.55, 0.0));
        assert_eq!(buf.positions.len(), RING_SEGMENTS * 4);
        // Inner vertices carry the inner alpha, outer ones fade to 0.
        let inner = buf.colors.iter().filter(|c| (c[3] - 0.55).abs() < 1e-6).count();
        let outer = buf.colors.iter().filter(|c| c[3] == 0.0).count();
        assert_eq!(inner, RING_SEGMENTS * 2);
        assert_eq!(outer, RING_SEGMENTS * 2);
        for p in &buf.positions {
            let r = Vec2::new(p[0] - 10.0, -p[2] - 10.0).length();
            assert!((RING_MID - 1e-3..=RING_OUT + 1e-3).contains(&r));
            assert!((p[1] - 2.0).abs() < 1e-6);
        }
    }

    #[test]
    fn an_outline_draws_only_the_outer_edges() {
        let mut field = PixelWorldTerrainField::default();
        field.width = 8;
        field.height = 8;
        field.ground = vec![1.0; 64];
        field.water = vec![super::super::field::NO_WATER; 64];
        // A 2x2 footprint: 8 outer edges, each a bright strip + a glow strip.
        let tiles = [IVec2::new(2, 2), IVec2::new(3, 2), IVec2::new(2, 3), IVec2::new(3, 3)];
        let mut buf = MeshBuf::default();
        push_outline(&mut buf, &field, &tiles);
        assert_eq!(buf.positions.len(), 8 * 2 * 4);
    }
}
