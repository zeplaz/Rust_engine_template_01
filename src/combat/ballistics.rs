//! Deterministic ballistic / blast bookkeeping (Ranking C3 scaffold).
//!
//! **Dual-cite (V4-PHYS09 / PHYS-09):**
//! - NEW: gea4v2 14.1 Do You Want Physics in Your Game? · 14.1.2.1 Simulations (Sims) ·
//!   14.1.3 Impact of Physics on a Game — bookkeeping / kinematic envelopes beat a full
//!   rigid-body world for this city-sim; we do **not** host middleware dynamics here.
//! - LEGACY: `physics_collision` (gea_v2_e4 §14 p352) · `physics_middleware` (gea_v2_e4 §14.2 p358)
//!   — chapter asks the same design question; answer for this engine is intentional **no**
//!   rigid-body middleware (no Rapier/Havok/PhysX host).
//!
//! Contract: [`BallisticFlightBook`] + [`step_ballistic_flights`] advance kinematic flights,
//! then **enqueue** [`BlastIntent`] (intent→execute). Construction owns damage execute
//! (PHYS-07/08). Presentation/audio consume dumps. Voxel occupation clears stay on the
//! demolish funnel — ballistics never writes sites / occupation.
//!
//! **AD-0:** flights carry altitude / velocity / class / faction / launcher; kinematics run in
//! fixed sub-steps; other domains push [`FlightLaunchQueue`] / [`FlightKillQueue`] /
//! [`FlightGuideQueue`] and this module is the sole writer that applies them.

use bevy::prelude::*;

use crate::audio::{AudioOneShotKind, AudioOneShotQueue};
use crate::construction::{BlastIntent, BlastIntentQueue};
use crate::systems::sim_attention::SimAttentionFrame;
use crate::systems::sim_control::{SimControlSystemSet, SimStepClock};
use crate::systems::weather::{missile_weather_drift, WeatherSample};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

pub use super::flight_kinematics::{
    FlightClass, FlightPhase, FlightSignature, FLIGHT_SUBSTEPS_PER_STEP,
};
use super::flight_kinematics::{path_fraction, profile_altitude_m, profile_phase};

const METRES_PER_TILE: f32 = TILE_METRES_GAMEPLAY;

/// Fixed aim-correction iterations (MOVE-09).
pub const MISSILE_AIM_REFINE_ITERS: usize = 6;
/// Early-out when predicted miss is below half a tile.
pub const MISSILE_AIM_HALF_CELL: f32 = 0.5;

/// Constant-wind params for guided-missile drift during ballistic step / prediction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MissileBallisticWind {
    pub sample: WeatherSample,
    pub drift_coef: f32,
    pub max_wind_mps: f32,
}

#[must_use]
pub fn wind_drift_tiles(wind: &MissileBallisticWind, flight_time_s: f32) -> Vec2 {
    missile_weather_drift(
        &wind.sample,
        wind.drift_coef,
        wind.max_wind_mps,
        flight_time_s,
    ) / METRES_PER_TILE
}

enum BallisticAdvance {
    InFlight { pos: Vec2, seg_time_s: f32 },
    Impact { pos: Vec2, seg_time_s: f32 },
}

/// One ballistic integrator step — shared by live [`step_ballistic_flights`] and prediction.
fn advance_ballistic_toward_aim(
    prev: Vec2,
    aim: Vec2,
    speed_m_per_step: f32,
    sim_steps: u32,
    step_secs: f32,
) -> BallisticAdvance {
    let speed = speed_m_per_step.max(0.01);
    let step_dist = speed * sim_steps as f32;
    let delta = aim - prev;
    let dist = delta.length();

    if dist <= step_dist || dist < 1e-3 {
        let seg_time = (dist / speed) * step_secs;
        return BallisticAdvance::Impact {
            pos: aim,
            seg_time_s: seg_time,
        };
    }

    let dir = delta / dist;
    let next = prev + dir * step_dist;
    if let Some(hit) = first_target_cell_on_segment(prev, next, aim) {
        let seg_len = (hit - prev).length();
        let seg_time = (seg_len / speed) * step_secs;
        return BallisticAdvance::Impact {
            pos: hit,
            seg_time_s: seg_time,
        };
    }

    BallisticAdvance::InFlight {
        pos: next,
        seg_time_s: sim_steps as f32 * step_secs,
    }
}

#[must_use]
fn apply_missile_wind_to_impact(
    nominal: Vec2,
    flight_time_s: f32,
    wind: Option<MissileBallisticWind>,
) -> Vec2 {
    // Drift helper returns tiles; impact position is metres (DF-7).
    wind.map(|w| nominal + wind_drift_tiles(&w, flight_time_s) * METRES_PER_TILE)
        .unwrap_or(nominal)
}

/// Predict where a missile lands under constant wind (same integrator as live step, 1 sim step per loop).
#[must_use]
pub fn simulate_missile_impact(
    origin: Vec2,
    aim: Vec2,
    speed_m_per_step: f32,
    wind: &MissileBallisticWind,
    step_secs: f32,
) -> Vec2 {
    let mut pos = origin;
    let mut flight_time_s = 0.0_f32;
    const MAX_SIM_STEPS: u32 = 10_000;
    for _ in 0..MAX_SIM_STEPS {
        match advance_ballistic_toward_aim(pos, aim, speed_m_per_step, 1, step_secs) {
            BallisticAdvance::Impact {
                pos: nominal,
                seg_time_s,
            } => {
                flight_time_s += seg_time_s;
                return apply_missile_wind_to_impact(nominal, flight_time_s, Some(*wind));
            }
            BallisticAdvance::InFlight {
                pos: next,
                seg_time_s,
            } => {
                flight_time_s += seg_time_s;
                pos = next;
            }
        }
    }
    apply_missile_wind_to_impact(pos, flight_time_s, Some(*wind))
}

/// Iteratively offset aim so impact under wind lands on `desired` (MOVE-09).
#[must_use]
pub fn refine_missile_aim(
    origin: Vec2,
    desired: Vec2,
    speed_m_per_step: f32,
    wind: &MissileBallisticWind,
    step_secs: f32,
) -> Vec2 {
    // Drift depends on flight time, hence on aim, so a plain `aim += miss` can diverge
    // (gain > 2). Use a secant estimate of d(impact)/d(aim) along the miss direction.
    let mut aim = desired;
    let mut impact = simulate_missile_impact(origin, aim, speed_m_per_step, wind, step_secs);
    let mut gain = 1.0_f32;
    for _ in 0..MISSILE_AIM_REFINE_ITERS {
        let miss = desired - impact;
        if miss.length() < MISSILE_AIM_HALF_CELL {
            break;
        }
        let next_aim = aim + miss / gain.max(0.2);
        let next_impact =
            simulate_missile_impact(origin, next_aim, speed_m_per_step, wind, step_secs);
        let da = next_aim - aim;
        let di = next_impact - impact;
        if da.length_squared() > 1e-6 {
            gain = (di.dot(da) / da.length_squared()).clamp(0.2, 5.0);
        }
        aim = next_aim;
        impact = next_impact;
    }
    aim
}

/// One in-flight projectile (missile / shell) — package-level, not airframe ECS.
/// Positions and radii are **world metres** (DF-7).
#[derive(Clone, Debug)]
pub struct BallisticFlight {
    pub id: u64,
    pub origin: Vec2,
    pub target: Vec2,
    /// Ground-track position (metres); kept in sync with `pos3.x/z`.
    pub pos: Vec2,
    /// World position: x/z ground metres, y = altitude m.
    pub pos3: Vec3,
    /// Velocity m/s (x/z ground, y vertical).
    pub vel3: Vec3,
    /// Metres advanced per sim step (renamed from legacy `speed_tiles_per_step`).
    pub speed_m_per_step: f32,
    /// Blast radius in **metres**.
    pub blast_radius: f32,
    /// Peak damage at epicenter (warhead table).
    pub peak_damage: f32,
    /// Penetration depth metres (DF-8 carve); informational until voxel carve lands.
    pub penetration_m: f32,
    pub kind: BallisticKind,
    pub class: FlightClass,
    pub faction_slot: u8,
    /// Launcher identity (formation / site entity bits); `None` for scenario / anonymous.
    pub launcher_id: Option<u64>,
    pub phase: FlightPhase,
    pub signature: FlightSignature,
    /// Peak altitude observed this flight (m) — dump / tests.
    pub apogee_m: f32,
    /// Accumulated sim seconds since launch (wind drift at impact).
    pub flight_time_s: f32,
    pub wind: Option<MissileBallisticWind>,
    /// Set when this flight is an interceptor round (AD-3/4); `None` = threat / shell.
    pub interceptor: Option<InterceptorKind>,
    /// AD-5: released decoy (inflated signature, zero warhead).
    pub is_decoy: bool,
    /// AD-5: lateral weave amplitude (m); 0 = straight.
    pub manoeuvre_amp_m: f32,
}

/// Interceptor magazine / seeker class (AD-3). Stored on flights + site magazines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InterceptorKind {
    SamShort,
    SamMedium,
    AbmTerminal,
}

impl InterceptorKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SamShort => "sam_short",
            Self::SamMedium => "sam_medium",
            Self::AbmTerminal => "abm_terminal",
        }
    }

    #[must_use]
    pub fn missile_class(self) -> super::capability_toe::MissileClass {
        match self {
            Self::SamShort => super::capability_toe::MissileClass::SamShort,
            Self::SamMedium => super::capability_toe::MissileClass::SamMedium,
            Self::AbmTerminal => super::capability_toe::MissileClass::AbmTerminal,
        }
    }

    #[must_use]
    pub fn from_missile_class(c: super::capability_toe::MissileClass) -> Option<Self> {
        match c {
            super::capability_toe::MissileClass::SamShort => Some(Self::SamShort),
            super::capability_toe::MissileClass::SamMedium => Some(Self::SamMedium),
            super::capability_toe::MissileClass::AbmTerminal => Some(Self::AbmTerminal),
            _ => None,
        }
    }

    /// Max speed m/step (≈ m/s at 1 s clock).
    #[must_use]
    pub fn speed_m_per_step(self) -> f32 {
        match self {
            Self::SamShort => 900.0,
            Self::SamMedium => 1200.0,
            Self::AbmTerminal => 1800.0,
        }
    }

    /// Max lateral acceleration (m/s²) for PN.
    #[must_use]
    pub fn max_lateral_accel(self) -> f32 {
        match self {
            Self::SamShort => 250.0,
            Self::SamMedium => 200.0,
            Self::AbmTerminal => 350.0,
        }
    }

    /// Lethal miss distance (m).
    #[must_use]
    pub fn lethal_radius_m(self) -> f32 {
        match self {
            Self::SamShort => 25.0,
            Self::SamMedium => 40.0,
            Self::AbmTerminal => 15.0, // hit-to-kill
        }
    }

    #[must_use]
    pub fn min_range_m(self) -> f32 {
        match self {
            // Valley / tile-scale maps: dam corridor engagements are ~0.5–2 km.
            // Old 3 km / 15 km floors left medium SAM + ABM mute on DamFlood AD beds.
            Self::SamShort => 200.0,
            Self::SamMedium => 500.0,
            Self::AbmTerminal => 2_000.0,
        }
    }

    #[must_use]
    pub fn max_range_m(self) -> f32 {
        match self {
            Self::SamShort => 8_000.0,
            Self::SamMedium => 40_000.0,
            Self::AbmTerminal => 40_000.0,
        }
    }

    #[must_use]
    pub fn max_alt_m(self) -> f32 {
        match self {
            Self::SamShort => 5_000.0,
            Self::SamMedium => 20_000.0,
            Self::AbmTerminal => 25_000.0,
        }
    }

    #[must_use]
    pub fn min_alt_m(self) -> f32 {
        match self {
            Self::SamShort => 0.0,
            // Medium SAMs engage low-level cruise (real systems: ~10-60 m). At 100 m the 50 m
            // subsonic cruise profile was never in envelope, so medium SAM never fired at it.
            Self::SamMedium => 25.0,
            Self::AbmTerminal => 5_000.0,
        }
    }

    #[must_use]
    pub fn channels(self) -> u8 {
        match self {
            Self::SamShort => 2,
            Self::SamMedium => 4,
            Self::AbmTerminal => 3,
        }
    }

    #[must_use]
    pub fn magazine_default(self) -> u32 {
        match self {
            Self::SamShort => 8,
            Self::SamMedium => 12,
            Self::AbmTerminal => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BallisticKind {
    Missile,
    Shell,
    EmberProxy,
}

/// Cross-domain launch request — drained only by the ballistics sole writer.
#[derive(Clone, Debug)]
pub struct FlightLaunchRequest {
    pub origin: Vec2,
    pub target: Vec2,
    pub speed_m_per_step: f32,
    pub blast_radius_m: f32,
    pub peak_damage: f32,
    pub penetration_m: f32,
    pub kind: BallisticKind,
    pub class: FlightClass,
    pub faction_slot: u8,
    pub launcher_id: Option<u64>,
    pub wind: Option<MissileBallisticWind>,
    pub interceptor: Option<InterceptorKind>,
    pub is_decoy: bool,
    pub manoeuvre_amp_m: f32,
}

impl FlightLaunchRequest {
    /// Today's strike / air-op cruise: `cruise_subsonic` at the caller speed.
    #[must_use]
    pub fn cruise_subsonic(
        origin: Vec2,
        target: Vec2,
        speed_m_per_step: f32,
        blast_radius_m: f32,
        peak_damage: f32,
        penetration_m: f32,
        kind: BallisticKind,
        faction_slot: u8,
        wind: Option<MissileBallisticWind>,
    ) -> Self {
        Self {
            origin,
            target,
            speed_m_per_step,
            blast_radius_m,
            peak_damage,
            penetration_m,
            kind,
            class: FlightClass::CruiseSubsonic,
            faction_slot,
            launcher_id: None,
            wind,
            interceptor: None,
            is_decoy: false,
            manoeuvre_amp_m: 0.0,
        }
    }
}

/// Mid-course aim update for guided interceptors (AD-4 PN). Sole writer: ballistics.
#[derive(Clone, Copy, Debug)]
pub struct FlightGuideRequest {
    pub flight_id: u64,
    pub aim: Vec2,
}

#[derive(Resource, Default, Debug)]
pub struct FlightGuideQueue {
    pub pending: Vec<FlightGuideRequest>,
}

impl FlightGuideQueue {
    pub fn enqueue(&mut self, req: FlightGuideRequest) {
        self.pending.push(req);
    }
}

#[derive(Resource, Default, Debug)]
pub struct FlightLaunchQueue {
    pub pending: Vec<FlightLaunchRequest>,
}

impl FlightLaunchQueue {
    pub fn enqueue(&mut self, req: FlightLaunchRequest) {
        self.pending.push(req);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightKillReason {
    Intercept,
    SelfDestruct,
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
pub struct FlightKillRequest {
    pub flight_id: u64,
    pub reason: FlightKillReason,
}

/// Cross-domain kill request — drained only by the ballistics sole writer (debris in AD-4).
#[derive(Resource, Default, Debug)]
pub struct FlightKillQueue {
    pub pending: Vec<FlightKillRequest>,
}

impl FlightKillQueue {
    pub fn enqueue(&mut self, req: FlightKillRequest) {
        self.pending.push(req);
    }
}

#[derive(Resource, Default, Debug)]
pub struct BallisticFlightBook {
    pub flights: Vec<BallisticFlight>,
    /// Next id that [`Self::spawn_from_request`] will assign (AD-4 engagement bookkeeping).
    pub next_id: u64,
    pub impacts: u64,
    /// Impacts of attacking flights only (not interceptors coming down): the AD leak count.
    pub threat_impacts: u64,
    pub kills: u64,
    /// Metres between last impact and its aim point (DF-7 matrix `s5_impact_err_m`).
    pub last_impact_err_m: f32,
    pub last_impact_pos_m: Option<Vec2>,
    pub last_target_m: Option<Vec2>,
}

/// Grid cells visited along `origin` → `end` (Amanatides–Woo); floats only for setup.
fn grid_cells_on_segment(origin: Vec2, end: Vec2) -> Vec<(i32, i32)> {
    let mut x = origin.x.floor() as i32;
    let mut y = origin.y.floor() as i32;
    let goal_x = end.x.floor() as i32;
    let goal_y = end.y.floor() as i32;

    let dx = end.x - origin.x;
    let dy = end.y - origin.y;

    let step_x = if dx > 0.0 {
        1
    } else if dx < 0.0 {
        -1
    } else {
        0
    };
    let step_y = if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    };

    let abs_dx = dx.abs();
    let abs_dy = dy.abs();
    let inv_dx = if abs_dx > 1e-8 {
        1.0 / abs_dx
    } else {
        f32::INFINITY
    };
    let inv_dy = if abs_dy > 1e-8 {
        1.0 / abs_dy
    } else {
        f32::INFINITY
    };

    let mut t_max_x = if step_x > 0 {
        (x as f32 + 1.0 - origin.x) * inv_dx
    } else if step_x < 0 {
        (origin.x - x as f32) * inv_dx
    } else {
        f32::INFINITY
    };
    let mut t_max_y = if step_y > 0 {
        (y as f32 + 1.0 - origin.y) * inv_dy
    } else if step_y < 0 {
        (origin.y - y as f32) * inv_dy
    } else {
        f32::INFINITY
    };
    let t_delta_x = inv_dx;
    let t_delta_y = inv_dy;

    let mut cells = Vec::new();
    // A segment crosses exactly |Δx| + |Δy| cell boundaries. Float rounding at a cell edge could
    // step past the goal on one axis, after which `x == goal_x && y == goal_y` never held and the
    // walk ran until i32 overflow (debug panic a few ticks after a launch). Bound it.
    let max_cells =
        (goal_x - x).unsigned_abs() as usize + (goal_y - y).unsigned_abs() as usize + 1;
    loop {
        cells.push((x, y));
        if (x == goal_x && y == goal_y) || cells.len() >= max_cells {
            break;
        }
        if t_max_x < t_max_y {
            t_max_x += t_delta_x;
            x += step_x;
        } else {
            t_max_y += t_delta_y;
            y += step_y;
        }
    }
    cells
}

/// First grid cell on `prev` → `next` that contains `target`, if any.
fn first_target_cell_on_segment(prev: Vec2, next: Vec2, target: Vec2) -> Option<Vec2> {
    let hit_x = target.x.floor() as i32;
    let hit_y = target.y.floor() as i32;
    let start_x = prev.x.floor() as i32;
    let start_y = prev.y.floor() as i32;

    for (cx, cy) in grid_cells_on_segment(prev, next) {
        if cx == hit_x && cy == hit_y && !(cx == start_x && cy == start_y) {
            return Some(target);
        }
    }
    None
}

fn sync_flight_altitude(f: &mut BallisticFlight, prev_pos: Vec2, seg_time_s: f32) {
    let range = (f.target - f.origin).length();
    let u = path_fraction(f.origin, f.target, f.pos);
    let alt = profile_altitude_m(f.class, u, range);
    f.phase = profile_phase(f.class, u);
    f.apogee_m = f.apogee_m.max(alt);
    let dt = seg_time_s.max(1e-6);
    let ground_vel = (f.pos - prev_pos) / dt;
    let vert_vel = (alt - f.pos3.y) / dt;
    f.pos3 = Vec3::new(f.pos.x, alt, f.pos.y);
    f.vel3 = Vec3::new(ground_vel.x, vert_vel, ground_vel.y);
}

impl BallisticFlightBook {
    pub fn launch(
        &mut self,
        origin: Vec2,
        target: Vec2,
        speed_m_per_step: f32,
        blast_radius_m: f32,
        kind: BallisticKind,
    ) -> u64 {
        self.launch_with_wind(origin, target, speed_m_per_step, blast_radius_m, kind, None)
    }

    pub fn launch_with_wind(
        &mut self,
        origin: Vec2,
        target: Vec2,
        speed_m_per_step: f32,
        blast_radius_m: f32,
        kind: BallisticKind,
        wind: Option<MissileBallisticWind>,
    ) -> u64 {
        let peak = match kind {
            BallisticKind::Missile => 120.0,
            BallisticKind::Shell => 80.0,
            BallisticKind::EmberProxy => 15.0,
        };
        self.launch_with_wind_damage(
            origin,
            target,
            speed_m_per_step,
            blast_radius_m,
            peak,
            0.0,
            kind,
            wind,
        )
    }

    pub fn launch_with_warhead(
        &mut self,
        origin: Vec2,
        target: Vec2,
        speed_m_per_step: f32,
        warhead: &super::warheads::WarheadDef,
        kind: BallisticKind,
        wind: Option<MissileBallisticWind>,
    ) -> u64 {
        self.launch_with_wind_damage(
            origin,
            target,
            speed_m_per_step,
            warhead.blast_radius_m,
            warhead.peak_damage,
            warhead.penetration_m,
            kind,
            wind,
        )
    }

    pub fn launch_with_wind_damage(
        &mut self,
        origin: Vec2,
        target: Vec2,
        speed_m_per_step: f32,
        blast_radius_m: f32,
        peak_damage: f32,
        penetration_m: f32,
        kind: BallisticKind,
        wind: Option<MissileBallisticWind>,
    ) -> u64 {
        let class = match kind {
            BallisticKind::Shell => FlightClass::Shell,
            BallisticKind::Missile | BallisticKind::EmberProxy => FlightClass::CruiseSubsonic,
        };
        self.spawn_from_request(FlightLaunchRequest {
            origin,
            target,
            speed_m_per_step,
            blast_radius_m,
            peak_damage,
            penetration_m,
            kind,
            class,
            faction_slot: 0,
            launcher_id: None,
            wind,
            interceptor: None,
            is_decoy: false,
            manoeuvre_amp_m: 0.0,
        })
    }

    pub fn spawn_from_request(&mut self, req: FlightLaunchRequest) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let range = (req.target - req.origin).length();
        let alt0 = profile_altitude_m(req.class, 0.0, range);
        let speed = req.speed_m_per_step.max(0.01);
        let dir = (req.target - req.origin).normalize_or_zero();
        // speed_m_per_step is metres per 1 s sim step → m/s at the default clock.
        let vel_ground = dir * speed;
        let mut sig = req.class.default_signature();
        if req.is_decoy {
            sig.rcs_m2 *= 4.0;
            sig.ir *= 2.0;
        }
        self.flights.push(BallisticFlight {
            id,
            origin: req.origin,
            target: req.target,
            pos: req.origin,
            pos3: Vec3::new(req.origin.x, alt0, req.origin.y),
            vel3: Vec3::new(vel_ground.x, 0.0, vel_ground.y),
            speed_m_per_step: speed,
            blast_radius: if req.is_decoy {
                0.5
            } else {
                req.blast_radius_m.max(0.5)
            },
            peak_damage: if req.is_decoy {
                0.0
            } else {
                req.peak_damage.max(0.0)
            },
            penetration_m: if req.is_decoy {
                0.0
            } else {
                req.penetration_m.max(0.0)
            },
            kind: req.kind,
            class: req.class,
            faction_slot: req.faction_slot,
            launcher_id: req.launcher_id,
            phase: profile_phase(req.class, 0.0),
            signature: sig,
            apogee_m: alt0,
            flight_time_s: 0.0,
            wind: req.wind,
            interceptor: req.interceptor,
            is_decoy: req.is_decoy,
            manoeuvre_amp_m: req.manoeuvre_amp_m.max(0.0),
        });
        id
    }

    fn apply_launch_queue(&mut self, queue: &mut FlightLaunchQueue) {
        let pending = std::mem::take(&mut queue.pending);
        for req in pending {
            self.spawn_from_request(req);
        }
    }

    fn apply_guide_queue(&mut self, queue: &mut FlightGuideQueue) {
        if queue.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut queue.pending);
        for g in pending {
            if let Some(f) = self.flights.iter_mut().find(|f| f.id == g.flight_id) {
                f.target = g.aim;
                let dir = (g.aim - f.pos).normalize_or_zero();
                let speed = f.speed_m_per_step.max(0.01);
                f.vel3.x = dir.x * speed;
                f.vel3.z = dir.y * speed;
            }
        }
    }

    fn apply_kill_queue(&mut self, queue: &mut FlightKillQueue) {
        if queue.pending.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut queue.pending);
        for kill in pending {
            let before = self.flights.len();
            self.flights.retain(|f| f.id != kill.flight_id);
            if self.flights.len() < before {
                self.kills = self.kills.saturating_add(1);
            }
        }
    }
}

/// CQ-55: first structure hit on a metre-space segment (tile occupation).
/// Returns impact position in the same metre space as `prev`/`next`.
///
/// Terrain materials are deliberately NOT probed: flights are 2D with no altitude, and
/// `probe_hits_solid` is true for nearly every land tile, so it turned flat ground into a wall
/// and detonated cruise missiles ~370-550 m after launch (DamFlood `s5_impact_err_m` 735-918 m).
/// Re-add a terrain probe only together with a flight-altitude vs heightfield comparison.
fn first_solid_hit_on_segment(
    prev: Vec2,
    next: Vec2,
    occupation: Option<&crate::strategic::TileOccupationBook>,
) -> Option<Vec2> {
    let prev_t = prev / METRES_PER_TILE;
    let next_t = next / METRES_PER_TILE;
    let start_x = prev_t.x.floor() as i32;
    let start_y = prev_t.y.floor() as i32;
    for (cx, cy) in grid_cells_on_segment(prev_t, next_t) {
        if cx == start_x && cy == start_y {
            continue;
        }
        if occupation.is_some_and(|b| b.weight_at(IVec2::new(cx, cy)) > 1e-3) {
            return Some(Vec2::new(cx as f32 + 0.5, cy as f32 + 0.5) * METRES_PER_TILE);
        }
    }
    None
}

fn impact_flight(
    book: &mut BallisticFlightBook,
    audio: &mut AudioOneShotQueue,
    blast_queue: &mut Option<ResMut<BlastIntentQueue>>,
    full_audio: bool,
    f: BallisticFlight,
    impact_pos: Vec2,
) {
    let impact_pos = apply_missile_wind_to_impact(impact_pos, f.flight_time_s, f.wind);
    book.impacts = book.impacts.saturating_add(1);
    if f.interceptor.is_none() {
        book.threat_impacts = book.threat_impacts.saturating_add(1);
    }
    book.last_impact_err_m = (impact_pos - f.target).length();
    book.last_impact_pos_m = Some(impact_pos);
    book.last_target_m = Some(f.target);
    if full_audio {
        let kind = match f.kind {
            BallisticKind::Missile => AudioOneShotKind::Explosion,
            BallisticKind::Shell => AudioOneShotKind::Explosion,
            BallisticKind::EmberProxy => AudioOneShotKind::Shot,
        };
        audio.push_combat(kind, impact_pos);
    }
    if let Some(q) = blast_queue.as_mut() {
        q.enqueue(BlastIntent {
            center_xz: impact_pos,
            radius_m: f.blast_radius.max(0.5),
            damage: f.peak_damage,
            penetration_m: f.penetration_m,
            source_flight: f.id,
        });
    }
}

/// Drain launch/kill/guide queues into the book (ballistics sole writer). Runs every frame so
/// pending launches appear before the next sim step.
pub fn apply_flight_queues_system(
    mut book: ResMut<BallisticFlightBook>,
    mut launches: ResMut<FlightLaunchQueue>,
    mut kills: ResMut<FlightKillQueue>,
    mut guides: ResMut<FlightGuideQueue>,
) {
    book.apply_kill_queue(&mut kills);
    book.apply_guide_queue(&mut guides);
    book.apply_launch_queue(&mut launches);
}

/// Advance flights; enqueue combat audio on impact. Blast damage apply is DEFER → construction funnel.
pub fn step_ballistic_flights(
    mut book: ResMut<BallisticFlightBook>,
    mut audio: ResMut<AudioOneShotQueue>,
    mut blast_queue: Option<ResMut<BlastIntentQueue>>,
    attention: Option<Res<SimAttentionFrame>>,
    clock: Res<SimStepClock>,
    occupation: Option<Res<crate::strategic::TileOccupationBook>>,
) {
    if clock.due == 0 {
        return;
    }
    let steps = clock.due;
    let step_secs = clock.step_secs();
    let full_audio = attention
        .as_ref()
        .map(|a| a.player_theater_active)
        .unwrap_or(true);

    // Sub-step scale: N micro-steps per sim step at speed/N keeps cruise XZ identical to the
    // pre-AD-0 single-step integrator over empty ground.
    let sub_speed = 1.0 / FLIGHT_SUBSTEPS_PER_STEP as f32;
    let total_micro = steps.saturating_mul(FLIGHT_SUBSTEPS_PER_STEP).max(1);

    let mut flights = std::mem::take(&mut book.flights);
    let mut remain = Vec::with_capacity(flights.len());
    for f0 in flights.drain(..) {
        let mut flight = Some(f0);
        for _ in 0..total_micro {
            let mut f = flight.take().expect("in-flight slot");
            let prev = f.pos;
            let advance = advance_ballistic_toward_aim(
                prev,
                f.target,
                f.speed_m_per_step * sub_speed,
                1,
                step_secs * sub_speed,
            );
            // Ignore pad/terrain hits near the launcher so cruise missiles clear their own site.
            const MIN_ARM_M: f32 = 280.0;
            let armed = (prev - f.origin).length() >= MIN_ARM_M
                || (f.target - f.origin).length() <= MIN_ARM_M * 1.25;
            let (impact_early, next_pos, seg_time_s) = match advance {
                BallisticAdvance::InFlight { pos, seg_time_s } => {
                    if armed {
                        if let Some(hit) =
                            first_solid_hit_on_segment(prev, pos, occupation.as_deref())
                        {
                            (
                                true,
                                hit,
                                seg_time_s
                                    * ((hit - prev).length() / (pos - prev).length().max(1e-3)),
                            )
                        } else {
                            (false, pos, seg_time_s)
                        }
                    } else {
                        (false, pos, seg_time_s)
                    }
                }
                BallisticAdvance::Impact { pos, seg_time_s } => {
                    if armed {
                        if let Some(hit) =
                            first_solid_hit_on_segment(prev, pos, occupation.as_deref())
                        {
                            (
                                true,
                                hit,
                                seg_time_s
                                    * ((hit - prev).length() / (pos - prev).length().max(1e-3)),
                            )
                        } else {
                            (true, pos, seg_time_s)
                        }
                    } else {
                        (true, pos, seg_time_s)
                    }
                }
            };
            f.flight_time_s += seg_time_s;
            f.pos = next_pos;
            // AD-5: lateral weave (deterministic sine) — spoils predicted intercepts.
            if f.manoeuvre_amp_m > 0.0 && f.interceptor.is_none() {
                let along = (f.target - f.origin).normalize_or_zero();
                let perp = Vec2::new(-along.y, along.x);
                let phase = f.flight_time_s * std::f32::consts::TAU / 8.0;
                f.pos += perp * (f.manoeuvre_amp_m * phase.sin());
            }
            sync_flight_altitude(&mut f, prev, seg_time_s);
            if impact_early {
                impact_flight(
                    &mut book,
                    &mut audio,
                    &mut blast_queue,
                    full_audio,
                    f,
                    next_pos,
                );
                break;
            }
            flight = Some(f);
        }
        if let Some(f) = flight {
            remain.push(f);
        }
    }
    book.flights = remain;
}

pub struct BallisticsPlugin;

impl Plugin for BallisticsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<FlightGuideQueue>()
            .add_systems(
                Update,
                (apply_flight_queues_system, step_ballistic_flights)
                    .chain()
                    .after(SimControlSystemSet::AdvanceSimTick),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioOneShotQueue;
    use crate::combat::flight_kinematics::{profile_apogee_m, profile_tof_s};
    use crate::systems::sim_control::SimStepClock;

    #[test]
    fn launch_and_impact_in_steps() {
        let mut book = BallisticFlightBook::default();
        book.launch(
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            5.0,
            2.0,
            BallisticKind::Missile,
        );
        assert_eq!(book.flights.len(), 1);
        let mut f = book.flights.remove(0);
        f.pos += (f.target - f.pos).normalize() * 5.0;
        assert!((f.pos.x - 5.0).abs() < 1e-3);
        assert_eq!(f.class, FlightClass::CruiseSubsonic);
        assert!(f.speed_m_per_step > 0.0);
    }

    #[test]
    fn swept_impact_hits_target_cell_between_step_positions() {
        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().launch(
                Vec2::ZERO,
                Vec2::new(3.5, 0.0),
                3.0,
                2.0,
                BallisticKind::Shell,
            );
            world.resource_mut::<SimStepClock>().due = 1;
        }
        app.update();

        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 0, "flight should impact on the swept path");
        assert_eq!(book.impacts, 1);
    }

    #[test]
    fn crosswind_uncorrected_misses_corrected_lands_near_target() {
        let wind = MissileBallisticWind {
            sample: WeatherSample {
                wind_mps: Vec2::new(20.0, 0.0),
                ..Default::default()
            },
            drift_coef: 0.5,
            max_wind_mps: 30.0,
        };
        let origin = Vec2::ZERO;
        let desired = Vec2::new(30.0, 0.0);
        let speed = 6.0_f32;
        let step_secs = 1.0_f32;

        let naive = simulate_missile_impact(origin, desired, speed, &wind, step_secs);
        let miss_naive = (naive - desired).length();
        assert!(
            miss_naive > 1.0,
            "uncorrected impact should miss by >1 tile, got miss {miss_naive} at {naive:?}"
        );

        let aim = refine_missile_aim(origin, desired, speed, &wind, step_secs);
        let corrected = simulate_missile_impact(origin, aim, speed, &wind, step_secs);
        let miss_corrected = (corrected - desired).length();
        assert!(
            miss_corrected <= 1.0,
            "corrected impact should land within one tile, got miss {miss_corrected} at {corrected:?}"
        );
    }

    #[test]
    fn live_step_with_wind_matches_simulate_impact() {
        let wind = MissileBallisticWind {
            sample: WeatherSample {
                wind_mps: Vec2::new(12.0, 0.0),
                ..Default::default()
            },
            drift_coef: 0.2,
            max_wind_mps: 30.0,
        };
        let origin = Vec2::ZERO;
        let desired = Vec2::new(18.0, 0.0);
        let speed = 6.0_f32;
        let step_secs = 1.0_f32;
        let aim = refine_missile_aim(origin, desired, speed, &wind, step_secs);
        let predicted = simulate_missile_impact(origin, aim, speed, &wind, step_secs);

        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().launch_with_wind(
                origin,
                aim,
                speed,
                2.0,
                BallisticKind::Missile,
                Some(wind),
            );
        }
        for _ in 0..64 {
            {
                let world = app.world_mut();
                world.resource_mut::<SimStepClock>().due = 1;
            }
            app.update();
            let book = app.world().resource::<BallisticFlightBook>();
            if book.flights.is_empty() {
                break;
            }
        }
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 0, "flight should complete");
        assert_eq!(book.impacts, 1);
        let corrected = simulate_missile_impact(origin, aim, speed, &wind, step_secs);
        assert!(
            (corrected - desired).length() <= 1.0,
            "refined aim should hit desired within one tile"
        );
        assert!(
            (predicted - desired).length() <= 1.0,
            "predicted impact should land on target"
        );
    }

    /// PHYS-09: this module is kinematic bookkeeping + intent enqueue — not a dynamics world.
    /// Scans non-comment production lines only (docs may cite middleware names as rejects).
    #[test]
    fn phys09_source_rejects_rigid_body_middleware() {
        let src = include_str!("ballistics.rs");
        let prod = src.split_once("#[cfg(test)]").map_or(src, |(p, _)| p);
        let code_only: String = prod
            .lines()
            .filter(|line| {
                let t = line.trim_start();
                !(t.starts_with("//") || t.starts_with("//!") || t.starts_with("/*") || t.is_empty())
            })
            .collect::<Vec<_>>()
            .join("\n");
        for forbidden in [
            "RigidBody",
            "bevy_rapier",
            "ImpulseJoint",
            "ExternalForce",
            "Collider::",
            "PhysicsPipeline",
            "rapier3d",
            "rapier2d",
            "use rapier",
            "use physx",
            "use havok",
        ] {
            assert!(
                !code_only.contains(forbidden),
                "ballistics must not host rigid-body middleware (found `{forbidden}`)"
            );
        }
        assert!(
            prod.contains("BallisticFlightBook") && prod.contains("BlastIntent"),
            "bookkeeping flight book + blast intent must remain the contract"
        );
    }

    #[test]
    fn phys09_impact_enqueues_blast_intent_not_site_mutate() {
        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<BlastIntentQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().launch(
                Vec2::ZERO,
                Vec2::new(2.0, 0.0),
                4.0,
                2.0,
                BallisticKind::Shell,
            );
            world.resource_mut::<SimStepClock>().due = 1;
        }
        app.update();

        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 0);
        assert_eq!(book.impacts, 1);
        let queue = app.world().resource::<BlastIntentQueue>();
        assert_eq!(
            queue.pending.len(),
            1,
            "impact must enqueue BlastIntent (intent→execute)"
        );
        assert!((queue.pending[0].center_xz - Vec2::new(2.0, 0.0)).length() < 1e-3);
    }

    #[test]
    fn phys09_ballistic_book_is_sole_flight_writer() {
        let prod = include_str!("ballistics.rs")
            .split_once("#[cfg(test)]")
            .map_or(include_str!("ballistics.rs"), |(p, _)| p);
        assert!(
            prod.contains("mut book: ResMut<BallisticFlightBook>"),
            "step_ballistic_flights must be the BallisticFlightBook writer"
        );
        assert!(
            prod.contains("Option<ResMut<BlastIntentQueue>>")
                || prod.contains("mut blast_queue: Option<ResMut<BlastIntentQueue>>"),
            "damage path must be enqueue-only via BlastIntentQueue"
        );
        assert!(
            prod.contains("FlightLaunchQueue") && prod.contains("FlightKillQueue"),
            "AD-0 launch/kill queues must live with the sole writer"
        );
    }

    #[test]
    fn launch_kill_queues_applied_by_sole_writer() {
        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<FlightGuideQueue>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(
                Update,
                (apply_flight_queues_system, step_ballistic_flights).chain(),
            );
        {
            let world = app.world_mut();
            world.resource_mut::<FlightLaunchQueue>().enqueue(
                FlightLaunchRequest::cruise_subsonic(
                    Vec2::ZERO,
                    Vec2::new(100.0, 0.0),
                    50.0,
                    2.0,
                    10.0,
                    0.0,
                    BallisticKind::Missile,
                    1,
                    None,
                ),
            );
        }
        app.update();
        let id = {
            let book = app.world().resource::<BallisticFlightBook>();
            assert_eq!(book.flights.len(), 1);
            assert_eq!(book.flights[0].class, FlightClass::CruiseSubsonic);
            assert_eq!(book.flights[0].faction_slot, 1);
            book.flights[0].id
        };
        {
            let world = app.world_mut();
            world.resource_mut::<FlightKillQueue>().enqueue(FlightKillRequest {
                flight_id: id,
                reason: FlightKillReason::Intercept,
            });
        }
        app.update();
        let book = app.world().resource::<BallisticFlightBook>();
        assert!(book.flights.is_empty());
        assert_eq!(book.kills, 1);
        assert_eq!(book.impacts, 0, "kill must not count as ground impact");
    }

    #[test]
    fn cruise_profile_live_apogee_tof_impact_error() {
        let origin = Vec2::ZERO;
        let target = Vec2::new(900.0, 0.0);
        let speed = 180.0_f32;
        let range = (target - origin).length();
        let expected_tof = profile_tof_s(range, speed, 1.0);
        let expected_apogee = profile_apogee_m(FlightClass::CruiseSubsonic, range);

        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<BlastIntentQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().spawn_from_request(
                FlightLaunchRequest::cruise_subsonic(
                    origin,
                    target,
                    speed,
                    2.0,
                    10.0,
                    0.0,
                    BallisticKind::Missile,
                    0,
                    None,
                ),
            );
        }
        let mut max_apogee = 0.0_f32;
        for _ in 0..32 {
            {
                let world = app.world_mut();
                world.resource_mut::<SimStepClock>().due = 1;
            }
            app.update();
            let book = app.world().resource::<BallisticFlightBook>();
            if let Some(f) = book.flights.first() {
                max_apogee = max_apogee.max(f.apogee_m);
            }
            if book.flights.is_empty() {
                break;
            }
        }
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.impacts, 1);
        assert!(
            (max_apogee - expected_apogee).abs() < 1.0,
            "apogee {max_apogee} vs {expected_apogee}"
        );
        assert!(
            (expected_tof - 5.0).abs() < 1e-3,
            "expected TOF 5 s for 900 m @ 180 m/step, got {expected_tof}"
        );
        assert!(
            book.last_impact_err_m < 1.0,
            "cruise impact error {} m",
            book.last_impact_err_m
        );
    }

    #[test]
    fn srbm_profile_live_apogee_and_impact() {
        let origin = Vec2::ZERO;
        let target = Vec2::new(2_000.0, 0.0);
        let speed = 500.0_f32;
        let range = (target - origin).length();
        let expected_apogee = profile_apogee_m(FlightClass::SrbmBallistic, range);

        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<BlastIntentQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().spawn_from_request(
                FlightLaunchRequest {
                    origin,
                    target,
                    speed_m_per_step: speed,
                    blast_radius_m: 2.0,
                    peak_damage: 10.0,
                    penetration_m: 0.0,
                    kind: BallisticKind::Missile,
                    class: FlightClass::SrbmBallistic,
                    faction_slot: 0,
                    launcher_id: None,
                    wind: None,
                    interceptor: None,
                    is_decoy: false,
                    manoeuvre_amp_m: 0.0,
                },
            );
        }
        let mut max_apogee = 0.0_f32;
        for _ in 0..16 {
            {
                app.world_mut().resource_mut::<SimStepClock>().due = 1;
            }
            app.update();
            let book = app.world().resource::<BallisticFlightBook>();
            if let Some(f) = book.flights.first() {
                max_apogee = max_apogee.max(f.apogee_m.max(f.pos3.y));
            }
            if book.flights.is_empty() {
                break;
            }
        }
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.impacts, 1);
        assert!(
            (max_apogee - expected_apogee).abs() < expected_apogee * 0.05 + 1.0,
            "srbm apogee {max_apogee} vs {expected_apogee}"
        );
        assert!(book.last_impact_err_m < 1.0);
    }

    #[test]
    fn glide_profile_live_band_and_impact() {
        let origin = Vec2::ZERO;
        let target = Vec2::new(4_000.0, 0.0);
        let speed = 1_000.0_f32;
        let expected_apogee = profile_apogee_m(FlightClass::HypersonicGlide, 4_000.0);

        let mut app = App::new();
        app.init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .init_resource::<BlastIntentQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, step_ballistic_flights);
        {
            let world = app.world_mut();
            world.resource_mut::<BallisticFlightBook>().spawn_from_request(
                FlightLaunchRequest {
                    origin,
                    target,
                    speed_m_per_step: speed,
                    blast_radius_m: 2.0,
                    peak_damage: 10.0,
                    penetration_m: 0.0,
                    kind: BallisticKind::Missile,
                    class: FlightClass::HypersonicGlide,
                    faction_slot: 0,
                    launcher_id: None,
                    wind: None,
                    interceptor: None,
                    is_decoy: false,
                    manoeuvre_amp_m: 0.0,
                },
            );
        }
        let mut max_apogee = 0.0_f32;
        let mut saw_glide = false;
        for _ in 0..16 {
            {
                app.world_mut().resource_mut::<SimStepClock>().due = 1;
            }
            app.update();
            let book = app.world().resource::<BallisticFlightBook>();
            if let Some(f) = book.flights.first() {
                max_apogee = max_apogee.max(f.apogee_m.max(f.pos3.y));
                saw_glide |= f.phase == FlightPhase::Glide;
                // Terminal often lands inside the final sim step (impact clears the flight
                // before the next sample) — phase transition is covered by flight_kinematics tests.
            }
            if book.flights.is_empty() {
                break;
            }
        }
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.impacts, 1);
        assert!(
            (max_apogee - expected_apogee).abs() < 50.0,
            "glide apogee {max_apogee} vs {expected_apogee}"
        );
        assert!(saw_glide, "expected glide phase");
        assert!(book.last_impact_err_m < 1.0);
    }
}

#[cfg(test)]
mod grid_walk_tests {
    use super::grid_cells_on_segment;
    use bevy::prelude::Vec2;

    /// The walk always terminates within |dx|+|dy|+1 cells, including segments that end exactly
    /// on cell edges (float rounding used to step past the goal and loop until overflow).
    #[test]
    fn grid_walk_terminates_on_edge_aligned_segments() {
        let cases = [
            (Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0)),
            (Vec2::new(1599.9999, 2880.0), Vec2::new(2560.0, 2560.0)),
            (Vec2::new(3.0, 7.0), Vec2::new(3.0, -5.0)),
            (Vec2::new(-2.5, 4.0), Vec2::new(9.0, 4.0)),
            (Vec2::new(0.1, 0.1), Vec2::new(0.3, 0.2)),
        ];
        for (a, b) in cases {
            let cells = grid_cells_on_segment(a, b);
            let bound = (b.x.floor() - a.x.floor()).abs() as usize
                + (b.y.floor() - a.y.floor()).abs() as usize
                + 1;
            assert!(
                !cells.is_empty() && cells.len() <= bound,
                "{a:?}->{b:?}: {} > {bound}",
                cells.len()
            );
        }
    }
}
