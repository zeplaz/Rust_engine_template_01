// Bevy 0.20 WESL (imports via `import`; material group 3).
// PixelWorld3D water — GPU-D: the static grid has one vertex per field-texel corner; the VS lifts
// each corner to the highest wet surface around it, the FS draws exactly the wet texels, lit by
// the scene sun / ambient / shadows / fog like the ground, with a flow-advected ripple.
// DF-3 field: R=depth01 (sqrt-encoded), GB=flow, A=foam. Bed: 16-bit voxel column top (R hi, G lo).
// CPU mirror of the sheet heights: `corner_surface` in `src/render/pixel_world/water_gpu.rs`.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_position_local_to_clip};
import bevy_pbr::render::pbr_fragment::pbr_input_from_vertex_output;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::pbr_types::{STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND, STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT};

struct WaterField3dUniform {
    time_secs: f32,
    zoom_alpha: f32,
    height_scale: f32,
    lift: f32,
    // xy = origin tiles, zw = extent tiles
    origin_extent: vec4<f32>,
    // xy = bed_min_h, bed_range (world Y units)
    bed_range: vec4<f32>,
    highlights: vec4<f32>,
    surface: vec4<f32>,
    waves: vec4<f32>,
    glints: vec4<f32>,
}

@group(3) @binding(0)
var<uniform> material: WaterField3dUniform;
@group(3) @binding(1)
var field_tex: texture_2d<f32>;
@group(3) @binding(2)
var field_samp: sampler;
@group(3) @binding(3)
var bed_tex: texture_2d<f32>;
@group(3) @binding(4)
var bed_samp: sampler;
@group(3) @binding(5)
var ink_tex: texture_2d<f32>;
@group(3) @binding(6)
var ink_samp: sampler;
@group(3) @binding(7)
var layer_tex: texture_2d<f32>;

// ONE water look (flat + voxel share this block verbatim; test water_look_ramps_match).
// Deep, slightly green-blue body. Blending is linear: a bed showing through 30 % reads as ~60 %
// on screen and greys a shallow river out, so water is near opaque from ~1.4 m (R 0.12) and only
// films (under ~0.5 m) let the bed through. The old pale ramp lit up to a flat sky-blue sheet.
const WATER_DEEP: vec3<f32> = vec3<f32>(0.018, 0.080, 0.240);
const WATER_MID: vec3<f32> = vec3<f32>(0.035, 0.160, 0.360);
const WATER_SHALLOW: vec3<f32> = vec3<f32>(0.060, 0.250, 0.420);
const FOAM: vec3<f32> = vec3<f32>(0.88, 0.93, 0.96);
const WATER_ALPHA_BASE: f32 = 0.55;
const WATER_ALPHA_DEPTH: f32 = 0.42;
const WATER_ALPHA_MAX: f32 = 0.97;
// Encoded depth over which the bottom goes out of sight (1 m to 4 m). Past it the pale sand of an old
// river channel no longer shows as a stripe through a flood that also covers dark forest ground.
const BED_FADES_FROM: f32 = 0.10;
const BED_GONE_AT: f32 = 0.204;
// Share of the lit colour pulled back to the water hue (voxel view; the flat view is unlit).
const WATER_HUE_KEEP: f32 = 0.85;

// ONE flow look (flat + voxel share this block verbatim; test water_flow_look_matches).
// Two-phase flow map: the ripple is read at `p - flow * t`, so it travels with the local flow at
// its speed (downstream, whatever the river's axis). Two layers half a cycle apart cross-fade, so
// the shift stays bounded: no world-scale phase (no moire) and still water only breathes.
const FLOW_CYCLE_S: f32 = 2.4;
// Pattern travel in tiles / s at encoded speed 1 (FLOW_SPEED_SCALE = 4 m/s).
const FLOW_TILES_PER_S: f32 = 1.2;
// Ripple cells per tile.
const RIPPLE_FREQ: f32 = 1.7;
// Streaks: the ripple is averaged over taps along the current (tiles at encoded speed 1), so
// moving water shows lanes drawn out downstream instead of round blobs.
const STREAK_TAPS: i32 = 5;
const STREAK_LEN_TILES: f32 = 2.6;
// Slicks: a broad, slow pattern on the same flow (body variation without noise).
const SLICK_FREQ: f32 = 0.35;
// Field encodings (gpu_field.rs): depth01 = sqrt(depth / 96 m), flow 1 = 4 m/s.
const DEPTH_SCALE_M: f32 = 96.0;
const FLOW_SPEED_MPS: f32 = 4.0;

fn ripple_hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q = q + dot(q, q.yx + vec2<f32>(33.33));
    return fract((q.x + q.y) * q.x);
}

fn ripple_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = ripple_hash(i);
    let b = ripple_hash(i + vec2<f32>(1.0, 0.0));
    let c = ripple_hash(i + vec2<f32>(0.0, 1.0));
    let d = ripple_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn ripple_layer(p: vec2<f32>) -> f32 {
    return ripple_noise(p) * 0.65 + ripple_noise(p * 2.3 + vec2<f32>(17.1, 5.3)) * 0.35;
}

// Two-phase advected pattern, 0..1, at world tile point `p` for encoded flow (-1..1 per axis).
fn flow_phase(p: vec2<f32>, flow: vec2<f32>, t: f32, cycle: f32, freq: f32) -> f32 {
    let ph0 = fract(t / cycle);
    let ph1 = fract(t / cycle + 0.5);
    let travel = flow * (FLOW_TILES_PER_S * cycle);
    let a = ripple_layer((p - travel * ph0) * freq);
    let b = ripple_layer((p - travel * ph1) * freq + vec2<f32>(37.0, 11.0));
    // Each layer weighs 0 where its phase wraps and 1 half a cycle later.
    return mix(b, a, 1.0 - abs(1.0 - 2.0 * ph0));
}

// Surface ripple (normals): one advected sample.
fn flow_bump(p: vec2<f32>, flow: vec2<f32>, t: f32) -> f32 {
    return flow_phase(p, flow, t, FLOW_CYCLE_S, RIPPLE_FREQ);
}

// Colour ripple: the advected pattern drawn out along the current (streak lanes), contrast
// restored where it moves. Still water keeps the round, breathing pattern.
fn flow_ripple(p: vec2<f32>, flow: vec2<f32>, t: f32) -> f32 {
    var acc = 0.0;
    for (var i = 0; i < STREAK_TAPS; i = i + 1) {
        let s = (f32(i) / f32(STREAK_TAPS - 1) - 0.5) * STREAK_LEN_TILES;
        acc = acc + flow_phase(p - flow * s, flow, t, FLOW_CYCLE_S, RIPPLE_FREQ);
    }
    let r = acc / f32(STREAK_TAPS);
    let gain = 1.0 + 1.2 * clamp(length(flow) * 2.5, 0.0, 1.0);
    return clamp(0.5 + (r - 0.5) * gain, 0.0, 1.0);
}

// Broad slow slicks riding the same flow.
fn flow_slick(p: vec2<f32>, flow: vec2<f32>, t: f32) -> f32 {
    return flow_phase(p, flow, t, FLOW_CYCLE_S * 3.0, SLICK_FREQ);
}

// Ripple fades out before its cells shrink to pixel size (zoomed-out moire).
fn ripple_aa(p: vec2<f32>) -> f32 {
    let w = max(fwidth(p.x), fwidth(p.y)) * RIPPLE_FREQ * 2.3;
    return clamp(1.5 - w * 1.5, 0.0, 1.0);
}

// White water where flow breaks: Froude number ~1+ (breach fronts, spillways, rapids) or very
// fast water. A calm river at 1-2 m/s (Fr ~0.2-0.5) stays clear: speed alone foamed every river.
fn water_foam(depth01: f32, speed: f32) -> f32 {
    let h = max(depth01 * depth01 * DEPTH_SCALE_M, 0.05);
    let v = speed * FLOW_SPEED_MPS;
    let froude = v / sqrt(9.81 * h);
    return clamp(smoothstep(0.8, 1.8, froude) + smoothstep(3.0, 6.0, v) * 0.5, 0.0, 1.0);
}

// Drawn ink (water_ink.rs): the artist's swatches ride the same flow. RGB = strokes around 0.5,
// A = the foam swatch's paper gaps.
const INK_PX: f32 = 256.0;
// Tiles one swatch covers.
const INK_TILES: f32 = 9.0;
const INK_STROKE: f32 = 0.55;
// Encoded flow below this is still water: just above the 8-bit texture's rounding.
const STILL_FLOW: f32 = 0.012;

// Two-phase advected swatch at `p`. The mip comes from the pixel's size in tiles.
fn ink_at(p: vec2<f32>, flow: vec2<f32>, t: f32) -> vec4<f32> {
    let w = max(fwidth(p.x), fwidth(p.y)) * INK_PX / INK_TILES;
    let lod = log2(max(w, 1.0));
    let ph0 = fract(t / FLOW_CYCLE_S);
    let ph1 = fract(t / FLOW_CYCLE_S + 0.5);
    let travel = flow * (FLOW_TILES_PER_S * FLOW_CYCLE_S);
    let a = textureSampleLevel(ink_tex, ink_samp, (p - travel * ph0) / INK_TILES, lod);
    let b = textureSampleLevel(ink_tex, ink_samp, (p - travel * ph1) / INK_TILES + vec2<f32>(0.37, 0.61), lod);
    return mix(b, a, 1.0 - abs(1.0 - 2.0 * ph0));
}

// Water colour from depth / flow / foam / shoreline (the flat view draws it as is).
fn water_tint(depth01: f32, speed: f32, foam01: f32, shoreline: f32, rip: f32, slick: f32, ink: vec4<f32>, aa: f32) -> vec4<f32> {
    var tint = mix(WATER_SHALLOW, WATER_MID, smoothstep(0.05, 0.35, depth01));
    // R is sqrt-encoded: 0.35 ~ 12 m, 0.6 ~ 35 m.
    tint = mix(tint, WATER_DEEP, smoothstep(0.35, 0.6, depth01));
    // Moving water shows its streaks; still water only faintly. Slicks vary the body slowly.
    let motion = clamp(speed * 2.5, 0.0, 1.0);
    tint = tint * (1.0 + (rip - 0.5) * aa * (0.10 + 0.30 * motion)) * (1.0 + (slick - 0.5) * 0.22);
    // The drawn strokes shade the water; fast water shows them more.
    tint = tint * (vec3<f32>(1.0) + (ink.rgb - vec3<f32>(0.5)) * 2.0 * INK_STROKE * (0.6 + 0.4 * motion));
    // Foam: flecks on the streaks, only where the water breaks.
    let foam_w = smoothstep(0.1, 0.8, foam01);
    let fleck = max(smoothstep(0.56, 0.74, rip) * aa, smoothstep(0.35, 0.75, ink.a));
    tint = mix(tint, FOAM, clamp(foam_w * fleck * 0.75 + shoreline * 0.4, 0.0, 0.8));
    let alpha = WATER_ALPHA_BASE + smoothstep(0.02, 0.12, depth01) * WATER_ALPHA_DEPTH
        + foam_w * fleck * 0.25 + shoreline * 0.1;
    return vec4<f32>(tint, alpha);
}
// One extracted layer: xy still-water velocity in tiles/s, z opacity, w repeat span in tiles.
// `p` and `flow` are in picture space. A current carries the layer along itself at the layer's own
// speed. Only still water uses the compass direction. `rust_engine_mcp/wave_flow.py` previews this.
const LAYER_CYCLE_S: f32 = 5.0;
// How far curves bend (tiles).
const LAYER_BEND: f32 = 1.1;

// One life of the pattern: fades in, travels and fades out. Every life, and every patch of water,
// reads another part of the mask, so the tile never shows as a repeat.
fn layer_life(p: vec2<f32>, velocity: vec2<f32>, t: f32, shift: f32, span: f32, lod: f32) -> vec4<f32> {
    let life = t / LAYER_CYCLE_S + shift;
    let seed = floor(life) % 64.0 + shift * 34.0;
    let q = (p - velocity * ((fract(life) - 0.5) * LAYER_CYCLE_S)) / span;
    let patch_at = ripple_noise(q * 1.7 + vec2<f32>(seed * 3.7, seed * 1.3)) * 6.0;
    let n = floor(patch_at);
    let uv_a = q + fract(vec2<f32>(0.754, 0.569) * (n + seed * 5.0));
    let uv_b = q + fract(vec2<f32>(0.754, 0.569) * (n + 1.0 + seed * 5.0));
    let a = textureSampleLevel(layer_tex, ink_samp, uv_a, lod);
    let b = textureSampleLevel(layer_tex, ink_samp, uv_b, lod);
    return mix(a, b, smoothstep(0.3, 0.7, fract(patch_at)))
        * smoothstep(0.0, 0.7, 1.0 - abs(1.0 - 2.0 * fract(life)));
}

fn drifting_layer(p: vec2<f32>, flow: vec2<f32>, t: f32, layer: vec4<f32>, footprint: f32) -> vec4<f32> {
    let span = max(layer.w, 1.0);
    let lod = log2(max(1.0, footprint * INK_PX / span));
    let current = length(flow);
    let downstream = flow / max(current, 1e-4) * length(layer.xy);
    let velocity = mix(layer.xy, downstream, smoothstep(STILL_FLOW, STILL_FLOW * 3.0, current));
    // Slow broad bends and quicker small ones. Curves change shape as they pass through.
    let slow = p * 0.23 + vec2<f32>(t * 0.05, -t * 0.04);
    let quick = p * 0.71 + vec2<f32>(-t * 0.13, t * 0.11);
    let bend = vec2<f32>(ripple_noise(slow) + 0.35 * ripple_noise(quick),
                         ripple_noise(slow + vec2<f32>(19.3, 7.1)) + 0.35 * ripple_noise(quick + vec2<f32>(5.7, 31.9)));
    let q = p + (bend - vec2<f32>(0.675)) * (2.0 * LAYER_BEND);
    // Lives start at different times in different places, or the whole surface would pulse.
    let clock = t + ripple_noise(p * 0.08 + vec2<f32>(41.0, span)) * 2.0 * LAYER_CYCLE_S;
    let marks = layer_life(q, velocity, clock, 0.0, span, lod) + layer_life(q, velocity, clock, 0.5, span, lod);
    // Busy and calm stretches drift with the water.
    let busy = smoothstep(0.2, 0.7, ripple_noise((p - layer.xy * t * 0.3) * 0.11 + vec2<f32>(span, 3.0)));
    return marks * mix(0.45, 1.25, busy);
}

// The masks and compass angles are in picture space (y down), tactical y runs north, so flip once.
fn extracted_tint(world_xy: vec2<f32>, flow: vec2<f32>, t: f32, waves: vec4<f32>, glints: vec4<f32>, base: vec3<f32>) -> vec3<f32> {
    let flip = vec2<f32>(1.0, -1.0);
    let footprint = max(fwidth(world_xy.x), fwidth(world_xy.y));
    let wave = drifting_layer(world_xy * flip, flow * flip, t, waves, footprint).r;
    let light = drifting_layer(world_xy * flip, flow * flip, t, glints, footprint).g;
    let shade = mix(base, vec3<f32>(0.012, 0.068, 0.105), min(1.0, wave * waves.z));
    return mix(shade, vec3<f32>(0.85, 0.97, 1.0), min(1.0, light * glints.z));
}
// END flow look

// A texel draws water from this encoded depth up (`WET_R` in water_gpu.rs).
const WET_R: f32 = 0.054;
// FA-6: reach (texels) of the wide look read, so colour and flow change over a few tiles.
const LOOK_WIDE_TEXELS: f32 = 2.0;
// A corner with no wet texel tucks this far under its lowest bed (`DRY_TUCK`).
const DRY_TUCK: f32 = 1.0;
// Thinnest water over a texel's own column, as a fraction of height_scale (`FILM_FRAC`).
const FILM_FRAC: f32 = 0.003125;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn sample_field(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(field_tex, field_samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
}

// Bed texture texel `t` (display units): x = exact unterraced ground (RG, 16-bit),
// y = drawn voxel column top (BA, 16-bit); high byte first.
fn bed_y_at(t: vec2<i32>) -> vec2<f32> {
    let bed = round(textureLoad(bed_tex, t, 0) * 255.0);
    let b01 = vec2<f32>(bed.r * 256.0 + bed.g, bed.b * 256.0 + bed.a) / 65535.0;
    return material.bed_range.x + b01 * max(material.bed_range.y, 0.0001);
}

// Drawn surface of a wet texel: its true level, at least a film over its own column (mirror of
// `texel_surface`).
fn texel_y(bed: vec2<f32>, d: f32) -> f32 {
    let hs = material.height_scale;
    return max(bed.x + d * d * hs, bed.y + FILM_FRAC * hs) + material.lift;
}

// Highest wet surface among the (up to four) texels that share corner `c`; mirror of
// `corner_surface`. Dry texels have no say, so a dam or a bank never drags a sheet with it.
fn corner_y(c: vec2<i32>) -> f32 {
    let dims = vec2<i32>(textureDimensions(field_tex));
    var wet = -1.0e9;
    var lo = 1.0e9;
    for (var dy = -1; dy <= 0; dy = dy + 1) {
        for (var dx = -1; dx <= 0; dx = dx + 1) {
            let t = c + vec2<i32>(dx, dy);
            if t.x < 0 || t.y < 0 || t.x >= dims.x || t.y >= dims.y {
                continue;
            }
            let d = textureLoad(field_tex, t, 0).r;
            let bed = bed_y_at(t);
            lo = min(lo, bed.y);
            if d >= WET_R {
                wet = max(wet, texel_y(bed, d));
            }
        }
    }
    return select(lo - DRY_TUCK, wet, wet > -1.0e8);
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let dims = vec2<f32>(textureDimensions(field_tex));
    let corner = vec2<i32>(round(vertex.uv * dims));
    var local = vertex.position;
    local.y = corner_y(corner);

    let world_from_local = get_world_from_local(vertex.instance_index);
    out.position = mesh_position_local_to_clip(world_from_local, vec4<f32>(local, 1.0));
    out.world_position = world_from_local * vec4<f32>(local, 1.0);
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    out.uv = vertex.uv;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex.instance_index;
    }
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let origin = material.origin_extent.xy;
    let extent = max(material.origin_extent.zw, vec2<f32>(1.0));
    let dims = vec2<f32>(textureDimensions(field_tex));
    // Mesh space: X = tile x, Z = -tile y.
    let world_xy = vec2<f32>(in.world_position.x, -in.world_position.z);
    let uv = (world_xy - origin) / extent;

    // Exactly the wet texels: the shoreline is the wet tiles' edge, where the voxel columns step.
    let texel_f = floor(uv * dims);
    if min(texel_f.x, texel_f.y) < 0.0 || texel_f.x >= dims.x || texel_f.y >= dims.y {
        discard;
    }
    if textureLoad(field_tex, vec2<i32>(texel_f), 0).r < WET_R {
        discard;
    }

    // Look inputs filter across texels (smooth depth ramp and flow field). FA-6: colour and flow
    // are read over a few tiles, not one texel: a breach flood spreads 5-7 m deep beside a channel
    // 12-20 m deep (one-tile step), and a one-texel read cut the colour ramp and the advected
    // streaks along that line, so one body of water drew as two sheets meeting at a seam.
    let texel = sample_field(uv);
    let lw = vec2<f32>(LOOK_WIDE_TEXELS) / dims;
    let wide = (texel * 2.0
        + sample_field(uv + vec2<f32>(lw.x, 0.0)) + sample_field(uv - vec2<f32>(lw.x, 0.0))
        + sample_field(uv + vec2<f32>(0.0, lw.y)) + sample_field(uv - vec2<f32>(0.0, lw.y))
        + sample_field(uv + lw) + sample_field(uv - lw)
        + sample_field(uv + vec2<f32>(lw.x, -lw.y)) + sample_field(uv + vec2<f32>(-lw.x, lw.y))) / 10.0;
    // Dry taps read 0: near the shore the wide depth would thin out, so never below this texel's.
    let depth01 = max(wide.r, texel.r * 0.7);
    let flow = (wide.gb - vec2<f32>(0.5)) * 2.0;
    let speed = length(flow);

    let eps = vec2<f32>(1.5) / dims;
    let grad = abs(sample_field(uv + vec2<f32>(eps.x, 0.0)).r - sample_field(uv - vec2<f32>(eps.x, 0.0)).r)
        + abs(sample_field(uv + vec2<f32>(0.0, eps.y)).r - sample_field(uv - vec2<f32>(0.0, eps.y)).r);
    // Shoreline lip only at the wet edge (thin, shallow water is not 'shore' everywhere).
    let shoreline = smoothstep(0.04, 0.2, grad) * smoothstep(0.08, 0.0, depth01) * 0.6;

    let t = material.time_secs;
    let aa = ripple_aa(world_xy);
    let rip = flow_ripple(world_xy, flow, t);
    let slick = flow_slick(world_xy, flow, t);
    let source_ink = ink_at(world_xy, flow, t);
    let ink = vec4<f32>(vec3<f32>(0.5) + (source_ink.rgb - vec3<f32>(0.5)) * (2.0 * material.surface.w),
                        source_ink.a * (2.0 * material.surface.z));
    let base_look = water_tint(depth01, speed, water_foam(depth01, speed), shoreline, rip, slick, ink, aa);
    let look = vec4<f32>(extracted_tint(world_xy, flow, t, material.waves, material.glints, base_look.rgb), base_look.a);

    // Ripple slope -> normal, so the sun and sky catch the moving surface (one advected sample:
    // the streaked colour pattern is too costly to difference three times).
    let e = 0.15;
    let b0 = flow_bump(world_xy, flow, t);
    let gx = (flow_bump(world_xy + vec2<f32>(e, 0.0), flow, t) - b0) / e;
    let gy = (flow_bump(world_xy + vec2<f32>(0.0, e), flow, t) - b0) / e;
    let bump = 0.28 * material.surface.y * (0.3 + clamp(speed * 2.5, 0.0, 1.0)) * aa;
    // World Z = -tile y, so a slope along +y tilts the normal toward +Z.
    let n = normalize(vec3<f32>(-gx * bump, 1.0, gy * bump));

    var lit_in = in;
    lit_in.world_normal = n;
    var pbr_input = pbr_input_from_vertex_output(lit_in, is_front, false);
    pbr_input.material.base_color = vec4<f32>(look.rgb, 1.0);
    // Mostly diffuse: a glossy sheet seen at the map camera's grazing angle mirrored the pale sky
    // and turned rivers white. A little sheen keeps the sun on the ripples.
    pbr_input.material.perceptual_roughness = material.highlights.w;
    pbr_input.material.metallic = material.surface.x;
    pbr_input.material.reflectance = material.highlights.rgb;
    pbr_input.material.flags = STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND | STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    var color = apply_pbr_lighting(pbr_input);
    // Keep the water's hue under any sun: real water takes its blue from the sky it reflects, and
    // with no sky reflection a low warm sun turned the blue albedo grey-olive. Lit brightness stays
    // (dark at night, bright at noon); the hue is pulled back to the water colour.
    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let hue_kept = look.rgb * (dot(color.rgb, luma) / max(dot(look.rgb, luma), 1.0e-4));
    color = vec4<f32>(mix(color.rgb, hue_kept, WATER_HUE_KEEP), color.a);
    var alpha = look.a * clamp(material.zoom_alpha * 0.15 + 0.85, 0.85, 1.0);
    alpha = mix(clamp(alpha, 0.0, WATER_ALPHA_MAX), 1.0, smoothstep(BED_FADES_FROM, BED_GONE_AT, depth01));
    color = vec4<f32>(color.rgb, alpha);
    return main_pass_post_lighting_processing(pbr_input, color);
}
