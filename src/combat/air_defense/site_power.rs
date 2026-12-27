//! Air defence sites on the power grid. A radar or launcher runs while its building is
//! grid-powered (`UtilityConnection::connected`, written by the utility domain from the power
//! attach book). When the grid drops it runs on its backup generator for [`AD_BACKUP_S`] of sim
//! time, then goes dark until power is back (the generator refuels while the grid is up).
//!
//! Same rule as plant inputs (`economy::facility_inputs`): where the scene models no power grid,
//! or the site has no power connection, it is not a power consumer and stays up.
//!
//! Sole writer of `RadarSite::powered` / `InterceptorSite::powered` and of [`SiteBackupPower`]:
//! [`sync_air_defense_site_power_system`]. Coverage, tracks, engagement and the air picture read
//! the flags.

use bevy::prelude::*;

use super::sites::{InterceptorSite, RadarSite};
use crate::infrastructure::utility::UtilityGraph;
use crate::infrastructure::{UtilityConnection, UtilityNetworkKind};
use crate::systems::sim_control::SimStepClock;

/// Backup generator endurance (sim seconds): long enough that a grid strike does not silence
/// air defence at once, short enough that cutting power before a salvo pays off.
pub const AD_BACKUP_S: f32 = 600.0;

/// Seconds of generator fuel a site has left.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SiteBackupPower {
    pub left_s: f32,
}

impl Default for SiteBackupPower {
    fn default() -> Self {
        Self { left_s: AD_BACKUP_S }
    }
}

/// One step of a site's power: `(powered, backup seconds left)`.
#[must_use]
pub fn site_power_step(grid_modelled: bool, grid: Option<bool>, backup_left_s: f32, dt_s: f32) -> (bool, f32) {
    match (grid_modelled, grid) {
        // Not a power consumer here, or on the grid: up, generator topped up.
        (false, _) | (true, None) | (true, Some(true)) => (true, AD_BACKUP_S),
        (true, Some(false)) => {
            let left = (backup_left_s - dt_s.max(0.0)).max(0.0);
            (left > 0.0, left)
        }
    }
}

/// Grid state of a site's power connection: `None` when it has none.
fn grid_state(conn: Option<&UtilityConnection>) -> Option<bool> {
    conn.filter(|c| c.kind == UtilityNetworkKind::Power).map(|c| c.connected)
}

#[allow(clippy::type_complexity)]
pub fn sync_air_defense_site_power_system(
    mut commands: Commands,
    clock: Res<SimStepClock>,
    utility: Option<Res<UtilityGraph>>,
    mut sites: Query<
        (
            Entity,
            Option<&mut RadarSite>,
            Option<&mut InterceptorSite>,
            Option<&UtilityConnection>,
            Option<&mut SiteBackupPower>,
        ),
        (Or<(With<RadarSite>, With<InterceptorSite>)>, Without<crate::combat::Formation>),
    >,
) {
    let modelled = utility.as_deref().is_some_and(|u| !u.nodes.is_empty());
    let dt_s = clock.due as f32 * clock.step_micros as f32 * 1e-6;
    for (entity, radar, ix, conn, backup) in &mut sites {
        let left = backup.as_deref().map_or(AD_BACKUP_S, |b| b.left_s);
        let (powered, left) = site_power_step(modelled, grid_state(conn), left, dt_s);
        match backup {
            Some(mut b) => {
                if b.left_s != left {
                    b.left_s = left;
                }
            }
            None => {
                commands.entity(entity).insert(SiteBackupPower { left_s: left });
            }
        }
        if let Some(mut r) = radar {
            if r.powered != powered {
                r.powered = powered;
            }
        }
        if let Some(mut s) = ix {
            if s.powered != powered {
                s.powered = powered;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_without_a_grid_or_a_connection_stay_up() {
        assert_eq!(site_power_step(false, Some(false), 0.0, 10.0), (true, AD_BACKUP_S), "no grid in the scene");
        assert_eq!(site_power_step(true, None, 0.0, 10.0), (true, AD_BACKUP_S), "not a power consumer");
        assert_eq!(site_power_step(true, Some(true), 5.0, 10.0), (true, AD_BACKUP_S), "grid up refuels");
    }

    #[test]
    fn a_cut_site_runs_on_its_generator_then_goes_dark() {
        let (mut powered, mut left) = (true, AD_BACKUP_S);
        let mut t = 0.0;
        while powered {
            (powered, left) = site_power_step(true, Some(false), left, 10.0);
            t += 10.0;
        }
        assert!((t - AD_BACKUP_S).abs() < 10.0 + 1e-3, "dark after the backup endurance, got {t} s");
        assert_eq!(left, 0.0);
        assert_eq!(site_power_step(true, Some(true), left, 10.0), (true, AD_BACKUP_S), "back on the grid");
    }

    #[test]
    fn the_system_darkens_a_cut_radar_and_launcher() {
        use crate::combat::ballistics::InterceptorKind;
        use crate::infrastructure::utility::graph::UtilityGraphNode;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut graph = UtilityGraph::default();
        graph.nodes.push(UtilityGraphNode { id: 1, key: "pwr_0_0".into(), position: Vec2::ZERO });
        world.insert_resource(graph);
        world.insert_resource(SimStepClock { step_micros: 1_000_000, due: 700, ..Default::default() });
        let conn = |connected| UtilityConnection { network_id: 1, kind: UtilityNetworkKind::Power, demand: 1.0, connected };
        let cut = world
            .spawn((RadarSite::fire_control(0, InterceptorKind::SamMedium), InterceptorSite::new(InterceptorKind::SamMedium, 0), conn(false)))
            .id();
        let live = world.spawn((RadarSite::early_warning(0), conn(true))).id();
        // First pass inserts the generator (full) and drains 700 s of it: past the endurance.
        world.run_system_once(sync_air_defense_site_power_system).unwrap();
        assert!(!world.get::<RadarSite>(cut).unwrap().powered);
        assert!(!world.get::<InterceptorSite>(cut).unwrap().powered);
        assert!(world.get::<RadarSite>(live).unwrap().powered);
    }
}
