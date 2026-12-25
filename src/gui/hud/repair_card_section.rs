//! Repair line of the site card, for every building and dam that can be repaired: what is lost or how
//! far the repair is, and a button that opens the repair window. It sits right under the card's text,
//! above long sections such as the dam controls. Also reads what each damaged building needs, for
//! [`crate::gui::hud::repair_window`]. Presentation only.

use bevy::prelude::*;

use crate::construction::building_definitions::BuildingDefinitionRegistry;
use crate::construction::corridor_works::WorksMaterial;
use crate::construction::dam_works::DamWorks;
use crate::construction::site_repair::{RepairRate, SiteRepair};
use crate::construction::site_staging::bill_text;
use crate::construction::{lost_tiles, repair_rate, DamBody, SiteColumnIntegrity, SiteRepairBook};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::plugin::{FactionSlot, LogisticsOrdersSnapshotRes};
use crate::economy::shortage_hint::shortage_lines;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::hud::repair_window::RepairWindowButton;
use crate::gui::hud::validation_feedback::site_archetype_operational_name;
use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::strategic::{ConstructionSite, SiteFootprint};

/// The section, for this site, with a repair under way or not (built again when either changes).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct RepairCardSection {
    site: Entity,
    kind: RepairKind,
}

/// Where a damaged building stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepairKind {
    /// The banks of a new dam are still being raised: nothing to repair yet, so no button.
    Earthworks,
    Offer,
    UnderWay,
}

#[derive(Component)]
pub struct RepairCardText;

/// A damaged building of the player.
#[derive(Clone, Debug)]
pub struct RepairView {
    pub site: Entity,
    pub site_id: u64,
    pub kind: RepairKind,
    pub name: String,
    /// One line: the loss, or how far the repair is.
    pub brief: String,
    /// What is lost, the price and the time, or what the repair still waits for.
    pub detail: String,
}

/// Loss below this share of the structure gets no section.
const WORTH_SHOWING_TILES: f32 = 0.01;

fn price(bill: &[WorksMaterial]) -> String {
    bill_text(&bill.iter().map(|m| (m.cargo.clone(), m.needed.ceil() as u32)).collect::<Vec<_>>())
}

fn minutes(secs: f32) -> String {
    if secs < 90.0 { format!("{secs:.0} s") } else { format!("{:.0} min", secs / 60.0) }
}

/// `lost` of `whole` tiles as a percentage, never rounded down to nothing.
fn loss_pct(lost: f32, whole: f32) -> f32 {
    (lost / whole.max(1.0) * 100.0).clamp(1.0, 100.0)
}

/// The damaged parts, e.g. `Structure 12% lost, powerhouse 100% lost`. `house` is the powerhouse's share
/// of the loss in tiles.
fn loss_line(lost: f32, house: f32, tiles: usize, rate: &RepairRate) -> String {
    let mut parts = Vec::new();
    if lost - house > WORTH_SHOWING_TILES {
        parts.push(format!("structure {:.0}% lost", loss_pct(lost - house, tiles as f32)));
    }
    if house > WORTH_SHOWING_TILES {
        parts.push(format!("powerhouse {:.0}% lost", loss_pct(house, rate.powerhouse_tiles)));
    }
    let mut line = parts.join(", ");
    if let Some(first) = line.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    line
}

/// What a repair of `lost` tiles would take.
fn offer_lines(lost: f32, rate: &RepairRate) -> String {
    format!(
        "Repair costs {}\nTrucks bring it, then about {} of work",
        price(&rate.bill(lost)),
        minutes(lost * rate.secs_per_tile),
    )
}

/// How far the earthworks of a new dam are.
fn earthworks_lines(works: &DamWorks) -> String {
    format!(
        "{:.0}% of {:.0} m3 of earth moved\nThe dam holds water, and can be repaired, once this is done",
        (works.progress_01() * 100.0).floor(),
        works.total_m3,
    )
}

/// What is still to come for a repair and what the owner has none of.
fn progress_lines(job: &SiteRepair, none_left: &[String]) -> String {
    let short: Vec<String> = job
        .bill
        .iter()
        .filter(|m| m.delivered < m.needed)
        .map(|m| format!("{} {:.0} of {:.0}", m.cargo, m.delivered, m.needed))
        .collect();
    let here = if short.is_empty() { "All material is here".to_owned() } else { format!("Delivered: {}", short.join(", ")) };
    std::iter::once(here).chain(none_left.iter().cloned()).collect::<Vec<_>>().join("\n")
}

/// The player's damaged buildings.
#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
pub struct RepairSites<'w, 's> {
    book: Res<'w, SiteRepairBook>,
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    stock: Option<Res<'w, LogisticsOrdersSnapshotRes>>,
    sites: Query<
        'w,
        's,
        (
            Entity,
            &'static ConstructionSite,
            &'static SiteFootprint,
            Option<&'static BuildingDefinitionRef>,
            Option<&'static SiteColumnIntegrity>,
            Option<&'static DamBody>,
            Option<&'static DamWorks>,
        ),
    >,
    slots: Query<'w, 's, &'static FactionSlot>,
}

impl RepairSites<'_, '_> {
    /// `None` for a whole building or another side's.
    #[must_use]
    pub fn view(&self, e: Entity) -> Option<RepairView> {
        let (site, row, fp, def, cols, dam, works) = self.sites.get(e).ok()?;
        let owner = self.slots.get(row.owner).map_or(OwnerId::PLAYER, |s| OwnerId(s.0));
        if owner != OwnerId::PLAYER || !row.phase.is_built() {
            return None;
        }
        let registry = self.registry.as_deref();
        let catalog_id = def.map(|d| d.catalog_id.as_str());
        let name = catalog_id
            .and_then(|id| registry?.get(id))
            .map_or_else(|| site_archetype_operational_name(row.archetype).to_owned(), |d| d.display_name.clone());
        let view = |kind, brief: String, detail: String| {
            Some(RepairView { site, site_id: row.site_id, kind, name: name.clone(), brief, detail })
        };
        if let Some(works) = works.filter(|w| !w.done()) {
            return view(RepairKind::Earthworks, earthworks_lines(works), String::new());
        }
        if let Some(job) = self.book.for_site(e) {
            let missing: Vec<(String, f32)> = job.bill.iter().map(|m| (m.cargo.clone(), m.needed - m.delivered)).collect();
            let none_left =
                self.stock.as_ref().map(|s| shortage_lines(&s.0, registry, owner, &missing)).unwrap_or_default();
            let brief = format!("Repair {:.0}% done, {}", (job.progress() * 100.0).floor(), job.state.label());
            return view(RepairKind::UnderWay, brief, progress_lines(job, &none_left));
        }
        let rate = repair_rate(catalog_id, fp.tiles.len(), registry);
        let lost = lost_tiles(cols, dam, &rate);
        if lost <= WORTH_SHOWING_TILES {
            return None;
        }
        let house = dam.map_or(0.0, |d| (1.0 - d.powerhouse_integrity_01.clamp(0.0, 1.0)) * rate.powerhouse_tiles);
        view(RepairKind::Offer, loss_line(lost, house, fp.tiles.len(), &rate), offer_lines(lost, &rate))
    }

    /// Every building with a loss or a repair, in a fixed order.
    #[must_use]
    pub fn all(&self) -> Vec<RepairView> {
        let mut rows: Vec<RepairView> = self
            .sites
            .iter()
            .filter_map(|row| self.view(row.0))
            .filter(|v| v.kind != RepairKind::Earthworks)
            .collect();
        rows.sort_by_key(|v| v.site_id);
        rows
    }
}

/// Spawn / remove / refresh the repair line inside the site card.
pub fn sync_repair_card_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    damaged: RepairSites,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &RepairCardSection)>,
    mut texts: Query<&mut Text, With<RepairCardText>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let view = focus.tracked_entity.and_then(|e| damaged.view(e));
    let want = view.as_ref().map(|v| RepairCardSection { site: v.site, kind: v.kind });
    for (e, s) in &sections {
        if Some(*s) != want {
            commands.entity(e).despawn();
        }
    }
    let (Some(view), Some(section)) = (view, want) else {
        return;
    };
    if sections.iter().any(|(_, s)| *s == section) {
        for mut t in &mut texts {
            if t.0 != view.brief {
                t.0.clone_from(&view.brief);
            }
        }
        return;
    }
    let (Ok(card), (Some(palette), Some(mono))) = (card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    let node = Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(GAP),
        margin: UiRect::top(Val::Px(6.0)),
        ..default()
    };
    let id = commands
        .spawn((section, node))
        .with_children(|sec| {
            spawn_section_header(sec, &kit, if section.kind == RepairKind::Earthworks { "EARTHWORKS" } else { "REPAIR" });
            sec.spawn((RepairCardText, Text::new(view.brief), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
            let (label, variant) = match section.kind {
                RepairKind::Earthworks => return,
                RepairKind::Offer => ("Repair...", UiButtonVariant::Primary),
                RepairKind::UnderWay => ("Show repair...", UiButtonVariant::Normal),
            };
            spawn_button(sec, &kit, label, UiButton::new(variant), RepairWindowButton::Open(section.site));
        })
        .id();
    // Right under the card's text.
    commands.entity(card).insert_children(1, &[id]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_names_each_loss_the_price_and_the_time() {
        let rate = RepairRate { per_tile: [200.0, 80.0, 40.0, 20.0], secs_per_tile: 60.0, powerhouse_tiles: 4.0 };
        assert_eq!(loss_line(2.0, 0.0, 8, &rate), "Structure 25% lost");
        assert_eq!(loss_line(4.0, 4.0, 8, &rate), "Powerhouse 100% lost");
        assert_eq!(loss_line(4.0, 2.0, 8, &rate), "Structure 25% lost, powerhouse 50% lost");
        let text = offer_lines(2.0, &rate);
        assert!(text.contains("400") && text.contains("Concrete"), "{text}");
        assert!(text.contains("2 min"), "{text}");
    }
}
