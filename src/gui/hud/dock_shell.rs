//! Detachable HUD docking + overlay tray scaffolding (**BQ-123**).
//!
//! Overlay-tray / command-shell layout state and the dock registry mirror. (The text-dump editor
//! dock panel was dropped: it showed layout flags only and nothing acted on it.)

use bevy::prelude::*;

use crate::engine::states::BaseState;
use crate::gui::in_simulation_or_editor;
use crate::gui::map_view::MapViewInstances;
use crate::gui::{simulation_minimap_overlay_defaults, MinimapOverlayMask, MinimapShellState};
use crate::strategic::StrategicOverlayDisplayPolicy;

use super::layout_store::HudLayoutStore;
use super::shell_framework::{HudDockRegistry, HudWidgetDockState, HudWidgetId};
use super::panel_state::HudPanelState;
use super::shell_diagnostics::ProductShellDiagnostics;

/// Overlay tray toggles — strategic policy + minimap compositor [`MinimapOverlayMask`] (UI-P3-M2-TRAY-OPT).
#[derive(Resource, Clone, Debug)]
pub struct HudOverlayTrayState {
    pub recon_visible: bool,
    pub logistics_stress_visible: bool,
    pub congestion_visible: bool,
    pub fow_visible: bool,
    pub ew_visible: bool,
    /// GPU minimap compositor heat channels (M2-06 — synced to [`MapViewInstances::minimap`]).
    pub fire_heat: bool,
    pub logistics_heat: bool,
    pub construction_heat: bool,
    pub ecology_heat: bool,
    /// W3 weather wash (cloud/rain).
    pub weather: bool,
    /// Formation / force markers on the minimap (MP-7).
    pub units: bool,
    pub tray_panel_state: HudPanelState,
}

impl HudOverlayTrayState {
    #[must_use]
    pub fn minimap_overlay_mask(&self) -> MinimapOverlayMask {
        let base = simulation_minimap_overlay_defaults();
        MinimapOverlayMask {
            fire_heat: self.fire_heat,
            logistics_heat: self.logistics_heat,
            construction_heat: self.construction_heat,
            ecology_heat: self.ecology_heat,
            weather: self.weather,
            fow: self.fow_visible,
            ew: self.ew_visible,
            units: self.units,
            replay_scrub: base.replay_scrub,
        }
    }

    pub fn set_minimap_overlay_mask(&mut self, mask: MinimapOverlayMask) {
        self.fire_heat = mask.fire_heat;
        self.logistics_heat = mask.logistics_heat;
        self.construction_heat = mask.construction_heat;
        self.ecology_heat = mask.ecology_heat;
        self.weather = mask.weather;
        self.fow_visible = mask.fow;
        self.ew_visible = mask.ew;
        self.units = mask.units;
    }
}

impl Default for HudOverlayTrayState {
    fn default() -> Self {
        let mask = simulation_minimap_overlay_defaults();
        Self {
            recon_visible: false,
            logistics_stress_visible: false,
            congestion_visible: false,
            fow_visible: mask.fow,
            ew_visible: mask.ew,
            fire_heat: mask.fire_heat,
            logistics_heat: mask.logistics_heat,
            construction_heat: mask.construction_heat,
            ecology_heat: mask.ecology_heat,
            weather: mask.weather,
            units: mask.units,
            tray_panel_state: HudPanelState::Collapsed,
        }
    }
}

/// Command shell layout flags (overlay tray → command tray → intel timeline → command table).
#[derive(Resource, Clone, Debug)]
pub struct HudCommandShellLayout {
    pub overlay_tray_state: HudPanelState,
    /// Floating **Command shell** window (telemetry / layout tools).
    pub command_tray_state: HudPanelState,
    pub intel_timeline_state: HudPanelState,
    pub command_table_state: HudPanelState,
}

impl Default for HudCommandShellLayout {
    fn default() -> Self {
        Self {
            overlay_tray_state: HudPanelState::Collapsed,
            command_tray_state: HudPanelState::Collapsed,
            intel_timeline_state: HudPanelState::Collapsed,
            command_table_state: HudPanelState::Collapsed,
        }
    }
}

impl HudCommandShellLayout {
    #[inline]
    fn panel_open(state: HudPanelState) -> bool {
        state.shows_content()
    }
}

pub struct HudDockShellPlugin;

impl Plugin for HudDockShellPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(super::panel_state::HudPanelStatePlugin)
            .add_plugins(super::dam_ops_card::DamOpsCardPlugin)
            .add_plugins(super::live_data::HudLiveDataPlugin)
            .init_resource::<HudDockRegistry>()
            .init_resource::<HudOverlayTrayState>()
            .init_resource::<HudCommandShellLayout>()
            .init_resource::<HudLayoutStore>()
            .init_resource::<ProductShellDiagnostics>()
            .init_resource::<super::viewport_rect_sanity::ViewportRectSanity>()
            .init_resource::<super::frame_budget_diagnostics::FrameBudgetDiagnostics>()
            .init_resource::<super::pending_hud_layout_commit::PendingHudLayoutCommit>()
            .add_plugins(super::hud_ui_scale::HudUiScalePlugin)
            .add_systems(
                Update,
                (
                    sync_hud_overlay_tray_to_policy,
                    sync_hud_overlay_tray_to_minimap_overlays,
                    sync_minimap_overlays_to_hud_tray,
                    mirror_hud_dock_registry_from_widgets,
                    super::shell_diagnostics::product_shell_diagnostics_tick,
                )
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                PostUpdate,
                (
                    super::pending_hud_layout_commit::finalize_pending_hud_layout_commits,
                    super::pending_hud_layout_commit::flush_pending_hud_layout_on_pointer_release,
                )
                    .run_if(in_simulation_or_editor),
            );
        // Debug builds only: cursor tile / ground / water readout for playtest reports.
        #[cfg(debug_assertions)]
        app.add_plugins(super::debug_cursor_readout::DebugCursorReadoutPlugin);
    }
}

fn sync_hud_overlay_tray_to_policy(
    tray: Res<HudOverlayTrayState>,
    mut policy: ResMut<StrategicOverlayDisplayPolicy>,
) {
    if !tray.is_changed() {
        return;
    }
    policy.apply_routing_congestion = tray.congestion_visible;
    policy.apply_ew_denial = tray.ew_visible;
}

/// UI-P3-M2-TRAY-OPT — overlay tray checkboxes drive [`MapViewInstances::minimap`] compositor mask.
fn sync_hud_overlay_tray_to_minimap_overlays(
    base: Res<State<BaseState>>,
    tray: Res<HudOverlayTrayState>,
    mut map_views: ResMut<MapViewInstances>,
) {
    if !matches!(*base.get(), BaseState::Simulation) || !tray.is_changed() {
        return;
    }
    let mask = tray.minimap_overlay_mask();
    if map_views.minimap.overlays == mask {
        return;
    }
    map_views.minimap.overlays = mask;
    map_views.minimap.bump_revision();
}

/// Keep tray toggles aligned when minimap toolbar edits the same mask.
fn sync_minimap_overlays_to_hud_tray(
    base: Res<State<BaseState>>,
    map_views: Res<MapViewInstances>,
    mut tray: ResMut<HudOverlayTrayState>,
) {
    if !matches!(*base.get(), BaseState::Simulation) || !map_views.is_changed() {
        return;
    }
    let mask = map_views.minimap.overlays;
    if tray.minimap_overlay_mask() == mask {
        return;
    }
    tray.set_minimap_overlay_mask(mask);
}

fn mirror_hud_dock_registry_from_widgets(
    base: Res<State<BaseState>>,
    minimap: Res<MinimapShellState>,
    layout: Res<HudCommandShellLayout>,
    tray: Res<HudOverlayTrayState>,
    mut dock: ResMut<HudDockRegistry>,
) {
    if !minimap.is_changed()
        && !layout.is_changed()
        && !tray.is_changed()
        && !base.is_changed()
    {
        return;
    }
    let sim = matches!(*base.get(), BaseState::Simulation);
    let next_minimap = HudWidgetDockState {
        visible: minimap.visible,
        minimized: minimap.minimized,
        detached: minimap.detached,
        z_order: dock.slot(HudWidgetId::Minimap).z_order,
    };
    let next_overlay = HudWidgetDockState {
        visible: if sim {
            false
        } else {
            HudCommandShellLayout::panel_open(tray.tray_panel_state)
        },
        minimized: dock.slot(HudWidgetId::OverlayTray).minimized,
        detached: false,
        z_order: dock.slot(HudWidgetId::OverlayTray).z_order,
    };
    let next_command = HudWidgetDockState {
        visible: if sim {
            false
        } else {
            HudCommandShellLayout::panel_open(layout.command_tray_state)
        },
        minimized: dock.slot(HudWidgetId::CommandShell).minimized,
        detached: false,
        z_order: dock.slot(HudWidgetId::CommandShell).z_order,
    };
    if dock.slot(HudWidgetId::Minimap) != next_minimap {
        dock.set_state(HudWidgetId::Minimap, next_minimap);
    }
    if dock.slot(HudWidgetId::OverlayTray).visible != next_overlay.visible {
        dock.slot_mut(HudWidgetId::OverlayTray).visible = next_overlay.visible;
    }
    if dock.slot(HudWidgetId::CommandShell).visible != next_command.visible {
        dock.slot_mut(HudWidgetId::CommandShell).visible = next_command.visible;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_shell_layout_defaults_closed_on_load() {
        let layout = HudCommandShellLayout::default();
        assert_eq!(layout.overlay_tray_state, HudPanelState::Collapsed);
        assert_eq!(layout.command_tray_state, HudPanelState::Collapsed);
        assert_eq!(layout.command_table_state, HudPanelState::Collapsed);
    }

    #[test]
    fn overlay_tray_default_matches_simulation_minimap_mask() {
        let tray = HudOverlayTrayState::default();
        let expected = simulation_minimap_overlay_defaults();
        assert_eq!(tray.minimap_overlay_mask(), expected);
    }

    #[test]
    fn overlay_tray_minimap_mask_roundtrip() {
        let mut tray = HudOverlayTrayState::default();
        tray.logistics_heat = false;
        tray.construction_heat = true;
        let mask = tray.minimap_overlay_mask();
        assert!(!mask.logistics_heat);
        assert!(mask.construction_heat);
        tray.set_minimap_overlay_mask(simulation_minimap_overlay_defaults());
        assert!(!tray.ecology_heat);
    }

}
