//! AD-2…4 smoke: radar detects → SAM engages → kill or leak.

use bevy::prelude::*;

use super::*;
use crate::combat::ballistics::{
    apply_flight_queues_system, step_ballistic_flights, BallisticFlightBook, BallisticKind,
    FlightGuideQueue, FlightKillQueue, FlightLaunchQueue, FlightLaunchRequest, InterceptorKind,
};
use crate::combat::flight_kinematics::FlightClass;
use crate::combat::missile_catalog::AirDefenseCounters;
use crate::systems::sim_control::SimStepClock;

#[test]
fn shorad_engages_nearby_cruise() {
    let mut app = App::new();
    app.init_resource::<BallisticFlightBook>()
        .init_resource::<FlightLaunchQueue>()
        .init_resource::<FlightKillQueue>()
        .init_resource::<FlightGuideQueue>()
        .init_resource::<AirTrackBook>()
        .init_resource::<EngagementBook>()
        .init_resource::<RadarLosCache>()
        .init_resource::<AirDefenseCounters>()
        .init_resource::<SimStepClock>()
        .init_resource::<crate::audio::AudioOneShotQueue>()
        .add_systems(
            Update,
            (
                detect_tracks_system,
                step_engagement_system,
                drain_intercept_debris_system,
                apply_flight_queues_system,
                step_ballistic_flights,
            )
                .chain(),
        );

    // SHORAD (low-alt envelope) at origin; threat inbound from +X at cruise altitude.
    app.world_mut().spawn((
        Transform::from_xyz(0.0, 0.0, 0.0),
        RadarSite::fire_control(0, InterceptorKind::SamShort),
        InterceptorSite::new(InterceptorKind::SamShort, 0),
        SiteMagazine::fresh(InterceptorKind::SamShort),
    ));

    {
        let world = app.world_mut();
        world.resource_mut::<BallisticFlightBook>().spawn_from_request(
            FlightLaunchRequest {
                origin: Vec2::new(5_000.0, 0.0),
                target: Vec2::new(-500.0, 0.0),
                speed_m_per_step: 180.0,
                blast_radius_m: 40.0,
                peak_damage: 100.0,
                penetration_m: 2.0,
                kind: BallisticKind::Missile,
                class: FlightClass::CruiseSubsonic,
                faction_slot: 1,
                launcher_id: None,
                wind: None,
                interceptor: None,
                is_decoy: false,
                manoeuvre_amp_m: 0.0,
            },
        );
    }

    let mut intercepted = false;
    for _ in 0..80 {
        {
            app.world_mut().resource_mut::<SimStepClock>().due = 1;
            app.world_mut().resource_mut::<SimStepClock>().steps += 1;
        }
        app.update();
        let c = app.world().resource::<AirDefenseCounters>();
        if c.intercepted_by_class.values().sum::<u64>() > 0 {
            intercepted = true;
            break;
        }
        let book = app.world().resource::<BallisticFlightBook>();
        if book.impacts > 0 {
            break;
        }
    }
    let c = app.world().resource::<AirDefenseCounters>();
    assert!(
        intercepted || c.engaged > 0,
        "expected engage/intercept; detected={} engaged={} kills={}",
        c.detected,
        c.engaged,
        app.world().resource::<BallisticFlightBook>().kills
    );
}

#[test]
fn medium_sam_engages_valley_scale_cruise() {
    let mut app = App::new();
    app.init_resource::<BallisticFlightBook>()
        .init_resource::<FlightLaunchQueue>()
        .init_resource::<FlightKillQueue>()
        .init_resource::<FlightGuideQueue>()
        .init_resource::<AirTrackBook>()
        .init_resource::<EngagementBook>()
        .init_resource::<RadarLosCache>()
        .init_resource::<AirDefenseCounters>()
        .init_resource::<SimStepClock>()
        .init_resource::<crate::audio::AudioOneShotQueue>()
        .add_systems(
            Update,
            (
                detect_tracks_system,
                step_engagement_system,
                drain_intercept_debris_system,
                apply_flight_queues_system,
                step_ballistic_flights,
            )
                .chain(),
        );

    // Dam-valley geometry: site ~1.2 km off the corridor (inside old 3 km floor).
    app.world_mut().spawn((
        Transform::from_xyz(0.0, 0.0, 0.0),
        RadarSite::fire_control(0, InterceptorKind::SamMedium),
        InterceptorSite::new(InterceptorKind::SamMedium, 0),
        SiteMagazine::fresh(InterceptorKind::SamMedium),
    ));

    {
        let world = app.world_mut();
        world.resource_mut::<BallisticFlightBook>().spawn_from_request(
            FlightLaunchRequest {
                origin: Vec2::new(1_200.0, 800.0),
                target: Vec2::new(1_200.0, -800.0),
                speed_m_per_step: 180.0,
                blast_radius_m: 40.0,
                peak_damage: 100.0,
                penetration_m: 2.0,
                kind: BallisticKind::Missile,
                class: FlightClass::CruiseSubsonic,
                faction_slot: 1,
                launcher_id: None,
                wind: None,
                interceptor: None,
                is_decoy: false,
                manoeuvre_amp_m: 0.0,
            },
        );
    }

    let mut engaged = false;
    let mut intercepted = false;
    for _ in 0..120 {
        {
            app.world_mut().resource_mut::<SimStepClock>().due = 1;
            app.world_mut().resource_mut::<SimStepClock>().steps += 1;
        }
        app.update();
        let c = app.world().resource::<AirDefenseCounters>();
        if c.engaged > 0 {
            engaged = true;
        }
        if c.intercepted_by_class.values().sum::<u64>() > 0 {
            intercepted = true;
            break;
        }
        if app.world().resource::<BallisticFlightBook>().impacts > 0 {
            break;
        }
    }
    assert!(
        engaged,
        "medium SAM must engage valley-scale cruise (min-range floor); detected={} engaged={}",
        app.world().resource::<AirDefenseCounters>().detected,
        app.world().resource::<AirDefenseCounters>().engaged
    );
    let _ = intercepted;
}
