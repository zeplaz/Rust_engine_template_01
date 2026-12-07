//! `air_defense` dump section (debug only, counts no verdicts) for
//! `tools/sim_review/air_defense_chart.py`: sites with envelopes, readiness and per-site peak
//! channel use / lowest magazine over the run; live tracks; leak reasons with positions;
//! launched / intercepted / leaked by class (also read by `score_ad_bands.py`).
//! All positions are gameplay tiles; ranges are given in metres and tiles.

use std::collections::HashMap;

use bevy::prelude::*;
use serde_json::json;

use crate::combat::air_defense::SiteMagazine;
use crate::combat::{AirDefenseCounters, AirLeakEventLog, AirPictureSnapshot, InterceptorSite, RadarSite};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Per-site extremes seen on any frame (the dump itself only samples every few seconds).
#[derive(Default, Clone, Copy)]
pub struct SiteExtremes {
    channels_peak: u8,
    rounds_min: u32,
}

/// Writes the `air_defense` section.
pub fn dump_air_defense_section(
    arm: Res<SimDumpArm>,
    picture: Option<Res<AirPictureSnapshot>>,
    counters: Option<Res<AirDefenseCounters>>,
    leaks: Option<Res<AirLeakEventLog>>,
    interceptors: Query<(Entity, &InterceptorSite, &SiteMagazine, &Transform)>,
    radars: Query<(Entity, &RadarSite, &Transform)>,
    mut extremes: Local<HashMap<Entity, SiteExtremes>>,
    mut dump: ResMut<SimRunDump>,
) {
    for (e, site, mag, _) in &interceptors {
        let x = extremes.entry(e).or_insert(SiteExtremes { channels_peak: 0, rounds_min: mag.rounds });
        x.channels_peak = x.channels_peak.max(site.channels_busy);
        x.rounds_min = x.rounds_min.min(mag.rounds);
    }
    if !arm.due {
        return;
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let tile = |t: &Transform| [t.translation.x / tm, t.translation.z / tm];
    let launchers: Vec<_> = interceptors
        .iter()
        .map(|(e, s, mag, xf)| {
            let x = extremes.get(&e).copied().unwrap_or_default();
            json!({
                "entity": e.to_bits(),
                "kind": s.kind.as_str(),
                "faction": s.faction_slot,
                "tile": tile(xf),
                "min_range_m": s.kind.min_range_m(),
                "max_range_m": s.kind.max_range_m(),
                "max_range_tiles": s.kind.max_range_m() / tm,
                "min_alt_m": s.kind.min_alt_m(),
                "max_alt_m": s.kind.max_alt_m(),
                "channels_busy": s.channels_busy,
                "channels_total": s.channels_total,
                "channels_peak": x.channels_peak,
                "rounds": mag.rounds,
                "rounds_min": x.rounds_min,
                "magazine_capacity": s.kind.magazine_default(),
                "powered": s.powered,
                "linked": s.linked,
                "weapons_hold": s.weapons_hold,
            })
        })
        .collect();
    let radar_rows: Vec<_> = radars
        .iter()
        .map(|(e, r, xf)| {
            json!({
                "entity": e.to_bits(),
                "kind": format!("{:?}", r.kind),
                "faction": r.faction_slot,
                "tile": tile(xf),
                "range_m": r.range_m,
                "range_tiles": r.range_m / tm,
                "channels": r.channels,
                "powered": r.powered,
                "linked": r.linked,
            })
        })
        .collect();
    let tracks: Vec<_> = picture
        .as_deref()
        .map(|p| {
            p.tracks
                .iter()
                .map(|t| {
                    json!({
                        "flight_id": t.flight_id,
                        "faction": t.faction_slot,
                        "class": format!("{:?}", t.class_guess),
                        "tile": [t.tile.x, t.tile.y],
                        "alt_m": t.alt_m,
                        "speed_mps": t.speed_mps,
                        "lifecycle": t.lifecycle.as_str(),
                        "assigned_site": t.assigned_site.map(Entity::to_bits),
                        "interceptors_in_flight": t.interceptors_in_flight,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let summary = picture.as_deref().map(|p| {
        let s = &p.summary;
        json!({
            "inbound": s.inbound, "tracked": s.tracked, "engaged": s.engaged,
            "killed_session": s.killed_session, "leaked_session": s.leaked_session,
            "ready_interceptors": s.ready_interceptors, "sites_ready": s.sites_ready,
        })
    });
    let (pushed_by_reason, recent) = leaks.as_deref().map_or((json!({}), Vec::new()), |l| {
        let recent = l
            .events
            .iter()
            .map(|e| {
                json!({
                    "step": e.step,
                    "flight_id": e.track_or_flight_id,
                    "site": e.site.map(Entity::to_bits),
                    "reason": e.reason.code(),
                    "tile": e.pos_m.map(|p| [p.x / tm, p.y / tm]),
                })
            })
            .collect();
        (json!(l.pushed_by_reason), recent)
    });
    let by_class = counters.as_deref().map(|c| {
        json!({
            "launched_by_class": c.launched_by_class,
            "intercepted_by_class": c.intercepted_by_class,
            "leaked_by_class": c.leaked_by_class,
            "detected": c.detected,
            "engaged": c.engaged,
        })
    });
    let mut out = json!({
        "tick": arm.tick,
        "tile_metres": tm,
        "launchers": launchers,
        "radars": radar_rows,
        "tracks": tracks,
        "summary": summary,
        "leak_pushed_by_reason": pushed_by_reason,
        "leak_events_recent": recent,
    });
    if let (Some(obj), Some(serde_json::Value::Object(c))) = (out.as_object_mut(), by_class) {
        obj.extend(c);
    }
    dump.put_value("air_defense", out);
}
