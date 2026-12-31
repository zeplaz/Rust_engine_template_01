//! Travel models for the order sim.

use std::collections::{BTreeMap, BTreeSet};

use super::model::SiteId;
use super::sim::{ReadyRoadPlan, RoadPlan, TravelModel};
use crate::economy::logistics::rail_dispatch::RailPath;

/// Straight-line distance between site positions × a road detour factor.
///
/// Interim model until trips follow the transport graph (plan LO-5): every registered site is
/// reachable; ticks = ⌈distance × detour / (speed × seconds_per_tick)⌉.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteDistanceTravel {
    /// World XZ in metres.
    pub positions: BTreeMap<SiteId, [f32; 2]>,
    /// Road length / straight-line length.
    pub detour: f32,
    /// Simulated seconds per order-sim tick.
    pub seconds_per_tick: f32,
}

impl Default for SiteDistanceTravel {
    fn default() -> Self {
        Self {
            positions: BTreeMap::new(),
            detour: 1.3,
            seconds_per_tick: 1.0,
        }
    }
}

impl SiteDistanceTravel {
    #[must_use]
    pub fn distance_m(&self, from: SiteId, to: SiteId) -> Option<f32> {
        let a = self.positions.get(&from)?;
        let b = self.positions.get(&to)?;
        Some(((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt())
    }
}

impl TravelModel for SiteDistanceTravel {
    fn travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        let d = self.distance_m(from, to)? * self.detour.max(1.0);
        let metres_per_tick = (speed_mps * self.seconds_per_tick).max(1e-3);
        Some((d / metres_per_tick).ceil().max(1.0) as u32)
    }
}

/// One planned site-to-site truck leg (PLAN-ROADS-v1 RD-3): the route a truck drives (tile units)
/// with a speed cap per stretch. Written by the truck route planner only
/// (`plan_site_leg_routes_system`); read by the order sim (trip time) and truck presentation
/// (where the truck is drawn).
///
/// Empty `route.points` means **unreachable** (no land/road path) — not a short hold. The order
/// sim must treat that as [`None`] travel, not a finite wait that then snaps the truck.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlannedLeg {
    pub route: crate::economy::logistics::routes::TruckRoute,
    /// Bumps each time this pair is re-planned (presentation re-syncs its waypoints).
    pub version: u64,
    /// Road network stamp the plan was made under.
    pub network_stamp: u64,
    /// Order-sim tick of the last time a vehicle needed this pair (stale pairs are dropped).
    pub last_used_tick: u64,
    /// Sim tick this plan was made (re-plan back-off).
    pub planned_tick: u64,
    /// Off-road speed revision the plan was timed on (speed-only refresh).
    pub speed_revision: u64,
    /// Off-road wall revision the route was last checked against.
    pub wall_revision: u64,
    /// Flood block revision the route was last checked against.
    pub flood_revision: u64,
    /// Rubble block revision the route was last checked against.
    pub debris_revision: u64,
    /// Plans in a row that came out unreachable (0 once reachable): the planner backs off
    /// exponentially on it, so a leg nothing can reach is not re-searched every few seconds.
    pub failed_plans: u32,
    /// Where the planner aimed the leg (tile units): the unload tiles it searched between.
    pub from_tile: bevy::math::Vec2,
    pub to_tile: bevy::math::Vec2,
}

impl PlannedLeg {
    #[must_use]
    pub fn is_reachable(&self) -> bool {
        self.route.points.len() >= 2
    }

    #[must_use]
    pub fn unreachable(version: u64, network_stamp: u64, last_used_tick: u64) -> Self {
        Self {
            route: crate::economy::logistics::routes::TruckRoute::default(),
            version,
            network_stamp,
            last_used_tick,
            planned_tick: last_used_tick,
            speed_revision: 0,
            wall_revision: 0,
            flood_revision: 0,
            debris_revision: 0,
            failed_plans: 0,
            from_tile: bevy::math::Vec2::ZERO,
            to_tile: bevy::math::Vec2::ZERO,
        }
    }
}

/// Planned legs by (from, to) site. Sole writer: the truck route planner.
#[derive(bevy::prelude::Resource, Clone, Debug, Default)]
pub struct SiteLegRouteBook {
    pub legs: BTreeMap<(SiteId, SiteId), PlannedLeg>,
    /// Pairs awaiting hard validation. Their cached geometry may describe a closed route.
    pub pending: BTreeSet<(SiteId, SiteId)>,
    pub revision: u64,
    /// Where building sites stood when last looked at: a road's tipping place moves along with it.
    pub works_seen: BTreeMap<SiteId, [f32; 2]>,
    pub suffix_results: BTreeMap<super::model::VehicleId, super::suffix::SuffixResult>,
    pub suffix_clearance: BTreeMap<super::model::VehicleId, super::suffix::SuffixClearance>,
    pub suffix_access: BTreeMap<super::model::VehicleId, super::suffix::SuffixAccessKey>,
    /// Last search that found held trucks no way on, so it is not repeated on every wave.
    pub suffix_no_way: BTreeMap<super::model::VehicleId, super::suffix::NoWay>,
    pub suffix_cursor: Option<super::model::VehicleId>,
    pub suffix_hard_key: Option<((u64, u32, u64), u64, u64)>,
    pub suffix_restore_epoch: u64,
    /// Plans made because roads changed or a wall landed on the leg (dump: planner churn).
    pub plans_hard: u64,
    /// Of those: first plan of a pair / road stamp changed / a wall or flood block landed on the route.
    pub plans_new: u64,
    pub plans_roads: u64,
    pub plans_walls: u64,
    /// Plans made to re-time a leg on new speeds / traffic.
    pub plans_soft: u64,
    /// Route searches for trucks already on the road, and those skipped because the last one
    /// found nothing and the roads have not changed.
    pub suffix_searches: u64,
    pub suffix_searches_skipped: u64,
    /// Plans that came out unreachable.
    pub plans_unreachable: u64,
    /// Road-stamp inputs as last seen, and how often each changed (dump: which one churns).
    pub stamp_parts_seen: [u64; 6],
    pub stamp_part_changes: [u64; 6],
}

/// Site pairs to re-plan now, past the planner's back-off (the stuck-truck watchdog asks when a
/// truck has stood still on a trip). Written by the watchdog, drained by the truck route planner.
#[derive(bevy::prelude::Resource, Clone, Debug, Default)]
pub struct LegReplanRequests(pub Vec<(SiteId, SiteId)>);

/// Planned yard-to-yard rail legs (RD-7): the rail route between two yards (tile units, a speed
/// cap per stretch). Sole writer: the rail leg planner. Read by the order sim (train trip time)
/// and train presentation. A pair with no entry has no rail route (no line, or it is cut).
#[derive(bevy::prelude::Resource, Clone, Debug, Default)]
pub struct SiteRailLegBook {
    pub legs: BTreeMap<(SiteId, SiteId), PlannedLeg>,
    /// Blocks of each leg (RL-2). Filled with the legs; the order sim gates trains on them.
    pub paths: BTreeMap<(SiteId, SiteId), RailPath>,
    pub revision: u64,
}

/// Do two rail routes run over the same track? Compares their line stretches (sidings — the first
/// and last stretch — are yard tracks, not the line). `Some(true)` the first shared stretch is
/// run the same way, `Some(false)` head-on, `None` no shared stretch.
#[must_use]
pub fn rail_routes_conflict(a: &[bevy::math::Vec2], b: &[bevy::math::Vec2]) -> Option<bool> {
    let line = |p: &[bevy::math::Vec2]| -> Vec<(bevy::math::IVec2, bevy::math::IVec2)> {
        if p.len() < 4 {
            return Vec::new();
        }
        p[1..p.len() - 1].windows(2).map(|w| (w[0].floor().as_ivec2(), w[1].floor().as_ivec2())).collect()
    };
    let lb = line(b);
    for (u, v) in line(a) {
        if lb.contains(&(u, v)) {
            return Some(true);
        }
        if lb.contains(&(v, u)) {
            return Some(false);
        }
    }
    None
}

/// Order-sim travel over planned legs. Missing plans have an allocation estimate
/// so a vehicle can request a pair, but movement requires validated road geometry.
pub struct RoutedTravel<'a> {
    pub base: &'a SiteDistanceTravel,
    /// Absent navigation owner denotes legacy/unmanaged travel. An installed but
    /// empty planner book denotes pending validation, never unmanaged travel.
    pub legs: Option<&'a SiteLegRouteBook>,
    /// Off-road speed (m/s) for the fallback.
    pub offroad_mps: f32,
    /// Yard-to-yard rail legs (RD-7); trains only run where one exists.
    pub rail: &'a SiteRailLegBook,
}

impl TravelModel for RoutedTravel<'_> {
    fn suffix_result(&self, id: super::model::VehicleId) -> Option<&super::suffix::SuffixResult> {
        self.legs?.suffix_results.get(&id)
    }

    fn suffix_seconds(&self, id: super::model::VehicleId, generation: u64, revision: u64) -> Option<f32> {
        let c = self.legs?.suffix_clearance.get(&id)?;
        (c.generation == generation && c.revision == revision).then_some(self.base.seconds_per_tick.max(1e-3))
    }
    fn travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        let secs = match self.legs.and_then(|book| book.legs.get(&(from, to))) {
            // Planned but no path: wait (do not invent an 8 s crawl that then snaps).
            Some(leg) if !leg.is_reachable() => return None,
            Some(leg) => leg.route.time_s(speed_mps),
            // Not planned yet: straight × detour until the planner fills the book.
            None => {
                self.base.distance_m(from, to)? * self.base.detour.max(1.0)
                    / speed_mps.min(self.offroad_mps).max(0.1)
            }
        };
        Some((secs / self.base.seconds_per_tick.max(1e-3)).ceil().max(1.0) as u32)
    }

    fn road_plan(&self, from: SiteId, to: SiteId) -> RoadPlan<'_> {
        let Some(legs) = self.legs else { return RoadPlan::Unmanaged; };
        let pair = (from, to);
        let origin_m = self.base.positions.get(&from).copied();
        if legs.pending.contains(&pair) {
            return RoadPlan::Pending { origin_m };
        }
        match legs.legs.get(&pair) {
            Some(leg) if leg.is_reachable() && leg.route.caps_mps.len() + 1 == leg.route.points.len() => {
                RoadPlan::Ready(ReadyRoadPlan {
                    leg,
                    seconds_per_tick: self.base.seconds_per_tick.max(1e-3),
                })
            }
            Some(_) => RoadPlan::Cut { origin_m },
            None => RoadPlan::Pending { origin_m },
        }
    }

    fn rail_path(&self, from: SiteId, to: SiteId) -> Option<&RailPath> {
        self.rail.paths.get(&(from, to))
    }

    fn rail_conflict(&self, a: (SiteId, SiteId), b: (SiteId, SiteId)) -> Option<bool> {
        let (Some(ra), Some(rb)) = (self.rail.legs.get(&a), self.rail.legs.get(&b)) else {
            return None;
        };
        rail_routes_conflict(&ra.route.points, &rb.route.points)
    }

    fn rail_travel_ticks(&self, from: SiteId, to: SiteId, speed_mps: f32) -> Option<u32> {
        if from == to {
            return Some(0);
        }
        let leg = self.rail.legs.get(&(from, to)).filter(|l| l.route.points.len() >= 2)?;
        let secs = leg.route.time_s(speed_mps);
        Some((secs / self.base.seconds_per_tick.max(1e-3)).ceil().max(1.0) as u32)
    }
}
