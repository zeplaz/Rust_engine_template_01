//! PG-13 switching: one book of breaker / disconnect states per power link.
//!
//! [`apply_power_switch_requests_system`] is the command writer. Protection
//! ([`super::trips::PowerTripBook`]) dual-writes Tripped while lockout remains.
//! [`crate::infrastructure::publish_power_attach_book_system`] opens every link
//! whose switch is not [`PowerSwitchState::Closed`].

use std::collections::HashMap;

use bevy::prelude::*;

use super::flow::PowerFlowBook;
use super::trips::PowerTripBook;
use crate::infrastructure::UtilityGraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerSwitchState {
    Closed,
    Open,
    Tripped,
    LockedOut,
}

impl PowerSwitchState {
    #[must_use]
    pub fn conducts(self) -> bool {
        matches!(self, Self::Closed)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PowerSwitch {
    pub state: PowerSwitchState,
    pub normally_open: bool,
    pub reclose_attempts: u32,
    /// Asked to close, waiting for both grids to run in step: how far apart they are (Hz).
    pub waits_hz: Option<f32>,
}

impl PowerSwitch {
    #[must_use]
    pub fn closed() -> Self {
        Self {
            state: PowerSwitchState::Closed,
            normally_open: false,
            reclose_attempts: 0,
            waits_hz: None,
        }
    }

    #[must_use]
    pub fn normally_open() -> Self {
        Self {
            state: PowerSwitchState::Open,
            normally_open: true,
            reclose_attempts: 0,
            waits_hz: None,
        }
    }
}

/// One writer for intentional + protection opens on power links (`UtilityGraphEdge::link_id`).
#[derive(Resource, Debug, Default, Clone)]
pub struct PowerSwitchBook {
    pub by_link: HashMap<u64, PowerSwitch>,
}

impl PowerSwitchBook {
    pub fn ensure(&mut self, link_id: u64, normally_open: bool) -> &mut PowerSwitch {
        self.by_link.entry(link_id).or_insert_with(|| {
            if normally_open {
                PowerSwitch::normally_open()
            } else {
                PowerSwitch::closed()
            }
        })
    }

    #[must_use]
    pub fn is_conducting(&self, link_id: u64) -> bool {
        self.by_link
            .get(&link_id)
            .map_or(true, |s| s.state.conducts())
    }

    pub fn open_link_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.by_link
            .iter()
            .filter(|(_, s)| !s.state.conducts())
            .map(|(&id, _)| id)
    }

    pub fn set_state(&mut self, link_id: u64, state: PowerSwitchState) {
        let sw = self.ensure(link_id, false);
        sw.state = state;
        sw.waits_hz = None;
    }

    /// Close `link_id` once its two grids run in step; until then it stands open and waits.
    /// Returns the difference while it waits.
    fn close_in_step(&mut self, link_id: u64, apart_hz: Option<f32>) -> Option<f32> {
        let sw = self.ensure(link_id, false);
        sw.waits_hz = apart_hz;
        sw.state = if apart_hz.is_some() { PowerSwitchState::Open } else { PowerSwitchState::Closed };
        apart_hz
    }
}

/// How far apart the grids at the two ends of a link run, when that keeps it from closing.
#[must_use]
pub fn link_apart_hz(link_id: u64, graph: Option<&UtilityGraph>, flow: Option<&PowerFlowBook>) -> Option<f32> {
    let (graph, flow) = (graph?, flow?);
    let edge = graph.power_edges.iter().find(|e| e.link_id == link_id)?;
    let hz = |node: u64| Some(flow.island(*flow.island_of_node.get(&node)?)?.frequency).filter(|f| f.stored_mw_s > 0.0 || f.generation_mw > 0.0);
    super::protection::join_blocked(hz(edge.from)?.hz, hz(edge.to)?.hz)
}

/// Close every waiting switch as soon as its grids run in step.
pub fn join_waiting_switches_system(
    mut book: ResMut<PowerSwitchBook>,
    graph: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
    mut events: ResMut<super::events::PowerEventBook>,
) {
    let waiting: Vec<u64> = book.by_link.iter().filter(|(_, s)| s.waits_hz.is_some()).map(|(&id, _)| id).collect();
    for link in waiting {
        if book.close_in_step(link, link_apart_hz(link, graph.as_deref(), flow.as_deref())).is_none() {
            events.push(super::events::PowerEventKind::SwitchClose, format!("link {link}"));
        }
    }
}

/// Player / AI / scenario commands into the switch book.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum PowerSwitchRequest {
    Open { link_id: u64 },
    Close { link_id: u64 },
    EnsureNormallyOpen { link_id: u64 },
}

/// Drain [`PowerSwitchRequest`] into [`PowerSwitchBook`] (sole intentional writer).
pub fn apply_power_switch_requests_system(
    mut requests: MessageReader<PowerSwitchRequest>,
    mut book: ResMut<PowerSwitchBook>,
    mut events: ResMut<super::events::PowerEventBook>,
    graph: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
) {
    for req in requests.read() {
        match *req {
            PowerSwitchRequest::Open { link_id } => {
                book.set_state(link_id, PowerSwitchState::Open);
                events.push(
                    super::events::PowerEventKind::SwitchOpen,
                    format!("link {link_id}"),
                );
            }
            PowerSwitchRequest::Close { link_id } => {
                if book.ensure(link_id, false).state == PowerSwitchState::LockedOut {
                    continue;
                }
                let (kind, detail) = match book.close_in_step(link_id, link_apart_hz(link_id, graph.as_deref(), flow.as_deref())) {
                    None => (super::events::PowerEventKind::SwitchClose, format!("link {link_id}")),
                    Some(hz) => (super::events::PowerEventKind::WaitsToJoin, format!("link {link_id} {hz:.2} Hz apart")),
                };
                events.push(kind, detail);
            }
            PowerSwitchRequest::EnsureNormallyOpen { link_id } => {
                let sw = book.ensure(link_id, true);
                sw.normally_open = true;
                sw.state = PowerSwitchState::Open;
                sw.waits_hz = None;
                events.push(
                    super::events::PowerEventKind::SwitchNormallyOpen,
                    format!("link {link_id}"),
                );
            }
        }
    }
}

/// Mirror trip lockouts into switch states (Tripped while lockout > 0; clear Tripped when gone
/// unless the switch is normally-open, which returns to Open).
/// Trip / reclose ring rows are written by [`super::trips::update_power_trips_system`] (yards +
/// lines) so dump KPIs see yard trips too — this sync only owns switch state.
pub fn sync_trips_into_switch_book_system(
    trips: Res<PowerTripBook>,
    mut switches: ResMut<PowerSwitchBook>,
    mut events: ResMut<super::events::PowerEventBook>,
    graph: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
) {
    let tripped: std::collections::HashSet<u64> = trips.tripped_links().collect();
    for &id in &tripped {
        let sw = switches.ensure(id, false);
        if sw.state != PowerSwitchState::LockedOut {
            sw.state = PowerSwitchState::Tripped;
            sw.waits_hz = None;
        }
    }
    for (id, sw) in switches.by_link.iter_mut() {
        if sw.state == PowerSwitchState::Tripped && !tripped.contains(id) {
            // A line that recloses between two grids waits for them like any switch.
            sw.waits_hz = (!sw.normally_open).then(|| link_apart_hz(*id, graph.as_deref(), flow.as_deref())).flatten();
            sw.state = if sw.normally_open || sw.waits_hz.is_some() {
                PowerSwitchState::Open
            } else {
                PowerSwitchState::Closed
            };
            sw.reclose_attempts = sw.reclose_attempts.saturating_add(1);
            events.push(super::events::PowerEventKind::Reclose, format!("link {id}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::trips::{GridElement, RECLOSE_S, TRIP_AFTER_S};
    use crate::entities::production::power::ElementLoading;

    #[test]
    fn normally_open_does_not_conduct_until_closed() {
        let mut book = PowerSwitchBook::default();
        book.ensure(7, true);
        assert!(!book.is_conducting(7));
        book.set_state(7, PowerSwitchState::Closed);
        assert!(book.is_conducting(7));
    }

    #[test]
    fn missing_switch_conducts() {
        let book = PowerSwitchBook::default();
        assert!(book.is_conducting(99));
    }

    #[test]
    fn trip_sync_marks_tripped_then_clears() {
        let mut trips = PowerTripBook::default();
        let over = ElementLoading {
            mw: 30.0,
            rating_mw: 20.0,
        };
        assert!(trips.step(TRIP_AFTER_S, [(GridElement::Line(3), over)]).len() == 1);
        let mut switches = PowerSwitchBook::default();
        // emulate system
        for id in trips.tripped_links() {
            switches.set_state(id, PowerSwitchState::Tripped);
        }
        assert!(!switches.is_conducting(3));
        trips.step(RECLOSE_S, []);
        assert!(trips.tripped.is_empty());
        for (id, sw) in switches.by_link.iter_mut() {
            if sw.state == PowerSwitchState::Tripped && !trips.tripped.contains_key(&GridElement::Line(*id)) {
                sw.state = PowerSwitchState::Closed;
            }
        }
        assert!(switches.is_conducting(3));
    }
}
