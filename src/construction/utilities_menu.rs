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

/// Rows for the Utilities category: power lines, then plants / catalog nodes.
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
    rows.push(MenuRow::Section("Nodes".into()));
    for archetype in [BuildingArchetypeId::PowerPlant, BuildingArchetypeId::WaterPlant] {
        rows.push(MenuRow::Item(MenuItem::building(
            archetype,
            intent_from_archetype(archetype, registry),
            Some(format!("Generic {archetype:?}")),
        )));
    }
    // Hydraulic works — separate from generation (dam ≠ power plant).
    rows.push(MenuRow::Section("Hydraulic works".into()));
    rows.push(MenuRow::Item(MenuItem::building(
        BuildingArchetypeId::Dam,
        intent_from_archetype(BuildingArchetypeId::Dam, registry),
        Some("Embankment / gravity / weir. Pick a '+ powerhouse' dam for hydro power".into()),
    )));
    let mut dam_defs: Vec<_> = registry
        .ids_by_family(BuildingFamily::Civic)
        .into_iter()
        .filter(|id| !id.starts_with("builtin:") && !id.starts_with("mock:"))
        .filter_map(|id| registry.get(id))
        .filter(|d| d.site_archetype == crate::strategic::SiteArchetype::Dam)
        .collect();
    dam_defs.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    for def in dam_defs {
        rows.push(MenuRow::Item(MenuItem::building(
            BuildingArchetypeId::Dam,
            intent_from_definition(def),
            None,
        )));
    }
    let mut defs: Vec<_> = registry
        .ids_by_family(BuildingFamily::Power)
        .into_iter()
        .filter(|id| !id.starts_with("builtin:") && !id.starts_with("mock:"))
        // A hydro powerhouse is part of its dam (the '+ powerhouse' dams above), not a standalone
        // plant: on its own it has no head and no turbines.
        .filter(|id| !id.contains("hydro"))
        .filter_map(|id| registry.get(id))
        .collect();
    defs.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    for def in defs {
        let archetype = match def.site_archetype {
            crate::strategic::SiteArchetype::PowerPlant => BuildingArchetypeId::PowerPlant,
            _ => BuildingArchetypeId::WaterPlant,
        };
        rows.push(MenuRow::Item(MenuItem::building(
            archetype,
            intent_from_definition(def),
            None,
        )));
    }
    rows
}

#[must_use]
pub fn utilities_submenu_power_icons_wired() -> bool {
    PowerHudIconId::inventory().len() >= 13
}
