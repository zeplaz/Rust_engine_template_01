//! Shared play-HUD geometry: left command stack (build rail + narrative body) and the map viewport inset frame.

use bevy::prelude::*;

use super::build_rail::{BUILD_RAIL_W_PX};

/// P4 — left context rail width (mock § P4).
pub const CONTEXT_RAIL_W_PX: f32 = 48.0;

/// Gap between columns on `CommandLeftStackOverlay`.
pub const COMMAND_LEFT_STACK_COLUMN_GAP_PX: f32 = 6.0;

/// Expanded narrative stack body width (`LeftContextStackBody`).
/// OBJ floating card width (style card: ~280px upper-left).
pub const LEFT_CONTEXT_STACK_BODY_W_PX: f32 = 280.0;

/// Horizontal overlay footprint on map (excludes `CENTER_ROW_EDGE_PAD_PX` window inset).
#[must_use]
pub fn command_left_stack_footprint_px(collapsed: bool) -> f32 {
    // Narrative rail retired from the collapsed chrome — objectives open from the bottom tray.
    if collapsed {
        BUILD_RAIL_W_PX
    } else {
        BUILD_RAIL_W_PX + COMMAND_LEFT_STACK_COLUMN_GAP_PX + LEFT_CONTEXT_STACK_BODY_W_PX
    }
}

/// P3 — map viewport inset frame.
pub const MAP_FRAME_INSET_PX: f32 = 4.0;

#[derive(Component)]
pub struct MapViewportFrameInset;
