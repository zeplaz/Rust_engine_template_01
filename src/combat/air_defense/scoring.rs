//! AD-9 — intercept / leak scoring bands (plan §5). Verdicts live in `tools/sim_review/`, not ECS.

use super::super::missile_catalog::AirDefenseCounters;
use crate::combat::flight_kinematics::FlightClass;

/// Placement family for band lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdPlacementFamily {
    Good,
    Bad,
}

/// Inclusive kill-rate band [lo, hi] as fractions 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KillRateBand {
    pub lo: f32,
    pub hi: f32,
}

impl KillRateBand {
    #[must_use]
    pub const fn new(lo: f32, hi: f32) -> Self {
        Self { lo, hi }
    }

    #[must_use]
    pub fn contains(self, rate: f32) -> bool {
        rate >= self.lo && rate <= self.hi
    }
}

/// Plan §5 starting targets (tuned later from 3-seed runs).
#[must_use]
pub fn kill_rate_band(class: FlightClass, placement: AdPlacementFamily) -> KillRateBand {
    match (class, placement) {
        (FlightClass::CruiseSubsonic, AdPlacementFamily::Good) => KillRateBand::new(0.75, 0.95),
        (FlightClass::CruiseSubsonic, AdPlacementFamily::Bad) => KillRateBand::new(0.20, 0.50),
        (FlightClass::SrbmBallistic, AdPlacementFamily::Good) => KillRateBand::new(0.60, 0.85),
        (FlightClass::SrbmBallistic, AdPlacementFamily::Bad) => KillRateBand::new(0.10, 0.40),
        (FlightClass::QuasiBallistic, AdPlacementFamily::Good) => KillRateBand::new(0.30, 0.60),
        (FlightClass::QuasiBallistic, AdPlacementFamily::Bad) => KillRateBand::new(0.0, 0.25),
        (FlightClass::HypersonicGlide, AdPlacementFamily::Good) => KillRateBand::new(0.0, 0.25),
        (FlightClass::HypersonicGlide, AdPlacementFamily::Bad) => KillRateBand::new(0.0, 0.05),
        // Untuned classes: wide band so scoring stays informative without false fails.
        _ => KillRateBand::new(0.0, 1.0),
    }
}

#[must_use]
pub fn class_catalog_id(class: FlightClass) -> &'static str {
    match class {
        FlightClass::CruiseSubsonic => "cruise_subsonic",
        FlightClass::CruiseSupersonic => "cruise_supersonic",
        FlightClass::SrbmBallistic => "srbm_ballistic",
        FlightClass::QuasiBallistic => "quasi_ballistic",
        FlightClass::HypersonicGlide => "hypersonic_glide",
        FlightClass::RocketArtillery => "rocket_artillery",
        FlightClass::Shell => "shell",
        FlightClass::DroneOneway => "drone_oneway",
    }
}

#[must_use]
pub fn kill_rate_for_class(c: &AirDefenseCounters, class_id: &str) -> Option<f32> {
    let launched = *c.launched_by_class.get(class_id).unwrap_or(&0);
    if launched == 0 {
        return None;
    }
    let killed = *c.intercepted_by_class.get(class_id).unwrap_or(&0);
    Some(killed as f32 / launched as f32)
}

#[must_use]
pub fn overall_kill_rate(c: &AirDefenseCounters) -> Option<f32> {
    let launched = c.launched_total();
    if launched == 0 {
        return None;
    }
    let killed: u64 = c.intercepted_by_class.values().sum();
    Some(killed as f32 / launched as f32)
}

#[must_use]
pub fn rounds_per_kill(engaged: u64, killed: u64) -> Option<f32> {
    if killed == 0 {
        return None;
    }
    Some(engaged as f32 / killed as f32)
}

#[must_use]
pub fn in_band(c: &AirDefenseCounters, class: FlightClass, placement: AdPlacementFamily) -> Option<bool> {
    let id = class_catalog_id(class);
    let rate = kill_rate_for_class(c, id)?;
    Some(kill_rate_band(class, placement).contains(rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn good_cruise_band_accepts_mid() {
        let mut c = AirDefenseCounters::default();
        for _ in 0..10 {
            c.note_launch("cruise_subsonic");
        }
        for _ in 0..8 {
            c.note_intercept("cruise_subsonic");
        }
        assert_eq!(kill_rate_for_class(&c, "cruise_subsonic"), Some(0.8));
        assert_eq!(
            in_band(&c, FlightClass::CruiseSubsonic, AdPlacementFamily::Good),
            Some(true)
        );
    }

    #[test]
    fn bad_hgv_band_is_near_zero() {
        let mut c = AirDefenseCounters::default();
        c.note_launch("hypersonic_glide");
        c.note_launch("hypersonic_glide");
        // 0 kills → rate 0 → inside bad HGV band.
        assert_eq!(
            in_band(&c, FlightClass::HypersonicGlide, AdPlacementFamily::Bad),
            Some(true)
        );
    }

    #[test]
    fn rounds_per_kill_ratio() {
        assert_eq!(rounds_per_kill(10, 5), Some(2.0));
        assert!(rounds_per_kill(3, 0).is_none());
    }
}
