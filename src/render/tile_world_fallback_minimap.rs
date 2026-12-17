//! RPC-3-001 — minimap shell systems and fallback texture-source policy.
//!
//! The fallback raster system owns the image repaint.

use bevy::prelude::*;

use crate::gui::{
    camera_translation, resolve_minimap_texture_source, InputBindings, MapCameraDesiredRes,
    MapTextureSource, MapViewInstances, MinimapShellState, ViewAuthoritySystemSet, ViewId,
    ViewManager,
};
use crate::render::view_runtime::{ViewProjectionAuthority, ViewSurfaceId};
use crate::render::MinimapRenderTargetRegistry;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use super::tile_world_fallback::{SimMinimapUiState, TileWorldFallbackState};

/// CPU repaint serves the effects lane (`SharedCpuRaster` opt-in) and frames without a usable GPU target.
#[inline]
pub(super) fn tile_fallback_cpu_minimap_raster_needed(
    shell: Option<&MinimapShellState>,
    registry: Option<&MinimapRenderTargetRegistry>,
    fallback: &TileWorldFallbackState,
) -> bool {
    let (Some(shell), Some(registry)) = (shell, registry) else {
        return true;
    };
    !matches!(
        resolve_minimap_texture_source(shell, fallback, registry),
        MapTextureSource::GpuRenderTarget(_)
    )
}

/// Align minimap follow state with the committed main map pose on simulation entry.
pub(super) fn sync_minimap_follow_camera_on_sim_enter(
    params: Res<WorldGenParams>,
    authority: Res<ViewProjectionAuthority>,
    mut map_views: ResMut<MapViewInstances>,
    mut shell: ResMut<MinimapShellState>,
) {
    if map_views.minimap.follow_mode != crate::gui::MinimapFollowMode::FollowCamera {
        return;
    }
    let center = if params.width > 0 && params.height > 0 {
        authority
            .surface(ViewSurfaceId::WorldMain)
            .map(|s| s.camera.translation)
            .unwrap_or(map_views.minimap.camera_center)
    } else {
        map_views.minimap.camera_center
    };
    map_views.minimap.camera_center = center;
    shell.world_center = center;
    // GPU compositor shows the full-world RT in FollowCamera — keep panel zoom neutral.
    map_views.minimap.zoom = 1.0;
    map_views.minimap.zoom_target = 1.0;
    shell.zoom = 1.0;
    shell.zoom_target = 1.0;
    shell.clamp_zoom();
}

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
