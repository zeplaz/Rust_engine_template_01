//! PLAN-FIRE-MISSION-CONTROL-v1 — Strike Package planner (authoring book + ECS runtime).

pub mod acceptance;
pub mod adapters;
pub mod book;
pub mod bootstrap;
pub mod capable;
pub mod dispatcher;
pub mod gc;
pub mod persistence;
pub mod runtime;
pub mod snapshot;
pub mod stuck;
pub mod types;
pub mod weather;

pub use adapters::emit_fire_mission_launches_system;
pub use book::{
    apply_strike_package_intents, apply_strike_package_intents_system, StrikePackageBook,
    StrikePackageIntent, StrikePackageIntentQueue,
};
pub use bootstrap::{
    ensure_fire_capable_platforms_system, ensure_fire_platform_transforms_system,
};
pub use capable::{
    ActiveMissionTask, AirSortie, AirbaseSite, ArtilleryMagazine, DeployState, DroneLoiter,
    FireCapable, LocalMissionRef, MissionTaskState,
};
pub use dispatcher::{
    activate_queued_missions_system, dispatch_strike_packages_system, tick_fire_platform_timers_system,
};
pub use runtime::{
    tick_air_sortie_system, tick_drone_loiter_system, tick_magazine_reload_gate_system,
};
pub use persistence::{
    hydrate_strike_package_overlay_system, reset_strike_package_hydrate_on_play_load,
    write_strike_package_overlay, write_strike_package_overlay_on_save_flush,
    StrikePackageHydrateState,
};
pub use snapshot::{
    publish_fire_control_snapshot_system, FireControlSnapshot, FireControlSnapshotRes,
    FireControlUiState,
};
pub use types::*;
pub use weather::{
    package_may_launch, step_fire_mission_weather_system, FireMissionOverrideAttention,
    FireMissionWeatherDump, WeatherConsequence,
};

use bevy::prelude::*;

/// Registers fire-mission resources and systems (added from [`super::CombatPlugin`]).
#[derive(Default)]
pub struct FireMissionPlugin;

impl Plugin for FireMissionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StrikePackageBook>()
            .init_resource::<StrikePackageHydrateState>()
            .init_resource::<StrikePackageIntentQueue>()
            .init_resource::<FireControlSnapshotRes>()
            .init_resource::<FireControlUiState>()
            .init_resource::<FireMissionWeatherDump>()
            .init_resource::<FireMissionOverrideAttention>()
            .add_systems(
                Update,
                (
                    ensure_fire_capable_platforms_system,
                    ensure_fire_platform_transforms_system
                        .after(ensure_fire_capable_platforms_system),
                    apply_strike_package_intents_system.after(ensure_fire_platform_transforms_system),
                    stuck::remember_strike_aim_system.after(apply_strike_package_intents_system),
                    stuck::end_impossible_strikes_system.after(stuck::remember_strike_aim_system),
                    stuck::finish_destroyed_targets_system.after(stuck::end_impossible_strikes_system),
                    stuck::wait_for_dry_ground_system.after(stuck::finish_destroyed_targets_system),
                    stuck::release_ended_fire_tasks_system.after(stuck::wait_for_dry_ground_system),
                    step_fire_mission_weather_system.after(stuck::release_ended_fire_tasks_system),
                    dispatch_strike_packages_system.after(step_fire_mission_weather_system),
                    activate_queued_missions_system.after(dispatch_strike_packages_system),
                    tick_fire_platform_timers_system.after(activate_queued_missions_system),
                    emit_fire_mission_launches_system.after(tick_fire_platform_timers_system),
                    tick_magazine_reload_gate_system.after(emit_fire_mission_launches_system),
                    tick_drone_loiter_system.after(emit_fire_mission_launches_system),
                    tick_air_sortie_system.after(emit_fire_mission_launches_system),
                    gc::gc_one_shot_strike_packages_system.after(emit_fire_mission_launches_system),
                    publish_fire_control_snapshot_system.after(tick_air_sortie_system),
                )
                    .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick)
                    .in_set(crate::strategic::StrategicFieldPipeline::ZoneAndReadModel),
            )
            .add_systems(
                Update,
                (
                    write_strike_package_overlay_on_save_flush,
                    reset_strike_package_hydrate_on_play_load
                        .after(crate::io::save::drain_play_load_pending_system)
                        .before(crate::io::save::apply_play_hydrate_reset_b_system),
                    // Restored formations are platforms again only once the bootstrap has run.
                    hydrate_strike_package_overlay_system
                        .after(reset_strike_package_hydrate_on_play_load)
                        .after(ensure_fire_capable_platforms_system)
                        .before(apply_strike_package_intents_system),
                ),
            );
    }
}
