//! Yard section of the site card. A freight yard (RD-7): its trains (busy / idle / held at a
//! signal), its stock of train materials and a "Build train" button (one order request; the order
//! sim debits the materials or rejects). A depot's truck yard (TY-1): bays in use of its capacity,
//! trucks still waiting to arrive, a word when no bay is free for another, its surface with a button to pave it, and a button per free side to
//! extend it (pointing at one shows the ground it takes). A road works drop-off yard: the lines it serves and what they
//! still need. Presentation only.

use bevy::prelude::*;

use crate::construction::corridor_works::{merged_bill, CorridorWorksBook, CorridorWorksSite};
use crate::construction::lots::{YardExtension, YardExtensions};
use crate::construction::BuildingDefinitionRegistry;
use crate::construction::site_staging::{
    bill_text, boxes_touch, pave_bill, yard_box, DepotYard, LotPlan, LotPlanQueue, TruckLot, YardTier,
};
use crate::economy::logistics::orders::model::{CargoKind, OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::economy::shortage_hint::shortage_lines;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::gui::DeprecatedInteraction;

#[derive(Component)]
pub struct YardCardSection(pub SiteId);

#[derive(Component)]
pub struct YardCardText;

#[derive(Component)]
pub struct YardBuildTrainButton;

/// The one lot order the card offers now; its button sends it. Kept on the section, which is built
/// again when the offer changes.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub enum YardOffer {
    #[default]
    None,
    /// Pave these gravel yards (the depot's own and the lots it parks in).
    Pave(Vec<LotPlan>),
    /// Call off these waiting lots or pavings (works ids).
    Cancel { ids: Vec<u32>, paving: bool },
}

impl YardOffer {
    /// Button text, price included.
    fn label(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Pave(plans) => Some(format!("Pave yard: {}", bill_text(&pave_price(plans)))),
            Self::Cancel { paving: true, .. } => Some("Cancel paving".to_owned()),
            Self::Cancel { paving: false, .. } => Some("Cancel lot".to_owned()),
        }
    }
}

/// What paving `plans` costs together.
fn pave_price(plans: &[LotPlan]) -> Vec<(String, u32)> {
    pave_bill(plans.iter().map(LotPlan::tile_count).sum())
}

#[derive(Component)]
pub struct YardOfferButton;

/// Sides the section shows buttons for; the section is built again when they change.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct YardExtendOffers(Vec<YardExtension>);

/// Extends the yard by this strip.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct YardExtendButton(LotPlan);

fn extend_label(e: &YardExtension) -> String {
    format!("Extend {}: +{} bays, {}", e.side, e.extra_bays, bill_text(&e.bill))
}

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
            Option<&'static DepotYard>,
            Option<&'static CorridorWorksSite>,
            Option<&'static YardTier>,
        ),
        Without<TruckLot>,
    >,
    lots: Query<'w, 's, (&'static TruckLot, &'static DepotYard, Option<&'static YardTier>)>,
    works: Option<Res<'w, CorridorWorksBook>>,
    catalog: Option<Res<'w, BuildingDefinitionRegistry>>,
    plans: Option<Res<'w, LotPlanQueue>>,
    extensions: Option<Res<'w, YardExtensions>>,
    orders: Option<Res<'w, LogisticsOrderSimRes>>,
}

/// What the player may order for the focused yard: nothing for another side's.
fn yard_offer(focus: &HudLogisticsFocus, ids: &YardIds, snap: &LogisticsOrdersSnapshot) -> YardOffer {
    let (Some(plans), Some((id, yard, works, tier))) =
        (ids.plans.as_deref(), focus.tracked_entity.and_then(|e| ids.ids.get(e).ok()))
    else {
        return YardOffer::None;
    };
    let Some(site) = snap.site(id.0).filter(|s| s.owner == OwnerId::PLAYER) else {
        return YardOffer::None;
    };
    if let Some(works) = works {
        let mut open = plans.waiting.iter().filter(|w| !w.closing && w.owner() == works.owner && w.anchor() == works.anchor);
        return open
            .next()
            .map_or(YardOffer::None, |w| YardOffer::Cancel { ids: vec![w.works_id], paving: w.upgrade });
    }
    let (SiteRole::Depot, Some(yard)) = (site.role, yard) else {
        return YardOffer::None;
    };
    let touching = ids
        .lots
        .iter()
        .filter(|(lot, l, _)| lot.owner_slot == site.owner.0 && boxes_touch((yard.lo, yard.hi), (l.lo, l.hi)))
        .map(|(_, l, t)| (yard_box(l), t));
    let mut yards: Vec<_> = std::iter::once((yard_box(yard), tier)).chain(touching).collect();
    yards.sort_by_key(|((lo, hi), _)| (lo.x, lo.y, hi.x, hi.y));
    let under_way: Vec<u32> = plans
        .waiting
        .iter()
        .filter(|w| w.upgrade && !w.closing && yards.iter().any(|(b, _)| *b == (w.plan.lo, w.plan.hi)))
        .map(|w| w.works_id)
        .collect();
    if !under_way.is_empty() {
        return YardOffer::Cancel { ids: under_way, paving: true };
    }
    let gravel: Vec<LotPlan> = yards
        .iter()
        .filter(|(b, t)| t.copied().unwrap_or_default() == YardTier::Gravel && !plans.paving(*b))
        .map(|((lo, hi), _)| LotPlan { lo: *lo, hi: *hi, owner_slot: site.owner.0 })
        .collect();
    if gravel.is_empty() { YardOffer::None } else { YardOffer::Pave(gravel) }
}

/// Free sides the player may extend the focused truck yard to, and what to say when there are none.
fn extend_offer(focus: &HudLogisticsFocus, ids: &YardIds, snap: &LogisticsOrdersSnapshot) -> (YardExtendOffers, String) {
    let shown = player_truck_yard(focus, ids, snap).and_then(|e| Some((e, yard_box(ids.ids.get(e).ok()?.1?))));
    let (Some((e, at)), Some(plans)) = (shown, ids.plans.as_deref()) else {
        return Default::default();
    };
    let coming = plans.waiting.iter().find(|w| !w.upgrade && crate::construction::site_staging::grown_box(at, &w.plan).is_some());
    if let Some(w) = coming {
        let row = ids.works.as_deref().and_then(|b| b.works.get(&w.works_id));
        let here = row.map_or(0.0, |r| r.delivered_ratio()) * 100.0;
        return (YardExtendOffers::default(), format!("\nExtension: {:.0}% of the material is here", here.floor()));
    }
    let sides = ids.extensions.as_deref().map(|x| x.of(e).to_vec()).unwrap_or_default();
    let line = if sides.is_empty() { "" } else { "\nExtend: laid once trucked in from your stock" };
    (YardExtendOffers(sides), line.to_owned())
}

/// The focused site when it is a depot of the player with a truck yard.
fn player_truck_yard(focus: &HudLogisticsFocus, ids: &YardIds, snap: &LogisticsOrdersSnapshot) -> Option<Entity> {
    let e = focus.tracked_entity?;
    let (id, yard, ..) = ids.ids.get(e).ok()?;
    let site = snap.site(id.0)?;
    (yard.is_some() && site.role == SiteRole::Depot && site.owner == OwnerId::PLAYER).then_some(e)
}

/// Tells the lot domain which yard's sides to look up and which strip the player points at.
pub fn ask_yard_extensions_system(
    focus: Res<HudLogisticsFocus>,
    ids: YardFocusIds,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    buttons: Query<(&DeprecatedInteraction, &YardExtendButton)>,
    offers: Option<ResMut<YardExtensions>>,
) {
    let (Some(snapshot), Some(mut offers)) = (snapshot, offers) else {
        return;
    };
    let yard = focus.tracked_entity.filter(|e| {
        ids.ids.get(*e).ok().and_then(|id| snapshot.0.site(id.0)).is_some_and(|s| s.role == SiteRole::Depot && s.owner == OwnerId::PLAYER)
    });
    let hovered = buttons.iter().find(|(i, _)| **i != DeprecatedInteraction::None).map(|(_, b)| b.0);
    if offers.yard != yard || offers.hovered != hovered {
        offers.yard = yard;
        offers.hovered = hovered;
    }
}

/// Order-sim ids of sites that have a truck yard of their own.
#[derive(bevy::ecs::system::SystemParam)]
pub struct YardFocusIds<'w, 's> {
    ids: Query<'w, 's, &'static LogisticsOrderSiteId, (With<DepotYard>, Without<TruckLot>)>,
}

/// "Extend": hands the strip to the yard owner's queue, which checks it again.
pub fn yard_extend_button_system(
    buttons: Query<(&DeprecatedInteraction, &YardExtendButton), Changed<DeprecatedInteraction>>,
    plans: Option<ResMut<LotPlanQueue>>,
) {
    let Some(mut plans) = plans else { return };
    let pressed = buttons.iter().find(|(i, _)| **i == DeprecatedInteraction::Pressed);
    if let Some((_, button)) = pressed {
        plans.pending.push(button.0);
    }
}

/// Surface of a depot's yard and what the offered order costs and gives, or how far it has come.
fn surface_lines(tier: YardTier, offer: &YardOffer, works: Option<&CorridorWorksBook>) -> String {
    let now = format!("Surface: {}", tier.label());
    match offer {
        YardOffer::Pave(plans) => format!(
            "{now}\nPaving {} tiles costs {}\nGives: {}\nThe yard stays in use meanwhile",
            plans.iter().map(LotPlan::tile_count).sum::<u32>(),
            bill_text(&pave_price(plans)),
            YardTier::Paved.gives(),
        ),
        YardOffer::Cancel { ids, paving: true } => {
            let here = ids
                .iter()
                .filter_map(|id| works?.works.get(id))
                .map(|w| w.delivered_ratio())
                .fold(1.0_f32, f32::min);
            format!("{now}\nPaving: {:.0}% of the material is here", (here * 100.0).floor())
        }
        _ => now,
    }
}

/// The focused site's order-sim id and yard kind, when it is a freight yard or has a truck yard
/// (capacity: its bays plus those of lots touching it).
fn focused_yard(focus: &HudLogisticsFocus, ids: &YardIds, snap: &LogisticsOrdersSnapshot) -> Option<(SiteId, YardKind)> {
    let (id, lot, works, _) = ids.ids.get(focus.tracked_entity?).ok()?;
    let site = snap.site(id.0)?;
    if let Some(works) = works {
        return Some((site.id, YardKind::Works(*works)));
    }
    match (site.role, lot) {
        (SiteRole::Yard, _) => Some((site.id, YardKind::Freight)),
        (SiteRole::Depot, Some(lot)) => Some((
            site.id,
            YardKind::Trucks { capacity: crate::construction::site_staging::site_bays(lot, ids.lots.iter().map(|(_, y, _)| y)).len() },
        )),
        _ => None,
    }
}

/// The yard's trucks against its bays: `based` trucks belong here (parked or on the road) and
/// `waiting` have not arrived. The depot builds no truck once they fill the bays.
#[must_use]
pub fn yard_fleet_lines(based: usize, waiting: u32, capacity: usize) -> String {
    let claimed = based + waiting as usize;
    let mut text = format!("Trucks of this yard: {based}, bays: {capacity}");
    if waiting > 0 {
        text += &format!("\nWaiting outside for a bay: {waiting}");
    }
    if claimed >= capacity {
        text += "\nNo bay is free, so no more trucks are built here.\nExtend the yard or lay a truck lot against it for room.";
    } else {
        text += &format!("\nBays free for more trucks: {}", capacity - claimed);
    }
    text
}

/// Truck yard readout: the fleet against the bays, trucks parked and out on the road, storage.
#[must_use]
pub fn truck_yard_lines(snap: &LogisticsOrdersSnapshot, depot: SiteId, fleet: &str) -> String {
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
        "Yard of: {}\n{fleet}\nStanding in the yard now: {parked}\nOut on the road: {}\n{}",
        site.map_or("?", |s| s.name.as_str()),
        out,
        stored
    )
}

/// Road works yard readout: each line it serves with its delivered share, what is still short (and
/// what the player has none of anywhere), and the trucks heading there.
#[must_use]
pub fn works_yard_lines(
    book: &CorridorWorksBook,
    yard: CorridorWorksSite,
    snap: &LogisticsOrdersSnapshot,
    id: SiteId,
    catalog: Option<&BuildingDefinitionRegistry>,
) -> String {
    let lines: Vec<String> = book
        .open_at(yard)
        .map(|w| format!("  {:<14} {:>5.0} m  {:>3.0}% supplied", w.what, w.length_m, (w.delivered_ratio() * 100.0).floor()))
        .collect();
    let bill = merged_bill(None, book.open_at(yard));
    let missing: Vec<(String, f32)> = bill.iter().map(|m| (m.cargo.clone(), m.needed - m.delivered)).collect();
    let none_left: String = shortage_lines(snap, catalog, yard.owner, &missing).iter().map(|l| format!("\n{l}")).collect();
    let short: Vec<String> = bill
        .iter()
        .filter(|m| m.delivered < m.needed)
        .map(|m| format!("  {:<12} {:>5.0} of {:.0}", m.cargo, m.delivered, m.needed))
        .collect();
    let is_lot = book.open_at(yard).any(|w| crate::construction::site_staging::is_lot_works(w.segment_id));
    let ending = if is_lot { "Done when all of it is here" } else { "Cleared away when these lines are supplied" };
    let coming = snap.vehicles.iter().filter(|v| v.to == id && v.at != id).count();
    format!(
        "Building ({}):\n{}\nStill short, delivered so far:\n{}\nTrucks on the way: {coming}\n{ending}{none_left}",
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
    sections: Query<(Entity, &YardCardSection, &YardOffer, &YardExtendOffers)>,
    mut texts: Query<&mut Text, With<YardCardText>>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let focused = focused_yard(&focus, &ids, &snapshot.0);
    let offer = yard_offer(&focus, &ids, &snapshot.0);
    let (extend, extend_line) = extend_offer(&focus, &ids, &snapshot.0);
    for (e, s, shown, sides) in &sections {
        if Some(s.0) != focused.map(|f| f.0) || *shown != offer || *sides != extend {
            commands.entity(e).despawn();
        }
    }
    let Some((yard, kind)) = focused else {
        return;
    };
    let body = match kind {
        YardKind::Freight => yard_lines(&snapshot.0, yard),
        YardKind::Trucks { capacity } => {
            let tier = focus.tracked_entity.and_then(|e| ids.ids.get(e).ok()?.3.copied()).unwrap_or_default();
            let (based, waiting) = ids
                .orders
                .as_deref()
                .map_or((0, 0), |o| (o.sim.trucks_based_at(yard), o.sim.trucks_waiting_at(yard)));
            format!(
                "{}\n{}{extend_line}",
                truck_yard_lines(&snapshot.0, yard, &yard_fleet_lines(based, waiting, capacity)),
                surface_lines(tier, &offer, ids.works.as_deref())
            )
        }
        YardKind::Works(site) => {
            ids.works.as_deref().map(|book| works_yard_lines(book, site, &snapshot.0, yard, ids.catalog.as_deref())).unwrap_or_default()
        }
    };
    if sections.iter().any(|(_, s, shown, sides)| s.0 == yard && *shown == offer && *sides == extend) {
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
            offer.clone(),
            extend.clone(),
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
                YardKind::Works(_) if matches!(offer, YardOffer::Cancel { .. }) => "TRUCK LOT WORKS",
                YardKind::Works(_) => "ROAD WORKS YARD",
            };
            spawn_section_header(sec, &kit, header);
            sec.spawn((YardCardText, Text::new(body), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
            if kind == YardKind::Freight {
                spawn_button(sec, &kit, "Build train", UiButton::new(UiButtonVariant::Normal), YardBuildTrainButton);
            }
            if let Some(label) = offer.label() {
                spawn_button(sec, &kit, &label, UiButton::new(UiButtonVariant::Normal), YardOfferButton);
            }
            for e in &extend.0 {
                spawn_button(sec, &kit, &extend_label(e), UiButton::new(UiButtonVariant::Normal), YardExtendButton(e.plan));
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

/// "Pave yard" / "Cancel": hands the shown order to the yard owner's queue.
pub fn yard_offer_button_system(
    buttons: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<YardOfferButton>)>,
    sections: Query<&YardOffer>,
    plans: Option<ResMut<LotPlanQueue>>,
) {
    if !buttons.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    let (Some(mut plans), Ok(offer)) = (plans, sections.single()) else {
        return;
    };
    match offer {
        YardOffer::None => {}
        YardOffer::Pave(yards) => plans.upgrades.extend(yards.iter().copied()),
        YardOffer::Cancel { ids, .. } => plans.cancels.extend(ids.iter().copied()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_works_yard_says_what_nobody_has_and_who_makes_it() {
        use crate::construction::corridor_works::{CorridorWorks, WorksMaterial};
        use crate::economy::logistics::orders::snapshot::SiteRow;
        let at = Vec2::new(10.0, 0.0);
        let mut book = CorridorWorksBook::default();
        book.works.insert(1, CorridorWorks {
            segment_id: 7,
            owner: OwnerId::PLAYER,
            what: "Gravel road".into(),
            mid: at,
            yard: at,
            other_bank: None,
            length_m: 100.0,
            bill: vec![WorksMaterial { cargo: "Gravel".into(), needed: 60.0, delivered: 0.0 }],
            last_source: None,
            site: None,
            closed: false,
        });
        let snap = LogisticsOrdersSnapshot {
            sites: vec![SiteRow {
                id: SiteId(1),
                name: "yard".into(),
                owner: OwnerId::PLAYER,
                role: SiteRole::Construction,
                world_xz: [0.0; 2],
                tile: [0; 2],
                stock: Vec::new(),
                priority: 8,
            }],
            ..Default::default()
        };
        let catalog = crate::construction::building_definitions::load_building_definitions_from_dir(
            &crate::construction::building_definitions::default_buildings_dir(),
        );
        let yard = CorridorWorksSite { owner: OwnerId::PLAYER, anchor: at };
        let text = works_yard_lines(&book, yard, &snap, SiteId(1), Some(&catalog));
        assert!(text.contains("any Gravel left: 60 t missing"), "{text}");
        assert!(text.contains("Aggregate quarry / mine"), "{text}");
    }

    #[test]
    fn the_card_says_when_a_full_yard_stops_new_trucks() {
        let full = yard_fleet_lines(63, 0, 26);
        assert!(full.contains("Trucks of this yard: 63, bays: 26"), "{full}");
        assert!(full.contains("no more trucks are built here") && full.contains("Extend the yard"), "{full}");
        let waiting = yard_fleet_lines(20, 6, 26);
        assert!(waiting.contains("Waiting outside for a bay: 6") && waiting.contains("No bay is free"), "{waiting}");
        let room = yard_fleet_lines(20, 0, 26);
        assert!(room.contains("Bays free for more trucks: 6") && !room.contains("No bay"), "{room}");
    }

    #[test]
    fn yard_section_systems_have_disjoint_queries() {
        use crate::gui::style::widgets::test_support::init_ok;
        init_ok(sync_yard_card_section_system);
        init_ok(yard_build_train_button_system);
        init_ok(yard_offer_button_system);
        init_ok(yard_extend_button_system);
        init_ok(ask_yard_extensions_system);
    }
}
