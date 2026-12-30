//! Dump-only play save and load. Off unless `RUST_ENGINE_SIM_DUMP=1` and
//! `RUST_ENGINE_DUMP_SAVE=1`. Load after that save needs `RUST_ENGINE_DUMP_LOAD=1`.
//! Uses the same pause-menu flush and play-load arm. Writes raw counts only.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::prelude::*;
use serde_json::json;

use crate::io::save::{
    arm_play_save_flush, ConstructionSitesHydrateState, DirtyChunkSaveQueue, PlayLoadPending,
    SaveFlushRequested, WorldSaveBundleSettings, DEFAULT_PLAY_SAVE_BUNDLE_DIR,
};
use crate::strategic::ConstructionSite;
use crate::systems::sim_control::SimTick;
use crate::terrain::generation::Chunk;

use super::sim_run_dump::{sim_dump_enabled, SimDumpArm, SimRunDump};

fn env_on(key: &str) -> bool {
    std::env::var(key)
        .ok()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

pub(crate) fn dump_save_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    sim_dump_enabled(None) && *ON.get_or_init(|| env_on("RUST_ENGINE_DUMP_SAVE"))
}

fn dump_load_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    dump_save_enabled() && *ON.get_or_init(|| env_on("RUST_ENGINE_DUMP_LOAD"))
}

fn folder_bytes(dir: &Path) -> (u64, u32) {
    let mut bytes = 0_u64;
    let mut files = 0_u32;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (child_bytes, child_files) = folder_bytes(&path);
            bytes = bytes.saturating_add(child_bytes);
            files = files.saturating_add(child_files);
        } else if let Ok(meta) = entry.metadata() {
            bytes = bytes.saturating_add(meta.len());
            files = files.saturating_add(1);
        }
    }
    (bytes, files)
}

#[derive(Resource, Debug, Default)]
pub(crate) struct DumpPlaySaveBook {
    first_site_at: Option<Instant>,
    save_armed: bool,
    save_bytes: u64,
    save_files: u32,
    overlay_bytes: u64,
    sites_before_save: u32,
    load_armed: bool,
    sites_after_load: u32,
    load_hydrated: bool,
}

fn arm_dump_play_save(
    tick: Res<SimTick>,
    sites: Query<&ConstructionSite>,
    mut settings: ResMut<WorldSaveBundleSettings>,
    mut dirty: ResMut<DirtyChunkSaveQueue>,
    chunks: Query<&Chunk>,
    mut flush_requests: MessageWriter<crate::io::save::RequestWorldSaveFlush>,
    mut book: ResMut<DumpPlaySaveBook>,
) {
    if book.save_armed {
        return;
    }
    let site_count = sites.iter().count() as u32;
    if site_count == 0 {
        return;
    }
    let started = *book.first_site_at.get_or_insert_with(Instant::now);
    // Capture is frame 300. Wait so the still is taken before the flush.
    if started.elapsed().as_secs_f32() < 16.0 || tick.0 < 200 {
        return;
    }
    book.sites_before_save = site_count;
    arm_play_save_flush(
        &mut settings,
        DEFAULT_PLAY_SAVE_BUNDLE_DIR,
        &mut dirty,
        &chunks,
        &mut flush_requests,
    );
    book.save_armed = true;
}

fn arm_dump_play_load(
    mut commands: Commands,
    worlds: Query<Entity, With<crate::terrain::generation::WorldMarker>>,
    job: Res<crate::terrain::generation::WorldGenJobSlot>,
    progress: Res<crate::terrain::generation::WorldGenProgress>,
    mut pending: ResMut<PlayLoadPending>,
    mut book: ResMut<DumpPlaySaveBook>,
) {
    if book.load_armed {
        return;
    }
    // A cold launch has not saved in this process. Read the slot the previous run wrote.
    if book.save_bytes == 0 || book.overlay_bytes == 0 {
        let bundle = Path::new(DEFAULT_PLAY_SAVE_BUNDLE_DIR);
        let overlay = bundle.join("overlays/construction_sites.ron");
        if bundle.join("manifest.ron").is_file() && overlay.is_file() {
            let (bytes, files) = folder_bytes(bundle);
            book.save_bytes = bytes;
            book.save_files = files;
            book.overlay_bytes = overlay.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    // Despawn only after generation finishes. A command queued against a world
    // that is still being built lands on an entity this despawn removes.
    if book.save_bytes == 0
        || book.overlay_bytes == 0
        || worlds.is_empty()
        || job.is_busy()
        || progress.running
    {
        return;
    }
    crate::terrain::generation::despawn_generated_world_entities(&mut commands, &worlds);
    pending.arm_sim(DEFAULT_PLAY_SAVE_BUNDLE_DIR);
    book.load_armed = true;
}

pub(crate) fn dump_play_save_section(
    arm: Res<SimDumpArm>,
    settings: Res<WorldSaveBundleSettings>,
    flush: Res<SaveFlushRequested>,
    dirty: Res<DirtyChunkSaveQueue>,
    sites: Query<&ConstructionSite>,
    hydrate: Option<Res<ConstructionSitesHydrateState>>,
    mut dump: ResMut<SimRunDump>,
    mut book: ResMut<DumpPlaySaveBook>,
) {
    if !arm.due {
        return;
    }
    let bundle = {
        let raw = settings.bundle_dir.clone();
        if raw.is_absolute() {
            raw
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(raw)
        }
    };
    let overlay = bundle.join("overlays/construction_sites.ron");
    let manifest = bundle.join("manifest.ron");
    let manifest_present = manifest.is_file();
    if book.save_armed && manifest_present {
        let (bytes, files) = folder_bytes(&bundle);
        book.save_bytes = bytes;
        book.save_files = files;
        book.overlay_bytes = overlay.metadata().map(|m| m.len()).unwrap_or(0);
    }
    if book.load_armed {
        book.sites_after_load = sites.iter().count() as u32;
        book.load_hydrated = hydrate.as_ref().is_some_and(|state| state.hydrated);
    }
    dump.put_value(
        "play_save",
        json!({
            "save_armed": book.save_armed,
            "save_bytes": book.save_bytes,
            "save_files": book.save_files,
            "overlay_bytes": book.overlay_bytes,
            "overlay_present": overlay.is_file(),
            "manifest_present": manifest_present,
            "flush": flush.0,
            "dirty_chunks": dirty.dirty_chunks.len(),
            "sites_before_save": book.sites_before_save,
            "load_armed": book.load_armed,
            "sites_after_load": book.sites_after_load,
            "load_hydrated": book.load_hydrated,
            "bundle": bundle.display().to_string(),
        }),
    );
}

pub struct PlaySaveDumpPlugin;

impl Plugin for PlaySaveDumpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DumpPlaySaveBook>()
            .add_systems(Update, arm_dump_play_save.before(crate::io::save::arm_save_flush_from_requests));
        if dump_load_enabled() {
            app.add_systems(
                Update,
                arm_dump_play_load
                    .before(crate::io::save::drain_play_load_pending_system)
                    .before(crate::scenario::studio_plot::seed_studio_plot_sites_system),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_bytes_counts_nested_files() {
        let dir = std::env::temp_dir().join(format!("rust_engine_dump_save_bytes_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("overlays")).unwrap();
        fs::write(dir.join("manifest.ron"), b"abc").unwrap();
        fs::write(dir.join("overlays").join("construction_sites.ron"), b"de").unwrap();
        assert_eq!(folder_bytes(&dir), (5, 2));
        let _ = fs::remove_dir_all(&dir);
    }
}
