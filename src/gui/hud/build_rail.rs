//! Build rail (left tool column): tool slots, hover/selection chrome, slot anchors for the picker and
//! line-tool sheets, and the petroleum industry tab.

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::ui_widgets::Button;
use crate::construction::{BuildStripState, ToolContext};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::UiPalette;
use crate::gui::style::UiSpacing;
use super::panel_state::HudPanelState;
use super::icon_atlas::{IconAtlasManifest, IconAtlasUi, IconId};

use super::context_tray::{ContextTrayState};

pub struct BuildRailPlugin;

impl Plugin for BuildRailPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                build_rail_tool_click_system,
                sync_build_rail_from_strip_system,
                sync_petroleum_panel_tab_system,
            )
                .run_if(in_simulation_or_editor),
        );
    }
}

/// UI-4 — wide enough for "Defense" / "Industry" at [`UiSpacing::TYPE_SMALL`] without clip.
pub const BUILD_RAIL_W_PX: f32 = 72.0;

/// Build rail container + slot geometry (must match `in_game_hud` spawn).
pub const BUILD_RAIL_CONTAINER_PAD_PX: f32 = UiSpacing::SPACE_XS;

/// Hit target height (HUD-A-001) — token-aligned.
pub const BUILD_RAIL_SLOT_MIN_H_PX: f32 = 44.0;

pub const BUILD_RAIL_SLOT_PAD_Y_PX: f32 = UiSpacing::SPACE_XS;

pub const BUILD_RAIL_ROW_GAP_PX: f32 = UiSpacing::SPACE_XS;

/// Gap between build rail and picker sheets.
pub const BUILD_PICKER_SHEET_GAP_PX: f32 = UiSpacing::SPACE_SM;

#[must_use]
pub fn build_rail_slot_step_px() -> f32 {
    BUILD_RAIL_SLOT_MIN_H_PX + BUILD_RAIL_SLOT_PAD_Y_PX * 2.0 + BUILD_RAIL_ROW_GAP_PX
}

/// Rail slots, top to bottom. The HUD spawns them in this order and anchors follow it.
pub const BUILD_RAIL_SLOTS: [ToolContext; 8] = [
    ToolContext::Roads,
    ToolContext::Rail,
    ToolContext::Utilities,
    ToolContext::Military,
    ToolContext::Industry,
    ToolContext::ShopsLogistics,
    ToolContext::Ecology,
    ToolContext::Civil,
];

/// Screen anchor for an egui sheet beside the Bevy build rail (logical px).
#[must_use]
pub fn build_rail_slot_anchor_xy(slot: ToolContext, left_stack_collapsed: bool) -> bevy::prelude::Vec2 {
    use crate::gui::in_game_hud::{CENTER_ROW_EDGE_PAD_PX, SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX};

    let idx = match slot {
        ToolContext::Roads => 0,
        ToolContext::Rail => 1,
        ToolContext::Utilities => 2,
        ToolContext::Military => 3,
        ToolContext::Industry => 4,
        ToolContext::ShopsLogistics => 5,
        ToolContext::Ecology => 6,
        ToolContext::Civil => 7,
        ToolContext::None => 0,
    };
    let _ = left_stack_collapsed;
    let x = CENTER_ROW_EDGE_PAD_PX + BUILD_RAIL_W_PX + BUILD_PICKER_SHEET_GAP_PX;
    let y = SIMULATION_MAP_VIEWPORT_TOP_CHROME_PX
        + BUILD_RAIL_CONTAINER_PAD_PX
        + idx as f32 * build_rail_slot_step_px();
    bevy::prelude::Vec2::new(x, y)
}

/// Legacy Y-only helper — prefer [`build_rail_slot_anchor_xy`].
#[must_use]
pub fn build_rail_slot_anchor_y(slot: ToolContext) -> f32 {
    build_rail_slot_anchor_xy(slot, true).y
}

#[derive(Component)]
pub struct BuildRailRoot;

#[derive(Component, Clone, Copy)]
pub struct BuildRailToolSlot(pub ToolContext);

/// Petroleum industry panel tab (Phase 4.2 — `IconId::P5Br` + label).
#[derive(Component)]
pub struct PetroleumPanelTabRoot;

#[derive(Component)]
pub struct PetroleumPanelTabIcon;

#[derive(Component)]
pub struct PetroleumPanelTabLabel;

#[derive(Component)]
pub struct BuildRailToolLabel;

fn build_rail_tool_click_system(
    q: Query<(&DeprecatedInteraction, &BuildRailToolSlot), (Changed<DeprecatedInteraction>, With<Button>)>,
    mut strip: ResMut<BuildStripState>,
    mut tool: ResMut<crate::construction::ActiveBuildTool>,
    mut picker: ResMut<crate::gui::hud::sim_build_picker_sheet::SimBuildPickerState>,
    mut road_sheet: ResMut<crate::gui::hud::sim_road_tool_sheet::SimRoadToolSheetState>,
    mut power_sheet: ResMut<crate::gui::hud::sim_power_tool_sheet::SimPowerToolSheetState>,
) {
    for (interaction, slot) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let already_open = picker.open && picker.anchor_slot == slot.0;
        if already_open {
            strip.active = ToolContext::None;
            crate::construction::apply_build_rail_tool_selection(&mut tool, ToolContext::None, true);
            picker.close();
            road_sheet.close();
            power_sheet.close();
        } else {
            strip.active = slot.0;
            crate::construction::apply_build_rail_tool_selection(&mut tool, slot.0, false);
            picker.open_for_slot(slot.0);
            if matches!(slot.0, ToolContext::Roads | ToolContext::Rail) {
                road_sheet.open = true;
                power_sheet.close();
            } else if slot.0 == ToolContext::Utilities {
                // The library stays open; it covers the power sheet until a card is picked.
                power_sheet.close();
                road_sheet.close();
            } else {
                road_sheet.close();
                power_sheet.close();
            }
        }
    }
}

pub(crate) fn build_rail_icon_tint(palette: &UiPalette, interaction: &DeprecatedInteraction, selected: bool) -> Color {
    if selected {
        palette.bevy_accent_gold()
    } else if matches!(*interaction, DeprecatedInteraction::Hovered | DeprecatedInteraction::Pressed) {
        palette.bevy_accent_hot()
    } else {
        // Full-strength primary text: muted text at 72 % washed out over a daylit map.
        palette.bevy_primary_text()
    }
}

/// Idle chip fill: a dark backing under every rail button so its label reads on a bright
/// (daytime) map as well as at night.
const RAIL_IDLE_FILL_ALPHA: f32 = 0.78;

#[must_use]
fn build_rail_slot_border_color(
    palette: &UiPalette,
    interaction: &DeprecatedInteraction,
    selected: bool,
) -> Color {
    if selected {
        palette.bevy_accent_gold()
    } else if matches!(*interaction, DeprecatedInteraction::Hovered | DeprecatedInteraction::Pressed) {
        palette.bevy_accent_hot()
    } else {
        palette.bevy_border_subtle()
    }
}

fn sync_build_rail_from_strip_system(
    strip: Res<BuildStripState>,
    picker: Res<crate::gui::hud::sim_build_picker_sheet::SimBuildPickerState>,
    palette: Res<UiPalette>,
    mut slots: Query<
        (
            &BuildRailToolSlot,
            &DeprecatedInteraction,
            &Children,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<Button>,
    >,
    mut labels: Query<(&mut Text, &mut TextColor, &mut Visibility), With<BuildRailToolLabel>>,
) {
    for (slot, interaction, children, mut bg, mut border) in &mut slots {
        let selected = if picker.open {
            slot.0 == picker.anchor_slot
        } else {
            slot.0 == strip.active && slot.0 != ToolContext::None
        };
        let next_bg = if selected {
            BackgroundColor(palette.bevy_bg_vellum())
        } else if matches!(
            *interaction,
            DeprecatedInteraction::Hovered | DeprecatedInteraction::Pressed
        ) {
            BackgroundColor(palette.bevy_hud_panel_fill().with_alpha(0.95))
        } else {
            BackgroundColor(palette.bevy_hud_panel_fill().with_alpha(RAIL_IDLE_FILL_ALPHA))
        };
        if *bg != next_bg {
            *bg = next_bg;
        }
        // UI-4: selected = left accent bar + gold underline; idle / hover = a subtle outline on
        // the chip so the buttons read as buttons over the map.
        let next_border = if selected {
            BorderColor {
                left: palette.bevy_accent_gold(),
                bottom: palette.bevy_accent_gold().with_alpha(0.85),
                ..BorderColor::all(Color::NONE)
            }
        } else {
            BorderColor::all(build_rail_slot_border_color(&palette, interaction, false))
        };
        if *border != next_border {
            *border = next_border;
        }
        let icon_tint = build_rail_icon_tint(&palette, interaction, selected);
        let word = crate::gui::hud::sim_hud_copy::rail_slot_text(slot.0);
        let next_color = TextColor(icon_tint);
        for child in children.iter() {
            if let Ok((mut text, mut color, mut vis)) = labels.get_mut(child) {
                if text.as_str() != word {
                    crate::gui::style::widgets::set_text_if_changed(&mut text, word);
                }
                if *color != next_color {
                    *color = next_color;
                }
                if *vis != Visibility::Visible {
                    *vis = Visibility::Visible;
                }
            }
        }
    }
}

/// P4-P5-01: petroleum panel tab visible when Industry build context + expanded tray.
#[must_use]
pub fn petroleum_panel_tab_visible(strip: &BuildStripState, tray: &ContextTrayState) -> bool {
    strip.active == ToolContext::Industry && tray.panel_state != HudPanelState::Collapsed
}

/// P4-P5-01: petroleum panel tab icon when Industry build context is active.
fn sync_petroleum_panel_tab_system(
    strip: Res<BuildStripState>,
    tray: Res<ContextTrayState>,
    palette: Res<UiPalette>,
    atlas_ui: Option<Res<IconAtlasUi>>,
    manifests: Res<Assets<IconAtlasManifest>>,
    mut roots: Query<
        (&DeprecatedInteraction, &mut Visibility, &mut Node),
        With<PetroleumPanelTabRoot>,
    >,
    mut icons: Query<
        &mut bevy::ui::widget::ImageNode,
        (With<PetroleumPanelTabIcon>, Without<PetroleumPanelTabRoot>),
    >,
) {
    let show = petroleum_panel_tab_visible(&strip, &tray);
    let mut icon_tint = palette.bevy_primary_text();
    for (interaction, mut vis, mut node) in &mut roots {
        if show {
            *vis = Visibility::Visible;
            node.display = Display::Flex;
        } else {
            *vis = Visibility::Hidden;
            node.display = Display::None;
        }
        if show {
            icon_tint = build_rail_icon_tint(&palette, interaction, false);
        }
    }
    if !show {
        return;
    }
    let Some(atlas) = atlas_ui.as_ref() else {
        return;
    };
    if let Ok(mut icon) = icons.single_mut() {
        if let Some(node) = atlas.image_node_for_id(&manifests, IconId::P5Br) {
            *icon = node.with_color(icon_tint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn build_rail_hover_border_uses_accent_hot() {
        let palette = UiPalette::default();
        let hot = build_rail_slot_border_color(&palette, &DeprecatedInteraction::Hovered, false);
        assert_eq!(hot, palette.bevy_accent_hot());
        let gold = build_rail_slot_border_color(&palette, &DeprecatedInteraction::None, true);
        assert_eq!(gold, palette.bevy_accent_gold());
        let subtle = build_rail_slot_border_color(&palette, &DeprecatedInteraction::None, false);
        assert_eq!(subtle, palette.bevy_border_subtle());
    }

    #[test]
    fn rail_slot_anchors_stay_in_spawn_order() {
        assert_eq!(BUILD_RAIL_SLOTS.len(), 8);
        let ys: Vec<f32> = BUILD_RAIL_SLOTS.iter().map(|s| build_rail_slot_anchor_y(*s)).collect();
        for pair in ys.windows(2) {
            assert!((pair[1] - pair[0] - build_rail_slot_step_px()).abs() < 1e-3, "{ys:?}");
        }
    }

    #[test]
    fn p4_p5_01_petroleum_panel_tab_visible_when_industry_and_tray_open() {
        let strip = BuildStripState {
            active: ToolContext::Industry,
            ..Default::default()
        };
        let mut tray = ContextTrayState::default();
        tray.panel_state = HudPanelState::Expanded;
        assert!(petroleum_panel_tab_visible(&strip, &tray));
        tray.panel_state = HudPanelState::Collapsed;
        assert!(!petroleum_panel_tab_visible(&strip, &tray));
        let strip_roads = BuildStripState {
            active: ToolContext::Roads,
            ..Default::default()
        };
        tray.panel_state = HudPanelState::Expanded;
        assert!(!petroleum_panel_tab_visible(&strip_roads, &tray));
    }

}
