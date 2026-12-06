//! Site staging areas and access tracks (construction domain).
//!
//! Every committed site gets a **staging area**: a laydown pad beside its footprint where trucks
//! unload and materials wait, on dry ground, on the side that faces the road network (or, with no
//! roads yet, the side with the most usable ground). When a road runs near a site — built before or
//! after it — the site gets an **access track**: the tiles from its staging area to the nearest road
//! node. Ecology clears the stand on footprint, staging area and track
//! ([`crate::systems::ecology`] `stand_works`), so a site in the woods is reachable; logistics pulls
//! trucks up at the staging area.
//!
//! Sole writer of [`SiteStagingArea`] and [`SiteAccessTrack`].

use bevy::prelude::*;

use super::corridor_network::{CorridorKind, CorridorNetwork};
use crate::strategic::SiteFootprint;
use crate::systems::water::WaterTileProbe;

/// Depth of a staging pad out from the footprint edge (tiles), before scaling with the site.
const STAGING_MIN_DEPTH: i32 = 3;
const STAGING_MAX_DEPTH: i32 = 6;
/// Pad length along the footprint side (tiles).
const STAGING_MIN_LEN: i32 = 3;
const STAGING_MAX_LEN: i32 = 10;
/// A road node this close (tiles, from the pad centre) gets an access track to the pad.
pub const ACCESS_TRACK_MAX_TILES: f32 = 24.0;

/// Laydown pad beside a site (tile coords) and its centre (tile units, cell centres).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SiteStagingArea {
    pub tiles: Vec<IVec2>,
    pub centre: Vec2,
}

/// Tiles of the cleared track from a site's staging area to the nearest road node (empty when no
/// road is in reach). `network_revision` is the [`CorridorNetwork`] revision it was derived from.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct SiteAccessTrack {
    pub tiles: Vec<IVec2>,
    pub network_revision: u64,
}

/// Candidate pads on the four sides of a footprint's bounding box: `(tiles, centre)`.
#[must_use]
pub fn staging_candidates(footprint: &[IVec2]) -> Vec<(Vec<IVec2>, Vec2)> {
    if footprint.is_empty() {
        return Vec::new();
    }
    let (mut lo, mut hi) = (footprint[0], footprint[0]);
    for t in footprint {
        lo = lo.min(*t);
        hi = hi.max(*t);
    }
    let size = hi - lo + IVec2::ONE;
    let area = size.x * size.y;
    let depth = (STAGING_MIN_DEPTH + area / 64).clamp(STAGING_MIN_DEPTH, STAGING_MAX_DEPTH);
    let mid = |a: i32, b: i32| (a + b) / 2;
    let pad = |x0: i32, z0: i32, w: i32, d: i32| -> (Vec<IVec2>, Vec2) {
        let tiles: Vec<IVec2> = (z0..z0 + d).flat_map(|z| (x0..x0 + w).map(move |x| IVec2::new(x, z))).collect();
        let centre = Vec2::new(x0 as f32 + w as f32 * 0.5, z0 as f32 + d as f32 * 0.5);
        (tiles, centre)
    };
    let len_x = size.x.clamp(STAGING_MIN_LEN, STAGING_MAX_LEN);
    let len_z = size.y.clamp(STAGING_MIN_LEN, STAGING_MAX_LEN);
    let cx = mid(lo.x, hi.x) - len_x / 2;
    let cz = mid(lo.y, hi.y) - len_z / 2;
    vec![
        pad(cx, lo.y - depth, len_x, depth), // -z side
        pad(cx, hi.y + 1, len_x, depth),     // +z side
        pad(lo.x - depth, cz, depth, len_z), // -x side
        pad(hi.x + 1, cz, depth, len_z),     // +x side
    ]
}

/// Pick the pad: fewest unusable tiles (water / off-map), then nearest `toward` (a road node), then
/// the first side. `None` when every candidate is mostly unusable.
#[must_use]
pub fn choose_staging_area(
    footprint: &[IVec2],
    toward: Option<Vec2>,
    unusable: impl Fn(IVec2) -> bool,
) -> Option<SiteStagingArea> {
    staging_candidates(footprint)
        .into_iter()
        .map(|(tiles, centre)| {
            let bad = tiles.iter().filter(|t| unusable(**t)).count();
            (bad, tiles, centre)
        })
        .filter(|(bad, tiles, _)| *bad * 2 < tiles.len())
        .min_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| {
                let d = |c: Vec2| toward.map_or(0.0, |t| c.distance_squared(t));
                d(a.2).total_cmp(&d(b.2))
            })
        })
        .map(|(_, tiles, centre)| SiteStagingArea { tiles, centre })
}

/// Road node tiles (centres) of the built network.
fn road_nodes(network: &CorridorNetwork) -> impl Iterator<Item = Vec2> + '_ {
    network
        .segments
        .iter()
        .filter(|s| matches!(s.kind, CorridorKind::Road { .. }))
        .flat_map(|s| s.nodes.iter().map(|n| Vec2::new(n.x as f32 + 0.5, n.z as f32 + 0.5)))
}

/// Nearest road node to `p` (tile units).
#[must_use]
pub fn nearest_road_node(network: &CorridorNetwork, p: Vec2) -> Option<Vec2> {
    road_nodes(network).min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
}

/// Tiles of a straight track from `from` to `to` (tile units), one per tile crossed.
#[must_use]
pub fn track_tiles(from: Vec2, to: Vec2) -> Vec<IVec2> {
    let n = (from.distance(to) * 2.0).ceil().max(1.0) as usize;
    let mut out: Vec<IVec2> = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let t = (from + (to - from) * (k as f32 / n as f32)).floor().as_ivec2();
        if out.last() != Some(&t) {
            out.push(t);
        }
    }
    out
}

/// Give each committed site its staging area (once, when the water data can say where is dry).
pub fn attach_site_staging_area_system(
    mut commands: Commands,
    sites: Query<(Entity, &SiteFootprint), Without<SiteStagingArea>>,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
) {
    if sites.is_empty() || !water.ready() {
        return;
    }
    for (e, fp) in &sites {
        let centre = fp.tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2()) / fp.tiles.len().max(1) as f32;
        let toward = network.as_deref().and_then(|n| nearest_road_node(n, centre));
        let unusable = |t: IVec2| t.x < 0 || t.y < 0 || water.is_water(t.x, t.y);
        if let Some(area) = choose_staging_area(&fp.tiles, toward, unusable) {
            commands.entity(e).try_insert((area, SiteAccessTrack::default()));
        }
    }
}

/// Cut / re-cut access tracks when roads change or a site gets its staging area.
pub fn link_staging_to_roads_system(
    network: Option<Res<CorridorNetwork>>,
    mut sites: Query<(&SiteStagingArea, &mut SiteAccessTrack)>,
) {
    let Some(network) = network.as_deref() else {
        return;
    };
    for (area, mut track) in &mut sites {
        if track.network_revision == network.revision && (network.revision != 0 || !track.tiles.is_empty()) {
            continue;
        }
        let tiles = nearest_road_node(network, area.centre)
            .filter(|node| node.distance(area.centre) <= ACCESS_TRACK_MAX_TILES)
            .map(|node| track_tiles(area.centre, node))
            .unwrap_or_default();
        if track.tiles != tiles || track.network_revision != network.revision {
            *track = SiteAccessTrack { tiles, network_revision: network.revision };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: i32, z0: i32, w: i32, d: i32) -> Vec<IVec2> {
        (z0..z0 + d).flat_map(|z| (x0..x0 + w).map(move |x| IVec2::new(x, z))).collect()
    }

    #[test]
    fn pad_faces_the_road_and_sits_outside_the_footprint() {
        let fp = rect(10, 10, 4, 4);
        let area = choose_staging_area(&fp, Some(Vec2::new(30.0, 12.0)), |_| false).expect("pad");
        assert!(area.tiles.iter().all(|t| !fp.contains(t)));
        assert!(area.tiles.iter().all(|t| t.x >= 14), "east side, toward the road: {:?}", area.centre);
    }

    #[test]
    fn dam_pad_goes_on_a_bank_not_into_the_river() {
        // Dam spans x 0..20 at z 10..12; river runs along z (x 4..16 wet everywhere).
        let fp = rect(0, 10, 20, 3);
        let wet = |t: IVec2| (4..16).contains(&t.x);
        let area = choose_staging_area(&fp, Some(Vec2::new(-30.0, 11.0)), wet).expect("pad");
        assert!(area.tiles.iter().all(|t| !wet(*t)), "pad on dry bank: {:?}", area.centre);
        assert!(area.centre.x < 0.0, "west bank, toward the road");
    }

    #[test]
    fn track_joins_pad_to_road_node_tile_by_tile() {
        let tiles = track_tiles(Vec2::new(2.5, 2.5), Vec2::new(8.5, 2.5));
        assert_eq!(tiles.first(), Some(&IVec2::new(2, 2)));
        assert_eq!(tiles.last(), Some(&IVec2::new(8, 2)));
        assert_eq!(tiles.len(), 7);
    }
}
