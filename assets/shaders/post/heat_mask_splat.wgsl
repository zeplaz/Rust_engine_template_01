// DX-5a — GPU screen heat mask (half-res R32F storage).
// Splats FireVisualGpuInstance rows + blast cores into UV space using the PixelWorld view.
// Soft depth: fade when the source is below the focus-height ground plane (true depth-prepass residual).
// Asset path: `shaders/post/heat_mask_splat.wgsl`.

struct HeatMaskUniforms {
    // Columns of the view-projection matrix (world → clip).
    view_proj_c0: vec4<f32>,
    view_proj_c1: vec4<f32>,
    view_proj_c2: vec4<f32>,
    view_proj_c3: vec4<f32>,
    eye: vec4<f32>,          // xyz = eye, w = focus_height
    mask_size: vec2<f32>,
    time_secs: f32,
    fire_count: u32,
    blast_count: u32,
    enabled: u32,
    strength: f32,
    _pad: f32,
}

struct FireVisualInstance {
    chunk_xy_heat_lum: vec4<f32>,
    world_xyz_radius: vec4<f32>,
    smoke_ember_vis_priority: vec4<f32>,
    smoke_color_toxic: vec4<f32>,
    fog_rgb_combust_ord: vec4<f32>,
}

struct BlastCore {
    // xyz = world position (tile X, height, -tile Y), w = radius (world units)
    world_xyz_radius: vec4<f32>,
    // x = strength 0..1, yzw unused
    params: vec4<f32>,
}

@group(0) @binding(0) var mask: texture_storage_2d<r32float, read_write>;
@group(0) @binding(1) var<uniform> u: HeatMaskUniforms;
@group(0) @binding(2) var<storage, read> fire_instances: array<FireVisualInstance>;
@group(0) @binding(3) var<storage, read> blast_cores: array<BlastCore>;

fn project_uv(world: vec3<f32>) -> vec3<f32> {
    let clip = u.view_proj_c0 * world.x
        + u.view_proj_c1 * world.y
        + u.view_proj_c2 * world.z
        + u.view_proj_c3;
    let w = max(clip.w, 1e-4);
    let ndc = clip.xyz / w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 1.0 - (ndc.y * 0.5 + 0.5));
    return vec3<f32>(uv, ndc.z);
}

fn soft_depth(world_y: f32, ndc_z: f32) -> f32 {
    // Height vs focus plane (true depth-prepass still parked — no PixelWorld depth texture yet).
    let dh = world_y - u.eye.w;
    let height = smoothstep(-2.0, 1.5, dh);
    // Far NDC → fade heat behind the near shelf / distant background.
    let depth_fade = 1.0 - smoothstep(0.55, 0.98, ndc_z);
    return height * depth_fade;
}

fn splat_disk(uv: vec2<f32>, radius_uv: f32, heat: f32) {
    let dims = vec2<i32>(textureDimensions(mask));
    let r_px = max(radius_uv * max(u.mask_size.x, u.mask_size.y), 1.5);
    let cx = i32(uv.x * u.mask_size.x);
    let cy = i32(uv.y * u.mask_size.y);
    let r_i = i32(ceil(r_px));
    for (var dy = -r_i; dy <= r_i; dy++) {
        for (var dx = -r_i; dx <= r_i; dx++) {
            let px = cx + dx;
            let py = cy + dy;
            if px < 0 || py < 0 || px >= dims.x || py >= dims.y {
                continue;
            }
            let d = length(vec2<f32>(f32(dx), f32(dy))) / r_px;
            if d > 1.0 {
                continue;
            }
            let contrib = heat * (1.0 - d * d) * u.strength;
            let coord = vec2<i32>(px, py);
            let prev = textureLoad(mask, coord).r;
            textureStore(mask, coord, vec4<f32>(max(prev, contrib), 0.0, 0.0, 0.0));
        }
    }
}

@compute @workgroup_size(8, 8, 1)
fn clear_mask(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(mask);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    textureStore(mask, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(0.0));
}

@compute @workgroup_size(64, 1, 1)
fn splat_fire(@builtin(global_invocation_id) gid: vec3<u32>) {
    if u.enabled == 0u || gid.x >= u.fire_count {
        return;
    }
    let inst = fire_instances[gid.x];
    let heat = inst.chunk_xy_heat_lum.z;
    if heat < 0.02 {
        return;
    }
    let world = inst.world_xyz_radius.xyz;
    let proj = project_uv(world);
    if proj.x < -0.05 || proj.x > 1.05 || proj.y < -0.05 || proj.y > 1.05 || proj.z < -1.0 || proj.z > 1.0 {
        return;
    }
    let depth = soft_depth(world.y, proj.z);
    if depth <= 0.01 {
        return;
    }
    let radius_m = max(inst.world_xyz_radius.w, 1.0);
    // ~tile radius → UV (coarse; view distance scales via strength only).
    let radius_uv = clamp(radius_m * 0.004, 0.008, 0.06);
    splat_disk(proj.xy, radius_uv, heat * depth);
}

@compute @workgroup_size(64, 1, 1)
fn splat_blast(@builtin(global_invocation_id) gid: vec3<u32>) {
    if u.enabled == 0u || gid.x >= u.blast_count {
        return;
    }
    let b = blast_cores[gid.x];
    let heat = b.params.x;
    if heat < 0.02 {
        return;
    }
    let world = b.world_xyz_radius.xyz;
    let proj = project_uv(world);
    if proj.x < -0.05 || proj.x > 1.05 || proj.y < -0.05 || proj.y > 1.05 {
        return;
    }
    let depth = soft_depth(world.y, proj.z);
    if depth <= 0.01 {
        return;
    }
    let radius_uv = clamp(b.world_xyz_radius.w * 0.005, 0.012, 0.08);
    splat_disk(proj.xy, radius_uv, heat * depth);
}
