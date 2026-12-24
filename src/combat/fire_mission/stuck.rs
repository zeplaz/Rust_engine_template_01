//! End what a strike can never do, with a notice saying why, and free the platforms it held.
//! Waits that can still succeed (weather, pause, restock, a march) are left alone.

use bevy::prelude::*;

use super::book::StrikePackageBook;
use super::capable::{
    ActiveMissionTask, ArtilleryMagazine, DeployState, FireCapable, MissionTaskState,
};
use super::types::{
    DomainParams, FireDomain, PackageStatus, PlatformMobility, RowStatus, TargetEntry,
};
use crate::combat::capability_toe::{CapabilityToeRegistry, MissileClass};
use crate::combat::formation::{Formation, FormationLoadQueue};
use crate::combat::missile_supply::MissilePackage;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::systems::sim_control::SimTick;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

type Launcher<'a> = (
    &'a FireCapable,
    Option<&'a Transform>,
    Option<&'a ArtilleryMagazine>,
    Option<&'a MissilePackage>,
    Has<Formation>,
    Option<&'a ActiveMissionTask>,
);

/// Why this platform can never serve the row; `None` while it still can.
fn blocker(
    (fc, xf, magazine, missiles, formation, _): (
        &FireCapable,
        Option<&Transform>,
        Option<&ArtilleryMagazine>,
        Option<&MissilePackage>,
        bool,
        Option<&ActiveMissionTask>,
    ),
    row: &TargetEntry,
    toe: Option<&CapabilityToeRegistry>,
) -> Option<String> {
    // Only formations march; anything else that is fixed stays where it is.
    if matches!(fc.mobility, PlatformMobility::Fixed)
        && !formation
        && xf.is_some_and(|x| {
            !fc.in_range(Vec2::new(x.translation.x, x.translation.z), row.pos_vec2())
        })
    {
        return Some("out of range".into());
    }
    match (fc.domain, &row.domain_params) {
        // Nothing refills tube magazines.
        (FireDomain::Artillery, params) => {
            let shell = match params {
                DomainParams::Artillery { shell, .. } => shell.as_str(),
                _ => "HE",
            };
            magazine
                .is_some_and(|m| m.count(shell) == 0)
                .then(|| format!("no {shell} shells left"))
        }
        (FireDomain::Missile, params) => {
            let class = match params {
                DomainParams::Missile { munition, .. } => MissileClass::parse(munition),
                _ => None,
            }
            .unwrap_or(MissileClass::GenericCruise);
            if class.is_interceptor() {
                return Some("interceptors cannot strike ground".into());
            }
            // The front refills formations up to their table count.
            let restocks = formation && toe.is_none_or(|t| t.missile(class).toe_count > 0);
            (!restocks && missiles.is_some_and(|m| m.count(class) == 0))
                .then(|| "no missiles left and no resupply".into())
        }
        _ => None,
    }
}

fn notice(log: Option<&mut PlayerEventLog>, tick: u64, at: Option<Vec2>, label: String) {
    let Some(log) = log else {
        return;
    };
    let target_ref = at.map_or_else(String::new, |p| {
        let tile = (p / TILE_METRES_GAMEPLAY).floor().as_ivec2();
        format!("tile({},{})", tile.x, tile.y)
    });
    push_player_event_row(
        log,
        PlayerEventRow {
            tick,
            category: PlayerEventCategory::Combat,
            severity: PlayerEventSeverity::Warn,
            target_ref,
            label,
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        },
    );
}

/// Drop lost launchers and targets no launcher can ever serve; end a strike left with neither.
pub fn end_impossible_strikes_system(
    mut book: ResMut<StrikePackageBook>,
    alive: Query<()>,
    platforms: Query<Launcher>,
    toe: Option<Res<CapabilityToeRegistry>>,
    mut log: Option<ResMut<PlayerEventLog>>,
    tick: Option<Res<SimTick>>,
    loading: Option<Res<FormationLoadQueue>>,
) {
    // Saved launchers are not back yet.
    if loading.is_some_and(|l| l.0.is_some()) {
        return;
    }
    let tick = tick.map_or(0, |t| t.0);
    for i in 0..book.packages.len() {
        let p = &book.packages[i];
        if matches!(
            p.status,
            PackageStatus::Draft | PackageStatus::Completed | PackageStatus::Aborted
        ) || p.assigned_assets.is_empty()
        {
            continue;
        }
        let live: Vec<u64> = p
            .assigned_assets
            .iter()
            .copied()
            .filter(|k| Entity::try_from_bits(*k).is_some_and(|e| alive.contains(e)))
            .collect();
        let lost = live.len() < p.assigned_assets.len();
        let units: Vec<_> = live
            .iter()
            .filter_map(|k| platforms.get(Entity::from_bits(*k)).ok())
            .collect();
        // A live asset that is not a platform yet may still serve.
        let all_known = units.len() == live.len();
        let dead_rows: Vec<(String, String)> = p
            .targets
            .iter()
            .filter(|t| all_known && !live.is_empty() && !matches!(t.row_status, RowStatus::Done))
            .filter_map(|t| {
                let mut why = None;
                for unit in &units {
                    why = Some(blocker(*unit, t, toe.as_deref())?);
                }
                Some((t.target_id.clone(), why?))
            })
            .collect();
        if !lost && dead_rows.is_empty() {
            continue;
        }

        let p = &mut book.packages[i];
        let first = p.targets.first().map(TargetEntry::pos_vec2);
        p.assigned_assets = live;
        if p.assigned_assets.is_empty() {
            p.abort();
            let label = format!("Strike {} ended: launchers lost", p.name);
            notice(log.as_deref_mut(), tick, first, label);
            continue;
        }
        if lost {
            // A row only a lost launcher was working on waits for the others.
            for t in &mut p.targets {
                let worked_on = units.iter().any(|(fc, .., task)| {
                    task.is_some_and(|a| a.package_id == p.package_id && a.target_id == t.target_id)
                        || fc
                            .local_mission_queue
                            .iter()
                            .any(|r| r.package_id == p.package_id && r.target_id == t.target_id)
                });
                if matches!(t.row_status, RowStatus::Engaging) && !worked_on {
                    t.row_status = RowStatus::Waiting;
                }
            }
        }
        for (target_id, why) in &dead_rows {
            let at = p.targets.iter().find(|t| &t.target_id == target_id).map(TargetEntry::pos_vec2);
            p.targets.retain(|t| &t.target_id != target_id);
            let label = if p.targets.is_empty() {
                format!("Strike {} ended: {why}", p.name)
            } else {
                format!("Strike {}: target {target_id} dropped, {why}", p.name)
            };
            notice(log.as_deref_mut(), tick, at, label);
        }
        if p.targets.is_empty() && !dead_rows.is_empty() {
            p.abort();
        }
    }
}

/// A task whose strike or target is gone would hold its platform for ever.
pub fn release_ended_fire_tasks_system(
    mut commands: Commands,
    book: Res<StrikePackageBook>,
    mut tasks: Query<(Entity, &ActiveMissionTask, &mut FireCapable)>,
) {
    for (entity, task, mut fc) in &mut tasks {
        // Holding ends by itself (pack up and scoot).
        if matches!(task.state, MissionTaskState::Holding) {
            continue;
        }
        let live = book.get(&task.package_id).is_some_and(|p| {
            !matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted)
                && p.targets.iter().any(|t| t.target_id == task.target_id)
        });
        if live {
            continue;
        }
        commands.entity(entity).remove::<ActiveMissionTask>();
        if matches!(fc.deploy_state, DeployState::Busy | DeployState::Reloading) {
            fc.deploy_state = DeployState::Deployed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::balance::UnitKind;
    use crate::combat::fire_mission::types::StrikePackage;

    fn war() -> App {
        let mut app = App::new();
        app.init_resource::<StrikePackageBook>()
            .init_resource::<PlayerEventLog>()
            .add_systems(
                Update,
                (end_impossible_strikes_system, release_ended_fire_tasks_system).chain(),
            );
        app
    }

    fn order(app: &mut App, asset: Entity, domain: FireDomain) {
        let mut p = StrikePackage::new_draft("SP-1", "Alpha", domain);
        p.status = PackageStatus::Active;
        p.assigned_assets = vec![asset.to_bits()];
        p.targets
            .push(TargetEntry::new_coordinate("T-01", 1, Vec2::new(8_000.0, 0.0), domain));
        app.world_mut().resource_mut::<StrikePackageBook>().insert(p);
    }

    fn status(app: &App) -> PackageStatus {
        app.world().resource::<StrikePackageBook>().packages[0].status
    }

    fn said(app: &App, words: &str) -> bool {
        app.world().resource::<PlayerEventLog>().rows.iter().any(|r| r.label.contains(words))
    }

    #[test]
    fn a_strike_whose_launcher_is_destroyed_ends() {
        let mut app = war();
        let gun = app.world_mut().spawn(FireCapable::artillery_fixed("BTY-1")).id();
        order(&mut app, gun, FireDomain::Artillery);
        app.world_mut().despawn(gun);
        app.update();
        assert_eq!(status(&app), PackageStatus::Aborted);
        assert!(said(&app, "launchers lost"));
    }

    #[test]
    fn an_empty_battery_ends_the_strike_and_is_freed() {
        let mut app = war();
        let gun = app
            .world_mut()
            .spawn((
                FireCapable { deploy_state: DeployState::Busy, ..FireCapable::artillery_fixed("BTY-1") },
                ArtilleryMagazine { he: 0, smoke: 3, dpicm: 0 },
                ActiveMissionTask {
                    package_id: "SP-1".into(),
                    target_id: "T-01".into(),
                    remaining_rounds_in_volley: 1,
                    locked_target_pos: Vec2::ZERO,
                    state: MissionTaskState::Firing,
                    timer_sec: 0.0,
                },
            ))
            .id();
        order(&mut app, gun, FireDomain::Artillery);
        app.update();
        assert_eq!(status(&app), PackageStatus::Aborted);
        assert!(said(&app, "no HE shells left"));
        assert!(app.world().get::<ActiveMissionTask>(gun).is_none());
        let fc = app.world().get::<FireCapable>(gun).expect("platform");
        assert_eq!(fc.deploy_state, DeployState::Deployed);
    }

    #[test]
    fn an_empty_launcher_waits_only_when_it_can_restock() {
        for (formation, expected) in [(true, PackageStatus::Active), (false, PackageStatus::Aborted)] {
            let mut app = war();
            let mut tel = app
                .world_mut()
                .spawn((FireCapable::missile_tel("TEL-1"), MissilePackage::default()));
            if formation {
                tel.insert(Formation::new(0, UnitKind::AirDefense, IVec2::ZERO));
            }
            let tel = tel.id();
            order(&mut app, tel, FireDomain::Missile);
            app.update();
            assert_eq!(status(&app), expected, "formation: {formation}");
        }
    }
}
