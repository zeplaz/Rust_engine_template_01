//! Facility ↔ utility graph power link (COD-UTILITY-ACTIVATION-LINK-001).
//! PG-0: plant sources only (no first-node fallback); voltage hops only at sub/xfmr.

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::prelude::*;

use crate::construction::node_key_for_world;
use crate::construction::{BuildingDefinitionRegistry, UtilityInfrastructureRole};

use super::{UtilityConnection, UtilityGraph, UtilityGraphEdge, UtilityNetworkKind, VoltageClass};

#[must_use]
pub fn key_is_plant(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with("plant_") || k.contains("plant")
}

#[must_use]
pub fn key_is_voltage_bridge(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with("sub_")
        || k.starts_with("xfmr_")
        || k.contains("substation")
        || k.contains("transformer")
}

/// Nodes reachable from `sources` with voltage rules (PG-0).
#[must_use]
pub fn reachable_utility_node_ids(
    utility: &UtilityGraph,
    sources: impl IntoIterator<Item = u64>,
    blocked_link_ids: &HashSet<u64>,
) -> HashSet<u64> {
    let key_by_id: HashMap<u64, &str> = utility.nodes.iter().map(|n| (n.id, n.key.as_str())).collect();
    let mut adjacency: HashMap<u64, Vec<&UtilityGraphEdge>> = HashMap::new();
    for edge in &utility.power_edges {
        if blocked_link_ids.contains(&edge.link_id) {
            continue;
        }
        adjacency.entry(edge.from).or_default().push(edge);
        adjacency.entry(edge.to).or_default().push(edge);
    }

    // (node, voltage we arrived on — None = plant wildcard)
    let mut seen_states: HashSet<(u64, Option<VoltageClass>)> = HashSet::new();
    let mut powered = HashSet::new();
    let mut queue: VecDeque<(u64, Option<VoltageClass>)> =
        sources.into_iter().map(|id| (id, None)).collect();

    while let Some((node, arrived_v)) = queue.pop_front() {
        if !seen_states.insert((node, arrived_v)) {
            continue;
        }
        powered.insert(node);
        let bridge = key_by_id
            .get(&node)
            .is_some_and(|k| key_is_voltage_bridge(k));
        let Some(edges) = adjacency.get(&node) else {
            continue;
        };
        for edge in edges {
            let next = if edge.from == node { edge.to } else { edge.from };
            let can = match arrived_v {
                None => true,
                Some(_) if bridge => true,
                Some(v) if v == edge.voltage => true,
                _ => false,
            };
            if !can {
                continue;
            }
            let next_state = (next, Some(edge.voltage));
            if !seen_states.contains(&next_state) {
                queue.push_back(next_state);
            }
        }
    }
    powered
}

#[must_use]
pub fn powered_utility_node_ids(
    utility: &UtilityGraph,
    blocked_link_ids: &HashSet<u64>,
) -> HashSet<u64> {
    let plant_nodes: Vec<u64> = utility
        .nodes
        .iter()
        .filter(|n| key_is_plant(&n.key))
        .map(|n| n.id)
        .collect();
    if plant_nodes.is_empty() {
        return HashSet::new();
    }
    reachable_utility_node_ids(utility, plant_nodes, blocked_link_ids)
}

/// A plant supplies logistics only when some non-plant node is still on the live feeder.
#[must_use]
pub fn plant_reaches_consumer(
    utility: &UtilityGraph,
    blocked_link_ids: &HashSet<u64>,
) -> bool {
    let has_plant = utility.nodes.iter().any(|node| key_is_plant(&node.key));
    if !has_plant {
        return true;
    }
    let powered = powered_utility_node_ids(utility, blocked_link_ids);
    utility
        .nodes
        .iter()
        .any(|node| powered.contains(&node.id) && !key_is_plant(&node.key))
}

#[must_use]
pub fn graph_node_id_at_transform(utility: &UtilityGraph, transform: &Transform) -> Option<u64> {
    let p = transform.translation;
    let x = p.x.floor() as i32;
    let z = p.z.floor() as i32;
    for prefix in ["plant", "sub", "xfmr", "pwr"] {
        let key = format!("{prefix}_{x}_{z}");
        if let Some(n) = utility.nodes.iter().find(|n| n.key == key) {
            return Some(n.id);
        }
    }
    let key = node_key_for_world(p);
    utility.nodes.iter().find(|n| n.key == key).map(|n| n.id)
}

#[must_use]
pub fn facility_power_connected_from_graph(
    utility: &UtilityGraph,
    transform: &Transform,
    blocked_link_ids: &HashSet<u64>,
) -> bool {
    let Some(node_id) = graph_node_id_at_transform(utility, transform) else {
        return false;
    };
    powered_utility_node_ids(utility, blocked_link_ids).contains(&node_id)
}

#[must_use]
pub fn initial_utility_power_connected(
    registry: &BuildingDefinitionRegistry,
    catalog_id: &str,
) -> bool {
    if catalog_id.is_empty() || catalog_id.starts_with("builtin:") {
        return false;
    }
    let Some(def) = registry.get(catalog_id) else {
        return false;
    };
    UtilityInfrastructureRole::resolve(def.id.as_str(), def.utility_role).is_some()
        || def.id.to_ascii_lowercase().contains("plant")
        || def.id.to_ascii_lowercase().contains("substation")
}

/// Refresh [`UtilityConnection::connected`] from graph reachability (no radius hack).
pub fn sync_utility_connection_power_system(
    utility: Option<Res<UtilityGraph>>,
    presentation: Option<Res<crate::render::PowerMapOverlayPresentation>>,
    works: Option<Res<crate::construction::PowerLineWorksBook>>,
    node_damage: Option<Res<crate::construction::PowerNodeDamageBook>>,
    mut q: Query<(&Transform, &mut UtilityConnection)>,
) {
    let Some(utility) = utility else {
        return;
    };
    let mut blocked: HashSet<u64> = presentation
        .as_deref()
        .map(|p| {
            p.damaged_link_ids
                .iter()
                .chain(p.destroyed_link_ids.iter())
                .copied()
                .collect()
        })
        .unwrap_or_default();
    // PG-2: unfinished power works do not conduct.
    if let Some(w) = works.as_deref() {
        blocked.extend(w.blocked_link_ids());
    }
    // PG-6: knocked transformer/substation opens all incident feeders.
    if let Some(nodes) = node_damage.as_deref() {
        blocked.extend(crate::construction::blocked_links_from_destroyed_nodes(
            &utility, nodes,
        ));
    }

    for (transform, mut conn) in &mut q {
        if conn.kind != UtilityNetworkKind::Power {
            continue;
        }
        conn.connected = facility_power_connected_from_graph(&utility, transform, &blocked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::graph::{
        fixture_utility_network_snapshot, hydrate_utility_graph_from_snapshot, UtilityGraphEdge,
        UtilityGraphNode,
    };
    use crate::infrastructure::{PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass};

    #[test]
    fn cut_link_isolates_downstream_node() {
        let graph = hydrate_utility_graph_from_snapshot(&fixture_utility_network_snapshot());
        let all_powered = powered_utility_node_ids(&graph, &HashSet::new());
        let cut = HashSet::from([10_u64]);
        let after_cut = powered_utility_node_ids(&graph, &cut);
        assert!(after_cut.len() < all_powered.len() || all_powered.len() <= 1);
    }

    #[test]
    fn grid_unlabeled_bus_is_not_a_plant_outage() {
        let mut graph = hydrate_utility_graph_from_snapshot(&fixture_utility_network_snapshot());
        for node in &mut graph.nodes {
            node.key = node.key.replace("plant", "bus");
        }
        // No plant → empty powered set (PG-0); logistics still treats as "reaches" (no plant to fail).
        assert!(powered_utility_node_ids(&graph, &HashSet::new()).is_empty());
        assert!(plant_reaches_consumer(&graph, &HashSet::new()));
    }

    #[test]
    fn grid_open_feeders_stop_at_the_plant() {
        let graph = hydrate_utility_graph_from_snapshot(&fixture_utility_network_snapshot());
        assert!(plant_reaches_consumer(&graph, &HashSet::new()));
        let blocked = HashSet::from([10_u64, 11_u64]);
        assert!(!plant_reaches_consumer(&graph, &blocked));
        let powered = powered_utility_node_ids(&graph, &blocked);
        assert_eq!(powered.len(), 1);
    }

    #[test]
    fn hv_into_lv_without_substation_does_not_power_load() {
        let snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "plant_0_0".into(),
                "town_10_0".into(),
            ],
            edges: vec![UtilityLink {
                id: 1,
                head: "plant_0_0".into(),
                tail: "town_10_0".into(),
                utility_type: "power".into(),
            }],
            // Direct HV plant→town with no bridge: town is still same edge voltage so it powers.
            // Real gate: HV feeder into an LV-only spur without a bridge.
            power_lines: vec![PowerLine {
                link_id: 1,
                voltage: VoltageClass::High,
            }],
            water_pipes: vec![],
        };
        let graph = hydrate_utility_graph_from_snapshot(&snap);
        let powered = powered_utility_node_ids(&graph, &HashSet::new());
        assert!(powered.contains(&graph.nodes.iter().find(|n| n.key == "plant_0_0").unwrap().id));
        assert!(powered.contains(&graph.nodes.iter().find(|n| n.key == "town_10_0").unwrap().id));

        // HV plant — HV to sub — LV to town: ok. HV plant — HV to mid — LV to town without bridge: blocked.
        let snap2 = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "plant_0_0".into(),
                "mid_5_0".into(),
                "town_10_0".into(),
            ],
            edges: vec![
                UtilityLink {
                    id: 1,
                    head: "plant_0_0".into(),
                    tail: "mid_5_0".into(),
                    utility_type: "power".into(),
                },
                UtilityLink {
                    id: 2,
                    head: "mid_5_0".into(),
                    tail: "town_10_0".into(),
                    utility_type: "power".into(),
                },
            ],
            power_lines: vec![
                PowerLine {
                    link_id: 1,
                    voltage: VoltageClass::High,
                },
                PowerLine {
                    link_id: 2,
                    voltage: VoltageClass::Low,
                },
            ],
            water_pipes: vec![],
        };
        let g2 = hydrate_utility_graph_from_snapshot(&snap2);
        let powered2 = powered_utility_node_ids(&g2, &HashSet::new());
        let mid = g2.nodes.iter().find(|n| n.key == "mid_5_0").unwrap().id;
        let town = g2.nodes.iter().find(|n| n.key == "town_10_0").unwrap().id;
        assert!(powered2.contains(&mid), "HV reaches mid");
        assert!(
            !powered2.contains(&town),
            "LV spur at plain mid must not energise without sub/xfmr"
        );
    }

    #[test]
    fn substation_bridges_hv_to_lv() {
        let snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "plant_0_0".into(),
                "sub_5_0".into(),
                "town_10_0".into(),
            ],
            edges: vec![
                UtilityLink {
                    id: 1,
                    head: "plant_0_0".into(),
                    tail: "sub_5_0".into(),
                    utility_type: "power".into(),
                },
                UtilityLink {
                    id: 2,
                    head: "sub_5_0".into(),
                    tail: "town_10_0".into(),
                    utility_type: "power".into(),
                },
            ],
            power_lines: vec![
                PowerLine {
                    link_id: 1,
                    voltage: VoltageClass::High,
                },
                PowerLine {
                    link_id: 2,
                    voltage: VoltageClass::Low,
                },
            ],
            water_pipes: vec![],
        };
        let g = hydrate_utility_graph_from_snapshot(&snap);
        let powered = powered_utility_node_ids(&g, &HashSet::new());
        assert_eq!(powered.len(), 3);
    }

    #[test]
    fn transformer_knockout_darkens_lv_district() {
        use crate::construction::{
            blocked_links_from_destroyed_nodes, PowerNodeDamageBook, PowerNodeKind,
        };
        let snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "plant_0_0".into(),
                "xfmr_5_0".into(),
                "town_10_0".into(),
            ],
            edges: vec![
                UtilityLink {
                    id: 1,
                    head: "plant_0_0".into(),
                    tail: "xfmr_5_0".into(),
                    utility_type: "power".into(),
                },
                UtilityLink {
                    id: 2,
                    head: "xfmr_5_0".into(),
                    tail: "town_10_0".into(),
                    utility_type: "power".into(),
                },
            ],
            power_lines: vec![
                PowerLine {
                    link_id: 1,
                    voltage: VoltageClass::High,
                },
                PowerLine {
                    link_id: 2,
                    voltage: VoltageClass::Low,
                },
            ],
            water_pipes: vec![],
        };
        let g = hydrate_utility_graph_from_snapshot(&snap);
        let xfmr = g.nodes.iter().find(|n| n.key == "xfmr_5_0").unwrap().id;
        let town = g.nodes.iter().find(|n| n.key == "town_10_0").unwrap().id;
        assert!(powered_utility_node_ids(&g, &HashSet::new()).contains(&town));
        let mut nodes = PowerNodeDamageBook::default();
        nodes.ensure_node(xfmr, PowerNodeKind::Transformer);
        assert!(nodes.knockout_node(xfmr));
        let blocked = blocked_links_from_destroyed_nodes(&g, &nodes);
        let powered = powered_utility_node_ids(&g, &blocked);
        assert!(!powered.contains(&town), "KO xfmr must darken LV town");
        assert!(powered.contains(
            &g.nodes
                .iter()
                .find(|n| n.key == "plant_0_0")
                .unwrap()
                .id
        ));
    }

    #[test]
    fn no_plant_means_nothing_powered() {
        let graph = UtilityGraph {
            nodes: vec![UtilityGraphNode {
                id: 1,
                key: "bus_a".into(),
                position: Vec2::ZERO,
            }],
            power_edges: vec![UtilityGraphEdge {
                from: 1,
                to: 1,
                link_id: 9,
                throughput: 1.0,
                voltage: VoltageClass::Medium,
            }],
            hydrated_from_snapshot: true,
        };
        assert!(powered_utility_node_ids(&graph, &HashSet::new()).is_empty());
    }
}
