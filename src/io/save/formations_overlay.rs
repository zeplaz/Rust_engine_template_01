//! Play save: every formation with its condition and its drone and missile stock. The formation
//! owner in `combat::formation` puts them back; this file only reads and writes them.

use std::io::ErrorKind;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::combat::{
    DronePackage, Formation, FormationCondition, FormationId, FormationLoad, FormationLoadQueue, FormationRoster,
    MissilePackage, SavedFormation, SavedFormations,
};
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

pub const FORMATIONS_OVERLAY_REL_PATH: &str = "overlays/formations.ron";
pub const FORMATIONS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormationsOverlaySnapshot {
    pub schema_version: u32,
    pub formations: SavedFormations,
}

/// Written even when every formation is lost. A world that never had one (saved before the start
/// force spawned) has no file instead, so loading it still gets its start force.
pub fn write_formations_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    roster: Res<FormationRoster>,
    formations: Query<(
        &FormationId,
        &Formation,
        &FormationCondition,
        Option<&DronePackage>,
        Option<&MissilePackage>,
    )>,
) {
    if !flush.0 {
        return;
    }
    let path = settings.bundle_dir.join(FORMATIONS_OVERLAY_REL_PATH);
    if roster.next_id() == 0 {
        // Saving over a slot must not keep the old world's formations.
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != ErrorKind::NotFound {
                bevy::log::warn!(target: "save::formations", "remove {}: {e}", path.display());
            }
        }
        return;
    }
    let mut units: Vec<_> = formations
        .iter()
        .map(|(id, f, condition, drones, missiles)| SavedFormation::of(*id, f, condition, drones, missiles))
        .collect();
    units.sort_by_key(|u| u.id);
    let snap = FormationsOverlaySnapshot {
        schema_version: FORMATIONS_SCHEMA_V1,
        formations: SavedFormations { next_id: roster.next_id(), units },
    };
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::formations", "write {}: {e}", path.display());
    }
}

/// Hand a loaded save's formations to their owner, once per load. A save without the file, or with
/// one that cannot be read, leaves the live formations alone.
pub fn read_formations_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    mut queue: ResMut<FormationLoadQueue>,
) {
    if !flag.0 {
        return;
    }
    let path = settings.bundle_dir.join(FORMATIONS_OVERLAY_REL_PATH);
    let load = match read_ron_file::<FormationsOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == FORMATIONS_SCHEMA_V1 => FormationLoad::Saved(snap.formations),
        Ok(snap) => {
            bevy::log::warn!(target: "save::formations", "unknown version {} in {}", snap.schema_version, path.display());
            FormationLoad::NotInSave
        }
        Err(e) => {
            if e.kind() != ErrorKind::NotFound {
                bevy::log::warn!(target: "save::formations", "bad overlay {}: {e}", path.display());
            }
            FormationLoad::NotInSave
        }
    };
    queue.0 = Some(load);
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::combat::{
        living_members, restore_saved_formations_system, spawn_formation, visible_body_count, DroneRole, FormationFireZone,
        FormationMember, FrontBalance, MissileClass, Posture, SavedCondition, UnitKind,
    };

    fn temp_bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("formations_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn game(dir: &Path) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .insert_resource(FrontBalance::default())
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<FormationRoster>()
            .init_resource::<FormationLoadQueue>()
            .add_systems(
                Update,
                (write_formations_overlay_on_save_flush, read_formations_on_play_load, restore_saved_formations_system)
                    .chain(),
            );
        app
    }

    fn spawn(app: &mut App, f: Formation) -> Entity {
        let balance = app.world().resource::<FrontBalance>().clone();
        let mut commands = app.world_mut().commands();
        let e = spawn_formation(&mut commands, f, &balance);
        app.world_mut().flush();
        e
    }

    fn save(app: &mut App) {
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
    }

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
    }

    type Row = (FormationId, Formation, FormationCondition, Option<DronePackage>, Option<MissilePackage>);

    fn rows(app: &mut App) -> Vec<Row> {
        let mut q = app.world_mut().query::<(
            &FormationId,
            &Formation,
            &FormationCondition,
            Option<&DronePackage>,
            Option<&MissilePackage>,
        )>();
        let mut rows: Vec<Row> = q
            .iter(app.world())
            .map(|(id, f, c, d, m)| (*id, f.clone(), c.clone(), d.cloned(), m.cloned()))
            .collect();
        rows.sort_by_key(|r| r.0);
        rows
    }

    #[test]
    fn a_damaged_formation_and_its_used_stock_come_back_once_however_often_it_is_loaded() {
        let dir = temp_bundle("round_trip");
        let mut app = game(&dir);
        let hurt = spawn(
            &mut app,
            Formation {
                strength: 0.4,
                supply: 0.3,
                posture: Posture::Move,
                target: Some(IVec2::new(9, 2)),
                ..Formation::new(1, UnitKind::Artillery, IVec2::new(5, 6))
            },
        );
        let mut drones = DronePackage::with_catalog("owa_prop_g1", DroneRole::AttritCruise, 3);
        drones.counts[DroneRole::AttritCruise.index()] = 1;
        let condition = FormationCondition::from_saved(&SavedCondition {
            speed: 0.5,
            fire: 0.5,
            fixed_guns: vec![[1.0, 0.0]],
            gun_share: 0.5,
            carry: 0.02,
            hits: 7,
        });
        let missiles = MissilePackage::with_count(MissileClass::GenericCruise, 2);
        app.world_mut().entity_mut(hurt).insert((drones, missiles, condition));
        spawn(&mut app, Formation::new(0, UnitKind::Infantry, IVec2::new(1, 1)));
        let before = rows(&mut app);
        save(&mut app);

        // Played on in the same session, then loaded twice; and loaded in a fresh process.
        app.world_mut().entity_mut(hurt).get_mut::<Formation>().unwrap().strength = 0.1;
        spawn(&mut app, Formation::new(0, UnitKind::Armor, IVec2::new(2, 2)));
        load(&mut app);
        load(&mut app);
        let mut fresh = game(&dir);
        load(&mut fresh);
        for app in [&mut app, &mut fresh] {
            assert_eq!(rows(app), before);
            let mut formations = app.world_mut().query::<(Entity, &Formation)>();
            let owners: Vec<(Entity, Formation)> =
                formations.iter(app.world()).map(|(e, f)| (e, f.clone())).collect();
            let mut members = app.world_mut().query::<(Entity, &FormationMember)>();
            let all: Vec<(Entity, Entity)> = members.iter(app.world()).map(|(e, m)| (m.formation, e)).collect();
            assert!(all.iter().all(|(f, _)| owners.iter().any(|(e, _)| e == f)), "no orphan members");
            for (e, f) in &owners {
                let own: Vec<u64> = all.iter().filter(|(o, _)| o == e).map(|(_, m)| m.to_bits()).collect();
                let living = living_members(f.kind, f.strength, e.to_bits(), &own);
                assert_eq!(living.len(), usize::from(visible_body_count(f.kind, f.strength)));
            }
            let mut fires = app.world_mut().query::<&FormationFireZone>();
            assert_eq!(fires.iter(app.world()).count(), 1, "one gun unit, one fire zone");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_destroyed_formation_stays_gone_and_its_id_is_not_used_again() {
        let dir = temp_bundle("destroyed");
        let mut app = game(&dir);
        let lost = spawn(&mut app, Formation::new(0, UnitKind::Armor, IVec2::new(3, 3)));
        let lost_id = *app.world().get::<FormationId>(lost).expect("id");
        app.world_mut().despawn(lost);
        save(&mut app);

        let mut fresh = game(&dir);
        spawn(&mut fresh, Formation::new(0, UnitKind::Armor, IVec2::new(3, 3)));
        load(&mut fresh);
        assert!(rows(&mut fresh).is_empty(), "an empty list means all lost");
        assert!(fresh.world().resource::<FormationRoster>().from_save());
        let next = spawn(&mut fresh, Formation::new(0, UnitKind::Infantry, IVec2::new(1, 1)));
        assert!(*fresh.world().get::<FormationId>(next).expect("id") > lost_id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_without_formations_changes_nothing() {
        let dir = temp_bundle("old");
        let mut app = game(&dir);
        // Saved before any formation existed: no file, not an empty list.
        save(&mut app);
        assert!(!dir.join(FORMATIONS_OVERLAY_REL_PATH).exists());
        let e = spawn(&mut app, Formation::new(0, UnitKind::Recon, IVec2::new(4, 4)));
        let before = rows(&mut app);
        load(&mut app);
        assert_eq!(rows(&mut app), before);
        assert!(app.world().get_entity(e).is_ok(), "the same entity, not a copy");
        assert!(!app.world().resource::<FormationRoster>().from_save(), "the start force may still spawn");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
