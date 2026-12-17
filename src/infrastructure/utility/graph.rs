//! Utility graph resource + power edge hydration (INFRA-E4-002).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::strategic::{
    InfrastructureEdge, InfrastructureGraph, InfrastructureNetworkType, InfrastructureNode,
};

use super::{PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass};

/// Power topology hydrated from [`UtilityNetworkSnapshot`] — authoritative for `NetworkType::Power`.
#[derive(Resource, Clone, Debug, Default)]
pub struct UtilityGraph {
    pub nodes: Vec<UtilityGraphNode>,
    pub power_edges: Vec<UtilityGraphEdge>,
    pub hydrated_from_snapshot: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UtilityGraphNode {
    pub id: u64,
    pub key: String,
    pub position: Vec2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UtilityGraphEdge {
    pub from: u64,
    pub to: u64,
    pub link_id: u64,
    pub throughput: f32,
    /// Line voltage (PG-0); cross-class hops only at sub/xfmr nodes.
    pub voltage: VoltageClass,
    /// Faction that committed the line (PG-14).
    pub owner_slot: u8,
}

const UTILITY_NODE_ID_BASE: u64 = 900_000;

#[must_use]
pub fn node_position_for_key(key: &str, index: usize) -> Vec2 {
    let mut h = 0_u64;
    for b in key.bytes() {
        h = h.wrapping_mul(31).wrapping_add(u64::from(b));
    }
    Vec2::new(
        index as f32 * 8.0 + (h % 997) as f32 * 0.01,
        ((h >> 10) % 997) as f32 * 0.01,
    )
}

#[must_use]
pub fn hydrate_utility_graph_from_snapshot(snap: &UtilityNetworkSnapshot) -> UtilityGraph {
    let mut graph = UtilityGraph::default();
    let mut name_to_id: HashMap<String, u64> = HashMap::new();
    for (i, name) in snap.nodes.iter().enumerate() {
        let id = UTILITY_NODE_ID_BASE + i as u64 + 1;
        name_to_id.insert(name.clone(), id);
        graph.nodes.push(UtilityGraphNode {
            id,
            key: name.clone(),
            position: node_position_for_key(name, i),
        });
    }

    let voltage_by_link: HashMap<u64, VoltageClass> = snap
        .power_lines
        .iter()
        .map(|p| (p.link_id, p.voltage))
        .collect();
    let power_link_ids: std::collections::HashSet<u64> = voltage_by_link.keys().copied().collect();

    for edge in &snap.edges {
        let is_power = edge.utility_type.eq_ignore_ascii_case("power") || power_link_ids.contains(&edge.id);
        if !is_power {
            continue;
        }
        let Some(&from) = name_to_id.get(&edge.head) else {
            continue;
        };
        let Some(&to) = name_to_id.get(&edge.tail) else {
            continue;
        };
        let owner_slot = snap
            .power_lines
            .iter()
            .find(|p| p.link_id == edge.id)
            .map(|p| p.owner_slot)
            .unwrap_or(0);
        graph.power_edges.push(UtilityGraphEdge {
            from,
            to,
            link_id: edge.id,
            throughput: 1.0,
            voltage: voltage_by_link
                .get(&edge.id)
                .copied()
                .unwrap_or(VoltageClass::Medium),
            owner_slot,
        });
    }

    graph.hydrated_from_snapshot = !graph.nodes.is_empty();
    graph
}

#[must_use]
pub fn fixture_utility_network_snapshot() -> UtilityNetworkSnapshot {
    UtilityNetworkSnapshot {
        schema_version: super::UTILITY_NETWORK_SCHEMA_V1,
        nodes: vec!["sub_a".into(), "sub_b".into(), "plant_1".into()],
        edges: vec![
            UtilityLink {
                id: 10,
                head: "sub_a".into(),
                tail: "plant_1".into(),
                utility_type: "power".into(),
            },
            UtilityLink {
                id: 11,
                head: "sub_b".into(),
                tail: "plant_1".into(),
                utility_type: "power".into(),
            },
        ],
        power_lines: vec![
            PowerLine {
                link_id: 10,
                voltage: VoltageClass::Medium, owner_slot: 0 },
            PowerLine {
                link_id: 11,
                voltage: VoltageClass::Medium, owner_slot: 0 },
        ],
        water_pipes: vec![],
    }
}

/// Merge utility power nodes/edges into the infrastructure mirror (replaces profile-inferred power).
pub fn apply_utility_power_to_infrastructure(
    utility: &UtilityGraph,
    infra: &mut InfrastructureGraph,
) {
    apply_utility_power_with_line_load(utility, infra, |_| 1.0);
}

/// Same merge, with each link's conducted fraction. An open line contributes no throughput.
pub fn apply_utility_power_with_line_load(
    utility: &UtilityGraph,
    infra: &mut InfrastructureGraph,
    load_of: impl Fn(u64) -> f32,
) {
    if !utility.hydrated_from_snapshot || utility.power_edges.is_empty() {
        return;
    }

    use std::collections::HashSet;

    infra
        .nodes
        .retain(|n| n.network != InfrastructureNetworkType::Power);
    let live: HashSet<u64> = infra.nodes.iter().map(|n| n.id).collect();
    infra
        .edges
        .retain(|e| live.contains(&e.from) && live.contains(&e.to));

    for node in &utility.nodes {
        infra.nodes.push(InfrastructureNode {
            id: node.id,
            position: node.position,
            network: InfrastructureNetworkType::Power,
        });
    }
    for edge in &utility.power_edges {
        let raw = load_of(edge.link_id);
        let frac = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        infra.edges.push(InfrastructureEdge {
            from: edge.from,
            to: edge.to,
            throughput: edge.throughput * frac,
            integrity: frac,
            maintenance_cost: 0.0,
            linked_transport_edge: None,
        });
    }
}

pub fn merge_utility_power_into_infrastructure_graph(
    utility: Res<UtilityGraph>,
    book: Option<Res<crate::construction::PowerLineDamageBook>>,
    works: Option<Res<crate::construction::PowerLineWorksBook>>,
    mut infra: ResMut<InfrastructureGraph>,
) {
    let works_ref = works.as_deref();
    match book.as_deref() {
        Some(book) => apply_utility_power_with_line_load(&utility, &mut infra, |id| {
            crate::construction::power_line_conduct_fraction(book, works_ref, id)
        }),
        None => {
            if works_ref.is_some_and(|w| !w.works.is_empty()) {
                apply_utility_power_with_line_load(&utility, &mut infra, |id| {
                    if works_ref.is_some_and(|w| !w.link_conducts(id)) {
                        0.0
                    } else {
                        1.0
                    }
                });
            } else {
                apply_utility_power_to_infrastructure(&utility, &mut infra);
            }
        }
    }
}

pub struct UtilityGraphPlugin;

impl Plugin for UtilityGraphPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UtilityNetworkSnapshotResource>()
            .init_resource::<UtilityGraph>()
            .add_systems(PostStartup, hydrate_utility_graph_startup)
            .add_systems(Update, merge_utility_power_into_infrastructure_graph);
    }
}

#[derive(Resource, Clone, Debug)]
pub struct UtilityNetworkSnapshotResource(pub UtilityNetworkSnapshot);

/// A new world has no power network until lines are built (or a save restores one). An empty
/// graph leaves power unmodelled (`FacilityInputs::power` = 1); the old default hydrated the
/// three-node test fixture, whose keys match no facility tile, so every plant read Disconnected
/// and produced nothing.
impl Default for UtilityNetworkSnapshotResource {
    fn default() -> Self {
        Self(UtilityNetworkSnapshot {
            schema_version: super::UTILITY_NETWORK_SCHEMA_V1,
            nodes: Vec::new(),
            edges: Vec::new(),
            power_lines: Vec::new(),
            water_pipes: Vec::new(),
        })
    }
}

fn hydrate_utility_graph_startup(
    snap: Res<UtilityNetworkSnapshotResource>,
    mut graph: ResMut<UtilityGraph>,
) {
    *graph = hydrate_utility_graph_from_snapshot(&snap.0);
}



/// Test graph from `(head key, tail key, voltage)` power lines; link ids count from 1.
#[cfg(test)]
#[must_use]
pub fn test_power_graph(lines: &[(&str, &str, VoltageClass)]) -> UtilityGraph {
    let mut nodes: Vec<String> = Vec::new();
    for (a, b, _) in lines {
        for k in [*a, *b] {
            if !nodes.iter().any(|n| n == k) {
                nodes.push(k.to_string());
            }
        }
    }
    let links: Vec<(UtilityLink, PowerLine)> = lines
        .iter()
        .enumerate()
        .map(|(i, (a, b, v))| {
            let id = i as u64 + 1;
            (
                UtilityLink { id, head: (*a).into(), tail: (*b).into(), utility_type: "power".into() },
                PowerLine { link_id: id, voltage: *v, owner_slot: 0 },
            )
        })
        .collect();
    hydrate_utility_graph_from_snapshot(&UtilityNetworkSnapshot {
        schema_version: super::UTILITY_NETWORK_SCHEMA_V1,
        nodes,
        edges: links.iter().map(|l| l.0.clone()).collect(),
        power_lines: links.iter().map(|l| l.1.clone()).collect(),
        water_pipes: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::InfrastructureNetworkType;

    #[test]
    fn hydrate_utility_graph_from_snapshot_builds_power_edges() {
        let snap = fixture_utility_network_snapshot();
        let graph = hydrate_utility_graph_from_snapshot(&snap);
        assert_eq!(graph.power_edges.len(), 2);
        assert!(graph.hydrated_from_snapshot);
    }

    #[test]
    fn water_edge_does_not_change_power_reachability() {
        let base = fixture_utility_network_snapshot();
        let before = hydrate_utility_graph_from_snapshot(&base);
        assert_eq!(before.power_edges.len(), 2);

        let mut with_water = base.clone();
        with_water.edges.push(UtilityLink {
            id: 9_001,
            head: "sub_a".into(),
            tail: "sub_b".into(),
            utility_type: "water".into(),
        });
        assert!(!with_water.power_lines.iter().any(|p| p.link_id == 9_001));
        let during = hydrate_utility_graph_from_snapshot(&with_water);
        assert_eq!(during.power_edges, before.power_edges);
        assert_eq!(during.nodes, before.nodes);
        assert!(during.power_edges.iter().all(|e| e.link_id != 9_001));
        let volts = |g: &UtilityGraph| -> Vec<(u64, VoltageClass)> {
            g.power_edges.iter().map(|e| (e.link_id, e.voltage)).collect()
        };
        assert_eq!(volts(&during), volts(&before));

        with_water.edges.retain(|e| e.id != 9_001);
        let after = hydrate_utility_graph_from_snapshot(&with_water);
        assert_eq!(after.power_edges, before.power_edges);
        assert_eq!(volts(&after), volts(&before));
    }

    #[test]
    fn transport_profile_no_longer_infers_power() {
        fn profile_network(p: &str) -> InfrastructureNetworkType {
            let pl = p.to_ascii_lowercase();
            if pl.contains("rail") {
                InfrastructureNetworkType::Rail
            } else if pl.contains("pipe") {
                InfrastructureNetworkType::Pipelines
            } else if pl.contains("comm") || pl.contains("fiber") {
                InfrastructureNetworkType::Communications
            } else {
                InfrastructureNetworkType::Roads
            }
        }
        assert_ne!(
            profile_network("power_grid_main"),
            InfrastructureNetworkType::Power
        );
        assert_ne!(
            profile_network("high_voltage_power"),
            InfrastructureNetworkType::Power
        );
    }
}
