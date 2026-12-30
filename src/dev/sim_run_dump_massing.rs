//! Voxel / massing **presentation** dump series (counts only, no verdicts).
//!
//! Plan: `plan_voxel_massing_presentation_v1.md` · `plan_ref_books_upgrade_v3.md` D0.
//! Reads [`ConstructionVisualRequests::massing_columns`] RO — never writes visual authority.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::construction::{ConstructionVisualRequests, StudioMassingOverride};
use crate::gui::WorldPresentationMode;
use crate::render::pixel_world::PixelWorldCameraFrame;

#[derive(Clone, Copy, Debug, Default)]
struct Series {
    first: Option<f64>,
    last: f64,
    min: f64,
    max: f64,
}

impl Series {
    fn push(&mut self, v: f64) {
        if self.first.is_none() {
            self.first = Some(v);
            self.min = v;
            self.max = v;
        }
        self.last = v;
        self.min = self.min.min(v);
        self.max = self.max.max(v);
    }

    fn json(&self) -> Value {
        json!({
            "first": self.first.unwrap_or(0.0),
            "last": self.last,
            "min": self.min,
            "max": self.max,
        })
    }
}

/// Run-over-run massing / presentation counters (sole writer: [`sample_presentation_series`]).
#[derive(Resource, Debug, Default)]
pub struct PresentationDumpSeries {
    pub samples: u64,
    pub kind: String,
    pub pixel_world_active: bool,
    pub pixel_px_per_tile: f32,
    series: BTreeMap<&'static str, Series>,
}

fn track(s: &mut PresentationDumpSeries, key: &'static str, v: f64) {
    s.series.entry(key).or_default().push(v);
}

fn column_counts(columns: &[crate::construction::VoxelColumnRequest]) -> (usize, u64, u64) {
    (
        columns.len(),
        columns
            .iter()
            .map(|c| u64::from(c.floors))
            .max()
            .unwrap_or(0),
        columns.iter().map(|c| u64::from(c.floors)).sum(),
    )
}

pub fn sample_presentation_series(
    mut s: ResMut<PresentationDumpSeries>,
    requests: Option<Res<ConstructionVisualRequests>>,
    studio: Option<Res<StudioMassingOverride>>,
    mode: Option<Res<WorldPresentationMode>>,
    pixel: Option<Res<PixelWorldCameraFrame>>,
    measure: Option<Res<crate::render::pixel_world::PixelWorldMeasure>>,
) {
    if !super::sim_run_dump::sim_dump_enabled(None) {
        return;
    }
    s.samples = s.samples.saturating_add(1);
    s.kind = mode
        .as_ref()
        .map(|m| format!("{:?}", m.kind))
        .unwrap_or_else(|| "Unknown".into());
    let pixel_world_active = pixel.as_ref().is_some_and(|p| p.active);
    s.pixel_world_active = pixel_world_active;
    s.pixel_px_per_tile = pixel.as_ref().map(|p| p.px_per_tile).unwrap_or(0.0);

    let (cols, floors_max, floors_sum) = requests
        .as_ref()
        .map_or((0, 0, 0), |req| column_counts(&req.massing_columns));
    let footprint_tiles = requests.as_ref().map_or(0, |req| req.footprint_tiles.len());
    // The display request is LOD-adjusted. Record the loaded reference separately,
    // so a wide overview cannot be mistaken for lost authored storeys.
    let (source_cols, source_max, source_sum) = studio
        .as_ref()
        .and_then(|st| st.columns.as_deref())
        .map_or((0, 0, 0), column_counts);
    track(&mut s, "massing_source_columns", source_cols as f64);
    track(&mut s, "massing_source_floors_max", source_max as f64);
    track(&mut s, "massing_source_floors_sum", source_sum as f64);
    track(&mut s, "massing_columns", cols as f64);
    track(&mut s, "massing_floors_max", floors_max as f64);
    track(&mut s, "massing_floors_sum", floors_sum as f64);
    track(&mut s, "massing_footprint_tiles", footprint_tiles as f64);
    track(
        &mut s,
        "massing_studio_override",
        if studio.as_ref().is_some_and(|st| st.is_active()) {
            1.0
        } else {
            0.0
        },
    );
    track(
        &mut s,
        "voxel_pixel_world_active",
        if pixel_world_active { 1.0 } else { 0.0 },
    );
    if let Some(measure) = measure.as_ref().filter(|m| m.studio_packages_measured > 0) {
        track(&mut s, "studio_shell_height_m", f64::from(measure.studio_shell_height_m));
        track(&mut s, "studio_shell_vertices", f64::from(measure.studio_shell_vertices));
        track(&mut s, "studio_equipment_height_m", f64::from(measure.studio_equipment_height_m));
        track(&mut s, "studio_equipment_vertices", f64::from(measure.studio_equipment_vertices));
        track(&mut s, "studio_packages_measured", f64::from(measure.studio_packages_measured));
        track(&mut s, "studio_mesh_ms", f64::from(measure.studio_mesh_ms));
    }
}

/// `presentation` block of the dump (`samples: 0` when the collector never ran).
#[must_use]
pub fn presentation_json(s: Option<&PresentationDumpSeries>) -> Value {
    let Some(s) = s else {
        return json!({ "samples": 0 });
    };
    let samples = s.samples;
    let kind = s.kind.clone();
    let pixel_world_active = s.pixel_world_active;
    let pixel_px_per_tile = s.pixel_px_per_tile;
    let series: Vec<(&'static str, Value)> = s.series.iter().map(|(k, v)| (*k, v.json())).collect();
    let mut out = serde_json::Map::new();
    out.insert("samples".into(), json!(samples));
    out.insert("kind".into(), json!(kind));
    out.insert("pixel_world_active".into(), json!(pixel_world_active));
    out.insert("pixel_px_per_tile".into(), json!(pixel_px_per_tile));
    for (k, v) in series {
        out.insert(k.into(), v);
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_reference_counts_keep_storeys_before_display_lod() {
        let cols = [3, 1].map(|floors| crate::construction::VoxelColumnRequest {
            tile: IVec2::ZERO,
            floors,
            color_kind: crate::construction::FootprintTileColorKind::Valid,
            weight: 1.0,
        });
        assert_eq!(column_counts(&cols), (2, 3, 4));
        assert_eq!(column_counts(&[]), (0, 0, 0));
    }

    #[test]
    fn presentation_block_has_no_green_verdict() {
        let mut s = PresentationDumpSeries::default();
        s.samples = 1;
        s.kind = "PixelWorld3D".into();
        track(&mut s, "massing_columns", 2.0);
        let v = presentation_json(Some(&s));
        assert_eq!(v["samples"], 1);
        assert_eq!(v["massing_columns"]["last"], 2.0);
        assert!(v.get("green").is_none());
    }
}

pub struct PresentationDumpPlugin;

impl Plugin for PresentationDumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PresentationDumpSeries>()
            .add_systems(Last, sample_presentation_series);
    }
}
