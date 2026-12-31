//! A paved truck yard loads and unloads trucks faster (PLAN-TRUCK-YARDS, yard tiers).
//!
//! [`sync_paved_yards_system`] tells the order sim which sites stand on a paved yard; the sim
//! asks [`LogisticsOrderSim::handling_ticks`] when it starts a load or unload countdown. A yard
//! still being paved has no [`YardTier::Paved`] yet, so it counts as gravel.
//!
//! A yard for road works handles as many trucks side by side as it has bays, and faster with front end
//! loaders in it ([`sync_works_yards_system`]). That holds for a road depot too. Without a yard,
//! trucks tip at the end of the road, [`TIP_PLACES`] at a time.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use super::model::{MachineKind, SiteId, VehicleMode, VehiclePhase};
use super::plugin::{LogisticsOrderSimRes, LogisticsOrderSiteId};
use super::sim::{LogisticsOrderCommand, LogisticsOrderSim};
use super::road_depot::DepotSize;
use crate::construction::corridor_works::yard_slots::RoadDepot;
use crate::construction::corridor_works::CorridorWorksSite;
use crate::construction::site_staging::{DepotYard, SiteStagingArea, TruckLot, YardTier};

/// Load / unload time at a paved yard as a share of the gravel time (ratio, no unit).
pub const PAVED_YARD_HANDLING_MUL: f32 = 0.8;

/// Trucks that tip side by side at the end of a road being built.
pub const TIP_PLACES: usize = 2;

/// A road works yard, a road depot or the end of a road as the order sim sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorksYardRow {
    /// Trucks that can be handled side by side.
    pub bays: usize,
    /// Its ground, tiles `[lo, hi)`.
    pub lo: [i32; 2],
    pub hi: [i32; 2],
    /// Loaders that belong to the yard itself.
    pub loaders: usize,
}

impl WorksYardRow {
    /// The end of a road: no ground of its own and nobody to help.
    const TIP: Self = Self { bays: TIP_PLACES, lo: [0; 2], hi: [0; 2], loaders: 0 };

    fn of(yard: &DepotYard, loaders: usize) -> Self {
        let tiles = |v: Vec2| v.as_ivec2().to_array();
        Self { bays: yard.capacity(), lo: tiles(yard.lo), hi: tiles(yard.hi), loaders }
    }

    #[must_use]
    pub fn contains(&self, [x, y]: [i32; 2]) -> bool {
        x >= self.lo[0] && y >= self.lo[1] && x < self.hi[0] && y < self.hi[1]
    }
}

/// More loaders than this in one yard get in each other's way.
pub const MAX_YARD_LOADERS: usize = 3;

impl LogisticsOrderSim {
    /// Front end loaders standing ready in the works yard `site`.
    #[must_use]
    pub fn loaders_in(&self, site: SiteId) -> usize {
        let Some(yard) = self.works_yards.get(&site) else { return 0 };
        let here = |stop: &SiteId| self.machine_stops.get(stop).is_some_and(|t| yard.contains(*t));
        self.vehicles
            .values()
            .filter(|v| matches!(v.mode, VehicleMode::Machine { kind: MachineKind::Loader, job: Some(stop) } if v.at == stop && here(&stop)))
            .filter(|v| matches!(v.phase, VehiclePhase::Idle) && !self.truck_out_of_service(v.id))
            .count()
    }

    /// Handling time at a works yard or road depot as a multiple of the usual: trucks beyond its bays make all of
    /// them wait their turn, and every loader there takes a share of the work.
    #[must_use]
    pub fn works_yard_mul(&self, site: SiteId) -> f32 {
        let Some(yard) = self.works_yards.get(&site) else { return 1.0 };
        let busy = self
            .vehicles
            .values()
            .filter(|v| v.at == site && matches!(v.phase, VehiclePhase::Loading(_) | VehiclePhase::Unloading(_)))
            .count();
        let turns = (busy + 1).div_ceil(yard.bays.max(1)) as f32;
        turns / (1 + (yard.loaders + self.loaders_in(site)).min(MAX_YARD_LOADERS)) as f32
    }

    /// Ticks to load or unload at `site`, from the gravel time `base_ticks`. Trains do not use
    /// truck yards.
    #[must_use]
    pub fn handling_ticks(&self, site: SiteId, mode: VehicleMode, base_ticks: u32) -> u32 {
        let ticks = base_ticks * mode.handling_mul();
        let paved = self.paved_yards.contains(&site);
        if mode.is_rail() || !(paved || self.works_yards.contains_key(&site)) {
            return ticks;
        }
        let surface = if paved { PAVED_YARD_HANDLING_MUL } else { 1.0 };
        ((ticks as f32 * surface * self.works_yard_mul(site)).round() as u32).max(ticks.min(1))
    }
}

/// Sole writer of [`LogisticsOrderSim::paved_yards`]: sites whose own yard is paved, whoever owns
/// them. Runs before the order step.
pub fn sync_paved_yards_system(
    yards: Query<(&LogisticsOrderSiteId, &YardTier), (With<DepotYard>, Without<TruckLot>)>,
    mut res: ResMut<LogisticsOrderSimRes>,
) {
    let paved: BTreeSet<SiteId> =
        yards.iter().filter(|(_, tier)| **tier == YardTier::Paved).map(|(id, _)| id.0).collect();
    if res.sim.paved_yards != paved {
        res.sim.paved_yards = paved;
    }
}

/// Sole writer of [`LogisticsOrderSim::works_yards`]. When a yard moves, the machines the player
/// sent there drive after it; when it is cleared away, they drive home. Runs before the order step.
pub fn sync_works_yards_system(
    yards: Query<(&LogisticsOrderSiteId, &CorridorWorksSite, Option<&SiteStagingArea>)>,
    depots: Query<(&RoadDepot, &DepotYard, Option<&DepotSize>, Option<&LogisticsOrderSiteId>)>,
    mut res: ResMut<LogisticsOrderSimRes>,
) {
    let depot_row = |yard: &DepotYard, size: Option<&DepotSize>| {
        WorksYardRow::of(yard, size.copied().unwrap_or_default().loaders())
    };
    let mut now: BTreeMap<SiteId, WorksYardRow> = yards
        .iter()
        .filter_map(|(id, site, area)| {
            let row = match area {
                Some(area) => WorksYardRow::of(&DepotYard::over(&area.tiles)?, 0),
                // Without ground of its own: in the road depot it is anchored at, else on the road.
                None => depots
                    .iter()
                    .find(|(d, ..)| d.at == site.anchor)
                    .map_or(WorksYardRow::TIP, |(_, yard, size, _)| depot_row(yard, size)),
            };
            Some((id.0, row))
        })
        .collect();
    now.extend(depots.iter().filter_map(|(_, yard, size, id)| Some((id?.0, depot_row(yard, size)))));
    if res.sim.works_yards == now {
        return;
    }
    let sim = &mut res.sim;
    // Machines on ground that is no longer their yard: after it when it moved, else home.
    let stranded: Vec<LogisticsOrderCommand> = sim
        .vehicles
        .values()
        .filter_map(|v| {
            let VehicleMode::Machine { job: Some(stop), .. } = v.mode else { return None };
            let tile = *sim.machine_stops.get(&stop)?;
            if now.values().any(|y| y.contains(tile)) {
                return None;
            }
            let (id, old) = sim.works_yards.iter().find(|(_, y)| y.contains(tile))?;
            let (owner, vehicle) = (v.owner, v.id);
            match now.get(id) {
                Some(new) if new.lo != new.hi => {
                    let tile = [0, 1].map(|k| (tile[k] - old.lo[k] + new.lo[k]).clamp(new.lo[k], new.hi[k] - 1));
                    Some(LogisticsOrderCommand::SendMachine { owner, vehicle, tile })
                }
                _ => Some(LogisticsOrderCommand::CallBackMachine { owner, vehicle }),
            }
        })
        .collect();
    sim.works_yards = now;
    for command in stranded {
        sim.apply(command);
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{CargoClassMask, CargoKind, OwnerId, Priority};
    use super::super::sim::{CommandOutcome, SimConfig};
    use super::super::travel::SiteDistanceTravel;
    use super::*;

    const DEPOT: SiteId = SiteId(1);
    const SITE: SiteId = SiteId(2);

    /// One truck carries one load from `DEPOT` to `SITE`: `(loading, unloading)` countdowns.
    fn trip(paved: &[SiteId]) -> (u32, u32) {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        sim.paved_yards = paved.iter().copied().collect();
        let mut travel = SiteDistanceTravel::default();
        travel.positions.insert(DEPOT, [0.0, 0.0]);
        travel.positions.insert(SITE, [200.0, 0.0]);
        for (site, name) in [(DEPOT, "Depot"), (SITE, "Site")] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site, name: name.into() });
        }
        let cargo = CargoKind::new("Cement");
        sim.apply(LogisticsOrderCommand::SetStock { site: DEPOT, cargo: cargo.clone(), on_hand: 10 });
        sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId(1),
            home: DEPOT,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 10.0,
        });
        sim.apply(LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId(1),
            source: DEPOT,
            sink: SITE,
            cargo,
            quantity: 10,
            priority: Priority::Normal,
            vehicle_cap: None,
        });
        let (mut loading, mut unloading) = (0, 0);
        for _ in 0..200 {
            sim.tick(&travel);
            for v in sim.vehicles.values() {
                match v.phase {
                    VehiclePhase::Loading(leg) => loading = leg.total,
                    VehiclePhase::Unloading(leg) => unloading = leg.total,
                    _ => {}
                }
            }
        }
        (loading, unloading)
    }

    #[test]
    fn a_paved_yard_shortens_the_stop_at_its_own_end_of_the_trip() {
        assert_eq!(trip(&[]), (20, 20));
        assert_eq!(trip(&[DEPOT]), (16, 20));
        assert_eq!(trip(&[SITE]), (20, 16));
    }

    #[test]
    fn a_works_yard_unloads_faster_with_loaders_and_slower_past_its_bays() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        for (site, name) in [(DEPOT, "Depot"), (SITE, "Works 1")] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site, name: name.into() });
        }
        sim.yard_bays.insert(DEPOT, 10);
        for cargo in ["Steel", "Machinery"] {
            sim.apply(LogisticsOrderCommand::SetStock { site: DEPOT, cargo: CargoKind::new(cargo), on_hand: 100 });
        }
        sim.works_yards.insert(SITE, WorksYardRow { bays: 1, lo: [10, 0], hi: [12, 2], loaders: 0 });
        assert_eq!(sim.handling_ticks(SITE, VehicleMode::Road, 20), 20);
        let mut travel = SiteDistanceTravel::default();
        travel.positions.insert(DEPOT, [0.0, 0.0]);
        travel.positions.insert(SITE, [176.0, 16.0]);
        for tile in [[10, 0], [30, 0]] {
            let bought = sim.apply(LogisticsOrderCommand::BuyMachine { owner: OwnerId(1), home: DEPOT, kind: MachineKind::Loader });
            let CommandOutcome::CreatedVehicle(vehicle) = bought else { panic!("{bought:?}") };
            sim.apply(LogisticsOrderCommand::SendMachine { owner: OwnerId(1), vehicle, tile });
        }
        assert_eq!(sim.loaders_in(SITE), 0, "still on the way");
        for (stop, tile) in sim.machine_stops.clone() {
            travel.positions.insert(stop, super::super::sim::machines::tile_centre_m(tile));
        }
        for _ in 0..200 {
            sim.tick(&travel);
        }
        assert_eq!(sim.loaders_in(SITE), 1, "the other stands elsewhere");
        assert_eq!(sim.handling_ticks(SITE, VehicleMode::Road, 20), 10);
        // Two trucks unloading already share the one bay with the next.
        for _ in 0..2 {
            sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId(1),
                home: SITE,
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 10.0,
            });
        }
        let mode = VehicleMode::Road;
        for v in sim.vehicles.values_mut().filter(|v| v.mode == mode) {
            v.phase = VehiclePhase::Unloading(super::super::model::Leg::new(5));
        }
        assert_eq!(sim.handling_ticks(SITE, mode, 20), 30);
    }

    #[test]
    fn a_larger_depot_handles_trucks_faster_and_two_tip_at_the_end_of_a_road() {
        let ticks = |size: DepotSize| {
            let mut app = App::new();
            app.init_resource::<LogisticsOrderSimRes>()
                .add_systems(Update, (sync_paved_yards_system, sync_works_yards_system).chain());
            let yard = DepotYard::over(&[IVec2::new(4, 4), IVec2::new(8, 7)]).expect("yard");
            let depot = RoadDepot { at: yard.lo.midpoint(yard.hi) };
            app.world_mut().spawn((LogisticsOrderSiteId(DEPOT), depot, size, yard, size.tier()));
            let road = CorridorWorksSite { owner: OwnerId(1), anchor: Vec2::new(90.5, 4.5) };
            app.world_mut().spawn((LogisticsOrderSiteId(SITE), road));
            app.update();
            let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
            let tip = sim.works_yards[&SITE];
            assert_eq!((tip.bays, tip.loaders), (TIP_PLACES, 0));
            assert!(!tip.contains([0, 0]) && !tip.contains([90, 4]));
            assert_eq!(sim.handling_ticks(SITE, VehicleMode::Road, 20), 20);
            sim.handling_ticks(DEPOT, VehicleMode::Road, 20)
        };
        assert_eq!(DepotSize::ALL.map(ticks), [20, 20, 8, 5]);
    }

    #[test]
    fn a_third_truck_waits_at_the_end_of_a_road() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        sim.apply(LogisticsOrderCommand::RegisterSite { site: SITE, name: "Works 1".into() });
        sim.works_yards.insert(SITE, WorksYardRow::TIP);
        for due in [20, 20, 40] {
            assert_eq!(sim.handling_ticks(SITE, VehicleMode::Road, 20), due);
            sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId(1),
                home: SITE,
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 10.0,
            });
            for v in sim.vehicles.values_mut() {
                v.phase = VehiclePhase::Unloading(super::super::model::Leg::new(5));
            }
        }
    }

    #[test]
    fn trains_take_the_same_time_on_paving() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        sim.paved_yards.insert(DEPOT);
        let train = VehicleMode::Rail { wagons: 8 };
        assert_eq!(sim.handling_ticks(DEPOT, train, 20), 60);
        assert_eq!(sim.handling_ticks(DEPOT, VehicleMode::Road, 20), 16);
    }

    #[test]
    fn only_a_finished_paved_yard_of_the_site_itself_counts() {
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>().add_systems(Update, sync_paved_yards_system);
        let yard = || DepotYard::over(&[IVec2::new(4, 4), IVec2::new(8, 7)]).expect("yard");
        let depot = app.world_mut().spawn((LogisticsOrderSiteId(DEPOT), yard(), YardTier::Gravel)).id();
        app.world_mut().spawn((LogisticsOrderSiteId(SITE), yard(), TruckLot { owner_slot: 0 }, YardTier::Paved));
        app.update();
        assert!(app.world().resource::<LogisticsOrderSimRes>().sim.paved_yards.is_empty());

        app.world_mut().entity_mut(depot).insert(YardTier::Paved);
        app.update();
        let paved = &app.world().resource::<LogisticsOrderSimRes>().sim.paved_yards;
        assert_eq!(paved.iter().copied().collect::<Vec<_>>(), [DEPOT]);
    }
}
