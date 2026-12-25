//! Repair section of the site card, for every building and dam that can be repaired: what is lost and
//! what putting it back costs, a button to order it, then how far the repair is and what it still
//! needs. Presentation only: the button asks `construction::site_repair`.

use bevy::prelude::*;

use crate::construction::building_definitions::BuildingDefinitionRegistry;
use crate::construction::corridor_works::WorksMaterial;
use crate::construction::dam_works::DamWorks;
use crate::construction::site_repair::{RepairRate, SiteRepair};
use crate::construction::site_staging::bill_text;
use crate::construction::{lost_tiles, repair_rate, DamBody, SiteColumnIntegrity, SiteRepairBook, SiteRepairQueue};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::plugin::{FactionSlot, LogisticsOrdersSnapshotRes};
use crate::economy::shortage_hint::shortage_lines;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::gui::DeprecatedInteraction;
use crate::strategic::{ConstructionSite, SiteFootprint};

/// The section, for this site, with a repair under way or not (built again when either changes).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct RepairCardSection {
    site: Entity,
    kind: SectionKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SectionKind {
    /// The banks of a new dam are still being raised: nothing to repair yet, so no button.
    Earthworks,
    Offer,
    UnderWay,
}

#[derive(Component)]
pub struct RepairCardText;

#[derive(Component, Clone, Copy)]
pub struct RepairCardButton {
    site: Entity,
    cancel: bool,
}

/// Loss below this share of the structure gets no section.
const WORTH_SHOWING_TILES: f32 = 0.01;

fn price(bill: &[WorksMaterial]) -> String {
    bill_text(&bill.iter().map(|m| (m.cargo.clone(), m.needed.ceil() as u32)).collect::<Vec<_>>())
}

fn minutes(secs: f32) -> String {
    if secs < 90.0 { format!("{secs:.0} s") } else { format!("{:.0} min", secs / 60.0) }
}

/// What a repair of `lost` of `tiles` tiles would take.
fn offer_lines(lost: f32, tiles: usize, rate: &RepairRate) -> String {
    let whole = tiles as f32 + rate.powerhouse_tiles;
    format!(
        "Lost: {:.0}% of the structure\nRepair costs {}\nTrucks bring it, then about {} of work",
        (lost / whole.max(1.0) * 100.0).max(1.0),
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

/// How far a repair is, what is still to come and what the owner has none of.
fn progress_lines(job: &SiteRepair, none_left: &[String]) -> String {
    let short: Vec<String> = job
        .bill
        .iter()
        .filter(|m| m.delivered < m.needed)
        .map(|m| format!("{} {:.0} of {:.0}", m.cargo, m.delivered, m.needed))
        .collect();
    let here = if short.is_empty() { "All material is here".to_owned() } else { format!("Delivered: {}", short.join(", ")) };
    let mut text = format!("Repair: {:.0}% done, {}\n{here}", (job.progress() * 100.0).floor(), job.state.label());
    for l in none_left {
        text.push('\n');
        text.push_str(l);
    }
    text
}

/// The player's focused site: its loss and rate.
#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
pub struct RepairFocus<'w, 's> {
    focus: Res<'w, HudLogisticsFocus>,
    book: Res<'w, SiteRepairBook>,
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    sites: Query<
        'w,
        's,
        (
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

impl RepairFocus<'_, '_> {
    /// The section's key and text; `None` for a whole building or another side's.
    fn section(&self, stock: Option<&LogisticsOrdersSnapshotRes>) -> Option<(RepairCardSection, String)> {
        let e = self.focus.tracked_entity?;
        let (site, fp, def, cols, dam, works) = self.sites.get(e).ok()?;
        let owner = self.slots.get(site.owner).map_or(OwnerId::PLAYER, |s| OwnerId(s.0));
        if owner != OwnerId::PLAYER || !site.phase.is_built() {
            return None;
        }
        if let Some(works) = works.filter(|w| !w.done()) {
            return Some((RepairCardSection { site: e, kind: SectionKind::Earthworks }, earthworks_lines(works)));
        }
        if let Some(job) = self.book.for_site(e) {
            let missing: Vec<(String, f32)> = job.bill.iter().map(|m| (m.cargo.clone(), m.needed - m.delivered)).collect();
            let none_left = stock.map(|s| shortage_lines(&s.0, self.registry.as_deref(), owner, &missing)).unwrap_or_default();
            return Some((RepairCardSection { site: e, kind: SectionKind::UnderWay }, progress_lines(job, &none_left)));
        }
        let rate = repair_rate(def.map(|d| d.catalog_id.as_str()), fp.tiles.len(), self.registry.as_deref());
        let lost = lost_tiles(cols, dam, &rate);
        (lost > WORTH_SHOWING_TILES)
            .then(|| (RepairCardSection { site: e, kind: SectionKind::Offer }, offer_lines(lost, fp.tiles.len(), &rate)))
    }
}

/// Spawn / remove / refresh the repair section inside the site card.
pub fn sync_repair_card_section_system(
    mut commands: Commands,
    focus: RepairFocus,
    stock: Option<Res<LogisticsOrdersSnapshotRes>>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &RepairCardSection)>,
    mut texts: Query<&mut Text, With<RepairCardText>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let want = focus.section(stock.as_deref());
    for (e, s) in &sections {
        if Some(*s) != want.as_ref().map(|w| w.0) {
            commands.entity(e).despawn();
        }
    }
    let Some((section, body)) = want else {
        return;
    };
    if sections.iter().any(|(_, s)| *s == section) {
        for mut t in &mut texts {
            if t.0 != body {
                t.0.clone_from(&body);
            }
        }
        return;
    }
    let (Ok(card), (Some(palette), Some(mono))) = (card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| {
        root.spawn((
            section,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|sec| {
            let title = if section.kind == SectionKind::Earthworks { "EARTHWORKS" } else { "REPAIR" };
            spawn_section_header(sec, &kit, title);
            sec.spawn((RepairCardText, Text::new(body), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
            let (label, cancel) = match section.kind {
                SectionKind::Earthworks => return,
                SectionKind::Offer => ("Repair", false),
                SectionKind::UnderWay => ("Stop repair", true),
            };
            let button = RepairCardButton { site: section.site, cancel };
            spawn_button(sec, &kit, label, UiButton::new(UiButtonVariant::Normal), button);
        });
    });
}

/// "Repair" / "Stop repair": asks the repair owner.
pub fn repair_card_button_system(
    buttons: Query<(&DeprecatedInteraction, &RepairCardButton), Changed<DeprecatedInteraction>>,
    queue: Option<ResMut<SiteRepairQueue>>,
) {
    let Some(mut queue) = queue else { return };
    let pressed = buttons.iter().find(|(i, _)| **i == DeprecatedInteraction::Pressed);
    if let Some((_, b)) = pressed {
        if b.cancel {
            queue.cancel.push(b.site);
        } else {
            queue.enqueue(b.site);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_offer_matches_the_bill_only_after_the_player_orders_repair() {
        use crate::construction::site_repair::order_site_repairs_system;
        use crate::strategic::{LayerType, SiteArchetype, SiteConstructionPhase};
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<SiteRepairBook>();
        world.init_resource::<SiteRepairQueue>();
        let site = world
            .spawn((
                ConstructionSite {
                    site_id: 7,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles: vec![IVec2::ZERO, IVec2::X], layer: LayerType::Surface },
                SiteColumnIntegrity { columns: vec![1.0, 0.5] },
            ))
            .id();
        world.insert_resource(HudLogisticsFocus { tracked_entity: Some(site) });
        let card = |focus: RepairFocus| focus.section(None).expect("focused damaged factory");
        let (section, offer) = world.run_system_once(card).unwrap();
        assert_eq!(section.kind, SectionKind::Offer);
        assert!(offer.contains("Lost: 25%"), "{offer}");
        world.run_system_once(order_site_repairs_system).unwrap();
        assert!(world.resource::<SiteRepairBook>().for_site(site).is_none());

        world.spawn((DeprecatedInteraction::Pressed, RepairCardButton { site: section.site, cancel: false }));
        world.run_system_once(repair_card_button_system).unwrap();
        assert!(world.resource::<SiteRepairBook>().for_site(site).is_none());
        world.run_system_once(order_site_repairs_system).unwrap();
        let job = world.resource::<SiteRepairBook>().for_site(site).unwrap();
        assert_eq!(job.planned, 0.5);
        assert!(!job.bill.is_empty());
        assert!(offer.contains(&format!("Repair costs {}\n", price(&job.bill))), "{offer}");
        assert_eq!(world.run_system_once(card).unwrap().0.kind, SectionKind::UnderWay);
    }

    #[test]
    fn the_offer_names_the_loss_the_price_and_the_time() {
        let rate = RepairRate { per_tile: [200.0, 80.0, 40.0, 20.0], secs_per_tile: 60.0, powerhouse_tiles: 0.0 };
        let text = offer_lines(2.0, 8, &rate);
        assert!(text.contains("Lost: 25%"), "{text}");
        assert!(text.contains("400") && text.contains("Concrete"), "{text}");
        assert!(text.contains("2 min"), "{text}");
    }
}
