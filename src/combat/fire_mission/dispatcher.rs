//! Fire-control dispatcher: queues rows onto FireCapable, mobility, preemption, completion.

use bevy::prelude::*;

use super::book::StrikePackageBook;
use super::capable::{
    ActiveMissionTask, DeployState, FireCapable, LocalMissionRef, MissionTaskState,
};
use super::types::{DistributionMode, PackageStatus, PlatformMobility, RowStatus};
use super::weather::package_may_launch;
use crate::combat::formation::CombatClock;
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::water::WaterTileProbe;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Push ACTIVE package rows onto assigned asset local queues (Focus / Distribute / priority).
pub fn dispatch_strike_packages_system(
    mut book: ResMut<StrikePackageBook>,
    mut platforms: Query<(Entity, &Transform, &mut FireCapable, Option<&ActiveMissionTask>)>,
    offroad: Option<Res<OffroadSpeedField>>,
    water: WaterTileProbe,
) {
    let standable = |p: Vec2| can_stand(p, offroad.as_deref(), &water);
    // Collect platform snapshots for range checks.
    let mut platform_meta: Vec<(Entity, Vec2, FireDomainMobility)> = platforms
        .iter()
        .map(|(e, xf, fc, _)| {
            (
                e,
                Vec2::new(xf.translation.x, xf.translation.z),
                FireDomainMobility {
                    mobility: fc.mobility,
                    min_range_m: fc.min_range_m,
                    max_range_m: fc.max_range_m,
                },
            )
        })
        .collect();
    platform_meta.sort_by_key(|(e, _, _)| e.to_bits());

    // Sort packages by queue_priority descending (preemption: higher runs first).
    let mut order: Vec<usize> = (0..book.packages.len()).collect();
    order.sort_by(|&a, &b| {
        book.packages[b]
            .queue_priority
            .cmp(&book.packages[a].queue_priority)
            .then_with(|| book.packages[a].package_id.cmp(&book.packages[b].package_id))
    });

    for pi in order {
        let pkg = &mut book.packages[pi];
        if !matches!(
            pkg.status,
            PackageStatus::Active | PackageStatus::Pending | PackageStatus::Queued
        ) || pkg.dry_wait.is_some()
        {
            continue;
        }

        // Pending → need ≥1 assigned asset Deployed (or Fixed).
        if matches!(pkg.status, PackageStatus::Pending) {
            let any_ready = pkg.assigned_assets.iter().any(|key| {
                platforms.iter().any(|(e, _, fc, _)| {
                    e.to_bits() == *key
                        && (matches!(fc.deploy_state, DeployState::Deployed)
                            || matches!(fc.mobility, PlatformMobility::Fixed))
                })
            });
            if any_ready && !pkg.assigned_assets.is_empty() {
                pkg.status = PackageStatus::Active;
            } else {
                // Kick mobile assets toward range of first waiting target.
                if let Some(t) = pkg.targets.iter().find(|t| {
                    matches!(t.row_status, RowStatus::Waiting | RowStatus::OutOfRange)
                }) {
                    let target = t.pos_vec2();
                    for key in &pkg.assigned_assets {
                        for (e, xf, mut fc, task) in platforms.iter_mut() {
                            if e.to_bits() != *key || task.is_some() {
                                continue;
                            }
                            if matches!(
                                fc.mobility,
                                PlatformMobility::MobileEmplaced
                                    | PlatformMobility::MobileShootAndScoot
                            ) && matches!(
                                fc.deploy_state,
                                DeployState::Undeployed | DeployState::Deployed
                            ) {
                                let origin = Vec2::new(xf.translation.x, xf.translation.z);
                                if !fc.in_range(origin, target) {
                                    // No dry firing spot: stay.
                                    if let Some(goal) = firing_goal(&fc, origin, target, standable) {
                                        fc.move_goal_xz = Some(goal);
                                        fc.deploy_state = DeployState::MovingToRange;
                                        fc.deploy_timer_sec = (origin.distance(goal) / 12.0)
                                            .clamp(5.0, 120.0);
                                    }
                                } else if !matches!(fc.deploy_state, DeployState::Deployed) {
                                    fc.deploy_state = DeployState::Deploying;
                                    fc.deploy_timer_sec = fc.setup_duration_sec;
                                }
                            }
                        }
                    }
                }
                continue;
            }
        }

        if !matches!(pkg.status, PackageStatus::Active) {
            continue;
        }
        // Weather hold blocks new assignments unless player override.
        if !package_may_launch(pkg) {
            continue;
        }

        // Mark OOR for fixed platforms; skip without blocking package.
        for t in pkg.targets.iter_mut() {
            if !matches!(t.row_status, RowStatus::Waiting | RowStatus::OutOfRange) {
                continue;
            }
            let target = t.pos_vec2();
            let mut any_in = false;
            let mut any_fixed_oor = false;
            let mut any_mobile = false;
            for key in &pkg.assigned_assets {
                if let Some((_, origin, meta)) = platform_meta
                    .iter()
                    .find(|(e, _, _)| e.to_bits() == *key)
                {
                    any_mobile |= !matches!(meta.mobility, PlatformMobility::Fixed);
                    let d = origin.distance(target);
                    let in_r = d >= meta.min_range_m && d <= meta.max_range_m;
                    if in_r {
                        any_in = true;
                    } else if matches!(meta.mobility, PlatformMobility::Fixed) {
                        any_fixed_oor = true;
                    }
                }
            }
            if !any_in && any_fixed_oor && !any_mobile {
                t.row_status = RowStatus::OutOfRange;
            } else if any_in && matches!(t.row_status, RowStatus::OutOfRange) {
                t.row_status = RowStatus::Waiting;
            }
        }

        let waiting: Vec<usize> = pkg
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t.row_status, RowStatus::Waiting))
            .map(|(i, _)| i)
            .collect();
        if waiting.is_empty() {
            let all_terminal = pkg.targets.iter().all(|t| {
                matches!(
                    t.row_status,
                    RowStatus::Done | RowStatus::OutOfRange
                )
            });
            if all_terminal && !pkg.targets.is_empty() {
                let any_done = pkg.targets.iter().any(|t| matches!(t.row_status, RowStatus::Done));
                pkg.status = if any_done {
                    PackageStatus::Completed
                } else {
                    PackageStatus::Queued // all OOR — hold
                };
            }
            continue;
        }

        match pkg.distribution_mode {
            DistributionMode::Focus => {
                if let Some(&ti) = waiting.first() {
                    let target_id = pkg.targets[ti].target_id.clone();
                    let pos = pkg.targets[ti].pos_vec2();
                    let volley = pkg.targets[ti].volley_size.max(1);
                    let priority = pkg.queue_priority;
                    let package_id = pkg.package_id.clone();
                    for key in pkg.assigned_assets.clone() {
                        try_assign_task(
                            &mut platforms,
                            key,
                            &package_id,
                            &target_id,
                            pos,
                            volley,
                            priority,
                            &mut pkg.targets[ti].row_status,
                            &standable,
                        );
                    }
                }
            }
            DistributionMode::Distribute => {
                let assets = pkg.assigned_assets.clone();
                let package_id = pkg.package_id.clone();
                let priority = pkg.queue_priority;
                for (slot, &ti) in waiting.iter().enumerate() {
                    let Some(&key) = assets.get(slot % assets.len().max(1)) else {
                        break;
                    };
                    let target_id = pkg.targets[ti].target_id.clone();
                    let pos = pkg.targets[ti].pos_vec2();
                    let volley = pkg.targets[ti].volley_size.max(1);
                    try_assign_task(
                        &mut platforms,
                        key,
                        &package_id,
                        &target_id,
                        pos,
                        volley,
                        priority,
                        &mut pkg.targets[ti].row_status,
                        &standable,
                    );
                }
            }
        }
    }
}

/// Dry ground a platform can drive onto (the off-road field is zero on walls and off the map).
pub(super) fn can_stand(
    p: Vec2,
    offroad: Option<&OffroadSpeedField>,
    water: &WaterTileProbe,
) -> bool {
    let tile = (p / TILE_METRES_GAMEPLAY).floor().as_ivec2();
    offroad.is_none_or(|f| f.mul_at(tile) > 0.0) && !water.is_water(tile.x, tile.y)
}

/// Bearings round the target tried for a firing spot, straight approach first (degrees).
const GOAL_BEARINGS_DEG: [f32; 12] =
    [0.0, 30.0, -30.0, 60.0, -60.0, 90.0, -90.0, 120.0, -120.0, 150.0, -150.0, 180.0];

/// Where a mobile platform goes to reach a target: inside max range, and backed off a target
/// that is closer than its minimum range. `None` when no spot at that distance can be stood on.
pub(super) fn firing_goal(
    fc: &FireCapable,
    origin: Vec2,
    target: Vec2,
    standable: impl Fn(Vec2) -> bool,
) -> Option<Vec2> {
    let standoff = origin
        .distance(target)
        .min(fc.max_range_m * 0.85)
        .max(fc.min_range_m * 1.1);
    let back = -(target - origin).try_normalize().unwrap_or(Vec2::X) * standoff;
    GOAL_BEARINGS_DEG
        .iter()
        .map(|deg| target + Vec2::from_angle(deg.to_radians()).rotate(back))
        .find(|goal| standable(*goal))
}

struct FireDomainMobility {
    mobility: PlatformMobility,
    min_range_m: f32,
    max_range_m: f32,
}

fn try_assign_task(
    platforms: &mut Query<(Entity, &Transform, &mut FireCapable, Option<&ActiveMissionTask>)>,
    asset_key: u64,
    package_id: &str,
    target_id: &str,
    pos: Vec2,
    _volley: u32,
    priority: i32,
    row_status: &mut RowStatus,
    standable: &dyn Fn(Vec2) -> bool,
) {
    for (e, xf, mut fc, task) in platforms.iter_mut() {
        if e.to_bits() != asset_key {
            continue;
        }
        // Preemption: if busy on lower-priority continuous work, finish chamber then queue.
        if let Some(active) = task {
            if active.package_id != package_id {
                // Leave active; enqueue for after volley.
                if !fc
                    .local_mission_queue
                    .iter()
                    .any(|r| r.package_id == package_id && r.target_id == target_id)
                {
                    fc.enqueue(LocalMissionRef {
                        package_id: package_id.to_string(),
                        target_id: target_id.to_string(),
                        queue_priority: priority,
                    });
                }
                return;
            }
            return;
        }
        let origin = Vec2::new(xf.translation.x, xf.translation.z);
        if !fc.in_range(origin, pos) {
            if matches!(fc.mobility, PlatformMobility::Fixed) {
                *row_status = RowStatus::OutOfRange;
                return;
            }
            // Same goal as the Pending kick: crawl into range, then deploy.
            // Do not reset an in-progress move/setup every dispatch tick (that froze Waiting).
            if !matches!(
                fc.deploy_state,
                DeployState::MovingToRange | DeployState::Deploying | DeployState::Displacing
            ) {
                // No dry firing spot: stay, and leave the row waiting.
                let Some(goal) = firing_goal(&fc, origin, pos, standable) else {
                    return;
                };
                fc.move_goal_xz = Some(goal);
                fc.deploy_state = DeployState::MovingToRange;
                fc.deploy_timer_sec = (origin.distance(goal) / 12.0).clamp(5.0, 120.0);
            }
            fc.enqueue(LocalMissionRef {
                package_id: package_id.to_string(),
                target_id: target_id.to_string(),
                queue_priority: priority,
            });
            return;
        }
        if !matches!(fc.deploy_state, DeployState::Deployed)
            && !matches!(fc.mobility, PlatformMobility::Fixed)
        {
            // Keep an in-progress setup timer; resetting it every tick never reached Deployed.
            if !matches!(fc.deploy_state, DeployState::Deploying) {
                fc.deploy_state = DeployState::Deploying;
                fc.deploy_timer_sec = fc.setup_duration_sec;
            }
            fc.enqueue(LocalMissionRef {
                package_id: package_id.to_string(),
                target_id: target_id.to_string(),
                queue_priority: priority,
            });
            return;
        }
        *row_status = RowStatus::Engaging;
        // Commands deferred: spawn ActiveMissionTask via companion system.
        fc.enqueue(LocalMissionRef {
            package_id: package_id.to_string(),
            target_id: target_id.to_string(),
            queue_priority: priority,
        });
        fc.deploy_state = DeployState::Busy;
    }
}

/// Attach ActiveMissionTask from local queue head when idle + deployed.
pub fn activate_queued_missions_system(
    mut commands: Commands,
    book: Res<StrikePackageBook>,
    mut platforms: Query<(Entity, &mut FireCapable), Without<ActiveMissionTask>>,
) {
    for (entity, mut fc) in platforms.iter_mut() {
        if fc.local_mission_queue.is_empty() {
            continue;
        }
        if !matches!(fc.deploy_state, DeployState::Deployed | DeployState::Busy)
            && !matches!(fc.mobility, PlatformMobility::Fixed)
        {
            continue;
        }
        let head = fc.local_mission_queue.remove(0);
        let Some(pkg) = book.get(&head.package_id) else {
            continue;
        };
        if !package_may_launch(pkg) {
            // Weather hold or paused — keep head for later.
            if matches!(pkg.status, PackageStatus::Paused | PackageStatus::Queued)
                || (pkg.weather_hold && !pkg.weather_override)
            {
                fc.local_mission_queue.insert(0, head);
            }
            continue;
        }
        let Some(row) = pkg.targets.iter().find(|t| t.target_id == head.target_id) else {
            continue;
        };
        if matches!(row.row_status, RowStatus::Done | RowStatus::OutOfRange) {
            continue;
        }
        commands.entity(entity).insert(ActiveMissionTask {
            package_id: head.package_id,
            target_id: head.target_id,
            remaining_rounds_in_volley: row.volley_size.max(1),
            locked_target_pos: row.pos_vec2(),
            state: MissionTaskState::Aiming,
            timer_sec: 0.5,
        });
        fc.deploy_state = DeployState::Busy;
    }
}

/// Tick mobility timers + task aim/reload/scoot.
pub fn tick_fire_platform_timers_system(
    mut commands: Commands,
    clock: Option<Res<CombatClock>>,
    mut book: ResMut<StrikePackageBook>,
    mut platforms: Query<(Entity, &mut Transform, &mut FireCapable, Option<&mut ActiveMissionTask>)>,
    offroad: Option<Res<OffroadSpeedField>>,
    water: WaterTileProbe,
) {
    let dt = clock.map(|c| c.dt_s.max(0.0)).unwrap_or(1.0 / 30.0);

    for (entity, mut xf, mut fc, task) in platforms.iter_mut() {
        // Mobility: crawl toward move_goal while relocating.
        if matches!(fc.deploy_state, DeployState::MovingToRange | DeployState::Displacing) {
            if let Some(goal) = fc.move_goal_xz {
                let pos = Vec2::new(xf.translation.x, xf.translation.z);
                let step = (12.0 * dt).max(0.0);
                let delta = goal - pos;
                if delta.length() <= step {
                    xf.translation.x = goal.x;
                    xf.translation.z = goal.y;
                } else {
                    let n = delta.normalize_or_zero() * step;
                    xf.translation.x += n.x;
                    xf.translation.z += n.y;
                }
            }
        }

        // Mobility timers
        if fc.deploy_timer_sec > 0.0 {
            fc.deploy_timer_sec = (fc.deploy_timer_sec - dt).max(0.0);
            if fc.deploy_timer_sec <= 0.0 {
                match fc.deploy_state {
                    DeployState::MovingToRange => {
                        if let Some(goal) = fc.move_goal_xz.take() {
                            xf.translation.x = goal.x;
                            xf.translation.z = goal.y;
                        }
                        fc.deploy_state = DeployState::Deploying;
                        fc.deploy_timer_sec = fc.setup_duration_sec;
                    }
                    DeployState::Deploying => {
                        fc.deploy_state = DeployState::Deployed;
                    }
                    DeployState::Packing => {
                        fc.deploy_state = DeployState::Displacing;
                        fc.deploy_timer_sec = 8.0;
                        // First dry side, +X first (deterministic); else stay.
                        let d = fc.scoot_distance_m.clamp(150.0, 300.0);
                        let here = Vec2::new(xf.translation.x, xf.translation.z);
                        let spot = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                            .into_iter()
                            .map(|side| here + side * d)
                            .find(|p| can_stand(*p, offroad.as_deref(), &water));
                        if let Some(spot) = spot {
                            xf.translation.x = spot.x;
                            xf.translation.z = spot.y;
                        }
                    }
                    DeployState::Displacing => {
                        fc.deploy_state = DeployState::Deploying;
                        fc.deploy_timer_sec = fc.setup_duration_sec;
                    }
                    DeployState::Reloading => {
                        fc.deploy_state = DeployState::Deployed;
                    }
                    _ => {}
                }
            }
        }

        let Some(mut task) = task else {
            continue;
        };

        if task.timer_sec > 0.0 {
            task.timer_sec = (task.timer_sec - dt).max(0.0);
        }

        match task.state {
            MissionTaskState::Aiming if task.timer_sec <= 0.0 => {
                task.state = MissionTaskState::Firing;
            }
            MissionTaskState::Reloading if task.timer_sec <= 0.0 => {
                task.state = MissionTaskState::Firing;
            }
            MissionTaskState::Holding => {
                // Shoot-and-scoot after volley done.
                let scoot = book.get(&task.package_id).and_then(|p| {
                    p.targets
                        .iter()
                        .find(|t| t.target_id == task.target_id)
                        .and_then(|t| match &t.domain_params {
                            super::types::DomainParams::Artillery {
                                shoot_and_scoot, ..
                            } => Some(*shoot_and_scoot),
                            _ => None,
                        })
                });
                // Shoot-and-scoot platforms pack up; emplaced/fixed stay deployed.
                let do_scoot = matches!(fc.mobility, PlatformMobility::MobileShootAndScoot)
                    && scoot.unwrap_or(true);
                if do_scoot {
                    fc.deploy_state = DeployState::Packing;
                    fc.deploy_timer_sec = fc.packup_duration_sec;
                } else {
                    fc.deploy_state = DeployState::Deployed;
                }
                commands.entity(entity).remove::<ActiveMissionTask>();
            }
            _ => {}
        }
    }

    // Resume QUEUED packages when higher priority clears.
    let busy_priorities: Vec<i32> = book
        .packages
        .iter()
        .filter(|p| matches!(p.status, PackageStatus::Active))
        .map(|p| p.queue_priority)
        .collect();
    let max_busy = busy_priorities.iter().copied().max();
    for p in book.packages.iter_mut() {
        if matches!(p.status, PackageStatus::Queued)
            && max_busy.is_none_or(|m| p.queue_priority >= m) {
                p.status = PackageStatus::Active;
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_inside_minimum_range_is_backed_off_from() {
        let gun = FireCapable::artillery_spg("SPG-1");
        let target = Vec2::new(500.0, 0.0);
        let goal = firing_goal(&gun, Vec2::ZERO, target, |_| true).expect("spot");
        assert!(gun.in_range(goal, target), "goal {goal}");
        let goal = firing_goal(&gun, target, target, |_| true).expect("spot");
        assert!(gun.in_range(goal, target));
    }

    #[test]
    fn a_firing_spot_on_water_is_passed_over() {
        let gun = FireCapable::artillery_spg("SPG-1");
        let target = Vec2::new(500.0, 0.0);
        // Everything behind the straight approach is wet.
        let goal = firing_goal(&gun, Vec2::ZERO, target, |p| p.y > 100.0).expect("spot");
        assert!(goal.y > 100.0 && gun.in_range(goal, target), "goal {goal}");
        assert!(firing_goal(&gun, Vec2::ZERO, target, |_| false).is_none());
    }

    #[test]
    fn a_battery_at_the_map_edge_does_not_scoot_off_it() {
        let mut app = App::new();
        app.init_resource::<StrikePackageBook>()
            .insert_resource(OffroadSpeedField { width: 40, height: 40, mul: vec![1.0; 1600], ..default() })
            .add_systems(Update, tick_fire_platform_timers_system);
        let mut gun = FireCapable::artillery_spg("SPG-1");
        gun.deploy_state = DeployState::Packing;
        gun.deploy_timer_sec = 0.01;
        let east = 39.5 * TILE_METRES_GAMEPLAY;
        let gun = app.world_mut().spawn((gun, Transform::from_xyz(east, 0.0, 100.0))).id();
        app.update();
        let x = app.world().get::<Transform>(gun).expect("position").translation.x;
        assert!(x < east, "scooted to {x}");
    }
}
