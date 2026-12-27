//! Formation members in the 3D view (VPART-3D): one body per living member, with a turret that
//! follows [`Formation::aim`], recoil while it fires and wheels that roll. Display only.
//!
//! Each kind and faction shares one set of meshes, so a turning turret moves a transform and
//! uploads nothing. Far out the front overlay draws the formation symbol, on the same zoom gate.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::instance_cull::GroundCullRect;
use super::layers::{layer, p3, pixel_world_on, road_height_at};
use super::roads::PixelWorldRoadSurface;
use super::terrain::MeshBuf;
use crate::combat::{member_heading, CombatClock, Formation, FormationMember, LostParts, MemberDamage, UnitKind, VehiclePart};
use crate::gui::WorldPresentationMode;
use crate::presentation::formation_turrets::{bearing_of, turn_toward, wanted_bearing, TURN_RAD_PER_S};
use crate::presentation::formation_view::{body_edge_tiles, body_family, living_member_set};
use crate::presentation::vehicle_voxel_mesher::DamageLook;
use crate::presentation::{
    MovingPart, VehicleMeshState, VehicleRoleTable, VehicleVoxelMesh, VehicleVoxelMeshCatalog, FORMATION_VEHICLE_PX_MIN,
};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const HULL_TURN_RAD_PER_S: f32 = 2.5;
/// How fast a body catches up with its tile. The simulation moves members a whole tile at a time.
const FOLLOW_PER_S: f32 = 5.0;
/// Farther than this (tiles) a body jumps instead of sliding.
const JUMP_TILES: f32 = 4.0;
/// Artillery raises its gun this far to fire (radians).
const ARTILLERY_PITCH: f32 = 0.6;
const RECOIL_M: f32 = 0.4;
/// Sim seconds between the shots shown. Combat resolves fire as a rate, not as single shots.
const SHOT_EVERY_S: f32 = 4.0;
/// How strongly the faction colour covers the paint.
const FACTION_MIX: f32 = 0.5;

#[derive(Component)]
pub(crate) struct MilitaryBody;

/// DR-4: whose look a body's meshes were built for, published so the dump can hold it against the
/// member's formation. Stamped only when the meshes are built or swapped.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShownLook {
    pub(crate) member: Entity,
    pub(crate) kind: UnitKind,
    pub(crate) faction_slot: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyPart {
    Hull,
    Axle(u32, bool),
    Missile(u8),
    Turret,
    Gun,
}

/// One pitch of shoe movement, shared by both sides and all vehicles of a kind.
struct Belt {
    frames: Vec<Handle<Mesh>>,
    pitch: f32,
    offset: f32,
    face: f32,
}

// Top run travels towards +X. The lower run cancels forward motion at the ground.
fn belt_point(straight: f32, radius: f32, distance: f32) -> (Vec2, Vec2) {
    let half = straight + TAU * 0.5 * radius;
    let s = distance.rem_euclid(2. * half);
    let sign = if s < half { 1. } else { -1. };
    let u = s % half;
    let (sin, cos) = ((u - straight).max(0.) / radius).sin_cos();
    (sign * Vec2::new(u.min(straight) - straight * 0.5 + radius * sin, radius * cos),
     sign * Vec2::new(cos, -sin))
}

impl Belt {
    fn phase(&self, metres: f32) -> usize {
        ((metres.rem_euclid(self.pitch) / self.pitch * self.frames.len() as f32).round() as usize) % self.frames.len()
    }

    fn new(m: &VehicleVoxelMesh, meshes: &mut Assets<Mesh>) -> Self {
        let t = m.tracks.as_ref().unwrap();
        let group = m.group(MovingPart::Track { left: true }).unwrap();
        let face = m.positions[group.vertices.clone()].iter().map(|p| p[2].abs()).fold(0., f32::max) + 0.003;
        let radius = t.height_m * 0.5;
        let straight = (t.run_length_m - t.height_m).max(0.);
        let length = 2. * straight + TAU * radius;
        let count = (length / 0.22).round().clamp(8., 256.) as usize;
        let pitch = length / count as f32;
        let frames = (0..16).map(|frame| {
            let mut buf = MeshBuf::default();
            for i in 0..count {
                let (p, dir) = belt_point(straight, radius, (i as f32 + frame as f32 / 16.) * pitch);
                let a = dir * pitch.min(radius) * 0.31;
                let b = dir.perp() * radius * 0.16;
                let c = p + Vec2::Y * group.pivot.y;
                let corners = [c-a, c-a-b, c+a-b, c+a].map(|v| {
                    Vec3::new(v.x, v.y.clamp(m.ground_contact_y, m.ground_contact_y + t.height_m), 0.)
                });
                buf.quad(corners, Vec3::Z, [Vec2::ZERO; 4],
                         [0.17, 0.16, 0.13, 1.]);
            }
            // An evenly spaced bolt pattern repeats at the same phase boundary as the shoes.
            let wheels = t.road_wheels.max(1);
            let span = t.run_length_m * 0.8;
            let step = span / (wheels - 1).max(1) as f32;
            let diameter = (t.height_m * 0.72).min(step * 0.93);
            let bolts = (TAU * diameter * 0.5 / pitch).round().max(3.);
            for i in 0..wheels {
                let x = if wheels == 1 { 0. } else { i as f32 * step - span * 0.5 };
                let hub = Vec2::new(x, m.ground_contact_y + t.height_m * 0.43);
                for j in 0..bolts as usize {
                    let d = Vec2::from_angle(TAU * (j as f32 - frame as f32 / 16.) / bolts);
                    let c = hub + d * diameter * 0.18;
                    let a = d * diameter * 0.045;
                    let b = a.perp();
                    buf.quad([c-a-b, c+a-b, c+a+b, c-a+b].map(|v| v.extend(0.)), Vec3::Z,
                             [Vec2::ZERO; 4], [0.028, 0.032, 0.025, 1.]);
                }
            }
            meshes.add(buf.into_mesh())
        }).collect();
        Self { frames, pitch, offset: t.track_width_m, face }
    }
}

/// Meshes and measures shared by every member of one kind, faction and visible damage.
struct BodyLook {
    parts: Vec<(BodyPart, Handle<Mesh>)>,
    length_m: f32,
}

/// What one drawn body shows now. The simulation never reads it.
struct Body {
    refitted: bool,
    root: Entity,
    parts: Vec<(BodyPart, Entity)>,
    /// Damage its meshes show.
    damage: DamageLook,
    pos: Vec2,
    /// Compass bearings: 0 up the map, clockwise.
    hull: f32,
    turret: f32,
    pitch: f32,
    rolled_m: f32,
    turned: f32,
    shoes: [Option<(Entity, usize)>; 2],
    fired_s: f32,
}

#[derive(Default)]
pub(crate) struct MilitaryLayerState {
    looks: HashMap<(UnitKind, bool, u8, DamageLook), BodyLook>,
    belts: HashMap<(UnitKind, bool), Belt>,
    bodies: HashMap<Entity, Body>,
    material: Option<Handle<StandardMaterial>>,
}

/// What the 3D view reads to place bodies.
#[derive(SystemParam)]
pub(crate) struct MilitaryViewCtx<'w, 's> {
    magazines: Query<'w, 's, &'static crate::combat::MissilePackage>,
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    road: Res<'w, PixelWorldRoadSurface>,
    catalog: Res<'w, VehicleVoxelMeshCatalog>,
    roles: Res<'w, VehicleRoleTable>,
    clock: Option<Res<'w, CombatClock>>,
    time: Res<'w, Time>,
}

/// Paint with the faction colour mixed in, and simple light from above.
fn painted(paint: [f32; 4], normal: [f32; 3], slot: u8) -> [f32; 4] {
    let f = crate::render::faction_color(slot);
    let f = Color::srgb(f[0], f[1], f[2]).to_linear();
    let light = if normal[1] > 0.5 { 1.0 } else { 0.6 + 0.2 * normal[2].abs() };
    let mix = |c: f32, f: f32| (c + (f - c) * FACTION_MIX) * light;
    [mix(paint[0], f.red), mix(paint[1], f.green), mix(paint[2], f.blue), 1.0]
}

/// Cut a vehicle mesh into the pieces that move on their own.
fn split_body(mesh: &VehicleVoxelMesh, slot: u8) -> Vec<(BodyPart, MeshBuf)> {
    let mut owner = vec![BodyPart::Hull; mesh.positions.len()];
    for g in &mesh.groups {
        let part = match g.part {
            MovingPart::Wheel { axle, left } => BodyPart::Axle(axle, left),
            MovingPart::Turret => BodyPart::Turret,
            MovingPart::Gun => BodyPart::Gun,
            MovingPart::Track { .. } => BodyPart::Hull,
            // Drawn at rest; those on the house still turn with it.
            MovingPart::Implement(_) if g.joint.is_some_and(|j| j.on_house) => {
                g.joint.and_then(|j| j.rack_slot).map_or(BodyPart::Turret, BodyPart::Missile)
            }
            MovingPart::Implement(_) => BodyPart::Hull,
        };
        owner[g.vertices.clone()].fill(part);
    }
    let mut out: Vec<(BodyPart, MeshBuf)> = Vec::new();
    let mut at = vec![0u32; mesh.positions.len()];
    for (i, part) in owner.iter().enumerate() {
        let k = out.iter().position(|(p, _)| p == part).unwrap_or_else(|| {
            out.push((*part, MeshBuf::default()));
            out.len() - 1
        });
        let buf = &mut out[k].1;
        at[i] = buf.positions.len() as u32;
        buf.positions.push(mesh.positions[i]);
        buf.normals.push(mesh.normals[i]);
        buf.uvs.push([0.0, 0.0]);
        buf.colors.push(painted(mesh.colors[i], mesh.normals[i], slot));
    }
    // Every quad lies in one part, so its first corner says which.
    for i in &mesh.indices {
        let part = owner[*i as usize];
        if let Some((_, buf)) = out.iter_mut().find(|(p, _)| *p == part) {
            buf.indices.push(at[*i as usize]);
        }
    }
    out
}

/// A box soldier 1.8 m tall, or a plain box for a vehicle whose mesh is missing.
fn plain_body(kind: UnitKind, slot: u8) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let paint = |c: [f32; 4]| (painted(c, [0.0, 1.0, 0.0], slot), painted(c, [0.0, 0.0, 1.0], slot));
    let mut add = |lo: [f32; 3], hi: [f32; 3], c: [f32; 4]| {
        let (top, side) = paint(c);
        buf.open_box(Vec3::from(lo), Vec3::from(hi), top, side);
    };
    if kind == UnitKind::Infantry {
        add([-0.15, 0.0, -0.22], [0.15, 0.8, 0.22], [0.10, 0.11, 0.08, 1.0]);
        add([-0.2, 0.8, -0.3], [0.2, 1.45, 0.3], [0.20, 0.24, 0.14, 1.0]);
        add([-0.14, 1.45, -0.14], [0.14, 1.8, 0.14], [0.16, 0.19, 0.12, 1.0]);
    } else {
        add([-3.0, 0.0, -1.4], [3.0, 2.2, 1.4], [0.20, 0.24, 0.14, 1.0]);
    }
    buf
}

fn body_look(
    kind: UnitKind,
    slot: u8,
    damage: DamageLook,
    vehicle: Option<&VehicleVoxelMesh>,
    meshes: &mut Assets<Mesh>,
) -> BodyLook {
    let parts = vehicle.map_or_else(|| vec![(BodyPart::Hull, plain_body(kind, slot))], |m| split_body(m, slot));
    let length = |buf: &MeshBuf| {
        let xs = || buf.positions.iter().map(|p| p[0]);
        xs().fold(f32::MIN, f32::max) - xs().fold(f32::MAX, f32::min)
    };
    // A figure is measured by its height, a vehicle by its hull.
    let length_m = if kind == UnitKind::Infantry { 1.8 } else { length(&parts[0].1).max(1.0) };
    // Measured whole, so a thrown track does not rescale the body. Damage keeps the same pieces.
    let parts = match vehicle {
        Some(m) if damage.any() => split_body(&m.damaged(damage), slot),
        _ => parts,
    };
    BodyLook { parts: parts.into_iter().map(|(p, b)| (p, meshes.add(b.into_mesh()))).collect(), length_m }
}

/// Where the gun sits in its recoil, in metres back, `t` seconds into its firing cycle.
fn recoil_m(t: f32) -> f32 {
    let t = t.rem_euclid(SHOT_EVERY_S);
    if t < 0.1 { RECOIL_M * t / 0.1 } else { (RECOIL_M * (1.0 - (t - 0.1) / 0.6)).max(0.0) }
}

/// Pose of one part inside the body, in vehicle metres.
fn part_transform(part: BodyPart, mesh: Option<&VehicleVoxelMesh>, body: &Body, firing: bool) -> Transform {
    let Some(mesh) = mesh else { return Transform::IDENTITY };
    // The mesh turns its nose left for a positive yaw, bearings run clockwise.
    let yaw = body.hull - body.turret;
    match part {
        BodyPart::Hull => Transform::IDENTITY,
        BodyPart::Turret | BodyPart::Missile(_) => mesh.part_pose(MovingPart::Turret, yaw, 0.0),
        BodyPart::Gun => {
            let back = if firing { recoil_m(body.fired_s) } else { 0.0 };
            mesh.part_pose(MovingPart::Gun, yaw, body.pitch) * Transform::from_xyz(-back, 0.0, 0.0)
        }
        BodyPart::Axle(axle, left) => mesh.group(MovingPart::Wheel { axle, left }).map_or(Transform::IDENTITY, |g| {
            let hub = Vec3::new(g.pivot.x, g.pivot.y, 0.0);
            let turn = Quat::from_rotation_z(-(body.rolled_m - body.turned * g.pivot.z) / (g.pivot.y - mesh.ground_contact_y).max(0.1));
            Transform::from_translation(hub - turn * hub).with_rotation(turn)
        }),
    }
}

/// Keep one 3D body per living member on screen, posed from published combat state.
pub(crate) fn sync_pixel_world_military(
    mut commands: Commands,
    ctx: MilitaryViewCtx,
    formations: Query<&Formation>,
    members: Query<(Entity, &FormationMember, Option<&MemberDamage>)>,
    mut transforms: Query<&mut Transform, With<MilitaryBody>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<MilitaryLayerState>,
) {
    let state = &mut *state;
    let px = ctx.cam.px_per_tile;
    let near = pixel_world_on(&ctx.mode, &ctx.cam, &ctx.field) && px >= FORMATION_VEHICLE_PX_MIN;
    let cull = GroundCullRect::from_camera(&ctx.cam, 4.0);
    let mut shown: HashSet<Entity> = HashSet::new();
    if near {
        let living = living_member_set(&formations, &members);
        shown.extend(members.iter().filter_map(|(e, m, _)| {
            (living.contains(&e.to_bits()) && cull.contains_point(m.tile.as_vec2() + Vec2::splat(0.5))).then_some(e)
        }));
    }
    state.bodies.retain(|member, body| {
        let keep = shown.contains(member);
        if !keep {
            commands.entity(body.root).try_despawn();
        }
        keep
    });
    if shown.is_empty() {
        return;
    }

    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();
    let dt = if ctx.clock.as_deref().is_some_and(|c| c.dt_s <= 0.) { 0. } else { ctx.time.delta_secs() };
    let sim_dt = ctx.clock.as_deref().map_or(0.0, |c| c.dt_s);
    let across = 1.0 / TILE_METRES_GAMEPLAY.max(1e-3);
    let up = ctx.field.units_per_metre.max(1e-4);

    for (e, member, damage) in &members {
        let Ok(f) = formations.get(member.formation) else { continue };
        if !shown.contains(&e) {
            continue;
        }
        let lost = damage.map_or(LostParts::default(), |d| d.lost);
        let shows = DamageLook::from(lost).mesh_key();
        let mesh = body_family(f.kind, &ctx.roles).and_then(|id| {
            if f.refitted {
                if let Some(m) = ctx.catalog.get(&format!("{id}_refit"), VehicleMeshState::Empty) {
                    return Some(m);
                }
            }
            ctx.catalog.get(id, VehicleMeshState::Empty)
        });
        if state.bodies.get(&e).is_some_and(|b| b.refitted != f.refitted) {
            let old = state.bodies.remove(&e).unwrap();
            commands.entity(old.root).try_despawn();
        }
        let look = state
            .looks
            .entry((f.kind, f.refitted, f.faction_slot, shows))
            .or_insert_with(|| body_look(f.kind, f.faction_slot, shows, mesh, &mut meshes));
        let goal = member.tile.as_vec2() + Vec2::splat(0.5);
        let heading = bearing_of(member_heading(f, member, damage)).unwrap_or(0.0).rem_euclid(TAU);
        let firing = f.aim.is_some() && !lost.has(VehiclePart::Gun);
        let pitch = if firing && f.kind == UnitKind::Artillery { ARTILLERY_PITCH } else { 0.0 };

        let fresh = !state.bodies.contains_key(&e);
        let stamp = ShownLook { member: e, kind: f.kind, faction_slot: f.faction_slot };
        let body = state.bodies.entry(e).or_insert_with(|| {
            // A body that comes into view in mid-fight already points at its enemy.
            let root = commands
                .spawn((MilitaryBody, stamp, Transform::default(), Visibility::Inherited, Name::new("formation_member_3d")))
                .id();
            let parts = look.parts.iter().map(|(part, mesh)| {
                let id = commands
                    .spawn((
                        MilitaryBody,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::default(),
                        layer(),
                        Pickable::IGNORE,
                        ChildOf(root),
                    ))
                    .id();
                (*part, id)
            });
            Body {
                refitted: f.refitted,
                parts: parts.collect(),
                root,
                damage: shows,
                pos: goal,
                hull: heading,
                turret: wanted_bearing(f, member, damage, heading).rem_euclid(TAU),
                pitch,
                rolled_m: 0.0,
                turned: 0.0,
                shoes: [None; 2],
                // Members do not all fire at once.
                fired_s: (e.to_bits() % 7) as f32 * SHOT_EVERY_S / 7.0,
            }
        });

        if body.damage != shows {
            body.damage = shows;
            commands.entity(body.root).insert(stamp);
            for ((_, id), (_, mesh)) in body.parts.iter().zip(&look.parts) {
                commands.entity(*id).insert(Mesh3d(mesh.clone()));
            }
        }

        let grow = body_edge_tiles(look.length_m, px) / (look.length_m * across);
        let previous = body.hull;
        let before = body.pos;
        let gap = goal - body.pos;
        body.pos = if gap.length() > JUMP_TILES { goal } else { body.pos + gap * (1.0 - (-FOLLOW_PER_S * dt).exp()) };
        let moved = body.pos - before;
        body.hull = turn_toward(body.hull, heading, HULL_TURN_RAD_PER_S * dt);
        if gap.length() <= JUMP_TILES {
            let delta = body.hull - previous;
            let turn = delta.sin().atan2(delta.cos());
            let mid = previous + turn * 0.5;
            body.rolled_m += moved.dot(Vec2::new(mid.sin(), mid.cos())) / (across * grow);
            body.turned += turn;
        }
        if let Some(m) = mesh.filter(|m| m.tracks.is_some() && m.group(MovingPart::Track { left: true }).is_some()) {
            let belt = state.belts.entry((f.kind, f.refitted)).or_insert_with(|| Belt::new(m, &mut meshes));
            for (i, broken) in [shows.left, shows.right].into_iter().enumerate() {
                let shoe = &mut body.shoes[i];
                if broken {
                    if let Some((id, _)) = shoe.take() { commands.entity(id).try_despawn(); }
                    continue;
                }
                let sign = if i == 0 { -1. } else { 1. };
                let phase = belt.phase(body.rolled_m - sign * belt.offset * body.turned);
                match shoe {
                    Some((id, old)) if *old != phase => {
                        commands.entity(*id).insert(Mesh3d(belt.frames[phase].clone()));
                        *old = phase;
                    }
                    None => {
                        let id = commands.spawn((
                            Mesh3d(belt.frames[phase].clone()), MeshMaterial3d(material.clone()),
                            Transform::from_xyz(0., 0., sign * belt.face), layer(), Pickable::IGNORE, ChildOf(body.root),
                        )).id();
                        *shoe = Some((id, phase));
                    }
                    _ => {}
                }
            }
        }
        let step = TURN_RAD_PER_S * sim_dt;
        body.turret = if lost.has(VehiclePart::Turret) {
            body.hull
        } else {
            turn_toward(body.turret, wanted_bearing(f, member, damage, body.hull), step)
        };
        body.pitch += (pitch - body.pitch).clamp(-step, step);
        body.fired_s = (body.fired_s + sim_dt).rem_euclid(SHOT_EVERY_S);

        let base = ctx.road.deck_height_at(body.pos).unwrap_or_else(|| road_height_at(&ctx.field, body.pos));
        // Small on screen, a body keeps a readable size but never fills its neighbour's tile.
        let contact = mesh.map_or(0.0, |m| m.ground_contact_y);
        let root = Transform {
            translation: p3(body.pos.x, body.pos.y, base - contact * up * grow),
            rotation: Quat::from_rotation_y(FRAC_PI_2 - body.hull),
            scale: Vec3::new(across, up, across) * grow,
        };
        let mut put = |id: Entity, want: Transform| {
            if fresh {
                commands.entity(id).insert(want);
            } else if let Ok(mut t) = transforms.get_mut(id) {
                t.set_if_neq(want);
            }
        };
        put(body.root, root);
        for (part, id) in &body.parts {
            let mut pose = part_transform(*part, mesh, body, firing);
            if let BodyPart::Missile(index) = *part {
                let rounds = ctx.magazines.get(member.formation)
                    .map_or(0, |pkg| pkg.count(crate::combat::MissileClass::SamShort));
                // Interleave the two vehicles so a launch removes exactly one round.
                let ordinal = u32::from(index) * u32::from(crate::combat::member_count_for_kind(f.kind))
                    + u32::from(member.slot_id);
                if ordinal >= rounds {
                    pose.scale = Vec3::ZERO;
                }
            }
            put(*id, pose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::field::NO_WATER;
    use super::*;
    use crate::combat::{slot_offset_for, OverwatchRole};
    use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;
    use crate::presentation::vehicle_voxel_mesher::bake_vehicle_voxel_meshes;

    #[test]
    fn endless_belt_reverses_at_ground_and_closes_without_a_jump() {
        let half = 4. + FRAC_PI_2;
        for s in [0., 0.3, 2., 4., 4.8] {
            let (p, d) = belt_point(4., 0.5, s);
            let (q, e) = belt_point(4., 0.5, s - half);
            assert!((p + q).length() < 1e-5 && (d + e).length() < 1e-5);
            assert!((belt_point(4., 0.5, s + half * 2.).0 - p).length() < 1e-5);
        }
        assert_eq!(belt_point(4., 0.5, half + 1.).1, Vec2::NEG_X);
    }

    const KINDS: [UnitKind; 7] = [
        UnitKind::Infantry,
        UnitKind::Mechanized,
        UnitKind::Armor,
        UnitKind::Artillery,
        UnitKind::Recon,
        UnitKind::Engineer,
        UnitKind::AirDefense,
    ];

    fn app(kind: UnitKind) -> (App, Entity) {
        let mut app = App::new();
        let mut field = PixelWorldTerrainField::default();
        field.width = 32;
        field.height = 32;
        field.ground = vec![0.0; 32 * 32];
        field.water = vec![NO_WATER; 32 * 32];
        field.units_per_metre = 1.0 / TILE_METRES_GAMEPLAY;
        app.insert_resource(field)
            .insert_resource(WorldPresentationMode { kind: crate::gui::WorldPresentationKind::PixelWorld3D })
            .insert_resource(PixelWorldCameraFrame {
                active: true,
                px_per_tile: 40.0,
                ground_max: Vec2::splat(32.0),
                ..default()
            })
            .insert_resource(bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry()))
            .init_resource::<VehicleRoleTable>()
            .init_resource::<PixelWorldRoadSurface>()
            .init_resource::<CombatClock>()
            .init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, sync_pixel_world_military);
        let f = app.world_mut().spawn(Formation::new(0, kind, IVec2::new(10, 10))).id();
        for slot in 0..crate::combat::member_count_for_kind(kind) {
            let offset = slot_offset_for(slot);
            app.world_mut().spawn(FormationMember {
                formation: f,
                slot_id: slot,
                slot_offset: offset,
                tile: IVec2::new(10, 10) + offset,
                overwatch: OverwatchRole::Cover,
            });
        }
        (app, f)
    }

    fn tick(app: &mut App, dt: f32) {
        app.world_mut().resource_mut::<CombatClock>().dt_s = dt;
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.2));
        app.update();
    }

    /// Roots and drawn pieces.
    fn drawn(app: &mut App) -> (usize, usize) {
        let mut q = app.world_mut().query_filtered::<Has<Mesh3d>, With<MilitaryBody>>();
        let rows: Vec<bool> = q.iter(app.world()).collect();
        (rows.iter().filter(|m| !**m).count(), rows.iter().filter(|m| **m).count())
    }

    #[test]
    fn mobile_rack_shows_exactly_the_rounds_left_after_fire_and_resupply() {
        use crate::combat::{MissileClass, MissilePackage};
        let (mut app, f) = app(UnitKind::AirDefense);
        for n in [8, 7, 3, 0, 0, 2, 8] {
            app.world_mut().entity_mut(f).insert(MissilePackage::with_count(MissileClass::SamShort, n));
            tick(&mut app, 0.1);
            let w = app.world_mut();
            let visible = w.query_filtered::<&Transform, (With<MilitaryBody>, With<Mesh3d>)>()
                .iter(w).filter(|t| t.scale != Vec3::ZERO).count();
            // Two tracked vehicles, each with a hull, turret and gun.
            assert_eq!(visible, 6 + n as usize);
        }
    }

    #[test]
    fn every_kind_shows_its_living_members_near_and_nothing_far() {
        for kind in KINDS {
            let (mut app, f) = app(kind);
            tick(&mut app, 0.0);
            let full = usize::from(crate::combat::member_count_for_kind(kind));
            assert_eq!(drawn(&mut app).0, full, "{kind:?}");
            assert_eq!(drawn(&mut app).1 > full, kind != UnitKind::Infantry, "{kind:?} has moving parts");
            app.world_mut().get_mut::<Formation>(f).unwrap().strength = 0.3;
            tick(&mut app, 0.0);
            let left = usize::from(crate::combat::visible_body_count(kind, 0.3));
            assert_eq!(drawn(&mut app).0, left, "{kind:?} losses");
            app.world_mut().resource_mut::<PixelWorldCameraFrame>().px_per_tile = FORMATION_VEHICLE_PX_MIN - 0.1;
            tick(&mut app, 0.0);
            assert_eq!(drawn(&mut app), (0, 0), "{kind:?} far out");
        }
    }

    /// Direction each gun points on the map, from the drawn transforms.
    fn gun_direction(app: &mut App, body: &str) -> Vec<Vec2> {
        let catalog = bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry());
        let mesh = catalog.get(body, VehicleMeshState::Empty).unwrap();
        let muzzle = mesh.muzzle(0.0, 0.0).unwrap();
        let gun = mesh.group(MovingPart::Gun).unwrap();
        let mut q = app.world_mut().query::<(&Transform, &Mesh3d, &ChildOf)>();
        let guns: Vec<(Transform, Entity)> = q
            .iter(app.world())
            .filter(|(_, m, _)| {
                let drawn = app.world().resource::<Assets<Mesh>>().get(&m.0).unwrap();
                let at = drawn.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|p| p.as_float3());
                at == Some(&mesh.positions[gun.vertices.clone()])
            })
            .map(|(t, _, p)| (*t, p.parent()))
            .collect();
        guns.iter()
            .map(|(t, root)| {
                let world = *app.world().get::<Transform>(*root).unwrap() * *t;
                let d = world.transform_point(muzzle) - world.transform_point(gun.pivot);
                Vec2::new(d.x, -d.z).normalize()
            })
            .collect()
    }

    #[test]
    fn tank_guns_swing_to_the_enemy_in_sim_time() {
        let (mut app, f) = app(UnitKind::Armor);
        tick(&mut app, 0.0);
        let ahead = gun_direction(&mut app, "mbt_01");
        assert_eq!(ahead.len(), 3);
        app.world_mut().get_mut::<Formation>(f).unwrap().aim = Some(IVec2::new(10, -400));
        tick(&mut app, 0.0);
        for (a, b) in ahead.iter().zip(gun_direction(&mut app, "mbt_01")) {
            assert!((*a - b).length() < 1e-3, "paused");
        }
        for _ in 0..6 {
            tick(&mut app, 1.0);
        }
        for d in gun_direction(&mut app, "mbt_01") {
            assert!((d - Vec2::NEG_Y).length() < 0.05, "down the map: {d}");
        }
    }

    #[test]
    fn a_jammed_turret_points_where_the_hull_does() {
        let (mut app, f) = app(UnitKind::Armor);
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::Turret);
        let mut q = app.world_mut().query_filtered::<Entity, With<FormationMember>>();
        let all: Vec<Entity> = q.iter(app.world()).collect();
        for m in all {
            app.world_mut().entity_mut(m).insert(MemberDamage { lost, stuck_heading: Some(Vec2::X), ..default() });
        }
        app.world_mut().get_mut::<Formation>(f).unwrap().aim = Some(IVec2::new(10, 400));
        for _ in 0..5 {
            tick(&mut app, 1.0);
        }
        let guns = gun_direction(&mut app, "mbt_01");
        assert_eq!(guns.len(), 3);
        for d in guns {
            assert!((d - Vec2::X).length() < 1e-3, "{d}");
        }
    }

    #[test]
    fn cut_pieces_make_the_whole_vehicle_and_carry_the_faction() {
        let catalog = bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry());
        let roles = VehicleRoleTable::default();
        for kind in KINDS {
            let Some(mesh) = body_family(kind, &roles).and_then(|id| catalog.get(id, VehicleMeshState::Empty)) else { continue };
            let parts = split_body(mesh, 0);
            assert_eq!(parts[0].0, BodyPart::Hull, "{kind:?}");
            assert_eq!(parts.iter().map(|p| p.1.positions.len()).sum::<usize>(), mesh.positions.len());
            assert_eq!(parts.iter().map(|p| p.1.indices.len()).sum::<usize>(), mesh.indices.len());
            for (part, buf) in &parts {
                assert!(buf.indices.iter().all(|i| (*i as usize) < buf.positions.len()), "{kind:?} {part:?}");
            }
            assert_ne!(parts[0].1.colors, split_body(mesh, 1)[0].1.colors, "{kind:?} factions look alike");
        }
    }

    #[test]
    fn a_lost_part_swaps_that_body_to_damaged_meshes_until_repaired() {
        let (mut app, _) = app(UnitKind::Armor);
        tick(&mut app, 0.0);
        let meshes = |app: &mut App| {
            let mut q = app.world_mut().query_filtered::<(Entity, &Mesh3d), With<MilitaryBody>>();
            let mut rows: Vec<(Entity, AssetId<Mesh>)> = q.iter(app.world()).map(|(e, m)| (e, m.0.id())).collect();
            rows.sort_by_key(|(e, _)| e.to_bits());
            rows
        };
        let whole = meshes(&mut app);
        let mut q = app.world_mut().query_filtered::<Entity, With<FormationMember>>();
        let member = q.iter(app.world()).next().unwrap();
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::LeftSide);
        app.world_mut().entity_mut(member).insert(MemberDamage { lost, ..default() });
        tick(&mut app, 0.0);
        let broken = meshes(&mut app);
        assert_eq!(broken.len(), whole.len(), "same pieces");
        let swapped = broken.iter().zip(&whole).filter(|(a, b)| a.1 != b.1).count();
        assert!(swapped > 0 && swapped <= whole.len() / 3, "one body of three: {swapped}");
        app.world_mut().entity_mut(member).remove::<MemberDamage>();
        tick(&mut app, 0.0);
        assert_eq!(meshes(&mut app), whole, "repaired");
    }

    #[test]
    fn a_gun_kicks_back_and_settles() {
        assert_eq!(recoil_m(0.0), 0.0);
        assert!((recoil_m(0.1) - RECOIL_M).abs() < 1e-4);
        assert!(recoil_m(0.4) > 0.0 && recoil_m(0.4) < RECOIL_M);
        assert_eq!(recoil_m(2.0), 0.0);
    }

    #[test]
    fn wheels_roll_with_the_ground_they_cover() {
        let catalog = bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry());
        let mesh = catalog.get("recon_01", VehicleMeshState::Empty).unwrap();
        let hub = mesh.group(MovingPart::Wheel { axle: 0, left: true }).unwrap().pivot;
        let radius = hub.y - mesh.ground_contact_y;
        let mut body = Body {
            root: Entity::PLACEHOLDER,
            parts: vec![],
            damage: DamageLook::default(),
            pos: Vec2::ZERO,
            hull: 0.0,
            turret: 0.0,
            pitch: 0.0,
            refitted: false,
            rolled_m: radius * FRAC_PI_2,
            turned: 0.0,
            shoes: [None; 2],
            fired_s: 0.0,
        };
        let pose = part_transform(BodyPart::Axle(0, true), Some(mesh), &body, false);
        assert!((pose.transform_point(hub) - hub).length() < 1e-4, "the hub stays put");
        let top = pose.transform_point(hub + Vec3::Y * radius);
        assert!((top - (hub + Vec3::X * radius)).length() < 1e-3, "a quarter turn forward: {top}");
        body.rolled_m = 0.0;
        assert_eq!(part_transform(BodyPart::Axle(0, true), Some(mesh), &body, false), Transform::IDENTITY);
    }
}
