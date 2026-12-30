//! Wires [`crate::engine::NavSets`] **after** transport cost cache — damage / speed adjustments before motion.
//!
//! Step pack: `prompts/matrix/engine_bevy/runbook/s2_schedule_navigation_steps_v1.md`.

use crate::engine::NavSets;
use crate::economy::logistics::orders::plugin::{
    apply_logistics_order_requests_system, step_logistics_orders_system,
};
use crate::systems::transport::TransportSchedule;
use bevy::prelude::*;

pub struct NavigationSchedulePlugin;

impl Plugin for NavigationSchedulePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::systems::navigation::LogisticsGridPathScratch>()
            // PH-2: mover grid + nav tile field (sole writers below, before steering).
            .init_resource::<crate::systems::navigation::MoverSpatialGrid>()
            .init_resource::<crate::systems::navigation::NavTileIndex>()
            .configure_sets(
                Update,
                (
                    NavSets::DamageSpeedAdjustment.after(TransportSchedule::CostCache),
                    NavSets::MotionCalculation.after(NavSets::DamageSpeedAdjustment),
                ),
            )
            .init_resource::<crate::economy::logistics::orders::SiteLegRouteBook>()
            .init_resource::<crate::economy::logistics::road_flow::RoadFlowBook>()
            .init_resource::<crate::systems::navigation::offroad_speed::OffroadSpeedField>()
            .init_resource::<crate::systems::navigation::offroad_speed::PavedTiles>()
            .init_resource::<crate::economy::logistics::track_wear::TrackWearBook>()
            .init_resource::<crate::economy::logistics::orders::SiteRailLegBook>()
            .init_resource::<crate::economy::logistics::rail_dispatch::RailSignalFrame>()
            .init_resource::<crate::economy::logistics::intermodal::IntermodalBook>()
            .init_resource::<crate::economy::logistics::level_crossings::LevelCrossingBook>()
            .init_resource::<crate::economy::logistics::road_condition::RoadConditionBook>()
            .init_resource::<crate::economy::logistics::road_condition::RoadMendQueue>()
            .init_resource::<crate::construction::corridor_works::road_repair::RoadRepairQueue>()
            .add_message::<crate::construction::corridor_works::road_repair::RoadRepairRequest>()
            .add_message::<crate::construction::corridor_works::road_repair::RoadRepairCancel>()
            // The intermodal planner sends order requests (no-op when the orders plugin added it).
            .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
            // Worn tracks are placed through the construction queue (no-op when construction added it).
            .init_resource::<crate::construction::ConstructionPlanQueue>()
            .add_systems(
                Startup,
                crate::systems::navigation::load_logistics_path_concerns_on_startup,
            )
            .add_systems(
                Update,
                (
                    // RD-4: traffic from last frame's legs feeds this frame's planning.
                    // RD-7: level crossings (priced by the trains running) feed road traffic time.
                    crate::economy::logistics::level_crossings::publish_level_crossings_system
                        .before(crate::economy::logistics::road_flow::publish_road_flow_system),
                    // RD-10: mud, flood erosion and blast damage feed road traffic time.
                    crate::economy::logistics::road_condition::publish_road_condition_system
                        .before(crate::economy::logistics::road_flow::publish_road_flow_system),
                    // Repairs read the damage just published; finished ones are drained on its next run.
                    crate::construction::corridor_works::road_repair::tend_road_repairs_system
                        .after(crate::economy::logistics::road_condition::publish_road_condition_system),
                    crate::economy::logistics::road_flow::publish_road_flow_system
                        .before(crate::systems::navigation::plan_site_leg_routes_system),
                    // RD-2: off-road speed per tile, read by the leg planner (and formations).
                    crate::systems::navigation::offroad_speed::publish_paved_tiles_system
                        .before(crate::systems::navigation::offroad_speed::publish_offroad_speed_field_system),
                    crate::systems::navigation::offroad_speed::publish_offroad_speed_field_system
                        .before(crate::systems::navigation::plan_site_leg_routes_system),
                    crate::systems::navigation::plan_site_leg_routes_system
                        .after(apply_logistics_order_requests_system)
                        .before(step_logistics_orders_system),
                    // RD-7: rail routes between freight yards (train trip times + drawing).
                    crate::systems::navigation::rail_legs::plan_rail_legs_system
                        .before(crate::systems::navigation::sync_truck_motion_waypoints_system),
                    crate::systems::navigation::rail_legs::publish_rail_signal_frame_system
                        .after(crate::systems::navigation::rail_legs::plan_rail_legs_system),
                    // RD-7: long hauls with yards at both ends go by rail (and back on loss).
                    crate::economy::logistics::intermodal::plan_intermodal_system
                        .after(crate::systems::navigation::rail_legs::plan_rail_legs_system),
                    crate::systems::navigation::sync_truck_motion_waypoints_system
                        .after(step_logistics_orders_system),
                    // Legacy presentation: smooth draw fraction between order ticks.
                    crate::systems::navigation::advance_truck_draw_fraction_system
                        .after(crate::systems::navigation::sync_truck_motion_waypoints_system),
                    // RD-5: traffic wears tracks; well-worn runs along legs become Track roads.
                    (
                        crate::economy::logistics::track_wear::accumulate_track_wear_system,
                        crate::economy::logistics::track_wear::form_worn_tracks_system,
                    )
                        .chain()
                        .after(crate::systems::navigation::plan_site_leg_routes_system),
                    crate::systems::navigation::mover_grid::rebuild_mover_spatial_grid_system
                        .before(crate::systems::navigation::potential_field_navigation_system),
                    crate::systems::navigation::mover_grid::index_nav_tiles_system
                        .before(crate::systems::navigation::potential_field_navigation_system),
                    crate::systems::navigation::potential_field_navigation_system
                        .after(crate::systems::navigation::sync_truck_motion_waypoints_system),
                )
                    .in_set(NavSets::MotionCalculation),
            );
    }
}
