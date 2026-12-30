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
/// Struck or burnt ground (blast truth via the mask): soot, and the blackest char in it.
const SCORCH: vec3<f32> = vec3<f32>(0.20, 0.17, 0.14);
const CHAR: vec3<f32> = vec3<f32>(0.055, 0.047, 0.040);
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

/// Fire heat at `p`, blended over the nine tiles around it, so no tile corner shows.
fn fire_heat_at(p: vec2<f32>) -> f32 {
    let base = floor(p);
    let f = p - base;
    let near = array<vec2<f32>, 3>(0.5 * (1.0 - f) * (1.0 - f), 0.75 - (f - 0.5) * (f - 0.5), 0.5 * f * f);
    let t = vec2<i32>(base);
    var heat = 0.0;
    for (var y = 0; y < 3; y++) {
        for (var x = 0; x < 3; x++) {
            heat += near[x].x * near[y].y * fire_heat(t + vec2<i32>(x - 1, y - 1));
        }
    }
    return heat;
}

fn mask_state(tile: vec2<i32>) -> f32 {
    let extent = max(ground.extent.xy, vec2<f32>(1.0));
    let t = clamp(tile, vec2<i32>(0), vec2<i32>(extent) - vec2<i32>(1));
    let uv = (vec2<f32>(t) + vec2<f32>(0.5)) / extent;
    return textureSampleLevel(destruction_mask, destruction_samp, uv, 0.0).r * 255.0;
}

/// 1 where a tile is struck or burnt (x) and where it is destroyed (y).
fn tile_ruin(tile: vec2<i32>) -> vec2<f32> {
    let mask = mask_state(tile);
    return vec2<f32>(select(0.0, 1.0, mask >= MASK_DAMAGED), select(0.0, 1.0, mask >= MASK_DESTROYED));
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), p - i);
    let low = mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), f.x);
    let high = mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), f.x);
    return mix(low, high, f.y);
}

/// 0..1, from patches a tile wide down to grain.
fn rough(p: vec2<f32>) -> f32 {
    return 0.5 * noise(p * 1.7) + 0.3 * noise(p * 4.3) + 0.2 * noise(p * 11.0);
}

/// Scorched colour of the ground at `p`, in tiles. Damage is kept per tile, but its edge wanders
/// and frays, so no tile border shows.
fn scorched(ground_color: vec3<f32>, p: vec2<f32>) -> vec3<f32> {
    let base = vec2<i32>(floor(p - vec2<f32>(0.5)));
    let r00 = tile_ruin(base);
    let r10 = tile_ruin(base + vec2<i32>(1, 0));
    let r01 = tile_ruin(base + vec2<i32>(0, 1));
    let r11 = tile_ruin(base + vec2<i32>(1, 1));
    if (r00.x + r10.x + r01.x + r11.x < 0.5) {
        return ground_color;
    }
    // At most a quarter tile: farther would reach tiles the test above has not seen.
    let wander = 0.5 * (vec2<f32>(rough(p * 0.9), rough(p * 0.9 + vec2<f32>(37.0, 11.0))) - vec2<f32>(0.5));
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), clamp(p + wander - vec2<f32>(0.5) - vec2<f32>(base), vec2<f32>(0.0), vec2<f32>(1.0)));
    let ruin = mix(mix(r00, r10, f.x), mix(r01, r11, f.x), f.y);
    let grain = rough(p + vec2<f32>(5.0, 71.0));
    let burnt = smoothstep(0.3, 0.8, ruin.x + 0.25 * (grain - 0.5));
    let broken = smoothstep(0.3, 0.8, ruin.y) * smoothstep(0.5, 0.66, rough(p * 1.6 + vec2<f32>(91.0, 3.0)));
    let soot = mix(CHAR, SCORCH, smoothstep(0.3, 0.75, grain));
    return mix(ground_color, mix(soot, RUBBLE * 0.7, 0.7 * broken), 0.88 * burnt);
}

/// Height scar between tile centres.
fn scar_at(p: vec2<f32>) -> f32 {
    let q = p - vec2<f32>(0.5);
    let base = floor(q);
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), q - base);
    let t = vec2<i32>(base);
    let low = mix(scar_signed(t), scar_signed(t + vec2<i32>(1, 0)), f.x);
    let high = mix(scar_signed(t + vec2<i32>(0, 1)), scar_signed(t + vec2<i32>(1, 1)), f.x);
    return mix(low, high, f.y);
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
    let at = vec2<f32>(in.world_position.x, -in.world_position.z);
    pbr_input.material.base_color = vec4<f32>(scorched(pbr_input.material.base_color.rgb, at), pbr_input.material.base_color.a);
    // VD-6: height scars without a mask bit (rubble heaps / shallow bowls).
    let scar = scar_at(at);
    if (scar > 0.08) {
        let c = pbr_input.material.base_color.rgb;
        let w = clamp((scar - 0.08) * 1.6, 0.0, 0.85);
        pbr_input.material.base_color = vec4<f32>(mix(c, RUBBLE, w), pbr_input.material.base_color.a);
    } else if (scar < -0.08) {
        let c = pbr_input.material.base_color.rgb;
        let w = clamp((-scar - 0.08) * 1.6, 0.0, 0.85);
        pbr_input.material.base_color = vec4<f32>(mix(c, SCORCH, w), pbr_input.material.base_color.a);
    }
    // Burning ground: darken toward char and glow with the fire's heat.
    var heat = fire_heat_at(at);
    if (heat > 0.01) {
        // The edge of the hot ground wanders and frays instead of following the tiles.
        let sway = vec2<f32>(rough(at * 1.3), rough(at * 1.3 + vec2<f32>(19.0, 47.0))) - vec2<f32>(0.5);
        heat = fire_heat_at(at + 0.9 * sway) * (0.55 + 0.9 * rough(at * 2.1 + vec2<f32>(7.0, 3.0)));
        heat = clamp(heat, 0.0, 1.0) * smoothstep(0.03, 0.3, heat);
        let c = pbr_input.material.base_color.rgb;
        pbr_input.material.base_color = vec4<f32>(mix(c, SCORCH, 0.6 * heat), pbr_input.material.base_color.a);
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4<f32>(out.color.rgb + EMBER * heat * heat * 0.35, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
