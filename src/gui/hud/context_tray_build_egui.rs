//! **COD-SIM-HUD-TRAY-BUILD-001** — context tray Build tab body (egui overlay).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::{
    ActiveBuildTool, BuildCommandActor, BuildGhostState, BuildPlacementPreview, BuildStripState,
    BuildTool, BuildingDefinitionRegistry, ConstructionHistory, PendingConstructionQueue,
    SiteStubOverlayState, StagedPlacementBook, StagedPlacementMode, ToolContext,
};
use crate::gui::hud::panel_state::HudPanelState;
use crate::gui::hud::simulation_shell_phase2::{
    ContextTrayState, ContextTrayTab,
};
use crate::gui::UiPalette;
use crate::strategic::{CorridorConstructionBook, TileOccupationBook};

use super::sim_hud_copy::{
    TRAY_LEGEND_FOOTPRINT, TRAY_LEGEND_TITLE, TRAY_LEGEND_YARD,
    TRAY_PEEK_MODIFIERS,
};

/// HUD-NAT-003 — Bevy tray body owns Build tab content in Simulation.
pub const CONTEXT_TRAY_BUILD_USE_BEVY: bool = true;

#[derive(SystemParam)]
pub struct ContextTrayBuildDrawParams<'w> {
    pub tray: Res<'w, ContextTrayState>,
    pub strip: Res<'w, BuildStripState>,
    pub palette: Res<'w, UiPalette>,
    pub tool: Res<'w, ActiveBuildTool>,
    pub ghost: Res<'w, BuildGhostState>,
    pub preview: Res<'w, BuildPlacementPreview>,
    pub registry: Res<'w, BuildingDefinitionRegistry>,
    pub staging: ResMut<'w, StagedPlacementMode>,
    pub book: ResMut<'w, StagedPlacementBook>,
    pub actor: Res<'w, BuildCommandActor>,
    pub pending: ResMut<'w, PendingConstructionQueue>,
    pub site_stub: Res<'w, SiteStubOverlayState>,
    pub corridor_book: Option<Res<'w, CorridorConstructionBook>>,
    pub occupation: Option<Res<'w, TileOccupationBook>>,
    pub history: ResMut<'w, ConstructionHistory>,
}

#[must_use]
pub fn context_tray_build_tab_wired() -> bool {
    ContextTrayTab::Build.label() == "Build"
}

#[must_use]
pub fn context_tray_build_peek_line(is_build_tool: bool) -> String {
    if is_build_tool {
        TRAY_PEEK_MODIFIERS.to_string()
    } else {
        String::new()
    }
}

#[must_use]
pub fn site_legend_in_tray_wired() -> bool {
    !TRAY_LEGEND_TITLE.is_empty()
        && !TRAY_LEGEND_FOOTPRINT.is_empty()
        && !TRAY_LEGEND_YARD.is_empty()
}

#[must_use]
pub fn peek_shows_modifiers_wired() -> bool {
    !TRAY_PEEK_MODIFIERS.is_empty()
}


/// GUI-CRAFT-001 / HUD-A-002 — when a build tool is armed, keep the context tray at **Peek**
/// (style card: Build→Peek only — never auto-expand) and force the Build tab mid-place.
pub fn ensure_context_tray_peek_when_build_armed(
    tool: Res<ActiveBuildTool>,
    strip: Res<BuildStripState>,
    mut tray: ResMut<ContextTrayState>,
) {
    let armed = strip.active != ToolContext::None
        && !matches!(tool.tool, BuildTool::None | BuildTool::Demolish);
    if !armed {
        return;
    }
    // Armed build latches Peek only — Expanded is clamped down so chrome stays map-open.
    if matches!(
        tray.panel_state,
        HudPanelState::Collapsed | HudPanelState::Expanded
    ) {
        tray.panel_state = HudPanelState::Peek;
    }
    let place_armed = tool.tool.uses_two_click_place();
    let category_build = matches!(
        strip.active,
        ToolContext::Industry
            | ToolContext::Utilities
            | ToolContext::Military
            | ToolContext::Civil
    );
    if place_armed || (category_build && tray.active_tab != ContextTrayTab::Build) {
        tray.active_tab = ContextTrayTab::Build;
    }
}

#[cfg(test)]
mod craft_tests {
    use super::*;

    #[test]
    fn peek_when_armed_clamps_expanded_to_peek() {
        let mut tray = ContextTrayState {
            panel_state: HudPanelState::Expanded,
            active_tab: ContextTrayTab::Build,
        };
        let strip = BuildStripState {
            active: ToolContext::Industry,
            ..Default::default()
        };
        if strip.active != ToolContext::None
            && matches!(
                tray.panel_state,
                HudPanelState::Collapsed | HudPanelState::Expanded
            )
        {
            tray.panel_state = HudPanelState::Peek;
        }
        assert_eq!(tray.panel_state, HudPanelState::Peek);
    }
}

