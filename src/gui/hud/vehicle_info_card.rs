//! Vehicle info card (Bevy UI): the truck the player clicked or box-selected
//! ([`HudVehicleFocus`]): owner, what it is doing, its cargo and load, where it is going and its
//! capacity and speed. Presentation only: reads the order sim. Movable like every info card.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::economy::logistics::orders::model::{Vehicle, VehicleMode, VehiclePhase};
use crate::economy::logistics::orders::plugin::LogisticsOrderSimRes;
use crate::economy::logistics::orders::sim::IdleReason;
use crate::economy::logistics::orders::snapshot::held_claim_line;
use crate::economy::logistics::orders::TruckDamage;
use crate::gui::hud::panel_drag::HudCardPlacements;
use crate::gui::selection_filter::{HudVehicleFocus, SelectedVehicles};
use crate::gui::style::{CmdUiMonoFont, UiPalette};

#[derive(Component)]
pub struct VehicleInfoCardRoot;

#[derive(Component)]
pub struct VehicleInfoCardText;

/// What the stuck-truck watchdog sees a truck doing on its trip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TripMotion {
    /// Speed along the trip (m per sim second).
    pub speed_mps: f32,
    /// Rung the watchdog took since it last moved (`None` = moving fine).
    pub stuck: Option<crate::economy::logistics::orders::stuck_watchdog::StuckRung>,
}

/// Card lines for one vehicle (site names from the order sim). `motion` is the watchdog's reading
/// of its trip (`None` when it is not on one): the card shows what it is doing, not its rated speed.
#[must_use]
pub fn vehicle_card_lines(v: &Vehicle, site_name: &dyn Fn(u32) -> String, selected: usize, motion: Option<TripMotion>) -> Vec<String> {
    let turned = v.turned_back_to().map(|yard| {
        let done = v.driving().map_or(0.0, |(_, l)| l.fraction()) * 100.0;
        let to = v.driving().map_or(yard, |((_, to), _)| to);
        // A train meeting another head-on first clears the line the other way.
        let aside = if to == yard { "" } else { ", first clearing the line for another train" };
        format!("Turned back to {} ({done:.0} %){aside}", site_name(yard.0))
    });
    let doing = if v.unknown_legacy_held { "Position unknown · legacy save".to_string() } else if let Some(turned) = turned { turned } else if v.in_shelter() {
        "waiting on higher ground until the water stops rising".to_string()
    } else if v.shelter_stop().is_some() {
        "driving to higher ground, water is rising near it".to_string()
    } else { match &v.phase {
        VehiclePhase::Idle if matches!(v.mode, VehicleMode::Machine { job: Some(stop), .. } if stop == v.at) => {
            "standing at the tile it was sent to".to_string()
        }
        VehiclePhase::Idle => "idle".to_string(),
        VehiclePhase::ToPickup(l) => format!("driving to pick up ({:.0} %)", l.fraction() * 100.0),
        VehiclePhase::Loading(_) if v.signal_hold => "loaded, held at the signal (track ahead occupied)".to_string(),
        VehiclePhase::Loading(_) => "loading".to_string(),
        VehiclePhase::Hauling(l) => format!("hauling ({:.0} %)", l.fraction() * 100.0),
        VehiclePhase::Unloading(_) => "unloading".to_string(),
        VehiclePhase::Returning(l) if matches!(v.mode, VehicleMode::Machine { job: Some(_), .. }) => {
            format!("driving to the tile it was sent to ({:.0} %)", l.fraction() * 100.0)
        }
        VehiclePhase::Returning(l) if v.mode.is_machine() => format!("driving back to its yard ({:.0} %)", l.fraction() * 100.0),
        VehiclePhase::Returning(l) => format!("no work: driving home ({:.0} %), free for a new job", l.fraction() * 100.0),
    } };
    let kind = match v.mode {
        crate::economy::logistics::orders::model::VehicleMode::Rail { wagons } => format!("TRAIN #{} ({wagons} wagons)", v.id.0),
        crate::economy::logistics::orders::model::VehicleMode::Road => format!("TRUCK #{}", v.id.0),
        crate::economy::logistics::orders::model::VehicleMode::Machine { kind, .. } => {
            format!("{} #{}", kind.label().to_uppercase(), v.id.0)
        }
    };
    let mut lines = vec![
        format!("{kind}  · owner {}", v.owner.0),
        format!("Doing:     {doing}"),
    ];
    match &v.assignment {
        Some(a) => {
            lines.push(format!("Cargo:     {} × {} of {}", a.cargo.as_str(), a.load, v.capacity_units));
            // A turned-back load is booked source == sink: show the line it really runs.
            let (from, to) = v.turned_back_to().and_then(|_| v.driving()).map_or((a.source, a.sink), |(way, _)| way);
            lines.push(format!("Route:     {} → {}", site_name(from.0), site_name(to.0)));
        }
        None if v.mode.is_machine() => {}
        None => lines.push(format!("Cargo:     empty (capacity {})", v.capacity_units)),
    }
    if v.unknown_legacy_held {
        if let Some(a) = &v.assignment {
            lines.push(format!("Order #{} · {}", a.order.0, held_claim_line(a.load, v.phase.is_loaded())));
        }
        lines.push("Keep held, or load a verified earlier save from the existing Load menu.".into());
        return lines;
    }
    if let Some(trip) = v.road_trip.as_ref().filter(|_| !v.in_shelter()) {
        if trip.is_held() {
            use crate::economy::logistics::orders::suffix::SuffixFailure;
            let reason = match trip.hold_reason {
                None => "waiting for a route",
                Some(SuffixFailure::UnknownProvenance) => "cannot identify the truck's road segment",
                Some(SuffixFailure::BlockedOccupied) => "the road under this truck is closed",
                Some(SuffixFailure::BlockedSuffix) => "the road ahead is blocked",
                Some(SuffixFailure::MissingAccess) => "site access changed or disconnected",
                Some(SuffixFailure::NoRoute) => "no open route from here to the destination",
            };
            lines.push(format!("Road held: {reason}"));
        } else if trip.at_wreck {
            lines.push("Waiting:   for its turn past a wreck or work on the road".into());
        } else if trip.is_suffix {
            lines.push(format!("Validated bypass: {:.0}% of remaining route", trip.fraction() * 100.0));
        }
        if trip.is_suffix { lines.push(format!("Driven: {:.1} km on this leg", trip.cumulative_driven_m() / 1000.0)); }
    }
    let top_kmh = v.speed_mps * 3.6;
    lines.push(match motion {
        Some(TripMotion { stuck: Some(rung), .. }) => {
            format!("Speed:     0 km/h · stuck ({}) · top {top_kmh:.0} km/h", rung.label())
        }
        Some(m) => format!("Speed:     {:.0} km/h · top {top_kmh:.0} km/h", m.speed_mps * 3.6),
        None => format!("Speed:     stopped · top {top_kmh:.0} km/h"),
    });
    lines.push(format!("Home:      {}", site_name(v.home.0)));
    if selected > 1 {
        lines.push(format!("Selected:  {selected} vehicles (box) — showing the first"));
    }
    lines
}

/// One lost part in player words: what it is, what it prevents and what repairs it. Shared by the
/// truck card and the selected-formation panel.
#[must_use]
pub fn lost_part_line(part: &str, prevents: &str, repair: &str) -> String {
    format!("Lost {part}: {prevents}. Repair: {repair}.")
}

/// Card lines for a truck's lost parts; none for a sound truck.
#[must_use]
pub fn truck_damage_lines(damage: Option<&TruckDamage>, owner_has_depot: bool) -> Vec<String> {
    let Some(d) = damage else {
        return Vec::new();
    };
    let repair = match (owner_has_depot, d.stopped()) {
        (false, _) => "needs a depot you hold",
        (true, true) => "your depot's crew",
        (true, false) => "park at your depot",
    };
    let tyres = if d.left_tyres && d.right_tyres { "with both sides gone it cannot move" } else { "slower driving" };
    let mut lines: Vec<String> = [(d.engine, "engine", "cannot move"), (d.left_tyres, "left tyres", tyres), (d.right_tyres, "right tyres", tyres)]
        .into_iter()
        .filter(|(lost, ..)| *lost)
        .map(|(_, part, prevents)| lost_part_line(part, prevents, repair))
        .collect();
    if owner_has_depot && !lines.is_empty() {
        let left_min = d.work_ticks().saturating_sub(d.repaired_ticks).div_ceil(60);
        lines.push(if d.stopped() {
            format!("Repair work left: {left_min} min, longer away from the depot")
        } else {
            format!("Repair work left: {left_min} min")
        });
    }
    lines
}

/// Where a truck that got out of a flood's way is bound for, and what it does after that.
#[must_use]
pub fn shelter_line(v: &Vehicle, tile: [i32; 2]) -> Option<String> {
    let trip = v.road_trip.as_ref().filter(|_| v.shelter_stop().is_some())?;
    let away_m = crate::economy::logistics::orders::sim::flood_shelter::metres_to_shelter(trip, tile);
    let [x, y] = tile;
    let next = if v.assignment.is_some() { "then on with its load" } else { "then home or to a new job" };
    Some(if v.in_shelter() {
        format!("Shelter:   at tile {x}, {y} · {next}")
    } else {
        format!("Shelter:   tile {x}, {y}, {away_m:.0} m away · {next}")
    })
}

/// Why an idle truck waits for work. Holds, road cuts and repairs already have their own lines.
#[must_use]
pub fn idle_line(why: Option<IdleReason>) -> Option<String> {
    let why = why.filter(|r| {
        matches!(
            r,
            IdleReason::NoOpenOrder
                | IdleReason::WaitingForStock(_)
                | IdleReason::OrdersWait(_)
                | IdleReason::NoFittingCargo
                | IdleReason::OrdersDisagree
        )
    })?;
    Some(format!("Why idle:  {}", why.label()))
}

/// The logistics surfaces the card reads (one domain: the order sim and its stuck-truck watch).
#[derive(bevy::ecs::system::SystemParam)]
pub struct VehicleCardSources<'w> {
    sim: Option<Res<'w, LogisticsOrderSimRes>>,
    stuck: Option<Res<'w, crate::economy::logistics::orders::stuck_watchdog::TruckStuckBook>>,
}

/// Show / update / close the vehicle card.
#[allow(clippy::too_many_arguments)]
pub fn sync_vehicle_info_card_system(
    mut commands: Commands,
    mut focus: ResMut<HudVehicleFocus>,
    selected: Res<SelectedVehicles>,
    sources: VehicleCardSources,
    roots: Query<Entity, With<VehicleInfoCardRoot>>,
    mut texts: Query<&mut Text, With<VehicleInfoCardText>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    placements: Res<HudCardPlacements>,
) {
    let sim = &sources.sim;
    let vehicle = focus.0.and_then(|id| sim.as_ref().and_then(|s| s.sim.vehicles.get(&id).cloned()));
    let Some(v) = vehicle else {
        if focus.0.is_some() {
            focus.0 = None; // the truck is gone (scrapped, destroyed)
        }
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    };
    let names = sim.as_ref().map(|s| s.sim.sites.clone()).unwrap_or_default();
    let site_name = |id: u32| {
        names
            .get(&crate::economy::logistics::orders::model::SiteId(id))
            .cloned()
            .unwrap_or_else(|| format!("site {id}"))
    };
    let motion = sources
        .stuck
        .as_ref()
        .and_then(|b| b.tracks.get(&v.id))
        .map(|t| TripMotion { speed_mps: t.speed_mps, stuck: t.rung() });
    let mut lines = vehicle_card_lines(&v, &site_name, selected.0.len(), motion);
    // Why a train turned: only what the sim still knows.
    if let (Some(s), Some((from, _))) = (sim.as_ref(), v.turned_back) {
        if s.sim.site_access.hostile_holder(v.owner, from).is_some() {
            lines.push(format!("Reason:    {} is in enemy hands", site_name(from.0)));
        } else if v.assignment.is_none() {
            lines.push("Reason:    its job was called off".to_string());
        }
    }
    if let (Some(s), Some(stop)) = (sim.as_ref(), v.shelter_stop()) {
        lines.extend(s.sim.machine_stops.get(&stop).and_then(|tile| shelter_line(&v, *tile)));
    } else if let Some(why) = sim.as_ref().and_then(|s| s.sim.vehicle_hold(v.id)) {
        lines.push(format!("Status:    {why}"));
    }
    if sim.as_ref().is_some_and(|s| s.sim.vehicle_water_wait.contains(&v.id)) {
        lines.push("Waiting:   the water on the road ahead is too deep or too fast".to_string());
    }
    // Orders are for trucks; a machine waits for none.
    if !v.mode.is_machine() {
        lines.extend(idle_line(sim.as_ref().and_then(|s| s.sim.idle_reason(v.id))));
    }
    if let Some(wear) = sim.as_ref().and_then(|s| s.sim.vehicle_flood_wear.get(&v.id)) {
        lines.push(format!("Flood damage: {:.0} % · slower; repaired while parked at a stop", wear * 100.0));
    }
    if let Some(s) = sim.as_ref().map(|s| &s.sim) {
        let has_depot = s.site_access.depots.iter().any(|d| s.site_access.holders.get(d) == Some(&v.owner));
        lines.extend(truck_damage_lines(s.truck_damage.get(&v.id), has_depot));
    }
    let body = lines.join("\n");
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != body {
            text.0 = body;
        }
        return;
    }
    let (Some(palette), Some(mono)) = (style.0, style.1) else {
        return;
    };
    // Left of the site card by default, so both can be open.
    let (anchor, drag, right, top) = placements.card("vehicle_card", Vec2::new(400.0, 120.0));
    commands
        .spawn((
            VehicleInfoCardRoot,
            anchor,
            drag,
            Node {
                position_type: PositionType::Absolute,
                top,
                right,
                width: Val::Px(320.0),
                padding: UiRect::all(Val::Px(crate::gui::style::UiSpacing::SPACE_SM)),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(
                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                )),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            crate::gui::style::FloatingWindowRoot { focused: false },
            ZIndex(950),
        ))
        .with_children(|root| {
            root.spawn((
                VehicleInfoCardText,
                Text::new(body),
                TextFont::from_font_size(11.5).with_font(mono.0.clone()),
                TextColor(palette.bevy_primary_text()),
            ));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{Assignment, CargoClassMask, CargoKind, Leg, OrderId, OwnerId, SiteId, VehicleId};

    #[test]
    fn a_damaged_truck_names_each_lost_part_and_its_repair() {
        assert!(truck_damage_lines(None, true).is_empty());
        assert!(truck_damage_lines(Some(&TruckDamage::default()), true).is_empty());
        let d = TruckDamage { engine: true, left_tyres: true, ..Default::default() };
        let text = truck_damage_lines(Some(&d), true).join("\n");
        assert!(text.contains("Lost engine: cannot move. Repair: your depot's crew."), "{text}");
        assert!(text.contains("Lost left tyres") && !text.contains("right tyres"), "{text}");
        assert!(text.contains("Repair work left: 14 min"), "{text}");
        let flat = TruckDamage { right_tyres: true, ..Default::default() };
        assert!(truck_damage_lines(Some(&flat), true)[0].contains("slower driving. Repair: park at your depot."));
        assert_eq!(truck_damage_lines(Some(&flat), false), vec![lost_part_line("right tyres", "slower driving", "needs a depot you hold")]);
    }

    #[test]
    fn the_card_says_why_an_idle_truck_waits_but_not_twice() {
        let stock = IdleReason::WaitingForStock(vec![CargoKind::new("Gravel")]);
        assert_eq!(idle_line(Some(stock)).as_deref(), Some("Why idle:  waiting for stock: Gravel"));
        assert_eq!(idle_line(Some(IdleReason::NoOpenOrder)).as_deref(), Some("Why idle:  no open order"));
        assert_eq!(idle_line(Some(IdleReason::Held("held: x"))), None);
        assert_eq!(idle_line(Some(IdleReason::BeingRepaired)), None);
        assert_eq!(idle_line(None), None);
    }

    #[test]
    fn the_card_says_a_truck_leaves_for_higher_ground_and_where() {
        let stop = SiteId(1 << 31);
        let trip = "(points_m: [(8.0, 8.0), (168.0, 8.0)], accepted_revision: 1, pair: ((2147483648), (2147483648)), \
                    pose_m: (8.0, 8.0), segment: 0, segment_offset_m: 0.0, driven_m: 0.0, length_m: 160.0, \
                    delay_ticks: 0, held: false)";
        let mut v = Vehicle {
            id: VehicleId(7),
            owner: OwnerId::PLAYER,
            class_mask: CargoClassMask(1),
            capacity_units: 40,
            speed_mps: 12.0,
            home: SiteId(1),
            at: SiteId(1),
            phase: VehiclePhase::Hauling(Leg::new(10)),
            assignment: Some(Assignment { order: OrderId(3), source: SiteId(1), sink: SiteId(2), cargo: CargoKind::new("Gravel"), load: 40 }),
            mode: Default::default(),
            signal_hold: false,
            no_route_retries: 0,
            road_trip: Some(ron::from_str(trip).unwrap()),
            stands_m: None,
            unknown_legacy_held: false,
            turned_back: Some((stop, stop)),
        };
        let name = |id: u32| if id == 1 { "HQ".to_string() } else { "Works 2".to_string() };
        let text = vehicle_card_lines(&v, &name, 1, None).join("\n");
        assert!(text.contains("driving to higher ground, water is rising near it"), "{text}");
        assert!(text.contains("Gravel × 40 of 40") && text.contains("HQ → Works 2"), "{text}");
        assert_eq!(shelter_line(&v, [10, 0]).as_deref(), Some("Shelter:   tile 10, 0, 160 m away · then on with its load"));
        v.road_trip.as_mut().unwrap().segment = 1;
        let text = vehicle_card_lines(&v, &name, 1, None).join("\n");
        assert!(text.contains("waiting on higher ground") && !text.contains("Road held"), "{text}");
        v.turned_back = None;
        assert_eq!(shelter_line(&v, [10, 0]), None);
    }

    #[test]
    fn a_machine_on_its_way_out_is_not_driving_home() {
        use crate::economy::logistics::orders::model::MachineKind;
        let mut v = Vehicle {
            id: VehicleId(4),
            owner: OwnerId::PLAYER,
            class_mask: CargoClassMask(0),
            capacity_units: 0,
            speed_mps: 4.0,
            home: SiteId(1),
            at: SiteId(1),
            phase: VehiclePhase::Returning(Leg::new(10)),
            assignment: None,
            mode: VehicleMode::Machine { kind: MachineKind::Dozer, job: Some(SiteId(9)) },
            signal_hold: false,
            no_route_retries: 0,
            road_trip: None,
            stands_m: None,
            unknown_legacy_held: false,
            turned_back: None,
        };
        let name = |_: u32| "HQ".to_string();
        let out = vehicle_card_lines(&v, &name, 1, None).join("\n");
        assert!(out.contains("BULLDOZER #4") && out.contains("to the tile it was sent to"), "{out}");
        assert!(!out.contains("driving home") && !out.contains("Cargo:"), "{out}");
        v.mode = VehicleMode::Machine { kind: MachineKind::Dozer, job: None };
        let back = vehicle_card_lines(&v, &name, 1, None).join("\n");
        assert!(back.contains("driving back to its yard"), "{back}");
    }

    #[test]
    fn the_card_says_what_the_truck_carries_and_where() {
        let v = Vehicle {
            id: VehicleId(7),
            owner: OwnerId::PLAYER,
            class_mask: CargoClassMask(1),
            capacity_units: 40,
            speed_mps: 12.0,
            home: SiteId(1),
            at: SiteId(1),
            phase: VehiclePhase::Hauling(Leg::new(10)),
            assignment: Some(Assignment { order: OrderId(3), source: SiteId(1), sink: SiteId(2), cargo: CargoKind::new("Gravel"), load: 40 }),
            mode: Default::default(),
            signal_hold: false,
            no_route_retries: 0,
            road_trip: None,
            stands_m: None,
            unknown_legacy_held: false,
            turned_back: None,
        };
        let name = |id: u32| if id == 1 { "HQ".to_string() } else { "Works 2".to_string() };
        let text = vehicle_card_lines(&v, &name, 3, Some(TripMotion { speed_mps: 0.0, stuck: None })).join("\n");
        assert!(text.contains("TRUCK #7"));
        assert!(text.contains("Gravel × 40 of 40"));
        assert!(text.contains("HQ → Works 2"));
        assert!(text.contains("hauling"));
        assert!(text.contains("3 vehicles"));
        // The speed shown is what the truck is doing (standing: 0), with its top speed beside it.
        assert!(text.contains("Speed:     0 km/h · top 43 km/h"), "{text}");
        let stuck = TripMotion { speed_mps: 0.0, stuck: Some(crate::economy::logistics::orders::stuck_watchdog::StuckRung::Replan) };
        assert!(vehicle_card_lines(&v, &name, 1, Some(stuck)).join("\n").contains("stuck (replan)"));
        assert!(vehicle_card_lines(&v, &name, 1, None).join("\n").contains("Speed:     stopped"));
        let mut back = v.clone();
        back.turned_back = Some((SiteId(2), SiteId(1)));
        back.assignment = Some(Assignment { order: OrderId(3), source: SiteId(1), sink: SiteId(1), cargo: CargoKind::new("Gravel"), load: 40 });
        let text = vehicle_card_lines(&back, &name, 1, None).join("\n");
        assert!(text.contains("Turned back to HQ") && text.contains("Works 2 → HQ"), "{text}");
        let mut held = v.clone();
        held.unknown_legacy_held = true;
        let text = vehicle_card_lines(&held, &name, 1, Some(stuck)).join("\n");
        assert!(text.contains("Position unknown") && text.contains("Order #3") && text.contains("inbound claim 40"));
        assert!(text.contains("load a verified earlier save"));
        assert!(!text.contains("Speed:") && !text.contains("%"));
        // Backing off between searches there is no typed reason yet; say what it waits for.
        let trip = "(points_m: [], accepted_revision: 1, pair: ((1), (2)), pose_m: (0.0, 0.0), segment: 0, \
                    segment_offset_m: 0.0, driven_m: 0.0, length_m: 100.0, delay_ticks: 0, held: true)";
        let mut waiting = v.clone();
        waiting.road_trip = Some(ron::from_str(trip).unwrap());
        let text = vehicle_card_lines(&waiting, &name, 1, None).join("\n");
        assert!(text.contains("Road held: waiting for a route"), "{text}");
        use crate::economy::logistics::orders::suffix::SuffixFailure;
        for (failure, detail) in [
            (SuffixFailure::BlockedOccupied, "under this truck"),
            (SuffixFailure::BlockedSuffix, "road ahead"),
            (SuffixFailure::NoRoute, "no open route"),
        ] {
            waiting.road_trip.as_mut().unwrap().hold_reason = Some(failure);
            let text = vehicle_card_lines(&waiting, &name, 1, None).join("\n");
            assert!(text.contains(detail) && !text.contains("Validated bypass"), "{text}");
        }
    }
}
