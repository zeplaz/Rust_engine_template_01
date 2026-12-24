//! Evidence numbers the FA-1, RD-10 and FA-7 reviews read (debug only, counts no verdicts).
//! Published state only; the only state kept is the bounded run-long series.

use std::collections::{BTreeMap, VecDeque};

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::dev::sim_run_dump::{sim_dump_enabled, SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::{SiteId, SiteLegRouteBook};
use crate::economy::logistics::road_condition::{parse_tile, RoadConditionBook};
use crate::economy::logistics::road_flow::RoadFlowBook;
use crate::economy::logistics::routes::{RoadSpan, RoadSpanState, TruckRoadNetwork, TruckRoute};
use crate::infrastructure::RoadTier;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};
use crate::systems::water::{FloodRouteBlockBook, SurfaceWaterField};

/// Road sections listed; the totals cover the rest.
const ROAD_ROWS: usize = 40;
/// Water shallower than this is a film, not a flooded road.
const WET_ROAD_M: f32 = 0.05;

/// Damaged or flooded road edges, slowest first, plus totals. `depth_at` is `None` without water
/// data. Depth is the deepest tile on the straight head to tail line.
fn road_sections(
    directory: &TransportEdgeDirectory,
    book: &RoadConditionBook,
    flood: Option<&FloodRouteBlockBook>,
    depth_at: &dyn Fn(i32, i32) -> Option<f32>,
) -> Value {
    let (mut edges, mut damaged, mut washed, mut blocked, mut wet, mut muddy) = (0, 0, 0, 0, 0, 0);
    let mut deepest: Option<f32> = None;
    let mut rows = Vec::new();
    for (id, meta) in &directory.by_edge {
        let (Some(tier), Some(a), Some(b)) =
            (RoadTier::from_profile_id(&meta.profile), parse_tile(&meta.head_key), parse_tile(&meta.tail_key))
        else {
            continue;
        };
        edges += 1;
        let steps = (b - a).abs().max_element().max(1);
        let depth = (0..=steps)
            .filter_map(|i| {
                let p = a.as_vec2().lerp(b.as_vec2(), i as f32 / steps as f32).round().as_ivec2();
                depth_at(p.x, p.y)
            })
            .reduce(f32::max);
        let closed = flood.is_some_and(|f| f.blocks_key(&meta.head_key) || f.blocks_key(&meta.tail_key));
        let damage = book.damage(*id);
        let under = depth.is_some_and(|d| d > WET_ROAD_M);
        damaged += usize::from(damage > 0.0);
        washed += usize::from(book.washed_out(*id));
        blocked += usize::from(closed);
        wet += usize::from(under);
        muddy += usize::from(book.muddy(*id));
        deepest = depth.into_iter().chain(deepest).reduce(f32::max);
        if damage > 0.0 || closed || under {
            let mul = book.time_mul(*id);
            rows.push((mul, damage, depth.unwrap_or(0.0), id.0, json!({
                "edge": id.0, "tier": tier.label(), "from": [a.x, a.y], "to": [b.x, b.y],
                "damage": damage, "flood_depth_m": depth, "flood_blocked": closed, "time_mul": mul,
            })));
        }
    }
    rows.sort_by(|x, y| {
        y.0.total_cmp(&x.0).then(y.1.total_cmp(&x.1)).then(y.2.total_cmp(&x.2)).then(x.3.cmp(&y.3))
    });
    json!({
        "totals": {
            "road_edges": edges, "damaged": damaged, "washed_out": washed, "flood_blocked": blocked,
            "under_water": wet, "muddy": muddy, "max_depth_m": deepest, "listed_of": rows.len(),
        },
        "rows": rows.into_iter().take(ROAD_ROWS).map(|r| r.4).collect::<Vec<_>>(),
    })
}

/// Writes the `road_sections` section (FA-1).
pub fn dump_road_sections_section(
    arm: Res<SimDumpArm>,
    directory: Option<Res<TransportEdgeDirectory>>,
    book: Option<Res<RoadConditionBook>>,
    flood: Option<Res<FloodRouteBlockBook>>,
    field: Option<Res<SurfaceWaterField>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let (Some(directory), Some(book)) = (directory, book) else {
        return;
    };
    let depth = |x: i32, z: i32| field.as_deref().and_then(|f| f.depth_at_world(x, z));
    dump.put_value("road_sections", road_sections(&directory, &book, flood.as_deref(), &depth));
}

/// Leg routes followed for before / after times.
const ROUTES_TRACKED: usize = 6;
/// Changes kept per route, the first (baseline) included.
const ROUTE_CHANGES_KEPT: usize = 12;
/// A travel time has changed once it moves by this share.
const ROUTE_TIME_STEP: f32 = 0.05;
/// Sim ticks between looks at the legs.
const ROUTE_SAMPLE_TICKS: u64 = 60;
/// Truck speed the times are quoted at (as the `roads` section).
const TRUCK_MPS: f32 = 12.0;

struct RouteChange {
    time_s: Option<f32>,
    edges: Vec<u64>,
    profiles: Vec<String>,
    row: Value,
}

/// A planned way timed on the speeds its roads have now; `Err` says why it cannot be driven.
/// Off-road and site access stretches keep their planned speed.
fn time_now_s(route: &TruckRoute, state: &dyn Fn(&RoadSpan) -> RoadSpanState) -> Result<f32, &'static str> {
    if route.points.len() < 2 {
        return Err("no_route");
    }
    let mut now = route.clone();
    for (cap, span) in now.caps_mps.iter_mut().zip(&route.provenance) {
        if !matches!(span, RoadSpan::Edge { .. }) {
            continue;
        }
        match state(span) {
            RoadSpanState::Open(speed) => *cap = speed,
            RoadSpanState::Blocked => return Err("blocked"),
            RoadSpanState::Gone => return Err("gone"),
        }
    }
    Ok(now.time_s(TRUCK_MPS))
}

#[derive(Default)]
pub struct RouteTimeLog {
    routes: BTreeMap<(SiteId, SiteId), Vec<RouteChange>>,
    last_sample: Option<u64>,
}

impl RouteTimeLog {
    fn sample(&mut self, tick: u64, legs: &SiteLegRouteBook, flow: Option<&RoadFlowBook>, condition: Option<&RoadConditionBook>) {
        let edge_ids = |key: &(SiteId, SiteId)| -> Vec<u64> {
            legs.legs.get(key).map_or_else(Vec::new, |l| {
                l.route
                    .provenance
                    .iter()
                    .filter_map(|s| match s {
                        RoadSpan::Edge { id, .. } => Some(id.0),
                        _ => None,
                    })
                    .collect()
            })
        };
        // Busiest = the highest volume on any edge of the route.
        let load = |key: &(SiteId, SiteId)| {
            edge_ids(key)
                .iter()
                .filter_map(|id| flow?.by_edge.get(&TransportEdgeId(*id)))
                .fold(0.0_f32, |m, e| m.max(e.veh_h))
        };
        let mut fresh: Vec<_> = legs
            .legs
            .iter()
            .filter(|(k, l)| !self.routes.contains_key(*k) && !legs.pending.contains(*k) && l.failed_plans == 0)
            .filter(|(k, _)| !edge_ids(k).is_empty())
            .map(|(k, l)| (load(k), l.last_used_tick, *k))
            .collect();
        fresh.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        for (veh_h, _, key) in fresh {
            if self.routes.len() >= ROUTES_TRACKED {
                // Only a route with nothing to compare and no traffic gives up its slot.
                let idle = self.routes.iter().find(|(k, c)| c.len() < 2 && load(k) <= 0.0).map(|(k, _)| *k);
                match idle {
                    Some(k) if veh_h > 0.0 => self.routes.remove(&k),
                    _ => break,
                };
            }
            self.routes.insert(key, Vec::new());
        }
        for (key, changes) in &mut self.routes {
            let Some(leg) = legs.legs.get(key).filter(|_| !legs.pending.contains(key)) else {
                continue;
            };
            let edges = edge_ids(key);
            let time_s = (leg.failed_plans == 0).then(|| leg.route.time_s(TRUCK_MPS));
            let mut profiles: Vec<String> = leg
                .route
                .provenance
                .iter()
                .filter_map(|s| match s {
                    RoadSpan::Edge { profile, .. } => Some(profile.clone()),
                    _ => None,
                })
                .collect();
            profiles.sort();
            profiles.dedup();
            let last = changes.last();
            let moved = last.is_none_or(|p| match (p.time_s, time_s) {
                (Some(a), Some(b)) => (b - a).abs() > a.max(1.0) * ROUTE_TIME_STEP || p.profiles != profiles,
                (a, b) => a.is_some() != b.is_some(),
            });
            if !moved {
                continue;
            }
            // Old and new edges: a detour leaves the damaged road off the new route.
            let (mut mud_mul, mut damage) = (1.0_f32, 0.0_f32);
            for id in edges.iter().chain(last.into_iter().flat_map(|p| &p.edges)) {
                if let Some(c) = condition.and_then(|c| c.by_edge.get(id)) {
                    mud_mul = mud_mul.max(c.mud_mul);
                    damage = damage.max(c.damage);
                }
            }
            let (road_m, offroad_m) = leg.route.road_offroad_m(crate::infrastructure::road_tier_table().offroad_speed_mps());
            let row = json!({
                "tick": tick, "time_s": time_s, "road_m": road_m, "offroad_m": offroad_m,
                "path_changed": last.is_some_and(|p| p.edges != edges),
                "profiles_changed": last.is_some_and(|p| p.profiles != profiles),
                "profiles": profiles, "max_mud_mul": mud_mul, "max_damage": damage,
            });
            if changes.len() >= ROUTE_CHANGES_KEPT {
                changes.remove(1);
            }
            changes.push(RouteChange { time_s, edges, profiles, row });
        }
    }

    /// `changes` are the plans seen; `now` is the latest planned way on today's roads, so damage
    /// shows on a route nothing has planned again.
    fn json(&self, tick: u64, legs: &SiteLegRouteBook, state: &dyn Fn(&RoadSpan) -> RoadSpanState) -> Value {
        let now = |key: &(SiteId, SiteId)| {
            legs.legs.get(key).map(|leg| {
                let time = time_now_s(&leg.route, state);
                json!({
                    "tick": tick, "time_s": time.ok(), "state": time.err().unwrap_or("open"),
                    "planned_tick": leg.planned_tick,
                    "planned_time_s": leg.is_reachable().then(|| leg.route.time_s(TRUCK_MPS)),
                    "awaiting_plan": legs.pending.contains(key),
                })
            })
        };
        json!({
            "speed_mps": TRUCK_MPS,
            "routes": self.routes.iter().map(|(key, c)| json!({
                "from": key.0.0, "to": key.1.0,
                "changes": c.iter().map(|r| &r.row).collect::<Vec<_>>(),
                "now": now(key),
            })).collect::<Vec<_>>(),
        })
    }
}

/// Writes the `road_route_times` section (RD-10).
pub fn dump_road_route_times_section(
    arm: Res<SimDumpArm>,
    legs: Option<Res<SiteLegRouteBook>>,
    flow: Option<Res<RoadFlowBook>>,
    condition: Option<Res<RoadConditionBook>>,
    roads: TruckRoadNetwork,
    mut log: Local<RouteTimeLog>,
    mut dump: ResMut<SimRunDump>,
) {
    if !sim_dump_enabled(None) {
        return;
    }
    let Some(legs) = legs else {
        return;
    };
    if arm.due || log.last_sample.is_none_or(|t| arm.tick >= t + ROUTE_SAMPLE_TICKS) {
        log.last_sample = Some(arm.tick);
        log.sample(arm.tick, &legs, flow.as_deref(), condition.as_deref());
    }
    if arm.due {
        dump.put_value("road_route_times", log.json(arm.tick, &legs, &|span| roads.edge_span_state(span)));
    }
}

/// Sim ticks between flow samples.
const FLOW_SAMPLE_TICKS: u64 = 30;
/// Flow rows kept (oldest dropped); unchanged flows add none.
const FLOW_ROWS_KEPT: usize = 1500;

/// Release flows of the water field, m3/s.
const FLOW_NAMES: [&str; 6] = ["outlet_m3s", "mid_outlet_m3s", "spillway_m3s", "overtop_m3s", "breach_m3s", "turbine_m3s"];

#[derive(Default)]
pub struct FlowSeries {
    rows: VecDeque<(u64, f64, [f32; 6])>,
    last_sample: Option<u64>,
    dropped: u64,
}

impl FlowSeries {
    fn push(&mut self, tick: u64, water_s: f64, flows: [f32; 6]) {
        let flows = flows.map(|q| (q * 10.0).round() / 10.0);
        if self.rows.back().is_some_and(|r| r.2 == flows) {
            return;
        }
        if self.rows.len() >= FLOW_ROWS_KEPT {
            self.rows.pop_front();
            self.dropped += 1;
        }
        self.rows.push_back((tick, water_s, flows));
    }

    fn json(&self) -> Value {
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|(tick, water_s, flows)| {
                let mut row = json!({ "tick": tick, "water_s": water_s });
                for (name, q) in FLOW_NAMES.iter().zip(flows) {
                    row[*name] = json!(q);
                }
                row
            })
            .collect();
        json!({
            "sample_ticks": FLOW_SAMPLE_TICKS, "sampled_to_tick": self.last_sample,
            "dropped": self.dropped, "rows": rows,
        })
    }
}

/// Writes the `water_release_flows` section (FA-7): all dams summed, a row per change.
pub fn dump_water_release_flows_section(
    arm: Res<SimDumpArm>,
    field: Option<Res<SurfaceWaterField>>,
    mut series: Local<FlowSeries>,
    mut dump: ResMut<SimRunDump>,
) {
    if !sim_dump_enabled(None) {
        return;
    }
    let Some(f) = field.filter(|f| f.wired) else {
        return;
    };
    if arm.due || series.last_sample.is_none_or(|t| arm.tick >= t + FLOW_SAMPLE_TICKS) {
        series.last_sample = Some(arm.tick);
        series.push(arm.tick, f.elapsed_s, [
            f.outlet_flow_m3s,
            f.mid_outlet_flow_m3s,
            f.spillway_flow_m3s,
            f.overtopping_flow_m3s,
            f.breach_flow_m3s,
            f.turbine_flow_m3s,
        ]);
    }
    if arm.due {
        dump.put_value("water_release_flows", series.json());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::PlannedLeg;
    use crate::economy::logistics::road_condition::RoadCondition;
    use crate::economy::logistics::routes::TruckRoute;
    use crate::systems::transport::TransportEdgeMeta;

    #[test]
    fn a_damaged_and_a_flooded_road_are_listed_slowest_first_with_depth() {
        let mut dir = TransportEdgeDirectory::default();
        for (id, z) in [(1_u64, 0), (2, 10), (3, 20)] {
            let meta = TransportEdgeMeta {
                profile: RoadTier::Dirt.profile_id().into(),
                head_key: format!("t0_{z}"),
                tail_key: format!("t4_{z}"),
                ..Default::default()
            };
            dir.by_edge.insert(TransportEdgeId(id), meta);
        }
        let mut book = RoadConditionBook::default();
        book.by_edge.insert(2, RoadCondition { profile: String::new(), mud_mul: 1.0, damage: 0.9 });
        // Edge 1 stands in water in its middle only.
        let v = road_sections(&dir, &book, None, &|x, z| Some(if (x, z) == (2, 0) { 1.5 } else { 0.0 }));
        assert_eq!((v["totals"]["road_edges"].as_u64(), v["totals"]["listed_of"].as_u64()), (Some(3), Some(2)));
        assert_eq!(v["rows"][0]["edge"], 2);
        assert_eq!(v["rows"][1]["flood_depth_m"], 1.5);
    }

    #[test]
    fn a_route_keeps_a_bounded_list_of_time_changes() {
        let key = (SiteId(1), SiteId(2));
        let mut legs = SiteLegRouteBook::default();
        let span = RoadSpan::Edge {
            id: TransportEdgeId(5),
            from: [0.0, 0.0],
            to: [100.0, 0.0],
            profile: RoadTier::Dirt.profile_id().into(),
            control_points: Vec::new(),
        };
        let route = TruckRoute { points: vec![Vec2::ZERO, Vec2::new(100.0, 0.0)], caps_mps: vec![10.0], provenance: vec![span] };
        legs.legs.insert(key, PlannedLeg { route, ..Default::default() });
        let mut log = RouteTimeLog::default();
        log.sample(0, &legs, None, None);
        log.sample(60, &legs, None, None);
        assert_eq!(log.routes[&key].len(), 1, "an unchanged time adds nothing");
        for i in 1..40_u64 {
            legs.legs.get_mut(&key).unwrap().route.caps_mps = vec![if i % 2 == 0 { 10.0 } else { 5.0 }];
            log.sample(i * 60 + 60, &legs, None, None);
        }
        assert_eq!(log.routes[&key].len(), ROUTE_CHANGES_KEPT);
        let json = log.json(2400, &legs, &|_| RoadSpanState::Open(10.0));
        assert_eq!(json["routes"][0]["changes"][0]["tick"], 0, "the baseline stays");
    }

    #[test]
    fn a_route_not_planned_again_is_timed_on_the_roads_as_they_are_now() {
        let key = (SiteId(1), SiteId(2));
        let span = RoadSpan::Edge {
            id: TransportEdgeId(5),
            from: [0.0, 0.0],
            to: [100.0, 0.0],
            profile: RoadTier::Dirt.profile_id().into(),
            control_points: Vec::new(),
        };
        let route = TruckRoute { points: vec![Vec2::ZERO, Vec2::new(100.0, 0.0)], caps_mps: vec![10.0], provenance: vec![span] };
        let mut legs = SiteLegRouteBook::default();
        legs.legs.insert(key, PlannedLeg { route, ..Default::default() });
        let mut log = RouteTimeLog::default();
        log.sample(0, &legs, None, None);

        let worn = log.json(900, &legs, &|_| RoadSpanState::Open(2.0));
        let now = &worn["routes"][0]["now"];
        let (planned, current) = (now["planned_time_s"].as_f64().unwrap(), now["time_s"].as_f64().unwrap());
        assert!((current - planned * 5.0).abs() < 0.1, "{planned} -> {current}");
        assert_eq!(now["state"], "open");

        let cut = log.json(960, &legs, &|_| RoadSpanState::Blocked);
        assert_eq!(cut["routes"][0]["now"]["state"], "blocked");
        assert!(cut["routes"][0]["now"]["time_s"].is_null());
        assert_eq!(cut["routes"][0]["changes"].as_array().unwrap().len(), 1, "looking adds no change");
    }

    #[test]
    fn the_flow_series_skips_repeats_and_stays_bounded() {
        let mut s = FlowSeries::default();
        s.push(0, 0.0, [1.0; 6]);
        s.push(30, 1.0, [1.0; 6]);
        assert_eq!(s.rows.len(), 1);
        for i in 0..FLOW_ROWS_KEPT as u64 + 5 {
            s.push(60 + i, 2.0, [i as f32 + 2.0; 6]);
        }
        assert_eq!((s.rows.len(), s.dropped), (FLOW_ROWS_KEPT, 6));
        assert_eq!(s.json()["rows"][0]["spillway_m3s"].as_f64(), Some(7.0));
    }
}
