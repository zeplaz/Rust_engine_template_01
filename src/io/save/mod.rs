//! Wave S — world persistence spine (manifest + incremental chunk saves).

mod autosave;
mod apply;
mod async_io;
mod dirty_queue;
mod dto;
mod load;
mod manifest;
mod post_load_rebuild;
mod pipeline;
mod registry_snapshot;
mod ron_file;
mod snapshot_builder;
mod settlement_overlay;
mod fire_overlay;
mod stand_overlay;
mod atmosphere_clipmap_overlay;
mod transport_overlay;
mod corridor_books_overlay;
mod power_damage_overlay;
mod grid_frequency_overlay;
mod design_points_overlay;
mod road_repairs_overlay;
mod ground_jobs_overlay;
mod corridor_network_overlay;
mod voxel_occupation_overlay;
mod utility_overlay;
mod surface_water_overlay;
mod faction_relations_overlay;
mod weather_overlay;
mod wave_s_artifacts;
mod wire_format;
mod play_session;
mod construction_sites_overlay;
mod facility_buffers_overlay;
mod site_magazine_overlay;
mod destruction_overlay;
mod street_lamps_overlay;
mod truck_lots_overlay;
mod formations_overlay;
mod sim_clock_overlay;

pub use autosave::{tick_world_save_autosave, WorldSaveAutosaveSettings};
pub use apply::{
    apply_pending_save_pipeline_jobs, apply_saved_body_to_materialized_chunk,
    rebuild_derived_after_chunk_apply, PostLoadDerivedBook, PostLoadDerivedSinks,
};
pub use async_io::{poll_save_io_completions, SaveIoCompletion, SaveIoDispatcher, SaveIoWorkOrder};
pub use dirty_queue::{
    arm_save_flush_from_requests, enqueue_dirty_chunks_from_environment_hooks,
    enqueue_dirty_chunks_from_preview, DirtyChunkSaveQueue, RequestWorldSaveFlush,
};
pub use dto::{
    decode_chunk_body_ron, encode_chunk_body_ron, SavedChunkBody, SavedTerrainCell,
    SAVED_CHUNK_BODY_SCHEMA_VERSION,
};
pub use load::{
    hydrate_chunk_bodies_from_manifest, load_chunk_body_for_coord, load_chunk_body_from_artifact,
    material_ids_from_saved_body, read_manifest_from_bundle, tag_sets_from_saved_body,
    validate_manifest,
};
pub use post_load_rebuild::{
    burnt_count_from_burnt_at, rebuild_saved_cell_stand_row_derived,
    rebuild_saved_fire_chunk_row_derived, strip_fire_row_derived_for_save,
    strip_stand_row_derived_for_save,
};
pub use manifest::{
    build_save_world_manifest, ChunkSetRef, OverlaySnapshotRef, RegistrySnapshotRef,
    SaveWorldManifest, SAVE_WORLD_MANIFEST_SCHEMA_VERSION,
};
pub use pipeline::{
    build_incremental_save_manifest, chunk_artifact_path, collect_chunk_save_snapshots,
    flush_dirty_chunk_save_queue, flush_dirty_chunk_save_queue_sync,
    stage_dirty_chunk_save_jobs, write_artifact_atomic, write_manifest_atomic,
    PendingSaveApplyQueue, SaveFlushRequested, SavePipelineJob, WorldSaveBundleSettings,
    WorldSaveSeed, WorldSaveSpinePlugin,
};
pub use ron_file::{read_ron_file, write_ron_file};
pub use registry_snapshot::{
    build_default_registry_snapshot_refs, write_registry_snapshot_artifacts,
};
pub use settlement_overlay::{
    build_settlement_overlay_refs, try_hydrate_settlement_books_from_manifest,
    try_hydrate_settlement_books_on_bundle_dir, write_settlement_overlay_on_save_flush,
    write_settlement_overlay_to_bundle, SettlementBooksHydrateState, SETTLEMENT_BOOKS_REL_PATH,
    SETTLEMENT_OVERLAY_NAME,
};
pub use fire_overlay::{
    apply_chunk_fire_state, capture_chunk_fire_state, capture_chunk_fire_state_from_rows,
    default_fire_overlay_ref, fire_overlay_ref, hash_saved_fire_state, hash_surface_fire_rows,
    read_chunk_fire_state_ron, try_hydrate_fire_overlay_on_bundle_dir, write_chunk_fire_state_ron,
    write_fire_overlay_on_save_flush, ChunkFireStateSnapshot, FireOverlayHydrateState,
    SavedFireChunkRow, FIRE_OVERLAY_NAME, FIRE_STATE_REL_PATH, FIRE_STATE_SCHEMA_VERSION,
};
pub use stand_overlay::{
    apply_chunk_cell_stand, capture_chunk_cell_stand, default_stand_overlay_ref,
    read_chunk_cell_stand_ron, try_hydrate_stand_overlay_on_bundle_dir,
    write_chunk_cell_stand_ron, write_stand_overlay_on_save_flush, ChunkCellStandSnapshot,
    SavedCellStandRow, StandOverlayHydrateState, STAND_OVERLAY_NAME, STAND_STATE_REL_PATH,
    STAND_STATE_SCHEMA_VERSION,
};
pub use atmosphere_clipmap_overlay::{
    build_atmos_clipmap_overlay_refs, capture_atmosphere_clipmap_snapshot,
    default_atmos_clipmap_overlay_ref, hydrate_atmosphere_clipmap_snapshot,
    read_atmosphere_clipmap_snapshot, try_hydrate_atmosphere_clipmap_from_manifest, write_atmosphere_clipmap_overlay_to_bundle,
    write_atmosphere_clipmap_snapshot, AtmosphereClipmapSnapshot, ATMOS_CLIPMAP_OVERLAY_NAME,
    ATMOS_CLIPMAP_SAVE_ROUNDTRIP_JSON, ATMOS_CLIPMAP_SCHEMA_VERSION, ATMOS_CLIPMAP_STATE_REL_PATH,
};
pub use transport_overlay::{
    build_transport_overlay_refs, capture_transport_overlay_snapshot,
    default_transport_overlay_ref, read_transport_overlay_from_manifest,
    read_transport_snapshot_ron, transport_overlay_ref,
    try_hydrate_transport_overlay_on_bundle_dir, write_transport_overlay_on_save_flush,
    write_transport_overlay_to_bundle, write_transport_snapshot_ron,
    TransportOverlayHydrateState, TRANSPORT_OVERLAY_NAME, TRANSPORT_OVERLAY_REL_PATH,
};
pub use corridor_books_overlay::{
    build_corridor_books_overlay_refs, read_corridor_books_overlay, restore_corridor_books_on_play_load,
    write_corridor_books_overlay_on_save_flush, CorridorBooksOverlaySnapshot, CORRIDOR_BOOKS_OVERLAY_NAME,
    CORRIDOR_BOOKS_OVERLAY_REL_PATH,
};
pub use power_damage_overlay::{
    build_power_damage_overlay_refs, restore_power_damage_on_play_load, write_power_damage_overlay_on_save_flush,
};
pub use road_repairs_overlay::{
    build_road_repairs_overlay_refs, restore_road_repairs_on_play_load, write_road_repairs_overlay_on_save_flush,
};
pub use corridor_network_overlay::{
    build_corridor_network_overlay_refs, read_corridor_network_overlay,
    write_corridor_network_overlay_on_save_flush, CorridorNetworkOverlaySnapshot,
    CORRIDOR_NETWORK_OVERLAY_NAME, CORRIDOR_NETWORK_OVERLAY_REL_PATH,
};
pub use voxel_occupation_overlay::{
    capture_voxel_occupation_overlay, default_voxel_occupation_overlay_ref,
    try_hydrate_voxel_occupation_from_manifest, try_hydrate_voxel_occupation_on_bundle_dir,
    voxel_occupation_overlay_ref, write_voxel_occupation_overlay_on_save_flush,
    write_voxel_occupation_overlay_to_bundle, VoxelOccupationHydrateState,
    VOXEL_OCCUPATION_OVERLAY_NAME, VOXEL_OCCUPATION_REL_PATH,
};
pub use weather_overlay::{
    build_weather_overlay_refs, default_weather_overlay_ref, read_weather_field_ron,
    read_weather_overlay_from_manifest, try_hydrate_weather_overlay_on_bundle_dir,
    write_weather_field_ron, write_weather_overlay_on_save_flush, WeatherOverlayHydrateState,
    WEATHER_OVERLAY_NAME, WEATHER_OVERLAY_REL_PATH,
};
pub use utility_overlay::{
    build_utility_overlay_refs, default_utility_overlay_ref, read_utility_network_ron,
    read_utility_overlay_from_manifest, try_hydrate_utility_overlay_on_bundle_dir,
    utility_overlay_ref, write_utility_network_ron, write_utility_overlay_on_save_flush,
    write_utility_overlay_to_bundle, UtilityOverlayHydrateState, UTILITY_OVERLAY_NAME,
    UTILITY_OVERLAY_REL_PATH,
};
pub use surface_water_overlay::{
    default_surface_water_overlay_ref, read_surface_water_overlay_from_manifest,
    read_surface_water_ron, write_surface_water_overlay_on_save_flush,
    write_surface_water_overlay_to_bundle, write_surface_water_ron, SurfaceWaterOverlaySnapshot,
    SURFACE_WATER_OVERLAY_NAME, SURFACE_WATER_OVERLAY_REL_PATH,
};
pub use faction_relations_overlay::{
    default_faction_relations_overlay_ref, try_hydrate_faction_relations_on_bundle_dir,
    write_faction_relations_overlay_on_save_flush, write_faction_relations_ron,
    FactionRelationsHydrateState,
    FactionRelationsOverlaySnapshot, FACTION_RELATIONS_OVERLAY_NAME,
    FACTION_RELATIONS_OVERLAY_REL_PATH,
};
pub use wave_s_artifacts::{
    apply_wave_s_shell_capture_requests, apply_wave_s_shell_restore_requests,
    hydrate_wave_s_artifacts_from_bundle, product_shell_bundle_exists, read_blueprint_presets,
    read_product_shell_bundle, try_autoload_wave_s_on_bundle_dir, wave_s_autoload_shell_enabled,
    write_blueprint_presets, write_product_shell_bundle, WaveSImportedBlueprints,
    WaveSShellCapturePending, WaveSShellHydrateState, WaveSShellHydrateStats,
    WaveSShellRestorePending, WAVE_S_BLUEPRINT_PRESETS_REL_PATH, WAVE_S_PRODUCT_SHELL_REL_PATH,
};
pub use play_session::{
    apply_play_hydrate_reset_a_system, apply_play_hydrate_reset_b_system, arm_play_save_flush,
    drain_play_load_pending_system, prepare_play_load_from_disk, resolve_play_bundle_dir,
    PlayHydrateResetRequested, PlayLoadPending, DEFAULT_PLAY_SAVE_BUNDLE_DIR,
};
pub use construction_sites_overlay::{
    apply_saved_site_additions_system, build_construction_sites_overlay_refs, try_hydrate_construction_sites_on_bundle_dir,
    write_construction_sites_overlay_on_save_flush, ConstructionSitesHydrateState,
    ConstructionSitesOverlaySnapshot, ConstructionSitesRestoreSet, CONSTRUCTION_SITES_OVERLAY_NAME,
    CONSTRUCTION_SITES_OVERLAY_REL_PATH,
};
pub use destruction_overlay::{
    build_destruction_overlay_refs, default_destruction_overlay_ref,
    hydrate_blast_craters_from_destruction_overlay,
    hydrate_destruction_mask_from_destruction_overlay,
    hydrate_ground_delta_from_destruction_overlay,
    hydrate_clearings_from_destruction_overlay, hydrate_ruins_from_destruction_overlay, hydrate_site_destruction_from_destruction_overlay,
    load_destruction_overlay_on_bundle_dir,
    read_destruction_overlay_ron, write_destruction_overlay_on_save_flush,
    write_destruction_overlay_ron, DestructionOverlayHydrateState, DestructionOverlaySnapshot,
    DESTRUCTION_OVERLAY_NAME, DESTRUCTION_OVERLAY_REL_PATH,
};
pub use facility_buffers_overlay::{
    build_facility_buffers_overlay_refs, try_hydrate_facility_buffers_on_bundle_dir,
    write_facility_buffers_overlay_on_save_flush, FacilityBuffersHydrateState,
    FacilityBuffersOverlaySnapshot, FACILITY_BUFFERS_OVERLAY_NAME, FACILITY_BUFFERS_OVERLAY_REL_PATH,
};
pub use site_magazine_overlay::{
    apply_play_hydrate_reset_c_system, build_site_magazine_overlay_refs,
    try_hydrate_site_magazines_on_bundle_dir, write_site_magazine_overlay_on_save_flush,
    SiteMagazineHydrateState, SiteMagazineOverlaySnapshot, SITE_MAGAZINE_OVERLAY_NAME,
    SITE_MAGAZINE_OVERLAY_REL_PATH,
};
pub use street_lamps_overlay::{
    build_street_lamps_overlay_refs, clear_street_lamp_books_on_hydrate_reset,
    try_hydrate_street_lamps_on_bundle_dir, write_street_lamps_overlay_on_save_flush,
    StreetLampsHydrateState, StreetLampsOverlaySnapshot, STREET_LAMPS_OVERLAY_NAME,
    STREET_LAMPS_OVERLAY_REL_PATH,
};
pub use ground_jobs_overlay::{
    build_ground_jobs_overlay_refs, restore_ground_jobs_on_play_load, write_ground_jobs_overlay_on_save_flush,
};
pub use truck_lots_overlay::{
    build_truck_lots_overlay_refs, read_truck_lots_on_play_load, write_truck_lots_overlay_on_save_flush,
    TruckLotsOverlaySnapshot, TRUCK_LOTS_OVERLAY_NAME, TRUCK_LOTS_OVERLAY_REL_PATH,
};
pub use formations_overlay::{
    read_formations_on_play_load, restore_saved_vehicle_damage_system, write_formations_overlay_on_save_flush,
    FormationsOverlaySnapshot, PendingVehicleDamage, SavedDroneMissions, SavedVehicleDamage,
    FORMATIONS_OVERLAY_REL_PATH,
};
pub use sim_clock_overlay::{
    build_sim_clock_overlay_refs, restore_sim_clock_on_play_load,
    write_sim_clock_overlay_on_save_flush, SimClockOverlaySnapshot, SIM_CLOCK_OVERLAY_NAME,
    SIM_CLOCK_OVERLAY_REL_PATH,
};

pub use wire_format::{
    active_chunk_artifact_body_kind, active_save_payload_compression, active_save_wire_format,
    compress_payload, decompress_payload, unwrap_chunk_artifact_body,
    wrap_chunk_artifact_body, SaveArtifactBodyKind, SavePayloadCompression, SaveWireFormat,
    SAVE_ARTIFACT_ENVELOPE_VERSION, SAVE_ARTIFACT_MAGIC, SAVE_BINARY_BULK_DEFERRED,
    SAVE_FLOAT_QUANT_SCALE,
};
pub use snapshot_builder::{
    build_chunk_save_snapshot_input, build_saved_chunk_body, tag_names_from_set,
    ChunkSaveSnapshotInput,
};

#[cfg(test)]
mod repair_save_tests;
#[cfg(test)]
mod wave_s_governance {
    use super::*;

    #[test]
    fn wave_s_chunk_artifact_envelope_wraps_ron_identity() {
        let body = SavedChunkBody {
            schema_version: SAVED_CHUNK_BODY_SCHEMA_VERSION,
            chunk: [0, 0],
            cells: vec![SavedTerrainCell {
                material_name: "grass".into(),
                tags: vec!["wet".into()],
            }],
        };
        let encoded = encode_chunk_body_ron(&body).unwrap();
        let wrapped = compress_payload(&encoded);
        assert_eq!(&wrapped[..4], SAVE_ARTIFACT_MAGIC);
        assert_eq!(active_save_payload_compression(), SavePayloadCompression::Identity);
        assert_eq!(active_chunk_artifact_body_kind(), SaveArtifactBodyKind::RonChunkTextual);
        let decoded = decode_chunk_body_ron(unwrap_chunk_artifact_body(&wrapped).unwrap()).unwrap();
        assert_eq!(decoded, body);
    }

    #[test]
    fn wave_s_wire_format_uses_material_and_tag_names() {
        use crate::io::save::active_save_wire_format;
        use crate::io::save::SaveWireFormat;

        assert_eq!(active_save_wire_format(), SaveWireFormat::RonTextual);
        let body = SavedChunkBody {
            schema_version: SAVED_CHUNK_BODY_SCHEMA_VERSION,
            chunk: [0, 0],
            cells: vec![SavedTerrainCell {
                material_name: "grass".into(),
                tags: vec!["wet".into()],
            }],
        };
        let encoded = String::from_utf8(encode_chunk_body_ron(&body).unwrap()).unwrap();
        assert!(encoded.contains("material_name"));
        assert!(!encoded.contains("MaterialId"));
    }
}
