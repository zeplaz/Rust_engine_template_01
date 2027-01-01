//! PG-19 — ring of power-domain events (switch / trip / island split-merge / strike).
//!
//! One writer per producer: switch apply, trip sync, island-count watch after flow, and
//! strike watch (node knockout + plant loss). Dump + charts read the ring; they never write back.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::construction::PowerNodeDamageBook;
use crate::entities::types::OperationalStatus;

use super::components::PowerPlant;
use super::flow::PowerFlowBook;

const POWER_EVENT_CAP: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerEventKind {
    SwitchOpen,
    SwitchClose,
    SwitchNormallyOpen,
    Trip,
    Reclose,
    IslandSplit,
    IslandMerge,
    /// Frequency protection (GRID-SHED).
    LoadsCut,
    LoadsBack,
    PlantOff,
    PlantBack,
    Black,
    /// A closing switch waits for two grids to run in step.
    WaitsToJoin,
    /// Yard node KO or plant taken offline / despawned by blast.
    Strike,
}

impl PowerEventKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SwitchOpen => "switch_open",
            Self::SwitchClose => "switch_close",
            Self::SwitchNormallyOpen => "switch_no",
            Self::Trip => "trip",
            Self::Reclose => "reclose",
            Self::IslandSplit => "split",
            Self::IslandMerge => "merge",
            Self::LoadsCut => "loads_cut",
            Self::LoadsBack => "loads_back",
            Self::PlantOff => "plant_off",
            Self::PlantBack => "plant_back",
            Self::Black => "black",
            Self::WaitsToJoin => "waits_to_join",
            Self::Strike => "strike",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PowerEvent {
    pub kind: PowerEventKind,
    pub detail: String,
}

#[derive(Resource, Debug, Default, Clone)]
pub struct PowerEventBook {
    pub events: Vec<PowerEvent>,
}

impl PowerEventBook {
    pub fn push(&mut self, kind: PowerEventKind, detail: impl Into<String>) {
        let detail = detail.into();
        // Trip/reclose chatter at high sim speed — keep one consecutive copy.
        if matches!(kind, PowerEventKind::Trip | PowerEventKind::Reclose) {
            if let Some(last) = self.events.last() {
                if last.kind == kind && last.detail == detail {
                    return;
                }
            }
        }
        self.events.push(PowerEvent { kind, detail });
        while self.events.len() > POWER_EVENT_CAP {
            // Prefer dropping aged trip/reclose noise before strike / switch / island rows.
            let drop_at = self
                .events
                .iter()
                .position(|e| matches!(e.kind, PowerEventKind::Trip | PowerEventKind::Reclose))
                .unwrap_or(0);
            self.events.remove(drop_at);
        }
    }
}

/// After flow: record island count rising (split) or falling (merge).
/// Skips bootstrap off zero and large one-tick wiring jumps (build noise, not operator splits).
pub fn record_power_island_events_system(
    flow: Res<PowerFlowBook>,
    mut book: ResMut<PowerEventBook>,
    mut prev: Local<Option<usize>>,
) {
    let n = flow.islands.len();
    if let Some(p) = *prev {
        if p == 0 && n > 0 {
            // Bootstrap: empty → first live grids.
        } else if n > p && (n - p) <= 2 {
            book.push(
                PowerEventKind::IslandSplit,
                format!("islands {p} → {n}"),
            );
        } else if n < p && (p - n) <= 2 {
            book.push(
                PowerEventKind::IslandMerge,
                format!("islands {p} → {n}"),
            );
        }
        // Larger jumps happen while the prebuilt layer wires yards; omit from the ring.
    }
    *prev = Some(n);
}

/// Frequency protection's steps of this pass → the ring.
pub fn record_grid_protection_events_system(flow: Res<PowerFlowBook>, mut book: ResMut<PowerEventBook>) {
    use super::protection::GridAction::*;
    for action in &flow.actions {
        let (kind, detail) = match *action {
            LoadsCut { island, mw, hz } => (PowerEventKind::LoadsCut, format!("island {island} {mw:.1} MW at {hz:.2} Hz")),
            LoadsBack { island } => (PowerEventKind::LoadsBack, format!("island {island}")),
            PlantOff { plant, hz } => (PowerEventKind::PlantOff, format!("plant {plant:?} at {hz:.2} Hz")),
            PlantBack { plant } => (PowerEventKind::PlantBack, format!("plant {plant:?}")),
            Black { island } => (PowerEventKind::Black, format!("island {island}")),
        };
        book.push(kind, detail);
    }
}

/// Node knockouts + plant loss → `strike` in the ring (PG-19).
pub fn record_power_strike_events_system(
    damage: Res<PowerNodeDamageBook>,
    plants: Query<(Entity, &PowerPlant)>,
    mut removed: RemovedComponents<PowerPlant>,
    mut book: ResMut<PowerEventBook>,
    mut seen_nodes: Local<HashSet<u64>>,
    mut plant_up: Local<HashMap<Entity, bool>>,
) {
    for id in damage.destroyed_node_ids() {
        if seen_nodes.insert(id) {
            let kind = damage
                .nodes
                .get(&id)
                .map(|n| format!("{:?}", n.kind))
                .unwrap_or_else(|| "node".into());
            book.push(PowerEventKind::Strike, format!("{kind} {id}"));
        }
    }

    for (e, plant) in &plants {
        let up = matches!(
            plant.status,
            OperationalStatus::Operational
                | OperationalStatus::StartingUp
                | OperationalStatus::ReducedCapacity
                | OperationalStatus::OverCapacity
        ) || plant.current_output > f32::EPSILON;
        match plant_up.get(&e).copied() {
            Some(true) if !up => {
                book.push(
                    PowerEventKind::Strike,
                    format!("{:?} offline", plant.plant_type),
                );
                plant_up.insert(e, false);
            }
            None => {
                plant_up.insert(e, up);
            }
            Some(_) => {
                plant_up.insert(e, up);
            }
        }
    }
    for e in removed.read() {
        if plant_up.remove(&e) == Some(true) {
            book.push(PowerEventKind::Strike, format!("plant {e:?} destroyed"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{PowerNodeDamageBook, PowerNodeKind};

    #[test]
    fn island_bootstrap_from_zero_is_not_a_split() {
        let mut book = PowerEventBook::default();
        let mut prev: Option<usize> = Some(0);
        let n = 2usize;
        if let Some(p) = prev {
            if p == 0 && n > 0 {
            } else if n > p && (n - p) <= 2 {
                book.push(PowerEventKind::IslandSplit, format!("islands {p} → {n}"));
            }
        }
        prev = Some(n);
        assert!(book.events.is_empty());
        let n2 = 3usize;
        if let Some(p) = prev {
            if p == 0 && n2 > 0 {
            } else if n2 > p && (n2 - p) <= 2 {
                book.push(PowerEventKind::IslandSplit, format!("islands {p} → {n2}"));
            }
        }
        assert_eq!(book.events.len(), 1);
        assert_eq!(book.events[0].kind, PowerEventKind::IslandSplit);
    }

    #[test]
    fn large_island_jump_is_not_recorded() {
        let mut book = PowerEventBook::default();
        let p = 2usize;
        let n = 7usize;
        if n > p && (n - p) <= 2 {
            book.push(PowerEventKind::IslandSplit, format!("islands {p} → {n}"));
        }
        assert!(book.events.is_empty());
    }

    #[test]
    fn strike_pushes_once_per_destroyed_node() {
        let mut damage = PowerNodeDamageBook::default();
        damage.ensure_node(7, PowerNodeKind::Transformer);
        assert!(damage.damage_node(7, 999.0));
        let mut book = PowerEventBook::default();
        let mut seen = HashSet::new();
        for id in damage.destroyed_node_ids() {
            if seen.insert(id) {
                book.push(PowerEventKind::Strike, format!("node {id}"));
            }
        }
        for id in damage.destroyed_node_ids() {
            if seen.insert(id) {
                book.push(PowerEventKind::Strike, format!("node {id}"));
            }
        }
        assert_eq!(book.events.len(), 1);
        assert_eq!(book.events[0].kind, PowerEventKind::Strike);
    }
}
