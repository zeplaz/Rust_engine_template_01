// RND-02 / RND-12 — GPU frustum sphere cull for fire particle instances (GPU-CULL.1).
// DX-3 specializes the same compact/finalize kernel for PixelWorld tree rows (`TREE_CULL`).
// Book: GEA 4e Vol II §11.5.1.2 — sphere vs six planes (`h_i >= -radius`).
// Writes compacted instances + DrawIndirectArgs (raster) + DispatchIndirectArgs (expand).

struct DrawIndirectArgs {
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
}

/// wgpu / Bevy `DispatchIndirectArgs` — workgroup counts for `dispatch_workgroups_indirect`.
/// `x` ceil uses 64 to match `fire_particle.wgsl` expand `@workgroup_size(64)`.
struct DispatchIndirectArgs {
    x: u32,
    y: u32,
    z: u32,
}

// Each entry point references only its own layout. The raw WGSL loader does not expand directives.
struct TreeCullParams {
    footprint_min: vec2<f32>,
    footprint_max: vec2<f32>,
    instance_count: u32,
    bypass: u32,
    keep: f32,
    verts_per_instance: u32,
}

struct GpuTreeInstance {
    world_base_rank: vec4<f32>,
    species_stage_rand_burn: vec4<f32>,
    chunk_aabb: vec4<f32>,
    lod_flags: vec4<f32>,
}

@group(0) @binding(0) var<uniform> tree_params: TreeCullParams;
@group(0) @binding(1) var<storage, read> tree_instances: array<GpuTreeInstance>;
@group(0) @binding(2) var<storage, read_write> tree_compacted: array<GpuTreeInstance>;
@group(0) @binding(3) var<storage, read_write> tree_indirect: DrawIndirectArgs;
@group(0) @binding(4) var<storage, read_write> tree_visible_counter: atomic<u32>;

/// Mirror of `instance_cull.rs::overlaps_aabb`: touching edges stay visible.
fn overlaps_aabb(aabb: vec4<f32>) -> bool {
    return aabb.x <= tree_params.footprint_max.x
        && aabb.z >= tree_params.footprint_min.x
        && aabb.y <= tree_params.footprint_max.y
        && aabb.w >= tree_params.footprint_min.y;
}

@compute @workgroup_size(64, 1, 1)
fn tree_cull_compact(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if i >= tree_params.instance_count {
        return;
    }
    let row = tree_instances[i];
    if tree_params.bypass == 0u && !overlaps_aabb(row.chunk_aabb) {
        return;
    }
    let slot = atomicAdd(&tree_visible_counter, 1u);
    tree_compacted[slot] = row;
}

@compute @workgroup_size(1, 1, 1)
fn tree_finalize_indirect() {
    let visible = atomicLoad(&tree_visible_counter);
    // Fixed non-indexed template per survivor: (V, N, 0, 0).
    tree_indirect.vertex_count = tree_params.verts_per_instance;
    tree_indirect.instance_count = visible;
    tree_indirect.first_vertex = 0u;
    tree_indirect.first_instance = 0u;
}

struct CullParams {
    /// Inward planes as (n.xyz, d) — matches CPU `Plane4`.
    plane0: vec4<f32>,
    plane1: vec4<f32>,
    plane2: vec4<f32>,
    plane3: vec4<f32>,
    plane4: vec4<f32>,
    plane5: vec4<f32>,
    instance_count: u32,
    /// Expanded billboard verts per instance (fire draw uses 6 = two tris).
    verts_per_instance: u32,
}

struct GpuParticleInstance {
    world_xyz_heat: vec4<f32>,
    ember_class_radius_smoke: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: CullParams;
@group(0) @binding(1) var<storage, read> instances: array<GpuParticleInstance>;
@group(0) @binding(2) var<storage, read_write> compacted: array<GpuParticleInstance>;
@group(0) @binding(3) var<storage, read_write> indirect: DrawIndirectArgs;
@group(0) @binding(4) var<storage, read_write> visible_counter: atomic<u32>;
@group(0) @binding(5) var<storage, read_write> dispatch: DispatchIndirectArgs;

fn plane_h(plane: vec4<f32>, p: vec3<f32>) -> f32 {
    return dot(plane.xyz, p) + plane.w;
}

fn sphere_inside(center: vec3<f32>, radius: f32) -> bool {
    let r = max(radius, 0.0);
    if plane_h(params.plane0, center) < -r { return false; }
    if plane_h(params.plane1, center) < -r { return false; }
    if plane_h(params.plane2, center) < -r { return false; }
    if plane_h(params.plane3, center) < -r { return false; }
    if plane_h(params.plane4, center) < -r { return false; }
    if plane_h(params.plane5, center) < -r { return false; }
    return true;
}

@compute @workgroup_size(64, 1, 1)
fn cull_compact(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if i >= params.instance_count {
        return;
    }
    let row = instances[i];
    let center = row.world_xyz_heat.xyz;
    // Half-edge is a conservative horizontal radius for the billboard.
    let radius = max(row.ember_class_radius_smoke.z, 0.5);
    if !sphere_inside(center, radius) {
        return;
    }
    let slot = atomicAdd(&visible_counter, 1u);
    compacted[slot] = row;
}

@compute @workgroup_size(1, 1, 1)
fn finalize_indirect() {
    let visible = atomicLoad(&visible_counter);
    indirect.vertex_count = visible * params.verts_per_instance;
    indirect.instance_count = 1u;
    indirect.first_vertex = 0u;
    indirect.first_instance = 0u;
    // Expand workgroup size must stay locked to PARTICLE_WORKGROUP / fire_particle.wgsl.
    let expand_wg = 64u;
    dispatch.x = (visible + expand_wg - 1u) / expand_wg;
    dispatch.y = 1u;
    dispatch.z = 1u;
}
