//! Playing a map from the map editor. The editor only knows ground height and terrain family, so its
//! edits go back through the generation job, which lays rivers, lakes, water and towns on them exactly
//! as for a new world.
//!
//! A world opened from the generator already has its riverbeds cut. Its edits are therefore kept as
//! changes against the ground as it was opened and applied to the uncut ground: an unedited map plays
//! as the same world, and its rivers are not cut a second time.

use bevy::prelude::*;

use super::world_gen_dense_cache::WorldGenDenseTerrainCache;
use super::world_generator_enhanced::{Height, TerrainType, TileMarker, WorldGenParams};
use crate::terrain::family::{TerrainFamilyId, TerrainFamilyRegistry};
use crate::terrain::material::ground_display::is_water_family;

/// The ground of a generated world as the map editor opened it. Dropped when another map is loaded.
#[derive(Resource)]
pub struct OpenedWorldGround(pub WorldGenDenseTerrainCache);

/// Ground from the map editor, row-major, for one full generation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditedGround {
    /// Heights are changes to the generated ground instead of the ground itself.
    pub relative: bool,
    /// Normalized height, or its change.
    pub height: Vec<f32>,
    /// Painted terrain, where it differs from the generated one.
    pub family: Vec<Option<TerrainFamilyId>>,
}

impl EditedGround {
    #[must_use]
    pub fn height_on(&self, i: usize, generated: f32) -> f32 {
        if self.relative { (generated + self.height[i]).clamp(0.0, 1.0) } else { self.height[i] }
    }

    /// `None` when the editor holds no complete map of the current size.
    #[must_use]
    pub fn from_editor_tiles<'a>(
        params: &WorldGenParams,
        opened: Option<&OpenedWorldGround>,
        families: &TerrainFamilyRegistry,
        tiles: impl Iterator<Item = (&'a Transform, &'a Height, &'a TerrainType)>,
    ) -> Option<Self> {
        let (w, h) = (params.width as usize, params.height as usize);
        let opened = opened.map(|o| &o.0).filter(|o| o.elevation.len() == w * h);
        let mut out = Self {
            relative: opened.is_some(),
            height: vec![0.0; w * h],
            family: vec![None; w * h],
        };
        let mut seen = vec![false; w * h];
        for (at, height, family) in tiles {
            let (x, y) = (at.translation.x.round(), at.translation.z.round());
            if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
                continue;
            }
            let i = y as usize * w + x as usize;
            seen[i] = true;
            match opened {
                Some(o) => {
                    out.height[i] = height.0 - o.elevation[i];
                    out.family[i] = (family.0 != o.family[i]).then_some(family.0);
                }
                // A river in a loaded map finds its own way again, so its old bed is not painted wet.
                None => {
                    out.height[i] = height.0;
                    out.family[i] = (!is_water_family(families, family.0)).then_some(family.0);
                }
            }
        }
        (!seen.is_empty() && seen.iter().all(|s| *s)).then_some(out)
    }
}

/// Tiles of the map editor.
pub type EditorTiles<'w, 's> =
    Query<'w, 's, (&'static Transform, &'static Height, &'static TerrainType), With<TileMarker>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::family::default_terrain_families;
    use crate::terrain::generation::water_class::WaterClass;
    use crate::terrain::generation::world_generator_enhanced::{
        edited_world_for_tests, generated_world_for_tests,
    };
    use crate::terrain::world_map_scale::TileExtentPreset;

    type Tiles = Vec<(Transform, Height, TerrainType)>;

    fn editor_tiles(cache: &WorldGenDenseTerrainCache) -> Tiles {
        (0..cache.elevation.len())
            .map(|i| {
                let (x, y) = (i as u32 % cache.width, i as u32 / cache.width);
                (
                    Transform::from_xyz(x as f32, 0.0, y as f32),
                    Height(cache.elevation[i]),
                    TerrainType(cache.family[i]),
                )
            })
            .collect()
    }

    fn ground(p: &WorldGenParams, opened: Option<&OpenedWorldGround>, tiles: &Tiles) -> Option<EditedGround> {
        let tiles = tiles.iter().map(|(t, h, f)| (t, h, f));
        EditedGround::from_editor_tiles(p, opened, default_terrain_families(), tiles)
    }

    const SMALL: TileExtentPreset = TileExtentPreset::TacticalSmall;

    #[test]
    fn a_map_opened_and_left_alone_plays_as_the_same_world() {
        let (p, _, water, cache) = generated_world_for_tests(7, SMALL);
        let tiles = editor_tiles(&cache);
        let edited = ground(&p, Some(&OpenedWorldGround(cache.clone())), &tiles).unwrap();
        let (_, _, again, played) = edited_world_for_tests(7, SMALL, Some(&edited));
        assert_eq!(water.classes, again.classes);
        assert_eq!(cache.elevation, played.elevation);
        assert_eq!(cache.family, played.family);
    }

    #[test]
    fn a_hill_raised_on_a_river_sends_the_river_around_it() {
        let (p, hydro, _, cache) = generated_world_for_tests(7, SMALL);
        let river = hydro.rivers.iter().max_by_key(|r| r.len()).unwrap();
        let (cx, cy) = river[river.len() / 2];
        let mut tiles = editor_tiles(&cache);
        for (at, height, _) in &mut tiles {
            let away = at.translation.xz().distance(Vec2::new(cx as f32, cy as f32));
            height.0 += 0.2 * (1.0 - away / 10.0).max(0.0);
        }
        let edited = ground(&p, Some(&OpenedWorldGround(cache)), &tiles).unwrap();
        let (_, _, water, _) = edited_world_for_tests(7, SMALL, Some(&edited));
        let hilltop = (cy as u32 * p.width + cx as u32) as usize;
        assert!(!water.classes[hilltop].is_open_water());
        assert!(water.classes.contains(&WaterClass::River));
    }

    #[test]
    fn a_loaded_map_gets_rivers_and_a_partial_one_is_refused() {
        let (p, _, _, cache) = generated_world_for_tests(7, SMALL);
        let mut tiles = editor_tiles(&cache);
        let edited = ground(&p, None, &tiles).unwrap();
        let (_, _, water, _) = edited_world_for_tests(7, SMALL, Some(&edited));
        assert!(water.classes.contains(&WaterClass::River));
        tiles.pop();
        assert!(ground(&p, None, &tiles).is_none());
        assert!(ground(&p, None, &Vec::new()).is_none());
    }
}
