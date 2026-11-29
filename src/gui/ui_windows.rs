//! Legacy shell prefs still used by main menu / app shell (`UiState`).
//! Dead egui helpers retired (P1 / PLAN-PLAY-UI-LEGACY-REVIEW-v1).

use bevy::prelude::*;

#[derive(Default, Resource)]
pub struct UiState {
    pub label: String,
    pub value: f32,
    pub inverted: bool,
    pub egui_texture_handle: Option<()>,
    pub is_window_open: bool,
    pub font_handle: Option<Handle<Font>>,
    pub button_texture_handle: Option<()>,
    pub background_texture_handle: Option<()>,
    pub menu_text_color: Color,
    pub menu_background_color: Color,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum UIRegion {
    TopBar,
    HoverInfo,
    OverlayMenu,
    ContextMenu,
    MiniMap,
    EntityMenu,
    MainWorld,
}

pub fn configure_ui_state_system(mut ui_state: ResMut<UiState>) {
    ui_state.is_window_open = true;
}
