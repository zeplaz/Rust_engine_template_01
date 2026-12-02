//! `ScenarioStep::UnlockResearch` → research command queue (PLAN-DRONE-FAMILIES DR-2).
//!
//! Scenario owns the step; research domain is the sole writer of [`ResearchCapabilityBook`].

use bevy::prelude::*;

use crate::research::ResearchCommandQueue;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// When `UnlockResearch` is at the front of the script, enqueue a force-unlock and pop the step.
pub fn run_unlock_research_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut queue: Option<ResMut<ResearchCommandQueue>>,
) {
    let Some(ScenarioStep::UnlockResearch {
        capability_id,
        faction_slot,
    }) = host.pending_steps.front()
    else {
        return;
    };
    let (id, slot) = (capability_id.clone(), *faction_slot);
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);

    let Some(queue) = queue.as_mut() else {
        host.execution_log.push(format!(
            "UnlockResearch skipped (no ResearchCommandQueue): {id} slot={slot}"
        ));
        return;
    };
    queue.unlock(slot, id.clone());
    host.execution_log
        .push(format!("UnlockResearch: {id} faction_slot={slot}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::{ids, ResearchCapabilityBook, apply_research_commands_system};
    use crate::scenario::scenario_steps::ScenarioStep;
    use std::collections::VecDeque;

    #[test]
    fn unlock_research_step_enqueues_and_applies() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ResearchCapabilityBook::default())
            .init_resource::<ResearchCommandQueue>()
            .insert_resource(EngineScriptHost {
                pending_steps: VecDeque::from([ScenarioStep::UnlockResearch {
                    capability_id: ids::MANUF_CRUISE_LINE.into(),
                    faction_slot: 0,
                }]),
                running: true,
                ..Default::default()
            })
            .add_systems(
                Update,
                (run_unlock_research_step_system, apply_research_commands_system).chain(),
            );
        app.update();
        assert!(app
            .world()
            .resource::<ResearchCapabilityBook>()
            .unlocked(ids::MANUF_CRUISE_LINE));
        assert!(app
            .world()
            .resource::<EngineScriptHost>()
            .pending_steps
            .is_empty());
    }
}
