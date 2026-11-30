// Vegetation flat layer (RND-02 GPU-C.2): axis-aligned instance quads from storage + small globals uniform.
// Vertex indices 0..5 expand a unit quad scaled by half extents; `instance_index` selects the row.
// Colours are linear RGBA (same space the old vertex-colour mesh carried); the overlay target is sRGB.

struct Globals {
    view_proj: mat4x4<f32>,
    quad_count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0)
var<uniform> globals: Globals;

struct VegQuad {
    // xy = centre (world tiles), zw = half extents.
    center_half: vec4<f32>,
    color: vec4<f32>,
}

@group(1) @binding(0)
var<storage, read> quads: array<VegQuad>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vs_main(
    @builtin(instance_index) instance_id: u32,
    @builtin(vertex_index) vertex_index: u32,
) -> VertexOutput {
    let corners = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let tri = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    let corner = corners[tri[vertex_index]];
    let last = select(0u, globals.quad_count - 1u, globals.quad_count > 0u);
    let safe_id = min(instance_id, last);
    let q = quads[safe_id];
    let world = q.center_half.xy + corner * q.center_half.zw;

    var out: VertexOutput;
    out.clip_position = globals.view_proj * vec4<f32>(world, 0.0, 1.0);
    out.color = q.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
