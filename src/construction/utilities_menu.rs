//! Utilities building submenu — power lines + catalog nodes (row model; Bevy paints it).

use crate::gui::hud::power_hud_icon_atlas::{PowerHudIconAtlasManifest, PowerHudIconId};
use crate::infrastructure::VoltageClass;

use super::build_tool_authority::BuildingArchetypeId;
use super::building_catalog::BuildingFamily;
use super::building_definitions::menu_rows::{MenuItem, MenuPick, MenuRow};
use super::building_definitions::{
    intent_from_archetype, intent_from_definition, BuildingDefinitionRegistry,
};

/// Optional power HUD atlas for utilities picker rows (COD-ART-HUD-ICON-ATLAS-001).
pub struct UtilitiesSubmenuIconUi<'a> {
    pub texture_id: (),
    pub manifest: &'a PowerHudIconAtlasManifest,
    pub idle_tint: crate::gui::UiRgba,
    pub selected_tint: crate::gui::UiRgba,
}

/// Rows for the Utilities (Power) category: lines, generation by kind, grid equipment, dams,
/// water works. Every catalog building with a power role is listed under its own heading.
#[must_use]
pub fn draw_utilities_submenu(registry: &BuildingDefinitionRegistry) -> Vec<MenuRow> {
    let mut rows = vec![MenuRow::Section("Lines".into())];
    for (label, v) in [
        ("Power line - distribution", VoltageClass::Low),
        ("Power line - medium voltage", VoltageClass::Medium),
        ("Power line - high voltage", VoltageClass::High),
    ] {
        rows.push(MenuRow::Item(MenuItem::plain(label, MenuPick::PowerLine(v))));
    }
    let catalog = |keep: &dyn Fn(&super::building_definitions::BuildingDefinition) -> bool| {
        let mut defs: Vec<_> = registry
            .by_id
            .values()
            .filter(|d| !d.id.starts_with("builtin:") && !d.id.starts_with("mock:"))
            .filter(|d| keep(d))
            .collect();
        defs.sort_by(|a, b| a.display_name.cmp(&b.display_name));
        defs
    };
    let kind = |d: &super::building_definitions::BuildingDefinition| d.power_kind.clone().unwrap_or_default();
    let is_dam = |d: &super::building_definitions::BuildingDefinition| d.site_archetype == crate::strategic::SiteArchetype::Dam;
    let is_grid = |d: &super::building_definitions::BuildingDefinition| matches!(kind(d).as_str(), "substation" | "transformer");
    let as_row = |d: &super::building_definitions::BuildingDefinition, archetype: BuildingArchetypeId| {
        MenuRow::Item(MenuItem::building(archetype, intent_from_definition(d), None))
    };

    // Generation: every power-family plant (a hydro powerhouse comes with its dam, below).
    let plants = catalog(&|d| {
        d.family == BuildingFamily::Power && !is_dam(d) && !is_grid(d) && !d.id.contains("hydro")
    });
    if !plants.is_empty() {
        rows.push(MenuRow::Section("Generation".into()));
        rows.extend(plants.into_iter().map(|d| as_row(d, BuildingArchetypeId::PowerPlant)));
    }
    let grid = catalog(&|d| is_grid(d));
    if !grid.is_empty() {
        rows.push(MenuRow::Section("Grid".into()));
        rows.extend(grid.into_iter().map(|d| as_row(d, BuildingArchetypeId::PowerPlant)));
    }
    // Hydraulic works: dams; the '+ powerhouse' ones are the hydro plants.
    let dams = catalog(&|d| is_dam(d));
    if !dams.is_empty() {
        rows.push(MenuRow::Section("Dams and hydro".into()));
        rows.extend(dams.into_iter().map(|d| as_row(d, BuildingArchetypeId::Dam)));
    }
    rows.push(MenuRow::Section("Water".into()));
    rows.push(MenuRow::Item(MenuItem::building(
        BuildingArchetypeId::WaterPlant,
        intent_from_archetype(BuildingArchetypeId::WaterPlant, registry),
        Some("Water works".into()),
    )));
    rows
}

#[must_use]
pub fn utilities_submenu_power_icons_wired() -> bool {
    PowerHudIconId::inventory().len() >= 13
}
