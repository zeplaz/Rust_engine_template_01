//! Blast losses for order-sim vehicles (haul trucks mid-leg).
//!
//! Every detonation in `BlastCraterBook.recent` (seq cursor, hit or miss) destroys the vehicles
//! whose interpolated trip position lies where the blast is still lethal to a truck. Same
//! bookkeeping as a fire loss (cargo in flight, reservations) through
//! [`LogisticsOrderSim::apply_vehicle_blast_losses`]; the logistics sim stays the sole writer of
//! its fleet. Weaker hits break a part instead ([`super::truck_parts`]). Parked vehicles are not
//! modelled (no position of their own).

use bevy::prelude::*;

use super::model::{VehicleId, VehicleMode};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::truck_parts::TruckPart;
use super::vehicle_cargo_release::{publish_vehicle_cargo_releases, snapshot_loaded_vehicles};
use super::vehicle_fire::travel_xz;
use crate::economy::resource_flow::AcceptedReleaseInbox;
use crate::construction::{blast_radius_falloff, BlastCraterBook};

/// Effective blast damage (after falloff) that destroys a loaded or empty truck (a building needs 50).
pub const VEHICLE_BLAST_KILL_DAMAGE: f32 = 25.0;
/// Effective damage that breaks a part without destroying the truck.
pub const VEHICLE_BLAST_PART_DAMAGE: f32 = 8.0;

/// Vehicles from `positions` destroyed by one detonation.
#[must_use]
pub fn blast_victims(
    positions: &[(VehicleId, Vec2)],
    centre_m: Vec2,
    radius_m: f32,
    damage: f32,
) -> Vec<VehicleId> {
    positions
        .iter()
        .filter(|(_, at)| damage * blast_radius_falloff(at.distance(centre_m), radius_m) >= VEHICLE_BLAST_KILL_DAMAGE)
        .map(|(v, _)| *v)
        .collect()
}

/// Parts broken by detonation `seq` on trucks it damages but does not destroy. The part is picked
/// from `(seq, vehicle)`, so the same run loses the same parts.
#[must_use]
pub fn blast_part_hits(
    positions: &[(VehicleId, Vec2)],
    seq: u64,
    centre_m: Vec2,
    radius_m: f32,
    damage: f32,
) -> Vec<(VehicleId, TruckPart)> {
    positions
        .iter()
        .filter(|(_, at)| {
            let effective = damage * blast_radius_falloff(at.distance(centre_m), radius_m);
            (VEHICLE_BLAST_PART_DAMAGE..VEHICLE_BLAST_KILL_DAMAGE).contains(&effective)
        })
        .map(|(v, _)| {
            let mixed = (seq ^ (u64::from(v.0) << 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
            let part = [TruckPart::Engine, TruckPart::LeftTyres, TruckPart::RightTyres][(mixed % 3) as usize];
            (*v, part)
        })
        .collect()
}

/// Narrow: reads the crater book and the vehicle positions, writes the logistics sim's fleet only.
pub fn apply_order_sim_vehicle_blast_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    craters: Option<Res<BlastCraterBook>>,
    mut inbox: ResMut<AcceptedReleaseInbox>,
    mut cursor: Local<u64>,
) {
    let Some(craters) = craters else {
        return;
    };
    let from = *cursor;
    for &(seq, centre_m, radius_m, damage) in craters.recent.iter().filter(|(s, ..)| *s > from) {
        *cursor = (*cursor).max(seq);
        let positions: Vec<(VehicleId, Vec2)> = sim
            .sim
            .vehicles
            .iter()
            .filter_map(|(vid, v)| travel_xz(v, &registry).map(|xz| (*vid, xz)))
            .collect();
        let victims = blast_victims(&positions, centre_m, radius_m, damage);
        if !victims.is_empty() {
            let loaded = snapshot_loaded_vehicles(&sim, &registry);
            sim.sim.apply_vehicle_blast_losses(&victims);
            publish_vehicle_cargo_releases(&mut sim, &registry, &mut inbox, &loaded);
        }
        let hits = blast_part_hits(&positions, seq, centre_m, radius_m, damage);
        if !hits.is_empty() {
            sim.sim.apply_truck_part_hits(&hits);
        }
    }
}

/// Tells the player why a truck stopped or slowed (one line per step, however many were hit).
pub fn report_truck_part_losses_system(
    sim: Option<Res<LogisticsOrderSimRes>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
    log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    mut told: Local<u64>,
) {
    use crate::sim::effects::{push_player_event_row, PlayerEventCategory, PlayerEventRow, PlayerEventSeverity};
    let (Some(sim), Some(mut log)) = (sim, log) else {
        return;
    };
    let lost = sim.sim.truck_parts_lost;
    let new = lost.saturating_sub(std::mem::replace(&mut *told, lost));
    let Some((id, damage)) = sim.sim.last_truck_hit.and_then(|id| Some((id, sim.sim.truck_damage.get(&id)?))) else {
        return;
    };
    if new == 0 {
        return;
    }
    let more = if new > 1 { format!(" (+{} more parts)", new - 1) } else { String::new() };
    let what = match sim.sim.vehicles.get(&id).map(|v| v.mode) {
        Some(VehicleMode::Machine { kind, .. }) => format!("machine {} ({})", id.0, kind.label()),
        _ => format!("truck {}", id.0),
    };
    push_player_event_row(
        &mut log,
        PlayerEventRow {
            tick: tick.map_or(0, |t| t.0),
            category: PlayerEventCategory::Combat,
            severity: PlayerEventSeverity::Warn,
            target_ref: format!("blast_truck_parts_{lost}"),
            label: format!("Blast hit {what}, {}{more}", damage.label()),
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{
        Assignment, CargoClassMask, CargoKind, Leg, OrderId, OwnerId, SiteId, VehiclePhase,
    };
    use crate::economy::logistics::orders::sim::{CommandOutcome, LogisticsOrderCommand, LogisticsOrderSim, SimConfig};

    #[test]
    fn only_trucks_inside_the_lethal_core_are_victims() {
        let near = (VehicleId(1), Vec2::new(105.0, 100.0));
        let edge = (VehicleId(2), Vec2::new(190.0, 100.0));
        let far = (VehicleId(3), Vec2::new(900.0, 100.0));
        let v = blast_victims(&[near, edge, far], Vec2::new(100.0, 100.0), 100.0, 80.0);
        assert_eq!(v, vec![VehicleId(1)]);
    }

    #[test]
    fn weaker_hits_break_a_part_and_the_same_blast_breaks_the_same_one() {
        let at = [(VehicleId(1), Vec2::new(100.0, 100.0)), (VehicleId(2), Vec2::new(900.0, 100.0))];
        let hits = blast_part_hits(&at, 7, Vec2::new(100.0, 100.0), 100.0, 20.0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits, blast_part_hits(&at, 7, Vec2::new(100.0, 100.0), 100.0, 20.0));
        assert!(blast_part_hits(&at, 7, Vec2::new(100.0, 100.0), 100.0, 80.0).is_empty(), "destroyed, not damaged");
        assert!(blast_part_hits(&at, 7, Vec2::new(100.0, 100.0), 100.0, 2.0).is_empty());
    }

    #[test]
    fn a_blast_destroys_a_hauling_truck_and_its_load() {
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let (home, sink) = (SiteId(1), SiteId(2));
        sim.sites.insert(home, "a".into());
        sim.sites.insert(sink, "b".into());
        let vid = match sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 20.0,
        }) {
            CommandOutcome::CreatedVehicle(id) => id,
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
        sim.apply_vehicle_blast_losses(&[vid]);
        assert!(!sim.vehicles.contains_key(&vid));
        assert_eq!(sim.vehicles_lost_to_blast, 1);
        assert_eq!(sim.cargo_lost_to_blast, 5);
        assert_eq!(sim.vehicles_lost_to_fire, 0, "a blast loss is not counted as a fire loss");
        // A vehicle that is already gone is not counted twice.
        sim.apply_vehicle_blast_losses(&[vid]);
        assert_eq!(sim.vehicles_lost_to_blast, 1);
    }

    #[test]
    fn fuel_tanker_lethal_blast_picks_tanker_and_freight_the_same_way() {
        let tanker = (VehicleId(1), Vec2::new(104.0, 100.0));
        let freight = (VehicleId(2), Vec2::new(106.0, 100.0));
        let far = (VehicleId(3), Vec2::new(900.0, 100.0));
        let victims = blast_victims(&[tanker, freight, far], Vec2::new(100.0, 100.0), 100.0, 80.0);
        assert_eq!(victims, vec![VehicleId(1), VehicleId(2)]);
    }
}
