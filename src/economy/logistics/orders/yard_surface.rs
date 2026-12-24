//! A paved truck yard loads and unloads trucks faster (PLAN-TRUCK-YARDS, yard tiers).
//!
//! [`sync_paved_yards_system`] tells the order sim which sites stand on a paved yard; the sim
//! asks [`LogisticsOrderSim::handling_ticks`] when it starts a load or unload countdown. A yard
//! still being paved has no [`YardTier::Paved`] yet, so it counts as gravel.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::model::{SiteId, VehicleMode};
use super::plugin::{LogisticsOrderSimRes, LogisticsOrderSiteId};
use super::sim::LogisticsOrderSim;
use crate::construction::site_staging::{DepotYard, TruckLot, YardTier};

/// Load / unload time at a paved yard as a share of the gravel time (ratio, no unit).
pub const PAVED_YARD_HANDLING_MUL: f32 = 0.8;

impl LogisticsOrderSim {
    /// Ticks to load or unload at `site`, from the gravel time `base_ticks`. Trains do not use
    /// truck yards.
    #[must_use]
    pub fn handling_ticks(&self, site: SiteId, mode: VehicleMode, base_ticks: u32) -> u32 {
        let ticks = base_ticks * mode.handling_mul();
        if mode.is_rail() || !self.paved_yards.contains(&site) {
            return ticks;
        }
        (ticks as f32 * PAVED_YARD_HANDLING_MUL).round() as u32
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

#[cfg(test)]
mod tests {
    use super::super::model::{CargoClassMask, CargoKind, OwnerId, Priority, VehiclePhase};
    use super::super::sim::{LogisticsOrderCommand, SimConfig};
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
