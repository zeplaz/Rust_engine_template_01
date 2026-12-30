//! FIRE-ENTITY-1 — order-sim vehicle heat samples (not presentation trucks).

use bevy::prelude::*;

use crate::systems::fire::entity_exposure::{
    build_heat_index, sample_heat_at_tile, xz_to_world_tile, FireEntityExposureStats,
};
use crate::systems::fire::ChunkFireOverlay;
use crate::systems::weather::ChunkWeather;
use crate::terrain::fire::TRUCK_FIRE_SUSCEPTIBILITY;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};

use super::model::{MachineKind, Vehicle, VehicleId, VehicleMode};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::vehicle_cargo_release::{
    publish_vehicle_cargo_releases, snapshot_loaded_vehicles, vehicle_incident_xz,
};
use crate::economy::resource_flow::AcceptedReleaseInbox;

/// Share of the heat round a fire engine that reaches it: it lasts in a fire, though not for good.
const FIRE_ENGINE_HEAT_SHARE: f32 = 0.2;

/// World xz (m) of a vehicle that is mid-leg on a haul (interpolated along its trip); `None` when
/// it is parked or its sites have no position.
pub(super) fn travel_xz(v: &Vehicle, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    vehicle_incident_xz(v, registry).or_else(|| super::stuck_watchdog::vehicle_trip_position_m(v, None, registry))
}

/// Sample heat at mid-leg vehicles and apply delay → cargo → fleet ladder inside the sim.
pub fn apply_order_sim_vehicle_fire_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    mut inbox: ResMut<AcceptedReleaseInbox>,
    mut stats: Option<ResMut<FireEntityExposureStats>>,
    chunks: Query<(
        &Chunk,
        &ChunkCellMatrix,
        &ChunkFireOverlay,
        Option<&ChunkWeather>,
    )>,
) {
    let index = build_heat_index(chunks.iter());
    if index.is_empty() {
        return;
    }
    let mut hits: Vec<(VehicleId, f32)> = Vec::new();
    for (vid, v) in &sim.sim.vehicles {
        let Some(xz) = travel_xz(v, &registry) else {
            continue;
        };
        let tile = xz_to_world_tile(xz);
        let (heat, _) = sample_heat_at_tile(&index, tile);
        // A crew keeps its own engine wet.
        let engine = matches!(v.mode, VehicleMode::Machine { kind: MachineKind::FireEngine, .. });
        let heat = if engine { heat * FIRE_ENGINE_HEAT_SHARE } else { heat };
        if heat >= 0.06 {
            hits.push((*vid, heat));
        }
    }
    if hits.is_empty() {
        return;
    }
    let before_d = sim.sim.fire_delayed_trips;
    let before_l = sim.sim.vehicles_lost_to_fire;
    let before_c = sim.sim.cargo_lost_to_fire;
    let loaded = snapshot_loaded_vehicles(&sim, &registry);
    sim.sim
        .apply_vehicle_fire_hits(&hits, TRUCK_FIRE_SUSCEPTIBILITY);
    publish_vehicle_cargo_releases(&mut sim, &registry, &mut inbox, &loaded);
    if let Some(ref mut s) = stats {
        s.vehicles_delayed = s
            .vehicles_delayed
            .saturating_add(sim.sim.fire_delayed_trips.saturating_sub(before_d));
        s.vehicles_lost_to_fire = s
            .vehicles_lost_to_fire
            .saturating_add(sim.sim.vehicles_lost_to_fire.saturating_sub(before_l));
        s.cargo_lost_to_fire = s
            .cargo_lost_to_fire
            .saturating_add(sim.sim.cargo_lost_to_fire.saturating_sub(before_c));
    }
}

/// Notes which wrecks still lie in a fire: no crew is sent to those.
pub fn mark_hot_wrecks_system(
    mut res: ResMut<LogisticsOrderSimRes>,
    chunks: Query<(&Chunk, &ChunkCellMatrix, &ChunkFireOverlay, Option<&ChunkWeather>)>,
) {
    if res.sim.wrecks.is_empty() && res.sim.road_wrecks.hot.is_empty() {
        return;
    }
    let index = build_heat_index(chunks.iter());
    let burning = |at: Vec2| sample_heat_at_tile(&index, xz_to_world_tile(at)).0 >= 0.06;
    let hot = res.sim.wrecks.values().filter(|w| burning(w.place_m())).map(|w| w.id).collect();
    if res.sim.road_wrecks.hot != hot {
        res.sim.road_wrecks.hot = hot;
    }
}

#[cfg(test)]
mod tests {
    use crate::economy::logistics::orders::model::{
        Assignment, CargoClassMask, CargoKind, Leg, OrderId, OwnerId, SiteId, VehiclePhase,
    };
    use crate::economy::logistics::orders::sim::{LogisticsOrderSim, SimConfig};

    #[test]
    fn heat_delays_then_destroys_vehicle() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let owner = OwnerId::PLAYER;
        let home = SiteId(1);
        let sink = SiteId(2);
        sim.sites.insert(home, "a".into());
        sim.sites.insert(sink, "b".into());
        let vid = match sim.apply(crate::economy::logistics::orders::sim::LogisticsOrderCommand::AddVehicle {
            owner,
            home,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 20.0,
        }) {
            crate::economy::logistics::orders::sim::CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        };
        {
            let v = sim.vehicles.get_mut(&vid).unwrap();
            v.phase = VehiclePhase::Hauling(Leg::new(20));
            v.assignment = Some(Assignment {
                order: OrderId(1),
                source: home,
                sink,
                cargo: CargoKind::new("steel"),
                load: 5,
            });
        }
        for _ in 0..8 {
            sim.apply_vehicle_fire_hits(&[(vid, 0.9)], 0.55);
        }
        assert!(sim.fire_delayed_trips > 0);
        assert!(
            sim.vehicles_lost_to_fire > 0 || !sim.vehicles.contains_key(&vid),
            "vehicle should be delayed and eventually lost under sustained heat"
        );
    }

    #[test]
    fn mild_heat_does_not_pin_the_leg() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let owner = OwnerId::PLAYER;
        let home = SiteId(1);
        let sink = SiteId(2);
        sim.sites.insert(home, "a".into());
        sim.sites.insert(sink, "b".into());
        let vid = match sim.apply(crate::economy::logistics::orders::sim::LogisticsOrderCommand::AddVehicle {
            owner,
            home,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 20.0,
        }) {
            crate::economy::logistics::orders::sim::CommandOutcome::CreatedVehicle(id) => id,
            other => panic!("{other:?}"),
        };
        {
            let v = sim.vehicles.get_mut(&vid).unwrap();
            v.phase = VehiclePhase::Hauling(Leg::new(40));
            v.assignment = Some(Assignment {
                order: OrderId(1),
                source: home,
                sink,
                cargo: CargoKind::new("ammo"),
                load: 5,
            });
        }
        // exposure 0.10: under 1/3, so the following tick's -1 still moves the truck.
        sim.apply_vehicle_fire_hits(&[(vid, 0.2)], 0.5);
        let leg = match sim.vehicles.get(&vid).unwrap().phase {
            VehiclePhase::Hauling(l) => l,
            other => panic!("{other:?}"),
        };
        assert_eq!(leg.remaining, 40);
        assert_eq!(sim.fire_delayed_trips, 0);
    }
}
