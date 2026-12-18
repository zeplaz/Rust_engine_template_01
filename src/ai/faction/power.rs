//! AI factions grow their own power grid as they build. Every [`AI_POWER_INTERVAL_STEPS`] sim
//! steps each enabled faction takes at most one step, through the same funnels a player uses
//! (billed to the faction, built by its trucks):
//!
//! 1. Knocked yards / damaged feeders first → [`PowerRepairQueue`] (PG-20).
//! 2. Its buildings draw power but it has no plant: commit one ([`AI_PLANT_CATALOG`]) beside
//!    them (from its first power-drawing building, [`AI_PLANT_MIN_LOADS`]).
//! 3. Owned islands short of supply (`served/demand` &lt; [`AI_SERVED_TARGET`]): add another plant.
//! 4. Close own tripped/open switches that should conduct (not normally-open ties).
//! 5. Otherwise the next step of [`plan_power_hookup`]: a transformer beside an unwired load, the
//!    substation that feeds it, the MV and HV feeders, or the LV drop to the load.
//!
//! A step whose works are still being hauled is not repeated: a line touching the footprint
//! counts as wired and a committed substation counts as a yard. Nothing here runs at map
//! generation; a fresh map has no grid until someone builds one.

use std::collections::BTreeMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::{
    hookup_commands, place_site_beside, plan_power_hookup, HookupAction, HookupTuning, HookupView,
    PowerHookupInputs, PowerLineRequest, PowerLineSource, PowerNodeDamageBook, PowerRepairQueue,
};
use crate::entities::production::power::flow::PowerFlowBook;
use crate::entities::production::power::switches::{PowerSwitchRequest, PowerSwitchState};
use crate::entities::production::power::PowerSwitchBook;
use crate::infrastructure::UtilityGraph;
use crate::strategic::{BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteId};
use crate::systems::sim_control::SimStepClock;

/// Sim steps between a faction's power decisions.
pub const AI_POWER_INTERVAL_STEPS: u64 = 120;
/// Plant an AI faction builds for its first grid.
pub const AI_PLANT_CATALOG: &str = "utilities_coal_plant";
/// Power-drawing buildings a faction has before it builds a plant for them.
pub const AI_PLANT_MIN_LOADS: usize = 1;
/// PG-20 — add generation when owned islands fall below this served share.
pub const AI_SERVED_TARGET: f32 = 0.8;
/// Reclose attempts the AI makes on one feeder before it stays locked out (feeder protection
/// recloses a shot or two, then locks out). Without it a yard overloaded 29.5 / 10 MW was
/// reclosed 72 times in one run and blacked its town out on every trip (12-10 run).
pub const AI_RECLOSE_SHOTS: u8 = 2;

/// One power decision.
#[derive(Clone, Debug, PartialEq)]
pub enum PowerStep {
    /// Commit a plant with this origin tile.
    BuildPlant { origin_tile: UVec2 },
    /// A grid step from the hookup planner.
    Hookup(HookupAction),
    /// Queue repair for knocked yards / damaged segments the faction owns.
    RepairYards { queued: u32 },
    /// Close a conducting path after a trip / strike.
    CloseSwitch { link_id: u64 },
}

/// True when any island touched by this slot's lines is short of the AI served target.
#[must_use]
pub fn islands_short(flow: &PowerFlowBook, graph: &UtilityGraph, owner_slot: u8) -> bool {
    let mut owned = std::collections::BTreeSet::new();
    for e in &graph.power_edges {
        if e.owner_slot != owner_slot {
            continue;
        }
        if let Some(&isl) = flow.island_of_node.get(&e.from) {
            owned.insert(isl);
        }
        if let Some(&isl) = flow.island_of_node.get(&e.to) {
            owned.insert(isl);
        }
    }
    flow.islands.iter().any(|isl| {
        owned.contains(&isl.id)
            && isl.demand_mw > f32::EPSILON
            && isl.served_share() + f32::EPSILON < AI_SERVED_TARGET
    })
}

/// True when a line laid by `owner_slot` ends at `node_id` — the faction's own yard / node.
#[must_use]
pub fn node_owned_by(graph: &UtilityGraph, node_id: u64, owner_slot: u8) -> bool {
    graph
        .power_edges
        .iter()
        .any(|e| e.owner_slot == owner_slot && (e.from == node_id || e.to == node_id))
}

/// True when `link_id` is a line laid by `owner_slot`.
#[must_use]
pub fn link_owned_by(graph: &UtilityGraph, link_id: u64, owner_slot: u8) -> bool {
    graph.power_edges.iter().any(|e| e.link_id == link_id && e.owner_slot == owner_slot)
}

/// The faction's next power step, if any.
#[must_use]
pub fn plan_power_step(
    view: &HookupView,
    plants_any_phase: usize,
    plant_tiles: UVec2,
    t: &HookupTuning,
    short_on_supply: bool,
) -> Option<PowerStep> {
    if view.plants.is_empty() {
        if plants_any_phase > 0 || view.loads.len() < AI_PLANT_MIN_LOADS {
            return None; // one is being built, or nothing worth a plant yet
        }
        // Beside the load nearest the loads' centroid, on its outward side.
        let centroid = view.loads.iter().map(|l| l.site.centre()).sum::<Vec2>() / view.loads.len() as f32;
        let anchor = view.loads.iter().min_by(|a, b| a.site.distance(centroid).total_cmp(&b.site.distance(centroid)))?;
        let outward = anchor.site.centre() * 2.0 - centroid + Vec2::X;
        let (origin_tile, _) = place_site_beside(&anchor.site, outward, plant_tiles, t.yard_gap_m * 2.0, view, &[])?;
        return Some(PowerStep::BuildPlant { origin_tile });
    }
    // PG-20 — short islands get another plant before more wiring.
    if short_on_supply && plants_any_phase <= view.plants.len() && !view.loads.is_empty() {
        let centroid = view.loads.iter().map(|l| l.site.centre()).sum::<Vec2>() / view.loads.len() as f32;
        let anchor = view
            .loads
            .iter()
            .min_by(|a, b| a.site.distance(centroid).total_cmp(&b.site.distance(centroid)))
            .unwrap_or(&view.loads[0]);
        let outward = anchor.site.centre() * 2.0 - centroid + Vec2::X;
        if let Some((origin_tile, _)) =
            place_site_beside(&anchor.site, outward, plant_tiles, t.yard_gap_m * 2.0, view, &[])
        {
            return Some(PowerStep::BuildPlant { origin_tile });
        }
    }
    plan_power_hookup(view, t).into_iter().next().map(PowerStep::Hookup)
}

/// Power-domain reads + command sinks for AI grid keeping (one SystemParam, one domain).
#[derive(SystemParam)]
pub struct AiPowerCtx<'w> {
    flow: Option<Res<'w, PowerFlowBook>>,
    graph: Option<Res<'w, UtilityGraph>>,
    nodes: Option<Res<'w, PowerNodeDamageBook>>,
    repair: Option<ResMut<'w, PowerRepairQueue>>,
    switches: Option<Res<'w, PowerSwitchBook>>,
    switch_reqs: Option<ResMut<'w, Messages<PowerSwitchRequest>>>,
    commits: Option<ResMut<'w, Messages<CommitConstructionSiteEvent>>>,
    lines: Option<ResMut<'w, Messages<PowerLineRequest>>>,
}

/// Each enabled AI faction takes at most one power step per [`AI_POWER_INTERVAL_STEPS`].
pub fn ai_power_grid_system(
    clock: Option<Res<SimStepClock>>,
    controllers: Query<(Entity, &FactionAiController)>,
    inputs: PowerHookupInputs,
    mut ctx: AiPowerCtx,
    mut last: Local<BTreeMap<u8, u64>>,
    mut idle_said: Local<BTreeMap<u8, usize>>,
    mut reclosed: Local<BTreeMap<u64, u8>>,
) {
    let Some(clock) = clock else {
        return;
    };
    let tuning = inputs.tuning();
    for (owner, c) in &controllers {
        if !c.enabled {
            continue;
        }
        // Stagger factions so they do not all plan in the same step.
        let due = last
            .get(&c.slot)
            .map_or(clock.steps >= 60 + u64::from(c.slot) * 11, |s| clock.steps >= s + AI_POWER_INTERVAL_STEPS);
        if !due {
            continue;
        }
        last.insert(c.slot, clock.steps);

        // PG-20 priority 1 — repair the faction's own knocked yards before building more
        // (never another faction's: the AI was restoring the player's struck town for free).
        if let (Some(nodes), Some(repair), Some(graph)) =
            (ctx.nodes.as_ref(), ctx.repair.as_deref_mut(), ctx.graph.as_deref())
        {
            let before = repair.jobs.len();
            for node in nodes.nodes.values() {
                if node.circuit_open() && node_owned_by(graph, node.node_id, c.slot) {
                    let _ = repair.enqueue_knocked_node(node, 99);
                }
            }
            let queued = (repair.jobs.len().saturating_sub(before)) as u32;
            if queued > 0 {
                info!(target: "ai::power", slot = c.slot, queued, "AI power repair yards");
                continue;
            }
        }

        // PG-20 priority 1b — a transformer wired past its rating trips for good: shed its
        // biggest load (the drop goes normally-open, so the reclose step leaves it) and let the
        // rest of the circuit back on. 12-10 run: a 17.5 MW terminal glued onto a 10 MVA town
        // transformer kept the whole AI town dark.
        let open: std::collections::HashSet<u64> = ctx
            .switches
            .as_ref()
            .map(|b| b.by_link.iter().filter(|(_, sw)| sw.normally_open).map(|(&id, _)| id).collect())
            .unwrap_or_default();
        if let (Some(opened), Some(reqs)) = (inputs.lv_overload_shed(owner, &open), ctx.switch_reqs.as_deref_mut()) {
            {
                for &link_id in &opened {
                    reqs.write(PowerSwitchRequest::EnsureNormallyOpen { link_id });
                }
                info!(target: "ai::power", slot = c.slot, links = ?opened, "AI power shed overloaded transformer load");
                continue;
            }
        }

        // PG-20 priority 2 — reclose own tripped feeders (leave normally-open ties alone).
        if let (Some(book), Some(reqs), Some(graph)) =
            (ctx.switches.as_ref(), ctx.switch_reqs.as_deref_mut(), ctx.graph.as_deref())
        {
            let mut candidates: Vec<u64> = book
                .by_link
                .iter()
                .filter(|(&id, sw)| {
                    !sw.normally_open
                        && matches!(sw.state, PowerSwitchState::Tripped | PowerSwitchState::Open)
                        && link_owned_by(graph, id, c.slot)
                        && reclosed.get(&id).copied().unwrap_or(0) < AI_RECLOSE_SHOTS
                })
                .map(|(&id, _)| id)
                .collect();
            candidates.sort_unstable();
            if let Some(&link_id) = candidates.first() {
                *reclosed.entry(link_id).or_insert(0) += 1;
                reqs.write(PowerSwitchRequest::Close { link_id });
                info!(target: "ai::power", slot = c.slot, link_id, "AI power close switch");
                continue;
            }
        }

        let view = inputs.view(owner, |_| true);
        let plants_any_phase = inputs.plants_owned(owner);
        let short = match (ctx.flow.as_ref(), ctx.graph.as_ref()) {
            (Some(f), Some(g)) => islands_short(f, g, c.slot),
            _ => false,
        };
        let Some(step) = plan_power_step(
            &view,
            plants_any_phase,
            inputs.footprint_tiles(AI_PLANT_CATALOG, UVec2::new(4, 4)),
            &tuning,
            short,
        ) else {
            // Own loads left unwired with nothing planned: say which (once per change), so a
            // stranded town is traceable to placement / routing instead of silent.
            let unwired: Vec<Vec2> = view.loads.iter().filter(|l| !l.attached).map(|l| l.site.centre()).collect();
            if idle_said.insert(c.slot, unwired.len()) != Some(unwired.len()) && !unwired.is_empty() {
                info!(
                    target: "ai::power",
                    slot = c.slot,
                    plants = view.plants.len(),
                    yards = view.yards.len(),
                    short,
                    "AI power idle: {} own loads unwired, no hookup planned; first at {:?}",
                    unwired.len(),
                    unwired.first()
                );
            }
            continue;
        };
        info!(target: "ai::power", slot = c.slot, ?step, "AI power step");
        match step {
            PowerStep::BuildPlant { origin_tile } => {
                let fp = inputs.footprint_tiles(AI_PLANT_CATALOG, UVec2::new(4, 4));
                let Some(commits) = ctx.commits.as_deref_mut() else { continue };
                commits.write(CommitConstructionSiteEvent {
                    site_id: SiteId::UNASSIGNED,
                    owner,
                    archetype: inputs.archetype_of(AI_PLANT_CATALOG),
                    origin: BuildSiteTile { x: origin_tile.x, z: origin_tile.y },
                    footprint: FootprintTiles { width: fp.x, depth: fp.y },
                    layer: LayerType::Surface,
                    catalog_id: Some(AI_PLANT_CATALOG.into()),
                    placement: None,
                    start_built: false,
                    package_revision: 0,
                    recall_from: None,
                    recall_reason: None,
                    equipment_state: None,
                });
            }
            PowerStep::Hookup(action) => {
                let (sites, reqs) = hookup_commands(&[action], owner, c.slot, PowerLineSource::Ai, |id| inputs.archetype_of(id));
                if let Some(commits) = ctx.commits.as_deref_mut() {
                    commits.write_batch(sites);
                }
                if let Some(lines) = ctx.lines.as_deref_mut() {
                    lines.write_batch(reqs);
                }
            }
            PowerStep::RepairYards { .. } | PowerStep::CloseSwitch { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{GridLoad, GridSite};
    use crate::entities::production::power::flow::IslandFlow;
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

    fn load(id: u64, tx: f32, tz: f32) -> GridLoad {
        let lo = Vec2::new(tx, tz) * TILE_METRES_GAMEPLAY;
        GridLoad { site: GridSite { id, lo, hi: lo + Vec2::splat(3.0 * TILE_METRES_GAMEPLAY) }, mw: 0.5, attached: false }
    }

    #[test]
    fn a_faction_builds_a_plant_for_its_first_load_and_only_once() {
        let t = HookupTuning::default();
        let mut v = HookupView::default();
        assert_eq!(plan_power_step(&v, 0, UVec2::new(4, 4), &t, false), None, "nothing draws power yet");
        v.loads.push(load(2, 46.0, 40.0));
        assert!(matches!(plan_power_step(&v, 0, UVec2::new(4, 4), &t, false), Some(PowerStep::BuildPlant { .. })));
        assert_eq!(plan_power_step(&v, 1, UVec2::new(4, 4), &t, false), None, "a plant is already being built");
    }

    #[test]
    fn with_a_plant_the_first_hookup_step_is_a_transformer() {
        let t = HookupTuning::default();
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView { plants: vec![plant], loads: vec![load(1, 60.0, 10.0)], ..Default::default() };
        assert!(matches!(
            plan_power_step(&v, 1, UVec2::new(4, 4), &t, false),
            Some(PowerStep::Hookup(HookupAction::Yard { kind: crate::construction::YardKind::Transformer, .. }))
        ));
    }

    #[test]
    fn short_island_asks_for_another_plant() {
        let t = HookupTuning::default();
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView {
            plants: vec![plant],
            loads: vec![load(1, 60.0, 10.0)],
            ..Default::default()
        };
        assert!(matches!(
            plan_power_step(&v, 1, UVec2::new(4, 4), &t, true),
            Some(PowerStep::BuildPlant { .. })
        ));
    }

    #[test]
    fn grid_keeping_only_touches_own_nodes_and_links() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        use crate::infrastructure::VoltageClass;
        let mut graph = UtilityGraph::default();
        for (from, to, link_id, owner_slot) in [(1, 2, 10, 0), (3, 4, 20, 1)] {
            graph.power_edges.push(UtilityGraphEdge {
                from,
                to,
                link_id,
                throughput: 1.0,
                voltage: VoltageClass::Medium,
                owner_slot,
            });
        }
        assert!(node_owned_by(&graph, 4, 1));
        assert!(!node_owned_by(&graph, 2, 1), "the player's yard is not the AI's to repair");
        assert!(link_owned_by(&graph, 20, 1));
        assert!(!link_owned_by(&graph, 10, 1), "the player's switch is not the AI's to reclose");
    }

    #[test]
    fn islands_short_uses_served_share_and_owner_edges() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        use crate::infrastructure::VoltageClass;
        let mut flow = PowerFlowBook::default();
        flow.islands.push(IslandFlow {
            id: 0,
            demand_mw: 10.0,
            served_mw: 5.0,
            ..Default::default()
        });
        flow.island_of_node.insert(10, 0);
        flow.island_of_node.insert(11, 0);
        let mut graph = UtilityGraph::default();
        graph.power_edges.push(UtilityGraphEdge {
            from: 10,
            to: 11,
            link_id: 1,
            throughput: 1.0,
            voltage: VoltageClass::Medium,
            owner_slot: 1,
        });
        assert!(islands_short(&flow, &graph, 1));
        assert!(!islands_short(&flow, &graph, 0));
        flow.islands[0].served_mw = 9.0;
        assert!(!islands_short(&flow, &graph, 1));
    }
}
