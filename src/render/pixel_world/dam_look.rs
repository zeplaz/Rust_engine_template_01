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
/// Fall (m) between the water above and below a breach below which no curtain draws: the
/// reservoir has drained to tailwater and the river just runs through the gap.
pub const CURTAIN_MIN_DROP_M: f32 = 1.0;

/// Lip and foot (display heights) of the fall through one breach column, or `None` when there
/// is no fall. The lip is the upstream water surface (it pours over whatever is left of the
/// column), the foot the downstream water or the ground.
#[must_use]
pub fn breach_fall(up_water: f32, down_water: f32, ground: f32, upm: f32) -> Option<(f32, f32)> {
    if !up_water.is_finite() {
        return None;
    }
    let lip = up_water;
    let foot = if down_water.is_finite() { down_water.max(ground) } else { ground };
    (lip - foot > CURTAIN_MIN_DROP_M * upm.max(1e-6)).then_some((lip, foot))
}

/// Where a dam's powerhouse stands (tiles on the dam's own axes, see `DamTurn`; display heights): hall `x0..x1`, its downstream wall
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
pub fn powerhouse_frame(dam_tiles: &[IVec2], downstream: IVec2, field: &PixelWorldTerrainField, integrity: f32) -> Option<PowerhouseFrame> {
    let tiles = crate::construction::dam_powerhouse_tiles(dam_tiles, downstream);
    let turn = crate::construction::DamTurn::new(downstream);
    let (first, last) = (turn.tile_to_dam(*tiles.first()?), turn.tile_to_dam(*tiles.last()?));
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

/// Water colours: white foam at the lip and the toe, blue-white through the fall.
const FOAM: [f32; 3] = [0.93, 0.96, 0.98];
const FALL: [f32; 3] = [0.56, 0.70, 0.84];

fn water_rgba(foam: f32, alpha: f32) -> [f32; 4] {
    let f = foam.clamp(0.0, 1.0);
    [FALL[0] + (FOAM[0] - FALL[0]) * f, FALL[1] + (FOAM[1] - FALL[1]) * f, FALL[2] + (FOAM[2] - FALL[2]) * f, alpha]
}

/// One flat water ribbon along `path` (widths `w`, sideways in the horizontal plane): a jet seen
/// from above. Foam fades in toward the end where it hits the tailwater; `phase` runs the streaks.
fn push_water_ribbon(buf: &mut MeshBuf, path: &[Vec3], w: &[f32], phase: f32, alpha: f32) {
    let n = path.len();
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (path[i], path[i + 1]);
        let dir = (b - a).normalize_or_zero();
        let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(dir).normalize_or(Vec3::Y);
        let s = i as f32 / (n - 1).max(1) as f32;
        let streak = 0.8 + 0.2 * ((s * 3.0 - phase) * std::f32::consts::TAU).sin();
        let c = water_rgba(s * s, alpha * streak);
        let (wa, wb) = (w[i], w[i + 1]);
        buf.quad([a - side * wa, a + side * wa, b + side * wb, b - side * wb], up, [Vec2::ZERO; 4], c);
    }
}

/// Contiguous runs of notch columns on one dam face: `(x0, x1, y_face, top, ground)`, tile units
/// and display heights (top / ground averaged over the run).
#[must_use]
pub fn notch_runs(notches: &[(f32, f32, f32, f32)]) -> Vec<(f32, f32, f32, f32, f32)> {
    let mut cols: Vec<(f32, f32, f32, f32)> = notches.to_vec();
    cols.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    let mut out: Vec<(f32, f32, f32, f32, f32, usize)> = Vec::new();
    for (x, y, top, ground) in cols {
        match out.last_mut() {
            Some(r) if (r.2 - y).abs() < 1e-3 && x - 0.5 <= r.1 + 1e-3 => {
                r.1 = x + 0.5;
                r.3 += top;
                r.4 += ground;
                r.5 += 1;
            }
            _ => out.push((x - 0.5, x + 0.5, y, top, ground, 1)),
        }
    }
    out.into_iter().map(|(x0, x1, y, t, g, n)| (x0, x1, y, t / n as f32, g / n as f32)).collect()
}

/// Steps across a curtain (tiles): streak strips this wide.
const CURTAIN_STRIP: f32 = 0.25;

/// A water curtain over a breach run: over the lip, down the downstream face, a foam apron out
/// over the toe. One continuous sheet (strips across for streaks), normals from its own slope.
fn push_curtain(buf: &mut MeshBuf, run: (f32, f32, f32, f32, f32), k: f32, phase: f32) {
    let (x0, x1, y_face, top, ground) = run;
    let drop = (top - ground).max(0.05);
    // Profile (along y, height) with a foam amount per point.
    let prof: [(f32, f32, f32); 6] = [
        (y_face + 0.35, top + 0.04, 0.6),
        (y_face - 0.05, top - 0.02, 0.9),
        (y_face - 0.25, top - drop * 0.45, 0.35),
        (y_face - 0.45, ground + drop * 0.12, 0.5),
        (y_face - 0.6, ground + 0.04, 1.0),
        (y_face - 0.7 - 1.3 * k, ground + 0.02, 0.85),
    ];
    let strips = ((x1 - x0) / CURTAIN_STRIP).ceil().max(1.0) as usize;
    let sw = (x1 - x0) / strips as f32;
    for j in 0..strips {
        let (xa, xb) = (x0 + j as f32 * sw, x0 + (j + 1) as f32 * sw);
        // Per-strip streak: a band that runs down the fall.
        let jitter = ((j as f32 * 12.9898).sin() * 43_758.547).fract().abs();
        for i in 0..prof.len() - 1 {
            let (ya, ha, fa) = prof[i];
            let (yb, hb, fb) = prof[i + 1];
            let s = (i as f32 + 0.5) / prof.len() as f32;
            let run = 0.82 + 0.18 * ((s * 2.0 + jitter - phase) * std::f32::consts::TAU).sin();
            let last = i == prof.len() - 2;
            let alpha = if last { 0.55 } else { 0.78 } * run;
            let along = Vec3::new(0.0, hb - ha, -(yb - ya));
            let n = along.cross(Vec3::X).normalize_or(Vec3::Y);
            let n = if n.y < 0.0 { -n } else { n };
            let (ca, cb) = (water_rgba(fa, alpha), water_rgba(fb, alpha));
            let base = buf.positions.len() as u32;
            for (p, c) in [(p3(xa, ya, ha), ca), (p3(xb, ya, ha), ca), (p3(xb, yb, hb), cb), (p3(xa, yb, hb), cb)] {
                buf.positions.push(p.to_array());
                buf.normals.push(n.to_array());
                buf.uvs.push([0.0, 0.0]);
                buf.colors.push(c);
            }
            buf.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// Water leaving a dam this frame (world mesh): mouth jets, curtains through breach runs.
#[must_use]
pub fn build_dam_water(
    frame: Option<&PowerhouseFrame>,
    flows: &SurfaceWaterVisualFrame,
    notches: &[(f32, f32, f32, f32)],
    t_s: f32,
) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let phase = (t_s * 0.8).fract();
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
                let path: Vec<Vec3> = (0..=6)
                    .map(|k| {
                        let s = k as f32 / 6.0;
                        p3(cx, f.y_down - s * len, (y0 - 0.3 * s * s).max(f.ground + 0.03))
                    })
                    .collect();
                push_water_ribbon(&mut buf, &path, &w, phase, 0.7);
            }
        }
    }
    let fall_q = (flows.breach_flow_m3s + flows.overtopping_flow_m3s + flows.spillway_flow_m3s).max(0.0);
    if fall_q > 1.0 {
        let k = (fall_q / FALL_FULL_FLOW_M3S).sqrt().clamp(0.15, 1.0);
        for run in notch_runs(notches) {
            push_curtain(&mut buf, run, k, phase);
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
    mask: Option<Res<'w, super::DestructionMaskBook>>,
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
                .then(|| powerhouse_frame(&fp.tiles, dam.downstream, field, dam.powerhouse_integrity_01))
                .flatten();
            // On the dam's own axes: the river runs toward −y.
            let turn = crate::construction::DamTurn::new(dam.downstream);
            let own: Vec<IVec2> = fp.tiles.iter().map(|t| turn.tile_to_dam(*t)).collect();
            let y_face = own.iter().map(|t| t.y).min().unwrap_or(0) as f32;
            let y_back = own.iter().map(|t| t.y).max().unwrap_or(0);
            let index = |x: i32, y: i32| {
                let t = turn.tile_to_map(IVec2::new(x, y));
                field.index(t.x, t.y)
            };
            let water = |x: i32, y: i32| index(x, y).map_or(f32::NEG_INFINITY, |k| field.water[k]);
            // A collapsed dam is gone (the site layer draws no columns, the water runs over the
            // bed and the water sheet draws it): no curtain falls from where its crest was.
            let collapsed = dam.damage_stage == crate::construction::DestructibleDamageStage::Collapsed;
            let destroyed = |t: &IVec2| {
                let t = turn.tile_to_map(*t);
                view.mask.as_deref().is_some_and(|m| m.cell(t.x, t.y) >= super::MASK_DESTROYED)
            };
            let notches: Vec<(f32, f32, f32, f32)> = own
                .iter()
                .zip(&dam.column_integrity)
                .filter(|_| !collapsed)
                .filter(|(t, _)| t.y as f32 == y_face && !destroyed(t))
                .filter_map(|(t, i)| {
                    let frac = crate::construction::dam_column_crest_fraction(*i);
                    if frac >= NOTCH_FRAC {
                        return None;
                    }
                    let ground = index(t.x, t.y).map_or(lo, |k| field.ground[k]);
                    // Upstream of the dam's back face, downstream of its front face.
                    let (up, down) = (water(t.x, y_back + 1), water(t.x, t.y - 1));
                    let (lip, foot) = breach_fall(up, down, ground, field.units_per_metre)?;
                    Some((t.x as f32 + 0.5, y_face, lip, foot))
                })
                .collect();
            let falls = build_dam_water(frame.as_ref(), flows, &notches, view.time.elapsed_secs());
            buf.append(falls.turned(turn));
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
    fn a_drowned_breach_draws_no_curtain() {
        let upm = 1.0 / 16.0;
        // Full pool 20 m over a dry toe: a fall from the pool surface.
        let (lip, foot) = breach_fall(30.0 * upm, f32::NEG_INFINITY, 10.0 * upm, upm).unwrap();
        assert!((lip - 30.0 * upm).abs() < 1e-6 && (foot - 10.0 * upm).abs() < 1e-6);
        // Drained to tailwater: the river runs level through the gap.
        assert!(breach_fall(21.0 * upm, 20.6 * upm, 10.0 * upm, upm).is_none());
        // No water above the breach: nothing pours.
        assert!(breach_fall(f32::NEG_INFINITY, 20.0 * upm, 10.0 * upm, upm).is_none());
    }

    #[test]
    fn breach_columns_merge_into_one_curtain_per_run() {
        // Columns x 10..13 and 20 on face y = 5: two runs.
        let n: Vec<(f32, f32, f32, f32)> =
            [10.5, 11.5, 12.5, 13.5, 20.5].iter().map(|x| (*x, 5.0, 3.0, 1.0)).collect();
        let runs = notch_runs(&n);
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].0, runs[0].1), (10.0, 14.0));
        assert_eq!((runs[1].0, runs[1].1), (20.0, 21.0));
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
