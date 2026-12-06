//! Dev capture of air-war moments (`AIR_EVENT_CAPTURE=1`, env-gated, never play UI).
//!
//! Four window stills under `debug_runs/captures/`:
//! - `air_missile_flight.png` — a threat missile mid-way to its target;
//! - `air_dam_pre_impact.png` — a missile aimed at the dam, about two seconds out;
//! - `air_intercept_before.png` — interceptor and threat closing (< 1.5 km apart);
//! - `air_intercept_during.png` — the end-game: inside 300 m, or the frame the threat is gone.
//!
//! Two narrow systems: [`plan_air_event_capture_system`] reads the flight / engagement books
//! (combat, read only) and the dam cells (water, read only) and publishes an [`AirCaptureCue`];
//! [`apply_air_event_capture_system`] turns the cue into a camera focus request, a x1 speed
//! window while a shot is lined up (so the missile is still in frame when the camera has eased
//! onto it) and the screenshot. Capture runs only: it slows the wall clock, not the sim result.

use std::path::Path;

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

use crate::combat::air_defense::EngagementBook;
use crate::combat::ballistics::{BallisticFlight, BallisticFlightBook};
use crate::systems::sim_control::SimControlState;
use crate::systems::water::SurfaceWaterField;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Env key arming the air event capture.
pub const AIR_EVENT_CAPTURE_ENV: &str = "AIR_EVENT_CAPTURE";
const CAPTURE_DIR: &str = "debug_runs/captures";
/// Frames the camera follows its subject at x1 before the shot (camera easing).
const FOLLOW_FRAMES: u32 = 45;
/// A threat counts as aimed at the dam when its target is this close to the dam centre (m).
const DAM_TARGET_RADIUS_M: f32 = 480.0;
/// "Before" intercept: interceptor and threat closer than this (m).
const INTERCEPT_BEFORE_M: f32 = 1_500.0;
/// "During" intercept: closer than this (m), or the threat gone.
const INTERCEPT_DURING_M: f32 = 300.0;
/// Pre-impact cue: seconds of flight left to the target.
const PRE_IMPACT_LEAD_S: f32 = 2.0;
/// Speed while a shot is lined up.
const CAPTURE_SPEED: f32 = 1.0;

#[must_use]
pub fn air_event_capture_enabled() -> bool {
    std::env::var(AIR_EVENT_CAPTURE_ENV).is_ok()
}

/// One still to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AirShot {
    MissileFlight,
    DamPreImpact,
    InterceptBefore,
    InterceptDuring,
}

impl AirShot {
    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Self::MissileFlight => "air_missile_flight.png",
            Self::DamPreImpact => "air_dam_pre_impact.png",
            Self::InterceptBefore => "air_intercept_before.png",
            Self::InterceptDuring => "air_intercept_during.png",
        }
    }
}

/// What the planner wants this frame: follow a ground point (tiles), and maybe shoot now.
#[derive(Resource, Debug, Default, Clone)]
pub struct AirCaptureCue {
    pub follow_tile: Option<Vec2>,
    pub shoot: Option<AirShot>,
    /// A shot is being lined up (hold x1).
    pub lining_up: bool,
}

/// Planner memory: which shots are done, what it is following.
#[derive(Default)]
pub struct AirCapturePlan {
    done: Vec<AirShot>,
    /// (shot, followed flight ids, frames followed so far).
    follow: Option<(AirShot, u64, Option<u64>, u32)>,
    last_midpoint_m: Option<Vec2>,
}


fn is_threat(f: &BallisticFlight) -> bool {
    f.interceptor.is_none() && !f.is_decoy
}

/// Fraction of the origin → target track flown.
fn track_fraction(f: &BallisticFlight) -> f32 {
    let total = (f.target - f.origin).length().max(1.0);
    ((f.pos - f.origin).length() / total).clamp(0.0, 1.0)
}

/// Pure planning step (unit-tested): advance the plan by one frame and return the cue.
#[must_use]
pub fn plan_air_capture(
    plan: &mut AirCapturePlan,
    flights: &[BallisticFlight],
    engagements: &[(u64, u64)],
    dam_m: Option<Vec2>,
) -> AirCaptureCue {
    let by_id = |id: u64| flights.iter().find(|f| f.id == id);
    let to_tile = |m: Vec2| m / TILE_METRES_GAMEPLAY;
    let mut cue = AirCaptureCue::default();
    let live_pair = |(t, i): &&(u64, u64)| by_id(*t).is_some() && by_id(*i).is_some();

    // Intercepts are rare and short: one appearing takes over a missile / dam follow (those
    // come round again with the next salvo).
    if let Some((shot, ..)) = plan.follow {
        if matches!(shot, AirShot::MissileFlight | AirShot::DamPreImpact)
            && !plan.done.contains(&AirShot::InterceptBefore)
            && engagements.iter().any(|p| live_pair(&p))
        {
            plan.follow = None;
        }
    }

    // Following something: track it, shoot when its moment comes.
    if let Some((shot, a, b, frames)) = plan.follow {
        let frames = frames + 1;
        let subject = by_id(a);
        let (point, moment) = match shot {
            AirShot::MissileFlight => (subject.map(|f| f.pos), frames >= FOLLOW_FRAMES),
            AirShot::DamPreImpact => {
                let left_s = subject.map_or(0.0, |f| {
                    (f.target - f.pos).length() / f.vel3.truncate().length().max(1.0)
                });
                (subject.map(|f| f.pos), frames >= FOLLOW_FRAMES && left_s <= PRE_IMPACT_LEAD_S + 1.0)
            }
            AirShot::InterceptBefore | AirShot::InterceptDuring => {
                let other = b.and_then(by_id);
                match (subject, other) {
                    (Some(t), Some(i)) => {
                        let mid = (t.pos + i.pos) * 0.5;
                        plan.last_midpoint_m = Some(mid);
                        let sep = (Vec2::new(t.pos3.x, t.pos3.z) - Vec2::new(i.pos3.x, i.pos3.z))
                            .extend(t.pos3.y - i.pos3.y)
                            .length();
                        let limit = if shot == AirShot::InterceptBefore { INTERCEPT_BEFORE_M } else { INTERCEPT_DURING_M };
                        (Some(mid), frames >= 10 && sep <= limit)
                    }
                    // The threat (or interceptor) is gone: the end-game just resolved.
                    _ => (plan.last_midpoint_m, shot == AirShot::InterceptDuring),
                }
            }
        };
        if subject.is_none() && !matches!(shot, AirShot::InterceptDuring) {
            plan.follow = None; // lost it before its moment: look again
            return cue;
        }
        cue.follow_tile = point.map(to_tile);
        cue.lining_up = true;
        if moment {
            cue.shoot = Some(shot);
            plan.done.push(shot);
            // The "during" still follows straight on from "before".
            plan.follow = (shot == AirShot::InterceptBefore && !plan.done.contains(&AirShot::InterceptDuring))
                .then_some((AirShot::InterceptDuring, a, b, FOLLOW_FRAMES));
        } else {
            plan.follow = Some((shot, a, b, frames));
        }
        return cue;
    }

    // Pick the next subject, in the order the moments happen.
    let want = |s: AirShot| !plan.done.contains(&s);
    if want(AirShot::InterceptBefore) {
        // Take it at launch, not at a closing distance: following holds the run at 1x, so the
        // approach plays out over many frames even when the run was at build speed.
        if let Some(&(t, i)) = engagements.iter().find(live_pair) {
            plan.follow = Some((AirShot::InterceptBefore, t, Some(i), 0));
            return cue;
        }
    }
    if want(AirShot::MissileFlight) {
        if let Some(f) = flights.iter().find(|f| is_threat(f) && (0.3..0.5).contains(&track_fraction(f))) {
            plan.follow = Some((AirShot::MissileFlight, f.id, None, 0));
            return cue;
        }
    }
    if want(AirShot::DamPreImpact) {
        if let Some(dam) = dam_m {
            if let Some(f) = flights.iter().find(|f| {
                is_threat(f) && (f.target - dam).length() <= DAM_TARGET_RADIUS_M && track_fraction(f) > 0.5
            }) {
                plan.follow = Some((AirShot::DamPreImpact, f.id, None, 0));
            }
        }
    }
    cue
}

/// Reads the flight and engagement books (combat) and the dam cells (water); writes the cue.
pub fn plan_air_event_capture_system(
    flights: Option<Res<BallisticFlightBook>>,
    engagements: Option<Res<EngagementBook>>,
    field: Option<Res<SurfaceWaterField>>,
    mut plan: Local<AirCapturePlan>,
    mut cue: ResMut<AirCaptureCue>,
) {
    let Some(flights) = flights else {
        return;
    };
    let pairs: Vec<(u64, u64)> = engagements
        .as_deref()
        .map(|e| e.active.iter().map(|a| (a.threat_flight_id, a.interceptor_flight_id)).collect())
        .unwrap_or_default();
    let dam = field.as_deref().and_then(SurfaceWaterField::primary_dam_centre_m);
    *cue = plan_air_capture(&mut plan, &flights.flights, &pairs, dam);
}

/// Cue → camera focus, x1 while lining up (restoring the run's speed after), screenshot.
pub fn apply_air_event_capture_system(
    mut commands: Commands,
    cue: Res<AirCaptureCue>,
    mut focus: Option<ResMut<crate::gui::hud::ops_strip::OpsStripIntelFocusRequest>>,
    mut ctrl: ResMut<SimControlState>,
    mut saved_speed: Local<Option<f32>>,
) {
    if let (Some(tile), Some(f)) = (cue.follow_tile, focus.as_mut()) {
        f.pending_world = Some(tile);
    }
    if cue.lining_up {
        if saved_speed.is_none() {
            *saved_speed = Some(ctrl.speed);
        }
        if ctrl.speed != CAPTURE_SPEED {
            ctrl.speed = CAPTURE_SPEED;
        }
    } else if let Some(s) = saved_speed.take() {
        ctrl.speed = s;
    }
    if let Some(shot) = cue.shoot {
        if std::fs::create_dir_all(CAPTURE_DIR).is_ok() {
            let path = Path::new(CAPTURE_DIR).join(shot.file_name());
            info!(target: "air_event_capture", "AIR-EVENT-CAPTURE: {shot:?} -> {}", path.display());
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }
    }
}

pub struct AirEventCapturePlugin;

impl Plugin for AirEventCapturePlugin {
    fn build(&self, app: &mut App) {
        if !air_event_capture_enabled() {
            return;
        }
        app.init_resource::<AirCaptureCue>().add_systems(
            Update,
            (plan_air_event_capture_system, apply_air_event_capture_system)
                .chain()
                .run_if(in_state(crate::engine::states::BaseState::Simulation)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ballistics::BallisticKind;
    use crate::combat::flight_kinematics::{FlightClass, FlightPhase};

    fn flight(id: u64, origin: Vec2, target: Vec2, at: f32, interceptor: bool) -> BallisticFlight {
        let pos = origin.lerp(target, at);
        BallisticFlight {
            id,
            origin,
            target,
            pos,
            pos3: Vec3::new(pos.x, 300.0, pos.y),
            vel3: (target - origin).normalize().extend(0.0).xzy() * 250.0,
            speed_m_per_step: 250.0,
            blast_radius: 20.0,
            peak_damage: 1.0,
            penetration_m: 0.0,
            kind: BallisticKind::Missile,
            class: FlightClass::CruiseSubsonic,
            faction_slot: 1,
            launcher_id: None,
            phase: FlightPhase::Cruise,
            signature: FlightClass::CruiseSubsonic.default_signature(),
            apogee_m: 300.0,
            flight_time_s: 0.0,
            wind: None,
            interceptor: interceptor.then_some(crate::combat::ballistics::InterceptorKind::SamMedium),
            is_decoy: false,
            manoeuvre_amp_m: 0.0,
        }
    }

    /// A missile mid-track is followed, then shot after the camera has had time to settle.
    #[test]
    fn a_mid_track_missile_is_followed_then_shot() {
        let mut plan = AirCapturePlan::default();
        let m = flight(7, Vec2::ZERO, Vec2::new(10_000.0, 0.0), 0.4, false);
        let first = plan_air_capture(&mut plan, &[m.clone()], &[], None);
        assert!(first.shoot.is_none());
        let mut shot = None;
        for _ in 0..FOLLOW_FRAMES {
            let cue = plan_air_capture(&mut plan, &[m.clone()], &[], None);
            assert!(cue.lining_up);
            assert_eq!(cue.follow_tile, Some(m.pos / TILE_METRES_GAMEPLAY));
            shot = shot.or(cue.shoot);
        }
        assert_eq!(shot, Some(AirShot::MissileFlight));
        // Done once.
        let cue = plan_air_capture(&mut plan, &[m], &[], None);
        assert!(!cue.lining_up && cue.shoot.is_none());
    }

    /// An engagement gives a "before" still when they close and a "during" still when the
    /// threat is killed (gone from the book).
    #[test]
    fn an_engagement_takes_over_a_missile_follow_from_far_out() {
        let mut plan = AirCapturePlan::default();
        let m = flight(9, Vec2::ZERO, Vec2::new(40_000.0, 0.0), 0.4, false);
        let _ = plan_air_capture(&mut plan, &[m.clone()], &[], None);
        assert!(matches!(plan.follow, Some((AirShot::MissileFlight, 9, ..))));
        // 40 km apart: picked at launch, not when already closing.
        let t = flight(1, Vec2::ZERO, Vec2::new(60_000.0, 0.0), 0.05, false);
        let i = flight(2, Vec2::new(40_000.0, 0.0), Vec2::ZERO, 0.0, true);
        let cue = plan_air_capture(&mut plan, &[m, t, i], &[(1, 2)], None);
        assert!(cue.shoot.is_none());
        assert!(matches!(plan.follow, Some((AirShot::InterceptBefore, 1, Some(2), _))), "{:?}", plan.follow);
    }

    #[test]
    fn an_engagement_gives_before_and_during_stills() {
        let mut plan = AirCapturePlan::default();
        let mut t = flight(1, Vec2::ZERO, Vec2::new(20_000.0, 0.0), 0.1, false);
        let mut i = flight(2, Vec2::new(20_000.0, 0.0), Vec2::ZERO, 0.4, true);
        let mut shots = Vec::new();
        for frame in 0..400 {
            // Close 100 m a frame each.
            t.pos.x += 100.0;
            i.pos.x -= 100.0;
            t.pos3.x = t.pos.x;
            i.pos3.x = i.pos.x;
            let gone = (t.pos.x - i.pos.x).abs() < 100.0 || frame > 300;
            let flights: Vec<BallisticFlight> = if gone { vec![] } else { vec![t.clone(), i.clone()] };
            let pairs = if gone { vec![] } else { vec![(1, 2)] };
            let cue = plan_air_capture(&mut plan, &flights, &pairs, None);
            shots.extend(cue.shoot);
        }
        assert!(shots.contains(&AirShot::InterceptBefore), "{shots:?}");
        assert!(shots.contains(&AirShot::InterceptDuring), "{shots:?}");
        let before = shots.iter().position(|s| *s == AirShot::InterceptBefore).unwrap();
        let during = shots.iter().position(|s| *s == AirShot::InterceptDuring).unwrap();
        assert!(before < during);
    }
}
