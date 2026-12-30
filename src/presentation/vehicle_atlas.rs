//! Vehicle tilemap atlas catalog → Bevy sprite sheets (Artist Studio vehicle refine V1/V2).
//!
//! Presentation-only: reads promoted PNGs under `assets/textures/vehicles/` and never writes sim.

use bevy::prelude::*;
use serde::Deserialize;

use crate::presentation::vehicle_roles::{VehicleRole, VehicleRoleTable};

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

/// Own art = every sheet path names this family (stand-ins point at another folder).
fn sheets_are_own(id: &str, sheets: &[CatalogSheet]) -> bool {
    !sheets.is_empty() && sheets.iter().all(|s| s.path.contains(id))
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
    #[serde(default)]
    turret: Option<CatalogTurret>,
}

/// Turret pictures with their own grid. The family's `sheets` then show the hull alone.
#[derive(Debug, Clone, Deserialize)]
struct CatalogTurret {
    columns: u32,
    rows: u32,
    tile_px: u32,
    aims: u32,
    forward: f32,
    sheets: Vec<CatalogTurretSheet>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogTurretSheet {
    lighting: String,
    path: String,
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

/// Turret layer of a family. Every cell has the turret's pivot in its middle.
#[derive(Clone, Debug)]
pub struct VehicleTurretAtlas {
    pub aims: u8,
    /// Pivot ahead of the vehicle's middle, as a share of the body's edge.
    pub forward: f32,
    pub sheets: std::collections::HashMap<VehicleLightingKey, VehicleSheetHandles>,
}

#[derive(Clone, Debug)]
pub struct VehicleFamilyAtlas {
    pub id: String,
    pub kind: String,
    pub facings: u8,
    /// False when sheet paths belong to another family (e.g. mbt → ural stand-in).
    pub own_art: bool,
    pub sheets: std::collections::HashMap<(VehicleLoadKey, VehicleLightingKey), VehicleSheetHandles>,
    pub turret: Option<VehicleTurretAtlas>,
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

    /// Prefer a family id when present, else default.
    #[must_use]
    pub fn prefer<'a>(&'a self, id: &'a str) -> &'a str {
        if self.by_id.contains_key(id) {
            id
        } else {
            self.default_family.as_str()
        }
    }

    /// True when this family's sheets live under its own texture folder (not a stand-in).
    #[must_use]
    pub fn has_own_art(&self, family: &str) -> bool {
        self.by_id.get(family).is_some_and(|f| f.own_art)
    }
}

/// World sprite size (metres) from grammar proportions. Sheet cells are square with padding.
#[must_use]
pub fn sprite_size_for_family(
    family: &str,
    grammar: &crate::presentation::vehicle_grammar::VehicleGrammarRegistry,
) -> Vec2 {
    const PAD: f32 = 1.2;
    if let Some(g) = grammar.get(family) {
        let s = g.proportions.length_m.max(g.proportions.width_m) * PAD;
        return Vec2::splat(s.clamp(5.0, 16.0));
    }
    Vec2::splat(8.0)
}

/// MP-5/6: sheets for a unit kind's vehicle.
/// Returns `None` when dedicated art is missing — callers use a faction-tint box, not a fake ural tank.
#[must_use]
pub fn family_for_unit_kind<'a>(
    kind: crate::combat::UnitKind,
    catalog: &'a VehicleAtlasCatalog,
    roles: &'a VehicleRoleTable,
) -> Option<&'a str> {
    let role = VehicleRole::for_unit(kind)?;
    let family = roles.family(role);
    if catalog.has_own_art(family) {
        return Some(family);
    }
    // Only the built-in engineer truck may borrow the default truck; a swapped one never poses as it.
    let borrows = role == VehicleRole::UnitEngineer && family == role.built_in();
    (borrows && catalog.has_own_art(&catalog.default_family)).then_some(catalog.default_family.as_str())
}

/// Sheet cell for a direction (+Y north, up the map). Cell 0 drives up, then clockwise by 45°.
/// Each cell covers 22.5° either side, so a compass heading never sits between two pictures.
#[must_use]
pub fn facing_from_dir(d: Vec2) -> u8 {
    if d.length_squared() < 1e-4 {
        return 0;
    }
    let sector = (d.x.atan2(d.y) / (std::f32::consts::TAU / 8.0)).round() as i32;
    sector.rem_euclid(8) as u8
}

/// Apply an atlas cell to a sprite (shared by truck + formation views).
pub fn apply_vehicle_sprite(
    sprite: &mut Sprite,
    catalog: &VehicleAtlasCatalog,
    family: &str,
    load: VehicleLoadKey,
    lighting: VehicleLightingKey,
    facing: u8,
    size: Vec2,
) {
    let Some(sheet) = catalog.sheet(family, load, lighting) else {
        return;
    };
    let facings = catalog
        .by_id
        .get(family)
        .or_else(|| catalog.by_id.get(&catalog.default_family))
        .map(|f| f.facings.max(1))
        .unwrap_or(8);
    let index = (facing as usize) % (facings as usize);
    sprite.image = sheet.image.clone();
    sprite.texture_atlas = Some(TextureAtlas {
        layout: sheet.layout.clone(),
        index,
    });
    sprite.custom_size = Some(size);
}

/// Flat (2D) sprite colour of a vehicle: scorched when it has lost a part, else unchanged.
#[must_use]
pub fn damaged_sprite_tint(color: Color, damaged: bool) -> Color {
    if !damaged {
        return color;
    }
    let c = color.to_linear();
    Color::linear_rgba(c.red * 0.55, c.green * 0.35, c.blue * 0.3, c.alpha)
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
        let own_art = sheets_are_own(&fam.id, &fam.sheets);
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
        let turret = fam.turret.map(|t| {
            let layout = layouts.add(TextureAtlasLayout::from_grid(
                UVec2::splat(t.tile_px),
                t.columns,
                t.rows,
                None,
                None,
            ));
            let sheets = t.sheets.into_iter().map(|s| {
                let image = asset_server.load(s.path);
                (parse_lighting(&s.lighting), VehicleSheetHandles { image, layout: layout.clone() })
            });
            VehicleTurretAtlas { aims: t.aims.clamp(1, 64) as u8, forward: t.forward, sheets: sheets.collect() }
        });
        by_id.insert(
            fam.id.clone(),
            VehicleFamilyAtlas {
                id: fam.id,
                kind: fam.kind,
                facings: fam.facings.min(8) as u8,
                own_art,
                sheets,
                turret,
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
    fn catalog_ron_parses_and_lists_families() {
        let text = std::fs::read_to_string("assets/configs/vehicles/vehicle_atlas_catalog.ron")
            .expect("catalog on disk");
        let file: CatalogFile = ron::from_str(&text).expect("ron");
        assert_eq!(file.schema_version, 1);
        assert_eq!(file.default_family, "civ_truck_01");
        assert!(file.families.len() >= 3);
        let civ = file.families.iter().find(|f| f.id == "civ_truck_01").unwrap();
        assert_eq!(civ.columns, 3);
        assert_eq!(civ.rows, 3);
        assert_eq!(civ.tile_px, 512);
        assert_eq!(civ.sheets.len(), 4);
        assert!(
            civ.sheets.iter().all(|s| s.path.contains("civ_truck_01")),
            "civ sheets must be own-art paths"
        );
        for id in ["mbt_01", "ifv_01", "spg_01", "aa_01", "recon_01"] {
            let fam = file.families.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("{id} missing"));
            assert!(fam.sheets.iter().all(|s| s.path.contains(id)), "{id} must draw its own sheets");
            let turret = fam.turret.as_ref().unwrap_or_else(|| panic!("{id} has no turret sheets"));
            for light in ["midday", "night"] {
                assert!(turret.sheets.iter().any(|s| s.lighting == light && s.path.contains(id)), "{id} {light}");
            }
        }
    }

    /// The shipped families with their art flags, without loading any image.
    fn shipped_catalog() -> VehicleAtlasCatalog {
        let text = std::fs::read_to_string("assets/configs/vehicles/vehicle_atlas_catalog.ron")
            .expect("catalog on disk");
        let file: CatalogFile = ron::from_str(&text).expect("ron");
        let mut catalog = VehicleAtlasCatalog { default_family: file.default_family, ..default() };
        for f in file.families {
            let own_art = sheets_are_own(&f.id, &f.sheets);
            let row = VehicleFamilyAtlas {
                id: f.id.clone(),
                kind: f.kind,
                facings: 8,
                own_art,
                sheets: Default::default(),
                turret: None,
            };
            catalog.by_id.insert(f.id, row);
        }
        catalog
    }

    #[test]
    fn the_shipped_role_file_draws_every_unit_as_the_old_list_did() {
        use crate::combat::UnitKind;
        let catalog = shipped_catalog();
        let registry = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let path = crate::presentation::vehicle_roles::vehicle_roles_path();
        let (roles, _) = crate::presentation::vehicle_roles::load_vehicle_role_table(&path, &registry);
        for kind in UnitKind::ALL {
            let old = match kind {
                UnitKind::Infantry => None,
                UnitKind::Armor => Some("mbt_01"),
                UnitKind::Mechanized => Some("ifv_01"),
                UnitKind::Artillery => Some("spg_01"),
                UnitKind::AirDefense => Some("aa_01"),
                UnitKind::Recon => Some("recon_01"),
                UnitKind::Engineer => Some("ural_01"),
            };
            let old = old.filter(|id| catalog.has_own_art(id));
            assert_eq!(family_for_unit_kind(kind, &catalog, &roles), old, "{kind:?}");
        }
    }

    #[test]
    fn a_swapped_engineer_without_sheets_is_not_drawn_as_a_truck() {
        let catalog = shipped_catalog();
        let registry = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let text = "(schema_version: 1, roles: [(id: \"unit_engineer\", family: \"dozer_01\")])";
        let (roles, _) = VehicleRoleTable::from_ron(text, &registry);
        assert_eq!(roles.family(VehicleRole::UnitEngineer), "dozer_01");
        assert_eq!(family_for_unit_kind(crate::combat::UnitKind::Engineer, &catalog, &roles), None);
    }

    /// Every sheet shows up, up-right, right, down-right, down, down-left, left, up-left.
    #[test]
    fn facing_picks_the_cell_that_drives_that_way() {
        let compass = [(0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1), (-1, 0), (-1, 1)];
        for (cell, (x, y)) in compass.into_iter().enumerate() {
            let d = IVec2::new(x, y).as_vec2();
            for nudge in [-0.05_f32, 0.0, 0.05] {
                assert_eq!(facing_from_dir(d + d.perp() * nudge), cell as u8, "{x},{y} nudged {nudge}");
            }
        }
    }

    #[test]
    fn sprite_size_follows_grammar_length() {
        let reg = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let civ = sprite_size_for_family("civ_truck_01", &reg);
        let bus = sprite_size_for_family("bus_01", &reg);
        assert!(civ.x < 10.0, "civ was 10×10 square; expect ~7.7 from 6.4m, got {civ:?}");
        assert!(bus.x > civ.x, "bus longer than civ truck");
        assert!((civ.x - 6.4 * 1.2).abs() < 0.05);
    }

    /// Studio review §7 (promote down): a drawn vehicle keeps the grammar's metres.
    /// The sprite is a square sized from the longest grammar side, so drawn length to
    /// width survives only if every cell is square, every sheet matches its grid and
    /// the clamp never rescales a catalog family. Art proportions per facing are the
    /// studio's massing QC (`vehicle_massing_qc`).
    #[test]
    fn catalog_sprites_keep_grammar_metres() {
        let text = std::fs::read_to_string("assets/configs/vehicles/vehicle_atlas_catalog.ron")
            .expect("catalog on disk");
        let file: CatalogFile = ron::from_str(&text).expect("ron");
        let reg = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        for fam in &file.families {
            let g = reg
                .get(&fam.id)
                .unwrap_or_else(|| panic!("{}: drawn family has no grammar metres", fam.id));
            let longest = g.proportions.length_m.max(g.proportions.width_m) * 1.2;
            let size = sprite_size_for_family(&fam.id, &reg);
            assert_eq!(size.x, size.y, "{}: sprite must stay square", fam.id);
            assert!(
                (size.x - longest).abs() < 1e-3,
                "{}: clamp rescales {longest:.2} m to {:.2} m",
                fam.id,
                size.x
            );
            assert!(fam.columns * fam.rows >= fam.facings, "{}: grid too small", fam.id);
            if let Some(t) = &fam.turret {
                let pivot = g.turret.as_ref().expect("a turret sheet needs a turret in the vehicle file").pivot_m;
                assert!(t.columns * t.rows >= t.aims, "{}: turret grid too small", fam.id);
                // The art tool draws a vehicle smaller when its gun would swing out of the cell.
                let muzzle = g.barrel.as_ref().map_or(0.0, |b| (b.center_m[0] - pivot[0]).abs() + b.size_m[0] * 0.5);
                let drawn = (0.49 * longest / (pivot[0].abs() + muzzle)).min(1.0);
                let forward = pivot[0] / longest * drawn;
                assert!((t.forward - forward).abs() < 2e-4, "{}: pivot {} drawn, {forward} in the vehicle file", fam.id, t.forward);
                for sheet in &t.sheets {
                    let size = image::image_dimensions(format!("assets/{}", sheet.path)).expect("turret sheet");
                    assert_eq!(size, (t.columns * t.tile_px, t.rows * t.tile_px), "{}", sheet.path);
                }
            }
            for sheet in &fam.sheets {
                let path = format!("assets/{}", sheet.path);
                let Ok((w, h)) = image::image_dimensions(&path) else {
                    panic!("{}: sheet missing {path}", fam.id);
                };
                assert_eq!(
                    (w, h),
                    (fam.columns * fam.tile_px, fam.rows * fam.tile_px),
                    "{}: {path} does not match its square-cell grid",
                    fam.id
                );
            }
        }
    }
}
