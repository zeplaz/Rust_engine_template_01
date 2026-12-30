//! Ghost preview vs the single commit funnel.
//!
//! Preview and occupancy rejection leave occupation and the player pending queue untouched.
//! Gameplay sites are created only when [`classify_ghost_place`] returns [`GhostPlaceAction::Commit`],
//! which the Enter / second-LMB path turns into one [`crate::strategic::CommitConstructionSiteEvent`].

use bevy::prelude::IVec2;

use crate::strategic::{
    BuildSiteTile, CommittedPlacementSnapshot, FootprintTiles, SitePlacementValidation,
    TileOccupationBook,
};

use super::studio_entrance::{AccessClaim, DoorApproachBook, SiteEntrances, StudioEntrances};
use super::CorridorNetwork;

pub(crate) struct PlacedSiteAccess {
    pub entrances: Option<SiteEntrances>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub reserved_tiles: Vec<IVec2>,
    pub claims: Vec<(IVec2, AccessClaim)>,
}

/// Use the occupied structural/equipment mask to keep authored open reservations disjoint.
/// Legacy frontage still reserves its historical exterior door approaches.
pub(crate) fn resolve_site_access(
    entrances: Option<&StudioEntrances>,
    catalog_id: Option<&str>,
    origin: BuildSiteTile,
    bounds: FootprintTiles,
    turns: u8,
    mirror: bool,
    occupied_tiles: &[IVec2],
) -> Result<PlacedSiteAccess, String> {
    let empty = PlacedSiteAccess {
        entrances: None,
        reserved_tiles: Vec::new(),
        claims: Vec::new(),
    };
    let (Some(entrances), Some(id)) = (entrances, catalog_id) else {
        return Ok(empty);
    };
    if let Some(problem) = entrances.access_problem(id) {
        return Err(format!("invalid_site_access: {problem}"));
    }
    let key = super::building_definitions::studio_package_id(id);
    let Some(layout) = entrances.0.get(key) else {
        return Ok(empty);
    };
    let Some(placed) = layout.placed(origin, bounds, turns, mirror) else {
        if layout.has_authored_access() {
            return Err("invalid_site_access: authored extent differs from placed footprint".into());
        }
        return Ok(empty);
    };
    let reserved_tiles = if let Some(authored) = placed.authored_access() {
        authored.reserved_open_tiles
            .iter()
            .copied()
            .filter(|tile| !occupied_tiles.contains(tile))
            .collect()
    } else {
        placed.approach_tiles()
    };
    let claims = placed.reservation_claims(&reserved_tiles, occupied_tiles);
    Ok(PlacedSiteAccess {
        entrances: Some(placed),
        reserved_tiles,
        claims,
    })
}

impl PlacedSiteAccess {
    /// Shared read-only gate. Connection search owns whether an exterior tie can reach a road.
    pub(crate) fn conflict(
        &self,
        occupied_tiles: &[IVec2],
        site_id: u64,
        book: Option<&DoorApproachBook>,
        occupation: Option<&TileOccupationBook>,
        corridors: Option<&CorridorNetwork>,
    ) -> Option<String> {
        let authored = self.entrances.as_ref()
            .and_then(SiteEntrances::authored_access)
            .is_some();
        if let Some(tile) = book.and_then(|book| {
            occupied_tiles.iter().copied()
                .find(|&tile| book.reserved_by(tile).is_some_and(|owner| owner != site_id))
                .or_else(|| self.claims.iter().map(|&(tile, _)| tile).find(|&tile| {
                    book.reserved_by(tile).is_some_and(|owner| owner != site_id)
                        || occupation.is_some_and(|occ| occ.weight_at(tile) > 0.001)
                }))
        }) {
            return Some(format!(
                "door_approach: placement conflicts with access at ({},{})", tile.x, tile.y,
            ));
        }
        if authored && !self.claims.is_empty() {
            if book.is_none() {
                return Some("invalid_site_access: reservation book is missing".into());
            }
            if let Some(network) = corridors {
                let roads = super::site_staging::road_tiles(network);
                if let Some((tile, _)) = self.claims.iter().find(|(tile, claim)| match claim {
                    AccessClaim::Connection {
                        service: super::studio_entrance::AccessService::Vehicle, facing, ..
                    } => super::driveway::authored_road_geometry(*tile, *facing, network) == Some(false),
                    _ => roads.contains(tile),
                }) {
                    return Some(format!(
                        "door_approach: a road crosses proposed access at ({},{})", tile.x, tile.y,
                    ));
                }
            }
        }
        None
    }
}

/// Both pending rows and the ghost store unrotated dimensions. Site events use world bounds.
pub(super) fn site_bounds(
    mut bounds: crate::strategic::FootprintTiles,
    turns: u8,
) -> crate::strategic::FootprintTiles {
    if let Some((width, depth)) = oriented_footprint(bounds.width, bounds.depth, turns) {
        bounds.width = width;
        bounds.depth = depth;
    }
    bounds
}

/// Snapshot cells are already mirrored, rotated and translated. Only legacy placements
/// without an authored mask need their full world-space rectangle probed.
///
/// ART-PLACE: the one resolved footprint. Preview, checked commit and the site commit funnel
/// (via [`super::build_commit::resolve_commit_footprint`]) all read occupied cells here, so a
/// courtyard hole is never filled with the bounding box.
pub fn placement_tiles(
    origin: crate::strategic::BuildSiteTile,
    bounds: crate::strategic::FootprintTiles,
    placement: Option<&CommittedPlacementSnapshot>,
) -> Vec<IVec2> {
    if let Some(snapshot) = placement {
        return snapshot.weights.iter()
            .filter_map(|&(tile, weight)| (weight > 0.0).then_some(tile))
            .collect();
    }
    footprint_rect_tiles(origin.x as i32, origin.z as i32, bounds.width, bounds.depth)
}

/// Error prefix when an authored mask and the site/catalog envelope disagree.
pub const FOOTPRINT_MASK_MISMATCH_ERROR: &str = "footprint_mask_mismatch";

/// Coordinates listed per mismatch message (the rest is counted).
const MISMATCH_LIST_CAP: usize = 8;

fn list_tiles(tiles: &[IVec2]) -> String {
    let mut out: Vec<String> = tiles
        .iter()
        .take(MISMATCH_LIST_CAP)
        .map(|t| format!("({},{})", t.x, t.y))
        .collect();
    if tiles.len() > MISMATCH_LIST_CAP {
        out.push(format!("+{} more", tiles.len() - MISMATCH_LIST_CAP));
    }
    out.join(" ")
}

/// Reject an empty authored mask or a mask that disagrees with its envelope.
///
/// * `matrix` — the catalog/variant mask (unrotated), when one is known. Its cell count must equal
///   `width * depth`, and its quarter-turned size must equal the world `bounds`.
/// * `placement` — the committed snapshot; every occupied cell must lie inside `bounds` at `origin`.
#[must_use]
pub fn footprint_mask_mismatch(
    origin: crate::strategic::BuildSiteTile,
    bounds: crate::strategic::FootprintTiles,
    matrix: Option<&super::building_catalog::FootprintMatrix>,
    turns: u8,
    placement: Option<&CommittedPlacementSnapshot>,
) -> Option<String> {
    let (ox, oz) = (origin.x as i32, origin.z as i32);
    let inside = |t: IVec2| {
        t.x >= ox && t.y >= oz && t.x < ox + bounds.width as i32 && t.y < oz + bounds.depth as i32
    };
    if let Some(m) = matrix {
        let expected = (m.width as usize) * (m.depth as usize);
        if m.cells.len() != expected {
            let tail: Vec<IVec2> = (m.cells.len().min(expected)..m.cells.len().max(expected))
                .map(|i| {
                    let w = m.width.max(1) as usize;
                    IVec2::new((i % w) as i32, (i / w) as i32)
                })
                .collect();
            return Some(format!(
                "{FOOTPRINT_MASK_MISMATCH_ERROR}: mask {}x{} carries {} cells, expected {}; local cells {}",
                m.width, m.depth, m.cells.len(), expected, list_tiles(&tail)
            ));
        }
        if m.occupied_count() == 0 {
            return Some(EMPTY_PLACEMENT_MASK_ERROR.to_string());
        }
        if let Some((w, d)) = oriented_footprint(m.width, m.depth, turns) {
            if (w, d) != (bounds.width, bounds.depth) {
                let mask_rect = footprint_rect_tiles(ox, oz, w, d);
                let site_rect = footprint_rect_tiles(ox, oz, bounds.width, bounds.depth);
                let outside: Vec<IVec2> =
                    mask_rect.iter().copied().filter(|t| !site_rect.contains(t)).collect();
                let uncovered: Vec<IVec2> =
                    site_rect.iter().copied().filter(|t| !mask_rect.contains(t)).collect();
                return Some(format!(
                    "{FOOTPRINT_MASK_MISMATCH_ERROR}: mask {}x{} at turn {} is {w}x{d}, site is {}x{}; mask outside site {}; site outside mask {}",
                    m.width, m.depth, turns % 4, bounds.width, bounds.depth,
                    list_tiles(&outside), list_tiles(&uncovered)
                ));
            }
        }
    }
    if let Some(snapshot) = placement {
        if !snapshot.weights.iter().any(|&(_, weight)| weight > 0.0) {
            return Some(EMPTY_PLACEMENT_MASK_ERROR.to_string());
        }
        let outside: Vec<IVec2> = snapshot
            .weights
            .iter()
            .filter(|&&(tile, weight)| weight > 0.0 && !inside(tile))
            .map(|&(tile, _)| tile)
            .collect();
        if !outside.is_empty() {
            return Some(format!(
                "{FOOTPRINT_MASK_MISMATCH_ERROR}: {} occupied cells outside site {}x{} at ({ox},{oz}): {}",
                outside.len(), bounds.width, bounds.depth, list_tiles(&outside)
            ));
        }
    }
    None
}

/// Marks the report when the mask and envelope disagree. Does not write occupation.
pub fn apply_mask_mismatch_reject(report: &mut SitePlacementValidation, mismatch: Option<String>) -> bool {
    let Some(message) = mismatch else {
        return false;
    };
    report.valid = false;
    report.allows_commit = false;
    if !report.errors.iter().any(|e| e == &message) {
        report.errors.push(message);
    }
    true
}

pub(super) fn apply_weighted_overlap_reject(
    report: &mut SitePlacementValidation,
    book: &TileOccupationBook,
    snapshot: &CommittedPlacementSnapshot,
) {
    if book.would_overlap(&snapshot.weights) {
        report.valid = false;
        report.allows_commit = false;
        if !report.errors.iter().any(|e| e == "weighted_overlap") {
            report.errors.push("weighted_overlap".to_string());
        }
    }
}

/// Marks a zero-size footprint. Does not write occupation or pending rows.
#[must_use]
pub fn stamp_empty_footprint(report: &mut SitePlacementValidation, width: u32, depth: u32) -> bool {
    if footprint_is_placeable(width, depth) {
        return false;
    }
    report.valid = false;
    report.allows_commit = false;
    if !report.errors.iter().any(|e| e == EMPTY_FOOTPRINT_ERROR) {
        report.errors.push(EMPTY_FOOTPRINT_ERROR.to_string());
    }
    true
}

#[must_use]
pub fn footprint_is_placeable(width: u32, depth: u32) -> bool {
    width >= 1 && depth >= 1
}

pub const EMPTY_FOOTPRINT_ERROR: &str = "empty_footprint";
const EMPTY_PLACEMENT_MASK_ERROR: &str = "empty_placement_mask";
pub const FOOTPRINT_OCCUPIED_ERROR: &str = "footprint_occupied";
pub const WATER_FOOTPRINT_ERROR: &str = "footprint_on_water";
pub use super::dam_barrier::{DAM_BANKS_ERROR, DAM_KIND_SITE_ERROR};

/// Port, oil rig, and dam may occupy river / lake cells (DF-4 dam must span the channel).
#[must_use]
pub fn building_may_occupy_water(catalog_id: Option<&str>) -> bool {
    let Some(id) = catalog_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return false;
    };
    let normalized = id.to_ascii_lowercase().replace('-', "_");
    let tokens: Vec<&str> = normalized
        .split(|c: char| matches!(c, '_' | '/' | ':' | '.' | ' '))
        .filter(|token| !token.is_empty())
        .collect();
    tokens.iter().any(|token| token_is_port(token))
        || tokens.windows(2).any(|pair| pair == ["oil", "rig"])
        || tokens.contains(&"oilrig")
        || tokens.iter().any(|token| {
            matches!(
                *token,
                "dam" | "embankment" | "weir" | "coffer" | "buttress" | "gravity" | "arch"
                    // River works: a hydro powerhouse sits at the dam toe in the channel, an
                    // intake draws from it. They are built for water, so flood never collapses
                    // them (DISASTER-PROXY) and placement allows them on water.
                    | "hydro" | "powerhouse" | "intake"
            )
        })
}

fn token_is_port(token: &str) -> bool {
    matches!(token, "port" | "seaport" | "harbor" | "harbour")
}

/// True when a non-water building covers at least one water cell.
#[must_use]
pub fn land_building_blocked_on_water(
    catalog_id: Option<&str>,
    tiles: &[IVec2],
    is_water: impl Fn(i32, i32) -> bool,
) -> bool {
    !building_may_occupy_water(catalog_id) && tiles.iter().any(|tile| is_water(tile.x, tile.y))
}

/// Marks the preview report. Does not write occupation or pending rows.
pub fn apply_water_footprint_reject(
    report: &mut SitePlacementValidation,
    catalog_id: Option<&str>,
    tiles: &[IVec2],
    is_water: impl Fn(i32, i32) -> bool,
) -> bool {
    if !land_building_blocked_on_water(catalog_id, tiles, is_water) {
        return false;
    }
    report.valid = false;
    report.allows_commit = false;
    if !report.errors.iter().any(|e| e == WATER_FOOTPRINT_ERROR) {
        report.errors.push(WATER_FOOTPRINT_ERROR.to_string());
    }
    true
}

/// DF-4: dam must span banks + pass kind suitability. Call after water-occupy allow.
pub fn apply_dam_banks_reject(
    report: &mut SitePlacementValidation,
    catalog_id: Option<&str>,
    tiles: &[IVec2],
    is_water: impl Fn(i32, i32) -> bool,
) -> bool {
    let kind = super::dam_barrier::dam_kind_from_catalog_id(catalog_id);
    let is_dam = building_may_occupy_water(catalog_id)
        && catalog_id.is_some_and(|id| {
            let n = id.to_ascii_lowercase();
            n.contains("dam")
                || n.contains("weir")
                || n.contains("embankment")
                || n.contains("coffer")
                || n.contains("buttress")
                || n.contains("gravity")
                || n.contains("arch")
        });
    if !is_dam {
        return false;
    }
    let mut rejected = false;
    if !super::dam_barrier::dam_spans_banks(tiles, &is_water) {
        report.valid = false;
        report.allows_commit = false;
        if !report.errors.iter().any(|e| e == DAM_BANKS_ERROR) {
            report.errors.push(DAM_BANKS_ERROR.to_string());
        }
        rejected = true;
    }
    let soft = super::dam_barrier::dam_soft_foundation_proxy(tiles);
    if !super::dam_barrier::dam_kind_site_suitable(kind, tiles, soft) {
        report.valid = false;
        report.allows_commit = false;
        if !report.errors.iter().any(|e| e == DAM_KIND_SITE_ERROR) {
            report.errors.push(DAM_KIND_SITE_ERROR.to_string());
        }
        rejected = true;
    }
    rejected
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostPlaceAction {
    Preview,
    RejectOccupied,
    Commit,
}

/// `commit_requested` is the validation gate (`allows_commit`). Occupancy wins.
#[must_use]
pub fn classify_ghost_place(commit_requested: bool, footprint_occupied: bool) -> GhostPlaceAction {
    if footprint_occupied {
        GhostPlaceAction::RejectOccupied
    } else if commit_requested {
        GhostPlaceAction::Commit
    } else {
        GhostPlaceAction::Preview
    }
}

#[must_use]
pub fn commits_gameplay(action: GhostPlaceAction) -> bool {
    matches!(action, GhostPlaceAction::Commit)
}

#[must_use]
pub fn may_queue_commit(width: u32, depth: u32, allows_commit: bool, occupied: bool) -> bool {
    footprint_is_placeable(width, depth)
        && commits_gameplay(classify_ghost_place(allows_commit, occupied))
}

/// Odd quarter-turns swap the axis-aligned footprint. A zero side stays unplaceable.
#[must_use]
pub fn oriented_footprint(width: u32, depth: u32, turns: u8) -> Option<(u32, u32)> {
    if !footprint_is_placeable(width, depth) {
        return None;
    }
    if turns % 2 == 1 {
        Some((depth, width))
    } else {
        Some((width, depth))
    }
}

/// Tiles the occupancy probe reads. Odd quarter-turns use the swapped footprint. Empty sides list nothing.
#[must_use]
#[cfg(test)]
pub fn oriented_rect_tiles(
    origin_x: i32,
    origin_z: i32,
    width: u32,
    depth: u32,
    turns: u8,
) -> Vec<IVec2> {
    match oriented_footprint(width, depth, turns) {
        Some((w, d)) => footprint_rect_tiles(origin_x, origin_z, w, d),
        None => Vec::new(),
    }
}

#[must_use]
pub fn footprint_rect_tiles(origin_x: i32, origin_z: i32, width: u32, depth: u32) -> Vec<IVec2> {
    if !footprint_is_placeable(width, depth) {
        return Vec::new();
    }
    let w = width;
    let d = depth;
    let mut tiles = Vec::with_capacity((w as usize) * (d as usize));
    for dz in 0..d {
        for dx in 0..w {
            tiles.push(IVec2::new(origin_x + dx as i32, origin_z + dz as i32));
        }
    }
    tiles
}

#[must_use]
pub fn rect_hits_occupied(book: &TileOccupationBook, tiles: &[IVec2]) -> bool {
    let weights: Vec<(IVec2, f32)> = tiles.iter().copied().map(|tile| (tile, 1.0)).collect();
    book.would_overlap(&weights)
}

/// Marks the preview report when an unweighted footprint overlaps committed tiles.
/// Does not write the occupation book.
pub fn apply_rect_occupancy_reject(
    report: &mut SitePlacementValidation,
    book: &TileOccupationBook,
    tiles: &[IVec2],
) -> bool {
    if !rect_hits_occupied(book, tiles) {
        return false;
    }
    report.valid = false;
    report.allows_commit = false;
    if !report.errors.iter().any(|e| e == FOOTPRINT_OCCUPIED_ERROR) {
        report.errors.push(FOOTPRINT_OCCUPIED_ERROR.to_string());
    }
    true
}

/// Marks the preview report when the footprint covers a ruin (RUIN-1). Reads the ruin book only.
pub fn apply_ruin_reject(
    report: &mut SitePlacementValidation,
    ruins: &super::ruin::RuinBook,
    tiles: &[IVec2],
) -> bool {
    if !super::ruin::footprint_on_ruin(ruins, tiles) {
        return false;
    }
    report.valid = false;
    report.allows_commit = false;
    let e = super::ruin::FOOTPRINT_ON_RUIN_ERROR;
    if !report.errors.iter().any(|x| x == e) {
        report.errors.push(e.to_string());
    }
    true
}

#[must_use]
pub fn report_is_footprint_occupied(report: &SitePlacementValidation) -> bool {
    report
        .errors
        .iter()
        .any(|e| e == FOOTPRINT_OCCUPIED_ERROR || e == "weighted_overlap")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::SiteId;
    use crate::construction::pending_construction::{
        PendingBuildBlueprint, PendingConstructionQueue, PendingEntryKind,
    };
    use crate::strategic::{
        BuildSiteTile, FootprintTiles, LayerType, SiteArchetype, SitePlacementValidation,
    };

    fn open_report() -> SitePlacementValidation {
        SitePlacementValidation {
            valid: true,
            allows_commit: true,
            terrain_score: 1.0,
            logistics_score: 1.0,
            strategic_score: 1.0,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn studio_masks_keep_open_cells_across_water_and_occupation_probes() {
        use crate::construction::building_catalog::{BuildingFamily, FootprintMatrix};
        use crate::construction::parametric_commit::parametric_placement_snapshot;

        let origin = BuildSiteTile { x: 11, z: 17 };
        let bounds = FootprintTiles { width: 3, depth: 2 };
        let matrix = FootprintMatrix {
            width: 3,
            depth: 2,
            cells: vec![1, 1, 1, 1, 0, 0],
        };
        for turns in 0..4 {
            for mirror in [false, true] {
                let snapshot = parametric_placement_snapshot(
                    &matrix, BuildingFamily::Industry, origin, turns, mirror, None,
                );
                let world = site_bounds(bounds, turns);
                let dimensions = if turns % 2 == 0 { (3, 2) } else { (2, 3) };
                assert_eq!((world.width, world.depth), dimensions);
                let rect = placement_tiles(origin, world, None);
                let tiles = placement_tiles(origin, world, Some(&snapshot));
                assert_eq!(rect.len(), 6);
                assert_eq!(tiles.len(), 4);
                assert!(tiles.iter().all(|tile| rect.contains(tile)));
                let gap = *rect.iter().find(|tile| !tiles.contains(tile)).unwrap();
                assert!(!land_building_blocked_on_water(None, &tiles, |x, z| {
                    IVec2::new(x, z) == gap
                }));
                assert!(land_building_blocked_on_water(None, &tiles, |x, z| {
                    IVec2::new(x, z) == tiles[0]
                }));
                let mut book = TileOccupationBook::default();
                book.apply_site(SiteId(10), &[(gap, 1.0)]);
                let mut report = open_report();
                apply_weighted_overlap_reject(&mut report, &book, &snapshot);
                assert!(report.allows_commit);
                book.apply_site(SiteId(11), &[(tiles[0], 1.0)]);
                apply_weighted_overlap_reject(&mut report, &book, &snapshot);
                assert!(!report.allows_commit);
                assert!(report_is_footprint_occupied(&report));
            }
        }
    }

    fn pending_row() -> PendingBuildBlueprint {
        PendingBuildBlueprint {
            kind: PendingEntryKind::BuildSite,
            label: "player-row".into(),
            archetype: SiteArchetype::CivilHousing,
            origin: BuildSiteTile { x: 1, z: 1 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            layer: LayerType::Surface,
            rotation_quarter_turns: 0,
            mirror_x: false,
            approved: false,
            catalog_id: None,
        }
    }

    #[test]
    fn sweep_preview_move_does_not_change_occupation_or_pending() {
        let mut book = TileOccupationBook::default();
        book.apply_site(SiteId(3), &[(IVec2::new(2, 3), 1.0)]);
        let before = book.clone();
        let mut pending = PendingConstructionQueue::default();
        pending.push(pending_row());
        let action = classify_ghost_place(false, false);
        assert_eq!(action, GhostPlaceAction::Preview);
        assert!(!commits_gameplay(action));
        let mut report = open_report();
        let tiles = footprint_rect_tiles(8, 8, 1, 1);
        assert!(!apply_rect_occupancy_reject(&mut report, &book, &tiles));
        assert!(report.allows_commit);
        assert_eq!(book, before);
        assert_eq!(pending.entries.len(), 1);
        assert!(!pending.entries[0].approved);
    }

    #[test]
    fn sweep_occupied_rect_blocks_commit_and_keeps_pending() {
        let mut book = TileOccupationBook::default();
        book.apply_site(SiteId(9), &[(IVec2::new(4, 5), 1.0)]);
        let before = book.clone();
        let mut pending = PendingConstructionQueue::default();
        pending.push(pending_row());
        let tiles = footprint_rect_tiles(4, 5, 2, 1);
        let mut report = open_report();
        assert!(apply_rect_occupancy_reject(&mut report, &book, &tiles));
        assert!(!report.allows_commit);
        assert!(!report.valid);
        assert!(report_is_footprint_occupied(&report));
        let action = classify_ghost_place(report.allows_commit, true);
        assert_eq!(action, GhostPlaceAction::RejectOccupied);
        assert!(!commits_gameplay(action));
        assert_eq!(book, before);
        assert_eq!(pending.entries.len(), 1);
        assert_eq!(pending.entries[0].label, "player-row");
    }

    #[test]
    fn drain_empty_footprint_does_not_commit() {
        let mut book = TileOccupationBook::default();
        book.apply_site(SiteId(2), &[(IVec2::new(1, 1), 1.0)]);
        let before = book.clone();
        let mut pending = PendingConstructionQueue::default();
        pending.push(pending_row());
        let mut report = open_report();
        assert!(stamp_empty_footprint(&mut report, 0, 2));
        assert!(!report.allows_commit);
        assert!(report.errors.iter().any(|e| e == EMPTY_FOOTPRINT_ERROR));
        let action = classify_ghost_place(report.allows_commit, false);
        assert!(!commits_gameplay(action));
        assert_eq!(pending.entries.len(), 1);
        assert_eq!(book, before);
        assert!(!stamp_empty_footprint(&mut open_report(), 1, 1));
    }

    #[test]
    fn live_unplaceable_footprint_cannot_queue_commit() {
        assert!(!may_queue_commit(0, 2, true, false));
        assert!(!may_queue_commit(2, 2, true, true));
        assert!(!may_queue_commit(2, 2, false, false));
        assert!(may_queue_commit(2, 2, true, false));
        let mut pending = PendingConstructionQueue::default();
        pending.push(pending_row());
        assert_eq!(pending.entries.len(), 1);
        assert!(!pending.entries[0].approved);
    }

    #[test]
    fn push_odd_turn_swaps_the_footprint() {
        assert_eq!(oriented_footprint(2, 5, 1), Some((5, 2)));
        assert_eq!(oriented_footprint(2, 5, 2), Some((2, 5)));
        assert_eq!(oriented_footprint(0, 5, 1), None);
    }

    #[test]
    fn cont_empty_footprint_lists_no_tiles() {
        assert!(footprint_rect_tiles(4, 5, 0, 2).is_empty());
        assert!(footprint_rect_tiles(4, 5, 2, 0).is_empty());
        assert_eq!(footprint_rect_tiles(4, 5, 1, 1), vec![IVec2::new(4, 5)]);
    }

    #[test]
    fn cont_occupancy_rect_follows_the_quarter_turn() {
        let flat = oriented_rect_tiles(0, 0, 2, 1, 0);
        let turned = oriented_rect_tiles(0, 0, 2, 1, 1);
        assert_eq!(flat, vec![IVec2::new(0, 0), IVec2::new(1, 0)]);
        assert_eq!(turned, vec![IVec2::new(0, 0), IVec2::new(0, 1)]);
        assert!(oriented_rect_tiles(0, 0, 0, 2, 1).is_empty());
    }

    #[test]
    fn over_even_quarter_keeps_the_axes() {
        assert_eq!(oriented_footprint(6, 3, 4), Some((6, 3)));
        assert_eq!(
            oriented_rect_tiles(0, 0, 6, 3, 4),
            oriented_rect_tiles(0, 0, 6, 3, 0)
        );
        assert_ne!(
            oriented_rect_tiles(0, 0, 6, 3, 4),
            oriented_rect_tiles(0, 0, 6, 3, 1)
        );
    }

    fn river(x: i32, z: i32) -> bool {
        (x, z) == (3, 4)
    }

    #[test]
    fn wet_house_on_water_cannot_commit() {
        let tiles = vec![IVec2::new(3, 4)];
        let mut report = open_report();
        assert!(apply_water_footprint_reject(
            &mut report,
            Some("house"),
            &tiles,
            river
        ));
        assert!(!report.allows_commit);
        assert!(report.errors.iter().any(|e| e == WATER_FOOTPRINT_ERROR));
        assert!(!may_queue_commit(1, 1, report.allows_commit, false));
    }

    #[test]
    fn wet_port_and_oil_rig_may_occupy_water() {
        let tiles = vec![IVec2::new(3, 4), IVec2::new(4, 4)];
        let mut port = open_report();
        let mut rig = open_report();
        assert!(!apply_water_footprint_reject(
            &mut port,
            Some("sea_port"),
            &tiles,
            river
        ));
        assert!(!apply_water_footprint_reject(
            &mut rig,
            Some("oil-rig"),
            &tiles,
            river
        ));
        assert!(port.allows_commit && rig.allows_commit);
        assert!(building_may_occupy_water(Some("harbor")));
        assert!(building_may_occupy_water(Some("catalog/oil_rig")));
    }

    #[test]
    fn wet_transport_and_water_plant_are_not_water_buildings() {
        assert!(!building_may_occupy_water(Some("transport")));
        assert!(!building_may_occupy_water(Some("support")));
        assert!(!building_may_occupy_water(Some("water_plant")));
        assert!(!building_may_occupy_water(Some("airport")));
        assert!(!building_may_occupy_water(None));
        let mut report = open_report();
        assert!(land_building_blocked_on_water(
            Some("warehouse"),
            &[IVec2::new(2, 2), IVec2::new(3, 4)],
            river
        ));
        assert!(!apply_water_footprint_reject(
            &mut report,
            Some("warehouse"),
            &[IVec2::new(2, 2)],
            river
        ));
        assert!(report.allows_commit);
    }

    fn authored_entrances(cid: &str) -> crate::construction::studio_entrance::StudioEntrances {
        use crate::construction::studio_entrance::DoorLayout;
        let plan = serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [],
                "pads": [{"id": "yard", "kind": "loading", "cells": [[8, 0], [9, 0]]}],
                "reserved_open": [[1, 1], [5, 1], [9, 5]]}
        });
        let mut entrances = crate::construction::studio_entrance::StudioEntrances::default();
        entrances.0.insert(cid.into(), DoorLayout::parse(plan).unwrap());
        entrances
    }

    /// ART-ACCESS-RESERVE: authored pads join `reserved_open` into the same open-tile reservation,
    /// and the occupied mask wins on mixed tiles — the yard and court stay buildable with no floor
    /// cost, while the structural (50,50) and equipment (51,50) tiles stay occupied.
    #[test]
    fn authored_pads_and_reserved_open_reserve_only_open_tiles() {
        use crate::construction::building_catalog::{BuildingFamily, FootprintMatrix};
        use crate::construction::parametric_commit::parametric_placement_snapshot;

        const CID: &str = "art_place_pad_test";
        let entrances = authored_entrances(CID);
        let mask = FootprintMatrix { width: 3, depth: 2, cells: vec![1, 1, 0, 0, 0, 0] };
        let origin = BuildSiteTile { x: 50, z: 50 };
        let bounds = FootprintTiles { width: 3, depth: 2 };
        let placement =
            parametric_placement_snapshot(&mask, BuildingFamily::Industry, origin, 0, false, None);
        let occupied: Vec<IVec2> = placement_tiles(origin, bounds, Some(&placement));

        let access =
            resolve_site_access(Some(&entrances), Some(CID), origin, bounds, 0, false, &occupied)
                .unwrap();
        // Pad bays (8,0),(9,0) -> tile (52,50); reserved_open bay (9,5) -> tile (52,51). Both are
        // fully open, so both are reserved. The mixed bays on occupied tiles (50,50)/(51,50) drop.
        assert_eq!(access.reserved_tiles.len(), 2, "{:?}", access.reserved_tiles);
        assert!(access.reserved_tiles.contains(&IVec2::new(52, 50)), "{:?}", access.reserved_tiles);
        assert!(access.reserved_tiles.contains(&IVec2::new(52, 51)), "{:?}", access.reserved_tiles);
        assert!(occupied.iter().all(|tile| !access.reserved_tiles.contains(tile)));
    }

    /// ART-ACCESS-RESERVE: a missing or distant road is a disconnected service, not invalid
    /// authored geometry, so it never blocks placement. Only a road crossing a reserved open tile,
    /// or an authored extent that disagrees with the placed footprint, is invalid.
    #[test]
    fn disconnected_service_is_not_invalid_access_geometry() {
        use crate::construction::building_catalog::{BuildingFamily, FootprintMatrix};
        use crate::construction::parametric_commit::parametric_placement_snapshot;
        use crate::construction::studio_entrance::{DoorApproachBook, DoorLayout, StudioEntrances};
        use crate::construction::{CorridorKind, CorridorNetwork};
        use crate::infrastructure::RoadTier;

        const CID: &str = "art_place_disconnected_test";
        // A single reserved open bay (9,5) -> tile (52,51); no pads, so exactly one court tile.
        let plan = serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [], "pads": [],
                "reserved_open": [[9, 5]]}
        });
        let mut entrances = StudioEntrances::default();
        entrances.0.insert(CID.into(), DoorLayout::parse(plan).unwrap());
        let mask = FootprintMatrix { width: 3, depth: 2, cells: vec![1, 1, 0, 0, 0, 0] };
        let origin = BuildSiteTile { x: 50, z: 50 };
        let bounds = FootprintTiles { width: 3, depth: 2 };
        let placement =
            parametric_placement_snapshot(&mask, BuildingFamily::Industry, origin, 0, false, None);
        let occupied: Vec<IVec2> = placement_tiles(origin, bounds, Some(&placement));
        let access =
            resolve_site_access(Some(&entrances), Some(CID), origin, bounds, 0, false, &occupied)
                .unwrap();
        let court = IVec2::new(52, 51);
        assert_eq!(access.reserved_tiles, vec![court]);

        // No corridor, or a corridor with no roads: disconnected, not a placement error.
        assert!(access
            .conflict(&occupied, 0, Some(&DoorApproachBook::default()), None, None)
            .is_none());
        let empty = CorridorNetwork::default();
        assert!(access
            .conflict(&occupied, 0, Some(&DoorApproachBook::default()), None, Some(&empty))
            .is_none());

        // A road across a reserved open tile is invalid geometry at placement time.
        let mut road = CorridorNetwork::default();
        road.add_segment(
            CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 },
            BuildSiteTile { x: 51, z: 51 },
            BuildSiteTile { x: 53, z: 51 },
        )
        .expect("road crosses the reserved court");
        assert!(access
            .conflict(&occupied, 0, Some(&DoorApproachBook::default()), None, Some(&road))
            .is_some());

        // An authored extent that disagrees with the placed footprint is invalid, not disconnected.
        let mismatched = resolve_site_access(
            Some(&entrances),
            Some(CID),
            origin,
            FootprintTiles { width: 2, depth: 2 },
            0,
            false,
            &occupied,
        );
        assert!(mismatched.is_err());
    }

}
