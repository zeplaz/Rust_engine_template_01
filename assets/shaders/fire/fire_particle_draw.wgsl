// World-anchored fire pinpoint sparks (Phase A — FX-FIRE-SPARK-001).
// Expanded quads from `fire_particle.wgsl`; sharp ≤2px read, legacy age/twinkle mix.
//
// VR-07: single `let alpha` only — Naga rejects redefinition and the Core2d raster
// pass silently no-ops (rain still draws; sparks/smoke billboards vanish).

// View globals — `view_proj` is ExtractedCameraMetrics only (one tactical writer).
// `time_secs` rises the billboard. Alpha must not be the only use of time.
struct Globals {
    view_proj: mat4x4<f32>,
    vertex_count: u32,
    time_secs: f32,
    zoom_alpha: f32,
    _pad: f32,
}

@group(0) @binding(0)
var<uniform> globals: Globals;

struct GpuParticleQuadVertex {
    world_xy_heat_ember: vec4<f32>,
}

@group(1) @binding(0)
var<storage, read> expanded: array<GpuParticleQuadVertex>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) heat: f32,
    @location(2) ember: f32,
    @location(3) world_xy: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let quad = vertex_index / 6u;
    let tri_corner = vertex_index % 6u;
    let corner_idx = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u)[tri_corner];
    let row = expanded[quad * 4u + corner_idx];
    // Motion (rise, wind drift, flicker) is evaluated on the CPU per particle from its own age;
    // a shared sawtooth here made every quad loop and pop in sync.
    let world = row.world_xy_heat_ember.xy;
    let heat = row.world_xy_heat_ember.z;
    let ember = row.world_xy_heat_ember.w;
    let uvs = array<vec2<f32>, 4>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    var out: VertexOutput;
    out.clip_position = globals.view_proj * vec4<f32>(world, 0.0, 1.0);
    out.uv = uvs[corner_idx];
    out.heat = heat;
    out.ember = ember;
    out.world_xy = world;
    return out;
}

// §6 color key — legacy elemental mapped to design tokens (D-F06 B).
const COLOR_ASH: vec3<f32> = vec3<f32>(0.112, 0.115, 0.12);
const COLOR_HOT: vec3<f32> = vec3<f32>(0.902, 0.27, 0.0);
const COLOR_DIRTY_AMBER: vec3<f32> = vec3<f32>(0.902, 0.515, 0.082);
const COLOR_GOLD: vec3<f32> = vec3<f32>(0.91, 0.75, 0.23);

// Blackbody-like glow ramp; mirror of `ember_physics::glow_rgb` (u: 0 = 700 K dark, 1 = 1500 K).
fn glow_rgb(u: f32) -> vec3<f32> {
    let k0 = vec3<f32>(0.060, 0.006, 0.003);
    let k1 = vec3<f32>(0.30, 0.040, 0.011);
    let k2 = vec3<f32>(0.85, 0.44, 0.085);
    let k3 = vec3<f32>(1.00, 0.93, 0.72);
    let x = clamp(u, 0.0, 1.0);
    if x <= 0.25 {
        return mix(k0, k1, x / 0.25);
    }
    if x <= 0.625 {
        return mix(k1, k2, (x - 0.25) / 0.375);
    }
    return mix(k2, k3, (x - 0.625) / 0.375);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // New-style CPU-animated rows (see fire_particle.wgsl): ember < 0 carries the alpha envelope.
    if in.ember < 0.0 {
        let env = -in.ember;
        let r = distance(in.uv, vec2<f32>(0.5, 0.5)) * 2.0;
        let fall = 1.0 - smoothstep(0.0, 1.0, r);
        if in.heat >= 2.0 {
            // Smoke: soft grey disc; additive blend can only lighten, so keep it faint.
            // Collapse dust adds 2 * material id on top of the tone (`pack::encode_smoke_tint`).
            let packed = in.heat - 2.0;
            let tint_id = floor(packed * 0.5);
            let tone = clamp(packed - 2.0 * tint_id, 0.0, 1.0);
            var smoke_rgb = vec3<f32>(0.34, 0.33, 0.32);
            // Mirror of `SiteMaterial::dust_rgb` (concrete, brick, timber, earth).
            if tint_id == 1.0 {
                smoke_rgb = vec3<f32>(0.36, 0.36, 0.37);
            } else if tint_id == 2.0 {
                smoke_rgb = vec3<f32>(0.46, 0.27, 0.21);
            } else if tint_id == 3.0 {
                smoke_rgb = vec3<f32>(0.37, 0.28, 0.17);
            } else if tint_id == 4.0 {
                smoke_rgb = vec3<f32>(0.41, 0.33, 0.23);
            } else if tint_id == 5.0 {
                smoke_rgb = vec3<f32>(0.92, 0.93, 0.95);
            } else if tint_id == 7.0 {
                // Fireball body (`FIREBALL_TINT`).
                smoke_rgb = vec3<f32>(1.0, 0.25 + 0.4 * tone, 0.06);
            }
            let a = fall * fall * env * 0.22;
            return vec4<f32>(smoke_rgb * (0.6 + 0.4 * tone), a);
        }
        // Glow: hot core, soft halo.
        let a = clamp(fall * fall * (0.35 + 0.65 * fall) * env, 0.0, 1.0);
        return vec4<f32>(glow_rgb(in.heat) * (1.0 + 0.6 * fall * fall), a);
    }
    // Soft pin — readable, not a giant yellow disc.
    let d = distance(in.uv, vec2<f32>(0.5, 0.5));
    let core = 1.0 - smoothstep(0.05, 0.42, d);
    let pin = step(d, 0.18);

    // D-F04 A: ash → orange age mix (heat + ember as lifetime intensity).
    let age_intensity = clamp(in.heat * 1.12 + in.ember * 0.35, 0.0, 1.0);
    let smoke_read = 1.0 - smoothstep(0.08, 0.42, in.heat);
    let col_age = mix(COLOR_ASH, COLOR_HOT, age_intensity);
    let col_smoke = mix(col_age, vec3<f32>(0.52, 0.54, 0.58), smoke_read * 0.88);

    // D-F05 A: legacy sin(pos.x) / cos(pos.y) twinkle personality.
    let sin_intzy = sin(in.world_xy.x * 0.31) * 0.5 + 0.5;
    let cos_intzy = cos(in.world_xy.y * 0.27) * 0.5 + 0.5;
    let twinkle = sin_intzy * cos_intzy;
    var col_pos = col_age;
    col_pos.r = mix(col_age.r, COLOR_DIRTY_AMBER.r, twinkle * 0.5);
    col_pos.g = mix(col_age.g, COLOR_DIRTY_AMBER.g, twinkle * 0.4);
    col_pos.b = mix(col_age.b, COLOR_DIRTY_AMBER.b, twinkle * 0.3);

    var col = mix(col_smoke, col_pos, (1.0 - smoke_read * 0.65));

    let hot_core = smoothstep(0.4, 0.9, age_intensity);
    col = mix(col, COLOR_GOLD, hot_core * pin * 0.4);

    let ember_alpha = (0.28 + in.ember * 0.4) * (0.5 + age_intensity * 0.5);
    // Sparks stay readable at strategic zoom — do not fade out when zoom_alpha is low.
    let zoom_fade = 1.0;

    // VR-07: one binding — base pin alpha then smoke/read boost (was illegal double `let alpha`).
    let alpha = clamp(
        (clamp(core * ember_alpha + pin * hot_core * 0.45, 0.0, 1.0) * zoom_fade)
            * (1.0 + smoke_read * 0.55)
            * 1.35
            + pin * 0.2,
        0.0,
        1.0,
    );
    let rgb = col * (1.0 + hot_core * pin * 1.35);

    return vec4<f32>(rgb * alpha, alpha);
}
