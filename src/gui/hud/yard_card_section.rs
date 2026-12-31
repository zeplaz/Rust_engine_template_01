//! Yard section of the site card. A freight yard (RD-7): its trains (busy / idle / held at a
//! signal), its stock of train materials and a "Build train" button (one order request; the order
//! sim debits the materials or rejects). A depot's truck yard (TY-1): bays in use of its capacity,
//! trucks still waiting to arrive, a word when no bay is free for another, its surface with a button to pave it, and a button per free side to
//! extend it (pointing at one shows the ground it takes). A road works drop-off yard: the lines it serves and what they
//! still need. A depot with a truck yard also gets a collapsible Machines section (MACH-CARD): buy,
//! send and call back construction machines, and switch off their being sent by themselves. A tile is
//! picked by a click, or with the arrows and Enter. Presentation only.

use std::collections::BTreeSet;

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::Activate;

use crate::construction::corridor_works::{merged_bill, CorridorWorksBook, CorridorWorksSite};
use crate::construction::way_in::ground_jobs::{GroundJobRequest, GroundJobsFrame};
use crate::construction::lots::{YardExtension, YardExtensions};
use crate::construction::BuildingDefinitionRegistry;
use crate::construction::site_staging::{
    bill_text, boxes_touch, pave_bill, yard_box, DepotYard, LotPlan, LotPlanQueue, TruckLot, YardTier,
};
use crate::economy::logistics::orders::model::{CargoKind, MachineKind, OwnerId, SiteId, VehicleId};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineRow, MachineState, MachineYardRow, SiteRole};
use crate::economy::shortage_hint::shortage_lines;
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::logistics_orders_panel::{next_control, reveal_delta};
use crate::gui::style::widgets::{
    scroll_column_bundle, spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP,
};
use crate::gui::{DeprecatedInteraction, InputBindings, MapCameraDesiredRes, WorldPresentationMode};
use crate::render::pixel_world::{pixel_world_pan_axes, PixelWorldCameraRig};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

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
    machines: Res<MachineCardUi>,
) {
    let (Some(snapshot), Some(mut offers)) = (snapshot, offers) else {
        return;
    };
    let yard = focus.tracked_entity.filter(|e| {
        ids.ids.get(*e).ok().and_then(|id| snapshot.0.site(id.0)).is_some_and(|s| s.role == SiteRole::Depot && s.owner == OwnerId::PLAYER)
    });
    // The tile marked for a machine shows as a one-tile ghost, in the same way as a pointed strip.
    let marked = machines.picking.and_then(|p| p.at);
    let hovered = buttons.iter().find(|(i, _)| **i != DeprecatedInteraction::None).map(|(_, b)| b.0);
    if offers.yard != yard || offers.hovered != hovered || offers.marked != marked {
        offers.yard = yard;
        offers.hovered = hovered;
        offers.marked = marked;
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

/// The yard's trucks against its bays: `based` trucks belong here (parked or on the road),
/// `waiting` have not arrived and each of the `machines` takes two bays. The depot builds no truck
/// once the bays are filled.
#[must_use]
pub fn yard_fleet_lines(based: usize, machines: usize, waiting: u32, capacity: usize) -> String {
    let claimed = based + waiting as usize + machines * 2;
    let mut text = format!("Trucks of this yard: {based}, bays: {capacity}");
    if machines > 0 {
        text += &format!("\nMachines of this yard: {machines} (2 bays each)");
    }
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
    let ending = if is_lot { "Done when all of it is here" } else { "Its place is free again when these lines are supplied" };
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
            let machines = snapshot.0.machine_yards.iter().find(|r| r.site == yard).map_or(0, |r| r.machines as usize);
            format!(
                "{}\n{}{extend_line}",
                truck_yard_lines(&snapshot.0, yard, &yard_fleet_lines(based, machines, waiting, capacity)),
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

// --- Machines section (MACH-CARD) ---

/// One button of the Machines section; also what keeps keyboard focus across a rebuild.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineControl {
    /// Opens or closes the section.
    Toggle,
    Buy(MachineKind),
    /// Starts (or drops) the pick of a tile for this machine.
    Send(VehicleId),
    CallBack(VehicleId),
    /// The depot's switch: its machines go to ground jobs by themselves, or only by hand.
    AutoSend,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MachineItem {
    Line(String),
    Button { control: MachineControl, label: String, enabled: bool, selected: bool },
}

/// What the section shows, kept on it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MachineView {
    site: SiteId,
    owner: OwnerId,
    header: String,
    /// Empty while the section is closed.
    items: Vec<MachineItem>,
}

impl MachineView {
    /// Same buttons in the same places: only the text lines need writing.
    fn same_controls(&self, other: &Self) -> bool {
        self.site == other.site
            && self.header == other.header
            && self.items.len() == other.items.len()
            && self.items.iter().zip(&other.items).all(|pair| match pair {
                (MachineItem::Line(_), MachineItem::Line(_)) => true,
                (a, b) => a == b,
            })
    }
}

/// Text line at this index of [`MachineView`].
#[derive(Component)]
pub struct MachineLineText(usize);

/// The scrolling body of the open section.
#[derive(Component)]
pub struct MachineList;

/// The machine waiting for the player to pick its tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MachinePick {
    site: SiteId,
    owner: OwnerId,
    vehicle: VehicleId,
    /// Tile marked for the arrows and Enter; `None` until the key system has placed it.
    at: Option<IVec2>,
}

/// Card state of the Machines section.
#[derive(Resource, Debug, Default)]
pub struct MachineCardUi {
    pub open: bool,
    pub picking: Option<MachinePick>,
    /// Depots sent by hand only, as published; sole writer [`read_auto_send_system`].
    pub manual_depots: BTreeSet<u32>,
}

/// Takes the published switches into the card state.
pub fn read_auto_send_system(frame: Option<Res<GroundJobsFrame>>, mut ui: ResMut<MachineCardUi>) {
    let Some(frame) = frame else { return };
    if ui.manual_depots != frame.manual_depots {
        ui.manual_depots.clone_from(&frame.manual_depots);
    }
}

/// What a machine is doing, in the player's words.
#[must_use]
pub fn machine_state_line(m: &MachineRow) -> String {
    let at = m.tile.map(|[x, y]| format!(" tile {x}, {y}"));
    let doing = match m.state {
        MachineState::InYard => "in the yard".to_owned(),
        MachineState::Outbound => format!("on its way to{}", at.unwrap_or_else(|| " its tile".to_owned())),
        MachineState::OnSite => format!("standing at{}", at.unwrap_or_else(|| " its tile".to_owned())),
        MachineState::Returning => "coming back to the yard".to_owned(),
    };
    let held = if m.held { ", stopped: damaged or no way through" } else { "" };
    format!("{} #{}: {doing}{held}", m.kind.label(), m.id.0)
}

/// The section for one depot yard.
#[must_use]
pub fn machine_view(snap: &LogisticsOrdersSnapshot, yard: &MachineYardRow, ui: &MachineCardUi) -> MachineView {
    let open = ui.open;
    let header = format!("{} machines ({})", if open { "Hide" } else { "Show" }, yard.machines);
    let mut items = Vec::new();
    if open {
        for offer in &yard.offers {
            items.push(MachineItem::Button {
                control: MachineControl::Buy(offer.kind),
                label: format!("Buy {}: {}", offer.kind.label(), bill_text(&offer.price)),
                enabled: offer.refusal.is_none(),
                selected: false,
            });
            if let Some(why) = &offer.refusal {
                items.push(MachineItem::Line(format!("Cannot buy: {}", why.label())));
            }
        }
        for m in snap.machines.iter().filter(|m| m.home == yard.site && m.owner == yard.owner) {
            let name = format!("{} #{}", m.kind.label(), m.id.0);
            let pick = ui.picking.filter(|p| p.vehicle == m.id);
            let chosen = pick.is_some();
            items.push(MachineItem::Line(machine_state_line(m)));
            items.push(MachineItem::Button {
                control: MachineControl::Send(m.id),
                label: if chosen { "Click a tile, or arrows and Enter (Esc cancels)".to_owned() } else { format!("Send {name}") },
                enabled: true,
                selected: chosen,
            });
            if let Some(at) = pick.and_then(|p| p.at) {
                items.push(MachineItem::Line(format!("Marked tile {}, {} (Shift: 5 tiles)", at.x, at.y)));
            }
            items.push(MachineItem::Button {
                control: MachineControl::CallBack(m.id),
                label: format!("Call back {name}"),
                enabled: matches!(m.state, MachineState::Outbound | MachineState::OnSite),
                selected: false,
            });
        }
        let on = if ui.manual_depots.contains(&yard.site.0) { "off" } else { "on" };
        items.push(MachineItem::Button {
            control: MachineControl::AutoSend,
            label: format!("Send machines by themselves: {on}"),
            enabled: true,
            selected: false,
        });
    }
    MachineView { site: yard.site, owner: yard.owner, header, items }
}

/// A button of the section was activated (mouse, or Enter / Space while it has focus).
fn activate_machine_control(
    event: On<Activate>,
    buttons: Query<(&MachineControl, &UiButton)>,
    views: Query<&MachineView>,
    mut ui: ResMut<MachineCardUi>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut switches: MessageWriter<GroundJobRequest>,
) {
    let (Ok((control, button)), Some(view)) = (buttons.get(event.entity), views.iter().next()) else {
        return;
    };
    if button.disabled {
        return;
    }
    let (site, owner) = (view.site, view.owner);
    match *control {
        MachineControl::Toggle => {
            ui.open = !ui.open;
            ui.picking = None;
        }
        MachineControl::Buy(kind) => {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuyMachine { owner, home: site, kind }));
        }
        MachineControl::Send(vehicle) => {
            let same = ui.picking.is_some_and(|p| p.vehicle == vehicle);
            ui.picking = (!same).then_some(MachinePick { site, owner, vehicle, at: None });
        }
        MachineControl::CallBack(vehicle) => {
            ui.picking = None;
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CallBackMachine { owner, vehicle }));
        }
        MachineControl::AutoSend => {
            let on = ui.manual_depots.contains(&site.0);
            switches.write(GroundJobRequest::SetAutoSend { depot: site, on });
        }
    }
}

/// While a machine waits for its tile: a click on the map sends it, Esc drops the pick. The click
/// and the Esc are taken here, so nothing else on the map or the HUD acts on them.
#[allow(clippy::too_many_arguments)]
pub fn machine_send_pick_system(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    cursor: Option<Res<FrontMapCursor>>,
    tool: Option<Res<crate::construction::ActiveBuildTool>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    views: Query<&MachineView>,
    mut ui: ResMut<MachineCardUi>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(pick) = ui.picking else { return };
    let still_shown = views.iter().any(|v| v.site == pick.site)
        && snapshot.is_some_and(|s| s.0.machines.iter().any(|m| m.id == pick.vehicle));
    if !still_shown || build_tool_blocks_front_orders(tool.as_deref()) {
        ui.picking = None;
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        ui.picking = None;
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let at = cursor.filter(|c| c.free).and_then(|c| c.xy).filter(|p| p.x >= 0.0 && p.y >= 0.0);
    let Some(at) = at else { return };
    mouse.reset(MouseButton::Left);
    let tile = [at.x.floor() as i32, at.y.floor() as i32];
    requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SendMachine {
        owner: pick.owner,
        vehicle: pick.vehicle,
        tile,
    }));
    ui.picking = None;
}

/// The map step an arrow makes on screen, turned with the view to the nearest quarter.
fn screen_steps(yaw: Option<f32>) -> (IVec2, IVec2) {
    let right = yaw.map_or(Vec2::X, |yaw| pixel_world_pan_axes(yaw).0);
    let right = if right.x.abs() >= right.y.abs() {
        IVec2::new(if right.x < 0.0 { -1 } else { 1 }, 0)
    } else {
        IVec2::new(0, if right.y < 0.0 { -1 } else { 1 })
    };
    (right, IVec2::new(-right.y, right.x))
}

/// The keyboard side of the pick: the arrows move a marked tile, starting in the middle of the map
/// view, and Enter sends. The keys that move the camera are taken meanwhile. Runs after
/// [`machine_send_pick_system`], which has dealt with Esc, the click and a pick that no longer holds.
#[allow(clippy::too_many_arguments)]
pub fn machine_pick_keys_system(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    bindings: Option<Res<InputBindings>>,
    camera: Option<Res<MapCameraDesiredRes>>,
    params: Option<Res<WorldGenParams>>,
    mode: Option<Res<WorldPresentationMode>>,
    rig: Option<Res<PixelWorldCameraRig>>,
    mut ui: ResMut<MachineCardUi>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(mut pick) = ui.picking else { return };
    let yaw = mode
        .is_some_and(|m| m.is_pixel_world())
        .then(|| rig.as_deref().copied().unwrap_or_default().yaw_radians());
    let (right, up) = screen_steps(yaw);
    let mut step = IVec2::ZERO;
    for (code, way) in [(KeyCode::ArrowRight, right), (KeyCode::ArrowLeft, -right), (KeyCode::ArrowUp, up), (KeyCode::ArrowDown, -up)] {
        if keys.just_pressed(code) {
            step += way;
        }
    }
    if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        step *= 5;
    }
    let enter = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    // Taken every frame: a key held down comes back only as its repeats, which this system gets.
    let b = bindings.as_deref().cloned().unwrap_or_default();
    for code in [
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::Enter,
        KeyCode::NumpadEnter,
        b.map_pan_north,
        b.map_pan_south,
        b.map_pan_west,
        b.map_pan_east,
        b.map_frame_world,
        b.map_reset_zoom,
        b.pixel_world_rotate_left,
        b.pixel_world_rotate_right,
    ] {
        keys.reset(code);
    }
    let size = params.map_or(IVec2::MAX, |p| IVec2::new(p.width as i32, p.height as i32));
    let last = (size - IVec2::ONE).max(IVec2::ZERO);
    match pick.at {
        // The Enter that started the pick must not send it.
        None => {
            let middle = camera.map_or(size / 2, |c| c.translation.truncate().floor().as_ivec2());
            pick.at = Some(middle.clamp(IVec2::ZERO, last));
        }
        Some(at) if enter => {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SendMachine {
                owner: pick.owner,
                vehicle: pick.vehicle,
                tile: at.to_array(),
            }));
            ui.picking = None;
            return;
        }
        Some(at) => pick.at = Some((at + step).clamp(IVec2::ZERO, last)),
    }
    if ui.picking != Some(pick) {
        ui.picking = Some(pick);
    }
}

/// Tab enters the section and, with Shift and the arrows, moves in it; Esc leaves it. Enter and
/// Space are pressed by the focused button itself; they and the arrows are kept from the map.
pub fn machine_card_keyboard_system(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    focus: Option<ResMut<InputFocus>>,
    sections: Query<Entity, With<MachineView>>,
    children: Query<&Children>,
    controls: Query<&UiButton, With<MachineControl>>,
    orders_window: Option<Res<crate::gui::logistics_orders_panel::LogisticsOrdersPanelState>>,
    ui: Res<MachineCardUi>,
) {
    let (Some(mut focus), Some(root)) = (focus, sections.iter().next()) else { return };
    // While a tile is picked no button has the keyboard, so Enter only sends.
    if ui.picking.is_some() {
        if focus.get().is_some() {
            focus.clear();
        }
        return;
    }
    if orders_window.is_some_and(|w| w.visible) {
        return;
    }
    let (entities, enabled): (Vec<Entity>, Vec<bool>) = children
        .iter_descendants_depth_first::<Children>(root)
        .filter_map(|e| controls.get(e).ok().map(|b| (e, !b.disabled)))
        .unzip();
    let focused = focus.get();
    let current = entities.iter().position(|e| Some(*e) == focused);
    // Focus on some other widget keeps its keys.
    if current.is_none() && focused.is_some() {
        return;
    }
    if current.is_some() && keys.just_pressed(KeyCode::Escape) {
        keys.reset(KeyCode::Escape);
        focus.clear();
        return;
    }
    let tab = keys.just_pressed(KeyCode::Tab);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let back = (tab && shift) || keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::ArrowLeft]);
    let forward = tab || keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::ArrowRight]);
    let target = if (current.is_some() && (back || forward)) || tab {
        next_control(&enabled, current, back)
    } else {
        None
    };
    if current.is_some() {
        for code in [
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::Enter,
            KeyCode::NumpadEnter,
            KeyCode::Space,
        ] {
            keys.reset(code);
        }
    }
    if tab {
        keys.reset(KeyCode::Tab);
    }
    if let Some(i) = target {
        focus.set(entities[i], FocusCause::Navigated);
    }
}

/// Spawn / remove / refresh the Machines section inside the site card.
#[allow(clippy::too_many_arguments)]
pub fn sync_machine_section_system(
    mut commands: Commands,
    yard: (Res<HudLogisticsFocus>, YardFocusIds),
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    ui: Res<MachineCardUi>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    mut sections: Query<(Entity, &mut MachineView)>,
    mut texts: Query<(&MachineLineText, &mut Text)>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let Some(snapshot) = snapshot else { return };
    let (focus, ids) = yard;
    let view = focus
        .tracked_entity
        .and_then(|e| ids.ids.get(e).ok())
        .and_then(|id| snapshot.0.machine_yards.iter().find(|r| r.site == id.0 && r.owner == OwnerId::PLAYER))
        .map(|row| machine_view(&snapshot.0, row, &ui));
    let mut kept = false;
    for (e, mut shown) in &mut sections {
        match &view {
            Some(view) if !kept && view.same_controls(&shown) => {
                kept = true;
                if *shown != *view {
                    *shown = view.clone();
                    for (line, mut text) in &mut texts {
                        if let Some(MachineItem::Line(now)) = view.items.get(line.0) {
                            if text.0 != *now {
                                text.0.clone_from(now);
                            }
                        }
                    }
                }
            }
            _ => commands.entity(e).despawn(),
        }
    }
    let (false, Some(view), Ok(card), (Some(palette), Some(mono))) = (kept, view, card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    let column = || Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(GAP),
        ..default()
    };
    let ring = || Outline::new(Val::Px(2.0), Val::Px(0.0), Color::NONE);
    commands.entity(card).with_children(|root| {
        root.spawn((view.clone(), column())).with_children(|sec| {
            spawn_button(sec, &kit, &view.header, UiButton::new(UiButtonVariant::Normal), (MachineControl::Toggle, ring()))
                .observe(activate_machine_control);
            if view.items.is_empty() {
                return;
            }
            // A long fleet scrolls instead of growing the card off the screen.
            let body = Node { max_height: Val::Vh(30.0), ..column() };
            sec.spawn((MachineList, scroll_column_bundle(body))).with_children(|list| {
                for (i, item) in view.items.iter().enumerate() {
                    match item {
                        MachineItem::Line(line) => {
                            list.spawn((
                                MachineLineText(i),
                                Text::new(line.clone()),
                                kit.text_font(FONT_SMALL),
                                TextColor(palette.bevy_primary_text()),
                            ));
                        }
                        MachineItem::Button { control, label, enabled, selected } => {
                            let state = UiButton::new(UiButtonVariant::Normal).disabled(!*enabled).selected(*selected);
                            spawn_button(list, &kit, label, state, (*control, ring())).observe(activate_machine_control);
                        }
                    }
                }
            });
        });
    });
}

/// Shows which button has the keyboard, scrolls it into view, and keeps focus and scroll when the
/// section is built again.
pub fn paint_machine_focus_system(
    palette: Res<crate::gui::style::UiPalette>,
    focus: Option<ResMut<InputFocus>>,
    mut controls: Query<(Entity, &MachineControl, &mut Outline, &ComputedNode, &UiGlobalTransform)>,
    parents: Query<&ChildOf>,
    mut lists: Query<(Ref<MachineList>, &ComputedNode, &UiGlobalTransform, &mut ScrollPosition)>,
    mut held: Local<Option<(Entity, MachineControl)>>,
    mut scrolled: Local<(f32, Option<Entity>)>,
    ui: Res<MachineCardUi>,
) {
    for (marker, _, _, mut scroll) in &mut lists {
        if marker.is_added() {
            scroll.0.y = scrolled.0;
        } else {
            scrolled.0 = scroll.0.y;
        }
    }
    let Some(mut focus) = focus else { return };
    // The focused button was rebuilt or removed: take its successor. A tile pick holds no focus;
    // the Send button gets it back afterwards.
    let picking = ui.picking.is_some();
    if let Some((old, key)) = held.filter(|_| !picking) {
        if !controls.contains(old) && focus.get().is_none_or(|f| f == old) {
            match controls.iter().find(|(_, c, ..)| **c == key) {
                Some((e, ..)) => focus.set(e, FocusCause::Navigated),
                None => focus.clear(),
            }
        }
    }
    let focused = focus.get();
    if !picking {
        *held = focused.and_then(|f| controls.get(f).ok().map(|(e, c, ..)| (e, *c)));
    }
    for (e, _, mut outline, ..) in &mut controls {
        let color = if focused == Some(e) { palette.bevy_accent_hot() } else { Color::NONE };
        if outline.color != color {
            outline.color = color;
        }
    }
    let Some(target) = focused.filter(|f| scrolled.1 != Some(*f)) else { return };
    let Ok((_, _, _, node, at)) = controls.get(target) else { return };
    if node.size.y <= 0.0 {
        return; // not laid out yet
    }
    scrolled.1 = Some(target);
    for ancestor in parents.iter_ancestors(target) {
        let Ok((_, view, view_at, mut scroll)) = lists.get_mut(ancestor) else { continue };
        let logical = view.inverse_scale_factor;
        let delta = reveal_delta(
            (view_at.translation.y - view.size.y * 0.5) * logical,
            view.size.y * logical,
            (at.translation.y - node.size.y * 0.5) * logical,
            node.size.y * logical,
        );
        if delta != 0.0 {
            scroll.0.y = (scroll.0.y + delta).max(0.0);
        }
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
            slot: Default::default(),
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
        let full = yard_fleet_lines(63, 0, 0, 26);
        assert!(full.contains("Trucks of this yard: 63, bays: 26"), "{full}");
        assert!(full.contains("no more trucks are built here") && full.contains("Extend the yard"), "{full}");
        let waiting = yard_fleet_lines(20, 0, 6, 26);
        assert!(waiting.contains("Waiting outside for a bay: 6") && waiting.contains("No bay is free"), "{waiting}");
        let room = yard_fleet_lines(20, 0, 0, 26);
        assert!(room.contains("Bays free for more trucks: 6") && !room.contains("No bay"), "{room}");
    }

    const DEPOT: SiteId = SiteId(1);
    const TRUCK: VehicleId = VehicleId(4);

    fn machine(state: MachineState) -> MachineRow {
        MachineRow {
            id: TRUCK,
            owner: OwnerId::PLAYER,
            kind: MachineKind::Dozer,
            home: DEPOT,
            state,
            tile: Some([3, 5]),
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn yard_row(refusal: Option<crate::economy::logistics::orders::sim::machines::MachineRefusal>) -> MachineYardRow {
        use crate::economy::logistics::orders::snapshot::MachineOffer;
        MachineYardRow {
            site: DEPOT,
            owner: OwnerId::PLAYER,
            machines: 1,
            offers: vec![MachineOffer { kind: MachineKind::Loader, price: vec![("Steel".into(), 9)], refusal }],
        }
    }

    fn opened() -> MachineCardUi {
        MachineCardUi { open: true, ..Default::default() }
    }

    fn card_world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Messages<LogisticsOrderRequest>>();
        world.init_resource::<Messages<GroundJobRequest>>();
        world.init_resource::<MachineCardUi>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let snap = LogisticsOrdersSnapshot { machines: vec![machine(MachineState::OnSite)], ..Default::default() };
        let view = world.spawn(machine_view(&snap, &yard_row(None), &opened())).id();
        world.insert_resource(LogisticsOrdersSnapshotRes(snap));
        (world, view)
    }

    fn press(world: &mut World, control: MachineControl) {
        let entity = world
            .spawn((control, UiButton::new(UiButtonVariant::Normal)))
            .observe(activate_machine_control)
            .id();
        world.trigger(Activate { entity });
        world.flush();
    }

    fn sent(world: &mut World) -> Vec<LogisticsOrderCommand> {
        world.resource_mut::<Messages<LogisticsOrderRequest>>().drain().map(|r| r.0).collect()
    }

    #[test]
    fn a_kind_that_cannot_be_bought_is_disabled_and_says_why() {
        use crate::economy::logistics::orders::sim::machines::MachineRefusal;
        let snap = LogisticsOrdersSnapshot::default();
        let view = machine_view(&snap, &yard_row(Some(MachineRefusal::YardFull)), &opened());
        assert!(matches!(&view.items[0], MachineItem::Button { enabled: false, .. }), "{view:?}");
        assert_eq!(view.items[1], MachineItem::Line("Cannot buy: the yard has no two free bays".into()));
        let closed = machine_view(&snap, &yard_row(None), &MachineCardUi::default());
        assert!(closed.items.is_empty());
    }

    #[test]
    fn buy_and_call_back_send_one_request_each() {
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Buy(MachineKind::Loader));
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::BuyMachine { owner: OwnerId::PLAYER, home: DEPOT, kind: MachineKind::Loader }]);
        press(&mut world, MachineControl::CallBack(TRUCK));
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::CallBackMachine { owner: OwnerId::PLAYER, vehicle: TRUCK }]);
    }

    #[test]
    fn send_waits_for_a_click_on_the_map_and_takes_it() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Send(TRUCK));
        assert!(sent(&mut world).is_empty());
        world.insert_resource(FrontMapCursor { xy: Some(Vec2::new(7.6, 2.1)), free: true, px_per_tile: 1.0 });
        world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        world.run_system_once(machine_send_pick_system).expect("pick");
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::SendMachine { owner: OwnerId::PLAYER, vehicle: TRUCK, tile: [7, 2] }]);
        assert!(!world.resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Left));
        assert!(world.resource::<MachineCardUi>().picking.is_none());
    }

    #[test]
    fn esc_drops_the_pick_and_reaches_nothing_else() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, _) = card_world();
        press(&mut world, MachineControl::Send(TRUCK));
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        world.run_system_once(machine_send_pick_system).expect("pick");
        assert!(world.resource::<MachineCardUi>().picking.is_none());
        assert!(!world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Escape));
        assert!(sent(&mut world).is_empty());
    }

    #[test]
    fn the_switch_sends_one_request_and_shows_the_published_state() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut world, _) = card_world();
        let label = |world: &World| {
            let ui = world.resource::<MachineCardUi>();
            let shown = machine_view(&LogisticsOrdersSnapshot::default(), &yard_row(None), &MachineCardUi {
                manual_depots: ui.manual_depots.clone(),
                ..opened()
            });
            match shown.items.last() {
                Some(MachineItem::Button { control: MachineControl::AutoSend, label, .. }) => label.clone(),
                other => panic!("{other:?}"),
            }
        };
        let switched = |world: &mut World| world.resource_mut::<Messages<GroundJobRequest>>().drain().collect::<Vec<_>>();
        assert_eq!(label(&world), "Send machines by themselves: on");
        press(&mut world, MachineControl::AutoSend);
        assert_eq!(switched(&mut world), vec![GroundJobRequest::SetAutoSend { depot: DEPOT, on: false }]);
        assert_eq!(label(&world), "Send machines by themselves: on", "nothing published yet");
        world.insert_resource(GroundJobsFrame { manual_depots: [DEPOT.0].into(), ..Default::default() });
        world.run_system_once(read_auto_send_system).expect("read");
        assert_eq!(label(&world), "Send machines by themselves: off");
        press(&mut world, MachineControl::AutoSend);
        assert_eq!(switched(&mut world), vec![GroundJobRequest::SetAutoSend { depot: DEPOT, on: true }]);
        assert!(sent(&mut world).is_empty());
    }

    fn key(world: &mut World, code: KeyCode) {
        use bevy::ecs::system::RunSystemOnce;
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(code);
        world.run_system_once(machine_pick_keys_system).expect("keys");
    }

    #[test]
    fn the_arrows_move_the_marked_tile_and_enter_sends_it() {
        let (mut world, _) = card_world();
        world.insert_resource(MapCameraDesiredRes(crate::gui::tactical::map_camera::MapCameraDesired {
            translation: Vec3::new(20.4, 30.7, 0.0),
            ..Default::default()
        }));
        press(&mut world, MachineControl::Send(TRUCK));
        // The Enter that pressed the button only places the mark.
        key(&mut world, KeyCode::Enter);
        assert!(sent(&mut world).is_empty());
        for code in [KeyCode::ArrowRight, KeyCode::ArrowRight, KeyCode::ArrowUp] {
            key(&mut world, code);
            assert!(!world.resource::<ButtonInput<KeyCode>>().pressed(code), "kept from the camera");
        }
        key(&mut world, KeyCode::Enter);
        let got = sent(&mut world);
        assert_eq!(got, vec![LogisticsOrderCommand::SendMachine { owner: OwnerId::PLAYER, vehicle: TRUCK, tile: [22, 31] }]);
        assert!(world.resource::<MachineCardUi>().picking.is_none());
    }

    #[test]
    fn the_camera_keys_are_free_without_a_pick() {
        let (mut world, _) = card_world();
        key(&mut world, KeyCode::ArrowLeft);
        assert!(world.resource::<ButtonInput<KeyCode>>().pressed(KeyCode::ArrowLeft));
    }

    #[test]
    fn a_turned_view_turns_the_arrows() {
        assert_eq!(screen_steps(None), (IVec2::X, IVec2::Y));
        let (right, up) = screen_steps(Some(std::f32::consts::FRAC_PI_2));
        assert_eq!((right, up), (IVec2::Y, IVec2::NEG_X));
    }

    #[test]
    fn a_machine_takes_two_bays_on_the_card() {
        let text = yard_fleet_lines(3, 2, 1, 10);
        assert!(text.contains("Machines of this yard: 2") && text.contains("Bays free for more trucks: 2"), "{text}");
        assert!(yard_fleet_lines(4, 3, 0, 10).contains("No bay is free"));
    }

    #[test]
    fn each_machine_state_reads_plainly() {
        let line = |state| machine_state_line(&machine(state));
        assert_eq!(line(MachineState::InYard), "Bulldozer #4: in the yard");
        assert_eq!(line(MachineState::Outbound), "Bulldozer #4: on its way to tile 3, 5");
        assert_eq!(line(MachineState::OnSite), "Bulldozer #4: standing at tile 3, 5");
        assert_eq!(line(MachineState::Returning), "Bulldozer #4: coming back to the yard");
        let held = MachineRow { held: true, ..machine(MachineState::Outbound) };
        assert!(machine_state_line(&held).ends_with("stopped: damaged or no way through"));
    }

    #[test]
    fn yard_section_systems_have_disjoint_queries() {
        use crate::gui::style::widgets::test_support::init_ok;
        init_ok(sync_yard_card_section_system);
        init_ok(yard_build_train_button_system);
        init_ok(yard_offer_button_system);
        init_ok(yard_extend_button_system);
        init_ok(ask_yard_extensions_system);
        init_ok(sync_machine_section_system);
        init_ok(machine_send_pick_system);
        init_ok(machine_pick_keys_system);
        init_ok(read_auto_send_system);
        init_ok(machine_card_keyboard_system);
        init_ok(paint_machine_focus_system);
    }
}
