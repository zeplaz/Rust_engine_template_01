//! Surface fire proxies (CPU) — heat/fuel per [`Chunk`](crate::terrain::generation::Chunk).
//!
//! GPU visuals: [`crate::render::GpuWeatherFireFieldPlugin`] reads aggregated means via
//! [`crate::render::WeatherFireFieldUniforms`](crate::render::WeatherFireFieldUniforms).
//!
//! Design upgrade: [`terrain::fire`](crate::terrain::fire) fuel taxonomy + [`ChunkFuelProfile`](chunk_fuel_profile::ChunkFuelProfile)
//! + [`ChunkSmokeField`](chunk_smoke_field::ChunkSmokeField) (`prompts/guides/base_fire_sim.md`).

mod cell_spread;
pub mod contents_spill;
mod chunk_fire_overlay;
mod chunk_fuel_profile;
mod chunk_smoke_field;
mod chunk_surface_fire;
pub mod combustion;
pub mod ecology_metrics;
pub mod ember_physics;
mod ember_spot_ignition;
pub mod entity_exposure;
pub mod fire_department;
mod fire_fuel;
mod fire_light_emission;
mod play_fire_visibility;
#[cfg(test)]
mod rain_on_map_tests;
mod surface_water;
pub mod types;

pub(crate) use fire_fuel::{fire_fuel_field_tick, spawn_fire_fuel_field_on_new_chunk};

pub use crate::terrain::fire::FuelLayer;
pub use chunk_fire_overlay::{
    apply_edge_fire_deposits, apply_one_edge_deposit, chunk_fire_edge_spread,
    chunk_fire_overlay_tick, EdgeFireDeposit, FireColdChunks,
};
pub use chunk_fuel_profile::{chunk_fuel_profile_from_vegetation, ChunkFuelProfile};
pub use chunk_smoke_field::{
    project_chunk_smoke_from_atmosphere_frame, ChunkSmokeField,
};
pub use chunk_surface_fire::{
    chunk_surface_fire_tick, ChunkSurfaceFire,
    SURFACE_FIRE_EXTINCTION_HEAT, SURFACE_FIRE_SCORCH_HEAT_MAX,
};
pub use ember_spot_ignition::{
    apply_ember_spot_ignitions, emit_ember_spot_ignition_events, resolve_spot_ignite_cell,
    EmberSpotIgnitionEvent,
};
pub use fire_fuel::{derive_fire_fuel_from_vegetation, FireFuelField};
pub use fire_light_emission::{fire_light_emission_for_heat, FireLightEmission};
pub use play_fire_visibility::{
    sync_sim_map_fire_overlay_when_sim_has_heat, TriageFirePlayVis001Inputs,
};
pub use cell_spread::{
    moisture_spread_mul, rain_mm_h_blocks_neighbor_spread, MOISTURE_BLOCKS_SPREAD, MOISTURE_DRY_REF,
    RAIN_BLOCKS_SPREAD_MM_H,
};
pub use surface_water::SurfaceWaterFireGate;
pub use types::ChunkFireOverlay;
pub use ecology_metrics::{finalize_fire_ecology_witness_frame, FireEcologyStats};
pub use entity_exposure::{
    FormationFireExposure, FireCollapseQueue, FireEntityExposureStats, SiteBurnWashFrame,
    SiteFireStage, SiteFireState,
};

pub(crate) use chunk_fuel_profile::{
    chunk_fuel_profile_tick, spawn_chunk_fuel_profile_on_new_chunk,
};

use bevy::prelude::*;

use crate::sim::effects::SimEffectSystemSet;
use crate::systems::chunk_environment_set::ChunkEnvironmentSet;
use chunk_fire_overlay::spawn_chunk_fire_overlay_on_matrix;
use chunk_smoke_field::spawn_chunk_smoke_field_on_new_chunk;
use chunk_surface_fire::spawn_chunk_surface_fire_on_new_chunk;
use fire_light_emission::{
    maintain_fire_light_emission_from_surface_fire, update_fire_light_emission_flicker,
};

pub struct FirePlugin;

impl Plugin for FirePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ecology_metrics::FireEcologyStats>()
            .init_resource::<contents_spill::ContentsSpillBook>()
            .init_resource::<fire_department::FireDepartmentBook>()
            .init_resource::<fire_department::FireTargets>()
            .init_resource::<fire_department::FireHoses>()
            .add_message::<fire_department::FireDispatchRequest>()
            .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
            .init_resource::<crate::economy::resource_flow::AcceptedReleaseInbox>()
            .init_resource::<entity_exposure::FireCollapseQueue>()
            .init_resource::<entity_exposure::FireEntityExposureStats>()
            .init_resource::<entity_exposure::SiteBurnWashFrame>()
            .add_message::<ember_spot_ignition::EmberSpotIgnitionEvent>()
            .init_resource::<chunk_fire_overlay::FireColdChunks>()
            .add_systems(
                Update,
                (
                    spawn_chunk_surface_fire_on_new_chunk.in_set(ChunkEnvironmentSet::Fire),
                    spawn_chunk_smoke_field_on_new_chunk.in_set(ChunkEnvironmentSet::Fire),
                    spawn_chunk_fire_overlay_on_matrix.in_set(ChunkEnvironmentSet::Fire),
                    chunk_fire_overlay_tick.in_set(ChunkEnvironmentSet::Fire),
                    chunk_fire_edge_spread
                        .after(chunk_fire_overlay_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    ecology_metrics::finalize_fire_ecology_witness_frame
                        .after(chunk_fire_overlay_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    // VSS-T3-001: emit → SimEffect drain → apply (sole EmberSpot MessageWriter = drain).
                    emit_ember_spot_ignition_events
                        .after(chunk_fire_overlay_tick)
                        .before(SimEffectSystemSet::Drain)
                        .in_set(ChunkEnvironmentSet::Fire),
                    apply_ember_spot_ignitions
                        .after(SimEffectSystemSet::Drain)
                        .before(chunk_surface_fire_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    chunk_surface_fire_tick.in_set(ChunkEnvironmentSet::Fire),
                    maintain_fire_light_emission_from_surface_fire
                        .after(chunk_surface_fire_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    update_fire_light_emission_flicker
                        .after(maintain_fire_light_emission_from_surface_fire)
                        .in_set(ChunkEnvironmentSet::Fire),
                    // W7: ChunkSmokeField projected from AtmosphereFrame (atmosphere plugin), not Fire tick.
                    // TRIAGE-FIRE-PLAY-VIS-001 / VFX-ABSENT: product SimulationMap fire_heat
                    // follows real sim heat (was exported but never scheduled → dead overlay).
                    sync_sim_map_fire_overlay_when_sim_has_heat
                        .after(chunk_fire_overlay_tick)
                        .run_if(in_state(crate::engine::states::BaseState::Simulation)),
                    // FIRE-ENTITY-1: site / formation exposure after overlay tick.
                    entity_exposure::ensure_site_fire_state
                        .after(chunk_fire_overlay_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::ensure_site_destructible_damage
                        .after(entity_exposure::ensure_site_fire_state)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::ensure_formation_fire_exposure
                        .after(chunk_fire_overlay_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::site_fire_exposure_tick
                        .after(entity_exposure::ensure_site_destructible_damage)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::stamp_formation_fire_exposure
                        .after(entity_exposure::ensure_formation_fire_exposure)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::apply_fire_collapse_demolish
                        .after(entity_exposure::site_fire_exposure_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::sync_site_burn_wash_frame
                        .after(entity_exposure::site_fire_exposure_tick)
                        .in_set(ChunkEnvironmentSet::Fire),
                    entity_exposure::apply_site_fire_ops_derate
                        .after(crate::entities::production::core::tick_manufacturing_nodes),
                ),
            )
            .add_systems(
                Update,
                (
                    fire_department::take_fire_requests_system,
                    fire_department::list_fires_system,
                    fire_department::run_fire_calls_system,
                    contents_spill::consume_accepted_releases_system,
                    fire_department::soak_ground_system,
                )
                    .chain()
                    .after(chunk_fire_overlay_tick)
                    .before(entity_exposure::site_fire_exposure_tick)
                    .in_set(ChunkEnvironmentSet::Fire),
            );
    }
}

#[cfg(test)]
mod fire_schedule_locks {
    #[test]
    fn sync_sim_map_fire_overlay_when_sim_has_heat_is_in_fire_schedule() {
        let src = include_str!("mod.rs");
        let plugin = src
            .split_once("impl Plugin for FirePlugin")
            .expect("FirePlugin")
            .1;
        let plugin = plugin
            .split("mod fire_schedule_locks")
            .next()
            .unwrap_or(plugin);
        let code: String = plugin
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let idx = code
            .find("sync_sim_map_fire_overlay_when_sim_has_heat")
            .expect("sync_sim_map_fire_overlay_when_sim_has_heat missing from FirePlugin");
        let window = &code[idx..(idx + 180).min(code.len())];
        assert!(
            window.contains(".after(chunk_fire_overlay_tick)"),
            "sync_sim_map_fire_overlay_when_sim_has_heat must be scheduled after chunk_fire_overlay_tick"
        );
    }
}
