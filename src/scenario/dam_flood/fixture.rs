//! Authored valley fixture RON (DF-1 / D3).

use bevy::math::IVec2;
use serde::Deserialize;

pub const DAM_VALLEY_FIXTURE_REL: &str = "assets/configs/scenes/dam_valley_v1.ron";

#[derive(Debug, Clone, Deserialize)]
pub struct DamValleyFixture {
    pub schema_version: u32,
    pub id: String,
    #[serde(default = "default_extent")]
    pub extent_tiles: u32,
    #[serde(default = "default_baseflow")]
    pub river_baseflow_m3s: f32,
    pub narrows_tile: (i32, i32),
    #[serde(default = "default_span")]
    pub dam_span_tiles: u32,
    pub gauges: Vec<DamValleyGaugeSpec>,
    pub town_origin: (i32, i32),
    pub nuclear_plant_origin: (i32, i32),
    pub launch_site_origin: (i32, i32),
    pub forest_floodplain: DamValleyAabb,
    /// Three forest fire eye-harness plots (same Forest density, different soil/fuel moisture).
    /// Stamped into the real world by `author_valley` — not scenario-only décor. Use them in a
    /// live DamFlood / FC strike session to retune production `moisture_spread_mul` so fires slow
    /// naturally. Stone firebreaks keep plots isolated and clear of the dam/flood.
    #[serde(default = "default_woodland_fire_plots")]
    pub woodland_fire_plots: Vec<WoodlandFirePlot>,
    /// Union AABB of all fire plots (camera framing / legacy single-zone consumers / dumps).
    #[serde(default = "default_woodland_test_zone")]
    pub woodland_test_zone: DamValleyAabb,
    /// Faction start config for this scene (same schema as the shipped one): HQ depot, stockpile
    /// and fleet a player would bring to build a dam here. Configures the real start path.
    #[serde(default)]
    pub faction_start: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DamValleyGaugeSpec {
    pub id: String,
    pub label: String,
    pub tile: (i32, i32),
    #[serde(default = "default_half")]
    pub cross_section_half_tiles: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DamValleyAabb {
    pub min: (i32, i32),
    pub max: (i32, i32),
}

/// One forest fire harness plot: same stand density as siblings, authored moisture band.
#[derive(Debug, Clone, Deserialize)]
pub struct WoodlandFirePlot {
    /// Stable id for scenario comments / dumps (`dry` / `moderate` / `moist`).
    pub id: String,
    pub aabb: DamValleyAabb,
    /// Soil / fuel moisture ∈ (0, 1]: lower = drier / faster spread.
    pub moisture: f32,
    /// Missile aim tile (centre of the plot).
    pub strike_tile: (i32, i32),
}

impl DamValleyAabb {
    #[must_use]
    pub fn contains(&self, x: i32, z: i32) -> bool {
        x >= self.min.0 && x <= self.max.0 && z >= self.min.1 && z <= self.max.1
    }

    #[must_use]
    pub fn contains_padded(&self, x: i32, z: i32, pad: i32) -> bool {
        x >= self.min.0 - pad
            && x <= self.max.0 + pad
            && z >= self.min.1 - pad
            && z <= self.max.1 + pad
    }

    #[must_use]
    pub fn union(a: &Self, b: &Self) -> Self {
        Self {
            min: (a.min.0.min(b.min.0), a.min.1.min(b.min.1)),
            max: (a.max.0.max(b.max.0), a.max.1.max(b.max.1)),
        }
    }
}

fn default_extent() -> u32 {
    640
}
/// 0 = the river carries its own channel's baseflow (`water::sources`).
fn default_baseflow() -> f32 {
    0.0
}
fn default_span() -> u32 {
    24
}
fn default_half() -> u32 {
    8
}

impl DamValleyFixture {
    #[must_use]
    pub fn narrows_ivec(&self) -> IVec2 {
        IVec2::new(self.narrows_tile.0, self.narrows_tile.1)
    }
}

/// Load fixture from repo-relative path. Falls back to compiled defaults if missing/invalid.
#[must_use]
pub fn load_dam_valley_fixture() -> DamValleyFixture {
    match std::fs::read_to_string(DAM_VALLEY_FIXTURE_REL) {
        Ok(text) => match ron::from_str::<DamValleyFixture>(&text) {
            Ok(f) => f,
            Err(err) => {
                bevy::log::warn!(
                    target: "dam_flood::fixture",
                    "dam valley fixture parse failed ({err}) — using defaults"
                );
                default_fixture()
            }
        },
        Err(err) => {
            bevy::log::warn!(
                target: "dam_flood::fixture",
                "dam valley fixture missing ({err}) — using defaults"
            );
            default_fixture()
        }
    }
}

/// Union of the three default fire plots (SW plateau, clear of dam/river).
fn default_woodland_test_zone() -> DamValleyAabb {
    default_woodland_fire_plots()
        .into_iter()
        .map(|p| p.aabb)
        .reduce(|a, b| DamValleyAabb::union(&a, &b))
        .unwrap_or(DamValleyAabb {
            min: (32, 32),
            max: (296, 160),
        })
}

/// Three ~104×104 plots: drought / typical summer / humid — same Forest family, firebreaks between.
fn default_woodland_fire_plots() -> Vec<WoodlandFirePlot> {
    vec![
        WoodlandFirePlot {
            id: "dry".into(),
            aabb: DamValleyAabb {
                min: (32, 32),
                max: (136, 136),
            },
            moisture: 0.14,
            strike_tile: (84, 84),
        },
        WoodlandFirePlot {
            id: "moderate".into(),
            aabb: DamValleyAabb {
                min: (168, 32),
                max: (272, 136),
            },
            moisture: 0.38,
            strike_tile: (220, 84),
        },
        WoodlandFirePlot {
            id: "moist".into(),
            aabb: DamValleyAabb {
                min: (32, 168),
                max: (136, 272),
            },
            moisture: 0.55,
            strike_tile: (84, 220),
        },
    ]
}

fn default_fixture() -> DamValleyFixture {
    DamValleyFixture {
        schema_version: 1,
        id: "dam_valley_v1_default".into(),
        extent_tiles: 640,
        river_baseflow_m3s: 0.0,
        narrows_tile: (320, 320),
        dam_span_tiles: 24,
        gauges: vec![
            DamValleyGaugeSpec {
                id: "G1".into(),
                label: "upstream".into(),
                tile: (320, 440),
                cross_section_half_tiles: 8,
            },
            DamValleyGaugeSpec {
                id: "G2".into(),
                label: "dam_site".into(),
                tile: (320, 320),
                cross_section_half_tiles: 8,
            },
            DamValleyGaugeSpec {
                id: "G3".into(),
                label: "downstream".into(),
                tile: (320, 200),
                cross_section_half_tiles: 8,
            },
        ],
        town_origin: (424, 392),
        nuclear_plant_origin: (360, 280),
        launch_site_origin: (200, 360),
        forest_floodplain: DamValleyAabb {
            min: (240, 240),
            max: (400, 400),
        },
        woodland_fire_plots: default_woodland_fire_plots(),
        woodland_test_zone: default_woodland_test_zone(),
        faction_start: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dam_valley_fixture_loads_or_defaults() {
        let f = load_dam_valley_fixture();
        assert!(f.schema_version >= 1);
        assert_eq!(f.gauges.len(), 3);
        // 0 = derived from the channel; a pin is a positive rate.
        assert!(f.river_baseflow_m3s >= 0.0);
    }
}
