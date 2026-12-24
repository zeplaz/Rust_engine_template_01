//! Play save: every formation with its condition and its drone and missile stock, the broken parts
//! of its vehicles, the replacement personnel received and the drone missions. The formation owner
//! in `combat::formation` puts the formations back; the rest is put back here.

use std::collections::BTreeMap;
use std::io::ErrorKind;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::combat::{
    living_members, AirOpZone, DroneAo, DronePackage, Formation, FormationCondition, FormationId, FormationLoad,
    FormationLoadQueue, FormationMember, FormationRoster, LostParts, MemberDamage, MissilePackage, MissionBook,
    PersonnelRestockBook, SavedFormation, SavedFormations, VehiclePart,
};
use crate::gui::drone_mission_chrome::DroneAoTool;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

pub const FORMATIONS_OVERLAY_REL_PATH: &str = "overlays/formations.ron";
pub const FORMATIONS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormationsOverlaySnapshot {
    pub schema_version: u32,
    pub formations: SavedFormations,
    #[serde(default)]
    pub vehicle_damage: Vec<SavedVehicleDamage>,
    /// Faction slot to replacement personnel received but not yet in a formation.
    #[serde(default)]
    pub personnel: BTreeMap<u8, u32>,
    #[serde(default)]
    pub missions: SavedDroneMissions,
}

/// One damaged vehicle. Its slot and formation id name it; member entities are new after a load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedVehicleDamage {
    pub formation: FormationId,
    pub slot_id: u8,
    /// A stopped vehicle can stand far from its formation.
    pub tile: [i32; 2],
    pub lost: Vec<VehiclePart>,
    pub repair_s: f32,
    pub stuck_heading: Option<[f32; 2]>,
}

impl SavedVehicleDamage {
    fn of(formation: FormationId, m: &FormationMember, d: &MemberDamage) -> Self {
        Self {
            formation,
            slot_id: m.slot_id,
            tile: m.tile.to_array(),
            lost: VehiclePart::ALL.into_iter().filter(|p| d.lost.has(*p)).collect(),
            repair_s: d.repair_s,
            stuck_heading: d.stuck_heading.map(|h| h.to_array()),
        }
    }

    fn damage(&self) -> MemberDamage {
        let mut lost = LostParts::default();
        for part in &self.lost {
            lost.lose(*part);
        }
        MemberDamage { lost, repair_s: self.repair_s, stuck_heading: self.stuck_heading.map(Vec2::from_array) }
    }
}

/// Drone AOs, air-op zones and their sortie counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedDroneMissions {
    pub air_op_zones: Vec<AirOpZone>,
    pub drone_aos: Vec<DroneAo>,
    /// (faction slot, AO id, share).
    pub supply_share: Vec<(u8, u64, f32)>,
    pub sorties_ok: u64,
    pub sorties_aborted_wx: u64,
    /// Sim seconds toward the next sortie pulse.
    pub sortie_acc_s: f32,
}

impl SavedDroneMissions {
    fn of(book: &MissionBook) -> Self {
        Self {
            air_op_zones: book.air_op_zones.values().cloned().collect(),
            drone_aos: book.drone_aos.values().cloned().collect(),
            supply_share: book.supply_share.iter().map(|(&(side, ao), &share)| (side, ao, share)).collect(),
            sorties_ok: book.sorties_ok,
            sorties_aborted_wx: book.sorties_aborted_wx,
            sortie_acc_s: book.sortie_acc_s,
        }
    }

    fn restore(self, book: &mut MissionBook) {
        book.air_op_zones = self.air_op_zones.into_iter().map(|z| (z.id, z)).collect();
        book.drone_aos = self.drone_aos.into_iter().map(|a| (a.id, a)).collect();
        book.supply_share = self.supply_share.into_iter().map(|(side, ao, share)| ((side, ao), share)).collect();
        book.sorties_ok = self.sorties_ok;
        book.sorties_aborted_wx = self.sorties_aborted_wx;
        book.sortie_acc_s = self.sortie_acc_s;
    }
}

/// Damage of a loaded save waiting for the restored formations to have their members.
#[derive(Resource, Clone, Debug)]
pub struct PendingVehicleDamage(Vec<SavedVehicleDamage>);

/// Written even when every formation is lost. A world that never had one (saved before the start
/// force spawned) has no file instead, so loading it still gets its start force.
pub fn write_formations_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    roster: Res<FormationRoster>,
    formations: Query<(
        Entity,
        &FormationId,
        &Formation,
        &FormationCondition,
        Option<&DronePackage>,
        Option<&MissilePackage>,
    )>,
    damaged: Query<(&FormationMember, &MemberDamage)>,
    personnel: Option<Res<PersonnelRestockBook>>,
    missions: Option<Res<MissionBook>>,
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
        .map(|(_, id, f, condition, drones, missiles)| SavedFormation::of(*id, f, condition, drones, missiles))
        .collect();
    units.sort_by_key(|u| u.id);
    let mut vehicle_damage: Vec<_> = damaged
        .iter()
        .filter_map(|(m, d)| formations.get(m.formation).ok().map(|row| SavedVehicleDamage::of(*row.1, m, d)))
        .collect();
    vehicle_damage.sort_by_key(|d| (d.formation, d.slot_id));
    let snap = FormationsOverlaySnapshot {
        schema_version: FORMATIONS_SCHEMA_V1,
        formations: SavedFormations { next_id: roster.next_id(), units },
        vehicle_damage,
        personnel: personnel.map(|p| p.by_side.clone()).unwrap_or_default(),
        missions: missions.map(|m| SavedDroneMissions::of(&m)).unwrap_or_default(),
    };
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::formations", "write {}: {e}", path.display());
    }
}

/// Hand a loaded save's formations to their owner, once per load, and put back personnel and drone
/// missions (after their load reset). A save without the file, or with one that cannot be read,
/// leaves the live formations alone.
pub fn read_formations_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    mut queue: ResMut<FormationLoadQueue>,
    mut commands: Commands,
    personnel: Option<ResMut<PersonnelRestockBook>>,
    missions: Option<ResMut<MissionBook>>,
    ao_tool: Option<ResMut<DroneAoTool>>,
) {
    if !flag.0 {
        return;
    }
    let path = settings.bundle_dir.join(FORMATIONS_OVERLAY_REL_PATH);
    let load = match read_ron_file::<FormationsOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == FORMATIONS_SCHEMA_V1 => {
            if let Some(mut book) = personnel {
                book.by_side = snap.personnel;
            }
            // A newly drawn AO must not take the id of a saved one.
            if let Some(mut tool) = ao_tool {
                let last = snap.missions.drone_aos.iter().map(|a| a.id).max().unwrap_or(0);
                tool.next_ao_id = tool.next_ao_id.max(last);
            }
            if let Some(mut book) = missions {
                snap.missions.restore(&mut book);
            }
            commands.insert_resource(PendingVehicleDamage(snap.vehicle_damage));
            FormationLoad::Saved(snap.formations)
        }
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

/// Break the saved parts on the members of the restored formations. A vehicle gets its old slot if
/// that body is still alive, else another living one.
pub fn restore_saved_vehicle_damage_system(
    mut commands: Commands,
    pending: Option<Res<PendingVehicleDamage>>,
    queue: Res<FormationLoadQueue>,
    formations: Query<(Entity, &FormationId, &Formation)>,
    mut members: Query<(Entity, &mut FormationMember)>,
) {
    let Some(pending) = pending else { return };
    // The formations themselves are not back yet.
    if queue.0.is_some() {
        return;
    }
    for (e, id, f) in &formations {
        let rows: Vec<&SavedVehicleDamage> = pending.0.iter().filter(|d| d.formation == *id).collect();
        if rows.is_empty() {
            continue;
        }
        let mut own: Vec<(u8, Entity)> =
            members.iter().filter(|(_, m)| m.formation == e).map(|(me, m)| (m.slot_id, me)).collect();
        let bits: Vec<u64> = own.iter().map(|(_, me)| me.to_bits()).collect();
        let living = living_members(f.kind, f.strength, e.to_bits(), &bits);
        own.retain(|(_, me)| living.contains(&me.to_bits()));
        own.sort_unstable();
        let mut placed = Vec::new();
        let mut moved = Vec::new();
        for row in rows {
            match own.iter().position(|(slot, _)| *slot == row.slot_id) {
                Some(i) => placed.push((own.remove(i).1, row)),
                None => moved.push(row),
            }
        }
        placed.extend(own.into_iter().map(|(_, me)| me).zip(moved));
        for (me, row) in placed {
            if let Ok((_, mut member)) = members.get_mut(me) {
                member.tile = row.tile.into();
                commands.entity(me).insert(row.damage());
            }
        }
    }
    commands.remove_resource::<PendingVehicleDamage>();
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::combat::{
        formation_parts_system, restore_saved_formations_system, spawn_formation, visible_body_count, CombatClock,
        DroneMissionKind, DroneRole, FormationFireZone, FormationLoss, FrontBalance, MissileClass, Posture,
        SavedCondition, UnitKind,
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
            .init_resource::<PersonnelRestockBook>()
            .init_resource::<MissionBook>()
            .init_resource::<DroneAoTool>()
            .add_systems(
                Update,
                (
                    write_formations_overlay_on_save_flush,
                    read_formations_on_play_load,
                    restore_saved_formations_system,
                    restore_saved_vehicle_damage_system,
                )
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

    #[test]
    fn a_broken_vehicle_is_still_broken_and_left_behind_after_a_load() {
        let dir = temp_bundle("parts");
        let mut app = game(&dir);
        let mut f = Formation::new(0, UnitKind::Armor, IVec2::new(20, 20));
        f.supply = 0.0;
        let tank = spawn(&mut app, f);
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::LeftSide);
        lost.lose(VehiclePart::Gun);
        let damage = MemberDamage { lost, repair_s: 4.0, stuck_heading: Some(Vec2::X) };
        let mut q = app.world_mut().query::<(Entity, &FormationMember)>();
        let broken = q.iter(app.world()).find(|(_, m)| m.formation == tank && m.slot_id == 2).expect("slot 2").0;
        app.world_mut().get_mut::<FormationMember>(broken).expect("member").tile = IVec2::new(35, 20);
        app.world_mut().entity_mut(broken).insert(damage);
        save(&mut app);

        let mut fresh = game(&dir);
        fresh
            .init_resource::<CombatClock>()
            .add_message::<FormationLoss>()
            .add_systems(Update, formation_parts_system.after(restore_saved_vehicle_damage_system));
        fresh.world_mut().resource_mut::<CombatClock>().dt_s = 1.0;
        load(&mut fresh);
        fresh.update();
        let mut q = fresh.world_mut().query::<(&FormationMember, &MemberDamage)>();
        let (m, d) = q.single(fresh.world()).expect("one damaged vehicle");
        assert_eq!((m.slot_id, m.tile, *d), (2, IVec2::new(35, 20), damage));
        let mut q = fresh.world_mut().query::<&FormationCondition>();
        let fire = q.single(fresh.world()).expect("one formation").fire;
        assert!((fire - 2.0 / 3.0).abs() < 1e-5, "{fire}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn personnel_and_drone_missions_come_back_and_new_aos_get_new_ids() {
        let dir = temp_bundle("missions");
        let mut app = game(&dir);
        spawn(&mut app, Formation::new(0, UnitKind::Infantry, IVec2::new(1, 1)));
        let ao = DroneAo {
            id: 3,
            faction_slot: 0,
            min: IVec2::new(2, 2),
            max: IVec2::new(9, 9),
            mission: DroneMissionKind::Recon,
            role: DroneRole::ReconLoiter,
            priority: 0.6,
            weight: 1.0,
            paused: true,
        };
        let zone = AirOpZone { id: 4, faction_slot: 1, min: IVec2::ZERO, max: IVec2::ONE, priority: 0.5, paused: false };
        app.world_mut().resource_mut::<PersonnelRestockBook>().by_side.insert(0, 40);
        {
            let mut book = app.world_mut().resource_mut::<MissionBook>();
            book.drone_aos.insert(ao.id, ao.clone());
            book.air_op_zones.insert(zone.id, zone.clone());
            book.supply_share.insert((0, ao.id), 0.25);
            book.sorties_ok = 7;
        }
        save(&mut app);

        let mut fresh = game(&dir);
        load(&mut fresh);
        assert_eq!(fresh.world().resource::<PersonnelRestockBook>().by_side.get(&0), Some(&40));
        let book = fresh.world().resource::<MissionBook>();
        assert_eq!(book.drone_aos.get(&3), Some(&ao));
        assert_eq!(book.air_op_zones.get(&4), Some(&zone));
        assert_eq!(book.supply_share.get(&(0, 3)), Some(&0.25));
        assert_eq!(book.sorties_ok, 7);
        assert_eq!(fresh.world().resource::<DroneAoTool>().next_ao_id, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_from_before_vehicle_damage_and_missions_still_loads() {
        #[derive(Serialize)]
        struct Before {
            schema_version: u32,
            formations: SavedFormations,
        }
        let dir = temp_bundle("before");
        let f = Formation::new(0, UnitKind::Armor, IVec2::new(3, 3));
        let unit = SavedFormation::of(FormationId(2), &f, &FormationCondition::default(), None, None);
        let old = Before {
            schema_version: FORMATIONS_SCHEMA_V1,
            formations: SavedFormations { next_id: 3, units: vec![unit] },
        };
        write_ron_file(&dir.join(FORMATIONS_OVERLAY_REL_PATH), &old).expect("write");
        let mut app = game(&dir);
        load(&mut app);
        assert_eq!(rows(&mut app).len(), 1);
        assert!(app.world().resource::<MissionBook>().drone_aos.is_empty());
        assert!(app.world().resource::<PersonnelRestockBook>().by_side.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
