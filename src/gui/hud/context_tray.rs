//! Bottom context tray: underlined tab row + header-right Objectives / View / collapse (UI-3).
//! Peek and expand informational tabs; Logistics opens its docked work area.

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::ui_widgets::{Activate, Button};
use crate::gui::logistics_orders_panel::LogisticsOrdersPanelState;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::UiPalette;
use crate::gui::style::UiSpacing;
use super::live_data::HudInfoLiveData;
use super::panel_state::HudPanelState;

pub struct ContextTrayPlugin;

impl Plugin for ContextTrayPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(super::event_log_panel::EventLogPanelPlugin);
        app.init_resource::<ContextTrayState>().add_systems(
            Update,
            (
                objectives_tray_button_click_system,
                sync_obj_jewel_lit,
                context_tray_tab_click_system,
                sync_context_tray_visibility_system.after(crate::construction::dam_works::DamPlanSet),
                sync_engineering_tray_overview_system,
                sync_context_tray_tab_chrome_system,
                sync_logistics_tab_label_system,
                context_tray_toggle_click_system,
                sync_context_tray_toggle_label,
            )
                .run_if(in_simulation_or_editor),
        );
    }
}

fn sync_engineering_tray_overview_system(
    tray: Res<ContextTrayState>,
    frame: Option<Res<crate::research::EngineeringFrame>>,
    mut body_q: Query<&mut Text, With<ContextTrayBodyLine>>,
) {
    if tray.active_tab != ContextTrayTab::Engineering {
        return;
    }
    let body = match frame.as_deref() {
        Some(f) => super::engineering_console::format_engineering_tray_overview(f),
        None => "Engineering overview\n(waiting for snapshot)".into(),
    };
    for mut text in &mut body_q {
        crate::gui::style::widgets::set_text_if_changed(&mut text, body.clone());
    }
}

/// Collapsed tab strip — [`UiSpacing::BAR_TRAY_TAB`] (UI-1).
pub const CONTEXT_TRAY_TAB_H_PX: f32 = UiSpacing::BAR_TRAY_TAB;

/// Expanded body — [`UiSpacing::BAR_TRAY_BODY`].
pub const CONTEXT_TRAY_BODY_H_PX: f32 = UiSpacing::BAR_TRAY_BODY;

/// Peek body (Build armed / first click) — [`UiSpacing::BAR_TRAY_PEEK`].
pub const CONTEXT_TRAY_PEEK_BODY_H_PX: f32 = UiSpacing::BAR_TRAY_PEEK;

/// Selected tab accent underline / wire bar — [`UiSpacing::ACCENT_UNDERLINE`].
pub const CONTEXT_TRAY_TAB_WIRE_BAR_PX: f32 = UiSpacing::ACCENT_UNDERLINE;

/// Bottom context tray authority (mock § P2).
#[derive(Resource, Clone, Debug)]
pub struct ContextTrayState {
    pub panel_state: HudPanelState,
    pub active_tab: ContextTrayTab,
}

impl Default for ContextTrayState {
    fn default() -> Self {
        Self {
            panel_state: HudPanelState::Collapsed,
            active_tab: ContextTrayTab::Alerts,
        }
    }
}

impl ContextTrayState {
    /// Collapsed → Peek → Expanded → Collapsed (pinned stays pinned).
    pub fn cycle_tray_affordance(&mut self) {
        if self.panel_state.is_pinned() {
            return;
        }
        self.panel_state = match self.panel_state {
            HudPanelState::Collapsed => HudPanelState::Peek,
            HudPanelState::Peek => HudPanelState::Expanded,
            HudPanelState::Expanded => HudPanelState::Collapsed,
            HudPanelState::Pinned => HudPanelState::Pinned,
        };
    }

    /// Tab press: first click peeks, second expands; switching tabs keeps engagement level.
    pub fn on_tab_pressed(&mut self, tab: ContextTrayTab) {
        if self.active_tab == tab {
            self.panel_state = match self.panel_state {
                HudPanelState::Collapsed => HudPanelState::Peek,
                HudPanelState::Peek => HudPanelState::Expanded,
                HudPanelState::Expanded | HudPanelState::Pinned => self.panel_state,
            };
        } else {
            self.active_tab = tab;
            if self.panel_state == HudPanelState::Collapsed {
                self.panel_state = HudPanelState::Peek;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContextTrayTab {
    #[default]
    Alerts,
    Events,
    Intel,
    Logistics,
    Build,
    /// PLAN-ENGINEERING-QUALITY-FLOWS EQ-5 — overview; pop out opens the Engineering window.
    Engineering,
    /// AD-11 — tracks / sites / altitude band / leak summary.
    Air,
}

impl ContextTrayTab {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Alerts => "Alerts",
            Self::Events => "Events",
            Self::Intel => "Intelligence",
            Self::Logistics => "Logistics",
            Self::Build => crate::gui::hud::sim_hud_copy::TRAY_BUILD_TAB,
            Self::Engineering => "Engineering",
            Self::Air => "Air",
        }
    }
}

/// **EVENT-LOG-UI-001** — Events tab + tray/ops format hooks wired in sim chrome.
#[must_use]
pub fn event_log_ui_chrome_wired() -> bool {
    ContextTrayTab::Events.label() == "Events"
        && crate::sim::effects::PLAYER_EVENT_TRAY_BODY_MAX_ROWS >= 4
}

/// Bottom-tray button that expands the objectives / narrative stack.
#[derive(Component)]
pub struct ObjectivesTrayButton;

#[derive(Component)]
pub struct ContextTrayBodyLine;

#[derive(Component)]
pub struct ContextTrayRoot;

#[derive(Component)]
pub struct ContextTrayTabButton(pub ContextTrayTab);

#[derive(Component)]
pub struct ContextTrayTabLabel;

#[derive(Component)]
pub struct ContextTrayBodyRoot;

pub(crate) fn open_alerts_tray(tray: &mut ContextTrayState) {
    tray.panel_state = HudPanelState::Expanded;
    tray.active_tab = ContextTrayTab::Alerts;
}

fn sync_obj_jewel_lit(
    left: Res<crate::gui::CommandLeftStackState>,
    mut lamps: Query<&mut crate::gui::style::JewelLamp, With<ObjectivesTrayButton>>,
) {
    let open = !left.collapsed;
    for mut lamp in &mut lamps {
        if lamp.lit != open {
            lamp.lit = open;
        }
    }
}

fn objectives_tray_button_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<ObjectivesTrayButton>)>,
    mut left_stack: ResMut<crate::gui::CommandLeftStackState>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            left_stack.collapsed = !left_stack.collapsed;
        }
    }
}

fn context_tray_tab_click_system(
    q: Query<(&DeprecatedInteraction, &ContextTrayTabButton), Changed<DeprecatedInteraction>>,
    mut tray: ResMut<ContextTrayState>,
    mut player_log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    mut eng_window: Option<ResMut<crate::research::EngineeringWindowRequest>>,
    mut logistics: Option<ResMut<LogisticsOrdersPanelState>>,
) {
    for (interaction, tab) in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            let already = tray.active_tab == tab.0
                && matches!(
                    tray.panel_state,
                    HudPanelState::Expanded | HudPanelState::Pinned | HudPanelState::Peek
                );
            if tab.0 == ContextTrayTab::Logistics {
                continue;
            }
            if let Some(logistics) = logistics.as_mut() {
                logistics.close();
            }
            tray.on_tab_pressed(tab.0);
            if tab.0 == ContextTrayTab::Events {
                if let Some(log) = player_log.as_mut() {
                    crate::sim::effects::clear_player_event_crit_unread(log.as_mut());
                }
            }
            // EQ-5: re-press Eng while open → pop out full Engineering window.
            if tab.0 == ContextTrayTab::Engineering && already {
                if let Some(req) = eng_window.as_mut() {
                    req.open = true;
                }
            }
        }
    }
}

/// The Logistics tab uses the widget's activation event, shared by pointer and keyboard.
pub(crate) fn activate_logistics_tray_tab(
    event: On<Activate>,
    tabs: Query<&ContextTrayTabButton>,
    state: Res<State<crate::engine::BaseState>>,
    mut logistics: ResMut<LogisticsOrdersPanelState>,
    mut tray: ResMut<ContextTrayState>,
    mut focus: Option<ResMut<InputFocus>>,
) {
    if !in_simulation_or_editor(state)
        || !tabs.get(event.entity).is_ok_and(|tab| tab.0 == ContextTrayTab::Logistics)
    {
        return;
    }
    logistics.toggle(None);
    tray.panel_state.collapse_unpinned();
    if let Some(focus) = focus.as_mut() {
        focus.set(event.entity, FocusCause::Navigated);
    }
}

fn sync_context_tray_visibility_system(
    tray: Res<ContextTrayState>,
    live: Option<Res<HudInfoLiveData>>,
    stage7_hud: Option<Res<crate::strategic::Stage7BehavioralHud>>,
    tool: Option<Res<crate::construction::ActiveBuildTool>>,
    ghost: Option<Res<crate::construction::BuildGhostState>>,
    preview: Option<Res<crate::construction::BuildPlacementPreview>>,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    staging_mode: Option<Res<crate::construction::StagedPlacementMode>>,
    staging_book: Option<Res<crate::construction::StagedPlacementBook>>,
    path_feedback: Option<Res<crate::construction::ConstructionPathFeedback>>,
    bindings: Option<Res<crate::gui::InputBindings>>,
    growth_queue: Option<Res<crate::strategic::settlement::GrowthProposalQueue>>,
    mut q: ParamSet<(
        Query<(&mut Node, &mut Visibility), With<ContextTrayRoot>>,
        Query<(&mut Node, &mut Visibility), With<ContextTrayBodyRoot>>,
    )>,
    mut body_q: Query<&mut Text, With<ContextTrayBodyLine>>,
) {
    // Tab strip always stays up in play — Collapsed only hides the body, not the whole bar.
    let show_body = matches!(
        tray.panel_state,
        HudPanelState::Peek | HudPanelState::Expanded | HudPanelState::Pinned
    );
    let body_h = if tray.panel_state == HudPanelState::Peek {
        CONTEXT_TRAY_PEEK_BODY_H_PX
    } else {
        CONTEXT_TRAY_BODY_H_PX
    };
    let h = CONTEXT_TRAY_TAB_H_PX + if show_body { body_h } else { 0.0 };

    if let Ok((mut node, mut vis)) = q.p0().single_mut() {
        *vis = Visibility::Visible;
        node.height = Val::Auto;
        node.min_height = Val::Px(h);
        node.max_height = Val::Auto;
        // Keep the tray pinned to the bottom edge while height changes (open/close).
        node.bottom = Val::Px(0.0);
        node.left = Val::Px(crate::gui::in_game_hud::CONTEXT_TRAY_LEFT_INSET_PX);
        node.right = Val::Px(0.0);
        node.position_type = PositionType::Absolute;
        node.flex_direction = FlexDirection::Column;
        node.align_items = AlignItems::Stretch;
        node.overflow = Overflow::visible();
    }

    for (mut node, mut v) in q.p1().iter_mut() {
        // Display::None when collapsed so the body does not reserve flex space under the tabs.
        if show_body {
            *v = Visibility::Visible;
            node.display = Display::Flex;
            node.width = Val::Percent(100.0);
            node.height = Val::Px(body_h);
            node.min_height = Val::Px(body_h);
            node.max_height = Val::Px(body_h);
            node.flex_grow = 0.0;
            node.overflow = Overflow::scroll_y();
        } else {
            *v = Visibility::Hidden;
            node.display = Display::None;
            node.height = Val::Px(0.0);
            node.min_height = Val::Px(0.0);
            node.max_height = Val::Px(0.0);
        }
    }

    if let Some(d) = live.as_deref() {
        let body = match tray.active_tab {
            ContextTrayTab::Alerts => {
                let orders = stage7_hud
                    .as_ref()
                    .map(|h| h.orders_pending_label.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("orders —");
                // Peek/Expanded: stacked lines stay inside the tray height (not one clipped row).
                if d.mission_count == 0 {
                    format!("No alerts that need action\n{}", orders)
                } else {
                    format!(
                        "Needs action · {} · {}\n{}",
                        d.mission_count, d.mission_hint, orders
                    )
                }
            }
            // Shown by `event_log_panel`.
            ContextTrayTab::Events => String::new(),
            ContextTrayTab::Intel => format!(
                "Intelligence · routes {}\nFracture {:.2}\nFactions {}",
                if d.routes_layer_on { "shown" } else { "hidden" },
                d.fracture_mean,
                d.theater_faction_slots
            ),
            ContextTrayTab::Logistics => String::new(),
            ContextTrayTab::Build => {
                let pending = d.pending_total;
                let unapproved = d.pending_unapproved;
                let subject = tool
                    .as_deref()
                    .and_then(super::sim_hud_copy::active_place_subject);
                let locked = ghost.as_deref().is_some_and(|g| {
                    g.placement_mode == crate::construction::BuildPlacementMode::Adjust
                        && g.origin.is_some()
                });
                let snap = path_feedback.as_deref().and_then(|p| p.snap_hint.as_deref());
                let tool_kind = tool.as_deref().map(|t| t.tool).unwrap_or(crate::construction::BuildTool::None);
                let default_bindings = crate::gui::InputBindings::default();
                let bindings = bindings.as_deref().unwrap_or(&default_bindings);
                let mut body = crate::gui::hud::sim_hud_copy::tray_build_status_line(
                    pending,
                    unapproved,
                    subject.as_deref(),
                    locked,
                    snap,
                    tool_kind,
                    bindings,
                );
                let placing = ghost.as_deref().is_some_and(|g| g.origin.is_some()) && subject.is_some();
                if let Some(p) = preview.as_deref().filter(|_| placing) {
                    for line in super::validation_feedback::placement_lines(&p.report) {
                        body.push('\n');
                        body.push_str(&line);
                    }
                }
                let growth_waiting = growth_queue
                    .as_deref()
                    .map(|q| q.proposals.len())
                    .unwrap_or(0);
                if growth_waiting > 0 && !placing {
                    body.push('\n');
                    body.push_str(&format!(
                        "growth waiting {growth_waiting} · Approve / Reject / Policy panel"
                    ));
                }
                if let (Some(t), Some(g), Some(p), Some(reg)) = (
                    tool.as_deref(),
                    ghost.as_deref(),
                    preview.as_deref(),
                    registry.as_deref(),
                ) {
                    if let Some(param) =
                        crate::construction::parametric_active_ghost_hud_line(t, reg, g, p)
                    {
                        body.push('\n');
                        body.push_str(&param);
                    }
                }
                if let (Some(mode), Some(book)) =
                    (staging_mode.as_deref(), staging_book.as_deref())
                {
                    if mode.enabled || book.staged_count() > 0 {
                        body.push('\n');
                        body.push_str(&crate::construction::staged_placements_tray_lines(
                            mode, book,
                        ));
                    }
                }
                body
            }
            ContextTrayTab::Engineering => {
                // Filled by `sync_engineering_tray_overview_system` (narrow system).
                String::new()
            }
            ContextTrayTab::Air => {
                // Filled by `air_defense_hud::sync_air_tray_body_system`.
                String::new()
            }
        };
        if !matches!(
            tray.active_tab,
            ContextTrayTab::Engineering | ContextTrayTab::Air
        ) {
            for mut text in &mut body_q {
                crate::gui::style::widgets::set_text_if_changed(&mut text, body.clone());
            }
        }
    }
}

fn sync_context_tray_tab_chrome_system(
    tray: Res<ContextTrayState>,
    orders_window: Option<Res<crate::gui::logistics_orders_panel::LogisticsOrdersPanelState>>,
    palette: Res<UiPalette>,
    mut tabs: Query<
        (
            &ContextTrayTabButton,
            &DeprecatedInteraction,
            &mut BackgroundColor,
            &mut BorderColor,
            &mut Node,
            &Children,
        ),
        (With<Button>, With<ContextTrayTabButton>),
    >,
    mut labels: Query<&mut TextColor, With<ContextTrayTabLabel>>,
) {
    // UI-3: tabs are a flat row; active = accent underline only (no chip outline).
    for (btn, pointer, mut bg, mut border, mut node, children) in &mut tabs {
        let selected = if btn.0 == ContextTrayTab::Logistics {
            orders_window.as_ref().is_some_and(|window| window.visible)
        } else {
            btn.0 == tray.active_tab
        };
        let hovered = *pointer != DeprecatedInteraction::None;
        *bg = BackgroundColor(if selected || hovered { palette.bevy_button_idle() } else { Color::NONE });
        if selected {
            *border = BorderColor {
                bottom: palette.bevy_accent_terminal(),
                ..BorderColor::all(Color::NONE)
            };
            node.border = UiRect::bottom(Val::Px(CONTEXT_TRAY_TAB_WIRE_BAR_PX));
        } else {
            *border = BorderColor::all(Color::NONE);
            node.border = UiRect::bottom(Val::Px(0.0));
        }
        for child in children.iter() {
            if let Ok(mut color) = labels.get_mut(child) {
                *color = if selected || hovered {
                    TextColor(palette.bevy_primary_text())
                } else {
                    TextColor(palette.bevy_text_muted())
                };
            }
        }
    }
}

fn sync_logistics_tab_label_system(
    logistics: Option<Res<LogisticsOrdersPanelState>>,
    snapshot: Option<Res<crate::economy::logistics::orders::LogisticsOrdersSnapshotRes>>,
    tabs: Query<(&ContextTrayTabButton, &Children)>,
    mut labels: Query<&mut Text, With<ContextTrayTabLabel>>,
) {
    let count = logistics.as_deref().zip(snapshot.as_deref()).map_or(0, |(drawer, snapshot)| {
        crate::gui::logistics_orders_panel::attention_count(&snapshot.0, drawer.draft.owner)
    });
    for (tab, children) in &tabs {
        if tab.0 == ContextTrayTab::Logistics {
            for child in children.iter() {
                if let Ok(mut label) = labels.get_mut(child) {
                    let text = if count == 0 { "Logistics".to_string() } else { format!("Logistics ({count})") };
                    crate::gui::style::widgets::set_text_if_changed(&mut label, text);
                }
            }
        }
    }
}

pub fn collapse_context_tray_on_escape(tray: &mut ContextTrayState) {
    tray.panel_state.collapse_unpinned();
}

/// Open / close button at the right end of the tray's tab row.
#[derive(Component)]
pub struct ContextTrayToggleButton;

#[derive(Component)]
pub struct ContextTrayToggleLabel;

/// Collapsed → expanded; peek / expanded → collapsed. Pinned stays pinned.
fn context_tray_toggle_click_system(
    q: Query<&crate::gui::DeprecatedInteraction, (Changed<crate::gui::DeprecatedInteraction>, With<ContextTrayToggleButton>)>,
    mut tray: ResMut<ContextTrayState>,
) {
    for interaction in &q {
        if *interaction != crate::gui::DeprecatedInteraction::Pressed || tray.panel_state.is_pinned() {
            continue;
        }
        tray.panel_state = if tray.panel_state == HudPanelState::Collapsed {
            HudPanelState::Expanded
        } else {
            HudPanelState::Collapsed
        };
    }
}

fn sync_context_tray_toggle_label(
    tray: Res<ContextTrayState>,
    mut text: Query<&mut Text, With<ContextTrayToggleLabel>>,
) {
    if !tray.is_changed() {
        return;
    }
    let label = if tray.panel_state == HudPanelState::Collapsed { "▲" } else { "▼" };
    for mut line in &mut text {
        crate::gui::style::widgets::set_text_if_changed(&mut line, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logistics_activation_has_one_open_state_and_does_not_select_a_tray_body() {
        let mut app = App::new();
        app.insert_resource(State::new(crate::engine::BaseState::Simulation))
            .init_resource::<ContextTrayState>()
            .init_resource::<LogisticsOrdersPanelState>()
            .add_systems(Update, context_tray_tab_click_system);
        let logistics = app.world_mut()
            .spawn(ContextTrayTabButton(ContextTrayTab::Logistics))
            .observe(activate_logistics_tray_tab)
            .id();
        app.world_mut().trigger(Activate { entity: logistics });
        assert!(app.world().resource::<LogisticsOrdersPanelState>().visible);
        assert_eq!(app.world().resource::<ContextTrayState>().active_tab, ContextTrayTab::Alerts);
        assert_eq!(app.world().resource::<ContextTrayState>().panel_state, HudPanelState::Collapsed);
        app.world_mut().trigger(Activate { entity: logistics });
        assert!(!app.world().resource::<LogisticsOrdersPanelState>().visible);

        app.world_mut().trigger(Activate { entity: logistics });
        app.world_mut().spawn((ContextTrayTabButton(ContextTrayTab::Intel), DeprecatedInteraction::Pressed));
        app.update();
        assert!(!app.world().resource::<LogisticsOrdersPanelState>().visible);
        assert_eq!(app.world().resource::<ContextTrayState>().active_tab, ContextTrayTab::Intel);
    }

    #[test]
    fn context_tray_cycle_collapsed_peek_expanded() {
        let mut tray = ContextTrayState::default();
        assert_eq!(tray.panel_state, HudPanelState::Collapsed);
        tray.cycle_tray_affordance();
        assert_eq!(tray.panel_state, HudPanelState::Peek);
        tray.cycle_tray_affordance();
        assert_eq!(tray.panel_state, HudPanelState::Expanded);
        tray.cycle_tray_affordance();
        assert_eq!(tray.panel_state, HudPanelState::Collapsed);
    }

    #[test]
    fn context_tray_tab_peek_then_expand() {
        let mut tray = ContextTrayState::default();
        tray.on_tab_pressed(ContextTrayTab::Alerts);
        assert_eq!(tray.panel_state, HudPanelState::Peek);
        tray.on_tab_pressed(ContextTrayTab::Alerts);
        assert_eq!(tray.panel_state, HudPanelState::Expanded);
        tray.on_tab_pressed(ContextTrayTab::Intel);
        assert_eq!(tray.active_tab, ContextTrayTab::Intel);
        assert_eq!(tray.panel_state, HudPanelState::Expanded);
    }

}
