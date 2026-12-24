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

pub fn write_faction_relations_ron(path: impl AsRef<Path>, snap: &FactionRelationsOverlaySnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snap)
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

#[derive(Resource, Debug, Default)]
pub struct FactionRelationsHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
}

pub fn try_hydrate_faction_relations_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<FactionRelationsHydrateState>,
    mut book: ResMut<FactionRelationBook>,
) {
    let Some(settings) = settings else {
        return;
    };
    // Once per bundle dir; a play load resets the latch. Later live changes must stick.
    if state.hydrate_attempted && state.last_bundle_dir.as_ref() == Some(&settings.bundle_dir) {
        return;
    }
    state.last_bundle_dir = Some(settings.bundle_dir.clone());
    state.hydrate_attempted = true;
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

    fn load_app(tag: &str) -> (App, std::path::PathBuf) {
        use crate::io::save as save;
        let dir = std::env::temp_dir().join(format!("faction_hydrate_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("overlays")).expect("dir");
        let mut saved = FactionRelationBook::empty();
        saved.set_posture(0, 2, EngagementPosture::DefendZone);
        write_faction_relations_ron(
            dir.join(FACTION_RELATIONS_OVERLAY_REL_PATH),
            &FactionRelationsOverlaySnapshot::capture(&saved),
        )
        .expect("write");

        let mut app = App::new();
        app.insert_resource(save::WorldSaveBundleSettings {
            bundle_dir: dir.clone(),
        })
        .insert_resource(FactionRelationBook::empty())
        .init_resource::<FactionRelationsHydrateState>()
        .init_resource::<save::PlayHydrateResetRequested>()
        .init_resource::<save::SettlementBooksHydrateState>()
        .init_resource::<save::TransportOverlayHydrateState>()
        .init_resource::<save::UtilityOverlayHydrateState>()
        .init_resource::<save::WeatherOverlayHydrateState>()
        .init_resource::<save::StandOverlayHydrateState>()
        .init_resource::<save::FireOverlayHydrateState>()
        .init_resource::<save::VoxelOccupationHydrateState>()
        .init_resource::<save::WaveSShellHydrateState>()
        .init_resource::<save::ConstructionSitesHydrateState>()
        .init_resource::<save::FacilityBuffersHydrateState>()
        .init_resource::<save::DestructionOverlayHydrateState>()
        .add_systems(
            Update,
            (
                save::apply_play_hydrate_reset_a_system,
                save::apply_play_hydrate_reset_b_system,
                try_hydrate_faction_relations_on_bundle_dir,
            )
                .chain(),
        );
        (app, dir)
    }

    fn change_live(app: &mut App) {
        app.world_mut()
            .resource_mut::<FactionRelationBook>()
            .set_posture(0, 2, EngagementPosture::Contest);
    }

    fn book(app: &App) -> &FactionRelationBook {
        app.world().resource::<FactionRelationBook>()
    }

    #[test]
    fn live_change_after_load_survives_later_frames() {
        let (mut app, dir) = load_app("live");
        app.update();
        assert!(book(&app).friendly(0, 2));
        change_live(&mut app);
        app.update();
        app.update();
        assert!(book(&app).hostile_pair(0, 2));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn second_load_of_same_bundle_hydrates_again() {
        let (mut app, dir) = load_app("reload");
        app.update();
        change_live(&mut app);
        app.world_mut()
            .resource_mut::<crate::io::save::PlayHydrateResetRequested>()
            .0 = true;
        app.update();
        assert!(book(&app).friendly(0, 2));
        let _ = std::fs::remove_dir_all(dir);
    }
}
