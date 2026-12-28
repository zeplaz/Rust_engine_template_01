//! DX-3 — resident PixelWorld tree rows for the GPU instance path.
//!
//! Presentation only. [`refresh_resident_trees`] samples the same sites as the CPU chunk
//! mesher, keeps candidates across pan and zoom, and publishes [`PixelWorldTreeGpuFrame`].
//! The CPU chunk path stays until the render world reports the GPU path ready.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResource;
use bytemuck::{Pod, Zeroable};

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::instance_cull::GroundCullRect;
use crate::render::extraction::{VegExtractRow, VegetationExtractFrame};
use crate::render::vegetation_species::{VegSpeciesTable, MAX_SPECIES};
use crate::render::world_map_vegetation_mesh::{
    sample_row_instances_thinned, Cover, VegInstance, THIN_KEEP_MAX,
};

/// Non-indexed template: 8 boxes × 5 faces × 6 verts.
pub const TREE_TEMPLATE_VERTS: u32 = 8 * 30;

/// One resident plant. Four `vec4` lanes (MEM-02).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuTreeInstance {
    /// World x, ground height, world z (`-tile y`), thinning rank.
    pub world_base_rank: [f32; 4],
    /// Species id, cover/stage, site rand, burn phase.
    pub species_stage_rand_burn: [f32; 4],
    /// Source chunk tile AABB: min x, min y, max x, max y.
    pub chunk_aabb: [f32; 4],
    /// LOD keep the row was sampled at, still flag, unused, unused.
    pub lod_flags: [f32; 4],
}

/// Packed species row for the tree draw shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuTreeSpecies {
    pub height_crown: [f32; 4],
    pub trunk_taper_tiers: [f32; 4],
    pub crown_old: [f32; 4],
    pub crown_young: [f32; 4],
    pub crown_tip: [f32; 4],
    pub crown_shrub: [f32; 4],
}

/// Main-world publish of resident tree rows. Single writer: [`refresh_resident_trees`].
#[derive(Resource, Clone, Debug, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct PixelWorldTreeGpuFrame {
    pub rows: Arc<Vec<GpuTreeInstance>>,
    pub species: Arc<Vec<GpuTreeSpecies>>,
    pub revision: u64,
    pub keep: f32,
    pub still: bool,
    pub cull: bool,
    pub active: bool,
    pub footprint_min: Vec2,
    pub footprint_max: Vec2,
    pub shrub_wh: Vec4,
    pub young_old_h: Vec4,
}

impl Default for PixelWorldTreeGpuFrame {
    fn default() -> Self {
        Self {
            rows: Arc::new(Vec::new()),
            species: Arc::new(Vec::new()),
            revision: 0,
            keep: 1.0,
            still: false,
            cull: true,
            active: false,
            footprint_min: Vec2::ZERO,
            footprint_max: Vec2::ZERO,
            shrub_wh: Vec4::ONE,
            young_old_h: Vec4::ONE,
        }
    }
}

/// Render world sets this when pipelines and current bindings are ready.
#[derive(Resource, Clone, Default)]
pub struct PixelWorldTreeGpuReady(pub Arc<AtomicBool>);

impl PixelWorldTreeGpuReady {
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn set(&self, ready: bool) {
        self.0.store(ready, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
struct ChunkKey {
    cells_rev: u32,
    species_rev: u32,
    burn: u64,
}

struct ChunkRows {
    key: ChunkKey,
    start: usize,
    len: usize,
}

/// CPU-side resident book. Lives in the tree layer state.
#[derive(Default)]
pub(crate) struct ResidentTreeBook {
    chunks: HashMap<IVec2, ChunkRows>,
    rows: Vec<GpuTreeInstance>,
    species: Vec<GpuTreeSpecies>,
    species_rev: u64,
    ground_rev: u64,
    still: bool,
}

impl ResidentTreeBook {
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.rows.clear();
        self.ground_rev = 0;
    }
}

fn cover_code(cover: Cover) -> f32 {
    match cover {
        Cover::Grass => 0.0,
        Cover::Shrub => 1.0,
        Cover::YoungForest => 2.0,
        Cover::OldGrowth => 3.0,
        Cover::Burning => 4.0,
        Cover::Burnt => 5.0,
        Cover::Dead => 6.0,
        Cover::Regrowth => 7.0,
    }
}

fn pack_species(table: &VegSpeciesTable) -> Vec<GpuTreeSpecies> {
    table
        .species
        .iter()
        .take(MAX_SPECIES)
        .map(|d| GpuTreeSpecies {
            height_crown: [d.height.0, d.height.1, d.crown_width.0, d.crown_width.1],
            trunk_taper_tiers: [d.trunk_frac, d.trunk_width, d.taper, f32::from(d.tiers)],
            crown_old: [d.crown_old[0], d.crown_old[1], d.crown_old[2], 0.0],
            crown_young: [d.crown_young[0], d.crown_young[1], d.crown_young[2], 0.0],
            crown_tip: [d.crown_tip[0], d.crown_tip[1], d.crown_tip[2], 0.0],
            crown_shrub: [d.crown_shrub[0], d.crown_shrub[1], d.crown_shrub[2], 0.0],
        })
        .collect()
}

fn burn_key(row: &VegExtractRow, still: bool) -> u64 {
    match (row.burn_active, still) {
        (false, _) => 0,
        (true, true) => 0x100,
        (true, false) => u64::from(row.frame_index / 3) + 1,
    }
}

fn pack_instance(
    inst: &VegInstance,
    rank: f32,
    base: f32,
    aabb: [f32; 4],
    still: bool,
) -> GpuTreeInstance {
    GpuTreeInstance {
        world_base_rank: [inst.pos.x, base, -inst.pos.y, rank],
        species_stage_rand_burn: [
            f32::from(inst.species),
            cover_code(inst.cover),
            inst.rand,
            f32::from(inst.burn_phase),
        ],
        chunk_aabb: aabb,
        lod_flags: [THIN_KEEP_MAX, if still { 1.0 } else { 0.0 }, 0.0, 0.0],
    }
}

/// Rebuild resident rows for changed stands. Returns how many chunks were resampled.
pub(crate) fn refresh_resident_trees(
    book: &mut ResidentTreeBook,
    veg: &VegetationExtractFrame,
    chunk: UVec2,
    field: &PixelWorldTerrainField,
    table: &VegSpeciesTable,
    still: bool,
    scratch: &mut Vec<(VegInstance, f32)>,
) -> u32 {
    let species_changed = book.species.is_empty() || book.species_rev != u64::from(table.seed);
    if species_changed {
        book.species = pack_species(table);
        book.species_rev = u64::from(table.seed);
        book.chunks.clear();
    }
    if still != book.still {
        book.chunks.clear();
        book.still = still;
    }

    let csize = Vec2::new(chunk.x as f32, chunk.y as f32);
    let mut wanted: HashMap<IVec2, &VegExtractRow> = HashMap::new();
    for row in &veg.rows {
        wanted.insert(row.coord, row);
    }
    book.chunks.retain(|coord, _| wanted.contains_key(coord));

    let mut rebuilt = 0u32;
    let ground_changed = book.ground_rev != field.ground_revision;
    let mut next_rows = Vec::with_capacity(book.rows.len().max(64));
    let mut next_chunks = HashMap::new();

    for (coord, row) in wanted {
        let key = ChunkKey {
            cells_rev: row.cells_rev,
            species_rev: row.species_rev,
            burn: burn_key(row, still),
        };
        let reuse = book.chunks.get(&coord).is_some_and(|slot| {
            slot.key.cells_rev == key.cells_rev
                && slot.key.species_rev == key.species_rev
                && slot.key.burn == key.burn
        });
        let c0 = coord.as_vec2() * csize;
        let aabb = [c0.x, c0.y, c0.x + csize.x, c0.y + csize.y];
        let start = next_rows.len();
        if reuse && !ground_changed {
            let slot = &book.chunks[&coord];
            next_rows.extend_from_slice(&book.rows[slot.start..slot.start + slot.len]);
        } else if reuse && ground_changed {
            let slot = &book.chunks[&coord];
            for inst in &book.rows[slot.start..slot.start + slot.len] {
                let mut patched = *inst;
                let tx = inst.world_base_rank[0].floor() as i32;
                let ty = (-inst.world_base_rank[2]).floor() as i32;
                if let Some(i) = field.index(tx, ty) {
                    patched.world_base_rank[1] = field.ground[i];
                }
                next_rows.push(patched);
            }
        } else {
            rebuilt += 1;
            scratch.clear();
            sample_row_instances_thinned(row, chunk, THIN_KEEP_MAX, scratch);
            for (inst, rank) in scratch.iter() {
                let Some(i) = field.index(inst.pos.x.floor() as i32, inst.pos.y.floor() as i32) else {
                    continue;
                };
                next_rows.push(pack_instance(inst, *rank, field.ground[i], aabb, still));
            }
        }
        next_chunks.insert(
            coord,
            ChunkRows {
                key,
                start,
                len: next_rows.len() - start,
            },
        );
    }

    book.rows = next_rows;
    book.chunks = next_chunks;
    book.ground_rev = field.ground_revision;
    rebuilt
}

pub(crate) fn publish_tree_gpu_frame(
    frame: &mut PixelWorldTreeGpuFrame,
    book: &ResidentTreeBook,
    cam: &PixelWorldCameraFrame,
    field: &PixelWorldTerrainField,
    table: &VegSpeciesTable,
    cull: bool,
    still: bool,
    keep: f32,
) {
    let seen = GroundCullRect::from_camera_relief(cam, field.min_h, field.max_h + 10.0, 2.0);
    let rows_changed = frame.rows.as_slice() != book.rows.as_slice()
        || frame.species.as_slice() != book.species.as_slice();
    if rows_changed {
        frame.rows = Arc::new(book.rows.clone());
        frame.species = Arc::new(book.species.clone());
        frame.revision = frame.revision.wrapping_add(1);
    }
    frame.keep = keep;
    frame.still = still;
    frame.cull = cull;
    frame.active = cam.active;
    frame.footprint_min = seen.min;
    frame.footprint_max = seen.max;
    // Shader lanes: shrub xy, young zw, old xy. Fire stages read the old envelope.
    frame.shrub_wh = Vec4::new(
        table.maturity.shrub.width,
        table.maturity.shrub.height,
        table.maturity.young.width,
        table.maturity.young.height,
    );
    frame.young_old_h = Vec4::new(
        table.maturity.old.width,
        table.maturity.old.height,
        0.0,
        0.0,
    );
}

pub(crate) fn clear_tree_gpu_frame(frame: &mut PixelWorldTreeGpuFrame) {
    if frame.active || !frame.rows.is_empty() {
        frame.active = false;
        frame.rows = Arc::new(Vec::new());
        frame.revision = frame.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::extraction::VegExtractModifiers;
    use crate::systems::ecology::{SuccessionTopologyStage, CELL_OLD};

    #[test]
    fn gpu_tree_rows_are_four_vec4_lanes() {
        assert_eq!(std::mem::size_of::<GpuTreeInstance>(), 64);
        assert_eq!(std::mem::offset_of!(GpuTreeInstance, world_base_rank), 0);
        assert_eq!(std::mem::offset_of!(GpuTreeInstance, species_stage_rand_burn), 16);
        assert_eq!(std::mem::offset_of!(GpuTreeInstance, chunk_aabb), 32);
        assert_eq!(std::mem::offset_of!(GpuTreeInstance, lod_flags), 48);
        assert_eq!(std::mem::size_of::<GpuTreeSpecies>(), 96);
        assert_eq!(TREE_TEMPLATE_VERTS, 240);
    }

    #[test]
    fn resident_rows_keep_sites_across_a_second_refresh() {
        let n = 32 * 32;
        let row = VegExtractRow {
            coord: IVec2::ZERO,
            planning_glyph: '#',
            extract_glyph: '#',
            modifiers: VegExtractModifiers {
                burn_active: false,
                mean_density: 0.9,
            },
            variant_key: "veg_topo_patch".to_owned(),
            topology_key: "veg_topo_patch".to_owned(),
            succession_stage: SuccessionTopologyStage::OldGrowth,
            burn_active: false,
            frame_index: 0,
            cells: Some(vec![CELL_OLD; n].into()),
            cells_rev: 1,
            species: Some(vec![0; n].into()),
            species_rev: 1,
        };
        let veg = VegetationExtractFrame {
            rows: vec![row],
            ..default()
        };
        let mut field = PixelWorldTerrainField::default();
        field.width = 32;
        field.height = 32;
        field.ground = vec![1.5; n];
        field.ground_revision = 1;
        let table = VegSpeciesTable::default();
        let mut book = ResidentTreeBook::default();
        let mut scratch = Vec::new();
        let first = refresh_resident_trees(
            &mut book,
            &veg,
            UVec2::splat(32),
            &field,
            &table,
            false,
            &mut scratch,
        );
        assert!(first >= 1);
        assert!(!book.rows.is_empty());
        let count = book.rows.len();
        let second = refresh_resident_trees(
            &mut book,
            &veg,
            UVec2::splat(32),
            &field,
            &table,
            false,
            &mut scratch,
        );
        assert_eq!(second, 0, "unchanged stands stay resident");
        assert_eq!(book.rows.len(), count);
        field.ground_revision = 2;
        field.ground.fill(3.0);
        let patched = refresh_resident_trees(
            &mut book,
            &veg,
            UVec2::splat(32),
            &field,
            &table,
            false,
            &mut scratch,
        );
        assert_eq!(patched, 0, "ground patch does not resample stands");
        assert!(book.rows.iter().all(|r| (r.world_base_rank[1] - 3.0).abs() < 1e-5));
    }

    fn stand_row(code: u8, rev: u32) -> VegExtractRow {
        let n = 32 * 32;
        VegExtractRow {
            coord: IVec2::ZERO,
            planning_glyph: '#',
            extract_glyph: '#',
            modifiers: VegExtractModifiers {
                burn_active: false,
                mean_density: 0.9,
            },
            variant_key: "veg_topo_patch".to_owned(),
            topology_key: "veg_topo_patch".to_owned(),
            succession_stage: SuccessionTopologyStage::OldGrowth,
            burn_active: false,
            frame_index: 0,
            cells: Some(vec![code; n].into()),
            cells_rev: rev,
            species: Some(vec![0; n].into()),
            species_rev: 1,
        }
    }

    #[test]
    fn burnt_cells_pack_as_snag_rows_after_the_stand_changes() {
        use crate::systems::ecology::CELL_BURNT;

        let mut field = PixelWorldTerrainField::default();
        field.width = 32;
        field.height = 32;
        field.ground = vec![1.5; 32 * 32];
        field.ground_revision = 1;
        let table = VegSpeciesTable::default();
        let mut book = ResidentTreeBook::default();
        let mut scratch = Vec::new();

        let live = VegetationExtractFrame {
            rows: vec![stand_row(CELL_OLD, 1)],
            ..default()
        };
        refresh_resident_trees(
            &mut book,
            &live,
            UVec2::splat(32),
            &field,
            &table,
            false,
            &mut scratch,
        );
        assert!(!book.rows.is_empty());
        assert!(book.rows.iter().all(|r| r.species_stage_rand_burn[1] == 3.0));

        let burnt = VegetationExtractFrame {
            rows: vec![stand_row(CELL_BURNT, 2)],
            ..default()
        };
        let rebuilt = refresh_resident_trees(
            &mut book,
            &burnt,
            UVec2::splat(32),
            &field,
            &table,
            false,
            &mut scratch,
        );
        assert!(rebuilt >= 1, "a burnt stand must resample");
        assert!(!book.rows.is_empty(), "burnt cells still place snags");
        assert!(
            book.rows.iter().all(|r| r.species_stage_rand_burn[1] == cover_code(Cover::Burnt)),
            "every resident row on a burnt cell is a snag"
        );
        assert_eq!(cover_code(Cover::Burnt), 5.0);
    }
}
