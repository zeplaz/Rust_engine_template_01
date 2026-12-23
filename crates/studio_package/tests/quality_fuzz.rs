use studio_package::{material_rgb, PropKind};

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
}
