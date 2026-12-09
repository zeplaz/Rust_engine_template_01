//! Per-frame snapshot of sim readouts shown in the context tray (alerts / intel / logistics / build tabs).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::PendingConstructionQueue;
use crate::gui::construction_growth_inspector::EcologyGrowthHint;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::render::{FireAtmosphereAggregate, GpuRepresentationMetrics};
use crate::strategic::{
    ActiveMissions, CityPlanningHints, FractureProbabilityOverlay, LogisticsAiRuntime,
    OperationalTheaterSummary, StrategicOverlayDisplayPolicy, WorldFields, WorldReadSnapshot,
};
use crate::systems::sim_control::{SimControlState, SimTick};

/// Snapshot for the context tray — refreshed each frame from ops-strip sources.
#[derive(Resource, Clone, Debug, Default)]
pub struct HudInfoLiveData {
    pub sim_tick: u64,
    pub sim_paused: bool,
    pub sim_speed: f32,
    pub economic_pressure: f32,
    pub instability_index: f32,
    pub resource_scarcity: f32,
    pub public_sentiment: f32,
    pub logistics_congestion: f32,
    pub logistics_edge_damage: f32,
    pub logistics_stockpile: f32,
    pub logistics_industrial: f32,
    pub routes_layer_on: bool,
    pub mean_logistics_strength: f32,
    pub mean_threat_slot0: f32,
    pub contested_chunks: u32,
    pub transport_edges: u32,
    pub planning_site_score: f32,
    pub planning_rebuild_pressure: f32,
    pub fracture_mean: f32,
    pub fracture_max: f32,
    pub mission_count: usize,
    pub mission_hint: String,
    pub theater_faction_slots: usize,
    pub pending_total: usize,
    pub pending_unapproved: usize,
    pub fire_smoke_density: f32,
    pub fire_heat_energy: f32,
    pub fire_particle_rows: u32,
    pub focus_has_site: bool,
    pub ecology_program_chunks: u32,
    pub ecology_unique_presets: u32,
    pub ecology_topology_kinds: u32,
}

/// Sim clock / pause / speed — one domain.
#[derive(SystemParam)]
pub(crate) struct HudSimClock<'w> {
    tick: Res<'w, SimTick>,
    ctrl: Res<'w, SimControlState>,
}

/// World field + read snapshot surface.
#[derive(SystemParam)]
pub(crate) struct HudWorldSurface<'w> {
    world_fields: Option<Res<'w, WorldFields>>,
    world_read: Option<Res<'w, WorldReadSnapshot>>,
}

/// Strategic / theater / logistics / missions overlays.
#[derive(SystemParam)]
pub(crate) struct HudStrategicSurface<'w> {
    theater: Option<Res<'w, OperationalTheaterSummary>>,
    logistics: Option<Res<'w, LogisticsAiRuntime>>,
    missions: Option<Res<'w, ActiveMissions>>,
    fracture: Option<Res<'w, FractureProbabilityOverlay>>,
    policy: Option<Res<'w, StrategicOverlayDisplayPolicy>>,
    planning: Option<Res<'w, CityPlanningHints>>,
}

/// Fire atmosphere + GPU particle metrics + ecology growth hint.
#[derive(SystemParam)]
pub(crate) struct HudFireEcologySurface<'w> {
    fire_atm: Option<Res<'w, FireAtmosphereAggregate>>,
    metrics: Option<Res<'w, GpuRepresentationMetrics>>,
    ecology: Option<Res<'w, EcologyGrowthHint>>,
}

/// Construction pending queue + logistics focus pick.
#[derive(SystemParam)]
pub(crate) struct HudConstructionFocus<'w> {
    pending: Option<Res<'w, PendingConstructionQueue>>,
    focus: Option<Res<'w, HudLogisticsFocus>>,
}

pub(crate) fn sync_hud_info_live_data(
    sim: HudSimClock,
    world: HudWorldSurface,
    strategic: HudStrategicSurface,
    fire_eco: HudFireEcologySurface,
    construction: HudConstructionFocus,
    mut live: ResMut<HudInfoLiveData>,
) {
    live.sim_tick = sim.tick.0;
    live.sim_paused = sim.ctrl.paused;
    live.sim_speed = sim.ctrl.speed;
    if let Some(w) = world.world_fields.as_deref() {
        live.economic_pressure = w.economic_pressure;
        live.instability_index = w.instability_index;
        live.resource_scarcity = w.resource_scarcity;
        live.public_sentiment = w.public_sentiment;
    }
    if let Some(s) = world.world_read.as_deref() {
        live.mean_logistics_strength = s.mean_logistics_strength;
        live.mean_threat_slot0 = s.mean_threat_slot0;
        live.contested_chunks = s.contested_chunk_count;
        live.transport_edges = s.transport_edge_count;
    }
    if let Some(l) = strategic.logistics.as_deref() {
        live.logistics_congestion = l.congestion_proxy;
        live.logistics_edge_damage = l.mean_edge_damage;
        live.logistics_stockpile = l.stockpile_fill_ratio;
        live.logistics_industrial = l.industrial_output_proxy;
    }
    live.routes_layer_on = strategic
        .policy
        .as_deref()
        .map(|p| p.apply_routing_congestion)
        .unwrap_or(false);
    if let Some(t) = strategic.theater.as_deref() {
        live.theater_faction_slots = t.active_faction_slots;
        live.mean_threat_slot0 = t.mean_threat_by_slot[0];
    }
    if let Some(p) = strategic.planning.as_deref() {
        live.planning_site_score = p.last_best_site_score;
        live.planning_rebuild_pressure = p.adaptive_rebuild_pressure;
    }
    if let Some(f) = strategic.fracture.as_deref() {
        live.fracture_mean = f.mean_heuristic;
        live.fracture_max = f.max_heuristic;
    }
    live.mission_count = strategic
        .missions
        .as_deref()
        .map(|m| m.missions.len())
        .unwrap_or(0);
    live.mission_hint = strategic
        .missions
        .as_deref()
        .and_then(|m| {
            m.missions.first().and_then(|row| {
                row.success_readout_label
                    .as_deref()
                    .or(row.objectives.first().map(|o| o.label.as_str()))
            })
        })
        .unwrap_or("—")
        .to_string();
    if let Some(q) = construction.pending.as_deref() {
        live.pending_total = q.entries.len();
        live.pending_unapproved = q.entries.iter().filter(|e| !e.approved).count();
    }
    if let Some(f) = fire_eco.fire_atm.as_deref() {
        live.fire_smoke_density = f.smoke_density;
        live.fire_heat_energy = f.heat_energy;
    }
    live.fire_particle_rows = fire_eco
        .metrics
        .as_deref()
        .map(|m| m.particle_rows)
        .unwrap_or(0);
    live.focus_has_site = construction
        .focus
        .as_deref()
        .and_then(|f| f.tracked_entity)
        .is_some();
    if let Some(h) = fire_eco.ecology.as_deref() {
        live.ecology_program_chunks = h.program_chunks;
        live.ecology_unique_presets = h.unique_presets;
        live.ecology_topology_kinds = h.topology_kind_count;
    }
}

pub struct HudLiveDataPlugin;

impl Plugin for HudLiveDataPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudInfoLiveData>().add_systems(
            PreUpdate,
            sync_hud_info_live_data.run_if(in_simulation_or_editor),
        );
    }
}
