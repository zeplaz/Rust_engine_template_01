//! AD-11 — read-only [`AirPictureSnapshot`] for play UI (UI never writes back).

use bevy::prelude::*;

use super::coverage::{format_coverage_line, AirCoverageSnapshot};
use super::elevation_profile::{format_elevation_profile_block, AirElevationProfileBook};
use super::engagement::EngagementBook;
use super::leak_log::AirLeakEventLog;
use super::sites::{InterceptorSite, RadarKind, RadarSite, SiteMagazine};
use super::tracks::{AirTrackBook, TrackQuality};
use crate::combat::ballistics::InterceptorKind;
use crate::combat::flight_kinematics::FlightClass;
use crate::combat::missile_catalog::AirDefenseCounters;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Altitude band for coverage lens / tray picker (metres).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum AirAltitudeBand {
    #[default]
    Low50,
    Mid500,
    High5k,
    Strat30k,
}

impl AirAltitudeBand {
    #[must_use]
    pub const fn metres(self) -> f32 {
        match self {
            Self::Low50 => 50.0,
            Self::Mid500 => 500.0,
            Self::High5k => 5_000.0,
            Self::Strat30k => 30_000.0,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low50 => "50 m",
            Self::Mid500 => "500 m",
            Self::High5k => "5 km",
            Self::Strat30k => "30 km+",
        }
    }

    #[must_use]
    pub const fn cycle(self) -> Self {
        match self {
            Self::Low50 => Self::Mid500,
            Self::Mid500 => Self::High5k,
            Self::High5k => Self::Strat30k,
            Self::Strat30k => Self::Low50,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirTrackLifecycle {
    Detected,
    Cued,
    Tracked,
    Engaged,
}

impl AirTrackLifecycle {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Detected => "detected",
            Self::Cued => "cued",
            Self::Tracked => "tracked",
            Self::Engaged => "engaged",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AirPictureTrackRow {
    pub id: u64,
    pub flight_id: u64,
    pub faction_slot: u8,
    pub class_guess: FlightClass,
    pub alt_m: f32,
    pub speed_mps: f32,
    /// World tiles (gameplay).
    pub tile: Vec2,
    pub quality: TrackQuality,
    pub from_ew: bool,
    pub from_fc: bool,
    pub lifecycle: AirTrackLifecycle,
    pub assigned_site: Option<Entity>,
    pub interceptors_in_flight: u8,
}

#[derive(Clone, Debug)]
pub struct AirPictureSiteRow {
    pub entity: Entity,
    pub kind_label: &'static str,
    pub role_ew: bool,
    pub role_fc: bool,
    pub role_launcher: bool,
    pub powered: bool,
    pub linked: bool,
    pub channels_used: u8,
    pub channels_max: u8,
    pub magazine: u32,
    pub interceptor: Option<InterceptorKind>,
    pub weapons_hold: bool,
    /// True when a priority defended asset is set on the launcher.
    pub priority_set: bool,
    /// World tiles (gameplay).
    pub tile: Vec2,
    pub range_m: f32,
}

#[derive(Clone, Debug, Default)]
pub struct AirPictureSummary {
    pub inbound: u32,
    pub tracked: u32,
    pub engaged: u32,
    pub killed_session: u64,
    pub leaked_session: u64,
    pub ready_interceptors: u32,
    pub sites_ready: u32,
}

/// Sole-writer snapshot for AIR pill / Air tray / minimap air layer.
#[derive(Resource, Clone, Debug, Default)]
pub struct AirPictureSnapshot {
    pub tracks: Vec<AirPictureTrackRow>,
    pub sites: Vec<AirPictureSiteRow>,
    pub summary: AirPictureSummary,
    /// Recent leak / skip lines for Air tab (from [`AirLeakEventLog`]).
    pub recent_leak_lines: Vec<String>,
    pub revision: u64,
}

#[must_use]
pub fn flight_class_short(c: FlightClass) -> &'static str {
    match c {
        FlightClass::CruiseSubsonic => "cruise",
        FlightClass::CruiseSupersonic => "super",
        FlightClass::SrbmBallistic => "SRBM",
        FlightClass::QuasiBallistic => "quasi",
        FlightClass::HypersonicGlide => "HGV",
        FlightClass::RocketArtillery => "rocket",
        FlightClass::Shell => "shell",
        FlightClass::DroneOneway => "drone",
    }
}

/// Publish read-only air picture after engagement step (Sim → UI).
pub fn publish_air_picture_system(
    clock: Res<SimStepClock>,
    tracks: Res<AirTrackBook>,
    engagements: Res<EngagementBook>,
    counters: Option<Res<AirDefenseCounters>>,
    leak_log: Option<Res<AirLeakEventLog>>,
    radars: Query<(Entity, &RadarSite, &Transform)>,
    interceptors: Query<(Entity, &InterceptorSite, &SiteMagazine, &Transform)>,
    mut snap: ResMut<AirPictureSnapshot>,
) {
    if clock.due == 0 && snap.revision > 0 {
        // Still refresh when tracks/sites change without a sim step (UI open mid-pause).
        if !tracks.is_changed() && !engagements.is_changed() {
            return;
        }
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut out_tracks = Vec::with_capacity(tracks.tracks.len());
    for t in &tracks.tracks {
        let engaged = engagements
            .active
            .iter()
            .filter(|e| e.track_id == t.id || e.threat_flight_id == t.flight_id)
            .collect::<Vec<_>>();
        let lifecycle = if !engaged.is_empty() {
            AirTrackLifecycle::Engaged
        } else if t.quality == TrackQuality::Engage {
            AirTrackLifecycle::Tracked
        } else if t.from_ew && t.from_fc {
            AirTrackLifecycle::Cued
        } else {
            AirTrackLifecycle::Detected
        };
        out_tracks.push(AirPictureTrackRow {
            id: t.id,
            flight_id: t.flight_id,
            faction_slot: t.faction_slot,
            class_guess: t.class_guess,
            alt_m: t.alt_m,
            speed_mps: t.vel_xz.length(),
            tile: t.pos_m / tm,
            quality: t.quality,
            from_ew: t.from_ew,
            from_fc: t.from_fc,
            lifecycle,
            assigned_site: engaged.first().map(|e| e.site),
            interceptors_in_flight: engaged.len() as u8,
        });
    }

    let mut out_sites = Vec::new();
    let mut ready = 0u32;
    let mut sites_ready = 0u32;
    for (e, radar, xf) in &radars {
        let tile = Vec2::new(xf.translation.x, xf.translation.z) / tm;
        let (role_ew, role_fc) = match radar.kind {
            RadarKind::EarlyWarning => (true, false),
            RadarKind::FireControl => (false, true),
        };
        out_sites.push(AirPictureSiteRow {
            entity: e,
            kind_label: if role_ew { "EW radar" } else { "FC radar" },
            role_ew,
            role_fc,
            role_launcher: false,
            powered: radar.powered,
            linked: radar.linked,
            channels_used: 0,
            channels_max: radar.channels,
            magazine: 0,
            interceptor: None,
            weapons_hold: false,
            priority_set: false,
            tile,
            range_m: radar.range_m,
        });
    }
    for (e, site, mag, xf) in &interceptors {
        let tile = Vec2::new(xf.translation.x, xf.translation.z) / tm;
        let free = site.free_channels();
        if site.powered && !site.weapons_hold && free > 0 && mag.rounds > 0 {
            sites_ready = sites_ready.saturating_add(1);
            ready = ready.saturating_add(mag.rounds.min(u32::from(free)));
        }
        // Prefer merging FC radar row if same entity already listed.
        if let Some(row) = out_sites.iter_mut().find(|r| r.entity == e) {
            row.role_launcher = true;
            row.kind_label = site.kind.as_str();
            row.channels_used = site.channels_busy;
            row.channels_max = site.channels_total;
            row.magazine = mag.rounds;
            row.interceptor = Some(site.kind);
            row.powered = site.powered;
            row.linked = site.linked;
            row.weapons_hold = site.weapons_hold;
            row.priority_set = site.priority_asset.is_some();
            row.range_m = site.kind.max_range_m();
        } else {
            out_sites.push(AirPictureSiteRow {
                entity: e,
                kind_label: site.kind.as_str(),
                role_ew: false,
                role_fc: true,
                role_launcher: true,
                powered: site.powered,
                linked: site.linked,
                channels_used: site.channels_busy,
                channels_max: site.channels_total,
                magazine: mag.rounds,
                interceptor: Some(site.kind),
                weapons_hold: site.weapons_hold,
                priority_set: site.priority_asset.is_some(),
                tile,
                range_m: site.kind.max_range_m(),
            });
        }
    }

    let engaged_n = out_tracks
        .iter()
        .filter(|t| t.lifecycle == AirTrackLifecycle::Engaged)
        .count() as u32;
    let tracked_n = out_tracks.len() as u32;
    let inbound = tracked_n; // every hostile track is inbound for v1 picture
    let (killed, leaked) = counters
        .as_deref()
        .map(|c| {
            (
                c.intercepted_by_class.values().sum(),
                c.leaked_by_class.values().sum(),
            )
        })
        .unwrap_or((0, 0));

    let recent_leak_lines = leak_log
        .as_deref()
        .map(|log| {
            log.events
                .iter()
                .rev()
                .take(6)
                .map(|e| {
                    if e.track_or_flight_id > 0 {
                        format!("T{} · {}", e.track_or_flight_id, e.reason.player_line())
                    } else {
                        e.reason.player_line().to_string()
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    snap.tracks = out_tracks;
    snap.sites = out_sites;
    snap.summary = AirPictureSummary {
        inbound,
        tracked: tracked_n,
        engaged: engaged_n,
        killed_session: killed,
        leaked_session: leaked,
        ready_interceptors: ready,
        sites_ready,
    };
    snap.recent_leak_lines = recent_leak_lines;
    snap.revision = snap.revision.saturating_add(1);
}

/// Ops-strip AIR pill line.
#[must_use]
pub fn format_air_pill_line(s: &AirPictureSummary) -> String {
    // Fixed width (counts padded): ready interceptors live in the Air tray the chip opens.
    format!("AIR in {:>2} trk {:>2}", s.inbound.min(99), s.tracked.min(99))
}

/// Bottom-tray Air tab body (peek/expanded).
#[must_use]
pub fn format_air_tray_body(
    snap: &AirPictureSnapshot,
    band: AirAltitudeBand,
    selected: Option<u64>,
    coverage: Option<&AirCoverageSnapshot>,
    profiles: Option<&AirElevationProfileBook>,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "AIR  ·  in {}  ·  eng {}  ·  kill {}  ·  leak {}\nband {}  ·  sites ready {}",
        snap.summary.inbound,
        snap.summary.engaged,
        snap.summary.killed_session,
        snap.summary.leaked_session,
        band.label(),
        snap.summary.sites_ready,
    ));
    if let Some(cov) = coverage {
        lines.push(format_coverage_line(cov, band));
    }
    lines.push("— tracks —".into());
    if snap.tracks.is_empty() {
        lines.push("no tracks".into());
    } else {
        for t in snap.tracks.iter().take(8) {
            let mark = if Some(t.id) == selected { ">" } else { " " };
            let src = match (t.from_ew, t.from_fc) {
                (true, true) => "EW+FC",
                (true, false) => "EW",
                (false, true) => "FC",
                _ => "?",
            };
            lines.push(format!(
                "{mark}T{} {} alt {:.0}m · {:.0} m/s · {} · {}",
                t.id,
                flight_class_short(t.class_guess),
                t.alt_m,
                t.speed_mps,
                t.lifecycle.as_str(),
                src,
            ));
        }
    }
    lines.push("— sites —".into());
    if snap.sites.is_empty() {
        lines.push("no AD sites".into());
    } else {
        for s in snap.sites.iter().take(6) {
            let pwr = if s.powered { "pwr" } else { "off" };
            let link = if s.linked { "lnk" } else { "cut" };
            let hold = if s.weapons_hold { "HOLD" } else { "free" };
            lines.push(format!(
                "{}  ch {}/{}  mag {}  · {} {} · {}",
                s.kind_label, s.channels_used, s.channels_max, s.magazine, pwr, link, hold
            ));
        }
    }
    if snap.summary.leaked_session > 0 || !snap.recent_leak_lines.is_empty() {
        lines.push(format!(
            "— leaks —\nsession {}",
            snap.summary.leaked_session
        ));
        if snap.recent_leak_lines.is_empty() {
            lines.push("  (reasons pending)".into());
        } else {
            for line in snap.recent_leak_lines.iter().take(5) {
                lines.push(format!("  {line}"));
            }
        }
    }
    if let Some(id) = selected {
        if let Some(p) = profiles.and_then(|b| b.for_track(id)) {
            lines.push(format_elevation_profile_block(p));
        } else if let Some(t) = snap.tracks.iter().find(|t| t.id == id) {
            lines.push(format!(
                "— profile T{} —\nalt {:.0} m · tile ({:.0},{:.0}) · class {}",
                t.id,
                t.alt_m,
                t.tile.x,
                t.tile.y,
                flight_class_short(t.class_guess)
            ));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_pill_line_counts() {
        let s = AirPictureSummary {
            inbound: 3,
            tracked: 2,
            ready_interceptors: 5,
            ..Default::default()
        };
        assert_eq!(format_air_pill_line(&s), "AIR in  3 trk  2");
    }

    #[test]
    fn altitude_band_cycles() {
        assert_eq!(AirAltitudeBand::Low50.cycle(), AirAltitudeBand::Mid500);
        assert_eq!(AirAltitudeBand::Strat30k.cycle(), AirAltitudeBand::Low50);
    }

    #[test]
    fn tray_body_empty_picture() {
        let body = format_air_tray_body(
            &AirPictureSnapshot::default(),
            AirAltitudeBand::Low50,
            None,
            None,
            None,
        );
        assert!(body.contains("no tracks"));
        assert!(body.contains("50 m"));
    }

    #[test]
    fn tray_body_lists_leak_reasons() {
        let snap = AirPictureSnapshot {
            summary: AirPictureSummary {
                leaked_session: 2,
                ..Default::default()
            },
            recent_leak_lines: vec![
                "no rounds — resupply route".into(),
                "impact leak — threat reached target".into(),
            ],
            ..Default::default()
        };
        let body = format_air_tray_body(&snap, AirAltitudeBand::Low50, None, None, None);
        assert!(body.contains("— leaks —"));
        assert!(body.contains("no rounds"));
        assert!(body.contains("impact leak"));
    }

    #[test]
    fn tray_body_includes_coverage_and_profile() {
        use super::super::coverage::AirCoverageBandRow;
        use super::super::elevation_profile::AirElevationProfile;
        let cov = AirCoverageSnapshot {
            bands: vec![AirCoverageBandRow {
                band: AirAltitudeBand::Low50,
                covered_cells: 9,
                sites_contributing: 1,
            }],
            revision: 1,
            ..Default::default()
        };
        let profiles = AirElevationProfileBook {
            profiles: vec![AirElevationProfile {
                track_id: 3,
                flight_id: 3,
                ground_spark: ".__-=#".repeat(4),
                track_spark: "====".repeat(6),
                track_alt_m: 50.0,
                ground_min_m: 10.0,
                ground_max_m: 80.0,
                radar_fan_m: 12_000.0,
            }],
            revision: 1,
        };
        let snap = AirPictureSnapshot::default();
        let body = format_air_tray_body(
            &snap,
            AirAltitudeBand::Low50,
            Some(3),
            Some(&cov),
            Some(&profiles),
        );
        assert!(body.contains("coverage @ 50 m"));
        assert!(body.contains("9 cells"));
        assert!(body.contains("profile T3"));
    }
}
