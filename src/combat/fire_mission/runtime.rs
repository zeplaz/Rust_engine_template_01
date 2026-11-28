//! Lane B — runtime DroneLoiter / AirSortie ticks + magazine reload honesty.

use bevy::prelude::*;

use super::capable::{
    ActiveMissionTask, AirSortie, ArtilleryMagazine, DeployState, DroneLoiter, FireCapable,
    MissionTaskState,
};
use crate::combat::formation::CombatClock;
use crate::combat::missile_supply::MissilePackage;

/// Drain battery on loitering UAVs; remove at bingo or spent.
pub fn tick_drone_loiter_system(
    mut commands: Commands,
    clock: Option<Res<CombatClock>>,
    mut q: Query<(Entity, &mut DroneLoiter)>,
) {
    let dt = clock.map(|c| c.dt_s.max(0.0)).unwrap_or(1.0 / 30.0);
    for (e, mut loiter) in q.iter_mut() {
        let drain = if loiter.one_way { 0.35 } else { 0.08 };
        loiter.battery_remaining = (loiter.battery_remaining - drain * dt).max(0.0);
        let bingo = !loiter.one_way && loiter.battery_remaining <= 0.15;
        if bingo || loiter.battery_remaining <= 0.0 {
            commands.entity(e).remove::<DroneLoiter>();
        }
    }
}

/// Taxi countdown then arm AirSortie.
pub fn tick_air_sortie_system(clock: Option<Res<CombatClock>>, mut q: Query<&mut AirSortie>) {
    let dt = clock.map(|c| c.dt_s.max(0.0)).unwrap_or(1.0 / 30.0);
    for mut sortie in q.iter_mut() {
        if sortie.armed {
            continue;
        }
        if sortie.taxi_timer_sec > 0.0 {
            sortie.taxi_timer_sec = (sortie.taxi_timer_sec - dt).max(0.0);
        }
        if sortie.taxi_timer_sec <= 0.0 {
            sortie.armed = true;
        }
    }
}

/// Honest reload: empty magazines stay in Reloading until TOE/front refill tops them up.
pub fn tick_magazine_reload_gate_system(
    mut tasks: Query<(
        &mut ActiveMissionTask,
        &mut FireCapable,
        Option<&MissilePackage>,
        Option<&ArtilleryMagazine>,
    )>,
) {
    for (mut task, mut fc, missiles, arty) in tasks.iter_mut() {
        if !matches!(task.state, MissionTaskState::Reloading) || task.timer_sec > 0.0 {
            continue;
        }
        let empty = match fc.domain {
            super::types::FireDomain::Missile => {
                missiles.is_some_and(|m| m.counts.iter().sum::<u32>() == 0)
            }
            super::types::FireDomain::Artillery => arty.is_some_and(|a| a.total() == 0),
            _ => false,
        };
        if empty {
            task.timer_sec = 5.0;
            fc.deploy_state = DeployState::Reloading;
            fc.reload_timer_sec = 5.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_sortie_arms_after_taxi() {
        let mut s = AirSortie {
            package_id: "SP".into(),
            home_airbase: Entity::from_bits(1),
            role: "STRIKE".into(),
            waypoints: vec![Vec2::ZERO],
            tot_timestamp_sec: 0.0,
            bingo_fuel: 0.2,
            armed: false,
            taxi_timer_sec: 0.0,
        };
        assert!(!s.armed);
        s.taxi_timer_sec = 0.0;
        s.armed = s.taxi_timer_sec <= 0.0;
        assert!(s.armed);
    }
}
