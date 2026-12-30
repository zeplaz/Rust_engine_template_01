//! Voxel **ground** meshes for PixelWorld3D (water is GPU-only — see `water_gpu`).
//!
//! One opaque ground mesh per [`TERRAIN_CHUNK`] block of cells from [`PixelWorldTerrainField`].
//! Column tops and walls are **greedy run-merged** (GPU-ARRAY land path). Textured with the
//! same world bake / raster Image the top-down view uses (bake samples Texture2DArray materials).
//! Water surfaces are **not** emitted here
//! ([`plan_final_gpu_presentation_v1.md`](../../../dev/plan_final_gpu_presentation_v1.md)).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::field::{PixelWorldTerrainField, HEIGHT_STEP};
use super::PIXEL_WORLD_RENDER_LAYER;
use crate::render::TileWorldFallbackState;

/// Cells per terrain chunk edge.
pub const TERRAIN_CHUNK: u32 = 64;

/// Wall shade (vertex colour) so column sides read against tops before lighting.
const WALL_SHADE: f32 = 0.82;

#[derive(Component)]
pub struct PixelWorldTerrainChunk;

/// Chunk grid index — DESTROY-T2b priority remesh despawns by coord.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelWorldTerrainChunkCoord {
    pub cx: u32,
    pub cy: u32,
}

/// Vertex buffers for one mesh (positions / normals / uvs / colours).
#[derive(Clone, Default)]
pub(crate) struct MeshBuf {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Repeat position of a tiled finish, per vertex. Empty unless a quad tiles; other vertices
    /// hold [`UNTILED`].
    pub tiles: Vec<[f32; 2]>,
}

/// [`MeshBuf::tiles`] entry of a vertex that samples its texture coordinates as they are.
pub(crate) const UNTILED: [f32; 2] = [-1.0, -1.0];

impl MeshBuf {
    /// Turn a mesh drawn on a dam's own axes (river toward −y) onto the map.
    pub fn turned(mut self, turn: crate::construction::DamTurn) -> Self {
        let at = |[x, h, z]: [f32; 3]| {
            let p = turn.to_map(bevy::math::Vec2::new(x, -z));
            [p.x, h, -p.y]
        };
        self.positions.iter_mut().for_each(|p| *p = at(*p));
        self.normals.iter_mut().for_each(|n| *n = at(*n));
        self
    }

    /// Append another buffer (indices re-based).
    pub fn append(&mut self, other: MeshBuf) {
        let base = self.positions.len() as u32;
        if !other.tiles.is_empty() {
            self.tiles.resize(self.positions.len(), UNTILED);
            self.tiles.extend(other.tiles);
        }
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.uvs.extend(other.uvs);
        self.colors.extend(other.colors);
        self.indices.extend(other.indices.into_iter().map(|i| i + base));
    }

    /// Quad from four corners in perimeter order; winding is fixed so the face points along `n`.
    pub fn quad(&mut self, p: [Vec3; 4], n: Vec3, uv: [Vec2; 4], c: [f32; 4]) {
        let base = self.positions.len() as u32;
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let order: [usize; 4] = if face.dot(n) >= 0.0 { [0, 1, 2, 3] } else { [0, 3, 2, 1] };
        for k in order {
            self.positions.push(p[k].to_array());
            self.normals.push(n.to_array());
            self.uvs.push(uv[k].to_array());
            self.colors.push(c);
        }
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// [`Self::quad`] whose texture repeats inside its atlas slot: `tile` is the repeat position
    /// of each corner, in whole repeats.
    pub fn tiled_quad(&mut self, p: [Vec3; 4], n: Vec3, uv: [Vec2; 4], tile: [Vec2; 4], c: [f32; 4]) {
        self.tiles.resize(self.positions.len(), UNTILED);
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let order: [usize; 4] = if face.dot(n) >= 0.0 { [0, 1, 2, 3] } else { [0, 3, 2, 1] };
        self.quad(p, n, uv, c);
        self.tiles.extend(order.map(|k| tile[k].to_array()));
    }

    /// Tag the vertices added since `from` so the site shader can light them at draw time.
    pub fn mark_since(&mut self, from: usize, mark: [f32; 2]) {
        if self.positions.len() <= from {
            return;
        }
        self.tiles.resize(self.positions.len(), UNTILED);
        for tile in &mut self.tiles[from..] {
            *tile = mark;
        }
    }

    /// [`Self::quad`] with one colour per corner (soft gradients: halos, glows).
    pub fn quad_colors(&mut self, p: [Vec3; 4], n: Vec3, c: [[f32; 4]; 4]) {
        let base = self.positions.len() as u32;
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let order: [usize; 4] = if face.dot(n) >= 0.0 { [0, 1, 2, 3] } else { [0, 3, 2, 1] };
        for k in order {
            self.positions.push(p[k].to_array());
            self.normals.push(n.to_array());
            self.uvs.push([0.0, 0.0]);
            self.colors.push(c[k]);
        }
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Axis-aligned box without a bottom face, `lo`..`hi` corners, top tinted `top`, sides `side`.
    pub fn open_box(&mut self, lo: Vec3, hi: Vec3, top: [f32; 4], side: [f32; 4]) {
        let uv = [Vec2::ZERO; 4];
        let (x0, y0, z0, x1, y1, z1) = (lo.x, lo.y, lo.z, hi.x, hi.y, hi.z);
        self.quad(
            [Vec3::new(x0, y1, z0), Vec3::new(x1, y1, z0), Vec3::new(x1, y1, z1), Vec3::new(x0, y1, z1)],
            Vec3::Y,
            uv,
            top,
        );
        self.quad(
            [Vec3::new(x0, y0, z1), Vec3::new(x1, y0, z1), Vec3::new(x1, y1, z1), Vec3::new(x0, y1, z1)],
            Vec3::Z,
            uv,
            side,
        );
        self.quad(
            [Vec3::new(x0, y0, z0), Vec3::new(x1, y0, z0), Vec3::new(x1, y1, z0), Vec3::new(x0, y1, z0)],
            Vec3::NEG_Z,
            uv,
            side,
        );
        self.quad(
            [Vec3::new(x1, y0, z0), Vec3::new(x1, y0, z1), Vec3::new(x1, y1, z1), Vec3::new(x1, y1, z0)],
            Vec3::X,
            uv,
            side,
        );
        self.quad(
            [Vec3::new(x0, y0, z0), Vec3::new(x0, y0, z1), Vec3::new(x0, y1, z1), Vec3::new(x0, y1, z0)],
            Vec3::NEG_X,
            uv,
            side,
        );
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn into_mesh(mut self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        if !self.tiles.is_empty() {
            self.tiles.resize(self.positions.len(), UNTILED);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.tiles);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Tactical cell `(x, y)` corner → 3D (`+Y` up, tile row runs along `-Z`).
#[inline]
fn p3(x: f32, y: f32, h: f32) -> Vec3 {
    Vec3::new(x, h, -y)
}

/// Texture coordinate of a tactical point on the world raster (row 0 = texture top).
#[inline]
fn uv(x: f32, y: f32, w: f32, h: f32) -> Vec2 {
    Vec2::new(x / w, y / h)
}

/// Ground under the world edge: walls close down to this.
fn skirt_floor(field: &PixelWorldTerrainField) -> f32 {
    field.min_h - 3.0
}

/// Mesh sample step for a LOD band (`1` = every cell, `COARSE_STEP` = far placeholder).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TerrainChunkLod {
    /// Far / streaming fill — cheap stepped heightfield so the map is never a hole.
    Coarse,
    /// Near camera — full greedy cell mesh.
    Fine,
}

impl TerrainChunkLod {
    #[must_use]
    pub const fn step(self) -> u32 {
        match self {
            Self::Coarse => COARSE_STEP,
            Self::Fine => 1,
        }
    }
}

/// Cells per coarse block edge. 4 (64 m) keeps hills and valleys readable from afar; 8 turned
/// every far slope into 128 m plates that popped hard on the Fine upgrade.
const COARSE_STEP: u32 = 4;
/// A coarse block holding water stays this far under its lowest water surface (display units).
const COARSE_UNDER_WATER: f32 = 0.1;
/// Fine remeshes per frame (camera-near upgrades).
const FINE_BUDGET: usize = 12;
/// Coarse remeshes per frame (map fill / far placeholders). 640² = 100 chunks fill in 4 frames.
const COARSE_BUDGET: usize = 32;
/// A Fine chunk drops back to Coarse only this many chunks past the Fine ring (no thrash when the
/// focus jitters on a chunk border).
const LOD_HYSTERESIS: u32 = 1;

/// Ground mesh at `lod` sample step. Water mesh always empty (GPU water path).
pub(crate) fn build_terrain_chunk_lod(
    field: &PixelWorldTerrainField,
    cx: u32,
    cy: u32,
    lod: TerrainChunkLod,
) -> (MeshBuf, MeshBuf) {
    let step = lod.step().max(1);
    if step == 1 {
        return build_terrain_chunk_fine(field, cx, cy);
    }
    (build_terrain_chunk_coarse(field, cx, cy, step), MeshBuf::default())
}

fn build_terrain_chunk_fine(field: &PixelWorldTerrainField, cx: u32, cy: u32) -> (MeshBuf, MeshBuf) {
    let (w, h) = (field.width as i32, field.height as i32);
    let (fw, fh) = (field.width as f32, field.height as f32);
    let x_lo = (cx * TERRAIN_CHUNK) as i32;
    let y_lo = (cy * TERRAIN_CHUNK) as i32;
    let x_hi = (x_lo + TERRAIN_CHUNK as i32).min(w);
    let y_hi = (y_lo + TERRAIN_CHUNK as i32).min(h);
    let floor = skirt_floor(field);
    let ground_at = |x: i32, y: i32| -> f32 {
        field.index(x, y).map_or(floor, |i| field.ground[i])
    };
    let mut g = MeshBuf::default();
    let wtr = MeshBuf::default();
    let white = [1.0, 1.0, 1.0, 1.0];
    let wall = [WALL_SHADE, WALL_SHADE, WALL_SHADE, 1.0];

    // Ground tops, run-merged along x.
    for y in y_lo..y_hi {
        let mut x = x_lo;
        while x < x_hi {
            let top = ground_at(x, y);
            let mut x_end = x + 1;
            while x_end < x_hi && ground_at(x_end, y) == top {
                x_end += 1;
            }
            let (x0, x1, y0, y1) = (x as f32, x_end as f32, y as f32, (y + 1) as f32);
            g.quad(
                [p3(x0, y0, top), p3(x1, y0, top), p3(x1, y1, top), p3(x0, y1, top)],
                Vec3::Y,
                [uv(x0, y0, fw, fh), uv(x1, y0, fw, fh), uv(x1, y1, fw, fh), uv(x0, y1, fw, fh)],
                white,
            );
            x = x_end;
        }
    }

    // Bottom of the wall from cell `(x, y)` towards `(nx, ny)`: the neighbour's top inside this
    // chunk, the skirt floor across the chunk border. The neighbour chunk may be drawn at another
    // LOD (or not yet built), so a border wall never relies on it to close the gap.
    let in_chunk = |x: i32, y: i32| x >= x_lo && x < x_hi && y >= y_lo && y < y_hi;
    let below_at = |nx: i32, ny: i32| if in_chunk(nx, ny) { ground_at(nx, ny) } else { floor };

    // Walls facing south (-row, +Z) and north (+row, -Z), run-merged along x.
    for (dy, n) in [(-1i32, Vec3::Z), (1i32, Vec3::NEG_Z)] {
        for y in y_lo..y_hi {
            let edge_y = if dy < 0 { y as f32 } else { (y + 1) as f32 };
            let v_mid = (y as f32 + 0.5) / fh;
            let mut x = x_lo;
            while x < x_hi {
                let top = ground_at(x, y);
                let below = below_at(x, y + dy);
                if below >= top {
                    x += 1;
                    continue;
                }
                let mut x_end = x + 1;
                while x_end < x_hi && ground_at(x_end, y) == top && below_at(x_end, y + dy) == below {
                    x_end += 1;
                }
                let (x0, x1) = (x as f32, x_end as f32);
                let (u0, u1) = (x0 / fw, x1 / fw);
                g.quad(
                    [p3(x0, edge_y, below), p3(x1, edge_y, below), p3(x1, edge_y, top), p3(x0, edge_y, top)],
                    n,
                    [Vec2::new(u0, v_mid), Vec2::new(u1, v_mid), Vec2::new(u1, v_mid), Vec2::new(u0, v_mid)],
                    wall,
                );
                x = x_end;
            }
        }
    }
    // Walls facing west (-X) and east (+X), run-merged along y.
    for (dx, n) in [(-1i32, Vec3::NEG_X), (1i32, Vec3::X)] {
        for x in x_lo..x_hi {
            let edge_x = if dx < 0 { x as f32 } else { (x + 1) as f32 };
            let u_mid = (x as f32 + 0.5) / fw;
            let mut y = y_lo;
            while y < y_hi {
                let top = ground_at(x, y);
                let below = below_at(x + dx, y);
                if below >= top {
                    y += 1;
                    continue;
                }
                let mut y_end = y + 1;
                while y_end < y_hi && ground_at(x, y_end) == top && below_at(x + dx, y_end) == below {
                    y_end += 1;
                }
                let (y0, y1) = (y as f32, y_end as f32);
                let (v0, v1) = (y0 / fh, y1 / fh);
                g.quad(
                    [p3(edge_x, y0, below), p3(edge_x, y1, below), p3(edge_x, y1, top), p3(edge_x, y0, top)],
                    n,
                    [Vec2::new(u_mid, v0), Vec2::new(u_mid, v1), Vec2::new(u_mid, v1), Vec2::new(u_mid, v0)],
                    wall,
                );
                y = y_end;
            }
        }
    }

    (g, wtr)
}

/// Far LOD: a closed `step`×`step` block heightfield (the voxel look at block resolution).
///
/// - Block top = mean of **all** its cells on the terrace grid ([`HEIGHT_STEP`]) — a box filter
///   of what the Fine mesh draws, so far terrain does not alias into random plates and a Fine
///   upgrade barely moves it. A block holding water (at build time) stays under its lowest
///   surface so thin rivers still show from afar.
/// - Every block edge with a drop gets a wall down to the lower neighbour block (no see-through
///   gaps between plates); every chunk-border edge gets a skirt to the floor, so a Coarse / Fine
///   (or not-yet-built) neighbour never leaves a hole.
fn build_terrain_chunk_coarse(field: &PixelWorldTerrainField, cx: u32, cy: u32, step: u32) -> MeshBuf {
    let (fw, fh) = (field.width as f32, field.height as f32);
    let x_lo = (cx * TERRAIN_CHUNK) as i32;
    let y_lo = (cy * TERRAIN_CHUNK) as i32;
    let x_hi = (x_lo + TERRAIN_CHUNK as i32).min(field.width as i32);
    let y_hi = (y_lo + TERRAIN_CHUNK as i32).min(field.height as i32);
    let mut g = MeshBuf::default();
    if x_hi <= x_lo || y_hi <= y_lo {
        return g;
    }
    let floor = skirt_floor(field);
    let step = step.max(1) as i32;
    let (bw, bh) = ((x_hi - x_lo + step - 1) / step, (y_hi - y_lo + step - 1) / step);
    // Block extents and tops.
    let bx = |i: i32| (x_lo + i * step, (x_lo + (i + 1) * step).min(x_hi));
    let by = |j: i32| (y_lo + j * step, (y_lo + (j + 1) * step).min(y_hi));
    let mut tops = vec![floor; (bw * bh) as usize];
    for j in 0..bh {
        let (y0, y1) = by(j);
        for i in 0..bw {
            let (x0, x1) = bx(i);
            let (mut sum, mut n, mut lo) = (0.0f32, 0u32, f32::INFINITY);
            let mut wet_min = f32::INFINITY;
            let mut terrace = HEIGHT_STEP;
            for y in y0..y1 {
                for x in x0..x1 {
                    let Some(k) = field.index(x, y) else { continue };
                    let gk = field.ground[k];
                    sum += gk;
                    n += 1;
                    lo = lo.min(gk);
                    terrace = terrace.min(field.terrace_step(k));
                    if let Some(wk) = field.water.get(k).copied().filter(|w| w.is_finite()) {
                        wet_min = wet_min.min(wk);
                    }
                }
            }
            if n == 0 {
                continue;
            }
            let mut top = sum / n as f32;
            // Shores keep their true height at every distance.
            if terrace > 0.0 {
                top = (top / terrace).round() * terrace;
            }
            if wet_min.is_finite() {
                top = top.min(wet_min - COARSE_UNDER_WATER);
            }
            tops[(j * bw + i) as usize] = top.max(lo);
        }
    }
    let top_of = |i: i32, j: i32| -> Option<f32> {
        (i >= 0 && j >= 0 && i < bw && j < bh).then(|| tops[(j * bw + i) as usize])
    };
    let white = [1.0, 1.0, 1.0, 1.0];
    let wall = [WALL_SHADE, WALL_SHADE, WALL_SHADE, 1.0];
    for j in 0..bh {
        let (y0, y1) = by(j);
        let (y0f, y1f) = (y0 as f32, y1 as f32);
        for i in 0..bw {
            let (x0, x1) = bx(i);
            let (x0f, x1f) = (x0 as f32, x1 as f32);
            let top = tops[(j * bw + i) as usize];
            g.quad(
                [p3(x0f, y0f, top), p3(x1f, y0f, top), p3(x1f, y1f, top), p3(x0f, y1f, top)],
                Vec3::Y,
                [uv(x0f, y0f, fw, fh), uv(x1f, y0f, fw, fh), uv(x1f, y1f, fw, fh), uv(x0f, y1f, fw, fh)],
                white,
            );
            // Four sides: down to the lower neighbour block, or to the floor across the border.
            let (um, vm) = ((x0f + x1f) * 0.5 / fw, (y0f + y1f) * 0.5 / fh);
            let sides: [(Option<f32>, [Vec2; 2], Vec3); 4] = [
                (top_of(i, j - 1), [Vec2::new(x0f, y0f), Vec2::new(x1f, y0f)], Vec3::Z),
                (top_of(i, j + 1), [Vec2::new(x0f, y1f), Vec2::new(x1f, y1f)], Vec3::NEG_Z),
                (top_of(i - 1, j), [Vec2::new(x0f, y0f), Vec2::new(x0f, y1f)], Vec3::NEG_X),
                (top_of(i + 1, j), [Vec2::new(x1f, y0f), Vec2::new(x1f, y1f)], Vec3::X),
            ];
            for (neighbour, [a, b], n) in sides {
                let below = neighbour.unwrap_or(floor);
                if below >= top {
                    continue;
                }
                let (ua, ub) = if n.x == 0.0 { (Vec2::new(a.x / fw, vm), Vec2::new(b.x / fw, vm)) } else { (Vec2::new(um, a.y / fh), Vec2::new(um, b.y / fh)) };
                g.quad([p3(a.x, a.y, below), p3(b.x, b.y, below), p3(b.x, b.y, top), p3(a.x, a.y, top)], n, [ua, ub, ub, ua], wall);
            }
        }
    }
    g
}

#[derive(Clone, Copy, Debug)]
struct PendingChunk {
    cx: u32,
    cy: u32,
    lod: TerrainChunkLod,
    /// Chebyshev distance to focus chunk — lower drains first.
    dist: u32,
}

#[derive(Default)]
pub(crate) struct TerrainLayerState {
    built_revision: Option<u64>,
    /// DW-1: last `field.ground_patch_seq` whose chunks were queued.
    patch_seen: u64,
    raster: Handle<Image>,
    pending: Vec<PendingChunk>,
    /// Last focus chunk used for upgrade rings (re-prioritise when it moves).
    focus_cx: u32,
    focus_cy: u32,
}

/// How many Fine chunks around the focus (Chebyshev) at this zoom.
#[must_use]
fn fine_ring_chunks(px_per_tile: f32) -> u32 {
    if px_per_tile >= 14.0 {
        3
    } else if px_per_tile >= 7.0 {
        2
    } else {
        1
    }
}

/// LOD a chunk at Chebyshev `dist` from the focus should be drawn at, given what it has now:
/// Fine inside the ring, Coarse beyond ring + [`LOD_HYSTERESIS`], unchanged in between.
#[must_use]
fn want_lod(dist: u32, ring: u32, have: Option<TerrainChunkLod>) -> TerrainChunkLod {
    if dist <= ring {
        TerrainChunkLod::Fine
    } else if dist > ring + LOD_HYSTERESIS {
        TerrainChunkLod::Coarse
    } else {
        have.unwrap_or(TerrainChunkLod::Coarse)
    }
}

fn queue_pending(pending: &mut Vec<PendingChunk>, cx: u32, cy: u32, lod: TerrainChunkLod, dist: u32) {
    // Keep Coarse + Fine as separate jobs so a revision can fill the map with Coarse
    // while Fine streams in near the camera (merging to Fine-only left near chunks blank).
    if let Some(p) = pending
        .iter_mut()
        .find(|p| p.cx == cx && p.cy == cy && p.lod == lod)
    {
        p.dist = p.dist.min(dist);
        return;
    }
    pending.push(PendingChunk { cx, cy, lod, dist });
}

fn sort_pending(pending: &mut [PendingChunk]) {
    // Coarse fill first (map never stays a hole), then Fine upgrades nearest the camera.
    pending.sort_by(|a, b| {
        a.lod
            .cmp(&b.lod)
            .then_with(|| a.dist.cmp(&b.dist))
            .then_with(|| a.cx.cmp(&b.cx))
            .then_with(|| a.cy.cmp(&b.cy))
    });
}

/// Keep terrain chunk entities in step with the field and the raster image.
/// Streams Coarse fill for the whole map, then Fine LOD near the camera.
/// DESTROY-T2: ground uses [`PixelWorldGroundMaterial`] (bake albedo + destruction mask).
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_terrain(
    mut commands: Commands,
    mode: Option<Res<crate::gui::WorldPresentationMode>>,
    field: Res<super::field::PixelWorldTerrainField>,
    cam: Res<super::camera::PixelWorldCameraFrame>,
    raster: Option<Res<TileWorldFallbackState>>,
    bake_spike: Option<Res<crate::render::TerrainGpuBakeSpikeState>>,
    mask_gpu: Res<super::destruction_mask::DestructionMaskGpu>,
    mut mask_book: ResMut<super::destruction_mask::DestructionMaskBook>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<super::ground_material::PixelWorldGroundMaterial>>,
    mut ground_handle: ResMut<super::ground_material::PixelWorldGroundMaterialHandle>,
    chunks: Query<(Entity, &PixelWorldTerrainChunkCoord, &TerrainChunkLod), With<PixelWorldTerrainChunk>>,
    measure: Option<ResMut<super::measure::PixelWorldMeasure>>,
    mut state: Local<TerrainLayerState>,
) {
    // Same display Image as flat tactical (bake when ready).
    let raster_image = bake_spike
        .as_ref()
        .filter(|s| crate::render::spike_bake_ready_for_consumers(s))
        .map(|s| s.world_bake_image.clone())
        .filter(|h| *h != Handle::default())
        .or_else(|| raster.as_deref().map(|r| r.image.clone()))
        .unwrap_or_default();
    let raster_touched = image_events
        .read()
        .any(|e| matches!(e, AssetEvent::Modified { id } if *id == raster_image.id()));
    if !mode.is_some_and(|m| m.is_pixel_world()) || !field.is_ready() {
        return;
    }

    let w = mask_book.width.max(field.width).max(1) as f32;
    let h = mask_book.height.max(field.height).max(1) as f32;
    if ground_handle.0 == Handle::default() {
        ground_handle.0 = materials.add(super::ground_material::PixelWorldGroundMaterial {
            base: super::ground_material::ground_base_material(
                (raster_image != Handle::default()).then(|| raster_image.clone()),
            ),
            extension: super::ground_material::PixelWorldGroundExt {
                uniform: super::ground_material::GroundMaskUniform {
                    extent: Vec4::new(w, h, 0.0, 0.0),
                },
                destruction_mask: mask_gpu.image.clone(),
                // Placeholder until the scorch field exists (mask R <= 2/255 stays under the
                // glow threshold); `sync_ground_scorch_texture` swaps in the real field.
                scorch: mask_gpu.image.clone(),
                // Placeholder until `sync_ground_scar_texture` swaps in the scar field.
                ground_scar: mask_gpu.image.clone(),
            },
        });
    }
    if let Some(mut mat) = materials.get_mut(&ground_handle.0) {
        mat.extension.uniform.extent = Vec4::new(w, h, 0.0, 0.0);
        if state.raster != raster_image || raster_touched {
            state.raster = raster_image.clone();
            if raster_image != Handle::default() {
                mat.base.base_color_texture = Some(raster_image.clone());
            }
        }
        if mask_gpu.image != Handle::default() {
            mat.extension.destruction_mask = mask_gpu.image.clone();
        }
    }
    let ground_mat = ground_handle.0.clone();

    let nx = field.width.div_ceil(TERRAIN_CHUNK);
    let ny = field.height.div_ceil(TERRAIN_CHUNK);
    let focus_cx = (cam.focus.x / TERRAIN_CHUNK as f32).floor().clamp(0.0, (nx.saturating_sub(1)) as f32) as u32;
    let focus_cy = (cam.focus.y / TERRAIN_CHUNK as f32).floor().clamp(0.0, (ny.saturating_sub(1)) as f32) as u32;
    let fine_ring = fine_ring_chunks(cam.px_per_tile);
    let focus_moved = focus_cx != state.focus_cx || focus_cy != state.focus_cy;
    state.focus_cx = focus_cx;
    state.focus_cy = focus_cy;

    let chebyshev = |cx: u32, cy: u32| -> u32 {
        let dx = (cx as i32 - focus_cx as i32).unsigned_abs();
        let dy = (cy as i32 - focus_cy as i32).unsigned_abs();
        dx.max(dy)
    };
    // Drawn chunks by coord. A coord holding several entities (an older build spawned two) is
    // read as Fine if any is, and all of them go on its next swap.
    let mut live: std::collections::HashMap<(u32, u32), (Vec<Entity>, TerrainChunkLod)> = std::collections::HashMap::new();
    for (e, c, lod) in &chunks {
        let slot = live.entry((c.cx, c.cy)).or_insert_with(|| (Vec::new(), *lod));
        slot.0.push(e);
        slot.1 = slot.1.max(*lod);
    }
    let have_at = |live: &std::collections::HashMap<(u32, u32), (Vec<Entity>, TerrainChunkLod)>, cx: u32, cy: u32| {
        live.get(&(cx, cy)).map(|s| s.1)
    };
    // Queue what a chunk should be drawn at; a chunk with nothing drawn also gets a Coarse fill
    // first so the map is never a hole while Fine streams in.
    let queue_wanted = |pending: &mut Vec<PendingChunk>, have: Option<TerrainChunkLod>, cx: u32, cy: u32| {
        let d = chebyshev(cx, cy);
        let want = want_lod(d, fine_ring, have);
        if have.is_none() && want == TerrainChunkLod::Fine {
            queue_pending(pending, cx, cy, TerrainChunkLod::Coarse, d);
        }
        queue_pending(pending, cx, cy, want, d);
    };

    // Ground only: water motion must never respawn terrain (PLAN-CLOSE-VOXEL-WATER-v1 V1).
    // Full-ground changes re-queue the map at each chunk's wanted LOD (a Fine chunk outside the
    // ring is rebuilt too — never left stale); patches / destruction touch named chunks only.
    if state.built_revision != Some(field.ground_full_revision) {
        state.built_revision = Some(field.ground_full_revision);
        state.patch_seen = field.ground_patch_seq;
        live.retain(|&(cx, cy), slot| {
            let keep = cx < nx && cy < ny;
            if !keep {
                for &e in &slot.0 {
                    commands.entity(e).despawn();
                }
            }
            keep
        });
        state.pending.clear();
        for cy in 0..ny {
            for cx in 0..nx {
                queue_wanted(&mut state.pending, have_at(&live, cx, cy), cx, cy);
            }
        }
    }
    if state.patch_seen != field.ground_patch_seq {
        let seen = state.patch_seen;
        for &(_, cx, cy) in field.ground_patches.iter().filter(|p| p.0 > seen) {
            queue_wanted(&mut state.pending, have_at(&live, cx, cy), cx, cy);
        }
        state.patch_seen = field.ground_patch_seq;
    }
    // DESTROY-T2b: destroyed-mask chunks to the front of pending.
    if !mask_book.remesh_priority.is_empty() {
        let priority = std::mem::take(&mut mask_book.remesh_priority);
        for &(cx, cy) in &priority {
            queue_wanted(&mut state.pending, have_at(&live, cx, cy), cx, cy);
        }
    }
    // Camera stream: upgrade / downgrade LOD as the focus moves.
    if focus_moved || cam.is_changed() {
        for cy in 0..ny {
            for cx in 0..nx {
                let have = have_at(&live, cx, cy);
                if have != Some(want_lod(chebyshev(cx, cy), fine_ring, have)) {
                    queue_wanted(&mut state.pending, have, cx, cy);
                }
            }
        }
    }

    sort_pending(&mut state.pending);
    let layer = RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER);
    let remesh_t0 = std::time::Instant::now();
    let mut remeshed = 0u32;
    let mut fine_left = FINE_BUDGET;
    let mut coarse_left = COARSE_BUDGET;
    // Drain from the front (Coarse fill nearest first, then Fine nearest first).
    let mut i = 0;
    while i < state.pending.len() && (fine_left > 0 || coarse_left > 0) {
        let job = state.pending[i];
        let left = match job.lod {
            TerrainChunkLod::Fine => &mut fine_left,
            TerrainChunkLod::Coarse => &mut coarse_left,
        };
        if *left == 0 {
            i += 1;
            continue;
        }
        state.pending.remove(i);
        // A job for a LOD the chunk no longer wants only runs as fill (nothing drawn there yet).
        let have = have_at(&live, job.cx, job.cy);
        if have.is_some() && job.lod != want_lod(chebyshev(job.cx, job.cy), fine_ring, have) {
            continue;
        }
        *left -= 1;
        let (ground, _water) = build_terrain_chunk_lod(field.as_ref(), job.cx, job.cy, job.lod);
        // Swap-on-ready: every entity at this coord (incl. one spawned earlier this frame) leaves
        // in the same command flush the replacement arrives — no hole, no stacked LODs.
        if let Some((old, _)) = live.remove(&(job.cx, job.cy)) {
            for e in old {
                commands.entity(e).despawn();
            }
        }
        if !ground.is_empty() {
            let e = commands
                .spawn((
                    PixelWorldTerrainChunk,
                    PixelWorldTerrainChunkCoord { cx: job.cx, cy: job.cy },
                    job.lod,
                    Mesh3d(meshes.add(ground.into_mesh())),
                    MeshMaterial3d(ground_mat.clone()),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                    layer.clone(),
                    Pickable::IGNORE,
                ))
                .id();
            live.insert((job.cx, job.cy), (vec![e], job.lod));
        }
        remeshed = remeshed.saturating_add(1);
    }
    if remeshed > 0 {
        if let Some(mut m) = measure {
            m.note_remesh(
                remeshed,
                remesh_t0.elapsed().as_secs_f32() * 1000.0,
                state.pending.len() as u32,
            );
        }
    } else if let Some(mut m) = measure {
        m.remesh_chunks_frame = 0;
        m.remesh_pending = state.pending.len() as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fine_ring_grows_when_zoomed_in() {
        assert!(fine_ring_chunks(16.0) >= fine_ring_chunks(4.0));
    }

    #[test]
    fn pending_fills_coarse_before_fine_upgrades() {
        let mut q = vec![
            PendingChunk {
                cx: 0,
                cy: 0,
                lod: TerrainChunkLod::Fine,
                dist: 0,
            },
            PendingChunk {
                cx: 9,
                cy: 9,
                lod: TerrainChunkLod::Coarse,
                dist: 9,
            },
            PendingChunk {
                cx: 1,
                cy: 0,
                lod: TerrainChunkLod::Coarse,
                dist: 1,
            },
        ];
        sort_pending(&mut q);
        assert_eq!(q[0].lod, TerrainChunkLod::Coarse);
        assert_eq!(q[0].dist, 1);
        assert_eq!(q[2].lod, TerrainChunkLod::Fine);
    }

    /// Deterministic rough terrain on the terrace grid, a river along one column.
    fn rough_field(w: u32, h: u32) -> PixelWorldTerrainField {
        let n = (w * h) as usize;
        let mut f = PixelWorldTerrainField::default();
        f.width = w;
        f.height = h;
        f.ground = (0..n)
            .map(|i| {
                let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
                let hill = (x * 0.21).sin() * 4.0 + (y * 0.17).cos() * 3.0 + ((i * 2_654_435_761) % 7) as f32 * 0.5;
                ((hill + 10.0) / HEIGHT_STEP).round() * HEIGHT_STEP
            })
            .collect();
        f.water = (0..n).map(|i| if i as u32 % w == 21 { f.ground[i] + 0.5 } else { f32::NEG_INFINITY }).collect();
        f.class = vec![Default::default(); n];
        f.min_h = f.ground.iter().copied().fold(f32::INFINITY, f32::min);
        f.max_h = f.ground.iter().copied().fold(f32::NEG_INFINITY, f32::max) + 0.5;
        f
    }

    /// Is the world point covered by some quad of `buf` facing `n` (walls are axis rectangles)?
    fn wall_covers(buf: &MeshBuf, p: Vec3, n: Vec3) -> bool {
        buf.positions.chunks_exact(4).zip(buf.normals.chunks_exact(4)).any(|(q, nn)| {
            if Vec3::from_array(nn[0]).dot(n) < 0.99 {
                return false;
            }
            let (lo, hi) = q.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), v| {
                (lo.min(Vec3::from_array(*v)), hi.max(Vec3::from_array(*v)))
            });
            let e = 1e-3;
            p.cmpge(lo - Vec3::splat(e)).all() && p.cmple(hi + Vec3::splat(e)).all()
        })
    }

    /// Top height of the coarse mesh over tactical point `(x, y)` (the block quad there).
    fn coarse_top(buf: &MeshBuf, x: f32, y: f32) -> f32 {
        buf.positions
            .chunks_exact(4)
            .zip(buf.normals.chunks_exact(4))
            .filter(|(_, n)| n[0][1] > 0.99)
            .find(|(q, _)| {
                let (xs, zs) = (q.iter().map(|v| v[0]), q.iter().map(|v| -v[2]));
                let (x0, x1) = xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
                let (y0, y1) = zs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
                x > x0 && x < x1 && y > y0 && y < y1
            })
            .map(|(q, _)| q[0][1])
            .expect("a top quad over every point")
    }

    /// Coarse LOD is closed: every block edge with a drop has a wall from the higher top down to
    /// the lower one, and every chunk-border edge a skirt down to the floor.
    #[test]
    fn coarse_blocks_are_closed_on_every_side() {
        let f = rough_field(64, 64);
        let floor = skirt_floor(&f);
        let (buf, _) = build_terrain_chunk_lod(&f, 0, 0, TerrainChunkLod::Coarse);
        let s = COARSE_STEP as f32;
        let blocks = (64 / COARSE_STEP) as i32;
        let mut walls = 0;
        for j in 0..blocks {
            for i in 0..blocks {
                let (cx, cy) = ((i as f32 + 0.5) * s, (j as f32 + 0.5) * s);
                let top = coarse_top(&buf, cx, cy);
                let sides = [(0, -1, Vec3::Z), (0, 1, Vec3::NEG_Z), (-1, 0, Vec3::NEG_X), (1, 0, Vec3::X)];
                for (di, dj, n) in sides {
                    let (ni, nj) = (i + di, j + dj);
                    let inside = (0..blocks).contains(&ni) && (0..blocks).contains(&nj);
                    let below = if inside { coarse_top(&buf, cx + di as f32 * s, cy + dj as f32 * s) } else { floor };
                    if below >= top {
                        continue;
                    }
                    // Edge midpoint (tactical) on the block border.
                    let (ex, ey) = (cx + di as f32 * s * 0.5, cy + dj as f32 * s * 0.5);
                    for k in [0.02_f32, 0.5, 0.98] {
                        let hgt = below + (top - below) * k;
                        assert!(
                            wall_covers(&buf, Vec3::new(ex, hgt, -ey), n),
                            "block ({i},{j}) side {n:?}: no wall at h={hgt} (top {top}, below {below})"
                        );
                    }
                    walls += 1;
                }
            }
        }
        assert!(walls >= 4 * blocks as usize, "border skirts + interior drops: {walls}");
    }

    /// Coarse tops are terraced box filters of the cells (not corner picks) and stay under water.
    #[test]
    fn coarse_tops_follow_the_block_mean_and_stay_under_water() {
        let f = rough_field(64, 64);
        let (buf, _) = build_terrain_chunk_lod(&f, 0, 0, TerrainChunkLod::Coarse);
        let s = COARSE_STEP as i32;
        for (bx, by) in [(0, 0), (3, 7), (5, 5), (15, 15)] {
            let cells: Vec<usize> = (by * s..(by + 1) * s).flat_map(|y| (bx * s..(bx + 1) * s).map(move |x| (y * 64 + x) as usize)).collect();
            let mean = cells.iter().map(|&i| f.ground[i]).sum::<f32>() / cells.len() as f32;
            let lo = cells.iter().map(|&i| f.ground[i]).fold(f32::INFINITY, f32::min);
            let wet = cells.iter().map(|&i| f.water[i]).filter(|w| w.is_finite()).fold(f32::INFINITY, f32::min);
            let top = coarse_top(&buf, (bx * s) as f32 + 0.5, (by * s) as f32 + 0.5);
            let want = ((mean / HEIGHT_STEP).round() * HEIGHT_STEP).min(wet - COARSE_UNDER_WATER).max(lo);
            assert!((top - want).abs() < 1e-4, "block ({bx},{by}) top {top} vs {want}");
        }
        // Column 21 is the river: its block (x 20..24) sits under the water.
        let top = coarse_top(&buf, 21.5, 10.5);
        let wet = (8..12).map(|y| f.water[y * 64 + 21]).fold(f32::INFINITY, f32::min);
        assert!(top < wet, "river block {top} under water {wet}");
    }

    /// Coarse next to Fine: on the shared chunk border plane every height from the floor up to
    /// the higher side's top is walled by one of the two meshes — no see-through seam.
    #[test]
    fn coarse_fine_seam_has_no_hole() {
        let f = rough_field(128, 64);
        let floor = skirt_floor(&f);
        let (fine, _) = build_terrain_chunk_lod(&f, 0, 0, TerrainChunkLod::Fine);
        let (coarse, _) = build_terrain_chunk_lod(&f, 1, 0, TerrainChunkLod::Coarse);
        for y in 0..64 {
            let yc = y as f32 + 0.5;
            let fine_top = f.ground[y * 128 + 63];
            let coarse_top_h = coarse_top(&coarse, 64.5, yc);
            let hi = fine_top.max(coarse_top_h);
            for k in 1..20 {
                let hgt = floor + (hi - floor) * (k as f32 / 20.0);
                let p = Vec3::new(64.0, hgt, -yc);
                let covered = (hgt <= fine_top && wall_covers(&fine, p, Vec3::X))
                    || (hgt <= coarse_top_h && wall_covers(&coarse, p, Vec3::NEG_X));
                assert!(covered, "row {y}: hole at h={hgt} (fine {fine_top}, coarse {coarse_top_h})");
            }
        }
    }

    /// LOD hysteresis: Fine inside the ring, Coarse well outside, unchanged one chunk past it.
    #[test]
    fn want_lod_keeps_fine_one_chunk_past_the_ring() {
        use TerrainChunkLod::{Coarse, Fine};
        assert_eq!(want_lod(1, 1, None), Fine);
        assert_eq!(want_lod(1, 1, Some(Coarse)), Fine);
        assert_eq!(want_lod(2, 1, Some(Fine)), Fine);
        assert_eq!(want_lod(2, 1, Some(Coarse)), Coarse);
        assert_eq!(want_lod(2, 1, None), Coarse);
        assert_eq!(want_lod(3, 1, Some(Fine)), Coarse);
    }
}
