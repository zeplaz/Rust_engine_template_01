//! PG-9: power flow by source type over the utility graph — the one supply model.
//!
//! Islands are the connected parts of the conducting graph (open or tripped links removed,
//! plant / sub / xfmr yards fused by their [`PowerBus`](crate::infrastructure::PowerBus)). Each
//! island pools the available output of its plants (`PowerPlant::current_output`, MW) against the
//! demand (`ElectricalComponent::base_load`, MW) of loads whose node is energised
//! ([`PowerAttachBook::powered`], which applies the voltage rules).
//!
//! Short of supply, an island first **sheds** whole loads by priority (the lowest
//! [`FlowLoad::shed_rank`] first, ties: the newer entity first; unranked loads are never shed),
//! then rations what is left evenly. Supply is **dispatched in merit order**
//! ([`merit_rank`]): solar / wind as available, then hydro / nuclear / geothermal base load, then
//! coal / biomass, then gas / oil peaking.
//!
//! Line flows: each served load draws its MW back to the nearest *dispatched* plant along a
//! breadth-first tree rooted at those plants. Every link and every rated sub / xfmr yard on that
//! path carries it. Each element's MW is published beside its rating ([`line_rating_mw`],
//! `transfer_capacity_mva` for yards) so protection ([`super::trips`]) can trip what runs over.
//! It is a readable estimate, not an AC load flow.
//!
//! Street lamps ([`super::lamp_load`]) are a load on their grid point, not on a site. Short of supply
//! they dim and go off before anything is shed.
//!
//! Voltage ([`super::voltage`]) comes last: it says how much of its power a site can use. What a
//! weak site draws, and so supply, dispatch and line loading, stays the same.
//!
//! [`compute_power_flow_system`] is the one writer of [`PowerFlowBook`]; facility inputs,
//! electrical loads, protection, lights, render, UI and the dump read it.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::BuildingDefinitionRegistry;
use crate::economy::IndustrialSupplyChainMembership;
use crate::infrastructure::utility::PowerBusRole;
use crate::infrastructure::{
    PowerAttachBook, UtilityConnection, UtilityGraph, UtilityNetworkKind, VoltageClass,
};
use crate::strategic::PlannedSite;

use super::components::{ElectricalComponent, PowerPlant};
use super::frequency::{GovernorInputs, GovernorState, IslandFrequency, Pass};
use super::lamp_load::{LampMw, StreetLampLoads};
use super::protection::{CutLoad, GridAction};
use super::power_states::PowerPlantType;
use super::ratings::PowerRatings;
use super::voltage::{node_voltages, Feed, NodeVoltage};

/// Dispatch order: lower runs first. Variable renewables are taken as available, base load
/// follows, peaking plants fill the rest.
#[must_use]
pub fn merit_rank(kind: PowerPlantType) -> u8 {
    match kind {
        PowerPlantType::Solar | PowerPlantType::Wind => 0,
        PowerPlantType::Hydro | PowerPlantType::Nuclear | PowerPlantType::Geothermal => 1,
        PowerPlantType::Coal | PowerPlantType::Biomass => 2,
        PowerPlantType::Gas | PowerPlantType::Oil => 3,
    }
}

/// One electrically connected part of the grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IslandFlow {
    pub id: u32,
    pub frequency: IslandFrequency,
    pub node_count: usize,
    /// Available generation by source type (MW), e.g. `"Coal" -> 600.0`.
    pub supply_mw: BTreeMap<String, f32>,
    /// Generation actually dispatched by source type (MW, merit order); sums to `served_mw`.
    pub dispatch_mw: BTreeMap<String, f32>,
    /// Demand of every load attached to the island (MW), energised or not, and of its lamps as far
    /// as they are turned up.
    pub demand_mw: f32,
    /// What the plants deliver (MW), also where it arrives too weak to use.
    pub served_mw: f32,
    /// The part of `served_mw` that sites cannot use because their voltage is low.
    pub weak_mw: f32,
    /// Supplied sites below the brownout voltage, and the lowest voltage among them.
    pub low_sites: usize,
    pub lowest: Option<NodeVoltage>,
    /// Demand dropped by priority shedding (MW) and how many loads that was.
    pub shed_mw: f32,
    pub shed_loads: usize,
    pub plants: usize,
    pub loads: usize,
    /// What its street lamps draw (MW), a part of `served_mw`.
    pub lamps_mw: f32,
    /// Share of what is switched on that the plants cover (0..1).
    pub supplied: f32,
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

    /// `served / demand` over the island (1 with no demand).
    #[must_use]
    pub fn served_share(&self) -> f32 {
        if self.demand_mw <= f32::EPSILON {
            1.0
        } else {
            (self.served_mw / self.demand_mw).clamp(0.0, 1.0)
        }
    }
}

/// What a building sees of the grid this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuildingPowerState {
    /// Island of the building's node; `None` when it touches no graph node.
    pub island: Option<u32>,
    pub demand_mw: f32,
    /// What the building can use (MW): less than it gets where the voltage is low.
    pub served_mw: f32,
    /// A plant (source) rather than a load.
    pub source: bool,
    /// Sources: MW this plant is dispatched for (merit order). Loads: 0.
    pub dispatched_mw: f32,
    /// Loads: cut by protection or priority shedding, wholly or in part.
    pub shed: bool,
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

/// Loading of a rated element this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ElementLoading {
    pub mw: f32,
    /// 0 = unrated.
    pub rating_mw: f32,
}

impl ElementLoading {
    #[must_use]
    pub fn overloaded(&self) -> bool {
        self.rating_mw > f32::EPSILON && self.mw > self.rating_mw
    }
}

#[derive(Resource, Debug, Default)]
pub struct PowerFlowBook {
    /// Last fixed step, keyed by plant so island renumbering cannot transfer history.
    pub governors: HashMap<Entity, GovernorState>,
    /// Share of each load that frequency protection keeps switched off (0..1, absent = none).
    pub cuts: HashMap<Entity, f32>,
    /// What protection did this pass.
    pub actions: Vec<GridAction>,
    /// Islands that hold at least one plant or load, by id.
    pub islands: Vec<IslandFlow>,
    pub island_of_node: HashMap<u64, u32>,
    /// MW carried per power link (`UtilityGraphEdge::link_id`), all sources.
    pub link_mw: HashMap<u64, f32>,
    /// Links carrying flow, with their rating ([`line_rating_mw`]).
    pub link_loading: HashMap<u64, ElementLoading>,
    /// Sub / xfmr yards carrying flow, by owning building, with `transfer_capacity_mva`.
    pub yard_loading: HashMap<Entity, ElementLoading>,
    pub buildings: HashMap<Entity, BuildingPowerState>,
    /// Voltage at each node of a grid with a running plant, and at each load on one.
    pub node_voltage: HashMap<u64, NodeVoltage>,
    pub site_voltage: HashMap<Entity, NodeVoltage>,
    /// What street lamps draw at each node (MW).
    pub lamp_mw: BTreeMap<u64, f32>,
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
    /// Shedding priority: lower drops first; `None` is never shed.
    pub shed_rank: Option<u8>,
    /// Runs machines, which stand still when the voltage is very low.
    pub motors: bool,
}

fn finite_mw(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// A step in the conducting graph: along a line, or across a yard bus.
#[derive(Clone, Copy, Debug)]
enum Hop {
    Link(u64),
    Bus(usize),
}

struct LoadAt {
    entity: Entity,
    node: u64,
    island: u32,
    demand: f32,
    live: bool,
    rank: Option<u8>,
    motors: bool,
}

/// Pure flow pass (see module docs).
#[must_use]
pub fn compute_power_flow(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    sources: &[FlowSource],
    loads: &[FlowLoad],
) -> PowerFlowBook {
    compute_power_flow_with_ratings(utility, attach, sources, loads, &PowerRatings::default())
}

/// Pure flow pass with explicit [`PowerRatings`] (PG-18).
#[must_use]
pub fn compute_power_flow_with_ratings(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    sources: &[FlowSource],
    loads: &[FlowLoad],
    ratings: &PowerRatings,
) -> PowerFlowBook {
    solve_flow(utility, attach, sources, loads, &BTreeMap::new(), ratings, None)
}

fn solve_flow(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    sources: &[FlowSource],
    loads: &[FlowLoad],
    lamps: &BTreeMap<u64, LampMw>,
    ratings: &PowerRatings,
    dynamics: Option<(&GovernorInputs, &PowerFlowBook)>,
) -> PowerFlowBook {
    // Conducting adjacency: open links dropped; yard buses fused.
    let mut adj: HashMap<u64, Vec<(u64, Hop)>> = HashMap::new();
    let mut voltage_of: HashMap<u64, VoltageClass> = HashMap::new();
    for e in &utility.power_edges {
        if attach.blocked_links.contains(&e.link_id) || e.from == e.to {
            continue;
        }
        voltage_of.insert(e.link_id, e.voltage);
        adj.entry(e.from).or_default().push((e.to, Hop::Link(e.link_id)));
        adj.entry(e.to).or_default().push((e.from, Hop::Link(e.link_id)));
    }
    for (i, bus) in attach.buses.iter().enumerate() {
        if let Some((&first, rest)) = bus.node_ids.split_first() {
            for &n in rest {
                adj.entry(first).or_default().push((n, Hop::Bus(i)));
                adj.entry(n).or_default().push((first, Hop::Bus(i)));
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
    let mut source_at: Vec<(FlowSource, u64, u32)> = Vec::new();
    for s in sources {
        let node = attach.attach.get(&s.entity).and_then(|ids| ids.first().copied());
        let island = node.and_then(|n| book.island_of_node.get(&n).copied());
        book.buildings.insert(
            s.entity,
            BuildingPowerState { island, source: true, ..Default::default() },
        );
        let (Some(node), Some(id)) = (node, island) else {
            continue;
        };
        island_entry(&mut islands, id);
        let isl = islands.get_mut(&id).expect("inserted");
        isl.plants += 1;
        *isl.supply_mw.entry(format!("{:?}", s.kind)).or_insert(0.0) += finite_mw(s.available_mw);
        source_at.push((*s, node, id));
    }

    // Loads: prefer an energised attached node.
    let mut load_at: Vec<LoadAt> = Vec::new();
    for l in loads {
        let ids = attach.attach.get(&l.entity);
        let node = ids.and_then(|ids| {
            ids.iter().copied().find(|n| attach.powered.contains(n)).or_else(|| ids.first().copied())
        });
        let demand = finite_mw(l.demand_mw);
        let island = node.and_then(|n| book.island_of_node.get(&n).copied());
        book.buildings.insert(
            l.entity,
            BuildingPowerState { island, demand_mw: demand, ..Default::default() },
        );
        let (Some(node), Some(id)) = (node, island) else {
            continue;
        };
        island_entry(&mut islands, id);
        let isl = islands.get_mut(&id).expect("inserted");
        isl.loads += 1;
        isl.demand_mw += demand;
        load_at.push(LoadAt {
            entity: l.entity,
            node,
            island: id,
            demand,
            live: attach.powered.contains(&node),
            rank: l.shed_rank,
            motors: l.motors,
        });
    }

    // Lamps burn on live islands only.
    let lamp_at: Vec<(u64, u32, LampMw)> = lamps
        .iter()
        .filter(|(node, _)| attach.powered.contains(*node))
        .filter_map(|(node, mw)| Some((*node, *book.island_of_node.get(node)?, *mw)))
        .filter(|(_, island, _)| islands.contains_key(island))
        .collect();

    // The governor and the delivery pass must use the same merit order.
    source_at.sort_by_key(|(s, _, _)| (merit_rank(s.kind), s.entity.to_bits()));
    // Per island: shed by rank until supply covers live demand, then ration the rest.
    let mut cuts: HashMap<Entity, f32> = HashMap::new();
    let mut share: HashMap<u32, f32> = HashMap::new();
    for isl in islands.values_mut() {
        let supply = isl.supply_total_mw();
        let mut live: Vec<&LoadAt> =
            load_at.iter().filter(|l| l.island == isl.id && l.live && l.demand > 0.0).collect();
        // Cutting order: lowest rank first, unranked last, the newer building first.
        live.sort_by_key(|l| (l.rank.is_none(), l.rank, std::cmp::Reverse(l.entity.index().index())));
        let mut lamps = LampMw::default();
        lamp_at.iter().filter(|(_, island, _)| *island == isl.id).for_each(|(.., mw)| lamps.add(*mw));
        let mut demand: f32 = live.iter().map(|l| l.demand).sum::<f32>() + lamps.drawn(1.0);
        if demand > supply && dynamics.is_none() && lamps.plain > 0.0 {
            let on = (1.0 - (demand - supply) / lamps.plain).max(0.0);
            isl.frequency.lamps_on = on;
            demand -= lamps.plain * (1.0 - on);
        }
        // The dynamic grid cuts by frequency instead, see `protection`.
        if demand > supply && dynamics.is_none() {
            for l in live.iter().filter(|l| l.rank.is_some()) {
                if demand <= supply {
                    break;
                }
                cuts.insert(l.entity, 1.0);
                demand -= l.demand;
            }
        }
        let generation = if let Some((inputs, previous)) = dynamics {
            let mut loads: Vec<CutLoad> = live
                .iter()
                .map(|l| CutLoad {
                    entity: l.entity,
                    demand: l.demand,
                    ranked: l.rank.is_some(),
                    cut: inputs.cut_before(l.entity, &previous.cuts),
                })
                .collect();
            let pass = Pass { previous: &previous.governors, next: &mut book.governors, actions: &mut book.actions, lamps };
            isl.frequency = inputs.advance(isl.id, &mut loads, &mut source_at, pass);
            demand = super::protection::drawn_mw(&loads) + lamps.drawn(isl.frequency.lamps_on);
            book.cuts.extend(loads.iter().filter(|l| l.cut > 0.0).map(|l| (l.entity, l.cut)));
            cuts.extend(loads.iter().map(|l| (l.entity, l.cut)));
            isl.frequency.generation_mw
        } else {
            isl.frequency.generation_mw = supply.min(demand.max(0.0));
            isl.frequency.reserve_mw = supply - isl.frequency.generation_mw;
            supply
        };
        let s = if demand <= f32::EPSILON { 0.0 } else { (generation / demand).min(1.0) };
        isl.supplied = if demand <= f32::EPSILON { 1.0 } else { s };
        share.insert(isl.id, s);
    }

    // Served MW per load.
    for l in &load_at {
        let cut = cuts.get(&l.entity).copied().unwrap_or(0.0);
        let served = if l.live {
            l.demand * (1.0 - cut) * share.get(&l.island).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        if let Some(b) = book.buildings.get_mut(&l.entity) {
            b.served_mw = served;
            b.shed = cut > 0.0;
        }
        if let Some(isl) = islands.get_mut(&l.island) {
            isl.served_mw += served;
            isl.shed_mw += l.demand * cut;
            isl.shed_loads += usize::from(cut > 0.0);
        }
    }

    for (node, id, mw) in &lamp_at {
        let isl = islands.get_mut(id).expect("lamps on a listed island");
        let asked = mw.drawn(isl.frequency.lamps_on);
        let drawn = asked * isl.supplied;
        isl.demand_mw += asked;
        isl.served_mw += drawn;
        isl.lamps_mw += drawn;
        book.lamp_mw.insert(*node, drawn);
    }

    // Merit-order dispatch of each island's served MW.
    let mut remaining: HashMap<u32, f32> = islands.values().map(|i| (i.id, i.served_mw)).collect();
    let mut roots: Vec<u64> = Vec::new();
    for (s, node, id) in &source_at {
        let left = remaining.entry(*id).or_insert(0.0);
        let take = finite_mw(s.available_mw).min(*left);
        *left -= take;
        if let Some(b) = book.buildings.get_mut(&s.entity) {
            b.dispatched_mw = take;
        }
        if take > 0.0 {
            let isl = islands.get_mut(id).expect("source island");
            *isl.dispatch_mw.entry(format!("{:?}", s.kind)).or_insert(0.0) += take;
            roots.push(*node);
        }
    }

    // Breadth-first tree from the dispatched plants, then draw served MW back along it.
    let mut parent: HashMap<u64, (u64, Hop)> = HashMap::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut queue: VecDeque<u64> = VecDeque::new();
    for &n in &roots {
        if seen.insert(n) {
            queue.push_back(n);
        }
    }
    while let Some(n) = queue.pop_front() {
        for &(m, hop) in adj.get(&n).into_iter().flatten() {
            if seen.insert(m) {
                parent.insert(m, (n, hop));
                queue.push_back(m);
            }
        }
    }
    let mut bus_mw: HashMap<usize, f32> = HashMap::new();
    let at_sites = load_at.iter().map(|l| (l.node, book.buildings.get(&l.entity).map_or(0.0, |b| b.served_mw)));
    let at_lamps = book.lamp_mw.iter().map(|(node, mw)| (*node, *mw));
    let draws: Vec<(u64, f32)> = at_sites.chain(at_lamps).filter(|(_, mw)| *mw > 0.0).collect();
    for (node, served) in draws {
        let mut at = node;
        let mut last_bus = None;
        while let Some(&(up, hop)) = parent.get(&at) {
            match hop {
                Hop::Link(link) => *book.link_mw.entry(link).or_insert(0.0) += served,
                Hop::Bus(i) if last_bus != Some(i) => {
                    *bus_mw.entry(i).or_insert(0.0) += served;
                    last_bus = Some(i);
                }
                Hop::Bus(_) => {}
            }
            at = up;
        }
    }
    book.link_loading = book
        .link_mw
        .iter()
        .map(|(&link, &mw)| {
            let rating = voltage_of.get(&link).map_or(0.0, |v| ratings.line_mw(*v));
            (link, ElementLoading { mw, rating_mw: rating })
        })
        .collect();
    for (i, mw) in bus_mw {
        let bus = &attach.buses[i];
        if let (PowerBusRole::Bridge, Some(owner)) = (bus.role, bus.owner) {
            book.yard_loading.insert(owner, ElementLoading { mw, rating_mw: bus.rating_mw });
        }
    }
    deliver_at_voltage(&mut book, &mut islands, &source_at, &load_at, utility, attach, ratings);
    book.islands = islands.into_values().collect();
    book
}

/// Publish the voltages and take off what low voltage makes useless.
fn deliver_at_voltage(
    book: &mut PowerFlowBook,
    islands: &mut BTreeMap<u32, IslandFlow>,
    source_at: &[(FlowSource, u64, u32)],
    load_at: &[LoadAt],
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    ratings: &PowerRatings,
) {
    let of = |e: &Entity| book.buildings.get(e).copied().unwrap_or_default();
    let makes = source_at.iter().map(|(s, node, _)| Feed { node: *node, makes_mw: of(&s.entity).dispatched_mw, draws_mw: 0.0 });
    let draws = load_at.iter().map(|l| Feed { node: l.node, makes_mw: 0.0, draws_mw: of(&l.entity).served_mw });
    let lamps = book.lamp_mw.iter().map(|(node, mw)| Feed { node: *node, makes_mw: 0.0, draws_mw: *mw });
    let feeds: Vec<Feed> = makes.chain(draws).chain(lamps).collect();
    book.node_voltage = node_voltages(utility, attach, &ratings.voltage, &feeds);
    for l in load_at.iter().filter(|l| l.live) {
        let (Some(&volts), Some(b)) = (book.node_voltage.get(&l.node), book.buildings.get_mut(&l.entity)) else {
            continue;
        };
        book.site_voltage.insert(l.entity, volts);
        let supplied = b.served_mw;
        b.served_mw = supplied * ratings.voltage.service(volts.share, l.motors);
        let Some(isl) = islands.get_mut(&l.island).filter(|_| supplied > 0.0) else { continue };
        isl.weak_mw += supplied - b.served_mw;
        if volts.share < ratings.voltage.brownout {
            isl.low_sites += 1;
            if isl.lowest.is_none_or(|low| volts.share < low.share) {
                isl.lowest = Some(volts);
            }
        }
    }
}

/// Sites whose work is done by machines.
fn runs_motors(planned: Option<&PlannedSite>, membership: Option<&IndustrialSupplyChainMembership>) -> bool {
    use crate::strategic::SiteArchetype::{Factory, FuelDepot, WaterPlant};
    membership.is_some() || planned.is_some_and(|site| matches!(site.archetype, Factory | FuelDepot | WaterPlant))
}

/// The published grid (one domain: power utility).
#[derive(SystemParam)]
pub struct PublishedGrid<'w> {
    utility: Option<Res<'w, UtilityGraph>>,
    attach: Option<Res<'w, PowerAttachBook>>,
}

/// Rebuild [`PowerFlowBook`] from plants, loads and the published attachment.
#[allow(clippy::type_complexity)]
pub fn compute_power_flow_system(
    grid: PublishedGrid,
    lamps: Option<Res<StreetLampLoads>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    ratings: Option<Res<PowerRatings>>,
    plants: Query<(Entity, &PowerPlant)>,
    loads: Query<
        (
            Entity,
            &ElectricalComponent,
            &UtilityConnection,
            Option<&PlannedSite>,
            Option<&IndustrialSupplyChainMembership>,
        ),
        Without<PowerPlant>,
    >,
    mut book: ResMut<PowerFlowBook>,
    governors: Option<Res<GovernorInputs>>,
) {
    let (Some(utility), Some(attach)) = (grid.utility, grid.attach) else {
        *book = PowerFlowBook::default();
        return;
    };
    let ratings = ratings
        .as_deref()
        .cloned()
        .unwrap_or_else(PowerRatings::default);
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
        .filter(|(_, _, c, _, _)| c.kind == UtilityNetworkKind::Power)
        .map(|(entity, e, _, planned, membership)| FlowLoad {
            entity,
            demand_mw: e.base_load,
            shed_rank: registry.as_deref().and_then(|r| {
                super::systems::resolve_overload_shed_rank(r, planned, membership)
            }),
            motors: runs_motors(planned, membership),
        })
        .collect();
    let dark = BTreeMap::new();
    let lamps = lamps.as_deref().map_or(&dark, |l| &l.burning);
    *book = solve_flow(
        &utility, &attach, &sources, &demand, lamps, &ratings,
        governors.as_deref().map(|inputs| (inputs, &*book)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::utility::{powered_utility_node_ids_with_buses, PowerBus, PowerBusRole};
    use crate::infrastructure::{PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass};
    use crate::entities::production::power::line_rating_mw;

    fn line(id: u64, a: &str, b: &str) -> (UtilityLink, PowerLine) {
        (
            UtilityLink { id, head: a.into(), tail: b.into(), utility_type: "power".into() },
            PowerLine { link_id: id, voltage: VoltageClass::Medium, owner_slot: 0 },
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
            PowerBus::new(PowerBusRole::Plant, vec![id(&g, "pwr_0_0")]),
            PowerBus::new(PowerBusRole::Plant, vec![id(&g, "pwr_30_0")]),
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
            FlowLoad { entity: e[2], demand_mw: 150.0, shed_rank: None, motors: false },
            FlowLoad { entity: e[3], demand_mw: 150.0, shed_rank: None, motors: false },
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

    #[test]
    fn short_island_sheds_by_rank_then_rations() {
        let (g, attach, e) = setup(&[]);
        // 400 MW of plants against 500 MW of demand on one island.
        let sources = [
            FlowSource { entity: e[0], kind: PowerPlantType::Coal, available_mw: 300.0 },
            FlowSource { entity: e[1], kind: PowerPlantType::Wind, available_mw: 100.0 },
        ];
        let loads = [
            FlowLoad { entity: e[2], demand_mw: 150.0, shed_rank: Some(0), motors: false },
            FlowLoad { entity: e[3], demand_mw: 350.0, shed_rank: None, motors: false },
        ];
        let book = compute_power_flow(&g, &attach, &sources, &loads);
        let a = book.building(e[2]).unwrap();
        assert!(a.shed && a.served_mw == 0.0, "the ranked load drops first");
        assert_eq!(book.building(e[3]).unwrap().served_mw, 350.0, "the rest fits after shedding");
        assert_eq!((book.islands[0].shed_loads, book.islands[0].shed_mw), (1, 150.0));

        // Unranked loads are never shed: two of them share what there is.
        let loads = [
            FlowLoad { entity: e[2], demand_mw: 300.0, shed_rank: None, motors: false },
            FlowLoad { entity: e[3], demand_mw: 500.0, shed_rank: None, motors: false },
        ];
        let book = compute_power_flow(&g, &attach, &sources, &loads);
        assert!((book.building(e[2]).unwrap().served_ratio() - 0.5).abs() < 1e-6);
        assert!((book.building(e[3]).unwrap().served_ratio() - 0.5).abs() < 1e-6);
        assert_eq!(book.islands[0].shed_loads, 0);
    }

    #[test]
    fn lamps_load_the_grid_and_go_dark_before_a_building_is_shed() {
        let (g, attach, e) = setup(&[]);
        let sources = [FlowSource { entity: e[0], kind: PowerPlantType::Coal, available_mw: 300.0 }];
        let lamps = |plain, protected| BTreeMap::from([(id(&g, "pwr_10_10"), LampMw { plain, protected })]);
        let run = |demand_mw: f32, lamps: BTreeMap<u64, LampMw>| {
            let loads = [FlowLoad { entity: e[2], demand_mw, shed_rank: Some(0), motors: false }];
            let book = solve_flow(&g, &attach, &sources, &loads, &lamps, &PowerRatings::default(), None);
            (book.islands[0].clone(), book.building(e[2]).unwrap().served_mw, book.link_mw.get(&3).copied().unwrap_or(0.0))
        };
        let (isl, _, line) = run(200.0, lamps(20.0, 0.0));
        assert_eq!((isl.lamps_mw, isl.served_mw, line), (20.0, 220.0, 20.0));
        let (isl, homes, _) = run(290.0, lamps(20.0, 0.0));
        assert!((isl.frequency.lamps_on - 0.5).abs() < 1e-4 && (homes - 290.0).abs() < 1e-2);
        assert!(isl.served_share() > 0.999, "dimmed lamps are no shortage");
        let (isl, homes, _) = run(300.0, lamps(20.0, 0.0));
        assert!(isl.lamps_mw < 1e-3 && (homes - 300.0).abs() < 1e-2);
        let (isl, homes, _) = run(290.0, lamps(0.0, 20.0));
        assert_eq!((isl.lamps_mw, homes), (20.0, 0.0), "the player put these lamps first");
    }

    #[test]
    fn merit_order_takes_wind_first_and_leaves_coal_spare() {
        let (g, attach, e) = setup(&[]);
        let sources = [
            FlowSource { entity: e[0], kind: PowerPlantType::Coal, available_mw: 300.0 },
            FlowSource { entity: e[1], kind: PowerPlantType::Wind, available_mw: 100.0 },
        ];
        let loads = [FlowLoad { entity: e[2], demand_mw: 120.0, shed_rank: None, motors: false }];
        let book = compute_power_flow(&g, &attach, &sources, &loads);
        let isl = &book.islands[0];
        assert_eq!(isl.dispatch_mw["Wind"], 100.0);
        assert_eq!(isl.dispatch_mw["Coal"], 20.0);
        assert_eq!(book.building(e[1]).unwrap().dispatched_mw, 100.0);
        assert_eq!(book.building(e[0]).unwrap().dispatched_mw, 20.0);
        assert!(merit_rank(PowerPlantType::Nuclear) < merit_rank(PowerPlantType::Gas));
        assert!(merit_rank(PowerPlantType::Solar) < merit_rank(PowerPlantType::Hydro));
    }

    #[test]
    fn rated_yard_and_lines_publish_their_loading() {
        let (g, mut attach, e) = setup(&[]);
        // Town B's node n3 joins n1 through a rated yard (bus over n1 + n3, link 3 open).
        let yard = Entity::from_bits(99);
        attach.blocked_links.insert(3);
        attach.buses.push(
            PowerBus::new(PowerBusRole::Bridge, vec![id(&g, "pwr_10_0"), id(&g, "pwr_10_10")])
                .owned(yard, 100.0),
        );
        attach.powered = powered_utility_node_ids_with_buses(&g, &attach.blocked_links, &attach.buses);
        let sources = [FlowSource { entity: e[0], kind: PowerPlantType::Coal, available_mw: 300.0 }];
        let loads = [FlowLoad { entity: e[3], demand_mw: 110.0, shed_rank: None, motors: false }];
        let book = compute_power_flow(&g, &attach, &sources, &loads);
        let y = book.yard_loading[&yard];
        assert_eq!((y.mw, y.rating_mw), (110.0, 100.0));
        assert!(y.overloaded());
        let l1 = book.link_loading[&1];
        assert_eq!((l1.mw, l1.rating_mw), (110.0, line_rating_mw(VoltageClass::Medium)));
        assert!(!l1.overloaded());
    }
}

