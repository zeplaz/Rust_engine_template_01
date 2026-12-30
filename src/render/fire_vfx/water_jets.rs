//! Fire engines at work: the stream from the monitor, the steam where it lands, and the beacons.
//! Read only: streams come from [`FireHoses`], places from the drawn trucks.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::pack::{encode_smoke_tint, GpuParticleInstance};
use super::particle_anim::{pack, project, FireAnim};
use crate::economy::logistics::orders::model::{MachineKind, VehicleId};
use crate::economy::logistics::orders::snapshot::MachineState;
use crate::economy::logistics::orders::LogisticsOrdersSnapshotRes;
use crate::presentation::truck_view::TruckPresentation;
use crate::render::particle_domains::EXHAUST_STEAM_TINT;
use crate::render::pixel_world::motion_still;
use crate::render::{ParticleClass, WorldFireParticleFrame};
use crate::systems::fire::ember_physics::{hash01, FIRE_TILE_METERS};
use crate::systems::fire::fire_department::{FireHoses, HoseJet};

const STREAM_DROPS: u32 = 46;
/// Speed of the water (m/s).
const STREAM_MPS: f32 = 30.0;
/// Height of the monitor on the roof (m).
const MONITOR_M: f32 = 3.0;

fn mist(at: (Vec2, f32), alpha: f32, radius_m: f32) -> GpuParticleInstance {
    pack(at, encode_smoke_tint(0.9, EXHAUST_STEAM_TINT), alpha, ParticleClass::Smoke.as_f32(), radius_m / FIRE_TILE_METERS)
}

/// Rows of one stream from `from_m` (m, on the ground under the monitor).
pub fn water_jet_rows(jet: &HoseJet, from_m: Vec2, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    let t = if anim.still { 0.0 } else { anim.time_s };
    let seed = jet.engine.0.wrapping_mul(2_654_435_761);
    let origin = from_m / FIRE_TILE_METERS;
    let way = jet.hits_m - from_m;
    let reach = way.length().max(1.0);
    let flight = reach / STREAM_MPS;
    let rise = 0.24 * reach;
    for k in 0..STREAM_DROPS {
        let f = (t / flight + k as f32 / STREAM_DROPS as f32).fract();
        // A solid stream that breaks up on its way.
        let loose = 1.6 * f * f;
        let side = way.perp() / reach * (hash01(seed, 20 + k) - 0.5) * loose;
        let z = MONITOR_M * (1.0 - f) + 4.0 * rise * f * (1.0 - f) - loose * hash01(seed, 80 + k);
        out.push(mist(project(origin, way * f + side, z.max(0.3)), 0.95 - 0.35 * f, 0.35 + 0.85 * f));
    }
    for k in 0..16 {
        let life = 1.1 + 1.3 * hash01(seed, 200 + k);
        let f = (t / life + hash01(seed, 230 + k)).fract();
        let off = Vec2::from_angle(6.3 * hash01(seed, 260 + k)) * (0.8 + 3.2 * f) + anim.wind_mps * f * life * 0.6;
        let alpha = 0.6 * (f / 0.1).min(1.0) * (1.0 - f);
        out.push(mist(project(origin, way + off, 0.6 + 6.5 * f), alpha, 1.0 + 3.0 * f));
    }
}

/// Two flashing lights over the cab.
fn beacon_rows(at_m: Vec2, id: VehicleId, anim: &FireAnim, out: &mut Vec<GpuParticleInstance>) {
    for k in 0..2u32 {
        let beat = anim.time_s * 2.2 + 0.5 * k as f32 + 0.37 * id.0 as f32;
        let on = if anim.still { 0.4 } else { (1.0 - 3.0 * beat.fract()).max(0.0) };
        if on > 0.0 {
            let side = Vec2::new(0.8 * (k as f32 * 2.0 - 1.0), 0.0);
            out.push(pack(project(at_m / FIRE_TILE_METERS, side, 3.2), 0.0, on, ParticleClass::Ember.as_f32(), 1.1 / FIRE_TILE_METERS));
        }
    }
}

/// Append streams and beacons (after the hot equipment).
pub fn append_water_jet_particles(
    time: Res<Time>,
    climate: Option<Res<crate::render::ClimateVisualAggregate>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    hoses: Option<Res<FireHoses>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    trucks: Query<(&TruckPresentation, &Transform)>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    let Some(snapshot) = snapshot else { return };
    let out_now = |s: MachineState| matches!(s, MachineState::Outbound | MachineState::OnSite);
    let engines: Vec<VehicleId> = snapshot
        .0
        .machines
        .iter()
        .filter(|m| m.kind == MachineKind::FireEngine && out_now(m.state))
        .map(|m| m.id)
        .collect();
    let jets = hoses.as_deref().map_or(&[][..], |h| h.0.as_slice());
    if engines.is_empty() && jets.is_empty() {
        return;
    }
    let anim = FireAnim {
        time_s: time.elapsed_secs(),
        wind_mps: climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps),
        still: motion_still(motion.as_deref()),
    };
    let drawn: BTreeMap<VehicleId, Vec2> =
        trucks.iter().filter(|(t, _)| engines.contains(&t.vehicle_id)).map(|(t, at)| (t.vehicle_id, at.translation.truncate())).collect();
    let mut rows = Vec::new();
    for jet in jets {
        water_jet_rows(jet, drawn.get(&jet.engine).copied().unwrap_or(jet.from_m), &anim, &mut rows);
    }
    for (id, at) in &drawn {
        beacon_rows(*at, *id, &anim, &mut rows);
    }
    frame.instances.extend_from_slice(&rows);
    frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire_vfx::particle_anim::particle_ground_and_height_m;
    use crate::systems::fire::fire_department::FireTargetKind;

    #[test]
    fn a_stream_arcs_from_the_engine_to_what_it_hits() {
        let (from, hits) = (Vec2::new(100.0, 100.0), Vec2::new(150.0, 100.0));
        let jet = HoseJet { engine: VehicleId(3), from_m: from, hits_m: hits, kind: FireTargetKind::Pool, secs: 1.0 };
        let mut out = Vec::new();
        water_jet_rows(&jet, from, &FireAnim { time_s: 2.0, wind_mps: Vec2::ZERO, still: false }, &mut out);
        let stream: Vec<(f32, f32)> = out[..STREAM_DROPS as usize]
            .iter()
            .map(|r| particle_ground_and_height_m(r))
            .map(|(at, z)| (at.x * FIRE_TILE_METERS, z))
            .collect();
        assert!(stream.iter().any(|(x, _)| *x < 106.0) && stream.iter().any(|(x, _)| *x > 144.0));
        let top = stream.iter().map(|(_, z)| *z).fold(0.0, f32::max);
        assert!(top > 8.0 && top < 25.0, "{top}");
    }
}
