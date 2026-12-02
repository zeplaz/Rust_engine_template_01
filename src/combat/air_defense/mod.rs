//! PLAN-AIR-DEFENSE-v1 — radar tracks, interceptor sites, engagement (AD-1b…AD-5).
//!
//! Flights stay sole-written by [`crate::combat::ballistics`]. This module owns
//! tracks, site magazines / channels, and engagement scheduling; it only pushes
//! [`FlightLaunchQueue`] / [`FlightKillQueue`] / [`FlightGuideQueue`].

mod engagement;
mod leak_log;
mod picture;
mod placement_preview;
mod planner;
mod scoring;
mod sites;
mod tracks;

#[cfg(test)]
mod tests_integration;

pub use engagement::{
    closest_approach_miss_m, predict_intercept_point, proportional_nav_aim, seeded_pk_roll,
    step_engagement_system, ActiveEngagement, EngagementBook,
};
pub use leak_log::{
    diagnose_unengaged_tracks_system, AirLeakEvent, AirLeakEventLog, AirLeakReason,
};
pub use picture::{
    flight_class_short, format_air_pill_line, format_air_tray_body, publish_air_picture_system,
    AirAltitudeBand, AirPictureSiteRow, AirPictureSnapshot, AirPictureSummary, AirPictureTrackRow,
    AirTrackLifecycle,
};
pub use placement_preview::{
    publish_ad_placement_preview_system, AirDefensePlacementPreview,
};
pub use planner::{
    plan_ai_salvo_wave, tick_air_attack_planner_system, AirAttackMode, AirAttackPlanner,
    AirAttackTarget, DEFAULT_ATTACK_SEED,
};
pub use scoring::{
    class_catalog_id, in_band, kill_rate_band, kill_rate_for_class, overall_kill_rate,
    rounds_per_kill, AdPlacementFamily, KillRateBand,
};
pub use sites::{
    drain_air_defense_site_commands_system, ensure_air_defense_sites_system,
    AirDefenseSiteCommand, AirDefenseSiteCommandQueue, InterceptorSite, RadarKind, RadarSite,
    SiteMagazine,
};
pub use tracks::{
    detect_tracks_system, radar_horizon_m, AirTrack, AirTrackBook, TrackQuality, RCS_REF_M2,
};

use bevy::prelude::*;

use crate::combat::ballistics::apply_flight_queues_system;
use crate::systems::sim_control::SimControlSystemSet;

pub struct AirDefensePlugin;

impl Plugin for AirDefensePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AirTrackBook>()
            .init_resource::<EngagementBook>()
            .init_resource::<AirAttackPlanner>()
            .init_resource::<AirPictureSnapshot>()
            .init_resource::<AirLeakEventLog>()
            .init_resource::<AirDefenseSiteCommandQueue>()
            .init_resource::<AirDefensePlacementPreview>()
            .add_systems(
                Update,
                (
                    ensure_air_defense_sites_system,
                    drain_air_defense_site_commands_system,
                    tick_air_attack_planner_system,
                    detect_tracks_system,
                    step_engagement_system,
                    diagnose_unengaged_tracks_system,
                    publish_air_picture_system,
                )
                    .chain()
                    .after(SimControlSystemSet::AdvanceSimTick)
                    // Push launch/guide/kill before ballistics sole-writer drains queues.
                    .before(apply_flight_queues_system),
            )
            .add_systems(Update, publish_ad_placement_preview_system);
    }
}
