//! Tank rows of the plant card: what each product tank holds, and buttons to give it another
//! product. Reads the contents book; a press becomes a [`TankProductRequest`].

use bevy::prelude::*;

use super::refinery_ops_card::{is_local_site, slot_label};
use crate::ai::faction::LocalPlayerOwner;
use crate::economy::resource_flow::{
    tank_products, CanonicalSlot, CompartmentId, PlantContentsBook, ResourceFlowNode, TankProductRequest,
    TANK_PUMP_PER_SEC,
};
use crate::gui::style::widgets::{
    set_text_if_changed, spawn_button, spawn_note, spawn_section_header, ui_button_fired, UiButton, UiButtonVariant, UiKit, UiTooltip, GAP,
};
use crate::gui::DeprecatedInteraction;
use crate::strategic::ConstructionSite;

const MAX_TANK_ROWS: usize = 8;

/// Holds the tank rows of one site; rebuilt when what they show changes.
#[derive(Component)]
pub struct TankProductRows {
    pub site: Entity,
    pub sig: String,
}

#[derive(Component, Clone)]
pub struct TankProductButton {
    site: Entity,
    instance_id: String,
    product: CanonicalSlot,
}

/// Contents line of one tank, refreshed in place so its buttons are not rebuilt as stock moves.
#[derive(Component)]
pub struct TankRowText {
    site: Entity,
    instance_id: String,
}

struct TankRow {
    id: String,
    line: String,
    holds: CanonicalSlot,
    next: Option<CanonicalSlot>,
}

fn tank_rows(book: &PlantContentsBook, site_id: u64) -> Vec<TankRow> {
    let tanks = book.assigned.iter().filter(|((site, _), _)| *site == site_id);
    tanks
        .map(|((_, id), holds)| {
            let amount = book
                .slots
                .get(&(site_id, holds.clone()))
                .and_then(|b| b.compartments.get(&CompartmentId(id.clone())))
                .copied()
                .unwrap_or(0.0);
            let next = book.changing.get(&(site_id, id.clone())).cloned();
            let mut line = format!("Tank {id}: {} {amount:.0}", slot_label(holds));
            if let Some(next) = &next {
                let secs = (amount / TANK_PUMP_PER_SEC).ceil();
                line.push_str(&format!(", emptying for {} ({secs:.0} s)", slot_label(next)));
            } else if book.breached.contains(&(site_id, id.clone())) {
                line.push_str(", ruptured: repair it to refill");
            }
            TankRow { id: id.clone(), line, holds: holds.clone(), next }
        })
        .collect()
}

pub fn rebuild_tank_product_rows_system(
    mut commands: Commands,
    mut sections: Query<(Entity, &mut TankProductRows)>,
    sites: Query<(&ConstructionSite, &ResourceFlowNode)>,
    book: Option<Res<PlantContentsBook>>,
    owner: Option<Res<LocalPlayerOwner>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let (Some(book), Some(palette), Some(mono)) = (book, style.0, style.1) else {
        return;
    };
    for (entity, mut section) in &mut sections {
        let Ok((site, node)) = sites.get(section.site) else {
            continue;
        };
        let owned = is_local_site(site.owner, owner.as_deref().and_then(|o| o.0));
        let rows = tank_rows(&book, site.site_id);
        let products = if owned { tank_products(node) } else { Vec::new() };
        let shown: Vec<_> = rows.iter().map(|r| (&r.id, &r.holds, &r.next)).collect();
        let sig = format!("{shown:?}{products:?}");
        if section.sig == sig {
            continue;
        }
        section.sig = sig;
        let kit = UiKit::new(&palette, mono.0.clone());
        let site = section.site;
        commands.entity(entity).despawn_related::<Children>().with_children(|col| {
            if !rows.is_empty() {
                spawn_section_header(col, &kit, "TANKS");
            }
            for row in rows.iter().take(MAX_TANK_ROWS) {
                spawn_note(col, &kit, &row.line, false, TankRowText { site, instance_id: row.id.clone() });
                if products.len() < 2 {
                    continue;
                }
                col.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(GAP),
                    row_gap: Val::Px(GAP),
                    ..default()
                })
                .with_children(|line| {
                    for product in &products {
                        let name = slot_label(product);
                        let tip = if *product == row.holds {
                            format!("Keep {name}. Stops a running change.")
                        } else {
                            format!("Pump the tank empty, then fill it with {name}")
                        };
                        spawn_button(
                            line,
                            &kit,
                            &name,
                            UiButton::new(UiButtonVariant::Normal).selected(row.next.as_ref().unwrap_or(&row.holds) == product),
                            (
                                TankProductButton { site, instance_id: row.id.clone(), product: product.clone() },
                                UiTooltip(tip),
                            ),
                        );
                    }
                });
            }
            if rows.len() > MAX_TANK_ROWS {
                spawn_note(col, &kit, &format!("+{} more tanks", rows.len() - MAX_TANK_ROWS), true, ());
            }
        });
    }
}

pub fn refresh_tank_row_text_system(
    mut texts: Query<(&TankRowText, &mut Text)>,
    sites: Query<&ConstructionSite>,
    book: Option<Res<PlantContentsBook>>,
) {
    let Some(book) = book else { return };
    for (row, mut text) in &mut texts {
        let Ok(site) = sites.get(row.site) else { continue };
        if let Some(tank) = tank_rows(&book, site.site_id).into_iter().find(|t| t.id == row.instance_id) {
            set_text_if_changed(&mut text, &tank.line);
        }
    }
}

pub fn tank_product_buttons_system(
    buttons: Query<(&DeprecatedInteraction, &TankProductButton, &UiButton), Changed<DeprecatedInteraction>>,
    mut requests: MessageWriter<TankProductRequest>,
) {
    for (interaction, button, ui) in &buttons {
        if ui_button_fired(interaction, ui) {
            requests.write(TankProductRequest {
                site: button.site,
                instance_id: button.instance_id.clone(),
                product: button.product.clone(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::{canonical_slot_from_tag, SlotBalance};
    use std::collections::BTreeMap;

    #[test]
    fn a_press_asks_for_that_product_once() {
        let mut app = App::new();
        app.add_message::<TankProductRequest>().add_systems(Update, tank_product_buttons_system);
        let site = app.world_mut().spawn_empty().id();
        let product = canonical_slot_from_tag("Gasoline");
        let button = TankProductButton { site, instance_id: "eq009".into(), product: product.clone() };
        app.world_mut().spawn((DeprecatedInteraction::Pressed, button, UiButton::default()));
        app.update();
        app.update();
        let sent: Vec<_> = app.world_mut().resource_mut::<Messages<TankProductRequest>>().drain().collect();
        assert_eq!(sent, [TankProductRequest { site, instance_id: "eq009".into(), product }]);
    }

    #[test]
    fn a_tank_line_names_contents_change_and_damage() {
        let diesel = canonical_slot_from_tag("Diesel");
        let mut book = PlantContentsBook::default();
        book.assigned.insert((7, "eq009".into()), diesel.clone());
        let held = BTreeMap::from([(CompartmentId("eq009".into()), 40.0)]);
        book.slots.insert((7, diesel.clone()), SlotBalance::known(7, 1, diesel, 40.0, held).unwrap());
        let line = |book: &PlantContentsBook| tank_rows(book, 7)[0].line.clone();
        assert_eq!(line(&book), "Tank eq009: Diesel 40");
        book.breached.insert((7, "eq009".into()));
        assert!(line(&book).ends_with("repair it to refill"));
        book.changing.insert((7, "eq009".into()), canonical_slot_from_tag("Gasoline"));
        assert_eq!(line(&book), "Tank eq009: Diesel 40, emptying for Gasoline (40 s)");
        assert!(tank_rows(&book, 8).is_empty(), "other sites keep their own rows");
    }
}
