// Bevy 0.20 WESL (imports via `import`; material group 3).
// DESTROY-T2 — PixelWorld ground: lit StandardMaterial (bake albedo) + destruction mask.
// Extension of StandardMaterial: bindings 0..99 are the standard material's, ours start at 100.
// Fragment only: ground tops are merged into strips many tiles long, so moving a vertex for one
// destroyed tile would tilt the whole strip and open a hole to the sky. The mask tints instead.
// World XY tiles: mesh uses (x, h, -y); tile = (floor(x), floor(-z)).

import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};

struct GroundMaskUniform {
    /// xy = world width/height in tiles; zw unused
    extent: vec4<f32>,
}

@group(3) @binding(100)
var<uniform> ground: GroundMaskUniform;
@group(3) @binding(101)
var destruction_mask: texture_2d<f32>;
@group(3) @binding(102)
var destruction_samp: sampler;
// GPU-B scorch authority: R = live fire heat per world tile (same field the 2D overlay shows).
@group(3) @binding(103)
var scorch_tex: texture_2d<f32>;
@group(3) @binding(104)
var scorch_samp: sampler;
// VD-6: packed signed ground delta (0.5 = flat, >0.5 rubble heap, <0.5 crater bowl).
@group(3) @binding(105)
var ground_scar_tex: texture_2d<f32>;
@group(3) @binding(106)
var ground_scar_samp: sampler;

// CPU packs state in .r as 0/1/2 (u8): intact / damaged (crater) / destroyed.
const MASK_DAMAGED: f32 = 0.5;
const MASK_DESTROYED: f32 = 1.5;
/// Crater ground (blast truth via the mask): charred soot.
const SCORCH: vec3<f32> = vec3<f32>(0.20, 0.17, 0.14);
/// Rubble heap surface (positive ground delta): broken masonry brown.
const RUBBLE: vec3<f32> = vec3<f32>(0.42, 0.36, 0.30);
/// Burning ground glow (fire heat from the scorch field).
const EMBER: vec3<f32> = vec3<f32>(1.0, 0.36, 0.08);

fn fire_heat(tile: vec2<i32>) -> f32 {
    let dims = vec2<f32>(textureDimensions(scorch_tex));
    if (dims.x < 2.0) {
        return 0.0;
    }
    let uv = (vec2<f32>(tile) + vec2<f32>(0.5)) / dims;
    return textureSampleLevel(scorch_tex, scorch_samp, uv, 0.0).r;
}

/// Fire heat between tile centres, so burning ground has no square edges.
fn fire_heat_at(p: vec2<f32>) -> f32 {
    let q = p - vec2<f32>(0.5);
    let base = floor(q);
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), q - base);
    let t = vec2<i32>(base);
    let low = mix(fire_heat(t), fire_heat(t + vec2<i32>(1, 0)), f.x);
    let high = mix(fire_heat(t + vec2<i32>(0, 1)), fire_heat(t + vec2<i32>(1, 1)), f.x);
    return mix(low, high, f.y);
}

fn mask_state(tile: vec2<i32>) -> f32 {
    let extent = max(ground.extent.xy, vec2<f32>(1.0));
    let t = clamp(tile, vec2<i32>(0), vec2<i32>(extent) - vec2<i32>(1));
    let uv = (vec2<f32>(t) + vec2<f32>(0.5)) / extent;
    return textureSampleLevel(destruction_mask, destruction_samp, uv, 0.0).r * 255.0;
}

fn scar_signed(tile: vec2<i32>) -> f32 {
    let dims = vec2<f32>(textureDimensions(ground_scar_tex));
    if (dims.x < 2.0) {
        return 0.0;
    }
    let uv = (vec2<f32>(tile) + vec2<f32>(0.5)) / dims;
    // Packed: 0.5 = flat → signed −1..1
    return textureSampleLevel(ground_scar_tex, ground_scar_samp, uv, 0.0).r * 2.0 - 1.0;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    // Crater scorch / rubble tint, per pixel (merged top quads span many tiles, so not per vertex).
    let tile = vec2<i32>(i32(floor(in.world_position.x)), i32(floor(-in.world_position.z)));
    let mask = mask_state(tile);
    if (mask >= MASK_DESTROYED) {
        let c = pbr_input.material.base_color.rgb;
        pbr_input.material.base_color = vec4<f32>(mix(c, RUBBLE, 0.75), pbr_input.material.base_color.a);
    } else if (mask >= MASK_DAMAGED) {
        let c = pbr_input.material.base_color.rgb;
        pbr_input.material.base_color = vec4<f32>(mix(c, SCORCH, 0.8), pbr_input.material.base_color.a);
    }
    // VD-6: height scars without a mask bit (rubble heaps / shallow bowls).
    let scar = scar_signed(tile);
    if (scar > 0.08) {
        let c = pbr_input.material.base_color.rgb;
        let w = clamp(scar * 1.4, 0.0, 0.85);
        pbr_input.material.base_color = vec4<f32>(mix(c, RUBBLE, w), pbr_input.material.base_color.a);
    } else if (scar < -0.08) {
        let c = pbr_input.material.base_color.rgb;
        let w = clamp((-scar) * 1.4, 0.0, 0.85);
        pbr_input.material.base_color = vec4<f32>(mix(c, SCORCH, w), pbr_input.material.base_color.a);
    }
    // Burning ground: darken toward char and glow with the fire's heat.
    let heat = fire_heat_at(vec2<f32>(in.world_position.x, -in.world_position.z));
    if (heat > 0.01) {
        let c = pbr_input.material.base_color.rgb;
        pbr_input.material.base_color = vec4<f32>(mix(c, SCORCH, 0.6 * heat), pbr_input.material.base_color.a);
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4<f32>(out.color.rgb + EMBER * heat * heat * 0.35, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
