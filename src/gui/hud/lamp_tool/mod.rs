//! Lamp tool: the player puts street lamps up, takes them down and moves them
//! ([`BuildTool::Lamps`]).
//!
//! ```text
//! pointer + panel ──▶ LampToolState ──▶ LampPreview (strokes and the lamps they change)
//!                                         ├──▶ marks on the map, a line in the panel
//!                                         └──▶ on release: StreetLampStrokeQueue
//! ```
//!
//! Only [`commit_lamp_tool_system`] sends strokes, and it sends the ones just shown. The lamp book
//! takes them in `infrastructure::road_lamps`, as one step for undo.

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::{
    ActiveBuildTool, BuildTool, ConstructionVisualRequests, CorridorKind, CorridorNetwork, PathLineRequest, PathLook, VisualPathKind,
};
use crate::economy::logistics::road_condition::parse_tile;
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::hud::panel_drag::drag_hud_panels_system;
use crate::gui::hud::sim_hud_esc_cascade::HudEscCascadeSet;
use crate::gui::hud::simulation_pointer_gate::PointerGateSet;
use crate::gui::style::widgets::counted;
use crate::gui::{StreetLightSettings, UiRgba};
use crate::infrastructure::road_lamps::{tier_takes_lamps, RoadLampPlan, StreetLampPaintBook, StreetLampStroke, StreetLampStrokeQueue};
use crate::render::pixel_world::power_lights::lamp_places::{lamp_spots, LampBooks, LampSpot};
use crate::render::pixel_world::street_lamps::{StreetLampCorridor, StreetLampCorridorBook, StreetLampResidualBook, StreetLampStyleBook};
use crate::render::pixel_world::RoadSurfaceSeg;
use crate::systems::transport::TransportEdgeDirectory;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

mod panel;
mod plan;

use plan::{aim_at, compare, Aim, Fate, LampMode, Scene, Sides};

/// Gap of a new row (m): narrowest, step, widest.
pub(crate) const GAP_M: (f32, f32, f32) = (10.0, 5.0, 80.0);
/// A press that moves less than this (tiles) is a click.
const DRAG_TILES: f32 = 0.5;
/// Most lamps whose light is drawn.
const RINGS_MAX: usize = 60;
const RING_SIDES: usize = 10;
/// Lamps this near to the pointer (tiles) show their light.
const SHOW_REACH_TILES: f32 = 16.0;

const COMES: UiRgba = UiRgba::from_rgb(120, 230, 140);
const GOES: UiRgba = UiRgba::from_rgb(235, 80, 70);
const STANDS: UiRgba = UiRgba::from_rgb(255, 236, 170);

/// What the player has set and where the pointer is.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct LampToolState {
    pub(crate) mode: LampMode,
    pub(crate) sides: Sides,
    /// Gap of a new row (m).
    pub(crate) gap_m: f32,
    aim: Option<Aim>,
    /// The pointer itself (tile XY), to a sixteenth of a tile.
    at: Option<Vec2>,
    /// Where the button went down: place on the road and the pointer.
    press: Option<(Aim, Vec2)>,
    /// The button went up this frame: what is shown gets done.
    released: bool,
    /// How far the player has dragged the panel (px).
    pub(crate) moved_px: Vec2,
}

impl Default for LampToolState {
    fn default() -> Self {
        Self {
            mode: LampMode::Add,
            sides: Sides::One,
            gap_m: 30.0,
            aim: None,
            at: None,
            press: None,
            released: false,
            moved_px: Vec2::ZERO,
        }
    }
}

impl LampToolState {
    fn dragged(&self) -> bool {
        self.press.zip(self.at).is_some_and(|((_, from), at)| from.distance(at) > DRAG_TILES)
    }
}

/// The roads the tool works on and the lamps that stand there (sole writer:
/// [`sync_lamp_tool_roads_system`]; empty while the tool is away).
#[derive(Resource, Debug, Default)]
pub struct LampToolRoads {
    rows: Vec<StreetLampCorridor>,
    now: Vec<LampSpot>,
    /// The flat map draws no lamps of its own.
    flat: bool,
    key: Option<[u64; 7]>,
}

/// The lamp books.
#[derive(SystemParam)]
pub(crate) struct LampBookReads<'w> {
    paint: Res<'w, StreetLampPaintBook>,
    plan: Res<'w, RoadLampPlan>,
    corridors: Option<Res<'w, StreetLampCorridorBook>>,
    residual: Option<Res<'w, StreetLampResidualBook>>,
    styles: Option<Res<'w, StreetLampStyleBook>>,
    settings: Option<Res<'w, StreetLightSettings>>,
}

impl LampBookReads<'_> {
    fn own_spacing_m(&self) -> Option<f32> {
        self.settings.as_ref().and_then(|s| s.own_spacing_m)
    }

    fn lay(&self, rows: &[StreetLampCorridor], paint: &StreetLampPaintBook) -> Vec<LampSpot> {
        let plain = StreetLampStyleBook::default();
        let styles = self.styles.as_deref().unwrap_or(&plain);
        let books = LampBooks { plan: &self.plan, styles, residual: self.residual.as_deref(), own_spacing_m: self.own_spacing_m() };
        lamp_spots(rows, paint, books)
    }
}

/// Stretches by their two ends, in either order.
fn edges_by_ends(directory: &TransportEdgeDirectory) -> HashMap<(IVec2, IVec2), u64> {
    let mut out = HashMap::new();
    for (id, meta) in &directory.by_edge {
        if let (Some(a), Some(b)) = (parse_tile(&meta.head_key), parse_tile(&meta.tail_key)) {
            out.insert((a, b), id.0);
            out.insert((b, a), id.0);
        }
    }
    out
}

/// The roads that can have lamps, for the flat map, where the lamp view has no rows. A road still
/// being built has none. Decks are not known here: lamps of the rule on bridges are missing.
fn rows_of_network(network: &CorridorNetwork, edges: &HashMap<(IVec2, IVec2), u64>) -> Vec<StreetLampCorridor> {
    network
        .road_spans()
        .filter(|(seg, ..)| !network.awaits_works(seg.id))
        .filter_map(|(seg, a, b)| {
            let &CorridorKind::Road { tier, lanes } = &seg.kind else { return None };
            if !tier_takes_lamps(tier) {
                return None;
            }
            let (tile_a, tile_b) = (IVec2::new(a.x as i32, a.z as i32), IVec2::new(b.x as i32, b.z as i32));
            let edge = *edges.get(&(tile_a, tile_b))?;
            let half_width = crate::construction::road_look::tier_width(tier, lanes) * 0.5 / TILE_METRES_GAMEPLAY;
            let (a, b) = (tile_a.as_vec2() + 0.5, tile_b.as_vec2() + 0.5);
            let seg = RoadSurfaceSeg { a, b, half_width, deck: None, lit: true, tier, tile_a, tile_b, fallen: false };
            Some(StreetLampCorridor { seg, edge, damage: 0.0, washed_out: false, flooded: false, blocked: false })
        })
        .collect()
}

/// Keeps the roads and lamps of the tool up to date.
pub(crate) fn sync_lamp_tool_roads_system(
    tool: Res<ActiveBuildTool>,
    books: LampBookReads,
    network: Option<Res<CorridorNetwork>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    mut roads: ResMut<LampToolRoads>,
) {
    if tool.tool != BuildTool::Lamps {
        if roads.key.is_some() {
            *roads = LampToolRoads::default();
        }
        return;
    }
    let drawn = books.corridors.as_deref().filter(|c| !c.rows.is_empty());
    let key = [
        drawn.map_or(0, |c| c.revision),
        u64::from(drawn.is_some()),
        network.as_ref().map_or(0, |n| n.revision),
        books.paint.revision,
        books.plan.revision,
        books.residual.as_ref().map_or(0, |r| r.revision),
        books.own_spacing_m().map_or(0, |m| u64::from(m.to_bits())),
    ];
    if roads.key == Some(key) && !directory.as_ref().is_some_and(|d| d.is_changed()) {
        return;
    }
    let rows = match (drawn, network.as_deref(), directory.as_deref()) {
        (Some(c), ..) => c.rows.clone(),
        (None, Some(n), Some(d)) => rows_of_network(n, &edges_by_ends(d)),
        _ => Vec::new(),
    };
    let now = books.lay(&rows, &books.paint);
    *roads = LampToolRoads { rows, now, flat: drawn.is_none(), key: Some(key) };
}

/// Esc drops a drag, then the tool. The press goes no further: no pause menu.
pub(crate) fn lamp_tool_escape_system(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut tool: ResMut<ActiveBuildTool>,
    mut state: ResMut<LampToolState>,
) {
    let Some(mut keys) = keys else { return };
    if tool.tool != BuildTool::Lamps || !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    keys.reset(KeyCode::Escape);
    if state.press.take().is_none() {
        tool.tool = BuildTool::None;
    }
}

/// Follows the pointer. Right-click drops a drag, then the tool.
pub(crate) fn lamp_tool_pointer_system(
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    roads: Res<LampToolRoads>,
    mut tool: ResMut<ActiveBuildTool>,
    mut state: ResMut<LampToolState>,
) {
    let mut next = state.clone();
    next.released = false;
    if tool.tool != BuildTool::Lamps {
        (next.aim, next.at, next.press) = (None, None, None);
    } else {
        // Over a panel the map has no pointer.
        let at = cursor.xy.filter(|_| cursor.free);
        let reach = (7.0 / cursor.px_per_tile.max(0.05)).clamp(0.35, 2.0);
        next.at = at.map(|p| (p * 16.0).round() / 16.0);
        next.aim = at.and_then(|p| aim_at(&roads.rows, p, reach));
        if mouse.just_pressed(MouseButton::Right) && cursor.free {
            if next.press.take().is_none() {
                tool.tool = BuildTool::None;
            }
        } else if mouse.just_pressed(MouseButton::Left) {
            next.press = next.aim.zip(next.at);
        } else if next.press.is_some() && !mouse.pressed(MouseButton::Left) {
            // Let go over a panel or off the roads: nothing happens.
            next.released = mouse.just_released(MouseButton::Left) && next.aim.is_some();
            if !next.released {
                next.press = None;
            }
        }
    }
    if *state != next {
        *state = next;
    }
}

/// What a release would do (sole writer: [`preview_lamp_tool_system`]).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct LampPreview {
    strokes: Vec<StreetLampStroke>,
    /// Lamps that would come or go.
    lamps: Vec<(Fate, LampSpot)>,
    pub(crate) line: String,
}

/// Works out the strokes, lamps and words for what the player is about to do.
pub(crate) fn preview_lamp_tool_system(
    tool: Res<ActiveBuildTool>,
    state: Res<LampToolState>,
    roads: Res<LampToolRoads>,
    books: LampBookReads,
    directory: Option<Res<TransportEdgeDirectory>>,
    mut preview: ResMut<LampPreview>,
) {
    if !(tool.is_changed() || state.is_changed() || roads.is_changed()) {
        return;
    }
    let mut next = LampPreview::default();
    if tool.tool == BuildTool::Lamps {
        next.strokes = strokes(&Scene { rows: &roads.rows, now: &roads.now }, &state);
        if !next.strokes.is_empty() {
            let after = books.lay(&roads.rows, &books.paint.with(&next.strokes, directory.as_deref()));
            next.lamps = compare(&roads.now, &after);
        }
        next.line = words(&state, &next.lamps);
        if books.settings.as_ref().is_some_and(|s| !s.enabled) {
            next.line.push_str("\nStreet lamps are switched off in Options.");
        }
    }
    if *preview != next {
        *preview = next;
    }
}

fn strokes(scene: &Scene, state: &LampToolState) -> Vec<StreetLampStroke> {
    let (Some(aim), Some(at)) = (state.aim, state.at) else { return Vec::new() };
    let (from, held) = state.press.unwrap_or((aim, at));
    let dragged = state.dragged();
    let lamp = scene.lamp_near(held, 0.6);
    match state.mode {
        LampMode::Add => scene.add(&from, if dragged { &aim } else { &from }, state.sides, state.gap_m),
        LampMode::Remove if dragged => scene.remove_between(&from, &aim),
        LampMode::Remove => lamp.map(|l| StreetLampStroke::RemoveLamp { at: l.at }).into_iter().collect(),
        LampMode::Move => lamp.map(|l| scene.move_lamp(l, dragged.then_some(&aim))).unwrap_or_default(),
    }
}

/// The preview in words.
fn words(state: &LampToolState, lamps: &[(Fate, LampSpot)]) -> String {
    let n = |fate| lamps.iter().filter(|(f, _)| *f == fate).count();
    match (state.mode, n(Fate::Comes), n(Fate::Goes)) {
        (LampMode::Add, comes, _) if state.dragged() => format!("{}, {:.0} m apart.", counted(comes, "new lamp"), state.gap_m),
        (LampMode::Add, ..) => "Click a road for one lamp. Drag along roads for a row.".to_owned(),
        (LampMode::Remove, _, goes) if goes > 0 => format!("Takes {} away.", counted(goes, "lamp")),
        (LampMode::Remove, ..) => "Click a lamp, or drag along a road to clear it.".to_owned(),
        (LampMode::Move, ..) => "Drag a lamp to its new place. A click puts it on the other side of the road.".to_owned(),
    }
}

/// On release: does what is shown.
pub(crate) fn commit_lamp_tool_system(
    preview: Res<LampPreview>,
    mut state: ResMut<LampToolState>,
    mut queue: ResMut<StreetLampStrokeQueue>,
) {
    if state.released {
        queue.strokes.extend(preview.strokes.iter().cloned());
        state.press = None;
        state.released = false;
    }
}

fn line(a: Vec2, b: Vec2, width: f32, colour: UiRgba) -> PathLineRequest {
    PathLineRequest {
        kind: VisualPathKind::Road,
        start: Vec3::new(a.x, 0.0, a.y),
        end: Vec3::new(b.x, 0.0, b.y),
        width,
        valid: true,
        slope_ok: true,
        committed: false,
        look: PathLook { color: Some(colour), overlay: true, ..default() },
    }
}

/// Draws the lamps that would come or go, and the light of those near the pointer, in both views.
pub(crate) fn draw_lamp_tool_system(
    state: Res<LampToolState>,
    roads: Res<LampToolRoads>,
    preview: Res<LampPreview>,
    cursor: Res<FrontMapCursor>,
    mut requests: ResMut<ConstructionVisualRequests>,
) {
    let Some(at) = state.at else { return };
    let size = (6.0 / cursor.px_per_tile.max(0.05)).clamp(0.08, 0.6);
    let key = |s: &LampSpot| (s.foot * 256.0).round().as_ivec2();
    let differs: HashSet<IVec2> = preview.lamps.iter().map(|(_, s)| key(s)).collect();
    // By blocks of 8 tiles, so that the lines stay as they are while the pointer moves a little.
    let middle = (at / 8.0).floor() * 8.0 + 4.0;
    let shown = preview.lamps.iter().map(|(fate, s)| (s, if *fate == Fate::Comes { COMES } else { GOES }, true));
    let near = roads.now.iter().filter(|s| s.foot.distance(middle) < SHOW_REACH_TILES && !differs.contains(&key(s)));
    for (n, (spot, colour, mark)) in shown.chain(near.map(|s| (s, STANDS, roads.flat))).enumerate() {
        if mark {
            let half = Vec2::new(size * 0.5, 0.0);
            requests.paths.push(line(spot.foot - half, spot.foot + half, size, colour));
        }
        if n < RINGS_MAX {
            let corner = |i: usize| spot.foot + Vec2::from_angle(i as f32 / RING_SIDES as f32 * std::f32::consts::TAU) * spot.pool_r;
            requests.paths.extend((0..RING_SIDES).map(|i| line(corner(i), corner(i + 1), 0.06, colour)));
        }
    }
}

pub struct LampToolPlugin;

impl Plugin for LampToolPlugin {
    fn build(&self, app: &mut App) {
        use crate::gui::ui_gates::in_simulation_or_editor;
        app.init_resource::<LampToolState>()
            .init_resource::<LampToolRoads>()
            .init_resource::<LampPreview>()
            .init_resource::<StreetLampPaintBook>()
            .init_resource::<StreetLampStrokeQueue>()
            .init_resource::<RoadLampPlan>()
            .init_resource::<ConstructionVisualRequests>()
            .add_systems(
                Update,
                lamp_tool_escape_system
                    .before(HudEscCascadeSet::Resolve)
                    .before(crate::construction::build_escape_cancel_system)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    panel::lamp_panel_buttons_system,
                    sync_lamp_tool_roads_system,
                    lamp_tool_pointer_system,
                    preview_lamp_tool_system,
                    commit_lamp_tool_system,
                    panel::sync_lamp_panel_system,
                    panel::refresh_lamp_panel_system,
                )
                    .chain()
                    .after(PointerGateSet::Publish)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                draw_lamp_tool_system
                    .after(preview_lamp_tool_system)
                    .after(crate::construction::clear_construction_visual_requests)
                    .before(crate::construction::sync_zone_visual_requests)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                panel::place_lamp_panel_system
                    .after(drag_hud_panels_system)
                    .before(panel::sync_lamp_panel_system)
                    .run_if(in_simulation_or_editor),
            );
    }
}

#[cfg(test)]
mod tests;
