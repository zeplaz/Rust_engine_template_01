//! How a road depot finds its work, on its card: automatic or manual, the search radius with its edge
//! on the map, the roads it builds, and a tool that gives it a road wherever that is, also one that
//! another depot builds now.
//!
//! Writes only its own choice ([`YardSearchTool`]), the edge to draw ([`YardSearchRing`]) and
//! requests ([`YardSearchCommand`]); construction decides.

use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use crate::construction::corridor_works::road_share::MAX_HELPERS;
use crate::construction::corridor_works::yard_reach::{km_of, YardSearch, YardSearchChange, YardSearchCommand, SEARCH_KM};
use crate::construction::corridor_works::yard_slots::RoadDepot;
use crate::construction::corridor_works::{CorridorWorks, CorridorWorksBook};
use crate::construction::{CorridorNetwork, DepotGrowQueue, GrowOffer};
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId};
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::hud::plant_info_card::FacilityInfoCardRoot;
use crate::gui::style::widgets::{
    spawn_button, spawn_section_header, spawn_stepper, ui_button_fired, ui_slider_drag, UiButton, UiButtonVariant, UiKit,
    UiSlider, FONT_SMALL, GAP,
};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::{DeprecatedInteraction, HudLogisticsFocus};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Radii the step buttons go through (km).
const STOPS_KM: [f32; 14] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 5.0, 7.5, 10.0, 15.0, 20.0, 30.0, 50.0];
/// A click this near a road under construction means it (tiles).
const PICK_TILES: f32 = 1.5;
/// Roads the card lists.
const LISTED: usize = 6;

/// What the player is doing with the yard on the card.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct YardSearchTool {
    /// Picking a road for the yard at this place.
    picking: Option<Vec2>,
    /// The road picked is helped with, not taken over.
    helping: bool,
    /// The line under the pointer.
    hover: Option<u32>,
    /// The radius while the slider is held (km); set when it is let go.
    held_km: Option<f32>,
}

/// Edge of the search on the map: middle and radius (m). Sole writer: [`sync_yard_search_section_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct YardSearchRing(pub Option<(Vec2, f32)>);

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum YardSearchControl {
    Auto(bool),
    Step(bool),
    Add,
    /// Pick a road to help with.
    Help,
    /// The depot at a place stops helping with a road.
    SendHome(u32, Vec2),
    Drop(u32),
    Raise(u32, bool),
    Pause(u32, bool),
    Stop(u32),
    /// Extend the depot to the next size, or call that off.
    Grow(bool),
}

#[derive(Component)]
pub struct YardSearchSlider;

#[derive(Component)]
pub struct YardSearchReadout;

#[derive(Clone, Debug, PartialEq)]
struct GivenLine {
    id: u32,
    label: String,
}

#[derive(Clone, Debug, PartialEq)]
struct JobLine {
    id: u32,
    label: String,
    paused: bool,
    stopping: bool,
    /// Depots that help with it: place and distance from it.
    helpers: Vec<(Vec2, String)>,
}

/// What the section shows apart from the radius; built again when it changes.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct YardSearchSection {
    at: Vec2,
    auto: bool,
    note: String,
    given: Vec<GivenLine>,
    jobs: Vec<JobLine>,
    helps: Vec<GivenLine>,
    helping: bool,
    grow: Option<GrowOffer>,
    picking: Option<String>,
}

/// Slider place of a radius: each step along it is the same factor.
fn fraction_of(km: f32) -> f32 {
    ((km / SEARCH_KM.0).ln() / (SEARCH_KM.1 / SEARCH_KM.0).ln()).clamp(0.0, 1.0)
}

/// The radius at a slider place, to a round number.
fn km_at(fraction: f32) -> f32 {
    let km = SEARCH_KM.0 * (SEARCH_KM.1 / SEARCH_KM.0).powf(fraction.clamp(0.0, 1.0));
    let step = match km {
        k if k < 1.0 => 0.05,
        k if k < 5.0 => 0.1,
        k if k < 20.0 => 0.5,
        _ => 1.0,
    };
    ((km / step).round() * step).clamp(SEARCH_KM.0, SEARCH_KM.1)
}

fn next_stop(km: f32, up: bool) -> f32 {
    if up {
        STOPS_KM.into_iter().find(|s| *s > km + 1e-3).unwrap_or(SEARCH_KM.1)
    } else {
        STOPS_KM.into_iter().rev().find(|s| *s < km - 1e-3).unwrap_or(SEARCH_KM.0)
    }
}

const fn size_name(size: DepotSize) -> &'static str {
    match size {
        DepotSize::Yard => "works yard",
        DepotSize::Small => "roadside depot",
        DepotSize::Medium => "road depot",
        DepotSize::Large => "main road depot",
    }
}

fn km_text(km: f32) -> String {
    if km < 1.0 { format!("{:.0} m", km * 1000.0) } else { format!("{km:.1} km") }
}

/// The player's road depot on the card.
fn focused_depot(focus: &HudLogisticsFocus, depots: &Query<(&RoadDepot, &LogisticsOrderSite)>) -> Option<Vec2> {
    let (depot, order) = depots.get(focus.tracked_entity?).ok()?;
    (order.owner == OwnerId::PLAYER).then_some(depot.at)
}

/// One job with how far it is.
fn job_line(w: &CorridorWorks, at: Vec2) -> JobLine {
    let now = if w.slot.stopping {
        "stopping: loaded trucks finish".to_owned()
    } else if w.slot.paused {
        "paused".to_owned()
    } else if w.slot.waits {
        "waits for the road before it".to_owned()
    } else {
        format!("{:.0}% supplied", (w.delivered_ratio() * 100.0).floor())
    };
    JobLine {
        id: w.segment_id,
        label: format!("{} #{}, {}: {now}", w.what, w.segment_id, km_text(km_of(w.mid.distance(at)))),
        paused: w.slot.paused,
        stopping: w.slot.stopping,
        helpers: w.slot.helpers.iter().map(|h| (*h, km_text(km_of(w.mid.distance(*h))))).collect(),
    }
}

fn section_view(book: &CorridorWorksBook, at: Vec2, search: YardSearch, tool: &YardSearchTool) -> YardSearchSection {
    let owner = OwnerId::PLAYER;
    let lines: Vec<_> = book.built_by(owner, at).collect();
    let by_hand = lines.iter().filter(|w| w.slot.by_hand);
    let how = if search.auto { "Takes every road inside its radius" } else { "Works only on roads you give it" };
    let none = book.works.values().filter(|w| w.owner == owner && !w.closed && w.shares_its_yard() && w.slot.depot.is_none() && !w.slot.at_depot);
    let away = |mid: Vec2| km_text(km_of(mid.distance(at)));
    let without = match none.count() {
        0 => String::new(),
        n => format!("\n{n} roads have no depot: the nearest stock supplies them"),
    };
    YardSearchSection {
        at,
        auto: search.auto,
        note: format!("{how}\nRoads now: {}{without}", lines.len()),
        given: by_hand
            .take(LISTED)
            .map(|w| GivenLine { id: w.segment_id, label: format!("Give back {} #{}", w.what, w.segment_id) })
            .collect(),
        jobs: lines
            .iter()
            .take(LISTED)
            .map(|w| job_line(w, at))
            .collect(),
        helps: book
            .helped_by(owner, at)
            .take(LISTED)
            .map(|w| GivenLine { id: w.segment_id, label: format!("Stop helping with {} #{}", w.what, w.segment_id) })
            .collect(),
        helping: tool.helping,
        grow: None,
        picking: (tool.picking == Some(at)).then(|| match tool.hover.and_then(|id| book.works.get(&id)) {
            Some(w) if !tool.helping && w.slot.by_hand && w.slot.depot == Some(at) => "It has this one already".to_owned(),
            Some(w) if !book.depots.iter().any(|d| d.owner == owner && d.at == at && d.can_build(w)) => {
                "Too long for this depot, or it has a bridge".to_owned()
            }
            Some(w) if tool.helping => {
                let full = w.slot.helpers.len() >= MAX_HELPERS;
                match () {
                    () if w.slot.depot == Some(at) => "It builds this one itself".to_owned(),
                    () if w.slot.helpers.contains(&at) => "It helps with this one already".to_owned(),
                    () if full => "Three depots work on it already".to_owned(),
                    () => format!("{} #{}, {} away: this depot helps to build it", w.what, w.segment_id, away(w.mid)),
                }
            }
            Some(w) if w.slot.depot.is_some_and(|d| d != at) => {
                format!("{} #{}, {} away: moves here from its depot", w.what, w.segment_id, away(w.mid))
            }
            Some(w) => format!("{} #{}, {} away", w.what, w.segment_id, away(w.mid)),
            None => "Point at a road under construction".to_owned(),
        }),
    }
}

/// The section's buttons, and its slider when it is let go.
#[allow(clippy::type_complexity)]
pub fn press_yard_search_system(
    buttons: Query<(&DeprecatedInteraction, &UiButton, &YardSearchControl), Changed<DeprecatedInteraction>>,
    sliders: Query<(&DeprecatedInteraction, &RelativeCursorPosition), With<YardSearchSlider>>,
    sections: Query<&YardSearchSection>,
    book: Res<CorridorWorksBook>,
    mut tool: ResMut<YardSearchTool>,
    mut out: MessageWriter<YardSearchCommand>,
    mut grow: Option<ResMut<DepotGrowQueue>>,
) {
    let Some(at) = sections.iter().next().map(|s| s.at) else {
        if tool.held_km.is_some() {
            tool.held_km = None;
        }
        return;
    };
    let owner = OwnerId::PLAYER;
    let now = book.search_of(owner, at);
    let mut send_to = |at, change| _ = out.write(YardSearchCommand { owner, at, change });

    for (_, _, control) in buttons.iter().filter(|(i, b, _)| ui_button_fired(i, b)) {
        match *control {
            YardSearchControl::Auto(auto) => send_to(at, YardSearchChange::Auto(auto)),
            YardSearchControl::Step(up) => send_to(at, YardSearchChange::Radius(next_stop(now.km, up))),
            YardSearchControl::Drop(id) => send_to(at, YardSearchChange::DropLine(id)),
            YardSearchControl::Raise(id, up) => send_to(at, YardSearchChange::Raise(id, up)),
            YardSearchControl::Pause(id, paused) => send_to(at, YardSearchChange::Pause(id, paused)),
            YardSearchControl::Stop(id) => send_to(at, YardSearchChange::Stop(id)),
            YardSearchControl::SendHome(id, helper) => send_to(helper, YardSearchChange::StopHelping(id)),
            YardSearchControl::Add | YardSearchControl::Help => {
                let helping = *control == YardSearchControl::Help;
                let ends = tool.picking.is_some() && tool.helping == helping;
                (tool.picking, tool.helping) = (if ends { None } else { Some(at) }, helping);
            }
            YardSearchControl::Grow(on) => {
                if let Some((queue, depot)) = grow.as_mut().and_then(|q| q.card.map(|depot| (q, depot))) {
                    if on { &mut queue.requests } else { &mut queue.call_off }.push(depot);
                }
            }
        }
    }
    match sliders.iter().find_map(|(i, cursor)| ui_slider_drag(i, cursor)) {
        Some(f) if tool.held_km != Some(km_at(f)) => tool.held_km = Some(km_at(f)),
        Some(_) => {}
        None => {
            // Only the radius it is let go at counts, not those passed on the way.
            if tool.held_km.is_some() {
                tool.held_km.take().into_iter().for_each(|km| send_to(at, YardSearchChange::Radius(km)));
            }
        }
    }
}

/// While a road is being picked: a click gives it to the depot and the pick goes on, Esc or the right
/// button ends it. They are taken here, before the map.
pub fn pick_yard_line_system(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    cursor: Option<Res<FrontMapCursor>>,
    sections: Query<&YardSearchSection>,
    (book, network): (Res<CorridorWorksBook>, Res<CorridorNetwork>),
    mut tool: ResMut<YardSearchTool>,
    mut out: MessageWriter<YardSearchCommand>,
) {
    let Some(at) = tool.picking else { return };
    let shown = sections.iter().any(|s| s.at == at);
    if !shown || keys.just_pressed(KeyCode::Escape) || mouse.just_pressed(MouseButton::Right) {
        if shown {
            keys.reset(KeyCode::Escape);
            mouse.reset(MouseButton::Right);
        }
        (tool.picking, tool.hover) = (None, None);
        return;
    }
    let owner = OwnerId::PLAYER;
    let point = cursor.filter(|c| c.free).and_then(|c| c.xy);
    let hover = point.and_then(|p| book.line_at(&network, owner, p, PICK_TILES)).map(|w| w.segment_id);
    if tool.hover != hover {
        tool.hover = hover;
    }
    if point.is_none() || !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    mouse.reset(MouseButton::Left);
    if let Some(id) = hover {
        let change = if tool.helping { YardSearchChange::Help(id) } else { YardSearchChange::AddLine(id) };
        out.write(YardSearchCommand { owner, at, change });
    }
}

/// The section on the card of a road depot, and the edge of its search on the map.
#[allow(clippy::type_complexity)]
pub fn sync_yard_search_section_system(
    mut commands: Commands,
    (focus, tool): (Res<HudLogisticsFocus>, Res<YardSearchTool>),
    book: Res<CorridorWorksBook>,
    depots: Query<(&RoadDepot, &LogisticsOrderSite)>,
    card: Query<Entity, With<FacilityInfoCardRoot>>,
    sections: Query<(Entity, &YardSearchSection)>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    mut ring: ResMut<YardSearchRing>,
    mut grow: Option<ResMut<DepotGrowQueue>>,
) {
    let card = card.single().ok();
    let at = focused_depot(&focus, &depots).filter(|_| card.is_some());
    let depot = focus.tracked_entity.filter(|_| at.is_some());
    if let Some(grow) = grow.as_mut().filter(|g| g.card != depot) {
        grow.card = depot;
    }
    let offer = grow.as_deref().and_then(|g| g.offer.as_ref()).filter(|(e, _)| Some(*e) == depot).map(|(_, offer)| offer.clone());
    let shown = at.map(|at| {
        let search = book.search_of(OwnerId::PLAYER, at);
        (YardSearchSection { grow: offer, ..section_view(&book, at, search, &tool) }, search)
    });
    let edge = shown.as_ref().filter(|(view, _)| view.auto).map(|(view, search)| {
        (view.at * TILE_METRES_GAMEPLAY, tool.held_km.unwrap_or(search.km) * 1000.0)
    });
    if ring.0 != edge {
        ring.0 = edge;
    }
    let view = shown.map(|(view, search)| (view, search.km));
    let mut kept = false;
    for (e, old) in &sections {
        // A section taken away under the pointer would end the player's drag.
        let same = view.as_ref().is_some_and(|(v, _)| v == old || (tool.held_km.is_some() && v.at == old.at));
        if !kept && same {
            kept = true;
        } else {
            commands.entity(e).despawn();
        }
    }
    let (false, Some((view, km)), Some(card), (Some(palette), Some(mono))) = (kept, view, card, style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| spawn_section(root, &kit, view, km));
}

fn spawn_section(root: &mut ChildSpawnerCommands<'_>, kit: &UiKit, view: YardSearchSection, km: f32) {
    let column = Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(GAP),
        margin: UiRect::top(Val::Px(6.0)),
        ..default()
    };
    root.spawn((view.clone(), column)).with_children(|sec| {
        spawn_section_header(sec, kit, "Finding work");
        sec.spawn(Node { column_gap: Val::Px(GAP), ..default() }).with_children(|row| {
            for (label, auto) in [("Automatic", true), ("Manual", false)] {
                let state = UiButton::new(UiButtonVariant::Normal).selected(view.auto == auto);
                spawn_button(row, kit, label, state, YardSearchControl::Auto(auto));
            }
        });
        if view.auto {
            let (minus, plus) = (YardSearchControl::Step(false), YardSearchControl::Step(true));
            spawn_stepper(sec, kit, "Search radius", minus, plus, YardSearchReadout, &km_text(km), YardSearchSlider, fraction_of(km));
        }
        let line = |sec: &mut ChildSpawnerCommands<'_>, text: String| {
            sec.spawn((Text::new(text), kit.text_font(FONT_SMALL), TextColor(kit.palette.bevy_primary_text())));
        };
        line(sec, view.note);
        for (label, control, helping) in
            [("Give it a road", YardSearchControl::Add, false), ("Help with a road", YardSearchControl::Help, true)]
        {
            let on = view.picking.is_some() && view.helping == helping;
            let state = UiButton::new(UiButtonVariant::Normal).selected(on);
            spawn_button(sec, kit, if on { "Click roads (Esc ends)" } else { label }, state, control);
        }
        if let Some(under) = view.picking {
            line(sec, under);
        }
        let last = view.jobs.len().saturating_sub(1);
        for (i, job) in view.jobs.iter().enumerate() {
            line(sec, job.label.clone());
            if job.stopping {
                continue;
            }
            sec.spawn(Node { column_gap: Val::Px(GAP), ..default() }).with_children(|row| {
                let step = |off| UiButton::new(UiButtonVariant::Normal).disabled(off);
                spawn_button(row, kit, "Up", step(i == 0), YardSearchControl::Raise(job.id, true));
                spawn_button(row, kit, "Down", step(i == last), YardSearchControl::Raise(job.id, false));
                let pause = if job.paused { "Resume" } else { "Pause" };
                spawn_button(row, kit, pause, UiButton::new(UiButtonVariant::Normal), YardSearchControl::Pause(job.id, !job.paused));
                spawn_button(row, kit, "Stop", UiButton::new(UiButtonVariant::Normal), YardSearchControl::Stop(job.id));
            });
            for (helper, away) in &job.helpers {
                let label = format!("Helped by a depot {away} away: send it home");
                spawn_button(sec, kit, &label, UiButton::new(UiButtonVariant::Normal), YardSearchControl::SendHome(job.id, *helper));
            }
        }
        let button = |sec: &mut ChildSpawnerCommands<'_>, label: &str, on| {
            _ = spawn_button(sec, kit, label, UiButton::new(UiButtonVariant::Normal), YardSearchControl::Grow(on));
        };
        match view.grow {
            Some(GrowOffer::Ready { to, bill }) => {
                button(sec, &format!("Extend to a {}", size_name(to)), true);
                line(sec, bill);
            }
            Some(GrowOffer::Cannot(why)) => line(sec, format!("Cannot be extended. {why}")),
            Some(GrowOffer::Busy(now)) => {
                line(sec, now);
                button(sec, "Call off the extension", false);
            }
            None => {}
        }
        for l in view.helps {
            spawn_button(sec, kit, &l.label, UiButton::new(UiButtonVariant::Normal), YardSearchControl::SendHome(l.id, view.at));
        }
        for l in view.given {
            spawn_button(sec, kit, &l.label, UiButton::new(UiButtonVariant::Normal), YardSearchControl::Drop(l.id));
        }
    });
}

/// Radius and slider as they stand, without building the section again.
pub fn refresh_yard_search_radius_system(
    tool: Res<YardSearchTool>,
    book: Res<CorridorWorksBook>,
    sections: Query<&YardSearchSection>,
    mut sliders: Query<&mut UiSlider, With<YardSearchSlider>>,
    mut readouts: Query<&mut Text, With<YardSearchReadout>>,
) {
    let Some(at) = sections.iter().next().map(|s| s.at) else { return };
    let km = tool.held_km.unwrap_or_else(|| book.search_of(OwnerId::PLAYER, at).km);
    for mut slider in &mut sliders {
        if (slider.fraction - fraction_of(km)).abs() > 1e-4 {
            slider.fraction = fraction_of(km);
        }
    }
    let text = km_text(km);
    for mut t in &mut readouts {
        if t.0 != text {
            t.0.clone_from(&text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_works::yard_slots::DepotSpot;

    #[test]
    fn the_slider_runs_from_250_m_to_50_km() {
        assert_eq!((km_at(0.0), km_at(1.0)), SEARCH_KM);
        assert_eq!((km_text(km_at(0.0)), km_text(km_at(1.0))), ("250 m".to_owned(), "50.0 km".to_owned()));
        for km in STOPS_KM {
            assert!((km_at(fraction_of(km)) - km).abs() < 1e-3, "{km}");
        }
        let mut km = SEARCH_KM.0;
        for stop in &STOPS_KM[1..] {
            km = next_stop(km, true);
            assert_eq!(km, *stop);
        }
        assert_eq!((next_stop(km, true), next_stop(0.3, false), next_stop(0.25, false)), (50.0, 0.25, 0.25));
    }

    /// A section on a card, its slider held at `f` or let go, over one update; what was sent.
    #[test]
    fn a_held_slider_asks_for_nothing_until_it_is_let_go() {
        let mut app = App::new();
        app.init_resource::<CorridorWorksBook>().init_resource::<YardSearchTool>().add_message::<YardSearchCommand>();
        app.add_systems(Update, press_yard_search_system);
        let at = Vec2::new(4.5, 4.5);
        app.world_mut().spawn(YardSearchSection { at, auto: true, note: String::new(), given: vec![], jobs: vec![], helps: vec![], helping: false, grow: None, picking: None });
        let slider = app.world_mut().spawn((YardSearchSlider, DeprecatedInteraction::Pressed, RelativeCursorPosition::default())).id();
        let sent = |app: &mut App| -> Vec<YardSearchChange> {
            app.update();
            app.world_mut().resource_mut::<Messages<YardSearchCommand>>().drain().map(|c| c.change).collect()
        };
        for f in [0.9, 0.5] {
            app.world_mut().get_mut::<RelativeCursorPosition>(slider).expect("slider").normalized = Some(Vec2::new(f - 0.5, 0.0));
            assert!(sent(&mut app).is_empty());
            assert_eq!(app.world().resource::<YardSearchTool>().held_km, Some(km_at(f)));
        }
        *app.world_mut().get_mut::<DeprecatedInteraction>(slider).expect("slider") = DeprecatedInteraction::None;
        assert_eq!(sent(&mut app), [YardSearchChange::Radius(km_at(0.5))]);
        assert!(sent(&mut app).is_empty(), "once");
    }

    #[test]
    fn the_card_lists_its_roads_and_says_which_move_here_from_another_depot() {
        let (here, other) = (Vec2::new(4.5, 4.5), Vec2::new(90.5, 4.5));
        let mut book = CorridorWorksBook::default();
        let size = crate::economy::logistics::orders::road_depot::DepotSize::Large;
        book.depots.push(DepotSpot { owner: OwnerId::PLAYER, at: here, size });
        for (id, depot) in [(1, Some(here)), (2, Some(other)), (3, None)] {
            let mut w = crate::construction::corridor_works::tests::gravel_works(100.0);
            (w.segment_id, w.slot.depot) = (id, depot);
            book.works.insert(id, w);
        }
        let auto = YardSearch { auto: true, km: 1.5 };
        let tool = YardSearchTool { picking: Some(here), hover: Some(2), ..default() };
        let view = section_view(&book, here, auto, &tool);
        assert!(view.note.contains("Roads now: 1") && view.jobs[0].label.contains("#1") && view.note.contains("1 roads have no"), "{}", view.note);
        assert!(view.picking.expect("picking").contains("moves here from its depot"));
    }
}
