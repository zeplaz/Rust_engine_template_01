//! TRK-4 — presentation-only truck motion cues on the shared instanced-quad spine: road dust and a
//! brake light. Speed is read from confirmed trip travel, per order-sim tick. No sim writes.
//!
//! The rows are a function of sim time and confirmed state only, so nothing trails behind a truck
//! that stopped or left, and pause holds them. Wheel spray needs road wetness, which is not
//! published, so there is none.

use std::collections::HashMap;

use bevy::prelude::*;

use super::exhaust::EXHAUST_FAR_ZOOM_PX;
use crate::construction::SiteMaterial;
use crate::economy::logistics::orders::{LogisticsOrderSimRes, LogisticsSiteRegistry, VehicleId};
use crate::entities::components::Waypoints;
use crate::gui::{MapCameraDesiredRes, ReducedMotionSettings};
use crate::infrastructure::RoadTier;
use crate::presentation::{InDepotShed, TruckPresentation};
use crate::render::fire_vfx::pack::encode_smoke_tint;
use crate::render::fire_vfx::{GpuParticleInstance, ParticleClass, WorldFireParticleFrame};
use crate::render::pixel_world::{vehicle_draw_heading, PixelWorldRoadSurface};
use crate::render::ClimateVisualAggregate;
use crate::systems::fire::ember_physics::{FIRE_TILE_METERS, HEIGHT_TO_SCREEN};
use crate::systems::navigation::RoadVehicleKinematics;
use crate::systems::sim_control::SimTimeMicros;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Slower than this is at rest.
const REST_MPS: f32 = 0.5;
/// Braking: speed lost since the last tick, as m/s and as a share of the earlier speed.
const BRAKE_DROP_MPS: f32 = 0.5;
const BRAKE_DROP_SHARE: f32 = 0.15;
/// Mean map rain or snow above this counts as not dry.
const DRY_BELOW: f32 = 0.05;
const MAX_ROWS: usize = 240;
const PUFFS_PER_TRUCK: usize = 4;
const DUST_LIFE_S: f32 = 1.6;
const REAR_M: f32 = 4.0;
/// A truck in its lane can sit this far (tiles) outside the drawn road.
const ROAD_SLACK_TILES: f32 = 0.15;
/// Half the widest view in screen px: trucks farther out show nothing.
const VIEW_REACH_PX: f32 = 1600.0;
/// Low heat on an ember row glows red.
const BRAKE_HEAT: f32 = 0.15;

#[derive(Clone, Copy, Debug, Default)]
struct TruckMotion {
    tick: u64,
    driven_m: f64,
    speed_mps: f32,
    braking: bool,
}

/// Confirmed speed of each truck on a road trip. Sole writer: [`sample_truck_motion`].
#[derive(Resource, Default, Debug)]
pub struct TruckMotionBook {
    trucks: HashMap<VehicleId, TruckMotion>,
}

impl TruckMotionBook {
    /// Take one confirmed distance. The speed holds until the order sim ticks again.
    fn sample(&mut self, id: VehicleId, tick: u64, driven_m: f64, secs_per_tick: f32) {
        let first = TruckMotion { tick, driven_m, ..Default::default() };
        let m = self.trucks.entry(id).or_insert(first);
        if tick == m.tick {
            return;
        }
        // A loaded save or a new trip starts over.
        if tick < m.tick || driven_m < m.driven_m || secs_per_tick <= 0.0 {
            *m = first;
            return;
        }
        let speed = ((driven_m - m.driven_m) / (f64::from(secs_per_tick) * (tick - m.tick) as f64)) as f32;
        let drop = m.speed_mps - speed;
        m.braking = drop > BRAKE_DROP_MPS && drop > m.speed_mps * BRAKE_DROP_SHARE;
        m.speed_mps = speed;
        m.tick = tick;
        m.driven_m = driven_m;
    }
}

/// Read confirmed travel of road trucks. A truck with no trip is at rest.
pub fn sample_truck_motion(
    orders: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    mut book: ResMut<TruckMotionBook>,
) {
    let (Some(orders), Some(registry)) = (orders, registry) else {
        book.trucks.clear();
        return;
    };
    let sim = &orders.sim;
    let on_trip = |id: &VehicleId| {
        sim.vehicles.get(id).is_some_and(|v| !v.mode.is_rail() && v.road_trip.is_some())
    };
    book.trucks.retain(|id, _| on_trip(id));
    for (id, v) in &sim.vehicles {
        let Some(trip) = v.road_trip.as_ref().filter(|_| !v.mode.is_rail()) else { continue };
        book.sample(*id, sim.tick, trip.cumulative_driven_m(), registry.travel.seconds_per_tick);
    }
}

/// Dust tint of the road under `p` (tiles). Sealed roads, bridge decks and open ground give none.
fn dust_tint(roads: &PixelWorldRoadSurface, p: Vec2) -> Option<u8> {
    let (_, road) = roads
        .0
        .iter()
        .filter_map(|s| {
            let d = s.b - s.a;
            let t = ((p - s.a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let off = p.distance(s.a + d * t);
            (off <= s.half_width + ROAD_SLACK_TILES).then_some((off, s))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    if road.deck.is_some() {
        return None;
    }
    match road.tier {
        RoadTier::Track | RoadTier::Dirt => Some(SiteMaterial::Timber.tint_id()),
        RoadTier::Gravel => Some(SiteMaterial::Concrete.tint_id()),
        RoadTier::Paved | RoadTier::Concrete | RoadTier::Motorway => None,
    }
}

fn row_at(p_tiles: Vec2, height_m: f32, heat: f32, alpha: f32, class: f32, radius_m: f32) -> GpuParticleInstance {
    let lift = height_m * HEIGHT_TO_SCREEN / FIRE_TILE_METERS;
    GpuParticleInstance {
        world_xyz_heat: Vec4::new(p_tiles.x, p_tiles.y + lift, 1.04, heat),
        ember_class_radius_smoke: Vec4::new(alpha, class, radius_m / FIRE_TILE_METERS, lift),
    }
}

/// What the truck cues are placed from.
type CueTruck = (
    &'static TruckPresentation,
    &'static Transform,
    Option<&'static Visibility>,
    Option<&'static Waypoints>,
    Option<&'static RoadVehicleKinematics>,
);

/// Append dust and brake lights of trucks in sight, after the fire and exhaust rows.
/// Reduced motion keeps one still dust mark per truck.
pub fn append_truck_response_particles(
    trucks: Query<CueTruck, Without<InDepotShed>>,
    book: Res<TruckMotionBook>,
    roads: Option<Res<PixelWorldRoadSurface>>,
    climate: Option<Res<ClimateVisualAggregate>>,
    camera: Option<Res<MapCameraDesiredRes>>,
    sim_time: Option<Res<SimTimeMicros>>,
    motion: Option<Res<ReducedMotionSettings>>,
    frame: Option<ResMut<WorldFireParticleFrame>>,
) {
    let Some(mut frame) = frame else { return };
    if camera.as_deref().is_some_and(|c| c.scale.x < EXHAUST_FAR_ZOOM_PX) {
        return;
    }
    let still = motion.is_some_and(|m| m.enabled);
    let dry = climate.is_some_and(|c| c.mean_rain < DRY_BELOW && c.mean_snow < DRY_BELOW);
    // Wrapped to a whole number of puff lives to keep f32 precision.
    let wrap = (DUST_LIFE_S * 1_000_000.0) as u64 * 1000;
    let clock = sim_time.map_or(0.0, |t| (t.0 % wrap) as f32 / 1_000_000.0);
    let cap = frame.gpu_capacity.max(frame.instances.len());
    let cap = cap.min(frame.instances.len() + MAX_ROWS);
    let before = frame.instances.len();
    for (truck, transform, visibility, route, kin) in &trucks {
        let Some(m) = book.trucks.get(&truck.vehicle_id) else { continue };
        if m.speed_mps < REST_MPS || visibility == Some(&Visibility::Hidden) {
            continue;
        }
        let pos = transform.translation.truncate() / TILE_METRES_GAMEPLAY;
        if camera.as_deref().is_some_and(|c| {
            pos.distance(c.translation.truncate()) > VIEW_REACH_PX / c.scale.x.max(1.0)
        }) {
            continue;
        }
        let points: Vec<Vec2> = route
            .map(|w| w.points.iter().map(|p| *p / TILE_METRES_GAMEPLAY).collect())
            .unwrap_or_default();
        let ahead = vehicle_draw_heading(kin, &points, pos, false).normalize_or(Vec2::Y);
        let behind = |metres: f32| pos - ahead * (metres / TILE_METRES_GAMEPLAY);
        if m.braking && frame.instances.len() < cap {
            frame.instances.push(row_at(behind(REAR_M), 1.2, BRAKE_HEAT, 0.95, ParticleClass::Ember.as_f32(), 0.45));
        }
        let Some(tint) = roads.as_deref().filter(|_| dry).and_then(|r| dust_tint(r, pos)) else { continue };
        let heat = encode_smoke_tint(0.6, tint);
        let puffs = if still { 1 } else { PUFFS_PER_TRUCK };
        for k in 0..puffs {
            if frame.instances.len() >= cap {
                break;
            }
            let f = if still {
                0.25
            } else {
                (clock / DUST_LIFE_S + k as f32 / PUFFS_PER_TRUCK as f32).fract()
            };
            let trail = REAR_M + f * DUST_LIFE_S * m.speed_mps.min(12.0) * 0.6;
            let alpha = 0.55 * (1.0 - f) * (m.speed_mps / 8.0).min(1.0);
            frame.instances.push(row_at(behind(trail), 0.6 + 1.4 * f, heat, alpha, ParticleClass::Smoke.as_f32(), 1.0 + 2.2 * f));
        }
    }
    if frame.instances.len() > before {
        frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pixel_world::{DeckProfile, RoadSurfaceSeg};

    const ID: VehicleId = VehicleId(1);

    fn road(tier: RoadTier, deck: Option<DeckProfile>) -> PixelWorldRoadSurface {
        PixelWorldRoadSurface(vec![RoadSurfaceSeg {
            a: Vec2::new(0.0, 0.0),
            b: Vec2::new(10.0, 0.0),
            half_width: 0.3,
            deck,
            lit: false,
            tier,
            tile_a: IVec2::ZERO,
            tile_b: IVec2::new(10, 0),
            fallen: false,
        }])
    }

    fn app(roads: PixelWorldRoadSurface, speed_mps: f32, braking: bool) -> (App, Entity) {
        let mut app = App::new();
        let mut book = TruckMotionBook::default();
        book.trucks.insert(ID, TruckMotion { speed_mps, braking, ..Default::default() });
        app.insert_resource(book)
            .insert_resource(roads)
            .insert_resource(ClimateVisualAggregate::default())
            .insert_resource(WorldFireParticleFrame { gpu_capacity: 1000, ..Default::default() })
            .add_systems(Update, append_truck_response_particles);
        let at = Transform::from_xyz(5.0 * TILE_METRES_GAMEPLAY, 0.0, 2.0);
        let truck = app.world_mut().spawn((TruckPresentation { vehicle_id: ID, wagons: 0 }, at)).id();
        (app, truck)
    }

    fn rows(app: &mut App) -> usize {
        app.world_mut().resource_mut::<WorldFireParticleFrame>().instances.clear();
        app.update();
        app.world().resource::<WorldFireParticleFrame>().instances.len()
    }

    #[test]
    fn truck_speed_and_braking_come_from_confirmed_travel() {
        let mut book = TruckMotionBook::default();
        book.sample(ID, 1, 0.0, 1.0);
        book.sample(ID, 2, 10.0, 1.0);
        assert_eq!((book.trucks[&ID].speed_mps, book.trucks[&ID].braking), (10.0, false));
        book.sample(ID, 2, 10.0, 1.0);
        assert_eq!(book.trucks[&ID].speed_mps, 10.0, "no tick, as when paused: unchanged");
        book.sample(ID, 3, 14.0, 1.0);
        assert!(book.trucks[&ID].braking, "10 to 4 m/s");
        book.sample(ID, 4, 14.0, 1.0);
        assert_eq!(book.trucks[&ID].speed_mps, 0.0);
    }

    #[test]
    fn truck_dust_only_on_a_dry_unsealed_road() {
        let (mut a, _) = app(road(RoadTier::Gravel, None), 10.0, false);
        assert_eq!(rows(&mut a), PUFFS_PER_TRUCK);
        a.world_mut().resource_mut::<ClimateVisualAggregate>().mean_rain = 0.5;
        assert_eq!(rows(&mut a), 0, "raining");
        let deck = DeckProfile { ha: 1.0, top: 2.0, hb: 1.0, t0: 0.4, t1: 0.6, u0: 0.0, u1: 1.0 };
        for roads in [road(RoadTier::Paved, None), road(RoadTier::Gravel, Some(deck))] {
            assert_eq!(rows(&mut app(roads, 10.0, false).0), 0);
        }
    }

    #[test]
    fn a_slowing_truck_shows_a_brake_light_and_none_at_rest_hidden_or_removed() {
        let paved = || road(RoadTier::Paved, None);
        assert_eq!(rows(&mut app(paved(), 4.0, true).0), 1);
        assert_eq!(rows(&mut app(paved(), 0.0, true).0), 0, "at rest");
        let (mut a, truck) = app(paved(), 4.0, true);
        a.world_mut().entity_mut(truck).insert(Visibility::Hidden);
        assert_eq!(rows(&mut a), 0, "hidden");
        a.world_mut().entity_mut(truck).despawn();
        assert_eq!(rows(&mut a), 0, "removed");
    }

    #[test]
    fn reduced_motion_keeps_one_still_dust_mark() {
        let (mut a, _) = app(road(RoadTier::Dirt, None), 10.0, false);
        a.insert_resource(ReducedMotionSettings { enabled: true });
        assert_eq!(rows(&mut a), 1);
    }
}
