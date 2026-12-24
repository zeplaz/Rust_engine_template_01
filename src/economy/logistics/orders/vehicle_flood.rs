//! Flood losses for order-sim trucks (moving, held or parked).
//!
//! Water a truck stands in wears its engine and running gear; deep or fast water sweeps it away
//! with its load. A bridge deck carries a truck above the water until the water comes over it, and
//! a section that falls takes the trucks on it along. On a washed-out road there is no footing, so
//! half the current is enough. A worn truck drives slower until it has stood at a stop for a while.
//!
//! Only real positions count (a managed trip's confirmed pose, or where the truck parked): a trip
//! without a planned road has no place on the map, so it cannot drown in a river it never touched.
//! Trains are left out for the same reason.

use bevy::prelude::*;

use super::model::{RoadTrip, Vehicle, VehicleId, VehiclePhase};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use crate::construction::bridges::{structural_current_mps, BridgeBook};
use crate::economy::logistics::road_condition::RoadConditionBook;
use crate::economy::logistics::routes::RoadSpan;
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::WaterTileProbe;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Water shallower than this (m) does nothing: it stays under the axles.
const WADE_M: f32 = 0.4;
/// Still water this deep (m) floats or drowns a truck outright.
const DROWN_M: f32 = 2.0;
/// Depth × current (m²/s) that pushes a truck off a sound road. Heavy vehicles lose their footing at
/// well above the 0.6 m²/s that moves a car.
const SWEEP_M2_S: f32 = 1.5;
/// Seconds in water just short of [`DROWN_M`] that ruin a truck.
const RUIN_S: f32 = 60.0;
/// Seconds parked at a stop that put a ruined truck right again.
pub const REPAIR_S: f32 = 240.0;
/// Share of its speed a truck about to be ruined has lost.
const WORN_SLOWDOWN: f32 = 0.6;

/// What the water does to a truck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloodEffect {
    Dry,
    /// Wear per second (1 = ruined).
    Wear(f32),
    Swept,
}

/// Effect of water `depth_m` deep running at `current_mps`; `footing`: the road under it is sound.
#[must_use]
pub fn flood_effect(depth_m: f32, current_mps: f32, footing: bool) -> FloodEffect {
    if !(depth_m >= WADE_M) {
        return FloodEffect::Dry;
    }
    let sweep = if footing { SWEEP_M2_S } else { SWEEP_M2_S * 0.5 };
    let push = depth_m * current_mps.max(0.0) / sweep;
    if depth_m >= DROWN_M || push >= 1.0 {
        return FloodEffect::Swept;
    }
    let depth = (depth_m - WADE_M) / (DROWN_M - WADE_M);
    FloodEffect::Wear(depth.max(push * 0.5) / RUIN_S)
}

/// Speed factor of a truck with this much wear.
#[must_use]
pub fn worn_speed_mul(wear: f32) -> f32 {
    1.0 - WORN_SLOWDOWN * wear.clamp(0.0, 1.0)
}

/// Where a truck really is (m), or `None` when nothing proves it.
fn real_position_m(v: &Vehicle, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    if v.unknown_legacy_held || v.mode.is_rail() {
        return None;
    }
    if let Some(trip) = &v.road_trip {
        return Some(Vec2::from(trip.confirmed_pose_m()));
    }
    let parked = matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_));
    let at_home = (v.at == v.home).then(|| registry.travel.positions.get(&v.home).copied()).flatten();
    v.stands_m.or(at_home).filter(|_| parked).map(Vec2::from)
}

/// The stretch a truck is on (tile units), and the road it belongs to.
fn stretch(trip: &RoadTrip) -> Option<(Vec2, Vec2, Option<&RoadSpan>)> {
    let ends = trip.points_m.get(trip.segment..trip.segment + 2)?;
    let tile = |p: [f32; 2]| Vec2::from(p) / TILE_METRES_GAMEPLAY;
    Some((tile(ends[0]), tile(ends[1]), trip.provenance.get(trip.segment)))
}

/// Narrow: reads water, bridges and road condition, writes the logistics sim's fleet only.
pub fn apply_order_sim_vehicle_flood_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    water: WaterTileProbe,
    bridges: Option<Res<BridgeBook>>,
    roads: Option<Res<RoadConditionBook>>,
    time: Option<Res<SimTimeMicros>>,
    mut last: Local<Option<u64>>,
) {
    let Some(now) = time.map(|t| t.0) else {
        return;
    };
    let dt_s = last.map_or(0.0, |l| now.saturating_sub(l) as f32 / 1_000_000.0).min(60.0);
    *last = Some(now);
    if dt_s <= 0.0 || !water.seeded() {
        return;
    }
    let mut hits: Vec<(VehicleId, FloodEffect)> = Vec::new();
    // Where each hit truck stood, for the loss log.
    let mut seen: Vec<(VehicleId, Vec2, f32, f32, Option<bool>)> = Vec::new();
    for (id, v) in &sim.sim.vehicles {
        let Some(at) = real_position_m(v, &registry).map(|p| p / TILE_METRES_GAMEPLAY) else {
            continue;
        };
        let tile = at.floor().as_ivec2();
        let on = v.road_trip.as_ref().and_then(stretch);
        // A truck that gave up its job on a bridge has no stretch, but the deck still carries it.
        let deck = bridges.as_deref().and_then(|book| match on {
            Some((a, b, _)) => book.deck_under(at, a, b),
            None => book.deck_at(at),
        });
        let effect = match deck {
            Some(deck) if deck.fallen => FloodEffect::Swept,
            Some(deck) => {
                let over = deck.top_m.and_then(|top| water.surface_m(tile).map(|s| s - top)).unwrap_or(0.0);
                let over = over.min(water.depth_m(tile));
                flood_effect(over, structural_current_mps(water.flow(tile).length(), over), true)
            }
            None => {
                let depth = water.depth_m(tile);
                let washed_out = on.is_some_and(|(_, _, span)| {
                    matches!(span, Some(RoadSpan::Edge { id, .. }) if roads.as_deref().is_some_and(|r| r.washed_out(*id)))
                });
                flood_effect(depth, structural_current_mps(water.flow(tile).length(), depth), !washed_out)
            }
        };
        if effect != FloodEffect::Dry {
            hits.push((*id, effect));
            seen.push((*id, at, water.depth_m(tile), water.flow(tile).length(), deck.map(|d| d.fallen)));
        }
    }
    if !hits.is_empty() || !sim.sim.vehicle_flood_wear.is_empty() {
        sim.sim.apply_vehicle_flood(&hits, dt_s);
        for (id, at, depth, flow, fallen) in seen {
            if !sim.sim.vehicles.contains_key(&id) {
                let deck = fallen.map_or("no deck", |f| if f { "fallen deck" } else { "standing deck" });
                let tile = at.floor().as_ivec2();
                info!("flood took truck {} at tile {tile} ({:.2}, {:.2}): {depth:.1} m water, flow {flow:.2}, {deck}", id.0, at.x, at.y);
            }
        }
    }
}

/// Tells the player about trucks a flood took (one line per step, however many went).
pub fn report_vehicle_flood_losses_system(
    sim: Option<Res<LogisticsOrderSimRes>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
    log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    mut told: Local<Option<u64>>,
) {
    use crate::sim::effects::{push_player_event_row, PlayerEventCategory, PlayerEventRow, PlayerEventSeverity};
    let (Some(sim), Some(mut log)) = (sim, log) else {
        return;
    };
    let lost = sim.sim.vehicles_lost_to_flood;
    let new = lost.saturating_sub(told.replace(lost).unwrap_or(0));
    if new == 0 {
        return;
    }
    push_player_event_row(
        &mut log,
        PlayerEventRow {
            tick: tick.map_or(0, |t| t.0),
            category: PlayerEventCategory::Weather,
            severity: PlayerEventSeverity::Crit,
            target_ref: format!("flood_trucks_{lost}"),
            label: format!("Flood took {new} truck{}", if new == 1 { "" } else { "s" }),
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puddles_do_nothing_deep_water_wears_and_a_current_sweeps() {
        assert_eq!(flood_effect(0.0, 9.0, true), FloodEffect::Dry);
        assert_eq!(flood_effect(0.3, 2.0, true), FloodEffect::Dry, "under the axles");
        assert_eq!(flood_effect(f32::NAN, 2.0, true), FloodEffect::Dry);
        let wear = |d, v| match flood_effect(d, v, true) {
            FloodEffect::Wear(w) => w,
            other => panic!("{other:?} at {d} m, {v} m/s"),
        };
        assert!(wear(0.5, 0.0) < wear(1.0, 0.0) && wear(1.0, 0.0) < wear(1.8, 0.0), "deeper is worse");
        assert!(wear(1.0, 0.0) * RUIN_S < 0.5, "a metre of still water leaves time to get out");
        assert_eq!(flood_effect(0.6, 3.0, true), FloodEffect::Swept, "a dam-break front");
        assert_eq!(flood_effect(2.5, 0.0, true), FloodEffect::Swept, "under water");
    }

    #[test]
    fn a_washed_out_road_gives_no_footing() {
        assert!(matches!(flood_effect(0.5, 2.0, true), FloodEffect::Wear(_)));
        assert_eq!(flood_effect(0.5, 2.0, false), FloodEffect::Swept);
    }

    #[test]
    fn wear_slows_a_truck_but_never_stops_it() {
        assert_eq!(worn_speed_mul(0.0), 1.0);
        assert!(worn_speed_mul(0.5) < 1.0 && worn_speed_mul(1.0) > 0.3 && worn_speed_mul(9.0) > 0.3);
    }
}
