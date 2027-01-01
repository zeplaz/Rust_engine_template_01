//! Play HUD (Bevy UI): ops strip, context tray, build rail, minimap window, picker and line-tool
//! sheets, cards and the pointer gate. [`SimHudPlugin`] registers the sim-session widgets.

pub mod dock_shell;
pub mod panel_state;
pub mod live_data;
pub mod shell_diagnostics;
pub mod shell_persistence;
pub mod layout_store;
pub mod pending_hud_layout_commit;
pub mod hud_ui_scale;
pub mod hud_chrome;
pub mod sim_play_bevy_chrome;
pub mod shell_framework;
pub mod plant_info_card;
pub mod plot_editor;
pub mod site_map_pick;
pub mod repair_card_section;
pub mod repair_window;
pub mod emergency_panel;
pub mod lamp_tool;
pub mod road_info_card;
pub mod power_line_card;
pub mod ruin_card;
pub mod vehicle_info_card;
pub mod road_depot_row;
pub mod yard_search_card;
pub mod yard_card_section;
pub mod ground_job_card_section;
pub mod site_priority_card_section;
pub mod refinery_ops_card;
pub mod tank_product_rows;
pub mod sim_hud_esc_cascade;
pub mod minimap_topology_legend;
pub mod tool_help;
pub mod validation_feedback;
pub mod viewport_rect_sanity;
pub mod simulation_session;
pub mod simulation_pointer_gate;
pub mod minimap_bevy_interaction;
pub mod viewport_authority_debug;
pub mod icon_atlas;
pub mod power_hud_icon_atlas;
pub mod plant_focus_card;
pub mod dam_ops_card;
pub mod minimap_window;
pub mod minimap_markers;
pub mod build_rail;
pub mod context_tray;
pub mod event_log_panel;
pub mod blocked_haul;
pub mod air_defense_hud;
pub mod air_defense_site_card;
pub mod air_threat_edge_pills;
pub mod engineering_console;
pub mod layout;
pub mod ops_strip;
pub mod ops_strip_chips;
pub mod sim_hud_copy;
pub mod sim_build_picker_sheet;
pub mod panel_drag;
pub mod sim_build_picker_panel;
pub mod sim_road_power_sheets_bevy;
pub mod sim_road_tool_sheet;
pub mod sim_power_tool_sheet;
pub mod power_far_end;
pub mod power_grid_copy;
pub mod power_node_hover;
pub mod context_tray_build_egui;
pub mod growth_approve_panel;
mod blueprint_presets;

pub use dock_shell::{
    HudCommandShellLayout, HudDockShellPlugin, HudOverlayTrayState,
};
pub use panel_state::{HudPanel, HudPanelState, HudPanelStatePlugin};
pub use icon_atlas::{
    tool_context_uses_icon_atlas, IconAtlasManifest, IconAtlasPlugin, IconAtlasUi, IconId,
};
pub use power_hud_icon_atlas::{
    power_hud_atlas_assets_on_disk, power_hud_bevy_draw_path_wired,
    PowerHudDrawnIcon, PowerHudEguiTextureCache,
    PowerHudIconAtlasManifest, PowerHudIconAtlasPlugin, PowerHudIconAtlasUi, PowerHudIconId,
};
pub use plant_focus_card::{
    plant_focus_card_gauges_wired, sync_plant_focus_card_visibility, PlantFocusCardSnapshot,
};
pub use sim_build_picker_sheet::{
    BuildPickerCategory, SimBuildPickerState, AD_HOC_SUBMENU_WINDOWS, BUILD_PICKER_RAIL_GAP_PX,
    BUILD_PICKER_SHEET_W_PX,
};
pub use sim_road_tool_sheet::SimRoadToolSheetState;
pub use sim_power_tool_sheet::{sim_power_tool_sheet_icons_wired, SimPowerToolSheetState};
pub use minimap_window::{
    MinimapChromeRoot, MinimapChromeTitleBar, MinimapTitleButton, MinimapTitleButtonLabel,
    MinimapChromeTitleText, MinimapGpuImageNode, MinimapWindowPlugin, MINIMAP_CHROME_STROKE_PAD_PX,
};
pub use build_rail::{
    BuildRailPlugin, BuildRailRoot, BuildRailToolLabel, BuildRailToolSlot, BUILD_RAIL_W_PX,
};
pub use context_tray::{
    collapse_context_tray_on_escape, ContextTrayBodyLine, ContextTrayBodyRoot, ContextTrayPlugin,
    ContextTrayToggleButton, ContextTrayToggleLabel,
    ContextTrayRoot, ContextTrayState, ContextTrayTab, ContextTrayTabButton, ContextTrayTabLabel,
    ObjectivesTrayButton, CONTEXT_TRAY_BODY_H_PX, CONTEXT_TRAY_PEEK_BODY_H_PX, CONTEXT_TRAY_TAB_H_PX,
};
pub use layout::{
    command_left_stack_footprint_px, MapViewportFrameInset, COMMAND_LEFT_STACK_COLUMN_GAP_PX,
    CONTEXT_RAIL_W_PX,
    LEFT_CONTEXT_STACK_BODY_W_PX, MAP_FRAME_INSET_PX,
};
pub use ops_strip::{
    format_sim_tick_line, OpsStripAlertBadge, OpsStripAlertBadgeText, OpsStripAlerts, OpsStripAir,
    OpsStripAirZone, OpsStripFireControlButton, OpsStripPlugin, OpsStripPower,
    OpsStripTime, OpsStripMinimapToggleLabel, OpsStripTimeAction, OpsStripWeather, OpsStripZone,
    OpsStripZoneLinesSet, OPS_STRIP_TOP_OFFSET_PX,
};
pub use air_defense_hud::{AirDefenseHudPlugin, AirLensState};
pub use air_defense_site_card::AirDefenseSiteCardPlugin;
pub use air_threat_edge_pills::AirThreatEdgePillsPlugin;

/// Play HUD: every sim-session widget plugin in one place (replaces `SimulationShellPhase2Plugin`).
pub struct SimHudPlugin;

impl bevy::prelude::Plugin for SimHudPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        app.add_plugins((
            IconAtlasPlugin,
            PowerHudIconAtlasPlugin,
            simulation_pointer_gate::PointerGatePlugin,
            panel_drag::PanelDragPlugin,
            OpsStripPlugin,
            ContextTrayPlugin,
            engineering_console::EngineeringConsolePlugin,
            growth_approve_panel::GrowthApprovePanelPlugin,
            BuildRailPlugin,
            MinimapWindowPlugin,
            minimap_markers::MinimapMarkersPlugin,
            sim_build_picker_panel::SimBuildPickerPanelPlugin,
            sim_road_power_sheets_bevy::LineToolSheetsPlugin,
            sim_play_bevy_chrome::SimPlayChromePlugin,
            plant_focus_card::PlantFocusCardPlugin,
        ))
        .add_plugins((plot_editor::PlotEditorPlugin, emergency_panel::EmergencyPanelPlugin, lamp_tool::LampToolPlugin))
        // Nested: Bevy Plugin tuple cap is 15.
        .add_plugins((
            AirDefenseHudPlugin,
            AirDefenseSiteCardPlugin,
            AirThreatEdgePillsPlugin,
            blocked_haul::BlockedHaulPlugin,
            blueprint_presets::BlueprintPresetsPlugin,
            refinery_ops_card::RefineryOpsCardPlugin,
        ));
    }
}
pub use simulation_session::{
    apply_simulation_hud_defaults, suppress_simulation_visual_debug_chrome, SimulationSessionPlugin,
};
pub use shell_framework::{
    HudDockRegistry, HudWidgetDockState, HudWidgetId, ProductShellRegistry, ProductShellWidgetId,
    ShellWidgetRuntime,
};
pub use crate::render::probes::frame_budget::{
    finalize_frame_budget_diagnostics, FrameBudgetAnomalyKind, FrameBudgetAnomalyReport,
    FrameBudgetBucket, FrameBudgetBucketStats, FrameBudgetDiagnostics, FrameBudgetTimer,
    Stage6VirtualizationBudget, FRAME_HISTORY_LEN, RESIDENCY_CHURN_BOOTSTRAP_FRAMES,
    RESIDENCY_CHURN_CELL_DELTA, RESIDENCY_CHURN_HYSTERESIS_FRAMES,
};
pub use viewport_authority_debug::{
    assert_viewport_integrity, stroke_viewport_debug_rect, trace_viewport_authority,
    trace_viewport_chain_integrity, trace_viewport_drift, viewport_authority_debug_enabled,
    viewport_debug_overlay_enabled, CameraProjectionInfo, RenderViewportRect, UiViewportRect,
    ViewportAuthoritySource, ViewportIntegrityAssertPlugin,
    VIEWPORT_AUTHORITY_TARGET,
};
pub use viewport_rect_sanity::{
    ViewportRectIssue, ViewportRectIssueKind, ViewportRectSanity, ViewportRectSource,
    VIEWPORT_RECT_COLLAPSED_MAX, VIEWPORT_RECT_SAFE_MIN, VIEWPORT_SIM_MAP_LAYOUT_MIN_H,
    VIEWPORT_SIM_MAP_LAYOUT_MIN_W, VIEWPORT_SIM_MAP_SAFE_MIN_H, VIEWPORT_SIM_MAP_SAFE_MIN_W,
};
pub use validation_feedback::{ValidationDiagnostic, ValidationSeverity};
pub use shell_diagnostics::ProductShellDiagnostics;
pub use shell_persistence::{
    MinimapBookmarkCollectionR8, MinimapBookmarkEntryR8, OverlayPresetCollectionR8,
    OverlayPresetEntryR8, ProductShellPersistenceBundleR8,
};
pub use layout_store::{
    HudLayoutCollectionR8, HudLayoutStore, HudWidgetFrame, HudWidgetLayoutEntryR8, HudWidgetRectR8,
};
pub use pending_hud_layout_commit::PendingHudLayoutCommit;
pub use live_data::{HudInfoLiveData, HudLiveDataPlugin};
