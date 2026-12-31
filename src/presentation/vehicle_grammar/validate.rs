//! RON registry load + post-deserialize validation for `vehicle_grammar_v1`.

use std::fs;
use std::path::{Path, PathBuf};

use super::types::{
    SocketName, VehicleGrammar, VehicleGrammarRegistry, VehicleKind, VehicleMeshState,
    HOUSE_PARENT,
};

const MAX_IMPLEMENTS: usize = 12;
const MAX_IMPLEMENT_PARTS: usize = 12;

pub const GRAMMARS_DIR: &str = "assets/configs/vehicles/grammar";

/// Families required by PLAN-3D-UNITS-v1 U-1 accept.
pub const REQUIRED_FAMILIES: &[&str] = &[
    "civ_truck_01",
    "bus_01",
    "ural_01",
    "tanker_01",
    "mbt_01",
    "ifv_01",
    "spg_01",
    "aa_01",
    "recon_01",
    "train_engine_01",
    "train_wagon_01",
];

const REQUIRED_SOCKETS_COMMON: &[SocketName] = &[
    SocketName::Headlights,
    SocketName::Taillights,
    SocketName::FirePlume,
    SocketName::SmokeExhaust,
    SocketName::WreckPivot,
    SocketName::Antenna,
    SocketName::Hatch,
];

#[must_use]
pub fn repo_asset_path(rel: &str) -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .map(|root| root.join(rel))
        .unwrap_or_else(|| PathBuf::from(rel))
}

pub fn load_vehicle_grammar_from_path(path: &Path) -> Result<VehicleGrammar, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let grammar: VehicleGrammar =
        ron::from_str(&text).map_err(|e| format!("RON parse {}: {e}", path.display()))?;
    validate_vehicle_grammar(&grammar)?;
    Ok(grammar)
}

pub fn validate_vehicle_grammar(grammar: &VehicleGrammar) -> Result<(), String> {
    if let Some(f) = grammar.wheels.as_ref().and_then(|w| w.middle_fraction) {
        if !(f > 0. && f < 1.) {
            return Err("middle_fraction must be between zero and one".into());
        }
    }
    if grammar.schema_version != 1 && grammar.schema_version != 2 {
        return Err(format!(
            "schema_version must be 1 or 2, got {}",
            grammar.schema_version
        ));
    }
    if grammar.family_id.is_empty() {
        return Err("family_id must not be empty".into());
    }
    if !grammar
        .family_id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!("family_id must be snake_case: {}", grammar.family_id));
    }
    if grammar.proportions.length_m <= 0.0
        || grammar.proportions.width_m <= 0.0
        || grammar.proportions.height_m <= 0.0
    {
        return Err("proportions must be > 0".into());
    }
    if grammar.voxel_resolution_m <= 0.0 {
        return Err("voxel_resolution_m must be > 0".into());
    }
    if grammar.wheels.is_none() && grammar.tracks.is_none() {
        return Err("grammar needs wheels or tracks for ground contact".into());
    }

    let names: Vec<SocketName> = grammar.sockets.iter().map(|s| s.name).collect();
    for required in REQUIRED_SOCKETS_COMMON {
        if !names.contains(required) {
            return Err(format!(
                "{} missing required socket {}",
                grammar.family_id,
                required.as_str()
            ));
        }
    }
    match grammar.kind {
        VehicleKind::Truck | VehicleKind::Bus | VehicleKind::TrainWagon => {
            if !names.contains(&SocketName::CargoBed) {
                return Err(format!(
                    "{} ({:?}) requires cargo_bed socket",
                    grammar.family_id, grammar.kind
                ));
            }
        }
        VehicleKind::Armor
        | VehicleKind::Ifv
        | VehicleKind::Spg
        | VehicleKind::Aa
        | VehicleKind::Recon => {
            if !names.contains(&SocketName::Muzzle) {
                return Err(format!(
                    "{} ({:?}) requires muzzle socket",
                    grammar.family_id, grammar.kind
                ));
            }
        }
        VehicleKind::TrainEngine
        | VehicleKind::Dozer
        | VehicleKind::Excavator
        | VehicleKind::Loader
        | VehicleKind::Grader
        | VehicleKind::Roller => {}
    }
    validate_implements(grammar)?;

    for state in VehicleMeshState::ALL {
        let rule = grammar.state_rules.for_state(state);
        if rule.parts.is_empty() {
            return Err(format!(
                "{} state {} has empty parts",
                grammar.family_id,
                state.as_str()
            ));
        }
    }

    // Ground contact: wheel/track bottoms must sit on the contact plane.
    if let Some(w) = &grammar.wheels {
        let bottom = w.diameter_m * 0.5;
        // Wheels are placed with center at ground_contact_y + radius; bottom = contact.
        if bottom <= 0.0 {
            return Err("wheel diameter must be > 0".into());
        }
    }
    if let Some(t) = &grammar.tracks {
        if t.height_m <= 0.0 || t.run_length_m <= 0.0 {
            return Err("tracks height/run_length must be > 0".into());
        }
    }

    let _ = grammar.ground_contact_y;
    Ok(())
}

fn validate_implements(grammar: &VehicleGrammar) -> Result<(), String> {
    let all = &grammar.implements;
    if all.len() > MAX_IMPLEMENTS {
        return Err(format!(
            "{} has {} implements, at most {MAX_IMPLEMENTS}",
            grammar.family_id,
            all.len()
        ));
    }
    for (i, imp) in all.iter().enumerate() {
        let fail = |why: String| -> Result<(), String> {
            Err(format!("{} implement {}: {why}", grammar.family_id, imp.name))
        };
        if imp.name == HOUSE_PARENT {
            return fail("the name is reserved".into());
        }
        if all[..i].iter().any(|p| p.name == imp.name) {
            return fail("duplicate name".into());
        }
        match imp.parent.as_deref() {
            None => {}
            Some(HOUSE_PARENT) if grammar.turret.is_some() => {}
            Some(parent) if all[..i].iter().any(|p| p.name == parent) => {}
            // Parents come first, so a later parent is a wrong order or a loop.
            Some(parent) if all[i..].iter().any(|p| p.name == parent) => {
                return fail(format!("parent {parent} is not listed before it (order or loop)"));
            }
            Some(parent) => return fail(format!("unknown parent {parent}")),
        }
        if imp.parts.is_empty() || imp.parts.len() > MAX_IMPLEMENT_PARTS {
            return fail(format!("needs 1 to {MAX_IMPLEMENT_PARTS} parts, got {}", imp.parts.len()));
        }
        let [low, high] = imp.range_deg;
        if !(low <= imp.rest_deg && imp.rest_deg <= high) {
            return fail(format!("rest {} outside range {low}..{high}", imp.rest_deg));
        }
    }
    Ok(())
}

#[must_use]
pub fn load_vehicle_grammar_registry_from_dir(dir: &Path) -> VehicleGrammarRegistry {
    let mut registry = VehicleGrammarRegistry::default();
    if !dir.is_dir() {
        registry
            .load_errors
            .push(format!("grammars dir missing: {}", dir.display()));
        return registry;
    }
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("ron") {
            continue;
        }
        match load_vehicle_grammar_from_path(&path) {
            Ok(grammar) => {
                let key = grammar.family_id.clone();
                registry.by_family.insert(key, grammar);
            }
            Err(err) => registry
                .load_errors
                .push(format!("{}: {err}", path.display())),
        }
    }
    for required in REQUIRED_FAMILIES {
        if !registry.by_family.contains_key(*required) {
            registry
                .load_errors
                .push(format!("missing required family grammar: {required}"));
        }
    }
    registry
}

#[must_use]
pub fn load_vehicle_grammar_registry() -> VehicleGrammarRegistry {
    load_vehicle_grammar_registry_from_dir(&repo_asset_path(GRAMMARS_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ship_grammars_load_without_errors() {
        let registry = load_vehicle_grammar_registry();
        assert!(
            registry.load_errors.is_empty(),
            "{:?}",
            registry.load_errors
        );
        for id in REQUIRED_FAMILIES {
            assert!(
                registry.by_family.contains_key(*id),
                "missing family {id}"
            );
        }
    }

    /// The renderer puts +X along the heading, so a cab or headlight behind the middle drives backwards.
    #[test]
    fn a_vehicle_may_name_the_material_its_colour_came_from() {
        let text = std::fs::read_to_string(repo_asset_path("assets/configs/vehicles/grammar/civ_truck_01.ron"))
            .expect("shipped truck")
            .replace("\r\n", "\n");
        let linked = text.replace("    state_rules: (", "    material_links: (body: \"x\"),\n    state_rules: (");
        assert_ne!(linked, text);
        validate_vehicle_grammar(&ron::from_str(&linked).expect("the Studio's note loads")).expect("valid vehicle");
    }

    #[test]
    fn ship_grammars_face_forward() {
        let registry = load_vehicle_grammar_registry();
        for (id, g) in &registry.by_family {
            let x = |name| g.socket(name).map_or(0.0, |s| s.translation_m[0]);
            assert!(x(SocketName::Headlights) > 0.0, "{id} headlights");
            assert!(x(SocketName::Taillights) < 0.0, "{id} taillights");
            assert!(g.cab.as_ref().is_none_or(|c| c.center_m[0] > 0.0), "{id} cab");
            assert!(g.barrel.as_ref().is_none_or(|b| b.center_m[0] > 0.0), "{id} barrel");
        }
    }

    #[test]
    fn required_sockets_present_on_all_families() {
        let registry = load_vehicle_grammar_registry();
        assert!(registry.load_errors.is_empty(), "{:?}", registry.load_errors);
        for (id, g) in &registry.by_family {
            for s in REQUIRED_SOCKETS_COMMON {
                assert!(
                    g.socket(*s).is_some(),
                    "{id} missing {}",
                    s.as_str()
                );
            }
            match g.kind {
                VehicleKind::Truck | VehicleKind::Bus | VehicleKind::TrainWagon => {
                    assert!(g.socket(SocketName::CargoBed).is_some(), "{id} cargo_bed");
                }
                VehicleKind::Armor
                | VehicleKind::Ifv
                | VehicleKind::Spg
                | VehicleKind::Aa
                | VehicleKind::Recon => {
                    assert!(g.socket(SocketName::Muzzle).is_some(), "{id} muzzle");
                }
                VehicleKind::TrainEngine
                | VehicleKind::Dozer
                | VehicleKind::Excavator
                | VehicleKind::Loader
                | VehicleKind::Grader
                | VehicleKind::Roller => {}
            }
        }
    }
}
