//! The player's controls for road works yards. In the road sheet, before a line is ordered: the size
//! of its yard and a place for it. On the card of a standing yard: smaller, larger, a swap for a yard
//! elsewhere, closing it, and front end loaders sent there to unload trucks faster.
//!
//! Writes only the tool choice ([`WorksYardTool`]) and requests; construction and the order sim
//! decide.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::construction::site_staging::{is_lot_works, SiteStagingArea};
use crate::construction::corridor_works::yard_slots::RoadWorksRules;
use crate::construction::corridor_works::{CorridorWorksBook, CorridorWorksSite};
use crate::construction::works_yard::{WorksYardCommand, WorksYardGhost, WorksYardTool, YardChange, YardPick, YardSize};
use crate::construction::ActiveRoadPlacement;
use crate::economy::logistics::orders::model::MachineKind;
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineRow, MachineState};
use crate::economy::logistics::orders::yard_surface::MAX_YARD_LOADERS;
use crate::economy::logistics::orders::{OwnerId, SiteId, VehicleId};
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::style::widgets::{spawn_button, UiButton, UiButtonVariant, UiKit};
use crate::gui::HudLogisticsFocus;

/// Text beside "Drop-off yard" in the road sheet.
#[derive(Component)]
pub struct RoadSheetYardText;

/// A yard button, in the road sheet or on a yard's card.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum YardControl {
    /// Next size for the line being drawn: auto, small, medium, large.
    LineSize,
    /// Pick (or drop the pick of) ground for the line's yard.
    LinePlace,
    Resize(YardSize),
    Move,
    /// Closes the yard and gives its place to another line.
    Release,
    /// Drive this loader to a tile of the yard.
    Send(VehicleId, IVec2),
    SendHome(VehicleId),
    BuyLoader(SiteId),
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Line(String),
    Button { control: YardControl, label: String, enabled: bool, selected: bool },
}

/// What the section on the card shows; built again when it changes.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct WorksYardSection {
    yard: Entity,
    rows: Vec<Row>,
}

/// Loaders in the yard or on their way to it.
fn loaders_for<'a>(snap: &'a LogisticsOrdersSnapshot, area: &'a SiteStagingArea) -> impl Iterator<Item = &'a MachineRow> {
    snap.machines.iter().filter(move |m| {
        m.kind == MachineKind::Loader && m.tile.is_some_and(|t| area.tiles.contains(&IVec2::from(t)))
    })
}

/// A free tile for a loader: beside the material bins in the back row (its last tile is the crew's),
/// then the front row from the far end, where trucks park last.
fn loader_tile(area: &SiteStagingArea, held: &[IVec2]) -> Option<IVec2> {
    let last = area.tiles.iter().copied().max_by_key(|t| (t.y, t.x))?;
    area.tiles.iter().copied().filter(|t| !held.contains(t)).min_by_key(|t| match (t.y == last.y, *t == last) {
        (_, true) => (i32::MAX, 0),
        (true, _) => (-1, t.x),
        _ => (t.y, -t.x),
    })
}

/// The player's yards beside the one on the card.
#[derive(Clone, Debug, Default, PartialEq)]
struct Slots {
    open: usize,
    limit: usize,
    /// Lines that wait for a yard.
    waiting: usize,
    /// This one only waits for its last trucks.
    closing: bool,
}

/// The rows for one standing yard of the player's.
fn yard_rows(
    snap: &LogisticsOrdersSnapshot,
    slots: &Slots,
    area: &SiteStagingArea,
    moving: bool,
    problem: Option<&'static str>,
) -> Vec<Row> {
    let size = YardSize::of(area);
    let bays = crate::construction::site_staging::DepotYard::over(&area.tiles).map_or(0, |y| y.capacity());
    let loaders: Vec<&MachineRow> = loaders_for(snap, area).collect();
    let ready = loaders.iter().filter(|m| m.state == MachineState::OnSite && !m.held).count().min(MAX_YARD_LOADERS);
    let button = |control, label: String| Row::Button { control, label, enabled: true, selected: false };
    if slots.closing {
        return vec![Row::Line("Closing: it goes when the trucks already loaded for it have been".to_owned())];
    }
    let waiting = match slots.waiting {
        0 => String::new(),
        1 => ", 1 line waits for a yard".to_owned(),
        n => format!(", {n} lines wait for a yard"),
    };
    let mut rows = vec![Row::Line(format!(
        "Yards in use: {} of {}{waiting}\nSize: {}, {bays} trucks unload side by side\nLoaders at work: {ready} of {MAX_YARD_LOADERS}, unloading {}",
        slots.open,
        slots.limit,
        size.label(),
        if ready == 0 { "at walking pace".to_owned() } else { format!("{} times as fast", ready + 1) },
    ))];
    rows.extend(size.smaller().map(|s| button(YardControl::Resize(s), format!("Make it {}", s.label()))));
    rows.extend(size.larger().map(|s| button(YardControl::Resize(s), format!("Make it {}", s.label()))));
    rows.push(Row::Button {
        control: YardControl::Move,
        label: if moving { "Click new ground (Esc cancels)" } else { "Swap for a yard elsewhere" }.to_owned(),
        enabled: true,
        selected: moving,
    });
    if moving {
        let how = "The new yard opens at once; this one goes after its last truck";
        rows.push(Row::Line(problem.unwrap_or(how).to_owned()));
    }
    let close = if slots.waiting > 0 { "Close it, the next line gets a yard" } else { "Close this yard" };
    rows.push(button(YardControl::Release, close.to_owned()));
    let name = |site: SiteId| snap.site(site).map_or_else(|| "a depot".to_owned(), |s| s.name.clone());
    if loaders.len() < MAX_YARD_LOADERS {
        let free = snap.machines.iter().find(|m| {
            m.owner == OwnerId::PLAYER && m.kind == MachineKind::Loader && m.state == MachineState::InYard && !m.held
        });
        let held: Vec<IVec2> = loaders.iter().filter_map(|m| m.tile.map(IVec2::from)).collect();
        let offer = || {
            let yards = snap.machine_yards.iter().filter(|y| y.owner == OwnerId::PLAYER);
            yards.flat_map(|y| y.offers.iter().map(move |o| (y.site, o))).filter(|(_, o)| o.kind == MachineKind::Loader)
        };
        if let (Some(m), Some(tile)) = (free, loader_tile(area, &held)) {
            rows.push(button(YardControl::Send(m.id, tile), format!("Send a loader from {}", name(m.home))));
        } else if let Some((site, o)) = offer().find(|(_, o)| o.refusal.is_none()) {
            let price = crate::construction::site_staging::bill_text(&o.price);
            rows.push(button(YardControl::BuyLoader(site), format!("Buy a loader at {}: {price}", name(site))));
        } else {
            let why = offer().find_map(|(_, o)| o.refusal.as_ref()).map(|w| format!(": {}", w.label()));
            rows.push(Row::Line(format!("No loader to send{}", why.unwrap_or_default())));
        }
    }
    for m in loaders {
        let here = if m.state == MachineState::OnSite { "" } else { " (on its way)" };
        rows.push(button(YardControl::SendHome(m.id), format!("Send loader #{} home{here}", m.id.0)));
    }
    rows
}

/// A yard button was pressed (mouse or keyboard).
#[allow(clippy::too_many_arguments)]
pub fn press_yard_control(
    event: On<Activate>,
    buttons: Query<(&YardControl, &UiButton)>,
    sections: Query<&WorksYardSection>,
    mut tool: ResMut<WorksYardTool>,
    mut yards: MessageWriter<WorksYardCommand>,
    mut orders: MessageWriter<LogisticsOrderRequest>,
) {
    let Ok((control, button)) = buttons.get(event.entity) else { return };
    if button.disabled {
        return;
    }
    let toggled = |now: Option<YardPick>, pick| (now != Some(pick)).then_some(pick);
    let yard = sections.iter().next().map(|s| s.yard);
    let owner = OwnerId::PLAYER;
    match (*control, yard) {
        (YardControl::LineSize, _) => {
            tool.size = tool.size.map_or(Some(YardSize::Small), YardSize::larger);
        }
        (YardControl::LinePlace, _) => {
            // A second press gives the choice back to the game.
            tool.picking = if tool.place.take().is_some() { None } else { toggled(tool.picking, YardPick::ForLine) };
        }
        (YardControl::Resize(size), Some(yard)) => {
            yards.write(WorksYardCommand { yard, change: YardChange::Size(size) });
        }
        (YardControl::Release, Some(yard)) => {
            yards.write(WorksYardCommand { yard, change: YardChange::Release });
        }
        (YardControl::Move, Some(yard)) => tool.picking = toggled(tool.picking, YardPick::Move(yard)),
        (YardControl::Send(vehicle, tile), _) => {
            let tile = tile.to_array();
            orders.write(LogisticsOrderRequest(LogisticsOrderCommand::SendMachine { owner, vehicle, tile }));
        }
        (YardControl::SendHome(vehicle), _) => {
            orders.write(LogisticsOrderRequest(LogisticsOrderCommand::CallBackMachine { owner, vehicle }));
        }
        (YardControl::BuyLoader(home), _) => {
            let kind = MachineKind::Loader;
            orders.write(LogisticsOrderRequest(LogisticsOrderCommand::BuyMachine { owner, home, kind }));
        }
        (YardControl::Resize(_) | YardControl::Move | YardControl::Release, None) => {}
    }
}

/// While yard ground is being picked: a click takes the tile, Esc or the right button drops the
/// pick. They are taken here, before the map, so a click never adds a road point as well.
pub fn pick_yard_ground_system(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    cursor: Option<Res<FrontMapCursor>>,
    ghost: Res<WorksYardGhost>,
    line: Res<ActiveRoadPlacement>,
    sections: Query<&WorksYardSection>,
    mut tool: ResMut<WorksYardTool>,
    mut yards: MessageWriter<WorksYardCommand>,
) {
    // The line has been ordered or dropped: its place goes with it.
    if line.checks.is_empty() && (tool.place.is_some() || tool.picking == Some(YardPick::ForLine)) {
        tool.place = None;
        tool.picking = None;
        tool.hover = None;
    }
    let Some(pick) = tool.picking else { return };
    let shown = match pick {
        YardPick::ForLine => true,
        YardPick::Move(yard) => sections.iter().any(|s| s.yard == yard),
    };
    if !shown || keys.just_pressed(KeyCode::Escape) || mouse.just_pressed(MouseButton::Right) {
        if shown {
            keys.reset(KeyCode::Escape);
            mouse.reset(MouseButton::Right);
        }
        tool.picking = None;
        tool.hover = None;
        return;
    }
    let at = cursor.filter(|c| c.free).and_then(|c| c.xy).filter(|p| p.x >= 0.0 && p.y >= 0.0);
    let tile = at.map(|p| p.floor().as_ivec2());
    if tool.hover != tile {
        tool.hover = tile;
    }
    let (Some(tile), true) = (tile, mouse.just_pressed(MouseButton::Left)) else { return };
    mouse.reset(MouseButton::Left);
    // On bad ground the ghost says why, and the pick goes on.
    if ghost.problem.is_some() {
        return;
    }
    match pick {
        YardPick::ForLine => tool.place = Some(tile),
        YardPick::Move(yard) => _ = yards.write(WorksYardCommand { yard, change: YardChange::MoveTo(tile) }),
    }
    tool.picking = None;
    tool.hover = None;
}

/// The road sheet's yard row: what the drawn line would get, and which choices are the player's.
pub fn sync_road_sheet_yard_system(
    tool: Res<WorksYardTool>,
    ghost: Res<WorksYardGhost>,
    line: Res<ActiveRoadPlacement>,
    mut texts: Query<&mut Text, With<RoadSheetYardText>>,
    mut buttons: Query<(&YardControl, &mut UiButton)>,
) {
    let now = match (ghost.note.as_str(), tool.size) {
        ("", None) => "size: auto".to_owned(),
        ("", Some(s)) => format!("size: {}", s.label()),
        (note, None) => note.to_owned(),
        (note, Some(_)) => format!("{note} (your size)"),
    };
    for mut t in &mut texts {
        if t.0 != now {
            t.0.clone_from(&now);
        }
    }
    for (control, mut b) in &mut buttons {
        let (disabled, selected) = match control {
            YardControl::LineSize => (false, tool.size.is_some()),
            YardControl::LinePlace => {
                (line.checks.is_empty(), tool.place.is_some() || tool.picking == Some(YardPick::ForLine))
            }
            _ => continue,
        };
        if b.disabled != disabled || b.selected != selected {
            b.disabled = disabled;
            b.selected = selected;
        }
    }
}

/// The section on the card of the player's own works yard. A truck lot being laid keeps its ground.
#[allow(clippy::too_many_arguments)]
pub fn sync_works_yard_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    yards: Query<(&CorridorWorksSite, &SiteStagingArea)>,
    data: (Option<Res<LogisticsOrdersSnapshotRes>>, Res<CorridorWorksBook>, Option<Res<RoadWorksRules>>),
    pick: (Res<WorksYardTool>, Res<WorksYardGhost>),
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &WorksYardSection)>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let ((snapshot, book, rules), (tool, ghost)) = (data, pick);
    let rules = rules.map_or_else(RoadWorksRules::default, |r| *r);
    let view = focus.tracked_entity.zip(snapshot).and_then(|(yard, snap)| {
        let (site, area) = yards.get(yard).ok()?;
        let own = site.owner == OwnerId::PLAYER && !book.open_at(*site).any(|w| is_lot_works(w.segment_id));
        let moving = tool.picking == Some(YardPick::Move(yard));
        let slots = Slots {
            open: book.yards_open(site.owner),
            limit: book.yard_limit(site.owner, &rules),
            waiting: book.waiting_for_yard(site.owner).len(),
            closing: book.is_closing(*site),
        };
        own.then(|| WorksYardSection { yard, rows: yard_rows(&snap.0, &slots, area, moving, ghost.problem) })
    });
    let mut kept = false;
    for (e, shown) in &sections {
        if !kept && view.as_ref() == Some(shown) {
            kept = true;
        } else {
            commands.entity(e).despawn();
        }
    }
    let (false, Some(view), Ok(card), (Some(palette), Some(mono))) = (kept, view, card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| {
        let column = Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(crate::gui::style::widgets::GAP),
            margin: UiRect::top(Val::Px(6.0)),
            ..default()
        };
        root.spawn((view.clone(), column)).with_children(|sec| {
            for row in &view.rows {
                match row {
                    Row::Line(line) => {
                        let look = (kit.text_font(crate::gui::style::widgets::FONT_SMALL), TextColor(palette.bevy_primary_text()));
                        sec.spawn((Text::new(line.clone()), look));
                    }
                    Row::Button { control, label, enabled, selected } => {
                        let state = UiButton::new(UiButtonVariant::Normal).disabled(!*enabled).selected(*selected);
                        spawn_button(sec, &kit, label, state, *control).observe(press_yard_control);
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> SiteStagingArea {
        let tiles = (10..12).flat_map(|z| (4..7).map(move |x| IVec2::new(x, z))).collect();
        SiteStagingArea { tiles, centre: Vec2::new(5.5, 11.0) }
    }

    fn loader(id: u32, state: MachineState, tile: Option<[i32; 2]>) -> MachineRow {
        MachineRow {
            id: VehicleId(id),
            owner: OwnerId::PLAYER,
            kind: MachineKind::Loader,
            home: SiteId(1),
            state,
            tile,
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn controls(rows: &[Row]) -> Vec<YardControl> {
        rows.iter().filter_map(|r| if let Row::Button { control, .. } = r { Some(*control) } else { None }).collect()
    }

    #[test]
    fn a_yard_offers_the_other_size_a_swap_its_place_and_the_free_loader() {
        let snap = LogisticsOrdersSnapshot {
            machines: vec![
                loader(3, MachineState::OnSite, Some([6, 10])),
                loader(4, MachineState::InYard, None),
                loader(5, MachineState::OnSite, Some([40, 40])),
            ],
            ..Default::default()
        };
        let slots = Slots { open: 3, limit: 3, waiting: 2, closing: false };
        let rows = yard_rows(&snap, &slots, &area(), false, None);
        assert_eq!(
            controls(&rows),
            [
                YardControl::Resize(YardSize::Small),
                YardControl::Move,
                YardControl::Release,
                YardControl::Send(VehicleId(4), IVec2::new(4, 11)),
                YardControl::SendHome(VehicleId(3)),
            ],
        );
        let Row::Line(first) = &rows[0] else { panic!("{rows:?}") };
        assert!(first.contains("8 trucks") && first.contains("1 of 3") && first.contains("2 times"), "{first}");
        assert!(first.contains("3 of 3, 2 lines wait"), "{first}");
        let closing = yard_rows(&snap, &Slots { closing: true, ..slots }, &area(), false, None);
        assert!(controls(&closing).is_empty(), "nothing to change any more");
    }

    #[test]
    fn without_a_loader_or_a_depot_that_sells_one_the_card_says_so() {
        let rows = yard_rows(&LogisticsOrdersSnapshot::default(), &Slots::default(), &area(), true, Some("Something is in the way"));
        assert!(rows.contains(&Row::Line("Something is in the way".to_owned())));
        assert!(rows.contains(&Row::Line("No loader to send".to_owned())));
    }
}
