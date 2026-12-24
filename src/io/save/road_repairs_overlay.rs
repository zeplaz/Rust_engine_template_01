//! Play save: damage of the roads and the repairs ordered for them. The owners put it back
//! (`road_condition` lays the damage on the loaded roads, `road_repair` bills its jobs again with
//! what had been delivered); this file reads and writes. Without the file every road is sound.

use std::io::ErrorKind;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::corridor_works::road_repair::{RoadRepairJob, RoadRepairQueue};
use crate::construction::corridor_works::CorridorWorksBook;
use crate::economy::logistics::road_condition::{RoadConditionBook, RoadMendQueue, SavedRoadDamage};
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};
use crate::systems::transport::TransportEdgeDirectory;

const ROAD_REPAIRS_OVERLAY_REL_PATH: &str = "overlays/road_repairs.ron";
const ROAD_REPAIRS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct RoadRepairsOverlaySnapshot {
    schema_version: u32,
    damage: Vec<SavedRoadDamage>,
    repairs: Vec<RoadRepairJob>,
}

#[must_use]
pub fn build_road_repairs_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: "road_repairs".into(),
        artifact_path: ROAD_REPAIRS_OVERLAY_REL_PATH.into(),
    }]
}

/// Written even when empty, so a slot saved over does not keep the old rows.
pub fn write_road_repairs_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    directory: Option<Res<TransportEdgeDirectory>>,
    condition: Option<Res<RoadConditionBook>>,
    repairs: Option<Res<RoadRepairQueue>>,
    works: Option<Res<CorridorWorksBook>>,
) {
    if !flush.0 {
        return;
    }
    let (Some(directory), Some(condition), Some(repairs), Some(works)) = (directory, condition, repairs, works) else {
        return;
    };
    let snap = RoadRepairsOverlaySnapshot {
        schema_version: ROAD_REPAIRS_SCHEMA_V1,
        damage: condition.to_save(&directory),
        repairs: repairs.to_save(&works),
    };
    let path = settings.bundle_dir.join(ROAD_REPAIRS_OVERLAY_REL_PATH);
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::roads", "write {}: {e}", path.display());
    }
}

fn read_road_repairs_overlay(bundle_dir: &Path) -> Option<RoadRepairsOverlaySnapshot> {
    let path = bundle_dir.join(ROAD_REPAIRS_OVERLAY_REL_PATH);
    match read_ron_file::<RoadRepairsOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == ROAD_REPAIRS_SCHEMA_V1 => Some(snap),
        Ok(snap) => {
            bevy::log::warn!(target: "save::roads", "{}: unknown version {}", path.display(), snap.schema_version);
            None
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => {
            bevy::log::warn!(target: "save::roads", "bad overlay {}: {e}", path.display());
            None
        }
    }
}

/// Hands both owners their saved rows once per successful play load. The replaced world's rows go
/// either way: its edge ids and tiles mean other roads now.
pub fn restore_road_repairs_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    condition: Option<ResMut<RoadConditionBook>>,
    repairs: Option<ResMut<RoadRepairQueue>>,
    mends: Option<ResMut<RoadMendQueue>>,
) {
    if !flag.0 {
        return;
    }
    let saved = read_road_repairs_overlay(&settings.bundle_dir).unwrap_or_default();
    if let Some(mut condition) = condition {
        condition.restore(saved.damage);
    }
    if let Some(mut repairs) = repairs {
        repairs.restore(saved.repairs);
    }
    if let Some(mut mends) = mends {
        mends.mends.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_works::road_repair::RepairSpan;
    use crate::construction::corridor_works::WorksMaterial;
    use crate::economy::logistics::road_condition::RoadCondition;
    use crate::systems::transport::{TransportEdgeId, TransportEdgeMeta};

    #[test]
    fn road_damage_and_an_open_repair_come_back_from_a_save() {
        let dir = std::env::temp_dir().join(format!("road_repairs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut directory = TransportEdgeDirectory::default();
        directory.by_edge.insert(
            TransportEdgeId(4),
            TransportEdgeMeta { profile: "road".into(), head_key: "t1_1".into(), tail_key: "t9_1".into(), ..Default::default() },
        );
        let mut condition = RoadConditionBook::default();
        condition.by_edge.insert(4, RoadCondition { profile: "road".into(), mud_mul: 1.0, damage: 0.9 });
        let span = RepairSpan { a: [1, 1], b: [9, 1], damage: 0.9 };
        let job = RoadRepairJob {
            works_id: 1 << 30,
            owner_slot: 0,
            at: span,
            spans: vec![span],
            priced: true,
            bank: Vec2::new(0.5, 1.5),
            other_bank: Some(Vec2::new(17.5, 1.5)),
            bill: vec![WorksMaterial { cargo: "Gravel".into(), needed: 70.0, delivered: 30.0 }],
            mended: false,
            closing: false,
        };
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .insert_resource(directory)
            .insert_resource(condition)
            .insert_resource(RoadRepairQueue { jobs: vec![job.clone()] })
            .init_resource::<RoadMendQueue>()
            .init_resource::<CorridorWorksBook>()
            .add_systems(Update, (write_road_repairs_overlay_on_save_flush, restore_road_repairs_on_play_load).chain());
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;

        app.world_mut().resource_mut::<RoadRepairQueue>().jobs.clear();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        assert_eq!(app.world().resource::<RoadRepairQueue>().jobs, [job]);
        let condition = app.world().resource::<RoadConditionBook>();
        assert!(!condition.settled() && condition.by_edge.is_empty(), "laid on by the next publish");
        assert_eq!(condition.to_save(app.world().resource::<TransportEdgeDirectory>())[0].damage, 0.9);
        let _ = std::fs::remove_dir_all(dir);
    }
}
