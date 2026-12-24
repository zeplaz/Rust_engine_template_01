//! Ops strip (top bar): time + speed controls, Fire Control, the latest alert, the Power /
//! Weather / Air status chips (click for a card, see [`super::ops_strip_chips`]) and the map
//! toggle. Every text on the strip is one fixed-shape line: it never wraps under the border.

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::ui_widgets::Button;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::view_authority::commit_world_main_map_focus;
use crate::gui::UiPalette;
use crate::render::view_runtime::{ViewProjectionAuthority, ViewRuntimeTrace};
use crate::systems::sim_control::SimControlState;

use super::context_tray::{ContextTrayState, ContextTrayTab, open_alerts_tray};

pub struct OpsStripPlugin;

impl Plugin for OpsStripPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ZoneShadeToggle>()
            .init_resource::<OpsStripIntelFocusRequest>()
            .init_resource::<super::ops_strip_chips::OpsStripDropdown>()
            .init_resource::<super::ops_strip_chips::PowerChipDetail>()
            .init_resource::<super::ops_strip_chips::WeatherChipDetail>()
            .configure_sets(Update, OpsStripZoneLinesSet)
            .add_systems(
                Update,
                (
                    ops_strip_zone_click_system,
                    ops_strip_time_action_click_system,
                    ops_strip_fire_control_click_system,
                    sync_ops_fire_jewel_lit,
                    apply_ops_strip_intel_focus_system
                        .before(crate::gui::tactical::map_camera::MapCameraSystemSet::ApplyInput),
                    update_ops_strip_zone_lines_system.in_set(OpsStripZoneLinesSet),
                    super::ops_strip_chips::sync_power_chip_system.in_set(OpsStripZoneLinesSet),
                    super::ops_strip_chips::sync_weather_chip_system.in_set(OpsStripZoneLinesSet),
                    super::ops_strip_chips::sync_ops_strip_dropdown_system.after(OpsStripZoneLinesSet),
                    sync_ops_strip_zone_hover_system,
                    sync_ops_strip_minimap_label,
                    zone_shade_toggle_click_system,
                    sync_zone_shade_toggle_label,
                )
                    .run_if(in_simulation_or_editor),
            );
    }
}

pub const OPS_STRIP_TOP_OFFSET_PX: f32 = 2.0;

/// Ops strip zones: time | alerts | power | weather | air | map. (Intel lives in the bottom
/// tray's Intel tab; the strip only carries what changes the next decision.)
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpsStripZone {
    Time,
    Alerts,
    /// Opens the weather card.
    Weather,
    /// Opens the grid card.
    Power,
    /// AD-11 — opens Air tray + coverage lens.
    Air,
    /// Opens / closes the minimap window.
    Minimap,
}

/// Ops-strip time transport controls (slow / pause / fast / reset 1×).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpsStripTimeAction {
    Slower,
    TogglePause,
    Faster,
    Reset1x,
}

/// Opens the Fire Control strike-package panel from play chrome.
#[derive(Component)]
pub struct OpsStripFireControlButton;

#[derive(Component)]
pub struct OpsStripTime;

#[derive(Component)]
pub struct OpsStripAlerts;

#[derive(Component)]
pub struct OpsStripWeather;

#[derive(Component)]
pub struct OpsStripPower;

/// AD-11 AIR pill text.
#[derive(Component)]
pub struct OpsStripAir;

/// Marker on the AIR zone button (pulse border while inbound).
#[derive(Component)]
pub struct OpsStripAirZone;

/// Filter control on the ops strip. One flag, not a window.
#[derive(Component)]
pub struct ZoneShadeToggleButton;

#[derive(Component)]
pub struct ZoneShadeToggleLabel;

#[derive(Resource, Clone, Copy, Debug)]
pub struct ZoneShadeToggle {
    pub visible: bool,
}

impl Default for ZoneShadeToggle {
    fn default() -> Self {
        Self { visible: false }
    }
}

#[derive(Component)]
pub struct OpsStripMinimapToggleLabel;

#[derive(Component)]
pub struct OpsStripAlertBadge;

#[derive(Component)]
pub struct OpsStripAlertBadgeText;

/// One-shot camera focus request (event-log rows and capture tools point the map at a world position).
#[derive(Resource, Default, Debug)]
pub struct OpsStripIntelFocusRequest {
    pub pending_world: Option<Vec2>,
}

/// Ordering anchor for ops-strip zone line refresh (S7P grid toast runs after).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct OpsStripZoneLinesSet;

/// UI-2 — readable clock line from game-clock seconds ([`crate::systems::sim_control::SimDayClock::clock_secs`]):
/// a 24 h face whatever the day length.
/// Fixed width for a given day count: speed is padded and the pause flag keeps its slot, so the
/// strip does not shift when either changes.
#[must_use]
pub fn format_sim_tick_line(sim_secs: u64, paused: bool, speed: f32) -> String {
    let day = sim_secs / 86_400 + 1;
    let tod = sim_secs % 86_400;
    let hh = tod / 3_600;
    let mm = (tod % 3_600) / 60;
    let speed = format!("×{speed:.0}");
    let run = if paused { "PAUSED" } else { "" };
    format!("Day {day} {hh:02}:{mm:02} {speed:<4} {run:<6}")
}

#[derive(Default, Clone)]
struct OpsStripZoneCache {
    time_fp: Option<(u64, bool, i32)>,
    alerts_fp: Option<(u32, u64, usize)>,
}

/// Clock + the latest alert on the strip (sim clock and player event log only; the chips have
/// their own systems in [`super::ops_strip_chips`]).
fn update_ops_strip_zone_lines_system(
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
    ctrl: Res<SimControlState>,
    player_log: Option<Res<crate::sim::effects::PlayerEventLog>>,
    mut qs: ParamSet<(
        Query<&mut Text, With<OpsStripTime>>,
        Query<&mut Text, With<OpsStripAlerts>>,
        Query<&mut Text, With<OpsStripAlertBadgeText>>,
    )>,
    mut tips: Query<(&OpsStripZone, &mut crate::gui::style::widgets::UiTooltip)>,
    mut cache: Local<OpsStripZoneCache>,
) {
    // The line shows minutes: re-shape it only when the minute (or pause / speed) changes.
    let sim_secs = day_clock.as_deref().map_or(0, crate::systems::sim_control::SimDayClock::clock_secs);
    let time_fp = (sim_secs / 60, ctrl.paused, (ctrl.speed * 100.0).round() as i32);
    if cache.time_fp != Some(time_fp) {
        cache.time_fp = Some(time_fp);
        let line = format_sim_tick_line(sim_secs, ctrl.paused, ctrl.speed);
        for mut t in qs.p0().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, line.clone());
        }
    }
    let empty = crate::sim::effects::PlayerEventLog::default();
    let log = player_log.as_deref().unwrap_or(&empty);
    let (p0, p1) = crate::sim::effects::ops_strip_alert_tier_counts(log);
    let alerts_fp = (log.unread_crit, log.rows.back().map_or(0, |r| r.effect_id), p0 + p1);
    if cache.alerts_fp != Some(alerts_fp) {
        cache.alerts_fp = Some(alerts_fp);
        let line = crate::sim::effects::format_ops_strip_alert_text(log);
        for mut t in qs.p1().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, line.clone());
        }
        let full = crate::sim::effects::ops_strip_alert_full_text(log);
        for (_, mut tip) in tips.iter_mut().filter(|(zone, _)| **zone == OpsStripZone::Alerts) {
            tip.0.clone_from(&full);
        }
        // The badge counts the same alerts the line names (it used to count missions).
        let badge = format_ops_strip_alert_badge(p0 + p1);
        for mut t in qs.p2().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, badge.clone());
        }
    }
}

fn zone_shade_toggle_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<ZoneShadeToggleButton>)>,
    mut shade: ResMut<ZoneShadeToggle>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            shade.visible = !shade.visible;
        }
    }
}

fn sync_zone_shade_toggle_label(
    shade: Res<ZoneShadeToggle>,
    mut text: Query<&mut Text, With<ZoneShadeToggleLabel>>,
) {
    if !shade.is_changed() {
        return;
    }
    let label = if shade.visible { "SHADE ON" } else { "SHADE" };
    for mut line in &mut text {
        crate::gui::style::widgets::set_text_if_changed(&mut line, label);
    }
}

fn ops_strip_zone_click_system(
    q: Query<(&DeprecatedInteraction, &OpsStripZone), Changed<DeprecatedInteraction>>,
    mut tray: ResMut<ContextTrayState>,
    mut dropdown: ResMut<super::ops_strip_chips::OpsStripDropdown>,
    mut minimap: ResMut<crate::gui::MinimapShellState>,
    mut air_lenses: ResMut<super::air_defense_hud::AirLensState>,
) {
    for (interaction, zone) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        match zone {
            OpsStripZone::Alerts => {
                open_alerts_tray(tray.as_mut());
            }
            OpsStripZone::Weather | OpsStripZone::Power => dropdown.toggle(*zone),
            OpsStripZone::Air => {
                if tray.active_tab == ContextTrayTab::Air
                    && tray.panel_state != super::panel_state::HudPanelState::Collapsed
                {
                    air_lenses.altitude_band = air_lenses.altitude_band.cycle();
                    air_lenses.arcs = !air_lenses.arcs;
                } else {
                    super::air_defense_hud::open_air_tray(tray.as_mut(), air_lenses.as_mut());
                }
            }
            OpsStripZone::Minimap => {
                // Closed or minimized → open full; open → close.
                if minimap.visible && !minimap.minimized {
                    minimap.visible = false;
                } else {
                    minimap.visible = true;
                    minimap.minimized = false;
                }
                minimap.sync_layout_rects_from_panel_origin();
                minimap.sync_panel_viewport_suggestion_from_layout();
            }
            // The readout is read-only: a stray click on the bar must not drop a x50 run to x1.
            // Speed changes only through the transport buttons (slower / pause / faster / 1x).
            OpsStripZone::Time => {}
        }
    }
}

fn ops_strip_time_action_click_system(
    q: Query<(&DeprecatedInteraction, &OpsStripTimeAction), Changed<DeprecatedInteraction>>,
    mut ctrl: ResMut<SimControlState>,
) {
    for (interaction, action) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        match action {
            OpsStripTimeAction::Slower => ctrl.nudge_speed_slower(),
            OpsStripTimeAction::TogglePause => ctrl.paused = !ctrl.paused,
            OpsStripTimeAction::Faster => ctrl.nudge_speed_faster(),
            OpsStripTimeAction::Reset1x => ctrl.reset_speed_1x(),
        }
    }
}

fn ops_strip_fire_control_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<OpsStripFireControlButton>)>,
    mut ui: ResMut<crate::combat::fire_mission::FireControlUiState>,
) {
    for interaction in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            ui.panel_open = !ui.panel_open;
        }
    }
}

fn sync_ops_fire_jewel_lit(
    ui: Res<crate::combat::fire_mission::FireControlUiState>,
    mut lamps: Query<&mut crate::gui::style::JewelLamp, With<OpsStripFireControlButton>>,
) {
    for mut lamp in &mut lamps {
        if lamp.lit != ui.panel_open {
            lamp.lit = ui.panel_open;
        }
    }
}

fn apply_ops_strip_intel_focus_system(
    mut req: ResMut<OpsStripIntelFocusRequest>,
    mut authority: ResMut<ViewProjectionAuthority>,
    mut trace: ResMut<ViewRuntimeTrace>,
) {
    let Some(world) = req.pending_world.take() else {
        return;
    };
    commit_world_main_map_focus(authority.as_mut(), trace.as_mut(), world);
}

fn sync_ops_strip_zone_hover_system(
    palette: Res<UiPalette>,
    mut zones: Query<
        (&DeprecatedInteraction, &mut BorderColor, &mut Node),
        (With<Button>, With<OpsStripZone>),
    >,
) {
    let hot = palette.bevy_accent_hot();
    let idle = palette.bevy_border_subtle();
    for (interaction, mut border, mut node) in &mut zones {
        let emphasized = matches!(*interaction, DeprecatedInteraction::Hovered | DeprecatedInteraction::Pressed);
        *border = if emphasized {
            BorderColor::all(hot)
        } else {
            BorderColor::all(idle)
        };
        node.border = UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER));
    }
}

#[must_use]
pub fn format_ops_strip_alert_badge(count: usize) -> String {
    if count > 99 {
        "99+".to_string()
    } else {
        format!("{count}")
    }
}

/// MAP button reads open (▣) or closed / minimized (◻).
fn sync_ops_strip_minimap_label(
    minimap: Res<crate::gui::MinimapShellState>,
    mut text: Query<&mut Text, With<OpsStripMinimapToggleLabel>>,
) {
    if !minimap.is_changed() {
        return;
    }
    let label = if minimap.visible && !minimap.minimized {
        "Map · On"
    } else {
        "Map"
    };
    for mut line in &mut text {
        crate::gui::style::widgets::set_text_if_changed(&mut line, label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sim_tick_line_format() {
        assert_eq!(format_sim_tick_line(42, false, 1.0), "Day 1 00:00 ×1         ");
        assert!(format_sim_tick_line(90_000, true, 10.0).contains("PAUSED"));
        // Fixed width within a day count: pause and speed do not move the strip.
        let w = format_sim_tick_line(42, false, 1.0).chars().count();
        assert_eq!(format_sim_tick_line(42, true, 50.0).chars().count(), w);
        assert!(format_sim_tick_line(90_000, true, 10.0).starts_with("Day 2"));
    }

    /// "Truck yard full: 17 trucks wait for a fr" was all the strip ever showed.
    #[test]
    fn a_long_alert_shows_its_first_sentence_and_the_rest_on_hover() {
        use crate::sim::effects::{PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity};
        let label = crate::economy::logistics::orders::fleet_arrival::yard_full_text(17);
        let mut log = PlayerEventLog::default();
        log.rows.push_back(PlayerEventRow {
            tick: 1,
            category: PlayerEventCategory::Build,
            severity: PlayerEventSeverity::Warn,
            label: label.clone(),
            target_ref: String::new(),
            effect_id: 1,
            parent_id: None,
            dispatch_ok: true,
        });
        let mut app = App::new();
        app.insert_resource(log).init_resource::<SimControlState>().add_systems(Update, update_ops_strip_zone_lines_system);
        let line = app.world_mut().spawn((Text::new(""), OpsStripAlerts)).id();
        let zone = app.world_mut().spawn((OpsStripZone::Alerts, crate::gui::style::widgets::UiTooltip(String::new()))).id();
        app.update();
        assert_eq!(app.world().get::<Text>(line).unwrap().0, "Truck yard full: 17 trucks wait for a free bay.");
        assert_eq!(app.world().get::<crate::gui::style::widgets::UiTooltip>(zone).unwrap().0, label);
    }

    #[test]
    fn ops_strip_alert_badge_count_only() {
        assert_eq!(format_ops_strip_alert_badge(0), "0");
        assert_eq!(format_ops_strip_alert_badge(42), "42");
        assert_eq!(format_ops_strip_alert_badge(100), "99+");
    }

}
