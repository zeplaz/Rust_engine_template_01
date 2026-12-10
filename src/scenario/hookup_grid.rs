//! `ScenarioStep::HookupGrid` (PLAN-POWER-GRID-v2, dam + town proof): one hookup-planner pass for
//! a faction slot over all its sites, so a plant committed mid-run (the dam's hydro powerhouse)
//! is tied into that faction's grid. Same planner and same two funnels as the prebuilt grid
//! ([`plan_power_hookup`] → yard site commits + [`PowerLineRequest`]s); no scenario-only wiring.

use bevy::prelude::*;

use crate::construction::{
    hookup_commands, plan_power_hookup, PowerHookupInputs, PowerLineRequest, PowerLineSource,
};
use crate::economy::logistics::orders::FactionSlot;
use crate::strategic::CommitConstructionSiteEvent;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// Frames to wait for an untied operational plant (activation can lag the site going
/// Operational) before the step gives up and moves on with a log line.
const HOOKUP_WAIT_FRAMES: u32 = 600;

/// When `HookupGrid` is at the front of the script: plan once the slot has an operational plant
/// not yet tied to a substation, emit the planner's actions, pop the step.
pub fn run_hookup_grid_step_system(
    mut host: ResMut<EngineScriptHost>,
    inputs: PowerHookupInputs,
    slots: Query<&FactionSlot>,
    mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>,
    mut lines: Option<ResMut<Messages<PowerLineRequest>>>,
    mut waited: Local<u32>,
) {
    let Some(ScenarioStep::HookupGrid { owner_slot, stand_built }) = host.pending_steps.front() else {
        *waited = 0;
        return;
    };
    let (owner_slot, stand_built) = (*owner_slot, *stand_built);
    // Sites without a FactionSlot owner are the local player's (slot 0), as elsewhere.
    let owner = inputs
        .owners(|_| true)
        .into_iter()
        .find(|o| slots.get(*o).map_or(0, |s| s.0) == owner_slot);
    let plan = owner.map(|o| {
        let view = inputs.view(o, |_| true);
        let untied = view.plants.iter().filter(|p| !view.tied_plants.contains(&p.id)).count();
        (o, untied, plan_power_hookup(&view, &inputs.tuning()))
    });
    let ready = plan.as_ref().is_some_and(|(_, untied, _)| *untied > 0);
    *waited += 1;
    if !ready && *waited < HOOKUP_WAIT_FRAMES {
        return;
    }
    let mut msg = format!("HookupGrid: slot {owner_slot} — nothing to wire");
    if let Some((o, untied, actions)) = plan.filter(|(_, _, a)| !a.is_empty()) {
        let source = if stand_built { PowerLineSource::Prebuilt } else { PowerLineSource::Scenario };
        let (sites, reqs) = hookup_commands(&actions, o, owner_slot, source, |c| inputs.archetype_of(c));
        msg = format!(
            "HookupGrid: slot {owner_slot} untied_plants={untied} yards={} lines={}",
            sites.len(),
            reqs.len()
        );
        if let Some(c) = commits.as_deref_mut() {
            c.write_batch(sites);
        }
        if let Some(l) = lines.as_deref_mut() {
            l.write_batch(reqs);
        }
    }
    info!(target: "scenario::hookup_grid", "{msg}");
    host.execution_log.push(msg);
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    *waited = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The full dam-valley proof keeps every piece in order: towns + tie at start, the dam built
    /// by logistics and tied in after it is operational, impound -> operate -> hydro snap, then
    /// interconnect, coal cut, crest strike, town strikes and the AI recovery snap.
    #[test]
    fn dam_valley_full_scenario_orders_dam_hydro_and_power_stages() {
        let text = std::fs::read_to_string("assets/scenarios/tests/dam_valley_full.scenario.ron")
            .expect("full scenario");
        let file: crate::scenario::ScenarioFileV1 = ron::from_str(&text).expect("full scenario parses");
        let map = file.map.expect("map block");
        assert!(map.prebuilt_power_grid);
        let pos = |want: &dyn Fn(&ScenarioStep) -> bool| {
            file.steps.iter().position(|s| want(s)).expect("step present")
        };
        let stage = |name: &'static str| {
            pos(&move |s| matches!(s, ScenarioStep::MarkStage { name: n } if n == name))
        };
        let commit_dam = pos(&|s| {
            matches!(s, ScenarioStep::CommitSite { catalog_id: Some(c), .. } if c == "dam_embankment_hydro_v1")
        });
        let dam_ready = pos(&|s| matches!(s, ScenarioStep::WaitUntilSiteOperational { .. }));
        let hookup = pos(&|s| matches!(s, ScenarioStep::HookupGrid { owner_slot: 0, .. }));
        let order = [
            stage("P0Separate"),
            commit_dam,
            dam_ready,
            hookup,
            stage("S2Impound"),
            stage("S4Operate"),
            stage("PHydro"),
            stage("P1Tie"),
            stage("P1cCutCoal"),
            stage("S5Strike"),
            stage("PDamStrike"),
            stage("P2StrikeAiPlant"),
            stage("P3StrikeTown"),
            stage("P4AiRecover"),
        ];
        assert!(order.windows(2).all(|w| w[0] < w[1]), "stage order: {order:?}");
        let strikes = file.steps.iter().filter(|s| matches!(s, ScenarioStep::StrikeOrder { .. })).count();
        let missiles: u32 = map.formations.iter().filter_map(|f| f.missiles).sum();
        assert!(missiles as usize > strikes, "fire unit carries {missiles} for {strikes} strikes");
    }
}
