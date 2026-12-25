//! Play save: ground jobs and their progress. The owner (`construction::way_in::ground_jobs`) holds
//! the rows; this file reads and writes them. Without the file there are no jobs.

use std::io::ErrorKind;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::way_in::ground_jobs::GroundJobBook;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested, WorldSaveBundleSettings};

const GROUND_JOBS_OVERLAY_REL_PATH: &str = "overlays/ground_jobs.ron";
const GROUND_JOBS_SCHEMA_V1: u32 = 1;

#[derive(Serialize, Deserialize)]
struct GroundJobsOverlaySnapshot {
    schema_version: u32,
    book: GroundJobBook,
}

#[must_use]
pub fn build_ground_jobs_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: "ground_jobs".into(),
        artifact_path: GROUND_JOBS_OVERLAY_REL_PATH.into(),
    }]
}

fn write_overlay(bundle_dir: &Path, book: &GroundJobBook) {
    let path = bundle_dir.join(GROUND_JOBS_OVERLAY_REL_PATH);
    let snap = GroundJobsOverlaySnapshot { schema_version: GROUND_JOBS_SCHEMA_V1, book: book.clone() };
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::ground_jobs", "write {}: {e}", path.display());
    }
}

fn read_overlay(bundle_dir: &Path) -> Option<GroundJobBook> {
    let path = bundle_dir.join(GROUND_JOBS_OVERLAY_REL_PATH);
    match read_ron_file::<GroundJobsOverlaySnapshot>(&path) {
        Ok(snap) if snap.schema_version == GROUND_JOBS_SCHEMA_V1 => Some(snap.book),
        Ok(snap) => {
            bevy::log::warn!(target: "save::ground_jobs", "{}: unknown version {}", path.display(), snap.schema_version);
            None
        }
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => {
            bevy::log::warn!(target: "save::ground_jobs", "bad overlay {}: {e}", path.display());
            None
        }
    }
}

/// Written even with no jobs, so a slot saved over does not keep the old ones.
pub fn write_ground_jobs_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    book: Option<Res<GroundJobBook>>,
) {
    if !flush.0 {
        return;
    }
    if let Some(book) = book {
        write_overlay(&settings.bundle_dir, &book);
    }
}

/// Once per play load. The replaced world's jobs go either way.
pub fn restore_ground_jobs_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    book: Option<ResMut<GroundJobBook>>,
) {
    if !flag.0 {
        return;
    }
    if let Some(mut book) = book {
        book.restore(read_overlay(&settings.bundle_dir).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_come_back_and_a_save_without_the_file_has_none() {
        let dir = std::env::temp_dir().join(format!("ground_jobs_overlay_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read_overlay(&dir).is_none(), "older save");
        let mut book = GroundJobBook::default();
        book.manual_depots.insert(3);
        write_overlay(&dir, &book);
        assert_eq!(read_overlay(&dir), Some(book));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
