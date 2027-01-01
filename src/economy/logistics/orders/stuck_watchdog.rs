//! Stuck-truck watchdog (logistics). A road truck on a trip (to pickup / hauling) that has not
//! got [`TruckStuckTuning::min_progress_m`] further along its trip in
//! [`TruckStuckTuning::window_s`] sim seconds is stuck; idle, loading and unloading trucks are
//! exempt (standing still is their job). Its trip position is the order sim's own: the point at the
//! leg's progress along the planned route ([`SiteLegRouteBook`]), or the trip's origin while the
//! pair has no drivable route (unplanned, or planned unreachable after the truck set off).
//!
//! Recovery ladder, one rung per window without progress (progress resets it):
//! 1. **Replan**: ask the truck route planner to re-plan the pair now, past its back-off
//!    ([`LegReplanRequests`], drained by the planner, its sole writer of routes).
//! 2. **Reseat**: if the pair now has a drivable route, re-time the trip on it keeping the share
//!    already driven — the truck is put back on that route (presentation re-projects it onto the
//!    nearest point of the new road route) and moves on.
//! 3. **Recall**: no drivable route — the trip is released back to its order (the allocator
//!    re-issues it) and the truck stands where it is until it gets a job it can reach. A truck on
//!    a planned road turns back instead: empty it drives home, loaded it returns its load.
//!
//! Sole writer of [`TruckStuckBook`]; writes the order sim's fleet through its own methods only
//! ([`LogisticsOrderSim::retime_trip`], [`LogisticsOrderSim::release_stuck_trip`]).

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::model::{SiteId, Vehicle, VehicleId};
#[cfg(test)]
use super::model::VehiclePhase;
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::travel::{LegReplanRequests, SiteLegRouteBook};
use crate::systems::navigation::{point_along_polyline, truck_leg_key};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// When a truck counts as stuck.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct TruckStuckTuning {
    /// Sim seconds without progress before each rung of the ladder.
    pub window_s: f32,
    /// Progress along the trip (m) that counts as moving.
    pub min_progress_m: f32,
}

impl Default for TruckStuckTuning {
    fn default() -> Self {
        Self { window_s: 60.0, min_progress_m: 2.0 }
    }
}

/// A rung of the recovery ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StuckRung {
    Replan,
    Reseat,
    Recall,
}

impl StuckRung {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Replan => "replan",
            Self::Reseat => "reseat",
            Self::Recall => "recall",
        }
    }
}

/// One truck's watch: where it last made progress, and how far up the ladder it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StuckTrack {
    trip_key: u64,
    anchor_m: Vec2,
    anchor_s: f32,
    /// Rungs taken since the last progress.
    rungs: u8,
    last_m: Vec2,
    last_s: f32,
    /// Speed along the trip over the last sample (m per sim second): what the truck is actually
    /// doing, for the vehicle card (0 while it stands).
    pub speed_mps: f32,
}

impl StuckTrack {
    /// The last rung taken since the truck last made progress (`None` = not stuck).
    #[must_use]
    pub fn rung(&self) -> Option<StuckRung> {
        match self.rungs {
            0 => None,
            1 => Some(StuckRung::Replan),
            2 => Some(StuckRung::Reseat),
            _ => Some(StuckRung::Recall),
        }
    }

    /// Feed one sample; the rung to take now, if the truck has been still for a window.
    pub fn step(&mut self, trip_key: u64, pos_m: Vec2, now_s: f32, t: &TruckStuckTuning) -> Option<StuckRung> {
        let same_trip = trip_key == self.trip_key;
        self.speed_mps = if same_trip && now_s > self.last_s { pos_m.distance(self.last_m) / (now_s - self.last_s) } else { 0.0 };
        self.last_m = pos_m;
        self.last_s = now_s;
        if !same_trip || pos_m.distance(self.anchor_m) >= t.min_progress_m {
            self.trip_key = trip_key;
            self.anchor_m = pos_m;
            self.anchor_s = now_s;
            self.rungs = 0;
            return None;
        }
        if now_s - self.anchor_s < t.window_s {
            return None;
        }
        // Each rung gets its own window to work.
        self.anchor_s = now_s;
        let rung = match self.rungs {
            0 => StuckRung::Replan,
            1 => StuckRung::Reseat,
            _ => StuckRung::Recall,
        };
        self.rungs = self.rungs.saturating_add(1);
        Some(rung)
    }
}

/// Watch state and what the ladder did (dump: stuck events per truck over time).
#[derive(Resource, Debug, Default)]
pub struct TruckStuckBook {
    pub tracks: BTreeMap<VehicleId, StuckTrack>,
    pub replans: u64,
    pub reseats: u64,
    pub recalls: u64,
    /// A reseat found no drivable route and went straight to recall.
    pub reseat_failed: u64,
    /// Recent rungs taken: `(sim tick, vehicle, rung)`, oldest first.
    pub events: Vec<(u64, VehicleId, StuckRung)>,
    last_tick: Option<u64>,
}

/// Events kept for the dump.
const EVENTS_KEPT: usize = 512;

impl TruckStuckBook {
    fn record(&mut self, tick: u64, vid: VehicleId, rung: StuckRung) {
        match rung {
            StuckRung::Replan => self.replans += 1,
            StuckRung::Reseat => self.reseats += 1,
            StuckRung::Recall => self.recalls += 1,
        }
        self.events.push((tick, vid, rung));
        if self.events.len() > EVENTS_KEPT {
            let drop = self.events.len() - EVENTS_KEPT;
            self.events.drain(0..drop);
        }
    }
}

/// The site pair a truck's trip runs between and its share driven, if it is on a trip.
#[must_use]
pub fn trip_of(v: &Vehicle) -> Option<((SiteId, SiteId), f32)> {
    if v.unknown_legacy_held { return None; }
    if let Some(trip) = &v.road_trip {
        return Some((trip.pair(), trip.fraction()));
    }
    v.driving().map(|(pair, leg)| (pair, leg.fraction()))
}

/// The order sim's position of a truck on its trip (m): along the planned route when the pair has
/// a drivable one, else the trip's origin (it is not getting anywhere).
#[must_use]
pub fn trip_position_m(pair: (SiteId, SiteId), fraction: f32, legs: Option<&SiteLegRouteBook>, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    let site = |s: SiteId| registry.travel.positions.get(&s).map(|p| Vec2::new(p[0], p[1]));
    match legs.and_then(|b| b.legs.get(&pair)) {
        Some(leg) if leg.is_reachable() => {
            point_along_polyline(&leg.route.points, fraction).map(|(p, _)| p * TILE_METRES_GAMEPLAY)
        }
        // Planned, no way there: the truck is not getting anywhere.
        Some(_) => site(pair.0),
        // Not planned yet: the order sim times it on the straight line until the planner gets to it.
        None => Some(site(pair.0)?.lerp(site(pair.1)?, fraction)),
    }
}

/// Confirmed simulation position of an active trip. Managed road motion owns its pose;
/// the pair route remains a compatibility fallback for older trips and rail vehicles.
#[must_use]
pub fn vehicle_trip_position_m(v: &Vehicle, legs: Option<&SiteLegRouteBook>, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    if v.unknown_legacy_held { return None; }
    if let Some(trip) = &v.road_trip {
        let p = trip.confirmed_pose_m();
        return Some(Vec2::new(p[0], p[1]));
    }
    let (pair, fraction) = trip_of(v)?;
    trip_position_m(pair, fraction, legs, registry)
}

/// Trip ticks on a pair's drivable route for a truck at `speed_mps`, if it has one.
#[must_use]
pub fn route_trip_ticks(legs: Option<&SiteLegRouteBook>, pair: (SiteId, SiteId), speed_mps: f32, secs_per_tick: f32) -> Option<u32> {
    let leg = legs?.legs.get(&pair).filter(|l| l.is_reachable())?;
    Some((leg.route.time_s(speed_mps) / secs_per_tick.max(1e-3)).ceil().max(1.0) as u32)
}

/// Watch every road truck on a trip once per order-sim tick and climb the ladder for stuck ones.
pub fn truck_stuck_watchdog_system(
    sim: Option<ResMut<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    legs: Option<Res<SiteLegRouteBook>>,
    tuning: Res<TruckStuckTuning>,
    mut book: ResMut<TruckStuckBook>,
    mut replan: ResMut<LegReplanRequests>,
) {
    let (Some(mut sim), Some(registry)) = (sim, registry) else {
        return;
    };
    let tick = sim.sim.tick;
    if book.last_tick == Some(tick) {
        return;
    }
    book.last_tick = Some(tick);
    let secs_per_tick = registry.travel.seconds_per_tick.max(1e-3);
    let now_s = tick as f32 * secs_per_tick;
    let mut actions: Vec<(VehicleId, (SiteId, SiteId), f32, StuckRung)> = Vec::new();
    let mut on_trip = Vec::new();
    for (vid, v) in &sim.sim.vehicles {
        // A truck stopped by damage, waiting out a flood, or held with its load, is not stuck:
        // recalling it would drop its job.
        if v.mode.is_rail() || v.in_shelter() || sim.sim.truck_stopped(*vid) || sim.sim.load_stranded(*vid) {
            continue;
        }
        let Some((pair, _)) = trip_of(v) else {
            continue;
        };
        let Some(pos) = vehicle_trip_position_m(v, legs.as_deref(), &registry) else {
            continue;
        };
        on_trip.push(*vid);
        let track = book.tracks.entry(*vid).or_default();
        if let Some(rung) = track.step(truck_leg_key(v), pos, now_s, &tuning) {
            // A managed trip (held, queued or crawling) is moved only by its road owner:
            // replanning may help, reseating does not apply. With no way on after a fresh plan
            // it turns back.
            let rung = if v.can_turn_back() && rung != StuckRung::Replan {
                StuckRung::Recall
            } else if v.road_trip.is_some() {
                track.rungs = 1;
                StuckRung::Replan
            } else {
                rung
            };
            actions.push((*vid, pair, v.speed_mps, rung));
        }
    }
    // Idle / loading / unloading / gone: forget the watch (it restarts on the next trip).
    book.tracks.retain(|vid, _| on_trip.contains(vid));
    for (vid, pair, speed, rung) in actions {
        let mut rung = rung;
        if rung == StuckRung::Reseat {
            match route_trip_ticks(legs.as_deref(), pair, speed, secs_per_tick) {
                Some(total) if sim.sim.retime_trip(vid, total) => {}
                _ => {
                    book.reseat_failed += 1;
                    rung = StuckRung::Recall;
                }
            }
        }
        match rung {
            StuckRung::Replan => replan.0.push(pair),
            StuckRung::Recall => {
                // Only a trip really given up is counted.
                let released = sim.sim.turn_back(vid) || sim.sim.release_stuck_trip(vid);
                book.tracks.remove(&vid);
                if !released {
                    continue;
                }
            }
            StuckRung::Reseat => {}
        }
        book.record(tick, vid, rung);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: TruckStuckTuning = TruckStuckTuning { window_s: 60.0, min_progress_m: 2.0 };

    #[test]
    fn a_truck_crawling_under_the_threshold_for_a_window_is_stuck() {
        let mut t = StuckTrack::default();
        assert_eq!(t.step(1, Vec2::ZERO, 0.0, &T), None);
        // 1.9 m in 59 s: not yet; at 60 s without 2 m: stuck.
        assert_eq!(t.step(1, Vec2::new(1.9, 0.0), 59.0, &T), None);
        assert_eq!(t.step(1, Vec2::new(1.9, 0.0), 60.0, &T), Some(StuckRung::Replan));
    }

    /// Unplanned pairs move on the straight line (the order sim's fallback timing), so they are
    /// never mistaken for stuck; only a pair planned unreachable stands at its origin.
    #[test]
    fn trip_position_follows_the_route_the_fallback_line_or_stands_when_unreachable() {
        let (a, b) = (SiteId(1), SiteId(2));
        let mut registry = LogisticsSiteRegistry::default();
        registry.travel.positions.insert(a, [0.0, 0.0]);
        registry.travel.positions.insert(b, [100.0, 0.0]);
        assert_eq!(trip_position_m((a, b), 0.5, None, &registry), Some(Vec2::new(50.0, 0.0)));
        let mut book = SiteLegRouteBook::default();
        book.legs.insert((a, b), super::super::travel::PlannedLeg::unreachable(1, 0, 0));
        assert_eq!(trip_position_m((a, b), 0.5, Some(&book), &registry), Some(Vec2::ZERO));
        let tm = TILE_METRES_GAMEPLAY;
        book.legs.get_mut(&(a, b)).unwrap().route.points = vec![Vec2::ZERO, Vec2::new(0.0, 10.0)];
        let p = trip_position_m((a, b), 0.5, Some(&book), &registry).unwrap();
        assert!((p - Vec2::new(0.0, 5.0 * tm)).length() < 1e-3, "{p}");
    }

    #[test]
    fn speed_is_what_the_trip_covers_not_the_rated_speed() {
        let mut t = StuckTrack::default();
        t.step(1, Vec2::ZERO, 0.0, &T);
        t.step(1, Vec2::new(30.0, 40.0), 5.0, &T);
        assert!((t.speed_mps - 10.0).abs() < 1e-4);
        t.step(1, Vec2::new(30.0, 40.0), 6.0, &T);
        assert_eq!(t.speed_mps, 0.0, "standing still reads 0");
    }

    /// A truck whose road trip stands (queued at a gate, behind others) is only ever asked a new
    /// route: it is never counted, or treated, as given up.
    #[test]
    fn a_standing_managed_trip_is_never_counted_as_given_up() {
        let mut sim = LogisticsOrderSimRes::default();
        let vid = VehicleId(1);
        let pair = (SiteId(1), SiteId(2));
        let trip = super::super::model::RoadTrip {
            points_m: vec![[0.0, 0.0], [100.0, 0.0]], accepted_revision: 0, pair, pose_m: [0.0, 0.0],
            segment: 0, segment_offset_m: 0.0, driven_m: 0.0, length_m: 100.0, delay_ticks: 1_000,
            held: false, generation: 0, provenance: Vec::new(), caps_mps: Vec::new(),
            is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
        };
        sim.sim.vehicles.insert(vid, Vehicle {
            id: vid, owner: super::super::model::OwnerId::PLAYER,
            class_mask: super::super::model::CargoClassMask::FREIGHT, capacity_units: 10, speed_mps: 10.0,
            home: pair.0, at: pair.0, phase: VehiclePhase::Idle, assignment: None,
            mode: Default::default(), signal_hold: false, no_route_retries: 0,
            road_trip: Some(trip), stands_m: None, unknown_legacy_held: false, turned_back: None,
        });
        let mut app = App::new();
        app.insert_resource(sim)
            .insert_resource(LogisticsSiteRegistry::default())
            .insert_resource(T)
            .init_resource::<TruckStuckBook>()
            .init_resource::<LegReplanRequests>()
            .add_systems(Update, truck_stuck_watchdog_system);
        for tick in 1..=400 {
            app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.tick = tick;
            app.update();
        }
        let book = app.world().resource::<TruckStuckBook>();
        assert!(book.replans >= 4, "still asks: {}", book.replans);
        assert_eq!((book.reseats, book.recalls, book.reseat_failed), (0, 0, 0));
    }

    #[test]
    fn progress_or_a_new_trip_resets_the_watch() {
        let mut t = StuckTrack::default();
        t.step(1, Vec2::ZERO, 0.0, &T);
        assert_eq!(t.step(1, Vec2::new(2.0, 0.0), 59.0, &T), None, "2 m is progress");
        assert_eq!(t.step(1, Vec2::new(2.5, 0.0), 100.0, &T), None, "window restarts at the progress");
        assert_eq!(t.step(1, Vec2::new(2.5, 0.0), 119.0, &T), Some(StuckRung::Replan));
        // A new trip starts a fresh watch even at the same spot.
        assert_eq!(t.step(2, Vec2::new(2.5, 0.0), 500.0, &T), None);
    }

    #[test]
    fn the_ladder_climbs_one_rung_per_window_then_keeps_recalling() {
        let mut t = StuckTrack::default();
        t.step(1, Vec2::ZERO, 0.0, &T);
        let rungs: Vec<_> = [60.0, 90.0, 120.0, 180.0, 240.0].iter().map(|s| t.step(1, Vec2::ZERO, *s, &T)).collect();
        assert_eq!(rungs, vec![Some(StuckRung::Replan), None, Some(StuckRung::Reseat), Some(StuckRung::Recall), Some(StuckRung::Recall)]);
        // Moving again drops back to the bottom of the ladder.
        assert_eq!(t.step(1, Vec2::new(10.0, 0.0), 250.0, &T), None);
        assert_eq!(t.step(1, Vec2::new(10.0, 0.0), 310.0, &T), Some(StuckRung::Replan));
    }
}
