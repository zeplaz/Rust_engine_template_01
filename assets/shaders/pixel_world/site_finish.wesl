// Voxel site layer. A tiled finish repeats inside its 128 px atlas slot and fades in from the
// slot's mean colour. uv_b is the repeat position; below zero the vertex is not tiled.
// CPU side: `pixel_world/site_material.rs`.

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_functions::get_tag;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};

@group(3) @binding(100)
var slot_means: texture_2d<f32>;

const TAG_STEPS: f32 = 1024.0;
const SLOT_PX: f32 = 128.0;

@fragment
fn fragment(vertex_output: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var in = vertex_output;
    let tag = get_tag(in.instance_index);
    let night_dim = f32((tag >> 10u) & 255u) / 255.0;
    let glow = f32((tag >> 18u) & 255u) / 255.0;
    @if(VERTEX_COLORS) {
        in.color = vec4<f32>(in.color.rgb * night_dim, in.color.a);
    }
    // Light a marked vertex gives off itself.
    var shine = vec3<f32>(0.0);
    @if(VERTEX_UVS_A && VERTEX_UVS_B && VERTEX_COLORS) {
        if (in.uv_b.y < -3.5) {
            // Sign: a little by day, full at night.
            shine = vec3<f32>(1.0, 0.07, 0.035) * clamp(in.uv_b.x, 0.0, 1.0) * mix(0.35, 1.0, glow);
        } else if (in.uv_b.y < -2.5) {
            in.color = vec4<f32>(in.color.rgb * glow, in.color.a);
        } else if (in.uv_b.y < -1.5) {
            let intensity = clamp(in.uv_b.x, 0.0, 1.0) * glow;
            in.uv = vec2<f32>(0.0);
            in.color = vec4<f32>(vec3<f32>(0.12, 0.2, 0.26) * night_dim, 1.0);
            shine = vec3<f32>(1.0, 0.75, 0.34) * intensity;
        }
    }
    var tiled = false;
    var cell = vec2<i32>(0);
    @if(VERTEX_UVS_A && VERTEX_UVS_B) {
        // Halfway to the untiled -1, so rounding at a face's origin stays tiled.
        if (in.uv_b.x > -0.5) {
            let stride = vec2<f32>(textureDimensions(slot_means));
            let side = stride * SLOT_PX;
            let at = clamp(floor(in.uv * stride), vec2<f32>(0.0), stride - 1.0);
            cell = vec2<i32>(at);
            let f = fract(in.uv_b);
            // Slot corners sit on texel centres, and the repeat runs up the image.
            in.uv = (at * SLOT_PX + 0.5 + vec2<f32>(f.x, 1.0 - f.y) * (SLOT_PX - 1.0)) / side;
            tiled = true;
        }
    }
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    if (any(shine > vec3<f32>(0.0))) {
        pbr_input.material.emissive = vec4<f32>(shine, 0.0);
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    @if(VERTEX_COLORS) {
        if (tiled) {
            let fade = f32(tag & 1023u) / TAG_STEPS;
            let mean = textureLoad(slot_means, cell, 0).rgb * in.color.rgb;
            let c = pbr_input.material.base_color;
            pbr_input.material.base_color = vec4<f32>(mix(mean, c.rgb, fade), c.a);
            pbr_input.N = normalize(mix(pbr_input.world_normal, pbr_input.N, fade));
        }
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
