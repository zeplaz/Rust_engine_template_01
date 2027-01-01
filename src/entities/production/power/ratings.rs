//! PG-18 — LV / MV / HV and yard MVA defaults from `assets/config/power/power_ratings.ron`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::voltage::VoltageRules;
use crate::infrastructure::VoltageClass;

const RATINGS_RON: &str = include_str!("../../../../assets/config/power/power_ratings.ron");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LineRatingsMw {
    pub low: f32,
    pub medium: f32,
    pub high: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct YardRatingsMva {
    pub transformer: f32,
    pub substation: f32,
}

fn default_consumption_units_per_mw() -> f32 {
    4.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerRatingsFile {
    pub schema_version: u32,
    pub line_mw: LineRatingsMw,
    pub yard_mva: YardRatingsMva,
    /// Catalog `power_consumption` ÷ this = MW demand.
    #[serde(default = "default_consumption_units_per_mw")]
    pub consumption_units_per_mw: f32,
    #[serde(default)]
    pub voltage: VoltageRules,
}

/// Sole runtime ratings table (embedded RON; defaults if parse fails).
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct PowerRatings {
    pub line_mw: LineRatingsMw,
    pub yard_mva: YardRatingsMva,
    pub consumption_units_per_mw: f32,
    pub voltage: VoltageRules,
}

impl Default for PowerRatings {
    fn default() -> Self {
        Self::from_embedded_ron()
    }
}

impl PowerRatings {
    #[must_use]
    pub fn from_embedded_ron() -> Self {
        Self::from_ron_str(RATINGS_RON).unwrap_or_else(|e| {
            bevy::log::error!("power_ratings.ron parse failed: {e}; using baked defaults");
            Self {
                line_mw: LineRatingsMw {
                    low: 20.0,
                    medium: 120.0,
                    high: 1200.0,
                },
                yard_mva: YardRatingsMva {
                    transformer: 10.0,
                    substation: 120.0,
                },
                consumption_units_per_mw: default_consumption_units_per_mw(),
                voltage: VoltageRules::default(),
            }
        })
    }

    pub fn from_ron_str(s: &str) -> Result<Self, ron::error::SpannedError> {
        let file: PowerRatingsFile = ron::from_str(s)?;
        let units = if file.consumption_units_per_mw.is_finite()
            && file.consumption_units_per_mw > f32::EPSILON
        {
            file.consumption_units_per_mw
        } else {
            default_consumption_units_per_mw()
        };
        Ok(Self {
            line_mw: file.line_mw,
            yard_mva: file.yard_mva,
            consumption_units_per_mw: units,
            voltage: file.voltage.checked(),
        })
    }

    #[must_use]
    pub fn line_mw(&self, voltage: VoltageClass) -> f32 {
        match voltage {
            VoltageClass::Low => self.line_mw.low,
            VoltageClass::Medium => self.line_mw.medium,
            VoltageClass::High => self.line_mw.high,
        }
    }

    /// Catalog `power_consumption` → MW (PG-18 load scale).
    #[must_use]
    pub fn catalog_load_mw(&self, power_consumption: f32) -> f32 {
        if !power_consumption.is_finite() || power_consumption <= 0.0 {
            return 0.01;
        }
        (power_consumption / self.consumption_units_per_mw).max(0.01)
    }
}

/// Catalog `power_consumption` → MW using embedded ratings (hookup sites without the resource).
#[must_use]
pub fn catalog_load_mw(power_consumption: f32) -> f32 {
    PowerRatings::default().catalog_load_mw(power_consumption)
}

/// MW rating for a voltage class (reads embedded defaults; same numbers as [`PowerRatings::default`]).
#[must_use]
pub fn line_rating_mw(voltage: VoltageClass) -> f32 {
    PowerRatings::default().line_mw(voltage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_ratings_parse_and_match_legacy_defaults() {
        let r = PowerRatings::from_embedded_ron();
        assert_eq!(r.line_mw(VoltageClass::Low), 20.0);
        assert_eq!(r.line_mw(VoltageClass::Medium), 120.0);
        assert_eq!(r.line_mw(VoltageClass::High), 1200.0);
        assert_eq!(r.yard_mva.transformer, 10.0);
        assert_eq!(r.yard_mva.substation, 120.0);
        assert_eq!(r.consumption_units_per_mw, 4.0);
        assert_eq!(line_rating_mw(VoltageClass::Medium), 120.0);
        // Housing 12 → 3 MW; steel 60 → 15 MW (PG-18 bands).
        assert!((catalog_load_mw(12.0) - 3.0).abs() < 1e-5);
        assert!((catalog_load_mw(60.0) - 15.0).abs() < 1e-5);
    }

    #[test]
    fn a_ratings_file_without_voltage_numbers_still_loads() {
        let old = "(schema_version: 1, line_mw: (low: 20.0, medium: 120.0, high: 1200.0), \
                   yard_mva: (transformer: 10.0, substation: 120.0))";
        assert_eq!(PowerRatings::from_ron_str(old).unwrap().voltage, VoltageRules::default());
        assert_eq!(PowerRatings::from_embedded_ron().voltage, VoltageRules::default());
    }
}
