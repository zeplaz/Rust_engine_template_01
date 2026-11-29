//! RPC-3-001 — minimap shell systems (split from `tile_world_fallback.rs`).
//!
//! Play-UI minimap zoom / follow / toggle only; raster stays in the parent module.

use bevy::prelude::*;

use crate::gui::{
    camera_translation, InputBindings, MapCameraDesiredRes, MapViewInstances, MinimapShellState,
    ViewAuthoritySystemSet, ViewId, ViewManager,
};

use super::tile_world_fallback::SimMinimapUiState;

pub(crate) fn minimap_shell_smooth_zoom_system(
    time: Res<Time>,
    mut map_views: ResMut<MapViewInstances>,
    mut shell: ResMut<MinimapShellState>,
) {
    map_views.minimap.tick_smooth_zoom(time.delta_secs());
    shell.zoom = map_views.minimap.zoom;
    shell.zoom_target = map_views.minimap.zoom_target;
}

pub(crate) fn sync_map_follow_from_game_camera(
    mut map_views: ResMut<MapViewInstances>,
    view_manager: Res<ViewManager>,
    desired: Res<MapCameraDesiredRes>,
    mut shell: ResMut<MinimapShellState>,
) {
    if map_views.minimap.follow_mode != crate::gui::MinimapFollowMode::FollowCamera {
        return;
    }
    let center = camera_translation(&view_manager, ViewId::WorldMain)
        .unwrap_or_else(|| Vec2::new(desired.translation.x, desired.translation.y));
    map_views.minimap.camera_center = center;
    shell.world_center = map_views.minimap.camera_center;
    shell.diagnostic_camera_drove_ui = true;
}

pub(crate) fn minimap_shell_keyboard_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut shell: ResMut<MinimapShellState>,
    mut legacy: ResMut<SimMinimapUiState>,
) {
    if keys.just_pressed(bindings.toggle_sim_minimap) {
        shell.visible = !shell.visible;
        legacy.open = shell.visible;
    }
}

/// Retired egui texture hook — Bevy UI minimap uses the shared RTT / CPU raster path.
pub fn simulation_minimap_egui_texture() {}

/// Register minimap shell systems on the fallback plugin.
pub(crate) fn register_minimap_shell_systems(app: &mut App) {
    use crate::engine::BaseState;

    app.add_systems(
        Update,
        (
            minimap_shell_keyboard_toggle,
            minimap_shell_smooth_zoom_system,
            sync_map_follow_from_game_camera.after(ViewAuthoritySystemSet::SyncViewManager),
        )
            .run_if(|base: Res<State<BaseState>>| matches!(base.get(), BaseState::Simulation)),
    );
}
