//! Scripted scenario execution (Wave 1+): `EngineScriptHost`, RON scenarios, `SimControlState` stepping, Wave 3 objectives.
//! Runbook: `prompts/guides/scenario_campaign_scripted_tools_runbook_v1.md`
//!
//! Example playthroughs (not sim domains): [`dam_flood`] configures general water/construction
//! for the DamFlood benchmark — see PLAN-SCENARIO-VS-SYSTEMS.

pub mod dam_flood;
pub mod fire_strike;
pub mod ignite;
pub mod objectives;
pub mod place_corridor;
pub mod road_lab_scene;
pub mod scenario_map;
pub mod scenario_plugin;
pub mod scenario_runner;
pub mod scenario_steps;
pub mod scenario_types;
pub mod script_host;
pub mod buy_machine;
pub mod paint_lamps;
pub mod yard_search;
pub mod standing_haul;
pub mod trigger_registry;
pub mod trigger_spec;
pub mod operate_switch;
pub mod scale_load_demand;
pub mod equipment_step;
pub mod repair_site;
pub mod set_plant_fuel;
pub mod hookup_grid;
pub mod tie_grids;
pub mod unlock_research;
pub mod launch_salvo;
pub mod validation;
pub mod studio_plot;
pub mod water_lab;

pub use dam_flood::DamFloodPlugin;

pub use objectives::{
    ObjectiveTargetRef, ScenarioObjectiveKindV1, ScenarioObjectiveMarker, ScenarioObjectiveV1,
};
pub use scenario_map::{
    apply_scenario_map_faction_start_system, apply_scenario_map_formations,
    apply_scenario_map_initial_sites, dam_flood_session_active, remember_scenario_map,
    LoadedScenarioMap, ScenarioMapV1,
};
pub use scenario_plugin::ScenarioScriptingPlugin;
pub use scenario_types::ScenarioFileV1;
pub use validation::{
    validate_scenario, ScenarioValidationReport, ScenarioValidationSeverity,
};

/// Emitted by [`ScenarioStep::MarkStage`]; scenario observers latch named stages.
#[derive(bevy::prelude::Message, Clone, Debug)]
pub struct ScenarioStageMarked {
    pub name: String,
    pub tick: u64,
}

#[cfg(test)]
mod tests;
