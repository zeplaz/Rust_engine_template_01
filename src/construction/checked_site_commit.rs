//! Placement-checked site commit: a commit that is not drawn with the build ghost (scripted
//! scenarios, tools) runs the same placement gates the ghost preview runs before it reaches the
//! construction funnel, so it can only build where a player could.
//!
//! Gates (same functions as `build_interaction`'s preview systems): slope + road access
//! ([`crate::strategic::PlacementWorldContext`]), land buildings off water, dams spanning both banks,
//! and footprint occupancy. Requests wait while the water probe has no data yet, so a dam is not
//! rejected for "no water" before the river is seeded.

use bevy::prelude::*;

use super::preview_commit_guard::{
    apply_dam_banks_reject, apply_rect_occupancy_reject, apply_water_footprint_reject,
    apply_weighted_overlap_reject, placement_tiles,
};
use super::CorridorNetwork;
use crate::strategic::{
    ChunkStrategicOverlay, CommitConstructionSiteEvent, SitePlacementValidation, TileOccupationBook,
};
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// A commit to validate like a player placement before it enters the funnel.
#[derive(Message, Clone, Debug)]
pub struct PlacementCheckedCommitRequest(pub CommitConstructionSiteEvent);

/// Requests waiting for world data, and the ones the gates refused (with their errors).
#[derive(Resource, Default, Debug)]
pub struct PlacementCheckedCommitBook {
    pub waiting: Vec<CommitConstructionSiteEvent>,
    pub rejected: Vec<(Option<String>, Vec<String>)>,
}

/// Run the ghost's placement gates over one commit.
#[must_use]
pub fn placement_report_for_commit(
    ev: &CommitConstructionSiteEvent,
    overlays: &Query<&ChunkStrategicOverlay>,
    dense: Option<&WorldGenDenseTerrainCache>,
    corridors: Option<&CorridorNetwork>,
    is_water: Option<&dyn Fn(i32, i32) -> bool>,
    occupation: Option<&TileOccupationBook>,
) -> SitePlacementValidation {
    let world = crate::strategic::PlacementWorldContext::with_world(dense, corridors);
    let mut report = world.evaluate_placement(
        ev.origin, ev.footprint, overlays, ev.placement.as_ref(),
    );
    // Envelope check only on the snapshot here (no registry in this probe); the commit funnel
    // repeats it against the catalog mask via `resolve_commit_footprint`.
    super::preview_commit_guard::apply_mask_mismatch_reject(
        &mut report,
        super::preview_commit_guard::footprint_mask_mismatch(
            ev.origin, ev.footprint, None, 0, ev.placement.as_ref(),
        ),
    );
    let tiles = placement_tiles(ev.origin, ev.footprint, ev.placement.as_ref());
    let catalog_id = ev.catalog_id.as_deref();
    if let Some(is_water) = is_water {
        apply_water_footprint_reject(&mut report, catalog_id, &tiles, is_water);
        apply_dam_banks_reject(&mut report, catalog_id, &tiles, is_water);
    }
    if let Some(book) = occupation {
        if let Some(snapshot) = &ev.placement {
            apply_weighted_overlap_reject(&mut report, book, snapshot);
        } else {
            apply_rect_occupancy_reject(&mut report, book, &tiles);
        }
    }
    report
}

/// Sole drain of [`PlacementCheckedCommitRequest`]: passes accepted commits to the funnel.
pub fn commit_placement_checked_sites_system(
    mut requests: MessageReader<PlacementCheckedCommitRequest>,
    overlays: Query<&ChunkStrategicOverlay>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    corridors: Option<Res<CorridorNetwork>>,
    water: WaterTileProbe,
    occupation: Option<Res<TileOccupationBook>>,
    mut commit: MessageWriter<CommitConstructionSiteEvent>,
    mut book: ResMut<PlacementCheckedCommitBook>,
) {
    book.waiting.extend(requests.read().map(|r| r.0.clone()));
    if book.waiting.is_empty() || !water.ready() {
        return;
    }
    let is_water = |x: i32, z: i32| water.is_water(x, z);
    for ev in std::mem::take(&mut book.waiting) {
        let report = placement_report_for_commit(
            &ev,
            &overlays,
            dense.as_deref(),
            corridors.as_deref(),
            Some(&is_water),
            occupation.as_deref(),
        );
        if report.allows_commit {
            commit.write(ev);
        } else {
            error!(
                target: "construction::placement",
                "placement refused for {:?} at ({},{}) {}x{}: {:?}",
                ev.catalog_id, ev.origin.x, ev.origin.z, ev.footprint.width, ev.footprint.depth,
                report.errors
            );
            book.rejected.push((ev.catalog_id.clone(), report.errors));
        }
    }
}
