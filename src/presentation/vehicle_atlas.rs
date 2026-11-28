//! Vehicle tilemap atlas catalog → Bevy sprite sheets (Artist Studio vehicle refine V1/V2).
//!
//! Presentation-only: reads promoted PNGs under `assets/textures/vehicles/` and never writes sim.

use bevy::prelude::*;
use serde::Deserialize;

const CATALOG_PATH: &str = "configs/vehicles/vehicle_atlas_catalog.ron";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleLoadKey {
    Empty,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleLightingKey {
    Midday,
    Night,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogSheet {
    load: String,
    lighting: String,
    path: String,
}

fn parse_load(s: &str) -> VehicleLoadKey {
    match s.trim().to_ascii_lowercase().as_str() {
        "full" => VehicleLoadKey::Full,
        _ => VehicleLoadKey::Empty,
    }
}

fn parse_lighting(s: &str) -> VehicleLightingKey {
    match s.trim().to_ascii_lowercase().as_str() {
        "night" => VehicleLightingKey::Night,
        _ => VehicleLightingKey::Midday,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogFamily {
    id: String,
    #[serde(default)]
    kind: String,
    columns: u32,
    rows: u32,
    tile_px: u32,
    facings: u32,
    sheets: Vec<CatalogSheet>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogFile {
    schema_version: u32,
    default_family: String,
    families: Vec<CatalogFamily>,
}

#[derive(Clone, Debug)]
pub struct VehicleSheetHandles {
    pub image: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
}

#[derive(Clone, Debug)]
pub struct VehicleFamilyAtlas {
    pub id: String,
    pub kind: String,
    pub facings: u8,
    pub sheets: std::collections::HashMap<(VehicleLoadKey, VehicleLightingKey), VehicleSheetHandles>,
}

/// Loaded vehicle atlases for logistics truck / bus sprites.
#[derive(Resource, Debug, Default)]
pub struct VehicleAtlasCatalog {
    pub default_family: String,
    pub by_id: std::collections::HashMap<String, VehicleFamilyAtlas>,
    pub ready: bool,
}

impl VehicleAtlasCatalog {
    #[must_use]
    pub fn sheet(
        &self,
        family: &str,
        load: VehicleLoadKey,
        lighting: VehicleLightingKey,
    ) -> Option<&VehicleSheetHandles> {
        let fam = self
            .by_id
            .get(family)
            .or_else(|| self.by_id.get(&self.default_family))?;
        fam.sheets
            .get(&(load, lighting))
            .or_else(|| fam.sheets.get(&(VehicleLoadKey::Empty, VehicleLightingKey::Midday)))
    }

    #[must_use]
    pub fn family_for_mode(&self, is_rail: bool, prefer_bus: bool) -> &str {
        if is_rail {
            return self.default_family.as_str();
        }
        if prefer_bus && self.by_id.contains_key("bus_01") {
            return "bus_01";
        }
        self.default_family.as_str()
    }
}

pub fn load_vehicle_atlas_catalog_system(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    let path = std::path::Path::new("assets").join(CATALOG_PATH);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            warn!("vehicle atlas catalog missing at {}: {e}", path.display());
            commands.insert_resource(VehicleAtlasCatalog::default());
            return;
        }
    };
    let file: CatalogFile = match ron::from_str(&text) {
        Ok(f) => f,
        Err(e) => {
            warn!("vehicle atlas catalog parse failed: {e}");
            commands.insert_resource(VehicleAtlasCatalog::default());
            return;
        }
    };
    if file.schema_version != 1 {
        warn!(
            "vehicle atlas catalog schema_version {} unsupported",
            file.schema_version
        );
    }

    let mut by_id = std::collections::HashMap::new();
    for fam in file.families {
        let layout = layouts.add(TextureAtlasLayout::from_grid(
            UVec2::new(fam.tile_px, fam.tile_px),
            fam.columns,
            fam.rows,
            None,
            None,
        ));
        let mut sheets = std::collections::HashMap::new();
        for s in fam.sheets {
            sheets.insert(
                (parse_load(&s.load), parse_lighting(&s.lighting)),
                VehicleSheetHandles {
                    image: asset_server.load(s.path),
                    layout: layout.clone(),
                },
            );
        }
        by_id.insert(
            fam.id.clone(),
            VehicleFamilyAtlas {
                id: fam.id,
                kind: fam.kind,
                facings: fam.facings.min(8) as u8,
                sheets,
            },
        );
    }

    commands.insert_resource(VehicleAtlasCatalog {
        default_family: file.default_family,
        by_id,
        ready: true,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ron_parses_and_lists_three_families() {
        let text = std::fs::read_to_string("assets/configs/vehicles/vehicle_atlas_catalog.ron")
            .expect("catalog on disk");
        let file: CatalogFile = ron::from_str(&text).expect("ron");
        assert_eq!(file.schema_version, 1);
        assert_eq!(file.default_family, "civ_truck_01");
        assert_eq!(file.families.len(), 3);
        let civ = file.families.iter().find(|f| f.id == "civ_truck_01").unwrap();
        assert_eq!(civ.columns, 3);
        assert_eq!(civ.rows, 3);
        assert_eq!(civ.tile_px, 512);
        assert_eq!(civ.sheets.len(), 4);
    }
}
