//! Driveways: a committed building asks for a short Dirt link from its footprint edge to the
//! nearest road, so trucks arrive on a road instead of driving off-road to the site.
//!
//! Reads committed sites (the commit funnel's output) and the road network; writes only a
//! [`CorridorLinkCommand::Driveway`] request. [`CorridorLinkBook`](super::CorridorLinkBook)'s owner
//! turns it into an intent and builds it through the plan queue like any other link.

use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use super::corridor_link::{CorridorLinkCommand, LinkKind};
use super::corridor_network::CorridorNetwork;
use crate::economy::logistics::orders::FactionSlot;
use crate::infrastructure::RoadTier;
use crate::strategic::{
    BuildSiteTile, ConstructionSite, FootprintTiles, PlannedSite, SiteArchetype,
    SiteConstructionPhase, SiteFootprint,
};
use super::site_staging::{authored_service_paths, SiteStagingArea};
use super::studio_entrance::{
    AccessClaim, AccessService, DoorApproachBook, OwnedAccessClaim, PlacedAccess, SiteEntrances,
};

/// Farthest road (tiles) a driveway is laid to. Matches the trucks' off-road reach; farther
/// than this the building needs a real road (player / AI decision), not a driveway.
pub const DRIVEWAY_MAX_TILES: f32 = 48.0;
/// A road this close to the footprint box (tiles) already touches the building.
pub const DRIVEWAY_TOUCH_TILES: f32 = 1.0;
/// Driveway surface.
pub const DRIVEWAY_TIER: RoadTier = RoadTier::Dirt;

/// What a site needs to reach the road network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrivewayPlan {
    /// A road already runs along the footprint.
    Touching,
    /// No road within [`DRIVEWAY_MAX_TILES`].
    NoRoad,
    /// Lay a driveway from the entrance tile (just outside the footprint edge facing the road)
    /// to the road tile nearest the building.
    Route { from: Vec2, to: Vec2 },
}

/// Distance from `p` to the box `[lo, hi]` (0 inside).
fn box_distance(p: Vec2, lo: Vec2, hi: Vec2) -> f32 {
    (lo - p).max(p - hi).max(Vec2::ZERO).length()
}

fn tile_centre(p: Vec2) -> Vec2 {
    p.floor() + Vec2::splat(0.5)
}

/// Conservative route-search filter. Permission to touch a connection requires full geometry.
#[must_use]
pub fn reserved_by_other(
    book: Option<&DoorApproachBook>,
    _self_site: Option<u64>,
) -> impl Fn(IVec2) -> bool + '_ {
    move |tile| book.is_some_and(|b| b.claim_at(tile).is_some())
}

/// Whether a road placed over `road_tiles` would overwrite a **protected access reservation**,
/// returning the first offending tile (see [`reserved_by_other`] for the exact read rule).
#[must_use]
pub fn road_reservation_conflict(
    book: &DoorApproachBook,
    road_tiles: &[IVec2],
    self_site: Option<u64>,
) -> Option<IVec2> {
    let reserved = reserved_by_other(Some(book), self_site);
    road_tiles.iter().copied().find(|tile| reserved(*tile))
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum RoadEndpoint {
    Freehand,
    Driveway { owner: u64, facing: IVec2 },
    Unspecified,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RoadReservationVerdict {
    Clear,
    Blocked(IVec2),
    Soft(Vec<(IVec2, OwnedAccessClaim)>),
}

/// Validate the entire road so a tie may be touched only at an outward vehicle endpoint.
/// Soft evidence includes the full claim and its owner, in a stable order for consent.
pub(crate) fn road_reservation_verdict(
    book: Option<&DoorApproachBook>,
    path: &[Vec2],
    tier: RoadTier,
    endpoint: RoadEndpoint,
) -> RoadReservationVerdict {
    let mut soft = Vec::new();
    for (tile, entry) in road_claims_along_path(book, path) {
        match &entry.claim {
            AccessClaim::Soft => soft.push((tile, entry)),
            AccessClaim::Connection { service: AccessService::Vehicle, facing, .. }
                if tier != RoadTier::Motorway && match endpoint {
                    RoadEndpoint::Freehand => {
                        endpoint_touches_outward(path.iter().copied(), tile, *facing)
                            || endpoint_touches_outward(path.iter().rev().copied(), tile, *facing)
                    }
                    RoadEndpoint::Driveway { owner, facing: expected } => {
                        owner == entry.owner && expected == *facing
                            && endpoint_touches_outward(path.iter().copied(), tile, *facing)
                    }
                    RoadEndpoint::Unspecified => false,
                } => {}
            _ => return RoadReservationVerdict::Blocked(tile),
        }
    }
    if soft.is_empty() { RoadReservationVerdict::Clear } else { RoadReservationVerdict::Soft(soft) }
}

pub(crate) fn road_claims_along_path(
    book: Option<&DoorApproachBook>,
    path: &[Vec2],
) -> Vec<(IVec2, OwnedAccessClaim)> {
    let Some(book) = book else { return Vec::new() };
    let mut touched = HashSet::new();
    // Samples are at most half a tile apart. Neighbors also cover a clipped diagonal corner.
    for pair in path.windows(2) {
        for sample in super::site_staging::track_tiles(pair[0], pair[1]) {
            for y in -1..=1 {
                for x in -1..=1 {
                    let tile = sample + IVec2::new(x, y);
                    if book.claim_at(tile).is_some() && segment_touches_tile(pair[0], pair[1], tile) {
                        touched.insert(tile);
                    }
                }
            }
        }
    }
    let mut tiles: Vec<_> = touched.into_iter().collect();
    tiles.sort_unstable_by_key(|tile| (tile.y, tile.x));
    tiles.into_iter()
        .filter_map(|tile| book.claim_at(tile).cloned().map(|claim| (tile, claim)))
        .collect()
}

pub(crate) fn road_plan_point(point: Vec2) -> Vec2 {
    point.floor().max(Vec2::ZERO) + Vec2::splat(0.5)
}

fn segment_touches_tile(a: Vec2, b: Vec2, tile: IVec2) -> bool {
    let lo = tile.as_vec2();
    a.floor().as_ivec2() == tile || b.floor().as_ivec2() == tile
        || segment_intersects_box(a, b, lo + Vec2::splat(1e-5), lo + Vec2::splat(1.0 - 1e-5))
}

fn endpoint_touches_outward(
    mut points: impl Iterator<Item = Vec2>,
    tile: IVec2,
    facing: IVec2,
) -> bool {
    let Some(mut previous) = points.next().filter(|p| p.floor().as_ivec2() == tile) else {
        return false;
    };
    let mut exited = false;
    for point in points {
        if exited {
            if segment_touches_tile(previous, point, tile) {
                return false;
            }
        } else {
            if (point - previous).dot(facing.as_vec2()) <= 0.0 {
                return false;
            }
            exited = point.floor().as_ivec2() != tile;
            if exited {
                let lo = tile.as_vec2();
                let outward = facing.as_vec2();
                let boundary = (lo + outward.max(Vec2::ZERO)).dot(outward);
                let fraction = (boundary - previous.dot(outward)) / (point - previous).dot(outward);
                let transverse = if facing.x == 0 { Vec2::X } else { Vec2::Y };
                let cross = (previous.lerp(point, fraction) - lo).dot(transverse);
                if !(0.0..=1.0).contains(&fraction) || !(0.0..=1.0).contains(&cross) {
                    return false;
                }
            }
        }
        previous = point;
    }
    exited
}

/// Junctions on ordinary roads. Using existing nodes gives the corridor builder a shared
/// graph endpoint even on a diagonal span.
pub(super) fn road_junctions(network: &CorridorNetwork) -> impl Iterator<Item = Vec2> + '_ {
    network.segments.iter()
        .filter(|s| !s.kind.is_rail() && !s.kind.limited_access())
        .flat_map(|s| s.nodes.iter().map(|n| Vec2::new(n.x as f32 + 0.5, n.z as f32 + 0.5)))
}

/// Connected road components: each ordinary-road node tile maps to the node count of its connected
/// component. A driveway that joins an isolated fragment strands trucks on a stub that reaches
/// nowhere, so candidates are bounded to the usable (largest) connected network instead of any
/// road within a Euclidean radius.
fn road_component_sizes(network: &CorridorNetwork) -> HashMap<(u32, u32), usize> {
    let mut adj: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
    for (_, a, b) in network.road_spans().filter(|(s, _, _)| !s.kind.limited_access()) {
        adj.entry((a.x, a.z)).or_default().push((b.x, b.z));
        adj.entry((b.x, b.z)).or_default().push((a.x, a.z));
    }
    let mut sizes: HashMap<(u32, u32), usize> = HashMap::new();
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    for &start in adj.keys() {
        if seen.contains(&start) {
            continue;
        }
        let mut component = Vec::new();
        let mut stack = vec![start];
        seen.insert(start);
        while let Some(node) = stack.pop() {
            component.push(node);
            for &next in adj.get(&node).into_iter().flatten() {
                if seen.insert(next) {
                    stack.push(next);
                }
            }
        }
        let size = component.len();
        for node in component {
            sizes.insert(node, size);
        }
    }
    sizes
}

/// Ordinary-road node tiles on the largest connected component: the usable network a driveway must
/// join. When every road is one connected graph (the normal case) this is every road node.
fn usable_road_nodes(network: &CorridorNetwork) -> HashSet<(u32, u32)> {
    let sizes = road_component_sizes(network);
    let main = sizes.values().copied().max().unwrap_or(0);
    sizes.into_iter().filter(|&(_, size)| size == main).map(|(node, _)| node).collect()
}

/// The ordinary-road node tile nearest `p` (a point on a road span), for mapping a candidate road
/// point back to its connected component.
fn nearest_road_node_tile(network: &CorridorNetwork, p: Vec2) -> Option<(u32, u32)> {
    network
        .road_spans()
        .filter(|(s, _, _)| !s.kind.limited_access())
        .flat_map(|(_, a, b)| [a, b])
        .map(|n| {
            let c = Vec2::new(n.x as f32 + 0.5, n.z as f32 + 0.5);
            (c.distance_squared(p), (n.x, n.z))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, tile)| tile)
}

/// Candidate road junctions for a vehicle tie at `from` facing `facing`.
///
/// The search is bounded by the usable connected road network rather than a bare Euclidean radius
/// (or a hardcoded direction): a junction is considered only when it sits on the largest connected
/// road component (an isolated stub strands trucks), lies in front of the tie's facing, and is
/// within the driveway's reach. The definitive bound — a legal, connected, buildable path respecting
/// clearance, grade and right-of-way limits — is applied by the corridor owner when a candidate is
/// committed, not by this geometry pre-filter.
pub(super) fn authored_road_candidates(
    from: Vec2,
    facing: Vec2,
    network: &CorridorNetwork,
) -> Vec<Vec2> {
    let usable = usable_road_nodes(network);
    let key = |p: Vec2| (p.x.floor() as u32, p.y.floor() as u32);
    let mut roads: Vec<_> = road_junctions(network)
        .filter(|&road| {
            (road - from).dot(facing) >= 0.0
                && usable.contains(&key(road))
                && from.distance(road) <= DRIVEWAY_MAX_TILES
        })
        .collect();
    roads.sort_unstable_by(|a, b| {
        from.distance_squared(*a).total_cmp(&from.distance_squared(*b))
            .then_with(|| a.y.total_cmp(&b.y)).then_with(|| a.x.total_cmp(&b.x))
    });
    roads.dedup();
    roads
}

/// Whether any authored vehicle tie reaches the usable road network.
///
/// This is the read-only placement gate mirror of [`attempt_authored_driveway`]: it resolves the
/// same [`authored_service_paths`] (vehicle ties → loading pad or door) and checks each path's
/// approach against the same [`authored_road_candidates`] geometry, so placement and execution
/// agree on which tie can connect. It never fabricates a link and never falls back to a bare tile
/// radius: an approach is connected only when a usable road junction sits in front of the tie and
/// within the driveway reach.
#[must_use]
pub fn authored_tie_reaches_network(access: &PlacedAccess, network: &CorridorNetwork) -> bool {
    authored_service_paths(access)
        .iter()
        .any(|path| !authored_road_candidates(path.waypoints[0], path.facing, network).is_empty())
}

/// A live road must meet the tie on its outward face and join the usable road component.
/// A nearby junction or an interior node on a through-road cannot attach the site.
pub(super) fn authored_road_attached(from: Vec2, facing: Vec2, network: &CorridorNetwork) -> bool {
    let tile = from.floor().as_ivec2();
    !tile.cmplt(IVec2::ZERO).any()
        && usable_road_nodes(network).contains(&(tile.x as u32, tile.y as u32))
        && authored_road_geometry(tile, facing.as_ivec2(), network) == Some(true)
}

/// `None` when no road touches the claim tile. Any through-road or wrong-facing span blocks.
pub(super) fn authored_road_geometry(
    tile: IVec2,
    facing: IVec2,
    network: &CorridorNetwork,
) -> Option<bool> {
    let centre = |node: BuildSiteTile| Vec2::new(node.x as f32 + 0.5, node.z as f32 + 0.5);
    let mut attached = false;
    for (segment, a, b) in network.road_spans() {
        let (a, b) = (centre(a), centre(b));
        if !segment_touches_tile(a, b, tile) {
            continue;
        }
        if segment.kind.limited_access()
            || (!endpoint_touches_outward([a, b].into_iter(), tile, facing)
                && !endpoint_touches_outward([b, a].into_iter(), tile, facing))
        {
            return Some(false);
        }
        attached = true;
    }
    attached.then_some(true)
}

/// Test every tile crossed by the polyline, including cells entered between samples.
pub(super) fn access_path_clear(path: &[Vec2], blocked: impl Fn(IVec2) -> bool) -> bool {
    if path.iter().any(|p| blocked(p.floor().as_ivec2())) {
        return false;
    }
    path.windows(2).all(|w| {
        let lo = w[0].min(w[1]).floor().as_ivec2();
        let hi = w[0].max(w[1]).floor().as_ivec2();
        (lo.y..=hi.y).all(|y| (lo.x..=hi.x).all(|x| {
            let cell = IVec2::new(x, y);
            let edge = cell.as_vec2();
            !blocked(cell) || !segment_intersects_box(w[0], w[1], edge + Vec2::splat(1e-5), edge + Vec2::splat(1.0 - 1e-5))
        }))
    })
}

/// Footprint box `[lo, hi]` in tile units for a site at `origin`.
#[must_use]
pub fn footprint_box(origin: BuildSiteTile, fp: FootprintTiles) -> (Vec2, Vec2) {
    let lo = Vec2::new(origin.x as f32, origin.z as f32);
    (lo, lo + Vec2::new(fp.width.max(1) as f32, fp.depth.max(1) as f32))
}

/// Nearest road point per road line to the box `[lo, hi]`, nearest first: `(distance, point)`.
/// Roads only (rail and limited-access roads take no driveways).
#[must_use]
pub fn nearest_road_points(lo: Vec2, hi: Vec2, network: &CorridorNetwork) -> Vec<(f32, Vec2)> {
    let centre = |t: BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let mut out: Vec<(f32, Vec2)> = Vec::new();
    for seg in &network.segments {
        if seg.kind.is_rail() || seg.kind.limited_access() {
            continue;
        }
        let mut best: Option<(f32, Vec2)> = None;
        for (a, b) in seg.spans() {
            let (a, b) = (centre(a), centre(b));
            let n = (a.distance(b) / 0.5).ceil().max(1.0) as u32;
            for i in 0..=n {
                let p = a.lerp(b, i as f32 / n as f32);
                let d = box_distance(p, lo, hi);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        }
        out.extend(best);
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// Entrance tile (just outside the box edge facing `road`) and the road tile.
#[must_use]
pub fn driveway_ends(lo: Vec2, hi: Vec2, road: Vec2) -> (Vec2, Vec2) {
    let edge = road.clamp(lo, hi);
    let out = (road - edge).normalize_or_zero();
    (tile_centre(edge + out * 0.5), tile_centre(road))
}

/// Up to `n` driveways to distinct road tiles within [`DRIVEWAY_MAX_TILES`], nearest first.
/// A driveway that finds no legal route tries these.
#[must_use]
pub fn driveway_alternatives(lo: Vec2, hi: Vec2, network: &CorridorNetwork, n: usize) -> Vec<(Vec2, Vec2)> {
    let mut out: Vec<(Vec2, Vec2)> = Vec::new();
    for (d, p) in nearest_road_points(lo, hi, network) {
        if d > DRIVEWAY_MAX_TILES || out.len() >= n {
            break;
        }
        let ends = driveway_ends(lo, hi, p);
        if !out.iter().any(|e| e.1.distance(ends.1) < 1.0) {
            out.push(ends);
        }
    }
    out
}

/// Whether the straight segment `a -> b` passes through the box `[lo, hi]` (shrunk by a hair so a
/// segment running along an edge or starting on it does not count).
#[must_use]
pub fn segment_crosses_box(a: Vec2, b: Vec2, lo: Vec2, hi: Vec2) -> bool {
    segment_intersects_box(a, b, lo + Vec2::splat(0.05), hi - Vec2::splat(0.05))
}

fn segment_intersects_box(a: Vec2, b: Vec2, lo: Vec2, hi: Vec2) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, dp, l, h) in [(a.x, d.x, lo.x, hi.x), (a.y, d.y, lo.y, hi.y)] {
        if dp.abs() < 1e-6 {
            if p < l || p > h {
                return false;
            }
            continue;
        }
        let (mut e, mut f) = ((l - p) / dp, (h - p) / dp);
        if e > f {
            std::mem::swap(&mut e, &mut f);
        }
        t0 = t0.max(e);
        t1 = t1.min(f);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Fallback driveways for a Studio site with painted doors: each door approach (primary first)
/// to its nearest roads within [`DRIVEWAY_MAX_TILES`], never the `current` pair and never a
/// drive that cuts back through the building. Only doors are tried: a blocked painted site
/// reports a gap rather than landing on a wall without a door.
#[must_use]
pub fn door_driveway_candidates(
    approaches: &[Vec2],
    lo: Vec2,
    hi: Vec2,
    network: &CorridorNetwork,
    current: (Vec2, Vec2),
) -> Vec<(Vec2, Vec2)> {
    let usable = usable_road_nodes(network);
    let mut out = Vec::new();
    for &from in approaches {
        let mut kept = 0;
        for (d, p) in nearest_road_points(from, from, network) {
            if d > DRIVEWAY_MAX_TILES {
                break;
            }
            // Bound by the usable connected road network: a point on an isolated fragment is not
            // a road trucks can reach the rest of the map through.
            if nearest_road_node_tile(network, p).is_none_or(|n| !usable.contains(&n)) {
                continue;
            }
            let to = tile_centre(p);
            let same = from.distance(current.0) < 0.5 && to.distance(current.1) < 1.0;
            if same || segment_crosses_box(from, to, lo, hi) {
                continue;
            }
            out.push((from, to));
            kept += 1;
            if kept >= 4 {
                break;
            }
        }
    }
    out
}

/// Plan a driveway for a footprint at `origin` (tile units, `width × depth`).
///
/// The target is the nearest point on any road span, so a road passing beside the building is
/// joined there (the junction becomes a node when the driveway lands). The entrance is the
/// footprint edge facing that point — the same side the entrance lamp uses.
#[must_use]
pub fn plan_driveway(origin: BuildSiteTile, fp: FootprintTiles, network: &CorridorNetwork) -> DrivewayPlan {
    let (lo, hi) = footprint_box(origin, fp);
    let Some(&(d, p)) = nearest_road_points(lo, hi, network).first() else {
        return DrivewayPlan::NoRoad;
    };
    if d <= DRIVEWAY_TOUCH_TILES {
        return DrivewayPlan::Touching;
    }
    if d > DRIVEWAY_MAX_TILES {
        return DrivewayPlan::NoRoad;
    }
    let (from, to) = driveway_ends(lo, hi, p);
    DrivewayPlan::Route { from, to }
}

/// Sites that get a driveway: buildings, not strip fortifications, deployables or dams.
#[must_use]
pub fn archetype_takes_driveway(a: SiteArchetype) -> bool {
    !matches!(
        a,
        SiteArchetype::TrenchLine
            | SiteArchetype::DefensiveWall
            | SiteArchetype::DragonTeeth
            | SiteArchetype::Minefield
            | SiteArchetype::Dam
    )
}

/// On commit (a new `PlannedSite`), queue the site's driveway — player and AI factions alike.
/// A site committed before any road is within reach (map-start industry, a site far out) waits in
/// `pending` and is re-checked whenever the road network changes. Structures that stand at map
/// start (`Operational` on commit) keep the map's own roads.
pub fn queue_driveways_for_new_sites_system(
    added: Query<Entity, Or<(Added<PlannedSite>, Changed<SiteEntrances>)>>,
    sites: Query<(&PlannedSite, &ConstructionSite, Option<&super::studio_entrance::SiteEntrances>)>,
    slots: Query<&FactionSlot>,
    network: Res<CorridorNetwork>,
    mut out: MessageWriter<CorridorLinkCommand>,
    mut pending: Local<Vec<Entity>>,
    geometry: Query<(Entity, Option<&SiteFootprint>, Option<&SiteEntrances>, Option<&SiteStagingArea>),
        Or<(With<SiteFootprint>, With<SiteEntrances>, With<SiteStagingArea>)>>,
    mut roads_seen: Local<Option<u64>>,
) {
    let roads_moved = roads_seen.replace(network.revision) != Some(network.revision);
    let before = pending.len();
    for e in &added {
        let Ok((planned, site, entrances)) = sites.get(e) else { continue };
        if (site.phase != SiteConstructionPhase::Operational || entrances.and_then(SiteEntrances::authored_access).is_some())
            && archetype_takes_driveway(planned.archetype) && !pending.contains(&e) {
            pending.push(e);
        }
    }
    if pending.len() == before && added.is_empty() && !roads_moved {
        return;
    }
    pending.retain(|&e| {
        let Ok((planned, site, doors)) = sites.get(e) else {
            return false; // demolished / gone
        };
        if let Some(access) = doors.and_then(SiteEntrances::authored_access) {
            let mut blocked = HashSet::new();
            for (other, fp, entrances, area) in &geometry {
                if let Some(fp) = fp.filter(|fp| fp.layer == crate::strategic::LayerType::Surface) {
                    blocked.extend(fp.tiles.iter().copied());
                }
                if other != e {
                    if let Some(access) = entrances.and_then(SiteEntrances::authored_access) {
                        blocked.extend(access.reserved_open_tiles.iter().copied());
                    }
                    if let Some(area) = area {
                        blocked.extend(area.tiles.iter().copied());
                    }
                }
            }
            out.write(CorridorLinkCommand::AuthoredDriveway {
                owner_slot: slots.get(site.owner).map_or(0, |s| s.0),
                site_id: planned.site_id.0,
                footprint: footprint_box(planned.origin, planned.footprint),
                paths: authored_service_paths(access),
                blocked,
                reserved: access.reserved_open_tiles.iter().copied().collect(),
            });
            return true;
        }
        let painted = doors.map_or_else(Vec::new, super::studio_entrance::SiteEntrances::approaches);
        let plan = if let Some(from) = doors.and_then(SiteEntrances::approach) {
            match nearest_road_points(from, from, &network).first() {
                Some(&(d, _)) if d <= DRIVEWAY_TOUCH_TILES => DrivewayPlan::Touching,
                Some(&(d, p)) if d <= DRIVEWAY_MAX_TILES => DrivewayPlan::Route { from, to: tile_centre(p) },
                _ => DrivewayPlan::NoRoad,
            }
        } else {
            plan_driveway(planned.origin, planned.footprint, &network)
        };
        match plan {
            DrivewayPlan::NoRoad => true,
            DrivewayPlan::Touching => false,
            DrivewayPlan::Route { from, to } => {
                out.write(CorridorLinkCommand::Driveway {
                    owner_slot: slots.get(site.owner).map_or(0, |s| s.0),
                    site_id: planned.site_id.0,
                    footprint: footprint_box(planned.origin, planned.footprint),
                    kind: LinkKind::Road(DRIVEWAY_TIER),
                    from,
                    to,
                    painted_approaches: painted.clone(),
                });
                false
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_link::{
        apply_link_command, attempt_link_commit, corridor_ends_linked, CorridorLinkBook,
        LinkPhase, DRIVEWAY_END_REACH_TILES, LINK_END_REACH_TILES,
    };
    use crate::construction::corridor_network::CorridorKind;
    use crate::construction::ConstructionPlanQueue;

    fn gravel() -> CorridorKind {
        CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 }
    }

    fn net_with(a: (u32, u32), b: (u32, u32)) -> CorridorNetwork {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), BuildSiteTile { x: a.0, z: a.1 }, BuildSiteTile { x: b.0, z: b.1 })
            .expect("segment");
        net
    }

    const FP: FootprintTiles = FootprintTiles { width: 4, depth: 3 };
    const ORIGIN: BuildSiteTile = BuildSiteTile { x: 50, z: 50 };

    #[test]
    fn authored_driveway_tries_a_clear_alternative_after_a_road_arrives() {
        use crate::construction::site_staging::AuthoredServicePath;
        let primary = Vec2::new(60.5, 52.5);
        let secondary = Vec2::new(48.5, 50.5);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 1,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![
                AuthoredServicePath { facing: Vec2::X, waypoints: vec![primary, primary - Vec2::X], pad_tiles: Vec::new() },
                AuthoredServicePath { facing: Vec2::NEG_X, waypoints: vec![secondary, secondary + Vec2::X], pad_tiles: Vec::new() },
            ],
            blocked: HashSet::from([primary.floor().as_ivec2()]),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let intent = &mut book.intents[0];
        let empty = CorridorNetwork::default();
        assert_eq!(attempt_link_commit(intent, &empty, &mut queue, &flat, &dry, map), 0);
        assert!(intent.authored.as_ref().unwrap().selected.is_none());
        assert!(!intent.gaps.is_empty());

        let net = net_with((48, 50), (35, 50));
        assert_eq!(attempt_link_commit(intent, &net, &mut queue, &flat, &dry, map), 0);
        assert_eq!(intent.from, secondary);
        assert_eq!(intent.to, secondary);
        assert_eq!(intent.authored.as_ref().unwrap().selected, Some(1));
        assert!(intent.gaps.is_empty());
    }

    #[test]
    fn authored_tie_connects_to_a_nearby_road() {
        use crate::construction::site_staging::AuthoredServicePath;
        let from = Vec2::new(50.5, 50.5);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 2,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![AuthoredServicePath {
                facing: Vec2::X,
                waypoints: vec![from, from + Vec2::X * 0.125],
                pad_tiles: Vec::new(),
            }],
            blocked: HashSet::new(),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let net = net_with((58, 50), (70, 50));
        let intent = &mut book.intents[0];
        let n = attempt_link_commit(intent, &net, &mut queue, &flat, &dry, map);
        assert!(n > 0, "a tie in reach of a road queues its driveway: {:?}", intent.gaps);
        assert_eq!(intent.authored.as_ref().unwrap().selected, Some(0));
        assert!(intent.gaps.is_empty(), "{:?}", intent.gaps);
        assert!((intent.to.x - 58.5).abs() < 0.01, "ends on the road junction: {}", intent.to);
    }

    #[test]
    fn disconnected_authored_site_reports_missing_access_not_an_error() {
        use crate::construction::site_staging::AuthoredServicePath;
        let from = Vec2::new(50.5, 50.5);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 3,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![AuthoredServicePath {
                facing: Vec2::X,
                waypoints: vec![from, from + Vec2::X * 0.125],
                pad_tiles: Vec::new(),
            }],
            blocked: HashSet::new(),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let intent = &mut book.intents[0];
        let n = attempt_link_commit(intent, &CorridorNetwork::default(), &mut queue, &flat, &dry, map);
        assert_eq!(n, 0, "no road means nothing to connect to");
        assert!(intent.authored.as_ref().unwrap().selected.is_none());
        assert!(!intent.gaps.is_empty(), "missing access is reported, not a silent error");
        assert!(intent.gaps[0].reason.contains("road"), "{:?}", intent.gaps);
    }

    #[test]
    fn authored_blocked_primary_falls_back_to_an_alternative() {
        use crate::construction::site_staging::AuthoredServicePath;
        let primary = Vec2::new(50.5, 50.5);
        let secondary = Vec2::new(50.5, 52.5);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 4,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![
                AuthoredServicePath { facing: Vec2::X, waypoints: vec![primary, primary + Vec2::X * 0.125], pad_tiles: Vec::new() },
                AuthoredServicePath { facing: Vec2::NEG_X, waypoints: vec![secondary, secondary - Vec2::X * 0.125], pad_tiles: Vec::new() },
            ],
            blocked: HashSet::new(),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        // A bank east of x=52 walls off the primary (+X) tie; the west stays flat for the secondary.
        let bank = |p: Vec2| if p.x > 52.0 { 400.0 } else { 100.0 };
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let net = net_with((30, 50), (70, 50));
        let intent = &mut book.intents[0];
        let n = attempt_link_commit(intent, &net, &mut queue, &bank, &dry, map);
        assert!(n > 0, "{:?}", intent.gaps);
        assert_eq!(intent.authored.as_ref().unwrap().selected, Some(1), "blocked primary retries the alternative");
        assert_eq!(intent.from, secondary, "leaves the secondary tie");
        assert!(intent.to.x < 50.0, "heads west, not into the bank: {}", intent.to);
    }

    #[test]
    fn authored_tie_resolves_through_a_clear_loading_apron() {
        use crate::construction::site_staging::AuthoredServicePath;
        let from = Vec2::new(50.5, 50.5);
        let apron = Vec2::new(51.5, 50.5);
        let unload = Vec2::new(52.5, 50.5);
        let pad_tile = unload.floor().as_ivec2();
        let net = net_with((58, 50), (70, 50));
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 5,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![AuthoredServicePath {
                facing: Vec2::X,
                waypoints: vec![from, apron, unload],
                pad_tiles: vec![pad_tile],
            }],
            blocked: HashSet::new(),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &flat, &dry, map);
        assert!(n > 0, "a clear apron reaches the loading bay and the road: {:?}", book.intents[0].gaps);
        assert_eq!(book.intents[0].authored.as_ref().unwrap().selected, Some(0));
        // A blocked apron tile makes the tie unusable: missing access, never a fabricated link.
        let mut blocked_book = CorridorLinkBook::default();
        apply_link_command(&mut blocked_book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 6,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![AuthoredServicePath {
                facing: Vec2::X,
                waypoints: vec![from, apron, unload],
                pad_tiles: vec![pad_tile],
            }],
            blocked: HashSet::from([apron.floor().as_ivec2()]),
            reserved: HashSet::new(),
        });
        let n = attempt_link_commit(&mut blocked_book.intents[0], &net, &mut queue, &flat, &dry, map);
        assert_eq!(n, 0);
        assert!(blocked_book.intents[0].authored.as_ref().unwrap().selected.is_none());
        assert!(!blocked_book.intents[0].gaps.is_empty());
    }

    #[test]
    fn authored_tie_prefers_the_connected_network_over_an_isolated_stub() {
        use crate::construction::site_staging::AuthoredServicePath;
        let from = Vec2::new(50.5, 50.5);
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, CorridorLinkCommand::AuthoredDriveway {
            owner_slot: 0,
            site_id: 7,
            footprint: footprint_box(ORIGIN, FP),
            paths: vec![AuthoredServicePath {
                facing: Vec2::X,
                waypoints: vec![from, from + Vec2::X * 0.125],
                pad_tiles: Vec::new(),
            }],
            blocked: HashSet::new(),
            reserved: HashSet::new(),
        });
        let mut queue = ConstructionPlanQueue::default();
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let map = UVec2::splat(128);
        let mut net = CorridorNetwork::default();
        // An isolated stub close to the tie (in front, but a fragment trucks cannot leave).
        net.add_segment(gravel(), BuildSiteTile { x: 52, z: 48 }, BuildSiteTile { x: 52, z: 44 }).expect("stub");
        // The connected main network, further out.
        net.add_segment(gravel(), BuildSiteTile { x: 58, z: 50 }, BuildSiteTile { x: 70, z: 50 }).expect("main");
        net.add_segment(gravel(), BuildSiteTile { x: 70, z: 50 }, BuildSiteTile { x: 70, z: 80 }).expect("main 2");
        let intent = &mut book.intents[0];
        let n = attempt_link_commit(intent, &net, &mut queue, &flat, &dry, map);
        assert!(n > 0, "{:?}", intent.gaps);
        assert!((intent.to.x - 58.5).abs() < 0.01, "joins the main network, not the stub: {}", intent.to);
    }

    #[test]
    fn a_driveway_moves_to_a_much_nearer_road_laid_later() {
        use crate::construction::corridor_link::enqueue_driveway;
        let mut book = CorridorLinkBook::default();
        let kind = LinkKind::Road(RoadTier::Gravel);
        let boxed = (Vec2::new(277.0, 275.0), Vec2::new(280.0, 278.0));
        let far = enqueue_driveway(&mut book, 0, 9, boxed, kind, Vec2::new(278.5, 275.5), Vec2::new(278.5, 236.5), Vec::new());
        // Built and joined to the far road ...
        book.intents[0].phase = LinkPhase::Connected;
        book.intents[0].connected = true;
        // ... then a road is laid two tiles from the yard: the driveway goes there.
        let near = enqueue_driveway(&mut book, 0, 9, boxed, kind, Vec2::new(278.5, 277.5), Vec2::new(278.5, 280.5), Vec::new());
        assert_eq!(far, near, "one driveway per yard");
        let i = &book.intents[0];
        assert_eq!(i.to, Vec2::new(278.5, 280.5));
        assert_eq!(i.phase, LinkPhase::Open);
        // A re-ask to the same road changes nothing.
        book.intents[0].phase = LinkPhase::Connected;
        enqueue_driveway(&mut book, 0, 9, boxed, kind, Vec2::new(278.5, 277.5), Vec2::new(278.5, 280.5), Vec::new());
        assert_eq!(book.intents[0].phase, LinkPhase::Connected);
        // The yard re-sited: the driveway leaves from its new edge even though it was joined.
        let moved_box = (Vec2::new(274.0, 275.0), Vec2::new(277.0, 278.0));
        enqueue_driveway(&mut book, 0, 9, moved_box, kind, Vec2::new(276.5, 277.5), Vec2::new(278.5, 280.5), Vec::new());
        assert_eq!(book.intents[0].from, Vec2::new(276.5, 277.5));
        assert_eq!(book.intents[0].phase, LinkPhase::Open);
    }

    #[test]
    fn road_beside_the_footprint_needs_no_driveway() {
        // Road along z = 53 (row just south of the 50..53 footprint).
        let net = net_with((40, 53), (70, 53));
        assert_eq!(plan_driveway(ORIGIN, FP, &net), DrivewayPlan::Touching);
    }

    #[test]
    fn no_road_or_too_far_gives_no_driveway() {
        assert_eq!(plan_driveway(ORIGIN, FP, &CorridorNetwork::default()), DrivewayPlan::NoRoad);
        let far = net_with((40, 120), (70, 120));
        assert_eq!(plan_driveway(ORIGIN, FP, &far), DrivewayPlan::NoRoad);
    }

    #[test]
    fn driveway_leaves_the_edge_facing_the_road_and_ends_on_it() {
        // Road along z = 62, ~9 tiles south of the footprint's far edge (z = 53).
        let net = net_with((30, 62), (80, 62));
        let DrivewayPlan::Route { from, to } = plan_driveway(ORIGIN, FP, &net) else {
            panic!("expected a driveway");
        };
        // Entrance: the tile just outside the south edge, inside the footprint's x span.
        assert!((50.0..54.0).contains(&from.x), "from={from}");
        assert!((from.y - 53.5).abs() < 0.01, "from={from}");
        // Target on the road row, straight across.
        assert!((to.y - 62.5).abs() < 0.01 && (50.0..54.0).contains(&to.x), "to={to}");
    }

    #[test]
    fn rail_does_not_count_as_a_road() {
        let mut net = CorridorNetwork::default();
        net.add_segment(
            CorridorKind::Rail { profile: "rail_standard".into() },
            BuildSiteTile { x: 40, z: 53 },
            BuildSiteTile { x: 70, z: 53 },
        )
        .expect("rail");
        assert_eq!(plan_driveway(ORIGIN, FP, &net), DrivewayPlan::NoRoad);
    }

    #[test]
    fn fortifications_and_dams_take_no_driveway() {
        assert!(!archetype_takes_driveway(SiteArchetype::TrenchLine));
        assert!(!archetype_takes_driveway(SiteArchetype::Dam));
        assert!(archetype_takes_driveway(SiteArchetype::Factory));
        assert!(archetype_takes_driveway(SiteArchetype::FuelDepot));
    }

    #[test]
    fn driveway_is_connected_only_when_the_road_reaches_the_edge() {
        let mut net = net_with((30, 62), (80, 62));
        let DrivewayPlan::Route { from, to } = plan_driveway(ORIGIN, FP, &net) else {
            panic!("expected a driveway");
        };
        // A stub that stops 4 tiles short of the building: the old 14-tile reach called that
        // linked; a driveway must not.
        let short = BuildSiteTile { x: from.x as u32, z: from.y as u32 + 4 };
        net.add_segment(gravel(), BuildSiteTile { x: to.x as u32, z: to.y as u32 }, short)
            .expect("stub");
        assert!(corridor_ends_linked(&net, from, to, false, LINK_END_REACH_TILES));
        assert!(!corridor_ends_linked(&net, from, to, false, DRIVEWAY_END_REACH_TILES));
        // Finish it to the entrance tile: now connected.
        net.add_segment(gravel(), short, BuildSiteTile { x: from.x as u32, z: from.y as u32 })
            .expect("rest");
        assert!(corridor_ends_linked(&net, from, to, false, DRIVEWAY_END_REACH_TILES));
    }

    #[test]
    fn driveway_command_opens_one_intent_per_site_with_edge_reach() {
        let mut book = CorridorLinkBook::default();
        let cmd = CorridorLinkCommand::Driveway {
            owner_slot: 2,
            site_id: 7,
            footprint: footprint_box(ORIGIN, FP),
            kind: LinkKind::Road(DRIVEWAY_TIER),
            from: Vec2::new(51.5, 53.5),
            to: Vec2::new(51.5, 62.5),
            painted_approaches: Vec::new(),
        };
        apply_link_command(&mut book, cmd.clone());
        apply_link_command(&mut book, cmd);
        assert_eq!(book.intents.len(), 1);
        let i = &book.intents[0];
        assert_eq!(i.owner_slot, 2, "AI driveways keep the faction slot");
        assert_eq!(i.driveway_site, Some(7));
        assert!((i.reach_tiles - DRIVEWAY_END_REACH_TILES).abs() < 1e-6);
        assert_eq!(i.phase, LinkPhase::Open);
    }

    #[test]
    fn driveway_on_flat_ground_queues_road_works() {
        let net = net_with((30, 62), (80, 62));
        let DrivewayPlan::Route { from, to } = plan_driveway(ORIGIN, FP, &net) else {
            panic!("expected a driveway");
        };
        let mut book = CorridorLinkBook::default();
        apply_link_command(
            &mut book,
            CorridorLinkCommand::Driveway {
                owner_slot: 0,
                site_id: 1,
                footprint: footprint_box(ORIGIN, FP),
                kind: LinkKind::Road(DRIVEWAY_TIER),
                from,
                to,
                painted_approaches: Vec::new(),
            },
        );
        let mut queue = ConstructionPlanQueue::default();
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &flat, &dry, UVec2::new(128, 128));
        assert!(n > 0, "driveway must queue at least one stretch");
        assert!(book.intents[0].gaps.is_empty(), "{:?}", book.intents[0].gaps);
    }

    #[test]
    fn site_committed_before_any_road_gets_its_driveway_once_a_road_arrives() {
        use crate::strategic::{LayerType, SiteId};
        let mut app = App::new();
        app.add_message::<CorridorLinkCommand>()
            .init_resource::<CorridorNetwork>()
            .add_systems(Update, queue_driveways_for_new_sites_system);
        let owner = app.world_mut().spawn(FactionSlot(1)).id();
        app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId(42),
                origin: ORIGIN,
                footprint: FP,
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
            ConstructionSite {
                site_id: 42,
                owner,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Planned,
                operational_readiness: 0.0,
            },
        ));
        app.update();
        let sent = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<CorridorLinkCommand>>()
                .drain()
                .collect::<Vec<_>>()
        };
        assert!(sent(&mut app).is_empty(), "no road yet");
        app.world_mut()
            .resource_mut::<CorridorNetwork>()
            .add_segment(gravel(), BuildSiteTile { x: 30, z: 62 }, BuildSiteTile { x: 80, z: 62 })
            .expect("road");
        app.update();
        let got = sent(&mut app);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(matches!(
            got[0],
            CorridorLinkCommand::Driveway { owner_slot: 1, site_id: 42, .. }
        ));
        // Asked once only.
        app.world_mut()
            .resource_mut::<CorridorNetwork>()
            .add_segment(gravel(), BuildSiteTile { x: 30, z: 70 }, BuildSiteTile { x: 80, z: 70 })
            .expect("road 2");
        app.update();
        assert!(sent(&mut app).is_empty());
    }

    #[test]
    fn a_waiting_authored_site_asks_again_only_when_the_roads_move() {
        use crate::construction::studio_entrance::DoorLayout;
        use crate::strategic::{LayerType, SiteId};
        let fp = FootprintTiles { width: 3, depth: 2 };
        let doors = DoorLayout::parse(serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [], "pads": [], "reserved_open": [[9, 5]]}
        }))
        .expect("access parses")
        .placed(ORIGIN, fp, 0, false)
        .expect("placed");
        let mut app = App::new();
        app.add_message::<CorridorLinkCommand>()
            .init_resource::<CorridorNetwork>()
            .add_systems(Update, queue_driveways_for_new_sites_system);
        let owner = app.world_mut().spawn(FactionSlot(0)).id();
        app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId(9),
                origin: ORIGIN,
                footprint: fp,
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
            ConstructionSite {
                site_id: 9,
                owner,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Planned,
                operational_readiness: 0.0,
            },
            doors,
        ));
        let sent = |app: &mut App| {
            app.update();
            app.world_mut().resource_mut::<Messages<CorridorLinkCommand>>().drain().count()
        };
        assert_eq!(sent(&mut app), 1);
        app.world_mut().resource_mut::<CorridorNetwork>().set_changed();
        assert_eq!(sent(&mut app), 0, "marked changed, same roads");
        app.world_mut()
            .resource_mut::<CorridorNetwork>()
            .add_segment(gravel(), BuildSiteTile { x: 30, z: 62 }, BuildSiteTile { x: 80, z: 62 })
            .expect("road");
        assert_eq!(sent(&mut app), 1);
    }

    #[test]
    fn alternatives_list_other_roads_nearest_first() {
        let mut net = net_with((30, 62), (80, 62)); // 9 tiles south of the far edge
        net.add_segment(gravel(), BuildSiteTile { x: 40, z: 40 }, BuildSiteTile { x: 70, z: 40 })
            .expect("north road, ~10 tiles");
        let (lo, hi) = footprint_box(ORIGIN, FP);
        let alts = driveway_alternatives(lo, hi, &net, 4);
        assert_eq!(alts.len(), 2, "{alts:?}");
        assert!((alts[0].1.y - 62.5).abs() < 0.01, "south road first: {alts:?}");
        assert!((alts[1].1.y - 40.5).abs() < 0.01, "then north: {alts:?}");
        assert!((alts[1].0.y - 49.5).abs() < 0.01, "north entrance on the north edge: {alts:?}");
    }

    #[test]
    fn blocked_driveway_retargets_to_a_road_it_can_reach() {
        // South road behind a cliff (any step into z > 56 climbs 300 m); the north road is flat.
        let mut net = net_with((30, 62), (80, 62));
        net.add_segment(gravel(), BuildSiteTile { x: 40, z: 40 }, BuildSiteTile { x: 70, z: 40 })
            .expect("north road");
        let DrivewayPlan::Route { from, to } = plan_driveway(ORIGIN, FP, &net) else {
            panic!("expected a driveway");
        };
        assert!(to.y > 60.0, "first pick is the south road");
        let mut book = CorridorLinkBook::default();
        apply_link_command(
            &mut book,
            CorridorLinkCommand::Driveway {
                owner_slot: 0,
                site_id: 1,
                footprint: footprint_box(ORIGIN, FP),
                kind: LinkKind::Road(DRIVEWAY_TIER),
                from,
                to,
                painted_approaches: Vec::new(),
            },
        );
        let cliff = |p: Vec2| if p.y > 56.0 { 400.0 } else { 100.0 };
        let dry = |_: IVec2| 0.0;
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &cliff, &dry, UVec2::new(128, 128));
        let i = &book.intents[0];
        assert!(n > 0, "retarget must queue works: {:?}", i.gaps);
        assert!(i.to.y < 45.0, "now heads for the north road: {}", i.to);
        assert!(i.from.y < 50.0, "entrance moved to the north edge: {}", i.from);
        assert_eq!(i.route_note.as_deref(), Some("retargeted"));
    }

    /// Commit-shaped studio refinery (turn 0, doors on the +Z street edge) through the driveway
    /// owner; returns the opened intent's book and the primary door approach.
    fn studio_driveway(net: CorridorNetwork) -> (CorridorLinkBook, Vec2) {
        use crate::construction::studio_entrance::{promoted_refinery_frontage, DoorLayout};
        use crate::strategic::{LayerType, SiteId};
        let doors = DoorLayout::parse(promoted_refinery_frontage())
            .unwrap()
            .placed(ORIGIN, FP, 0, false)
            .expect("4 x 3 tiles at turn 0");
        let approach = doors.approach().expect("legacy door");
        let mut app = App::new();
        app.add_message::<CorridorLinkCommand>()
            .insert_resource(net)
            .add_systems(Update, queue_driveways_for_new_sites_system);
        let owner = app.world_mut().spawn(FactionSlot(0)).id();
        app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId(5),
                origin: ORIGIN,
                footprint: FP,
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: Some("studio_refinery_test".into()),
                placement: None,
            },
            ConstructionSite {
                site_id: 5,
                owner,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Planned,
                operational_readiness: 0.0,
            },
            doors,
        ));
        app.update();
        let sent: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<CorridorLinkCommand>>()
            .drain()
            .collect();
        assert_eq!(sent.len(), 1, "{sent:?}");
        let mut book = CorridorLinkBook::default();
        apply_link_command(&mut book, sent[0].clone());
        assert_eq!(book.intents[0].from, approach, "driveway leaves the primary door");
        (book, approach)
    }

    /// Ground rises 300 m past z = 54.5: nothing in front of the street doors is buildable.
    fn walled_street(p: Vec2) -> f32 {
        if p.y > 54.5 { 400.0 } else { 100.0 }
    }

    #[test]
    fn studio_door_with_blocked_street_and_no_other_road_reports_a_gap() {
        let (mut book, approach) = studio_driveway(net_with((30, 59), (80, 59)));
        let dry = |_: IVec2| 0.0;
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net_with((30, 59), (80, 59)), &mut queue, &walled_street, &dry, UVec2::new(128, 128));
        let i = &book.intents[0];
        assert_eq!(n, 0);
        assert_eq!(i.gaps.len(), 1, "blocked, not silent: {:?}", i.gaps);
        assert!(i.gaps[0].reason.starts_with("no legal assist corridor"), "{:?}", i.gaps);
        assert_eq!(i.from, approach, "still asks from the door");
    }

    /// Painted doors only: with the street walled off and the only other road behind the
    /// building, the driveway reports a gap instead of leaving a wall without a door or cutting
    /// back through the building.
    #[test]
    fn studio_door_with_blocked_street_never_drives_from_a_wall_without_a_door() {
        let mut net = net_with((30, 59), (80, 59));
        net.add_segment(gravel(), BuildSiteTile { x: 40, z: 40 }, BuildSiteTile { x: 70, z: 40 })
            .expect("back road");
        let (mut book, approach) = studio_driveway(net.clone());
        assert_eq!(book.intents[0].painted_approaches.len(), 2, "both doors ride the intent");
        let dry = |_: IVec2| 0.0;
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &walled_street, &dry, UVec2::new(128, 128));
        let i = &book.intents[0];
        assert_eq!(n, 0, "no door reaches a road: {:?} -> {:?}", i.from, i.to);
        assert_eq!(i.gaps.len(), 1, "blocked, not silent: {:?}", i.gaps);
        assert_eq!(i.from, approach, "still asks from the primary door");
    }

    /// The bank rises only in front of the primary door (bay 5): the driveway moves to the second
    /// painted door span (bay 11) on the same street face.
    #[test]
    fn studio_door_with_blocked_primary_retargets_to_the_second_door_span() {
        let net = net_with((30, 59), (80, 59));
        let (mut book, approach) = studio_driveway(net.clone());
        let second = book.intents[0].painted_approaches[1];
        assert_eq!(second, Vec2::new(52.5, 53.5));
        let bank = |p: Vec2| if p.y > 54.5 && p.x < 52.0 && p.x > 46.0 { 400.0 } else { 100.0 };
        let dry = |_: IVec2| 0.0;
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &bank, &dry, UVec2::new(128, 128));
        let i = &book.intents[0];
        assert!(n > 0, "{:?}", i.gaps);
        assert_ne!(i.from, approach, "primary door is banked off");
        assert_eq!(i.from, second, "leaves a painted door, not a wall");
        assert_eq!(i.route_note.as_deref(), Some("retargeted"));
        assert!(i.to.y > 58.0, "same street: {}", i.to);
    }

    #[test]
    fn door_candidates_skip_drives_through_the_building() {
        let (lo, hi) = footprint_box(ORIGIN, FP);
        assert!(segment_crosses_box(Vec2::new(51.5, 53.5), Vec2::new(51.5, 40.5), lo, hi));
        assert!(!segment_crosses_box(Vec2::new(51.5, 53.5), Vec2::new(51.5, 59.5), lo, hi));
        assert!(!segment_crosses_box(Vec2::new(49.5, 49.5), Vec2::new(49.5, 59.5), lo, hi), "along the west wall");
    }

    /// ACCESS-ROAD-WRITE P0: a road across a committed site's reserved open tile is rejected, and
    /// a road clear of it is not.
    #[test]
    fn road_reservation_conflict_flags_a_crossing_road() {
        let mut book = DoorApproachBook::default();
        let court = IVec2::new(52, 51);
        book.reserve(7, vec![court]);
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(51, 51), court, IVec2::new(53, 51)], None),
            Some(court),
            "a road through the reserved court must be flagged"
        );
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(51, 50), IVec2::new(53, 50)], None),
            None,
            "a road clear of the reservation is legal"
        );
    }

    #[test]
    fn driveway_requires_outward_vehicle_endpoint_and_rejects_own_courtyard() {
        let mut book = DoorApproachBook::default();
        let tie = IVec2::new(52, 51);
        let court = tie + IVec2::X * 3;
        book.replace_claims(7, vec![
            (court, AccessClaim::Hard),
            (tie, AccessClaim::Connection {
                tie_id: "loading".into(),
                service: AccessService::Vehicle,
                facing: IVec2::X,
            }),
        ]).unwrap();
        let start = tie.as_vec2() + Vec2::splat(0.5);
        let endpoint = RoadEndpoint::Driveway { owner: 7, facing: IVec2::X };
        let verdict = |path: &[Vec2]| road_reservation_verdict(Some(&book), path, RoadTier::Gravel, endpoint);
        assert_eq!(verdict(&[start, start + Vec2::X]), RoadReservationVerdict::Clear);
        assert_eq!(verdict(&[start, start - Vec2::X]), RoadReservationVerdict::Blocked(tie));
        assert_eq!(verdict(&[start, start + Vec2::new(1., 3.)]), RoadReservationVerdict::Blocked(tie));
        assert_eq!(verdict(&[start - Vec2::X, start + Vec2::X]), RoadReservationVerdict::Blocked(tie));
        assert_eq!(verdict(&[start, start + Vec2::X * 4.]), RoadReservationVerdict::Blocked(court));
        assert_eq!(road_reservation_conflict(&book, &[court], Some(7)), Some(court));
    }

    /// ACCESS-ROAD-WRITE: demolish releases the reservation, so a later road may use the tile.
    #[test]
    fn demolish_release_clears_the_reservation() {
        let mut book = DoorApproachBook::default();
        let court = IVec2::new(52, 51);
        book.reserve(7, vec![court]);
        assert_eq!(road_reservation_conflict(&book, &[court], None), Some(court));
        book.release(7);
        assert_eq!(road_reservation_conflict(&book, &[court], None), None);
    }

    /// ACCESS-ROAD-WRITE: the reservation is re-derived from the authored access object on save
    /// and reload, so the read rule keeps protecting the same open tile across a round-trip.
    #[test]
    fn reservation_round_trips_through_reload_geometry() {
        use crate::construction::studio_entrance::DoorLayout;
        let plan = || serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [], "pads": [],
                "reserved_open": [[9, 5]]}
        });
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = FootprintTiles { width: 3, depth: 2 };
        let tiles = DoorLayout::parse(plan())
            .expect("saved access parses")
            .placed(origin, fp, 0, false)
            .expect("placed")
            .authored_access()
            .expect("authored")
            .reserved_open_tiles
            .clone();
        assert_eq!(tiles, vec![IVec2::new(52, 51)]);

        let mut book = DoorApproachBook::default();
        book.reserve(7, tiles.clone());
        assert_eq!(road_reservation_conflict(&book, &tiles, None), Some(IVec2::new(52, 51)));

        // Reload: re-parse the same saved access; the geometry is identical, so the reservation
        // is re-reserved exactly and the rule still protects it.
        let reloaded = DoorLayout::parse(plan())
            .expect("reloaded access parses")
            .placed(origin, fp, 0, false)
            .expect("replaced")
            .authored_access()
            .expect("authored")
            .reserved_open_tiles
            .clone();
        assert_eq!(reloaded, tiles);
        book.release(7);
        book.reserve(7, reloaded);
        assert_eq!(road_reservation_conflict(&book, &[IVec2::new(52, 51)], None), Some(IVec2::new(52, 51)));
    }
}
