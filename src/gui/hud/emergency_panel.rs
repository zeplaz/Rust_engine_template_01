//! Emergency panel (Bevy UI): the fire department at the foot of the build rail.
//!
//! The player picks how many engines go and how wide an area they cover, presses **Dispatch** and
//! clicks the map ([`BuildTool::FireCall`]). While pointing, the edge of the area is drawn and the panel says
//! what burns in it. The panel can be dragged and stays where it was put. Open calls are listed with what their engines do and a **Recall** button.
//!
//! Writes only its own state, the armed tool and [`FireDispatchRequest`]s.

use bevy::prelude::*;

use crate::construction::{ActiveBuildTool, BuildTool};
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineState};
use crate::economy::logistics::orders::LogisticsOrdersSnapshotRes;
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::hud::build_rail::{BUILD_PICKER_SHEET_GAP_PX, BUILD_RAIL_W_PX};
use crate::gui::hud::panel_drag::{drag_hud_panels_system, HudPanelDrag};
use crate::gui::hud::sim_build_picker_sheet::SimBuildPickerState;
use crate::gui::hud::simulation_pointer_gate::PointerGateSet;
use crate::gui::in_game_hud::{CENTER_ROW_EDGE_PAD_PX, SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX};
use crate::gui::style::widgets::{
    counted, panel_bundle, spawn_button, spawn_header, spawn_note, spawn_section_header, ui_button_fired, UiButton,
    UiButtonVariant, UiKit, UiTooltip, GAP,
};
use crate::gui::style::CmdUiMonoFont;
use crate::gui::{DeprecatedInteraction, UiPalette};
use crate::systems::fire::entity_exposure::tile_center_world_m;
use crate::systems::fire::fire_department::{
    engine_count, station_count, FireCall, FireDepartmentBook, FireDispatchRequest, FireTargetKind, FireTargets, CALLS_MAX,
};

const PANEL_W_PX: f32 = 300.0;
const ENGINES_MAX: u8 = 12;
/// Radius of a call (m): narrowest, step, widest.
const RADIUS_M: (f32, f32, f32) = (32.0, 16.0, 192.0);

/// What the player has set.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct EmergencyPanelState {
    pub open: bool,
    pub engines: u8,
    pub radius_m: f32,
    /// How far the player has dragged the panel from its first place (px).
    pub moved_px: Vec2,
}

impl Default for EmergencyPanelState {
    fn default() -> Self {
        Self { open: false, engines: 2, radius_m: 80.0, moved_px: Vec2::ZERO }
    }
}

/// Everything the panel shows. It is drawn again when this changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmergencyView {
    pub status: String,
    pub engines: u8,
    pub radius_m: f32,
    /// The map click is awaited.
    pub picking: bool,
    /// Why no engine can be sent.
    pub problem: Option<&'static str>,
    pub here: Option<String>,
    pub calls: Vec<(u32, String)>,
}

/// What burns, in words. Hot tanks first: they are what bursts next.
#[must_use]
pub fn fires_line<'a>(fires: impl Iterator<Item = &'a crate::systems::fire::fire_department::FireTarget>) -> String {
    let (mut tanks, mut pools, mut ground) = (0, 0, 0);
    for fire in fires {
        *match fire.kind {
            FireTargetKind::HotTank => &mut tanks,
            FireTargetKind::Pool => &mut pools,
            FireTargetKind::Ground => &mut ground,
        } += 1;
    }
    let mut parts = Vec::new();
    if tanks > 0 {
        parts.push(counted(tanks, "hot tank"));
    }
    if pools > 0 {
        parts.push("burning fuel".to_owned());
    }
    if ground > 0 {
        parts.push(format!("{} burning", counted(ground, "tile")));
    }
    if parts.is_empty() { "nothing burning".to_owned() } else { parts.join(", ") }
}

/// What the engines of a call are doing.
#[must_use]
pub fn call_line(call: &FireCall, snap: &LogisticsOrdersSnapshot) -> String {
    let state = |id| snap.machines.iter().find(|m| m.id == id).map(|m| m.state);
    let filling = call.engines.values().filter(|e| e.refilling).count();
    let there = call.engines.iter().filter(|(id, e)| !e.refilling && state(**id) == Some(MachineState::OnSite)).count();
    let coming = call.engines.len() - filling - there;
    let mut parts = Vec::new();
    for (n, what) in [(there, if call.fought { "at the fire" } else { "standing by" }), (coming, "on the way"), (filling, "refilling")] {
        if n > 0 {
            parts.push(format!("{n} {what}"));
        }
    }
    let missing = usize::from(call.wanted).saturating_sub(call.engines.len());
    if missing > 0 {
        parts.push(format!("waiting for {missing} more"));
    }
    if call.out_of_reach {
        parts.push("no road close enough to the fire".to_owned());
    }
    format!("Call {}, {:.0} m: {}", call.id, call.radius_m, parts.join(", "))
}

#[must_use]
pub fn emergency_view(
    state: &EmergencyPanelState,
    picking: bool,
    aim: Option<Vec2>,
    snap: &LogisticsOrdersSnapshot,
    book: &FireDepartmentBook,
    fires: &FireTargets,
) -> EmergencyView {
    let me = OwnerId::PLAYER;
    let (stations, (free, all)) = (station_count(snap, me), engine_count(book, snap, me));
    let calls: Vec<&FireCall> = book.calls.iter().filter(|c| c.owner == me).collect();
    EmergencyView {
        status: format!("{}: {free} of {} free", counted(stations, "fire station"), counted(all, "engine")),
        engines: state.engines,
        radius_m: state.radius_m,
        picking,
        problem: if stations == 0 {
            Some("No fire station yet. Build one from Zones, under Civic.")
        } else if free == 0 {
            Some("Every engine is out. Recall one or wait.")
        } else if calls.len() >= CALLS_MAX {
            Some("Too many open calls. Recall one first.")
        } else {
            None
        },
        here: picking.then(|| match aim {
            Some(at) => format!("Here: {}", fires_line(fires.within(at, state.radius_m))),
            None => "Click the place on the map. Right-click cancels.".to_owned(),
        }),
        calls: calls.iter().map(|c| (c.id, call_line(c, snap))).collect(),
    }
}

/// The button on the rail.
#[derive(Component)]
pub struct EmergencyRailButton;

#[derive(Component)]
pub struct EmergencyPanelRoot;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum EmergencyControl {
    Close,
    Engines(i8),
    Radius(f32),
    Dispatch,
    Recall(u32),
}

fn aim_tile(tool: &ActiveBuildTool, cursor: &FrontMapCursor) -> Option<IVec2> {
    cursor.xy.filter(|_| tool.tool == BuildTool::FireCall && cursor.free).map(|xy| xy.floor().as_ivec2())
}

/// Rail button and panel buttons.
pub fn emergency_buttons_system(
    rail: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<EmergencyRailButton>)>,
    controls: Query<(&DeprecatedInteraction, &UiButton, &EmergencyControl), Changed<DeprecatedInteraction>>,
    mut state: ResMut<EmergencyPanelState>,
    mut tool: ResMut<ActiveBuildTool>,
    mut picker: ResMut<SimBuildPickerState>,
    mut requests: MessageWriter<FireDispatchRequest>,
) {
    let mut open = state.open;
    if rail.iter().any(|(i, b)| ui_button_fired(i, b)) {
        open = !open;
        if open && picker.open {
            picker.close();
        }
    } else if open && picker.is_changed() && picker.open {
        open = false;
    }
    for (_, _, control) in controls.iter().filter(|(i, b, _)| ui_button_fired(i, b)) {
        match *control {
            EmergencyControl::Close => open = false,
            EmergencyControl::Engines(by) => state.engines = state.engines.saturating_add_signed(by).clamp(1, ENGINES_MAX),
            EmergencyControl::Radius(by) => state.radius_m = (state.radius_m + by).clamp(RADIUS_M.0, RADIUS_M.2),
            EmergencyControl::Dispatch => {
                let on = tool.tool != BuildTool::FireCall;
                tool.clear_building_intent();
                tool.tool = if on { BuildTool::FireCall } else { BuildTool::None };
            }
            EmergencyControl::Recall(call) => {
                requests.write(FireDispatchRequest::Recall { owner: OwnerId::PLAYER, call });
            }
        }
    }
    if open != state.open {
        state.open = open;
        if !open && tool.tool == BuildTool::FireCall {
            tool.tool = BuildTool::None;
        }
    }
}

/// The map click that sends the engines. Right button puts the tool away.
pub fn fire_call_click_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    state: Res<EmergencyPanelState>,
    mut tool: ResMut<ActiveBuildTool>,
    mut requests: MessageWriter<FireDispatchRequest>,
) {
    if tool.tool != BuildTool::FireCall {
        return;
    }
    if buttons.just_pressed(MouseButton::Right) {
        tool.tool = BuildTool::None;
    } else if let Some(tile) = aim_tile(&tool, &cursor).filter(|_| buttons.just_pressed(MouseButton::Left)) {
        requests.write(FireDispatchRequest::Send {
            owner: OwnerId::PLAYER,
            tile: tile.to_array(),
            radius_m: state.radius_m,
            engines: state.engines,
        });
        tool.tool = BuildTool::None;
    }
}

/// Edges to draw on the map: middle and radius (m). Sole writer: [`mark_fire_calls_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FireCallRings(pub Vec<(Vec2, f32)>);

/// While the panel is open: the edge of every open call, and of the area under the pointer.
pub fn mark_fire_calls_system(
    tool: Res<ActiveBuildTool>,
    cursor: Res<FrontMapCursor>,
    state: Res<EmergencyPanelState>,
    book: Res<FireDepartmentBook>,
    mut rings: ResMut<FireCallRings>,
) {
    let mut next = Vec::new();
    if state.open {
        next.extend(book.calls.iter().filter(|c| c.owner == OwnerId::PLAYER).map(|c| (c.centre_m(), c.radius_m)));
        next.extend(aim_tile(&tool, &cursor).map(|tile| (tile_center_world_m(tile), state.radius_m)));
    }
    if rings.0 != next {
        rings.0 = next;
    }
}

/// Draws the panel, again whenever what it shows changes.
pub fn sync_emergency_panel_system(
    mut commands: Commands,
    state: Res<EmergencyPanelState>,
    pointer: (Res<ActiveBuildTool>, Res<FrontMapCursor>),
    orders: (Option<Res<LogisticsOrdersSnapshotRes>>, Res<FireDepartmentBook>, Res<FireTargets>),
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    mut rail: Query<&mut UiButton, With<EmergencyRailButton>>,
    roots: Query<Entity, With<EmergencyPanelRoot>>,
    mut shown: Local<Option<EmergencyView>>,
) {
    for mut button in &mut rail {
        if button.selected != state.open {
            button.selected = state.open;
        }
    }
    let (Some(palette), Some(mono)) = style else { return };
    let empty = LogisticsOrdersSnapshot::default();
    let snap = orders.0.as_deref().map_or(&empty, |s| &s.0);
    let picking = pointer.0.tool == BuildTool::FireCall;
    let aim = aim_tile(&pointer.0, &pointer.1).map(tile_center_world_m);
    let view = state.open.then(|| emergency_view(&state, picking, aim, snap, &orders.1, &orders.2));
    if *shown == view && roots.is_empty() == view.is_none() {
        return;
    }
    if let Some(view) = &view {
        let kit = UiKit::new(&palette, mono.0.clone());
        // The panel itself stays: one taken away under the pointer would end the player's drag.
        let root = roots.iter().next().unwrap_or_else(|| spawn_root(&mut commands, &kit, state.moved_px));
        commands.entity(root).despawn_related::<Children>().with_children(|root| fill_panel(root, &kit, view));
    } else {
        roots.iter().for_each(|root| commands.entity(root).despawn());
    }
    *shown = view;
}

fn spawn_choice(root: &mut ChildSpawnerCommands<'_>, kit: &UiKit, label: &str, value: String, down: EmergencyControl, up: EmergencyControl) {
    let row = Node { width: Val::Percent(100.0), align_items: AlignItems::Center, column_gap: Val::Px(GAP), ..default() };
    root.spawn(row).with_children(|row| {
        let font = kit.text_font(crate::gui::style::widgets::FONT_BODY);
        row.spawn((
            Text::new(label),
            font.clone(),
            TextColor(kit.palette.bevy_text_muted()),
            Node { flex_grow: 1.0, ..default() },
        ));
        spawn_button(row, kit, "-", UiButton::new(UiButtonVariant::Normal), down);
        row.spawn((
            Text::new(value),
            font,
            TextColor(kit.palette.bevy_primary_text()),
            Node { width: Val::Px(56.0), ..default() },
            TextLayout::justify(Justify::Center),
        ));
        spawn_button(row, kit, "+", UiButton::new(UiButtonVariant::Normal), up);
    });
}

/// Where the panel stands: beside the rail, moved by what the player dragged it.
fn panel_corner(moved_px: Vec2) -> Vec2 {
    let beside_rail = CENTER_ROW_EDGE_PAD_PX + BUILD_RAIL_W_PX + BUILD_PICKER_SHEET_GAP_PX;
    Vec2::new(beside_rail, SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX + 160.0) + moved_px
}

/// Keeps the panel where the player drags it, and remembers it for the next time it opens.
pub fn place_emergency_panel_system(
    mut state: ResMut<EmergencyPanelState>,
    mut roots: Query<(&mut Node, &HudPanelDrag), (With<EmergencyPanelRoot>, Changed<HudPanelDrag>)>,
) {
    for (mut node, drag) in &mut roots {
        let corner = panel_corner(drag.offset);
        (node.left, node.top) = (Val::Px(corner.x), Val::Px(corner.y));
        if state.moved_px != drag.offset {
            state.moved_px = drag.offset;
        }
    }
}

fn spawn_root(commands: &mut Commands, kit: &UiKit, moved_px: Vec2) -> Entity {
    let corner = panel_corner(moved_px);
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(corner.x),
        top: Val::Px(corner.y),
        width: Val::Px(PANEL_W_PX),
        ..default()
    };
    let drag = HudPanelDrag { offset: moved_px, ..HudPanelDrag::card() };
    commands.spawn((EmergencyPanelRoot, panel_bundle(kit.palette, node), drag, ZIndex(950), Name::new("emergency_panel"))).id()
}

fn fill_panel(root: &mut ChildSpawnerCommands<'_>, kit: &UiKit, view: &EmergencyView) {
    spawn_header(root, kit, "Emergency", (), Some(EmergencyControl::Close));
    spawn_note(root, kit, &view.status, false, ());
    spawn_choice(root, kit, "Engines to send", view.engines.to_string(), EmergencyControl::Engines(-1), EmergencyControl::Engines(1));
    let step = RADIUS_M.1;
    spawn_choice(root, kit, "Area radius", format!("{:.0} m", view.radius_m), EmergencyControl::Radius(-step), EmergencyControl::Radius(step));
    let word = if view.picking { "Cancel" } else { "Dispatch" };
    let button = UiButton::new(UiButtonVariant::Primary).selected(view.picking).disabled(view.problem.is_some() && !view.picking);
    spawn_button(root, kit, word, button, EmergencyControl::Dispatch)
        .insert(UiTooltip("Then click the place on the map. The engines fight every fire in the area.".into()));
    for line in view.problem.into_iter().chain(view.here.as_deref()) {
        spawn_note(root, kit, line, false, ());
    }
    spawn_section_header(root, kit, "Calls");
    if view.calls.is_empty() {
        spawn_note(root, kit, "No engines are out.", true, ());
    }
    for (id, line) in &view.calls {
        spawn_note(root, kit, line, false, ());
        spawn_button(root, kit, "Recall", UiButton::new(UiButtonVariant::Normal), EmergencyControl::Recall(*id));
    }
}

/// The rail button, under the build slots.
pub fn spawn_emergency_rail_button(rail: &mut ChildSpawnerCommands<'_>, kit: &UiKit) {
    spawn_button(rail, kit, "Emergency", UiButton::new(UiButtonVariant::Normal), EmergencyRailButton).insert((
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(crate::gui::hud::build_rail::BUILD_RAIL_SLOT_MIN_H_PX),
            justify_content: JustifyContent::FlexStart,
            ..crate::gui::style::widgets::button_node()
        },
        UiTooltip("Fire engines: send them to a place".into()),
    ));
}

pub struct EmergencyPanelPlugin;

impl Plugin for EmergencyPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EmergencyPanelState>().init_resource::<FireCallRings>().add_systems(
            Update,
            (
                (fire_call_click_system, emergency_buttons_system, sync_emergency_panel_system).chain().after(PointerGateSet::Publish),
                mark_fire_calls_system.after(emergency_buttons_system),
                place_emergency_panel_system.after(drag_hud_panels_system).before(sync_emergency_panel_system),
            )
                .run_if(crate::gui::ui_gates::in_simulation_or_editor),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_panel_moves_and_opens_again_where_it_was_left() {
        let mut app = App::new();
        app.init_resource::<EmergencyPanelState>().add_systems(Update, place_emergency_panel_system);
        let drag = HudPanelDrag { offset: Vec2::new(220.0, -40.0), ..HudPanelDrag::card() };
        let root = app.world_mut().spawn((EmergencyPanelRoot, Node::default(), drag)).id();
        app.update();
        let corner = panel_corner(drag.offset);
        let node = app.world().get::<Node>(root).unwrap();
        assert_eq!((node.left, node.top), (Val::Px(corner.x), Val::Px(corner.y)));
        assert_eq!(app.world().resource::<EmergencyPanelState>().moved_px, drag.offset);
    }
    use crate::economy::logistics::orders::model::{MachineKind, SiteId, VehicleId};
    use crate::economy::logistics::orders::snapshot::{MachineRow, SiteRole, SiteRow};
    use crate::systems::fire::fire_department::FireTarget;

    fn town(engines: u32) -> LogisticsOrdersSnapshot {
        let site = SiteRow {
            id: SiteId(1),
            name: "Fire station".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::FireStation,
            world_xz: [0.0, 0.0],
            tile: [0, 0],
            stock: Vec::new(),
            priority: 8,
        };
        let engine = |id| MachineRow {
            id: VehicleId(id),
            owner: OwnerId::PLAYER,
            kind: MachineKind::FireEngine,
            home: SiteId(1),
            state: MachineState::InYard,
            tile: None,
            confirmed_pose_m: None,
            held: false,
        };
        LogisticsOrdersSnapshot { sites: vec![site], machines: (1..=engines).map(engine).collect(), ..Default::default() }
    }

    fn view(snap: &LogisticsOrdersSnapshot, book: &FireDepartmentBook) -> EmergencyView {
        emergency_view(&EmergencyPanelState::default(), false, None, snap, book, &FireTargets::default())
    }

    #[test]
    fn the_panel_says_why_nobody_can_be_sent() {
        let book = FireDepartmentBook::default();
        assert!(view(&LogisticsOrdersSnapshot::default(), &book).problem.is_some_and(|p| p.contains("No fire station")));
        assert_eq!(view(&town(4), &book).problem, None);
        assert_eq!(view(&town(4), &book).status, "1 fire station: 4 of 4 engines free");
        assert!(view(&town(0), &book).problem.is_some_and(|p| p.contains("Every engine is out")));
    }

    #[test]
    fn an_open_call_says_what_its_engines_do_and_who_is_missing() {
        let mut book = FireDepartmentBook::default();
        book.take(FireDispatchRequest::Send { owner: OwnerId::PLAYER, tile: [5, 5], radius_m: 80.0, engines: 3 });
        let snap = town(2);
        book.step(1.0, &snap, &FireTargets::default(), &Default::default(), &mut Vec::new());
        assert_eq!(view(&snap, &book).calls, [(1, "Call 1, 80 m: 2 on the way, waiting for 1 more".to_owned())]);
    }

    #[test]
    fn the_area_under_the_pointer_says_what_burns_there() {
        let at = |x: f32, kind| FireTarget { at_m: Vec2::new(x, 0.0), radius_m: 5.0, kind };
        let fires = FireTargets(vec![at(10.0, FireTargetKind::HotTank), at(20.0, FireTargetKind::Pool), at(900.0, FireTargetKind::Ground)]);
        assert_eq!(fires_line(fires.within(Vec2::ZERO, 80.0)), "1 hot tank, burning fuel");
        assert_eq!(fires_line(fires.within(Vec2::splat(4000.0), 80.0)), "nothing burning");
    }

    #[test]
    fn a_map_click_sends_what_was_set_and_puts_the_tool_away() {
        let mut app = App::new();
        app.add_message::<FireDispatchRequest>()
            .insert_resource(EmergencyPanelState { open: true, engines: 3, radius_m: 64.0, ..Default::default() })
            .insert_resource(ActiveBuildTool { tool: BuildTool::FireCall, ..default() })
            .insert_resource(FrontMapCursor { xy: Some(Vec2::new(7.5, 9.2)), free: true, px_per_tile: 8.0 })
            .init_resource::<ButtonInput<MouseButton>>()
            .add_systems(Update, fire_call_click_system);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        app.update();
        let sent: Vec<FireDispatchRequest> = app.world_mut().resource_mut::<Messages<FireDispatchRequest>>().drain().collect();
        assert_eq!(sent, [FireDispatchRequest::Send { owner: OwnerId::PLAYER, tile: [7, 9], radius_m: 64.0, engines: 3 }]);
        assert_eq!(app.world().resource::<ActiveBuildTool>().tool, BuildTool::None);
    }
}
