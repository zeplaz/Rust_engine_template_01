//! Scripted Fire Control strikes for `sim_run_dump` (counts only — no verdicts).

use bevy::prelude::*;
use serde_json::json;

use crate::combat::fire_mission::StrikePackageBook;
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::scenario::fire_strike::FireStrikeLog;

/// Writes the `fire_strike` section (scenario Fire Control path evidence).
pub fn dump_fire_strike_section(
    arm: Res<SimDumpArm>,
    log: Option<Res<FireStrikeLog>>,
    book: Option<Res<StrikePackageBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(log) = log.filter(|l| !l.is_empty()) else {
        return;
    };
    let packages = book.as_ref().map(|b| b.packages.len()).unwrap_or(0);
    // Prefer the latched counter: GC deletes Completed packages before dump.
    let live_completed = book
        .as_ref()
        .map(|b| {
            b.packages
                .iter()
                .filter(|p| {
                    matches!(
                        p.status,
                        crate::combat::fire_mission::PackageStatus::Completed
                    )
                })
                .count()
        })
        .unwrap_or(0);
    let completed = (log.completed as usize).max(live_completed);
    let statuses = book
        .as_ref()
        .map(|b| {
            b.packages
                .iter()
                .map(|p| {
                    json!({
                        "id": p.package_id,
                        "status": p.status.label(),
                        "assets": p.assigned_assets.len(),
                        "targets": p.targets.len(),
                        "rows": p.targets.iter().map(|t| format!("{:?}", t.row_status)).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    dump.put_value(
        "fire_strike",
        json!({
            "scripted": log.rows.len(),
            "book_packages": packages,
            "completed": completed,
            "statuses": statuses,
            "rows": log.rows.iter().map(|r| json!({
                "package_id": r.package_id,
                "target_tile": [r.target_tile.0, r.target_tile.1],
                "warhead": r.warhead,
                "callsign": r.callsign,
            })).collect::<Vec<_>>(),
        }),
    );
}
