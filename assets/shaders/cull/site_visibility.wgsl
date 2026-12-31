// World-space site templates. Keep the same stride as pixel_world_site.wgsl.
struct SiteRow {
    origin_kind: vec4<f32>,
    extent: vec4<f32>,
    edge_or_side: vec4<f32>,
    color: vec4<f32>,
}

struct SiteDrawArgs {
    vertex_count: u32,
    instance_count: atomic<u32>,
    first_vertex: u32,
    first_instance: u32,
}

@group(0) @binding(0) var<uniform> planes: array<vec4<f32>, 6>;
@group(0) @binding(1) var<storage, read> rows: array<SiteRow>;
@group(0) @binding(2) var<storage, read_write> indices: array<u32>;
@group(0) @binding(3) var<storage, read_write> args: SiteDrawArgs;

@compute @workgroup_size(128)
fn compact_sites(@builtin(global_invocation_id) id: vec3<u32>,
                 @builtin(num_workgroups) groups: vec3<u32>) {
    let index = id.x + id.y * groups.x * 128u;
    if index >= arrayLength(&rows) { return; }
    let row = rows[index];
    let u = row.extent.xyz;
    // Quads may have negative or oblique edges. Boxes store side colour in V.
    let v = select(vec3<f32>(0.0), row.edge_or_side.xyz, row.origin_kind.w < 0.5);
    let kind = u32(row.origin_kind.w);
    var sweep = vec3<f32>(0.0);
    if kind >= 2u {
        sweep[kind % 2u * 2u] = row.edge_or_side.w;
        sweep.y = row.color.w;
    }
    let center = row.origin_kind.xyz + (u + v + sweep) * 0.5;
    let radius = (abs(u) + abs(v) + abs(sweep)) * 0.5 + vec3<f32>(0.15);
    for (var i = 0u; i < 6u; i++) {
        let p = planes[i];
        if dot(p.xyz, center) + p.w + dot(abs(p.xyz), radius) < 0.0 { return; }
    }
    let slot = atomicAdd(&args.instance_count, 1u);
    indices[slot] = index;
}
