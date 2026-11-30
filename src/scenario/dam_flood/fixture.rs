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
    pub hydro_plant_origin: (i32, i32),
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
    pub road_bridge_tile: (i32, i32),
    /// Gravel supply roads the scene's trucks need (PLAN-ROADS-v1 RD-11): HQ -> dam abutment and
    /// down the west bank to the bridge. Each is one committed straight line (head, tail).
    #[serde(default = "default_supply_roads")]
    pub supply_roads: Vec<((i32, i32), (i32, i32))>,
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
    320
}
fn default_baseflow() -> f32 {
    150.0
}
fn default_span() -> u32 {
    12
}
fn default_half() -> u32 {
    4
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
            min: (16, 16),
            max: (148, 80),
        })
}

/// Three ~52×52 plots: drought / typical summer / humid — same Forest family, firebreaks between.
fn default_woodland_fire_plots() -> Vec<WoodlandFirePlot> {
    vec![
        WoodlandFirePlot {
            id: "dry".into(),
            aabb: DamValleyAabb {
                min: (16, 16),
                max: (68, 68),
            },
            moisture: 0.14,
            strike_tile: (42, 42),
        },
        WoodlandFirePlot {
            id: "moderate".into(),
            aabb: DamValleyAabb {
                min: (84, 16),
                max: (136, 68),
            },
            moisture: 0.38,
            strike_tile: (110, 42),
        },
        WoodlandFirePlot {
            id: "moist".into(),
            aabb: DamValleyAabb {
                min: (16, 84),
                max: (68, 136),
            },
            moisture: 0.55,
            strike_tile: (42, 110),
        },
    ]
}

fn default_supply_roads() -> Vec<((i32, i32), (i32, i32))> {
    // HQ → dam approach (last hop used to stop short of the narrows) + spur toward the yards.
    vec![
        ((140, 168), (146, 157)),
        ((146, 157), (153, 156)),
        ((153, 156), (160, 160)),
        ((146, 157), (152, 110)),
    ]
}

fn default_fixture() -> DamValleyFixture {
    DamValleyFixture {
        schema_version: 1,
        id: "dam_valley_v1_default".into(),
        extent_tiles: 320,
        river_baseflow_m3s: 220.0,
        narrows_tile: (160, 160),
        dam_span_tiles: 12,
        gauges: vec![
            DamValleyGaugeSpec {
                id: "G1".into(),
                label: "upstream".into(),
                tile: (160, 220),
                cross_section_half_tiles: 4,
            },
            DamValleyGaugeSpec {
                id: "G2".into(),
                label: "dam_site".into(),
                tile: (160, 160),
                cross_section_half_tiles: 4,
            },
            DamValleyGaugeSpec {
                id: "G3".into(),
                label: "downstream".into(),
                tile: (160, 100),
                cross_section_half_tiles: 4,
            },
        ],
        town_origin: (212, 196),
        nuclear_plant_origin: (180, 140),
        hydro_plant_origin: (160, 152),
        launch_site_origin: (100, 180),
        forest_floodplain: DamValleyAabb {
            min: (120, 120),
            max: (200, 200),
        },
        woodland_fire_plots: default_woodland_fire_plots(),
        woodland_test_zone: default_woodland_test_zone(),
        road_bridge_tile: (160, 110),
        supply_roads: default_supply_roads(),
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
        assert!(f.river_baseflow_m3s > 0.0);
    }
}
