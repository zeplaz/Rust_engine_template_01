//! Rect-based pointer gate for simulation Bevy chrome over the full-window map hole.
//!
//! The map viewport fill spans the window; left stack, ops strips, minimap, and context tray
//! overlay it without shrinking the measured hole. Map picks and camera wheel must respect these
//! regions so ghost placement and hover targets align with visible chrome.

use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::engine::states::BaseState;

use crate::gui::hud::panel_state::HudPanelState;
use crate::gui::hud::{
    command_left_stack_footprint_px, ContextTrayState,
    CONTEXT_TRAY_BODY_H_PX, CONTEXT_TRAY_PEEK_BODY_H_PX, CONTEXT_TRAY_TAB_H_PX,
};
use crate::construction::{ActiveBuildTool, BuildTool};
use crate::gui::{
    CommandLeftStackState, MinimapShellState, SimulationMapViewport,
    SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX,
};
use crate::gui::in_game_hud::CENTER_ROW_EDGE_PAD_PX;

/// Per-frame simulation map pointer routing (chrome vs play area).
#[derive(Resource, Clone, Copy, Debug)]
pub struct SimulationMapPointerGate {
    pub cursor: Vec2,
    pub window_logical: Vec2,
    pub chrome_blocks: bool,
    /// Chrome rects only (left stack / minimap / tray) — not egui `wants_pointer_input`.
    pub chrome_blocks_pre_egui: bool,
    pub in_play_area: bool,
    /// Map hole minus chrome; stable for wheel even when egui captures pointer for text focus.
    pub wheel_play_area: bool,
    /// Set after egui pass — floating HUD panels / menus over the map hole.
    pub egui_blocks: bool,
    /// `Window::cursor_position()` was `Some` this frame. A missing cursor is not `(0, 0)`.
    pub cursor_known: bool,
    /// How a map pick resolves this frame (written in [`PointerGateSet::WorldPick`]).
    pub world_pick: MapWorldPick,
}

/// Which projection owns cursor → world this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MapWorldPick {
    /// Top-down: callers resolve the cursor through the tactical ortho
    /// ([`crate::gui::input_pick::TacticalMapPickFrame`] / `ConstructionMapProjection`).
    #[default]
    TopDown,
    /// PixelWorld3D: the voxel camera ray already hit the surface at this tactical XY (tile units,
    /// x = column, y = row). `None` = the ray misses (or the voxel view is not up yet): no pick.
    PixelWorld(Option<Vec2>),
}

impl SimulationMapPointerGate {
    /// `Some(hit)` when the voxel view owns picks this frame. Callers must use it as is — never
    /// fall back to the top-down ortho, which does not describe what is on screen.
    #[inline]
    #[must_use]
    pub fn pixel_world_pick(&self) -> Option<Option<Vec2>> {
        match self.world_pick {
            MapWorldPick::PixelWorld(hit) => Some(hit),
            MapWorldPick::TopDown => None,
        }
    }
}

impl Default for SimulationMapPointerGate {
    fn default() -> Self {
        Self {
            cursor: Vec2::ZERO,
            window_logical: Vec2::ZERO,
            chrome_blocks: false,
            chrome_blocks_pre_egui: false,
            in_play_area: false,
            wheel_play_area: false,
            egui_blocks: false,
            cursor_known: true,
            world_pick: MapWorldPick::TopDown,
        }
    }
}

pub fn sync_simulation_map_pointer_gate_system(
    window: Query<&Window, With<PrimaryWindow>>,
    map_vp: Res<SimulationMapViewport>,
    left_stack: Res<CommandLeftStackState>,
    minimap: Res<MinimapShellState>,
    context_tray: Res<ContextTrayState>,
    base: Option<Res<State<BaseState>>>,
    ui_scale: Res<bevy::ui::UiScale>,
    mut gate: ResMut<SimulationMapPointerGate>,
) {
    let Ok(w) = window.single() else {
        *gate = SimulationMapPointerGate {
            cursor_known: false,
            ..Default::default()
        };
        return;
    };
    let Some(cursor) = w.cursor_position() else {
        gate.cursor_known = false;
        gate.chrome_blocks = false;
        gate.chrome_blocks_pre_egui = false;
        gate.in_play_area = false;
        gate.egui_blocks = false;
        return;
    };
    gate.cursor_known = true;
    let window_logical = Vec2::new(w.width(), w.height());
    gate.cursor = cursor;
    gate.window_logical = window_logical;
    // Chrome rects are laid out in UI pixels; Bevy then multiplies them by UiScale.
    let (layout_cursor, layout_window) = layout_pointer(cursor, window_logical, ui_scale.0);
    gate.chrome_blocks = simulation_chrome_blocks_map_pointer(
        layout_cursor,
        layout_window,
        left_stack.as_ref(),
        minimap.as_ref(),
        context_tray.as_ref(),
    );
    if !gate.chrome_blocks && minimap.visible {
        if let Some(rect) = minimap.last_window_rect {
            if rect_contains(rect, layout_cursor) {
                gate.chrome_blocks = true;
            }
        }
    }
    gate.chrome_blocks_pre_egui = gate.chrome_blocks;
    // Play clears the editor's last egui capture. Editor keeps it so tools can
    // see the previous finalize pass without calling `ctx_mut` themselves.
    let in_simulation = base
        .as_ref()
        .is_none_or(|state| matches!(state.get(), BaseState::Simulation));
    if in_simulation {
        gate.egui_blocks = false;
        // Every Bevy panel (build picker, road / power sheets, F1 / F3 / logistics) is tested by
        // its real on-screen rect in `apply_bevy_panel_pointer_blocks_system`
        // (`PointerGateSet::Block`): fixed boxes went stale once panels grow, hide or are dragged.
    } else if gate.egui_blocks {
        gate.chrome_blocks = true;
    }
    gate.in_play_area = if map_vp.is_adequate_for_camera() {
        (!map_vp.valid || map_vp.contains_cursor(cursor)) && !gate.chrome_blocks
    } else {
        false
    };
    gate.wheel_play_area = map_wheel_play_area_allowed(
        cursor,
        window_logical,
        map_vp.as_ref(),
        gate.chrome_blocks_pre_egui,
    );
}

/// Ordered stages of the per-frame map pointer gate. Every consumer of
/// [`SimulationMapPointerGate`] (placement, demolish, draw tools, hover picks) must run
/// `.after(PointerGateSet::Publish)` so a click can never reach the map before the chrome and
/// panel blockers have finalized `chrome_blocks` / `in_play_area` for the frame (R-H5).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerGateSet {
    /// Cursor + chrome rect sync ([`sync_simulation_map_pointer_gate_system`]).
    Sync,
    /// Bevy panel root rect hit-test ([`apply_bevy_panel_pointer_blocks_system`]).
    Block,
    /// Cursor → world for the active presentation ([`resolve_map_world_pick_system`]).
    WorldPick,
    /// Gate state is final. Consumers run after this set. The OS cursor is never hidden: it is the
    /// one pointer over map and chrome.
    Publish,
}

/// Chain [`PointerGateSet`] in `Update`. Idempotent per app only if called once.
pub fn configure_pointer_gate_sets(app: &mut App) {
    app.configure_sets(
        Update,
        (
            PointerGateSet::Sync,
            PointerGateSet::Block,
            PointerGateSet::WorldPick,
            PointerGateSet::Publish,
        )
            .chain(),
    );
}

/// Register the gate systems into their [`PointerGateSet`] stages (single source of truth
/// for the production plugin and the interaction regression harness).
pub fn add_pointer_gate_systems(app: &mut App) {
    configure_pointer_gate_sets(app);
    app.add_systems(
        Update,
        (
            sync_simulation_map_pointer_gate_system.in_set(PointerGateSet::Sync),
            apply_bevy_panel_pointer_blocks_system.in_set(PointerGateSet::Block),
            resolve_map_world_pick_system.in_set(PointerGateSet::WorldPick),
        ),
    );
}

#[derive(Default)]
pub struct MapPickCache {
    ready: bool,
    cursor: Vec2,
    cursor_known: bool,
    eye: Vec3,
    rotation: Quat,
    tan_half_fov: f32,
    aspect: f32,
    screen_min: Vec2,
    screen_max: Vec2,
    px_per_tile: f32,
    active: bool,
    ground_revision: u64,
    water_revision: u64,
    pixel_world: bool,
    hit: Option<Vec2>,
    box_cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

fn index_site_boxes(boxes: &[crate::render::pixel_world::SitePickBox]) -> std::collections::HashMap<(i32, i32), Vec<usize>> {
    let mut cells = std::collections::HashMap::new();
    for (i, b) in boxes.iter().enumerate() {
        let x0 = b.min.x.floor() as i32;
        let y0 = b.min.y.floor() as i32;
        let x1 = b.max.x.ceil() as i32;
        let y1 = b.max.y.ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                cells.entry((x, y)).or_insert_with(Vec::new).push(i);
            }
        }
    }
    cells
}

fn ray_hit_indexed_boxes(
    boxes: &[crate::render::pixel_world::SitePickBox],
    cells: &std::collections::HashMap<(i32, i32), Vec<usize>>,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, Vec2)> {
    if boxes.is_empty() || cells.is_empty() {
        return None;
    }
    // Tile axes: x = world x, y = -world z. Visit every cell the ray crosses.
    let mut x = origin.x.floor() as i32;
    let mut y = (-origin.z).floor() as i32;
    let step_x = if dir.x > 0.0 { 1 } else if dir.x < 0.0 { -1 } else { 0 };
    let step_y = if -dir.z > 0.0 { 1 } else if -dir.z < 0.0 { -1 } else { 0 };
    let t_delta_x = if dir.x.abs() < 1e-8 { f32::INFINITY } else { 1.0 / dir.x.abs() };
    let t_delta_y = if dir.z.abs() < 1e-8 { f32::INFINITY } else { 1.0 / dir.z.abs() };
    let mut t_max_x = if step_x > 0 {
        (x as f32 + 1.0 - origin.x) / dir.x
    } else if step_x < 0 {
        (x as f32 - origin.x) / dir.x
    } else {
        f32::INFINITY
    };
    let mut t_max_y = if step_y > 0 {
        ((-(y as f32 + 1.0)) - origin.z) / dir.z
    } else if step_y < 0 {
        ((-(y as f32)) - origin.z) / dir.z
    } else {
        f32::INFINITY
    };
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for _ in 0..4096 {
        if let Some(ids) = cells.get(&(x, y)) {
            for &id in ids {
                if seen.insert(id) {
                    candidates.push(boxes[id]);
                }
            }
        }
        let p = origin + dir * t_max_x.min(t_max_y).max(0.0);
        if p.y < -64.0 {
            break;
        }
        if t_max_x < t_max_y {
            x += step_x;
            t_max_x += t_delta_x;
        } else {
            y += step_y;
            t_max_y += t_delta_y;
        }
        if step_x == 0 && step_y == 0 {
            break;
        }
    }
    crate::render::pixel_world::ray_hit_site_boxes(&candidates, origin, dir)
}

/// Resolve cursor → world for the voxel view: the ray of the frame on screen
/// ([`crate::render::pixel_world::PixelWorldCameraFrame`], published in PostUpdate) against the voxel
/// surface. Top-down leaves picks to the tactical ortho path. Sole writer of
/// [`SimulationMapPointerGate::world_pick`].
pub fn resolve_map_world_pick_system(
    mode: Option<Res<crate::gui::WorldPresentationMode>>,
    camera: Option<Res<crate::render::pixel_world::PixelWorldCameraFrame>>,
    field: Option<Res<crate::render::pixel_world::PixelWorldTerrainField>>,
    site_boxes: Option<Res<crate::render::pixel_world::PixelWorldSitePickBoxes>>,
    roads: Option<Res<crate::render::pixel_world::PixelWorldRoadSurface>>,
    mut gate: ResMut<SimulationMapPointerGate>,
    mut cache: Local<MapPickCache>,
) {
    let pixel_world = mode.as_deref().is_some_and(|m| m.is_pixel_world());
    let boxes = site_boxes.as_deref().map(|b| b.0.as_slice()).unwrap_or(&[]);
    let road = roads.as_deref();
    let boxes_changed = site_boxes.as_ref().is_some_and(|boxes| boxes.is_changed());
    let roads_changed = roads.as_ref().is_some_and(|roads| roads.is_changed());
    let cam = camera.as_deref();
    let field = field.as_deref();
    let same = cache.ready
        && !boxes_changed
        && !roads_changed
        && cache.pixel_world == pixel_world
        && cache.cursor == gate.cursor
        && cache.cursor_known == gate.cursor_known
        && cam.is_some_and(|cam| {
            cache.active == cam.active
                && cache.eye == cam.eye
                && cache.rotation == cam.rotation
                && cache.tan_half_fov == cam.tan_half_fov
                && cache.aspect == cam.aspect
                && cache.screen_min == cam.screen_min
                && cache.screen_max == cam.screen_max
                && cache.px_per_tile == cam.px_per_tile
        })
        && field.is_some_and(|field| {
            cache.ground_revision == field.ground_revision && cache.water_revision == field.water_revision
        });
    if same {
        let pick = if pixel_world {
            MapWorldPick::PixelWorld(cache.hit)
        } else {
            MapWorldPick::TopDown
        };
        if gate.world_pick != pick {
            gate.world_pick = pick;
        }
        return;
    }
    if boxes_changed || (!boxes.is_empty() && cache.box_cells.is_empty()) {
        cache.box_cells = index_site_boxes(boxes);
    }
    let pick = if pixel_world {
        let hit = match (cam, field) {
            (Some(cam), Some(field)) if gate.cursor_known => {
                let ground = cam.pick(field, gate.cursor);
                // OP-1: sites stand above the ground (a dam over a river); the nearer of the drawn
                // site box and the ground wins, so clicking the dam selects it.
                let ray = cam.ray(gate.cursor);
                let boxed = ray.and_then(|(o, d)| ray_hit_indexed_boxes(boxes, &cache.box_cells, o, d));
                // Bridge decks float over the riverbed: the deck hit stands in for the ground.
                let deck = road.zip(ray).and_then(|(r, (o, d))| {
                    let slack = (7.0 / cam.px_per_tile.max(0.05)).clamp(0.35, 2.0);
                    crate::render::pixel_world::ray_hit_road_decks(r, o, d, slack)
                });
                let boxed = match (boxed, deck) {
                    (Some(b), Some(d)) => Some(if b.0 <= d.0 { b } else { d }),
                    (b, d) => b.or(d),
                };
                match (boxed, ground) {
                    (Some((tb, xy)), Some(g)) => {
                        let gs = field.surface_at(g).unwrap_or(field.min_h);
                        let gp = Vec3::new(g.x, gs, -g.y);
                        if tb <= (gp - cam.eye).length() { Some(xy) } else { Some(g) }
                    }
                    (Some((_, xy)), None) => Some(xy),
                    (None, g) => g,
                }
            }
            _ => None,
        };
        MapWorldPick::PixelWorld(hit)
    } else {
        MapWorldPick::TopDown
    };
    cache.ready = cam.is_some() && field.is_some();
    cache.cursor = gate.cursor;
    cache.cursor_known = gate.cursor_known;
    cache.pixel_world = pixel_world;
    cache.hit = match pick {
        MapWorldPick::PixelWorld(hit) => hit,
        MapWorldPick::TopDown => None,
    };
    if let Some(cam) = cam {
        cache.active = cam.active;
        cache.eye = cam.eye;
        cache.rotation = cam.rotation;
        cache.tan_half_fov = cam.tan_half_fov;
        cache.aspect = cam.aspect;
        cache.screen_min = cam.screen_min;
        cache.screen_max = cam.screen_max;
        cache.px_per_tile = cam.px_per_tile;
    }
    if let Some(field) = field {
        cache.ground_revision = field.ground_revision;
        cache.water_revision = field.water_revision;
    }
    if gate.world_pick != pick {
        gate.world_pick = pick;
    }
}

/// Bevy UI panel roots that block map picks while the cursor is **over their on-screen rect**
/// (editor dock / toolbox / map-editor shell / road popup, floating dev panels, F1 / F3 and
/// logistics panels). Presence alone never blocks (R-H4).
type PointerBlockingPanelRoots = Or<(
    Or<(
        With<crate::gui::in_game_hud::OperationsStripRoot>,
        With<crate::gui::hud::context_tray::ContextTrayRoot>,
        With<crate::gui::hud::plot_editor::PlotEditorRoot>,
        With<crate::gui::splash::LoadingCover>,
        With<crate::construction::BuildToolboxBevyRoot>,
        With<crate::gui::editor::map_editor::MapEditorBevyShell>,
        With<crate::construction::RoadToolPopupBevyRoot>,
        With<crate::gui::ai_explainability_ui::AiExplainabilityBevyRoot>,
    )>,
    Or<(
        With<crate::gui::options_keybindings_ui::KeybindingsBevyRoot>,
        With<crate::gui::logistics_orders_panel::LogisticsOrdersBevyRoot>,
        With<crate::gui::world_presentation_mode::WorldPresentationToggleRoot>,
        With<crate::gui::front_controls::FrontSelectionPanelRoot>,
        With<crate::gui::hud::sim_build_picker_panel::SimBuildPickerPanelRoot>,
        With<crate::gui::hud::sim_road_power_sheets_bevy::SimRoadSheetRoot>,
        With<crate::gui::hud::sim_road_power_sheets_bevy::SimPowerSheetRoot>,
        With<crate::gui::hud::growth_approve_panel::GrowthApprovePanelRoot>,
        // Any movable panel or card (site card, …) keeps clicks and drags off the map under it.
        With<crate::gui::hud::panel_drag::HudPanelDrag>,
    )>,
)>;

/// True when `physical_cursor` (window physical px — the space `ComputedNode` /
/// `UiGlobalTransform` use, independent of window scale factor and `UiScale`) is inside a laid-out,
/// non-empty node.
#[inline]
#[must_use]
pub fn cursor_over_ui_node(
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    physical_cursor: Vec2,
) -> bool {
    !node.is_empty() && node.contains_point(*transform, physical_cursor)
}

/// Block map pick when the cursor is over any registered Bevy panel root's actual rect.
/// Runs in [`PointerGateSet::Block`] (after the gate sync, before consumers).
pub fn apply_bevy_panel_pointer_blocks_system(
    window: Query<&Window, With<PrimaryWindow>>,
    panels: Query<(&ComputedNode, &UiGlobalTransform, Option<&InheritedVisibility>), PointerBlockingPanelRoots>,
    fresh_panels: Query<&ComputedNode, (PointerBlockingPanelRoots, Added<Node>)>,
    mut gate: ResMut<SimulationMapPointerGate>,
    library: Option<Res<crate::gui::hud::sim_build_picker_panel::SimLibraryView>>,
    tool: Option<Res<ActiveBuildTool>>,
) {
    if !gate.cursor_known {
        return;
    }
    // The rail arms a power line when it opens the Utilities library, whose window hides the line
    // sheet: hold map clicks until it closes. The wheel keeps zooming.
    if library.is_some_and(|l| l.covers_line_tool())
        && tool.is_some_and(|t| matches!(t.tool, BuildTool::PowerLine(_)))
    {
        gate.chrome_blocks = true;
        gate.in_play_area = false;
    }
    // A panel root spawned this frame has no layout yet (`ComputedNode` is empty until
    // `PostUpdate`), so its rect cannot be tested: hold the pointer for that one frame.
    let layout_pending = fresh_panels.iter().any(ComputedNode::is_empty);
    if layout_pending {
        gate.chrome_blocks = true;
        gate.in_play_area = false;
        gate.wheel_play_area = false;
        return;
    }
    // `Window::physical_cursor_position` is the exact source of the logical `gate.cursor`
    // (`cursor_position` = physical / scale_factor), so both stay in one coordinate story.
    let Some(physical) = window.single().ok().and_then(Window::physical_cursor_position) else {
        return;
    };
    let over_panel = panels
        .iter()
        // A hidden panel (still laid out) never blocks the map.
        .any(|(node, tf, vis)| vis.is_none_or(|v| v.get()) && cursor_over_ui_node(node, tf, physical));
    if !over_panel {
        return;
    }
    gate.chrome_blocks = true;
    gate.in_play_area = false;
    gate.wheel_play_area = false;
}

/// Placement, demolish, and power-cut tools read this instead of `ctx_mut`.
///
/// `Unavailable` matches a failed context read: the click does not commit.
/// `HeldByChrome` matches `egui_wants_pointer_input`: preview clears, commit does not run.
/// `Free` is the pointer that already reached today's commit function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulationToolPointer {
    Unavailable,
    HeldByChrome,
    Free,
}

#[inline]
#[must_use]
pub fn simulation_tool_pointer(gate: Option<&SimulationMapPointerGate>) -> SimulationToolPointer {
    match gate {
        None => SimulationToolPointer::Unavailable,
        Some(g) if !g.cursor_known => SimulationToolPointer::Unavailable,
        Some(g) if g.chrome_blocks || g.egui_blocks => SimulationToolPointer::HeldByChrome,
        Some(_) => SimulationToolPointer::Free,
    }
}


/// After egui HUD: block map picks / hide unified cursor when floating panels capture the pointer.

/// Whether the cursor is over the tactical map hole (excluding chrome), for wheel zoom routing.
#[inline]
pub fn map_wheel_play_area_allowed(
    cursor: Vec2,
    window_logical: Vec2,
    map_vp: &SimulationMapViewport,
    chrome_blocks: bool,
) -> bool {
    if chrome_blocks {
        return false;
    }
    if map_vp.is_adequate_for_camera() {
        !map_vp.valid || map_vp.contains_cursor(cursor)
    } else {
        cursor.x >= 0.0
            && cursor.y >= 0.0
            && cursor.x <= window_logical.x.max(1.0)
            && cursor.y <= window_logical.y.max(1.0)
    }
}

#[inline]
fn rect_contains(rect: bevy::prelude::Rect, cursor: Vec2) -> bool {
    rect.contains(bevy::prelude::Vec2::new(cursor.x, cursor.y))
}

/// Window cursor and size converted into the UI layout space that chrome constants use.
#[must_use]
pub fn layout_pointer(cursor: Vec2, window_logical: Vec2, ui_scale: f32) -> (Vec2, Vec2) {
    let scale = ui_scale.max(1e-3);
    (cursor / scale, window_logical / scale)
}

/// Tab strip is always shown in play; Collapsed only drops the body.
#[must_use]
pub fn context_tray_chrome_height(tray: &ContextTrayState) -> f32 {
    let body = match tray.panel_state {
        HudPanelState::Peek => CONTEXT_TRAY_PEEK_BODY_H_PX,
        HudPanelState::Expanded | HudPanelState::Pinned => CONTEXT_TRAY_BODY_H_PX,
        HudPanelState::Collapsed => 0.0,
    };
    CONTEXT_TRAY_TAB_H_PX + body
}

/// True when the cursor is over Bevy simulation chrome that overlays the map hole.
#[must_use]
pub fn simulation_chrome_blocks_map_pointer(
    cursor: Vec2,
    window_logical: Vec2,
    left_stack: &CommandLeftStackState,
    minimap: &MinimapShellState,
    context_tray: &ContextTrayState,
) -> bool {
    if cursor.y < SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX {
        return true;
    }

    let left_block_w =
        CENTER_ROW_EDGE_PAD_PX + command_left_stack_footprint_px(left_stack.collapsed);
    if cursor.x < left_block_w {
        return true;
    }

    if minimap.visible {
        // Minimized: `last_window_rect` is the title bar only.
        if let Some(r) = minimap.last_window_rect {
            if rect_contains(r, cursor) {
                return true;
            }
        }
    }

    let tray_h = context_tray_chrome_height(context_tray);
    if tray_h > 0.0 && cursor.y >= window_logical.y - tray_h {
        return true;
    }

    false
}

/// Map play area: inside the measured hole and not under simulation chrome overlays.
#[must_use]
pub fn cursor_in_simulation_map_play_area(
    cursor: Vec2,
    window_logical: Vec2,
    map_vp: &SimulationMapViewport,
    left_stack: &CommandLeftStackState,
    minimap: &MinimapShellState,
    context_tray: &ContextTrayState,
) -> bool {
    if !map_vp.is_adequate_for_camera() {
        return false;
    }
    if map_vp.valid && !map_vp.contains_cursor(cursor) {
        return false;
    }
    !simulation_chrome_blocks_map_pointer(cursor, window_logical, left_stack, minimap, context_tray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_stack_blocks_map_pointer() {
        let left = CommandLeftStackState { collapsed: true };
        let minimap = MinimapShellState::default();
        let tray = ContextTrayState::default();
        let cursor = Vec2::new(20.0, 200.0);
        assert!(simulation_chrome_blocks_map_pointer(
            cursor,
            Vec2::new(1280.0, 720.0),
            &left,
            &minimap,
            &tray,
        ));
    }

    #[test]
    fn chrome_hit_test_uses_ui_layout_space() {
        let left = CommandLeftStackState { collapsed: true };
        let minimap = MinimapShellState::default();
        let tray = ContextTrayState::default();
        let window = Vec2::new(1280.0, 720.0);
        // At 150% text a visual click on the tray sits above the unscaled bottom band.
        let scale = 1.5;
        let visual_tray = Vec2::new(640.0, 685.0);
        assert!(!simulation_chrome_blocks_map_pointer(
            visual_tray,
            window,
            &left,
            &minimap,
            &tray,
        ));
        let (layout_cursor, layout_window) = layout_pointer(visual_tray, window, scale);
        assert!(simulation_chrome_blocks_map_pointer(
            layout_cursor,
            layout_window,
            &left,
            &minimap,
            &tray,
        ));
    }

    #[test]
    fn indexed_site_ray_matches_the_full_box_scan() {
        let boxes = [
            crate::render::pixel_world::SitePickBox {
                min: Vec2::new(2.0, 1.0),
                max: Vec2::new(4.0, 3.0),
                lo: 0.0,
                hi: 6.0,
            },
            crate::render::pixel_world::SitePickBox {
                min: Vec2::new(8.0, 8.0),
                max: Vec2::new(9.0, 9.0),
                lo: 0.0,
                hi: 2.0,
            },
        ];
        let cells = index_site_boxes(&boxes);
        let origin = Vec3::new(0.2, 8.0, -0.2);
        let dir = Vec3::new(0.6, -0.7, -0.4).normalize();
        let indexed = ray_hit_indexed_boxes(&boxes, &cells, origin, dir);
        let full = crate::render::pixel_world::ray_hit_site_boxes(&boxes, origin, dir);
        assert_eq!(indexed, full);
        assert!(full.is_some());
    }

    #[test]
    fn map_center_is_play_area_when_hole_valid() {
        let vp = SimulationMapViewport {
            valid: true,
            min: Vec2::ZERO,
            max: Vec2::new(1280.0, 720.0),
            ..Default::default()
        };
        let left = CommandLeftStackState { collapsed: true };
        let minimap = MinimapShellState::default();
        let tray = ContextTrayState::default();
        let cursor = Vec2::new(640.0, 400.0);
        assert!(cursor_in_simulation_map_play_area(
            cursor,
            Vec2::new(1280.0, 720.0),
            &vp,
            &left,
            &minimap,
            &tray,
        ));
    }
}

/// Pointer gate: decides each frame whether the map or a HUD panel owns the pointer.
pub struct PointerGatePlugin;

impl Plugin for PointerGatePlugin {
    fn build(&self, app: &mut App) {
        add_pointer_gate_systems(app);
        app.configure_sets(
            Update,
            (PointerGateSet::Sync, PointerGateSet::Block, PointerGateSet::Publish)
                .run_if(crate::gui::ui_gates::in_simulation_or_editor),
        )
        .init_resource::<SimulationMapPointerGate>();
    }
}
