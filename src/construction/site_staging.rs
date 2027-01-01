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
use super::driveway::{access_path_clear, DRIVEWAY_TIER};
use super::studio_entrance::{AccessPadKind, AccessService, PlacedAccess, SiteEntrances};
use crate::strategic::SiteFootprint;
use crate::systems::water::WaterTileProbe;

/// Depth of a staging pad out from the footprint edge (tiles), before scaling with the site.
const STAGING_MIN_DEPTH: i32 = 3;
/// Up to this footprint (tiles) a site gets a pad of [`STAGING_SMALL`] tiles at least, so its yard is
/// not bigger than the building.
const STAGING_SMALL_AREA: i32 = 12;
const STAGING_SMALL: i32 = 2;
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
    /// Authored continuous approach from the road junction to the unload point, in tiles.
    pub waypoints: Vec<Vec2>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredServicePath {
    pub facing: Vec2,
    pub waypoints: Vec<Vec2>,
    pub pad_tiles: Vec<IVec2>,
}

/// Resolve vehicle routes to a loading pad or a door approach. A parking pad alone cannot
/// unload material; bay occupancy remains with the existing depot simulation.
pub(super) fn authored_service_paths(access: &PlacedAccess) -> Vec<AuthoredServicePath> {
    let mut paths = Vec::new();
    let mut ties: Vec<_> = access.ties.iter().filter(|tie| tie.service == AccessService::Vehicle).collect();
    ties.sort_unstable_by(|a, b| (!a.primary, &a.id).cmp(&(!b.primary, &b.id)));
    for tie in ties {
        let mut routes: Vec<_> = access.routes.iter().filter(|route| route.tie_id == tie.id).collect();
        routes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        for route in routes {
            let from = tie.road_endpoint(access);
            let mut waypoints = vec![from, tie.point + tie.facing * 0.125];
            waypoints.extend(&route.cells);
            let mut pad_tiles = Vec::new();
            if let Some(pad) = access.pads.iter().find(|pad| pad.id == route.target_id) {
                if pad.kind != AccessPadKind::Loading {
                    continue;
                }
                let Some(&last) = route.cells.last() else { continue };
                // The reader guarantees a cardinal bay edge from the final route cell to the pad.
                let Some(&unload) = pad.cells.iter().filter(|cell| last.distance(**cell) == 0.25)
                    .min_by(|a, b| a.y.total_cmp(&b.y).then_with(|| a.x.total_cmp(&b.x))) else { continue };
                waypoints.push(unload);
                pad_tiles.extend(pad.cells.iter().map(|p| p.floor().as_ivec2()));
            } else if !access.doors.iter().any(|door| door.id == route.target_id) {
                continue;
            }
            waypoints.dedup();
            pad_tiles.sort_unstable_by_key(|p| (p.y, p.x));
            pad_tiles.dedup();
            paths.push(AuthoredServicePath { facing: tie.facing, waypoints, pad_tiles });
        }
    }
    paths
}

pub(super) fn service_path_usable(
    path: &AuthoredServicePath,
    blocked: impl Fn(IVec2) -> bool,
    ground: impl Fn(Vec2) -> f32,
) -> bool {
    use super::corridor_tool::{mode_spec, CorridorToolKind};
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let max_grade = mode_spec(CorridorToolKind::Road(DRIVEWAY_TIER)).max_grade;
    !path.pad_tiles.iter().copied().any(&blocked)
        && access_path_clear(&path.waypoints, blocked)
        && path.waypoints.windows(2).all(|w| {
            (ground(w[0]) - ground(w[1])).abs() <= max_grade * w[0].distance(w[1]) * TILE_METRES_GAMEPLAY
        })
}

/// A depot's truck yard: the paved lot trucks park and queue in (tile units). Rows of bays run
/// along x, one row per tile row, nose and tail along z; the strip between rows is the aisle.
/// Written with the yard's [`SiteStagingArea`]; drawn by the voxel view, filled by the truck
/// presentation.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct DepotYard {
    /// Yard box `[lo, hi]` (tile units, tile edges).
    pub lo: Vec2,
    pub hi: Vec2,
    /// Bay centres, front row first, left to right.
    pub bays: Vec<Vec2>,
    /// Storage strip `[lo, hi]` (tile units): the back tile row, where the depot's stock stands.
    pub store_lo: Vec2,
    pub store_hi: Vec2,
}

/// Bay width and length (tile units): 6 m × 11 m at 16 m a tile.
pub const YARD_BAY_W: f32 = 0.375;
pub const YARD_BAY_L: f32 = 0.6875;

impl DepotYard {
    /// Trucks the yard parks: one per bay.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.bays.len()
    }

    /// Whether `p` (tile units) is on the yard (with `slack` tiles round it).
    #[must_use]
    pub fn contains(&self, p: Vec2, slack: f32) -> bool {
        p.cmpge(self.lo - Vec2::splat(slack)).all() && p.cmple(self.hi + Vec2::splat(slack)).all()
    }

    /// Lay bays out over a yard pad's tiles.
    #[must_use]
    pub fn over(tiles: &[IVec2]) -> Option<Self> {
        let first = *tiles.first()?;
        let (mut lo, mut hi) = (first, first);
        for t in tiles {
            lo = lo.min(*t);
            hi = hi.max(*t);
        }
        let (lo, hi) = (lo.as_vec2(), (hi + IVec2::ONE).as_vec2());
        let per_row = ((hi.x - lo.x) / YARD_BAY_W).floor() as usize;
        let margin = (hi.x - lo.x - per_row as f32 * YARD_BAY_W) * 0.5;
        // Back tile row (high z) is storage when the yard has more than one row.
        let store_lo = if hi.y - lo.y > 1.0 { Vec2::new(lo.x, hi.y - 1.0) } else { hi };
        let mut bays = Vec::new();
        let mut z = lo.y + 0.5;
        while z < store_lo.y.min(hi.y) {
            for k in 0..per_row {
                bays.push(Vec2::new(lo.x + margin + (k as f32 + 0.5) * YARD_BAY_W, z));
            }
            z += 1.0;
        }
        Some(Self { lo, hi, bays, store_lo, store_hi: hi })
    }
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
    let small = area <= STAGING_SMALL_AREA;
    let min_len = if small { STAGING_SMALL } else { STAGING_MIN_LEN };
    let depth = if small { STAGING_SMALL } else { (STAGING_MIN_DEPTH + area / 64).min(STAGING_MAX_DEPTH) };
    let mid = |a: i32, b: i32| (a + b) / 2;
    let pad = |x0: i32, z0: i32, w: i32, d: i32| -> (Vec<IVec2>, Vec2) {
        let tiles: Vec<IVec2> = (z0..z0 + d).flat_map(|z| (x0..x0 + w).map(move |x| IVec2::new(x, z))).collect();
        let centre = Vec2::new(x0 as f32 + w as f32 * 0.5, z0 as f32 + d as f32 * 0.5);
        (tiles, centre)
    };
    let len_x = size.x.clamp(min_len, STAGING_MAX_LEN);
    let len_z = size.y.clamp(min_len, STAGING_MAX_LEN);
    let cx = mid(lo.x, hi.x) - len_x / 2;
    let cz = mid(lo.y, hi.y) - len_z / 2;
    vec![
        pad(cx, lo.y - depth, len_x, depth), // -z side
        pad(cx, hi.y + 1, len_x, depth),     // +z side
        pad(lo.x - depth, cz, depth, len_z), // -x side
        pad(hi.x + 1, cz, depth, len_z),     // +x side
    ]
}

/// The pads beside a footprint pushed along it, so that they end level with it and leave a road in
/// front of or behind it free: `(tiles, centre of the side they lie on)`.
fn slid_candidates(footprint: &[IVec2]) -> Vec<(Vec<IVec2>, Vec2)> {
    let Some(&first) = footprint.first() else { return Vec::new() };
    let (lo, hi) = footprint.iter().fold((first, first), |(lo, hi), t| (lo.min(*t), hi.max(*t)));
    let mut out = Vec::new();
    for (k, (tiles, centre)) in staging_candidates(footprint).into_iter().enumerate() {
        // The first two lie along x, the others along z.
        let axis = if k < 2 { IVec2::X } else { IVec2::Y };
        let (from, to) = (tiles[0], tiles[tiles.len() - 1]);
        for by in [lo - from, hi - to] {
            if by * axis != IVec2::ZERO {
                out.push((tiles.iter().map(|t| *t + by * axis).collect(), centre));
            }
        }
    }
    out
}

/// Pick the pad: fewest unusable tiles (water / off-map), then nearest `toward` (a road node), then
/// the first side; one pushed along its side only where that frees it. `None` when every candidate is mostly unusable.
#[must_use]
pub fn choose_staging_area(
    footprint: &[IVec2],
    toward: Option<Vec2>,
    unusable: impl Fn(IVec2) -> bool,
) -> Option<SiteStagingArea> {
    staging_candidates(footprint)
        .into_iter()
        .chain(slid_candidates(footprint))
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
        .map(|(_, tiles, _)| {
            let centre = tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2() + 0.5) / tiles.len() as f32;
            SiteStagingArea { tiles, centre }
        })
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
    sites: Query<(Entity, &SiteFootprint, Option<&SiteEntrances>), Without<SiteStagingArea>>,
    (footprints, pads): (Query<&SiteFootprint>, Query<&SiteStagingArea>),
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
) {
    if sites.is_empty() || !water.ready() {
        return;
    }
    let roads = network.as_deref().map(road_tiles).unwrap_or_default();
    // Ground of buildings and pads. Only worked out when a site needs a pad.
    let mut taken: Option<std::collections::HashSet<IVec2>> = None;
    for (e, fp, entrances) in &sites {
        if entrances.and_then(SiteEntrances::authored_access).is_some() {
            continue;
        }
        let centre = fp.tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2()) / fp.tiles.len().max(1) as f32;
        let toward = network.as_deref().and_then(|n| nearest_road_node(n, centre));
        let unusable = |t: IVec2| t.x < 0 || t.y < 0 || roads.contains(&t) || water.is_water(t.x, t.y);
        let taken = taken.get_or_insert_with(|| {
            let built = footprints.iter().flat_map(|f| &f.tiles);
            built.chain(pads.iter().flat_map(|p| &p.tiles)).copied().collect()
        });
        // Hemmed in on every side, a shared pad is better than none.
        let area = choose_staging_area(&fp.tiles, toward, |t| unusable(t) || taken.contains(&t))
            .or_else(|| choose_staging_area(&fp.tiles, toward, unusable));
        if let Some(area) = area {
            taken.extend(area.tiles.iter().copied());
            commands.entity(e).try_insert((area, SiteAccessTrack::default()));
        }
    }
}

/// Half-width (tiles) of the clear ring kept round a depot point: its yard starts beyond it, so the
/// roads that leave the depot's junction stay out of the yard.
const DEPOT_RING_TILES: i32 = 2;

/// Tiles under the built roads (straight between nodes).
pub(crate) fn road_tiles(network: &CorridorNetwork) -> std::collections::HashSet<IVec2> {
    let mut out = std::collections::HashSet::new();
    for s in network.segments.iter().filter(|s| matches!(s.kind, CorridorKind::Road { .. })) {
        for w in s.nodes.windows(2) {
            let c = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
            out.extend(track_tiles(c(w[0]), c(w[1])));
        }
    }
    out
}

/// Whether a road runs over the yard box `[lo, hi]` (tile edges). Its own driveway does not
/// count: a road that ends inside the box and touches only the box's edge tiles is the way in, not
/// a road under the lot. Any other road on a yard tile does (the yard re-sites off it).
#[must_use]
pub fn road_over_yard(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> bool {
    let (lo_t, hi_t) = (lo.as_ivec2(), hi.as_ivec2() - IVec2::ONE);
    let inside = |t: IVec2| t.cmpge(lo_t).all() && t.cmple(hi_t).all();
    let edge = |t: IVec2| t.x == lo_t.x || t.x == hi_t.x || t.y == lo_t.y || t.y == hi_t.y;
    let c = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let node = |t: crate::strategic::BuildSiteTile| IVec2::new(t.x as i32, t.z as i32);
    let roads = || network.segments.iter().filter(|s| matches!(s.kind, CorridorKind::Road { .. }));
    // Road stretches meeting at each node (every node of every stretch counts once per stretch).
    let mut degree: std::collections::HashMap<IVec2, u32> = std::collections::HashMap::new();
    for s in roads() {
        for (i, n) in s.nodes.iter().enumerate() {
            *degree.entry(node(*n)).or_default() += if i == 0 || i + 1 == s.nodes.len() { 1 } else { 2 };
        }
    }
    for s in roads() {
        let tiles: Vec<IVec2> = s
            .nodes
            .windows(2)
            .flat_map(|w| track_tiles(c(w[0]), c(w[1])))
            .filter(|t| inside(*t))
            .collect();
        if tiles.is_empty() {
            continue;
        }
        // A driveway ends inside the yard and nothing else meets it there (a dead end); a road
        // that goes on from that node (re-routed through the driveway) is over the yard.
        let dead_end_inside = [s.nodes.first(), s.nodes.last()].into_iter().flatten().any(|n| {
            inside(node(*n)) && degree.get(&node(*n)).copied().unwrap_or(0) == 1
        });
        if !(dead_end_inside && tiles.iter().all(|t| edge(*t))) {
            return true;
        }
    }
    false
}

/// Road tiles plus a one-tile verge round them: no yard or lot tile goes there.
#[must_use]
pub fn road_and_verge_tiles(network: Option<&CorridorNetwork>) -> std::collections::HashSet<IVec2> {
    network
        .map(road_tiles)
        .unwrap_or_default()
        .into_iter()
        .flat_map(|t| (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| t + IVec2::new(dx, dz))))
        .collect()
}

/// The truck yard of a depot at `depot` (tile): a pad beside it, outside a clear ring round the
/// depot point, on the side with fewest road / water / off-map tiles. Trucks park and queue
/// there instead of on the junction the depot's roads start from.
#[must_use]
pub fn choose_depot_yard(depot: IVec2, unusable: impl Fn(IVec2) -> bool) -> Option<SiteStagingArea> {
    // A yard is fully clear of roads, verges and water (a staging pad may straddle a few bad
    // tiles; a parking lot under a road is the mess trucks drove over). Nearest ring first, then
    // further out when roads have filled the ground beside the depot.
    choose_level_depot_yard(depot, unusable, |_| 0.0)
}

/// Height difference (m) inside a yard and its one-tile surround: what levelling it has to hide.
#[must_use]
pub fn yard_relief_m(tiles: &[IVec2], ground: impl Fn(IVec2) -> Option<f32>) -> f32 {
    let (lo, hi) = tiles
        .iter()
        .flat_map(|t| (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| *t + IVec2::new(dx, dz))))
        .filter_map(ground)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), h| (lo.min(h), hi.max(h)));
    (hi - lo).max(0.0)
}

/// Ground this level (m, [`yard_relief_m`]) needs no visible bank; the next step still reads as a
/// gentle slope. Steeper ground is taken only when nothing better is near.
pub const YARD_RELIEF_BANDS_M: [f32; 2] = [1.5, 3.0];
/// Steps (of 2 tiles) a yard may be slid away from its depot to find clear, level ground.
const YARD_SLIDE_STEPS: i32 = 5;

/// [`choose_depot_yard`] that tries every side and distance before anything is built and takes the
/// nearest spot on level ground, else the least uneven one. `relief(tiles)` = metres.
#[must_use]
pub fn choose_level_depot_yard(
    depot: IVec2,
    unusable: impl Fn(IVec2) -> bool,
    relief: impl Fn(&[IVec2]) -> f32,
) -> Option<SiteStagingArea> {
    ranked_depot_yards(depot, unusable, relief).into_iter().next().map(|(_, area)| area)
}

/// Sides of a depot whose best yard is tried for a way in (each try is a whole route search).
const YARD_WAY_IN_CANDIDATES: usize = 4;

/// [`choose_level_depot_yard`], but the best yard of each side is asked `joins` in rank order and
/// the first that can get a way in wins. With none, the best yard as before.
#[must_use]
pub fn choose_joined_depot_yard(
    depot: IVec2,
    unusable: impl Fn(IVec2) -> bool,
    relief: impl Fn(&[IVec2]) -> f32,
    joins: impl Fn(&SiteStagingArea) -> bool,
) -> Option<SiteStagingArea> {
    let ranked = ranked_depot_yards(depot, unusable, relief);
    let mut tried = Vec::new();
    for (side, area) in &ranked {
        if tried.len() < YARD_WAY_IN_CANDIDATES && !tried.contains(side) {
            tried.push(*side);
            if joins(area) {
                return Some(area.clone());
            }
        }
    }
    ranked.into_iter().next().map(|(_, area)| area)
}

/// Whether the driveway request for the yard `[lo, hi]` would find a way: the route search and
/// checks of the link book, run on a throwaway request.
#[must_use]
fn driveway_can_be_laid(
    lo: Vec2,
    hi: Vec2,
    network: &CorridorNetwork,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    map_tiles: UVec2,
) -> bool {
    use super::corridor_link::{attempt_link_commit, enqueue_driveway, CorridorLinkBook, LinkKind};
    let Some((from, to)) = yard_way_in(lo, hi, network) else {
        return false;
    };
    let mut book = CorridorLinkBook::default();
    let kind = LinkKind::Road(crate::infrastructure::RoadTier::Gravel);
    enqueue_driveway(&mut book, 0, 0, (lo, hi), kind, from, to, Vec::new());
    let Some(intent) = book.intents.first_mut() else {
        return false;
    };
    let mut queue = super::ConstructionPlanQueue::default();
    attempt_link_commit(intent, network, &mut queue, ground_m, water_m, map_tiles);
    intent.gaps.is_empty()
}

/// Every yard a depot could take, best first, each with the side of the depot it is on.
fn ranked_depot_yards(
    depot: IVec2,
    unusable: impl Fn(IVec2) -> bool,
    relief: impl Fn(&[IVec2]) -> f32,
) -> Vec<(usize, SiteStagingArea)> {
    let at = depot.as_vec2() + Vec2::splat(0.5);
    let r = DEPOT_RING_TILES;
    let ring: Vec<IVec2> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| depot + IVec2::new(dx, dz))).collect();
    let near = staging_candidates(&ring);
    let mut ranked: Vec<((usize, f32, i32, f32), usize, SiteStagingArea)> = Vec::new();
    for k in 0..=YARD_SLIDE_STEPS {
        for (side, (tiles, centre)) in near.iter().enumerate() {
            // Same yard, slid `2k` tiles further out on its side of the depot.
            let away = *centre - at;
            let step = if away.x.abs() >= away.y.abs() {
                IVec2::new(away.x.signum() as i32, 0)
            } else {
                IVec2::new(0, away.y.signum() as i32)
            } * (2 * k);
            let tiles: Vec<IVec2> = tiles.iter().map(|t| *t + step).collect();
            if tiles.iter().any(|t| unusable(*t)) {
                continue;
            }
            let centre = *centre + step.as_vec2();
            let uneven = relief(&tiles);
            let band = YARD_RELIEF_BANDS_M.iter().position(|m| uneven <= *m).unwrap_or(YARD_RELIEF_BANDS_M.len());
            let worst = if band == YARD_RELIEF_BANDS_M.len() { uneven } else { 0.0 };
            let key = (band, worst, k, centre.distance_squared(at));
            ranked.push((key, side, SiteStagingArea { tiles, centre }));
        }
    }
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    ranked.into_iter().map(|(_, side, area)| (side, area)).collect()
}

/// Live terrain heights (read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct GroundHeights<'w> {
    params: Option<Res<'w, crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
    dense: Option<Res<'w, crate::terrain::generation::WorldGenDenseTerrainCache>>,
}

impl GroundHeights<'_> {
    /// Whether heights can be read.
    #[must_use]
    pub fn live(&self) -> bool {
        self.params.is_some() && self.dense.as_ref().is_some_and(|d| !d.elevation.is_empty())
    }

    /// Tiles of the map, each way.
    #[must_use]
    pub fn size(&self) -> UVec2 {
        self.dense.as_ref().map_or(UVec2::ZERO, |d| UVec2::new(d.width, d.height))
    }

    /// Ground height (m) of a tile.
    #[must_use]
    pub fn at(&self, t: IVec2) -> Option<f32> {
        let (params, dense) = (self.params.as_deref()?, self.dense.as_deref()?);
        let (w, h) = (dense.width as i32, dense.height as i32);
        let inside = t.x >= 0 && t.y >= 0 && t.x < w && t.y < h;
        inside.then(|| dense.elevation.get((t.y * w + t.x) as usize).map(|e| e * params.elevation_range_m))?
    }

    /// What a road route is checked on: the height (m) at any point, and the map size (tiles).
    #[must_use]
    fn route_ground(&self) -> Option<(impl Fn(Vec2) -> f32 + '_, UVec2)> {
        let params = self.params.as_deref()?;
        let dense = self.dense.as_deref().filter(|d| !d.elevation.is_empty())?;
        let height = move |p: Vec2| {
            super::terrain_conform::sample_height_norm(p.x, p.y, params, Some(dense)) * params.elevation_range_m
        };
        Some((height, UVec2::new(params.width, params.height)))
    }
}

/// Driveway ends for a yard `[lo, hi]`: from the middle tile of the yard side that faces the
/// nearest road, straight out to the road point nearest that tile — a drawn driveway into the lot
/// (from the nearest corner it was a one-tile diagonal stub nobody could see).
#[must_use]
pub fn yard_way_in(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> Option<(Vec2, Vec2)> {
    let (_, road) = super::driveway::driveway_alternatives(lo, hi, network, 1).into_iter().next()?;
    let edge = road.clamp(lo, hi);
    let out = road - edge;
    let mid = (lo + hi) * 0.5;
    let inside = if out.x.abs() >= out.y.abs() {
        let x = if out.x >= 0.0 { hi.x - 0.5 } else { lo.x + 0.5 };
        Vec2::new(x, mid.y)
    } else {
        let y = if out.y >= 0.0 { hi.y - 0.5 } else { lo.y + 0.5 };
        Vec2::new(mid.x, y)
    };
    let from = inside.floor() + Vec2::splat(0.5);
    let (reach, to) = super::driveway::nearest_road_points(from, from, network).into_iter().next()?;
    // Square out of the yard when a road lies that way at about the same distance: a gate that
    // meets the road at a slant looks like a mistake and is harder to turn into.
    let square = if inside.x == mid.x { Vec2::new(0.0, out.y.signum()) } else { Vec2::new(out.x.signum(), 0.0) };
    let to = (1..=(reach * 1.5).ceil() as i32)
        .map(|k| from + square * k as f32)
        .find(|p| super::driveway::nearest_road_points(*p, *p, network).first().is_some_and(|(d, _)| *d < 0.5))
        .filter(|_| reach > 0.5)
        .unwrap_or(to);
    Some((from, (to.floor() + Vec2::splat(0.5))))
}

/// Driveway key of a depot yard or truck lot in the link book (building driveways key by site id;
/// the top bit keeps yards apart from them).
#[must_use]
pub fn depot_yard_link_key(depot: Entity) -> u64 {
    depot.to_bits() | 1 << 63
}

/// Whether a driveway key is one of [`depot_yard_link_key`]: an entity, so no use in another session.
#[must_use]
pub fn is_depot_yard_link_key(key: u64) -> bool {
    key >> 63 == 1
}

/// Sim steps the roads must stand unchanged before a depot's first yard is laid beside them.
const YARD_ROADS_SETTLE_STEPS: u64 = 20;
/// Sim steps a depot waits for its first road before the yard is laid without one.
const YARD_ROAD_WAIT_STEPS: u64 = 60;
/// A road node this near a depot (tiles) is its road.
const DEPOT_ROAD_NEAR_TILES: f32 = 6.0;

/// Steps seen by [`attach_depot_yard_system`]: when it first could lay a yard, and when the roads
/// last changed.
#[derive(Default)]
pub struct YardWait {
    since: Option<u64>,
    roads_at: u64,
}

/// Whether a depot's first yard can be laid now. Roads come first: a yard laid before the base's
/// first road was drawn sat in that road's way, and moved across the base with every truck.
#[must_use]
fn first_yard_may_be_laid(now: u64, wait: &YardWait, road_near: bool) -> bool {
    let Some(since) = wait.since else { return false };
    let waited = now.saturating_sub(since);
    waited >= YARD_ROAD_WAIT_STEPS || (road_near && now.saturating_sub(wait.roads_at) >= YARD_ROADS_SETTLE_STEPS)
}

/// Depots (faction HQs) get a truck yard ([`SiteStagingArea`], with an access track to the road
/// like any site), unless their owner lays the first one by hand. Re-sited when a road is built through it.
pub fn attach_depot_yard_system(
    mut commands: Commands,
    depots: Query<
        (
            Entity,
            &crate::economy::logistics::orders::LogisticsOrderSite,
            Option<&crate::economy::logistics::orders::FactionSlot>,
            Option<&SiteStagingArea>,
            Option<&crate::economy::logistics::orders::HandLaidFirstYard>,
        ),
        Without<SiteFootprint>,
    >,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
    heights: GroundHeights,
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
    (mut seen_revision, mut wait): (Local<Option<u64>>, Local<YardWait>),
) {
    if depots.is_empty() || !water.ready() {
        // No world to lay a yard in: the next one waits for its own roads.
        *wait = YardWait::default();
        return;
    }
    let revision = network.as_deref().map_or(0, |n| n.revision);
    let roads_changed = *seen_revision != Some(revision);
    if let Some(clock) = clock.as_deref() {
        wait.since.get_or_insert(clock.steps);
        if roads_changed {
            wait.roads_at = clock.steps;
        }
    }
    // Roads plus a one-tile verge: the yard keeps clear of them, so its driveway is always a
    // stretch of real road with a junction on the main road. Only worked out when a yard is sited.
    let roads = std::cell::LazyCell::new(|| road_and_verge_tiles(network.as_deref()));
    let unusable = |t: IVec2| t.x < 0 || t.y < 0 || water.is_water(t.x, t.y) || roads.contains(&t);
    for (e, site, slot, yard, by_hand) in &depots {
        if site.role != crate::economy::logistics::orders::SiteRole::Depot {
            continue;
        }
        // Its owner paints this one ([`lay_lot_plans_system`]).
        if yard.is_none() && by_hand.is_some_and(|h| h.needed) {
            continue;
        }
        let Some([x, z]) = site.position_m else { continue };
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let depot = IVec2::new((x / tm).floor() as i32, (z / tm).floor() as i32);
        // Without a clock (tools) there is nothing to wait for.
        let waiting = yard.is_none()
            && clock.as_deref().is_some_and(|clock| {
                let at = depot.as_vec2() + 0.5;
                let road_near = network
                    .as_deref()
                    .is_some_and(|n| road_nodes(n).any(|node| node.distance(at) <= DEPOT_ROAD_NEAR_TILES));
                !first_yard_may_be_laid(clock.steps, &wait, road_near)
            });
        if waiting {
            continue;
        }
        // A placed yard stays put (re-siting left a levelled scar at every old spot): it moves only
        // when water covers it or another road runs over it — never for its own driveway.
        let keep = yard.is_some_and(|y| {
            let flooded = y.tiles.iter().any(|t| water.is_water(t.x, t.y));
            let over_road = roads_changed
                && network
                    .as_deref()
                    .zip(DepotYard::over(&y.tiles))
                    .is_some_and(|(n, lot)| road_over_yard(lot.lo, lot.hi, n));
            !flooded && !over_road
        });
        let area = if keep { yard.cloned() } else {
            // A yard no road can be laid to is no use: ask the driveway search first.
            let joins = |area: &SiteStagingArea| {
                let Some(((n, lot), (ground, map))) =
                    network.as_deref().zip(DepotYard::over(&area.tiles)).zip(heights.route_ground())
                else {
                    return false;
                };
                driveway_can_be_laid(lot.lo, lot.hi, n, &ground, &|t| water.depth_m(t), map)
            };
            choose_joined_depot_yard(depot, &unusable, |tiles| yard_relief_m(tiles, |t| heights.at(t)), joins)
        };
        let Some(area) = area else { continue };
        if yard != Some(&area) {
            if let Some(lot) = DepotYard::over(&area.tiles) {
                commands.entity(e).try_insert(lot);
            }
            commands.entity(e).try_insert((area.clone(), SiteAccessTrack::default()));
        }
        // The yard's way in is a real road: a driveway from the yard edge to the nearest road,
        // built through the plan queue like any building's (re-asked when roads change; the
        // link book keeps one request per yard).
        if roads_changed || yard != Some(&area) {
            // One that stands stays: seen from the yard its own driveway is the nearest road, and
            // asking again would move the gate to another side.
            let lot = DepotYard::over(&area.tiles).filter(|lot| {
                yard != Some(&area) || network.as_deref().is_none_or(|n| !yard_has_way_in(lot.lo, lot.hi, n))
            });
            if let (Some(network), Some(lot)) = (network.as_deref(), lot) {
                // Always a driveway, even with a road along the yard: the way in is a drawn road
                // with a junction on the main road, not trucks cutting over the verge.
                // From the yard's own edge tile (not the depot, not the verge: a verge tile next to
                // the road already counts as joined, so nothing was ever laid).
                let way_in = yard_way_in(lot.lo, lot.hi, network);
                if let Some((from, to)) = way_in {
                    driveways.write(super::corridor_link::CorridorLinkCommand::Driveway {
                        owner_slot: slot.map_or(0, |s| s.0),
                        site_id: depot_yard_link_key(e),
                        footprint: (lot.lo, lot.hi),
                        kind: super::corridor_link::LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
                        from,
                        to,
                        painted_approaches: Vec::new(),
                    });
                }
            }
        }
    }
    *seen_revision = Some(revision);
}

/// Whether a built road reaches into the yard box `[lo, hi]`: some road node on one of its tiles
/// (a laid driveway ends on the yard's edge tile).
#[must_use]
pub fn yard_has_way_in(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> bool {
    // A node in the yard, or one ending flush against its edge (yards keep a verge clear of
    // through roads, so a road node that close is a driveway meeting the lot).
    let (lo, hi) = (lo - Vec2::ONE, hi + Vec2::ONE);
    road_nodes(network).any(|n| n.cmpge(lo).all() && n.cmple(hi).all())
}

/// Whether trucks get from the yard to a road without another driveway: one reaches it
/// ([`yard_has_way_in`]), or one runs straight past, which the yard's own ramps meet.
#[must_use]
pub fn yard_is_reached(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> bool {
    yard_has_way_in(lo, hi, network) || road_along(lo, hi, network, true).is_some()
}

/// A road at most this far (tiles) from a yard's edge is driven onto without a driveway.
const ALONGSIDE_TILES: f32 = 1.5;

/// How a yard meets the roads (tile units).
#[derive(Clone, Debug, PartialEq)]
pub struct YardExit {
    /// The point where the way leaves the yard, then on over that ground to the road.
    pub way: Vec<Vec2>,
    /// The stretch of road that runs right along the yard, when that is the way out.
    pub along: Option<(Vec2, Vec2)>,
    /// The way is a road of its own (a driveway) that stands already.
    pub laid: bool,
}

/// Ground outside a yard that its trucks drive over: straight from `from` to `to` (tile units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrivewayLeg {
    pub from: Vec2,
    pub to: Vec2,
    /// `from` lies in the middle of the road.
    pub at_road: bool,
    /// `to` lies on the yard's edge.
    pub at_yard: bool,
}

/// Every stretch between the road and the yard `lot` that its trucks use to come and go by `exit`,
/// as [`yard_loop`] leads them. A driveway that is a road already is left out.
#[must_use]
pub fn yard_driveways(lot: &DepotYard, exit: &YardExit) -> Vec<DrivewayLeg> {
    let mut legs: Vec<DrivewayLeg> = Vec::new();
    let mut rows: Vec<f32> = Vec::new();
    let holds = |p: Vec2| p.cmpge(lot.lo - 1e-3).all() && p.cmple(lot.hi + 1e-3).all();
    let close = |p: Vec2| p.distance(p.clamp(lot.lo, lot.hi)) <= RING_TILES + 1e-3;
    for bay in &lot.bays {
        if rows.contains(&bay.y) {
            continue;
        }
        rows.push(bay.y);
        let Some(round) = yard_loop(lot.lo, lot.hi, *bay, exit) else { continue };
        let last = round.way.len() - 1;
        for (i, w) in round.way.windows(2).enumerate() {
            let outside = !holds(w[0]) || !holds(w[1]);
            if !outside || exit.laid && !(close(w[0]) && close(w[1])) {
                continue;
            }
            // From the road, or from outside, towards the yard.
            let out = i + 1 == last || holds(w[0]);
            let (from, to) = if out { (w[1], w[0]) } else { (w[0], w[1]) };
            let at_road = !exit.laid && (i == 0 || i + 1 == last);
            let leg = DrivewayLeg { from, to, at_road, at_yard: holds(to) };
            if !legs.contains(&leg) {
                legs.push(leg);
            }
        }
    }
    legs
}

/// The road that runs along the yard box `[lo, hi]`, and the straight way there. `past`: only one
/// that runs past at least half of a side, not one that ends at the yard.
fn road_along(lo: Vec2, hi: Vec2, network: &CorridorNetwork, past: bool) -> Option<YardExit> {
    let centre = |t: &crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let mid = lo.midpoint(hi);
    let least = if past { (hi - lo).min_element() * 0.5 } else { 0.0 };
    let roads = network.segments.iter().filter(|s| !s.kind.is_rail() && !s.kind.limited_access());
    let spans = || roads.clone().flat_map(|s| s.spans()).map(|(a, b)| (centre(&a), centre(&b)));
    // A road laid in pieces is one road as far as it runs straight on past the yard.
    let far = (hi - lo).max_element() * 2.0;
    let run_on = |from: Vec2, mut end: Vec2| {
        let way = (end - from).normalize_or_zero();
        while end.distance(mid) < far {
            let on = spans().flat_map(|(a, b)| [(a, b), (b, a)]).find(|(a, b)| {
                a.distance(end) < 1e-3 && (*b - *a).normalize_or_zero().dot(way) > 0.999
            });
            let Some((_, next)) = on else { break };
            end = next;
        }
        end
    };
    spans()
        .map(|(a, b)| (nearest_on(a, b, mid), (a, b)))
        .filter(|(_, (a, b))| nearest_on(*a, *b, lo).distance(nearest_on(*a, *b, hi)) >= least)
        .filter(|(p, _)| p.distance(p.clamp(lo, hi)) <= ALONGSIDE_TILES)
        .min_by(|(a, _), (b, _)| a.distance(mid).total_cmp(&b.distance(mid)))
        .map(|(_, (a, b))| {
            let road = (run_on(b, a), run_on(a, b));
            let p = nearest_on(road.0, road.1, mid);
            YardExit { way: vec![p.clamp(lo, hi), p], along: Some(road), laid: false }
        })
}

/// The pad of a road or a building under construction, laid out in bays, and its way out: what is
/// built, else over the ground as a works yard's track would go, which is where the trucks' routes
/// leave the road, clear of the building (`footprint`) itself.
#[must_use]
pub fn pad_and_exit(
    area: &SiteStagingArea,
    track: Option<&SiteAccessTrack>,
    footprint: Option<&crate::strategic::SiteFootprint>,
    network: Option<&CorridorNetwork>,
) -> Option<(DepotYard, Option<YardExit>)> {
    let lot = DepotYard::over(&area.tiles)?;
    let track = track.map_or(&[][..], |t| t.waypoints.as_slice());
    let over_ground = || {
        let own = &footprint?.tiles;
        let (_, way) = yard_track(area, network?, |t| own.contains(&t));
        yard_way_out(lot.lo, lot.hi, &way, None).filter(|_| !way.is_empty())
    };
    let exit = yard_way_out(lot.lo, lot.hi, track, network).or_else(over_ground);
    Some((lot, exit))
}

/// The built way out of the yard box `[lo, hi]` (tile units). A works yard's cleared `track` (road
/// first, as a truck drives in), else a road that runs past the yard, straight across to it, else one
/// that ends there (its driveway). `None` where nothing is built between the two.
#[must_use]
pub fn yard_way_out(lo: Vec2, hi: Vec2, track: &[Vec2], network: Option<&CorridorNetwork>) -> Option<YardExit> {
    let centre = |t: &crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let at_yard = |p: Vec2| p.cmpge(lo - Vec2::ONE).all() && p.cmple(hi + Vec2::ONE).all();
    let driveway = || {
        network?.segments.iter().filter(|s| !s.kind.is_rail() && !s.kind.limited_access()).find_map(|s| {
            let mut path: Vec<Vec2> = s.nodes.iter().map(centre).collect();
            if !at_yard(*path.first()?) {
                path.reverse();
            }
            (at_yard(*path.first()?) && !at_yard(*path.last()?)).then_some(path)
        })
    };
    let alongside = |past| road_along(lo, hi, network?, past);
    let path = if track.is_empty() {
        if let Some(exit) = alongside(true) {
            return Some(exit);
        }
        match driveway() {
            Some(path) => path,
            None => return alongside(false),
        }
    } else {
        track.iter().rev().copied().collect()
    };
    let inside = |p: Vec2| p.cmpge(lo).all() && p.cmple(hi).all();
    let out = path.iter().position(|p| !inside(*p))?;
    let edge = match out.checked_sub(1) {
        Some(k) => {
            let (a, d) = (path[k], path[out] - path[k]);
            let share = |from: f32, d: f32, lo: f32, hi: f32| {
                if d > 0.0 { (hi - from) / d } else if d < 0.0 { (lo - from) / d } else { 1.0 }
            };
            a + d * share(a.x, d.x, lo.x, hi.x).min(share(a.y, d.y, lo.y, hi.y)).clamp(0.0, 1.0)
        }
        None => path[0].clamp(lo, hi),
    };
    Some(YardExit { way: std::iter::once(edge).chain(path[out..].iter().copied()).collect(), along: None, laid: track.is_empty() })
}

fn nearest_on(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    let d = b - a;
    a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)
}

/// The one-way round through a yard for the truck of one bay (tile units): from the road along the
/// lane in front of its row, and on out to the road. Rows stand 5 m apart, room for one truck.
#[derive(Clone, Debug, PartialEq)]
pub struct YardLoop {
    pub way: Vec<Vec2>,
    /// The point of `way` in front of the bay.
    pub turn: usize,
    /// Where a truck on its way out leaves the yard.
    pub edge: usize,
}

/// Trucks going round the yard's edge keep this far outside it (tiles), clear of the lane on it.
const RING_TILES: f32 = 0.25;
/// Trucks keep this far right of the middle of a driveway (tiles).
const DRIVE_SIDE_TILES: f32 = 0.175;
/// The same at the yard, where one turns in beside another that turns out.
const MOUTH_SIDE_TILES: f32 = 0.35;

/// The round for `bay` through the yard box `[lo, hi]` that meets the roads by `exit`. Every truck of
/// a yard goes round it the same way, so none meets another head on.
#[must_use]
pub fn yard_loop(lo: Vec2, hi: Vec2, bay: Vec2, exit: &YardExit) -> Option<YardLoop> {
    let gate = *exit.way.first()?;
    let lane = bay.y - 0.5;
    let (front, back) = ((gate.y - lo.y).abs() < 1e-3, (gate.y - hi.y).abs() < 1e-3);
    // In on the right-hand side of the gate, so that the two directions do not cross there.
    let right = if front || back { front } else { gate.x - lo.x > hi.x - gate.x };
    let (near, far, outside) = if right { (hi.x, lo.x, RING_TILES) } else { (lo.x, hi.x, -RING_TILES) };
    // Out in front of the storage row where there is one: beside its lanes, on the yard's own
    // ground, and apart from the way in. Else round the outside.
    let (out, out_x) =
        if hi.y - lo.y > 1.0 { (hi.y - 1.0, near) } else { (lo.y - RING_TILES, near + outside) };
    let keep_right = |way: Vec<Vec2>, mouth: Vec2| -> Vec<Vec2> {
        let dir = |i: usize| {
            let (a, b) = if i + 1 < way.len() { (way[i], way[i + 1]) } else { (way[i.max(1) - 1], way[i]) };
            (b - a).normalize_or_zero()
        };
        let side = |i: usize| if way[i] == mouth { MOUTH_SIDE_TILES } else { DRIVE_SIDE_TILES };
        (0..way.len()).map(|i| way[i] + Vec2::new(dir(i).y, -dir(i).x) * side(i)).collect()
    };
    // The ends of the lane by which it comes in and goes out.
    let (mut enter, mut leave) = (near, far);
    let (mut into, mut round, off) = match exit.along {
        Some((a, b)) if front || back => {
            let y = gate.y;
            let (come, go) = (Vec2::new(near, y), Vec2::new(far, y));
            (vec![nearest_on(a, b, come), come], vec![go], vec![nearest_on(a, b, go)])
        }
        Some((a, b)) => {
            // All rows by one entrance, at the first lane.
            let (come, go) = (Vec2::new(near, lo.y), Vec2::new(near, out));
            (vec![nearest_on(a, b, come), come], vec![Vec2::new(far, out), go], vec![nearest_on(a, b, go)])
        }
        None => {
            let at = if front || back {
                Vec2::new(gate.x, if front { lo.y - RING_TILES } else { hi.y + RING_TILES })
            } else {
                Vec2::new(near + outside, gate.y)
            };
            let drive: Vec<Vec2> = std::iter::once(at).chain(exit.way[1..].iter().copied()).collect();
            let mut into = keep_right(drive.iter().rev().copied().collect(), at);
            into.push(if front || back { Vec2::new(near, at.y) } else { gate });
            if !front && !back && right && hi.y - lo.y > 1.0 {
                // On this side trucks come in above those going out: the round runs the other way.
                into.push(Vec2::new(near, out));
                into.push(Vec2::new(far, out));
                (enter, leave) = (far, near);
            }
            let round = if front || back {
                vec![Vec2::new(far, at.y)]
            } else if leave == near {
                Vec::new()
            } else {
                vec![Vec2::new(far, out), Vec2::new(out_x, out)]
            };
            (into, round, keep_right(drive, at))
        }
    };
    into.push(Vec2::new(enter, lane));
    into.dedup();
    let turn = into.len();
    into.push(Vec2::new(bay.x, lane));
    round.insert(0, Vec2::new(leave, lane));
    round.dedup();
    into.append(&mut round);
    // Along the road it leaves at the yard's edge, by a driveway where that begins.
    let edge = if exit.along.is_some() { into.len() - 1 } else { into.len() };
    into.extend(off);
    Some(YardLoop { way: into, turn, edge })
}

/// Sim steps between checks that every yard and lot has its way in.
const YARD_WAY_IN_CHECK_STEPS: u64 = 300;

/// Every depot yard and truck lot, in a scenario or the main game, must be reachable by a drawn
/// road: one without a road reaching into it re-asks its driveway now and then (not only when
/// roads change). The link book reopens a failed request and moves a stale one to the nearest
/// road (`enqueue_driveway`).
pub fn reask_missing_yard_driveways_system(
    yards: Query<(
        Entity,
        &DepotYard,
        Option<&crate::economy::logistics::orders::FactionSlot>,
        Option<&TruckLot>,
    )>,
    network: Option<Res<CorridorNetwork>>,
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
    mut last: Local<Option<u64>>,
) {
    let (Some(network), Some(clock)) = (network.as_deref(), clock) else {
        return;
    };
    if last.is_some_and(|l| clock.steps < l + YARD_WAY_IN_CHECK_STEPS) {
        return;
    }
    *last = Some(clock.steps);
    for (e, yard, slot, lot) in &yards {
        if yard_is_reached(yard.lo, yard.hi, network) {
            continue;
        }
        let Some((from, to)) = yard_way_in(yard.lo, yard.hi, network) else {
            continue;
        };
        driveways.write(super::corridor_link::CorridorLinkCommand::Driveway {
            owner_slot: lot.map_or(slot.map_or(0, |s| s.0), |l| l.owner_slot),
            site_id: depot_yard_link_key(e),
            footprint: (yard.lo, yard.hi),
            kind: super::corridor_link::LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
            from,
            to,
            painted_approaches: Vec::new(),
        });
    }
}

/// Most a yard tile is cut or filled to level it (m).
const YARD_MAX_GRADE_M: f32 = 6.0;

/// Cut / fill (m) that levels `tiles` to `bed` (m), or to their mean ground height without one;
/// tiles within 0.25 m are left. `ground(tile)` = height m.
#[must_use]
pub fn level_yard_to(tiles: &[IVec2], ground: impl Fn(IVec2) -> Option<f32>, bed: Option<f32>) -> Vec<(IVec2, f32)> {
    let hs: Vec<(IVec2, f32)> = tiles.iter().filter_map(|t| ground(*t).map(|h| (*t, h))).collect();
    if hs.is_empty() {
        return Vec::new();
    }
    let bed = bed.unwrap_or_else(|| hs.iter().map(|(_, h)| h).sum::<f32>() / hs.len() as f32);
    hs.into_iter()
        .map(|(t, h)| (t, (bed - h).clamp(-YARD_MAX_GRADE_M, YARD_MAX_GRADE_M)))
        .filter(|(_, d)| d.abs() >= 0.25)
        .collect()
}

/// Tiles in `rings` rings round the box `[lo, hi)` blended evenly from the bed (m) back to their
/// own ground. `skip(tile)` leaves a tile.
#[must_use]
pub fn batter_cells(
    lo: IVec2,
    hi: IVec2,
    bed: f32,
    rings: i32,
    ground: impl Fn(IVec2) -> Option<f32>,
    skip: impl Fn(IVec2) -> bool,
) -> Vec<(IVec2, f32)> {
    let mut out = Vec::new();
    for ring in 1..=rings {
        let share = 1.0 - ring as f32 / (rings + 1) as f32;
        let (a, b) = (lo - IVec2::splat(ring), hi + IVec2::splat(ring - 1));
        for z in a.y..=b.y {
            for x in a.x..=b.x {
                let t = IVec2::new(x, z);
                let on_ring = x == a.x || x == b.x || z == a.y || z == b.y;
                if !on_ring || skip(t) {
                    continue;
                }
                let Some(h) = ground(t) else { continue };
                let d = ((bed - h) * share).clamp(-YARD_MAX_GRADE_M, YARD_MAX_GRADE_M);
                if d.abs() >= 0.25 {
                    out.push((t, d));
                }
            }
        }
    }
    out
}

/// [`level_yard_to`] at the tiles' mean height.
#[must_use]
pub fn level_yard(tiles: &[IVec2], ground: impl Fn(IVec2) -> Option<f32>) -> Vec<(IVec2, f32)> {
    level_yard_to(tiles, ground, None)
}

/// Steepest a yard's own driveway climbs from the road to the levelled yard (rise / run).
const YARD_DRIVE_GRADE: f32 = 0.08;
/// Tallest step (m) from one tile to the next on the slope round a yard, and the most tiles it may
/// run. Every graded tile loses its trees, so a wider slope leaves bare strips; a narrower one a ledge.
const YARD_BANK_STEP_M: f32 = 2.0;
const YARD_BANK_MAX_RINGS: i32 = 2;

/// Total cut / fill (m, from the ground as it was before this yard) that levels the yard box
/// `[lo, hi)`, ramps its `way_in` down to the road and slopes its edges back to the ground.
///
/// The bed keeps to the yard's own mean height as far as its driveway can climb from the road.
/// `before(tile)` is the ground without this yard's earlier earthworks: levelling again after a
/// road change replaces the old earthworks. Added on top, each pass pushed the slope outward into
/// a raised ledge.
#[must_use]
pub fn yard_earthworks(
    (lo, hi): (IVec2, IVec2),
    way_in: Option<(Vec2, Vec2)>,
    road_m: Option<f32>,
    before: impl Fn(IVec2) -> Option<f32>,
    is_road: impl Fn(IVec2) -> bool,
) -> std::collections::HashMap<IVec2, f32> {
    let tiles: Vec<IVec2> = (lo.y..hi.y).flat_map(|z| (lo.x..hi.x).map(move |x| IVec2::new(x, z))).collect();
    let hs: Vec<f32> = tiles.iter().filter_map(|t| before(*t)).collect();
    if hs.is_empty() {
        return std::collections::HashMap::new();
    }
    let mean = hs.iter().sum::<f32>() / hs.len() as f32;
    let run_m = way_in.map_or(0.0, |(a, b)| a.distance(b)) * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let bed = road_m.map_or(mean, |r| r + (mean - r).clamp(-run_m * YARD_DRIVE_GRADE, run_m * YARD_DRIVE_GRADE));
    let mut out: std::collections::HashMap<IVec2, f32> = level_yard_to(&tiles, &before, Some(bed)).into_iter().collect();
    if let (Some((from, to)), Some(road_m)) = (way_in, road_m) {
        let ramp: Vec<IVec2> = track_tiles(from, to).into_iter().filter(|t| !is_road(*t) && !tiles.contains(t)).collect();
        for (k, t) in ramp.iter().enumerate() {
            let at = bed + (road_m - bed) * (k + 1) as f32 / (ramp.len() + 1) as f32;
            out.extend(level_yard_to(&[*t], &before, Some(at)));
        }
    }
    let drop = hs.iter().map(|h| (bed - h).abs()).fold(0.0, f32::max).min(YARD_MAX_GRADE_M);
    // `n` sloped tiles make `n + 1` steps.
    let rings = ((drop / YARD_BANK_STEP_M).ceil() as i32 - 1).clamp(1, YARD_BANK_MAX_RINGS);
    for (t, d) in batter_cells(lo, hi, bed, rings, &before, |t| is_road(t) || out.contains_key(&t)) {
        out.insert(t, d);
    }
    out
}

/// What [`grade_depot_yards_system`] has levelled.
#[derive(Default)]
pub struct GradedYards {
    /// Network revision of the last pass over the yards (`None` inside: no network).
    seen_revision: Option<Option<u64>>,
    /// Per yard: box and road tile it was levelled for.
    graded: std::collections::HashMap<Entity, (IVec2, IVec2, Option<IVec2>)>,
    /// Per yard: cut / fill (m) it has on the ground.
    applied: std::collections::HashMap<Entity, std::collections::HashMap<IVec2, f32>>,
}

/// Level each yard flush with the road its driveway joins (terrain's deform queue, like a road's
/// cut and fill): the yard tiles and the verge tiles the driveway crosses go to the road's height,
/// so the lot is flat, trucks stand on it, and the short driveway has no step to climb (a yard
/// levelled to its own mean sat metres above the road: "climb 16.7 % steeper than 12 %", never
/// laid). Without a road yet, the yard's mean height. Re-levelled when the yard or its way in
/// moves.
pub fn grade_depot_yards_system(
    yards: Query<(Entity, &DepotYard)>,
    heights: GroundHeights,
    network: Option<Res<CorridorNetwork>>,
    mut queue: ResMut<crate::terrain::ground_deform::GroundDeformQueue>,
    mut book: Local<GradedYards>,
    moved: Query<(), Changed<DepotYard>>,
) {
    if !heights.live() {
        book.seen_revision = None;
        return;
    }
    // A yard's way in follows from its box and the roads alone.
    let revision = network.as_deref().map(|n| n.revision);
    if book.seen_revision == Some(revision) && moved.is_empty() {
        return;
    }
    let GradedYards { seen_revision, graded, applied } = &mut *book;
    *seen_revision = Some(revision);
    for (e, lot) in &yards {
        let (lo, hi) = (lot.lo.as_ivec2(), lot.hi.as_ivec2());
        // Levelled for the driveway that stands now: its own end is the nearest road from here on.
        let done = graded.get(&e).is_some_and(|(l, h, road)| (*l, *h) == (lo, hi) && road.is_some());
        if done && network.as_deref().is_some_and(|n| yard_has_way_in(lot.lo, lot.hi, n)) {
            continue;
        }
        let way_in = network.as_deref().and_then(|n| yard_way_in(lot.lo, lot.hi, n));
        let road = way_in.map(|(_, to)| to.floor().as_ivec2());
        let key = (lo, hi, road);
        if graded.get(&e) == Some(&key) {
            continue;
        }
        graded.insert(e, key);
        let old = applied.remove(&e).unwrap_or_default();
        let roads = network.as_deref().map(road_tiles).unwrap_or_default();
        let before = |t: IVec2| heights.at(t).map(|h| h - old.get(&t).copied().unwrap_or(0.0));
        let mut works = yard_earthworks((lo, hi), way_in, road.and_then(|t| heights.at(t)), before, |t| roads.contains(&t));
        // What an earlier pass did and this one does not is put back, so a moved yard leaves no
        // levelled scar. A road laid there since stands on that ground: it stays.
        let mut cells: Vec<(IVec2, f32)> = Vec::new();
        for (t, d) in &old {
            if works.contains_key(t) {
                continue;
            }
            if roads.contains(t) {
                works.insert(*t, *d);
            } else {
                cells.push((*t, -d));
            }
        }
        cells.extend(works.iter().map(|(t, d)| (*t, d - old.get(t).copied().unwrap_or(0.0))));
        cells.retain(|(_, d)| d.abs() > 0.01);
        applied.insert(e, works);
        if !cells.is_empty() {
            cells.sort_by_key(|(t, _)| (t.y, t.x));
            queue.push(crate::terrain::ground_deform::GroundDeformOp::Grade { cells });
        }
    }
}

/// Network revision, sim step, link state, water ready, map known.
type AuthoredSeen = (u64, Option<u64>, u64, bool, bool);

/// What authored-access staging is worked out from, besides the roads and water (read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct AuthoredStagingInputs<'w, 's> {
    footprints: Query<'w, 's, &'static SiteFootprint>,
    params: Option<Res<'w, crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
    links: Option<Res<'w, super::corridor_link::CorridorLinkBook>>,
    clock: Option<Res<'w, crate::systems::sim_control::SimStepClock>>,
    edited: Query<
        'w,
        's,
        (),
        Or<(
            Changed<SiteFootprint>,
            Changed<SiteEntrances>,
            Changed<SiteStagingArea>,
            Changed<crate::strategic::PlannedSite>,
        )>,
    >,
    cleared: RemovedComponents<'w, 's, SiteFootprint>,
    seen: Local<'s, Option<AuthoredSeen>>,
}

impl AuthoredStagingInputs<'_, '_> {
    /// Whether anything changed since the last look. Water only moves with the sim, so it is looked
    /// at once a sim step (every frame without a clock).
    fn take_changed(&mut self, revision: u64, water_ready: bool) -> bool {
        use std::hash::{Hash, Hasher};
        // The link book also changes in ways that do not matter here: compare what is read from it.
        let mut links = std::hash::DefaultHasher::new();
        if let Some(book) = self.links.as_deref() {
            book.revision.hash(&mut links);
            for i in &book.intents {
                if let Some(a) = &i.authored {
                    (i.driveway_site, i.connected, a.selected).hash(&mut links);
                }
            }
        }
        let step = self.clock.as_deref().map(|c| c.steps);
        let now = (revision, step, links.finish(), water_ready, self.params.is_some());
        let cleared = self.cleared.read().count() > 0;
        let same = self.seen.replace(now) == Some(now);
        !same || cleared || step.is_none() || !self.edited.is_empty()
    }
}

/// The cleared track of a temporary yard, as a truck drives it: from the road, square through the
/// pad edge facing it, to the unload point. Returns its tiles and waypoints (both empty without a
/// road in reach, or with water or a building in the way).
#[must_use]
pub fn yard_track(
    area: &SiteStagingArea,
    network: &CorridorNetwork,
    blocked: impl Fn(IVec2) -> bool,
) -> (Vec<IVec2>, Vec<Vec2>) {
    let lo = area.tiles.iter().copied().reduce(IVec2::min);
    let hi = area.tiles.iter().copied().reduce(IVec2::max);
    let way_in = lo.zip(hi).and_then(|(lo, hi)| yard_way_in(lo.as_vec2(), (hi + IVec2::ONE).as_vec2(), network));
    let Some((inside, road)) = way_in else {
        return Default::default();
    };
    let mut waypoints = vec![road, inside, area.centre];
    waypoints.dedup();
    if !access_path_clear(&waypoints, blocked) {
        return Default::default();
    }
    let mut tiles: Vec<IVec2> = waypoints.windows(2).flat_map(|w| track_tiles(w[0], w[1])).collect();
    tiles.dedup();
    (tiles, waypoints)
}

/// Whether a road comes into the yard box `[lo, hi]` and stops there: a driveway laid into it.
#[must_use]
fn road_ends_in_yard(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> bool {
    let inside = |t: &crate::strategic::BuildSiteTile| {
        let p = Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
        p.cmpge(lo).all() && p.cmple(hi).all()
    };
    network
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail() && !s.kind.limited_access())
        .any(|s| s.nodes.first().is_some_and(inside) != s.nodes.last().is_some_and(inside))
}

/// Cut / re-cut access tracks when roads change or a site gets its staging area. A works yard that
/// cannot clear a track asks once for a driveway instead.
pub fn link_staging_to_roads_system(
    mut commands: Commands,
    network: Option<Res<CorridorNetwork>>,
    mut legacy: Query<(
        &SiteStagingArea,
        &mut SiteAccessTrack,
        Option<&SiteEntrances>,
        Option<&super::corridor_works::CorridorWorksSite>,
        Entity,
    )>,
    authored: Query<(Entity, &crate::strategic::PlannedSite, &SiteEntrances, Option<&SiteStagingArea>)>,
    water: WaterTileProbe,
    mut inputs: AuthoredStagingInputs,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
    // Pad box each works yard has asked a driveway for.
    mut asked: Local<std::collections::HashMap<Entity, (Vec2, Vec2)>>,
) {
    let Some(network) = network.as_deref() else {
        return;
    };
    asked.retain(|e, _| legacy.contains(*e));
    for (area, mut track, entrances, works_yard, e) in &mut legacy {
        if entrances.and_then(SiteEntrances::authored_access).is_some() {
            continue;
        }
        if track.network_revision == network.revision && (network.revision != 0 || !track.tiles.is_empty()) {
            continue;
        }
        // A works yard's track is also its trucks' route; other pads only clear the ground.
        let (tiles, waypoints) = if let Some(works) = works_yard {
            let Some(pad) = DepotYard::over(&area.tiles) else {
                continue;
            };
            // A driveway into the pad is the way: a track over it would stop short of the road.
            if road_ends_in_yard(pad.lo, pad.hi, network) {
                Default::default()
            } else {
                let cut = yard_track(area, network, |t| {
                    t.cmplt(IVec2::ZERO).any()
                        || water.is_water(t.x, t.y)
                        || inputs.footprints.iter().any(|fp| fp.tiles.contains(&t))
                });
                let ask = cut.1.is_empty() && asked.get(&e) != Some(&(pad.lo, pad.hi));
                if let Some((from, to)) = ask.then(|| yard_way_in(pad.lo, pad.hi, network)).flatten() {
                    driveways.write(super::corridor_link::CorridorLinkCommand::Driveway {
                        owner_slot: works.owner.0,
                        site_id: depot_yard_link_key(e),
                        footprint: (pad.lo, pad.hi),
                        kind: super::corridor_link::LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
                        from,
                        to,
                        painted_approaches: Vec::new(),
                    });
                    asked.insert(e, (pad.lo, pad.hi));
                }
                cut
            }
        } else {
            let tiles = nearest_road_node(network, area.centre)
                .filter(|node| node.distance(area.centre) <= ACCESS_TRACK_MAX_TILES)
                .map(|node| track_tiles(area.centre, node))
                .unwrap_or_default();
            (tiles, Vec::new())
        };
        if track.tiles != tiles || track.waypoints != waypoints || track.network_revision != network.revision {
            *track = SiteAccessTrack { tiles, network_revision: network.revision, waypoints };
        }
    }
    let mut authored = authored.iter().filter_map(|(e, site, entrances, area)| {
        entrances.authored_access()?;
        Some((e, site.site_id.0, area))
    }).peekable();
    if authored.peek().is_none() || !inputs.take_changed(network.revision, water.ready()) {
        return;
    }
    let (params, links) = (inputs.params.as_deref(), inputs.links.as_deref());
    let occupied: std::collections::HashSet<_> = inputs.footprints.iter().flat_map(|fp| fp.tiles.iter().copied()).collect();
    for (e, site_id, area) in authored {
        let selected = params.zip(links).and_then(|(params, links)| {
            let link = links.intents.iter().find(|link| link.driveway_site == Some(site_id) && link.connected)?;
            let authored = link.authored.as_ref()?;
            let path = authored.paths.get(authored.selected?)?;
            let blocked = |t: IVec2| t.cmplt(IVec2::ZERO).any()
                || t.x >= params.width as i32 || t.y >= params.height as i32
                || occupied.contains(&t) || water.is_water(t.x, t.y);
            (!path.pad_tiles.iter().copied().any(blocked) && access_path_clear(&path.waypoints, blocked)).then_some(path)
        });
        let Some(path) = selected else {
            if area.is_some() {
                commands.entity(e).try_remove::<(SiteStagingArea, SiteAccessTrack)>();
            }
            continue;
        };
        let centre = *path.waypoints.last().expect("service path reaches an endpoint");
        let mut tiles: Vec<_> = path.waypoints.windows(2).flat_map(|w| track_tiles(w[0], w[1])).collect();
        tiles.dedup();
        let next = SiteStagingArea { tiles: path.pad_tiles.clone(), centre };
        let track = SiteAccessTrack { tiles, network_revision: network.revision, waypoints: path.waypoints.clone() };
        if area != Some(&next) || legacy.get(e).map_or(true, |(_, old, ..)| *old != track) {
            commands.entity(e).try_insert((next, track));
        }
    }
}

/// A works yard, depot yard or truck lot that is gone takes its driveway with it.
pub fn drop_driveways_of_removed_yards_system(
    mut works: RemovedComponents<super::corridor_works::CorridorWorksSite>,
    mut yards: RemovedComponents<DepotYard>,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
) {
    for yard in works.read().chain(yards.read()) {
        driveways.write(super::corridor_link::CorridorLinkCommand::DropDriveway { site_id: depot_yard_link_key(yard) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_yard_drops_its_driveway() {
        use super::super::corridor_link::CorridorLinkCommand;
        let (mut app, yard) = works_pad_app(flat_water());
        app.add_systems(Update, drop_driveways_of_removed_yards_system);
        app.update();
        app.world_mut().resource_mut::<Messages<CorridorLinkCommand>>().clear();
        app.world_mut().entity_mut(yard).despawn();
        app.update();
        let sent: Vec<_> = app.world_mut().resource_mut::<Messages<CorridorLinkCommand>>().drain().collect();
        assert!(matches!(sent[..], [CorridorLinkCommand::DropDriveway { site_id }] if site_id == depot_yard_link_key(yard)), "{sent:?}");
    }

    #[test]
    fn authored_staging_reaches_the_loading_bay_and_checks_the_connecting_tiles() {
        use super::super::studio_entrance::{PlacedPad, PlacedRoute, PlacedTie};
        let route_bay = Vec2::new(10.125, 10.125);
        let unload_bay = route_bay + Vec2::Y * 0.25;
        let mut access = PlacedAccess {
            doors: vec![],
            ties: vec![PlacedTie {
                id: "truck".into(), point: route_bay - Vec2::X * 0.125,
                facing: Vec2::NEG_X, service: AccessService::Vehicle, primary: true,
            }],
            routes: vec![PlacedRoute {
                id: "apron".into(), tie_id: "truck".into(), target_id: "service".into(),
                cells: vec![route_bay],
            }],
            pads: vec![PlacedPad { id: "service".into(), kind: AccessPadKind::Loading, cells: vec![unload_bay] }],
            reserved_open_tiles: vec![IVec2::new(10, 10)],
        };
        let paths = authored_service_paths(&access);
        let [path] = &paths[..] else { panic!("expected one loading approach") };
        assert_eq!(path.waypoints.first(), Some(&Vec2::new(9.5, 10.5)));
        assert_eq!(path.waypoints.last(), Some(&unload_bay));
        assert!(service_path_usable(path, |_| false, |_| 0.0));
        assert!(!service_path_usable(path, |t| t == IVec2::new(10, 10), |_| 0.0));
        access.pads[0].kind = AccessPadKind::Parking;
        assert!(authored_service_paths(&access).is_empty());
        access.pads[0].kind = AccessPadKind::Loading;
        access.ties[0].service = AccessService::Pedestrian;
        assert!(authored_service_paths(&access).is_empty());
    }

    #[test]
    fn authored_service_paths_order_vehicle_ties_primary_first_then_id() {
        use super::super::studio_entrance::{PlacedDoor, PlacedRoute, PlacedTie};
        let access = PlacedAccess {
            doors: vec![PlacedDoor {
                id: "door".into(), span: [Vec2::ZERO, Vec2::ONE], facing: Vec2::X, primary: true,
            }],
            ties: vec![
                PlacedTie { id: "z_last".into(), point: Vec2::new(1.0, 1.0), facing: Vec2::X, service: AccessService::Vehicle, primary: false },
                PlacedTie { id: "a_first".into(), point: Vec2::new(2.0, 2.0), facing: Vec2::X, service: AccessService::Vehicle, primary: true },
                PlacedTie { id: "b_second".into(), point: Vec2::new(3.0, 3.0), facing: Vec2::X, service: AccessService::Vehicle, primary: false },
                PlacedTie { id: "walk".into(), point: Vec2::new(4.0, 4.0), facing: Vec2::X, service: AccessService::Pedestrian, primary: true },
            ],
            routes: vec![
                PlacedRoute { id: "r1".into(), tie_id: "z_last".into(), target_id: "door".into(), cells: vec![] },
                PlacedRoute { id: "r2".into(), tie_id: "a_first".into(), target_id: "door".into(), cells: vec![] },
                PlacedRoute { id: "r3".into(), tie_id: "b_second".into(), target_id: "door".into(), cells: vec![] },
            ],
            pads: vec![],
            reserved_open_tiles: vec![],
        };
        let paths = authored_service_paths(&access);
        // Pedestrian ties are skipped; vehicle ties resolve primary-first, then by id.
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert_eq!(paths[0].waypoints[0], Vec2::new(2.5, 2.5), "primary tie leads");
        assert_eq!(paths[1].waypoints[0], Vec2::new(3.5, 3.5), "then id order");
        assert_eq!(paths[2].waypoints[0], Vec2::new(1.5, 1.5));
    }

    fn rect(x0: i32, z0: i32, w: i32, d: i32) -> Vec<IVec2> {
        (z0..z0 + d).flat_map(|z| (x0..x0 + w).map(move |x| IVec2::new(x, z))).collect()
    }

    #[test]
    fn a_lot_that_squares_off_a_yard_grows_it_otherwise_stands_alone() {
        let yard = (IVec2::new(20, 30), IVec2::new(23, 33));
        // Row along the back, same width: grows to 20..23 x 30..34.
        let back = LotPlan { lo: IVec2::new(20, 33), hi: IVec2::new(23, 34), owner_slot: 0 };
        assert_eq!(grown_box(yard, &back), Some((IVec2::new(20, 30), IVec2::new(23, 34))));
        // Column at the east side, same depth.
        let east = LotPlan { lo: IVec2::new(23, 30), hi: IVec2::new(25, 33), owner_slot: 0 };
        assert_eq!(grown_box(yard, &east), Some((IVec2::new(20, 30), IVec2::new(25, 33))));
        // Narrower than the yard, or not touching: a lot of its own.
        let narrow = LotPlan { lo: IVec2::new(20, 33), hi: IVec2::new(22, 34), owner_slot: 0 };
        assert_eq!(grown_box(yard, &narrow), None);
        let apart = LotPlan { lo: IVec2::new(20, 35), hi: IVec2::new(23, 36), owner_slot: 0 };
        assert_eq!(grown_box(yard, &apart), None);
    }

    #[test]
    fn lot_plans_reject_blocked_tiles_and_oversize() {
        let plan = LotPlan::between(IVec2::new(5, 5), IVec2::new(3, 4), 0);
        assert_eq!((plan.lo, plan.hi), (IVec2::new(3, 4), IVec2::new(6, 6)));
        assert_eq!(lot_plan_problem(&plan, |_| false), None);
        assert_eq!(lot_plan_problem(&plan, |t| t.x == 3), Some(LotProblem::Blocked(2)));
        let huge = LotPlan::between(IVec2::ZERO, IVec2::new(LOT_MAX_SIDE, 0), 0);
        assert_eq!(lot_plan_problem(&huge, |_| false), Some(LotProblem::TooBig));
    }

    #[test]
    fn a_lot_is_priced_by_the_tile_and_paving_costs_the_difference() {
        let own = |rows: &[(&str, u32)]| rows.iter().map(|(c, n)| ((*c).to_owned(), *n)).collect::<Vec<_>>();
        let plan = LotPlan::between(IVec2::new(3, 4), IVec2::new(4, 6), 0);
        assert_eq!(lot_bill(&plan, YardTier::Gravel), own(&[("Gravel", 60)]));
        assert_eq!(lot_bill(&plan, YardTier::Paved), own(&[("Gravel", 78), ("Cement", 12)]));
        assert_eq!(pave_bill(plan.tile_count()), own(&[("Gravel", 18), ("Cement", 12)]));
    }

    #[test]
    fn a_depot_parks_in_lots_touching_its_yard() {
        let yard = DepotYard::over(&rect(20, 30, 3, 3)).expect("yard");
        let touching = DepotYard::over(&rect(23, 30, 2, 3)).expect("lot");
        let apart = DepotYard::over(&rect(40, 30, 2, 3)).expect("lot");
        let bays = site_bays(&yard, [&touching, &apart].into_iter());
        assert_eq!(bays.len(), yard.capacity() + touching.capacity());
    }

    #[test]
    fn the_yard_edge_slopes_back_to_the_ground() {
        // Yard bed 10 m, ground round it 16 m: ring 1 cut 4 m, ring 2 cut 2 m, ring 3 untouched.
        let cells = batter_cells(IVec2::new(10, 10), IVec2::new(13, 13), 10.0, 2, |_| Some(16.0), |_| false);
        let at = |t: IVec2| cells.iter().find(|c| c.0 == t).map(|c| c.1);
        assert!((at(IVec2::new(9, 11)).unwrap() + 4.0).abs() < 1e-4);
        assert!((at(IVec2::new(8, 11)).unwrap() + 2.0).abs() < 1e-4);
        assert!((at(IVec2::new(13, 13)).unwrap() + 4.0).abs() < 1e-4, "ring 1 corner");
        assert_eq!(at(IVec2::new(11, 11)), None, "the yard itself is not on the ring");
        assert_eq!(at(IVec2::new(7, 11)), None);
    }

    /// The yard beside the first base stood on a ledge: the nearest side was taken, slope or not.
    #[test]
    fn a_yard_is_tried_on_every_side_and_takes_the_level_one() {
        let depot = IVec2::new(50, 50);
        // Falls 2 m a tile everywhere but east of the depot.
        let ground = |t: IVec2| Some(if t.x >= 51 { 100.0 } else { 100.0 - (51 - t.x) as f32 * 2.0 });
        let relief = |tiles: &[IVec2]| yard_relief_m(tiles, ground);
        let yard = choose_level_depot_yard(depot, |_| false, relief).expect("yard");
        assert!(yard.tiles.iter().all(|t| t.x > 52), "{:?}", yard.centre);
        // The near east side is taken: further out on level ground beats a slope next door.
        let taken = |t: IVec2| (52..56).contains(&t.x);
        let further = choose_level_depot_yard(depot, taken, relief).expect("yard");
        assert!(relief(&further.tiles) <= 1.5 && further.centre.x > 56.0, "{:?}", further.centre);
        // Slopes on all sides: still a yard, the least uneven one.
        assert!(choose_level_depot_yard(depot, |_| false, |t| yard_relief_m(t, |p| Some(p.x as f32 * 3.0))).is_some());
    }

    /// A yard on a slope graded up to six tiles round it, and every graded tile lost its trees.
    #[test]
    fn a_yard_on_a_slope_grades_two_tiles_round_it_at_most() {
        let (lo, hi) = (IVec2::new(20, 20), IVec2::new(28, 23));
        let cells = yard_earthworks((lo, hi), None, None, |t| Some(100.0 + t.x as f32 * 1.5), |_| false);
        let (a, b) = (lo - IVec2::splat(2), hi + IVec2::splat(2));
        assert!(cells.keys().any(|t| t.x == a.x), "a shoulder slopes back");
        assert!(cells.keys().all(|t| t.x >= a.x && t.y >= a.y && t.x < b.x && t.y < b.y), "{cells:?}");
    }

    /// Each road change levelled the yard on top of the last time and pushed the bank outward.
    #[test]
    fn levelling_a_yard_again_changes_nothing_and_leaves_no_tall_step() {
        let natural = |t: IVec2| 100.0 + t.x as f32 * 0.8;
        let (lo, hi) = (IVec2::new(20, 20), IVec2::new(24, 23));
        let way_in = Some((Vec2::new(23.5, 21.5), Vec2::new(27.5, 21.5)));
        let is_road = |t: IVec2| t.x == 27;
        let road_m = Some(natural(IVec2::new(27, 21)));
        let first = yard_earthworks((lo, hi), way_in, road_m, |t| Some(natural(t)), is_road);
        let ground = |t: IVec2| natural(t) + first.get(&t).copied().unwrap_or(0.0);
        // The ground now holds the first pass; without it, it is the ground there was.
        let before = |t: IVec2| Some(ground(t) - first.get(&t).copied().unwrap_or(0.0));
        let second = yard_earthworks((lo, hi), way_in, road_m, before, is_road);
        assert_eq!(first.len(), second.len());
        assert!(first.iter().all(|(t, d)| (second[t] - d).abs() < 1e-3));
        for z in 14..29 {
            for x in 14..30 {
                let t = IVec2::new(x, z);
                for n in [t + IVec2::X, t + IVec2::Y] {
                    assert!((ground(t) - ground(n)).abs() <= 2.0, "step at {t}: {} m", ground(t) - ground(n));
                }
            }
        }
        assert!(first.keys().all(|t| !is_road(*t)), "the road keeps its ground");
    }

    /// A works pad at tiles x 30..35, z 36..39 with a road along z = 40.
    fn works_pad_app(water: crate::systems::water::WorldStaticWaterDepth) -> (App, Entity) {
        use crate::construction::corridor_works::CorridorWorksSite;
        use crate::economy::logistics::orders::OwnerId;
        let mut app = App::new();
        app.insert_resource(water)
            .init_resource::<CorridorNetwork>()
            .add_message::<super::super::corridor_link::CorridorLinkCommand>()
            .add_systems(Update, link_staging_to_roads_system);
        add_road(&mut app, (10, 40), (60, 40));
        let area = SiteStagingArea { tiles: rect(30, 36, 5, 3), centre: Vec2::new(32.5, 37.5) };
        let works = CorridorWorksSite { owner: OwnerId(2), anchor: Vec2::new(32.5, 40.5) };
        let yard = app.world_mut().spawn((works, area, SiteAccessTrack::default())).id();
        (app, yard)
    }

    fn driveway_asks(app: &mut App) -> Vec<(u8, u64)> {
        use super::super::corridor_link::CorridorLinkCommand;
        app.world_mut()
            .resource_mut::<Messages<CorridorLinkCommand>>()
            .drain()
            .filter_map(|c| match c {
                CorridorLinkCommand::Driveway { owner_slot, site_id, .. } => Some((owner_slot, site_id)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_works_yard_cut_off_by_water_asks_for_one_driveway() {
        let mut water = flat_water();
        water.depth_m[39 * 64 + 32] = 5.0;
        let (mut app, yard) = works_pad_app(water);
        app.update();
        assert!(app.world().get::<SiteAccessTrack>(yard).expect("track").waypoints.is_empty());
        assert_eq!(driveway_asks(&mut app), vec![(2, depot_yard_link_key(yard))]);
        add_road(&mut app, (5, 55), (60, 55));
        app.update();
        assert!(driveway_asks(&mut app).is_empty(), "once a yard");
    }

    #[test]
    fn a_driveway_into_a_works_yard_replaces_its_track() {
        let (mut app, yard) = works_pad_app(flat_water());
        app.update();
        assert!(!app.world().get::<SiteAccessTrack>(yard).expect("track").waypoints.is_empty());
        add_road(&mut app, (31, 38), (31, 40));
        app.update();
        assert!(app.world().get::<SiteAccessTrack>(yard).expect("track").waypoints.is_empty());
        assert!(driveway_asks(&mut app).is_empty(), "the driveway is the way in");
    }

    #[test]
    fn a_yard_a_road_runs_past_asks_for_no_driveway_and_a_far_one_does() {
        use super::super::corridor_link::CorridorLinkCommand;
        let mut app = App::new();
        app.init_resource::<CorridorNetwork>()
            .init_resource::<crate::systems::sim_control::SimStepClock>()
            .add_message::<CorridorLinkCommand>()
            .add_systems(Update, reask_missing_yard_driveways_system);
        // A straight road has a node every 7 to 8 tiles: this yard lies between two of them.
        add_road(&mut app, (128, 128), (165, 128));
        let beside = DepotYard::over(&rect(154, 129, 2, 2)).expect("yard");
        assert!(!yard_has_way_in(beside.lo, beside.hi, app.world().resource::<CorridorNetwork>()));
        app.world_mut().spawn(beside);
        let far = app.world_mut().spawn(DepotYard::over(&rect(140, 134, 2, 2)).expect("yard")).id();
        app.update();
        assert_eq!(driveway_asks(&mut app), vec![(0, depot_yard_link_key(far))]);
    }

    #[test]
    fn a_works_yard_track_runs_from_the_road_through_the_pad_edge() {
        use crate::construction::corridor_works::CorridorWorksSite;
        use crate::economy::logistics::orders::OwnerId;
        let mut net = CorridorNetwork::default();
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let tile = |x, z| crate::strategic::BuildSiteTile { x, z };
        net.add_segment(gravel, tile(10, 40), tile(60, 40)).expect("road");
        let area = SiteStagingArea { tiles: rect(30, 36, 5, 3), centre: Vec2::new(32.5, 37.5) };
        let mut app = App::new();
        app.insert_resource(net)
            .add_message::<super::super::corridor_link::CorridorLinkCommand>()
            .add_systems(Update, link_staging_to_roads_system);
        let anchor = Vec2::new(32.5, 40.5);
        let site = app
            .world_mut()
            .spawn((CorridorWorksSite { owner: OwnerId(0), anchor }, area.clone(), SiteAccessTrack::default()))
            .id();
        app.update();
        let track = app.world().get::<SiteAccessTrack>(site).expect("track");
        assert_eq!(track.waypoints, vec![anchor, Vec2::new(32.5, 38.5), area.centre]);
        assert!(track.tiles.contains(&IVec2::new(32, 39)), "the verge is cleared: {:?}", track.tiles);
    }

    #[test]
    fn a_depot_takes_a_yard_a_road_can_reach_over_a_nearer_one() {
        let depot = IVec2::new(50, 50);
        let flat = |_: &[IVec2]| 0.0;
        let first = choose_level_depot_yard(depot, |_| false, flat).expect("yard");
        let east = |a: &SiteStagingArea| a.centre.x > 53.0;
        assert!(!east(&first));
        assert!(east(&choose_joined_depot_yard(depot, |_| false, flat, east).expect("yard")));
        assert_eq!(choose_joined_depot_yard(depot, |_| false, flat, |_| false), Some(first), "none can: as before");
    }

    #[test]
    fn a_yard_behind_a_wall_of_ground_has_no_way_in() {
        let mut net = CorridorNetwork::default();
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let tile = |x, z| crate::strategic::BuildSiteTile { x, z };
        net.add_segment(gravel, tile(25, 20), tile(25, 45)).expect("road");
        let (lo, hi) = (Vec2::new(12.0, 30.0), Vec2::new(17.0, 33.0));
        let map = UVec2::new(128, 128);
        assert!(driveway_can_be_laid(lo, hi, &net, &|_| 100.0, &|_| 0.0, map));
        let cliff = |p: Vec2| if (19.0..23.0).contains(&p.x) { 1100.0 } else { 100.0 };
        assert!(!driveway_can_be_laid(lo, hi, &net, &cliff, &|_| 0.0, map));
    }

    #[test]
    fn a_yard_gate_meets_the_road_square_on() {
        // The road bends away: its nearest point lies off to the side, but it also crosses straight ahead.
        let mut net = CorridorNetwork::default();
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let tile = |x, z| crate::strategic::BuildSiteTile { x, z };
        net.add_segment(gravel, tile(25, 36), tile(29, 26)).expect("road");
        let (from, to) = yard_way_in(Vec2::new(20.0, 30.0), Vec2::new(23.0, 33.0), &net).expect("way in");
        assert_eq!(from.y, to.y, "straight out: {from} -> {to}");
    }

    #[test]
    fn the_first_plan_near_a_depot_is_its_free_yard_and_the_next_is_billed() {
        use crate::economy::logistics::orders::{HandLaidFirstYard, LogisticsOrderSite, OwnerId, SiteRole};
        let mut app = App::new();
        app.insert_resource(crate::systems::water::WorldStaticWaterDepth {
            width: 64,
            height: 64,
            depth_m: vec![0.0; 64 * 64],
            stamp: 1,
        })
        .init_resource::<LotPlanQueue>()
        .add_message::<super::super::corridor_link::CorridorLinkCommand>()
        .add_systems(Update, (attach_depot_yard_system, lay_lot_plans_system).chain());
        let site = LogisticsOrderSite {
            name: "HQ".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            position_m: Some([20.5 * 16.0, 20.5 * 16.0]),
        };
        let hq = app.world_mut().spawn((site, HandLaidFirstYard { needed: true })).id();
        app.update();
        assert!(app.world().get::<DepotYard>(hq).is_none(), "the player's yard does not lay itself");

        let plan = |x: i32, z: i32, owner_slot| LotPlan { lo: IVec2::new(x, z), hi: IVec2::new(x + 4, z + 3), owner_slot };
        // Over the HQ itself (refused), out of reach, another side's, the first yard, and one more.
        app.world_mut().resource_mut::<LotPlanQueue>().pending =
            vec![plan(18, 19, 0), plan(50, 50, 0), plan(14, 14, 1), plan(24, 20, 0), plan(24, 26, 0)];
        app.update();
        let yard = app.world().get::<DepotYard>(hq).expect("laid at once, nothing hauled");
        assert_eq!(yard_box(yard), (IVec2::new(24, 20), IVec2::new(28, 23)));
        let billed: Vec<IVec2> = app.world().resource::<LotPlanQueue>().waiting.iter().map(|w| w.plan.lo).collect();
        assert_eq!(billed, [IVec2::new(50, 50), IVec2::new(14, 14), IVec2::new(24, 26)]);
    }

    #[test]
    fn a_depot_yard_is_never_put_on_a_road() {
        // Roads all round the near ring: the yard goes further out, fully clear.
        let depot = IVec2::new(50, 50);
        let road = |t: IVec2| (t - depot).abs().max_element() <= 4 && (t.x == 47 || t.x == 53 || t.y == 47 || t.y == 53);
        let yard = choose_depot_yard(depot, road).expect("a clear spot further out");
        assert!(yard.tiles.iter().all(|t| !road(*t)));
        // Nowhere clear: no yard rather than one on the road.
        assert!(choose_depot_yard(depot, |_| true).is_none());
    }

    #[test]
    fn the_first_yard_waits_for_the_bases_first_road_but_not_for_ever() {
        let mut wait = YardWait { since: Some(26), roads_at: 26 };
        assert!(!first_yard_may_be_laid(50, &wait, false), "no road yet");
        // The first road lands just before the wait is over; more follow.
        wait.roads_at = 56;
        assert!(!first_yard_may_be_laid(70, &wait, true), "roads still being laid");
        assert!(first_yard_may_be_laid(76, &wait, true));
        assert!(first_yard_may_be_laid(86, &wait, false), "a base without a road gets its yard too");
        assert!(!first_yard_may_be_laid(500, &YardWait::default(), true), "nothing seen yet");
    }

    #[test]
    fn its_own_driveway_is_not_a_road_over_the_yard() {
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let tile = |x, z| crate::strategic::BuildSiteTile { x, z };
        let (lo, hi) = (Vec2::new(20.0, 30.0), Vec2::new(23.0, 33.0));
        let mut net = CorridorNetwork::default();
        // Driveway: from the yard's edge tile out to a road.
        net.add_segment(gravel.clone(), tile(21, 30), tile(21, 26)).expect("driveway");
        assert!(!road_over_yard(lo, hi, &net));
        // A road that goes on from the driveway's yard node (re-routed through it) is over it.
        let mut rerouted = net.clone();
        rerouted.add_segment(gravel.clone(), tile(21, 30), tile(25, 29)).expect("on from the node");
        assert!(road_over_yard(lo, hi, &rerouted));
        // A road through the middle of the yard is over it.
        net.add_segment(gravel, tile(18, 31), tile(26, 31)).expect("through road");
        assert!(road_over_yard(lo, hi, &net));
    }

    #[test]
    fn a_yard_is_levelled_flush_with_its_road() {
        // Yard ground 20 m, road at 14 m: every yard tile cut 6 m (the grade cap) to the road.
        let tiles = rect(0, 0, 2, 2);
        let cells = level_yard_to(&tiles, |_| Some(20.0), Some(14.0));
        assert_eq!(cells.len(), 4);
        assert!(cells.iter().all(|(_, d)| (*d + 6.0).abs() < 1e-4));
        // Already at the road's height: nothing to do.
        assert!(level_yard_to(&tiles, |_| Some(14.1), Some(14.0)).is_empty());
    }

    fn flat_water() -> crate::systems::water::WorldStaticWaterDepth {
        crate::systems::water::WorldStaticWaterDepth { width: 64, height: 64, depth_m: vec![0.0; 64 * 64], stamp: 1 }
    }

    fn add_road(app: &mut App, a: (u32, u32), b: (u32, u32)) {
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let tile = |(x, z)| crate::strategic::BuildSiteTile { x, z };
        app.world_mut().resource_mut::<CorridorNetwork>().add_segment(gravel, tile(a), tile(b)).expect("road");
    }

    #[test]
    fn a_standing_yard_still_moves_off_a_new_road() {
        use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId, SiteRole};
        let mut app = App::new();
        app.insert_resource(flat_water())
            .init_resource::<CorridorNetwork>()
            .add_message::<super::super::corridor_link::CorridorLinkCommand>()
            .add_systems(Update, attach_depot_yard_system);
        let site = LogisticsOrderSite {
            name: "HQ".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            position_m: Some([20.5 * 16.0, 20.5 * 16.0]),
        };
        let hq = app.world_mut().spawn(site).id();
        app.update();
        app.update();
        let first = app.world().get::<SiteStagingArea>(hq).expect("yard").clone();
        let row = first.centre.y as u32;
        add_road(&mut app, (5, row), (45, row));
        app.update();
        let moved = app.world().get::<SiteStagingArea>(hq).expect("yard");
        assert_ne!(*moved, first);
        let roads = road_and_verge_tiles(Some(app.world().resource::<CorridorNetwork>()));
        assert!(moved.tiles.iter().all(|t| !roads.contains(t)));
    }

    #[test]
    fn yards_are_levelled_again_only_when_a_yard_or_the_roads_change() {
        use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
        use crate::terrain::generation::WorldGenDenseTerrainCache;
        use crate::terrain::ground_deform::GroundDeformQueue;
        let mut app = App::new();
        // Ground rises 1 m a tile eastward.
        app.insert_resource(WorldGenParams { width: 64, height: 64, elevation_range_m: 100.0, ..default() })
            .insert_resource(WorldGenDenseTerrainCache {
                width: 64,
                height: 64,
                elevation: (0..64 * 64).map(|i| (i % 64) as f32 * 0.01).collect(),
                moisture: Vec::new(),
                temperature: Vec::new(),
                family: Vec::new(),
                region_index: Vec::new(),
            })
            .init_resource::<CorridorNetwork>()
            .init_resource::<GroundDeformQueue>()
            .add_systems(Update, grade_depot_yards_system);
        let yard = app.world_mut().spawn(DepotYard::over(&rect(20, 30, 3, 3)).expect("yard")).id();
        let ops = |app: &App| app.world().resource::<GroundDeformQueue>().len();
        app.update();
        app.update();
        assert_eq!(ops(&app), 1);
        add_road(&mut app, (26, 20), (26, 45));
        app.update();
        assert_eq!(ops(&app), 2, "a new road re-levels");
        app.update();
        app.world_mut().entity_mut(yard).insert(DepotYard::over(&rect(20, 36, 3, 3)).expect("yard"));
        app.update();
        assert_eq!(ops(&app), 3, "a moved yard is levelled");
    }

    #[test]
    fn ai_yard_patience_is_counted_once_a_sim_step() {
        use crate::economy::logistics::orders::{LogisticsOrderSimRes, LogisticsSiteRegistry};
        use crate::systems::sim_control::SimStepClock;
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<SimStepClock>()
            .init_resource::<LotPlanQueue>()
            .add_systems(Update, ai_extend_full_yards_system);
        let plan = LotPlan::between(IVec2::new(3, 4), IVec2::new(4, 6), 1);
        app.world_mut().resource_mut::<LotPlanQueue>().accept(plan, YardTier::Gravel, false);
        app.update();
        app.world_mut().resource_mut::<SimStepClock>().steps += AI_LOT_PATIENCE_STEPS;
        app.update();
        let cancels = |app: &mut App| std::mem::take(&mut app.world_mut().resource_mut::<LotPlanQueue>().cancels);
        assert_eq!(cancels(&mut app).len(), 1);
        app.update();
        assert!(cancels(&mut app).is_empty(), "same step: not looked at again");
        app.world_mut().resource_mut::<SimStepClock>().steps += 1;
        app.update();
        assert_eq!(cancels(&mut app).len(), 1);
    }

    #[test]
    fn authored_staging_follows_its_link_and_new_buildings_between_sim_steps() {
        use super::super::corridor_link::{apply_link_command, CorridorLinkBook, CorridorLinkCommand};
        use super::super::studio_entrance::DoorLayout;
        use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, PlannedSite, SiteArchetype, SiteId};
        let origin = BuildSiteTile { x: 10, z: 10 };
        let footprint = FootprintTiles { width: 1, depth: 1 };
        let entrances = DoorLayout::parse(serde_json::json!({"width": 4, "depth": 4, "cells": [], "access": {
            "version": 1, "lot": [0, 0, 4, 4], "doors": [], "ties": [], "routes": [],
            "pads": [], "reserved_open": []
        }}))
        .unwrap()
        .placed(origin, footprint, 0, false)
        .unwrap();
        let path = AuthoredServicePath {
            facing: Vec2::Y,
            waypoints: vec![Vec2::new(20.5, 20.5), Vec2::new(20.5, 24.5)],
            pad_tiles: vec![IVec2::new(20, 24)],
        };
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 7,
            footprint: (Vec2::new(10.0, 10.0), Vec2::new(11.0, 11.0)),
            paths: vec![path],
            blocked: Default::default(),
            reserved: Default::default(),
        });
        let mut app = App::new();
        app.insert_resource(flat_water())
            .insert_resource(crate::terrain::generation::world_generator_enhanced::WorldGenParams::default())
            .insert_resource(book)
            .init_resource::<CorridorNetwork>()
            .init_resource::<crate::systems::sim_control::SimStepClock>()
            .add_message::<CorridorLinkCommand>()
            .add_systems(Update, link_staging_to_roads_system);
        let planned = PlannedSite {
            site_id: SiteId(7),
            origin,
            footprint,
            archetype: SiteArchetype::Factory,
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
        };
        let site = app.world_mut().spawn((planned, entrances)).id();
        app.update();
        assert!(app.world().get::<SiteStagingArea>(site).is_none(), "not linked yet");
        {
            let mut book = app.world_mut().resource_mut::<CorridorLinkBook>();
            book.intents[0].connected = true;
            book.intents[0].authored.as_mut().expect("authored").selected = Some(0);
        }
        app.update();
        app.update();
        assert!(app.world().get::<SiteStagingArea>(site).is_some(), "linked");
        app.world_mut().spawn(SiteFootprint { tiles: vec![IVec2::new(20, 22)], layer: LayerType::Surface });
        app.update();
        assert!(app.world().get::<SiteStagingArea>(site).is_none(), "built over");
    }

    #[test]
    fn a_yard_without_a_road_into_it_gets_road_spans_queued() {
        use crate::construction::corridor_link::{attempt_link_commit, enqueue_driveway, CorridorLinkBook, LinkKind};
        let gravel = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        let mut net = CorridorNetwork::default();
        net.add_segment(
            gravel.clone(),
            crate::strategic::BuildSiteTile { x: 25, z: 20 },
            crate::strategic::BuildSiteTile { x: 25, z: 45 },
        )
        .expect("road");
        let (lo, hi) = (Vec2::new(20.0, 30.0), Vec2::new(23.0, 33.0));
        assert!(!yard_has_way_in(lo, hi, &net));
        // A road ending flush against the yard edge is a way in.
        let mut flush = net.clone();
        flush.add_segment(gravel.clone(), crate::strategic::BuildSiteTile { x: 21, z: 29 }, crate::strategic::BuildSiteTile { x: 21, z: 24 }).expect("spur");
        assert!(yard_has_way_in(lo, hi, &flush));
        let (from, to) = yard_way_in(lo, hi, &net).expect("way in");
        let mut book = CorridorLinkBook::default();
        let kind = LinkKind::Road(crate::infrastructure::RoadTier::Gravel);
        enqueue_driveway(&mut book, 0, 77, (lo, hi), kind, from, to, Vec::new());
        let mut queue = crate::construction::ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &|_| 100.0, &|_| 0.0, UVec2::new(128, 128));
        assert!(n > 0, "the driveway must queue road spans: {:?}", book.intents[0].gaps);
        // Once laid (a road from the yard tile to the road), the yard counts as reached.
        net.add_segment(
            gravel,
            crate::strategic::BuildSiteTile { x: from.x as u32, z: from.y as u32 },
            crate::strategic::BuildSiteTile { x: to.x as u32, z: to.y as u32 },
        )
        .expect("driveway");
        assert!(yard_has_way_in(lo, hi, &net));
    }

    #[test]
    fn yard_driveway_starts_inside_the_yard_and_is_not_already_joined() {
        // Yard x 20..23, z 30..33; road along x = 25 (one verge column at x = 23..24).
        let mut net = CorridorNetwork::default();
        net.add_segment(
            CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 },
            crate::strategic::BuildSiteTile { x: 25, z: 20 },
            crate::strategic::BuildSiteTile { x: 25, z: 45 },
        )
        .expect("segment");
        let (from, to) = yard_way_in(Vec2::new(20.0, 30.0), Vec2::new(23.0, 33.0), &net).expect("way in");
        assert_eq!(from.x, 22.5, "the yard's own east column");
        assert!((to.x - 25.5).abs() < 0.01);
        assert!(
            !super::super::corridor_link::corridor_ends_linked(
                &net,
                from,
                to,
                false,
                super::super::corridor_link::DRIVEWAY_END_REACH_TILES
            ),
            "the driveway must still be built"
        );
    }

    #[test]
    fn pad_faces_the_road_and_sits_outside_the_footprint() {
        let fp = rect(10, 10, 4, 4);
        let area = choose_staging_area(&fp, Some(Vec2::new(30.0, 12.0)), |_| false).expect("pad");
        assert!(area.tiles.iter().all(|t| !fp.contains(t)));
        assert!(area.tiles.iter().all(|t| t.x >= 14), "east side, toward the road: {:?}", area.centre);
    }

    #[test]
    fn a_site_yard_leaves_the_road_before_the_building_free() {
        // A 5x4 building right behind a road along z 9.
        let fp = rect(10, 10, 5, 4);
        let area = choose_staging_area(&fp, Some(Vec2::new(12.0, 9.5)), |t| t.y == 9).expect("pad");
        assert!(area.tiles.iter().all(|t| t.y != 9 && !fp.contains(t)), "{:?}", area.tiles);
        // Water behind it leaves the sides, level with the building's front.
        let area = choose_staging_area(&fp, Some(Vec2::new(12.0, 9.5)), |t| t.y == 9 || t.y > 13).expect("pad");
        assert!(area.tiles.iter().all(|t| (10..=13).contains(&t.y)), "{:?}", area.tiles);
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
    fn depot_yard_sits_off_the_junction_and_its_roads() {
        // Depot on a junction at (10, 10): roads leave west, north and south-east.
        let depot = IVec2::new(10, 10);
        let road = |t: IVec2| {
            (t.y == 10 && t.x <= 10) || (t.x == 10 && t.y >= 10) || (t.x - 10 == 10 - t.y && t.x >= 10)
        };
        let yard = choose_depot_yard(depot, road).expect("yard");
        assert!(yard.tiles.iter().all(|t| !road(*t)), "yard clear of roads: {:?}", yard.tiles);
        assert!(yard.tiles.iter().all(|t| (*t - depot).abs().max_element() >= 2), "yard off the junction");
        assert!(yard.centre.distance(depot.as_vec2() + Vec2::splat(0.5)) <= 5.0, "yard beside the depot");
    }

    fn is_filled_box(tiles: &[IVec2]) -> bool {
        let Some(lo) = tiles.iter().copied().reduce(IVec2::min) else { return false };
        let size = tiles.iter().copied().fold(lo, IVec2::max) - lo + IVec2::ONE;
        let own: std::collections::HashSet<_> = tiles.iter().collect();
        own.len() == tiles.len() && tiles.len() as i32 == size.x * size.y
    }

    /// Number of yards, after checking that each one's box and bays lie on exactly its own tiles.
    fn yards_on_their_ground(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut yards = world.query::<(&DepotYard, Option<&SiteStagingArea>)>();
        let mut n = 0;
        for (yard, area) in yards.iter(world) {
            let area = area.expect("a yard has its tiles");
            assert!(is_filled_box(&area.tiles), "{:?}", area.tiles);
            assert_eq!(DepotYard::over(&area.tiles).as_ref(), Some(yard));
            n += 1;
        }
        n
    }

    /// S5 of `src/dev/handoff/inv_domain_v1.md`, for every writer in this file: yard laid by itself,
    /// first yard by hand, grown yard, truck lot, and yards put back by a load.
    #[test]
    fn a_yard_and_its_tiles_are_the_same_ground_whoever_lays_it() {
        use super::super::bridges::BridgeBook;
        use super::super::corridor_works::{register_corridor_works_system, CorridorWorksBook};
        use crate::economy::logistics::orders::{HandLaidFirstYard, LogisticsOrderSite, OwnerId, SiteRole};
        let mut app = App::new();
        app.insert_resource(flat_water())
            .init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<LotPlanQueue>()
            .init_resource::<SavedYardQueue>()
            .add_message::<super::super::corridor_link::CorridorLinkCommand>()
            .add_systems(
                Update,
                (
                    restore_saved_yards_system,
                    attach_depot_yard_system,
                    lay_lot_plans_system,
                    register_corridor_works_system,
                )
                    .chain(),
            );
        let depot = |name: &str, tile: f32| LogisticsOrderSite {
            name: name.into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            position_m: Some([(tile + 0.5) * 16.0; 2]),
        };
        let hq = app.world_mut().spawn(depot("HQ", 20.0)).id();
        app.world_mut().spawn((depot("HQ 2", 45.0), HandLaidFirstYard { needed: true }));
        app.update();
        assert_eq!(yards_on_their_ground(&mut app), 1, "the first depot's own");

        let plan = |lo: IVec2, hi: IVec2| LotPlan { lo, hi, owner_slot: 0 };
        let ask = |app: &mut App, plans: Vec<LotPlan>| app.world_mut().resource_mut::<LotPlanQueue>().pending = plans;
        ask(&mut app, vec![plan(IVec2::new(49, 45), IVec2::new(53, 48))]);
        app.update();
        assert_eq!(yards_on_their_ground(&mut app), 2, "and one laid by hand");

        let (lo, hi) = yard_box(app.world().get::<DepotYard>(hq).expect("yard"));
        let row = plan(IVec2::new(lo.x, hi.y), hi + IVec2::Y);
        ask(&mut app, vec![row, plan(IVec2::new(5, 50), IVec2::new(8, 52))]);
        app.update();
        assert_eq!(app.world().resource::<LotPlanQueue>().waiting.len(), 2, "both are billed");
        for works in app.world_mut().resource_mut::<CorridorWorksBook>().works.values_mut() {
            works.closed = true;
        }
        app.update();
        assert_eq!(yards_on_their_ground(&mut app), 3, "a truck lot is new");
        assert_eq!(yard_box(app.world().get::<DepotYard>(hq).expect("yard")), (lo, hi + IVec2::Y), "the yard grew");

        app.insert_resource(SavedYardQueue {
            lots: Some(vec![(plan(IVec2::new(30, 50), IVec2::new(33, 53)), YardTier::Gravel)]),
            waiting: Vec::new(),
            yards: vec![DepotYardPlan {
                owner_slot: 0,
                depot: "HQ".into(),
                depot_tile: IVec2::new(20, 20),
                lo,
                hi,
                tier: YardTier::Gravel,
            }],
        });
        app.update();
        assert_eq!(yards_on_their_ground(&mut app), 2, "the saved lot and yard; the other depot waits again");
        assert_eq!(yard_box(app.world().get::<DepotYard>(hq).expect("yard")), (lo, hi));
    }

    /// S6: bays are laid over the outer box, so ground with a hole or a notch would give bays on
    /// tiles the yard does not own.
    #[test]
    fn a_yard_is_one_filled_box_however_broken_the_ground() {
        assert!(!is_filled_box(&[IVec2::ZERO, IVec2::X, IVec2::Y]), "an L is no yard");
        let depot = IVec2::new(50, 50);
        for gap in 2..12 {
            let bad = |t: IVec2| (t.x * 7 + t.y * 3).rem_euclid(gap * 5) == 0;
            for (_, area) in ranked_depot_yards(depot, bad, |_| 0.0) {
                assert!(is_filled_box(&area.tiles) && !area.tiles.iter().any(|t| bad(*t)), "{:?}", area.tiles);
            }
            if let Some(area) = choose_staging_area(&rect(10, 10, gap, 4), None, bad) {
                assert!(is_filled_box(&area.tiles), "{:?}", area.tiles);
            }
        }
        let yard = LotPlan::between(IVec2::new(4, 9), IVec2::new(1, 7), 0);
        let row = LotPlan::between(IVec2::new(1, 10), IVec2::new(4, 11), 0);
        let (lo, hi) = grown_box((yard.lo, yard.hi), &row).expect("squares off");
        assert!([yard, row, LotPlan { lo, hi, owner_slot: 0 }].iter().all(|p| is_filled_box(&p.tiles())));
    }

    /// S9 (H2): pads keep off buildings and other pads while a side is free.
    #[test]
    fn pads_of_close_buildings_miss_the_buildings_and_each_other() {
        // Neighbour to the east, on the side of the road; then two buildings that both want the
        // gap between them, with water before and behind.
        let cases = [((10, 15), ((40, 0), (40, 60)), false), ((10, 17), ((15, 30), (15, 60)), true)];
        for ((first, second), road, river) in cases {
            let mut water = flat_water();
            if river {
                for (i, d) in water.depth_m.iter_mut().enumerate() {
                    if !(10..14).contains(&(i / 64)) {
                        *d = 5.0;
                    }
                }
            }
            let mut app = App::new();
            app.insert_resource(water)
                .init_resource::<CorridorNetwork>()
                .add_systems(Update, attach_site_staging_area_system);
            add_road(&mut app, road.0, road.1);
            let building = |x| SiteFootprint { tiles: rect(x, 10, 4, 4), layer: crate::strategic::LayerType::Surface };
            app.world_mut().spawn(building(first));
            app.world_mut().spawn(building(second));
            app.update();
            let world = app.world_mut();
            let mut sites = world.query::<(&SiteFootprint, &SiteStagingArea)>();
            let mut seen = std::collections::HashSet::new();
            let mut n = 0;
            for (footprint, pad) in sites.iter(world) {
                n += 1;
                for t in footprint.tiles.iter().chain(&pad.tiles) {
                    assert!(seen.insert(*t), "{t} is taken twice; pad {:?}, river {river}", pad.tiles);
                }
            }
            assert_eq!(n, 2, "each building has a pad");
        }
    }

    #[test]
    fn yard_bays_fill_rows_inside_the_yard() {
        let lot = DepotYard::over(&rect(20, 30, 3, 3)).expect("lot");
        assert_eq!(lot.bays.len(), 2 * 8, "8 bays of 6 m across 48 m, two rows; the back row stores stock");
        assert_eq!((lot.store_lo, lot.store_hi), (Vec2::new(20.0, 32.0), Vec2::new(23.0, 33.0)));
        for b in &lot.bays {
            assert!(b.x - YARD_BAY_W / 2.0 >= lot.lo.x - 1e-4 && b.x + YARD_BAY_W / 2.0 <= lot.hi.x + 1e-4);
            assert!(b.y - YARD_BAY_L / 2.0 >= lot.lo.y && b.y + YARD_BAY_L / 2.0 <= lot.hi.y);
        }
    }

    #[test]
    fn yard_is_levelled_to_its_mean_height() {
        let tiles = rect(0, 0, 3, 3);
        // Bottom row a 3 m step up (the block trucks sank into).
        let ground = |t: IVec2| Some(if t.y == 2 { 103.0 } else { 100.0 });
        let cells = level_yard(&tiles, ground);
        assert_eq!(cells.len(), 9);
        let after = |t: IVec2| ground(t).unwrap() + cells.iter().find(|c| c.0 == t).map_or(0.0, |c| c.1);
        assert!(tiles.iter().all(|t| (after(*t) - 101.0).abs() < 1e-3));
    }

    #[test]
    fn track_joins_pad_to_road_node_tile_by_tile() {
        let tiles = track_tiles(Vec2::new(2.5, 2.5), Vec2::new(8.5, 2.5));
        assert_eq!(tiles.first(), Some(&IVec2::new(2, 2)));
        assert_eq!(tiles.last(), Some(&IVec2::new(8, 2)));
        assert_eq!(tiles.len(), 7);
    }
}


// ---------------------------------------------------------------------------------------------
// Truck lots (PLAN-TRUCK-YARDS TY-2 / TY-3 / TY-4): painted by the player or asked for by the AI,
// laid here (sole writer of yards and lots).
// ---------------------------------------------------------------------------------------------

/// Biggest lot one plan lays (tiles a side).
pub const LOT_MAX_SIDE: i32 = 12;

/// A lot that belongs to no depot: its own pad and bays, its own driveway. Parks trucks for the
/// depot whose yard it touches (TY-4).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TruckLot {
    pub owner_slot: u8,
}

/// One lot to lay: tiles `[lo, hi)` (tile coords, `hi` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LotPlan {
    pub lo: IVec2,
    pub hi: IVec2,
    pub owner_slot: u8,
}

impl LotPlan {
    /// Plan over the box spanned by two corner tiles (either order).
    #[must_use]
    pub fn between(a: IVec2, b: IVec2, owner_slot: u8) -> Self {
        Self { lo: a.min(b), hi: a.max(b) + IVec2::ONE, owner_slot }
    }

    #[must_use]
    pub fn tiles(&self) -> Vec<IVec2> {
        (self.lo.y..self.hi.y).flat_map(|z| (self.lo.x..self.hi.x).map(move |x| IVec2::new(x, z))).collect()
    }

    #[must_use]
    pub fn size(&self) -> IVec2 {
        self.hi - self.lo
    }

    #[must_use]
    pub fn tile_count(&self) -> u32 {
        let s = self.size().max(IVec2::ZERO);
        (s.x * s.y) as u32
    }
}

/// Surface of a depot yard or truck lot. A yard without this component is gravel.
#[derive(
    Component, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum YardTier {
    #[default]
    Gravel,
    Paved,
}

impl YardTier {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Gravel => "gravel",
            Self::Paved => "paved",
        }
    }

    /// What the tier gives, for the yard card.
    #[must_use]
    pub fn gives(self) -> &'static str {
        match self {
            Self::Gravel => "Parking bays",
            Self::Paved => "A paved surface; trucks load and unload in 20% less time",
        }
    }
}

/// `per_tile` prices over `tiles` tiles.
fn price(per_tile: &[(String, u32)], tiles: u32) -> Vec<(String, u32)> {
    per_tile.iter().map(|(cargo, n)| (cargo.clone(), n * tiles)).collect()
}

/// What laying `plan` with a `tier` surface costs (cargo, units).
#[must_use]
pub fn lot_bill(plan: &LotPlan, tier: YardTier) -> Vec<(String, u32)> {
    let prices = &crate::infrastructure::road_tier_table().truck_lot;
    price(if tier == YardTier::Paved { &prices.paved_per_tile } else { &prices.gravel_per_tile }, plan.tile_count())
}

/// What paving `tiles` gravel tiles costs: the difference between the two surfaces.
#[must_use]
pub fn pave_bill(tiles: u32) -> Vec<(String, u32)> {
    let prices = &crate::infrastructure::road_tier_table().truck_lot;
    let laid = |cargo: &str| prices.gravel_per_tile.iter().find(|(c, _)| c == cargo).map_or(0, |(_, n)| *n);
    let extra: Vec<(String, u32)> = prices
        .paved_per_tile
        .iter()
        .map(|(cargo, n)| (cargo.clone(), n.saturating_sub(laid(cargo))))
        .filter(|(_, n)| *n > 0)
        .collect();
    price(&extra, tiles)
}

/// A bill as the player reads it ("90 Gravel, 18 Cement").
#[must_use]
pub fn bill_text(bill: &[(String, u32)]) -> String {
    bill.iter().map(|(cargo, n)| format!("{n} {cargo}")).collect::<Vec<_>>().join(", ")
}

/// Lot work waiting for its material ([`super::corridor_works`] hauls it): a new lot, or the
/// paving of a yard that stays in use meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitingLot {
    /// Row in the works book.
    pub works_id: u32,
    /// The lot to lay, or the box of the yard to pave.
    pub plan: LotPlan,
    /// Surface it is billed for.
    pub tier: YardTier,
    /// Paves a yard that stands already.
    pub upgrade: bool,
    /// Called off: held until what was delivered is back in its owner's stock.
    pub closing: bool,
}

impl WaitingLot {
    #[must_use]
    pub fn owner(&self) -> crate::economy::logistics::orders::OwnerId {
        crate::economy::logistics::orders::OwnerId(self.plan.owner_slot)
    }

    /// Where its material is unloaded (tile units): the middle of its own ground.
    #[must_use]
    pub fn anchor(&self) -> Vec2 {
        (self.plan.lo.as_vec2() + self.plan.hi.as_vec2()) * 0.5
    }

    /// Name of its works site. The same in every session, so a loaded game finds the material
    /// already delivered there.
    #[must_use]
    pub fn site_name(&self) -> String {
        format!("{} {},{}", if self.upgrade { "Paving" } else { "Truck lot" }, self.plan.lo.x, self.plan.lo.y)
    }

    #[must_use]
    pub fn bill(&self) -> Vec<(String, u32)> {
        if self.upgrade { pave_bill(self.plan.tile_count()) } else { lot_bill(&self.plan, self.tier) }
    }
}

/// Works row ids of lots start here, clear of network segment ids.
const LOT_WORKS_ID_BASE: u32 = 1 << 31;

/// Whether a works row belongs to a truck lot, not to a line.
#[must_use]
pub fn is_lot_works(id: u32) -> bool {
    id >= LOT_WORKS_ID_BASE
}

/// Lot plans and requests for the owner (tool, yard card, AI overflow), and the lots it has taken
/// on that wait for material.
#[derive(Resource, Debug, Default)]
pub struct LotPlanQueue {
    pub pending: Vec<LotPlan>,
    /// Yards to pave, as the box each has now.
    pub upgrades: Vec<LotPlan>,
    /// Works ids of waiting lots to call off.
    pub cancels: Vec<u32>,
    /// Taken on, not laid yet: no bays or driveway. Written by the yard owner only.
    pub waiting: Vec<WaitingLot>,
    /// What had been delivered when the game was saved, for waiting lots that came from a save (by
    /// works id): their works rows start from it.
    pub delivered_before: std::collections::BTreeMap<u32, Vec<(String, f32)>>,
    /// Lots taken on so far (works row ids).
    accepted: u32,
}

impl LotPlanQueue {
    /// Take on checked work; it is done once its bill has arrived.
    pub(crate) fn accept(&mut self, plan: LotPlan, tier: YardTier, upgrade: bool) {
        self.waiting.push(WaitingLot {
            works_id: LOT_WORKS_ID_BASE + self.accepted,
            plan,
            tier,
            upgrade,
            closing: false,
        });
        self.accepted += 1;
    }

    /// Put a loaded save's waiting lots in place of the ones here.
    fn replace(&mut self, waiting: Vec<(WaitingLot, Vec<(String, f32)>)>) {
        self.pending.clear();
        self.upgrades.clear();
        self.cancels.clear();
        self.waiting.clear();
        self.delivered_before.clear();
        for (lot, delivered) in waiting {
            self.accept(lot.plan, lot.tier, lot.upgrade);
            if let Some(last) = self.waiting.last_mut() {
                last.closing = lot.closing;
                self.delivered_before.insert(last.works_id, delivered);
            }
        }
    }

    /// Tiles held for lots that are not laid yet.
    pub fn waiting_tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.waiting.iter().filter(|w| !w.upgrade).flat_map(|w| w.plan.tiles())
    }

    /// Whether the yard with this box is being paved.
    #[must_use]
    pub fn paving(&self, (lo, hi): (IVec2, IVec2)) -> bool {
        self.waiting.iter().any(|w| w.upgrade && (w.plan.lo, w.plan.hi) == (lo, hi))
    }

    /// Whether a lot that would grow the yard with this box is waiting for its material.
    #[must_use]
    pub fn building_onto(&self, yard: (IVec2, IVec2)) -> bool {
        self.waiting.iter().any(|w| !w.upgrade && grown_box(yard, &w.plan).is_some())
    }

    fn is_idle(&self) -> bool {
        self.pending.is_empty() && self.upgrades.is_empty() && self.cancels.is_empty() && self.waiting.is_empty()
    }
}

/// Why a lot plan cannot be laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LotProblem {
    TooBig,
    /// This many tiles are on water, a road or its verge, a building or another lot.
    Blocked(usize),
}

/// Check a plan: at most [`LOT_MAX_SIDE`] a side, every tile free (`blocked` says which are not).
pub fn lot_plan_problem(plan: &LotPlan, blocked: impl Fn(IVec2) -> bool) -> Option<LotProblem> {
    let s = plan.size();
    if s.x < 1 || s.y < 1 || s.x > LOT_MAX_SIDE || s.y > LOT_MAX_SIDE {
        return Some(LotProblem::TooBig);
    }
    let n = plan.tiles().into_iter().filter(|t| blocked(*t)).count();
    (n > 0).then_some(LotProblem::Blocked(n))
}

/// Integer box of a yard (`[lo, hi)` tiles).
pub(crate) fn yard_box(y: &DepotYard) -> (IVec2, IVec2) {
    (y.lo.floor().as_ivec2(), y.hi.ceil().as_ivec2())
}

/// The union of a yard box and a plan when it is itself a box (same span along one side, touching
/// along the other): the yard grows into it (TY-3).
#[must_use]
pub fn grown_box(yard: (IVec2, IVec2), plan: &LotPlan) -> Option<(IVec2, IVec2)> {
    let (lo, hi) = yard;
    let same_x = lo.x == plan.lo.x && hi.x == plan.hi.x;
    let same_z = lo.y == plan.lo.y && hi.y == plan.hi.y;
    let touch_z = plan.lo.y == hi.y || plan.hi.y == lo.y;
    let touch_x = plan.lo.x == hi.x || plan.hi.x == lo.x;
    ((same_x && touch_z) || (same_z && touch_x)).then(|| (lo.min(plan.lo), hi.max(plan.hi)))
}

/// Whether two boxes share an edge or overlap (1-tile slack): a lot that touches a yard parks
/// trucks for it.
#[must_use]
pub fn boxes_touch(a: (Vec2, Vec2), b: (Vec2, Vec2)) -> bool {
    a.0.x <= b.1.x + 0.01 && b.0.x <= a.1.x + 0.01 && a.0.y <= b.1.y + 0.01 && b.0.y <= a.1.y + 0.01
}

/// Bays a depot parks trucks in: its own yard's, then those of every truck lot touching it (TY-4).
#[must_use]
pub fn site_bays<'a>(yard: &DepotYard, lots: impl Iterator<Item = &'a DepotYard>) -> Vec<Vec2> {
    let mut out = yard.bays.clone();
    for l in lots {
        if boxes_touch((yard.lo, yard.hi), (l.lo, l.hi)) {
            out.extend(l.bays.iter().copied());
        }
    }
    out
}

/// The yard `plan` squares off, if any: its entity, the box it grows to and its surface.
#[must_use]
pub fn grow_target<'a>(
    plan: &LotPlan,
    yards: impl Iterator<Item = (Entity, &'a DepotYard, Option<&'a YardTier>)>,
) -> Option<(Entity, (IVec2, IVec2), YardTier)> {
    yards
        .filter_map(|(e, y, tier)| Some((e, grown_box(yard_box(y), plan)?, tier.copied().unwrap_or_default())))
        .next()
}

/// What stands on the ground a lot may want (construction domain, read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct LotGround<'w, 's> {
    water: WaterTileProbe<'w>,
    network: Option<Res<'w, CorridorNetwork>>,
    footprints: Query<'w, 's, &'static SiteFootprint>,
    pads: Query<'w, 's, (&'static SiteStagingArea, Option<&'static super::corridor_works::CorridorWorksSite>)>,
    yardless: Query<
        'w,
        's,
        (Entity, &'static crate::economy::logistics::orders::LogisticsOrderSite),
        (Without<DepotYard>, Without<SiteFootprint>, Without<super::corridor_works::CorridorWorksSite>),
    >,
}

/// A plan this near a depot (tiles, from the depot to the plan's edge) can be its first yard. The
/// automatic chooser looks about as far.
pub const FIRST_YARD_REACH_TILES: f32 = 16.0;

/// What a plan is to its owner's nearest depot without a yard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstYard {
    /// Every depot has its yard: an ordinary, billed lot.
    NotNeeded,
    /// A depot has none, but the plan is out of its reach: billed too.
    TooFar,
    /// The first yard of this depot: free, since no truck exists yet to haul its gravel.
    Of(Entity),
}

impl LotGround<'_, '_> {
    /// Tiles of roads and their verges, buildings, yards and pads. The pads `waiting` lots unload
    /// on are left out: they stand on the lots' own ground.
    pub(super) fn taken(&self, waiting: &[WaitingLot]) -> std::collections::HashSet<IVec2> {
        let mut out = road_and_verge_tiles(self.network.as_deref());
        out.extend(self.footprints.iter().flat_map(|f| f.tiles.iter().copied()));
        for (pad, works) in &self.pads {
            let own = works.is_some_and(|s| waiting.iter().any(|w| w.anchor() == s.anchor && w.owner() == s.owner));
            if !own {
                out.extend(pad.tiles.iter().copied());
            }
        }
        out
    }

    /// Off the map or under water.
    pub(super) fn unusable(&self, t: IVec2) -> bool {
        t.x < 0 || t.y < 0 || (self.water.ready() && self.water.is_water(t.x, t.y))
    }

    /// Whether `plan` is the first yard of a depot of its owner; depots in `served` have theirs.
    pub(super) fn first_yard(&self, plan: &LotPlan, served: &[Entity]) -> FirstYard {
        let (lo, hi) = (plan.lo.as_vec2(), plan.hi.as_vec2());
        self.yardless
            .iter()
            .filter(|(e, site)| {
                site.role == crate::economy::logistics::orders::SiteRole::Depot
                    && site.owner.0 == plan.owner_slot
                    && !served.contains(e)
            })
            .filter_map(|(e, site)| {
                let at = site_tile(site)?.as_vec2() + 0.5;
                Some((at.distance(at.clamp(lo, hi)), e))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(FirstYard::NotNeeded, |(away, e)| {
                if away <= FIRST_YARD_REACH_TILES { FirstYard::Of(e) } else { FirstYard::TooFar }
            })
    }

    /// What is wrong with `plan` on this ground.
    pub(super) fn problem(&self, plan: &LotPlan, taken: &std::collections::HashSet<IVec2>) -> Option<LotProblem> {
        // The point a depot's roads start from, and the tiles round it, stay clear.
        let depots: Vec<IVec2> = self
            .yardless
            .iter()
            .filter(|(_, site)| site.role == crate::economy::logistics::orders::SiteRole::Depot)
            .filter_map(|(_, site)| site_tile(site))
            .collect();
        lot_plan_problem(plan, |t| {
            if depots.iter().any(|d| (t - *d).abs().max_element() <= 1) {
                return true;
            }
            self.unusable(t) || taken.contains(&t)
        })
    }
}

/// Frames between two looks at whether something took a waiting lot's ground.
const LOT_GROUND_CHECK_FRAMES: u32 = 60;

/// Sole writer of lots and of what they wait for. A queued plan on free ground is taken on and
/// billed as works; once its material is there it is laid: a plan that squares off a yard of the
/// same surface grows it (bays re-laid over the whole box, levelled again); any other becomes a
/// standalone [`TruckLot`] with its own gravel driveway. A paved yard only changes its surface.
/// Work that is cancelled, or whose ground was taken, stays until its material is back in stock.
/// The first plan near a depot without a yard is that depot's yard, laid at once and free
/// ([`FirstYard`]).
pub fn lay_lot_plans_system(
    mut commands: Commands,
    mut queue: ResMut<LotPlanQueue>,
    yards: Query<(Entity, &DepotYard, Option<&YardTier>)>,
    ground: LotGround,
    works: Option<Res<super::corridor_works::CorridorWorksBook>>,
    saved: Option<Res<SavedYardQueue>>,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
    mut unchecked_frames: Local<u32>,
) {
    if queue.is_idle() || !ground.water.ready() {
        return;
    }
    if !queue.cancels.is_empty() {
        let ids = std::mem::take(&mut queue.cancels);
        for lot in queue.waiting.iter_mut().filter(|w| ids.contains(&w.works_id)) {
            lot.closing = true;
        }
    }
    let settled = |w: &WaitingLot| w.closing && works.as_ref().is_some_and(|b| b.returned.contains(&w.works_id));
    if queue.waiting.iter().any(settled) {
        queue.waiting.retain(|w| !settled(w));
    }
    let supplied = |w: &WaitingLot| {
        !w.closing && works.as_ref().and_then(|b| b.works.get(&w.works_id)).is_some_and(|row| row.closed)
    };
    *unchecked_frames += 1;
    if queue.pending.is_empty()
        && queue.upgrades.is_empty()
        && !queue.waiting.iter().any(supplied)
        && *unchecked_frames < LOT_GROUND_CHECK_FRAMES
    {
        return;
    }
    *unchecked_frames = 0;

    let mut taken = ground.taken(&queue.waiting);
    let (mut done, mut given_up) = (Vec::new(), Vec::new());
    let mut grown: Vec<Entity> = Vec::new();
    for &lot in queue.waiting.iter().filter(|w| !w.closing) {
        let plan = lot.plan;
        if lot.upgrade {
            match yards.iter().find(|(_, y, _)| yard_box(y) == (plan.lo, plan.hi)) {
                Some((e, ..)) if supplied(&lot) => {
                    commands.entity(e).try_insert(lot.tier);
                    done.push(lot.works_id);
                }
                Some(_) => {}
                // A loaded base is placed some frames after its save was read.
                None if saved.as_ref().is_some_and(|s| !s.yards.is_empty()) => {}
                None => given_up.push(lot.works_id),
            }
            continue;
        }
        if let Some(problem) = ground.problem(&plan, &taken) {
            info!(target: "construction::lots", "lot {:?}..{:?} given up: {problem:?}", plan.lo, plan.hi);
            given_up.push(lot.works_id);
            continue;
        }
        if !supplied(&lot) {
            continue;
        }
        // One surface per yard, and a yard being paved keeps the box its bill was made for.
        let open = yards
            .iter()
            .filter(|(_, y, tier)| tier.copied().unwrap_or_default() == lot.tier && !queue.paving(yard_box(y)));
        if let Some((e, (lo, hi), _)) = grow_target(&plan, open) {
            // A second row on the same yard waits until the first one shows.
            if grown.contains(&e) {
                continue;
            }
            let tiles = LotPlan { lo, hi, owner_slot: plan.owner_slot }.tiles();
            if let Some(next) = DepotYard::over(&tiles) {
                let centre = (lo.as_vec2() + hi.as_vec2()) * 0.5;
                commands.entity(e).try_insert((SiteStagingArea { tiles, centre }, next));
            }
            grown.push(e);
            done.push(lot.works_id);
            info!(target: "construction::lots", "yard grown to {lo:?}..{hi:?}");
            continue;
        }
        done.push(lot.works_id);
        let tiles = plan.tiles();
        let Some(yard) = DepotYard::over(&tiles) else { continue };
        let (lot_lo, lot_hi) = (yard.lo, yard.hi);
        let way_in = ground.network.as_deref().and_then(|n| yard_way_in(lot_lo, lot_hi, n));
        let e = commands
            .spawn((
                TruckLot { owner_slot: plan.owner_slot },
                SiteStagingArea { tiles, centre: lot.anchor() },
                yard,
                lot.tier,
            ))
            .id();
        if let Some((from, to)) = way_in {
            driveways.write(super::corridor_link::CorridorLinkCommand::Driveway {
                owner_slot: plan.owner_slot,
                site_id: depot_yard_link_key(e),
                footprint: (lot_lo, lot_hi),
                kind: super::corridor_link::LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
                from,
                to,
                painted_approaches: Vec::new(),
            });
        }
        info!(target: "construction::lots", "truck lot laid {:?}..{:?}", plan.lo, plan.hi);
    }

    if !queue.pending.is_empty() {
        taken.extend(queue.waiting_tiles());
        for plan in std::mem::take(&mut queue.pending) {
            if let Some(problem) = ground.problem(&plan, &taken) {
                info!(target: "construction::lots", "lot {:?}..{:?} not laid: {problem:?}", plan.lo, plan.hi);
                continue;
            }
            taken.extend(plan.tiles());
            if let FirstYard::Of(depot) = ground.first_yard(&plan, &grown) {
                let tiles = plan.tiles();
                let Some(yard) = DepotYard::over(&tiles) else { continue };
                let centre = (yard.lo + yard.hi) * 0.5;
                let way_in = ground.network.as_deref().and_then(|n| yard_way_in(yard.lo, yard.hi, n));
                if let Some((from, to)) = way_in {
                    driveways.write(super::corridor_link::CorridorLinkCommand::Driveway {
                        owner_slot: plan.owner_slot,
                        site_id: depot_yard_link_key(depot),
                        footprint: (yard.lo, yard.hi),
                        kind: super::corridor_link::LinkKind::Road(crate::infrastructure::RoadTier::Gravel),
                        from,
                        to,
                        painted_approaches: Vec::new(),
                    });
                }
                commands.entity(depot).try_insert((
                    SiteStagingArea { tiles, centre },
                    yard,
                    YardTier::default(),
                    SiteAccessTrack::default(),
                ));
                grown.push(depot);
                info!(target: "construction::lots", "first yard laid {:?}..{:?}", plan.lo, plan.hi);
                continue;
            }
            // An extension is billed for the surface of the yard it joins.
            let tier = grow_target(&plan, yards.iter()).map_or(YardTier::default(), |(_, _, tier)| tier);
            queue.accept(plan, tier, false);
        }
    }
    if !queue.upgrades.is_empty() {
        for plan in std::mem::take(&mut queue.upgrades) {
            let yard_box_now = (plan.lo, plan.hi);
            let gravel = yards
                .iter()
                .any(|(_, y, tier)| yard_box(y) == yard_box_now && tier.copied().unwrap_or_default() == YardTier::Gravel);
            if gravel && !queue.paving(yard_box_now) {
                queue.accept(plan, YardTier::Paved, true);
            }
        }
    }
    if !done.is_empty() {
        queue.waiting.retain(|w| !done.contains(&w.works_id));
    }
    if !given_up.is_empty() {
        for lot in queue.waiting.iter_mut().filter(|w| given_up.contains(&w.works_id)) {
            lot.closing = true;
        }
    }
}

/// A depot's yard as a save has it, matched to its depot by owner, name and tile (entities change
/// between sessions). Yard tiles `[lo, hi)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepotYardPlan {
    pub owner_slot: u8,
    pub depot: String,
    pub depot_tile: IVec2,
    pub lo: IVec2,
    pub hi: IVec2,
    pub tier: YardTier,
}

impl DepotYardPlan {
    /// The plan of a yard `depot` has now (`None` for a depot without an explicit position).
    #[must_use]
    pub fn of(depot: &crate::economy::logistics::orders::LogisticsOrderSite, yard: &DepotYard, tier: YardTier) -> Option<Self> {
        let (lo, hi) = yard_box(yard);
        Some(Self { owner_slot: depot.owner.0, depot: depot.name.clone(), depot_tile: site_tile(depot)?, lo, hi, tier })
    }

    fn belongs_to(&self, depot: &crate::economy::logistics::orders::LogisticsOrderSite) -> bool {
        depot.role == crate::economy::logistics::orders::SiteRole::Depot
            && depot.owner.0 == self.owner_slot
            && depot.name == self.depot
            && site_tile(depot) == Some(self.depot_tile)
    }
}

/// Tile an order site stands on.
fn site_tile(site: &crate::economy::logistics::orders::LogisticsOrderSite) -> Option<IVec2> {
    let at = Vec2::from(site.position_m?) / crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    Some(at.floor().as_ivec2())
}

/// Lots and yards of a loaded save, waiting for [`restore_saved_yards_system`].
#[derive(Resource, Debug, Default)]
pub struct SavedYardQueue {
    /// Every truck lot of the save; `None` when there is nothing to restore.
    pub lots: Option<Vec<(LotPlan, YardTier)>>,
    /// Lots and pavings of the save still short of material, with what was delivered for each
    /// (cargo, units); taken over with `lots`.
    pub waiting: Vec<(WaitingLot, Vec<(String, f32)>)>,
    /// Yards whose depot does not stand yet (bases are placed some frames after a load).
    pub yards: Vec<DepotYardPlan>,
}

/// Put a loaded save's lots and yards back as they were, without the checks and costs of laying
/// new ones. Lots the save does not have go. No driveway is asked for here: the saved road usually
/// stands, and [`reask_missing_yard_driveways_system`] asks for any yard no road reaches.
pub fn restore_saved_yards_system(
    mut commands: Commands,
    mut saved: ResMut<SavedYardQueue>,
    plans: Option<ResMut<LotPlanQueue>>,
    lots: Query<(Entity, &TruckLot, &DepotYard)>,
    depots: Query<(Entity, &crate::economy::logistics::orders::LogisticsOrderSite, Option<&DepotYard>), Without<TruckLot>>,
    by_hand: Query<(), With<crate::economy::logistics::orders::HandLaidFirstYard>>,
) {
    if saved.lots.is_none() && saved.yards.is_empty() {
        return;
    }
    let laid = |lo: IVec2, hi: IVec2| {
        let tiles = LotPlan { lo, hi, owner_slot: 0 }.tiles();
        let yard = DepotYard::over(&tiles)?;
        Some((SiteStagingArea { tiles, centre: (lo.as_vec2() + hi.as_vec2()) * 0.5 }, yard))
    };
    if let Some(mut missing) = saved.lots.take() {
        // Plans still waiting belong to the replaced world.
        if let Some(mut plans) = plans {
            plans.replace(std::mem::take(&mut saved.waiting));
        }
        for (e, lot, yard) in &lots {
            let (lo, hi) = yard_box(yard);
            // A lot the save also has stays: its driveway request is keyed by its entity.
            match missing.iter().position(|(p, _)| *p == LotPlan { lo, hi, owner_slot: lot.owner_slot }) {
                Some(i) => {
                    let (_, tier) = missing.swap_remove(i);
                    commands.entity(e).try_insert(tier);
                }
                None => commands.entity(e).despawn(),
            }
        }
        // Saved before its owner laid the first yard: the trucks of that save wait for it again.
        for (e, site, yard) in &depots {
            let kept = saved.yards.iter().any(|p| p.owner_slot == site.owner.0 && p.depot == site.name);
            if yard.is_some() && by_hand.contains(e) && !kept {
                commands
                    .entity(e)
                    .remove::<(DepotYard, SiteStagingArea, SiteAccessTrack, YardTier)>()
                    .try_insert(crate::economy::logistics::orders::HandLaidFirstYard { needed: true });
            }
        }
        for (plan, tier) in missing {
            if let Some((area, yard)) = laid(plan.lo, plan.hi) {
                commands.spawn((TruckLot { owner_slot: plan.owner_slot }, area, yard, tier));
            }
        }
    }
    saved.yards.retain(|plan| {
        let Some((e, _, now)) = depots.iter().find(|(_, site, _)| plan.belongs_to(site)) else {
            return true;
        };
        commands.entity(e).try_insert(plan.tier);
        if now.is_none_or(|y| yard_box(y) != (plan.lo, plan.hi)) {
            if let Some((area, yard)) = laid(plan.lo, plan.hi) {
                commands.entity(e).try_insert((area, yard, SiteAccessTrack::default()));
            }
        }
        false
    });
}

/// The player's faction slot (the player paints their own lots).
const PLAYER_SLOT: u8 = 0;

/// Sim steps a non-player depot must run over its bays before its owner asks for more yard.
const AI_YARD_OVERFLOW_STEPS: u32 = 120;

/// Sim steps (1 s) an AI lot may wait for material. Then its owner takes back what has arrived and
/// may try another side of the yard later, so a shortage never holds ground or stock for good.
const AI_LOT_PATIENCE_STEPS: u64 = 1800;

/// What [`ai_extend_full_yards_system`] counts between sim steps.
#[derive(Default)]
pub struct AiYardWatch {
    /// Last sim step looked at.
    stepped: Option<u64>,
    /// Per depot site: steps over its bays, step last seen, next side to try.
    over: std::collections::HashMap<u32, (u32, u64, u8)>,
    /// Per waiting lot (works id): step it was first seen.
    waiting_since: std::collections::HashMap<u32, u64>,
}

/// The AI grows a depot's yard when more trucks stand there than it has bays (TY-4): one row
/// (or column) along a side of the yard, a side per try; the owner drops plans that do not fit.
pub fn ai_extend_full_yards_system(
    sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>,
    registry: Option<Res<crate::economy::logistics::orders::LogisticsSiteRegistry>>,
    depots: Query<(&DepotYard, Option<&crate::economy::logistics::orders::FactionSlot>), Without<TruckLot>>,
    lots: Query<&DepotYard, With<TruckLot>>,
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    mut queue: ResMut<LotPlanQueue>,
    mut watch: Local<AiYardWatch>,
) {
    use crate::economy::logistics::orders::VehiclePhase;
    let (Some(sim), Some(registry), Some(clock)) = (sim, registry, clock) else {
        return;
    };
    // Trucks move and patience runs in sim steps: nothing to count between them.
    let step = clock.steps;
    if watch.stepped == Some(step) {
        return;
    }
    let AiYardWatch { stepped, over, waiting_since } = &mut *watch;
    *stepped = Some(step);
    waiting_since.retain(|id, _| queue.waiting.iter().any(|w| w.works_id == *id));
    let late: Vec<u32> = queue
        .waiting
        .iter()
        .filter(|w| w.plan.owner_slot != PLAYER_SLOT && !w.closing)
        .filter(|w| step.saturating_sub(*waiting_since.entry(w.works_id).or_insert(step)) >= AI_LOT_PATIENCE_STEPS)
        .map(|w| w.works_id)
        .collect();
    if !late.is_empty() {
        queue.cancels.extend(late);
    }
    let mut standing: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for v in sim.sim.vehicles.values() {
        if !v.mode.is_rail() && matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_)) {
            *standing.entry(v.at.0).or_default() += v.mode.bays();
        }
    }
    for (site, n) in standing {
        let Some((yard, slot)) = registry
            .entity_of
            .get(&crate::economy::logistics::orders::SiteId(site))
            .and_then(|e| depots.get(*e).ok())
        else {
            continue;
        };
        let owner = slot.map_or(0, |s| s.0);
        // One lot at a time: a side still short of material is not asked for again.
        if owner == PLAYER_SLOT || queue.waiting.iter().any(|w| w.plan.owner_slot == owner) {
            continue;
        }
        let cap = site_bays(yard, lots.iter()).len();
        let entry = over.entry(site).or_insert((0, step, 0));
        if n <= cap {
            *entry = (0, step, entry.2);
            continue;
        }
        let ran = step.saturating_sub(entry.1);
        entry.1 = step;
        entry.0 = entry.0.saturating_add(ran as u32);
        if entry.0 < AI_YARD_OVERFLOW_STEPS {
            continue;
        }
        entry.0 = 0;
        let (lo, hi) = yard_box(yard);
        let side = entry.2 % 4;
        entry.2 = entry.2.wrapping_add(1);
        let plan = match side {
            0 => LotPlan { lo: IVec2::new(lo.x, hi.y), hi: IVec2::new(hi.x, hi.y + 1), owner_slot: owner },
            1 => LotPlan { lo: IVec2::new(lo.x, lo.y - 1), hi: IVec2::new(hi.x, lo.y), owner_slot: owner },
            2 => LotPlan { lo: IVec2::new(hi.x, lo.y), hi: IVec2::new(hi.x + 1, hi.y), owner_slot: owner },
            _ => LotPlan { lo: IVec2::new(lo.x - 1, lo.y), hi: IVec2::new(lo.x, hi.y), owner_slot: owner },
        };
        queue.pending.push(plan);
    }
}
