//! PG-7: lit vs dark districts at night from utility island / connection state.
//! Presentation only — reads graph damage + [`UtilityConnection`], never writes sim.

use bevy::prelude::*;

use crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor;
use crate::infrastructure::{UtilityConnection, UtilityNetworkKind};
use crate::render::pipelines::infrastructure_overlay::PowerMapOverlayPresentation;
use crate::strategic::{ConstructionSite, SiteConstructionPhase};
use crate::systems::sim_control::SimTimeMicros;

/// Night district marks for map + PixelWorld (sole writer: [`publish_power_night_districts_system`]).
#[derive(Resource, Debug, Clone, Default)]
pub struct PowerNightDistrictPresentation {
    /// 0 = noon-bright, 1 = full night.
    pub night_factor: f32,
    pub lit_world_xy: Vec<Vec2>,
    pub dark_world_xy: Vec<Vec2>,
    pub offline_buildings: u32,
    pub revision: u64,
}

#[must_use]
pub fn night_factor_from_daylight(daylight: f32) -> f32 {
    (1.0 - daylight.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Window / district glow is readable once night is past this threshold.
#[must_use]
pub fn night_read_active(night_factor: f32) -> bool {
    night_factor >= 0.45
}

#[must_use]
pub fn format_power_island_ops_suffix(offline: u32) -> String {
    if offline == 0 {
        String::new()
    } else {
        format!("  ▲ Island · {offline} offline")
    }
}

#[must_use]
pub fn format_power_island_toast(offline: u32) -> String {
    format!("Power island — {offline} buildings offline")
}

pub fn publish_power_night_districts_system(
    sim_time: Option<Res<SimTimeMicros>>,
    presentation: Option<Res<PowerMapOverlayPresentation>>,
    mut night: ResMut<PowerNightDistrictPresentation>,
    powered: Query<(&Transform, &UtilityConnection), With<ConstructionSite>>,
) {
    let daylight = sim_map_daylight_factor(sim_time.map_or(0, |t| t.0));
    let night_factor = night_factor_from_daylight(daylight);
    let island_offline = presentation
        .as_deref()
        .map(|p| p.island_offline_buildings)
        .unwrap_or(0);
    let mut lit = Vec::new();
    let mut dark = Vec::new();
    if let Some(p) = presentation.as_deref() {
        dark.extend(p.island_offline_world_positions.iter().copied());
    }
    for (tf, conn) in &powered {
        if conn.kind != UtilityNetworkKind::Power {
            continue;
        }
        let xy = Vec2::new(tf.translation.x, tf.translation.z);
        if conn.connected {
            lit.push(xy);
        } else {
            dark.push(xy);
        }
    }
    lit.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    dark.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    lit.dedup_by(|a, b| (*a - *b).length_squared() < 0.01);
    dark.dedup_by(|a, b| (*a - *b).length_squared() < 0.01);

    let mut rev = night.revision;
    let changed = (night.night_factor - night_factor).abs() > 0.02
        || night.offline_buildings != island_offline
        || night.lit_world_xy != lit
        || night.dark_world_xy != dark;
    if changed {
        rev = rev.wrapping_add(1);
    }
    *night = PowerNightDistrictPresentation {
        night_factor,
        lit_world_xy: lit,
        dark_world_xy: dark,
        offline_buildings: island_offline,
        revision: rev,
    };
}

/// Toast when island offline count rises (design §4).
pub fn sync_power_island_outage_toast_system(
    night: Res<PowerNightDistrictPresentation>,
    mut toast: ResMut<crate::construction::PowerLineCutToast>,
    mut last: Local<u32>,
) {
    if night.offline_buildings > *last && night.offline_buildings > 0 {
        toast.last_message = format_power_island_toast(night.offline_buildings);
    }
    *last = night.offline_buildings;
}

/// Dim factor for a site column at night when unpowered (1 = normal).
#[must_use]
pub fn site_night_dim(night_factor: f32, powered: bool) -> f32 {
    if !night_read_active(night_factor) {
        return 1.0;
    }
    if powered {
        1.0
    } else {
        (0.35 + 0.25 * (1.0 - night_factor)).clamp(0.3, 0.7)
    }
}

/// Warm window glow strength (0 at day).
#[must_use]
pub fn window_glow_alpha(night_factor: f32, powered: bool, phase: SiteConstructionPhase) -> f32 {
    if !powered || !night_read_active(night_factor) {
        return 0.0;
    }
    if !matches!(
        phase,
        SiteConstructionPhase::Operational | SiteConstructionPhase::Provisioning
    ) {
        return 0.0;
    }
    (0.55 + 0.4 * night_factor).clamp(0.0, 0.95)
}

#[must_use]
pub fn point_near_any(hay: &[Vec2], needle: Vec2, radius: f32) -> bool {
    let r2 = radius * radius;
    hay.iter().any(|p| (*p - needle).length_squared() <= r2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_factor_inverts_daylight() {
        assert!((night_factor_from_daylight(1.0) - 0.0).abs() < 1e-4);
        assert!((night_factor_from_daylight(0.0) - 1.0).abs() < 1e-4);
        assert!(night_read_active(0.5));
        assert!(!night_read_active(0.2));
    }

    #[test]
    fn dark_sites_dim_at_night_lit_keep_full() {
        assert!((site_night_dim(0.8, true) - 1.0).abs() < 1e-4);
        assert!(site_night_dim(0.8, false) < 0.6);
        assert!((site_night_dim(0.1, false) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn window_glow_only_when_powered_at_night() {
        assert!(window_glow_alpha(0.8, true, SiteConstructionPhase::Operational) > 0.5);
        assert_eq!(
            window_glow_alpha(0.8, false, SiteConstructionPhase::Operational),
            0.0
        );
        assert_eq!(
            window_glow_alpha(0.1, true, SiteConstructionPhase::Operational),
            0.0
        );
    }

    #[test]
    fn ops_suffix_and_toast_copy() {
        assert!(format_power_island_ops_suffix(0).is_empty());
        assert!(format_power_island_ops_suffix(3).contains("3 offline"));
        assert!(format_power_island_toast(4).contains("4 buildings"));
    }
}
