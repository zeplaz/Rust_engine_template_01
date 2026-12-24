//! Truck leg + road graph dump sections (debug only, counts no verdicts), for charting where trucks
//! can and cannot drive (`tools/sim_review/chart_legs.py`). One system per domain:
//!
//! - `logistics_legs` (logistics): every planned site pair (aim tiles, reachable, failed plans in
//!   a row, route), the order sites, and a raster of the off-road speed field round the legs
//!   (wall / water wall / speed) so a failing leg can be read against what blocks it.
//! - `road_graph` (transport): the edges the truck router sees (head / tail tile, carries
//!   trucks, closed), the committed lines (open works or not) and the bridges.

use bevy::prelude::*;
use serde_json::json;

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::{LogisticsSiteRegistry, SiteLegRouteBook};
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::water::WaterTileProbe;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Tiles kept round the legs in the full-resolution raster.
const RASTER_MARGIN_TILES: i32 = 24;
/// Overview raster: one sample per this many tiles over the whole map.
const OVERVIEW_STRIDE: i32 = 4;
/// Route points kept per leg row (evenly thinned).
const ROUTE_POINTS_KEPT: usize = 48;

/// Raster code of one tile: 0 land wall, 1 water wall (deeper than a ford), 2..=255 speed
/// multiplier (2 + mul × 100, capped).
fn raster_code(field: &OffroadSpeedField, water: &WaterTileProbe, t: IVec2, ford_max_m: f32) -> u8 {
    let m = field.mul_at(t);
    if m > 0.0 {
        return (2.0 + (m * 100.0).round()).min(255.0) as u8;
    }
    u8::from(water.depth_m(t) > ford_max_m)
}

fn raster(field: &OffroadSpeedField, water: &WaterTileProbe, min: IVec2, max: IVec2, stride: i32) -> serde_json::Value {
    let ford = crate::infrastructure::road_tier_table().offroad.ford_max_m;
    let mut bytes = Vec::new();
    let (mut w, mut h) = (0, 0);
    let mut y = min.y;
    while y <= max.y {
        h += 1;
        w = 0;
        let mut x = min.x;
        while x <= max.x {
            w += 1;
            bytes.push(raster_code(field, water, IVec2::new(x, y), ford));
            x += stride;
        }
        y += stride;
    }
    json!({
        "origin": [min.x, min.y],
        "stride": stride,
        "width": w,
        "height": h,
        "encoding": "u8 row-major hex: 0 land wall, 1 water wall, 2+ = 2 + speed mul x 100",
        "data": bytes.iter().map(|b| format!("{b:02x}")).collect::<String>(),
    })
}

/// Why an unreachable leg failed, read from its aim tiles: an end on a land wall or a water wall
/// (deeper than a ford), else the ends are open and no path joins them (`disconnected`).
/// The router does not record its own reason; this is the endpoint check only.
fn fail_hint(field: Option<&OffroadSpeedField>, water: &WaterTileProbe, from: Vec2, to: Vec2, ford_max_m: f32) -> &'static str {
    let Some(f) = field else {
        return "no_field";
    };
    let code = |t: Vec2| raster_code(f, water, t.floor().as_ivec2(), ford_max_m);
    match (code(from), code(to)) {
        (0, _) => "from_land_wall",
        (1, _) => "from_water_wall",
        (_, 0) => "to_land_wall",
        (_, 1) => "to_water_wall",
        _ => "disconnected",
    }
}

fn thin(points: &[Vec2]) -> Vec<[f32; 2]> {
    if points.len() <= ROUTE_POINTS_KEPT {
        return points.iter().map(|p| [p.x, p.y]).collect();
    }
    let n = ROUTE_POINTS_KEPT - 1;
    (0..=n).map(|i| points[i * (points.len() - 1) / n]).map(|p| [p.x, p.y]).collect()
}

/// Writes the `logistics_legs` section.
pub fn dump_logistics_legs_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<SiteLegRouteBook>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    field: Option<Res<OffroadSpeedField>>,
    water: WaterTileProbe,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(book) = book else {
        return;
    };
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let ford = crate::infrastructure::road_tier_table().offroad.ford_max_m;
    let field_ref = field.as_deref().filter(|f| !f.is_empty());
    let sites: Vec<_> = registry
        .as_deref()
        .map(|r| {
            r.meta
                .iter()
                .map(|(id, m)| {
                    let p = r.travel.positions.get(id).copied().unwrap_or(m.world_xz);
                    json!({ "id": id.0, "name": m.name, "role": m.role.label(), "owner": m.owner.0, "tile": [p[0] / tm, p[1] / tm] })
                })
                .collect()
        })
        .unwrap_or_default();
    let rows: Vec<_> = book
        .legs
        .iter()
        .map(|((a, b), l)| {
            json!({
                "from": a.0, "to": b.0,
                "reachable": l.is_reachable(),
                "failed_plans": l.failed_plans,
                "from_tile": [l.from_tile.x, l.from_tile.y],
                "to_tile": [l.to_tile.x, l.to_tile.y],
                "planned_tick": l.planned_tick,
                "last_used_tick": l.last_used_tick,
                "time_s_12mps": l.is_reachable().then(|| l.route.time_s(12.0)),
                "fail_hint": (!l.is_reachable()).then(|| fail_hint(field_ref, &water, l.from_tile, l.to_tile, ford)),
                "route": thin(&l.route.points),
            })
        })
        .collect();
    let mut failed_hist = std::collections::BTreeMap::<u32, u32>::new();
    for l in book.legs.values().filter(|l| !l.is_reachable()) {
        *failed_hist.entry(l.failed_plans).or_default() += 1;
    }
    let rasters = field.as_deref().filter(|f| !f.is_empty()).map(|f| {
        let map_max = IVec2::new(f.width as i32 - 1, f.height as i32 - 1);
        // Full resolution round the unreachable legs (all legs when every leg is reachable).
        let failing: Vec<_> = book.legs.values().filter(|l| !l.is_reachable()).collect();
        let pick: Vec<_> = if failing.is_empty() { book.legs.values().collect() } else { failing };
        let mut lo = IVec2::splat(i32::MAX);
        let mut hi = IVec2::splat(i32::MIN);
        for l in pick {
            for p in [l.from_tile, l.to_tile] {
                lo = lo.min(p.floor().as_ivec2());
                hi = hi.max(p.floor().as_ivec2());
            }
        }
        let detail = (lo.x <= hi.x).then(|| {
            let m = IVec2::splat(RASTER_MARGIN_TILES);
            raster(f, &water, (lo - m).max(IVec2::ZERO), (hi + m).min(map_max), 1)
        });
        json!({
            "overview": raster(f, &water, IVec2::ZERO, map_max, OVERVIEW_STRIDE),
            "detail": detail,
        })
    });
    dump.put_value(
        "logistics_legs",
        json!({
            "tick": arm.tick,
            "legs": book.legs.len(),
            "reachable": book.legs.values().filter(|l| l.is_reachable()).count(),
            "unreachable": book.legs.values().filter(|l| !l.is_reachable()).count(),
            "plans_unreachable": book.plans_unreachable,
            "suffix_searches": book.suffix_searches,
            "suffix_searches_skipped": book.suffix_searches_skipped,
            "plans_hard": book.plans_hard,
            "plans_soft": book.plans_soft,
            "failed_plans_hist": failed_hist.into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>(),
            "sites": sites,
            "rows": rows,
            "field": rasters,
        }),
    );
}

/// Writes the `road_graph` section.
pub fn dump_road_graph_section(
    arm: Res<SimDumpArm>,
    directory: Option<Res<crate::systems::transport::TransportEdgeDirectory>>,
    graph: Option<Res<crate::strategic::LogisticsGraph>>,
    network: Option<Res<crate::construction::CorridorNetwork>>,
    works: Option<Res<crate::construction::corridor_works::CorridorWorksBook>>,
    bridges: Option<Res<crate::construction::bridges::BridgeBook>>,
    condition: Option<Res<crate::economy::logistics::road_condition::RoadConditionBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let tile = |k: &str| -> Option<[i32; 2]> {
        let (x, z) = k.strip_prefix('t')?.split_once('_')?;
        Some([x.parse().ok()?, z.parse().ok()?])
    };
    let closed: std::collections::HashSet<_> = graph
        .as_deref()
        .map(|g| g.edges.iter().filter(|e| e.disruption >= 1.0).filter_map(|e| e.transport_edge).collect())
        .unwrap_or_default();
    let edges: Vec<_> = directory
        .as_deref()
        .map(|d| {
            d.by_edge
                .iter()
                .map(|(id, m)| {
                    let trucks = m.allowed_agents.is_empty()
                        || m.allowed_agents.iter().any(|a| a == "road_vehicle")
                        || m.profile.contains("road");
                    json!({
                        "id": id.0, "profile": m.profile, "head": tile(&m.head_key), "tail": tile(&m.tail_key),
                        "trucks": trucks, "closed": closed.contains(id),
                        "damage": condition.as_deref().map(|c| c.damage(*id)),
                        "time_mul": condition.as_deref().map(|c| c.time_mul(*id)),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let lines: Vec<_> = network
        .as_deref()
        .map(|n| {
            n.segments
                .iter()
                .map(|s| {
                    let w = works.as_deref().and_then(|w| w.works.get(&s.id));
                    json!({
                        "id": s.id,
                        "rail": s.kind.is_rail(),
                        "charged": s.charged,
                        "works_open": w.is_some_and(|w| !w.closed),
                        "works_site": w.and_then(|w| w.site).map(|s| s.0),
                        "delivered": w.map(|w| w.delivered_ratio()),
                        "nodes": s.nodes.iter().map(|t| [t.x, t.z]).collect::<Vec<_>>(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    dump.put_value(
        "road_graph",
        json!({
            "edges": edges.len(),
            "truck_edges": edges.iter().filter(|e| e["trucks"] == true).count(),
            "closed_edges": closed.len(),
            "lines": lines.len(),
            "lines_works_open": lines.iter().filter(|l| l["works_open"] == true).count(),
            "edge_rows": edges,
            "line_rows": lines,
            "bridges": bridges.as_deref().map(|b| b.bridges.iter().map(|r| json!({
                "segment": r.segment_id, "a": [r.a.x, r.a.y], "b": [r.b.x, r.b.y],
                "fallen": r.fallen_sections(), "overtopped": r.overtopped,
            })).collect::<Vec<_>>()).unwrap_or_default(),
        }),
    );
}
