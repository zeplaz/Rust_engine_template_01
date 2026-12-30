import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions::get_tag;
import bevy_pbr::render::view_transformations::position_world_to_clip;

struct TruckPose {
    origin: vec4<f32>,
    basis: vec4<f32>,
    motion: vec4<f32>,
}

@group(3) @binding(100) var<storage, read> poses: array<TruckPose>;

@vertex
fn vertex(raw: Vertex) -> VertexOutput {
    let v = decompress_vertex(raw, raw.instance_index);
    let pose = poses[get_tag(raw.instance_index)];
    var local = v.position;
    var normal = v.normal;
    if v.uv_b.y > 0.0 {
        // Signed wheel distance includes each wheel's offset in a bend.
        let angle = -(pose.motion.x - v.uv_b.x * pose.motion.y) * v.uv_b.y;
        let c = cos(angle);
        let s = sin(angle);
        let spin = mat2x2<f32>(vec2<f32>(c, s), vec2<f32>(-s, c));
        local = vec3<f32>(v.uv + spin * (local.xy - v.uv), local.z);
        normal = vec3<f32>(spin * normal.xy, normal.z);
    }
    let forward = pose.basis.xy;
    let right = vec2<f32>(forward.y, -forward.x);
    let delta = (forward * local.x + right * local.z) * pose.basis.z;
    let tile = pose.origin.xy + delta;
    let height = pose.origin.z + (local.y - pose.origin.w) * pose.basis.w + dot(delta, pose.motion.zw);
    let n = forward * normal.x + right * normal.z;
    var out: VertexOutput;
    out.world_position = vec4<f32>(tile.x, height, -tile.y, 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    let world_n = vec3<f32>(n.x, normal.y, -n.y);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    if dot(world_n, world_n) > 1e-8 {
        out.world_normal = normalize(world_n);
    }
    out.uv = vec2<f32>(0.0);
    out.uv_b = vec2<f32>(0.0);
    out.color = v.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = raw.instance_index;
    return out;
}
