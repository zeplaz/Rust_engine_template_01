use super::IndustrialSupplyChainRole as Role;
use Role::*;

const CASES: &[(Role, &str, &str)] = &[
    (AggregateMine, "aggregate_mine", "concrete_aggregate_mine"),
    (
        CementKiln,
        "cement_kiln",
        "concrete_cement_kiln concrete_cement_kiln_geopolymer",
    ),
    (
        ConcreteMixer,
        "concrete_mixer",
        "concrete_mixer_plant concrete_mixer_geopolymer",
    ),
    (
        IntegratedPlant,
        "integrated_plant",
        "concrete_basic_production_plant concrete_production_plant_copy",
    ),
    (BauxiteMine, "bauxite_mine", "aluminum_bauxite_mine"),
    (
        AluminaRefinery,
        "alumina_refinery",
        "aluminum_alumina_refinery",
    ),
    (AluminumSmelter, "aluminum_smelter", "aluminum_smelter1"),
    (
        AluminumFabrication,
        "aluminum_fabrication",
        "aluminum_fabrication_plant",
    ),
    (MaterialsProducer, "materials_producer", ""),
    (OilWell, "oil_well", "industrial_oil_well"),
    (FuelRefinery, "fuel_refinery", "industrial_fuel_refinery"),
    (
        UasBattery,
        "uas_battery",
        "uas_battery_plant battery_cell_line",
    ),
    (UasFiber, "uas_fiber", "uas_fiber_plant fiber_draw"),
    (
        UasFinalAssembly,
        "uas_final_assembly",
        "uas_final_assembly uas_assembly_plant",
    ),
    (MissileSeeker, "missile_seeker", "missile_seeker_plant"),
    (MissileWarhead, "missile_warhead", "missile_warhead_plant"),
    (
        MissileBodyPlant,
        "missile_body",
        "missile_body_plant missile_assembly",
    ),
];

pub(super) fn check_inputs(generated: &[&str]) {
    let mut seeds = vec!["", "é", "\0", "油", " fuel_refinery ", "OIL_WELL"];
    for &(_, name, ids) in CASES {
        seeds.push(name);
        seeds.extend(ids.split_whitespace());
    }
    let check = |s: &str| {
        let json = CASES.iter().find(|r| r.1 == s).map(|r| r.0);
        let catalog = CASES
            .iter()
            .find(|r| r.2.split_whitespace().any(|id| id == s))
            .map(|r| r.0);
        assert_eq!(Role::from_json_role(s), json, "json {s:?}");
        assert_eq!(Role::from_catalog_id(s), catalog, "catalog {s:?}");
        assert_eq!(Role::resolve(s, None), catalog, "fallback {s:?}");
        for override_role in [OilWell, CementKiln] {
            assert_eq!(
                Role::resolve(s, Some(override_role)),
                Some(override_role),
                "override {s:?}"
            );
        }
    };
    seeds.extend_from_slice(generated);
    for &s in &seeds {
        check(s);
    }
    let mut state = 0x1286_u32;
    let mut next = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state as usize
    };
    for i in 0..4096 {
        let mut s: Vec<_> = seeds[next() % seeds.len()].chars().collect();
        let pos = next() % (s.len() + 1);
        match i % 4 {
            0 => s.truncate(pos),
            1 if pos < s.len() => {
                s.remove(pos);
            }
            2 => s.extend(seeds[next() % seeds.len()].chars()),
            _ => s.insert(pos, char::from((next() >> 16) as u8)),
        }
        check(&s.into_iter().collect::<String>());
    }
    println!(
        "aliases={} model={} generated=4096",
        seeds.len() - 6 - generated.len(),
        generated.len()
    );
}
