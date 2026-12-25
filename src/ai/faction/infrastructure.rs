//! RD-8 AI builds roads and rail (PLAN-ROADS-v1): an AI faction's **infrastructure brain**. Every
//! couple of sim minutes it looks at its own network use and takes at most one action, through
//! the same funnels a player uses (the line is billed to the faction, built by its trucks):
//!
//! 1. **Clear rubble** off a road or railway near its sites that rubble or a crater blocks
//!    (cut roads reroute by themselves â€” the router treats them as walls â€” this reopens them).
//! 2. **Repair** its own washed-out or blast-broken road, one being supplied at a time. A fallen
//!    bridge on its road comes first: the road is laid over it again, which rebuilds the deck.
//! 3. **Upgrade** a busy road near its sites (volume / capacity â‰¥ `upgrade_vc`; track â†’ dirt â†’
//!    gravel â†’ paved; worn tracks included).
//! 4. **Pave** a long truck leg that runs mostly off-road: a gravel road along the route assist.
//! 5. **Rail link** a heavy long haul with no yards: a freight yard near each end and a railway
//!    between them (route assist); hauls then go by rail (RD-7 intermodal).
//!
//! Pure planner [`plan_infrastructure`] over an [`InfraView`]; [`ai_infrastructure_system`] builds
//! the view and carries the action out. Tuning: `road_tiers.ron` `ai`.

use std::collections::{BTreeMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::bridges::{bridge_rebuild, BridgeBook, BridgeRebuild};
use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
use crate::construction::corridor_link::{CorridorLinkRequest, LinkKind};
use crate::construction::corridor_works::road_repair::{RoadRepairQueue, RoadRepairRequest};
use crate::construction::{ConstructionPlanQueue, ConstructionIntent, ConstructionType};
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::economy::logistics::orders::{LogisticsOrdersSnapshotRes, OwnerId, SiteLegRouteBook};
use crate::infrastructure::road_tier::AiRoadTuning;
use crate::infrastructure::RoadTier;
use crate::strategic::{BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteArchetype, SiteId};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// One infrastructure decision.
#[derive(Clone, Debug, PartialEq)]
pub enum InfraAction {
    ClearRubble { tiles: Vec<IVec2> },
    Rebuild(BridgeRebuild),
    Repair { a: BuildSiteTile, b: BuildSiteTile },
    Upgrade { a: BuildSiteTile, b: BuildSiteTile, to: RoadTier },
    PaveLeg { from: Vec2, to: Vec2 },
    RailLink { from: Vec2, to: Vec2 },
}

/// What the faction sees of its network (tile units).
#[derive(Clone, Debug, Default)]
pub struct InfraView {
    /// Where its sites stand.
    pub sites: Vec<Vec2>,
    /// Road stretches near its sites: ends, tier, volume / capacity.
    pub roads: Vec<(BuildSiteTile, BuildSiteTile, RoadTier, f32)>,
    /// Rebuild orders for fallen bridges on its own roads near its sites.
    pub fallen: Vec<BridgeRebuild>,
    /// Stretches of its own roads near its sites damaged enough to repair (RD-10) that no repair is
    /// on yet. Empty while it may not order another.
    pub damaged: Vec<(BuildSiteTile, BuildSiteTile)>,
    /// Blocked stretches near its sites and the rubble / crater tiles on them.
    pub blocked: Vec<Vec<IVec2>>,
    /// Its truck legs: ends, metres on roads, metres off-road.
    pub legs: Vec<(Vec2, Vec2, f32, f32)>,
    /// Its hauls: ends, units per hour.
    pub hauls: Vec<(Vec2, Vec2, f32)>,
    /// Its freight yards.
    pub yards: Vec<Vec2>,
    /// Its legs with no truck route at all (a site cut off from the depot): ends (open tiles).
    pub stranded: Vec<(Vec2, Vec2)>,
    /// Ends of the links it already asked for (building, done or given up). Asking again
    /// re-opens a failed link with fresh attempts: the AI re-asked one leg ~419 times a run.
    pub asked: Vec<(Vec2, Vec2)>,
}

impl InfraView {
    fn already_asked(&self, from: Vec2, to: Vec2) -> bool {
        self.asked.iter().any(|(a, b)| a.distance(from) < 1.0 && b.distance(to) < 1.0)
    }
}

/// The faction's next infrastructure action, most urgent first.
#[must_use]
pub fn plan_infrastructure(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction> {
    if let Some(tiles) = v.blocked.iter().find(|t| !t.is_empty()) {
        return Some(InfraAction::ClearRubble { tiles: tiles.clone() });
    }
    // A fallen bridge cuts the road, and a road repair over it waits for the deck.
    if let Some(order) = v.fallen.first() {
        return Some(InfraAction::Rebuild(*order));
    }
    // RD-10: a washed-out or blast-broken road is mended before anything new is built.
    if let Some((a, b)) = v.damaged.first() {
        return Some(InfraAction::Repair { a: *a, b: *b });
    }
    // A site no truck can reach starves (12-10: an AI coal plant across a ridge from its HQ had
    // coal and water orders "waiting: no route" all game): ask for a road to it, once.
    if let Some((from, to)) = v.stranded.iter().find(|(a, b)| !v.already_asked(*a, *b)) {
        return Some(InfraAction::PaveLeg { from: *from, to: *to });
    }
    if let Some((a, b, tier, _)) = v
        .roads
        .iter()
        .filter(|(_, _, tier, vc)| *vc >= t.upgrade_vc && matches!(tier, RoadTier::Track | RoadTier::Dirt | RoadTier::Gravel))
        .max_by(|x, y| x.3.total_cmp(&y.3))
    {
        return Some(InfraAction::Upgrade { a: *a, b: *b, to: crate::construction::next_road_tier(*tier) });
    }
    // A faction that has no yard yet spends its step on the railway once a haul is long and
    // heavy enough. Paving every off-road spur first meant the yard was never committed.
    if v.yards.is_empty() {
        if let Some(action) = rail_link(v, t, rail_reach, rail_min_tiles) {
            return Some(action);
        }
    }
    if let Some((from, to, _, _)) = v
        .legs
        .iter()
        .filter(|(a, b, road, off)| {
            *off >= t.pave_min_offroad_m && *road / (*road + *off).max(1.0) <= t.pave_max_road_share && !v.already_asked(*a, *b)
        })
        .max_by(|x, y| x.3.total_cmp(&y.3))
    {
        return Some(InfraAction::PaveLeg { from: *from, to: *to });
    }
    rail_link(v, t, rail_reach, rail_min_tiles)
}

fn rail_link(v: &InfraView, t: &AiRoadTuning, rail_reach: f32, rail_min_tiles: f32) -> Option<InfraAction> {
    let near_yard = |p: Vec2| v.yards.iter().any(|y| y.distance(p) <= rail_reach * 3.0);
    let (from, to, _) = v
        .hauls
        .iter()
        .filter(|(a, b, uh)| *uh >= t.rail_min_units_h && a.distance(*b) >= rail_min_tiles && !(near_yard(*a) && near_yard(*b)))
        .max_by(|x, y| x.2.total_cmp(&y.2))?;
    Some(InfraAction::RailLink { from: *from, to: *to })
}

/// Everything the brain reads (one domain: the faction's network use; read only).
#[derive(SystemParam)]
pub struct InfraInputs<'w> {
    snapshot: Option<Res<'w, LogisticsOrdersSnapshotRes>>,
    legs: Option<Res<'w, SiteLegRouteBook>>,
    network: Option<Res<'w, CorridorNetwork>>,
    flow: Option<Res<'w, crate::economy::logistics::road_flow::RoadFlowBook>>,
    directory: Option<Res<'w, crate::systems::transport::TransportEdgeDirectory>>,
    debris: Option<Res<'w, crate::economy::logistics::debris_block::DebrisRouteBlockBook>>,
    condition: Option<Res<'w, crate::economy::logistics::road_condition::RoadConditionBook>>,
    repairs: Option<Res<'w, RoadRepairQueue>>,
    bridges: Option<Res<'w, BridgeBook>>,
    delta: Option<Res<'w, crate::terrain::ground_deform::GroundDeltaBook>>,
    links: Option<Res<'w, crate::construction::corridor_link::CorridorLinkBook>>,
}

/// Ground the corridor checks and route assist read.
#[derive(SystemParam)]
pub struct InfraTerrain<'w> {
    params: Option<Res<'w, crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
}

/// Where the brain's actions go (request queues of their owners).
#[derive(SystemParam)]
pub struct InfraSinks<'w> {
    queue: Option<ResMut<'w, ConstructionPlanQueue>>,
    commits: Option<ResMut<'w, Messages<CommitConstructionSiteEvent>>>,
    deform: Option<ResMut<'w, crate::terrain::ground_deform::GroundDeformQueue>>,
    link_requests: Option<MessageWriter<'w, CorridorLinkRequest>>,
    repair_requests: Option<MessageWriter<'w, RoadRepairRequest>>,
}

/// Road sections an upgrade may be ordered for: each once, at the tier it stands at now, without
/// those a line already ordered still waits for material on. The old line stays under its upgrade,
/// so reading every line ordered (and paid for) the same upgrade again each time.
fn upgradable_sections(net: &CorridorNetwork) -> Vec<(BuildSiteTile, BuildSiteTile, RoadTier)> {
    let key = |a: BuildSiteTile, b: BuildSiteTile| ((a.x, a.z).min((b.x, b.z)), (a.x, a.z).max((b.x, b.z)));
    let on_order: HashSet<_> = net
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail() && net.awaits_works(s.id))
        .flat_map(|s| s.spans())
        .map(|(a, b)| key(a, b))
        .collect();
    net.road_spans()
        .filter(|(_, a, b)| !on_order.contains(&key(*a, *b)))
        .filter_map(|(s, a, b)| Some((a, b, s.kind.road_tier()?)))
        .collect()
}

fn centre(t: BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

/// Rebuild orders for the fallen bridges on `slot`'s own roads.
fn fallen_crossings(net: &CorridorNetwork, bridges: &BridgeBook, slot: u8) -> Vec<BridgeRebuild> {
    bridges.bridges.iter().filter_map(|b| bridge_rebuild(net, b)).filter(|r| r.owner_slot == slot).collect()
}

impl InfraInputs<'_> {
    fn view(&self, slot: u8, t: &AiRoadTuning) -> Option<InfraView> {
        let snap: &LogisticsOrdersSnapshot = &self.snapshot.as_deref()?.0;
        let owner = OwnerId(slot);
        let pos = |id: crate::economy::logistics::orders::model::SiteId| snap.site(id).map(|s| Vec2::from(s.world_xz) / TILE_METRES_GAMEPLAY);
        let sites: Vec<Vec2> = snap.sites.iter().filter(|s| s.owner == owner).map(|s| Vec2::from(s.world_xz) / TILE_METRES_GAMEPLAY).collect();
        if sites.is_empty() {
            return None;
        }
        let near = |p: Vec2| sites.iter().any(|s| s.distance(p) <= t.near_tiles);
        let dir = self.directory.as_deref();
        let mut roads = Vec::new();
        let mut blocked = Vec::new();
        let mut damaged = Vec::new();
        let may_repair = self.repairs.as_deref().is_some_and(|r| r.ai_may_order(slot));
        let on_repair = |a, b| self.repairs.as_deref().is_some_and(|r| r.job_on(a, b).is_some());
        let rebuild = crate::infrastructure::road_tier_table().condition.rebuild_damage;
        let rubble: HashSet<IVec2> = self
            .debris
            .as_deref()
            .map(|b| {
                b.blocked
                    .iter()
                    .filter_map(|k| {
                        let (x, z) = k.strip_prefix('t')?.split_once('_')?;
                        Some(IVec2::new(x.parse().ok()?, z.parse().ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(net) = self.network.as_deref() {
            for seg in &net.segments {
                for (a, b) in seg.spans() {
                    if !near((centre(a) + centre(b)) * 0.5) {
                        continue;
                    }
                    let on: Vec<IVec2> = crate::construction::build_site_tiles_between(a, b)
                        .into_iter()
                        .map(|t| IVec2::new(t.x as i32, t.z as i32))
                        .filter(|t| rubble.contains(t))
                        .collect();
                    if !on.is_empty() {
                        blocked.push(on);
                    }
                    if matches!(seg.kind, CorridorKind::Road { .. }) {
                        let id = dir.and_then(|d| crate::construction::find_edge_id_for_segment(d, a, b));
                        if may_repair
                            && seg.owner_slot == slot
                            && id.is_some_and(|id| self.condition.as_deref().is_some_and(|c| c.damage(id) >= rebuild))
                            && !on_repair(a, b)
                        {
                            damaged.push((a, b));
                        }
                    }
                }
            }
            for (a, b, tier) in upgradable_sections(net) {
                if near((centre(a) + centre(b)) * 0.5) {
                    let id = dir.and_then(|d| crate::construction::find_edge_id_for_segment(d, a, b));
                    let vc = id.and_then(|id| self.flow.as_deref().and_then(|f| f.by_edge.get(&id))).map_or(0.0, |f| f.vc());
                    roads.push((a, b, tier, vc));
                }
            }
        }
        let mut fallen = match (self.network.as_deref(), self.bridges.as_deref()) {
            (Some(net), Some(bridges)) => fallen_crossings(net, bridges, slot),
            _ => Vec::new(),
        };
        fallen.retain(|r| near((centre(r.a) + centre(r.b)) * 0.5));
        let offroad = crate::infrastructure::road_tier_table().offroad_speed_mps();
        let legs = self
            .legs
            .as_deref()
            .map(|book| {
                book.legs
                    .iter()
                    .filter(|((a, _), leg)| leg.is_reachable() && snap.site(*a).is_some_and(|s| s.owner == owner))
                    .filter_map(|((a, b), leg)| {
                        let (road, off) = leg.route.road_offroad_m(offroad);
                        Some((pos(*a)?, pos(*b)?, road, off))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hauls = snap
            .orders
            .iter()
            .filter(|o| o.owner == owner && !o.status.is_terminal())
            .filter_map(|o| Some((pos(o.source)?, pos(o.sink)?, o.throughput_per_min * 60.0)))
            .collect();
        let yards = snap
            .sites
            .iter()
            .filter(|s| s.owner == owner && s.role == SiteRole::Yard)
            .map(|s| Vec2::from(s.world_xz) / TILE_METRES_GAMEPLAY)
            .collect();
        let stranded = self
            .legs
            .as_deref()
            .map(|book| {
                book.legs
                    .iter()
                    .filter(|((a, b), leg)| {
                        !leg.is_reachable()
                            && leg.failed_plans > 0
                            && snap.site(*a).is_some_and(|s| s.owner == owner)
                            && snap.site(*b).is_some_and(|s| s.owner == owner)
                    })
                    .map(|(_, leg)| (leg.from_tile, leg.to_tile))
                    .collect()
            })
            .unwrap_or_default();
        let asked = self
            .links
            .as_deref()
            .map(|book| {
                book.intents
                    .iter()
                    .filter(|i| i.owner_slot == slot && i.phase != crate::construction::corridor_link::LinkPhase::Abandoned)
                    .map(|i| (i.from, i.to))
                    .collect()
            })
            .unwrap_or_default();
        Some(InfraView { sites, roads, fallen, damaged, blocked, legs, hauls, yards, stranded, asked })
    }
}

/// Each enabled AI faction takes at most one infrastructure action per `ai.interval_s`.
pub fn ai_infrastructure_system(
    clock: Option<Res<SimStepClock>>,
    controllers: Query<(Entity, &FactionAiController)>,
    inputs: InfraInputs,
    terrain: InfraTerrain,
    mut sinks: InfraSinks,
    mut last: Local<BTreeMap<u8, u64>>,
) {
    let Some(clock) = clock else {
        return;
    };
    let table = crate::infrastructure::road_tier_table();
    let t = &table.ai;
    for (entity, c) in &controllers {
        if !c.enabled {
            continue;
        }
        // Stagger factions so they do not all plan in the same step.
        let due = last.get(&c.slot).map_or(clock.steps >= u64::from(c.slot) * 7, |s| clock.steps >= s + t.interval_s);
        if !due {
            continue;
        }
        last.insert(c.slot, clock.steps);
        let Some(view) = inputs.view(c.slot, t) else {
            continue;
        };
        let Some(action) = plan_infrastructure(&view, t, table.rail.yard_reach_tiles, table.rail.intermodal_min_tiles) else {
            continue;
        };
        bevy::log::info!(target: "ai::infrastructure", slot = c.slot, ?action, "AI infrastructure");
        carry_out(c.slot, entity, &action, &inputs, &terrain, &mut sinks);
    }
}

fn carry_out(slot: u8, owner: Entity, action: &InfraAction, inputs: &InfraInputs, terrain: &InfraTerrain<'_>, sinks: &mut InfraSinks) {
    match action {
        InfraAction::ClearRubble { tiles } => {
            let (Some(delta), Some(deform)) = (inputs.delta.as_deref(), sinks.deform.as_deref_mut()) else {
                return;
            };
            // Engineers level the loose heap / fill the crater back; graded fill (dams, causeways) stays.
            let cells: Vec<(IVec2, f32)> = tiles.iter().map(|t| (*t, -delta.debris_at(t.x, t.y))).filter(|(_, d)| d.abs() > 0.05).collect();
            if !cells.is_empty() {
                deform.push(crate::terrain::ground_deform::GroundDeformOp::Grade { cells });
            }
        }
        InfraAction::Repair { a, b } => {
            let Some(repairs) = sinks.repair_requests.as_mut() else { return };
            repairs.write(RoadRepairRequest { owner_slot: slot, a: *a, b: *b });
        }
        InfraAction::Upgrade { a, b, to } => {
            let Some(queue) = sinks.queue.as_deref_mut() else { return };
            queue.enqueue(ConstructionIntent {
                entity_type: ConstructionType::RoadSegment { head: *a, tail: *b, tier: *to },
                world_position: (centre(*a) + centre(*b)) * 0.5,
                rotation: 0.0,
            });
            if let Some(plan) = queue.plans.last_mut() {
                plan.charged = true;
                plan.owner_slot = slot;
            }
        }
        InfraAction::Rebuild(order) => {
            let Some(queue) = sinks.queue.as_deref_mut() else { return };
            order.queue(queue);
        }
        InfraAction::PaveLeg { from, to } => {
            // L1: continuous link intent (assist/retry/gaps) â€” not a one-shot silent partial.
            let Some(links) = sinks.link_requests.as_mut() else { return };
            links.write(CorridorLinkRequest {
                owner_slot: slot,
                kind: LinkKind::Road(RoadTier::Gravel),
                from: *from,
                to: *to,
            });
        }
        InfraAction::RailLink { from, to } => {
            // A yard beside each end, then a railway link intent between the yards.
            let (Some(params), Some(commits), Some(links)) = (
                terrain.params.as_deref(),
                sinks.commits.as_deref_mut(),
                sinks.link_requests.as_mut(),
            ) else {
                return;
            };
            let yard_at = |p: Vec2, away: Vec2| {
                let o = (p + (away - p).normalize_or_zero() * 4.0).floor().as_ivec2();
                IVec2::new(o.x.clamp(1, params.width as i32 - 10), o.y.clamp(1, params.height as i32 - 5))
            };
            let (ya, yb) = (yard_at(*from, *to), yard_at(*to, *from));
            for y in [ya, yb] {
                commits.write(CommitConstructionSiteEvent {
                    site_id: SiteId::UNASSIGNED,
                    owner,
                    archetype: SiteArchetype::RailDepot,
                    origin: BuildSiteTile { x: y.x as u32, z: y.y as u32 },
                    footprint: FootprintTiles { width: 8, depth: 3 },
                    layer: LayerType::Surface,
                    catalog_id: Some("freight_yard_v1".into()),
                    placement: None,
                    start_built: false,
                    package_revision: 0,
                    recall_from: None,
                    recall_reason: None,
                    equipment_state: None,
                });
            }
            let track = |y: IVec2| y.as_vec2() + Vec2::new(4.0, 4.5);
            links.write(CorridorLinkRequest {
                owner_slot: slot,
                kind: LinkKind::Rail,
                from: track(ya),
                to: track(yb),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> AiRoadTuning {
        AiRoadTuning::default()
    }

    fn tile(x: u32, z: u32) -> BuildSiteTile {
        BuildSiteTile { x, z }
    }

    #[test]
    fn rubble_first_then_the_busiest_unpaved_road() {
        let mut v = InfraView { sites: vec![Vec2::ZERO], ..Default::default() };
        v.roads = vec![(tile(0, 0), tile(8, 0), RoadTier::Dirt, 0.9), (tile(8, 0), tile(16, 0), RoadTier::Gravel, 0.7), (tile(0, 4), tile(8, 4), RoadTier::Paved, 2.0)];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::Upgrade { a: tile(0, 0), b: tile(8, 0), to: RoadTier::Gravel }), "paved roads are not upgraded here");
        v.damaged = vec![(tile(0, 4), tile(8, 4))];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::Repair { a: tile(0, 4), b: tile(8, 4) }), "a damaged road is mended first");
        v.blocked = vec![vec![IVec2::new(3, 0)]];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::ClearRubble { tiles: vec![IVec2::new(3, 0)] }));
    }

    #[test]
    fn a_fallen_bridge_on_its_own_road_is_laid_over_once() {
        use crate::construction::bridges::{bridge_for_run, WetRun};
        let kind = CorridorKind::Road { tier: RoadTier::Paved, lanes: 2 };
        let mut net = CorridorNetwork::default();
        let road = net.add_segment(kind.clone(), tile(0, 10), tile(40, 10)).expect("road");
        net.mark_charged(road, 1);
        net.finish_works(road);
        let run = WetRun { a: Vec2::new(13.5, 10.5), b: Vec2::new(27.0, 10.5), top_m: 0.0, depth_m: 3.0, current_mps: 1.0 };
        let mut book = BridgeBook::default();
        book.bridges.push(bridge_for_run(road, &kind, run, 5.0, None));
        assert!(fallen_crossings(&net, &book, 1).is_empty(), "standing");
        book.bridges[0].sections[0].fallen = true;
        assert!(fallen_crossings(&net, &book, 2).is_empty(), "another side's road");
        book.bridges[0].overtopped = true;
        assert!(fallen_crossings(&net, &book, 1).is_empty(), "water over the deck");
        book.bridges[0].overtopped = false;

        let found = fallen_crossings(&net, &book, 1);
        assert_eq!(found.len(), 1);
        let order = found[0];
        let (a, b) = (order.a, order.b);
        assert!(centre(a).x < 12.5 && centre(b).x > 28.0, "the whole deck: {a:?} {b:?}");
        assert_eq!((order.tier, order.bridge), (RoadTier::Paved, book.bridges[0].bridge_type));
        let v = InfraView { fallen: found, damaged: vec![(a, b)], ..Default::default() };
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::Rebuild(order)), "before the road repair");

        let mut queue = ConstructionPlanQueue::default();
        order.queue(&mut queue);
        order.queue(&mut queue);
        assert_eq!(queue.plans.len(), 1, "ordered once");
        let plan = &queue.plans[0];
        assert_eq!((plan.charged, plan.owner_slot, plan.bridge), (true, 1, Some(order.bridge)), "billed to the faction");
        let again = net.add_segment(kind, a, b).expect("laid over");
        net.mark_charged(again, 1);
        assert!(fallen_crossings(&net, &book, 1).is_empty(), "on order");
    }

    #[test]
    fn an_upgrade_on_order_or_done_is_not_ordered_again() {
        let road = |tier| CorridorKind::Road { tier, lanes: 2 };
        let mut net = CorridorNetwork::default();
        net.add_segment(road(RoadTier::Gravel), tile(0, 0), tile(7, 0)).expect("old road");
        assert_eq!(upgradable_sections(&net), vec![(tile(0, 0), tile(7, 0), RoadTier::Gravel)]);
        let paved = net.add_segment(road(RoadTier::Paved), tile(0, 0), tile(7, 0)).expect("upgrade");
        net.mark_charged(paved, 1);
        assert!(upgradable_sections(&net).is_empty(), "ordered, waiting for its material");
        net.finish_works(paved);
        assert_eq!(upgradable_sections(&net), vec![(tile(0, 0), tile(7, 0), RoadTier::Paved)], "the gravel under it is gone from view");
    }

    #[test]
    fn a_long_mostly_off_road_leg_gets_a_road_and_a_heavy_long_haul_gets_rail() {
        let mut v = InfraView { sites: vec![Vec2::ZERO], ..Default::default() };
        v.legs = vec![(Vec2::ZERO, Vec2::new(80.0, 0.0), 100.0, 1200.0), (Vec2::ZERO, Vec2::new(20.0, 0.0), 300.0, 30.0)];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::PaveLeg { from: Vec2::ZERO, to: Vec2::new(80.0, 0.0) }));
        v.legs.clear();
        v.hauls = vec![(Vec2::ZERO, Vec2::new(200.0, 0.0), 500.0), (Vec2::ZERO, Vec2::new(30.0, 0.0), 900.0)];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::RailLink { from: Vec2::ZERO, to: Vec2::new(200.0, 0.0) }), "the short haul stays on the road");
        v.yards = vec![Vec2::new(2.0, 0.0), Vec2::new(198.0, 0.0)];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), None, "yards already serve it");
        v.yards.clear();
        v.legs = vec![(Vec2::ZERO, Vec2::new(80.0, 0.0), 100.0, 1200.0)];
        assert_eq!(
            plan_infrastructure(&v, &t(), 10.0, 60.0),
            Some(InfraAction::RailLink { from: Vec2::ZERO, to: Vec2::new(200.0, 0.0) }),
            "the first yard comes before another gravel spur"
        );
    }

    #[test]
    fn a_link_already_asked_for_is_not_asked_again_and_a_cut_off_site_comes_first() {
        let mut v = InfraView { sites: vec![Vec2::ZERO], ..Default::default() };
        let far = (Vec2::ZERO, Vec2::new(80.0, 0.0), 100.0, 1200.0);
        let next = (Vec2::ZERO, Vec2::new(0.0, 60.0), 50.0, 900.0);
        v.legs = vec![far, next];
        v.asked = vec![(far.0, far.1)];
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), Some(InfraAction::PaveLeg { from: next.0, to: next.1 }), "moves on to the next leg");
        v.asked.push((next.0, next.1));
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), None, "nothing new to ask");
        v.stranded = vec![(Vec2::new(1.0, 1.0), Vec2::new(20.0, 13.0))];
        assert_eq!(
            plan_infrastructure(&v, &t(), 10.0, 60.0),
            Some(InfraAction::PaveLeg { from: Vec2::new(1.0, 1.0), to: Vec2::new(20.0, 13.0) }),
            "a site trucks cannot reach gets its road"
        );
        v.asked.push((Vec2::new(1.0, 1.0), Vec2::new(20.0, 13.0)));
        assert_eq!(plan_infrastructure(&v, &t(), 10.0, 60.0), None, "and only once");
    }
}
