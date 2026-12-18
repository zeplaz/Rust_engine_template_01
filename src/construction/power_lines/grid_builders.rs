//! Who lays a grid besides the player's line tool, and how they see the map.
//!
//! - [`PowerHookupInputs`] (read only): committed sites with their catalog role (plant / yard /
//!   load), footprints in metres and whether a line already touches them → a [`HookupView`] per
//!   owner, for [`plan_power_hookup`].
//! - [`hookup_commands`]: turns planner actions into the two funnels — a substation
//!   [`CommitConstructionSiteEvent`] (site commit) and [`PowerLineRequest`]s (line commit).
//! - **Prebuilt grid layer** ([`PrebuiltInfrastructure::power`], off by default): a map that
//!   starts with towns (a scenario, later a world-gen option) can ask for their grid to stand at
//!   start. [`lay_prebuilt_power_grid_system`] wires each owner's map-start plants and loads once
//!   they have settled: yards and lines stand built (no works bill). A fresh map lays nothing;
//!   grids there come from players and AI factions as they build (`ai::faction::power`).

use std::collections::{BTreeMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::hookup::{plan_power_hookup, GridLoad, GridSite, GridYard, HookupAction, HookupTuning, HookupView, YardKind};
use super::routing::{PowerBlockRect, PowerLineBlockers};
use super::request::{PowerLineRequest, PowerLineSource};
use crate::construction::{BuildingDefinitionRegistry, UtilityInfrastructureRole};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::FactionSlot;
use crate::infrastructure::utility::graph::UtilityGraph;
use crate::infrastructure::{AttachRect, NodeCellIndex, VoltageClass, POWER_ATTACH_SNAP_M};
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType, PlannedSite,
    SiteArchetype, SiteConstructionPhase, SiteId,
};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Catalog row a builder commits for a new substation.
pub const SUBSTATION_CATALOG: &str = "grid_substation";
/// Catalog row a builder commits for a new distribution transformer.
pub const TRANSFORMER_CATALOG: &str = "grid_distribution_transformer";

#[must_use]
pub fn yard_catalog(kind: YardKind) -> &'static str {
    match kind {
        YardKind::Substation => SUBSTATION_CATALOG,
        YardKind::Transformer => TRANSFORMER_CATALOG,
    }
}

/// Optional map layers that stand at start (a map with existing towns vs a fresh map).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrebuiltInfrastructure {
    /// Map-start plants and towns come wired (plant ─HV─ substation ─LV─ loads).
    pub power: bool,
}

/// How a committed site takes part in a grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SiteGridRole {
    Plant,
    Yard(YardKind),
    /// Draws this many MW (catalog `power_consumption` via PG-18 [`catalog_load_mw`]).
    Load(f32),
    Other,
}

/// Role from the catalog row (dams without a powerhouse and catalog-less sites are `Other`).
#[must_use]
pub fn site_grid_role(registry: Option<&BuildingDefinitionRegistry>, catalog_id: Option<&str>, archetype: SiteArchetype) -> SiteGridRole {
    let Some(def) = catalog_id.and_then(|id| registry?.get(id)) else {
        return SiteGridRole::Other;
    };
    match UtilityInfrastructureRole::resolve(def.base_catalog_id.as_str(), def.utility_role) {
        Some(UtilityInfrastructureRole::PowerPlant) => SiteGridRole::Plant,
        Some(UtilityInfrastructureRole::Substation) => SiteGridRole::Yard(YardKind::Substation),
        Some(UtilityInfrastructureRole::Transformer) => SiteGridRole::Yard(YardKind::Transformer),
        None if def.power_consumption > 0.0 && archetype != SiteArchetype::Dam => {
            SiteGridRole::Load(crate::entities::production::power::catalog_load_mw(
                def.power_consumption,
            ))
        }
        None => SiteGridRole::Other,
    }
}

/// MW of the loads a transformer's low-voltage circuit reaches from its yard nodes `start`
/// (`loads`: MW and attach nodes of each load), whether or not the circuit conducts yet.
#[must_use]
pub fn lv_circuit_load_mw(graph: &UtilityGraph, start: &[u64], loads: &[(f32, Vec<u64>)]) -> f32 {
    let seen = lv_circuit_nodes(graph, start, &HashSet::new());
    loads.iter().filter(|(_, ids)| ids.iter().any(|i| seen.contains(i))).map(|(mw, _)| *mw).sum()
}

/// Nodes a transformer's low-voltage circuit reaches from its yard nodes `start`.
#[must_use]
pub fn lv_circuit_nodes(graph: &UtilityGraph, start: &[u64], open: &HashSet<u64>) -> HashSet<u64> {
    let mut seen: HashSet<u64> = start.iter().copied().collect();
    let mut stack: Vec<u64> = start.to_vec();
    while let Some(n) = stack.pop() {
        for e in graph.power_edges.iter().filter(|e| e.voltage == VoltageClass::Low && !open.contains(&e.link_id)) {
            let next = if e.from == n {
                e.to
            } else if e.to == n {
                e.from
            } else {
                continue;
            };
            if seen.insert(next) {
                stack.push(next);
            }
        }
    }
    seen
}

/// Links to open to shed the biggest load from a transformer whose LV circuit carries more
/// than `rating_mw` (`yards`: each transformer's attach nodes; `loads`: MW + attach nodes). The
/// links are the LV spans touching that load's attach nodes. `None` when no circuit is over.
#[must_use]
pub fn lv_overload_shed_links(
    graph: &UtilityGraph,
    yards: &[Vec<u64>],
    loads: &[(f32, Vec<u64>)],
    rating_mw: f32,
    open: &HashSet<u64>,
) -> Option<Vec<u64>> {
    for start in yards {
        let reach = lv_circuit_nodes(graph, start, open);
        let on: Vec<&(f32, Vec<u64>)> = loads.iter().filter(|(_, ids)| ids.iter().any(|i| reach.contains(i))).collect();
        if on.iter().map(|(mw, _)| *mw).sum::<f32>() <= rating_mw {
            continue;
        }
        let (_, ids) = on.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        let links: Vec<u64> = graph
            .power_edges
            .iter()
            .filter(|e| e.voltage == VoltageClass::Low && !open.contains(&e.link_id) && (ids.contains(&e.from) || ids.contains(&e.to)))
            .map(|e| e.link_id)
            .collect();
        if !links.is_empty() {
            return Some(links);
        }
    }
    None
}

/// Footprint box in metres for a committed site.
#[must_use]
pub fn site_box_m(id: u64, origin: BuildSiteTile, fp: FootprintTiles) -> GridSite {
    let lo = Vec2::new(origin.x as f32, origin.z as f32) * TILE_METRES_GAMEPLAY;
    GridSite { id, lo, hi: lo + Vec2::new(fp.width.max(1) as f32, fp.depth.max(1) as f32) * TILE_METRES_GAMEPLAY }
}

/// Committed sites + catalog + graph (power domain reads only).
#[derive(SystemParam)]
pub struct PowerHookupInputs<'w, 's> {
    sites: Query<'w, 's, (Entity, &'static ConstructionSite, &'static PlannedSite, Option<&'static BuildingDefinitionRef>)>,
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    graph: Option<Res<'w, UtilityGraph>>,
    params: Option<Res<'w, crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
}

impl PowerHookupInputs<'_, '_> {
    /// `owner`'s plants (operational), yards (any phase) and loads (operational) among the sites
    /// `include` admits; every other footprint is an obstacle.
    pub fn view(&self, owner: Entity, include: impl Fn(Entity) -> bool) -> HookupView {
        let empty = UtilityGraph::default();
        let graph = self.graph.as_deref().unwrap_or(&empty);
        let index = NodeCellIndex::build(graph);
        let attached_ids = |b: &GridSite| index.attach(&[AttachRect { lo: b.lo, hi: b.hi }], POWER_ATTACH_SNAP_M);
        // A utility site's own role node sits in its footprint: only a line end makes it wired.
        let wired = |b: &GridSite| {
            let ids = attached_ids(b);
            graph.power_edges.iter().any(|e| ids.contains(&e.from) || ids.contains(&e.to))
        };
        // Yard attach nodes / load (MW, attach nodes): each transformer's load is what its LV
        // circuit already reaches, so a planner never counts a wired yard as empty.
        let mut yard_nodes: Vec<(usize, Vec<u64>)> = Vec::new();
        let mut load_nodes: Vec<(f32, Vec<u64>)> = Vec::new();
        let mut v = HookupView {
            map_m: self.params.as_deref().map_or(Vec2::ZERO, |p| Vec2::new(p.width as f32, p.height as f32) * TILE_METRES_GAMEPLAY),
            ..Default::default()
        };
        for (e, site, planned, def) in &self.sites {
            let b = site_box_m(planned.site_id.0, planned.origin, planned.footprint);
            let ours = site.owner == owner && include(e);
            let operational = site.phase == SiteConstructionPhase::Operational;
            let role = site_grid_role(self.registry.as_deref(), def.map(|d| d.catalog_id.as_str()), planned.archetype);
            match role {
                SiteGridRole::Plant if ours && operational => {
                    if wired(&b) {
                        v.tied_plants.push(b.id);
                    }
                    v.plants.push(b);
                }
                SiteGridRole::Yard(kind) if ours => {
                    let ids = attached_ids(&b);
                    let feeder = |volt: VoltageClass| match kind {
                        YardKind::Substation => volt == VoltageClass::High,
                        YardKind::Transformer => volt != VoltageClass::Low,
                    };
                    let fed = graph
                        .power_edges
                        .iter()
                        .any(|e| feeder(e.voltage) && (ids.contains(&e.from) || ids.contains(&e.to)));
                    yard_nodes.push((v.yards.len(), ids));
                    v.yards.push(GridYard { site: b, fed, kind, load_mw: 0.0 });
                }
                SiteGridRole::Load(mw) if ours && operational => {
                    load_nodes.push((mw, attached_ids(&b)));
                    v.loads.push(GridLoad { site: b, mw, attached: wired(&b) });
                }
                _ => v.obstacles.push(b),
            }
        }
        for (k, ids) in yard_nodes {
            if v.yards[k].kind == YardKind::Transformer {
                v.yards[k].load_mw = lv_circuit_load_mw(graph, &ids, &load_nodes);
            }
        }
        v
    }

    /// Links `owner` should open to shed the biggest load off a transformer whose wired LV
    /// circuit is over the transformer rating (see [`lv_overload_shed_links`]).
    pub fn lv_overload_shed(&self, owner: Entity, open: &HashSet<u64>) -> Option<Vec<u64>> {
        let graph = self.graph.as_deref()?;
        let index = NodeCellIndex::build(graph);
        let ids = |b: &GridSite| index.attach(&[AttachRect { lo: b.lo, hi: b.hi }], POWER_ATTACH_SNAP_M);
        let (mut yards, mut loads) = (Vec::new(), Vec::new());
        for (_, site, planned, def) in &self.sites {
            if site.owner != owner || site.phase != SiteConstructionPhase::Operational {
                continue;
            }
            let b = site_box_m(planned.site_id.0, planned.origin, planned.footprint);
            match site_grid_role(self.registry.as_deref(), def.map(|d| d.catalog_id.as_str()), planned.archetype) {
                SiteGridRole::Yard(YardKind::Transformer) => yards.push(ids(&b)),
                SiteGridRole::Load(mw) => loads.push((mw, ids(&b))),
                _ => {}
            }
        }
        lv_overload_shed_links(graph, &yards, &loads, self.tuning().xfmr_mva, open)
    }

    /// Planner tuning with yard footprints and the transformer rating from the catalog.
    #[must_use]
    pub fn tuning(&self) -> HookupTuning {
        let d = HookupTuning::default();
        let xfmr_mva = self
            .registry
            .as_deref()
            .and_then(|r| r.get(TRANSFORMER_CATALOG))
            .map(|def| def.transfer_capacity_mva)
            .filter(|mva| *mva > 0.0)
            .unwrap_or(d.xfmr_mva);
        HookupTuning {
            yard_tiles: self.footprint_tiles(SUBSTATION_CATALOG, d.yard_tiles),
            xfmr_tiles: self.footprint_tiles(TRANSFORMER_CATALOG, d.xfmr_tiles),
            xfmr_mva,
            ..d
        }
    }

    /// Footprint of a catalog row (tiles), else `fallback`.
    #[must_use]
    pub fn footprint_tiles(&self, catalog_id: &str, fallback: UVec2) -> UVec2 {
        self.registry
            .as_deref()
            .and_then(|r| r.get(catalog_id))
            .map_or(fallback, |d| UVec2::new(d.footprint.width.max(1), d.footprint.depth.max(1)))
    }

    /// Plants `owner` has committed, in any phase.
    #[must_use]
    pub fn plants_owned(&self, owner: Entity) -> usize {
        self.sites
            .iter()
            .filter(|(_, site, planned, def)| {
                site.owner == owner
                    && site_grid_role(self.registry.as_deref(), def.map(|d| d.catalog_id.as_str()), planned.archetype)
                        == SiteGridRole::Plant
            })
            .count()
    }

    #[must_use]
    pub fn archetype_of(&self, catalog_id: &str) -> SiteArchetype {
        self.registry.as_deref().and_then(|r| r.get(catalog_id)).map_or(SiteArchetype::PowerPlant, |d| d.site_archetype)
    }

    /// Distinct owners of the sites `include` admits.
    pub fn owners(&self, include: impl Fn(Entity) -> bool) -> Vec<Entity> {
        let mut out: Vec<Entity> = Vec::new();
        for (e, site, ..) in &self.sites {
            if include(e) && !out.contains(&site.owner) {
                out.push(site.owner);
            }
        }
        out.sort_by_key(|e| e.to_bits());
        out
    }
}

/// Planner actions → a yard site commit per new substation / transformer and a line request
/// per line. `archetype` maps a yard catalog id to its site archetype.
#[must_use]
pub fn hookup_commands(
    actions: &[HookupAction],
    owner: Entity,
    owner_slot: u8,
    source: PowerLineSource,
    archetype: impl Fn(&str) -> SiteArchetype,
) -> (Vec<CommitConstructionSiteEvent>, Vec<PowerLineRequest>) {
    let mut sites = Vec::new();
    let mut lines = Vec::new();
    for a in actions {
        match a {
            HookupAction::Yard { origin_tile, kind, tiles } => sites.push(CommitConstructionSiteEvent {
                site_id: SiteId::UNASSIGNED,
                owner,
                archetype: archetype(yard_catalog(*kind)),
                origin: BuildSiteTile { x: origin_tile.x, z: origin_tile.y },
                footprint: FootprintTiles { width: tiles.x, depth: tiles.y },
                layer: LayerType::Surface,
                catalog_id: Some(yard_catalog(*kind).into()),
                placement: None,
                start_built: source == PowerLineSource::Prebuilt,
                package_revision: 0,
                recall_from: None,
                recall_reason: None,
                equipment_state: None,
            }),
            HookupAction::Line { points, voltage } => lines.push(PowerLineRequest {
                owner_slot,
                points_m: points.clone(),
                voltage: *voltage,
                source,
            }),
        }
    }
    (sites, lines)
}

/// Publish operational site footprints so the line tool and request funnel route around them.
pub fn refresh_power_line_blockers_system(
    sites: Query<(&PlannedSite, &ConstructionSite)>,
    mut blockers: ResMut<PowerLineBlockers>,
) {
    blockers.metres.clear();
    for (planned, site) in &sites {
        if site.phase == SiteConstructionPhase::Planned {
            continue;
        }
        let b = site_box_m(planned.site_id.0, planned.origin, planned.footprint);
        blockers.metres.push(PowerBlockRect::from_box(b.lo, b.hi));
    }
}

/// Frames with no new map-start site before the prebuilt layer wires them.
pub const PREBUILT_SETTLE_FRAMES: u32 = 10;

#[derive(Default)]
pub struct PrebuiltGridState {
    /// Sites that stood at map start (entered the funnel already Operational).
    map_start: HashSet<Entity>,
    quiet: u32,
    dirty: bool,
    /// Passes run per owner (a second pass finds nothing left once the first has landed).
    passes: BTreeMap<u64, u32>,
}

/// Prebuilt grid layer: once map-start sites settle, wire each owner's plants and loads. Lines
/// and yards stand built. Runs again when more map-start sites appear (its own yards included,
/// which a later pass then finds fed and in reach).
pub fn lay_prebuilt_power_grid_system(
    layers: Option<Res<PrebuiltInfrastructure>>,
    added: Query<(Entity, &ConstructionSite), Added<PlannedSite>>,
    inputs: PowerHookupInputs,
    slots: Query<&FactionSlot>,
    mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>,
    mut lines: Option<ResMut<Messages<PowerLineRequest>>>,
    mut state: Local<PrebuiltGridState>,
) {
    if !layers.is_some_and(|l| l.power) {
        return;
    }
    for (e, site) in &added {
        if site.phase == SiteConstructionPhase::Operational {
            state.map_start.insert(e);
            state.dirty = true;
            state.quiet = 0;
        }
    }
    if !state.dirty {
        return;
    }
    state.quiet += 1;
    if state.quiet < PREBUILT_SETTLE_FRAMES {
        return;
    }
    state.dirty = false;
    let tuning = inputs.tuning();
    let map_start = state.map_start.clone();
    for owner in inputs.owners(|e| map_start.contains(&e)) {
        let view = inputs.view(owner, |e| map_start.contains(&e));
        let actions = plan_power_hookup(&view, &tuning);
        *state.passes.entry(owner.to_bits()).or_default() += 1;
        if actions.is_empty() {
            continue;
        }
        let slot = slots.get(owner).map_or(0, |s| s.0);
        let (sites, reqs) = hookup_commands(&actions, owner, slot, PowerLineSource::Prebuilt, |c| inputs.archetype_of(c));
        info!(target: "power::prebuilt", owner = owner.to_bits(), yards = sites.len(), lines = reqs.len(), "prebuilt grid");
        if let Some(commits) = commits.as_deref_mut() {
            commits.write_batch(sites);
        }
        if let Some(lines) = lines.as_deref_mut() {
            lines.write_batch(reqs);
        }
    }
}

#[cfg(test)]
mod lv_load_tests {
    use super::*;

    #[test]
    fn a_transformer_counts_the_loads_its_lv_circuit_reaches() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        let edge = |from, to, voltage| UtilityGraphEdge { from, to, link_id: from * 10 + to, throughput: 0.0, voltage, owner_slot: 1 };
        let mut g = UtilityGraph::default();
        // yard node 1 -LV- 2 -LV- 3 ; 1 -MV- 9 (feeder, not the yard's circuit)
        g.power_edges = vec![edge(1, 2, VoltageClass::Low), edge(2, 3, VoltageClass::Low), edge(1, 9, VoltageClass::Medium)];
        let loads = vec![(17.5, vec![3]), (5.0, vec![2]), (40.0, vec![9]), (3.0, vec![77])];
        assert!((lv_circuit_load_mw(&g, &[1], &loads) - 22.5).abs() < 1e-4);
    }

    #[test]
    fn an_overloaded_circuit_sheds_its_biggest_load() {
        use crate::infrastructure::utility::graph::UtilityGraphEdge;
        let edge = |from, to| UtilityGraphEdge { from, to, link_id: from * 10 + to, throughput: 0.0, voltage: VoltageClass::Low, owner_slot: 1 };
        let mut g = UtilityGraph::default();
        g.power_edges = vec![edge(1, 2), edge(2, 3), edge(2, 4)];
        let loads = vec![(17.5, vec![3]), (5.0, vec![4]), (1.0, vec![2])];
        let none = HashSet::new();
        assert_eq!(lv_overload_shed_links(&g, &[vec![1]], &loads, 10.0, &none), Some(vec![23]), "the terminal's span");
        let shed: HashSet<u64> = [23].into_iter().collect();
        assert_eq!(lv_overload_shed_links(&g, &[vec![1]], &loads, 10.0, &shed), None, "with it shed, 6 MW fits");
    }
}

#[cfg(test)]
mod grid_cut_tests {
    use super::*;
    use crate::infrastructure::utility::graph::UtilityGraphEdge;

    /// Trunk 1-2 with branches 2-3 and 2-4 (link ids 12, 23, 24), plus an unrelated 1-5 spur (link 15).
    /// `reversed` flips every edge's endpoints; link ids stay the same.
    fn graph(reversed: bool) -> UtilityGraph {
        let edge = |from: u64, to: u64, link_id: u64| {
            let (from, to) = if reversed { (to, from) } else { (from, to) };
            UtilityGraphEdge { from, to, link_id, throughput: 0.0, voltage: VoltageClass::Low, owner_slot: 1 }
        };
        let mut g = UtilityGraph::default();
        g.power_edges = vec![edge(1, 2, 12), edge(2, 3, 23), edge(2, 4, 24), edge(1, 5, 15)];
        g
    }

    fn set(ids: &[u64]) -> HashSet<u64> {
        ids.iter().copied().collect()
    }

    fn cut_cases(reversed: bool, pre_open: &[u64]) {
        let g = graph(reversed);
        let base = set(pre_open);
        let with = |extra: u64| {
            let mut o = base.clone();
            o.insert(extra);
            o
        };
        let reach_23 = lv_circuit_nodes(&g, &[1], &with(23));
        let reach_12 = lv_circuit_nodes(&g, &[1], &with(12));
        // Dedicated drop cut: only node 3 is isolated, node 4 stays fed.
        assert!(!reach_23.contains(&3), "link 23 open isolates node 3");
        assert!(reach_23.contains(&4) && reach_23.contains(&2), "link 23 open keeps 2 and 4");
        assert!(reach_23.contains(&1));
        // Trunk cut: everything behind it is lost.
        assert!(!reach_12.contains(&2) && !reach_12.contains(&3) && !reach_12.contains(&4), "link 12 open isolates 2, 3 and 4");
        assert!(reach_12.contains(&1));
        // The first cut isolates a strict subset of what the trunk cut isolates.
        let lost_23: HashSet<u64> = lv_circuit_nodes(&g, &[1], &base).difference(&reach_23).copied().collect();
        let lost_12: HashSet<u64> = lv_circuit_nodes(&g, &[1], &base).difference(&reach_12).copied().collect();
        assert_eq!(lost_23, set(&[3]));
        assert!(lost_23.is_subset(&lost_12));
        assert!(lost_12.contains(&4));
    }

    #[test]
    fn grid_cut_branch_open_isolates_only_node_3() {
        cut_cases(false, &[]);
    }

    #[test]
    fn grid_cut_reversed_endpoints_match() {
        cut_cases(true, &[]);
        let fwd = lv_circuit_nodes(&graph(false), &[1], &set(&[23]));
        let rev = lv_circuit_nodes(&graph(true), &[1], &set(&[23]));
        assert_eq!(fwd, rev);
    }

    #[test]
    fn grid_cut_unrelated_preexisting_open_does_not_change_the_cut() {
        // Link 15 (1-5 spur) already open: node 5 is gone in every case, the 23/12 cuts are unchanged.
        cut_cases(false, &[15]);
        cut_cases(true, &[15]);
        let reach = lv_circuit_nodes(&graph(false), &[1], &set(&[15, 23]));
        assert_eq!(reach, set(&[1, 2, 4]));
        let reach = lv_circuit_nodes(&graph(true), &[1], &set(&[15, 12]));
        assert_eq!(reach, set(&[1]));
    }
}
