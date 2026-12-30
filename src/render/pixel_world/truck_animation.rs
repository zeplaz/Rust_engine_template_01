//! Opt-in civilian truck prototype. Road choice, signed travel and damage remain
//! with the road layer. The vertex stage moves a shared, unlit mesh per look.
use super::*;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::render::{render_resource::AsBindGroup, storage::ShaderBuffer};
use bevy::shader::ShaderRef;

pub(crate) fn register_truck_animation(app: &mut App) {
    if crate::dev::test_run_instrumentation::env_flag("RUST_ENGINE_GPU_TRUCKS") {
        app.add_plugins(MaterialPlugin::<TruckMaterial>::default());
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct TruckMotion {
    #[storage(100, read_only)]
    poses: Handle<ShaderBuffer>,
}

impl MaterialExtension for TruckMotion {
    fn vertex_shader() -> ShaderRef {
        "shaders/pixel_world/truck_motion.wesl".into()
    }

    // The default depth and shadow vertices would draw the local template at
    // the origin. The prototype only targets the main forward pass.
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub(crate) type TruckMaterial = ExtendedMaterial<StandardMaterial, TruckMotion>;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct TruckPose {
    origin: [f32; 4],
    basis: [f32; 4],
    motion: [f32; 4],
}

impl TruckPose {
    pub(super) fn new(
        p: Vec2,
        heading: Vec2,
        base: f32,
        ground: f32,
        tm: f32,
        upm: f32,
        travel: (f32, f32),
        gradient: Vec2,
    ) -> Self {
        let f = heading.normalize_or_zero();
        Self {
            origin: [p.x, p.y, base, ground],
            basis: [f.x, f.y, 1.0 / tm.max(1e-3), upm],
            motion: [travel.0, travel.1, gradient.x, gradient.y],
        }
    }
}

/// Untextured look meshes use their two UV sets for wheel pivot and inverse
/// radius. Non-wheel vertices have a zero inverse radius.
fn template(mesh: &VehicleVoxelMesh) -> MeshBuf {
    let count = mesh.positions.len();
    let mut buf = MeshBuf {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        colors: mesh.colors.clone(),
        indices: mesh.indices.clone(),
        uvs: vec![[0.; 2]; count],
        tiles: vec![[0.; 2]; count],
    };
    buf.normals.resize(count, [0., 1., 0.]);
    buf.colors.resize(count, [0.7, 0.55, 0.25, 1.]);
    for group in &mesh.groups {
        if matches!(group.part, crate::presentation::MovingPart::Wheel { .. }) {
            let p = group.pivot;
            let inv = (p.y - mesh.ground_contact_y).max(0.01).recip();
            let range = group.vertices.start.min(count)..group.vertices.end.min(count);
            buf.uvs[range.clone()].fill([p.x, p.y]);
            buf.tiles[range].fill([p.z, inv]);
        }
    }
    buf
}

#[derive(Default)]
pub(super) struct TruckInstances {
    looks: HashMap<TruckLookKey, Handle<Mesh>>,
    slots: Vec<(Entity, AssetId<Mesh>)>,
    pending: Vec<Handle<Mesh>>,
    poses: Vec<TruckPose>,
    material: Option<(Handle<TruckMaterial>, Handle<ShaderBuffer>)>,
}

impl TruckInstances {
    pub(super) fn invalidate(&mut self) {
        self.looks.clear();
    }

    pub(super) fn hide(&mut self, commands: &mut Commands) {
        for (entity, _) in self.slots.drain(..) {
            commands.entity(entity).try_despawn();
        }
    }

    pub(super) fn push(
        &mut self,
        meshes: &mut Assets<Mesh>,
        key: TruckLookKey,
        mesh: &VehicleVoxelMesh,
        pose: TruckPose,
    ) {
        if mesh.indices.is_empty() || mesh.positions.is_empty() {
            return;
        }
        let look = self
            .looks
            .entry(key)
            .or_insert_with(|| meshes.add(template(mesh).into_mesh()));
        self.pending.push(look.clone());
        self.poses.push(pose);
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut Commands,
        materials: &mut Assets<TruckMaterial>,
        buffers: &mut Assets<ShaderBuffer>,
    ) {
        // Tags address a dense list for this frame. Slots belong to the renderer,
        // never to vehicle identities, so shed visits cannot retain a stale pose.
        let keep = self.slots.len().min(self.poses.len());
        for (entity, _) in self.slots.drain(keep..) {
            commands.entity(entity).try_despawn();
        }
        if self.poses.is_empty() {
            return;
        }
        let (material, handle) = self.material.get_or_insert_with(|| {
            let buffer = buffers.add(ShaderBuffer::from(self.poses.clone()));
            let material = materials.add(TruckMaterial {
                base: StandardMaterial {
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                },
                extension: TruckMotion {
                    poses: buffer.clone(),
                },
            });
            (material, buffer)
        });
        if buffers
            .get(&*handle)
            .and_then(|b| b.cast_slice::<TruckPose>())
            != Some(self.poses.as_slice())
        {
            let mut buffer = buffers
                .get_mut(&*handle)
                .expect("truck material owns its pose buffer");
            buffer.clear();
            buffer.extend_from_slice(&self.poses);
        }
        self.poses.clear();
        for (index, mesh) in self.pending.drain(..).enumerate() {
            let id = mesh.id();
            if let Some((entity, old)) = self.slots.get_mut(index) {
                if id != *old {
                    commands.entity(*entity).try_insert(Mesh3d(mesh));
                    *old = id;
                }
                continue;
            }
            let entity = commands
                .spawn((
                    PixelWorldTruckLayer,
                    Mesh3d(mesh),
                    MeshMaterial3d(material.clone()),
                    MeshTag::new(index as u32),
                    Transform::IDENTITY,
                    layer(),
                    Pickable::IGNORE,
                    NoFrustumCulling,
                ))
                .id();
            self.slots.push((entity, id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;
    use crate::presentation::vehicle_voxel_mesher::bake_vehicle_voxel_meshes;

    #[test]
    fn truck_pose_matches_cpu_for_reverse_curves_and_bridge_ramps() {
        assert_eq!(std::mem::size_of::<TruckPose>(), 48);
        let catalog = bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry());
        for family in ["ural_01", "civ_truck_01"] {
            let mesh = catalog.get(family, VehicleMeshState::Empty).unwrap();
            let look = template(mesh);
            let center = Vec2::new(24., 12.);
            let facing = Vec2::new(0.6, 0.8);
            let slope = Vec2::new(0.12, -0.05);
            for travel in [(0., 0.), (1.2, 0.3), (-0.88, -0.41)] {
                let pose = TruckPose::new(
                    center,
                    facing,
                    4.,
                    mesh.ground_contact_y,
                    16.,
                    0.09,
                    travel,
                    slope,
                );
                let mut cpu = MeshBuf::default();
                stamp_vehicle_voxel(&mut cpu, mesh, center, facing, 4., 16., 0.09, travel);
                tilt_with_road(&mut cpu, 0, center, slope);
                let [x, y, base, contact] = pose.origin;
                let [fx, fy, inv, up] = pose.basis;
                let [distance, bend, gx, gy] = pose.motion;
                for (i, xyz) in look.positions.iter().enumerate() {
                    let [z, r_inv] = look.tiles[i];
                    let pivot = Vec2::from(look.uvs[i]);
                    let angle = -(distance - z * bend) * r_inv;
                    let point = pivot + Mat2::from_angle(angle) * (Vec2::from_slice(xyz) - pivot);
                    let offset = (Vec2::new(fx, fy) * point.x + Vec2::new(fy, -fx) * xyz[2]) * inv;
                    let h = base + (point.y - contact) * up + offset.dot(Vec2::new(gx, gy));
                    let world = Vec3::new(x + offset.x, h, -(y + offset.y));
                    assert!(
                        world.distance(Vec3::from(cpu.positions[i])) < 1e-5,
                        "{family} vertex {i}"
                    );
                }
            }
        }
    }
}
