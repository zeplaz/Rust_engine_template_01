//! Presentation dump for in-flight projectiles + recent impacts (trails / explosion cues).
//! AD-6: altitude-tagged trails, interceptor vs threat colours, intercept flashes, coverage rings.

use bevy::prelude::*;

use super::air_defense::{AirDefensePlacementPreview, AirPictureSnapshot, RadarMaskView};
use super::ballistics::BallisticFlightBook;
use super::flight_kinematics::FlightPhase;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::systems::sim_control::SimTick;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Trail role for map colouring (AD-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BallisticTrailRole {
    Threat,
    Interceptor,
    Decoy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticTrailSeg {
    pub a: Vec2,
    pub b: Vec2,
    pub alt_m: f32,
    pub role: BallisticTrailRole,
    pub phase: FlightPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BallisticFlashKind {
    Impact,
    Intercept,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticFlash {
    pub pos: Vec2,
    pub age_s: f32,
    pub kind: BallisticFlashKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverageRingPresent {
    pub center_m: Vec2,
    pub radius_m: f32,
    pub ew: bool,
}

/// In-flight body cue for PixelWorld3D (AD-6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticBodyPresent {
    pub pos_m: Vec2,
    pub alt_m: f32,
    /// Ground-track velocity direction (XZ), may be zero.
    pub vel_dir: Vec2,
    pub role: BallisticTrailRole,
}

/// View/HUD sample of ballistic activity (sole writer: [`publish_ballistic_present_system`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct BallisticPresentFrame {
    pub revision: u64,
    /// Legacy flat segments (metres) — kept for dump counters / old callers.
    pub trail_segments: Vec<(Vec2, Vec2)>,
    /// AD-6 typed trails.
    pub trails: Vec<BallisticTrailSeg>,
    /// AD-6 elevated bodies for PixelWorld.
    pub bodies: Vec<BallisticBodyPresent>,
    /// Recent flashes (metres, age_s).
    pub impacts: Vec<(Vec2, f32)>,
    pub flashes: Vec<BallisticFlash>,
    /// Coverage / envelope rings (AD-6 / AD-11 lens feed).
    pub coverage_rings: Vec<CoverageRingPresent>,
    /// Coarse cells hills hide from the shown radars (see [`RadarMaskView`]).
    pub radar_hidden: std::sync::Arc<Vec<IVec2>>,
    pub radar_hidden_revision: u64,
    pub in_flight: u32,
    pub interceptors_in_flight: u32,
}

#[derive(Resource, Debug, Default)]
pub struct BallisticImpactRing {
    hits: Vec<BallisticFlash>,
}

/// Capture trails + age impact flashes for render/HUD.
pub(crate) fn publish_ballistic_present_system(
    book: Res<BallisticFlightBook>,
    clock: Res<crate::systems::sim_control::SimStepClock>,
    picture: Option<Res<AirPictureSnapshot>>,
    ghost_preview: Option<Res<AirDefensePlacementPreview>>,
    mask: Option<Res<RadarMaskView>>,
    mut ring: ResMut<BallisticImpactRing>,
    mut frame: ResMut<BallisticPresentFrame>,
) {
    let dt = clock.step_secs() * clock.due.max(1) as f32;
    for hit in ring.hits.iter_mut() {
        hit.age_s += dt;
    }
    ring.hits.retain(|h| h.age_s < 2.5);

    frame.trail_segments.clear();
    frame.trails.clear();
    frame.bodies.clear();
    frame.coverage_rings.clear();
    // OP-8: a short tail behind each projectile only.
    const TAIL_M: f32 = 160.0;
    let mut ix_n = 0u32;
    for f in &book.flights {
        let role = if f.interceptor.is_some() {
            ix_n = ix_n.saturating_add(1);
            BallisticTrailRole::Interceptor
        } else if f.is_decoy {
            BallisticTrailRole::Decoy
        } else {
            BallisticTrailRole::Threat
        };
        let vel_xz = Vec2::new(f.vel3.x, f.vel3.z);
        frame.bodies.push(BallisticBodyPresent {
            pos_m: f.pos,
            alt_m: f.pos3.y,
            vel_dir: vel_xz.normalize_or_zero(),
            role,
        });
        let flown = (f.pos - f.origin).length();
        if flown > 1.0 {
            let dir = (f.pos - f.origin).normalize_or_zero();
            let a = f.pos - dir * flown.min(TAIL_M);
            let b = f.pos;
            frame.trail_segments.push((a, b));
            frame.trails.push(BallisticTrailSeg {
                a,
                b,
                alt_m: f.pos3.y,
                role,
                phase: f.phase,
            });
        }
    }
    frame.in_flight = book.flights.len() as u32;
    frame.interceptors_in_flight = ix_n;
    frame.flashes = ring.hits.clone();
    frame.impacts = ring
        .hits
        .iter()
        .filter(|h| h.kind == BallisticFlashKind::Impact)
        .map(|h| (h.pos, h.age_s))
        .collect();
    if let Some(pic) = picture.as_deref() {
        for s in &pic.sites {
            frame.coverage_rings.push(CoverageRingPresent {
                center_m: s.tile * TILE_METRES_GAMEPLAY,
                radius_m: s.range_m,
                ew: s.role_ew,
            });
        }
    }
    // AD-7 ghost rings last so they paint on top of live site rings.
    if let Some(g) = ghost_preview.as_deref() {
        frame.coverage_rings.extend(g.rings.iter().copied());
    }
    if let Some(m) = mask.as_deref() {
        frame.radar_hidden = m.hidden.clone();
        frame.radar_hidden_revision = m.revision;
    }
    frame.revision = frame.revision.wrapping_add(1);
}

/// Record an explosion flash (called from blast present or ballistics hook).
pub(crate) fn push_ballistic_impact_flash(ring: &mut BallisticImpactRing, pos_m: Vec2) {
    push_ballistic_flash(ring, pos_m, BallisticFlashKind::Impact);
}

pub(crate) fn push_ballistic_flash(
    ring: &mut BallisticImpactRing,
    pos_m: Vec2,
    kind: BallisticFlashKind,
) {
    ring.hits.push(BallisticFlash {
        pos: pos_m,
        age_s: 0.0,
        kind,
    });
    if ring.hits.len() > 48 {
        ring.hits.remove(0);
    }
}

pub(crate) fn record_impacts_from_blast_craters(
    craters: Res<crate::construction::BlastCraterBook>,
    mut ring: ResMut<BallisticImpactRing>,
    mut last: Local<u64>,
) {
    if craters.blasts_applied <= *last {
        return;
    }
    *last = craters.blasts_applied;
    if let Some(&(tx, ty)) = craters.tiles.iter().next() {
        push_ballistic_impact_flash(
            &mut ring,
            Vec2::new((tx as f32 + 0.5) * TILE_METRES_GAMEPLAY, (ty as f32 + 0.5) * TILE_METRES_GAMEPLAY),
        );
    }
}

/// AD-6 — intercept flashes + combat event-log rows from AD counters.
pub(crate) fn present_air_defense_kills_system(
    counters: Option<Res<crate::combat::missile_catalog::AirDefenseCounters>>,
    engagements: Option<Res<crate::combat::air_defense::EngagementBook>>,
    flights: Option<Res<BallisticFlightBook>>,
    tick: Option<Res<SimTick>>,
    mut ring: ResMut<BallisticImpactRing>,
    mut log: Option<ResMut<PlayerEventLog>>,
    mut last_ix: Local<u64>,
    mut last_leak: Local<u64>,
) {
    let Some(c) = counters.as_deref() else {
        return;
    };
    let killed: u64 = c.intercepted_by_class.values().sum();
    let leaked = c.leaked_total();
    let tick = tick.map(|t| t.0).unwrap_or(0);

    if killed > *last_ix {
        let delta = killed - *last_ix;
        *last_ix = killed;
        // Prefer an active engagement threat position; else last flight target.
        let pos = {
            let from_eng = engagements.as_deref().and_then(|b| {
                let e = b.active.first()?;
                let book = flights.as_deref()?;
                book.flights
                    .iter()
                    .find(|f| f.id == e.threat_flight_id)
                    .map(|f| f.pos)
            });
            from_eng
                .or_else(|| flights.as_deref().and_then(|b| b.last_impact_pos_m))
                .unwrap_or(Vec2::ZERO)
        };
        for _ in 0..delta.min(4) {
            push_ballistic_flash(&mut ring, pos, BallisticFlashKind::Intercept);
        }
        if let Some(log) = log.as_mut() {
            push_player_event_row(
                log,
                PlayerEventRow {
                    tick,
                    category: PlayerEventCategory::Combat,
                    severity: PlayerEventSeverity::Info,
                    target_ref: format!("air({:.0},{:.0})", pos.x, pos.y),
                    label: format!("intercepted · +{delta}"),
                    effect_id: 0,
                    parent_id: None,
                    dispatch_ok: true,
                },
            );
        }
    }

    if leaked > *last_leak {
        let delta = leaked - *last_leak;
        *last_leak = leaked;
        let pos = flights
            .as_deref()
            .and_then(|b| b.last_impact_pos_m)
            .unwrap_or(Vec2::ZERO);
        if let Some(log) = log.as_mut() {
            push_player_event_row(
                log,
                PlayerEventRow {
                    tick,
                    category: PlayerEventCategory::Combat,
                    severity: PlayerEventSeverity::Warn,
                    target_ref: format!("air({:.0},{:.0})", pos.x, pos.y),
                    label: format!("leaked · impact · +{delta}"),
                    effect_id: 0,
                    parent_id: None,
                    dispatch_ok: true,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intercept_flash_ages_out() {
        let mut ring = BallisticImpactRing::default();
        push_ballistic_flash(&mut ring, Vec2::ZERO, BallisticFlashKind::Intercept);
        assert_eq!(ring.hits.len(), 1);
        ring.hits[0].age_s = 3.0;
        ring.hits.retain(|h| h.age_s < 2.5);
        assert!(ring.hits.is_empty());
    }
}
