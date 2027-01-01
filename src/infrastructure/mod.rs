//! World-layer infrastructure (transport graph, utilities, profiles).
//!
//! Epic slices: [`src/dev/plan_infrastructure_world_layers_exec_001_v1.md`](../dev/plan_infrastructure_world_layers_exec_001_v1.md).

pub mod authoring;
pub mod bridge_types;
pub mod profiles;
pub mod road_lamps;
pub mod road_tier;
pub mod settlement;
pub mod transport;
pub mod utility;

pub use authoring::CorridorAuthoringSession;
pub use profiles::{
    CorridorProfileKind, InfrastructureProfilesPlugin, ProfileRegistry, RailProfile, RoadProfile,
    DEFAULT_CORRIDOR_PROFILES_RON,
};
pub use road_tier::{road_profile_speed_mps, road_tier_table, RoadTier, RoadTierSpec, RoadTierTable};
pub use transport::InfrastructureTransportPlugin;
pub use settlement::{
    attach_settlement_to_nearest_transport_node, settlement_node_for_town, SettlementId,
    SettlementKind, SettlementNode,
};
pub use utility::{
    graph_node_id_at_transform, initial_utility_power_connected, powered_utility_node_ids,
    reachable_utility_node_ids, sync_utility_connection_power_system, PowerLine,
    power_blocked_link_ids, publish_power_attach_book_system,
    reachable_utility_node_ids_with_buses, footprint_attach_rects, AttachRect, NodeCellIndex,
    PowerAttachBook, PowerBus, PowerBusRole, POWER_ATTACH_SNAP_M,
    UtilityAuthoringMode, UtilityAuthoringTool, UtilityConnection, UtilityGraph, UtilityLink,
    UtilityNetworkKind, UtilityNetworkSnapshot, UTILITY_NETWORK_SCHEMA_V1, VoltageClass, WaterPipe,
};

