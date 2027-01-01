//! Play save — what players changed on the street lamps, and burnt-out residue.
//!
//! Version 1 knew roads by edge number only and lit every road along its length. A road painted in
//! such a save is read as lit along its length, so it looks as the player left it.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::{ConstructionAction, ConstructionHistory};
use crate::infrastructure::road_lamps::{HandLamp, RoadLampCoverage};
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::render::pixel_world::street_lamps::{StreetLampPaintBook, StreetLampResidualBook, StreetLampRunPaint};

pub const STREET_LAMPS_OVERLAY_NAME: &str = "street_lamps";
pub const STREET_LAMPS_OVERLAY_REL_PATH: &str = "overlays/street_lamps.ron";
pub const STREET_LAMPS_SCHEMA_V2: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StreetLampsOverlaySnapshot {
    pub schema_version: u32,
    pub paint: Vec<SavedStreetLampPaint>,
    pub burnt: Vec<u64>,
    /// Lamps the player put up.
    #[serde(default)]
    pub hand: Vec<HandLamp>,
    /// Where the player took one away (tile XY).
    #[serde(default)]
    pub cleared: Vec<[f32; 2]>,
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
    #[serde(default)]
    pub coverage: Option<RoadLampCoverage>,
    /// Tiles at its two ends; `edge` is only for rows without them.
    #[serde(default)]
    pub ends: Option<([i32; 2], [i32; 2])>,
    /// Stays lit in a shortage.
    #[serde(default)]
    pub protected: bool,
}

impl SavedStreetLampPaint {
    fn of(edge: u64, row: &StreetLampRunPaint) -> Self {
        Self {
            edge,
            style: row.style.clone(),
            removed: row.removed,
            punched: row.punched.clone(),
            spacing_m: row.spacing_m,
            on_from_night: row.on_from_night,
            hours: row.hours,
            coverage: row.coverage,
            ends: row.ends.map(|(a, b)| (a.to_array(), b.to_array())),
            protected: row.protected,
        }
    }

    fn row(&self, version: u32) -> StreetLampRunPaint {
        let painted = self.style.is_some()
            || !self.punched.is_empty()
            || self.spacing_m.is_some()
            || self.on_from_night.is_some()
            || self.hours.is_some();
        let lit_whole = version < STREET_LAMPS_SCHEMA_V2 && painted;
        StreetLampRunPaint {
            style: self.style.clone(),
            removed: self.removed,
            punched: self.punched.clone(),
            spacing_m: self.spacing_m,
            on_from_night: self.on_from_night,
            hours: self.hours,
            coverage: self.coverage.or(lit_whole.then_some(RoadLampCoverage::Full)),
            ends: self.ends.map(|(a, b)| (IVec2::from_array(a), IVec2::from_array(b))),
            protected: self.protected,
        }
    }
}

impl StreetLampsOverlaySnapshot {
    #[must_use]
    pub fn capture(paint: &StreetLampPaintBook, residual: &StreetLampResidualBook) -> Self {
        let mut rows: Vec<_> = paint
            .by_edge
            .iter()
            .map(|(edge, row)| SavedStreetLampPaint::of(*edge, row))
            .chain(paint.waiting.iter().map(|row| SavedStreetLampPaint::of(u64::MAX, row)))
            .collect();
        rows.sort_by_key(|r| (r.edge, r.ends));
        let mut burnt: Vec<u64> = residual.burnt.iter().filter(|(_, on)| **on).map(|(e, _)| *e).collect();
        burnt.sort_unstable();
        Self {
            schema_version: STREET_LAMPS_SCHEMA_V2,
            paint: rows,
            burnt,
            hand: paint.hand.clone(),
            cleared: paint.cleared.iter().map(Vec2::to_array).collect(),
        }
    }

    pub fn apply(&self, paint: &mut StreetLampPaintBook, residual: &mut StreetLampResidualBook) {
        paint.by_edge.clear();
        paint.waiting.clear();
        for saved in &self.paint {
            let row = saved.row(self.schema_version);
            // A row that knows its road finds it among the loaded ones.
            if row.ends.is_some() {
                paint.waiting.push(row);
            } else {
                paint.by_edge.insert(saved.edge, row);
            }
        }
        paint.hand.clone_from(&self.hand);
        paint.cleared = self.cleared.iter().copied().map(Vec2::from_array).collect();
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
    crate::io::save::write_ron_file(path, snap)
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
    history: Option<ResMut<ConstructionHistory>>,
) {
    if !flag.0 {
        return;
    }
    // Lamp steps of the last game mean nothing in this one.
    if let Some(mut history) = history {
        let other = |a: &ConstructionAction| !matches!(a, ConstructionAction::Lamps(_));
        history.undo_stack.retain(other);
        history.redo_stack.retain(other);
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

    #[test]
    fn a_lamp_taken_away_and_a_chosen_road_are_the_same_after_a_load() {
        use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId, TransportEdgeMeta};
        let ends = (IVec2::new(0, 3), IVec2::new(8, 3));
        let chosen = StreetLampRunPaint { coverage: Some(RoadLampCoverage::Full), ends: Some(ends), protected: true, ..default() };
        let mut paint = StreetLampPaintBook::default();
        paint.by_edge.insert(4, chosen.clone());
        paint.cleared.push(Vec2::new(2.5, 3.5));
        paint.hand.push(HandLamp { at: [5.5, 3.5], right: true });
        let text = ron::ser::to_string(&StreetLampsOverlaySnapshot::capture(&paint, &StreetLampResidualBook::default())).unwrap();
        let mut loaded = StreetLampPaintBook::default();
        ron::from_str::<StreetLampsOverlaySnapshot>(&text).unwrap().apply(&mut loaded, &mut StreetLampResidualBook::default());
        assert_eq!((&loaded.cleared, &loaded.hand), (&paint.cleared, &paint.hand));
        // The road has another number now.
        let mut roads = TransportEdgeDirectory::default();
        let meta = TransportEdgeMeta { head_key: "t0_3".into(), tail_key: "t8_3".into(), ..default() };
        roads.by_edge.insert(TransportEdgeId(9), meta);
        assert!(loaded.follow_roads(&roads));
        assert_eq!(loaded.by_edge.get(&9), Some(&chosen));
        assert!(loaded.waiting.is_empty() && loaded.by_edge.len() == 1);
    }

    #[test]
    fn a_road_painted_in_an_old_save_stays_lit_along_its_length() {
        let text = "(schema_version:1,paint:[\
            (edge:4,style:Some(\"motorway\"),removed:false,punched:[],spacing_m:None,on_from_night:None,hours:None),\
            (edge:5,style:None,removed:true,punched:[],spacing_m:None,on_from_night:None,hours:None)],burnt:[])";
        let mut paint = StreetLampPaintBook::default();
        ron::from_str::<StreetLampsOverlaySnapshot>(text).unwrap().apply(&mut paint, &mut StreetLampResidualBook::default());
        assert_eq!(paint.by_edge[&4].coverage, Some(RoadLampCoverage::Full));
        assert_eq!((paint.by_edge[&5].coverage, paint.by_edge[&5].removed), (None, true));
    }
}
