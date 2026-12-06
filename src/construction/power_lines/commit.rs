//! Commit validated power line segments → [`UtilityNetworkSnapshot`] + [`UtilityGraph`].

use bevy::prelude::*;

use crate::economy::logistics::orders::model::OwnerId;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::infrastructure::utility::{
    hydrate_utility_graph_from_snapshot, PowerLine, UtilityGraph, UtilityLink,
    UtilityNetworkSnapshot, VoltageClass,
};

use super::placement::ActivePowerLinePlacement;
use super::works::{register_power_link_works, PowerLineWorksBook};

#[must_use]
pub fn node_key_for_world(p: Vec3) -> String {
    format!("pwr_{}_{}", p.x.floor() as i32, p.z.floor() as i32)
}

#[must_use]
pub fn node_position_from_key(key: &str) -> Vec2 {
    for prefix in ["pwr_", "plant_", "sub_", "xfmr_"] {
        if let Some(rest) = key.strip_prefix(prefix) {
            let mut parts = rest.split('_');
            if let (Some(xs), Some(zs)) = (parts.next(), parts.next()) {
                if let (Ok(x), Ok(z)) = (xs.parse::<i32>(), zs.parse::<i32>()) {
                    return Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
                }
            }
        }
    }
    Vec2::ZERO
}

/// Prefer an existing facility node (`plant_`/`sub_`/`xfmr_`) at the tile, else `pwr_`.
#[must_use]
pub fn resolve_endpoint_key_at(snap: &UtilityNetworkSnapshot, p: Vec3) -> String {
    let x = p.x.floor() as i32;
    let z = p.z.floor() as i32;
    for prefix in ["plant", "sub", "xfmr", "pwr"] {
        let key = format!("{prefix}_{x}_{z}");
        if snap.nodes.iter().any(|n| n == &key) {
            return key;
        }
    }
    node_key_for_world(p)
}

fn next_link_id(snap: &UtilityNetworkSnapshot) -> u64 {
    snap.edges
        .iter()
        .map(|e| e.id)
        .chain(snap.power_lines.iter().map(|p| p.link_id))
        .max()
        .unwrap_or(100)
        .saturating_add(1)
}

fn ensure_node(snap: &mut UtilityNetworkSnapshot, key: &str) {
    if !snap.nodes.iter().any(|n| n == key) {
        snap.nodes.push(key.to_string());
    }
}

/// PG-1 / J-3: if `key` lands mid-span on an existing power edge, split that edge at the tee.
fn split_power_edge_at_tee(snap: &mut UtilityNetworkSnapshot, key: &str) {
    let at = node_position_from_key(key);
    if at == Vec2::ZERO && !key.starts_with("pwr_0_0") {
        return;
    }
    let mut split: Option<(usize, u64, String, String, VoltageClass)> = None;
    for (ei, edge) in snap.edges.iter().enumerate() {
        if !edge.utility_type.eq_ignore_ascii_case("power")
            && !snap.power_lines.iter().any(|p| p.link_id == edge.id)
        {
            continue;
        }
        if edge.head == key || edge.tail == key {
            return;
        }
        let a = node_position_from_key(&edge.head);
        let b = node_position_from_key(&edge.tail);
        let (t, dist) = crate::construction::network_junction::project(at, a, b);
        if !(0.05..=0.95).contains(&t) || dist > crate::construction::JOIN_SNAP_TILES {
            continue;
        }
        let voltage = snap
            .power_lines
            .iter()
            .find(|p| p.link_id == edge.id)
            .map(|p| p.voltage)
            .unwrap_or(VoltageClass::Medium);
        split = Some((ei, edge.id, edge.head.clone(), edge.tail.clone(), voltage));
        break;
    }
    let Some((ei, old_id, head, tail, voltage)) = split else {
        return;
    };
    snap.edges.remove(ei);
    snap.power_lines.retain(|p| p.link_id != old_id);
    ensure_node(snap, key);
    let id_a = next_link_id(snap);
    snap.edges.push(UtilityLink {
        id: id_a,
        head,
        tail: key.to_string(),
        utility_type: "power".into(),
    });
    snap.power_lines.push(PowerLine {
        link_id: id_a,
        voltage,
    });
    let id_b = next_link_id(snap);
    snap.edges.push(UtilityLink {
        id: id_b,
        head: key.to_string(),
        tail,
        utility_type: "power".into(),
    });
    snap.power_lines.push(PowerLine {
        link_id: id_b,
        voltage,
    });
}

/// Enqueue graph edges for each valid preview segment; rehydrates [`UtilityGraph`].
/// PG-2: registers a works bill per new link (`works`); conduction waits until supplied.
pub fn commit_power_line_to_utility_graph(
    placement: &mut ActivePowerLinePlacement,
    snap: &mut UtilityNetworkSnapshot,
    graph: &mut UtilityGraph,
    voltage: VoltageClass,
) {
    commit_power_line_to_utility_graph_with_works(placement, snap, graph, None, voltage);
}

/// Same as [`commit_power_line_to_utility_graph`], optionally charging works.
pub fn commit_power_line_to_utility_graph_with_works(
    placement: &mut ActivePowerLinePlacement,
    snap: &mut UtilityNetworkSnapshot,
    graph: &mut UtilityGraph,
    works: Option<&mut PowerLineWorksBook>,
    voltage: VoltageClass,
) {
    let who = PowerCommitOwner { owner: OwnerId::PLAYER, metres_per_unit: TILE_METRES_GAMEPLAY };
    commit_power_line_for_owner(placement, snap, graph, works, voltage, who);
}

/// Who pays for a committed line, and the unit its segment points are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerCommitOwner {
    /// Faction charged for the works bill.
    pub owner: OwnerId,
    /// Metres per segment-point unit: the draw tool's map tiles ([`TILE_METRES_GAMEPLAY`]) or
    /// 1.0 for metre points (service drops, which use the attach book's metre keys).
    pub metres_per_unit: f32,
}

/// The power-line commit funnel: every line (player draw tool, service drop) enters the
/// snapshot, graph and works book here.
pub fn commit_power_line_for_owner(
    placement: &mut ActivePowerLinePlacement,
    snap: &mut UtilityNetworkSnapshot,
    graph: &mut UtilityGraph,
    mut works: Option<&mut PowerLineWorksBook>,
    voltage: VoltageClass,
    who: PowerCommitOwner,
) {
    // Works bills take map-tile points.
    let to_tiles = who.metres_per_unit / TILE_METRES_GAMEPLAY;
    if placement.generated_segments.is_empty()
        || placement
            .generated_segments
            .iter()
            .any(|seg| !seg.valid)
    {
        return;
    }

    let segments: Vec<_> = placement.generated_segments.clone();
    let mut added = 0_u32;
    for seg in &segments {
        let head_key = resolve_endpoint_key_at(snap, seg.start);
        let tail_key = resolve_endpoint_key_at(snap, seg.end);
        if head_key == tail_key {
            continue;
        }
        ensure_node(snap, &head_key);
        ensure_node(snap, &tail_key);
        // Mid-span tees: split any existing edge under the new endpoints first.
        split_power_edge_at_tee(snap, &head_key);
        split_power_edge_at_tee(snap, &tail_key);
        let link_id = next_link_id(snap);
        snap.edges.push(UtilityLink {
            id: link_id,
            head: head_key.clone(),
            tail: tail_key.clone(),
            utility_type: "power".into(),
        });
        snap.power_lines.push(PowerLine { link_id, voltage });
        if let Some(book) = works.as_mut() {
            register_power_link_works(
                book,
                link_id,
                Vec2::new(seg.start.x, seg.start.z) * to_tiles,
                Vec2::new(seg.end.x, seg.end.z) * to_tiles,
                voltage,
                who.owner,
            );
        }
        added = added.saturating_add(1);
    }
    if added == 0 {
        return;
    }

    *graph = hydrate_utility_graph_from_snapshot(snap);
    for node in &mut graph.nodes {
        if node.key.starts_with("pwr_")
            || node.key.starts_with("plant_")
            || node.key.starts_with("sub_")
            || node.key.starts_with("xfmr_")
        {
            node.position = node_position_from_key(&node.key);
        }
    }

    placement.clear_path();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::fixture_utility_network_snapshot;

    #[test]
    fn commit_adds_power_edge_to_snapshot_and_graph() {
        let mut placement = ActivePowerLinePlacement::default();
        placement
            .generated_segments
            .push(super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(1.5, 0.0, 1.5),
                end: Vec3::new(5.5, 0.0, 1.5),
                valid: true,
            });
        let mut snap = fixture_utility_network_snapshot();
        let before = snap.edges.len();
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        commit_power_line_to_utility_graph_with_works(
            &mut placement,
            &mut snap,
            &mut graph,
            None,
            VoltageClass::Medium,
        );
        assert_eq!(snap.edges.len(), before + 1);
        assert!(graph.power_edges.len() > 2);
        assert!(placement.control_points.is_empty());
    }

    #[test]
    fn grid_invalid_leg_blocks_commit() {
        let mut placement = ActivePowerLinePlacement::default();
        placement.control_points.push(Vec3::new(1.5, 0.0, 1.5));
        placement.generated_segments.push(
            super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(1.5, 0.0, 1.5),
                end: Vec3::new(5.5, 0.0, 1.5),
                valid: true,
            },
        );
        placement.generated_segments.push(
            super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(5.5, 0.0, 1.5),
                end: Vec3::new(5.6, 0.0, 1.6),
                valid: false,
            },
        );
        let mut snap = fixture_utility_network_snapshot();
        let before_edges = snap.edges.len();
        let before_lines = snap.power_lines.len();
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        let before_power = graph.power_edges.len();
        commit_power_line_to_utility_graph_with_works(
            &mut placement,
            &mut snap,
            &mut graph,
            None,
            VoltageClass::Medium,
        );
        assert_eq!(snap.edges.len(), before_edges);
        assert_eq!(snap.power_lines.len(), before_lines);
        assert_eq!(graph.power_edges.len(), before_power);
        assert_eq!(placement.control_points.len(), 1);
    }

    #[test]
    fn grid_collapsed_span_keeps_the_draft() {
        let mut placement = ActivePowerLinePlacement::default();
        placement.control_points.push(Vec3::new(0.2, 0.0, 0.2));
        placement
            .generated_segments
            .push(super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(0.2, 0.0, 0.2),
                end: Vec3::new(0.8, 0.0, 0.2),
                valid: true,
            });
        let mut snap = fixture_utility_network_snapshot();
        let before = snap.edges.len();
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        commit_power_line_to_utility_graph_with_works(
            &mut placement,
            &mut snap,
            &mut graph,
            None,
            VoltageClass::Medium,
        );
        assert_eq!(snap.edges.len(), before);
        assert_eq!(placement.control_points.len(), 1);
        assert_eq!(placement.generated_segments.len(), 1);
    }

    #[test]
    fn mid_span_tee_splits_existing_edge() {
        let mut snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec!["plant_0_0".into(), "pwr_10_0".into()],
            edges: vec![UtilityLink {
                id: 10,
                head: "plant_0_0".into(),
                tail: "pwr_10_0".into(),
                utility_type: "power".into(),
            }],
            power_lines: vec![PowerLine {
                link_id: 10,
                voltage: VoltageClass::High,
            }],
            water_pipes: vec![],
        };
        let mut placement = ActivePowerLinePlacement::default();
        placement.generated_segments.push(
            super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(5.5, 0.0, 0.5),
                end: Vec3::new(5.5, 0.0, 6.5),
                valid: true,
            },
        );
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        let mut works = PowerLineWorksBook::default();
        commit_power_line_to_utility_graph_with_works(
            &mut placement,
            &mut snap,
            &mut graph,
            Some(&mut works),
            VoltageClass::Medium,
        );
        assert!(!works.works.is_empty(), "PG-2 works registered");
        assert!(works.works.values().any(|w| !w.supplied()));
        assert!(
            snap.nodes.iter().any(|n| n == "pwr_5_0"),
            "tee node present: {:?}",
            snap.nodes
        );
        assert!(
            !snap.edges.iter().any(|e| e.id == 10),
            "original span removed"
        );
        assert!(
            snap.edges.len() >= 3,
            "split + spur: {:?}",
            snap.edges
        );
    }
}
