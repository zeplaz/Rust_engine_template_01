//! PLAN-AIR-DEFENSE-v1 — radar tracks, interceptor sites, engagement (AD-1b…AD-5).
//!
//! Flights stay sole-written by [`crate::combat::ballistics`]. This module owns
//! tracks, site magazines / channels, and engagement scheduling; it only pushes
//! [`FlightLaunchQueue`] / [`FlightKillQueue`] / [`FlightGuideQueue`].

mod coverage;
mod elevation_profile;
mod engagement;
mod leak_log;
mod picture;
mod placement_preview;
mod planner;
mod scoring;
mod site_power;
mod sites;
mod terrain_los;
mod tracks;

#[cfg(test)]
mod tests_integration;

pub use coverage::{
    format_coverage_line, hidden_area_strokes, publish_air_coverage_system,
    publish_radar_mask_system, AirCoverageBandRow, AirCoverageSnapshot, RadarEye, RadarMaskView,
};
pub use elevation_profile::{
    build_elevation_profile, format_elevation_profile_block, publish_air_elevation_profiles_system,
    AirElevationProfile, AirElevationProfileBook,
};
pub use engagement::{
    closest_approach_miss_m, drain_intercept_debris_system, intercept_debris_intent,
    predict_intercept_point, proportional_nav_aim, seeded_pk_roll, step_engagement_system,
    ActiveEngagement, EngagementBook,
};
pub use leak_log::{
    diagnose_unengaged_tracks_system, record_impact_leaks_system, AirLeakEvent, AirLeakEventLog,
    AirLeakReason,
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
pub use site_power::{site_power_step, sync_air_defense_site_power_system, SiteBackupPower, AD_BACKUP_S};
pub use sites::{
    drain_air_defense_site_commands_system, ensure_air_defense_sites_system,
    AirDefenseSiteCommand, AirDefenseSiteCommandQueue, InterceptorSite, RadarKind, RadarSite,
    SiteMagazine,
};
pub use terrain_los::{
    invalidate_radar_los_cache_system, terrain_los_clear, terrain_los_clear_raw,
    terrain_sight_clear, RadarLosCache,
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
            .init_resource::<RadarLosCache>()
            .init_resource::<AirCoverageSnapshot>()
            .init_resource::<RadarMaskView>()
            .init_resource::<AirElevationProfileBook>()
            // The AI planner queues its waves here (the salvo domain drains them); apps without
            // the scenario runner still need the queue.
            .init_resource::<crate::scenario::launch_salvo::LaunchSalvoBook>()
            .init_resource::<crate::io::save::SiteMagazineHydrateState>()
            .add_systems(
                Update,
                (
                    (
                        invalidate_radar_los_cache_system,
                        ensure_air_defense_sites_system,
                        crate::io::save::try_hydrate_site_magazines_on_bundle_dir,
                        sites::sync_mobile_air_defense,
                        sync_air_defense_site_power_system,
                        drain_air_defense_site_commands_system,
                        tick_air_attack_planner_system,
                        detect_tracks_system,
                    )
                        .chain(),
                    (
                        step_engagement_system,
                        drain_intercept_debris_system,
                        diagnose_unengaged_tracks_system,
                        record_impact_leaks_system,
                        publish_air_picture_system,
                    )
                        .chain(),
                    (
                        publish_air_coverage_system,
                        publish_air_elevation_profiles_system,
                    )
                        .chain(),
                )
                    .chain()
                    .after(SimControlSystemSet::AdvanceSimTick)
                    // Push launch/guide/kill before ballistics sole-writer drains queues.
                    .before(apply_flight_queues_system),
            )
            .add_systems(
                Update,
                (
                    publish_ad_placement_preview_system,
                    publish_radar_mask_system.after(invalidate_radar_los_cache_system),
                )
                    .chain(),
            );
    }
}
