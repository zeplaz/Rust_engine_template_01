//! VD-1 ground-aftermath dump (counts only — no verdicts): rubble heaps / craters in the
//! terrain delta book plus the logistics tiles they block. One narrow reader, one section.

use bevy::prelude::*;
use serde_json::json;

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::DebrisRouteBlockBook;
use crate::terrain::ground_deform::GroundDeltaBook;

/// Net delta (m) a tile must exceed (either sign) to count as raised / lowered.
const DELTA_COUNT_EPS_M: f32 = 0.05;

/// Writes the `ground_delta` section.
pub fn dump_rubble_section(
    arm: Res<SimDumpArm>,
    ground: Option<Res<GroundDeltaBook>>,
    debris: Option<Res<DebrisRouteBlockBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(ground) = ground else {
        dump.put_value("ground_delta", json!({ "present": false }));
        return;
    };
    let raised = ground.delta_m.iter().filter(|d| **d > DELTA_COUNT_EPS_M).count();
    let lowered = ground.delta_m.iter().filter(|d| **d < -DELTA_COUNT_EPS_M).count();
    let max_raise_m = ground.delta_m.iter().copied().fold(0.0_f32, f32::max);
    let max_dig_m = ground.delta_m.iter().copied().fold(0.0_f32, f32::min).abs();
    // Where the ground moved most (tile, metres): a road cut beside a river can capture it.
    let w = ground.width.max(1) as usize;
    let mut top: Vec<(usize, f32)> = ground
        .delta_m
        .iter()
        .enumerate()
        .filter(|(_, d)| d.abs() > DELTA_COUNT_EPS_M)
        .map(|(i, d)| (i, *d))
        .collect();
    top.sort_unstable_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let top_tiles: Vec<_> = top.iter().take(16).map(|(i, d)| json!([i % w, i / w, d])).collect();
    dump.put_value(
        "ground_delta",
        json!({
            "present": true,
            "revision": ground.revision,
            "tiles_raised": raised,
            "tiles_lowered": lowered,
            "max_raise_m": max_raise_m,
            "max_dig_m": max_dig_m,
            "tiles_cut_over_4_m": ground.delta_m.iter().filter(|d| **d < -4.0).count(),
            "net_volume_m3": ground.net_volume_m3(),
            "debris_blocked_tiles": debris.as_ref().map_or(0, |d| d.blocked.len()),
            "ruin_blocked_tiles": debris.as_ref().map_or(0, |d| d.ruins.len()),
            "top_tiles_x_z_m": top_tiles,
        }),
    );
}
