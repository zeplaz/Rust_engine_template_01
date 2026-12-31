//! Chain history (data only — no verdicts): one row per dump of the power → production → logistics →
//! roads → front chain, so a strike's cascade can be followed over time. Reads **only the collected
//! dump sections** (`power`, `power_flow`, `economy`, `logistics`, `road_flow`, `front_supply`,
//! `combat`, `ground_delta`); it touches no domain state, so it is not a cross-domain system.
//! One section (`chain_history`). Chart: `tools/sim_review/chain_charts.py cascade`.

use bevy::prelude::*;
use serde_json::{json, Map, Value};

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};

/// Most rows kept; when full every second row is dropped (stride doubles), first and last stay.
pub const CHAIN_HISTORY_CAP: usize = 400;

/// Ring of chain rows (sole writer: [`dump_chain_history_section`]).
#[derive(Resource, Debug, Default)]
pub struct ChainHistory {
    pub rows: Vec<Value>,
}

impl ChainHistory {
    pub fn push(&mut self, row: Value) {
        self.rows.push(row);
        if self.rows.len() > CHAIN_HISTORY_CAP {
            let last = self.rows.pop();
            let mut i = 0_usize;
            self.rows.retain(|_| {
                i += 1;
                i % 2 == 1
            });
            self.rows.extend(last);
        }
    }
}

fn num(dump: &SimRunDump, section: &str, key: &str) -> Option<f64> {
    dump.get(section)?.get(key)?.as_f64()
}

/// One chain row from the sections already written this dump. Absent sections give absent keys,
/// so a chart can tell "no data" from zero.
#[must_use]
pub fn chain_row(dump: &SimRunDump, tick: u64) -> Value {
    let mut row = Map::new();
    row.insert("tick".into(), json!(tick));
    let mut put = |k: &str, v: Option<f64>| {
        if let Some(v) = v {
            row.insert(k.into(), json!(v));
        }
    };
    let mut dispatched_by_type = None;
    let mut island_samples = Vec::new();
    // Power.
    if dump.get("power_flow").and_then(|p| p.get("present")).and_then(Value::as_bool) == Some(true) {
        let by_type = dump.get("power_flow").and_then(|p| p.get("supply_by_type_mw")).and_then(Value::as_object);
        put("mw_supply", by_type.map(|m| m.values().filter_map(Value::as_f64).sum()));
        put("mw_demand", num(dump, "power_flow", "demand_mw"));
        put("mw_served", num(dump, "power_flow", "served_mw"));
        put("islands", num(dump, "power_flow", "island_count"));
        put("islands_live", num(dump, "power_flow", "live_islands"));
        let loads = dump.get("power_flow").and_then(|p| p.get("loads")).and_then(Value::as_array);
        put(
            "loads_dark",
            loads.map(|l| {
                l.iter()
                    .filter(|r| {
                        r.get("demand_mw").and_then(Value::as_f64).unwrap_or(0.0) > 0.0
                            && r.get("served_mw").and_then(Value::as_f64).unwrap_or(0.0) <= 0.0
                    })
                    .count() as f64
            }),
        );
        put("trips", num(dump, "power_flow", "trips_total"));
        put("overloaded_links", num(dump, "power_flow", "overloaded_links"));
        dispatched_by_type = dump
            .get("power_flow")
            .and_then(|p| p.get("dispatched_by_type_mw"))
            .and_then(Value::as_object)
            .cloned();
        put(
            "mw_dispatched",
            dispatched_by_type.as_ref().map(|m| m.values().filter_map(Value::as_f64).sum()),
        );
        let islands = dump.get("power_flow").and_then(|p| p.get("islands")).and_then(Value::as_array);
        for island in islands.into_iter().flatten() {
            if let (Some(anchor), Some(hz), Some(reserve)) = (
                island["anchor_node"].as_str(),
                island["frequency_hz"].as_f64(),
                island["reserve_mw"].as_f64(),
            ) {
                island_samples.push(json!({
                    "anchor_node": anchor, "id": island["id"], "frequency_hz": hz, "reserve_mw": reserve,
                }));
            }
        }
        put(
            "shed_mw",
            islands.map(|is| is.iter().filter_map(|i| i.get("shed_mw").and_then(Value::as_f64)).sum()),
        );
    }
    let nodes = dump.get("power").and_then(|p| p.get("nodes_key_x_z_powered_out")).and_then(Value::as_array);
    put(
        "nodes_knocked_out",
        nodes.map(|n| n.iter().filter(|r| r.get(4).and_then(Value::as_bool) == Some(true)).count() as f64),
    );
    // Production.
    put("plants_operational", num(dump, "economy", "plants_operational"));
    put("plants_idle", num(dump, "economy", "plants_idle"));
    put("plants_starved", num(dump, "economy", "plants_starved"));
    let plants = dump.get("economy").and_then(|e| e.get("plants")).and_then(Value::as_array);
    put(
        "plants_unpowered",
        plants.map(|p| {
            p.iter()
                .filter(|r| r.get("power_state").and_then(Value::as_str).is_some_and(|s| s != "Connected"))
                .count() as f64
        }),
    );
    // Plants a grid has reached (latched) and plants fully served by it this pass.
    put(
        "plants_on_grid",
        plants.map(|p| p.iter().filter(|r| r.get("grid_fed").and_then(Value::as_bool) == Some(true)).count() as f64),
    );
    put(
        "plants_grid_powered",
        plants.map(|p| {
            p.iter()
                .filter(|r| {
                    r.get("grid_fed").and_then(Value::as_bool) == Some(true)
                        && r.get("power_state").and_then(Value::as_str) == Some("Connected")
                })
                .count() as f64
        }),
    );
    put("produced_total", num(dump, "economy", "produced_total"));
    put("depot_stock", num(dump, "economy", "depot_stock_units"));
    // Logistics.
    put("deliveries", num(dump, "logistics", "deliveries_completed"));
    put("delivered_units", num(dump, "logistics", "delivered_units"));
    put("vehicles_busy", num(dump, "logistics", "vehicles_busy"));
    put("vehicles_total", num(dump, "logistics", "vehicles_total"));
    put("demands_starving", num(dump, "logistics", "starving_demands"));
    put("demands_unserved", num(dump, "logistics", "unserved_draw_demands"));
    // Roads.
    put("road_max_vc", num(dump, "road_flow", "max_vc"));
    put("road_edges_busy", num(dump, "road_flow", "edges_with_traffic"));
    // Front.
    put("formations", num(dump, "front_supply", "formations"));
    put("formations_short", num(dump, "front_supply", "formations_short"));
    put("front_mean_supply", num(dump, "front_supply", "mean_supply"));
    put("engaged", num(dump, "combat", "engaged_formations"));
    put("territory_change", num(dump, "combat", "territory_change_cells"));
    // Damage.
    put("debris_blocked_tiles", num(dump, "ground_delta", "debris_blocked_tiles"));
    if !island_samples.is_empty() {
        row.insert("grid_islands".into(), Value::Array(island_samples));
    }
    if let Some(map) = dispatched_by_type {
        row.insert("dispatched_by_type_mw".into(), Value::Object(map));
    }
    if let Some(t) = dump.get("combat").and_then(|c| c.get("territory_cells_by_slot")) {
        row.insert("territory".into(), t.clone());
    }
    Value::Object(row)
}

/// Writes the `chain_history` section (after the sections it reads).
pub fn dump_chain_history_section(
    arm: Res<SimDumpArm>,
    mut history: ResMut<ChainHistory>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let row = chain_row(&dump, arm.tick);
    history.push(row);
    dump.put_value(
        "chain_history",
        json!({ "cap": CHAIN_HISTORY_CAP, "rows": history.rows }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_row_reads_sections_and_leaves_absent_ones_out() {
        let mut dump = SimRunDump::default();
        dump.put_value(
            "power_flow",
            json!({ "present": true, "supply_by_type_mw": { "Coal": 600.0, "Nuclear": 1750.0 }, "demand_mw": 2100.0, "served_mw": 1000.0,
                    "island_count": 4, "live_islands": 1,
                    "loads": [ { "demand_mw": 350.0, "served_mw": 0.0 }, { "demand_mw": 700.0, "served_mw": 700.0 } ] }),
        );
        dump.put_value(
            "power",
            json!({ "nodes_key_x_z_powered_out": [ ["xfmr_1_1", 1.0, 1.0, false, true], ["pwr_2_2", 2.0, 2.0, true, false] ] }),
        );
        dump.put_value(
            "economy",
            json!({ "plants_operational": 1, "plants": [ { "power_state": "Disconnected" }, { "power_state": "Connected" } ] }),
        );
        let row = chain_row(&dump, 90);
        assert_eq!(row["tick"], 90);
        assert_eq!(row["mw_served"], 1000.0);
        assert_eq!(row["mw_supply"], 2350.0);
        assert_eq!(row["islands"], 4.0);
        assert_eq!(row["loads_dark"], 1.0);
        assert_eq!(row["nodes_knocked_out"], 1.0);
        assert_eq!(row["plants_unpowered"], 1.0);
        assert!(row.get("deliveries").is_none(), "no logistics section -> no key, not zero");
        assert!(row.get("formations_short").is_none());
    }

    #[test]
    fn chain_keeps_offline_islands_distinct_from_unmeasured_ones() {
        let mut dump = SimRunDump::default();
        dump.put_value("power_flow", json!({"present": true, "islands": [
            {"id": 1, "anchor_node": "17", "frequency_hz": 0.0, "reserve_mw": 0.0},
            {"id": 2, "anchor_node": "23", "frequency_hz": 49.25, "reserve_mw": 4.5},
            {"id": 3}
        ]}));
        let row = chain_row(&dump, 12);
        let samples = row["grid_islands"].as_array().unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0]["frequency_hz"], 0.0);
        assert_eq!(samples[1]["anchor_node"], "23");
        assert_eq!(samples[1]["reserve_mw"], 4.5);
    }

    #[test]
    fn chain_history_thins_but_keeps_first_and_latest() {
        let mut h = ChainHistory::default();
        for t in 0..(CHAIN_HISTORY_CAP as u64 * 3) {
            h.push(json!({ "tick": t }));
        }
        assert!(h.rows.len() <= CHAIN_HISTORY_CAP);
        assert_eq!(h.rows.first().unwrap()["tick"], 0);
        assert_eq!(h.rows.last().unwrap()["tick"], CHAIN_HISTORY_CAP as u64 * 3 - 1);
        let ticks: Vec<u64> = h.rows.iter().map(|r| r["tick"].as_u64().unwrap()).collect();
        assert!(ticks.windows(2).all(|w| w[0] < w[1]), "rows stay in tick order");
    }
}
