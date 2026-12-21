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

// === D1 extended fixture: opt-in playthrough sites resolved from the valley geometry ===

/// River channel half-width (tiles). Mirrors `author_valley::RIVER_HALF_WIDTH`; a cell with
/// |x - river_x| <= this is the channel (`ValleyProfile::above_channel_m` returns 0 there).
const EXT_CHANNEL_HALF_WIDTH: i32 = 6;
/// Low pad sits this many tiles off the river axis — past the soft bank ramp on the dry terrace.
const EXT_LOW_PAD_DX: i32 = 16;
/// High pad sits further up the terrace slope (relative "high" for the S3 wet-vs-dry comparison).
const EXT_HIGH_PAD_DX: i32 = 60;
/// Upstream sites sit this many rows above the dam (inside the floodplain, below the valley head).
const EXT_UPSTREAM_Z_OFFSET: i32 = 40;
/// Bank-near-dam: one tile off the channel edge, this many rows downstream of the dam.
const EXT_BANK_DX: i32 = EXT_CHANNEL_HALF_WIDTH + 1;
const EXT_BANK_Z_OFFSET: i32 = 6;
/// Downstream crossing: the scenario's paved bridge crosses the river this many rows below the dam
/// (matches `dam_flood_df1` / `dam_flood_ext` PlaceCorridor at z = 236).
const EXT_CROSSING_Z_OFFSET: i32 = 84;
/// Bridge approach pads this far from the river axis (the paved waypoints at x = 296 / 344).
const EXT_CROSSING_APPROACH_DX: i32 = 24;
/// Floodplain inspection pad: this far off the channel, inside `forest_floodplain`.
const EXT_FLOODPLAIN_DX: i32 = 40;
/// Floodplain inspection row: this many rows below the floodplain's north edge.
const EXT_FLOODPLAIN_Z_INSET: i32 = 20;

/// One resolved extended-fixture site (D1): a camera-pan anchor + stage cue for manual play.
#[derive(Debug, Clone, PartialEq)]
pub struct DamFloodExtendedSite {
    /// Stable id (`upstream_shore`, `bank_near_dam`, …).
    pub id: &'static str,
    pub label: &'static str,
    /// Primary pan anchor (world tile).
    pub tile: (i32, i32),
    /// Optional secondary anchor (e.g. a "high" control pad or the far crossing approach).
    pub alt_tile: Option<(i32, i32)>,
    /// Stage window for the player action.
    pub stage_cue: &'static str,
    pub player_action: &'static str,
    pub observe: &'static str,
}

/// An extended site that could not be resolved to a suitable anchor.
#[derive(Debug, Clone, PartialEq)]
pub struct DamFloodExtendedSiteRejection {
    pub id: &'static str,
    pub reason: String,
}

/// Resolution outcome for one extended site: a resolved anchor, or an explicit rejection.
#[derive(Debug, Clone, PartialEq)]
pub enum DamFloodExtendedSiteResolve {
    Resolved(DamFloodExtendedSite),
    Rejected(DamFloodExtendedSiteRejection),
}

/// Resolve the 5 D1 extended-fixture sites from the valley geometry (river axis, dam row, dam
/// span, valley head, floodplain AABB, town). Anchors are validated: outside the map extent, or
/// inside the river channel (wet at S0), is an explicit [`DamFloodExtendedSiteRejection`].
#[must_use]
pub fn resolve_dam_flood_extended_sites(f: &DamValleyFixture) -> Vec<DamFloodExtendedSiteResolve> {
    let profile = super::author_valley::ValleyProfile::from_fixture(f);
    let river_x = profile.river_x;
    let dam_z = profile.dam_z.round() as i32;
    let extent = f.extent_tiles as i32;

    let mut out = Vec::with_capacity(5);

    // 1. Upstream shore: low + high pads on the east terrace, upstream of the dam.
    let upstream_z = dam_z + EXT_UPSTREAM_Z_OFFSET;
    out.push(site_or_reject(
        &profile,
        extent,
        "upstream_shore",
        "Upstream shore",
        (river_x + EXT_LOW_PAD_DX, upstream_z),
        Some((river_x + EXT_HIGH_PAD_DX, upstream_z)),
        "S0-S2 (observe S3)",
        "inspect elevation and place low and high plots before filling",
        "compare wet extent and service loss at S3 with the high control",
    ));

    // 2. Bank near dam: downstream east bank just off the channel, south of the dam footprint.
    out.push(site_or_reject(
        &profile,
        extent,
        "bank_near_dam",
        "Bank near dam",
        (river_x + EXT_BANK_DX, dam_z - EXT_BANK_Z_OFFSET),
        None,
        "S1-S4",
        "reserve entrance, attempt crossing, then connect legal road",
        "rejected preview and commit agree, legal route reaches network",
    ));

    // 3. Downstream crossing: the paved bridge over the river (west + east approaches).
    let crossing_z = dam_z - EXT_CROSSING_Z_OFFSET;
    out.push(site_or_reject(
        &profile,
        extent,
        "downstream_crossing",
        "Downstream crossing",
        (river_x - EXT_CROSSING_APPROACH_DX, crossing_z),
        Some((river_x + EXT_CROSSING_APPROACH_DX, crossing_z)),
        "before S5, after S6-S7",
        "establish delivery and elevated alternative before S5; after S6-S7 inspect disruption and choose detour",
        "record link state, route, deliveries and inventory before and after; distinguish delayed from blocked",
    ));

    // 4. Far high ground: the served town on the high terrace (fixture `town_origin`).
    out.push(site_or_reject(
        &profile,
        extent,
        "far_high_ground",
        "Far high ground",
        f.town_origin,
        None,
        "S4-S8",
        "keep an independent served site running",
        "track local water and service to detect unrelated global changes",
    ));

    // 5. Floodplain: forest interior off the channel, upstream of the dam.
    out.push(site_or_reject(
        &profile,
        extent,
        "floodplain",
        "Floodplain",
        (river_x + EXT_FLOODPLAIN_DX, f.forest_floodplain.max.1 - EXT_FLOODPLAIN_Z_INSET),
        None,
        "S8",
        "inspect receded land before attempting repair",
        "separate dry ground, remaining damage and restored service",
    ));

    out
}

fn site_or_reject(
    profile: &super::author_valley::ValleyProfile,
    extent: i32,
    id: &'static str,
    label: &'static str,
    tile: (i32, i32),
    alt_tile: Option<(i32, i32)>,
    stage_cue: &'static str,
    player_action: &'static str,
    observe: &'static str,
) -> DamFloodExtendedSiteResolve {
    let mut problems = Vec::new();
    if let Some(e) = anchor_error(profile, extent, tile) {
        problems.push(format!("primary {e}"));
    }
    if let Some(alt) = alt_tile {
        if let Some(e) = anchor_error(profile, extent, alt) {
            problems.push(format!("alternate {e}"));
        }
    }
    if problems.is_empty() {
        DamFloodExtendedSiteResolve::Resolved(DamFloodExtendedSite {
            id,
            label,
            tile,
            alt_tile,
            stage_cue,
            player_action,
            observe,
        })
    } else {
        DamFloodExtendedSiteResolve::Rejected(DamFloodExtendedSiteRejection {
            id,
            reason: problems.join("; "),
        })
    }
}

fn anchor_error(
    profile: &super::author_valley::ValleyProfile,
    extent: i32,
    tile: (i32, i32),
) -> Option<String> {
    let (x, z) = tile;
    if x < 0 || x >= extent || z < 0 || z >= extent {
        return Some(format!(
            "tile {tile:?} is outside the {extent}×{extent} map extent"
        ));
    }
    if profile.above_channel_m(x, z) <= 0.0 {
        return Some(format!(
            "tile {tile:?} is in the river channel (would be wet at S0)"
        ));
    }
    None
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

    /// Resolve every site to `(id, tile, alt_tile)`, panicking on any rejection.
    fn resolved_tiles(fx: &DamValleyFixture) -> Vec<(&'static str, (i32, i32), Option<(i32, i32)>)> {
        resolve_dam_flood_extended_sites(fx)
            .into_iter()
            .map(|r| match r {
                DamFloodExtendedSiteResolve::Resolved(s) => (s.id, s.tile, s.alt_tile),
                DamFloodExtendedSiteResolve::Rejected(rej) => {
                    panic!("expected resolved site, got rejection for {}: {}", rej.id, rej.reason)
                }
            })
            .collect()
    }

    #[test]
    fn extended_sites_resolve_from_valley_geometry() {
        let fx = default_fixture();
        let sites = resolved_tiles(&fx);
        assert_eq!(sites.len(), 5);
        let by_id: std::collections::HashMap<&str, ((i32, i32), Option<(i32, i32)>)> = sites
            .into_iter()
            .map(|(id, t, a)| (id, (t, a)))
            .collect();
        // river_x = 320, dam_z = 320, extent = 640, town = (424, 392), floodplain max = (400, 400).
        assert_eq!(by_id["upstream_shore"], ((336, 360), Some((380, 360))));
        assert_eq!(by_id["bank_near_dam"], ((327, 314), None));
        assert_eq!(by_id["downstream_crossing"], ((296, 236), Some((344, 236))));
        assert_eq!(by_id["far_high_ground"], ((424, 392), None));
        assert_eq!(by_id["floodplain"], ((360, 380), None));
    }

    #[test]
    fn extended_sites_reject_unsuitable_sites_explicitly() {
        // Shove the valley into the map corner: the bank and the crossing approaches fall outside
        // the extent, and the town sits in the river channel. Each must be an explicit rejection.
        let mut fx = default_fixture();
        fx.narrows_tile = (4, 4);
        fx.town_origin = (4, 4); // river_x = 4 → channel (wet at S0)
        let res = resolve_dam_flood_extended_sites(&fx);
        let rejected: Vec<&DamFloodExtendedSiteRejection> = res
            .iter()
            .filter_map(|r| match r {
                DamFloodExtendedSiteResolve::Rejected(rej) => Some(rej),
                _ => None,
            })
            .collect();
        assert!(!rejected.is_empty(), "expected at least one rejection");

        let in_channel = rejected
            .iter()
            .find(|r| r.id == "far_high_ground")
            .expect("town-in-channel site is rejected");
        assert!(
            in_channel.reason.contains("river channel"),
            "reason should name the channel: {}",
            in_channel.reason
        );

        let outside = rejected
            .iter()
            .find(|r| r.id == "downstream_crossing")
            .expect("crossing outside the extent is rejected");
        assert!(
            outside.reason.contains("outside"),
            "reason should name the extent: {}",
            outside.reason
        );
    }

    #[test]
    fn default_fixture_is_unchanged_by_the_extended_path() {
        // The authored default (seed 77 / DF-1) is untouched by the opt-in resolver, and still
        // resolves all 5 sites without rejection.
        let fx = load_dam_valley_fixture();
        assert_eq!(fx.narrows_tile, (320, 320));
        assert_eq!(fx.dam_span_tiles, 24);
        assert_eq!(fx.gauges.len(), 3);
        assert_eq!(fx.town_origin, (424, 392));
        assert_eq!(fx.forest_floodplain.max, (400, 400));
        assert_eq!(fx.extent_tiles, 640);
        // Pure (&self) resolver: it reads geometry, never mutates it, and the default valley
        // resolves every extended site.
        let res = resolve_dam_flood_extended_sites(&fx);
        assert_eq!(res.len(), 5);
        assert!(
            res.iter()
                .all(|r| matches!(r, DamFloodExtendedSiteResolve::Resolved(_))),
            "default valley must resolve all extended sites: {res:?}"
        );
    }
}
