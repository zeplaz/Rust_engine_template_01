//! Rail dump series (PLAN-RAIL-v2 RL-10; debug only, counts no verdicts): where every train is
//! along its leg over sim ticks, which trains stand at a signal, yard queues and the rail / road
//! share of cargo in flight. `tools/sim_review/chart_rail.py` draws the time–distance
//! (string-line) graph, block occupancy, yard queue and mode share from it.
//!
//! [`RailTrackSeries`] is pure (order sim + leg lengths in, rows out), so a headless rail soak
//! writes the same `rail_track` section the game does. Logistics domain read-only.

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::model::{SiteId, VehiclePhase};
use crate::economy::logistics::orders::plugin::LogisticsOrderSimRes;
use crate::economy::logistics::orders::sim::LogisticsOrderSim;
use crate::economy::logistics::orders::SiteRailLegBook;
use crate::systems::navigation::polyline_length;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim steps between samples.
pub const RAIL_SAMPLE_EVERY_STEPS: u64 = 5;
/// Samples kept per train / per series (oldest dropped).
const SAMPLES_KEPT: usize = 2400;
/// Trains tracked (lowest vehicle ids).
const TRAINS_TRACKED: usize = 24;

/// Train columns: `[tick, from, to, pos_m, leg_m, phase, held, load]`. `from`/`to` are the leg the
/// train is on (at a yard with no trip: both the yard); `pos_m` runs from `from` (0) to `to`.
pub const TRAIN_COLUMNS: [&str; 8] = ["tick", "from", "to", "pos_m", "leg_m", "phase", "held", "load"];

/// Rail dump series. Pure: fed from the live order sim or a headless one.
#[derive(Resource, Debug, Default)]
pub struct RailTrackSeries {
    last_tick: Option<u64>,
    trains: BTreeMap<u32, VecDeque<Value>>,
    /// `[tick, {yard: trains held at its signal}]`.
    yard_queue: VecDeque<Value>,
    /// `[tick, {cargo: [rail_units, road_units]}]` in flight (hauling).
    mode_share: VecDeque<Value>,
    /// `[tick, {block: train}]` from the sim's signal board (RL-2 on).
    blocks: VecDeque<Value>,
    /// Holds seen per sample, by `(block or leg, cause)`.
    holds: BTreeMap<(String, String), u64>,
}

fn push(q: &mut VecDeque<Value>, v: Value) {
    if q.len() >= SAMPLES_KEPT {
        q.pop_front();
    }
    q.push_back(v);
}

impl RailTrackSeries {
    /// Sample once every [`RAIL_SAMPLE_EVERY_STEPS`]; `leg_m(from, to)` is the rail leg length.
    pub fn sample(&mut self, tick: u64, sim: &LogisticsOrderSim, leg_m: &dyn Fn(SiteId, SiteId) -> Option<f32>) {
        if self.last_tick.is_some_and(|t| tick < t + RAIL_SAMPLE_EVERY_STEPS) {
            return;
        }
        self.last_tick = Some(tick);
        let mut queue: BTreeMap<String, u32> = BTreeMap::new();
        let mut share: BTreeMap<String, [u32; 2]> = BTreeMap::new();
        for v in sim.vehicles.values() {
            if let (VehiclePhase::Hauling(_), Some(a)) = (&v.phase, &v.assignment) {
                share.entry(a.cargo.0.clone()).or_default()[usize::from(!v.mode.is_rail())] += a.load;
            }
        }
        for v in sim.vehicles.values().filter(|v| v.mode.is_rail()).take(TRAINS_TRACKED) {
            let a = v.assignment.as_ref();
            let (from, to, f) = match (&v.phase, a) {
                (VehiclePhase::ToPickup(l), Some(a)) => (v.at, a.source, l.fraction()),
                (VehiclePhase::Loading(_), Some(a)) => (a.source, a.sink, 0.0),
                (VehiclePhase::Hauling(l), Some(a)) => (a.source, a.sink, l.fraction()),
                (VehiclePhase::Unloading(_), Some(a)) => (a.source, a.sink, 1.0),
                _ => (v.at, v.at, 0.0),
            };
            let len = if from == to { 0.0 } else { leg_m(from, to).unwrap_or(0.0) };
            // RD-7: one token per line; the hold is at the leg's yard signal.
            let held = sim.rail_hold(v.id).map(|h| (h.at.label(), h.cause.label())).or_else(|| {
                v.signal_hold.then(|| (format!("{}-{}", from.0, to.0), "line_token"))
            });
            if let Some((at, cause)) = &held {
                *self.holds.entry((at.clone(), (*cause).to_string())).or_default() += 1;
                if f <= 0.0 {
                    *queue.entry(from.0.to_string()).or_default() += 1;
                }
            }
            push(
                self.trains.entry(v.id.0).or_default(),
                json!([tick, from.0, to.0, (f * len * 10.0).round() / 10.0, len.round(), v.phase.label(), held.map(|h| h.1), a.map_or(0, |a| a.load)]),
            );
        }
        push(&mut self.yard_queue, json!([tick, queue]));
        push(&mut self.mode_share, json!([tick, share]));
        let blocks: Vec<_> = sim.rail_board.occupied().map(|(k, t)| json!([k.label(), t.0])).collect();
        push(&mut self.blocks, json!([tick, blocks]));
    }

    /// The `rail_track` dump section.
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "columns": TRAIN_COLUMNS,
            "sample_every_steps": RAIL_SAMPLE_EVERY_STEPS,
            "trains": self.trains.iter().map(|(id, q)| (id.to_string(), json!(q))).collect::<serde_json::Map<_, _>>(),
            "yard_queue": self.yard_queue,
            "mode_share": self.mode_share,
            "blocks": self.blocks,
            "holds": self.holds.iter().map(|((at, cause), n)| json!({"at": at, "cause": cause, "samples": n})).collect::<Vec<_>>(),
        })
    }
}

fn sample_rail_track(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    book: Option<Res<SiteRailLegBook>>,
    mut s: ResMut<RailTrackSeries>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let (Some(clock), Some(sim)) = (clock, sim) else {
        return;
    };
    let leg_m = |a: SiteId, b: SiteId| {
        book.as_ref()?.legs.get(&(a, b)).map(|l| polyline_length(&l.route.points) * TILE_METRES_GAMEPLAY)
    };
    s.sample(clock.steps, &sim.sim, &leg_m);
}

/// Writes the `rail_track` section.
pub fn dump_rail_track_section(arm: Res<SimDumpArm>, s: Res<RailTrackSeries>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value("rail_track", s.to_json());
}

/// Collector; registered by `SimRunDumpPlugin` (which owns the debug / feature gate).
pub struct RailTrackDumpPlugin;

impl Plugin for RailTrackDumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RailTrackSeries>().add_systems(Last, sample_rail_track);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{CargoKind, OwnerId, Priority};
    use crate::economy::logistics::orders::sim::{LogisticsOrderCommand, SimConfig, TravelModel};

    /// Two yards 2.4 km apart by rail, no road.
    struct Line;
    impl TravelModel for Line {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            (from == to).then_some(0)
        }
        fn rail_travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
            Some(if from == to { 0 } else { (2400.0 / speed_mps).ceil() as u32 })
        }
    }

    #[test]
    fn rail_series_tracks_trains_along_the_leg_and_their_holds() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        for (id, n) in [(1, "A"), (2, "B")] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site: SiteId(id), name: n.into() });
        }
        for home in [1, 2] {
            sim.apply(LogisticsOrderCommand::AddTrain { owner: OwnerId::PLAYER, home: SiteId(home), wagons: 4, wagon_capacity: 50, speed_mps: 20.0 });
        }
        for (s, k) in [(1, 2), (2, 1)] {
            sim.apply(LogisticsOrderCommand::SetStock { site: SiteId(s), cargo: CargoKind::new("Gravel"), on_hand: 200 });
            sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER,
                source: SiteId(s),
                sink: SiteId(k),
                cargo: CargoKind::new("Gravel"),
                quantity: 200,
                priority: Priority::Normal,
                vehicle_cap: None,
            });
        }
        let mut series = RailTrackSeries::default();
        for _ in 0..600 {
            sim.tick(&Line);
            series.sample(sim.tick, &sim, &|a, b| (a != b).then_some(2400.0));
        }
        let j = series.to_json();
        let trains = j["trains"].as_object().expect("trains");
        assert_eq!(trains.len(), 2);
        let rows: Vec<&Value> = trains.values().flat_map(|q| q.as_array().expect("rows")).collect();
        assert!(rows.iter().any(|r| r[3].as_f64().is_some_and(|p| p > 100.0 && p < 2300.0)), "a train between the yards");
        assert!(rows.iter().any(|r| !r[6].is_null()), "one train held at the signal");
        assert!(j["mode_share"].as_array().is_some_and(|m| m.iter().any(|r| r[1].get("Gravel").is_some())));
    }
}
