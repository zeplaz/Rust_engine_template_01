//! Play save: truck lots and depot yards. The yard owner in `construction::site_staging` puts them
//! back; this file only reads and writes them.

use std::io::ErrorKind;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::site_staging::{yard_box, DepotYard, DepotYardPlan, LotPlan, SavedYardQueue, TruckLot};
use crate::economy::logistics::orders::{LogisticsOrderSite, SiteRole};
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

pub const TRUCK_LOTS_OVERLAY_NAME: &str = "truck_lots";
pub const TRUCK_LOTS_OVERLAY_REL_PATH: &str = "overlays/truck_lots.ron";
pub const TRUCK_LOTS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TruckLotsOverlaySnapshot {
    pub schema_version: u32,
    pub lots: Vec<SavedTruckLot>,
    /// Every depot's yard, not only the extended ones: a yard extended after the save goes back.
    pub yards: Vec<SavedDepotYard>,
}

/// One lot: tiles `[lo, hi)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SavedTruckLot {
    pub owner_slot: u8,
    pub lo: [i32; 2],
    pub hi: [i32; 2],
}

/// One depot's yard: tiles `[lo, hi)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SavedDepotYard {
    pub owner_slot: u8,
    pub depot: String,
    pub depot_tile: [i32; 2],
    pub lo: [i32; 2],
    pub hi: [i32; 2],
}

impl TruckLotsOverlaySnapshot {
    #[must_use]
    pub fn capture<'a>(
        lots: impl Iterator<Item = (&'a TruckLot, &'a DepotYard)>,
        depots: impl Iterator<Item = (&'a LogisticsOrderSite, &'a DepotYard)>,
    ) -> Self {
        let mut lots: Vec<_> = lots
            .map(|(lot, yard)| {
                let (lo, hi) = yard_box(yard);
                SavedTruckLot { owner_slot: lot.owner_slot, lo: lo.to_array(), hi: hi.to_array() }
            })
            .collect();
        lots.sort();
        let mut yards: Vec<_> = depots
            .filter(|(site, _)| site.role == SiteRole::Depot)
            .filter_map(|(site, yard)| DepotYardPlan::of(site, yard))
            .map(|p| SavedDepotYard {
                owner_slot: p.owner_slot,
                depot: p.depot,
                depot_tile: p.depot_tile.to_array(),
                lo: p.lo.to_array(),
                hi: p.hi.to_array(),
            })
            .collect();
        yards.sort();
        Self { schema_version: TRUCK_LOTS_SCHEMA_V1, lots, yards }
    }

    /// The restore the yard owner carries out.
    #[must_use]
    pub fn into_queue(self) -> SavedYardQueue {
        SavedYardQueue {
            lots: Some(
                self.lots
                    .into_iter()
                    .map(|l| LotPlan { lo: l.lo.into(), hi: l.hi.into(), owner_slot: l.owner_slot })
                    .collect(),
            ),
            yards: self
                .yards
                .into_iter()
                .map(|y| DepotYardPlan {
                    owner_slot: y.owner_slot,
                    depot: y.depot,
                    depot_tile: y.depot_tile.into(),
                    lo: y.lo.into(),
                    hi: y.hi.into(),
                })
                .collect(),
        }
    }
}

#[must_use]
pub fn build_truck_lots_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: TRUCK_LOTS_OVERLAY_NAME.into(),
        artifact_path: TRUCK_LOTS_OVERLAY_REL_PATH.into(),
    }]
}

/// Written even with no lots, so a slot saved over does not keep the old ones.
pub fn write_truck_lots_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    lots: Query<(&TruckLot, &DepotYard)>,
    depots: Query<(&LogisticsOrderSite, &DepotYard), Without<TruckLot>>,
) {
    if !flush.0 {
        return;
    }
    let path = settings.bundle_dir.join(TRUCK_LOTS_OVERLAY_REL_PATH);
    if let Err(e) = write_ron_file(&path, &TruckLotsOverlaySnapshot::capture(lots.iter(), depots.iter())) {
        bevy::log::warn!(target: "save::lots", "write {}: {e}", path.display());
    }
}

/// Hand a loaded save's lots and yards to the yard owner, once per load. A save without the file
/// changes nothing.
pub fn read_truck_lots_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    mut queue: ResMut<SavedYardQueue>,
) {
    if !flag.0 {
        return;
    }
    // Yards of an earlier load that never found their depot must not land in this world.
    *queue = SavedYardQueue::default();
    let path = settings.bundle_dir.join(TRUCK_LOTS_OVERLAY_REL_PATH);
    match read_ron_file::<TruckLotsOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == TRUCK_LOTS_SCHEMA_V1 => *queue = snap.into_queue(),
        Ok(snap) => {
            bevy::log::warn!(target: "save::lots", "unknown version {} in {}", snap.schema_version, path.display());
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => bevy::log::warn!(target: "save::lots", "bad overlay {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::construction::site_staging::{restore_saved_yards_system, SiteStagingArea};
    use crate::economy::logistics::orders::OwnerId;

    type Box2 = ([i32; 2], [i32; 2]);
    const SMALL: Box2 = ([20, 30], [25, 33]);
    const GROWN: Box2 = ([20, 30], [25, 35]);
    const LOT: Box2 = ([40, 10], [44, 13]);
    const OTHER_LOT: Box2 = ([60, 10], [62, 12]);

    fn temp_bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("truck_lots_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn game(dir: &Path) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .init_resource::<SavedYardQueue>()
            .add_systems(
                Update,
                (write_truck_lots_overlay_on_save_flush, read_truck_lots_on_play_load, restore_saved_yards_system).chain(),
            );
        app
    }

    fn pad((lo, hi): Box2) -> (SiteStagingArea, DepotYard) {
        let plan = LotPlan { lo: lo.into(), hi: hi.into(), owner_slot: 0 };
        let yard = DepotYard::over(&plan.tiles()).expect("tiles");
        (SiteStagingArea { tiles: plan.tiles(), centre: (yard.lo + yard.hi) * 0.5 }, yard)
    }

    fn add_lot(app: &mut App, owner_slot: u8, tiles: Box2) {
        app.world_mut().spawn((TruckLot { owner_slot }, pad(tiles)));
    }

    fn add_depot(app: &mut App, yard: Box2) -> Entity {
        let site = LogisticsOrderSite {
            name: "HQ".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            position_m: Some([360.0, 424.0]),
        };
        app.world_mut().spawn((site, pad(yard))).id()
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
        app.update();
    }

    fn lots(app: &mut App) -> Vec<(u8, Box2)> {
        let world = app.world_mut();
        let mut q = world.query::<(&TruckLot, &DepotYard)>();
        let mut out: Vec<_> = q
            .iter(world)
            .map(|(l, y)| {
                let (lo, hi) = yard_box(y);
                (l.owner_slot, (lo.to_array(), hi.to_array()))
            })
            .collect();
        out.sort();
        out
    }

    #[test]
    fn lots_and_a_grown_yard_come_back_in_a_new_session() {
        let dir = temp_bundle("round");
        let mut a = game(&dir);
        add_lot(&mut a, 0, LOT);
        add_lot(&mut a, 2, OTHER_LOT);
        add_depot(&mut a, GROWN);
        save(&mut a);

        let mut b = game(&dir);
        add_lot(&mut b, 0, ([5, 5], [7, 7]));
        load(&mut b);
        assert_eq!(lots(&mut b), vec![(0, LOT), (2, OTHER_LOT)], "the old world's lot is gone");
        // The base is placed after the load, with a yard of its own choosing.
        let depot = add_depot(&mut b, SMALL);
        b.update();
        let (area, yard) = pad(GROWN);
        assert_eq!(b.world().get::<DepotYard>(depot), Some(&yard));
        assert_eq!(b.world().get::<SiteStagingArea>(depot), Some(&area));
        assert!(b.world().resource::<SavedYardQueue>().yards.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_load_leaves_one_copy_and_drops_later_changes() {
        let dir = temp_bundle("again");
        let mut app = game(&dir);
        add_lot(&mut app, 0, LOT);
        let depot = add_depot(&mut app, SMALL);
        save(&mut app);
        for _ in 0..2 {
            add_lot(&mut app, 0, OTHER_LOT);
            app.world_mut().entity_mut(depot).insert(pad(GROWN));
            app.update();
            assert_eq!(lots(&mut app).len(), 2, "live changes stay until the next load");
            load(&mut app);
            assert_eq!(lots(&mut app), vec![(0, LOT)]);
            assert_eq!(app.world().get::<DepotYard>(depot), Some(&pad(SMALL).1));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_without_the_file_changes_nothing() {
        let mut app = game(&temp_bundle("none"));
        add_lot(&mut app, 0, LOT);
        let depot = add_depot(&mut app, GROWN);
        load(&mut app);
        assert_eq!(lots(&mut app), vec![(0, LOT)]);
        assert_eq!(app.world().get::<DepotYard>(depot), Some(&pad(GROWN).1));
    }
}
