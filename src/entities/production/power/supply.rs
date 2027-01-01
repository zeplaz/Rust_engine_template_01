//! LIGHT-LOAD: the state of the supply, as lamps, windows and signs show it.
//!
//! One [`IslandSupply`] per live island: how much its street lamps get, how steady it is and when it
//! last split or merged. An island is named by its lowest node id, as island numbers change. A node
//! also has its voltage, and the time it came back after an outage. Derived from [`PowerFlowBook`];
//! nothing here reaches the simulation again, and how it looks is up to the views.
//! Numbers: `supply.ron`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::Deserialize;

use super::flow::{IslandFlow, PowerFlowBook};
use crate::infrastructure::{PowerAttachBook, UtilityGraph};
use crate::systems::sim_control::SimStepClock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tuning {
    hz_calm: f32,
    hz_worst: f32,
    load_calm: f32,
    load_worst: f32,
    jump_gain: f32,
    jump_fade_s: f32,
    back_s: f32,
}

static TUNING: LazyLock<Tuning> =
    LazyLock::new(|| ron::from_str(include_str!("supply.ron")).expect("valid grid supply tuning"));

/// [`NodeSupply::volts`] of the rated voltage: steps of a twentieth.
pub const RATED_VOLTS: u8 = 20;
/// A voltage must move this many steps before its step changes, so none flips back and forth.
const VOLT_HOLD: f32 = 0.75;

/// Supply at a live grid node or building.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeSupply {
    /// Its island, by lowest node id.
    pub feed: u64,
    /// Voltage in steps of [`RATED_VOLTS`].
    pub volts: u8,
    /// Number of the event that brought its power back; 0 when that is long ago.
    pub back: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IslandSupply {
    /// Share of their power that plain street lamps get (0..1), and protected ones.
    pub lamps: f32,
    pub protected: f32,
    /// 0 steady .. 1 as unsteady as it gets.
    pub unsteady: f32,
    /// Number of the last split or merge; 0 = none yet.
    pub event: u32,
    /// Supplied share a step ago, and how much it has jumped of late.
    pub(crate) supplied: f32,
    pub(crate) jumps: f32,
}

/// Sole writer: [`publish_grid_supply`]. A node or building that is not listed has no power.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct GridSupplyBook {
    pub islands: BTreeMap<u64, IslandSupply>,
    pub nodes: HashMap<u64, NodeSupply>,
    pub sites: HashMap<Entity, NodeSupply>,
    /// Goes up when `nodes` or `sites` change.
    pub layout: u64,
    events: u32,
    /// Nodes without power, which return rather than being new.
    dark: HashSet<u64>,
    /// Parts told apart after an outage, and the seconds left.
    returns: BTreeMap<u32, f32>,
}

fn ramp(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// Voltage as a step, which holds while the voltage stays near it.
fn volt_step(share: f32, was: Option<&NodeSupply>) -> u8 {
    let steps = share * f32::from(RATED_VOLTS);
    was.map(|was| was.volts)
        .filter(|v| (steps - f32::from(*v)).abs() < VOLT_HOLD)
        .unwrap_or(steps.round().clamp(0.0, 255.0) as u8)
}

fn is_live(island: &IslandFlow) -> bool {
    island.plants > 0 && island.frequency.hz > 0.0 && island.frequency.generation_mw + island.frequency.reserve_mw > 0.0
}

impl GridSupplyBook {
    /// The book one pass of `dt_s` simulation seconds later.
    fn after(&self, flow: &PowerFlowBook, utility: &UtilityGraph, dt_s: f32) -> Self {
        let live: HashMap<u32, &IslandFlow> = flow.islands.iter().filter(|i| is_live(i)).map(|i| (i.id, i)).collect();
        let mut feed_of: HashMap<u32, u64> = HashMap::new();
        for (&node, &island) in flow.island_of_node.iter().filter(|(_, i)| live.contains_key(*i)) {
            let feed = feed_of.entry(island).or_insert(node);
            *feed = node.min(*feed);
        }
        let mut next = Self { events: self.events, layout: self.layout, ..default() };
        next.returns = self.returns.iter().map(|(n, left)| (*n, left - dt_s)).filter(|(_, left)| *left > 0.0).collect();

        // Nodes, and which islands of the pass before each island is made of.
        let mut made_of: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut parts: HashMap<u64, BTreeSet<u64>> = HashMap::new();
        let returned = self.events + 1;
        for (&node, island) in &flow.island_of_node {
            let Some(&feed) = feed_of.get(island) else {
                next.dark.insert(node);
                continue;
            };
            let was = self.nodes.get(&node);
            let back = if self.dark.contains(&node) {
                next.events = returned;
                returned
            } else {
                was.map_or(0, |was| was.back)
            };
            if let Some(was) = was {
                made_of.entry(feed).or_default().insert(was.feed);
                parts.entry(was.feed).or_default().insert(feed);
            }
            let volts = volt_step(flow.node_voltage.get(&node).map_or(1.0, |v| v.share), was);
            next.nodes.insert(node, NodeSupply { feed, volts, back });
        }
        if next.events == returned {
            next.returns.insert(returned, TUNING.back_s);
        }
        for node in next.nodes.values_mut().filter(|n| !next.returns.contains_key(&n.back)) {
            node.back = 0;
        }
        for (&site, state) in &flow.buildings {
            if let Some(&feed) = state.island.and_then(|i| feed_of.get(&i)) {
                let was = self.sites.get(&site).map_or(next.events, |was| was.back);
                // A new building is not one that returns, unless a part of the grid does so now.
                let known = self.sites.contains_key(&site) || next.events == returned;
                let back = if known && next.returns.contains_key(&was) { was } else { 0 };
                let share = flow.site_voltage.get(&site).map_or(1.0, |v| v.share);
                next.sites.insert(site, NodeSupply { feed, volts: volt_step(share, self.sites.get(&site)), back });
            }
        }

        let mut fullest: HashMap<u32, f32> = HashMap::new();
        for line in &utility.power_edges {
            if let (Some(load), Some(&island)) = (flow.link_loading.get(&line.link_id), flow.island_of_node.get(&line.from)) {
                if load.rating_mw > 0.0 {
                    let most = fullest.entry(island).or_default();
                    *most = most.max(load.mw / load.rating_mw);
                }
            }
        }
        for (id, island) in live {
            let Some(&feed) = feed_of.get(&id) else { continue };
            let from = made_of.get(&feed);
            let was = from.and_then(|from| from.iter().find_map(|f| self.islands.get(f)));
            let split_or_merged = from.is_some_and(|from| from.len() > 1 || from.iter().any(|f| parts[f].len() > 1));
            if split_or_merged {
                next.events = next.events.max(self.events + 1);
            }
            let share = island.supplied;
            let t = &*TUNING;
            let jump = was.map_or(0.0, |was| (share - was.supplied).abs() * t.jump_gain);
            let jumps = (was.map_or(0.0, |was| was.jumps) - dt_s / t.jump_fade_s).max(jump).clamp(0.0, 1.0);
            let unsteady = ramp((island.frequency.hz - 50.0).abs(), t.hz_calm, t.hz_worst)
                .max(ramp(fullest.get(&id).copied().unwrap_or(0.0), t.load_calm, t.load_worst))
                .max(jumps);
            next.islands.insert(
                feed,
                IslandSupply {
                    lamps: island.frequency.lamps_on * share,
                    protected: share,
                    unsteady,
                    event: if split_or_merged { self.events + 1 } else { was.map_or(0, |was| was.event) },
                    supplied: share,
                    jumps,
                },
            );
        }
        if next.nodes != self.nodes || next.sites != self.sites {
            next.layout += 1;
        }
        next
    }
}

pub(super) fn publish_grid_supply(
    clock: Option<Res<SimStepClock>>,
    utility: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    flow: Res<PowerFlowBook>,
    mut book: ResMut<GridSupplyBook>,
    mut seen: Local<Option<u64>>,
) {
    let due = clock.as_ref().map_or(1, |c| c.due);
    let (Some(utility), Some(attach)) = (utility, attach) else { return };
    // Lines can change while the game is paused, with no step due.
    if due == 0 && *seen == Some(attach.revision) {
        return;
    }
    *seen = Some(attach.revision);
    let next = book.after(&flow, &utility, clock.map_or(0.0, |c| c.step_secs() * due as f32));
    book.set_if_neq(next);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::{BuildingPowerState, ElementLoading};
    use crate::infrastructure::utility::graph::test_power_graph;
    use crate::infrastructure::VoltageClass::Medium;

    /// Nodes of `islands` in order, each island with a plant at `hz`.
    fn flow(utility: &UtilityGraph, islands: &[(u32, f32)]) -> PowerFlowBook {
        let mut out = PowerFlowBook::default();
        for (node, (island, _)) in utility.nodes.iter().zip(islands) {
            out.island_of_node.insert(node.id, *island);
        }
        let mut seen = BTreeMap::new();
        for (island, hz) in islands {
            seen.entry(*island).or_insert(*hz);
        }
        for (id, hz) in seen {
            let mut isl = IslandFlow { id, plants: 1, demand_mw: 10.0, served_mw: 10.0, supplied: 1.0, ..default() };
            isl.frequency.hz = hz;
            isl.frequency.generation_mw = 10.0;
            out.islands.push(isl);
        }
        out
    }

    fn town() -> UtilityGraph {
        test_power_graph(&[("pwr_0_0", "pwr_10_0", Medium), ("pwr_10_0", "pwr_20_0", Medium), ("pwr_20_0", "pwr_30_0", Medium)])
    }

    #[test]
    fn a_cut_line_marks_both_halves_once_and_only_the_weak_one_is_unsteady() {
        let g = town();
        let whole = GridSupplyBook::default().after(&flow(&g, &[(0, 50.0); 4]), &g, 0.2);
        let whole = whole.after(&flow(&g, &[(0, 50.0); 4]), &g, 200.0);
        assert_eq!(whole.islands.len(), 1);
        assert!(whole.islands.values().all(|i| i.event == 0 && i.unsteady == 0.0));
        assert!(whole.nodes.values().all(|n| n.back == 0 && n.volts == RATED_VOLTS));

        let halves = flow(&g, &[(0, 50.0), (0, 50.0), (1, 49.0), (1, 49.0)]);
        let cut = whole.after(&halves, &g, 0.2);
        let of = |i: usize| cut.islands[&cut.nodes[&g.nodes[i].id].feed];
        assert!(of(0).event > 0 && of(0).event == of(3).event);
        assert!(of(3).unsteady > 0.9 && of(0).unsteady == 0.0);
        assert!(cut.layout > whole.layout);
        let later = cut.after(&halves, &g, 0.2);
        assert_eq!(later.islands.values().map(|i| i.event).collect::<Vec<_>>(), cut.islands.values().map(|i| i.event).collect::<Vec<_>>());
        assert_eq!(later.layout, cut.layout, "nothing moved");
        // Joined again: one more event.
        let joined = later.after(&flow(&g, &[(0, 50.0); 4]), &g, 0.2);
        assert!(joined.islands.values().all(|i| i.event > of(0).event));
    }

    #[test]
    fn a_part_without_a_plant_is_dark_and_is_told_apart_when_it_returns() {
        let g = town();
        let mut whole = GridSupplyBook::default().after(&flow(&g, &[(0, 50.0); 4]), &g, 0.2);
        whole = whole.after(&flow(&g, &[(0, 50.0); 4]), &g, 200.0);
        let mut dead = flow(&g, &[(0, 50.0), (0, 50.0), (1, 50.0), (1, 50.0)]);
        dead.islands[1].plants = 0;
        let site = Entity::from_bits(5);
        dead.buildings.insert(site, BuildingPowerState { island: Some(1), ..default() });
        let dark = whole.after(&dead, &g, 0.2);
        let node = |book: &GridSupplyBook, i: usize| book.nodes.get(&g.nodes[i].id).copied();
        assert!(node(&dark, 3).is_none() && !dark.sites.contains_key(&site));
        let back = dark.after(&flow(&g, &[(0, 50.0); 4]), &g, 0.2);
        assert_eq!(node(&back, 0).unwrap().back, 0, "this half had power all along");
        assert!(node(&back, 3).unwrap().back > 0);
        let later = back.after(&flow(&g, &[(0, 50.0); 4]), &g, TUNING.back_s + 1.0);
        assert_eq!(node(&later, 3).unwrap().back, 0);
    }

    #[test]
    fn an_overloaded_line_and_a_jumping_supply_are_unsteady_and_calm_down() {
        let g = town();
        let calm = GridSupplyBook::default().after(&flow(&g, &[(0, 50.0); 4]), &g, 0.2);
        let unsteady = |book: &GridSupplyBook| book.islands.values().next().unwrap().unsteady;
        let mut hot = flow(&g, &[(0, 50.0); 4]);
        hot.link_loading.insert(g.power_edges[1].link_id, ElementLoading { mw: 130.0, rating_mw: 100.0 });
        assert!(unsteady(&calm.after(&hot, &g, 0.2)) > 0.9);
        let mut short = flow(&g, &[(0, 50.0); 4]);
        short.islands[0].supplied = 0.8;
        let jumped = calm.after(&short, &g, 0.2);
        assert!(unsteady(&jumped) > 0.5);
        assert!((jumped.islands.values().next().unwrap().lamps - 0.8).abs() < 1e-5);
        assert_eq!(unsteady(&jumped.after(&short, &g, 30.0)), 0.0);
    }

    #[test]
    fn a_voltage_near_a_step_does_not_flip() {
        use crate::entities::production::power::NodeVoltage;
        let g = town();
        let at = |book: &GridSupplyBook, lost: f32| {
            let mut f = flow(&g, &[(0, 50.0); 4]);
            f.node_voltage.insert(g.nodes[2].id, NodeVoltage::after(Medium, 1.0, lost));
            book.after(&f, &g, 0.2)
        };
        let volts = |book: &GridSupplyBook| book.nodes[&g.nodes[2].id].volts;
        let low = at(&GridSupplyBook::default(), 0.126);
        assert_eq!(volts(&low), 17);
        let layout = low.layout;
        let near = at(&low, 0.124);
        assert_eq!((volts(&near), near.layout), (17, layout));
        assert_eq!(volts(&at(&near, 0.0)), RATED_VOLTS);
    }
}
