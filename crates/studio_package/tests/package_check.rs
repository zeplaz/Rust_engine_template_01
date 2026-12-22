//! Fixtures + extent tests for the enforcing validator, shared by Rust and Python (PAR-SCHEMA).

use std::path::Path;

use serde_json::{json, Value};
use studio_package::{check_bays, check_package, verdict::ids, ConnectorRow, Limits, Verdict};

fn write_package(dir: &Path, layout: &Value) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("building_bays.json"), layout.to_string()).unwrap();
}

fn bay(x: u32, y: u32, floors: u32, column: u32) -> Value {
    json!({"x": x, "y": y, "floors": floors, "column": column, "bay_in_tile": [x % 4, y % 4]})
}

/// A minimal valid package: `width` x `depth` bays, `built` occupied cells (x, y, floors).
fn layout(width: u32, depth: u32, built: &[(u32, u32, u32)]) -> Value {
    let cells: Vec<Value> = built
        .iter()
        .enumerate()
        .map(|(i, &(x, y, floors))| bay(x, y, floors, i as u32))
        .collect();
    let max_floors = built.iter().map(|&(_, _, f)| f).max().unwrap_or(1);
    json!({
        "schema": "artist_bays_v1", "bay_m": 4, "storey_m": 3, "tile_m": 16,
        "width": width, "depth": depth, "cells": cells,
        "emission": {"lamp_row": max_floors * 4, "maps": {}}
    })
}

fn check(dir: &Path, layout: &Value) -> Vec<Verdict> {
    write_package(dir, layout);
    check_package(dir, &Limits::default()).unwrap().verdicts
}

fn ids_of(verdicts: &[Verdict]) -> Vec<&str> {
    verdicts.iter().map(|v| v.id.as_str()).collect()
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "studio-package-check-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn valid_package_passes() {
    let dir = temp_dir("valid");
    let verdicts = check(&dir, &layout(6, 4, &[(5, 3, 12), (0, 0, 1)]));
    assert!(verdicts.is_empty(), "{verdicts:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ordered_pins_round_trip_and_reject_stale_or_ambiguous_instances() {
    let mut package = layout(8, 8, &[(0, 0, 1)]);
    package["equipment"] = json!([
        {"instance_id":"eq001","piece_id":"reactor","x":1,"y":1,"turn":1},
        {"instance_id":"eq002","piece_id":"tank","x":5,"y":1,"turn":0}
    ]);
    package["connectors"] = json!([
        {"kind":"Cable","tier":0,"points":[[1.0, 0.0], [5.0, 0.0]]},
        {"kind":"PipeRun","tier":1,"points":[[2.0, 1.5], [5.0, 1.5]],"pins":[
            {"instance_id":"eq001","piece_id":"reactor","port_id":"out"},
            {"instance_id":"eq002","piece_id":"tank","port_id":"feed"}
        ]}
    ]);
    let limits = Limits::default();
    assert!(check_bays(&package, &limits).ok);
    for value in package["connectors"].as_array().unwrap() {
        let row: ConnectorRow = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(row).unwrap(), *value);
    }
    let mut duplicate = package.clone();
    duplicate["equipment"][1]["instance_id"] = json!("eq001");
    let mut stale = package.clone();
    stale["equipment"][0]["piece_id"] = json!("reactor_replacement");
    let mut malformed = package;
    malformed["connectors"][1]["pins"] = Value::Null;
    for invalid in [duplicate, stale, malformed] {
        assert_eq!(ids_of(&check_bays(&invalid, &limits).verdicts), vec![ids::CONNECTOR_PINS]);
    }
}

#[test]
fn unknown_schema_rejects_with_schema_version() {
    let dir = temp_dir("v9");
    let mut l = layout(2, 2, &[(0, 0, 1)]);
    l["schema"] = json!("artist_bays_v9");
    let verdicts = check(&dir, &l);
    assert_eq!(ids_of(&verdicts), vec![ids::SCHEMA_VERSION]);
    assert!(verdicts[0].reason.contains("artist_bays_v9"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_light_pool_rejects_with_light_pool() {
    let dir = temp_dir("lights");
    let mut l = layout(2, 2, &[(0, 0, 1)]);
    let light = json!({"local_m": [0.5, 0.5], "height_m": 2.2, "colour": "#ffffff",
                        "active_when": "Powered", "behaviour": "Steady", "pulse_hz": 0.0,
                        "irregularity": 0.0});
    let rows: Vec<Value> = (0..25).map(|_| light.clone()).collect();
    l.as_object_mut().unwrap().insert("lights".to_string(), json!(rows));
    let verdicts = check(&dir, &l);
    assert_eq!(ids_of(&verdicts), vec![ids::LIGHT_POOL]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_spot_slots_rejects_with_spot_slots() {
    let dir = temp_dir("spots");
    let mut l = layout(2, 2, &[(0, 0, 1)]);
    let aimed = json!({"local_m": [0.5, 0.5], "height_m": 2.2, "colour": "#ffffff",
                       "active_when": "Powered", "behaviour": "Steady", "pulse_hz": 0.0,
                       "irregularity": 0.0, "aim_deg": 90});
    let rows: Vec<Value> = (0..5).map(|_| aimed.clone()).collect();
    l.as_object_mut().unwrap().insert("lights".to_string(), json!(rows));
    let verdicts = check(&dir, &l);
    assert_eq!(ids_of(&verdicts), vec![ids::SPOT_SLOTS]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_storeys_rejects_with_storeys() {
    let dir = temp_dir("storeys");
    let verdicts = check(&dir, &layout(2, 2, &[(0, 0, 13)]));
    assert_eq!(ids_of(&verdicts), vec![ids::STOREYS]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn seven_by_one_tile_package_passes() {
    // 7 tiles x 1 tile = 28 x 4 bays (removes the old 6-tile cap).
    let dir = temp_dir("7x1");
    let built: Vec<(u32, u32, u32)> = (0..28).map(|x| (x, 3, 2)).collect();
    let verdicts = check(&dir, &layout(28, 4, &built));
    assert!(verdicts.is_empty(), "{verdicts:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn seven_by_three_sparse_asymmetric_package_passes() {
    // 7 tiles x 3 tiles = 28 x 12 bays, sparse asymmetric (28+ built bays).
    let dir = temp_dir("7x3");
    let mut built: Vec<(u32, u32, u32)> = Vec::new();
    for x in 0..28u32 {
        for y in 0..3u32 {
            if x % 2 == 0 || y == 0 {
                built.push((x, y, 2));
            }
        }
    }
    assert!(built.len() >= 28, "{}", built.len());
    let verdicts = check(&dir, &layout(28, 12, &built));
    assert!(verdicts.is_empty(), "{verdicts:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn old_save_small_package_round_trips() {
    // A legacy 2x2 (half-tile) package stays readable after the cap removal.
    let dir = temp_dir("oldsave");
    let verdicts = check(&dir, &layout(2, 2, &[(0, 0, 2)]));
    assert!(verdicts.is_empty(), "{verdicts:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_budget_dense_and_sparse_reject_with_same_id() {
    // Dense: 65 x 65 = 4225 bays (> 4096 budget) with many built cells.
    let dir_dense = temp_dir("dense");
    let mut dense: Vec<(u32, u32, u32)> = Vec::new();
    for x in 0..65u32 {
        for y in 0..65u32 {
            dense.push((x, y, 1));
        }
    }
    let dense_v = check(&dir_dense, &layout(65, 65, &dense));
    assert_eq!(ids_of(&dense_v), vec![ids::FOOTPRINT], "dense: {dense_v:?}");

    // Sparse: 129 x 33 = 4257 bays (> 4096) with only a few built cells.
    let dir_sparse = temp_dir("sparse");
    let mut sparse: Vec<(u32, u32, u32)> = Vec::new();
    for x in (0..129u32).step_by(4) {
        for y in (0..33u32).step_by(4) {
            sparse.push((x, y, 2));
        }
    }
    assert!(sparse.len() < 129 * 33, "sparse should build far fewer than the extent");
    let sparse_v = check(&dir_sparse, &layout(129, 33, &sparse));
    assert_eq!(ids_of(&sparse_v), vec![ids::FOOTPRINT], "sparse: {sparse_v:?}");

    std::fs::remove_dir_all(&dir_dense).unwrap();
    std::fs::remove_dir_all(&dir_sparse).unwrap();
}

#[test]
fn limits_file_fixture_loads_in_rust() {
    // The shipped limits file must parse into the crate's `Limits` (Rust side of the fixture).
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/configs/buildings/studio_package_limits_v1.json");
    let limits = Limits::load(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    assert_eq!(limits.storeys, 12);
    assert_eq!(limits.light_pool, 24);
    assert_eq!(limits.spot_slots, 4);
    assert_eq!(limits.spot_shadowed, 2);
    assert_eq!(limits.footprint.min_bays_per_axis, 2);
    assert_eq!(limits.footprint.bays_per_tile, 4);
    assert_eq!(limits.accepted_schemas, vec!["artist_bays_v1".to_string()]);
}
