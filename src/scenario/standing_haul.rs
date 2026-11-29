//! `ScenarioStep::StandingHaul` — scripted yard/depot freight so DamFlood's train actually moves.
//!
//! Resolves nearest logistics sites to the given tiles and enqueues the same
//! [`LogisticsOrderRequest`]s a player/AI would (stock → one-off or standing + demand).

use bevy::prelude::*;

use crate::economy::logistics::orders::model::{
    CargoKind, ConsumerKind, OwnerId, Priority, SiteId,
};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::economy::logistics::orders::SiteRailLegBook;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::scenario_steps::{ScenarioStep, ScenarioWorldTile};
use super::script_host::EngineScriptHost;

/// Give corridor works this many sim steps to open a rail leg before skipping the haul.
const RAIL_WAIT_TIMEOUT_STEPS: u64 = 2_400;

/// Scripted standing/one-off hauls this run (dump / review).
#[derive(Clone, Debug, PartialEq)]
pub struct StandingHaulRecord {
    pub source: u32,
    pub sink: u32,
    pub cargo: String,
    pub quantity: Option<u32>,
    pub used_rail: bool,
}

/// Sole writer: [`run_scenario_standing_haul_system`].
#[derive(Resource, Clone, Debug, Default)]
pub struct StandingHaulLog(pub Vec<StandingHaulRecord>);

/// Nearest site of `owner` to a world tile (metres).
fn nearest_site(
    snap: &crate::economy::logistics::orders::snapshot::LogisticsOrdersSnapshot,
    owner: OwnerId,
    tile: &ScenarioWorldTile,
    prefer_yard: bool,
) -> Option<SiteId> {
    let want = Vec2::new(
        tile.tile_x as f32 + 0.5,
        tile.tile_z as f32 + 0.5,
    ) * TILE_METRES_GAMEPLAY;
    let mut best: Option<(f32, SiteId)> = None;
    for s in snap.sites.iter().filter(|s| s.owner == owner) {
        if prefer_yard && s.role != SiteRole::Yard {
            continue;
        }
        let p = Vec2::from(s.world_xz);
        let d = p.distance_squared(want);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, s.id));
        }
    }
    best.map(|(_, id)| id)
}

/// Front `StandingHaul` → LogisticsOrderRequest once both ends exist (and rail when required).
pub fn run_scenario_standing_haul_system(
    mut host: ResMut<EngineScriptHost>,
    snap: Option<Res<LogisticsOrdersSnapshotRes>>,
    rail: Option<Res<SiteRailLegBook>>,
    clock: Option<Res<SimStepClock>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut log: ResMut<StandingHaulLog>,
    mut wait_since: Local<Option<u64>>,
) {
    let Some(ScenarioStep::StandingHaul {
        from,
        to,
        cargo,
        quantity,
        require_rail,
        stock_source,
        demand_target,
    }) = host.pending_steps.front()
    else {
        *wait_since = None;
        return;
    };
    let Some(snap) = snap else {
        return;
    };
    let now = clock.as_ref().map_or(0, |c| c.steps);
    let owner = OwnerId::PLAYER;
    let prefer_yard = *require_rail;
    let Some(source) = nearest_site(&snap.0, owner, from, prefer_yard) else {
        return;
    };
    let Some(sink) = nearest_site(&snap.0, owner, to, prefer_yard) else {
        return;
    };
    if source == sink {
        host.execution_log
            .push("StandingHaul: from/to resolved to the same site — skipped".into());
        host.pending_steps.pop_front();
        host.current_step_index = host.current_step_index.saturating_add(1);
        *wait_since = None;
        return;
    }
    let has_rail = rail
        .as_ref()
        .is_some_and(|r| r.legs.contains_key(&(source, sink)));
    if *require_rail && !has_rail {
        let start = wait_since.get_or_insert(now);
        if now.saturating_sub(*start) < RAIL_WAIT_TIMEOUT_STEPS {
            // Wait until SiteRailLegBook publishes the yard pair (corridor works supplied).
            return;
        }
        host.execution_log.push(format!(
            "StandingHaul: rail leg {}→{} missing after {RAIL_WAIT_TIMEOUT_STEPS} steps — skipped",
            source.0, sink.0
        ));
        host.pending_steps.pop_front();
        host.current_step_index = host.current_step_index.saturating_add(1);
        *wait_since = None;
        return;
    }

    let cargo_s = cargo.clone();
    let qty = *quantity;
    let stock = *stock_source;
    let demand = *demand_target;
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);

    if stock > 0 {
        requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SetStock {
            site: source,
            cargo: CargoKind::new(cargo_s.clone()),
            on_hand: stock,
        }));
    }
    if let Some(target) = demand.filter(|t| *t > 0) {
        requests.write(LogisticsOrderRequest(LogisticsOrderCommand::PublishDemand {
            site: sink,
            cargo: CargoKind::new(cargo_s.clone()),
            consumer: ConsumerKind::Depot,
            buffer_target: target,
            reorder_point: target / 2,
            draw_rate_per_min: 0,
            priority: Priority::Normal,
        }));
    }
    let cmd = match qty {
        Some(quantity) => LogisticsOrderCommand::CreateOneOffRun {
            owner,
            source,
            sink,
            cargo: CargoKind::new(cargo_s.clone()),
            quantity,
            priority: Priority::Normal,
            vehicle_cap: None,
        },
        None => LogisticsOrderCommand::CreateStandingLine {
            owner,
            source,
            sink,
            cargo: CargoKind::new(cargo_s.clone()),
            priority: Priority::Normal,
            vehicle_cap: None,
        },
    };
    requests.write(LogisticsOrderRequest(cmd));
    host.execution_log.push(format!(
        "StandingHaul {cargo_s}: site {} → {} (rail={has_rail}, qty={qty:?})",
        source.0, sink.0
    ));
    log.0.push(StandingHaulRecord {
        source: source.0,
        sink: sink.0,
        cargo: cargo_s,
        quantity: qty,
        used_rail: has_rail,
    });
    *wait_since = None;
}
