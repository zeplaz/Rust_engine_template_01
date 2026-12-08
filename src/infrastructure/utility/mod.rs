//! Utility network types + snapshot (INFRA-E4-001).

mod activation_link;
mod authoring;
mod building_attach;
mod connection;
pub mod graph;

pub use activation_link::{
    facility_power_connected_from_graph, graph_node_id_at_transform, initial_utility_power_connected,
    key_is_plant, key_is_voltage_bridge, plant_reaches_consumer, power_blocked_link_ids,
    powered_utility_node_ids, powered_utility_node_ids_with_buses, reachable_utility_node_ids,
    reachable_utility_node_ids_with_buses, sync_utility_connection_power_system,
};
pub use building_attach::{
    footprint_attach_rects, power_bus_for_role, publish_power_attach_book_system,
    utility_node_cell, AttachRect, NodeCellIndex, PowerAttachBook, PowerBus, PowerBusRole,
    POWER_ATTACH_SNAP_M,
};

pub use authoring::{UtilityAuthoringMode, UtilityAuthoringTool};
pub use connection::{UtilityConnection, UtilityNetworkKind};


pub use graph::{
    fixture_utility_network_snapshot, hydrate_utility_graph_from_snapshot,
    UtilityGraph, UtilityGraphEdge,
    UtilityGraphNode, UtilityGraphPlugin,
};

use serde::{Deserialize, Serialize};

pub const UTILITY_NETWORK_SCHEMA_V1: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VoltageClass {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UtilityLink {
    pub id: u64,
    pub head: String,
    pub tail: String,
    #[serde(default)]
    pub utility_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PowerLine {
    pub link_id: u64,
    pub voltage: VoltageClass,
    /// Faction that committed the line (PG-14). Missing in old snaps → 0.
    #[serde(default)]
    pub owner_slot: u8,
}

impl PowerLine {
    #[must_use]
    pub fn new(link_id: u64, voltage: VoltageClass) -> Self {
        Self {
            link_id,
            voltage,
            owner_slot: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WaterPipe {
    pub link_id: u64,
    pub diameter_mm: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UtilityNetworkSnapshot {
    #[serde(default = "default_utility_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub nodes: Vec<String>,
    #[serde(default)]
    pub edges: Vec<UtilityLink>,
    #[serde(default)]
    pub power_lines: Vec<PowerLine>,
    #[serde(default)]
    pub water_pipes: Vec<WaterPipe>,
}

fn default_utility_schema() -> u32 {
    UTILITY_NETWORK_SCHEMA_V1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utility_network_snapshot_ron_roundtrip() {
        let snap = UtilityNetworkSnapshot {
            schema_version: UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec!["n0".into()],
            edges: vec![UtilityLink {
                id: 1,
                head: "n0".into(),
                tail: "n1".into(),
                utility_type: "power".into(),
            }],
            power_lines: vec![PowerLine {
                link_id: 1,
                voltage: VoltageClass::Medium, owner_slot: 0 }],
            water_pipes: vec![],
        };
        let ron = ron::ser::to_string(&snap).unwrap();
        let back: UtilityNetworkSnapshot = ron::from_str(&ron).unwrap();
        assert_eq!(back, snap);
    }
}
