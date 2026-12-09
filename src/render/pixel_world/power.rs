//! PG-3: PixelWorld poles / pylons + sagging cables. Always drawn (lines are physical); the power
//! overlay switches cables to the bright map colour. Cables sag pole to pole.

use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, p3, pixel_world_on, shade};
use super::terrain::MeshBuf;
use crate::construction::{
    draw_cable_for_stage, draw_poles_for_stage, intermediate_pole_tiles, pole_height_3d,
    pole_mark_size, sag_amount_3d, sag_polyline_3d, PowerLineWorksBook, PowerWorksStage,
    CABLE_SAG_SAMPLES,
};
use crate::gui::WorldPresentationMode;
use crate::infrastructure::VoltageClass;
use crate::render::pipelines::infrastructure_overlay::{
    InfrastructureNetworkLayer, InfrastructureOverlayDrawRequests, InfrastructureOverlaySettings,
    PowerLineOverlayState, PowerMapOverlayPresentation,
};

#[derive(Component)]
pub struct PixelWorldPowerLayer;

#[derive(Default)]
pub(crate) struct PowerLayerState {
    key: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
    /// `field.revision` the poles last stood on, and frames since a water-only re-drape.
    drape_rev: u64,
    frames_since_drape: u32,
}

/// Fewest frames between re-drapes for water motion alone: water flips anywhere bump
/// `field.revision` nearly every water tick, which re-meshed every line on the map each tick.
/// Ground edits re-drape at once (`ground_revision`).
const POWER_WATER_REDRAPE_FRAMES: u32 = 60;

fn works_stage(book: Option<&PowerLineWorksBook>, link_id: u64) -> Option<PowerWorksStage> {
    book.and_then(|b| b.works.get(&link_id)).map(|w| {
        if w.closed {
            PowerWorksStage::Live
        } else {
            w.stage()
        }
    })
}

fn push_cable_ribbon(buf: &mut MeshBuf, pts: &[Vec3], half_w: f32, col: [f32; 4]) {
    for win in pts.windows(2) {
        let (a, b) = (win[0], win[1]);
        let d = Vec2::new(b.x - a.x, b.z - a.z);
        if d.length_squared() < 1e-8 {
            continue;
        }
        let n = Vec2::new(-d.y, d.x).normalize_or_zero() * half_w;
        // Mesh uses p3(x, tile_y, h) → (x, h, -tile_y); here pts already in world (x,y,z).
        let a0 = Vec3::new(a.x - n.x, a.y, a.z - n.y);
        let a1 = Vec3::new(a.x + n.x, a.y, a.z + n.y);
        let b0 = Vec3::new(b.x - n.x, b.y, b.z - n.y);
        let b1 = Vec3::new(b.x + n.x, b.y, b.z + n.y);
        buf.quad([a0, a1, b1, b0], Vec3::Y, [Vec2::ZERO; 4], col);
        // Vertical fin: a flat ribbon vanishes edge-on, the cross reads as a wire from any angle.
        let up = Vec3::Y * half_w;
        buf.quad([a - up, a + up, b + up, b - up], Vec3::new(n.x, 0.0, n.y).normalize_or_zero(), [Vec2::ZERO; 4], col);
    }
}

/// Pole tiles along a link, ends included, in order.
fn pole_run(a: Vec2, b: Vec2, voltage: VoltageClass) -> Vec<Vec2> {
    let mut run = vec![a];
    run.extend(intermediate_pole_tiles(a, b, voltage));
    run.push(b);
    run
}

fn push_pole(
    buf: &mut MeshBuf,
    field: &PixelWorldTerrainField,
    tile: Vec2,
    voltage: VoltageClass,
) {
    let ground = field.surface_max_around(tile);
    let h = pole_height_3d(voltage) * field.units_per_metre.max(0.25);
    let half = pole_mark_size(voltage) * 0.55;
    let top = shade([0.55, 0.52, 0.48], 1.0, 1.0);
    let side = shade([0.38, 0.36, 0.33], 1.0, 1.0);
    let lo = ground;
    let hi = ground + h;
    buf.open_box(
        p3(tile.x - half, tile.y - half, lo),
        p3(tile.x + half, tile.y + half, hi),
        top,
        side,
    );
    if matches!(voltage, VoltageClass::High) {
        // Lattice cross-arm near the top.
        let arm_y = hi - h * 0.12;
        let arm_half = half * 2.4;
        let arm_t = half * 0.35;
        buf.open_box(
            p3(tile.x - arm_half, tile.y - arm_t, arm_y - arm_t),
            p3(tile.x + arm_half, tile.y + arm_t, arm_y + arm_t),
            shade([0.62, 0.60, 0.56], 1.0, 1.0),
            side,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_power(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    settings: Option<Res<InfrastructureOverlaySettings>>,
    presentation: Option<Res<PowerMapOverlayPresentation>>,
    overlays: Option<Res<InfrastructureOverlayDrawRequests>>,
    works: Option<Res<PowerLineWorksBook>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<PowerLayerState>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        return;
    }
    // Lines are physical: always drawn. The power overlay (or an island highlight) switches the
    // cables to the bright map colour.
    let highlight = settings.as_deref().is_some_and(|s| s.enabled && s.power)
        || presentation.as_deref().is_some_and(|p| p.island_highlight_active);
    let q = |v: f32| (v * 32.0).round() as i64 as u64;
    state.frames_since_drape = state.frames_since_drape.saturating_add(1);
    if state.key.is_none() || field.revision != state.drape_rev && state.frames_since_drape >= POWER_WATER_REDRAPE_FRAMES {
        state.drape_rev = field.revision;
        state.frames_since_drape = 0;
    }
    let mut key = mix64(state.drape_rev ^ field.ground_revision.rotate_left(23) ^ 0x5050_4733 ^ u64::from(highlight));
    if let Some(overlays) = overlays.as_deref() {
        for edge in overlays
            .edges
            .iter()
            .filter(|e| e.layer == InfrastructureNetworkLayer::Power)
        {
            key = mix64(key ^ edge.link_id ^ q(edge.head.x) ^ q(edge.tail.y) << 20);
        }
    }
    if let Some(p) = presentation.as_deref() {
        key = mix64(key ^ p.preview_segments.len() as u64);
    }
    if let Some(w) = works.as_deref() {
        key = mix64(key ^ w.revision);
    }
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);

    let mut buf = MeshBuf::default();
    // World look: dark conductor; map look (overlay on): the bright power colour.
    let cable_col = if highlight { shade([0.92, 0.82, 0.35], 1.0, 0.95) } else { shade([0.16, 0.16, 0.17], 1.0, 1.0) };
    let destroyed_col = shade([0.95, 0.35, 0.28], 1.0, 0.9);

    if let Some(overlays) = overlays.as_deref() {
        for edge in overlays
            .edges
            .iter()
            .filter(|e| e.layer == InfrastructureNetworkLayer::Power)
        {
            let voltage = edge.voltage.unwrap_or(VoltageClass::Medium);
            let destroyed = matches!(edge.line_state, Some(PowerLineOverlayState::Destroyed));
            let stage = works_stage(works.as_deref(), edge.link_id);
            let a = Vec2::new(edge.head.x, edge.head.y);
            let b = Vec2::new(edge.tail.x, edge.tail.y);
            let run = pole_run(a, b, voltage);
            if draw_poles_for_stage(stage) {
                for &p in &run {
                    push_pole(&mut buf, field.as_ref(), p, voltage);
                }
            }
            if !draw_cable_for_stage(stage) {
                continue;
            }
            let top = |p: Vec2| {
                p3(p.x, p.y, field.surface_max_around(p) + pole_height_3d(voltage) * field.units_per_metre.max(0.25) * 0.92)
            };
            // Sag per span between neighbouring poles (scaled by span length, not the whole link).
            let link_len = a.distance(b).max(1e-3);
            let sag_link = sag_amount_3d(voltage, destroyed) * field.units_per_metre.max(0.25);
            let col = if destroyed { destroyed_col } else { cable_col };
            let half_w = match voltage {
                VoltageClass::Low => 0.03,
                VoltageClass::Medium => 0.045,
                VoltageClass::High => 0.06,
            };
            if destroyed {
                // A cut line: the middle span is down, the stubs hang from the poles either side.
                let mid = run.len() / 2;
                let (p, q) = (run[mid.saturating_sub(1)], run[mid.min(run.len() - 1)]);
                for (i, w) in run.windows(2).enumerate() {
                    if i + 1 == mid {
                        continue;
                    }
                    let sag = sag_link * (w[0].distance(w[1]) / link_len).sqrt();
                    push_cable_ribbon(&mut buf, &sag_polyline_3d(top(w[0]), top(w[1]), CABLE_SAG_SAMPLES, sag), half_w, col);
                }
                let (p3a, q3) = (top(p), top(q));
                let m = p3a.lerp(q3, 0.5);
                push_cable_ribbon(&mut buf, &sag_polyline_3d(p3a, p3a.lerp(m, 0.68), CABLE_SAG_SAMPLES, sag_link), half_w, col);
                push_cable_ribbon(&mut buf, &sag_polyline_3d(q3, q3.lerp(m, 0.68), CABLE_SAG_SAMPLES, sag_link), half_w, col);
            } else {
                for w in run.windows(2) {
                    let sag = sag_link * (w[0].distance(w[1]) / link_len).sqrt();
                    push_cable_ribbon(&mut buf, &sag_polyline_3d(top(w[0]), top(w[1]), CABLE_SAG_SAMPLES, sag), half_w, col);
                }
            }
        }
    }
    if let Some(presentation) = presentation.as_deref() {
        let preview = shade([0.95, 0.85, 0.4], 1.0, 0.55);
        for &(head, tail, voltage) in &presentation.preview_segments {
            push_pole(&mut buf, field.as_ref(), head, voltage);
            push_pole(&mut buf, field.as_ref(), tail, voltage);
            let ga = field.surface_max_around(head)
                + pole_height_3d(voltage) * field.units_per_metre.max(0.25) * 0.92;
            let gb = field.surface_max_around(tail)
                + pole_height_3d(voltage) * field.units_per_metre.max(0.25) * 0.92;
            let pts = sag_polyline_3d(
                p3(head.x, head.y, ga),
                p3(tail.x, tail.y, gb),
                CABLE_SAG_SAMPLES,
                sag_amount_3d(voltage, false) * field.units_per_metre.max(0.25),
            );
            push_cable_ribbon(&mut buf, &pts, 0.04, preview);
        }
    }

    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable =
        !buf.is_empty() && crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, buf.into_mesh());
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
                commands
                    .entity(e)
                    .try_insert((Mesh3d(mesh), MeshMaterial3d(material.clone()), vis));
            } else {
                commands
                    .entity(e)
                    .try_insert((MeshMaterial3d(material.clone()), vis));
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((
                        PixelWorldPowerLayer,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        vis,
                        layer(),
                        Pickable::IGNORE,
                    ))
                    .id(),
            );
        }
    }
}
