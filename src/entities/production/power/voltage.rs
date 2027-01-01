//! GRID-VOLT: the voltage at each node, as a share of its rated value (1.0 = rated).
//!
//! - Every megawatt loses voltage along its way: MW x km x a number per line class. Where several
//!   ways meet, the voltages mix by the MW that arrive. A running plant feeds in at 1.0.
//! - In a loop the load divides over both ways, so a second line halves the drop.
//! - A substation adjusts itself: it lifts a low voltage by up to `substation_lift`, never above 1.0.
//! - Below `brownout` a site gets less use out of its power. Below `stop` motors stand still. What
//!   a weak site draws does not fall, so its voltage cannot swing between two states.
//!
//! Pure rules without memory: the same grid and loads always give the same voltages, so there is
//! nothing to save and nothing that depends on game speed. Cost per island: a fixed number of
//! passes over its lines. [`super::flow`] is the one caller and owns the result.
use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::infrastructure::utility::utility_node_cell;
use crate::infrastructure::{PowerAttachBook, UtilityGraph, VoltageClass};

/// Share of the rated voltage lost per MW and km, by line class.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LineDrop {
    pub low: f32,
    pub medium: f32,
    pub high: f32,
}

/// The `voltage` block of `power_ratings.ron`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoltageRules {
    pub drop_per_mw_km: LineDrop,
    /// Most that a substation adds to a low voltage.
    pub substation_lift: f32,
    /// Below this, sites get less use out of their power.
    pub brownout: f32,
    /// Below this, motors stand still.
    pub stop: f32,
    /// Share of its power a site can still use at `stop`.
    pub stop_service: f32,
}

impl Default for VoltageRules {
    fn default() -> Self {
        Self {
            drop_per_mw_km: LineDrop { low: 0.0018, medium: 0.0001, high: 0.000_005 },
            substation_lift: 0.10,
            brownout: 0.90,
            stop: 0.80,
            stop_service: 0.5,
        }
    }
}

impl VoltageRules {
    /// The rules themselves, or the defaults when a number makes no sense.
    #[must_use]
    pub fn checked(self) -> Self {
        let d = self.drop_per_mw_km;
        let shares = [self.substation_lift, self.brownout, self.stop, self.stop_service];
        let sound = [d.low, d.medium, d.high].iter().all(|k| k.is_finite() && *k > 0.0)
            && shares.iter().all(|s| (0.0..=1.0).contains(s))
            && self.stop < self.brownout;
        if sound {
            self
        } else {
            error!("power_ratings.ron: voltage numbers out of range; using defaults");
            Self::default()
        }
    }

    #[must_use]
    pub fn drop_per_mw_km(&self, class: VoltageClass) -> f32 {
        match class {
            VoltageClass::Low => self.drop_per_mw_km.low,
            VoltageClass::Medium => self.drop_per_mw_km.medium,
            VoltageClass::High => self.drop_per_mw_km.high,
        }
    }

    /// Share of the rated voltage lost along a line.
    #[must_use]
    pub fn line_drop(&self, class: VoltageClass, mw: f32, km: f32) -> f32 {
        self.drop_per_mw_km(class) * mw.max(0.0) * km.max(0.0)
    }

    /// Share of its power a site can use at this voltage.
    #[must_use]
    pub fn service(&self, share: f32, motors: bool) -> f32 {
        if share >= self.brownout {
            1.0
        } else if motors && share < self.stop {
            0.0
        } else {
            let depth = (self.brownout - share) / (self.brownout - self.stop);
            (1.0 - depth * (1.0 - self.stop_service)).max(0.0)
        }
    }
}

const CLASSES: [VoltageClass; 3] = [VoltageClass::Low, VoltageClass::Medium, VoltageClass::High];

/// Voltage of a live node, and where it was lost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeVoltage {
    /// 1.0 = rated.
    pub share: f32,
    /// Km of each line class on the way from the last point at rated voltage.
    km: [f32; 3],
    /// Share lost on each.
    lost: [f32; 3],
}

impl NodeVoltage {
    const RATED: Self = Self { share: 1.0, km: [0.0; 3], lost: [0.0; 3] };

    /// The line class that costs the most voltage on the way here, and its km.
    #[must_use]
    pub fn cause(&self) -> Option<(VoltageClass, f32)> {
        let worst = (0..3).max_by(|a, b| self.lost[*a].total_cmp(&self.lost[*b]))?;
        (self.lost[worst] > 0.0).then(|| (CLASSES[worst], self.km[worst]))
    }

    fn along(mut self, line: &Line, lost: f64) -> Self {
        self.share = (self.share - lost as f32).max(0.0);
        self.km[line.class as usize] += line.km;
        self.lost[line.class as usize] += lost as f32;
        self
    }

    /// At a yard that adjusts itself.
    fn lifted(self, lift: f32) -> Self {
        let share = (self.share + lift).min(1.0);
        if share >= 1.0 { Self::RATED } else { Self { share, ..self } }
    }

    #[cfg(test)]
    pub(crate) fn after(class: VoltageClass, km: f32, lost: f32) -> Self {
        Self::RATED.along(&Line { a: 0, b: 1, ohm: 1.0, km, class }, f64::from(lost))
    }
}

/// What a building feeds into or takes from its node (MW).
pub(super) struct Feed {
    pub node: u64,
    pub makes_mw: f32,
    pub draws_mw: f32,
}

/// Passes that balance loops. N loops settle exactly in N + 1; more come close.
const LOOP_PASSES: usize = 24;
/// Flow (MW) that counts as none.
const NO_FLOW_MW: f64 = 1e-6;
/// Shortest line, so that none is without loss (km).
const MIN_KM: f32 = 1e-4;

#[derive(Clone, Copy)]
struct Line {
    a: usize,
    b: usize,
    /// Share lost per MW.
    ohm: f64,
    km: f32,
    class: VoltageClass,
}

/// One connected part with a plant. Joints are numbered outward from it: 0 is the plant's own.
#[derive(Default)]
struct Part {
    /// The joint each was reached from, and the loss per MW on that line.
    up: Vec<(usize, f64)>,
    lines: Vec<Line>,
    makes: Vec<f64>,
    net: Vec<f64>,
    lift: Vec<f32>,
}

impl Part {
    /// Levels that drive `net` along the lines the joints were reached by, without loops.
    fn without_loops(&self, net: &[f64]) -> Vec<f64> {
        let mut through = net.to_vec();
        for i in (1..through.len()).rev() {
            through[self.up[i].0] += through[i];
        }
        let mut level = vec![0.0; through.len()];
        for i in 1..level.len() {
            let (up, ohm) = self.up[i];
            level[i] = level[up] + through[i] * ohm;
        }
        level
    }

    /// MW that leave each joint at these levels; the first joint takes up the rest.
    fn leaving(&self, level: &[f64]) -> Vec<f64> {
        let mut mw = vec![0.0; level.len()];
        for l in &self.lines {
            let flow = (level[l.a] - level[l.b]) / l.ohm;
            mw[l.a] += flow;
            mw[l.b] -= flow;
        }
        mw[0] = 0.0;
        mw
    }

    /// Levels at which every joint passes on what it gets. Conjugate gradient that starts from,
    /// and steps by, the loop-free answer: with no loops that answer stands.
    fn levels(&self) -> Vec<f64> {
        let mut level = self.without_loops(&self.net);
        if self.lines.len() < self.up.len() {
            return level;
        }
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let mut left: Vec<f64> = self.net.iter().zip(self.leaving(&level)).map(|(net, out)| net - out).collect();
        left[0] = 0.0;
        let mut step = self.without_loops(&left);
        let mut weight = dot(&left, &step);
        for _ in 0..LOOP_PASSES {
            if left.iter().all(|mw| mw.abs() <= NO_FLOW_MW) {
                break;
            }
            let out = self.leaving(&step);
            let size = weight / dot(&step, &out);
            if !size.is_finite() {
                break;
            }
            for i in 0..level.len() {
                level[i] += size * step[i];
                left[i] -= size * out[i];
            }
            let next = self.without_loops(&left);
            let next_weight = dot(&left, &next);
            let keep = next_weight / weight;
            weight = next_weight;
            for (s, n) in step.iter_mut().zip(next) {
                *s = n + keep * *s;
            }
        }
        level
    }

    fn voltages(&self) -> Vec<NodeVoltage> {
        let level = self.levels();
        let mut into: Vec<Vec<&Line>> = vec![Vec::new(); level.len()];
        for l in &self.lines {
            into[if level[l.a] > level[l.b] { l.b } else { l.a }].push(l);
        }
        // Power runs downhill, so upstream joints are ready first.
        let mut order: Vec<usize> = (0..level.len()).collect();
        order.sort_by(|a, b| level[*b].total_cmp(&level[*a]).then(a.cmp(b)));
        let mut volts: Vec<Option<NodeVoltage>> = vec![None; level.len()];
        for i in order {
            let mut mw = self.makes[i];
            let mut sum = mw;
            let (mut main_mw, mut main) = (mw, NodeVoltage::RATED);
            for l in &into[i] {
                let up = if l.a == i { l.b } else { l.a };
                let lost = level[up] - level[i];
                let flow = lost / l.ohm;
                let Some(from) = volts[up].filter(|_| flow > 0.0) else { continue };
                let here = from.along(l, lost);
                mw += flow;
                sum += flow * f64::from(here.share);
                if flow > main_mw {
                    (main_mw, main) = (flow, here);
                }
            }
            if mw > NO_FLOW_MW {
                let share = ((sum / mw) as f32).clamp(0.0, 1.0);
                volts[i] = Some(NodeVoltage { share, ..main }.lifted(self.lift[i]));
            }
        }
        // A spur without load has the voltage of the joint it hangs on.
        let mut out: Vec<NodeVoltage> = Vec::with_capacity(volts.len());
        for (i, v) in volts.into_iter().enumerate() {
            let hangs_on = out.get(self.up[i].0).copied().unwrap_or(NodeVoltage::RATED);
            out.push(v.unwrap_or_else(|| hangs_on.lifted(self.lift[i])));
        }
        out
    }
}

/// The joint a node belongs to: nodes fused by a yard are one.
fn joint(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Voltage at every node of each part of the grid that a plant feeds.
pub(super) fn node_voltages(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    rules: &VoltageRules,
    feeds: &[Feed],
) -> HashMap<u64, NodeVoltage> {
    let n = utility.nodes.len();
    let index: HashMap<u64, usize> = utility.nodes.iter().enumerate().map(|(i, node)| (node.id, i)).collect();
    let metres: Vec<Option<IVec2>> = utility.nodes.iter().map(|node| utility_node_cell(&node.key)).collect();
    let mut of: Vec<usize> = (0..n).collect();
    let mut lift = vec![0.0_f32; n];
    for bus in &attach.buses {
        let mut yard = bus.node_ids.iter().filter_map(|id| index.get(id).copied());
        let Some(first) = yard.next() else { continue };
        let mut raise = bus.lift;
        for node in std::iter::once(first).chain(yard) {
            let (a, b) = (joint(&mut of, first), joint(&mut of, node));
            raise = raise.max(lift[a]).max(lift[b]);
            of[b] = a;
        }
        let a = joint(&mut of, first);
        lift[a] = raise;
    }
    let (mut makes, mut net) = (vec![0.0_f64; n], vec![0.0_f64; n]);
    for f in feeds {
        let Some(&i) = index.get(&f.node) else { continue };
        let i = joint(&mut of, i);
        makes[i] += f64::from(f.makes_mw);
        net[i] += f64::from(f.makes_mw) - f64::from(f.draws_mw);
    }
    let mut lines = Vec::new();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &utility.power_edges {
        let (Some(&from), Some(&to)) = (index.get(&e.from), index.get(&e.to)) else { continue };
        let (a, b) = (joint(&mut of, from), joint(&mut of, to));
        if a == b || attach.blocked_links.contains(&e.link_id) {
            continue;
        }
        // A node without a place on the map has no length to lose voltage on.
        let km = match (metres[from], metres[to]) {
            (Some(p), Some(q)) => (p.as_vec2().distance(q.as_vec2()) / 1000.0).max(MIN_KM),
            _ => MIN_KM,
        };
        let ohm = f64::from(rules.drop_per_mw_km(e.voltage)) * f64::from(km);
        at[a].push(lines.len());
        at[b].push(lines.len());
        lines.push(Line { a, b, ohm, km, class: e.voltage });
    }

    const UNSEEN: usize = usize::MAX;
    let mut number = vec![UNSEEN; n];
    let mut volts: Vec<Option<NodeVoltage>> = vec![None; n];
    for start in 0..n {
        if of[start] != start || makes[start] <= 0.0 || number[start] != UNSEEN {
            continue;
        }
        let mut part = Part { up: vec![(0, 0.0)], ..Default::default() };
        let mut joints = vec![start];
        number[start] = 0;
        let mut i = 0;
        while let Some(&here) = joints.get(i) {
            part.makes.push(makes[here]);
            part.net.push(net[here]);
            part.lift.push(lift[here]);
            for &l in &at[here] {
                let line = lines[l];
                let other = if line.a == here { line.b } else { line.a };
                if number[other] == UNSEEN {
                    number[other] = joints.len();
                    joints.push(other);
                    part.up.push((i, line.ohm));
                }
                // Each line once, from its `a` end.
                if line.a == here {
                    part.lines.push(Line { a: i, b: number[other], ..line });
                }
            }
            i += 1;
        }
        for (joint, v) in joints.into_iter().zip(part.voltages()) {
            volts[joint] = Some(v);
        }
    }
    utility
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| Some((node.id, volts[joint(&mut of, i)]?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::{
        compute_power_flow, FlowLoad, FlowSource, PowerFlowBook, PowerPlantType,
    };
    use crate::infrastructure::utility::graph::test_power_graph;
    use crate::infrastructure::utility::{powered_utility_node_ids_with_buses, PowerBus, PowerBusRole};
    use VoltageClass::{High, Low, Medium};

    const PLANT: u64 = 1;
    const FIRST_SITE: u64 = 100;

    /// Load on a node (MW), and whether it runs motors.
    type Site<'a> = (&'a str, f32, bool);

    /// A gas plant of 500 MW at `plant_0_0`, lines, yards (their nodes and lift) and sites.
    fn town(lines: &[(&str, &str, VoltageClass)], yards: &[(&[&str], f32)], sites: &[Site]) -> PowerFlowBook {
        let g = test_power_graph(lines);
        let id = |key: &str| g.nodes.iter().find(|n| n.key == key).expect("node on a line").id;
        let mut attach = PowerAttachBook::default();
        attach.attach.insert(Entity::from_bits(PLANT), vec![id("plant_0_0")]);
        attach.buses.push(PowerBus::new(PowerBusRole::Plant, vec![id("plant_0_0")]));
        for (keys, lift) in yards {
            let mut yard = PowerBus::new(PowerBusRole::Bridge, keys.iter().map(|k| id(k)).collect());
            yard.lift = *lift;
            attach.buses.push(yard);
        }
        let mut loads = Vec::new();
        for (i, (key, demand_mw, motors)) in sites.iter().enumerate() {
            let entity = site(i);
            attach.attach.insert(entity, vec![id(key)]);
            loads.push(FlowLoad { entity, demand_mw: *demand_mw, shed_rank: None, motors: *motors });
        }
        attach.powered = powered_utility_node_ids_with_buses(&g, &attach.blocked_links, &attach.buses);
        let plant = FlowSource { entity: Entity::from_bits(PLANT), kind: PowerPlantType::Gas, available_mw: 500.0 };
        compute_power_flow(&g, &attach, &[plant], &loads)
    }

    fn site(i: usize) -> Entity {
        Entity::from_bits(FIRST_SITE + i as u64)
    }

    fn share(book: &PowerFlowBook, i: usize) -> f32 {
        book.site_voltage[&site(i)].share
    }

    fn served(book: &PowerFlowBook, i: usize) -> f32 {
        book.building(site(i)).unwrap().served_ratio()
    }

    /// Homes at 3 km and at 9 km on one low voltage line.
    const NEAR_AND_FAR: [Site; 2] = [("pwr_3000_0", 5.0, false), ("pwr_9000_0", 10.0, false)];

    fn long_line(class: VoltageClass) -> PowerFlowBook {
        town(&[("plant_0_0", "pwr_3000_0", class), ("pwr_3000_0", "pwr_9000_0", class)], &[], &NEAR_AND_FAR)
    }

    #[test]
    fn a_long_low_line_browns_out_its_end_first_and_names_the_line() {
        let book = long_line(Low);
        // 15 MW over 3 km, then 10 MW over 6 km.
        assert!((share(&book, 0) - (1.0 - 45.0 * 0.0018)).abs() < 1e-4);
        assert!((share(&book, 1) - (1.0 - 105.0 * 0.0018)).abs() < 1e-4);
        assert_eq!(served(&book, 0), 1.0, "the near homes are fine");
        assert!(served(&book, 1) > 0.5 && served(&book, 1) < 0.9, "the far ones are dim: {}", served(&book, 1));
        let (class, km) = book.site_voltage[&site(1)].cause().unwrap();
        assert_eq!(class, Low);
        assert!((km - 9.0).abs() < 1e-3);
        let island = &book.islands[0];
        assert_eq!((island.low_sites, island.lowest), (1, Some(book.site_voltage[&site(1)])));
        // The plant still makes all of it: more plants are not the cure, and no one is told so.
        assert_eq!((island.served_mw, island.served_share()), (15.0, 1.0));
        assert!((island.weak_mw - 10.0 * (1.0 - served(&book, 1))).abs() < 1e-3);
    }

    #[test]
    fn each_cure_brings_the_far_end_back() {
        let higher = long_line(Medium);
        let second = town(
            &[
                ("plant_0_0", "pwr_3000_0", Low),
                ("pwr_3000_0", "pwr_9000_0", Low),
                ("plant_0_0", "pwr_4500_900", Low),
                ("pwr_4500_900", "pwr_9000_0", Low),
            ],
            &[],
            &NEAR_AND_FAR,
        );
        let nearer = town(
            &[
                ("plant_0_0", "pwr_3000_0", Low),
                ("plant_0_0", "sub_8500_0", High),
                ("sub_8500_0", "pwr_9000_0", Low),
            ],
            &[(&["sub_8500_0"], 0.10)],
            &NEAR_AND_FAR,
        );
        let in_the_line = town(
            &[
                ("plant_0_0", "pwr_3000_0", Low),
                ("pwr_3000_0", "sub_8500_0", Low),
                ("sub_8500_0", "pwr_9000_0", Low),
            ],
            &[(&["sub_8500_0"], 0.10)],
            &NEAR_AND_FAR,
        );
        for (cure, book) in [("class", higher), ("second line", second), ("substation", nearer), ("lift", in_the_line)] {
            assert_eq!(served(&book, 1), 1.0, "{cure}: {}", share(&book, 1));
            assert_eq!(book.islands[0].low_sites, 0, "{cure}");
        }
    }

    #[test]
    fn a_short_medium_voltage_town_keeps_full_service() {
        // 2 km of medium voltage to three transformers, then 300 m of low voltage to each site.
        let lines = [
            ("plant_0_0", "pwr_2000_0", Medium),
            ("pwr_2000_0", "xfmr_2000_200", Medium),
            ("pwr_2000_0", "xfmr_2400_0", Medium),
            ("pwr_2000_0", "xfmr_2000_-200", Medium),
            ("xfmr_2000_200", "pwr_2300_200", Low),
            ("xfmr_2400_0", "pwr_2700_0", Low),
            ("xfmr_2000_-200", "pwr_2300_-200", Low),
        ];
        let yards: [(&[&str], f32); 3] =
            [(&["xfmr_2000_200"], 0.0), (&["xfmr_2400_0"], 0.0), (&["xfmr_2000_-200"], 0.0)];
        let sites = [("pwr_2300_200", 8.0, true), ("pwr_2700_0", 8.0, false), ("pwr_2300_-200", 8.0, true)];
        let book = town(&lines, &yards, &sites);
        for i in 0..sites.len() {
            assert!(share(&book, i) > 0.98, "{}", share(&book, i));
            assert_eq!(book.building(site(i)).unwrap().served_mw, 8.0, "every megawatt as before");
        }
        assert_eq!((book.islands[0].weak_mw, book.islands[0].low_sites), (0.0, 0));
    }

    #[test]
    fn motors_stop_where_lamps_only_dim() {
        let sites = [("pwr_9000_0", 7.0, true), ("pwr_9000_0", 7.0, false)];
        let book = town(&[("plant_0_0", "pwr_9000_0", Low)], &[], &sites);
        assert!(share(&book, 0) < 0.80 && share(&book, 0) > 0.70);
        assert_eq!(served(&book, 0), 0.0);
        assert!(served(&book, 1) > 0.0);
        let rules = VoltageRules::default();
        assert_eq!((rules.service(0.90, true), rules.service(0.60, false)), (1.0, 0.0));
        assert!((rules.service(0.85, true) - 0.75).abs() < 1e-5);
    }

    #[test]
    fn load_divides_over_equal_ways_and_a_spur_follows_its_joint() {
        let lines = [
            ("plant_0_0", "pwr_2000_1000", Low),
            ("pwr_2000_1000", "pwr_4000_0", Low),
            ("plant_0_0", "pwr_2000_-1000", Low),
            ("pwr_2000_-1000", "pwr_4000_0", Low),
            ("pwr_4000_0", "pwr_4500_0", Low),
        ];
        let sites = [("pwr_4000_0", 10.0, false), ("pwr_4500_0", 0.0, false)];
        let book = town(&lines, &[], &sites);
        let km = 2.0 * 5.0_f32.sqrt();
        assert!((share(&book, 0) - (1.0 - 0.0018 * 5.0 * km)).abs() < 1e-4, "{}", share(&book, 0));
        assert!((share(&book, 1) - share(&book, 0)).abs() < 1e-5);
    }

    #[test]
    fn a_meshed_town_settles_and_gives_the_same_answer_twice() {
        // 12 x 12 corners, 100 m apart: far more loops than passes.
        let key = |x: i32, z: i32| if (x, z) == (0, 0) { "plant_0_0".to_owned() } else { format!("pwr_{}_{}", x * 100, z * 100) };
        let mut ends = Vec::new();
        for x in 0..12 {
            for z in 0..12 {
                if x < 11 {
                    ends.push((key(x, z), key(x + 1, z)));
                }
                if z < 11 {
                    ends.push((key(x, z), key(x, z + 1)));
                }
            }
        }
        let lines: Vec<(&str, &str, VoltageClass)> = ends.iter().map(|(a, b)| (a.as_str(), b.as_str(), Low)).collect();
        let sites = [("pwr_1100_1100", 20.0, false), ("pwr_500_500", 10.0, false)];
        let book = town(&lines, &[], &sites);
        assert_eq!(book.node_voltage.len(), 144);
        assert!(book.node_voltage.values().all(|v| (0.9..=1.0).contains(&v.share)));
        assert!(share(&book, 0) < share(&book, 1), "the far corner is the lowest");
        assert_eq!(book.node_voltage, town(&lines, &[], &sites).node_voltage);
    }

    #[test]
    fn numbers_out_of_range_fall_back_to_the_defaults() {
        let bad = VoltageRules { stop: 0.95, ..Default::default() };
        assert_eq!(bad.checked(), VoltageRules::default());
        assert_eq!(VoltageRules::default().checked(), VoltageRules::default());
    }
}
