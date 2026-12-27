//! AD-4 — engagement scheduler, PN aim, seeded Pk end-game.

use bevy::prelude::*;

use super::leak_log::{AirLeakEvent, AirLeakEventLog, AirLeakReason};
use super::sites::{InterceptorSite, SiteMagazine};
use super::tracks::{AirTrack, AirTrackBook, TrackQuality};
use crate::combat::ballistics::{
    BallisticFlight, BallisticFlightBook, BallisticKind, FlightGuideQueue, FlightGuideRequest,
    FlightKillQueue, FlightKillReason, FlightKillRequest, FlightLaunchQueue, FlightLaunchRequest,
    InterceptorKind,
};
use crate::combat::capability_toe::MissileClass;
use crate::combat::flight_kinematics::FlightClass;
use crate::combat::missile_catalog::AirDefenseCounters;
use crate::combat::missile_supply::MissilePackage;
use crate::construction::{BlastIntent, BlastIntentQueue};
use crate::systems::sim_control::SimStepClock;

/// Fragment blast vs intact warhead (decision 12-01: light-to-moderate).
const DEBRIS_RADIUS_FRAC: f32 = 0.35;
const DEBRIS_DAMAGE_FRAC: f32 = 0.25;
const DEBRIS_PEN_FRAC: f32 = 0.15;
/// Altitude stretch: +100% radius per km, capped at ×3.
const DEBRIS_ALT_SPREAD_PER_KM: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct ActiveEngagement {
    pub track_id: u64,
    pub threat_flight_id: u64,
    pub interceptor_flight_id: u64,
    pub site: Entity,
    pub kind: InterceptorKind,
    pub launched_step: u64,
    pub closest_miss_m: f32,
}

#[derive(Resource, Default, Debug)]
pub struct EngagementBook {
    pub active: Vec<ActiveEngagement>,
    /// Threat flight ids already allocated a channel this picture.
    pub committed_threats: Vec<u64>,
    /// Pending fragment blasts from successful intercepts (drained → `BlastIntentQueue`).
    pub pending_debris: Vec<BlastIntent>,
}

/// Build a reduced fragment blast under the kill point (altitude stretches fall-out).
#[must_use]
pub fn intercept_debris_intent(threat: &BallisticFlight) -> BlastIntent {
    let alt_km = (threat.pos3.y.max(0.0) / 1_000.0).min(2.0);
    let spread = 1.0 + alt_km * DEBRIS_ALT_SPREAD_PER_KM;
    BlastIntent {
        center_xz: threat.pos,
        radius_m: (threat.blast_radius * DEBRIS_RADIUS_FRAC * spread).max(0.5),
        damage: threat.peak_damage * DEBRIS_DAMAGE_FRAC,
        penetration_m: threat.penetration_m * DEBRIS_PEN_FRAC,
        source_flight: threat.id,
    }
}

/// Drain intercept debris into the construction blast funnel (narrow sole writer).
pub fn drain_intercept_debris_system(
    mut book: ResMut<EngagementBook>,
    mut blasts: Option<ResMut<BlastIntentQueue>>,
) {
    let Some(blasts) = blasts.as_mut() else {
        return;
    };
    for intent in book.pending_debris.drain(..) {
        blasts.enqueue(intent);
    }
}

/// Forward-sim intercept point (constant vel threat, interceptor speed).
#[must_use]
pub fn predict_intercept_point(
    interceptor_origin: Vec2,
    interceptor_speed: f32,
    threat_pos: Vec2,
    threat_vel: Vec2,
) -> Vec2 {
    let speed = interceptor_speed.max(1.0);
    let mut aim = threat_pos;
    for _ in 0..6 {
        let dist = (aim - interceptor_origin).length();
        let t = dist / speed;
        aim = threat_pos + threat_vel * t;
    }
    aim
}

/// PN aim: N=3–4 toward predicted collision; lateral accel capped by interceptor.
#[must_use]
pub fn proportional_nav_aim(
    interceptor_pos: Vec2,
    interceptor_vel: Vec2,
    threat_pos: Vec2,
    threat_vel: Vec2,
    max_lat_accel: f32,
    dt: f32,
) -> Vec2 {
    let r = threat_pos - interceptor_pos;
    let v = threat_vel - interceptor_vel;
    let r2 = r.length_squared().max(1.0);
    // LOS rate proxy in 2D.
    let los_rate = (r.x * v.y - r.y * v.x) / r2;
    let closing = -r.dot(v) / r.length().max(1.0);
    let n = 3.5_f32;
    let cmd = n * closing * los_rate;
    let lat = cmd.clamp(-max_lat_accel, max_lat_accel);
    let along = interceptor_vel.normalize_or_zero();
    let perp = Vec2::new(-along.y, along.x);
    let new_vel = interceptor_vel + perp * lat * dt;
    interceptor_pos + new_vel.normalize_or_zero() * interceptor_vel.length().max(1.0) * 2.0
}

/// Closest-approach miss distance for two constant-velocity particles over `horizon_s`.
#[must_use]
pub fn closest_approach_miss_m(
    a_pos: Vec2,
    a_vel: Vec2,
    b_pos: Vec2,
    b_vel: Vec2,
    horizon_s: f32,
) -> f32 {
    let r = a_pos - b_pos;
    let v = a_vel - b_vel;
    let vv = v.length_squared();
    let t = if vv < 1e-6 {
        0.0
    } else {
        (-r.dot(v) / vv).clamp(0.0, horizon_s.max(0.0))
    };
    (r + v * t).length()
}

/// Deterministic Pk roll in [0,1) from flight ids + step.
#[must_use]
pub fn seeded_pk_roll(interceptor_id: u64, threat_id: u64, step: u64) -> f32 {
    let mut x = interceptor_id
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ threat_id.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ step.wrapping_mul(0x1656_67B1);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    ((x >> 11) as f32) / ((1u64 << 53) as f32)
}

fn base_pk(kind: InterceptorKind, class: FlightClass, is_decoy: bool) -> f32 {
    if is_decoy {
        return 0.95; // easy kill once sought — wastes the round
    }
    let table = match kind {
        InterceptorKind::SamShort => match class {
            FlightClass::CruiseSubsonic | FlightClass::DroneOneway => 0.85,
            FlightClass::CruiseSupersonic | FlightClass::RocketArtillery => 0.55,
            _ => 0.15,
        },
        InterceptorKind::SamMedium => match class {
            FlightClass::CruiseSubsonic => 0.9,
            FlightClass::CruiseSupersonic => 0.7,
            FlightClass::SrbmBallistic => 0.35,
            FlightClass::QuasiBallistic => 0.25,
            FlightClass::HypersonicGlide => 0.1,
            _ => 0.5,
        },
        InterceptorKind::AbmTerminal => match class {
            FlightClass::SrbmBallistic => 0.75,
            FlightClass::QuasiBallistic => 0.45,
            FlightClass::HypersonicGlide => 0.2,
            FlightClass::CruiseSubsonic | FlightClass::CruiseSupersonic => 0.4,
            _ => 0.3,
        },
    };
    // Manoeuvre / hard threats reduce Pk in AD-5 via class table already.
    table
}

fn in_envelope(kind: InterceptorKind, site_pos: Vec2, track: &AirTrack) -> bool {
    let d = (track.pos_m - site_pos).length();
    if d < kind.min_range_m() || d > kind.max_range_m() {
        return false;
    }
    track.alt_m >= kind.min_alt_m() && track.alt_m <= kind.max_alt_m()
}

fn class_id_of(f: &BallisticFlight) -> &'static str {
    match f.class {
        FlightClass::CruiseSubsonic => "cruise_subsonic",
        FlightClass::CruiseSupersonic => "cruise_supersonic",
        FlightClass::SrbmBallistic => "srbm_ballistic",
        FlightClass::QuasiBallistic => "quasi_ballistic",
        FlightClass::HypersonicGlide => "hypersonic_glide",
        FlightClass::RocketArtillery => "rocket_artillery",
        FlightClass::Shell => "shell",
        FlightClass::DroneOneway => "drone_oneway",
    }
}

/// Schedule launches + guide active interceptors + resolve end-game.
pub fn step_engagement_system(
    clock: Res<SimStepClock>,
    tracks: Res<AirTrackBook>,
    flights: Res<BallisticFlightBook>,
    mut sites: Query<(
        Entity,
        &Transform,
        &mut InterceptorSite,
        &mut SiteMagazine,
        Option<&mut MissilePackage>,
    )>,
    mut book: ResMut<EngagementBook>,
    mut launches: ResMut<FlightLaunchQueue>,
    mut guides: ResMut<FlightGuideQueue>,
    mut kills: ResMut<FlightKillQueue>,
    mut counters: Option<ResMut<AirDefenseCounters>>,
    mut leak_log: Option<ResMut<AirLeakEventLog>>,
) {
    if clock.due == 0 {
        return;
    }
    let now = clock.steps;

    // Drop engagements whose flights are gone; free channels.
    book.active.retain(|e| {
        let threat_alive = flights.flights.iter().any(|f| f.id == e.threat_flight_id);
        let ix_alive = flights
            .flights
            .iter()
            .any(|f| f.id == e.interceptor_flight_id);
        threat_alive && ix_alive
    });
    // Recompute busy channels from active list.
    let mut busy: Vec<(Entity, u8)> = Vec::new();
    for e in &book.active {
        if let Some(slot) = busy.iter_mut().find(|(ent, _)| *ent == e.site) {
            slot.1 = slot.1.saturating_add(1);
        } else {
            busy.push((e.site, 1));
        }
    }
    for (entity, _, mut site, _, _) in sites.iter_mut() {
        site.channels_busy = busy
            .iter()
            .find(|(e, _)| *e == entity)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        if site.reaction_steps_left > 0 {
            site.reaction_steps_left = site.reaction_steps_left.saturating_sub(1);
        }
    }

    // Guide + end-game for active engagements.
    let mut resolved: Vec<usize> = Vec::new();
    let mut new_debris: Vec<BlastIntent> = Vec::new();
    for (i, eng) in book.active.iter_mut().enumerate() {
        let Some(ix) = flights
            .flights
            .iter()
            .find(|f| f.id == eng.interceptor_flight_id)
        else {
            resolved.push(i);
            continue;
        };
        let Some(th) = flights.flights.iter().find(|f| f.id == eng.threat_flight_id) else {
            // Threat gone (impacted) — self-destruct interceptor.
            kills.enqueue(FlightKillRequest {
                flight_id: eng.interceptor_flight_id,
                reason: FlightKillReason::SelfDestruct,
            });
            resolved.push(i);
            continue;
        };
        let ix_vel = Vec2::new(ix.vel3.x, ix.vel3.z);
        let th_vel = Vec2::new(th.vel3.x, th.vel3.z);
        let aim = proportional_nav_aim(
            ix.pos,
            ix_vel,
            th.pos,
            th_vel,
            eng.kind.max_lateral_accel(),
            1.0,
        );
        guides.enqueue(FlightGuideRequest {
            flight_id: eng.interceptor_flight_id,
            aim,
        });
        let miss = closest_approach_miss_m(ix.pos, ix_vel, th.pos, th_vel, 2.0);
        eng.closest_miss_m = if eng.closest_miss_m <= 0.0 {
            miss
        } else {
            eng.closest_miss_m.min(miss)
        };
        let separation = (ix.pos - th.pos).length();
        let lethal = eng.kind.lethal_radius_m();
        // End-game when currently inside the burst sphere *or* CPA already dipped inside it
        // (fly-by: separation grows after the miss, but the warhead still had a shot).
        if separation <= lethal * 2.5 || eng.closest_miss_m <= lethal {
            let pk = base_pk(eng.kind, th.class, th.is_decoy);
            let roll = seeded_pk_roll(eng.interceptor_flight_id, eng.threat_flight_id, now);
            let in_burst = separation <= lethal * 3.0 || eng.closest_miss_m <= lethal;
            if roll < pk && in_burst {
                kills.enqueue(FlightKillRequest {
                    flight_id: eng.threat_flight_id,
                    reason: FlightKillReason::Intercept,
                });
                kills.enqueue(FlightKillRequest {
                    flight_id: eng.interceptor_flight_id,
                    reason: FlightKillReason::SelfDestruct,
                });
                new_debris.push(intercept_debris_intent(th));
                if let Some(c) = counters.as_mut() {
                    c.note_intercept(class_id_of(th));
                }
            } else {
                let reason = if eng.closest_miss_m > lethal * 1.5 && separation > lethal * 1.5 {
                    AirLeakReason::KinematicMiss
                } else {
                    AirLeakReason::FuzePk
                };
                if let Some(log) = leak_log.as_mut() {
                    log.push(AirLeakEvent {
                        step: now,
                        track_or_flight_id: eng.threat_flight_id,
                        site: Some(eng.site),
                        reason,
                        pos_m: Some(th.pos),
                    });
                }
                if separation < eng.kind.lethal_radius_m() * 0.5 {
                    // Passed through — interceptor spent.
                    kills.enqueue(FlightKillRequest {
                        flight_id: eng.interceptor_flight_id,
                        reason: FlightKillReason::SelfDestruct,
                    });
                }
            }
            resolved.push(i);
        }
    }
    for i in resolved.into_iter().rev() {
        if i < book.active.len() {
            let threat_id = book.active[i].threat_flight_id;
            book.active.remove(i);
            book.committed_threats.retain(|id| *id != threat_id);
        }
    }
    book.pending_debris.extend(new_debris);

    // Schedule new engagements from FC-quality tracks.
    let mut candidates: Vec<&AirTrack> = tracks
        .tracks
        .iter()
        .filter(|t| t.quality >= TrackQuality::Engage)
        .collect();
    candidates.sort_by(|a, b| {
        // Prefer earlier impact proxy: closer + faster first.
        let sa = a.pos_m.length() / a.vel_xz.length().max(1.0);
        let sb = b.pos_m.length() / b.vel_xz.length().max(1.0);
        sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
    });

    for track in candidates {
        if book.committed_threats.contains(&track.flight_id) {
            continue;
        }
        let Some(threat) = flights.flights.iter().find(|f| f.id == track.flight_id) else {
            continue;
        };
        // Pick best site: powered, free channel, in envelope, preferred kind for class.
        let mut best: Option<(Entity, InterceptorKind, Vec2, f32)> = None;
        for (entity, xf, site, mag, _) in sites.iter() {
            if !site.powered || site.weapons_hold || site.free_channels() == 0 || site.reaction_steps_left > 0 {
                continue;
            }
            if site.faction_slot != track.owner_faction {
                continue;
            }
            if mag.rounds == 0 || mag.kind != site.kind {
                continue;
            }
            let pos = Vec2::new(xf.translation.x, xf.translation.z);
            if !in_envelope(site.kind, pos, track) {
                continue;
            }
            // Prefer ABM vs ballistic / SAM vs cruise; boost if threat aims near priority asset.
            let mut score = match (site.kind, threat.class) {
                (InterceptorKind::AbmTerminal, FlightClass::SrbmBallistic) => 10.0,
                (InterceptorKind::AbmTerminal, FlightClass::QuasiBallistic) => 9.0,
                (InterceptorKind::AbmTerminal, FlightClass::HypersonicGlide) => 8.0,
                (InterceptorKind::SamMedium, FlightClass::CruiseSubsonic) => 9.0,
                (InterceptorKind::SamMedium, FlightClass::CruiseSupersonic) => 8.0,
                (InterceptorKind::SamShort, FlightClass::CruiseSubsonic) => 7.0,
                (InterceptorKind::SamShort, FlightClass::DroneOneway) => 8.0,
                _ => 3.0,
            } - (track.pos_m - pos).length() * 1e-5;
            if let Some(prio) = site.priority_pos_m {
                let aim_err = (threat.target - prio).length();
                if aim_err < 2_500.0 {
                    score += 4.0 * (1.0 - aim_err / 2_500.0);
                }
            }
            if best.as_ref().is_none_or(|(_, _, _, s)| score > *s) {
                best = Some((entity, site.kind, pos, score));
            }
        }
        let Some((entity, kind, site_pos, _)) = best else {
            continue;
        };

        // Shoot-look-shoot when time allows; else salvo of 2 if channels ≥ 2.
        let rounds = {
            let (_, _, site, _, _) = sites.get(entity).expect("just found");
            if site.free_channels() >= 2 && threat.class != FlightClass::CruiseSubsonic {
                2u32
            } else {
                1u32
            }
        };

        let mut pending_id = flights.next_id + launches.pending.len() as u64;
        for _ in 0..rounds {
            let Ok((_, _, mut site, mut mag, mut pkg)) = sites.get_mut(entity) else {
                break;
            };
            if site.free_channels() == 0 || mag.take(1) == 0 {
                break;
            }
            if let Some(p) = pkg.as_mut() {
                let _ = p.take(MissileClass::from(kind), 1);
            }
            let faction_slot = site.faction_slot;
            site.channels_busy = site.channels_busy.saturating_add(1);
            site.reaction_steps_left = 2;
            let aim = predict_intercept_point(
                site_pos,
                kind.speed_m_per_step(),
                track.pos_m,
                track.vel_xz,
            );
            launches.enqueue(FlightLaunchRequest {
                origin: site_pos,
                target: aim,
                speed_m_per_step: kind.speed_m_per_step(),
                blast_radius_m: kind.lethal_radius_m(),
                peak_damage: 0.0,
                penetration_m: 0.0,
                kind: BallisticKind::Missile,
                class: FlightClass::CruiseSupersonic, // interceptor kinematics proxy
                faction_slot,
                launcher_id: Some(entity.to_bits()),
                wind: None,
                interceptor: Some(kind),
                is_decoy: false,
                manoeuvre_amp_m: 0.0,
            });
            book.active.push(ActiveEngagement {
                track_id: track.id,
                threat_flight_id: track.flight_id,
                interceptor_flight_id: pending_id,
                site: entity,
                kind,
                launched_step: now,
                closest_miss_m: f32::MAX,
            });
            pending_id = pending_id.saturating_add(1);
            if let Some(c) = counters.as_mut() {
                c.engaged = c.engaged.saturating_add(1);
            }
        }
        book.committed_threats.push(track.flight_id);
    }
}

impl From<InterceptorKind> for MissileClass {
    fn from(k: InterceptorKind) -> Self {
        k.missile_class()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pk_roll_deterministic() {
        let a = seeded_pk_roll(1, 2, 3);
        let b = seeded_pk_roll(1, 2, 3);
        assert_eq!(a, b);
        assert!((0.0..1.0).contains(&a));
    }

    #[test]
    fn closest_approach_head_on() {
        let miss = closest_approach_miss_m(
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(200.0, 5.0),
            Vec2::new(-100.0, 0.0),
            5.0,
        );
        assert!(miss < 6.0, "miss={miss}");
    }

    #[test]
    fn predict_intercept_moves_toward_threat() {
        let aim = predict_intercept_point(
            Vec2::ZERO,
            200.0,
            Vec2::new(1000.0, 0.0),
            Vec2::new(-50.0, 0.0),
        );
        assert!(aim.x < 1000.0);
        assert!(aim.x > 0.0);
    }

    fn test_threat() -> BallisticFlight {
        let class = FlightClass::CruiseSubsonic;
        BallisticFlight {
            id: 7,
            origin: Vec2::ZERO,
            target: Vec2::ZERO,
            pos: Vec2::new(100.0, 200.0),
            pos3: Vec3::new(100.0, 0.0, 200.0),
            vel3: Vec3::ZERO,
            speed_m_per_step: 10.0,
            blast_radius: 40.0,
            peak_damage: 80.0,
            penetration_m: 10.0,
            kind: BallisticKind::Missile,
            class,
            faction_slot: 1,
            launcher_id: None,
            phase: crate::combat::flight_kinematics::FlightPhase::Cruise,
            signature: class.default_signature(),
            apogee_m: 0.0,
            flight_time_s: 0.0,
            wind: None,
            interceptor: None,
            is_decoy: false,
            manoeuvre_amp_m: 0.0,
        }
    }

    #[test]
    fn mobile_aa_spends_the_last_round_and_waits_for_supply() {
        use crate::combat::{Formation, UnitKind};
        let mut app = App::new();
        app.init_resource::<SimStepClock>()
            .init_resource::<AirTrackBook>()
            .init_resource::<BallisticFlightBook>()
            .init_resource::<EngagementBook>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightGuideQueue>()
            .init_resource::<FlightKillQueue>()
            .add_systems(Update, (super::super::sites::sync_mobile_air_defense, step_engagement_system).chain());
        let mut pkg = MissilePackage::with_count(MissileClass::SamShort, 1);
        pkg.mobile_aa = true;
        let w = app.world_mut();
        let id = w.spawn((Formation::new(0, UnitKind::AirDefense, IVec2::ZERO), pkg)).id();
        w.resource_mut::<SimStepClock>().due = 1;
        for n in 0..2 {
            let mut threat = test_threat();
            threat.id = 7 + n;
            w.resource_mut::<AirTrackBook>().tracks.push(AirTrack {
                id: n, flight_id: threat.id, faction_slot: 1, owner_faction: 0,
                pos_m: Vec2::new(3500.0, 0.0), alt_m: 500.0, vel_xz: Vec2::NEG_X,
                class_guess: threat.class, quality: TrackQuality::Engage, last_update_step: 0,
                dwell: 5, from_ew: false, from_fc: true, is_decoy_suspect: false,
            });
            w.resource_mut::<BallisticFlightBook>().flights.push(threat);
        }
        for _ in 0..6 { app.update(); }
        let w = app.world_mut();
        assert_eq!(w.resource::<FlightLaunchQueue>().pending.len(), 1);
        assert_eq!(w.get::<SiteMagazine>(id).unwrap().rounds, 0);
        let pkg = w.get::<MissilePackage>(id).unwrap();
        assert_eq!(pkg.count(MissileClass::SamShort), 0);
        assert!(!pkg.accepts(MissileClass::GenericCruise));
        let saved = ron::to_string(pkg).unwrap();
        let mut restored: MissilePackage = ron::from_str(&saved).unwrap();
        assert!(restored.mobile_aa && restored.count(MissileClass::SamShort) == 0);
        restored.counts[MissileClass::SamShort.index()] = 1;
        w.entity_mut(id).insert(restored);
        app.update();
        assert_eq!(app.world().resource::<FlightLaunchQueue>().pending.len(), 2);
    }

    #[test]
    fn debris_is_fraction_of_warhead_and_grows_with_alt() {
        let mut threat = test_threat();
        let low = intercept_debris_intent(&threat);
        assert!((low.radius_m - 40.0 * DEBRIS_RADIUS_FRAC).abs() < 1e-3);
        assert!((low.damage - 80.0 * DEBRIS_DAMAGE_FRAC).abs() < 1e-3);
        assert_eq!(low.source_flight, 7);
        threat.pos3.y = 1_000.0;
        let high = intercept_debris_intent(&threat);
        assert!(high.radius_m > low.radius_m * 1.5);
    }
}
