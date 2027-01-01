//! Keeps the context tray at Peek, on its Build tab, while a build tool is armed.

use bevy::prelude::*;

use crate::construction::{ActiveBuildTool, BuildStripState, BuildTool, ToolContext};
use crate::gui::hud::panel_state::HudPanelState;
use crate::gui::hud::{ContextTrayState, ContextTrayTab};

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
mod tests {
    use super::*;
    use crate::construction::BuildingArchetypeId;
    use bevy::ecs::system::RunSystemOnce;

    fn tray_after_one_update(tool: BuildTool, strip: ToolContext) -> ContextTrayState {
        let mut world = World::new();
        world.insert_resource(ActiveBuildTool { tool, ..Default::default() });
        world.insert_resource(BuildStripState { active: strip });
        world.insert_resource(ContextTrayState {
            panel_state: HudPanelState::Expanded,
            active_tab: ContextTrayTab::Alerts,
        });
        world
            .run_system_once(ensure_context_tray_peek_when_build_armed)
            .expect("tray system");
        world.resource::<ContextTrayState>().clone()
    }

    #[test]
    fn armed_build_tool_drops_an_expanded_tray_to_peek_on_the_build_tab() {
        let tray = tray_after_one_update(
            BuildTool::Building(BuildingArchetypeId::Factory),
            ToolContext::Industry,
        );
        assert_eq!(tray.panel_state, HudPanelState::Peek);
        assert!(tray.active_tab == ContextTrayTab::Build);
    }

    #[test]
    fn tray_stays_as_the_player_left_it_without_a_build_tool() {
        let tray = tray_after_one_update(BuildTool::None, ToolContext::None);
        assert_eq!(tray.panel_state, HudPanelState::Expanded);
        assert!(tray.active_tab == ContextTrayTab::Alerts);
    }
}
