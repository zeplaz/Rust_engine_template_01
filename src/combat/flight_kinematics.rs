//! AD-0 — profile kinematics for physical flights (altitude / phase / class).
//!
//! Horizontal (XZ) cruise motion stays on the shared ballistic integrator so DamFlood
//! impact geometry is unchanged. Altitude is a deterministic function of path fraction.

use bevy::prelude::*;

/// Fixed sub-steps inside one 1 s sim step (50 ms). Mach-6 (~2 km/s) moves ~100 m/sub-step.
pub const FLIGHT_SUBSTEPS_PER_STEP: u32 = 20;

/// Catalog-facing flight class (AD-1 will load RON; AD-0 hard-codes profile params).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FlightClass {
    #[default]
    CruiseSubsonic,
    CruiseSupersonic,
    SrbmBallistic,
    QuasiBallistic,
    HypersonicGlide,
    RocketArtillery,
    Shell,
    DroneOneway,
}

/// Boost / midcourse / glide / cruise / terminal — trajectory shape only in v1 (no exo state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum FlightPhase {
    Boost,
    Midcourse,
    Glide,
    #[default]
    Cruise,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightSignature {
    pub rcs_m2: f32,
    pub ir: f32,
}

impl Default for FlightSignature {
    fn default() -> Self {
        Self {
            rcs_m2: 0.5,
            ir: 0.4,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ProfileShape {
    /// Constant / cruise band altitude (m AGL proxy — heightfield comes in AD-2).
    cruise_alt_m: f32,
    /// Ballistic / quasi apogee as a fraction of ground range.
    apogee_frac: f32,
    /// Glide band altitude (m).
    glide_alt_m: f32,
    /// Path fraction where terminal dive begins.
    dive_start_u: f32,
    /// Boost climb ends at this path fraction (glide / ballistic).
    boost_end_u: f32,
}

impl FlightClass {
    #[must_use]
    pub fn default_signature(self) -> FlightSignature {
        match self {
            Self::CruiseSubsonic => FlightSignature {
                rcs_m2: 0.3,
                ir: 0.35,
            },
            Self::CruiseSupersonic => FlightSignature {
                rcs_m2: 0.4,
                ir: 0.6,
            },
            Self::SrbmBallistic => FlightSignature {
                rcs_m2: 0.8,
                ir: 0.9,
            },
            Self::QuasiBallistic => FlightSignature {
                rcs_m2: 0.7,
                ir: 0.95,
            },
            Self::HypersonicGlide => FlightSignature {
                rcs_m2: 0.5,
                ir: 1.2,
            },
            Self::RocketArtillery | Self::Shell => FlightSignature {
                rcs_m2: 0.05,
                ir: 0.2,
            },
            Self::DroneOneway => FlightSignature {
                rcs_m2: 0.1,
                ir: 0.15,
            },
        }
    }

    fn shape(self) -> ProfileShape {
        match self {
            Self::CruiseSubsonic => ProfileShape {
                cruise_alt_m: 50.0,
                apogee_frac: 0.0,
                glide_alt_m: 50.0,
                dive_start_u: 0.92,
                boost_end_u: 0.0,
            },
            Self::CruiseSupersonic => ProfileShape {
                cruise_alt_m: 30.0,
                apogee_frac: 0.0,
                glide_alt_m: 30.0,
                dive_start_u: 0.88,
                boost_end_u: 0.0,
            },
            Self::SrbmBallistic => ProfileShape {
                cruise_alt_m: 0.0,
                apogee_frac: 0.25,
                glide_alt_m: 0.0,
                dive_start_u: 0.85,
                boost_end_u: 0.12,
            },
            Self::QuasiBallistic => ProfileShape {
                cruise_alt_m: 0.0,
                apogee_frac: 0.18,
                glide_alt_m: 0.0,
                dive_start_u: 0.80,
                boost_end_u: 0.10,
            },
            Self::HypersonicGlide => ProfileShape {
                cruise_alt_m: 0.0,
                apogee_frac: 0.0,
                glide_alt_m: 35_000.0,
                dive_start_u: 0.88,
                boost_end_u: 0.15,
            },
            Self::RocketArtillery => ProfileShape {
                cruise_alt_m: 0.0,
                apogee_frac: 0.12,
                glide_alt_m: 0.0,
                dive_start_u: 0.90,
                boost_end_u: 0.08,
            },
            Self::Shell => ProfileShape {
                cruise_alt_m: 0.0,
                apogee_frac: 0.08,
                glide_alt_m: 0.0,
                dive_start_u: 0.92,
                boost_end_u: 0.05,
            },
            Self::DroneOneway => ProfileShape {
                cruise_alt_m: 120.0,
                apogee_frac: 0.0,
                glide_alt_m: 120.0,
                dive_start_u: 0.95,
                boost_end_u: 0.0,
            },
        }
    }

    #[must_use]
    pub fn is_cruise_level(self) -> bool {
        matches!(
            self,
            Self::CruiseSubsonic | Self::CruiseSupersonic | Self::DroneOneway
        )
    }
}

/// Path fraction `u` ∈ [0,1] along origin→target ground track.
#[must_use]
pub fn path_fraction(origin: Vec2, target: Vec2, pos: Vec2) -> f32 {
    let range = (target - origin).length();
    if range < 1e-3 {
        return 1.0;
    }
    ((pos - origin).length() / range).clamp(0.0, 1.0)
}

/// Deterministic altitude (m) for a class at path fraction `u` over ground range `range_m`.
#[must_use]
pub fn profile_altitude_m(class: FlightClass, u: f32, range_m: f32) -> f32 {
    let s = class.shape();
    let u = u.clamp(0.0, 1.0);
    let range_m = range_m.max(1.0);

    if class.is_cruise_level() {
        if u >= s.dive_start_u {
            let t = ((u - s.dive_start_u) / (1.0 - s.dive_start_u).max(1e-3)).clamp(0.0, 1.0);
            return s.cruise_alt_m * (1.0 - t);
        }
        return s.cruise_alt_m;
    }

    if matches!(class, FlightClass::HypersonicGlide) {
        if u <= s.boost_end_u {
            let t = (u / s.boost_end_u.max(1e-3)).clamp(0.0, 1.0);
            return s.glide_alt_m * t;
        }
        if u >= s.dive_start_u {
            let t = ((u - s.dive_start_u) / (1.0 - s.dive_start_u).max(1e-3)).clamp(0.0, 1.0);
            return s.glide_alt_m * (1.0 - t);
        }
        return s.glide_alt_m;
    }

    // Ballistic / quasi / rocket / shell: vacuum-style parabola, apogee = frac * range.
    let apogee = s.apogee_frac * range_m;
    // 4u(1-u) peaks at 1.0 when u=0.5 → altitude = apogee at mid-range.
    4.0 * apogee * u * (1.0 - u)
}

#[must_use]
pub fn profile_phase(class: FlightClass, u: f32) -> FlightPhase {
    let s = class.shape();
    let u = u.clamp(0.0, 1.0);
    if u >= s.dive_start_u {
        return FlightPhase::Terminal;
    }
    if class.is_cruise_level() {
        return FlightPhase::Cruise;
    }
    if matches!(class, FlightClass::HypersonicGlide) {
        if u <= s.boost_end_u {
            return FlightPhase::Boost;
        }
        return FlightPhase::Glide;
    }
    if u <= s.boost_end_u {
        return FlightPhase::Boost;
    }
    FlightPhase::Midcourse
}

/// Peak altitude along the profile (for unit tests / dump).
#[must_use]
pub fn profile_apogee_m(class: FlightClass, range_m: f32) -> f32 {
    let s = class.shape();
    let range_m = range_m.max(1.0);
    if class.is_cruise_level() {
        return s.cruise_alt_m;
    }
    if matches!(class, FlightClass::HypersonicGlide) {
        return s.glide_alt_m;
    }
    s.apogee_frac * range_m
}

/// Expected time of flight (s) under constant horizontal speed (m per sim-step at 1 Hz).
#[must_use]
pub fn profile_tof_s(range_m: f32, speed_m_per_step: f32, step_secs: f32) -> f32 {
    let speed = speed_m_per_step.max(0.01);
    (range_m / speed) * step_secs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cruise_subsonic_apogee_tof_impact_shape() {
        let origin = Vec2::ZERO;
        let target = Vec2::new(18_000.0, 0.0);
        let range = (target - origin).length();
        let speed = 180.0_f32;
        let step_secs = 1.0_f32;
        let class = FlightClass::CruiseSubsonic;

        let apogee = profile_apogee_m(class, range);
        assert!((apogee - 50.0).abs() < 1e-3);

        let tof = profile_tof_s(range, speed, step_secs);
        assert!((tof - 100.0).abs() < 1e-3);

        // Mid-course altitude holds cruise band; terminal dives to 0.
        assert!((profile_altitude_m(class, 0.5, range) - 50.0).abs() < 1e-3);
        assert!(profile_altitude_m(class, 1.0, range) < 1e-3);
        assert_eq!(profile_phase(class, 0.5), FlightPhase::Cruise);
        assert_eq!(profile_phase(class, 0.95), FlightPhase::Terminal);
    }

    #[test]
    fn srbm_ballistic_apogee_is_quarter_range() {
        let range = 40_000.0_f32;
        let class = FlightClass::SrbmBallistic;
        let apogee = profile_apogee_m(class, range);
        assert!((apogee - 10_000.0).abs() < 1e-2);
        let mid = profile_altitude_m(class, 0.5, range);
        assert!((mid - apogee).abs() < 1.0, "mid={mid} apogee={apogee}");
        assert_eq!(profile_phase(class, 0.05), FlightPhase::Boost);
        assert_eq!(profile_phase(class, 0.5), FlightPhase::Midcourse);
        assert_eq!(profile_phase(class, 0.9), FlightPhase::Terminal);
        let tof = profile_tof_s(range, 1_000.0, 1.0);
        assert!((tof - 40.0).abs() < 1e-3);
    }

    #[test]
    fn hypersonic_glide_band_and_dive() {
        let range = 50_000.0_f32;
        let class = FlightClass::HypersonicGlide;
        assert!((profile_apogee_m(class, range) - 35_000.0).abs() < 1e-2);
        assert!(profile_altitude_m(class, 0.0, range) < 1e-3);
        assert!((profile_altitude_m(class, 0.5, range) - 35_000.0).abs() < 1.0);
        assert!(profile_altitude_m(class, 1.0, range) < 1e-3);
        assert_eq!(profile_phase(class, 0.1), FlightPhase::Boost);
        assert_eq!(profile_phase(class, 0.5), FlightPhase::Glide);
        assert_eq!(profile_phase(class, 0.95), FlightPhase::Terminal);
    }

    #[test]
    fn shell_short_arc_apogee() {
        let range = 2_000.0_f32;
        let class = FlightClass::Shell;
        let apogee = profile_apogee_m(class, range);
        assert!((apogee - 160.0).abs() < 1e-2);
        assert!(profile_altitude_m(class, 0.5, range) > 100.0);
        assert!(profile_altitude_m(class, 1.0, range) < 1e-3);
    }
}
