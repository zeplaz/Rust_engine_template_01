//! PLAN-3D-UNITS-v1 **U-1** — `vehicle_grammar_v1` load + validate.
//!
//! Presentation-owned: RON under `assets/configs/vehicles/grammar/` is the single
//! source for proportions, sockets, livery and state rules. The voxel mesher (and
//! later Blender `module_vehicle`) consume this registry; neither writes sim.

mod chamfer;
mod types;
mod validate;

pub use chamfer::{chamfer_keeps, chamfer_problem, CHAMFER_EDGES};
pub use types::*;
pub use validate::{
    load_vehicle_grammar_from_path, load_vehicle_grammar_registry,
    load_vehicle_grammar_registry_from_dir, validate_vehicle_grammar, GRAMMARS_DIR,
    REQUIRED_FAMILIES,
};

use bevy::prelude::*;

/// Loaded vehicle grammars (Startup). Single writer: [`load_vehicle_grammar_registry_system`].
#[derive(Resource, Debug, Default)]
pub struct VehicleGrammarRegistryRes {
    pub registry: VehicleGrammarRegistry,
}

pub fn load_vehicle_grammar_registry_system(mut res: ResMut<VehicleGrammarRegistryRes>) {
    res.registry = load_vehicle_grammar_registry();
    if !res.registry.load_errors.is_empty() {
        bevy::log::warn!(
            "vehicle_grammar load errors: {:?}",
            res.registry.load_errors
        );
    }
}
