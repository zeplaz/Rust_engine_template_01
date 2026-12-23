// Voxel trees, main pass: each plant is sized about its own foot for the zoom shown, so zooming
// grows and shrinks plants evenly instead of rebuilding them in steps.
// `tree_grow_prepass.wesl` does the same for shadows. CPU side: `pixel_world/tree_growth.rs`.

import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_functions::{get_world_from_local, get_tag, mesh_position_local_to_world, mesh_normal_local_to_world};
import bevy_pbr::render::view_transformations::position_world_to_clip;

/// Share of the kept ranks over which a plant grows in (`THIN_FADE_BAND`).
const FADE_BAND: f32 = 0.3;
/// Plant size against the share of plants kept (`crown_scale`).
const CROWN_EXPONENT: f32 = -0.4;

/// Size of a plant of thinning rank `rank`, against the size its mesh was built at.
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
    // uv = foot x, z; uv_b = foot height, thinning rank.
    let foot = vec3<f32>(v.uv.x, v.uv_b.x, v.uv.y);
    let local = foot + (v.position - foot) * plant_scale(get_tag(vertex_in.instance_index), v.uv_b.y);
    let world_from_local = get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_position_local_to_world(world_from_local, vec4<f32>(local, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_normal_local_to_world(v.normal, vertex_in.instance_index);
    @if(VERTEX_UVS_A) {
        out.uv = v.uv;
    }
    @if(VERTEX_UVS_B) {
        out.uv_b = v.uv_b;
    }
    @if(VERTEX_COLORS) {
        out.color = v.color;
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    return out;
}
