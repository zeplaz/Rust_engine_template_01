//! Transport nav reachability for facility pairs (LOG-A-04 / A-05).
//!
//! CQ-53: production paths use a single costed Dijkstra (base traversal × NAV-13 forecast),
//! not unweighted BFS.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use bevy::prelude::*;

use crate::construction::ConstructionWorldRevision;
use crate::economy::resource_flow::TransportMode;
use crate::strategic::{BuildSiteTile, LogisticsGraph, PlannedSite};
use crate::systems::navigation::LogisticsCostForecastBook;
use crate::systems::transport::{
    TransportCostCache, TransportEdgeDirectory, TransportEdgeId, TransportNavExport,
};

use super::types::{
    CachedRoute, FacilityPortal, LogisticsRouteDirtyTiles, RouteCache, RouteHandle, RoutePathStore,
};

#[must_use]
pub fn tile_node_key(tile: BuildSiteTile) -> String {
    format!("t{}_{}", tile.x, tile.z)
}

#[must_use]
pub fn topology_revision_u32(graph_revision: u64, construction_rev: u64) -> u32 {
    (graph_revision as u32) ^ (construction_rev as u32).rotate_left(7)
}

fn agent_for_mode(mode: TransportMode) -> &'static str {
    match mode {
        TransportMode::Truck => "road_vehicle",
        TransportMode::Rail => "rail_train",
        TransportMode::Pipeline | TransportMode::Conveyor => "road_vehicle",
    }
}

/// Search state: an edge and the node it is left by (`true` = its head).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EdgeExit {
    edge: TransportEdgeId,
    at_head: bool,
}

#[derive(Clone, Copy)]
struct EdgeDijkstraState {
    cost: f32,
    state: EdgeExit,
}

impl PartialEq for EdgeDijkstraState {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost && self.state == other.state
    }
}
impl Eq for EdgeDijkstraState {}
impl PartialOrd for EdgeDijkstraState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for EdgeDijkstraState {
    fn cmp(&self, other: &Self) -> Ordering {
        // Min-heap via reverse float order.
        other
            .cost
            .partial_cmp(&self.cost)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.state.edge.0.cmp(&other.state.edge.0))
            .then_with(|| self.state.at_head.cmp(&other.state.at_head))
    }
}

/// CQ-53 single route-cost search on the transport edge graph, both ways along every edge.
///
/// The state is the edge *and the node it is left by*: at that node any edge touching it may be
/// taken next, in either direction. (The old edge-to-edge search only followed an edge's stored
/// successors and predecessors, so a truck driving against an edge's stored direction could not
/// turn onto a sibling edge at a junction — return trips found no road and went cross-country.)
/// The path starts at `from` and ends arriving at `to`, so [`chain_edge_nodes`] always chains it.
#[cfg(test)]
pub(super) fn dijkstra_path_between_nodes(
    ends: &HashMap<TransportEdgeId, (String, String)>,
    from: &str,
    to: &str,
    edge_cost: impl FnMut(TransportEdgeId) -> f32,
) -> Option<Vec<TransportEdgeId>> {
    PreparedRouteGraph::new(ends).path_between_nodes(from, to, edge_cost)
}

/// Incidence prepared once per route request. Costs remain memoized per individual search.
struct PreparedRouteGraph<'a> {
    ends: &'a HashMap<TransportEdgeId, (String, String)>,
    at_node: HashMap<&'a str, Vec<TransportEdgeId>>,
}

impl<'a> PreparedRouteGraph<'a> {
    fn new(ends: &'a HashMap<TransportEdgeId, (String, String)>) -> Self {
        let mut at_node: HashMap<&str, Vec<TransportEdgeId>> = HashMap::new();
        for (id, (head, tail)) in ends {
            at_node.entry(head.as_str()).or_default().push(*id);
            if tail != head {
                at_node.entry(tail.as_str()).or_default().push(*id);
            }
        }
        for v in at_node.values_mut() {
            v.sort_by_key(|id| id.0);
        }
        Self { ends, at_node }
    }

    /// Every node joined to one of `starts` by open edges (themselves included, if they have any).
    fn joined_to(&self, starts: &[IVec2], mut edge_cost: impl FnMut(TransportEdgeId) -> f32) -> Vec<IVec2> {
        let keys: Vec<String> = starts.iter().map(|n| format!("t{}_{}", n.x, n.y)).collect();
        let mut stack: Vec<&str> = keys.iter().filter_map(|k| self.at_node.get_key_value(k.as_str()).map(|(k, _)| *k)).collect();
        let mut seen: HashSet<&str> = stack.iter().copied().collect();
        let mut tried: HashSet<TransportEdgeId> = HashSet::new();
        while let Some(node) = stack.pop() {
            for id in self.at_node.get(node).into_iter().flatten() {
                if !tried.insert(*id) || !edge_cost(*id).is_finite() {
                    continue;
                }
                let Some((head, tail)) = self.ends.get(id) else { continue };
                for end in [head.as_str(), tail.as_str()] {
                    if seen.insert(end) {
                        stack.push(end);
                    }
                }
            }
        }
        let mut nodes: Vec<IVec2> = seen.into_iter().filter_map(parse_tile_xy).collect();
        nodes.sort_by_key(|n| (n.x, n.y));
        nodes
    }

    fn path_between_tiles(
        &self,
        from: BuildSiteTile,
        to: BuildSiteTile,
        edge_cost: impl FnMut(TransportEdgeId) -> f32,
    ) -> Option<Vec<TransportEdgeId>> {
        if from == to {
            return Some(Vec::new());
        }
        let path = self.path_between_nodes(&tile_node_key(from), &tile_node_key(to), edge_cost)?;
        if path.is_empty() { None } else { Some(path) }
    }

    fn path_between_nodes(
        &self,
        from: &str,
        to: &str,
        mut edge_cost: impl FnMut(TransportEdgeId) -> f32,
    ) -> Option<Vec<TransportEdgeId>> {
        let Self { ends, at_node } = self;
        // Leaving `node` along `id`: the state exits at the edge's other end.
        let leave = |id: TransportEdgeId, node: &str| -> Option<EdgeExit> {
            let (head, tail) = ends.get(&id)?;
            if tail == node {
                Some(EdgeExit { edge: id, at_head: true })
            } else if head == node {
                Some(EdgeExit { edge: id, at_head: false })
            } else {
                None
            }
        };
        let exit_node = |s: EdgeExit| -> Option<&str> {
            ends.get(&s.edge).map(|(h, t)| if s.at_head { h.as_str() } else { t.as_str() })
        };
        let mut best: HashMap<EdgeExit, f32> = HashMap::new();
        let mut parent: HashMap<EdgeExit, EdgeExit> = HashMap::new();
        let mut heap = BinaryHeap::new();
        let mut costs: HashMap<TransportEdgeId, f32> = HashMap::new();
        let mut cost_of = |id: TransportEdgeId| *costs.entry(id).or_insert_with(|| edge_cost(id));
        for &id in at_node.get(from).into_iter().flatten() {
            let c = cost_of(id);
            // Flooded / rubble edges cost infinity: they are walls, not just expensive.
            let Some(s) = leave(id, from).filter(|_| c.is_finite()) else {
                continue;
            };
            let c = c.max(1e-3);
            if best.get(&s).is_none_or(|&b| c < b) {
                best.insert(s, c);
                heap.push(EdgeDijkstraState { cost: c, state: s });
            }
        }
        let mut found: Option<EdgeExit> = None;
        while let Some(EdgeDijkstraState { cost, state: cur }) = heap.pop() {
            if best.get(&cur).is_some_and(|&b| cost > b + 1e-4) {
                continue;
            }
            let Some(node) = exit_node(cur) else { continue };
            if node == to {
                found = Some(cur);
                break;
            }
            for &next in at_node.get(node).into_iter().flatten() {
                if next == cur.edge {
                    continue;
                }
                let step = cost_of(next);
                let Some(ns) = leave(next, node).filter(|_| step.is_finite()) else {
                    continue;
                };
                let nd = cost + step.max(1e-3);
                if best.get(&ns).is_none_or(|&b| nd + 1e-4 < b) {
                    best.insert(ns, nd);
                    parent.insert(ns, cur);
                    heap.push(EdgeDijkstraState { cost: nd, state: ns });
                }
            }
        }
        let mut cur = found?;
        let mut path = vec![cur.edge];
        while let Some(&p) = parent.get(&cur) {
            path.push(p.edge);
            cur = p;
        }
        path.reverse();
        Some(path)
    }
}

/// Base edge cost from the transport cost cache (1.0 when missing).
#[must_use]
pub fn base_edge_route_cost(cache: Option<&TransportCostCache>, id: TransportEdgeId) -> f32 {
    cache
        .and_then(|c| c.by_edge.get(&id).copied())
        .filter(|c| c.is_finite() && *c > 0.0)
        .unwrap_or(1.0)
}

/// CQ-51/52 soft penalty from nav field (heat + wildlife) at edge endpoints.
#[must_use]
pub fn nav_field_edge_penalty(
    nav: Option<&crate::compute::NavFieldFrame>,
    directory: Option<&TransportEdgeDirectory>,
    id: TransportEdgeId,
) -> f32 {
    let Some(nav) = nav else {
        return 0.0;
    };
    let mut penalty = (nav.mean_heat_cost * 0.25).clamp(0.0, 0.5);
    let Some(meta) = directory.and_then(|d| d.by_edge.get(&id)) else {
        return penalty;
    };
    for key in [&meta.head_key, &meta.tail_key] {
        let Some(coord) = parse_tile_xy(key) else {
            continue;
        };
        for s in &nav.wildlife_soft_samples {
            if s.chunk == coord {
                penalty = penalty.max(s.soft_cost);
            }
        }
        for s in &nav.heat_cost_samples {
            if s.chunk == coord {
                penalty = penalty.max(s.heat_cost);
            }
        }
    }
    penalty.clamp(0.0, 1.0)
}

fn parse_tile_xy(key: &str) -> Option<bevy::math::IVec2> {
    let rest = key.strip_prefix('t')?;
    let (xs, zs) = rest.split_once('_')?;
    Some(bevy::math::IVec2::new(xs.parse().ok()?, zs.parse().ok()?))
}

/// CQ-53/51/52: base × NAV-13 forecast × (1 + heat/wildlife soft).
#[must_use]
pub fn route_edge_cost(
    cache: Option<&TransportCostCache>,
    forecast: Option<&LogisticsCostForecastBook>,
    depart_tick: u64,
    id: TransportEdgeId,
) -> f32 {
    route_edge_cost_with_nav(cache, forecast, None, None, None, None, None, None, depart_tick, id)
}

/// Bridge state of a transport edge, if it runs over a bridge.
#[must_use]
pub fn bridge_edge_state(
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    directory: Option<&TransportEdgeDirectory>,
    id: TransportEdgeId,
) -> Option<crate::construction::bridges::BridgeEdgeState> {
    let book = bridges.filter(|b| !b.bridges.is_empty())?;
    let meta = directory.and_then(|d| d.by_edge.get(&id))?;
    let (h, t) = (parse_tile_xy(&meta.head_key)?, parse_tile_xy(&meta.tail_key)?);
    let c = |v: bevy::math::IVec2| Vec2::new(v.x as f32 + 0.5, v.y as f32 + 0.5);
    book.edge_state(c(h), c(t))
}

/// Hard block when head or tail tile is under rubble / in a crater (DW-1 reader).
#[must_use]
pub fn debris_blocks_route_edge(
    debris: Option<&super::debris_block::DebrisRouteBlockBook>,
    directory: Option<&TransportEdgeDirectory>,
    id: TransportEdgeId,
) -> bool {
    let (Some(debris), Some(meta)) = (debris, directory.and_then(|d| d.by_edge.get(&id))) else {
        return false;
    };
    debris.blocks_key(&meta.head_key) || debris.blocks_key(&meta.tail_key)
}

/// A road node this close (tiles) to a deck line stands on the deck, not on the bank.
const DECK_NODE_TILES: f32 = 0.25;

/// Whether every rubble or crater tile at this edge's ends lies under a bridge deck: it is in the
/// river bed, not on the road. What a strike does to the deck itself is in its sections.
fn debris_is_under_deck(
    debris: Option<&super::debris_block::DebrisRouteBlockBook>,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    directory: Option<&TransportEdgeDirectory>,
    id: TransportEdgeId,
) -> bool {
    let (Some(debris), Some(book), Some(meta)) = (debris, bridges, directory.and_then(|d| d.by_edge.get(&id))) else {
        return false;
    };
    [&meta.head_key, &meta.tail_key].into_iter().filter(|key| debris.blocks_key(key)).all(|key| {
        parse_tile_xy(key)
            .is_some_and(|n| book.bridges.iter().any(|b| b.distance_to(tile_centre(n)) < DECK_NODE_TILES))
    })
}

/// Hard block when head or tail tile is in the flood book (DF-9).
#[must_use]
pub fn flood_blocks_route_edge(
    flood: Option<&crate::systems::water::FloodRouteBlockBook>,
    directory: Option<&TransportEdgeDirectory>,
    id: TransportEdgeId,
) -> bool {
    let Some(flood) = flood else {
        return false;
    };
    let Some(meta) = directory.and_then(|d| d.by_edge.get(&id)) else {
        return false;
    };
    flood.blocks_key(&meta.head_key) || flood.blocks_key(&meta.tail_key)
}

#[must_use]
pub fn route_edge_cost_with_nav(
    cache: Option<&TransportCostCache>,
    forecast: Option<&LogisticsCostForecastBook>,
    nav: Option<&crate::compute::NavFieldFrame>,
    directory: Option<&TransportEdgeDirectory>,
    flood: Option<&crate::systems::water::FloodRouteBlockBook>,
    debris: Option<&super::debris_block::DebrisRouteBlockBook>,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    flow: Option<&super::road_flow::RoadFlowBook>,
    depart_tick: u64,
    id: TransportEdgeId,
) -> f32 {
    // A bridge carries the edge over the river (its flooded tiles do not block) until it is
    // overtopped or fails; then it closes the edge.
    let bridge = bridge_edge_state(bridges, directory, id);
    if bridge == Some(crate::construction::bridges::BridgeEdgeState::Closed)
        || (bridge.is_none() && flood_blocks_route_edge(flood, directory, id))
        || (debris_blocks_route_edge(debris, directory, id)
            && !(bridge.is_some() && debris_is_under_deck(debris, bridges, directory, id)))
    {
        return f32::INFINITY;
    }
    let base = base_edge_route_cost(cache, id);
    let timed = match forecast.filter(|f| f.ready) {
        Some(book) => book.edge_cost(base, depart_tick, 1),
        None => base,
    };
    // RD-4: a busy road takes longer (BPR), so routes spread onto parallel roads.
    let congestion = flow.map_or(1.0, |f| f.time_mul(id));
    timed * congestion * (1.0 + nav_field_edge_penalty(nav, directory, id))
}

#[must_use]
pub fn path_edges_between_tiles(
    nav: &TransportNavExport,
    directory: &TransportEdgeDirectory,
    from: BuildSiteTile,
    to: BuildSiteTile,
    mode: TransportMode,
) -> Option<Vec<TransportEdgeId>> {
    path_edges_between_tiles_costed(nav, directory, from, to, mode, None, None, None, None, None, None, None, 0)
}

/// Costed production path (CQ-53): Dijkstra with [`route_edge_cost_with_nav`].
#[must_use]
pub fn path_edges_between_tiles_costed(
    _nav: &TransportNavExport,
    directory: &TransportEdgeDirectory,
    from: BuildSiteTile,
    to: BuildSiteTile,
    mode: TransportMode,
    cache: Option<&TransportCostCache>,
    forecast: Option<&LogisticsCostForecastBook>,
    nav_field: Option<&crate::compute::NavFieldFrame>,
    flood: Option<&crate::systems::water::FloodRouteBlockBook>,
    debris: Option<&super::debris_block::DebrisRouteBlockBook>,
    bridges: Option<&crate::construction::bridges::BridgeBook>,
    flow: Option<&super::road_flow::RoadFlowBook>,
    depart_tick: u64,
) -> Option<Vec<TransportEdgeId>> {
    if from == to {
        return Some(Vec::new());
    }
    let ends = route_endpoints(directory, mode);
    PreparedRouteGraph::new(&ends).path_between_tiles(from, to, |id| {
        route_edge_cost_with_nav(
            cache,
            forecast,
            nav_field,
            Some(directory),
            flood,
            debris,
            bridges,
            flow,
            depart_tick,
            id,
        )
    })
}

fn route_endpoints(
    directory: &TransportEdgeDirectory,
    mode: TransportMode,
) -> HashMap<TransportEdgeId, (String, String)> {
    let agent = agent_for_mode(mode);
    // Every edge of the directory the agent may use, both ways along it (the nav export's
    // successor lists are directional and miss sibling edges at a junction).
    directory
        .by_edge
        .iter()
        .filter(|(_, m)| {
            m.allowed_agents.is_empty()
                || m.allowed_agents.iter().any(|a| a == agent)
                || (mode != TransportMode::Rail && m.profile.contains("road"))
        })
        .map(|(id, m)| (*id, (m.head_key.clone(), m.tail_key.clone())))
        .collect()
}

/// Sum of stored traversal costs for one already-chosen edge slice.
/// Empty, missing, or non-finite costs return `None`. Does not search.
#[must_use]
pub fn sum_path_traversal_cost(
    edge_ids: &[TransportEdgeId],
    mut cost_of: impl FnMut(TransportEdgeId) -> Option<f32>,
) -> Option<f32> {
    if edge_ids.is_empty() {
        return None;
    }
    let mut sum = 0.0_f32;
    for &id in edge_ids {
        let cost = cost_of(id)?;
        if !cost.is_finite() {
            return None;
        }
        sum += cost;
    }
    if sum.is_finite() { Some(sum) } else { None }
}

#[must_use]
pub fn path_open_between_entities(
    nav: Res<TransportNavExport>,
    directory: Res<TransportEdgeDirectory>,
    from_portal: &FacilityPortal,
    to_portal: &FacilityPortal,
    from_tile: BuildSiteTile,
    to_tile: BuildSiteTile,
    mode: TransportMode,
) -> bool {
    let _ = (from_portal, to_portal);
    path_edges_between_tiles(&nav, &directory, from_tile, to_tile, mode).is_some()
}

fn nav_and_directory_without_closed_edges(
    graph: Option<&LogisticsGraph>,
    nav: &TransportNavExport,
    directory: &TransportEdgeDirectory,
) -> (TransportNavExport, TransportEdgeDirectory) {
    let mut closed = HashSet::new();
    if let Some(graph) = graph {
        for edge in &graph.edges {
            if edge.disruption >= 1.0 {
                if let Some(id) = edge.transport_edge {
                    closed.insert(id);
                }
            }
        }
    }
    let mut directory_open = TransportEdgeDirectory::default();
    for (id, meta) in &directory.by_edge {
        if !closed.contains(id) {
            directory_open.by_edge.insert(*id, meta.clone());
        }
    }
    if closed.is_empty() {
        return (nav.clone(), directory_open);
    }
    let nav_open = TransportNavExport {
        edges: nav
            .edges
            .iter()
            .filter(|edge| !closed.contains(&edge.id))
            .map(|edge| {
                let mut edge = edge.clone();
                edge.successors.retain(|id| !closed.contains(id));
                edge
            })
            .collect(),
    };
    (nav_open, directory_open)
}

fn mark_dirty_tiles_for_edge(dirty: &mut LogisticsRouteDirtyTiles, head: &str, tail: &str) {
    dirty.keys.insert(head.to_string());
    dirty.keys.insert(tail.to_string());
}

/// NAV-10 — mark tile keys for newly closed corridors and removed directory edges (per tick).
pub fn accumulate_logistics_route_dirty_tiles_system(
    graph: Option<Res<LogisticsGraph>>,
    directory: Res<TransportEdgeDirectory>,
    construction_rev: Option<Res<ConstructionWorldRevision>>,
    mut dirty: ResMut<LogisticsRouteDirtyTiles>,
    mut prior_disrupted: Local<HashSet<TransportEdgeId>>,
    mut prior_endpoints: Local<HashMap<TransportEdgeId, (String, String)>>,
    mut prior_sig: Local<u64>,
    mut prior_construction: Local<u64>,
) {
    let sig = crate::strategic::transport_directory_edge_signature(&directory);
    let cons = construction_rev.map(|r| r.revision).unwrap_or(0);
    if sig != *prior_sig || cons != *prior_construction {
        let live: HashSet<_> = directory.by_edge.keys().copied().collect();
        for (id, (head, tail)) in prior_endpoints.iter() {
            if !live.contains(id) {
                mark_dirty_tiles_for_edge(&mut dirty, head, tail);
            }
        }
        *prior_sig = sig;
        *prior_construction = cons;
    }

    let mut now_disrupted = HashSet::new();
    if let Some(graph) = graph.as_ref() {
        for edge in &graph.edges {
            let Some(tid) = edge.transport_edge else {
                continue;
            };
            if edge.disruption >= 1.0 {
                now_disrupted.insert(tid);
                if !prior_disrupted.contains(&tid) {
                    if let Some(meta) = directory.by_edge.get(&tid) {
                        mark_dirty_tiles_for_edge(&mut dirty, &meta.head_key, &meta.tail_key);
                    }
                }
            }
        }
    }
    *prior_disrupted = now_disrupted;

    prior_endpoints.clear();
    for (&id, meta) in &directory.by_edge {
        prior_endpoints.insert(
            id,
            (meta.head_key.clone(), meta.tail_key.clone()),
        );
    }
}

#[must_use]
pub fn cached_route_intersects_dirty_tiles(
    cached: &CachedRoute,
    path_store: &RoutePathStore,
    directory: &TransportEdgeDirectory,
    dirty: &HashSet<String>,
) -> bool {
    if dirty.is_empty() {
        return false;
    }
    for &eid in path_store.edge_slice(cached.path) {
        let Some(meta) = directory.by_edge.get(&eid) else {
            return true;
        };
        if dirty.contains(&meta.head_key) || dirty.contains(&meta.tail_key) {
            return true;
        }
    }
    false
}

pub fn invalidate_routes_touching_dirty_tiles(
    route_cache: &mut RouteCache,
    path_store: &RoutePathStore,
    directory: &TransportEdgeDirectory,
    dirty: &LogisticsRouteDirtyTiles,
) -> u32 {
    if dirty.keys.is_empty() {
        return 0;
    }
    let before = route_cache.routes.len() as u32;
    route_cache.routes.retain(|_, cached| {
        !cached_route_intersects_dirty_tiles(cached, path_store, directory, &dirty.keys)
    });
    before.saturating_sub(route_cache.routes.len() as u32)
}

/// Hard route blockers (flood + debris): one domain (route passability), published by their owners.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RouteHardBlocks<'w> {
    flood: Option<Res<'w, crate::systems::water::FloodRouteBlockBook>>,
    debris: Option<Res<'w, super::debris_block::DebrisRouteBlockBook>>,
    bridges: Option<Res<'w, crate::construction::bridges::BridgeBook>>,
    /// RD-4 traffic (a soft cost, not a block; carried here with the other route conditions).
    flow: Option<Res<'w, super::road_flow::RoadFlowBook>>,
}

/// Road network inputs a truck leg is routed over (one domain: the built road graph and what
/// currently blocks it). Read-only; owners publish, this only reads.
#[derive(bevy::ecs::system::SystemParam)]
pub struct TruckRoadNetwork<'w> {
    graph: Option<Res<'w, LogisticsGraph>>,
    nav: Option<Res<'w, TransportNavExport>>,
    directory: Option<Res<'w, TransportEdgeDirectory>>,
    cost_cache: Option<Res<'w, TransportCostCache>>,
    nav_field: Option<Res<'w, crate::compute::NavFieldFrame>>,
    blocks: RouteHardBlocks<'w>,
    construction: Option<Res<'w, ConstructionWorldRevision>>,
}

impl TruckRoadNetwork<'_> {
    /// The road under a recorded span: the edge with the same ends and shape. Edge numbers are not
    /// an identity (building any road can renumber the rest), so the recorded one is only tried
    /// first. Closure rules include bridge exceptions, flood, debris and graph disruption.
    pub fn edge_span_state(&self, span: &RoadSpan) -> RoadSpanState {
        let RoadSpan::Edge { id, from, to, control_points, .. } = span else { return RoadSpanState::Gone; };
        let Some(directory) = self.directory.as_deref() else { return RoadSpanState::Gone; };
        let key = |p: &[f32; 2]| format!("t{}_{}", p[0].floor() as i32, p[1].floor() as i32);
        let (from, to) = (key(from), key(to));
        let same = |meta: &crate::systems::transport::TransportEdgeMeta| {
            ((meta.head_key == from && meta.tail_key == to) || (meta.head_key == to && meta.tail_key == from))
                && &meta.control_points == control_points && edge_carries_trucks(meta)
        };
        let recorded = directory.by_edge.get(id).filter(|m| same(m)).map(|m| (*id, m));
        let mut state = RoadSpanState::Gone;
        let others = || directory.by_edge.iter().filter(|(i, m)| *i != id && same(m)).map(|(i, m)| (*i, m));
        for (id, meta) in recorded.into_iter().chain(others()) {
            match self.open_edge_cap(id, &meta.profile) {
                Some(cap) => return RoadSpanState::Open(cap),
                None => state = RoadSpanState::Blocked,
            }
        }
        state
    }

    /// The bank a truck on a broken bridge at `p` (tile units) can still back off to.
    #[must_use]
    pub fn bridge_way_off(&self, p: Vec2) -> Option<Vec2> {
        self.blocks.bridges.as_deref()?.way_off(p, &|bank| self.tile_hard_blocked(bank.floor().as_ivec2()))
    }

    /// Speed on an open edge; `None` while it is closed.
    fn open_edge_cap(&self, id: TransportEdgeId, profile: &str) -> Option<f32> {
        if self.graph.as_deref().is_some_and(|g| g.edges.iter().any(|e| e.transport_edge == Some(id) && e.disruption >= 1.0)) {
            return None;
        }
        if !route_edge_cost_with_nav(self.cost_cache.as_deref(), None, self.nav_field.as_deref(), self.directory.as_deref(),
            self.blocks.flood.as_deref(), self.blocks.debris.as_deref(), self.blocks.bridges.as_deref(),
            self.blocks.flow.as_deref(), 0, id).is_finite() { return None; }
        let cap = crate::infrastructure::road_tier::road_speed_mps(profile)
            / self.blocks.flow.as_deref().map_or(1.0, |f| f.drive_mul(id));
        (cap.is_finite() && cap > 0.0).then_some(cap)
    }

    /// Closed by flood water.
    pub fn tile_flooded(&self, tile: IVec2) -> bool {
        self.blocks.flood.as_deref().is_some_and(|b| b.blocks_key(&format!("t{}_{}", tile.x, tile.y)))
    }

    /// Additional hard blockers for off-road/access spans (the off-road field handles walls).
    pub fn tile_hard_blocked(&self, tile: IVec2) -> bool {
        let key = format!("t{}_{}", tile.x, tile.y);
        self.tile_flooded(tile) || self.blocks.debris.as_deref().is_some_and(|b| b.blocks_key(&key))
    }

    /// Directory write generation detects equal-count topology replacements; closed IDs avoid
    /// mistaking an equal-count swap of hard closures for an unchanged graph.
    pub fn suffix_topology_key(&self) -> (u64, u32, u64) {
        let generation = self.directory.as_ref().map_or(0, |d| d.last_changed().get());
        let mut closed = 0u64;
        if let Some(graph) = self.graph.as_deref() {
            for edge in graph.edges.iter().filter(|e| e.disruption >= 1.0) {
                if let Some(id) = edge.transport_edge { closed ^= id.0.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left((id.0 % 63) as u32); }
            }
        }
        (self.stamp(), generation, closed)
    }
    /// Changes whenever a road is built / removed or a flood or rubble block appears or clears;
    /// legs planned under an older stamp are re-planned. Traffic is not in it (see
    /// [`Self::soft_stamp`]): congestion buckets move almost every frame with trucks on the road,
    /// and folding them in re-planned every leg every frame.
    #[must_use]
    pub fn stamp(&self) -> u64 {
        let [flood, debris, bridges, edges, closed, construction] = self.stamp_parts();
        let debris = debris ^ bridges.rotate_left(29);
        flood
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(debris.wrapping_mul(0xBF58_476D_1CE4_E5B9))
            .wrapping_add(edges.rotate_left(17))
            .wrapping_add(closed.rotate_left(31))
            .wrapping_add(construction.rotate_left(47))
    }

    /// [`Self::stamp`] of the roads alone, without flood and rubble blocks: the truck planner checks
    /// those per route ([`Self::flood_flips_since`], [`Self::debris_flips_since`]) instead of
    /// re-planning every leg when a tile floods or caves in anywhere on the map.
    #[must_use]
    pub fn stamp_without_blocks(&self) -> u64 {
        let [_, _, bridges, edges, closed, construction] = self.stamp_parts();
        bridges
            .rotate_left(29)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
            .wrapping_add(edges.rotate_left(17))
            .wrapping_add(closed.rotate_left(31))
            .wrapping_add(construction.rotate_left(47))
    }

    #[must_use]
    pub fn flood_revision(&self) -> u64 {
        self.blocks.flood.as_deref().map_or(0, |b| b.revision)
    }

    /// See [`crate::systems::water::FloodRouteBlockBook::flips_since`]; `Some(empty)` without a book.
    #[must_use]
    pub fn flood_flips_since(&self, since: u64) -> Option<(Vec<IVec2>, bool)> {
        self.blocks.flood.as_deref().map_or(Some((Vec::new(), false)), |b| b.flips_since(since))
    }

    #[must_use]
    pub fn debris_revision(&self) -> u64 {
        self.blocks.debris.as_deref().map_or(0, |b| b.revision)
    }

    /// Rubble and craters, like [`Self::flood_flips_since`].
    #[must_use]
    pub fn debris_flips_since(&self, since: u64) -> Option<(Vec<IVec2>, bool)> {
        self.blocks.debris.as_deref().map_or(Some((Vec::new(), false)), |b| b.flips_since(since))
    }

    /// The inputs of [`Self::stamp`], in [`STAMP_PART_NAMES`] order (dump: which one churns).
    #[must_use]
    pub fn stamp_parts(&self) -> [u64; 6] {
        [
            self.blocks.flood.as_deref().map_or(0, |b| b.revision),
            self.blocks.debris.as_deref().map_or(0, |b| b.revision),
            self.blocks.bridges.as_deref().map_or(0, |b| b.revision),
            self.directory.as_deref().map_or(0, |d| d.by_edge.len() as u64),
            self.graph.as_deref().map_or(0, |g| g.edges.iter().filter(|e| e.disruption >= 1.0).count() as u64),
            self.construction.as_deref().map_or(0, |c| c.revision),
        ]
    }

    /// Soft route conditions (RD-4 traffic): they change a route's time, never whether it exists.
    /// Planners re-time legs on it at a slow cadence.
    #[must_use]
    pub fn soft_stamp(&self) -> u64 {
        self.blocks.flow.as_deref().map_or(0, |f| f.revision)
    }

    /// Rail route between two yards (tile units, see [`rail_yard_route`]).
    #[must_use]
    pub fn rail_route(&self, depart_tick: u64, from: Vec2, to: Vec2) -> Option<TruckRoute> {
        let (nav, directory) = (self.nav.as_deref()?, self.directory.as_deref()?);
        let rail = &crate::infrastructure::road_tier_table().rail;
        rail_yard_route(
            &RoadRouteWorld {
                nav,
                directory,
                graph: self.graph.as_deref(),
                cache: self.cost_cache.as_deref(),
                forecast: None,
                nav_field: self.nav_field.as_deref(),
                flood: self.blocks.flood.as_deref(),
                debris: self.blocks.debris.as_deref(),
                bridges: self.blocks.bridges.as_deref(),
                flow: None,
                depart_tick,
                offroad_field: None,
            },
            from,
            to,
            rail.yard_reach_tiles,
            rail.speed_mps(),
            rail.siding_mps(),
        )
    }

    /// [`TruckRoute::effort_s`] of [`Self::route`] with no traffic (RD-4 flow left out).
    /// Road vs cross-country is decided on this — drivers sit in a queue on the road rather than
    /// cut through the trees round it; traffic only chooses between road routes.
    #[must_use]
    pub fn free_flow_effort_s(
        &self,
        forecast: Option<&LogisticsCostForecastBook>,
        depart_tick: u64,
        from: Vec2,
        to: Vec2,
        ref_speed_mps: f32,
        offroad_field: Option<&crate::systems::navigation::offroad_speed::OffroadSpeedField>,
    ) -> Option<f32> {
        let (nav, directory) = (self.nav.as_deref()?, self.directory.as_deref()?);
        truck_road_route(
            &RoadRouteWorld {
                nav,
                directory,
                graph: self.graph.as_deref(),
                cache: self.cost_cache.as_deref(),
                forecast,
                nav_field: self.nav_field.as_deref(),
                flood: self.blocks.flood.as_deref(),
                debris: self.blocks.debris.as_deref(),
                bridges: self.blocks.bridges.as_deref(),
                flow: None,
                depart_tick,
                offroad_field,
            },
            from,
            to,
            ref_speed_mps,
        )
        .map(|r| r.effort_s(ref_speed_mps))
    }

    /// Fastest built-road route for a truck leg (tile units, see [`truck_road_route`]).
    #[must_use]
    pub fn route(
        &self,
        forecast: Option<&LogisticsCostForecastBook>,
        depart_tick: u64,
        from: Vec2,
        to: Vec2,
        ref_speed_mps: f32,
        offroad_field: Option<&crate::systems::navigation::offroad_speed::OffroadSpeedField>,
    ) -> Option<TruckRoute> {
        let (nav, directory) = (self.nav.as_deref()?, self.directory.as_deref()?);
        truck_road_route(
            &RoadRouteWorld {
                nav,
                directory,
                graph: self.graph.as_deref(),
                cache: self.cost_cache.as_deref(),
                forecast,
                nav_field: self.nav_field.as_deref(),
                flood: self.blocks.flood.as_deref(),
                debris: self.blocks.debris.as_deref(),
                bridges: self.blocks.bridges.as_deref(),
                flow: self.blocks.flow.as_deref(),
                depart_tick,
                offroad_field,
            },
            from,
            to,
            ref_speed_mps,
        )
    }
}

/// Everything [`truck_road_route`] reads.
pub struct RoadRouteWorld<'a> {
    pub nav: &'a TransportNavExport,
    pub directory: &'a TransportEdgeDirectory,
    pub graph: Option<&'a LogisticsGraph>,
    pub cache: Option<&'a TransportCostCache>,
    pub forecast: Option<&'a LogisticsCostForecastBook>,
    pub nav_field: Option<&'a crate::compute::NavFieldFrame>,
    pub flood: Option<&'a crate::systems::water::FloodRouteBlockBook>,
    pub debris: Option<&'a super::debris_block::DebrisRouteBlockBook>,
    pub bridges: Option<&'a crate::construction::bridges::BridgeBook>,
    pub flow: Option<&'a super::road_flow::RoadFlowBook>,
    pub depart_tick: u64,
    /// RD-2: off-road speed per tile (ramp time and walls between a leg end and a road node).
    pub offroad_field: Option<&'a crate::systems::navigation::offroad_speed::OffroadSpeedField>,
}

/// Road nodes within this many tiles of a leg end are tried as on/off ramps (nodes sit every
/// ≤ 8 tiles along every road, so a road running near the leg is reachable along its length).
const ROAD_JOIN_TILES: f32 = 48.0;
/// A second off the road weighs this many on it when a way is chosen, on top of the crawl itself.
/// A freight truck takes the road even where it is ten times as long and the worst mud track there
/// is; it leaves the road only where there is no road, by the shortest way.
pub const OFFROAD_RELUCTANCE: f32 = 15.0;
/// A route with no more than this off the road (tiles; a node spacing at each end) needs no other
/// way across.
const ROAD_GAP_WORTH_TILES: f32 = 16.0;
/// Narrowest gaps tried between two road networks that do not join.
const ROAD_GAP_CANDIDATES: usize = 4;
/// Candidate road nodes tried at each end of a leg (nearest first).
const ROAD_JOIN_CANDIDATES: usize = 5;
/// A leg end this close to the middle line of a road stands on it (tiles).
pub(crate) const ON_ROAD_TILES: f32 = 0.5;
/// Off-road ramp length over the straight line (terrain is not a ruler).
pub const OFFROAD_WINDING: f32 = 1.2;

fn edge_carries_trucks(meta: &crate::systems::transport::TransportEdgeMeta) -> bool {
    meta.allowed_agents.is_empty()
        || meta.allowed_agents.iter().any(|a| a == "road_vehicle")
        || meta.profile.contains("road")
}

fn tile_centre(t: bevy::math::IVec2) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.y as f32 + 0.5)
}

/// What became of a road a truck was routed over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RoadSpanState {
    /// Drivable at this speed (m/s).
    Open(f32),
    /// Still there but closed (flood, rubble, broken bridge).
    Blocked,
    /// No road with these ends and shape any more: removed, or cut in two by a new junction.
    Gone,
}

/// Provenance of an accepted stretch. Directed endpoints identify the full occupied span even
/// when a recovered route starts part-way along it. The span is in tile units.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum RoadSpan {
    Edge { id: TransportEdgeId, from: [f32; 2], to: [f32; 2], profile: String, control_points: Vec<[f32; 3]> },
    Offroad { from: [f32; 2], to: [f32; 2] },
    Access { site: u32, from: [f32; 2], to: [f32; 2], entering: bool },
}

/// A driven route in tile units: `points`, and per stretch (`points.len() - 1`) the speed cap in
/// m/s (road tier, or the off-road speed). Time for any truck = Σ length / min(truck, cap).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TruckRoute {
    pub points: Vec<Vec2>,
    pub caps_mps: Vec<f32>,
    /// Empty means no proof (legacy, rail, synthetic routes); never a suffix authority.
    pub provenance: Vec<RoadSpan>,
}

impl TruckRoute {
    /// Straight stretches all at one cap.
    #[must_use]
    pub fn uniform(points: Vec<Vec2>, cap_mps: f32) -> Self {
        let n = points.len().saturating_sub(1);
        Self { points, caps_mps: vec![cap_mps; n], provenance: Vec::new() }
    }

    /// Seconds for a truck of `speed_mps` (tiles are [`TILE_METRES_GAMEPLAY`] metres; off-road
    /// stretches count [`OFFROAD_WINDING`] when `winding` is set on them by the caller).
    #[must_use]
    pub fn time_s(&self, speed_mps: f32) -> f32 {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        self.points
            .windows(2)
            .zip(&self.caps_mps)
            .map(|(w, cap)| {
                // Cap floors at 1e-6 (avoid div0). Do **not** raise tiny crawl caps to 0.1 —
                // that turned unreachable "hold" stubs into ~8 s trips that then snapped.
                let v = speed_mps.min((*cap).max(1e-6)).max(1e-6);
                w[0].distance(w[1]) * tm / v
            })
            .sum()
    }

    /// [`Self::time_s`] with off-road stretches weighed [`OFFROAD_RELUCTANCE`] times: what ways are
    /// compared by (never a trip time).
    #[must_use]
    pub fn effort_s(&self, speed_mps: f32) -> f32 {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        self.points
            .windows(2)
            .zip(&self.caps_mps)
            .enumerate()
            .map(|(i, (w, cap))| {
                let v = speed_mps.min((*cap).max(1e-6)).max(1e-6);
                let weight = if matches!(self.provenance.get(i), Some(RoadSpan::Offroad { .. })) { OFFROAD_RELUCTANCE } else { 1.0 };
                w[0].distance(w[1]) * tm / v * weight
            })
            .sum()
    }

    /// Length driven off the road (tiles).
    fn offroad_tiles(&self) -> f32 {
        self.points
            .windows(2)
            .zip(&self.provenance)
            .filter(|(_, p)| matches!(p, RoadSpan::Offroad { .. }))
            .map(|(w, _)| w[0].distance(w[1]))
            .sum()
    }

    /// Metres on built roads vs off-road (cap at or below the off-road speed counts off-road).
    #[must_use]
    pub fn road_offroad_m(&self, offroad_mps: f32) -> (f32, f32) {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let mut road = 0.0;
        let mut off = 0.0;
        for (w, cap) in self.points.windows(2).zip(&self.caps_mps) {
            let m = w[0].distance(w[1]) * tm;
            if *cap > offroad_mps + 1e-3 {
                road += m;
            } else {
                off += m;
            }
        }
        (road, off)
    }
}

/// Node centres + per-edge speed caps a transport-edge path walks from tile `start` to `goal`;
/// `None` when the edges do not chain between them.
fn chain_edge_nodes(
    directory: &TransportEdgeDirectory,
    start: bevy::math::IVec2,
    goal: bevy::math::IVec2,
    edges: &[TransportEdgeId],
    flow: Option<&super::road_flow::RoadFlowBook>,
) -> Option<(Vec<Vec2>, Vec<f32>)> {
    chain_edge_nodes_with(directory, start, goal, edges, &|id, meta| {
        let free = crate::infrastructure::road_tier::road_speed_mps(&meta.profile);
        free / flow.map_or(1.0, |f| f.drive_mul(id))
    })
}

/// [`chain_edge_nodes`] with the speed cap of each edge from `cap_of`.
fn chain_edge_nodes_with(
    directory: &TransportEdgeDirectory,
    start: bevy::math::IVec2,
    goal: bevy::math::IVec2,
    edges: &[TransportEdgeId],
    cap_of: &dyn Fn(TransportEdgeId, &crate::systems::transport::TransportEdgeMeta) -> f32,
) -> Option<(Vec<Vec2>, Vec<f32>)> {
    let mut cur = start;
    let mut out = vec![tile_centre(cur)];
    let mut caps = Vec::with_capacity(edges.len());
    for id in edges {
        let meta = directory.by_edge.get(id)?;
        let (head, tail) = (parse_tile_xy(&meta.head_key)?, parse_tile_xy(&meta.tail_key)?);
        cur = if head == cur {
            tail
        } else if tail == cur {
            head
        } else {
            return None;
        };
        out.push(tile_centre(cur));
        caps.push(cap_of(*id, meta));
    }
    (cur == goal).then_some((out, caps))
}

fn edge_carries_trains(meta: &crate::systems::transport::TransportEdgeMeta) -> bool {
    meta.allowed_agents.iter().any(|a| a == "rail_train" || a == "train")
}

/// Rail route between two yards (RD-7), tile units: a siding from the yard to a rail node within
/// `reach_tiles`, the transport graph's rail route (flooded, buried, cut or failed-bridge edges are
/// walls, as for roads), a siding to the other yard. Line stretches at `rail_mps`, sidings at
/// `siding_mps`. `None` when no rail line joins both yards.
#[must_use]
pub fn rail_yard_route(
    world: &RoadRouteWorld,
    from: Vec2,
    to: Vec2,
    reach_tiles: f32,
    rail_mps: f32,
    siding_mps: f32,
) -> Option<TruckRoute> {
    let (_nav, directory) = nav_and_directory_without_closed_edges(world.graph, world.nav, world.directory);
    let mut nodes: Vec<bevy::math::IVec2> = directory
        .by_edge
        .values()
        .filter(|m| edge_carries_trains(m))
        .flat_map(|m| [parse_tile_xy(&m.head_key), parse_tile_xy(&m.tail_key)])
        .flatten()
        .collect();
    nodes.sort_by_key(|n| (n.x, n.y));
    nodes.dedup();
    let nearest = |p: Vec2| -> Vec<bevy::math::IVec2> {
        let mut near: Vec<(f32, bevy::math::IVec2)> =
            nodes.iter().map(|n| (tile_centre(*n).distance(p), *n)).filter(|(d, _)| *d <= reach_tiles).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.x.cmp(&b.1.x)).then(a.1.y.cmp(&b.1.y)));
        near.into_iter().take(3).map(|(_, n)| n).collect()
    };
    let as_tile = |n: bevy::math::IVec2| BuildSiteTile { x: n.x.max(0) as u32, z: n.y.max(0) as u32 };
    let ends = route_endpoints(&directory, TransportMode::Rail);
    let prepared = PreparedRouteGraph::new(&ends);
    let to_nodes = nearest(to);
    let mut best: Option<(f32, TruckRoute)> = None;
    for a in nearest(from) {
        for &b in &to_nodes {
            if a == b {
                continue;
            }
            let Some(edges) = prepared.path_between_tiles(as_tile(a), as_tile(b), |id| {
                route_edge_cost_with_nav(
                    world.cache,
                    world.forecast,
                    world.nav_field,
                    Some(&directory),
                    world.flood,
                    world.debris,
                    world.bridges,
                    None,
                    world.depart_tick,
                    id,
                )
            }) else {
                continue;
            };
            let Some((line, caps)) = chain_edge_nodes_with(&directory, a, b, &edges, &|_, _| rail_mps) else {
                continue;
            };
            let mut points = vec![from];
            points.extend(line);
            points.push(to);
            let mut caps_mps = vec![siding_mps];
            caps_mps.extend(caps);
            caps_mps.push(siding_mps);
            let route = TruckRoute { points, caps_mps, provenance: Vec::new() };
            let t = route.time_s(rail_mps);
            if best.as_ref().is_none_or(|(bt, _)| t < *bt) {
                best = Some((t, route));
            }
        }
    }
    best.map(|(_, r)| r)
}

/// Prefer local access at both ends, then the fastest way over the built roads (tile units) for a truck of
/// `ref_speed_mps`: off-road ramp to a road node near `from`, the transport graph's route (flooded
/// and rubble edges are walls), off-road ramp from a node near `to`. Ramps are straight × winding
/// at the off-road speed × the RD-2 field's mean multiplier along them (a ramp through a wall —
/// river, cliff — is not taken). When the roads near the two ends do not join (a job site beside a
/// new road that is not connected yet), the way follows the road network of one end as far as it
/// gets towards the other and leaves it there. `None` when no road helps.
/// The caller compares this with the all off-road route by [`TruckRoute::effort_s`].
#[must_use]
pub fn truck_road_route(world: &RoadRouteWorld, from: Vec2, to: Vec2, ref_speed_mps: f32) -> Option<TruckRoute> {
    let offroad = crate::infrastructure::road_tier_table().offroad_speed_mps();
    let (_nav, directory) = nav_and_directory_without_closed_edges(world.graph, world.nav, world.directory);
    let mut nodes: Vec<bevy::math::IVec2> = directory
        .by_edge
        .values()
        .filter(|m| edge_carries_trucks(m))
        .flat_map(|m| [parse_tile_xy(&m.head_key), parse_tile_xy(&m.tail_key)])
        .flatten()
        .collect();
    nodes.sort_by_key(|n| (n.x, n.y));
    nodes.dedup();
    let nearest_of = |p: Vec2, nodes: &[IVec2], reach: f32| -> Vec<bevy::math::IVec2> {
        let mut near: Vec<(f32, bevy::math::IVec2)> = nodes
            .iter()
            .map(|n| (tile_centre(*n).distance(p), *n))
            .filter(|(d, _)| *d <= reach)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().take(ROAD_JOIN_CANDIDATES).map(|(_, n)| n).collect()
    };
    let as_tile = |n: bevy::math::IVec2| BuildSiteTile { x: n.x.max(0) as u32, z: n.y.max(0) as u32 };
    let ends = route_endpoints(&directory, TransportMode::Truck);
    let prepared = PreparedRouteGraph::new(&ends);
    // No road close by: head for the nearest one there is.
    let join = |p: Vec2| {
        let near = nearest_of(p, &nodes, ROAD_JOIN_TILES);
        if near.is_empty() { nearest_of(p, &nodes, f32::INFINITY) } else { near }
    };
    let (to_nodes, from_nodes) = (join(to), join(from));
    let edge_cost = |id: TransportEdgeId| {
        route_edge_cost_with_nav(
            world.cache,
            world.forecast,
            world.nav_field,
            Some(&directory),
            world.flood,
            world.debris,
            world.bridges,
            world.flow,
            world.depart_tick,
            id,
        )
    };
    // A leg end that stands on a road between two nodes drives along it like any other stretch.
    let standing = |p: Vec2| -> Vec<StandsOnRoad> {
        let open = |id| edge_cost(id).is_finite();
        roads_under(&directory, p).into_iter().filter(|r| open(r.id)).collect()
    };
    let (from_on, to_on) = (standing(from), standing(to));
    let along = |on: &[StandsOnRoad], node: Vec2| on.iter().find(|r| r.ends.contains(&node)).map(|r| {
        let free = crate::infrastructure::road_tier::road_speed_mps(&directory.by_edge[&r.id].profile);
        (r.id, free / world.flow.map_or(1.0, |f| f.drive_mul(r.id)), if r.ends[0] == node { r.ends[1] } else { r.ends[0] })
    });
    if let Some((id, cap, ends)) = from_on.iter().find(|r| to_on.iter().any(|t| t.id == r.id)).and_then(|r| {
        let ahead = usize::from((to - from).dot(r.ends[1] - r.ends[0]) > 0.0);
        along(&from_on, r.ends[ahead]).map(|(_, cap, behind)| (r.id, cap, [behind, r.ends[ahead]]))
    }) {
        return Some(TruckRoute { points: vec![from, to], caps_mps: vec![cap], provenance: vec![road_span(&directory, id, &ends)] });
    }
    // A node within half the road sampling interval is a local entrance. Prefer it
    // over cutting across the inside of a bend to a distant ramp. Rank only complete,
    // passable routes so an isolated entrance never strands a truck.
    let local = |p: Vec2, candidates: &[IVec2]| {
        candidates.first().copied().filter(|n| tile_centre(*n).distance(p) <= 4.0)
    };
    // On a road either way is open: the quicker one is taken.
    let entry = local(from, &from_nodes).filter(|_| from_on.is_empty());
    let exit = local(to, &to_nodes).filter(|_| to_on.is_empty());
    let mut best: Option<(u8, f32, TruckRoute)> = None;
    let mut consider = |from_nodes: &[IVec2], to_nodes: &[IVec2]| {
    for &a in from_nodes {
        for &b in to_nodes {
            // One node serves both ends only when a road leads to it already.
            if a == b && along(&from_on, tile_centre(a)).is_none() && along(&to_on, tile_centre(a)).is_none() {
                continue;
            }
            let skipped = u8::from(entry.is_some_and(|n| n != a))
                + u8::from(exit.is_some_and(|n| n != b));
            if best.as_ref().is_some_and(|(count, ..)| skipped > *count) {
                continue;
            }
            let between = if a == b { Some(Vec::new()) } else { prepared.path_between_tiles(as_tile(a), as_tile(b), edge_cost) };
            let Some(edges) = between else {
                continue;
            };
            let Some((road, road_caps)) = chain_edge_nodes(&directory, a, b, &edges, world.flow) else {
                continue;
            };
            // Ramps: winding off-road over the speed field, a slower cap on the straight stretch.
            let (Some(&on), Some(&off)) = (road.first(), road.last()) else {
                continue;
            };
            let ramp = |a: Vec2, b: Vec2| world.offroad_field.map_or(1.0, |f| f.line_mul(a, b)) * offroad / OFFROAD_WINDING;
            let (road_in, road_out) = (along(&from_on, on), along(&to_on, off));
            let cap_in = road_in.map_or_else(|| ramp(from, on), |r| r.1);
            let cap_out = road_out.map_or_else(|| ramp(off, to), |r| r.1);
            // Turning round on a bridge: the truck stands on the road already, and the river under
            // the deck is no ramp to judge.
            let on_deck = from == on && cap_in <= 0.0;
            if (cap_in <= 0.0 && !on_deck) || cap_out <= 0.0 {
                continue;
            }
            let mut points = Vec::with_capacity(road.len() + 2);
            let mut caps = Vec::with_capacity(road.len() + 1);
            let mut provenance = Vec::with_capacity(road.len() + 1);
            if !on_deck {
                points.push(from);
                caps.push(cap_in);
                provenance.push(match road_in {
                    Some((id, _, behind)) => road_span(&directory, id, &[behind, on]),
                    None => RoadSpan::Offroad { from: from.to_array(), to: on.to_array() },
                });
            }
            provenance.extend(edges.iter().zip(road.windows(2)).map(|(id, span)| road_span(&directory, *id, span)));
            points.extend(road);
            caps.extend(road_caps);
            points.push(to);
            caps.push(cap_out);
            provenance.push(match road_out {
                Some((id, _, beyond)) => road_span(&directory, id, &[off, beyond]),
                None => RoadSpan::Offroad { from: off.to_array(), to: to.to_array() },
            });
            let route = TruckRoute { points, caps_mps: caps, provenance };
            let t = route.effort_s(ref_speed_mps);
            if best.as_ref().is_none_or(|(count, bt, _)| skipped < *count || (skipped == *count && t < *bt)) {
                best = Some((skipped, t, route));
            }
        }
    }
    best.is_some()
    };
    if !consider(&from_nodes, &to_nodes) {
        // The roads at the two ends do not join: follow each end's network towards the other.
        let onward = nearest_of(to, &prepared.joined_to(&from_nodes, edge_cost), f32::INFINITY);
        consider(&from_nodes, &onward);
        let back = nearest_of(from, &prepared.joined_to(&to_nodes, edge_cost), f32::INFINITY);
        consider(&back, &to_nodes);
    }
    // Each end's own road, where the two do not join: drive both and cross from one to the other
    // where they come closest.
    let long_way_off = best.as_ref().is_none_or(|(.., r)| r.offroad_tiles() > ROAD_GAP_WORTH_TILES);
    let near = if long_way_off { prepared.joined_to(&from_nodes[..from_nodes.len().min(1)], edge_cost) } else { Vec::new() };
    if !near.is_empty() && !to_nodes.first().is_some_and(|n| near.contains(n)) {
        let far = prepared.joined_to(&to_nodes[..to_nodes.len().min(1)], edge_cost);
        let open = |a: Vec2, b: Vec2| world.offroad_field.map_or(1.0, |f| f.line_mul(a, b));
        let by_road = |starts: &[IVec2], end: IVec2, back: bool| {
            starts.iter().find_map(|&s| {
                let (a, b) = if back { (end, s) } else { (s, end) };
                let edges = prepared.path_between_tiles(as_tile(a), as_tile(b), edge_cost)?;
                let (points, caps_mps) = chain_edge_nodes(&directory, a, b, &edges, world.flow)?;
                let provenance = edges.iter().zip(points.windows(2)).map(|(id, w)| road_span(&directory, *id, w)).collect();
                Some(TruckRoute { points, caps_mps, provenance })
            })
        };
        for (a, b) in narrowest_gaps(&near, &far, |a, b| open(tile_centre(a), tile_centre(b)) > 0.0) {
            let (Some(mut route), Some(tail)) = (by_road(&from_nodes, a, false), by_road(&to_nodes, b, true)) else { continue };
            let mut ends = vec![(from, route.points[0]), (tile_centre(a), tile_centre(b))];
            ends.push((*tail.points.last().expect("has its end"), to));
            let caps: Vec<f32> = ends.iter().map(|(p, q)| open(*p, *q) * offroad / OFFROAD_WINDING).collect();
            if caps.iter().any(|c| *c <= 0.0) {
                continue;
            }
            let off = |k: usize| RoadSpan::Offroad { from: ends[k].0.to_array(), to: ends[k].1.to_array() };
            route.points.insert(0, from);
            route.caps_mps.insert(0, caps[0]);
            route.provenance.insert(0, off(0));
            route.caps_mps.push(caps[1]);
            route.provenance.push(off(1));
            route.points.extend(tail.points);
            route.caps_mps.extend(tail.caps_mps);
            route.provenance.extend(tail.provenance);
            route.points.push(to);
            route.caps_mps.push(caps[2]);
            route.provenance.push(off(2));
            let t = route.effort_s(ref_speed_mps);
            if best.as_ref().is_none_or(|(_, bt, _)| t < *bt) {
                best = Some((0, t, route));
            }
        }
    }
    best.map(|(_, _, r)| r)
}

/// A road a point lies on, strictly between its two end nodes.
struct StandsOnRoad {
    id: TransportEdgeId,
    ends: [Vec2; 2],
}

/// Roads whose middle line passes within half a lane tile of `p`, closest first.
fn roads_under(directory: &TransportEdgeDirectory, p: Vec2) -> Vec<StandsOnRoad> {
    let mut found: Vec<(f32, StandsOnRoad)> = directory
        .by_edge
        .iter()
        .filter(|(_, m)| edge_carries_trucks(m))
        .filter_map(|(id, m)| {
            let ends = [tile_centre(parse_tile_xy(&m.head_key)?), tile_centre(parse_tile_xy(&m.tail_key)?)];
            let along = ends[1] - ends[0];
            let t = (p - ends[0]).dot(along) / along.length_squared().max(1e-6);
            let gap = p.distance(ends[0].lerp(ends[1], t.clamp(0.0, 1.0)));
            let between = ends.iter().all(|e| e.distance(p) > 0.05);
            (between && (0.0..=1.0).contains(&t) && gap <= ON_ROAD_TILES).then_some((gap, StandsOnRoad { id: *id, ends }))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.0.cmp(&b.1.id.0)));
    found.into_iter().map(|(_, r)| r).collect()
}

/// Provenance of road `id` driven over the points `w`.
fn road_span(directory: &TransportEdgeDirectory, id: TransportEdgeId, w: &[Vec2]) -> RoadSpan {
    let meta = &directory.by_edge[&id];
    RoadSpan::Edge {
        id, from: w[0].to_array(), to: w[1].to_array(),
        profile: meta.profile.clone(), control_points: meta.control_points.clone(),
    }
}

/// Closest pairs of nodes, one on each of two road networks, that a truck can drive between.
fn narrowest_gaps(near: &[IVec2], far: &[IVec2], passable: impl Fn(IVec2, IVec2) -> bool) -> Vec<(IVec2, IVec2)> {
    // Closest partner of each node first, so four pairs are four places, not one node four times.
    let mut pairs: Vec<(i32, IVec2, IVec2)> = near
        .iter()
        .filter_map(|a| far.iter().filter(|b| *b != a).map(|b| (a.distance_squared(*b), *a, *b)).min_by_key(|p| (p.0, p.2.x, p.2.y)))
        .collect();
    pairs.sort_by_key(|p| (p.0, p.1.x, p.1.y));
    pairs.into_iter().map(|p| (p.1, p.2)).filter(|(a, b)| passable(*a, *b)).take(ROAD_GAP_CANDIDATES).collect()
}


/// Graph / nav / directory reads for route refresh.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RouteRefreshNavReads<'w> {
    graph: Option<Res<'w, LogisticsGraph>>,
    nav: Res<'w, TransportNavExport>,
    directory: Res<'w, TransportEdgeDirectory>,
    cost_cache: Option<Res<'w, TransportCostCache>>,
    construction_rev: Option<Res<'w, ConstructionWorldRevision>>,
    forecast: Option<Res<'w, LogisticsCostForecastBook>>,
    nav_field: Option<Res<'w, crate::compute::NavFieldFrame>>,
    clock: Option<Res<'w, crate::systems::sim_control::SimStepClock>>,
}

/// Route cache / path / flow / diagnostics writers for refresh.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RouteRefreshWriters<'w> {
    dirty_tiles: ResMut<'w, LogisticsRouteDirtyTiles>,
    route_cache: ResMut<'w, RouteCache>,
    path_store: ResMut<'w, RoutePathStore>,
    flow: ResMut<'w, crate::economy::resource_flow::ResourceFlowRegistry>,
    diagnostics: ResMut<'w, super::types::LogisticsDiagnostics>,
    runtime: Option<ResMut<'w, super::types::LogisticsThroughputStats>>,
}

pub fn refresh_resource_flow_routes_system(
    nav_reads: RouteRefreshNavReads,
    blocks: RouteHardBlocks,
    writers: RouteRefreshWriters,
    portals: Query<(Entity, &FacilityPortal, &PlannedSite)>,
) {
    let RouteRefreshNavReads {
        graph,
        nav,
        directory,
        cost_cache,
        construction_rev,
        forecast,
        nav_field,
        clock,
    } = nav_reads;
    let RouteRefreshWriters {
        mut dirty_tiles,
        mut route_cache,
        mut path_store,
        mut flow,
        mut diagnostics,
        mut runtime,
    } = writers;

    let graph_rev = graph.as_ref().map(|g| g.revision).unwrap_or(0);
    let topo = topology_revision_u32(graph_rev, construction_rev.map(|r| r.revision).unwrap_or(0));
    let topo_changed = route_cache.topology_revision != topo;
    if topo_changed {
        route_cache.topology_revision = topo;
    }
    let path_read = path_store.as_ref();
    let purged = invalidate_routes_touching_dirty_tiles(
        &mut route_cache,
        path_read,
        &directory,
        &dirty_tiles,
    );
    let mut forecast_purged = 0_u32;
    if let Some(book) = forecast.as_ref() {
        if book.ready && book.revision != route_cache.forecast_consumed_revision {
            forecast_purged = route_cache.routes.len() as u32;
            route_cache.routes.clear();
            route_cache.forecast_consumed_revision = book.revision;
        }
    }
    if purged > 0 || topo_changed || forecast_purged > 0 {
        if let Some(rt) = runtime.as_mut() {
            rt.saw_route_invalidation = true;
        }
    }
    for cached in route_cache.routes.values_mut() {
        if cached.handle.topology_revision != topo {
            cached.handle.topology_revision = topo;
        }
    }
    dirty_tiles.keys.clear();

    let portal_map: HashMap<Entity, (FacilityPortal, BuildSiteTile)> = portals
        .iter()
        .map(|(e, p, site)| (e, (p.clone(), site.origin)))
        .collect();

    diagnostics.routes_open = 0;
    diagnostics.routes_blocked = 0;

    let (nav_open, directory_open) =
        nav_and_directory_without_closed_edges(graph.as_deref(), &nav, &directory);

    for edge in &mut flow.edges {
        let (Some((_from_p, from_tile)), Some((_to_p, to_tile))) =
            (portal_map.get(&edge.from), portal_map.get(&edge.to))
        else {
            edge.path_open = false;
            diagnostics.routes_blocked = diagnostics.routes_blocked.saturating_add(1);
            continue;
        };

        let key = (edge.from, edge.to);
        if !route_cache.routes.contains_key(&key) {
            let depart_tick = clock.as_ref().map(|c| c.steps).unwrap_or(0);
            let path_edges = path_edges_between_tiles_costed(
                &nav_open,
                &directory_open,
                *from_tile,
                *to_tile,
                edge.transport_mode,
                cost_cache.as_deref(),
                forecast.as_deref(),
                nav_field.as_deref(),
                blocks.flood.as_deref(),
                blocks.debris.as_deref(),
                blocks.bridges.as_deref(),
                blocks.flow.as_deref(),
                depart_tick,
            );
            let reachable = path_edges.is_some();
            let path = path_edges
                .as_ref()
                .map(|p| path_store.insert_path(p))
                .unwrap_or(super::types::RoutePath {
                    first_edge: 0,
                    edge_count: 0,
                });
            let handle = RouteHandle {
                id: route_cache.next_id,
                topology_revision: topo,
            };
            route_cache.next_id = route_cache.next_id.saturating_add(1);
            let bottleneck = graph
                .as_ref()
                .map(|g| {
                    g.edges
                        .iter()
                        .map(|e| e.capacity * (1.0 - e.disruption.clamp(0.0, 1.0)))
                        .fold(f32::MAX, f32::min)
                })
                .unwrap_or(4.0);
            route_cache.routes.insert(
                key,
                CachedRoute {
                    handle,
                    path,
                    reachable,
                    bottleneck_capacity: if reachable { bottleneck.min(4.0) } else { 0.0 },
                },
            );
        }

        if let Some(route) = route_cache.routes.get(&key) {
            edge.path_open = route.reachable && route.handle.topology_revision == topo;
            edge.route_handle = Some(route.handle);
            if edge.path_open {
                diagnostics.routes_open = diagnostics.routes_open.saturating_add(1);
            } else {
                diagnostics.routes_blocked = diagnostics.routes_blocked.saturating_add(1);
            }
        }
    }
}

/// **INFRA-E5-002** — every `path_open` flag matches `TransportNavExport` reachability (no tile paint fallback).
#[must_use]
pub fn flow_paths_match_nav_export(
    flow: &crate::economy::resource_flow::ResourceFlowRegistry,
    nav: &TransportNavExport,
    directory: &TransportEdgeDirectory,
    entity_tiles: &std::collections::HashMap<Entity, BuildSiteTile>,
) -> bool {
    for edge in &flow.edges {
        let (Some(&from_tile), Some(&to_tile)) =
            (entity_tiles.get(&edge.from), entity_tiles.get(&edge.to))
        else {
            if edge.path_open {
                return false;
            }
            continue;
        };
        let nav_open =
            path_edges_between_tiles(nav, directory, from_tile, to_tile, edge.transport_mode)
                .is_some();
        if edge.path_open != nav_open {
            return false;
        }
    }
    true
}

#[must_use]
pub fn collect_portal_entity_tiles(
    portals: &Query<(Entity, &FacilityPortal, &PlannedSite)>,
) -> std::collections::HashMap<Entity, BuildSiteTile> {
    portals
        .iter()
        .map(|(entity, _, site)| (entity, site.origin))
        .collect()
}

#[must_use]
pub fn collect_portal_entity_tiles_from_world(
    world: &mut World,
) -> std::collections::HashMap<Entity, BuildSiteTile> {
    let mut query = world.query::<(Entity, &FacilityPortal, &PlannedSite)>();
    query
        .iter(world)
        .map(|(entity, _, site)| (entity, site.origin))
        .collect()
}

/// Names of [`TruckRoadNetwork::stamp_parts`] (dump keys).
pub const STAMP_PART_NAMES: [&str; 6] = ["flood_blocks", "debris_blocks", "bridges", "edges", "closed_edges", "construction"];

#[cfg(test)]
mod nav10_tests {
    use super::*;
    use crate::construction::ConstructionWorldRevision;
    use crate::economy::logistics::LogisticsDiagnostics;
    use crate::economy::resource_flow::{ResourceFlowEdge, ResourceFlowRegistry, TransportMode};
    use crate::strategic::{
        rebuild_logistics_graph_from_transport, CorridorConstructionBook, FootprintTiles, LayerType,
        PlannedSite, SiteArchetype, SiteId, StrategicRasterConfig,
    };
    use crate::systems::transport::{
        refresh_transport_nav_export, EdgeFieldState, TransportCostCache, TransportCostWeights,
        TransportEdgeDirectory, TransportEdgeMeta, TransportFieldStore, TransportNavExport,
        TransportTopology,
    };
    use super::super::types::TransportNodeAnchor;
    use crate::terrain::ChunkCellKey;
    use bevy::ecs::system::RunSystemOnce;

    fn road(head: &str, tail: &str) -> TransportEdgeMeta {
        TransportEdgeMeta {
            profile: "default_road".into(),
            head_key: head.into(),
            tail_key: tail.into(),
            ..Default::default()
        }
    }

    #[test]
    fn truck_road_route_uses_local_access_both_ways_and_skips_a_disconnected_spur() {
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail) in [
            (1, "t304_320", "t300_318"),
            (2, "t300_318", "t296_316"),
            (3, "t296_316", "t292_314"),
            (4, "t292_314", "t260_300"),
        ] {
            directory.by_edge.insert(TransportEdgeId(id), road(head, tail));
        }
        let nav = TransportNavExport::default();
        let yard = Vec2::new(306.0, 319.0);
        let depot = Vec2::new(260.5, 300.5);
        let drive = |dir: &TransportEdgeDirectory, from, to| {
            let world = RoadRouteWorld {
                directory: dir, nav: &nav, graph: None, cache: None, forecast: None,
                nav_field: None, flood: None, debris: None, bridges: None, flow: None,
                depart_tick: 0, offroad_field: None,
            };
            truck_road_route(&world, from, to, 10.0).unwrap()
        };
        let out = drive(&directory, yard, depot);
        let back = drive(&directory, depot, yard);
        assert_eq!(out.provenance.len(), out.caps_mps.len());
        assert!(matches!(&out.provenance[1], RoadSpan::Edge { id: TransportEdgeId(1), from, to, .. }
            if *from == [304.5, 320.5] && *to == [300.5, 318.5]));
        for (a, b) in out.provenance.iter().zip(back.provenance.iter().rev()) {
            if let (RoadSpan::Edge { id, from, to, .. }, RoadSpan::Edge { id: rid, from: rf, to: rt, .. }) = (a, b) {
                assert_eq!((id, from, to), (rid, rt, rf));
            }
        }
        let outbound = out.points;
        assert_eq!(outbound[1], Vec2::new(304.5, 320.5));
        assert_eq!(outbound[2], Vec2::new(300.5, 318.5));
        assert_eq!(outbound[3], Vec2::new(296.5, 316.5));
        assert_eq!(outbound, back.points.into_iter().rev().collect::<Vec<_>>());
        directory.by_edge.remove(&TransportEdgeId(2));
        let alternate = drive(&directory, yard, depot).points;
        assert!(!alternate.contains(&outbound[1]));
        assert!(alternate.contains(&Vec2::new(292.5, 314.5)));
    }

    /// Fire engines, 2026-12-30: called to the road between two nodes, they crawled along the
    /// asphalt at the off-road speed until they reached a node.
    #[test]
    fn a_leg_that_starts_and_ends_between_road_nodes_drives_at_road_speed() {
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail) in [(1, "t10_5", "t18_5"), (2, "t18_5", "t26_5")] {
            directory.by_edge.insert(TransportEdgeId(id), road(head, tail));
        }
        let nav = TransportNavExport::default();
        let world = RoadRouteWorld {
            directory: &directory, nav: &nav, graph: None, cache: None, forecast: None,
            nav_field: None, flood: None, debris: None, bridges: None, flow: None,
            depart_tick: 0, offroad_field: None,
        };
        let offroad = crate::infrastructure::road_tier_table().offroad_speed_mps();
        let route = truck_road_route(&world, Vec2::new(24.5, 5.5), Vec2::new(12.5, 5.5), 20.0).expect("road");
        assert_eq!(route.points, [Vec2::new(24.5, 5.5), Vec2::new(18.5, 5.5), Vec2::new(12.5, 5.5)]);
        assert!(route.caps_mps.iter().all(|c| *c > offroad), "{:?}", route.caps_mps);
        assert!(matches!(&route.provenance[0], RoadSpan::Edge { from, to, .. } if *from == [26.5, 5.5] && *to == [18.5, 5.5]));
        let short = truck_road_route(&world, Vec2::new(12.5, 5.5), Vec2::new(16.5, 5.5), 20.0).expect("same stretch");
        assert_eq!(short.points, [Vec2::new(12.5, 5.5), Vec2::new(16.5, 5.5)], "no way round by a node");
        assert!(matches!(&short.provenance[..], [RoadSpan::Edge { from, to, .. }] if *from == [10.5, 5.5] && *to == [18.5, 5.5]));
    }

    /// Dam run, 2026-12-24: a truck that turned round on the river bridge stood there for good.
    #[test]
    fn a_truck_on_a_bridge_node_over_water_finds_its_way_along_the_road() {
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail) in [(1, "t10_5", "t18_5"), (2, "t18_5", "t26_5")] {
            directory.by_edge.insert(TransportEdgeId(id), road(head, tail));
        }
        let river = |x: usize| if (14..23).contains(&x) { 0.0 } else { 1.0 };
        let field = crate::systems::navigation::offroad_speed::OffroadSpeedField {
            width: 40, height: 12, mul: (0..40 * 12).map(|i| river(i % 40)).collect(), ..Default::default()
        };
        let nav = TransportNavExport::default();
        let world = RoadRouteWorld {
            directory: &directory, nav: &nav, graph: None, cache: None, forecast: None,
            nav_field: None, flood: None, debris: None, bridges: None, flow: None,
            depart_tick: 0, offroad_field: Some(&field),
        };
        let (deck, home) = (Vec2::new(18.5, 5.5), Vec2::new(4.5, 5.5));
        let route = truck_road_route(&world, deck, home, 10.0).expect("back over the deck");
        assert_eq!(route.points, [deck, Vec2::new(10.5, 5.5), home]);
        assert!(matches!(route.provenance[..], [RoadSpan::Edge { id: TransportEdgeId(1), .. }, RoadSpan::Offroad { .. }]));
        assert!(route.caps_mps.len() == 2 && route.caps_mps.iter().all(|c| *c > 0.0));
        assert!(truck_road_route(&world, Vec2::new(16.5, 7.5), home, 10.0).is_none(), "in the river, not on the deck");
    }

    /// Road lab, 2026-12-22: supply trucks for a road still being built cut across country the whole
    /// way (up to 1.9 km), because every road point near the job site was on the new piece, which
    /// did not join the depot's roads yet. They follow the finished road and leave it at its end.
    #[test]
    fn a_truck_follows_the_road_to_its_end_when_the_job_is_on_a_piece_not_joined_yet() {
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail) in [
            (1, "t0_10", "t20_10"), (2, "t20_10", "t40_10"), (3, "t40_10", "t60_10"),
            // Being built from the far end: 20 tiles short of the finished road.
            (11, "t80_10", "t82_10"), (12, "t82_10", "t84_10"), (13, "t84_10", "t86_10"),
            (14, "t86_10", "t88_10"), (15, "t88_10", "t90_10"),
        ] {
            directory.by_edge.insert(TransportEdgeId(id), road(head, tail));
        }
        let nav = TransportNavExport::default();
        let world = RoadRouteWorld {
            directory: &directory, nav: &nav, graph: None, cache: None, forecast: None,
            nav_field: None, flood: None, debris: None, bridges: None, flow: None,
            depart_tick: 0, offroad_field: None,
        };
        let (depot, job) = (Vec2::new(0.5, 10.5), Vec2::new(85.5, 10.5));
        for (from, to) in [(depot, job), (job, depot)] {
            let route = truck_road_route(&world, from, to, 12.0).expect("the finished road helps");
            let end = Vec2::new(60.5, 10.5);
            assert!(route.points.contains(&end), "leaves at the end of the road: {:?}", route.points);
            let on_road: f32 = route.points.windows(2).zip(&route.provenance)
                .filter(|(_, p)| matches!(p, RoadSpan::Edge { .. })).map(|(w, _)| w[0].distance(w[1])).sum();
            assert!(on_road >= 60.0 - 1e-3, "all of the finished road is used: {on_road}");
        }
    }

    /// User, 2026-12-22: a truck takes the road even when it is ten times as long, and where two
    /// roads do not join it crosses only the gap between them.
    #[test]
    fn a_truck_takes_a_tenfold_road_and_crosses_only_the_gap_between_two() {
        let nav = TransportNavExport::default();
        let drive = |directory: &TransportEdgeDirectory, from, to| {
            let world = RoadRouteWorld {
                directory, nav: &nav, graph: None, cache: None, forecast: None,
                nav_field: None, flood: None, debris: None, bridges: None, flow: None,
                depart_tick: 0, offroad_field: None,
            };
            truck_road_route(&world, from, to, 12.0).expect("road route")
        };
        // The slowest road there is, 10 times the straight 20 tiles.
        let mut directory = TransportEdgeDirectory::default();
        let mut track = road("t0_0", "t0_90");
        track.profile = "road_track".into();
        for (id, head, tail) in [(1, "t0_0", "t0_90"), (2, "t0_90", "t20_90"), (3, "t20_90", "t20_0")] {
            let mut meta = track.clone();
            (meta.head_key, meta.tail_key) = (head.into(), tail.into());
            directory.by_edge.insert(TransportEdgeId(id), meta);
        }
        let (from, to) = (Vec2::new(0.5, 0.5), Vec2::new(20.5, 0.5));
        let across = TruckRoute {
            points: vec![from, to],
            caps_mps: vec![crate::infrastructure::road_tier_table().offroad_speed_mps()],
            provenance: vec![RoadSpan::Offroad { from: from.to_array(), to: to.to_array() }],
        };
        assert!(drive(&directory, from, to).effort_s(12.0) < across.effort_s(12.0));

        // Two roads with 6 tiles between them.
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail) in [(1, "t0_10", "t40_10"), (2, "t46_10", "t90_10")] {
            directory.by_edge.insert(TransportEdgeId(id), road(head, tail));
        }
        let (from, to) = (Vec2::new(0.5, 10.5), Vec2::new(90.5, 10.5));
        for (from, to) in [(from, to), (to, from)] {
            let route = drive(&directory, from, to);
            assert_eq!(route.provenance.len(), route.caps_mps.len());
            assert_eq!(route.points.len(), route.caps_mps.len() + 1);
            let off: f32 = route.points.windows(2).zip(&route.provenance)
                .filter(|(_, p)| matches!(p, RoadSpan::Offroad { .. })).map(|(w, _)| w[0].distance(w[1])).sum();
            assert!((off - 6.0).abs() < 1e-3, "only the gap is off the road: {off} in {:?}", route.points);
            let runs = crate::economy::logistics::track_wear::offroad_runs(&route, 1.0);
            assert_eq!(runs.iter().filter(|r| r.gap).count(), 1, "a mud road can form there");
        }
    }

    /// Building any road can renumber the others: the span is the road with the same ends and
    /// shape, whatever its number. A reused number on another road is not it.
    #[test]
    fn road_span_survives_renumbering_but_not_a_changed_shape() {
        let mut directory = TransportEdgeDirectory::default();
        for id in [1, 2] {
            directory.by_edge.insert(TransportEdgeId(id), road("t10_10", "t20_10"));
        }
        let nav = TransportNavExport::default();
        let route = truck_road_route(
            &RoadRouteWorld {
                directory: &directory, nav: &nav, graph: None, cache: None, forecast: None,
                nav_field: None, flood: None, debris: None, bridges: None, flow: None,
                depart_tick: 0, offroad_field: None,
            },
            Vec2::new(8.5, 10.5),
            Vec2::new(22.5, 10.5),
            10.0,
        )
        .expect("road route");
        assert_eq!(route.provenance.len(), route.caps_mps.len());
        let span = route.provenance[1].clone();
        let RoadSpan::Edge { id, .. } = &span else { panic!("road stretch: {span:?}") };
        let id = *id;
        assert!(id == TransportEdgeId(1) || id == TransportEdgeId(2));

        fn cap(In(span): In<RoadSpan>, roads: TruckRoadNetwork) -> RoadSpanState {
            roads.edge_span_state(&span)
        }
        let open = |s: RoadSpanState| matches!(s, RoadSpanState::Open(_));
        let mut world = World::new();
        world.insert_resource(directory);
        assert!(open(world.run_system_once_with(cap, span.clone()).unwrap()));

        // Renumbered: the same road under a new number, its old number on a road elsewhere.
        let mut directory = world.resource_mut::<TransportEdgeDirectory>();
        directory.by_edge.clear();
        let same = road("t10_10", "t20_10");
        directory.by_edge.insert(TransportEdgeId(77), same.clone());
        directory.by_edge.insert(id, road("t50_50", "t60_50"));
        assert!(open(world.run_system_once_with(cap, span.clone()).unwrap()), "renumbered road");

        // Another shape between the same ends is another road.
        let mut reshaped = same;
        reshaped.control_points.push([1.0, 0.0, 1.0]);
        let mut directory = world.resource_mut::<TransportEdgeDirectory>();
        directory.by_edge.insert(TransportEdgeId(77), reshaped);
        assert_eq!(world.run_system_once_with(cap, span).unwrap(), RoadSpanState::Gone);
    }

    fn portal(app: &mut World, site_id: u64, tile: BuildSiteTile, key: &str) -> Entity {
        app.spawn((
            FacilityPortal {
                anchor: ChunkCellKey::new(IVec2::ZERO, 0),
                transport_anchor: TransportNodeAnchor(key.into()),
            },
            PlannedSite {
                site_id: SiteId(site_id),
                origin: tile,
                footprint: FootprintTiles {
                    width: 1,
                    depth: 1,
                },
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
        ))
        .id()
    }

    fn refresh_routes(app: &mut World) {
        app.run_system_once(accumulate_logistics_route_dirty_tiles_system)
            .unwrap();
        app.run_system_once(refresh_resource_flow_routes_system)
            .unwrap();
    }

    /// NAV-10 / L3 — one closed edge re-routes only the flow that used it.
    #[test]
    fn closure_replans_affected_flow_and_keeps_unrelated_route() {
        let mut app = App::new();
        app.init_resource::<TransportCostWeights>()
            .init_resource::<TransportTopology>()
            .init_resource::<TransportCostCache>()
            .init_resource::<TransportNavExport>()
            .init_resource::<StrategicRasterConfig>()
            .insert_resource(ConstructionWorldRevision { revision: 1 })
            .insert_resource(CorridorConstructionBook::default());

        let mut directory = TransportEdgeDirectory::default();
        directory
            .by_edge
            .insert(TransportEdgeId(1), road("t0_0", "t4_0"));
        directory
            .by_edge
            .insert(TransportEdgeId(4), road("t6_0", "t7_0"));
        app.insert_resource(directory);

        let mut store = TransportFieldStore::default();
        for id in [TransportEdgeId(1), TransportEdgeId(4)] {
            store.by_edge.insert(
                id,
                EdgeFieldState {
                    travel_time_base: 1.0,
                    ..Default::default()
                },
            );
        }
        app.insert_resource(store);

        let graph_open = rebuild_logistics_graph_from_transport(
            app.world().resource::<TransportEdgeDirectory>(),
            app.world().resource::<TransportFieldStore>(),
            app.world().resource::<TransportCostWeights>(),
            app.world().resource::<StrategicRasterConfig>(),
            app.world().resource::<CorridorConstructionBook>(),
            1,
        );
        app.insert_resource(graph_open);

        let topo = TransportTopology::default();
        app.insert_resource(topo);
        let mut nav = TransportNavExport::default();
        let mut cost_cache = TransportCostCache::default();
        {
            let directory = app.world().resource::<TransportEdgeDirectory>();
            let field = app.world().resource::<TransportFieldStore>();
            let weights = app.world().resource::<TransportCostWeights>();
            for (id, st) in &field.by_edge {
                cost_cache.by_edge.insert(
                    *id,
                    crate::systems::transport::edge_traversal_cost(st, weights, st.travel_time_base),
                );
            }
            refresh_transport_nav_export(
                app.world().resource::<TransportTopology>(),
                &cost_cache,
                directory,
                &mut nav,
            );
        }
        app.insert_resource(cost_cache);
        app.insert_resource(nav);

        let from_a = portal(
            app.world_mut(),
            1,
            BuildSiteTile { x: 0, z: 0 },
            "t0_0",
        );
        let to_a = portal(
            app.world_mut(),
            2,
            BuildSiteTile { x: 4, z: 0 },
            "t4_0",
        );
        let from_b = portal(
            app.world_mut(),
            3,
            BuildSiteTile { x: 6, z: 0 },
            "t6_0",
        );
        let to_b = portal(
            app.world_mut(),
            4,
            BuildSiteTile { x: 7, z: 0 },
            "t7_0",
        );

        app.insert_resource(ResourceFlowRegistry {
            edges: vec![
                ResourceFlowEdge {
                    from: from_a,
                    to: to_a,
                    transport_mode: TransportMode::Truck,
                    max_rate: 1.0,
                    latency_ticks: 1.0,
                    path_open: false,
                    route_handle: None,
                    buffer_tag: Some("a".into()),
                },
                ResourceFlowEdge {
                    from: from_b,
                    to: to_b,
                    transport_mode: TransportMode::Truck,
                    max_rate: 1.0,
                    latency_ticks: 1.0,
                    path_open: false,
                    route_handle: None,
                    buffer_tag: Some("b".into()),
                },
            ],
        });
        app.init_resource::<RouteCache>();
        app.init_resource::<RoutePathStore>();
        app.init_resource::<LogisticsRouteDirtyTiles>();
        app.init_resource::<LogisticsDiagnostics>();

        refresh_routes(app.world_mut());
        let (slice_a_before, slice_b_before, path_b_before) = {
            let path_store = app.world().resource::<RoutePathStore>();
            let cache = app.world().resource::<RouteCache>();
            let path_a_before = cache.routes.get(&(from_a, to_a)).unwrap().path;
            let path_b_before = cache.routes.get(&(from_b, to_b)).unwrap().path;
            (
                path_store.edge_slice(path_a_before).to_vec(),
                path_store.edge_slice(path_b_before).to_vec(),
                path_b_before,
            )
        };
        assert_eq!(slice_a_before, vec![TransportEdgeId(1)]);
        assert_eq!(slice_b_before, vec![TransportEdgeId(4)]);

        {
            let mut directory = app.world_mut().resource_mut::<TransportEdgeDirectory>();
            directory
                .by_edge
                .insert(TransportEdgeId(2), road("t0_0", "t4_0"));
            let mut store = app.world_mut().resource_mut::<TransportFieldStore>();
            store.by_edge.insert(
                TransportEdgeId(2),
                EdgeFieldState {
                    travel_time_base: 1.0,
                    ..Default::default()
                },
            );
            let closed = store.by_edge.get_mut(&TransportEdgeId(1)).unwrap();
            closed.danger = 1.0;
            closed.congestion = 1.0;
            closed.damage = 0.2;
            closed.heat = 1.0;
        }
        {
            let weights = app.world().resource::<TransportCostWeights>().clone();
            let edge2 = app
                .world()
                .resource::<TransportFieldStore>()
                .by_edge
                .get(&TransportEdgeId(2))
                .cloned()
                .unwrap();
            app.world_mut()
                .resource_mut::<TransportCostCache>()
                .by_edge
                .insert(
                    TransportEdgeId(2),
                    crate::systems::transport::edge_traversal_cost(&edge2, &weights, 1.0),
                );
        }
        let nav = {
            let mut nav = TransportNavExport::default();
            refresh_transport_nav_export(
                app.world().resource::<TransportTopology>(),
                app.world().resource::<TransportCostCache>(),
                app.world().resource::<TransportEdgeDirectory>(),
                &mut nav,
            );
            nav
        };
        app.insert_resource(nav);
        let graph_closed = rebuild_logistics_graph_from_transport(
            app.world().resource::<TransportEdgeDirectory>(),
            app.world().resource::<TransportFieldStore>(),
            app.world().resource::<TransportCostWeights>(),
            app.world().resource::<StrategicRasterConfig>(),
            app.world().resource::<CorridorConstructionBook>(),
            2,
        );
        assert!(
            graph_closed
                .edges
                .iter()
                .any(|e| e.transport_edge == Some(TransportEdgeId(1)) && e.disruption >= 1.0)
        );
        app.insert_resource(graph_closed);
        refresh_routes(app.world_mut());

        let cache = app.world().resource::<RouteCache>();
        let path_store = app.world().resource::<RoutePathStore>();
        let path_a_after = cache.routes.get(&(from_a, to_a)).unwrap().path;
        let path_b_after = cache.routes.get(&(from_b, to_b)).unwrap().path;
        let slice_a_after: Vec<_> = path_store.edge_slice(path_a_after).to_vec();
        let slice_b_after: Vec<_> = path_store.edge_slice(path_b_after).to_vec();

        assert_eq!(slice_a_after, vec![TransportEdgeId(2)], "affected flow must re-route");
        assert_ne!(slice_a_before, slice_a_after);
        assert_eq!(
            (path_b_before.first_edge, path_b_before.edge_count),
            (path_b_after.first_edge, path_b_after.edge_count),
            "unrelated flow keeps cached path"
        );
        assert_eq!(slice_b_after, slice_b_before);
    }

    #[test]
    fn flooded_road_blocks_route_cost() {
        let mut directory = TransportEdgeDirectory::default();
        directory
            .by_edge
            .insert(TransportEdgeId(9), road("t1_0", "t2_0"));
        let mut flood = crate::systems::water::FloodRouteBlockBook::default();
        assert!(
            !flood_blocks_route_edge(Some(&flood), Some(&directory), TransportEdgeId(9)),
            "dry edge open"
        );
        flood.blocked.insert("t2_0".into());
        assert!(flood_blocks_route_edge(
            Some(&flood),
            Some(&directory),
            TransportEdgeId(9)
        ));
        let cost = route_edge_cost_with_nav(
            None,
            None,
            None,
            Some(&directory),
            Some(&flood),
            None,
            None,
            None,
            0,
            TransportEdgeId(9),
        );
        assert!(cost.is_infinite(), "flooded edge must hard-block");
    }

    #[test]
    fn rubble_road_blocks_route_cost_until_cleared() {
        use super::super::debris_block::DebrisRouteBlockBook;
        let mut directory = TransportEdgeDirectory::default();
        directory
            .by_edge
            .insert(TransportEdgeId(9), road("t1_0", "t2_0"));
        let mut debris = DebrisRouteBlockBook::default();
        let e = TransportEdgeId(9);
        let open = route_edge_cost_with_nav(None, None, None, Some(&directory), None, Some(&debris), None, None, 0, e);
        assert!(open.is_finite(), "clear road open");
        debris.blocked.insert("t1_0".into());
        assert!(debris_blocks_route_edge(Some(&debris), Some(&directory), e));
        let cost = route_edge_cost_with_nav(None, None, None, Some(&directory), None, Some(&debris), None, None, 0, e);
        assert!(cost.is_infinite(), "rubble edge must hard-block");
        debris.blocked.clear();
        assert!(!debris_blocks_route_edge(Some(&debris), Some(&directory), e));
    }

    #[test]
    fn a_crater_in_the_river_bed_does_not_close_the_deck_above_it() {
        use super::super::debris_block::DebrisRouteBlockBook;
        use crate::construction::bridges::{BridgeBook, BridgeRecord};
        let mut directory = TransportEdgeDirectory::default();
        let e = TransportEdgeId(9);
        directory.by_edge.insert(e, road("t1_0", "t2_0"));
        let mut bridges = BridgeBook::default();
        bridges.bridges.push(BridgeRecord {
            segment_id: 0,
            a: Vec2::new(2.0, 0.5),
            b: Vec2::new(5.0, 0.5),
            bridge_type: crate::infrastructure::bridge_types::BridgeType::Bailey,
            deck_m: 0.0,
            sections: Vec::new(),
            overtopped: false,
            peak_load: 0.0,
            rail: false,
            is_overpass: false,
        });
        let cost = |tile: &str, bridges: &BridgeBook| {
            let mut debris = DebrisRouteBlockBook::default();
            debris.blocked.insert(tile.into());
            route_edge_cost_with_nav(None, None, None, Some(&directory), None, Some(&debris), Some(bridges), None, 0, e)
        };
        assert!(cost("t2_0", &bridges).is_finite(), "node on the deck");
        assert!(cost("t1_0", &bridges).is_infinite(), "node on the bank");
        bridges.bridges[0].overtopped = true;
        assert!(cost("t2_0", &bridges).is_infinite(), "closed bridge");
    }
}


#[cfg(test)]
mod both_ways_tests {
    use super::*;

    fn ends(rows: &[(u64, &str, &str)]) -> HashMap<TransportEdgeId, (String, String)> {
        rows.iter().map(|(id, h, t)| (TransportEdgeId(*id), ((*h).into(), (*t).into()))).collect()
    }

    #[test]
    fn prepared_route_graph_preserves_ties_walls_and_query_cost_scope() {
        let e = ends(&[(1, "a", "b"), (2, "b", "d"), (3, "a", "c"), (4, "c", "d"), (5, "a", "a")]);
        let prepared = PreparedRouteGraph::new(&e);
        for closed in [None, Some(2), Some(4)] {
            for (from, to) in [("a", "d"), ("d", "a"), ("a", "a"), ("a", "missing")] {
                let cost = |id: TransportEdgeId| if Some(id.0) == closed { f32::INFINITY } else { 1.0 };
                let expected = dijkstra_path_between_nodes(&e, from, to, cost);
                let mut calls = HashMap::<TransportEdgeId, usize>::new();
                let actual = prepared.path_between_nodes(from, to, |id| {
                    *calls.entry(id).or_default() += 1;
                    cost(id)
                });
                assert_eq!(actual, expected, "{from} -> {to}, closed {closed:?}");
                assert!(calls.values().all(|&n| n == 1), "costs memoized per query");
            }
        }
        // Lock down the heap's equal-cost edge ordering, beyond wrapper/kernel parity.
        assert_eq!(prepared.path_between_nodes("a", "d", |_| 1.0), Some(vec![TransportEdgeId(3), TransportEdgeId(4)]));
        assert_eq!(prepared.path_between_nodes("d", "a", |_| 1.0), Some(vec![TransportEdgeId(4), TransportEdgeId(3)]));
        assert_eq!(prepared.path_between_nodes("a", "d", |id| if id.0 == 3 { 9.0 } else { 1.0 }), Some(vec![TransportEdgeId(1), TransportEdgeId(2)]));
    }

    #[test]
    fn prepared_route_tiles_match_costed_wrapper_for_modes_and_floods() {
        use crate::systems::transport::TransportEdgeMeta;
        let mut directory = TransportEdgeDirectory::default();
        for (id, head, tail, profile, agents) in [
            (1, "t0_0", "t1_0", "road", vec!["road_vehicle"]),
            (2, "t1_0", "t2_0", "road", vec!["road_vehicle"]),
            (3, "t0_0", "t1_1", "rail", vec!["rail_train"]),
            (4, "t1_1", "t2_0", "rail", vec!["rail_train"]),
            (5, "t0_0", "t2_0", "generic", vec![]),
        ] {
            directory.by_edge.insert(TransportEdgeId(id), TransportEdgeMeta {
                head_key: head.into(), tail_key: tail.into(), profile: profile.into(),
                allowed_agents: agents.into_iter().map(String::from).collect(), ..Default::default()
            });
        }
        let nav = TransportNavExport::default();
        let mut cache = TransportCostCache::default();
        cache.by_edge.insert(TransportEdgeId(5), 20.0);
        let a = BuildSiteTile { x: 0, z: 0 };
        let b = BuildSiteTile { x: 2, z: 0 };
        let missing = BuildSiteTile { x: 99, z: 99 };
        for mode in [TransportMode::Truck, TransportMode::Rail] {
            let endpoints = route_endpoints(&directory, mode);
            let prepared = PreparedRouteGraph::new(&endpoints);
            for blocked in [None, Some("t1_0"), Some("t1_1"), Some("t2_0")] {
                let mut flood = crate::systems::water::FloodRouteBlockBook::default();
                if let Some(key) = blocked { flood.blocked.insert(key.into()); }
                for (from, to) in [(a, b), (b, a), (a, a), (missing, missing), (a, missing)] {
                    let expected = path_edges_between_tiles_costed(&nav, &directory, from, to, mode,
                        Some(&cache), None, None, Some(&flood), None, None, None, 0);
                    let actual = prepared.path_between_tiles(from, to, |id| route_edge_cost_with_nav(
                        Some(&cache), None, None, Some(&directory), Some(&flood), None, None, None, 0, id));
                    assert_eq!(actual, expected, "mode {mode:?}, blocked {blocked:?}");
                }
            }
        }
    }

    /// Synthetic request-local timings only; not a live-frame performance measurement.
    #[test]
    #[ignore = "bounded synthetic preprocessing/query benchmark; run with --ignored --nocapture"]
    fn prepared_route_graph_timing() {
        use std::hint::black_box;
        use std::time::Instant;
        use crate::systems::transport::TransportEdgeMeta;
        let mut directory = TransportEdgeDirectory::default();
        for x in 0..24 {
            for z in 0..24 {
                for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                    if nx >= 24 || nz >= 24 { continue; }
                    let id = TransportEdgeId(directory.by_edge.len() as u64 + 1);
                    directory.by_edge.insert(id, TransportEdgeMeta {
                        head_key: format!("t{x}_{z}"), tail_key: format!("t{nx}_{nz}"),
                        profile: "road".into(), ..Default::default()
                    });
                }
            }
        }
        let start = Instant::now();
        let endpoints = route_endpoints(&directory, TransportMode::Truck);
        let endpoint_time = start.elapsed();
        let start = Instant::now();
        let prepared = PreparedRouteGraph::new(&endpoints);
        let adjacency_time = start.elapsed();
        let queries: Vec<_> = (0..32).flat_map(|i| {
            let a = BuildSiteTile { x: i % 24, z: 0 };
            let b = BuildSiteTile { x: 23 - i % 24, z: 23 };
            [(a, b), (b, a)]
        }).collect();
        let start = Instant::now();
        let reused: Vec<_> = queries.iter().map(|&(a, b)| black_box(prepared.path_between_tiles(a, b, |_| 1.0))).collect();
        let query_time = start.elapsed();
        let nav = TransportNavExport::default();
        let start = Instant::now();
        let wrappers: Vec<_> = queries.iter().map(|&(a, b)| black_box(path_edges_between_tiles_costed(
            &nav, &directory, a, b, TransportMode::Truck, None, None, None, None, None, None, None, 0))).collect();
        let wrapper_time = start.elapsed();
        assert_eq!(reused, wrappers);
        eprintln!("synthetic edges={} queries={} endpoints={endpoint_time:?} adjacency={adjacency_time:?} reused_queries={query_time:?} wrappers={wrapper_time:?}", directory.by_edge.len(), queries.len());
    }

    /// DamFlood seed 77: HQ → works found the road, works → HQ did not (it turned onto a sibling
    /// edge at a junction against the stored direction) and drove a staircase beside the road.
    #[test]
    fn road_search_turns_onto_sibling_edges_both_ways() {
        // Two edges stored with the same tail (the junction): t0_0 ← t4_0 → t8_0.
        let e = ends(&[(1, "t0_0", "t4_0"), (2, "t8_0", "t4_0"), (3, "t4_0", "t4_9")]);
        for (from, to) in [("t0_0", "t8_0"), ("t8_0", "t0_0"), ("t4_9", "t0_0"), ("t0_0", "t4_9")] {
            let path = dijkstra_path_between_nodes(&e, from, to, |_| 1.0)
                .unwrap_or_else(|| panic!("no road {from} -> {to}"));
            assert_eq!(path.len(), 2, "{from} -> {to}: {path:?}");
        }
    }

    #[test]
    fn road_search_takes_the_cheaper_way_and_skips_walls() {
        // Square t0_0 - t1_0 - t1_1 and t0_0 - t0_1 - t1_1; edge 2 is flooded.
        let e = ends(&[(1, "t0_0", "t1_0"), (2, "t1_0", "t1_1"), (3, "t0_1", "t0_0"), (4, "t1_1", "t0_1")]);
        let path = dijkstra_path_between_nodes(&e, "t1_1", "t0_0", |id| if id.0 == 2 { f32::INFINITY } else { 1.0 })
            .expect("way round the flood");
        assert_eq!(path, vec![TransportEdgeId(4), TransportEdgeId(3)]);
        let cut = dijkstra_path_between_nodes(&e, "t1_1", "t0_0", |id| if id.0 % 2 == 0 { f32::INFINITY } else { 1.0 });
        assert!(cut.is_none());
    }
}
