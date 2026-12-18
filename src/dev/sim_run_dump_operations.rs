//! Actual production deltas, kept separate from installed capacity projections.
use bevy::prelude::*;
use serde_json::json;
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::construction::studio_equipment_state::StudioEquipmentState;
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::refinery_operation::RefineryOperation;
use crate::scenario::ScenarioStageMarked;
use crate::economy::production_metrics::{FlowProductionMeasurements, ManufacturingProductionMeasurements};

pub fn dump_operations(
    arm: Res<SimDumpArm>,
    flow: Option<Res<FlowProductionMeasurements>>,
    manufacturing: Option<Res<ManufacturingProductionMeasurements>>,
    definitions: Query<&BuildingDefinitionRef>,
    sites_state: Query<(Option<&StudioEquipmentState>, Option<&RefineryOperation>)>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due { return; }
    let mut sites = Vec::new();
    for (owner, measurements) in [
        ("flow", flow.as_ref().map(|r| &r.by_entity)),
        ("manufacturing", manufacturing.as_ref().map(|r| &r.by_entity)),
    ] {
        let Some(measurements) = measurements else { continue; };
        for (entity, sample) in measurements {
            let Ok(definition) = definitions.get(*entity) else { continue; };
            let mut row = json!({"entity": entity.to_bits(), "catalog_id": definition.catalog_id,
                "owner": owner, "tick": sample.tick, "ticks": sample.ticks,
                "produced_by_tag": sample.produced_by_tag, "consumed_by_tag": sample.consumed_by_tag,
                // produced_by_tag values are resource units summed over `ticks` sim ticks
                // (rate_per_tick accumulation); per-tick = value / ticks. Window ends at `tick`;
                // dump elapsed sim step is the section `tick`.
                "unit_basis": "resource units summed over `ticks` sim steps"});
            if let Ok((state, refinery)) = sites_state.get(*entity) {
                apply_site_state(&mut row, state, refinery);
            }
            sites.push(row);
        }
    }
    sites.sort_by_key(|row| (row["catalog_id"].as_str().unwrap_or("").to_owned(), row["entity"].as_u64()));
    dump.put_value("studio_operations", json!({"tick": arm.tick, "sites": sites}));
}

/// Named scenario stages kept for the operations stage table (oldest dropped).
const OPERATIONS_STAGE_CAP: usize = 12;

/// Studio equipment / refinery snaps taken on each [`ScenarioStageMarked`].
#[derive(Resource, Debug, Default)]
pub struct OperationsStageSnapBook {
    pub stages: Vec<serde_json::Value>,
}

/// Adds `equipment` / `refinery` to a site row (shared by `studio_operations` and stage snaps).
fn apply_site_state(
    row: &mut serde_json::Value,
    state: Option<&StudioEquipmentState>,
    refinery: Option<&RefineryOperation>,
) {
    if let Some(state) = state {
        // Sorted by instance id (BTreeMap order). state: Online/Derated/Offline/Destroyed.
        let equipment: Vec<_> = state.instances().map(|(id, health)| json!({
            "instance_id": id, "health_permille": health,
            "state": state.operating(id).map(|s| format!("{s:?}"))})).collect();
        row["equipment"] = json!(equipment);
    }
    if let Some(op) = refinery {
        let [g, d, j, r] = op.shares_permille;
        row["refinery"] = json!({"feed": format!("{:?}", op.feed),
            "shares_permille": {"Gasoline": g, "Diesel": d, "JetFuel": j, "Residue": r},
            "capacity_permille": op.capacity_permille,
            "missing": op.missing, "offline": op.offline});
    }
}

/// On each scenario `MarkStage`, keep equipment + refinery state of every Studio site.
pub fn snap_operations_stages_on_mark_system(
    mut marks: MessageReader<ScenarioStageMarked>,
    sites: Query<(Entity, &BuildingDefinitionRef, Option<&StudioEquipmentState>, Option<&RefineryOperation>)>,
    mut book: ResMut<OperationsStageSnapBook>,
) {
    for mark in marks.read() {
        let mut rows: Vec<(u64, serde_json::Value)> = Vec::new();
        for (entity, definition, state, refinery) in &sites {
            if state.is_none() && refinery.is_none() { continue; }
            let mut row = json!({"catalog_id": definition.catalog_id});
            apply_site_state(&mut row, state, refinery);
            rows.push((entity.to_bits(), row));
        }
        rows.sort_by_key(|(bits, row)| (row["catalog_id"].as_str().unwrap_or("").to_owned(), *bits));
        let sites: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
        book.stages.push(json!({"stage": mark.name, "tick": mark.tick, "sites": sites}));
        if book.stages.len() > OPERATIONS_STAGE_CAP {
            book.stages.remove(0);
        }
    }
}

/// Writes the `operations_stages` section (named snaps collected during the run).
pub fn dump_operations_stages_section(
    arm: Res<SimDumpArm>,
    book: Res<OperationsStageSnapBook>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due { return; }
    dump.put_value("operations_stages", json!({
        "present": true, "count": book.stages.len(), "stages": book.stages}));
}
