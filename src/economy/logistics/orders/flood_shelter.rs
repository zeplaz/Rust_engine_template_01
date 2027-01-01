//! Trucks get out of a flood's way (TRUCK-FLOOD): one that rising water is about to reach drives to
//! higher ground near by, waits there and then goes on with what it was doing.
//!
//! A child of the order sim, which stays the only writer of vehicles. The shelter is a stop like the
//! ones machines are sent to, and the truck is turned round for it where it stands, so the road
//! planner, queues, holds and floods treat it like any other trip. A load stays on board with its
//! booking; an empty truck gives its job back to the order.
//!
//! It never swaps between two shelters: it only leaves one for ground higher than that one.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::machines::{tile_centre_m, MACHINE_STOP_BASE};
use super::LogisticsOrderSim;
use crate::construction::bridges::BridgeBook;
use crate::economy::logistics::orders::model::{Leg, RoadTrip, SiteId, VehicleId, VehicleMode, VehiclePhase};
use crate::economy::logistics::orders::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use crate::economy::logistics::orders::vehicle_flood::{cannot_pass, look_along, real_position_m, stretch, WADE_M};
use crate::economy::logistics::routes::RoadSpan;
use crate::systems::navigation::offroad_speed::OffroadSpeedField;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::WaterTileProbe;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

pub const FLOOD_SHELTER_PATH: &str = "assets/configs/vehicles/flood_shelter.ron";

/// When a truck leaves for higher ground and when it goes on ([`FLOOD_SHELTER_PATH`]).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct FloodShelterTuning {
    pub sample_s: f32,
    pub near_m: f32,
    pub rise_m: f32,
    pub rise_window_s: f32,
    pub freeboard_m: f32,
    pub search_m: f32,
    pub calm_s: f32,
    pub stay_max_s: f32,
}

impl Default for FloodShelterTuning {
    fn default() -> Self {
        Self {
            sample_s: 1.0,
            near_m: 96.0,
            rise_m: 0.1,
            rise_window_s: 20.0,
            freeboard_m: 0.5,
            search_m: 480.0,
            calm_s: 120.0,
            stay_max_s: 900.0,
        }
    }
}

impl FloodShelterTuning {
    /// The tuning of a file; an unreadable or unusable one gives the built-in values and says why.
    #[must_use]
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str::<Self>(&text).map_err(|e| e.to_string()));
        match read {
            Ok(t) if [t.sample_s, t.near_m, t.rise_m, t.rise_window_s, t.freeboard_m, t.search_m, t.calm_s, t.stay_max_s]
                .iter()
                .all(|n| n.is_finite() && *n > 0.0) => (t, None),
            Ok(_) => (Self::default(), Some("every value must be above 0".into())),
            Err(why) => (Self::default(), Some(why)),
        }
    }
}

/// Startup: read the shelter tuning.
pub fn load_flood_shelter_tuning_system(mut tuning: ResMut<FloodShelterTuning>) {
    let path = crate::construction::pilot_catalog::repo_asset_path(FLOOD_SHELTER_PATH);
    let (loaded, problem) = FloodShelterTuning::load(&path);
    if let Some(why) = problem {
        warn!("flood shelter: {why}; using built-in values");
    }
    *tuning = loaded;
}

/// A truck's time away from the water.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShelterStay {
    /// Tile it left.
    pub from: [i32; 2],
    /// Time since water last rose near it or near `from` (sim seconds).
    pub calm_s: f32,
    /// Time since it left (sim seconds).
    pub away_s: f32,
}

/// A trip that has not moved yet, from `pose_m`: the road planner looks for the way from there.
fn trip_from(pose_m: [f32; 2], pair: (SiteId, SiteId), generation: u64, speed_mps: f32) -> RoadTrip {
    let here = pose_m.map(|m| m / TILE_METRES_GAMEPLAY);
    RoadTrip {
        points_m: vec![pose_m; 2],
        accepted_revision: 0,
        pair,
        pose_m,
        segment: 0,
        segment_offset_m: 0.0,
        driven_m: 0.0,
        length_m: 0.0,
        delay_ticks: 0,
        held: true,
        generation,
        provenance: vec![RoadSpan::Offroad { from: here, to: here }],
        caps_mps: vec![speed_mps],
        is_suffix: false,
        prior_driven_m: 0.0,
        hold_reason: None,
        at_wreck: false,
    }
}

/// The same place on the same road, bound for somewhere else.
fn re_aimed(mut trip: RoadTrip, pair: (SiteId, SiteId)) -> RoadTrip {
    trip.pair = pair;
    trip.accepted_revision = 0;
    trip.held = true;
    trip.hold_reason = None;
    trip
}

impl LogisticsOrderSim {
    /// Send a truck that stands at `at_m` to higher ground on `tile`. `on_deck`: a bridge carries
    /// it, so it must follow its road to the bank first; elsewhere it pulls off where it is.
    /// `false`: it cannot go.
    pub fn send_to_flood_shelter(&mut self, vid: VehicleId, at_m: [f32; 2], tile: [i32; 2], on_deck: bool) -> bool {
        if self.truck_stopped(vid) {
            return false;
        }
        let Some(v) = self.vehicles.get_mut(&vid).filter(|v| v.mode == VehicleMode::Road && !v.unknown_legacy_held) else {
            return false;
        };
        let loaded = v.phase.is_loaded();
        let trip = v.road_trip.take();
        if !loaded {
            // Nothing on board yet: the order gets the job back and may give it to another truck.
            self.abort_unloaded_trip(vid);
        }
        let stop = SiteId(MACHINE_STOP_BASE + self.next_stop);
        self.next_stop += 1;
        self.machine_stops.insert(stop, tile);
        let tick = self.tick;
        let v = self.vehicles.get_mut(&vid).expect("read above");
        v.phase = if loaded { VehiclePhase::Hauling(Leg::new(1)) } else { VehiclePhase::Returning(Leg::new(1)) };
        v.turned_back = Some((stop, stop));
        v.no_route_retries = 0;
        v.road_trip = Some(match trip.filter(|t| on_deck && t.segment + 1 < t.points_m.len()) {
            Some(trip) => re_aimed(trip, (stop, stop)),
            None => trip_from(at_m, (stop, stop), tick, v.speed_mps),
        });
        let from = at_m.map(|m| (m / TILE_METRES_GAMEPLAY).floor() as i32);
        self.flood_shelters.entry(vid).or_insert(ShelterStay { from, calm_s: 0.0, away_s: 0.0 }).calm_s = 0.0;
        true
    }

    /// `dt_s` sim seconds have passed; water still rises near the trucks in `unsettled`. The
    /// others go on once it has been calm for long enough, wherever they have got to.
    pub fn tend_flood_shelters(&mut self, unsettled: &BTreeSet<VehicleId>, dt_s: f32, tuning: &FloodShelterTuning) {
        let vehicles = &self.vehicles;
        self.flood_shelters.retain(|vid, _| vehicles.get(vid).is_some_and(|v| v.shelter_stop().is_some()));
        let mut going_on = Vec::new();
        for (vid, stay) in &mut self.flood_shelters {
            stay.away_s += dt_s;
            stay.calm_s = if unsettled.contains(vid) { 0.0 } else { stay.calm_s + dt_s };
            if stay.calm_s >= tuning.calm_s || stay.away_s >= tuning.stay_max_s {
                going_on.push(*vid);
            }
        }
        for vid in going_on {
            self.leave_flood_shelter(vid);
        }
    }

    /// On with its load, or home and free for a new job, from where it stands.
    fn leave_flood_shelter(&mut self, vid: VehicleId) {
        self.flood_shelters.remove(&vid);
        let tick = self.tick;
        let Some(v) = self.vehicles.get_mut(&vid).filter(|v| v.shelter_stop().is_some()) else { return };
        let arrived = v.in_shelter();
        v.turned_back = None;
        if v.assignment.is_some() {
            v.phase = VehiclePhase::Hauling(Leg::new(1));
        } else if arrived || !self.sites.contains_key(&v.home) {
            // Like a truck whose job ended out on the road: a new job takes it, else it drives home.
            v.phase = VehiclePhase::Idle;
            v.stop_trip();
            self.left_on_road.insert(vid);
            return;
        } else {
            v.phase = VehiclePhase::Returning(Leg::new(1));
        }
        let (Some((pair, _)), Some(trip)) = (v.driving(), v.road_trip.take()) else { return };
        v.road_trip = Some(if trip.segment + 1 < trip.points_m.len() {
            re_aimed(trip, pair)
        } else {
            trip_from(trip.pose_m, pair, tick, v.speed_mps)
        });
    }
}

/// Water near the trucks as the drivers last saw it.
#[derive(Default)]
pub struct FloodWatch {
    last_us: Option<u64>,
    /// Depth (m) each watched tile is compared with, and when it was taken.
    seen: HashMap<IVec2, (f32, u64)>,
    rising: HashSet<IVec2>,
}

/// Tiles within `radius` tiles of `centre`.
fn tiles_near(centre: IVec2, radius: i32) -> impl Iterator<Item = IVec2> {
    (-radius..=radius)
        .flat_map(move |dy| (-radius..=radius).map(move |dx| IVec2::new(dx, dy)))
        .filter(move |d| d.length_squared() <= radius * radius)
        .map(move |d| centre + d)
}

impl FloodWatch {
    fn look(&mut self, places: impl Iterator<Item = IVec2>, water: &WaterTileProbe, now_us: u64, t: &FloodShelterTuning) {
        let radius = tiles(t.near_m);
        let mut seen = HashMap::new();
        self.rising.clear();
        for tile in places.flat_map(|p| tiles_near(p, radius)) {
            if seen.contains_key(&tile) {
                continue;
            }
            let Some(depth) = water.live_depth_m(tile) else { continue };
            let (before, at_us) = self.seen.get(&tile).copied().unwrap_or((depth, now_us));
            if depth >= WADE_M && depth - before >= t.rise_m {
                self.rising.insert(tile);
            }
            let old = now_us.saturating_sub(at_us) as f32 / 1_000_000.0 >= t.rise_window_s;
            seen.insert(tile, if old || depth < before { (depth, now_us) } else { (before, at_us) });
        }
        self.seen = seen;
    }

    fn rises_near(&self, place: IVec2, radius: i32) -> bool {
        !self.rising.is_empty() && tiles_near(place, radius).any(|t| self.rising.contains(&t))
    }

    /// Highest rising water near `place` that reaches `above_m` (world m).
    fn threat_m(&self, place: IVec2, radius: i32, above_m: f32, water: &WaterTileProbe) -> Option<f32> {
        if self.rising.is_empty() {
            return None;
        }
        tiles_near(place, radius)
            .filter(|t| self.rising.contains(t))
            .filter_map(|t| water.surface_m(t))
            .filter(|s| *s > above_m)
            .max_by(f32::total_cmp)
    }
}

fn tiles(metres: f32) -> i32 {
    (metres / TILE_METRES_GAMEPLAY).ceil() as i32
}

/// The ground as a driver looking for a dry place sees it.
struct Land<'a> {
    water: &'a WaterTileProbe<'a>,
    bridges: Option<&'a BridgeBook>,
    field: Option<&'a OffroadSpeedField>,
}

impl Land<'_> {
    fn ground_m(&self, tile: IVec2) -> Option<f32> {
        Some(self.water.surface_m(tile)? - self.water.depth_m(tile))
    }

    fn on_deck(&self, at: Vec2, on: Option<(Vec2, Vec2)>) -> Option<Option<f32>> {
        let book = self.bridges?;
        let deck = match on {
            Some((a, b)) => book.deck_under(at, a, b),
            None => book.deck_at(at),
        };
        deck.filter(|d| !d.fallen).map(|d| d.top_m)
    }

    /// Height (world m) water must reach at `at` (tile units): the deck or the ground.
    fn level_m(&self, at: Vec2, on: Option<(Vec2, Vec2)>) -> Option<f32> {
        match self.on_deck(at, on) {
            Some(top) => Some(top.unwrap_or(f32::INFINITY)),
            None => self.ground_m(at.floor().as_ivec2()),
        }
    }

    fn open_ground(&self, tile: IVec2) -> bool {
        self.field.is_none_or(|f| f.mul_at(tile) > 0.0) && self.water.depth_m(tile) < WADE_M
    }

    /// The road a driving truck is on climbs to `safe_m` near by, before any water on it.
    fn road_leads_out(&self, trip: &RoadTrip, safe_m: f32, look_m: f32) -> bool {
        look_along(trip, look_m, |p, on| {
            if cannot_pass(p, Some(on), self.water, self.bridges) {
                return Some(false);
            }
            self.level_m(p, Some(on)).is_some_and(|l| l >= safe_m).then_some(true)
        })
        .unwrap_or(false)
    }

    /// Nearest free tile a truck can drive to from `start` whose ground is at least `safe_m`; with
    /// none, the highest that is at least `least_m`.
    fn shelter(&self, start: IVec2, safe_m: f32, least_m: f32, radius: i32, taken: &BTreeSet<[i32; 2]>) -> Option<IVec2> {
        let mut reached = HashSet::from([start]);
        let mut next = VecDeque::from([start]);
        let mut highest: Option<(f32, IVec2)> = None;
        while let Some(tile) = next.pop_front() {
            if tile != start && self.open_ground(tile) && !taken.contains(&tile.to_array()) {
                if let Some(ground) = self.ground_m(tile) {
                    if ground >= safe_m {
                        return Some(tile);
                    }
                    if ground >= least_m && highest.is_none_or(|(h, _)| ground > h) {
                        highest = Some((ground, tile));
                    }
                }
            }
            for step in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
                let to = tile + step;
                let centre = to.as_vec2() + 0.5;
                let near = (to - start).length_squared() <= radius * radius;
                let open = || {
                    self.open_ground(to)
                        || (self.on_deck(centre, None).is_some() && !cannot_pass(centre, None, self.water, self.bridges))
                };
                if near && !reached.contains(&to) && open() {
                    reached.insert(to);
                    next.push_back(to);
                }
            }
        }
        highest.map(|(_, tile)| tile)
    }
}

/// Sends trucks away from rising water and lets them go on when it is calm. Whoever owns them.
/// Narrow: reads the water and the ground, writes the logistics sim's fleet only.
#[allow(clippy::too_many_arguments)]
pub fn send_trucks_to_flood_shelter_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    water: WaterTileProbe,
    bridges: Option<Res<BridgeBook>>,
    field: Option<Res<OffroadSpeedField>>,
    tuning: Res<FloodShelterTuning>,
    time: Option<Res<SimTimeMicros>>,
    mut watch: Local<FloodWatch>,
) {
    let Some(now_us) = time.map(|t| t.0).filter(|_| water.seeded()) else { return };
    // The first look, and the first after an earlier save was loaded, has nothing to compare with.
    let Some(last_us) = watch.last_us.filter(|l| *l <= now_us) else {
        *watch = FloodWatch { last_us: Some(now_us), ..default() };
        return;
    };
    let dt_s = (now_us - last_us) as f32 / 1_000_000.0;
    if dt_s < tuning.sample_s {
        return;
    }
    watch.last_us = Some(now_us);

    struct Truck {
        id: VehicleId,
        at: Vec2,
        on: Option<(Vec2, Vec2)>,
        shelter: Option<IVec2>,
        from: Option<IVec2>,
    }
    let trucks: Vec<Truck> = sim
        .sim
        .vehicles
        .values()
        .filter(|v| v.mode == VehicleMode::Road)
        .filter_map(|v| {
            let stop = v.shelter_stop().and_then(|s| sim.sim.machine_stops.get(&s));
            Some(Truck {
                id: v.id,
                at: real_position_m(v, &registry)? / TILE_METRES_GAMEPLAY,
                on: v.road_trip.as_ref().and_then(stretch).map(|(a, b, _)| (a, b)),
                shelter: stop.map(|t| IVec2::from(*t)),
                from: sim.sim.flood_shelters.get(&v.id).map(|s| IVec2::from(s.from)),
            })
        })
        .collect();
    let places = trucks.iter().flat_map(|t| [Some(t.at.floor().as_ivec2()), t.shelter, t.from]).flatten();
    watch.look(places, &water, now_us, &tuning);

    let near = tiles(tuning.near_m);
    if !sim.sim.flood_shelters.is_empty() {
        let unsettled: BTreeSet<VehicleId> = trucks
            .iter()
            .filter(|t| t.shelter.is_some())
            .filter(|t| [Some(t.at.floor().as_ivec2()), t.shelter, t.from].into_iter().flatten().any(|p| watch.rises_near(p, near)))
            .map(|t| t.id)
            .collect();
        sim.sim.tend_flood_shelters(&unsettled, dt_s, &tuning);
    }
    if watch.rising.is_empty() {
        return;
    }
    let land = Land { water: &water, bridges: bridges.as_deref(), field: field.as_deref() };
    let mut taken: BTreeSet<[i32; 2]> = sim.sim.machine_stops.values().copied().collect();
    for t in &trucks {
        // One on its way is judged by the place it is going to.
        let (place, on) = t.shelter.map_or((t.at, t.on), |s| (s.as_vec2() + 0.5, None));
        let Some(level) = land.level_m(place, on) else { continue };
        let Some(top) = watch.threat_m(place.floor().as_ivec2(), near, level - tuning.freeboard_m, &water) else { continue };
        let safe = top + tuning.freeboard_m;
        // Only ever to higher ground than where it stands or was going.
        let least = level + tuning.freeboard_m;
        let trip = sim.sim.vehicles.get(&t.id).and_then(|v| v.road_trip.as_ref());
        let drives_out = t.shelter.is_none()
            && trip.is_some_and(|trip| !trip.is_held() && land.road_leads_out(trip, safe, tuning.near_m));
        if drives_out {
            continue;
        }
        let start = t.at.floor().as_ivec2();
        let Some(tile) = land.shelter(start, safe.max(least), least, tiles(tuning.search_m), &taken) else { continue };
        let tile = tile.to_array();
        let on_deck = land.on_deck(t.at, t.on).is_some();
        if sim.sim.send_to_flood_shelter(t.id, (t.at * TILE_METRES_GAMEPLAY).to_array(), tile, on_deck) {
            taken.insert(tile);
        }
    }
}

/// Metres from the truck's place on the road to the middle of `tile`.
#[must_use]
pub fn metres_to_shelter(trip: &RoadTrip, tile: [i32; 2]) -> f32 {
    Vec2::from(trip.confirmed_pose_m()).distance(Vec2::from(tile_centre_m(tile)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::{LogisticsOrderCommand as C, RoadPlan, SimConfig, TravelModel};
    use super::*;
    use crate::economy::logistics::orders::model::{CargoClassMask, CargoKind, OwnerId, Priority};
    use crate::economy::logistics::orders::suffix::{SuffixKey, SuffixResult};
    use crate::economy::logistics::routes::TruckRoute;
    use crate::systems::water::SurfaceWaterField;

    const DEPOT: SiteId = SiteId(1);
    const SINK: SiteId = SiteId(2);
    const ROW: i32 = 3;
    const WIDTH: i32 = 24;
    const TILE: [i32; 2] = [16, ROW];

    /// Any way asked for is there; it runs straight.
    struct Planner(BTreeMap<SiteId, [f32; 2]>, BTreeMap<VehicleId, SuffixResult>);

    impl TravelModel for Planner {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            Some(if from == to { 0 } else { 10 })
        }
        fn road_plan(&self, from: SiteId, _: SiteId) -> RoadPlan<'_> {
            RoadPlan::Cut { origin_m: self.0.get(&from).copied() }
        }
        fn suffix_result(&self, id: VehicleId) -> Option<&SuffixResult> {
            self.1.get(&id)
        }
        fn suffix_seconds(&self, _: VehicleId, _: u64, revision: u64) -> Option<f32> {
            (revision > 0).then_some(1.0)
        }
    }

    fn places(sim: &LogisticsOrderSim) -> BTreeMap<SiteId, [f32; 2]> {
        let fixed = [(DEPOT, tile_centre_m([6, ROW])), (SINK, tile_centre_m([2, ROW]))];
        fixed.into_iter().chain(sim.machine_stops.iter().map(|(s, t)| (*s, tile_centre_m(*t)))).collect()
    }

    fn tick(sim: &mut LogisticsOrderSim) {
        let places = places(sim);
        let ways = sim.vehicles.values().filter_map(|v| {
            let key = SuffixKey::of(v).filter(|k| k.revision == 0)?;
            let ends = [key.pose_m(), *places.get(&key.pair.1)?].map(|p| Vec2::from(p) / TILE_METRES_GAMEPLAY);
            let route = TruckRoute {
                points: ends.to_vec(),
                caps_mps: vec![10.0],
                provenance: vec![RoadSpan::Offroad { from: ends[0].to_array(), to: ends[1].to_array() }],
            };
            Some((v.id, SuffixResult { key, revision: sim.tick + 1, route: Some(route), failure: None }))
        });
        let planner = Planner(places.clone(), ways.collect());
        sim.tick(&planner);
    }

    fn ticks(sim: &mut LogisticsOrderSim, n: u32) {
        for _ in 0..n {
            tick(sim);
        }
    }

    fn steel() -> CargoKind {
        CargoKind::new("Steel")
    }

    /// A depot with 10 t of steel and one truck.
    fn depot(owner: OwnerId) -> (LogisticsOrderSim, VehicleId) {
        let mut sim = LogisticsOrderSim::new(SimConfig { load_ticks: 2, unload_ticks: 2, ..SimConfig::default() });
        for (site, name) in [(DEPOT, "Depot"), (SINK, "Works")] {
            sim.apply(C::RegisterSite { site, name: name.into() });
        }
        sim.apply(C::SetStock { site: DEPOT, cargo: steel(), on_hand: 10 });
        sim.apply(C::AddVehicle {
            owner, home: DEPOT, class_mask: CargoClassMask::FREIGHT, capacity_units: 10, speed_mps: 10.0,
        });
        let id = *sim.vehicles.keys().next().expect("a truck");
        sim.vehicles.get_mut(&id).expect("listed").stands_m = Some(tile_centre_m([6, ROW]));
        (sim, id)
    }

    fn haul(sim: &mut LogisticsOrderSim, owner: OwnerId) {
        sim.apply(C::CreateOneOffRun {
            owner, source: DEPOT, sink: SINK, cargo: steel(), quantity: 10, priority: Priority::Normal, vehicle_cap: None,
        });
    }

    fn until_hauling(sim: &mut LogisticsOrderSim, id: VehicleId) {
        for _ in 0..50 {
            let v = &sim.vehicles[&id];
            if matches!(v.phase, VehiclePhase::Hauling(_)) && v.road_trip.as_ref().is_some_and(|t| t.driven_m > 0.0) {
                return;
            }
            tick(sim);
        }
        panic!("never on the road: {:?}", sim.vehicles[&id]);
    }

    fn send(sim: &mut LogisticsOrderSim, id: VehicleId, tile: [i32; 2]) -> bool {
        let at = sim.vehicles[&id].road_trip.as_ref().map_or(tile_centre_m([6, ROW]), |t| t.pose_m);
        sim.send_to_flood_shelter(id, at, tile, false)
    }

    fn calm(sim: &mut LogisticsOrderSim) {
        let t = FloodShelterTuning::default();
        sim.tend_flood_shelters(&BTreeSet::new(), t.calm_s, &t);
    }

    #[test]
    fn a_loaded_truck_keeps_its_load_in_the_shelter_and_delivers_afterwards() {
        let (mut sim, id) = depot(OwnerId::PLAYER);
        haul(&mut sim, OwnerId::PLAYER);
        until_hauling(&mut sim, id);
        assert!(send(&mut sim, id, TILE));
        ticks(&mut sim, 60);
        let v = &sim.vehicles[&id];
        assert!(v.in_shelter(), "{v:?}");
        assert_eq!(v.road_trip.as_ref().expect("stands").pose_m, tile_centre_m(TILE));
        assert_eq!(v.assignment.as_ref().map(|a| (a.source, a.sink, a.load)), Some((DEPOT, SINK, 10)));
        assert_eq!((sim.stock.get(SINK, &steel()).inbound, sim.stock.get(SINK, &steel()).on_hand), (10, 0));
        calm(&mut sim);
        ticks(&mut sim, 80);
        assert_eq!((sim.stock.get(SINK, &steel()).inbound, sim.stock.get(SINK, &steel()).on_hand), (0, 10));
        let order = sim.orders.values().next().expect("the run");
        assert_eq!((order.stats.delivered, order.stats.lost, order.stats.in_flight), (10, 0, 0));
        assert!(sim.machine_stops.is_empty() && sim.flood_shelters.is_empty(), "nothing left behind");
    }

    #[test]
    fn an_empty_truck_gives_its_job_back_and_gets_it_again_when_calm() {
        let (mut sim, id) = depot(OwnerId::PLAYER);
        haul(&mut sim, OwnerId::PLAYER);
        tick(&mut sim);
        assert!(sim.vehicles[&id].assignment.is_some());
        assert!(send(&mut sim, id, TILE));
        let stock = sim.stock.get(DEPOT, &steel());
        assert_eq!((stock.on_hand, stock.reserved_out, sim.stock.get(SINK, &steel()).inbound), (10, 0, 0));
        ticks(&mut sim, 200);
        let v = &sim.vehicles[&id];
        assert!(v.in_shelter() && !v.is_free() && v.assignment.is_none(), "takes no job there: {v:?}");
        calm(&mut sim);
        ticks(&mut sim, 200);
        assert_eq!(sim.stock.get(SINK, &steel()).on_hand, 10);
    }

    #[test]
    fn water_that_never_stops_rising_does_not_hold_a_truck_for_good() {
        let (mut sim, id) = depot(OwnerId::PLAYER);
        assert!(send(&mut sim, id, TILE));
        let (t, unsettled) = (FloodShelterTuning::default(), BTreeSet::from([id]));
        sim.tend_flood_shelters(&unsettled, t.calm_s * 2.0, &t);
        assert!(sim.vehicles[&id].shelter_stop().is_some(), "water still rises");
        sim.tend_flood_shelters(&unsettled, t.stay_max_s, &t);
        assert_eq!(sim.vehicles[&id].shelter_stop(), None);
        ticks(&mut sim, 60);
        let v = &sim.vehicles[&id];
        assert_eq!((v.phase, v.stands_m), (VehiclePhase::Idle, Some(tile_centre_m([6, ROW]))), "home");
    }

    #[test]
    fn a_save_in_the_shelter_loads_and_goes_on() {
        let (mut sim, id) = depot(OwnerId::PLAYER);
        haul(&mut sim, OwnerId::PLAYER);
        until_hauling(&mut sim, id);
        send(&mut sim, id, TILE);
        ticks(&mut sim, 60);
        let mut loaded: LogisticsOrderSim = ron::from_str(&ron::to_string(&sim).expect("ron")).expect("load");
        crate::economy::logistics::orders::persistence::normalize_legacy_road_positions(&mut loaded, true).expect("valid");
        assert!(loaded.vehicles[&id].in_shelter());
        assert_eq!(loaded.flood_shelters, sim.flood_shelters);
        calm(&mut loaded);
        ticks(&mut loaded, 80);
        assert_eq!(loaded.stock.get(SINK, &steel()).on_hand, 10);
    }

    /// Ground that climbs half a metre a tile to the east, water depth 0 everywhere.
    fn valley(owner: OwnerId) -> (App, VehicleId) {
        let (sim, id) = depot(owner);
        let bed = (0..7).flat_map(|_| (0..WIDTH).map(|x| 10.0 + 0.5 * x as f32)).collect();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, WIDTH as u32, 7, bed, 0.0);
        let mut registry = LogisticsSiteRegistry::default();
        registry.travel.positions.extend(places(&sim));
        let mut app = App::new();
        app.insert_resource(LogisticsOrderSimRes { sim, ..default() })
            .insert_resource(registry)
            .insert_resource(field)
            .insert_resource(SimTimeMicros(0))
            .init_resource::<FloodShelterTuning>()
            .add_systems(Update, send_trucks_to_flood_shelter_system);
        app.update();
        (app, id)
    }

    /// Fill the valley to `surface_m`, a second later.
    fn fill(app: &mut App, surface_m: f32) {
        let mut field = app.world_mut().resource_mut::<SurfaceWaterField>();
        let depth = field.bed_m.iter().map(|b| (surface_m - b).max(0.0)).collect();
        field.depth_m = depth;
        look(app);
    }

    fn look(app: &mut App) {
        app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
        app.update();
    }

    fn sim_of(app: &App) -> &LogisticsOrderSim {
        &app.world().resource::<LogisticsOrderSimRes>().sim
    }

    fn shelter_of(app: &App, id: VehicleId) -> Option<[i32; 2]> {
        let sim = sim_of(app);
        sim.vehicles[&id].shelter_stop().and_then(|s| sim.machine_stops.get(&s).copied())
    }

    #[test]
    fn a_truck_leaves_rising_water_for_higher_ground_whoever_owns_it() {
        for owner in [OwnerId::PLAYER, OwnerId(3)] {
            let (mut app, id) = valley(owner);
            look(&mut app);
            assert_eq!(shelter_of(&app, id), None, "dry");
            // The truck stands at 13 m (tile 6).
            fill(&mut app, 12.8);
            let tile = shelter_of(&app, id).expect("leaves before the water is there");
            assert!(10.0 + 0.5 * tile[0] as f32 >= 12.8 + 0.5, "above the water: {tile:?}");
        }
    }

    #[test]
    fn still_water_and_a_low_river_move_nobody() {
        let (mut app, id) = valley(OwnerId::PLAYER);
        look(&mut app);
        fill(&mut app, 11.9);
        assert_eq!(shelter_of(&app, id), None, "rising, but far below the truck");
        let (mut app, id) = valley(OwnerId::PLAYER);
        app.world_mut().resource_mut::<SurfaceWaterField>().depth_m.fill(1.0);
        for _ in 0..30 {
            look(&mut app);
        }
        assert_eq!(shelter_of(&app, id), None, "deep, but not rising");
    }

    #[test]
    fn a_truck_changes_shelter_only_for_higher_ground() {
        let (mut app, id) = valley(OwnerId::PLAYER);
        look(&mut app);
        let mut at = 6;
        let mut moves = 0;
        for step in 0..40 {
            // The water climbs 2.4 m in all, with a dip after every rise.
            let surface = 12.8 + 0.06 * step as f32 - if step % 2 == 1 { 0.3 } else { 0.0 };
            fill(&mut app, surface);
            let tile = shelter_of(&app, id).expect("stays away")[0];
            assert!(tile >= at, "back down from {at} to {tile}");
            moves += u32::from(tile > at);
            at = tile;
        }
        assert!(moves <= 8, "{moves} shelters");
    }

    #[test]
    fn trucks_do_not_share_a_shelter_tile() {
        let (mut app, _) = valley(OwnerId::PLAYER);
        let add = C::AddVehicle {
            owner: OwnerId::PLAYER, home: DEPOT, class_mask: CargoClassMask::FREIGHT, capacity_units: 10, speed_mps: 10.0,
        };
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.apply(add);
        look(&mut app);
        fill(&mut app, 12.8);
        let sim = sim_of(&app);
        let tiles: BTreeSet<_> = sim.machine_stops.values().collect();
        assert_eq!((sim.flood_shelters.len(), tiles.len()), (2, 2));
    }

    #[test]
    fn the_shipped_file_is_the_built_in_values() {
        let path = crate::construction::pilot_catalog::repo_asset_path(FLOOD_SHELTER_PATH);
        assert_eq!(FloodShelterTuning::load(&path), (FloodShelterTuning::default(), None));
    }
}
