//! Front supply dump (data only — no verdicts): where formations stand and how supplied they are,
//! the front polylines, and each front supply point with its delivered-stock coverage.
//! One narrow reader, one section (`front_supply`). Charts: `tools/sim_review/chain_charts.py`
//! (supply map, chain timeline via `chain_history`).

use bevy::prelude::*;
use serde_json::json;

use crate::combat::formation::Formation;
use crate::combat::personnel_supply::PersonnelRestockBook;
use crate::combat::supply::{FrontSupplyCoverage, FrontSupplyPoint};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::strategic::FrontlineState;

/// Most formations / polyline points written (keeps a big war's dump small).
const FRONT_DUMP_CAP: usize = 2000;
/// A formation below this supply counts as short (chain timeline lane).
pub const FORMATION_SUPPLY_SHORT: f32 = 0.5;

/// Writes the `front_supply` section.
pub fn dump_front_supply_section(
    arm: Res<SimDumpArm>,
    formations: Query<&Formation>,
    frontline: Option<Res<FrontlineState>>,
    points: Query<(&FrontSupplyPoint, &Transform)>,
    coverage: Option<Res<FrontSupplyCoverage>>,
    personnel: Option<Res<PersonnelRestockBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let mut rows = Vec::new();
    let (mut n, mut short, mut sum) = (0_usize, 0_usize, 0.0_f32);
    for f in &formations {
        n += 1;
        sum += f.supply;
        if f.supply < FORMATION_SUPPLY_SHORT {
            short += 1;
        }
        if rows.len() < FRONT_DUMP_CAP {
            rows.push(json!([
                f.faction_slot,
                format!("{:?}", f.kind),
                f.tile.x,
                f.tile.y,
                f.supply,
                f.strength,
                f.engaged
            ]));
        }
    }
    let mut budget = FRONT_DUMP_CAP;
    let polylines: Vec<_> = frontline
        .as_ref()
        .map(|fl| {
            fl.segments
                .iter()
                .flat_map(|s| s.polylines.iter())
                .filter_map(|p| {
                    if budget < p.points.len() {
                        return None;
                    }
                    budget -= p.points.len();
                    let pts: Vec<_> = p.points.iter().map(|q| [q.x, q.y]).collect();
                    Some(json!({ "left": p.left_slot, "right": p.right_slot, "points": pts }))
                })
                .collect()
        })
        .unwrap_or_default();
    let point_rows: Vec<_> = points
        .iter()
        .map(|(p, tf)| {
            let cov = coverage
                .as_ref()
                .and_then(|c| c.by_point.get(&(p.theater, p.side)).copied());
            json!({
                "theater": p.theater.0, "side": p.side,
                "x_m": tf.translation.x, "z_m": tf.translation.z, "coverage": cov,
            })
        })
        .collect();
    dump.put_value(
        "front_supply",
        json!({
            "formations": n,
            "formations_short": short,
            "mean_supply": if n == 0 { 0.0 } else { sum / n as f32 },
            "short_below": FORMATION_SUPPLY_SHORT,
            "formation_rows_slot_kind_tx_tz_supply_strength_engaged": rows,
            "polylines_tile_corners": polylines,
            "supply_points": point_rows,
            "personnel_credits": personnel.as_ref().map(|b| b.by_side.values().copied().sum::<u32>()),
            "personnel_deficit": personnel.as_ref().map(|b| b.published_deficit.values().copied().sum::<u32>()),
        }),
    );
}
