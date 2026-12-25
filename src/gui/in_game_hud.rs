// Gameplay HUD — **Bevy UI only** (logistics summary + command/alerts placeholders).
// Colors / chrome: [`crate::gui::UiPalette`] — `prompts/guides/ui_design_language_plan_v1.md` §5.
// Dev tools (diagnostics, world gen, etc.) live in **egui** behind shortcuts; see `ui_boundary_guide_v1.md`.
// G3B: prompts/matrix/gap_remediation/runbook/g3b_production_hud_steps_v1.md

use std::collections::HashMap;

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::picking::events::PointerClick;
use bevy::picking::pointer::PointerButton;
use bevy::ui_widgets::Button;
use bevy::ui::FocusPolicy;
use bevy::ui::Display;

use crate::engine::BaseState;
use crate::strategic::{
    ActiveMissions, NarrativeObservationBus, OperationalTheaterSummary,
};
use crate::gui::hud::{
    BuildRailRoot, BuildRailToolLabel,
    BuildRailToolSlot, ContextTrayBodyLine, ContextTrayBodyRoot,
    ContextTrayRoot, ContextTrayTab, ContextTrayTabButton, ContextTrayTabLabel,
    PetroleumPanelTabIcon, PetroleumPanelTabLabel, PetroleumPanelTabRoot,
    MapViewportFrameInset,
    MinimapChromeRoot, MinimapChromeTitleBar,
    MinimapChromeTitleText, MinimapGpuImageNode, OpsStripAlertBadge, OpsStripAlertBadgeText,
    OpsStripAlerts, OpsStripMinimapToggleLabel, OpsStripPower, OpsStripTime,
    OpsStripWeather, OpsStripZone, OpsStripTimeAction, OpsStripFireControlButton,
    ObjectivesTrayButton, BUILD_RAIL_W_PX,
    COMMAND_LEFT_STACK_COLUMN_GAP_PX, LEFT_CONTEXT_STACK_BODY_W_PX,
    CONTEXT_TRAY_BODY_H_PX, CONTEXT_TRAY_TAB_H_PX, OPS_STRIP_TOP_OFFSET_PX, MAP_FRAME_INSET_PX,
};
use crate::gui::ui_gates::in_simulation_or_editor;

use crate::entities::production::core::{
    resolve_logistics_focus_entity, resource_category_tag, storage_entities_for_focus,
    LogisticsSiteMember, LogisticsSiteRoot, ResourceConsumer, ResourceProducer, ResourceStorage,
    ResourceStorageCapacity, ResourceType,
};

use super::input_bindings::InputBindings;
use super::logistics_focus::{HudAggregateSettings, HudLogisticsFocus};
use super::{CmdUiMonoFont, UiPalette};
use crate::gui::style::{JewelKind, JewelLabel, JewelLamp, UiSpacing};
use crate::gui::minimap_shell::MINIMAP_TITLE_BAR_H_PX;

#[derive(Component)]
pub struct HudRoot;

#[derive(Component)]
pub struct ResourceDisplay;

#[derive(Component)]
struct LogisticsPickHookAttached;

/// Top bar — `base_ui_direction_principls.md` “operational command table”.
#[derive(Component)]
pub struct OperationsStripRoot;

/// **Simulation** Bevy UI chrome: operations strip + left context column (`base_ui_direction_principls.md`).
#[derive(Component)]
pub struct SimulationCommandShellRoot;

/// Flex node displaying the tactical map RTT ([`crate::gui::SimulationMapTexture`]).
#[derive(Component)]
pub struct SimulationMapViewportFill;

/// Left command stack — **overlays** the map hole (does not shrink [`SimulationMapViewportFill`]).
#[derive(Component)]
struct CommandLeftStackOverlay;

#[derive(Component)]
struct LeftContextRail;

#[derive(Component)]
struct LeftContextStackBody;

#[derive(Component)]
struct LeftContextStackCollapse;

#[derive(Component)]
struct ObjectivesHudLine;

#[derive(Component)]
struct SimulationNarrativeFeedLine;

/// Bottom context tray must not cover the fixed build rail column.
/// Includes the overlay's window inset (`CENTER_ROW_EDGE_PAD_PX`) — without it the tray overlapped
/// the build rail's right edge by that many px. Narrative rail is retired from collapsed chrome.
pub(crate) const CONTEXT_TRAY_LEFT_INSET_PX: f32 =
    CENTER_ROW_EDGE_PAD_PX + BUILD_RAIL_W_PX;
/// Fixed width for the expanded left command stack (prevents flex from squeezing `sim_map_fill`).
pub(crate) const LEFT_CONTEXT_STACK_W_PX: f32 = LEFT_CONTEXT_STACK_BODY_W_PX;

/// Collapse state for the left command stack (`toggle_command_left_stack` / rail button).
#[derive(Resource, Clone, Copy, Debug)]
pub struct CommandLeftStackState {
    pub collapsed: bool,
}

impl Default for CommandLeftStackState {
    fn default() -> Self {
        // Bevy left stack is narrative-only; construction uses resizable egui `build_toolbox`.
        Self { collapsed: true }
    }
}
const OPS_STRIP_H_PX: f32 = UiSpacing::BAR_OPS_STRIP;
const OPS_STRIP_MONO_PT: f32 = UiSpacing::TYPE_BODY;

/// Fixed floor width (in mono characters) per live ops-strip zone, so text that changes every few
/// ticks (power served %, the island-offline suffix, air counts) cannot resize its zone and slide
/// the whole strip sideways. Sized for the longest usual line of each zone; expressed in `vw`
/// against a 1920 px reference so narrow windows keep their fit.
fn ops_zone_min_width(chars: f32) -> Val {
    const MONO_ADVANCE_EM: f32 = 0.6;
    Val::Vw(chars * OPS_STRIP_MONO_PT * MONO_ADVANCE_EM / 1920.0 * 100.0)
}
const TRAY_BODY_MONO_PT: f32 = UiSpacing::TYPE_SMALL;
const HUD_MONO_PT: f32 = UiSpacing::TYPE_TITLE;

/// Fixed chrome above the simulation map fill node (logical px).
pub const SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX: f32 = OPS_STRIP_TOP_OFFSET_PX + OPS_STRIP_H_PX;
/// `center_row` padding (must match spawn — used for rescue-floor math).
pub(crate) const CENTER_ROW_EDGE_PAD_PX: f32 = UiSpacing::SPACE_SM;
#[inline]
#[must_use]
pub fn simulation_map_fallback_logical_extent(window: Vec2) -> Vec2 {
    Vec2::new(
        window.x.max(crate::gui::hud::VIEWPORT_SIM_MAP_SAFE_MIN_W),
        window.y.max(crate::gui::hud::VIEWPORT_SIM_MAP_SAFE_MIN_H),
    )
}

/// Screen-space rect of the tactical map UI fill — see [`crate::gui::tactical::sim_map_rtt::TacticalMapFillRect`].
pub use crate::gui::tactical::sim_map_rtt::TacticalMapFillRect as SimulationMapViewport;

/// Legacy debug witness slots (hole latch removed — RTT path).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SimulationMapViewportTrace {
    pub measured_valid: bool,
    pub measured_size: Vec2,
    pub committed_size: Vec2,
    pub committed_from_stable_hold: bool,
    pub settle_streak: u8,
    pub layout_settled: bool,
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SimulationMapViewportDebug {
    pub measured_valid: bool,
    pub measured_min: Vec2,
    pub measured_max: Vec2,
    pub solver_valid: bool,
    pub solver_min: Vec2,
    pub solver_max: Vec2,
    pub last_commit: &'static str,
    pub frozen: bool,
    pub pending_min: Vec2,
    pub pending_max: Vec2,
    pub pending_wh: Vec2,
}

/// PostUpdate ordering: measure Bevy UI map fill before camera ortho fit.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum SimulationViewportSyncSet {
    MeasureUiHole,
    ApplyCameraProjection,
}

pub struct InGameHudPlugin;

impl Plugin for InGameHudPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            PostUpdate,
            (
                SimulationViewportSyncSet::MeasureUiHole,
                SimulationViewportSyncSet::ApplyCameraProjection,
            )
                .chain(),
        );
        app.init_resource::<HudLogisticsFocus>()
            .init_resource::<crate::gui::hud::road_info_card::HudRoadRebuildReport>()
            .init_resource::<HudAggregateSettings>()
            .init_resource::<crate::gui::map_tile_raster::PlayMapPixelMode>()
            .init_resource::<CommandLeftStackState>()
            .init_resource::<SimulationMapViewportTrace>()
            .init_resource::<SimulationMapViewportDebug>()
            .init_resource::<crate::gui::tactical::sim_map_rtt::SimulationMapFillRect>()
            .init_resource::<crate::gui::tactical::sim_map_rtt::SimulationMapRttBindBarrier>()
            .init_resource::<crate::gui::hud::ViewportRectSanity>()
            .add_plugins(crate::gui::hud::ViewportIntegrityAssertPlugin)
            .add_plugins(crate::gui::hud::SimHudPlugin)
            .add_plugins(crate::gui::tactical::sim_map_rtt::SimulationMapRttPlugin);
        register_sim_command_shell_lifecycle(app);
        app.add_systems(
                Update,
                reset_simulation_map_fill_on_left_stack_toggle.run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    command_left_stack_toggle_input,
                    sync_command_left_stack_visibility,
                    command_left_stack_rail_interaction,
                    left_context_stack_collapse_interaction,
                    attach_storage_picking_hooks,
                    cycle_logistics_focus_dev,
                )
                    .run_if(in_simulation_or_editor),
            )
            .init_resource::<crate::gui::hud::panel_drag::HudCardPlacements>()
            .init_resource::<crate::gui::hud::plant_info_card::HudSiteShortage>()
            .init_resource::<crate::gui::hud::plant_info_card::HudGridFeed>()
            .init_resource::<crate::gui::hud::repair_window::RepairWindow>()
            // MACH-CARD: the yard card's Machines section.
            .init_resource::<crate::gui::hud::yard_card_section::MachineCardUi>()
            // MACH-CARD: the site card's way-in section.
            .init_resource::<crate::gui::hud::ground_job_card_section::GroundJobCardView>()
            .add_systems(
                Update,
                (
                    crate::gui::hud::ground_job_card_section::publish_ground_job_card_system
                        .after(crate::construction::way_in::ground_jobs::GroundJobsSet::Publish),
                    crate::gui::hud::ground_job_card_section::sync_ground_job_card_section_system
                        .after(crate::gui::hud::plant_info_card::sync_facility_info_card_system),
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                // Before `Update`, so the map never sees a click or key the section has taken.
                PreUpdate,
                (
                    crate::gui::hud::repair_window::repair_window_escape_system,
                    crate::gui::hud::yard_card_section::machine_send_pick_system,
                    crate::gui::hud::yard_card_section::machine_pick_keys_system,
                    crate::gui::hud::yard_card_section::machine_card_keyboard_system,
                )
                    .chain()
                    .after(bevy::input::InputSystems)
                    .after(crate::gui::hud::sim_build_picker_panel::sim_library_keyboard)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    crate::gui::hud::yard_card_section::read_auto_send_system,
                    crate::gui::hud::yard_card_section::sync_machine_section_system
                        .after(crate::gui::hud::yard_card_section::sync_yard_card_section_system),
                    crate::gui::hud::yard_card_section::paint_machine_focus_system,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    (
                        crate::gui::hud::plant_info_card::sync_site_shortage_system,
                        crate::gui::hud::plant_info_card::sync_grid_feed_system,
                        crate::gui::hud::plant_info_card::sync_facility_info_card_system,
                    )
                        .chain(),
                    crate::gui::hud::panel_drag::place_hud_cards_system
                        .after(crate::gui::hud::panel_drag::drag_hud_panels_system),
                    // RD-7: freight-yard section (trains, materials, Build train).
                    crate::gui::hud::yard_card_section::sync_yard_card_section_system
                        .after(crate::gui::hud::plant_info_card::sync_facility_info_card_system),
                    (
                        crate::gui::hud::yard_card_section::yard_build_train_button_system,
                        crate::gui::hud::yard_card_section::yard_offer_button_system,
                        crate::gui::hud::yard_card_section::yard_extend_button_system,
                        crate::gui::hud::yard_card_section::ask_yard_extensions_system,
                        crate::gui::hud::repair_card_section::sync_repair_card_section_system
                            .after(crate::gui::hud::plant_info_card::sync_facility_info_card_system),
                        crate::gui::hud::repair_window::repair_window_buttons_system
                            .before(crate::gui::hud::repair_window::sync_repair_window_system),
                        crate::gui::hud::repair_window::sync_repair_window_system,
                    ),
                    // Delivery priority 1..=15 of the focused site (bar + steps).
                    crate::gui::hud::site_priority_card_section::sync_site_priority_section_system
                        .after(crate::gui::hud::plant_info_card::sync_facility_info_card_system),
                    crate::gui::hud::site_priority_card_section::site_priority_button_system,
                    crate::gui::hud::road_info_card::sync_road_report_system,
                    // Repair section: price or reason, and the order button.
                    (
                        crate::gui::hud::road_info_card::sync_road_repair_report_system,
                        crate::gui::hud::road_info_card::sync_road_repair_section_system
                            .after(crate::gui::hud::road_info_card::sync_road_info_card_system),
                        crate::gui::hud::road_info_card::road_repair_button_system,
                        crate::gui::hud::road_info_card::sync_road_rebuild_report_system,
                        crate::gui::hud::road_info_card::sync_road_rebuild_section_system
                            .after(crate::gui::hud::road_info_card::sync_road_info_card_system),
                        crate::gui::hud::road_info_card::road_rebuild_button_system,
                    )
                        .chain(),
                    crate::gui::hud::road_info_card::sync_road_lamp_report_system,
                    crate::gui::hud::road_info_card::sync_road_info_card_system
                        .after(crate::gui::hud::road_info_card::sync_road_report_system)
                        .after(crate::gui::hud::road_info_card::sync_road_lamp_report_system),
                    crate::gui::hud::road_info_card::sync_road_lamp_card_text_system
                        .after(crate::gui::hud::road_info_card::sync_road_info_card_system),
                    crate::gui::hud::road_info_card::road_lamp_card_button_system
                        .after(crate::gui::hud::road_info_card::sync_road_lamp_report_system),
                    crate::gui::hud::road_info_card::sync_road_lamp_controls_system
                        .after(crate::gui::hud::road_info_card::road_lamp_card_button_system)
                        .after(crate::gui::hud::road_info_card::sync_road_info_card_system),
                    crate::gui::hud::power_line_card::sync_power_line_report_system,
                    crate::gui::hud::power_line_card::sync_power_line_card_system
                        .after(crate::gui::hud::power_line_card::sync_power_line_report_system),
                    crate::gui::hud::power_line_card::power_line_card_switch_button_system,
                    crate::gui::hud::ruin_card::sync_ruin_report_system,
                    crate::gui::hud::ruin_card::sync_ruin_card_system
                        .after(crate::gui::hud::ruin_card::sync_ruin_report_system),
                    crate::gui::hud::ruin_card::ruin_card_clear_button_system,
                )
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                update_objectives_hud_line.run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                update_simulation_narrative_feed_system.run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                update_site_logistics_hud.run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (play_map_height_slope_click_system, sync_play_map_height_slope_label)
                    .run_if(in_state(BaseState::Simulation)),
            );
    }
}

/// Ops-strip control for the play terrain sprite. Default label is the biome raster.
#[derive(Component)]
struct PlayMapHeightSlopeButton;

#[derive(Component)]
struct PlayMapHeightSlopeLabel;

fn play_map_height_slope_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<PlayMapHeightSlopeButton>)>,
    mut mode: ResMut<crate::gui::map_tile_raster::PlayMapPixelMode>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            mode.height_slope = !mode.height_slope;
        }
    }
}

fn sync_play_map_height_slope_label(
    mode: Res<crate::gui::map_tile_raster::PlayMapPixelMode>,
    mut text: Query<&mut Text, With<PlayMapHeightSlopeLabel>>,
) {
    if !mode.is_changed() {
        return;
    }
    let label = if mode.height_slope { "HEIGHT ON" } else { "HEIGHT" };
    for mut line in &mut text {
        crate::gui::style::widgets::set_text_if_changed(&mut line, label);
    }
}

/// Sim Bevy shell lifecycle — **Simulation only** (never `AppState::WorldGen`).
fn register_sim_command_shell_lifecycle(app: &mut App) {
    app.add_systems(
        OnEnter(BaseState::Simulation),
        (
            spawn_simulation_command_shell,
            crate::gui::hud::sim_build_picker_panel::spawn_sim_build_picker_panel
                .after(spawn_simulation_command_shell),
            crate::gui::hud::sim_road_power_sheets_bevy::spawn_sim_road_power_sheets_bevy
                .after(spawn_simulation_command_shell),
        ),
    )
    .add_systems(
        OnExit(BaseState::Simulation),
        despawn_simulation_command_shell,
    );
}

/// Left-stack show/hide changes flex width — fill rect re-measures next PostUpdate.
fn reset_simulation_map_fill_on_left_stack_toggle(
    state: Res<CommandLeftStackState>,
    mut last: Local<Option<bool>>,
) {
    let collapsed = state.collapsed;
    let _ = last.is_some_and(|p| p != collapsed);
    *last = Some(collapsed);
}

fn despawn_simulation_command_shell(
    mut commands: Commands,
    roots: Query<Entity, With<SimulationCommandShellRoot>>,
    pickers: Query<
        Entity,
        With<crate::gui::hud::sim_build_picker_panel::SimBuildPickerPanelRoot>,
    >,
    road_sheets: Query<
        Entity,
        With<crate::gui::hud::sim_road_power_sheets_bevy::SimRoadSheetRoot>,
    >,
    power_sheets: Query<
        Entity,
        With<crate::gui::hud::sim_road_power_sheets_bevy::SimPowerSheetRoot>,
    >,
) {
    for e in &roots {
        commands.entity(e).try_despawn();
    }
    for e in &pickers {
        commands.entity(e).try_despawn();
    }
    for e in &road_sheets {
        commands.entity(e).try_despawn();
    }
    for e in &power_sheets {
        commands.entity(e).try_despawn();
    }
}

fn spawn_simulation_command_shell(
    mut commands: Commands,
    bindings: Res<InputBindings>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
    tex: Option<Res<crate::gui::SimulationMapTexture>>,
    existing: Query<Entity, With<SimulationCommandShellRoot>>,
) {
    if !existing.is_empty() {
        return;
    }

    let font = mono.0.clone();
    let fs = OPS_STRIP_MONO_PT;
    let tf_hud = |size: f32| TextFont::from_font_size(size).with_font(font.clone());
    let map_image = tex
        .as_ref()
        .map(|t| {
            bevy::ui::widget::ImageNode::new(t.0.clone())
                .with_mode(bevy::ui::widget::NodeImageMode::Stretch)
        })
        .unwrap_or_default();

    let tools = format!(
        "Tools — Fire {}/{} · Options {} · Logistics {} · World gen {} · Objectives {}.",
        InputBindings::format_key(bindings.toggle_fire_control_panel),
        InputBindings::format_key(bindings.toggle_fire_targeting),
        InputBindings::format_key(bindings.toggle_keybindings_options),
        InputBindings::format_key(bindings.toggle_logistics_targets_panel),
        InputBindings::format_key(bindings.toggle_world_generator),
        InputBindings::format_key(bindings.toggle_command_left_stack),
    );

    let hint = format!(
        "Logistics — select storage ({}) · build cycle ({}) · left context toggle ({})",
        InputBindings::format_key(bindings.cycle_logistics_focus),
        InputBindings::format_key(bindings.cycle_build_planning_tool),
        InputBindings::format_key(bindings.toggle_command_left_stack),
    );

    let construction = format!(
        "Construction — left **Construction** toolbox (Residential / Roads / Rail / Mock shapes / …). Tile info labels {}. Optional: cycle tools with `;`. Shift+click queues blueprint; roads use segment draft until spline path.",
        InputBindings::format_key(bindings.toggle_construction_tile_labels),
    );

    let strip_border = BorderColor {
        left: Color::NONE,
        top: Color::NONE,
        right: Color::NONE,
        bottom: palette.bevy_wire_magenta(),
    };

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            FocusPolicy::Pass,
            Pickable::IGNORE,
            ZIndex(750),
            SimulationCommandShellRoot,
            Name::new("hud_root"),
        ))
        .with_children(|shell| {
            shell
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(OPS_STRIP_TOP_OFFSET_PX),
                        width: Val::Percent(100.0),
                        height: Val::Px(OPS_STRIP_H_PX),
                        min_height: Val::Px(OPS_STRIP_H_PX),
                        max_height: Val::Px(OPS_STRIP_H_PX),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(14.0),
                        border: UiRect::bottom(Val::Px(1.0)),
                        border_radius: BorderRadius::ZERO,
                        // Narrow windows scroll sideways; nothing ever draws below the border.
                        overflow: Overflow { x: OverflowAxis::Scroll, y: OverflowAxis::Clip },
                        ..default()
                    },
                    BackgroundColor(palette.bevy_paper_fill()),
                    strip_border,
                    ZIndex(1200),
                    FocusPolicy::Block,
                    DeprecatedInteraction::default(),
                    OperationsStripRoot,
                ))
                .with_children(|parent| {
                    parent
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(4.0),
                                padding: UiRect::axes(Val::Px(2.0), Val::Px(0.0)),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                        ))
                        .with_children(|time_row| {
                            for (label, action) in [
                                ("−", OpsStripTimeAction::Slower),
                                ("▌▌", OpsStripTimeAction::TogglePause),
                                ("+", OpsStripTimeAction::Faster),
                            ] {
                                time_row
                                    .spawn((
                                        Button,
                                        Node {
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                                            border: UiRect::all(Val::Px(1.0)),
                                            ..default()
                                        },
                                        BackgroundColor(palette.bevy_paper_fill()),
                                        BorderColor::all(palette.bevy_border_subtle()),
                                        action,
                                    ))
                                    .with_children(|b| {
                                        b.spawn((
                                            Text::new(label),
                                            TextFont::from_font_size(fs).with_font(font.clone()),
                                            TextColor(palette.bevy_fg_data()),
                                        ));
                                    });
                            }
                            time_row
                                .spawn((
                                    Button,
                                    Node {
                                        padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                                        ..default()
                                    },
                                    BackgroundColor(palette.bevy_paper_fill()),
                                    BorderColor::all(palette.bevy_border_subtle()),
                                    OpsStripZone::Time,
                                ))
                                .with_children(|z| {
                                    z.spawn((
                                        Text::new("Day 1 00:00 ×1         "),
                                        TextFont::from_font_size(fs).with_font(font.clone()),
                                        TextColor(palette.bevy_fg_data()),
                                        OpsStripTime,
                                        TextLayout::new(Justify::Left, LineBreak::NoWrap),
                                    ));
                                });
                        });
                    parent
                        .spawn((
                            Button,
                            JewelLamp::new(JewelKind::Wire, false),
                            Node {
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                                flex_shrink: 0.0,
                                border_radius: BorderRadius::all(Val::Px(
                                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                                )),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(palette.bevy_jewel_unlit()),
                            BorderColor::all(palette.bevy_accent_rule()),
                            OpsStripFireControlButton,
                        ))
                        .with_children(|b| {
                            b.spawn((
                                Text::new("Fire"),
                                TextFont::from_font_size(fs).with_font(font.clone()),
                                TextColor(palette.bevy_text_muted()),
                                JewelLabel,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                    parent
                        .spawn((
                            Button,
                            Node {
                                flex_grow: 1.0,
                                flex_shrink: 1.0,
                                min_width: Val::Px(100.0),
                                overflow: Overflow::clip(),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            OpsStripZone::Alerts,
                            crate::gui::style::widgets::UiTooltip("No alerts".to_string()),
                        ))
                        .with_children(|c| {
                            c.spawn((
                                Node {
                                    width: Val::Px(22.0),
                                    height: Val::Px(22.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(
                                        crate::gui::style::UiSpacing::FRAME_BORDER,
                                    )),
                                    border_radius: BorderRadius::all(Val::Px(
                                        crate::gui::style::UiSpacing::FRAME_RADIUS,
                                    )),
                                    ..default()
                                },
                                BackgroundColor(palette.bevy_paper_fill()),
                                BorderColor::all(palette.bevy_border_subtle()),
                                OpsStripAlertBadge,
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new("0"),
                                    TextFont::from_font_size(
                                        crate::gui::style::UiSpacing::TYPE_SMALL,
                                    )
                                    .with_font(font.clone()),
                                    TextColor(palette.bevy_fg_data()),
                                    OpsStripAlertBadgeText,
                                ));
                            });
                            c.spawn((
                                Text::new("No alerts"),
                                TextFont::from_font_size(fs).with_font(font.clone()),
                                TextColor(palette.bevy_fg_data()),
                                OpsStripAlerts,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                    parent
                        .spawn((
                            Button,
                            Node {
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                min_width: ops_zone_min_width(11.0),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            OpsStripZone::Weather,
                        ))
                        .with_children(|z| {
                            z.spawn((
                                Text::new("WX   —     "),
                                TextFont::from_font_size(fs).with_font(font.clone()),
                                TextColor(palette.bevy_fg_data()),
                                OpsStripWeather,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                    parent
                        .spawn((
                            Button,
                            Node {
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                min_width: ops_zone_min_width(10.0),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            OpsStripZone::Power,
                        ))
                        .with_children(|z| {
                            z.spawn((
                                Text::new("PWR   —   "),
                                TextFont::from_font_size(fs).with_font(font.clone()),
                                TextColor(palette.bevy_secondary_text()),
                                OpsStripPower,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                    parent
                        .spawn((
                            Button,
                            Node {
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                border: UiRect::all(Val::Px(
                                    crate::gui::style::UiSpacing::FRAME_BORDER,
                                )),
                                border_radius: BorderRadius::all(Val::Px(
                                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                                )),
                                min_width: ops_zone_min_width(16.0),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            OpsStripZone::Air,
                            crate::gui::hud::ops_strip::OpsStripAirZone,
                        ))
                        .with_children(|z| {
                            z.spawn((
                                Text::new("AIR in  0 trk  0"),
                                TextFont::from_font_size(fs).with_font(font.clone()),
                                TextColor(palette.bevy_fg_data()),
                                crate::gui::hud::ops_strip::OpsStripAir,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                    // SHADE / HEIGHT retired from the ops strip (narrow-width overlap). Keep
                    // ZoneShadeToggle / PlayMapHeightSlope systems for any residual callers.
                    parent
                        .spawn((
                            Button,
                            Node {
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                margin: UiRect::left(Val::Px(
                                    crate::gui::style::UiSpacing::SPACE_XS,
                                )),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            OpsStripZone::Minimap,
                        ))
                        .with_children(|z| {
                            z.spawn((
                                Text::new("Map"),
                                TextFont::from_font_size(
                                    crate::gui::style::UiSpacing::TYPE_BODY,
                                )
                                .with_font(font.clone()),
                                TextColor(palette.bevy_accent_terminal()),
                                OpsStripMinimapToggleLabel,
                                TextLayout::new(Justify::Left, LineBreak::NoWrap),
                            ));
                        });
                });

            // Full-window map hole; ops strip and left stack draw above (higher Z).
            shell
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        right: Val::Px(0.0),
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Pickable::IGNORE,
                    FocusPolicy::Pass,
                    ZIndex(100),
                    Name::new("center_row"),
                ))
                .with_children(|row| {
                    row.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            min_width: Val::Px(crate::gui::hud::VIEWPORT_SIM_MAP_LAYOUT_MIN_W),
                            min_height: Val::Px(crate::gui::hud::VIEWPORT_SIM_MAP_LAYOUT_MIN_H),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                        FocusPolicy::Pass,
                        DeprecatedInteraction::default(),
                        SimulationMapViewportFill,
                        map_image,
                        BackgroundColor(palette.bevy_hud_panel_fill()),
                        Name::new("sim_map_fill"),
                    ))
                    .with_children(|inset| {
                        inset.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(MAP_FRAME_INSET_PX),
                                right: Val::Px(MAP_FRAME_INSET_PX),
                                top: Val::Px(MAP_FRAME_INSET_PX),
                                bottom: Val::Px(MAP_FRAME_INSET_PX),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            Pickable::IGNORE,
                            FocusPolicy::Pass,
                            // UI-5: subtle frame, not magenta debug outline.
                            BorderColor::all(palette.bevy_border_subtle()),
                            MapViewportFrameInset,
                            Name::new("map_viewport_frame_inset"),
                        ));
                    });
                });

            // Left stack overlays the map — build rail + OBJ floating card (upper-left).
            shell
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(CENTER_ROW_EDGE_PAD_PX),
                        top: Val::Px(SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX),
                        bottom: Val::Px(CENTER_ROW_EDGE_PAD_PX),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::FlexStart,
                        column_gap: Val::Px(COMMAND_LEFT_STACK_COLUMN_GAP_PX),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    FocusPolicy::Block,
                    DeprecatedInteraction::default(),
                    ZIndex(900),
                    CommandLeftStackOverlay,
                    Name::new("left_stack_overlay"),
                ))
                .with_children(|left_pack| {
                    // Legacy tall narrative rail removed — objectives open from the bottom tray
                    // (`ObjectivesTrayButton`). Keep a hidden marker so visibility sync stays typed.
                    left_pack.spawn((
                        Node {
                            width: Val::Px(0.0),
                            height: Val::Px(0.0),
                            display: Display::None,
                            ..default()
                        },
                        Visibility::Hidden,
                        LeftContextRail,
                    ));

                    left_pack
                        .spawn((
                            Node {
                                width: Val::Px(BUILD_RAIL_W_PX),
                                height: Val::Percent(100.0),
                                min_height: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(4.0),
                                padding: UiRect::all(Val::Px(4.0)),
                                align_self: AlignSelf::Stretch,
                                ..default()
                            },
                            ZIndex(920),
                            BuildRailRoot,
                            Name::new("build_rail"),
                        ))
                        .with_children(|rail| {
                            for tool in crate::gui::hud::build_rail::BUILD_RAIL_SLOTS {
                                let mut slot = rail.spawn((
                                    Button,
                                    Node {
                                        width: Val::Percent(100.0),
                                        min_height: Val::Px(
                                            crate::gui::hud::build_rail::BUILD_RAIL_SLOT_MIN_H_PX,
                                        ),
                                        padding: UiRect::axes(
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                        ),
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::FlexStart,
                                        // Selected chrome: left accent + bottom underline (UI-4).
                                        border: UiRect {
                                            left: Val::Px(
                                                crate::gui::style::UiSpacing::ACCENT_UNDERLINE,
                                            ),
                                            bottom: Val::Px(
                                                crate::gui::style::UiSpacing::FRAME_BORDER,
                                            ),
                                            ..UiRect::all(Val::Px(0.0))
                                        },
                                        border_radius: BorderRadius::all(Val::Px(
                                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                                        )),
                                        ..default()
                                    },
                                    BackgroundColor(palette.bevy_hud_panel_fill().with_alpha(0.78)),
                                    BorderColor::all(palette.bevy_border_subtle()),
                                    BuildRailToolSlot(tool),
                                ));
                                slot.with_children(|b| {
                                    b.spawn((
                                        Text::new(
                                            crate::gui::hud::sim_hud_copy::rail_slot_text(tool),
                                        ),
                                        TextFont::from_font_size(
                                            crate::gui::style::UiSpacing::TYPE_SMALL,
                                        )
                                        .with_font(font.clone()),
                                        TextColor(palette.bevy_primary_text()),
                                        // Dark drop shadow: the label stays legible over a daylit map.
                                        TextShadow { offset: Vec2::splat(1.0), color: Color::srgba(0.0, 0.0, 0.0, 0.8) },
                                        BuildRailToolLabel,
                                    ));
                                });
                                if let Some(tip) = crate::gui::hud::sim_hud_copy::rail_slot_tooltip(tool) {
                                    slot.insert(crate::gui::style::widgets::UiTooltip(tip.to_string()));
                                }
                            }
                        });

                    // OBJ floating card (~280px) — upper-left, not a full-height column.
                    left_pack
                        .spawn((
                            Node {
                                width: Val::Px(LEFT_CONTEXT_STACK_W_PX),
                                max_width: Val::Px(LEFT_CONTEXT_STACK_W_PX),
                                height: Val::Auto,
                                max_height: Val::Px(320.0),
                                flex_shrink: 0.0,
                                align_self: AlignSelf::FlexStart,
                                padding: UiRect::all(Val::Px(10.0)),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(6.0),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::ZERO,
                                overflow: Overflow::scroll_y(),
                                // Folded by default — OBJ / ` opens.
                                display: Display::None,
                                ..default()
                            },
                            BackgroundColor(palette.bevy_hud_panel_fill()),
                            BorderColor::all(palette.bevy_wire_magenta()),
                            Visibility::Hidden,
                            ZIndex(910),
                            LeftContextStackBody,
                            Name::new("obj_floating_card"),
                        ))
                        .with_children(|parent| {
                            parent
                                .spawn((
                                    Node {
                                        width: Val::Percent(100.0),
                                        flex_direction: FlexDirection::Row,
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Center,
                                        ..default()
                                    },
                                ))
                                .with_children(|hdr| {
                                    hdr.spawn((
                                        Text::new("OBJECTIVES"),
                                        TextFont::from_font_size(11.0).with_font(font.clone()),
                                        TextColor(palette.bevy_wire_magenta()),
                                    ));
                                    hdr.spawn((
                                        Button,
                                        Node {
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                                            border: UiRect::all(Val::Px(1.0)),
                                            ..default()
                                        },
                                        BackgroundColor(palette.bevy_hud_panel_fill()),
                                        BorderColor::all(palette.bevy_border_subtle()),
                                        LeftContextStackCollapse,
                                    ))
                                    .with_children(|b| {
                                        b.spawn((
                                            Text::new("×"),
                                            TextFont::from_font_size(11.0).with_font(font.clone()),
                                            TextColor(palette.bevy_text_muted()),
                                        ));
                                    });
                                });
                            parent.spawn((
                                Text::new("> Alerts & objectives — …"),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_accent_terminal()),
                                ObjectivesHudLine,
                            ));
                            parent.spawn((
                                Text::new("STORY — …"),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_accent_terminal()),
                                SimulationNarrativeFeedLine,
                            ));
                            parent.spawn((
                                Text::new(tools),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_text_muted()),
                            ));
                            parent.spawn((
                                Text::new(hint),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_secondary_text()),
                            ));
                            parent.spawn((
                                Text::new("Site logistics — …"),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_primary_text()),
                                ResourceDisplay,
                            ));
                            parent.spawn((
                                Text::new(construction),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_text_muted()),
                            ));
                        });
                });

            // Minimap window (hud/minimap_window.rs): framed panel, draggable title bar with fit /
            // minimize / close buttons, the GPU minimap image in a square body, resize by dragging the
            // left / right / bottom border. Geometry is driven every frame from `MinimapShellState`;
            // spawn-time positions are seeds.
            shell
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Px(260.0),
                        height: Val::Px(220.0),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    FocusPolicy::Block,
                    DeprecatedInteraction::default(),
                    Visibility::Hidden,
                    // UI-6: subtle frame (accent when focused via FloatingWindowRoot).
                    BorderColor::all(palette.bevy_border_subtle()),
                    BackgroundColor(palette.bevy_hud_panel_fill()),
                    ZIndex(850),
                    MinimapChromeRoot,
                    crate::gui::style::FloatingWindowRoot { focused: true },
                    Name::new("minimap_chrome_root"),
                ))
                .with_children(|chrome| {
                    // Painted GPU map image — sits in the body rect (below title bar, inside rails);
                    // `sync_minimap_gpu_image_node_system` insets + binds it to the committed RT handle.
                    // Body clip: the map image rotates with the camera (corners swing out of the
                    // square) and is clipped to the body rect.
                    chrome
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(MINIMAP_TITLE_BAR_H_PX),
                                width: Val::Px(258.0),
                                height: Val::Px(218.0 - MINIMAP_TITLE_BAR_H_PX),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                            crate::gui::hud::minimap_window::MinimapBodyClip,
                            Name::new("minimap_body_clip"),
                        ))
                        .with_children(|clip| {
                    clip
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            Visibility::Hidden,
                            MinimapGpuImageNode,
                            UiTransform::default(),
                            bevy::ui::widget::ImageNode::from(Handle::<Image>::default()),
                        ))
                        .with_children(|img| {
                            // Sites, units, trucks and roads (rotate with the map).
                            img.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                ZIndex(2),
                                bevy::ui::FocusPolicy::Pass,
                                crate::gui::hud::minimap_markers::MinimapMarkerLayer,
                                Name::new("minimap_marker_layer"),
                            ));
                            // MINIMAP-BOX-001: gold tactical-viewport frame. The marker +
                            // positioning system (sync_minimap_viewport_frame_overlay_system)
                            // landed in 88fc0420 without any spawn — the frame never rendered.
                            // Position/size/visibility are driven per-frame by that system.
                            img.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Px(1.0),
                                    height: Val::Px(1.0),
                                    border: UiRect::all(Val::Px(2.0)),
                                    ..default()
                                },
                                Visibility::Hidden,
                                BackgroundColor(Color::NONE),
                                BorderColor::all(Color::srgb(0.92, 0.78, 0.18)),
                                ZIndex(3),
                                crate::gui::hud::minimap_bevy_interaction::MinimapViewportFrameOverlay,
                                Name::new("minimap_viewport_frame_overlay"),
                            ));
                        });
                        });

                    // Title bar — UI-6 shared metrics + accent rule under title.
                    chrome
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Px(258.0),
                                height: Val::Px(MINIMAP_TITLE_BAR_H_PX),
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                padding: UiRect::axes(
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                    Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ),
                                border: UiRect::bottom(Val::Px(
                                    crate::gui::style::UiSpacing::ACCENT_UNDERLINE,
                                )),
                                ..default()
                            },
                            BackgroundColor(palette.bevy_bg_vellum()),
                            BorderColor {
                                bottom: palette.bevy_accent_terminal(),
                                ..BorderColor::all(Color::NONE)
                            },
                            ZIndex(2),
                            MinimapChromeTitleBar,
                            crate::gui::style::FloatingWindowTitleBar,
                            Name::new("minimap_chrome_title_bar"),
                        ))
                        .with_children(|bar| {
                            bar.spawn((
                                Text::new("Minimap"),
                                tf_hud(HUD_MONO_PT),
                                TextColor(palette.bevy_primary_text()),
                                MinimapChromeTitleText,
                                crate::gui::style::FloatingWindowTitleText,
                            ));
                            // Fit / minimize / close.
                            bar.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                column_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                ..default()
                            })
                            .with_children(|row| {
                                for (button, label) in [
                                    (crate::gui::hud::MinimapTitleButton::Fit, "↗"),
                                    (crate::gui::hud::MinimapTitleButton::Minimize, "–"),
                                    (crate::gui::hud::MinimapTitleButton::Close, "×"),
                                ] {
                                    row.spawn((
                                        Button,
                                        Node {
                                            width: Val::Px(
                                                crate::gui::style::WINDOW_TITLE_BTN_PX,
                                            ),
                                            height: Val::Px(
                                                crate::gui::style::WINDOW_TITLE_BTN_PX,
                                            ),
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            border: UiRect::all(Val::Px(1.0)),
                                            ..default()
                                        },
                                        BackgroundColor(Color::NONE),
                                        BorderColor::all(palette.bevy_border_subtle()),
                                        DeprecatedInteraction::default(),
                                        button,
                                    ))
                                    .with_children(|b| {
                                        b.spawn((
                                            Text::new(label),
                                            tf_hud(HUD_MONO_PT),
                                            TextColor(palette.bevy_primary_text()),
                                            crate::gui::hud::MinimapTitleButtonLabel,
                                        ));
                                    });
                                }
                            });
                        });

                });

            shell
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(CONTEXT_TRAY_LEFT_INSET_PX),
                        right: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        height: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                        min_height: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    Visibility::Visible,
                    ZIndex(1100),
                    FocusPolicy::Block,
                    DeprecatedInteraction::default(),
                    ContextTrayRoot,
                    Name::new("context_tray_root"),
                ))
                .with_children(|tray| {
                    // UI-3: one underlined tab row + header-right controls (Objectives / View / collapse).
                    tray.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                            min_height: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                            max_height: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                            flex_direction: FlexDirection::Row,
                            flex_shrink: 0.0,
                            flex_grow: 0.0,
                            align_items: AlignItems::Stretch,
                            column_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                            padding: UiRect::axes(
                                Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                Val::Px(0.0),
                            ),
                            border: UiRect::top(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                            overflow: Overflow::scroll_x(),
                            ..default()
                        },
                        BackgroundColor(palette.bevy_hud_panel_fill()),
                        BorderColor {
                            top: palette.bevy_border_subtle(),
                            ..BorderColor::all(Color::NONE)
                        },
                        Name::new("context_tray_tabs"),
                    ))
                    .with_children(|tabs| {
                        for tab in [
                            ContextTrayTab::Alerts,
                            ContextTrayTab::Events,
                            ContextTrayTab::Intel,
                            ContextTrayTab::Logistics,
                            ContextTrayTab::Build,
                            ContextTrayTab::Engineering,
                            ContextTrayTab::Air,
                        ] {
                            let mut tab_button = tabs.spawn((
                                Button,
                                Node {
                                    padding: UiRect::axes(
                                        Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                        Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                    ),
                                    // Underline only when selected (painted by sync chrome).
                                    border: UiRect::bottom(Val::Px(0.0)),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                BackgroundColor(Color::NONE),
                                BorderColor::all(Color::NONE),
                                ContextTrayTabButton(tab),
                            ));
                            if tab == ContextTrayTab::Logistics {
                                tab_button
                                    .insert(bevy::ui_widgets::ActivateOnPress)
                                    .observe(crate::gui::hud::context_tray::activate_logistics_tray_tab);
                            }
                            tab_button.with_children(|b| {
                                b.spawn((
                                    Text::new(tab.label()),
                                    TextFont::from_font_size(crate::gui::style::UiSpacing::TYPE_BODY)
                                        .with_font(font.clone()),
                                    TextColor(palette.bevy_secondary_text()),
                                    ContextTrayTabLabel,
                                ));
                            });
                        }
                        // Header-right cluster: Objectives · View · collapse (not tab-shaped).
                        tabs.spawn((
                            Node {
                                margin: UiRect::left(Val::Auto),
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                flex_shrink: 0.0,
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            Name::new("context_tray_header_right"),
                        ))
                        .with_children(|right| {
                            right
                                .spawn((
                                    Button,
                                    JewelLamp::new(JewelKind::Terminal, false),
                                    Node {
                                        padding: UiRect::axes(
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                        ),
                                        border_radius: BorderRadius::all(Val::Px(
                                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                                        )),
                                        flex_shrink: 0.0,
                                        ..default()
                                    },
                                    BackgroundColor(Color::NONE),
                                    ObjectivesTrayButton,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new("Objectives"),
                                        TextFont::from_font_size(
                                            crate::gui::style::UiSpacing::TYPE_SMALL,
                                        )
                                        .with_font(font.clone()),
                                        TextColor(palette.bevy_text_muted()),
                                        JewelLabel,
                                    ));
                                });
                            right
                                .spawn((
                                    Button,
                                    JewelLamp::new(JewelKind::SubPhosphor, false),
                                    Node {
                                        padding: UiRect::axes(
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                                            Val::Px(crate::gui::style::UiSpacing::SPACE_XS),
                                        ),
                                        border_radius: BorderRadius::all(Val::Px(
                                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                                        )),
                                        flex_shrink: 0.0,
                                        ..default()
                                    },
                                    BackgroundColor(Color::NONE),
                                    crate::gui::world_presentation_mode::WorldPresentationToggleButton,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new("View"),
                                        TextFont::from_font_size(
                                            crate::gui::style::UiSpacing::TYPE_SMALL,
                                        )
                                        .with_font(font.clone()),
                                        TextColor(palette.bevy_text_muted()),
                                        JewelLabel,
                                        crate::gui::world_presentation_mode::WorldPresentationToggleLabel,
                                    ));
                                });
                            right
                                .spawn((
                                    Button,
                                    Node {
                                        width: Val::Px(CONTEXT_TRAY_TAB_H_PX),
                                        height: Val::Percent(100.0),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        flex_shrink: 0.0,
                                        ..default()
                                    },
                                    BackgroundColor(Color::NONE),
                                    DeprecatedInteraction::default(),
                                    crate::gui::hud::ContextTrayToggleButton,
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new("▲"),
                                        TextFont::from_font_size(
                                            crate::gui::style::UiSpacing::TYPE_BODY,
                                        )
                                        .with_font(font.clone()),
                                        TextColor(palette.bevy_accent_terminal()),
                                        crate::gui::hud::ContextTrayToggleLabel,
                                    ));
                                });
                        });
                    });
                    tray.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(CONTEXT_TRAY_BODY_H_PX),
                            min_height: Val::Px(CONTEXT_TRAY_BODY_H_PX),
                            max_height: Val::Px(CONTEXT_TRAY_BODY_H_PX),
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Stretch,
                            row_gap: Val::Px(4.0),
                            overflow: Overflow::clip(),
                            display: Display::None,
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(palette.bevy_bg_vellum()),
                        Visibility::Hidden,
                        ContextTrayBodyRoot,
                    ))
                    .with_children(|body| {
                        body.spawn((
                            Button,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(6.0),
                                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                flex_shrink: 0.0,
                                display: Display::None,
                                ..default()
                            },
                            BackgroundColor(palette.bevy_hud_panel_fill()),
                            BorderColor::all(palette.bevy_sub_magenta().with_alpha(0.7)),
                            Visibility::Hidden,
                            PetroleumPanelTabRoot,
                            Name::new("petroleum_panel_tab"),
                        ))
                        .with_children(|tab| {
                            tab.spawn((
                                Node {
                                    width: Val::Px(24.0),
                                    height: Val::Px(24.0),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                PetroleumPanelTabIcon,
                                bevy::ui::widget::ImageNode::default(),
                            ));
                            tab.spawn((
                                Text::new("Petroleum"),
                                TextFont::from_font_size(11.0).with_font(font.clone()),
                                TextColor(palette.bevy_secondary_text()),
                                PetroleumPanelTabLabel,
                            ));
                        });
                        // Primary readable body — wraps inside the tray; not pushed below the clip.
                        body.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                flex_grow: 1.0,
                                flex_shrink: 1.0,
                                min_height: Val::Px(18.0),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                            Name::new("context_tray_body_copy"),
                        ))
                        .with_children(|copy| {
                            copy.spawn((
                                Text::new("CONTEXT — select a tab or click ALERTS on ops strip"),
                                TextFont::from_font_size(TRAY_BODY_MONO_PT).with_font(font.clone()),
                                TextColor(palette.bevy_primary_text()),
                                TextLayout::new(Justify::Left, LineBreak::WordOrCharacter),
                                ContextTrayBodyLine,
                            ));
                        });
                        body.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(2.0),
                                overflow: Overflow::clip(),
                                flex_shrink: 0.0,
                                display: Display::None,
                                ..default()
                            },
                            Visibility::Hidden,
                            crate::gui::hud::sim_play_bevy_chrome::ContextTrayPowerRepairList,
                        ));
                    });
                });
            shell.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(8.0 + crate::gui::hud::BUILD_RAIL_W_PX + 12.0),
                    top: Val::Px(40.0),
                    width: Val::Px(220.0),
                    max_height: Val::Px(200.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    ..default()
                },
                BackgroundColor(palette.bevy_bg_vellum()),
                BorderColor::all(palette.bevy_wire_magenta()),
                Visibility::Hidden,
                Pickable::IGNORE,
                ZIndex(980),
                crate::gui::hud::sim_play_bevy_chrome::SimPlayPlantCard,
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new(""),
                    TextFont::from_font_size(11.0).with_font(font.clone()),
                    TextColor(palette.bevy_primary_text()),
                    crate::gui::hud::sim_play_bevy_chrome::SimPlayPlantCardText,
                ));
            });
            shell.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(220.0),
                    max_height: Val::Px(140.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(palette.bevy_bg_vellum()),
                BorderColor::all(palette.bevy_wire_magenta()),
                Visibility::Hidden,
                Pickable::IGNORE,
                ZIndex(990),
                crate::gui::hud::sim_play_bevy_chrome::SimPlayPowerHover,
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new(""),
                    TextFont::from_font_size(11.0).with_font(font.clone()),
                    TextColor(palette.bevy_primary_text()),
                    crate::gui::hud::sim_play_bevy_chrome::SimPlayPowerHoverText,
                ));
            });
        });
}

fn truncate_slot(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max_chars {
        return t.to_string();
    }
    format!("{}…", t.chars().take(max_chars.saturating_sub(1)).collect::<String>())
}

fn update_simulation_narrative_feed_system(
    bus: Option<Res<NarrativeObservationBus>>,
    mut q: Query<&mut Text, With<SimulationNarrativeFeedLine>>,
    mut last_line: Local<String>,
) {
    let Some(bus) = bus.as_ref() else {
        return;
    };
    let tail = bus.format_hud_tail(2);
    let line_display = if tail.is_empty() {
        "STORY — Operational feed idle (routing / theater spikes enqueue lines here).".to_string()
    } else {
        format!("STORY — {tail}")
    };
    if !bus.is_changed() && *last_line == line_display {
        return;
    }
    *last_line = line_display.clone();
    for mut t in &mut q {
        crate::gui::style::widgets::set_text_if_changed(&mut t, line_display.clone());
    }
}

fn update_objectives_hud_line(
    missions: Res<ActiveMissions>,
    theater: Res<OperationalTheaterSummary>,
    mut q: Query<&mut Text, With<ObjectivesHudLine>>,
) {
    let n = missions.missions.len();
    let focus = missions
        .missions
        .first()
        .and_then(|m| {
            m.success_readout_label.clone().or_else(|| {
                m.objectives
                    .first()
                    .map(|o| o.label.clone())
                    .filter(|s| !s.is_empty())
            })
        })
        .unwrap_or_else(|| "—".into());
    let line = format!(
        "> Objectives — msn {} | {} | T0 {:.2} (fac {})",
        n,
        truncate_slot(&focus, 36),
        theater.mean_threat_by_slot[0],
        theater.active_faction_slots,
    );
    for mut t in &mut q {
        crate::gui::style::widgets::set_text_if_changed(&mut t, line.clone());
    }
}

fn sync_command_left_stack_visibility(
    state: Res<CommandLeftStackState>,
    mut q: ParamSet<(
        Query<(&mut Visibility, &mut Node), With<LeftContextStackBody>>,
        Query<(&mut Visibility, &mut Node), With<LeftContextRail>>,
        Query<(&mut Visibility, &mut Node), With<BuildRailRoot>>,
    )>,
) {
    let collapsed = state.collapsed;
    for (mut v, mut node) in q.p0().iter_mut() {
        *v = if collapsed {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        node.display = if collapsed {
            Display::None
        } else {
            Display::Flex
        };
    }
    // Narrative rail retired — always out of layout. Objectives use the tray OBJ button.
    for (mut v, mut node) in q.p1().iter_mut() {
        *v = Visibility::Hidden;
        if node.display != Display::None {
            node.display = Display::None;
        }
    }
    for (mut v, mut node) in q.p2().iter_mut() {
        *v = Visibility::Visible;
        node.display = Display::Flex;
    }
}

fn command_left_stack_rail_interaction(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<LeftContextRail>)>,
    mut state: ResMut<CommandLeftStackState>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            state.collapsed = false;
        }
    }
}

fn left_context_stack_collapse_interaction(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<LeftContextStackCollapse>)>,
    mut state: ResMut<CommandLeftStackState>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            state.collapsed = true;
        }
    }
}

fn command_left_stack_toggle_input(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut left_stack: ResMut<CommandLeftStackState>,
) {
    if keys.just_pressed(bindings.toggle_command_left_stack) {
        left_stack.collapsed = !left_stack.collapsed;
    }
}

fn attach_storage_picking_hooks(
    mut commands: Commands,
    q: Query<Entity, (With<ResourceStorage>, Without<LogisticsPickHookAttached>)>,
) {
    for e in q.iter() {
        commands
            .entity(e)
            .insert((Pickable::default(), LogisticsPickHookAttached))
            .observe(on_logistics_storage_clicked);
    }
}

fn on_logistics_storage_clicked(
    mut click: On<PointerClick>,
    mut focus: ResMut<HudLogisticsFocus>,
    roots: Query<(), With<LogisticsSiteRoot>>,
    members: Query<&LogisticsSiteMember>,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    let entity = click.entity;
    let is_hub = roots.get(entity).is_ok();
    let member_of = members.get(entity).ok();
    let resolved = resolve_logistics_focus_entity(entity, member_of, is_hub);
    focus.tracked_entity = Some(resolved);
    click.propagate(false);
}

fn cycle_logistics_focus_dev(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut focus: ResMut<HudLogisticsFocus>,
    roots: Query<(), With<LogisticsSiteRoot>>,
    members: Query<&LogisticsSiteMember>,
    with_storage: Query<Entity, With<ResourceStorage>>,
) {
    if !keys.just_pressed(bindings.cycle_logistics_focus) {
        return;
    }
    let list: Vec<Entity> = with_storage.iter().collect();
    if list.is_empty() {
        focus.tracked_entity = None;
        return;
    }
    let next_raw = match focus.tracked_entity {
        Some(cur) => match list.iter().position(|e| *e == cur) {
            Some(i) => list[(i + 1) % list.len()],
            None => list[0],
        },
        None => list[0],
    };
    let is_hub = roots.get(next_raw).is_ok();
    let m = members.get(next_raw).ok();
    focus.tracked_entity = Some(resolve_logistics_focus_entity(next_raw, m, is_hub));
}

fn merge_amounts_and_caps(
    entities: &[Entity],
    storage_q: &Query<&ResourceStorage>,
    cap_q: &Query<&ResourceStorageCapacity>,
) -> (HashMap<ResourceType, f32>, HashMap<ResourceType, f32>) {
    let mut amounts: HashMap<ResourceType, f32> = HashMap::new();
    let mut caps: HashMap<ResourceType, f32> = HashMap::new();
    for &e in entities {
        if let Ok(s) = storage_q.get(e) {
            for (&ty, &amt) in &s.amounts {
                *amounts.entry(ty).or_insert(0.0) += amt;
            }
        }
        if let Ok(c) = cap_q.get(e) {
            for (&ty, &mx) in &c.max_amounts {
                if mx > 0.0 {
                    *caps.entry(ty).or_insert(0.0) += mx;
                }
            }
        }
    }
    (amounts, caps)
}

fn update_site_logistics_hud(
    time: Res<Time>,
    mut settings: ResMut<HudAggregateSettings>,
    bindings: Res<InputBindings>,
    focus: Res<HudLogisticsFocus>,
    roots: Query<(), With<LogisticsSiteRoot>>,
    storage_entity_q: Query<Entity, With<ResourceStorage>>,
    storage_q: Query<&ResourceStorage>,
    cap_q: Query<&ResourceStorageCapacity>,
    member_q: Query<(Entity, &LogisticsSiteMember)>,
    producer_q: Query<&ResourceProducer>,
    consumer_q: Query<&ResourceConsumer>,
    mut text_q: Query<&mut Text, With<ResourceDisplay>>,
) {
    settings.accumulator += time.delta_secs();
    if settings.accumulator < settings.summary_interval_secs {
        return;
    }
    settings.accumulator = 0.0;

    let summary = match focus.tracked_entity {
        None => format!(
            "Site logistics — no focus\n({} cycle · {} list · primary-click storage)",
            InputBindings::format_key(bindings.cycle_logistics_focus),
            InputBindings::format_key(bindings.toggle_logistics_targets_panel),
        ),
        Some(hub_or_single) => {
            let is_hub = roots.get(hub_or_single).is_ok();
            let involved = storage_entities_for_focus(
                hub_or_single,
                is_hub,
                &storage_entity_q,
                &member_q,
            );
            if involved.is_empty() {
                format!(
                    "Site logistics — {:?}\n(no ResourceStorage on this focus)",
                    hub_or_single
                )
            } else {
                let (amounts, caps) = merge_amounts_and_caps(&involved, &storage_q, &cap_q);
                let flow_src = if is_hub {
                    hub_or_single
                } else {
                    involved[0]
                };
                let producer = producer_q.get(flow_src).ok();
                let consumer = consumer_q.get(flow_src).ok();
                format_merged_site_panel(
                    hub_or_single,
                    is_hub,
                    &involved,
                    &amounts,
                    &caps,
                    producer,
                    consumer,
                )
            }
        }
    };

    for mut text in text_q.iter_mut() {
        crate::gui::style::widgets::set_text_if_changed(&mut text, summary.clone());
    }
}

pub fn resource_glyph(ty: ResourceType) -> char {
    match ty {
        ResourceType::Wood => 'W',
        ResourceType::Coal => 'K',
        ResourceType::Oil => 'O',
        ResourceType::RareEarth => 'R',
        ResourceType::Metal => 'M',
        ResourceType::Steel => 'S',
        ResourceType::Concrete => 'C',
        ResourceType::Fertilizer => 'F',
        ResourceType::Chemicals => 'H',
        ResourceType::Electronics => 'E',
        ResourceType::Energy => 'N',
        ResourceType::Diesel => 'u',
        ResourceType::Gasoline => 'g',
        ResourceType::JetFuel => 'j',
        ResourceType::Ammunition => 'A',
        ResourceType::WarSupply => 'G',
        ResourceType::Knowledge => 'Q',
        ResourceType::Labour => 'L',
        ResourceType::Food => 'f',
        ResourceType::Water => 'w',
        ResourceType::Paper => 'P',
        ResourceType::Electricity => 'X',
    }
}

fn ascii_bar(stock: f32, denom: f32, width: usize) -> String {
    if denom <= 0.0 || width == 0 {
        return ".".repeat(width);
    }
    let filled = ((stock / denom).clamp(0.0, 1.0) * width as f32).round() as usize;
    let filled = filled.min(width);
    format!("{}{}", "|".repeat(filled), ".".repeat(width - filled))
}

fn flow_suffix(
    ty: ResourceType,
    producer: Option<&ResourceProducer>,
    consumer: Option<&ResourceConsumer>,
) -> String {
    let mut prod = 0.0f32;
    let mut cons = 0.0f32;
    if let Some(p) = producer {
        if p.resource_type == ty {
            prod = p.production_rate * p.efficiency.clamp(0.0, 1.0);
        }
    }
    if let Some(c) = consumer {
        if let Some(r) = c.consumption_rates.get(&ty) {
            cons = *r;
        }
    }
    if prod > 0.001 || cons > 0.001 {
        format!(" +{:.1}/s −{:.1}/s", prod, cons)
    } else {
        String::new()
    }
}

fn format_merged_site_panel(
    focus: Entity,
    is_hub: bool,
    involved: &[Entity],
    amounts: &HashMap<ResourceType, f32>,
    caps: &HashMap<ResourceType, f32>,
    producer: Option<&ResourceProducer>,
    consumer: Option<&ResourceConsumer>,
) -> String {
    let row_max = amounts
        .values()
        .cloned()
        .fold(0.01f32, |a, b| a.max(b));

    let mut pairs: Vec<(ResourceType, f32)> = amounts
        .iter()
        .filter(|(_, v)| **v > 0.001)
        .map(|(k, v)| (*k, *v))
        .collect();
    pairs.sort_by(|a, b| format!("{:?}", a.0).cmp(&format!("{:?}", b.0)));

    let kind = if is_hub { "hub roll-up" } else { "storage" };
    let header = format!(
        "Site {:?} ({kind}) — {} storages\n",
        focus,
        involved.len()
    );
    if pairs.is_empty() {
        return format!("{header}(empty inventory)");
    }

    let lines: Vec<String> = pairs
        .into_iter()
        .map(|(ty, stock)| {
            let g = resource_glyph(ty);
            let cap = caps.get(&ty).copied().unwrap_or(0.0);
            let denom = if cap > 0.001 {
                cap
            } else {
                row_max
            };
            let bar = ascii_bar(stock, denom, 8);
            let flows = flow_suffix(ty, producer, consumer);
            let tag = resource_category_tag(ty);
            let cap_hint = if cap > 0.001 {
                format!("/{:.0}", cap)
            } else {
                String::new()
            };
            format!(
                "[{}] {} {:>8.1}{}{} · {}",
                g,
                bar,
                stock,
                cap_hint,
                if flows.is_empty() { String::new() } else { flows },
                tag,
            )
        })
        .collect();

    format!("{}{}", header, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_respects_capacity_denominator() {
        let b = ascii_bar(50.0, 100.0, 8);
        assert_eq!(b, "||||....");
    }

    #[test]
    fn simulation_map_viewport_contains_cursor_respects_valid_and_aabb() {
        let vp = SimulationMapViewport {
            valid: true,
            min: Vec2::new(10.0, 20.0),
            max: Vec2::new(100.0, 200.0),
            ..Default::default()
        };
        assert!(vp.contains_cursor(Vec2::new(50.0, 50.0)));
        assert!(!vp.contains_cursor(Vec2::new(5.0, 50.0)));
        let inv = SimulationMapViewport::default();
        assert!(!inv.contains_cursor(Vec2::ZERO));
    }

    /// MINIMAP-WIDGET-IMPL-001 guard — the GPU minimap host spawns its chrome children (title bar,
    /// title text, overlay hint, resize grip, GPU image) under `MinimapChromeRoot`. Pre-fix the root
    /// was bare (one image child only), so the panel rendered frameless / undraggable.
    #[test]
    fn minimap_chrome_spawns_title_bar_grip_and_image_under_root() {
        use bevy::ecs::hierarchy::ChildOf;

        let mut app = App::new();
        app.insert_resource(InputBindings::default())
            .insert_resource(UiPalette::default())
            .insert_resource(CmdUiMonoFont(Handle::<Font>::default()))
            .add_systems(Update, spawn_simulation_command_shell);
        app.update();

        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<MinimapChromeRoot>>()
            .iter(world)
            .next()
            .expect("minimap chrome root spawned");

        // All chrome children must be parented under the chrome root.
        let child_of_root = |world: &mut World, e: Entity| -> bool {
            world.get::<ChildOf>(e).map(|c| c.parent()) == Some(root)
        };

        let title_bar = world
            .query_filtered::<Entity, With<MinimapChromeTitleBar>>()
            .iter(world)
            .next()
            .expect("title bar spawned");
        assert!(child_of_root(world, title_bar), "title bar under chrome root");

        let image = world
            .query_filtered::<Entity, With<MinimapGpuImageNode>>()
            .iter(world)
            .next()
            .expect("gpu image node spawned");
        let clip = world
            .query_filtered::<Entity, With<crate::gui::hud::minimap_window::MinimapBodyClip>>()
            .iter(world)
            .next()
            .expect("body clip spawned");
        assert!(child_of_root(world, clip), "body clip under chrome root");
        assert_eq!(world.get::<ChildOf>(image).map(|c| c.parent()), Some(clip), "gpu image inside body clip");

        // Title text + the three title buttons live inside the title bar.
        assert_eq!(
            world
                .query_filtered::<Entity, With<MinimapChromeTitleText>>()
                .iter(world)
                .count(),
            1,
            "title caption text spawned"
        );
        assert_eq!(
            world
                .query_filtered::<Entity, With<crate::gui::hud::MinimapTitleButton>>()
                .iter(world)
                .count(),
            3,
            "fit / minimize / close buttons spawned"
        );
    }

    #[test]
    fn flow_shows_producer_and_consumer() {
        use std::collections::HashMap;
        let p = ResourceProducer {
            resource_type: ResourceType::Wood,
            production_rate: 10.0,
            max_production_rate: 10.0,
            energy_consumption: 0.0,
            efficiency: 1.0,
        };
        let mut rates = HashMap::new();
        rates.insert(ResourceType::Wood, 3.0);
        let c = ResourceConsumer {
            resource_types: vec![ResourceType::Wood],
            consumption_rates: rates,
            required_amounts: HashMap::new(),
        };
        let s = flow_suffix(ResourceType::Wood, Some(&p), Some(&c));
        assert!(s.contains("10.0"));
        assert!(s.contains("3.0"));
    }
}
