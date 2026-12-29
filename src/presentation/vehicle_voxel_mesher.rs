//! PLAN-3D-UNITS-v1 **U-1** — in-engine voxel mesher from `vehicle_grammar_v1`.
//!
//! Builds one deterministic mesh per family × [`VehicleMeshState`] at load.
//! Presentation-only: never writes sim. U-2 will instance these meshes.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};

use crate::combat::{LostParts, VehiclePart};
use crate::economy::logistics::orders::TruckDamage;
use crate::presentation::vehicle_grammar::{
    chamfer_keeps, chamfer_problem, BoxPart, Chamfer, ColorSlot, PartId, SocketName, StatePalette,
    VehicleGrammar, VehicleGrammarRegistry, VehicleGrammarRegistryRes, VehicleMeshState, HOUSE_PARENT,
};

/// What a run of quads in a vehicle mesh belongs to. Anything not listed is the fixed hull.
/// `left` is the vehicle's left when it faces +X (the -Z side).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MovingPart {
    Wheel { axle: u32, left: bool },
    Track { left: bool },
    Turret,
    Gun,
    /// Index into the vehicle file's `implements`.
    Implement(u8),
}

/// How an implement turns about Z. `pivot` is given with every implement at angle 0; radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImplementJoint {
    pub parent: Option<u8>,
    /// It, or what it hangs on, sits on the turret part.
    pub on_house: bool,
    /// Studio missile_N fittings map to removable visual rounds on the turret.
    pub rack_slot: Option<u8>,
    pub pivot: Vec3,
    pub rest: f32,
    pub range: [f32; 2],
}

/// One moving part: its vertices in the shared mesh and the point it turns about.
/// Four vertices and six indices make a quad, so the index run follows from the vertex run.
#[derive(Clone, Debug, PartialEq)]
pub struct MovingGroup {
    pub part: MovingPart,
    pub vertices: std::ops::Range<usize>,
    /// Where it turns in the mesh at rest.
    pub pivot: Vec3,
    /// Set for implements only.
    pub joint: Option<ImplementJoint>,
}

/// Tyre gone: what is left of the wheel, as a share of its size.
const BARE_RIM_SCALE: f32 = 0.5;
const BARE_METAL: [f32; 4] = [0.35, 0.35, 0.37, 1.0];
/// A thrown track lies flat: its thickness and how far it sits out from the vehicle (metres).
const THROWN_TRACK_THICK_M: f32 = 0.1;
const THROWN_TRACK_OUT_M: f32 = 0.5;
/// Sides of a tyre, and of the smaller road wheels and gun barrels. Multiples of four, so a wheel has
/// a corner right at the bottom and stands on the ground.
const TYRE_SIDES: usize = 20;
const SMALL_ROUND_SIDES: usize = 8;
/// Steps in each round end of a track belt, and the vertices the whole belt makes.
const BELT_END_STEPS: usize = 4;
const BELT_VERTICES: usize = prism_quads(2 * (BELT_END_STEPS + 1)) * 4;
/// How far road wheels stand out of the belt, both sides together (metres).
const ROAD_WHEEL_PROUD_M: f32 = 0.04;
/// Share of its length a thrown track trails behind.
const THROWN_TRACK_BACK: f32 = 0.3;
/// Most a lost gun hangs (radians).
const GUN_DROOP: f32 = 0.15;

/// Lost parts as a vehicle body shows them, copied from the simulation's records.
/// The default is a whole vehicle, so a repaired one looks like new.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamageLook {
    pub engine: bool,
    /// Track or tyres of one side.
    pub left: bool,
    pub right: bool,
    pub turret: bool,
    pub gun: bool,
}

impl DamageLook {
    /// Far out, one mark says that something is broken.
    #[must_use]
    pub fn any(self) -> bool {
        self != Self::default()
    }

    /// The part of the look that changes geometry: key damaged meshes by this.
    /// An engine only smokes and a jammed turret only stops turning.
    #[must_use]
    pub fn mesh_key(self) -> Self {
        Self { engine: false, turret: false, ..self }
    }
}

impl From<LostParts> for DamageLook {
    fn from(lost: LostParts) -> Self {
        Self {
            engine: lost.has(VehiclePart::Engine),
            left: lost.has(VehiclePart::LeftSide),
            right: lost.has(VehiclePart::RightSide),
            turret: lost.has(VehiclePart::Turret),
            gun: lost.has(VehiclePart::Gun),
        }
    }
}

impl From<&TruckDamage> for DamageLook {
    fn from(d: &TruckDamage) -> Self {
        Self { engine: d.engine, left: d.left_tyres, right: d.right_tyres, ..Self::default() }
    }
}

/// CPU mesh produced by the grammar mesher (instancing-ready in U-2).
#[derive(Clone, Debug)]
pub struct VehicleVoxelMesh {
    pub family_id: String,
    pub tracks: Option<super::vehicle_grammar::TracksSpec>,
    pub state: VehicleMeshState,
    pub seed: u64,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Sockets active for this state (subset + grammar transforms).
    pub sockets: Vec<(SocketName, [f32; 3])>,
    /// Parts that move on their own. At rest they make the plain mesh.
    pub groups: Vec<MovingGroup>,
    pub ground_contact_y: f32,
    /// Stable hash of geometry + seed (same seed ⇒ same hash across runs).
    pub mesh_hash: u64,
}

impl VehicleVoxelMesh {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    #[must_use]
    pub fn group(&self, part: MovingPart) -> Option<&MovingGroup> {
        self.groups.iter().find(|g| g.part == part)
    }

    /// Where a point fixed to `part` goes with the turret turned `yaw` and the gun raised `pitch`
    /// (radians). Positive yaw turns the nose to the left, positive pitch lifts the muzzle.
    /// The gun turns with the turret, as do implements on the house. Hull and running gear stay put.
    #[must_use]
    pub fn part_pose(&self, part: MovingPart, yaw: f32, pitch: f32) -> Transform {
        self.pose_with(part, yaw, pitch, &[])
    }

    /// [`Self::part_pose`] with implement angles (radians, in vehicle file order), each held to its
    /// range and measured against what it hangs on. A missing angle means rest.
    #[must_use]
    pub fn pose_with(&self, part: MovingPart, yaw: f32, pitch: f32, angles: &[f32]) -> Transform {
        let turret = self
            .group(MovingPart::Turret)
            .map_or(Transform::IDENTITY, |g| turn_about(g.pivot, Quat::from_rotation_y(yaw)));
        match part {
            MovingPart::Turret => turret,
            MovingPart::Gun => self.group(MovingPart::Gun).map_or(turret, |g| {
                turret * turn_about(g.pivot, Quat::from_rotation_z(pitch))
            }),
            MovingPart::Implement(index) => {
                let Some(joint) = self.group(part).and_then(|g| g.joint) else {
                    return Transform::IDENTITY;
                };
                let house = if joint.on_house { turret } else { Transform::IDENTITY };
                let now = self.chain(index, |i, j| {
                    angles.get(usize::from(i)).copied().map_or(j.rest, |a| a.clamp(j.range[0], j.range[1]))
                });
                let rest = self.chain(index, |_, j| j.rest);
                if now == rest {
                    return house;
                }
                // The mesh is already at rest: undo that, then turn to the angles asked for.
                let back = rest.rotation.inverse();
                house * now * Transform::from_translation(-(back * rest.translation)).with_rotation(back)
            }
            MovingPart::Wheel { .. } | MovingPart::Track { .. } => Transform::IDENTITY,
        }
    }

    /// The turn of implement `index` and all it hangs on, from angle 0.
    fn chain(&self, index: u8, angle: impl Fn(u8, ImplementJoint) -> f32) -> Transform {
        let mut pose = Transform::IDENTITY;
        let mut next = Some(index);
        while let Some(i) = next {
            let Some(joint) = self.group(MovingPart::Implement(i)).and_then(|g| g.joint) else {
                break;
            };
            pose = turn_about(joint.pivot, Quat::from_rotation_z(angle(i, joint))) * pose;
            next = joint.parent;
        }
        pose
    }

    /// Vertex positions and normals with the turret and gun posed.
    #[must_use]
    pub fn posed(&self, yaw: f32, pitch: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        self.posed_with(yaw, pitch, &[])
    }

    /// [`Self::posed`] with implement angles, as in [`Self::pose_with`].
    #[must_use]
    pub fn posed_with(&self, yaw: f32, pitch: f32, angles: &[f32]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        let (mut positions, mut normals) = (self.positions.clone(), self.normals.clone());
        for g in &self.groups {
            let pose = self.pose_with(g.part, yaw, pitch, angles);
            if pose == Transform::IDENTITY {
                continue;
            }
            for i in g.vertices.clone() {
                positions[i] = pose.transform_point(Vec3::from_array(positions[i])).to_array();
                normals[i] = (pose.rotation * Vec3::from_array(normals[i])).to_array();
            }
        }
        (positions, normals)
    }

    /// The gun's muzzle with the turret and gun posed.
    #[must_use]
    pub fn muzzle(&self, yaw: f32, pitch: f32) -> Option<Vec3> {
        let (_, at) = self.sockets.iter().find(|(n, _)| *n == SocketName::Muzzle)?;
        Some(self.part_pose(MovingPart::Gun, yaw, pitch).transform_point(Vec3::from_array(*at)))
    }

    /// Where a working machine raises dust: the work tip, carried by the last implement.
    #[must_use]
    pub fn work_tip(&self, yaw: f32, angles: &[f32]) -> Option<Vec3> {
        let (_, at) = self.sockets.iter().find(|(n, _)| *n == SocketName::WorkTip)?;
        let pose = self.last_implement().map_or(Transform::IDENTITY, |i| {
            self.pose_with(MovingPart::Implement(i), yaw, 0.0, angles)
        });
        Some(pose.transform_point(Vec3::from_array(*at)))
    }

    fn last_implement(&self) -> Option<u8> {
        self.groups.iter().rev().find_map(|g| match g.part {
            MovingPart::Implement(i) => Some(i),
            _ => None,
        })
    }

    /// This mesh with its lost parts shown: bare rims, a thrown track, a hanging gun.
    /// Vertices, groups and pivots keep their places in the lists, so posing works as before.
    /// A wreck is returned as it is.
    #[must_use]
    pub fn damaged(&self, look: DamageLook) -> Self {
        let mut out = self.clone();
        let look = look.mesh_key();
        if !look.any() || self.state == VehicleMeshState::Wreck {
            return out;
        }
        let lost_side = |left: bool| if left { look.left } else { look.right };
        for g in &self.groups {
            match g.part {
                MovingPart::Wheel { left, .. } if lost_side(left) => {
                    let scale = Vec3::new(BARE_RIM_SCALE, BARE_RIM_SCALE, 1.0);
                    for i in g.vertices.clone() {
                        let at = Vec3::from_array(self.positions[i]);
                        out.positions[i] = (g.pivot + (at - g.pivot) * scale).to_array();
                        out.colors[i] = BARE_METAL;
                    }
                }
                MovingPart::Track { left } if lost_side(left) => {
                    // The first shape of the group is the belt, the rest are road wheels.
                    let belt = g.vertices.start..g.vertices.start + BELT_VERTICES;
                    let span = |axis: usize| {
                        belt.clone().map(|i| self.positions[i][axis]).fold(
                            (f32::MAX, f32::MIN),
                            |(lo, hi), v| (lo.min(v), hi.max(v)),
                        )
                    };
                    let ((back, front), (low, high)) = (span(0), span(1));
                    let flat = THROWN_TRACK_THICK_M / (high - low).max(THROWN_TRACK_THICK_M);
                    let outward = if left { -THROWN_TRACK_OUT_M } else { THROWN_TRACK_OUT_M };
                    for i in belt.clone() {
                        let p = &mut out.positions[i];
                        p[0] -= (front - back) * THROWN_TRACK_BACK;
                        p[1] = self.ground_contact_y + (p[1] - low) * flat;
                        p[2] += outward;
                    }
                    out.colors[belt.end..g.vertices.end].fill(BARE_METAL);
                }
                MovingPart::Gun if look.gun => {
                    let (lift, angle) = self.gun_droop(g);
                    let droop = Quat::from_rotation_z(-angle);
                    let hang = |at: [f32; 3]| {
                        (g.pivot + Vec3::Y * lift + droop * (Vec3::from_array(at) - g.pivot)).to_array()
                    };
                    for i in g.vertices.clone() {
                        out.positions[i] = hang(self.positions[i]);
                        out.normals[i] = (droop * Vec3::from_array(self.normals[i])).to_array();
                    }
                    for (name, at) in &mut out.sockets {
                        if *name == SocketName::Muzzle {
                            *at = hang(*at);
                        }
                    }
                }
                _ => {}
            }
        }
        out.mesh_hash = hash_mesh(out.seed, out.state, &out.positions, &out.indices, &out.colors);
        out
    }

    /// Highest point and front end of the fixed hull ahead of the turret.
    fn front_deck(&self) -> Option<(f32, f32)> {
        let turret = self.group(MovingPart::Turret)?;
        let ahead = turret.vertices.clone().map(|i| self.positions[i][0]).fold(f32::MIN, f32::max);
        (0..self.positions.len())
            .filter(|i| self.positions[*i][0] > ahead && !self.groups.iter().any(|g| g.vertices.contains(i)))
            .map(|i| (self.positions[i][1], self.positions[i][0]))
            .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
    }

    /// How a lost gun hangs, as (lift, angle). The barrel comes off its mount up to the turret
    /// roof and slopes from there, no steeper than keeps it off the front deck.
    fn gun_droop(&self, gun: &MovingGroup) -> (f32, f32) {
        let over = |range: &std::ops::Range<usize>, axis: usize, pick: fn(f32, f32) -> f32, start: f32| {
            range.clone().map(|i| self.positions[i][axis]).fold(start, pick)
        };
        let bottom = over(&gun.vertices, 1, f32::min, f32::MAX);
        let tip = over(&gun.vertices, 0, f32::max, f32::MIN);
        let roof = self
            .group(MovingPart::Turret)
            .map_or(bottom, |t| over(&t.vertices, 1, f32::max, f32::MIN));
        let lift = (roof - bottom).max(0.0);
        let angle = self.front_deck().map_or(GUN_DROOP, |(deck, front)| {
            let reach = (tip.min(front) - gun.pivot.x).max(0.1);
            ((bottom + lift - deck).max(0.0) / reach).atan().min(GUN_DROOP)
        });
        (lift, angle)
    }

    /// Where a lost engine smokes, in vehicle metres. `None` while the engine works.
    #[must_use]
    pub fn engine_smoke(&self, look: DamageLook) -> Option<Vec3> {
        let (_, at) = self.sockets.iter().find(|(n, _)| *n == SocketName::SmokeExhaust)?;
        look.engine.then(|| Vec3::from_array(*at))
    }

    #[must_use]
    pub fn into_bevy_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// All family × state meshes baked once at Startup.
#[derive(Resource, Debug, Default)]
pub struct VehicleVoxelMeshCatalog {
    pub by_key: HashMap<(String, VehicleMeshState), VehicleVoxelMesh>,
    pub bake_errors: Vec<String>,
}

impl VehicleVoxelMeshCatalog {
    #[must_use]
    pub fn get(&self, family: &str, state: VehicleMeshState) -> Option<&VehicleVoxelMesh> {
        self.by_key.get(&(family.to_string(), state))
    }
}

#[derive(Default)]
struct MeshAccum {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    groups: Vec<MovingGroup>,
}

impl MeshAccum {
    /// Record everything added since vertex `from` as one moving part.
    fn moving(&mut self, part: MovingPart, from: usize, pivot: Vec3) {
        let vertices = from..self.positions.len();
        self.groups.push(MovingGroup { part, vertices, pivot, joint: None });
    }

    fn solid_box(&mut self, center: Vec3, size: Vec3, color: [f32; 4], bend: f32) {
        let (lo, hi) = bent_bounds(center, size, bend);
        let uv_n = |n: Vec3| n;
        let corners = |y0: f32, y1: f32| {
            [
                Vec3::new(lo.x, y1, lo.z),
                Vec3::new(hi.x, y1, lo.z),
                Vec3::new(hi.x, y1, hi.z),
                Vec3::new(lo.x, y1, hi.z),
                Vec3::new(lo.x, y0, lo.z),
                Vec3::new(hi.x, y0, lo.z),
                Vec3::new(hi.x, y0, hi.z),
                Vec3::new(lo.x, y0, hi.z),
            ]
        };
        let c = corners(lo.y, hi.y);
        // top, bottom, +z, -z, +x, -x
        self.quad([c[0], c[1], c[2], c[3]], uv_n(Vec3::Y), color);
        self.quad([c[7], c[6], c[5], c[4]], uv_n(Vec3::NEG_Y), color);
        self.quad([c[3], c[2], c[6], c[7]], uv_n(Vec3::Z), color);
        self.quad([c[1], c[0], c[4], c[5]], uv_n(Vec3::NEG_Z), color);
        self.quad([c[1], c[5], c[6], c[2]], uv_n(Vec3::X), color);
        self.quad([c[0], c[3], c[7], c[4]], uv_n(Vec3::NEG_X), color);
    }

    /// Voxel faces of a chamfered box. Unchamfered parts keep [`Self::solid_box`].
    fn solid_chamfered_box(
        &mut self,
        center: Vec3,
        size: Vec3,
        color: [f32; 4],
        bend: f32,
        res: f32,
        chamfers: &[Chamfer],
    ) {
        let (lo, hi) = bent_bounds(center, size, bend);
        let span = (hi - lo).max(Vec3::splat(res));
        let count = |len: f32| ((len / res).round() as i32).max(1);
        let (nx, ny, nz) = (count(span.x), count(span.y), count(span.z));
        let step = Vec3::new(span.x / nx as f32, span.y / ny as f32, span.z / nz as f32);
        let size_m = [span.x, span.y, span.z];
        let kept = |x: i32, y: i32, z: i32| {
            if x < 0 || y < 0 || z < 0 || x >= nx || y >= ny || z >= nz {
                return false;
            }
            let local = [
                (x as f32 + 0.5) * step.x,
                (y as f32 + 0.5) * step.y,
                (z as f32 + 0.5) * step.z,
            ];
            chamfer_keeps(local, size_m, chamfers)
        };
        for x in 0..nx {
            for y in 0..ny {
                for z in 0..nz {
                    if !kept(x, y, z) {
                        continue;
                    }
                    let a = lo + Vec3::new(x as f32 * step.x, y as f32 * step.y, z as f32 * step.z);
                    let b = a + step;
                    if !kept(x, y + 1, z) {
                        self.quad(
                            [Vec3::new(a.x, b.y, a.z), Vec3::new(b.x, b.y, a.z), Vec3::new(b.x, b.y, b.z), Vec3::new(a.x, b.y, b.z)],
                            Vec3::Y,
                            color,
                        );
                    }
                    if !kept(x, y - 1, z) {
                        self.quad(
                            [Vec3::new(a.x, a.y, b.z), Vec3::new(b.x, a.y, b.z), Vec3::new(b.x, a.y, a.z), Vec3::new(a.x, a.y, a.z)],
                            Vec3::NEG_Y,
                            color,
                        );
                    }
                    if !kept(x, y, z + 1) {
                        self.quad(
                            [Vec3::new(a.x, b.y, b.z), Vec3::new(b.x, b.y, b.z), Vec3::new(b.x, a.y, b.z), Vec3::new(a.x, a.y, b.z)],
                            Vec3::Z,
                            color,
                        );
                    }
                    if !kept(x, y, z - 1) {
                        self.quad(
                            [Vec3::new(b.x, b.y, a.z), Vec3::new(a.x, b.y, a.z), Vec3::new(a.x, a.y, a.z), Vec3::new(b.x, a.y, a.z)],
                            Vec3::NEG_Z,
                            color,
                        );
                    }
                    if !kept(x + 1, y, z) {
                        self.quad(
                            [Vec3::new(b.x, b.y, a.z), Vec3::new(b.x, a.y, a.z), Vec3::new(b.x, a.y, b.z), Vec3::new(b.x, b.y, b.z)],
                            Vec3::X,
                            color,
                        );
                    }
                    if !kept(x - 1, y, z) {
                        self.quad(
                            [Vec3::new(a.x, b.y, b.z), Vec3::new(a.x, a.y, b.z), Vec3::new(a.x, a.y, a.z), Vec3::new(a.x, b.y, a.z)],
                            Vec3::NEG_X,
                            color,
                        );
                    }
                }
            }
        }
    }

    /// A rounded part filling the same space as [`Self::solid_box`]. `profile` is its outline in a unit
    /// square about 0: convex, an even number of corners. `along` is Z for wheels and belts (outline in
    /// x, y) or X for barrels (outline in z, y). Quads only, as every moving group expects.
    fn solid_prism(&mut self, center: Vec3, size: Vec3, color: [f32; 4], bend: f32, along: Vec3, profile: &[Vec2]) {
        let (lo, hi) = bent_bounds(center, size, bend);
        let at = |p: Vec2, w: f32| {
            let unit = if along == Vec3::X { Vec3::new(w, p.y, p.x) } else { Vec3::new(p.x, p.y, w) };
            lo + (hi - lo) * (unit + 0.5)
        };
        let n = profile.len();
        for (w, normal) in [(-0.5, -along), (0.5, along)] {
            for i in 0..n / 2 - 1 {
                self.quad([i, i + 1, n - 2 - i, n - 1 - i].map(|k| at(profile[k], w)), normal, color);
            }
        }
        for (i, a) in profile.iter().enumerate() {
            let b = profile[(i + 1) % n];
            let p = [at(*a, -0.5), at(b, -0.5), at(b, 0.5), at(*a, 0.5)];
            let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y);
            let out = normal.dot((p[0] + p[2]) * 0.5 - (lo + hi) * 0.5);
            self.quad(p, if out < 0.0 { -normal } else { normal }, color);
        }
    }

    fn quad(&mut self, p: [Vec3; 4], n: Vec3, c: [f32; 4]) {
        let base = self.positions.len() as u32;
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let order: [usize; 4] = if face.dot(n) >= 0.0 {
            [0, 1, 2, 3]
        } else {
            [0, 3, 2, 1]
        };
        for k in order {
            self.positions.push(p[k].to_array());
            self.normals.push(n.to_array());
            self.colors.push(c);
        }
        self.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Low and high corner of a part. Deterministic scorch bend: nudge max corner slightly.
fn bent_bounds(center: Vec3, size: Vec3, bend: f32) -> (Vec3, Vec3) {
    let half = size * 0.5;
    let (mut lo, mut hi) = (center - half, center + half);
    if bend > 0.0 {
        hi.y *= 1.0 - bend * 0.15;
        lo.x += bend * 0.05 * size.x;
    }
    (lo, hi)
}

/// Quads in a [`MeshAccum::solid_prism`] whose outline has `corners` corners.
const fn prism_quads(corners: usize) -> usize {
    corners + 2 * (corners / 2 - 1)
}

/// Outline points at `steps` angles from `from` on, `turn` apart (radians).
fn arc(steps: usize, from: f32, turn: f32) -> impl Iterator<Item = Vec2> {
    (0..steps).map(move |i| Vec2::from_angle(from + turn * i as f32) * 0.5)
}

fn round_profile(sides: usize) -> Vec<Vec2> {
    arc(sides, 0.0, std::f32::consts::TAU / sides as f32).collect()
}

/// A belt seen from the side: straight runs with half circles at both ends.
fn belt_profile(length: f32, height: f32) -> Vec<Vec2> {
    let end = (height / length).min(1.0);
    let half_turn = std::f32::consts::PI;
    [-0.5_f32, 0.5]
        .into_iter()
        .flat_map(|side| {
            let hub = -side * (1.0 - end);
            arc(BELT_END_STEPS + 1, side * half_turn, half_turn / BELT_END_STEPS as f32)
                .map(move |p| Vec2::new(hub + p.x * end, p.y))
        })
        .collect()
}

fn turn_about(pivot: Vec3, turn: Quat) -> Transform {
    Transform::from_translation(pivot - turn * pivot).with_rotation(turn)
}

fn snap(v: f32, res: f32) -> f32 {
    if res <= 0.0 {
        return v;
    }
    (v / res).round() * res
}

fn snap3(v: Vec3, res: f32) -> Vec3 {
    Vec3::new(snap(v.x, res), snap(v.y, res), snap(v.z, res))
}

fn slot_color(grammar: &VehicleGrammar, slot: ColorSlot, palette: StatePalette) -> [f32; 4] {
    if matches!(palette, StatePalette::Charred | StatePalette::Scorch) {
        let c = grammar.livery.charred;
        return if matches!(palette, StatePalette::Scorch) {
            [
                (c[0] * 0.7 + 0.15).min(1.0),
                (c[1] * 0.5).min(1.0),
                (c[2] * 0.4).min(1.0),
                c[3],
            ]
        } else {
            c
        };
    }
    match slot {
        ColorSlot::Body | ColorSlot::Faction => grammar.livery.body,
        ColorSlot::Trim => grammar.livery.trim,
        ColorSlot::Glass => grammar.livery.glass,
        ColorSlot::Cargo => {
            if grammar.livery.cargo != [0.0; 4] {
                grammar.livery.cargo
            } else {
                grammar.livery.trim
            }
        }
        ColorSlot::Charred => {
            if grammar.livery.charred != [0.0; 4] {
                grammar.livery.charred
            } else {
                [0.1, 0.09, 0.08, 1.0]
            }
        }
    }
}

fn part_color(grammar: &VehicleGrammar, slot: ColorSlot, palette: StatePalette) -> [f32; 4] {
    slot_color(grammar, slot, palette)
}

fn emit_box_part(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    part: &BoxPart,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let center = snap3(Vec3::from_array(part.center_m), res);
    let size = snap3(Vec3::from_array(part.size_m).max(Vec3::splat(res)), res);
    let color = part_color(grammar, part.color_slot, palette);
    emit_maybe_chamfer(accum, grammar, "box", center, size, color, bend, res, &part.chamfers);
}

fn emit_maybe_chamfer(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    part: &str,
    center: Vec3,
    size: Vec3,
    color: [f32; 4],
    bend: f32,
    res: f32,
    chamfers: &[Chamfer],
) {
    if chamfers.is_empty() || grammar.schema_version < 2 {
        accum.solid_box(center, size, color, bend);
        return;
    }
    if let Some(why) = chamfer_problem(chamfers, size.to_array()) {
        note_bad_chamfer(&grammar.family_id, part, &why);
        accum.solid_box(center, size, color, bend);
        return;
    }
    accum.solid_chamfered_box(center, size, color, bend, res, chamfers);
}

fn note_bad_chamfer(family: &str, part: &str, why: &str) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let key = format!("{family}:{part}");
    let mut seen = SEEN.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(|e| e.into_inner());
    if seen.insert(key) {
        bevy::log::warn!("vehicle {family} part {part}: {why} Drawing the plain box.");
    }
}

fn rubber(mut paint: [f32; 4]) -> [f32; 4] {
    for c in &mut paint[..3] { *c *= 0.52; }
    paint
}

fn emit_wheels(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    bend: f32,
    palette: StatePalette,
) {
    let Some(w) = &grammar.wheels else {
        return;
    };
    let color = part_color(grammar, w.color_slot, palette);
    let radius = w.diameter_m * 0.5;
    let profile = round_profile(TYRE_SIDES);
    let y = grammar.ground_contact_y + radius;
    let axles = (w.count / 2).max(1);
    let span = w.axle_spacing_m * (axles.saturating_sub(1) as f32).max(0.0);
    let start_x = -span * 0.5;
    for i in 0..axles {
        let x = if axles == 3 && i == 1 {
            start_x + span * w.middle_fraction.unwrap_or(0.5)
        } else {
            start_x + w.axle_spacing_m * i as f32
        };
        for side in [-1.0_f32, 1.0] {
            // Not snapped to the voxel size: that would lift small wheels off the ground.
            let center = Vec3::new(x, y, side * w.track_width_m);
            let size = Vec3::new(w.diameter_m, w.diameter_m, radius * 0.7);
            let from = accum.positions.len();
            accum.solid_prism(center, size, rubber(color), bend * 0.5, Vec3::Z, &profile);
            // A recessed-looking rim, raised centre and offset lug rotate as one wheel.
            let rim = slot_color(grammar, ColorSlot::Body, palette);
            for (offset, diameter, width, paint) in [
                (Vec3::ZERO, 1.28, 0.76, rim),
                (Vec3::ZERO, 0.56, 0.82, color),
                (Vec3::Y * radius * 0.45, 0.17, 0.84, rubber(color)),
            ] {
                let dims = Vec3::new(diameter, diameter, width) * radius;
                accum.solid_prism(center + offset, dims, paint, bend * 0.5, Vec3::Z, &round_profile(8));
            }
            accum.moving(MovingPart::Wheel { axle: i, left: side < 0.0 }, from, center);
        }
    }
}

fn emit_tracks(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let Some(t) = &grammar.tracks else {
        return;
    };
    let color = part_color(grammar, t.color_slot, palette);
    let y = grammar.ground_contact_y + t.height_m * 0.5;
    let (belt, wheel) = (belt_profile(t.run_length_m, t.height_m), round_profile(SMALL_ROUND_SIDES));
    for side in [-1.0_f32, 1.0] {
        let center = Vec3::new(0.0, y, side * t.track_width_m);
        let size = Vec3::new(t.run_length_m, t.height_m, res.max(0.2));
        let from = accum.positions.len();
        accum.solid_prism(center, size, rubber(color), bend * 0.4, Vec3::Z, &belt);
        let wheels = t.road_wheels.max(1);
        let span = t.run_length_m * 0.8;
        let start = if wheels > 1 { -span * 0.5 } else { 0.0 };
        let step = if wheels > 1 {
            span / (wheels - 1) as f32
        } else {
            0.0
        };
        for i in 0..wheels {
            let x = start + step * i as f32;
            let wc = Vec3::new(x, grammar.ground_contact_y + t.height_m * 0.43, side * t.track_width_m);
            let diameter = (t.height_m * 0.72).min(if wheels > 1 { step * 0.93 } else { t.height_m });
            let ws = Vec3::new(diameter, diameter, size.z + ROAD_WHEEL_PROUD_M);
            accum.solid_prism(wc, ws, color, 0.0, Vec3::Z, &wheel);
            let hub = Vec3::new(diameter * 0.53, diameter * 0.53, ws.z + 0.025);
            accum.solid_prism(wc, hub, slot_color(grammar, ColorSlot::Body, palette), 0.0, Vec3::Z, &wheel);
        }
        accum.moving(MovingPart::Track { left: side < 0.0 }, from, center);
    }
}

fn emit_cargo(accum: &mut MeshAccum, grammar: &VehicleGrammar, res: f32, palette: StatePalette) {
    let Some(bed) = grammar.socket(SocketName::CargoBed) else {
        return;
    };
    // A Studio-authored load replaces the generic crate only in cargo-bearing states.
    if let Some(load) = grammar.implements.iter().find(|imp| imp.name == "cargo_load") {
        for part in &load.parts {
            emit_box_part(accum, grammar, part, res, 0., palette);
        }
        return;
    }
    let color = slot_color(grammar, ColorSlot::Cargo, palette);
    let center = snap3(
        Vec3::from_array(bed.translation_m) + Vec3::new(0.0, 0.35, 0.0),
        res,
    );
    let size = snap3(
        Vec3::new(
            grammar.proportions.length_m * 0.35,
            0.7,
            grammar.proportions.width_m * 0.7,
        ),
        res,
    );
    accum.solid_box(center, size, color, 0.0);
}

/// A pair of lamps at each lit headlight or taillight socket (U-4). They start inside the outermost
/// hull face and reach at least to the socket, so no hull hides them and none floats.
fn emit_lamps(accum: &mut MeshAccum, grammar: &VehicleGrammar, res: f32, lit: &[SocketName]) {
    for name in lit {
        let color = match name {
            SocketName::Headlights => [1.0, 0.93, 0.7, 1.0],
            SocketName::Taillights => [0.95, 0.08, 0.05, 1.0],
            _ => continue,
        };
        let Some(socket) = grammar.socket(*name) else {
            continue;
        };
        let [x, y, z] = socket.translation_m;
        let side = if x < 0.0 { -1.0_f32 } else { 1.0 };
        let hull = [Some(&grammar.chassis), grammar.cab.as_ref(), grammar.bed_or_hull.as_ref()]
            .into_iter()
            .flatten()
            .map(|p| side * snap(p.center_m[0], res) + snap(p.size_m[0].max(res), res) * 0.5)
            .fold(0.0_f32, f32::max);
        let (inner, outer) = (hull - 0.1, (hull + 0.15).max(side * x));
        for lamp in [-1.0_f32, 1.0] {
            accum.solid_box(
                Vec3::new(side * (inner + outer) * 0.5, y, z + lamp * grammar.proportions.width_m * 0.34),
                Vec3::new(outer - inner, 0.4, 0.5),
                color,
                0.0,
            );
        }
    }
}

/// Each implement as one moving group, built at angle 0 and turned to its rest pose. Those on the
/// house are left out when the state has no turret part.
fn emit_implements(
    accum: &mut MeshAccum,
    grammar: &VehicleGrammar,
    res: f32,
    bend: f32,
    palette: StatePalette,
) {
    let house = accum.groups.iter().any(|g| g.part == MovingPart::Turret);
    // Per implement: its turn at rest and whether it sits on the house.
    let mut done: Vec<(Transform, bool)> = Vec::new();
    for (i, imp) in grammar.implements.iter().enumerate() {
        let name = imp.parent.as_deref();
        let parent = grammar.implements[..i].iter().position(|p| Some(p.name.as_str()) == name);
        let (above, on_house) =
            parent.map_or((Transform::IDENTITY, name == Some(HOUSE_PARENT)), |p| done[p]);
        let pivot = Vec3::from_array(imp.pivot_m);
        let rest = imp.rest_deg.to_radians();
        let turn = above * turn_about(pivot, Quat::from_rotation_z(rest));
        done.push((turn, on_house));
        if (on_house && !house) || imp.name == "cargo_load" {
            continue;
        }
        let from = accum.positions.len();
        for part in &imp.parts {
            emit_box_part(accum, grammar, part, res, bend * 0.3, palette);
        }
        for k in from..accum.positions.len() {
            accum.positions[k] = turn.transform_point(Vec3::from_array(accum.positions[k])).to_array();
            accum.normals[k] = (turn.rotation * Vec3::from_array(accum.normals[k])).to_array();
        }
        accum.groups.push(MovingGroup {
            part: MovingPart::Implement(i as u8),
            vertices: from..accum.positions.len(),
            pivot: above.transform_point(pivot),
            joint: Some(ImplementJoint {
                rack_slot: imp.name.strip_prefix("missile_").and_then(|s| s.parse().ok()),
                parent: parent.map(|p| p as u8),
                on_house,
                pivot,
                rest,
                range: imp.range_deg.map(f32::to_radians),
            }),
        });
    }
}

/// Mesh one family × state. Pure / deterministic for a fixed grammar + seed.
#[must_use]
pub fn mesh_vehicle_state(grammar: &VehicleGrammar, state: VehicleMeshState) -> VehicleVoxelMesh {
    let rule = grammar.state_rules.for_state(state);
    let res = grammar.voxel_resolution_m.max(0.05);
    let bend = rule.bend_factor.clamp(0.0, 1.0);
    let palette = rule.palette.unwrap_or(StatePalette::Default);
    let mut drop: Vec<PartId> = rule.drop_parts.clone();
    if matches!(state, VehicleMeshState::Wreck) {
        // Wreck collapses toward wreck_pivot — drop tall parts.
        if !drop.contains(&PartId::Turret) {
            drop.push(PartId::Turret);
        }
        if !drop.contains(&PartId::Barrel) {
            drop.push(PartId::Barrel);
        }
        if !drop.contains(&PartId::Cab) {
            drop.push(PartId::Cab);
        }
    }

    let loaded: &[PartId] = if matches!(state, VehicleMeshState::NightFull) {
        &grammar.state_rules.full.parts
    } else {
        &[]
    };
    let added = loaded.iter().filter(|part| !rule.parts.contains(part));

    let mut accum = MeshAccum::default();
    for part in rule.parts.iter().chain(added) {
        if drop.contains(part) {
            continue;
        }
        match part {
            PartId::Chassis => {
                emit_box_part(&mut accum, grammar, &grammar.chassis, res, bend, palette);
            }
            PartId::Cab => {
                if let Some(cab) = &grammar.cab {
                    emit_box_part(&mut accum, grammar, cab, res, bend, palette);
                }
            }
            PartId::BedOrHull => {
                if let Some(bed) = &grammar.bed_or_hull {
                    emit_box_part(&mut accum, grammar, bed, res, bend, palette);
                }
            }
            PartId::Turret => {
                if let Some(t) = &grammar.turret {
                    let center = snap3(Vec3::from_array(t.center_m), res);
                    let size = snap3(Vec3::from_array(t.size_m).max(Vec3::splat(res)), res);
                    let color = part_color(grammar, t.color_slot, palette);
                    let wreck_bend = if matches!(state, VehicleMeshState::Wreck) {
                        0.45
                    } else {
                        bend
                    };
                    let from = accum.positions.len();
                    emit_maybe_chamfer(
                        &mut accum,
                        grammar,
                        "turret",
                        center,
                        size,
                        color,
                        wreck_bend,
                        res,
                        &t.chamfers,
                    );
                    accum.moving(MovingPart::Turret, from, Vec3::from_array(t.pivot_m));
                }
            }
            PartId::Barrel => {
                if let Some(b) = &grammar.barrel {
                    let center = snap3(Vec3::from_array(b.center_m), res);
                    let size = snap3(Vec3::from_array(b.size_m).max(Vec3::splat(res * 0.5)), res);
                    let color = part_color(grammar, b.color_slot, palette);
                    let from = accum.positions.len();
                    accum.solid_prism(center, size, color, bend * 0.3, Vec3::X, &round_profile(SMALL_ROUND_SIDES));
                    accum.moving(MovingPart::Gun, from, Vec3::from_array(b.elevation_pivot_m));
                }
            }
            PartId::Wheels => emit_wheels(&mut accum, grammar, bend, palette),
            PartId::Tracks => emit_tracks(&mut accum, grammar, res, bend, palette),
            PartId::Cargo => emit_cargo(&mut accum, grammar, res, palette),
        }
    }

    // A wreck has lost its implements.
    if !matches!(state, VehicleMeshState::Wreck) {
        emit_implements(&mut accum, grammar, res, bend, palette);
    }

    emit_lamps(&mut accum, grammar, res, &rule.lit_sockets);

    // Wreck: shift body toward collapse socket.
    if matches!(state, VehicleMeshState::Wreck) {
        if let Some(pivot) = grammar.socket(SocketName::WreckPivot) {
            let p = Vec3::from_array(pivot.translation_m);
            for pos in &mut accum.positions {
                pos[1] = grammar.ground_contact_y
                    + (pos[1] - grammar.ground_contact_y) * 0.45
                    + (p.y - grammar.ground_contact_y) * 0.1;
                pos[0] += (p.x - pos[0]) * 0.08;
            }
        }
    }

    let mut sockets: Vec<(SocketName, [f32; 3])> = grammar
        .sockets
        .iter()
        .map(|s| (s.name, s.translation_m))
        .collect();
    // State-enabled sockets first for consumers.
    for name in rule
        .enable_sockets
        .iter()
        .chain(rule.lit_sockets.iter())
        .chain(rule.attach_sockets.iter())
    {
        if !sockets.iter().any(|(n, _)| n == name) {
            if let Some(s) = grammar.socket(*name) {
                sockets.push((*name, s.translation_m));
            }
        }
    }

    let mesh_hash = hash_mesh(
        grammar.seed,
        state,
        &accum.positions,
        &accum.indices,
        &accum.colors,
    );

    let mut mesh = VehicleVoxelMesh {
        family_id: grammar.family_id.clone(),
        tracks: grammar.tracks.clone(),
        state,
        seed: grammar.seed,
        positions: accum.positions,
        normals: accum.normals,
        colors: accum.colors,
        indices: accum.indices,
        sockets,
        groups: accum.groups,
        ground_contact_y: grammar.ground_contact_y,
        mesh_hash,
    };
    // The file gives the work tip at angle 0; the mesh shows it at rest.
    if let Some(last) = mesh.last_implement() {
        let turn = mesh.chain(last, |_, j| j.rest);
        for (name, at) in &mut mesh.sockets {
            if *name == SocketName::WorkTip {
                *at = turn.transform_point(Vec3::from_array(*at)).to_array();
            }
        }
    }
    mesh
}

fn hash_mesh(
    seed: u64,
    state: VehicleMeshState,
    positions: &[[f32; 3]],
    indices: &[u32],
    colors: &[[f32; 4]],
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut h);
    state.as_str().hash(&mut h);
    positions.len().hash(&mut h);
    indices.len().hash(&mut h);
    for p in positions {
        for c in p {
            c.to_bits().hash(&mut h);
        }
    }
    for i in indices {
        i.hash(&mut h);
    }
    for c in colors {
        for ch in c {
            ch.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// Bake every loaded family × state into [`VehicleVoxelMeshCatalog`].
pub fn bake_vehicle_voxel_meshes(registry: &VehicleGrammarRegistry) -> VehicleVoxelMeshCatalog {
    let mut catalog = VehicleVoxelMeshCatalog::default();
    for (family_id, grammar) in &registry.by_family {
        for state in VehicleMeshState::ALL {
            let mesh = mesh_vehicle_state(grammar, state);
            if mesh.is_empty() {
                catalog.bake_errors.push(format!(
                    "{family_id}/{} produced empty mesh",
                    state.as_str()
                ));
                continue;
            }
            catalog
                .by_key
                .insert((family_id.clone(), state), mesh);
        }
    }
    catalog
}

pub fn bake_vehicle_voxel_meshes_system(
    grammar: Res<VehicleGrammarRegistryRes>,
    mut catalog: ResMut<VehicleVoxelMeshCatalog>,
) {
    *catalog = bake_vehicle_voxel_meshes(&grammar.registry);
    if !catalog.bake_errors.is_empty() {
        bevy::log::warn!("vehicle voxel bake errors: {:?}", catalog.bake_errors);
    }
}

/// Lowest Y among mesh positions — used for ground-contact tests.
#[must_use]
pub fn mesh_min_y(mesh: &VehicleVoxelMesh) -> f32 {
    mesh.positions
        .iter()
        .map(|p| p[1])
        .fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::vehicle_grammar::{
        load_vehicle_grammar_registry, validate_vehicle_grammar, REQUIRED_FAMILIES, SocketName,
    };

    #[test]
    fn all_families_mesh_all_states() {
        let registry = load_vehicle_grammar_registry();
        assert!(registry.load_errors.is_empty(), "{:?}", registry.load_errors);
        let catalog = bake_vehicle_voxel_meshes(&registry);
        assert!(catalog.bake_errors.is_empty(), "{:?}", catalog.bake_errors);
        for id in REQUIRED_FAMILIES {
            for state in VehicleMeshState::ALL {
                let mesh = catalog
                    .get(id, state)
                    .unwrap_or_else(|| panic!("missing mesh {id}/{}", state.as_str()));
                assert!(!mesh.is_empty(), "{id}/{} empty", state.as_str());
                assert!(mesh.mesh_hash != 0 || mesh.positions.len() < 4);
            }
        }
    }

    /// Artist Studio previews vehicles with its own copy of this mesher (`vehicle_document.py`).
    /// `test_vehicle_document.py` holds that copy to the same file.
    #[test]
    fn studio_vehicles_mesh_like_the_studio_preview() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tools/mcp/python/tests/fixtures/vehicle_mesh_v1.json");
        let text = std::fs::read_to_string(path).expect("fixture");
        let fixture: serde_json::Value = serde_json::from_str(&text).expect("fixture json");
        let close = |got: [f32; 3], want: &serde_json::Value, what: &str| {
            for (axis, value) in got.iter().enumerate() {
                let want = want[axis].as_f64().expect("number") as f32;
                assert!((value - want).abs() < 2e-3, "{what}[{axis}]: {value} is not {want}");
            }
        };
        for row in fixture["vehicles"].as_array().expect("vehicles") {
            let g: VehicleGrammar = ron::from_str(row["ron"].as_str().expect("ron")).expect("loads");
            crate::presentation::vehicle_grammar::validate_vehicle_grammar(&g).expect("valid");
            for state in VehicleMeshState::ALL {
                let what = format!("{} {}", g.family_id, state.as_str());
                let want = &row["states"][state.as_str()];
                let mesh = mesh_vehicle_state(&g, state);
                assert_eq!(mesh.positions.len() as u64, want["quads"].as_u64().expect("quads") * 4, "{what}");
                let n = mesh.positions.len() as f32;
                let fold = |start: f32, f: fn(f32, f32) -> f32| {
                    [0, 1, 2].map(|a| mesh.positions.iter().map(|p| p[a]).fold(start, f))
                };
                close(fold(f32::MAX, f32::min), &want["low"], &format!("{what} low"));
                close(fold(f32::MIN, f32::max), &want["high"], &format!("{what} high"));
                close(fold(0.0, |a, b| a + b).map(|v| v / n), &want["mean"], &format!("{what} mean"));
                let colour = [0, 1, 2].map(|a| mesh.colors.iter().map(|c| c[a]).sum::<f32>() / n);
                close(colour, &want["colour"], &format!("{what} colour"));
            }
        }
    }

    #[test]
    fn night_keeps_the_load_of_a_full_vehicle() {
        let registry = load_vehicle_grammar_registry();
        for id in ["civ_truck_01", "ural_01", "tanker_01", "bus_01", "train_wagon_01"] {
            let g = registry.get(id).expect(id);
            let count = |state| mesh_vehicle_state(g, state).positions.len();
            let lamps = count(VehicleMeshState::Night) - count(VehicleMeshState::Empty);
            assert!(count(VehicleMeshState::NightFull) > count(VehicleMeshState::Night), "{id}");
            assert_eq!(count(VehicleMeshState::NightFull), count(VehicleMeshState::Full) + lamps, "{id}");
        }
    }

    /// Night adds white lamps beyond the front hull face and red ones behind the back, by day none.
    #[test]
    fn night_lamps_show_outside_the_hull_of_every_powered_vehicle() {
        let registry = load_vehicle_grammar_registry();
        for id in REQUIRED_FAMILIES {
            let g = registry.get(id).expect(id);
            let day = mesh_vehicle_state(g, VehicleMeshState::Empty);
            let night = mesh_vehicle_state(g, VehicleMeshState::Night);
            let lamps = &night.positions[day.positions.len()..];
            assert_eq!(night.positions[..day.positions.len()], day.positions[..], "{id}");
            if *id == "train_wagon_01" {
                assert!(lamps.is_empty(), "a train is lit at its engine");
                continue;
            }
            assert_eq!(lamps.len(), 4 * 24, "{id}");
            // Barrels reach further than the lamps, so compare with the hull boxes only.
            let hull = [Some(&g.chassis), g.cab.as_ref(), g.bed_or_hull.as_ref()];
            let reach = |s: f32| {
                hull.iter().flatten().map(|p| s * p.center_m[0] + p.size_m[0] * 0.5).fold(0.0_f32, f32::max)
            };
            let colors = &night.colors[day.positions.len()..];
            for (s, red) in [(1.0_f32, false), (-1.0, true)] {
                let own = || lamps.iter().zip(colors).filter(|(_, c)| (c[1] < 0.5) == red);
                assert_eq!(own().count(), 48, "{id}");
                assert!(own().all(|(p, _)| s * p[0] > 0.0), "{id}");
                let tip = own().map(|(p, _)| s * p[0]).fold(0.0_f32, f32::max);
                assert!(tip > reach(s), "{id}: {tip} is hidden behind {}", reach(s));
            }
        }
    }

    #[test]
    fn moving_parts_follow_the_vehicle_file_and_never_overlap() {
        let registry = load_vehicle_grammar_registry();
        for id in REQUIRED_FAMILIES {
            let g = registry.get(id).expect(id);
            for state in VehicleMeshState::ALL {
                let what = format!("{id}/{}", state.as_str());
                let mesh = mesh_vehicle_state(g, state);
                let mut owner = vec![false; mesh.positions.len()];
                for group in &mesh.groups {
                    assert!(!group.vertices.is_empty() && group.vertices.len() % 4 == 0, "{what}");
                    for i in group.vertices.clone() {
                        assert!(!std::mem::replace(&mut owner[i], true), "{what}: vertex {i} moves twice");
                    }
                }
                assert!(owner.contains(&false), "{what} has no hull");
                assert_eq!(mesh.posed(0.0, 0.0), (mesh.positions.clone(), mesh.normals.clone()), "{what}");
                let has = |p| mesh.group(p).is_some();
                let left = mesh.groups.iter().filter(|g| matches!(g.part,
                    MovingPart::Wheel { left: true, .. } | MovingPart::Track { left: true })).count();
                let right = mesh.groups.iter().filter(|g| matches!(g.part,
                    MovingPart::Wheel { left: false, .. } | MovingPart::Track { left: false })).count();
                assert_eq!(left, right, "{what}");
                if state == VehicleMeshState::Empty {
                    assert_eq!(has(MovingPart::Turret), g.turret.is_some(), "{what}");
                    assert_eq!(has(MovingPart::Gun), g.barrel.is_some(), "{what}");
                    assert_eq!(has(MovingPart::Track { left: true }), g.tracks.is_some(), "{what}");
                }
            }
        }
    }

    #[test]
    fn a_turned_turret_carries_its_gun_and_leaves_the_hull() {
        let registry = load_vehicle_grammar_registry();
        for id in ["mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01"] {
            let mesh = mesh_vehicle_state(registry.get(id).expect(id), VehicleMeshState::Empty);
            let turret = mesh.group(MovingPart::Turret).expect(id);
            let gun = mesh.group(MovingPart::Gun).expect(id);
            let rest = mesh.muzzle(0.0, 0.0).expect(id);

            // A quarter turn left points the gun along -Z at the same reach and height.
            let quarter = std::f32::consts::FRAC_PI_2;
            let (positions, normals) = mesh.posed(quarter, 0.0);
            let reach = rest.x - turret.pivot.x;
            let side = mesh.muzzle(quarter, 0.0).expect(id);
            assert!(side.distance(Vec3::new(turret.pivot.x, rest.y, turret.pivot.z - reach)) < 1e-3, "{id}: {side}");
            let tip = gun.vertices.clone().map(|i| positions[i][2]).fold(f32::MAX, f32::min);
            assert!(tip < turret.pivot.z - reach * 0.8, "{id}: the gun stayed behind at {tip}");
            for i in 0..positions.len() {
                let carried = mesh.groups.iter().any(|g| {
                    g.joint.is_some_and(|j| j.on_house) && g.vertices.contains(&i)
                });
                if carried {
                    let p = Vec3::from_array(mesh.positions[i]) - turret.pivot;
                    let expected = turret.pivot + Vec3::new(p.z, p.y, -p.x);
                    assert!(expected.distance(Vec3::from_array(positions[i])) < 1e-3, "{id}: detached fitting");
                } else if !turret.vertices.contains(&i) && !gun.vertices.contains(&i) {
                    assert_eq!(positions[i], mesh.positions[i], "{id}: the hull moved");
                }
                assert!((Vec3::from_array(normals[i]).length() - 1.0).abs() < 1e-3, "{id}");
            }

            // Raising the gun lifts the muzzle and leaves the turret alone.
            let (raised, _) = mesh.posed(0.0, 0.3);
            assert!(mesh.muzzle(0.0, 0.3).expect(id).y > rest.y + 0.1, "{id}");
            assert!(turret.vertices.clone().all(|i| raised[i] == mesh.positions[i]), "{id}");
        }
    }

    /// Every corner of a tyre's tread is one radius from its hub, and it stands on the ground.
    #[test]
    fn wheels_are_round_and_touch_the_ground() {
        let registry = load_vehicle_grammar_registry();
        let mut seen = 0;
        for id in REQUIRED_FAMILIES {
            let g = registry.get(id).expect(id);
            let mesh = mesh_vehicle_state(g, VehicleMeshState::Empty);
            for group in &mesh.groups {
                let (MovingPart::Wheel { .. }, Some(w)) = (group.part, &g.wheels) else { continue };
                seen += 1;
                let points = || group.vertices.clone().map(|i| Vec3::from_array(mesh.positions[i]));
                let tread = prism_quads(TYRE_SIDES) * 4;
                assert!(group.vertices.len() > tread);
                for p in points().take(tread) {
                    let r = (p - group.pivot).truncate().length();
                    assert!((r - w.diameter_m * 0.5).abs() < 1e-3, "{id}: {r}");
                }
                let low = points().map(|p| p.y).fold(f32::MAX, f32::min);
                assert!((low - g.ground_contact_y).abs() < 1e-3, "{id}: lowest at {low}");
            }
            // Faces point away from what they enclose, or they would vanish.
            for group in &mesh.groups {
                if matches!(group.part, MovingPart::Implement(_)) { continue; }
                for q in group.vertices.clone().step_by(4) {
                    let p = |k: usize| Vec3::from_array(mesh.positions[q + k]);
                    let n = Vec3::from_array(mesh.normals[q]);
                    assert!((p(1) - p(0)).cross(p(2) - p(0)).dot(n) > 0.0, "{id} {:?}", group.part);
                }
            }
        }
        assert!(seen > 20);
    }

    fn look(parts: &[VehiclePart]) -> DamageLook {
        let mut lost = LostParts::default();
        for p in parts {
            lost.lose(*p);
        }
        lost.into()
    }

    /// Vertices whose position or colour differ.
    fn changed(a: &VehicleVoxelMesh, b: &VehicleVoxelMesh) -> Vec<usize> {
        assert_eq!(a.positions.len(), b.positions.len());
        (0..a.positions.len())
            .filter(|&i| a.positions[i] != b.positions[i] || a.colors[i] != b.colors[i])
            .collect()
    }

    #[test]
    fn a_lost_side_shows_bare_rims_or_a_thrown_track_on_that_side_only() {
        let registry = load_vehicle_grammar_registry();
        for id in ["recon_01", "civ_truck_01", "mbt_01"] {
            let whole = mesh_vehicle_state(registry.get(id).expect(id), VehicleMeshState::Empty);
            for (part, lost_left) in [(VehiclePart::LeftSide, true), (VehiclePart::RightSide, false)] {
                let broken = whole.damaged(look(&[part]));
                let own: Vec<usize> = whole
                    .groups
                    .iter()
                    .filter(|g| matches!(g.part,
                        MovingPart::Wheel { left, .. } | MovingPart::Track { left } if left == lost_left))
                    .flat_map(|g| g.vertices.clone())
                    .collect();
                assert_eq!(changed(&whole, &broken), own, "{id} {part:?}");
                assert_ne!(whole.mesh_hash, broken.mesh_hash, "{id}");
            }
        }
        let tank = mesh_vehicle_state(registry.get("mbt_01").expect("mbt_01"), VehicleMeshState::Empty);
        let belt = tank.group(MovingPart::Track { left: true }).expect("track").vertices.start;
        let broken = tank.damaged(look(&[VehiclePart::LeftSide]));
        for i in belt..belt + BELT_VERTICES {
            assert!(broken.positions[i][1] <= tank.ground_contact_y + THROWN_TRACK_THICK_M + 1e-4);
        }
    }

    #[test]
    fn a_lost_gun_slopes_down_without_passing_through_the_deck() {
        let registry = load_vehicle_grammar_registry();
        for id in ["mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01"] {
            let whole = mesh_vehicle_state(registry.get(id).expect(id), VehicleMeshState::Empty);
            let broken = whole.damaged(look(&[VehiclePart::Gun]));
            let gun = whole.group(MovingPart::Gun).expect(id).vertices.clone();
            assert!(changed(&whole, &broken).iter().all(|i| gun.contains(i)), "{id}");
            // Underside of the barrel at each end: (x, y).
            let end = |breech: bool| {
                let xs = gun.clone().map(|i| whole.positions[i][0]);
                let x = if breech { xs.fold(f32::MAX, f32::min) } else { xs.fold(f32::MIN, f32::max) };
                gun.clone()
                    .filter(|i| (whole.positions[*i][0] - x).abs() < 1e-3)
                    .map(|i| Vec2::new(broken.positions[i][0], broken.positions[i][1]))
                    .reduce(|a, b| if b.y < a.y { b } else { a })
                    .expect("barrel end")
            };
            let (breech, tip) = (end(true), end(false));
            assert!(breech.y - tip.y > 0.1, "{id}: {breech} {tip}");
            let (deck, front) = whole.front_deck().expect(id);
            let t = ((front.min(tip.x) - breech.x) / (tip.x - breech.x)).clamp(0.0, 1.0);
            assert!(breech.lerp(tip, t).y >= deck - 1e-3, "{id}: through the deck at {deck}");
            assert_ne!(whole.muzzle(0.0, 0.0), broken.muzzle(0.0, 0.0), "{id}");
        }
    }

    #[test]
    fn engine_and_turret_keep_the_shape_and_repair_restores_it() {
        let registry = load_vehicle_grammar_registry();
        let whole = mesh_vehicle_state(registry.get("mbt_01").expect("mbt_01"), VehicleMeshState::Empty);
        let jammed = look(&[VehiclePart::Engine, VehiclePart::Turret]);
        assert!(jammed.any());
        assert_eq!(jammed.mesh_key(), DamageLook::default());
        assert!(changed(&whole, &whole.damaged(jammed)).is_empty());
        assert!(whole.engine_smoke(jammed).is_some());

        let repaired = look(&[]);
        assert!(!repaired.any());
        assert!(whole.engine_smoke(repaired).is_none());
        assert_eq!(whole.damaged(repaired).mesh_hash, whole.mesh_hash);
        assert!(changed(&whole, &whole.damaged(repaired)).is_empty());

        let truck = DamageLook::from(&TruckDamage { engine: true, right_tyres: true, ..Default::default() });
        assert_eq!(truck, look(&[VehiclePart::Engine, VehiclePart::RightSide]));
    }

    #[test]
    fn ground_contact_near_plane() {
        let registry = load_vehicle_grammar_registry();
        let catalog = bake_vehicle_voxel_meshes(&registry);
        for id in REQUIRED_FAMILIES {
            let mesh = catalog.get(id, VehicleMeshState::Empty).expect(id);
            let min_y = mesh_min_y(mesh);
            // Wheel/track bottoms should sit on (or within one voxel of) the contact plane.
            let tol = registry
                .get(id)
                .map(|g| g.voxel_resolution_m * 1.5)
                .unwrap_or(0.4);
            assert!(
                (min_y - mesh.ground_contact_y).abs() <= tol,
                "{id}: min_y={min_y} contact={} tol={tol}",
                mesh.ground_contact_y
            );
        }
    }

    #[test]
    fn same_seed_same_mesh_hash() {
        let registry = load_vehicle_grammar_registry();
        let g = registry.get("civ_truck_01").expect("civ_truck_01");
        let a = mesh_vehicle_state(g, VehicleMeshState::Empty);
        let b = mesh_vehicle_state(g, VehicleMeshState::Empty);
        assert_eq!(a.mesh_hash, b.mesh_hash);
        assert_eq!(a.positions, b.positions);
        assert_eq!(a.indices, b.indices);

        let catalog1 = bake_vehicle_voxel_meshes(&registry);
        let catalog2 = bake_vehicle_voxel_meshes(&registry);
        for id in REQUIRED_FAMILIES {
            for state in VehicleMeshState::ALL {
                let h1 = catalog1.get(id, state).unwrap().mesh_hash;
                let h2 = catalog2.get(id, state).unwrap().mesh_hash;
                assert_eq!(h1, h2, "{id}/{}", state.as_str());
            }
        }
    }

    #[test]
    fn sockets_survive_meshing() {
        let registry = load_vehicle_grammar_registry();
        let catalog = bake_vehicle_voxel_meshes(&registry);
        let truck = catalog
            .get("civ_truck_01", VehicleMeshState::Full)
            .expect("truck full");
        assert!(
            truck
                .sockets
                .iter()
                .any(|(n, _)| *n == SocketName::CargoBed),
            "cargo_bed socket"
        );
        let mbt = catalog
            .get("mbt_01", VehicleMeshState::Empty)
            .expect("mbt");
        assert!(mbt.sockets.iter().any(|(n, _)| *n == SocketName::Muzzle));
    }

    /// Excavator with house, boom, stick and bucket along +X at angle 0; the stick rests bent down.
    const DIGGER: &str = r#"(
        schema_version: 1,
        family_id: "test_digger",
        kind: excavator,
        seed: 7,
        proportions: (length_m: 6.0, width_m: 2.6, height_m: 3.0),
        chassis: (size_m: (4.0, 0.6, 2.0), center_m: (0.0, 0.8, 0.0)),
        turret: Some((size_m: (2.0, 1.0, 2.0), center_m: (0.0, 1.6, 0.0), pivot_m: (0.0, 1.0, 0.0))),
        tracks: Some((run_length_m: 4.0, road_wheels: 4, height_m: 0.6, track_width_m: 1.0)),
        implements: [
            (name: "boom", parent: Some("house"), pivot_m: (1.0, 2.0, 0.0), rest_deg: 0.0, range_deg: (-30.0, 90.0),
             parts: [(size_m: (2.0, 0.2, 0.2), center_m: (2.0, 2.0, 0.0))]),
            (name: "stick", parent: Some("boom"), pivot_m: (3.0, 2.0, 0.0), rest_deg: -90.0, range_deg: (-120.0, 0.0),
             parts: [(size_m: (1.0, 0.2, 0.2), center_m: (3.5, 2.0, 0.0))]),
            (name: "bucket", parent: Some("stick"), pivot_m: (4.0, 2.0, 0.0), rest_deg: 0.0, range_deg: (-90.0, 90.0),
             parts: [(size_m: (0.4, 0.4, 1.0), center_m: (4.2, 2.0, 0.0))]),
        ],
        ground_contact_y: 0.0,
        voxel_resolution_m: 0.1,
        sockets: [
            (name: headlights, translation_m: (2.0, 0.8, 0.0)),
            (name: taillights, translation_m: (-2.0, 0.8, 0.0)),
            (name: fire_plume, translation_m: (0.0, 2.2, 0.0)),
            (name: smoke_exhaust, translation_m: (-0.8, 2.2, 0.5)),
            (name: wreck_pivot, translation_m: (0.0, 0.7, 0.0)),
            (name: antenna, translation_m: (0.0, 2.3, -0.5)),
            (name: hatch, translation_m: (0.0, 2.1, 0.0)),
            (name: work_tip, translation_m: (4.4, 2.0, 0.0)),
        ],
        livery: (body: (0.8, 0.6, 0.1, 1.0), trim: (0.2, 0.2, 0.2, 1.0), glass: (0.2, 0.3, 0.3, 0.6)),
        state_rules: (
            empty: (parts: [chassis, tracks, turret]),
            full: (parts: [chassis, tracks, turret]),
            night: (parts: [chassis, tracks, turret], lit_sockets: [headlights, taillights]),
            damaged: (parts: [chassis, tracks, turret], bend_factor: 0.18),
            burning: (parts: [chassis, tracks, turret]),
            wreck: (parts: [chassis, tracks]),
        ),
    )"#;

    fn digger() -> VehicleGrammar {
        let g: VehicleGrammar = ron::from_str(DIGGER).expect("loads");
        validate_vehicle_grammar(&g).expect("valid");
        g
    }

    fn centre(positions: &[[f32; 3]], group: &MovingGroup) -> Vec3 {
        let sum: Vec3 = group.vertices.clone().map(|i| Vec3::from_array(positions[i])).sum();
        sum / group.vertices.len() as f32
    }

    #[test]
    fn a_chain_of_implements_turns_each_child_about_its_own_pivot() {
        let mesh = mesh_vehicle_state(&digger(), VehicleMeshState::Empty);
        let near = |got: Vec3, x: f32, y: f32, z: f32| {
            assert!(got.distance(Vec3::new(x, y, z)) < 1e-3, "{got} is not ({x}, {y}, {z})");
        };
        let stick = mesh.group(MovingPart::Implement(1)).expect("stick");
        let bucket = mesh.group(MovingPart::Implement(2)).expect("bucket");
        near(stick.pivot, 3.0, 2.0, 0.0);
        near(bucket.pivot, 3.0, 1.0, 0.0);
        near(centre(&mesh.positions, stick), 3.0, 1.5, 0.0);
        near(mesh.work_tip(0.0, &[]).expect("tip"), 3.0, 0.6, 0.0);
        assert_eq!(mesh.posed(0.0, 0.0), (mesh.positions.clone(), mesh.normals.clone()));

        // Boom up a quarter turn carries the bent stick with it.
        let up = 90f32.to_radians();
        let (positions, _) = mesh.posed_with(0.0, 0.0, &[up]);
        near(centre(&positions, stick), 1.5, 4.0, 0.0);
        near(mesh.work_tip(0.0, &[up]).expect("tip"), 2.4, 4.0, 0.0);
        near(mesh.work_tip(0.0, &[up, -up, up]).expect("tip"), 2.0, 4.4, 0.0);
        // The house turns the whole arm a quarter left.
        near(mesh.work_tip(up, &[up, -up, up]).expect("tip"), 0.0, 4.4, -2.0);
        // Angles past the range stop at it.
        near(mesh.work_tip(0.0, &[9.0, -up]).expect("tip"), 2.4, 4.0, 0.0);
    }

    #[test]
    fn implements_add_groups_without_changing_the_rest_of_the_mesh() {
        let with = digger();
        let mut without = with.clone();
        without.implements.clear();
        for state in VehicleMeshState::ALL {
            let (a, b) = (mesh_vehicle_state(&with, state), mesh_vehicle_state(&without, state));
            let arm = a.groups.iter().filter(|g| matches!(g.part, MovingPart::Implement(_))).count();
            assert_eq!(arm, if state == VehicleMeshState::Wreck { 0 } else { 3 }, "{}", state.as_str());
            assert_eq!(a.positions.len(), b.positions.len() + arm * 24, "{}", state.as_str());
            if state == VehicleMeshState::Empty {
                assert_eq!(a.positions[..b.positions.len()], b.positions[..]);
                assert_eq!(a.groups[..b.groups.len()], b.groups[..]);
            }
        }
        let registry = load_vehicle_grammar_registry();
        for id in REQUIRED_FAMILIES {
            let mesh = mesh_vehicle_state(registry.get(id).expect(id), VehicleMeshState::Empty);
            let grammar = registry.get(id).expect(id);
            // Cargo is emitted only when loaded and does not own a moving joint.
            let fittings: Vec<_> = grammar.implements.iter().filter(|i| i.name != "cargo_load").collect();
            if let Some(load) = grammar.implements.iter().find(|i| i.name == "cargo_load") {
                let full = mesh_vehicle_state(grammar, VehicleMeshState::Full);
                assert_eq!(full.positions.len() - mesh.positions.len(), load.parts.len() * 24, "{id}");
            }
            let joints: Vec<_> = mesh.groups.iter().filter_map(|g| g.joint).collect();
            assert_eq!(joints.len(), fittings.len(), "{id}");
            for (joint, fitting) in joints.iter().zip(fittings) {
                assert_eq!(joint.on_house, fitting.parent.as_deref() == Some(HOUSE_PARENT), "{id}");
            }
        }
    }

    #[test]
    fn broken_implement_lists_are_refused() {
        let refused = |edit: &dyn Fn(&mut VehicleGrammar), why: &str| {
            let mut g = digger();
            edit(&mut g);
            let err = validate_vehicle_grammar(&g).expect_err(why);
            assert!(err.contains(why), "{err}");
        };
        refused(&|g| g.implements[1].parent = Some("mast".into()), "unknown parent");
        refused(&|g| g.implements[0].parent = Some("bucket".into()), "order or loop");
        refused(&|g| g.implements[0].parent = Some("boom".into()), "order or loop");
        refused(&|g| g.turret = None, "unknown parent house");
        refused(&|g| g.implements[2].name = "boom".into(), "duplicate name");
        refused(&|g| g.implements[0].name = "house".into(), "reserved");
        refused(&|g| g.implements[1].rest_deg = 45.0, "outside range");
        refused(&|g| g.implements[1].parts.clear(), "parts");
        refused(&|g| {
            let part = g.implements[0].parts[0].clone();
            g.implements[0].parts = vec![part; 13];
        }, "parts");
        refused(&|g| {
            let mut extra = g.implements[0].clone();
            for i in 0..10 {
                extra.name = format!("extra{i}");
                g.implements.push(extra.clone());
            }
        }, "at most 12");
    }

    #[test]
    fn shipped_grammars_stay_on_the_plain_box_path() {
        let registry = load_vehicle_grammar_registry();
        assert!(registry.load_errors.is_empty(), "{:?}", registry.load_errors);
        for id in registry.family_ids() {
            let g = registry.get(id).expect(id);
            assert_eq!(g.schema_version, 1, "{id}");
            assert!(g.chassis.chamfers.is_empty(), "{id}");
        }
        let mbt = registry.get("mbt_01").expect("mbt_01");
        let started = std::time::Instant::now();
        let plain = mesh_vehicle_state(mbt, VehicleMeshState::Empty);
        let plain_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut chamfered = mbt.clone();
        chamfered.schema_version = 2;
        chamfered.chassis.chamfers.push(Chamfer { edge: "x+y+".into(), setback_m: [0.4, 0.3] });
        let started = std::time::Instant::now();
        let cut = mesh_vehicle_state(&chamfered, VehicleMeshState::Empty);
        let cut_ms = started.elapsed().as_secs_f64() * 1000.0;
        println!("mbt_01 mesh ms plain {plain_ms:.2} chamfered {cut_ms:.2}");
        assert_ne!(plain.mesh_hash, cut.mesh_hash);
        assert!(cut.positions.len() > plain.positions.len());
        let again = mesh_vehicle_state(&chamfered, VehicleMeshState::Empty);
        assert_eq!(cut.positions, again.positions);
    }

    #[test]
    fn a_bad_chamfer_draws_the_plain_box() {
        let registry = load_vehicle_grammar_registry();
        let mbt = registry.get("mbt_01").expect("mbt_01");
        let plain = mesh_vehicle_state(mbt, VehicleMeshState::Empty);
        let mut bad = mbt.clone();
        bad.schema_version = 2;
        bad.chassis.chamfers.push(Chamfer { edge: "nope".into(), setback_m: [0.2, 0.2] });
        let drawn = mesh_vehicle_state(&bad, VehicleMeshState::Empty);
        assert_eq!(drawn.mesh_hash, plain.mesh_hash);
        assert_eq!(drawn.positions, plain.positions);
    }

    #[test]
    fn chamfered_voxels_match_the_studio_kernel() {
        let size = [2.0, 1.0, 1.0];
        let chamfer = [Chamfer { edge: "x+y+".into(), setback_m: [2.0, 1.0] }];
        let res = 0.1;
        let mut kept = 0usize;
        let count = |len: f32| ((len / res).round() as i32).max(1);
        let (nx, ny, nz) = (count(size[0]), count(size[1]), count(size[2]));
        let step = [size[0] / nx as f32, size[1] / ny as f32, size[2] / nz as f32];
        for x in 0..nx {
            for y in 0..ny {
                for z in 0..nz {
                    let local = [(x as f32 + 0.5) * step[0], (y as f32 + 0.5) * step[1], (z as f32 + 0.5) * step[2]];
                    if chamfer_keeps(local, size, &chamfer) {
                        kept += 1;
                    }
                }
            }
        }
        // Hand wedge: the cut removes the front-top half of the 2 x 1 face, full width in z.
        assert!(kept < (nx * ny * nz) as usize);
        assert_eq!(kept, 1000);
        assert!(!chamfer_keeps([1.95, 0.95, 0.5], size, &chamfer));
        assert!(chamfer_keeps([0.05, 0.05, 0.5], size, &chamfer));
    }
}
