//! Into the map editor from the world generator, and out of it into the game or the main menu.
//! Road markers go with a played map and are laid through the corridor tool's checks and the
//! construction queue, as roads the map starts with (no bill).

use bevy::prelude::*;

use crate::construction::corridor_tool::{
    check_corridor_path, commit_corridor_path, CorridorToolKind, StretchVerdict,
};
use crate::construction::terrain_conform::{live_height_grid_ready, sample_height_norm};
use crate::construction::{
    execute_construction_plans_system, validate_construction_plans_system, ConstructionPlanQueue,
    ConstructionStatus, CorridorNetwork,
};
use crate::engine::states::WorldGenFlowState;
use crate::engine::{AppState, EditorTransition, UxBridgeSet};
use crate::gui::editor::world_gen_ui::CancelActiveWorldGenEvent;
use crate::gui::DeprecatedInteraction;
use crate::infrastructure::RoadTier;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::systems::sim_control::SimTick;
use crate::systems::water::WaterTileProbe;
use crate::terrain::family::default_terrain_families;
use crate::terrain::generation::edited_ground::{EditedGround, EditorTiles, OpenedWorldGround};
use crate::terrain::generation::world_chunks::open_world_in_tile_editor;
use crate::terrain::generation::world_generator_enhanced::{
    despawn_generated_world_entities, PlayEditedGround, WorldGenParams, WorldMarker,
};
use crate::terrain::generation::WorldGenDenseTerrainCache;

use super::road_markers::MapEditorRoadMarkerV1;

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
                carry_map_roads.run_if(crate::gui::map_editor_chrome_active),
            )
                .after(UxBridgeSet),
        );
        // A play that was given up must not put its roads into a later world.
        app.add_message::<CancelActiveWorldGenEvent>()
            .add_systems(OnEnter(AppState::Setup), drop_carried_roads)
            .add_systems(OnEnter(AppState::MapEditor), drop_carried_roads)
            .add_systems(Update, drop_carried_roads.run_if(on_message::<CancelActiveWorldGenEvent>))
            .add_systems(
                Update,
                (
                    lay_carried_map_roads.before(validate_construction_plans_system),
                    report_unlaid_map_roads.after(execute_construction_plans_system),
                )
                    .run_if(in_state(AppState::InGame))
                    .run_if(resource_exists::<CarriedMapRoads>),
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

/// Roads of the editor map on their way into the game.
#[derive(Resource, Debug, Default)]
struct CarriedMapRoads {
    /// Marker tiles in click order, until the roads are queued.
    tiles: Vec<UVec2>,
    /// Queued plan id and the middle tile of its stretch.
    queued: Vec<(u64, UVec2)>,
    /// Stretches the corridor checks refused: middle tile and why.
    refused: Vec<(UVec2, String)>,
}

/// The markers die with the editor's world, so their tiles are taken when Play is pressed.
fn carry_map_roads(
    mut commands: Commands,
    picks: Query<(&DeprecatedInteraction, &MapEditorLeavePick), Changed<DeprecatedInteraction>>,
    markers: Query<&MapEditorRoadMarkerV1>,
) {
    let play = picks
        .iter()
        .any(|(i, pick)| *i == DeprecatedInteraction::Pressed && *pick == MapEditorLeavePick::Play);
    if !play {
        return;
    }
    let mut placed: Vec<_> = markers.iter().collect();
    if placed.is_empty() {
        commands.remove_resource::<CarriedMapRoads>();
        return;
    }
    placed.sort_by_key(|m| m.placement_seq);
    let tiles = placed.iter().map(|m| UVec2::new(m.tile_x, m.tile_z)).collect();
    commands.insert_resource(CarriedMapRoads { tiles, ..default() });
}

fn drop_carried_roads(mut commands: Commands) {
    commands.remove_resource::<CarriedMapRoads>();
}

/// Ends of the straight runs through `tiles`, so a water crossing is judged as one stretch.
fn road_corners(tiles: &[UVec2]) -> Vec<IVec2> {
    let mut out: Vec<IVec2> = Vec::new();
    for p in tiles.iter().map(|t| t.as_ivec2()) {
        if out.last() == Some(&p) {
            continue;
        }
        while let [.., a, b] = out[..] {
            if (b - a).perp_dot(p - b) != 0 || (b - a).dot(p - b) <= 0 {
                break;
            }
            out.pop();
        }
        out.push(p);
    }
    out
}

/// Once the new world can answer for ground and water, check and queue the carried roads.
fn lay_carried_map_roads(
    mut carried: ResMut<CarriedMapRoads>,
    params: Res<WorldGenParams>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
    queue: Option<ResMut<ConstructionPlanQueue>>,
) {
    if carried.tiles.is_empty() {
        return;
    }
    let (Some(network), Some(mut queue)) = (network, queue) else {
        return;
    };
    if !live_height_grid_ready(heights.as_deref()) || !water.ready() {
        return;
    }
    let tiles = std::mem::take(&mut carried.tiles);
    let path: Vec<Vec2> = road_corners(&tiles).iter().map(|t| t.as_vec2() + Vec2::splat(0.5)).collect();
    let params = params.as_ref();
    let grid = heights.as_deref();
    let ground = |p: Vec2| sample_height_norm(p.x, p.y, params, grid) * params.elevation_range_m;
    let wet = |t: IVec2| water.depth_m(t);
    let kind = CorridorToolKind::Road(RoadTier::default());
    let map = UVec2::new(params.width, params.height);
    let checks = check_corridor_path(&path, kind, &ground, &wet, network.as_ref(), map);
    for check in &checks {
        let middle = ((check.a + check.b) * 0.5).as_uvec2();
        if let StretchVerdict::Blocked(why) = &check.verdict {
            carried.refused.push((middle, why.clone()));
            continue;
        }
        // One group per stretch: a refusal at the funnel costs that stretch only.
        if commit_corridor_path(std::slice::from_ref(check), kind, &mut queue) == 0 {
            continue;
        }
        if let Some(plan) = queue.plans.last_mut() {
            plan.charged = false;
            carried.queued.push((plan.id, middle));
        }
    }
}

/// Tell the player which parts of the map's roads are not there, once the queue has answered.
fn report_unlaid_map_roads(
    mut commands: Commands,
    mut carried: ResMut<CarriedMapRoads>,
    queue: Option<Res<ConstructionPlanQueue>>,
    mut log: Option<ResMut<PlayerEventLog>>,
    tick: Option<Res<SimTick>>,
) {
    let Some(queue) = queue.filter(|_| carried.tiles.is_empty()) else {
        return;
    };
    let status = |id: u64| queue.plans.iter().find(|p| p.id == id).map(|p| p.status);
    let waiting = |s| matches!(s, Some(ConstructionStatus::Requested | ConstructionStatus::Validated));
    if carried.queued.iter().any(|(id, _)| waiting(status(*id))) {
        return;
    }
    let CarriedMapRoads { queued, mut refused, .. } = std::mem::take(carried.as_mut());
    refused.extend(
        queued
            .into_iter()
            .filter(|(id, _)| status(*id) == Some(ConstructionStatus::Failed))
            .map(|(_, at)| (at, "the ground is taken by a building or its entrance".to_string())),
    );
    let tick = tick.map_or(0, |t| t.0);
    for (at, why) in refused {
        warn!("Map road not laid at tile ({}, {}): {why}", at.x, at.y);
        let Some(log) = log.as_deref_mut() else {
            continue;
        };
        push_player_event_row(
            log,
            PlayerEventRow {
                tick,
                category: PlayerEventCategory::Build,
                severity: PlayerEventSeverity::Warn,
                target_ref: format!("tile({},{})", at.x, at.y),
                label: format!("Map road not laid here: {why}"),
                effect_id: 0,
                parent_id: None,
                dispatch_ok: true,
            },
        );
    }
    commands.remove_resource::<CarriedMapRoads>();
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::construction::studio_entrance::DoorApproachBook;
    use crate::construction::{
        ActiveRailPlacement, ConstructionHistory, ConstructionWorldRevision, IntersectionRegistry,
    };
    use crate::strategic::CorridorConstructionBook;
    use crate::systems::ecology::PendingFuelBreaks;
    use crate::systems::transport::{
        TransportCostCache, TransportCostWeights, TransportEdgeDirectory, TransportFieldStore,
        TransportTopology,
    };
    use crate::systems::water::WorldStaticWaterDepth;
    use crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID;

    const W: u32 = 128;
    const H: u32 = 64;

    /// A flat map with 40 m deep water on `wet` tiles, and the construction funnel.
    fn game_app(markers: &[(u32, u32)], wet: impl Fn(u32, u32) -> bool) -> App {
        let n = (W * H) as usize;
        let depth_m = (0..W * H).map(|i| if wet(i % W, i / W) { 40.0 } else { 0.0 }).collect();
        let tiles = markers.iter().map(|&(x, z)| UVec2::new(x, z)).collect();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(WorldGenParams { width: W, height: H, ..Default::default() })
            .insert_resource(WorldGenDenseTerrainCache {
                width: W,
                height: H,
                elevation: vec![0.5; n],
                moisture: vec![0.5; n],
                temperature: vec![0.5; n],
                family: vec![DEFAULT_TERRAIN_FAMILY_ID; n],
                region_index: vec![0; n],
            })
            .insert_resource(WorldStaticWaterDepth { width: W, height: H, depth_m, stamp: 1 })
            .insert_resource(CarriedMapRoads { tiles, ..default() })
            .init_resource::<PlayerEventLog>()
            .init_resource::<ConstructionPlanQueue>()
            .init_resource::<CorridorNetwork>()
            .init_resource::<ConstructionWorldRevision>()
            .init_resource::<TransportTopology>()
            .init_resource::<TransportFieldStore>()
            .init_resource::<TransportEdgeDirectory>()
            .init_resource::<TransportCostCache>()
            .init_resource::<TransportCostWeights>()
            .init_resource::<CorridorConstructionBook>()
            .init_resource::<ActiveRailPlacement>()
            .init_resource::<IntersectionRegistry>()
            .init_resource::<ConstructionHistory>()
            .init_resource::<PendingFuelBreaks>()
            .add_systems(
                Update,
                (
                    lay_carried_map_roads,
                    validate_construction_plans_system,
                    execute_construction_plans_system,
                    report_unlaid_map_roads,
                )
                    .chain(),
            );
        app
    }

    fn notices(app: &App) -> Vec<(String, String)> {
        let log = app.world().resource::<PlayerEventLog>();
        log.rows.iter().map(|r| (r.target_ref.clone(), r.label.clone())).collect()
    }

    #[test]
    fn a_straight_run_of_markers_is_one_stretch() {
        let tiles = [(1, 1), (2, 1), (3, 1), (3, 1), (3, 2), (3, 3), (3, 2)].map(|(x, z)| UVec2::new(x, z));
        let want = [(1, 1), (3, 1), (3, 3), (3, 2)].map(|(x, z)| IVec2::new(x, z));
        assert_eq!(road_corners(&tiles), want);
    }

    #[test]
    fn map_roads_are_laid_without_a_bill() {
        let mut app = game_app(&[(10, 10), (11, 10), (12, 10), (30, 10), (30, 30)], |_, _| false);
        app.update();
        let segments = &app.world().resource::<CorridorNetwork>().segments;
        assert_eq!(segments.len(), 2);
        assert!(segments.iter().all(|s| !s.charged));
        assert!(notices(&app).is_empty());
        assert!(!app.world().contains_resource::<CarriedMapRoads>());
    }

    #[test]
    fn a_road_over_water_too_wide_to_bridge_is_reported() {
        let road = [(10, 40), (120, 40), (120, 5), (10, 5)];
        let mut app = game_app(&road, |x, z| (40..=100).contains(&x) && z < 20);
        app.update();
        assert_eq!(app.world().resource::<CorridorNetwork>().segments.len(), 2);
        let told = notices(&app);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0, "tile(65,5)");
        assert!(told[0].1.contains("no bridge type spans it"), "{}", told[0].1);
    }

    #[test]
    fn a_road_refused_by_the_queue_is_reported() {
        let mut app = game_app(&[(10, 10), (30, 10)], |_, _| false);
        let mut book = DoorApproachBook::default();
        book.reserve(7, vec![IVec2::new(20, 10)]);
        app.insert_resource(book);
        app.update();
        assert!(app.world().resource::<CorridorNetwork>().segments.is_empty());
        let told = notices(&app);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].1.contains("taken"), "{}", told[0].1);
    }

    #[test]
    fn play_takes_the_markers_in_click_order_and_a_bare_map_takes_none() {
        let mut app = App::new();
        app.add_systems(Update, carry_map_roads);
        let markers: Vec<Entity> = [(9, 1, 1), (4, 2, 0)]
            .map(|(x, z, seq)| {
                let marker = MapEditorRoadMarkerV1 { tile_x: x, tile_z: z, placement_seq: seq };
                app.world_mut().spawn(marker).id()
            })
            .to_vec();
        let button = app.world_mut().spawn((MapEditorLeavePick::Play, DeprecatedInteraction::Pressed)).id();
        app.update();
        let tiles = app.world().resource::<CarriedMapRoads>().tiles.clone();
        assert_eq!(tiles, [UVec2::new(4, 2), UVec2::new(9, 1)]);
        for marker in markers {
            app.world_mut().despawn(marker);
        }
        *app.world_mut().get_mut::<DeprecatedInteraction>(button).unwrap() = DeprecatedInteraction::Pressed;
        app.update();
        assert!(!app.world().contains_resource::<CarriedMapRoads>());
    }
}
