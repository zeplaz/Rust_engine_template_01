//! PixelWorld3D ballistic bodies + altitude trails (AD-6) + coverage rings (AD-11).
//!
//! Reads [`BallisticPresentFrame`] (+ UI [`AirLensState`] for the coverage lens) — never sim
//! books. Bodies sit at `ground + alt_m * units_per_metre` so cruise / ballistic arcs read in 3D.
//! Coverage rings drape at the selected altitude band when the air coverage lens is on.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::picking::prelude::Pickable;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::terrain::MeshBuf;
use super::{tile_to_world3, PIXEL_WORLD_RENDER_LAYER};
use crate::combat::ballistic_present::{BallisticPresentFrame, BallisticTrailRole};
use crate::gui::hud::AirLensState;
use crate::gui::WorldPresentationMode;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Component)]
pub struct PixelWorldBallisticLayer;

#[derive(Default)]
pub(crate) struct BallisticLayerState {
    key: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

fn role_color(role: BallisticTrailRole) -> [f32; 4] {
    match role {
        BallisticTrailRole::Threat => [0.95, 0.45, 0.18, 0.95],
        BallisticTrailRole::Interceptor => [0.30, 0.95, 0.85, 0.95],
        BallisticTrailRole::Decoy => [0.90, 0.88, 0.35, 0.80],
    }
}

fn body_half_extent(role: BallisticTrailRole) -> f32 {
    match role {
        BallisticTrailRole::Interceptor => 0.18,
        BallisticTrailRole::Threat => 0.22,
        BallisticTrailRole::Decoy => 0.16,
    }
}

fn coverage_ring_color(ew: bool) -> [f32; 4] {
    if ew {
        [0.20, 0.70, 0.95, 0.55]
    } else {
        [0.30, 0.95, 0.40, 0.55]
    }
}

/// AD-11: horizontal envelope rings at the selected altitude band (lens-gated by caller).
fn push_coverage_rings(buf: &mut MeshBuf, frame: &BallisticPresentFrame, field: &PixelWorldTerrainField, band_alt_m: f32) {
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let upm = field.units_per_metre.max(1e-4);
    const SEGMENTS: usize = 32;
    let bead = 0.07_f32;
    for ring in &frame.coverage_rings {
        let c_tile = ring.center_m / tm;
        let r_tiles = (ring.radius_m / tm).clamp(0.5, 120.0);
        let col = coverage_ring_color(ring.ew);
        for i in 0..SEGMENTS {
            let a = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
            let tile = c_tile + Vec2::new(a.cos(), a.sin()) * r_tiles;
            let Some(ground) = field.surface_at(tile) else {
                continue;
            };
            let h = ground + band_alt_m.max(0.0) * upm;
            let p = tile_to_world3(tile, h);
            buf.open_box(
                Vec3::new(p.x - bead, p.y - bead * 0.4, p.z - bead),
                Vec3::new(p.x + bead, p.y + bead * 0.4, p.z + bead),
                col,
                col,
            );
        }
        // Faint radial spoke so empty rings still read as a disc at distance.
        for k in 0..4 {
            let a = (k as f32 / 4.0) * std::f32::consts::TAU;
            for t in 1..5 {
                let frac = t as f32 / 5.0;
                let tile = c_tile + Vec2::new(a.cos(), a.sin()) * (r_tiles * frac);
                let Some(ground) = field.surface_at(tile) else {
                    continue;
                };
                let h = ground + band_alt_m.max(0.0) * upm;
                let p = tile_to_world3(tile, h);
                let thin = bead * 0.55;
                let spoke = [col[0], col[1], col[2], col[3] * 0.45];
                buf.open_box(
                    Vec3::new(p.x - thin, p.y - thin * 0.35, p.z - thin),
                    Vec3::new(p.x + thin, p.y + thin * 0.35, p.z + thin),
                    spoke,
                    spoke,
                );
            }
        }
    }
}

/// Build elevated bodies + short 3D trail stubs (+ optional coverage rings) from the present frame.
#[must_use]
pub(crate) fn build_ballistic_mesh(
    frame: &BallisticPresentFrame,
    field: &PixelWorldTerrainField,
    coverage_band_alt_m: Option<f32>,
) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let upm = field.units_per_metre.max(1e-4);

    for body in &frame.bodies {
        let tile = body.pos_m / tm;
        let Some(ground) = field.surface_at(tile) else {
            continue;
        };
        let h = ground + body.alt_m.max(0.0) * upm;
        let p = tile_to_world3(tile, h);
        let half = body_half_extent(body.role);
        let col = role_color(body.role);
        // Small open box; elongate slightly along ground velocity.
        let dir = body.vel_dir.normalize_or_zero();
        let (dx, dz) = if dir.length_squared() > 1e-4 {
            (dir.x.abs().max(0.35) * half * 2.2, dir.y.abs().max(0.35) * half * 2.2)
        } else {
            (half, half)
        };
        let lo = Vec3::new(p.x - dx, p.y - half * 0.6, p.z - dz);
        let hi = Vec3::new(p.x + dx, p.y + half * 0.6, p.z + dz);
        buf.open_box(lo, hi, col, [col[0] * 0.85, col[1] * 0.85, col[2] * 0.85, col[3]]);
    }

    // Trail stubs at altitude (axis-aligned beads — readable without oriented meshes).
    for seg in &frame.trails {
        let a_t = seg.a / tm;
        let b_t = seg.b / tm;
        let col = role_color(seg.role);
        let bead = 0.06_f32;
        for k in 0..4 {
            let t = k as f32 / 3.0;
            let tile = a_t.lerp(b_t, t);
            let Some(ground) = field.surface_at(tile) else {
                continue;
            };
            let h = ground + seg.alt_m.max(0.0) * upm;
            let p = tile_to_world3(tile, h);
            buf.open_box(
                Vec3::new(p.x - bead, p.y - bead * 0.5, p.z - bead),
                Vec3::new(p.x + bead, p.y + bead * 0.5, p.z + bead),
                col,
                col,
            );
        }
    }

    if let Some(band_alt) = coverage_band_alt_m {
        if !frame.coverage_rings.is_empty() {
            push_coverage_rings(&mut buf, frame, field, band_alt);
        }
    }
    buf
}

pub(crate) fn sync_pixel_world_ballistics(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    frame: Option<Res<BallisticPresentFrame>>,
    lenses: Option<Res<AirLensState>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<BallisticLayerState>,
) {
    let on = mode.as_deref().is_some_and(|m| m.is_pixel_world()) && cam.active && field.is_ready();
    let Some(frame) = frame.as_deref() else {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
        return;
    };
    let coverage_on = lenses.as_deref().is_some_and(|l| l.coverage);
    let band_alt = lenses
        .as_deref()
        .map(|l| l.altitude_band.metres())
        .unwrap_or(50.0);
    let paint_coverage = coverage_on && !frame.coverage_rings.is_empty();
    let has_flight = !frame.bodies.is_empty() || !frame.trails.is_empty();
    if !on || (!has_flight && !paint_coverage) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
        return;
    }
    let band_bits = band_alt.to_bits() as u64;
    let key = frame
        .revision
        .wrapping_mul(0x9E37_79B9)
        ^ (frame.bodies.len() as u64)
        ^ ((frame.trails.len() as u64) << 8)
        ^ ((frame.coverage_rings.len() as u64) << 16)
        ^ ((paint_coverage as u64) << 24)
        ^ band_bits.wrapping_mul(0x85EB_CA6B)
        ^ field.revision.wrapping_mul(0xC2B2_AE3D);
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);
    let coverage_band = paint_coverage.then_some(band_alt);
    let buf = build_ballistic_mesh(frame, field.as_ref(), coverage_band);
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                fog_enabled: false,
                depth_bias: 6.0,
                ..default()
            })
        })
        .clone();
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable =
        !buf.positions.is_empty() && crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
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
                    .spawn((
                        PixelWorldBallisticLayer,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        vis,
                        RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER),
                        Pickable::IGNORE,
                    ))
                    .id(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ballistic_present::BallisticBodyPresent;
    use crate::combat::ballistic_present::BallisticTrailSeg;
    use crate::combat::flight_kinematics::FlightPhase;

    fn flat_field() -> PixelWorldTerrainField {
        let mut f = PixelWorldTerrainField::default();
        f.width = 16;
        f.height = 16;
        f.ground = vec![2.0; 256];
        f.water = vec![f32::NEG_INFINITY; 256];
        f.class = vec![Default::default(); 256];
        f.units_per_metre = 1.0 / 16.0;
        f.revision = 1;
        f
    }

    #[test]
    fn elevated_body_sits_above_ground() {
        let field = flat_field();
        let frame = BallisticPresentFrame {
            bodies: vec![BallisticBodyPresent {
                pos_m: Vec2::new(8.0 * TILE_METRES_GAMEPLAY, 8.0 * TILE_METRES_GAMEPLAY),
                alt_m: 80.0,
                vel_dir: Vec2::X,
                role: BallisticTrailRole::Threat,
            }],
            revision: 1,
            ..Default::default()
        };
        let buf = build_ballistic_mesh(&frame, &field, None);
        assert!(!buf.positions.is_empty());
        let min_y = buf.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        // ground 2.0 + 80m * (1/16) = 2 + 5 = 7
        assert!(min_y > 4.0, "min_y={min_y}");
    }

    #[test]
    fn trail_stub_emits_geometry() {
        let field = flat_field();
        let frame = BallisticPresentFrame {
            trails: vec![BallisticTrailSeg {
                a: Vec2::new(5.0 * TILE_METRES_GAMEPLAY, 5.0 * TILE_METRES_GAMEPLAY),
                b: Vec2::new(7.0 * TILE_METRES_GAMEPLAY, 5.0 * TILE_METRES_GAMEPLAY),
                alt_m: 40.0,
                role: BallisticTrailRole::Interceptor,
                phase: FlightPhase::Cruise,
            }],
            revision: 2,
            ..Default::default()
        };
        let buf = build_ballistic_mesh(&frame, &field, None);
        assert!(!buf.positions.is_empty());
    }

    #[test]
    fn coverage_rings_paint_when_band_set() {
        use crate::combat::ballistic_present::CoverageRingPresent;
        let field = flat_field();
        let frame = BallisticPresentFrame {
            coverage_rings: vec![CoverageRingPresent {
                center_m: Vec2::new(8.0 * TILE_METRES_GAMEPLAY, 8.0 * TILE_METRES_GAMEPLAY),
                radius_m: 4.0 * TILE_METRES_GAMEPLAY,
                ew: false,
            }],
            revision: 3,
            ..Default::default()
        };
        let without = build_ballistic_mesh(&frame, &field, None);
        assert!(without.positions.is_empty());
        let with = build_ballistic_mesh(&frame, &field, Some(50.0));
        assert!(!with.positions.is_empty());
        let min_y = with.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        // ground 2 + 50*(1/16) ≈ 5.125
        assert!(min_y > 3.5, "min_y={min_y}");
    }
}
