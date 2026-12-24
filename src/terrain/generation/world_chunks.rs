//! Simulation chunks of a played world. Fire, weather, ecology and the water field all run on
//! [`Chunk`] entities, and the water field waits until every chunk of the map exists. Test scenes
//! spawn their own; without this a world started from the menu had none, so its rivers never ran.

use bevy::prelude::*;

use super::cell_matrix::ChunkCellMatrix;
use super::chunk::Chunk;
use super::polygon_world_semantics::classify_strategic_tile;
use super::water_class::WorldWaterGrid;
use super::world_gen_dense_cache::{DenseTerrainHydrationGate, WorldGenDenseTerrainCache};
use super::world_generator_enhanced::{
    Height, Moisture, Temperature, TerrainType, TileMarker, TileRegionIndex, WorldGenParams,
    WorldMarker,
};
use crate::engine::states::BaseState;
use crate::engine::ActiveTestScene;
use crate::terrain::world_map_scale::TerrainFieldStorage;
use crate::terrain::world_scale_contract::CHUNK_TILES_SIM;

/// A chunk spawned by [`sync_world_chunks`]. Removed when its world is replaced.
#[derive(Component)]
pub(super) struct WorldSimChunk;

/// Spawn the chunks once a generated world is being played, and remove them when its terrain goes.
pub(super) fn sync_world_chunks(
    mut commands: Commands,
    state: Option<Res<State<BaseState>>>,
    scene: Option<Res<ActiveTestScene>>,
    cache: Option<Res<WorldGenDenseTerrainCache>>,
    water: Option<Res<WorldWaterGrid>>,
    chunks: Query<(), With<Chunk>>,
    own: Query<Entity, With<WorldSimChunk>>,
    mut gate: ResMut<DenseTerrainHydrationGate>,
) {
    let Some(cache) = cache else {
        for e in &own {
            commands.entity(e).despawn();
        }
        return;
    };
    let playing = state.is_some_and(|s| *s.get() == BaseState::Simulation);
    if !playing || scene.is_some() || !chunks.is_empty() || !cache.is_live_height_grid() {
        return;
    }
    let size = UVec2::splat(CHUNK_TILES_SIM);
    for y in 0..cache.height.div_ceil(CHUNK_TILES_SIM) as i32 {
        for x in 0..cache.width.div_ceil(CHUNK_TILES_SIM) as i32 {
            let coord = IVec2::new(x, y);
            let mut matrix = ChunkCellMatrix::new(size);
            if let Some(water) = water.as_deref() {
                fill_water_classes(&mut matrix, coord, water);
            }
            commands.spawn((WorldSimChunk, Chunk { coord }, matrix));
        }
    }
    gate.reset();
    info!(target: "world_gen", "spawned simulation chunks for {}x{}", cache.width, cache.height);
}

/// Lakes and sea are known from the start: the water field may seed before the terrain passes run.
fn fill_water_classes(matrix: &mut ChunkCellMatrix, coord: IVec2, water: &WorldWaterGrid) {
    matrix.water = vec![Default::default(); matrix.elevation.len()];
    let origin = coord.as_uvec2() * CHUNK_TILES_SIM;
    for y in 0..matrix.size.y {
        for x in 0..matrix.size.x {
            let (wx, wy) = (origin.x + x, origin.y + y);
            if wx < water.width && wy < water.height {
                let i = matrix.idx(x, y);
                matrix.water[i] = water.classes[(wy * water.width + wx) as usize];
            }
        }
    }
}

/// Turn a generated world into tile entities for the map editor, whose brushes work on tiles.
pub fn open_world_in_tile_editor(
    commands: &mut Commands,
    cache: &WorldGenDenseTerrainCache,
    params: &mut WorldGenParams,
) {
    let root = commands
        .spawn((WorldMarker, Name::new("Edited world"), Transform::default(), Visibility::default()))
        .id();
    let width = cache.width.max(1);
    let mountain_threshold = params.mountain_threshold;
    let tiles: Vec<_> = (0..cache.elevation.len())
        .map(|i| {
            let (x, y) = (i as u32 % width, i as u32 / width);
            let (h, m, t) = (cache.elevation[i], cache.moisture[i], cache.temperature[i]);
            (
                TileMarker,
                TileRegionIndex(cache.region_index[i]),
                Transform::from_translation(Vec3::new(x as f32, h * 20.0, y as f32)),
                Height(h),
                Moisture(m),
                Temperature(t),
                TerrainType(cache.family[i]),
                classify_strategic_tile(h, m, t, mountain_threshold),
                ChildOf(root),
            )
        })
        .collect();
    commands.spawn_batch(tiles);
    params.field_storage = TerrainFieldStorage::PerTileEntities;
    commands.insert_resource(super::edited_ground::OpenedWorldGround(cache.clone()));
    commands.remove_resource::<WorldGenDenseTerrainCache>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID;

    fn cache(w: u32, h: u32) -> WorldGenDenseTerrainCache {
        let n = (w * h) as usize;
        WorldGenDenseTerrainCache {
            width: w,
            height: h,
            elevation: vec![0.5; n],
            moisture: vec![0.5; n],
            temperature: vec![0.5; n],
            family: vec![DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        }
    }

    #[test]
    fn a_played_world_gets_every_chunk_once_and_loses_them_with_its_terrain() {
        let mut app = App::new();
        app.insert_resource(State::new(BaseState::MainMenu))
            .init_resource::<DenseTerrainHydrationGate>()
            .insert_resource(cache(96, 70))
            .add_systems(Update, sync_world_chunks);
        let count = |app: &mut App| app.world_mut().query::<&Chunk>().iter(app.world()).count();
        app.update();
        assert_eq!(count(&mut app), 0, "not in the menu");
        app.insert_resource(State::new(BaseState::Simulation));
        app.update();
        app.update();
        assert_eq!(count(&mut app), 9, "3 x 3 chunks cover 96 x 70 tiles");
        app.world_mut().remove_resource::<WorldGenDenseTerrainCache>();
        app.update();
        assert_eq!(count(&mut app), 0);
    }

    /// The whole menu path after generation: chunks appear, take the carved ground, and the water
    /// field seeds from them with every river wet and fed.
    #[test]
    fn a_menu_world_starts_with_water_in_its_carved_rivers() {
        use crate::systems::water::{
            river_census, seed_surface_water_system, SurfaceWaterBaseflow, SurfaceWaterField,
            SurfaceWaterSeedLatch, WorldStaticWaterDepth,
        };
        use crate::terrain::generation::world_gen_dense_cache::hydrate_chunk_matrices_from_dense_terrain;
        use crate::terrain::generation::world_generator_enhanced::generated_world_for_tests;
        use crate::terrain::world_map_scale::TileExtentPreset;

        let (params, _, grid, cache) = generated_world_for_tests(7, TileExtentPreset::TacticalSmall);
        let depth = WorldStaticWaterDepth::from_water_grid(
            &grid,
            &cache.elevation,
            params.biome_tuning.shallow_water_height_max,
            params.elevation_range_m,
        );
        let bed: Vec<f32> = cache.elevation.iter().map(|e| e * params.elevation_range_m).collect();
        let mut app = App::new();
        app.insert_resource(State::new(BaseState::Simulation))
            .init_resource::<DenseTerrainHydrationGate>()
            .init_resource::<SurfaceWaterField>()
            .init_resource::<SurfaceWaterSeedLatch>()
            .init_resource::<SurfaceWaterBaseflow>()
            .insert_resource(params)
            .insert_resource(grid.clone())
            .insert_resource(cache)
            .insert_resource(depth)
            .add_systems(
                Update,
                (
                    sync_world_chunks,
                    hydrate_chunk_matrices_from_dense_terrain.before(seed_surface_water_system),
                    seed_surface_water_system,
                )
                    .chain(),
            );
        app.update();
        let field = app.world().resource::<SurfaceWaterField>();
        assert_eq!(field.bed_m, bed, "the field runs on the carved ground");
        assert!(!field.river_sources().is_empty());
        let c = river_census(field, &grid).unwrap();
        assert!(c.river_cells > 0 && c.river_wet == c.river_cells, "{c:?}");
    }

    #[test]
    fn the_map_editor_still_gets_one_tile_per_cell() {
        let mut app = App::new();
        app.insert_resource(cache(8, 4)).insert_resource(WorldGenParams {
            field_storage: TerrainFieldStorage::ChunkCellMatrixAuthoritative,
            ..Default::default()
        });
        app.add_systems(
            Update,
            |mut commands: Commands, cache: Res<WorldGenDenseTerrainCache>, mut params: ResMut<WorldGenParams>| {
                open_world_in_tile_editor(&mut commands, &cache, &mut params);
            },
        );
        app.update();
        assert_eq!(app.world_mut().query::<&TileMarker>().iter(app.world()).count(), 32);
        assert!(app.world().get_resource::<WorldGenDenseTerrainCache>().is_none());
        let storage = app.world().resource::<WorldGenParams>().field_storage;
        assert_eq!(storage, TerrainFieldStorage::PerTileEntities);
    }
}
