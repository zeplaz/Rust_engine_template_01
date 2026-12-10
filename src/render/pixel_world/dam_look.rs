//! Hydro dam look in the voxel view: round penstocks from the dam face into the powerhouse,
//! outlet mouths on its downstream wall, and the water you see leave the dam — turbine / outlet
//! jets from the mouths and falls through a breach notch, sized by the sim's flows
//! ([`SurfaceWaterVisualFrame`]). The solid parts are stamped into the site mesh
//! ([`push_powerhouse_pipes`]); the water is its own translucent layer
//! ([`sync_pixel_world_dam_jets`]), rebuilt each frame so the streaks run.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, p3, pixel_world_on, site_vertical_extent};
use super::terrain::MeshBuf;
use crate::construction::DamBody;
use crate::gui::WorldPresentationMode;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};
use crate::systems::water::SurfaceWaterVisualFrame;

/// Turbine units (penstock + mouth) on a powerhouse.
pub const POWERHOUSE_UNITS: usize = 3;
/// Sides of a drawn pipe / mouth (octagon reads round at map zoom).
const PIPE_SIDES: usize = 8;
const PENSTOCK_R: f32 = 0.16;
const MOUTH_R: f32 = 0.2;
/// Flow (m³/s) through one mouth that draws a full-length jet.
const JET_FULL_FLOW_M3S: f32 = 40.0;
/// Longest jet (tiles) out of a mouth.
const JET_MAX_TILES: f32 = 2.6;
/// Breach / overtopping flow (m³/s) that draws a full-width fall through a notch.
const FALL_FULL_FLOW_M3S: f32 = 400.0;
/// A dam column below this crest fraction is a notch water pours through.
const NOTCH_FRAC: f32 = 0.7;

/// Where a dam's powerhouse stands (tile XY, display heights): hall `x0..x1`, its downstream wall
/// at `y_down`, its back on the dam face at `y_dam`; one entry per unit in `units_x`.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerhouseFrame {
    pub x0: f32,
    pub x1: f32,
    pub y_down: f32,
    pub y_dam: f32,
    pub ground: f32,
    pub roof: f32,
    pub units_x: Vec<f32>,
}

/// The powerhouse frame for a dam (same cells as `dam_powerhouse_tiles`, same hall height the
/// site mesh draws).
#[must_use]
pub fn powerhouse_frame(dam_tiles: &[IVec2], field: &PixelWorldTerrainField, integrity: f32) -> Option<PowerhouseFrame> {
    let tiles = crate::construction::dam_powerhouse_tiles(dam_tiles);
    let (first, last) = (tiles.first()?, tiles.last()?);
    let (x0, x1) = (first.x as f32, last.x as f32 + 1.0);
    let ground = tiles
        .iter()
        .filter_map(|t| field.index(t.x, t.y).map(|i| field.ground[i]))
        .fold(f32::INFINITY, f32::min);
    let ground = if ground.is_finite() { ground } else { field.min_h };
    let k = integrity.clamp(0.0, 1.0);
    let roof = ground + 1.1 * (0.35 + 0.65 * k);
    let w = x1 - x0;
    let units_x = (0..POWERHOUSE_UNITS).map(|n| x0 + w * (0.2 + 0.3 * n as f32)).collect();
    Some(PowerhouseFrame { x0, x1, y_down: first.y as f32, y_dam: first.y as f32 + 1.0, ground, roof, units_x })
}

/// An open-ended round pipe (octagonal prism) from `a` to `b` (world), radius `r`, with end caps.
pub fn push_pipe(buf: &mut MeshBuf, a: Vec3, b: Vec3, r: f32, side: [f32; 4], cap: [f32; 4]) {
    let axis = (b - a).normalize_or_zero();
    if axis == Vec3::ZERO {
        return;
    }
    let u = axis.any_orthonormal_vector();
    let v = axis.cross(u);
    let ring = |c: Vec3, k: usize| {
        let t = std::f32::consts::TAU * k as f32 / PIPE_SIDES as f32;
        c + (u * t.cos() + v * t.sin()) * r
    };
    for k in 0..PIPE_SIDES {
        let (p0, p1) = (ring(a, k), ring(a, k + 1));
        let (q0, q1) = (ring(b, k), ring(b, k + 1));
        let n = ((p0 + p1) * 0.5 - a).normalize_or_zero();
        buf.quad([p0, p1, q1, q0], n, [Vec2::ZERO; 4], side);
    }
    push_disc(buf, a, -axis, r, cap);
    push_disc(buf, b, axis, r, cap);
}

/// A flat round disc (octagon) at `c` facing `n`, radius `r`.
pub fn push_disc(buf: &mut MeshBuf, c: Vec3, n: Vec3, r: f32, colour: [f32; 4]) {
    let n = n.normalize_or_zero();
    if n == Vec3::ZERO {
        return;
    }
    let u = n.any_orthonormal_vector();
    let v = n.cross(u);
    let at = |k: usize| {
        let t = std::f32::consts::TAU * k as f32 / PIPE_SIDES as f32;
        c + (u * t.cos() + v * t.sin()) * r
    };
    for k in 0..PIPE_SIDES {
        buf.quad([c, at(k), at(k + 1), c], n, [Vec2::ZERO; 4], colour);
    }
}

/// Penstocks (round, from high on the dam face down into the hall roof) and the outlet mouths on
/// the hall's downstream wall. Drawn while the hall stands (integrity over a half).
pub fn push_powerhouse_pipes(buf: &mut MeshBuf, f: &PowerhouseFrame, dam_top: f32, dim: f32, integrity: f32) {
    if integrity <= 0.5 {
        return;
    }
    let steel = |k: f32| [0.40 * dim * k, 0.42 * dim * k, 0.45 * dim * k, 1.0];
    let mouth = [0.05, 0.06, 0.07, 1.0];
    let intake = (dam_top - 0.25).max(f.roof + 0.3);
    for &x in &f.units_x {
        let cx = x + 0.15;
        let a = p3(cx, f.y_dam + 0.55, intake);
        let b = p3(cx, f.y_dam - 0.35, f.roof + PENSTOCK_R);
        push_pipe(buf, a, b, PENSTOCK_R, steel(1.0), steel(0.8));
        // Outlet mouth (draft tube) low on the downstream wall, a hair proud of it.
        let m = p3(cx, f.y_down - 0.01, f.ground + 0.35);
        push_disc(buf, m, p3(0.0, -1.0, 0.0), MOUTH_R, mouth);
    }
}

/// Jet length (tiles) out of one mouth carrying `q_m3s`.
#[must_use]
pub fn jet_length_tiles(q_m3s: f32) -> f32 {
    if q_m3s <= 0.5 {
        return 0.0;
    }
    (0.35 + (q_m3s / JET_FULL_FLOW_M3S).sqrt() * (JET_MAX_TILES - 0.35)).min(JET_MAX_TILES)
}

/// One translucent water ribbon (a vertical and a flat strip, crossed) along `path`, widths
/// `w`, streaked by `phase` (0..1, the flow's run).
fn push_water_ribbon(buf: &mut MeshBuf, path: &[Vec3], w: &[f32], phase: f32, alpha: f32) {
    for i in 0..path.len().saturating_sub(1) {
        let (a, b) = (path[i], path[i + 1]);
        let dir = (b - a).normalize_or_zero();
        let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(dir).normalize_or(Vec3::Y);
        let s = i as f32 / path.len().max(2) as f32;
        let streak = 0.55 + 0.45 * ((s * 3.0 - phase) * std::f32::consts::TAU).sin().abs();
        let c = [0.82, 0.9, 0.96, alpha * streak * (1.0 - 0.5 * s)];
        for off in [side, up] {
            let (wa, wb) = (w[i], w[i + 1]);
            buf.quad([a - off * wa, a + off * wa, b + off * wb, b - off * wb], up, [Vec2::ZERO; 4], c);
        }
    }
}

/// Water leaving a dam this frame (world mesh): mouth jets, notch falls.
#[must_use]
pub fn build_dam_water(
    frame: Option<&PowerhouseFrame>,
    flows: &SurfaceWaterVisualFrame,
    notches: &[(f32, f32, f32, f32)],
    t_s: f32,
) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let phase = (t_s * 1.6).fract();
    if let Some(f) = frame {
        let q = (flows.turbine_flow_m3s + flows.outlet_flow_m3s + flows.mid_outlet_flow_m3s).max(0.0)
            / f.units_x.len().max(1) as f32;
        let len = jet_length_tiles(q);
        if len > 0.0 {
            for &x in &f.units_x {
                let cx = x + 0.15;
                let y0 = f.ground + 0.35;
                // Out level from the mouth, then down to the tailwater: a short ballistic arc.
                let w: Vec<f32> = (0..=6).map(|k| MOUTH_R * (1.0 + 1.4 * k as f32 / 6.0)).collect();
                // Each point stays its own half-width above the toe so the crossed ribbon never
                // dips into the ground.
                let path: Vec<Vec3> = (0..=6)
                    .map(|k| {
                        let s = k as f32 / 6.0;
                        p3(cx, f.y_down - s * len, (y0 - 0.3 * s * s).max(f.ground + w[k] + 0.02))
                    })
                    .collect();
                push_water_ribbon(&mut buf, &path, &w, phase, 0.7);
            }
        }
    }
    let fall_q = (flows.breach_flow_m3s + flows.overtopping_flow_m3s + flows.spillway_flow_m3s).max(0.0);
    if fall_q > 1.0 {
        let k = (fall_q / FALL_FULL_FLOW_M3S).sqrt().clamp(0.15, 1.0);
        for &(x, y_face, top, ground) in notches {
            // Over the lip of the notch, down the downstream face, out across the toe.
            let path = [
                p3(x, y_face + 0.4, top + 0.05),
                p3(x, y_face - 0.1, top - 0.1),
                p3(x, y_face - 0.35, (top + ground) * 0.5),
                p3(x, y_face - 0.6, ground + 0.05),
                p3(x, y_face - 0.6 - 1.4 * k, ground + 0.03),
            ];
            let w = [0.45 * k, 0.48 * k, 0.5 * k, 0.6 * k, 0.75 * k];
            push_water_ribbon(&mut buf, &path, &w, phase, 0.8);
        }
    }
    buf
}

/// View inputs of the dam water layer (pixel-world view domain).
#[derive(SystemParam)]
pub(crate) struct DamWaterView<'w> {
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    time: Res<'w, Time>,
}

#[derive(Component)]
pub struct PixelWorldDamWaterLayer;

#[derive(Default)]
pub(crate) struct DamWaterLayerState {
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

/// The water leaving each built hydro dam: jets from the powerhouse mouths and falls through a
/// breach notch, as wide and long as the sim's flows (reads the water visual frame only).
pub(crate) fn sync_pixel_world_dam_jets(
    mut commands: Commands,
    view: DamWaterView,
    flows: Option<Res<SurfaceWaterVisualFrame>>,
    dams: Query<(&PlannedSite, &ConstructionSite, &SiteFootprint, &DamBody)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<DamWaterLayerState>,
) {
    let on = pixel_world_on(&view.mode, &view.cam, &view.field);
    let mut buf = MeshBuf::default();
    if let (true, Some(flows)) = (on, flows.as_deref()) {
        let field = view.field.as_ref();
        for (planned, site, fp, dam) in &dams {
            if site.phase == SiteConstructionPhase::UnderConstruction || fp.tiles.is_empty() {
                continue;
            }
            let Some((lo, hi)) = site_vertical_extent(planned, site, 1.0, fp.tiles.iter(), field) else {
                continue;
            };
            let frame = (dam.powerhouse && dam.powerhouse_integrity_01 > 0.5)
                .then(|| powerhouse_frame(&fp.tiles, field, dam.powerhouse_integrity_01))
                .flatten();
            let y_face = fp.tiles.iter().map(|t| t.y).min().unwrap_or(0) as f32;
            let notches: Vec<(f32, f32, f32, f32)> = fp
                .tiles
                .iter()
                .zip(&dam.column_integrity)
                .filter(|(t, _)| t.y as f32 == y_face)
                .filter_map(|(t, i)| {
                    let frac = crate::construction::dam_column_crest_fraction(*i);
                    let ground = field.index(t.x, t.y).map_or(lo, |k| field.ground[k]);
                    (frac < NOTCH_FRAC).then_some((t.x as f32 + 0.5, y_face, lo + (hi - lo) * frac, ground))
                })
                .collect();
            buf.append(build_dam_water(frame.as_ref(), flows, &notches, view.time.elapsed_secs()));
        }
    }
    if buf.is_empty() {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        return;
    }
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();
    let mesh = buf.into_mesh();
    match (state.entity, state.mesh.as_ref().filter(|h| meshes.contains(*h))) {
        (Some(e), Some(h)) => {
            let _ = meshes.insert(h, mesh);
            commands.entity(e).try_insert(Visibility::Inherited);
        }
        _ => {
            let h = meshes.add(mesh);
            if let Some(e) = state.entity.take() {
                commands.entity(e).despawn();
            }
            state.entity = Some(
                commands
                    .spawn((
                        PixelWorldDamWaterLayer,
                        Mesh3d(h.clone()),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        Visibility::Inherited,
                        layer(),
                        Pickable::IGNORE,
                    ))
                    .id(),
            );
            state.mesh = Some(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> PowerhouseFrame {
        PowerhouseFrame { x0: 10.0, x1: 14.0, y_down: 4.0, y_dam: 5.0, ground: 1.0, roof: 2.1, units_x: vec![10.8, 12.0, 13.2] }
    }

    #[test]
    fn jets_grow_with_flow_and_stop_without_it() {
        assert_eq!(jet_length_tiles(0.0), 0.0);
        assert!(jet_length_tiles(5.0) < jet_length_tiles(40.0));
        assert!(jet_length_tiles(4000.0) <= JET_MAX_TILES);
        let still = SurfaceWaterVisualFrame::default();
        assert!(build_dam_water(Some(&frame()), &still, &[], 0.0).is_empty(), "no flow, no jets");
        let running = SurfaceWaterVisualFrame { turbine_flow_m3s: 40.0, ..Default::default() };
        let buf = build_dam_water(Some(&frame()), &running, &[], 0.0);
        assert!(!buf.is_empty());
        // Jets leave downstream (tile y below the wall = world +z) and never sink under the toe.
        for p in &buf.positions {
            assert!(-p[2] <= 4.0 + 0.3, "jet behind the wall at y {}", -p[2]);
            assert!(p[1] >= 1.0 - 0.3, "jet under the ground at h {}", p[1]);
        }
    }

    #[test]
    fn a_breach_notch_pours_only_while_water_runs_through_it() {
        let notch = [(20.5, 6.0, 2.0, 0.5)];
        assert!(build_dam_water(None, &SurfaceWaterVisualFrame::default(), &notch, 0.0).is_empty());
        let breach = SurfaceWaterVisualFrame { breach_flow_m3s: 600.0, ..Default::default() };
        assert!(!build_dam_water(None, &breach, &notch, 0.0).is_empty());
    }

    #[test]
    fn penstocks_and_mouths_only_on_a_standing_hall() {
        let mut ok = MeshBuf::default();
        push_powerhouse_pipes(&mut ok, &frame(), 4.0, 1.0, 1.0);
        assert!(!ok.is_empty());
        let mut wrecked = MeshBuf::default();
        push_powerhouse_pipes(&mut wrecked, &frame(), 4.0, 1.0, 0.3);
        assert!(wrecked.is_empty());
    }
}
