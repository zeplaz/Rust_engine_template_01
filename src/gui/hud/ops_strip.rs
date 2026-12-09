//! Ops strip (top bar): time + speed controls, alerts badge, intel focus, weather and power read-outs,
//! Fire Control button and the zone-shade filter toggle.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;
use bevy::ui_widgets::Button;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::view_authority::commit_world_main_map_focus;
use crate::gui::{
    UiPalette,
    WorldRepresentationFrame,
};
use crate::render::view_runtime::{ViewProjectionAuthority, ViewRuntimeTrace};
use crate::strategic::{
    ActiveMissions, NarrativeObservationBus, StrategicOverlayDisplayPolicy, WorldFields,
};
use crate::systems::sim_control::{SimControlState, SimTimeMicros};
use crate::entities::production::power::failure_modes::RenewableWeatherFactors;
use crate::entities::production::power::PowerFlowBook;
use crate::systems::weather::{
    format_ops_power_derate_line, format_tactical_wx_line, WeatherPlayerReadFrame,
    WeatherPrecipVisualSample,
};

use super::context_tray::{ContextTrayState, ContextTrayTab, open_alerts_tray};

pub struct OpsStripPlugin;

impl Plugin for OpsStripPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ZoneShadeToggle>()
            .init_resource::<OpsStripIntelFocusRequest>()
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
                    sync_ops_strip_zone_hover_system,
                    sync_ops_strip_alert_badge_system,
                    sync_ops_strip_minimap_label,
                    zone_shade_toggle_click_system,
                    sync_zone_shade_toggle_label,
                )
                    .run_if(in_simulation_or_editor),
            );
    }
}

const INTEL_FOCUS_CHUNK_TILE_PX: f32 = 32.0;

pub const OPS_STRIP_TOP_OFFSET_PX: f32 = 2.0;

/// P1 ops strip zones: time | alerts | intel | weather | power | air | tray affordance.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpsStripZone {
    Time,
    Alerts,
    Intel,
    Weather,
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
pub struct OpsStripIntel;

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

#[derive(Resource, Default, Debug)]
pub struct OpsStripIntelFocusRequest {
    pub pending_world: Option<Vec2>,
}

fn request_intel_focus(
    tray: &mut ContextTrayState,
    world: &WorldRepresentationFrame,
    intel_req: &mut OpsStripIntelFocusRequest,
) {
    tray.on_tab_pressed(ContextTrayTab::Intel);
    let tile = INTEL_FOCUS_CHUNK_TILE_PX;
    let fc = world.focus_chunk;
    intel_req.pending_world = Some(Vec2::new(
        fc.x as f32 * tile + tile * 0.5,
        fc.y as f32 * tile + tile * 0.5,
    ));
}

/// Ordering anchor for ops-strip zone line refresh (S7P grid toast runs after).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct OpsStripZoneLinesSet;

/// UI-2 — readable clock line (no `T+` / `v=` codes) from sim seconds (speed-scaled sim time,
/// not the per-frame tick: the clock runs x50 faster at x50).
#[must_use]
pub fn format_sim_tick_line(sim_secs: u64, paused: bool, speed: f32) -> String {
    let day = sim_secs / 86_400 + 1;
    let tod = sim_secs % 86_400;
    let hh = tod / 3_600;
    let mm = (tod % 3_600) / 60;
    let run = if paused { "Paused" } else { "Running" };
    format!("Day {day} · {hh:02}:{mm:02} · ×{speed:.0} · {run}")
}

#[derive(Default, Clone)]
struct OpsStripZoneCache {
    time_fp: Option<(u64, bool, i32)>,
    time_line: String,
    alerts_fp: Option<(usize, u32, u32, u64)>,
    alerts_line: String,
    intel_fp: Option<(bool, i32, i32)>,
    intel_line: String,
    weather_fp: Option<(i32, i32, i32)>,
    weather_line: String,
    power_fp: Option<i32>,
    power_line: String,
}

/// Sim clock / control / overlay policy for ops strip lines.
#[derive(SystemParam)]
pub struct OpsStripSimInputs<'w> {
    sim_time: Res<'w, SimTimeMicros>,
    ctrl: Res<'w, SimControlState>,
    policy: Res<'w, StrategicOverlayDisplayPolicy>,
}

/// Optional intel / weather / power surfaces for ops strip lines.
#[derive(SystemParam)]
pub struct OpsStripDomainReads<'w> {
    logistics: Option<Res<'w, crate::strategic::LogisticsAiRuntime>>,
    missions: Option<Res<'w, ActiveMissions>>,
    narrative: Option<Res<'w, NarrativeObservationBus>>,
    player_log: Option<Res<'w, crate::sim::effects::PlayerEventLog>>,
    weather: Option<Res<'w, WeatherPrecipVisualSample>>,
    wx_read: Option<Res<'w, WeatherPlayerReadFrame>>,
    renewables: Option<Res<'w, RenewableWeatherFactors>>,
    world_fields: Option<Res<'w, WorldFields>>,
    night_district: Option<Res<'w, crate::render::PowerNightDistrictPresentation>>,
    /// PG-17 — served share when the flow book is live.
    power_flow: Option<Res<'w, PowerFlowBook>>,
}

/// Window + text queries + cache for ops strip zone lines.
#[derive(SystemParam)]
pub struct OpsStripUiOutputs<'w, 's> {
    window: Query<'w, 's, &'static Window, With<bevy::window::PrimaryWindow>>,
    qs: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, &'static mut Text, With<OpsStripTime>>,
            Query<'w, 's, &'static mut Text, With<OpsStripAlerts>>,
            Query<'w, 's, &'static mut Text, With<OpsStripIntel>>,
            Query<'w, 's, &'static mut Text, With<OpsStripWeather>>,
            Query<'w, 's, &'static mut Text, With<OpsStripPower>>,
        ),
    >,
    cache: Local<'s, OpsStripZoneCache>,
}

fn update_ops_strip_zone_lines_system(
    sim: OpsStripSimInputs,
    domains: OpsStripDomainReads,
    ui: OpsStripUiOutputs,
) {
    let OpsStripSimInputs {
        sim_time,
        ctrl,
        policy,
    } = sim;
    let OpsStripDomainReads {
        logistics,
        missions,
        narrative,
        player_log,
        weather,
        wx_read,
        renewables,
        world_fields,
        night_district,
        power_flow,
    } = domains;
    let OpsStripUiOutputs {
        window,
        mut qs,
        mut cache,
    } = ui;

    // The tick readout only needs ~15 Hz: re-shaping the text every sim tick costs more than
    // everything else on the strip (bevy_ui text layout).
    // The line shows minutes: re-shape it only when the minute (or pause / speed) changes.
    let sim_secs = sim_time.0 / 1_000_000;
    let time_fp = (sim_secs / 60, ctrl.paused, (ctrl.speed * 100.0).round() as i32);
    if cache.time_fp != Some(time_fp) {
        cache.time_fp = Some(time_fp);
        cache.time_line = format_sim_tick_line(sim_secs, ctrl.paused, ctrl.speed);
        for mut t in qs.p0().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, cache.time_line.clone());
        }
    }

    let n_m = missions.as_deref().map(|m| m.missions.len()).unwrap_or(0);
    let narrative_fp = narrative
        .as_deref()
        .and_then(|b| b.recent.back())
        .map(|o| o.generated_text.len() as u32)
        .unwrap_or(0);
    let crit_unread = player_log.as_deref().map(|l| l.unread_crit).unwrap_or(0);
    let last_event_id = player_log
        .as_deref()
        .and_then(|l| l.rows.back().map(|r| r.effect_id))
        .unwrap_or(0);
    let alerts_fp = (n_m, narrative_fp, crit_unread, last_event_id);
    if cache.alerts_fp != Some(alerts_fp) {
        cache.alerts_fp = Some(alerts_fp);
        cache.alerts_line = crate::sim::effects::format_ops_strip_alerts_line(
            n_m,
            player_log.as_deref().unwrap_or(&crate::sim::effects::PlayerEventLog::default()),
        );
        for mut t in qs.p1().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, cache.alerts_line.clone());
        }
    }

    let log = logistics.as_deref();
    let intel_fp = (
        policy.apply_routing_congestion,
        // Fingerprint at the displayed precision (`{:.2}`), not finer: sub-display changes
        // re-shaped identical text every frame. `mean_edge_damage` is not shown here.
        (log.map(|l| l.congestion_proxy).unwrap_or(0.0) * 100.0).round() as i32,
        0,
    );
    if cache.intel_fp != Some(intel_fp) {
        cache.intel_fp = Some(intel_fp);
        let congestion = log.map(|l| l.congestion_proxy).unwrap_or(0.0);
        cache.intel_line = format!(
            "Intel · routes {} · load {:.0}%",
            if policy.apply_routing_congestion {
                "on"
            } else {
                "off"
            },
            (congestion * 100.0).clamp(0.0, 999.0),
        );
        for mut t in qs.p2().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, cache.intel_line.clone());
        }
    }

    let w = weather.as_deref();
    let read = wx_read.as_deref();
    let weather_fp = if let Some(r) = read.filter(|r| r.ready) {
        (
            (r.display.wind_mps.length() * 10.0).round() as i32,
            (r.display.rain_mm_h * 10.0).round() as i32,
            (r.display.visibility_m / 100.0).round() as i32,
        )
    } else {
        (
            (w.map(|s| s.rain).unwrap_or(0.0) * 100.0).round() as i32,
            (w.map(|s| s.snow).unwrap_or(0.0) * 100.0).round() as i32,
            (w.map(|s| s.fog).unwrap_or(0.0) * 100.0).round() as i32,
        )
    };
    if cache.weather_fp != Some(weather_fp) {
        cache.weather_fp = Some(weather_fp);
        // UI-2: never emit compact codes (`r0.0`); drop detail before inventing raw numbers.
        let narrow = window
            .single()
            .map(|win| win.width() < 1280.0)
            .unwrap_or(false);
        cache.weather_line = if let Some(r) = read.filter(|r| r.ready) {
            if narrow {
                let rain = r.display.rain_mm_h;
                let wind = r.display.wind_mps.length();
                if rain > 0.05 {
                    format!("Weather · rain {rain:.0} mm/h")
                } else if wind > 0.5 {
                    format!("Weather · wind {wind:.0} m/s")
                } else {
                    "Weather · clear".into()
                }
            } else {
                format!("Weather · {}", format_tactical_wx_line(&r.display))
            }
        } else {
            let rain = w.map(|s| s.rain).unwrap_or(0.0);
            let snow = w.map(|s| s.snow).unwrap_or(0.0);
            if snow > 0.05 {
                format!("Weather · snow {:.0}%", snow * 100.0)
            } else if rain > 0.05 {
                format!("Weather · rain {:.0}%", rain * 100.0)
            } else {
                "Weather · —".into()
            }
        };
        for mut t in qs.p3().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, cache.weather_line.clone());
        }
    }

    // Prefer live grid served share (PG-17); fall back to world-field scarcity proxy.
    let power_proxy = power_flow
        .as_ref()
        .and_then(|f| {
            let demand: f32 = f.islands.iter().map(|i| i.demand_mw).sum();
            let served: f32 = f.islands.iter().map(|i| i.served_mw).sum();
            if demand > f32::EPSILON {
                Some((served / demand).clamp(0.0, 1.0))
            } else if !f.islands.is_empty() {
                Some(1.0)
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            let scarcity = world_fields.as_deref().map(|f| f.resource_scarcity).unwrap_or(0.5);
            (1.0 - scarcity).clamp(0.0, 1.0)
        });
    let wind_f = renewables
        .as_ref()
        .filter(|r| r.wind_n > 0)
        .map(|r| r.wind_mean)
        .unwrap_or(1.0);
    let solar_f = renewables
        .as_ref()
        .filter(|r| r.solar_n > 0)
        .map(|r| r.solar_mean)
        .unwrap_or(1.0);
    let island_offline = night_district
        .as_ref()
        .map(|n| n.offline_buildings)
        .unwrap_or(0);
    let power_fp = (power_proxy * 100.0).round() as i32
        + (wind_f * 100.0).round() as i32 * 1_000
        + (solar_f * 100.0).round() as i32 * 1_000_000
        + island_offline as i32 * 10_000_000;
    if cache.power_fp != Some(power_fp) {
        cache.power_fp = Some(power_fp);
        cache.power_line = format!(
            "{}{}",
            format_ops_power_derate_line(power_proxy * 100.0, wind_f, solar_f),
            crate::render::format_power_island_ops_suffix(island_offline)
        );
        for mut t in qs.p4().iter_mut() {
            crate::gui::style::widgets::set_text_if_changed(&mut t, cache.power_line.clone());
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
    mut intel_req: ResMut<OpsStripIntelFocusRequest>,
    world: Option<Res<WorldRepresentationFrame>>,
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
            OpsStripZone::Intel => {
                if let Some(w) = world.as_deref() {
                    request_intel_focus(tray.as_mut(), w, intel_req.as_mut());
                }
            }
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
            OpsStripZone::Time | OpsStripZone::Weather | OpsStripZone::Power => {}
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

fn sync_ops_strip_alert_badge_system(
    missions: Option<Res<ActiveMissions>>,
    mut count_q: Query<&mut Text, With<OpsStripAlertBadgeText>>,
) {
    let count = missions.as_deref().map(|m| m.missions.len()).unwrap_or(0);
    let label = format_ops_strip_alert_badge(count);
    for mut text in &mut count_q {
        crate::gui::style::widgets::set_text_if_changed(&mut text, label.clone());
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
        assert_eq!(
            format_sim_tick_line(42, false, 1.0),
            "Day 1 · 00:00 · ×1 · Running"
        );
        assert!(format_sim_tick_line(90_000, true, 10.0).contains("Paused"));
        assert!(format_sim_tick_line(90_000, true, 10.0).starts_with("Day 2"));
    }

    #[test]
    fn ops_strip_alert_badge_count_only() {
        assert_eq!(format_ops_strip_alert_badge(0), "0");
        assert_eq!(format_ops_strip_alert_badge(42), "42");
        assert_eq!(format_ops_strip_alert_badge(100), "99+");
    }

}
