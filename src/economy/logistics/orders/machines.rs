//! Construction machines (PLAN-CONSTRUCTION-MACHINES-v1, MACH-FLEET): a depot buys one from its
//! own stock, sends it by road to a tile and calls it back.
//!
//! A child of the order sim, which stays the only writer of vehicles. A machine is a road vehicle
//! with [`VehicleMode::Machine`]: it never takes a load and never counts as a truck. It drives a
//! [`VehiclePhase::Returning`] leg (no job) to [`VehicleMode::drive_goal`], so roads, queues,
//! floods, damage and repair treat it as they treat an empty truck.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::Deserialize;

use super::{CommandOutcome, LogisticsOrderSim, TravelModel, UNREACHABLE_RETRY_TICKS};
use crate::construction::site_staging::{site_bays, DepotYard, TruckLot};
use crate::economy::logistics::orders::model::{
    CargoClassMask, CargoKind, Leg, MachineKind, OwnerId, SiteId, Vehicle, VehicleId, VehicleMode, VehiclePhase,
};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderSimRes, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsSiteRegistry,
};
use crate::economy::logistics::orders::snapshot::{SiteRole, METRES_PER_TILE};

pub const MACHINE_SPECS_PATH: &str = "assets/configs/vehicles/construction_machines.ron";

/// Ids from here up are places machines are sent to. They are no sites of the ledger (no stock,
/// no orders); only travel knows where they are.
pub const MACHINE_STOP_BASE: u32 = 1 << 31;

/// What one kind costs and how fast it drives.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MachineSpec {
    /// `(cargo, units)` from the depot's stock.
    pub price: Vec<(String, u32)>,
    pub speed_mps: f32,
}

impl MachineSpec {
    fn new(steel: u32, machinery: u32, speed_mps: f32) -> Self {
        Self { price: vec![("Steel".into(), steel), ("Machinery".into(), machinery)], speed_mps }
    }
}

/// Prices and speeds of the machines ([`MACHINE_SPECS_PATH`]).
#[derive(Resource, Clone, Debug, PartialEq, Deserialize)]
pub struct MachineSpecs {
    pub dozer: MachineSpec,
    pub excavator: MachineSpec,
    pub loader: MachineSpec,
    pub grader: MachineSpec,
    #[serde(default = "roller_spec")]
    pub roller: MachineSpec,
    #[serde(default = "fire_engine_spec")]
    pub fire_engine: MachineSpec,
}

fn roller_spec() -> MachineSpec {
    MachineSpec::new(9, 4, 5.0)
}

/// Comes with its station, so it has no price.
fn fire_engine_spec() -> MachineSpec {
    MachineSpec { price: Vec::new(), speed_mps: 20.0 }
}

impl Default for MachineSpecs {
    fn default() -> Self {
        Self {
            dozer: MachineSpec::new(12, 6, 4.0),
            excavator: MachineSpec::new(12, 8, 5.0),
            loader: MachineSpec::new(9, 5, 9.0),
            grader: MachineSpec::new(10, 6, 10.0),
            roller: roller_spec(),
            fire_engine: fire_engine_spec(),
        }
    }
}

impl MachineSpecs {
    #[must_use]
    pub fn get(&self, kind: MachineKind) -> &MachineSpec {
        match kind {
            MachineKind::Dozer => &self.dozer,
            MachineKind::Excavator => &self.excavator,
            MachineKind::Loader => &self.loader,
            MachineKind::Grader => &self.grader,
            MachineKind::Roller => &self.roller,
            MachineKind::FireEngine => &self.fire_engine,
        }
    }

    /// The specs of a file; an unreadable or unusable one gives the built-in values and says why.
    #[must_use]
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str::<Self>(&text).map_err(|e| e.to_string()));
        match read {
            Ok(specs) if MachineKind::ALL.iter().all(|k| specs.get(*k).speed_mps > 0.0) => (specs, None),
            Ok(_) => (Self::default(), Some("a machine has no speed".into())),
            Err(why) => (Self::default(), Some(why)),
        }
    }
}

/// Why a depot cannot buy a machine now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineRefusal {
    UnknownDepot,
    NotYours,
    /// No truck yard to park it in.
    NoYard,
    /// Fewer than two bays are free.
    YardFull,
    Short { cargo: String, need: u32, have: u32 },
}

impl MachineRefusal {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::UnknownDepot => "no such depot".into(),
            Self::NotYours => "the depot is not yours".into(),
            Self::NoYard => "this depot has no truck yard".into(),
            Self::YardFull => "the yard has no two free bays".into(),
            Self::Short { cargo, need, have } => format!("needs {need} {cargo}, the depot has {have}"),
        }
    }
}

impl LogisticsOrderSim {
    /// Bays of `home`'s yard that are taken: trucks one each, machines two.
    #[must_use]
    pub fn bays_taken_at(&self, home: SiteId) -> usize {
        self.vehicles.values().filter(|v| v.home == home).map(|v| v.mode.bays()).sum()
    }

    /// `None`: the depot may buy this machine now.
    #[must_use]
    pub fn machine_refusal(&self, owner: OwnerId, home: SiteId, kind: MachineKind) -> Option<MachineRefusal> {
        if !self.sites.contains_key(&home) {
            return Some(MachineRefusal::UnknownDepot);
        }
        if self.site_access.holders.get(&home).is_some_and(|h| *h != owner) {
            return Some(MachineRefusal::NotYours);
        }
        let Some(&bays) = self.yard_bays.get(&home) else {
            return Some(MachineRefusal::NoYard);
        };
        // Trucks that still wait for a bay keep their claim.
        let claimed = self.bays_taken_at(home) + self.trucks_waiting_at(home) as usize;
        if claimed + (VehicleMode::Machine { kind, job: None }).bays() > bays {
            return Some(MachineRefusal::YardFull);
        }
        self.machine_specs.get(kind).price.iter().find_map(|(tag, need)| {
            let have = self.stock.get(home, &CargoKind::new(tag.clone())).available();
            (have < *need).then(|| MachineRefusal::Short { cargo: tag.clone(), need: *need, have })
        })
    }

    pub(super) fn buy_machine(&mut self, owner: OwnerId, home: SiteId, kind: MachineKind) -> CommandOutcome {
        if let Some(why) = self.machine_refusal(owner, home, kind) {
            return CommandOutcome::Rejected(why.label());
        }
        for (tag, need) in self.machine_specs.get(kind).price.clone() {
            let e = self.stock.entry_mut(home, &CargoKind::new(tag.clone()));
            e.on_hand = e.on_hand.saturating_sub(need);
        }
        self.park_new_machine(owner, home, kind)
    }

    /// A machine standing at its home, from nowhere.
    pub(super) fn park_new_machine(&mut self, owner: OwnerId, home: SiteId, kind: MachineKind) -> CommandOutcome {
        if !self.sites.contains_key(&home) {
            return CommandOutcome::Rejected(MachineRefusal::UnknownDepot.label());
        }
        let speed_mps = self.machine_specs.get(kind).speed_mps;
        self.next_vehicle += 1;
        let id = VehicleId(self.next_vehicle);
        self.vehicles.insert(
            id,
            Vehicle {
                id,
                owner,
                class_mask: CargoClassMask(0),
                capacity_units: 0,
                speed_mps,
                home,
                at: home,
                phase: VehiclePhase::Idle,
                assignment: None,
                mode: VehicleMode::Machine { kind, job: None },
                signal_hold: false,
                no_route_retries: 0,
                road_trip: None,
                stands_m: None,
                unknown_legacy_held: false,
                turned_back: None,
            },
        );
        CommandOutcome::CreatedVehicle(id)
    }

    pub(super) fn send_machine(&mut self, owner: OwnerId, vid: VehicleId, tile: [i32; 2]) -> CommandOutcome {
        let stop = SiteId(MACHINE_STOP_BASE + self.next_stop);
        let out = self.set_machine_goal(owner, vid, Some(stop));
        if out == CommandOutcome::Ok {
            self.next_stop += 1;
            self.machine_stops.insert(stop, tile);
        }
        out
    }

    /// Give a machine its destination (`None`: home). One under way turns where it is.
    pub(super) fn set_machine_goal(&mut self, owner: OwnerId, vid: VehicleId, goal: Option<SiteId>) -> CommandOutcome {
        let Some(v) = self.vehicles.get_mut(&vid).filter(|v| !v.unknown_legacy_held) else {
            return CommandOutcome::Rejected(format!("no machine {}", vid.0));
        };
        let VehicleMode::Machine { kind, .. } = v.mode else {
            return CommandOutcome::Rejected(format!("vehicle {} is no machine", vid.0));
        };
        if v.owner != owner {
            return CommandOutcome::Rejected(format!("machine {} belongs to another side", vid.0));
        }
        v.mode = VehicleMode::Machine { kind, job: goal };
        if !matches!(v.phase, VehiclePhase::Returning(_)) {
            return CommandOutcome::Ok;
        }
        match v.road_trip.take() {
            Some(mut trip) if trip.cumulative_driven_m() > 0.0 => {
                v.phase = VehiclePhase::Returning(Leg::new(1));
                trip.pair = (v.at, v.mode.drive_goal(v.home));
                trip.accepted_revision = 0;
                trip.held = true;
                trip.hold_reason = None;
                v.road_trip = Some(trip);
            }
            // Not off yet: it sets out again from where it stands.
            trip => {
                if let Some(trip) = trip {
                    v.stands_m = Some(trip.pose_m);
                }
                v.phase = VehiclePhase::Idle;
            }
        }
        CommandOutcome::Ok
    }

    /// Start every standing machine that is not where it should be, and drop the stops that no
    /// machine needs any more.
    pub(super) fn dispatch_machines(&mut self, travel: &dyn TravelModel) {
        let mut leaving = Vec::new();
        for v in self.vehicles.values() {
            if !v.mode.is_machine()
                || v.unknown_legacy_held
                || !matches!(v.phase, VehiclePhase::Idle)
                || self.truck_out_of_service(v.id)
            {
                continue;
            }
            let goal = v.mode.drive_goal(v.home);
            if v.at == goal || !(self.machine_stops.contains_key(&goal) || self.sites.contains_key(&goal)) {
                continue;
            }
            // With no way there now it still sets out, held, so the road planner keeps looking.
            let ticks = travel.travel_ticks(v.at, goal, v.speed_mps).unwrap_or(UNREACHABLE_RETRY_TICKS);
            leaving.push((v.id, ticks.max(1)));
        }
        for (vid, ticks) in leaving {
            self.vehicles.get_mut(&vid).expect("listed").phase = VehiclePhase::Returning(Leg::new(ticks));
            let _ = self.advance_road_vehicle(vid, travel, false);
        }
        if !self.machine_stops.is_empty() {
            let vehicles = &self.vehicles;
            self.machine_stops.retain(|&stop, _| {
                vehicles.values().any(|v| {
                    v.at == stop
                        || v.mode.drive_goal(v.home) == stop
                        || v.road_trip.as_ref().is_some_and(|t| t.pair.0 == stop || t.pair.1 == stop)
                })
            });
        }
    }
}

/// Middle of a tile, metres.
#[must_use]
pub fn tile_centre_m(tile: [i32; 2]) -> [f32; 2] {
    tile.map(|t| (t as f32 + 0.5) * METRES_PER_TILE)
}

/// Startup: read the machine prices and speeds.
pub fn load_machine_specs_system(mut specs: ResMut<MachineSpecs>) {
    let path = crate::construction::pilot_catalog::repo_asset_path(MACHINE_SPECS_PATH);
    let (loaded, problem) = MachineSpecs::load(&path);
    if let Some(why) = problem {
        warn!("construction machines: {why}; using built-in values");
    }
    *specs = loaded;
}

/// Tells the order sim the bays of each depot's yard (with the lots touching it) and the machine
/// prices. Runs before requests are applied.
pub fn sync_machine_yards_system(
    depots: Query<(&LogisticsOrderSiteId, &LogisticsOrderSite, &DepotYard), Without<TruckLot>>,
    lots: Query<&DepotYard, With<TruckLot>>,
    specs: Res<MachineSpecs>,
    mut res: ResMut<LogisticsOrderSimRes>,
) {
    let bays: BTreeMap<SiteId, usize> = depots
        .iter()
        .filter(|(_, site, _)| site.role == SiteRole::Depot)
        .map(|(id, _, yard)| (id.0, site_bays(yard, lots.iter()).len()))
        .collect();
    if res.sim.yard_bays != bays {
        res.sim.yard_bays = bays;
        // The snapshot says what can be bought.
        res.sim.command_seq = res.sim.command_seq.wrapping_add(1);
    }
    if res.sim.machine_specs != *specs {
        res.sim.machine_specs = specs.clone();
        res.sim.command_seq = res.sim.command_seq.wrapping_add(1);
    }
}

/// Puts the places machines are sent to where travel and the road planner find them. Runs after
/// requests are applied and before the order step.
pub fn publish_machine_stops_system(res: Res<LogisticsOrderSimRes>, mut registry: ResMut<LogisticsSiteRegistry>) {
    let stops = &res.sim.machine_stops;
    let positions = &registry.travel.positions;
    let new: Vec<(SiteId, [f32; 2])> = stops
        .iter()
        .map(|(id, tile)| (*id, tile_centre_m(*tile)))
        .filter(|(id, at)| positions.get(id) != Some(at))
        .collect();
    let gone: Vec<SiteId> = positions
        .range(SiteId(MACHINE_STOP_BASE)..)
        .map(|(id, _)| *id)
        .filter(|id| !stops.contains_key(id))
        .collect();
    if new.is_empty() && gone.is_empty() {
        return;
    }
    for id in gone {
        registry.travel.positions.remove(&id);
    }
    registry.travel.positions.extend(new);
}

#[cfg(test)]
mod tests {
    use super::super::LogisticsOrderCommand as C;
    use super::*;
    use crate::economy::logistics::orders::model::{OrderStatus, Priority, RoadTrip, WaitReason};
    use crate::economy::logistics::orders::snapshot::{build_snapshot, MachineState};
    use crate::economy::logistics::orders::vehicle_flood::FloodEffect;

    const HOME: SiteId = SiteId(1);
    const SINK: SiteId = SiteId(2);
    const ME: OwnerId = OwnerId::PLAYER;
    const TILE: [i32; 2] = [40, 40];

    struct Ten;
    impl TravelModel for Ten {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            Some(if from == to { 0 } else { 10 })
        }
    }

    fn stock(sim: &mut LogisticsOrderSim, cargo: &str, on_hand: u32) {
        sim.apply(C::SetStock { site: HOME, cargo: CargoKind::new(cargo), on_hand });
    }

    /// A depot with `bays` bays and plenty of steel and machinery.
    fn world(bays: usize) -> LogisticsOrderSim {
        let mut sim = LogisticsOrderSim::default();
        for (site, name) in [(HOME, "Depot"), (SINK, "Sink")] {
            sim.apply(C::RegisterSite { site, name: name.into() });
        }
        sim.yard_bays.insert(HOME, bays);
        stock(&mut sim, "Steel", 100);
        stock(&mut sim, "Machinery", 100);
        sim
    }

    fn buy(sim: &mut LogisticsOrderSim) -> CommandOutcome {
        sim.apply(C::BuyMachine { owner: ME, home: HOME, kind: MachineKind::Dozer })
    }

    fn bought(sim: &mut LogisticsOrderSim) -> VehicleId {
        match buy(sim) {
            CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        }
    }

    fn ticks(sim: &mut LogisticsOrderSim, n: u32) {
        for _ in 0..n {
            sim.tick(&Ten);
        }
    }

    fn on_hand(sim: &LogisticsOrderSim, cargo: &str) -> u32 {
        sim.stock.get(HOME, &CargoKind::new(cargo)).on_hand
    }

    #[test]
    fn a_depot_buys_from_its_stock_and_not_without_it() {
        let mut sim = world(4);
        stock(&mut sim, "Machinery", 5);
        assert_eq!(
            sim.machine_refusal(ME, HOME, MachineKind::Dozer),
            Some(MachineRefusal::Short { cargo: "Machinery".into(), need: 6, have: 5 })
        );
        assert!(matches!(buy(&mut sim), CommandOutcome::Rejected(_)));
        assert_eq!((sim.vehicles.len(), on_hand(&sim, "Steel")), (0, 100), "nothing taken");
        stock(&mut sim, "Machinery", 6);
        let id = bought(&mut sim);
        assert_eq!((on_hand(&sim, "Steel"), on_hand(&sim, "Machinery")), (88, 0));
        let v = &sim.vehicles[&id];
        assert_eq!((v.capacity_units, v.class_mask, v.at), (0, CargoClassMask(0), HOME));
        assert_eq!(sim.trucks_based_at(HOME), 0, "no truck");
    }

    #[test]
    fn a_machine_takes_two_bays() {
        let mut sim = world(3);
        sim.apply(C::AddVehicle { owner: ME, home: HOME, class_mask: CargoClassMask::FREIGHT, capacity_units: 10, speed_mps: 10.0 });
        bought(&mut sim);
        assert_eq!(sim.bays_taken_at(HOME), 3);
        assert_eq!(sim.machine_refusal(ME, HOME, MachineKind::Loader), Some(MachineRefusal::YardFull));
        sim.yard_bays.insert(HOME, 4);
        assert_eq!(sim.machine_refusal(ME, HOME, MachineKind::Loader), Some(MachineRefusal::YardFull), "one free bay");
        sim.yard_bays.insert(HOME, 5);
        assert_eq!(sim.machine_refusal(ME, HOME, MachineKind::Loader), None);
        sim.yard_bays.clear();
        assert_eq!(sim.machine_refusal(ME, HOME, MachineKind::Loader), Some(MachineRefusal::NoYard));
    }

    #[test]
    fn a_machine_drives_to_its_tile_stays_and_comes_back() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        assert_eq!(sim.apply(C::SendMachine { owner: ME, vehicle: id, tile: TILE }), CommandOutcome::Ok);
        let stop = sim.vehicles[&id].mode.drive_goal(HOME);
        assert_eq!(sim.machine_stops.get(&stop), Some(&TILE));
        ticks(&mut sim, 3);
        assert!(matches!(sim.vehicles[&id].phase, VehiclePhase::Returning(_)), "on the road");
        ticks(&mut sim, 200);
        let v = &sim.vehicles[&id];
        assert_eq!((v.at, v.phase), (stop, VehiclePhase::Idle), "it waits on site, past the idle return");
        sim.apply(C::CallBackMachine { owner: ME, vehicle: id });
        ticks(&mut sim, 30);
        let v = &sim.vehicles[&id];
        assert_eq!((v.at, v.phase), (HOME, VehiclePhase::Idle));
        assert!(sim.machine_stops.is_empty(), "no stop left behind");
    }

    #[test]
    fn a_machine_called_back_on_the_road_turns_where_it_is() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        sim.apply(C::SendMachine { owner: ME, vehicle: id, tile: TILE });
        ticks(&mut sim, 1);
        let stop = sim.vehicles[&id].mode.drive_goal(HOME);
        sim.vehicles.get_mut(&id).expect("bought").road_trip = Some(RoadTrip {
            points_m: vec![[0.0, 0.0], [320.0, 0.0]], accepted_revision: 1, pair: (HOME, stop), pose_m: [160.0, 0.0],
            segment: 0, segment_offset_m: 160.0, driven_m: 160.0, length_m: 320.0, delay_ticks: 0,
            held: false, generation: 0, provenance: Vec::new(), caps_mps: vec![10.0],
            is_suffix: false, prior_driven_m: 0.0, hold_reason: None, at_wreck: false,
        });
        sim.apply(C::CallBackMachine { owner: ME, vehicle: id });
        let v = &sim.vehicles[&id];
        let trip = v.road_trip.as_ref().expect("still on the road");
        assert_eq!((trip.pair(), trip.confirmed_pose_m(), trip.is_held()), ((HOME, HOME), [160.0, 0.0], true));
        assert_eq!(v.driving().map(|(pair, _)| pair), Some((HOME, HOME)));
    }

    #[test]
    fn another_side_cannot_order_a_machine_about() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        let other = OwnerId(ME.0 + 1);
        assert!(matches!(sim.apply(C::SendMachine { owner: other, vehicle: id, tile: TILE }), CommandOutcome::Rejected(_)));
        assert!(matches!(sim.apply(C::CallBackMachine { owner: other, vehicle: id }), CommandOutcome::Rejected(_)));
        assert_eq!(sim.vehicles[&id].mode.drive_goal(HOME), HOME);
        assert!(sim.machine_stops.is_empty());
    }

    #[test]
    fn a_machine_is_never_given_cargo() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        sim.apply(C::CreateOneOffRun {
            owner: ME, source: HOME, sink: SINK, cargo: CargoKind::new("Steel"), quantity: 10,
            priority: Priority::Critical, vehicle_cap: None,
        });
        ticks(&mut sim, 20);
        assert!(sim.vehicles[&id].assignment.is_none());
        let order = sim.orders.values().next().expect("an order");
        assert_eq!(order.status, OrderStatus::Waiting(WaitReason::NoCompatibleVehicle));
        assert!(!sim.vehicles[&id].is_free());
    }

    #[test]
    fn a_flood_takes_a_machine_like_a_truck() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        sim.apply_vehicle_flood(&[(id, FloodEffect::Swept)], 1.0);
        assert!(sim.vehicles.is_empty());
        assert_eq!((sim.vehicles_lost_to_flood, sim.cargo_lost_to_flood), (1, 0));
    }

    #[test]
    fn the_snapshot_lists_machines_apart_from_trucks() {
        let mut sim = world(2);
        let id = bought(&mut sim);
        let snap = build_snapshot(&sim, &Default::default(), &Ten);
        assert!(snap.vehicles.is_empty() && snap.fleets.is_empty());
        assert_eq!(snap.machines.len(), 1);
        assert_eq!((snap.machines[0].id, snap.machines[0].state), (id, MachineState::InYard));
        let yard = &snap.machine_yards[0];
        assert_eq!((yard.site, yard.machines, yard.offers.len()), (HOME, 1, 5));
        assert_eq!(yard.offers[0].refusal, Some(MachineRefusal::YardFull));
    }

    #[test]
    fn a_save_keeps_machines_and_an_older_one_still_loads() {
        let empty = ron::to_string(&world(2)).expect("ron");
        assert!(empty.contains("machine_stops:{},") && empty.contains("next_stop:0,"));
        let old: LogisticsOrderSim =
            ron::from_str(&empty.replace("machine_stops:{},", "").replace("next_stop:0,", "")).expect("older save");
        assert!(old.machine_stops.is_empty());

        let mut sim = world(2);
        let id = bought(&mut sim);
        sim.apply(C::SendMachine { owner: ME, vehicle: id, tile: TILE });
        ticks(&mut sim, 3);
        let loaded: LogisticsOrderSim = ron::from_str(&ron::to_string(&sim).expect("ron")).expect("load");
        assert_eq!(loaded.vehicles, sim.vehicles);
        assert_eq!(loaded.machine_stops, sim.machine_stops);
    }

    #[test]
    fn stops_are_published_to_travel_and_removed_again() {
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .add_systems(Update, publish_machine_stops_system);
        let stop = SiteId(MACHINE_STOP_BASE);
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.machine_stops.insert(stop, [1, 2]);
        app.update();
        assert_eq!(app.world().resource::<LogisticsSiteRegistry>().travel.positions.get(&stop), Some(&tile_centre_m([1, 2])));
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.machine_stops.clear();
        app.update();
        assert!(app.world().resource::<LogisticsSiteRegistry>().travel.positions.is_empty());
    }

    #[test]
    fn the_shipped_file_is_the_built_in_values() {
        let path = crate::construction::pilot_catalog::repo_asset_path(MACHINE_SPECS_PATH);
        assert_eq!(MachineSpecs::load(&path), (MachineSpecs::default(), None));
    }
}
