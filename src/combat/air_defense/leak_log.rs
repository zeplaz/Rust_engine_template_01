//! AD-8 — why a threat leaked / was not engaged (read by site card + Air tray).

use bevy::prelude::*;
use std::collections::{BTreeMap, VecDeque};

use super::engagement::EngagementBook;
use super::sites::{InterceptorSite, SiteMagazine};
use super::tracks::{AirTrackBook, TrackQuality};
use crate::systems::sim_control::SimStepClock;

const LEAK_LOG_CAP: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirLeakReason {
    OutOfEnvelope,
    ChannelsFull,
    NoRounds,
    WeaponsHold,
    NoSite,
    KinematicMiss,
    FuzePk,
    ImpactLeak,
}

impl AirLeakReason {
    /// Stable machine key (dump / charts).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::OutOfEnvelope => "OutOfEnvelope",
            Self::ChannelsFull => "ChannelsFull",
            Self::NoRounds => "NoRounds",
            Self::WeaponsHold => "WeaponsHold",
            Self::NoSite => "NoSite",
            Self::KinematicMiss => "KinematicMiss",
            Self::FuzePk => "FuzePk",
            Self::ImpactLeak => "ImpactLeak",
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OutOfEnvelope => "out of envelope",
            Self::ChannelsFull => "channels full",
            Self::NoRounds => "no rounds",
            Self::WeaponsHold => "weapons hold",
            Self::NoSite => "no site",
            Self::KinematicMiss => "kinematic miss",
            Self::FuzePk => "fuze / Pk",
            Self::ImpactLeak => "impact leak",
        }
    }

    /// Player-facing reason + short fix hint (§11.4).
    #[must_use]
    pub const fn player_line(self) -> &'static str {
        match self {
            Self::NoSite => "no site — build under the corridor",
            Self::OutOfEnvelope => "out of envelope — move forward / ABM for arcs",
            Self::ChannelsFull => "channels full — saturation",
            Self::NoRounds => "no rounds — resupply route",
            Self::WeaponsHold => "weapons hold — set weapons free",
            Self::KinematicMiss => "kinematic miss — head-on siting / faster class",
            Self::FuzePk => "fuze / Pk — salvo of 2",
            Self::ImpactLeak => "impact leak — threat reached target",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AirLeakEvent {
    pub step: u64,
    pub track_or_flight_id: u64,
    pub site: Option<Entity>,
    pub reason: AirLeakReason,
    /// Threat position (world metres XZ) when the reason was logged; `None` when unknown.
    pub pos_m: Option<Vec2>,
}

#[derive(Resource, Debug, Default)]
pub struct AirLeakEventLog {
    pub events: VecDeque<AirLeakEvent>,
    /// Every push since start, by [`AirLeakReason::code`]. Unengaged tracks are logged once per
    /// sim step they stay unengaged, so these are track-steps, not distinct threats.
    pub pushed_by_reason: BTreeMap<&'static str, u64>,
}

impl AirLeakEventLog {
    pub fn push(&mut self, ev: AirLeakEvent) {
        *self.pushed_by_reason.entry(ev.reason.code()).or_default() += 1;
        if self.events.len() >= LEAK_LOG_CAP {
            self.events.pop_front();
        }
        self.events.push_back(ev);
    }

    /// Recent reasons for one site (or any if `site` is None).
    #[must_use]
    pub fn recent_for_site(&self, site: Entity, max: usize) -> Vec<&AirLeakEvent> {
        self.events
            .iter()
            .rev()
            .filter(|e| e.site.is_none_or(|s| s == site))
            .take(max)
            .collect()
    }
}

/// Record ground impacts as ⛔ ImpactLeak (pairs with AD leak counters).
pub fn record_impact_leaks_system(
    clock: Res<SimStepClock>,
    flights: Res<crate::combat::ballistics::BallisticFlightBook>,
    mut log: ResMut<AirLeakEventLog>,
    mut last_impacts: Local<u64>,
) {
    if flights.impacts <= *last_impacts {
        return;
    }
    let delta = flights.impacts - *last_impacts;
    *last_impacts = flights.impacts;
    let now = clock.steps;
    for _ in 0..delta.min(8) {
        log.push(AirLeakEvent {
            step: now,
            track_or_flight_id: 0,
            site: None,
            reason: AirLeakReason::ImpactLeak,
            pos_m: None,
        });
    }
}

/// Diagnose FC tracks that remain unengaged this step (narrow; reads after engagement).
pub fn diagnose_unengaged_tracks_system(
    clock: Res<SimStepClock>,
    tracks: Res<AirTrackBook>,
    book: Res<EngagementBook>,
    sites: Query<(Entity, &Transform, &InterceptorSite, &SiteMagazine)>,
    mut log: ResMut<AirLeakEventLog>,
) {
    if clock.due == 0 {
        return;
    }
    let now = clock.steps;
    for t in tracks.tracks.iter().filter(|t| t.quality >= TrackQuality::Engage) {
        if book.committed_threats.contains(&t.flight_id) {
            continue;
        }
        if book.active.iter().any(|e| e.threat_flight_id == t.flight_id) {
            continue;
        }
        let reason = diagnose_skip(t.owner_faction, t.pos_m, t.alt_m, &sites);
        log.push(AirLeakEvent {
            step: now,
            track_or_flight_id: t.flight_id,
            site: reason.1,
            reason: reason.0,
            pos_m: Some(t.pos_m),
        });
    }
}

fn diagnose_skip(
    owner_faction: u8,
    track_pos: Vec2,
    track_alt: f32,
    sites: &Query<(Entity, &Transform, &InterceptorSite, &SiteMagazine)>,
) -> (AirLeakReason, Option<Entity>) {
    let mut saw_hold = false;
    let mut saw_channels = false;
    let mut saw_rounds = false;
    let mut saw_envelope = false;
    let mut any = false;
    let mut sample: Option<Entity> = None;
    for (e, xf, site, mag) in sites.iter() {
        if site.faction_slot != owner_faction || !site.powered {
            continue;
        }
        any = true;
        sample = Some(e);
        if site.weapons_hold {
            saw_hold = true;
            continue;
        }
        if site.free_channels() == 0 {
            saw_channels = true;
            continue;
        }
        if mag.rounds == 0 {
            saw_rounds = true;
            continue;
        }
        let pos = Vec2::new(xf.translation.x, xf.translation.z);
        let range = (track_pos - pos).length();
        let in_range = range >= site.kind.min_range_m() && range <= site.kind.max_range_m();
        let in_alt = track_alt >= site.kind.min_alt_m() && track_alt <= site.kind.max_alt_m();
        if !(in_range && in_alt) {
            saw_envelope = true;
            continue;
        }
        // Capable but still unengaged (reaction delay etc.) — treat as channels/reaction.
        saw_channels = true;
    }
    if !any {
        return (AirLeakReason::NoSite, None);
    }
    if saw_hold && !saw_channels && !saw_rounds && !saw_envelope {
        return (AirLeakReason::WeaponsHold, sample);
    }
    if saw_rounds && !saw_channels {
        return (AirLeakReason::NoRounds, sample);
    }
    if saw_channels {
        return (AirLeakReason::ChannelsFull, sample);
    }
    if saw_envelope {
        return (AirLeakReason::OutOfEnvelope, sample);
    }
    if saw_hold {
        return (AirLeakReason::WeaponsHold, sample);
    }
    (AirLeakReason::NoSite, sample)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::air_defense::sites::{InterceptorSite, SiteMagazine};
    use crate::combat::air_defense::tracks::{AirTrack, AirTrackBook, TrackQuality};
    use crate::combat::ballistics::InterceptorKind;
    use crate::combat::flight_kinematics::FlightClass;
    use crate::systems::sim_control::SimStepClock;

    #[test]
    fn leak_log_caps_and_filters() {
        let mut log = AirLeakEventLog::default();
        let site = Entity::from_bits(7);
        for i in 0..60 {
            log.push(AirLeakEvent {
                step: i,
                track_or_flight_id: i,
                site: Some(site),
                reason: AirLeakReason::NoRounds,
                pos_m: None,
            });
        }
        assert!(log.events.len() <= LEAK_LOG_CAP);
        assert_eq!(log.pushed_by_reason.get("NoRounds"), Some(&60));
        assert_eq!(log.recent_for_site(site, 3).len(), 3);
    }

    fn push_engage_track(book: &mut AirTrackBook, flight_id: u64, pos: Vec2, alt: f32) {
        book.tracks.push(AirTrack {
            id: flight_id,
            flight_id,
            faction_slot: 1,
            owner_faction: 0,
            pos_m: pos,
            alt_m: alt,
            vel_xz: Vec2::new(-100.0, 0.0),
            class_guess: FlightClass::CruiseSubsonic,
            quality: TrackQuality::Engage,
            last_update_step: 1,
            dwell: 1,
            from_ew: false,
            from_fc: true,
            is_decoy_suspect: false,
        });
    }

    fn ladder_app() -> App {
        let mut app = App::new();
        app.init_resource::<AirTrackBook>()
            .init_resource::<EngagementBook>()
            .init_resource::<AirLeakEventLog>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, diagnose_unengaged_tracks_system);
        app
    }

    fn tick_due(app: &mut App) {
        app.world_mut().resource_mut::<SimStepClock>().due = 1;
        app.world_mut().resource_mut::<SimStepClock>().steps += 1;
        app.update();
    }

    fn last_reason(app: &App) -> AirLeakReason {
        app.world()
            .resource::<AirLeakEventLog>()
            .events
            .back()
            .expect("expected leak event")
            .reason
    }

    #[test]
    fn ladder_no_site() {
        let mut app = ladder_app();
        push_engage_track(
            &mut app.world_mut().resource_mut::<AirTrackBook>(),
            1,
            Vec2::new(1_000.0, 0.0),
            50.0,
        );
        tick_due(&mut app);
        assert_eq!(last_reason(&app), AirLeakReason::NoSite);
    }

    #[test]
    fn ladder_weapons_hold() {
        let mut app = ladder_app();
        let mut site = InterceptorSite::new(InterceptorKind::SamShort, 0);
        site.weapons_hold = true;
        app.world_mut().spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            site,
            SiteMagazine::fresh(InterceptorKind::SamShort),
        ));
        push_engage_track(
            &mut app.world_mut().resource_mut::<AirTrackBook>(),
            2,
            Vec2::new(2_000.0, 0.0),
            50.0,
        );
        tick_due(&mut app);
        assert_eq!(last_reason(&app), AirLeakReason::WeaponsHold);
    }

    #[test]
    fn ladder_no_rounds() {
        let mut app = ladder_app();
        let mut mag = SiteMagazine::fresh(InterceptorKind::SamShort);
        mag.rounds = 0;
        app.world_mut().spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            InterceptorSite::new(InterceptorKind::SamShort, 0),
            mag,
        ));
        push_engage_track(
            &mut app.world_mut().resource_mut::<AirTrackBook>(),
            3,
            Vec2::new(2_000.0, 0.0),
            50.0,
        );
        tick_due(&mut app);
        assert_eq!(last_reason(&app), AirLeakReason::NoRounds);
    }

    #[test]
    fn ladder_channels_full() {
        let mut app = ladder_app();
        let mut site = InterceptorSite::new(InterceptorKind::SamShort, 0);
        site.channels_busy = site.channels_total;
        app.world_mut().spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            site,
            SiteMagazine::fresh(InterceptorKind::SamShort),
        ));
        push_engage_track(
            &mut app.world_mut().resource_mut::<AirTrackBook>(),
            4,
            Vec2::new(2_000.0, 0.0),
            50.0,
        );
        tick_due(&mut app);
        assert_eq!(last_reason(&app), AirLeakReason::ChannelsFull);
    }

    #[test]
    fn ladder_out_of_envelope_altitude() {
        let mut app = ladder_app();
        app.world_mut().spawn((
            Transform::from_xyz(0.0, 0.0, 0.0),
            InterceptorSite::new(InterceptorKind::SamShort, 0),
            SiteMagazine::fresh(InterceptorKind::SamShort),
        ));
        // SHORAD max alt is low — put track way above envelope.
        push_engage_track(
            &mut app.world_mut().resource_mut::<AirTrackBook>(),
            5,
            Vec2::new(2_000.0, 0.0),
            50_000.0,
        );
        tick_due(&mut app);
        assert_eq!(last_reason(&app), AirLeakReason::OutOfEnvelope);
    }
}
