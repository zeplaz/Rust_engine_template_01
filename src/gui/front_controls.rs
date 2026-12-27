//! Player controls for the front lane (tactical map): selection, orders, hotkeys, order feedback and
//! the selected-formation readout.
//!
//! Everything goes through the one funnel the AI also uses, [`DeploymentOrderQueue::enqueue`]; nothing
//! here writes sim state. Drawing lives in `render::world_map_front_mesh`, which reads the resources
//! below ([`SelectedFormation`], [`FrontDragBox`], [`FrontOrderFeedback`], [`FrontOverlaySettings`]).
//!
//! Mouse (both presentations; PixelWorld3D picks through the voxel ray the pointer gate resolves): left click selects one of the player's formations, shift-click toggles, left-drag draws
//! a box that selects every formation inside (shift extends), clicking empty ground clears; right click
//! orders the whole selection (enemy formation / enemy-held front cell = Attack, Threatened pressure
//! point of ours = Reinforce, else Move with the group spread around the target).
//!
//! Keys (rebindable in Options -> Key bindings, `InputBindings::front_*`): hold, fortify (the theater the
//! formation stands in, else the nearest of its faction), cycle selection, overlay and per-layer toggles.
//! Nothing fires while a key is being rebound, a build tool is armed, or (mouse) chrome owns the pointer.

use std::collections::BTreeMap;

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::window::PrimaryWindow;

use crate::combat::{
    DeploymentKind, DeploymentOrder, DeploymentOrderId, DeploymentOrderQueue, DeploymentOutcomes, DeploymentReject,
    Formation, FormationCondition, FormationMember, FrontBalance, LostParts, MemberDamage, Posture, PressureKind,
    PressurePointBook, RunningGear, TheaterBook, TheaterId, UnitKind, VehiclePart,
};
use crate::combat::formation_parts::{KindParts, PartsParams};
use crate::construction::{cursor_world_on_map, ActiveBuildTool, BuildTool};
use crate::engine::states::BaseState;
use crate::gui::hud::simulation_pointer_gate::{
    simulation_tool_pointer, PointerGateSet, SimulationMapPointerGate, SimulationToolPointer,
};
use crate::gui::hud::vehicle_info_card::lost_part_line;
use crate::gui::input_bindings::InputBindings;
use crate::gui::options_keybindings_ui::KeybindingsUiState;
use crate::gui::style::widgets::{
    panel_bundle, set_text_if_changed, spawn_button, spawn_header, spawn_label_row, spawn_note, ui_button_fired, UiButton,
    UiButtonVariant, UiKit, UiTooltip,
};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::{MainWorldCameraOrthoTrace, MapCameraDesiredRes, SimulationMapViewport, WorldPresentationMode};
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// The slot whose formations the local player commands.
pub const PLAYER_SLOT: u8 = 0;

/// A drag shorter than this many screen pixels is a click.
const DRAG_PX: f32 = 6.0;

/// Ordering label for systems that read the controls' output the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FrontControlsSet;

/// Which front overlay layers the map draws. All on by default.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrontOverlaySettings {
    pub fronts: bool,
    pub theaters: bool,
    pub pressure: bool,
    pub formations: bool,
    pub labels: bool,
    /// Soft per-faction control-grid territory tint (MP-1).
    pub territory: bool,
    /// Formation zone-of-control halos (MP-1).
    pub zoc: bool,
}

impl Default for FrontOverlaySettings {
    fn default() -> Self {
        Self {
            fronts: true,
            theaters: true,
            pressure: true,
            formations: true,
            labels: true,
            territory: true,
            zoc: true,
        }
    }
}

impl FrontOverlaySettings {
    #[must_use]
    pub fn any(&self) -> bool {
        self.fronts
            || self.theaters
            || self.pressure
            || self.formations
            || self.labels
            || self.territory
            || self.zoc
    }

    /// Everything off if anything is on, else everything on.
    pub fn toggle_all(&mut self) {
        let on = !self.any();
        *self = Self {
            fronts: on,
            theaters: on,
            pressure: on,
            formations: on,
            labels: on,
            territory: on,
            zoc: on,
        };
    }
}

/// The player's selected formations (sorted by entity, so order issue is deterministic).
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedFormation(pub Vec<Entity>);

impl SelectedFormation {
    #[must_use]
    pub fn primary(&self) -> Option<Entity> {
        self.0.first().copied()
    }

    #[must_use]
    pub fn contains(&self, e: Entity) -> bool {
        self.0.contains(&e)
    }

    pub fn set(&mut self, mut v: Vec<Entity>) {
        v.sort();
        v.dedup();
        if self.0 != v {
            self.0 = v;
        }
    }

    pub fn toggle(&mut self, e: Entity) {
        let mut v = self.0.clone();
        if let Some(i) = v.iter().position(|x| *x == e) {
            v.remove(i);
        } else {
            v.push(e);
        }
        self.set(v);
    }
}

/// Cursor on the map plane, published each frame after the pointer gate.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct FrontMapCursor {
    /// Map-plane position in tile units (`x`, row).
    pub xy: Option<Vec2>,
    /// The gate lets the map see the pointer (not over chrome / panels).
    pub free: bool,
    /// Screen pixels per tile (symbol hit radius and the drag threshold derive from it).
    pub px_per_tile: f32,
}

/// An in-progress left-drag (map-plane tile coordinates).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct FrontDragBox {
    pub start: Option<Vec2>,
    pub end: Option<Vec2>,
    pub px_per_tile: f32,
    /// The box finished this frame: `(lo, hi, shift-extend)` in tiles. Set on release, cleared
    /// next frame; read by the other selectors (`gui::selection_filter`).
    pub completed: Option<(Vec2, Vec2, bool)>,
}

impl FrontDragBox {
    /// The rectangle to draw, once the drag is long enough to be a box.
    #[must_use]
    pub fn rect(&self) -> Option<(Vec2, Vec2)> {
        let (a, b) = (self.start?, self.end?);
        ((b - a).length() * self.px_per_tile.max(0.05) > DRAG_PX).then(|| (a.min(b), a.max(b)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkerState {
    /// Queued, the executor has not looked at it yet.
    Pending,
    Accepted,
    Rejected(DeploymentReject),
}

/// Brief marker for one issued order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrderMarker {
    pub id: DeploymentOrderId,
    pub kind: DeploymentKind,
    /// Where the order points (the target tile centre; the formation itself for Hold / Fortify).
    pub target: Vec2,
    /// Where the formation was when ordered.
    pub from: Vec2,
    pub state: MarkerState,
    pub age_s: f32,
}

impl OrderMarker {
    fn lifetime_s(&self) -> f32 {
        match self.state {
            MarkerState::Pending => 5.0,
            MarkerState::Accepted => 1.4,
            MarkerState::Rejected(_) => 3.5,
        }
    }
}

/// Short human text for a refusal.
#[must_use]
pub fn reject_text(r: DeploymentReject) -> &'static str {
    match r {
        DeploymentReject::NoSuchFormation => "formation is gone",
        DeploymentReject::NotOwner => "not your formation",
        DeploymentReject::Broken => "broken, cannot take orders",
        DeploymentReject::UnknownTheater => "no such theater",
        DeploymentReject::NothingToHold => "nothing of yours to hold there",
    }
}

/// Order markers and the last notice, for the map and the readout.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FrontOrderFeedback {
    pub markers: Vec<OrderMarker>,
    /// `(text, age_s)`
    pub notice: Option<(String, f32)>,
}

const NOTICE_LIFETIME_S: f32 = 4.0;
const MAX_MARKERS: usize = 64;

impl FrontOrderFeedback {
    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), 0.0));
    }
}

/// Enqueue one order and start its marker. A refused enqueue (full queue) becomes a notice.
fn issue(queue: &mut DeploymentOrderQueue, fb: &mut FrontOrderFeedback, order: DeploymentOrder, target: Vec2, from: Vec2) {
    match queue.enqueue(order) {
        Ok(id) => {
            if fb.markers.len() >= MAX_MARKERS {
                fb.markers.remove(0);
            }
            fb.markers.push(OrderMarker { id, kind: order.kind, target, from, state: MarkerState::Pending, age_s: 0.0 });
        }
        Err(e) => fb.notify(format!("order not queued: {e:?}")),
    }
}

fn tile_center(t: IVec2) -> Vec2 {
    t.as_vec2() + Vec2::splat(0.5)
}

// ---------------------------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------------------------

/// What a right click on `target` means for a formation of `slot`.
#[must_use]
pub fn order_kind_for_target(
    slot: u8,
    target: IVec2,
    theaters: &TheaterBook,
    pressure: Option<&PressurePointBook>,
    hostile_formation_tiles: &[IVec2],
) -> DeploymentKind {
    let near = |a: IVec2, b: IVec2| (a - b).as_vec2().length() <= 1.5;
    if hostile_formation_tiles.iter().any(|t| near(*t, target)) {
        return DeploymentKind::Attack(target);
    }
    let enemy_front = theaters.theaters.iter().flat_map(|t| t.cells.iter()).any(|c| c.tile == target && c.owner != slot);
    if enemy_front {
        return DeploymentKind::Attack(target);
    }
    if let Some(p) = pressure.and_then(|b| {
        b.points
            .iter()
            .filter(|p| p.side == slot && p.kind == PressureKind::Threatened && near(p.tile, target))
            .min_by(|a, b| (a.tile - target).as_vec2().length().total_cmp(&(b.tile - target).as_vec2().length()))
    }) {
        return DeploymentKind::Reinforce { theater: p.theater, tile: p.tile };
    }
    DeploymentKind::Move(target)
}

/// Where the `i`-th of a group stands around a Move target (0 = the target itself).
#[must_use]
pub fn spread_offset(i: usize) -> IVec2 {
    const RING: [(i32, i32); 9] = [(0, 0), (1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
    let (x, y) = RING[i % 9];
    IVec2::new(x, y) * (1 + 2 * (i / 9) as i32)
}

/// The theater a Fortify order should name for this formation: the one it stands in (area of
/// responsibility), else the nearest theater of its faction.
#[must_use]
pub fn theater_for_fortify(f: &Formation, theaters: &TheaterBook) -> Option<TheaterId> {
    let mine = || theaters.theaters.iter().filter(|t| t.pair.0 == f.faction_slot || t.pair.1 == f.faction_slot);
    mine()
        .find(|t| t.aor_contains(f.tile, theaters.depth_tiles))
        .or_else(|| {
            mine().min_by(|a, b| {
                let d = |t: &crate::combat::Theater| (t.centroid - f.tile.as_vec2()).length();
                d(a).total_cmp(&d(b)).then(a.id.cmp(&b.id))
            })
        })
        .map(|t| t.id)
}

/// One line for the readout: what the formation is doing.
#[must_use]
pub fn describe_order(f: &Formation) -> String {
    let at = |t: IVec2| format!("({}, {})", t.x, t.y);
    match (f.posture, f.target) {
        (Posture::Retreat, _) => "broken, falling back".to_string(),
        (Posture::Attack, Some(t)) => format!("attack {}", at(t)),
        (Posture::Move, Some(t)) if f.fortify => format!("moving to dig in at {}", at(t)),
        (Posture::Move, Some(t)) => format!("move to {}", at(t)),
        (_, Some(t)) => format!("heading to {}", at(t)),
        (_, None) if f.fortify && f.dug_in >= 1.0 => "dug in".to_string(),
        (_, None) if f.fortify => "digging in".to_string(),
        (_, None) if f.engaged => "holding, in contact".to_string(),
        (_, None) => "holding".to_string(),
    }
}

/// Player formations whose tile centre lies inside the box.
#[must_use]
pub fn formations_in_box(formations: &[(Entity, Formation)], lo: Vec2, hi: Vec2) -> Vec<Entity> {
    formations
        .iter()
        .filter(|(_, f)| f.faction_slot == PLAYER_SLOT)
        .filter(|(_, f)| {
            let c = tile_center(f.tile);
            c.x >= lo.x && c.x <= hi.x && c.y >= lo.y && c.y <= hi.y
        })
        .map(|(e, _)| *e)
        .collect()
}

fn own_sorted(formations: &Query<(Entity, &Formation)>) -> Vec<Entity> {
    let mut v: Vec<Entity> = formations.iter().filter(|(_, f)| f.faction_slot == PLAYER_SLOT).map(|(e, _)| e).collect();
    v.sort();
    v
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

fn px_per_tile(trace: &MainWorldCameraOrthoTrace) -> f32 {
    if trace.fixed_width > 0.0 && trace.view_pixels.x > 0.0 {
        trace.view_pixels.x / trace.fixed_width
    } else {
        1.0
    }
}

/// Publish the map-plane cursor (after the pointer gate has decided who owns the pointer).
#[allow(clippy::too_many_arguments)]
pub fn update_front_map_cursor_system(
    window: Query<&Window, With<PrimaryWindow>>,
    authority: Option<Res<ViewProjectionAuthority>>,
    desired: Option<Res<MapCameraDesiredRes>>,
    map_vp: Option<Res<SimulationMapViewport>>,
    params: Option<Res<WorldGenParams>>,
    gate: Option<Res<SimulationMapPointerGate>>,
    trace: Option<Res<MainWorldCameraOrthoTrace>>,
    mode: Option<Res<WorldPresentationMode>>,
    pixel_frame: Option<Res<crate::render::pixel_world::PixelWorldCameraFrame>>,
    mut cursor: ResMut<FrontMapCursor>,
) {
    let mut next = FrontMapCursor::default();
    // Both presentations pick through the gate: PixelWorld3D's voxel ray hit, top-down's ortho.
    {
        let pixel = mode.as_deref().is_some_and(|m| m.is_pixel_world());
        next.px_per_tile = if pixel {
            pixel_frame.as_deref().map_or(1.0, |f| f.px_per_tile.max(0.05))
        } else {
            trace.as_deref().map_or(1.0, px_per_tile)
        };
        next.free = gate.as_deref().is_some_and(|g| g.in_play_area)
            && simulation_tool_pointer(gate.as_deref()) == SimulationToolPointer::Free;
        if let (Ok(w), Some(desired), Some(map_vp), Some(params)) = (window.single(), desired, map_vp, params) {
            next.xy = cursor_world_on_map(w, gate.as_deref(), authority.as_deref(), desired.as_ref(), map_vp.as_ref(), params.as_ref())
                .map(|v| Vec2::new(v.x, v.z));
            // Off by default (`RUST_LOG=map_cursor=debug`): pointer against tile, for offset reports.
            if next != *cursor {
                debug!(target: "map_cursor", "pointer {:?} window {}x{} tile {:?}", w.cursor_position(), w.width(), w.height(), next.xy);
            }
        }
    }
    cursor.set_if_neq(next);
}

/// CLICK-UX-1 — build-armed (or Adjust ghost) owns LMB/RMB; formation select/order yields.
#[must_use]
pub fn build_tool_blocks_front_orders(tool: Option<&ActiveBuildTool>) -> bool {
    tool.is_some_and(|t| t.tool != BuildTool::None)
}

fn tool_blocks(tool: &Option<Res<ActiveBuildTool>>) -> bool {
    build_tool_blocks_front_orders(tool.as_deref())
}

fn shift_down(keys: &ButtonInput<KeyCode>) -> bool {
    keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight)
}

/// Selection, box-drag and right-click orders.
#[allow(clippy::too_many_arguments)]
pub fn front_mouse_system(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cursor: Res<FrontMapCursor>,
    tool: Option<Res<ActiveBuildTool>>,
    drone_tool: Option<Res<crate::gui::drone_mission_chrome::DroneAoTool>>,
    theaters: Res<TheaterBook>,
    pressure: Res<PressurePointBook>,
    formations: Query<(Entity, &Formation)>,
    mut selected: ResMut<SelectedFormation>,
    mut drag: ResMut<FrontDragBox>,
    mut queue: ResMut<DeploymentOrderQueue>,
    mut fb: ResMut<FrontOrderFeedback>,
) {
    // Dead or captured formations leave the selection.
    let live: Vec<Entity> = selected
        .0
        .iter()
        .copied()
        .filter(|e| formations.get(*e).is_ok_and(|(_, f)| f.faction_slot == PLAYER_SLOT))
        .collect();
    selected.set(live);

    drag.completed = None;
    let blocked = tool_blocks(&tool);
    let shift = shift_down(&keys);
    let drone_draw =
        crate::gui::drone_mission_chrome::drone_ao_tool_blocks_select(drone_tool.as_deref());
    if drone_draw {
        *drag = FrontDragBox::default();
    }

    // --- left: click / box (yields while D7 drone AO draw tool is armed) ---
    if !drone_draw {
        if drag.start.is_none() {
            if buttons.just_pressed(MouseButton::Left) && cursor.free && !blocked {
                if let Some(at) = cursor.xy {
                    *drag = FrontDragBox {
                        start: Some(at),
                        end: Some(at),
                        px_per_tile: cursor.px_per_tile,
                        completed: None,
                    };
                }
            }
        } else {
            if let Some(at) = cursor.xy {
                drag.end = Some(at);
            }
            drag.px_per_tile = cursor.px_per_tile;
            if buttons.just_released(MouseButton::Left) || !buttons.pressed(MouseButton::Left) {
                let d = *drag;
                *drag = FrontDragBox::default();
                let Some(start) = d.start else { return };
                let all: Vec<(Entity, Formation)> =
                    formations.iter().map(|(e, f)| (e, f.clone())).collect();
                if let Some((lo, hi)) = d.rect() {
                    drag.completed = Some((lo, hi, shift));
                    let mut v = formations_in_box(&all, lo, hi);
                    if shift {
                        v.extend(selected.0.iter().copied());
                    }
                    selected.set(v);
                } else {
                    let reach = (symbol_reach_tiles(d.px_per_tile)).max(0.8);
                    let hit = all
                        .iter()
                        .filter(|(_, f)| f.faction_slot == PLAYER_SLOT)
                        .map(|(e, f)| (*e, (tile_center(f.tile) - start).length()))
                        .filter(|(_, dist)| *dist <= reach)
                        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.to_bits().cmp(&b.0.to_bits())));
                    match (hit, shift) {
                        (Some((e, _)), true) => selected.toggle(e),
                        (Some((e, _)), false) => selected.set(vec![e]),
                        (None, true) => {}
                        (None, false) => selected.set(Vec::new()),
                    }
                }
            }
            return;
        }
    }

    // --- right: order the selection ---
    if buttons.just_pressed(MouseButton::Right) && cursor.free && !blocked {
        let Some(at) = cursor.xy else { return };
        if selected.0.is_empty() {
            return;
        }
        let tile = IVec2::new(at.x.floor() as i32, at.y.floor() as i32);
        let all: Vec<(Entity, &Formation)> = formations.iter().collect();
        let mut group: Vec<(Entity, &Formation)> =
            selected.0.iter().filter_map(|e| all.iter().find(|(x, _)| x == e).copied()).collect();
        group.sort_by_key(|(e, _)| *e);
        for (i, (e, f)) in group.iter().enumerate() {
            let hostile: Vec<IVec2> =
                all.iter().filter(|(_, o)| o.faction_slot != f.faction_slot).map(|(_, o)| o.tile).collect();
            let mut kind = order_kind_for_target(f.faction_slot, tile, &theaters, Some(&pressure), &hostile);
            if let DeploymentKind::Move(t) = kind {
                kind = DeploymentKind::Move(t + spread_offset(i));
            }
            let target = match kind {
                DeploymentKind::Move(t) | DeploymentKind::Attack(t) => tile_center(t),
                DeploymentKind::Reinforce { tile, .. } => tile_center(tile),
                DeploymentKind::Hold | DeploymentKind::Fortify(_) => tile_center(f.tile),
            };
            issue(&mut queue, &mut fb, DeploymentOrder { formation: *e, kind, issued_by: f.faction_slot, priority: 0 }, target, tile_center(f.tile));
        }
    }
}

/// Screen-sized symbol reach in tiles (matches the drawn symbol edge at this zoom).
#[must_use]
pub fn symbol_reach_tiles(px_per_tile: f32) -> f32 {
    (20.0 / px_per_tile.max(0.05)).clamp(0.9, 12.0) * 0.7
}

fn hold_selected(sel: &SelectedFormation, formations: &Query<(Entity, &Formation)>, queue: &mut DeploymentOrderQueue, fb: &mut FrontOrderFeedback) {
    if sel.0.is_empty() {
        fb.notify("nothing selected");
        return;
    }
    for e in &sel.0 {
        if let Ok((_, f)) = formations.get(*e) {
            let at = tile_center(f.tile);
            issue(queue, fb, DeploymentOrder { formation: *e, kind: DeploymentKind::Hold, issued_by: f.faction_slot, priority: 0 }, at, at);
        }
    }
}

fn fortify_selected(
    sel: &SelectedFormation,
    formations: &Query<(Entity, &Formation)>,
    theaters: &TheaterBook,
    queue: &mut DeploymentOrderQueue,
    fb: &mut FrontOrderFeedback,
) {
    if sel.0.is_empty() {
        fb.notify("nothing selected");
        return;
    }
    for e in &sel.0 {
        let Ok((_, f)) = formations.get(*e) else { continue };
        let Some(theater) = theater_for_fortify(f, theaters) else {
            fb.notify("no front to dig in on yet");
            continue;
        };
        let at = tile_center(f.tile);
        issue(queue, fb, DeploymentOrder { formation: *e, kind: DeploymentKind::Fortify(theater), issued_by: f.faction_slot, priority: 0 }, at, at);
    }
}

/// Hotkeys: hold, fortify, cycle selection, overlay and layer toggles.
#[allow(clippy::too_many_arguments)]
pub fn front_key_commands_system(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Option<Res<InputBindings>>,
    capture: Option<Res<KeybindingsUiState>>,
    tool: Option<Res<ActiveBuildTool>>,
    base: Option<Res<State<BaseState>>>,
    theaters: Res<TheaterBook>,
    formations: Query<(Entity, &Formation)>,
    mut selected: ResMut<SelectedFormation>,
    mut settings: ResMut<FrontOverlaySettings>,
    mut queue: ResMut<DeploymentOrderQueue>,
    mut fb: ResMut<FrontOrderFeedback>,
) {
    // Editor text fields and the rebind capture own the keyboard; the keys are play-mode controls.
    let in_sim = base.as_deref().is_none_or(|b| matches!(b.get(), BaseState::Simulation));
    if !in_sim || capture.as_deref().is_some_and(|c| c.capture_slot.is_some()) || tool_blocks(&tool) {
        return;
    }
    let b = bindings.as_deref().cloned().unwrap_or_default();
    let mut s = *settings;
    if keys.just_pressed(b.front_toggle_overlay) {
        s.toggle_all();
    }
    if keys.just_pressed(b.front_toggle_fronts) {
        s.fronts = !s.fronts;
    }
    if keys.just_pressed(b.front_toggle_theaters) {
        s.theaters = !s.theaters;
    }
    if keys.just_pressed(b.front_toggle_pressure) {
        s.pressure = !s.pressure;
    }
    if keys.just_pressed(b.front_toggle_formations) {
        s.formations = !s.formations;
    }
    if keys.just_pressed(b.front_toggle_labels) {
        s.labels = !s.labels;
    }
    if keys.just_pressed(b.front_toggle_territory) {
        s.territory = !s.territory;
    }
    if keys.just_pressed(b.front_toggle_zoc) {
        s.zoc = !s.zoc;
    }
    settings.set_if_neq(s);

    if keys.just_pressed(b.front_cycle_selection) {
        let own = own_sorted(&formations);
        if own.is_empty() {
            fb.notify("no formations to select");
        } else {
            let next = match selected.primary().and_then(|p| own.iter().position(|e| *e == p)) {
                Some(i) => own[(i + 1) % own.len()],
                None => own[0],
            };
            selected.set(vec![next]);
        }
    }
    if keys.just_pressed(b.front_hold) {
        hold_selected(&selected, &formations, &mut queue, &mut fb);
    }
    if keys.just_pressed(b.front_fortify) {
        fortify_selected(&selected, &formations, &theaters, &mut queue, &mut fb);
    }
}

/// Resolve markers against the executor's outcomes and age them out.
pub fn update_order_feedback_system(
    time: Res<Time>,
    outcomes: Option<Res<DeploymentOutcomes>>,
    mut fb: ResMut<FrontOrderFeedback>,
) {
    if fb.markers.is_empty() && fb.notice.is_none() {
        return;
    }
    let dt = time.delta_secs();
    let mut next = fb.clone();
    for m in &mut next.markers {
        m.age_s += dt;
        if m.state == MarkerState::Pending {
            if let Some(r) = outcomes.as_deref().and_then(|o| o.recent.iter().rev().find(|r| r.id == m.id)) {
                m.state = match r.result {
                    Ok(()) => MarkerState::Accepted,
                    Err(e) => {
                        // Age restarts so the refusal is visible for its full lifetime.
                        m.age_s = 0.0;
                        MarkerState::Rejected(e)
                    }
                };
            }
        }
    }
    // Surface the newest refusal as a notice.
    if let Some(e) = next.markers.iter().rev().find_map(|m| match m.state {
        MarkerState::Rejected(e) if m.age_s <= 0.01 => Some(e),
        _ => None,
    }) {
        next.notice = Some((format!("order refused: {}", reject_text(e)), 0.0));
    }
    next.markers.retain(|m| m.age_s < m.lifetime_s());
    if let Some((_, age)) = &mut next.notice {
        *age += dt;
    }
    if next.notice.as_ref().is_some_and(|(_, age)| *age > NOTICE_LIFETIME_S) {
        next.notice = None;
    }
    fb.set_if_neq(next);
}

// ---------------------------------------------------------------------------------------------
// Selected-formation readout (Bevy UI)
// ---------------------------------------------------------------------------------------------

/// Root of the readout panel. Registered with the pointer gate so clicks on it never reach the map.
#[derive(Component)]
pub struct FrontSelectionPanelRoot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Field {
    Title,
    Kind,
    Strength,
    Morale,
    Supply,
    Posture,
    DugIn,
    Order,
    Parts,
    Equipment,
    Notice,
}

#[derive(Component)]
pub struct ReadoutValue(Field);

#[derive(Component, Clone, Copy)]
pub enum ReadoutButton {
    Hold,
    Fortify,
    Refit,
    Clear,
}

fn pct(v: f32) -> String {
    format!("{:.0}%", v.clamp(0.0, 1.0) * 100.0)
}

/// Player word for a part; the sides are tracks or tyres by running gear.
fn part_name(part: VehiclePart, tracks: bool) -> &'static str {
    match part {
        VehiclePart::LeftSide if tracks => "left track",
        VehiclePart::RightSide if tracks => "right track",
        VehiclePart::LeftSide => "left tyres",
        VehiclePart::RightSide => "right tyres",
        VehiclePart::Engine => "engine",
        VehiclePart::Turret => "turret",
        VehiclePart::Gun => "gun",
    }
}

/// Most part totals listed for a multi-selection, so the panel stays on a 1280 × 720 screen.
const SELECTION_PART_LINES: usize = 4;

/// Totals for several selected formations: how many of their vehicles lost each part, the most
/// widespread first; none when all are sound. Each vehicle is (runs on tracks, lost parts).
fn selection_damage_lines(vehicles: &[(bool, LostParts)]) -> Vec<String> {
    let mut totals: Vec<(usize, &str)> = Vec::new();
    for part in VehiclePart::ALL {
        for tracks in [true, false] {
            let name = part_name(part, tracks);
            if !tracks && name == part_name(part, true) {
                continue;
            }
            let n = vehicles.iter().filter(|(t, l)| l.has(part) && part_name(part, *t) == name).count();
            if n > 0 {
                totals.push((n, name));
            }
        }
    }
    if totals.is_empty() {
        return Vec::new();
    }
    totals.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let mut lines = vec!["Lost parts, all selected vehicles:".to_string()];
    lines.extend(totals.iter().take(SELECTION_PART_LINES).map(|(n, name)| format!("{n} of {}: {name}", vehicles.len())));
    let more = totals.len().saturating_sub(SELECTION_PART_LINES);
    if more > 0 {
        lines.push(format!("and {more} more; select one formation for detail"));
    }
    lines
}

/// Panel lines for a formation's lost parts, counted over its vehicles; none when all are sound.
fn formation_damage_lines(
    rules: &KindParts,
    p: &PartsParams,
    condition: &FormationCondition,
    lost: &[LostParts],
) -> Vec<String> {
    let mut lines = Vec::new();
    for part in VehiclePart::ALL {
        let n = lost.iter().filter(|l| l.has(part)).count();
        if n == 0 {
            continue;
        }
        let tracks = rules.running == RunningGear::Tracks;
        let name = part_name(part, tracks);
        let prevents = match part {
            VehiclePart::LeftSide | VehiclePart::RightSide if tracks => "cannot move".to_string(),
            VehiclePart::LeftSide | VehiclePart::RightSide => {
                format!("{} speed; stopped if both sides go", pct(p.one_side_speed))
            }
            VehiclePart::Engine => "cannot move".to_string(),
            VehiclePart::Turret => "gun cannot swing; a stopped vehicle only fires ahead".to_string(),
            VehiclePart::Gun => "cannot fire".to_string(),
        };
        let minutes = rules.parts.iter().find(|r| r.part == part).map_or(0.0, |r| (r.repair_s / 60.0).ceil());
        let repair = format!("crews, out of contact with supply {}+ ({minutes:.0} min)", pct(p.min_repair_supply));
        lines.push(lost_part_line(&format!("{name} ×{n}"), &prevents, &repair));
    }
    if !lines.is_empty() {
        lines.insert(0, format!("Formation speed {} · guns able to fire {}", pct(condition.speed), pct(condition.fire)));
    }
    lines
}

/// The combat surfaces the readout reads (one domain: formations and their vehicles).
#[derive(bevy::ecs::system::SystemParam)]
pub struct FormationReadoutSources<'w, 's> {
    research: Option<Res<'w, crate::research::ResearchCapabilityBook>>,
    formations: Query<'w, 's, (Entity, &'static Formation)>,
    conditions: Query<'w, 's, &'static FormationCondition>,
    members: Query<'w, 's, (&'static FormationMember, Option<&'static MemberDamage>)>,
    balance: Option<Res<'w, FrontBalance>>,
}

impl FormationReadoutSources<'_, '_> {
    fn damage_text(&self, formation: Entity, kind: UnitKind) -> String {
        let (Some(balance), Ok(condition)) = (self.balance.as_deref(), self.conditions.get(formation)) else {
            return String::new();
        };
        let Some(rules) = balance.parts.kind(kind) else {
            return String::new();
        };
        let lost: Vec<LostParts> = self.lost_parts(formation).collect();
        formation_damage_lines(rules, &balance.parts, condition, &lost).join("\n")
    }

    /// One entry per vehicle of the formation, sound ones included.
    fn lost_parts(&self, formation: Entity) -> impl Iterator<Item = LostParts> + '_ {
        self.members
            .iter()
            .filter(move |(m, _)| m.formation == formation)
            .map(|(_, d)| d.map_or_else(LostParts::default, |d| d.lost))
    }

    /// Totals over every selected formation whose kind has damageable parts.
    fn selection_text(&self, selected: &[Entity]) -> String {
        let Some(balance) = self.balance.as_deref() else {
            return String::new();
        };
        let mut vehicles = Vec::new();
        for (e, f) in selected.iter().filter_map(|e| self.formations.get(*e).ok()) {
            if let Some(rules) = balance.parts.kind(f.kind) {
                let tracks = rules.running == RunningGear::Tracks;
                vehicles.extend(self.lost_parts(e).map(|lost| (tracks, lost)));
            }
        }
        selection_damage_lines(&vehicles).join("\n")
    }
}

/// Texts of every readout field for the selection (`None` when there is nothing to show).
fn readout_texts(
    sel: &SelectedFormation,
    formations: &Query<(Entity, &Formation)>,
    notice: Option<&str>,
) -> Option<BTreeMap<Field, String>> {
    let primary = sel.primary().and_then(|e| formations.get(e).ok()).map(|(_, f)| f)?;
    let n = sel.0.len();
    let mut m = BTreeMap::new();
    m.insert(Field::Title, if n > 1 { format!("{n} formations (first shown)") } else { "Formation".to_string() });
    m.insert(Field::Kind, format!("{:?} · slot {}", primary.kind, primary.faction_slot));
    m.insert(Field::Strength, pct(primary.strength));
    m.insert(Field::Morale, pct(primary.morale));
    m.insert(Field::Supply, pct(primary.supply));
    m.insert(Field::Posture, format!("{:?}{}", primary.posture, if primary.engaged { " · in contact" } else { "" }));
    m.insert(Field::DugIn, pct(primary.dug_in));
    m.insert(Field::Order, describe_order(primary));
    m.insert(Field::Notice, notice.unwrap_or("").to_string());
    Some(m)
}

#[allow(clippy::too_many_arguments)]
pub fn sync_front_selection_panel(
    mut commands: Commands,
    base: Option<Res<State<BaseState>>>,
    selected: Res<SelectedFormation>,
    fb: Res<FrontOrderFeedback>,
    sources: FormationReadoutSources,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    roots: Query<Entity, With<FrontSelectionPanelRoot>>,
    mut values: Query<(&ReadoutValue, &mut Text)>,
) {
    // Both presentations: PixelWorld3D drapes the same front layer and picks through the gate.
    let in_sim = base.as_deref().is_none_or(|b| matches!(b.get(), BaseState::Simulation));
    let texts = in_sim
        .then(|| readout_texts(&selected, &sources.formations, fb.notice.as_ref().map(|(t, _)| t.as_str())))
        .flatten();
    let Some(mut texts) = texts else {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    };
    if let Some((e, f)) = selected.primary().and_then(|e| sources.formations.get(e).ok()) {
        let parts = if selected.0.len() > 1 { sources.selection_text(&selected.0) } else { sources.damage_text(e, f.kind) };
        texts.insert(Field::Parts, parts);
        use crate::combat::formation::REFIT;
        let message = match sources.research.as_deref() {
            _ if f.kind == UnitKind::Infantry => String::new(),
            _ if f.refitted => "Modernized · engine, optics, armor, gun".into(),
            Some(b) if b.unlocked_for(PLAYER_SLOT, REFIT) => {
                if f.can_refit() { "Refit available for primary formation" } else { "Hold out of combat to refit" }.into()
            }
            Some(b) => match b.faction(PLAYER_SLOT).filter(|fac| fac.active.is_some()) {
                Some(fac) if fac.active.as_deref() == Some(REFIT) =>
                    format!("Vehicle research {:.0} / {:.0}", fac.progress_points, b.catalog_get(REFIT).map_or(0., |d| d.cost)),
                Some(_) => "Other research underway".into(),
                None => "Refit starts vehicle research".into(),
            },
            None => String::new(),
        };
        texts.insert(Field::Equipment, message);
    }
    if roots.is_empty() {
        let (Some(palette), Some(mono)) = style else { return };
        let kit = UiKit::new(&palette, mono.0.clone());
        let mut node = Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(16.0),
            left: Val::Percent(50.0),
            margin: UiRect::left(Val::Px(-150.0)),
            width: Val::Px(300.0),
            ..default()
        };
        node.align_self = AlignSelf::FlexEnd;
        commands
            .spawn((
                FrontSelectionPanelRoot,
                panel_bundle(&palette, node),
                crate::gui::hud::panel_drag::HudPanelDrag::default(),
                ZIndex(940),
            ))
            .with_children(|root| {
            spawn_header(root, &kit, "Formation", ReadoutValue(Field::Title), None::<ReadoutButton>);
            for (label, field) in [
                ("Kind", Field::Kind),
                ("Strength", Field::Strength),
                ("Morale", Field::Morale),
                ("Supply", Field::Supply),
                ("Posture", Field::Posture),
                ("Dug in", Field::DugIn),
                ("Order", Field::Order),
            ] {
                spawn_label_row(root, &kit, label, "-", ReadoutValue(field));
            }
            spawn_note(root, &kit, "", false, ReadoutValue(Field::Parts));
            spawn_note(root, &kit, "", false, ReadoutValue(Field::Equipment));
            spawn_note(root, &kit, "", true, ReadoutValue(Field::Notice));
            root.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(4.0), ..default() }).with_children(|row| {
                for (label, tip, which) in [
                    ("Hold", "Hold position (hotkey in Options -> Key bindings)", ReadoutButton::Hold),
                    ("Dig in", "Fortify the theater this formation stands in", ReadoutButton::Fortify),
                    ("Refit", "Research, then refit the primary vehicle formation while stationary outside combat. +10% speed and firepower, improved optics, 10% less direct fire damage.", ReadoutButton::Refit),
                    ("Clear", "Deselect", ReadoutButton::Clear),
                ] {
                    spawn_button(row, &kit, label, UiButton::new(UiButtonVariant::Normal), which)
                        .insert(UiTooltip(tip.to_string()));
                }
            });
        });
        return; // texts fill in next frame, once the nodes exist
    }
    for (v, mut t) in &mut values {
        if let Some(s) = texts.get(&v.0) {
            set_text_if_changed(&mut t, s);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn front_panel_buttons_system(
    interactions: Query<(&DeprecatedInteraction, &UiButton, &ReadoutButton), Changed<DeprecatedInteraction>>,
    theaters: Res<TheaterBook>,
    formations: Query<(Entity, &Formation)>,
    mut selected: ResMut<SelectedFormation>,
    mut queue: ResMut<DeploymentOrderQueue>,
    mut fb: ResMut<FrontOrderFeedback>,
    research: (Option<Res<crate::research::ResearchCapabilityBook>>, Option<ResMut<crate::research::ResearchCommandQueue>>),
    mut refits: Option<ResMut<crate::combat::formation::RefitOrders>>,
) {
    use crate::combat::formation::REFIT;
    let (book, mut requests) = research;
    for (interaction, button, which) in &interactions {
        if !ui_button_fired(interaction, button) {
            continue;
        }
        match which {
            ReadoutButton::Hold => hold_selected(&selected, &formations, &mut queue, &mut fb),
            ReadoutButton::Fortify => fortify_selected(&selected, &formations, &theaters, &mut queue, &mut fb),
            ReadoutButton::Refit => {
                let Some((e, f)) = selected.primary().and_then(|e| formations.get(e).ok()) else { continue };
                if f.faction_slot != PLAYER_SLOT || f.refitted || f.kind == UnitKind::Infantry { continue; }
                let Some(b) = book.as_deref() else { continue };
                if b.unlocked_for(PLAYER_SLOT, REFIT) {
                    if let Some(q) = refits.as_mut().filter(|_| f.can_refit()) { q.0.push((PLAYER_SLOT, e)); }
                } else if b.faction(PLAYER_SLOT).is_none_or(|fac| fac.active.is_none()) {
                    if let Some(q) = requests.as_mut() { q.focus(PLAYER_SLOT, REFIT); }
                }
            }
            ReadoutButton::Clear => selected.set(Vec::new()),
        }
    }
}

pub struct FrontControlsPlugin;

impl Plugin for FrontControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FrontOverlaySettings>()
            .init_resource::<SelectedFormation>()
            .init_resource::<FrontMapCursor>()
            .init_resource::<FrontDragBox>()
            .init_resource::<FrontOrderFeedback>()
            .init_resource::<DeploymentOrderQueue>()
            .init_resource::<TheaterBook>()
            .init_resource::<PressurePointBook>()
            .init_resource::<ActiveBuildTool>()
            .init_resource::<crate::gui::logistics_focus::HudLogisticsFocus>()
            .init_resource::<crate::gui::logistics_focus::HudRoadFocus>()
            .init_resource::<crate::gui::logistics_focus::HudRoadReport>()
            .init_resource::<crate::gui::hud::road_info_card::HudRoadLampReport>()
            .init_resource::<crate::gui::hud::road_info_card::HudRoadRepairReport>()
            .init_resource::<crate::gui::hud::power_line_card::HudPowerLineFocus>()
            .init_resource::<crate::gui::hud::power_line_card::HudPowerLineReport>()
            .init_resource::<crate::gui::hud::ruin_card::HudRuinFocus>()
            .init_resource::<crate::gui::hud::ruin_card::HudRuinReport>();
        crate::gui::drone_mission_chrome::register_drone_mission_chrome(app);
        app.add_systems(
                Update,
                (
                    update_front_map_cursor_system,
                    crate::gui::drone_mission_chrome::drone_ao_draw_system,
                    front_mouse_system,
                    // What clicks / boxes select (all / buildings / civilian / military).
                    crate::gui::selection_filter::apply_selection_filter_to_formations_system,
                    crate::gui::selection_filter::box_select_sites_system,
                    crate::gui::selection_filter::box_select_vehicles_system,
                    crate::gui::selection_filter::click_pick_vehicle_system,
                    crate::gui::hud::site_map_pick::clear_formation_selection_when_build_armed,
                    crate::gui::hud::site_map_pick::map_pick_site_focus_system,
                    crate::gui::hud::ruin_card::map_pick_ruin_focus_system,
                    crate::gui::selection_filter::click_pick_yard_system,
                    crate::gui::hud::road_info_card::map_pick_road_focus_system,
                    crate::gui::hud::power_line_card::map_pick_power_line_focus_system,
                    front_key_commands_system,
                    crate::gui::drone_mission_chrome::drone_mission_hotkey_system,
                    front_panel_buttons_system,
                    update_order_feedback_system,
                )
                    .chain()
                    .in_set(FrontControlsSet)
                    .after(PointerGateSet::Publish),
            )
            .add_systems(Update, sync_front_selection_panel.after(FrontControlsSet))
            .init_resource::<crate::gui::selection_filter::SelectionFilter>()
            .init_resource::<crate::gui::selection_filter::SelectedSites>()
            .init_resource::<crate::gui::selection_filter::SelectedVehicles>()
            .init_resource::<crate::gui::selection_filter::HudVehicleFocus>()
            .init_resource::<crate::gui::hud::panel_drag::HudCardPlacements>()
            .add_systems(
                Update,
                (
                    crate::gui::selection_filter::cycle_selection_filter_system,
                    crate::gui::selection_filter::spawn_selection_filter_strip_system,
                    crate::gui::selection_filter::selection_filter_strip_system,
                    crate::gui::hud::vehicle_info_card::sync_vehicle_info_card_system,
                )
                    .before(FrontControlsSet)
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{OutcomeRecord, UnitKind};
    use crate::gui::style::widgets::test_support::init_ok;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<InputBindings>()
            .init_resource::<DeploymentOutcomes>()
            .insert_resource(Time::<()>::default())
            .add_plugins(FrontControlsPlugin);
        // Run the controls without the window-dependent cursor system: tests publish the cursor.
        app
    }

    fn spawn(app: &mut App, slot: u8, x: i32, y: i32) -> Entity {
        app.world_mut().spawn(Formation::new(slot, UnitKind::Infantry, IVec2::new(x, y))).id()
    }

    fn set_cursor(app: &mut App, at: Vec2, free: bool) {
        *app.world_mut().resource_mut::<FrontMapCursor>() = FrontMapCursor { xy: Some(at), free, px_per_tile: 20.0 };
    }

    fn step(app: &mut App) {
        // The cursor system needs a window; run only the controls that read the published cursor.
        let mut schedule = Schedule::default();
        schedule.add_systems((front_mouse_system, front_key_commands_system, update_order_feedback_system).chain());
        schedule.run(app.world_mut());
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
    }

    fn press(app: &mut App, b: MouseButton, at: Vec2) {
        set_cursor(app, at, true);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(b);
        step(app);
    }

    fn release(app: &mut App, b: MouseButton, at: Vec2) {
        set_cursor(app, at, true);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().release(b);
        step(app);
    }

    fn click(app: &mut App, b: MouseButton, at: Vec2) {
        press(app, b, at);
        release(app, b, at);
    }

    fn queued(app: &App) -> Vec<DeploymentOrder> {
        app.world().resource::<DeploymentOrderQueue>().iter().map(|(_, o)| *o).collect()
    }

    #[test]
    fn build_tool_armed_blocks_front_orders_helper() {
        use crate::construction::{ActiveBuildTool, BuildTool, BuildingArchetypeId};
        assert!(!build_tool_blocks_front_orders(None));
        let idle = ActiveBuildTool {
            tool: BuildTool::None,
            ..Default::default()
        };
        assert!(!build_tool_blocks_front_orders(Some(&idle)));
        let armed = ActiveBuildTool {
            tool: BuildTool::Building(BuildingArchetypeId::Factory),
            ..Default::default()
        };
        assert!(build_tool_blocks_front_orders(Some(&armed)));
    }

    #[test]
    fn armed_build_tool_blocks_selection_and_orders() {
        use crate::construction::{ActiveBuildTool, BuildTool, BuildingArchetypeId};
        let mut app = app();
        let a = spawn(&mut app, 0, 10, 10);
        *app.world_mut().resource_mut::<ActiveBuildTool>() = ActiveBuildTool {
            tool: BuildTool::Building(BuildingArchetypeId::Factory),
            ..Default::default()
        };
        click(&mut app, MouseButton::Left, Vec2::new(10.5, 10.5));
        assert!(
            app.world().resource::<SelectedFormation>().0.is_empty(),
            "build-armed must not select formations"
        );
        click(&mut app, MouseButton::Right, Vec2::new(20.5, 20.5));
        assert!(queued(&app).is_empty(), "build-armed must not enqueue orders");
        let _ = a;
    }

    #[test]
    fn click_shift_click_and_box_select_then_one_order_each() {
        let mut app = app();
        let a = spawn(&mut app, 0, 10, 10);
        let b = spawn(&mut app, 0, 12, 10);
        let c = spawn(&mut app, 0, 40, 40);
        let _enemy = spawn(&mut app, 1, 11, 11);
        click(&mut app, MouseButton::Left, Vec2::new(10.5, 10.5));
        assert_eq!(app.world().resource::<SelectedFormation>().0, vec![a]);
        // Shift-click adds, shift-click again removes.
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
        click(&mut app, MouseButton::Left, Vec2::new(12.5, 10.5));
        assert_eq!(app.world().resource::<SelectedFormation>().0.len(), 2);
        click(&mut app, MouseButton::Left, Vec2::new(12.5, 10.5));
        assert_eq!(app.world().resource::<SelectedFormation>().0, vec![a]);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::ShiftLeft);
        // Box over a and b only (the enemy inside is not selectable).
        press(&mut app, MouseButton::Left, Vec2::new(8.0, 8.0));
        release(&mut app, MouseButton::Left, Vec2::new(14.0, 14.0));
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(app.world().resource::<SelectedFormation>().0, want);
        assert!(!app.world().resource::<SelectedFormation>().contains(c));
        // One order per selected formation; moves are spread.
        click(&mut app, MouseButton::Right, Vec2::new(20.5, 20.5));
        let orders = queued(&app);
        assert_eq!(orders.len(), 2);
        let targets: Vec<_> = orders.iter().map(|o| o.kind).collect();
        assert_ne!(targets[0], targets[1]);
        assert!(orders.iter().all(|o| matches!(o.kind, DeploymentKind::Move(t) if (t - IVec2::new(20, 20)).abs().max_element() <= 1)));
        assert_eq!(app.world().resource::<FrontOrderFeedback>().markers.len(), 2);
    }

    #[test]
    fn keys_hold_cycle_and_toggle_layers_and_respect_rebind_capture() {
        let mut app = app();
        let a = spawn(&mut app, 0, 5, 5);
        let b = spawn(&mut app, 0, 6, 5);
        let b_keys = InputBindings::default();
        let tap = |app: &mut App, k: KeyCode| {
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(k);
            step(app);
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(k);
        };
        tap(&mut app, b_keys.front_cycle_selection);
        let first = app.world().resource::<SelectedFormation>().primary().unwrap();
        tap(&mut app, b_keys.front_cycle_selection);
        let second = app.world().resource::<SelectedFormation>().primary().unwrap();
        assert_ne!(first, second);
        assert!([a, b].contains(&first) && [a, b].contains(&second));
        tap(&mut app, b_keys.front_hold);
        assert!(queued(&app).iter().any(|o| o.kind == DeploymentKind::Hold && o.formation == second));
        tap(&mut app, b_keys.front_toggle_pressure);
        assert!(!app.world().resource::<FrontOverlaySettings>().pressure);
        tap(&mut app, b_keys.front_toggle_overlay);
        assert!(!app.world().resource::<FrontOverlaySettings>().any(), "one layer was off, others on -> all off");
        tap(&mut app, b_keys.front_toggle_overlay);
        assert!(app.world().resource::<FrontOverlaySettings>().fronts);
        // While a binding is being captured, keys do nothing.
        app.insert_resource(KeybindingsUiState { capture_slot: Some(crate::gui::options_keybindings_ui::BindingSlot::FrontHold), ..default() });
        let before = queued(&app).len();
        tap(&mut app, b_keys.front_hold);
        assert_eq!(queued(&app).len(), before);
    }

    #[test]
    fn refused_order_flashes_and_notifies() {
        let mut app = app();
        let a = spawn(&mut app, 0, 5, 5);
        app.world_mut().resource_mut::<SelectedFormation>().set(vec![a]);
        click(&mut app, MouseButton::Right, Vec2::new(9.5, 5.5));
        let id = app.world().resource::<FrontOrderFeedback>().markers[0].id;
        // The executor refuses it.
        app.world_mut().resource_mut::<DeploymentOutcomes>().recent.push(OutcomeRecord {
            id,
            formation: a,
            kind: DeploymentKind::Hold,
            issued_by: 0,
            result: Err(DeploymentReject::Broken),
            at_micros: 0,
        });
        step(&mut app);
        let fb = app.world().resource::<FrontOrderFeedback>();
        assert!(matches!(fb.markers[0].state, MarkerState::Rejected(DeploymentReject::Broken)));
        assert!(fb.notice.as_ref().is_some_and(|(t, _)| t.contains("refused")), "{:?}", fb.notice);
    }

    #[test]
    fn gate_closed_or_enemy_only_means_no_selection_or_orders() {
        let mut app = app();
        let _a = spawn(&mut app, 0, 5, 5);
        let e = spawn(&mut app, 1, 30, 5);
        set_cursor(&mut app, Vec2::new(5.5, 5.5), false);
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        step(&mut app);
        assert!(app.world().resource::<SelectedFormation>().0.is_empty());
        click(&mut app, MouseButton::Left, Vec2::new(30.5, 5.5));
        assert!(!app.world().resource::<SelectedFormation>().contains(e));
    }

    #[test]
    fn pure_helpers() {
        assert_eq!(spread_offset(0), IVec2::ZERO);
        assert_ne!(spread_offset(1), spread_offset(2));
        let mut f = Formation::new(0, UnitKind::Infantry, IVec2::new(1, 1));
        assert_eq!(describe_order(&f), "holding");
        f.fortify = true;
        assert_eq!(describe_order(&f), "digging in");
        f.dug_in = 1.0;
        assert_eq!(describe_order(&f), "dug in");
        f.posture = Posture::Retreat;
        assert!(describe_order(&f).contains("broken"));
        let mut s = FrontOverlaySettings::default();
        s.toggle_all();
        assert!(!s.any());
    }

    #[test]
    fn formation_damage_names_each_lost_part_and_says_nothing_when_sound() {
        let rules = KindParts {
            kind: UnitKind::Armor,
            running: RunningGear::Tracks,
            hull_weight: 0.0,
            parts: vec![crate::combat::formation_parts::PartRule { part: VehiclePart::Engine, weight: 1.0, repair_s: 120.0 }],
        };
        let p = PartsParams::default();
        let condition = FormationCondition::default();
        assert!(formation_damage_lines(&rules, &p, &condition, &[LostParts::default()]).is_empty());
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::Engine);
        let lines = formation_damage_lines(&rules, &p, &condition, &[lost, lost]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[1], "Lost engine ×2: cannot move. Repair: crews, out of contact with supply 30%+ (2 min).");
    }

    #[test]
    fn several_formations_total_each_lost_part_and_cap_the_list() {
        let sound = LostParts::default();
        assert!(selection_damage_lines(&[(true, sound), (false, sound)]).is_empty());
        let mut engine = sound;
        engine.lose(VehiclePart::Engine);
        let lines = selection_damage_lines(&[(true, engine), (false, engine), (true, sound)]);
        assert_eq!(lines[1..], ["2 of 3: engine".to_string()]);
        let mut all = sound;
        VehiclePart::ALL.into_iter().for_each(|p| all.lose(p));
        let lines = selection_damage_lines(&[(true, all), (false, all), (false, engine)]);
        assert_eq!(lines.len(), SELECTION_PART_LINES + 2, "{lines:?}");
        assert_eq!(lines[1], "3 of 3: engine");
        assert_eq!(lines[SELECTION_PART_LINES + 1], "and 3 more; select one formation for detail");
    }

    #[test]
    fn systems_have_disjoint_queries() {
        init_ok(front_mouse_system);
        init_ok(front_key_commands_system);
        init_ok(update_order_feedback_system);
        init_ok(front_panel_buttons_system);
        init_ok(sync_front_selection_panel);
        init_ok(update_front_map_cursor_system);
    }
}
