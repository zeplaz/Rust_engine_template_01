//! Scenario map section (PLAN-DAM-FLOOD-PROMOTE-v1 P3) — sites, faction start, stamps, etc.
//!
//! Applied by generic systems; DamFlood is one producer of this data (RON `map:` block).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use bevy::math::IVec2;

use crate::ai::faction::{FactionStartConfig, LocalPlayerOwner};
use crate::combat::balance::{FrontBalance, UnitKind};
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteArchetype, SiteId,
};
use crate::terrain::generation::water_class::WorldWaterGrid;

use super::scenario_types::ScenarioFileV1;

/// True when this launch is the DamFlood session (TestScene alias and/or scenario path).
#[must_use]
pub fn dam_flood_session_active(launch: Option<&crate::engine::EngineLaunchArgs>) -> bool {
    let Some(launch) = launch else {
        return false;
    };
    if launch.test_scene.is_dam_flood() {
        return true;
    }
    launch
        .scenario_path
        .as_deref()
        .is_some_and(|p| {
            p.contains("dam_flood") || p.contains("dam_valley") || p.contains("dam_flood_ad")
        })
}

/// Optional map / world seed block on [`ScenarioFileV1`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioMapV1 {
    #[serde(default)]
    pub extent_tiles: Option<u32>,
    #[serde(default)]
    pub world_seed: Option<u64>,
    #[serde(default)]
    pub terrain_stamps: Vec<ScenarioTerrainStampRefV1>,
    #[serde(default)]
    pub river_inflows: Vec<ScenarioRiverInflowV1>,
    #[serde(default)]
    pub gauges: Vec<ScenarioGaugeSpecV1>,
    /// Path to [`FactionStartConfig`] RON.
    #[serde(default)]
    pub faction_start: Option<String>,
    /// Path to [`crate::strategic::relations::RelationSeedFile`] RON (PLAN-FACTION-RELATIONS R0).
    #[serde(default)]
    pub relations: Option<String>,
    #[serde(default)]
    pub initial_sites: Vec<ScenarioInitialSiteV1>,
    #[serde(default)]
    pub formations: Vec<ScenarioFormationV1>,
    #[serde(default)]
    pub camera: Option<ScenarioCameraFocusV1>,
    /// Map-start plants and towns come wired: the prebuilt grid layer
    /// ([`crate::construction::PrebuiltInfrastructure`]) lays plant ─HV─ substation ─LV─ loads
    /// through the power-line commit once the initial sites settle. Off: a fresh map, grids
    /// come from whoever builds them.
    #[serde(default)]
    pub prebuilt_power_grid: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioTerrainStampRefV1 {
    /// Path or inline id; empty = unused until stamp assets land.
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioRiverInflowV1 {
    pub inflow_m3s: f32,
    #[serde(default)]
    pub min_release_m3s: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioGaugeSpecV1 {
    pub id: String,
    pub label: String,
    pub tile: (i32, i32),
    #[serde(default = "default_gauge_half")]
    pub cross_section_half_tiles: u32,
}

fn default_gauge_half() -> u32 {
    4
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioInitialSiteV1 {
    pub origin: (i32, i32),
    pub width: u32,
    pub depth: u32,
    /// SiteArchetype name (`PowerPlant`, `CivilHousing`, `MilitaryBase`, …).
    pub archetype: String,
    #[serde(default)]
    pub catalog_id: Option<String>,
    /// Already standing when the map starts (default). `false` = a build order the map opens with.
    #[serde(default = "default_initial_site_built")]
    pub start_built: bool,
}

fn default_initial_site_built() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioFormationV1 {
    pub kind: String,
    pub tile: (i32, i32),
    #[serde(default)]
    pub missiles: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioCameraFocusV1 {
    pub center: (i32, i32),
    #[serde(default = "default_cam_pad")]
    pub pad_tiles: f32,
}

fn default_cam_pad() -> f32 {
    36.0
}

/// Map block from the active scenario file (set when the script loads).
#[derive(Resource, Debug, Clone, Default)]
pub struct LoadedScenarioMap(pub Option<ScenarioMapV1>);

#[must_use]
pub fn parse_site_archetype(name: &str) -> Option<SiteArchetype> {
    match name.trim() {
        "CivilHousing" => Some(SiteArchetype::CivilHousing),
        "Factory" => Some(SiteArchetype::Factory),
        "PowerPlant" => Some(SiteArchetype::PowerPlant),
        "RailDepot" => Some(SiteArchetype::RailDepot),
        "MilitaryBase" => Some(SiteArchetype::MilitaryBase),
        "Airbase" => Some(SiteArchetype::Airbase),
        "RadarSite" => Some(SiteArchetype::RadarSite),
        "SensorPost" => Some(SiteArchetype::SensorPost),
        "TrenchLine" => Some(SiteArchetype::TrenchLine),
        "BunkerComplex" => Some(SiteArchetype::BunkerComplex),
        "DefensiveWall" => Some(SiteArchetype::DefensiveWall),
        "DragonTeeth" => Some(SiteArchetype::DragonTeeth),
        "Minefield" => Some(SiteArchetype::Minefield),
        "FuelDepot" => Some(SiteArchetype::FuelDepot),
        "WaterPlant" => Some(SiteArchetype::WaterPlant),
        "Dam" => Some(SiteArchetype::Dam),
        _ => None,
    }
}

/// Store map from a freshly deserialized [`ScenarioFileV1`].
pub fn remember_scenario_map(file: &ScenarioFileV1, loaded: &mut LoadedScenarioMap) {
    loaded.0 = file.map.clone();
}

/// PreStartup: faction start from launch `--scenario` map, else DamFlood fixture path.
pub fn apply_scenario_map_faction_start_system(
    mut commands: Commands,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
) {
    let Some(launch) = launch else {
        return;
    };
    if let Some(path) = launch.scenario_path.as_deref() {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(file) = ron::from_str::<ScenarioFileV1>(&text) {
                if let Some(map) = file.map.as_ref() {
                    if let Some(cfg) = map
                        .faction_start
                        .as_deref()
                        .and_then(FactionStartConfig::load_path)
                    {
                        commands.insert_resource(cfg);
                        return;
                    }
                }
            }
        }
    }
    // Alias: `--test dam` without an explicit map still uses the valley fixture path.
    if launch.test_scene.is_dam_flood() {
        let fixture = crate::scenario::dam_flood::load_dam_valley_fixture();
        if let Some(cfg) = fixture
            .faction_start
            .as_deref()
            .and_then(FactionStartConfig::load_path)
        {
            commands.insert_resource(cfg);
        }
    }
}

#[must_use]
pub fn parse_unit_kind(name: &str) -> Option<UnitKind> {
    match name.trim() {
        "Infantry" => Some(UnitKind::Infantry),
        "Mechanized" => Some(UnitKind::Mechanized),
        "Armor" => Some(UnitKind::Armor),
        "Artillery" => Some(UnitKind::Artillery),
        "Recon" => Some(UnitKind::Recon),
        "Engineer" => Some(UnitKind::Engineer),
        "AirDefense" => Some(UnitKind::AirDefense),
        _ => None,
    }
}

/// Commit `initial_sites` once the map is known (harness / loader calls after script load).
pub fn apply_scenario_map_initial_sites(
    map: &ScenarioMapV1,
    commands: &mut Commands,
    commit: &mut MessageWriter<CommitConstructionSiteEvent>,
) {
    commands.insert_resource(crate::construction::PrebuiltInfrastructure { power: map.prebuilt_power_grid });
    if map.initial_sites.is_empty() {
        return;
    }
    let owner = commands.spawn(Name::new("ScenarioMapPlayer")).id();
    commands.insert_resource(LocalPlayerOwner(Some(owner)));
    for site in &map.initial_sites {
        let Some(archetype) = parse_site_archetype(&site.archetype) else {
            warn!(
                target: "scenario::map",
                "unknown initial_site archetype {:?} — skipped",
                site.archetype
            );
            continue;
        };
        let (ox, oz) = site.origin;
        commit.write(CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner,
            archetype,
            origin: BuildSiteTile {
                x: ox.max(0) as u32,
                z: oz.max(0) as u32,
            },
            footprint: FootprintTiles {
                width: site.width.max(1),
                depth: site.depth.max(1),
            },
            layer: LayerType::Surface,
            catalog_id: site.catalog_id.clone(),
            placement: None,
            // A map's initial sites are its existing buildings (town, plant, base), not build
            // orders: they used to start Planned and pull the player's concrete off the dam.
            start_built: site.start_built,
        });
    }
}

/// Spawn map formations (dry-snap when a water grid is present). Optional `missiles` → cruise mag.
pub fn apply_scenario_map_formations(
    map: &ScenarioMapV1,
    commands: &mut Commands,
    balance: &FrontBalance,
    grid: Option<&WorldWaterGrid>,
) {
    if map.formations.is_empty() {
        return;
    }
    let dry = |ox: i32, oz: i32| {
        let o = IVec2::new(ox, oz);
        grid.map(|g| crate::systems::water::nearest_dry_tile(g, o, 24))
            .unwrap_or(o)
    };
    for f in &map.formations {
        let Some(kind) = parse_unit_kind(&f.kind) else {
            warn!(
                target: "scenario::map",
                "unknown formation kind {:?} — skipped",
                f.kind
            );
            continue;
        };
        let tile = dry(f.tile.0, f.tile.1);
        let entity = crate::combat::formation::spawn_formation(
            commands,
            crate::combat::formation::Formation::new(0, kind, tile),
            balance,
        );
        if let Some(n) = f.missiles.filter(|n| *n > 0) {
            commands.entity(entity).insert(
                crate::combat::missile_supply::MissilePackage::with_count(
                    crate::combat::capability_toe::MissileClass::GenericCruise,
                    n,
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_power_and_dam_archetypes() {
        assert_eq!(
            parse_site_archetype("PowerPlant"),
            Some(SiteArchetype::PowerPlant)
        );
        assert_eq!(parse_site_archetype("Dam"), Some(SiteArchetype::Dam));
        assert!(parse_site_archetype("Nope").is_none());
    }

    #[test]
    fn parses_formation_kinds() {
        assert_eq!(parse_unit_kind("Infantry"), Some(UnitKind::Infantry));
        assert_eq!(parse_unit_kind("AirDefense"), Some(UnitKind::AirDefense));
        assert!(parse_unit_kind("Tank").is_none());
    }

    #[test]
    fn map_ron_roundtrip_minimal() {
        let map = ScenarioMapV1 {
            faction_start: Some("assets/configs/scenario/faction_start_dam_valley_v1.ron".into()),
            initial_sites: vec![ScenarioInitialSiteV1 {
                origin: (160, 152),
                width: 12,
                depth: 2,
                archetype: "Dam".into(),
                catalog_id: Some("dam_embankment_hydro_v1".into()),
                start_built: false,
            }],
            ..Default::default()
        };
        let text = ron::ser::to_string(&map).expect("ser");
        let back: ScenarioMapV1 = ron::from_str(&text).expect("de");
        assert_eq!(back.initial_sites.len(), 1);
        assert_eq!(
            back.initial_sites[0].catalog_id.as_deref(),
            Some("dam_embankment_hydro_v1")
        );
    }
}
