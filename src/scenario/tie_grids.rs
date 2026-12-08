//! `ScenarioStep::TieGrids` (PLAN-POWER-GRID-v2 PG-11): an interconnector between two factions'
//! grids. The substations are laid by the hookup planner, so the step finds them instead of
//! naming tiles: an HV line between the closest operational substations of the two slots, through
//! [`PowerLineRequest`] (billed to `slot_a`, built by its trucks like a player line).

use bevy::prelude::*;

use crate::construction::{site_box_m, PowerLineRequest, PowerLineSource, SUBSTATION_CATALOG};
use crate::economy::logistics::orders::FactionSlot;
use crate::infrastructure::VoltageClass;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase};

use super::operate_switch::PendingNormallyOpenTie;
use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// When `TieGrids` is at the front of the script and both slots have an operational substation,
/// request the line and pop the step; otherwise wait.
pub fn run_tie_grids_step_system(
    mut host: ResMut<EngineScriptHost>,
    sites: Query<(&ConstructionSite, &PlannedSite)>,
    slots: Query<&FactionSlot>,
    lines: Option<ResMut<Messages<PowerLineRequest>>>,
    mut pending_no: Option<ResMut<PendingNormallyOpenTie>>,
) {
    let Some(ScenarioStep::TieGrids {
        slot_a,
        slot_b,
        stand_built,
        normally_open,
    }) = host.pending_steps.front()
    else {
        return;
    };
    let (slot_a, slot_b, stand_built, normally_open) =
        (*slot_a, *slot_b, *stand_built, *normally_open);
    let subs_of = |slot: u8| -> Vec<_> {
        sites
            .iter()
            .filter(|(s, p)| {
                s.phase == SiteConstructionPhase::Operational
                    && p.catalog_id.as_deref() == Some(SUBSTATION_CATALOG)
                    && slots.get(s.owner).map_or(0, |f| f.0) == slot
            })
            .map(|(_, p)| site_box_m(0, p.origin, p.footprint))
            .collect()
    };
    let (a, b) = (subs_of(slot_a), subs_of(slot_b));
    let pair = a
        .iter()
        .flat_map(|x| b.iter().map(move |y| (x, y)))
        .min_by(|p, q| p.0.centre().distance(p.1.centre()).total_cmp(&q.0.centre().distance(q.1.centre())));
    let Some((from, to)) = pair else {
        return;
    };
    let Some(mut lines) = lines else {
        return;
    };
    let points_m = vec![from.edge_point(to.centre()), to.edge_point(from.centre())];
    let km = points_m[0].distance(points_m[1]) / 1000.0;
    let source = if stand_built { PowerLineSource::Prebuilt } else { PowerLineSource::Scenario };
    lines.write(PowerLineRequest { owner_slot: slot_a, points_m, voltage: VoltageClass::High, source });
    if normally_open {
        if let Some(ref mut pending) = pending_no {
            pending.slot_a = slot_a;
            pending.slot_b = slot_b;
            pending.active = true;
        }
    }
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    host.execution_log.push(format!(
        "TieGrids: slot {slot_a} ↔ slot {slot_b} HV {km:.2} km ({}{})",
        if stand_built { "stand_built" } else { "billed" },
        if normally_open { ", normally_open" } else { "" },
    ));
}
