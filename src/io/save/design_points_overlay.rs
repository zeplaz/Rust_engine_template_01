//! Design points, doctrine, aspects, unit counts and retools of every faction.
//! They are keyed by faction slot and design id, so nothing has to be bound to an entity on load.
use std::io::ErrorKind;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::manifest::OverlaySnapshotRef;
use super::{
    read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested,
    WorldSaveBundleSettings,
};
use crate::research::{DesignPointBook, EngineeringCommandQueue};

const PATH: &str = "overlays/design_points.ron";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    schema_version: u32,
    #[serde(default)]
    book: DesignPointBook,
}

pub(super) fn overlay_ref() -> OverlaySnapshotRef {
    OverlaySnapshotRef {
        overlay_name: "design_points".into(),
        artifact_path: PATH.into(),
    }
}

pub(super) fn write_on_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    book: Option<Res<DesignPointBook>>,
) {
    if !flush.0 {
        return;
    }
    let Some(book) = book else {
        return;
    };
    let snap = Snapshot {
        schema_version: VERSION,
        book: book.clone(),
    };
    let path = settings.bundle_dir.join(PATH);
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::research", "write {}: {e}", path.display());
    }
}

pub(super) fn restore_on_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    book: Option<ResMut<DesignPointBook>>,
    queue: Option<ResMut<EngineeringCommandQueue>>,
) {
    if !flag.0 {
        return;
    }
    // Orders given in the world just left must not change the loaded one.
    if let Some(mut queue) = queue {
        queue.cmds.clear();
    }
    let Some(mut book) = book else {
        return;
    };
    // A save made before this overlay has no file: start from an empty book rather than keep the
    // designs of the world just left.
    let path = settings.bundle_dir.join(PATH);
    *book = match read_ron_file::<Snapshot>(&path) {
        Ok(snap) if snap.schema_version == VERSION => snap.book.checked_after_load(),
        Ok(snap) => {
            bevy::log::warn!(target: "save::research", "{}: unknown version {}", path.display(), snap.schema_version);
            DesignPointBook::default()
        }
        Err(e) if e.kind() == ErrorKind::NotFound => DesignPointBook::default(),
        Err(e) => {
            bevy::log::warn!(target: "save::research", "read {}: {e}", path.display());
            DesignPointBook::default()
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::{EngineeringAspect, EngineeringCmd, EngineeringStream, ProductionDoctrine};
    use bevy::ecs::system::RunSystemOnce;

    const BODY: &str = "mfg_missile_body_v1";

    #[test]
    fn design_points_overlay_round_trips_and_an_older_save_starts_empty() {
        let dir = std::env::temp_dir().join(format!("design_points_{}", std::process::id()));
        let military = EngineeringStream::Military;
        let mut saved = DesignPointBook::default();
        saved.set_doctrine(1, BODY, military, ProductionDoctrine::Iterate);
        saved.earn_dp(1, military, 20.0);
        assert!(saved.spend_aspect(1, BODY, military, EngineeringAspect::Quality, 2));
        saved.record_output(1, BODY, military, 7, 3.25);

        let mut world = World::new();
        world.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.clone() });
        world.insert_resource(SaveFlushRequested(true));
        world.insert_resource(PlayHydrateResetRequested(true));
        world.insert_resource(saved.clone());
        world.init_resource::<EngineeringCommandQueue>();
        world.run_system_once(write_on_flush).unwrap();

        // The world played before the load: another doctrine, and an order still waiting.
        let mut other = DesignPointBook::default();
        other.set_doctrine(0, BODY, military, ProductionDoctrine::Prototype);
        world.insert_resource(other);
        world.resource_mut::<EngineeringCommandQueue>().push(EngineeringCmd::FieldFeedback {
            faction_slot: 0,
            design_id: BODY.into(),
            stream: military,
        });
        world.run_system_once(restore_on_load).unwrap();
        let book = world.resource::<DesignPointBook>();
        assert_eq!(format!("{book:?}"), format!("{saved:?}"));
        assert_eq!(book.faction(1).unwrap().designs[BODY].retool_ticks_remaining, 20);
        assert!(world.resource::<EngineeringCommandQueue>().cmds.is_empty());

        // An older save in the same folder has no overlay.
        std::fs::remove_file(dir.join(PATH)).unwrap();
        world.run_system_once(restore_on_load).unwrap();
        assert!(world.resource::<DesignPointBook>().by_faction.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn design_points_missing_or_damaged_figures_take_safe_values() {
        let text = r#"(schema_version: 1, book: (by_faction: {
            1: (designs: {"line": (doctrine: Iterate, failure_bias_01: NaN)}),
        }))"#;
        let snap: Snapshot = ron::from_str(text).unwrap();
        let book = snap.book.checked_after_load();
        let d = &book.faction(1).unwrap().designs["line"];
        assert_eq!((d.design_id.as_str(), d.scale_lines), ("line", 1));
        assert_eq!(d.failure_bias_01, 0.15);
        assert!(book.recipe_for(1, "line").throughput_mul > 0.0);
    }
}
