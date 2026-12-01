//! PG-6: transformer / substation HP + knockout → incident links act as open (island / LOOP).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::infrastructure::utility::{
    key_is_voltage_bridge, UtilityGraph, UtilityNetworkSnapshot,
};
use crate::render::compute_island_partition;

use super::damage::PowerLineDamageBook;

pub const DEFAULT_NODE_MAX_HP: f32 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerNodeKind {
    Transformer,
    Substation,
    Other,
}

impl PowerNodeKind {
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        let k = key.to_ascii_lowercase();
        if k.starts_with("xfmr_") || k.contains("transformer") {
            Self::Transformer
        } else if k.starts_with("sub_") || k.contains("substation") {
            Self::Substation
        } else {
            Self::Other
        }
    }

    #[must_use]
    pub fn is_knockout_target(self) -> bool {
        matches!(self, Self::Transformer | Self::Substation)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PowerNodeHealth {
    pub node_id: u64,
    pub kind: PowerNodeKind,
    pub hp: f32,
    pub max_hp: f32,
    pub destroyed: bool,
}

impl PowerNodeHealth {
    #[must_use]
    pub fn new(node_id: u64, kind: PowerNodeKind) -> Self {
        Self {
            node_id,
            kind,
            hp: DEFAULT_NODE_MAX_HP,
            max_hp: DEFAULT_NODE_MAX_HP,
            destroyed: false,
        }
    }

    #[must_use]
    pub fn circuit_open(&self) -> bool {
        self.destroyed || self.hp <= 0.0 || !self.hp.is_finite()
    }
}

/// Sole writers: register + damage / repair APIs.
#[derive(Resource, Debug, Default, Clone)]
pub struct PowerNodeDamageBook {
    pub nodes: HashMap<u64, PowerNodeHealth>,
    pub knockouts_applied: u32,
}

impl PowerNodeDamageBook {
    pub fn ensure_node(&mut self, node_id: u64, kind: PowerNodeKind) -> &mut PowerNodeHealth {
        self.nodes
            .entry(node_id)
            .or_insert_with(|| PowerNodeHealth::new(node_id, kind))
    }

    pub fn damage_node(&mut self, node_id: u64, amount: f32) -> bool {
        let Some(node) = self.nodes.get_mut(&node_id) else {
            return false;
        };
        if !node.kind.is_knockout_target() || node.destroyed {
            return false;
        }
        node.hp = (node.hp - amount.max(0.0)).max(0.0);
        if node.hp <= 0.0 {
            node.destroyed = true;
            self.knockouts_applied = self.knockouts_applied.saturating_add(1);
            return true;
        }
        false
    }

    pub fn knockout_node(&mut self, node_id: u64) -> bool {
        let Some(node) = self.nodes.get_mut(&node_id) else {
            return false;
        };
        if !node.kind.is_knockout_target() || node.destroyed {
            return false;
        }
        node.hp = 0.0;
        node.destroyed = true;
        self.knockouts_applied = self.knockouts_applied.saturating_add(1);
        true
    }

    pub fn restore_node(&mut self, node_id: u64) {
        if let Some(node) = self.nodes.get_mut(&node_id) {
            node.hp = node.max_hp;
            node.destroyed = false;
        }
    }

    #[must_use]
    pub fn destroyed_node_ids(&self) -> HashSet<u64> {
        self.nodes
            .values()
            .filter(|n| n.circuit_open())
            .map(|n| n.node_id)
            .collect()
    }
}

/// Links that cannot conduct because an endpoint bridge node is knocked out.
#[must_use]
pub fn blocked_links_from_destroyed_nodes(
    utility: &UtilityGraph,
    book: &PowerNodeDamageBook,
) -> HashSet<u64> {
    let destroyed = book.destroyed_node_ids();
    if destroyed.is_empty() {
        return HashSet::new();
    }
    utility
        .power_edges
        .iter()
        .filter(|e| destroyed.contains(&e.from) || destroyed.contains(&e.to))
        .map(|e| e.link_id)
        .collect()
}

/// Preview offline buildings if this bridge node is knocked out (does not mutate).
#[must_use]
pub fn preview_island_offline_from_node_knockout(
    utility: &UtilityGraph,
    snap: &UtilityNetworkSnapshot,
    line_book: &PowerLineDamageBook,
    node_book: &PowerNodeDamageBook,
    node_id: u64,
) -> u32 {
    let mut destroyed_links = line_book.destroyed_link_ids();
    destroyed_links.extend(blocked_links_from_destroyed_nodes(utility, node_book));
    for edge in &utility.power_edges {
        if edge.from == node_id || edge.to == node_id {
            destroyed_links.insert(edge.link_id);
        }
    }
    let damaged = line_book.damaged_link_ids();
    let (_, _, offline, _) = compute_island_partition(utility, snap, &damaged, &destroyed_links);
    offline
}

#[must_use]
pub fn knockout_preview_message(kind: PowerNodeKind, offline: u32) -> String {
    let noun = match kind {
        PowerNodeKind::Transformer => "transformer",
        PowerNodeKind::Substation => "substation",
        PowerNodeKind::Other => "node",
    };
    if offline == 0 {
        format!("Knockout {noun} → no consumers lost")
    } else {
        format!("Knockout {noun} → darkens district · {offline} offline")
    }
}

pub fn damage_power_node(book: &mut PowerNodeDamageBook, node_id: u64, amount: f32) -> bool {
    book.damage_node(node_id, amount)
}

pub fn knockout_power_node(book: &mut PowerNodeDamageBook, node_id: u64) -> bool {
    book.knockout_node(node_id)
}

pub fn restore_power_node(book: &mut PowerNodeDamageBook, node_id: u64) {
    book.restore_node(node_id);
}

pub fn register_power_nodes_from_graph_system(
    utility: Option<Res<UtilityGraph>>,
    mut book: ResMut<PowerNodeDamageBook>,
) {
    let Some(utility) = utility else {
        return;
    };
    for node in &utility.nodes {
        if !key_is_voltage_bridge(&node.key) {
            continue;
        }
        book.ensure_node(node.id, PowerNodeKind::from_key(&node.key));
    }
}

pub fn sync_power_node_damage_to_presentation_system(
    utility: Option<Res<UtilityGraph>>,
    node_book: Res<PowerNodeDamageBook>,
    mut presentation: ResMut<crate::render::PowerMapOverlayPresentation>,
) {
    let Some(utility) = utility else {
        return;
    };
    let blocked = blocked_links_from_destroyed_nodes(&utility, &node_book);
    presentation.destroyed_link_ids.extend(blocked);
}

#[must_use]
pub fn nearest_knockout_node(
    utility: &UtilityGraph,
    book: &PowerNodeDamageBook,
    cursor: Vec2,
    radius: f32,
) -> Option<(u64, PowerNodeKind, f32)> {
    let mut best: Option<(u64, PowerNodeKind, f32)> = None;
    for node in &utility.nodes {
        let kind = PowerNodeKind::from_key(&node.key);
        if !kind.is_knockout_target() {
            continue;
        }
        if book.nodes.get(&node.id).is_some_and(|h| h.circuit_open()) {
            continue;
        }
        let d = node.position.distance(cursor);
        if d <= radius && best.map(|(_, _, bd)| d < bd).unwrap_or(true) {
            best = Some((node.id, kind, d));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{
        fixture_utility_network_snapshot, hydrate_utility_graph_from_snapshot, PowerLine,
        UtilityLink, UtilityNetworkSnapshot, VoltageClass,
    };

    fn bridged_grid() -> (UtilityGraph, UtilityNetworkSnapshot) {
        let snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![
                "plant_0_0".into(),
                "sub_5_0".into(),
                "town_10_0".into(),
            ],
            edges: vec![
                UtilityLink {
                    id: 1,
                    head: "plant_0_0".into(),
                    tail: "sub_5_0".into(),
                    utility_type: "power".into(),
                },
                UtilityLink {
                    id: 2,
                    head: "sub_5_0".into(),
                    tail: "town_10_0".into(),
                    utility_type: "power".into(),
                },
            ],
            power_lines: vec![
                PowerLine {
                    link_id: 1,
                    voltage: VoltageClass::High,
                },
                PowerLine {
                    link_id: 2,
                    voltage: VoltageClass::Low,
                },
            ],
            water_pipes: vec![],
        };
        (hydrate_utility_graph_from_snapshot(&snap), snap)
    }

    #[test]
    fn knockout_substation_blocks_incident_links_and_darkens_load() {
        let (graph, snap) = bridged_grid();
        let sub = graph.nodes.iter().find(|n| n.key == "sub_5_0").unwrap().id;
        let mut nodes = PowerNodeDamageBook::default();
        nodes.ensure_node(sub, PowerNodeKind::Substation);
        let lines = PowerLineDamageBook::default();
        let before = preview_island_offline_from_node_knockout(&graph, &snap, &lines, &nodes, sub);
        assert!(nodes.knockout_node(sub));
        let blocked = blocked_links_from_destroyed_nodes(&graph, &nodes);
        assert!(blocked.contains(&1) && blocked.contains(&2));
        let after = preview_island_offline_from_node_knockout(&graph, &snap, &lines, &nodes, sub);
        assert!(after >= before);
        assert!(after >= 1, "town should go offline after sub KO");
    }

    #[test]
    fn plant_node_is_not_a_knockout_target() {
        let graph = hydrate_utility_graph_from_snapshot(&fixture_utility_network_snapshot());
        let plant = graph
            .nodes
            .iter()
            .find(|n| n.key.contains("plant") || n.key.starts_with("pwr_"))
            .map(|n| n.id);
        let Some(plant) = plant else {
            return;
        };
        let mut book = PowerNodeDamageBook::default();
        book.ensure_node(plant, PowerNodeKind::from_key("plant_0_0"));
        assert!(!book.knockout_node(plant));
    }
}
