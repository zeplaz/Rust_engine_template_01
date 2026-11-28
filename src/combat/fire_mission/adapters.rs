//! Domain launch adapters — enqueue into existing ballistics / MissionBook paths.

use bevy::prelude::*;

use super::book::StrikePackageBook;
use super::capable::{ActiveMissionTask, ArtilleryMagazine, FireCapable, MissionTaskState};
use super::types::{DomainParams, FireDomain, PackageStatus, RowStatus};
use crate::combat::ballistics::{BallisticFlightBook, BallisticKind};
use crate::combat::capability_toe::MissileClass;
use crate::combat::drone_missions::{
    AirOpZone, DroneAo, DroneMissionKind, DroneRole, MissionIntent, MissionIntentQueue,
};
use crate::combat::formation::Formation;
use crate::combat::missile_supply::MissilePackage;
use crate::combat::warheads::{apply_cep_offset, StrikeOrder, StrikeOrderQueue, WarheadCatalog};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const SHELL_SPEED_M_PER_STEP: f32 = 180.0;

/// Drain ActiveMissionTask Firing states into StrikeOrder / MissionIntent / shell ballistics.
pub fn emit_fire_mission_launches_system(
    mut book: ResMut<StrikePackageBook>,
    warheads: Res<WarheadCatalog>,
    mut strike_q: ResMut<StrikeOrderQueue>,
    mut flights: ResMut<BallisticFlightBook>,
    mut mission_intents: ResMut<MissionIntentQueue>,
    mut tasks: Query<(
        Entity,
        &Transform,
        &FireCapable,
        &mut ActiveMissionTask,
        Option<&mut MissilePackage>,
        Option<&mut ArtilleryMagazine>,
        Option<&Formation>,
    )>,
) {
    for (_entity, xf, capable, mut task, mut missiles, mut arty_mag, formation) in tasks.iter_mut()
    {
        if !matches!(task.state, MissionTaskState::Firing) {
            continue;
        }
        if task.remaining_rounds_in_volley == 0 {
            task.state = MissionTaskState::Reloading;
            continue;
        }

        let Some(pkg) = book.get_mut(&task.package_id) else {
            continue;
        };
        if !matches!(pkg.status, PackageStatus::Active) {
            continue;
        }
        let Some(row) = pkg
            .targets
            .iter_mut()
            .find(|t| t.target_id == task.target_id)
        else {
            continue;
        };
        row.row_status = RowStatus::Engaging;

        let origin = Vec2::new(xf.translation.x, xf.translation.z);
        let mut aim = task.locked_target_pos;
        let faction = formation.map(|f| f.faction_slot).unwrap_or(0);

        let fired = match capable.domain {
            FireDomain::Missile => {
                let (warhead_id, munition) = match &row.domain_params {
                    DomainParams::Missile {
                        warhead_id,
                        munition,
                        ..
                    } => (warhead_id.clone(), munition.clone()),
                    _ => ("medium".into(), "GenericCruise".into()),
                };
                let class = MissileClass::parse(&munition).unwrap_or(MissileClass::GenericCruise);
                let took = missiles
                    .as_mut()
                    .map(|m| m.take(class, 1))
                    .unwrap_or(1);
                if took == 0 {
                    task.state = MissionTaskState::Reloading;
                    false
                } else {
                    let wh = warheads.get(&warhead_id).unwrap_or_else(|| warheads.default_def());
                    let seed =
                        hash_launch(&task.package_id, &task.target_id, task.remaining_rounds_in_volley);
                    aim = apply_cep_offset(aim, wh.cep_m, seed);
                    strike_q.enqueue(StrikeOrder {
                        origin_xz_m: origin,
                        target_xz_m: aim,
                        warhead_id: wh.id.clone(),
                    });
                    true
                }
            }
            FireDomain::Artillery => {
                let (shell, mrsi) = match &row.domain_params {
                    DomainParams::Artillery { shell, mrsi, .. } => (shell.clone(), *mrsi),
                    _ => ("HE".into(), false),
                };
                let ok = arty_mag
                    .as_mut()
                    .map(|m| m.take_shell(&shell))
                    .unwrap_or(true);
                if !ok {
                    task.state = MissionTaskState::Reloading;
                    false
                } else {
                    let wh_id = if shell.eq_ignore_ascii_case("SMOKE") {
                        "small"
                    } else {
                        "medium"
                    };
                    let wh = warheads.get(wh_id).unwrap_or_else(|| warheads.default_def());
                    let seed =
                        hash_launch(&task.package_id, &task.target_id, task.remaining_rounds_in_volley);
                    let mrsi_bias = if mrsi {
                        (task.remaining_rounds_in_volley as f32 - 1.0) * 8.0
                    } else {
                        0.0
                    };
                    aim = apply_cep_offset(aim + Vec2::new(mrsi_bias, 0.0), wh.cep_m, seed);
                    flights.launch_with_warhead(
                        origin,
                        aim,
                        SHELL_SPEED_M_PER_STEP,
                        wh,
                        BallisticKind::Shell,
                        None,
                    );
                    true
                }
            }
            FireDomain::Drone => {
                let (filter, one_way) = match &row.domain_params {
                    DomainParams::Drone {
                        filter, one_way, ..
                    } => (filter.clone(), *one_way),
                    _ => ("ANY".into(), false),
                };
                let role = if one_way {
                    DroneRole::FpvStrike
                } else if filter.eq_ignore_ascii_case("ARMOR") {
                    DroneRole::MedAttack
                } else {
                    DroneRole::ReconLoiter
                };
                let mission = if one_way {
                    DroneMissionKind::Strike
                } else {
                    DroneMissionKind::Hunt
                };
                let half = (row.area_radius.max(50.0) / TILE_METRES_GAMEPLAY).ceil() as i32;
                let cx = (row.position[0] / TILE_METRES_GAMEPLAY).round() as i32;
                let cy = (row.position[1] / TILE_METRES_GAMEPLAY).round() as i32;
                let id = hash_launch(&task.package_id, &task.target_id, 0);
                let _ = mission_intents.enqueue(MissionIntent::UpsertDroneAo(DroneAo {
                    id,
                    faction_slot: faction,
                    min: IVec2::new(cx - half, cy - half),
                    max: IVec2::new(cx + half, cy + half),
                    mission,
                    role,
                    priority: 0.85,
                    weight: 1.0,
                    paused: false,
                }));
                // One AO upsert completes the row (MissionBook pulse owns sorties).
                task.remaining_rounds_in_volley = 1;
                true
            }
            FireDomain::Air => {
                let (role, tot) = match &row.domain_params {
                    DomainParams::Air {
                        role,
                        tot_clock_sec,
                        ..
                    } => (role.clone(), *tot_clock_sec),
                    _ => ("STRIKE".into(), 0.0),
                };
                let half = (row.area_radius.max(200.0) / TILE_METRES_GAMEPLAY).ceil() as i32;
                let cx = (row.position[0] / TILE_METRES_GAMEPLAY).round() as i32;
                let cy = (row.position[1] / TILE_METRES_GAMEPLAY).round() as i32;
                let id = hash_launch(&task.package_id, &task.target_id, 7);
                // Priority encodes TOT stagger (higher = earlier SEAD-like).
                let priority = if role.eq_ignore_ascii_case("SEAD") {
                    1.0
                } else {
                    0.7 - (tot * 0.001).clamp(0.0, 0.3)
                };
                let _ = mission_intents.enqueue(MissionIntent::UpsertAirOpZone(AirOpZone {
                    id,
                    faction_slot: faction,
                    min: IVec2::new(cx - half, cy - half),
                    max: IVec2::new(cx + half, cy + half),
                    priority,
                    paused: false,
                }));
                task.remaining_rounds_in_volley = 1;
                true
            }
        };

        if fired {
            task.remaining_rounds_in_volley = task.remaining_rounds_in_volley.saturating_sub(1);
            if task.remaining_rounds_in_volley == 0 {
                row.salvos_fired = row.salvos_fired.saturating_add(1);
                if row.continuous
                    && !matches!(capable.domain, FireDomain::Drone | FireDomain::Air)
                {
                    task.remaining_rounds_in_volley = row.volley_size.max(1);
                    task.state = MissionTaskState::Reloading;
                    task.timer_sec = 2.0;
                } else if row.continuous && matches!(capable.domain, FireDomain::Drone) {
                    // Hub re-launches: keep Engaging with reload delay then re-upsert AO.
                    task.remaining_rounds_in_volley = 1;
                    task.state = MissionTaskState::Reloading;
                    task.timer_sec = 5.0;
                } else {
                    row.row_status = RowStatus::Done;
                    task.state = MissionTaskState::Holding;
                }
            }
        }
    }
}

fn hash_launch(package_id: &str, target_id: &str, remaining: u32) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    package_id.hash(&mut h);
    target_id.hash(&mut h);
    remaining.hash(&mut h);
    h.finish()
}
