//! Commit validated power line segments → [`UtilityNetworkSnapshot`] + [`UtilityGraph`].
//!
//! Units: node **keys** name a 1 m cell (`pwr_<x>_<z>` in metres — what the attach book, blast
//! damage and dumps read); [`UtilityGraphNode::position`](crate::infrastructure::UtilityGraphNode)
//! is the map coordinate in 16 m tiles (what the line tool, snap, overlays and renderers read).
//! Segments arrive in tiles (the tool's frame) and are keyed in metres here.

use bevy::prelude::*;

use crate::economy::logistics::orders::model::OwnerId;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::infrastructure::utility::{
    hydrate_utility_graph_from_snapshot, PowerLine, UtilityGraph, UtilityLink,
    UtilityNetworkSnapshot, VoltageClass,
};

use super::placement::ActivePowerLinePlacement;
use super::works::{register_power_link_works, PowerLineWorksBook};

/// Pole key for a point in **metres** (world XZ in `x` / `z`).
#[must_use]
pub fn node_key_for_world(p: Vec3) -> String {
    format!("pwr_{}_{}", p.x.floor() as i32, p.z.floor() as i32)
}

/// Metre cell centre a key names (`None` for keys without a cell).
#[must_use]
pub fn node_metres_from_key(key: &str) -> Option<Vec2> {
    for prefix in ["pwr_", "plant_", "sub_", "xfmr_"] {
        if let Some(rest) = key.strip_prefix(prefix) {
            let mut parts = rest.split('_');
            if let (Some(xs), Some(zs)) = (parts.next(), parts.next()) {
                if let (Ok(x), Ok(z)) = (xs.parse::<i32>(), zs.parse::<i32>()) {
                    return Some(Vec2::new(x as f32 + 0.5, z as f32 + 0.5));
                }
            }
        }
    }
    None
}

/// Map position (16 m tiles) of a node key's metre cell; `Vec2::ZERO` for unkeyed nodes.
#[must_use]
pub fn node_position_from_key(key: &str) -> Vec2 {
    node_metres_from_key(key).map_or(Vec2::ZERO, |m| m / TILE_METRES_GAMEPLAY)
}

/// Prefer an existing facility node (`plant_`/`sub_`/`xfmr_`) in the metre cell under `p`
/// (a tool point in **tiles**), else a `pwr_` pole there.
#[must_use]
pub fn resolve_endpoint_key_at(snap: &UtilityNetworkSnapshot, p: Vec3) -> String {
    let m = p * TILE_METRES_GAMEPLAY;
    let x = m.x.floor() as i32;
    let z = m.z.floor() as i32;
    for prefix in ["plant", "sub", "xfmr", "pwr"] {
        let key = format!("{prefix}_{x}_{z}");
        if snap.nodes.iter().any(|n| n == &key) {
            return key;
        }
    }
    node_key_for_world(m)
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

/// How close (tiles) a new endpoint must be to an existing span to tee into it at commit: on the
/// span, give or take the 1 m key cell. The draw tool already snaps a click within
/// [`crate::construction::JOIN_SNAP_TILES`] onto the span in preview, so an intended tee arrives
/// here on the line. With the wide snap here too, every planner drop passing 12 m from a
/// neighbour's line teed into it and meshed separate transformers' LV networks (12-09 town test).
const TEE_ON_SPAN_TILES: f32 = 0.1;

/// PG-1 / J-3: if `key` lands mid-span on an existing power edge **of the same voltage**, split
/// that edge at the tee. Lines of different voltage cross without joining: only a substation or
/// transformer changes voltage (an LV pole 12 m from an MV feeder teed into it and bypassed the
/// transformer in the 12-09 town test).
fn split_power_edge_at_tee(snap: &mut UtilityNetworkSnapshot, key: &str, voltage_of_new: VoltageClass) {
    let Some(at) = node_metres_from_key(key).map(|m| m / TILE_METRES_GAMEPLAY) else {
        return;
    };
    let mut split: Option<(usize, u64, String, String, VoltageClass, u8)> = None;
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
        if !(0.05..=0.95).contains(&t) || dist > TEE_ON_SPAN_TILES {
            continue;
        }
        // Both halves keep the split line's voltage and owner (PG-14: a tee on an AI line
        // must not hand it to the player).
        let (voltage, owner_slot) = snap
            .power_lines
            .iter()
            .find(|p| p.link_id == edge.id)
            .map(|p| (p.voltage, p.owner_slot))
            .unwrap_or((VoltageClass::Medium, 0));
        if voltage != voltage_of_new {
            continue;
        }
        split = Some((ei, edge.id, edge.head.clone(), edge.tail.clone(), voltage, owner_slot));
        break;
    }
    let Some((ei, old_id, head, tail, voltage, owner_slot)) = split else {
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
        voltage, owner_slot });
    let id_b = next_link_id(snap);
    snap.edges.push(UtilityLink {
        id: id_b,
        head: key.to_string(),
        tail,
        utility_type: "power".into(),
    });
    snap.power_lines.push(PowerLine {
        link_id: id_b,
        voltage, owner_slot });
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

/// Same as [`commit_power_line_to_utility_graph`], optionally charging works (player-owned).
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
    works: Option<&mut PowerLineWorksBook>,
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
    // `commit_power_segments` takes tool-frame tiles; metre points (service drops) scale down.
    let segments: Vec<_> = placement
        .generated_segments
        .iter()
        .cloned()
        .map(|mut seg| {
            seg.start *= to_tiles;
            seg.end *= to_tiles;
            seg
        })
        .collect();
    if commit_power_segments(&segments, snap, graph, works, voltage, who.owner) > 0 {
        placement.clear_path();
    }
}

/// The one power-line commit (player tool, scripted / AI requests, prebuilt grids): each segment
/// (tool frame, **tiles**) becomes a link keyed in metres; mid-span tees split existing links;
/// with `works`, each link gets a bill billed to `owner` and conducts only once supplied.
/// Returns links added; rehydrates [`UtilityGraph`] when any were.
pub fn commit_power_segments(
    segments: &[super::placement::PowerLineSegmentPreview],
    snap: &mut UtilityNetworkSnapshot,
    graph: &mut UtilityGraph,
    mut works: Option<&mut PowerLineWorksBook>,
    voltage: VoltageClass,
    owner: OwnerId,
) -> u32 {
    let mut added = 0_u32;
    for seg in segments.iter().filter(|s| s.valid) {
        let head_key = resolve_endpoint_key_at(snap, seg.start);
        let tail_key = resolve_endpoint_key_at(snap, seg.end);
        if head_key == tail_key {
            continue;
        }
        // A span already strung between the same two poles is not strung again: a re-planned
        // hookup stacked 46 copies of one drop (each with its own works bill).
        let same = |l: &UtilityLink| {
            l.utility_type == "power"
                && ((l.head == head_key && l.tail == tail_key) || (l.head == tail_key && l.tail == head_key))
        };
        if snap.edges.iter().any(same) {
            continue;
        }
        ensure_node(snap, &head_key);
        ensure_node(snap, &tail_key);
        // Mid-span tees: split any existing edge under the new endpoints first.
        split_power_edge_at_tee(snap, &head_key, voltage);
        split_power_edge_at_tee(snap, &tail_key, voltage);
        let link_id = next_link_id(snap);
        snap.edges.push(UtilityLink {
            id: link_id,
            head: head_key.clone(),
            tail: tail_key.clone(),
            utility_type: "power".into(),
        });
        snap.power_lines.push(PowerLine {
            link_id,
            voltage,
            owner_slot: owner.0,
        });
        if let Some(book) = works.as_mut() {
            register_power_link_works(
                book,
                link_id,
                Vec2::new(seg.start.x, seg.start.z),
                Vec2::new(seg.end.x, seg.end.z),
                voltage,
                owner,
            );
        }
        added = added.saturating_add(1);
    }
    if added > 0 {
        rehydrate_power_graph(snap, graph);
    }
    added
}

/// Rebuild the live graph from the snapshot with keyed nodes placed at their map tiles.
pub fn rehydrate_power_graph(snap: &UtilityNetworkSnapshot, graph: &mut UtilityGraph) {
    *graph = hydrate_utility_graph_from_snapshot(snap);
    for node in &mut graph.nodes {
        if node_metres_from_key(&node.key).is_some() {
            node.position = node_position_from_key(&node.key);
        }
    }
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
        // Tool tiles (1.5, 1.5) → (5.5, 1.5) are keyed in metres; positions stay in tiles.
        assert!(snap.nodes.iter().any(|n| n == "pwr_24_24") && snap.nodes.iter().any(|n| n == "pwr_88_24"));
        let pole = graph.nodes.iter().find(|n| n.key == "pwr_88_24").unwrap();
        assert!((pole.position - Vec2::new(88.5, 24.5) / TILE_METRES_GAMEPLAY).length() < 1e-4);
        assert!(placement.control_points.is_empty());
    }

    #[test]
    fn a_span_already_strung_is_not_strung_again() {
        let seg = super::super::placement::PowerLineSegmentPreview {
            start: Vec3::new(1.5, 0.0, 1.5),
            end: Vec3::new(5.5, 0.0, 1.5),
            valid: true,
        };
        let mut snap = fixture_utility_network_snapshot();
        let mut graph = hydrate_utility_graph_from_snapshot(&snap);
        let mut works = PowerLineWorksBook::default();
        let first = commit_power_segments(&[seg.clone()], &mut snap, &mut graph, Some(&mut works), VoltageClass::Low, OwnerId(1));
        let edges = snap.edges.len();
        let again = commit_power_segments(&[seg], &mut snap, &mut graph, Some(&mut works), VoltageClass::Low, OwnerId(1));
        assert_eq!((first, again), (1, 0));
        assert_eq!(snap.edges.len(), edges, "no duplicate edge");
        assert_eq!(works.works.len(), 1, "one works bill");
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
        // Both ends in the same 1 m cell (tiles 0.20 / 0.24 → 3.2 m / 3.84 m).
        placement.control_points.push(Vec3::new(0.2, 0.0, 0.2));
        placement
            .generated_segments
            .push(super::super::placement::PowerLineSegmentPreview {
                start: Vec3::new(0.2, 0.0, 0.2),
                end: Vec3::new(0.24, 0.0, 0.2),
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

    /// Lines of different voltage cross without joining: an LV pole beside an HV span leaves it whole.
    #[test]
    fn tee_never_joins_a_different_voltage() {
        let mut snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec!["plant_0_0".into(), "pwr_160_0".into()],
            edges: vec![UtilityLink { id: 10, head: "plant_0_0".into(), tail: "pwr_160_0".into(), utility_type: "power".into() }],
            power_lines: vec![PowerLine { link_id: 10, voltage: VoltageClass::High, owner_slot: 1 }],
            water_pipes: vec![],
        };
        split_power_edge_at_tee(&mut snap, "pwr_80_0", VoltageClass::Low);
        assert!(snap.edges.iter().any(|e| e.id == 10), "HV span untouched by an LV pole");
        split_power_edge_at_tee(&mut snap, "pwr_80_0", VoltageClass::High);
        assert!(!snap.edges.iter().any(|e| e.id == 10), "same voltage tees");
        assert!(snap.power_lines.iter().all(|p| p.owner_slot == 1), "halves keep the owner: {:?}", snap.power_lines);
    }

    #[test]
    fn mid_span_tee_splits_existing_edge() {
        let mut snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            // Keys in metres: a 160 m (10 tile) HV span along z = 0.
            nodes: vec!["plant_0_0".into(), "pwr_160_0".into()],
            edges: vec![UtilityLink {
                id: 10,
                head: "plant_0_0".into(),
                tail: "pwr_160_0".into(),
                utility_type: "power".into(),
            }],
            power_lines: vec![PowerLine {
                link_id: 10,
                voltage: VoltageClass::High, owner_slot: 0 }],
            water_pipes: vec![],
        };
        let mut placement = ActivePowerLinePlacement::default();
        placement.generated_segments.push(
            super::super::placement::PowerLineSegmentPreview {
                // Tool frame (tiles): from mid-span (80 m) out to (80 m, 96 m).
                start: Vec3::new(5.0, 0.0, 0.03),
                end: Vec3::new(5.0, 0.0, 6.0),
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
            VoltageClass::High,
        );
        assert!(!works.works.is_empty(), "PG-2 works registered");
        assert!(works.works.values().any(|w| !w.supplied()));
        assert!(
            snap.nodes.iter().any(|n| n == "pwr_80_0"),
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
