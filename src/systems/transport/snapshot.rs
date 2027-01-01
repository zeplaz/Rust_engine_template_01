//! **R8** network snapshot DTO + deterministic hydrate into runtime resources (**W2**).
//! See `transport_code_implementation_plan_v1.md` waves **W1–W3**.

use super::types::{
    EdgeFieldState, NavExportEdge, TransportCostCache, TransportEdgeDirectory, TransportEdgeId,
    TransportEdgeMeta, TransportFieldStore, TransportNavExport, TransportTopology,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const TRANSPORT_NETWORK_SCHEMA_V1: u32 = 1;
pub const TRANSPORT_NETWORK_SCHEMA_V2: u32 = 2;

/// Optional **R8** construction slice (strategic corridor phases); empty ⇒ loaders only sync from topology.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TransportConstructionRecord {
    pub edge_id: u64,
    pub phase: String,
    #[serde(default = "default_construction_progress")]
    pub progress: f32,
}

fn default_construction_progress() -> f32 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TransportNetworkSnapshot {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub nodes: Vec<TransportNodeRecord>,
    #[serde(default)]
    pub edges: Vec<TransportEdgeRecord>,
    #[serde(default)]
    pub construction: Vec<TransportConstructionRecord>,
}

fn default_schema() -> u32 {
    TRANSPORT_NETWORK_SCHEMA_V1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TransportNodeRecord {
    pub key: String,
    pub position: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TransportEdgeRecord {
    pub id: u64,
    pub head: String,
    pub tail: String,
    #[serde(default)]
    pub successors: Vec<u64>,
    #[serde(default)]
    pub control_points: Vec<[f32; 3]>,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub allowed_agents: Vec<String>,
    /// **INFRA-E3-001** v2 fields (optional on v1 snapshots).
    #[serde(default)]
    pub corridor_type: String,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub subdivision_policy: String,
    #[serde(default)]
    pub owner_id: String,
}

impl TransportEdgeRecord {
    #[must_use]
    pub fn effective_profile_id(&self) -> &str {
        if self.profile_id.is_empty() {
            self.profile.as_str()
        } else {
            self.profile_id.as_str()
        }
    }
}

impl Default for TransportEdgeRecord {
    fn default() -> Self {
        Self {
            id: 0,
            head: String::new(),
            tail: String::new(),
            successors: Vec::new(),
            control_points: Vec::new(),
            profile: String::new(),
            allowed_agents: Vec::new(),
            corridor_type: String::new(),
            profile_id: String::new(),
            subdivision_policy: String::new(),
            owner_id: String::new(),
        }
    }
}

/// Node positions/keys derived from edge control points (IO-08); safe to omit on wire.
pub fn rebuild_transport_snapshot_nodes_from_edges(snapshot: &mut TransportNetworkSnapshot) {
    let mut node_pos: std::collections::HashMap<String, [f32; 3]> = std::collections::HashMap::new();
    for e in &snapshot.edges {
        if !e.head.is_empty() {
            if let Some(p) = e.control_points.first() {
                node_pos.entry(e.head.clone()).or_insert(*p);
            }
        }
        if !e.tail.is_empty() {
            if let Some(p) = e.control_points.last() {
                node_pos.entry(e.tail.clone()).or_insert(*p);
            }
        }
    }
    let mut nodes: Vec<TransportNodeRecord> = node_pos
        .into_iter()
        .map(|(key, position)| TransportNodeRecord { key, position })
        .collect();
    nodes.sort_by(|a, b| a.key.cmp(&b.key));
    snapshot.nodes = nodes;
}

/// Promote v1 snapshot bodies to v2 in place.
pub fn migrate_transport_snapshot_to_v2(snapshot: &mut TransportNetworkSnapshot) {
    if snapshot.schema_version >= TRANSPORT_NETWORK_SCHEMA_V2 {
        return;
    }
    for edge in &mut snapshot.edges {
        if edge.profile_id.is_empty() {
            edge.profile_id = edge.profile.clone();
        }
        if edge.corridor_type.is_empty() {
            edge.corridor_type = if edge.profile.to_ascii_lowercase().contains("rail") {
                "rail".into()
            } else {
                "road".into()
            };
        }
    }
    snapshot.schema_version = TRANSPORT_NETWORK_SCHEMA_V2;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HydrateError {
    WrongSchema(u32),
    UnknownNode(String),
    UnknownSuccessor { from: u64, to: u64 },
    DuplicateEdgeId(u64),
}

/// Speed (m/s) at which a road edge's travel cost equals its length (50 km/h).
pub const ROAD_REFERENCE_SPEED_MPS: f32 = 50.0 / 3.6;

/// Clears and repopulates topology, field store, and edge directory from `snapshot`. A refused snapshot leaves all three as they were. Does **not** touch cost cache or nav export (those refresh on the next transport tick).
pub fn hydrate_transport_from_snapshot(
    topology: &mut TransportTopology,
    field_store: &mut TransportFieldStore,
    edge_directory: &mut TransportEdgeDirectory,
    snapshot: &TransportNetworkSnapshot,
) -> Result<(), HydrateError> {
    if snapshot.schema_version != TRANSPORT_NETWORK_SCHEMA_V1
        && snapshot.schema_version != TRANSPORT_NETWORK_SCHEMA_V2
    {
        return Err(HydrateError::WrongSchema(snapshot.schema_version));
    }

    let mut snap = snapshot.clone();
    rebuild_transport_snapshot_nodes_from_edges(&mut snap);

    let node_keys: HashSet<&str> = snap.nodes.iter().map(|n| n.key.as_str()).collect();
    let mut edge_ids: HashSet<u64> = HashSet::new();

    for e in &snap.edges {
        if !edge_ids.insert(e.id) {
            return Err(HydrateError::DuplicateEdgeId(e.id));
        }
        if !node_keys.contains(e.head.as_str()) {
            return Err(HydrateError::UnknownNode(e.head.clone()));
        }
        if !node_keys.contains(e.tail.as_str()) {
            return Err(HydrateError::UnknownNode(e.tail.clone()));
        }
    }

    for e in &snap.edges {
        for &suc in &e.successors {
            if !edge_ids.contains(&suc) {
                return Err(HydrateError::UnknownSuccessor { from: e.id, to: suc });
            }
        }
    }

    // Nothing below can fail, so the live graph is only dropped for one that replaces it.
    topology.neighbors.clear();
    field_store.by_edge.clear();
    edge_directory.by_edge.clear();

    for e in &snap.edges {
        let tid = TransportEdgeId(e.id);
        let succ: Vec<TransportEdgeId> = e.successors.iter().copied().map(TransportEdgeId).collect();
        topology.neighbors.insert(tid, succ);

        // Road tiers price an edge by time: length scaled by reference speed / tier speed, so a
        // gravel tile costs more than a paved one (PLAN-ROADS-v1 RD-1). Other profiles: length.
        let len = polyline_length(&e.control_points).max(0.1);
        let base = crate::infrastructure::road_profile_speed_mps(e.effective_profile_id())
            .map_or(len, |v| len * ROAD_REFERENCE_SPEED_MPS / v.max(0.1));
        field_store.by_edge.insert(tid, EdgeFieldState {
            travel_time_base: base,
            ..Default::default()
        });

        edge_directory.by_edge.insert(
            tid,
            TransportEdgeMeta {
                profile: e.effective_profile_id().into(),
                corridor_class: super::types::corridor_class_from_profile(e.effective_profile_id()),
                allowed_agents: e.allowed_agents.clone(),
                head_key: e.head.clone(),
                tail_key: e.tail.clone(),
                control_points: e.control_points.clone(),
            },
        );
    }

    Ok(())
}

/// Build an **R8** DTO from runtime resources (G4 save path). Returns `None` if the graph is empty.
/// An edge without directory metadata has no shape to save: it is left out and named in the log, and the rest stays.
pub fn transport_network_snapshot_from_world(
    topology: &TransportTopology,
    edge_directory: &TransportEdgeDirectory,
) -> Option<TransportNetworkSnapshot> {
    if topology.neighbors.is_empty() {
        return None;
    }

    let mut ids: Vec<TransportEdgeId> = topology.neighbors.keys().copied().collect();
    ids.sort_by_key(|k| k.0);

    let mut edges: Vec<TransportEdgeRecord> = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(meta) = edge_directory.by_edge.get(&id) else {
            bevy::log::error!("edge {} has no directory row and is left out of the saved network", id.0);
            continue;
        };
        let succ: Vec<u64> = topology
            .neighbors
            .get(&id)
            .map(|s| s.iter().filter(|x| edge_directory.by_edge.contains_key(x)).map(|x| x.0).collect())
            .unwrap_or_default();
        edges.push(TransportEdgeRecord {
            id: id.0,
            head: meta.head_key.clone(),
            tail: meta.tail_key.clone(),
            successors: succ,
            control_points: meta.control_points.clone(),
            profile: meta.profile.clone(),
            profile_id: meta.profile.clone(),
            corridor_type: if meta.corridor_class == super::types::CorridorClass::Rail {
                "rail".into()
            } else {
                "road".into()
            },
            allowed_agents: meta.allowed_agents.clone(),
            subdivision_policy: String::new(),
            owner_id: String::new(),
        });
    }

    Some(TransportNetworkSnapshot {
        schema_version: TRANSPORT_NETWORK_SCHEMA_V2,
        nodes: Vec::new(),
        edges,
        construction: Vec::new(),
    })
}

/// Like [`transport_network_snapshot_from_world`], but attaches optional **construction** rows for strategic book hydrate.
pub fn transport_network_snapshot_from_world_with_construction(
    topology: &TransportTopology,
    edge_directory: &TransportEdgeDirectory,
    construction: Vec<TransportConstructionRecord>,
) -> Option<TransportNetworkSnapshot> {
    let mut s = transport_network_snapshot_from_world(topology, edge_directory)?;
    s.construction = construction;
    Some(s)
}

fn polyline_length(points: &[[f32; 3]]) -> f32 {
    if points.len() < 2 {
        return 1.;
    }
    let mut sum = 0_f32;
    for w in points.windows(2) {
        let a = w[0];
        let b = w[1];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let dz = b[2] - a[2];
        sum += (dx * dx + dy * dy + dz * dz).sqrt();
    }
    sum.max(0.01)
}

/// Refresh **R7** export after [`TransportCostCache`] is current.
pub fn refresh_transport_nav_export(
    topology: &TransportTopology,
    cache: &TransportCostCache,
    edge_directory: &TransportEdgeDirectory,
    export: &mut TransportNavExport,
) {
    export.edges.clear();
    let mut ids: Vec<TransportEdgeId> = topology.neighbors.keys().copied().collect();
    ids.sort_by_key(|k| k.0);

    for id in ids {
        let cost = cache.by_edge.get(&id).copied().unwrap_or(10_000.0);
        let succ = topology.neighbors.get(&id).cloned().unwrap_or_default();
        let (profile, allowed_agents) = edge_directory
            .by_edge
            .get(&id)
            .map(|m| (m.profile.clone(), m.allowed_agents.clone()))
            .unwrap_or_else(|| (String::new(), Vec::new()));
        export.edges.push(NavExportEdge {
            id,
            cost,
            successors: succ,
            allowed_agents,
            profile,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> TransportNetworkSnapshot {
        TransportNetworkSnapshot {
            schema_version: TRANSPORT_NETWORK_SCHEMA_V1,
            nodes: vec![
                TransportNodeRecord {
                    key: "a".into(),
                    position: [0., 0., 0.],
                },
                TransportNodeRecord {
                    key: "b".into(),
                    position: [1., 0., 0.],
                },
                TransportNodeRecord {
                    key: "c".into(),
                    position: [2., 0., 0.],
                },
            ],
            edges: vec![
                TransportEdgeRecord {
                    id: 0,
                    head: "a".into(),
                    tail: "b".into(),
                    successors: vec![1],
                    control_points: vec![[0., 0., 0.], [1., 0., 0.]],
                    profile: "default_road".into(),
                    allowed_agents: vec!["road_vehicle".into()],
                    ..Default::default()
                },
                TransportEdgeRecord {
                    id: 1,
                    head: "b".into(),
                    tail: "c".into(),
                    successors: vec![],
                    control_points: vec![[1., 0., 0.], [2., 0., 0.]],
                    profile: "default_road".into(),
                    allowed_agents: vec!["road_vehicle".into()],
                    ..Default::default()
                },
            ],
            construction: vec![],
        }
    }

    #[test]
    fn hydrate_rebuilds_nodes_when_omitted_on_wire() {
        let mut snap = sample_snapshot();
        snap.nodes.clear();
        migrate_transport_snapshot_to_v2(&mut snap);
        let mut rebuilt = snap.clone();
        rebuild_transport_snapshot_nodes_from_edges(&mut rebuilt);
        assert_eq!(rebuilt.nodes.len(), 3);
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        // Hydrate clones + rebuilds internally; empty on-wire nodes must still load.
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &snap).unwrap();
        assert!(top.neighbors.contains_key(&TransportEdgeId(0)));
        assert_eq!(top.neighbors.len(), 2);
    }

    #[test]
    fn a_refused_snapshot_leaves_the_live_graph() {
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &sample_snapshot()).unwrap();
        let mut bad = sample_snapshot();
        bad.edges[1].successors = vec![9];
        assert_eq!(
            hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &bad),
            Err(HydrateError::UnknownSuccessor { from: 1, to: 9 })
        );
        assert_eq!((top.neighbors.len(), field.by_edge.len(), dir.by_edge.len()), (2, 2, 2));
    }

    #[test]
    fn hydrate_then_snapshot_from_world_round_trip() {
        let mut s0 = sample_snapshot();
        migrate_transport_snapshot_to_v2(&mut s0);
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &s0).unwrap();
        let s1 = transport_network_snapshot_from_world(&top, &dir).expect("snapshot_from_world");
        assert_eq!(s1.schema_version, TRANSPORT_NETWORK_SCHEMA_V2);
        assert_eq!(s1.edges.len(), s0.edges.len());
    }

    /// Loads the sample with one thing wrong in it.
    fn refusal(spoil: impl FnOnce(&mut TransportNetworkSnapshot)) -> HydrateError {
        let mut bad = sample_snapshot();
        spoil(&mut bad);
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &bad).expect_err("refused")
    }

    /// T1.
    #[test]
    fn two_edges_with_one_id_are_refused() {
        assert_eq!(refusal(|s| s.edges[1].id = 0), HydrateError::DuplicateEdgeId(0));
    }

    /// T2.
    #[test]
    fn an_edge_end_that_names_no_node_is_refused() {
        // Nodes come from the edges' own points: an end without a name or a point has none.
        assert_eq!(refusal(|s| s.edges[0].head.clear()), HydrateError::UnknownNode(String::new()));
        assert_eq!(refusal(|s| s.edges[1].control_points.clear()), HydrateError::UnknownNode("c".into()));
    }

    /// T3.
    #[test]
    fn a_successor_that_is_no_edge_is_refused() {
        assert_eq!(refusal(|s| s.edges[0].successors.push(7)), HydrateError::UnknownSuccessor { from: 0, to: 7 });
    }

    /// T4.
    #[test]
    fn every_kind_of_refusal_leaves_the_old_graph_and_its_wear() {
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &sample_snapshot()).unwrap();
        field.by_edge.get_mut(&TransportEdgeId(1)).unwrap().damage = 0.4;
        let old = transport_network_snapshot_from_world(&top, &dir);
        let spoils: [fn(&mut TransportNetworkSnapshot); 4] = [
            |s| s.schema_version = 99,
            |s| s.edges[1].id = 0,
            |s| s.edges[1].tail.clear(),
            |s| s.edges[1].successors.push(7),
        ];
        for spoil in spoils {
            let mut bad = sample_snapshot();
            bad.edges[0].profile = "other_road".into();
            spoil(&mut bad);
            let why = hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &bad).expect_err("refused");
            assert_eq!(transport_network_snapshot_from_world(&top, &dir), old, "{why:?}");
            assert_eq!(field.by_edge.len(), 2, "{why:?}");
            assert_eq!(field.by_edge[&TransportEdgeId(1)].damage, 0.4, "{why:?}");
        }
    }

    /// T12.
    #[test]
    fn every_edge_has_its_directory_and_field_row() {
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        let mut smaller = sample_snapshot();
        smaller.edges.remove(0);
        // The second load has one edge less: no row of the first may stay behind.
        for snap in [sample_snapshot(), smaller] {
            hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &snap).unwrap();
            let edges: HashSet<TransportEdgeId> = snap.edges.iter().map(|e| TransportEdgeId(e.id)).collect();
            assert_eq!(top.neighbors.keys().copied().collect::<HashSet<_>>(), edges);
            assert_eq!(dir.by_edge.keys().copied().collect::<HashSet<_>>(), edges);
            assert_eq!(field.by_edge.keys().copied().collect::<HashSet<_>>(), edges);
        }
    }

    /// T12. One bad edge must not cost the player every other road.
    #[test]
    fn an_edge_without_a_directory_row_is_left_out_and_the_rest_is_saved() {
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &sample_snapshot()).unwrap();
        dir.by_edge.remove(&TransportEdgeId(1));
        let saved = transport_network_snapshot_from_world(&top, &dir).expect("a saved network");
        assert_eq!(saved.edges.iter().map(|e| e.id).collect::<Vec<_>>(), [0]);
        // What is left loads again: nothing in it names the lost edge.
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &saved).expect("loads");
    }

    #[test]
    fn migrate_v1_snapshot_to_v2() {
        let mut snap = sample_snapshot();
        assert_eq!(snap.schema_version, TRANSPORT_NETWORK_SCHEMA_V1);
        migrate_transport_snapshot_to_v2(&mut snap);
        assert_eq!(snap.schema_version, TRANSPORT_NETWORK_SCHEMA_V2);
        assert_eq!(snap.edges[0].profile_id, "default_road");
        assert_eq!(snap.edges[0].corridor_type, "road");
    }

    #[test]
    fn hydrate_round_trip_json() {
        let s0 = sample_snapshot();
        let json = serde_json::to_string(&s0).unwrap();
        let s1: TransportNetworkSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(s0, s1);

        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &s1).unwrap();

        assert_eq!(
            top.neighbors.get(&TransportEdgeId(0)).cloned().unwrap(),
            vec![TransportEdgeId(1)]
        );
        assert!(top.neighbors.get(&TransportEdgeId(1)).unwrap().is_empty());
        assert!(field.by_edge.contains_key(&TransportEdgeId(0)));
        let w = field.by_edge[&TransportEdgeId(0)].travel_time_base;
        assert!((w - 1.0).abs() < 0.01);
    }

    #[test]
    fn nav_export_follows_cache() {
        let s = sample_snapshot();
        let mut top = TransportTopology::default();
        let mut field = TransportFieldStore::default();
        let mut dir = TransportEdgeDirectory::default();
        hydrate_transport_from_snapshot(&mut top, &mut field, &mut dir, &s).unwrap();

        let weights = crate::systems::transport::TransportCostWeights::default();
        let mut cache = TransportCostCache::default();
        for (id, state) in field.by_edge.iter() {
            cache.by_edge.insert(
                *id,
                crate::systems::transport::edge_traversal_cost(state, &weights, state.travel_time_base),
            );
        }
        let mut exp = TransportNavExport::default();
        refresh_transport_nav_export(&top, &cache, &dir, &mut exp);
        assert_eq!(exp.edges.len(), 2);
        assert_eq!(exp.edges[0].successors, vec![TransportEdgeId(1)]);
        assert!(!exp.edges[0].allowed_agents.is_empty());
    }
}
