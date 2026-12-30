//! Turn an actual vehicle cargo loss into one accepted release. Reservations are not cargo.

use bevy::prelude::*;

use super::model::{CargoKind, Vehicle, VehicleId};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use crate::economy::resource_flow::{
    canonical_slot_from_tag, AcceptedReleaseEvent, AcceptedReleaseInbox, CompartmentId, IncidentId,
    ReleaseReceipt,
};
use crate::systems::fire::entity_exposure::{tile_center_world_m, xz_to_world_tile};

/// Authoritative vehicle position in metres, or none when the pose is unproven.
#[must_use]
pub fn vehicle_incident_xz(v: &Vehicle, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    if v.unknown_legacy_held {
        return None;
    }
    if let Some(trip) = &v.road_trip {
        return Some(Vec2::from(trip.confirmed_pose_m()));
    }
    if let Some(at) = v.stands_m {
        return Some(Vec2::from(at));
    }
    registry.travel.positions.get(&v.at).copied().map(Vec2::from)
}

#[must_use]
pub fn loaded_aboard(v: &Vehicle) -> Option<(CargoKind, u32)> {
    if !v.phase.is_loaded() {
        return None;
    }
    v.assignment.as_ref().filter(|assignment| assignment.load > 0).map(|assignment| {
        (assignment.cargo.clone(), assignment.load)
    })
}

/// Incident owner of a vehicle. Kept clear of site ids: spills name their owner by number only, so
/// truck 1 and plant 1 would otherwise share an incident and one of them would never spill.
#[must_use]
pub fn vehicle_incident_owner(vid: VehicleId) -> u64 {
    (1 << 32) | u64::from(vid.0)
}

/// Push one spill for cargo that left the vehicle on this hit. A second call is ignored.
pub fn accept_vehicle_cargo_loss(
    sim: &mut super::sim::LogisticsOrderSim,
    inbox: &mut AcceptedReleaseInbox,
    vid: VehicleId,
    cargo: &CargoKind,
    amount: u32,
    xz: Vec2,
) {
    if amount == 0 || !sim.cargo_release_done.insert(vid) {
        return;
    }
    let accepted = amount as f32;
    inbox.pending.push(AcceptedReleaseEvent {
        receipt: ReleaseReceipt {
            incident: IncidentId {
                owner: vehicle_incident_owner(vid),
                instance_generation: 1,
                sequence: 1,
            },
            compartment: CompartmentId(format!("vehicle-{}", vid.0)),
            requested: accepted,
            accepted,
            physical_after: 0.0,
            compartment_after: 0.0,
        },
        site_id: vehicle_incident_owner(vid),
        slot: canonical_slot_from_tag(&cargo.0),
        tile: xz_to_world_tile(xz),
        place_m: xz - tile_center_world_m(xz_to_world_tile(xz)),
        escape: Default::default(),
    });
}

/// Snapshot loaded cargo and pose before a loss, then accept whatever actually left.
pub fn publish_vehicle_cargo_releases(
    sim: &mut LogisticsOrderSimRes,
    _registry: &LogisticsSiteRegistry,
    inbox: &mut AcceptedReleaseInbox,
    before: &[(VehicleId, CargoKind, u32, Vec2)],
) {
    for (vid, cargo, amount, xz) in before {
        let still = sim.sim.vehicles.get(vid).and_then(loaded_aboard).map(|(_, load)| load).unwrap_or(0);
        if still < *amount {
            accept_vehicle_cargo_loss(&mut sim.sim, inbox, *vid, cargo, amount - still, *xz);
        }
    }
}

pub fn snapshot_loaded_vehicles(
    sim: &LogisticsOrderSimRes,
    registry: &LogisticsSiteRegistry,
) -> Vec<(VehicleId, CargoKind, u32, Vec2)> {
    sim.sim
        .vehicles
        .iter()
        .filter_map(|(vid, vehicle)| {
            let (cargo, load) = loaded_aboard(vehicle)?;
            let xz = vehicle_incident_xz(vehicle, registry)?;
            Some((*vid, cargo, load, xz))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{
        Assignment, CargoClassMask, Leg, OrderId, OwnerId, SiteId, VehiclePhase,
    };
    use crate::economy::logistics::orders::plugin::LogisticsSiteRegistry;
    use crate::economy::logistics::orders::sim::{
        CommandOutcome, LogisticsOrderCommand, LogisticsOrderSim, SimConfig, TravelModel,
    };

    struct ShortTravel;
    impl TravelModel for ShortTravel {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _speed_mps: f32) -> Option<u32> {
            Some(if from == to { 0 } else { 2 })
        }
    }

    fn ok(out: CommandOutcome) -> CommandOutcome {
        assert!(
            !matches!(out, CommandOutcome::Rejected(_) | CommandOutcome::Refused(_)),
            "command rejected: {out:?}"
        );
        out
    }

    fn dispatch_run(sim: &mut LogisticsOrderSim, source: SiteId, sink: SiteId, quantity: u32) {
        ok(sim.apply(LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source,
            sink,
            cargo: CargoKind::new("Diesel"),
            quantity,
            priority: crate::economy::logistics::orders::model::Priority::Normal,
            vehicle_cap: Some(1),
        }));
    }

    fn tick_until_loaded(sim: &mut LogisticsOrderSim, vid: VehicleId) {
        for _ in 0..80 {
            if sim.vehicles.get(&vid).is_some_and(|vehicle| vehicle.phase.is_loaded()) {
                break;
            }
            sim.tick(&ShortTravel);
        }
        assert!(
            sim.vehicles.get(&vid).is_some_and(|vehicle| vehicle.phase.is_loaded()),
            "pickup stayed {}",
            sim.vehicles.get(&vid).map(|vehicle| vehicle.phase.label()).unwrap_or("missing")
        );
    }

    fn loaded_sim(phase: VehiclePhase, hold: bool) -> (LogisticsOrderSim, VehicleId) {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let home = SiteId(1);
        let sink = SiteId(2);
        sim.sites.insert(home, "a".into());
        sim.sites.insert(sink, "b".into());
        let vid = match sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home,
            class_mask: CargoClassMask::TANKER,
            capacity_units: 20,
            speed_mps: 10.0,
        }) {
            CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        };
        {
            let vehicle = sim.vehicles.get_mut(&vid).unwrap();
            vehicle.phase = phase;
            vehicle.signal_hold = hold;
            vehicle.stands_m = Some([32.0, 48.0]);
            vehicle.assignment = Some(Assignment {
                order: OrderId(1),
                source: home,
                sink,
                cargo: CargoKind::new("Diesel"),
                load: if phase.is_loaded() { 12 } else { 0 },
            });
        }
        (sim, vid)
    }

    fn registry() -> LogisticsSiteRegistry {
        let mut registry = LogisticsSiteRegistry::default();
        registry.travel.positions.insert(SiteId(1), [32.0, 48.0]);
        registry
    }

    #[test]
    fn phases_release_only_actual_aboard_cargo_once() {
        let inbox_count = |sim: &LogisticsOrderSim, vid: VehicleId, before: u32| {
            let mut inbox = AcceptedReleaseInbox::default();
            let cargo = CargoKind::new("Diesel");
            let xz = Vec2::new(32.0, 48.0);
            let still = sim.vehicles.get(&vid).and_then(loaded_aboard).map(|(_, load)| load).unwrap_or(0);
            if still < before {
                let mut sim = sim.clone();
                accept_vehicle_cargo_loss(&mut sim, &mut inbox, vid, &cargo, before - still, xz);
                accept_vehicle_cargo_loss(&mut sim, &mut inbox, vid, &cargo, before - still, xz);
            }
            inbox.pending
        };

        let (pickup, vid) = loaded_sim(VehiclePhase::ToPickup(Leg::new(8)), false);
        assert!(loaded_aboard(&pickup.vehicles[&vid]).is_none());
        assert!(inbox_count(&pickup, vid, 0).is_empty());

        let (returning, vid) = loaded_sim(VehiclePhase::Returning(Leg::new(8)), false);
        assert!(inbox_count(&returning, vid, 0).is_empty());

        let (parked, vid) = loaded_sim(VehiclePhase::Idle, false);
        assert!(inbox_count(&parked, vid, 0).is_empty());

        for (phase, hold) in [
            (VehiclePhase::Hauling(Leg::new(8)), false),
            (VehiclePhase::Hauling(Leg::new(8)), true),
            (VehiclePhase::Unloading(Leg::new(2)), false),
        ] {
            let (mut sim, vid) = loaded_sim(phase, hold);
            let before = loaded_aboard(&sim.vehicles[&vid]).unwrap().1;
            sim.vehicles.get_mut(&vid).unwrap().assignment.as_mut().unwrap().load = 0;
            let mut inbox = AcceptedReleaseInbox::default();
            accept_vehicle_cargo_loss(&mut sim, &mut inbox, vid, &CargoKind::new("Diesel"), before, Vec2::new(32.0, 48.0));
            accept_vehicle_cargo_loss(&mut sim, &mut inbox, vid, &CargoKind::new("Diesel"), before, Vec2::new(32.0, 48.0));
            let events = inbox.pending;
            assert_eq!(events.len(), 1, "{phase:?} hold {hold}");
            assert_eq!(events[0].receipt.accepted, 12.0);
            assert_eq!(events[0].tile, xz_to_world_tile(Vec2::new(32.0, 48.0)));
            let saved = ron::to_string(&sim.cargo_release_done).unwrap();
            let restored: std::collections::BTreeSet<VehicleId> = ron::from_str(&saved).unwrap();
            assert!(restored.contains(&vid));
            let mut again = sim.clone();
            again.cargo_release_done = restored;
            let mut inbox = AcceptedReleaseInbox::default();
            accept_vehicle_cargo_loss(&mut again, &mut inbox, vid, &CargoKind::new("Diesel"), 12, Vec2::new(32.0, 48.0));
            assert!(inbox.pending.is_empty(), "reload does not release the same cargo twice");
        }

        let registry = registry();
        let (held, vid) = loaded_sim(VehiclePhase::Hauling(Leg::new(4)), true);
        assert_eq!(vehicle_incident_xz(&held.vehicles[&vid], &registry), Some(Vec2::new(32.0, 48.0)));
        let _ = CargoClassMask::TANKER;
    }

    #[test]
    fn successive_loads_on_one_vehicle_can_release_again() {
        let mut sim = LogisticsOrderSim::new(SimConfig {
            load_ticks: 2,
            unload_ticks: 2,
            ..SimConfig::default()
        });
        let home = SiteId(1);
        let sink = SiteId(2);
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: home,
            name: "a".into(),
        }));
        ok(sim.apply(LogisticsOrderCommand::RegisterSite {
            site: sink,
            name: "b".into(),
        }));
        let vid = match ok(sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home,
            class_mask: CargoClassMask::TANKER,
            capacity_units: 20,
            speed_mps: 10.0,
        })) {
            CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        };
        sim.vehicles.get_mut(&vid).unwrap().stands_m = Some([32.0, 48.0]);
        sim.stock.entry_mut(home, &CargoKind::new("Diesel")).on_hand = 40;
        dispatch_run(&mut sim, home, sink, 12);
        tick_until_loaded(&mut sim, vid);
        let cargo = CargoKind::new("Diesel");
        let first = loaded_aboard(&sim.vehicles[&vid]).unwrap().1;
        assert_eq!(first, 12);
        sim.apply_vehicle_fire_hits(&[(vid, 0.9)], 0.55);
        assert!(sim.vehicles.contains_key(&vid), "one dump hit leaves the tanker in service");
        let mut inbox = AcceptedReleaseInbox::default();
        let mut sim_res = LogisticsOrderSimRes {
            sim: sim.clone(),
            last_outcomes: Vec::new(),
        };
        let registry = registry();
        publish_vehicle_cargo_releases(
            &mut sim_res,
            &registry,
            &mut inbox,
            &[(vid, cargo.clone(), first, Vec2::new(32.0, 48.0))],
        );
        sim = sim_res.sim;
        assert_eq!(inbox.pending.len(), 1);
        assert!(sim.cargo_release_done.contains(&vid));
        let saved = ron::to_string(&sim).unwrap();
        let restored: LogisticsOrderSim = ron::from_str(&saved).unwrap();
        assert!(restored.cargo_release_done.contains(&vid));
        let mut again = restored.clone();
        let mut inbox = AcceptedReleaseInbox::default();
        accept_vehicle_cargo_loss(&mut again, &mut inbox, vid, &cargo, first, Vec2::new(32.0, 48.0));
        assert!(inbox.pending.is_empty(), "reload does not release the same cargo twice");

        sim = restored;
        for _ in 0..80 {
            if matches!(sim.vehicles.get(&vid).map(|vehicle| &vehicle.phase), Some(VehiclePhase::Idle)) {
                break;
            }
            sim.tick(&ShortTravel);
        }
        dispatch_run(&mut sim, home, sink, 9);
        tick_until_loaded(&mut sim, vid);
        assert!(
            !sim.cargo_release_done.contains(&vid),
            "a new pickup clears the previous cargo identity"
        );
        let second = loaded_aboard(&sim.vehicles[&vid]).unwrap().1;
        assert_eq!(second, 9);
        sim.apply_vehicle_fire_hits(&[(vid, 0.9)], 0.55);
        let mut inbox = AcceptedReleaseInbox::default();
        let mut sim_res = LogisticsOrderSimRes {
            sim,
            last_outcomes: Vec::new(),
        };
        publish_vehicle_cargo_releases(
            &mut sim_res,
            &registry,
            &mut inbox,
            &[(vid, cargo, second, Vec2::new(32.0, 48.0))],
        );
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].receipt.accepted, 9.0);
        assert_eq!(inbox.pending[0].tile, xz_to_world_tile(Vec2::new(32.0, 48.0)));
    }

    #[test]
    fn fire_then_blast_accepts_one_release_at_the_loaded_pose() {
        let (mut sim, vid) = loaded_sim(VehiclePhase::Hauling(Leg::new(8)), false);
        let registry = registry();
        let before = snapshot_loaded_vehicles(
            &LogisticsOrderSimRes {
                sim: sim.clone(),
                last_outcomes: Vec::new(),
            },
            &registry,
        );
        assert_eq!(before.len(), 1);
        sim.apply_vehicle_fire_hits(&[(vid, 0.9)], 0.55);
        sim.apply_vehicle_blast_losses(&[vid]);
        let mut inbox = AcceptedReleaseInbox::default();
        let mut sim_res = LogisticsOrderSimRes {
            sim,
            last_outcomes: Vec::new(),
        };
        publish_vehicle_cargo_releases(&mut sim_res, &registry, &mut inbox, &before);
        publish_vehicle_cargo_releases(&mut sim_res, &registry, &mut inbox, &before);
        assert_eq!(inbox.pending.len(), 1);
        assert_eq!(inbox.pending[0].receipt.accepted, 12.0);
        assert_eq!(inbox.pending[0].tile, xz_to_world_tile(Vec2::new(32.0, 48.0)));
        assert!(!sim_res.sim.vehicles.contains_key(&vid));
    }
}
