use bevy::prelude::*;

use crate::systems::sim_control::SimControlSystemSet;

use super::script_host::drain_script_steps;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScenarioScriptSystemSet {
    DrainScenarioSteps,
}

pub struct ScenarioRunnerPlugin;

impl Plugin for ScenarioRunnerPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            Update,
            ScenarioScriptSystemSet::DrainScenarioSteps.before(SimControlSystemSet::AdvanceSimTick),
        );

        app.init_resource::<super::place_corridor::CorridorPlacementLog>();
        app.init_resource::<super::fire_strike::FireStrikeLog>();
        app.init_resource::<super::standing_haul::StandingHaulLog>();
        app.init_resource::<super::launch_salvo::LaunchSalvoBook>();
        // Declare messages so the runner stands alone in minimal test apps.
        app.add_message::<crate::strategic::CommitConstructionSiteEvent>();
        app.add_message::<crate::construction::DamControlRequest>();
        app.add_message::<crate::construction::PlacementCheckedCommitRequest>();
        app.add_message::<crate::construction::corridor_link::CorridorLinkRequest>();
        app.add_message::<crate::construction::corridor_link::CorridorLinkCommand>();
        app.add_message::<crate::construction::land_clearing::LandClearingRequest>();
        app.add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>();
        app.add_message::<crate::construction::corridor_works::yard_reach::YardSearchCommand>();
        app.add_message::<super::ScenarioStageMarked>();
        app.add_systems(
            Update,
            (
                super::script_host::gate_wait_until_site_operational_system,
                super::script_host::gate_wait_until_reservoir_full_system,
                super::place_corridor::run_place_corridor_step_system,
                super::place_corridor::run_link_corridor_step_system,
                super::place_corridor::run_clear_area_step_system,
                super::fire_strike::run_scenario_fire_strike_system,
                super::standing_haul::run_scenario_standing_haul_system,
                (super::buy_machine::run_buy_machine_step_system, super::yard_search::run_yard_search_step_system, super::paint_lamps::run_paint_lamps_step_system),
                super::unlock_research::run_unlock_research_step_system,
                super::launch_salvo::run_launch_salvo_step_system,
                super::tie_grids::run_tie_grids_step_system,
                super::operate_switch::run_operate_switch_step_system,
                super::operate_switch::resolve_pending_normally_open_tie_system,
                super::set_plant_fuel::run_set_plant_fuel_step_system,
                super::scale_load_demand::run_scale_load_demand_step_system,
                super::equipment_step::run_equipment_step_system
                    .before(crate::construction::studio_equipment_state::StudioEquipmentSet::Apply),
                super::hookup_grid::run_hookup_grid_step_system,
                super::repair_site::run_repair_site_step_system,
                drain_script_steps,
            )
                .chain()
                .in_set(ScenarioScriptSystemSet::DrainScenarioSteps),
        );
        app.init_resource::<super::operate_switch::PendingNormallyOpenTie>();
        app.init_resource::<crate::construction::studio_equipment_state::StudioEquipmentRequestQueue>();
        app.add_systems(
            Update,
            (
                super::launch_salvo::tick_launch_salvo_book_system,
                super::launch_salvo::sync_air_defense_leak_counters_system,
            )
                .chain()
                .after(SimControlSystemSet::AdvanceSimTick),
        );
        // Latch Completed the same frame status flips; Delete applies next frame.
        app.add_systems(
            Update,
            super::fire_strike::tally_scripted_strike_completions_system
                .after(crate::combat::fire_mission::dispatch_strike_packages_system)
                .before(crate::combat::fire_mission::gc::gc_one_shot_strike_packages_system),
        );
    }
}
