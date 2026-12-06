//! Terrain material registries + chunk materialization (material unification U5 / U7).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bevy::asset::{AssetEvent, AssetEventSystems};
use bevy::prelude::*;

use crate::terrain::generation::passes::{
    apply_agent_overlay, apply_agent_overlay_into_book, apply_hydrology_chunk, apply_threshold_tags,
    classify_cells_with, fill_fields, materialize,
};
use crate::terrain::TerrainAnalysisBook;
#[cfg(feature = "dev_tools")]
use crate::terrain::generation::passes::materialize_traced;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::{
    WorldWaterGrid, Chunk, ChunkCellMatrix, ChunkDerivedMetrics, ChunkWorldgenSchedulerPlugin, drainage_with_neighbor_inflow,
    erosion_from_slope_drainage, fill_landform_layers, stitch_chunk_landform,
};
use crate::substrate::WorldSubstrateRegistry;
use crate::terrain::{
    apply_chunk_weather_to_dynamic_overlay, decay_dynamic_terrain_overlay,
    stub_accumulate_overlay_from_chunk_fields, DynamicTerrainOverlay,
    TerrainFamilyRegistry, TerrainFamilyRegistryLoader,
};
use crate::systems::weather::ChunkWeather;
use crate::terrain::material::{
    compute_chunk_dependency,
    hash_pass1_bucket,
    hash_tuning_bucket,
    invalidate_world,
    lowest_dirty_pass,
    ChunkDependency,
    ChunkDirty,
    InvalidationReason,
    MaterialRegistry,
    MaterialRegistryLoader,
    MaterializedChunk,
    MaterializedResources,
    RuleSet,
    RuleSetLoader,
    TagRegistry,
    TagRegistryLoader,
    WorldPreviewState,
    WorldProfile,
    WorldProfileLoader,
    WorldProfileSelector,
    DIRTY_ALL,
    DIRTY_PASS3,
    DIRTY_PASS4,
    DIRTY_PASS6,
    DIRTY_PASSES_2_THROUGH_6,
};
use crate::terrain::mobility::{MobilityProfileRegistry, MobilityProfileRegistryLoader};
#[cfg(feature = "dev_tools")]
use crate::terrain::material::RuleTrace;

/// Strong handles for the dev/example terrain registries loaded at startup.
#[derive(Resource, Clone)]
pub struct TerrainRegistriesHandles {
    pub terrain_families: Handle<TerrainFamilyRegistry>,
    pub material_registry: Handle<MaterialRegistry>,
    pub tag_registry: Handle<TagRegistry>,
    pub rule_set: Handle<RuleSet>,
    pub mobility_profiles: Handle<MobilityProfileRegistry>,
}

fn terrain_config_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/config/terrain")
}

fn example_terrain_family_registry_disk_path() -> PathBuf {
    let dir = terrain_config_dir();
    let ron = dir.join("terrain_family_registry.example.ron");
    let json = dir.join("terrain_family_registry.example.json");
    if ron.exists() {
        ron
    } else {
        json
    }
}

fn example_material_registry_disk_path() -> PathBuf {
    let dir = terrain_config_dir();
    let ron = dir.join("material_registry.example.ron");
    let json = dir.join("material_registry.example.json");
    if ron.exists() {
        ron
    } else {
        json
    }
}

fn example_tag_registry_disk_path() -> PathBuf {
    let dir = terrain_config_dir();
    let ron = dir.join("tag_registry.example.ron");
    let json = dir.join("tag_registry.example.json");
    if ron.exists() {
        ron
    } else {
        json
    }
}

fn terrain_registries_startup(
    mut commands: Commands,
    mut family_assets: ResMut<Assets<TerrainFamilyRegistry>>,
    mut materials: ResMut<Assets<MaterialRegistry>>,
    mut tags: ResMut<Assets<TagRegistry>>,
    mut rules: ResMut<Assets<RuleSet>>,
    mut mobility: ResMut<Assets<MobilityProfileRegistry>>,
) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fam = TerrainFamilyRegistry::load_from_json(
        example_terrain_family_registry_disk_path()
            .to_str()
            .unwrap(),
    )
    .expect("load example terrain family registry");
    let mat = MaterialRegistry::load_from_json(
        example_material_registry_disk_path()
            .to_str()
            .unwrap(),
    )
    .expect("load example material registry");
    let tag = TagRegistry::load_from_json(
        example_tag_registry_disk_path()
            .to_str()
            .unwrap(),
    )
    .expect("load example tag registry");
    let rule = RuleSet::load_from_ron(
        root
            .join("assets/config/terrain/material_rules.example.ron")
            .to_str()
            .unwrap(),
    )
    .expect("load example material rules");
    let mob = MobilityProfileRegistry::load_from_ron(
        root
            .join("assets/config/terrain/mobility_profiles.example.ron")
            .to_str()
            .unwrap(),
    )
    .expect("load example mobility profiles");
    let terrain_families = family_assets.add(fam);
    let material_registry = materials.add(mat);
    let tag_registry = tags.add(tag);
    let rule_set = rules.add(rule);
    let mobility_profiles = mobility.add(mob);
    commands.insert_resource(TerrainRegistriesHandles {
        terrain_families,
        material_registry,
        tag_registry,
        rule_set,
        mobility_profiles,
    });
}

fn mark_chunks_dirty_on_asset_change(
    mut fam: MessageReader<AssetEvent<TerrainFamilyRegistry>>,
    mut mat: MessageReader<AssetEvent<MaterialRegistry>>,
    mut tag: MessageReader<AssetEvent<TagRegistry>>,
    mut rule: MessageReader<AssetEvent<RuleSet>>,
    mut q: Query<&mut ChunkDirty, With<ChunkDependency>>,
    mut preview_state: ResMut<WorldPreviewState>,
    chunks: Query<&Chunk, With<ChunkDependency>>,
) {
    let mut mask = 0u8;
    let mut reason: Option<InvalidationReason> = None;
    for e in fam.read() {
        if matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }) {
            mask |= DIRTY_PASSES_2_THROUGH_6;
            reason.get_or_insert(InvalidationReason::Registry);
        }
    }
    for e in mat.read() {
        if matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }) {
            mask |= crate::terrain::material::dependency::DIRTY_PASS6;
            reason.get_or_insert(InvalidationReason::Registry);
        }
    }
    for e in tag.read() {
        if matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }) {
            mask |= DIRTY_PASSES_2_THROUGH_6;
            reason.get_or_insert(InvalidationReason::Tags);
        }
    }
    for e in rule.read() {
        if matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }) {
            mask |= DIRTY_PASS6;
            reason.get_or_insert(InvalidationReason::Rules);
        }
    }
    if mask == 0 {
        return;
    }
    for mut d in q.iter_mut() {
        d.passes |= mask;
    }
    let coords = chunks.iter().map(|c| c.coord);
    invalidate_world(reason.unwrap_or(InvalidationReason::Registry), &mut preview_state, coords);
}

fn mark_chunks_dirty_on_world_gen_params_change(
    params: Res<WorldGenParams>,
    mut q: Query<&mut ChunkDirty, With<ChunkDependency>>,
    mut preview_state: ResMut<WorldPreviewState>,
    chunks: Query<&Chunk, With<ChunkDependency>>,
    mut prev1: Local<Option<u64>>,
    mut prev2: Local<Option<u64>>,
) {
    let h1 = hash_pass1_bucket(&params);
    let h2 = hash_tuning_bucket(&params);
    let mut mask = 0u8;
    let mut preview_reason: Option<InvalidationReason> = None;
    if let Some(p1) = *prev1 {
        if p1 != h1 {
            mask |= DIRTY_ALL;
            preview_reason.get_or_insert(InvalidationReason::Noise);
        }
    }
    if let Some(p2) = *prev2 {
        if p2 != h2 {
            mask |= DIRTY_PASSES_2_THROUGH_6;
            preview_reason.get_or_insert(InvalidationReason::Tuning);
        }
    }
    *prev1 = Some(h1);
    *prev2 = Some(h2);
    if mask == 0 {
        return;
    }
    for mut d in q.iter_mut() {
        d.passes |= mask;
    }
    if mask & DIRTY_ALL != 0 {
        preview_reason = Some(InvalidationReason::Noise);
    }
    let coords = chunks.iter().map(|c| c.coord);
    invalidate_world(
        preview_reason.unwrap_or(InvalidationReason::Tuning),
        &mut preview_state,
        coords,
    );
}

fn run_passes_from(
    low: u32,
    matrix: &mut ChunkCellMatrix,
    chunk_coord: IVec2,
    params: &WorldGenParams,
    tag_reg: &TagRegistry,
    families: &TerrainFamilyRegistry,
    world_water: Option<&WorldWaterGrid>,
) {
    for p in low..5 {
        match p {
            0 => fill_fields(matrix, chunk_coord, params, None),
            1 => apply_threshold_tags(matrix, &params.biome_tuning, tag_reg, &params.tag_pool),
            2 => classify_cells_with(
                matrix,
                &params.biome_tuning,
                tag_reg,
                families,
                params.field_storage
                    != crate::terrain::world_map_scale::TerrainFieldStorage::ChunkCellMatrixAuthoritative,
            ),
            3 => apply_hydrology_chunk(
                matrix,
                chunk_coord,
                &params.biome_tuning,
                tag_reg,
                &params.tag_pool,
                world_water,
                // Dense-hydrated chunks keep the dense DEM; only noise-filled ones (pass 0 ran
                // here, or fields are not dense-authoritative) take the chunk-local erosion.
                low == 0
                    || params.field_storage
                        != crate::terrain::world_map_scale::TerrainFieldStorage::ChunkCellMatrixAuthoritative,
            ),
            4 => apply_agent_overlay(matrix),
            _ => {}
        }
    }
}


/// Cross-chunk slope stitching: chunk boundaries are partitions only; edge cells sample neighbor elevations.
///
/// Only chunks whose own matrix changed (or that are new), plus their four cardinal neighbours — the only
/// chunks whose edge cells read that elevation — are recomputed. The previous version cloned every chunk's
/// elevation and re-derived slope/drainage/erosion for the whole map every frame (~8 ms on the PostUpdate
/// critical path at idle).
fn stitch_chunk_derived_slopes(
    mut q: Query<
        (&Chunk, Ref<ChunkCellMatrix>, &mut ChunkDerivedMetrics),
        With<MaterializedChunk>,
    >,
    mut last_chunk_count: Local<usize>,
) {
    let count = q.iter().count();
    let population_changed = count != *last_chunk_count;
    *last_chunk_count = count;

    let mut dirty: HashSet<IVec2> = HashSet::new();
    for (chunk, matrix, derived) in q.iter_mut() {
        if population_changed || matrix.is_changed() || derived.is_added() {
            dirty.insert(chunk.coord);
            for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                dirty.insert(chunk.coord + d);
            }
        }
    }
    if dirty.is_empty() {
        return;
    }

    let map: HashMap<IVec2, (UVec2, Vec<f32>)> = q
        .iter()
        .filter(|(c, ..)| dirty.contains(&c.coord))
        .map(|(c, m, ..)| (c.coord, (m.size, m.elevation.clone())))
        .collect();
    if map.is_empty() {
        return;
    }
    for (chunk, matrix, mut derived) in q.iter_mut() {
        if !dirty.contains(&chunk.coord) {
            continue;
        }
        derived.size = matrix.size;
        let (slope, curve) = stitch_chunk_landform(chunk.coord, &matrix, &map);
        derived.slope_grade = slope;
        derived.sync_stub_layers_to_slope_len();
        derived.profile_curvature = curve;
        fill_landform_layers(&mut derived, &matrix);
        derived.drainage = drainage_with_neighbor_inflow(chunk.coord, &matrix, &map);
        let n = derived.slope_grade.len().min(derived.drainage.len());
        derived.erosion_risk = (0..n)
            .map(|i| erosion_from_slope_drainage(derived.slope_grade[i], derived.drainage[i]))
            .collect();
    }
}

/// The world water grid changed (new world generation): re-run classification and hydrology on every chunk
/// so the per-cell water class stays the current answer.
pub(crate) fn mark_chunks_dirty_on_water_grid_change(
    grid: Option<Res<WorldWaterGrid>>,
    mut q: Query<&mut ChunkDirty, With<ChunkDependency>>,
) {
    let Some(grid) = grid else {
        return;
    };
    if !grid.is_changed() {
        return;
    }
    for mut d in &mut q {
        d.passes |= DIRTY_PASS3 | DIRTY_PASS4;
    }
}

pub(crate) fn rebuild_dirty_chunks(
    handles: Res<TerrainRegistriesHandles>,
    family_assets: Res<Assets<TerrainFamilyRegistry>>,
    materials: Res<Assets<MaterialRegistry>>,
    tag_assets: Res<Assets<TagRegistry>>,
    rule_assets: Res<Assets<RuleSet>>,
    params: Res<WorldGenParams>,
    world_water: Option<Res<WorldWaterGrid>>,
    mut commands: Commands,
    mut preview_state: ResMut<WorldPreviewState>,
    all_chunks: Query<&Chunk, With<ChunkDependency>>,
    mut q: Query<
        (
            Entity,
            &Chunk,
            &mut ChunkCellMatrix,
            &mut ChunkDirty,
            &mut ChunkDependency,
        ),
        With<MaterializedChunk>,
    >,
) {
    let Some(families) = family_assets.get(&handles.terrain_families) else {
        return;
    };
    let Some(reg) = materials.get(&handles.material_registry) else {
        return;
    };
    let Some(tag_reg) = tag_assets.get(&handles.tag_registry) else {
        return;
    };
    let Some(rule_set) = rule_assets.get(&handles.rule_set) else {
        return;
    };

    let mut any_preview_hash_change = false;

    for (entity, chunk, mut matrix, mut dirty, mut dep) in q.iter_mut() {
        if dirty.passes == 0 {
            continue;
        }
        let Some(low) = lowest_dirty_pass(dirty.passes) else {
            continue;
        };
        let old_preview_hash = dep.preview_hash;
        run_passes_from(
            low,
            &mut matrix,
            chunk.coord,
            &params,
            tag_reg,
            families,
            world_water.as_deref(),
        );
        #[cfg(feature = "dev_tools")]
        {
            let (data, trace) = materialize_traced(&matrix, rule_set, reg, tag_reg);
            let derived = ChunkDerivedMetrics::from_chunk_matrix(&matrix);
            commands.entity(entity).insert(MaterializedChunk::from(data.clone()));
            commands
                .entity(entity)
                .insert(MaterializedResources {
                    ids: data.materials.clone(),
                });
            commands.entity(entity).insert((trace, derived));
        }
        #[cfg(not(feature = "dev_tools"))]
        {
            let data = materialize(&matrix, rule_set, reg, tag_reg);
            let derived = ChunkDerivedMetrics::from_chunk_matrix(&matrix);
            commands.entity(entity).insert(MaterializedChunk::from(data.clone()));
            commands
                .entity(entity)
                .insert(MaterializedResources {
                    ids: data.materials.clone(),
                });
            commands.entity(entity).insert(derived);
        }
        *dep = compute_chunk_dependency(chunk.coord, &params, reg, families, rule_set, tag_reg);
        if dep.preview_hash != old_preview_hash {
            any_preview_hash_change = true;
        } else {
            preview_state.dirty_queue.push(chunk.coord);
        }
        dirty.passes = 0;
    }

    if any_preview_hash_change {
        let coords = all_chunks.iter().map(|c| c.coord);
        invalidate_world(InvalidationReason::Registry, &mut preview_state, coords);
    }
}

pub fn materialize_chunks(
    handles: Res<TerrainRegistriesHandles>,
    family_assets: Res<Assets<TerrainFamilyRegistry>>,
    materials: Res<Assets<MaterialRegistry>>,
    tag_assets: Res<Assets<TagRegistry>>,
    rule_assets: Res<Assets<RuleSet>>,
    params: Res<WorldGenParams>,
    world_water: Option<Res<WorldWaterGrid>>,
    mut analysis: ResMut<TerrainAnalysisBook>,
    mut commands: Commands,
    mut preview_state: ResMut<WorldPreviewState>,
    mut q: Query<
        (Entity, &Chunk, &mut ChunkCellMatrix),
        Without<MaterializedChunk>,
    >,
) {
    let Some(families) = family_assets.get(&handles.terrain_families) else {
        return;
    };
    let Some(reg) = materials.get(&handles.material_registry) else {
        return;
    };
    let Some(tag_reg) = tag_assets.get(&handles.tag_registry) else {
        return;
    };
    let Some(rule_set) = rule_assets.get(&handles.rule_set) else {
        return;
    };

    let chunk_field_authoritative = params.field_storage
        == crate::terrain::world_map_scale::TerrainFieldStorage::ChunkCellMatrixAuthoritative;

    for (entity, chunk, mut matrix) in q.iter_mut() {
        // Dense world-gen cache hydrates matrices; fill_fields would overwrite rivers/biomes.
        if !chunk_field_authoritative {
            fill_fields(&mut matrix, chunk.coord, &params, None);
        }
        apply_threshold_tags(&mut matrix, &params.biome_tuning, tag_reg, &params.tag_pool);
        // Hydrated matrices (ChunkCellMatrixAuthoritative: dense cache filled them, incl. authored
        // edits) keep their `family`; only freshly noise-filled fields get it derived.
        classify_cells_with(&mut matrix, &params.biome_tuning, tag_reg, families, !chunk_field_authoritative);
        apply_hydrology_chunk(
            &mut matrix,
            chunk.coord,
            &params.biome_tuning,
            tag_reg,
            &params.tag_pool,
            world_water.as_deref(),
            !chunk_field_authoritative,
        );
        apply_agent_overlay(&mut matrix);
        apply_agent_overlay_into_book(&matrix, chunk.coord, &mut analysis);
        #[cfg(feature = "dev_tools")]
        let (data, trace) = materialize_traced(&matrix, rule_set, reg, tag_reg);
        #[cfg(not(feature = "dev_tools"))]
        let data = materialize(&matrix, rule_set, reg, tag_reg);
        let derived = ChunkDerivedMetrics::from_chunk_matrix(&matrix);
        let deps = compute_chunk_dependency(chunk.coord, &params, reg, families, rule_set, tag_reg);
        let res = MaterializedResources {
            ids: data.materials.clone(),
        };
        let mat_chunk = MaterializedChunk::from(data);
        commands.entity(entity).insert((
            mat_chunk,
            res,
            deps,
            ChunkDirty::default(),
            derived,
        ));
        #[cfg(feature = "dev_tools")]
        commands.entity(entity).insert(trace);
        preview_state.dirty_queue.push(chunk.coord);
    }
}

fn stub_accumulate_overlay_from_chunk_fields_with_substrate(
    time: Option<Res<Time>>,
    overlay: ResMut<DynamicTerrainOverlay>,
    substrate: Option<ResMut<WorldSubstrateRegistry>>,
    chunks: Query<(&Chunk, &ChunkCellMatrix)>,
) {
    stub_accumulate_overlay_from_chunk_fields(time, overlay, substrate, chunks);
}

fn apply_chunk_weather_to_dynamic_overlay_with_substrate(
    time: Option<Res<Time>>,
    overlay: ResMut<DynamicTerrainOverlay>,
    substrate: Option<ResMut<WorldSubstrateRegistry>>,
    chunks: Query<(&Chunk, &ChunkCellMatrix, Option<&ChunkWeather>)>,
) {
    apply_chunk_weather_to_dynamic_overlay(time, overlay, substrate, chunks);
}

fn decay_dynamic_terrain_overlay_with_substrate(
    time: Option<Res<Time>>,
    overlay: ResMut<DynamicTerrainOverlay>,
    substrate: Option<ResMut<WorldSubstrateRegistry>>,
) {
    decay_dynamic_terrain_overlay(time, overlay, substrate);
}

pub struct MaterialUnificationPlugin;

impl Plugin for MaterialUnificationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DynamicTerrainOverlay>()
            .init_resource::<WorldPreviewState>()
            .init_resource::<TerrainAnalysisBook>()
            .add_plugins(ChunkWorldgenSchedulerPlugin)
            .init_asset::<TerrainFamilyRegistry>()
            .register_asset_loader(TerrainFamilyRegistryLoader::default())
            .init_asset::<MaterialRegistry>()
            .init_asset::<MobilityProfileRegistry>()
            .register_asset_loader(MobilityProfileRegistryLoader::default())
            .init_asset::<TagRegistry>()
            .init_asset::<RuleSet>()
            .init_asset::<WorldProfile>()
            .register_asset_loader(MaterialRegistryLoader::default())
            .register_asset_loader(TagRegistryLoader::default())
            .register_asset_loader(RuleSetLoader::default())
            .register_asset_loader(WorldProfileLoader::default())
            .init_resource::<WorldProfileSelector>()
            .add_systems(Startup, terrain_registries_startup)
            .add_systems(Update, materialize_chunks)
            .add_systems(
                Update,
                (
                    stub_accumulate_overlay_from_chunk_fields_with_substrate,
                    apply_chunk_weather_to_dynamic_overlay_with_substrate,
                    decay_dynamic_terrain_overlay_with_substrate,
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                (
                    mark_chunks_dirty_on_asset_change,
                    mark_chunks_dirty_on_world_gen_params_change,
                    mark_chunks_dirty_on_water_grid_change,
                    rebuild_dirty_chunks,
                    stitch_chunk_derived_slopes,
                )
                    .chain()
                    .after(AssetEventSystems),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::generation::{Chunk, ChunkCellMatrix};
    use crate::terrain::material::hash_material_registry;
    use bevy::asset::AssetPlugin;
    use bevy::prelude::{MinimalPlugins, IVec2, UVec2};

    #[test]
    fn material_plugin_app_boot() {
        let mut app = App::new();
        app.add_plugins(bevy::app::TaskPoolPlugin::default())
            .add_plugins(bevy::asset::AssetPlugin::default())
            .init_resource::<WorldGenParams>()
            .add_plugins(MaterialUnificationPlugin);
        app.update();
    }

    #[test]
    fn dirty_marker_set_on_registry_change() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_resource::<WorldGenParams>()
            .add_plugins(MaterialUnificationPlugin);

        app.update();

        let e = app
            .world_mut()
            .spawn((
                Chunk {
                    coord: IVec2::ZERO,
                },
                ChunkCellMatrix::new(UVec2::new(2, 2)),
                ChunkDependency {
                    source_noise_id: 0,
                    registry_hash: 0,
                    families_hash: 0,
                    rules_hash: 0,
                    tags_hash: 0,
                    tuning_hash: 0,
                    preview_hash: 0,
                },
                ChunkDirty::default(),
                MaterializedChunk {
                    size: UVec2::new(2, 2),
                    materials: vec![crate::terrain::material::MaterialId(0); 4],
                },
            ))
            .id();

        let h = app.world().resource::<TerrainRegistriesHandles>().clone();
        let reg = app
            .world()
            .resource::<Assets<MaterialRegistry>>()
            .get(h.material_registry.id())
            .unwrap();
        let expected_reg_hash = hash_material_registry(reg);
        assert_eq!(
            app.world().entity(e).get::<ChunkDependency>().unwrap().registry_hash,
            0
        );

        {
            let mut assets = app.world_mut().resource_mut::<Assets<MaterialRegistry>>();
            // Bevy 0.19: `AssetEvent::Modified` fires only when the asset is actually mutably dereferenced.
            let mut reg_mut = assets.get_mut(h.material_registry.id()).expect("material registry");
            let _ = &mut *reg_mut;
        }

        app.update();

        let dep = app.world().entity(e).get::<ChunkDependency>().unwrap();
        assert_eq!(dep.registry_hash, expected_reg_hash);
        assert_ne!(dep.registry_hash, 0);
    }

    #[test]
    fn partial_rebuild_registry_only_runs_pass6() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_resource::<WorldGenParams>()
            .add_plugins(MaterialUnificationPlugin);

        let e = app
            .world_mut()
            .spawn((
                Chunk {
                    coord: IVec2::ZERO,
                },
                ChunkCellMatrix::new(UVec2::new(2, 2)),
            ))
            .id();

        app.update();

        {
            let world = app.world_mut();
            let mut ent = world.entity_mut(e);
            ent.get_mut::<ChunkCellMatrix>().unwrap().elevation[0] = 999.0;
            ent.get_mut::<ChunkDirty>().unwrap().passes = DIRTY_PASS6;
        }

        app.update();

        {
            let world = app.world();
            let m = world.entity(e).get::<ChunkCellMatrix>().unwrap();
            assert_eq!(m.elevation[0], 999.0, "pass 1 must not run for registry-only dirty");
        }

        {
            let world = app.world_mut();
            world
                .entity_mut(e)
                .get_mut::<ChunkDirty>()
                .unwrap()
                .passes = DIRTY_ALL;
        }

        app.update();

        {
            let world = app.world();
            let m = world.entity(e).get::<ChunkCellMatrix>().unwrap();
            assert_ne!(
                m.elevation[0], 999.0,
                "full dirty mask must re-run pass 1 and reset fields"
            );
        }
    }
}
