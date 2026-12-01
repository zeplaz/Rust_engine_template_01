//! R0 — `FactionRelationBook` save overlay.

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::relations::{
    DirectedRelation, EngagementPosture, FactionRelationBook, FACTION_RELATIONS_SCHEMA_V1,
};

pub const FACTION_RELATIONS_OVERLAY_NAME: &str = "faction_relations";
pub const FACTION_RELATIONS_OVERLAY_REL_PATH: &str = "overlays/faction_relations.ron";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactionRelationsOverlaySnapshot {
    pub schema_version: u32,
    pub pairs: Vec<FactionRelationPairSnap>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactionRelationPairSnap {
    pub from: u8,
    pub to: u8,
    pub posture: EngagementPosture,
    pub tension: f32,
    pub trust: f32,
    pub dependency: f32,
}

impl FactionRelationsOverlaySnapshot {
    #[must_use]
    pub fn capture(book: &FactionRelationBook) -> Self {
        let mut pairs: Vec<_> = book
            .iter_pairs()
            .map(|((from, to), r)| FactionRelationPairSnap {
                from,
                to,
                posture: r.posture,
                tension: r.tension,
                trust: r.trust,
                dependency: r.dependency,
            })
            .collect();
        pairs.sort_by(|x, y| (x.from, x.to).cmp(&(y.from, y.to)));
        Self {
            schema_version: book.schema_version.max(FACTION_RELATIONS_SCHEMA_V1),
            pairs,
        }
    }

    pub fn restore_into(&self, book: &mut FactionRelationBook) {
        book.clear();
        book.schema_version = self.schema_version.max(1);
        for p in &self.pairs {
            book.set_relation(
                p.from,
                p.to,
                DirectedRelation {
                    posture: p.posture,
                    tension: p.tension,
                    trust: p.trust,
                    dependency: p.dependency,
                },
            );
        }
    }
}

#[must_use]
pub fn build_faction_relations_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: FACTION_RELATIONS_OVERLAY_NAME.into(),
        artifact_path: FACTION_RELATIONS_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_faction_relations_ron(
    path: impl AsRef<Path>,
    snap: &FactionRelationsOverlaySnapshot,
) -> std::io::Result<()> {
    if let Some(parent) = path.as_ref().parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(snap, ron::ser::PrettyConfig::new())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

pub fn write_faction_relations_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    book: Res<FactionRelationBook>,
) {
    if !flush.0 {
        return;
    }
    let snap = FactionRelationsOverlaySnapshot::capture(&book);
    let path = settings.bundle_dir.join(FACTION_RELATIONS_OVERLAY_REL_PATH);
    if let Err(e) = write_faction_relations_ron(&path, &snap) {
        bevy::log::warn!(target: "save::relations", "write {}: {e}", path.display());
    }
}

pub fn try_hydrate_faction_relations_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut book: ResMut<FactionRelationBook>,
) {
    let Some(settings) = settings else {
        return;
    };
    let path = settings.bundle_dir.join(FACTION_RELATIONS_OVERLAY_REL_PATH);
    if !path.is_file() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(snap) = ron::from_str::<FactionRelationsOverlaySnapshot>(&text) else {
        bevy::log::warn!(target: "save::relations", "bad overlay {}", path.display());
        return;
    };
    snap.restore_into(&mut book);
}

#[must_use]
pub fn default_faction_relations_overlay_ref() -> OverlaySnapshotRef {
    build_faction_relations_overlay_refs()
        .into_iter()
        .next()
        .expect("one ref")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::relations::EngagementPosture;

    #[test]
    fn relations_overlay_roundtrip() {
        let mut book = FactionRelationBook::empty();
        book.set_posture(0, 2, EngagementPosture::DefendZone);
        book.set_posture(2, 1, EngagementPosture::Contest);
        let snap = FactionRelationsOverlaySnapshot::capture(&book);
        let text = ron::ser::to_string(&snap).expect("ser");
        let back: FactionRelationsOverlaySnapshot = ron::from_str(&text).expect("de");
        let mut restored = FactionRelationBook::empty();
        back.restore_into(&mut restored);
        assert!(restored.friendly(0, 2));
        assert!(restored.hostile_pair(2, 1));
        assert!(!restored.hostile_pair(0, 1));
    }
}
