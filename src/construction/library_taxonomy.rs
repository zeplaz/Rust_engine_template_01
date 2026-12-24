//! Building Library taxonomy and role visibility (CAT-0, LIB-0 rule 5).
//!
//! Menu placement is data: each role row declares `library_subcategory` (`<category>.<sub>`) and
//! `library_visibility`; the order and labels live in `assets/configs/buildings/library_taxonomy.ron`.
//! UI code never decides where a building goes.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::Deserialize;

use super::build_tool_authority::BuildingArchetypeId;
use super::building_catalog::BuildingIntentPreview;
use super::building_definitions::menu_rows::MenuItem;
use super::building_definitions::{
    default_buildings_dir, intent_from_definition, BuildingDefinition, BuildingDefinitionRegistry,
};
use crate::entities::production::power::plant_registry::PlantDefinitionRegistry;
use crate::research::ResearchCapabilityBook;

pub const LIBRARY_TAXONOMY_RON: &str = "assets/configs/buildings/library_taxonomy.ron";

/// Who sees a role in build menus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryVisibility {
    /// Player build menus (the default for a role row).
    #[default]
    Player,
    /// Editor and test tools only: pilots, mock shapes, draft and copied rows.
    Dev,
    /// Never listed (rows kept for data, such as visual configs).
    Hidden,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibrarySubcategory {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibraryCategory {
    pub id: String,
    pub label: String,
    pub subcategories: Vec<LibrarySubcategory>,
}

#[derive(Resource, Debug, Clone, Default, Deserialize)]
pub struct LibraryTaxonomy {
    pub categories: Vec<LibraryCategory>,
}

impl LibraryTaxonomy {
    /// Parse the taxonomy file; `None` (logged by the caller) when missing or malformed.
    #[must_use]
    pub fn load(path: impl AsRef<Path>) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        ron::from_str(&text).ok()
    }

    #[must_use]
    pub fn has_subcategory(&self, id: &str) -> bool {
        self.categories
            .iter()
            .any(|c| c.subcategories.iter().any(|s| s.id == id))
    }

    #[must_use]
    pub fn subcategory_label(&self, id: &str) -> Option<&str> {
        self.categories
            .iter()
            .flat_map(|c| c.subcategories.iter())
            .find(|s| s.id == id)
            .map(|s| s.label.as_str())
    }
}

/// One building as every menu and the AI see it.
#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub id: String,
    pub subcategory: String,
    pub label: String,
    pub visibility: LibraryVisibility,
    /// Footprint, cost, power draw and workers, as armed on the build tool.
    pub preview: BuildingIntentPreview,
    pub power_generation: f32,
    pub transfer_capacity_mva: f32,
    pub power_kind: Option<String>,
    pub outputs: Vec<String>,
    pub units: Vec<(String, usize)>,
    /// Asset path, only when the file exists.
    pub thumbnail: Option<String>,
    pub style: Option<String>,
    pub supply_chain: Option<String>,
    pub description: String,
    pub required_research: Vec<String>,
    /// Why the player cannot build it yet.
    pub locked_reason: Option<String>,
}

impl LibraryEntry {
    /// Tool-select row for this building (intent only).
    #[must_use]
    pub fn menu_item(&self) -> MenuItem {
        MenuItem::building(archetype_for(&self.subcategory), self.preview.clone(), None)
    }
}

#[derive(Debug, Clone)]
pub struct LibrarySection {
    pub id: String,
    pub label: String,
    pub entries: Vec<LibraryEntry>,
}

#[derive(Debug, Clone)]
pub struct LibraryShelf {
    pub id: String,
    pub label: String,
    pub subcategories: Vec<LibrarySection>,
}

/// Published catalog (`player` and `dev` rows). Sole writer: [`publish_building_library`].
#[derive(Resource, Debug, Clone, Default)]
pub struct BuildingLibrary {
    /// Taxonomy order.
    pub categories: Vec<LibraryShelf>,
    /// Bumped on every publish.
    pub revision: u64,
}

impl BuildingLibrary {
    pub fn entries(&self) -> impl Iterator<Item = &LibraryEntry> {
        self.categories
            .iter()
            .flat_map(|c| c.subcategories.iter())
            .flat_map(|s| s.entries.iter())
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&LibraryEntry> {
        self.entries().find(|e| e.id == id)
    }
}

/// Shelf of `dev` rows that declare no subcategory.
const UNLISTED_DEV_SUBCATEGORY: &str = "dev.unlisted";

/// Placement archetype of a catalog row, from its declared subcategory.
fn archetype_for(sub: &str) -> BuildingArchetypeId {
    use BuildingArchetypeId as A;
    match (category_of(sub), sub) {
        (_, "utilities.dams") => A::Dam,
        (_, "utilities.water") => A::WaterPlant,
        ("utilities", _) => A::PowerPlant,
        ("residential" | "civic", _) => A::Housing,
        ("shops", _) => A::Retail,
        ("logistics", _) => A::Depot,
        _ => A::Factory,
    }
}

/// Catalog gates, else the linked plant definition's.
pub(crate) fn research_gates(def: &BuildingDefinition, plants: Option<&PlantDefinitionRegistry>) -> Vec<String> {
    if !def.required_research_ids.is_empty() {
        return def.required_research_ids.clone();
    }
    def.plant_definition_id
        .as_deref()
        .zip(plants)
        .and_then(|(id, plants)| plants.get(id))
        .map(|p| p.research.required_research_ids.clone())
        .unwrap_or_default()
}

/// Player (faction slot 0) lock. Without a research book nothing is gated.
fn locked_reason(needed: &[String], research: Option<&ResearchCapabilityBook>) -> Option<String> {
    let book = research?;
    let missing: Vec<&str> = needed
        .iter()
        .filter(|id| !book.unlocked(id))
        .map(|id| {
            book.catalog
                .iter()
                .find(|c| c.id == *id && !c.label.is_empty())
                .map_or(id.as_str(), |c| c.label.as_str())
        })
        .collect();
    (!missing.is_empty()).then(|| format!("Needs research: {}", missing.join(", ")))
}

fn entry_of(
    def: &BuildingDefinition,
    subcategory: String,
    registry: &BuildingDefinitionRegistry,
    plants: Option<&PlantDefinitionRegistry>,
    research: Option<&ResearchCapabilityBook>,
) -> LibraryEntry {
    let mut units: BTreeMap<String, usize> = BTreeMap::new();
    for unit in registry.equipment_instances(&def.id) {
        *units.entry(unit.piece_id.replace('_', " ")).or_default() += 1;
    }
    let file = format!("buildings/studio/{}/thumbnail.png", def.id);
    let thumbnail = default_buildings_dir()
        .parent()
        .and_then(Path::parent)
        .is_some_and(|assets| assets.join(&file).is_file())
        .then_some(file);
    let required_research = research_gates(def, plants);
    LibraryEntry {
        id: def.id.clone(),
        subcategory,
        label: def.display_name.clone(),
        visibility: def.library_visibility,
        preview: intent_from_definition(def),
        power_generation: def.power_generation,
        transfer_capacity_mva: def.transfer_capacity_mva,
        power_kind: def.power_kind.clone(),
        outputs: def.produces.clone(),
        units: units.into_iter().collect(),
        thumbnail,
        style: def.district_style.clone(),
        supply_chain: def.supply_chain.clone(),
        description: def.description.clone(),
        locked_reason: locked_reason(&required_research, research),
        required_research,
    }
}

/// Assemble the library: taxonomy order, entries by display name. `hidden` rows and `player` rows
/// without a subcategory are not listed.
#[must_use]
pub fn build_library(
    registry: &BuildingDefinitionRegistry,
    taxonomy: &LibraryTaxonomy,
    plants: Option<&PlantDefinitionRegistry>,
    research: Option<&ResearchCapabilityBook>,
) -> BuildingLibrary {
    let mut categories: Vec<LibraryShelf> = taxonomy
        .categories
        .iter()
        .map(|c| LibraryShelf {
            id: c.id.clone(),
            label: c.label.clone(),
            subcategories: c
                .subcategories
                .iter()
                .map(|s| LibrarySection { id: s.id.clone(), label: s.label.clone(), entries: Vec::new() })
                .collect(),
        })
        .collect();
    let mut defs: Vec<&BuildingDefinition> = registry.by_id.values().collect();
    defs.sort_by(|a, b| a.display_name.cmp(&b.display_name).then_with(|| a.id.cmp(&b.id)));
    for def in defs {
        let sub = match (def.library_visibility, def.library_subcategory.as_deref()) {
            (LibraryVisibility::Hidden, _) | (LibraryVisibility::Player, None) => continue,
            (_, Some(sub)) => sub,
            (LibraryVisibility::Dev, None) => UNLISTED_DEV_SUBCATEGORY,
        };
        let cat = category_of(sub);
        let at = categories.iter().position(|c| c.id == cat).unwrap_or_else(|| {
            categories.push(LibraryShelf { id: cat.to_string(), label: cat.to_string(), subcategories: Vec::new() });
            categories.len() - 1
        });
        let sections = &mut categories[at].subcategories;
        let slot = sections.iter().position(|s| s.id == sub).unwrap_or_else(|| {
            sections.push(LibrarySection { id: sub.to_string(), label: sub.to_string(), entries: Vec::new() });
            sections.len() - 1
        });
        sections[slot].entries.push(entry_of(def, sub.to_string(), registry, plants, research));
    }
    BuildingLibrary { categories, revision: 0 }
}

/// Sole writer of [`BuildingLibrary`]: republishes when the registry, taxonomy, plant definitions or
/// the player's unlocked research change.
pub fn publish_building_library(
    registry: Option<Res<BuildingDefinitionRegistry>>,
    taxonomy: Res<LibraryTaxonomy>,
    plants: Option<Res<PlantDefinitionRegistry>>,
    research: Option<Res<ResearchCapabilityBook>>,
    mut library: ResMut<BuildingLibrary>,
    mut unlocked: Local<Vec<String>>,
) {
    let Some(registry) = registry else { return };
    // Research progress touches the book every step; only the unlocked set matters here.
    let mut unlock_changed = false;
    if let Some(book) = research.as_ref().filter(|b| b.is_changed()) {
        let mut now: Vec<String> = book
            .faction(0)
            .map(|f| f.unlocked.iter().cloned().collect())
            .unwrap_or_default();
        now.sort_unstable();
        if *unlocked != now {
            *unlocked = now;
            unlock_changed = true;
        }
    }
    let plants_changed = plants.as_ref().is_some_and(|p| p.is_changed());
    if library.revision != 0
        && !registry.is_changed()
        && !taxonomy.is_changed()
        && !plants_changed
        && !unlock_changed
    {
        return;
    }
    let revision = library.revision + 1;
    *library = build_library(&registry, &taxonomy, plants.as_deref(), research.as_deref());
    library.revision = revision;
}

/// Category part of a `<category>.<sub>` subcategory id.
#[must_use]
pub fn category_of(subcategory: &str) -> &str {
    subcategory.split_once('.').map_or(subcategory, |(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taxonomy() -> LibraryTaxonomy {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY_TAXONOMY_RON);
        LibraryTaxonomy::load(path).expect("library_taxonomy.ron parses")
    }

    #[test]
    fn taxonomy_ids_are_prefixed_by_their_category() {
        let tax = taxonomy();
        assert!(!tax.categories.is_empty());
        for c in &tax.categories {
            for s in &c.subcategories {
                assert_eq!(category_of(&s.id), c.id, "{} not under {}", s.id, c.id);
            }
        }
    }

    #[test]
    fn library_republishes_only_on_change() {
        let mut app = App::new();
        app.insert_resource(taxonomy())
            .insert_resource(BuildingDefinitionRegistry::default())
            .insert_resource(ResearchCapabilityBook::default())
            .init_resource::<BuildingLibrary>()
            .add_systems(Update, publish_building_library);
        let revision = |app: &App| app.world().resource::<BuildingLibrary>().revision;
        app.update();
        app.update();
        assert_eq!(revision(&app), 1);
        app.world_mut().resource_mut::<ResearchCapabilityBook>().revision += 1;
        app.update();
        assert_eq!(revision(&app), 1, "progress without an unlock");
        app.world_mut().resource_mut::<ResearchCapabilityBook>().unlock_for(0, "x");
        app.update();
        assert_eq!(revision(&app), 2);
        app.world_mut().resource_mut::<BuildingDefinitionRegistry>().set_changed();
        app.update();
        assert_eq!(revision(&app), 3);
    }

    #[test]
    fn missing_research_locks_with_a_reason_until_unlocked() {
        let needed = vec!["manuf.cruise_line".to_string()];
        let mut book = ResearchCapabilityBook::default();
        let why = locked_reason(&needed, Some(&book)).expect("locked");
        assert!(why.contains("manuf.cruise_line"), "{why}");
        book.unlock_for(0, "manuf.cruise_line");
        assert!(locked_reason(&needed, Some(&book)).is_none());
    }

    #[test]
    fn visibility_parses_snake_case() {
        let v: LibraryVisibility = serde_json::from_str("\"dev\"").unwrap();
        assert_eq!(v, LibraryVisibility::Dev);
        assert_eq!(LibraryVisibility::default(), LibraryVisibility::Player);
    }
}
