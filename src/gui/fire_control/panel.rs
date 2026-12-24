//! Split-pane Fire Control drawer (registry + domain grid + asset strip).

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::combat::fire_mission::{
    DistributionMode, DomainParams, FireControlSnapshot, FireControlSnapshotRes, FireControlUiState,
    FireDomain, PackageStatus, RowStatus, StrikePackageIntent, StrikePackageIntentQueue,
};
use crate::gui::hud::panel_drag::{HudPanelDrag, PANEL_GRAB_BAR_PX};
use crate::gui::input_bindings::InputBindings;
use crate::gui::style::{
    spawn_jewel_button, CmdUiMonoFont, JewelKind, JewelLamp, JewelLabel, UiPalette,
};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::DeprecatedInteraction;
use bevy::ui::FocusPolicy;
use bevy::window::PrimaryWindow;

#[derive(Component)]
struct FireControlRoot;

#[derive(Component)]
struct FireControlBody;

/// Left registry column — width follows live resize without a full rebuild.
#[derive(Component)]
struct FireControlRegistry;

/// Which edge/corner is being dragged to resize (panel is bottom-right anchored).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeEdge {
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
}

/// Invisible hit strip / corner for live resize (Button so panel-drag ignores it).
#[derive(Component)]
struct FireControlResizeGrip(ResizeEdge);

/// Player layout for Fire Control — survives rebuilds; drives drag + resize + font scale.
#[derive(Resource, Debug, Clone)]
pub struct FireControlLayout {
    /// Added to the bottom-right anchor (same convention as other HUD panels).
    pub offset: Vec2,
    /// Logical panel size (px).
    pub size: Vec2,
}

impl Default for FireControlLayout {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            // Style card was 58%×42% / min 680×360 — too large for play; start compact.
            size: Vec2::new(520.0, 300.0),
        }
    }
}

impl FireControlLayout {
    /// Floor keeps registry + sheet + action chips readable without wrapping chrome.
    pub const MIN: Vec2 = Vec2::new(480.0, 280.0);
    pub const MAX: Vec2 = Vec2::new(1100.0, 720.0);
    const EDGE_PX: f32 = 8.0;
    const CORNER_PX: f32 = 16.0;
    /// Fixed type — resize only changes geometry so live drag never reflows fonts.
    pub const BODY_PT: f32 = 10.5;
    pub const TITLE_PT: f32 = 11.5;

    #[must_use]
    pub fn clamp_size(size: Vec2) -> Vec2 {
        Vec2::new(
            size.x.clamp(Self::MIN.x, Self::MAX.x),
            size.y.clamp(Self::MIN.y, Self::MAX.y),
        )
    }

    #[must_use]
    pub fn font_pt(&self) -> f32 {
        Self::BODY_PT
    }

    #[must_use]
    pub fn title_pt(&self) -> f32 {
        Self::TITLE_PT
    }

    /// Registry column width from panel width (shrinks on narrow resize).
    #[must_use]
    pub fn registry_w(&self) -> f32 {
        (self.size.x * 0.34).clamp(148.0, 220.0)
    }
}

/// Package list row title — updated in place so status ticks do not rebuild the panel.
#[derive(Component)]
struct FirePackageRowLabel(String);

/// Top-bar status counts strip.
#[derive(Component)]
struct FireControlCountsLabel;

#[derive(Component, Clone, Debug)]
enum FireAction {
    ClosePanel,
    NewPackage(FireDomain),
    Select(String),
    FilterDomain(Option<FireDomain>),
    ToggleTargeting,
    SetDistribution(String, DistributionMode),
    Stage(String),
    Execute(String),
    Pause(String),
    Resume(String),
    Abort(String),
    ClonePkg(String),
    ToggleAsset {
        package_id: String,
        asset: u64,
        assigned: bool,
    },
    DeleteTarget(String, String),
    /// Request WX override confirm bar (does not apply until ConfirmWxOverride).
    RequestWxOverride { package_id: String, enabled: bool },
    ConfirmWxOverride { package_id: String, enabled: bool },
    CancelWxOverride,
    SetVolley { package_id: String, target_id: String, volley: u32 },
    SetContinuous { package_id: String, target_id: String, continuous: bool },
    /// Clear an equipment-unit snap, keeping the position as an area aim.
    AimAtArea { package_id: String, target_id: String },
}

#[derive(Resource, Debug, Default)]
struct FireControlRebuildStamp(u64);

pub struct FireControlPanelPlugin;

impl Plugin for FireControlPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FireControlRebuildStamp>()
            .init_resource::<FireControlLayout>()
            .init_resource::<FireResizeCursor>()
            .add_systems(
                Update,
                (
                    (
                        toggle_panel_hotkey,
                        apply_fire_actions,
                        rebuild_fire_control_panel,
                        sync_fire_control_live_labels,
                    )
                        .chain(),
                    // Resize first so the same frame's place applies the new size (no 1-frame lag).
                    resize_fire_control_panel_system,
                    fire_control_resize_cursor_system.after(resize_fire_control_panel_system),
                    persist_fire_control_drag_system
                        .after(crate::gui::hud::panel_drag::drag_hud_panels_system),
                    place_fire_control_panel_system
                        .after(persist_fire_control_drag_system)
                        .after(resize_fire_control_panel_system),
                )
                    .run_if(in_simulation_or_editor),
            );
    }
}

fn toggle_panel_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut ui: ResMut<FireControlUiState>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        // Smooth exit: targeting off first, then close the drawer.
        if ui.targeting_mode {
            ui.targeting_mode = false;
            return;
        }
        if ui.panel_open {
            ui.panel_open = false;
            ui.wx_override_pending = None;
            return;
        }
    }
    if keys.just_pressed(bindings.toggle_fire_control_panel) {
        ui.panel_open = !ui.panel_open;
        if !ui.panel_open {
            ui.targeting_mode = false;
            ui.wx_override_pending = None;
        }
    }
}

/// One fire-control click per mouse-down. Full panel rebuild under a held click must not
/// re-fire `Pressed` on freshly spawned chips (that was spawning duplicate package rows).
#[derive(Default)]
struct FireActionPressGate {
    /// When false, ignore `Pressed` until the primary mouse button is released.
    accept: bool,
}

fn apply_fire_actions(
    mut interactions: Query<(&DeprecatedInteraction, &FireAction), Changed<DeprecatedInteraction>>,
    mut intents: ResMut<StrikePackageIntentQueue>,
    mut ui: ResMut<FireControlUiState>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut gate: Local<FireActionPressGate>,
) {
    if !mouse.pressed(MouseButton::Left) {
        gate.accept = true;
    }
    for (interaction, action) in interactions.iter_mut() {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        if !gate.accept {
            continue;
        }
        gate.accept = false;
        match action {
            FireAction::ClosePanel => {
                ui.panel_open = false;
                ui.wx_override_pending = None;
                ui.targeting_mode = false;
            }
            FireAction::NewPackage(d) => {
                intents.push(StrikePackageIntent::Create {
                    name: format!("{} Package", d.label()),
                    domain: *d,
                });
                // Smooth path: create selects the draft (book.insert) and arms map targeting.
                ui.panel_open = true;
                ui.targeting_mode = true;
            }
            FireAction::Select(id) => {
                intents.push(StrikePackageIntent::Select {
                    package_id: Some(id.clone()),
                });
            }
            FireAction::FilterDomain(f) => ui.domain_filter = *f,
            FireAction::ToggleTargeting => {
                ui.targeting_mode = !ui.targeting_mode;
                if ui.targeting_mode {
                    ui.panel_open = true;
                }
            }
            FireAction::SetDistribution(id, mode) => {
                intents.push(StrikePackageIntent::SetDistribution {
                    package_id: id.clone(),
                    mode: *mode,
                });
            }
            FireAction::Stage(id) => {
                intents.push(StrikePackageIntent::Stage {
                    package_id: id.clone(),
                });
            }
            FireAction::Execute(id) => {
                intents.push(StrikePackageIntent::Execute {
                    package_id: id.clone(),
                });
            }
            FireAction::Pause(id) => {
                intents.push(StrikePackageIntent::Pause {
                    package_id: id.clone(),
                });
            }
            FireAction::Resume(id) => {
                intents.push(StrikePackageIntent::Resume {
                    package_id: id.clone(),
                });
            }
            FireAction::Abort(id) => {
                intents.push(StrikePackageIntent::Abort {
                    package_id: id.clone(),
                });
            }
            FireAction::ClonePkg(id) => {
                intents.push(StrikePackageIntent::CloneCompleted {
                    package_id: id.clone(),
                });
            }
            FireAction::ToggleAsset {
                package_id,
                asset,
                assigned,
            } => {
                intents.push(StrikePackageIntent::AssignAsset {
                    package_id: package_id.clone(),
                    asset: *asset,
                    assigned: *assigned,
                });
            }
            FireAction::DeleteTarget(pid, tid) => {
                intents.push(StrikePackageIntent::RemoveTarget {
                    package_id: pid.clone(),
                    target_id: tid.clone(),
                });
            }
            FireAction::RequestWxOverride {
                package_id,
                enabled,
            } => {
                ui.wx_override_pending = Some((package_id.clone(), *enabled));
            }
            FireAction::ConfirmWxOverride {
                package_id,
                enabled,
            } => {
                let enabled = ui
                    .wx_override_pending
                    .as_ref()
                    .filter(|(id, _)| id == package_id)
                    .map(|(_, e)| *e)
                    .unwrap_or(*enabled);
                intents.push(StrikePackageIntent::OverrideWeatherHold {
                    package_id: package_id.clone(),
                    enabled,
                });
                ui.wx_override_pending = None;
            }
            FireAction::CancelWxOverride => {
                ui.wx_override_pending = None;
            }
            FireAction::SetVolley {
                package_id,
                target_id,
                volley,
            } => {
                intents.push(StrikePackageIntent::UpdateTarget {
                    package_id: package_id.clone(),
                    target_id: target_id.clone(),
                    volley_size: Some(*volley),
                    continuous: None,
                    area_radius: None,
                });
            }
            FireAction::SetContinuous {
                package_id,
                target_id,
                continuous,
            } => {
                intents.push(StrikePackageIntent::UpdateTarget {
                    package_id: package_id.clone(),
                    target_id: target_id.clone(),
                    volley_size: None,
                    continuous: Some(*continuous),
                    area_radius: None,
                });
            }
            FireAction::AimAtArea {
                package_id,
                target_id,
            } => {
                intents.push(StrikePackageIntent::SetTargetAim {
                    package_id: package_id.clone(),
                    target_id: target_id.clone(),
                    aim: None,
                });
            }
        }
    }
}

fn rebuild_fire_control_panel(
    mut commands: Commands,
    ui: Res<FireControlUiState>,
    snap: Res<FireControlSnapshotRes>,
    layout: Res<FireControlLayout>,
    mono: Option<Res<CmdUiMonoFont>>,
    palette: Res<UiPalette>,
    tray: Option<Res<crate::gui::hud::ContextTrayState>>,
    mut stamp: ResMut<FireControlRebuildStamp>,
    roots: Query<Entity, With<FireControlRoot>>,
) {
    // Structural hash only — package *status* ticks every sim step and must not rebuild the
    // whole tree (rebuild-under-cursor was the duplicate-row bug). Row titles sync separately.
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ui.panel_open.hash(&mut h);
        ui.targeting_mode.hash(&mut h);
        ui.domain_filter.hash(&mut h);
        ui.wx_override_pending.hash(&mut h);
        // Size is NOT hashed: live resize updates Node w/h (+ registry width) only.
        // Fonts are fixed so mouse-up must not force a rebuild (that flash felt "swishy").
        snap.0.packages.len().hash(&mut h);
        snap.0.selected_id.hash(&mut h);
        for p in &snap.0.packages {
            p.package_id.hash(&mut h);
            p.domain_type.hash(&mut h);
            p.targets.len().hash(&mut h);
            p.assigned_assets.len().hash(&mut h);
            p.weather_hold.hash(&mut h);
            p.weather_override.hash(&mut h);
            p.dry_wait.is_some().hash(&mut h);
            for t in &p.targets {
                t.target_id.hash(&mut h);
                t.target_instance.is_some().hash(&mut h);
            }
        }
        snap.0.assets.len().hash(&mut h);
        h.finish()
    };
    if hash == stamp.0 && !roots.is_empty() {
        return;
    }
    stamp.0 = hash;

    for e in roots.iter() {
        commands.entity(e).despawn();
    }
    if !ui.panel_open {
        return;
    }

    let font = mono.map(|m| m.0.clone());
    let look = palette.clone();
    let tray_h = tray
        .as_deref()
        .map(crate::gui::hud::simulation_pointer_gate::context_tray_chrome_height)
        .unwrap_or(crate::gui::hud::CONTEXT_TRAY_TAB_H_PX);
    // UI-6: subtle frame idle; accent when armed (targeting).
    let border = crate::gui::style::floating_window_frame(&look, ui.targeting_mode);
    let size = FireControlLayout::clamp_size(layout.size);
    let right = 12.0 - layout.offset.x;
    let bottom = tray_h + 10.0 - layout.offset.y;
    let pt = layout.font_pt();

    commands
        .spawn((
            FireControlRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(right),
                bottom: Val::Px(bottom),
                width: Val::Px(size.x),
                min_width: Val::Px(FireControlLayout::MIN.x),
                max_width: Val::Px(FireControlLayout::MAX.x),
                height: Val::Px(size.y),
                min_height: Val::Px(FireControlLayout::MIN.y),
                max_height: Val::Px(FireControlLayout::MAX.y),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(
                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                )),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(look.bevy_hud_panel_fill()),
            border,
            FocusPolicy::Block,
            HudPanelDrag {
                offset: layout.offset,
                anywhere: false,
            },
            crate::gui::style::FloatingWindowRoot {
                focused: ui.targeting_mode,
            },
            ZIndex(960),
            Name::new("fire_control_root"),
        ))
        .with_children(|root| {
            build_top_bar(root, &look, font.as_ref(), &ui, &snap.0, layout.title_pt());
            root.spawn((
                FireControlBody,
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    flex_direction: FlexDirection::Row,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .with_children(|body| {
                build_registry(body, &look, font.as_ref(), &ui, &snap.0, pt, layout.registry_w());
                body.spawn((
                    Node {
                        width: Val::Px(1.0),
                        height: Val::Percent(100.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(look.bevy_border_subtle()),
                ));
                build_editor(body, &look, font.as_ref(), &ui, &snap.0, pt);
            });
            spawn_resize_edges(root);
        });
}

/// Invisible resize hit zones along the left / right / bottom edges and the two bottom corners.
/// Nothing is painted: the panel's own 1 px border is the frame; hovering a zone shows the resize
/// cursor (`fire_control_resize_cursor_system`).
fn spawn_resize_edges(root: &mut ChildSpawnerCommands<'_>) {
    let (rim, corner) = (Color::NONE, Color::NONE);
    let e = FireControlLayout::EDGE_PX;
    let c = FireControlLayout::CORNER_PX;
    let strip = |edge: ResizeEdge, node: Node, fill: Color| {
        (
            FireControlResizeGrip(edge),
            Button,
            node,
            BackgroundColor(fill),
            FocusPolicy::Block,
            ZIndex(3),
            Name::new("fire_control_resize_edge"),
        )
    };
    // Sides + bottom — drag to grow/shrink; corners for diagonal.
    root.spawn(strip(
        ResizeEdge::Left,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            bottom: Val::Px(c),
            width: Val::Px(e),
            ..default()
        },
        rim,
    ));
    root.spawn(strip(
        ResizeEdge::Right,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(0.0),
            top: Val::Px(0.0),
            bottom: Val::Px(c),
            width: Val::Px(e),
            ..default()
        },
        rim,
    ));
    root.spawn(strip(
        ResizeEdge::Bottom,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(c),
            right: Val::Px(c),
            bottom: Val::Px(0.0),
            height: Val::Px(e),
            ..default()
        },
        rim,
    ));
    root.spawn(strip(
        ResizeEdge::BottomLeft,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(c),
            height: Val::Px(c),
            ..default()
        },
        corner,
    ));
    root.spawn(strip(
        ResizeEdge::BottomRight,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(c),
            height: Val::Px(c),
            ..default()
        },
        corner,
    ));
}

/// Keep layout.offset in sync with the live drag component (rebuild must not wipe it).
fn persist_fire_control_drag_system(
    mut layout: ResMut<FireControlLayout>,
    q: Query<&HudPanelDrag, (With<FireControlRoot>, Changed<HudPanelDrag>)>,
) {
    for drag in &q {
        if layout.offset != drag.offset {
            layout.offset = drag.offset;
        }
    }
}

/// Apply bottom-right anchor + player offset every frame (same contract as other panels).
fn place_fire_control_panel_system(
    mut layout: ResMut<FireControlLayout>,
    tray: Option<Res<crate::gui::hud::ContextTrayState>>,
    mut q: Query<(&mut Node, &HudPanelDrag), With<FireControlRoot>>,
    mut reg: Query<&mut Node, (With<FireControlRegistry>, Without<FireControlRoot>)>,
) {
    let Ok((mut node, drag)) = q.single_mut() else {
        return;
    };
    let tray_h = tray
        .as_deref()
        .map(crate::gui::hud::simulation_pointer_gate::context_tray_chrome_height)
        .unwrap_or(crate::gui::hud::CONTEXT_TRAY_TAB_H_PX);
    let right = 12.0 - drag.offset.x;
    let bottom = tray_h + 10.0 - drag.offset.y;
    let size = FireControlLayout::clamp_size(layout.size);
    if layout.size != size {
        layout.size = size;
    }
    if node.right != Val::Px(right) {
        node.right = Val::Px(right);
    }
    if node.bottom != Val::Px(bottom) {
        node.bottom = Val::Px(bottom);
    }
    if node.width != Val::Px(size.x) {
        node.width = Val::Px(size.x);
    }
    if node.height != Val::Px(size.y) {
        node.height = Val::Px(size.y);
    }
    let reg_w = layout.registry_w();
    for mut n in &mut reg {
        if n.width != Val::Px(reg_w) {
            n.width = Val::Px(reg_w);
            n.min_width = Val::Px(120.0);
            n.max_width = Val::Px(reg_w);
        }
    }
}

#[derive(Default)]
struct FireResizeState {
    edge: Option<ResizeEdge>,
    last: Vec2,
}

/// Resize zone under `cursor` (logical px): the smallest zone hit wins, so corners beat edges.
fn grip_under_cursor<'a>(
    grips: impl Iterator<Item = (&'a FireControlResizeGrip, &'a ComputedNode, &'a UiGlobalTransform, &'a InheritedVisibility)>,
    cursor: Vec2,
    scale: f32,
) -> Option<ResizeEdge> {
    let mut best: Option<(f32, ResizeEdge)> = None;
    for (grip, node, xf, vis) in grips {
        if !vis.get() || node.is_empty() {
            continue;
        }
        let size = node.size() / scale;
        let centre = xf.translation / scale;
        if Rect::from_center_size(centre, size).contains(cursor) && best.is_none_or(|(a, _)| size.x * size.y < a) {
            best = Some((size.x * size.y, grip.0));
        }
    }
    best.map(|b| b.1)
}

/// Resize cursor over the invisible edge / corner zones (and while dragging one).
fn fire_control_resize_cursor_system(
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    grips: Query<(&FireControlResizeGrip, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    state: Res<FireResizeCursor>,
    mut commands: Commands,
    mut we_set: Local<bool>,
) {
    use bevy::window::{CursorIcon, SystemCursorIcon};
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let scale = window.scale_factor().max(1e-3);
    let edge = state.0.or_else(|| window.cursor_position().and_then(|c| grip_under_cursor(grips.iter(), c, scale)));
    let icon = edge.map(|e| match e {
        ResizeEdge::Left | ResizeEdge::Right => SystemCursorIcon::EwResize,
        ResizeEdge::Bottom => SystemCursorIcon::NsResize,
        ResizeEdge::BottomRight => SystemCursorIcon::NwseResize,
        ResizeEdge::BottomLeft => SystemCursorIcon::NeswResize,
    });
    match icon {
        Some(icon) => {
            commands.entity(entity).insert(CursorIcon::System(icon));
            *we_set = true;
        }
        None if *we_set => {
            commands.entity(entity).insert(CursorIcon::System(SystemCursorIcon::Default));
            *we_set = false;
        }
        None => {}
    }
}

/// Edge being dragged right now (written by the resize system, read by the cursor system).
#[derive(Resource, Default)]
struct FireResizeCursor(Option<ResizeEdge>);

/// Drag left / right / bottom edges (and BL/BR corners) to resize — geometry only.
fn resize_fire_control_panel_system(
    window: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut layout: ResMut<FireControlLayout>,
    grips: Query<(
        &FireControlResizeGrip,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    mut drag_q: Query<&mut HudPanelDrag, With<FireControlRoot>>,
    mut state: Local<FireResizeState>,
    mut cursor_edge: ResMut<FireResizeCursor>,
) {
    if cursor_edge.0 != state.edge {
        cursor_edge.0 = state.edge;
    }
    let Ok(window) = window.single() else {
        return;
    };
    if !buttons.pressed(MouseButton::Left) {
        state.edge = None;
        cursor_edge.0 = None;
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let scale = window.scale_factor().max(1e-3);
    if buttons.just_pressed(MouseButton::Left) {
        state.edge = grip_under_cursor(grips.iter(), cursor, scale);
        cursor_edge.0 = state.edge;
        state.last = cursor;
    }
    let Some(edge) = state.edge else {
        return;
    };
    let delta = cursor - state.last;
    state.last = cursor;
    if delta.length_squared() == 0.0 {
        return;
    }
    let old = layout.size;
    let mut next = old;
    match edge {
        ResizeEdge::Left | ResizeEdge::BottomLeft => next.x -= delta.x,
        ResizeEdge::Right | ResizeEdge::BottomRight => next.x += delta.x,
        ResizeEdge::Bottom => {}
    }
    match edge {
        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => next.y += delta.y,
        _ => {}
    }
    next = FireControlLayout::clamp_size(next);
    let dx = next.x - old.x;
    let dy = next.y - old.y;
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    layout.size = next;
    // Right/bottom edges move with the cursor: keep the opposite edge planted via offset.
    match edge {
        ResizeEdge::Right | ResizeEdge::BottomRight => layout.offset.x += dx,
        _ => {}
    }
    match edge {
        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight => {
            layout.offset.y += dy;
        }
        _ => {}
    }
    if let Ok(mut drag) = drag_q.single_mut() {
        drag.offset = layout.offset;
    }
}

fn build_top_bar(
    root: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    ui: &FireControlUiState,
    snap: &FireControlSnapshot,
    title_pt: f32,
) {
    let c = &snap.counts;
    let title = format!(
        "FIRE CONTROL · {} ACT / {} QUE",
        c.active, c.queued
    );
    let grab_h = PANEL_GRAB_BAR_PX;
    root.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(grab_h),
            min_height: Val::Px(grab_h),
            max_height: Val::Px(grab_h),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            align_items: AlignItems::Center,
            column_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
            padding: UiRect::axes(
                Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
            ),
            border: UiRect::bottom(Val::Px(crate::gui::style::UiSpacing::ACCENT_UNDERLINE)),
            border_radius: BorderRadius::ZERO,
            flex_shrink: 0.0,
            // Fixed bar height — wrap used to steal body space and shove sheet out of frame.
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(look.bevy_header_bar()),
        BorderColor {
            bottom: look.bevy_accent_terminal(),
            ..BorderColor::all(Color::NONE)
        },
        crate::gui::style::FloatingWindowTitleBar,
        Name::new("fire_control_grab"),
    ))
    .with_children(|bar| {
        label_pt(bar, font, &title, look.bevy_primary_text(), title_pt);
        bar.spawn((
            Node {
                width: Val::Px(2.0),
                height: Val::Px(16.0),
                margin: UiRect::axes(Val::Px(crate::gui::style::UiSpacing::SPACE_XS), Val::Px(0.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(look.bevy_accent_terminal().with_alpha(0.7)),
        ));
        // Targeting is the primary arming control — stays on the grab bar, always in frame.
        if ui.targeting_mode {
            jewel_chip(
                bar,
                look,
                font,
                "● LIVE TARGET",
                JewelKind::Terminal,
                true,
                FireAction::ToggleTargeting,
            );
        } else {
            jewel_chip(
                bar,
                look,
                font,
                "ARM TARGETING",
                JewelKind::Warn,
                false,
                FireAction::ToggleTargeting,
            );
        }
        bar.spawn((
            Node {
                flex_grow: 1.0,
                min_width: Val::Px(4.0),
                ..default()
            },
        ));
        let mut tf = TextFont::from_font_size(10.5);
        if let Some(f) = font {
            tf = tf.with_font(f.clone());
        }
        bar.spawn((
            Text::new(format!(
                "D{} P{} Q{} A{} ||{} C{} X{}",
                c.draft, c.pending, c.queued, c.active, c.paused, c.completed, c.aborted
            )),
            tf,
            TextColor(look.bevy_text_muted()),
            TextLayout::new(Justify::Left, LineBreak::NoWrap),
            FireControlCountsLabel,
        ));
        jewel_chip(
            bar,
            look,
            font,
            "CLOSE",
            JewelKind::Idle,
            false,
            FireAction::ClosePanel,
        );
    });
}

fn build_registry(
    body: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    ui: &FireControlUiState,
    snap: &FireControlSnapshot,
    pt: f32,
    reg_w: f32,
) {
    body.spawn((
        FireControlRegistry,
        Node {
            width: Val::Px(reg_w),
            min_width: Val::Px(120.0),
            max_width: Val::Px(reg_w),
            height: Val::Percent(100.0),
            min_height: Val::Px(0.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            padding: UiRect::all(Val::Px(6.0)),
            border_radius: BorderRadius::ZERO,
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ))
    .with_children(|col| {
        label_pt(col, font, "REGISTRY", look.bevy_wire_magenta(), pt);
        // New mission row lives here (not the grab bar) so chips stay in frame when resized.
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(3.0),
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(3.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|new_row| {
            label_pt(new_row, font, "NEW", look.bevy_text_muted(), pt);
            jewel_chip(
                new_row,
                look,
                font,
                "+ARTY",
                JewelKind::SubMagenta,
                false,
                FireAction::NewPackage(FireDomain::Artillery),
            );
            jewel_chip(
                new_row,
                look,
                font,
                "+MSLE",
                JewelKind::SubMagenta,
                false,
                FireAction::NewPackage(FireDomain::Missile),
            );
            jewel_chip(
                new_row,
                look,
                font,
                "+DRNE",
                JewelKind::SubMagenta,
                false,
                FireAction::NewPackage(FireDomain::Drone),
            );
            jewel_chip(
                new_row,
                look,
                font,
                "+AIR",
                JewelKind::SubMagenta,
                false,
                FireAction::NewPackage(FireDomain::Air),
            );
        });
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(2.0),
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|pills| {
            let filt = ui.domain_filter;
            jewel_chip(
                pills,
                look,
                font,
                "ALL",
                JewelKind::Wire,
                filt.is_none(),
                FireAction::FilterDomain(None),
            );
            jewel_chip(
                pills,
                look,
                font,
                "ARTY",
                JewelKind::SubMagenta,
                filt == Some(FireDomain::Artillery),
                FireAction::FilterDomain(Some(FireDomain::Artillery)),
            );
            jewel_chip(
                pills,
                look,
                font,
                "MSLE",
                JewelKind::SubMagenta,
                filt == Some(FireDomain::Missile),
                FireAction::FilterDomain(Some(FireDomain::Missile)),
            );
            jewel_chip(
                pills,
                look,
                font,
                "DRNE",
                JewelKind::SubMagenta,
                filt == Some(FireDomain::Drone),
                FireAction::FilterDomain(Some(FireDomain::Drone)),
            );
            jewel_chip(
                pills,
                look,
                font,
                "AIR",
                JewelKind::SubMagenta,
                filt == Some(FireDomain::Air),
                FireAction::FilterDomain(Some(FireDomain::Air)),
            );
        });
        col.spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(1.0),
                margin: UiRect::vertical(Val::Px(2.0)),
                ..default()
            },
            BackgroundColor(look.bevy_wire_magenta().with_alpha(0.55)),
        ));
        for p in &snap.packages {
            // One-shots drop out of the list as soon as they finish (GC deletes next tick).
            if matches!(
                p.status,
                PackageStatus::Completed | PackageStatus::Aborted
            ) && !p.targets.iter().any(|t| t.continuous)
            {
                continue;
            }
            if let Some(f) = ui.domain_filter {
                if p.domain_type != f {
                    continue;
                }
            }
            let selected = snap.selected_id.as_deref() == Some(p.package_id.as_str());
            let done = p
                .targets
                .iter()
                .filter(|t| matches!(t.row_status, RowStatus::Done))
                .count();
            let (glyph, kind, flash) = status_jewel(p);
            let title = format!(
                "{}  {}/{}",
                short_pkg_name(&p.name, &p.package_id),
                done,
                p.targets.len()
            );
            let action = FireAction::Select(p.package_id.clone());
            let row_id = p.package_id.clone();
            package_row(
                col, look, font, &title, glyph, kind, flash, selected, action, row_id,
            );
        }
    });
}

fn sync_fire_control_live_labels(
    snap: Res<FireControlSnapshotRes>,
    mut counts: Query<&mut Text, With<FireControlCountsLabel>>,
    mut rows: Query<(&FirePackageRowLabel, &mut Text), Without<FireControlCountsLabel>>,
) {
    let c = &snap.0.counts;
    let counts_line = format!(
        "D{} P{} Q{} A{} ||{} C{} X{}",
        c.draft, c.pending, c.queued, c.active, c.paused, c.completed, c.aborted
    );
    for mut t in &mut counts {
        crate::gui::style::widgets::set_text_if_changed(&mut t, counts_line.clone());
    }
    for (row, mut t) in &mut rows {
        let Some(p) = snap.0.packages.iter().find(|p| p.package_id == row.0) else {
            continue;
        };
        let done = p
            .targets
            .iter()
            .filter(|t| matches!(t.row_status, RowStatus::Done))
            .count();
        let title = format!(
            "{}  {}/{}",
            short_pkg_name(&p.name, &p.package_id),
            done,
            p.targets.len()
        );
        crate::gui::style::widgets::set_text_if_changed(&mut t, title);
    }
}

fn short_pkg_name(name: &str, id: &str) -> String {
    let n = name.trim();
    if n.len() <= 12 {
        n.to_string()
    } else {
        id.chars().take(8).collect()
    }
}

fn status_jewel(
    p: &crate::combat::fire_mission::StrikePackage,
) -> (&'static str, JewelKind, bool) {
    use crate::combat::fire_mission::PackageStatus;
    if p.weather_hold && !p.weather_override {
        return ("▲WX!", JewelKind::Warn, true);
    }
    match p.status {
        PackageStatus::Active => ("●ACT", JewelKind::Terminal, false),
        PackageStatus::Queued => ("◆QUE", JewelKind::SubPhosphor, false),
        PackageStatus::Pending | PackageStatus::Draft => ("○PND", JewelKind::Warn, false),
        PackageStatus::Paused => ("○PND", JewelKind::Warn, false),
        PackageStatus::Completed => ("■C", JewelKind::Idle, false),
        PackageStatus::Aborted => ("×X", JewelKind::Hot, false),
    }
}

fn build_editor(
    body: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    ui: &FireControlUiState,
    snap: &FireControlSnapshot,
    pt: f32,
) {
    let Some(pid) = snap.selected_id.clone() else {
        body.spawn(Node {
            flex_grow: 1.0,
            flex_shrink: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(0.0),
            min_height: Val::Px(0.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(8.0),
            padding: UiRect::all(Val::Px(12.0)),
            overflow: Overflow::clip(),
            ..default()
        })
        .with_children(|ed| {
            label_pt(
                ed,
                font,
                "NEW mission → pick domain in REGISTRY",
                look.bevy_primary_text(),
                pt,
            );
            label_pt(
                ed,
                font,
                "Then ARM TARGETING and click the map",
                look.bevy_text_muted(),
                pt,
            );
        });
        return;
    };
    let Some(pkg) = snap.packages.iter().find(|p| p.package_id == pid) else {
        return;
    };

    body.spawn(Node {
        flex_grow: 1.0,
        flex_shrink: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(0.0),
        min_height: Val::Px(0.0),
        height: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(6.0)),
        row_gap: Val::Px(4.0),
        overflow: Overflow::clip(),
        ..default()
    })
    .with_children(|ed| {
        // Operator cue strip — makes create → targeting → pin a single readable path.
        let cue = if pkg.dry_wait.is_some() {
            "Waiting for a dry firing position"
        } else if ui.targeting_mode {
            if pkg.targets.is_empty() {
                "● LIVE · click map to pin · Shift-drag for area"
            } else {
                "● LIVE · click adds pin · then STAGE / EXECUTE"
            }
        } else if pkg.targets.is_empty() {
            "Next: ARM TARGETING → click map to aim"
        } else {
            "Armed pins on map · STAGE when ready"
        };
        ed.spawn((
            Node {
                width: Val::Percent(100.0),
                flex_shrink: 0.0,
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(if ui.targeting_mode {
                look.bevy_accent_terminal().with_alpha(0.18)
            } else {
                look.bevy_header_bar()
            }),
            BorderColor::all(if ui.targeting_mode {
                look.bevy_accent_terminal()
            } else {
                look.bevy_border_subtle()
            }),
        ))
        .with_children(|cue_row| {
            label_pt(
                cue_row,
                font,
                cue,
                if ui.targeting_mode {
                    look.bevy_accent_terminal()
                } else {
                    look.bevy_text_muted()
                },
                pt,
            );
        });
        ed.spawn(Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(28.0),
            max_height: Val::Px(52.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            overflow: Overflow::scroll_x(),
            ..default()
        })
        .with_children(|hdr| {
            label_pt(
                hdr,
                font,
                &format!("{} · {}", pkg.name, pkg.domain_type.label()),
                look.bevy_primary_text(),
                pt,
            );
            jewel_chip(
                hdr,
                look,
                font,
                "FOCUS",
                JewelKind::SubPhosphor,
                matches!(pkg.distribution_mode, DistributionMode::Focus),
                FireAction::SetDistribution(pid.clone(), DistributionMode::Focus),
            );
            jewel_chip(
                hdr,
                look,
                font,
                "DISTRIBUTE",
                JewelKind::SubPhosphor,
                matches!(pkg.distribution_mode, DistributionMode::Distribute),
                FireAction::SetDistribution(pid.clone(), DistributionMode::Distribute),
            );
            match pkg.status {
                PackageStatus::Draft => {
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "STAGE",
                        JewelKind::Warn,
                        false,
                        FireAction::Stage(pid.clone()),
                    );
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "EXECUTE",
                        JewelKind::Terminal,
                        false,
                        FireAction::Execute(pid.clone()),
                    );
                }
                PackageStatus::Pending | PackageStatus::Queued => {
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "EXECUTE",
                        JewelKind::Terminal,
                        true,
                        FireAction::Execute(pid.clone()),
                    );
                }
                PackageStatus::Active => {
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "PAUSE",
                        JewelKind::Idle,
                        false,
                        FireAction::Pause(pid.clone()),
                    );
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "ABORT",
                        JewelKind::Hot,
                        false,
                        FireAction::Abort(pid.clone()),
                    );
                }
                PackageStatus::Paused => {
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "RESUME",
                        JewelKind::Terminal,
                        false,
                        FireAction::Resume(pid.clone()),
                    );
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "ABORT",
                        JewelKind::Hot,
                        false,
                        FireAction::Abort(pid.clone()),
                    );
                }
                PackageStatus::Completed | PackageStatus::Aborted => {
                    jewel_chip(
                        hdr,
                        look,
                        font,
                        "CLONE",
                        JewelKind::SubMagenta,
                        false,
                        FireAction::ClonePkg(pid.clone()),
                    );
                }
            }
            if pkg.weather_hold {
                let wx_txt = if pkg.weather_override {
                    format!("WX OVERRIDE ({:.0}%)", pkg.weather_severity * 100.0)
                } else {
                    format!("WEATHER HOLD ({:.0}%)", pkg.weather_severity * 100.0)
                };
                label(hdr, font, &wx_txt, look.bevy_wx_hold());
                let cost = crate::combat::fire_mission::WeatherConsequence::from_severity(
                    pkg.domain_type,
                    pkg.weather_severity,
                );
                label(
                    hdr,
                    font,
                    &format!(
                        "cost CEP×{:.2} abort {:.0}% attn {:.0}%",
                        cost.cep_mul,
                        cost.abort_risk * 100.0,
                        cost.drone_attention * 100.0
                    ),
                    look.bevy_text_muted(),
                );
                if pkg.weather_override {
                    chip(
                        hdr,
                        look,
                        font,
                        "Clear override",
                        FireAction::ConfirmWxOverride {
                            package_id: pid.clone(),
                            enabled: false,
                        },
                    );
                } else {
                    chip(
                        hdr,
                        look,
                        font,
                        "Override wx",
                        FireAction::RequestWxOverride {
                            package_id: pid.clone(),
                            enabled: true,
                        },
                    );
                }
            }
        });

        if ui.wx_override_pending.as_ref().is_some_and(|(id, _)| id.as_str() == pid) {
            let cost = crate::combat::fire_mission::WeatherConsequence::from_severity(
                pkg.domain_type,
                pkg.weather_severity,
            );
            ed.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::NoWrap,
                    column_gap: Val::Px(8.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::ZERO,
                    flex_shrink: 0.0,
                    overflow: Overflow::scroll_x(),
                    ..default()
                },
                BackgroundColor(look.bevy_accent_hot().with_alpha(0.18)),
                BorderColor::all(look.bevy_accent_hot()),
            ))
            .with_children(|bar| {
                label_pt(
                    bar,
                    font,
                    &format!(
                        "OVERRIDE WX? CEP×{:.2} abort {:.0}%",
                        cost.cep_mul,
                        cost.abort_risk * 100.0
                    ),
                    look.bevy_primary_text(),
                    pt,
                );
                let confirm_enabled = ui
                    .wx_override_pending
                    .as_ref()
                    .map(|(_, e)| *e)
                    .unwrap_or(true);
                chip(
                    bar,
                    look,
                    font,
                    "CONFIRM",
                    FireAction::ConfirmWxOverride {
                        package_id: pid.clone(),
                        enabled: confirm_enabled,
                    },
                );
                chip(bar, look, font, "CANCEL", FireAction::CancelWxOverride);
            });
        }

        ed.spawn(Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(36.0),
            max_height: Val::Px(72.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            overflow: Overflow::scroll_x(),
            ..default()
        })
        .with_children(|strip| {
            for a in &snap.assets {
                let mark = if a.assigned { "[x]" } else { "[ ]" };
                let dist = a
                    .dist_to_selected_m
                    .map(|d| format!("{:.0}m", d))
                    .unwrap_or_else(|| "-".into());
                let line = format!(
                    "{} {} {} {}\nammo:{} q:{}",
                    mark, a.callsign, dist, a.ready_label, a.ammo_remaining, a.queue_len
                );
                chip(
                    strip,
                    look,
                    font,
                    &line,
                    FireAction::ToggleAsset {
                        package_id: pid.clone(),
                        asset: a.entity_bits,
                        assigned: !a.assigned,
                    },
                );
            }
            if snap.assets.is_empty() {
                label(
                    strip,
                    font,
                    "No FireCapable assets for domain",
                    look.bevy_text_muted(),
                );
            }
        });

        // Target sheet: fixed flex columns + light vertical rules (header ↔ rows stay aligned).
        ed.spawn((
            Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(48.0),
                min_width: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                width: Val::Percent(100.0),
                overflow: Overflow::scroll_y(),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(look.bevy_bg_deep().with_alpha(0.55)),
            BorderColor::all(look.bevy_border_subtle()),
        ))
        .with_children(|grid| {
            let cols = grid_columns(pkg.domain_type);
            spawn_sheet_row(grid, look, pt, true, |row| {
                for col in cols.iter() {
                    sheet_cell(
                        row,
                        look,
                        font,
                        pt,
                        col.flex,
                        col.label,
                        look.bevy_text_muted(),
                        true,
                        true,
                    );
                }
                sheet_cell(row, look, font, pt, SHEET_ACTIONS_FLEX, "", look.bevy_text_muted(), false, true);
            });
            for t in &pkg.targets {
                let lock = if t.row_status.is_locked() { "L" } else { "" };
                let (d0, d1) = domain_cells(pkg.domain_type, &t.domain_params);
                let cells = [
                    format!("#{:02}", t.priority_index),
                    match &t.target_instance {
                        Some(a) => format!(
                            "{} ({:.0},{:.0}) Aim: {} {}",
                            t.target_id, t.position[0], t.position[1], a.piece_label, a.instance_id
                        ),
                        None => format!("{} ({:.0},{:.0})", t.target_id, t.position[0], t.position[1]),
                    },
                    format!("x{}", t.volley_size),
                    if t.continuous { "CONT" } else { "ONCE" }.to_string(),
                    d0,
                    d1,
                    format!("{:?}{lock}", t.row_status),
                ];
                let pkg_id = pid.clone();
                let tid = t.target_id.clone();
                let volley = t.volley_size;
                let continuous = t.continuous;
                let locked = t.row_status.is_locked();
                let has_aim = t.target_instance.is_some();
                spawn_sheet_row(grid, look, pt, false, |row| {
                    for (col, text) in cols.iter().zip(cells.iter()) {
                        sheet_cell(
                            row,
                            look,
                            font,
                            pt,
                            col.flex,
                            text,
                            look.bevy_primary_text(),
                            true,
                            false,
                        );
                    }
                    // Same flex box as `sheet_cell` so Ord/Target/… rules line up with the header;
                    // chips live inside and must not widen this column.
                    row.spawn((
                        Node {
                            flex_grow: SHEET_ACTIONS_FLEX,
                            flex_shrink: 1.0,
                            flex_basis: Val::Px(0.0),
                            min_width: Val::Px(22.0),
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(3.0),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::FlexEnd,
                            padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        BorderColor::all(sheet_rule(look)),
                    ))
                    .with_children(|actions| {
                        if !locked {
                            if has_aim {
                                chip(
                                    actions,
                                    look,
                                    font,
                                    "Aim at area",
                                    FireAction::AimAtArea {
                                        package_id: pkg_id.clone(),
                                        target_id: tid.clone(),
                                    },
                                );
                            }
                            chip(
                                actions,
                                look,
                                font,
                                "x-",
                                FireAction::SetVolley {
                                    package_id: pkg_id.clone(),
                                    target_id: tid.clone(),
                                    volley: volley.saturating_sub(1).max(1),
                                },
                            );
                            chip(
                                actions,
                                look,
                                font,
                                "x+",
                                FireAction::SetVolley {
                                    package_id: pkg_id.clone(),
                                    target_id: tid.clone(),
                                    volley: volley.saturating_add(1).min(32),
                                },
                            );
                            chip(
                                actions,
                                look,
                                font,
                                if continuous { "ONCE" } else { "CONT" },
                                FireAction::SetContinuous {
                                    package_id: pkg_id.clone(),
                                    target_id: tid.clone(),
                                    continuous: !continuous,
                                },
                            );
                            chip(
                                actions,
                                look,
                                font,
                                "X",
                                FireAction::DeleteTarget(pkg_id, tid),
                            );
                        }
                    });
                });
            }
        });
    });
}

/// One sheet column: header label + flex weight (shared by header and data rows).
struct SheetCol {
    label: &'static str,
    flex: f32,
}

/// Trailing actions column — must match header `sheet_cell` flex so rules stay vertical.
const SHEET_ACTIONS_FLEX: f32 = 1.8;

fn grid_columns(d: FireDomain) -> &'static [SheetCol] {
    match d {
        FireDomain::Artillery => &[
            SheetCol { label: "Ord", flex: 0.55 },
            SheetCol { label: "Target", flex: 2.4 },
            SheetCol { label: "Rnd", flex: 0.65 },
            SheetCol { label: "Mode", flex: 0.75 },
            SheetCol { label: "Shell", flex: 1.3 },
            SheetCol { label: "R", flex: 0.65 },
            SheetCol { label: "Status", flex: 1.15 },
        ],
        FireDomain::Missile => &[
            SheetCol { label: "Ord", flex: 0.55 },
            SheetCol { label: "Target", flex: 2.4 },
            SheetCol { label: "Salvo", flex: 0.7 },
            SheetCol { label: "Mode", flex: 0.75 },
            SheetCol { label: "Arc", flex: 1.2 },
            SheetCol { label: "TOT", flex: 0.75 },
            SheetCol { label: "Status", flex: 1.15 },
        ],
        FireDomain::Drone => &[
            SheetCol { label: "Ord", flex: 0.55 },
            SheetCol { label: "Zone", flex: 2.4 },
            SheetCol { label: "UAV", flex: 0.65 },
            SheetCol { label: "Mode", flex: 0.75 },
            SheetCol { label: "Filter", flex: 1.2 },
            SheetCol { label: "Alt", flex: 0.8 },
            SheetCol { label: "Status", flex: 1.15 },
        ],
        FireDomain::Air => &[
            SheetCol { label: "Ord", flex: 0.55 },
            SheetCol { label: "WP/IP", flex: 2.4 },
            SheetCol { label: "Size", flex: 0.65 },
            SheetCol { label: "Mode", flex: 0.75 },
            SheetCol { label: "Role", flex: 1.2 },
            SheetCol { label: "TOT", flex: 0.75 },
            SheetCol { label: "Status", flex: 1.15 },
        ],
    }
}

fn domain_cells(d: FireDomain, p: &DomainParams) -> (String, String) {
    match (d, p) {
        (
            FireDomain::Artillery,
            DomainParams::Artillery {
                shell,
                mrsi,
                radius_m,
                ..
            },
        ) => (format!("{shell}/{mrsi}"), format!("{radius_m:.0}")),
        (
            FireDomain::Missile,
            DomainParams::Missile {
                trajectory,
                tot_offset_sec,
                ..
            },
        ) => (trajectory.clone(), format!("{tot_offset_sec:.0}s")),
        (
            FireDomain::Drone,
            DomainParams::Drone {
                filter,
                one_way,
                altitude,
                ..
            },
        ) => (
            format!("{filter}{}", if *one_way { " OW" } else { "" }),
            altitude.clone(),
        ),
        (
            FireDomain::Air,
            DomainParams::Air {
                role,
                tot_clock_sec,
                flight_size,
            },
        ) => (format!("{role} n{flight_size}"), format!("{tot_clock_sec:.0}s")),
        _ => ("-".into(), "-".into()),
    }
}

fn sheet_rule(look: &UiPalette) -> Color {
    look.bevy_primary_text().with_alpha(0.18)
}

fn spawn_sheet_row(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    pt: f32,
    header: bool,
    build: impl FnOnce(&mut ChildSpawnerCommands<'_>),
) {
    let fill = if header {
        look.bevy_header_bar().with_alpha(0.92)
    } else {
        Color::NONE
    };
    parent
        .spawn((
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Stretch,
                min_height: Val::Px(pt + 12.0),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(sheet_rule(look)),
        ))
        .with_children(build);
}

fn sheet_cell(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    pt: f32,
    flex: f32,
    text: &str,
    color: Color,
    rule_right: bool,
    header: bool,
) {
    let border = if rule_right {
        UiRect::right(Val::Px(1.0))
    } else {
        UiRect::DEFAULT
    };
    parent
        .spawn((
            Node {
                flex_grow: flex,
                flex_shrink: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(22.0),
                padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                border,
                ..default()
            },
            BorderColor::all(sheet_rule(look)),
        ))
        .with_children(|cell| {
            let mut tf = TextFont::from_font_size(if header { (pt - 1.0).max(8.0) } else { pt });
            if let Some(f) = font {
                tf = tf.with_font(f.clone());
            }
            cell.spawn((
                Text::new(text),
                tf,
                TextColor(color),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
            ));
        });
}

fn label(parent: &mut ChildSpawnerCommands<'_>, font: Option<&Handle<Font>>, text: &str, color: Color) {
    label_pt(parent, font, text, color, FireControlLayout::BODY_PT);
}

fn label_pt(
    parent: &mut ChildSpawnerCommands<'_>,
    font: Option<&Handle<Font>>,
    text: &str,
    color: Color,
    pt: f32,
) {
    let mut tf = TextFont::from_font_size(pt);
    if let Some(f) = font {
        tf = tf.with_font(f.clone());
    }
    parent.spawn((
        Text::new(text),
        tf,
        TextColor(color),
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
    ));
}

fn jewel_chip(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    text: &str,
    kind: JewelKind,
    lit: bool,
    action: FireAction,
) {
    let _ = spawn_jewel_button(parent, look, font, text, kind, lit, action);
}

fn package_row(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    title: &str,
    glyph: &str,
    kind: JewelKind,
    flash: bool,
    selected: bool,
    action: FireAction,
    package_id: String,
) {
    let mut lamp = JewelLamp::new(if selected { JewelKind::Wire } else { JewelKind::Idle }, selected);
    if flash && !selected {
        lamp = JewelLamp::new(kind, true).flashing();
    }
    let fill = if selected {
        look.bevy_wire_magenta().with_alpha(0.22)
    } else {
        look.bevy_jewel_unlit()
    };
    let rim = if selected {
        look.bevy_wire_magenta()
    } else {
        look.bevy_jewel_unlit_rim()
    };
    parent
        .spawn((
            Button,
            action,
            lamp,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::ZERO,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(rim),
        ))
        .with_children(|row| {
            let mut tf = TextFont::from_font_size(11.0);
            if let Some(f) = font {
                tf = tf.with_font(f.clone());
            }
            row.spawn((
                Text::new(title),
                tf.clone(),
                TextColor(look.bevy_primary_text()),
                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                FirePackageRowLabel(package_id),
            ));
            let mut status = JewelLamp::new(kind, true);
            if flash {
                status = status.flashing();
            }
            row.spawn((
                status,
                Node {
                    padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::ZERO,
                    ..default()
                },
                BackgroundColor(look.bevy_jewel_unlit()),
                BorderColor::all(look.bevy_jewel_unlit_rim()),
            ))
            .with_children(|s| {
                s.spawn((
                    Text::new(glyph),
                    tf,
                    TextColor(look.bevy_text_muted()),
                    JewelLabel,
                ));
            });
        });
}

fn chip(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    text: &str,
    action: FireAction,
) {
    jewel_chip(parent, look, font, text, JewelKind::Idle, false, action);
}
