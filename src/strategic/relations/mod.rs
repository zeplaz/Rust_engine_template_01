//! PLAN-FACTION-RELATIONS-v1 **R0** — directed faction relation web.
//!
//! Sole writer of [`FactionRelationBook`]. Combat fronts read [`Hostility`] derived from
//! Contest+ postures. Growth "ally" reads [`FactionRelationBook::friendly`].

mod book;
mod seed;

pub use book::{
    hostility_from_relations, DirectedRelation, EngagementPosture, FactionRelationBook,
    RelationSeedFile, RelationSeedPair, FACTION_RELATIONS_SCHEMA_V1,
};
pub use seed::{
    apply_scenario_map_relations_system, load_relation_seed_path, seed_faction_relations,
};

use bevy::prelude::*;

pub struct FactionRelationsPlugin;

impl Plugin for FactionRelationsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FactionRelationBook>().add_systems(
            PreStartup,
            apply_scenario_map_relations_system
                .after(crate::scenario::apply_scenario_map_faction_start_system),
        );
    }
}
