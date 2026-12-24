//! End what a strike can never do, with a notice saying why, and free the platforms it held.
//! Waits that can still succeed (weather, pause, restock, a march) are left alone.
//! A wait for dry firing ground is retried, and ends after `DRY_WAIT_LIMIT_US`.
//! A row aimed at a building or unit also finishes once that thing is gone.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::book::StrikePackageBook;
use super::capable::{
    ActiveMissionTask, ArtilleryMagazine, DeployState, FireCapable, MissionTaskState,
};
use super::dispatcher::{can_stand, firing_goal};
use super::types::{
    AimedAt, DistributionMode, DomainParams, DryWait, FireDomain, PackageStatus, PlatformMobility,
    RowStatus, StrikePackage, TargetEntry, TargetMode,
};
use crate::combat::capability_toe::{CapabilityToeRegistry, MissileClass};
use crate::combat::formation::{Formation, FormationId, FormationLoadQueue};
use crate::combat::missile_supply::MissilePackage;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::strategic::{ConstructionSite, SiteConstructionBook, SiteFootprint, SiteId};
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::sim_control::{SimTick, SimTimeMicros};
use crate::systems::water::WaterTileProbe;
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

pub(super) fn notice(log: Option<&mut PlayerEventLog>, tick: u64, at: Option<Vec2>, label: String) {
    let Some(log) = log else {
        return;
    };
    let target_ref = at.map_or_else(String::new, |p| {
        let tile = tile_of(p);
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

fn tile_of(p: Vec2) -> IVec2 {
    (p / TILE_METRES_GAMEPLAY).floor().as_ivec2()
}

/// The building, else the unit, standing where a point row was planned. Areas are ground.
fn aim_of(
    row: &TargetEntry,
    sites: &Query<(Entity, &ConstructionSite, &SiteFootprint)>,
    formations: &Query<(&FormationId, &Formation)>,
) -> Option<AimedAt> {
    if row.target_mode != TargetMode::Coordinate {
        return None;
    }
    let tile = tile_of(row.pos_vec2());
    let snapped = row.target_instance.as_ref().map(|a| a.site_bits);
    sites
        .iter()
        .find(|(e, _, footprint)| {
            snapped.map_or_else(|| footprint.tiles.contains(&tile), |bits| e.to_bits() == bits)
        })
        .map(|(_, site, _)| AimedAt::Site(site.site_id))
        .or_else(|| {
            let here = formations.iter().filter(|(_, f)| f.tile == tile);
            here.map(|(id, _)| *id).min().map(AimedAt::Unit)
        })
}

/// Note what each new row was aimed at.
pub fn remember_strike_aim_system(
    mut book: ResMut<StrikePackageBook>,
    sites: Query<(Entity, &ConstructionSite, &SiteFootprint)>,
    formations: Query<(&FormationId, &Formation)>,
    loading: Option<Res<FormationLoadQueue>>,
) {
    let new = |t: &TargetEntry| t.aimed_at == Some(AimedAt::Pending);
    if loading.is_some_and(|l| l.0.is_some()) || !book.packages.iter().any(|p| p.targets.iter().any(new)) {
        return;
    }
    for row in book.packages.iter_mut().flat_map(|p| &mut p.targets).filter(|t| new(t)) {
        row.aimed_at = aim_of(row, &sites, &formations);
    }
}

/// Finish rows whose building or unit is gone. A unit that moved away leaves a row on bare ground.
pub fn finish_destroyed_targets_system(
    mut book: ResMut<StrikePackageBook>,
    sites: Query<&ConstructionSite>,
    site_book: Option<Res<SiteConstructionBook>>,
    formations: Query<(&FormationId, &Formation)>,
    mut log: Option<ResMut<PlayerEventLog>>,
    tick: Option<Res<SimTick>>,
    loading: Option<Res<FormationLoadQueue>>,
    mut missing: Local<BTreeSet<(String, String)>>,
) {
    if loading.is_some_and(|l| l.0.is_some()) {
        return;
    }
    // A load can take a frame to put things back: only two misses in a row count.
    let missed_before = std::mem::take(&mut *missing);
    let mut changes = Vec::new();
    for (pi, p) in book.packages.iter().enumerate() {
        if matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted) {
            continue;
        }
        for (ti, t) in p.targets.iter().enumerate() {
            if matches!(t.row_status, RowStatus::Done) {
                continue;
            }
            let there = match t.aimed_at {
                Some(AimedAt::Unit(id)) => match formations.iter().find(|(other, _)| **other == id) {
                    Some((_, f)) if f.tile != tile_of(t.pos_vec2()) => {
                        changes.push((pi, ti, None));
                        true
                    }
                    found => found.is_some(),
                },
                Some(AimedAt::Site(id)) => {
                    sites.iter().any(|s| s.site_id == id)
                        || site_book.as_ref().is_some_and(|b| b.by_site.contains_key(&SiteId(id)))
                }
                _ => true,
            };
            if there {
                continue;
            }
            let key = (p.package_id.clone(), t.target_id.clone());
            if missed_before.contains(&key) {
                changes.push((pi, ti, Some(AimedAt::Gone)));
            } else {
                missing.insert(key);
            }
        }
    }

    let tick = tick.map_or(0, |t| t.0);
    for (pi, ti, aim) in changes {
        let p = &mut book.packages[pi];
        let t = &mut p.targets[ti];
        t.aimed_at = aim;
        if aim.is_none() {
            continue;
        }
        t.row_status = RowStatus::Done;
        let (target_id, at) = (t.target_id.clone(), t.pos_vec2());
        let over = !matches!(p.status, PackageStatus::Draft)
            && p.targets.iter().all(|t| matches!(t.row_status, RowStatus::Done));
        let label = if over {
            p.status = PackageStatus::Completed;
            format!("Strike {} ended: target destroyed", p.name)
        } else {
            format!("Strike {}: target {target_id} destroyed", p.name)
        };
        notice(log.as_deref_mut(), tick, Some(at), label);
    }
}

/// How often a waiting strike looks for dry ground again (sim time).
const DRY_RETRY_US: u64 = 5_000_000;
/// How long it waits before giving up (sim time).
const DRY_WAIT_LIMIT_US: u64 = 300_000_000;

/// Rows the dispatcher is trying to serve, if none of them has a gun in range or a dry spot to
/// drive to. `None` while the strike can still go on.
fn dry_blocked_rows(
    p: &StrikePackage,
    platforms: &Query<(&FireCapable, &Transform)>,
    standable: impl Fn(Vec2) -> bool,
) -> Option<Vec<String>> {
    if p.targets.iter().any(|t| matches!(t.row_status, RowStatus::Engaging)) {
        return None;
    }
    // Focus and a strike not yet under way work on the first open row only.
    let first_only = matches!(p.status, PackageStatus::Pending)
        || p.distribution_mode == DistributionMode::Focus;
    let rows: Vec<&TargetEntry> = p
        .targets
        .iter()
        .filter(|t| matches!(t.row_status, RowStatus::Waiting | RowStatus::OutOfRange))
        .take(if first_only { 1 } else { usize::MAX })
        .collect();
    let mut any_mobile = false;
    for key in &p.assigned_assets {
        let Some((fc, xf)) = Entity::try_from_bits(*key).and_then(|e| platforms.get(e).ok()) else {
            continue;
        };
        // A gun on the move may still arrive.
        if matches!(
            fc.deploy_state,
            DeployState::MovingToRange | DeployState::Packing | DeployState::Displacing
        ) {
            return None;
        }
        let origin = Vec2::new(xf.translation.x, xf.translation.z);
        let mobile = !matches!(fc.mobility, PlatformMobility::Fixed);
        any_mobile |= mobile;
        let serves = |t: &&TargetEntry| {
            let target = t.pos_vec2();
            fc.in_range(origin, target)
                || (mobile && firing_goal(fc, origin, target, &standable).is_some())
        };
        if rows.iter().any(serves) {
            return None;
        }
    }
    (any_mobile && !rows.is_empty()).then(|| rows.iter().map(|t| t.target_id.clone()).collect())
}

/// Say once that a strike waits for dry firing ground, retry, and give up after the limit.
pub fn wait_for_dry_ground_system(
    mut book: ResMut<StrikePackageBook>,
    platforms: Query<(&FireCapable, &Transform)>,
    offroad: Option<Res<OffroadSpeedField>>,
    water: WaterTileProbe,
    mut log: Option<ResMut<PlayerEventLog>>,
    time: Option<Res<SimTimeMicros>>,
    tick: Option<Res<SimTick>>,
) {
    let now = time.map_or(0, |t| t.0);
    let tick = tick.map_or(0, |t| t.0);
    let standable = |at: Vec2| can_stand(at, offroad.as_deref(), &water);
    for i in 0..book.packages.len() {
        let p = &book.packages[i];
        let waiting = p.dry_wait;
        let trying = matches!(
            p.status,
            PackageStatus::Active | PackageStatus::Pending | PackageStatus::Queued
        ) && !(p.weather_hold && !p.weather_override);
        if trying && waiting.is_some_and(|w| now < w.retry_at_us) {
            continue;
        }
        let blocked = if trying { dry_blocked_rows(p, &platforms, standable) } else { None };
        let Some(rows) = blocked else {
            if waiting.is_some() {
                book.packages[i].dry_wait = None;
            }
            continue;
        };

        let p = &mut book.packages[i];
        let at = p.targets.iter().find(|t| rows.contains(&t.target_id)).map(TargetEntry::pos_vec2);
        let since_us = waiting.map_or(now, |w| w.since_us);
        if now.saturating_sub(since_us) < DRY_WAIT_LIMIT_US {
            if waiting.is_none() {
                let label = format!("Strike {} waits for a dry firing position", p.name);
                notice(log.as_deref_mut(), tick, at, label);
            }
            p.dry_wait = Some(DryWait { since_us, retry_at_us: now + DRY_RETRY_US });
            continue;
        }
        p.dry_wait = None;
        p.targets.retain(|t| !rows.contains(&t.target_id));
        let label = if p.targets.is_empty() {
            p.abort();
            format!("Strike {} ended: no dry firing position", p.name)
        } else {
            let ids = rows.join(", ");
            format!("Strike {}: target {ids} dropped, no dry firing position", p.name)
        };
        notice(log.as_deref_mut(), tick, at, label);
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
                && p.targets
                    .iter()
                    .any(|t| t.target_id == task.target_id && t.aimed_at != Some(AimedAt::Gone))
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
    use crate::strategic::{LayerType, SiteArchetype, SiteConstructionPhase};

    fn war() -> App {
        let mut app = App::new();
        app.init_resource::<StrikePackageBook>()
            .init_resource::<PlayerEventLog>()
            .add_systems(
                Update,
                (
                    remember_strike_aim_system,
                    end_impossible_strikes_system,
                    finish_destroyed_targets_system,
                    release_ended_fire_tasks_system,
                )
                    .chain(),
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

    fn aim(app: &App) -> Option<AimedAt> {
        app.world().resource::<StrikePackageBook>().packages[0].targets[0].aimed_at
    }

    /// The tile of the point `order` aims at.
    fn target_tile() -> IVec2 {
        tile_of(Vec2::new(8_000.0, 0.0))
    }

    fn enemy(app: &mut App) -> Entity {
        let formation = Formation::new(1, UnitKind::Armor, target_tile());
        app.world_mut().spawn((FormationId(7), formation)).id()
    }

    #[test]
    fn a_row_aimed_at_a_destroyed_unit_is_finished_and_its_gun_freed() {
        let mut app = war();
        let tank = enemy(&mut app);
        let gun = app
            .world_mut()
            .spawn((
                FireCapable { deploy_state: DeployState::Busy, ..FireCapable::artillery_fixed("BTY-1") },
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
        assert_eq!(aim(&app), Some(AimedAt::Unit(FormationId(7))));

        app.world_mut().despawn(tank);
        app.update();
        app.update();
        assert_eq!(status(&app), PackageStatus::Completed);
        assert!(said(&app, "target destroyed"));
        assert!(app.world().get::<ActiveMissionTask>(gun).is_none());
    }

    #[test]
    fn a_row_aimed_at_a_demolished_building_is_finished() {
        let mut app = war();
        let building = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 3,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles: vec![target_tile()], layer: LayerType::Surface },
            ))
            .id();
        let gun = app.world_mut().spawn(FireCapable::artillery_fixed("BTY-1")).id();
        order(&mut app, gun, FireDomain::Artillery);
        app.update();
        assert_eq!(aim(&app), Some(AimedAt::Site(3)));

        app.world_mut().despawn(building);
        app.update();
        app.update();
        assert_eq!(status(&app), PackageStatus::Completed);
    }

    #[test]
    fn bare_ground_and_a_unit_that_moved_off_stay_targets() {
        let mut app = war();
        let gun = app.world_mut().spawn(FireCapable::artillery_fixed("BTY-1")).id();
        order(&mut app, gun, FireDomain::Artillery);
        app.update();
        assert_eq!(aim(&app), None);

        let mut app = war();
        let tank = enemy(&mut app);
        let gun = app.world_mut().spawn(FireCapable::artillery_fixed("BTY-1")).id();
        order(&mut app, gun, FireDomain::Artillery);
        app.update();
        app.world_mut().get_mut::<Formation>(tank).expect("tank").tile.x += 5;
        app.update();
        app.world_mut().despawn(tank);
        app.update();
        app.update();
        assert_eq!(aim(&app), None);
        assert_eq!(status(&app), PackageStatus::Active);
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

    /// A self-propelled gun 80 km short of its target, on a map with no ground to stand on.
    fn wet_war() -> App {
        let mut app = App::new();
        app.init_resource::<StrikePackageBook>()
            .init_resource::<PlayerEventLog>()
            .init_resource::<SimTimeMicros>()
            .insert_resource(OffroadSpeedField { width: 4, height: 4, mul: vec![0.0; 16], ..default() })
            .add_systems(Update, wait_for_dry_ground_system);
        let gun = app
            .world_mut()
            .spawn((FireCapable::artillery_spg("SPG-1"), Transform::from_xyz(-72_000.0, 0.0, 0.0)))
            .id();
        order(&mut app, gun, FireDomain::Artillery);
        app
    }

    #[test]
    fn a_strike_with_no_dry_spot_says_so_once_and_then_ends() {
        let mut app = wet_war();
        for at in [0, 1, DRY_RETRY_US, 2 * DRY_RETRY_US] {
            app.world_mut().resource_mut::<SimTimeMicros>().0 = at;
            app.update();
        }
        assert_eq!(status(&app), PackageStatus::Active);
        assert_eq!(app.world().resource::<PlayerEventLog>().rows.len(), 1);
        assert!(said(&app, "waits for a dry firing position"));

        app.world_mut().resource_mut::<SimTimeMicros>().0 = DRY_WAIT_LIMIT_US;
        app.update();
        assert_eq!(status(&app), PackageStatus::Aborted);
        assert!(said(&app, "ended: no dry firing position"));
    }

    #[test]
    fn a_dry_spot_that_opens_is_taken_up_at_the_next_retry() {
        let mut app = wet_war();
        app.update();
        app.world_mut().remove_resource::<OffroadSpeedField>();
        let waits = |app: &App| app.world().resource::<StrikePackageBook>().packages[0].dry_wait;
        app.update();
        assert!(waits(&app).is_some());
        app.world_mut().resource_mut::<SimTimeMicros>().0 = DRY_RETRY_US;
        app.update();
        assert!(waits(&app).is_none());
        assert_eq!(status(&app), PackageStatus::Active);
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
