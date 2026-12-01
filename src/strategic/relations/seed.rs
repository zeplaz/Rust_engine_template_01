//! Seed [`FactionRelationBook`] from RON / scenario map (R0).

use std::path::Path;

use bevy::prelude::*;

use super::book::{
    DirectedRelation, FactionRelationBook, RelationSeedFile, FACTION_RELATIONS_SCHEMA_V1,
};
use crate::scenario::ScenarioFileV1;

#[must_use]
pub fn load_relation_seed_path(path: &str) -> Option<RelationSeedFile> {
    let p = Path::new(path);
    let text = std::fs::read_to_string(p).ok()?;
    ron::from_str(&text).ok()
}

pub fn seed_faction_relations(book: &mut FactionRelationBook, seed: &RelationSeedFile) {
    book.clear();
    book.schema_version = if seed.schema_version == 0 {
        FACTION_RELATIONS_SCHEMA_V1
    } else {
        seed.schema_version
    };
    for p in &seed.pairs {
        book.set_relation(
            p.from,
            p.to,
            DirectedRelation {
                posture: p.posture,
                tension: p.tension.clamp(0.0, 1.0),
                trust: p.trust.clamp(0.0, 1.0),
                dependency: p.dependency.clamp(0.0, 1.0),
            },
        );
    }
}

/// PreStartup: relations RON from launch `--scenario` map, else DamFlood fixture path.
pub fn apply_scenario_map_relations_system(
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut book: ResMut<FactionRelationBook>,
) {
    let Some(launch) = launch else {
        return;
    };
    let mut path: Option<String> = None;
    if let Some(sp) = launch.scenario_path.as_deref() {
        if let Ok(text) = std::fs::read_to_string(sp) {
            if let Ok(file) = ron::from_str::<ScenarioFileV1>(&text) {
                path = file.map.and_then(|m| m.relations);
            }
        }
    }
    if path.is_none() && launch.test_scene.is_dam_flood() {
        let fixture = crate::scenario::dam_flood::load_dam_valley_fixture();
        // Fixture may grow a relations field later; until then try the shipped default seed.
        path = fixture
            .faction_start
            .as_ref()
            .map(|_| "assets/configs/scenario/relations_default_v1.ron".to_string());
    }
    let Some(path) = path.filter(|p| !p.trim().is_empty()) else {
        return;
    };
    let Some(seed) = load_relation_seed_path(&path) else {
        bevy::log::warn!(target: "strategic::relations", "relations seed missing or invalid: {path}");
        return;
    };
    seed_faction_relations(&mut book, &seed);
    bevy::log::info!(
        target: "strategic::relations",
        "seeded FactionRelationBook from {path} ({} directed pairs)",
        book.pair_count()
    );
}
