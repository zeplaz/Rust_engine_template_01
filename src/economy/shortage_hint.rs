//! What to tell the player when a building or road job waits for material their side has run out
//! of: how much is missing and which catalog building makes it. Text for the cards only.

use crate::construction::BuildingDefinitionRegistry;
use crate::economy::facility_inputs::is_supply_input_tag;
use crate::economy::logistics::orders::model::{CargoKind, OwnerId};
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};

/// Names of the build-picker buildings whose catalog row produces `cargo`, sorted.
#[must_use]
pub fn producer_names<'a>(catalog: &'a BuildingDefinitionRegistry, cargo: &str) -> Vec<&'a str> {
    let mut names: Vec<&str> = catalog
        .by_id
        .values()
        .filter(|d| d.is_player_visible() && d.library_subcategory.is_some())
        .filter(|d| d.produces.iter().any(|p| p.eq_ignore_ascii_case(cargo)))
        .map(|d| d.display_name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// No site of `owner` holds `cargo` and no truck of theirs carries it. Material already at a
/// works or building site is spoken for and does not count.
pub(crate) fn none_left(snap: &LogisticsOrdersSnapshot, owner: OwnerId, cargo: &str) -> bool {
    let stored = snap
        .sites
        .iter()
        .filter(|s| s.owner == owner && s.role != SiteRole::Construction)
        .any(|s| s.stock.iter().any(|r| r.cargo == cargo && r.on_hand > 0));
    let carried = snap
        .vehicles
        .iter()
        .any(|v| v.owner == owner && v.load > 0 && v.cargo.as_deref() == Some(cargo));
    !stored && !carried
}

/// One line per `(cargo, units still missing)` the player has none of anywhere. Empty for other
/// sides, and for anything that can still be trucked in from stock.
#[must_use]
pub fn shortage_lines(
    snap: &LogisticsOrdersSnapshot,
    catalog: Option<&BuildingDefinitionRegistry>,
    owner: OwnerId,
    missing: &[(String, f32)],
) -> Vec<String> {
    if owner != OwnerId::PLAYER {
        return Vec::new();
    }
    missing
        .iter()
        .filter(|(cargo, n)| *n > 0.5 && !is_supply_input_tag(cargo) && none_left(snap, owner, cargo))
        .map(|(cargo, n)| {
            let unit = CargoKind::new(cargo.clone()).unit_label();
            let mut line = format!("None of your sites has any {cargo} left: {:.0} {unit} missing.", n.ceil());
            let makers = catalog.map(|c| producer_names(c, cargo)).unwrap_or_default();
            if !makers.is_empty() {
                line.push_str(&format!("\nBuild to make it: {}", makers.join(" or ")));
            }
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::load_building_definitions_from_dir;
    use crate::economy::logistics::orders::model::SiteId;
    use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};

    fn catalog() -> BuildingDefinitionRegistry {
        load_building_definitions_from_dir(&crate::construction::building_definitions::default_buildings_dir())
    }

    fn snap(owner: u8, role: SiteRole, gravel: u32) -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot {
            sites: vec![SiteRow {
                id: SiteId(1),
                name: "s".into(),
                owner: OwnerId(owner),
                role,
                world_xz: [0.0; 2],
                tile: [0; 2],
                stock: vec![StockRow { cargo: "Gravel".into(), unit: "t", on_hand: gravel, reserved_out: 0, inbound: 0 }],
                priority: 8,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn the_catalog_names_the_quarry_for_gravel() {
        assert_eq!(producer_names(&catalog(), "Gravel"), vec!["Aggregate quarry / mine"]);
    }

    #[test]
    fn a_shortage_nobody_can_fill_names_amount_and_maker() {
        let reg = catalog();
        let missing = [("Gravel".to_owned(), 1175.0), ("Labour".to_owned(), 40.0)];
        // Held at a works yard, or by another side: not the player's to send.
        for s in [snap(0, SiteRole::Construction, 90), snap(1, SiteRole::Depot, 90), snap(0, SiteRole::Depot, 0)] {
            let lines = shortage_lines(&s, Some(&reg), OwnerId::PLAYER, &missing);
            assert_eq!(
                lines,
                vec!["None of your sites has any Gravel left: 1175 t missing.\nBuild to make it: Aggregate quarry / mine".to_owned()]
            );
        }
        for role in [SiteRole::Depot, SiteRole::Plant] {
            assert!(shortage_lines(&snap(0, role, 1), Some(&reg), OwnerId::PLAYER, &missing).is_empty(), "{role:?}");
        }
        assert!(shortage_lines(&snap(0, SiteRole::Depot, 0), Some(&reg), OwnerId(1), &missing).is_empty());
    }
}
