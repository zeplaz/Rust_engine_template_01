//! `ScenarioStep::DamageEquipment` / `RepairEquipment` — deterministic equipment outage events.
//! Pushes requests only; `StudioEquipmentState` is written solely by its apply system.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::construction::studio_equipment_state::{
    StudioEquipmentRequest, StudioEquipmentRequestKind, StudioEquipmentRequestQueue,
    StudioEquipmentState,
};
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase};

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

pub fn run_equipment_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    sites: Query<(Entity, &PlannedSite, Option<&ConstructionSite>, Option<&StudioEquipmentState>)>,
    mut warned: Local<HashSet<(String, String)>>,
) {
    let (catalog_id, instance_id, kind, label) = match host.pending_steps.front() {
        Some(ScenarioStep::DamageEquipment { catalog_id, instance_id, amount }) => (
            catalog_id.clone(),
            instance_id.clone(),
            StudioEquipmentRequestKind::Damage(*amount),
            "DamageEquipment",
        ),
        Some(ScenarioStep::RepairEquipment { catalog_id, instance_id, amount }) => (
            catalog_id.clone(),
            instance_id.clone(),
            StudioEquipmentRequestKind::Repair(*amount),
            "RepairEquipment",
        ),
        _ => return,
    };

    // Several sites may share a catalog row (the Studio plot lays copies in different phases):
    // prefer an Operational site that owns the unit, then any site that owns it.
    let owns = |state: Option<&StudioEquipmentState>| state.is_some_and(|s| s.health(&instance_id).is_some());
    let mut candidates: Vec<_> = sites
        .iter()
        .filter(|(_, p, _, state)| {
            crate::scenario::script_host::scenario_catalog_matches(p.catalog_id.as_deref(), &catalog_id)
                && owns(*state)
        })
        .map(|(e, _, site, _)| (e, site.is_some_and(|s| s.phase == SiteConstructionPhase::Operational)))
        .collect();
    candidates.sort_by_key(|(e, operational)| (!operational, *e));
    let site = candidates.first().map(|(e, _)| *e);

    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    match site {
        Some(site) => {
            queue.push(StudioEquipmentRequest { site, instance_id: instance_id.clone(), kind, mark: None });
            host.execution_log
                .push(format!("{label} site={catalog_id} instance={instance_id}"));
        }
        None => {
            if warned.insert((catalog_id.clone(), instance_id.clone())) {
                warn!("{label}: unknown site {catalog_id} instance {instance_id} (skipped)");
            }
            host.execution_log
                .push(format!("{label}: unknown site {catalog_id} (skipped)"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_steps_parse_from_ron() {
        let text = r#"[
            DamageEquipment(catalog_id: "industrial_fuel_refinery", instance_id: "crude_1", amount: 1000),
            RepairEquipment(catalog_id: "industrial_fuel_refinery", instance_id: "crude_1", amount: 500),
        ]"#;
        let steps: Vec<ScenarioStep> = ron::from_str(text).expect("parse");
        assert!(matches!(steps[0], ScenarioStep::DamageEquipment { amount: 1000, .. }));
        assert!(matches!(steps[1], ScenarioStep::RepairEquipment { amount: 500, .. }));
    }
}
