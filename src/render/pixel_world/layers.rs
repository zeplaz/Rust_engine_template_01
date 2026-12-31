//! PixelWorld3D content layers over the voxel terrain: trees, construction sites, the build ghost
//! and fronts. Each reads an existing representation and nothing else:
//!
//! - trees: [`VegetationExtractFrame`] rows (per-cell [`crate::systems::ecology::ChunkCellStand`]
//!   codes — live stage, burning, burnt snags, regrowth, water) with the flat layer's own site
//!   sampler, thinned continuously with zoom (nested: a zoom-out drops plants one by one, each
//!   shrinking away, never a band swap); one mesh per sim chunk in view, rebuilt when that
//!   chunk's cells or the zoom's density step change;
//! - sites: `PlannedSite` / `ConstructionSite` / `SiteFootprint` — footprint columns by archetype,
//!   height by phase and footprint size ([`derive_massing_floors`]);
//! - ghost: [`ConstructionVisualRequests`] footprint tiles + **RO** `massing_columns` /
//!   `massing_instances` (same requests the top-down overlay paints; sole writer = `voxel_massing`;
//!   **RND-09** instance batch when count ≥ threshold);
//! - fronts: [`FrontOverlaySources`] geometry (the top-down layer's builders) draped on the surface.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use bevy::camera::visibility::RenderLayers;
use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::instance_cull::GroundCullRect;
use super::measure::PixelWorldMeasure;
use super::motion_still;
use super::power_lights::{BuildingPowerLights, PowerLightState};
use super::terrain::MeshBuf;
use super::tree_gpu::{
    clear_tree_gpu_frame, publish_tree_gpu_frame, refresh_resident_trees, PixelWorldTreeGpuFrame,
    PixelWorldTreeGpuReady, ResidentTreeBook,
};
use super::tree_growth::{crown_scale, tree_material, GrowBand, ShownGrowth, TreeMaterial, TreeMesh};
use super::site_material::{site_material, SiteChunkLight, SiteDetail, SiteMaterial};
use super::site_submit::{
    aabb_visible, camera_frustum, instance_bounds, section_bounds, PixelWorldSiteChunk,
    PixelWorldSiteDrawBook, SiteChunkUpload, SiteLiveChunk,
};
use super::site_gpu::GpuSiteInstance;
use super::studio_package::{StudioPackageBook, StudioPackage};
#[path = "studio_facade.rs"]
mod studio_facade;
#[path = "fire_station_look.rs"]
pub(super) mod fire_station_look;
#[path = "fire_station_doors.rs"]
pub(super) mod fire_station_doors;
use studio_facade::Facade;
pub(crate) use studio_facade::sync_studio_equipment_glbs;
use super::water_gpu::WaterSheetBound;
use super::PIXEL_WORLD_RENDER_LAYER;
use crate::construction::procedural::ProceduralModuleRegistry;
use crate::construction::{derive_massing_floors, ConstructionVisualRequests, FootprintTileColorKind};
use crate::gui::{ReducedMotionSettings, WorldPresentationMode};
use crate::render::extraction::{ProceduralModuleSceneCatalog, VegExtractRow, VegetationExtractFrame};
use crate::render::world_map_front_mesh::FrontOverlaySources;
use crate::render::vegetation_species::{Maturity, VegSpeciesTable};
use crate::render::world_map_vegetation_mesh::{
    sample_row_instances_thinned, Cover, DeadTreeLook, Variation, VegInstance,
};
use crate::economy::logistics::orders::fire_station::{HallKind, StationHall};
use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase, SiteFootprint, SitePackagePin};
use crate::terrain::generation::ChunkCellMatrix;
use crate::terrain::world_scale_contract::CHUNK_TILES_SIM;

#[inline]
pub(super) fn p3(x: f32, y: f32, h: f32) -> Vec3 {
    Vec3::new(x, h, -y)
}

pub(super) fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

pub(super) fn shade(c: [f32; 3], k: f32, a: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, a]
}

/// Box from a tactical-XY rectangle and a height span (no bottom face).
fn column(buf: &mut MeshBuf, x0: f32, y0: f32, x1: f32, y1: f32, lo: f32, hi: f32, top: [f32; 4], side: [f32; 4]) {
    buf.open_box(p3(x0, y0, lo).min(p3(x1, y1, hi)), p3(x0, y0, lo).max(p3(x1, y1, hi)), top, side);
}

pub(super) fn layer() -> RenderLayers {
    RenderLayers::layer(PIXEL_WORLD_RENDER_LAYER)
}

pub(super) fn pixel_world_on(mode: &Option<Res<WorldPresentationMode>>, frame: &PixelWorldCameraFrame, field: &PixelWorldTerrainField) -> bool {
    mode.as_deref().is_some_and(|m| m.is_pixel_world()) && frame.active && field.is_ready()
}

// ---------------------------------------------------------------------------------------------
// Trees
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldTreeChunk;

/// One live chunk: stable entity + mesh handle, content key of what the mesh currently shows.
pub(crate) struct TreeChunkSlot {
    entity: Entity,
    key: u64,
    mesh: Option<Handle<Mesh>>,
    /// Zoom range the mesh was built for, and the zoom last handed to the shader.
    band: GrowBand,
    tag: Option<u32>,
}

#[derive(Default)]
pub(crate) struct TreeLayerState {
    material: Option<Handle<TreeMaterial>>,
    growth: ShownGrowth,
    chunks: HashMap<IVec2, TreeChunkSlot>,
    /// Reused site buffer for chunk rebuilds (instance, thinning rank).
    scratch: Vec<(VegInstance, f32)>,
    resident: ResidentTreeBook,
}

/// Chunk meshes rebuilt per frame (nearest first); far view is culled — no full-map thrash.
const TREE_CHUNKS_PER_FRAME: usize = 48;
/// Tiles past the drawn ground before a chunk is built, and before it is dropped again (crowns and
/// shadows reach in from outside, and a small pan back and forth rebuilds nothing).
const TREE_VIEW_MARGIN_TILES: f32 = 4.0;
const TREE_DROP_MARGIN_TILES: f32 = 12.0;
/// Height of the tallest crown above its ground at the widest zoom.
const TREE_TOP_UNITS: f32 = 10.0;

const TRUNK_COL: [f32; 3] = [0.30, 0.21, 0.13];
const CHAR_COL: [f32; 3] = [0.11, 0.09, 0.08];
/// Earthy root plate of a fallen flood-killed tree.
const DEAD_ROOT_COL: [f32; 3] = [0.30, 0.23, 0.16];
const GRASS_COL: [f32; 3] = [0.50, 0.64, 0.26];
const SAPLING_COL: [f32; 3] = [0.45, 0.78, 0.28];

/// Per-plant placement: ground point, base height and the instance tint (shared by every box of one plant).
struct Plant {
    at: Vec2,
    base: f32,
    tint: f32,
}

impl Plant {
    /// Box centred `(ox, oy)` off the plant point, `w` wide in x and `d` deep in y, spanning `lo..hi` above ground.
    #[allow(clippy::too_many_arguments)]
    fn bx(&self, buf: &mut MeshBuf, (ox, oy): (f32, f32), w: f32, d: f32, lo: f32, hi: f32, c: [f32; 3], crown: bool) {
        let (top, side) = if crown { (1.08, 0.86) } else { (1.0, 0.8) };
        let (cx, cy) = (self.at.x + ox, self.at.y + oy);
        let (hx, hy) = (w * 0.5, d * 0.5);
        column(
            buf,
            cx - hx,
            cy - hy,
            cx + hx,
            cy + hy,
            self.base + lo,
            self.base + hi,
            shade(c, self.tint * top, 1.0),
            shade(c, self.tint * side, 1.0),
        );
    }
}

/// One plant as stacked voxel boxes, every stage always drawn at every band (`k` = zoom-band scale, so a coarse
/// band keeps a trunk and reads as a tree, not a floating cube). Live trees take tiers / trunk / colours from the
/// species table ([`VegSpeciesTable::resolve_shape`]); every stage gets a small deterministic per-instance
/// variation from `inst.rand` ([`Variation`]: size, lean, tint).
fn push_tree(buf: &mut MeshBuf, table: &VegSpeciesTable, inst: &VegInstance, base: f32, k: f32, still: bool) {
    let v = Variation::of(inst.rand);
    let p = Plant { at: inst.pos, base, tint: 1.0 + v.tint };
    let kj = k * v.size;
    let lean = |sh_w: f32, t: f32| (v.dx * sh_w * kj * t, v.dy * sh_w * kj * t);
    // Fire states use the species' mature envelope; `hs` is its height against the reference oak (1.6).
    let fire_shape = || table.resolve_shape(inst.species, Maturity::Old, inst.rand);
    match inst.cover {
        Cover::OldGrowth | Cover::YoungForest => {
            let sh = table.resolve_shape(inst.species, inst.cover.maturity(), inst.rand);
            let lift = sh.trunk_frac.max(0.15) * sh.height * kj;
            p.bx(buf, (0.0, 0.0), sh.trunk_width * kj, sh.trunk_width * kj, 0.0, lift * 1.3, TRUNK_COL, false);
            let n = sh.tiers().len().max(1) as f32;
            for (i, t) in sh.tiers().iter().enumerate() {
                let off = lean(sh.crown_width, (i + 1) as f32 / n);
                p.bx(buf, off, t.width * kj, t.width * kj, lift + t.lo * kj, lift + t.hi * kj, sh.tier_color(i), true);
            }
        }
        Cover::Shrub => {
            // Low round-ish clump: three stacked boxes, narrowing and brightening upward.
            let sh = table.resolve_shape(inst.species, Maturity::Shrub, inst.rand);
            let (w, h) = (sh.crown_width * kj, sh.height * kj);
            let bands = [(1.0, 0.0, 0.45, 1.0), (0.75, 0.3, 0.8, 1.06), (0.45, 0.6, 1.0, 1.12)];
            for (i, (bw, lo, hi, lit)) in bands.into_iter().enumerate() {
                let c = sh.crown.map(|x| (x * lit).min(1.0));
                p.bx(buf, lean(sh.crown_width, i as f32 * 0.5), w * bw, w * bw, h * lo, h * hi, c, true);
            }
        }
        Cover::Grass => {
            // Low tuft: two thin flat boxes crossed.
            p.bx(buf, (v.dx * kj, v.dy * kj), 0.26 * kj, 0.05 * kj, 0.0, 0.14 * kj, GRASS_COL, true);
            p.bx(buf, (v.dx * kj, v.dy * kj), 0.05 * kj, 0.22 * kj, 0.0, 0.18 * kj, GRASS_COL, true);
        }
        Cover::Burning => {
            let sh = fire_shape();
            let hs = sh.height / 1.6;
            // Reduced motion holds every flame at full height.
            let flick = if still || inst.burn_phase.is_multiple_of(2) { 1.0 } else { 0.85 };
            let tw = sh.trunk_width * kj;
            p.bx(buf, (0.0, 0.0), tw, tw, 0.0, 0.4 * kj * hs, [0.12, 0.09, 0.07], false);
            let off = lean(sh.crown_width, 0.6);
            let w = 0.9 * sh.crown_width * kj;
            p.bx(buf, off, w, w, 0.3 * kj * hs, (0.3 + 0.85 * flick) * kj * hs, [1.0, 0.42, 0.08], true);
            let w2 = 0.5 * sh.crown_width * kj;
            p.bx(buf, off, w2, w2, (0.3 + 0.85 * flick) * kj * hs, (0.3 + 1.2 * flick) * kj * hs, [1.0, 0.82, 0.30], true);
        }
        Cover::Burnt => {
            // Charred snag: trunk plus two stubs.
            let sh = fire_shape();
            let hs = sh.height / 1.6;
            let tw = 0.9 * sh.trunk_width * kj;
            p.bx(buf, (0.0, 0.0), tw, tw, 0.0, 0.95 * kj * hs, CHAR_COL, false);
            let arm = 0.64 * sh.crown_width * kj;
            let th = 0.1 * kj;
            p.bx(buf, (0.0, 0.0), arm, th, 0.6 * kj * hs, 0.68 * kj * hs, CHAR_COL, false);
            p.bx(buf, (0.0, 0.0), th, 0.7 * arm, 0.42 * kj * hs, 0.5 * kj * hs, CHAR_COL, false);
        }
        Cover::Dead => {
            // Flood-killed (vs charred Burnt): bare brown-to-bleached snag, or a fallen log with
            // its root plate up. No crown either way.
            let sh = fire_shape();
            let hs = sh.height / 1.6;
            let look = DeadTreeLook::of(inst.rand);
            let tw = 0.85 * sh.trunk_width * kj;
            if look.fallen {
                let len = 0.9 * kj * hs;
                let (w, d, off) = if look.along_x { (len, tw, (0.5 * len, 0.0)) } else { (tw, len, (0.0, 0.5 * len)) };
                p.bx(buf, off, w, d, 0.0, tw, look.bark, false);
                let plate = 2.6 * tw;
                p.bx(buf, (0.0, 0.0), plate, plate, 0.0, 1.8 * tw, DEAD_ROOT_COL, false);
            } else {
                p.bx(buf, (0.0, 0.0), tw, tw, 0.0, 0.9 * kj * hs, look.bark, false);
                let arm = 0.7 * sh.crown_width * kj;
                let th = 0.07 * kj;
                p.bx(buf, (0.0, 0.0), arm, th, 0.62 * kj * hs, 0.68 * kj * hs, look.bark, false);
                p.bx(buf, (0.0, 0.0), th, 0.7 * arm, 0.46 * kj * hs, 0.52 * kj * hs, look.bark, false);
            }
        }
        Cover::Regrowth => {
            // Small bright sapling: thin stem, light crown.
            p.bx(buf, (0.0, 0.0), 0.05 * kj, 0.05 * kj, 0.0, 0.16 * kj, [0.36, 0.28, 0.16], false);
            p.bx(buf, lean(0.3, 0.5), 0.3 * kj, 0.3 * kj, 0.1 * kj, 0.3 * kj, SAPLING_COL, true);
        }
    }
}

/// Voxel trees for one extract row (one sim chunk). Sites come from the same sampler as the flat layer
/// ([`sample_row_instances_thinned`]), so a plant keeps its tile, species and rand across the view toggle.
pub(crate) fn build_tree_chunk(
    row: &VegExtractRow,
    chunk: UVec2,
    field: &PixelWorldTerrainField,
    table: &VegSpeciesTable,
    scratch: &mut Vec<(VegInstance, f32)>,
    band: GrowBand,
    still: bool,
) -> TreeMesh {
    let mut out = TreeMesh::default();
    let k = crown_scale(band.lo());
    scratch.clear();
    sample_row_instances_thinned(row, chunk, band.hi(), scratch);
    for (inst, rank) in scratch.iter() {
        let Some(i) = field.index(inst.pos.x.floor() as i32, inst.pos.y.floor() as i32) else {
            continue;
        };
        // Flood water does not remove a tree: it stands on the ground and the water sheet hides
        // what is under the surface (crowns of tall timber stay above a shallow flood). Ecology
        // decides its fate: swept stands turn Bare, drowned ones turn Dead (both via the cell
        // codes). Rivers and lakes carry no stands (`footprint_wet` on the static class).
        push_tree(&mut out.buf, table, inst, field.ground[i], k, still);
        out.end_plant(inst.pos, field.ground[i], *rank);
    }
    out
}

fn tree_chunk_key(row: &VegExtractRow, band: i32, field_rev: u64, still: bool) -> u64 {
    // Held flames ignore the burn clock; 0x100 lies past every clock step, so a toggle rebuilds.
    let burn = match (row.burn_active, still) {
        (false, _) => 0,
        (true, true) => 0x100,
        (true, false) => u64::from(row.frame_index / 3) + 1,
    };
    mix64(
        u64::from(row.cells_rev)
            ^ u64::from(row.species_rev).wrapping_mul(0xD6E8_FEB8_6659_FD93)
            ^ burn << 40
            ^ field_rev.wrapping_mul(0x9E37_79B9)
            ^ ((row.modifiers.mean_density.clamp(0.0, 1.0) * 16.0) as u64) << 56
            ^ (band as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F),
    )
}

#[allow(clippy::too_many_arguments)]
/// Voxel camera domain: the frame plus whether layers may cull against it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VoxelCamView<'w> {
    frame: Res<'w, PixelWorldCameraFrame>,
    culling: Res<'w, super::PixelWorldCulling>,
    real: Option<Res<'w, Time<Real>>>,
    motion: Option<Res<'w, ReducedMotionSettings>>,
}

/// CPU tree mesh publication assets and the corresponding chunk state.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TreeMeshOutput<'w, 's> {
    commands: Commands<'w, 's>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<TreeMaterial>>,
    state: Local<'s, TreeLayerState>,
    gpu_frame: Option<ResMut<'w, PixelWorldTreeGpuFrame>>,
    gpu_ready: Option<Res<'w, PixelWorldTreeGpuReady>>,
}

pub(crate) fn sync_pixel_world_trees(
    mode: Option<Res<WorldPresentationMode>>,
    view: VoxelCamView,
    field: Res<PixelWorldTerrainField>,
    veg: Option<Res<VegetationExtractFrame>>,
    table: Res<VegSpeciesTable>,
    matrices: Query<&ChunkCellMatrix>,
    TreeMeshOutput {
        mut commands,
        mut meshes,
        mut materials,
        mut state,
        mut gpu_frame,
        gpu_ready,
    }: TreeMeshOutput,
    mut measure: ResMut<PixelWorldMeasure>,
) {
    measure.tree_rebuild_chunks_frame = 0;
    measure.tree_rebuild_ms_frame = 0.0;
    measure.tree_chunks_pending = None;
    let cam = &*view.frame;
    if !pixel_world_on(&mode, cam, &field) {
        if let Some(frame) = gpu_frame.as_mut() {
            clear_tree_gpu_frame(frame);
        }
        return;
    }
    let Some(veg) = veg else {
        if let Some(frame) = gpu_frame.as_mut() {
            clear_tree_gpu_frame(frame);
        }
        return;
    };
    let mut pending = 0;
    if table.is_changed() {
        // New species table: every chunk mesh is stale.
        for (_, slot) in state.chunks.drain() {
            commands.entity(slot.entity).despawn();
        }
    }
    let chunk = matrices
        .iter()
        .next()
        .map(|m| m.size)
        .filter(|s| s.x > 0 && s.y > 0)
        .unwrap_or(UVec2::splat(CHUNK_TILES_SIM));
    let still = motion_still(view.motion.as_deref());
    let dt = view.real.as_deref().map_or(0.0, Time::delta_secs);
    let (shown, band) = state.growth.follow(cam.px_per_tile, dt);
    let gpu_path = gpu_frame.is_some() && gpu_ready.as_ref().is_some_and(|r| r.is_ready());
    if gpu_path {
        let started = Instant::now();
        let rebuilt = {
            let TreeLayerState {
                resident, scratch, ..
            } = &mut *state;
            refresh_resident_trees(
                resident,
                veg.as_ref(),
                chunk,
                field.as_ref(),
                table.as_ref(),
                still,
                scratch,
            )
        };
        measure.tree_rebuild_chunks_frame = rebuilt;
        measure.tree_rebuild_ms_frame = if rebuilt == 0 {
            0.0
        } else {
            started.elapsed().as_secs_f32() * 1_000.0
        };
        measure.tree_chunks_pending = Some(0);
        if let Some(frame) = gpu_frame.as_mut() {
            publish_tree_gpu_frame(
                frame,
                &state.resident,
                cam,
                field.as_ref(),
                table.as_ref(),
                view.culling.trees,
                still,
                shown,
            );
        }
        for (_, slot) in state.chunks.drain() {
            commands.entity(slot.entity).despawn();
        }
        return;
    }
    if let Some(frame) = gpu_frame.as_mut() {
        clear_tree_gpu_frame(frame);
    }
    let material = state
        .material
        .get_or_insert_with(|| materials.add(tree_material()))
        .clone();

    let csize = Vec2::new(chunk.x as f32, chunk.y as f32);
    // Chunks overlapping the ground the screen sees, at any height the map has.
    let seen = |margin| GroundCullRect::from_camera_relief(cam, field.min_h, field.max_h + TREE_TOP_UNITS, margin);
    let (footprint, drop_rect) = (seen(TREE_VIEW_MARGIN_TILES), seen(TREE_DROP_MARGIN_TILES));
    let mut wanted: Vec<(f32, &VegExtractRow)> = veg
        .rows
        .iter()
        .filter_map(|r| {
            let c0 = r.coord.as_vec2() * csize;
            let c1 = c0 + csize;
            // DX-2: cull against ground footprint unless `PIXEL_WORLD_CULL=0`.
            let rect = if state.chunks.contains_key(&r.coord) { &drop_rect } else { &footprint };
            let overlaps = !view.culling.trees || rect.overlaps_aabb(c0, c1);
            let d = (c0 + csize * 0.5).distance(cam.focus);
            overlaps.then_some((d, r))
        })
        .collect();
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let keep: std::collections::HashSet<IVec2> = wanted.iter().map(|(_, r)| r.coord).collect();
    state.chunks.retain(|coord, slot| {
        let k = keep.contains(coord);
        if !k {
            commands.entity(slot.entity).despawn();
        }
        k
    });

    // Zoom bands overlap, so a chunk still on the last band looks the same as its neighbours: the
    // per-frame budget (nearest first) is enough; no burst remesh of the whole view.
    let mut budget = TREE_CHUNKS_PER_FRAME;
    for (_, row) in wanted {
        // Trees stand on `field.ground` only: key on the ground revision. `revision` bumps on
        // every water rebuild, which re-meshed every tree chunk per water tick (flicker).
        let key = tree_chunk_key(row, band.0, field.ground_revision, still);
        if state.chunks.get(&row.coord).is_some_and(|s| s.key == key) {
            continue;
        }
        if budget == 0 {
            pending += 1;
            continue;
        }
        budget -= 1;
        let started = Instant::now();
        let buf = build_tree_chunk(
            row,
            chunk,
            field.as_ref(),
            &table,
            &mut state.scratch,
            band,
            still,
        );
        measure.tree_rebuild_ms_frame += started.elapsed().as_secs_f32() * 1_000.0;
        measure.tree_rebuild_chunks_frame += 1;
        let prev = state.chunks.remove(&row.coord);
        let slot = publish_tree_chunk(&mut commands, &mut meshes, &material, prev, buf, (key, band));
        state.chunks.insert(row.coord, slot);
    }
    measure.tree_chunks_pending = Some(pending);
    for slot in state.chunks.values_mut() {
        let tag = slot.band.tag(shown);
        if slot.tag != Some(tag) {
            slot.tag = Some(tag);
            commands.entity(slot.entity).try_insert(MeshTag::new(tag));
        }
    }
}

/// Publish a rebuilt chunk mesh. The chunk keeps its entity and mesh handle: the asset is replaced in
/// place, so a burn-frame rebuild never despawns the old draw before the new one is GPU-prepared.
fn publish_tree_chunk(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<TreeMaterial>,
    prev: Option<TreeChunkSlot>,
    buf: TreeMesh,
    (key, band): (u64, GrowBand),
) -> TreeChunkSlot {
    let empty = buf.is_empty();
    match prev {
        Some(mut slot) => {
            if empty {
                commands.entity(slot.entity).try_insert(Visibility::Hidden);
            } else {
                let mesh = buf.into_mesh();
                match slot.mesh.as_ref().filter(|h| meshes.contains(*h)) {
                    Some(h) => {
                        let _ = meshes.insert(h, mesh);
                        commands.entity(slot.entity).try_insert(Visibility::Inherited);
                    }
                    None => {
                        let h = meshes.add(mesh);
                        commands.entity(slot.entity).try_insert((
                            Mesh3d(h.clone()),
                            MeshMaterial3d(material.clone()),
                            layer(),
                            Pickable::IGNORE,
                            Visibility::Inherited,
                        ));
                        slot.mesh = Some(h);
                    }
                }
            }
            slot.key = key;
            slot.band = band;
            slot
        }
        None if empty => TreeChunkSlot {
            entity: commands.spawn((PixelWorldTreeChunk, Transform::IDENTITY, Visibility::Hidden)).id(),
            key,
            mesh: None,
            band,
            tag: None,
        },
        None => {
            let h = meshes.add(buf.into_mesh());
            let entity = commands
                .spawn((
                    PixelWorldTreeChunk,
                    Mesh3d(h.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::IDENTITY,
                    Visibility::Inherited,
                    layer(),
                    Pickable::IGNORE,
                ))
                .id();
            TreeChunkSlot { entity, key, mesh: Some(h), band, tag: None }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Construction sites
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldSiteLayer;

struct SiteChunkDraw {
    entity: Entity,
    mesh: Option<Handle<Mesh>>,
    mesh_rev: u64,
}

#[derive(Default)]
pub(crate) struct SiteLayerState {
    material: Option<Handle<SiteMaterial>>,
    chunks: HashMap<(Entity, IVec2), SiteChunkDraw>,
    seen_revision: u64,
}

/// Wall colour and full height (world units, one tile = one unit) per archetype.
fn archetype_look(a: SiteArchetype) -> ([f32; 3], [f32; 3], f32) {
    match a {
        SiteArchetype::CivilHousing => ([0.80, 0.64, 0.50], [0.58, 0.26, 0.20], 1.8),
        SiteArchetype::Factory => ([0.58, 0.60, 0.62], [0.36, 0.38, 0.42], 2.6),
        SiteArchetype::PowerPlant => ([0.64, 0.62, 0.56], [0.30, 0.30, 0.32], 3.4),
        SiteArchetype::RailDepot => ([0.52, 0.44, 0.36], [0.34, 0.30, 0.28], 1.6),
        SiteArchetype::MilitaryBase => ([0.44, 0.49, 0.34], [0.32, 0.36, 0.25], 1.4),
        SiteArchetype::Airbase => ([0.50, 0.52, 0.48], [0.38, 0.40, 0.36], 2.0),
        // EW / sensor pads are low yards — silhouette height comes from props (mast / dish).
        SiteArchetype::RadarSite | SiteArchetype::SensorPost => ([0.62, 0.64, 0.66], [0.48, 0.50, 0.52], 0.85),
        SiteArchetype::TrenchLine => ([0.34, 0.27, 0.19], [0.30, 0.24, 0.17], 0.3),
        SiteArchetype::BunkerComplex => ([0.58, 0.58, 0.54], [0.46, 0.46, 0.43], 1.0),
        SiteArchetype::DefensiveWall => ([0.62, 0.60, 0.57], [0.52, 0.50, 0.48], 1.4),
        SiteArchetype::DragonTeeth => ([0.68, 0.68, 0.65], [0.60, 0.60, 0.58], 0.6),
        SiteArchetype::Minefield => ([0.42, 0.32, 0.22], [0.42, 0.32, 0.22], 0.08),
        SiteArchetype::FuelDepot => ([0.78, 0.75, 0.58], [0.62, 0.58, 0.42], 1.6),
        SiteArchetype::WaterPlant => ([0.56, 0.66, 0.74], [0.40, 0.50, 0.60], 1.6),
        SiteArchetype::Dam => ([0.48, 0.50, 0.54], [0.32, 0.34, 0.38], 2.8),
    }
}

/// Ochre of a structure still going up (blends toward the archetype colours as it completes).
const BUILD_TINT: [f32; 3] = [0.82, 0.66, 0.32];
/// Shell height fraction when the structural stage starts / ends.
const BUILD_FRAC_START: f32 = 0.12;
const BUILD_FRAC_END: f32 = 0.9;

/// Height fraction + colour override per phase (`None` = archetype colours). `progress` is the
/// site's progress within its current phase (`SiteStageProgress`, 0..1): the shell rises with it
/// during `UnderConstruction` instead of sitting at a fixed height until it flips to built.
fn phase_look(p: SiteConstructionPhase, progress: f32) -> (f32, Option<[f32; 3]>, f32) {
    let t = if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
    match p {
        SiteConstructionPhase::Planned | SiteConstructionPhase::Surveying => (0.0, Some([0.92, 0.84, 0.36]), 1.0),
        SiteConstructionPhase::Clearing => (0.0, Some([0.48, 0.36, 0.22]), 1.0),
        SiteConstructionPhase::Foundation => (0.0, Some([0.66, 0.66, 0.63]), 1.0),
        SiteConstructionPhase::UnderConstruction => (
            BUILD_FRAC_START + (BUILD_FRAC_END - BUILD_FRAC_START) * t,
            Some(BUILD_TINT),
            1.0,
        ),
        SiteConstructionPhase::Provisioning => (BUILD_FRAC_END + (1.0 - BUILD_FRAC_END) * t, None, 1.0),
        SiteConstructionPhase::Operational => (1.0, None, 1.0),
        SiteConstructionPhase::Damaged => (0.7, None, 0.45),
        SiteConstructionPhase::Offline => (1.0, None, 0.7),
        SiteConstructionPhase::Abandoned => (0.45, None, 0.35),
    }
}

/// Max authored storeys for a placed Studio package (3 m storeys; the package loader already
/// validates 1..=12). The footprint massing derive stays capped at `MASSING_FLOORS_MAX` for the
/// ghost and water — only placed package heights lift to 12 (SEI-2).
const PACKAGE_FLOORS_MAX: u8 = 12;

/// Tallest authored bay floors of a resolved package (rotation-invariant; the loader caps it at 12).
fn tallest_package_floors(package: &StudioPackage) -> u8 {
    package.cells.iter().map(|b| b.floors).max().unwrap_or(1) as u8
}

fn hall_key(hall: StationHall) -> u64 {
    let q = |v: f32| (v * 64.0).round() as i64 as u64;
    mix64(q(hall.min.x) ^ q(hall.min.y) << 16 ^ q(hall.max.x) << 32 ^ q(hall.max.y) << 48 ^ q(hall.out.x) << 8 ^ q(hall.out.y) << 24 ^ (hall.kind as u64) << 63)
}

/// Tallest authored bay floors for a placed Studio building, or `None` when the site has no
/// package that fits its committed footprint (engine geometry / ghost / water keep the massing
/// derive). Mirrors [`Facade::new`]'s package selection so the extent never disagrees with the
/// drawn facade.
fn site_package_floors(
    packages: Option<&StudioPackageBook>,
    revision: Option<u32>,
    planned: &PlannedSite,
    fp: &SiteFootprint,
) -> Option<u8> {
    if let Some(kind) = HallKind::of(planned) {
        return Some(fire_station_look::floors(kind));
    }
    let book = packages?;
    let min = fp.tiles.iter().copied().reduce(IVec2::min)?;
    let max = fp.tiles.iter().copied().reduce(IVec2::max)?;
    let turns = planned.rotation_quarter_turns();
    let planned_min = IVec2::new(planned.origin.x as i32, planned.origin.z as i32);
    let planned_size = UVec2::new(planned.footprint.width, planned.footprint.depth);
    let (package, _) = book.site_package(
        planned.catalog_id.as_deref()?, revision,
        (min, (max - min + IVec2::ONE).as_uvec2()),
        (planned_min, planned_size),
        turns,
    )?;
    Some(tallest_package_floors(package))
}

/// Drawn vertical extent `(lo, hi)` of a site's columns, shared by the mesh and the voxel pick so
/// a click hits exactly what is drawn (OP-1). Placed Studio buildings stand at their authored
/// height; the ghost, water and dam keep the footprint massing derive (see
/// [`site_vertical_extent_with_floors`]).
pub(crate) fn site_vertical_extent<'a>(
    planned: &PlannedSite,
    site: &ConstructionSite,
    progress: f32,
    tiles: impl Iterator<Item = &'a IVec2>,
    field: &PixelWorldTerrainField,
) -> Option<(f32, f32)> {
    let floors = HallKind::of(planned).map(fire_station_look::floors);
    site_vertical_extent_with_floors(planned, site, progress, tiles, field, floors)
}

/// [`site_vertical_extent`] with an explicit authored floor count. `Some(floors)` is a placed
/// Studio package (tallest bay × 3 m, capped at [`PACKAGE_FLOORS_MAX`]); `None` keeps the
/// footprint-size massing derive for the ghost, water and missing-package fallback.
pub(crate) fn site_vertical_extent_with_floors<'a>(
    planned: &PlannedSite,
    site: &ConstructionSite,
    progress: f32,
    tiles: impl Iterator<Item = &'a IVec2>,
    field: &PixelWorldTerrainField,
    floors: Option<u8>,
) -> Option<(f32, f32)> {
    let mut top = f32::NEG_INFINITY;
    let mut bottom = f32::INFINITY;
    let mut n = 0u32;
    for t in tiles {
        n += 1;
        if let Some(i) = field.index(t.x, t.y) {
            // Ground only: water tops made every flooded building stretch with the flood (CLOSE-W2).
            top = top.max(field.ground[i]);
            bottom = bottom.min(field.ground[i]);
        }
    }
    if !top.is_finite() {
        return None;
    }
    let (frac, _, _) = phase_look(site.phase, progress);
    // Placed packages stand at their authored height (3 m storeys, like the facade's `top()`);
    // everything else derives from footprint size and the archetype look.
    let full = match floors {
        Some(floors) => 3.0 * field.units_per_metre * f32::from(floors.clamp(1, PACKAGE_FLOORS_MAX)),
        None => {
            let (_, _, base) = archetype_look(planned.archetype);
            let floors = derive_massing_floors(n, None);
            base * (1.0 + 0.25 * f32::from(floors.saturating_sub(1)))
        }
    };
    // Slabs (planned / clearing / foundation) sit just over the ground; the rest stand up. The
    // foundation slab thickens as it is poured.
    let height = if planned.archetype == SiteArchetype::Dam && site.phase == SiteConstructionPhase::UnderConstruction {
        // DamWorks interpolates each section from its own bed to this target.
        full * BUILD_FRAC_END
    } else if frac <= 0.0 {
        match site.phase {
            SiteConstructionPhase::Foundation => 0.12 + 0.18 * progress.clamp(0.0, 1.0),
            _ => 0.12,
        }
    } else if floors.is_some() {
        // Package storeys scale with the same phase fraction the facade uses (`Facade::storey`),
        // with no readability floor: the pick must hit exactly the drawn roof.
        full * frac
    } else {
        (full * frac).max(0.3)
    };
    Some((bottom - 0.4, top + height))
}

/// Show earthwork first, then stagger compacted lifts along the span. These are
/// visual sections of one material-limited stage, never hydraulic barriers.
#[derive(Clone, Copy)]
struct DamWorks {
    axis: IVec2,
    start: i32,
    span: i32,
    progress: f32,
    phase: SiteConstructionPhase,
}

impl DamWorks {
    fn new(kind: SiteArchetype, phase: SiteConstructionPhase, progress: f32, tiles: &[IVec2]) -> Option<Self> {
        use SiteConstructionPhase::*;
        if kind != SiteArchetype::Dam || !matches!(phase, Planned | Surveying | Clearing | Foundation | UnderConstruction) {
            return None;
        }
        let first = *tiles.first()?;
        let (min, max) = tiles.iter().fold((first, first), |(a, b), &t| (a.min(t), b.max(t)));
        let size = max - min;
        let axis = if size.x >= size.y { IVec2::X } else { IVec2::Y };
        let progress = if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
        // Match the site mesh cache so picking also stays fixed between rebuilds.
        let progress = (progress * 20.0).floor() / 20.0;
        Some(Self { axis, start: min.dot(axis), span: size.dot(axis) + 1, progress, phase })
    }

    fn section(self, t: IVec2) -> i32 {
        (t.dot(self.axis) - self.start) * self.span.min(8) / self.span
    }

    fn top(self, t: IVec2, field: &PixelWorldTerrainField, lo: f32, hi: f32) -> f32 {
        let ground = field.index(t.x, t.y).map_or(lo, |i| field.ground[i]);
        if self.phase != SiteConstructionPhase::UnderConstruction {
            let depth = if self.phase == SiteConstructionPhase::Foundation {
                0.12 + 0.18 * self.progress
            } else {
                0.12
            };
            return (ground + depth).min(hi);
        }
        // Alternate leading and trailing sections. All start at the footing
        // and meet at one crest. A stalled delivery freezes the working face.
        let p = self.progress;
        let lag = [0.0, 0.65, 0.25, 0.9][self.section(t) as usize % 4];
        let lift = p - lag * p * (1.0 - p);
        let base = (ground + 0.3).min(hi);
        base + (hi - base) * lift
    }
}

/// One drawn site box for voxel picking (tactical XY bounds + vertical extent).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SitePickBox {
    pub min: Vec2,
    pub max: Vec2,
    pub lo: f32,
    pub hi: f32,
}

/// Drawn site boxes in the voxel view (render publishes, the pointer gate reads; OP-1).
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PixelWorldSitePickBoxes(pub Vec<SitePickBox>);

/// Publish every site's drawn box so the voxel pick can hit sites standing above the ground
/// (a dam across a river: the ground ray passed over it and landed on the water behind).
pub(crate) fn publish_pixel_world_site_pick_boxes(
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    sites: Query<(
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&crate::construction::SiteStageProgress>,
        Option<&SitePackagePin>,
        Option<&StationHall>,
    )>,
    packages: Option<Res<StudioPackageBook>>,
    mut out: ResMut<PixelWorldSitePickBoxes>,
    mut previous: Local<Option<u64>>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        if !out.0.is_empty() {
            out.0.clear();
        }
        *previous = None;
        return;
    }
    // Pick boxes follow the drawn roof. Rebuilding them every frame walked every bay of every
    // large site and scanned the footprint with a linear tile search.
    let mut key = mix64(packages.as_ref().map_or(0, |p| p.revision) ^ field.ground_revision);
    for (planned, site, fp, stage, pin, station) in &sites {
        let built = stage.map_or(0u64, |s| (s.progress.clamp(0.0, 1.0) * 20.0) as u64);
        key = mix64(
            key ^ built
                ^ (site.phase as u64) << 8
                ^ u64::from(pin.map_or(0, |pin| pin.package_revision)) << 16
                ^ (fp.tiles.len() as u64) << 32
                ^ fp.tiles.first().map_or(0, |t| (t.x as u32 as u64) ^ (t.y as u32 as u64) << 16)
                ^ u64::from(planned.origin.x) << 40
                ^ u64::from(planned.origin.z) << 48
                ^ u64::from(planned.rotation_quarter_turns()) << 56
                ^ station.map_or(0, |h| hall_key(*h)),
        );
    }
    if *previous == Some(key) {
        return;
    }
    *previous = Some(key);
    let mut boxes = Vec::new();
    for (planned, site, fp, stage, pin, station) in &sites {
        let progress = stage.map_or(0.0, |s| s.progress);
        let revision = pin.map(|pin| pin.package_revision);
        let floors = site_package_floors(packages.as_deref(), revision, planned, fp);
        let Some((lo, hi)) = site_vertical_extent_with_floors(planned, site, progress, fp.tiles.iter(), &field, floors) else {
            continue;
        };
        if let Some(facade) = Facade::new(packages.as_deref(), revision, planned, fp, site, progress, &field, lo) {
            let owned: HashSet<IVec2> = fp.tiles.iter().copied().collect();
            boxes.extend(facade.pick_boxes(|t| owned.contains(&t)));
            continue;
        }
        if let Some(works) = DamWorks::new(planned.archetype, site.phase, progress, &fp.tiles) {
            for &t in &fp.tiles {
                boxes.push(SitePickBox {
                    min: t.as_vec2(),
                    max: t.as_vec2() + Vec2::ONE,
                    lo,
                    hi: works.top(t, &field, lo, hi),
                });
            }
            continue;
        }
        let (mut mn, mut mx) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for t in &fp.tiles {
            mn = mn.min(t.as_vec2());
            mx = mx.max(t.as_vec2() + Vec2::ONE);
        }
        if let Some(station) = station {
            (mn, mx) = (station.min, station.max);
        }
        boxes.push(SitePickBox { min: mn, max: mx, lo, hi });
    }
    if out.0 != boxes {
        out.0 = boxes;
    }
}

/// Dump-only Studio shell and equipment vertex heights. Does not write the site mesh.
pub(crate) fn measure_studio_drawn_heights(
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    sites: Query<(
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&crate::construction::SiteStageProgress>,
        Option<&SitePackagePin>,
    )>,
    packages: Option<Res<StudioPackageBook>>,
    mut book: ResMut<PixelWorldMeasure>,
    mut seen: Local<u64>,
) {
    if !crate::dev::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    if !pixel_world_on(&mode, &cam, &field) {
        return;
    }
    let mut key = packages.as_ref().map_or(0, |book| book.revision);
    for (_, site, fp, stage, pin) in &sites {
        key = key
            .wrapping_mul(16777619)
            .wrapping_add(fp.tiles.len() as u64)
            .wrapping_add(u64::from(pin.map_or(0, |pin| pin.package_revision)))
            .wrapping_add(site.phase as u64)
            .wrapping_add(stage.map_or(0, |s| (s.progress * 20.0) as u64));
    }
    if *seen == key && book.studio_packages_measured > 0 {
        return;
    }
    *seen = key;
    let mut shell_m = 0.0_f32;
    let mut shell_verts = 0_u32;
    let mut equipment_m = 0.0_f32;
    let mut equipment_verts = 0_u32;
    let mut measured = 0_u32;
    let mut mesh_time = std::time::Duration::ZERO;
    for (planned, site, fp, stage, pin) in &sites {
        let progress = stage.map_or(0.0, |s| s.progress);
        let revision = pin.map(|pin| pin.package_revision);
        let floors = site_package_floors(packages.as_deref(), revision, planned, fp);
        let Some((lo, _)) = site_vertical_extent_with_floors(planned, site, progress, fp.tiles.iter(), &field, floors) else {
            continue;
        };
        let tiles: HashSet<IVec2> = fp.tiles.iter().copied().collect();
        let mut mesh = MeshBuf::default();
        let started = Instant::now();
        let Some(facade) = Facade::new(packages.as_deref(), revision, planned, fp, site, progress, &field, lo) else {
            continue;
        };
        let spans = facade.draw(
            &mut mesh,
            &tiles,
            &HashMap::new(),
            |_| true,
            1.,
            0.,
            PowerLightState::Powered,
            site.phase,
            false,
            None,
        );
        mesh_time += started.elapsed();
        let (site_shell, site_shell_verts, site_equip, site_equip_verts) = facade.drawn_heights_m(&mesh, &spans);
        if site_shell >= shell_m {
            shell_m = site_shell;
            shell_verts = site_shell_verts;
        }
        if site_equip >= equipment_m {
            equipment_m = site_equip;
            equipment_verts = site_equip_verts;
        }
        measured += 1;
    }
    book.studio_shell_height_m = shell_m;
    book.studio_shell_vertices = shell_verts;
    book.studio_equipment_height_m = equipment_m;
    book.studio_equipment_vertices = equipment_verts;
    book.studio_packages_measured = measured;
    book.studio_mesh_ms = mesh_time.as_secs_f32() * 1000.0;
}

/// Nearest ray entry into any site box: `(t, tactical xy inside the footprint)`.
#[must_use]
pub fn ray_hit_site_boxes(boxes: &[SitePickBox], origin: Vec3, dir: Vec3) -> Option<(f32, Vec2)> {
    let mut best: Option<(f32, Vec2)> = None;
    for b in boxes {
        // World: x = tile x, y = height, z = -tile y.
        let bmin = Vec3::new(b.min.x, b.lo, -b.max.y);
        let bmax = Vec3::new(b.max.x, b.hi, -b.min.y);
        let (mut t0, mut t1) = (0.0f32, f32::INFINITY);
        for a in 0..3 {
            let (o, d, lo, hi) = (origin[a], dir[a], bmin[a], bmax[a]);
            if d.abs() < 1e-8 {
                if o < lo || o > hi {
                    t0 = f32::INFINITY;
                }
                continue;
            }
            let (ta, tb) = ((lo - o) / d, (hi - o) / d);
            t0 = t0.max(ta.min(tb));
            t1 = t1.min(ta.max(tb));
        }
        if t0 <= t1 && t0.is_finite() && best.is_none_or(|(bt, _)| t0 < bt) {
            let p = origin + dir * t0;
            let xy = Vec2::new(p.x, -p.z).clamp(b.min + 0.01, b.max - 0.01);
            best = Some((t0, xy));
        }
    }
    best
}

/// D-1: deterministic broken-column pattern for a damaged building. Scarred: a few columns
/// lose their top; Compromised: about half are down to a stub-to-half height. `None` = intact.
#[must_use]
pub(crate) fn damage_stage_column_fracs(
    stage: crate::construction::DestructibleDamageStage,
    tiles: &[IVec2],
) -> Option<Vec<f32>> {
    use crate::construction::DestructibleDamageStage as S;
    let (share, lo, hi) = match stage {
        S::Intact => return None,
        S::Scarred => (0.25, 0.70, 0.90),
        S::Compromised => (0.55, 0.15, 0.55),
        S::Collapsed => (1.0, 0.0, 0.1),
    };
    Some(
        tiles
            .iter()
            .map(|t| {
                let h = mix64((t.x as u32 as u64) ^ ((t.y as u32 as u64) << 32) ^ 0xD1);
                let u = (h & 0xFFFF) as f32 / 65535.0;
                let v = ((h >> 16) & 0xFFFF) as f32 / 65535.0;
                if u < share { lo + (hi - lo) * v } else { 1.0 }
            })
            .collect(),
    )
}

/// PG-4: catalog-id → power building silhouette (not one grey mast for every plant).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerBuildingLook {
    Transformer,
    Substation,
    Nuclear,
    Hydro,
    Thermal,
}

#[must_use]
fn power_building_look(catalog_id: Option<&str>) -> PowerBuildingLook {
    let id = catalog_id.unwrap_or("").to_ascii_lowercase();
    if id.contains("transformer") {
        PowerBuildingLook::Transformer
    } else if id.contains("substation") {
        PowerBuildingLook::Substation
    } else if id.contains("nuclear") || id.contains("pwr") {
        PowerBuildingLook::Nuclear
    } else if id.contains("hydro") {
        PowerBuildingLook::Hydro
    } else if id.contains("solar") {
        // Flat field — still Thermal-adjacent stack-free look via Hydro hall scale.
        PowerBuildingLook::Hydro
    } else if id.contains("wind") {
        PowerBuildingLook::Thermal // tall stack stands in for tower until a nacelle prop ships
    } else {
        PowerBuildingLook::Thermal
    }
}

/// Catalog-id → air-defence / military pad silhouette (placeholder, IRL-readable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdBuildingLook {
    EarlyWarningRadar,
    SamMedium,
    Shorad,
    AbmTerminal,
    MissileBattery,
    GenericMilitary,
}

#[must_use]
fn ad_building_look(catalog_id: Option<&str>) -> AdBuildingLook {
    let id = catalog_id.unwrap_or("").to_ascii_lowercase();
    if id.contains("radar") || id.contains("early_warning") {
        AdBuildingLook::EarlyWarningRadar
    } else if id.contains("shorad") {
        AdBuildingLook::Shorad
    } else if id.contains("abm") {
        AdBuildingLook::AbmTerminal
    } else if id.contains("sam") {
        AdBuildingLook::SamMedium
    } else if id.contains("missile") || id.contains("battery") || id.contains("tel") {
        AdBuildingLook::MissileBattery
    } else {
        AdBuildingLook::GenericMilitary
    }
}

/// Stacked lattice mast (search / EW radar tower).
fn push_radar_mast(buf: &mut MeshBuf, c: Vec2, base: f32, dim: f32, height: f32) {
    let steel = [0.72, 0.74, 0.78];
    let steps = 5u32;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let w = 0.10 - 0.012 * i as f32;
        column(
            buf,
            c.x - w,
            c.y - w,
            c.x + w,
            c.y + w,
            base + height * t0,
            base + height * t1,
            shade(steel, dim, 1.0),
            shade(steel, dim * 0.82, 1.0),
        );
    }
}

/// Flat-panel AESA / dish face at the top of a mast (reads as rotating search face).
fn push_radar_face(buf: &mut MeshBuf, c: Vec2, base: f32, dim: f32, mast_h: f32) {
    let face = [0.55, 0.78, 0.92];
    let frame = [0.35, 0.38, 0.40];
    let y0 = base + mast_h;
    // Panel face (thin, wide) — like a billboard AESA.
    column(
        buf,
        c.x - 0.55,
        c.y - 0.06,
        c.x + 0.55,
        c.y + 0.06,
        y0,
        y0 + 0.85,
        shade(face, dim, 1.0),
        shade(frame, dim * 0.9, 1.0),
    );
    // Counterweight boom behind the face.
    column(
        buf,
        c.x - 0.08,
        c.y - 0.35,
        c.x + 0.08,
        c.y + 0.05,
        y0 + 0.25,
        y0 + 0.45,
        shade(frame, dim, 1.0),
        shade(frame, dim * 0.85, 1.0),
    );
}

/// Angled box TEL (Patriot / S-300 style canister bank).
fn push_tel_box(
    buf: &mut MeshBuf,
    c: Vec2,
    base: f32,
    dim: f32,
    dx: f32,
    dy: f32,
    yaw_sign: f32,
) {
    let olive = [0.38, 0.42, 0.30];
    let trim = [0.22, 0.24, 0.18];
    // Stepped boxes climb away from the pad → “elevated” launcher look without real rotation.
    let ox = c.x + dx;
    let oy = c.y + dy;
    for (i, (lo, hi, stretch)) in [
        (0.0_f32, 0.45, 0.55),
        (0.45, 0.95, 0.70),
        (0.95, 1.55, 0.85),
    ]
    .into_iter()
    .enumerate()
    {
        let along = yaw_sign * (0.12 * i as f32);
        column(
            buf,
            ox - 0.22 + along,
            oy - stretch * 0.5,
            ox + 0.22 + along,
            oy + stretch * 0.5,
            base + lo,
            base + hi,
            shade(olive, dim, 1.0),
            shade(trim, dim * 0.88, 1.0),
        );
    }
}

fn push_ad_building_props(
    buf: &mut MeshBuf,
    catalog_id: Option<&str>,
    origin: Vec2,
    hi: f32,
    dim: f32,
) {
    let look = ad_building_look(catalog_id);
    let pad = [0.40, 0.38, 0.32];
    let olive = [0.36, 0.40, 0.28];
    let steel = [0.58, 0.60, 0.62];
    match look {
        AdBuildingLook::EarlyWarningRadar => {
            // Yard pad + tall lattice mast + AESA face (IRL: 59N6 / AN/TPS-class silhouette).
            column(
                buf,
                origin.x - 0.7,
                origin.y - 0.7,
                origin.x + 0.7,
                origin.y + 0.7,
                hi,
                hi + 0.25,
                shade(pad, dim, 1.0),
                shade(pad, dim * 0.85, 1.0),
            );
            push_radar_mast(buf, origin, hi + 0.25, dim, 4.2);
            push_radar_face(buf, origin, hi + 0.25, dim, 4.2);
            // Equipment shelter at the foot.
            column(
                buf,
                origin.x + 0.55,
                origin.y - 0.35,
                origin.x + 1.15,
                origin.y + 0.35,
                hi,
                hi + 0.7,
                shade(olive, dim, 1.0),
                shade(olive, dim * 0.85, 1.0),
            );
        }
        AdBuildingLook::SamMedium => {
            // Concrete apron + organic FC dish + 3 angled TELs (IRL: Patriot / S-300 battery).
            column(
                buf,
                origin.x - 1.1,
                origin.y - 1.0,
                origin.x + 1.1,
                origin.y + 1.0,
                hi,
                hi + 0.18,
                shade(pad, dim, 1.0),
                shade(pad, dim * 0.85, 1.0),
            );
            push_radar_mast(buf, origin + Vec2::new(-0.75, 0.55), hi + 0.18, dim, 1.8);
            push_radar_face(buf, origin + Vec2::new(-0.75, 0.55), hi + 0.18, dim, 1.8);
            push_tel_box(buf, origin, hi + 0.18, dim, 0.55, -0.15, 1.0);
            push_tel_box(buf, origin, hi + 0.18, dim, 0.05, 0.55, -1.0);
            push_tel_box(buf, origin, hi + 0.18, dim, -0.35, -0.55, 1.0);
        }
        AdBuildingLook::Shorad => {
            // Low turret hull + twin short tubes + cupola radar (IRL: Pantsir / C-RAM).
            column(
                buf,
                origin.x - 0.55,
                origin.y - 0.55,
                origin.x + 0.55,
                origin.y + 0.55,
                hi,
                hi + 0.55,
                shade(olive, dim, 1.0),
                shade(olive, dim * 0.85, 1.0),
            );
            column(
                buf,
                origin.x - 0.28,
                origin.y - 0.28,
                origin.x + 0.28,
                origin.y + 0.28,
                hi + 0.55,
                hi + 1.05,
                shade(steel, dim, 1.0),
                shade(steel, dim * 0.85, 1.0),
            );
            for dx in [-0.18, 0.18] {
                column(
                    buf,
                    origin.x + dx - 0.07,
                    origin.y - 0.05,
                    origin.x + dx + 0.07,
                    origin.y + 0.85,
                    hi + 0.85,
                    hi + 1.15,
                    shade([0.25, 0.26, 0.22], dim, 1.0),
                    shade([0.18, 0.19, 0.16], dim, 1.0),
                );
            }
            // Sensor ball / FC dish on the turret roof.
            column(
                buf,
                origin.x - 0.14,
                origin.y - 0.14,
                origin.x + 0.14,
                origin.y + 0.14,
                hi + 1.05,
                hi + 1.45,
                shade([0.50, 0.72, 0.88], dim, 1.0),
                shade(steel, dim * 0.9, 1.0),
            );
        }
        AdBuildingLook::AbmTerminal => {
            // Vertical silo bank + bunker (IRL: THAAD / A-135 terminal pad).
            column(
                buf,
                origin.x - 0.9,
                origin.y - 0.7,
                origin.x + 0.9,
                origin.y + 0.7,
                hi,
                hi + 0.35,
                shade(pad, dim, 1.0),
                shade(pad, dim * 0.85, 1.0),
            );
            for (i, (dx, dy)) in [(-0.35, -0.2), (0.0, -0.2), (0.35, -0.2), (-0.18, 0.25), (0.18, 0.25)]
                .into_iter()
                .enumerate()
            {
                let h = 2.2 + 0.15 * (i % 2) as f32;
                column(
                    buf,
                    origin.x + dx - 0.14,
                    origin.y + dy - 0.14,
                    origin.x + dx + 0.14,
                    origin.y + dy + 0.14,
                    hi + 0.35,
                    hi + 0.35 + h,
                    shade(olive, dim, 1.0),
                    shade([0.22, 0.24, 0.18], dim, 1.0),
                );
            }
            push_radar_mast(buf, origin + Vec2::new(0.85, 0.55), hi + 0.35, dim, 2.4);
            push_radar_face(buf, origin + Vec2::new(0.85, 0.55), hi + 0.35, dim, 2.4);
        }
        AdBuildingLook::MissileBattery => {
            // Strike TEL pad: bunker + long angled rail (scud / cruise launcher).
            column(
                buf,
                origin.x - 0.45,
                origin.y - 0.45,
                origin.x + 0.45,
                origin.y + 0.45,
                hi,
                hi + 0.55,
                shade(olive, dim, 1.0),
                shade(olive, dim * 0.85, 1.0),
            );
            push_tel_box(buf, origin, hi + 0.55, dim, 0.15, 0.0, 1.0);
            column(
                buf,
                origin.x - 0.06,
                origin.y - 0.2,
                origin.x + 0.06,
                origin.y + 1.1,
                hi + 0.9,
                hi + 1.15,
                shade([0.50, 0.48, 0.40], dim, 1.0),
                shade([0.35, 0.34, 0.28], dim, 1.0),
            );
        }
        AdBuildingLook::GenericMilitary => {
            column(
                buf,
                origin.x - 0.35,
                origin.y - 0.35,
                origin.x + 0.35,
                origin.y + 0.35,
                hi,
                hi + 0.5,
                shade(olive, dim, 1.0),
                shade(olive, dim * 0.85, 1.0),
            );
            column(
                buf,
                origin.x - 0.08,
                origin.y - 0.25,
                origin.x + 0.08,
                origin.y + 0.45,
                hi + 0.5,
                hi + 1.4,
                shade([0.55, 0.52, 0.42], dim, 1.0),
                shade([0.40, 0.38, 0.30], dim, 1.0),
            );
        }
    }
}

fn push_cooling_tower(buf: &mut MeshBuf, c: Vec2, base: f32, dim: f32) {
    // Hyperboloid approx: wide base → pinch → wide lip.
    let concrete = [0.72, 0.70, 0.66];
    let rings = [
        (0.55, 0.0, 1.1),
        (0.42, 1.1, 2.4),
        (0.32, 2.4, 3.6),
        (0.38, 3.6, 4.4),
        (0.48, 4.4, 4.9),
    ];
    for (r, lo, hi) in rings {
        column(
            buf,
            c.x - r,
            c.y - r,
            c.x + r,
            c.y + r,
            base + lo,
            base + hi,
            shade(concrete, dim, 1.0),
            shade(concrete, dim * 0.88, 1.0),
        );
    }
}

fn push_power_building_props(
    buf: &mut MeshBuf,
    catalog_id: Option<&str>,
    origin: Vec2,
    hi: f32,
    dim: f32,
    tiles: &std::collections::HashSet<IVec2>,
) {
    let look = power_building_look(catalog_id);
    let steel = [0.55, 0.56, 0.58];
    let pad = [0.42, 0.40, 0.36];
    match look {
        PowerBuildingLook::Transformer => {
            // Oil tank pad + three bushings.
            column(
                buf,
                origin.x - 0.55,
                origin.y - 0.35,
                origin.x + 0.55,
                origin.y + 0.35,
                hi,
                hi + 0.85,
                shade(pad, dim, 1.0),
                shade(pad, dim * 0.85, 1.0),
            );
            for dx in [-0.28, 0.0, 0.28] {
                column(
                    buf,
                    origin.x + dx - 0.06,
                    origin.y - 0.06,
                    origin.x + dx + 0.06,
                    origin.y + 0.06,
                    hi + 0.85,
                    hi + 1.45,
                    shade(steel, dim, 1.0),
                    shade(steel, dim * 0.85, 1.0),
                );
            }
        }
        PowerBuildingLook::Substation => {
            // Yard gantries: two uprights + bus bar.
            for dx in [-0.55, 0.55] {
                column(
                    buf,
                    origin.x + dx - 0.07,
                    origin.y - 0.07,
                    origin.x + dx + 0.07,
                    origin.y + 0.07,
                    hi,
                    hi + 2.2,
                    shade(steel, dim, 1.0),
                    shade(steel, dim * 0.85, 1.0),
                );
            }
            column(
                buf,
                origin.x - 0.62,
                origin.y - 0.05,
                origin.x + 0.62,
                origin.y + 0.05,
                hi + 2.05,
                hi + 2.2,
                shade(steel, dim, 1.0),
                shade(steel, dim * 0.9, 1.0),
            );
            // Equipment pads across a few footprint cells.
            for t in tiles.iter().take(3) {
                let p = Vec2::new(t.x as f32 + 0.5, t.y as f32 + 0.5);
                if (p - origin).length_squared() < 0.01 {
                    continue;
                }
                column(
                    buf,
                    p.x - 0.28,
                    p.y - 0.22,
                    p.x + 0.28,
                    p.y + 0.22,
                    hi,
                    hi + 0.55,
                    shade(pad, dim, 1.0),
                    shade(pad, dim * 0.85, 1.0),
                );
            }
        }
        PowerBuildingLook::Nuclear => {
            // Containment: squat drum near origin; cooling tower offset.
            let dome = [0.68, 0.70, 0.72];
            for (r, lo, hh) in [(0.85, 0.0, 1.6), (0.70, 1.6, 2.6), (0.45, 2.6, 3.2)] {
                column(
                    buf,
                    origin.x - r,
                    origin.y - r,
                    origin.x + r,
                    origin.y + r,
                    hi + lo,
                    hi + hh,
                    shade(dome, dim, 1.0),
                    shade(dome, dim * 0.88, 1.0),
                );
            }
            let tower = origin + Vec2::new(2.2, 1.4);
            push_cooling_tower(buf, tower, hi, dim);
        }
        PowerBuildingLook::Hydro => {
            // Long low powerhouse hall.
            column(
                buf,
                origin.x - 1.4,
                origin.y - 0.45,
                origin.x + 1.4,
                origin.y + 0.45,
                hi,
                hi + 1.6,
                shade([0.58, 0.62, 0.66], dim, 1.0),
                shade([0.48, 0.52, 0.56], dim * 0.9, 1.0),
            );
        }
        PowerBuildingLook::Thermal => {
            push_cooling_tower(buf, origin + Vec2::new(1.1, 0.6), hi, dim);
            // Exhaust stack — tall thin, not the whole plant.
            column(
                buf,
                origin.x - 0.16,
                origin.y - 0.16,
                origin.x + 0.16,
                origin.y + 0.16,
                hi,
                hi + 4.2,
                shade([0.40, 0.38, 0.36], dim, 1.0),
                shade([0.34, 0.32, 0.30], dim * 0.88, 1.0),
            );
        }
    }
}

fn build_site(
    packages: Option<&StudioPackageBook>,
    package_revision: Option<u32>,
    buf: &mut MeshBuf,
    planned: &PlannedSite,
    site: &ConstructionSite,
    progress: f32,
    fp: &SiteFootprint,
    field: &PixelWorldTerrainField,
    mask: Option<&super::DestructionMaskBook>,
    occupied_by_sites: &HashSet<IVec2>,
    column_frac: Option<&[f32]>,
    night_factor: f32,
    supply: PowerLightState,
    detail: SiteDetail,
    glb: Option<(&ProceduralModuleSceneCatalog, &ProceduralModuleRegistry)>,
    looks: &[crate::construction::studio_equipment_state::StudioEquipmentPieceFrame],
    still: bool,
    additions: Option<&crate::construction::SiteEquipmentAdditions>,
    emit: Option<studio_facade::SiteEmit>,
    instances: Option<&std::cell::RefCell<Vec<super::site_gpu::GpuSiteInstance>>>,
    hall: Option<StationHall>,
) {
    if fp.tiles.is_empty() {
        return;
    }
    // DW-3: per-column remaining height (dam columns broken by blast or eroded by flow). Indexed
    // like `fp.tiles`; a broken column is drawn as a low rubble stub, so the notch water pours
    // through is visible.
    let col_frac: std::collections::HashMap<IVec2, f32> = match column_frac {
        Some(f) if f.len() == fp.tiles.len() => fp.tiles.iter().copied().zip(f.iter().copied()).collect(),
        _ => Default::default(),
    };
    // DESTROY-T2.1: omit columns on destroyed mask tiles (same book as ground VS).
    let tiles: std::collections::HashSet<IVec2> = fp
        .tiles
        .iter()
        .copied()
        .filter(|t| {
            hall.is_none_or(|h| h.stands_on(*t)) && mask.is_none_or(|m| m.cell(t.x, t.y) < super::MASK_DESTROYED)
        })
        .collect();
    if tiles.is_empty() {
        return;
    }
    let floors = site_package_floors(packages, package_revision, planned, fp);
    let Some((lo, hi)) = site_vertical_extent_with_floors(planned, site, progress, tiles.iter(), field, floors) else {
        return;
    };
    let (wall, roof, _) = archetype_look(planned.archetype);
    let station = HallKind::of(planned).is_some();
    let (wall, roof) = if station { (fire_station_look::SHELL_WALL, fire_station_look::SHELL_ROOF) } else { (wall, roof) };
    let (frac, tint, dim) = phase_look(site.phase, progress);
    let powered = supply.window_output() > 0.0;
    let _ = night_factor;
    // While the shell goes up its ochre blends toward the finished colours (half-way by the end
    // of the structural stage; Provisioning is already in archetype colours).
    let mix3 = |a: [f32; 3], b: [f32; 3], k: f32| {
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
    };
    let build_k = if site.phase == SiteConstructionPhase::UnderConstruction {
        0.5 * progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let wall = tint.map_or(wall, |c| mix3(c, wall, build_k));
    let roof = tint.map_or(roof, |c| mix3([c[0] * 0.9, c[1] * 0.9, c[2] * 0.9], roof, build_k));
    let side = shade(wall, dim * 0.92, 1.0);
    let cap = shade(roof, dim, 1.0);
    let rubble = shade([0.42, 0.38, 0.33], dim, 1.0);
    let stub = (lo + 0.6).min(hi);
    let works = DamWorks::new(planned.archetype, site.phase, progress, &fp.tiles);
    // A column worn to nothing is gone (its rubble lies in the ground); neighbours face down to
    // the ground there.
    let mut facade = Facade::new(packages, package_revision, planned, fp, site, progress, field, lo);
    if let Some((catalog, registry)) = glb {
        facade = facade.map(|f| f.with_glb(catalog, registry));
    }
    facade = facade.map(|f| f.with_looks(looks, still).with_carve(detail == SiteDetail::Carved));
    if let Some(instances) = instances {
        facade = facade.map(|f| f.with_instances(instances));
    }
    if let Some(added) = additions {
        facade = facade.map(|f| f.with_additions(studio_facade::placed_additions(&added.instances)));
    }
    if let Some(facade) = facade {
        let open_yard_tile = |tile: IVec2| {
            field.index(tile.x, tile.y).is_some()
                && !occupied_by_sites.contains(&tile)
                && mask.is_none_or(|m| m.cell(tile.x, tile.y) < super::MASK_DESTROYED)
        };
        facade.draw(buf, &tiles, &col_frac, open_yard_tile, dim, night_factor, supply, site.phase, detail.coarse(), emit);
        return;
    }
    let min = tiles.iter().copied().reduce(IVec2::min).unwrap_or(IVec2::ZERO);
    let max = tiles.iter().copied().reduce(IVec2::max).unwrap_or(min);
    let width = max.x - min.x + 1;
    let depth = max.y - min.y + 1;
    let index = |t: IVec2| {
        let x = t.x - min.x;
        let y = t.y - min.y;
        (x >= 0 && y >= 0 && x < width && y < depth).then(|| (y * width + x) as usize)
    };
    let mut owned = vec![false; (width * depth) as usize];
    let mut column_fracs = vec![1.0f32; owned.len()];
    for t in &tiles {
        if let Some(i) = index(*t) {
            owned[i] = true;
            column_fracs[i] = col_frac.get(t).copied().unwrap_or(1.0);
        }
    }
    let contains = |t: IVec2| index(t).is_some_and(|i| owned[i]);
    let frac_of = |t: IVec2| index(t).filter(|&i| owned[i]).map_or(1.0, |i| column_fracs[i]);
    let gone = |t: &IVec2| contains(*t) && frac_of(*t) <= BROKEN_COLUMN_GONE_FRAC;
    let emitted = |t: IVec2| emit.is_none_or(|region| region.contains(t));
    let top_of = |t: &IVec2| -> f32 {
        if gone(t) {
            return lo;
        }
        let built = works.map_or(hi, |w| w.top(*t, field, lo, hi));
        let f = frac_of(*t);
        if f < 0.999 {
            (lo + (built - lo) * f.clamp(0.0, 1.0)).max(stub.min(built))
        } else {
            built
        }
    };
    for t in &tiles {
        if gone(t) || !emitted(*t) {
            continue;
        }
        // Outer faces stand a hair outside the tile edge: the terrain's step walls sit exactly on
        // tile edges, and a building wall in the same plane z-fought them (ground blocks flickered
        // through the base of buildings on terraces).
        let out = |d: IVec2| if contains(*t + d) { 0.0 } else { SITE_WALL_OUTSET };
        let (x0, y0) = (t.x as f32 - out(IVec2::new(-1, 0)), t.y as f32 - out(IVec2::new(0, -1)));
        let (x1, y1) = ((t.x + 1) as f32 + out(IVec2::new(1, 0)), (t.y + 1) as f32 + out(IVec2::new(0, 1)));
        // A fire station's hall leaves the front of its plot open.
        let ((x0, y0), (x1, y1)) = hall.map_or(((x0, y0), (x1, y1)), |hall| {
            let (min, max) = (hall.min - SITE_WALL_OUTSET, hall.max + SITE_WALL_OUTSET);
            ((x0.max(min.x), y0.max(min.y)), (x1.min(max.x), y1.min(max.y)))
        });
        let h = top_of(t);
        let broken = frac_of(*t) < 0.999;
        if broken {
            // Broken masonry: four blocks of uneven height, not one flat-topped stub.
            for (k, (bx0, by0, bx1, by1)) in broken_column_blocks(x0, y0, x1, y1).into_iter().enumerate() {
                let bh = broken_block_top(*t, k, lo, h);
                column(buf, bx0, by0, bx1, by1, lo, bh, rubble, shade([0.42, 0.38, 0.33], dim * 0.8, 1.0));
            }
            continue;
        }
        // Top: intact cap.
        let filling = works.filter(|w| w.phase == SiteConstructionPhase::UnderConstruction);
        let cap = filling.map_or(cap, |w| {
            let soil = mix3([0.57, 0.42, 0.27], [0.48, 0.49, 0.46], w.progress);
            shade(soil, dim * if w.section(*t) % 2 == 0 { 1.0 } else { 0.84 }, 1.0)
        });
        buf.quad([p3(x0, y0, h), p3(x1, y0, h), p3(x1, y1, h), p3(x0, y1, h)], Vec3::Y, [Vec2::ZERO; 4], cap);
        // Walls: outer faces, plus the face down to a lower (broken) neighbour column.
        for (d, n, a, b) in [
            (IVec2::new(0, -1), Vec3::Z, Vec2::new(x0, y0), Vec2::new(x1, y0)),
            (IVec2::new(0, 1), Vec3::NEG_Z, Vec2::new(x0, y1), Vec2::new(x1, y1)),
            (IVec2::new(-1, 0), Vec3::NEG_X, Vec2::new(x0, y0), Vec2::new(x0, y1)),
            (IVec2::new(1, 0), Vec3::X, Vec2::new(x1, y0), Vec2::new(x1, y1)),
        ] {
            let nb = *t + d;
            let base = if contains(nb) { top_of(&nb) } else { lo };
            if base >= h {
                continue;
            }
            if filling.is_some() {
                // Horizontal courses share a datum across the stepped work face.
                let step = (hi - lo) / 8.0;
                for course in 0..8 {
                    let bottom = base.max(lo + course as f32 * step);
                    let top = if course == 7 { h } else { h.min(lo + (course + 1) as f32 * step) };
                    if top <= bottom {
                        continue;
                    }
                    let rock = if course % 2 == 0 { [0.36, 0.32, 0.27] } else { [0.44, 0.40, 0.34] };
                    buf.quad([p3(a.x, a.y, bottom), p3(b.x, b.y, bottom), p3(b.x, b.y, top), p3(a.x, a.y, top)], n, [Vec2::ZERO; 4], shade(rock, dim, 1.0));
                }
            } else {
                buf.quad([p3(a.x, a.y, base), p3(b.x, b.y, base), p3(b.x, b.y, h), p3(a.x, a.y, h)], n, [Vec2::ZERO; 4], side);
            }
        }
    }
    if let Some(hall) = hall.filter(|_| frac >= BUILD_FRAC_END && site.phase != SiteConstructionPhase::UnderConstruction) {
        let finish = |id: &str| packages.and_then(|book| book.finishes.get(id)).copied();
        let [concrete, gravel] = fire_station_look::FINISHES.map(finish);
        fire_station_look::Station {
            buf,
            hall,
            foot: lo,
            lo: hi - 3.0 * field.units_per_metre * f32::from(fire_station_look::floors(hall.kind)) * frac,
            hi,
            dim,
            supply: supply.window_output(),
            concrete,
            gravel,
            coarse: detail.coarse(),
            stands: &|t| emitted(t) && contains(t) && frac_of(t) >= 0.999,
        }
        .draw();
        // It has its own windows.
        return;
    }
    // Masts / stacks / power props read the archetype at a glance once the shell stands.
    if frac >= BUILD_FRAC_END && site.phase != SiteConstructionPhase::UnderConstruction {
        let o = tiles.iter().copied().min_by_key(|t| (t.y, t.x)).unwrap_or_default();
        if emitted(o) {
            let c = Vec2::new(o.x as f32 + 0.5, o.y as f32 + 0.5);
            let mast = |buf: &mut MeshBuf, w: f32, h: f32, col: [f32; 3]| {
                column(buf, c.x - w, c.y - w, c.x + w, c.y + w, hi, hi + h, shade(col, dim, 1.0), shade(col, dim * 0.85, 1.0));
            };
            match planned.archetype {
                SiteArchetype::PowerPlant => {
                    push_power_building_props(buf, planned.catalog_id.as_deref(), c, hi, dim, &tiles);
                }
                SiteArchetype::RadarSite | SiteArchetype::SensorPost => {
                    push_ad_building_props(buf, planned.catalog_id.as_deref(), c, hi, dim);
                }
                SiteArchetype::Airbase => mast(buf, 0.12, 2.8, [0.70, 0.72, 0.68]),
                SiteArchetype::Factory if station => {}
                SiteArchetype::Factory => mast(buf, 0.14, 1.6, [0.50, 0.40, 0.34]),
                // SAM / SHORAD / ABM / TEL pads — catalog picks the IRL-ish silhouette.
                SiteArchetype::MilitaryBase => {
                    push_ad_building_props(buf, planned.catalog_id.as_deref(), c, hi, dim);
                }
                _ => {}
            }
        }
    }
    // PG-7: warm window strips on powered buildings after dark.
    let glow = crate::render::window_glow_alpha(night_factor, powered, site.phase);
    if glow > 0.05 {
        // This mesh is opaque. Scale RGB as well as gating geometry at night.
        let win = shade([1.0, 0.82, 0.45], supply.window_output(), glow);
        // Keep openings on surviving exterior faces in stable footprint order.
        let mut remaining = 6;
        for t in fp.tiles.iter().filter(|t| contains(**t) && !gone(t) && emitted(**t)) {
            let h = top_of(t);
            let mid = lo + (h - lo) * 0.55;
            for delta in [IVec2::NEG_Y, IVec2::X, IVec2::Y, IVec2::NEG_X] {
                let adjacent = *t + delta;
                if contains(adjacent) && top_of(&adjacent) >= mid {
                    continue;
                }
                let d = delta.as_vec2();
                let centre = t.as_vec2() + Vec2::splat(0.5) + d * 0.502;
                let tangent = Vec2::new(-d.y, d.x) * 0.3;
                let a = centre - tangent;
                let b = centre + tangent;
                let top = (mid + 0.22).min(h);
                buf.quad(
                    [p3(a.x, a.y, mid), p3(b.x, b.y, mid), p3(b.x, b.y, top), p3(a.x, a.y, top)],
                    p3(d.x, d.y, 0.0),
                    [Vec2::ZERO; 4],
                    win,
                );
                remaining -= 1;
                if remaining == 0 {
                    return;
                }
            }
        }
    }
}

/// Draw every dirty studio section from one facade height pass. `None` means this site has no facade.
#[allow(clippy::too_many_arguments)]
fn draw_facade_chunks(
    packages: Option<&StudioPackageBook>,
    package_revision: Option<u32>,
    planned: &PlannedSite,
    site: &ConstructionSite,
    progress: f32,
    fp: &SiteFootprint,
    field: &PixelWorldTerrainField,
    mask: Option<&super::DestructionMaskBook>,
    occupied_by_sites: &HashSet<IVec2>,
    column_frac: Option<&[f32]>,
    night_factor: f32,
    supply: PowerLightState,
    detail: SiteDetail,
    glb: Option<(&ProceduralModuleSceneCatalog, &ProceduralModuleRegistry)>,
    looks: &[crate::construction::studio_equipment_state::StudioEquipmentPieceFrame],
    still: bool,
    additions: Option<&crate::construction::SiteEquipmentAdditions>,
    chunks: &[(IVec2, studio_facade::SiteEmit)],
    instances: bool,
) -> Option<Vec<(IVec2, MeshBuf, Vec<super::site_gpu::GpuSiteInstance>)>> {
    let col_frac: HashMap<IVec2, f32> = match column_frac {
        Some(f) if f.len() == fp.tiles.len() => fp.tiles.iter().copied().zip(f.iter().copied()).collect(),
        _ => Default::default(),
    };
    let tiles: HashSet<IVec2> = fp
        .tiles
        .iter()
        .copied()
        .filter(|t| mask.is_none_or(|m| m.cell(t.x, t.y) < super::MASK_DESTROYED))
        .collect();
    // Equipment stands and burns by its own state, also where the ground under it is gone.
    if tiles.is_empty() && looks.is_empty() {
        return Some(chunks.iter().map(|(chunk, _)| (*chunk, MeshBuf::default(), Vec::new())).collect());
    }
    let floors = site_package_floors(packages, package_revision, planned, fp);
    let left: Vec<&IVec2> = if tiles.is_empty() { fp.tiles.iter().collect() } else { tiles.iter().collect() };
    let (lo, _) = site_vertical_extent_with_floors(planned, site, progress, left.into_iter(), field, floors)?;
    let (_, _, dim) = phase_look(site.phase, progress);
    let _ = night_factor;
    let mut facade = Facade::new(packages, package_revision, planned, fp, site, progress, field, lo)?;
    if let Some((catalog, registry)) = glb {
        facade = facade.with_glb(catalog, registry);
    }
    facade = facade.with_looks(looks, still).with_carve(detail == SiteDetail::Carved);
    if let Some(added) = additions {
        facade = facade.with_additions(studio_facade::placed_additions(&added.instances));
    }
    let open_yard_tile = |tile: IVec2| {
        field.index(tile.x, tile.y).is_some()
            && !occupied_by_sites.contains(&tile)
            && mask.is_none_or(|m| m.cell(tile.x, tile.y) < super::MASK_DESTROYED)
    };
    Some(facade.draw_chunks(
        &tiles,
        &col_frac,
        open_yard_tile,
        dim,
        night_factor,
        supply,
        site.phase,
        detail.coarse(),
        chunks,
        instances,
    ))
}

/// A dam column worn below this crest fraction is drawn gone.
const BROKEN_COLUMN_GONE_FRAC: f32 = 0.02;
/// Tiles on a side of one site-mesh section. A damaged tile rebuilds its section and the halo.
const SITE_CHUNK_TILES: i32 = 8;
const SITE_DAMAGE_HALO: i32 = 1;

struct CachedSiteChunk {
    key: u64,
    mesh_rev: u64,
    fresh: bool,
    mesh: MeshBuf,
    rows: std::sync::Arc<Vec<GpuSiteInstance>>,
}

#[derive(Default)]
struct CachedSiteMesh {
    look: u64,
    phase: SiteConstructionPhase,
    light_center: Vec2,
    chunks: HashMap<IVec2, CachedSiteChunk>,
    extras: MeshBuf,
    extras_rev: u64,
    extras_fresh: bool,
    damage_fracs: Option<Vec<f32>>,
    damage_keys: HashMap<IVec2, u64>,
    damage_global: u64,
}

/// Chunks whose damage halo covers `tile`.
fn halo_chunks(tile: IVec2) -> [IVec2; 4] {
    let base = site_chunk(tile);
    let local = tile - base * SITE_CHUNK_TILES;
    let dx = if local.x < SITE_DAMAGE_HALO {
        -1
    } else if local.x >= SITE_CHUNK_TILES - SITE_DAMAGE_HALO {
        1
    } else {
        0
    };
    let dy = if local.y < SITE_DAMAGE_HALO {
        -1
    } else if local.y >= SITE_CHUNK_TILES - SITE_DAMAGE_HALO {
        1
    } else {
        0
    };
    let mut chunks = [base, base, base, base];
    let mut n = 1;
    if dx != 0 {
        chunks[n] = base + IVec2::new(dx, 0);
        n += 1;
    }
    if dy != 0 {
        chunks[n] = base + IVec2::new(0, dy);
        n += 1;
    }
    if dx != 0 && dy != 0 {
        chunks[n] = base + IVec2::new(dx, dy);
        n += 1;
    }
    let _ = n;
    chunks
}

/// One spatial pass: each footprint tile updates only the sections its halo touches.
fn refresh_damage_stamp(cached: &mut CachedSiteMesh, tiles: &[IVec2], fracs: Option<&[f32]>) {
    let same = match (cached.damage_fracs.as_deref(), fracs) {
        (None, None) => true,
        (Some(prev), Some(next)) => prev == next,
        _ => false,
    };
    if same && (!cached.damage_keys.is_empty() || fracs.is_none()) {
        return;
    }
    cached.damage_fracs = fracs.map(|f| f.to_vec());
    cached.damage_keys.clear();
    let Some(fracs) = fracs.filter(|fracs| fracs.len() == tiles.len()) else {
        cached.damage_global = 0;
        return;
    };
    for tile in tiles {
        cached.damage_keys.entry(site_chunk(*tile)).or_insert(0);
    }
    for (tile, frac) in tiles.iter().zip(fracs) {
        let touched = halo_chunks(*tile);
        let mut unique = [IVec2::ZERO; 4];
        let mut count = 0usize;
        for chunk in touched {
            if unique[..count].contains(&chunk) {
                continue;
            }
            unique[count] = chunk;
            count += 1;
        }
        for chunk in unique.into_iter().take(count) {
            if let Some(key) = cached.damage_keys.get_mut(&chunk) {
                *key = mix64(
                    *key ^ (tile.x as u32 as u64)
                        ^ (tile.y as u32 as u64).rotate_left(21)
                        ^ (*frac * 20.0) as u64,
                );
            }
        }
    }
    cached.damage_global = cached.damage_keys.values().fold(0u64, |hash, key| mix64(hash ^ *key));
}

fn site_chunk(tile: IVec2) -> IVec2 {
    IVec2::new(tile.x.div_euclid(SITE_CHUNK_TILES), tile.y.div_euclid(SITE_CHUNK_TILES))
}

fn chunk_emit(chunk: IVec2) -> studio_facade::SiteEmit {
    let min = chunk * SITE_CHUNK_TILES;
    studio_facade::SiteEmit {
        min,
        max: min + IVec2::splat(SITE_CHUNK_TILES),
    }
}

#[cfg(test)]
fn chunk_damage_key(tiles: &[IVec2], fracs: Option<&[f32]>, chunk: IVec2) -> u64 {
    let Some(fracs) = fracs.filter(|fracs| fracs.len() == tiles.len()) else {
        return 0;
    };
    let region = chunk_emit(chunk);
    let min = region.min - IVec2::splat(SITE_DAMAGE_HALO);
    let max = region.max + IVec2::splat(SITE_DAMAGE_HALO);
    tiles.iter().zip(fracs).fold(0u64, |key, (tile, frac)| {
        if tile.x < min.x || tile.y < min.y || tile.x >= max.x || tile.y >= max.y {
            key
        } else {
            mix64(
                key ^ (tile.x as u32 as u64)
                    ^ (tile.y as u32 as u64).rotate_left(21)
                    ^ (*frac * 20.0) as u64,
            )
        }
    })
}

/// The four quarter blocks of a broken column's tile.
fn broken_column_blocks(x0: f32, y0: f32, x1: f32, y1: f32) -> [(f32, f32, f32, f32); 4] {
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    [(x0, y0, mx, my), (mx, y0, x1, my), (x0, my, mx, y1), (mx, my, x1, y1)]
}

/// Top of quarter block `k` of broken column `t` standing `lo..h`: the column's height less a
/// fixed per-block share (up to 60 % of it), so the break is jagged and stays the same each remesh.
fn broken_block_top(t: IVec2, k: usize, lo: f32, h: f32) -> f32 {
    let seed = (t.x as u32).wrapping_mul(73_856_093) ^ (t.y as u32).wrapping_mul(19_349_663) ^ (k as u32).wrapping_mul(83_492_791);
    let r = (seed.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
    lo + (h - lo) * (1.0 - 0.6 * r)
}

/// Downstream-toe powerhouse of a hydro dam (`dam_powerhouse_tiles`, the same cells flood damage
/// reads): a long low hall, its back against the dam's downstream face, on the toe ground. A
/// battered hall stands lower and darker; a wrecked one is a rubble stub.
fn push_dam_powerhouse(buf: &mut MeshBuf, dam_tiles: &[IVec2], dam: &crate::construction::DamBody, field: &PixelWorldTerrainField, dim: f32, dam_top: f32) {
    let k = dam.powerhouse_integrity_01.clamp(0.0, 1.0);
    let Some(f) = super::dam_look::powerhouse_frame(dam_tiles, dam.downstream, field, k) else {
        return;
    };
    // Drawn on the dam's own axes, then turned onto the map.
    let mut hall_buf = MeshBuf::default();
    let hall = &mut hall_buf;
    if k <= 0.05 {
        let rubble = shade([0.42, 0.38, 0.33], dim, 1.0);
        column(hall, f.x0, f.y_down, f.x1, f.y_dam, f.ground, f.ground + 0.25, rubble, rubble);
    } else {
        let c = 0.55 + 0.45 * k;
        let wall = [0.58 * c, 0.62 * c, 0.66 * c];
        column(hall, f.x0, f.y_down, f.x1, f.y_dam, f.ground, f.roof, shade(wall, dim, 1.0), shade(wall, dim * 0.88, 1.0));
        // Round penstocks from the dam face into the hall, outlet mouths on its downstream wall.
        super::dam_look::push_powerhouse_pipes(hall, &f, dam_top, dim, k);
    }
    buf.append(hall_buf.turned(crate::construction::DamTurn::new(dam.downstream)));
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct SiteMeshCache<'w, 's> {
    packages: Option<Res<'w, StudioPackageBook>>,
    scenes: Res<'w, ProceduralModuleSceneCatalog>,
    registry: Res<'w, ProceduralModuleRegistry>,
    previous: Local<'s, Option<u64>>,
    slots: Local<'s, HashMap<Entity, CachedSiteMesh>>,
    detail: Local<'s, SiteDetail>,
    equipment: Option<Res<'w, crate::construction::studio_equipment_state::StudioEquipmentFrame>>,
    motion: Option<Res<'w, ReducedMotionSettings>>,
    site_gpu_ready: Option<Res<'w, super::site_gpu::PixelWorldSiteGpuReady>>,
    book: ResMut<'w, PixelWorldSiteDrawBook>,
    measure: ResMut<'w, PixelWorldMeasure>,
}

pub(crate) fn sync_pixel_world_sites(
    lights: Res<BuildingPowerLights>,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    mask: Option<Res<super::DestructionMaskBook>>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    sites: Query<(
        Entity,
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&crate::construction::DamBody>,
        Option<&crate::construction::SiteColumnIntegrity>,
        Option<&crate::construction::DestructibleDamage>,
        Option<&crate::construction::SiteStageProgress>,
        Option<&SitePackagePin>,
        Option<&crate::construction::SiteEquipmentAdditions>,
        Option<&StationHall>,
    )>,
    mut cache: SiteMeshCache,
) {
    let SiteMeshCache {packages, scenes, registry, previous, slots, detail: shown, equipment, motion, site_gpu_ready, book, measure} = &mut cache;
    measure.site_rebuild_chunks_frame = 0;
    measure.site_cached_row_clones_frame = 0;
    measure.site_mesh_buf_clones_frame = 0;
    if !pixel_world_on(&mode, &cam, &field) {
        if !book.live.is_empty() || !book.clear {
            book.clear = true;
            book.live.clear();
            book.uploads.clear();
            book.revision = book.revision.wrapping_add(1);
        }
        return;
    }
    let still = motion_still(motion.as_deref());
    let gpu_instances = site_gpu_ready.as_ref().is_some_and(|ready| ready.is_ready());
    // Per-column remaining height: dams (DW-3) → blast-carved SiteColumnIntegrity → stage pattern
    // (D-1 fallback when fire/flood stamped a ladder without a carve).
    let col_fracs = |dam: Option<&crate::construction::DamBody>,
                     cols: Option<&crate::construction::SiteColumnIntegrity>,
                     dmg: Option<&crate::construction::DestructibleDamage>,
                     tiles: &[IVec2]|
     -> Option<Vec<f32>> {
        if let Some(d) = dam {
            return Some(d.column_integrity.iter().map(|i| crate::construction::dam_column_crest_fraction(*i)).collect());
        }
        if let Some(c) = cols {
            if c.columns.len() == tiles.len() {
                return Some(c.columns.clone());
            }
        }
        dmg.and_then(|d| damage_stage_column_fracs(d.stage, tiles))
    };
    // Sites sit on ground only — same CLOSE-V1 rule as trees: `revision` bumps every water
    // rebuild and was despawn/respawn remeshing the whole site layer each tick (blink).
    let night_factor = night.as_ref().map_or(0.0, |n| n.night_factor);
    let detail = shown.next(cam.px_per_tile);
    **shown = detail;
    let mut key = mix64(packages.as_ref().map_or(0, |p| p.revision.rotate_left(27)) ^ field.ground_revision ^ mask.as_ref().map_or(0, |m| m.revision) ^ detail as u64);
    key = mix64(key ^ lights.revision.rotate_left(17));
    for (e, planned, site, fp, dam, cols, damage, stage, pin, additions, station) in &sites {
        let fr = col_fracs(dam, cols, damage, &fp.tiles);
        if let Some(cached) = slots.get_mut(&e) {
            refresh_damage_stamp(cached, &fp.tiles, fr.as_deref());
        }
        // Spatial revision: unchanged column fractions keep the cached section keys.
        let dmg = slots.get(&e).map_or(0, |cached| cached.damage_global);
        let ph = dam.filter(|d| d.powerhouse).map_or(0, |d| 1 + (d.powerhouse_integrity_01 * 20.0) as u64) << 40;
        // Build progress in 5 % steps re-meshes the shell as it rises.
        let built = stage.map_or(0u64, |s| (s.progress.clamp(0.0, 1.0) * 20.0) as u64) << 24;
        let look = equipment.as_ref().and_then(|frame| frame.sites.iter().find(|row| row.site == e)).map_or(0, |row| studio_facade::looks_key(&row.pieces));
        key = mix64(
            key ^ dmg ^ ph ^ built ^ e.to_bits() ^ look ^ u64::from(still)
                ^ pin.map_or(0, |pin| u64::from(pin.package_revision).rotate_left(9))
                ^ (site.phase as u64) << 48
                ^ (planned.archetype as u64) << 56
                ^ (fp.tiles.len() as u64) << 32
                ^ fp.tiles.first().map_or(0, |t| (t.x as u32 as u64) ^ (t.y as u32 as u64) << 16)
                ^ additions.map_or(0, |added| added.instances.len() as u64).rotate_left(5)
                ^ station.map_or(0, |h| hall_key(*h)),
        );
    }
    if **previous == Some(key) {
        return;
    }
    **previous = Some(key);
    let mask_ref = mask.as_deref();
    let lit = night.as_ref().map(|n| n.lit_world_xy.as_slice()).unwrap_or(&[]);
    let dark = night.as_ref().map(|n| n.dark_world_xy.as_slice()).unwrap_or(&[]);
    let occupied_by_sites: HashSet<IVec2> = sites.iter().flat_map(|(_, _, _, fp, ..)| fp.tiles.iter().copied()).collect();
    let occupied_key = occupied_by_sites.iter().fold(0u64, |hash, tile| {
        hash.wrapping_add(mix64((tile.x as u32 as u64) ^ (tile.y as u32 as u64).rotate_left(21)))
    });
    // Night revision and raw night factor move more often than the mesh. Key the drawn dim,
    // glow, and this site's supply instead, so a static shell stays cached through those ticks.
    let shared = mix64(
        packages.as_ref().map_or(0, |p| p.revision)
            ^ field.ground_revision
            ^ mask.as_ref().map_or(0, |m| m.revision)
            ^ occupied_key
            ^ detail as u64
            ^ u64::from(still)
            ^ u64::from(gpu_instances),
    );
    let mut live = HashSet::new();
    let mut dirty = false;
    for (entity, planned, site, fp, dam, cols, damage, stage, pin, additions, station) in &sites {
        live.insert(entity);
        let progress = stage.map_or(0.0, |s| s.progress);
        let fr = col_fracs(dam, cols, damage, &fp.tiles);
        let built = stage.map_or(0u64, |s| (s.progress.clamp(0.0, 1.0) * 20.0) as u64);
        let look = equipment.as_ref().and_then(|frame| frame.sites.iter().find(|row| row.site == entity)).map_or(0, |row| studio_facade::looks_key(&row.pieces));
        let powerhouse = dam.filter(|d| d.powerhouse).map_or(0, |d| 1 + (d.powerhouse_integrity_01 * 20.0) as u64);
        let mut acc = Vec2::ZERO;
        for t in &fp.tiles {
            acc += Vec2::new(t.x as f32 + 0.5, t.y as f32 + 0.5);
        }
        let center = if fp.tiles.is_empty() {
            Vec2::ZERO
        } else {
            acc / fp.tiles.len() as f32
        };
        let supply = lights.supply(entity).unwrap_or_else(|| {
            // Sites outside the consumer lamp set retain the district fallback.
            if crate::render::point_near_any(dark, center, 1.6) {
                PowerLightState::Unpowered
            } else if lit.is_empty() || crate::render::point_near_any(lit, center, 2.5) {
                PowerLightState::Powered
            } else {
                PowerLightState::Dark
            }
        });
        // Presentation and construction look. Damage is keyed per section, not for the whole site.
        let look_key = mix64(
            shared
                ^ built
                ^ look
                ^ powerhouse
                ^ entity.to_bits()
                ^ pin.map_or(0, |pin| u64::from(pin.package_revision))
                ^ (site.phase as u64) << 8
                ^ (fp.tiles.len() as u64) << 16
                ^ fp.tiles.first().map_or(0, |t| (t.x as u32 as u64) ^ (t.y as u32 as u64) << 16)
                ^ additions.map_or(0, |added| added.instances.len() as u64).rotate_left(7)
                ^ supply as u64
                ^ station.map_or(0, |h| hall_key(*h)),
        );
        let looks = equipment
            .as_ref()
            .and_then(|frame| frame.sites.iter().find(|row| row.site == entity))
            .map(|row| row.pieces.as_slice())
            .unwrap_or(&[]);
        let mut cached = slots.remove(&entity).unwrap_or_default();
        cached.phase = site.phase;
        cached.light_center = center;
        refresh_damage_stamp(&mut cached, &fp.tiles, fr.as_deref());
        if cached.look != look_key {
            cached.look = look_key;
            // Section keys include the look, so every section redraws below. Keep the old ones:
            // their `mesh_rev` must keep rising or `apply_site_mesh` skips the new mesh.
            cached.extras = MeshBuf::default();
            // A hydro dam's powerhouse is part of the dam: drawn at its downstream toe once built.
            if let Some(dam) = dam.filter(|d| d.powerhouse) {
                let (frac, _, dim) = phase_look(site.phase, progress);
                if frac >= BUILD_FRAC_END && site.phase != SiteConstructionPhase::UnderConstruction {
                    let dam_top = site_vertical_extent(planned, site, progress, fp.tiles.iter(), field.as_ref()).map_or(0.0, |e| e.1);
                    push_dam_powerhouse(&mut cached.extras, &fp.tiles, dam, field.as_ref(), dim, dam_top);
                }
            }
            cached.extras_rev = cached.extras_rev.wrapping_add(1);
            cached.extras_fresh = true;
            dirty = true;
        }
        let mut live_chunks = HashSet::new();
        for tile in &fp.tiles {
            live_chunks.insert(site_chunk(*tile));
        }
        let before_chunks = cached.chunks.len();
        cached.chunks.retain(|chunk, _| live_chunks.contains(chunk));
        if cached.chunks.len() != before_chunks {
            dirty = true;
        }
        let mut dirty_chunks = Vec::new();
        for chunk in live_chunks {
            let key = mix64(look_key ^ cached.damage_keys.get(&chunk).copied().unwrap_or(0));
            if cached.chunks.get(&chunk).is_some_and(|seen| seen.key == key) {
                continue;
            }
            dirty_chunks.push((chunk, key));
        }
        if !dirty_chunks.is_empty() {
            let emits: Vec<(IVec2, studio_facade::SiteEmit)> = dirty_chunks
                .iter()
                .map(|(chunk, _)| (*chunk, chunk_emit(*chunk)))
                .collect();
            if let Some(drawn) = draw_facade_chunks(
                packages.as_deref(),
                pin.map(|pin| pin.package_revision),
                planned,
                site,
                progress,
                fp,
                field.as_ref(),
                mask_ref,
                &occupied_by_sites,
                fr.as_deref(),
                night_factor,
                supply,
                detail,
                Some((scenes.as_ref(), registry.as_ref())),
                looks,
                still,
                additions,
                &emits,
                gpu_instances,
            ) {
                for ((chunk, key), (_, buf, rows)) in dirty_chunks.iter().zip(drawn) {
                    let mesh_rev = cached.chunks.get(chunk).map_or(1, |seen| seen.mesh_rev.wrapping_add(1));
                    cached.chunks.insert(*chunk, CachedSiteChunk { key: *key, mesh_rev, fresh: true, mesh: buf, rows: rows.into() });
                }
            } else {
                for (chunk, key) in &dirty_chunks {
                    let mut site_buf = MeshBuf::default();
                    build_site(
                        packages.as_deref(),
                        pin.map(|pin| pin.package_revision),
                        &mut site_buf,
                        planned,
                        site,
                        progress,
                        fp,
                        field.as_ref(),
                        mask_ref,
                        &occupied_by_sites,
                        fr.as_deref(),
                        night_factor,
                        supply,
                        detail,
                        Some((scenes.as_ref(), registry.as_ref())),
                        looks,
                        still,
                        additions,
                        Some(chunk_emit(*chunk)),
                        None,
                        station.copied(),
                    );
                    let mesh_rev = cached.chunks.get(chunk).map_or(1, |seen| seen.mesh_rev.wrapping_add(1));
                    cached.chunks.insert(*chunk, CachedSiteChunk { key: *key, mesh_rev, fresh: true, mesh: site_buf, rows: Default::default() });
                }
            }
            dirty = true;
        }
        slots.insert(entity, cached);
    }
    let before = slots.len();
    slots.retain(|entity, _| live.contains(entity));
    if !dirty && slots.len() == before && !book.clear {
        return;
    }
    book.clear = false;
    book.live.clear();
    book.uploads.clear();
    let mut rebuilt = 0u32;
    let mut order: Vec<Entity> = slots.keys().copied().collect();
    order.sort_by_key(|entity| entity.to_bits());
    for entity in order {
        let Some(site) = slots.get_mut(&entity) else { continue };
        let mut chunks: Vec<IVec2> = site.chunks.keys().copied().collect();
        chunks.sort_by_key(|chunk| (chunk.y, chunk.x));
        for chunk in chunks {
            let Some(section) = site.chunks.get_mut(&chunk) else { continue };
            let (min, max) = section_bounds(&section.mesh, &section.rows);
            let (vertices, triangles, roof_triangles) = super::site_diag::mesh_triangle_counts(&section.mesh);
            book.live.push(SiteLiveChunk {
                site: entity,
                chunk,
                min,
                max,
                rows: section.rows.clone(),
                phase: site.phase,
                light_center: site.light_center,
                vertices,
                triangles,
                roof_triangles,
            });
            if section.fresh {
                // Publish each section mesh on its own. A dirty section does not rebuild its neighbours.
                measure.site_mesh_buf_clones_frame = measure.site_mesh_buf_clones_frame.saturating_add(1);
                book.uploads.push(SiteChunkUpload {
                    site: entity,
                    chunk,
                    mesh: section.mesh.clone(),
                    mesh_rev: section.mesh_rev,
                });
                section.fresh = false;
                rebuilt += 1;
            }
        }
        if !site.extras.is_empty() {
            let chunk = IVec2::splat(i32::MIN);
            let (min, max) = section_bounds(&site.extras, &[]);
            let (vertices, triangles, roof_triangles) = super::site_diag::mesh_triangle_counts(&site.extras);
            book.live.push(SiteLiveChunk {
                site: entity,
                chunk,
                min,
                max,
                rows: Default::default(),
                phase: site.phase,
                light_center: site.light_center,
                vertices,
                triangles,
                roof_triangles,
            });
            if site.extras_fresh {
                measure.site_mesh_buf_clones_frame = measure.site_mesh_buf_clones_frame.saturating_add(1);
                book.uploads.push(SiteChunkUpload {
                    site: entity,
                    chunk,
                    mesh: site.extras.clone(),
                    mesh_rev: site.extras_rev,
                });
                site.extras_fresh = false;
                rebuilt += 1;
            }
        }
    }
    measure.site_rebuild_chunks_frame = rebuilt;
    book.revision = book.revision.wrapping_add(1);
}

pub(crate) fn apply_site_mesh(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SiteMaterial>>,
    mut state: Local<SiteLayerState>,
    packages: Option<Res<StudioPackageBook>>,
    book: Res<PixelWorldSiteDrawBook>,
    mut measure: ResMut<PixelWorldMeasure>,
) {
    measure.site_mesh_uploads_frame = 0;
    if state.seen_revision == book.revision && !book.clear {
        return;
    }
    state.seen_revision = book.revision;
    let material = state.material.get_or_insert_with(|| materials.add(site_material())).clone();
    if let Some(mut site) = materials.get_mut(&material) {
        site.extension.slot_means = packages.as_ref().and_then(|book| book.slot_means.clone()).unwrap_or_default();
        let mat = &mut site.base;
        mat.base_color_texture = packages.as_ref().and_then(|book| book.atlas.clone());
        if let Some(book) = packages.as_ref() {
            book.finish_response.bind(mat);
        } else {
            super::studio_package::finish_response::FinishMaps::default().bind(mat);
        }
        mat.emissive_texture = packages.as_ref().and_then(|book| book.emission.clone());
        mat.emissive = if mat.emissive_texture.is_some() {
            LinearRgba::rgb(2.4, 1.55, 0.68)
        } else {
            LinearRgba::BLACK
        };
    }
    if book.clear {
        for slot in state.chunks.values() {
            commands.entity(slot.entity).try_insert(Visibility::Hidden);
        }
        return;
    }
    let live: HashSet<(Entity, IVec2)> = book.live.iter().map(|chunk| (chunk.site, chunk.chunk)).collect();
    state.chunks.retain(|key, slot| {
        if live.contains(key) {
            true
        } else {
            commands.entity(slot.entity).try_despawn();
            false
        }
    });
    let tangents = materials.get(&material).is_some_and(|m| m.base.normal_map_texture.is_some() || m.base.anisotropy_texture.is_some());
    for upload in &book.uploads {
        let key = (upload.site, upload.chunk);
        let mut mesh = upload.mesh.clone().into_mesh();
        if tangents {
            if let Err(error) = mesh.generate_tangents() {
                warn!("Site tangents unavailable: {error:?}");
                if let Some(mut site) = materials.get_mut(&material) {
                    let mat = &mut site.base;
                    mat.normal_map_texture = None;
                    mat.anisotropy_strength = 0.;
                    mat.anisotropy_texture = None;
                }
            }
        }
        if let Some(slot) = state.chunks.get_mut(&key) {
            if slot.mesh_rev == upload.mesh_rev {
                continue;
            }
            match slot.mesh.as_ref().filter(|h| meshes.contains(*h)) {
                Some(h) => {
                    let _ = meshes.insert(h, mesh);
                    measure.site_mesh_uploads_frame = measure.site_mesh_uploads_frame.saturating_add(1);
                }
                None => {
                    let h = meshes.add(mesh);
                    measure.site_mesh_uploads_frame = measure.site_mesh_uploads_frame.saturating_add(1);
                    commands.entity(slot.entity).try_insert((
                        Mesh3d(h.clone()),
                        MeshMaterial3d(material.clone()),
                        PixelWorldSiteLayer,
                        PixelWorldSiteChunk { site: upload.site, chunk: upload.chunk },
                        SiteChunkLight { dim: 1.0, glow: 0.0 },
                        layer(),
                        Pickable::IGNORE,
                    ));
                    slot.mesh = Some(h);
                }
            }
            slot.mesh_rev = upload.mesh_rev;
        } else if !upload.mesh.is_empty() {
            measure.site_mesh_uploads_frame = measure.site_mesh_uploads_frame.saturating_add(1);
            let h = meshes.add(mesh);
            let entity = commands
                .spawn((
                    PixelWorldSiteLayer,
                    PixelWorldSiteChunk { site: upload.site, chunk: upload.chunk },
                    SiteChunkLight { dim: 1.0, glow: 0.0 },
                    Mesh3d(h.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    MeshTag::new(super::site_submit::site_light_tag(0, 1.0, 0.0)),
                    layer(),
                    Pickable::IGNORE,
                ))
                .id();
            state.chunks.insert(key, SiteChunkDraw { entity, mesh: Some(h), mesh_rev: upload.mesh_rev });
        }
    }
}

/// Mesh visibility depends on camera pose. GPU instance rows depend on the draw book.
#[derive(Default)]
pub(crate) struct SiteSubmitCache {
    ready: bool,
    book_revision: u64,
    eye: Vec3,
    rotation: Quat,
    focus: Vec2,
    px_per_tile: f32,
    night_factor: f32,
    night_revision: u64,
    lights_revision: u64,
    chunk_count: usize,
    projection: [f32; 3],
    occlude: bool,
    submitted: u32,
    culled_chunks: u32,
    occluded: u32,
    instance_triangles: u32,
    indices: HashMap<(Entity, IVec2), usize>,
}

/// The explicit occlusion experiment is the only CPU filter for resident candidates.
fn resident_site_rows(
    sections: &[SiteLiveChunk],
    occlusion_eye: Option<Vec3>,
) -> (Vec<GpuSiteInstance>, u32, u32) {
    let volumes = occlusion_eye.map(|_| {
        sections.iter().map(|s| (s.site, s.chunk, s.min, s.max)).collect::<Vec<_>>()
    });
    let mut rows = Vec::with_capacity(sections.iter().map(|s| s.rows.len()).sum());
    let mut occluded = 0;
    let mut triangles = 0u32;
    for (index, section) in sections.iter().enumerate() {
        for mut row in section.rows.iter().copied() {
            if let (Some(eye), Some(volumes)) = (occlusion_eye, &volumes) {
                let (min, max) = instance_bounds(&row);
                if super::site_diag::instance_occluded(
                    eye, (min + max) * 0.5, section.site, section.chunk, volumes,
                ) {
                    occluded += 1;
                    continue;
                }
            }
            row.extent[3] = index as f32;
            triangles = triangles.saturating_add(super::site_diag::instance_triangles(&row));
            rows.push(row);
        }
    }
    (rows, occluded, triangles)
}

/// Mesh sections and GPU instances consume the same indexed light state.
pub(crate) fn submit_site_visibility(
    cam: Res<PixelWorldCameraFrame>,
    book: Res<PixelWorldSiteDrawBook>,
    lights: Res<BuildingPowerLights>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    mut chunks: Query<(&PixelWorldSiteChunk, &mut Visibility, &mut SiteChunkLight)>,
    mut site_gpu: ResMut<super::site_gpu::PixelWorldSiteGpuFrame>,
    mut measure: ResMut<PixelWorldMeasure>,
    mut cache: Local<SiteSubmitCache>,
) {
    measure.site_row_copies_frame = 0;
    measure.site_gpu_uploads_frame = 0;
    measure.site_visibility_rebuilds_frame = 0;
    measure.site_visibility_skips_frame = 0;
    let draw_off = super::site_diag::site_draw_disabled();
    let occlude = super::site_diag::site_occlusion_cull();
    let night_factor = night.as_ref().map_or(0.0, |n| n.night_factor);
    let night_revision = night.as_ref().map_or(0, |n| n.revision);
    let chunk_count = chunks.iter().count();
    measure.site_camera_move_m = if cache.ready { cache.eye.distance(cam.eye) } else { 0.0 };
    let pose_same = super::site_diag::visibility_pose_unchanged(
        cam.eye,
        cam.rotation,
        cam.focus,
        cam.px_per_tile,
        cache.eye,
        cache.rotation,
        cache.focus,
        cache.px_per_tile,
    );
    let projection = [cam.tan_half_fov, cam.aspect, cam.focus_height];
    let book_changed = !cache.ready || cache.book_revision != book.revision;
    let visibility_changed = book_changed || !pose_same
        || cache.projection != projection || cache.chunk_count != chunk_count;
    let masks_changed = book_changed || cache.night_revision != night_revision
        || cache.lights_revision != lights.revision;
    let daylight_changed = !cache.ready || cache.night_factor != night_factor;
    let block = if !cache.ready {
        "cold"
    } else if draw_off {
        "draw_off"
    } else if cache.book_revision != book.revision {
        "book"
    } else if !pose_same || cache.projection != projection {
        "pose"
    } else if cache.chunk_count != chunk_count {
        "chunks"
    } else if cache.night_factor != night_factor || cache.night_revision != night_revision {
        "night"
    } else if cache.lights_revision != lights.revision {
        "lights"
    } else {
        ""
    };
    measure.site_visibility_block = block;
    if draw_off {
        for (_, mut visibility, _) in &mut chunks {
            *visibility = Visibility::Hidden;
        }
        measure.site_chunks_submitted = 0;
        measure.site_chunks_culled = chunk_count as u32;
        measure.site_instances_submitted = 0;
        measure.site_instances_culled = 0;
        measure.site_instances_occluded = 0;
        measure.site_instance_triangles = 0;
        if site_gpu.active || !site_gpu.lights.is_empty() {
            measure.site_gpu_uploads_frame = u32::from(site_gpu.publish_rows(Vec::new()));
            site_gpu.publish_lights(Vec::new());
        }
        cache.ready = false;
        return;
    }
    if book_changed {
        cache.indices.clear();
        cache.indices.extend(book.live.iter().enumerate().map(|(i, s)| ((s.site, s.chunk), i)));
    }
    if book_changed || cache.occlude != occlude || (occlude && !pose_same) {
        let (rows, occluded, triangles) = resident_site_rows(&book.live, occlude.then_some(cam.eye));
        measure.site_row_copies_frame = rows.len() as u32;
        measure.site_gpu_uploads_frame = u32::from(site_gpu.publish_rows(rows));
        cache.occluded = occluded;
        cache.instance_triangles = triangles;
        cache.occlude = occlude;
    }
    if daylight_changed {
        let daylight = [
            crate::render::site_night_dim(night_factor, false),
            crate::render::window_glow_alpha(night_factor, true, SiteConstructionPhase::Operational),
            0.0,
            0.0,
        ];
        if site_gpu.daylight != daylight {
            site_gpu.daylight = daylight;
        }
        cache.night_factor = night_factor;
    }
    if masks_changed {
        let lit = night.as_ref().map(|n| n.lit_world_xy.as_slice()).unwrap_or(&[]);
        let dark = night.as_ref().map(|n| n.dark_world_xy.as_slice()).unwrap_or(&[]);
        // Draw-book sections of a site are consecutive and share phase and centre.
        let mut last_site = None;
        let mut entry = [0.0; 4];
        let mut table = Vec::with_capacity(book.live.len());
        for section in &book.live {
            if last_site != Some(section.site) {
                let supply = lights.supply(section.site).unwrap_or_else(|| {
                    let center = section.light_center;
                    if crate::render::point_near_any(dark, center, 1.6) {
                        PowerLightState::Unpowered
                    } else if lit.is_empty() || crate::render::point_near_any(lit, center, 2.5) {
                        PowerLightState::Powered
                    } else {
                        PowerLightState::Dark
                    }
                });
                let powered = supply.window_output() > 0.0;
                let eligible = crate::render::window_glow_alpha(1.0, powered, section.phase) > 0.0;
                entry[0] = if powered { 1.0 } else { 0.0 };
                entry[1] = if eligible { 1.0 } else { 0.0 };
                last_site = Some(section.site);
            }
            table.push(entry);
        }
        site_gpu.publish_lights(table);
        cache.night_revision = night_revision;
        cache.lights_revision = lights.revision;
    }
    if masks_changed || daylight_changed || visibility_changed {
        let frustum = camera_frustum(&cam);
        let mut submitted = 0;
        for (marker, mut visibility, mut light) in &mut chunks {
            let Some(&i) = cache.indices.get(&(marker.site, marker.chunk)) else {
                *visibility = Visibility::Hidden;
                continue;
            };
            let [powered, eligible, ..] = site_gpu.lights[i];
            let dim = if powered > 0.0 { 1.0 } else { site_gpu.daylight[0] };
            let glow = eligible * site_gpu.daylight[1];
            if light.dim != dim || light.glow != glow {
                light.dim = dim;
                light.glow = glow;
            }
            if visibility_changed {
                let section = &book.live[i];
                let visible = frustum.is_none_or(|f| aabb_visible(f, section.min, section.max, 0.25))
                    && (section.max != section.min || !section.rows.is_empty());
                *visibility = if visible { Visibility::Inherited } else { Visibility::Hidden };
                submitted += u32::from(visible);
            }
        }
        if visibility_changed {
            cache.submitted = submitted;
            cache.culled_chunks = chunk_count as u32 - submitted;
            cache.eye = cam.eye;
            cache.rotation = cam.rotation;
            cache.focus = cam.focus;
            cache.px_per_tile = cam.px_per_tile;
            cache.projection = projection;
            cache.chunk_count = chunk_count;
            cache.book_revision = book.revision;
            cache.ready = true;
        }
    }
    measure.site_visibility_skips_frame = u32::from(!visibility_changed);
    measure.site_visibility_rebuilds_frame = u32::from(visibility_changed);
    measure.site_chunks_submitted = cache.submitted;
    measure.site_chunks_culled = cache.culled_chunks;
    // Input candidates, not indirect draw counts. No GPU readback on the hot path.
    measure.site_instances_submitted = site_gpu.rows.len() as u32;
    measure.site_instances_culled = cache.occluded;
    measure.site_instances_occluded = cache.occluded;
    measure.site_instance_triangles = cache.instance_triangles;
}

// ---------------------------------------------------------------------------------------------
// Build ghost (footprint tiles + massing columns)
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldGhostLayer;

#[derive(Default)]
pub(crate) struct GhostLayerState {
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

fn ghost_rgb(kind: FootprintTileColorKind) -> [f32; 3] {
    match kind {
        FootprintTileColorKind::Valid => [0.30, 0.92, 0.45],
        FootprintTileColorKind::Risky => [0.98, 0.80, 0.22],
        FootprintTileColorKind::Invalid => [0.98, 0.26, 0.20],
    }
}

/// Ghost tiles cap (a drag can request thousands; the slab reads the same past this).
const GHOST_TILE_CAP: usize = 6000;

/// Paints ghost footprint + massing from [`ConstructionVisualRequests`] (**RO**).
/// RND-09: prefer `massing_instances` when the sole writer packed a batch (≥ threshold).
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_ghost(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    requests: Option<Res<ConstructionVisualRequests>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<GhostLayerState>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        return;
    }
    let Some(requests) = requests else {
        return;
    };
    if !requests.is_changed() && state.entity.is_some() {
        return;
    }
    let mut buf = MeshBuf::default();
    let lock: std::collections::HashSet<IVec2> = requests.footprint_lock_tiles.iter().copied().collect();
    let massing: std::collections::HashSet<IVec2> = if !requests.massing_instances.is_empty() {
        requests.massing_instances.iter().map(|c| c.tile).collect()
    } else {
        requests.massing_columns.iter().map(|c| c.tile).collect()
    };
    for t in requests.footprint_tiles.iter().take(GHOST_TILE_CAP) {
        if massing.contains(&t.tile) {
            continue;
        }
        let Some(s) = field.surface_at_cell(t.tile.x, t.tile.y) else {
            continue;
        };
        let rgb = match t.fill_override {
            Some(c) => [f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0],
            None => ghost_rgb(t.color_kind),
        };
        let a = (0.25 + 0.45 * t.weight).min(0.75);
        let lift = if lock.contains(&t.tile) { 0.5 } else { 0.3 };
        let (x0, y0) = (t.tile.x as f32 + 0.04, t.tile.y as f32 + 0.04);
        column(&mut buf, x0, y0, x0 + 0.92, y0 + 0.92, s + 0.02, s + lift, shade(rgb, 1.1, a), shade(rgb, 0.9, a));
    }
    // RND-09 batch path: one mesh, many instance rows (gea4v2 11.3.8.2).
    if !requests.massing_instances.is_empty() {
        for c in requests.massing_instances.iter().take(GHOST_TILE_CAP) {
            let Some(s) = field.surface_at_cell(c.tile.x, c.tile.y) else {
                continue;
            };
            let rgb = ghost_rgb(c.color_kind);
            let a = (0.3 + 0.4 * c.weight).min(0.7);
            let (x0, y0) = (c.tile.x as f32 + 0.03, c.tile.y as f32 + 0.03);
            column(
                &mut buf,
                x0,
                y0,
                x0 + 0.94,
                y0 + 0.94,
                s + 0.02,
                s + f32::from(c.floors.max(1)) * 0.9,
                shade(rgb, 1.1, a),
                shade(rgb, 0.85, a),
            );
        }
    } else {
        for c in requests.massing_columns.iter().take(GHOST_TILE_CAP) {
            let Some(s) = field.surface_at_cell(c.tile.x, c.tile.y) else {
                continue;
            };
            let rgb = ghost_rgb(c.color_kind);
            let a = (0.3 + 0.4 * c.weight).min(0.7);
            let (x0, y0) = (c.tile.x as f32 + 0.03, c.tile.y as f32 + 0.03);
            column(
                &mut buf,
                x0,
                y0,
                x0 + 0.94,
                y0 + 0.94,
                s + 0.02,
                s + f32::from(c.floors.max(1)) * 0.9,
                shade(rgb, 1.1, a),
                shade(rgb, 0.85, a),
            );
        }
    }
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })
        })
        .clone();
    // Empty builds never reach `Assets<Mesh>` (zero-vertex meshes trip the render slab allocator):
    // keep the last asset and hide the layer instead.
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty()
        && crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((PixelWorldGhostLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Fronts
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldFrontLayer;

#[derive(Default)]
pub(crate) struct FrontLayerState {
    /// District wash: its own draped mesh, so front pulses never re-drape it.
    wash_key: Option<u64>,
    wash_mesh: Option<Handle<Mesh>>,
    wash_entity: Option<Entity>,
    /// Territory tint, lit like the ground it lies on.
    territory_mesh: Option<Handle<Mesh>>,
    territory_entity: Option<Entity>,
    wash_material: Option<Handle<StandardMaterial>>,
    key: Option<u64>,
    /// `field.revision` the overlay last draped on, and when (`Time::elapsed_secs`).
    drape_rev: u64,
    drape_at: f32,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

/// Widest span (tiles) of a draped piece: [`drape`] cuts overlays on the 1-tile grid.
const DRAPE_MAX_EDGE: f32 = 1.0;
/// Building outer walls sit this far (tiles, ~16 cm) outside the footprint edge.
const SITE_WALL_OUTSET: f32 = 0.01;
/// Overlay lift above the surface (world units); the 2D layer's z order adds a little more.
const DRAPE_LIFT: f32 = 0.35;
/// Slowest re-drape of the front overlay for water motion alone (seconds).
const FRONT_WATER_REDRAPE_S: f32 = 2.0;
/// Roads / rails sit just over the ground. Must clear a film the GPU draws but the CPU field
/// calls dry (depth under `WET_DEPTH_M`): `0.3 m · upm + sheet LIFT` ≈ 0.06 — see
/// `path_lift_clears_a_dry_film` (0.06 z-fought every film over a road).
pub(super) const PATH_LIFT: f32 = 0.08;
/// Road / ford clearance over the drawn water sheet bound ([`WaterSheetBound::over`]).
const ROAD_OVER_SHEET: f32 = 0.06;
/// Water drift (display units) under a drawn road that rebuilds the path mesh. Smaller than
/// [`ROAD_OVER_SHEET`], so rising water never reaches a road before its rebuild.
const ROAD_SHEET_REBUILD_DRIFT: f32 = 0.04;

/// Height of the road surface at `p` (display units): the draped ground, and where the GPU water
/// sheet can draw over `p`, clear of its highest possible surface — a ford reads at the surface,
/// never under it. Ribbons, deck ends and trucks all stand on this one height.
#[must_use]
pub(crate) fn road_height_at(field: &PixelWorldTerrainField, p: Vec2) -> f32 {
    RoadHeights::new(field, false).at(p)
}

/// [`road_height_at`] for many points: the water clearance of each cell is worked out once and
/// shared by every vertex in it (a rebuild drapes tens of thousands of vertices over a few
/// thousand cells), and with `track` set it records every water cell it read, once, so the path
/// layer can rebuild when exactly those cells move.
pub(crate) struct RoadHeights<'a> {
    field: &'a PixelWorldTerrainField,
    visible: i32,
    reach: i32,
    over: f32,
    /// Per cell: water clearance height, `NEG_INFINITY` where no sheet can draw.
    clear: bevy::platform::collections::HashMap<(i32, i32), f32>,
    seen: Vec<bool>,
    probed: Vec<u32>,
    track: bool,
}

impl<'a> RoadHeights<'a> {
    pub(crate) fn new(field: &'a PixelWorldTerrainField, track: bool) -> Self {
        let bound = WaterSheetBound::of(field);
        // Padded by a drape edge: a draped triangle interpolates between vertices at most that
        // far apart, so every vertex already clears the sheet of every point inside its triangles.
        let pad = DRAPE_MAX_EDGE.ceil() as i32;
        Self {
            field,
            visible: bound.visible + pad,
            reach: bound.reach + pad,
            over: bound.over,
            clear: Default::default(),
            seen: if track { vec![false; field.water.len()] } else { Vec::new() },
            probed: Vec::new(),
            track,
        }
    }

    pub(crate) fn at(&mut self, p: Vec2) -> f32 {
        let ground = self.field.surface_max_around(p) + PATH_LIFT;
        if self.field.water.len() != self.field.ground.len() {
            return ground;
        }
        let cell = (p.x.floor() as i32, p.y.floor() as i32);
        // Under real water (a flooded road, a river ford) the road stays on its bed and the sheet
        // covers it: lifting it onto the surface drew every flooded road as a bridge. Only a
        // shoreline film is cleared, so the road does not flicker through the sheet's edge.
        if let Some(i) = self.field.index(cell.0, cell.1) {
            let depth = self.field.water[i] - self.field.ground[i];
            if depth.is_finite() && depth > ROAD_SUBMERGED_M * self.field.units_per_metre {
                return ground;
            }
        }
        let clear = match self.clear.get(&cell) {
            Some(c) => *c,
            None => {
                let c = self.cell_clearance(cell);
                self.clear.insert(cell, c);
                c
            }
        };
        ground.max(clear)
    }

    fn cell_clearance(&mut self, (fx, fy): (i32, i32)) -> f32 {
        let f = self.field;
        let mut drawn = false;
        for y in fy - self.visible..=fy + self.visible {
            for x in fx - self.visible..=fx + self.visible {
                if let Some(i) = f.index(x, y) {
                    drawn |= f.water[i].is_finite();
                }
            }
        }
        if !drawn {
            self.note_window(fx, fy, self.visible);
            return f32::NEG_INFINITY;
        }
        let mut top = f32::NEG_INFINITY;
        for y in fy - self.reach..=fy + self.reach {
            for x in fx - self.reach..=fx + self.reach {
                if let Some(i) = f.index(x, y) {
                    top = top.max(f.water[i]);
                }
            }
        }
        self.note_window(fx, fy, self.reach);
        top + self.over + ROAD_OVER_SHEET
    }

    fn note_window(&mut self, fx: i32, fy: i32, r: i32) {
        if !self.track {
            return;
        }
        for y in fy - r..=fy + r {
            for x in fx - r..=fx + r {
                if let Some(i) = self.field.index(x, y) {
                    if !self.seen[i] {
                        self.seen[i] = true;
                        self.probed.push(i as u32);
                    }
                }
            }
        }
    }

    /// Water cells read so far (each once).
    pub(crate) fn into_probed(self) -> Vec<u32> {
        self.probed
    }
}
/// Water (m) over a road's own tile past which the road is drawn under the flood, not on it.
pub(crate) const ROAD_SUBMERGED_M: f32 = 1.0;

/// Provisional deck above CPU water surface (display units, 1 unit = 16 m). Water shader also
/// lifts dry shoreline verts to the wet surface (`water_field_3d.wesl`) — keep decks clear so
/// camera orbits do not z-fight the sheet through the deck.
pub(super) const BRIDGE_WATER_CLEARANCE: f32 = 1.0;
/// Length (tiles) of the ramp that lifts a bridge deck from the road on the bank to its span.
const BRIDGE_RAMP_TILES: f32 = 4.0;

/// Height of a drawn bridge deck. One shape for the whole bridge: up from the road height `ha` to
/// the span `top` by `t0`, level to `t1`, then down (or up) to the road height `hb`, so road and
/// deck meet without a step. A road piece holds its window `u0..u1` of that shape, so the deck runs
/// on evenly over several pieces; a piece drawn against the bridge's direction has `u0 > u1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckProfile {
    pub ha: f32,
    pub top: f32,
    pub hb: f32,
    pub t0: f32,
    pub t1: f32,
    pub u0: f32,
    pub u1: f32,
}

impl DeckProfile {
    /// Height at `t` (0..1) along this piece.
    #[must_use]
    pub fn height(&self, t: f32) -> f32 {
        let u = (self.u0 + (self.u1 - self.u0) * t.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        if u < self.t0 {
            self.ha + (self.top - self.ha) * (u / self.t0)
        } else if u > self.t1 {
            self.top + (self.hb - self.top) * ((u - self.t1) / (1.0 - self.t1))
        } else {
            self.top
        }
    }

    /// Slope break points (`t` along this piece, ascending): planar between consecutive knots.
    #[must_use]
    pub fn knots(&self) -> [f32; 4] {
        let d = self.u1 - self.u0;
        let at = |u: f32| if d.abs() < 1e-6 { 0.0 } else { ((u - self.u0) / d).clamp(0.0, 1.0) };
        let (x, y) = (at(self.t0), at(self.t1));
        [0.0, x.min(y), x.max(y), 1.0]
    }

    /// The same bridge seen from a piece that holds `u0..u1` of it.
    fn window(self, u0: f32, u1: f32) -> Self {
        Self { u0, u1, ..self }
    }
}

/// The deck part of a road stretch that crosses water: its own ends (on the stretch line) and
/// height profile. The stretch outside `a..b` stays a draped ribbon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckSpan {
    pub a: Vec2,
    pub b: Vec2,
    pub profile: DeckProfile,
}

/// Wet part of the straight stretch `a → b`: `(t of first wet sample, t of last wet sample,
/// highest water surface)`, or `None` for a dry stretch. Sampled every half tile.
fn wet_range(field: &PixelWorldTerrainField, a: Vec2, b: Vec2) -> Option<(f32, f32, f32)> {
    let steps = ((b - a).length() * 2.0).ceil().max(2.0) as usize;
    let mut out: Option<(f32, f32, f32)> = None;
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let p = a + (b - a) * t;
        if let Some(i) = field.index(p.x.floor() as i32, p.y.floor() as i32) {
            let w = field.water[i];
            if w.is_finite() {
                out = Some(out.map_or((t, t, w), |(t0, _, top)| (t0, t, top.max(w))));
            }
        }
    }
    out
}

/// Deck span for a stretch `a → b` whose water crossing (bank to bank) is `bank0..bank1` (`t`
/// along the stretch), with span height at least `top`. The deck starts a ramp's length before
/// the near bank (never before `a`) on the draped road height there, and ramps up to the span.
fn deck_span(field: &PixelWorldTerrainField, a: Vec2, b: Vec2, bank0: f32, bank1: f32, top: f32) -> DeckSpan {
    let d = b - a;
    let len = d.length().max(1e-3);
    let ramp = BRIDGE_RAMP_TILES / len;
    let (s0, s1) = ((bank0 - ramp).max(0.0), (bank1 + ramp).min(1.0));
    let (da, db) = (a + d * s0, a + d * s1);
    // Ends on the road height (the ribbon drapes the same function), so road meets deck.
    let mut heights = RoadHeights::new(field, false);
    let mut road = |p: Vec2| heights.at(p);
    let ha = road(da);
    let hb = road(db);
    // Never below the ground or drawn water it passes over (a bank that rises before the water).
    let steps = ((s1 - s0) * len * 2.0).ceil().max(2.0) as usize;
    let ground_max = (0..=steps)
        .map(|k| road(da + (db - da) * (k as f32 / steps as f32)))
        .fold(f32::NEG_INFINITY, f32::max);
    let top = top.max(ground_max).max(ha).max(hb);
    let span = (s1 - s0).max(1e-3);
    let r = (BRIDGE_RAMP_TILES / (span * len)).min(0.45);
    let mut t0 = ((bank0 - s0) / span).max(r).clamp(0.0, 1.0);
    let mut t1 = ((bank1 - s0) / span).min(1.0 - r).clamp(0.0, 1.0);
    if t0 > t1 {
        let m = (t0 + t1) * 0.5;
        (t0, t1) = (m, m);
    }
    DeckSpan { a: da, b: db, profile: DeckProfile { ha, top, hb, t0: t0.max(1e-3), t1: t1.min(1.0 - 1e-3), u0: 0.0, u1: 1.0 } }
}

/// Deck of a straight stretch `a → b` that crosses a water cell; `None` for a dry path. The deck
/// clears the water and meets the draped road at both ends.
#[must_use]
pub(crate) fn bridge_deck_span(field: &PixelWorldTerrainField, a: Vec2, b: Vec2) -> Option<DeckSpan> {
    let (w0, w1, water_top) = wet_range(field, a, b)?;
    let half = 0.5 / (b - a).length().max(1e-3);
    Some(deck_span(field, a, b, (w0 - half).max(0.0), (w1 + half).min(1.0), water_top + BRIDGE_WATER_CLEARANCE))
}

/// Straight bridge deck (top + two side faces) from `a` to `b` at heights `ha` → `hb`.
fn push_bridge_deck(buf: &mut MeshBuf, a: Vec2, b: Vec2, n: Vec2, ha: f32, hb: f32, col: [f32; 4]) {
    let t = 0.25; // deck thickness (display units)
    let (a0, a1, b0, b1) = (a - n, a + n, b - n, b + n);
    let top = [p3(a0.x, a0.y, ha), p3(a1.x, a1.y, ha), p3(b1.x, b1.y, hb), p3(b0.x, b0.y, hb)];
    buf.quad(top, Vec3::Y, [Vec2::ZERO; 4], col);
    let side = shade([col[0], col[1], col[2]], 0.7, 1.0);
    for (u, v) in [(a0, b0), (a1, b1)] {
        let (hu, hv) = (ha, hb);
        buf.quad([p3(u.x, u.y, hu - t), p3(v.x, v.y, hv - t), p3(v.x, v.y, hv), p3(u.x, u.y, hu)], Vec3::Y, [Vec2::ZERO; 4], side);
    }
}

/// Deck along `a → b` between `t_from..t_to` following `prof`, split at its slope breaks.
#[allow(clippy::too_many_arguments)]
fn push_deck_range(buf: &mut MeshBuf, a: Vec2, b: Vec2, n: Vec2, prof: &DeckProfile, t_from: f32, t_to: f32, col: [f32; 4]) {
    let mut cuts = vec![t_from];
    cuts.extend(prof.knots().into_iter().filter(|k| *k > t_from + 1e-4 && *k < t_to - 1e-4));
    cuts.push(t_to);
    let d = b - a;
    for w in cuts.windows(2) {
        if w[1] - w[0] > 1e-4 {
            push_bridge_deck(buf, a + d * w[0], a + d * w[1], n, prof.height(w[0]), prof.height(w[1]), col);
        }
    }
}

/// `from..to` cut where the deck's slope breaks; sloped parts are cut again every `step`, so level
/// boxes (beams, railings) follow a ramp.
fn deck_parts(prof: &DeckProfile, from: f32, to: f32, step: f32) -> Vec<(f32, f32)> {
    let mut cuts = vec![from];
    cuts.extend(prof.knots().into_iter().filter(|k| *k > from + 1e-4 && *k < to - 1e-4));
    cuts.push(to);
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let level = (prof.height(w[0]) - prof.height(w[1])).abs() < 1e-3;
        let n = if level { 1 } else { ((w[1] - w[0]) / step.max(1e-3)).ceil().max(1.0) as usize };
        let at = |k: usize| w[0] + (w[1] - w[0]) * (k as f32 / n as f32);
        out.extend((0..n).map(|k| (at(k), at(k + 1))));
    }
    out
}

/// Axis box from `lo` to `hi` (display units, world axes) in one colour.
fn push_box(buf: &mut MeshBuf, centre: Vec2, half: Vec2, along: Vec2, lo: f32, hi: f32, col: [f32; 4]) {
    let side = Vec2::new(-along.y, along.x);
    let c = [
        centre - along * half.x - side * half.y,
        centre + along * half.x - side * half.y,
        centre + along * half.x + side * half.y,
        centre - along * half.x + side * half.y,
    ];
    buf.quad([p3(c[0].x, c[0].y, hi), p3(c[1].x, c[1].y, hi), p3(c[2].x, c[2].y, hi), p3(c[3].x, c[3].y, hi)], Vec3::Y, [Vec2::ZERO; 4], col);
    let dark = shade([col[0], col[1], col[2]], 0.72, 1.0);
    for k in 0..4 {
        let (u, v) = (c[k], c[(k + 1) % 4]);
        let nrm = Vec2::new(v.y - u.y, u.x - v.x).normalize_or_zero();
        buf.quad([p3(u.x, u.y, lo), p3(v.x, v.y, lo), p3(v.x, v.y, hi), p3(u.x, u.y, hi)], Vec3::new(nrm.x, 0.0, -nrm.y), [Vec2::ZERO; 4], dark);
    }
}

/// Placeholder bridge model by structure type, drawn section by section (pier to pier). `a → b` is
/// the part of the bridge on one road piece; sections are cut at its ends:
/// - deck colour and side structure by type (timber planks, steel girder, concrete beam, Bailey /
///   truss side panels, stone arch, earth culvert embankment, pontoon deck on floats);
/// - piers at the section joints down to the riverbed (none for a single span, floats for a
///   pontoon, a solid embankment for a culvert);
/// - a damaged section is scorched at its impact points and loses railing; a fallen section is
///   gone (its broken ends hang down, debris in the water).
#[allow(clippy::too_many_arguments)]
fn push_bridge_model(
    buf: &mut MeshBuf,
    field: &PixelWorldTerrainField,
    a: Vec2,
    b: Vec2,
    n: Vec2,
    prof: &DeckProfile,
    rec: Option<&crate::construction::bridges::BridgeRecord>,
) {
    use crate::infrastructure::bridge_types::BridgeType as T;
    let Some(rec) = rec else {
        // Not registered yet (first frames after build): plain deck.
        push_deck_range(buf, a, b, n, prof, 0.0, 1.0, [0.62, 0.62, 0.60, 1.0]);
        return;
    };
    // Sections run from the bridge's `a` to its `b`; a road laid the other way is drawn turned round.
    let turned = prof.window(prof.u1, prof.u0);
    let (a, b, prof) = if prof.u0 > prof.u1 { (b, a, &turned) } else { (a, b, prof) };
    let (ha, hb) = (prof.height(0.0), prof.height(1.0));
    let kind = rec.bridge_type;
    let (deck_col, side_col): ([f32; 4], [f32; 4]) = match kind {
        T::Culvert => ([0.40, 0.38, 0.34, 1.0], [0.46, 0.38, 0.26, 1.0]),
        T::TimberBeam | T::TimberTrestle => ([0.50, 0.36, 0.22, 1.0], [0.40, 0.28, 0.17, 1.0]),
        T::Pontoon => ([0.34, 0.36, 0.33, 1.0], [0.22, 0.27, 0.24, 1.0]),
        T::Bailey => ([0.38, 0.40, 0.36, 1.0], [0.30, 0.38, 0.30, 1.0]),
        T::SteelGirder => ([0.44, 0.45, 0.46, 1.0], [0.30, 0.34, 0.38, 1.0]),
        T::PrestressedConcrete => ([0.66, 0.66, 0.63, 1.0], [0.58, 0.58, 0.55, 1.0]),
        T::SteelTruss => ([0.42, 0.42, 0.42, 1.0], [0.42, 0.20, 0.16, 1.0]),
        T::StoneArch => ([0.62, 0.57, 0.48, 1.0], [0.55, 0.50, 0.42, 1.0]),
    };
    let d = b - a;
    let len = d.length().max(1e-3);
    let along = d / len;
    let side_dir = n.normalize_or_zero();
    let width = n.length().max(0.12);
    let upm = field.units_per_metre.max(1e-3);
    let water_at = |p: Vec2| field.index(p.x.floor() as i32, p.y.floor() as i32).map(|i| field.water[i]).filter(|w| w.is_finite());
    let bed_at = |p: Vec2| field.index(p.x.floor() as i32, p.y.floor() as i32).map_or(ha.min(hb) - 2.0, |i| field.ground[i]);
    // Where the bridge's own span lies, as shares of this piece: outside 0..1 when it runs on over
    // the next piece.
    let to_t = |p: Vec2| (p - a).dot(d) / (len * len);
    let (bt0, bt1) = (to_t(rec.a), to_t(rec.b));
    // Approach ramps (road on the bank up to the bridge's span ends) are plain deck.
    if bt0 > 1e-3 {
        push_deck_range(buf, a, b, n, prof, 0.0, bt0.min(1.0), deck_col);
    }
    if bt1 < 1.0 - 1e-3 {
        push_deck_range(buf, a, b, n, prof, bt1.max(0.0), 1.0, deck_col);
    }
    // An end span that fell leaves its abutment standing: a solid block under the ramp's end
    // down to the ground, so the ramp ends on something instead of in the air.
    for (end_t, sec, back) in [(bt0, rec.sections.first(), -1.0_f32), (bt1, rec.sections.last(), 1.0)] {
        if (-1e-3..=1.0 + 1e-3).contains(&end_t) && sec.is_some_and(|s| s.fallen) {
            // On the bank side of the span end, not out over the river.
            let p = a + d * end_t + along * (0.35 * back);
            let top = prof.height(end_t);
            push_box(buf, p, Vec2::new(0.35, width), along, bed_at(p).min(top - 0.1), top - 0.02, side_col);
        }
    }
    let sec_t = |s: f32| bt0 + (bt1 - bt0) * s;
    let thick = match kind {
        T::SteelGirder | T::PrestressedConcrete => 1.6 * upm,
        T::StoneArch => 2.0 * upm,
        _ => 0.6 * upm,
    }
    .clamp(0.2, 1.2);
    for (k, sec) in rec.sections.iter().enumerate() {
        let (t0, t1) = (sec_t(sec.t0), sec_t(sec.t1));
        let (p0, p1) = (a + d * t0, a + d * t1);
        // The part of this section on this road piece.
        let (c0, c1) = (t0.max(0.0), t1.min(1.0));
        if c1 - c0 < 1e-4 {
            continue;
        }
        let (starts_here, ends_here) = (t0 > -1e-4, t1 < 1.0 + 1e-4);
        let (h0, h1) = (prof.height(t0), prof.height(t1));
        if sec.fallen {
            // Broken ends hang from the neighbours; wreckage in the water.
            let hang = 1.2;
            let stub = 0.15;
            if starts_here && k > 0 && !rec.sections[k - 1].fallen {
                push_bridge_deck(buf, p0, p0 + (p1 - p0) * stub, n, h0, h0 - hang, side_col);
            }
            if ends_here && k + 1 < rec.sections.len() && !rec.sections[k + 1].fallen {
                push_bridge_deck(buf, p1 - (p1 - p0) * stub, p1, n, h1 - hang, h1, side_col);
            }
            // The span lies broken on the riverbed: two slab pieces a few deck-thicknesses high,
            // kept under the water (a wreck the river runs over, not a wall up to its surface).
            let sec_len = (p1 - p0).length();
            for (j, (f0, f1)) in [(0.08_f32, 0.46_f32), (0.54, 0.92)].into_iter().enumerate() {
                if !(0.0..1.0).contains(&(t0 + (t1 - t0) * ((f0 + f1) * 0.5))) {
                    continue;
                }
                let c = p0 + (p1 - p0) * ((f0 + f1) * 0.5) + side_dir * width * if (k + j) % 2 == 0 { 0.25 } else { -0.25 };
                let bed = bed_at(c);
                let mut top = bed + thick * (1.5 + 0.8 * ((k + 2 * j) % 3) as f32);
                if let Some(w) = water_at(c) {
                    top = top.min(w - 0.5 * upm).max(bed + 0.05);
                }
                push_box(buf, c, Vec2::new(sec_len * (f1 - f0) * 0.5, width * 0.7), along, bed, top, side_col);
            }
            continue;
        }
        let hurt = sec.integrity < 0.75;
        let mut col = if hurt {
            let k = 0.6 + 0.4 * sec.integrity;
            [deck_col[0] * k + 0.08 * (1.0 - k), deck_col[1] * k, deck_col[2] * k, 1.0]
        } else {
            deck_col
        };
        // Charred by fire: darker the more it has burned.
        if sec.fire_loss > 0.02 {
            let c = (1.0 - sec.fire_loss * 1.5).clamp(0.25, 1.0);
            col = [col[0] * c, col[1] * c, col[2] * c, 1.0];
        }
        // Deck + its structure depth.
        push_deck_range(buf, a, b, n, prof, c0, c1, col);
        for (u0, u1) in deck_parts(prof, c0, c1, 0.5 / len) {
            let (p0, p1) = (a + d * u0, a + d * u1);
            let mid = (p0 + p1) * 0.5;
            let sec_len = (p1 - p0).length();
            let hm = (prof.height(u0) + prof.height(u1)) * 0.5;
            match kind {
                T::Culvert => {
                    // Earth embankment down to the bed, dark pipe mouths on the faces.
                    push_box(buf, mid, Vec2::new(sec_len * 0.5, width * 1.4), along, bed_at(mid), hm - 0.02, side_col);
                    let mouths: &[f32] = if (u0..u1).contains(&((t0 + t1) * 0.5)) { &[-1.0, 1.0] } else { &[] };
                    for &sgn in mouths {
                        let c = mid + side_dir * width * 1.41 * sgn;
                        let wl = water_at(mid).unwrap_or(bed_at(mid));
                        push_box(buf, c, Vec2::new(sec_len * 0.18, 0.02), along, bed_at(mid), wl.max(bed_at(mid) + 0.2) + 0.1, [0.08, 0.08, 0.09, 1.0]);
                    }
                }
                T::Pontoon => {
                    // Floats under the deck.
                    for f in [0.25_f32, 0.75] {
                        let c = p0 + (p1 - p0) * f;
                        let w = prof.height(u0 + (u1 - u0) * f);
                        push_box(buf, c, Vec2::new(sec_len * 0.2, width * 0.9), along, w - 0.45, w - 0.05, side_col);
                    }
                }
                T::Bailey | T::SteelTruss => {
                    // Side panels / trusses: tall walls with gaps (lattice placeholder).
                    let tall = if kind == T::SteelTruss { 1.4 } else { 0.7 };
                    let bays = ((sec_len / 0.6).ceil() as usize).max(2);
                    for bay in 0..bays {
                        if bay % 2 == 1 {
                            continue;
                        }
                        let c = p0 + (p1 - p0) * ((bay as f32 + 0.5) / bays as f32);
                        for sgn in [-1.0_f32, 1.0] {
                            let cc = c + side_dir * width * 1.02 * sgn;
                            push_box(buf, cc, Vec2::new(sec_len / bays as f32 * 0.5, 0.05), along, hm, hm + tall, side_col);
                        }
                    }
                    for sgn in [-1.0_f32, 1.0] {
                        let cc = mid + side_dir * width * 1.02 * sgn;
                        push_box(buf, cc, Vec2::new(sec_len * 0.5, 0.06), along, hm + tall - 0.08, hm + tall, side_col);
                    }
                }
                T::SteelGirder | T::PrestressedConcrete | T::StoneArch => {
                    // Beam / arch depth under the deck.
                    push_box(buf, mid, Vec2::new(sec_len * 0.5, width * 0.7), along, hm - thick, hm - 0.2, side_col);
                }
                T::TimberBeam | T::TimberTrestle => {
                    // Stringers under the planks.
                    for sgn in [-0.6_f32, 0.0, 0.6] {
                        let cc = mid + side_dir * width * sgn;
                        push_box(buf, cc, Vec2::new(sec_len * 0.5, 0.06), along, hm - 0.45, hm - 0.2, side_col);
                    }
                }
            }
            // Railings (missing where damaged).
            if !matches!(kind, T::Bailey | T::SteelTruss | T::Culvert) {
                let posts = ((sec_len / 0.5).ceil() as usize).max(1);
                for p in 0..posts {
                    if hurt && p % 2 == 1 {
                        continue;
                    }
                    let c = p0 + (p1 - p0) * ((p as f32 + 0.5) / posts as f32);
                    for sgn in [-1.0_f32, 1.0] {
                        let cc = c + side_dir * width * 0.92 * sgn;
                        push_box(buf, cc, Vec2::new(sec_len / posts as f32 * 0.45, 0.035), along, hm, hm + 0.2, [0.28, 0.28, 0.3, 1.0]);
                    }
                }
            }
            // Burning now: flame boxes along the deck.
            if sec.fire_heat >= 0.15 {
                let n_fl = ((sec_len / 0.8).ceil() as usize).max(1);
                for f in 0..n_fl {
                    let c = p0 + (p1 - p0) * ((f as f32 + 0.5) / n_fl as f32);
                    let tall = 0.3 + 0.6 * sec.fire_heat;
                    push_box(buf, c, Vec2::new(0.18, width * 0.5), along, hm, hm + tall, [1.0, 0.45, 0.08, 1.0]);
                }
            }
        }
        // Impact scorch on the deck.
        for hit in &sec.hits {
            let t = to_t(*hit);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let (c, hm) = (a + d * t, prof.height(t));
            push_box(buf, c, Vec2::new(0.35, width * 0.7), along, hm, hm + 0.03, [0.10, 0.09, 0.08, 1.0]);
        }
        // Pier at this section's far joint (not at the far bank), down to the riverbed.
        let joint_pier = ends_here && k + 1 < rec.sections.len() && !matches!(kind, T::Pontoon | T::Culvert);
        if joint_pier {
            let pp = p1;
            let bed = bed_at(pp);
            let top = h1 - thick.min(0.5);
            if top > bed + 0.1 {
                let pier_col = if kind == T::StoneArch { deck_col } else if matches!(kind, T::TimberTrestle | T::TimberBeam) { side_col } else { [0.60, 0.60, 0.58, 1.0] };
                let half = if matches!(kind, T::TimberTrestle | T::TimberBeam) { Vec2::new(0.08, width * 0.8) } else { Vec2::new(0.2, width * 0.75) };
                push_box(buf, pp, half, along, bed, top, pier_col);
            }
        }
    }
}

/// Drape 2D overlay triangles (tactical XY, `z` = stacking order) on `height(xy)`.
///
/// Every triangle is cut along the tile grid first, so each piece lies over one flat column: its
/// inside points stand on that column and its edge points on the higher of the two columns the
/// edge splits ([`PixelWorldTerrainField::surface_max_around`]). A piece can then never slope
/// down through a higher neighbour's top. (Bisecting to a 1-tile edge let a triangle with corners
/// on two terraces cut through the step: roads flickered against the ground on stepped hills.)
pub(super) fn drape(positions: &[[f32; 3]], colors: &[[f32; 4]], indices: &[u32], height: impl FnMut(Vec2) -> f32) -> MeshBuf {
    drape_blocks(positions, colors, indices, 1, height)
}

/// District wash cell (tiles) where the ground under it is flat: a 16th of the per-tile pieces.
const WASH_BLOCK_TILES: i32 = 4;

/// [`drape`] that keeps a `block`-tile square whole where all its columns are level, and cuts it
/// tile by tile where they are not, so large washes stay cheap without sinking into steps.
fn drape_blocks(positions: &[[f32; 3]], colors: &[[f32; 4]], indices: &[u32], block: i32, mut height: impl FnMut(Vec2) -> f32) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let mut poly: Vec<(Vec3, Vec4)> = Vec::with_capacity(8);
    let mut tmp: Vec<(Vec3, Vec4)> = Vec::with_capacity(8);
    for tri in indices.chunks_exact(3) {
        let v = |k: usize| (Vec3::from_array(positions[tri[k] as usize]), Vec4::from_array(colors[tri[k] as usize]));
        let corners = [v(0), v(1), v(2)];
        let (mut lo, mut hi) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for (p, _) in &corners {
            lo = lo.min(p.truncate());
            hi = hi.max(p.truncate());
        }
        let (cx0, cy0) = (lo.x.floor() as i32, lo.y.floor() as i32);
        let (cx1, cy1) = ((hi.x.ceil() as i32 - 1).max(cx0), (hi.y.ceil() as i32 - 1).max(cy0));
        if (cx1 - cx0 + 1) * (cy1 - cy0 + 1) > DRAPE_MAX_CELLS {
            continue;
        }
        for by in (cy0..=cy1).step_by(block as usize) {
            for bx in (cx0..=cx1).step_by(block as usize) {
                let (ex, ey) = ((bx + block).min(cx1 + 1), (by + block).min(cy1 + 1));
                let mut column = |x: i32, y: i32| height(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                let level = block > 1 && {
                    let first = column(bx, by);
                    (by..ey).all(|y| (bx..ex).all(|x| column(x, y) == first))
                };
                let size = if level { block } else { 1 };
                for cy in (by..ey).step_by(size as usize) {
                    for cx in (bx..ex).step_by(size as usize) {
                        let (x1, y1) = ((cx + size).min(ex), (cy + size).min(ey));
                        poly.clear();
                        poly.extend_from_slice(&corners);
                        // Clip to the cell: x >= cx, x <= cx+1, y >= cy, y <= cy+1.
                        for (axis, bound, keep_above) in [
                            (0usize, cx as f32, true),
                            (0, x1 as f32, false),
                            (1, cy as f32, true),
                            (1, y1 as f32, false),
                        ] {
                            if poly.len() < 3 {
                                break;
                            }
                            clip_half_plane(&poly, &mut tmp, axis, bound, keep_above);
                            std::mem::swap(&mut poly, &mut tmp);
                        }
                        if poly.len() < 3 {
                            continue;
                        }
                        let base = buf.positions.len() as u32;
                        for (p, c) in &poly {
                            let h = height(p.truncate()) + (p.z - 1.0).max(0.0) * 4.0;
                            buf.positions.push([p.x, h, -p.y]);
                            buf.normals.push([0.0, 1.0, 0.0]);
                            buf.uvs.push([0.0, 0.0]);
                            buf.colors.push(c.to_array());
                        }
                        for k in 1..poly.len() as u32 - 1 {
                            buf.indices.extend([base, base + k, base + k + 1]);
                        }
                    }
                }
            }
        }
    }
    buf
}

/// Most grid cells one overlay triangle may cover (a runaway triangle is dropped, not draped).
const DRAPE_MAX_CELLS: i32 = 16_384;

/// Sutherland–Hodgman step: keep the part of `poly` on one side of `p[axis] = bound`.
fn clip_half_plane(poly: &[(Vec3, Vec4)], out: &mut Vec<(Vec3, Vec4)>, axis: usize, bound: f32, keep_above: bool) {
    out.clear();
    let inside = |p: &Vec3| if keep_above { p[axis] >= bound } else { p[axis] <= bound };
    for k in 0..poly.len() {
        let (a, ca) = poly[k];
        let (b, cb) = poly[(k + 1) % poly.len()];
        let (ia, ib) = (inside(&a), inside(&b));
        if ia {
            out.push((a, ca));
        }
        if ia != ib {
            let t = (bound - a[axis]) / (b[axis] - a[axis]);
            let mut p = a.lerp(b, t);
            p[axis] = bound; // exactly on the grid line: reads both columns
            out.push((p, ca.lerp(cb, t)));
        }
    }
}

/// Territory wash lift over the ground: just above roads, far below the ~0.55 the other front
/// layers float at. Draped with them, the wash hung about three storeys up as an unlit slab that
/// showed in every open courtyard and veiled the lower walls (12-17 Studio runs).
const GROUND_WASH_LIFT: f32 = PATH_LIFT + 0.02;

/// Split front triangles into the territory wash (every corner at or below the territory layer)
/// and the rest. Wash positions come back with the layer offset removed, so [`drape`] adds only
/// the hatch's tiny lift over its fill.
fn split_ground_wash(positions: &[[f32; 3]], indices: &[u32]) -> (Vec<[f32; 3]>, Vec<u32>, Vec<u32>) {
    use crate::render::world_map_front_mesh::TERRITORY_Z;
    let is_wash = |i: u32| positions[i as usize][2] <= TERRITORY_Z + 0.005;
    let (mut wash, mut raised) = (Vec::new(), Vec::new());
    for tri in indices.chunks_exact(3) {
        let out = if tri.iter().all(|&i| is_wash(i)) { &mut wash } else { &mut raised };
        out.extend_from_slice(tri);
    }
    let lowered = positions.iter().map(|&[x, y, z]| [x, y, 1.0 + (z - TERRITORY_Z).max(0.0)]).collect();
    (lowered, wash, raised)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_fronts(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    src: FrontOverlaySources,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<FrontLayerState>,
) {
    let on = pixel_world_on(&mode, &cam, &field);
    let px = cam.px_per_tile;
    // All switches off: nothing of the wash stays behind, in either view.
    let wash_key = src.growth_key(px).map(|k| mix64(k ^ field.ground_revision.rotate_left(29)));
    if wash_key.is_none() {
        if let Some(e) = state.wash_entity.take() {
            commands.entity(e).try_despawn();
        }
        state.wash_key = None;
        state.wash_mesh = None;
    }
    if !on {
        for e in [state.entity, state.wash_entity, state.territory_entity].into_iter().flatten() {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
        // Shown again (and re-draped) on the way back into the voxel view.
        state.wash_key = None;
        return;
    }
    let pulse_t = time.elapsed_secs();
    // Water flips anywhere bump `field.revision` almost every water tick; the overlay floats
    // DRAPE_LIFT above the surface, so re-drape for water at most every FRONT_WATER_REDRAPE_S.
    // Ground edits re-drape at once.
    if state.key.is_none() || field.revision != state.drape_rev && pulse_t - state.drape_at >= FRONT_WATER_REDRAPE_S {
        state.drape_rev = field.revision;
        state.drape_at = pulse_t;
    }
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                depth_bias: 8.0,
                ..default()
            })
        })
        .clone();
    // The washes take the light of the ground, or they shine on open yards at night.
    let wash_material = state
        .wash_material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                double_sided: true,
                cull_mode: None,
                depth_bias: 8.0,
                ..default()
            })
        })
        .clone();
    if let Some(wk) = wash_key.filter(|k| state.wash_key != Some(*k)) {
        let geo = src.growth_geometry(px);
        let (lowered, wash, _) = split_ground_wash(&geo.positions, &geo.indices);
        let buf = drape_blocks(&lowered, &geo.colors, &wash, WASH_BLOCK_TILES, |p| field.surface_max_around(p) + GROUND_WASH_LIFT);
        let before = state.wash_mesh.as_ref().map(Handle::id);
        if !buf.is_empty() && crate::render::upload_layer_mesh(&mut meshes, &mut state.wash_mesh, buf.into_mesh()) {
            if let Some(mesh) = state.wash_mesh.clone() {
                state.wash_key = Some(wk);
                match state.wash_entity {
                    Some(e) => {
                        if before != Some(mesh.id()) {
                            commands.entity(e).try_insert(Mesh3d(mesh));
                        }
                        commands.entity(e).try_insert(Visibility::Inherited);
                    }
                    None => {
                        state.wash_entity = Some(
                            commands
                                .spawn((PixelWorldFrontLayer, Mesh3d(mesh), MeshMaterial3d(wash_material.clone()), Transform::IDENTITY, Visibility::Inherited, layer(), Pickable::IGNORE))
                                .id(),
                        );
                    }
                }
            }
        }
    }
    let key = mix64(
        src.content_key(px, pulse_t)
            ^ state.drape_rev.wrapping_mul(0xA24B_AED4_963E_E407)
            ^ field.ground_revision.rotate_left(29),
    );
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);
    let geo = src.build_geometry(px, pulse_t);
    let (wash_positions, wash, raised) = split_ground_wash(&geo.positions, &geo.indices);
    let buf = drape(&geo.positions, &geo.colors, &raised, |p| field.surface_max_around(p) + DRAPE_LIFT);
    let tint = drape(&wash_positions, &geo.colors, &wash, |p| field.surface_max_around(p) + GROUND_WASH_LIFT);
    let FrontLayerState { mesh, entity, territory_mesh, territory_entity, .. } = &mut *state;
    show_front_mesh(&mut commands, &mut meshes, tint, territory_mesh, territory_entity, wash_material);
    show_front_mesh(&mut commands, &mut meshes, buf, mesh, entity, material);
}

/// Shows `buf` as one front layer, or hides the layer when there is nothing to draw.
fn show_front_mesh(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    buf: MeshBuf,
    slot: &mut Option<Handle<Mesh>>,
    entity: &mut Option<Entity>,
    material: Handle<StandardMaterial>,
) {
    // Empty builds never reach `Assets<Mesh>` (zero-vertex meshes trip the render slab allocator):
    // keep the last asset and hide the layer instead.
    let before = slot.as_ref().map(Handle::id);
    let drawable = !buf.is_empty()
        && crate::render::upload_layer_mesh(meshes, slot, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = slot.clone() else {
        return;
    };
    match *entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            *entity = Some(
                commands
                    .spawn((PixelWorldFrontLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Roads / rails / corridor previews (the same path requests the top-down ribbons draw)
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldPathLayer;

#[derive(Default)]
pub(crate) struct PathLayerState {
    key: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
    /// Water cells the last build's road heights read, with their `water[]` then.
    water_probe: Vec<(u32, f32)>,
    /// `field.water_revision` the probe was last checked against.
    water_seen: u64,
}

impl PathLayerState {
    /// Water under a drawn road moved enough (wet/dry flip or more than
    /// [`ROAD_SHEET_REBUILD_DRIFT`]) that the ribbons must re-drape. `field.revision` alone only
    /// bumps on half-terrace drift anywhere, which let a rising river cover a road for seconds.
    /// Cost: the probed cells, and only on frames the water changed.
    fn water_under_roads_moved(&mut self, field: &PixelWorldTerrainField) -> bool {
        if self.water_seen == field.water_revision {
            return false;
        }
        self.water_seen = field.water_revision;
        self.water_probe.iter().any(|&(i, was)| {
            let now = field.water.get(i as usize).copied().unwrap_or(f32::NEG_INFINITY);
            now.is_finite() != was.is_finite() || (now.is_finite() && (now - was).abs() > ROAD_SHEET_REBUILD_DRIFT)
        })
    }
}

/// Mesh + material assets a voxel layer uploads to (render domain).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct LayerAssets<'w> {
    pub(super) meshes: ResMut<'w, Assets<Mesh>>,
    pub(super) materials: ResMut<'w, Assets<StandardMaterial>>,
}

/// One bridge's whole deck: from `lo` to `hi` tiles along its axis (ramps included), one height shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BridgeDeck {
    lo: f32,
    hi: f32,
    profile: DeckProfile,
}

/// The part of a deck on one road piece; `bridge` indexes the book (`None`: not registered yet).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DeckPiece {
    pub bridge: Option<usize>,
    pub span: DeckSpan,
}

/// Centrelines (tile units) of the committed roads, for [`bridge_decks`].
pub(crate) fn committed_pieces(req: &ConstructionVisualRequests) -> Vec<(Vec2, Vec2)> {
    let xy = crate::gui::tactical::map_camera::map_plane_horizontal_xy;
    req.paths.iter().filter(|p| p.committed && !p.look.overlay).map(|p| (xy(p.start), xy(p.end))).collect()
}

/// The deck of every bridge in the book (same order), worked out once over the whole bridge so its
/// height does not depend on how the road is cut into pieces. `None` for one not drawn.
pub(crate) fn bridge_decks(
    field: &PixelWorldTerrainField,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    pieces: &[(Vec2, Vec2)],
    heights: &mut RoadHeights,
) -> Vec<Option<BridgeDeck>> {
    let Some(book) = bridges else {
        return Vec::new();
    };
    (0..book.bridges.len())
        .map(|i| (!book.is_shadowed(i)).then(|| bridge_deck(field, book, i, pieces, heights)).flatten())
        .collect()
}

/// Whole deck of bridge `i`: level at its built height (clear of the water), with one straight ramp
/// down to the road past each bank, or to the deck it meets there.
fn bridge_deck(
    field: &PixelWorldTerrainField,
    book: &crate::construction::bridges::BridgeBook,
    i: usize,
    pieces: &[(Vec2, Vec2)],
    heights: &mut RoadHeights,
) -> Option<BridgeDeck> {
    use crate::construction::bridges::DeckEnd;
    const STEP: f32 = 0.5;
    let rec = &book.bridges[i];
    let len = rec.a.distance(rec.b);
    if len < 1e-3 {
        return None;
    }
    let axis = (rec.b - rec.a) / len;
    let steps = (len / STEP).ceil().max(1.0) as usize;
    let at = |k: usize| rec.a + (rec.b - rec.a) * (k as f32 / steps as f32);
    let mut ground = f32::NEG_INFINITY;
    for k in 0..=steps {
        let p = at(k);
        // The deck follows this water, so the path layer must rebuild when it moves.
        heights.note_window(p.x.floor() as i32, p.y.floor() as i32, 0);
        ground = ground.max(heights.at(p));
    }
    let wet = wet_range(field, rec.a, rec.b);
    let upm = field.units_per_metre;
    let ends = book.deck_ends(i, pieces, BRIDGE_RAMP_TILES);
    let floats = rec.bridge_type.spec().floating;
    let (lo, hi, ha, hb, top) = if let (true, Some((w0, w1, water))) = (floats, wet) {
        // A floating deck rides the water: its ramps lie over it, from the shore.
        let mut shore = |s: f32, bank: f32, end: DeckEnd| match end {
            DeckEnd::Deck { top_m } => (bank, top_m * upm),
            DeckEnd::Road { .. } => (s, heights.at(rec.a + axis * s)),
        };
        let (lo, ha) = shore((w0 * len - STEP).max(0.0), 0.0, ends[0]);
        let (hi, hb) = shore((w1 * len + STEP).min(len), len, ends[1]);
        (lo, hi, ha, hb, water + BRIDGE_WATER_CLEARANCE * 0.5)
    } else {
        // Never below the ground or drawn water it passes over (a bank that rises before the water).
        let top = wet.map_or(f32::NEG_INFINITY, |(_, _, w)| w + BRIDGE_WATER_CLEARANCE).max(rec.deck_m * upm).max(ground);
        let mut meet = |bank: Vec2, out: Vec2, end: DeckEnd| match end {
            DeckEnd::Deck { top_m } => (0.0, (top_m * upm).min(top)),
            DeckEnd::Road { room } => {
                // The longest ramp the road leaves room for that the bank does not poke through.
                let n = (room / STEP).ceil() as usize;
                for k in (1..=n).rev() {
                    let lead = room * (k as f32 / n as f32);
                    let foot = heights.at(bank + out * lead);
                    let clear = foot <= top
                        && (1..=(lead / STEP).ceil() as usize).all(|j| {
                            let x = (j as f32 * STEP).min(lead);
                            let ramp = foot + (top - foot) * (x / BRIDGE_RAMP_TILES).min(1.0);
                            heights.at(bank + out * (lead - x)) <= ramp + 0.02
                        });
                    if clear {
                        return (lead, foot);
                    }
                }
                (0.0, heights.at(bank))
            }
        };
        let (lead_a, ha) = meet(rec.a, -axis, ends[0]);
        let (lead_b, hb) = meet(rec.b, axis, ends[1]);
        (-lead_a, len + lead_b, ha, hb, top)
    };
    let total = hi - lo;
    if total < 1e-3 {
        return None;
    }
    let r = (BRIDGE_RAMP_TILES / total).min(0.45);
    let profile = DeckProfile { ha, top, hb, t0: r, t1: 1.0 - r, u0: 0.0, u1: 1.0 };
    Some(BridgeDeck { lo, hi, profile })
}

/// The decks on a committed road piece `a → b`, in order along it: each bridge it runs on, with its
/// part of that bridge's whole deck ([`BridgeRecord::stretch_on`] decides, as for routing). The road
/// between them stays a draped ribbon, also where a flood covers it: the book holds every crossing
/// from the moment its road is built. Without a book, a piece over deep water gets a provisional deck.
///
/// [`BridgeRecord::stretch_on`]: crate::construction::bridges::BridgeRecord::stretch_on
pub(crate) fn committed_decks(
    field: &PixelWorldTerrainField,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    decks: &[Option<BridgeDeck>],
    a: Vec2,
    b: Vec2,
) -> Vec<DeckPiece> {
    /// Shortest part (tiles) worth a deck.
    const MIN_PART_TILES: f32 = 0.01;
    let mut on: Vec<(f32, f32, usize, BridgeDeck)> = Vec::new();
    if let Some(book) = bridges {
        for (i, (rec, deck)) in book.bridges.iter().zip(decks).enumerate() {
            let Some(deck) = deck else { continue };
            if let Some((t0, t1)) = rec.stretch_on(a, b, deck.lo, deck.hi, MIN_PART_TILES) {
                on.push((t0, t1, i, *deck));
            }
        }
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let d = b - a;
        let mut from = 0.0_f32;
        let mut out = Vec::new();
        for (t0, t1, i, deck) in on {
            let t0 = t0.max(from);
            if (t1 - t0) * d.length() < MIN_PART_TILES * 0.5 {
                continue;
            }
            from = t1;
            let (pa, pb) = (a + d * t0, a + d * t1);
            let u = |p: Vec2| ((book.bridges[i].along(p) - deck.lo) / (deck.hi - deck.lo)).clamp(0.0, 1.0);
            let span = DeckSpan { a: pa, b: pb, profile: deck.profile.window(u(pa), u(pb)) };
            out.push(DeckPiece { bridge: Some(i), span });
        }
        return out;
    }
    // Shallows beside a bridge are a ford, not a second bridge.
    let ford = crate::construction::bridges::BRIDGE_WATER_DEPTH_M * field.units_per_metre;
    let steps = ((b - a).length() * 2.0).ceil().max(2.0) as usize;
    let deep = (0..=steps).any(|k| {
        let p = a + (b - a) * (k as f32 / steps as f32);
        field.index(p.x.floor() as i32, p.y.floor() as i32).is_some_and(|i| field.water[i] - field.ground[i] > ford)
    });
    let span = if deep { bridge_deck_span(field, a, b) } else { None };
    span.map(|span| DeckPiece { bridge: None, span }).into_iter().collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_pixel_world_paths(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    requests: Option<Res<ConstructionVisualRequests>>,
    bridges: Option<Res<crate::construction::bridges::BridgeBook>>,
    mut assets: LayerAssets,
    mut state: Local<PathLayerState>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        return;
    }
    let Some(req) = requests else {
        return;
    };
    let q = |v: f32| (v * 32.0).round() as i64 as u64;
    let bridge_rev = bridges.as_deref().map_or(0, |b| b.revision);
    // Ground only: water under the roads is tracked by `water_under_roads_moved` (the probe), so a
    // wet/dry flip elsewhere on the map no longer re-drapes every road.
    let mut key = mix64(field.ground_revision ^ (req.paths.len() as u64) << 40 ^ bridge_rev.rotate_left(13));
    for p in &req.paths {
        key = mix64(key ^ q(p.start.x) ^ q(p.start.z) << 16 ^ q(p.end.x) << 32 ^ q(p.end.z) << 48);
        key = mix64(key ^ u64::from(p.committed) ^ u64::from(p.valid) << 1 ^ u64::from(p.slope_ok) << 2 ^ (p.kind as u64) << 3);
        if let Some(c) = p.look.color {
            key = mix64(key ^ u64::from(c.r) << 8 ^ u64::from(c.g) << 16 ^ u64::from(c.b) << 24 ^ u64::from(c.a) << 32);
        }
        key = mix64(key ^ q(p.look.offset) << 5 ^ u64::from(p.look.overlay) << 60 ^ q(p.width) << 44);
        if let Some(r) = p.look.road {
            key = mix64(key ^ (r.tier as u64) << 7 ^ u64::from(r.lanes) << 23);
        }
    }
    let water_moved = state.water_under_roads_moved(field.as_ref());
    if state.key == Some(key) && !water_moved {
        return;
    }
    state.key = Some(key);
    state.water_seen = field.water_revision;
    let mut flat = super::road_mesh::FlatTris::default();
    let mut decks = MeshBuf::default();
    let xy = crate::gui::tactical::map_camera::map_plane_horizontal_xy;
    // Audit 12-06: committed roads / rails draw as cross-sections, mitred at bends, with a pad
    // on every junction node; their detail lines (rails, sleepers, median) are in the section.
    let joins = super::road_mesh::joins(&req.paths, xy);
    let mut heights = RoadHeights::new(field.as_ref(), true);
    let whole = bridge_decks(field.as_ref(), bridges.as_deref(), &committed_pieces(&req), &mut heights);
    for (i, p) in req.paths.iter().enumerate() {
        if super::road_mesh::drawn_by_section(p) {
            continue;
        }
        let (start, end) = crate::render::world_map_network_mesh::offset_ends(p);
        let a = xy(start);
        let b = xy(end);
        let d = b - a;
        if d.length_squared() < 1e-6 {
            continue;
        }
        let n = Vec2::new(-d.y, d.x).normalize() * super::road_mesh::drawn_half_width(p);
        let c = LinearRgba::from(crate::render::world_map_network_mesh::path_draw_color(p));
        let col = [c.red, c.green, c.blue, c.alpha.max(0.85)];
        let section = joins.ends[i];
        // OP-7: a path that crosses water is a bridge — a straight deck between its bank ends,
        // not a ribbon draped down the banks and across the riverbed. Built bridges get the
        // placeholder model (concrete deck, piers, railings) in their sim condition.
        // RD-9 detail lines (rails, sleepers, median) are not drawn on a bridge: its deck model
        // stands in for them.
        // The road ribbons either side of a deck end exactly where the deck starts, at the same
        // draped height, so road and bridge meet.
        let mut ribbon = |s: Vec2, e: Vec2| {
            if (e - s).length_squared() < 1e-4 {
                return;
            }
            if let Some(j) = section {
                super::road_mesh::push_section(&mut flat, p, (a, b), (s, e), j);
                return;
            }
            let base = flat.positions.len() as u32;
            for v in [s - n, s + n, e + n, e - n] {
                flat.positions.push([v.x, v.y, 1.0]);
                flat.colors.push(col);
            }
            flat.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        };
        let on = if p.committed {
            committed_decks(field.as_ref(), bridges.as_deref(), &whole, a, b)
        } else {
            bridge_deck_span(field.as_ref(), a, b).map(|span| DeckPiece { bridge: None, span }).into_iter().collect()
        };
        let mut from = a;
        for DeckPiece { bridge, span } in on {
            ribbon(from, span.a);
            from = span.b;
            if p.look.overlay {
                continue;
            }
            if p.committed {
                let rec = bridge.and_then(|i| bridges.as_deref()?.bridges.get(i));
                push_bridge_model(&mut decks, field.as_ref(), span.a, span.b, n, &span.profile, rec);
            } else {
                push_deck_range(&mut decks, span.a, span.b, n, &span.profile, 0.0, 1.0, col);
            }
        }
        ribbon(from, b);
    }
    super::road_mesh::push_pads(&mut flat, &joins.pads);
    let mut buf = drape(&flat.positions, &flat.colors, &flat.indices, |p| heights.at(p));
    let probed = heights.into_probed();
    state.water_probe = probed.into_iter().map(|i| (i, field.water[i as usize])).collect();
    buf.append(decks);
    let material = state
        .material
        .get_or_insert_with(|| {
            assets.materials.add(StandardMaterial {
                base_color: Color::WHITE,
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.9,
                double_sided: true,
                cull_mode: None,
                // Prefer deck over the water sheet when the camera grazes (shoreline verts share Y).
                depth_bias: 16.0,
                ..default()
            })
        })
        .clone();
    // Empty builds never reach `Assets<Mesh>` (zero-vertex meshes trip the render slab allocator):
    // keep the last asset and hide the layer instead.
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty()
        && crate::render::upload_layer_mesh(&mut assets.meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), MeshMaterial3d(material.clone()), vis));
            } else {
                commands.entity(e).try_insert((MeshMaterial3d(material.clone()), vis));
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((PixelWorldPathLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Legacy greybox unit columns — retired (MP-4). Formations + ballistics drape via
// [`sync_pixel_world_fronts`] using shared [`crate::combat::UnitSymbol`] geometry.
// ---------------------------------------------------------------------------------------------

#[derive(Component)]
pub struct PixelWorldUnitLayer;

/// Hides any leftover greybox unit-column entity; symbols come from the front overlay drape.
pub(crate) fn sync_pixel_world_units(
    mut commands: Commands,
    mut layer: Query<Entity, With<PixelWorldUnitLayer>>,
) {
    for e in &mut layer {
        commands.entity(e).try_insert(Visibility::Hidden);
    }
}

#[cfg(test)]
mod build_up_tests {
    use super::*;

    #[test]
    fn dam_lifts_follow_bed_progress_and_span_in_both_orientations() {
        let mut field = PixelWorldTerrainField::default();
        field.width = 8;
        field.height = 8;
        field.ground = vec![2.0; 64];
        field.ground[0] = 3.0;
        for axis in [IVec2::X, IVec2::Y] {
            let tiles: Vec<_> = (0..8).map(|i| axis * i).collect();
            let stage = |phase, p| DamWorks::new(SiteArchetype::Dam, phase, p, &tiles).unwrap();
            let top = |p, t| stage(SiteConstructionPhase::UnderConstruction, p).top(t, &field, 1.6, 8.0);
            assert_eq!(top(0.0, tiles[0]), 3.3);
            assert_eq!(top(0.0, tiles[1]), 2.3);
            assert!(top(0.5, tiles[4]) > top(0.5, tiles[3]));
            assert_eq!(top(0.51, tiles[3]), top(0.5, tiles[3]));
            for &t in &tiles {
                for i in 0..20 {
                    assert!(top(i as f32 / 20.0, t) <= top((i + 1) as f32 / 20.0, t));
                }
                assert_eq!(top(1.0, t), 8.0);
            }
            assert!(DamWorks::new(SiteArchetype::Dam, SiteConstructionPhase::Operational, 0.0, &tiles).is_none());
            assert!(DamWorks::new(SiteArchetype::Factory, SiteConstructionPhase::UnderConstruction, 0.5, &tiles).is_none());
        }
    }

    #[test]
    fn under_construction_shell_rises_with_progress() {
        let at = |p: f32| phase_look(SiteConstructionPhase::UnderConstruction, p).0;
        assert!((at(0.0) - BUILD_FRAC_START).abs() < 1e-6);
        assert!((at(1.0) - BUILD_FRAC_END).abs() < 1e-6);
        assert!(at(0.25) < at(0.5) && at(0.5) < at(0.75), "monotonic rise");
        // Out-of-range / NaN progress never escapes the stage band.
        assert!((at(f32::NAN) - BUILD_FRAC_START).abs() < 1e-6);
        assert!((at(7.0) - BUILD_FRAC_END).abs() < 1e-6);
        // Provisioning continues from where the shell stopped; finished = full height.
        assert!((phase_look(SiteConstructionPhase::Provisioning, 0.0).0 - BUILD_FRAC_END).abs() < 1e-6);
        assert_eq!(phase_look(SiteConstructionPhase::Operational, 0.0).0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::extraction::VegExtractModifiers;
    use crate::render::pixel_world::field::NO_WATER;
    use crate::render::world_map_vegetation_mesh::{build_vegetation_geometry, thin_keep_fraction, VegLod};
    use crate::systems::ecology::{SuccessionTopologyStage, CELL_OLD};

    /// Zoom changes thin a NESTED set: every plant drawn at a farther zoom is one of the plants
    /// drawn closer in, at the same spot, and the count falls gradually (no band swap).
    #[test]
    fn zooming_out_never_adds_a_plant() {
        let r = row(|_| 0);
        let sites = |keep: f32| {
            let mut out = Vec::new();
            sample_row_instances_thinned(&r, UVec2::splat(CHUNK), keep, &mut out);
            out.into_iter().map(|(i, _)| i.pos).collect::<Vec<_>>()
        };
        let mut prev = sites(1.0);
        for band in (-12..0).rev() {
            let cur = sites(GrowBand(band).hi().min(1.0));
            assert!(cur.iter().all(|p| prev.contains(p)), "band {band}");
            prev = cur;
        }
        assert!(!prev.is_empty());
    }

    /// Trees on a hill or in a valley stay while any of them is on screen.
    #[test]
    fn trees_above_and_below_the_focus_ground_stay_in_view() {
        let eye = Vec3::new(0.0, 60.0, 60.0);
        let cam = PixelWorldCameraFrame {
            active: true,
            eye,
            rotation: Transform::from_translation(eye).looking_at(Vec3::ZERO, Vec3::Y).rotation,
            tan_half_fov: 0.3,
            aspect: 1.6,
            screen_max: Vec2::new(1600.0, 1000.0),
            ..default()
        };
        let rect = GroundCullRect::from_camera_relief(&cam, -20.0, 20.0, 0.0);
        for h in [-20.0, 0.0, 20.0] {
            for corner in [Vec2::ZERO, Vec2::new(1600.0, 0.0), Vec2::new(0.0, 1000.0), Vec2::new(1600.0, 1000.0)] {
                let (o, d) = cam.ray(corner).unwrap();
                let p = o + d * ((h - o.y) / d.y);
                let inside = Vec2::new(p.x, -p.z) * 0.999;
                assert!(rect.overlaps_aabb(inside - 0.1, inside + 0.1), "height {h}, corner {corner}");
            }
        }
    }

    const CHUNK: u32 = 32;

    fn row(species: impl Fn(u32) -> u8) -> VegExtractRow {
        let n = (CHUNK * CHUNK) as usize;
        VegExtractRow {
            coord: IVec2::ZERO,
            planning_glyph: '#',
            extract_glyph: '#',
            modifiers: VegExtractModifiers { burn_active: false, mean_density: 0.9 },
            variant_key: "veg_topo_patch".to_owned(),
            topology_key: "veg_topo_patch".to_owned(),
            succession_stage: SuccessionTopologyStage::OldGrowth,
            burn_active: false,
            frame_index: 0,
            cells: Some(vec![CELL_OLD; n].into()),
            cells_rev: 1,
            species: Some((0..n as u32).map(|i| species(i % CHUNK)).collect()),
            species_rev: 1,
        }
    }

    fn flat_field() -> PixelWorldTerrainField {
        let mut f = PixelWorldTerrainField::default();
        f.width = CHUNK;
        f.height = CHUNK;
        f.ground = vec![0.0; (CHUNK * CHUNK) as usize];
        f.water = vec![NO_WATER; (CHUNK * CHUNK) as usize];
        f
    }

    fn build(row: &VegExtractRow, lod: VegLod) -> (TreeMesh, usize) {
        let mut scratch = Vec::new();
        let px = match lod {
            VegLod::Fine => 14.0,
            VegLod::Tree => 7.0,
            VegLod::Blob => 2.5,
            VegLod::Wash => 0.8,
        };
        let buf = build_tree_chunk(
            row,
            UVec2::splat(CHUNK),
            &flat_field(),
            &VegSpeciesTable::default(),
            &mut scratch,
            GrowBand::of(thin_keep_fraction(px)),
            false,
        );
        (buf, scratch.len())
    }

    #[test]
    fn burn_tick_does_not_change_key_of_unburnt_chunk() {
        let mut r = row(|_| 0);
        let k0 = tree_chunk_key(&r, 0, 7, false);
        r.frame_index = 5;
        assert_eq!(k0, tree_chunk_key(&r, 0, 7, false), "no burn: frame tick is ignored");
        r.burn_active = true;
        let a = tree_chunk_key(&r, 0, 7, false);
        r.frame_index = 8;
        assert_ne!(a, tree_chunk_key(&r, 0, 7, false), "burning chunk animates");
    }

    #[test]
    fn tree_rebuild_measure_is_cleared_each_frame() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<TreeMaterial>>()
            .init_resource::<VegSpeciesTable>()
            .init_resource::<PixelWorldMeasure>()
            .insert_resource(super::super::PixelWorldCulling { trees: true, fire: true })
            .insert_resource(WorldPresentationMode {
                kind: crate::gui::WorldPresentationKind::PixelWorld3D,
            })
            .insert_resource(PixelWorldCameraFrame {
                active: true,
                px_per_tile: 14.0,
                ground_max: Vec2::splat(CHUNK as f32),
                ..default()
            })
            .insert_resource(flat_field())
            .insert_resource(VegetationExtractFrame {
                rows: vec![row(|_| 0)],
                ..default()
            })
            .add_systems(Update, sync_pixel_world_trees);

        let assert_clear = |app: &App| {
            let measure = app.world().resource::<PixelWorldMeasure>();
            assert_eq!(measure.tree_rebuild_chunks_frame, 0);
            assert_eq!(measure.tree_rebuild_ms_frame, 0.0);
        };

        app.update();
        let measure = app.world().resource::<PixelWorldMeasure>();
        assert_eq!(measure.tree_rebuild_chunks_frame, 1);
        assert!(measure.tree_rebuild_ms_frame > 0.0);

        app.update();
        assert_clear(&app);

        app.world_mut().resource_mut::<VegetationExtractFrame>().rows[0].cells_rev += 1;
        app.update();
        assert_eq!(app.world().resource::<PixelWorldMeasure>().tree_rebuild_chunks_frame, 1);

        let veg = app.world_mut().remove_resource::<VegetationExtractFrame>().unwrap();
        app.update();
        assert_clear(&app);

        app.world_mut().insert_resource(veg);
        app.world_mut().resource_mut::<VegetationExtractFrame>().rows[0].cells_rev += 1;
        app.update();
        assert_eq!(app.world().resource::<PixelWorldMeasure>().tree_rebuild_chunks_frame, 1);

        app.world_mut().resource_mut::<PixelWorldCameraFrame>().active = false;
        app.update();
        assert_clear(&app);
    }

    #[test]
    fn chunk_rebuild_keeps_entity_and_mesh_handle() {
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        let material = Handle::<TreeMaterial>::default();
        let table = VegSpeciesTable::default();
        let r = row(|_| 0);
        let mut scratch = Vec::new();
        let field = flat_field();
        let mut publish = |world: &mut World, prev: Option<TreeChunkSlot>, key: u64| {
            let buf = build_tree_chunk(&r, UVec2::splat(CHUNK), &field, &table, &mut scratch, GrowBand(1), false);
            let mut meshes = world.remove_resource::<Assets<Mesh>>().unwrap();
            let mut queue = bevy::ecs::world::CommandQueue::default();
            let slot = {
                let mut commands = Commands::new(&mut queue, world);
                publish_tree_chunk(&mut commands, &mut meshes, &material, prev, buf, (key, GrowBand(1)))
            };
            queue.apply(world);
            world.insert_resource(meshes);
            slot
        };
        let first = publish(&mut world, None, 1);
        let (e, h) = (first.entity, first.mesh.clone().unwrap());
        let second = publish(&mut world, Some(first), 2);
        assert_eq!(second.entity, e, "entity is reused");
        assert_eq!(second.mesh.as_ref().unwrap().id(), h.id(), "mesh asset replaced in place");
        assert_eq!(second.key, 2);
        assert_eq!(world.resource::<Assets<Mesh>>().len(), 1, "no orphaned mesh assets");
        assert!(world.get_entity(e).is_ok());
    }

    #[test]
    fn voxel_and_tactical_place_the_same_plants() {
        let r = row(|_| 0);
        let (buf, n) = build(&r, VegLod::Fine);
        assert!(n > 100 && !buf.is_empty());
        let (flat, _, _) = build_vegetation_geometry(
            std::slice::from_ref(&r),
            UVec2::splat(CHUNK),
            VegLod::Fine,
            None,
            &VegSpeciesTable::default(),
        );
        assert_eq!(flat.symbols, n, "one sampler: same site count in both views");
    }

    #[test]
    fn species_changes_shape_not_placement() {
        let t = VegSpeciesTable::default();
        let spruce = t.species.iter().position(|s| s.id == "spruce").unwrap() as u8;
        let oak = t.species.iter().position(|s| s.id == "oak").unwrap() as u8;
        let (b_oak, n_oak) = build(&row(|_| oak), VegLod::Fine);
        let (b_spruce, n_spruce) = build(&row(|_| spruce), VegLod::Fine);
        assert_eq!(n_oak, n_spruce);
        // GPU-C: Fine band = trunk quad + crown quad(s) as axis-aligned rects (4 verts each).
        assert!(b_oak.positions.len() >= n_oak * 4);
        assert!(b_spruce.positions.len() >= n_spruce * 4);
        assert_eq!(b_oak.positions.len() % 4, 0);
        assert_eq!(b_spruce.positions.len() % 4, 0);
        // Spruce is taller than oak: its highest vertex is higher.
        let top = |b: &MeshBuf| b.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(top(&b_spruce) > top(&b_oak));
    }

    #[test]
    fn mixed_stand_builds_both_shapes_deterministically() {
        let r = row(|x| if x < 16 { 0 } else { 2 });
        let (a, _) = build(&r, VegLod::Fine);
        let (b, _) = build(&r, VegLod::Fine);
        assert_eq!(a.positions, b.positions);
        let (oak, _) = build(&row(|_| 0), VegLod::Fine);
        let (spruce, _) = build(&row(|_| 2), VegLod::Fine);
        assert!(a.positions.len() > oak.positions.len() && a.positions.len() < spruce.positions.len());
    }

    #[test]
    fn coarse_band_keeps_trunks_and_species_tiers() {
        let (fine, nf) = build(&row(|_| 2), VegLod::Fine);
        let (tree, nt) = build(&row(|_| 2), VegLod::Tree);
        assert!(nf > nt && !tree.is_empty());
        // Both bands: trunk box + four spruce tiers per plant (20 verts a box).
        assert_eq!(tree.positions.len(), nt * 5 * 20);
        assert_eq!(fine.positions.len(), nf * 5 * 20);
    }

    fn stage_instance(cover: Cover, rand: f32) -> VegInstance {
        VegInstance { pos: Vec2::new(8.5, 8.5), cover, species: 2, rand, riparian: false, burn_phase: 0 }
    }

    const STAGES: [Cover; 8] = [
        Cover::Grass,
        Cover::Shrub,
        Cover::YoungForest,
        Cover::OldGrowth,
        Cover::Burning,
        Cover::Burnt,
        Cover::Dead,
        Cover::Regrowth,
    ];

    fn one(cover: Cover, rand: f32, step: u32) -> MeshBuf {
        let mut b = MeshBuf::default();
        push_tree(&mut b, &VegSpeciesTable::default(), &stage_instance(cover, rand), 0.0, crown_scale(1.0 / (step * step) as f32), false);
        b
    }

    fn height(b: &MeshBuf) -> f32 {
        b.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max)
    }

    #[test]
    fn every_stage_draws_at_every_band_deterministically_with_variation() {
        for cover in STAGES {
            for step in [1, 2, 4, 8] {
                let (a, b) = (one(cover, 0.3, step), one(cover, 0.3, step));
                assert!(!a.is_empty(), "{cover:?} step {step} draws");
                assert_eq!(a.positions, b.positions, "{cover:?} deterministic");
                assert!(height(&one(cover, 0.05, step)) != height(&one(cover, 0.95, step)), "{cover:?} size varies");
            }
        }
        // Tree stages carry a trunk below the crown at the coarsest band too: more than one box.
        for cover in [Cover::YoungForest, Cover::OldGrowth, Cover::Burning, Cover::Burnt, Cover::Dead] {
            assert!(one(cover, 0.5, 8).positions.len() > 20, "{cover:?} has trunk + more");
        }
    }

    /// A fallen flood-killed tree lies on the ground (well below a standing snag of the same
    /// species) and is drawn longer than it is tall; neither carries a crown.
    #[test]
    fn fallen_dead_tree_lies_low_standing_snag_stays_tall() {
        let rands: Vec<f32> = (0..200).map(|k| (k as f32 + 0.5) / 200.0).collect();
        let fallen = *rands.iter().find(|r| DeadTreeLook::of(**r).fallen).unwrap();
        let standing = *rands.iter().find(|r| !DeadTreeLook::of(**r).fallen).unwrap();
        let (f, s) = (one(Cover::Dead, fallen, 1), one(Cover::Dead, standing, 1));
        assert!(height(&f) < 0.5 * height(&s), "fallen {} vs standing {}", height(&f), height(&s));
        let span = |b: &MeshBuf, axis: usize| {
            let v = b.positions.iter().map(|p| p[axis]);
            v.clone().fold(f32::MIN, f32::max) - v.fold(f32::MAX, f32::min)
        };
        assert!(span(&f, 0).max(span(&f, 2)) > 2.0 * height(&f), "log is long and low");
    }

    #[test]
    fn destroy_t2_1_site_tiles_skip_destroyed_mask() {
        use crate::render::pixel_world::{DestructionMaskBook, MASK_DESTROYED};

        let mut book = DestructionMaskBook::default();
        book.ensure_size(8, 8);
        book.mark_tile(2, 3, MASK_DESTROYED);
        let keep = |t: IVec2| book.cell(t.x, t.y) < MASK_DESTROYED;
        assert!(keep(IVec2::new(0, 0)));
        assert!(!keep(IVec2::new(2, 3)));
    }

    #[test]
    fn reduced_motion_holds_voxel_flames() {
        let flames = |phase: u8, still: bool| {
            let mut inst = stage_instance(Cover::Burning, 0.3);
            inst.burn_phase = phase;
            let mut b = MeshBuf::default();
            push_tree(&mut b, &VegSpeciesTable::default(), &inst, 0.0, 1.0, still);
            b.positions
        };
        assert_ne!(flames(0, false), flames(1, false), "off: flames flicker");
        assert_eq!(flames(0, true), flames(1, true), "on: flames hold");
        assert_eq!(flames(1, true), flames(0, false), "held at full height");

        let mut r = row(|_| 0);
        r.burn_active = true;
        let held = tree_chunk_key(&r, 0, 7, true);
        assert_ne!(held, tree_chunk_key(&r, 0, 7, false), "toggling rebuilds");
        r.frame_index = 8;
        assert_eq!(held, tree_chunk_key(&r, 0, 7, true), "no rebuild on the burn clock");
    }

    #[test]
    fn unchanged_sites_keep_the_published_pick_boxes() {
        use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, SiteId};

        let mut app = App::new();
        app.insert_resource(WorldPresentationMode {
            kind: crate::gui::WorldPresentationKind::PixelWorld3D,
        })
        .insert_resource(PixelWorldCameraFrame {
            active: true,
            px_per_tile: 14.0,
            ..default()
        })
        .insert_resource(flat_field())
        .init_resource::<PixelWorldSitePickBoxes>()
        .add_systems(Update, publish_pixel_world_site_pick_boxes);
        app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId::UNASSIGNED,
                origin: BuildSiteTile { x: 2, z: 3 },
                footprint: FootprintTiles { width: 1, depth: 1 },
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
            ConstructionSite {
                site_id: 1,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::UnderConstruction,
                operational_readiness: 0.0,
            },
            SiteFootprint {
                tiles: vec![IVec2::new(2, 3)],
                layer: LayerType::Surface,
            },
            crate::construction::SiteStageProgress { progress: 0.10, substep: None },
        ));

        app.update();
        let first = app.world().resource::<PixelWorldSitePickBoxes>().0.clone();
        assert_eq!(first.len(), 1);
        app.update();
        assert_eq!(app.world().resource::<PixelWorldSitePickBoxes>().0, first);

        let mut stage = app.world_mut().query::<&mut crate::construction::SiteStageProgress>();
        stage.single_mut(app.world_mut()).unwrap().progress = 0.14;
        app.update();
        assert_eq!(
            app.world().resource::<PixelWorldSitePickBoxes>().0,
            first,
            "progress inside the same 5% step must not rebuild pick boxes"
        );

        let mut stage = app.world_mut().query::<&mut crate::construction::SiteStageProgress>();
        stage.single_mut(app.world_mut()).unwrap().progress = 0.80;
        app.update();
        let raised = app.world().resource::<PixelWorldSitePickBoxes>().0.clone();
        assert_eq!(raised.len(), 1);
        assert!(raised[0].hi > first[0].hi, "a higher build stage raises the pick box");
    }

    #[test]
    fn damage_rebuilds_only_the_section_and_its_halo() {
        let tiles = vec![IVec2::new(0, 0), IVec2::new(7, 0), IVec2::new(8, 0), IVec2::new(20, 0)];
        let intact = vec![1.0, 1.0, 1.0, 1.0];
        let near = vec![1.0, 0.4, 1.0, 1.0];
        let halo = vec![1.0, 1.0, 0.4, 1.0];
        let far = vec![1.0, 1.0, 1.0, 0.4];
        let chunk = site_chunk(IVec2::ZERO);
        let mut cached = CachedSiteMesh::default();
        refresh_damage_stamp(&mut cached, &tiles, Some(&intact));
        let base = cached.damage_keys.get(&chunk).copied().unwrap_or(0);
        refresh_damage_stamp(&mut cached, &tiles, Some(&near));
        assert_ne!(cached.damage_keys.get(&chunk).copied().unwrap_or(0), base);
        refresh_damage_stamp(&mut cached, &tiles, Some(&intact));
        refresh_damage_stamp(&mut cached, &tiles, Some(&halo));
        assert_ne!(
            cached.damage_keys.get(&chunk).copied().unwrap_or(0),
            base,
            "a neighbour section still changes the shared wall"
        );
        refresh_damage_stamp(&mut cached, &tiles, Some(&intact));
        refresh_damage_stamp(&mut cached, &tiles, Some(&far));
        assert_eq!(cached.damage_keys.get(&chunk).copied().unwrap_or(0), base);
        let _ = chunk_damage_key(&tiles, Some(&intact), chunk);
    }

    #[test]
    fn night_glow_is_a_draw_light_not_a_mesh_key() {
        let day = crate::render::window_glow_alpha(0.10, true, SiteConstructionPhase::Operational);
        let night = crate::render::window_glow_alpha(0.80, true, SiteConstructionPhase::Operational);
        assert_eq!(day, 0.0);
        assert!(night > 0.0);
        let tag_day = super::super::site_submit::site_light_tag(0, 1.0, day);
        let tag_night = super::super::site_submit::site_light_tag(0, 1.0, night);
        assert_ne!(tag_day, tag_night, "glow travels in the light tag");
    }
}

#[cfg(test)]
mod op1_pick_tests {
    use super::{ray_hit_site_boxes, SitePickBox};
    use bevy::prelude::*;

    /// OP-1: an oblique click ray over a dam (box standing above a river) hits the dam, inside its
    /// footprint — the ground-only ray used to pass over it and land on the water behind.
    #[test]
    fn op1_oblique_ray_hits_dam_box() {
        let dam = SitePickBox { min: Vec2::new(154.0, 159.0), max: Vec2::new(166.0, 161.0), lo: 18.0, hi: 36.0 };
        // Eye south of the dam (tile y 140), high up, looking north-down through the dam's face.
        let eye = Vec3::new(160.0, 60.0, -140.0);
        let target = Vec3::new(160.0, 30.0, -160.0);
        let (t, xy) = ray_hit_site_boxes(&[dam], eye, (target - eye).normalize()).expect("hits the dam");
        assert!(t > 0.0);
        assert!(xy.x >= 154.0 && xy.x <= 166.0 && xy.y >= 159.0 && xy.y <= 161.0, "{xy:?}");
        assert!(ray_hit_site_boxes(&[dam], eye, Vec3::new(1.0, -0.1, 0.0).normalize()).is_none());
    }
}

#[cfg(test)]
mod op7_bridge_tests {
    use super::{bridge_deck_span, road_height_at};
    use crate::render::pixel_world::PixelWorldTerrainField;
    use bevy::prelude::*;

    fn canyon() -> PixelWorldTerrainField {
        // 16 wide: banks at 30 on both sides, river cells 6..=9 with bed 5 and water surface 8.
        let mut f = PixelWorldTerrainField::default();
        f.width = 16;
        f.height = 4;
        f.ground = (0..64).map(|i| if (6..=9).contains(&(i % 16)) { 5.0 } else { 30.0 }).collect();
        f.water = (0..64).map(|i| if (6..=9).contains(&(i % 16)) { 8.0 } else { f32::NEG_INFINITY }).collect();
        f.class = vec![Default::default(); 64];
        f
    }

    /// OP-7: a road over the river becomes a deck at bank height, not a ribbon into the riverbed.
    #[test]
    fn op7_water_crossing_is_a_level_deck() {
        let f = canyon();
        let span = bridge_deck_span(&f, Vec2::new(1.5, 1.5), Vec2::new(14.5, 1.5)).expect("crosses water");
        let p = span.profile;
        assert!(p.top >= 30.0, "deck at bank height: {}", p.top);
        assert!(p.height(0.5) >= 30.0, "span over the river level with the banks");
        assert!(bridge_deck_span(&f, Vec2::new(0.5, 1.5), Vec2::new(4.5, 1.5)).is_none(), "dry road drapes");
    }

    /// A bridge the flood brought down lies broken on the riverbed under the water: no wreck
    /// stands up to the surface across the river (that drew a pale wall over a drowned crossing).
    #[test]
    fn a_fallen_bridge_lies_under_the_flood_not_up_to_its_surface() {
        use crate::construction::bridges::{bridge_sections, BridgeRecord};
        use crate::infrastructure::bridge_types::BridgeType;
        let mut f = canyon();
        let (a, b) = (Vec2::new(1.5, 1.5), Vec2::new(14.5, 1.5));
        let span = bridge_deck_span(&f, a, b).expect("crosses water");
        // The flood rises over the deck (banks 30, deck ~30, water 40).
        f.water = (0..64).map(|i| if (6..=9).contains(&(i % 16)) { 40.0 } else { f32::NEG_INFINITY }).collect();
        let len_m = span.a.distance(span.b) * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let mut sections = bridge_sections(BridgeType::PrestressedConcrete, len_m);
        for s in &mut sections {
            s.fallen = true;
            s.integrity = 0.0;
        }
        let rec = BridgeRecord {
            segment_id: 1,
            a: span.a,
            b: span.b,
            bridge_type: BridgeType::PrestressedConcrete,
            deck_m: 30.0,
            sections,
            overtopped: true,
            peak_load: 0.0,
            rail: false,
            is_overpass: false,
        };
        let mut buf = super::MeshBuf::default();
        super::push_bridge_model(&mut buf, &f, span.a, span.b, Vec2::new(0.0, 0.3), &span.profile, Some(&rec));
        assert!(!buf.positions.is_empty(), "the wreck is drawn");
        // Over the river cells (x 6..10): everything under the water surface (y = height).
        let over_river: Vec<f32> = buf.positions.iter().filter(|p| p[0] > 6.2 && p[0] < 9.8).map(|p| p[1]).collect();
        assert!(!over_river.is_empty(), "wreck pieces lie in the river");
        let top = over_river.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(top < 40.0 - 0.01, "wreck top {top} stays under the water at 40");
        assert!(top < 5.0 + 3.0, "wreck lies low on the bed (5): {top}");
    }

    /// Road and deck meet: each deck end sits at the draped road height at that point (no step).
    #[test]
    fn deck_ends_meet_the_draped_road() {
        // Low banks (ground 1) over a wide river (bed 0, water 0.8): the span must lift above the
        // banks, and the ends must still come down to the road.
        let mut f = PixelWorldTerrainField::default();
        f.width = 40;
        f.height = 4;
        let wet = |i: usize| (16..=23).contains(&(i % 40));
        f.ground = (0..160).map(|i| if wet(i) { 0.0 } else { 1.0 }).collect();
        f.water = (0..160).map(|i| if wet(i) { 0.8 } else { f32::NEG_INFINITY }).collect();
        f.class = vec![Default::default(); 160];
        let (a, b) = (Vec2::new(0.5, 1.5), Vec2::new(39.5, 1.5));
        let span = bridge_deck_span(&f, a, b).expect("crosses water");
        let p = span.profile;
        for (end, h) in [(span.a, p.ha), (span.b, p.hb)] {
            let road = road_height_at(&f, end);
            assert!((h - road).abs() < 1e-4, "deck end {h} vs road {road} at {end}");
        }
        assert!(span.a.x > a.x && span.b.x < b.x, "dry approach stays road: {span:?}");
        assert!(span.a.x < 16.0 && span.b.x > 24.0, "deck covers the river: {span:?}");
        assert!(p.top > 1.0 + 0.5, "span clears the water: {}", p.top);
        // Over the whole river the deck is above the water.
        for k in 0..=20 {
            let x = 16.0 + 8.0 * k as f32 / 20.0;
            let t = (x - span.a.x) / (span.b.x - span.a.x);
            assert!(p.height(t) > 0.8, "deck above water at x={x}: {}", p.height(t));
        }
    }
}

#[cfg(test)]
mod whole_deck_tests {
    use super::{bridge_decks, committed_decks, road_height_at, DeckPiece, RoadHeights};
    use crate::construction::bridges::{bridge_sections, BridgeBook, BridgeRecord};
    use crate::infrastructure::bridge_types::BridgeType;
    use crate::render::pixel_world::PixelWorldTerrainField;
    use bevy::prelude::*;

    /// Low banks, a river over cells 16..=23, and a bridge over it from 15 to 25.
    fn river(kind: BridgeType) -> (PixelWorldTerrainField, BridgeBook) {
        let mut f = PixelWorldTerrainField::default();
        f.width = 40;
        f.height = 4;
        f.units_per_metre = 1.0;
        let wet = |i: usize| (16..=23).contains(&(i % 40));
        f.ground = (0..160).map(|i| if wet(i) { 0.0 } else { 1.0 }).collect();
        f.water = (0..160).map(|i| if wet(i) { 0.8 } else { f32::NEG_INFINITY }).collect();
        f.class = vec![Default::default(); 160];
        let rec = BridgeRecord {
            segment_id: 1,
            a: Vec2::new(15.0, 1.5),
            b: Vec2::new(25.0, 1.5),
            bridge_type: kind,
            deck_m: 4.0,
            sections: bridge_sections(kind, 160.0),
            overtopped: false,
            peak_load: 0.0,
            rail: false,
            is_overpass: false,
        };
        let mut book = BridgeBook::default();
        book.bridges.push(rec);
        (f, book)
    }

    fn pieces_of(xs: &[f32], f: &PixelWorldTerrainField, book: &BridgeBook) -> Vec<Vec<DeckPiece>> {
        let road: Vec<_> = xs.windows(2).map(|w| (Vec2::new(w[0], 1.5), Vec2::new(w[1], 1.5))).collect();
        let whole = bridge_decks(f, Some(book), &road, &mut RoadHeights::new(f, false));
        road.iter().map(|(a, b)| committed_decks(f, Some(book), &whole, *a, *b)).collect()
    }

    /// Dam scene, 2026-12-22: decks over several road pieces sagged and humped, one hump a piece.
    #[test]
    fn a_deck_over_several_road_pieces_rises_once_and_meets_both_banks() {
        let (f, book) = river(BridgeType::Bailey);
        for xs in [vec![2.5, 8.5, 13.5, 17.5, 20.5, 23.5, 27.5, 37.5], vec![37.5, 23.5, 20.5, 17.5, 2.5]] {
            let pieces = pieces_of(&xs, &f, &book);
            let mut deck: Vec<(f32, f32)> = Vec::new();
            for (w, on) in xs.windows(2).zip(&pieces) {
                let under = w[0].max(w[1]) > 15.0 && w[0].min(w[1]) < 25.0;
                assert!(!under || on.len() == 1 && on[0].bridge == Some(0), "piece {w:?} is on the bridge");
                for s in on.iter().map(|p| p.span) {
                    deck.extend((0..=20).map(|k| k as f32 / 20.0).map(|t| (s.a.lerp(s.b, t).x, s.profile.height(t))));
                }
            }
            let (first, last) = (deck[0], deck[deck.len() - 1]);
            for (x, h) in [first, last] {
                assert!((h - road_height_at(&f, Vec2::new(x, 1.5))).abs() < 1e-3, "step at {x}");
            }
            // Up, level, down: once it goes down it never rises again. No jump between pieces.
            let mut falling = false;
            for w in deck.windows(2) {
                let dh = w[1].1 - w[0].1;
                assert!(dh.abs() < 1.0, "step at {:?}", w[0]);
                falling |= dh < -1e-3;
                assert!(!(falling && dh > 1e-3), "a second hump at {:?}", w[1]);
            }
            assert!(deck.iter().filter(|(x, _)| (15.0..=25.0).contains(x)).all(|(_, h)| (h - 4.0).abs() < 1e-3));
        }
    }

    /// Dam breach, 2026-12-24: flooded roads were drawn as a row of humped bridges.
    #[test]
    fn a_flooded_road_beside_the_bridge_gets_no_deck() {
        let (mut f, book) = river(BridgeType::Bailey);
        f.water.fill(6.0);
        let pieces = pieces_of(&[0.5, 5.0, 10.0, 30.0, 37.5], &f, &book);
        assert_eq!(pieces.iter().map(Vec::len).collect::<Vec<_>>(), [0, 0, 1, 0]);
    }

    /// A pontoon rides the water, with its ramps down from the shore, as one deck over two pieces.
    #[test]
    fn a_floating_deck_lies_low_on_the_water_from_shore_to_shore() {
        let (f, book) = river(BridgeType::Pontoon);
        let pieces = pieces_of(&[2.5, 19.5, 37.5], &f, &book);
        let (near, far) = (pieces[0][0].span, pieces[1][0].span);
        assert!((near.profile.height(1.0) - far.profile.height(0.0)).abs() < 1e-3, "one deck");
        assert!((near.profile.height(1.0) - 1.3).abs() < 1e-3, "{}", near.profile.height(1.0));
        assert!((near.profile.height(0.0) - road_height_at(&f, near.a)).abs() < 1e-3);
    }
}

#[cfg(test)]
mod dw3_dam_column_tests {
    use super::{build_site, power_building_look, MeshBuf, PowerBuildingLook, PowerLightState, SiteDetail};
    use crate::render::pixel_world::PixelWorldTerrainField;
    use crate::strategic::*;
    use bevy::prelude::*;

    #[test]
    fn windows_follow_supply_and_surviving_exterior_faces() {
        let mut field = PixelWorldTerrainField::default();
        field.width = 2;
        field.height = 1;
        field.ground = vec![100.0; 2];
        field.water = vec![f32::NEG_INFINITY; 2];
        field.class = vec![Default::default(); 2];
        let site = ConstructionSite {
            site_id: 1, owner: Entity::PLACEHOLDER, archetype: SiteArchetype::CivilHousing,
            phase: SiteConstructionPhase::Operational, operational_readiness: 1.0,
        };
        let planned = PlannedSite {
            site_id: SiteId::UNASSIGNED, origin: BuildSiteTile { x: 0, z: 0 },
            footprint: FootprintTiles { width: 2, depth: 1 }, archetype: site.archetype,
            layer: LayerType::Surface, catalog_id: None, placement: None,
        };
        let fp = SiteFootprint { tiles: vec![IVec2::ZERO, IVec2::X], layer: LayerType::Surface };
        let draw = |supply, night| {
            let mut buf = MeshBuf::default();
            build_site(None, None, &mut buf, &planned, &site, 1.0, &fp, &field, None, &Default::default(), Some(&[1.0, 0.0]), night, supply, SiteDetail::Carved, None, &[], true, None, None, None, None);
            buf
        };
        let lit = draw(PowerLightState::Powered, 1.0);
        let short = draw(PowerLightState::Short, 1.0);
        let dark = draw(PowerLightState::Unpowered, 1.0).colors.len();
        assert_eq!(draw(PowerLightState::Powered, 0.0).colors.len(), dark);
        assert_eq!(lit.colors.len(), dark + 16);
        assert_eq!(lit.positions, short.positions);
        for i in dark..lit.colors.len() {
            let [x, y, z] = lit.positions[i];
            assert!(x < 0.0 || x > 1.0 || z > 0.0 || z < -1.0);
            assert!(y > 100.0 && y < 101.8);
            assert_eq!(short.colors[i][0], lit.colors[i][0] * 0.35);
        }
    }

    /// A finished site replaces the mesh of the site under construction. Each redraw must carry a
    /// new section revision, or the first mesh drawn stays on screen through zoom, power and build changes.
    #[test]
    fn a_changed_look_replaces_the_shown_section_mesh() {
        use super::{apply_site_mesh, sync_pixel_world_sites, PixelWorldSiteLayer, SiteMaterial};
        let mut field = PixelWorldTerrainField::default();
        field.width = 2;
        field.height = 1;
        field.ground = vec![100.0; 2];
        field.water = vec![f32::NEG_INFINITY; 2];
        field.class = vec![Default::default(); 2];
        field.ground_revision = 1;
        field.revision = 1;
        assert!(field.is_ready());
        let mut app = App::new();
        app.insert_resource(field)
            .insert_resource(crate::render::pixel_world::PixelWorldCameraFrame {
                active: true, px_per_tile: 32.0, ..Default::default()
            })
            .insert_resource(crate::gui::WorldPresentationMode {
                kind: crate::gui::WorldPresentationKind::PixelWorld3D,
            })
            .init_resource::<super::BuildingPowerLights>()
            .init_resource::<super::ProceduralModuleSceneCatalog>()
            .init_resource::<super::ProceduralModuleRegistry>()
            .init_resource::<super::PixelWorldSiteDrawBook>()
            .init_resource::<super::PixelWorldMeasure>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<SiteMaterial>>()
            .add_systems(Update, (sync_pixel_world_sites, apply_site_mesh).chain());
        let site = app.world_mut().spawn((
            ConstructionSite {
                site_id: 1, owner: Entity::PLACEHOLDER, archetype: SiteArchetype::CivilHousing,
                phase: SiteConstructionPhase::UnderConstruction, operational_readiness: 0.0,
            },
            PlannedSite {
                site_id: SiteId::UNASSIGNED, origin: BuildSiteTile { x: 0, z: 0 },
                footprint: FootprintTiles { width: 2, depth: 1 }, archetype: SiteArchetype::CivilHousing,
                layer: LayerType::Surface, catalog_id: None, placement: None,
            },
            SiteFootprint { tiles: vec![IVec2::ZERO, IVec2::X], layer: LayerType::Surface },
        )).id();
        let shown = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            let mesh = world.query_filtered::<&Mesh3d, With<PixelWorldSiteLayer>>().single(world).unwrap().0.clone();
            let mesh = world.resource::<Assets<Mesh>>().get(&mesh).unwrap();
            let top = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap()
                .iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
            top
        };
        let started = shown(&mut app);
        app.world_mut().get_mut::<ConstructionSite>(site).unwrap().phase = SiteConstructionPhase::Operational;
        let finished = shown(&mut app);
        assert!(finished > started, "started {started}, finished {finished}");
    }

    /// DW-3: a broken dam column is drawn lower than the intact ones (visible notch).
    #[test]
    fn dw3_broken_dam_column_draws_a_notch() {
        let mut f = PixelWorldTerrainField::default();
        f.width = 8;
        f.height = 4;
        f.ground = vec![10.0; 32];
        f.water = vec![f32::NEG_INFINITY; 32];
        f.class = vec![Default::default(); 32];
        let tiles: Vec<IVec2> = (0..6).map(|x| IVec2::new(x, 1)).collect();
        let site = ConstructionSite {
            site_id: 1,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        };
        let planned = PlannedSite {
            site_id: SiteId::UNASSIGNED,
            origin: BuildSiteTile { x: 0, z: 1 },
            footprint: FootprintTiles { width: 6, depth: 1 },
            archetype: SiteArchetype::Dam,
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
        };
        let fp = SiteFootprint { tiles: tiles.clone(), layer: LayerType::Surface };
        let top_over = |fracs: Option<&[f32]>, x: f32| {
            let mut buf = MeshBuf::default();
            build_site(None, None, &mut buf, &planned, &site, 0.0, &fp, &f, None, &Default::default(), fracs, 0.0, PowerLightState::Powered, SiteDetail::Carved, None, &[], true, None, None, None, None);
            buf.positions
                .iter()
                .filter(|p| p[0] > x + 0.1 && p[0] < x + 0.9 || (p[0] - x).abs() < 1e-4 || (p[0] - x - 1.0).abs() < 1e-4)
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        let intact = top_over(None, 2.0);
        // Up-facing tops wholly inside column x=2.
        let tops_in_2 = |fracs: &[f32]| -> Vec<f32> {
            let mut buf = MeshBuf::default();
            build_site(None, None, &mut buf, &planned, &site, 0.0, &fp, &f, None, &Default::default(), Some(fracs), 0.0, PowerLightState::Powered, SiteDetail::Carved, None, &[], true, None, None, None, None);
            buf.positions
                .chunks(4)
                .zip(buf.normals.chunks(4))
                .filter(|(q, n)| n[0][1] > 0.9 && q.iter().all(|p| p[0] >= 2.0 - 1e-4 && p[0] <= 3.0 + 1e-4))
                .map(|(q, _)| q[0][1])
                .collect()
        };
        // Broken: jagged blocks, all below the intact top, not one flat height.
        let broken = tops_in_2(&[1.0, 1.0, 0.3, 1.0, 1.0, 1.0]);
        assert!(broken.len() >= 4, "four broken blocks: {broken:?}");
        assert!(broken.iter().all(|h| *h < intact - 0.5), "notch {broken:?} vs intact {intact}");
        let (lo_b, hi_b) = broken.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), h| (a.min(*h), b.max(*h)));
        assert!(hi_b - lo_b > 0.05, "jagged, not flat: {broken:?}");
        // Gone: nothing stands on the column.
        assert!(tops_in_2(&[1.0, 1.0, 0.0, 1.0, 1.0, 1.0]).is_empty(), "a gone column draws nothing");
    }

    #[test]
    fn power_catalog_picks_distinct_looks() {
        assert_eq!(
            power_building_look(Some("grid_distribution_transformer")),
            PowerBuildingLook::Transformer
        );
        assert_eq!(
            power_building_look(Some("grid_substation")),
            PowerBuildingLook::Substation
        );
        assert_eq!(
            power_building_look(Some("nuclear_plant_pwr")),
            PowerBuildingLook::Nuclear
        );
        assert_eq!(
            power_building_look(Some("dam_embankment_hydro_v1")),
            PowerBuildingLook::Hydro
        );
        assert_eq!(
            power_building_look(Some("coal_plant_main")),
            PowerBuildingLook::Thermal
        );
    }
}

#[cfg(test)]
mod sei2_package_height_tests {
    use super::{
        site_vertical_extent, site_vertical_extent_with_floors, tallest_package_floors,
        PACKAGE_FLOORS_MAX,
    };
    use crate::render::pixel_world::studio_package::{Bay, StudioPackage};
    use crate::render::pixel_world::PixelWorldTerrainField;
    use crate::strategic::*;
    use bevy::prelude::*;
    use std::collections::BTreeMap;

    fn field(w: u32, h: u32) -> PixelWorldTerrainField {
        let mut f = PixelWorldTerrainField::default();
        f.width = w;
        f.height = h;
        f.ground = vec![0.0; (w * h) as usize];
        f.water = vec![f32::NEG_INFINITY; (w * h) as usize];
        f.class = vec![Default::default(); (w * h) as usize];
        f.units_per_metre = 1.0 / 16.0;
        f
    }

    fn planned() -> PlannedSite {
        PlannedSite {
            site_id: SiteId::UNASSIGNED,
            origin: BuildSiteTile { x: 0, z: 0 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            archetype: SiteArchetype::CivilHousing,
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
        }
    }

    fn site() -> ConstructionSite {
        ConstructionSite {
            site_id: 1,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::CivilHousing,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    fn bay(x: u32, y: u32, column: u32, floors: u32) -> Bay {
        Bay {
            x,
            y,
            floors,
            column,
            entrance_face: None,
            door_hint: None,
            _bay_in_tile: [x % 4, y % 4],
            prop_hint: None,
        }
    }

    /// 4×4-bay package (one 16 m tile at every quarter turn) with a 12-storey tallest bay.
    fn tall_package() -> StudioPackage {
        let cells = vec![
            bay(0, 0, 0, 1),
            bay(1, 0, 1, 3),
            bay(2, 0, 2, 5),
            bay(3, 0, 3, 12),
            bay(0, 1, 4, 1),
            bay(1, 1, 5, 1),
            bay(2, 1, 6, 2),
            bay(3, 1, 7, 1),
            bay(0, 2, 8, 1),
            bay(1, 2, 9, 1),
            bay(2, 2, 10, 4),
            bay(3, 2, 11, 1),
            bay(0, 3, 12, 1),
            bay(1, 3, 13, 1),
            bay(2, 3, 14, 1),
            bay(3, 3, 15, 1),
        ];
        StudioPackage {
            bays: serde_json::Value::Null,
            cells,
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::splat(4), Vec::new()),
            size: UVec2::splat(4),
            masks: std::array::from_fn(|_| image::RgbImage::new(16, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: BTreeMap::new(),
        }
    }

    #[test]
    fn placed_package_extent_uses_authored_storeys_and_caps_at_twelve() {
        let f = field(1, 1);
        let p = planned();
        let s = site();
        let tiles = [IVec2::ZERO];
        let upm = 1.0 / 16.0;
        for (authored, expected_storeys) in [(1u8, 1u8), (5, 5), (12, 12), (99, 12)] {
            let (lo, hi) =
                site_vertical_extent_with_floors(&p, &s, 1.0, tiles.iter(), &f, Some(authored)).unwrap();
            assert!((lo - (-0.4)).abs() < 1e-6, "authored {authored}: lo {lo}");
            let height = hi - 0.0;
            assert!(
                (height - 3.0 * upm * expected_storeys as f32).abs() < 1e-6,
                "authored {authored}: height {height}"
            );
        }
    }

    #[test]
    fn massing_derive_is_unchanged_without_a_package() {
        let f = field(2, 1);
        let p = planned();
        let s = site();
        // Two occupied cells → derive_massing_floors(2, None) = 2; CivilHousing base = 1.8.
        let tiles = [IVec2::ZERO, IVec2::X];
        let (_, hi) = site_vertical_extent(&p, &s, 1.0, tiles.iter(), &f).unwrap();
        assert!((hi - 2.25).abs() < 1e-6, "massing derive height {hi}");
    }

    #[test]
    fn package_tallest_bay_is_rotation_invariant_and_fits_one_tile_at_every_turn() {
        let package = tall_package();
        for turns in 0..4u8 {
            // A 4×4-bay package occupies one 16 m tile at every quarter turn.
            assert!(package.fits(UVec2::ONE, turns), "turn {turns}: package must fit");
        }
        let tallest = tallest_package_floors(&package);
        assert_eq!(tallest, 12);
        assert!(tallest <= PACKAGE_FLOORS_MAX);
        let f = field(1, 1);
        let (_, hi) = site_vertical_extent_with_floors(
            &planned(), &site(), 1.0, [IVec2::ZERO].iter(), &f, Some(tallest),
        ).unwrap();
        assert!((hi - 3.0 * (1.0 / 16.0) * 12.0).abs() < 1e-6, "12-storey height {hi}");
    }
}

#[cfg(test)]
mod road_over_water_tests {
    use super::{drape, road_height_at, PathLayerState, PATH_LIFT, ROAD_OVER_SHEET, ROAD_SHEET_REBUILD_DRIFT};
    use crate::render::pixel_world::water_gpu::{WaterSheetBound, LIFT};
    use crate::render::pixel_world::PixelWorldTerrainField;
    use bevy::prelude::*;

    /// 40×12 valley: banks at 2, a sloping river (cols 16..=23, bed 0) whose surface falls from
    /// 1.4 to 0.6 along x, plus a dry flood plain at 0.5 next to it (cols 24..=27).
    fn valley() -> PixelWorldTerrainField {
        let (w, h) = (40u32, 12u32);
        let n = (w * h) as usize;
        let mut f = PixelWorldTerrainField::default();
        f.width = w;
        f.height = h;
        f.units_per_metre = 1.0 / 16.0;
        let wet = |x: u32| (16..=23).contains(&x);
        f.ground = (0..n).map(|i| match i as u32 % w { x if wet(x) => 0.0, 24..=27 => 0.5, _ => 2.0 }).collect();
        f.water = (0..n)
            .map(|i| {
                let x = i as u32 % w;
                if wet(x) { 1.4 - 0.1 * (x - 16) as f32 } else { f32::NEG_INFINITY }
            })
            .collect();
        f.class = vec![Default::default(); n];
        f.min_h = 0.0;
        f.max_h = 2.0;
        f
    }

    /// Highest surface the GPU sheet can draw over `p` (mirror of `water_field_3d.wesl`): any
    /// water whose texels the fragment samples there, carried from anywhere in the vertex reach.
    fn sheet_ceiling(f: &PixelWorldTerrainField, p: Vec2) -> Option<f32> {
        let b = WaterSheetBound::of(f);
        let (fx, fy) = (p.x.floor() as i32, p.y.floor() as i32);
        let max_in = |r: i32| {
            (fy - r..=fy + r)
                .flat_map(|y| (fx - r..=fx + r).map(move |x| (x, y)))
                .filter_map(|(x, y)| f.index(x, y))
                .map(|i| f.water[i])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        max_in(b.visible).is_finite().then(|| max_in(b.reach) + b.over)
    }

    /// Under real water the road lies on its bed, covered by the sheet (a flooded road is not a
    /// bridge); on the banks and the flood plain next to it, every point clears the sheet ceiling
    /// by the road clearance (no z-fight with the sheet's edge).
    #[test]
    fn road_height_clears_the_drawn_water_sheet() {
        let f = valley();
        let mut fords = 0;
        let deep = |p: Vec2| {
            f.index(p.x.floor() as i32, p.y.floor() as i32)
                .is_some_and(|i| f.water[i] - f.ground[i] > super::ROAD_SUBMERGED_M * f.units_per_metre)
        };
        for xi in 0..=80 {
            for y in [2.0_f32, 5.5, 6.0, 9.25] {
                let p = Vec2::new(xi as f32 * 0.5, y);
                let road = road_height_at(&f, p);
                assert!(road >= f.surface_max_around(p) + PATH_LIFT - 1e-5, "road under ground at {p}");
                if deep(p) {
                    assert!((road - (f.surface_max_around(p) + PATH_LIFT)).abs() < 1e-5, "flooded road on its bed at {p}");
                    continue;
                }
                if let Some(top) = sheet_ceiling(&f, p) {
                    fords += 1;
                    assert!(road >= top + ROAD_OVER_SHEET - 1e-5, "road {road} under sheet {top} at {p}");
                    assert!(road > top + LIFT, "road {road} vs lifted sheet at {p}");
                }
            }
        }
        assert!(fords > 0, "the valley has drawn water");
        // Far from water the road stays on the ground.
        let dry = Vec2::new(3.5, 5.5);
        assert!((road_height_at(&f, dry) - (2.0 + PATH_LIFT)).abs() < 1e-5);
    }

    /// A ribbon draped across the river stays above the sheet on the dry ground either side (it
    /// goes under where the water is deep: a flooded road, not a bridge).
    #[test]
    fn draped_ribbon_over_water_stays_above_the_sheet() {
        let f = valley();
        let (a, b, n) = (Vec2::new(10.5, 5.5), Vec2::new(30.5, 5.5), Vec2::new(0.0, 0.4));
        let positions: Vec<[f32; 3]> = [a - n, a + n, b + n, b - n].iter().map(|v| [v.x, v.y, 1.0]).collect();
        let buf = drape(&positions, &[[1.0; 4]; 4], &[0, 1, 2, 0, 2, 3], |p| road_height_at(&f, p));
        for tri in buf.indices.chunks_exact(3) {
            let v: Vec<Vec3> = tri.iter().map(|&i| Vec3::from_array(buf.positions[i as usize])).collect();
            for (wa, wb, wc) in [(1.0, 0.0, 0.0), (0.34, 0.33, 0.33), (0.5, 0.5, 0.0), (0.0, 0.5, 0.5)] {
                let p = v[0] * wa + v[1] * wb + v[2] * wc;
                let xy = Vec2::new(p.x, -p.z);
                let (cx, cy) = (xy.x.floor() as i32, xy.y.floor() as i32);
                let dry_round = (cx - 1..=cx + 1).all(|x| f.index(x, cy).is_none_or(|i| !f.water[i].is_finite()));
                if !dry_round {
                    continue;
                }
                if let Some(top) = sheet_ceiling(&f, xy) {
                    assert!(p.y > top, "ribbon {} under sheet {top} at {xy}", p.y);
                }
            }
        }
    }

    /// A ribbon crossing terraces diagonally never dips under the top of any column it passes
    /// over (the z-fighting road on stepped hills): pieces are cut on the grid.
    #[test]
    fn draped_ribbon_over_terraces_never_cuts_a_step() {
        let w = 16u32;
        let n = (w * w) as usize;
        let mut f = PixelWorldTerrainField::default();
        f.width = w;
        f.height = w;
        f.units_per_metre = 1.0 / 16.0;
        f.ground = (0..n).map(|i| ((i as u32 % w) / 2 + (i as u32 / w) / 3) as f32 * 0.3).collect();
        f.water = vec![f32::NEG_INFINITY; n];
        f.class = vec![Default::default(); n];
        f.min_h = 0.0;
        f.max_h = 4.0;
        let (a, b, n) = (Vec2::new(2.3, 1.7), Vec2::new(13.6, 11.2), Vec2::new(-0.25, 0.3));
        let positions: Vec<[f32; 3]> = [a - n, a + n, b + n, b - n].iter().map(|v| [v.x, v.y, 1.0]).collect();
        let buf = drape(&positions, &[[1.0; 4]; 4], &[0, 1, 2, 0, 2, 3], |p| f.surface_max_around(p));
        assert!(!buf.indices.is_empty());
        for tri in buf.indices.chunks_exact(3) {
            let v: Vec<Vec3> = tri.iter().map(|&i| Vec3::from_array(buf.positions[i as usize])).collect();
            for (wa, wb, wc) in [(0.34, 0.33, 0.33), (0.5, 0.5, 0.0), (0.0, 0.5, 0.5), (0.5, 0.0, 0.5), (0.8, 0.1, 0.1)] {
                let p = v[0] * wa + v[1] * wb + v[2] * wc;
                let top = f.surface_at_cell(p.x.floor() as i32, (-p.z).floor() as i32).unwrap_or(0.0);
                assert!(p.y >= top - 1e-4, "ribbon {} under column top {top} at ({}, {})", p.y, p.x, -p.z);
            }
        }
    }

    /// A dry film the CPU field cannot see (depth < WET_DEPTH_M) still draws under the road.
    #[test]
    fn path_lift_clears_a_dry_film() {
        let upm = crate::terrain::world_scale_contract::display_units_per_metre();
        let film = crate::systems::water::WET_DEPTH_M * upm + LIFT;
        assert!(PATH_LIFT > film + 0.01, "PATH_LIFT {PATH_LIFT} vs film sheet {film}");
    }

    /// Water rising under a drawn road re-drapes it before it can reach the road; water elsewhere
    /// or a sub-tolerance wobble does not.
    #[test]
    fn water_drift_under_a_road_rebuilds_the_path_layer() {
        let mut f = valley();
        let mut st = PathLayerState { water_probe: vec![(5 * 40 + 18, f.water[5 * 40 + 18]), (5 * 40 + 3, f32::NEG_INFINITY)], ..default() };
        assert!(!st.water_under_roads_moved(&f), "nothing moved");
        f.water[5 * 40 + 18] += ROAD_SHEET_REBUILD_DRIFT * 0.5;
        f.water_revision += 1;
        assert!(!st.water_under_roads_moved(&f), "wobble under the tolerance");
        f.water[5 * 40 + 18] += ROAD_SHEET_REBUILD_DRIFT;
        f.water_revision += 1;
        assert!(st.water_under_roads_moved(&f), "rise past the tolerance");
        f.water[5 * 40 + 3] = 2.1;
        f.water_revision += 1;
        assert!(st.water_under_roads_moved(&f), "dry road cell flooded");
        assert!(ROAD_SHEET_REBUILD_DRIFT < ROAD_OVER_SHEET, "a road never sinks before its rebuild");
    }
}

#[cfg(test)]
mod wash_block_tests {
    use super::{drape_blocks, WASH_BLOCK_TILES};
    use bevy::prelude::Vec2;

    #[test]
    fn a_level_district_drapes_in_blocks_and_a_step_is_cut_by_tile() {
        let positions = [[0.0, 0.0, 1.0], [16.0, 0.0, 1.0], [16.0, 16.0, 1.0], [0.0, 16.0, 1.0]];
        let colors = [[1.0; 4]; 4];
        let verts = |block, step: f32| {
            drape_blocks(&positions, &colors, &[0, 1, 2, 0, 2, 3], block, |p: Vec2| if p.x > 8.0 { step } else { 0.0 })
                .positions
                .len()
        };
        assert!(verts(WASH_BLOCK_TILES, 0.0) * 8 < verts(1, 0.0));
        // The step at x = 8 sits on a block edge, so both sides stay coarse; one at every tile does not.
        let rough = drape_blocks(&positions, &colors, &[0, 1, 2, 0, 2, 3], WASH_BLOCK_TILES, |p: Vec2| p.x.floor());
        assert_eq!(rough.positions.len(), verts(1, 0.0));
    }
}

#[cfg(test)]
mod ground_wash_tests {
    use super::{split_ground_wash, DRAPE_LIFT, GROUND_WASH_LIFT};
    use crate::render::world_map_front_mesh::TERRITORY_Z;

    #[test]
    fn territory_wash_drapes_on_the_ground_and_symbols_stay_raised() {
        let z_sym = TERRITORY_Z + 0.1;
        let positions = [
            [0.0, 0.0, TERRITORY_Z],
            [1.0, 0.0, TERRITORY_Z],
            [1.0, 1.0, TERRITORY_Z + 0.001],
            [0.0, 0.0, z_sym],
            [1.0, 0.0, z_sym],
            [1.0, 1.0, z_sym],
        ];
        let (lowered, wash, raised) = split_ground_wash(&positions, &[0, 1, 2, 3, 4, 5]);
        assert_eq!(wash, vec![0, 1, 2]);
        assert_eq!(raised, vec![3, 4, 5]);
        // The layer offset is gone: the fill sits at the drape height, the hatch a hair above.
        assert!((lowered[0][2] - 1.0).abs() < 1e-6);
        assert!(lowered[2][2] > 1.0 && lowered[2][2] < 1.002);
        assert!(GROUND_WASH_LIFT < DRAPE_LIFT * 0.5, "wash must hug the ground");
    }
}
