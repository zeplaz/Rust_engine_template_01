//! Play Save/Load (#8) — pause Save flush + LoadingSave hydrate into the Wave S bundle.

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::io::save::dto::encode_chunk_body_ron;
use crate::io::save::load::read_manifest_from_bundle;
use crate::io::save::{
    chunk_artifact_path, ConstructionSitesHydrateState, DestructionOverlayHydrateState,
    DirtyChunkSaveQueue, FacilityBuffersHydrateState, FactionRelationsHydrateState,
    FireOverlayHydrateState, PendingSaveApplyQueue,
    RequestWorldSaveFlush, SavePipelineJob, SettlementBooksHydrateState, StandOverlayHydrateState,
    TransportOverlayHydrateState, UtilityOverlayHydrateState, VoxelOccupationHydrateState,
    WaveSShellHydrateState, WeatherOverlayHydrateState, WorldSaveBundleSettings, WorldSaveSeed,
};

/// One-shot flag: clear hydrate latches after a play load arms a new bundle dir.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct PlayHydrateResetRequested(pub bool);
use crate::io::streaming::hydrate_all_manifest_chunks;
use crate::terrain::generation::Chunk;

/// Default play save slot (directory bundle, not a single `.ron` file).
pub const DEFAULT_PLAY_SAVE_BUNDLE_DIR: &str = "saves/play_slot_0";

/// Pending play-load request armed by the Load menu / pause Load path.
#[derive(Resource, Debug, Default, Clone)]
pub struct PlayLoadPending {
    pub armed: bool,
    pub path: String,
    pub enter_simulation: bool,
    pub enter_editor: bool,
    /// Bundle of the last load that succeeded, until the clock overlay has read it.
    pub loaded_bundle: Option<PathBuf>,
}

impl PlayLoadPending {
    pub fn arm_sim(&mut self, path: impl Into<String>) {
        self.armed = true;
        self.path = path.into();
        self.enter_simulation = true;
        self.enter_editor = false;
    }

    pub fn arm_editor(&mut self, path: impl Into<String>) {
        self.armed = true;
        self.path = path.into();
        self.enter_simulation = false;
        self.enter_editor = true;
    }
}

/// Normalize a UI path string into a Wave S bundle directory.
#[must_use]
pub fn resolve_play_bundle_dir(path: &str) -> PathBuf {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return PathBuf::from(DEFAULT_PLAY_SAVE_BUNDLE_DIR);
    }
    let p = PathBuf::from(trimmed);
    if trimmed.ends_with(".ron") {
        p.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_PLAY_SAVE_BUNDLE_DIR))
    } else {
        p
    }
}

/// Point the active save spine at the play slot and enqueue every loaded chunk for flush.
pub fn arm_play_save_flush(
    settings: &mut WorldSaveBundleSettings,
    load_path: &str,
    dirty: &mut DirtyChunkSaveQueue,
    chunks: &Query<&Chunk>,
    flush_requests: &mut MessageWriter<RequestWorldSaveFlush>,
) {
    settings.bundle_dir = resolve_play_bundle_dir(load_path);
    for chunk in chunks.iter() {
        dirty.enqueue(chunk.coord);
    }
    flush_requests.write(RequestWorldSaveFlush);
}

pub fn apply_play_hydrate_reset_a_system(
    flag: ResMut<PlayHydrateResetRequested>,
    mut settlement: ResMut<SettlementBooksHydrateState>,
    mut transport: ResMut<TransportOverlayHydrateState>,
    mut utility: ResMut<UtilityOverlayHydrateState>,
    mut weather: ResMut<WeatherOverlayHydrateState>,
    mut stand: ResMut<StandOverlayHydrateState>,
    mut relations: ResMut<FactionRelationsHydrateState>,
) {
    if !flag.0 {
        return;
    }
    *settlement = SettlementBooksHydrateState::default();
    *transport = TransportOverlayHydrateState::default();
    *utility = UtilityOverlayHydrateState::default();
    *weather = WeatherOverlayHydrateState::default();
    *stand = StandOverlayHydrateState::default();
    *relations = FactionRelationsHydrateState::default();
}

pub fn apply_play_hydrate_reset_b_system(
    mut flag: ResMut<PlayHydrateResetRequested>,
    mut fire: ResMut<FireOverlayHydrateState>,
    mut voxel: ResMut<VoxelOccupationHydrateState>,
    mut shell: ResMut<WaveSShellHydrateState>,
    mut sites: ResMut<ConstructionSitesHydrateState>,
    mut buffers: ResMut<FacilityBuffersHydrateState>,
    mut destruction: ResMut<DestructionOverlayHydrateState>,
) {
    if !flag.0 {
        return;
    }
    flag.0 = false;
    *fire = FireOverlayHydrateState::default();
    *voxel = VoxelOccupationHydrateState::default();
    *shell = WaveSShellHydrateState::default();
    *sites = ConstructionSitesHydrateState::default();
    *buffers = FacilityBuffersHydrateState::default();
    // Keep the tick counter monotonic; the loader re-stages the slices from the new bundle.
    let ticks = destruction.ticks;
    *destruction = DestructionOverlayHydrateState::default();
    destruction.ticks = ticks;
}

/// Apply bundle_dir + seed + chunk apply queue from disk. Returns false if manifest missing.
pub fn prepare_play_load_from_disk(
    bundle_dir: &Path,
    settings: &mut WorldSaveBundleSettings,
    seed: &mut WorldSaveSeed,
    pending: &mut PendingSaveApplyQueue,
) -> bool {
    let Ok(manifest) = read_manifest_from_bundle(bundle_dir) else {
        bevy::log::warn!(
            target: "save::play",
            "play load: no manifest at {}",
            bundle_dir.join("manifest.ron").display()
        );
        return false;
    };
    settings.bundle_dir = bundle_dir.to_path_buf();
    seed.0 = manifest.world_seed;
    let bodies = hydrate_all_manifest_chunks(bundle_dir, &manifest).unwrap_or_else(|err| {
        bevy::log::error!(target: "save::play", "play load: saved ground chunks not restored: {err}");
        Vec::new()
    });
    pending.jobs.clear();
    for (coord, body) in bodies {
        let Ok(body_bytes) = encode_chunk_body_ron(&body) else {
            continue;
        };
        pending.jobs.push(SavePipelineJob {
            chunk: coord,
            artifact_path: chunk_artifact_path(bundle_dir, coord),
            body_bytes,
        });
    }
    true
}

/// Drain [`PlayLoadPending`]: point spine at the slot, queue chunk apply, reset overlay latches.
pub fn drain_play_load_pending_system(
    mut pending: ResMut<PlayLoadPending>,
    mut settings: ResMut<WorldSaveBundleSettings>,
    mut seed: ResMut<WorldSaveSeed>,
    mut apply_queue: ResMut<PendingSaveApplyQueue>,
    mut hydrate_reset: ResMut<PlayHydrateResetRequested>,
    mut next_base: ResMut<NextState<crate::engine::states::BaseState>>,
    mut next_flow: ResMut<NextState<crate::engine::states::WorldGenFlowState>>,
    mut next_menu: ResMut<NextState<crate::engine::states::MainMenuState>>,
) {
    if !pending.armed {
        return;
    }
    let enter_sim = pending.enter_simulation;
    let enter_editor = pending.enter_editor;
    let path = std::mem::take(&mut pending.path);
    pending.armed = false;
    pending.enter_simulation = false;
    pending.enter_editor = false;

    let bundle = resolve_play_bundle_dir(&path);
    let ok = prepare_play_load_from_disk(&bundle, &mut settings, &mut seed, &mut apply_queue);
    // A failed load keeps the running game: do not re-read the current save over it.
    hydrate_reset.0 |= ok;
    pending.loaded_bundle = ok.then(|| bundle.clone());
    if !ok {
        bevy::log::warn!(
            target: "save::play",
            "play load aborted (missing save); staying on load menu"
        );
        NextState::set_if_different(
            &mut *next_menu,
            crate::engine::states::MainMenuState::Load,
        );
        NextState::set_if_different(
            &mut *next_flow,
            crate::engine::states::WorldGenFlowState::LoadingSave,
        );
        return;
    }
    NextState::set_if_different(
        &mut *next_menu,
        crate::engine::states::MainMenuState::MainMenu,
    );
    NextState::set_if_different(
        &mut *next_flow,
        crate::engine::states::WorldGenFlowState::Idle,
    );
    if enter_editor {
        NextState::set_if_different(
            &mut *next_base,
            crate::engine::states::BaseState::Editor,
        );
    } else if enter_sim {
        NextState::set_if_different(
            &mut *next_base,
            crate::engine::states::BaseState::Simulation,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_strips_ron_filename_to_parent_dir() {
        let dir = resolve_play_bundle_dir("saves/play_slot_0/manifest.ron");
        assert_eq!(dir, PathBuf::from("saves/play_slot_0"));
    }

    #[test]
    fn resolve_keeps_directory_paths() {
        assert_eq!(
            resolve_play_bundle_dir(DEFAULT_PLAY_SAVE_BUNDLE_DIR),
            PathBuf::from(DEFAULT_PLAY_SAVE_BUNDLE_DIR)
        );
    }
}
