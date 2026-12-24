//! Roads + trucks dump section (debug only, counts no verdicts): the committed road network as
//! drawn, whether each drawn segment answers the same picks a click runs (2D segment pick, 3D
//! deck ray), and where each truck proxy drives (built road vs cross-country, on the deck).

use bevy::prelude::*;
use serde_json::json;

use crate::construction::CorridorNetwork;
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::entities::components::Waypoints;
use crate::gui::hud::road_info_card::pick_road_segment;
use crate::presentation::TruckPresentation;
use crate::render::pixel_world::{ray_hit_road_decks, PixelWorldRoadSurface};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Writes the `roads` section.
pub fn dump_roads_section(
    arm: Res<SimDumpArm>,
    roads: Option<Res<CorridorNetwork>>,
    surface: Option<Res<PixelWorldRoadSurface>>,
    trucks: Query<(&Transform, &Waypoints), With<TruckPresentation>>,
    legs: Option<Res<crate::economy::logistics::orders::SiteLegRouteBook>>,
    placements: Option<Res<crate::scenario::place_corridor::CorridorPlacementLog>>,
    bridges: Option<Res<crate::construction::bridges::BridgeBook>>,
    grading: Option<Res<crate::construction::corridor_grading::CorridorGradingStats>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let empty = CorridorNetwork::default();
    let roads = roads.as_deref().unwrap_or(&empty);
    let c = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let segs: Vec<(Vec2, Vec2)> = roads.road_spans().map(|(_, a, b)| (c(a), c(b))).collect();
    let drawn = surface.as_deref().map_or(&[][..], |s| &s.0[..]);
    // The picks a click runs, at each drawn segment's midpoint.
    let mut pick_2d_ok = 0;
    let mut deck_ray_ok = 0;
    let mut deck_segs = 0;
    for s in drawn {
        let mid = (s.a + s.b) * 0.5;
        if pick_road_segment(roads, mid, 0.35).is_some() {
            pick_2d_ok += 1;
        }
        if let (Some(prof), Some(surf)) = (s.deck, surface.as_deref()) {
            deck_segs += 1;
            let mid_h = prof.height(0.5);
            let top = mid_h + 40.0;
            // Oblique ray down onto the deck midpoint, as from a tilted camera.
            let origin = Vec3::new(mid.x - 6.0, top, -(mid.y - 6.0));
            let target = Vec3::new(mid.x, mid_h, -mid.y);
            if let Some((_, hit)) = ray_hit_road_decks(surf, origin, (target - origin).normalize(), 0.3) {
                if hit.distance(mid) < 1.0 {
                    deck_ray_ok += 1;
                }
            }
        }
    }
    let road_tile = |p: Vec2| segs.iter().any(|(a, b)| p.distance(*a) < 0.05 || p.distance(*b) < 0.05);
    let rows: Vec<_> = trucks
        .iter()
        .map(|(tf, wp)| {
            let pts: Vec<Vec2> = wp.points.iter().map(|p| *p / tm).collect();
            let inner = if pts.len() > 2 { &pts[1..pts.len() - 1] } else { &[][..] };
            let on_road_nodes = inner.iter().filter(|p| road_tile(**p)).count();
            let pos = tf.translation.truncate() / tm;
            json!({
                "pos_tiles": [pos.x, pos.y],
                "waypoints": pts.len(),
                "road_nodes": on_road_nodes,
                "route": if on_road_nodes > 0 { "road" } else { "cross_country" },
                "on_deck": surface.as_deref().and_then(|s| s.deck_height_at(pos)),
                "from": pts.first().map(|p| [p.x, p.y]),
                "to": pts.last().map(|p| [p.x, p.y]),
            })
        })
        .collect();
    let on_road = rows.iter().filter(|r| r["route"] == "road").count();
    // Planned legs: metres on roads vs off-road, and trip time vs the old straight-line estimate
    // (straight x 1.3 at the same 12 m/s truck).
    let offroad = crate::infrastructure::road_tier_table().offroad_speed_mps();
    let (mut road_m, mut off_m) = (0.0_f32, 0.0_f32);
    let leg_rows: Vec<_> = legs
        .as_deref()
        .map(|b| {
            b.legs
                .iter()
                .map(|((from, to), l)| {
                    let (r, o) = l.route.road_offroad_m(offroad);
                    road_m += r;
                    off_m += o;
                    let straight = match (l.route.points.first(), l.route.points.last()) {
                        (Some(a), Some(z)) => a.distance(*z) * tm,
                        _ => 0.0,
                    };
                    json!({
                        "from": from.0, "to": to.0, "road_m": r, "offroad_m": o,
                        "time_s_12mps": l.route.time_s(12.0),
                        "old_estimate_s": straight * 1.3 / 12.0,
                        "points": l.route.points.len(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    dump.put_value(
        "roads",
        json!({
            "road_segments": roads.segments.iter().filter(|s| !s.kind.is_rail()).count(),
            "rail_segments": roads.segments.iter().filter(|s| s.kind.is_rail()).count(),
            "tiers": roads.segments.iter().filter_map(|s| s.kind.road_tier()).map(|t| t.label()).collect::<Vec<_>>(),
            "spans": segs.len(),
            "drawn_segments": drawn.len(),
            "deck_segments": deck_segs,
            "pick_2d_ok": pick_2d_ok,
            "deck_ray_ok": deck_ray_ok,
            "trucks": rows.len(),
            "trucks_on_road": on_road,
            "legs_planned": leg_rows.len(),
            "leg_plans": legs.as_deref().map(|b| json!({
                "hard": b.plans_hard,
                "due_new": b.plans_new,
                "due_roads": b.plans_roads,
                "due_walls": b.plans_walls,
                "soft": b.plans_soft,
                "unreachable": b.plans_unreachable,
                "stamp_part_changes": crate::economy::logistics::routes::STAMP_PART_NAMES
                    .iter()
                    .zip(b.stamp_part_changes)
                    .map(|(k, v)| ((*k).to_string(), json!(v)))
                    .collect::<serde_json::Map<_, _>>(),
            })),
            "leg_road_share": if road_m + off_m > 0.0 { road_m / (road_m + off_m) } else { 0.0 },
            "leg_rows": leg_rows.into_iter().take(16).collect::<Vec<_>>(),
            "bridges": bridges.as_deref().map(|b| b.bridges.iter().map(|r| json!({
                "segment": r.segment_id, "a": [r.a.x, r.a.y], "b": [r.b.x, r.b.y],
                "type": r.bridge_type.label(), "length_m": r.length_m(), "deck_m": r.deck_m,
                "sections": r.sections.len(), "fallen": r.fallen_sections(), "min_integrity": r.integrity(),
                "hits": r.sections.iter().map(|s| s.hits.len()).sum::<usize>(),
                "overtopped": r.overtopped, "peak_load": r.peak_load,
                "section_rows": r.sections.iter().map(|s| json!({
                    "integrity": s.integrity, "fallen": s.fallen,
                    "dropped_by": s.dropped_by.map(|c| c.label()),
                    "blast_loss": s.blast_loss, "flood_loss": s.flood_loss, "fire_loss": s.fire_loss,
                    "hits": s.hits.len(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>()).unwrap_or_default(),
            "placements": placements.as_deref().map(|l| l.0.iter().map(|r| json!({
                "kind": r.kind, "queued": r.queued, "length_m": r.length_m,
                "check_us": r.check_us as u64, "stretches": r.stretches,
            })).collect::<Vec<_>>()).unwrap_or_default(),
            "truck_rows": rows.into_iter().take(12).collect::<Vec<_>>(),
            "grading": grading.as_ref().map(|g| json!({
                "segments_graded": g.segments_graded,
                "tiles_cut": g.tiles_cut,
                "tiles_fill": g.tiles_fill,
                "cut_m3": g.cut_m3,
                "fill_m3": g.fill_m3,
                "formation_tiles": g.formation_tiles,
                "slope_tiles": g.slope_tiles,
            })),
        }),
    );
}

/// Writes the `truck_yards` section (PLAN-TRUCK-YARDS): every depot yard and truck lot, whether a
/// built road reaches into it, its bays. Counts only.
pub fn dump_truck_yards_section(
    arm: Res<SimDumpArm>,
    network: Option<Res<crate::construction::corridor_network::CorridorNetwork>>,
    yards: Query<(
        &crate::construction::site_staging::DepotYard,
        Has<crate::construction::site_staging::TruckLot>,
        Option<&crate::construction::site_staging::YardTier>,
    )>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(network) = network else {
        return;
    };
    let rows: Vec<_> = yards
        .iter()
        .map(|(y, lot, tier)| {
            json!({
                "lo": [y.lo.x, y.lo.y],
                "hi": [y.hi.x, y.hi.y],
                "lot": lot,
                "surface": tier.copied().unwrap_or_default().label(),
                "bays": y.bays.len(),
                "way_in": crate::construction::site_staging::yard_has_way_in(y.lo, y.hi, &network),
            })
        })
        .collect();
    let with = rows.iter().filter(|r| r["way_in"] == true).count();
    dump.put_value(
        "truck_yards",
        json!({ "total": rows.len(), "with_way_in": with, "without_way_in": rows.len() - with, "rows": rows }),
    );
}

/// Writes the `corridor_links` section (PLAN-CORRIDOR-LINK-INTENT-v1 L0).
pub fn dump_corridor_links_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::construction::CorridorLinkBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(book) = book else {
        return;
    };
    dump.put_value(
        "corridor_links",
        json!({
            "revision": book.revision,
            "intents": book.intents.len(),
            "open": book.intents.iter().filter(|i| i.phase.needs_work()).count(),
            "connected": book.intents.iter().filter(|i| i.connected).count(),
            "failed": book.intents.iter().filter(|i| i.phase == crate::construction::LinkPhase::Failed).count(),
            "driveways": {
                "total": book.intents.iter().filter(|i| i.driveway_site.is_some()).count(),
                "connected": book.intents.iter().filter(|i| i.driveway_site.is_some() && i.connected).count(),
                "open": book.intents.iter().filter(|i| i.driveway_site.is_some() && i.phase.needs_work()).count(),
                "failed": book.intents.iter()
                    .filter(|i| i.driveway_site.is_some() && i.phase == crate::construction::LinkPhase::Failed)
                    .count(),
            },
            "fallback_routes": book.intents.iter().filter(|i| i.route_note.is_some()).count(),
            "rows": book.intents.iter().take(12).map(|i| json!({
                "id": i.id,
                "owner": i.owner_slot,
                "kind": i.kind.label(),
                "from": [i.from.x, i.from.y],
                "to": [i.to.x, i.to.y],
                "phase": i.phase.label(),
                "connected": i.connected,
                "attempts": i.attempts,
                "queued": i.last_queued,
                "driveway_site": i.driveway_site,
                "route_note": i.route_note,
                "gaps": i.gaps.iter().map(|g| json!({
                    "reason": g.reason, "a": g.a, "b": g.b,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
    );
}

/// AI road asks and billed lines kept (oldest dropped).
const AI_ROAD_ROWS_KEPT: usize = 512;

/// One AI road ask or billed line: what it is and where, for spotting repeats.
#[derive(Debug)]
struct AiRoadRow {
    owner: u8,
    what: String,
    ends: [Vec2; 2],
    /// Billed lines only: two lines can share a middle node.
    length_m: f32,
    row: serde_json::Value,
}

/// Run-long log of what AI factions asked to be linked and what lines they were billed for.
#[derive(Default)]
pub struct AiRoadLog {
    asks: std::collections::VecDeque<AiRoadRow>,
    works: std::collections::VecDeque<AiRoadRow>,
    billed: std::collections::HashSet<(u32, u8, String)>,
    asks_total: u64,
    ask_repeats: u64,
    works_total: u64,
    works_repeats: u64,
    /// Tick each AI intent in the link book was first seen.
    link_seen: std::collections::HashMap<u64, u64>,
}

/// One row per AI intent in the link book, with the lines billed for its segments so far.
/// Driveways enter the book as commands, not [`CorridorLinkRequest`]s, so the asks miss them.
///
/// [`CorridorLinkRequest`]: crate::construction::corridor_link::CorridorLinkRequest
fn ai_link_rows(
    seen: &mut std::collections::HashMap<u64, u64>,
    tick: u64,
    links: &crate::construction::corridor_link::CorridorLinkBook,
    works: Option<&crate::construction::corridor_works::CorridorWorksBook>,
    ai: &dyn Fn(u8) -> bool,
) -> Vec<serde_json::Value> {
    links
        .intents
        .iter()
        .filter(|i| ai(i.owner_slot))
        .map(|i| {
            let first = *seen.entry(i.id).or_insert(tick);
            let bill: Vec<_> = i
                .segment_ids
                .iter()
                .filter_map(|id| works?.works.get(id))
                .flat_map(|w| w.bill.iter().map(move |m| json!({ "segment": w.segment_id, "cargo": m.cargo, "needed": m.needed })))
                .collect();
            json!({
                "id": i.id, "first_tick": first, "owner": i.owner_slot, "kind": i.kind.label(),
                "from": [i.from.x, i.from.y], "to": [i.to.x, i.to.y], "driveway_site": i.driveway_site,
                "phase": i.phase.label(), "segments": i.segment_ids, "bill": bill,
            })
        })
        .collect()
}

/// Keeps `row`; true when a kept row has the same owner, kind and length within a tile of both ends.
fn push_ai_row(rows: &mut std::collections::VecDeque<AiRoadRow>, mut row: AiRoadRow) -> bool {
    let repeat = rows.iter().any(|r| {
        r.owner == row.owner && r.what == row.what && (r.length_m - row.length_m).abs() < 1.0
            && r.ends.iter().zip(row.ends).all(|(a, b)| a.distance(b) < 1.0)
    });
    row.row["repeat"] = json!(repeat);
    if rows.len() >= AI_ROAD_ROWS_KEPT {
        rows.pop_front();
    }
    rows.push_back(row);
    repeat
}

impl AiRoadLog {
    fn ask(&mut self, tick: u64, owner: u8, kind: &str, from: Vec2, to: Vec2) {
        let row = json!({ "tick": tick, "owner": owner, "kind": kind, "from": [from.x, from.y], "to": [to.x, to.y] });
        self.asks_total += 1;
        if push_ai_row(&mut self.asks, AiRoadRow { owner, what: kind.to_string(), ends: [from, to], length_m: 0.0, row }) {
            self.ask_repeats += 1;
        }
    }

    /// Records a billed line the first time it is seen.
    fn work(&mut self, tick: u64, w: &crate::construction::corridor_works::CorridorWorks) {
        let owner = w.owner.0;
        if !self.billed.insert((w.segment_id, owner, w.what.clone())) {
            return;
        }
        let row = json!({
            "tick": tick, "owner": owner, "what": w.what, "segment": w.segment_id,
            "mid": [w.mid.x, w.mid.y], "length_m": w.length_m,
            "bill": w.bill.iter().map(|m| json!({ "cargo": m.cargo, "needed": m.needed })).collect::<Vec<_>>(),
        });
        self.works_total += 1;
        if push_ai_row(&mut self.works, AiRoadRow { owner, what: w.what.clone(), ends: [w.mid, w.mid], length_m: w.length_m, row }) {
            self.works_repeats += 1;
        }
    }

    fn json(&self) -> serde_json::Value {
        json!({
            "asks_total": self.asks_total,
            "ask_repeats": self.ask_repeats,
            "asks": self.asks.iter().map(|r| &r.row).collect::<Vec<_>>(),
            "billed_total": self.works_total,
            "billed_repeats": self.works_repeats,
            "billed": self.works.iter().map(|r| &r.row).collect::<Vec<_>>(),
        })
    }
}

/// Writes the `ai_road_actions` section (RD-8): link requests, link-book intents and billed lines
/// of AI-run slots, stamped with the tick first seen. A slot's requests include its front-road asks, not only the
/// infrastructure brain's; rubble clearing publishes nothing to read.
pub fn dump_ai_road_actions_section(
    arm: Res<SimDumpArm>,
    requests: Option<MessageReader<crate::construction::corridor_link::CorridorLinkRequest>>,
    works: Option<Res<crate::construction::corridor_works::CorridorWorksBook>>,
    links: Option<Res<crate::construction::corridor_link::CorridorLinkBook>>,
    controllers: Query<&crate::ai::faction::FactionAiController>,
    mut log: Local<AiRoadLog>,
    mut dump: ResMut<SimRunDump>,
) {
    let ai = |slot: u8| controllers.iter().any(|c| c.slot == slot);
    if let Some(mut requests) = requests {
        for r in requests.read().filter(|r| ai(r.owner_slot)) {
            log.ask(arm.tick, r.owner_slot, r.kind.label(), r.from, r.to);
        }
    }
    if let Some(book) = works.as_deref() {
        for w in book.works.values().filter(|w| ai(w.owner.0)) {
            log.work(arm.tick, w);
        }
    }
    // Every tick, so a link keeps the tick it appeared, not the tick of the next dump.
    let rows = links.map(|l| ai_link_rows(&mut log.link_seen, arm.tick, &l, works.as_deref(), &ai));
    if !arm.due {
        return;
    }
    let mut value = log.json();
    value["links"] = json!(rows.unwrap_or_default());
    dump.put_value("ai_road_actions", value);
}

#[cfg(test)]
mod ai_road_tests {
    use super::*;

    #[test]
    fn a_driveway_in_the_book_is_listed_with_the_tick_it_appeared() {
        use crate::construction::corridor_link::{apply_link_command, CorridorLinkBook, CorridorLinkCommand, LinkKind};
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::Driveway {
            owner_slot: 1,
            site_id: 7,
            footprint: (Vec2::ZERO, Vec2::splat(4.0)),
            kind: LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
            from: Vec2::new(4.5, 2.5),
            to: Vec2::new(12.5, 2.5),
            painted_approaches: Vec::new(),
        });
        let mut seen = Default::default();
        assert!(ai_link_rows(&mut seen, 10, &book, None, &|s| s == 2).is_empty());
        ai_link_rows(&mut seen, 10, &book, None, &|s| s == 1);
        let rows = ai_link_rows(&mut seen, 40, &book, None, &|s| s == 1);
        assert_eq!(rows[0]["driveway_site"], 7);
        assert_eq!(rows[0]["first_tick"], 10);
    }

    #[test]
    fn a_second_ask_for_the_same_link_counts_as_a_repeat() {
        let mut log = AiRoadLog::default();
        let to = Vec2::new(40.0, 0.0);
        log.ask(10, 1, "Gravel", Vec2::ZERO, to);
        log.ask(20, 1, "Gravel", Vec2::new(0.5, 0.0), to);
        log.ask(30, 2, "Gravel", Vec2::ZERO, to);
        log.ask(40, 1, "Rail", Vec2::ZERO, to);
        assert_eq!((log.asks_total, log.ask_repeats), (4, 1));
        let v = log.json();
        assert_eq!(v["asks"][1]["repeat"], true);
        assert_eq!(v["asks"][1]["tick"], 20);
    }
}
