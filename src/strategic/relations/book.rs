//! Relation book types + Hostility derivation (R0).

use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::combat::Hostility;
use crate::strategic::MAX_STRATEGIC_FACTION_SLOTS;

pub const FACTION_RELATIONS_SCHEMA_V1: u32 = 1;

/// How A treats B's forces (directed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngagementPosture {
    #[default]
    Ignore,
    Shadow,
    Warn,
    ReturnFire,
    DefendZone,
    Contest,
    TotalWar,
}

impl EngagementPosture {
    #[must_use]
    pub fn is_hostile(self) -> bool {
        matches!(self, Self::Contest | Self::TotalWar)
    }

    #[must_use]
    pub fn is_friendly(self) -> bool {
        matches!(self, Self::DefendZone)
    }
}

/// One directed A → B relation (R0 channels; R1+ fill transfers/access/red lines).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectedRelation {
    pub posture: EngagementPosture,
    pub tension: f32,
    pub trust: f32,
    pub dependency: f32,
}

impl Default for DirectedRelation {
    fn default() -> Self {
        Self {
            posture: EngagementPosture::Ignore,
            tension: 0.0,
            trust: 0.5,
            dependency: 0.0,
        }
    }
}

/// Sparse directed pair map. Missing pairs are Ignore / default mood.
#[derive(Resource, Clone, Debug, Serialize, Deserialize)]
pub struct FactionRelationBook {
    pub schema_version: u32,
    /// Key `(from, to)` — how `from` treats `to`.
    pairs: HashMap<(u8, u8), DirectedRelation>,
}

impl Default for FactionRelationBook {
    fn default() -> Self {
        // Honest play default until a scenario/relations RON loads: slots 0↔1 contest.
        // Lives in the book (not a Hostility::legacy_pair fallback).
        let mut book = Self::empty();
        book.set_posture(0, 1, EngagementPosture::Contest);
        book.set_posture(1, 0, EngagementPosture::Contest);
        book
    }
}

impl FactionRelationBook {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            schema_version: FACTION_RELATIONS_SCHEMA_V1,
            pairs: HashMap::new(),
        }
    }

    pub fn set_posture(&mut self, from: u8, to: u8, posture: EngagementPosture) {
        if from == to || from as usize >= MAX_STRATEGIC_FACTION_SLOTS || to as usize >= MAX_STRATEGIC_FACTION_SLOTS
        {
            return;
        }
        self.pairs.entry((from, to)).or_default().posture = posture;
    }

    pub fn set_relation(&mut self, from: u8, to: u8, rel: DirectedRelation) {
        if from == to || from as usize >= MAX_STRATEGIC_FACTION_SLOTS || to as usize >= MAX_STRATEGIC_FACTION_SLOTS
        {
            return;
        }
        self.pairs.insert((from, to), rel);
    }

    #[must_use]
    pub fn relation(&self, from: u8, to: u8) -> DirectedRelation {
        if from == to {
            return DirectedRelation {
                posture: EngagementPosture::Ignore,
                tension: 0.0,
                trust: 1.0,
                dependency: 0.0,
            };
        }
        self.pairs.get(&(from, to)).cloned().unwrap_or_default()
    }

    #[must_use]
    pub fn posture(&self, from: u8, to: u8) -> EngagementPosture {
        self.relation(from, to).posture
    }

    /// Growth / town help: either side treats the other as DefendZone.
    #[must_use]
    pub fn friendly(&self, a: u8, b: u8) -> bool {
        a != b && (self.posture(a, b).is_friendly() || self.posture(b, a).is_friendly())
    }

    /// Either direction Contest+.
    #[must_use]
    pub fn hostile_pair(&self, a: u8, b: u8) -> bool {
        a != b && (self.posture(a, b).is_hostile() || self.posture(b, a).is_hostile())
    }

    #[must_use]
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }

    pub fn clear(&mut self) {
        self.pairs.clear();
        self.schema_version = FACTION_RELATIONS_SCHEMA_V1;
    }

    pub fn replace_from(&mut self, other: &Self) {
        self.schema_version = other.schema_version;
        self.pairs = other.pairs.clone();
    }

    pub fn iter_pairs(&self) -> impl Iterator<Item = ((u8, u8), &DirectedRelation)> + '_ {
        self.pairs.iter().map(|(&(a, b), r)| ((a, b), r))
    }
}

/// Hostility matrix for fronts / relax / resolve. Empty book → empty hostility (no war fallback).
#[must_use]
pub fn hostility_from_relations(book: Option<&FactionRelationBook>) -> Hostility {
    let Some(book) = book else {
        return Hostility::default();
    };
    Hostility::from_fn(|a, b| book.hostile_pair(a, b))
}

/// RON seed file (`ScenarioMapV1.relations` path).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RelationSeedFile {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub pairs: Vec<RelationSeedPair>,
}

fn default_schema() -> u32 {
    FACTION_RELATIONS_SCHEMA_V1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelationSeedPair {
    pub from: u8,
    pub to: u8,
    pub posture: EngagementPosture,
    #[serde(default)]
    pub tension: f32,
    #[serde(default = "default_trust")]
    pub trust: f32,
    #[serde(default)]
    pub dependency: f32,
}

fn default_trust() -> f32 {
    0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_faction_web_hostility() {
        // A=0 supplies C=2 (friendly), C fights B=1, A–B neutral.
        let mut book = FactionRelationBook::empty();
        book.set_posture(0, 2, EngagementPosture::DefendZone);
        book.set_posture(2, 0, EngagementPosture::DefendZone);
        book.set_posture(2, 1, EngagementPosture::Contest);
        book.set_posture(1, 2, EngagementPosture::TotalWar);
        // A–B left Ignore.

        let h = hostility_from_relations(Some(&book));
        assert!(h.hostile(1, 2) && h.hostile(2, 1));
        assert!(!h.hostile(0, 1));
        assert!(!h.hostile(0, 2));
        assert!(book.friendly(0, 2));
        assert!(!book.friendly(0, 1));
    }

    #[test]
    fn directed_edge_change_leaves_reverse_and_third_party_untouched() {
        let mut book = FactionRelationBook::empty();
        let reverse_before = book.relation(1, 0);
        let third_before = [book.relation(0, 2), book.relation(2, 0), book.relation(1, 2), book.relation(2, 1)];
        assert_eq!(reverse_before, DirectedRelation::default());

        let edited = DirectedRelation {
            posture: EngagementPosture::TotalWar,
            tension: 0.9,
            trust: 0.05,
            dependency: 0.3,
        };
        book.set_relation(0, 1, edited.clone());

        assert_eq!(book.relation(0, 1), edited);
        assert_eq!(book.relation(1, 0), reverse_before);
        assert_eq!(book.posture(1, 0), EngagementPosture::Ignore);
        let third_after = [book.relation(0, 2), book.relation(2, 0), book.relation(1, 2), book.relation(2, 1)];
        assert_eq!(third_before, third_after);
        assert_eq!(book.pair_count(), 1);
    }

    #[test]
    fn directed_edge_change_preserves_existing_unrelated_edges() {
        let mut book = FactionRelationBook::empty();
        let other = DirectedRelation {
            posture: EngagementPosture::DefendZone,
            tension: 0.2,
            trust: 0.9,
            dependency: 0.6,
        };
        let reverse = DirectedRelation {
            posture: EngagementPosture::Warn,
            tension: 0.4,
            trust: 0.3,
            dependency: 0.1,
        };
        book.set_relation(2, 0, other.clone());
        book.set_relation(1, 0, reverse.clone());

        book.set_relation(
            0,
            1,
            DirectedRelation {
                posture: EngagementPosture::Contest,
                tension: 1.0,
                trust: 0.0,
                dependency: 0.0,
            },
        );

        assert_eq!(book.relation(1, 0), reverse);
        assert_eq!(book.relation(2, 0), other);
        assert_eq!(book.relation(0, 2), DirectedRelation::default());
        assert_eq!(book.pair_count(), 3);
    }

    #[test]
    fn empty_book_is_not_secretly_at_war() {
        let book = FactionRelationBook::empty();
        let h = hostility_from_relations(Some(&book));
        assert!(h.is_empty());
    }

    #[test]
    fn default_book_seeds_player_vs_slot1() {
        let book = FactionRelationBook::default();
        let h = hostility_from_relations(Some(&book));
        assert!(h.hostile(0, 1));
        assert!(!h.hostile(0, 2));
    }

    #[test]
    fn seed_ron_roundtrip() {
        let file = RelationSeedFile {
            schema_version: FACTION_RELATIONS_SCHEMA_V1,
            pairs: vec![
                RelationSeedPair {
                    from: 0,
                    to: 2,
                    posture: EngagementPosture::DefendZone,
                    tension: 0.1,
                    trust: 0.8,
                    dependency: 0.4,
                },
                RelationSeedPair {
                    from: 2,
                    to: 1,
                    posture: EngagementPosture::Contest,
                    tension: 0.7,
                    trust: 0.1,
                    dependency: 0.0,
                },
            ],
        };
        let text = ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::new()).expect("ser");
        let back: RelationSeedFile = ron::from_str(&text).expect("de");
        assert_eq!(back.pairs.len(), 2);
        assert_eq!(back.pairs[0].posture, EngagementPosture::DefendZone);
    }
}
