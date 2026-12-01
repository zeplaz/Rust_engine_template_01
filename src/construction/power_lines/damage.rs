//! Power line segment HP + cut → graph island split (COD-POWER-DAMAGE-SEGMENT-001).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::infrastructure::utility::{UtilityGraph, UtilityNetworkSnapshot};
use crate::render::{compute_island_partition, PowerLineOverlayState, PowerMapOverlayPresentation};

pub const DEFAULT_SEGMENT_MAX_HP: f32 = 100.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PowerLineSegmentHealth {
    pub link_id: u64,
    pub hp: f32,
    pub max_hp: f32,
    pub destroyed: bool,
}

impl PowerLineSegmentHealth {
    #[must_use]
    pub fn new(link_id: u64) -> Self {
        Self {
            link_id,
            hp: DEFAULT_SEGMENT_MAX_HP,
            max_hp: DEFAULT_SEGMENT_MAX_HP,
            destroyed: false,
        }
    }

    /// The circuit is open when the conductor cannot carry current.
    #[must_use]
    pub fn circuit_open(&self) -> bool {
        self.destroyed
            || !self.hp.is_finite()
            || !self.max_hp.is_finite()
            || self.max_hp <= 0.0
            || self.hp <= 0.0
    }

    /// Share of nominal rating still conducted. An open circuit carries nothing.
    #[must_use]
    pub fn load_fraction(&self) -> f32 {
        if self.circuit_open() {
            0.0
        } else {
            (self.hp / self.max_hp).clamp(0.0, 1.0)
        }
    }

    #[must_use]
    pub fn overlay_state(&self) -> PowerLineOverlayState {
        if self.circuit_open() {
            PowerLineOverlayState::Destroyed
        } else if self.hp < self.max_hp {
            PowerLineOverlayState::Damaged
        } else {
            PowerLineOverlayState::Live
        }
    }
}

#[derive(Resource, Debug, Default, Clone)]
pub struct PowerLineDamageBook {
    pub segments: HashMap<u64, PowerLineSegmentHealth>,
    pub cuts_applied: u32,
}

impl PowerLineDamageBook {
    pub fn ensure_segment(&mut self, link_id: u64) -> &mut PowerLineSegmentHealth {
        self.segments
            .entry(link_id)
            .or_insert_with(|| PowerLineSegmentHealth::new(link_id))
    }

    pub fn damage_segment(&mut self, link_id: u64, amount: f32) -> bool {
        let seg = self.ensure_segment(link_id);
        if seg.destroyed {
            return false;
        }
        seg.hp = (seg.hp - amount.max(0.0)).max(0.0);
        if seg.hp <= 0.0 {
            seg.destroyed = true;
            self.cuts_applied = self.cuts_applied.saturating_add(1);
            return true;
        }
        false
    }

    pub fn cut_segment(&mut self, link_id: u64) -> bool {
        let seg = self.ensure_segment(link_id);
        if seg.destroyed {
            return false;
        }
        seg.hp = 0.0;
        seg.destroyed = true;
        self.cuts_applied = self.cuts_applied.saturating_add(1);
        true
    }

    pub fn restore_segment(&mut self, link_id: u64) {
        let seg = self.ensure_segment(link_id);
        seg.hp = seg.max_hp;
        seg.destroyed = false;
    }

    #[must_use]
    pub fn damaged_link_ids(&self) -> HashSet<u64> {
        self.segments
            .values()
            .filter(|s| !s.circuit_open() && s.hp < s.max_hp)
            .map(|s| s.link_id)
            .collect()
    }

    #[must_use]
    pub fn destroyed_link_ids(&self) -> HashSet<u64> {
        self.segments
            .values()
            .filter(|s| s.circuit_open())
            .map(|s| s.link_id)
            .collect()
    }
}

/// Conducted fraction for a committed link. An untracked link is still intact.
/// Callers that also have [`super::works::PowerLineWorksBook`] should multiply by works gate.
#[must_use]
pub fn power_line_load_fraction(book: &PowerLineDamageBook, link_id: u64) -> f32 {
    book.segments
        .get(&link_id)
        .map(PowerLineSegmentHealth::load_fraction)
        .unwrap_or(1.0)
}

/// Damage × works conduction (PG-2).
#[must_use]
pub fn power_line_conduct_fraction(
    damage: &PowerLineDamageBook,
    works: Option<&super::works::PowerLineWorksBook>,
    link_id: u64,
) -> f32 {
    if works.is_some_and(|w| !w.link_conducts(link_id)) {
        return 0.0;
    }
    power_line_load_fraction(damage, link_id)
}

#[must_use]
pub fn preview_island_offline_from_cut(
    utility: &UtilityGraph,
    snap: &UtilityNetworkSnapshot,
    book: &PowerLineDamageBook,
    link_id: u64,
) -> u32 {
    let mut destroyed = book.destroyed_link_ids();
    destroyed.insert(link_id);
    let damaged = book.damaged_link_ids();
    let (_, _, offline, _) = compute_island_partition(utility, snap, &damaged, &destroyed);
    offline
}

pub fn cut_power_line_segment(book: &mut PowerLineDamageBook, link_id: u64) -> bool {
    book.cut_segment(link_id)
}

pub fn damage_power_line_segment(
    book: &mut PowerLineDamageBook,
    link_id: u64,
    amount: f32,
) -> bool {
    book.damage_segment(link_id, amount)
}

pub fn sync_power_damage_to_presentation_system(
    book: Res<PowerLineDamageBook>,
    mut presentation: ResMut<PowerMapOverlayPresentation>,
) {
    presentation.damaged_link_ids = book.damaged_link_ids();
    presentation.destroyed_link_ids = book.destroyed_link_ids();
}

pub fn register_power_segments_from_graph_system(
    utility: Option<Res<UtilityGraph>>,
    mut book: ResMut<PowerLineDamageBook>,
) {
    let Some(utility) = utility else {
        return;
    };
    for edge in &utility.power_edges {
        book.ensure_segment(edge.link_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{
        fixture_utility_network_snapshot, hydrate_utility_graph_from_snapshot,
    };

    #[test]
    fn cut_segment_marks_destroyed_and_previews_island() {
        let snap = fixture_utility_network_snapshot();
        let graph = hydrate_utility_graph_from_snapshot(&snap);
        let mut book = PowerLineDamageBook::default();
        for edge in &graph.power_edges {
            book.ensure_segment(edge.link_id);
        }
        let link = 11_u64;
        let before = preview_island_offline_from_cut(&graph, &snap, &book, link);
        assert!(book.cut_segment(link));
        assert!(book.destroyed_link_ids().contains(&link));
        let after = preview_island_offline_from_cut(&graph, &snap, &book, link);
        assert!(after >= before);
    }

    #[test]
    fn partial_damage_not_destroyed() {
        let mut book = PowerLineDamageBook::default();
        book.damage_segment(5, 30.0);
        let seg = book.segments.get(&5).unwrap();
        assert!(!seg.destroyed);
        assert_eq!(seg.overlay_state(), PowerLineOverlayState::Damaged);
    }

    #[test]
    fn grid_zero_health_opens_the_line_without_the_flag() {
        let mut book = PowerLineDamageBook::default();
        let mut seg = PowerLineSegmentHealth::new(11);
        seg.hp = 0.0;
        seg.destroyed = false;
        book.segments.insert(11, seg);
        assert!(book.destroyed_link_ids().contains(&11));
        assert!(!book.damaged_link_ids().contains(&11));
        assert_eq!(power_line_load_fraction(&book, 11), 0.0);
        assert_eq!(
            book.segments.get(&11).unwrap().overlay_state(),
            PowerLineOverlayState::Destroyed
        );
    }

    #[test]
    fn grid_non_finite_health_opens_the_line() {
        let mut book = PowerLineDamageBook::default();
        let mut seg = PowerLineSegmentHealth::new(11);
        seg.hp = f32::NAN;
        book.segments.insert(11, seg);
        assert!(book.destroyed_link_ids().contains(&11));
        assert_eq!(power_line_load_fraction(&book, 11), 0.0);
    }

    #[test]
    fn grid_cut_drops_carried_load() {
        use crate::infrastructure::utility::graph::apply_utility_power_with_line_load;
        use crate::strategic::InfrastructureGraph;

        let snap = fixture_utility_network_snapshot();
        let graph = hydrate_utility_graph_from_snapshot(&snap);
        let mut book = PowerLineDamageBook::default();
        for edge in &graph.power_edges {
            book.ensure_segment(edge.link_id);
        }
        assert!((power_line_load_fraction(&book, 10) - 1.0).abs() < 1e-5);
        assert!(book.cut_segment(10));
        assert_eq!(power_line_load_fraction(&book, 10), 0.0);
        assert!((power_line_load_fraction(&book, 11) - 1.0).abs() < 1e-5);

        let mut infra = InfrastructureGraph::default();
        apply_utility_power_with_line_load(&graph, &mut infra, |id| {
            power_line_load_fraction(&book, id)
        });
        let carried: f32 = infra.edges.iter().map(|e| e.throughput).sum();
        assert!((carried - 1.0).abs() < 1e-4, "{carried}");
        assert!(infra.edges.iter().any(|e| e.throughput <= 1e-6));
        assert!(infra.edges.iter().any(|e| (e.throughput - 1.0).abs() < 1e-4));
    }

    #[test]
    fn grid_partial_hit_derates_carried_load() {
        use crate::infrastructure::utility::graph::apply_utility_power_with_line_load;
        use crate::strategic::InfrastructureGraph;

        let snap = fixture_utility_network_snapshot();
        let graph = hydrate_utility_graph_from_snapshot(&snap);
        let mut book = PowerLineDamageBook::default();
        assert!(!book.damage_segment(10, 50.0));
        let seg = book.segments.get(&10).unwrap();
        assert!(!seg.circuit_open());
        assert!((power_line_load_fraction(&book, 10) - 0.5).abs() < 1e-5);
        assert!(book.damaged_link_ids().contains(&10));

        let mut infra = InfrastructureGraph::default();
        apply_utility_power_with_line_load(&graph, &mut infra, |id| {
            power_line_load_fraction(&book, id)
        });
        let carried: f32 = infra.edges.iter().map(|e| e.throughput).sum();
        assert!((carried - 1.5).abs() < 1e-4, "{carried}");
    }
}
