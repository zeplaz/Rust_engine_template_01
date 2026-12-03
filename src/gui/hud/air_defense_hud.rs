//! AD-11 — AIR pill, Air tray tab, coverage/arcs lenses, minimap air layer (play UI only).
//!
//! Reads [`AirPictureSnapshot`]; never writes combat truth. Lens toggles are UI state only.

use bevy::prelude::*;

use crate::combat::{
    format_air_pill_line, format_air_tray_body, AirAltitudeBand, AirCoverageSnapshot,
    AirElevationProfileBook, AirPictureSnapshot,
};
use crate::gui::style::UiPalette;
use crate::gui::ui_gates::in_simulation_or_editor;

use super::context_tray::{
    ContextTrayBodyLine, ContextTrayState, ContextTrayTab,
};
use super::panel_state::HudPanelState;

/// World / minimap air lenses + altitude band (UI-owned; does not mutate sim).
#[derive(Resource, Clone, Debug)]
pub struct AirLensState {
    /// Coverage cones / envelopes at [`Self::altitude_band`].
    pub coverage: bool,
    /// Trajectory arcs + predicted intercept marks.
    pub arcs: bool,
    /// Minimap air markers (EW cones, FC rings, tracks).
    pub minimap_air: bool,
    pub altitude_band: AirAltitudeBand,
    pub selected_track_id: Option<u64>,
}

impl Default for AirLensState {
    fn default() -> Self {
        Self {
            coverage: false,
            arcs: false,
            minimap_air: false,
            altitude_band: AirAltitudeBand::Low50,
            selected_track_id: None,
        }
    }
}

impl AirLensState {
    /// AIR pill click: open Air tab + turn coverage + minimap air on.
    pub fn activate_from_pill(&mut self) {
        self.coverage = true;
        self.minimap_air = true;
    }
}

pub struct AirDefenseHudPlugin;

impl Plugin for AirDefenseHudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AirLensState>().add_systems(
            Update,
            (
                sync_ops_strip_air_line_system,
                sync_ops_strip_air_pulse_system,
                sync_air_tray_body_system,
            )
                .run_if(in_simulation_or_editor),
        );
    }
}

/// Opens Air tab expanded and enables lenses.
pub fn open_air_tray(tray: &mut ContextTrayState, lenses: &mut AirLensState) {
    tray.panel_state = HudPanelState::Expanded;
    tray.active_tab = ContextTrayTab::Air;
    lenses.activate_from_pill();
}

fn sync_ops_strip_air_line_system(
    snap: Option<Res<AirPictureSnapshot>>,
    mut q: Query<&mut Text, With<super::ops_strip::OpsStripAir>>,
    mut cache: Local<Option<(u32, u32, u32)>>,
) {
    let Some(snap) = snap.as_deref() else {
        return;
    };
    let fp = (
        snap.summary.inbound,
        snap.summary.tracked,
        snap.summary.ready_interceptors,
    );
    if *cache == Some(fp) {
        return;
    }
    *cache = Some(fp);
    let line = format_air_pill_line(&snap.summary);
    for mut t in &mut q {
        crate::gui::style::widgets::set_text_if_changed(&mut t, line.clone());
    }
}

/// Red pulse while inbound threats exist (border tint on the AIR zone).
fn sync_ops_strip_air_pulse_system(
    snap: Option<Res<AirPictureSnapshot>>,
    palette: Res<UiPalette>,
    mut q: Query<&mut BorderColor, With<super::ops_strip::OpsStripAirZone>>,
) {
    let inbound = snap
        .as_deref()
        .map(|s| s.summary.inbound)
        .unwrap_or(0);
    let border = if inbound > 0 {
        let d = palette.danger;
        BorderColor::all(Color::srgba_u8(d.r, d.g, d.b, 255))
    } else {
        BorderColor::all(Color::NONE)
    };
    for mut b in &mut q {
        *b = border;
    }
}

fn sync_air_tray_body_system(
    tray: Res<ContextTrayState>,
    snap: Option<Res<AirPictureSnapshot>>,
    coverage: Option<Res<AirCoverageSnapshot>>,
    profiles: Option<Res<AirElevationProfileBook>>,
    lenses: Res<AirLensState>,
    mut body_q: Query<&mut Text, With<ContextTrayBodyLine>>,
) {
    if tray.active_tab != ContextTrayTab::Air {
        return;
    }
    let body = match snap.as_deref() {
        Some(s) => format_air_tray_body(
            s,
            lenses.altitude_band,
            lenses.selected_track_id,
            coverage.as_deref(),
            profiles.as_deref(),
        ),
        None => "AIR\n(waiting for air picture)".into(),
    };
    for mut text in &mut body_q {
        crate::gui::style::widgets::set_text_if_changed(&mut text, body.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_activates_lenses() {
        let mut l = AirLensState::default();
        l.activate_from_pill();
        assert!(l.coverage && l.minimap_air);
        assert!(!l.arcs);
    }
}
