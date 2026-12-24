//! AI factions grow their own power grid as they build. Every [`AI_POWER_INTERVAL_STEPS`] sim
//! steps each enabled faction takes at most one step, through the same funnels a player uses
//! (billed to the faction, built by its trucks):
//!
//! 1. Knocked yards / damaged feeders first → [`PowerRepairQueue`] (PG-20).
//! 2. Its buildings draw power but it has no plant: commit one ([`AI_PLANT_CATALOG`]) beside
//!    them (from its first power-drawing building, [`AI_PLANT_MIN_LOADS`]). Only a spot with road
//!    access is asked for, and a spot already asked for waits until the roads change.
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
    hookup_commands, place_site_beside, plan_power_hookup, resolve_site_access, CorridorNetwork,
    HookupAction, HookupTuning, HookupView, PowerHookupInputs, PowerLineRequest, PowerLineSource,
    PowerNodeDamageBook, PowerRepairQueue,
};
use crate::construction::studio_entrance::StudioEntrances;
use crate::entities::production::power::flow::PowerFlowBook;
use crate::entities::production::power::switches::{PowerSwitchRequest, PowerSwitchState};
use crate::entities::production::power::PowerSwitchBook;
use crate::infrastructure::UtilityGraph;
use crate::strategic::{
    validate_network_access_for_site, BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles,
    LayerType, PlacementWorldContext, SiteId,
};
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
    /// A plant is wanted but no spot can be asked for.
    PlantBlocked(PlantBlock),
}

/// Why no plant spot can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantBlock {
    /// No free spot beside the town has road access.
    NoRoad,
    /// Every spot with road access was already asked for on the current roads.
    Refused,
    /// No free ground beside the town.
    NoRoom,
}

impl PlantBlock {
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoRoad => "no road in reach of a plant spot beside the town",
            Self::Refused => "every plant spot with a road was already refused; waiting for new roads",
            Self::NoRoom => "no free ground for a plant beside the town",
        }
    }
}

/// Plant origins each slot has asked for, valid for one road network revision, and run-long
/// counts of how often spots come up again. Sole writer: [`ai_power_grid_system`].
#[derive(Resource, Default)]
pub struct PlantSpotMemory {
    asked: BTreeMap<u8, (u64, Vec<UVec2>)>,
    /// Times `(slot, x, z)` was sent to the commit funnel.
    pub sent: BTreeMap<(u8, u32, u32), u32>,
    /// Planning passes that proposed no plant while `(slot, x, z)` was held as already asked.
    pub held: BTreeMap<(u8, u32, u32), u32>,
    /// Planning passes that proposed no plant, per slot and reason.
    pub blocked: BTreeMap<(u8, &'static str), u32>,
    /// Last reason logged per slot (log once per change).
    said: BTreeMap<u8, PlantBlock>,
}

impl PlantSpotMemory {
    /// Spots not to ask for again. A changed road network forgets them.
    pub fn asked(&mut self, slot: u8, road_revision: u64) -> &[UVec2] {
        let entry = self.asked.entry(slot).or_default();
        if entry.0 != road_revision {
            *entry = (road_revision, Vec::new());
        }
        &entry.1
    }

    pub fn note(&mut self, slot: u8, road_revision: u64, origin: UVec2) {
        self.asked(slot, road_revision);
        self.asked.entry(slot).or_default().1.push(origin);
        *self.sent.entry((slot, origin.x, origin.y)).or_default() += 1;
    }

    /// Counts a pass that proposed no plant.
    pub fn note_blocked(&mut self, slot: u8, block: PlantBlock) {
        *self.blocked.entry((slot, block.reason())).or_default() += 1;
        if block == PlantBlock::Refused {
            for tile in self.asked.get(&slot).map_or(&[][..], |e| &e.1) {
                *self.held.entry((slot, tile.x, tile.y)).or_default() += 1;
            }
        }
    }
}

/// The placement gate's road verdict for the AI plant at `origin`.
#[must_use]
pub fn plant_has_road(
    corridors: Option<&CorridorNetwork>,
    entrances: Option<&StudioEntrances>,
    origin: UVec2,
    tiles: UVec2,
) -> bool {
    let origin = BuildSiteTile { x: origin.x, z: origin.y };
    let footprint = FootprintTiles { width: tiles.x, depth: tiles.y };
    let Ok(access) =
        resolve_site_access(entrances, Some(AI_PLANT_CATALOG), origin, footprint, 0, false, &[])
    else {
        return false;
    };
    let world = PlacementWorldContext::with_world(None, corridors)
        .with_authored_access(access.entrances.as_ref().and_then(|s| s.authored_access()));
    validate_network_access_for_site(origin, footprint, world)
}

/// A spot beside the load nearest the loads' centroid (else the next nearest), on its outward
/// side, that has a road and was not already asked for.
fn plant_spot(
    view: &HookupView,
    plant_tiles: UVec2,
    gap_m: f32,
    road_ok: &dyn Fn(UVec2) -> bool,
    asked: &[UVec2],
) -> Result<UVec2, PlantBlock> {
    let centroid = view.loads.iter().map(|l| l.site.centre()).sum::<Vec2>() / view.loads.len().max(1) as f32;
    let mut anchors: Vec<_> = view.loads.iter().map(|l| l.site).collect();
    anchors.sort_by(|a, b| a.distance(centroid).total_cmp(&b.distance(centroid)));
    let find = |ok: &dyn Fn(UVec2) -> bool| {
        anchors.iter().find_map(|a| {
            let outward = a.centre() * 2.0 - centroid + Vec2::X;
            place_site_beside(a, outward, plant_tiles, gap_m, view, &[], ok).map(|(tile, _)| tile)
        })
    };
    if let Some(tile) = find(&|tile| !asked.contains(&tile) && road_ok(tile)) {
        Ok(tile)
    } else if find(road_ok).is_some() {
        Err(PlantBlock::Refused)
    } else if find(&|_| true).is_some() {
        Err(PlantBlock::NoRoad)
    } else {
        Err(PlantBlock::NoRoom)
    }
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
    road_ok: &dyn Fn(UVec2) -> bool,
    asked: &[UVec2],
) -> Option<PowerStep> {
    let spot = || plant_spot(view, plant_tiles, t.yard_gap_m * 2.0, road_ok, asked);
    if view.plants.is_empty() {
        if plants_any_phase > 0 || view.loads.len() < AI_PLANT_MIN_LOADS {
            return None; // one is being built, or nothing worth a plant yet
        }
        return Some(match spot() {
            Ok(origin_tile) => PowerStep::BuildPlant { origin_tile },
            Err(block) => PowerStep::PlantBlocked(block),
        });
    }
    // PG-20 — short islands get another plant before more wiring.
    let mut blocked = None;
    if short_on_supply && plants_any_phase <= view.plants.len() && !view.loads.is_empty() {
        match spot() {
            Ok(origin_tile) => return Some(PowerStep::BuildPlant { origin_tile }),
            Err(block) => blocked = Some(PowerStep::PlantBlocked(block)),
        }
    }
    plan_power_hookup(view, t).into_iter().next().map(PowerStep::Hookup).or(blocked)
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
    corridors: Option<Res<'w, CorridorNetwork>>,
    entrances: Option<Res<'w, StudioEntrances>>,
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
    mut spots: ResMut<PlantSpotMemory>,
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
        let fp = inputs.footprint_tiles(AI_PLANT_CATALOG, UVec2::new(4, 4));
        let road_revision = ctx.corridors.as_ref().map_or(0, |n| n.revision);
        let (net, entrances) = (ctx.corridors.as_deref(), ctx.entrances.as_deref());
        let Some(step) = plan_power_step(
            &view,
            plants_any_phase,
            fp,
            &tuning,
            short,
            &|tile| plant_has_road(net, entrances, tile, fp),
            spots.asked(c.slot, road_revision),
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
        if let PowerStep::PlantBlocked(block) = step {
            spots.note_blocked(c.slot, block);
            if spots.said.insert(c.slot, block) != Some(block) {
                info!(target: "ai::power", slot = c.slot, "AI power proposes no plant: {}", block.reason());
            }
            continue;
        }
        spots.said.remove(&c.slot);
        info!(target: "ai::power", slot = c.slot, ?step, "AI power step");
        match step {
            PowerStep::BuildPlant { origin_tile } => {
                let Some(commits) = ctx.commits.as_deref_mut() else { continue };
                spots.note(c.slot, road_revision, origin_tile);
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
            PowerStep::RepairYards { .. }
            | PowerStep::CloseSwitch { .. }
            | PowerStep::PlantBlocked(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{GridLoad, GridSite};

    #[test]
    fn repeated_refusals_are_counted_per_slot_and_tile() {
        let mut memory = PlantSpotMemory::default();
        memory.note(1, 3, UVec2::new(5, 6));
        memory.note_blocked(1, PlantBlock::Refused);
        memory.note_blocked(1, PlantBlock::Refused);
        memory.note_blocked(1, PlantBlock::NoRoad);
        memory.note(1, 4, UVec2::new(5, 6));
        assert_eq!(memory.sent[&(1, 5, 6)], 2);
        assert_eq!(memory.held[&(1, 5, 6)], 2);
        assert_eq!(memory.blocked[&(1, PlantBlock::NoRoad.reason())], 1);
    }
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
        assert_eq!(plan_power_step(&v, 0, UVec2::new(4, 4), &t, false, &|_| true, &[]), None, "nothing draws power yet");
        v.loads.push(load(2, 46.0, 40.0));
        assert!(matches!(plan_power_step(&v, 0, UVec2::new(4, 4), &t, false, &|_| true, &[]), Some(PowerStep::BuildPlant { .. })));
        assert_eq!(plan_power_step(&v, 1, UVec2::new(4, 4), &t, false, &|_| true, &[]), None, "a plant is already being built");
    }

    fn road_along(z: u32) -> CorridorNetwork {
        use crate::construction::CorridorKind;
        use crate::infrastructure::RoadTier;
        let mut net = CorridorNetwork::default();
        net.add_segment(
            CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 },
            BuildSiteTile { x: 30, z },
            BuildSiteTile { x: 64, z },
        )
        .expect("road");
        net
    }

    fn step_on(net: &CorridorNetwork, asked: &[UVec2]) -> Option<PowerStep> {
        let v = HookupView { loads: vec![load(2, 46.0, 40.0)], ..Default::default() };
        let fp = UVec2::new(4, 4);
        let road = |tile| plant_has_road(Some(net), None, tile, fp);
        plan_power_step(&v, 0, fp, &HookupTuning::default(), false, &road, asked)
    }

    #[test]
    fn a_town_with_no_road_in_reach_proposes_no_plant_and_names_the_road() {
        let step = step_on(&road_along(200), &[]);
        assert_eq!(step, Some(PowerStep::PlantBlocked(PlantBlock::NoRoad)));
        assert!(PlantBlock::NoRoad.reason().contains("road"));
    }

    #[test]
    fn a_town_with_a_road_gets_its_plant() {
        let net = road_along(34);
        let Some(PowerStep::BuildPlant { origin_tile }) = step_on(&net, &[]) else {
            panic!("a road beside the town allows a plant");
        };
        assert!(plant_has_road(Some(&net), None, origin_tile, UVec2::new(4, 4)));
    }

    #[test]
    fn repeat_ticks_never_ask_for_a_refused_spot_until_roads_change() {
        let mut net = road_along(34);
        let mut memory = PlantSpotMemory::default();
        let mut sent = Vec::new();
        for _ in 0..40 {
            match step_on(&net, memory.asked(1, net.revision)) {
                Some(PowerStep::BuildPlant { origin_tile }) => {
                    assert!(!sent.contains(&origin_tile), "{origin_tile} asked twice");
                    sent.push(origin_tile);
                    memory.note(1, net.revision, origin_tile);
                }
                step => assert_eq!(step, Some(PowerStep::PlantBlocked(PlantBlock::Refused))),
            }
        }
        assert!(!sent.is_empty() && sent.len() < 40, "requests stop: {}", sent.len());
        net.revision += 1;
        assert!(matches!(step_on(&net, memory.asked(1, net.revision)), Some(PowerStep::BuildPlant { .. })));
    }

    #[test]
    fn with_a_plant_the_first_hookup_step_is_a_transformer() {
        let t = HookupTuning::default();
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView { plants: vec![plant], loads: vec![load(1, 60.0, 10.0)], ..Default::default() };
        assert!(matches!(
            plan_power_step(&v, 1, UVec2::new(4, 4), &t, false, &|_| true, &[]),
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
            plan_power_step(&v, 1, UVec2::new(4, 4), &t, true, &|_| true, &[]),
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
