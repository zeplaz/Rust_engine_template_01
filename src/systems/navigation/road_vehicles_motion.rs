//! Load-aware speed modifiers + NAV-06 path smoothing + MOVE-08 output filtering.
//!
//! Dual-cite: NEW **NAV-06** (aig3 4.4.6–4.4.7) · **MOVE-08** (aig3 output filtering /
//! capability-sensitive steering) · LEGACY `pathfinding` / `steering` (aig_e3).
//! Tile search stays on [`super::logistics_floodfill`]; motion consumers call
//! [`smooth_vehicle_tile_path`] then [`filter_vehicle_steering_output`] so trucks/buses
//! respect turn rate and accel limits (no jitter spikes).

use bevy::prelude::*;

use crate::economy::logistics::orders::{
    LogisticsOrderSimRes, LogisticsSiteRegistry, SiteId, SiteRole, VehicleId, VehiclePhase,
};
use crate::entities::vehicles::runtime::{Bus, Truck};
use crate::entities::components::Waypoints;
use crate::systems::sim_control::{SimControlState, SimStepClock};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::traits::LoadBasedSpeedModifier;

use super::logistics_floodfill::{logistics_grid_path, smooth_logistics_tile_path, LogisticsNodeArray, LogisticsTile};
use super::path_concerns::{front_haul_path_concern, LogisticsPathConcern, LogisticsPathConcernRegistry};
use super::cost_forecast::LogisticsCostForecastBook;
use crate::economy::logistics::orders::{PlannedLeg, SiteLegRouteBook};
use crate::economy::logistics::routes::{RoadSpan, TruckRoadNetwork, TruckRoute};

mod suffix;

/// Marks an entity whose waypoint motion is filtered by [`filter_vehicle_steering_output`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct RoadVehicleKinematics {
    pub velocity: Vec2,
    pub heading: Vec2,
}

/// Tracks which order-sim leg produced the current waypoint polyline (presentation motion only).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct TruckMotionLeg {
    pub vehicle_id: VehicleId,
    pub leg_key: u64,
    /// Accepted managed route revision or [`PlannedLeg::version`] for a legacy route.
    pub route_version: u64,
    /// Confirmed arc-length fraction for managed road travel. Legacy legs may glide between ticks.
    pub draw_fraction: f32,
    /// Where a managed truck is drawn: follows `draw_fraction` between sim steps, up to one step
    /// behind and never ahead of the confirmed position.
    pub shown_fraction: f32,
    /// Observed order-sim progress: last tick fraction seen, when it was seen (real seconds), the
    /// fraction per real second between ticks, and the size of the last tick step. The drawing
    /// moves at this rate, so it glides at any game speed; driving at `speed_mps` per real
    /// second crawled at x10 and snapped forward at every tick (the truck stutter).
    pub seen_fraction: f32,
    pub seen_at_s: f32,
    pub rate_per_s: f32,
    pub tick_step: f32,
}

impl TruckMotionLeg {
    #[must_use]
    pub fn new(vehicle_id: VehicleId) -> Self {
        Self {
            vehicle_id,
            leg_key: 0,
            route_version: 0,
            draw_fraction: 0.0,
            shown_fraction: 0.0,
            seen_fraction: 0.0,
            seen_at_s: -1.0,
            rate_per_s: 0.0,
            tick_step: 0.0,
        }
    }

    /// A new leg: progress is learned again from its first two ticks.
    pub fn forget_rate(&mut self, order_f: f32) {
        self.seen_fraction = order_f;
        self.seen_at_s = -1.0;
        self.rate_per_s = 0.0;
        self.tick_step = 0.0;
    }

    /// One presentation frame of a managed truck: drive from where it is drawn to the confirmed
    /// position over the time one sim step takes, so it neither hops at a step nor runs past the
    /// place the sim holds it at.
    pub fn follow_confirmed(&mut self, now_s: f32, dt: f32) {
        /// Longest step (real s) the drawing stretches over; a truck released after a long hold
        /// must not crawl off.
        const LONGEST_STEP_S: f32 = 2.5;
        let confirmed = self.draw_fraction;
        if self.seen_at_s < 0.0 || confirmed < self.shown_fraction {
            self.shown_fraction = confirmed;
            self.seen_fraction = confirmed;
            self.seen_at_s = now_s;
            self.rate_per_s = 0.0;
        } else if confirmed > self.seen_fraction {
            let step_s = (now_s - self.seen_at_s).clamp(dt.max(1e-3), LONGEST_STEP_S);
            self.rate_per_s = (confirmed - self.shown_fraction) / step_s;
            self.seen_fraction = confirmed;
            self.seen_at_s = now_s;
        }
        self.shown_fraction = (self.shown_fraction + self.rate_per_s * dt).min(confirmed);
    }

    /// One presentation frame: learn the order-sim rate from tick-to-tick progress, glide at it,
    /// stay within about one tick ahead, catch up smoothly when behind, never go backwards.
    /// `fallback_rate` (fraction / real s) is used until two ticks have been seen.
    pub fn glide(&mut self, order_f: f32, now_s: f32, dt: f32, fallback_rate: f32) {
        const EPS: f32 = 1e-6;
        if order_f + EPS < self.seen_fraction {
            // New leg or re-projected route: start learning again.
            self.forget_rate(order_f);
            self.seen_at_s = now_s;
        } else if self.seen_at_s < 0.0 {
            // First frame on this leg: the time base starts now.
            self.seen_fraction = order_f;
            self.seen_at_s = now_s;
        } else if order_f > self.seen_fraction + EPS {
            let step = order_f - self.seen_fraction;
            let span = (now_s - self.seen_at_s).max(1e-3);
            let observed = step / span;
            self.rate_per_s = if self.rate_per_s > 0.0 { self.rate_per_s * 0.6 + observed * 0.4 } else { observed };
            self.tick_step = step;
            self.seen_fraction = order_f;
            self.seen_at_s = now_s;
        }
        let rate = if self.rate_per_s > 0.0 { self.rate_per_s } else { fallback_rate };
        let mut f = self.draw_fraction + rate * dt;
        // Behind the sim (first frames, a stall, a missed tick): close the gap over ~0.25 s
        // instead of snapping.
        if f < order_f {
            f += (order_f - f) * (dt * 4.0).min(1.0);
        }
        // Lead at most one tick step (a default while the step is unknown).
        let lead = if self.tick_step > 0.0 { self.tick_step } else { 0.05 };
        f = f.min((order_f + lead).min(1.0));
        self.draw_fraction = f.max(self.draw_fraction.min(1.0)).min(1.0);
    }
}

/// Reused NAV-04 node array for truck tile path queries (sole writer: [`plan_site_leg_routes_system`]).
#[derive(Resource, Default)]
pub struct LogisticsGridPathScratch {
    pub nodes: LogisticsNodeArray,
}

impl LoadBasedSpeedModifier for Truck {
    fn speed_modifier(&self) -> f32 {
        let cap = self.vehicle.capacity.max(1) as f32;
        let load_ratio = self.current_load / cap;
        0.7 + (1.0 - load_ratio) * 0.7
    }
}

impl LoadBasedSpeedModifier for Bus {
    fn speed_modifier(&self) -> f32 {
        let cap = self.capacity.max(1) as f32;
        let passenger_ratio = self.passengers as f32 / cap;
        0.8 + (1.0 - passenger_ratio) * 0.8
    }
}

/// NAV-06: string-pull a logistics tile path for vehicle motion (open corridors → endpoints).
#[must_use]
pub fn smooth_vehicle_tile_path(
    path: &[(i32, i32)],
    width: i32,
    height: i32,
    tile_at: &mut impl FnMut(i32, i32) -> LogisticsTile,
) -> Vec<(i32, i32)> {
    smooth_logistics_tile_path(path, width, height, tile_at)
}

/// MOVE-08 capability limits for heavy vehicles (world units / sec, rad / sec).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehicleMotionLimits {
    pub max_speed: f32,
    pub max_accel: f32,
    pub max_turn_rate: f32,
}

impl VehicleMotionLimits {
    pub const TRUCK: Self = Self {
        max_speed: 8.0,
        max_accel: 3.0,
        max_turn_rate: 1.2,
    };
    pub const BUS: Self = Self {
        max_speed: 6.5,
        max_accel: 2.2,
        max_turn_rate: 0.9,
    };
}

/// MOVE-08: filter desired velocity by accel + turn-rate caps (capability-sensitive).
///
/// `heading` is the current facing unit vector (or zero → snap to desired direction).
/// Returns (filtered_velocity, new_heading_unit).
#[must_use]
pub fn filter_vehicle_steering_output(
    current_vel: Vec2,
    desired_vel: Vec2,
    heading: Vec2,
    limits: VehicleMotionLimits,
    dt: f32,
) -> (Vec2, Vec2) {
    let dt = dt.max(1e-4);
    let mut desired = desired_vel;
    let des_speed = desired.length();
    if des_speed > limits.max_speed {
        desired *= limits.max_speed / des_speed;
    }

    // Accel clamp toward desired.
    let delta = desired - current_vel;
    let max_delta = limits.max_accel * dt;
    let filtered = if delta.length_squared() > max_delta * max_delta {
        current_vel + delta.normalize_or_zero() * max_delta
    } else {
        desired
    };

    // Turn-rate clamp on heading.
    let want = if filtered.length_squared() > 1e-8 {
        filtered.normalize()
    } else if desired.length_squared() > 1e-8 {
        desired.normalize()
    } else {
        heading
    };
    let h = if heading.length_squared() > 1e-8 {
        heading.normalize()
    } else {
        want
    };
    let cross = h.x * want.y - h.y * want.x;
    let dot = h.dot(want).clamp(-1.0, 1.0);
    let ang = cross.atan2(dot);
    let max_ang = limits.max_turn_rate * dt;
    let applied = ang.clamp(-max_ang, max_ang);
    let (s, c) = applied.sin_cos();
    let new_heading = Vec2::new(h.x * c - h.y * s, h.x * s + h.y * c).normalize_or_zero();

    // Project filtered speed along new heading (no sideways jitter).
    let speed = filtered.length().min(limits.max_speed);
    (new_heading * speed, new_heading)
}

fn site_xz(registry: &LogisticsSiteRegistry, site: SiteId) -> Option<Vec2> {
    registry
        .travel
        .positions
        .get(&site)
        .map(|p| Vec2::new(p[0], p[1]))
        .or_else(|| registry.meta.get(&site).map(|m| Vec2::new(m.world_xz[0], m.world_xz[1])))
}

/// Where a truck pulls up at a site (tile units): the passable tile of the site's footprint or its
/// one-tile apron nearest `toward` (the other end of the leg). A building's centre can be a tile no
/// truck can stand on — a dam's centre is mid-river, a hillside plant's a slope — and planning to
/// it made the leg unreachable, so the haul never arrived. Sites without a footprint (depots,
/// yards) and an empty speed field keep their registered point.
fn site_approach_tile(
    centre_t: Vec2,
    toward_t: Vec2,
    footprint: Option<&crate::strategic::SiteFootprint>,
    field: Option<&super::offroad_speed::OffroadSpeedField>,
) -> Vec2 {
    let Some(field) = field else {
        return centre_t;
    };
    if field.is_empty() || field.mul_at(centre_t.floor().as_ivec2()) > 0.0 {
        return centre_t;
    }
    let Some(fp) = footprint.filter(|fp| !fp.tiles.is_empty()) else {
        // Point sites (depots, corridor works at a line's midpoint) can sit on a bank slope or the
        // water's edge: pull up at the nearest passable tile close by, as a driver would. A
        // bridge line's works sit mid-river, wider than that search: pull up on the bank next to
        // it that faces the other end of the leg (the near bridge head).
        return nearest_passable_near(centre_t, toward_t, field)
            .or_else(|| bank_toward(centre_t, toward_t, field))
            .unwrap_or(centre_t);
    };
    let tiles: std::collections::HashSet<IVec2> = fp.tiles.iter().copied().collect();
    let mut best: Option<(f32, Vec2)> = None;
    for t in &fp.tiles {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let c = *t + IVec2::new(dx, dz);
                // Footprint tiles once (dx = dz = 0); apron tiles from any neighbour.
                if (dx != 0 || dz != 0) && tiles.contains(&c) {
                    continue;
                }
                if field.mul_at(c) <= 0.0 {
                    continue;
                }
                let p = c.as_vec2() + Vec2::splat(0.5);
                let d = p.distance_squared(toward_t);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        }
    }
    best.map_or(centre_t, |(_, p)| p)
}

/// Tiles searched round a point site for somewhere a truck can stand.
const POINT_SITE_APPROACH_TILES: i32 = 4;

/// Passable tile within [`POINT_SITE_APPROACH_TILES`] of `centre_t` (tile units), nearest the
/// centre, ties toward `toward_t`.
fn nearest_passable_near(
    centre_t: Vec2,
    toward_t: Vec2,
    field: &super::offroad_speed::OffroadSpeedField,
) -> Option<Vec2> {
    let c = centre_t.floor().as_ivec2();
    let r = POINT_SITE_APPROACH_TILES;
    let mut best: Option<(i32, f32, Vec2)> = None;
    for dz in -r..=r {
        for dx in -r..=r {
            let t = c + IVec2::new(dx, dz);
            if field.mul_at(t) <= 0.0 {
                continue;
            }
            let p = t.as_vec2() + Vec2::splat(0.5);
            let key = (dx * dx + dz * dz, p.distance_squared(toward_t));
            if best.is_none_or(|(d, tw, _)| key.0 < d || (key.0 == d && key.1 < tw)) {
                best = Some((key.0, key.1, p));
            }
        }
    }
    best.map(|(_, _, p)| p)
}

/// How far a walled-in point site looks for a bank (tiles).
const POINT_SITE_BANK_TILES: i32 = 24;
/// Passable tiles at most this much farther from the site than the nearest one count as "the
/// bank next to it" (tiles): the river's two banks are about equally near a mid-river site.
const POINT_SITE_BANK_SLACK_TILES: f32 = 4.0;

/// A tile a truck can stand on next to a walled-in point site (a bridge line's works mid-river):
/// of the passable tiles nearly as close as the nearest one, the one nearest `toward_t` (the other
/// end of the leg) — the near bank, not the far one the truck cannot reach yet.
fn bank_toward(
    centre_t: Vec2,
    toward_t: Vec2,
    field: &super::offroad_speed::OffroadSpeedField,
) -> Option<Vec2> {
    let c = centre_t.floor().as_ivec2();
    let r = POINT_SITE_BANK_TILES;
    let mut dry: Vec<(f32, Vec2)> = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            let t = c + IVec2::new(dx, dz);
            if field.mul_at(t) > 0.0 {
                let p = t.as_vec2() + Vec2::splat(0.5);
                dry.push((p.distance(centre_t), p));
            }
        }
    }
    let nearest = dry.iter().map(|(d, _)| *d).fold(f32::INFINITY, f32::min);
    dry.into_iter()
        .filter(|(d, _)| *d <= nearest + POINT_SITE_BANK_SLACK_TILES)
        .min_by(|a, b| a.1.distance_squared(toward_t).total_cmp(&b.1.distance_squared(toward_t)))
        .map(|(_, p)| p)
}

/// Where a truck unloads at a site: its staging area's centre when it has one a truck can reach
/// (the laydown pad, cleared and joined to the road by its access track). While that tile is still
/// blocked (a yard just moved into standing trees), the open tile of the pad, else beside it,
/// nearest its centre: trucks park on the pad, and a trip that began at the building instead drew
/// them shooting across to it. Without a pad, [`site_approach_tile`].
fn site_unload_tile(
    centre_t: Vec2,
    toward_t: Vec2,
    site: Option<(Option<&crate::strategic::SiteFootprint>, Option<&crate::construction::site_staging::SiteStagingArea>)>,
    field: Option<&super::offroad_speed::OffroadSpeedField>,
) -> Vec2 {
    if let (Some((_, Some(area))), Some(field)) = (site, field) {
        if !field.is_empty() {
            if field.mul_at(area.centre.floor().as_ivec2()) > 0.0 {
                return area.centre;
            }
            let on_pad = area
                .tiles
                .iter()
                .filter(|t| field.mul_at(**t) > 0.0)
                .map(|t| t.as_vec2() + Vec2::splat(0.5))
                .min_by(|a, b| a.distance_squared(area.centre).total_cmp(&b.distance_squared(area.centre)));
            if let Some(p) = on_pad.or_else(|| nearest_passable_near(area.centre, toward_t, field)) {
                return p;
            }
        }
    }
    site_approach_tile(centre_t, toward_t, site.and_then(|(fp, _)| fp), field)
}

/// Whether a route (tile-unit waypoints, straight between them) crosses any of `tiles`.
fn route_crosses(points: &[Vec2], tiles: &std::collections::HashSet<IVec2>) -> bool {
    if tiles.is_empty() {
        return false;
    }
    points.windows(2).any(|w| {
        let n = (w[0].distance(w[1]) * 2.0).ceil().max(1.0) as usize;
        (0..=n).any(|k| tiles.contains(&(w[0] + (w[1] - w[0]) * (k as f32 / n as f32)).floor().as_ivec2()))
    })
}

/// Tiles blocked and whether any opened since a leg was checked (`None`: too long ago to say).
type BlockChange = Option<(std::collections::HashSet<IVec2>, bool)>;

/// Whether a change of walls, water or rubble can alter this leg: a reachable one when a block
/// lands on its route, an unreachable one when something opened.
fn change_matters(l: &PlannedLeg, change: &BlockChange) -> bool {
    change.as_ref().is_none_or(|(closed, opened)| {
        if l.is_reachable() { route_crosses(&l.route.points, closed) } else { *opened }
    })
}

/// Grid cell of a tile-space position (cell = floor).
fn xz_to_grid(xz: Vec2) -> (i32, i32) {
    (xz.x.floor() as i32, xz.y.floor() as i32)
}

/// Identifies the order-sim leg a truck's waypoints were planned for.
#[must_use]
pub fn truck_leg_key(v: &crate::economy::logistics::orders::Vehicle) -> u64 {
    // A train called back can change direction again on the same booking.
    let turned = v.turned_back.map_or(0, |(from, _)| (u64::from(from.0) + 1) << 48);
    let Some(a) = v.assignment.as_ref() else {
        return match v.phase {
            VehiclePhase::Returning(_) => turned ^ ((u64::from(v.at.0) << 32) | (u64::from(v.mode.drive_goal(v.home).0) << 8) | 5),
            _ => 0,
        };
    };
    let phase = match v.phase {
        VehiclePhase::Idle => 0u64,
        VehiclePhase::ToPickup(_) => 1,
        VehiclePhase::Loading(_) => 2,
        VehiclePhase::Hauling(_) => 3,
        VehiclePhase::Unloading(_) => 4,
        VehiclePhase::Returning(_) => 5,
    };
    turned ^ ((u64::from(a.order.0) << 16) | (u64::from(a.sink.0) << 8) | phase)
}

fn concern_for_sink(
    concerns: &LogisticsPathConcernRegistry,
    registry: &LogisticsSiteRegistry,
    sink: SiteId,
) -> LogisticsPathConcern {
    match registry.meta.get(&sink).map(|m| m.role) {
        Some(SiteRole::Front) => front_haul_path_concern(concerns),
        _ => concerns.default,
    }
}

/// Tiles the cross-country search may stray outside the leg's bounding box (to get round a lake
/// or a ridge). A tight box used to fail beside long rivers and then punch a straight line through
/// water — expand first, then fall back to the whole map before giving up.
const CROSS_COUNTRY_MARGIN_TILES: i32 = 48;

/// Cross-country waypoint polyline for a truck leg; positions in **tile units**, cell centres out.
/// With an off-road speed field (RD-2) the search minimises time over it (walls avoided, slow
/// ground skirted when that is quicker); without one every tile is open ground.
#[must_use]
pub fn plan_truck_tile_waypoints(
    scratch: &mut LogisticsNodeArray,
    from_xz: Vec2,
    to_xz: Vec2,
    concern: LogisticsPathConcern,
    forecast: Option<&LogisticsCostForecastBook>,
    depart_tick: u64,
    field: Option<&super::offroad_speed::OffroadSpeedField>,
) -> Vec<Vec2> {
    let (sx, sy) = xz_to_grid(from_xz);
    let (gx, gy) = xz_to_grid(to_xz);
    let field = field.filter(|f| !f.is_empty());
    // A wall at either end (a site centre mid-river, a cliff) can never be reached: answer now
    // instead of flood-filling the local box and then the whole map (409 600 cells at 640²) to
    // find that out — that ran up to LEG_PLANS_PER_FRAME times in one frame.
    if let Some(f) = field {
        if f.mul_at(IVec2::new(sx, sy)) <= 0.0 || f.mul_at(IVec2::new(gx, gy)) <= 0.0 {
            return vec![from_xz];
        }
    }
    let (map_w, map_h) = field.map_or((i32::MAX, i32::MAX), |f| (f.width as i32, f.height as i32));
    // Prefer a local box, then the full map — never invent a straight line through walls.
    let margins: &[i32] = if field.is_some() {
        &[CROSS_COUNTRY_MARGIN_TILES, i32::MAX]
    } else {
        &[0]
    };
    for &margin in margins {
        let min_x = if margin == i32::MAX {
            0
        } else {
            (sx.min(gx) - margin).max(0).min(sx.min(gx))
        };
        let max_x = if margin == i32::MAX {
            map_w.saturating_sub(1).max(sx.max(gx))
        } else {
            (sx.max(gx) + margin).min(map_w - 1).max(sx.max(gx))
        };
        let min_y = if margin == i32::MAX {
            0
        } else {
            (sy.min(gy) - margin).max(0).min(sy.min(gy))
        };
        let max_y = if margin == i32::MAX {
            map_h.saturating_sub(1).max(sy.max(gy))
        } else {
            (sy.max(gy) + margin).min(map_h - 1).max(sy.max(gy))
        };
        let width = max_x - min_x + 1;
        let height = max_y - min_y + 1;
        if width <= 0 || height <= 0 {
            continue;
        }
        let start = (sx - min_x, sy - min_y);
        let goal = (gx - min_x, gy - min_y);
        let mut tile = |lx: i32, ly: i32| {
            field.map_or_else(LogisticsTile::default, |f| {
                f.logistics_tile(IVec2::new(lx + min_x, ly + min_y))
            })
        };
        let Some(raw) = logistics_grid_path(
            width,
            height,
            start,
            goal,
            &mut tile,
            concern,
            forecast,
            depart_tick,
            scratch,
        ) else {
            continue;
        };
        let smooth = smooth_vehicle_tile_path(&raw.path, width, height, &mut tile);
        let corners: Vec<Vec2> = smooth
            .into_iter()
            .map(|(lx, ly)| Vec2::new((lx + min_x) as f32 + 0.5, (ly + min_y) as f32 + 0.5))
            .collect();
        return match field { Some(f) => straighten(&corners, f), None => corners };
    }
    // Unreachable without crossing a wall (deep water / dense stand): stay put rather than drive
    // through it. The road route wins when one exists; otherwise the order waits on a path.
    vec![from_xz]
}

/// Drop the corners a truck can drive straight past: the grid search only steps along the axes, so
/// open ground came out as right-angled legs. A shortcut must stay clear of walls and take no
/// longer than the way round (slow ground is still skirted).
fn straighten(points: &[Vec2], field: &super::offroad_speed::OffroadSpeedField) -> Vec<Vec2> {
    let time = |a: Vec2, b: Vec2| a.distance(b) / field.line_mul(a, b).max(1e-6);
    let mut out: Vec<Vec2> = points.first().copied().into_iter().collect();
    let mut at = 0;
    while at + 1 < points.len() {
        let mut round = 0.0;
        let mut next = at + 1;
        for j in at + 1..points.len() {
            round += time(points[j - 1], points[j]);
            if j > at + 1
                && time(points[at], points[j]) <= round * 1.001
                && suffix::cells_open(points[at], points[j], |p| field.mul_at(p) > 0.0)
            {
                next = j;
            }
        }
        out.push(points[next]);
        at = next;
    }
    out
}

/// Position and heading `fraction` (0..1) of the way along `points` by arc length.
#[must_use]
pub fn point_along_polyline(points: &[Vec2], fraction: f32) -> Option<(Vec2, Vec2)> {
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let first = *points.first()?;
    if points.len() < 2 || total < 1e-4 {
        return Some((first, Vec2::ZERO));
    }
    let mut left = total * fraction.clamp(0.0, 1.0);
    let last = points.len() - 2;
    for (i, w) in points.windows(2).enumerate() {
        let len = w[0].distance(w[1]);
        if left <= len || i == last {
            let dir = (w[1] - w[0]).normalize_or_zero();
            return Some((w[0] + dir * left.min(len), dir));
        }
        left -= len;
    }
    None
}

/// Arc length of a polyline (same units as `points`).
#[must_use]
pub fn polyline_length(points: &[Vec2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Fraction along `points` of the closest point to `world` (by chord distance).
#[must_use]
pub fn fraction_nearest_on_polyline(points: &[Vec2], world: Vec2) -> f32 {
    let total = polyline_length(points);
    if points.len() < 2 || total < 1e-4 {
        return 0.0;
    }
    let mut best_d2 = f32::INFINITY;
    let mut best_along = 0.0;
    let mut along = 0.0;
    for w in points.windows(2) {
        let ab = w[1] - w[0];
        let len = ab.length();
        if len < 1e-6 {
            continue;
        }
        let t = ((world - w[0]).dot(ab) / (len * len)).clamp(0.0, 1.0);
        let p = w[0] + ab * t;
        let d2 = p.distance_squared(world);
        if d2 < best_d2 {
            best_d2 = d2;
            best_along = along + len * t;
        }
        along += len;
    }
    (best_along / total).clamp(0.0, 1.0)
}

/// Truck leg planning inputs: the cross-country grid scratch, the cost forecast and the built
/// road network (one domain: how a truck gets from A to B).
#[derive(bevy::ecs::system::SystemParam)]
pub struct TruckLegPlanner<'w> {
    scratch: ResMut<'w, LogisticsGridPathScratch>,
    forecast: Option<Res<'w, LogisticsCostForecastBook>>,
    roads: TruckRoadNetwork<'w>,
    /// RD-2 off-road speed per tile (cross-country path, its time, and road ramps).
    offroad: Option<Res<'w, super::offroad_speed::OffroadSpeedField>>,
    /// Pairs the stuck-truck watchdog wants re-planned now (drained here).
    replan: Option<ResMut<'w, crate::economy::logistics::orders::LegReplanRequests>>,
}

/// Site pairs (re)planned per frame at most; pending pairs beyond the budget wait.
/// Each can fall back to a whole-map search, so keep the per-frame burst small (legs are cached
/// per network stamp; a handful a frame drains a full re-plan within a second or two).
const LEG_PLANS_PER_FRAME: usize = 4;
/// An unreachable pair is retried at most this often (sim steps) even when walls move: each
/// failed plan searches the whole map, and water edges move walls on most field rebuilds.
const UNREACHABLE_RETRY_STEPS: u64 = 120;
/// Back-off doublings for a pair that keeps failing while only walls / water move (120 → 3 840
/// steps).
const UNREACHABLE_BACKOFF_DOUBLINGS: u32 = 5;
/// Back-off doublings when the road network changed (120 → 480 steps): a new road is what usually
/// opens a leg, but while many lines build the network changes every few steps.
const UNREACHABLE_ROAD_BACKOFF_DOUBLINGS: u32 = 2;

/// Sim steps an unreachable leg waits before it is searched again: doubles with each failed plan
/// in a row, capped lower when the road network changed than when only walls or water moved.
#[must_use]
pub(crate) fn unreachable_retry_steps(failed_plans: u32, roads_changed: bool) -> u64 {
    let cap = if roads_changed { UNREACHABLE_ROAD_BACKOFF_DOUBLINGS } else { UNREACHABLE_BACKOFF_DOUBLINGS };
    UNREACHABLE_RETRY_STEPS << failed_plans.saturating_sub(1).min(cap)
}
/// A reachable leg is re-timed on new off-road speeds (same walls) at most this often (sim steps).
const SPEED_REFRESH_STEPS: u64 = 600;
/// Truck speed (m/s) the planner compares road and off-road routes at.
const PLAN_REF_TRUCK_MPS: f32 = 12.0;
/// Most site pairs kept; past this the least recently driven pairs are dropped. (Pruning by age
/// emptied the book under time skip, so idle pairs lost their measured trip time — R-1.)
const LEG_BOOK_CAP: usize = 512;

/// The route a truck drives between two sites (tile units): the built-road route unless the
/// cross-country path takes less effort than the road when clear (off-road time weighs
/// [`OFFROAD_RELUCTANCE`](crate::economy::logistics::routes::OFFROAD_RELUCTANCE) times, at
/// [`PLAN_REF_TRUCK_MPS`]; traffic never sends trucks off the road).
///
/// `None` = unreachable (no road and no land path). Callers must **not** invent a crawl stub —
/// that used to floor to 0.1 m/s in [`TruckRoute::time_s`] and finish in ~8 s, then snap.
fn plan_leg_route(
    planner: &mut TruckLegPlanner,
    from_t: Vec2,
    to_t: Vec2,
    concern: LogisticsPathConcern,
    depart_tick: u64,
) -> Option<TruckRoute> {
    let forecast = planner.forecast.as_deref();
    let field = planner.offroad.as_deref();
    let offroad = crate::infrastructure::road_tier_table().offroad_speed_mps();
    let mut pts =
        plan_truck_tile_waypoints(&mut planner.scratch.nodes, from_t, to_t, concern, forecast, depart_tick, field);
    let offroad_reachable = pts.len() >= 2;
    let cross_country = if offroad_reachable {
        let last = pts.len() - 1;
        pts[0] = from_t;
        pts[last] = to_t;
        Some(offroad_route(pts, offroad, field))
    } else {
        None
    };
    let road = planner.roads.route(forecast, depart_tick, from_t, to_t, PLAN_REF_TRUCK_MPS, field);
    let (Some(road), Some(cc)) = (road.as_ref(), cross_country.as_ref()) else {
        return road.or(cross_country);
    };
    // Traffic picks between road routes, never road vs trees: compare the road when clear.
    let road_clear_s = planner
        .roads
        .free_flow_effort_s(forecast, depart_tick, from_t, to_t, PLAN_REF_TRUCK_MPS, field)
        .unwrap_or_else(|| road.effort_s(PLAN_REF_TRUCK_MPS));
    if road_clear_s <= cc.effort_s(PLAN_REF_TRUCK_MPS) {
        Some(road.clone())
    } else {
        cross_country
    }
}

/// An off-road polyline timed over the speed field: each stretch capped at the off-road speed ×
/// its mean multiplier. A stretch through a wall (no way round found) crawls at the slowest
/// passable speed so the trip time stays finite (the road route wins when there is one).
#[must_use]
pub fn offroad_route(points: Vec<Vec2>, offroad_mps: f32, field: Option<&super::offroad_speed::OffroadSpeedField>) -> TruckRoute {
    let caps = points
        .windows(2)
        .map(|w| {
            let m = field.map_or(1.0, |f| f.line_mul(w[0], w[1]));
            offroad_mps * m.max(super::offroad_speed::MIN_PASSABLE_MUL)
        })
        .collect();
    let provenance = points.windows(2).map(|w| RoadSpan::Offroad {
        from: w[0].to_array(), to: w[1].to_array(),
    }).collect();
    TruckRoute { points, caps_mps: caps, provenance }
}

/// Site pair a vehicle's current or next leg drives, if it is moving or about to.
pub(crate) fn vehicle_leg_pair(v: &crate::economy::logistics::orders::Vehicle) -> Option<(SiteId, SiteId)> {
    // Trains run on rail legs (`rail_legs`), never on truck legs (no road load, no wear).
    if v.mode.is_rail() {
        return None;
    }
    vehicle_trip_pair(v)
}

/// Site pair any vehicle's current or next trip runs between (trucks and trains).
pub(crate) fn vehicle_trip_pair(v: &crate::economy::logistics::orders::Vehicle) -> Option<(SiteId, SiteId)> {
    if v.unknown_legacy_held { return None; }
    if let Some(trip) = &v.road_trip {
        return Some(trip.pair());
    }
    match (v.phase, &v.assignment) {
        // Plan the haul while loading so the trip time is ready when it departs.
        (VehiclePhase::Loading(_), Some(a)) => Some((a.source, a.sink)),
        _ => v.driving().map(|(pair, _)| pair),
    }
}

/// Cut pairs that open orders still need, as the haul itself or as an idle truck's way to the
/// pickup. No truck is sent on a cut pair, so without this nothing would ever ask for it again.
fn cut_pairs_orders_need(
    sim: &crate::economy::logistics::orders::LogisticsOrderSim,
    book: &SiteLegRouteBook,
) -> Vec<(SiteId, SiteId)> {
    let cut: Vec<_> = book.legs.iter().filter(|(_, l)| !l.is_reachable()).map(|(pair, _)| *pair).collect();
    if cut.is_empty() {
        return cut;
    }
    let hauls: std::collections::BTreeSet<_> =
        sim.orders.values().filter(|o| o.status.accepts_trips()).map(|o| (o.source, o.sink)).collect();
    let pickups: std::collections::BTreeSet<_> = hauls.iter().map(|(source, _)| *source).collect();
    let idle_at: std::collections::BTreeSet<_> =
        sim.vehicles.values().filter(|v| v.is_free() && !v.mode.is_rail()).map(|v| v.at).collect();
    cut.into_iter()
        .filter(|p| hauls.contains(p) || (idle_at.contains(&p.0) && pickups.contains(&p.1)))
        .collect()
}

/// Hauls of open orders whose way was never looked for. Only a truck on a pair asked for its plan,
/// so an order that got no truck could not tell "no route" from "no free truck".
fn unplanned_order_pairs(
    sim: &crate::economy::logistics::orders::LogisticsOrderSim,
    book: &SiteLegRouteBook,
    registry: &LogisticsSiteRegistry,
) -> std::collections::BTreeSet<(SiteId, SiteId)> {
    // A full book drops its oldest pairs: these would push out driven ones and come back each frame.
    let room = LEG_BOOK_CAP.saturating_sub(book.legs.len());
    let placed = |site: SiteId| registry.travel.positions.contains_key(&site);
    let pairs: std::collections::BTreeSet<_> = sim
        .orders
        .values()
        .filter(|o| o.status.accepts_trips() && o.source != o.sink)
        .map(|o| (o.source, o.sink))
        .filter(|(a, b)| !book.legs.contains_key(&(*a, *b)) && placed(*a) && placed(*b))
        .collect();
    pairs.into_iter().take(room).collect()
}

/// RD-1/RD-3 truck route planner. Sole writer of [`SiteLegRouteBook`]: plans every site pair a
/// vehicle drives (re-plans all when a road is built, flooded, buried or cleared). The order sim
/// times trips from it, presentation draws trucks along it.
pub fn plan_site_leg_routes_system(
    sim_ctrl: Res<SimControlState>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    concerns: Option<Res<LogisticsPathConcernRegistry>>,
    clock: Option<Res<SimStepClock>>,
    mut planner: TruckLegPlanner,
    mut book: ResMut<SiteLegRouteBook>,
    // Site footprint and laydown pad / depot yard (a depot has a yard but no footprint).
    footprints: Query<(
        Option<&crate::strategic::SiteFootprint>,
        Option<&crate::construction::site_staging::SiteStagingArea>,
        Option<&crate::construction::studio_entrance::SiteEntrances>,
        Option<&crate::construction::site_staging::SiteAccessTrack>,
    )>,
) {
    if !sim_ctrl.should_tick() {
        return;
    }
    let (Some(sim), Some(registry), Some(concerns)) = (sim, registry, concerns) else {
        return;
    };
    let tick = clock.as_ref().map(|c| c.steps).unwrap_or(0);
    let site_of = |site: SiteId| registry.entity_of.get(&site).and_then(|e| footprints.get(*e).ok());
    // A fire station's place is the road at its doors; its engines never use the builders' yard.
    let on_the_road = |site: SiteId| registry.meta.get(&site).is_some_and(|m| m.role == SiteRole::FireStation);
    // None is legacy access. An empty authored approach is a disconnected vehicle endpoint.
    let approach = |id| site_of(id).and_then(|(_, _, doors, track)| {
        // A works yard's track has waypoints too.
        doors.and_then(|d| d.authored_access()).map(|_| ()).or_else(|| track.filter(|t| !t.waypoints.is_empty()).map(|_| ()))?;
        Some(track.map_or(&[][..], |track| track.waypoints.as_slice()))
    });
    // Re-plan when roads change, or when off-road walls move onto a leg (water seeded, reservoir
    // impounds, flood): a leg planned on an early dry field kept driving through the river. Water
    // edges move some walls on most field rebuilds, so a leg re-plans only when a new wall lands
    // on its route (unreachable legs: when a wall opened anywhere). Speed-only changes re-time
    // reachable legs at a slower cadence.
    // Flood and rubble blocks are checked per route below (like walls), not through the stamp.
    let stamp = planner.roads.stamp_without_blocks();
    let topology_key = planner.roads.suffix_topology_key();
    let topology_identity_changed = book.suffix_hard_key.is_some_and(|(prior, _, _)|
        prior.1 != topology_key.1 || prior.2 != topology_key.2);
    if book.suffix_restore_epoch != registry.restore_epoch {
        // A restored world must not reuse pair plans from the previous overlay either.
        book.legs.clear();
        book.pending.clear();
    }
    let flood_revision = planner.roads.flood_revision();
    let mut flood_cache: std::collections::HashMap<u64, BlockChange> = std::collections::HashMap::new();
    let debris_revision = planner.roads.debris_revision();
    let mut debris_cache: std::collections::HashMap<u64, BlockChange> = std::collections::HashMap::new();
    let parts = planner.roads.stamp_parts();
    if parts != book.stamp_parts_seen {
        for (n, (a, b)) in parts.iter().zip(book.stamp_parts_seen).enumerate() {
            if *a != b {
                book.stamp_part_changes[n] += 1;
            }
        }
        book.stamp_parts_seen = parts;
    }
    // Off-road speeds and road traffic: soft, re-timed at `SPEED_REFRESH_STEPS`.
    let speed_revision = planner.offroad.as_deref().map_or(0, |f| f.revision)
        ^ planner.roads.soft_stamp().wrapping_mul(0x94D0_49BB_1331_11EB);
    let wall_revision = planner.offroad.as_deref().map_or(0, |f| f.wall_revision);
    let mut wall_cache: std::collections::HashMap<u64, BlockChange> = std::collections::HashMap::new();
    // A vehicle already at its next stop has no leg to drive (the order sim times it as 0).
    let mut wanted: std::collections::BTreeSet<_> =
        sim.sim.vehicles.values().filter_map(vehicle_leg_pair).filter(|(a, b)| a != b).collect();
    wanted.extend(cut_pairs_orders_need(&sim.sim, &book));
    wanted.extend(unplanned_order_pairs(&sim.sim, &book, &registry));
    let book = &mut *book;
    // Check cached legs as well as wanted legs. The order step can dispatch a truck onto an
    // inactive cached pair and advance it before the planner runs again.
    let mut todo: Vec<(u8, (SiteId, SiteId))> = Vec::new();
    let (mut n_new, mut n_roads, mut n_walls) = (0u64, 0u64, 0u64);
    for &pair in &wanted {
        if !book.legs.contains_key(&pair) {
            book.pending.insert(pair);
            todo.push((0, pair));
            n_new += 1;
        }
    }
    let works_now: std::collections::BTreeMap<SiteId, [f32; 2]> = registry
        .meta
        .iter()
        .filter(|(id, m)| m.role == SiteRole::Construction && approach(**id).is_none())
        .map(|(id, m)| (*id, m.world_xz))
        .collect();
    let moved = |id: SiteId, seen: &std::collections::BTreeMap<SiteId, [f32; 2]>| {
        works_now.get(&id).zip(seen.get(&id)).is_some_and(|(now, then)| now != then)
    };
    for (&pair, l) in &mut book.legs {
        let is_wanted = wanted.contains(&pair);
        if is_wanted {
            l.last_used_tick = tick;
        }
        let since = tick.saturating_sub(l.planned_tick);
        let roads_changed = l.network_stamp != stamp || topology_identity_changed;
        let endpoints = [approach(pair.0), approach(pair.1)];
        let access_stale = if l.is_reachable() {
            endpoints[0].is_some_and(|path| path.is_empty()
                || l.route.points.len() < path.len()
                || !l.route.points.iter().zip(path.iter().rev()).take(path.len()).all(|(a, b)| a == b))
                || endpoints[1].is_some_and(|path| path.is_empty() || !l.route.points.ends_with(path))
        } else {
            !endpoints.iter().flatten().any(|path| path.is_empty())
                && (endpoints[0].and_then(|p| p.last()).is_some_and(|p| *p != l.from_tile)
                    || endpoints[1].and_then(|p| p.last()).is_some_and(|p| *p != l.to_tile))
        } || moved(pair.0, &book.works_seen)
            || moved(pair.1, &book.works_seen);
        if roads_changed || access_stale {
            book.pending.insert(pair);
        }
        if !book.pending.contains(&pair) && l.wall_revision != wall_revision {
            let walls = wall_cache.entry(l.wall_revision).or_insert_with(|| {
                planner.offroad.as_deref().and_then(|f| f.walls_since(l.wall_revision)).map(|(c, o)| (c.into_iter().collect(), o))
            });
            if change_matters(l, walls) {
                book.pending.insert(pair);
            } else {
                // Walls moved elsewhere: this leg is still good as planned.
                l.wall_revision = wall_revision;
            }
        }
        if !book.pending.contains(&pair) && l.flood_revision != flood_revision {
            let flips = flood_cache.entry(l.flood_revision).or_insert_with(|| {
                planner.roads.flood_flips_since(l.flood_revision).map(|(c, o)| (c.into_iter().collect(), o))
            });
            if change_matters(l, flips) {
                book.pending.insert(pair);
            } else {
                // Flooding moved elsewhere: this leg is still good as planned.
                l.flood_revision = flood_revision;
            }
        }
        // A cleared road is as good as a new one to a leg that had no way through.
        let mut rubble_cleared = false;
        if l.debris_revision != debris_revision {
            let flips = debris_cache.entry(l.debris_revision).or_insert_with(|| {
                planner.roads.debris_flips_since(l.debris_revision).map(|(c, o)| (c.into_iter().collect(), o))
            });
            let matters = change_matters(l, flips);
            rubble_cleared = matters && !l.is_reachable();
            if matters {
                book.pending.insert(pair);
            } else {
                l.debris_revision = debris_revision;
            }
        }
        if !is_wanted {
            continue;
        }
        if book.pending.contains(&pair) {
            if access_stale || l.is_reachable() || since >= unreachable_retry_steps(l.failed_plans, roads_changed || rubble_cleared) {
                todo.push((0, pair));
                if roads_changed {
                    n_roads += 1;
                } else {
                    n_walls += 1;
                }
            }
        } else if l.is_reachable() && l.speed_revision != speed_revision && since >= SPEED_REFRESH_STEPS {
            todo.push((1, pair));
        }
    }
    book.works_seen = works_now;
    // The stuck-truck watchdog's pairs go first (a truck is standing on them). A pair just found
    // cut keeps its back-off: the truck looks for its own way on from where it stands.
    todo.sort_unstable();
    if let Some(req) = planner.replan.as_mut() {
        for pair in req.0.drain(..) {
            if book.legs.get(&pair).is_some_and(|l| {
                !l.is_reachable()
                    && tick.saturating_sub(l.planned_tick) < unreachable_retry_steps(l.failed_plans, l.network_stamp != stamp)
            }) {
                continue;
            }
            todo.retain(|(_, p)| *p != pair);
            if pair.0 != pair.1 {
                todo.insert(0, (0, pair));
            }
        }
    }
    // Reasons count what was due this frame (a pair waiting on the budget counts again next frame).
    book.plans_new += n_new;
    book.plans_roads += n_roads;
    book.plans_walls += n_walls;
    // Suffix validation and pair searches share one hard planning budget. Reserve half for
    // pair work when it is pending; unused suffix slots are immediately available to pairs.
    let suffix_budget = if todo.is_empty() { LEG_PLANS_PER_FRAME } else { LEG_PLANS_PER_FRAME / 2 };
    let hard_key = (topology_key, wall_revision, flood_revision);
    let suffix_used = suffix::plan_suffixes(
        &mut planner, book, &sim.sim.vehicles, registry.restore_epoch, hard_key,
        |pair, planner| {
            let (from_xz, to_xz) = (site_xz(&registry, pair.0)?, site_xz(&registry, pair.1)?);
            let fp_of = |site| site_of(site).filter(|_| !on_the_road(site)).map(|(footprint, staging, _, _)| (footprint, staging));
            let (from_c, to_c) = (from_xz / TILE_METRES_GAMEPLAY, to_xz / TILE_METRES_GAMEPLAY);
            let (exit, entry) = (approach(pair.0), approach(pair.1));
            let field = planner.offroad.as_deref();
            let from_t = exit.map_or_else(|| site_unload_tile(from_c, to_c, fp_of(pair.0), field), |path| path.last().copied().unwrap_or(from_c));
            let to_t = entry.map_or_else(|| site_unload_tile(to_c, from_t, fp_of(pair.1), field), |path| path.last().copied().unwrap_or(to_c));
            Some(([from_t, to_t], [exit, entry]))
        },
        |site| concern_for_sink(&concerns, &registry, site), tick, suffix_budget,
    );
    for (rank, pair) in todo.into_iter().take(LEG_PLANS_PER_FRAME - suffix_used) {
        if rank == 0 {
            book.plans_hard += 1;
        } else {
            book.plans_soft += 1;
        }
        let (Some(from_xz), Some(to_xz)) = (site_xz(&registry, pair.0), site_xz(&registry, pair.1)) else {
            continue;
        };
        let concern = concern_for_sink(&concerns, &registry, pair.1);
        let fp_of = |site| site_of(site).filter(|_| !on_the_road(site)).map(|(footprint, staging, _, _)| (footprint, staging));
        let (from_c, to_c) = (from_xz / TILE_METRES_GAMEPLAY, to_xz / TILE_METRES_GAMEPLAY);
        let field = planner.offroad.as_deref();
        let (exit, entry) = (approach(pair.0), approach(pair.1));
        let from_t = exit.map_or_else(|| site_unload_tile(from_c, to_c, fp_of(pair.0), field), |path| path.last().copied().unwrap_or(from_c));
        let to_t = entry.map_or_else(|| site_unload_tile(to_c, from_t, fp_of(pair.1), field), |path| path.last().copied().unwrap_or(to_c));
        let mul = |t: Vec2| field.map_or(1.0, |f| f.mul_at(t.floor().as_ivec2()));
        let (from_mul, to_mul) = (mul(from_t), mul(to_t));
        let planned = if exit.is_some_and(|p| p.is_empty()) || entry.is_some_and(|p| p.is_empty()) {
            None
        } else {
            let a = exit.map_or(from_t, |p| p[0]);
            let b = entry.map_or(to_t, |p| p[0]);
            let trunk = if a == b {
                Some(TruckRoute { points: vec![a], caps_mps: Vec::new(), provenance: Vec::new() })
            } else {
                plan_leg_route(&mut planner, a, b, concern, tick)
            };
            trunk.map(|mut route| {
                let speed = crate::infrastructure::road_tier_table().offroad_speed_mps();
                if let Some(exit) = exit {
                    let mut departure = suffix::access_route(exit.iter().rev().copied().collect(), speed, pair.0, false);
                    suffix::append_route(&mut departure, route);
                    route = departure;
                }
                if let Some(entry) = entry {
                    let arrival = suffix::access_route(entry.to_vec(), speed, pair.1, true);
                    suffix::append_route(&mut route, arrival);
                }
                route
            })
        };
        book.revision = book.revision.wrapping_add(1);
        let version = book.revision;
        let failed_before = book.legs.get(&pair).map_or(0, |l| l.failed_plans);
        let leg = match planned {
            Some(route) => PlannedLeg {
                route,
                version,
                network_stamp: stamp,
                last_used_tick: tick,
                planned_tick: tick,
                speed_revision,
                wall_revision,
                flood_revision,
                debris_revision,
                failed_plans: 0,
                from_tile: from_t,
                to_tile: to_t,
            },
            None => {
                book.plans_unreachable += 1;
                info!(
                    target: "logistics::legs",
                    "leg {}->{} unreachable (try {}, tick {}): from tile ({:.0},{:.0}) mul {:.2} -> to tile ({:.0},{:.0}) mul {:.2}",
                    pair.0 .0, pair.1 .0, failed_before + 1, tick, from_t.x, from_t.y, from_mul, to_t.x, to_t.y, to_mul
                );
                PlannedLeg {
                    wall_revision,
                    flood_revision,
                    debris_revision,
                    failed_plans: failed_before.saturating_add(1),
                    from_tile: from_t,
                    to_tile: to_t,
                    ..PlannedLeg::unreachable(version, stamp, tick)
                }
            }
        };
        book.legs.insert(pair, leg);
        book.pending.remove(&pair);
    }
    if book.legs.len() > LEG_BOOK_CAP {
        let mut ages: Vec<u64> = book.legs.values().map(|l| l.last_used_tick).collect();
        ages.sort_unstable();
        let cutoff = ages[book.legs.len() - LEG_BOOK_CAP];
        let mut excess = book.legs.len() - LEG_BOOK_CAP;
        book.legs.retain(|_, l| {
            if excess > 0 && l.last_used_tick <= cutoff {
                excess -= 1;
                false
            } else {
                true
            }
        });
        book.revision = book.revision.wrapping_add(1);
    }
    // Keep hard-stale tombstones only while a cached or requested leg can consume them.
    let book = &mut *book;
    book.pending.retain(|pair| wanted.contains(pair) || book.legs.contains_key(pair));
}

/// Truck proxies take managed waypoints and progress from the order sim. Legacy proxies still
/// read the route books for their waypoints.
pub fn sync_truck_motion_waypoints_system(
    sim_ctrl: Res<SimControlState>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    book: Res<SiteLegRouteBook>,
    rail_book: Option<Res<crate::economy::logistics::orders::SiteRailLegBook>>,
    mut q: Query<(
        &mut TruckMotionLeg,
        &mut Waypoints,
        Option<&mut RoadVehicleKinematics>,
    )>,
) {
    let (Some(sim), Some(registry)) = (sim, registry) else {
        return;
    };
    for (mut leg, mut wp, kin) in q.iter_mut() {
        let Some(v) = sim.sim.vehicles.get(&leg.vehicle_id) else {
            continue;
        };
        if v.unknown_legacy_held {
            wp.points.clear();
            wp.current_waypoint_index = 0;
            leg.draw_fraction = 0.0;
            if let Some(mut k) = kin { k.velocity = Vec2::ZERO; }
            continue;
        }
        if !sim_ctrl.should_tick() { continue; }
        let key = truck_leg_key(v);
        if let Some(trip) = &v.road_trip {
            let fraction = trip.fraction();
            let pose = Vec2::from_array(trip.confirmed_pose_m());
            let route_changed = leg.leg_key != key || leg.route_version != trip.accepted_revision
                || wp.points.is_empty()
                || (trip.points_m.is_empty() && wp.points.as_slice() != [pose]);
            if route_changed {
                let points = if trip.points_m.is_empty() {
                    vec![pose]
                } else {
                    trip.points_m.iter().copied().map(Vec2::from_array).collect()
                };
                // A new revision of the same line is no reason to snap the drawn truck forward.
                if leg.leg_key != key || wp.points != points {
                    leg.shown_fraction = fraction;
                    leg.forget_rate(fraction);
                }
                wp.points = points;
                wp.current_waypoint_index = 0;
            }
            if route_changed || leg.draw_fraction != fraction {
                if let Some(mut k) = kin {
                    k.velocity = Vec2::ZERO;
                    if let Some((_, heading)) = point_along_polyline(&wp.points, fraction) {
                        k.heading = heading;
                    }
                }
                leg.leg_key = key;
                leg.route_version = trip.accepted_revision;
                leg.draw_fraction = fraction;
            }
            continue;
        }
        let pair = match v.phase {
            VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) | VehiclePhase::Returning(_) => vehicle_trip_pair(v),
            _ => None,
        };
        let Some(pair) = pair else {
            continue;
        };
        // Trains follow their rail leg (RD-7), trucks their road / cross-country leg.
        let pending = !v.mode.is_rail() && book.pending.contains(&pair);
        let planned = if v.mode.is_rail() {
            rail_book.as_deref().and_then(|b| b.legs.get(&pair))
        } else if pending {
            None
        } else {
            book.legs.get(&pair)
        };
        let version = planned.map_or(0, |p| p.version);
        if leg.leg_key == key && leg.route_version == version && !wp.points.is_empty() {
            continue;
        }
        let order_f = match &v.phase {
            VehiclePhase::ToPickup(l) | VehiclePhase::Hauling(l) | VehiclePhase::Returning(l) => l.fraction(),
            _ => 0.0,
        };
        let old_pos = point_along_polyline(&wp.points, leg.draw_fraction.max(order_f))
            .map(|(p, _)| p)
            .or_else(|| wp.points.first().copied());
        let tiles = match planned {
            Some(p) if p.is_reachable() => p.route.points.clone(),
            // Unreachable: park at the origin site; do not invent a crawl stub.
            Some(_) => {
                let Some(a) = site_xz(&registry, pair.0) else {
                    continue;
                };
                vec![a / TILE_METRES_GAMEPLAY]
            }
            // Not planned yet: keep the current polyline if we already have one (avoids a
            // mid-leg flash); otherwise wait at the origin until the planner fills the pair (a
            // straight A→B bootstrap drove trucks across water and over hills).
            None if !pending && !wp.points.is_empty() && leg.leg_key == key => continue,
            None => {
                let Some(a) = site_xz(&registry, pair.0) else {
                    continue;
                };
                vec![a / TILE_METRES_GAMEPLAY]
            }
        };
        let new_points: Vec<Vec2> = tiles.into_iter().map(|p| p * TILE_METRES_GAMEPLAY).collect();
        // Mid-leg route swap: keep world position, re-time onto the new polyline.
        let reprojected = if leg.leg_key == key && !wp.points.is_empty() {
            old_pos.map(|p| fraction_nearest_on_polyline(&new_points, p))
        } else {
            None
        };
        if leg.leg_key != key {
            leg.forget_rate(order_f);
        }
        leg.leg_key = key;
        leg.route_version = version;
        leg.draw_fraction = reprojected.unwrap_or(order_f);
        wp.points = new_points;
        wp.current_waypoint_index = 0;
        if let Some(mut k) = kin {
            k.velocity = Vec2::ZERO;
            if wp.points.len() >= 2 {
                let d = wp.points[1] - wp.points[0];
                k.heading = d.normalize_or_zero();
            }
        }
    }
}

/// Metres either side of a truck over which its drawn path turns through a bend. Longer rounds the
/// corner off too much; much shorter and a truck on the inside lane stands still while it turns.
const BEND_EASE_M: f32 = 5.0;

/// Where a truck is drawn on `points` (m) at `fraction`, and its heading, eased through bends: the
/// mean place of the route [`BEND_EASE_M`] either side and the line between that stretch's ends.
/// The truck so moves the way it faces; its lane offset turns with it and never jumps. The window
/// shrinks to nothing at the route's ends, so it starts and arrives on the exact points. Drawing
/// only: progress along the route is not changed.
#[must_use]
pub fn eased_pose(points: &[Vec2], fraction: f32) -> Option<(Vec2, Vec2)> {
    let plain = point_along_polyline(points, fraction)?;
    let len = polyline_length(points);
    let along = len * fraction.clamp(0.0, 1.0);
    let ease = BEND_EASE_M.min(along).min(len - along);
    if ease < 0.05 {
        return Some(plain);
    }
    let (from, to) = (along - ease, along + ease);
    // Summed as offsets from the plain place, which keeps centimetres on a long route.
    let (mut sum, mut weight, mut start) = (Vec2::ZERO, 0.0, 0.0);
    let mut ends: Option<(Vec2, Vec2)> = None;
    for w in points.windows(2) {
        let seg = w[0].distance(w[1]);
        let (a, b) = (from.max(start), to.min(start + seg));
        if b > a {
            let at = |s: f32| w[0].lerp(w[1], (s - start) / seg) - plain.0;
            let (pa, pb) = (at(a), at(b));
            sum += (pa + pb) * 0.5 * (b - a);
            weight += b - a;
            ends = Some((ends.map_or(pa, |e| e.0), pb));
        }
        start += seg;
        if start >= to {
            break;
        }
    }
    let Some((first, last)) = ends.filter(|_| weight > 0.0) else {
        return Some(plain);
    };
    // A hairpin's two sides can cancel out: keep the plain heading there.
    let chord = last - first;
    let heading = if chord.length() > 0.01 { chord.normalize() } else { plain.1 };
    Some((plain.0 + sum / weight, heading))
}

/// Heading of [`eased_pose`]; zero without a route.
#[must_use]
pub fn eased_heading(points: &[Vec2], fraction: f32) -> Vec2 {
    if polyline_length(points) < 1e-3 {
        return Vec2::ZERO;
    }
    eased_pose(points, fraction).map_or(Vec2::ZERO, |(_, heading)| heading)
}

/// Move drawn trucks between order-sim ticks: managed trucks follow their confirmed position,
/// legacy legs glide. Sole writer of [`TruckMotionLeg::draw_fraction`] and `shown_fraction`
/// outside waypoint re-sync.
pub fn advance_truck_draw_fraction_system(
    time: Res<Time>,
    ctrl: Option<Res<SimControlState>>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    mut q: Query<(&mut TruckMotionLeg, &Waypoints, Option<&mut RoadVehicleKinematics>)>,
) {
    let Some(sim) = sim else {
        return;
    };
    // Paused: trucks hold where they are drawn (the glide runs on wall time, the sim does not).
    if ctrl.is_some_and(|c| !c.should_tick()) {
        return;
    }
    let dt = time.delta_secs().clamp(0.0, 0.25);
    if dt <= 0.0 {
        return;
    }
    let now_s = time.elapsed_secs();
    for (mut leg, wp, kin) in &mut q {
        let Some(v) = sim.sim.vehicles.get(&leg.vehicle_id) else {
            continue;
        };
        if v.road_trip.is_some() && !v.unknown_legacy_held && wp.points.len() >= 2 {
            leg.follow_confirmed(now_s, dt);
            if let Some(mut k) = kin {
                k.heading = eased_heading(&wp.points, leg.shown_fraction);
            }
            continue;
        }
        if v.unknown_legacy_held || v.road_trip.is_some() || leg.leg_key != truck_leg_key(v) || wp.points.len() < 2 {
            continue;
        }
        let order_f = match &v.phase {
            VehiclePhase::ToPickup(l) | VehiclePhase::Hauling(l) | VehiclePhase::Returning(l) => l.fraction(),
            _ => continue,
        };
        let len_m = polyline_length(&wp.points);
        if len_m < 1e-3 {
            continue;
        }
        let fallback = v.speed_mps.max(0.1) / len_m;
        leg.glide(order_f, now_s, dt, fallback);
    }
}

#[cfg(test)]
mod glide_tests {
    /// 1x speed, 60 frames a second, one confirmed step a second: the drawn truck moves every
    /// frame in even strides, never past the confirmed place, and stops where the sim holds it.
    #[test]
    fn a_managed_truck_moves_evenly_between_steps_and_never_ahead() {
        let mut leg = TruckMotionLeg::new(crate::economy::logistics::orders::VehicleId(1));
        let dt = 1.0 / 60.0;
        let (mut last, mut longest, mut stood) = (0.0_f32, 0.0_f32, 0);
        for frame in 0..600 {
            let now = frame as f32 * dt;
            leg.draw_fraction = (now.floor() * 0.05).min(0.3);
            leg.follow_confirmed(now, dt);
            assert!(leg.shown_fraction <= leg.draw_fraction + 1e-6, "ahead of the sim");
            let moved = leg.shown_fraction - last;
            assert!(moved >= -1e-6, "backwards");
            if (70..380).contains(&frame) {
                longest = longest.max(moved);
                stood += usize::from(moved < 1e-6);
            }
            last = leg.shown_fraction;
        }
        assert!(longest < 0.05 * dt * 1.5, "hopped {longest}");
        assert!(stood < 12, "stood still for {stood} frames while driving");
        assert!((last - 0.3).abs() < 1e-5, "stops at the held place");
    }

    /// Dam run, 2026-12-23: the HQ yard had moved into trees, trips began 4 tiles up the hill beside
    /// the HQ building, and trucks were drawn sliding there across a road bend.
    #[test]
    fn a_trip_starts_at_the_yard_even_while_its_centre_is_blocked() {
        use crate::construction::site_staging::SiteStagingArea;
        use crate::systems::navigation::offroad_speed::OffroadSpeedField;
        let mut field = OffroadSpeedField { width: 40, height: 40, mul: vec![1.0; 1600], ..Default::default() };
        let tiles: Vec<IVec2> = (0..3).flat_map(|x| (0..5).map(move |y| IVec2::new(10 + x, 10 + y))).collect();
        let area = SiteStagingArea { tiles: tiles.clone(), centre: Vec2::new(11.5, 12.5) };
        let (building, away) = (Vec2::new(16.5, 12.5), Vec2::new(30.5, 12.5));
        let start = |field: &OffroadSpeedField| site_unload_tile(building, away, Some((None, Some(&area))), Some(field));
        assert_eq!(start(&field), area.centre);
        field.mul[12 * 40 + 11] = 0.0;
        assert!(tiles.contains(&start(&field).floor().as_ivec2()), "another tile of the pad");
        for t in &tiles { field.mul[(t.y * 40 + t.x) as usize] = 0.0; }
        let beside = start(&field);
        assert!(beside.distance(area.centre) <= 3.0 && beside.distance(building) > 2.0, "beside the pad: {beside}");
    }

    #[test]
    fn heading_turns_through_a_corner_instead_of_snapping() {
        let bend = [Vec2::ZERO, Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0)];
        let mut last = eased_heading(&bend, 0.0);
        assert!(last.distance(Vec2::X) < 1e-4);
        assert!(eased_heading(&bend, 0.5).distance(Vec2::new(1.0, 1.0).normalize()) < 1e-3);
        for i in 1..=100 {
            let h = eased_heading(&bend, i as f32 / 100.0);
            assert!(last.angle_to(h).abs() < 0.8, "snapped at {i}");
            last = h;
        }
        assert!(last.distance(Vec2::Y) < 1e-4);
    }

    /// Road lab, 2026-12-22: off-road trips ran as right-angled L shapes over open ground.
    #[test]
    fn a_cross_country_path_over_open_ground_is_one_straight_line() {
        use crate::systems::navigation::offroad_speed::OffroadSpeedField;
        let mut field = OffroadSpeedField { width: 40, height: 40, mul: vec![1.0; 1600], ..Default::default() };
        let mut scratch = super::LogisticsNodeArray::default();
        let (a, b) = (Vec2::new(4.5, 4.5), Vec2::new(30.5, 21.5));
        let mut plan = |field: &OffroadSpeedField| plan_truck_tile_waypoints(
            &mut scratch, a, b, LogisticsPathConcern::DEFAULT, None, 0, Some(field));
        assert_eq!(plan(&field), vec![a, b]);
        // A wall across the line: still no corner cut through it.
        for y in 6..30 { field.mul[y * 40 + 15] = 0.0; }
        let round = plan(&field);
        assert!(round.len() > 2);
        for w in round.windows(2) {
            assert!(super::suffix::cells_open(w[0], w[1], |p| field.mul_at(p) > 0.0), "through the wall: {w:?}");
        }
    }

    use super::*;

    /// Order sim ticks every 0.5 s real (x10 game speed), 0.05 of the leg per tick; frames 60 Hz.
    fn run(frames: usize) -> Vec<f32> {
        let mut leg = TruckMotionLeg::new(VehicleId(1));
        let dt = 1.0 / 60.0;
        let mut out = Vec::new();
        for i in 0..frames {
            let now = i as f32 * dt;
            let order_f = ((now / 0.5).floor() * 0.05).min(1.0);
            leg.glide(order_f, now, dt, 0.001);
            out.push(leg.draw_fraction);
        }
        out
    }

    #[test]
    fn glides_at_the_sims_pace_without_snaps_or_stalls() {
        let f = run(60 * 8);
        // After learning (2 s), every frame moves forward by about the same amount: no frame jumps
        // more than 3x the typical step, and none stands still.
        let steps: Vec<f32> = f.windows(2).skip(120).map(|w| w[1] - w[0]).collect();
        let mean = steps.iter().sum::<f32>() / steps.len() as f32;
        assert!(mean > 0.0);
        for s in &steps {
            assert!(*s >= 0.0, "went backwards");
            assert!(*s < mean * 3.0, "snap {s} vs mean {mean}");
            assert!(*s > mean * 0.2, "stall {s} vs mean {mean}");
        }
    }

    #[test]
    fn stays_near_the_sim_and_never_leads_by_more_than_a_tick() {
        let dt = 1.0 / 60.0;
        let mut leg = TruckMotionLeg::new(VehicleId(1));
        for i in 0..(60 * 6) {
            let now = i as f32 * dt;
            let order_f = ((now / 0.5).floor() * 0.05).min(1.0);
            leg.glide(order_f, now, dt, 0.001);
            assert!(leg.draw_fraction <= order_f + 0.05 + 1e-4);
            if now > 2.0 {
                assert!(leg.draw_fraction >= order_f - 0.05, "lagging {} vs {order_f}", leg.draw_fraction);
            }
        }
    }

    #[test]
    fn a_new_leg_starts_over() {
        let mut leg = TruckMotionLeg::new(VehicleId(1));
        leg.draw_fraction = 0.9;
        leg.glide(0.9, 10.0, 0.016, 0.01);
        leg.forget_rate(0.0);
        leg.draw_fraction = 0.0;
        leg.glide(0.0, 10.1, 0.016, 0.01);
        assert!(leg.draw_fraction < 0.01);
        assert_eq!(leg.rate_per_s, 0.0);
    }
}

#[cfg(test)]
mod approach_tile_tests {
    use super::*;

    #[test]
    fn route_crosses_only_tiles_on_its_stretches() {
        let pts = [Vec2::new(0.5, 0.5), Vec2::new(10.5, 0.5), Vec2::new(10.5, 6.5)];
        let on: std::collections::HashSet<IVec2> = [IVec2::new(5, 0)].into_iter().collect();
        let off: std::collections::HashSet<IVec2> = [IVec2::new(5, 3)].into_iter().collect();
        let corner_leg: std::collections::HashSet<IVec2> = [IVec2::new(10, 4)].into_iter().collect();
        assert!(route_crosses(&pts, &on));
        assert!(!route_crosses(&pts, &off));
        assert!(route_crosses(&pts, &corner_leg));
        assert!(!route_crosses(&pts, &std::collections::HashSet::new()));
    }
    use crate::systems::navigation::offroad_speed::OffroadSpeedField;

    /// 12×4 dam across a 4-wide river (x 4..8 wet): the approach is the dry footprint tile
    /// nearest the far end, not the mid-river centre.
    #[test]
    fn dam_centre_mid_river_approaches_from_the_near_dry_bank() {
        let (w, h) = (16u32, 8u32);
        let mut field = OffroadSpeedField::default();
        field.width = w;
        field.height = h;
        field.mul = (0..w * h).map(|i| if (4..8).contains(&(i % w)) { 0.0 } else { 1.0 }).collect();
        let tiles: Vec<IVec2> = (0..12).flat_map(|x| (2..6).map(move |z| IVec2::new(x, z))).collect();
        let fp = crate::strategic::SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface };
        let centre = Vec2::new(6.0, 4.0);
        let west = site_approach_tile(centre, Vec2::new(0.5, 0.5), Some(&fp), Some(&field));
        assert!(field.mul_at(west.floor().as_ivec2()) > 0.0 && west.x < 4.0, "west bank {west}");
        let east = site_approach_tile(centre, Vec2::new(15.5, 7.5), Some(&fp), Some(&field));
        assert!(field.mul_at(east.floor().as_ivec2()) > 0.0 && east.x >= 8.0, "east bank {east}");
        // A dry centre keeps its registered point.
        assert_eq!(site_approach_tile(Vec2::new(1.5, 3.5), Vec2::ZERO, Some(&fp), Some(&field)), Vec2::new(1.5, 3.5));
        // A footprint-less point site in the water pulls up at the nearest dry tile.
        let point = site_approach_tile(Vec2::new(4.5, 4.5), Vec2::ZERO, None, Some(&field));
        assert_eq!(point, Vec2::new(3.5, 4.5), "nearest dry tile, west");
    }

    /// A bridge line's works site sits mid-river (13 wet tiles, as in DamFlood at x 314..326):
    /// wider than the nearby search, so trucks pull up on the bank they come from, not nowhere.
    #[test]
    fn works_site_mid_wide_river_pulls_up_on_the_near_bank() {
        let (w, h) = (64u32, 16u32);
        let mut field = OffroadSpeedField::default();
        field.width = w;
        field.height = h;
        field.mul = (0..w * h).map(|i| if (24..37).contains(&(i % w)) { 0.0 } else { 1.0 }).collect();
        let mid = Vec2::new(30.5, 8.5);
        assert!(nearest_passable_near(mid, Vec2::ZERO, &field).is_none(), "river wider than the ring");
        let west = site_approach_tile(mid, Vec2::new(2.5, 2.5), None, Some(&field));
        assert!(field.mul_at(west.floor().as_ivec2()) > 0.0 && west.x < 24.0, "west bank {west}");
        let east = site_approach_tile(mid, Vec2::new(60.5, 12.5), None, Some(&field));
        assert!(field.mul_at(east.floor().as_ivec2()) > 0.0 && east.x >= 37.0, "east bank {east}");
        // Nothing passable between the site and the other end within reach: keep the centre.
        let mut wet = field.clone();
        wet.mul.iter_mut().for_each(|m| *m = 0.0);
        assert_eq!(site_approach_tile(mid, Vec2::new(2.5, 2.5), None, Some(&wet)), mid);
    }

    #[test]
    fn unreachable_legs_back_off_harder_when_only_walls_move() {
        let walls: Vec<u64> = (1..=8).map(|n| unreachable_retry_steps(n, false)).collect();
        assert_eq!(walls, vec![120, 240, 480, 960, 1920, 3840, 3840, 3840]);
        let roads: Vec<u64> = (1..=5).map(|n| unreachable_retry_steps(n, true)).collect();
        assert_eq!(roads, vec![120, 240, 480, 480, 480]);
        // The very first failure (0 failed before it) waits the base step too.
        assert_eq!(unreachable_retry_steps(0, false), 120);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreachable_plan_is_none_not_a_crawl_stub() {
        // Hold stub used to be 0.05 tiles @ 1e-4 m/s → floored to 0.1 → ~8 s then snap.
        let hold = TruckRoute {
            points: vec![Vec2::ZERO, Vec2::new(0.05, 0.0)],
            caps_mps: vec![1e-4],
            provenance: Vec::new(),
        };
        assert!(hold.time_s(12.0) > 60.0, "tiny caps must not floor to 0.1 m/s");
    }

    #[test]
    fn reproject_fraction_stays_near_world_point() {
        let pts = vec![Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)];
        let f = fraction_nearest_on_polyline(&pts, Vec2::new(10.0, 5.0));
        assert!((f - 0.75).abs() < 0.05, "f={f}");
    }

    #[test]
    fn nav06_vehicle_smooth_matches_floodfill_pull() {
        let raw = [(0, 0), (1, 0), (2, 0), (3, 0)];
        let mut tile = |_x: i32, _y: i32| LogisticsTile::default();
        let s = smooth_vehicle_tile_path(&raw, 4, 1, &mut tile);
        assert_eq!(s, vec![(0, 0), (3, 0)]);
    }

    #[test]
    fn move08_accel_limits_speed_ramp() {
        let (v, _) = filter_vehicle_steering_output(
            Vec2::ZERO,
            Vec2::new(100.0, 0.0),
            Vec2::X,
            VehicleMotionLimits::TRUCK,
            0.1,
        );
        assert!(v.x <= VehicleMotionLimits::TRUCK.max_accel * 0.1 + 1e-3);
        assert!(v.x > 0.0);
    }

    #[test]
    fn move08_turn_rate_limits_heading_change() {
        let (_, h) = filter_vehicle_steering_output(
            Vec2::X,
            Vec2::Y * 4.0,
            Vec2::X,
            VehicleMotionLimits::BUS,
            0.05,
        );
        // Cannot instantly face +Y in 0.05s at max_turn_rate 0.9.
        assert!(h.x > 0.5, "heading must still lean forward: {h:?}");
        assert!(h.y > 0.0);
    }
}
