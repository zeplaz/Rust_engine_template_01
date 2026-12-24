//! Damaged truck parts (PLAN-VEHICLE-PARTS-v1, "Adopted rules").
//!
//! A lost engine or both sides' tyres stop a truck; one side slows it. It keeps its load and
//! claims. A truck that can still drive is repaired standing at one of its owner's depots; a
//! stopped one out on the road waits for that depot's crew. No goods are spent, only time. The
//! order sim is the only writer; blasts ask through [`LogisticsOrderSim::apply_truck_part_hits`].

use serde::{Deserialize, Serialize};

use super::model::{Vehicle, VehicleId, VehiclePhase};
use super::sim::{LogisticsOrderSim, RoadPlan, TravelModel};

/// Order-sim ticks (seconds) of repair work per part; the engine takes the longest.
pub const ENGINE_REPAIR_TICKS: u32 = 600;
pub const TYRE_REPAIR_TICKS: u32 = 240;
/// Extra ticks for the depot's crew to reach a truck stopped away from it.
pub const CALLOUT_TICKS: u32 = 300;
/// Share of its speed a truck keeps on one side's tyres.
const FLAT_SPEED_MUL: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruckPart {
    Engine,
    LeftTyres,
    RightTyres,
}

/// Lost parts of one truck. Only damaged trucks have a record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruckDamage {
    pub engine: bool,
    pub left_tyres: bool,
    pub right_tyres: bool,
    /// Repair work done so far.
    pub repaired_ticks: u32,
}

impl TruckDamage {
    #[must_use]
    pub fn stopped(&self) -> bool {
        self.engine || (self.left_tyres && self.right_tyres)
    }

    #[must_use]
    pub fn speed_mul(&self) -> f32 {
        if self.stopped() {
            0.0
        } else if self.left_tyres || self.right_tyres {
            FLAT_SPEED_MUL
        } else {
            1.0
        }
    }

    #[must_use]
    pub fn work_ticks(&self) -> u32 {
        u32::from(self.engine) * ENGINE_REPAIR_TICKS
            + (u32::from(self.left_tyres) + u32::from(self.right_tyres)) * TYRE_REPAIR_TICKS
    }

    /// Why the truck is not doing its full job.
    #[must_use]
    pub fn label(&self) -> &'static str {
        if self.engine {
            "stopped: engine destroyed"
        } else if self.stopped() {
            "stopped: tyres destroyed on both sides"
        } else {
            "slowed: tyres destroyed on one side"
        }
    }

    /// Loses `part`; `false` when it was already gone.
    fn lose(&mut self, part: TruckPart) -> bool {
        let flag = match part {
            TruckPart::Engine => &mut self.engine,
            TruckPart::LeftTyres => &mut self.left_tyres,
            TruckPart::RightTyres => &mut self.right_tyres,
        };
        !std::mem::replace(flag, true)
    }
}

impl LogisticsOrderSim {
    /// Parts lost to blasts. Trains, unknown-position trips and missing trucks are left alone.
    pub fn apply_truck_part_hits(&mut self, hits: &[(VehicleId, TruckPart)]) {
        for &(vid, part) in hits {
            let hittable = self.vehicles.get(&vid).is_some_and(|v| !v.mode.is_rail() && !v.unknown_legacy_held);
            if hittable && self.truck_damage.entry(vid).or_default().lose(part) {
                self.truck_parts_lost = self.truck_parts_lost.saturating_add(1);
                self.last_truck_hit = Some(vid);
            }
        }
    }

    #[must_use]
    pub fn truck_stopped(&self, vid: VehicleId) -> bool {
        self.truck_damage.get(&vid).is_some_and(TruckDamage::stopped)
    }

    /// Takes no new job: it cannot move, or it is being repaired at a depot.
    #[must_use]
    pub(super) fn truck_out_of_service(&self, vid: VehicleId) -> bool {
        self.truck_stopped(vid) || self.in_workshop.contains(&vid)
    }

    /// Standing (not driving) in the yard of a depot its owner holds.
    fn stands_at_own_depot(&self, v: &Vehicle, travel: &dyn TravelModel) -> bool {
        let standing = matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_));
        if !standing || !self.site_access.depots.contains(&v.at) || self.site_access.holders.get(&v.at) != Some(&v.owner) {
            return false;
        }
        match travel.road_plan(v.at, v.at) {
            RoadPlan::Pending { origin_m: Some(m) } | RoadPlan::Cut { origin_m: Some(m) } => v.stands_away_from(m).is_none(),
            _ => true,
        }
    }

    fn has_depot(&self, v: &Vehicle) -> bool {
        self.site_access.depots.iter().any(|d| self.site_access.holders.get(d) == Some(&v.owner))
    }

    /// One tick of repair; also notes which idle trucks the workshop holds this tick.
    pub(super) fn repair_trucks(&mut self, travel: &dyn TravelModel) {
        self.in_workshop.clear();
        if self.truck_damage.is_empty() {
            return;
        }
        let ids: Vec<VehicleId> = self.truck_damage.keys().copied().collect();
        for vid in ids {
            let Some(v) = self.vehicles.get(&vid) else {
                self.truck_damage.remove(&vid);
                continue;
            };
            let at_depot = self.stands_at_own_depot(v, travel);
            let stopped = self.truck_stopped(vid);
            if !at_depot && !(stopped && self.has_depot(v)) {
                continue;
            }
            if at_depot && matches!(v.phase, VehiclePhase::Idle) {
                self.in_workshop.insert(vid);
            }
            let d = self.truck_damage.get_mut(&vid).expect("listed");
            d.repaired_ticks = d.repaired_ticks.saturating_add(1);
            if d.repaired_ticks >= d.work_ticks() + if at_depot { 0 } else { CALLOUT_TICKS } {
                self.truck_damage.remove(&vid);
                self.in_workshop.remove(&vid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{CargoClassMask, CargoKind, OwnerId, Priority, SiteId};
    use crate::economy::logistics::orders::sim::{CommandOutcome, LogisticsOrderCommand, SimConfig};

    const DEPOT: SiteId = SiteId(1);
    const SINK: SiteId = SiteId(2);

    struct Twenty;
    impl TravelModel for Twenty {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _speed_mps: f32) -> Option<u32> {
            Some(if from == to { 0 } else { 20 })
        }
    }

    fn steel() -> CargoKind {
        CargoKind::new("steel")
    }

    /// One truck at a player depot holding 10 steel.
    fn world() -> (LogisticsOrderSim, VehicleId) {
        let mut sim = LogisticsOrderSim::new(SimConfig { load_ticks: 2, unload_ticks: 2, ..SimConfig::default() });
        for (site, name) in [(DEPOT, "depot"), (SINK, "sink")] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site, name: name.into() });
        }
        sim.site_access.holders.insert(DEPOT, OwnerId::PLAYER);
        sim.site_access.depots.insert(DEPOT);
        sim.apply(LogisticsOrderCommand::SetStock { site: DEPOT, cargo: steel(), on_hand: 10 });
        let out = sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home: DEPOT,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 10.0,
        });
        let CommandOutcome::CreatedVehicle(id) = out else { panic!("{out:?}") };
        (sim, id)
    }

    fn order(sim: &mut LogisticsOrderSim) {
        sim.apply(LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source: DEPOT,
            sink: SINK,
            cargo: steel(),
            quantity: 10,
            priority: Priority::Critical,
            vehicle_cap: None,
        });
    }

    fn ticks(sim: &mut LogisticsOrderSim, n: u32) {
        for _ in 0..n {
            sim.tick(&Twenty);
        }
    }

    fn drive_out(sim: &mut LogisticsOrderSim, id: VehicleId) {
        order(sim);
        for _ in 0..50 {
            if matches!(sim.vehicles[&id].phase, VehiclePhase::Hauling(_)) {
                return;
            }
            sim.tick(&Twenty);
        }
        panic!("never hauled: {:?}", sim.vehicles[&id].phase);
    }

    fn delivered(sim: &LogisticsOrderSim) -> u32 {
        sim.stock.get(SINK, &steel()).on_hand
    }

    #[test]
    fn a_lost_engine_stops_a_truck_which_keeps_load_and_claims_until_the_depot_repairs_it() {
        let (mut sim, id) = world();
        drive_out(&mut sim, id);
        let before = sim.vehicles[&id].clone();
        let inbound = sim.stock.get(SINK, &steel()).inbound;
        sim.apply_truck_part_hits(&[(id, TruckPart::Engine)]);
        assert_eq!(sim.truck_damage[&id].label(), "stopped: engine destroyed");
        ticks(&mut sim, ENGINE_REPAIR_TICKS + CALLOUT_TICKS - 1);
        assert_eq!(sim.vehicles[&id].phase, before.phase);
        assert_eq!(sim.vehicles[&id].assignment, before.assignment);
        assert_eq!(sim.stock.get(SINK, &steel()).inbound, inbound);
        assert_eq!((delivered(&sim), sim.stock.get(DEPOT, &steel()).on_hand), (0, 0), "the load is still aboard");
        ticks(&mut sim, 1);
        assert!(sim.truck_damage.is_empty());
        ticks(&mut sim, 60);
        assert_eq!(delivered(&sim), 10);
        assert_eq!(sim.stock.get(DEPOT, &steel()).on_hand, 0);
    }

    #[test]
    fn without_a_depot_a_stopped_truck_stays_stopped() {
        let (mut sim, id) = world();
        drive_out(&mut sim, id);
        sim.site_access.depots.clear();
        sim.apply_truck_part_hits(&[(id, TruckPart::Engine)]);
        ticks(&mut sim, 2 * (ENGINE_REPAIR_TICKS + CALLOUT_TICKS));
        assert!(sim.truck_stopped(id));
        assert_eq!(delivered(&sim), 0);
    }

    #[test]
    fn one_side_of_tyres_slows_and_both_sides_stop() {
        let time_to_deliver = |hit: Option<TruckPart>| {
            let (mut sim, id) = world();
            drive_out(&mut sim, id);
            sim.site_access.depots.clear();
            if let Some(part) = hit {
                sim.apply_truck_part_hits(&[(id, part)]);
            }
            (0..200).find(|_| {
                sim.tick(&Twenty);
                delivered(&sim) == 10
            })
        };
        let sound = time_to_deliver(None).expect("delivers");
        let flat = time_to_deliver(Some(TruckPart::LeftTyres)).expect("still delivers");
        assert!(flat >= sound + 15, "{sound} vs {flat}");

        let (mut sim, id) = world();
        sim.apply_truck_part_hits(&[(id, TruckPart::LeftTyres), (id, TruckPart::LeftTyres)]);
        assert!(!sim.truck_stopped(id), "the same side twice");
        sim.apply_truck_part_hits(&[(id, TruckPart::RightTyres)]);
        assert!(sim.truck_stopped(id));
        assert_eq!(sim.truck_parts_lost, 2);
    }

    #[test]
    fn a_damaged_truck_at_its_depot_takes_no_job_until_repaired() {
        let (mut sim, id) = world();
        sim.apply_truck_part_hits(&[(id, TruckPart::LeftTyres)]);
        order(&mut sim);
        ticks(&mut sim, TYRE_REPAIR_TICKS - 1);
        assert!(sim.vehicles[&id].assignment.is_none());
        ticks(&mut sim, 2);
        assert!(sim.truck_damage.is_empty());
        assert!(sim.vehicles[&id].assignment.is_some());
    }

    #[test]
    fn saves_keep_damage_and_older_saves_load_undamaged() {
        let (mut sim, id) = world();
        let sound = ron::to_string(&sim).unwrap();
        assert!(sound.contains("truck_damage:{},"));
        let old: LogisticsOrderSim = ron::from_str(&sound.replace("truck_damage:{},", "")).unwrap();
        assert!(old.truck_damage.is_empty());
        sim.apply_truck_part_hits(&[(id, TruckPart::Engine)]);
        let loaded: LogisticsOrderSim = ron::from_str(&ron::to_string(&sim).unwrap()).unwrap();
        assert_eq!(loaded.truck_damage, sim.truck_damage);
    }
}
