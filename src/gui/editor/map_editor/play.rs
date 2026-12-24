//! Into the map editor from the world generator, and out of it into the game or the main menu.

use bevy::prelude::*;

use crate::engine::states::WorldGenFlowState;
use crate::engine::{EditorTransition, UxBridgeSet};
use crate::gui::DeprecatedInteraction;
use crate::terrain::family::default_terrain_families;
use crate::terrain::generation::edited_ground::{EditedGround, EditorTiles, OpenedWorldGround};
use crate::terrain::generation::world_chunks::open_world_in_tile_editor;
use crate::terrain::generation::world_generator_enhanced::{
    despawn_generated_world_entities, PlayEditedGround, WorldGenParams, WorldMarker,
};
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// Map editor button that leaves the editor.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapEditorLeavePick {
    Play,
    MainMenu,
}

pub struct MapEditorPlayPlugin;

impl Plugin for MapEditorPlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                open_generated_world_in_editor.run_if(in_state(WorldGenFlowState::FullReady)),
                leave_map_editor.run_if(crate::gui::map_editor_chrome_active),
            )
                .after(UxBridgeSet),
        );
    }
}

/// The full world the player asked to edit is ready.
fn open_generated_world_in_editor(
    mut commands: Commands,
    terrain: Option<Res<WorldGenDenseTerrainCache>>,
    mut params: ResMut<WorldGenParams>,
    mut to: EditorTransition,
) {
    let Some(terrain) = terrain.filter(|_| to.latch.open_in_editor) else {
        return;
    };
    open_world_in_tile_editor(&mut commands, &terrain, &mut params);
    to.open_editor();
}

fn leave_map_editor(
    mut commands: Commands,
    picks: Query<(&DeprecatedInteraction, &MapEditorLeavePick), Changed<DeprecatedInteraction>>,
    tiles: EditorTiles,
    world: Query<Entity, With<WorldMarker>>,
    params: Res<WorldGenParams>,
    opened: Option<Res<OpenedWorldGround>>,
    mut play: MessageWriter<PlayEditedGround>,
    mut to: EditorTransition,
) {
    let pressed = picks.iter().find(|(i, _)| **i == DeprecatedInteraction::Pressed);
    match pressed.map(|(_, pick)| *pick) {
        Some(MapEditorLeavePick::Play) => {
            let Some(ground) = EditedGround::from_editor_tiles(
                &params,
                opened.as_deref(),
                default_terrain_families(),
                tiles.iter(),
            ) else {
                warn!("Play this map: the editor holds no complete map. Load one or open a generated world.");
                return;
            };
            play.write(PlayEditedGround(ground));
            to.play_edited_map();
        }
        Some(MapEditorLeavePick::MainMenu) => {
            despawn_generated_world_entities(&mut commands, &world);
            to.main_menu();
        }
        None => {}
    }
}
