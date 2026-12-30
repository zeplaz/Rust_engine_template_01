//! **HUD-NAT-002** — Bevy road + power tool sheets (sim). Gates egui Area draws off.
//!
//! Both sheets are spawned once on entering Simulation and updated in place: values,
//! toggle state, selection and Build enablement never respawn the panel. Sheet heights stay
//! inside `ROAD_TOOL_SHEET_BLOCK_H_PX` / `POWER_TOOL_SHEET_BLOCK_H_PX` (pointer-gate rects).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;

use crate::construction::{
    commit_power_line_to_utility_graph_with_works, corridor_tool_kind,
    enqueue_road_upgrade, ActiveBuildTool, ActivePowerLinePlacement, ActiveRoadPlacement,
    BuildStripState, BuildTool, ConstructionPlanQueue, CorridorLinkBook,
    CorridorLinkCommand, CorridorNetwork, PowerLineRoutingMode, RailType,
    RoadSnapSettings, RoadToolPopupState, ToolContext,
};
use crate::engine::states::BaseState;
use crate::gui::hud::power_hud_icon_atlas::{PowerHudDrawnIcon, PowerHudIconId};
use crate::gui::hud::sim_hud_copy::{
    ROAD_SHEET_BUILD, ROAD_SHEET_CANCEL, ROAD_SHEET_HINT_INPUT, ROAD_SHEET_UPGRADE,
};
use crate::gui::hud::sim_power_tool_sheet::{SimPowerToolSheetState, POWER_TOOL_SHEET_W_PX};
use crate::gui::hud::works_yard_controls::{press_yard_control, RoadSheetYardText, YardControl};
use crate::gui::hud::sim_road_tool_sheet::{SimRoadToolSheetState, ROAD_TOOL_SHEET_W_PX};
use crate::gui::hud::build_rail::build_rail_slot_anchor_xy;
use crate::gui::style::widgets::{
    panel_bundle, spawn_button, spawn_button_with, spawn_header, spawn_label_row, spawn_note,
    spawn_toggle, ui_button_fired, ToggleState, UiButton, UiButtonVariant, UiKit, UiTooltip, GAP,
    ROW_H, SECTION_GAP,
};
use crate::gui::style::CmdUiMonoFont;
use crate::gui::UiPalette;
use crate::infrastructure::utility::graph::{UtilityGraph, UtilityNetworkSnapshotResource};
use crate::infrastructure::VoltageClass;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

pub const SIM_ROAD_POWER_SHEETS_USE_BEVY: bool = true;

#[derive(Component)]
pub struct SimRoadSheetRoot;

#[derive(Component)]
pub struct SimRoadSheetTitle;

/// Value text of one road-sheet stats row.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum SimSheetStat {
    Points,
    Valid,
    Cost,
    /// Corridor tool: why a stretch is blocked / which works it needs.
    Notes,
    /// Corridor tool: bridge type (T cycles) and its material bill.
    Bridge,
    /// Corridor tool: the whole works bill (taken from the nearest stocked site).
    Bill,
    /// PLAN-CORRIDOR-LINK-INTENT: open link gaps / retry status.
    LinkGaps,
}

/// Road sheet: re-queue assist for the player's open link intents.
#[derive(Component)]
pub struct SimRoadSheetRetryLink;

#[derive(Component)]
pub struct SimRoadSheetBuild;

/// Road sheet: one row of the line-type list.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct SimRoadSheetType(pub BuildTool);

/// Road sheet: fold / unfold the line-type list.
#[derive(Component)]
pub struct SimRoadSheetTypesToggle;

/// Road sheet: the line-type list container.
#[derive(Component)]
pub struct SimRoadSheetTypeList;

/// Line types the sheet lists (same set the build catalog offered).
const LINE_TYPES: [(BuildTool, &str); 7] = [
    (BuildTool::Road(crate::infrastructure::RoadTier::Dirt), "Dirt road · 35 km/h"),
    (BuildTool::Road(crate::infrastructure::RoadTier::Gravel), "Gravel road · 55 km/h"),
    (BuildTool::Road(crate::infrastructure::RoadTier::Paved), "Paved road · 80 km/h"),
    (BuildTool::Road(crate::infrastructure::RoadTier::Concrete), "Concrete road · 90 km/h"),
    (BuildTool::Road(crate::infrastructure::RoadTier::Motorway), "Motorway · 110 km/h, ramps only"),
    (BuildTool::Rail(RailType::Standard), "Railway · standard gauge"),
    (BuildTool::Lot, "Truck lot · drag a box"),
];

/// Clicks on the line-type list and its fold toggle.
pub fn sim_road_sheet_type_actions(
    mut tool: ResMut<ActiveBuildTool>,
    mut sheet: ResMut<SimRoadToolSheetState>,
    types: Query<(&DeprecatedInteraction, &UiButton, &SimRoadSheetType), Changed<DeprecatedInteraction>>,
    toggle: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<SimRoadSheetTypesToggle>)>,
) {
    for (i, b, t) in &types {
        if ui_button_fired(i, b) && tool.tool != t.0 {
            tool.clear_building_intent();
            tool.tool = t.0;
        }
    }
    for (i, b) in &toggle {
        if ui_button_fired(i, b) {
            sheet.types_open = !sheet.types_open;
        }
    }
}

/// Line-type list: folded or not, the armed type highlighted.
pub fn sync_sim_road_sheet_type_list(
    tool: Res<ActiveBuildTool>,
    sheet: Res<SimRoadToolSheetState>,
    mut list: Query<&mut Node, With<SimRoadSheetTypeList>>,
    mut rows: Query<(&SimRoadSheetType, &mut UiButton)>,
    mut toggle: Query<&mut ToggleState, With<SimRoadSheetTypesToggle>>,
) {
    let want = if sheet.types_open { Display::Flex } else { Display::None };
    for mut n in &mut list {
        if n.display != want {
            n.display = want;
        }
    }
    for (t, mut b) in &mut rows {
        let sel = t.0 == tool.tool;
        if b.selected != sel {
            b.selected = sel;
        }
    }
    for mut s in &mut toggle {
        if s.0 != sheet.types_open {
            s.0 = sheet.types_open;
        }
    }
}

#[derive(Component)]
pub struct SimRoadSheetCancel;

#[derive(Component)]
pub struct SimRoadSheetUpgrade;

#[derive(Component)]
pub struct SimRoadSheetToggleGrid;

#[derive(Component)]
pub struct SimRoadSheetToggleNode;

#[derive(Component)]
pub struct SimPowerSheetRoot;

#[derive(Component)]
pub struct SimPowerSheetTitle;

#[derive(Component)]
pub struct SimPowerSheetBuild;

#[derive(Component)]
pub struct SimPowerSheetCancel;

#[derive(Component, Clone, Copy)]
pub struct SimPowerVoltagePick(pub VoltageClass);

#[derive(Component, Clone, Copy)]
pub struct SimPowerModePick(pub PowerLineRoutingMode);

/// Value text of a power-sheet stats row (shares [`SimSheetStat`] kinds).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct SimPowerStat(pub SimSheetStat);

#[must_use]
pub fn sim_road_power_sheets_native_wired() -> bool {
    SIM_ROAD_POWER_SHEETS_USE_BEVY
}

/// Icon + label button used by the power sheet (mode / voltage picks).
fn spawn_sheet_button_with_icon(
    parent: &mut bevy::ecs::hierarchy::ChildSpawnerCommands<'_>,
    kit: &UiKit,
    icon: PowerHudIconId,
    label: &str,
    tooltip: &str,
    marker: impl Bundle,
) {
    spawn_button_with(parent, kit, label, UiButton::default(), marker, |b| {
        b.spawn((
            Node {
                width: Val::Px(16.0),
                height: Val::Px(16.0),
                flex_shrink: 0.0,
                ..default()
            },
            PowerHudDrawnIcon(icon),
            bevy::ui::widget::ImageNode::default(),
        ));
    })
    .insert((
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_height: Val::Px(ROW_H + 4.0),
            padding: UiRect::axes(Val::Px(GAP), Val::Px(GAP)),
            border: UiRect::all(Val::Px(1.0)),
            column_gap: Val::Px(GAP),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_direction: FlexDirection::Row,
            ..default()
        },
        UiTooltip(tooltip.to_string()),
    ));
}

fn grow_node(min_h: f32) -> Node {
    Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_height: Val::Px(min_h),
        padding: UiRect::axes(Val::Px(SECTION_GAP), Val::Px(GAP)),
        border: UiRect::all(Val::Px(1.0)),
        column_gap: Val::Px(SECTION_GAP),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn row_node() -> Node {
    Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        column_gap: Val::Px(GAP),
        ..default()
    }
}

pub fn spawn_sim_road_power_sheets_bevy(
    mut commands: Commands,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let kit = UiKit::new(&palette, mono.0.clone());

    commands
        .spawn((
            panel_bundle(
                &palette,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(ROAD_TOOL_SHEET_W_PX),
                    ..default()
                },
            ),
            Visibility::Hidden,
            ZIndex(945),
            SimRoadSheetRoot,
            crate::gui::hud::panel_drag::HudPanelDrag::default(),
            Name::new("sim_road_sheet_bevy"),
        ))
        .with_children(|root| {
            spawn_header(root, &kit, "Road", SimRoadSheetTitle, None::<()>);
            // Line type: a compact list that folds up (the Roads / Rail rail buttons open only this
            // sheet; the big build catalog is not used for lines).
            spawn_toggle(root, &kit, "Types", true, SimRoadSheetTypesToggle)
                .insert(UiTooltip("Show or hide the road / rail type list".into()));
            root.spawn((
                Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(2.0), ..default() },
                SimRoadSheetTypeList,
            ))
            .with_children(|list| {
                for (choice, label) in LINE_TYPES {
                    spawn_button(list, &kit, label, UiButton::default(), SimRoadSheetType(choice))
                        .insert(Node {
                            width: Val::Percent(100.0),
                            min_height: Val::Px(ROW_H - 4.0),
                            padding: UiRect::axes(Val::Px(GAP * 2.0), Val::Px(1.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            justify_content: JustifyContent::FlexStart,
                            align_items: AlignItems::Center,
                            ..default()
                        });
                }
            });
            spawn_label_row(root, &kit, "Length", "0 m", SimSheetStat::Points);
            spawn_label_row(root, &kit, "Ok / works / blocked", "0 / 0 / 0", SimSheetStat::Valid);
            spawn_label_row(root, &kit, "Truck trip", "-", SimSheetStat::Cost);
            spawn_label_row(root, &kit, "Bridge", "-", SimSheetStat::Bridge);
            spawn_label_row(root, &kit, "Materials", "-", SimSheetStat::Bill);
            spawn_label_row(root, &kit, "Drop-off yard", "size: auto", RoadSheetYardText);
            root.spawn(row_node()).with_children(|row| {
                spawn_button(row, &kit, "Yard size", UiButton::default(), YardControl::LineSize)
                    .insert(grow_node(ROW_H))
                    .insert(UiTooltip("Auto, small, medium or large. A larger yard unloads more trucks at once".into()))
                    .observe(press_yard_control);
                spawn_button(row, &kit, "Place yard", UiButton::default().disabled(true), YardControl::LinePlace)
                    .insert(grow_node(ROW_H))
                    .insert(UiTooltip("Click the ground where trucks should unload. Press again for auto".into()))
                    .observe(press_yard_control);
            });
            spawn_label_row(root, &kit, "Notes", "", SimSheetStat::Notes);
            spawn_label_row(root, &kit, "Link gaps", "links ok", SimSheetStat::LinkGaps);
            root.spawn(row_node()).with_children(|row| {
                spawn_toggle(row, &kit, "Grid snap", true, SimRoadSheetToggleGrid)
                    .insert(grow_node(ROW_H));
                spawn_toggle(row, &kit, "Node snap", true, SimRoadSheetToggleNode)
                    .insert(grow_node(ROW_H));
            });
            spawn_note(root, &kit, ROAD_SHEET_HINT_INPUT, true, ());
            root.spawn(row_node()).with_children(|row| {
                spawn_button(
                    row,
                    &kit,
                    ROAD_SHEET_BUILD,
                    UiButton::new(UiButtonVariant::Primary).disabled(true),
                    SimRoadSheetBuild,
                )
                .insert(grow_node(ROW_H))
                .insert(UiTooltip("Queue the valid segments for construction".into()));
                spawn_button(row, &kit, ROAD_SHEET_CANCEL, UiButton::default(), SimRoadSheetCancel)
                    .insert(grow_node(ROW_H))
                    .insert(UiTooltip("Clear the path being drawn".into()));
                spawn_button(row, &kit, "Upgrade", UiButton::default(), SimRoadSheetUpgrade)
                    .insert(grow_node(ROW_H))
                    .insert(UiTooltip(ROAD_SHEET_UPGRADE.into()));
                spawn_button(row, &kit, "Retry link", UiButton::default(), SimRoadSheetRetryLink)
                    .insert(grow_node(ROW_H))
                    .insert(UiTooltip(
                        "Re-run route assist for open link gaps (Blocked stretches stay blocked until a path winds)".into(),
                    ));
            });
        });

    commands
        .spawn((
            panel_bundle(
                &palette,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(POWER_TOOL_SHEET_W_PX),
                    ..default()
                },
            ),
            Visibility::Hidden,
            ZIndex(946),
            SimPowerSheetRoot,
            crate::gui::hud::panel_drag::HudPanelDrag::default(),
            Name::new("sim_power_sheet_bevy"),
        ))
        .with_children(|root| {
            spawn_header(root, &kit, "Power line", SimPowerSheetTitle, None::<()>);
            root.spawn(row_node()).with_children(|row| {
                for (mode, label, tip) in [
                    (PowerLineRoutingMode::Curved, "Curved", "Smooth curved routing"),
                    (PowerLineRoutingMode::Orthogonal90, "90°", "Orthogonal routing, grid snapped"),
                ] {
                    spawn_sheet_button_with_icon(
                        row,
                        &kit,
                        PowerHudIconId::for_routing_mode(mode),
                        label,
                        tip,
                        SimPowerModePick(mode),
                    );
                }
            });
            root.spawn(row_node()).with_children(|row| {
                for (v, label, tip) in [
                    (VoltageClass::Low, "Low", "Distribution"),
                    (VoltageClass::Medium, "Medium", "Medium voltage"),
                    (VoltageClass::High, "High", "Transmission"),
                ] {
                    spawn_sheet_button_with_icon(
                        row,
                        &kit,
                        PowerHudIconId::for_voltage(v),
                        label,
                        tip,
                        SimPowerVoltagePick(v),
                    );
                }
            });
            spawn_label_row(root, &kit, "Control points", "0", SimPowerStat(SimSheetStat::Points));
            spawn_label_row(root, &kit, "Valid segments", "0 of 0", SimPowerStat(SimSheetStat::Valid));
            spawn_label_row(root, &kit, "Est. cost", "0", SimPowerStat(SimSheetStat::Cost));
            spawn_label_row(root, &kit, "Path", "click · Enter to finish", SimPowerStat(SimSheetStat::Notes));
            root.spawn(row_node()).with_children(|row| {
                spawn_button(
                    row,
                    &kit,
                    "Build line",
                    UiButton::new(UiButtonVariant::Primary).disabled(true),
                    SimPowerSheetBuild,
                )
                .insert(grow_node(ROW_H));
                spawn_button(row, &kit, "Cancel", UiButton::default(), SimPowerSheetCancel)
                    .insert(grow_node(ROW_H));
            });
        });
}

fn set_text(text: &mut Text, next: &str) {
    if text.0 != next {
        text.0 = next.to_string();
    }
}

pub fn sync_sim_road_sheet_bevy(
    base: Res<State<BaseState>>,
    (strip, picker): (Res<BuildStripState>, Res<crate::gui::hud::sim_build_picker_sheet::SimBuildPickerState>),
    tool: Res<ActiveBuildTool>,
    mut road_sheet: ResMut<SimRoadToolSheetState>,
    placement: Res<ActiveRoadPlacement>,
    snap: Res<RoadSnapSettings>,
    links: Res<CorridorLinkBook>,
    left_stack: Res<crate::gui::CommandLeftStackState>,
    mut root_q: Query<(&mut Node, &mut Visibility, Option<&crate::gui::hud::panel_drag::HudPanelDrag>), With<SimRoadSheetRoot>>,
    mut title_q: Query<&mut Text, (With<SimRoadSheetTitle>, Without<SimSheetStat>)>,
    mut stats_q: Query<(&SimSheetStat, &mut Text), Without<SimRoadSheetTitle>>,
    mut grid_q: Query<&mut ToggleState, (With<SimRoadSheetToggleGrid>, Without<SimRoadSheetToggleNode>)>,
    mut node_q: Query<&mut ToggleState, (With<SimRoadSheetToggleNode>, Without<SimRoadSheetToggleGrid>)>,
    mut build_q: Query<&mut UiButton, With<SimRoadSheetBuild>>,
) {
    road_sheet.sync_from_tool(tool.as_ref());
    let Ok((mut node, mut vis, drag)) = root_q.single_mut() else {
        return;
    };
    let show = SIM_ROAD_POWER_SHEETS_USE_BEVY
        && matches!(base.get(), BaseState::Simulation)
        && road_sheet.open
        && crate::construction::corridor_tool_kind(tool.tool).is_some();
    let want_vis = if show { Visibility::Visible } else { Visibility::Hidden };
    if *vis != want_vis {
        *vis = want_vis;
    }
    // A hidden sheet keeps no rect (the pointer gate tests real rects).
    let want_display = if show { Display::Flex } else { Display::None };
    if node.display != want_display {
        node.display = want_display;
    }
    if !show {
        return;
    }
    let slot = match strip.active {
        ToolContext::Rail => ToolContext::Rail,
        _ => ToolContext::Roads,
    };
    let anchor = crate::gui::hud::panel_drag::HudPanelDrag::place(build_rail_slot_anchor_xy(slot, left_stack.collapsed), drag);
    // Beside the build picker when it is open (both anchor at the same rail slot).
    // (Once the player has moved the sheet, it stays where they put it.)
    let _ = &picker;
    let left = anchor.x;
    if node.left != Val::Px(left) {
        node.left = Val::Px(left);
    }
    if node.top != Val::Px(anchor.y) {
        node.top = Val::Px(anchor.y);
    }

    let title = match tool.tool {
        BuildTool::Road(tier) => tier.label(),
        BuildTool::Rail(RailType::Standard) => "Rail - Standard",
        BuildTool::Firebreak => "Firebreak",
        BuildTool::Lot => "Truck lot",
        _ => "Road",
    };
    for mut t in &mut title_q {
        set_text(&mut t, title);
    }
    let valid = placement.checks.iter().filter(|c| c.verdict.buildable()).count();
    for (stat, mut t) in &mut stats_q {
        let next = match stat {
            SimSheetStat::Points => format!("{:.0} m", placement.summary.length_m),
            SimSheetStat::Valid => {
                let j = placement.summary.junction_count;
                if j > 0 {
                    format!(
                        "{} / {} / {} · j{}",
                        placement.summary.stretches_ok,
                        placement.summary.stretches_works,
                        placement.summary.stretches_blocked,
                        j
                    )
                } else {
                    format!(
                        "{} / {} / {}",
                        placement.summary.stretches_ok,
                        placement.summary.stretches_works,
                        placement.summary.stretches_blocked
                    )
                }
            }
            SimSheetStat::Cost => {
                if placement.summary.trip_s > 0.0 {
                    format!("{:.0} s", placement.summary.trip_s)
                } else {
                    "-".to_string()
                }
            }
            SimSheetStat::Bridge => match placement.summary.bridge {
                Some((t, n)) => {
                    let pick = if n > 1 { format!(" (T: {n} types fit)") } else { String::new() };
                    format!("{}{pick}\n{}", t.label(), placement.summary.materials_line())
                }
                None => "-".to_string(),
            },
            SimSheetStat::Bill => placement.summary.bill_line(),
            SimSheetStat::Notes => placement.summary.notes.join("\n"),
            SimSheetStat::LinkGaps => links.primary_gap_line(),
        };
        set_text(&mut t, &next);
    }
    for mut s in &mut grid_q {
        if s.0 != snap.grid_snap {
            s.0 = snap.grid_snap;
        }
    }
    for mut s in &mut node_q {
        if s.0 != snap.node_snap {
            s.0 = snap.node_snap;
        }
    }
    for mut b in &mut build_q {
        if b.disabled != (valid == 0) {
            b.disabled = valid == 0;
        }
    }
}

pub fn sync_sim_power_sheet_bevy(
    base: Res<State<BaseState>>,
    tool: Res<ActiveBuildTool>,
    mut power_sheet: ResMut<SimPowerToolSheetState>,
    placement: Res<ActivePowerLinePlacement>,
    left_stack: Res<crate::gui::CommandLeftStackState>,
    mut root_q: Query<(&mut Node, &mut Visibility, Option<&crate::gui::hud::panel_drag::HudPanelDrag>), With<SimPowerSheetRoot>>,
    mut title_q: Query<&mut Text, (With<SimPowerSheetTitle>, Without<SimPowerStat>)>,
    mut stats_q: Query<(&SimPowerStat, &mut Text), Without<SimPowerSheetTitle>>,
    mut voltage_btns: Query<(&SimPowerVoltagePick, &mut UiButton), Without<SimPowerModePick>>,
    mut mode_btns: Query<(&SimPowerModePick, &mut UiButton), Without<SimPowerVoltagePick>>,
    mut build_q: Query<&mut UiButton, (With<SimPowerSheetBuild>, Without<SimPowerVoltagePick>, Without<SimPowerModePick>)>,
) {
    power_sheet.sync_from_tool(tool.as_ref());
    let Ok((mut node, mut vis, drag)) = root_q.single_mut() else {
        return;
    };
    let show = SIM_ROAD_POWER_SHEETS_USE_BEVY
        && matches!(base.get(), BaseState::Simulation)
        && power_sheet.open
        && matches!(tool.tool, BuildTool::PowerLine(_));
    let want_vis = if show { Visibility::Visible } else { Visibility::Hidden };
    if *vis != want_vis {
        *vis = want_vis;
    }
    if !show {
        return;
    }
    let anchor = crate::gui::hud::panel_drag::HudPanelDrag::place(build_rail_slot_anchor_xy(ToolContext::Utilities, left_stack.collapsed), drag);
    if node.left != Val::Px(anchor.x) {
        node.left = Val::Px(anchor.x);
    }
    if node.top != Val::Px(anchor.y) {
        node.top = Val::Px(anchor.y);
    }

    let active = match tool.tool {
        BuildTool::PowerLine(v) => v,
        _ => VoltageClass::Low,
    };
    let title = match active {
        VoltageClass::Low => "Power line - Distribution",
        VoltageClass::Medium => "Power line - Medium",
        VoltageClass::High => "Power line - Transmission",
    };
    for mut t in &mut title_q {
        set_text(&mut t, title);
    }
    let summary = placement.path_summary();
    let valid = placement.generated_segments.iter().filter(|s| s.valid).count();
    let total = placement.generated_segments.len();
    for (stat, mut t) in &mut stats_q {
        let next = match stat.0 {
            SimSheetStat::Points => {
                if summary.poles > 0 {
                    format!("{} pts · {} poles", placement.control_points.len(), summary.poles)
                } else {
                    placement.control_points.len().to_string()
                }
            }
            SimSheetStat::Valid => format!("{valid} of {total} · {}", summary.voltage_label),
            SimSheetStat::Cost => {
                if summary.cost_steel > 0 {
                    format!("Steel {}", summary.cost_steel)
                } else {
                    "—".into()
                }
            }
            SimSheetStat::Notes => summary.notes.clone(),
            SimSheetStat::Bridge | SimSheetStat::Bill | SimSheetStat::LinkGaps => String::new(),
        };
        set_text(&mut t, &next);
    }
    for (pick, mut b) in &mut voltage_btns {
        let sel = pick.0 == active;
        if b.selected != sel {
            b.selected = sel;
        }
    }
    for (pick, mut b) in &mut mode_btns {
        let sel = pick.0 == placement.routing_mode;
        if b.selected != sel {
            b.selected = sel;
        }
    }
    for mut b in &mut build_q {
        if b.disabled != (valid == 0) {
            b.disabled = valid == 0;
        }
    }
}

/// Sheet button interaction queries for the sim road sheet.
#[derive(SystemParam)]
pub struct SimRoadSheetButtonQueries<'w, 's> {
    build_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetBuild>),
    >,
    cancel_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetCancel>),
    >,
    upgrade_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetUpgrade>),
    >,
    retry_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetRetryLink>),
    >,
    grid_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetToggleGrid>),
    >,
    node_q: Query<
        'w,
        's,
        (&'static DeprecatedInteraction, &'static UiButton),
        (Changed<DeprecatedInteraction>, With<SimRoadSheetToggleNode>),
    >,
}

/// Placement and snap writers for sim road sheet actions.
#[derive(SystemParam)]
pub struct SimRoadSheetActionWriters<'w> {
    placement: ResMut<'w, ActiveRoadPlacement>,
    queue: ResMut<'w, ConstructionPlanQueue>,
    popup: ResMut<'w, RoadToolPopupState>,
    snap: ResMut<'w, RoadSnapSettings>,
    links: MessageWriter<'w, CorridorLinkCommand>,
}

/// Road network / params / tool reads for sim road sheet actions.
#[derive(SystemParam)]
pub struct SimRoadSheetActionReads<'w> {
    roads: Res<'w, CorridorNetwork>,
    params: Res<'w, WorldGenParams>,
    tool: Res<'w, ActiveBuildTool>,
}

pub fn sim_road_sheet_actions(
    buttons: SimRoadSheetButtonQueries,
    writers: SimRoadSheetActionWriters,
    reads: SimRoadSheetActionReads,
) {
    let SimRoadSheetButtonQueries {
        build_q,
        cancel_q,
        upgrade_q,
        retry_q,
        grid_q,
        node_q,
    } = buttons;
    let SimRoadSheetActionWriters {
        mut placement,
        mut queue,
        mut popup,
        mut snap,
        mut links,
    } = writers;
    let SimRoadSheetActionReads {
        roads,
        params,
        tool,
    } = reads;

    for (i, b) in &build_q {
        if ui_button_fired(i, b) && corridor_tool_kind(tool.tool).is_some() {
            placement.request_finish();
        }
    }
    for (i, b) in &retry_q {
        if ui_button_fired(i, b) {
            // The link book's owner re-opens the player's intents and retries next tick.
            links.write(CorridorLinkCommand::Retry { owner_slot: 0 });
        }
    }
    for (i, b) in &cancel_q {
        if ui_button_fired(i, b) {
            placement.clear_path();
            popup.cancel_requested = true;
        }
    }
    for (i, b) in &upgrade_q {
        if ui_button_fired(i, b) {
            // The rubber-band cursor freezes where the pointer left the map.
            if let Some(world) = placement.cursor {
                enqueue_road_upgrade(
                    world,
                    roads.as_ref(),
                    queue.as_mut(),
                    placement.as_mut(),
                    params.as_ref(),
                );
            }
        }
    }
    for (i, b) in &grid_q {
        if ui_button_fired(i, b) {
            snap.grid_snap = !snap.grid_snap;
        }
    }
    for (i, b) in &node_q {
        if ui_button_fired(i, b) {
            snap.node_snap = !snap.node_snap;
        }
    }
}

pub fn sim_power_sheet_actions(
    build_q: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<SimPowerSheetBuild>)>,
    cancel_q: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<SimPowerSheetCancel>)>,
    voltage_q: Query<(&DeprecatedInteraction, &UiButton, &SimPowerVoltagePick), Changed<DeprecatedInteraction>>,
    mode_q: Query<(&DeprecatedInteraction, &UiButton, &SimPowerModePick), Changed<DeprecatedInteraction>>,
    mut tool: ResMut<ActiveBuildTool>,
    mut placement: ResMut<ActivePowerLinePlacement>,
    mut snap_res: ResMut<UtilityNetworkSnapshotResource>,
    mut graph: ResMut<UtilityGraph>,
    mut works: ResMut<crate::construction::PowerLineWorksBook>,
) {
    for (i, b, pick) in &voltage_q {
        if ui_button_fired(i, b) {
            placement.voltage = pick.0;
            tool.tool = BuildTool::PowerLine(pick.0);
        }
    }
    for (i, b, pick) in &mode_q {
        if ui_button_fired(i, b) {
            placement.routing_mode = pick.0;
            placement.grid_snap = pick.0 == PowerLineRoutingMode::Orthogonal90;
        }
    }
    for (i, b) in &build_q {
        if ui_button_fired(i, b) {
            let voltage = placement.voltage;
            commit_power_line_to_utility_graph_with_works(
                placement.as_mut(),
                &mut snap_res.0,
                graph.as_mut(),
                Some(works.as_mut()),
                voltage,
            );
        }
    }
    for (i, b) in &cancel_q {
        if ui_button_fired(i, b) {
            placement.clear_path();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::style::widgets::test_support::init_ok;

    #[test]
    fn sheets_spawn_cleanly() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(crate::gui::UiPalette::default());
        world.insert_resource(crate::gui::style::CmdUiMonoFont(Handle::default()));
        world.run_system_once(spawn_sim_road_power_sheets_bevy).expect("spawn");
    }

    #[test]
    fn sheet_systems_have_disjoint_queries() {
        init_ok(sync_sim_road_sheet_bevy);
        init_ok(sync_sim_power_sheet_bevy);
        init_ok(sim_road_sheet_actions);
        init_ok(sim_power_sheet_actions);
    }

    #[test]
    fn hud_nat_005_tool_hints_off_in_sim() {
        assert!(!crate::construction::TOOL_HINTS_DRAW_IN_SIM);
        assert!(!crate::gui::hud::sim_hud_copy::TRAY_PEEK_MODIFIERS.is_empty());
    }

    #[test]
    fn hud_nat_003_tray_build_bevy_flag() {
        assert!(crate::gui::hud::context_tray_build_egui::CONTEXT_TRAY_BUILD_USE_BEVY);
    }
}

/// Road and power line-tool sheets (Bevy UI).
pub struct LineToolSheetsPlugin;

impl Plugin for LineToolSheetsPlugin {
    fn build(&self, app: &mut App) {
        use crate::gui::hud::panel_drag::drag_hud_panels_system;
        app.init_resource::<crate::gui::hud::sim_road_tool_sheet::SimRoadToolSheetState>()
            .init_resource::<crate::gui::hud::sim_power_tool_sheet::SimPowerToolSheetState>()
            .add_systems(
                Update,
                (
                    sync_sim_road_sheet_bevy.after(drag_hud_panels_system),
                    sync_sim_power_sheet_bevy.after(drag_hud_panels_system),
                    sim_road_sheet_actions,
                    sim_road_sheet_type_actions,
                    sync_sim_road_sheet_type_list.after(sim_road_sheet_type_actions),
                    sim_power_sheet_actions,
                )
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            );
    }
}
