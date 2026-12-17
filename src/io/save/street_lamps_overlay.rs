//! Play save — street-lamp paint and burnt-out residue. Presentation only.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::io::save::manifest::OverlaySnapshotRef;
use crate::render::pixel_world::street_lamps::{StreetLampPaintBook, StreetLampResidualBook, StreetLampRunPaint};

pub const STREET_LAMPS_OVERLAY_NAME: &str = "street_lamps";
pub const STREET_LAMPS_OVERLAY_REL_PATH: &str = "overlays/street_lamps.ron";
pub const STREET_LAMPS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StreetLampsOverlaySnapshot {
    pub schema_version: u32,
    pub paint: Vec<SavedStreetLampPaint>,
    pub burnt: Vec<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedStreetLampPaint {
    pub edge: u64,
    pub style: Option<String>,
    pub removed: bool,
    pub punched: Vec<u16>,
    pub spacing_m: Option<f32>,
    pub on_from_night: Option<f32>,
    pub hours: Option<(u8, u8)>,
}

impl StreetLampsOverlaySnapshot {
    #[must_use]
    pub fn capture(paint: &StreetLampPaintBook, residual: &StreetLampResidualBook) -> Self {
        let mut rows: Vec<_> = paint
            .by_edge
            .iter()
            .map(|(edge, row)| SavedStreetLampPaint {
                edge: *edge,
                style: row.style.clone(),
                removed: row.removed,
                punched: row.punched.clone(),
                spacing_m: row.spacing_m,
                on_from_night: row.on_from_night,
                hours: row.hours,
            })
            .collect();
        rows.sort_by_key(|r| r.edge);
        let mut burnt: Vec<u64> = residual.burnt.iter().filter(|(_, on)| **on).map(|(e, _)| *e).collect();
        burnt.sort_unstable();
        Self { schema_version: STREET_LAMPS_SCHEMA_V1, paint: rows, burnt }
    }

    pub fn apply(&self, paint: &mut StreetLampPaintBook, residual: &mut StreetLampResidualBook) {
        paint.by_edge.clear();
        for row in &self.paint {
            paint.by_edge.insert(
                row.edge,
                StreetLampRunPaint {
                    style: row.style.clone(),
                    removed: row.removed,
                    punched: row.punched.clone(),
                    spacing_m: row.spacing_m,
                    on_from_night: row.on_from_night,
                    hours: row.hours,
                },
            );
        }
        paint.revision = paint.revision.wrapping_add(1);
        residual.burnt = self.burnt.iter().copied().map(|e| (e, true)).collect::<BTreeMap<_, _>>().into_iter().collect();
        residual.revision = residual.revision.wrapping_add(1);
    }
}

#[must_use]
pub fn build_street_lamps_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: STREET_LAMPS_OVERLAY_NAME.into(),
        artifact_path: STREET_LAMPS_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_street_lamps_ron(path: impl AsRef<Path>, snap: &StreetLampsOverlaySnapshot) -> std::io::Result<()> {
    if let Some(parent) = path.as_ref().parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(snap, ron::ser::PrettyConfig::new())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

pub fn write_street_lamps_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    paint: Option<Res<StreetLampPaintBook>>,
    residual: Option<Res<StreetLampResidualBook>>,
) {
    if !flush.0 {
        return;
    }
    let (Some(paint), Some(residual)) = (paint, residual) else {
        return;
    };
    let snap = StreetLampsOverlaySnapshot::capture(&paint, &residual);
    let path = settings.bundle_dir.join(STREET_LAMPS_OVERLAY_REL_PATH);
    if let Err(e) = write_street_lamps_ron(&path, &snap) {
        bevy::log::warn!(target: "save::lamps", "write {}: {e}", path.display());
    }
}

#[derive(Resource, Debug, Default)]
pub struct StreetLampsHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
}

pub fn try_hydrate_street_lamps_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<StreetLampsHydrateState>,
    paint: Option<ResMut<StreetLampPaintBook>>,
    residual: Option<ResMut<StreetLampResidualBook>>,
) {
    let Some(settings) = settings else {
        return;
    };
    let (Some(mut paint), Some(mut residual)) = (paint, residual) else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        return;
    }
    state.last_bundle_dir = Some(bundle.clone());
    state.hydrate_attempted = true;
    state.hydrated = false;
    let path = bundle.join(STREET_LAMPS_OVERLAY_REL_PATH);
    if !path.is_file() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(snap) = ron::from_str::<StreetLampsOverlaySnapshot>(&text) else {
        bevy::log::warn!(target: "save::lamps", "bad overlay {}", path.display());
        return;
    };
    snap.apply(&mut paint, &mut residual);
    state.hydrated = true;
}

pub fn clear_street_lamp_books_on_hydrate_reset(
    flag: Res<crate::io::save::PlayHydrateResetRequested>,
    mut state: ResMut<StreetLampsHydrateState>,
    paint: Option<ResMut<StreetLampPaintBook>>,
    residual: Option<ResMut<StreetLampResidualBook>>,
) {
    if !flag.0 {
        return;
    }
    *state = StreetLampsHydrateState::default();
    if let Some(mut paint) = paint {
        *paint = StreetLampPaintBook::default();
    }
    if let Some(mut residual) = residual {
        *residual = StreetLampResidualBook::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_and_residue_roundtrip() {
        let mut paint = StreetLampPaintBook::default();
        paint.by_edge.insert(
            4,
            StreetLampRunPaint { style: Some("motorway".into()), removed: false, punched: vec![1], hours: Some((18, 6)), ..default() },
        );
        let mut residual = StreetLampResidualBook::default();
        residual.burnt.insert(4, true);
        let snap = StreetLampsOverlaySnapshot::capture(&paint, &residual);
        let text = ron::ser::to_string(&snap).unwrap();
        let loaded: StreetLampsOverlaySnapshot = ron::from_str(&text).unwrap();
        let mut paint2 = StreetLampPaintBook::default();
        let mut residual2 = StreetLampResidualBook::default();
        loaded.apply(&mut paint2, &mut residual2);
        assert_eq!(paint2.by_edge.get(&4).and_then(|p| p.style.as_deref()), Some("motorway"));
        assert_eq!(residual2.burnt.get(&4), Some(&true));
    }
}
