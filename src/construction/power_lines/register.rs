//! PG-0: register plant / substation / transformer nodes on the utility graph.

use bevy::prelude::*;

use crate::construction::{BuildingDefinitionRegistry, UtilityInfrastructureRole};
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::infrastructure::utility::graph::{
    hydrate_utility_graph_from_snapshot, UtilityGraph, UtilityNetworkSnapshotResource,
};
use crate::infrastructure::{UtilityConnection, UtilityNetworkSnapshot};

use super::commit::node_position_from_key;

/// Snapshot node key for a utility building port (footprint tile centre).
#[must_use]
pub fn building_node_key(role: UtilityInfrastructureRole, port_xz: Vec2) -> String {
    let prefix = match role {
        UtilityInfrastructureRole::PowerPlant => "plant",
        UtilityInfrastructureRole::Substation => "sub",
        UtilityInfrastructureRole::Transformer => "xfmr",
    };
    format!(
        "{}_{}_{}",
        prefix,
        port_xz.x.floor() as i32,
        port_xz.y.floor() as i32
    )
}

/// Ensure a building role node exists and rehydrate the live graph.
pub fn register_utility_building_on_graph(
    snap: &mut UtilityNetworkSnapshot,
    graph: &mut UtilityGraph,
    role: UtilityInfrastructureRole,
    port_xz: Vec2,
) -> String {
    let key = building_node_key(role, port_xz);
    if !snap.nodes.iter().any(|n| n == &key) {
        snap.nodes.push(key.clone());
    }
    *graph = hydrate_utility_graph_from_snapshot(snap);
    for node in &mut graph.nodes {
        if node.key.starts_with("pwr_")
            || node.key.starts_with("plant_")
            || node.key.starts_with("sub_")
            || node.key.starts_with("xfmr_")
        {
            node.position = node_position_from_key(&node.key);
        }
    }
    key
}

/// PG-0: when a utility building activates, pin it onto the topology.
pub fn register_utility_buildings_on_graph_system(
    registry: Option<Res<BuildingDefinitionRegistry>>,
    mut snap: Option<ResMut<UtilityNetworkSnapshotResource>>,
    mut graph: Option<ResMut<UtilityGraph>>,
    q: Query<
        (Entity, &Transform, &BuildingDefinitionRef),
        (With<IndustrialFacilityActivated>, With<UtilityConnection>),
    >,
    mut done: Local<std::collections::HashSet<u64>>,
) {
    let (Some(registry), Some(snap), Some(graph)) = (registry, snap.as_mut(), graph.as_mut()) else {
        return;
    };
    for (entity, tf, def_ref) in &q {
        let bits = entity.to_bits();
        if done.contains(&bits) {
            continue;
        }
        let Some(def) = registry.get(def_ref.catalog_id.as_str()) else {
            continue;
        };
        let Some(role) =
            UtilityInfrastructureRole::resolve(def.id.as_str(), def.utility_role)
        else {
            continue;
        };
        let port = Vec2::new(tf.translation.x, tf.translation.z);
        register_utility_building_on_graph(&mut snap.0, graph, role, port);
        done.insert(bits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{
        fixture_utility_network_snapshot, hydrate_utility_graph_from_snapshot,
    };

    #[test]
    fn plant_node_key_uses_port_tile() {
        let key = building_node_key(
            UtilityInfrastructureRole::PowerPlant,
            Vec2::new(10.2, 4.9),
        );
        assert_eq!(key, "plant_10_4");
    }

    #[test]
    fn register_adds_plant_node_to_snapshot() {
        let mut snap = fixture_utility_network_snapshot();
        let before = snap.nodes.len();
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        let key = register_utility_building_on_graph(
            &mut snap,
            &mut graph,
            UtilityInfrastructureRole::PowerPlant,
            Vec2::new(3.0, 7.0),
        );
        assert_eq!(key, "plant_3_7");
        assert_eq!(snap.nodes.len(), before + 1);
        assert!(snap.nodes.iter().any(|n| n == "plant_3_7"));
        assert!(graph.nodes.iter().any(|n| n.key == "plant_3_7"));
    }
}
