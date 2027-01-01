//! Ops strip status chips (Power, Weather) and their drop-down detail card.
//!
//! The strip shows one short, fixed-shape value per chip (`PWR 96%`, `WX 6 m/s`) so it never
//! grows, wraps or slides when numbers change; a click on the chip opens a card under it with the
//! full read-out. One narrow system per chip writes that chip's text and its detail lines (the
//! only writer: trip / island toasts no longer overwrite the strip text, they colour the chip and
//! lead its card).

use bevy::prelude::*;
use bevy::ui::{ComputedNode, FocusPolicy, UiGlobalTransform};

use crate::economy::activation::grid_overload_ux::GridOverloadToastState;
use crate::entities::production::power::failure_modes::RenewableWeatherFactors;
use crate::entities::production::power::{IslandFlow, PowerFlowBook};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::render::PowerNightDistrictPresentation;
use crate::systems::weather::{format_tactical_wx_line, WeatherPlayerReadFrame};
use crate::systems::sim_control::SimTick;

use super::ops_strip::{OpsStripPower, OpsStripWeather, OpsStripZone};

/// Which chip's card is open (one at a time). Toggled by the strip click system.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OpsStripDropdown {
    pub open: Option<OpsStripZone>,
}

impl OpsStripDropdown {
    pub fn toggle(&mut self, zone: OpsStripZone) {
        self.open = if self.open == Some(zone) { None } else { Some(zone) };
    }
}

/// Power chip card lines (written only by [`sync_power_chip_system`]).
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PowerChipDetail(pub Vec<String>);

/// Weather chip card lines (written only by [`sync_weather_chip_system`]).
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct WeatherChipDetail(pub Vec<String>);

/// What the power chip and its card say.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerChipView {
    pub chip: String,
    pub alarm: bool,
    pub detail: Vec<String>,
}

/// Chip + card for the grid: served share of demand over every live island, offline buildings,
/// renewable derate and the latest protection trip.
#[must_use]
pub fn power_chip_view(
    flow: Option<&PowerFlowBook>,
    wind: f32,
    solar: f32,
    offline: u32,
    trip: Option<&str>,
) -> PowerChipView {
    let grids: Vec<_> = flow.into_iter().flat_map(|f| &f.islands)
        .filter(|i| i.demand_mw > 0.0 || i.plants > 0)
        .collect();
    let demand = grids.iter().map(|i| i.demand_mw).sum::<f32>();
    let served = grids.iter().map(|i| i.served_mw - i.weak_mw).sum::<f32>();
    let shed = grids.iter().map(|i| i.shed_mw).sum::<f32>();
    let in_trouble = |i: &IslandFlow| i.frequency.label() != "Normal" || i.low_sites > 0;
    let unstable = grids.iter().any(|i| in_trouble(i));
    let share = (demand > f32::EPSILON).then(|| (served / demand).clamp(0.0, 1.0));
    let alarm = trip.is_some() || offline > 0 || unstable || share.is_some_and(|s| s < 0.9);
    let chip = match share {
        Some(s) => format!("Power {:>3.0}%{}", s * 100.0, if alarm { " !" } else { "" }),
        None => "Power —".to_owned(),
    };
    let mut detail = Vec::new();
    if let Some(msg) = trip {
        detail.push(format!("Trip: {msg}"));
    }
    match share {
        Some(s) => detail.push(format!("Served {served:.0} of {demand:.0} MW ({:.0} %)", s * 100.0)),
        None => detail.push("No grid demand yet".to_owned()),
    }
    detail.push(format!("Grids: {}", grids.len()));
    // Bound the dropdown even on a fragmented map. A selected line always shows its own grids.
    const MAX_GRIDS: usize = 4;
    let urgent = grids.iter().filter(|i| in_trouble(i));
    let normal = grids.iter().filter(|i| !in_trouble(i));
    for island in urgent.chain(normal).take(MAX_GRIDS) {
        detail.push(super::power_grid_copy::island_readout(island));
    }
    if grids.len() > MAX_GRIDS {
        detail.push(format!("{} more grids. Select a line for details.", grids.len() - MAX_GRIDS));
    }
    if shed > 0.0 {
        detail.push(format!("Shed: {shed:.0} MW (low-priority loads)"));
    }
    if offline > 0 {
        detail.push(format!("Offline buildings: {offline}"));
    }
    if wind < 0.95 || solar < 0.95 {
        detail.push(format!("Renewables derated: wind {:.0} %, solar {:.0} %", wind * 100.0, solar * 100.0));
    }
    detail.push("Click a line or yard on the map for its card".to_owned());
    PowerChipView { chip, alarm, detail }
}

/// Power chip text / colour and its card lines (grid domain only).
#[allow(clippy::too_many_arguments)]
pub fn sync_power_chip_system(
    flow: Option<Res<PowerFlowBook>>,
    renewables: Option<Res<RenewableWeatherFactors>>,
    night: Option<Res<PowerNightDistrictPresentation>>,
    toast: Option<Res<GridOverloadToastState>>,
    tick: Option<Res<SimTick>>,
    palette: Option<Res<UiPalette>>,
    mut chip: Query<(&mut Text, &mut TextColor), With<OpsStripPower>>,
    mut detail: ResMut<PowerChipDetail>,
) {
    let r = renewables.as_deref();
    let wind = r.filter(|r| r.wind_n > 0).map_or(1.0, |r| r.wind_mean);
    let solar = r.filter(|r| r.solar_n > 0).map_or(1.0, |r| r.solar_mean);
    let offline = night.as_deref().map_or(0, |n| n.offline_buildings);
    let trip = match (toast.as_deref(), tick.as_deref()) {
        (Some(t), Some(k)) if t.active_at(k.0) => Some(t.last_message.as_str()),
        _ => None,
    };
    let view = power_chip_view(flow.as_deref(), wind, solar, offline, trip);
    for (mut text, mut colour) in &mut chip {
        crate::gui::style::widgets::set_text_if_changed(&mut text, view.chip.clone());
        if let Some(p) = palette.as_deref() {
            let want = if view.alarm { p.bevy_accent_hot() } else { p.bevy_fg_data() };
            if colour.0 != want {
                colour.0 = want;
            }
        }
    }
    if detail.0 != view.detail {
        detail.0 = view.detail;
    }
}

/// Chip + card for the weather under the camera.
#[must_use]
pub fn weather_chip_view(read: Option<&WeatherPlayerReadFrame>) -> (String, Vec<String>) {
    let Some(r) = read.filter(|r| r.ready) else {
        return ("Weather —".to_owned(), vec!["Weather field not ready".to_owned()]);
    };
    let s = &r.display;
    let chip = if s.snow {
        "Weather snow".to_owned()
    } else if s.rain_mm_h > 0.05 {
        format!("Weather rain {:.0} mm/h", s.rain_mm_h)
    } else if s.fog > 0.25 {
        "Weather fog".to_owned()
    } else {
        format!("Weather {:.0} m/s", s.wind_mps.length())
    };
    let detail = vec![
        format_tactical_wx_line(s),
        format!("Temperature {:.0} °C, humidity {:.0} %", s.temp_c, s.humidity * 100.0),
        format!("Cloud {:.0} %, pressure {:.0} hPa", s.cloud * 100.0, s.pressure_hpa),
        "At the camera centre".to_owned(),
    ];
    (format!("{chip:<11}"), detail)
}

/// Weather chip text and its card lines (weather domain only).
pub fn sync_weather_chip_system(
    read: Option<Res<WeatherPlayerReadFrame>>,
    mut chip: Query<&mut Text, With<OpsStripWeather>>,
    mut detail: ResMut<WeatherChipDetail>,
) {
    let (line, lines) = weather_chip_view(read.as_deref());
    for mut text in &mut chip {
        crate::gui::style::widgets::set_text_if_changed(&mut text, line.clone());
    }
    if detail.0 != lines {
        detail.0 = lines;
    }
}

#[derive(Component)]
pub struct OpsStripDropdownCard;

#[derive(Component)]
pub struct OpsStripDropdownText;

/// Spawn / move / despawn the open chip's card just under its chip.
#[allow(clippy::too_many_arguments)]
pub fn sync_ops_strip_dropdown_system(
    mut commands: Commands,
    open: Res<OpsStripDropdown>,
    details: (Res<PowerChipDetail>, Res<WeatherChipDetail>),
    chips: Query<(&OpsStripZone, &ComputedNode, &UiGlobalTransform)>,
    mut cards: Query<(Entity, &mut Node), With<OpsStripDropdownCard>>,
    mut texts: Query<&mut Text, With<OpsStripDropdownText>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
) {
    let (power, weather) = details;
    let lines = match open.open {
        Some(OpsStripZone::Power) => Some(&power.0),
        Some(OpsStripZone::Weather) => Some(&weather.0),
        _ => None,
    };
    let anchor = open.open.and_then(|z| chips.iter().find(|(zone, ..)| **zone == z)).map(|(_, node, global)| {
        // Physical px -> logical: the card's left edge under the chip's left edge, top just below.
        let s = node.inverse_scale_factor();
        let half = node.size() * 0.5;
        let centre = global.translation;
        (Val::Px((centre.x - half.x) * s), Val::Px((centre.y + half.y) * s + 4.0))
    });
    let (Some(lines), Some((left, top))) = (lines, anchor) else {
        for (e, _) in &cards {
            commands.entity(e).despawn();
        }
        return;
    };
    let body = lines.join("\n");
    if let Some((_, mut node)) = cards.iter_mut().next() {
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
        if let Some(mut text) = texts.iter_mut().next() {
            crate::gui::style::widgets::set_text_if_changed(&mut text, body);
        }
        return;
    }
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    commands
        .spawn((
            OpsStripDropdownCard,
            Node {
                position_type: PositionType::Absolute,
                left,
                top,
                max_width: Val::Px(360.0),
                padding: UiRect::all(Val::Px(crate::gui::style::UiSpacing::SPACE_SM)),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(crate::gui::style::UiSpacing::FRAME_RADIUS)),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            GlobalZIndex(1300),
        ))
        .with_children(|card| {
            card.spawn((
                OpsStripDropdownText,
                Text::new(body),
                TextFont::from_font_size(crate::gui::style::UiSpacing::TYPE_BODY).with_font(mono.0.clone()),
                TextColor(palette.bevy_primary_text()),
            ));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(demand: f32, served: f32) -> PowerFlowBook {
        PowerFlowBook {
            islands: vec![IslandFlow { demand_mw: demand, served_mw: served, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn power_chip_prioritises_low_frequency_even_when_all_demand_is_served() {
        let mut flow = book(10.0, 10.0);
        for id in 1..=5 {
            flow.islands.push(IslandFlow { id, plants: 1, ..default() });
        }
        flow.islands[5].frequency.hz = 49.25;
        flow.islands[5].frequency.reserve_mw = 3.5;
        let view = power_chip_view(Some(&flow), 1.0, 1.0, 0, None);
        assert!(view.alarm);
        assert_eq!(view.chip, "Power 100% !");
        assert_eq!(view.detail[2], "#5  49.25 Hz Low  Reserve 3.5 MW");
        assert_eq!(view.detail.iter().filter(|line| line.contains(" Hz ")).count(), 4);
        assert!(view.detail.iter().any(|line| line.starts_with("2 more grids")));
    }

    #[test]
    fn power_chip_alarms_when_one_site_has_low_voltage() {
        let mut flow = book(100.0, 100.0);
        for id in 1..=5 {
            flow.islands.push(IslandFlow { id, plants: 1, ..default() });
        }
        (flow.islands[5].low_sites, flow.islands[5].weak_mw) = (1, 4.0);
        let view = power_chip_view(Some(&flow), 1.0, 1.0, 0, None);
        assert!(view.alarm);
        assert_eq!(view.chip, "Power  96% !");
        assert!(view.detail[2].starts_with("#5 "), "its grid comes first: {:?}", view.detail);
    }

    #[test]
    fn power_chip_is_fixed_width_and_alarms_on_trip_offline_or_short() {
        let ok = power_chip_view(Some(&book(100.0, 100.0)), 1.0, 1.0, 0, None);
        let short = power_chip_view(Some(&book(100.0, 62.0)), 1.0, 1.0, 0, None);
        let trip = power_chip_view(Some(&book(100.0, 100.0)), 1.0, 1.0, 0, Some("xfmr 12 tripped"));
        let none = power_chip_view(None, 1.0, 1.0, 0, None);
        assert_eq!(ok.chip, "Power 100%");
        assert!(!ok.alarm);
        assert_eq!(short.chip, "Power  62% !");
        assert!(short.alarm && trip.alarm);
        assert!(none.chip.starts_with("Power"));
        assert!(trip.detail[0].contains("xfmr 12 tripped"), "trip leads the card: {:?}", trip.detail);
        assert!(short.detail.iter().any(|l| l.contains("62 of 100 MW")));
    }

    #[test]
    fn weather_chip_is_short_and_card_has_the_full_read() {
        let mut read = WeatherPlayerReadFrame { ready: true, ..Default::default() };
        read.display.wind_mps = Vec2::new(6.0, 0.0);
        read.display.visibility_m = 9000.0;
        let (chip, detail) = weather_chip_view(Some(&read));
        assert_eq!(chip.trim_end(), "Weather 6 m/s");
        assert!(chip.starts_with("Weather"));
        assert!(detail[0].contains("vis 9.0 km"), "{detail:?}");
        read.display.rain_mm_h = 4.0;
        assert_eq!(weather_chip_view(Some(&read)).0.trim_end(), "Weather rain 4 mm/h");
        read.display.rain_mm_h = 120.0;
        let long = weather_chip_view(Some(&read)).0;
        assert!(long.contains("120 mm/h"), "{long}");
        read.display.snow = true;
        assert_eq!(weather_chip_view(Some(&read)).0.trim_end(), "Weather snow");
        read.display.snow = false;
        read.display.rain_mm_h = 0.0;
        read.display.fog = 0.4;
        assert_eq!(weather_chip_view(Some(&read)).0.trim_end(), "Weather fog");
        let (missing, detail) = weather_chip_view(None);
        assert_eq!(missing, "Weather —");
        assert_eq!(detail, vec!["Weather field not ready".to_string()]);
    }

    #[test]
    fn dropdown_toggles_one_chip_at_a_time() {
        let mut d = OpsStripDropdown::default();
        d.toggle(OpsStripZone::Power);
        assert_eq!(d.open, Some(OpsStripZone::Power));
        d.toggle(OpsStripZone::Weather);
        assert_eq!(d.open, Some(OpsStripZone::Weather));
        d.toggle(OpsStripZone::Weather);
        assert_eq!(d.open, None);
    }
}
