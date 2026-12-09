//! PG-18 — LV / MV / HV and yard MVA defaults from `assets/config/power/power_ratings.ron`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerRatingsFile {
    pub schema_version: u32,
    pub line_mw: LineRatingsMw,
    pub yard_mva: YardRatingsMva,
}

/// Sole runtime ratings table (embedded RON; defaults if parse fails).
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct PowerRatings {
    pub line_mw: LineRatingsMw,
    pub yard_mva: YardRatingsMva,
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
                    transformer: 40.0,
                    substation: 120.0,
                },
            }
        })
    }

    pub fn from_ron_str(s: &str) -> Result<Self, ron::error::SpannedError> {
        let file: PowerRatingsFile = ron::from_str(s)?;
        Ok(Self {
            line_mw: file.line_mw,
            yard_mva: file.yard_mva,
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
        assert_eq!(r.yard_mva.transformer, 40.0);
        assert_eq!(r.yard_mva.substation, 120.0);
        assert_eq!(line_rating_mw(VoltageClass::Medium), 120.0);
    }
}
