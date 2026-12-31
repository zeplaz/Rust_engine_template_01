// GPU instances for repeated PixelWorld site windows and equipment boxes.

struct SiteDrawGlobals {
    view_proj: mat4x4<f32>,
}

struct GpuSiteInstance {
    origin_kind: vec4<f32>,
    extent: vec4<f32>,
    edge_or_side: vec4<f32>,
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: SiteDrawGlobals;
@group(0) @binding(1) var<uniform> daylight: vec4<f32>;
@group(1) @binding(0) var<storage, read> instances: array<GpuSiteInstance>;
@group(1) @binding(1) var<storage, read> visible: array<u32>;
@group(1) @binding(2) var<storage, read> lights: array<vec4<f32>>;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
}

const QUAD_CORNERS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 0.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 1.0),
);

fn box_corner(face: u32, corner: u32, lo: vec3<f32>, hi: vec3<f32>) -> vec3<f32> {
    // Five faces, no bottom: +Y, +Z, -Z, +X, -X. Corner order matches the CPU open box.
    let x0 = lo.x;
    let y0 = lo.y;
    let z0 = lo.z;
    let x1 = hi.x;
    let y1 = hi.y;
    let z1 = hi.z;
    if face == 0u {
        let p = array<vec3<f32>, 4>(
            vec3<f32>(x0, y1, z0), vec3<f32>(x1, y1, z0), vec3<f32>(x1, y1, z1), vec3<f32>(x0, y1, z1),
        );
        return p[corner];
    }
    if face == 1u {
        let p = array<vec3<f32>, 4>(
            vec3<f32>(x0, y0, z1), vec3<f32>(x1, y0, z1), vec3<f32>(x1, y1, z1), vec3<f32>(x0, y1, z1),
        );
        return p[corner];
    }
    if face == 2u {
        let p = array<vec3<f32>, 4>(
            vec3<f32>(x0, y0, z0), vec3<f32>(x1, y0, z0), vec3<f32>(x1, y1, z0), vec3<f32>(x0, y1, z0),
        );
        return p[corner];
    }
    if face == 3u {
        let p = array<vec3<f32>, 4>(
            vec3<f32>(x1, y0, z0), vec3<f32>(x1, y0, z1), vec3<f32>(x1, y1, z1), vec3<f32>(x1, y1, z0),
        );
        return p[corner];
    }
    let p = array<vec3<f32>, 4>(
        vec3<f32>(x0, y0, z0), vec3<f32>(x0, y0, z1), vec3<f32>(x0, y1, z1), vec3<f32>(x0, y1, z0),
    );
    return p[corner];
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, @builtin(instance_index) instance_index: u32) -> VertexOut {
    let inst = instances[visible[instance_index]];
    let state = lights[u32(inst.extent.w)];
    let light = vec2<f32>(mix(daylight.x, 1.0, state.x), daylight.y * state.y);
    var world = vec3<f32>(0.0);
    var color = inst.color;
    if inst.origin_kind.w < 0.5 {
        // Window alpha stores the supply mask. The lit glass itself is opaque.
        let mask = clamp(inst.color.a, 0.0, 1.0);
        let glass = vec3<f32>(0.12, 0.2, 0.26) * light.x
            + vec3<f32>(1.0, 0.75, 0.34) * mask * light.y;
        color = vec4<f32>(glass, 1.0);
        // The shared draw uses the box vertex count. Extra quad vertices collapse to one point.
        let corner = QUAD_CORNERS[min(vertex_index, 5u)];
        world = inst.origin_kind.xyz + inst.extent.xyz * corner.x + inst.edge_or_side.xyz * corner.y;
        if vertex_index >= 6u {
            world = inst.origin_kind.xyz;
        }
    } else {
        let face = vertex_index / 6u;
        let corner = vertex_index % 6u;
        let quad_corner = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u)[corner];
        let lo = inst.origin_kind.xyz;
        let hi = lo + inst.extent.xyz;
        world = box_corner(face, quad_corner, lo, hi);
        if face != 0u {
            color = inst.edge_or_side;
        }
        let kind = u32(inst.origin_kind.w);
        if kind >= 2u {
            // A single clock keeps the spreader, taut cables, cab and load together.
            let t = 1.0 - abs(2.0 * fract(state.z / 24.0) - 1.0);
            var travel = smoothstep(0.24, 0.76, t);
            let lift = smoothstep(0.0, 0.24, t) - 0.52 * smoothstep(0.76, 1.0, t);
            if kind >= 8u {
                travel = fract(state.z);
            } else if kind >= 6u || (kind >= 4u && world.y == lo.y) {
                world.y += inst.color.w * lift;
            }
            world[kind % 2u * 2u] += inst.edge_or_side.w * travel;
            color.a = 1.0;
        }
        color = vec4<f32>(color.rgb * light.x, color.a);
    }
    var out: VertexOut;
    out.clip = globals.view_proj * vec4<f32>(world, 1.0);
    out.color = color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}
