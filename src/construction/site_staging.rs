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

#[derive(Clone, Debug, PartialEq)]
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
    sites: Query<(Entity, &SiteFootprint, Option<&SiteEntrances>), Without<SiteStagingArea>>,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
) {
    if sites.is_empty() || !water.ready() {
        return;
    }
    for (e, fp, entrances) in &sites {
        if entrances.and_then(SiteEntrances::authored_access).is_some() {
            continue;
        }
        let centre = fp.tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2()) / fp.tiles.len().max(1) as f32;
        let toward = network.as_deref().and_then(|n| nearest_road_node(n, centre));
        let unusable = |t: IVec2| t.x < 0 || t.y < 0 || water.is_water(t.x, t.y);
        if let Some(area) = choose_staging_area(&fp.tiles, toward, unusable) {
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
    let at = depot.as_vec2() + Vec2::splat(0.5);
    let r = DEPOT_RING_TILES;
    let ring: Vec<IVec2> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| depot + IVec2::new(dx, dz))).collect();
    let near = staging_candidates(&ring);
    let mut best: Option<((usize, f32, i32, f32), SiteStagingArea)> = None;
    for k in 0..=YARD_SLIDE_STEPS {
        for (tiles, centre) in &near {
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
            if best.as_ref().is_none_or(|(b, _)| key.partial_cmp(b) == Some(std::cmp::Ordering::Less)) {
                best = Some((key, SiteStagingArea { tiles, centre }));
            }
        }
    }
    best.map(|(_, area)| area)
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

    /// Ground height (m) of a tile.
    #[must_use]
    pub fn at(&self, t: IVec2) -> Option<f32> {
        let (params, dense) = (self.params.as_deref()?, self.dense.as_deref()?);
        let (w, h) = (dense.width as i32, dense.height as i32);
        let inside = t.x >= 0 && t.y >= 0 && t.x < w && t.y < h;
        inside.then(|| dense.elevation.get((t.y * w + t.x) as usize).map(|e| e * params.elevation_range_m))?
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

/// Depots (faction HQs) get a truck yard ([`SiteStagingArea`], with an access track to the road
/// like any site). Re-sited when a road is built through it.
pub fn attach_depot_yard_system(
    mut commands: Commands,
    depots: Query<
        (
            Entity,
            &crate::economy::logistics::orders::LogisticsOrderSite,
            Option<&crate::economy::logistics::orders::FactionSlot>,
            Option<&SiteStagingArea>,
        ),
        Without<SiteFootprint>,
    >,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
    heights: GroundHeights,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
    mut seen_revision: Local<Option<u64>>,
) {
    if depots.is_empty() || !water.ready() {
        return;
    }
    let revision = network.as_deref().map_or(0, |n| n.revision);
    let roads_changed = *seen_revision != Some(revision);
    // Roads plus a one-tile verge: the yard keeps clear of them, so its driveway is always a
    // stretch of real road with a junction on the main road.
    let roads = road_and_verge_tiles(network.as_deref());
    let unusable = |t: IVec2| t.x < 0 || t.y < 0 || water.is_water(t.x, t.y) || roads.contains(&t);
    for (e, site, slot, yard) in &depots {
        if site.role != crate::economy::logistics::orders::SiteRole::Depot {
            continue;
        }
        let Some([x, z]) = site.position_m else { continue };
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let depot = IVec2::new((x / tm).floor() as i32, (z / tm).floor() as i32);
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
            choose_level_depot_yard(depot, &unusable, |tiles| yard_relief_m(tiles, |t| heights.at(t)))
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
        if yard_has_way_in(yard.lo, yard.hi, network) {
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
/// Tallest step (m) from one tile to the next on the slope round a yard, and how far it may run.
const YARD_BANK_STEP_M: f32 = 1.0;
const YARD_BANK_RINGS: (i32, i32) = (2, 6);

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
    let rings = ((drop / YARD_BANK_STEP_M).ceil() as i32).clamp(YARD_BANK_RINGS.0, YARD_BANK_RINGS.1);
    for (t, d) in batter_cells(lo, hi, bed, rings, &before, |t| is_road(t) || out.contains_key(&t)) {
        out.insert(t, d);
    }
    out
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
    mut graded: Local<std::collections::HashMap<Entity, (IVec2, IVec2, Option<IVec2>)>>,
    mut applied: Local<std::collections::HashMap<Entity, std::collections::HashMap<IVec2, f32>>>,
) {
    if !heights.live() {
        return;
    }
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

/// Cut / re-cut access tracks when roads change or a site gets its staging area.
pub fn link_staging_to_roads_system(
    mut commands: Commands,
    network: Option<Res<CorridorNetwork>>,
    mut legacy: Query<(&SiteStagingArea, &mut SiteAccessTrack, Option<&SiteEntrances>)>,
    authored: Query<(Entity, &crate::strategic::PlannedSite, &SiteEntrances, Option<&SiteStagingArea>)>,
    footprints: Query<&SiteFootprint>,
    water: WaterTileProbe,
    params: Option<Res<crate::terrain::generation::world_generator_enhanced::WorldGenParams>>,
    links: Option<Res<super::corridor_link::CorridorLinkBook>>,
) {
    let Some(network) = network.as_deref() else {
        return;
    };
    for (area, mut track, entrances) in &mut legacy {
        if entrances.and_then(SiteEntrances::authored_access).is_some() {
            continue;
        }
        if track.network_revision == network.revision && (network.revision != 0 || !track.tiles.is_empty()) {
            continue;
        }
        let tiles = nearest_road_node(network, area.centre)
            .filter(|node| node.distance(area.centre) <= ACCESS_TRACK_MAX_TILES)
            .map(|node| track_tiles(area.centre, node))
            .unwrap_or_default();
        if track.tiles != tiles || track.network_revision != network.revision {
            *track = SiteAccessTrack { tiles, network_revision: network.revision, waypoints: Vec::new() };
        }
    }
    let mut authored = authored.iter().filter_map(|(e, site, entrances, area)| {
        entrances.authored_access()?;
        Some((e, site.site_id.0, area))
    }).peekable();
    if authored.peek().is_none() {
        return;
    }
    let occupied: std::collections::HashSet<_> = footprints.iter().flat_map(|fp| fp.tiles.iter().copied()).collect();
    for (e, site_id, area) in authored {
        let selected = params.as_deref().zip(links.as_deref()).and_then(|(params, links)| {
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
        if area != Some(&next) || legacy.get(e).map_or(true, |(_, old, _)| *old != track) {
            commands.entity(e).try_insert((next, track));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

/// Lot plans waiting for the owner (tool commit, AI overflow).
#[derive(Resource, Debug, Default)]
pub struct LotPlanQueue {
    pub pending: Vec<LotPlan>,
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

/// Lay queued lot plans (sole writer of yards and lots): a plan that squares off a depot's yard
/// grows it (bays re-laid over the whole box, levelled again); any other free plan becomes a
/// standalone [`TruckLot`] with its own gravel driveway. Blocked plans are dropped.
pub fn lay_lot_plans_system(
    mut commands: Commands,
    mut queue: ResMut<LotPlanQueue>,
    mut yards: Query<(Entity, &mut SiteStagingArea, &mut DepotYard)>,
    footprints: Query<&SiteFootprint>,
    pads: Query<&SiteStagingArea, Without<DepotYard>>,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
    mut driveways: MessageWriter<super::corridor_link::CorridorLinkCommand>,
) {
    if queue.pending.is_empty() || !water.ready() {
        return;
    }
    let roads = road_and_verge_tiles(network.as_deref());
    let mut built: std::collections::HashSet<IVec2> = footprints.iter().flat_map(|f| f.tiles.iter().copied()).collect();
    for (_, area, _) in &yards {
        built.extend(area.tiles.iter().copied());
    }
    for pad in &pads {
        built.extend(pad.tiles.iter().copied());
    }
    for plan in std::mem::take(&mut queue.pending) {
        let blocked = |t: IVec2| t.x < 0 || t.y < 0 || water.is_water(t.x, t.y) || roads.contains(&t) || built.contains(&t);
        if let Some(problem) = lot_plan_problem(&plan, blocked) {
            info!(target: "construction::lots", "lot {:?}..{:?} not laid: {problem:?}", plan.lo, plan.hi);
            continue;
        }
        let grow = yards.iter().find_map(|(e, _, y)| grown_box(yard_box(y), &plan).map(|b| (e, b)));
        if let Some((e, (lo, hi))) = grow {
            if let Ok((_, mut area, mut yard)) = yards.get_mut(e) {
                let tiles = LotPlan { lo, hi, owner_slot: plan.owner_slot }.tiles();
                if let Some(next) = DepotYard::over(&tiles) {
                    area.centre = (lo.as_vec2() + hi.as_vec2()) * 0.5;
                    area.tiles = tiles;
                    *yard = next;
                }
            }
            built.extend(plan.tiles());
            info!(target: "construction::lots", "yard grown to {lo:?}..{hi:?}");
            continue;
        }
        let tiles = plan.tiles();
        let Some(lot) = DepotYard::over(&tiles) else { continue };
        let centre = (plan.lo.as_vec2() + plan.hi.as_vec2()) * 0.5;
        let way_in = network.as_deref().and_then(|n| yard_way_in(lot.lo, lot.hi, n));
        let (lot_lo, lot_hi) = (lot.lo, lot.hi);
        let e = commands
            .spawn((TruckLot { owner_slot: plan.owner_slot }, SiteStagingArea { tiles: tiles.clone(), centre }, lot))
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
        built.extend(tiles);
        info!(target: "construction::lots", "truck lot laid {:?}..{:?}", plan.lo, plan.hi);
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
}

impl DepotYardPlan {
    /// The plan of a yard `depot` has now (`None` for a depot without an explicit position).
    #[must_use]
    pub fn of(depot: &crate::economy::logistics::orders::LogisticsOrderSite, yard: &DepotYard) -> Option<Self> {
        let (lo, hi) = yard_box(yard);
        Some(Self { owner_slot: depot.owner.0, depot: depot.name.clone(), depot_tile: site_tile(depot)?, lo, hi })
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
    pub lots: Option<Vec<LotPlan>>,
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
            plans.pending.clear();
        }
        for (e, lot, yard) in &lots {
            let (lo, hi) = yard_box(yard);
            // A lot the save also has stays: its driveway request is keyed by its entity.
            match missing.iter().position(|p| *p == LotPlan { lo, hi, owner_slot: lot.owner_slot }) {
                Some(i) => {
                    missing.swap_remove(i);
                }
                None => commands.entity(e).despawn(),
            }
        }
        for plan in missing {
            if let Some((area, yard)) = laid(plan.lo, plan.hi) {
                commands.spawn((TruckLot { owner_slot: plan.owner_slot }, area, yard));
            }
        }
    }
    saved.yards.retain(|plan| {
        let Some((e, _, now)) = depots.iter().find(|(_, site, _)| plan.belongs_to(site)) else {
            return true;
        };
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

/// The AI grows a depot's yard when more trucks stand there than it has bays (TY-4): one row
/// (or column) along a side of the yard, a side per try; the owner drops plans that do not fit.
pub fn ai_extend_full_yards_system(
    sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>,
    registry: Option<Res<crate::economy::logistics::orders::LogisticsSiteRegistry>>,
    depots: Query<(&DepotYard, Option<&crate::economy::logistics::orders::FactionSlot>), Without<TruckLot>>,
    lots: Query<&DepotYard, With<TruckLot>>,
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    mut queue: ResMut<LotPlanQueue>,
    mut over: Local<std::collections::HashMap<u32, (u32, u64, u8)>>,
) {
    use crate::economy::logistics::orders::VehiclePhase;
    let (Some(sim), Some(registry), Some(clock)) = (sim, registry, clock) else {
        return;
    };
    let step = clock.steps;
    let mut standing: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for v in sim.sim.vehicles.values() {
        if !v.mode.is_rail() && matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_)) {
            *standing.entry(v.at.0).or_default() += 1;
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
        if owner == PLAYER_SLOT {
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
