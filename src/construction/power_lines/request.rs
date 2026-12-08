//! Power-line build requests: how anything other than the player's line tool (AI factions,
//! scenario steps, the opt-in prebuilt-grid layer) lays a line. One owner drains them through
//! [`commit_power_segments`] — the same commit the line tool uses — so a requested line gets the
//! same keys, tees, works bill and conduction rules as a drawn one.

use bevy::prelude::*;

use crate::economy::logistics::orders::model::OwnerId;
use crate::infrastructure::utility::graph::{UtilityGraph, UtilityNetworkSnapshotResource};
use crate::infrastructure::VoltageClass;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::commit::commit_power_segments;
use super::routing::{route_power_xz, PowerLineBlockers};
use super::placement::PowerLineSegmentPreview;
use super::works::PowerLineWorksBook;

/// Who asked for a line (for the build log / dump).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerLineSource {
    /// An AI faction growing its grid (billed, built by its trucks).
    Ai,
    /// A scenario step (billed like the player's tool).
    Scenario,
    /// The prebuilt-grid layer: a map-start town's existing grid (stands built, no bill).
    Prebuilt,
    /// The player's own plant, wired by the same planner the AI uses (billed, built by its trucks).
    Player,
}

/// Lay one line along `points_m` (metres, world XZ).
#[derive(Message, Clone, Debug, PartialEq)]
pub struct PowerLineRequest {
    pub owner_slot: u8,
    pub points_m: Vec<Vec2>,
    pub voltage: VoltageClass,
    pub source: PowerLineSource,
}

/// Lines laid from requests. Sole writer: [`apply_power_line_requests_system`].
#[derive(Resource, Clone, Debug, Default)]
pub struct PowerGridBuildLog {
    pub requests: u32,
    pub links_added: u32,
    /// Links by source: (AI, scenario, prebuilt).
    pub links_ai: u32,
    pub links_scenario: u32,
    pub links_prebuilt: u32,
    pub links_player: u32,
    /// Metres of line laid, by voltage (LV, MV, HV).
    pub length_m: [f32; 3],
}

/// Segments in the line tool's frame (tiles) for a metre polyline.
#[must_use]
pub fn segments_for_points_m(points_m: &[Vec2]) -> Vec<PowerLineSegmentPreview> {
    let tile = |p: Vec2| Vec3::new(p.x / TILE_METRES_GAMEPLAY, 0.0, p.y / TILE_METRES_GAMEPLAY);
    points_m
        .windows(2)
        .map(|w| PowerLineSegmentPreview { start: tile(w[0]), end: tile(w[1]), valid: true })
        .collect()
}

/// Drains [`PowerLineRequest`]s into the power-line commit. Prebuilt lines stand built (no works
/// bill); every other source is billed to its owner and conducts once the works are supplied.
pub fn apply_power_line_requests_system(
    mut requests: MessageReader<PowerLineRequest>,
    snap: Option<ResMut<UtilityNetworkSnapshotResource>>,
    graph: Option<ResMut<UtilityGraph>>,
    blockers: Option<Res<PowerLineBlockers>>,
    mut works: Option<ResMut<PowerLineWorksBook>>,
    mut log: ResMut<PowerGridBuildLog>,
) {
    let (Some(mut snap), Some(mut graph)) = (snap, graph) else {
        requests.clear();
        return;
    };
    let empty = Vec::new();
    let blocked = blockers.as_ref().map(|b| b.metres.as_slice()).unwrap_or(&empty);
    for req in requests.read() {
        log.requests = log.requests.saturating_add(1);
        // Two-point requests (service drops, TieGrids) still bend around buildings; multi-point
        // polylines from the hookup planner are already routed.
        let points = if req.points_m.len() == 2 {
            // Same 1 m grain as hookup `routed_line` / utility node keys.
            route_power_xz(req.points_m[0], req.points_m[1], blocked, 1.0)
        } else {
            req.points_m.clone()
        };
        let segments = segments_for_points_m(&points);
        let book = match req.source {
            PowerLineSource::Prebuilt => None,
            _ => works.as_deref_mut(),
        };
        let added = commit_power_segments(&segments, &mut snap.0, &mut graph, book, req.voltage, OwnerId(req.owner_slot));
        if added == 0 {
            continue;
        }
        log.links_added = log.links_added.saturating_add(added);
        match req.source {
            PowerLineSource::Ai => log.links_ai = log.links_ai.saturating_add(added),
            PowerLineSource::Scenario => log.links_scenario = log.links_scenario.saturating_add(added),
            PowerLineSource::Prebuilt => log.links_prebuilt = log.links_prebuilt.saturating_add(added),
            PowerLineSource::Player => log.links_player = log.links_player.saturating_add(added),
        }
        let len: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        let i = match req.voltage {
            VoltageClass::Low => 0,
            VoltageClass::Medium => 1,
            VoltageClass::High => 2,
        };
        log.length_m[i] += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::UtilityNetworkSnapshot;

    fn app() -> App {
        let snap = UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes: vec![],
            edges: vec![],
            power_lines: vec![],
            water_pipes: vec![],
        };
        let mut app = App::new();
        app.add_message::<PowerLineRequest>()
            .insert_resource(hydrate_utility_graph_from_snapshot(&snap))
            .insert_resource(UtilityNetworkSnapshotResource(snap))
            .init_resource::<PowerLineWorksBook>()
            .init_resource::<PowerGridBuildLog>()
            .add_systems(Update, apply_power_line_requests_system);
        app
    }

    #[test]
    fn a_request_is_keyed_in_metres_and_billed_unless_prebuilt() {
        let mut app = app();
        app.world_mut().write_message(PowerLineRequest {
            owner_slot: 1,
            points_m: vec![Vec2::new(100.5, 200.5), Vec2::new(900.5, 200.5)],
            voltage: VoltageClass::High,
            source: PowerLineSource::Ai,
        });
        app.world_mut().write_message(PowerLineRequest {
            owner_slot: 0,
            points_m: vec![Vec2::new(100.5, 600.5), Vec2::new(400.5, 600.5)],
            voltage: VoltageClass::Low,
            source: PowerLineSource::Prebuilt,
        });
        app.update();
        let snap = &app.world().resource::<UtilityNetworkSnapshotResource>().0;
        for k in ["pwr_100_200", "pwr_900_200", "pwr_100_600", "pwr_400_600"] {
            assert!(snap.nodes.iter().any(|n| n == k), "{k} in {:?}", snap.nodes);
        }
        let works = app.world().resource::<PowerLineWorksBook>();
        assert_eq!(works.works.len(), 1, "only the AI line carries a bill");
        let w = works.works.values().next().unwrap();
        assert_eq!(w.owner, OwnerId(1));
        assert!((w.length_m - 800.0).abs() < 0.5, "bill length in metres: {}", w.length_m);
        let log = app.world().resource::<PowerGridBuildLog>();
        assert_eq!((log.links_ai, log.links_prebuilt), (1, 1));
        let graph = app.world().resource::<UtilityGraph>();
        let n = graph.nodes.iter().find(|n| n.key == "pwr_900_200").unwrap();
        assert!((n.position - Vec2::new(900.5, 200.5) / TILE_METRES_GAMEPLAY).length() < 1e-3, "positions in tiles");
    }
}
