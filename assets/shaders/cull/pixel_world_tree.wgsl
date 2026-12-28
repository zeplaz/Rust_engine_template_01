// DX-3 — PixelWorld voxel trees: one fixed non-indexed box template per compacted instance.
// Keep, fade and crown scale are applied here so pan and zoom never remesh.

struct TreeDrawGlobals {
    view_proj: mat4x4<f32>,
    keep: f32,
    still: f32,
    species_count: u32,
    _pad: u32,
    shrub_wh: vec4<f32>,
    young_old_h: vec4<f32>,
    fog: vec4<f32>,
    sky: vec4<f32>,
    sun_dir: vec4<f32>,
}

struct GpuTreeInstance {
    world_base_rank: vec4<f32>,
    species_stage_rand_burn: vec4<f32>,
    chunk_aabb: vec4<f32>,
    lod_flags: vec4<f32>,
}

struct GpuTreeSpecies {
    height_crown: vec4<f32>,
    trunk_taper_tiers: vec4<f32>,
    crown_old: vec4<f32>,
    crown_young: vec4<f32>,
    crown_tip: vec4<f32>,
    crown_shrub: vec4<f32>,
}

@group(0) @binding(0) var<uniform> globals: TreeDrawGlobals;
@group(1) @binding(0) var<storage, read> trees: array<GpuTreeInstance>;
@group(2) @binding(0) var<storage, read> species: array<GpuTreeSpecies>;

const FADE_BAND: f32 = 0.3;
const CROWN_EXPONENT: f32 = -0.4;
const BOXES: u32 = 8u;
const VERTS_PER_BOX: u32 = 30u;
const TRUNK_COL: vec3<f32> = vec3<f32>(0.30, 0.21, 0.13);
const CHAR_COL: vec3<f32> = vec3<f32>(0.11, 0.09, 0.08);
const DEAD_ROOT_COL: vec3<f32> = vec3<f32>(0.30, 0.23, 0.16);
const GRASS_COL: vec3<f32> = vec3<f32>(0.50, 0.64, 0.26);
const SAPLING_COL: vec3<f32> = vec3<f32>(0.45, 0.78, 0.28);
const DEAD_BARK: vec3<f32> = vec3<f32>(0.40, 0.29, 0.19);
const BLEACH: vec3<f32> = vec3<f32>(0.62, 0.58, 0.52);

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world: vec3<f32>,
}

fn plant_scale(rank: f32) -> f32 {
    let keep = globals.keep;
    if rank >= keep {
        return 0.0;
    }
    let t = clamp((keep - rank) / max(keep * FADE_BAND, 1e-6), 0.0, 1.0);
    let grown = t * t * (3.0 - 2.0 * t);
    return grown * pow(min(keep, 1.0), CROWN_EXPONENT);
}

fn fract1(x: f32) -> f32 {
    return x - floor(x);
}

fn lerp3(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return a + (b - a) * t;
}

fn species_at(id: u32) -> GpuTreeSpecies {
    let n = max(globals.species_count, 1u);
    return species[min(id, n - 1u)];
}

fn maturity_scale(stage: u32) -> vec2<f32> {
    // Packed as shrub width/height, young width/height, then old width/height.
    // Fire stages use the old envelope, so a zero old height drops burning trees and snags.
    if stage == 0u {
        return globals.shrub_wh.xy;
    }
    if stage == 1u {
        return globals.shrub_wh.zw;
    }
    return globals.young_old_h.xy;
}

struct Shape {
    height: f32,
    crown_width: f32,
    trunk_frac: f32,
    trunk_width: f32,
    taper: f32,
    tiers: u32,
    crown: vec3<f32>,
    tip: vec3<f32>,
}

fn resolve_shape(id: u32, maturity: u32, rand: f32) -> Shape {
    let d = species_at(id);
    let sc = maturity_scale(maturity);
    let r1 = clamp(rand, 0.0, 0.999999);
    let r2 = fract1(r1 * 97.0);
    let height = mix(d.height_crown.x, d.height_crown.y, r1) * sc.y;
    let crown_width = mix(d.height_crown.z, d.height_crown.w, r2) * sc.x;
    var trunk_frac = d.trunk_taper_tiers.x;
    var tiers = u32(d.trunk_taper_tiers.w);
    var crown = d.crown_old.xyz;
    var tip = d.crown_tip.xyz;
    if maturity == 0u {
        trunk_frac = 0.0;
        tiers = 1u;
        crown = d.crown_shrub.xyz;
        tip = d.crown_shrub.xyz;
    } else if maturity == 1u {
        trunk_frac = d.trunk_taper_tiers.x * 0.85;
        tiers = max(u32(d.trunk_taper_tiers.w) - 1u, 1u);
        crown = d.crown_young.xyz;
        tip = min(d.crown_young.xyz * 1.12, vec3<f32>(1.0));
    }
    var s: Shape;
    s.height = height;
    s.crown_width = crown_width;
    s.trunk_frac = trunk_frac;
    s.trunk_width = d.trunk_taper_tiers.y * max(sc.x, 0.5);
    s.taper = d.trunk_taper_tiers.z;
    s.tiers = max(tiers, 1u);
    s.crown = crown;
    s.tip = tip;
    return s;
}

struct BoxSpec {
    ox: f32,
    oy: f32,
    w: f32,
    d: f32,
    lo: f32,
    hi: f32,
    color: vec3<f32>,
    crown: f32,
}

fn empty_box() -> BoxSpec {
    var b: BoxSpec;
    b.ox = 0.0;
    b.oy = 0.0;
    b.w = 0.0;
    b.d = 0.0;
    b.lo = 0.0;
    b.hi = 0.0;
    b.color = vec3<f32>(0.0);
    b.crown = 0.0;
    return b;
}

fn lean(dx: f32, dy: f32, sh_w: f32, kj: f32, t: f32) -> vec2<f32> {
    return vec2<f32>(dx * sh_w * kj * t, dy * sh_w * kj * t);
}

fn plant_boxes(row: GpuTreeInstance, k: f32) -> array<BoxSpec, 8> {
    var boxes: array<BoxSpec, 8>;
    for (var i = 0u; i < BOXES; i++) {
        boxes[i] = empty_box();
    }
    let cover = u32(row.species_stage_rand_burn.y);
    let species_id = u32(row.species_stage_rand_burn.x);
    let rand = row.species_stage_rand_burn.z;
    let burn_phase = u32(row.species_stage_rand_burn.w);
    let r = clamp(rand, 0.0, 0.999999);
    let r2 = fract1(r * 97.0);
    let r3 = fract1(r * 389.0);
    let size = 0.85 + 0.3 * r;
    let dx = (r2 - 0.5) * 0.2;
    let dy = (r3 - 0.5) * 0.2;
    let tint = 1.0 + (r2 - 0.5) * 0.16;
    let kj = k * size;

    if cover == 3u || cover == 2u {
        let maturity = select(1u, 2u, cover == 3u);
        let sh = resolve_shape(species_id, maturity, rand);
        let lift = max(sh.trunk_frac, 0.15) * sh.height * kj;
        boxes[0].w = sh.trunk_width * kj;
        boxes[0].d = sh.trunk_width * kj;
        boxes[0].hi = lift * 1.3;
        boxes[0].color = TRUNK_COL * tint;
        let n = max(sh.tiers, 1u);
        let crown_h = sh.height * (1.0 - sh.trunk_frac);
        for (var i = 0u; i < n; i++) {
            let u = f32(i) / f32(n);
            let t = f32(i + 1u) / f32(n);
            let off = lean(dx, dy, sh.crown_width, kj, t);
            let width = sh.crown_width * (1.0 - sh.taper * u) * kj;
            let ti = select(0.0, f32(i) / f32(max(n - 1u, 1u)), n > 1u);
            boxes[i + 1u].ox = off.x;
            boxes[i + 1u].oy = off.y;
            boxes[i + 1u].w = width;
            boxes[i + 1u].d = width;
            boxes[i + 1u].lo = lift + crown_h * u * kj;
            boxes[i + 1u].hi = lift + crown_h * t * kj;
            boxes[i + 1u].color = lerp3(sh.crown, sh.tip, ti) * tint;
            boxes[i + 1u].crown = 1.0;
        }
    } else if cover == 1u {
        let sh = resolve_shape(species_id, 0u, rand);
        let w = sh.crown_width * kj;
        let h = sh.height * kj;
        let bands = array<vec4<f32>, 3>(
            vec4<f32>(1.0, 0.0, 0.45, 1.0),
            vec4<f32>(0.75, 0.3, 0.8, 1.06),
            vec4<f32>(0.45, 0.6, 1.0, 1.12),
        );
        for (var i = 0u; i < 3u; i++) {
            let b = bands[i];
            let off = lean(dx, dy, sh.crown_width, kj, f32(i) * 0.5);
            boxes[i].ox = off.x;
            boxes[i].oy = off.y;
            boxes[i].w = w * b.x;
            boxes[i].d = w * b.x;
            boxes[i].lo = h * b.y;
            boxes[i].hi = h * b.z;
            boxes[i].color = min(sh.crown * b.w, vec3<f32>(1.0)) * tint;
            boxes[i].crown = 1.0;
        }
    } else if cover == 0u {
        boxes[0].ox = dx * kj;
        boxes[0].oy = dy * kj;
        boxes[0].w = 0.26 * kj;
        boxes[0].d = 0.05 * kj;
        boxes[0].hi = 0.14 * kj;
        boxes[0].color = GRASS_COL * tint;
        boxes[0].crown = 1.0;
        boxes[1].ox = dx * kj;
        boxes[1].oy = dy * kj;
        boxes[1].w = 0.05 * kj;
        boxes[1].d = 0.22 * kj;
        boxes[1].hi = 0.18 * kj;
        boxes[1].color = GRASS_COL * tint;
        boxes[1].crown = 1.0;
    } else if cover == 4u {
        let sh = resolve_shape(species_id, 2u, rand);
        let hs = sh.height / 1.6;
        let flick = select(select(0.85, 1.0, (burn_phase % 2u) == 0u), 1.0, globals.still > 0.5);
        boxes[0].w = sh.trunk_width * kj;
        boxes[0].d = sh.trunk_width * kj;
        boxes[0].hi = 0.4 * kj * hs;
        boxes[0].color = vec3<f32>(0.12, 0.09, 0.07) * tint;
        let off = lean(dx, dy, sh.crown_width, kj, 0.6);
        boxes[1].ox = off.x;
        boxes[1].oy = off.y;
        boxes[1].w = 0.9 * sh.crown_width * kj;
        boxes[1].d = boxes[1].w;
        boxes[1].lo = 0.3 * kj * hs;
        boxes[1].hi = (0.3 + 0.85 * flick) * kj * hs;
        boxes[1].color = vec3<f32>(1.0, 0.42, 0.08) * tint;
        boxes[1].crown = 1.0;
        boxes[2].ox = off.x;
        boxes[2].oy = off.y;
        boxes[2].w = 0.5 * sh.crown_width * kj;
        boxes[2].d = boxes[2].w;
        boxes[2].lo = boxes[1].hi;
        boxes[2].hi = (0.3 + 1.2 * flick) * kj * hs;
        boxes[2].color = vec3<f32>(1.0, 0.82, 0.30) * tint;
        boxes[2].crown = 1.0;
    } else if cover == 5u {
        let sh = resolve_shape(species_id, 2u, rand);
        let hs = sh.height / 1.6;
        let tw = 0.9 * sh.trunk_width * kj;
        boxes[0].w = tw;
        boxes[0].d = tw;
        boxes[0].hi = 0.95 * kj * hs;
        boxes[0].color = CHAR_COL * tint;
        let arm = 0.64 * sh.crown_width * kj;
        let th = 0.1 * kj;
        boxes[1].w = arm;
        boxes[1].d = th;
        boxes[1].lo = 0.6 * kj * hs;
        boxes[1].hi = 0.68 * kj * hs;
        boxes[1].color = CHAR_COL * tint;
        boxes[2].w = th;
        boxes[2].d = 0.7 * arm;
        boxes[2].lo = 0.42 * kj * hs;
        boxes[2].hi = 0.5 * kj * hs;
        boxes[2].color = CHAR_COL * tint;
    } else if cover == 6u {
        let sh = resolve_shape(species_id, 2u, rand);
        let hs = sh.height / 1.6;
        let a = fract1(r * 53.0);
        let b = fract1(r * 211.0);
        let wdead = fract1(r * 733.0);
        let bark = lerp3(DEAD_BARK, BLEACH, wdead);
        let tw = 0.85 * sh.trunk_width * kj;
        if a < 0.4 {
            let len = 0.9 * kj * hs;
            if b < 0.5 {
                boxes[0].ox = 0.5 * len;
                boxes[0].w = len;
                boxes[0].d = tw;
            } else {
                boxes[0].oy = 0.5 * len;
                boxes[0].w = tw;
                boxes[0].d = len;
            }
            boxes[0].hi = tw;
            boxes[0].color = bark * tint;
            let plate = 2.6 * tw;
            boxes[1].w = plate;
            boxes[1].d = plate;
            boxes[1].hi = 1.8 * tw;
            boxes[1].color = DEAD_ROOT_COL * tint;
        } else {
            boxes[0].w = tw;
            boxes[0].d = tw;
            boxes[0].hi = 0.9 * kj * hs;
            boxes[0].color = bark * tint;
            let arm = 0.7 * sh.crown_width * kj;
            let th = 0.07 * kj;
            boxes[1].w = arm;
            boxes[1].d = th;
            boxes[1].lo = 0.62 * kj * hs;
            boxes[1].hi = 0.68 * kj * hs;
            boxes[1].color = bark * tint;
            boxes[2].w = th;
            boxes[2].d = 0.7 * arm;
            boxes[2].lo = 0.46 * kj * hs;
            boxes[2].hi = 0.52 * kj * hs;
            boxes[2].color = bark * tint;
        }
    } else {
        boxes[0].w = 0.05 * kj;
        boxes[0].d = 0.05 * kj;
        boxes[0].hi = 0.16 * kj;
        boxes[0].color = vec3<f32>(0.36, 0.28, 0.16) * tint;
        let off = lean(dx, dy, 0.3, kj, 0.5);
        boxes[1].ox = off.x;
        boxes[1].oy = off.y;
        boxes[1].w = 0.3 * kj;
        boxes[1].d = 0.3 * kj;
        boxes[1].lo = 0.1 * kj;
        boxes[1].hi = 0.3 * kj;
        boxes[1].color = SAPLING_COL * tint;
        boxes[1].crown = 1.0;
    }
    return boxes;
}

fn face_corner(face: u32, corner: u32) -> vec2<f32> {
    let c = corner % 4u;
    if face == 0u {
        let p = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
        return p[c];
    }
    if face == 1u {
        let p = array<vec2<f32>, 4>(vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
        return p[c];
    }
    if face == 2u {
        let p = array<vec2<f32>, 4>(vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
        return p[c];
    }
    if face == 3u {
        let p = array<vec2<f32>, 4>(vec2<f32>(0.0, -1.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, -1.0));
        return p[c];
    }
    let p = array<vec2<f32>, 4>(vec2<f32>(0.0, -1.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, -1.0));
    return p[c];
}

fn tri_corner(vert: u32) -> u32 {
    let t = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    return t[vert % 6u];
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> VertexOut {
    var out: VertexOut;
    let row = trees[iid];
    let k = plant_scale(row.world_base_rank.w);
    let boxes = plant_boxes(row, k);
    let box_i = vid / VERTS_PER_BOX;
    let local = vid % VERTS_PER_BOX;
    var spec = empty_box();
    if box_i < BOXES {
        spec = boxes[box_i];
    }
    if spec.hi <= spec.lo || spec.w <= 0.0 || k <= 0.0 {
        out.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        out.color = vec4<f32>(0.0);
        out.world = vec3<f32>(0.0);
        return out;
    }
    let face = local / 6u;
    let corner = face_corner(face, tri_corner(local));
    let cx = row.world_base_rank.x + spec.ox;
    let cy = -row.world_base_rank.z + spec.oy;
    let hx = spec.w * 0.5;
    let hy = spec.d * 0.5;
    let base = row.world_base_rank.y;
    var pos = vec3<f32>(cx, base + spec.hi, -cy);
    var nrm = vec3<f32>(0.0, 1.0, 0.0);
    if face == 0u {
        pos = vec3<f32>(cx + corner.x * hx, base + spec.hi, -(cy + corner.y * hy));
        nrm = vec3<f32>(0.0, 1.0, 0.0);
    } else if face == 1u {
        pos = vec3<f32>(cx + corner.x * hx, base + mix(spec.lo, spec.hi, corner.y), -(cy + hy));
        nrm = vec3<f32>(0.0, 0.0, -1.0);
    } else if face == 2u {
        pos = vec3<f32>(cx + corner.x * hx, base + mix(spec.lo, spec.hi, corner.y), -(cy - hy));
        nrm = vec3<f32>(0.0, 0.0, 1.0);
    } else if face == 3u {
        pos = vec3<f32>(cx + hx, base + mix(spec.lo, spec.hi, corner.x), -(cy + corner.y * hy));
        nrm = vec3<f32>(1.0, 0.0, 0.0);
    } else {
        pos = vec3<f32>(cx - hx, base + mix(spec.lo, spec.hi, corner.x), -(cy + corner.y * hy));
        nrm = vec3<f32>(-1.0, 0.0, 0.0);
    }
    let top = select(1.0, 1.08, spec.crown > 0.5);
    let side = select(0.8, 0.86, spec.crown > 0.5);
    let shade = select(side, top, face == 0u);
    let ndotl = max(dot(nrm, normalize(globals.sun_dir.xyz)), 0.0);
    let lit = 0.32 + 0.68 * ndotl;
    out.world = pos;
    out.clip = globals.view_proj * vec4<f32>(pos, 1.0);
    out.color = vec4<f32>(spec.color * shade * lit, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let dist = length(in.world);
    let fog_t = clamp((dist - globals.fog.x) / max(globals.fog.y - globals.fog.x, 1.0), 0.0, 1.0);
    let rgb = mix(in.color.rgb, globals.sky.xyz, fog_t);
    return vec4<f32>(rgb, 1.0);
}
