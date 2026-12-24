//! **COD-SIM-HUD-BUILD-PICKER-001** — rail-anchored build picker sheet (sim only).

use bevy::prelude::*;

use crate::construction::ToolContext;

use super::sim_hud_copy::{
    PICKER_TITLE_DEFENSE, PICKER_TITLE_INDUSTRY, PICKER_TITLE_ROADS,
    PICKER_TITLE_SHAPES, PICKER_TITLE_SHOPS_LOGISTICS, PICKER_TITLE_UTILITIES, PICKER_TITLE_ZONE,
};

pub const BUILD_PICKER_SHEET_W_PX: f32 = 840.0;
/// Gap between build rail and picker sheet — authority: [`super::build_rail::BUILD_PICKER_SHEET_GAP_PX`].
pub const BUILD_PICKER_RAIL_GAP_PX: f32 =
    super::build_rail::BUILD_PICKER_SHEET_GAP_PX;
pub const BUILD_PICKER_MAX_H_PX: f32 = 520.0;
pub const AD_HOC_SUBMENU_WINDOWS: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BuildPickerCategory {
    #[default]
    Zone,
    Roads,
    Industry,
    Utilities,
    ShopsLogistics,
    /// Titled *Ecology*: land tools.
    Shapes,
    Defense,
}

impl BuildPickerCategory {
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Zone => PICKER_TITLE_ZONE,
            Self::Roads => PICKER_TITLE_ROADS,
            Self::Industry => PICKER_TITLE_INDUSTRY,
            Self::Utilities => PICKER_TITLE_UTILITIES,
            Self::ShopsLogistics => PICKER_TITLE_SHOPS_LOGISTICS,
            Self::Shapes => PICKER_TITLE_SHAPES,
            Self::Defense => PICKER_TITLE_DEFENSE,
        }
    }

    /// Library tab (taxonomy category id) the window opens at for this rail category. `land` is
    /// the tab of the land tools, which are not catalog buildings.
    #[must_use]
    pub const fn tab_id(self) -> &'static str {
        match self {
            Self::Zone => "residential",
            Self::Roads => "transport",
            Self::Industry => "industry",
            Self::Utilities => "utilities",
            Self::ShopsLogistics => "shops",
            Self::Shapes => "land",
            Self::Defense => "defense",
        }
    }

    #[must_use]
    pub const fn all() -> [Self; 7] {
        [
            Self::Zone,
            Self::Roads,
            Self::Industry,
            Self::Utilities,
            Self::ShopsLogistics,
            Self::Shapes,
            Self::Defense,
        ]
    }
}

#[must_use]
pub const fn tool_context_to_picker_category(ctx: ToolContext) -> BuildPickerCategory {
    match ctx {
        ToolContext::Civil => BuildPickerCategory::Zone,
        ToolContext::Roads | ToolContext::Rail => BuildPickerCategory::Roads,
        ToolContext::Industry => BuildPickerCategory::Industry,
        ToolContext::Utilities => BuildPickerCategory::Utilities,
        ToolContext::ShopsLogistics => BuildPickerCategory::ShopsLogistics,
        ToolContext::Ecology => BuildPickerCategory::Shapes,
        ToolContext::Military => BuildPickerCategory::Defense,
        ToolContext::None => BuildPickerCategory::Zone,
    }
}

#[derive(Resource, Debug, Clone, Default)]
pub struct SimBuildPickerState {
    pub open: bool,
    pub category: BuildPickerCategory,
    pub anchor_slot: ToolContext,
    /// Selected library tab (category id); the window shows its first tab when this has no rows.
    pub tab: String,
}

impl SimBuildPickerState {
    /// Sole category assignment used by the build rail. Does not toggle closed —
    /// a second call on the same slot stays open. The rail click system closes.
    pub fn open_for_slot(&mut self, slot: ToolContext) {
        self.open = true;
        self.anchor_slot = slot;
        self.category = tool_context_to_picker_category(slot);
        self.tab = self.category.tab_id().to_string();
    }

    /// Header word matches the rail button that opened this sheet.
    #[must_use]
    pub fn sheet_title(&self) -> &'static str {
        super::sim_hud_copy::rail_player_label(self.anchor_slot)
    }

    pub fn close(&mut self) {
        self.open = false;
    }
}

#[must_use]
pub fn build_rail_slot_anchor_y(slot: ToolContext) -> f32 {
    super::build_rail::build_rail_slot_anchor_y(slot)
}

#[must_use]
pub fn sim_build_picker_sheet_rect(
    state: &SimBuildPickerState,
    left_stack_collapsed: bool,
) -> bevy::prelude::Rect {
    let anchor = super::build_rail::build_rail_slot_anchor_xy(
        state.anchor_slot,
        left_stack_collapsed,
    );
    bevy::prelude::Rect::from_corners(anchor, anchor + bevy::prelude::Vec2::new(BUILD_PICKER_SHEET_W_PX, BUILD_PICKER_MAX_H_PX),)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_category_maps_civil_to_zone() {
        assert_eq!(
            tool_context_to_picker_category(ToolContext::Civil),
            BuildPickerCategory::Zone
        );
        assert_eq!(
            tool_context_to_picker_category(ToolContext::Industry),
            BuildPickerCategory::Industry
        );
        assert_eq!(
            tool_context_to_picker_category(ToolContext::Military),
            BuildPickerCategory::Defense
        );
    }

    #[test]
    fn military_opens_defense_picker() {
        let mut picker = SimBuildPickerState::default();
        picker.open_for_slot(ToolContext::Military);
        assert!(picker.open);
        assert_eq!(picker.anchor_slot, ToolContext::Military);
        assert_eq!(picker.category, BuildPickerCategory::Defense);
        assert_eq!(picker.sheet_title(), "Defense");
        assert_eq!(BuildPickerCategory::Defense.title(), "Defense");
        picker.open_for_slot(ToolContext::Military);
        assert!(picker.open, "open_for_slot sets the category; it does not toggle closed");
        picker.open_for_slot(ToolContext::Utilities);
        assert!(picker.open);
        assert_eq!(picker.category, BuildPickerCategory::Utilities);
        assert_eq!(picker.sheet_title(), "Power");
    }

    #[test]
    fn shops_and_ecology_slots_open_their_own_categories() {
        let mut picker = SimBuildPickerState::default();
        picker.open_for_slot(ToolContext::ShopsLogistics);
        assert_eq!(picker.category, BuildPickerCategory::ShopsLogistics);
        assert_eq!(picker.sheet_title(), "Shops and logistics");
        picker.open_for_slot(ToolContext::Ecology);
        assert_eq!(picker.category, BuildPickerCategory::Shapes);
        assert_eq!(picker.sheet_title(), "Ecology");
    }

    #[test]
    fn rail_slot_opens_its_library_tab() {
        let mut picker = SimBuildPickerState::default();
        for (slot, tab) in [
            (ToolContext::Industry, "industry"),
            (ToolContext::Military, "defense"),
            (ToolContext::ShopsLogistics, "shops"),
            (ToolContext::Ecology, "land"),
            (ToolContext::Civil, "residential"),
        ] {
            picker.open_for_slot(slot);
            assert_eq!(picker.tab, tab, "{slot:?}");
        }
    }

    #[test]
    fn human_chain_label_portland() {
        assert_eq!(
            super::super::sim_hud_copy::human_chain_label("concrete_portland"),
            "Concrete (Portland)"
        );
    }
}
