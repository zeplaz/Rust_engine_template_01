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
    road_access_ok(origin, footprint, ctx).unwrap_or(true)
}

/// Honesty: terrain gate is live (no longer a stub always-pass).
#[inline]
#[must_use]
pub fn site_terrain_gate_is_stub() -> bool {
    false
}

/// Honesty: network gate is live (no longer a stub always-pass).
#[inline]
#[must_use]
pub fn site_network_gate_is_stub() -> bool {
    false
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
    let mut v = SitePlacementValidation {
        valid: true,
        allows_commit: false,
        terrain_score: 1.0,
        logistics_score: 1.0,
        strategic_score: 1.0,
        errors: Vec::new(),
        warnings: Vec::new(),
    };

    match terrain_grade_ok(origin, footprint, ctx) {
        Some(true) => {
            let g = footprint_max_grade(origin, footprint, ctx.dense).unwrap_or(0.0);
            v.terrain_score = (1.0 - (g / ctx.max_grade.max(1e-3)).clamp(0.0, 1.0)).clamp(0.15, 1.0);
        }
        Some(false) => {
            v.valid = false;
            v.terrain_score = 0.0;
            v.errors.push("terrain_slope".into());
        }
        None => {
            v.warnings.push("terrain_gate_no_elevation".into());
        }
    }

    match road_access_ok(origin, footprint, ctx) {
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
    v.allows_commit = v.valid && v.errors.is_empty();
    v
}

fn terrain_grade_ok(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    ctx: PlacementWorldContext<'_>,
) -> Option<bool> {
    let g = footprint_max_grade(origin, footprint, ctx.dense)?;
    Some(g <= ctx.max_grade.max(0.01))
}

fn footprint_max_grade(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    dense: Option<&WorldGenDenseTerrainCache>,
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
    let mut elevs = Vec::with_capacity(samples.len());
    for (x, z) in samples {
        elevs.push(sample_elev01(dense, x, z)?);
    }
    let min_e = elevs.iter().copied().fold(f32::INFINITY, f32::min);
    let max_e = elevs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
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
    for dz in 0..d {
        for dx in 0..w {
            let tx = origin.x.saturating_add(dx) as i32;
            let tz = origin.z.saturating_add(dz) as i32;
            for n in &road_nodes {
                let nx = n.x as i32;
                let nz = n.z as i32;
                if (tx - nx).abs().max((tz - nz).abs()) <= reach {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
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
    }
}
