//! Trains whose yards were removed or turned hostile (RD-7). A child of the order sim, so it
//! rebooks with the sim's own rail helpers.

use super::{LogisticsOrderSim, TravelModel};
use crate::economy::logistics::orders::model::{OwnerId, SiteId, VehicleId, VehiclePhase};

impl LogisticsOrderSim {
    /// Before trains move: a train whose home yard is gone gets a new one, and a load bound for
    /// a yard that may not have it is turned to one that may.
    pub(super) fn care_for_trains(&mut self, travel: &dyn TravelModel) {
        let ids: Vec<VehicleId> =
            self.vehicles.values().filter(|v| v.mode.is_rail() && !v.unknown_legacy_held).map(|v| v.id).collect();
        for vid in ids {
            self.remember_reach(vid, travel);
            self.rehome_train(vid);
            self.divert_train(vid, travel);
        }
    }

    fn own_yard(&self, owner: OwnerId, site: SiteId) -> bool {
        self.sites.contains_key(&site) && self.site_access.holders.get(&site) == Some(&owner)
    }

    /// A removed or hostile site takes no train load.
    fn closed_to(&self, owner: OwnerId, site: SiteId) -> bool {
        !self.sites.contains_key(&site) || self.site_access.hostile_holder(owner, site).is_some()
    }

    /// Note the own yards joined by rail to the one the train was last in, nearest first. A
    /// removed yard loses its lines at once, so this cannot be asked afterwards.
    fn remember_reach(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        let Some(v) = self.vehicles.get(&vid) else { return };
        let (owner, at, speed) = (v.owner, v.at, v.speed_mps);
        if !self.own_yard(owner, at) {
            return;
        }
        let mut near: Vec<(u32, SiteId)> = self
            .sites
            .keys()
            .copied()
            .filter(|&s| self.own_yard(owner, s))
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
        let Some(yard) = near.map(|r| r.1).find(|&s| self.own_yard(v.owner, s)) else { return };
        let stands_nowhere = !self.sites.contains_key(&v.at);
        let v = self.vehicles.get_mut(&vid).expect("read above");
        v.home = yard;
        if stands_nowhere {
            v.at = yard;
        }
    }

    /// Like a truck: back to the source, else home; failing both, the nearest own yard.
    fn divert_train(&mut self, vid: VehicleId, travel: &dyn TravelModel) {
        if !self.train_stranded(vid) {
            return;
        }
        let Some(v) = self.vehicles.get(&vid) else { return };
        let Some(a) = v.assignment.as_ref() else { return };
        let (owner, source, sink, home) = (v.owner, a.source, a.sink, v.home);
        let near = self.rail_board.reach.get(&vid).into_iter().flatten();
        let way = [source, home]
            .into_iter()
            .filter(|&s| !self.closed_to(owner, s))
            .chain(near.map(|r| r.1).filter(|&s| self.own_yard(owner, s)))
            .filter(|&s| s != sink)
            .find_map(|goal| self.rail_way_back(vid, goal, travel).map(|way| (goal, way)));
        let Some((goal, (line, leg))) = way else { return };
        self.rebook_load(vid, goal);
        let v = self.vehicles.get_mut(&vid).expect("read above");
        v.signal_hold = false;
        v.phase = VehiclePhase::Hauling(leg);
        v.turned_back = Some(line);
    }

    /// A loaded train whose drop-off is gone or hostile: it stands and keeps its load.
    pub(super) fn train_stranded(&self, vid: VehicleId) -> bool {
        self.vehicles.get(&vid).is_some_and(|v| {
            v.mode.is_rail()
                && !v.unknown_legacy_held
                && v.phase.is_loaded()
                && v.assignment.as_ref().is_some_and(|a| self.closed_to(v.owner, a.sink))
        })
    }

    /// What the player reads for a train that cannot go on.
    #[must_use]
    pub fn train_hold(&self, vid: VehicleId) -> Option<&'static str> {
        if self.train_stranded(vid) {
            return Some("held: no friendly rail yard to take its load");
        }
        let v = self.vehicles.get(&vid)?;
        (v.mode.is_rail() && matches!(v.phase, VehiclePhase::Idle) && !self.sites.contains_key(&v.home))
            .then_some("held: home yard gone, no other on its line")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::{CommandOutcome, LogisticsOrderCommand, SimConfig};
    use super::*;
    use crate::economy::logistics::orders::access::SiteAccess;
    use crate::economy::logistics::orders::model::{CargoKind, Priority};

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
        assert_eq!(sim.train_hold(train), None);
        apply(&mut sim, LogisticsOrderCommand::RemoveSite { site: A });
        ticks(&mut sim, 1);
        assert_eq!(sim.train_hold(train), Some("held: home yard gone, no other on its line"));
    }

    #[test]
    fn a_train_keeps_its_load_when_both_ends_turn_hostile_and_delivers_after_peace() {
        let (mut sim, train) = yards(&[A, B]);
        run(&mut sim, A, B);
        tick_until(&mut sim, train, |p| matches!(p, VehiclePhase::Hauling(_)));
        sim.set_site_access(access(&[A, B]));
        ticks(&mut sim, 100);
        assert_eq!(sim.stock.get(B, &gravel()).on_hand, 0);
        assert!(sim.train_hold(train).is_some());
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
}
