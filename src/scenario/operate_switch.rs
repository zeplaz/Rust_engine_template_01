//! `ScenarioStep::OperateSwitch` / pending normally-open tie (PLAN-POWER-GRID-v2 PG-13).

use bevy::prelude::*;

use crate::construction::{node_metres_from_key, site_box_m, SUBSTATION_CATALOG};
use crate::economy::logistics::orders::FactionSlot;
use crate::entities::production::power::PowerSwitchRequest;
use crate::infrastructure::utility::graph::UtilityGraph;
use crate::infrastructure::VoltageClass;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase};

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// After `TieGrids` with `normally_open`, wait until the HV edge exists then open its switch.
#[derive(Resource, Debug, Default, Clone)]
pub struct PendingNormallyOpenTie {
    pub slot_a: u8,
    pub slot_b: u8,
    pub active: bool,
}

fn closest_sub_pair(
    sites: &Query<(&ConstructionSite, &PlannedSite)>,
    slots: &Query<&FactionSlot>,
    slot_a: u8,
    slot_b: u8,
) -> Option<(Vec2, Vec2)> {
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
    a.iter()
        .flat_map(|x| b.iter().map(move |y| (x, y)))
        .min_by(|p, q| {
            p.0.centre()
                .distance(p.1.centre())
                .total_cmp(&q.0.centre().distance(q.1.centre()))
        })
        .map(|(from, to)| (from.centre(), to.centre()))
}

fn hv_link_near_subs(graph: &UtilityGraph, a: Vec2, b: Vec2) -> Option<u64> {
    // Node positions on the live graph are tool tiles; prefer metres from the key.
    let metres = |n: &crate::infrastructure::utility::graph::UtilityGraphNode| {
        node_metres_from_key(&n.key).unwrap_or(n.position)
    };
    let mut best: Option<(f32, u64)> = None;
    for e in &graph.power_edges {
        if e.voltage != VoltageClass::High {
            continue;
        }
        let Some(na) = graph.nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(nb) = graph.nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        let pa = metres(na);
        let pb = metres(nb);
        let d = (pa.distance(a) + pb.distance(b)).min(pa.distance(b) + pb.distance(a));
        if best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, e.link_id));
        }
    }
    // Valley HV spans are long; accept the closest HV edge within ~4 km of the pair.
    best.filter(|(d, _)| *d < 4000.0).map(|(_, id)| id)
}

/// Drain [`PendingNormallyOpenTie`] once the HV interconnect exists.
pub fn resolve_pending_normally_open_tie_system(
    mut pending: ResMut<PendingNormallyOpenTie>,
    sites: Query<(&ConstructionSite, &PlannedSite)>,
    slots: Query<&FactionSlot>,
    graph: Option<Res<UtilityGraph>>,
    mut requests: MessageWriter<PowerSwitchRequest>,
) {
    if !pending.active {
        return;
    }
    let Some(graph) = graph else {
        return;
    };
    let Some((a, b)) = closest_sub_pair(&sites, &slots, pending.slot_a, pending.slot_b) else {
        return;
    };
    let Some(link_id) = hv_link_near_subs(&graph, a, b) else {
        return;
    };
    requests.write(PowerSwitchRequest::EnsureNormallyOpen { link_id });
    pending.active = false;
}

/// Close or open the HV interconnect between two faction slots.
pub fn run_operate_switch_step_system(
    mut host: ResMut<EngineScriptHost>,
    sites: Query<(&ConstructionSite, &PlannedSite)>,
    slots: Query<&FactionSlot>,
    graph: Option<Res<UtilityGraph>>,
    mut requests: MessageWriter<PowerSwitchRequest>,
) {
    let Some(ScenarioStep::OperateSwitch {
        slot_a,
        slot_b,
        close,
    }) = host.pending_steps.front()
    else {
        return;
    };
    let (slot_a, slot_b, close) = (*slot_a, *slot_b, *close);
    let Some(graph) = graph else {
        return;
    };
    let Some((a, b)) = closest_sub_pair(&sites, &slots, slot_a, slot_b) else {
        return;
    };
    let Some(link_id) = hv_link_near_subs(&graph, a, b) else {
        return;
    };
    if close {
        requests.write(PowerSwitchRequest::Close { link_id });
    } else {
        requests.write(PowerSwitchRequest::Open { link_id });
    }
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    host.execution_log.push(format!(
        "OperateSwitch: slot {slot_a} ↔ {slot_b} link {link_id} {}",
        if close { "close" } else { "open" }
    ));
}
