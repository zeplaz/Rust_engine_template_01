//! Dev diagnostics plugin — registers the env-gated capture probe.

use bevy::prelude::*;

use super::visual_capture_probe::VisualCaptureProbePlugin;

pub struct DevDiagnosticsPlugin;

impl Plugin for DevDiagnosticsPlugin {
    fn build(&self, app: &mut App) {
        // VisualCaptureProbePlugin self-gates on VFX_CAPTURE.
        app.add_plugins(VisualCaptureProbePlugin);
        // Self-gates on AIR_EVENT_CAPTURE.
        app.add_plugins(super::air_event_capture::AirEventCapturePlugin);
        // Self-gates on FLOOD_ECO_CAPTURE.
        app.add_plugins(super::flood_ecology_capture::FloodEcologyCapturePlugin);
        // Self-gates on ROADS_CAPTURE.
        app.add_plugins(super::roads_capture::RoadsCapturePlugin);
    }
}
