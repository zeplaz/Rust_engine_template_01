//! Lane A — weather hold + player override + consequences (PLAN-FIRE-MISSION-CONTROL-v1 P7-WX).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::book::StrikePackageBook;
use super::types::{FireDomain, PackageStatus, StrikePackage};
use crate::systems::weather::{
    evaluate_grounding, AirOpsProfileId, AirOpsTuning, WeatherPollingStations, WeatherSample,
};

/// Consequences applied while launching under bad weather (override or arty degrade).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherConsequence {
    pub cep_mul: f32,
    pub drift_mul: f32,
    pub drone_attention: f32,
    pub abort_risk: f32,
    pub severity: f32,
}

impl Default for WeatherConsequence {
    fn default() -> Self {
        Self {
            cep_mul: 1.0,
            drift_mul: 1.0,
            drone_attention: 0.0,
            abort_risk: 0.0,
            severity: 0.0,
        }
    }
}

impl WeatherConsequence {
    #[must_use]
    pub fn from_severity(domain: FireDomain, severity: f32) -> Self {
        let s = severity.clamp(0.0, 1.0);
        match domain {
            FireDomain::Drone => Self {
                cep_mul: 1.0 + 0.8 * s,
                drift_mul: 1.0 + 0.6 * s,
                drone_attention: (0.35 + 0.65 * s).clamp(0.0, 1.0),
                abort_risk: (0.1 + 0.5 * s).clamp(0.0, 0.85),
                severity: s,
            },
            FireDomain::Air => Self {
                cep_mul: 1.0 + 0.7 * s,
                drift_mul: 1.0 + 0.5 * s,
                drone_attention: 0.15 * s,
                abort_risk: (0.15 + 0.45 * s).clamp(0.0, 0.8),
                severity: s,
            },
            FireDomain::Missile => Self {
                cep_mul: 1.0 + 1.0 * s,
                drift_mul: 1.0 + 0.9 * s,
                drone_attention: 0.0,
                abort_risk: 0.05 * s,
                severity: s,
            },
            FireDomain::Artillery => Self {
                cep_mul: 1.0 + 0.55 * s,
                drift_mul: 1.0 + 0.4 * s,
                drone_attention: 0.0,
                abort_risk: 0.0,
                severity: s,
            },
        }
    }
}

/// Dump / UI: last weather decision per tick for fire missions.
#[derive(Resource, Debug, Clone, Default)]
pub struct FireMissionWeatherDump {
    pub held: u32,
    pub overridden: u32,
    pub clear: u32,
    pub last_severity: f32,
    pub last_attention: f32,
}

/// Attention spike published for AI / sensors while drone packages override bad weather.
#[derive(Resource, Debug, Clone, Default)]
pub struct FireMissionOverrideAttention {
    /// Max drone attention 0..1 this frame across overriding packages.
    pub drone_attention_max: f32,
    pub packages_overriding: u32,
}

#[must_use]
pub fn air_ops_profile_for_domain(domain: FireDomain) -> AirOpsProfileId {
    match domain {
        FireDomain::Drone => AirOpsProfileId::DroneFpv,
        FireDomain::Air => AirOpsProfileId::FixedWing,
        FireDomain::Missile => AirOpsProfileId::Missile,
        FireDomain::Artillery => AirOpsProfileId::Missile, // wind envelope proxy
    }
}

/// 0 = clear, 1 = fully grounded / extreme.
#[must_use]
pub fn weather_severity(sample: &WeatherSample, domain: FireDomain, tuning: &AirOpsTuning) -> f32 {
    let profile = tuning.profile_or_default(air_ops_profile_for_domain(domain));
    if evaluate_grounding(sample, profile, None).is_grounded() {
        return 1.0;
    }
    // Soft degrade from wind / fog / rain even when not grounded.
    let wind = sample.wind_mps.length() / profile.max_missile_wind_mps.max(1.0);
    let fog = sample.fog.clamp(0.0, 1.0);
    let rain = (sample.rain_mm_h / 20.0).clamp(0.0, 1.0);
    (wind * 0.45 + fog * 0.35 + rain * 0.25).clamp(0.0, 0.95)
}

#[must_use]
pub fn domain_hard_holds(domain: FireDomain) -> bool {
    !matches!(domain, FireDomain::Artillery)
}

/// Whether launches are allowed for this package right now.
#[must_use]
pub fn package_may_launch(p: &StrikePackage) -> bool {
    if !matches!(p.status, PackageStatus::Active) {
        return false;
    }
    if p.weather_hold && !p.weather_override {
        return false;
    }
    true
}

/// Consequences for a launch attempt (override or arty soft degrade).
#[must_use]
pub fn launch_consequence(p: &StrikePackage, severity: f32) -> WeatherConsequence {
    if severity <= 0.05 {
        return WeatherConsequence::default();
    }
    if p.weather_override || matches!(p.domain_type, FireDomain::Artillery) {
        WeatherConsequence::from_severity(p.domain_type, severity)
    } else {
        WeatherConsequence::default()
    }
}

/// Evaluate station weather → set `weather_hold` on active packages (clears when calm).
pub fn step_fire_mission_weather_system(
    mut book: ResMut<StrikePackageBook>,
    tuning: Res<AirOpsTuning>,
    stations: Option<Res<WeatherPollingStations>>,
    mut dump: ResMut<FireMissionWeatherDump>,
    mut attention: ResMut<FireMissionOverrideAttention>,
) {
    let sample = stations
        .as_ref()
        .filter(|s| s.ready)
        .map(|s| s.centre)
        .unwrap_or_default();

    *dump = FireMissionWeatherDump::default();
    *attention = FireMissionOverrideAttention::default();

    for p in book.packages.iter_mut() {
        if !matches!(
            p.status,
            PackageStatus::Active | PackageStatus::Pending | PackageStatus::Queued
        ) {
            p.weather_hold = false;
            continue;
        }
        let severity = weather_severity(&sample, p.domain_type, &tuning);
        p.weather_severity = severity;
        dump.last_severity = dump.last_severity.max(severity);

        let hard = domain_hard_holds(p.domain_type) && severity >= 0.99;
        // Soft hold for drone/air/missile when severity high even if not fully grounded.
        let soft_hold = domain_hard_holds(p.domain_type) && severity >= 0.55;
        p.weather_hold = hard || soft_hold;

        if p.weather_hold && !p.weather_override {
            dump.held = dump.held.saturating_add(1);
        } else if p.weather_hold && p.weather_override {
            dump.overridden = dump.overridden.saturating_add(1);
            let c = WeatherConsequence::from_severity(p.domain_type, severity);
            attention.drone_attention_max = attention.drone_attention_max.max(c.drone_attention);
            attention.packages_overriding = attention.packages_overriding.saturating_add(1);
            dump.last_attention = attention.drone_attention_max;
        } else {
            dump.clear = dump.clear.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::FireDomain;

    #[test]
    fn hard_hold_blocks_unless_override() {
        let mut p = StrikePackage::new_draft("SP-1", "d", FireDomain::Drone);
        p.status = PackageStatus::Active;
        p.weather_hold = true;
        p.weather_override = false;
        assert!(!package_may_launch(&p));
        p.weather_override = true;
        assert!(package_may_launch(&p));
        let c = launch_consequence(&p, 1.0);
        assert!(c.cep_mul > 1.0);
        assert!(c.drone_attention > 0.3);
    }

    #[test]
    fn artillery_degrades_without_hard_block() {
        let mut p = StrikePackage::new_draft("SP-2", "a", FireDomain::Artillery);
        p.status = PackageStatus::Active;
        p.weather_hold = false;
        let c = launch_consequence(&p, 0.7);
        assert!(c.cep_mul > 1.0);
        assert!(package_may_launch(&p));
    }
}
