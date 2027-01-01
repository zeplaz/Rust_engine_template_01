//! The tool from pointer to book, without a game.

use super::plan::tests::{bend, road};
use super::*;
use crate::construction::{ConstructionAction, ConstructionActionKind, ConstructionHistory};
use crate::infrastructure::road_lamps::tests::directory;
use crate::infrastructure::road_lamps::RoadLampsPlugin;
use crate::io::save::{clear_street_lamp_books_on_hydrate_reset, PlayHydrateResetRequested, StreetLampsHydrateState, StreetLampsOverlaySnapshot};

fn app(mode: LampMode) -> App {
    let mut app = App::new();
    app.insert_resource(directory(&[(1, (0, 0), (10, 0)), (2, (10, 10), (10, 0))]))
        .add_plugins(RoadLampsPlugin)
        .insert_resource(StreetLampCorridorBook { rows: bend(), revision: 1 })
        .insert_resource(ActiveBuildTool { tool: BuildTool::Lamps, ..default() })
        .insert_resource(LampToolState { mode, gap_m: 32.0, ..default() })
        .insert_resource(FrontMapCursor { xy: None, free: true, px_per_tile: 20.0 })
        .init_resource::<LampToolRoads>()
        .init_resource::<LampPreview>()
        .init_resource::<ConstructionHistory>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(
            Update,
            (
                lamp_tool_escape_system,
                sync_lamp_tool_roads_system,
                lamp_tool_pointer_system,
                preview_lamp_tool_system,
                commit_lamp_tool_system,
            )
                .chain(),
        );
    app
}

fn at(app: &mut App, x: f32, y: f32) {
    app.world_mut().resource_mut::<FrontMapCursor>().xy = Some(Vec2::new(x, y));
}

fn frame(app: &mut App) {
    app.update();
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().clear();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
}

fn drag(app: &mut App, from: (f32, f32), to: (f32, f32)) {
    at(app, from.0, from.1);
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    frame(app);
    at(app, to.0, to.1);
    frame(app);
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    frame(app);
}

fn tap(app: &mut App, key: KeyCode) {
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
    frame(app);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(key);
    frame(app);
}

fn book(app: &App) -> StreetLampPaintBook {
    app.world().resource::<StreetLampPaintBook>().clone()
}

fn state(app: &mut App) -> Mut<'_, LampToolState> {
    app.world_mut().resource_mut::<LampToolState>()
}

fn tool(app: &App) -> BuildTool {
    app.world().resource::<ActiveBuildTool>().tool
}

#[test]
fn the_preview_changes_nothing_until_the_button_goes_up() {
    let mut app = app(LampMode::Add);
    at(&mut app, 1.5, 0.9);
    frame(&mut app);
    assert_eq!(app.world().resource::<LampPreview>().lamps.len(), 1, "one lamp under the pointer");
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    frame(&mut app);
    at(&mut app, 7.5, 0.9);
    frame(&mut app);
    assert_eq!(app.world().resource::<LampPreview>().lamps.len(), 4);
    assert!(book(&app).hand.is_empty());
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    frame(&mut app);
    assert_eq!(book(&app).hand.len(), 4);
    assert_eq!(tool(&app), BuildTool::Lamps, "the tool stays for the next row");
}

#[test]
fn a_panel_under_the_pointer_keeps_the_click() {
    let mut app = app(LampMode::Add);
    app.world_mut().resource_mut::<FrontMapCursor>().free = false;
    drag(&mut app, (1.5, 0.9), (7.5, 0.9));
    assert!(book(&app).hand.is_empty());
    // Begun on the map and let go over the panel.
    app.world_mut().resource_mut::<FrontMapCursor>().free = true;
    at(&mut app, 1.5, 0.9);
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    frame(&mut app);
    app.world_mut().resource_mut::<FrontMapCursor>().free = false;
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    frame(&mut app);
    assert!(book(&app).hand.is_empty());
}

#[test]
fn lamps_put_up_moved_and_taken_away_are_the_same_after_a_load() {
    let mut app = app(LampMode::Add);
    drag(&mut app, (1.5, 0.9), (9.5, 0.9));
    assert_eq!(book(&app).hand.len(), 5);
    state(&mut app).mode = LampMode::Move;
    drag(&mut app, (3.5, 0.83), (4.5, 0.2));
    state(&mut app).mode = LampMode::Remove;
    drag(&mut app, (9.5, 0.83), (9.5, 0.83));
    let done = book(&app);
    assert_eq!(done.hand.len(), 4);
    assert!(done.hand.iter().any(|l| l.place().distance(Vec2::new(4.5, 0.5)) < 1e-3 && l.right), "{:?}", done.hand);
    let history = app.world().resource::<ConstructionHistory>();
    assert_eq!(history.undo_stack.len(), 3, "one step each, also for the row");

    let text = ron::ser::to_string(&StreetLampsOverlaySnapshot::capture(&done, &StreetLampResidualBook::default())).unwrap();
    let mut loaded = StreetLampPaintBook::default();
    ron::from_str::<StreetLampsOverlaySnapshot>(&text).unwrap().apply(&mut loaded, &mut StreetLampResidualBook::default());
    assert_eq!(loaded.choices(), done.choices());
}

#[test]
fn a_new_game_forgets_the_lamp_steps() {
    let mut app = App::new();
    let mut history = ConstructionHistory::default();
    history.push(ConstructionAction::Zones { entities: Vec::new() }, ConstructionActionKind::Zone);
    history.push(ConstructionAction::Lamps(Box::default()), ConstructionActionKind::Lamps);
    app.insert_resource(history)
        .insert_resource(PlayHydrateResetRequested(true))
        .init_resource::<StreetLampsHydrateState>()
        .add_systems(Update, clear_street_lamp_books_on_hydrate_reset);
    app.update();
    let left = &app.world().resource::<ConstructionHistory>().undo_stack;
    assert!(matches!(left.as_slice(), [ConstructionAction::Zones { .. }]));
}

#[test]
fn escape_drops_the_row_first_and_then_the_tool() {
    let mut app = app(LampMode::Add);
    at(&mut app, 1.5, 0.9);
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    frame(&mut app);
    at(&mut app, 7.5, 0.9);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
    frame(&mut app);
    assert!(!app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::Escape), "no pause menu");
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    frame(&mut app);
    assert!(book(&app).hand.is_empty());
    assert_eq!(tool(&app), BuildTool::Lamps);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(tool(&app), BuildTool::None);
}

#[test]
fn the_flat_map_takes_its_roads_from_the_network() {
    use crate::infrastructure::RoadTier;
    use crate::strategic::BuildSiteTile;
    let t = |x, z| BuildSiteTile { x, z };
    let mut network = CorridorNetwork::default();
    let paved = network.add_segment(CorridorKind::Road { tier: RoadTier::Paved, lanes: 2 }, t(0, 0), t(4, 0)).expect("road");
    let dirt = network.add_segment(CorridorKind::Road { tier: RoadTier::Dirt, lanes: 2 }, t(0, 5), t(4, 5)).expect("road");
    let edges = edges_by_ends(&directory(&[(1, (4, 0), (0, 0)), (2, (0, 5), (4, 5))]));
    for id in [paved, dirt] {
        network.finish_works(id);
    }
    let rows = rows_of_network(&network, &edges);
    assert_eq!(rows.len(), 1, "a dirt road has no lamps");
    assert_eq!((rows[0].edge, rows[0].seg.a), (1, road(1, Vec2::new(0.5, 0.5), Vec2::new(4.5, 0.5)).seg.a));
}

#[test]
fn panel_systems_have_disjoint_queries() {
    use crate::gui::style::widgets::test_support::init_ok;
    init_ok(panel::lamp_panel_buttons_system);
    init_ok(panel::sync_lamp_panel_system);
    init_ok(panel::refresh_lamp_panel_system);
    init_ok(panel::place_lamp_panel_system);
    init_ok(draw_lamp_tool_system);
    init_ok(preview_lamp_tool_system);
}
