//! Ghost / commit validation — shared entry for buildings + site ghosts (BUILD-P1-02).
//!
//! Authority: strategic [`evaluate_site_placement_at_world_tile`] (same path as AI).
//! Road/rail path tools write [`crate::construction::BuildPlacementPreview`] via their
//! segment validators; [`GhostValid`] mirrors that shared preview report.

use bevy::prelude::Query;

use crate::construction::CorridorNetwork;
use crate::strategic::{
    evaluate_site_placement_in_world, evaluate_site_placement_stubs, BuildSiteTile, FootprintTiles,
    PlacementWorldContext, SitePlacementValidation, StrategicRasterConfig,
};
use crate::strategic::ChunkStrategicOverlay;
use crate::terrain::generation::WorldGenDenseTerrainCache;

#[inline]
pub fn validate_planned_site_stubs() -> SitePlacementValidation {
    evaluate_site_placement_stubs()
}

/// Shared production entry for building / site ghost validity (slope + road access when world live).
#[inline]
pub fn evaluate_ghost_site_placement(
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

/// Ghost placement with dense elevation + corridor road probes (W3 #10).
#[inline]
pub fn evaluate_ghost_site_placement_live(
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    overlays: &Query<&ChunkStrategicOverlay>,
    dense: Option<&WorldGenDenseTerrainCache>,
    corridors: Option<&CorridorNetwork>,
) -> SitePlacementValidation {
    evaluate_site_placement_in_world(
        origin,
        footprint,
        overlays,
        PlacementWorldContext::with_world(dense, corridors),
    )
}

/// [`GhostValid`] flag from a placement report (preview truth, not commit policy alone).
#[inline]
#[must_use]
pub fn ghost_valid_flag(report: &SitePlacementValidation) -> bool {
    report.valid
}
