//! Corridor works + road traffic dump sections (debug only, counts no verdicts): each placed
//! line's material bill and what was delivered (construction), and road volume / capacity per
//! edge (logistics, RD-4). One system per domain.

use bevy::prelude::*;
use serde_json::json;

use crate::construction::corridor_works::CorridorWorksBook;
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::road_flow::{bpr_time_mul, RoadFlowBook};

/// Writes the `corridor_works` section.
pub fn dump_corridor_works_section(arm: Res<SimDumpArm>, works: Option<Res<CorridorWorksBook>>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    let Some(works) = works else {
        return;
    };
    dump.put_value(
        "corridor_works",
        json!({
            "lines": works.works.len(),
            "supplied": works.works.values().filter(|w| w.supplied()).count(),
            "ordered_total": works.ordered_total,
            "open_yards": works.works.values().filter(|w| !w.closed).filter_map(|w| w.site).collect::<std::collections::HashSet<_>>().len(),
            "rows": works.works.values().take(16).map(|w| json!({
                "segment": w.segment_id,
                "length_m": w.length_m,
                "delivered_ratio": w.delivered_ratio(),
                "source": w.last_source.map(|s| s.0),
                "works_site": w.site.map(|s| s.0),
                "closed": w.closed,
                "bill": w.bill.iter().map(|m| json!({"cargo": m.cargo, "needed": m.needed, "delivered": m.delivered})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
    );
}

/// Writes the `offroad_field` section (RD-2): map size, wall tiles, mean speed multiplier.
pub fn dump_offroad_field_section(
    arm: Res<SimDumpArm>,
    field: Option<Res<crate::systems::navigation::offroad_speed::OffroadSpeedField>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(field) = field else {
        return;
    };
    let passable: Vec<f32> = field.mul.iter().copied().filter(|m| *m > 0.0).collect();
    let mean = if passable.is_empty() { 0.0 } else { passable.iter().sum::<f32>() / passable.len() as f32 };
    let slow = passable.iter().filter(|m| **m < 0.5).count();
    dump.put_value(
        "offroad_field",
        json!({
            "width": field.width,
            "height": field.height,
            "walls": field.walls,
            "slow_tiles": slow,
            "mean_mul": mean,
            "revision": field.revision,
            "wall_revision": field.wall_revision,
            "rebuilds": field.rebuilds,
            "patches": field.patches,
        }),
    );
}

/// Writes the `track_wear` section (RD-5): worn tiles, the most-worn tile, tracks formed.
pub fn dump_track_wear_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::economy::logistics::track_wear::TrackWearBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(book) = book else {
        return;
    };
    let peak = book.wear.values().copied().fold(0.0_f32, f32::max);
    let to_form = crate::infrastructure::road_tier_table().worn_tracks.passes_to_form;
    dump.put_value(
        "track_wear",
        json!({
            "worn_tiles": book.wear.len(),
            "at_threshold": book.wear.values().filter(|w| **w >= to_form).count(),
            "peak_passes": peak,
            "passes_to_form": to_form,
            "tracks_formed": book.tracks_formed,
            "formed_tiles": book.formed.len(),
        }),
    );
}

/// Writes the `rail` section (RD-7): trains and what they are doing, yard pairs with a rail route,
/// hauls sent by rail and the ones put back on the road. Includes scripted [`StandingHaulLog`].
pub fn dump_rail_section(
    arm: Res<SimDumpArm>,
    sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>,
    rail: Option<Res<crate::economy::logistics::orders::SiteRailLegBook>>,
    intermodal: Option<Res<crate::economy::logistics::intermodal::IntermodalBook>>,
    standing: Option<Res<crate::scenario::standing_haul::StandingHaulLog>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let trains: Vec<_> = sim
        .as_ref()
        .map(|s| s.sim.vehicles.values().filter(|v| v.mode.is_rail()).collect())
        .unwrap_or_default();
    dump.put_value(
        "rail",
        json!({
            "trains": trains.len(),
            "trains_busy": trains.iter().filter(|v| v.assignment.is_some()).count(),
            "train_rows": trains.iter().take(8).map(|v| json!({
                "id": v.id.0,
                "at": v.at.0,
                "phase": v.phase.label(),
                "capacity": v.capacity_units,
                "load": v.assignment.as_ref().map(|a| a.load),
            })).collect::<Vec<_>>(),
            "rail_legs": rail.as_ref().map_or(0, |r| r.legs.len()),
            "leg_times_s": rail.as_ref().map(|r| r.legs.iter().take(8).map(|((a, b), l)| json!({
                "from": a.0, "to": b.0, "time_s": l.route.time_s(crate::infrastructure::road_tier_table().rail.speed_mps()),
            })).collect::<Vec<_>>()),
            "hauls_by_rail": intermodal.as_ref().map_or(0, |i| i.chains.len()),
            "reverted_to_road": intermodal.as_ref().map_or(0, |i| i.reverted),
            "standing_hauls": standing.as_ref().map(|s| s.0.iter().map(|h| json!({
                "source": h.source, "sink": h.sink, "cargo": h.cargo,
                "quantity": h.quantity, "used_rail": h.used_rail,
            })).collect::<Vec<_>>()).unwrap_or_default(),
        }),
    );
}

/// Writes the `road_flow` section.
pub fn dump_road_flow_section(arm: Res<SimDumpArm>, flow: Option<Res<RoadFlowBook>>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    let Some(flow) = flow else {
        return;
    };
    let mut rows: Vec<_> = flow.by_edge.iter().map(|(id, f)| (id.0, f.veh_h, f.cap_veh_h, f.vc())).collect();
    rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    let junction_edges = flow.junction_mul.len();
    let junction_delay_mul_max = flow
        .junction_mul
        .values()
        .copied()
        .fold(1.0_f32, f32::max);
    dump.put_value(
        "road_flow",
        json!({
            "edges_with_traffic": rows.len(),
            "max_vc": flow.max_vc(),
            "max_time_mul": bpr_time_mul(flow.max_vc()),
            "revision": flow.revision,
            "peak_vc": flow.peak_vc,
            "peak_time_mul": bpr_time_mul(flow.peak_vc),
            "peak_edges_with_traffic": flow.peak_edges,
            "junction_edges": junction_edges,
            "junction_delay_mul_max": junction_delay_mul_max,
            "busiest": rows.iter().take(8).map(|(id, v, c, vc)| json!({"edge": id, "veh_h": v, "cap_veh_h": c, "vc": vc})).collect::<Vec<_>>(),
        }),
    );
}

/// Writes the `blocked_haul` section (FEAT-11): the Logistics tray prompt state and its inputs.
pub fn dump_blocked_haul_section(
    arm: Res<SimDumpArm>,
    prompt: Option<Res<crate::gui::hud::blocked_haul::BlockedHaulPrompt>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(p) = prompt else {
        return;
    };
    use crate::gui::hud::blocked_haul::{format_blocked_haul_line, BlockedHaulPhase};
    let phase = match p.phase {
        BlockedHaulPhase::Clear => "clear",
        BlockedHaulPhase::Watching { .. } => "watching",
        BlockedHaulPhase::Prompt { .. } => "prompt",
        BlockedHaulPhase::Recovering { .. } => "recovering",
    };
    dump.put_value(
        "blocked_haul",
        json!({
            "available": p.available,
            "phase": phase,
            "congestion": p.congestion,
            "edge_damage": p.edge_damage,
            "predicate": crate::strategic::reroute_recommended(p.congestion, p.edge_damage),
            "spot_edge": p.spot.as_ref().map(|s| s.edge),
            "spot_at_m": p.spot.as_ref().and_then(|s| s.at_m).map(|(x, z)| [x, z]),
            "spot_from_proof": p.spot.as_ref().map(|s| s.proof),
            "delivered_since_prompt": p.delivered_since_prompt,
            "prompts_shown": p.prompts_shown,
            "tray_line": format_blocked_haul_line(&p),
        }),
    );
}
