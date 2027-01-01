//! GRID-SHED: how an island saves itself by frequency.
//!
//! - Street lamps dim and go off before any load is cut, and come back last. Protected ones stay.
//! - Below `cut_hz` loads are cut in steps, lowest rank first, until supply holds. Unranked loads
//!   (towns, essential plants) go last and share what is left equally, so a town goes partly dark.
//! - Outside the plant band for the delay, plants leave the grid and wait before they run up again.
//!   Too slow a rescue therefore ends in a black island.
//! - A black island waits for a plant of a kind in `starts_alone`, or a line to a live grid. The
//!   other plants follow once it runs (GRID-START). A grid that never ran takes any first plant.
//! - Steady again, loads come back in the opposite order, no faster than the plants can follow.
//! - Two live islands join only when their frequencies are close ([`join_blocked`]).
//!
//! Pure rules. [`super::flow::PowerFlowBook`] owns the state, in fixed simulation steps.
use std::sync::LazyLock;

use bevy::prelude::Entity;
use serde::{Deserialize, Serialize};

use super::lamp_load::LampMw;
use super::power_states::PowerPlantType;

#[derive(Deserialize)]
pub(super) struct Tuning {
    cut_hz: f32,
    cut_every_s: f32,
    cut_step: f32,
    plant_low_hz: f32,
    plant_high_hz: f32,
    low_delay_s: f32,
    high_delay_s: f32,
    pub(super) plant_wait_s: f32,
    starts_alone: Vec<PowerPlantType>,
    pub(super) bypass_hz: f32,
    pub(super) bypass_rate: f32,
    back_hz: f32,
    back_every_s: f32,
    back_step: f32,
    back_dip_hz: f32,
    back_reserve: f32,
    lamps_dim_hz: f32,
    lamps_dim_s: f32,
    lamps_back_hz: f32,
    lamps_back_s: f32,
    join_hz: f32,
}

pub(super) static TUNING: LazyLock<Tuning> =
    LazyLock::new(|| ron::from_str(include_str!("protection.ron")).expect("valid grid protection tuning"));

/// Kinds of plant that can run up on a black grid.
#[must_use]
pub fn starters() -> &'static [PowerPlantType] {
    &TUNING.starts_alone
}

/// What is left of the wait of a plant that is ready and lacks only a live grid. Above zero, so
/// the plant still counts as off the grid, also after a save.
pub(super) const READY_S: f32 = 1e-3;

/// Relay clocks. Every plant of an island carries the same values, so a split inherits them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelayState {
    /// Seconds the island has been outside the plant band.
    pub low_s: f32,
    pub high_s: f32,
    /// Seconds since loads were last cut or given back.
    pub steady_s: f32,
    /// Seconds this plant still stays off the grid; 0 = connected.
    pub wait_s: f32,
    /// The plant had no output to give, so it does not hold the grid up.
    pub idle: bool,
    /// How far street lamps are turned down: 0 = full, 1 = off.
    pub lamps_off: f32,
}

impl RelayState {
    /// Islands that merge keep the more urgent clock.
    pub(super) fn merge(self, other: Self) -> Self {
        Self {
            low_s: self.low_s.max(other.low_s),
            high_s: self.high_s.max(other.high_s),
            steady_s: self.steady_s.min(other.steady_s),
            wait_s: 0.0,
            idle: false,
            lamps_off: self.lamps_off.max(other.lamps_off),
        }
    }
}

/// A live load as protection sees it: `cut` is the share of its demand that is switched off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CutLoad {
    pub entity: Entity,
    pub demand: f32,
    pub ranked: bool,
    pub cut: f32,
}

/// What protection did this pass, for the event ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridAction {
    LoadsCut { island: u32, mw: f32, hz: f32 },
    LoadsBack { island: u32 },
    PlantOff { plant: Entity, hz: f32 },
    PlantBack { plant: Entity },
    Black { island: u32 },
}

pub(super) fn drawn_mw(loads: &[CutLoad]) -> f32 {
    loads.iter().map(|l| l.demand * (1.0 - l.cut)).sum()
}

/// Switch off `mw`. `loads` stand in cutting order: ranked first, unranked last.
fn cut_mw(loads: &mut [CutLoad], mut mw: f32) {
    for l in loads.iter_mut().filter(|l| l.ranked) {
        let take = mw.min(l.demand * (1.0 - l.cut));
        l.cut = (l.cut + take / l.demand).min(1.0);
        mw -= take;
    }
    let left: f32 = loads.iter().filter(|l| !l.ranked).map(|l| l.demand * (1.0 - l.cut)).sum();
    if mw > f32::EPSILON && left > f32::EPSILON {
        let share = (mw / left).min(1.0);
        for l in loads.iter_mut().filter(|l| !l.ranked) {
            l.cut += (1.0 - l.cut) * share;
        }
    }
}

/// Switch `mw` back on, in the opposite order.
fn give_back_mw(loads: &mut [CutLoad], mut mw: f32) {
    let cut: f32 = loads.iter().filter(|l| !l.ranked).map(|l| l.demand * l.cut).sum();
    if cut > f32::EPSILON {
        let share = (mw / cut).min(1.0);
        for l in loads.iter_mut().filter(|l| !l.ranked) {
            l.cut *= 1.0 - share;
        }
        mw -= cut * share;
    }
    for l in loads.iter_mut().rev().filter(|l| l.ranked) {
        let take = mw.min(l.demand * l.cut);
        l.cut = (l.cut - take / l.demand).max(0.0);
        mw -= take;
    }
    // A sliver left by rounding would keep the building marked as cut.
    for l in loads.iter_mut().filter(|l| l.cut < 1e-3) {
        l.cut = 0.0;
    }
}

/// An island's state after one step of the governor.
#[derive(Clone, Copy, Default)]
pub(super) struct Island {
    pub id: u32,
    /// What its street lamps ask for.
    pub lamps: LampMw,
    pub hz: f32,
    pub generation: f32,
    pub capacity: f32,
    pub stored_mw_s: f32,
    /// How fast the plants can raise output together; infinite when one has no limit.
    pub ramp_mw_s: f32,
}

/// Which plants have to leave the grid after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlantTrip {
    None,
    /// Too slow: all of them.
    All,
    /// Too fast: the costliest one that runs.
    Last,
}

/// One protection step: cut or give back loads, and say which plants leave.
pub(super) fn step(
    relay: &mut RelayState,
    island: Island,
    loads: &mut [CutLoad],
    dt: f32,
    actions: &mut Vec<GridAction>,
) -> PlantTrip {
    let t = &*TUNING;
    let total: f32 = loads.iter().map(|l| l.demand).sum();
    let drawn = drawn_mw(loads) + island.lamps.drawn(1.0 - relay.lamps_off);
    // Capped so a long quiet spell and a saved one read the same.
    relay.steady_s = (relay.steady_s + dt).min(t.back_every_s);
    // Tolerances: a clock that sums steps of 0.2 s must not wait one step more.
    let due = |clock: f32, limit: f32| clock >= limit - 1e-3;
    let missing = drawn - island.generation;
    if island.hz < t.cut_hz && missing > 0.0 {
        if island.lamps.plain > 0.0 && relay.lamps_off < 1.0 {
            // One step to see whether the lamps alone were enough.
            relay.lamps_off = 1.0;
        } else if due(relay.steady_s, t.cut_every_s) && drawn > f32::EPSILON {
            let first = due(relay.steady_s, t.back_every_s);
            let mw = (missing + t.back_reserve * total).min(t.cut_step * total);
            cut_mw(loads, mw);
            relay.steady_s = 0.0;
            if first {
                actions.push(GridAction::LoadsCut { island: island.id, mw, hz: island.hz });
            }
        }
    } else if island.hz >= t.back_hz && due(relay.steady_s, t.back_every_s) && loads.iter().any(|l| l.cut > 0.0) {
        let room = island.capacity * (1.0 - t.back_reserve) - drawn;
        // A step D that the plants cover at `ramp` dips the grid by about 50 D^2 / (4 E ramp).
        let follow = (t.back_dip_hz * 4.0 * island.stored_mw_s * island.ramp_mw_s / 50.0).sqrt().max(island.ramp_mw_s * dt);
        let mw = (t.back_step * total).min(room).min(follow);
        if mw > 1e-4 {
            give_back_mw(loads, mw);
            relay.steady_s = 0.0;
            if loads.iter().all(|l| l.cut <= 0.0) {
                actions.push(GridAction::LoadsBack { island: island.id });
            }
        }
    }
    relay.lamps_off = if loads.iter().any(|l| l.cut > 0.0) {
        1.0
    } else if island.hz < t.lamps_dim_hz {
        (relay.lamps_off + dt / t.lamps_dim_s).min(1.0)
    } else if island.hz >= t.lamps_back_hz && drawn < island.capacity * (1.0 - t.back_reserve) {
        (relay.lamps_off - dt / t.lamps_back_s).max(0.0)
    } else {
        relay.lamps_off
    };
    relay.low_s = if island.hz <= t.plant_low_hz { relay.low_s + dt } else { 0.0 };
    relay.high_s = if island.hz >= t.plant_high_hz { relay.high_s + dt } else { 0.0 };
    if due(relay.low_s, t.low_delay_s) {
        PlantTrip::All
    } else if due(relay.high_s, t.high_delay_s) {
        relay.high_s = 0.0;
        PlantTrip::Last
    } else {
        PlantTrip::None
    }
}

/// Difference in Hz that keeps two islands apart; `None` when they may join. A black island may
/// always be picked up.
#[must_use]
pub fn join_blocked(a_hz: f32, b_hz: f32) -> Option<f32> {
    let apart = (a_hz - b_hz).abs();
    (a_hz > 0.0 && b_hz > 0.0 && apart > TUNING.join_hz).then_some(apart)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(bits: u64, demand: f32, ranked: bool) -> CutLoad {
        CutLoad { entity: Entity::from_bits(bits), demand, ranked, cut: 0.0 }
    }

    #[test]
    fn ranked_loads_go_first_and_return_last() {
        let mut loads = [load(1, 10.0, true), load(2, 10.0, true), load(3, 30.0, false), load(4, 10.0, false)];
        cut_mw(&mut loads, 15.0);
        assert_eq!(loads.map(|l| l.cut), [1.0, 0.5, 0.0, 0.0]);
        cut_mw(&mut loads, 25.0);
        assert_eq!(loads.map(|l| l.cut), [1.0, 1.0, 0.5, 0.5], "towns share the rest");
        give_back_mw(&mut loads, 25.0);
        assert_eq!(loads.map(|l| l.cut), [1.0, 0.5, 0.0, 0.0]);
        give_back_mw(&mut loads, 99.0);
        assert!(loads.iter().all(|l| l.cut == 0.0));
    }

    #[test]
    fn only_two_live_islands_must_run_in_step() {
        assert!(join_blocked(50.0, 49.9).is_none());
        assert!((join_blocked(50.0, 49.4).unwrap() - 0.6).abs() < 1e-4);
        assert!(join_blocked(50.0, 0.0).is_none());
    }
}
