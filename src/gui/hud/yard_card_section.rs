//! Yard section of the site card. A freight yard (RD-7): its trains (busy / idle / held at a
//! signal), its stock of train materials and a "Build train" button (one order request; the order
//! sim debits the materials or rejects). A depot's truck yard (TY-1): bays in use of its capacity,
//! trucks waiting over capacity, size. A road works drop-off yard: the lines it serves and what they
//! still need. Presentation only.

use bevy::prelude::*;

use crate::construction::corridor_works::{merged_bill, CorridorWorksBook, CorridorWorksSite};
use crate::economy::logistics::orders::model::{CargoKind, SiteId};
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::gui::DeprecatedInteraction;

#[derive(Component)]
pub struct YardCardSection(pub SiteId);

#[derive(Component)]
pub struct YardCardText;

#[derive(Component)]
pub struct YardBuildTrainButton;

/// Which yard the focused site has: a rail freight yard, or a depot's truck yard (its capacity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum YardKind {
    Freight,
    Trucks { capacity: usize },
    Works(CorridorWorksSite),
}

/// Focused site's ids, the depot truck yard it may have, and the truck lots that park for yards
/// they touch (TY-4).
#[derive(bevy::ecs::system::SystemParam)]
pub struct YardIds<'w, 's> {
    ids: Query<
        'w,
        's,
        (
            &'static LogisticsOrderSiteId,
            Option<&'static crate::construction::site_staging::DepotYard>,
            Option<&'static CorridorWorksSite>,
        ),
        Without<crate::construction::site_staging::TruckLot>,
    >,
    lots: Query<'w, 's, &'static crate::construction::site_staging::DepotYard, With<crate::construction::site_staging::TruckLot>>,
    works: Option<Res<'w, CorridorWorksBook>>,
}

/// The focused site's order-sim id and yard kind, when it is a freight yard or has a truck yard
/// (capacity: its bays plus those of lots touching it).
fn focused_yard(focus: &HudLogisticsFocus, ids: &YardIds, snap: &LogisticsOrdersSnapshot) -> Option<(SiteId, YardKind)> {
    let (id, lot, works) = ids.ids.get(focus.tracked_entity?).ok()?;
    let site = snap.site(id.0)?;
    if let Some(works) = works {
        return Some((site.id, YardKind::Works(*works)));
    }
    match (site.role, lot) {
        (SiteRole::Yard, _) => Some((site.id, YardKind::Freight)),
        (SiteRole::Depot, Some(lot)) => Some((
            site.id,
            YardKind::Trucks { capacity: crate::construction::site_staging::site_bays(lot, ids.lots.iter()).len() },
        )),
        _ => None,
    }
}

/// Truck yard readout: bays in use of capacity, trucks waiting over it, trucks out on the road.
#[must_use]
pub fn truck_yard_lines(snap: &LogisticsOrdersSnapshot, depot: SiteId, capacity: usize) -> String {
    let road = || snap.vehicles.iter().filter(|v| !v.rail);
    let parked = road().filter(|v| v.at == depot && matches!(v.phase, "idle" | "loading" | "unloading")).count();
    let out = road().filter(|v| (v.from == depot || v.to == depot) && !matches!(v.phase, "idle" | "loading" | "unloading")).count();
    let site = snap.site(depot);
    let mut stock: Vec<_> = site.map(|s| s.stock.iter().filter(|r| r.on_hand > 0).collect()).unwrap_or_default();
    stock.sort_by(|a, b| b.on_hand.cmp(&a.on_hand).then(a.cargo.cmp(&b.cargo)));
    let stored = if stock.is_empty() {
        "Storage: empty".to_owned()
    } else {
        let rows: Vec<String> = stock.iter().map(|r| format!("  {:<12} {:>6} {}", r.cargo, r.on_hand, r.unit)).collect();
        format!("Storage ({} kinds):\n{}", stock.len(), rows.join("\n"))
    };
    format!(
        "Yard of: {}\nBays: {} / {} in use ({} free)\nWaiting for a bay: {}\nTrucks out on the road: {}\n{}",
        site.map_or("?", |s| s.name.as_str()),
        parked.min(capacity),
        capacity,
        capacity.saturating_sub(parked),
        parked.saturating_sub(capacity),
        out,
        stored
    )
}

/// Road works yard readout: each line it serves with its delivered share, what is still short, and
/// the trucks heading there.
#[must_use]
pub fn works_yard_lines(book: &CorridorWorksBook, yard: CorridorWorksSite, snap: &LogisticsOrdersSnapshot, id: SiteId) -> String {
    let lines: Vec<String> = book
        .open_at(yard)
        .map(|w| format!("  {:<14} {:>5.0} m  {:>3.0}% supplied", w.what, w.length_m, (w.delivered_ratio() * 100.0).floor()))
        .collect();
    let short: Vec<String> = merged_bill(None, book.open_at(yard))
        .iter()
        .filter(|m| m.delivered < m.needed)
        .map(|m| format!("  {:<12} {:>5.0} of {:.0}", m.cargo, m.delivered, m.needed))
        .collect();
    let coming = snap.vehicles.iter().filter(|v| v.to == id && v.at != id).count();
    format!(
        "Building ({}):\n{}\nStill short, delivered so far:\n{}\nTrucks on the way: {coming}\nCleared away when these lines are supplied",
        lines.len(),
        lines.join("\n"),
        if short.is_empty() { "  nothing".to_owned() } else { short.join("\n") },
    )
}

/// Yard readout lines.
#[must_use]
pub fn yard_lines(snap: &LogisticsOrdersSnapshot, yard: SiteId) -> String {
    let rail = &crate::infrastructure::road_tier_table().rail;
    let trains: Vec<_> = snap.vehicles.iter().filter(|v| v.rail && (v.at == yard || v.from == yard || v.to == yard)).collect();
    let busy = trains.iter().filter(|v| v.order.is_some()).count();
    let stock = |tag: &str| snap.site(yard).and_then(|s| s.stock.iter().find(|r| r.cargo == tag)).map_or(0, |r| r.on_hand);
    let cost = rail.train_cost();
    let cost_txt = cost.iter().map(|(t, n)| format!("{n} {t}")).collect::<Vec<_>>().join(" + ");
    format!(
        "Trains here: {} ({} busy)\nStock: {} Steel · {} Machinery\nA new train ({} wagons): {}",
        trains.len(),
        busy,
        stock("Steel"),
        stock("Machinery"),
        rail.build_wagons,
        cost_txt
    )
}

/// Spawn / remove / refresh the yard section inside the site card.
#[allow(clippy::too_many_arguments)]
pub fn sync_yard_card_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    ids: YardIds,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &YardCardSection)>,
    mut texts: Query<&mut Text, With<YardCardText>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let focused = focused_yard(&focus, &ids, &snapshot.0);
    for (e, s) in &sections {
        if Some(s.0) != focused.map(|f| f.0) {
            commands.entity(e).despawn();
        }
    }
    let Some((yard, kind)) = focused else {
        return;
    };
    let body = match kind {
        YardKind::Freight => yard_lines(&snapshot.0, yard),
        YardKind::Trucks { capacity } => truck_yard_lines(&snapshot.0, yard, capacity),
        YardKind::Works(site) => {
            ids.works.as_deref().map(|book| works_yard_lines(book, site, &snapshot.0, yard)).unwrap_or_default()
        }
    };
    if sections.iter().any(|(_, s)| s.0 == yard) {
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
            YardCardSection(yard),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|sec| {
            let header = match kind {
                YardKind::Freight => "FREIGHT YARD",
                YardKind::Trucks { .. } => "TRUCK YARD",
                YardKind::Works(_) => "ROAD WORKS YARD",
            };
            spawn_section_header(sec, &kit, header);
            sec.spawn((YardCardText, Text::new(body), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
            if kind == YardKind::Freight {
                spawn_button(sec, &kit, "Build train", UiButton::new(UiButtonVariant::Normal), YardBuildTrainButton);
            }
        });
    });
}

/// "Build train": one order request for the focused yard (the order sim checks the materials).
pub fn yard_build_train_button_system(
    buttons: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<YardBuildTrainButton>)>,
    sections: Query<&YardCardSection>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    if !buttons.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    let (Some(snapshot), Ok(section)) = (snapshot, sections.single()) else {
        return;
    };
    let Some(owner) = snapshot.0.site(section.0).map(|s| s.owner) else {
        return;
    };
    let rail = &crate::infrastructure::road_tier_table().rail;
    requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuildTrain {
        owner,
        home: section.0,
        wagons: rail.build_wagons,
        wagon_capacity: rail.wagon_capacity,
        speed_mps: rail.speed_mps(),
        cost: rail.train_cost().into_iter().map(|(t, n)| (CargoKind::new(t), n)).collect(),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yard_section_systems_have_disjoint_queries() {
        use crate::gui::style::widgets::test_support::init_ok;
        init_ok(sync_yard_card_section_system);
        init_ok(yard_build_train_button_system);
    }
}
