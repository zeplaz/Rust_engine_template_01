//! Power line draw tool — path input, routing, commit to [`UtilityGraph`].

mod commit;
mod cut_input;
mod damage;
mod ghost;
pub mod grid_builders;
pub mod player_hookup;
#[cfg(test)]
mod grid_e2e_tests;
pub mod hookup;
mod input;
mod look;
mod node_damage;
mod placement;
mod register;
mod repair;
mod request;
mod routing;
mod service_drop;
mod snap;
mod works;

pub use cut_input::{
    power_line_cut_input_wired, power_line_demolish_cut_system,
    preview_power_cut_hover_system, PowerCutPreview, PowerLineCutToast,
};
pub use damage::{
    cut_power_line_segment, damage_power_line_segment, power_line_conduct_fraction,
    power_line_load_fraction, preview_island_offline_from_cut,
    register_power_segments_from_graph_system, sync_power_damage_to_presentation_system,
    PowerLineDamageBook, PowerLineSegmentHealth,
};
pub use node_damage::{
    blocked_links_from_destroyed_nodes, damage_power_node, knockout_power_node,
    knockout_preview_message, nearest_knockout_node, preview_island_offline_from_node_knockout,
    register_power_nodes_from_graph_system, restore_power_node,
    power_node_blast_damage_system,
    sync_power_node_damage_to_presentation_system, PowerNodeDamageBook, PowerNodeHealth,
    PowerNodeKind,
};
pub use repair::{
    tick_power_repair_queue_system, PowerRepairJob,
    PowerRepairQueue, POWER_REPAIR_PARTS_PER_SEGMENT, POWER_REPAIR_TICKS_PER_JOB,
};

pub use commit::{
    commit_power_line_to_utility_graph, commit_power_line_to_utility_graph_with_works,
    commit_power_segments, node_key_for_world, node_metres_from_key,
};
pub use service_drop::{
    drain_power_service_drops_system, queue_service_drops_for_new_sites_system,
    PowerServiceDropCommand,
};
pub use hookup::{
    drop_voltage_for, plan_power_hookup, GridLoad, GridSite, GridYard, HookupAction, HookupTuning,
    HookupView, YardKind,
};
pub use grid_builders::{
    hookup_commands, lay_prebuilt_power_grid_system, site_box_m, site_grid_role, PowerHookupInputs,
    PrebuiltInfrastructure, SiteGridRole, SUBSTATION_CATALOG, TRANSFORMER_CATALOG,
};
pub use hookup::place_site_beside;
pub use request::{
    apply_power_line_requests_system, PowerGridBuildLog, PowerLineRequest, PowerLineSource,
};
pub use routing::{route_power_xz, PowerBlockRect, PowerLineBlockers};
pub use register::{
    building_node_key, register_utility_building_on_graph,
    register_utility_buildings_on_graph_system,
};
pub use works::{
    supply_power_works_system,
    sync_power_works_sites_system, PowerLineWorksBook,
    PowerWorksStage,
};

pub use input::{
    power_line_path_input_system, power_line_routing_mode_hotkey_system,
    sync_power_line_build_preview, sync_power_line_from_build_tool,
    sync_power_line_preview_overlay_system, update_power_line_path_preview_system,
};
pub use look::{
    draw_cable_for_stage, draw_poles_for_stage, intermediate_pole_tiles, pole_height_3d,
    pole_mark_size, sag_amount_2d, sag_amount_3d, sag_polyline_2d, sag_polyline_3d,
    CABLE_SAG_SAMPLES,
};
pub use placement::{ActivePowerLinePlacement, PowerLineRoutingMode, PowerPathSummary};

