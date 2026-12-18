//! Industrial building submenu — player-visible roles declared under `industry.*`
//! (`library_subcategory`), grouped by supply chain (row model; Bevy paints it).

use std::collections::BTreeMap;

use super::build_tool_authority::BuildingArchetypeId;
use super::building_definitions::menu_rows::{MenuItem, MenuRow};
use super::building_definitions::{
    intent_from_archetype, intent_from_definition, BuildingDefinition, BuildingDefinitionRegistry,
};

/// Rows for the Industrial category.
#[must_use]
pub fn draw_industrial_submenu(registry: &BuildingDefinitionRegistry) -> Vec<MenuRow> {
    let mut rows = vec![
        MenuRow::Note("Place each supply-chain step separately; power loads sum on the grid.".into()),
        MenuRow::Section("Generic".into()),
    ];
    for archetype in [BuildingArchetypeId::Factory, BuildingArchetypeId::Depot] {
        rows.push(MenuRow::Item(MenuItem::building(
            archetype,
            intent_from_archetype(archetype, registry),
            Some(format!("Generic {archetype:?}")),
        )));
    }

    let mut by_chain: BTreeMap<String, Vec<&BuildingDefinition>> = BTreeMap::new();
    let mut unchained: Vec<&BuildingDefinition> = Vec::new();
    for def in registry.player_defs_in_category("industry") {
        match def.supply_chain.as_ref() {
            Some(chain) => by_chain.entry(chain.clone()).or_default().push(def),
            None => unchained.push(def),
        }
    }
    for defs in by_chain.values_mut() {
        defs.sort_by(|a, b| {
            a.supply_chain_role
                .map(|r| format!("{r:?}"))
                .cmp(&b.supply_chain_role.map(|r| format!("{r:?}")))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
    }
    unchained.sort_by(|a, b| a.display_name.cmp(&b.display_name));

    for (chain, defs) in by_chain {
        rows.push(MenuRow::Section(crate::gui::hud::sim_hud_copy::human_chain_label(&chain)));
        for def in defs {
            rows.push(MenuRow::Item(MenuItem::building(
                BuildingArchetypeId::Factory,
                intent_from_definition(def),
                None,
            )));
        }
    }
    if !unchained.is_empty() {
        rows.push(MenuRow::Section("Other industry".into()));
        for def in unchained {
            rows.push(MenuRow::Item(MenuItem::building(
                BuildingArchetypeId::Factory,
                intent_from_definition(def),
                None,
            )));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::{
        default_buildings_dir, load_building_definitions_from_dir,
    };

    /// Game-loop buildings must be placeable from the Industrial list.
    #[test]
    fn game_loop_industry_buildings_are_listed() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let rows = draw_industrial_submenu(&reg);
        let labels: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                MenuRow::Item(i) => Some(i.label.to_lowercase()),
                _ => None,
            })
            .collect();
        for expect in [
            "oil well",
            "fuel refinery",
            "metal ore mine",
            "steel mill",
            "machinery works",
            "cement kiln",
            "aggregate",
            "uas battery",
            "uas fiber",
            "uas final assembly",
            "missile seeker",
            "missile warhead",
            "missile body",
        ] {
            assert!(
                labels.iter().any(|l| l.contains(expect)),
                "industrial list missing {expect}: {labels:?}"
            );
        }
        // CAT-2: declared placement keeps other categories, dev rows and pilots out.
        for absent in ["sam site", "warehouse", "import terminal", "new building", "copy"] {
            assert!(
                !labels.iter().any(|l| l.contains(absent)),
                "{absent} must not be in the industrial list: {labels:?}"
            );
        }
        let pilot_listed = rows.iter().any(|r| match r {
            MenuRow::Item(i) => matches!(&i.pick, crate::construction::building_definitions::menu_rows::MenuPick::Building(_, p)
                if p.catalog_id.as_deref().is_some_and(|id| id.starts_with("pilot:") || id.starts_with("mock:"))),
            _ => false,
        });
        assert!(!pilot_listed, "pilot or mock rows leaked into the industrial list");
    }
}
