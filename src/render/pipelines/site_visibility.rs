//! Compact site indices directly into the draw stream. The indirect instance
//! count is also the append counter, so no finalize pass or CPU readback is needed.

use super::{GpuSiteInstance, SITE_TEMPLATE_VERTS_BOX};
use bevy::prelude::*;
use bevy::render::{render_resource::*, renderer::RenderDevice, RenderStartup};

const LANES: u32 = 128;

#[derive(Resource)]
pub(super) struct SiteVisibilityPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
    reset: Buffer,
}

// WebGPU clip space: -w <= x,y <= w and 0 <= z <= w. Keep planes
// unnormalized: infinite reverse-Z gives a constant, always-inside z plane.
fn clip_planes(vp: Mat4) -> [[f32; 4]; 6] {
    let (x, y, z, w) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    [w + x, w - x, w + y, w - y, z, w - z].map(|v| v.to_array())
}

fn dispatch_size(count: u32) -> (u32, u32) {
    let groups = count.div_ceil(LANES);
    let y = groups.div_ceil(65535).max(1);
    (groups.div_ceil(y), y)
}

pub(super) fn register(render_app: &mut SubApp) {
    render_app.add_systems(RenderStartup, init_site_visibility_pipeline);
}

fn init_site_visibility_pipeline(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
) {
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let layout = BindGroupLayoutDescriptor {
        label: "site_visibility".into(),
        entries: vec![
            entry(0, BufferBindingType::Uniform),
            entry(1, BufferBindingType::Storage { read_only: true }),
            entry(2, BufferBindingType::Storage { read_only: false }),
            entry(3, BufferBindingType::Storage { read_only: false }),
        ],
    };
    let pipeline = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("site_visibility".into()),
        layout: vec![layout.clone()],
        shader: assets.load("shaders/cull/site_visibility.wgsl"),
        entry_point: Some("compact_sites".into()),
        ..default()
    });
    let reset = device.create_buffer_with_data(&BufferInitDescriptor {
        label: Some("site_empty_draw"),
        contents: bytemuck::cast_slice(&[SITE_TEMPLATE_VERTS_BOX, 0, 0, 0]),
        usage: BufferUsages::COPY_SRC,
    });
    commands.insert_resource(SiteVisibilityPipeline {
        layout,
        pipeline,
        reset,
    });
}

impl SiteVisibilityPipeline {
    pub(super) fn ready(&self, cache: &PipelineCache) -> bool {
        cache.get_compute_pipeline(self.pipeline).is_some()
    }

    pub(super) fn encode(
        &self,
        device: &RenderDevice,
        cache: &PipelineCache,
        encoder: &mut CommandEncoder,
        instances: &Buffer,
        visible: &Buffer,
        args: &Buffer,
        view_proj: Mat4,
        count: u32,
    ) {
        // Ordered copy before dispatch, including zero rows. Never clear from
        // invocation zero: other workgroups may already have appended indices.
        encoder.copy_buffer_to_buffer(&self.reset, 0, args, 0, 16);
        let Some(pipeline) = cache.get_compute_pipeline(self.pipeline) else {
            return;
        };
        if count == 0 {
            return;
        }
        let bytes = u64::from(count) * size_of::<GpuSiteInstance>() as u64;
        assert!(instances.size() >= bytes && visible.size() >= u64::from(count) * 4);
        let planes = device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("site_clip_planes"),
            contents: bytemuck::bytes_of(&clip_planes(view_proj)),
            usage: BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(
            "site_visibility",
            &cache.get_bind_group_layout(&self.layout),
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: planes.as_entire_binding(),
                },
                // Bind only live rows. WGSL arrayLength must exclude spare capacity.
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: instances,
                        offset: 0,
                        size: BufferSize::new(bytes),
                    }),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: visible.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: args.as_entire_binding(),
                },
            ],
        );
        let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor {
            label: Some("site_visibility"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        let (x, y) = dispatch_size(count);
        pass.dispatch_workgroups(x, y, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    #[test]
    fn site_dispatch_covers_partial_and_large_batches() {
        for n in [1, 127, 128, 129, 15613, 65535 * LANES, 65535 * LANES + 1] {
            let (x, y) = dispatch_size(n);
            assert!(x <= 65535 && y <= 65535);
            assert!(x * y * LANES >= n);
            assert!((x - 1) * y * LANES < n);
        }
        assert_eq!(size_of::<GpuSiteInstance>(), 64);
    }

    #[test]
    fn reverse_z_keeps_distant_geometry_but_rejects_behind_eye() {
        let vp = PerspectiveProjection::default().get_clip_from_view();
        let planes = clip_planes(vp);
        let inside = |p: Vec3| {
            planes
                .iter()
                .all(|v| Vec4::from_array(*v).dot(p.extend(1.)) >= 0.)
        };
        assert!(inside(Vec3::new(0., -1., -100000.)));
        assert!(!inside(Vec3::Z));
        assert!(!inside(Vec3::new(100., 0., -1.)));
    }
}
