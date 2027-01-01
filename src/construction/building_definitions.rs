//! Runtime building defs from `assets/configs/buildings/*.json` (Round 3-A).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::Deserialize;

use crate::entities::types::s_flagz::ConcreteType;
use crate::strategic::SiteArchetype;

use super::build_tool_authority::BuildingArchetypeId;
use super::library_taxonomy::{category_of, LibraryVisibility};
use super::building_catalog::{
    ApartmentForm, BuildingFamily, BuildingIntentPreview, FootprintMatrix,
};

const BUILDINGS_DIR: &str = "assets/configs/buildings";
const MOCK_SHAPES_RON: &str = "assets/configs/buildings/_mock_shapes.ron";

/// Resolve engine-owned asset paths from crate root (works in tests and `cargo run` from repo).
#[must_use]
fn repo_asset_path(rel: &str) -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .map(|root| root.join(rel))
        .unwrap_or_else(|| PathBuf::from(rel))
}

#[derive(Debug, Clone, Deserialize)]
struct MockShapesFile {
    shapes: Vec<MockShapeEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct MockShapeEntry {
    id: String,
    label: String,
    width: u32,
    depth: u32,
    cells: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
struct BuildingDefinitionFile {
    #[serde(default)]
    schema: Option<String>,
    /// Only a building visual config (atlas, facings, states) has this block; a role never does.
    #[serde(default)]
    render_contract: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    asset_name: String,
    #[serde(default)]
    segment: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    is_power: bool,
    #[serde(default)]
    is_productive: bool,
    #[serde(default = "default_one")]
    building_size_x: u32,
    #[serde(default = "default_one")]
    building_size_y: u32,
    #[serde(default)]
    building_height: u32,
    #[serde(default)]
    construction_cost: u32,
    #[serde(default)]
    construction_cost_per_tile_floor: Option<u32>,
    #[serde(default)]
    role_only: bool,
    #[serde(default)]
    equipment_recipe_id: Option<String>,
    #[serde(default)]
    power_generation: f32,
    #[serde(default)]
    power_consumption: f32,
    /// Backup generator built into the catalog building.
    #[serde(default)]
    backup_power: Option<crate::economy::backup_power::BackupRating>,
    #[serde(default)]
    produces_resources: Vec<String>,
    #[serde(default)]
    consumes_resources: Vec<String>,
    #[serde(default)]
    supply_chain: Option<String>,
    #[serde(default)]
    supply_chain_role: Option<String>,
    #[serde(default)]
    concrete_type: Option<String>,
    #[serde(default)]
    utility_role: Option<String>,
    #[serde(default)]
    plant_definition_id: Option<String>,
    #[serde(default)]
    transfer_capacity_mva: f32,
    /// MCP module catalog id — mesh resolved from `_module_index.ron` when set.
    #[serde(default)]
    procedural_module_id: Option<String>,
    /// Dam crest elevation (metres) — DF-4 hydraulic catalogs.
    #[serde(default)]
    crest_m: Option<f32>,
    #[serde(default)]
    dam_kind: Option<String>,
    /// Shared research capability ids (see `ResearchCapabilityBook`).
    #[serde(default)]
    required_research_ids: Vec<String>,
    /// APS-TAG-SIM: Studio use-tag floor shares written by promotion (absent = all zero).
    #[serde(default)]
    studio_tags: StudioTagShares,
    /// CAT-0: who sees this role in build menus (absent = `player`).
    #[serde(default)]
    library_visibility: LibraryVisibility,
    /// CAT-0 / LIB-0: menu placement, `<category>.<sub>` from `library_taxonomy.ron`.
    #[serde(default)]
    library_subcategory: Option<String>,
}

fn default_one() -> u32 {
    1
}

/// APS-TAG-SIM: share (0..1) of the building's floor area painted with each Studio use tag.
/// Catalog-level only: the simulation never reads the Studio package itself; these shares only
/// adjust the catalog inputs that power, labour, storage and construction already own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct StudioTagShares {
    #[serde(default)]
    pub utility: f32,
    #[serde(default)]
    pub workshop: f32,
    #[serde(default)]
    pub storage: f32,
    #[serde(default)]
    pub reinforced: f32,
}

impl StudioTagShares {
    /// Non-finite or negative shares become 0, shares above 1 clamp to 1. The flag is true when
    /// any value had to change (caller warns once per row).
    #[must_use]
    pub fn sanitized(self) -> (Self, bool) {
        let fix = |v: f32| -> (f32, bool) {
            if !v.is_finite() || v < 0.0 {
                (0.0, true)
            } else if v > 1.0 {
                (1.0, true)
            } else {
                (v, false)
            }
        };
        let (utility, a) = fix(self.utility);
        let (workshop, b) = fix(self.workshop);
        let (storage, c) = fix(self.storage);
        let (reinforced, d) = fix(self.reinforced);
        (Self { utility, workshop, storage, reinforced }, a || b || c || d)
    }
}

/// Utility room tag: plant rooms add demand on top of the catalog draw (power owner reads it).
#[must_use]
pub fn studio_power_consumption(base: f32, utility_share: f32) -> f32 {
    base * (1.0 + utility_share)
}

/// Workshop tag: productive plants staff 4 workers plus up to 8 more for a full workshop floor.
#[must_use]
pub fn studio_workers_required(is_productive: bool, workshop_share: f32) -> u32 {
    if is_productive {
        4 + (8.0 * workshop_share).round().max(0.0) as u32
    } else {
        0
    }
}

/// Storage tag: output buffer per produced tag, up to 3x [`OUTPUT_BUFFER_CAP`] for a full
/// storage floor (economy flow reads it into the node).
///
/// [`OUTPUT_BUFFER_CAP`]: crate::economy::resource_flow::OUTPUT_BUFFER_CAP
#[must_use]
pub fn studio_output_buffer_cap(storage_share: f32) -> f32 {
    crate::economy::resource_flow::OUTPUT_BUFFER_CAP * (1.0 + 2.0 * storage_share)
}

#[derive(Debug, Clone)]
pub struct BuildingDefinition {
    pub id: String,
    /// Process identity shared by all Studio variants of this building.
    pub base_catalog_id: String,
    pub display_name: String,
    pub footprint: FootprintMatrix,
    /// Authored Studio variant height in metres.
    pub studio_height_m: Option<f32>,
    pub construction_cost: u32,
    pub construction_materials: Option<super::studio_estimate::StudioMaterials>,
    /// None preserves unrated recipes. A missing required stage has zero capacity.
    pub installed_capacity_per_tick: Option<f32>,
    pub construction_time_ticks: u32,
    pub power_consumption: f32,
    /// Backup generator built into the catalog building (placed kit units come on top).
    pub backup_power: Option<crate::economy::backup_power::BackupRating>,
    pub power_generation: f32,
    pub workers_required: u32,
    pub site_archetype: SiteArchetype,
    pub family: BuildingFamily,
    pub produces: Vec<String>,
    pub consumes: Vec<String>,
    /// e.g. `concrete_portland`, `aluminum_primary` — see `assets/configs/industrial_supply_chains.json`.
    pub supply_chain: Option<String>,
    pub supply_chain_role: Option<super::supply_chain_role::IndustrialSupplyChainRole>,
    pub concrete_type: Option<ConcreteType>,
    pub utility_role: Option<super::utility_infrastructure_role::UtilityInfrastructureRole>,
    pub plant_definition_id: Option<String>,
    pub transfer_capacity_mva: f32,
    pub is_productive: bool,
    /// Catalog module id (`wall_concrete_2u`, …) from MCP promote/register.
    pub procedural_module_id: Option<String>,
    /// Repo-relative GLB from module index (set at registry load).
    pub procedural_glb_path: Option<String>,
    /// Bevy asset path (no `assets/` prefix) for `AssetServer::load`.
    pub procedural_glb_asset: Option<String>,
    /// Grammar pilot — PG-2 archetype id from catalog (`grammar_archetype_id` field).
    pub grammar_archetype_id: Option<String>,
    pub arch_dna_preset: Option<String>,
    pub site_json_path: Option<String>,
    pub pilot_hover_hint: Option<String>,
    pub district_style: Option<String>,
    /// Dam crest elevation (metres). `None` for non-dam buildings.
    pub crest_m: Option<f32>,
    /// Optional dam kind token from JSON (`embankment` / `gravity` / `weir` / …).
    pub dam_kind: Option<String>,
    /// Catalog description (player-facing tooltip text); empty when the file has none.
    pub description: String,
    /// Raw `utility_role` token (`nuclear`, `gas`, `solar`, `hydro`, `dam`, `substation`, …):
    /// the kind of power building, kept for menus (the runtime role above folds plants together).
    pub power_kind: Option<String>,
    /// Capability ids that must be unlocked before industrial activation.
    pub required_research_ids: Vec<String>,
    /// Output buffer per produced tag (t, or m3 for liquids); Storage tag raises it above
    /// [`crate::economy::resource_flow::OUTPUT_BUFFER_CAP`]. Read into `ResourceFlowNode`.
    pub output_buffer_cap: f32,
    /// Reinforced tag floor share (0..1); blast carve keeps a per-strike column floor from it.
    pub reinforced_share: f32,
    /// Utility room floor share (0..1). Already folded into `power_consumption`; flow throughput
    /// divides it back out so extra plant rooms raise demand, not output.
    pub utility_share: f32,
    /// CAT-0: who sees this role in build menus.
    pub library_visibility: LibraryVisibility,
    /// CAT-0 / LIB-0: declared menu placement (`<category>.<sub>`); menus never infer it.
    pub library_subcategory: Option<String>,
}

impl BuildingDefinition {
    /// Listed in player build menus.
    #[must_use]
    pub fn is_player_visible(&self) -> bool {
        self.library_visibility == LibraryVisibility::Player
    }

    /// Category part of the declared subcategory (`logistics` for `logistics.warehouses`).
    #[must_use]
    pub fn library_category(&self) -> Option<&str> {
        self.library_subcategory.as_deref().map(category_of)
    }
}

/// One published or historical Studio revision and the profile it pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantRevision {
    pub revision: u32,
    pub profile: u32,
    pub status: String,
    pub reason: Option<String>,
    pub fix_revision: Option<u32>,
}

/// Live placement pin for a Studio variant or a role row that grew revisions.
#[derive(Clone, Debug, Default)]
pub struct VariantPin {
    pub live_profile_id: String,
    pub live_revision: u32,
    pub revisions: Vec<VariantRevision>,
    /// Successor variant id (`<role>.<variant>`) when this variant was retired by a replacement
    /// publish (`library.json` `replaced_by`). A placed site on this variant offers a refit to the
    /// successor; it is never auto-applied.
    pub replaced_by: Option<String>,
}

#[derive(Resource, Debug, Default)]
pub struct BuildingDefinitionRegistry {
    /// Process templates are available to the Studio compiler, never directly placeable.
    role_templates: HashMap<String, BuildingDefinitionFile>,
    equipment_specs: super::studio_entrance::EquipmentSpecBook,
    equipment_by_design: HashMap<String, Vec<super::studio_equipment_state::StudioEquipmentInstance>>,
    expansion_by_design: HashMap<String, Vec<super::site_addition::ExpansionRect>>,
    pub by_id: HashMap<String, BuildingDefinition>,
    /// Pinned `-p<k>` definitions. Kept out of `by_id` so menus and package scans stay on bare ids.
    pub profile_defs: HashMap<String, BuildingDefinition>,
    pub variant_pins: HashMap<String, VariantPin>,
    /// `INDUSTRIAL-GOV-01` — productive industry rows missing `supply_chain_role` / `utility_role`.
    pub governance_violations: Vec<String>,
}

impl BuildingDefinitionRegistry {
    /// A pinned profile uses its package's immutable instance identities.
    /// Studio test plot only: the draft under test defines this row's units for the session, so
    /// health, refinery stages, blasts and repairs all read the draft's equipment.
    pub fn set_draft_equipment(
        &mut self,
        id: &str,
        instances: Vec<super::studio_equipment_state::StudioEquipmentInstance>,
    ) {
        self.equipment_by_design.insert(studio_package_id(id).to_owned(), instances);
    }

    pub fn equipment_instances(&self, id: &str) -> &[super::studio_equipment_state::StudioEquipmentInstance] {
        self.equipment_by_design.get(studio_package_id(id)).map(Vec::as_slice).unwrap_or_default()
    }

    /// Kit specs loaded with the catalog. Placement and install bills read this book.
    #[must_use]
    pub fn equipment_specs(&self) -> &super::studio_entrance::EquipmentSpecBook {
        &self.equipment_specs
    }

    /// Published expansion rectangles for a design. Empty means no additions.
    #[must_use]
    pub fn expansion_mask(&self, id: &str) -> &[super::site_addition::ExpansionRect] {
        self.expansion_by_design.get(studio_package_id(id)).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Studio draft or package load publishes the mask for this session.
    pub fn set_expansion_mask(&mut self, id: &str, mask: Vec<super::site_addition::ExpansionRect>) {
        self.expansion_by_design.insert(studio_package_id(id).to_owned(), mask);
    }

    /// Backup generators of a design: the one built into its catalog row, then its placed units.
    #[must_use]
    pub fn backup_units(&self, specs: &super::studio_entrance::EquipmentSpecBook, id: &str) -> Vec<crate::economy::backup_power::BackupUnit> {
        use crate::economy::backup_power::BackupUnit;
        let built_in = self.get(id).and_then(|def| def.backup_power)
            .map(|rating| BackupUnit { instance_id: None, rating });
        let placed = self.equipment_instances(id).iter().filter_map(|row| {
            let rating = specs.backup(&row.piece_id)?;
            Some(BackupUnit { instance_id: Some(row.instance_id.clone()), rating })
        });
        built_in.into_iter().chain(placed).collect()
    }

    pub fn get(&self, id: &str) -> Option<&BuildingDefinition> {
        self.by_id
            .get(id)
            .or_else(|| self.profile_defs.get(id))
            .or_else(|| {
                self.variant_pins.get(id).and_then(|pin| {
                    self.profile_defs
                        .get(&pin.live_profile_id)
                        .or_else(|| self.by_id.get(id))
                })
            })
    }

    /// Bare or profile id → `(profile catalog id, package revision)` for a new placement or save load.
    #[must_use]
    pub fn resolve_placement(&self, id: &str, saved_revision: u32) -> (String, u32) {
        if let Some((bare, _)) = split_profile_id(id) {
            let revision =             if saved_revision == 0 {
                self.variant_pins
                    .get(bare)
                    .and_then(|pin| {
                        pin.revisions
                            .iter()
                            .filter(|row| profile_id(bare, row.profile) == id)
                            .filter(|row| row.status == "published")
                            .max_by_key(|row| row.revision)
                            .or_else(|| {
                                pin.revisions
                                    .iter()
                                    .filter(|row| profile_id(bare, row.profile) == id)
                                    .max_by_key(|row| row.revision)
                            })
                            .map(|row| row.revision)
                    })
                    .unwrap_or(1)
            } else {
                saved_revision
            };
            return (id.to_owned(), revision.max(1));
        }
        if let Some(pin) = self.variant_pins.get(id) {
            let revision = if saved_revision == 0 {
                pin.live_revision
            } else {
                saved_revision
            };
            if let Some(row) = pin.revisions.iter().find(|row| row.revision == revision) {
                return (profile_id(id, row.profile), revision);
            }
            return (pin.live_profile_id.clone(), pin.live_revision.max(1));
        }
        (id.to_owned(), saved_revision.max(1))
    }

    /// Recalled revision → `(fix profile id, fix revision, reason)`.
    #[must_use]
    pub fn recall_fix(&self, id: &str, revision: u32) -> Option<(String, u32, String)> {
        let bare = split_profile_id(id).map(|(bare, _)| bare).unwrap_or(id);
        let pin = self.variant_pins.get(bare)?;
        let row = pin.revisions.iter().find(|row| row.revision == revision)?;
        if row.status != "recalled" {
            return None;
        }
        let fix = row.fix_revision?;
        let fix_row = pin.revisions.iter().find(|item| item.revision == fix)?;
        Some((
            profile_id(bare, fix_row.profile),
            fix,
            row.reason.clone().unwrap_or_else(|| "recalled".into()),
        ))
    }

    /// Process identity for an exact definition lookup, preserving legacy callers' unknown IDs.
    pub fn process_catalog_id<'a>(&'a self, id: &'a str) -> &'a str {
        self.get(id).map_or(id, |def| def.base_catalog_id.as_str())
    }

    pub fn intent_preview(&self, id: &str) -> Option<BuildingIntentPreview> {
        self.get(id).map(intent_from_definition)
    }

    /// Player-visible roles whose declared subcategory is in `category`, sorted by display name.
    #[must_use]
    pub fn player_defs_in_category(&self, category: &str) -> Vec<&BuildingDefinition> {
        let mut defs: Vec<_> = self
            .by_id
            .values()
            .filter(|d| d.is_player_visible() && d.library_category() == Some(category))
            .collect();
        defs.sort_by(|a, b| a.display_name.cmp(&b.display_name).then_with(|| a.id.cmp(&b.id)));
        defs
    }

    pub fn ids_by_family(&self, family: BuildingFamily) -> Vec<&str> {
        self.by_id
            .values()
            .filter(|d| d.family == family)
            .map(|d| d.id.as_str())
            .collect()
    }
}

#[must_use]
pub fn intent_from_definition(def: &BuildingDefinition) -> BuildingIntentPreview {
    BuildingIntentPreview {
        label: def.display_name.clone(),
        family: def.family,
        footprint: def.footprint.clone(),
        construction_cost: def.construction_cost,
        construction_materials: def.construction_materials,
        construction_time_ticks: def.construction_time_ticks,
        power_consumption: def.power_consumption,
        workers_required: def.workers_required,
        unit_kinds: Vec::new(),
        apartment_form: None,
        catalog_id: Some(def.id.clone()),
        arch_dna_preset_id: def.arch_dna_preset.clone(),
    }
}

#[must_use]
pub fn intent_from_archetype(
    archetype: BuildingArchetypeId,
    registry: &BuildingDefinitionRegistry,
) -> BuildingIntentPreview {
    let family = match archetype {
        BuildingArchetypeId::Housing => BuildingFamily::Residential,
        BuildingArchetypeId::Office | BuildingArchetypeId::Retail => BuildingFamily::Retail,
        BuildingArchetypeId::Factory | BuildingArchetypeId::Depot => BuildingFamily::Industry,
        BuildingArchetypeId::PowerPlant | BuildingArchetypeId::WaterPlant => BuildingFamily::Power,
        BuildingArchetypeId::Dam => BuildingFamily::Civic,
    };
    // CAT-2: a generic pick resolves to a player-visible row, in a stable order (the map is
    // unordered); dev rows (pilots, mocks, drafts) are a last resort.
    let mut ids = registry.ids_by_family(family);
    ids.sort_unstable();
    let visible = |id: &&str| registry.get(id).is_some_and(BuildingDefinition::is_player_visible);
    if let Some(id) = ids
        .iter()
        .copied()
        .find(|id| !id.starts_with("builtin:") && visible(id))
        .or_else(|| ids.iter().copied().find(|id| !id.starts_with("builtin:")))
        .or_else(|| ids.first().copied())
    {
        if let Some(p) = registry.intent_preview(id) {
            return p;
        }
    }
    let label = format!("{archetype:?}");
    BuildingIntentPreview {
        label: label.clone(),
        family,
        footprint: FootprintMatrix::from_size(
            archetype.footprint().width,
            archetype.footprint().depth,
            true,
        ),
        construction_cost: 500,
        construction_materials: None,
        construction_time_ticks: 20,
        power_consumption: 10.0,
        workers_required: 2,
        unit_kinds: Vec::new(),
        apartment_form: None,
        catalog_id: None,
        arch_dna_preset_id: None,
    }
}

#[must_use]
pub fn intent_from_apartment_form(
    form: ApartmentForm,
    registry: &BuildingDefinitionRegistry,
) -> BuildingIntentPreview {
    let id = match form {
        ApartmentForm::Duplex => "builtin:duplex",
        ApartmentForm::Quadplex => "builtin:quadplex",
        ApartmentForm::HighRise => "builtin:highrise",
        ApartmentForm::ThreeStoryBlock => "builtin:3story",
        ApartmentForm::FiveStoryBlock => "builtin:5story",
    };
    if let Some(p) = registry.intent_preview(id) {
        return p;
    }
    let mut p = super::building_catalog::default_preview_for_apartment(form);
    p.catalog_id = Some(id.into());
    p
}

/// `INDUSTRIAL-GOV-01` — productive industry must declare chain or utility role.
#[must_use]
pub fn check_industrial_governance(def: &BuildingDefinition) -> Option<String> {
    if !def.is_productive || def.family != BuildingFamily::Industry {
        return None;
    }
    if def.supply_chain_role.is_some() || def.utility_role.is_some() {
        return None;
    }
    if def.site_archetype == SiteArchetype::PowerPlant {
        return None;
    }
    Some(format!(
        "{}: productive industry missing supply_chain_role or utility_role",
        def.id
    ))
}

fn infer_archetype(raw: &BuildingDefinitionFile, name_lower: &str) -> SiteArchetype {
    if name_lower.contains("dam")
        || name_lower.contains("embankment")
        || name_lower.contains("weir")
        || raw.dam_kind.is_some()
        || raw.utility_role.as_deref() == Some("dam")
    {
        return SiteArchetype::Dam;
    }
    if raw
        .utility_role
        .as_deref()
        .and_then(super::utility_infrastructure_role::UtilityInfrastructureRole::from_json)
        .is_some()
        || raw.is_power
        || raw.power_generation > 0.0
    {
        return SiteArchetype::PowerPlant;
    }
    if raw.is_productive || !raw.produces_resources.is_empty() {
        return SiteArchetype::Factory;
    }
    let water_utility = name_lower.contains("water plant")
        || name_lower.contains("waterworks")
        || (name_lower.contains("water") && raw.produces_resources.is_empty());
    if water_utility
        && raw
            .consumes_resources
            .iter()
            .any(|c| c.eq_ignore_ascii_case("water"))
        && raw.power_consumption > 20.0
    {
        return SiteArchetype::WaterPlant;
    }
    let housing = if raw.role_only {
        raw.segment.eq_ignore_ascii_case("civilian")
    } else {
        raw.building_size_x <= 2 && raw.building_size_y <= 2 && !raw.segment.eq_ignore_ascii_case("industrial")
    };
    if housing && raw.produces_resources.is_empty() {
        return SiteArchetype::CivilHousing;
    }
    SiteArchetype::Factory
}

fn infer_family(archetype: SiteArchetype, raw: &BuildingDefinitionFile) -> BuildingFamily {
    match archetype {
        SiteArchetype::CivilHousing => BuildingFamily::Residential,
        SiteArchetype::WaterPlant | SiteArchetype::PowerPlant => BuildingFamily::Power,
        // Dam is hydraulic works, not generation — keep out of Power family (§0 / DF-4).
        SiteArchetype::Dam => BuildingFamily::Civic,
        SiteArchetype::RailDepot => BuildingFamily::Rail,
        SiteArchetype::Factory => {
            if raw.segment.eq_ignore_ascii_case("civilian") && raw.produces_resources.is_empty() {
                BuildingFamily::Retail
            } else {
                BuildingFamily::Industry
            }
        }
        _ => BuildingFamily::Civic,
    }
}

fn parse_concrete_type(s: &str) -> Option<ConcreteType> {
    match s {
        "Limecrete" => Some(ConcreteType::Limecrete),
        "Portland" => Some(ConcreteType::Portland),
        "Geopolymer" => Some(ConcreteType::Geopolymer),
        "Gypsum" => Some(ConcreteType::Gypsum),
        _ => None,
    }
}

fn file_to_definition(id: String, raw: BuildingDefinitionFile) -> BuildingDefinition {
    let display_name = if !raw.asset_name.is_empty() {
        raw.asset_name.clone()
    } else if !raw.description.is_empty() {
        raw.description.clone()
    } else {
        id.clone()
    };
    let name_lower = display_name.to_lowercase();
    let site_archetype = infer_archetype(&raw, &name_lower);
    let family = infer_family(site_archetype, &raw);
    let w = raw.building_size_x.max(1);
    let d = raw.building_size_y.max(1);
    let (tags, tags_invalid) = raw.studio_tags.sanitized();
    if tags_invalid {
        warn!(
            "building {id}: studio_tags {:?} out of range (non-finite / negative -> 0, >1 -> 1)",
            raw.studio_tags
        );
    }
    BuildingDefinition {
        base_catalog_id: id.clone(),
        id: id.clone(),
        display_name,
        footprint: FootprintMatrix::from_size(w, d, true),
        studio_height_m: None,
        construction_cost: raw.construction_cost.max(1),
        // What costs nothing, such as graded ground, needs no material either.
        construction_materials: (raw.construction_cost == 0).then(Default::default),
        installed_capacity_per_tick: None,
        construction_time_ticks: (raw.construction_cost / 10).max(30)
            + raw.building_height.saturating_mul(2),
        power_consumption: studio_power_consumption(raw.power_consumption, tags.utility),
        backup_power: raw.backup_power,
        power_generation: raw.power_generation,
        workers_required: studio_workers_required(raw.is_productive, tags.workshop),
        site_archetype,
        family,
        produces: raw.produces_resources,
        consumes: raw.consumes_resources,
        supply_chain: raw.supply_chain,
        supply_chain_role: raw
            .supply_chain_role
            .as_deref()
            .and_then(super::supply_chain_role::IndustrialSupplyChainRole::from_json_role),
        concrete_type: matches!(
            super::supply_chain_role::IndustrialSupplyChainRole::resolve(
                &id,
                raw.supply_chain_role.as_deref().and_then(
                    super::supply_chain_role::IndustrialSupplyChainRole::from_json_role,
                ),
            ),
            Some(super::supply_chain_role::IndustrialSupplyChainRole::ConcreteMixer
                | super::supply_chain_role::IndustrialSupplyChainRole::IntegratedPlant)
        ).then(|| raw.concrete_type.as_deref().and_then(parse_concrete_type)).flatten(),
        utility_role: raw
            .utility_role
            .as_deref()
            .and_then(super::utility_infrastructure_role::UtilityInfrastructureRole::from_json)
            .or_else(|| {
                super::utility_infrastructure_role::UtilityInfrastructureRole::from_catalog_id(
                    id.as_str(),
                )
            }),
        plant_definition_id: raw.plant_definition_id.clone(),
        transfer_capacity_mva: raw.transfer_capacity_mva,
        is_productive: raw.is_productive,
        procedural_module_id: raw.procedural_module_id.clone(),
        procedural_glb_path: None,
        procedural_glb_asset: None,
        grammar_archetype_id: None,
        arch_dna_preset: None,
        site_json_path: None,
        pilot_hover_hint: None,
        district_style: None,
        crest_m: raw.crest_m.filter(|c| *c > 0.0),
        dam_kind: raw.dam_kind.clone(),
        description: raw.description.clone(),
        power_kind: raw.utility_role.clone(),
        required_research_ids: raw.required_research_ids.clone(),
        output_buffer_cap: studio_output_buffer_cap(tags.storage),
        reinforced_share: tags.reinforced,
        utility_share: tags.utility,
        library_visibility: raw.library_visibility,
        library_subcategory: raw.library_subcategory.clone(),
    }
}

fn register_mock_shapes_from_ron(registry: &mut BuildingDefinitionRegistry) {
    let path = repo_asset_path(MOCK_SHAPES_RON);
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(file) = ron::from_str::<MockShapesFile>(&text) else {
        warn!("mock shapes RON parse failed: {}", path.display());
        return;
    };
    for shape in file.shapes {
        let expected = (shape.width as usize) * (shape.depth as usize);
        if shape.cells.len() != expected {
            warn!(
                "mock shape {} cell count {} != {}×{}",
                shape.id,
                shape.cells.len(),
                shape.width,
                shape.depth
            );
            continue;
        }
        let footprint = FootprintMatrix {
            width: shape.width,
            depth: shape.depth,
            cells: shape.cells,
        };
        let id = format!("mock:{}", shape.id);
        let def = BuildingDefinition {
            base_catalog_id: id.clone(),
            id: id.clone(),
            display_name: shape.label,
            footprint,
            studio_height_m: None,
            construction_cost: 1,
            construction_materials: None,
            installed_capacity_per_tick: None,
            construction_time_ticks: 1,
            power_consumption: 0.0,
            backup_power: None,
            power_generation: 0.0,
            workers_required: 0,
            site_archetype: SiteArchetype::Factory,
            family: BuildingFamily::Industry,
            produces: Vec::new(),
            consumes: Vec::new(),
            supply_chain: None,
            supply_chain_role: None,
            concrete_type: None,
            utility_role: None,
            plant_definition_id: None,
            transfer_capacity_mva: 0.0,
            is_productive: false,
            procedural_module_id: None,
            procedural_glb_path: None,
            procedural_glb_asset: None,
            grammar_archetype_id: None,
            arch_dna_preset: None,
            site_json_path: None,
            pilot_hover_hint: None,
            district_style: None,
            crest_m: None,
            dam_kind: None,
            description: String::new(),
            power_kind: None,
            required_research_ids: Vec::new(),
            output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
            reinforced_share: 0.0,
            utility_share: 0.0,
            library_visibility: LibraryVisibility::Dev,
            library_subcategory: Some("shapes.test".into()),
        };
        registry.by_id.insert(id, def);
    }
}

fn register_pilot_catalog_from_ron(registry: &mut BuildingDefinitionRegistry) {
    use super::pilot_catalog::{pilot_building_registration, PilotCatalog};

    let catalog = PilotCatalog::shared();
    for pilot in &catalog.pilots {
        let (display_name, cost, time, power, workers, site_archetype, family, is_productive) =
            pilot_building_registration(pilot);
        let def = BuildingDefinition {
            base_catalog_id: pilot.catalog_id.clone(),
            id: pilot.catalog_id.clone(),
            studio_height_m: None,
            display_name,
            footprint: pilot.footprint.clone(),
            construction_cost: cost,
            construction_materials: None,
            installed_capacity_per_tick: None,
            construction_time_ticks: time,
            power_consumption: power,
            backup_power: None,
            power_generation: 0.0,
            workers_required: workers,
            site_archetype,
            family,
            produces: Vec::new(),
            consumes: if is_productive {
                vec!["Electricity".into()]
            } else {
                Vec::new()
            },
            supply_chain: None,
            supply_chain_role: None,
            concrete_type: None,
            utility_role: None,
            plant_definition_id: None,
            transfer_capacity_mva: 0.0,
            is_productive,
            procedural_module_id: None,
            procedural_glb_path: None,
            procedural_glb_asset: None,
            grammar_archetype_id: pilot.grammar_archetype_id.clone(),
            arch_dna_preset: pilot.arch_dna_preset.clone(),
            site_json_path: pilot.site_json_path.clone(),
            pilot_hover_hint: pilot.hover_hint.clone(),
            district_style: pilot.district_style.clone(),
            crest_m: None,
            dam_kind: None,
            description: String::new(),
            power_kind: None,
            required_research_ids: Vec::new(),
            output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
            reinforced_share: 0.0,
            utility_share: 0.0,
            library_visibility: LibraryVisibility::Dev,
            library_subcategory: None,
        };
        registry.by_id.insert(def.id.clone(), def);
    }
}

fn register_builtin_apartments(registry: &mut BuildingDefinitionRegistry) {
    for (id, form) in [
        ("builtin:duplex", ApartmentForm::Duplex),
        ("builtin:quadplex", ApartmentForm::Quadplex),
        ("builtin:highrise", ApartmentForm::HighRise),
        ("builtin:3story", ApartmentForm::ThreeStoryBlock),
        ("builtin:5story", ApartmentForm::FiveStoryBlock),
    ] {
        let mut preview = super::building_catalog::default_preview_for_apartment(form);
        preview.catalog_id = Some(id.into());
        let def = BuildingDefinition {
            base_catalog_id: id.into(),
            id: id.into(),
            studio_height_m: None,
            display_name: preview.label.clone(),
            footprint: preview.footprint.clone(),
            construction_cost: preview.construction_cost,
            construction_materials: None,
            installed_capacity_per_tick: None,
            construction_time_ticks: preview.construction_time_ticks,
            power_consumption: preview.power_consumption,
            backup_power: None,
            power_generation: 0.0,
            workers_required: preview.workers_required,
            site_archetype: SiteArchetype::CivilHousing,
            family: BuildingFamily::Residential,
            produces: Vec::new(),
            consumes: Vec::new(),
            supply_chain: None,
            supply_chain_role: None,
            concrete_type: None,
            utility_role: None,
            plant_definition_id: None,
            transfer_capacity_mva: 0.0,
            is_productive: false,
            procedural_module_id: None,
            procedural_glb_path: None,
            procedural_glb_asset: None,
            grammar_archetype_id: None,
            arch_dna_preset: None,
            site_json_path: None,
            pilot_hover_hint: None,
            district_style: None,
            crest_m: None,
            dam_kind: None,
            description: String::new(),
            power_kind: None,
            required_research_ids: Vec::new(),
            output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
            reinforced_share: 0.0,
            utility_share: 0.0,
            library_visibility: LibraryVisibility::Player,
            library_subcategory: Some("residential.flats".into()),
        };
        registry.by_id.insert(def.id.clone(), def);
    }
}

impl BuildingDefinitionRegistry {
    /// Resolve Bevy asset path: building row `procedural_module_id` or direct module catalog id.
    #[must_use]
    pub fn procedural_glb_asset<'a>(
        &'a self,
        modules: &'a super::procedural::ProceduralModuleRegistry,
        catalog_or_module_id: &str,
    ) -> Option<&'a str> {
        if let Some(def) = self.get(catalog_or_module_id) {
            if let Some(asset) = def.procedural_glb_asset.as_deref() {
                return Some(asset);
            }
            if let Some(module_id) = def.procedural_module_id.as_deref() {
                if let Some(asset) = modules.stylepack_glb_asset(module_id) {
                    return Some(asset);
                }
            }
        }
        modules.stylepack_glb_asset(catalog_or_module_id)
    }
}

#[derive(Deserialize)]
struct StudioVariantFile {
    variant_id: String,
    base_catalog_id: String,
    display_name: String,
    footprint: StudioVariantFootprint,
    height_m: f32,
    category: Option<String>,
    subcategory: Option<String>,
    thumbnail: Option<String>,
}

#[derive(Deserialize)]
struct StudioVariantFootprint {
    w: u32,
    d: u32,
    cells: Vec<u8>,
}

#[derive(Deserialize)]
struct StudioVariantBayDimensions {
    width: u32,
    depth: u32,
    cells: Option<Vec<StudioFloorColumn>>,
}

#[derive(Deserialize)]
struct StudioFloorColumn {
    x: u32,
    y: u32,
    floors: u32,
}

impl StudioVariantBayDimensions {
    fn floor_bays(&self, mask: &[u8]) -> Result<Option<u64>, String> {
        let Some(columns) = &self.cells else { return Ok(None) };
        let mut seen = std::collections::HashSet::new();
        let mut total = 0_u64;
        for c in columns {
            if c.x >= self.width || c.y >= self.depth || c.floors == 0
                || !seen.insert((c.x, c.y))
                || mask.get(((c.y / 4) * (self.width / 4) + c.x / 4) as usize) != Some(&1)
            {
                return Err(format!("invalid or duplicate floor column at ({},{})", c.x, c.y));
            }
            total += u64::from(c.floors);
        }
        if total == 0 {
            return Err("empty Studio floor plan".into());
        }
        Ok(Some(total))
    }
}

/// `<definition_id>-p<k>` profile id used by pinned placements.
#[must_use]
pub fn profile_id(definition_id: &str, profile: u32) -> String {
    format!("{definition_id}-p{profile}")
}

/// Split a profile id into the bare definition id and profile number.
#[must_use]
pub fn split_profile_id(id: &str) -> Option<(&str, u32)> {
    let (bare, suffix) = id.rsplit_once("-p")?;
    if bare.is_empty() || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok().map(|profile| (bare, profile))
}

/// Folder key for Studio packages and frontage: profile ids resolve to the bare definition.
#[must_use]
pub fn studio_package_id(id: &str) -> &str {
    split_profile_id(id).map(|(bare, _)| bare).unwrap_or(id)
}

/// Parse the base component of a persistent Studio variant ID.
#[must_use]
pub fn studio_variant_base_id(id: &str) -> Option<&str> {
    let (base, suffix) = id.split_once('.')?;
    let valid = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphanumeric())
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    (valid(base) && valid(suffix)).then_some(base)
}

/// ART-PLACE: validate a Studio variant mask against its package bays. Never stretches or crops;
/// the error names the offending tile or bay coordinates. The fixed 6-tile-per-axis cap is gone
/// (ART-TILE-LIMIT); the four-bays-per-tile invariant and the mask-vs-cells length check remain.
fn studio_variant_mask_error(w: u32, d: u32, cells: &[u8], bays: (u32, u32)) -> Option<String> {
    // The size comes from a package file. An empty side leaves nothing to divide by below, and a
    // huge one overflows the tile and bay counts.
    let countable = w.checked_mul(4).is_some() && d.checked_mul(4).is_some() && w.checked_mul(d).is_some();
    if w == 0 || d == 0 || !countable {
        return Some(format!("footprint {w}x{d} tiles is not a usable size"));
    }
    if (w * 4, d * 4) != bays {
        let (bw, bd) = bays;
        let mut edges = Vec::new();
        if bw != w * 4 {
            edges.push(format!("bay column x={} (tile x={})", bw.min(w * 4), bw.min(w * 4) / 4));
        }
        if bd != d * 4 {
            edges.push(format!("bay row z={} (tile z={})", bd.min(d * 4), bd.min(d * 4) / 4));
        }
        return Some(format!(
            "footprint {w}x{d} tiles needs {}x{} bays, package has {bw}x{bd}; first mismatch at {}",
            w * 4,
            d * 4,
            edges.join(", ")
        ));
    }
    let expected = (w * d) as usize;
    if cells.len() != expected {
        let i = cells.len().min(expected);
        return Some(format!(
            "footprint {w}x{d} needs {expected} cells, mask has {}; first mismatch at tile ({},{})",
            cells.len(),
            i as u32 % w,
            i as u32 / w
        ));
    }
    let bad: Vec<String> = cells
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 1)
        .map(|(i, c)| format!("({},{})={c}", i as u32 % w, i as u32 / w))
        .collect();
    if !bad.is_empty() {
        return Some(format!("mask cells must be 0 or 1: {}", bad.join(" ")));
    }
    if !cells.contains(&1) {
        return Some(format!("footprint {w}x{d} has no occupied tile"));
    }
    None
}

fn read_studio_variant(
    registry: &mut BuildingDefinitionRegistry,
    package: &Path,
) -> Result<(BuildingDefinition, Vec<super::studio_equipment_state::StudioEquipmentInstance>), String> {
    let read = |name| fs::read(package.join(name)).map_err(|err| format!("{name}: {err}"));
    let raw: StudioVariantFile =
        serde_json::from_slice(&read("library.json")?).map_err(|err| err.to_string())?;
    if package.file_name().and_then(|name| name.to_str()) != Some(raw.variant_id.as_str())
        || studio_variant_base_id(&raw.variant_id) != Some(raw.base_catalog_id.as_str())
        || registry.get(&raw.variant_id).is_some()
    {
        return Err("invalid or duplicate variant ID".into());
    }
    let role = registry.role_templates.get(&raw.base_catalog_id);
    let legacy = registry.get(&raw.base_catalog_id);
    if role.is_none() && legacy.is_none() {
        return Err("unknown base catalog ID".into());
    }
    let StudioVariantFootprint { w, d, cells } = raw.footprint;
    let layout: serde_json::Value = match read("building_bays.json") {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| err.to_string())?,
        Err(reason) => {
            let mut rows = load_revision_rows(package);
            rows.sort_unstable_by_key(|(row, _)| std::cmp::Reverse(row.revision));
            let layouts: Vec<_> = rows.iter().filter(|(row, _)| row.status == "published")
                .filter_map(|(row, _)| revision_layout(package, row.revision))
                .collect();
            // A design without connectors has no pins; its newest revision still counts.
            layouts.iter().find(|layout| has_connector_pins(layout)).or(layouts.first()).cloned().ok_or(reason)?
        }
    };
    let bays: StudioVariantBayDimensions =
        serde_json::from_value(layout.clone()).map_err(|err| err.to_string())?;
    studio_variant_mask_error(w, d, &cells, (bays.width, bays.depth)).map_or(Ok(()), Err)?;
    if !raw.height_m.is_finite() || raw.height_m <= 0.0 || raw.display_name.trim().is_empty() {
        return Err("invalid display name or height".into());
    }
    let footprint = FootprintMatrix { width: w, depth: d, cells };
    registry.equipment_specs.validate_clearance(
        &layout, &raw.base_catalog_id, role.and_then(|r| r.equipment_recipe_id.as_deref()), &footprint,
    )?;
    let mut def = match role {
        Some(row) => file_to_definition(raw.base_catalog_id.clone(), row.clone()),
        None => legacy.ok_or("unknown role")?.clone(),
    };
    def.id = raw.variant_id;
    def.display_name = raw.display_name;
    def.studio_height_m = Some(raw.height_m);
    def.footprint = footprint;
    if bays.floor_bays(&def.footprint.cells)?.is_some() {
        let rate = role.and_then(|r| r.construction_cost_per_tile_floor).unwrap_or(100).max(1);
        let placed = super::studio_equipment_state::parse_equipment_instances(&layout)?;
        let equipment = registry.equipment_specs.install_totals(placed.iter().map(|i| i.piece_id.as_str()));
        let estimate = super::studio_estimate::estimate(&layout, rate, equipment)?;
        def.construction_cost = estimate.cost;
        def.construction_time_ticks = estimate.ticks;
        def.construction_materials = Some(estimate.materials);
    } else {
        // Dimension-only legacy packages have no per-bay quantities.
        let base = legacy.ok_or("a new role requires an authored floor plan")?;
        let from_area = u64::from(base.footprint.occupied_count().max(1));
        let to_area = u64::from(def.footprint.occupied_count());
        let scale = |n: u32| {
            (u64::from(n) * to_area).div_ceil(from_area).clamp(1, u64::from(u32::MAX)) as u32
        };
        def.construction_cost = scale(base.construction_cost);
        def.construction_time_ticks = scale(base.construction_time_ticks);
    }
    if let (Some(category), Some(subcategory)) = (raw.category, raw.subcategory) {
        let subcategory = if subcategory.contains('.') {
            subcategory
        } else {
            format!("{category}.{subcategory}")
        };
        if category_of(&subcategory) == category {
            def.library_subcategory = Some(subcategory);
        }
    }
    if !raw.thumbnail.as_deref().is_some_and(|name| {
        Path::new(name).file_name().is_some_and(|file| file == name) && package.join(name).is_file()
    }) {
        if studio_package::is_legacy_numeric_only_revision(package, 1) {
            info!("Studio variant {}: numeric-only legacy revision has no published thumbnail; using a plain card", def.id);
        } else {
            warn!("Studio variant {} has no thumbnail; using a plain card", def.id);
        }
    }
    let instances = super::studio_equipment_state::parse_equipment_instances(&layout)?;
    registry.set_expansion_mask(&def.id, super::site_addition::parse_expansion_mask(&layout));
    Ok((def, instances))
}

fn parse_profile_number(value: &serde_json::Value) -> Option<u32> {
    if let Some(n) = value.as_u64() {
        return u32::try_from(n).ok().filter(|n| *n > 0);
    }
    let text = value.as_str()?;
    let digits = text.strip_prefix('p').unwrap_or(text);
    digits.parse().ok().filter(|n| *n > 0)
}

fn file_sha256(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(path).ok()?;
    Some(format!("{:x}", Sha256::digest(bytes)))
}

fn untagged_power(def: &BuildingDefinition) -> f32 {
    let share = if def.utility_share.is_finite() {
        def.utility_share.max(0.0)
    } else {
        0.0
    };
    def.power_consumption / (1.0 + share)
}

fn apply_sim_profile(def: &mut BuildingDefinition, role: &BuildingDefinition, profile: &serde_json::Value) {
    let share = |key: &str| {
        profile
            .get(key)
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0)
    };
    let utility = share("utility");
    let workshop = share("workshop");
    let storage = share("storage");
    let reinforced = share("reinforced");
    let equipment_power = profile.get("equipment_power").and_then(|v| v.as_f64())
        .map(|v| v as f32).filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
    def.power_consumption = studio_power_consumption(untagged_power(role), utility) + equipment_power;
    let extra = profile.get("equipment_workers").and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
    def.workers_required = studio_workers_required(role.is_productive, workshop).saturating_add(extra);
    def.installed_capacity_per_tick = profile.get("installed_capacity_per_tick")
        .and_then(|v| v.as_f64()).map(|v| v as f32).filter(|n| n.is_finite() && *n >= 0.0);
    def.output_buffer_cap = studio_output_buffer_cap(storage);
    def.reinforced_share = reinforced;
    def.utility_share = utility;
}

fn load_revision_rows(package: &Path) -> Vec<(VariantRevision, Option<String>)> {
    let Ok(text) = fs::read_to_string(package.join("revisions.json")) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        warn!("Studio {}: revisions.json is invalid", package.display());
        return Vec::new();
    };
    let rows = value
        .as_array()
        .cloned()
        .or_else(|| value.get("revisions").and_then(|v| v.as_array()).cloned())
        .unwrap_or_default();
    let mut out = Vec::new();
    for row in rows {
        let Some(revision) = row.get("revision").and_then(|v| v.as_u64()).and_then(|n| u32::try_from(n).ok())
        else {
            continue;
        };
        let profile = row
            .get("profile")
            .and_then(parse_profile_number)
            .unwrap_or(1);
        out.push((
            VariantRevision {
                revision,
                profile,
                status: row
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("published")
                    .to_owned(),
                reason: row.get("reason").and_then(|v| v.as_str()).map(str::to_owned),
                fix_revision: row
                    .get("fix_revision")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok()),
            },
            row.get("profile_sha256")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
        ));
    }
    out
}

/// The retired variant's `replaced_by` successor id from `library.json` (CAT-4 `_retire_variant`).
/// Absent when the variant was never retired by a replacement publish.
fn library_replaced_by(package: &Path) -> Option<String> {
    let text = fs::read_to_string(package.join("library.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("replaced_by").and_then(|v| v.as_str()).map(str::to_owned)
}

fn load_sim_profile(package: &Path, revision: u32, expect_hash: Option<&str>) -> Option<serde_json::Value> {
    let path = package.join(format!("rev_{revision}")).join("sim_profile.json");
    if !path.is_file() {
        return None;
    }
    if let Some(expect) = expect_hash {
        match file_sha256(&path) {
            Some(got) if got.eq_ignore_ascii_case(expect) => {}
            _ => {
                warn!(
                    "Studio {}: revision {revision} sim_profile.json failed its hash",
                    package.display()
                );
                return None;
            }
        }
    }
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    (value.get("schema").and_then(|v| v.as_str()) == Some("sim_profile_v1")).then_some(value)
}

fn revision_layout(package: &Path, revision: u32) -> Option<serde_json::Value> {
    let path = package.join(format!("rev_{revision}")).join("building_bays.json");
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// The floor plan new placements of a Studio variant use: the live revision's, else the one at the package root.
pub(super) fn live_layout_path(registry: &BuildingDefinitionRegistry, package: &Path, id: &str) -> PathBuf {
    registry
        .variant_pins
        .get(id)
        .map(|pin| package.join(format!("rev_{}/building_bays.json", pin.live_revision)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| package.join("building_bays.json"))
}

fn has_connector_pins(layout: &serde_json::Value) -> bool {
    layout["connectors"].as_array().is_some_and(|rows| rows.iter().any(|row| row.get("pins").is_some()))
}

fn register_variant_profiles(
    registry: &mut BuildingDefinitionRegistry,
    package: &Path,
    variant: &BuildingDefinition,
) {
    let bare = variant.id.clone();
    // Use the unmodified resolved variant for every revision, never a sibling profile.
    let role = variant;
    let mut rows = load_revision_rows(package);
    if let Some(role_id) = studio_variant_base_id(&bare) {
        let recipe = registry.role_templates.get(role_id).and_then(|row| row.equipment_recipe_id.as_deref());
        for (row, _) in rows.iter_mut().filter(|(row, _)| row.status == "published") {
            if let Some(layout) = revision_layout(package, row.revision).filter(has_connector_pins) {
                if let Err(reason) = registry.equipment_specs.validate_clearance(&layout, role_id, recipe, &variant.footprint) {
                    warn!("Studio {}: revision {} pinned connector check failed: {reason}", package.display(), row.revision);
                    row.status = "invalid".into();
                    row.reason = Some(reason);
                }
            }
        }
    }
    let revisions: Vec<VariantRevision> = if rows.is_empty() {
        vec![VariantRevision {
            revision: 1,
            profile: 1,
            status: "published".into(),
            reason: None,
            fix_revision: None,
        }]
    } else {
        rows.iter().map(|(row, _)| row.clone()).collect()
    };
    let mut profiles: BTreeMap<u32, BuildingDefinition> = BTreeMap::new();
    for (row, hash) in rows.iter().map(|(row, hash)| (row, hash.as_deref())).chain(
        rows.is_empty()
            .then_some((&revisions[0], None))
            .into_iter(),
    ) {
        if row.status == "invalid" || profiles.contains_key(&row.profile) {
            continue;
        }
        let loaded = load_sim_profile(package, row.revision, hash);
        if !rows.is_empty() && loaded.is_none() {
            warn!(
                "Studio {}: revision {} sim_profile skipped",
                package.display(),
                row.revision
            );
            continue;
        }
        let mut def = variant.clone();
        def.id = profile_id(&bare, row.profile);
        if let Some(profile) = loaded {
            apply_sim_profile(&mut def, role, &profile);
        }
        profiles.insert(row.profile, def);
    }
    if profiles.is_empty() {
        let mut def = variant.clone();
        def.id = profile_id(&bare, 1);
        profiles.insert(1, def);
    }
    let live = revisions
        .iter()
        .filter(|row| row.status == "published")
        .max_by_key(|row| row.revision)
        .or_else(|| revisions.iter().filter(|row| row.status != "invalid").max_by_key(|row| row.revision));
    let Some(live) = live else {
        return;
    };
    let live_profile = if profiles.contains_key(&live.profile) {
        live.profile
    } else {
        *profiles.keys().next().unwrap_or(&1)
    };
    if let Some(live_def) = profiles.get(&live_profile) {
        let mut bare_def = live_def.clone();
        bare_def.id = bare.clone();
        registry.by_id.insert(bare.clone(), bare_def);
    }
    for (k, def) in profiles {
        registry.profile_defs.insert(profile_id(&bare, k), def);
    }
    registry.variant_pins.insert(
        bare,
        VariantPin {
            live_profile_id: profile_id(&variant.id, live_profile),
            live_revision: live.revision,
            revisions,
            replaced_by: library_replaced_by(package),
        },
    );
}

fn register_studio_variants(registry: &mut BuildingDefinitionRegistry, studio_dir: &Path) {
    let Ok(packages) = fs::read_dir(studio_dir) else {
        return;
    };
    for entry in packages.flatten() {
        let package = entry.path();
        if !package.join("library.json").is_file() {
            continue;
        }
        match read_studio_variant(registry, &package) {
            Ok((def, instances)) => {
                registry.equipment_by_design.insert(def.id.clone(), instances);
                registry.by_id.insert(def.id.clone(), def.clone());
                register_variant_profiles(registry, &package, &def);
            }
            Err(err) => warn!("Skipping Studio variant {}: {err}", package.display()),
        }
    }
}

#[must_use]
pub fn load_building_definitions_from_dir(dir: impl AsRef<Path>) -> BuildingDefinitionRegistry {
    let dir = dir.as_ref();
    let studio_dir = dir.join("../../buildings/studio");
    load_building_definitions(dir, &studio_dir)
}

pub(crate) fn load_building_definitions(dir: &Path, studio_dir: &Path) -> BuildingDefinitionRegistry {
    let mut registry = BuildingDefinitionRegistry::default();
    registry.equipment_specs = super::studio_entrance::EquipmentSpecBook::load_dir(&dir.join("process_kits"));
    register_builtin_apartments(&mut registry);
    // Legacy placements retain their saved IDs. A role alone never creates a rectangle.
    let legacy = dir.join("_legacy_plans.json");
    #[derive(Deserialize)]
    struct LegacyPlan {
        #[serde(default = "default_one")]
        building_size_x: u32,
        #[serde(default = "default_one")]
        building_size_y: u32,
        #[serde(default)]
        building_height: u32,
        #[serde(default)]
        construction_cost: u32,
    }
    let plans: HashMap<String, LegacyPlan> = match fs::read(&legacy) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|err| {
            warn!("Invalid legacy plans {}: {err}", legacy.display());
            HashMap::new()
        }),
        Err(_) => HashMap::new(),
    };

    let Ok(entries) = fs::read_dir(dir) else {
        return registry;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name.starts_with('_') {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(raw) = serde_json::from_str::<BuildingDefinitionFile>(&text) else {
            continue;
        };
        // Shared Studio package limits live beside the role catalog, but are not a role.
        if raw.schema.as_deref() == Some("studio_package_limits_v1") {
            continue;
        }
        // Visual configs live here too. They describe drawings, not a building, and carry no
        // `schema` name, so their required render block tells them apart.
        if raw.render_contract.is_some() {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name)
            .to_string();
        let role_only = raw.role_only;
        registry.role_templates.insert(id.clone(), raw.clone());
        if role_only {
            if let Some(plan) = plans.get(&id) {
                let mut legacy = raw.clone();
                legacy.role_only = false;
                legacy.building_size_x = plan.building_size_x;
                legacy.building_size_y = plan.building_size_y;
                legacy.building_height = plan.building_height;
                legacy.construction_cost = plan.construction_cost;
                registry.by_id.insert(id.clone(), file_to_definition(id.clone(), legacy));
            }
        }
        let def = file_to_definition(id, raw);
        if let Some(msg) = check_industrial_governance(&def) {
            registry.governance_violations.push(msg);
        }
        if !role_only {
            registry.by_id.insert(def.id.clone(), def);
        }
    }
    register_mock_shapes_from_ron(&mut registry);
    register_pilot_catalog_from_ron(&mut registry);
    register_studio_variants(&mut registry, studio_dir);
    registry
}

#[must_use]
pub fn default_buildings_dir() -> PathBuf {
    repo_asset_path(BUILDINGS_DIR)
}

pub fn attach_procedural_glb_paths(
    buildings: &mut BuildingDefinitionRegistry,
    modules: &super::procedural::ProceduralModuleRegistry,
) {
    for def in buildings.by_id.values_mut() {
        let Some(module_id) = def.procedural_module_id.as_deref() else {
            continue;
        };
        let Some(entry) = modules.stylepack_entry(module_id) else {
            continue;
        };
        def.procedural_glb_path = Some(entry.glb_path.clone());
        def.procedural_glb_asset = Some(entry.glb_asset.clone());
    }
}

pub fn init_building_definition_registry(
    mut commands: Commands,
    modules: Option<Res<super::procedural::ProceduralModuleRegistry>>,
) {
    let mut registry = load_building_definitions_from_dir(default_buildings_dir());
    if let Some(modules) = modules {
        attach_procedural_glb_paths(&mut registry, &modules);
    }
    // Both hold the same load-time table: tank spills, additions and the plot editor read it
    // through the registry, so it must stay filled there too.
    let specs = registry.equipment_specs.clone();
    commands.insert_resource(
        super::studio_entrance::StudioEntrances::load(registry.by_id.keys().cloned()).with_equipment_verdicts(
            super::studio_entrance::StudioEquipmentVerdicts::load(&registry, &specs),
        ),
    );
    commands.insert_resource(specs);
    commands.init_resource::<super::studio_entrance::DoorApproachBook>();
    commands.insert_resource(registry);
}

#[cfg(test)]
#[test]
fn startup_keeps_equipment_specs_in_the_registry() {
    let mut app = App::new();
    app.add_systems(Startup, init_building_definition_registry);
    app.update();
    let shared = app.world().resource::<super::studio_entrance::EquipmentSpecBook>();
    let registry = app.world().resource::<BuildingDefinitionRegistry>();
    assert!(shared.pieces.contains_key("product_tank_pen"));
    assert_eq!(registry.equipment_specs().pieces.len(), shared.pieces.len());
}

/// Row model shared by every build menu (editor toolbox, sim picker). Menus describe rows;
/// the Bevy side only paints them and calls [`menu_rows::MenuItem::apply`].
pub mod menu_rows {
    use super::super::build_tool_authority::{
        ActiveBuildTool, BuildTool, BuildingArchetypeId, ZoneTool,
    };
    use super::super::building_catalog::BuildingIntentPreview;
    use crate::economy::logistics::orders::{LogisticsOrdersSnapshot, OwnerId, SiteRole};
    use crate::infrastructure::VoltageClass;
    use crate::strategic::SiteResourceManifest;
    use std::collections::BTreeMap;

    pub use super::super::industrial_menu::draw_industrial_submenu as industrial_rows;

    /// One section of player-visible roles declared under `category` (CAT-2), sorted by name.
    /// Empty when the category has no rows, so callers can append it unconditionally.
    #[must_use]
    pub fn category_section(
        registry: &super::BuildingDefinitionRegistry,
        category: &str,
        section: &str,
        archetype: BuildingArchetypeId,
    ) -> Vec<MenuRow> {
        let defs = registry.player_defs_in_category(category);
        if defs.is_empty() {
            return Vec::new();
        }
        let mut rows = vec![MenuRow::Section(section.to_string())];
        rows.extend(defs.into_iter().map(|d| {
            MenuRow::Item(MenuItem::building(archetype, super::intent_from_definition(d), None))
        }));
        rows
    }

    #[derive(Clone, Debug)]
    pub enum MenuPick {
        Zone(ZoneTool),
        Building(BuildingArchetypeId, Box<BuildingIntentPreview>),
        PowerLine(VoltageClass),
    }

    /// Construction materials (cargo tag, whole units) a catalog building needs on site.
    pub type Bill = Vec<(&'static str, u32)>;

    #[derive(Clone, Debug)]
    pub struct MenuItem {
        pub label: String,
        /// One-line cost / footprint / power summary (empty when not applicable).
        pub detail: String,
        /// Material bill the faction's depots must be able to cover (empty: no gate).
        pub bill: Bill,
        pub pick: MenuPick,
    }

    /// Whether the player's depots hold the bill, and the line to show for it.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Affordability {
        pub affordable: bool,
        pub text: String,
    }

    /// Bill for one catalog entry, same formula the site spawner uses.
    #[must_use]
    pub fn bill_for_intent(p: &BuildingIntentPreview) -> Bill {
        if p.catalog_id.is_none() {
            return Vec::new();
        }
        let m = SiteResourceManifest::for_construction(p.construction_cost, p.construction_materials);
        [
            ("Concrete", m.concrete_required),
            ("Steel", m.steel_required),
            ("Diesel", m.fuel_required),
            ("Machinery", m.machinery_required),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0.0)
        .map(|(tag, n)| (tag, n.ceil() as u32))
        .collect()
    }

    /// Stock of the player's depots (HQ included) summed per cargo. `None` when the player has
    /// no depot yet (editor, or before the HQ registers): nothing can be judged, nothing is gated.
    #[must_use]
    pub fn player_depot_stock(snap: &LogisticsOrdersSnapshot) -> Option<BTreeMap<String, u32>> {
        let mut any = false;
        let mut stock: BTreeMap<String, u32> = BTreeMap::new();
        for site in snap.sites_of(OwnerId::PLAYER, SiteRole::Depot) {
            any = true;
            for row in &site.stock {
                *stock.entry(row.cargo.clone()).or_insert(0) += row.on_hand;
            }
        }
        any.then_some(stock)
    }

    /// Judge `bill` against `stock`. Short materials are listed as `have/need`.
    #[must_use]
    pub fn affordability(bill: &Bill, stock: Option<&BTreeMap<String, u32>>) -> Affordability {
        if bill.is_empty() {
            return Affordability { affordable: true, text: String::new() };
        }
        let Some(stock) = stock else {
            let text = bill.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(" · ");
            return Affordability { affordable: true, text: format!("needs {text}") };
        };
        let have = |tag: &str| stock.get(tag).copied().unwrap_or(0);
        let short: Vec<String> = bill
            .iter()
            .filter(|(t, n)| have(t) < *n)
            .map(|(t, n)| format!("{t} {}/{n}", have(t)))
            .collect();
        if short.is_empty() {
            let text = bill.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(" · ");
            Affordability { affordable: true, text: format!("needs {text}") }
        } else {
            Affordability { affordable: false, text: format!("short: {}", short.join(" · ")) }
        }
    }

    #[derive(Clone, Debug)]
    pub enum MenuRow {
        Section(String),
        Note(String),
        Item(MenuItem),
    }

    impl MenuItem {
        #[must_use]
        pub fn building(
            archetype: BuildingArchetypeId,
            preview: BuildingIntentPreview,
            label: Option<String>,
        ) -> Self {
            Self {
                label: label.unwrap_or_else(|| preview.label.clone()),
                detail: item_detail(&preview),
                bill: bill_for_intent(&preview),
                pick: MenuPick::Building(archetype, Box::new(preview)),
            }
        }

        /// Zone / power-line pick: no detail, no material bill.
        #[must_use]
        pub fn plain(label: &str, pick: MenuPick) -> Self {
            Self { label: label.to_string(), detail: String::new(), bill: Vec::new(), pick }
        }

        /// Tool intent only — never places anything.
        pub fn apply(&self, tool: &mut ActiveBuildTool) {
            match &self.pick {
                MenuPick::Zone(z) => {
                    tool.clear_building_intent();
                    tool.tool = BuildTool::Zone(*z);
                }
                MenuPick::Building(arch, preview) => {
                    tool.tool = BuildTool::Building(*arch);
                    tool.building_intent = Some((**preview).clone());
                }
                MenuPick::PowerLine(v) => {
                    tool.clear_building_intent();
                    tool.tool = BuildTool::PowerLine(*v);
                }
            }
        }

        #[must_use]
        pub fn is_selected(&self, tool: &ActiveBuildTool) -> bool {
            match &self.pick {
                MenuPick::Zone(z) => tool.tool == BuildTool::Zone(*z),
                MenuPick::PowerLine(v) => tool.tool == BuildTool::PowerLine(*v),
                MenuPick::Building(arch, preview) => {
                    tool.tool == BuildTool::Building(*arch)
                        && tool.building_intent.as_ref().is_some_and(|cur| {
                            cur.catalog_id == preview.catalog_id && cur.label == preview.label
                        })
                }
            }
        }
    }

    /// `cost 500 · 3x2 · 12 pwr · 4 wk`
    #[must_use]
    pub fn item_detail(p: &BuildingIntentPreview) -> String {
        format!(
            "cost {} · {}x{} · {:.0} pwr · {} wk",
            p.construction_cost,
            p.footprint.width,
            p.footprint.depth,
            p.power_consumption,
            p.workers_required
        )
    }

    /// Detail block for the active intent (footprint, cost, time, power, workers, units).
    #[must_use]
    pub fn intent_detail_lines(p: &BuildingIntentPreview) -> Vec<String> {
        let mut lines = vec![
            format!("Footprint  {}x{} tiles", p.footprint.width, p.footprint.depth),
            format!("Cost  {}", p.construction_cost),
            format!("Build time  {} ticks", p.construction_time_ticks),
            format!("Power  {:.0}", p.power_consumption),
            format!("Workers  {}", p.workers_required),
        ];
        if !p.unit_kinds.is_empty() {
            let units: Vec<_> = p.unit_kinds.iter().map(|u| format!("{u:?}")).collect();
            lines.push(format!("Units  {}", units.join(" + ")));
        }
        if let Some(id) = &p.catalog_id {
            lines.push(format!("Catalog  {id}"));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_variant_footprints_preserve_base_process_and_scale_construction() {
        use serde_json::json;

        const BASE: &str = "industrial_fuel_refinery";
        let studio_dir = std::env::temp_dir().join(format!(
            "studio-variants-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (suffix, w, d, bays_w) in [("compact", 2, 2, 8), ("wide", 6, 5, 24), ("broken", 2, 3, 12)] {
            let id = format!("{BASE}.{suffix}");
            let package = studio_dir.join(&id);
            fs::create_dir_all(&package).unwrap();
            fs::write(
                package.join("library.json"),
                json!({
                    "variant_id": id, "base_catalog_id": BASE, "display_name": suffix,
                    "footprint": { "w": w, "d": d, "cells": vec![1; (w * d) as usize] },
                    "height_m": 9.0
                })
                .to_string(),
            )
            .unwrap();
            fs::write(
                package.join("building_bays.json"),
                json!({ "width": bays_w, "depth": d * 4 }).to_string(),
            )
            .unwrap();
        }
        let registry = load_building_definitions(&default_buildings_dir(), &studio_dir);
        fs::remove_dir_all(studio_dir).unwrap();

        let base = registry.get(BASE).unwrap();
        assert_eq!(base.id, base.base_catalog_id);
        for (suffix, area) in [("compact", 4), ("wide", 30)] {
            let id = format!("{BASE}.{suffix}");
            let def = registry.get(&id).unwrap();
            let preview = registry.intent_preview(&id).unwrap();
            assert_eq!(preview.catalog_id.as_deref(), Some(id.as_str()));
            assert_eq!(preview.footprint.occupied_count(), area);
            assert_eq!(def.studio_height_m, Some(9.0));
            assert_eq!(registry.process_catalog_id(&id), BASE);
            assert_eq!(def.power_consumption, base.power_consumption);
            assert_eq!(def.workers_required, base.workers_required);
            let flow = crate::economy::resource_flow::flow_node_from_definition(def);
            assert_eq!(flow.catalog_id, BASE);
            let role = super::super::supply_chain_role::IndustrialSupplyChainRole::resolve(
                &def.base_catalog_id,
                def.supply_chain_role,
            );
            assert_eq!(role, Some(super::super::supply_chain_role::IndustrialSupplyChainRole::FuelRefinery));
            let base_area = base.footprint.occupied_count();
            assert_eq!(def.construction_cost, (base.construction_cost * area).div_ceil(base_area));
            assert_eq!(def.construction_time_ticks, (base.construction_time_ticks * area).div_ceil(base_area));
        }
        assert!(registry.get(&format!("{BASE}.broken")).is_none());
        assert_eq!(registry.intent_preview(BASE).unwrap().footprint.cells, base.footprint.cells);
    }

    #[test]
    fn studio_floor_measure_ignores_padding_and_checks_mask() {
        let bays: StudioVariantBayDimensions = serde_json::from_str(
            r#"{"width":8,"depth":4,"cells":[{"x":0,"y":0,"floors":3},{"x":3,"y":1,"floors":1}]}"#,
        ).unwrap();
        assert_eq!(bays.floor_bays(&[1, 0]).unwrap(), Some(4));
        assert!(bays.floor_bays(&[0, 1]).is_err());
    }

    #[test]
    fn studio_variant_mask_mismatch_names_coordinates() {
        assert_eq!(studio_variant_mask_error(3, 2, &[1, 0, 1, 1, 1, 1], (12, 8)), None);
        let bays = studio_variant_mask_error(3, 2, &[1; 6], (12, 12)).unwrap();
        assert!(bays.contains("package has 12x12") && bays.contains("bay row z=8 (tile z=2)"), "{bays}");
        let short = studio_variant_mask_error(3, 2, &[1, 1, 1, 1], (12, 8)).unwrap();
        assert!(short.contains("mask has 4") && short.contains("tile (1,1)"), "{short}");
        let long = studio_variant_mask_error(2, 2, &[1; 5], (8, 8)).unwrap();
        assert!(long.contains("tile (0,2)"), "{long}");
        let wild = studio_variant_mask_error(3, 2, &[1, 1, 1, 1, 2, 1], (12, 8)).unwrap();
        assert!(wild.contains("(1,1)=2"), "{wild}");
        // The fixed per-axis cap is gone (ART-TILE-LIMIT): a 7x1 large sparse plan is valid.
        assert_eq!(studio_variant_mask_error(7, 1, &[1; 7], (28, 4)), None);
        // A large plan with a real defect is still rejected, naming the offending tile.
        assert!(studio_variant_mask_error(7, 1, &[1, 1, 1, 1, 1, 1, 2], (28, 4))
            .unwrap()
            .contains("(6,0)=2"));
        assert!(studio_variant_mask_error(2, 1, &[0, 0], (8, 4)).unwrap().contains("no occupied tile"));
    }

    #[test]
    fn studio_variant_mask_of_no_or_uncountable_size_is_refused() {
        for (w, d, bays) in [(0, 0, (0, 0)), (0, 2, (0, 8)), (1 << 30, 1, (0, 4))] {
            let why = studio_variant_mask_error(w, d, &[1], bays).expect("refused");
            assert!(why.contains("not a usable size"), "{why}");
        }
    }

    #[test]
    fn studio_hollow_variant_reports_its_own_mask_not_the_base_size() {
        use serde_json::json;

        const BASE: &str = "industrial_fuel_refinery";
        let studio_dir = std::env::temp_dir().join(format!(
            "studio-hollow-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let id = format!("{BASE}.courtyard");
        let package = studio_dir.join(&id);
        fs::create_dir_all(&package).unwrap();
        // 4 x 3 with an empty interior tile and a notch.
        let cells = vec![1, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1];
        fs::write(
            package.join("library.json"),
            json!({
                "variant_id": id, "base_catalog_id": BASE, "display_name": "courtyard",
                "footprint": { "w": 4, "d": 3, "cells": cells },
                "height_m": 12.0
            })
            .to_string(),
        )
        .unwrap();
        fs::write(package.join("building_bays.json"), json!({ "width": 16, "depth": 12 }).to_string())
            .unwrap();
        let registry = load_building_definitions(&default_buildings_dir(), &studio_dir);
        fs::remove_dir_all(studio_dir).unwrap();
        let base = registry.get(BASE).unwrap();
        for lookup in [id.clone(), registry.resolve_placement(&id, 0).0] {
            let def = registry.get(&lookup).unwrap();
            assert_eq!((def.footprint.width, def.footprint.depth), (4, 3), "{lookup}");
            assert_eq!(def.footprint.cells, cells, "{lookup} keeps its holes");
            assert_ne!(
                (def.footprint.width, def.footprint.depth),
                (base.footprint.width, base.footprint.depth)
            );
            let preview = registry.intent_preview(&lookup).unwrap();
            assert_eq!((preview.footprint.width, preview.footprint.depth), (4, 3));
            assert_eq!(preview.footprint.occupied_count(), 10);
        }
    }

    /// Roles row (plan_artist_parity_v2): which tag-derived values each Studio layer inherits
    /// or recomputes, and that a tag share is never applied twice.
    ///
    /// | value | catalog row | Studio variant | `-p<k>` profile |
    /// |---|---|---|---|
    /// | power | `studio_power_consumption(raw, utility)` | inherits | recomputes from `untagged_power(role)` |
    /// | workers | `studio_workers_required(productive, workshop)` | inherits | recomputes |
    /// | output buffer | `studio_output_buffer_cap(storage)` | inherits | recomputes |
    #[test]
    fn studio_roles_inherit_on_variants_and_recompute_once_on_profiles() {
        const BASE: &str = "industrial_fuel_refinery";
        let registry = load_building_definitions_from_dir(default_buildings_dir());
        let mut role = registry.get(BASE).unwrap().clone();
        // A role row promoted with 50 % utility, workshop and storage shares.
        role.power_consumption = studio_power_consumption(40.0, 0.5);
        role.utility_share = 0.5;
        role.is_productive = true;
        role.workers_required = studio_workers_required(true, 0.5);
        role.output_buffer_cap = studio_output_buffer_cap(0.5);
        assert!((untagged_power(&role) - 40.0).abs() < 1e-4, "utility undone exactly once");

        // Variant: `base.clone()` -> every value inherited unchanged.
        let variant = role.clone();
        assert_eq!(variant.power_consumption, role.power_consumption);
        assert_eq!(variant.workers_required, role.workers_required);
        assert_eq!(variant.output_buffer_cap, role.output_buffer_cap);

        // Profile with the same shares reproduces the role (no second application) ...
        let same = serde_json::json!({"utility": 0.5, "workshop": 0.5, "storage": 0.5});
        let mut def = variant.clone();
        apply_sim_profile(&mut def, &role, &same);
        assert!((def.power_consumption - role.power_consumption).abs() < 1e-4);
        assert_eq!(def.workers_required, role.workers_required);
        assert!((def.output_buffer_cap - role.output_buffer_cap).abs() < 1e-3);
        // ... applying it again is idempotent ...
        apply_sim_profile(&mut def, &role, &same);
        assert!((def.power_consumption - 60.0).abs() < 1e-4);
        // ... and different shares replace the role's, never stack on them.
        let other = serde_json::json!({"utility": 0.25, "workshop": 0.0, "storage": 1.0});
        apply_sim_profile(&mut def, &role, &other);
        assert!((def.power_consumption - 50.0).abs() < 1e-4, "40 x 1.25, not 60 x 1.25");
        assert_eq!(def.workers_required, 4);
        assert!((def.output_buffer_cap - studio_output_buffer_cap(1.0)).abs() < 1e-3);
        assert!((def.utility_share - 0.25).abs() < 1e-6);
    }

    /// Canonical promoted packages pad the lot to whole tiles (6 x 5 bays -> 8 x 8); the variant
    /// reader accepts only the padded size.
    #[test]
    fn studio_variant_accepts_the_padded_canonical_package_only() {
        assert_eq!(studio_variant_mask_error(2, 2, &[1, 1, 1, 0], (8, 8)), None);
        assert!(studio_variant_mask_error(2, 2, &[1, 1, 1, 0], (6, 5)).is_some());
    }

    #[test]
    fn governance_catches_productive_industry_without_role() {
        let raw = BuildingDefinitionFile {
            schema: None,
            render_contract: None,
            asset_name: "Bad Mega Factory".into(),
            segment: "Industrial".into(),
            description: String::new(),
            is_power: false,
            is_productive: true,
            building_size_x: 4,
            building_size_y: 4,
            building_height: 1,
            construction_cost: 100,
            role_only: false,
            equipment_recipe_id: None,
            construction_cost_per_tile_floor: None,
            power_generation: 0.0,
            power_consumption: 50.0,
            backup_power: None,
            produces_resources: vec!["Concrete".into()],
            consumes_resources: vec!["Electricity".into()],
            supply_chain: None,
            supply_chain_role: None,
            concrete_type: None,
            utility_role: None,
            plant_definition_id: None,
            transfer_capacity_mva: 0.0,
            procedural_module_id: None,
            crest_m: None,
            dam_kind: None,
            required_research_ids: Vec::new(),
            studio_tags: StudioTagShares::default(),
            library_visibility: LibraryVisibility::Player,
            library_subcategory: None,
        };
        let def = file_to_definition("test_bad_mega".into(), raw);
        assert_eq!(def.family, BuildingFamily::Industry);
        assert!(check_industrial_governance(&def).is_some());
    }

    #[test]
    fn governance_accepts_supply_chain_step() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        assert!(
            !reg.governance_violations
                .iter()
                .any(|v| v.contains("aluminum_smelter1")),
            "smelter should have role: {:?}",
            reg.governance_violations
        );
    }

    #[test]
    fn loads_mock_shape_footprints_from_ron() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        assert!(
            reg.by_id.contains_key("mock:shape_t_3x3"),
            "mock shapes from _mock_shapes.ron"
        );
    }

    #[test]
    fn mock_shape_ron_roundtrip_matches_registry_footprint() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let def = reg.get("mock:shape_t_3x3").expect("T shape");
        assert_eq!(def.footprint.width, 3);
        assert_eq!(def.footprint.depth, 3);
        assert_eq!(def.footprint.cells.len(), 9);
        assert_eq!(def.footprint.cells[0], 1);
        assert_eq!(def.footprint.cells[4], 1);
        assert_eq!(def.footprint.cells[3], 0);
    }

    #[test]
    fn loads_example_building_json_when_present() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        assert!(reg.by_id.contains_key("builtin:duplex"));
        if Path::new("assets/configs/buildings/concrete_basic_production_plant.json").exists() {
            let def = reg
                .get("concrete_basic_production_plant")
                .expect("plant def");
            assert_eq!(def.footprint.width, 3);
            assert_eq!(def.site_archetype, SiteArchetype::Factory);
        }
    }

    #[test]
    fn studio_tag_numbers_match_promoted_catalog() {
        #[derive(serde::Deserialize, Debug)]
        struct Case {
            tags: StudioTagShares,
            base: f32,
            productive: bool,
            power: f32,
            workers: u32,
            buffer: f32,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../tools/mcp/python/tests/fixtures/studio_tag_numbers.json"
        ))
        .unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let tags = &case.tags;
            assert_eq!(studio_power_consumption(case.base, tags.utility), case.power, "{case:?}");
            assert_eq!(studio_workers_required(case.productive, tags.workshop), case.workers, "{case:?}");
            assert_eq!(studio_output_buffer_cap(tags.storage), case.buffer, "{case:?}");
        }
    }

    #[test]
    fn studio_tag_helpers_scale_catalog_inputs() {
        assert!((studio_power_consumption(40.0, 0.0) - 40.0).abs() < 1e-5);
        assert!((studio_power_consumption(40.0, 0.5) - 60.0).abs() < 1e-5);
        assert!((studio_power_consumption(40.0, 1.0) - 80.0).abs() < 1e-5);
        assert_eq!(studio_workers_required(true, 0.0), 4);
        assert_eq!(studio_workers_required(true, 0.5), 8);
        assert_eq!(studio_workers_required(true, 1.0), 12);
        assert_eq!(studio_workers_required(false, 1.0), 0);
        let base = crate::economy::resource_flow::OUTPUT_BUFFER_CAP;
        assert!((studio_output_buffer_cap(0.0) - base).abs() < 1e-3);
        assert!((studio_output_buffer_cap(0.5) - 2.0 * base).abs() < 1e-3);
        assert!((studio_output_buffer_cap(1.0) - 3.0 * base).abs() < 1e-3);
    }

    #[test]
    fn studio_tag_shares_sanitize_invalid_values() {
        let (ok, bad) = StudioTagShares { utility: 0.2, workshop: 0.0, storage: 1.0, reinforced: 0.7 }
            .sanitized();
        assert!(!bad);
        assert_eq!(ok.reinforced, 0.7);
        let (fixed, bad) =
            StudioTagShares { utility: f32::NAN, workshop: -0.3, storage: 2.5, reinforced: f32::INFINITY }
                .sanitized();
        assert!(bad);
        assert_eq!(fixed, StudioTagShares { utility: 0.0, workshop: 0.0, storage: 1.0, reinforced: 0.0 });
    }

    const PLANT_ROW: &str = r#"{
        "asset_name": "Tagged Plant",
        "segment": "Industrial",
        "is_productive": true,
        "building_size_x": 3,
        "building_size_y": 2,
        "construction_cost": 400,
        "power_consumption": 40.0,
        "produces_resources": ["Concrete"],
        "supply_chain_role": "concrete_mixer"
    }"#;

    #[test]
    fn studio_tags_row_parses_and_absent_block_keeps_old_values() {
        let plain: BuildingDefinitionFile = serde_json::from_str(PLANT_ROW).expect("plain row");
        assert_eq!(plain.studio_tags, StudioTagShares::default());
        let def = file_to_definition("tagged_plant".into(), plain);
        assert!((def.power_consumption - 40.0).abs() < 1e-5);
        assert_eq!(def.workers_required, 4);
        assert!((def.output_buffer_cap - crate::economy::resource_flow::OUTPUT_BUFFER_CAP).abs() < 1e-3);
        assert_eq!(def.reinforced_share, 0.0);

        let tagged_text = PLANT_ROW.replacen(
            "\"is_productive\": true,",
            "\"is_productive\": true, \"studio_tags\": {\"utility\": 0.25, \"workshop\": 1.0, \"storage\": 0.5, \"reinforced\": 0.8},",
            1,
        );
        let tagged: BuildingDefinitionFile = serde_json::from_str(&tagged_text).expect("tagged row");
        let def = file_to_definition("tagged_plant".into(), tagged);
        assert!((def.power_consumption - 50.0).abs() < 1e-4);
        assert_eq!(def.workers_required, 12);
        assert!(
            (def.output_buffer_cap - 2.0 * crate::economy::resource_flow::OUTPUT_BUFFER_CAP).abs() < 1e-3
        );
        assert!((def.reinforced_share - 0.8).abs() < 1e-6);

        let partial_text = PLANT_ROW.replacen(
            "\"is_productive\": true,",
            "\"is_productive\": true, \"studio_tags\": {\"storage\": 1.0},",
            1,
        );
        let partial: BuildingDefinitionFile = serde_json::from_str(&partial_text).expect("partial row");
        assert_eq!(partial.studio_tags.utility, 0.0);
        assert_eq!(partial.studio_tags.storage, 1.0);
    }

    /// CAT-2: every player-visible role declares a subcategory the taxonomy knows; test and
    /// draft rows are `dev`; the known misplacements now sit in their declared category.
    #[test]
    fn player_roles_declare_a_known_subcategory() {
        use crate::construction::library_taxonomy::{LibraryTaxonomy, LibraryVisibility, LIBRARY_TAXONOMY_RON};
        let tax = LibraryTaxonomy::load(repo_asset_path(LIBRARY_TAXONOMY_RON)).expect("taxonomy");
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        assert!(!reg.role_templates.contains_key("studio_package_limits_v1"));
        assert!(reg.get("studio_package_limits_v1").is_none());
        for d in reg.by_id.values().filter(|d| d.is_player_visible()) {
            let sub = d.library_subcategory.as_deref().unwrap_or_else(|| panic!("{} has no library_subcategory", d.id));
            assert!(tax.has_subcategory(sub), "{}: unknown subcategory {sub}", d.id);
        }
        let cat = |id: &str| reg.get(id).and_then(|d| d.library_category().map(str::to_string));
        assert_eq!(cat("logistics_rail_warehouse").as_deref(), Some("logistics"));
        assert_eq!(cat("sam_site_medium_v1").as_deref(), Some("defense"));
        assert_eq!(cat("radar_early_warning_v1").as_deref(), Some("defense"));
        for id in ["new_building", "concrete_production_plant_copy"] {
            assert_eq!(reg.get(id).map(|d| d.library_visibility), Some(LibraryVisibility::Dev), "{id}");
        }
        assert!(reg.by_id.values().filter(|d| d.id.starts_with("pilot:") || d.id.starts_with("mock:")).all(|d| !d.is_player_visible()));
        let logistics: Vec<_> = reg.player_defs_in_category("logistics").iter().map(|d| d.id.as_str()).collect();
        assert!(logistics.contains(&"logistics_storage_warehouse"), "{logistics:?}");
    }

    // ---- CSP-SAVE-REV fixtures -----------------------------------------------------------

    fn temp_studio_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "studio-csp-rev-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    /// A placeable role row (not `role_only`) so a variant can inherit a concrete footprint
    /// without an authored floor plan, exactly as the legacy plans path does.
    fn write_role_row(dir: &Path, id: &str, power: f32) {
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::json!({
                "asset_name": id,
                "segment": "Industrial",
                "is_productive": true,
                "role_only": false,
                "building_size_x": 2,
                "building_size_y": 2,
                "construction_cost": 400,
                "power_consumption": power,
                "produces_resources": ["Concrete"],
                "supply_chain_role": "concrete_mixer"
            })
            .to_string(),
        )
        .unwrap();
    }

    fn write_variant_package(studio_dir: &Path, id: &str, base: &str) -> PathBuf {
        let package = studio_dir.join(id);
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join("library.json"),
            serde_json::json!({
                "variant_id": id,
                "base_catalog_id": base,
                "display_name": id,
                "footprint": { "w": 2, "d": 2, "cells": [1, 1, 1, 1] },
                "height_m": 9.0
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            package.join("building_bays.json"),
            serde_json::json!({ "width": 8, "depth": 8 }).to_string(),
        )
        .unwrap();
        package
    }

    fn write_revision_rows(package: &Path, rows: &[serde_json::Value]) {
        fs::write(
            package.join("revisions.json"),
            serde_json::json!({ "revisions": rows }).to_string(),
        )
        .unwrap();
    }

    fn write_sim_profile(package: &Path, revision: u32, profile: serde_json::Value) {
        let rev = package.join(format!("rev_{revision}"));
        fs::create_dir_all(&rev).unwrap();
        fs::write(
            rev.join("sim_profile.json"),
            serde_json::to_string(&profile).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn an_art_file_beside_the_roles_is_not_a_building() {
        let base_dir = temp_studio_root("art-file");
        fs::create_dir_all(&base_dir).unwrap();
        write_role_row(&base_dir, "real_role", 40.0);
        let art = serde_json::json!({
            "schema_version": 1, "tile_id": "shed", "atlas_id": "shed_v2", "library_visibility": "hidden",
            "render_contract": { "facings": 8 }, "states": ["clean_day"]
        });
        fs::write(base_dir.join("shed_v2.json"), art.to_string()).unwrap();
        let registry = load_building_definitions(&base_dir, &base_dir.join("studio"));
        fs::remove_dir_all(&base_dir).unwrap();
        assert!(registry.get("real_role").is_some());
        assert!(registry.get("shed_v2").is_none());
        assert!(!registry.role_templates.contains_key("shed_v2"));
    }

    #[test]
    fn two_revisions_one_profile_register_one_derived_definition() {
        use serde_json::json;

        let base_dir = temp_studio_root("one-profile");
        fs::create_dir_all(&base_dir).unwrap();
        write_role_row(&base_dir, "csp_rev_role", 40.0);
        let studio_dir = base_dir.join("studio");
        fs::create_dir_all(&studio_dir).unwrap();
        let id = "csp_rev_role.twin";
        let package = write_variant_package(&studio_dir, id, "csp_rev_role");
        write_sim_profile(&package, 1, json!({ "schema": "sim_profile_v1", "utility": 0.5 }));
        write_sim_profile(&package, 2, json!({ "schema": "sim_profile_v1", "utility": 0.5 }));
        write_revision_rows(
            &package,
            &[
                json!({ "revision": 1, "profile": "p1", "status": "published" }),
                json!({ "revision": 2, "profile": "p1", "status": "published" }),
            ],
        );

        let registry = load_building_definitions(&base_dir, &studio_dir);
        fs::remove_dir_all(&base_dir).unwrap();

        let pin = registry.variant_pins.get(id).expect("variant pin");
        assert_eq!(pin.revisions.len(), 2, "two revisions share one profile");
        assert_eq!(pin.live_revision, 2);
        assert_eq!(pin.live_profile_id, profile_id(id, 1));
        // One distinct profile -> exactly one `-p<k>` derived definition.
        let derived: Vec<&String> = registry
            .profile_defs
            .keys()
            .filter(|k| k.starts_with(&format!("{id}-p")))
            .collect();
        assert_eq!(derived.len(), 1, "one profile, one derived definition: {derived:?}");
        assert_eq!(derived[0], &profile_id(id, 1));
        // A new placement resolves the bare id to the newest published revision's profile.
        assert_eq!(registry.resolve_placement(id, 0), (profile_id(id, 1), 2));
    }

    #[test]
    fn a_design_with_only_revision_plans_and_no_pins_is_placeable() {
        let base_dir = temp_studio_root("no-pins");
        fs::create_dir_all(&base_dir).unwrap();
        write_role_row(&base_dir, "csp_rev_role", 40.0);
        let studio_dir = base_dir.join("studio");
        let id = "csp_rev_role.plain";
        let package = write_variant_package(&studio_dir, id, "csp_rev_role");
        for revision in [1, 2] {
            write_sim_profile(&package, revision, serde_json::json!({ "schema": "sim_profile_v1", "utility": 0.5 }));
            fs::copy(package.join("building_bays.json"), package.join(format!("rev_{revision}/building_bays.json"))).unwrap();
        }
        write_revision_rows(&package, &[1, 2].map(|revision| {
            serde_json::json!({ "revision": revision, "profile": "p1", "status": "published" })
        }));
        let live = |registry: &BuildingDefinitionRegistry| live_layout_path(registry, &package, id);

        let with_root = load_building_definitions(&base_dir, &studio_dir);
        assert_eq!(live(&with_root), package.join("rev_2/building_bays.json"), "the live revision, not the root plan");
        fs::remove_file(package.join("building_bays.json")).unwrap();
        let registry = load_building_definitions(&base_dir, &studio_dir);
        let newest = live(&registry);
        fs::remove_dir_all(&base_dir).unwrap();

        assert!(registry.by_id.contains_key(id), "the design is in the catalog");
        assert_eq!(newest, package.join("rev_2/building_bays.json"));
    }

    #[test]
    fn role_row_power_change_reaches_both_profiles() {
        use serde_json::json;

        let base_dir = temp_studio_root("role-change");
        fs::create_dir_all(&base_dir).unwrap();
        write_role_row(&base_dir, "csp_rev_role", 40.0);
        let studio_dir = base_dir.join("studio");
        fs::create_dir_all(&studio_dir).unwrap();
        let id = "csp_rev_role.twin";
        let package = write_variant_package(&studio_dir, id, "csp_rev_role");
        write_sim_profile(&package, 1, json!({ "schema": "sim_profile_v1", "utility": 0.0 }));
        write_sim_profile(&package, 2, json!({ "schema": "sim_profile_v1", "utility": 0.5 }));
        write_revision_rows(
            &package,
            &[
                json!({ "revision": 1, "profile": "p1", "status": "published" }),
                json!({ "revision": 2, "profile": "p2", "status": "published" }),
            ],
        );

        let registry = load_building_definitions(&base_dir, &studio_dir);
        let p1 = registry.get(&profile_id(id, 1)).expect("p1");
        let p2 = registry.get(&profile_id(id, 2)).expect("p2");
        assert!((p1.power_consumption - 40.0).abs() < 1e-4, "p1 power {}", p1.power_consumption);
        assert!((p2.power_consumption - 60.0).abs() < 1e-4, "p2 power {}", p2.power_consumption);
        assert_ne!(p1.power_consumption, p2.power_consumption, "different tags, different power");

        // Balance patch: only the role row changes; both pinned profiles recompute from it.
        write_role_row(&base_dir, "csp_rev_role", 50.0);
        let patched = load_building_definitions(&base_dir, &studio_dir);
        fs::remove_dir_all(&base_dir).unwrap();

        let p1 = patched.get(&profile_id(id, 1)).expect("p1");
        let p2 = patched.get(&profile_id(id, 2)).expect("p2");
        assert!((p1.power_consumption - 50.0).abs() < 1e-4, "p1 after patch {}", p1.power_consumption);
        assert!((p2.power_consumption - 75.0).abs() < 1e-4, "p2 after patch {}", p2.power_consumption);
        // Bare legacy id loads as p1 revision 1; a new placement resolves the newest profile.
        assert_eq!(patched.resolve_placement(id, 1), (profile_id(id, 1), 1));
        assert_eq!(patched.resolve_placement(id, 0), (profile_id(id, 2), 2));
    }
}
