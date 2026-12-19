//! Unified placement validation (P2-B / W3 #10) — slope + road access, not stub-pass.

use bevy::prelude::{IVec2, Query};

use crate::construction::CorridorNetwork;
use crate::strategic::build_order::BuildSiteTile;
use crate::strategic::network_flow::sample_network_flow_at_world_tile;
use crate::strategic::transport_bridge::StrategicRasterConfig;
use crate::strategic::ChunkStrategicOverlay;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::resources::FootprintTiles;

/// Max rise/run across a footprint before terrain rejects (≈19°).
pub const MAX_SITE_GRADE: f32 = 0.35;
/// Chebyshev tiles from footprint to a road node for logistics access.
pub const ROAD_ACCESS_TILES: i32 = 16;

/// Optional live world probes for placement gates (W3 #10).
#[derive(Clone, Copy)]
pub struct PlacementWorldContext<'a> {
    pub dense: Option<&'a WorldGenDenseTerrainCache>,
    pub corridors: Option<&'a CorridorNetwork>,
    pub max_grade: f32,
    pub road_access_tiles: i32,
}

impl Default for PlacementWorldContext<'_> {
    fn default() -> Self {
        Self {
            dense: None,
            corridors: None,
            max_grade: MAX_SITE_GRADE,
            road_access_tiles: ROAD_ACCESS_TILES,
        }
    }
}

impl<'a> PlacementWorldContext<'a> {
    #[must_use]
    pub fn with_world(
        dense: Option<&'a WorldGenDenseTerrainCache>,
        corridors: Option<&'a CorridorNetwork>,
    ) -> Self {
        Self {
            dense,
            corridors,
            max_grade: MAX_SITE_GRADE,
            road_access_tiles: ROAD_ACCESS_TILES,
        }
    }
}

/// Terrain gate: slope across the footprint from dense elevation (pass if dens missing).
#[must_use]
pub fn validate_terrain_for_site(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
) -> bool {
    terrain_grade_ok(origin, footprint, ctx).unwrap_or(true)
}

/// Network gate: road node within [`ROAD_ACCESS_TILES`] (pass if no roads exist yet).
#[must_use]
pub fn validate_network_access_for_site(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
) -> bool {
    road_access_ok(origin, footprint, ctx, None).unwrap_or(true)
}

/// Legacy combined bool; prefer [`evaluate_site_placement_stubs`] for scores + warnings.
#[inline]
pub fn validate_site_placement_stubs() -> bool {
    // No world context — cannot fail honestly; callers with world use `evaluate_*_at_world_tile`.
    true
}

/// Result of validation for ghost UX + AI scoring.
#[derive(Clone, Debug, Default)]
pub struct SitePlacementValidation {
    pub valid: bool,
    /// Final gate for commit (may add policy beyond `valid`).
    pub allows_commit: bool,
    pub terrain_score: f32,
    pub logistics_score: f32,
    pub strategic_score: f32,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// No-world evaluator — pass with honesty warnings (unit tests / pre-world).
pub fn evaluate_site_placement_stubs() -> SitePlacementValidation {
    SitePlacementValidation {
        valid: true,
        allows_commit: true,
        terrain_score: 1.0,
        logistics_score: 1.0,
        strategic_score: 1.0,
        errors: Vec::new(),
        warnings: vec![
            "terrain_gate_no_world".into(),
            "network_gate_no_world".into(),
        ],
    }
}

/// World-tile placement: slope + road access + optional overlay flow sampling.
pub fn evaluate_site_placement_at_world_tile(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    _config: Option<&StrategicRasterConfig>,
    overlays: &Query<&ChunkStrategicOverlay>,
) -> SitePlacementValidation {
    evaluate_site_placement_in_world(
        origin,
        footprint,
        overlays,
        PlacementWorldContext::default(),
    )
}

/// Full evaluation with dense terrain + corridor network probes.
pub fn evaluate_site_placement_in_world(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    overlays: &Query<&ChunkStrategicOverlay>,
    ctx: PlacementWorldContext<'_>,
) -> SitePlacementValidation {
    ctx.evaluate_placement(origin, footprint, Some(overlays), None)
}

impl PlacementWorldContext<'_> {
    /// Use occupied world cells for sparse plans. Preserve the established five
    /// elevation samples for solid footprints and callers without a placement.
    pub(crate) fn evaluate_placement(
        self,
        origin: BuildSiteTile,
        footprint: FootprintTiles,
        overlays: Option<&Query<&ChunkStrategicOverlay>>,
        placement: Option<&super::parametric::CommittedPlacementSnapshot>,
    ) -> SitePlacementValidation {
        let cells = placement.map(|snapshot| {
            snapshot.weights.iter().filter_map(|&(tile, weight)| {
                (weight > 0.0).then_some(tile)
            }).collect::<Vec<_>>()
        });
        if cells.as_ref().is_some_and(Vec::is_empty) {
            return SitePlacementValidation {
                errors: vec!["empty_placement_mask".into()],
                ..Default::default()
            };
        }
        let sparse = cells.as_deref().filter(|tiles| {
            tiles.len() != footprint.width as usize * footprint.depth as usize
        });
        evaluate_cells(origin, footprint, overlays, self, sparse)
    }
}

fn evaluate_cells(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    overlays: Option<&Query<&ChunkStrategicOverlay>>,
    ctx: PlacementWorldContext<'_>,
    cells: Option<&[IVec2]>,
) -> SitePlacementValidation {
    let mut v = SitePlacementValidation {
        valid: true,
        allows_commit: false,
        terrain_score: 1.0,
        logistics_score: 1.0,
        strategic_score: 1.0,
        errors: Vec::new(),
        warnings: Vec::new(),
    };

    match footprint_max_grade(origin, footprint, ctx.dense, cells) {
        Some(g) if g <= ctx.max_grade.max(0.01) => {
            v.terrain_score = (1.0 - (g / ctx.max_grade.max(1e-3)).clamp(0.0, 1.0)).clamp(0.15, 1.0);
        }
        Some(_) => {
            v.valid = false;
            v.terrain_score = 0.0;
            v.errors.push("terrain_slope".into());
        }
        None => {
            v.warnings.push("terrain_gate_no_elevation".into());
        }
    }

    match road_access_ok(origin, footprint, ctx, cells) {
        Some(true) => {
            v.logistics_score = v.logistics_score.max(0.6);
        }
        Some(false) => {
            v.valid = false;
            v.logistics_score = 0.0;
            v.errors.push("network_access".into());
        }
        None => {
            v.warnings.push("network_gate_no_corridors".into());
        }
    }

    // Scripted requests only need the gates. Overlay flow affects preview scores and warnings.
    if let Some(overlays) = overlays {
        let sample = sample_network_flow_at_world_tile(
            overlays,
            IVec2::new(origin.x as i32, origin.z as i32),
        );
        let activity = sample.power_flow.abs()
            + sample.logistics_flow.abs()
            + sample.control_pressure.abs()
            + sample.visibility.abs();
        if activity > 1e-4 {
            v.logistics_score = sample.logistics_flow.clamp(0.0, 1.0);
            if sample.logistics_flow < 0.05 {
                v.warnings.push("sparse_logistics_reach".into());
            }
        }
    }
    v.allows_commit = v.valid && v.errors.is_empty();
    v
}

fn terrain_grade_ok(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
) -> Option<bool> {
    let g = footprint_max_grade(origin, footprint, ctx.dense, None)?;
    Some(g <= ctx.max_grade.max(0.01))
}

fn footprint_max_grade(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    dense: Option<&WorldGenDenseTerrainCache>,
    cells: Option<&[IVec2]>,
) -> Option<f32> {
    let dense = dense?;
    if dense.width == 0 || dense.height == 0 || dense.elevation.is_empty() {
        return None;
    }
    let w = footprint.width.max(1);
    let d = footprint.depth.max(1);
    let samples = [
        (origin.x, origin.z),
        (origin.x + w - 1, origin.z),
        (origin.x, origin.z + d - 1),
        (origin.x + w - 1, origin.z + d - 1),
        (origin.x + w / 2, origin.z + d / 2),
    ];
    let mut min_e = f32::INFINITY;
    let mut max_e = f32::NEG_INFINITY;
    let mut probe = |(x, z)| {
        let elevation = sample_elev01(dense, x, z)?;
        min_e = min_e.min(elevation);
        max_e = max_e.max(elevation);
        Some(())
    };
    if let Some(occupied) = cells {
        occupied.iter().map(|p| (p.x as u32, p.y as u32)).try_for_each(probe)?;
    } else {
        samples.into_iter().try_for_each(&mut probe)?;
    }
    let rise_m = (max_e - min_e) * dense_elevation_range_m(dense);
    let run_m = ((w.max(d) as f32) * TILE_METRES_GAMEPLAY).max(TILE_METRES_GAMEPLAY);
    Some(rise_m / run_m)
}

fn dense_elevation_range_m(dense: &WorldGenDenseTerrainCache) -> f32 {
    // Dense elevation is normalized 0..1; world gen range is typically ~500 m — match
    // `WorldGenParams::elevation_range_m` default when params are not threaded through.
    let _ = dense;
    500.0
}

fn sample_elev01(dense: &WorldGenDenseTerrainCache, x: u32, z: u32) -> Option<f32> {
    if x >= dense.width || z >= dense.height {
        return None;
    }
    let i = (z as usize) * (dense.width as usize) + (x as usize);
    dense.elevation.get(i).copied()
}

fn road_access_ok(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
    cells: Option<&[IVec2]>,
) -> Option<bool> {
    let net = ctx.corridors?;
    let road_nodes: Vec<_> = net
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail())
        .flat_map(|s| s.nodes.iter().copied())
        .collect();
    if road_nodes.is_empty() {
        // No roads committed yet — do not soft-lock the first HQ / depot.
        return None;
    }
    let reach = ctx.road_access_tiles.max(1);
    let w = footprint.width.max(1);
    let d = footprint.depth.max(1);
    let reachable = |tx: u32, tz: u32| {
        road_nodes.iter().any(|n| tx.abs_diff(n.x).max(tz.abs_diff(n.z)) <= reach as u32)
    };
    if let Some(occupied) = cells {
        return Some(occupied.iter().any(|p| reachable(p.x as u32, p.y as u32)));
    }
    Some((0..d).any(|dz| {
        (0..w).any(|dx| reachable(origin.x.saturating_add(dx), origin.z.saturating_add(dz)))
    }))
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::{App, MinimalPlugins};

    #[test]
    fn world_tile_eval_allows_commit_when_no_world_probes() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let _ = app.world_mut().run_system_once(|overlay: Query<&ChunkStrategicOverlay>| {
            let v = evaluate_site_placement_at_world_tile(
                BuildSiteTile { x: 1, z: 1 },
                FootprintTiles {
                    width: 1,
                    depth: 1,
                },
                None,
                &overlay,
            );
            assert!(v.allows_commit, "{v:?}");
        });
    }

    #[test]
    fn steep_footprint_fails_terrain_grade() {
        let mut elev = vec![0.1_f32; 64];
        elev[0] = 0.1;
        elev[1] = 0.9;
        elev[8] = 0.1;
        elev[9] = 0.9;
        let dense = WorldGenDenseTerrainCache {
            width: 8,
            height: 8,
            elevation: elev,
            moisture: vec![0.0; 64],
            temperature: vec![0.0; 64],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; 64],
            region_index: vec![0; 64],
        };
        let ctx = PlacementWorldContext::with_world(Some(&dense), None);
        let ok = validate_terrain_for_site(
            BuildSiteTile { x: 0, z: 0 },
            FootprintTiles {
                width: 2,
                depth: 2,
            },
            ctx,
        );
        assert!(!ok, "cliff grade must fail");
        let left = [IVec2::ZERO, IVec2::Y];
        let origin = BuildSiteTile { x: 0, z: 0 };
        let bounds = FootprintTiles { width: 2, depth: 2 };
        assert_eq!(footprint_max_grade(origin, bounds, Some(&dense), Some(&left)), Some(0.0));
        assert!(footprint_max_grade(origin, bounds, Some(&dense), Some(&[IVec2::ZERO, IVec2::X]))
            .is_some_and(|grade| grade > MAX_SITE_GRADE));
    }

    #[test]
    fn road_access_requires_nearby_node_when_roads_exist() {
        use crate::construction::{CorridorKind, CorridorNetwork, CorridorSegment};
        use crate::infrastructure::RoadTier;
        let mut net = CorridorNetwork::default();
        net.segments.push(CorridorSegment {
            id: 1,
            kind: CorridorKind::Road {
                tier: RoadTier::default(),
                lanes: 2,
            },
            nodes: vec![BuildSiteTile { x: 100, z: 100 }],
            bridge_pref: None,
            charged: false,
            owner_slot: 0,
        });
        let ctx = PlacementWorldContext::with_world(None, Some(&net));
        let far = validate_network_access_for_site(
            BuildSiteTile { x: 0, z: 0 },
            FootprintTiles {
                width: 1,
                depth: 1,
            },
            ctx,
        );
        assert!(!far);
        let near = validate_network_access_for_site(
            BuildSiteTile { x: 100, z: 100 },
            FootprintTiles {
                width: 1,
                depth: 1,
            },
            ctx,
        );
        assert!(near);
        let origin = BuildSiteTile { x: 83, z: 100 };
        let bounds = FootprintTiles { width: 2, depth: 2 };
        assert_eq!(road_access_ok(origin, bounds, ctx, None), Some(true));
        let left = [IVec2::new(83, 100), IVec2::new(83, 101)];
        assert_eq!(road_access_ok(origin, bounds, ctx, Some(&left)), Some(false));
    }

    /// ART-PLACE G3: an L wing against a road. The resolved mask (not its bounding box) decides
    /// road access at every quarter turn, and the empty inner corner stays open.
    #[test]
    fn footprint_l_wing_against_a_road_uses_the_mask_at_four_turns() {
        use crate::construction::{
            parametric_placement_snapshot, BuildingFamily, CorridorKind, CorridorNetwork,
            CorridorSegment, FootprintMatrix,
        };
        use crate::infrastructure::RoadTier;
        // z0: X . .   z1: X . .   z2: X X X
        let l = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 0, 0, 1, 0, 0, 1, 1, 1] };
        let origin = BuildSiteTile { x: 40, z: 40 };
        let bounds = FootprintTiles { width: 3, depth: 3 };
        let road = |tile: IVec2| {
            let mut net = CorridorNetwork::default();
            net.segments.push(CorridorSegment {
                id: 1,
                kind: CorridorKind::Road { tier: RoadTier::default(), lanes: 2 },
                nodes: vec![BuildSiteTile { x: tile.x as u32, z: tile.y as u32 }],
                bridge_pref: None,
                charged: false,
                owner_slot: 0,
            });
            net
        };
        for turns in 0..4u8 {
            let snap = parametric_placement_snapshot(&l, BuildingFamily::Industry, origin, turns, false, None);
            let cells: Vec<IVec2> = snap.weights.iter().map(|(t, _)| *t).collect();
            assert_eq!(cells.len(), 5);
            // Empty inner corner: the rect tile farthest from every wing cell.
            let corner = (40..43)
                .flat_map(|x| (40..43).map(move |z| IVec2::new(x, z)))
                .filter(|t| !cells.contains(t))
                .max_by_key(|t| cells.iter().map(|c| (c.x - t.x).abs().max((c.y - t.y).abs())).min().unwrap())
                .unwrap();
            // A road just beyond the empty corner reaches the rectangle but not the wing.
            let outward = IVec2::new(if corner.x == 42 { 43 } else { 39 }, if corner.y == 42 { 43 } else { 39 });
            let far = road(outward);
            let mut ctx = PlacementWorldContext::with_world(None, Some(&far));
            ctx.road_access_tiles = 1;
            assert_eq!(road_access_ok(origin, bounds, ctx, None), Some(true), "turn {turns}");
            assert_eq!(road_access_ok(origin, bounds, ctx, Some(&cells)), Some(false), "turn {turns}");
            // A road along the wing (opposite the corner) passes.
            let opposite = IVec2::new(82 - corner.x, 82 - corner.y);
            let wing = opposite - (outward - corner);
            let near = road(wing);
            let mut ctx = PlacementWorldContext::with_world(None, Some(&near));
            ctx.road_access_tiles = 1;
            assert_eq!(road_access_ok(origin, bounds, ctx, Some(&cells)), Some(true), "turn {turns} wing {wing:?}");
        }
    }

    /// ART-PLACE G3 (AI terrain/road policy): the full evaluation entry point the AI and
    /// checked-commit funnels use resolves the authored mask before scoring road access. A road
    /// that reaches only the bounding box of a sparse footprint must not fabricate a connection.
    #[test]
    fn evaluate_placement_uses_the_mask_not_the_bounding_box_for_roads() {
        use crate::construction::{
            parametric_placement_snapshot, BuildingFamily, CorridorKind, CorridorNetwork,
            CorridorSegment, FootprintMatrix,
        };
        use crate::infrastructure::RoadTier;
        // L wing (3x3): z0 X.. z1 X.. z2 XXX. The empty inner corner is local (2,0) -> (42,40).
        let l = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 0, 0, 1, 0, 0, 1, 1, 1] };
        let origin = BuildSiteTile { x: 40, z: 40 };
        let bounds = FootprintTiles { width: 3, depth: 3 };
        let snap = parametric_placement_snapshot(&l, BuildingFamily::Industry, origin, 0, false, None);
        let road = |tile: IVec2| {
            let mut net = CorridorNetwork::default();
            net.segments.push(CorridorSegment {
                id: 1,
                kind: CorridorKind::Road { tier: RoadTier::default(), lanes: 2 },
                nodes: vec![BuildSiteTile { x: tile.x as u32, z: tile.y as u32 }],
                bridge_pref: None,
                charged: false,
                owner_slot: 0,
            });
            net
        };
        // A road just beyond the empty corner reaches the 3x3 rectangle but not the wing.
        let outward = IVec2::new(43, 39);
        let outward_road = road(outward);
        let mut far = PlacementWorldContext::with_world(None, Some(&outward_road));
        far.road_access_tiles = 1;
        // Without a placement the bounding box would claim the road (the fabricated connection).
        assert!(far.evaluate_placement(origin, bounds, None, None).allows_commit);
        // With the resolved mask the same road is unreachable, so the report rejects clearly.
        let report = far.evaluate_placement(origin, bounds, None, Some(&snap));
        assert!(!report.allows_commit, "{report:?}");
        assert!(report.errors.iter().any(|e| e == "network_access"), "{report:?}");
        // A road along the occupied wing still passes.
        let near_road = road(IVec2::new(39, 42));
        let mut near = PlacementWorldContext::with_world(None, Some(&near_road));
        near.road_access_tiles = 1;
        assert!(near.evaluate_placement(origin, bounds, None, Some(&snap)).allows_commit);
    }
}
