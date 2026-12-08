//! PG-13 switching: one book of breaker / disconnect states per power link.
//!
//! [`apply_power_switch_requests_system`] is the command writer. Protection
//! ([`super::trips::PowerTripBook`]) dual-writes Tripped while lockout remains.
//! [`crate::infrastructure::publish_power_attach_book_system`] opens every link
//! whose switch is not [`PowerSwitchState::Closed`].

use std::collections::HashMap;

use bevy::prelude::*;

use super::trips::PowerTripBook;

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
}

impl PowerSwitch {
    #[must_use]
    pub fn closed() -> Self {
        Self {
            state: PowerSwitchState::Closed,
            normally_open: false,
            reclose_attempts: 0,
        }
    }

    #[must_use]
    pub fn normally_open() -> Self {
        Self {
            state: PowerSwitchState::Open,
            normally_open: true,
            reclose_attempts: 0,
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
                let sw = book.ensure(link_id, false);
                if sw.state != PowerSwitchState::LockedOut {
                    sw.state = PowerSwitchState::Closed;
                    events.push(
                        super::events::PowerEventKind::SwitchClose,
                        format!("link {link_id}"),
                    );
                }
            }
            PowerSwitchRequest::EnsureNormallyOpen { link_id } => {
                let sw = book.ensure(link_id, true);
                sw.normally_open = true;
                sw.state = PowerSwitchState::Open;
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
pub fn sync_trips_into_switch_book_system(
    trips: Res<PowerTripBook>,
    mut switches: ResMut<PowerSwitchBook>,
    mut events: ResMut<super::events::PowerEventBook>,
) {
    let tripped: std::collections::HashSet<u64> = trips.tripped_links().collect();
    for &id in &tripped {
        let sw = switches.ensure(id, false);
        if sw.state != PowerSwitchState::LockedOut && sw.state != PowerSwitchState::Tripped {
            sw.state = PowerSwitchState::Tripped;
            events.push(super::events::PowerEventKind::Trip, format!("link {id}"));
        } else if sw.state != PowerSwitchState::LockedOut {
            sw.state = PowerSwitchState::Tripped;
        }
    }
    for (id, sw) in switches.by_link.iter_mut() {
        if sw.state == PowerSwitchState::Tripped && !tripped.contains(id) {
            sw.state = if sw.normally_open {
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
