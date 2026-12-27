use studio_package::{material_rgb, ConnectorKind, ConnectorRow, PropKind};

#[test]
fn quality_fuzz_bay_labels() {
    let materials = [
        ("steel", Some([0.6, 0.62, 0.64])),
        ("galvanized", Some([0.6, 0.62, 0.64])),
        ("wood", Some([0.45, 0.33, 0.22])),
        ("concrete", Some([0.6, 0.6, 0.57])),
        ("brick", Some([0.52, 0.3, 0.24])),
        ("", None),
        ("steelwork", None),
    ];
    let props = [
        ("stack_chimney_1u", PropKind::Smokestack),
        ("prop_chimney", PropKind::Smokestack),
        ("Smokestack", PropKind::Smokestack),
        ("prop_ac", PropKind::Ac),
        ("AC", PropKind::Ac),
        ("prop_tank", PropKind::Tank),
        ("Tank", PropKind::Tank),
        ("prop_vent", PropKind::Vent),
        ("Vent", PropKind::Vent),
        ("prop_transformer", PropKind::Transformer),
        ("Transformer", PropKind::Transformer),
    ];
    for (id, kind) in props {
        assert_eq!(PropKind::from_hint(id), kind);
    }
    for (family, expected) in materials {
        assert_eq!(material_rgb(family), expected);
        for n in 0..512_u32 {
            let suffix = char::from_u32(n * 2137).unwrap_or('\u{fffd}');
            let profile = format!("{family}_{suffix}_{n}");
            assert_eq!(material_rgb(&profile), expected, "{profile:?}");
            let hint = format!("{}{suffix}", props[n as usize % props.len()].0);
            assert_eq!(PropKind::from_hint(&hint), PropKind::Generic, "{hint:?}");
        }
    }
    // Connector contract: each supported spelling resolves to its own kind.
    for (snake, title, kind) in [
        ("pipe_run", "PipeRun", ConnectorKind::PipeRun),
        ("pipe_rack", "PipeRack", ConnectorKind::PipeRack),
        ("conveyor", "Conveyor", ConnectorKind::Conveyor),
        ("rail_spur", "RailSpur", ConnectorKind::RailSpur),
        ("cable", "Cable", ConnectorKind::Cable),
    ] {
        assert_eq!(ConnectorKind::from_str(snake), Some(kind));
        assert_eq!(ConnectorKind::from_str(title), Some(kind));
    }
    assert_eq!(ConnectorKind::from_str("not_a_connector"), None);
    let row = ConnectorRow {
        kind: "pipe_run".into(), tier: 7,
        points: vec![[0.0, 0.0], [4.0, 3.0]], pins: None,
    };
    assert!(row.valid_geometry(4, 3));
    let mut invalid = row.clone();
    invalid.kind = "unknown".into();
    assert!(!invalid.valid_geometry(4, 3));
    invalid = row.clone();
    invalid.tier = 8;
    assert!(!invalid.valid_geometry(4, 3));
    for n in [0, 1, 65] {
        invalid = row.clone();
        invalid.points = vec![[1.0, 1.0]; n];
        assert!(!invalid.valid_geometry(4, 3), "point count {n}");
    }
    let mut upper = row.clone();
    upper.points = vec![[1.0, 1.0]; 64];
    assert!(upper.valid_geometry(4, 3));
    for point in [[-0.01, 1.0], [4.01, 1.0], [1.0, -0.01], [1.0, 3.01],
                  [f32::NAN, 1.0], [1.0, f32::INFINITY]] {
        invalid = row.clone();
        invalid.points[1] = point;
        assert!(!invalid.valid_geometry(4, 3), "point {point:?}");
    }
}

#[test]
fn quality_fuzz_package_bounds() {
    use serde_json::json;
    use studio_package::{check_bays, verdict::ids, Limits};
    let limits = Limits::default();
    let mut layout = json!({"schema":"artist_bays_v1","bay_m":4,"storey_m":3,"tile_m":16,
        "width":4,"depth":4,"cells":[{"x":0,"y":0,"floors":1,"column":0,"bay_in_tile":[0,0]}],
        "emission":{"lamp_row":4,"maps":{}}});
    for (w, d) in [(4, 4), (256, 256), (128, 512), (512, 128)] {
        layout["width"] = json!(w);
        layout["depth"] = json!(d);
        assert!(check_bays(&layout, &limits).ok, "valid {w}x{d}");
    }
    for (w, d) in [
        (257u64, 256u64),
        (256, 257),
        (u32::MAX as u64 + 5, 4),
        (4, u32::MAX as u64 + 5),
        (u64::MAX, 4),
    ] {
        layout["width"] = json!(w);
        layout["depth"] = json!(d);
        let report = check_bays(&layout, &limits);
        assert!(
            !report.ok && report.verdicts.iter().any(|v| v.id == ids::FOOTPRINT),
            "invalid {w}x{d}: {report:?}"
        );
    }
    layout["depth"] = json!(4);
    for bad in [json!(-1), json!(4.5), json!("4"), json!(null)] {
        layout["width"] = bad;
        assert!(!check_bays(&layout, &limits).ok);
    }
}

#[test]
fn quality_fuzz_revision_manifest() {
    use std::fs;
    use studio_package::{revision_dirs, revision_hash, revision_records, verify_revision};
    let dir = std::env::temp_dir().join(format!(
        "studio-manifest-contract-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let rev = dir.join("rev_1");
    fs::create_dir(&rev).unwrap();
    fs::create_dir(rev.join("nested")).unwrap();
    // Known hash computed independently from sorted path + NUL + bytes, not the function being tested.
    let expected = "d987726260ac38719d116abaf93a8b736fddce4535780d5658039495f182cd4d";
    fs::write(rev.join("nested/b.txt"), b"beta").unwrap();
    fs::write(rev.join("a.txt"), b"alpha\n").unwrap();
    let manifest = serde_json::json!({"package_id":"test.variant","revision":1,"sha256":expected});
    fs::write(rev.join("manifest.json"), manifest.to_string()).unwrap();
    assert_eq!(revision_hash(&rev).unwrap(), expected);
    assert_eq!(
        verify_revision(&rev, "test.variant", 1, None).unwrap(),
        expected
    );
    assert!(verify_revision(&rev, "wrong", 1, None).is_err());
    assert!(verify_revision(&rev, "test.variant", 2, None).is_err());
    for n in 0..64u8 {
        fs::write(rev.join("nested/b.txt"), [n]).unwrap();
        assert!(
            verify_revision(&rev, "test.variant", 1, None).is_err(),
            "mutation {n}"
        );
    }
    fs::write(rev.join("nested/b.txt"), b"beta").unwrap();
    assert!(verify_revision(&rev, "test.variant", 1, None).is_ok());
    assert_eq!(
        revision_dirs(&dir)
            .unwrap()
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![1]
    );
    fs::write(
        dir.join("revisions.json"),
        r#"[{"revision":1,"status":"published"},{"revision":1,"status":"withdrawn"}]"#,
    )
    .unwrap();
    assert!(revision_records(&dir).is_err());
    fs::write(
        dir.join("revisions.json"),
        r#"{"revisions":[{"revision":1,"status":"published","sha256":"wrong"}]}"#,
    )
    .unwrap();
    let rows = revision_records(&dir).unwrap();
    assert!(verify_revision(&rev, "test.variant", 1, rows.get(&1)).is_err());
    // Only files and directories created by this fixture are removed; no recursive cleanup.
    for path in [
        rev.join("nested/b.txt"),
        rev.join("a.txt"),
        rev.join("manifest.json"),
        dir.join("revisions.json"),
    ] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(rev.join("nested")).unwrap();
    fs::remove_dir(rev).unwrap();
    fs::remove_dir(dir).unwrap();
}
