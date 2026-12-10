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

/// How close (m) a tie's end must sit to the far substation's centre. A tie line ends on the
/// yard's edge point, well inside this.
const TIE_END_REACH_M: f32 = 200.0;

/// The interconnector's HV link: an HV edge **laid by `slot_a`** with an end at `slot_b`'s
/// substation (`b`). `None` until that line is in the graph — callers wait.
///
/// Owner + far-end matching matters: the tie request is queued before its edges exist, and a
/// "closest HV edge to both subs" pick grabbed `slot_b`'s own plant feeder instead (12-09
/// power-town batch: AI plant islanded by the "tie" switch, the real tie conducting at P0).
fn tie_link(graph: &UtilityGraph, slot_a: u8, b: Vec2) -> Option<u64> {
    // Node positions on the live graph are tool tiles; prefer metres from the key.
    let metres = |id: u64| {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| node_metres_from_key(&n.key).unwrap_or(n.position))
    };
    graph
        .power_edges
        .iter()
        .filter(|e| e.voltage == VoltageClass::High && e.owner_slot == slot_a)
        .filter_map(|e| {
            let d = metres(e.from)?.distance(b).min(metres(e.to)?.distance(b));
            (d <= TIE_END_REACH_M).then_some((d, e.link_id))
        })
        .min_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)))
        .map(|(_, id)| id)
}

/// Drain [`PendingNormallyOpenTie`] once the HV interconnect exists.
pub fn resolve_pending_normally_open_tie_system(
    mut pending: ResMut<PendingNormallyOpenTie>,
    sites: Query<(&ConstructionSite, &PlannedSite)>,
    slots: Query<&FactionSlot>,
    graph: Option<Res<UtilityGraph>>,
    requests: Option<ResMut<Messages<PowerSwitchRequest>>>,
) {
    if !pending.active {
        return;
    }
    // Apps without the power switch domain (scenario unit tests) skip the tie switch.
    let Some(mut requests) = requests else {
        return;
    };
    let Some(graph) = graph else {
        return;
    };
    let Some((_, b)) = closest_sub_pair(&sites, &slots, pending.slot_a, pending.slot_b) else {
        return;
    };
    let Some(link_id) = tie_link(&graph, pending.slot_a, b) else {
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
    requests: Option<ResMut<Messages<PowerSwitchRequest>>>,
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
    let Some(mut requests) = requests else {
        return;
    };
    let Some(graph) = graph else {
        return;
    };
    let Some((_, b)) = closest_sub_pair(&sites, &slots, slot_a, slot_b) else {
        return;
    };
    let Some(link_id) = tie_link(&graph, slot_a, b) else {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::graph::{UtilityGraphEdge, UtilityGraphNode};

    fn node(id: u64, key: &str) -> UtilityGraphNode {
        UtilityGraphNode { id, key: key.into(), position: Vec2::ZERO }
    }

    fn hv(from: u64, to: u64, link_id: u64, owner_slot: u8) -> UtilityGraphEdge {
        UtilityGraphEdge { from, to, link_id, throughput: 0.0, voltage: VoltageClass::High, owner_slot }
    }

    /// The 12-09 town layout: slot 1's plant feeder ends at its sub; slot 0's tie bends into
    /// the same sub. Only the tie (owned by slot 0) may carry the interconnect switch.
    #[test]
    fn tie_link_skips_far_slot_plant_feeder() {
        let mut g = UtilityGraph::default();
        g.nodes = vec![
            node(1, "plant_3552_3552"),
            node(2, "pwr_3279_3552"),
            node(3, "sub_3279_3311"),
            node(4, "pwr_3279_4624"),
            node(5, "sub_6016_4624"),
        ];
        g.power_edges = vec![
            hv(1, 2, 103, 1), // AI plant feeder
            hv(2, 3, 104, 1),
            hv(5, 4, 200, 0), // tie, player-laid
            hv(4, 3, 201, 0),
        ];
        let ai_sub = Vec2::new(3248.0, 3288.0);
        assert_eq!(tie_link(&g, 0, ai_sub), Some(201));
    }

    #[test]
    fn tie_link_waits_until_the_tie_exists() {
        let mut g = UtilityGraph::default();
        g.nodes = vec![node(1, "plant_3552_3552"), node(3, "sub_3279_3311")];
        g.power_edges = vec![hv(1, 3, 103, 1)];
        assert_eq!(tie_link(&g, 0, Vec2::new(3248.0, 3288.0)), None);
    }
}
