//! AD-1 — threat catalog (`assets/configs/combat/missiles_v1.ron`).
//!
//! Loads class kinematics / signatures for [`FlightLaunchRequest`] and scenario `LaunchSalvo`.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::Deserialize;

use super::flight_kinematics::FlightClass;

pub const MISSILES_RON: &str = "assets/configs/combat/missiles_v1.ron";

#[derive(Debug, Clone, Deserialize)]
struct MissilesFile {
    #[serde(default)]
    #[allow(dead_code)]
    schema_version: u32,
    #[serde(default)]
    threats: Vec<ThreatDefRon>,
}

#[derive(Debug, Clone, Deserialize)]
struct ThreatDefRon {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    profile: String,
    #[serde(default = "default_cruise_mps")]
    cruise_mps: f32,
    #[serde(default)]
    range_m: f32,
    #[serde(default)]
    warhead: String,
    #[serde(default = "default_rcs")]
    rcs_m2: f32,
    #[serde(default = "default_ir")]
    ir: f32,
    #[serde(default)]
    legacy_speed_m_per_step: Option<f32>,
}

fn default_cruise_mps() -> f32 {
    250.0
}
fn default_rcs() -> f32 {
    0.3
}
fn default_ir() -> f32 {
    0.4
}

#[derive(Clone, Debug)]
pub struct ThreatDef {
    pub id: String,
    pub label: String,
    pub class: FlightClass,
    pub cruise_mps: f32,
    pub range_m: f32,
    pub warhead: String,
    pub rcs_m2: f32,
    pub ir: f32,
    pub legacy_speed_m_per_step: Option<f32>,
}

impl ThreatDef {
    /// Metres per 1 s sim step for launches of this class.
    #[must_use]
    pub fn speed_m_per_step(&self) -> f32 {
        self.legacy_speed_m_per_step
            .unwrap_or(self.cruise_mps)
            .max(1.0)
    }
}

#[derive(Resource, Clone, Debug, Default)]
pub struct MissileThreatCatalog {
    pub by_id: BTreeMap<String, ThreatDef>,
}

impl MissileThreatCatalog {
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ThreatDef> {
        self.by_id.get(id)
    }

    #[must_use]
    pub fn class_of(&self, id: &str) -> FlightClass {
        self.get(id)
            .map(|t| t.class)
            .unwrap_or_else(|| FlightClass::from_catalog_id(id))
    }

    #[must_use]
    pub fn speed_m_per_step(&self, id: &str) -> f32 {
        self.get(id)
            .map(|t| t.speed_m_per_step())
            .unwrap_or_else(|| FlightClass::from_catalog_id(id).default_speed_m_per_step())
    }
}

impl FlightClass {
    #[must_use]
    pub fn from_catalog_id(id: &str) -> Self {
        match id {
            "cruise_subsonic" => Self::CruiseSubsonic,
            "cruise_supersonic" => Self::CruiseSupersonic,
            "srbm_ballistic" => Self::SrbmBallistic,
            "quasi_ballistic" => Self::QuasiBallistic,
            "hypersonic_glide" => Self::HypersonicGlide,
            "rocket_artillery" => Self::RocketArtillery,
            "shell" => Self::Shell,
            "drone_oneway" => Self::DroneOneway,
            other if other.contains("supersonic") => Self::CruiseSupersonic,
            other if other.contains("srbm") => Self::SrbmBallistic,
            other if other.contains("quasi") => Self::QuasiBallistic,
            other if other.contains("hypersonic") || other.contains("glide") => {
                Self::HypersonicGlide
            }
            other if other.contains("drone") => Self::DroneOneway,
            other if other.contains("rocket") => Self::RocketArtillery,
            _ => Self::CruiseSubsonic,
        }
    }

    #[must_use]
    pub fn catalog_id(self) -> &'static str {
        match self {
            Self::CruiseSubsonic => "cruise_subsonic",
            Self::CruiseSupersonic => "cruise_supersonic",
            Self::SrbmBallistic => "srbm_ballistic",
            Self::QuasiBallistic => "quasi_ballistic",
            Self::HypersonicGlide => "hypersonic_glide",
            Self::RocketArtillery => "rocket_artillery",
            Self::Shell => "shell",
            Self::DroneOneway => "drone_oneway",
        }
    }

    #[must_use]
    pub fn default_speed_m_per_step(self) -> f32 {
        match self {
            Self::CruiseSubsonic => 180.0,
            Self::CruiseSupersonic => 800.0,
            Self::SrbmBallistic => 1500.0,
            Self::QuasiBallistic => 1700.0,
            Self::HypersonicGlide => 2200.0,
            Self::RocketArtillery => 500.0,
            Self::Shell => 400.0,
            Self::DroneOneway => 55.0,
        }
    }
}

fn class_from_profile(id: &str, profile: &str) -> FlightClass {
    let from_id = FlightClass::from_catalog_id(id);
    if from_id != FlightClass::CruiseSubsonic || id == "cruise_subsonic" {
        return from_id;
    }
    match profile {
        "glide" => FlightClass::HypersonicGlide,
        "ballistic" => FlightClass::SrbmBallistic,
        _ => FlightClass::CruiseSubsonic,
    }
}

#[must_use]
pub fn load_missile_threat_catalog() -> MissileThreatCatalog {
    load_missile_threat_catalog_from_path(Path::new(MISSILES_RON))
}

#[must_use]
pub fn load_missile_threat_catalog_from_path(path: &Path) -> MissileThreatCatalog {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return default_catalog(),
    };
    match ron::from_str::<MissilesFile>(&text) {
        Ok(f) => {
            let mut by_id = BTreeMap::new();
            for t in f.threats {
                let class = class_from_profile(&t.id, &t.profile);
                by_id.insert(
                    t.id.clone(),
                    ThreatDef {
                        id: t.id,
                        label: t.label,
                        class,
                        cruise_mps: t.cruise_mps.max(1.0),
                        range_m: t.range_m.max(0.0),
                        warhead: if t.warhead.is_empty() {
                            "medium".into()
                        } else {
                            t.warhead
                        },
                        rcs_m2: t.rcs_m2.max(0.01),
                        ir: t.ir.max(0.0),
                        legacy_speed_m_per_step: t.legacy_speed_m_per_step,
                    },
                );
            }
            if by_id.is_empty() {
                default_catalog()
            } else {
                MissileThreatCatalog { by_id }
            }
        }
        Err(_) => default_catalog(),
    }
}

fn default_catalog() -> MissileThreatCatalog {
    let mut by_id = BTreeMap::new();
    for class in [
        FlightClass::CruiseSubsonic,
        FlightClass::CruiseSupersonic,
        FlightClass::SrbmBallistic,
        FlightClass::QuasiBallistic,
        FlightClass::HypersonicGlide,
        FlightClass::DroneOneway,
        FlightClass::RocketArtillery,
    ] {
        let id = class.catalog_id().to_string();
        let sig = class.default_signature();
        by_id.insert(
            id.clone(),
            ThreatDef {
                id,
                label: class.catalog_id().into(),
                class,
                cruise_mps: class.default_speed_m_per_step(),
                range_m: 100_000.0,
                warhead: "medium".into(),
                rcs_m2: sig.rcs_m2,
                ir: sig.ir,
                legacy_speed_m_per_step: if class == FlightClass::CruiseSubsonic {
                    Some(180.0)
                } else {
                    None
                },
            },
        );
    }
    MissileThreatCatalog { by_id }
}

/// AD-1 dump counters — launched / leaked (impacted) by class. Detected/engaged fill in AD-2+.
#[derive(Resource, Clone, Debug, Default)]
pub struct AirDefenseCounters {
    pub launched_by_class: BTreeMap<String, u64>,
    pub leaked_by_class: BTreeMap<String, u64>,
    pub intercepted_by_class: BTreeMap<String, u64>,
    pub detected: u64,
    pub engaged: u64,
}

impl AirDefenseCounters {
    pub fn note_launch(&mut self, class_id: &str) {
        *self.launched_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    pub fn note_leak(&mut self, class_id: &str) {
        *self.leaked_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    pub fn note_intercept(&mut self, class_id: &str) {
        *self.intercepted_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    #[must_use]
    pub fn launched_total(&self) -> u64 {
        self.launched_by_class.values().sum()
    }

    #[must_use]
    pub fn leaked_total(&self) -> u64 {
        self.leaked_by_class.values().sum()
    }
}

pub struct MissileCatalogPlugin;

impl Plugin for MissileCatalogPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(load_missile_threat_catalog())
            .init_resource::<AirDefenseCounters>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_cruise_and_srbm() {
        let cat = load_missile_threat_catalog();
        assert!(cat.get("cruise_subsonic").is_some());
        assert_eq!(
            cat.class_of("srbm_ballistic"),
            FlightClass::SrbmBallistic
        );
        assert!(cat.speed_m_per_step("hypersonic_glide") > 1000.0);
    }

    #[test]
    fn counters_tally_launch_and_leak() {
        let mut c = AirDefenseCounters::default();
        c.note_launch("cruise_subsonic");
        c.note_launch("cruise_subsonic");
        c.note_leak("cruise_subsonic");
        assert_eq!(c.launched_total(), 2);
        assert_eq!(c.leaked_total(), 1);
    }
}
