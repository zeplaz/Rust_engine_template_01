//! Loads that may no longer go where they are booked (trucks and trains), and trains whose yards
//! were removed (RD-7). A child of the order sim, so it rebooks with the sim's own helpers.

use std::collections::BTreeSet;

use super::{LogisticsOrderSim, TravelModel, UNREACHABLE_RETRY_TICKS};
use crate::economy::logistics::orders::model::{
    CargoKind, Leg, OrderStatus, OwnerId, SiteId, VehicleId, VehiclePhase, WaitReason,
};

impl LogisticsOrderSim {
    /// Before vehicles move: a train whose home yard is gone gets a new one, and a load bound for
    /// a site that may not have it is turned to one that may. Asked every tick, so a held load
    /// sets off again as soon as a way opens.
    pub(super) fn care_for_vehicles(&mut self, travel: &dyn TravelModel) {
        let ids: Vec<VehicleId> = self.vehicles.values().filter(|v| !v.unknown_legacy_held).map(|v| v.id).collect();
        for vid in ids {
            if self.vehicles[&vid].mode.is_rail() {
                self.remember_reach(vid, travel);
                self.rehome_train(vid);
            }
            self.divert_load(vid, travel);
        }
    }

    fn own_site(&self, owner: OwnerId, site: SiteId) -> bool {
        self.sites.contains_key(&site) && self.site_access.holders.get(&site) == Some(&owner)
    }

    /// A removed or hostile site takes no load.
    fn closed_to(&self, owner: OwnerId, site: SiteId) -> bool {
        !self.sites.contains_key(&site) || self.site_access.hostile_holder(owner, site).is_some()
    }

    /// Note the own yards joined by rail to the one the train was last in, nearest first. A
    /// removed yard loses its lines at once, so this cannot be asked afterwards.
    fn remember_reach(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        let Some(v) = self.vehicles.get(&vid) else { return };
        let (owner, at, speed) = (v.owner, v.at, v.speed_mps);
        if !self.own_site(owner, at) {
            return;
        }
        let mut near: Vec<(u32, SiteId)> = self
            .sites
            .keys()
            .copied()
            .filter(|&s| self.own_site(owner, s))
            .filter_map(|s| if s == at { Some((0, s)) } else { travel.rail_travel_ticks(at, s, speed).map(|t| (t, s)) })
            .collect();
        near.sort_unstable();
        self.rail_board.reach.insert(vid, near);
    }

    fn rehome_train(&mut self, vid: VehicleId) {
        let Some(v) = self.vehicles.get(&vid) else { return };
        if self.sites.contains_key(&v.home) {
            return;
        }
        let near = self.rail_board.reach.get(&vid).into_iter().flatten();
        let Some(yard) = near.map(|r| r.1).find(|&s| self.own_site(v.owner, s)) else { return };
        let stands_nowhere = !self.sites.contains_key(&v.at);
        let v = self.vehicles.get_mut(&vid).expect("read above");
        v.home = yard;
        if stands_nowhere {
            v.at = yard;
        }
    }

    /// Own sites that store this cargo (a depot, or one that draws it), nearest by road first.
    fn own_stores(&self, vid: VehicleId, travel: &dyn TravelModel) -> Vec<SiteId> {
        let Some(v) = self.vehicles.get(&vid) else { return Vec::new() };
        let Some(a) = v.assignment.as_ref() else { return Vec::new() };
        let cargo: CargoKind = a.cargo.clone();
        let mut near: Vec<(u32, SiteId)> = self
            .sites
            .keys()
            .copied()
            .filter(|&s| self.own_site(v.owner, s))
            .filter(|&s| self.site_access.depots.contains(&s) || self.demands.contains_key(&(s, cargo.clone())))
            .filter_map(|s| travel.travel_ticks(v.at, s, v.speed_mps).map(|t| (t, s)))
            .collect();
        near.sort_unstable();
        near.into_iter().map(|r| r.1).collect()
    }

    /// Back to the source, else home; failing both, the nearest own site that takes the cargo.
    fn divert_load(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        if !self.load_stranded(vid) {
            return;
        }
        let Some(v) = self.vehicles.get(&vid) else { return };
        // First out of the water; where its load may go is looked at after that.
        if v.shelter_stop().is_some() {
            return;
        }
        let Some(a) = v.assignment.as_ref() else { return };
        let (owner, source, sink, home, rail) = (v.owner, a.source, a.sink, v.home, v.mode.is_rail());
        let near: Vec<SiteId> = if rail {
            let reach = self.rail_board.reach.get(&vid).into_iter().flatten();
            reach.map(|r| r.1).filter(|&s| self.own_site(owner, s)).collect()
        } else {
            self.own_stores(vid, travel)
        };
        let way = [source, home]
            .into_iter()
            .filter(|&s| !self.closed_to(owner, s))
            .chain(near)
            .filter(|&s| s != sink)
            .find_map(|goal| {
                if rail {
                    self.rail_way_back(vid, goal, travel).map(|(line, leg)| (goal, Some(line), leg))
                } else {
                    self.road_way(vid, goal, travel).map(|leg| (goal, None, leg))
                }
            });
        let Some((goal, line, leg)) = way else { return };
        self.rebook_load(vid, goal);
        let v = self.vehicles.get_mut(&vid).expect("read above");
        v.signal_hold = false;
        v.no_route_retries = 0;
        v.phase = VehiclePhase::Hauling(leg);
        if line.is_some() {
            v.turned_back = line;
            return;
        }
        if let Some(trip) = v.road_trip.as_mut() {
            // Turns round where it is on the road.
            v.phase = VehiclePhase::Hauling(Leg::new(1));
            trip.pair = (goal, goal);
            trip.accepted_revision = 0;
            trip.held = true;
            trip.hold_reason = None;
            return;
        }
        let _ = self.advance_road_vehicle(vid, travel, false);
    }

    /// The timed road leg to `goal`: a truck under way first backs up the distance it has come.
    /// `None`: no way there.
    fn road_way(&self, vid: VehicleId, goal: SiteId, travel: &dyn TravelModel) -> Option<Leg> {
        let v = self.vehicles.get(&vid)?;
        let ticks = travel.travel_ticks(v.at, goal, v.speed_mps)?;
        let total = match v.phase {
            VehiclePhase::Hauling(l) => l.total.saturating_sub(l.remaining).saturating_add(ticks),
            _ if ticks == 0 => UNREACHABLE_RETRY_TICKS,
            _ => ticks,
        };
        Some(Leg::new(total.max(1)))
    }

    /// A loaded vehicle whose drop-off is gone or hostile: it stands and keeps its load.
    #[must_use]
    pub fn load_stranded(&self, vid: VehicleId) -> bool {
        self.vehicles.get(&vid).is_some_and(|v| {
            !v.unknown_legacy_held
                && v.phase.is_loaded()
                && v.assignment.as_ref().is_some_and(|a| self.closed_to(v.owner, a.sink))
        })
    }

    /// What the player reads for a vehicle that cannot go on.
    #[must_use]
    pub fn vehicle_hold(&self, vid: VehicleId) -> Option<&'static str> {
        let v = self.vehicles.get(&vid)?;
        if v.shelter_stop().is_some() {
            return Some(if v.in_shelter() {
                "on higher ground until the water stops rising"
            } else {
                "driving to higher ground: water is rising near it"
            });
        }
        if self.load_stranded(vid) {
            return Some(if v.mode.is_rail() {
                "held: no friendly rail yard to take its load"
            } else {
                "held: no way to a friendly site for its load"
            });
        }
        (v.mode.is_rail() && matches!(v.phase, VehiclePhase::Idle) && !self.sites.contains_key(&v.home))
            .then_some("held: home yard gone, no other on its line")
    }

    /// Why a vehicle stands, `None` while it is at work. An order's wait is published per order,
    /// so an idle vehicle gets it only when every open order it could carry reads the same.
    #[must_use]
    pub fn idle_reason(&self, vid: VehicleId) -> Option<IdleReason> {
        let v = self.vehicles.get(&vid)?;
        let damage = self.truck_damage.get(&vid).filter(|d| d.stopped());
        let owner_has_depot =
            || self.site_access.depots.iter().any(|d| self.site_access.holders.get(d) == Some(&v.owner));
        if self.in_workshop.contains(&vid) || (damage.is_some() && owner_has_depot()) {
            return Some(IdleReason::BeingRepaired);
        }
        if let Some(d) = damage {
            return Some(IdleReason::Broken(d.label()));
        }
        if let Some(why) = self.vehicle_hold(vid) {
            return Some(IdleReason::Held(why));
        }
        if let Some(trip) = v.road_trip.as_ref().filter(|t| t.is_held()) {
            return Some(IdleReason::RoadCut(trip.hold_reason.map_or("waiting for a route", |r| r.label())));
        }
        if v.unknown_legacy_held {
            return Some(IdleReason::PositionUnknown);
        }
        if !matches!(v.phase, VehiclePhase::Idle) {
            return None;
        }
        let mut open = self.orders.values().filter(|o| o.owner == v.owner && o.status.accepts_trips()).peekable();
        if open.peek().is_none() {
            return Some(IdleReason::NoOpenOrder);
        }
        let fitting: Vec<_> = open.filter(|o| v.class_mask.accepts(o.cargo.class())).collect();
        let Some(first) = fitting.first() else {
            return Some(IdleReason::NoFittingCargo);
        };
        if fitting.iter().any(|o| o.status != first.status) {
            return Some(IdleReason::OrdersDisagree);
        }
        Some(match first.status {
            OrderStatus::Waiting(WaitReason::SourceEmpty) => {
                let cargo: BTreeSet<CargoKind> = fitting.iter().map(|o| o.cargo.clone()).collect();
                IdleReason::WaitingForStock(cargo.into_iter().collect())
            }
            status => IdleReason::OrdersWait(status.label()),
        })
    }
}

/// Why a vehicle stands, derived from what the sim holds now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdleReason {
    /// Stopped by lost parts with no depot to repair it.
    Broken(&'static str),
    BeingRepaired,
    /// [`LogisticsOrderSim::vehicle_hold`].
    Held(&'static str),
    RoadCut(&'static str),
    PositionUnknown,
    NoOpenOrder,
    /// Every order it could carry finds its source empty.
    WaitingForStock(Vec<CargoKind>),
    /// Every order it could carry reads this same status.
    OrdersWait(String),
    NoFittingCargo,
    OrdersDisagree,
}

impl IdleReason {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Broken(why) | Self::Held(why) => (*why).into(),
            Self::BeingRepaired => "being repaired".into(),
            Self::RoadCut(why) => format!("road cut: {why}"),
            Self::PositionUnknown => "held: position unknown".into(),
            Self::NoOpenOrder => "no open order".into(),
            Self::WaitingForStock(cargo) => format!(
                "waiting for stock: {}",
                cargo.iter().map(CargoKind::as_str).collect::<Vec<_>>().join(", ")
            ),
            Self::OrdersWait(status) => status.clone(),
            Self::NoFittingCargo => "cargo class does not fit".into(),
            Self::OrdersDisagree => "open orders disagree".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::{CommandOutcome, LogisticsOrderCommand, SimConfig};
    use super::*;
    use crate::economy::logistics::orders::access::SiteAccess;
    use crate::economy::logistics::orders::model::{CargoClassMask, Priority};
    use crate::economy::logistics::orders::snapshot::build_snapshot;

    const A: SiteId = SiteId(1);
    const B: SiteId = SiteId(2);
    const C: SiteId = SiteId(3);

    /// Rail between every two yards, no roads.
    struct Rails;

    impl TravelModel for Rails {
        fn travel_ticks(&self, _: SiteId, _: SiteId, _: f32) -> Option<u32> {
            None
        }

        fn rail_travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            Some(from.0.abs_diff(to.0) * 5)
        }
    }

    fn gravel() -> CargoKind {
        CargoKind::new("Gravel")
    }

    fn apply(sim: &mut LogisticsOrderSim, cmd: LogisticsOrderCommand) -> CommandOutcome {
        let out = sim.apply(cmd);
        assert!(!matches!(out, CommandOutcome::Rejected(_) | CommandOutcome::Refused(_)), "{out:?}");
        out
    }

    /// `enemy` sites are held by faction 1, hostile to the player; the rest are the player's.
    fn access(enemy: &[SiteId]) -> SiteAccess {
        SiteAccess {
            holders: [A, B, C].into_iter().map(|s| (s, OwnerId(u8::from(enemy.contains(&s))))).collect(),
            hostile: [(OwnerId::PLAYER, OwnerId(1))].into(),
            depots: BTreeSet::new(),
        }
    }

    fn yards(ids: &[SiteId]) -> (LogisticsOrderSim, VehicleId) {
        let mut sim = LogisticsOrderSim::new(SimConfig { load_ticks: 2, unload_ticks: 2, ..SimConfig::default() });
        for &site in ids {
            apply(&mut sim, LogisticsOrderCommand::RegisterSite { site, name: format!("yard {}", site.0) });
        }
        sim.set_site_access(access(&[]));
        let cmd = LogisticsOrderCommand::AddTrain { owner: OwnerId::PLAYER, home: A, wagons: 4, wagon_capacity: 50, speed_mps: 20.0 };
        let CommandOutcome::CreatedVehicle(train) = apply(&mut sim, cmd) else { panic!("no train") };
        sim.tick(&Rails);
        (sim, train)
    }

    fn run(sim: &mut LogisticsOrderSim, source: SiteId, sink: SiteId) {
        apply(sim, LogisticsOrderCommand::SetStock { site: source, cargo: gravel(), on_hand: 200 });
        apply(sim, LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source,
            sink,
            cargo: gravel(),
            quantity: 200,
            priority: Priority::Normal,
            vehicle_cap: None,
        });
    }

    fn ticks(sim: &mut LogisticsOrderSim, n: u32) {
        for _ in 0..n {
            sim.tick(&Rails);
        }
    }

    fn tick_until(sim: &mut LogisticsOrderSim, train: VehicleId, done: impl Fn(VehiclePhase) -> bool) {
        for _ in 0..200 {
            if done(sim.vehicles[&train].phase) {
                return;
            }
            sim.tick(&Rails);
        }
        panic!("phase never reached: {:?}", sim.vehicles[&train].phase);
    }

    #[test]
    fn an_idle_truck_says_why_it_stands() {
        let owner = OwnerId::PLAYER;
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        for site in [A, B] {
            apply(&mut sim, LogisticsOrderCommand::RegisterSite { site, name: "yard".into() });
        }
        let add = LogisticsOrderCommand::AddVehicle {
            owner,
            home: A,
            class_mask: CargoClassMask::BULK,
            capacity_units: 10,
            speed_mps: 10.0,
        };
        let CommandOutcome::CreatedVehicle(id) = apply(&mut sim, add) else { panic!("truck") };
        assert_eq!(sim.idle_reason(id), Some(IdleReason::NoOpenOrder));
        apply(&mut sim, LogisticsOrderCommand::CreateStandingLine {
            owner,
            source: A,
            sink: B,
            cargo: gravel(),
            priority: Priority::Normal,
            vehicle_cap: None,
        });
        for o in sim.orders.values_mut() {
            o.status = OrderStatus::Waiting(WaitReason::SourceEmpty);
        }
        let why = sim.idle_reason(id).expect("stands");
        assert_eq!(why.label(), format!("waiting for stock: {}", gravel().as_str()));

        sim.truck_damage.entry(id).or_default().engine = true;
        assert_eq!(sim.idle_reason(id), Some(IdleReason::Broken("stopped: engine destroyed")));
        sim.site_access.depots.insert(A);
        sim.site_access.holders.insert(A, owner);
        assert_eq!(sim.idle_reason(id), Some(IdleReason::BeingRepaired));
    }

    #[test]
    fn a_train_whose_yard_is_removed_moves_to_the_nearest_one_and_works_again() {
        let (mut sim, train) = yards(&[A, B, C]);
        apply(&mut sim, LogisticsOrderCommand::RemoveSite { site: A });
        ticks(&mut sim, 1);
        assert_eq!((sim.vehicles[&train].home, sim.vehicles[&train].at), (B, B));
        run(&mut sim, B, C);
        ticks(&mut sim, 200);
        assert_eq!(sim.stock.get(C, &gravel()).on_hand, 200);
    }

    #[test]
    fn a_train_with_no_other_yard_says_why_it_stands() {
        let (mut sim, train) = yards(&[A]);
        assert_eq!(sim.vehicle_hold(train), None);
        apply(&mut sim, LogisticsOrderCommand::RemoveSite { site: A });
        ticks(&mut sim, 1);
        assert_eq!(sim.vehicle_hold(train), Some("held: home yard gone, no other on its line"));
    }

    #[test]
    fn a_train_keeps_its_load_when_both_ends_turn_hostile_and_delivers_after_peace() {
        let (mut sim, train) = yards(&[A, B]);
        run(&mut sim, A, B);
        tick_until(&mut sim, train, |p| matches!(p, VehiclePhase::Hauling(_)));
        sim.set_site_access(access(&[A, B]));
        ticks(&mut sim, 100);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        assert!(sim.vehicle_hold(train).is_some());
        sim.set_site_access(access(&[]));
        ticks(&mut sim, 100);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 200);
    }

    #[test]
    fn a_train_at_a_hostile_drop_off_takes_its_load_to_a_third_yard() {
        let (mut sim, train) = yards(&[A, B, C]);
        run(&mut sim, A, B);
        tick_until(&mut sim, train, |p| matches!(p, VehiclePhase::Unloading(_)));
        sim.set_site_access(access(&[A, B]));
        ticks(&mut sim, 100);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        assert_eq!(sim.stock.get(C, &gravel()).on_hand, 200);
    }

    /// Roads between every two sites while open, no rail.
    struct Roads(bool);

    impl TravelModel for Roads {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            if from == to {
                return Some(0);
            }
            self.0.then(|| from.0.abs_diff(to.0) * 5)
        }
    }

    /// One truck at A with 10 gravel on its way to B, run until `phase` is reached.
    fn loaded_truck(phase: fn(VehiclePhase) -> bool) -> (LogisticsOrderSim, VehicleId) {
        let mut sim = LogisticsOrderSim::new(SimConfig { load_ticks: 2, unload_ticks: 2, ..SimConfig::default() });
        for site in [A, B, C] {
            apply(&mut sim, LogisticsOrderCommand::RegisterSite { site, name: format!("site {}", site.0) });
        }
        sim.set_site_access(access(&[]));
        let cmd = LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home: A,
            class_mask: CargoClassMask::ALL,
            capacity_units: 10,
            speed_mps: 10.0,
        };
        let CommandOutcome::CreatedVehicle(truck) = apply(&mut sim, cmd) else { panic!("no truck") };
        apply(&mut sim, LogisticsOrderCommand::SetStock { site: A, cargo: gravel(), on_hand: 10 });
        apply(&mut sim, LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source: A,
            sink: B,
            cargo: gravel(),
            quantity: 10,
            priority: Priority::Normal,
            vehicle_cap: None,
        });
        for _ in 0..100 {
            if phase(sim.vehicles[&truck].phase) {
                return (sim, truck);
            }
            sim.tick(&Roads(true));
        }
        panic!("phase never reached: {:?}", sim.vehicles[&truck].phase);
    }

    fn drive(sim: &mut LogisticsOrderSim, open: bool) {
        for _ in 0..100 {
            sim.tick(&Roads(open));
        }
    }

    #[test]
    fn a_truck_with_both_ends_hostile_keeps_its_load_without_an_arrival_time() {
        let (mut sim, truck) = loaded_truck(|p| matches!(p, VehiclePhase::Hauling(_)));
        sim.set_site_access(access(&[A, B]));
        drive(&mut sim, true);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        assert_eq!(sim.vehicles[&truck].assignment.as_ref().map(|a| a.load), Some(10));
        let snap = build_snapshot(&sim, &Default::default(), &Roads(true));
        assert_eq!(snap.vehicles[0].phase, "held: no way to a friendly site for its load");
        assert_eq!(snap.orders[0].next_eta_ticks, None);
        sim.set_site_access(access(&[]));
        drive(&mut sim, true);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 10);
    }

    #[test]
    fn a_truck_at_a_hostile_drop_off_takes_its_load_to_an_own_depot() {
        let (mut sim, _) = loaded_truck(|p| matches!(p, VehiclePhase::Unloading(_)));
        sim.set_site_access(SiteAccess { depots: [C].into(), ..access(&[A, B]) });
        drive(&mut sim, true);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        assert_eq!(sim.stock.get(C, &gravel()).on_hand, 10);
    }

    #[test]
    fn a_held_truck_sets_off_when_a_way_opens() {
        let (mut sim, truck) = loaded_truck(|p| matches!(p, VehiclePhase::Unloading(_)));
        sim.set_site_access(access(&[B]));
        drive(&mut sim, false);
        assert!(sim.load_stranded(truck));
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        drive(&mut sim, true);
        assert_eq!(sim.stock.get(A, &gravel()).on_hand, 10);
        assert!(sim.vehicles[&truck].assignment.is_none());
    }
}
