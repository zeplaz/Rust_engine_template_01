//! AD-8 — why a threat leaked / was not engaged (read by site card + Air tray).

use bevy::prelude::*;
use std::collections::VecDeque;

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
}

#[derive(Clone, Debug)]
pub struct AirLeakEvent {
    pub step: u64,
    pub track_or_flight_id: u64,
    pub site: Option<Entity>,
    pub reason: AirLeakReason,
}

#[derive(Resource, Debug, Default)]
pub struct AirLeakEventLog {
    pub events: VecDeque<AirLeakEvent>,
}

impl AirLeakEventLog {
    pub fn push(&mut self, ev: AirLeakEvent) {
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
            });
        }
        assert!(log.events.len() <= LEAK_LOG_CAP);
        assert_eq!(log.recent_for_site(site, 3).len(), 3);
    }
}
