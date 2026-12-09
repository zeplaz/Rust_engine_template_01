//! AD-1b — deterministic AI salvo planner (scripted vs AI mode).

use bevy::prelude::*;

use crate::combat::flight_kinematics::FlightClass;
use crate::combat::air_vehicle_catalog::AirVehicleCatalog;
use crate::combat::warheads::WarheadCatalog;
use crate::scenario::launch_salvo::LaunchSalvoBook;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

pub const DEFAULT_ATTACK_SEED: u64 = 0xAD01_BEEF;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AirAttackMode {
    /// Scenario `LaunchSalvo` steps only (DamFlood AD baseline).
    #[default]
    Scripted,
    /// Planner builds mixed waves from seed + target list.
    Ai,
}

#[derive(Clone, Debug)]
pub struct AirAttackTarget {
    pub name: &'static str,
    pub pos_m: Vec2,
    /// Relative value — higher = earlier / heavier waves.
    pub value: f32,
}

/// Attacking-faction AI salvo state (AD-1b). Sole writer: [`tick_air_attack_planner_system`].
#[derive(Resource, Debug)]
pub struct AirAttackPlanner {
    pub mode: AirAttackMode,
    pub faction_slot: u8,
    pub seed: u64,
    pub origin_m: Vec2,
    pub targets: Vec<AirAttackTarget>,
    /// Wave index already fired (0..N).
    pub next_wave: u8,
    pub last_wave_step: u64,
    /// Sim steps between waves.
    pub wave_gap_s: u64,
    pub armed: bool,
}

impl Default for AirAttackPlanner {
    fn default() -> Self {
        let t = TILE_METRES_GAMEPLAY;
        Self {
            mode: AirAttackMode::Scripted,
            faction_slot: 1,
            seed: DEFAULT_ATTACK_SEED,
            origin_m: Vec2::new(160.0 * t + t * 0.5, 230.0 * t + t * 0.5),
            targets: default_dam_valley_targets(t),
            next_wave: 0,
            last_wave_step: 0,
            wave_gap_s: 80,
            armed: false,
        }
    }
}

fn default_dam_valley_targets(t: f32) -> Vec<AirAttackTarget> {
    vec![
        AirAttackTarget {
            name: "dam",
            pos_m: Vec2::new(160.0 * t + t * 0.5, 160.0 * t + t * 0.5),
            value: 1.0,
        },
        AirAttackTarget {
            name: "powerhouse",
            pos_m: Vec2::new(180.0 * t + t * 0.5, 140.0 * t + t * 0.5),
            value: 0.85,
        },
        AirAttackTarget {
            name: "bridge",
            pos_m: Vec2::new(155.0 * t + t * 0.5, 175.0 * t + t * 0.5),
            value: 0.7,
        },
        AirAttackTarget {
            name: "town",
            pos_m: Vec2::new(212.0 * t + t * 0.5, 196.0 * t + t * 0.5),
            value: 0.55,
        },
    ]
}

#[derive(Clone, Debug)]
pub struct PlannedSalvoLine {
    pub class_id: &'static str,
    pub count: u32,
    pub interval_s: u32,
    pub target_idx: usize,
    pub is_decoy: bool,
}

/// Pure planner — same seed ⇒ same lines (unit-tested).
#[must_use]
pub fn plan_ai_salvo_wave(seed: u64, wave: u8, target_count: usize) -> Vec<PlannedSalvoLine> {
    let n = target_count.max(1);
    let pick = |w: u8, salt: u64| ((seed ^ (w as u64).wrapping_mul(0x9E37) ^ salt) % n as u64) as usize;
    match wave {
        0 => vec![
            PlannedSalvoLine {
                class_id: "cruise_subsonic",
                count: 3,
                interval_s: 3,
                target_idx: pick(0, 1),
                is_decoy: false,
            },
            PlannedSalvoLine {
                class_id: "cruise_subsonic",
                count: 2,
                interval_s: 2,
                target_idx: pick(0, 2),
                is_decoy: true, // soak channels
            },
        ],
        1 => vec![
            PlannedSalvoLine {
                class_id: "srbm_ballistic",
                count: 2,
                interval_s: 4,
                target_idx: pick(1, 3),
                is_decoy: false,
            },
            PlannedSalvoLine {
                class_id: "cruise_subsonic",
                count: 2,
                interval_s: 3,
                target_idx: pick(1, 4),
                is_decoy: false,
            },
        ],
        2 => vec![
            PlannedSalvoLine {
                class_id: "quasi_ballistic",
                count: 2,
                interval_s: 4,
                target_idx: pick(2, 5),
                is_decoy: false,
            },
            PlannedSalvoLine {
                class_id: "hypersonic_glide",
                count: 1,
                interval_s: 5,
                target_idx: pick(2, 6),
                is_decoy: false,
            },
        ],
        3 => vec![
            PlannedSalvoLine {
                class_id: "cruise_subsonic",
                count: 6,
                interval_s: 2,
                target_idx: pick(3, 7),
                is_decoy: false,
            },
            PlannedSalvoLine {
                class_id: "srbm_ballistic",
                count: 2,
                interval_s: 3,
                target_idx: pick(3, 8),
                is_decoy: false,
            },
        ],
        _ => Vec::new(),
    }
}

/// Arm + fire AI waves into [`LaunchSalvoBook`] when mode is Ai.
pub fn tick_air_attack_planner_system(
    clock: Res<SimStepClock>,
    mut planner: ResMut<AirAttackPlanner>,
    mut book: ResMut<LaunchSalvoBook>,
    catalog: Option<Res<AirVehicleCatalog>>,
    warheads: Option<Res<WarheadCatalog>>,
) {
    if clock.due == 0 || planner.mode != AirAttackMode::Ai || !planner.armed {
        return;
    }
    if planner.next_wave >= 4 {
        return;
    }
    let step = clock.steps;
    if planner.next_wave > 0 && step < planner.last_wave_step.saturating_add(planner.wave_gap_s) {
        return;
    }
    // Wait for scripted book to drain before stacking AI waves on wave 0 only if busy.
    if planner.next_wave == 0 && book.active_count() > 0 {
        return;
    }

    let Some(catalog) = catalog.as_ref() else {
        return;
    };
    let lines = plan_ai_salvo_wave(planner.seed, planner.next_wave, planner.targets.len());
    if lines.is_empty() {
        planner.next_wave = planner.next_wave.saturating_add(1);
        return;
    }

    for line in lines {
        let target = planner
            .targets
            .get(line.target_idx)
            .or_else(|| planner.targets.first())
            .map(|t| t.pos_m)
            .unwrap_or(planner.origin_m);
        let class = catalog.class_of(line.class_id);
        let speed = catalog.speed_m_per_step(line.class_id);
        let (blast, peak, pen) = warheads
            .as_ref()
            .map(|w| {
                let d = w.default_def();
                (d.blast_radius_m, d.peak_damage, d.penetration_m)
            })
            .unwrap_or((40.0, 120.0, 4.0));
        // Decoys: still launch as cruise with zero damage stamped later; catalog speed.
        let (blast, peak, pen) = if line.is_decoy {
            (0.5, 0.0, 0.0)
        } else {
            (blast, peak, pen)
        };
        let manoeuvre = match class {
            FlightClass::QuasiBallistic | FlightClass::HypersonicGlide => 80.0,
            FlightClass::CruiseSupersonic => 40.0,
            _ => 0.0,
        };
        book.schedule_ex(crate::scenario::launch_salvo::SalvoScheduleArgs {
            faction_slot: planner.faction_slot,
            origin_m: planner.origin_m,
            target_m: target,
            class_id: line.class_id.to_string(),
            class,
            speed_m_per_step: speed,
            blast_radius_m: blast,
            peak_damage: peak,
            penetration_m: pen,
            count: line.count,
            interval_s: line.interval_s,
            now_step: step,
            is_decoy: line.is_decoy,
            manoeuvre_amp_m: manoeuvre,
        });
    }
    planner.last_wave_step = step;
    planner.next_wave = planner.next_wave.saturating_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_wave_plan() {
        let a = plan_ai_salvo_wave(DEFAULT_ATTACK_SEED, 0, 4);
        let b = plan_ai_salvo_wave(DEFAULT_ATTACK_SEED, 0, 4);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.class_id, y.class_id);
            assert_eq!(x.count, y.count);
            assert_eq!(x.target_idx, y.target_idx);
            assert_eq!(x.is_decoy, y.is_decoy);
        }
    }

    #[test]
    fn different_seed_can_retarget() {
        let a = plan_ai_salvo_wave(1, 0, 4);
        let b = plan_ai_salvo_wave(2, 0, 4);
        // At least one target index differs across seeds for wave 0 (salted picks).
        assert!(
            a.iter().zip(b.iter()).any(|(x, y)| x.target_idx != y.target_idx)
                || a[0].target_idx != b[0].target_idx
        );
    }

    #[test]
    fn wave0_mixes_live_and_decoy_cruise() {
        let lines = plan_ai_salvo_wave(DEFAULT_ATTACK_SEED, 0, 4);
        assert!(lines.iter().any(|l| !l.is_decoy && l.class_id == "cruise_subsonic"));
        assert!(lines.iter().any(|l| l.is_decoy));
    }
}
