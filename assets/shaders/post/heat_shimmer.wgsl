// DX-5b — Core3d post: UV offset by animated noise × screen heat mask (rising with V).
// Asset path: `shaders/post/heat_shimmer.wgsl`.

#import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput

struct HeatShimmerSettings {
    intensity: f32,
    time_secs: f32,
    enabled: f32,
    _pad: f32,
}

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var heat_mask: texture_2d<f32>;
@group(0) @binding(3) var heat_sampler: sampler;
@group(0) @binding(4) var<uniform> settings: HeatShimmerSettings;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    if settings.enabled < 0.5 || settings.intensity < 1e-5 {
        return textureSample(screen_texture, screen_sampler, in.uv);
    }
    let heat = textureSample(heat_mask, heat_sampler, in.uv).r;
    if heat < 0.01 {
        return textureSample(screen_texture, screen_sampler, in.uv);
    }
    // Rise with screen height (top of frame = hotter air).
    let rise = 0.35 + 0.65 * (1.0 - in.uv.y);
    let t = settings.time_secs;
    let n = vec2<f32>(
        sin(in.uv.y * 48.0 + t * 3.1) * cos(in.uv.x * 36.0 - t * 2.4),
        cos(in.uv.x * 40.0 + t * 2.7) * sin(in.uv.y * 44.0 + t * 1.9),
    );
    let offset = n * settings.intensity * heat * rise;
    let uv = clamp(in.uv + offset, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSample(screen_texture, screen_sampler, uv);
}
