//! RON save/load overlay for StrikePackageBook (+ FireCapable / ActiveMissionTask snapshots).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::book::StrikePackageBook;
use super::capable::{
    ActiveMissionTask, ArtilleryMagazine, DeployState, FireCapable, LocalMissionRef,
    MissionTaskState,
};
const OVERLAY_NAME: &str = "strike_packages_v1.ron";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StrikePackageOverlay {
    pub schema_version: u32,
    pub book: StrikePackageBook,
    pub platforms: Vec<PlatformPersist>,
    #[serde(default)]
    pub active_tasks: Vec<ActiveTaskPersist>,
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
    write_strike_package_overlay_full(bundle_dir, book, platforms, &[])
}

pub fn write_strike_package_overlay_full(
    bundle_dir: &std::path::Path,
    book: &StrikePackageBook,
    platforms: &[(u64, &FireCapable, Option<&ArtilleryMagazine>)],
    tasks: &[(u64, &ActiveMissionTask)],
) -> Result<(), String> {
    let overlay = StrikePackageOverlay {
        schema_version: 2,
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
    if let Err(e) = write_strike_package_overlay_full(&dir, &book, &snap, &task_snap) {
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

pub fn hydrate_strike_package_overlay_system(
    mut commands: Commands,
    mut book: ResMut<StrikePackageBook>,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut platforms: Query<(Entity, &mut FireCapable, Option<&mut ArtilleryMagazine>)>,
    mut state: ResMut<StrikePackageHydrateState>,
) {
    if state.hydrate_attempted {
        return;
    }
    let Some(settings) = settings else {
        return;
    };
    let path = overlay_path(&settings.bundle_dir);
    if !path.exists() {
        state.hydrate_attempted = true;
        return;
    }
    match read_strike_package_overlay(&settings.bundle_dir) {
        Ok(overlay) => {
            *book = overlay.book;
            for p in overlay.platforms {
                for (e, mut fc, mut mag) in platforms.iter_mut() {
                    if e.to_bits() != p.entity_bits && fc.callsign != p.callsign {
                        continue;
                    }
                    fc.deploy_state = p.deploy_state;
                    fc.deploy_timer_sec = p.deploy_timer_sec;
                    fc.reload_timer_sec = p.reload_timer_sec;
                    fc.local_mission_queue = p.local_mission_queue.clone();
                    if let (Some(src), Some(dst)) = (&p.artillery_magazine, mag.as_mut()) {
                        **dst = src.clone();
                    }
                }
            }
            // Tasks started after the save belong to the replaced state.
            for (e, _, _) in platforms.iter() {
                commands.entity(e).remove::<ActiveMissionTask>();
            }
            for t in overlay.active_tasks {
                let entity = Entity::from_bits(t.entity_bits);
                if commands.get_entity(entity).is_err() {
                    continue;
                }
                commands.entity(entity).insert(ActiveMissionTask {
                    package_id: t.package_id,
                    target_id: t.target_id,
                    remaining_rounds_in_volley: t.remaining_rounds_in_volley,
                    locked_target_pos: Vec2::new(t.locked_target_pos[0], t.locked_target_pos[1]),
                    state: t.state,
                    timer_sec: t.timer_sec,
                });
            }
            state.hydrate_attempted = true;
        }
        Err(e) => {
            warn!("strike_packages overlay hydrate failed: {e}");
            state.hydrate_attempted = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::{FireDomain, StrikePackage};

    #[test]
    fn second_load_restores_and_live_changes_stay() {
        use crate::io::save::{PlayHydrateResetRequested, WorldSaveBundleSettings};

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
        use crate::combat::fire_mission::types::PackageStatus;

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
        write_strike_package_overlay_full(&dir, &book, &[], &[(42, &task)]).expect("write");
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
