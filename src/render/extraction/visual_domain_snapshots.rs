//! Committed domain snapshots for logistics + ecology (Stage 5 spine).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::economy::logistics::ThroughputSolverState;
use crate::render::FireSimulationSnapshot;
use crate::render::{ClimateVisualAggregate, EcologyVisualSnapshot, LogisticsVisualSnapshot};
use crate::strategic::{
    edge_flow_for_overlay, CorridorConstructionBook, LogisticsGraph, LogisticsNodeId, PlannedSite,
};
use crate::strategic::StrategicRasterConfig;
use crate::systems::ecology::{ChunkEcology, LandscapeProgramOnChunk};
use crate::systems::transport::TransportEdgeDirectory;
use crate::systems::TransportEdgeId;

/// Snapshot cap (compositor paints at [`crate::render::minimap_compositor::composite::M3_UNIT_MARKER_CAP`]).
pub const MINIMAP_UNIT_MARKER_SNAPSHOT_CAP: usize = 32;

pub fn fill_logistics_snapshot(
    fire: &FireSimulationSnapshot,
    graph: Option<&LogisticsGraph>,
    solver: Option<&ThroughputSolverState>,
    book: Option<&CorridorConstructionBook>,
    snapshot: &mut LogisticsVisualSnapshot,
) {
    snapshot.stamp = fire.stamp;
    snapshot.edge_rows.clear();

    if let Some(graph) = graph {
        let mut edges: Vec<_> = graph.edges.iter().collect();
        edges.sort_by_key(|e| {
            e.transport_edge
                .map(|t| t.0)
                .unwrap_or(u64::MAX)
        });
        for edge in edges {
            let flow = edge_flow_for_overlay(edge, solver);
            if flow <= 0.0 {
                continue;
            }
            let edge_id = edge
                .transport_edge
                .map(|t| t.0 as u32)
                .unwrap_or_else(|| edge.from.0 ^ edge.to.0);
            let cap = edge.capacity.max(1e-6);
            snapshot
                .edge_rows
                .push((edge_id, (flow / cap).clamp(0.0, 1.5)));
        }
    }

    if snapshot.edge_rows.is_empty() {
        if let Some(book) = book {
            let mut edges: Vec<_> = book.rows.iter().collect();
            edges.sort_by_key(|(id, _)| id.0);
            for (eid, row) in edges {
                snapshot
                    .edge_rows
                    .push((eid.0 as u32, row.traffic_factor()));
            }
        }
    }

    snapshot.corridor_revision = graph.map(|g| g.revision).unwrap_or(0);
    snapshot.active_overlay_rows = snapshot.edge_rows.len() as u32;
    let tick = fire.stamp.tick;
    snapshot.haul_marker_t = snapshot
        .edge_rows
        .iter()
        .map(|(_, flow)| crate::strategic::haul_marker_t(*flow, tick))
        .collect();
}

/// Fill ecology snapshot from explicit means (W7: climate no longer owns the ecology scan).
fn fill_ecology_snapshot_means(
    fire: &FireSimulationSnapshot,
    ecology_chunk_count: u32,
    mean_biomass: f32,
    mean_fire_risk: f32,
    snapshot: &mut EcologyVisualSnapshot,
) {
    snapshot.stamp = fire.stamp;
    snapshot.ecology_chunk_count = ecology_chunk_count;
    snapshot.mean_biomass = mean_biomass;
    snapshot.mean_fire_risk = mean_fire_risk;
    snapshot.chunk_rows.clear();
    let rows = ecology_chunk_count.max(1) as usize;
    snapshot.chunk_rows.reserve(rows);
    for i in 0..rows {
        snapshot.chunk_rows.push(Vec4::new(
            i as f32,
            mean_biomass,
            mean_fire_risk,
            fire.stamp.tick as f32,
        ));
    }
}

pub fn publish_logistics_visual_snapshot(
    fire: Res<FireSimulationSnapshot>,
    graph: Option<Res<LogisticsGraph>>,
    solver: Option<Res<ThroughputSolverState>>,
    book: Option<Res<CorridorConstructionBook>>,
    registry: Option<Res<crate::substrate::WorldSubstrateRegistry>>,
    mut snapshot: ResMut<LogisticsVisualSnapshot>,
) {
    fill_logistics_snapshot(
        &fire,
        graph.as_deref(),
        solver.as_deref(),
        book.as_deref(),
        &mut snapshot,
    );
    crate::substrate::apply_slab_traction_to_logistics_snapshot(registry, snapshot);
}

/// Sole ecology means writer (W7): scans [`ChunkEcology`] — not ClimateVisualAggregate.
pub fn publish_ecology_visual_snapshot(
    fire: Res<FireSimulationSnapshot>,
    eco: Query<&ChunkEcology>,
    programs: Query<&LandscapeProgramOnChunk>,
    mut snapshot: ResMut<EcologyVisualSnapshot>,
) {
    let mut ne = 0u32;
    let mut bio = 0f32;
    let mut frisk = 0f32;
    for e in &eco {
        ne += 1;
        bio += e.biomass;
        frisk += e.fire_risk;
    }
    let nf = ne.max(1) as f32;
    let np = programs.iter().count() as u32;
    fill_ecology_snapshot_means(
        &fire,
        if np > 0 { np } else { ne },
        bio / nf,
        frisk / nf,
        &mut snapshot,
    );
}

/// Chunk samples for minimap **design M3** fog-of-war + EW (`UI-P3-M4-001` — not `UI-P3-M3-001`).
#[derive(Resource, Clone, Debug, Default)]
pub struct MinimapOperationalSnapshot {
    /// `(chunk_x, chunk_y, fow_veil 0..1, ew_denial 0..1)` — veil = unexplored strength.
    pub chunk_samples: Vec<(i32, i32, f32, f32)>,
    /// Chunk coords for unit aggregation markers (**UI-P3-M3-UNITS-001**, cap 8 in compositor).
    pub unit_markers: Vec<(u32, u32)>,
}

fn parse_transport_tile_key(key: &str) -> Option<(u32, u32)> {
    let rest = key.strip_prefix('t')?;
    let (xs, zs) = rest.split_once('_')?;
    Some((xs.parse().ok()?, zs.parse().ok()?))
}

fn tile_to_chunk(tx: u32, tz: u32, cells: UVec2) -> IVec2 {
    let sx = cells.x.max(1);
    let sy = cells.y.max(1);
    IVec2::new((tx / sx) as i32, (tz / sy) as i32)
}

fn chunk_to_marker(chunk: IVec2) -> Option<(u32, u32)> {
    if chunk.x < 0 || chunk.y < 0 {
        return None;
    }
    Some((chunk.x as u32, chunk.y as u32))
}

/// Aggregate strategic/logistics pressure into minimap unit marker chunk coords (not seed lattice).
pub fn fill_minimap_unit_markers_from_logistics<'a>(
    graph: Option<&LogisticsGraph>,
    solver: Option<&ThroughputSolverState>,
    directory: Option<&TransportEdgeDirectory>,
    raster: Option<&StrategicRasterConfig>,
    sites: impl Iterator<Item = &'a PlannedSite>,
    out: &mut Vec<(u32, u32)>,
) -> &'static str {
    out.clear();
    let cells = raster.map(|c| c.cells_per_chunk).unwrap_or(UVec2::ONE);
    let mut mass_by_chunk: HashMap<IVec2, f32> = HashMap::new();

    if let Some(graph) = graph.filter(|g| !g.edges.is_empty()) {
        let id_to_node: HashMap<LogisticsNodeId, _> =
            graph.nodes.iter().map(|n| (n.id, n)).collect();
        for edge in &graph.edges {
            let eff = edge_flow_for_overlay(edge, solver);
            if eff <= 0.0 {
                continue;
            }
            let Some(from_n) = id_to_node.get(&edge.from).copied() else {
                continue;
            };
            let Some(to_n) = id_to_node.get(&edge.to).copied() else {
                continue;
            };
            let Some(ka) = from_n.anchor else {
                continue;
            };
            let Some(kb) = to_n.anchor else {
                continue;
            };
            let half = eff * 0.5;
            *mass_by_chunk.entry(ka.chunk).or_insert(0.0) += half;
            *mass_by_chunk.entry(kb.chunk).or_insert(0.0) += half;
        }
    }

    for site in sites {
        let chunk = tile_to_chunk(site.origin.x, site.origin.z, cells);
        *mass_by_chunk.entry(chunk).or_insert(0.0) += 1.0;
    }

    let source = if !mass_by_chunk.is_empty() {
        if graph.is_some_and(|g| !g.edges.is_empty()) {
            "logistics_graph"
        } else {
            "planned_sites"
        }
    } else if let Some(dir) = directory.filter(|d| !d.by_edge.is_empty()) {
        for meta in dir.by_edge.values() {
            for key in [&meta.head_key, &meta.tail_key] {
                if let Some((tx, tz)) = parse_transport_tile_key(key) {
                    let chunk = tile_to_chunk(tx, tz, cells);
                    *mass_by_chunk.entry(chunk).or_insert(0.0) += 0.5;
                }
            }
        }
        if mass_by_chunk.is_empty() {
            "none"
        } else {
            "transport_directory"
        }
    } else {
        "none"
    };

    let mut ranked: Vec<(IVec2, f32)> = mass_by_chunk.into_iter().collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (chunk, _) in ranked.into_iter().take(MINIMAP_UNIT_MARKER_SNAPSHOT_CAP) {
        if let Some(marker) = chunk_to_marker(chunk) {
            out.push(marker);
        }
    }
    source
}

/// Aggregate formation tiles into minimap unit markers (MP-7). Returns true when any marker written.
pub fn fill_minimap_unit_markers_from_formations<'a>(
    formations: impl Iterator<Item = &'a crate::combat::Formation>,
    raster: Option<&StrategicRasterConfig>,
    out: &mut Vec<(u32, u32)>,
) -> bool {
    out.clear();
    let cells = raster.map(|c| c.cells_per_chunk).unwrap_or(UVec2::ONE);
    let sx = cells.x.max(1) as i32;
    let sy = cells.y.max(1) as i32;
    let mut mass_by_chunk: HashMap<IVec2, f32> = HashMap::new();
    for f in formations {
        let chunk = IVec2::new(f.tile.x.div_euclid(sx), f.tile.y.div_euclid(sy));
        // Cluster weight: stronger formations read louder on the minimap.
        *mass_by_chunk.entry(chunk).or_insert(0.0) += 0.5 + f.strength;
    }
    if mass_by_chunk.is_empty() {
        return false;
    }
    let mut ranked: Vec<(IVec2, f32)> = mass_by_chunk.into_iter().collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    for (chunk, _) in ranked.into_iter().take(MINIMAP_UNIT_MARKER_SNAPSHOT_CAP) {
        if let Some(marker) = chunk_to_marker(chunk) {
            out.push(marker);
        }
    }
    !out.is_empty()
}

/// Single writer for [`MinimapOperationalSnapshot::unit_markers`] during Simulation.
/// Prefers combat formations (MP-7); falls back to logistics freight markers.
pub fn publish_minimap_operational_unit_markers_system(
    graph: Option<Res<LogisticsGraph>>,
    solver: Option<Res<ThroughputSolverState>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    raster: Option<Res<StrategicRasterConfig>>,
    sites: Query<&PlannedSite>,
    formations: Query<&crate::combat::Formation>,
    mut operational: ResMut<MinimapOperationalSnapshot>,
) {
    if fill_minimap_unit_markers_from_formations(
        formations.iter(),
        raster.as_deref(),
        &mut operational.unit_markers,
    ) {
        return;
    }
    fill_minimap_unit_markers_from_logistics(
        graph.as_deref(),
        solver.as_deref(),
        directory.as_deref(),
        raster.as_deref(),
        sites.iter(),
        &mut operational.unit_markers,
    );
}

/// **UI-W3-M2-001** / **UI-P3-M2-001** — logistics overlay rows + construction book for minimap M2 channels.
pub fn seed_minimap_m2_logistics_construction_witness(
    fire: &FireSimulationSnapshot,
    book: &mut CorridorConstructionBook,
    logistics: &mut LogisticsVisualSnapshot,
) {
    use crate::strategic::ConstructionPhase;

    for i in 1..=18u64 {
        let edge_id = TransportEdgeId(i);
        book.rows.insert(
            edge_id,
            crate::strategic::CorridorConstructionRow {
                edge_id,
                phase: if i % 3 == 0 {
                    ConstructionPhase::Planned
                } else {
                    ConstructionPhase::InProgress
                },
                progress: (0.2 + (i as f32 * 0.04)).clamp(0.1, 0.95),
            },
        );
    }
    fill_logistics_snapshot(fire, None, None, Some(book), logistics);
}

/// **UI-P3-M2-CODER-A** — construction + ecology channels for GPU minimap M2 witness (`D-MINIMAP-M2`).
///
/// Idempotent per session: safe to call from `--test visual` startup and first sim ticks before chunk ecology scan.
pub fn seed_minimap_m2_overlay_witness(
    fire: &FireSimulationSnapshot,
    book: &mut CorridorConstructionBook,
    climate: &mut ClimateVisualAggregate,
    ecology: &mut EcologyVisualSnapshot,
) {
    let mut logistics = LogisticsVisualSnapshot::default();
    seed_minimap_m2_logistics_construction_witness(fire, book, &mut logistics);

    if climate.ecology_chunk_count == 0 {
        climate.ecology_chunk_count = 100;
        climate.mean_biomass = 0.42;
        climate.mean_fire_risk = 0.11;
    }

    fill_ecology_snapshot_means(
        fire,
        climate.ecology_chunk_count,
        climate.mean_biomass,
        climate.mean_fire_risk,
        ecology,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::sim_control::SimStepStamp;
    use crate::systems::transport::TransportEdgeId;

    #[test]
    fn logistics_snapshot_prefers_graph_solver_load() {
        use crate::economy::logistics::ThroughputSolverState;
        use crate::strategic::{LogisticsEdge, LogisticsGraph, LogisticsNodeId};
        use crate::systems::transport::TransportEdgeId;

        let fire = FireSimulationSnapshot {
            stamp: SimStepStamp::new(5, 0),
            ..Default::default()
        };
        let mut graph = LogisticsGraph::default();
        graph.revision = 1;
        graph.edges.push(LogisticsEdge {
            from: LogisticsNodeId(0),
            to: LogisticsNodeId(1),
            capacity: 10.0,
            disruption: 0.0,
            traversal_cost: 1.0,
            transport_edge: Some(TransportEdgeId(2)),
        });
        let mut solver = ThroughputSolverState::default();
        solver.ensure_len(3);
        solver.load[2] = 4.0;
        solver.capacity[2] = 10.0;

        let mut snapshot = LogisticsVisualSnapshot::default();
        fill_logistics_snapshot(&fire, Some(&graph), Some(&solver), None, &mut snapshot);
        assert_eq!(snapshot.active_overlay_rows, 1);
        assert!((snapshot.edge_rows[0].1 - 0.4).abs() < 1e-4);
        let at_tick = snapshot.haul_marker_t[0];
        let fire_later = FireSimulationSnapshot {
            stamp: SimStepStamp::new(13, 0),
            ..Default::default()
        };
        fill_logistics_snapshot(&fire_later, Some(&graph), Some(&solver), None, &mut snapshot);
        assert!(
            (snapshot.haul_marker_t[0] - at_tick).abs() > 0.05,
            "tick 5 {at_tick} tick 13 {}",
            snapshot.haul_marker_t[0]
        );
    }

    #[test]
    fn logistics_snapshot_tracks_corridor_rows() {
        let fire = FireSimulationSnapshot {
            stamp: SimStepStamp::new(3, 0),
            ..Default::default()
        };
        let mut book = CorridorConstructionBook::default();
        book.rows.insert(
            TransportEdgeId(1),
            crate::strategic::CorridorConstructionRow::completed(TransportEdgeId(1)),
        );
        let mut snapshot = LogisticsVisualSnapshot::default();
        fill_logistics_snapshot(&fire, None, None, Some(&book), &mut snapshot);
        assert_eq!(snapshot.stamp.tick, 3);
        assert_eq!(snapshot.active_overlay_rows, 1);
        assert_eq!(snapshot.edge_rows.len(), 1);
        assert!((snapshot.edge_rows[0].1 - 1.0).abs() < 1e-5);
    }

    fn marker_refresh_app(snapshot: MinimapOperationalSnapshot) -> App {
        let mut app = App::new();
        app.insert_resource(snapshot);
        app.add_systems(Update, publish_minimap_operational_unit_markers_system);
        app
    }

    #[test]
    fn marker_refresh_with_no_sites_or_formations_keeps_samples_empty() {
        let mut app = marker_refresh_app(MinimapOperationalSnapshot::default());
        app.update();
        let snap = app.world().resource::<MinimapOperationalSnapshot>();
        assert!(snap.chunk_samples.is_empty());
        assert!(snap.unit_markers.is_empty());
    }

    #[test]
    fn marker_refresh_leaves_seeded_veil_and_ew_samples_unchanged() {
        let seeded = vec![(0, 0, 0.75, 0.0), (1, 2, 0.1, 0.6)];
        let mut app = marker_refresh_app(MinimapOperationalSnapshot {
            chunk_samples: seeded.clone(),
            unit_markers: vec![(9, 9)],
        });
        app.update();
        app.update();
        let snap = app.world().resource::<MinimapOperationalSnapshot>();
        assert_eq!(snap.chunk_samples, seeded);
        // No sites/formations: markers are cleared by refresh, samples untouched.
        assert!(snap.unit_markers.is_empty());
    }

    #[test]
    fn ecology_snapshot_fills_from_means() {
        let fire = FireSimulationSnapshot {
            stamp: SimStepStamp::new(4, 0),
            ..Default::default()
        };
        let mut snapshot = EcologyVisualSnapshot::default();
        fill_ecology_snapshot_means(&fire, 5, 0.42, 0.11, &mut snapshot);
        assert_eq!(snapshot.ecology_chunk_count, 5);
        assert!((snapshot.mean_biomass - 0.42).abs() < 1e-5);
        assert_eq!(snapshot.chunk_rows.len(), 5);
    }
}
