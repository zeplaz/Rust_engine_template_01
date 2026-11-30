//! `ScenarioStep::StrikeOrder` → Fire Control package path (PLAN-FIRE-MISSION-CONTROL-v1).
//!
//! Same intent queue the fire panels write: Create → AddTarget → AssignAsset → Stage → Execute.
//! Emit lands on [`StrikeOrderQueue`] via `emit_fire_mission_launches_system`.

use bevy::prelude::*;

use crate::combat::fire_mission::{
    DeployState, FireCapable, FireControlUiState, FireDomain, PackageStatus, StrikePackageBook,
    StrikePackageIntent, StrikePackageIntentQueue,
};
use crate::combat::missile_supply::MissilePackage;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// True while a prior scripted package is still mid-pipeline.
///
/// Missing from the book after intents drain means Completed+GC (or never inserted) — ready.
#[must_use]
fn scripted_strike_in_flight(
    book: &StrikePackageBook,
    intents: &StrikePackageIntentQueue,
    log: &FireStrikeLog,
) -> bool {
    let Some(last) = log.0.last() else {
        return false;
    };
    if !intents.intents.is_empty() {
        return true;
    }
    match book
        .packages
        .iter()
        .find(|p| p.package_id == last.package_id)
    {
        Some(pkg) => !matches!(
            pkg.status,
            PackageStatus::Completed | PackageStatus::Aborted
        ),
        None => false,
    }
}

/// One scripted fire-control strike this run. Sole writer: [`run_scenario_fire_strike_system`].
#[derive(Clone, Debug, PartialEq)]
pub struct FireStrikeRecord {
    pub package_id: String,
    pub target_tile: (i32, i32),
    pub warhead: String,
    pub asset_bits: u64,
    pub callsign: String,
}

/// Scripted fire strikes this run (dump / review).
#[derive(Resource, Clone, Debug, Default)]
pub struct FireStrikeLog(pub Vec<FireStrikeRecord>);

/// Front `StrikeOrder` → StrikePackageIntentQueue on a ready missile TEL.
pub fn run_scenario_fire_strike_system(
    mut host: ResMut<EngineScriptHost>,
    mut intents: Option<ResMut<StrikePackageIntentQueue>>,
    book: Option<Res<StrikePackageBook>>,
    mut fire_ui: Option<ResMut<FireControlUiState>>,
    mut log: ResMut<FireStrikeLog>,
    mut tels: Query<(Entity, &mut FireCapable, Option<&MissilePackage>)>,
) {
    let Some(ScenarioStep::StrikeOrder {
        target_x,
        target_z,
        warhead,
    }) = host.pending_steps.front()
    else {
        return;
    };
    let (Some(intents), Some(book), Some(fire_ui)) =
        (intents.as_mut(), book.as_ref(), fire_ui.as_mut())
    else {
        // Fire Control not in this app — wait (do not pop) until a full sim mounts it.
        return;
    };

    // One scripted package at a time on the harness TEL — stampeding five Creates onto a
    // 4-round magazine left dam SP-0005 Waiting and DF-8 wave arrival at 0 (playcheck 11-30).
    if scripted_strike_in_flight(book, intents, &log) {
        return;
    }

    // Prefer a missile-domain TEL that still has cruise ammo; else any FireCapable missile.
    let mut best: Option<(Entity, String, u32)> = None;
    for (entity, fc, missiles) in tels.iter() {
        if !matches!(fc.domain, FireDomain::Missile) {
            continue;
        }
        let ammo = missiles.map(|m| m.counts.iter().sum::<u32>()).unwrap_or(0);
        let better = match &best {
            None => true,
            Some((_, _, a)) => ammo > *a,
        };
        if better {
            best = Some((entity, fc.callsign.clone(), ammo));
        }
    }
    let Some((tel, callsign, ammo)) = best else {
        // Wait until bootstrap attaches FireCapable (harness spawns AirDefense + MissilePackage).
        return;
    };
    if ammo == 0 {
        host.execution_log.push(format!(
            "StrikeOrder FIRE-CTRL blocked: TEL {callsign} empty magazine"
        ));
        // Pop so the scenario cannot hang forever on a dry TEL.
        host.pending_steps.pop_front();
        host.current_step_index = host.current_step_index.saturating_add(1);
        return;
    }

    let (tx, tz, wh) = (*target_x, *target_z, warhead.clone());
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);

    // Scripted pad is already hot — skip 90s deploy so DF-7 impact timing stays on the timeline.
    if let Ok((_, mut fc, _)) = tels.get_mut(tel) {
        fc.deploy_state = DeployState::Deployed;
        fc.deploy_timer_sec = 0.0;
        fc.move_goal_xz = None;
    }

    let package_id = format!("SP-{:04}", book.next_package_seq.saturating_add(1));
    let target_id = format!("T-{:02}", book.next_target_seq.saturating_add(1));
    let tm = TILE_METRES_GAMEPLAY;
    let pos = [tx as f32 * tm, tz as f32 * tm];
    let asset = tel.to_bits();

    intents.push(StrikePackageIntent::Create {
        name: format!("SCN-{tx}-{tz}"),
        domain: FireDomain::Missile,
    });
    intents.push(StrikePackageIntent::AddTarget {
        package_id: package_id.clone(),
        position: pos,
        area_radius: 0.0,
    });
    intents.push(StrikePackageIntent::SetTargetWarhead {
        package_id: package_id.clone(),
        target_id: target_id.clone(),
        warhead_id: wh.clone(),
    });
    intents.push(StrikePackageIntent::AssignAsset {
        package_id: package_id.clone(),
        asset,
        assigned: true,
    });
    intents.push(StrikePackageIntent::Stage {
        package_id: package_id.clone(),
    });
    intents.push(StrikePackageIntent::OverrideWeatherHold {
        package_id: package_id.clone(),
        enabled: true,
    });
    intents.push(StrikePackageIntent::Execute {
        package_id: package_id.clone(),
    });
    intents.push(StrikePackageIntent::Select {
        package_id: Some(package_id.clone()),
    });

    fire_ui.panel_open = true;
    fire_ui.domain_filter = Some(FireDomain::Missile);

    host.execution_log.push(format!(
        "StrikeOrder FIRE-CTRL: {package_id} → ({tx},{tz}) warhead={wh} via {callsign} (panel open)"
    ));
    log.0.push(FireStrikeRecord {
        package_id,
        target_tile: (tx, tz),
        warhead: wh,
        asset_bits: asset,
        callsign,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::missile_supply::MissilePackage;
    use crate::combat::capability_toe::MissileClass;

    #[test]
    fn predicts_next_package_and_target_ids() {
        let book = StrikePackageBook::default();
        assert_eq!(
            format!("SP-{:04}", book.next_package_seq.saturating_add(1)),
            "SP-0001"
        );
        assert_eq!(
            format!("T-{:02}", book.next_target_seq.saturating_add(1)),
            "T-01"
        );
    }

    #[test]
    fn missile_package_total_nonzero_for_cruise() {
        let p = MissilePackage::with_count(MissileClass::GenericCruise, 4);
        assert_eq!(p.counts.iter().sum::<u32>(), 4);
    }

    #[test]
    fn scripted_strike_waits_while_prior_active_clears_when_missing() {
        let book = StrikePackageBook::default();
        let intents = StrikePackageIntentQueue::default();
        let log = FireStrikeLog::default();
        assert!(!scripted_strike_in_flight(&book, &intents, &log));

        let log = FireStrikeLog(vec![FireStrikeRecord {
            package_id: "SP-0001".into(),
            target_tile: (0, 0),
            warhead: "medium".into(),
            asset_bits: 0,
            callsign: "TEL".into(),
        }]);
        // Intents still draining → hold.
        let mut intents = StrikePackageIntentQueue::default();
        intents.push(StrikePackageIntent::Select { package_id: None });
        assert!(scripted_strike_in_flight(&book, &intents, &log));
        // No intents, package GC'd/absent → ready for next StrikeOrder.
        let intents = StrikePackageIntentQueue::default();
        assert!(!scripted_strike_in_flight(&book, &intents, &log));
    }
}
