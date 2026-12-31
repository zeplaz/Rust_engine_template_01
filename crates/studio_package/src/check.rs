//! The enforcing validator: a package directory in, a list of stable verdicts out.

use crate::verdict::{ids, verdict};
use crate::{Bay, ConnectorRow, EquipmentRow, Limits, Verdict};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

/// The check result: `ok` plus every violation (empty when the package is accepted).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CheckReport {
    pub ok: bool,
    pub verdicts: Vec<Verdict>,
}

fn dim(value: Option<&Value>) -> Option<u32> {
    value.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

/// Check ordered connector identities and geometry without loading the kit library.
pub fn connector_pin_verdicts(bays: &Value, width: u32, depth: u32) -> Vec<Verdict> {
    let mut verdicts = Vec::new();
    let Some(rows) = bays.get("connectors").and_then(Value::as_array) else { return verdicts };
    let equipment = bays.get("equipment").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    for (i, row) in rows.iter().enumerate().filter(|(_, row)| row.get("pins").is_some()) {
        let check = || -> Result<(), String> {
            let connector: ConnectorRow = serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
            if i >= 200 || !connector.valid_geometry(width, depth) {
                return Err("invalid connector geometry".into());
            }
            let Some([start, end]) = connector.pins else {
                return Err("expected two ordered endpoint pins".into());
            };
            if start == end {
                return Err("expected two distinct equipment ports".into());
            }
            for pin in [start, end] {
                if [&pin.instance_id, &pin.piece_id, &pin.port_id].iter().any(|s| s.trim().is_empty()) {
                    return Err("endpoint pin has an empty identity".into());
                }
                let mut matching = equipment.iter().filter(|r| r["instance_id"].as_str() == Some(pin.instance_id.as_str()));
                let found = matching.next().and_then(|row| serde_json::from_value::<EquipmentRow>(row.clone()).ok());
                let Some(found) = found.filter(|r| matching.next().is_none() && r.piece_id == pin.piece_id) else {
                    return Err(format!("stale or ambiguous equipment instance {:?}", pin.instance_id));
                };
                if found.x >= width || found.y >= depth || found.turn >= 4 {
                    return Err(format!("invalid placement for instance {:?}", pin.instance_id));
                }
            }
            Ok(())
        };
        if let Err(reason) = check() {
            verdicts.push(verdict(ids::CONNECTOR_PINS, format!("connector {}: {reason}", i + 1)));
        }
    }
    verdicts
}

/// Validate the `building_bays.json` of `dir` against `limits`.
///
/// `Err` is reserved for I/O and JSON-parse failures of the package file itself; limit failures
/// are reported as verdicts. Unknown schema values are rejected with `schema.version` and never
/// fall back to "whatever parses" (PAR-SCHEMA rule 5).
pub fn check_package(dir: &Path, limits: &Limits) -> Result<CheckReport, String> {
    let path = dir.join("building_bays.json");
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bays: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok(check_bays(&bays, limits))
}

/// Validate an already-parsed `building_bays.json` document (no I/O). Pure function shared by the
/// check binary and the render loader, so both surfaces report the same verdicts.
#[must_use]
pub fn check_bays(bays: &Value, limits: &Limits) -> CheckReport {
    let mut verdicts = Vec::new();

    // Schema version gate.
    let schema = bays.get("schema").and_then(Value::as_str).unwrap_or("");
    if !limits.accepted_schemas.iter().any(|s| s == schema) {
        verdicts.push(verdict(
            ids::SCHEMA_VERSION,
            format!("unknown schema {schema:?}; accepted: {}", limits.accepted_schemas.join(", ")),
        ));
        return CheckReport { ok: false, verdicts };
    }
    // Layout constants identify the accepted version.
    if bays.get("bay_m").and_then(Value::as_u64) != Some(u64::from(limits.bay_m))
        || bays.get("storey_m").and_then(Value::as_u64) != Some(u64::from(limits.storey_m))
        || bays.get("tile_m").and_then(Value::as_u64) != Some(u64::from(limits.tile_m))
    {
        verdicts.push(verdict(
            ids::SCHEMA_VERSION,
            "unsupported bay layout (bay_m/storey_m/tile_m do not match the accepted schema)",
        ));
        return CheckReport { ok: false, verdicts };
    }

    // Footprint bounds: min per axis, then the total bay budget (replaces the fixed per-axis cap).
    let Some(width) = dim(bays.get("width")) else {
        verdicts.push(verdict(ids::FOOTPRINT, "missing or invalid width"));
        return CheckReport { ok: false, verdicts };
    };
    let Some(depth) = dim(bays.get("depth")) else {
        verdicts.push(verdict(ids::FOOTPRINT, "missing or invalid depth"));
        return CheckReport { ok: false, verdicts };
    };
    if width < limits.footprint.min_bays_per_axis || depth < limits.footprint.min_bays_per_axis {
        verdicts.push(verdict(
            ids::FOOTPRINT,
            format!(
                "footprint {width}x{depth} bays is smaller than the {}-bay-per-axis minimum",
                limits.footprint.min_bays_per_axis
            ),
        ));
    }
    let total = u64::from(width) * u64::from(depth);
    if total > limits.footprint.max_total_bays {
        verdicts.push(verdict(
            ids::FOOTPRINT,
            format!(
                "footprint {width}x{depth} bays ({total} bays) exceeds the {}-bay budget",
                limits.footprint.max_total_bays
            ),
        ));
    }

    // Cells.
    let cells: Vec<Bay> = match serde_json::from_value(bays.get("cells").cloned().unwrap_or(Value::Null)) {
        Ok(c) => c,
        Err(e) => {
            verdicts.push(verdict(ids::MASKS, format!("invalid cells: {e}")));
            return CheckReport { ok: false, verdicts };
        }
    };
    if cells.is_empty() {
        verdicts.push(verdict(ids::MASKS, "empty layout"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut max_floors = 0u32;
    for (i, c) in cells.iter().enumerate() {
        if c.column != i as u32
            || c.x >= width
            || c.y >= depth
            || c.bay_in_tile != [c.x % limits.footprint.bays_per_tile, c.y % limits.footprint.bays_per_tile]
            || !seen.insert((c.x, c.y))
            || c.entrance_face.is_some_and(|f| f > 3)
        {
            verdicts.push(verdict(ids::MASKS, format!("invalid bay {i}")));
        }
        if c.floors == 0 || c.floors > limits.storeys {
            verdicts.push(verdict(
                ids::STOREYS,
                format!("bay {i} has {} storeys, over the {}-storey limit", c.floors, limits.storeys),
            ));
        }
        max_floors = max_floors.max(c.floors);
    }

    // Lights: total pool, then aimed (spot) budget.
    if let Some(rows) = bays.get("lights").and_then(Value::as_array) {
        // A Marker only glows: it takes no real light.
        let real: Vec<&Value> = rows.iter().filter(|r| r.get("size").and_then(Value::as_str) != Some("Marker")).collect();
        if real.len() as u32 > limits.light_pool {
            verdicts.push(verdict(
                ids::LIGHT_POOL,
                format!("{} lights exceed the {}-light pool", real.len(), limits.light_pool),
            ));
        }
        let aimed = real.iter().filter(|r| r.get("aim_deg").is_some()).count();
        if aimed as u32 > limits.spot_slots {
            verdicts.push(verdict(
                ids::SPOT_SLOTS,
                format!("{aimed} aimed (spot) lights exceed the {}-slot spot budget", limits.spot_slots),
            ));
        }
    }

    // Emission mask rule: lamp_row must equal max floors * bays per tile.
    if let Some(emission) = bays.get("emission") {
        let expected = max_floors * limits.footprint.bays_per_tile;
        let lamp_row = dim(emission.get("lamp_row"));
        if lamp_row != Some(expected) {
            verdicts.push(verdict(
                ids::MASKS,
                format!("incorrect roof row: expected {expected}, got {}", lamp_row.map_or("missing".into(), |n| n.to_string())),
            ));
        }
    }

    verdicts.extend(connector_pin_verdicts(bays, width, depth));
    CheckReport { ok: verdicts.is_empty(), verdicts }
}

