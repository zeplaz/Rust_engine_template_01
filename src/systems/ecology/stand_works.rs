//! Built works clear the stand they stand on (ecology domain).
//!
//! A committed site is cleared ground (its footprint with a working apron, its staging area and
//! its access track to the road), and a built road or rail line is a cut through the trees (its
//! tiles and a shoulder). Before this the forest
//! stayed under every building and road: the off-road field walls wheeled vehicles in old and young
//! stands, so a truck could not get from a site in the woods to the road beside it, and legs to the
//! HQ, depots and the dam came out unreachable.
//!
//! Construction owns sites ([`SiteFootprint`]) and the network ([`CorridorNetwork`]); this system
//! only reads them and is a writer of the "cleared" mark on [`ChunkCellStand`] (as craters are, in
//! [`super::stand_ground`]). Clearing is idempotent and runs only when a site, the network or a
//! chunk's stand appears.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::construction::site_staging::{SiteAccessTrack, SiteStagingArea};
use crate::construction::CorridorNetwork;
use crate::strategic::SiteFootprint;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;

use super::cell_stand::{ChunkCellStand, StandKind};

/// Tiles cleared round a site's footprint (working room; laydown is the staging area).
pub const SITE_APRON_TILES: i32 = 1;

/// Bumps whenever built works clear stand cells, so the off-road field rebuilds at once instead
/// of on its periodic refresh (written by [`stand_works_clearing_system`] only).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StandClearingRevision(pub u64);

/// Exact tiles that must be clear without becoming a construction yard: a scenario's pad, or what
/// crews have felled of a marked area (`construction::land_clearing`). Ecology only reads it.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct StandClearArea {
    pub tiles: Vec<IVec2>,
}

/// Wood (t) on one 16 m tile of the densest timber: about 250 m3 per hectare at 1 t per m3 green.
pub const TIMBER_T_PER_TILE: f32 = 6.0;

/// What clearing one standing cell means for a crew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandingCell {
    /// Trees (slow to fell) rather than grass or brush.
    pub trees: bool,
    /// Usable wood (t); none in brush or a burnt stand.
    pub timber_t: f32,
}

/// The vegetation standing on cell `i`, `None` on bare or already cleared ground.
#[must_use]
pub fn standing_cell(stand: &ChunkCellStand, i: usize) -> Option<StandingCell> {
    let kind = *stand.kind.get(i)?;
    if kind == StandKind::Bare || stand.is_cleared(i) {
        return None;
    }
    let trees = kind == StandKind::Timber;
    let timber_t = if trees && !stand.is_burnt(i) {
        TIMBER_T_PER_TILE * (stand.full_cap[i] / FULL_STAND_CAP).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(StandingCell { trees, timber_t })
}

/// `full_cap` of the densest stand (the ceiling `cell_stand` rates capacities to).
const FULL_STAND_CAP: f32 = 0.95;

/// Tiles cleared either side of a road / rail line's centre tiles.
pub const LINE_SHOULDER_TILES: i32 = 1;

/// Tiles the works occupy: site footprints with their apron, line tiles with their shoulder.
#[must_use]
pub fn works_tiles<'a>(
    sites: impl IntoIterator<Item = &'a SiteFootprint>,
    pads: impl IntoIterator<Item = &'a [IVec2]>,
    lines: &[Vec<IVec2>],
) -> HashSet<IVec2> {
    let mut out = HashSet::new();
    let mut grow = |t: IVec2, r: i32| {
        for dy in -r..=r {
            for dx in -r..=r {
                out.insert(t + IVec2::new(dx, dy));
            }
        }
    };
    for fp in sites {
        for &t in &fp.tiles {
            grow(t, SITE_APRON_TILES);
        }
    }
    for pad in pads {
        for &t in pad {
            grow(t, 0);
        }
    }
    for line in lines {
        for &t in line {
            grow(t, LINE_SHOULDER_TILES);
        }
    }
    out
}

/// Centre tiles of every built line (consecutive nodes joined tile by tile).
fn line_tiles(network: &CorridorNetwork) -> Vec<Vec<IVec2>> {
    network
        .segments
        .iter()
        .map(|seg| {
            let mut tiles = Vec::new();
            for (a, b) in seg.spans() {
                for t in crate::construction::build_site_tiles_between(a, b) {
                    tiles.push(IVec2::new(t.x as i32, t.z as i32));
                }
            }
            tiles
        })
        .collect()
}

/// Clear the stand under committed sites (footprint, staging area, access track) and built lines.
#[allow(clippy::type_complexity)]
pub fn stand_works_clearing_system(
    // Depot yards have a staging area and track but no footprint.
    sites: Query<(
        Option<&SiteFootprint>,
        Option<&SiteStagingArea>,
        Option<&SiteAccessTrack>,
        Option<&StandClearArea>,
    )>,
    changed_sites: Query<
        (),
        Or<(
            Added<SiteFootprint>,
            Changed<SiteStagingArea>,
            Changed<SiteAccessTrack>,
            Added<StandClearArea>,
            Changed<StandClearArea>,
        )>,
    >,
    network: Option<Res<CorridorNetwork>>,
    mut seen_revision: Local<Option<u64>>,
    mut q: Query<(&Chunk, &ChunkCellMatrix, &mut ChunkCellStand)>,
    mut cleared: ResMut<StandClearingRevision>,
) {
    let revision = network.as_deref().map_or(0, |n| n.revision);
    let works_changed = !changed_sites.is_empty() || *seen_revision != Some(revision);
    // New chunk stands are cleared too (reading `is_added` through `Mut` marks nothing changed).
    if !works_changed && !q.iter_mut().any(|(_, _, s)| s.is_added()) {
        return;
    }
    *seen_revision = Some(revision);
    let mut lines = network.as_deref().map(line_tiles).unwrap_or_default();
    // Access tracks are cleared like a line (with a shoulder).
    lines.extend(sites.iter().filter_map(|(_, _, t, _)| t.map(|t| t.tiles.clone())));
    let tiles = works_tiles(
        sites.iter().filter_map(|(fp, _, _, _)| fp),
        sites.iter().flat_map(|(_, a, _, clear)| {
            a.map(|a| a.tiles.as_slice())
                .into_iter()
                .chain(clear.map(|c| c.tiles.as_slice()))
        }),
        &lines,
    );
    if tiles.is_empty() {
        return;
    }
    let mut any = false;
    for (chunk, matrix, mut stand) in &mut q {
        if !works_changed && !stand.is_added() {
            continue;
        }
        let (sx, sy) = (matrix.size.x as i32, matrix.size.y as i32);
        if sx <= 0 || sy <= 0 || stand.kind.len() != (sx * sy) as usize {
            continue;
        }
        let origin = IVec2::new(chunk.coord.x * sx, chunk.coord.y * sy);
        let inside = |t: &IVec2| t.x >= origin.x && t.y >= origin.y && t.x < origin.x + sx && t.y < origin.y + sy;
        // Only touch the stand (change detection) when a tile here is still standing.
        let hits: Vec<usize> = tiles
            .iter()
            .filter(|t| inside(t))
            .map(|t| ((t.y - origin.y) * sx + (t.x - origin.x)) as usize)
            .filter(|&i| !stand.is_cleared(i))
            .collect();
        any |= !hits.is_empty();
        for i in hits {
            stand.clear_cell(i);
        }
    }
    if any {
        cleared.0 = cleared.0.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::LayerType;

    #[test]
    fn works_cover_footprint_apron_and_line_shoulder() {
        let fp = SiteFootprint { tiles: vec![IVec2::new(10, 10)], layer: LayerType::Surface };
        let pad = [IVec2::new(20, 20)];
        let tiles = works_tiles([&fp], [&pad[..]], &[vec![IVec2::new(40, 5), IVec2::new(41, 5)]]);
        assert!(tiles.contains(&IVec2::new(11, 11)), "apron reaches one tile out");
        assert!(!tiles.contains(&IVec2::new(12, 10)));
        assert!(tiles.contains(&IVec2::new(20, 20)) && !tiles.contains(&IVec2::new(21, 20)), "pad exactly");
        assert!(tiles.contains(&IVec2::new(40, 6)) && tiles.contains(&IVec2::new(41, 4)), "line shoulder");
        assert!(!tiles.contains(&IVec2::new(40, 7)));
    }

    #[test]
    fn cleared_cells_stop_walling_trucks_at_once() {
        use super::super::cell_stand::{CELL_NONE, CELL_OLD, CELL_WATER};
        let mut stand = ChunkCellStand::new(3);
        stand.kind = vec![StandKind::Timber; 3];
        stand.render = vec![CELL_OLD, CELL_OLD, CELL_WATER].into();
        let drawn = stand.render_rev;
        stand.clear_cell(0);
        stand.clear_cell(2);
        assert_eq!(&stand.render[..], &[CELL_NONE, CELL_OLD, CELL_WATER]);
        assert_ne!(stand.render_rev, drawn);
        // A load finds the mark already in the save over codes drawn before it.
        stand.render = vec![CELL_OLD; 3].into();
        stand.clear_cell(0);
        assert_eq!(stand.render[0], CELL_NONE);
    }

    #[test]
    fn dedicated_clear_area_is_exact_and_idempotent() {
        let area = StandClearArea {
            tiles: vec![IVec2::new(4, 5), IVec2::new(5, 5)],
        };
        let once = works_tiles([], [&area.tiles[..]], &[]);
        let twice = works_tiles([], [&area.tiles[..], &area.tiles[..]], &[]);
        assert_eq!(once, HashSet::from([IVec2::new(4, 5), IVec2::new(5, 5)]));
        assert_eq!(once, twice);
        assert!(!once.contains(&IVec2::new(3, 5)));
    }
}
