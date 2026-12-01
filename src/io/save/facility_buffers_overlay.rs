//! Play save P3 — facility input/output buffer overlay (Wave S).

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::resource_flow::ResourceFlowNode;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::ConstructionSite;

pub const FACILITY_BUFFERS_OVERLAY_NAME: &str = "facility_buffers";
pub const FACILITY_BUFFERS_OVERLAY_REL_PATH: &str = "overlays/facility_buffers.ron";
pub const FACILITY_BUFFERS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FacilityBuffersOverlaySnapshot {
    pub schema_version: u32,
    pub rows: Vec<SavedFacilityBuffers>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedFacilityBuffers {
    pub site_id: u64,
    pub buffers: BTreeMap<String, f32>,
}

impl FacilityBuffersOverlaySnapshot {
    #[must_use]
    pub fn capture(q: &Query<(&ConstructionSite, &ResourceFlowNode)>) -> Self {
        let mut rows: Vec<_> = q
            .iter()
            .map(|(site, node)| SavedFacilityBuffers {
                site_id: site.site_id,
                buffers: node.buffer_by_tag.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            })
            .collect();
        rows.sort_by_key(|r| r.site_id);
        Self {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows,
        }
    }
}

#[must_use]
pub fn build_facility_buffers_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: FACILITY_BUFFERS_OVERLAY_NAME.into(),
        artifact_path: FACILITY_BUFFERS_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_facility_buffers_ron(
    path: impl AsRef<Path>,
    snap: &FacilityBuffersOverlaySnapshot,
) -> std::io::Result<()> {
    if let Some(parent) = path.as_ref().parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(snap, ron::ser::PrettyConfig::new())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

pub fn write_facility_buffers_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    q: Query<(&ConstructionSite, &ResourceFlowNode)>,
) {
    if !flush.0 {
        return;
    }
    let snap = FacilityBuffersOverlaySnapshot::capture(&q);
    let path = settings.bundle_dir.join(FACILITY_BUFFERS_OVERLAY_REL_PATH);
    if let Err(e) = write_facility_buffers_ron(&path, &snap) {
        bevy::log::warn!(target: "save::buffers", "write {}: {e}", path.display());
    }
}

#[derive(Resource, Debug, Default)]
pub struct FacilityBuffersHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
}

pub fn try_hydrate_facility_buffers_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<FacilityBuffersHydrateState>,
    mut q: Query<(&ConstructionSite, &mut ResourceFlowNode)>,
) {
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        return;
    }
    state.last_bundle_dir = Some(bundle.clone());
    state.hydrate_attempted = true;
    state.hydrated = false;
    let path = bundle.join(FACILITY_BUFFERS_OVERLAY_REL_PATH);
    if !path.is_file() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(snap) = ron::from_str::<FacilityBuffersOverlaySnapshot>(&text) else {
        bevy::log::warn!(target: "save::buffers", "bad overlay {}", path.display());
        return;
    };
    if snap.rows.is_empty() {
        state.hydrated = true;
        return;
    }
    let mut applied = 0usize;
    for (site, mut node) in &mut q {
        if let Some(row) = snap.rows.iter().find(|r| r.site_id == site.site_id) {
            node.buffer_by_tag = row.buffers.iter().map(|(k, v)| (k.clone(), *v)).collect();
            applied = applied.saturating_add(1);
        }
    }
    if applied == 0 {
        // Construction sites may not have committed yet this frame — retry next tick.
        state.hydrate_attempted = false;
        state.last_bundle_dir = None;
        return;
    }
    state.hydrated = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_snapshot_serializes() {
        let snap = FacilityBuffersOverlaySnapshot {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows: Vec::new(),
        };
        let text = ron::to_string(&snap).expect("ron");
        let back: FacilityBuffersOverlaySnapshot = ron::from_str(&text).expect("parse");
        assert_eq!(back.rows.len(), 0);
    }
}
