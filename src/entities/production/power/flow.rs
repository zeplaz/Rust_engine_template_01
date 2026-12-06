//! PG-9: power flow by source type over the utility graph.
//!
//! Islands are the connected parts of the conducting graph (open links removed, plant / sub /
//! xfmr yards fused by their [`PowerBus`](crate::infrastructure::PowerBus)). Each island pools
//! the available output of its plants (`PowerPlant::current_output`, MW) and serves the
//! demand (`ElectricalComponent::current_load`, MW) of loads whose node is energised
//! ([`PowerAttachBook::powered`], which applies the voltage rules). Short of supply, every
//! load on the island gets the same served share.
//!
//! Line flows: each served load draws its MW back to the nearest plant along a breadth-first
//! tree rooted at the island's plants, and every island line carries the island's source mix
//! (proportional sharing). It is a readable estimate, not an AC load flow.
//!
//! [`compute_power_flow_system`] is the one writer of [`PowerFlowBook`]; render / UI / dump
//! read it (e.g. stand-in building lights read [`PowerFlowBook::building`]).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use bevy::prelude::*;

use crate::infrastructure::{
    PowerAttachBook, UtilityConnection, UtilityGraph, UtilityNetworkKind,
};

use super::components::{ElectricalComponent, PowerPlant};
use super::power_states::PowerPlantType;

/// One electrically connected part of the grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IslandFlow {
    pub id: u32,
    pub node_count: usize,
    /// Available generation by source type (MW), e.g. `"Coal" -> 600.0`.
    pub supply_mw: BTreeMap<String, f32>,
    /// Demand of every load attached to the island (MW), energised or not.
    pub demand_mw: f32,
    pub served_mw: f32,
    pub plants: usize,
    pub loads: usize,
}

impl IslandFlow {
    #[must_use]
    pub fn supply_total_mw(&self) -> f32 {
        self.supply_mw.values().sum()
    }

    /// Share of each source type in the island's available generation (sums to 1, or empty).
    #[must_use]
    pub fn mix(&self) -> BTreeMap<String, f32> {
        let total = self.supply_total_mw();
        if total <= f32::EPSILON {
            return BTreeMap::new();
        }
        self.supply_mw.iter().map(|(k, v)| (k.clone(), v / total)).collect()
    }
}

/// What a building sees of the grid this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuildingPowerState {
    /// Island of the building's node; `None` when it touches no graph node.
    pub island: Option<u32>,
    pub demand_mw: f32,
    pub served_mw: f32,
    /// A plant (source) rather than a load.
    pub source: bool,
}

impl BuildingPowerState {
    /// 0..1 — 1 when fully supplied (sources report 1 while on an island).
    #[must_use]
    pub fn served_ratio(&self) -> f32 {
        if self.source {
            return if self.island.is_some() { 1.0 } else { 0.0 };
        }
        if self.demand_mw <= f32::EPSILON {
            return if self.island.is_some() { 1.0 } else { 0.0 };
        }
        (self.served_mw / self.demand_mw).clamp(0.0, 1.0)
    }
}

#[derive(Resource, Debug, Default)]
pub struct PowerFlowBook {
    /// Islands that hold at least one plant or load, by id.
    pub islands: Vec<IslandFlow>,
    pub island_of_node: HashMap<u64, u32>,
    /// MW carried per power link (`UtilityGraphEdge::link_id`), all sources.
    pub link_mw: HashMap<u64, f32>,
    pub buildings: HashMap<Entity, BuildingPowerState>,
}

impl PowerFlowBook {
    #[must_use]
    pub fn building(&self, entity: Entity) -> Option<&BuildingPowerState> {
        self.buildings.get(&entity)
    }

    #[must_use]
    pub fn island(&self, id: u32) -> Option<&IslandFlow> {
        self.islands.iter().find(|i| i.id == id)
    }
}

/// A plant feeding the grid this pass.
#[derive(Clone, Copy, Debug)]
pub struct FlowSource {
    pub entity: Entity,
    pub kind: PowerPlantType,
    pub available_mw: f32,
}

/// A consumer drawing from the grid this pass.
#[derive(Clone, Copy, Debug)]
pub struct FlowLoad {
    pub entity: Entity,
    pub demand_mw: f32,
}

fn finite_mw(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Pure flow pass (see module docs).
#[must_use]
pub fn compute_power_flow(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    sources: &[FlowSource],
    loads: &[FlowLoad],
) -> PowerFlowBook {
    // Conducting adjacency: open links dropped; yard buses fused (link None).
    let mut adj: HashMap<u64, Vec<(u64, Option<u64>)>> = HashMap::new();
    for e in &utility.power_edges {
        if attach.blocked_links.contains(&e.link_id) || e.from == e.to {
            continue;
        }
        adj.entry(e.from).or_default().push((e.to, Some(e.link_id)));
        adj.entry(e.to).or_default().push((e.from, Some(e.link_id)));
    }
    for bus in &attach.buses {
        if let Some((&first, rest)) = bus.node_ids.split_first() {
            for &n in rest {
                adj.entry(first).or_default().push((n, None));
                adj.entry(n).or_default().push((first, None));
            }
        }
    }

    // Islands in graph node order (stable ids).
    let mut island_of_node: HashMap<u64, u32> = HashMap::new();
    let mut island_size: Vec<usize> = Vec::new();
    for node in &utility.nodes {
        if island_of_node.contains_key(&node.id) {
            continue;
        }
        let id = island_size.len() as u32;
        let mut size = 0;
        let mut queue = VecDeque::from([node.id]);
        island_of_node.insert(node.id, id);
        while let Some(n) = queue.pop_front() {
            size += 1;
            for &(m, _) in adj.get(&n).into_iter().flatten() {
                if let std::collections::hash_map::Entry::Vacant(v) = island_of_node.entry(m) {
                    v.insert(id);
                    queue.push_back(m);
                }
            }
        }
        island_size.push(size);
    }

    let mut book = PowerFlowBook { island_of_node, ..Default::default() };
    let mut islands: BTreeMap<u32, IslandFlow> = BTreeMap::new();
    let island_entry = |islands: &mut BTreeMap<u32, IslandFlow>, id: u32| {
        islands.entry(id).or_insert_with(|| IslandFlow {
            id,
            node_count: island_size[id as usize],
            ..Default::default()
        });
    };

    // Sources: their yard's first node.
    let mut roots: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    for s in sources {
        let node = attach.attach.get(&s.entity).and_then(|ids| ids.first().copied());
        let island = node.and_then(|n| book.island_of_node.get(&n).copied());
        book.buildings.insert(
            s.entity,
            BuildingPowerState { island, demand_mw: 0.0, served_mw: 0.0, source: true },
        );
        let (Some(node), Some(id)) = (node, island) else {
            continue;
        };
        island_entry(&mut islands, id);
        let isl = islands.get_mut(&id).expect("inserted");
        isl.plants += 1;
        *isl.supply_mw.entry(format!("{:?}", s.kind)).or_insert(0.0) += finite_mw(s.available_mw);
        roots.entry(id).or_default().push(node);
    }

    // Loads: prefer an energised attached node.
    let mut load_nodes: Vec<(Entity, u64, u32, f32, bool)> = Vec::new();
    for l in loads {
        let ids = attach.attach.get(&l.entity);
        let node = ids.and_then(|ids| {
            ids.iter().copied().find(|n| attach.powered.contains(n)).or_else(|| ids.first().copied())
        });
        let demand = finite_mw(l.demand_mw);
        let island = node.and_then(|n| book.island_of_node.get(&n).copied());
        book.buildings.insert(
            l.entity,
            BuildingPowerState { island, demand_mw: demand, served_mw: 0.0, source: false },
        );
        let (Some(node), Some(id)) = (node, island) else {
            continue;
        };
        island_entry(&mut islands, id);
        let isl = islands.get_mut(&id).expect("inserted");
        isl.loads += 1;
        isl.demand_mw += demand;
        load_nodes.push((l.entity, node, id, demand, attach.powered.contains(&node)));
    }

    // Served share per island: supply over energised demand.
    let mut live_demand: HashMap<u32, f32> = HashMap::new();
    for &(_, _, id, demand, live) in &load_nodes {
        if live {
            *live_demand.entry(id).or_insert(0.0) += demand;
        }
    }
    let share: HashMap<u32, f32> = islands
        .values()
        .map(|i| {
            let d = live_demand.get(&i.id).copied().unwrap_or(0.0);
            let s = if d <= f32::EPSILON { 0.0 } else { (i.supply_total_mw() / d).min(1.0) };
            (i.id, s)
        })
        .collect();

    // Breadth-first tree from each island's plants, then draw served MW back along it.
    let mut parent: HashMap<u64, (u64, Option<u64>)> = HashMap::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut queue: VecDeque<u64> = VecDeque::new();
    for nodes in roots.values() {
        for &n in nodes {
            if seen.insert(n) {
                queue.push_back(n);
            }
        }
    }
    while let Some(n) = queue.pop_front() {
        for &(m, link) in adj.get(&n).into_iter().flatten() {
            if seen.insert(m) {
                parent.insert(m, (n, link));
                queue.push_back(m);
            }
        }
    }
    for &(entity, node, id, demand, live) in &load_nodes {
        let served = if live { demand * share.get(&id).copied().unwrap_or(0.0) } else { 0.0 };
        if let Some(b) = book.buildings.get_mut(&entity) {
            b.served_mw = served;
        }
        if let Some(isl) = islands.get_mut(&id) {
            isl.served_mw += served;
        }
        if served <= 0.0 {
            continue;
        }
        let mut at = node;
        while let Some(&(up, link)) = parent.get(&at) {
            if let Some(link) = link {
                *book.link_mw.entry(link).or_insert(0.0) += served;
            }
            at = up;
        }
    }
    book.islands = islands.into_values().collect();
    book
}

/// Rebuild [`PowerFlowBook`] from plants, loads and the published attachment.
pub fn compute_power_flow_system(
    utility: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    plants: Query<(Entity, &PowerPlant)>,
    loads: Query<(Entity, &ElectricalComponent, &UtilityConnection), Without<PowerPlant>>,
    mut book: ResMut<PowerFlowBook>,
) {
    let (Some(utility), Some(attach)) = (utility, attach) else {
        *book = PowerFlowBook::default();
        return;
    };
    let sources: Vec<FlowSource> = plants
        .iter()
        .map(|(entity, p)| FlowSource {
            entity,
            kind: p.plant_type,
            available_mw: p.current_output,
        })
        .collect();
    let demand: Vec<FlowLoad> = loads
        .iter()
        .filter(|(_, _, c)| c.kind == UtilityNetworkKind::Power)
        .map(|(entity, e, _)| FlowLoad { entity, demand_mw: e.current_load })
        .collect();
    *book = compute_power_flow(&utility, &attach, &sources, &demand);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::utility::{powered_utility_node_ids_with_buses, PowerBus, PowerBusRole};
    use crate::infrastructure::{PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass};

    fn line(id: u64, a: &str, b: &str) -> (UtilityLink, PowerLine) {
        (
            UtilityLink { id, head: a.into(), tail: b.into(), utility_type: "power".into() },
            PowerLine { link_id: id, voltage: VoltageClass::Medium },
        )
    }

    /// coal — n1 — n2 (town A) and n1 — n3 (town B); wind on its own spur into n2.
    fn graph() -> UtilityGraph {
        let lines = [
            line(1, "pwr_0_0", "pwr_10_0"),
            line(2, "pwr_10_0", "pwr_20_0"),
            line(3, "pwr_10_0", "pwr_10_10"),
            line(4, "pwr_30_0", "pwr_20_0"),
        ];
        hydrate_utility_graph_from_snapshot(&UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "pwr_0_0".into(),
                "pwr_10_0".into(),
                "pwr_20_0".into(),
                "pwr_10_10".into(),
                "pwr_30_0".into(),
            ],
            edges: lines.iter().map(|l| l.0.clone()).collect(),
            power_lines: lines.iter().map(|l| l.1.clone()).collect(),
            water_pipes: vec![],
        })
    }

    fn id(g: &UtilityGraph, k: &str) -> u64 {
        g.nodes.iter().find(|n| n.key == k).unwrap().id
    }

    fn setup(blocked: &[u64]) -> (UtilityGraph, PowerAttachBook, [Entity; 4]) {
        let g = graph();
        let [coal, wind, town_a, town_b] =
            [Entity::from_bits(10), Entity::from_bits(11), Entity::from_bits(12), Entity::from_bits(13)];
        let mut attach = PowerAttachBook::default();
        attach.attach.insert(coal, vec![id(&g, "pwr_0_0")]);
        attach.attach.insert(wind, vec![id(&g, "pwr_30_0")]);
        attach.attach.insert(town_a, vec![id(&g, "pwr_20_0")]);
        attach.attach.insert(town_b, vec![id(&g, "pwr_10_10")]);
        attach.buses = vec![
            PowerBus { role: PowerBusRole::Plant, node_ids: vec![id(&g, "pwr_0_0")] },
            PowerBus { role: PowerBusRole::Plant, node_ids: vec![id(&g, "pwr_30_0")] },
        ];
        attach.blocked_links = blocked.iter().copied().collect();
        attach.powered = powered_utility_node_ids_with_buses(
            &g,
            &attach.blocked_links,
            &attach.buses,
        );
        (g, attach, [coal, wind, town_a, town_b])
    }

    fn run(blocked: &[u64]) -> (PowerFlowBook, [Entity; 4]) {
        let (g, attach, e) = setup(blocked);
        let sources = [
            FlowSource { entity: e[0], kind: PowerPlantType::Coal, available_mw: 300.0 },
            FlowSource { entity: e[1], kind: PowerPlantType::Wind, available_mw: 100.0 },
        ];
        let loads = [
            FlowLoad { entity: e[2], demand_mw: 150.0 },
            FlowLoad { entity: e[3], demand_mw: 150.0 },
        ];
        (compute_power_flow(&g, &attach, &sources, &loads), e)
    }

    #[test]
    fn one_island_pools_sources_and_serves_all() {
        let (book, e) = run(&[]);
        assert_eq!(book.islands.len(), 1);
        let isl = &book.islands[0];
        assert_eq!(isl.supply_mw["Coal"], 300.0);
        assert_eq!(isl.supply_mw["Wind"], 100.0);
        assert!((isl.mix()["Coal"] - 0.75).abs() < 1e-6);
        assert_eq!(isl.served_mw, 300.0);
        assert_eq!(book.building(e[3]).unwrap().served_ratio(), 1.0);
        // Town B (150) draws through link 3 and 1 from coal; town A's nearest plant is wind (link 4).
        assert_eq!(book.link_mw[&3], 150.0);
        assert_eq!(book.link_mw[&1], 150.0);
        assert_eq!(book.link_mw[&4], 150.0);
        assert!(!book.link_mw.contains_key(&2));
    }

    #[test]
    fn cutting_a_line_islands_the_wind_spur_and_rations_it() {
        // Link 2 open: {coal, town B} and {wind, town A}. Wind 100 < town A 150.
        let (book, e) = run(&[2]);
        assert_eq!(book.islands.len(), 2);
        let a = book.building(e[2]).unwrap();
        let b = book.building(e[3]).unwrap();
        assert_ne!(a.island, b.island);
        assert!((a.served_ratio() - 100.0 / 150.0).abs() < 1e-6);
        assert_eq!(b.served_ratio(), 1.0);
        let wind_island = book.island(a.island.unwrap()).unwrap();
        assert_eq!(wind_island.supply_mw.keys().collect::<Vec<_>>(), ["Wind"]);
    }

    #[test]
    fn dead_island_without_a_plant_serves_nothing() {
        let (book, e) = run(&[3]);
        let b = book.building(e[3]).unwrap();
        assert!(b.island.is_some());
        assert_eq!(b.served_mw, 0.0);
        let isl = book.island(b.island.unwrap()).unwrap();
        assert_eq!((isl.plants, isl.loads, isl.demand_mw), (0, 1, 150.0));
    }
}
