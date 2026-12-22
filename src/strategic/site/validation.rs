//! Unified placement validation (P2-B / W3 #10) — slope + road access, not stub-pass.

use bevy::prelude::{IVec2, Query};

use crate::construction::driveway::authored_tie_reaches_network;
use crate::construction::studio_entrance::{AccessService, PlacedAccess};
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
/// Chebyshev tiles from footprint to a road node for logistics access (legacy sites only).
pub const ROAD_ACCESS_TILES: i32 = 16;

/// Optional live world probes for placement gates (W3 #10).
#[derive(Clone, Copy)]
pub struct PlacementWorldContext<'a> {
    pub dense: Option<&'a WorldGenDenseTerrainCache>,
    pub corridors: Option<&'a CorridorNetwork>,
    pub max_grade: f32,
    pub road_access_tiles: i32,
    /// Authored access (Studio sites carrying a `ties` object). When [`Some`], the network gate
    /// switches from the legacy [`ROAD_ACCESS_TILES`] radius to tie-to-network connectivity.
    pub authored_access: Option<&'a PlacedAccess>,
}

impl Default for PlacementWorldContext<'_> {
    fn default() -> Self {
        Self {
            dense: None,
            corridors: None,
            max_grade: MAX_SITE_GRADE,
            road_access_tiles: ROAD_ACCESS_TILES,
            authored_access: None,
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
            authored_access: None,
        }
    }

    /// Set the authored access for a placement probe. Callers that resolve a Studio site's
    /// [`PlacedAccess`] pass it here so the network gate evaluates tie-to-network connectivity
    /// instead of the legacy tile radius.
    #[must_use]
    pub fn with_authored_access(mut self, access: Option<&'a PlacedAccess>) -> Self {
        self.authored_access = access;
        self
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

/// Placement feasibility. Legacy sites use a nearby road node and allow a world with no roads.
/// Authored sites can plan a compatible driveway; live service requires an attached access track.
#[must_use]
pub fn validate_network_access_for_site(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
) -> bool {
    matches!(
        road_access_ok(origin, footprint, ctx, None),
        RoadAccessVerdict::Connected | RoadAccessVerdict::Planned | RoadAccessVerdict::NoRoads
    )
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
        RoadAccessVerdict::Connected => {
            v.logistics_score = v.logistics_score.max(0.6);
        }
        RoadAccessVerdict::Planned => {
            v.logistics_score = 0.0;
            v.warnings.push("authored_access_planned_service".into());
        }
        RoadAccessVerdict::Blocked => {
            v.valid = false;
            v.logistics_score = 0.0;
            v.errors.push("network_access".into());
        }
        RoadAccessVerdict::Disconnected => {
            // Valid authored geometry with no way for trucks in (or no tie at all): report the gap,
            // never claim a link, and never fall back to the legacy radius gate.
            v.warnings.push("authored_access_missing_service".into());
            v.logistics_score = 0.0;
        }
        RoadAccessVerdict::NoRoads => {
            v.warnings.push("network_gate_no_corridors".into());
        }
    }

    // Scripted requests only need the gates. Overlay flow affects preview scores and warnings.
    if let Some(overlays) = overlays.filter(|_| ctx.authored_access.is_none()) {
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

/// Network-access verdict for a site footprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoadAccessVerdict {
    /// A road node is reachable under the legacy radius rule.
    Connected,
    /// An authored driveway has a candidate junction. The staging owner verifies an actual route.
    Planned,
    /// Roads exist but the site cannot reach them. Hard reject (`network_access`).
    Blocked,
    /// Authored site that cannot be serviced: no vehicle tie, or no usable road to reach. The
    /// report carries a missing-service warning and never claims a link; placement is not blocked.
    Disconnected,
    /// No roads committed at all (or no corridor network): cannot judge, pass so the first
    /// building is not soft-locked.
    NoRoads,
}

fn road_access_ok(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
    cells: Option<&[IVec2]>,
) -> RoadAccessVerdict {
    if let Some(access) = ctx.authored_access {
        return ctx.corridors.map_or(RoadAccessVerdict::Disconnected, |net| {
            authored_road_access(access, net)
        });
    }
    let Some(net) = ctx.corridors else { return RoadAccessVerdict::NoRoads };
    legacy_road_access(origin, footprint, ctx, net, cells)
}

/// Authored placement uses candidate feasibility, independently of the legacy tile radius.
fn authored_road_access(access: &PlacedAccess, net: &CorridorNetwork) -> RoadAccessVerdict {
    let has_vehicle_tie = access.ties.iter().any(|tie| tie.service == AccessService::Vehicle);
    if !has_vehicle_tie {
        // Draft without a vehicle tie: no way for trucks to reach a service point.
        return RoadAccessVerdict::Disconnected;
    }
    if !roads_exist(net) {
        // Valid ties but no road yet: disconnected. A road can arrive later; never pretend
        // connected and never fall back to the legacy radius gate.
        return RoadAccessVerdict::Disconnected;
    }
    if authored_tie_reaches_network(access, net) {
        RoadAccessVerdict::Planned
    } else {
        // Roads are present but no vehicle tie reaches a usable road: the tie is blocked or points
        // away. Never fall back to the legacy radius gate.
        RoadAccessVerdict::Blocked
    }
}

/// Legacy sites: the established [`ROAD_ACCESS_TILES`] Chebyshev radius gate.
fn legacy_road_access(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
    net: &CorridorNetwork,
    cells: Option<&[IVec2]>,
) -> RoadAccessVerdict {
    let road_nodes: Vec<_> = net
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail())
        .flat_map(|s| s.nodes.iter().copied())
        .collect();
    if road_nodes.is_empty() {
        // No roads committed yet — do not soft-lock the first HQ / depot.
        return RoadAccessVerdict::NoRoads;
    }
    let reach = ctx.road_access_tiles.max(1);
    let w = footprint.width.max(1);
    let d = footprint.depth.max(1);
    let reachable = |tx: u32, tz: u32| {
        road_nodes.iter().any(|n| tx.abs_diff(n.x).max(tz.abs_diff(n.z)) <= reach as u32)
    };
    let connected = if let Some(occupied) = cells {
        occupied.iter().any(|p| reachable(p.x as u32, p.y as u32))
    } else {
        (0..d).any(|dz| {
            (0..w).any(|dx| reachable(origin.x.saturating_add(dx), origin.z.saturating_add(dz)))
        })
    };
    if connected {
        RoadAccessVerdict::Connected
    } else {
        RoadAccessVerdict::Blocked
    }
}

fn roads_exist(net: &CorridorNetwork) -> bool {
    net.segments
        .iter()
        .any(|s| !s.kind.is_rail() && !s.nodes.is_empty())
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::{App, MinimalPlugins, Vec2};

    use crate::construction::studio_entrance::{DoorLayout, SiteEntrances};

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
        assert_eq!(road_access_ok(origin, bounds, ctx, None), RoadAccessVerdict::Connected);
        let left = [IVec2::new(83, 100), IVec2::new(83, 101)];
        assert_eq!(road_access_ok(origin, bounds, ctx, Some(&left)), RoadAccessVerdict::Blocked);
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
            assert_eq!(road_access_ok(origin, bounds, ctx, None), RoadAccessVerdict::Connected, "turn {turns}");
            assert_eq!(road_access_ok(origin, bounds, ctx, Some(&cells)), RoadAccessVerdict::Blocked, "turn {turns}");
            // A road along the wing (opposite the corner) passes.
            let opposite = IVec2::new(82 - corner.x, 82 - corner.y);
            let wing = opposite - (outward - corner);
            let near = road(wing);
            let mut ctx = PlacementWorldContext::with_world(None, Some(&near));
            ctx.road_access_tiles = 1;
            assert_eq!(road_access_ok(origin, bounds, ctx, Some(&cells)), RoadAccessVerdict::Connected, "turn {turns} wing {wing:?}");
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

    /// A short ordinary (gravel) road spanning two tiles east from `tile`, so the driveway owner's
    /// connected-component geometry sees a usable road node.
    fn road_at(tile: IVec2) -> CorridorNetwork {
        use crate::construction::{CorridorKind, CorridorSegment};
        use crate::infrastructure::RoadTier;
        let mut net = CorridorNetwork::default();
        net.segments.push(CorridorSegment {
            id: 1,
            kind: CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 },
            nodes: vec![
                BuildSiteTile { x: tile.x as u32, z: tile.y as u32 },
                BuildSiteTile { x: (tile.x + 1) as u32, z: tile.y as u32 },
            ],
            bridge_pref: None,
            charged: false,
            owner_slot: 0,
        });
        net
    }

    /// Minimal authored access whose single vehicle tie approaches `from` facing `facing` and
    /// routes to a door, so `authored_service_paths` resolves one service path from `from`.
    fn vehicle_tie_at(from: Vec2, facing: Vec2) -> PlacedAccess {
        use crate::construction::studio_entrance::{PlacedDoor, PlacedRoute, PlacedTie};
        // `tie.point` sits one sub-tile inside the lot edge so `tie.approach()` lands on `from`.
        let point = from - facing * 0.125;
        PlacedAccess {
            doors: vec![PlacedDoor {
                id: "door".into(),
                span: [Vec2::ZERO, Vec2::ONE],
                facing,
                primary: true,
            }],
            ties: vec![PlacedTie {
                id: "tie".into(),
                point,
                facing,
                service: AccessService::Vehicle,
                primary: true,
            }],
            routes: vec![PlacedRoute {
                id: "route".into(),
                tie_id: "tie".into(),
                target_id: "door".into(),
                cells: vec![],
            }],
            pads: vec![],
            reserved_open_tiles: vec![],
        }
    }

    /// Authored access with no vehicle tie (a draft: reserved open space only).
    fn draft_without_tie() -> PlacedAccess {
        PlacedAccess {
            doors: vec![],
            ties: vec![],
            routes: vec![],
            pads: vec![],
            reserved_open_tiles: vec![IVec2::new(1, 1)],
        }
    }

    /// ACCESS-PROX P0: a valid authored tie pointing at a road 40 tiles away (beyond the 16-tile
    /// legacy radius) connects, while the same footprint without authored access is rejected.
    #[test]
    fn authored_approach_beyond_sixteen_tiles_is_accepted() {
        let access = vehicle_tie_at(Vec2::new(50.5, 50.5), Vec2::X);
        let net = road_at(IVec2::new(90, 50));
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = FootprintTiles { width: 1, depth: 1 };

        let legacy = PlacementWorldContext::with_world(None, Some(&net));
        assert!(!validate_network_access_for_site(origin, fp, legacy), "legacy radius must reject 40 tiles");

        let authored = PlacementWorldContext::with_world(None, Some(&net))
            .with_authored_access(Some(&access));
        assert!(validate_network_access_for_site(origin, fp, authored), "tie-to-network must accept beyond 16 tiles");
        let report = authored.evaluate_placement(origin, fp, None, None);
        assert!(report.allows_commit, "{report:?}");
        assert!(report.warnings.iter().any(|w| w == "authored_access_planned_service"), "{report:?}");
        assert_eq!(report.logistics_score, 0.0, "candidate access is not live service");
        assert!(!report.errors.iter().any(|e| e == "network_access"), "{report:?}");
    }

    /// ACCESS-PROX P0: a tie facing away from a road within the 16-tile radius is blocked, never
    /// claimed connected by the legacy radius gate.
    #[test]
    fn blocked_authored_tie_within_radius_is_rejected() {
        let access = vehicle_tie_at(Vec2::new(50.5, 50.5), Vec2::NEG_X);
        let net = road_at(IVec2::new(55, 50));
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = FootprintTiles { width: 1, depth: 1 };

        let legacy = PlacementWorldContext::with_world(None, Some(&net));
        assert!(validate_network_access_for_site(origin, fp, legacy), "legacy radius would claim the road");

        let authored = PlacementWorldContext::with_world(None, Some(&net))
            .with_authored_access(Some(&access));
        assert!(!validate_network_access_for_site(origin, fp, authored), "tie facing away must not connect");
        let report = authored.evaluate_placement(origin, fp, None, None);
        assert!(!report.allows_commit, "{report:?}");
        assert!(report.errors.iter().any(|e| e == "network_access"), "{report:?}");
    }

    /// ACCESS-PROX P0: an authored draft without a vehicle tie reports missing service, never
    /// pretends connected via the legacy radius, and still allows placement (no hard block).
    #[test]
    fn authored_draft_without_tie_reports_missing_service() {
        let access = draft_without_tie();
        let net = road_at(IVec2::new(55, 50));
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = FootprintTiles { width: 1, depth: 1 };

        let legacy = PlacementWorldContext::with_world(None, Some(&net));
        assert!(validate_network_access_for_site(origin, fp, legacy), "legacy radius would claim the road");

        let authored = PlacementWorldContext::with_world(None, Some(&net))
            .with_authored_access(Some(&access));
        assert!(!validate_network_access_for_site(origin, fp, authored), "no tie means never connected");
        let report = authored.evaluate_placement(origin, fp, None, None);
        assert!(report.allows_commit, "missing service is not a placement error: {report:?}");
        assert!(report.warnings.iter().any(|w| w == "authored_access_missing_service"), "{report:?}");
        assert!(!report.errors.iter().any(|e| e == "network_access"), "{report:?}");
    }

    /// ACCESS-PROX P0: a valid authored tie with no road committed yet is disconnected — placeable,
    /// reports missing service, and never pretends connected.
    #[test]
    fn planned_disconnected_authored_site_reports_missing_service() {
        let access = vehicle_tie_at(Vec2::new(50.5, 50.5), Vec2::X);
        let net = CorridorNetwork::default();
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = FootprintTiles { width: 1, depth: 1 };

        let authored = PlacementWorldContext::with_world(None, Some(&net))
            .with_authored_access(Some(&access));
        assert!(!validate_network_access_for_site(origin, fp, authored), "no road means never connected");
        let report = authored.evaluate_placement(origin, fp, None, None);
        assert!(report.allows_commit, "{report:?}");
        assert!(report.warnings.iter().any(|w| w == "authored_access_missing_service"), "{report:?}");
        assert!(!report.errors.iter().any(|e| e == "network_access"), "{report:?}");
    }

    /// ACCESS-ROAD-WRITE: the road placement rule and the placement network gate agree on the same
    /// reservation geometry — a compatible tie approach is never reserved (the connection survives),
    /// while a road across the reserved courtyard is flagged.
    #[test]
    fn road_reservation_rule_agrees_with_the_placement_gate() {
        use crate::construction::driveway::road_reservation_conflict;
        use crate::construction::studio_entrance::DoorApproachBook;
        let access = vehicle_tie_at(Vec2::new(50.5, 50.5), Vec2::X);
        let net = road_at(IVec2::new(55, 50));
        // The tie approach tile (just outside the lot edge) is not reserved: a driveway connects
        // there without crossing a reservation.
        let approach = access.ties[0].approach().floor().as_ivec2();
        let mut book = DoorApproachBook::default();
        book.reserve(7, vec![IVec2::new(52, 51)]); // the site's own courtyard, off the approach
        assert_eq!(road_reservation_conflict(&book, &[approach], None), None);
        // A road across the reserved courtyard is flagged — the later road cannot overwrite it.
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(52, 51)], None),
            Some(IVec2::new(52, 51))
        );
        // The site's tie still reaches the road: the compatible endpoint connection is unaffected.
        let ctx = PlacementWorldContext::with_world(None, Some(&net))
            .with_authored_access(Some(&access));
        assert!(validate_network_access_for_site(
            BuildSiteTile { x: 50, z: 50 },
            FootprintTiles { width: 1, depth: 1 },
            ctx,
        ));
    }

    /// ACCESS-PROX-ROT: a Studio authored access sized 12x8 bays (3x2 tiles) with one vehicle
    /// tie on the east edge (face 0) and one reserved open court bay (1,5) -> tile (0,1).
    fn authored_tie_frontage() -> serde_json::Value {
        serde_json::json!({
            "width": 12, "depth": 8,
            "cells": [{"x": 11, "y": 2}, {"x": 11, "y": 3}],
            "access": {
                "version": 1,
                "lot": [0, 0, 12, 8],
                "doors": [{"id": "edge", "x": 11, "y": 2, "face": 0, "span": 2, "primary": true}],
                "ties": [{"id": "service", "x": 11, "y": 2, "face": 0, "service": "vehicle", "primary": true}],
                "routes": [{"id": "route", "tie_id": "service", "target_id": "edge", "cells": []}],
                "pads": [],
                "reserved_open": [[1, 5]]
            }
        })
    }

    /// Place the authored tie for one quarter-turn / mirror pose and return its entrances.
    fn placed_tie_entrances(
        origin: BuildSiteTile,
        bounds: FootprintTiles,
        turns: u8,
        mirror: bool,
    ) -> SiteEntrances {
        DoorLayout::parse(authored_tie_frontage())
            .expect("authored tie frontage parses")
            .placed(origin, bounds, turns, mirror)
            .expect("authored tie places at this pose")
    }

    /// The placed vehicle tie's approach tile centre and outward facing.
    fn vehicle_tie_geometry(site: &SiteEntrances) -> (Vec2, Vec2) {
        let access = site.authored_access().expect("authored access");
        let tie = access
            .ties
            .iter()
            .find(|tie| tie.service == AccessService::Vehicle)
            .expect("vehicle tie");
        (tie.approach(), tie.facing)
    }

    /// A two-node gravel road whose first junction sits `distance` tiles out from `approach` in
    /// the `facing` direction, so it forms a usable (non-isolated) connected road fragment.
    fn road_toward(approach: Vec2, facing: Vec2, distance: f32) -> CorridorNetwork {
        use crate::construction::{CorridorKind, CorridorSegment};
        use crate::infrastructure::RoadTier;
        let target = approach + facing * distance;
        let a = BuildSiteTile {
            x: target.x.floor() as u32,
            z: target.y.floor() as u32,
        };
        let mut b = BuildSiteTile {
            x: (target.x + facing.x).floor() as u32,
            z: (target.y + facing.y).floor() as u32,
        };
        if a == b {
            b = BuildSiteTile { x: a.x + 1, z: a.z };
        }
        let mut net = CorridorNetwork::default();
        net.segments.push(CorridorSegment {
            id: 1,
            kind: CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 },
            nodes: vec![a, b],
            bridge_pref: None,
            charged: false,
            owner_slot: 0,
        });
        net
    }

    /// ACCESS-PROX-ROT: an authored vehicle tie reaches the usable road network before and after
    /// rotation (and under mirror). The preview network gate flips — connected inside the 48-tile
    /// driveway reach, blocked beyond it — for every pose, so rotation never fabricates or drops a
    /// connection while the reserved court exists.
    #[test]
    fn authored_tie_preview_flips_with_the_road_across_the_threshold_before_and_after_rotation() {
        // Far from the map origin so a 56-tile offset in any facing stays in positive tile space.
        let origin = BuildSiteTile { x: 200, z: 200 };
        for turns in 0..2u8 {
            for mirror in [false, true] {
                let bounds = if turns % 2 == 0 {
                    FootprintTiles { width: 3, depth: 2 }
                } else {
                    FootprintTiles { width: 2, depth: 3 }
                };
                let placed = placed_tie_entrances(origin, bounds, turns, mirror);
                let access = placed.authored_access().expect("authored access");
                assert!(
                    !access.reserved_open_tiles.is_empty(),
                    "turn {turns} mirror {mirror}: the reserved court exists"
                );
                let (approach, facing) = vehicle_tie_geometry(&placed);
                let near = road_toward(approach, facing, 40.0);
                let far = road_toward(approach, facing, 56.0);
                let connected = {
                    let ctx = PlacementWorldContext::with_world(None, Some(&near))
                        .with_authored_access(Some(access));
                    validate_network_access_for_site(origin, bounds, ctx)
                };
                let blocked = {
                    let ctx = PlacementWorldContext::with_world(None, Some(&far))
                        .with_authored_access(Some(access));
                    validate_network_access_for_site(origin, bounds, ctx)
                };
                assert!(connected, "turn {turns} mirror {mirror}: a tie 40 tiles out connects");
                assert!(!blocked, "turn {turns} mirror {mirror}: a tie 56 tiles out is blocked");
            }
        }
    }
}
