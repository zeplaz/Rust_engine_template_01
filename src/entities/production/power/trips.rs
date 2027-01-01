//! Overload protection: lines and sub / xfmr yards that run over their rating for a sustained
//! window trip open, the grid re-islands around them, and the flow that moves onto the
//! remaining paths can trip those in turn (a cascade).
//!
//! [`update_power_trips_system`] is the one writer of [`PowerTripBook`]. It reads element loading
//! from [`PowerFlowBook`]; `publish_power_attach_book_system` reads the book back and opens the
//! tripped elements, so every consumer (flow, `UtilityConnection`, facility inputs, lights, AD
//! sites) sees the same islands next pass. A tripped element recloses after [`RECLOSE_S`]; if it
//! is still overloaded it trips again after another [`TRIP_AFTER_S`].

use std::collections::HashMap;

use bevy::prelude::*;

use super::flow::{ElementLoading, PowerFlowBook};

/// Seconds an element may run above its rating before protection opens it.
pub const TRIP_AFTER_S: f32 = 5.0;
/// Lockout before an automatic reclose attempt.
pub const RECLOSE_S: f32 = 30.0;
/// Each repeat trip doubles the lockout, up to `RECLOSE_S * 2^RECLOSE_BACKOFF_MAX` (16 min):
/// a permanently overloaded yard re-tripped every 30 s all game (783 trips in one run).
pub const RECLOSE_BACKOFF_MAX: u32 = 5;
/// Seconds without a trip after which an element's repeat count resets.
pub const RECLOSE_RESET_S: f32 = 600.0;

/// Lockout (s) for an element's `shot`-th trip in a row (1 = first).
#[must_use]
pub fn reclose_lockout_s(shot: u32) -> f32 {
    RECLOSE_S * (1u32 << shot.saturating_sub(1).min(RECLOSE_BACKOFF_MAX)) as f32
}

/// A protected grid element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GridElement {
    /// A power link (`UtilityGraphEdge::link_id`).
    Line(u64),
    /// A substation / transformer yard, by its building.
    Yard(Entity),
}

/// Fired when protection opens an element.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct PowerTripEvent {
    pub element: GridElement,
    pub mw: f32,
    pub rating_mw: f32,
}

#[derive(Resource, Debug, Default)]
pub struct PowerTripBook {
    /// Seconds each element has been over its rating without a break.
    pub overload_s: HashMap<GridElement, f32>,
    /// Open elements and the lockout seconds left before they reclose.
    pub tripped: HashMap<GridElement, f32>,
    pub trips_total: u32,
    /// Trips in a row per element and seconds since its last one (backoff state).
    pub repeats: HashMap<GridElement, (u32, f32)>,
}

impl PowerTripBook {
    pub fn tripped_links(&self) -> impl Iterator<Item = u64> + '_ {
        self.tripped.keys().filter_map(|e| match e {
            GridElement::Line(id) => Some(*id),
            GridElement::Yard(_) => None,
        })
    }

    #[must_use]
    pub fn yard_tripped(&self, entity: Entity) -> bool {
        self.tripped.contains_key(&GridElement::Yard(entity))
    }

    /// Advance protection by `dt` seconds over this pass's loadings; returns the new trips.
    pub fn step(
        &mut self,
        dt: f32,
        loadings: impl IntoIterator<Item = (GridElement, ElementLoading)>,
    ) -> Vec<PowerTripEvent> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.tripped.retain(|_, left| {
            *left -= dt;
            *left > 0.0
        });
        self.repeats.retain(|_, (_, since)| {
            *since += dt;
            *since < RECLOSE_RESET_S
        });
        let mut over: HashMap<GridElement, ElementLoading> = HashMap::new();
        for (element, loading) in loadings {
            if loading.overloaded() && !self.tripped.contains_key(&element) {
                over.insert(element, loading);
            }
        }
        self.overload_s.retain(|e, _| over.contains_key(e));
        let mut trips = Vec::new();
        let mut keys: Vec<_> = over.keys().copied().collect();
        keys.sort();
        for element in keys {
            let s = self.overload_s.entry(element).or_insert(0.0);
            *s += dt;
            if *s >= TRIP_AFTER_S {
                let loading = over[&element];
                self.overload_s.remove(&element);
                let shot = self.repeats.get(&element).map_or(1, |(n, _)| n + 1);
                self.repeats.insert(element, (shot, 0.0));
                self.tripped.insert(element, reclose_lockout_s(shot));
                self.trips_total = self.trips_total.saturating_add(1);
                trips.push(PowerTripEvent {
                    element,
                    mw: loading.mw,
                    rating_mw: loading.rating_mw,
                });
            }
        }
        trips
    }
}

/// Step protection on this pass's flow (sim seconds = wall Δt × sim speed).
pub fn update_power_trips_system(
    time: Res<Time>,
    ctrl: Res<crate::systems::sim_control::SimControlState>,
    flow: Res<PowerFlowBook>,
    mut book: ResMut<PowerTripBook>,
    mut writer: MessageWriter<PowerTripEvent>,
    mut events: ResMut<super::events::PowerEventBook>,
) {
    let dt = time.delta_secs().max(0.0) * ctrl.dt_scale();
    let loadings = flow
        .link_loading
        .iter()
        .map(|(&id, &l)| (GridElement::Line(id), l))
        .chain(flow.yard_loading.iter().map(|(&e, &l)| (GridElement::Yard(e), l)));
    for trip in book.step(dt, loadings) {
        let detail = match trip.element {
            GridElement::Line(id) => {
                format!("link {id} {:.1}/{:.1} MW", trip.mw, trip.rating_mw)
            }
            GridElement::Yard(e) => {
                format!("yard {:?} {:.1}/{:.1} MW", e, trip.mw, trip.rating_mw)
            }
        };
        events.push(super::events::PowerEventKind::Trip, detail);
        writer.write(trip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over() -> ElementLoading {
        ElementLoading { mw: 30.0, rating_mw: 20.0 }
    }

    #[test]
    fn repeat_trips_back_off_then_reset() {
        assert_eq!(reclose_lockout_s(1), RECLOSE_S);
        assert_eq!(reclose_lockout_s(2), 2.0 * RECLOSE_S);
        assert_eq!(reclose_lockout_s(50), RECLOSE_S * 32.0, "capped");
        let mut book = PowerTripBook::default();
        let e = GridElement::Line(9);
        let hot = ElementLoading { mw: 30.0, rating_mw: 10.0 };
        book.step(TRIP_AFTER_S, [(e, hot)]);
        assert!((book.tripped[&e] - RECLOSE_S).abs() < 1e-3);
        book.step(RECLOSE_S, []);
        assert!(!book.tripped.contains_key(&e), "recloses");
        book.step(TRIP_AFTER_S, [(e, hot)]);
        assert!((book.tripped[&e] - 2.0 * RECLOSE_S).abs() < 1e-3, "second trip locks out twice as long");
        book.step(RECLOSE_RESET_S, []);
        book.step(TRIP_AFTER_S, [(e, hot)]);
        assert!((book.tripped[&e] - RECLOSE_S).abs() < 1e-3, "quiet spell resets the count");
    }

    #[test]
    fn sustained_overload_trips_then_recloses() {
        let mut book = PowerTripBook::default();
        let line = GridElement::Line(7);
        assert!(book.step(4.0, [(line, over())]).is_empty(), "4 s is inside the window");
        let trips = book.step(1.0, [(line, over())]);
        assert_eq!(trips.len(), 1);
        assert_eq!(book.tripped_links().collect::<Vec<_>>(), [7]);
        book.step(RECLOSE_S - 1.0, []);
        assert!(book.tripped.contains_key(&line), "still locked out");
        book.step(1.0, []);
        assert!(book.tripped.is_empty(), "recloses after the lockout");
        assert_eq!(book.trips_total, 1);
    }

    #[test]
    fn a_dip_below_rating_resets_the_window() {
        let mut book = PowerTripBook::default();
        let yard = GridElement::Yard(Entity::from_bits(5));
        book.step(4.0, [(yard, over())]);
        book.step(1.0, [(yard, ElementLoading { mw: 10.0, rating_mw: 20.0 })]);
        assert!(book.step(4.0, [(yard, over())]).is_empty());
        assert!(book.tripped.is_empty());
        assert!(book.step(0.0, [(GridElement::Line(1), ElementLoading { mw: 99.0, rating_mw: 0.0 })]).is_empty(), "unrated never trips");
    }

    /// Plant -> two parallel LV paths -> a 30 MW load (LV rated 20 MW). The path the flow takes
    /// trips, the load moves onto the other path, that trips too: the load is islanded. Then the
    /// first path recloses, carries the load again, and trips again.
    #[test]
    fn overload_cascades_across_parallel_paths() {
        use crate::entities::production::power::{compute_power_flow, FlowLoad, FlowSource, PowerPlantType};
        use crate::infrastructure::utility::graph::test_power_graph;
        use crate::infrastructure::utility::powered_utility_node_ids_with_buses;
        use crate::infrastructure::utility::{PowerBus, PowerBusRole};
        use crate::infrastructure::{PowerAttachBook, VoltageClass::Low};

        let g = test_power_graph(&[
            ("plant_0_0", "pwr_10_0", Low),
            ("pwr_10_0", "pwr_20_0", Low),
            ("plant_0_0", "pwr_10_10", Low),
            ("pwr_10_10", "pwr_20_0", Low),
        ]);
        let node = |k: &str| g.nodes.iter().find(|n| n.key == k).unwrap().id;
        let (plant, load) = (Entity::from_bits(1), Entity::from_bits(2));
        let mut trips = PowerTripBook::default();
        let pass = |trips: &mut PowerTripBook| {
            let mut attach = PowerAttachBook::default();
            attach.attach.insert(plant, vec![node("plant_0_0")]);
            attach.attach.insert(load, vec![node("pwr_20_0")]);
            attach.buses = vec![PowerBus::new(PowerBusRole::Plant, vec![node("plant_0_0")])];
            attach.blocked_links = trips.tripped_links().collect();
            attach.powered = powered_utility_node_ids_with_buses(&g, &attach.blocked_links, &attach.buses);
            let flow = compute_power_flow(
                &g,
                &attach,
                &[FlowSource { entity: plant, kind: PowerPlantType::Gas, available_mw: 100.0 }],
                &[FlowLoad { entity: load, demand_mw: 30.0, shed_rank: None, motors: false }],
            );
            let loadings: Vec<_> =
                flow.link_loading.iter().map(|(&id, &l)| (GridElement::Line(id), l)).collect();
            let fired = trips.step(1.0, loadings);
            (flow.building(load).unwrap().served_mw, fired.len())
        };
        let mut tripped_at = Vec::new();
        let mut served = Vec::new();
        for t in 1..=40 {
            let (s, fired) = pass(&mut trips);
            served.push(s);
            if fired > 0 {
                tripped_at.push((t, trips.tripped_links().count()));
            }
        }
        // t=5: first path (links 1, 2) trips; t=10: second path trips; t=40: first path, reclosed
        // at t=35, trips again.
        assert_eq!(tripped_at, [(5, 2), (10, 4), (40, 2)], "served: {served:?}");
        assert_eq!(served[5], 30.0, "rerouted onto the second path");
        assert_eq!(served[11], 0.0, "both paths open: the load is islanded");
        assert_eq!(served[35], 30.0, "reclosed path carries it again");
        assert_eq!(trips.trips_total, 6);
    }
}

