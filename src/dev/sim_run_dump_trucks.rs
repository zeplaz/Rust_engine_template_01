//! Truck track dump series (debug only, counts no verdicts): where each road truck is drawn, how
//! far its order-sim leg has got, and what the card would say, sampled over sim ticks, so a truck
//! that stands still while it "has a speed" can be charted (`tools/sim_review/chart_trucks.py`).
//! Presentation domain only: reads truck proxies and the order sim, writes its own series.

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::plugin::LogisticsOrderSimRes;
use crate::economy::logistics::orders::model::VehiclePhase;
use crate::entities::components::Waypoints;
use crate::presentation::TruckPresentation;
use crate::systems::navigation::{polyline_length, TruckMotionLeg};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim steps between samples.
const SAMPLE_EVERY_STEPS: u64 = 2;
/// Samples kept per truck (oldest dropped).
const SAMPLES_KEPT: usize = 5_000;
/// Trucks tracked (lowest vehicle ids).
const TRUCKS_TRACKED: usize = 32;

/// Per-truck samples: `[tick, x_tiles, z_tiles, draw_f, order_f, leg_total, route_m, version, phase]`.
#[derive(Resource, Debug, Default)]
pub struct TruckTrackDumpSeries {
    last_tick: Option<u64>,
    by_vehicle: BTreeMap<u32, VecDeque<Value>>,
}

fn sample_truck_track(
    clock: Option<Res<SimStepClock>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    trucks: Query<(&TruckPresentation, &Transform, &Waypoints, &TruckMotionLeg)>,
    mut s: ResMut<TruckTrackDumpSeries>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    let (Some(clock), Some(sim)) = (clock, sim) else {
        return;
    };
    let tick = clock.steps;
    if s.last_tick.is_some_and(|t| tick < t + SAMPLE_EVERY_STEPS) {
        return;
    }
    s.last_tick = Some(tick);
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut rows: Vec<_> = trucks.iter().filter(|(p, ..)| p.wagons == 0).collect();
    rows.sort_by_key(|(p, ..)| p.vehicle_id.0);
    for (p, tf, wp, leg) in rows.into_iter().take(TRUCKS_TRACKED) {
        let Some(v) = sim.sim.vehicles.get(&p.vehicle_id) else {
            continue;
        };
        let (order_f, total) = match &v.phase {
            VehiclePhase::ToPickup(l) | VehiclePhase::Hauling(l) | VehiclePhase::Returning(l) => (l.fraction(), l.total),
            VehiclePhase::Loading(l) | VehiclePhase::Unloading(l) => (l.fraction(), l.total),
            VehiclePhase::Idle => (0.0, 0),
        };
        let q = s.by_vehicle.entry(p.vehicle_id.0).or_default();
        let row = json!([
            tick,
            tf.translation.x / tm,
            tf.translation.y / tm,
            leg.draw_fraction,
            order_f,
            total,
            polyline_length(&wp.points),
            leg.route_version,
            v.phase.label(),
        ]);
        // A parked truck keeps the first and the latest sample of its stay.
        let parked = |r: &Value| r[8] == "idle" && (1..=2usize).all(|c| r[c] == row[c]);
        if row[8] == "idle" && q.len() >= 2 && q.range(q.len() - 2..).all(parked) {
            q.pop_back();
        } else if q.len() >= SAMPLES_KEPT {
            q.pop_front();
        }
        q.push_back(row);
    }
}

/// Writes the `truck_track` section.
pub fn dump_truck_track_section(arm: Res<SimDumpArm>, s: Res<TruckTrackDumpSeries>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "truck_track",
        json!({
            "columns": ["tick", "x_tiles", "z_tiles", "draw_f", "order_f", "leg_total_ticks", "route_m", "route_version", "phase"],
            "sample_every_steps": SAMPLE_EVERY_STEPS,
            "trucks": s.by_vehicle.iter().map(|(id, q)| (id.to_string(), Value::Array(q.iter().cloned().collect()))).collect::<serde_json::Map<_, _>>(),
        }),
    );
}

/// Writes the `truck_stuck` section: the stuck-truck watchdog's ladder counts and recent rungs, and
/// every truck held by its road trip with the reason and the stretch it stands on.
pub fn dump_truck_stuck_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::economy::logistics::orders::stuck_watchdog::TruckStuckBook>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(book) = book else {
        return;
    };
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let held: Vec<Value> = sim.iter().flat_map(|s| s.sim.vehicles.values()).filter_map(|v| {
        let trip = v.road_trip.as_ref().filter(|t| t.is_held())?;
        let p = trip.confirmed_pose_m();
        Some(json!({
            "id": v.id.0, "from": trip.pair().0.0, "to": trip.pair().1.0, "tile": [p[0] / tm, p[1] / tm],
            "reason": trip.hold_reason.map_or("waiting for a route", |r| r.label()),
            "span": trip.provenance.get(trip.segment).map(|s| format!("{s:?}")),
        }))
    }).collect();
    dump.put_value(
        "truck_stuck",
        json!({
            "watching": book.tracks.len(),
            "replans": book.replans,
            "reseats": book.reseats,
            "recalls": book.recalls,
            "reseat_failed": book.reseat_failed,
            "held": held,
            "events": book.events.iter().map(|(t, v, r)| json!([t, v.0, r.label()])).collect::<Vec<_>>(),
        }),
    );
}

/// Collector; registered by `SimRunDumpPlugin` (which owns the debug / feature gate).
pub struct TruckTrackDumpPlugin;

impl Plugin for TruckTrackDumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TruckTrackDumpSeries>().add_systems(Last, sample_truck_track);
    }
}
