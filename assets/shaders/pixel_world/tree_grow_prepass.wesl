// Voxel trees, shadow and depth passes: the same plant sizes as `tree_grow.wesl`. Depth-only passes
// bind no material, so the zoom comes in the mesh tag.

import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag, mesh_position_local_to_world, mesh_normal_local_to_world};
import bevy_pbr::render::view_transformations::position_world_to_clip;

const FADE_BAND: f32 = 0.3;
const CROWN_EXPONENT: f32 = -0.4;

fn plant_scale(tag: u32, rank: f32) -> f32 {
    let keep = exp2(f32(tag & 0xFFFFu) / 4096.0 - 8.0);
    let built = exp2(f32(tag >> 16u) / 4096.0 - 8.0);
    let t = clamp((keep - rank) / (keep * FADE_BAND), 0.0, 1.0);
    let grown = t * t * (3.0 - 2.0 * t);
    return grown * pow(min(keep, 1.0) / min(built, 1.0), CROWN_EXPONENT);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let foot = vec3<f32>(v.uv.x, v.uv_b.x, v.uv.y);
    let local = foot + (v.position - foot) * plant_scale(get_tag(vertex_in.instance_index), v.uv_b.y);
    let world_from_local = get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_position_local_to_world(world_from_local, vec4<f32>(local, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(VERTEX_UVS_A) {
        out.uv = v.uv;
    }
    @if(VERTEX_UVS_B) {
        out.uv_b = v.uv_b;
    }
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS) {
        out.world_normal = mesh_normal_local_to_world(v.normal, vertex_in.instance_index);
    }
    @if(MOTION_VECTOR_PREPASS) {
        out.previous_world_position = out.world_position;
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    @if(VERTEX_COLORS) {
        out.color = v.color;
    }
    return out;
}
