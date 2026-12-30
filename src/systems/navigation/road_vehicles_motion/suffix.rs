//! Immutable exact-cursor recovery, planned under the same per-frame budget as pair routes.
use super::*;
use crate::economy::logistics::orders::{RoadTrip, Vehicle};
use crate::economy::logistics::orders::suffix::{
    NoWay, SuffixAccessKey, SuffixClearance, SuffixFailure, SuffixKey, SuffixResult,
};
use crate::economy::logistics::routes::{RoadSpan, RoadSpanState, ON_ROAD_TILES};
use std::collections::BTreeMap;

pub(super) fn access_route(points: Vec<Vec2>, speed: f32, site: SiteId, entering: bool) -> TruckRoute {
    let mut route = offroad_route(points, speed, None);
    route.provenance = route.points.windows(2).map(|w| RoadSpan::Access {
        site: site.0, from: w[0].to_array(), to: w[1].to_array(), entering,
    }).collect();
    route
}

pub(super) fn append_route(route: &mut TruckRoute, tail: TruckRoute) {
    debug_assert_eq!(route.points.last(), tail.points.first());
    route.points.extend(tail.points.into_iter().skip(1));
    route.caps_mps.extend(tail.caps_mps);
    route.provenance.extend(tail.provenance);
}

fn span_ends(span: &RoadSpan) -> (Vec2, Vec2) {
    let (from, to) = match span {
        RoadSpan::Edge { from, to, .. } | RoadSpan::Offroad { from, to }
        | RoadSpan::Access { from, to, .. } => (*from, *to),
    };
    (Vec2::from_array(from), Vec2::from_array(to))
}

/// Conservative grid supercover including corner ties and both sides of an exact grid boundary.
/// False also means geometry is non-finite or the bounded walk cannot establish coverage.
pub(super) fn cells_open(a: Vec2, b: Vec2, mut open: impl FnMut(IVec2) -> bool) -> bool {
    if !(a.is_finite() && b.is_finite()) { return false; }
    let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
    let dx = bx - ax;
    let dy = by - ay;
    let sx = if dx > 0.0 { 1 } else if dx < 0.0 { -1 } else { 0 };
    let sy = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
    let mut c = a.floor().as_ivec2();
    let end = b.floor().as_ivec2();
    let boundary_x = sx == 0 && ax.fract() == 0.0;
    let boundary_y = sy == 0 && ay.fract() == 0.0;
    let mut check = |p: IVec2| open(p)
        && (!boundary_x || open(p - IVec2::X))
        && (!boundary_y || open(p - IVec2::Y))
        && (!(boundary_x && boundary_y) || open(p - IVec2::ONE));
    // Endpoint on an integer boundary touches the adjacent cells, independent of direction.
    let mut endpoint_cells = Vec::with_capacity(6);
    for (p, x, y) in [(c, ax, ay), (end, bx, by)] {
        if x.fract() == 0.0 { endpoint_cells.push(p - IVec2::X); }
        if y.fract() == 0.0 { endpoint_cells.push(p - IVec2::Y); }
        if x.fract() == 0.0 && y.fract() == 0.0 { endpoint_cells.push(p - IVec2::ONE); }
    }
    if !check(c) || endpoint_cells.into_iter().any(|p| !check(p)) { return false; }
    // Offroad bounds are normally much smaller than this, but corrupt save coordinates must not
    // turn a planning item into an unbounded walk.
    for _ in 0..131_072 {
        if c == end { return true; }
        let tx = match sx {
            1 if c.x != end.x => (c.x as f64 + 1.0 - ax) / dx,
            -1 if c.x != end.x => (c.x as f64 - ax) / dx,
            _ => f64::INFINITY,
        };
        let ty = match sy {
            1 if c.y != end.y => (c.y as f64 + 1.0 - ay) / dy,
            -1 if c.y != end.y => (c.y as f64 - ay) / dy,
            _ => f64::INFINITY,
        };
        if (tx - ty).abs() <= 1e-12 {
            if !check(c + IVec2::new(sx, 0)) || !check(c + IVec2::new(0, sy)) { return false; }
            c += IVec2::new(sx, sy);
        } else if tx < ty {
            c.x += sx;
        } else {
            c.y += sy;
        }
        if !check(c) { return false; }
    }
    false
}

#[derive(Clone, Copy)]
struct Endpoints<'a> {
    pair: (SiteId, SiteId),
    unload: [Vec2; 2],
    access: [Option<&'a [Vec2]>; 2],
}

impl Endpoints<'_> {
    fn key(self) -> SuffixAccessKey {
        std::array::from_fn(|i| (
            Some(self.unload[i].to_array().map(f32::to_bits)),
            self.access[i].map(|path| path.iter().map(|p| p.to_array().map(f32::to_bits)).collect()),
        ))
    }
    fn path(self, site: u32, entering: bool) -> Option<Vec<Vec2>> {
        let index = usize::from(entering);
        if self.pair_member(index).0 != site { return None; }
        let mut path = self.access[index]?.to_vec();
        if !entering { path.reverse(); }
        Some(path)
    }
    fn pair_member(self, index: usize) -> SiteId {
        if index == 0 { self.pair.0 } else { self.pair.1 }
    }
    fn valid(self) -> bool {
        self.unload.iter().all(|p| p.is_finite())
            && self.access.iter().flatten().all(|path| !path.is_empty() && path.iter().all(|p| p.is_finite()))
    }
}

/// Where an authored connector stretch sits in its access path. A stretch the path no longer has
/// is an access change; one it repeats cannot say which pass the truck is on.
fn unique_access_index(path: &[Vec2], a: Vec2, b: Vec2) -> Result<usize, SuffixFailure> {
    let mut matches = path.windows(2).enumerate().filter(|(_, w)| w[0] == a && w[1] == b);
    let first = matches.next().ok_or(SuffixFailure::MissingAccess)?.0;
    if matches.next().is_some() { return Err(SuffixFailure::UnknownProvenance); }
    Ok(first)
}

/// Validate full provenance rather than treating a reachable forward endpoint as proof that the
/// occupied span itself is open. Bridges use the road edge owner's closure/cap rules.
fn span_cap(planner: &TruckLegPlanner, span: &RoadSpan, endpoints: Endpoints<'_>) -> Option<f32> {
    if matches!(span, RoadSpan::Edge { .. }) {
        return match planner.roads.edge_span_state(span) {
            RoadSpanState::Open(cap) => Some(cap),
            RoadSpanState::Blocked | RoadSpanState::Gone => None,
        };
    }
    let (a, b) = span_ends(span);
    let field = planner.offroad.as_deref().filter(|f| !f.is_empty())?;
    if let RoadSpan::Access { site, entering, .. } = span {
        unique_access_index(&endpoints.path(*site, *entering)?, a, b).ok()?;
    }
    // Open ground is judged by the planner's own rule (`line_mul`, below): a
    // stricter one here held trucks on ramps every new trip drives. Yards stay strict.
    let yard = matches!(span, RoadSpan::Access { .. });
    if !cells_open(a, b, |p| (!yard || field.mul_at(p) > 0.0) && !planner.roads.tile_hard_blocked(p)) {
        return None;
    }
    let cap = crate::infrastructure::road_tier_table().offroad_speed_mps() * field.line_mul(a, b);
    (cap.is_finite() && cap > 0.0).then_some(cap)
}

/// How far (tiles) a truck may drive to get off ground that closed under it.
const ESCAPE_RADIUS_TILES: i32 = 8;
/// Share of open-ground speed while it picks its way off.
const ESCAPE_MUL: f32 = 0.2;

/// Speed off-road from where the truck stands to `b`. Only the ground ahead counts: a wall on the
/// part already driven cannot hold it. Ground that closed under the truck may be left (slowly) but
/// not entered again, and so may the one tile of rubble it stands on. Flood water still holds it.
fn forward_offroad_cap(planner: &TruckLegPlanner, origin: Vec2, b: Vec2) -> Option<f32> {
    // Backing off a broken bridge: the deck carries it to the bank, whatever is below.
    if planner.roads.bridge_way_off(origin) == Some(b) {
        return Some(crate::infrastructure::road_tier_table().offroad_speed_mps() * ESCAPE_MUL);
    }
    let field = planner.offroad.as_deref().filter(|f| !f.is_empty())?;
    let start = origin.floor().as_ivec2();
    let on_wall = field.mul_at(start) <= 0.0;
    // Rubble that fell where the truck stands: every way off starts on it.
    let on_rubble = planner.roads.tile_hard_blocked(start) && !planner.roads.tile_flooded(start);
    let mut left_wall = !on_wall;
    let open = cells_open(origin, b, |p| {
        if planner.roads.tile_hard_blocked(p) && !(on_rubble && p == start) { return false; }
        let clear = field.mul_at(p) > 0.0;
        // Walls next to the start are the patch the truck is leaving.
        let near_start = (p - start).abs().max_element() <= ESCAPE_RADIUS_TILES;
        if clear && p != start { left_wall = true; }
        clear || (on_wall && near_start && !left_wall)
    });
    if !open || (on_wall && field.mul_at(b.floor().as_ivec2()) <= 0.0) { return None; }
    let mul = if on_wall || on_rubble { ESCAPE_MUL } else {
        field.line_mul(origin, b).max(crate::systems::navigation::offroad_speed::MIN_PASSABLE_MUL)
    };
    let cap = crate::infrastructure::road_tier_table().offroad_speed_mps() * mul;
    (cap.is_finite() && cap > 0.0).then_some(cap)
}

/// Nearest open tile centre the truck can drive straight to, when the rest of its stretch closed.
fn nearest_way_off(planner: &TruckLegPlanner, origin: Vec2) -> Option<(Vec2, f32)> {
    let start = origin.floor().as_ivec2();
    let mut tiles: Vec<(f32, i32, i32)> = (-ESCAPE_RADIUS_TILES..=ESCAPE_RADIUS_TILES)
        .flat_map(|dy| (-ESCAPE_RADIUS_TILES..=ESCAPE_RADIUS_TILES).map(move |dx| start + IVec2::new(dx, dy)))
        .filter(|t| t.x >= 0 && t.y >= 0)
        .map(|t| (origin.distance_squared(t.as_vec2() + 0.5), t.y, t.x))
        .collect();
    tiles.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    tiles.into_iter().find_map(|(_, y, x)| {
        let centre = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        if centre == origin { return None; }
        forward_offroad_cap(planner, origin, centre).map(|cap| (centre, cap))
    })
}

fn geometry_matches(a: Vec2, b: Vec2, span: &RoadSpan, clipped: bool) -> bool {
    let (start, end) = span_ends(span);
    if !a.is_finite() || !b.is_finite() { return false; }
    // A truck joins a road and stops on it anywhere along its length, driving the span's way.
    if matches!(span, RoadSpan::Edge { .. }) {
        let along = |p: Vec2| {
            let t = (p - start).dot(end - start) / (end - start).length_squared().max(1e-6);
            ((-1e-4..=1.0001).contains(&t) && p.distance(start.lerp(end, t)) <= ON_ROAD_TILES + 1e-3).then_some(t)
        };
        return matches!((along(a), along(b)), (Some(ta), Some(tb)) if ta <= tb);
    }
    if b != end { return false; }
    if a == start { return true; }
    // Only a previously accepted or freshly built first suffix stretch may be clipped.
    // Allow the numerical error of existing f32 interpolation (never reproject the pose).
    if !clipped { return false; }
    let d = (end - start).as_dvec2();
    let len2 = d.length_squared();
    if len2 == 0.0 { return false; }
    let offset = (a - start).as_dvec2();
    let t = offset.dot(d) / len2;
    let eps = f64::from(start.abs().max(end.abs()).max_element().max(1.0)) * f64::from(f32::EPSILON) * 4.0;
    (0.0..=1.0).contains(&t) && (offset - d * t).length() <= eps
}

fn cursor_tiles(trip: &RoadTrip, key: &SuffixKey) -> Option<(Vec2, Vec2, Vec2)> {
    let a = *trip.points_m.get(key.segment)?;
    let b = *trip.points_m.get(key.segment + 1)?;
    let p = key.pose_m();
    let offset = f64::from_bits(key.offset_bits);
    let length = (f64::from(b[0]) - f64::from(a[0])).hypot(f64::from(b[1]) - f64::from(a[1]));
    if !length.is_finite() || !offset.is_finite() || offset < 0.0 || offset > length { return None; }
    let t = if length > 0.0 { (offset / length) as f32 } else { 0.0 };
    let exact = if offset == length { b } else if offset == 0.0 { a } else {
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    if p.map(f32::to_bits) != exact.map(f32::to_bits) { return None; }
    let origin = Vec2::from_array(p) / TILE_METRES_GAMEPLAY;
    if (origin * TILE_METRES_GAMEPLAY).to_array().map(f32::to_bits) != key.pose_bits { return None; }
    Some((Vec2::from_array(a) / TILE_METRES_GAMEPLAY, Vec2::from_array(b) / TILE_METRES_GAMEPLAY, origin))
}

fn valid_accepted(planner: &TruckLegPlanner, trip: &RoadTrip, key: &SuffixKey, ep: Endpoints<'_>) -> bool {
    if !ep.valid() || cursor_tiles(trip, key).is_none()
        || trip.provenance.len() + 1 != trip.points_m.len()
        || trip.caps_mps.len() != trip.provenance.len()
        || trip.points_m.last().map(|p| Vec2::from_array(*p) / TILE_METRES_GAMEPLAY) != Some(ep.unload[1]) {
        return false;
    }
    trip.points_m.windows(2).zip(&trip.provenance).zip(&trip.caps_mps)
        .enumerate().skip(key.segment).all(|(i, ((points, span), cap))| {
            let a = Vec2::from_array(points[0]) / TILE_METRES_GAMEPLAY;
            let b = Vec2::from_array(points[1]) / TILE_METRES_GAMEPLAY;
            let open = if i == key.segment && matches!(span, RoadSpan::Offroad { .. }) {
                forward_offroad_cap(planner, Vec2::from_array(key.pose_m()) / TILE_METRES_GAMEPLAY, b)
            } else {
                span_cap(planner, span, ep)
            };
            geometry_matches(a, b, span, trip.is_suffix && i == 0)
                && open.is_some_and(|new_cap| cap.is_finite() && *cap > 0.0 && *cap <= new_cap)
        })
}

fn build_candidate(
    planner: &mut TruckLegPlanner, trip: &RoadTrip, key: &SuffixKey, ep: Endpoints<'_>,
    concern: LogisticsPathConcern, tick: u64, no_way: &mut Option<NoWay>,
) -> Result<TruckRoute, SuffixFailure> {
    if !ep.valid() { return Err(SuffixFailure::MissingAccess); }
    let (a, b, origin) = cursor_tiles(trip, key).ok_or(SuffixFailure::UnknownProvenance)?;
    if trip.provenance.len() + 1 != trip.points_m.len() || trip.caps_mps.len() != trip.provenance.len() {
        return Err(SuffixFailure::UnknownProvenance);
    }
    let occupied = &trip.provenance[key.segment];
    if !geometry_matches(a, b, occupied, trip.is_suffix && key.segment == 0) {
        return Err(SuffixFailure::UnknownProvenance);
    }
    // Called back before it left the yard it was called back to: it has arrived.
    if origin == ep.unload[1] {
        let here = origin.to_array();
        return Ok(TruckRoute {
            points: vec![origin; 2],
            caps_mps: vec![crate::infrastructure::road_tier_table().offroad_speed_mps()],
            provenance: vec![RoadSpan::Offroad { from: here, to: here }],
        });
    }
    // Told to stop on the very stretch it is driving: it stops there, or turns back to it.
    if let (RoadSpan::Edge { id, from, to, profile, control_points }, None) = (occupied, ep.access[1]) {
        if let RoadSpanState::Open(cap) = planner.roads.edge_span_state(occupied) {
            let back = RoadSpan::Edge { id: *id, from: *to, to: *from, profile: profile.clone(), control_points: control_points.clone() };
            let goal = ep.unload[1];
            if let Some(span) = [occupied.clone(), back].into_iter().find(|span| geometry_matches(origin, goal, span, true)) {
                return Ok(TruckRoute { points: vec![origin, goal], caps_mps: vec![cap], provenance: vec![span] });
            }
        }
    }
    // Prove where an authored connector is before judging whether it is open: a changed or
    // repeated path must not be reported to the player as a closed road.
    // A yard that is gone (a finished works yard while a truck pulls out) has no path to prove.
    let yard_gone = matches!(occupied, RoadSpan::Access { site, .. } if ![ep.pair.0.0, ep.pair.1.0].contains(site));
    let connector = match occupied {
        RoadSpan::Access { site, entering, .. } if !yard_gone => {
            let path = ep.path(*site, *entering).ok_or(SuffixFailure::MissingAccess)?;
            let (start, end) = span_ends(occupied);
            let index = unique_access_index(&path, start, end)?;
            Some((path[index + 1..].to_vec(), *site, *entering))
        }
        _ => None,
    };
    // Off-road the truck is judged on what lies ahead; when that closed, or the ground under it
    // did, it drives to the nearest open ground and plans from there. The same goes for a road
    // that is gone (removed, or redrawn by a new junction) where dry ground is left under the
    // truck, and for a yard that is gone. A closed road or a standing yard's connector still holds it. A lost bridge does too, unless the
    // deck still leads back to a bank. So does a sound bridge whose road was redrawn over water.
    let under = planner.offroad.as_deref().is_none_or(|f| f.mul_at(origin.floor().as_ivec2()) <= 0.0);
    let road_gone = matches!(occupied, RoadSpan::Edge { .. }) && !under
        && planner.roads.edge_span_state(occupied) == RoadSpanState::Gone;
    let bank = matches!(occupied, RoadSpan::Edge { .. })
        .then(|| planner.roads.edge_span_state(occupied))
        .filter(|state| *state == RoadSpanState::Blocked || (under && *state == RoadSpanState::Gone))
        .and_then(|_| planner.roads.bridge_way_off(origin))
        .and_then(|bank| Some((bank, forward_offroad_cap(planner, origin, bank)?)));
    let (b, cap, first) = if let Some((bank, cap)) = bank {
        (bank, cap, RoadSpan::Offroad { from: origin.to_array(), to: bank.to_array() })
    } else if road_gone || yard_gone || matches!(occupied, RoadSpan::Offroad { .. }) {
        match forward_offroad_cap(planner, origin, b).filter(|_| !under) {
            Some(cap) if road_gone || yard_gone => (b, cap, RoadSpan::Offroad { from: origin.to_array(), to: b.to_array() }),
            Some(cap) => (b, cap, occupied.clone()),
            None => {
                let (exit, cap) = nearest_way_off(planner, origin).ok_or(SuffixFailure::BlockedOccupied)?;
                (exit, cap, RoadSpan::Offroad { from: origin.to_array(), to: exit.to_array() })
            }
        }
    } else {
        (b, span_cap(planner, occupied, ep).ok_or(SuffixFailure::BlockedOccupied)?, occupied.clone())
    };
    let mut route = TruckRoute { points: vec![origin], caps_mps: vec![], provenance: vec![] };
    let leads = usize::from(origin != b);
    if origin != b {
        route.points.push(b);
        route.caps_mps.push(cap);
        route.provenance.push(first);
    }
    // If the occupied span is an authored connector, follow its remaining exact directed
    // polyline before solving environment routes. Never cut across a yard or turn mid-span.
    let mut from = b;
    let mut on_arrival = false;
    let speed = crate::infrastructure::road_tier_table().offroad_speed_mps();
    if let Some((remaining, site, entering)) = connector {
        from = *remaining.last().ok_or(SuffixFailure::MissingAccess)?;
        append_route(&mut route, access_route(remaining, speed, SiteId(site), entering));
        on_arrival = entering;
    }
    if !on_arrival {
        let goal = ep.access[1].map_or(ep.unload[1], |p| p[0]);
        if from != goal {
            // A search that fails looks at the whole map. Only this part is put off: backing off a
            // broken bridge or flooded ground is decided above on every change.
            let (_, generation, closed) = planner.roads.suffix_topology_key();
            let search = NoWay {
                roads: (planner.roads.stamp_without_blocks(), generation, closed),
                from: from.to_array().map(f32::to_bits),
                goal: goal.to_array().map(f32::to_bits),
                tick,
                put_off: false,
            };
            if let Some(last) = no_way.as_mut().filter(|last| last.stands_for(&search)) {
                last.put_off = true;
                return Err(SuffixFailure::NoRoute);
            }
            *no_way = None;
            let Some(tail) = plan_leg_route(planner, from, goal, concern, tick) else {
                *no_way = Some(search);
                return Err(SuffixFailure::NoRoute);
            };
            if tail.points.first() != Some(&from) || tail.points.last() != Some(&goal) {
                return Err(SuffixFailure::NoRoute);
            }
            append_route(&mut route, tail);
        }
        if let Some(path) = ep.access[1] {
            append_route(&mut route, access_route(path.to_vec(), speed, ep.pair.1, true));
        }
    }
    if route.points.len() < 2 || route.points.last() != Some(&ep.unload[1])
        || route.provenance.len() + 1 != route.points.len() || route.caps_mps.len() != route.provenance.len()
        || (route.points[0] * TILE_METRES_GAMEPLAY).to_array().map(f32::to_bits) != key.pose_bits {
        return Err(SuffixFailure::NoRoute);
    }
    for (i, (w, span)) in route.points.windows(2).zip(&route.provenance).enumerate() {
        if !geometry_matches(w[0], w[1], span, i == 0) { return Err(SuffixFailure::UnknownProvenance); }
        // The first stretch was judged from the truck's position above.
        let cap = if i < leads { route.caps_mps[i] } else {
            span_cap(planner, span, ep).ok_or(SuffixFailure::BlockedSuffix)?
        };
        route.caps_mps[i] = route.caps_mps[i].min(cap);
        if !route.caps_mps[i].is_finite() || route.caps_mps[i] <= 0.0 { return Err(SuffixFailure::BlockedSuffix); }
    }
    Ok(route)
}

fn pair_matches(book: &SiteLegRouteBook, trip: &RoadTrip) -> bool {
    !book.pending.contains(&trip.pair()) && book.legs.get(&trip.pair()).is_some_and(|leg| {
        leg.is_reachable() && leg.route.points.len() == trip.points_m.len()
            && leg.route.points.iter().zip(&trip.points_m).all(|(p, m)| (*p * TILE_METRES_GAMEPLAY).to_array() == *m)
    })
}

/// Prepare suffix grants and attempts. Ordered round-robin between vehicles; caller reserves at
/// least half the frame budget for pending pair plans and spends unused slots on pairs.
pub(super) fn plan_suffixes<'a>(
    planner: &mut TruckLegPlanner,
    book: &mut SiteLegRouteBook,
    vehicles: &BTreeMap<VehicleId, Vehicle>,
    restore_epoch: u64,
    hard_key: ((u64, u32, u64), u64, u64),
    endpoints: impl Fn((SiteId, SiteId), &TruckLegPlanner) -> Option<([Vec2; 2], [Option<&'a [Vec2]>; 2])>,
    concern: impl Fn(SiteId) -> LogisticsPathConcern,
    tick: u64,
    budget: usize,
) -> usize {
    if book.suffix_restore_epoch != restore_epoch || book.suffix_hard_key.is_none() {
        // A loaded accepted revision must not collide with the next navigation result.
        book.revision = book.revision.max(vehicles.values().filter_map(|v| {
            v.road_trip.as_ref().map(|t| t.accepted_revision)
        }).max().unwrap_or(0));
    }
    if book.suffix_restore_epoch != restore_epoch {
        book.suffix_no_way.clear();
    }
    if book.suffix_restore_epoch != restore_epoch || book.suffix_hard_key != Some(hard_key) {
        book.suffix_results.clear();
        book.suffix_clearance.clear();
        book.suffix_access.clear();
        book.suffix_restore_epoch = restore_epoch;
        book.suffix_hard_key = Some(hard_key);
    }
    let mut todo = Vec::new();
    let mut resolved = BTreeMap::new();
    book.suffix_results.retain(|id, _| vehicles.get(id).is_some_and(|v| SuffixKey::of(v).is_some()));
    book.suffix_clearance.retain(|id, _| vehicles.get(id).is_some_and(|v| SuffixKey::of(v).is_some()));
    book.suffix_no_way.retain(|id, _| vehicles.get(id).is_some_and(|v| SuffixKey::of(v).is_some()));
    book.suffix_access.retain(|id, _| vehicles.get(id).is_some_and(|v| SuffixKey::of(v).is_some()));
    for (&id, v) in vehicles {
        let Some(key) = SuffixKey::of(v) else { continue; };
        let trip = v.road_trip.as_ref().expect("suffix key has trip");
        // Pair matching/awaiting the current pair plan remains the fast path for ordinary trips.
        // A pair already known to be cut may wait out a long retry back-off; the truck does not.
        let awaiting = book.pending.contains(&key.pair) && book.legs.get(&key.pair).is_none_or(|l| l.is_reachable());
        if !trip.is_suffix && (awaiting || pair_matches(book, trip)) {
            book.suffix_results.remove(&id);
            book.suffix_clearance.remove(&id);
            book.suffix_access.remove(&id);
            continue;
        }
        let Some(ep) = *resolved.entry(key.pair).or_insert_with(|| {
            endpoints(key.pair, planner).map(|(unload, access)| Endpoints { pair: key.pair, unload, access })
        }) else {
            book.suffix_results.remove(&id);
            book.suffix_clearance.remove(&id);
            book.suffix_access.remove(&id);
            continue;
        };
        let ep_key = ep.key();
        if book.suffix_access.get(&id) != Some(&ep_key) {
            book.suffix_results.remove(&id);
            book.suffix_clearance.remove(&id);
            book.suffix_access.insert(id, ep_key);
        }
        let clearance = SuffixClearance { generation: key.generation, revision: key.revision };
        if trip.is_suffix && book.suffix_clearance.get(&id) == Some(&clearance) {
            // After accepting a candidate, its exact old cursor key is stale but the accepted
            // immutable geometry remains cleared while hard/access state is unchanged.
            book.suffix_results.remove(&id);
            continue;
        }
        if book.suffix_results.get(&id).is_some_and(|r| r.key == key)
            && !book.suffix_no_way.get(&id).is_some_and(|n| n.due(tick)) {
            continue;
        }
        book.suffix_results.remove(&id);
        book.suffix_clearance.remove(&id);
        todo.push((id, key, ep));
    }
    let after = todo.partition_point(|(id, _, _)| book.suffix_cursor.is_some_and(|last| *id <= last));
    todo.rotate_left(after);
    let mut used = 0;
    for (id, key, ep) in todo.into_iter().take(budget) {
        used += 1;
        book.suffix_cursor = Some(id);
        let trip = vehicles[&id].road_trip.as_ref().expect("queued suffix has trip");
        if trip.is_suffix && valid_accepted(planner, trip, &key, ep) {
            book.suffix_clearance.insert(id, SuffixClearance { generation: key.generation, revision: key.revision });
            continue;
        }
        let mut no_way = book.suffix_no_way.remove(&id).map(|n| NoWay { put_off: false, ..n });
        let result = build_candidate(planner, trip, &key, ep, concern(key.pair.1), tick, &mut no_way);
        if no_way.is_some_and(|n| n.put_off) {
            book.suffix_searches_skipped += 1;
        } else {
            book.suffix_searches += 1;
        }
        if let Some(n) = no_way {
            book.suffix_no_way.insert(id, n);
        }
        book.revision = book.revision.wrapping_add(1);
        let revision = book.revision;
        let (route, failure) = match result {
            Ok(route) => {
                book.suffix_clearance.insert(id, SuffixClearance { generation: key.generation, revision });
                (Some(route), None)
            }
            Err(failure) => (None, Some(failure)),
        };
        book.suffix_results.insert(id, SuffixResult { key, revision, route, failure });
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffix_supercover_checks_corners_and_boundaries() {
        assert!(!cells_open(Vec2::new(0.5, 0.5), Vec2::new(2.5, 2.5), |p| p != IVec2::new(1, 0)));
        assert!(!cells_open(Vec2::new(1.0, 0.5), Vec2::new(1.0, 2.5), |p| p != IVec2::new(0, 1)));
        assert!(cells_open(Vec2::new(0.5, 0.5), Vec2::new(2.5, 2.5), |_| true));
        assert!(!cells_open(Vec2::new(2.5, 2.5), Vec2::new(0.5, 0.5), |p| p != IVec2::new(1, 0)));
    }

    #[test]
    fn suffix_does_not_accept_overlapping_but_reversed_provenance() {
        let span = RoadSpan::Offroad { from: [0.5, 0.5], to: [5.5, 0.5] };
        let on_road = RoadSpan::Edge {
            id: crate::systems::transport::TransportEdgeId(1), from: [0.5, 0.5], to: [8.5, 0.5],
            profile: "road".into(), control_points: Vec::new(),
        };
        let part = |a: f32, b: f32, z: f32| geometry_matches(Vec2::new(a, z), Vec2::new(b, z), &on_road, false);
        assert!(part(2.5, 6.5, 0.5) && part(0.5, 8.5, 0.5), "joins and stops along it");
        assert!(!part(6.5, 2.5, 0.5), "against its way");
        assert!(!part(2.5, 9.5, 0.5) && !part(2.5, 6.5, 2.5), "past its end, beside it");
        assert!(geometry_matches(Vec2::new(2.5, 0.5), Vec2::new(5.5, 0.5), &span, true));
        assert!(!geometry_matches(Vec2::new(2.5, 0.5), Vec2::new(5.5, 0.5), &span, false));
        assert!(!geometry_matches(Vec2::new(5.5, 0.5), Vec2::new(0.5, 0.5), &span, true));
    }
}

