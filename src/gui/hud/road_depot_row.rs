//! "Built from" in the road sheet: the depot that will build the road being drawn, how far it is, and
//! a button that goes through the player's depots. The choice holds for every road ordered after it.
//!
//! Writes only the choice ([`RoadDepotChoice`]); construction decides.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::construction::corridor_works::yard_reach::km_of;
use crate::construction::corridor_works::yard_slots::{DepotSpot, RoadDepot};
use crate::construction::corridor_works::{CorridorWorksBook, RoadDepotChoice};
use crate::construction::ActiveRoadPlacement;
use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId};
use crate::gui::style::widgets::UiButton;

/// Text beside "Built from".
#[derive(Component)]
pub struct RoadDepotText;

/// Picks the next depot.
#[derive(Component)]
pub struct RoadDepotButton;

fn own_depots(book: &CorridorWorksBook) -> impl Iterator<Item = Vec2> + '_ {
    book.depots.iter().filter(|d| d.owner == OwnerId::PLAYER).map(|d| d.at)
}

/// The depot after `now`: the first after none, none after the last.
fn next_depot(mut depots: impl Iterator<Item = Vec2>, now: Option<Vec2>) -> Option<Vec2> {
    if let Some(now) = now {
        depots.find(|at| *at == now)?;
    }
    depots.next()
}

pub fn press_road_depot_button(
    event: On<Activate>,
    buttons: Query<&UiButton, With<RoadDepotButton>>,
    book: Res<CorridorWorksBook>,
    mut choice: ResMut<RoadDepotChoice>,
) {
    if buttons.get(event.entity).is_ok_and(|b| !b.disabled) {
        choice.0 = next_depot(own_depots(&book), choice.0);
    }
}

/// Middle of the road being drawn (tiles).
fn middle(line: &ActiveRoadPlacement) -> Option<Vec2> {
    let (first, last) = (line.control_points.first()?, line.control_points.last()?);
    Some((first.xz() + last.xz()) / 2.0)
}

pub fn sync_road_depot_row_system(
    line: Res<ActiveRoadPlacement>,
    book: Res<CorridorWorksBook>,
    mut choice: ResMut<RoadDepotChoice>,
    depots: Query<(&RoadDepot, &LogisticsOrderSite)>,
    mut texts: Query<&mut Text, With<RoadDepotText>>,
    mut buttons: Query<&mut UiButton, With<RoadDepotButton>>,
) {
    // The chosen depot is gone.
    if choice.0.is_some_and(|at| !own_depots(&book).any(|d| d == at)) {
        choice.0 = None;
    }
    let mid = middle(&line);
    // As `DepotSpot::can_build` will judge each stretch once it is ordered.
    let longest = line.live_checks.iter().map(|c| c.length_m).fold(0.0, f32::max);
    let bridge = line.live_checks.iter().any(|c| c.bridge.is_some());
    let takes = |d: &DepotSpot| d.size.longest_road_m().is_none_or(|m| longest <= m && !bridge);
    let depot = choice.0.or_else(|| book.depot_in_reach(OwnerId::PLAYER, mid?, takes));
    let name = |at: Vec2| {
        let row = depots.iter().find(|(d, o)| d.at == at && o.owner == OwnerId::PLAYER);
        row.map_or("depot", |(_, o)| o.name.as_str())
    };
    let away = |at: Vec2| mid.map_or_else(String::new, |mid| format!(", {:.1} km", km_of(mid.distance(at))));
    let now = match depot {
        Some(at) => format!("{}{}", name(at), away(at)),
        None if mid.is_none() => "the nearest depot".to_owned(),
        None => "no depot near: nearest stock".to_owned(),
    };
    for mut t in &mut texts {
        if t.0 != now {
            t.0.clone_from(&now);
        }
    }
    let (disabled, selected) = (own_depots(&book).next().is_none(), choice.0.is_some());
    for mut b in &mut buttons {
        if b.disabled != disabled || b.selected != selected {
            (b.disabled, b.selected) = (disabled, selected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_goes_through_every_depot_and_back_to_the_nearest() {
        let depots = [Vec2::new(1.5, 1.5), Vec2::new(9.5, 1.5)];
        let mut now = None;
        for expected in [Some(depots[0]), Some(depots[1]), None, Some(depots[0])] {
            now = next_depot(depots.into_iter(), now);
            assert_eq!(now, expected);
        }
        assert_eq!(next_depot(depots.into_iter(), Some(Vec2::ZERO)), None, "a depot that is gone");
    }
}
