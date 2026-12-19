//! Procedural module GLB handles — read [`ProceduralModuleRegistry`] + [`RepresentationResult`].

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;

use crate::construction::procedural::{ProceduralModuleRegistry, StylePackRegistry};
use crate::gui::RepresentationResult;

/// `AssetServer` scene handles keyed by `module_id` (from `_module_index.ron`).
#[derive(Resource, Debug, Default)]
pub struct ProceduralModuleSceneCatalog {
    pub scenes: HashMap<String, Handle<WorldAsset>>,
    pub load_started: bool,
}

/// Policy mirror: when false, consumers must not spawn procedural module meshes.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct ProceduralModuleVisualPolicy {
    pub meshes_active: bool,
}

pub fn load_procedural_module_scenes(
    mut catalog: ResMut<ProceduralModuleSceneCatalog>,
    registry: Res<ProceduralModuleRegistry>,
    _style_packs: Option<Res<StylePackRegistry>>,
    asset_server: Res<AssetServer>,
) {
    if catalog.load_started {
        return;
    }
    if registry.by_module_id.is_empty() {
        catalog.load_started = true;
        return;
    }

    for entry in registry.entries.iter().filter(|e| e.visible_in_stylepack()) {
        let label = format!("{}#Scene0", entry.glb_asset);
        catalog
            .scenes
            .insert(entry.job_id.clone(), asset_server.load(label));
    }
    catalog.load_started = true;
    info!(
        target: "procedural_module",
        "ProceduralModuleSceneCatalog: {} scene handles (job_id keyed)",
        catalog.scenes.len()
    );
}

pub fn sync_procedural_module_visual_policy(
    policy: Res<RepresentationResult>,
    mut visual: ResMut<ProceduralModuleVisualPolicy>,
) {
    visual.meshes_active = policy.procedural_module_meshes;
}

#[must_use]
pub fn scene_for_resolved_entry<'a>(
    catalog: &'a ProceduralModuleSceneCatalog,
    entry: &crate::construction::procedural::ProceduralModuleEntry,
) -> Option<&'a Handle<WorldAsset>> {
    catalog
        .scenes
        .get(&entry.job_id)
        .or_else(|| catalog.scenes.get(&entry.module_id))
}

#[must_use]
pub fn scene_for_module<'a>(
    catalog: &'a ProceduralModuleSceneCatalog,
    registry: &ProceduralModuleRegistry,
    module_id: &str,
) -> Option<&'a Handle<WorldAsset>> {
    let canonical = registry.resolve_canonical_module_id(module_id);
    if let Some(handle) = catalog.scenes.get(canonical) {
        return Some(handle);
    }
    registry
        .resolve_module_id(module_id)
        .and_then(|entry| scene_for_resolved_entry(catalog, entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::procedural::load_procedural_module_registry;

    #[test]
    fn scene_for_module_resolves_starter_equipment_and_keeps_unknown_unresolved() {
        let registry = load_procedural_module_registry();
        assert!(registry.load_errors.is_empty(), "{:?}", registry.load_errors);
        let mut catalog = ProceduralModuleSceneCatalog::default();
        // Populate exactly as `load_procedural_module_scenes` does: stylepack-visible job ids.
        for entry in registry.entries.iter().filter(|e| e.visible_in_stylepack()) {
            catalog.scenes.insert(entry.job_id.clone(), Handle::<WorldAsset>::default());
        }
        for id in ["prop_vent", "prop_tank", "prop_transformer", "prop_ac", "stack_chimney_1u"] {
            assert!(scene_for_module(&catalog, &registry, id).is_some(), "{id}");
        }
        // A module id with no stylepack-visible entry and no catalog handle falls back to `None`.
        assert!(scene_for_module(&catalog, &registry, "missing_module_xyz").is_none());
    }
}
