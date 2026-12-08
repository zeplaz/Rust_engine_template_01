//! PG-1: snap power endpoints to facility ports, poles, and mid-span tees.

use bevy::math::Vec2;
use bevy::prelude::Vec3;

use crate::construction::network_junction::{project, JOIN_SNAP_TILES};
use crate::infrastructure::utility::{UtilityGraph, UtilityGraphNode};
use crate::infrastructure::VoltageClass;

use super::routing::snap_power_grid;

/// What the cursor snapped to.
#[derive(Clone, Debug, PartialEq)]
pub enum PowerSnapTarget {
    /// Existing graph node (plant / sub / xfmr / pole).
    Node { key: String, position: Vec3 },
    /// Mid-span on an existing power edge (tee).
    Tee {
        position: Vec3,
        link_id: u64,
        t: f32,
    },
    /// Grid cell only.
    Grid(Vec3),
}

impl PowerSnapTarget {
    #[must_use]
    pub fn world(&self) -> Vec3 {
        match self {
            Self::Node { position, .. } | Self::Tee { position, .. } | Self::Grid(position) => {
                *position
            }
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Node { key, .. } => short_node_label(key),
            Self::Tee { .. } => "tee".into(),
            Self::Grid(p) => format!("({}, {})", p.x.floor() as i32, p.z.floor() as i32),
        }
    }
}

#[must_use]
pub fn short_node_label(key: &str) -> String {
    if let Some(rest) = key.strip_prefix("plant_") {
        return format!("plant {rest}");
    }
    if let Some(rest) = key.strip_prefix("sub_") {
        return format!("sub {rest}");
    }
    if let Some(rest) = key.strip_prefix("xfmr_") {
        return format!("xfmr {rest}");
    }
    if let Some(rest) = key.strip_prefix("pwr_") {
        return format!("pole {rest}");
    }
    key.to_string()
}

fn node_xz(n: &UtilityGraphNode) -> Vec2 {
    n.position
}

/// Snap `raw` to the nearest utility node or mid-span within [`JOIN_SNAP_TILES`].
#[must_use]
pub fn snap_power_endpoint(raw: Vec3, graph: &UtilityGraph, grid_snap: bool) -> PowerSnapTarget {
    let p = Vec2::new(raw.x, raw.z);
    let mut best_node: Option<(f32, &UtilityGraphNode)> = None;
    for n in &graph.nodes {
        let d = node_xz(n).distance(p);
        if d <= JOIN_SNAP_TILES && best_node.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best_node = Some((d, n));
        }
    }
    if let Some((_, n)) = best_node {
        return PowerSnapTarget::Node {
            key: n.key.clone(),
            position: Vec3::new(n.position.x, raw.y, n.position.y),
        };
    }

    let mut best_tee: Option<(f32, u64, f32, Vec2)> = None;
    for edge in &graph.power_edges {
        let Some(a) = graph.nodes.iter().find(|n| n.id == edge.from) else {
            continue;
        };
        let Some(b) = graph.nodes.iter().find(|n| n.id == edge.to) else {
            continue;
        };
        let (t, dist) = project(p, a.position, b.position);
        if !(0.05..=0.95).contains(&t) || dist > JOIN_SNAP_TILES {
            continue;
        }
        if best_tee.as_ref().is_none_or(|(bd, _, _, _)| dist < *bd) {
            let at = a.position + (b.position - a.position) * t;
            best_tee = Some((dist, edge.link_id, t, at));
        }
    }
    if let Some((_, link_id, t, at)) = best_tee {
        return PowerSnapTarget::Tee {
            position: Vec3::new(at.x, raw.y, at.y),
            link_id,
            t,
        };
    }

    let grid = if grid_snap {
        snap_power_grid(raw)
    } else {
        raw
    };
    PowerSnapTarget::Grid(grid)
}

/// Marker the tool readout looks for (a join that carries no power without a transformer).
pub const NEEDS_TRANSFORMER: &str = "needs a transformer";

/// Voltage of the line a join lands on, when it differs from the line being drawn and no
/// substation / transformer bridges it (conduction hops voltage only there, PG-0). Plants feed
/// any voltage; a grid point joins nothing.
#[must_use]
pub fn snap_voltage_conflict(target: &PowerSnapTarget, graph: &UtilityGraph, voltage: VoltageClass) -> Option<VoltageClass> {
    let on: Vec<VoltageClass> = match target {
        PowerSnapTarget::Grid(_) => return None,
        PowerSnapTarget::Tee { link_id, .. } => {
            graph.power_edges.iter().filter(|e| e.link_id == *link_id).map(|e| e.voltage).collect()
        }
        PowerSnapTarget::Node { key, .. } => {
            if !key.starts_with("pwr_") {
                return None;
            }
            let id = graph.nodes.iter().find(|n| &n.key == key).map(|n| n.id)?;
            graph.power_edges.iter().filter(|e| e.from == id || e.to == id).map(|e| e.voltage).collect()
        }
    };
    if on.is_empty() || on.contains(&voltage) {
        return None;
    }
    on.first().copied()
}

/// Snap label for the tool readout, flagged when the join needs a transformer.
#[must_use]
pub fn snap_label_for_voltage(target: &PowerSnapTarget, graph: &UtilityGraph, voltage: VoltageClass) -> String {
    match snap_voltage_conflict(target, graph, voltage) {
        Some(other) => format!("{} ({} line, {NEEDS_TRANSFORMER})", target.label(), voltage_short(other)),
        None => target.label(),
    }
}

fn voltage_short(v: VoltageClass) -> &'static str {
    match v {
        VoltageClass::Low => "LV",
        VoltageClass::Medium => "MV",
        VoltageClass::High => "HV",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{
        UtilityGraph, UtilityGraphEdge, UtilityGraphNode,
    };
    use crate::infrastructure::VoltageClass;

    fn graph_with_span() -> UtilityGraph {
        UtilityGraph {
            nodes: vec![
                UtilityGraphNode {
                    id: 1,
                    key: "plant_0_0".into(),
                    position: Vec2::new(0.5, 0.5),
                },
                UtilityGraphNode {
                    id: 2,
                    key: "pwr_10_0".into(),
                    position: Vec2::new(10.5, 0.5),
                },
            ],
            power_edges: vec![UtilityGraphEdge {
                from: 1,
                to: 2,
                link_id: 42,
                throughput: 1.0,
                voltage: VoltageClass::Medium, owner_slot: 0 }],
            hydrated_from_snapshot: true,
        }
    }

    #[test]
    fn snaps_to_plant_port() {
        let g = graph_with_span();
        let t = snap_power_endpoint(Vec3::new(0.7, 0.0, 0.6), &g, true);
        match t {
            PowerSnapTarget::Node { key, .. } => assert_eq!(key, "plant_0_0"),
            other => panic!("expected node, got {other:?}"),
        }
    }

    #[test]
    fn snaps_to_mid_span_tee() {
        let g = graph_with_span();
        let t = snap_power_endpoint(Vec3::new(5.5, 0.0, 0.6), &g, true);
        match t {
            PowerSnapTarget::Tee { link_id, .. } => assert_eq!(link_id, 42),
            other => panic!("expected tee, got {other:?}"),
        }
    }

    #[test]
    fn joining_another_voltage_without_a_transformer_is_flagged() {
        let g = graph_with_span();
        let tee = snap_power_endpoint(Vec3::new(5.5, 0.0, 0.6), &g, true);
        let pole = snap_power_endpoint(Vec3::new(10.6, 0.0, 0.6), &g, true);
        let plant = snap_power_endpoint(Vec3::new(0.7, 0.0, 0.6), &g, true);
        assert_eq!(snap_voltage_conflict(&tee, &g, VoltageClass::Medium), None, "same voltage");
        assert_eq!(snap_voltage_conflict(&tee, &g, VoltageClass::Low), Some(VoltageClass::Medium), "LV tee on an MV span");
        assert_eq!(snap_voltage_conflict(&pole, &g, VoltageClass::High), Some(VoltageClass::Medium), "HV onto an MV pole");
        assert_eq!(snap_voltage_conflict(&plant, &g, VoltageClass::High), None, "plants feed any voltage");
        assert!(snap_label_for_voltage(&pole, &g, VoltageClass::Low).contains(NEEDS_TRANSFORMER));
    }
}
