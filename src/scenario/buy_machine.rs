//! `ScenarioStep::BuyMachine`: a scripted player order for a construction machine, bought at the
//! nearest depot at its usual price.

use bevy::prelude::*;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;
use super::standing_haul::nearest_site;
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;

/// Front `BuyMachine` → order once the depot there has its yard.
pub fn run_buy_machine_step_system(
    mut host: ResMut<EngineScriptHost>,
    snap: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let Some(ScenarioStep::BuyMachine { at, kind }) = host.pending_steps.front() else { return };
    let kind = *kind;
    let Some(snap) = snap else { return };
    let Some(home) = nearest_site(&snap.0, OwnerId::PLAYER, at, false) else { return };
    if !snap.0.machine_yards.iter().any(|y| y.site == home) {
        return;
    }
    requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuyMachine { owner: OwnerId::PLAYER, home, kind }));
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    host.execution_log.push(format!("BuyMachine: {} at site {}", kind.label(), home.0));
}
