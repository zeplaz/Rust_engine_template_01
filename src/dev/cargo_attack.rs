//! Debug RoadLab fixture. Compare a full eastbound tanker with the same
//! journey to collect a load. Only commands and a blast intent cross into play.

use bevy::prelude::*;

use crate::construction::{BlastCraterBook, BlastIntent, BlastIntentQueue};
use crate::dev::diagnostics::VisualCaptureProbeState;
use crate::economy::logistics::orders::{
    vehicle_cargo_release::{loaded_aboard, vehicle_incident_xz},
    CargoClassMask, CargoKind, LogisticsOrderCommand, LogisticsOrderRequest, LogisticsOrderSimRes,
    LogisticsSiteRegistry, OwnerId, Priority, SiteId, VehicleId, VehiclePhase,
};
use crate::presentation::{InDepotShed, TruckPresentation};
use crate::systems::fire::contents_spill::ContentsSpillBook;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY as TILE;

#[derive(Resource)]
struct Attack {
    loaded: bool,
    /// RUST_ENGINE_CARGO_ATTACK_FUEL: any liquid cargo tag, Diesel by default.
    fuel: String,
    route: Option<(SiteId, SiteId)>,
    hit: Option<Hit>,
}

struct Hit {
    truck: VehicleId,
    at: Vec2,
    tick: u64,
    blast_losses: u64,
    cargo_losses: u64,
    previous: Option<(bool, bool, bool, u32)>,
}

pub(super) fn install(app: &mut App) {
    let loaded = match std::env::var("RUST_ENGINE_CARGO_ATTACK").as_deref() {
        Ok("loaded") => true,
        Ok("empty") => false,
        _ => return,
    };
    app.insert_resource(Attack {
        loaded,
        fuel: std::env::var("RUST_ENGINE_CARGO_ATTACK_FUEL").unwrap_or_else(|_| "Diesel".into()),
        route: None,
        hit: None,
    })
    .add_systems(
        Last,
        (request_tanker, strike, observe)
            .chain()
            .run_if(crate::scenario::road_lab_scene::road_lab_active),
    );
}

fn request_tanker(
    mut attack: ResMut<Attack>,
    registry: Res<LogisticsSiteRegistry>,
    clock: Res<SimStepClock>,
    mut orders: MessageWriter<LogisticsOrderRequest>,
    probe: Option<Res<VisualCaptureProbeState>>,
) {
    if attack.route.is_some()
        || clock.due == 0
        || probe
            .as_ref()
            .is_some_and(|p| !p.fired && p.frames_in_simulation < 280)
    {
        return;
    }
    let endpoint = |x| {
        let target = Vec2::new(x, 128.);
        registry
            .meta
            .iter()
            .filter(|(_, m)| m.owner == OwnerId::PLAYER)
            .map(|(&id, m)| (id, (Vec2::from(m.world_xz) / TILE).distance_squared(target)))
            .filter(|(_, d)| *d < 9.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    };
    let (Some(home), Some(east)) = (endpoint(128.), endpoint(236.)) else {
        return;
    };
    let (source, sink) = if attack.loaded {
        (home, east)
    } else {
        (east, home)
    };
    let cargo = CargoKind::new(&attack.fuel);
    // An empty pickup has a reservation at the remote yard, never a fabricated load.
    for command in [
        LogisticsOrderCommand::AddVehicle {
            owner: OwnerId::PLAYER,
            home,
            class_mask: CargoClassMask::TANKER,
            capacity_units: 60,
            speed_mps: 12.,
        },
        LogisticsOrderCommand::AddStock {
            site: source,
            cargo: cargo.clone(),
            amount: 60,
        },
        LogisticsOrderCommand::CreateOneOffRun {
            owner: OwnerId::PLAYER,
            source,
            sink,
            cargo,
            quantity: 60,
            priority: Priority::Critical,
            vehicle_cap: Some(1),
        },
    ] {
        orders.write(LogisticsOrderRequest(command));
    }
    attack.route = Some((source, sink));
    info!(target: "cargo_attack", "ordered tick={} loaded={} source={} sink={} {}=60",
          clock.steps, attack.loaded, source.0, sink.0, attack.fuel);
}

fn strike(
    mut attack: ResMut<Attack>,
    clock: Res<SimStepClock>,
    registry: Res<LogisticsSiteRegistry>,
    fleet: Res<LogisticsOrderSimRes>,
    drawn: Query<(&TruckPresentation, &Transform), Without<InDepotShed>>,
    mut blasts: ResMut<BlastIntentQueue>,
    probe: Option<Res<VisualCaptureProbeState>>,
) {
    let Some(route) = attack.route else { return };
    if attack.hit.is_some() || clock.due == 0 {
        return;
    }
    let frame = probe.as_ref().map_or(0, |p| p.frames_in_simulation);
    if probe.as_ref().is_some_and(|p| !p.fired && frame < 350) {
        return;
    }
    for (&id, v) in &fleet.sim.vehicles {
        let Some(a) = &v.assignment else { continue };
        if (a.source, a.sink) != route || a.cargo.as_str() != attack.fuel || a.load != 60 {
            continue;
        }
        let aboard = loaded_aboard(v).map_or(0, |(_, n)| n);
        if !matches!(
            (attack.loaded, v.phase),
            (true, VehiclePhase::Hauling(_)) | (false, VehiclePhase::ToPickup(_))
        ) {
            continue;
        }
        let Some(at) = vehicle_incident_xz(v, &registry) else {
            continue;
        };
        let tile = at / TILE;
        if tile.x < 132. {
            continue;
        }
        let Some((_, transform)) = drawn.iter().find(|(truck, _)| truck.vehicle_id == id) else {
            continue;
        };
        let rendered = transform.translation.truncate() / TILE;
        // Fixed yield in both runs. The actual blast, not the fixture, chooses victims.
        blasts.enqueue(BlastIntent {
            center_xz: at,
            radius_m: 30.,
            damage: 48.,
            penetration_m: 0.,
            source_flight: 0,
        });
        info!(target: "cargo_attack",
            "strike frame={frame} tick={} truck={} phase={} {}_aboard={} world_m={at:?} tile={tile:?} rendered_tile={rendered:?}",
            clock.steps, id.0, v.phase.label(), attack.fuel, aboard);
        attack.hit = Some(Hit {
            truck: id,
            at,
            tick: clock.steps,
            blast_losses: fleet.sim.vehicles_lost_to_blast,
            cargo_losses: fleet.sim.cargo_lost_to_blast,
            previous: None,
        });
        break;
    }
}

fn observe(
    mut attack: ResMut<Attack>,
    clock: Res<SimStepClock>,
    fleet: Res<LogisticsOrderSimRes>,
    craters: Res<BlastCraterBook>,
    spills: Res<ContentsSpillBook>,
) {
    let Some(hit) = &mut attack.hit else { return };
    let age = clock.steps.saturating_sub(hit.tick);
    if age > 30 {
        return;
    }
    let detonated = craters.recent.iter().any(|(_, at, _, _)| *at == hit.at);
    let gone = !fleet.sim.vehicles.contains_key(&hit.truck);
    let owner = crate::economy::logistics::orders::vehicle_cargo_release::vehicle_incident_owner(hit.truck);
    let incident = spills.consumed_ids.contains(&(owner, 1, 1));
    let spill = spills.spills.iter().find(|s| s.incident.owner == owner);
    let remaining = spill.map_or(0., |s| s.remaining);
    let current = (detonated, gone, incident, remaining.to_bits());
    if hit.previous == Some(current) {
        return;
    }
    hit.previous = Some(current);
    info!(target: "cargo_attack",
        "result tick={} truck={} detonated={detonated} removed={gone} fleet_blast_losses={} fleet_cargo_lost={} spill_accepted={incident} remaining={remaining} burning={} suppressed={} spill_tile={:?}",
        clock.steps, hit.truck.0,
        fleet.sim.vehicles_lost_to_blast.saturating_sub(hit.blast_losses),
        fleet.sim.cargo_lost_to_blast.saturating_sub(hit.cargo_losses),
        spill.is_some_and(|s| s.flashed), spill.is_some_and(|s| s.suppressed), spill.map(|s| s.tile));
}
