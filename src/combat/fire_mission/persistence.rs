//! RON save/load overlay for StrikePackageBook (+ FireCapable / ActiveMissionTask snapshots).
//!
//! Rows name their asset by entity number; `formations` says which numbers were formations, and a
//! load finds those by [`FormationId`].

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::book::StrikePackageBook;
use super::bootstrap::is_formation_callsign;
use super::capable::{
    ActiveMissionTask, ArtilleryMagazine, DeployState, FireCapable, LocalMissionRef,
    MissionTaskState,
};
use super::stuck::notice;
use super::types::{PackageStatus, RowStatus, TargetEntry};
use crate::combat::formation::{FormationId, FormationLoadQueue, FormationRoster};
use crate::sim::effects::PlayerEventLog;
use crate::systems::sim_control::SimTick;

/// First version that lists which assets are formations.
const STRIKE_SCHEMA_FORMATION_IDS: u32 = 3;
const OVERLAY_NAME: &str = "strike_packages_v1.ron";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StrikePackageOverlay {
    pub schema_version: u32,
    pub book: StrikePackageBook,
    pub platforms: Vec<PlatformPersist>,
    #[serde(default)]
    pub active_tasks: Vec<ActiveTaskPersist>,
    /// Entity number and id of every formation at the time of the save.
    #[serde(default)]
    pub formations: Vec<(u64, FormationId)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatformPersist {
    pub entity_bits: u64,
    pub callsign: String,
    pub deploy_state: DeployState,
    pub deploy_timer_sec: f32,
    pub reload_timer_sec: f32,
    pub local_mission_queue: Vec<LocalMissionRef>,
    pub artillery_magazine: Option<ArtilleryMagazine>,
    #[serde(default)]
    pub move_goal_xz: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveTaskPersist {
    pub entity_bits: u64,
    pub package_id: String,
    pub target_id: String,
    pub remaining_rounds_in_volley: u32,
    pub locked_target_pos: [f32; 2],
    pub state: MissionTaskState,
    pub timer_sec: f32,
}

fn overlay_path(bundle_dir: &std::path::Path) -> std::path::PathBuf {
    bundle_dir.join(OVERLAY_NAME)
}

pub fn write_strike_package_overlay(
    bundle_dir: &std::path::Path,
    book: &StrikePackageBook,
    platforms: &[(u64, &FireCapable, Option<&ArtilleryMagazine>)],
) -> Result<(), String> {
    write_strike_package_overlay_full(bundle_dir, book, platforms, &[], Vec::new())
}

pub fn write_strike_package_overlay_full(
    bundle_dir: &std::path::Path,
    book: &StrikePackageBook,
    platforms: &[(u64, &FireCapable, Option<&ArtilleryMagazine>)],
    tasks: &[(u64, &ActiveMissionTask)],
    formations: Vec<(u64, FormationId)>,
) -> Result<(), String> {
    let overlay = StrikePackageOverlay {
        schema_version: STRIKE_SCHEMA_FORMATION_IDS,
        book: book.clone(),
        platforms: platforms
            .iter()
            .map(|(bits, fc, mag)| PlatformPersist {
                entity_bits: *bits,
                callsign: fc.callsign.clone(),
                deploy_state: fc.deploy_state,
                deploy_timer_sec: fc.deploy_timer_sec,
                reload_timer_sec: fc.reload_timer_sec,
                local_mission_queue: fc.local_mission_queue.clone(),
                artillery_magazine: mag.cloned(),
                move_goal_xz: fc.move_goal_xz.map(|g| g.to_array()),
            })
            .collect(),
        active_tasks: tasks
            .iter()
            .map(|(bits, t)| ActiveTaskPersist {
                entity_bits: *bits,
                package_id: t.package_id.clone(),
                target_id: t.target_id.clone(),
                remaining_rounds_in_volley: t.remaining_rounds_in_volley,
                locked_target_pos: [t.locked_target_pos.x, t.locked_target_pos.y],
                state: t.state,
                timer_sec: t.timer_sec,
            })
            .collect(),
        formations,
    };
    let text = ron::ser::to_string_pretty(&overlay, ron::ser::PrettyConfig::new())
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(bundle_dir).map_err(|e| e.to_string())?;
    std::fs::write(overlay_path(bundle_dir), text).map_err(|e| e.to_string())
}

pub fn read_strike_package_overlay(
    bundle_dir: &std::path::Path,
) -> Result<StrikePackageOverlay, String> {
    let text = std::fs::read_to_string(overlay_path(bundle_dir)).map_err(|e| e.to_string())?;
    ron::from_str(&text).map_err(|e| e.to_string())
}

pub fn write_strike_package_overlay_on_save_flush(
    flush: Option<Res<crate::io::save::SaveFlushRequested>>,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    book: Res<StrikePackageBook>,
    platforms: Query<(Entity, &FireCapable, Option<&ArtilleryMagazine>)>,
    tasks: Query<(Entity, &ActiveMissionTask)>,
    formations: Query<(Entity, &FormationId)>,
) {
    // Save pipeline is optional — combat/formation harnesses mount FireMission without io::save.
    let Some(flush) = flush else {
        return;
    };
    if !flush.0 {
        return;
    }
    let Some(settings) = settings else {
        return;
    };
    let dir = settings.bundle_dir.clone();
    let snap: Vec<(u64, &FireCapable, Option<&ArtilleryMagazine>)> = platforms
        .iter()
        .map(|(e, fc, mag)| (e.to_bits(), fc, mag))
        .collect();
    let task_snap: Vec<(u64, &ActiveMissionTask)> =
        tasks.iter().map(|(e, t)| (e.to_bits(), t)).collect();
    let ids = formations.iter().map(|(e, id)| (e.to_bits(), *id)).collect();
    if let Err(e) = write_strike_package_overlay_full(&dir, &book, &snap, &task_snap, ids) {
        warn!("strike_packages overlay write failed: {e}");
    }
}

/// Restore once, then again after each play load. Later live changes stay.
#[derive(Resource, Debug, Default)]
pub struct StrikePackageHydrateState {
    pub hydrate_attempted: bool,
}

pub fn reset_strike_package_hydrate_on_play_load(
    flag: Option<Res<crate::io::save::PlayHydrateResetRequested>>,
    mut state: ResMut<StrikePackageHydrateState>,
) {
    if flag.is_some_and(|f| f.0) {
        *state = StrikePackageHydrateState::default();
    }
}

/// Who the entity numbers of a save stand for now. A formation is found by its [`FormationId`] and
/// never by its number, which another entity may have today.
struct SavedAssets {
    /// Saved number of each formation, and its id.
    ids: BTreeMap<u64, FormationId>,
    /// Saved numbers of the platforms that are sites. They keep their number.
    sites: BTreeSet<u64>,
    live: BTreeMap<FormationId, Entity>,
    live_bits: BTreeSet<u64>,
}

impl SavedAssets {
    fn of(overlay: &StrikePackageOverlay, formations: &Query<(Entity, &FormationId)>) -> Self {
        let ids: BTreeMap<_, _> = overlay.formations.iter().copied().collect();
        Self {
            sites: overlay
                .platforms
                .iter()
                .filter(|p| !ids.contains_key(&p.entity_bits) && !is_formation_callsign(&p.callsign))
                .map(|p| p.entity_bits)
                .collect(),
            ids,
            live: formations.iter().map(|(e, id)| (*id, e)).collect(),
            live_bits: formations.iter().map(|(e, _)| e.to_bits()).collect(),
        }
    }

    fn formation(&self, bits: u64) -> Option<Entity> {
        self.live.get(self.ids.get(&bits)?).copied()
    }

    /// Today's number of a saved asset; `None` when it is gone.
    fn resolve(&self, bits: u64) -> Option<u64> {
        if self.ids.contains_key(&bits) {
            return self.formation(bits).map(Entity::to_bits);
        }
        (self.sites.contains(&bits) && !self.live_bits.contains(&bits)).then_some(bits)
    }
}

fn apply_platform(p: &PlatformPersist, fc: &mut FireCapable, mag: Option<Mut<ArtilleryMagazine>>) {
    fc.deploy_state = p.deploy_state;
    fc.deploy_timer_sec = p.deploy_timer_sec;
    fc.reload_timer_sec = p.reload_timer_sec;
    fc.local_mission_queue = p.local_mission_queue.clone();
    fc.move_goal_xz = p.move_goal_xz.map(Vec2::from_array);
    if let (Some(src), Some(mut dst)) = (&p.artillery_magazine, mag) {
        *dst = src.clone();
    }
}

/// Point every strike at today's assets. One that had assets and lost them all ends; a row nobody
/// is working on any more waits for the assets that are left. Returns a notice per ended strike.
fn rebind_strikes(
    book: &mut StrikePackageBook,
    assets: &SavedAssets,
    worked_on: &BTreeSet<(String, String)>,
) -> Vec<(Option<Vec2>, String)> {
    let mut ended = Vec::new();
    for p in &mut book.packages {
        let had = !p.assigned_assets.is_empty();
        p.assigned_assets = p.assigned_assets.iter().filter_map(|k| assets.resolve(*k)).collect();
        if had && p.assigned_assets.is_empty() && !matches!(p.status, PackageStatus::Draft) {
            if !matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted) {
                let label = format!("Strike {} ended: launchers not restored by the load", p.name);
                ended.push((p.targets.first().map(TargetEntry::pos_vec2), label));
            }
            p.abort();
            continue;
        }
        if matches!(p.status, PackageStatus::Completed | PackageStatus::Aborted) {
            continue;
        }
        for t in &mut p.targets {
            if matches!(t.row_status, RowStatus::Engaging)
                && !worked_on.contains(&(p.package_id.clone(), t.target_id.clone()))
            {
                t.row_status = RowStatus::Waiting;
            }
        }
    }
    ended
}

/// Runs after the formations of the same load are back and have their fire platforms.
///
/// Saves from before formations had ids match by entity number. That only holds while the live
/// units were kept; when the load brought its own formations, those rows are dropped.
pub fn hydrate_strike_package_overlay_system(
    mut commands: Commands,
    mut book: ResMut<StrikePackageBook>,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut platforms: Query<(Entity, &mut FireCapable, Option<&mut ArtilleryMagazine>)>,
    formations: Query<(Entity, &FormationId)>,
    roster: Option<Res<FormationRoster>>,
    loading: Option<Res<FormationLoadQueue>>,
    mut state: ResMut<StrikePackageHydrateState>,
) {
    if state.hydrate_attempted || loading.is_some_and(|l| l.0.is_some()) {
        return;
    }
    let Some(settings) = settings else {
        return;
    };
    state.hydrate_attempted = true;
    if !overlay_path(&settings.bundle_dir).exists() {
        return;
    }
    let overlay = match read_strike_package_overlay(&settings.bundle_dir) {
        Ok(overlay) => overlay,
        Err(e) => {
            warn!("strike_packages overlay hydrate failed: {e}");
            return;
        }
    };
    let by_number = overlay.schema_version < STRIKE_SCHEMA_FORMATION_IDS && !roster.is_some_and(|r| r.from_save());
    let assets = SavedAssets::of(&overlay, &formations);
    *book = overlay.book;

    // Tasks started after the save belong to the replaced state.
    for (e, _, _) in platforms.iter() {
        commands.entity(e).remove::<ActiveMissionTask>();
    }
    // Rows some asset still has in its queue or is firing on.
    let mut worked_on = BTreeSet::new();
    for p in &overlay.platforms {
        let formation = assets.formation(p.entity_bits);
        if !by_number && formation.is_none() && !assets.sites.contains(&p.entity_bits) {
            continue;
        }
        for (e, mut fc, mag) in &mut platforms {
            let is_formation = assets.live_bits.contains(&e.to_bits());
            let same = match formation {
                Some(f) => e == f,
                None if is_formation => by_number && e.to_bits() == p.entity_bits,
                None => e.to_bits() == p.entity_bits || fc.callsign == p.callsign,
            };
            if same {
                apply_platform(p, &mut fc, mag);
                worked_on.extend(p.local_mission_queue.iter().map(|r| (r.package_id.clone(), r.target_id.clone())));
            }
        }
    }
    for t in overlay.active_tasks {
        let bits = if by_number { Some(t.entity_bits) } else { assets.resolve(t.entity_bits) };
        // A damaged file may hold a number no entity can have, which `from_bits` panics on.
        let Some(entity) = bits.and_then(Entity::try_from_bits) else { continue };
        if commands.get_entity(entity).is_err() {
            continue;
        }
        worked_on.insert((t.package_id.clone(), t.target_id.clone()));
        commands.entity(entity).insert(ActiveMissionTask {
            package_id: t.package_id,
            target_id: t.target_id,
            remaining_rounds_in_volley: t.remaining_rounds_in_volley,
            locked_target_pos: Vec2::new(t.locked_target_pos[0], t.locked_target_pos[1]),
            state: t.state,
            timer_sec: t.timer_sec,
        });
    }
    if !by_number {
        for (at, label) in rebind_strikes(&mut book, &assets, &worked_on) {
            commands.queue(move |world: &mut World| {
                let tick = world.get_resource::<SimTick>().map_or(0, |t| t.0);
                let mut log = world.get_resource_mut::<PlayerEventLog>();
                notice(log.as_deref_mut(), tick, at, label);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::{FireDomain, StrikePackage};

    #[test]
    fn second_load_restores_and_live_changes_stay() {
        let dir = std::env::temp_dir().join(format!("strike_reload_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut book = StrikePackageBook::default();
        book.insert(StrikePackage::new_draft("SP-0001", "Alpha", FireDomain::Missile));
        write_strike_package_overlay(&dir, &book, &[]).expect("write");

        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<StrikePackageHydrateState>()
            .init_resource::<StrikePackageBook>()
            .add_systems(
                Update,
                (reset_strike_package_hydrate_on_play_load, hydrate_strike_package_overlay_system).chain(),
            );
        let count = |app: &App| app.world().resource::<StrikePackageBook>().packages.len();
        app.update();
        for _ in 0..2 {
            app.world_mut()
                .resource_mut::<StrikePackageBook>()
                .insert(StrikePackage::new_draft("SP-0002", "Bravo", FireDomain::Missile));
            app.update();
            assert_eq!(count(&app), 2);
            app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
            app.update();
            app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
            assert_eq!(count(&app), 1);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    use std::path::{Path, PathBuf};

    use crate::combat::ballistics::FlightLaunchQueue;
    use crate::combat::fire_mission::types::TargetEntry;
    use crate::combat::formation::{restore_saved_formations_system, spawn_formation, CombatClock, Formation};
    use crate::combat::{FrontBalance, UnitKind};
    use crate::io::save::{
        read_formations_on_play_load, write_formations_overlay_on_save_flush, PlayHydrateResetRequested,
        SaveFlushRequested, WorldSaveBundleSettings, FORMATIONS_OVERLAY_REL_PATH,
    };

    fn bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strike_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Saving, loading and the strike steps up to the launch, one second per update.
    fn war(dir: &Path) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .insert_resource(FrontBalance::default())
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<StrikePackageHydrateState>()
            .init_resource::<StrikePackageBook>()
            .init_resource::<FormationRoster>()
            .init_resource::<FormationLoadQueue>()
            .init_resource::<PlayerEventLog>()
            .init_resource::<CombatClock>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<crate::combat::warheads::WarheadCatalog>()
            .init_resource::<crate::combat::warheads::StrikeOrderQueue>()
            .init_resource::<crate::combat::MissionIntentQueue>()
            .add_systems(
                Update,
                (
                    write_formations_overlay_on_save_flush,
                    write_strike_package_overlay_on_save_flush,
                    read_formations_on_play_load,
                    reset_strike_package_hydrate_on_play_load,
                    restore_saved_formations_system,
                    super::super::bootstrap::ensure_fire_capable_platforms_system,
                    super::super::bootstrap::ensure_fire_platform_transforms_system,
                    hydrate_strike_package_overlay_system,
                    super::super::dispatcher::dispatch_strike_packages_system,
                    super::super::dispatcher::activate_queued_missions_system,
                    super::super::dispatcher::tick_fire_platform_timers_system,
                    super::super::adapters::emit_fire_mission_launches_system,
                )
                    .chain(),
            );
        app.world_mut().resource_mut::<CombatClock>().dt_s = 1.0;
        app
    }

    fn battery(app: &mut App) -> Entity {
        let balance = FrontBalance::default();
        let f = Formation::new(0, UnitKind::Artillery, IVec2::new(10, 10));
        let e = spawn_formation(&mut app.world_mut().commands(), f, &balance);
        app.world_mut().flush();
        app.update();
        app.world_mut().get_mut::<FireCapable>(e).expect("platform").deploy_state = DeployState::Deployed;
        app.world_mut().get_mut::<ArtilleryMagazine>(e).expect("magazine").he = 5;
        e
    }

    /// One shell at a point 8 km from the battery's tile.
    fn order_strike(app: &mut App, assets: &[Entity]) {
        let mut p = StrikePackage::new_draft("SP-0001", "Alpha", FireDomain::Artillery);
        p.status = PackageStatus::Active;
        p.assigned_assets = assets.iter().map(|e| e.to_bits()).collect();
        p.targets.push(TargetEntry::new_coordinate("T-01", 1, Vec2::new(8_168.0, 168.0), FireDomain::Artillery));
        app.world_mut().resource_mut::<StrikePackageBook>().insert(p);
    }

    fn save(app: &mut App) {
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
    }

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<FlightLaunchQueue>().pending.clear();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
    }

    fn strike(app: &App) -> &StrikePackage {
        &app.world().resource::<StrikePackageBook>().packages[0]
    }

    #[test]
    fn a_loaded_strike_is_fired_by_the_same_formation() {
        let dir = bundle("fires");
        let mut same = war(&dir);
        let old = battery(&mut same);
        let id = *same.world().get::<FormationId>(old).expect("id");
        order_strike(&mut same, &[old]);
        save(&mut same);

        // A fresh game whose entity numbers are shifted, with another battery standing.
        let mut fresh = war(&dir);
        for _ in 0..50 {
            fresh.world_mut().spawn_empty();
        }
        battery(&mut fresh);
        for app in [&mut same, &mut fresh] {
            load(app);
            for _ in 0..3 {
                app.update();
            }
            let mut q = app.world_mut().query::<(Entity, &FormationId, &FireCapable, &ArtilleryMagazine)>();
            let (gun, gun_id, fc, magazine) = q.single(app.world()).expect("only the saved battery");
            assert_eq!(*gun_id, id);
            assert_ne!(gun, old);
            assert_eq!(fc.callsign, format!("SPG-{}", id.0));
            assert_eq!(magazine.he, 4, "one of the saved shells is spent");
            let launchers: Vec<_> =
                app.world().resource::<FlightLaunchQueue>().pending.iter().map(|f| f.launcher_id).collect();
            assert_eq!(launchers, vec![Some(gun.to_bits())]);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_strike_whose_battery_was_not_saved_ends() {
        let dir = bundle("ends");
        let mut app = war(&dir);
        let gun = battery(&mut app);
        order_strike(&mut app, &[gun]);
        app.world_mut().despawn(gun);
        save(&mut app);
        load(&mut app);
        assert_eq!(strike(&app).status, PackageStatus::Aborted);
        let rows = &app.world().resource::<PlayerEventLog>().rows;
        assert!(rows.iter().any(|r| r.label.contains("not restored by the load")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_old_overlay_matches_by_number_only_while_the_live_units_were_kept() {
        let dir = bundle("old");
        let mut app = war(&dir);
        let gun = battery(&mut app);
        order_strike(&mut app, &[gun]);
        save(&mut app);
        let mut old = read_strike_package_overlay(&dir).expect("read");
        old.schema_version = 2;
        old.formations.clear();
        let text = ron::ser::to_string(&old).expect("ron");
        std::fs::write(overlay_path(&dir), text).expect("write");

        // With saved formations the numbers mean nothing any more.
        load(&mut app);
        assert_eq!(strike(&app).status, PackageStatus::Aborted);

        std::fs::remove_file(dir.join(FORMATIONS_OVERLAY_REL_PATH)).expect("remove");
        let mut app = war(&dir);
        let same_number = battery(&mut app);
        old.book.packages[0].assigned_assets = vec![same_number.to_bits()];
        old.platforms[0].entity_bits = same_number.to_bits();
        std::fs::write(overlay_path(&dir), ron::ser::to_string(&old).expect("ron")).expect("write");
        app.world_mut().get_mut::<ArtilleryMagazine>(same_number).expect("magazine").he = 1;
        load(&mut app);
        assert_eq!(strike(&app).assigned_assets, vec![same_number.to_bits()]);
        assert!(!matches!(strike(&app).status, PackageStatus::Aborted));
        assert!(app.world().get::<ArtilleryMagazine>(same_number).expect("magazine").he >= 4, "5 saved, one may be fired");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_with_an_impossible_entity_number_is_skipped() {
        let dir = bundle("zero_bits");
        let task = ActiveMissionTask {
            package_id: "SP-0001".into(),
            target_id: "T-01".into(),
            remaining_rounds_in_volley: 0,
            locked_target_pos: Vec2::ZERO,
            state: MissionTaskState::MovingToRange,
            timer_sec: 0.0,
        };
        let mut book = StrikePackageBook::default();
        book.insert(StrikePackage::new_draft("SP-0001", "Alpha", FireDomain::Artillery));
        write_strike_package_overlay_full(&dir, &book, &[], &[(0, &task)], Vec::new()).expect("write");
        // Before formations had ids, tasks were matched by entity number alone.
        let mut old = read_strike_package_overlay(&dir).expect("read");
        old.schema_version = 2;
        std::fs::write(overlay_path(&dir), ron::ser::to_string(&old).expect("ron")).expect("write");

        let mut app = war(&dir);
        load(&mut app);
        assert_eq!(strike(&app).name, "Alpha", "the rest of the file is loaded");
        let mut tasks = app.world_mut().query::<&ActiveMissionTask>();
        assert_eq!(tasks.iter(app.world()).count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ron_roundtrip_book() {
        let mut book = StrikePackageBook::default();
        book.insert(StrikePackage::new_draft("SP-0001", "Alpha", FireDomain::Missile));
        let dir = std::env::temp_dir().join("strike_pkg_test_overlay");
        let _ = std::fs::remove_dir_all(&dir);
        write_strike_package_overlay(&dir, &book, &[]).expect("write");
        let loaded = read_strike_package_overlay(&dir).expect("read");
        assert_eq!(loaded.book.packages.len(), 1);
        assert_eq!(loaded.book.packages[0].name, "Alpha");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ron_roundtrip_weather_hold_override_and_active_task() {
        let mut book = StrikePackageBook::default();
        let mut pkg = StrikePackage::new_draft("SP-WX", "Storm", FireDomain::Drone);
        pkg.status = PackageStatus::Active;
        pkg.weather_hold = true;
        pkg.weather_override = true;
        pkg.weather_severity = 0.82;
        book.insert(pkg);

        let task = ActiveMissionTask {
            package_id: "SP-WX".into(),
            target_id: "T1".into(),
            remaining_rounds_in_volley: 2,
            locked_target_pos: Vec2::new(10.0, 20.0),
            state: MissionTaskState::Holding,
            timer_sec: 3.5,
        };
        let dir = std::env::temp_dir().join("strike_pkg_wx_overlay");
        let _ = std::fs::remove_dir_all(&dir);
        write_strike_package_overlay_full(&dir, &book, &[], &[(42, &task)], Vec::new()).expect("write");
        let loaded = read_strike_package_overlay(&dir).expect("read");
        assert!(loaded.book.packages[0].weather_hold);
        assert!(loaded.book.packages[0].weather_override);
        assert!((loaded.book.packages[0].weather_severity - 0.82).abs() < 1e-4);
        assert_eq!(loaded.active_tasks.len(), 1);
        assert_eq!(loaded.active_tasks[0].entity_bits, 42);
        assert_eq!(loaded.active_tasks[0].state, MissionTaskState::Holding);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
