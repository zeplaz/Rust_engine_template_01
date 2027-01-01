//! Presentation entities for logistics trucks — read [`LogisticsOrderSimRes`], never write sim.

use crate::construction::site_staging::{yard_loop, yard_way_out, YardExit};
use std::collections::HashMap;

use bevy::prelude::*;

use crate::economy::logistics::orders::fire_station::StationBays;
use crate::economy::logistics::orders::wrecks::RoadWrecks;
use crate::economy::logistics::orders::{
    CargoClassMask, LogisticsOrderSimRes, LogisticsSiteRegistry, MachineKind, SiteId, VehicleId, VehicleMode,
    VehiclePhase,
};
use crate::entities::components::Waypoints;
use crate::presentation::vehicle_atlas::{
    apply_vehicle_sprite as apply_atlas_sprite, damaged_sprite_tint, sprite_size_for_family, VehicleAtlasCatalog,
    VehicleLightingKey, VehicleLoadKey,
};
use crate::presentation::vehicle_grammar::VehicleGrammarRegistryRes;
use crate::presentation::vehicle_roles::{VehicleRole, VehicleRoleTable};
use crate::presentation::visual_asm::{VisualActionPhase, VisualActionState};
use crate::systems::navigation::{
    eased_heading, eased_pose, point_along_polyline, truck_leg_key, RoadVehicleKinematics, TruckMotionLeg,
};
use crate::systems::sim_control::SimTimeMicros;

/// Sideways distance (metres) of a moving truck from its route centre line: right-hand lane.
const TRUCK_LANE_OFFSET_M: f32 = crate::economy::logistics::orders::wrecks::LANE_M;
/// Nose-to-nose spacing (m) of trucks drawn on the same leg: one truck (~8 m) plus a gap.
const TRUCK_FOLLOW_GAP_M: f32 = 13.0;
/// Parking spacing (m) for trucks standing at the same spot: across and back.
const PARK_SLOT_ACROSS_M: f32 = 6.0;
const PARK_SLOT_BACK_M: f32 = 11.0;
/// How far (m) a truck unloading at the end of its drive pulls over from the road's centre line.
const PULL_OVER_M: f32 = 10.0;
/// Speed (m per sim second) a broken-down truck is drawn moving onto the verge and back.
const VERGE_PULL_MPS: f32 = 2.5;
/// Centre to nose or tail of a truck (m): the verge must be clear over its whole length.
const TRUCK_HALF_LENGTH_M: f32 = 4.0;
/// Shallowest water (m) that makes the verge too wet to stand on.
const VERGE_WET_M: f32 = 0.05;
/// Trucks abreast on the roadside: a fourth would stand past the one-tile road verge.
const ROADSIDE_ROW: usize = 3;
/// Parking places tried at one spot before the queue forms in the lane.
const STAND_SLOTS: usize = ROADSIDE_ROW * 8;
/// Columns of a site-point parking row, in [`PARK_SLOT_ACROSS_M`]: the first truck keeps the point.
const PARK_COLUMNS: [f32; 4] = [0.0, 1.0, -1.0, 2.0];

/// Parking place each standing truck holds: (spot, rounded to 1 m; slot number there).
type StandSlots = HashMap<VehicleId, ((i64, i64), usize)>;

/// Where one truck is drawn this frame, before spacing (presentation only).
#[derive(Clone, Debug)]
struct Placed {
    entity: Entity,
    id: VehicleId,
    /// Route centre-line point (m), no lane offset.
    at: Vec2,
    heading: Vec2,
    is_rail: bool,
    /// Confirmed managed road trips are spaced by the sim (one truck at a time out of a site);
    /// drawing must not push them back along the road, or they would jump on arrival.
    confirmed: bool,
    /// In a yard bay or the shed last frame: takes no place beside the road.
    off_road: bool,
    /// Broken down and unable to move: nobody queues behind it.
    stopped: bool,
    /// Moving on a leg: (leg key, metres along `route`).
    along: Option<(u64, f32)>,
    route: Vec<Vec2>,
}

/// Point `along_m` metres along `route` (m); before the start it extends back along the first
/// stretch, so a queue of trucks waiting to set off lines up behind the start instead of on it.
/// Eased through bends like every truck drawn on a route.
fn point_on_route(route: &[Vec2], along_m: f32) -> Option<(Vec2, Vec2)> {
    let total = crate::systems::navigation::polyline_length(route);
    if route.len() < 2 || total < 1e-3 {
        return None;
    }
    if along_m < 0.0 {
        let dir = route.iter().skip(1).map(|p| *p - route[0]).find(|d| d.length_squared() > 1e-6)?.normalize();
        return Some((route[0] + dir * along_m, dir));
    }
    eased_pose(route, (along_m / total).clamp(0.0, 1.0))
}

/// Spread trucks that would be drawn on top of each other (presentation only, sim untouched):
/// trucks on the same leg keep [`TRUCK_FOLLOW_GAP_M`] nose to nose (the one behind holds back,
/// queueing behind the start if need be); trucks standing at the same point park in a grid.
/// A standing truck keeps its slot in `slots`; new ones take the first free, ties by vehicle id.
/// Nobody is moved into water: `dry(tile)`.
fn space_out(placed: &mut [Placed], slots: &mut StandSlots, dry: impl Fn(IVec2) -> bool) {
    // Moving: per leg, front truck first.
    let mut by_leg: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, p) in placed.iter().enumerate() {
        if let Some((key, _)) = p.along {
            if !p.is_rail && !p.confirmed && !p.stopped {
                by_leg.entry(key).or_default().push(i);
            }
        }
    }
    let mut legs: Vec<_> = by_leg.into_values().collect();
    legs.sort_by_key(|v| v.iter().map(|i| placed[*i].id.0).min());
    for mut idx in legs {
        idx.sort_by(|a, b| {
            let (fa, fb) = (placed[*a].along.map_or(0.0, |x| x.1), placed[*b].along.map_or(0.0, |x| x.1));
            fb.total_cmp(&fa).then(placed[*a].id.0.cmp(&placed[*b].id.0))
        });
        let mut limit = f32::INFINITY;
        for i in idx {
            let Some((key, along)) = placed[i].along else { continue };
            let mut held = along.min(limit);
            // Behind the start the line runs off the route: only as far back as the ground is dry.
            while held < 0.0
                && point_on_route(&placed[i].route, held)
                    .is_some_and(|(p, h)| !verge_has_room(in_lane(p, h), h, &[], &dry))
            {
                held = (held + TRUCK_FOLLOW_GAP_M * 0.5).min(0.0);
            }
            limit = held - TRUCK_FOLLOW_GAP_M;
            if held < along - 1e-3 {
                if let Some((p, h)) = point_on_route(&placed[i].route, held) {
                    placed[i].at = p;
                    placed[i].heading = h;
                    placed[i].along = Some((key, held));
                }
            }
        }
    }
    // Standing: group by point (1 m), park in rows behind the first.
    let mut by_spot: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in placed.iter().enumerate() {
        if p.along.is_none() && !p.is_rail && !p.confirmed && !p.off_road {
            by_spot.entry((p.at.x.round() as i64, p.at.y.round() as i64)).or_default().push(i);
        }
    }
    let held = std::mem::take(slots);
    for (spot, mut idx) in by_spot {
        idx.sort_by_key(|i| placed[*i].id.0);
        let mut taken = std::collections::HashSet::new();
        let kept: Vec<Option<usize>> = idx
            .iter()
            .map(|i| {
                let p = &placed[*i];
                let (at, k) = *held.get(&p.id)?;
                (at == spot && stand_place(p.at, p.heading, k, &dry).is_some() && taken.insert(k)).then_some(k)
            })
            .collect();
        for (i, kept) in idx.into_iter().zip(kept) {
            let p = &mut placed[i];
            let free = || (0..).find(|k| !taken.contains(k) && stand_place(p.at, p.heading, *k, &dry).is_some());
            let Some(k) = kept.or_else(free) else { continue };
            taken.insert(k);
            slots.insert(p.id, (spot, k));
            p.at = stand_place(p.at, p.heading, k, &dry).unwrap_or(p.at);
        }
    }
}

/// Parking place `k` for a truck standing at `at` (m); `None` where that ground is under water.
/// Beside a road (`dir` set, `at` already pulled over) places line up along it, never across it.
/// Past [`STAND_SLOTS`] the queue stands in the lane behind, closing up where that runs into water.
fn stand_place(at: Vec2, dir: Vec2, k: usize, dry: &impl Fn(IVec2) -> bool) -> Option<Vec2> {
    let fits = |p: Vec2| verge_has_room(p, dir, &[], dry);
    if let Some(n) = k.checked_sub(STAND_SLOTS) {
        if dir == Vec2::ZERO {
            return Some(at);
        }
        let lane = at - right_of(dir) * (PULL_OVER_M - TRUCK_LANE_OFFSET_M);
        let queued = lane - dir * (n as f32 * PARK_SLOT_BACK_M);
        return Some(if fits(queued) { queued } else { lane });
    }
    let place = if dir == Vec2::ZERO {
        let (col, row) = (PARK_COLUMNS[k % PARK_COLUMNS.len()], (k / PARK_COLUMNS.len()) as f32);
        // The first truck keeps the site's own point, even on a bridge works.
        if k == 0 {
            return Some(at);
        }
        at + Vec2::new(col * PARK_SLOT_ACROSS_M, -row * PARK_SLOT_BACK_M)
    } else {
        let (col, row) = ((k % ROADSIDE_ROW) as f32, (k / ROADSIDE_ROW) as f32);
        at + right_of(dir) * (col * PARK_SLOT_ACROSS_M) - dir * (row * PARK_SLOT_BACK_M)
    };
    fits(place).then_some(place)
}

/// Marks a presentation proxy for one order-sim vehicle.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TruckPresentation {
    pub vehicle_id: VehicleId,
    /// Wagons behind the engine for a train (RD-7); 0 for a truck.
    pub wagons: u8,
}

/// U-2: PixelWorld voxel-instance identity for this truck (family × mesh state).
/// Kept beside [`TruckPresentation`] so the presentation marker stays `Copy`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct TruckVoxelDraw {
    pub family_id: String,
    pub state: super::VehicleMeshState,
    /// Lost parts that change the body.
    pub damage: super::vehicle_voxel_mesher::DamageLook,
}

#[derive(Resource, Default)]
pub struct TruckPresentationIndex {
    pub by_vehicle: HashMap<VehicleId, Entity>,
    stand_slots: StandSlots,
}

fn site_xz(registry: &LogisticsSiteRegistry, site: SiteId) -> Option<Vec2> {
    if let Some(p) = registry.travel.positions.get(&site) {
        return Some(Vec2::new(p[0], p[1]));
    }
    registry
        .meta
        .get(&site)
        .map(|m| Vec2::new(m.world_xz[0], m.world_xz[1]))
}

/// Farthest a truck's last route end may lie from its site and still be where it stands there (m):
/// unload tiles sit on the site's footprint, apron, staging pad or the near bank.
const PARKED_AT_ROUTE_END_M: f32 = 32.0 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Where a truck standing at the site at `site_xz` (m) is drawn: the end of the route it drove in
/// on (`route_m`, the last leg's polyline) when that ended at this site, else the site's point.
#[must_use]
fn parked_xz(site_xz: Vec2, route_m: &[Vec2]) -> Vec2 {
    route_m
        .last()
        .copied()
        .filter(|end| end.distance(site_xz) <= PARKED_AT_ROUTE_END_M)
        .unwrap_or(site_xz)
}

/// Right-hand side of a heading.
pub(super) fn right_of(dir: Vec2) -> Vec2 {
    Vec2::new(dir.y, -dir.x)
}

/// Place in the right-hand lane beside `at` on the route's centre line.
fn in_lane(at: Vec2, heading: Vec2) -> Vec2 {
    at + right_of(heading) * TRUCK_LANE_OFFSET_M
}

/// Where a standing truck is drawn and which way it faces: pulled over beside the road it drove in
/// on, clear of the lane, or on the site's own point (no heading) when it did not drive in.
#[must_use]
fn parked_pose(site_xz: Vec2, route_m: &[Vec2]) -> (Vec2, Vec2) {
    let at = parked_xz(site_xz, route_m);
    match point_on_route(route_m, crate::systems::navigation::polyline_length(route_m)) {
        Some((end, dir)) if end.distance(at) < 0.1 => (at + right_of(dir) * PULL_OVER_M, dir),
        _ => (at, Vec2::ZERO),
    }
}

/// The same, on the lane that work on the road has closed when it stands there.
fn standing_pose(site_xz: Vec2, route_m: &[Vec2], roads: &RoadWrecks) -> (Vec2, Vec2) {
    roads.closed_lane(parked_xz(site_xz, route_m)).unwrap_or_else(|| parked_pose(site_xz, route_m))
}

fn phase_to_visual(phase: &VehiclePhase) -> VisualActionPhase {
    match phase {
        VehiclePhase::Idle => VisualActionPhase::Idle,
        VehiclePhase::Loading(_) | VehiclePhase::Unloading(_) => VisualActionPhase::Work,
        VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) | VehiclePhase::Returning(_) => VisualActionPhase::Move,
    }
}

/// Where a truck off the road stands: its site, or the spot it stopped at when that site vanished.
fn standing_xz(v: &crate::economy::logistics::orders::Vehicle, registry: &LogisticsSiteRegistry) -> Option<Vec2> {
    let site = site_xz(registry, v.at)?;
    Some(v.stands_away_from(site.to_array()).map_or(site, Vec2::from_array))
}

fn truck_world_xz(
    v: &crate::economy::logistics::orders::Vehicle,
    registry: &LogisticsSiteRegistry,
) -> Option<Vec2> {
    if v.unknown_legacy_held { return None; }
    if let Some(trip) = &v.road_trip {
        let p = trip.confirmed_pose_m();
        return Some(Vec2::new(p[0], p[1]));
    }
    let at = standing_xz(v, registry)?;
    match &v.phase {
        VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_) => Some(at),
        VehiclePhase::ToPickup(leg) => {
            let Some(a) = v.assignment.as_ref() else {
                return Some(at);
            };
            let dest = site_xz(registry, a.source)?;
            Some(at.lerp(dest, leg.fraction()))
        }
        VehiclePhase::Hauling(leg) => {
            let Some(a) = v.assignment.as_ref() else {
                return Some(at);
            };
            let dest = site_xz(registry, a.sink)?;
            Some(at.lerp(dest, leg.fraction()))
        }
        VehiclePhase::Returning(leg) => Some(at.lerp(site_xz(registry, v.mode.drive_goal(v.home))?, leg.fraction())),
    }
}

fn load_key(phase: &VehiclePhase) -> VehicleLoadKey {
    if phase.is_loaded() {
        VehicleLoadKey::Full
    } else {
        VehicleLoadKey::Empty
    }
}

fn voxel_mesh_state(load: VehicleLoadKey, lighting: VehicleLightingKey) -> super::VehicleMeshState {
    match (lighting, load) {
        (VehicleLightingKey::Night, VehicleLoadKey::Full) => super::VehicleMeshState::NightFull,
        (VehicleLightingKey::Night, VehicleLoadKey::Empty) => super::VehicleMeshState::Night,
        (VehicleLightingKey::Midday, VehicleLoadKey::Full) => super::VehicleMeshState::Full,
        (VehicleLightingKey::Midday, VehicleLoadKey::Empty) => super::VehicleMeshState::Empty,
    }
}

/// Job a vehicle of the order sim is drawn for, by its mode, cargo class and load capacity.
pub(super) fn truck_role(is_rail: bool, class_mask: CargoClassMask, capacity_units: u32) -> VehicleRole {
    if is_rail {
        VehicleRole::RailEngine
    } else if class_mask == CargoClassMask::TANKER {
        VehicleRole::CargoTanker
    } else if capacity_units >= 40 {
        VehicleRole::Passenger
    } else if capacity_units >= 20 {
        VehicleRole::CargoHeavy
    } else {
        VehicleRole::CargoLight
    }
}

/// A machine is drawn with its own role.
pub(super) fn machine_role(mode: VehicleMode) -> Option<VehicleRole> {
    let VehicleMode::Machine { kind, .. } = mode else {
        return None;
    };
    Some(match kind {
        MachineKind::Dozer => VehicleRole::MachineDozer,
        MachineKind::Excavator => VehicleRole::MachineExcavator,
        MachineKind::Loader => VehicleRole::MachineLoader,
        MachineKind::Grader => VehicleRole::MachineGrader,
        MachineKind::Roller => VehicleRole::MachineRoller,
        MachineKind::FireEngine => VehicleRole::FireEngine,
    })
}

/// Family of the 2D picture and its size. A train keeps the default family there.
fn flat_family<'a>(role: VehicleRole, atlas: &'a VehicleAtlasCatalog, roles: &'a VehicleRoleTable) -> &'a str {
    if role == VehicleRole::RailEngine {
        &atlas.default_family
    } else {
        roles.family(role)
    }
}

/// Sync presentation proxies from order-sim (sole writer of truck entities).
/// What a truck's sprite is picked and lit by (vehicle art, read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct TruckArt<'w> {
    atlas: Res<'w, VehicleAtlasCatalog>,
    grammar: Res<'w, VehicleGrammarRegistryRes>,
    roles: Res<'w, VehicleRoleTable>,
    day_clock: Option<Res<'w, crate::systems::sim_control::SimDayClock>>,
}

pub fn sync_truck_presentation(
    mut commands: Commands,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    art: TruckArt,
    water: crate::systems::water::WaterTileProbe,
    mut index: ResMut<TruckPresentationIndex>,
    mut q: Query<(
        &TruckPresentation,
        &mut Transform,
        &mut VisualActionState,
        &mut Sprite,
        &Waypoints,
        &TruckMotionLeg,
        Option<&YardDrive>,
        Has<InDepotShed>,
        &mut VergePull,
    )>,
    mut voxels: Query<&mut TruckVoxelDraw>,
) {
    let Some(sim) = sim else {
        return;
    };
    let Some(registry) = registry else {
        return;
    };
    let TruckArt { atlas, grammar, roles, day_clock } = art;

    let live: std::collections::HashSet<VehicleId> = sim.sim.vehicles.iter().filter_map(|(id, v)| (!v.unknown_legacy_held).then_some(*id)).collect();
    // V2 night lighting driver — same sim-day sinusoid as map clear / voxel sun.
    let lighting = match day_clock.as_deref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t) < 0.35 =>
        {
            VehicleLightingKey::Night
        }
        _ => VehicleLightingKey::Midday,
    };

    // Despawn stale
    let stale: Vec<VehicleId> = index
        .by_vehicle
        .keys()
        .copied()
        .filter(|id| !live.contains(id))
        .collect();
    for id in stale {
        if let Some(e) = index.by_vehicle.remove(&id) {
            commands.entity(e).despawn();
        }
    }

    let mut placed: Vec<Placed> = Vec::new();
    for (id, v) in &sim.sim.vehicles {
        let Some(xz) = truck_world_xz(v, &registry) else {
            continue;
        };
        let phase = if v.road_trip.as_ref().is_some_and(|t| t.is_held()) {
            VisualActionPhase::Idle
        } else {
            phase_to_visual(&v.phase)
        };
        let nav_driven = matches!(
            v.phase,
            VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) | VehiclePhase::Returning(_)
        );
        let is_rail = v.mode.is_rail();
        let role = machine_role(v.mode).unwrap_or_else(|| truck_role(is_rail, v.class_mask, v.capacity_units));
        let family = flat_family(role, &atlas, &roles);
        let load = load_key(&v.phase);
        let look = sim.sim.truck_damage.get(id).map(super::vehicle_voxel_mesher::DamageLook::from).unwrap_or_default();
        let voxel_family = roles.family(role);
        let state = voxel_mesh_state(load, lighting);
        let sprite_size = sprite_size_for_family(family, &grammar.registry);

        if let Some(&e) = index.by_vehicle.get(id) {
            // Updated in place, so no new name is allocated for every truck every frame.
            if let Ok(mut draw) = voxels.get_mut(e) {
                if draw.family_id != voxel_family {
                    voxel_family.clone_into(&mut draw.family_id);
                }
                draw.state = state;
                draw.damage = look.mesh_key();
            } else {
                commands.entity(e).insert(TruckVoxelDraw {
                    family_id: voxel_family.to_owned(),
                    state,
                    damage: look.mesh_key(),
                });
            }
            if let Ok((_, mut tf, mut vis, mut sprite, wp, leg, drive, in_shed, _)) = q.get_mut(e) {
                let on_leg = nav_driven
                    .then(|| {
                        (leg.leg_key == truck_leg_key(v) && wp.points.len() >= 2)
                            .then_some(if v.road_trip.is_some() { leg.shown_fraction } else { leg.draw_fraction })
                    })
                    .flatten();
                // A train's engine stays on the rails its wagons follow; trucks ease through bends.
                let driven = on_leg.and_then(|f| {
                    if is_rail { point_along_polyline(&wp.points, f) } else { eased_pose(&wp.points, f) }
                });
                // With the nav layer on, a truck without a planned route (not planned yet, or no
                // way there) waits at its origin site: the site-to-site lerp drew it gliding in a
                // straight line over rivers and hills. A truck standing at a site (loading,
                // unloading, idle) stands where its last leg ended — the tile it pulled up on — not
                // on the site's registered point, which for a bridge line's works is mid-river.
                let confirmed = v.road_trip.as_ref();
                let (pos, heading) = confirmed.map(|trip| {
                    let route: Vec<Vec2> = trip.points_m.iter().map(|p| Vec2::new(p[0], p[1])).collect();
                    // Drawn between sim steps on the same line; the bare confirmed place until the
                    // proxy has taken up this trip's route.
                    let (at, dir) = match driven.filter(|_| wp.points == route) {
                        Some((at, _)) => (at, eased_heading(&route, leg.shown_fraction)),
                        None => (xz, eased_heading(&route, trip.fraction())),
                    };
                    // Queued to pull out: beside the road, not all on the gate's one point.
                    if trip.waiting_to_pull_out() { (at + right_of(dir) * PULL_OVER_M, dir) } else { (at, dir) }
                }).or(driven).unwrap_or_else(|| {
                    let at = standing_xz(v, &registry).unwrap_or(xz);
                    if nav_driven { (at, Vec2::ZERO) } else { standing_pose(at, &wp.points, &sim.sim.road_wrecks) }
                });
                let along = driven.filter(|_| !confirmed.is_some_and(|t| t.waiting_to_pull_out())).is_some().then(|| {
                    let len = crate::systems::navigation::polyline_length(&wp.points);
                    (leg.leg_key, on_leg.unwrap_or(0.0) * len)
                });
                // Written after the spacing pass below (trucks must not be drawn on each other).
                placed.push(Placed {
                    entity: e,
                    id: *id,
                    at: pos,
                    heading,
                    is_rail,
                    confirmed: confirmed.is_some_and(|t| !t.waiting_to_pull_out()),
                    off_road: in_shed || drive.is_some_and(|d| d.bay.is_some()),
                    stopped: sim.sim.truck_stopped(*id),
                    along,
                    route: if driven.is_some() { wp.points.clone() } else { Vec::new() },
                });
                if heading != Vec2::ZERO {
                    // Facing comes from the atlas cell; keep world rotation upright for iso sheets.
                    tf.rotation = Quat::IDENTITY;
                }
                // Face along the road being driven (bends, ramps), not the straight line to the
                // destination; idle / undriven trucks keep the trip bearing.
                vis.facing = if heading != Vec2::ZERO {
                    super::vehicle_atlas::facing_from_dir(heading)
                } else {
                    facing_from_motion(v, &registry)
                };
                vis.set_phase(phase);
                if atlas.ready && !is_rail && atlas.has_own_art(family) {
                    apply_atlas_sprite(
                        &mut sprite,
                        &atlas,
                        family,
                        load,
                        lighting,
                        vis.facing,
                        sprite_size,
                    );
                    sprite.color = damaged_sprite_tint(Color::WHITE, look.any());
                } else {
                    sprite.image = Handle::default();
                    sprite.texture_atlas = None;
                    sprite.custom_size = Some(sprite_size);
                }
            }
        } else {
            let facing = facing_from_motion(v, &registry);
            let color = match (v.mode, phase) {
                (crate::economy::logistics::orders::model::VehicleMode::Rail { .. }, _) => {
                    Color::srgb(0.6, 0.18, 0.15)
                }
                (_, VisualActionPhase::Move) => Color::srgb(0.85, 0.65, 0.15),
                (_, VisualActionPhase::Work) => Color::srgb(0.55, 0.75, 0.25),
                _ => Color::srgb(0.45, 0.5, 0.55),
            };
            let (size, label) = match v.mode {
                crate::economy::logistics::orders::model::VehicleMode::Rail { wagons } => (
                    Vec2::new(6.0 + 3.0 * f32::from(wagons), 3.5),
                    format!("train:{}", id.0),
                ),
                crate::economy::logistics::orders::model::VehicleMode::Road => {
                    (sprite_size, format!("truck:{}", id.0))
                }
                crate::economy::logistics::orders::model::VehicleMode::Machine { .. } => {
                    (sprite_size, format!("machine:{}", id.0))
                }
            };
            let mut sprite = Sprite {
                color,
                custom_size: Some(size),
                ..default()
            };
            if atlas.ready && !is_rail && atlas.has_own_art(family) {
                apply_atlas_sprite(&mut sprite, &atlas, family, load, lighting, facing, size);
                sprite.color = damaged_sprite_tint(Color::WHITE, look.any());
            }
            let e = commands
                .spawn((
                    TruckPresentation {
                        vehicle_id: *id,
                        wagons: match v.mode {
                            crate::economy::logistics::orders::model::VehicleMode::Rail {
                                wagons,
                            } => wagons,
                            crate::economy::logistics::orders::model::VehicleMode::Road
                            | crate::economy::logistics::orders::model::VehicleMode::Machine { .. } => 0,
                        },
                    },
                    TruckVoxelDraw {
                        family_id: voxel_family.to_owned(),
                        state,
                        damage: look.mesh_key(),
                    },
                    Transform::from_xyz(xz.x, xz.y, 2.0),
                    sprite,
                    VisualActionState {
                        phase,
                        phase_age_secs: 0.0,
                        facing,
                    },
                    Waypoints::default(),
                    RoadVehicleKinematics::default(),
                    TruckMotionLeg::new(*id),
                    VergePull::default(),
                    Name::new(label),
                ))
                .id();
            index.by_vehicle.insert(*id, e);
        }
    }

    space_out(&mut placed, &mut index.stand_slots, |t| !water.is_wet(t, VERGE_WET_M));
    for p in placed {
        let Ok((_, mut tf, .., mut verge)) = q.get_mut(p.entity) else { continue };
        let lane = !p.is_rail && (p.along.is_some() || p.confirmed);
        // Past a wreck it leaves its lane.
        let pos = if lane { p.at + right_of(p.heading) * sim.sim.road_wrecks.lane_m(p.at, p.heading) } else { p.at };
        verge.heading = (lane && p.heading != Vec2::ZERO).then_some(p.heading);
        verge.stopped = p.stopped;
        tf.translation.x = pos.x;
        tf.translation.y = pos.y;
    }
}

/// A road truck drawn in its lane, and how far it has pulled out of it towards the verge.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct VergePull {
    /// Road heading this frame, until the pull is worked out; `None` when the truck is not drawn in a lane.
    heading: Option<Vec2>,
    /// The same, for [`park_trucks_in_yard_bays`].
    on_road: Option<Vec2>,
    stopped: bool,
    shift_m: f32,
}

/// Room for a truck at `at` (m) facing `heading`: clear of other trucks on the verge, and every
/// tile under its length free.
fn verge_has_room(at: Vec2, heading: Vec2, taken: &[Vec2], free: impl Fn(IVec2) -> bool) -> bool {
    let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    taken.iter().all(|t| t.distance(at) >= TRUCK_FOLLOW_GAP_M)
        && [-1.0, 0.0, 1.0]
            .into_iter()
            .all(|s| free(((at + heading * (s * TRUCK_HALF_LENGTH_M)) / tm).floor().as_ivec2()))
}

/// A broken-down truck is drawn on the verge, facing along the road, where the ground there is dry
/// and free; else it stays in its lane. Eases out and back in sim time. Presentation only, after
/// [`sync_truck_presentation`] has placed the truck in its lane.
pub fn pull_broken_trucks_onto_verge(
    time: Option<Res<SimTimeMicros>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    water: crate::systems::water::WaterTileProbe,
    ground: Option<Res<crate::systems::navigation::offroad_speed::OffroadSpeedField>>,
    buildings: Query<&crate::strategic::SiteFootprint>,
    yards: Query<&crate::construction::site_staging::SiteStagingArea>,
    mut last_micros: Local<u64>,
    mut trucks: Query<(Entity, &TruckPresentation, &mut VergePull, &mut Transform)>,
) {
    let now = time.map_or(0, |t| t.0);
    let sim_secs = now.saturating_sub(*last_micros) as f32 / 1e6;
    *last_micros = now;
    let reach = sim_secs * registry.map_or(1.0, |r| r.travel.seconds_per_tick) * VERGE_PULL_MPS;
    let free = |t: IVec2| {
        !water.is_wet(t, VERGE_WET_M)
            && ground.as_ref().is_none_or(|g| g.mul_at(t) > 0.0)
            && !buildings.iter().any(|b| b.tiles.contains(&t))
            && !yards.iter().any(|y| y.tiles.contains(&t))
    };
    // Trucks already out keep their place; then by vehicle id.
    let mut order: Vec<(bool, u32, Entity)> =
        trucks.iter().map(|(e, tp, pull, _)| (pull.shift_m <= 0.0, tp.vehicle_id.0, e)).collect();
    order.sort_unstable();
    let mut taken: Vec<Vec2> = Vec::new();
    for (.., e) in order {
        let Ok((.., mut pull, mut tf)) = trucks.get_mut(e) else { continue };
        pull.on_road = pull.heading;
        let Some(heading) = pull.heading.take() else {
            pull.shift_m = 0.0;
            continue;
        };
        let side = right_of(heading);
        let full = PULL_OVER_M - TRUCK_LANE_OFFSET_M;
        let at = tf.translation.truncate() + side * full;
        let room = pull.stopped && verge_has_room(at, heading, &taken, &free);
        if room {
            taken.push(at);
        }
        let target = if room { full } else { 0.0 };
        pull.shift_m += (target - pull.shift_m).clamp(-reach, reach);
        tf.translation += (side * pull.shift_m).extend(0.0);
    }
}

/// Heading (tile units) of a truck in a yard: nose along its bay, or the way it is driving between
/// bay and road. Set by [`park_trucks_in_yard_bays`]; the voxel truck layer draws it this way round.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ParkedHeading(pub Vec2);

/// Depot yards, the truck lots that park for them, works drop-off pads and the roads (read only).
#[derive(bevy::ecs::system::SystemParam)]
pub struct YardBays<'w, 's> {
    sites: Query<'w, 's, &'static crate::economy::logistics::orders::LogisticsOrderSite>,
    yards: Query<
        'w,
        's,
        &'static crate::construction::site_staging::DepotYard,
        Without<crate::construction::site_staging::TruckLot>,
    >,
    lots: Query<
        'w,
        's,
        &'static crate::construction::site_staging::DepotYard,
        With<crate::construction::site_staging::TruckLot>,
    >,
    pads: Query<
        'w,
        's,
        (
            &'static crate::construction::site_staging::SiteStagingArea,
            Option<&'static crate::construction::site_staging::SiteAccessTrack>,
            Option<&'static crate::strategic::ConstructionSite>,
            Option<&'static crate::strategic::SiteFootprint>,
        ),
        Without<crate::construction::site_staging::DepotYard>,
    >,
    stations: Query<'w, 's, &'static StationBays>,
    network: Option<Res<'w, crate::construction::CorridorNetwork>>,
}

impl YardBays<'_, '_> {
    /// The drop-off pad of a road or a building under construction at `e`, laid out in bays, and
    /// its way out. A finished building's pad is gone.
    fn pad(&self, e: Entity) -> Option<(crate::construction::site_staging::DepotYard, Option<YardExit>)> {
        let (area, track, site, footprint) = self.pads.get(e).ok()?;
        if site.is_some_and(|s| s.phase.is_built()) {
            return None;
        }
        crate::construction::site_staging::pad_and_exit(area, track, footprint, self.network.as_deref())
    }

    fn has_pad(&self, e: Entity) -> bool {
        self.pads.get(e).is_ok_and(|(_, _, site, _)| !site.is_some_and(|s| s.phase.is_built()))
    }
}

/// A truck this near a stretch of the way out is on it (m): the lane beside it, with room to spare.
const WAY_SLACK_M: f32 = TRUCK_LANE_OFFSET_M * 2.0;

/// A yard as a truck crosses its edge (metres): its box and the built way out to the road
/// ([`yard_way_out`](crate::construction::site_staging::yard_way_out)), from the yard's edge on.
#[derive(Clone, Debug, PartialEq)]
struct PadGate {
    lo: Vec2,
    hi: Vec2,
    /// In from the road, past the bay, and out to the road.
    way: Vec<Vec2>,
    /// The point of `way` in front of the bay.
    turn: usize,
    /// The point of `way` where a truck going out leaves the yard.
    edge: usize,
    /// The way the building faces, when its bays are indoors: trucks stand nose to their door.
    doors: Option<Vec2>,
}

impl PadGate {
    /// A yard with one way for both directions: `out` leads from its edge to the road (all metres).
    fn new(lo: Vec2, hi: Vec2, out: &[Vec2]) -> Option<Self> {
        let turn = out.len();
        let way = out.iter().rev().chain(out).copied().collect();
        (turn > 0).then_some(Self { lo, hi, way, turn, edge: turn, doors: None })
    }

    /// The round for `bay` through the yard laid out as `pad` (tile units), which meets the roads by `exit`.
    fn of(pad: &crate::construction::site_staging::DepotYard, exit: &YardExit, bay: Vec2) -> Option<Self> {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let round = yard_loop(pad.lo, pad.hi, bay, exit)?;
        let way = round.way.iter().map(|p| *p * tm).collect();
        Some(Self { lo: pad.lo * tm, hi: pad.hi * tm, way, turn: round.turn, edge: round.edge, doors: None })
    }

    /// The way from a fire station's `bay` (tile units) through its door.
    fn of_station(station: &StationBays, bay: Vec2) -> Option<Self> {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let way: Vec<Vec2> = station.way_out(bay).iter().map(|p| *p * tm).collect();
        let gate = Self::new(station.hall.min * tm, station.hall.max * tm, &way)?;
        Some(Self { doors: Some(station.hall.out), ..gate })
    }

    fn holds(&self, p: Vec2) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }

    /// Distance (m) of `p` from the stretch from point `i` of the way to the next, if it is on it.
    fn off_leg(&self, i: usize, p: Vec2) -> Option<f32> {
        let (a, b) = (*self.way.get(i)?, *self.way.get(i + 1)?);
        let d = b - a;
        let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
        Some(p.distance(a + d * t)).filter(|off| *off <= WAY_SLACK_M)
    }

    /// First point to drive to from `at`, `None` for straight on: from its bay the one in front of
    /// it, from the road the road end, else on round the way.
    fn first_point(&self, at: Vec2, leaving: bool, in_bay: bool) -> Option<usize> {
        if leaving && in_bay {
            return Some(self.turn);
        }
        let nearest = |legs: std::ops::Range<usize>| {
            legs.filter_map(|i| Some((i + 1, self.off_leg(i, at)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
        };
        let (inward, outward) = (0..self.turn, self.turn..self.way.len());
        let here = at.cmpge(self.lo - WAY_SLACK_M).all() && at.cmple(self.hi + WAY_SLACK_M).all();
        let (own, other) = if leaving { (outward, inward) } else { (inward, outward) };
        let on = nearest(own).or_else(|| here.then(|| nearest(other)).flatten());
        on.or(if leaving { here.then_some(self.turn) } else { (!here).then_some(0) })
    }
}

/// An idle truck with no free bay: after a short wait in sight (`SHED_AFTER_IDLE_S`) it stands
/// inside its depot's shed (not drawn, not pickable) until it gets a job. Presentation only; the sim truck is unchanged.
#[derive(Component, Debug, Clone, Copy)]
pub struct InDepotShed;

/// Speed a truck is drawn pulling out of its yard bay (m per sim second): a little above any truck,
/// so it catches up with one that has already left.
const YARD_PULL_OUT_MPS: f32 = 16.0;
/// Speed a truck is drawn driving to its bay (m per sim second): slower than on the road.
const YARD_PARK_MPS: f32 = 8.0;
/// Speed out of a building (m per sim second): its door is still rolling up.
const INDOOR_MPS: f32 = 4.0;
/// Farther than any yard reaches (m): a move this long is a loaded save, not a drive.
const YARD_DRIVE_MAX_M: f32 = 500.0;

/// A truck this near the yard it drives to (tiles) heads for its bay there: the road along it.
const YARD_REACHED_TILES: f32 = 1.0;
/// The same on a road that runs along the yard (tiles).
const YARD_ROAD_TILES: f32 = 2.0;

/// How long an idle truck without a free bay stays in sight before it waits in the shed (sim
/// seconds). A job given, taken back and given again within this time does not make it blink.
const SHED_AFTER_IDLE_S: f32 = 30.0;

/// Where a truck was last drawn, so it drives between bay and road instead of hopping.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct YardDrive {
    at: Vec2,
    bay: Option<Vec2>,
    driving: bool,
    /// Stood at its site last frame (not on the way somewhere).
    stood: bool,
    /// Idle without a bay for this long (sim seconds).
    bayless_s: f32,
    /// Has had a bay before.
    parked_once: bool,
    /// The yard of that bay and its way out; `None` where nothing is built to the road.
    pad: Option<PadGate>,
    /// Point of that way still to be driven through.
    via: Option<usize>,
    /// Backing out of its bay.
    backing: bool,
    /// Has stood behind another truck in the yard for this long (sim seconds of driving).
    waited_s: f32,
}

impl YardDrive {
    fn start(at: Vec2, bay: Option<Vec2>) -> Self {
        Self { at, bay, driving: false, stood: false, bayless_s: 0.0, parked_once: bay.is_some(), pad: None, via: None, backing: false, waited_s: 0.0 }
    }

    /// Where a truck is (m) while it drives between an indoor bay and the road.
    #[must_use]
    pub fn at_doors(&self) -> Option<Vec2> {
        (self.driving && self.pad.as_ref().is_some_and(|p| p.doors.is_some())).then_some(self.at)
    }

    /// Whether an idle truck is out of sight this frame. One already in the shed stays there; one
    /// in sight goes in only after [`SHED_AFTER_IDLE_S`] without a job or a bay.
    fn goes_in_shed(&mut self, idle_without_bay: bool, in_shed: bool, sim_secs: f32) -> bool {
        self.bayless_s = if idle_without_bay { self.bayless_s + sim_secs } else { 0.0 };
        idle_without_bay && (in_shed || self.bayless_s >= SHED_AFTER_IDLE_S)
    }

    /// Place of a truck still in sight while idle without a bay: where it already stood, so losing
    /// a job does not move it either. `road` when it has just arrived, or after a loaded save.
    fn lingers_at(&self, road: Vec2) -> Vec2 {
        if self.stood && !self.driving && self.at.distance(road) <= YARD_DRIVE_MAX_M { self.at } else { road }
    }

    /// Where to draw a truck that belongs at `target` (its `bay`, or on the road), allowed `reach`
    /// metres this frame, and the way it is driving while it has not got there. It drives between
    /// bay and road along the yard's built way, and waits at the yard's edge while the sim still has
    /// the departing truck on the pad.
    fn follow(&mut self, target: Vec2, bay: Option<Vec2>, reach: f32) -> (Vec2, Option<Vec2>) {
        let leaving = bay.is_none();
        // Only leaving, entering or changing a bay is driven; the road itself is the sim's.
        if bay != self.bay {
            self.driving = true;
            let lanes = self.pad.as_ref().is_some_and(|p| p.edge > p.turn);
            let in_bay = self.bay.is_some_and(|b| {
                b.distance(self.at) < 0.1 || (lanes && self.via.is_none() && (b.x - self.at.x).abs() < 0.1)
            });
            self.via = self.pad.as_ref().and_then(|p| p.first_point(self.at, leaving, in_bay));
            self.backing = leaving && in_bay && lanes;
        }
        self.bay = bay;
        let far = self.at.distance(target) > YARD_DRIVE_MAX_M;
        if let (Some(pad), Some(i), false) = (&self.pad, self.via, far) {
            let i = i.min(pad.way.len() - 1);
            // Already on the way short of that point in the sim: no driving on and back.
            if !(leaving && i > pad.edge && pad.off_leg(i - 1, target).is_some()) {
                let point = pad.way[i];
                let to = point - self.at;
                if to.length() > reach {
                    let dir = to.normalize();
                    self.at += dir * reach;
                    return (self.at, Some(if self.backing { -dir } else { dir }));
                }
                self.at = point;
                self.backing = false;
                if leaving && i == pad.edge && pad.holds(target) {
                    // Waits as it stands, so that it does not swing into the one behind it.
                    let out = (point - (pad.lo + pad.hi) * 0.5).normalize_or(Vec2::Y);
                    return (point, Some((point - pad.way[i.max(1) - 1]).normalize_or(out)));
                }
                self.via = match i + 1 {
                    _ if !leaving && i == pad.turn => None,
                    next if next < pad.way.len() => Some(next),
                    // Out again to come in by the entrance.
                    _ => (!leaving).then_some(0),
                };
                let next = self.via.map_or(target, |n| pad.way[n]);
                return (point, Some((next - point).normalize_or(Vec2::Y)));
            }
        }
        self.via = None;
        let gap = target - self.at;
        let left = gap.length();
        if !self.driving || left <= reach || far {
            self.driving = false;
            self.at = target;
            return (target, None);
        }
        let dir = gap / left;
        self.at += dir * reach;
        (self.at, Some(dir))
    }

    /// The step `to` it has just made from `before`, or a wait where it was: it does not drive into
    /// another truck of the yard (`others`: place and heading). After [`YARD_WAIT_MAX_S`] it goes on
    /// all the same, so that no two wait for each other for good.
    fn give_way(
        &mut self,
        before: Self,
        to: (Vec2, Option<Vec2>),
        nose: Vec2,
        mut others: impl Iterator<Item = (Vec2, Vec2)>,
        secs: f32,
    ) -> (Vec2, Option<Vec2>) {
        let (at, heading) = to;
        let ahead = at + (at - before.at).normalize_or_zero() * YARD_GAP_M;
        let in_the_way = others.any(|(p, h)| {
            // Coming closer, or turning into it.
            let nose_to = heading.unwrap_or(nose);
            (trucks_touch((ahead, nose_to), (p, h)) || trucks_touch((at, nose_to), (p, h)))
                && (at.distance(p) < before.at.distance(p) || !trucks_touch((before.at, nose), (p, h)))
        });
        let waited = before.waited_s + secs;
        if !in_the_way {
            self.waited_s = 0.0;
        } else if waited < YARD_WAIT_MAX_S {
            *self = Self { waited_s: waited, driving: true, ..before };
            return (self.at, Some(nose));
        } else {
            self.waited_s = waited;
        }
        to
    }
}

/// Room a truck keeps to the one in front of it in a yard (m).
const YARD_GAP_M: f32 = 1.0;
/// Longest a truck in a yard waits for another to get out of its way (sim seconds of driving).
const YARD_WAIT_MAX_S: f32 = 90.0;
/// Half the width of a truck (m).
const TRUCK_HALF_WIDTH_M: f32 = 1.3;

/// Whether two trucks (place, heading) stand in each other.
fn trucks_touch(a: (Vec2, Vec2), b: (Vec2, Vec2)) -> bool {
    let reach = |(_, nose): (Vec2, Vec2), axis: Vec2| {
        nose.dot(axis).abs() * TRUCK_HALF_LENGTH_M + nose.perp().dot(axis).abs() * TRUCK_HALF_WIDTH_M
    };
    let apart = b.0 - a.0;
    [a.1, a.1.perp(), b.1, b.1.perp()].into_iter().all(|axis| apart.dot(axis).abs() < reach(a, axis) + reach(b, axis))
}

/// Bay per standing truck (`ids` in order): it keeps the bay it has, others take the first free
/// ones, so parked trucks do not shuffle along when one leaves. `None` when the bays are full.
fn assign_bays(ids: &[VehicleId], bays: &[Vec2], held: &HashMap<VehicleId, Vec2>) -> Vec<(VehicleId, Option<Vec2>)> {
    let mut taken = vec![false; bays.len()];
    let kept: Vec<Option<usize>> = ids
        .iter()
        .map(|id| {
            let at = held.get(id)?;
            let k = bays.iter().position(|b| b.distance_squared(*at) < 1e-4).filter(|k| !taken[*k])?;
            taken[k] = true;
            Some(k)
        })
        .collect();
    let mut free = (0..bays.len()).filter(|k| !taken[*k]);
    ids.iter().zip(kept).map(|(id, k)| (*id, k.or_else(|| free.next()).map(|k| bays[k]))).collect()
}

/// Trucks standing at a depot or a works drop-off yard (idle, loading, unloading, or queued to
/// pull out) are drawn in its bays, in vehicle-id order, instead of piled on the site point or the
/// grass beside it, and drive between bay and road along the yard's built track or driveway.
/// Presentation only: reads the order sim, sim time, the site registry, the yard and pad layouts
/// and the roads; writes truck transforms.
pub fn park_trucks_in_yard_bays(
    mut commands: Commands,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    yards: YardBays,
    time: Option<Res<SimTimeMicros>>,
    mut last_micros: Local<u64>,
    mut trucks: Query<(Entity, &TruckPresentation, &mut Transform, Option<&ParkedHeading>, Has<InDepotShed>, Option<&mut YardDrive>, Option<&VergePull>)>,
) {
    let (Some(sim), Some(registry)) = (sim, registry) else {
        return;
    };
    let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    // Roads served by a road depot unload in its yard: their trucks share its bays.
    let depot_at = |at: Vec2| {
        let laid = registry.entity_of.iter().filter_map(|(s, e)| Some((*s, yards.yards.get(*e).ok()?)));
        laid.filter(|(_, y)| y.contains(at, 0.0)).map(|(s, _)| s).min_by_key(|s| s.0)
    };
    let mut yard_site: HashMap<SiteId, SiteId> = HashMap::new();
    let mut yard_site_of = |site: SiteId| {
        *yard_site.entry(site).or_insert_with(|| {
            let own = registry.entity_of.get(&site).is_some_and(|e| {
                yards.yards.contains(*e) || yards.has_pad(*e) || yards.stations.contains(*e)
            });
            let shared = (!own).then(|| site_xz(&registry, site)).flatten().and_then(|m| depot_at(m / tm));
            shared.unwrap_or(site)
        })
    };
    // At the yard it drives to: from here it takes the yard's lanes, not the sim's straight line.
    let reaches_yard = |yard: SiteId, pose_m: Vec2| {
        let entity = registry.entity_of.get(&yard);
        let at = pose_m / tm;
        // On a road along the yard it is there before it has driven past the entrance.
        let by_road = |exit: Option<&YardExit>| exit.is_some_and(|x| x.along.is_some());
        entity.is_some_and(|e| {
            let own = yards.yards.get(*e).is_ok_and(|y| {
                y.contains(at, YARD_REACHED_TILES)
                    || y.contains(at, YARD_ROAD_TILES)
                        && by_road(yard_way_out(y.lo, y.hi, &[], yards.network.as_deref()).as_ref())
            });
            own || yards.pad(*e).is_some_and(|(y, exit)| {
                y.contains(at, YARD_REACHED_TILES) || y.contains(at, YARD_ROAD_TILES) && by_road(exit.as_ref())
            })
        })
    };
    let mut standing: HashMap<SiteId, Vec<VehicleId>> = HashMap::new();
    for (id, v) in &sim.sim.vehicles {
        if let Some(trip) = v.road_trip.as_ref().filter(|t| !t.waiting_to_pull_out() && !v.mode.is_rail()) {
            let (from, to) = trip.pair();
            let yard = yard_site_of(to);
            if yard != yard_site_of(from) && reaches_yard(yard, Vec2::from_array(trip.confirmed_pose_m())) {
                standing.entry(yard).or_default().push(*id);
                continue;
            }
        }
        // Sent to load where it already stands: it is not on the road for that.
        let picks_up_here = v.road_trip.is_none()
            && matches!(v.phase, VehiclePhase::ToPickup(_))
            && v.assignment.as_ref().is_some_and(|a| a.source == v.at);
        let parked = picks_up_here
            || matches!(v.phase, VehiclePhase::Idle | VehiclePhase::Loading(_) | VehiclePhase::Unloading(_))
            || v.road_trip.as_ref().is_some_and(|t| t.waiting_to_pull_out());
        let away = site_xz(&registry, v.at).is_some_and(|m| v.stands_away_from(m.to_array()).is_some());
        if parked && !away && !v.mode.is_rail() {
            standing.entry(yard_site_of(v.at)).or_default().push(*id);
        }
    }
    let parked: std::collections::HashSet<VehicleId> = standing.values().flatten().copied().collect();
    // Bay per standing truck while bays last; idle trucks past that (or at a depot whose yard is
    // not laid out yet, e.g. the first frames) wait in the shed instead of a queue into the trees.
    let mut bay_of: HashMap<VehicleId, Option<Vec2>> = HashMap::new();
    // Trucks given a bay this frame: the way out of the yard that bay is on.
    let mut pad_of: HashMap<VehicleId, Option<PadGate>> = HashMap::new();
    // The bay each truck is in now (tile units).
    let held: HashMap<VehicleId, Vec2> = trucks
        .iter()
        .filter_map(|(_, tp, .., drive, _)| Some((tp.vehicle_id, drive?.bay? / tm)))
        .collect();
    for (site, mut ids) in standing {
        let entity = registry.entity_of.get(&site);
        // The depot's own bays, then those of truck lots touching its yard (TY-4).
        let own = entity.and_then(|e| yards.yards.get(*e).ok());
        let lot = own.map(|y| crate::construction::site_staging::site_bays(y, yards.lots.iter()));
        // A works drop-off pad parks trucks the same way (drawing only, no parking capacity).
        let pad = entity.and_then(|e| yards.pad(*e));
        let station = entity.and_then(|e| yards.stations.get(*e).ok());
        let mut ways: Vec<(Vec2, Option<YardExit>)> = Vec::new();
        let mut way_of = |bay: Vec2| {
            if let Some(station) = station {
                return PadGate::of_station(station, bay);
            }
            if let Some((p, exit)) = &pad {
                return PadGate::of(p, exit.as_ref()?, bay);
            }
            let on = own.into_iter().chain(yards.lots.iter()).find(|y| y.contains(bay, 0.0))?;
            // Once for each of its lots.
            if !ways.iter().any(|(lo, _)| *lo == on.lo) {
                ways.push((on.lo, yard_way_out(on.lo, on.hi, &[], yards.network.as_deref())));
            }
            let (_, exit) = ways.iter().find(|(lo, _)| *lo == on.lo)?;
            PadGate::of(on, exit.as_ref()?, bay)
        };
        let lot = lot.or_else(|| pad.as_ref().map(|(p, _)| p.bays.clone())).or_else(|| station.map(|s| s.bays.clone()));
        // A depot whose yard is not laid yet: nobody stands on its junction, busy or not.
        let no_yard_yet = lot.is_none()
            && entity
                .and_then(|e| yards.sites.get(*e).ok())
                .is_some_and(|s| s.role == crate::economy::logistics::orders::SiteRole::Depot);
        ids.sort_unstable_by_key(|v| v.0);
        for (id, bay) in assign_bays(&ids, lot.as_deref().unwrap_or_default(), &held) {
            match bay {
                Some(b) => {
                    bay_of.insert(id, Some(b));
                    pad_of.insert(id, way_of(b));
                }
                // Only idle trucks wait out of sight; a working one stays on the road.
                None if no_yard_yet || is_depot_idle(&sim, id) => {
                    bay_of.insert(id, None);
                }
                None => {}
            }
        }
    }
    let now = time.map_or(0, |t| t.0);
    let sim_secs = now.saturating_sub(*last_micros) as f32 / 1e6;
    *last_micros = now;
    let secs = sim_secs * registry.travel.seconds_per_tick;
    // Trucks in the lanes and bays of yards, and those on the road: place and heading.
    let mut in_yards: HashMap<VehicleId, (Vec2, Vec2)> = trucks
        .iter()
        .filter_map(|(_, tp, tf, heading, in_shed, drive, pull)| {
            if drive.is_some_and(|d| d.bay.is_none() && !d.driving) && !in_shed && !bay_of.contains_key(&tp.vehicle_id) {
                return Some((tp.vehicle_id, (tf.translation.truncate(), pull?.on_road?)));
            }
            let d = drive.filter(|d| !in_shed && d.pad.as_ref().is_some_and(|p| p.doors.is_none()))?;
            (d.bay.is_some() || d.driving).then_some((tp.vehicle_id, (d.at, heading.map_or(Vec2::Y, |h| h.0))))
        })
        .collect();
    for (e, tp, mut tf, heading, in_shed, drive, pull) in &mut trucks {
        let slot = bay_of.get(&tp.vehicle_id);
        // Where the truck belongs this frame: its bay, else where the road places it.
        let bay = slot.copied().flatten().map(|b| b * tm);
        let road = tf.translation.truncate();
        let idle_without_bay = matches!(slot, Some(None));
        let indoors = drive.as_ref().is_some_and(|d| d.pad.as_ref().is_some_and(|p| p.doors.is_some() && p.holds(d.at)));
        let reach = secs * if bay.is_some() { YARD_PARK_MPS } else if indoors { INDOOR_MPS } else { YARD_PULL_OUT_MPS };
        let nose = pad_of.get(&tp.vehicle_id).and_then(|p| p.as_ref()?.doors).unwrap_or(Vec2::Y);
        let (hide, (at, way)) = if let Some(mut drive) = drive {
            if in_shed && bay.is_some() && !drive.parked_once {
                // The yard has just been laid and nobody has seen this truck yet: it stands in its
                // bay from the start.
                *drive = YardDrive::start(bay.unwrap_or(road), bay);
            }
            if let Some(pad) = pad_of.get(&tp.vehicle_id) {
                drive.pad.clone_from(pad);
            }
            drive.parked_once |= bay.is_some();
            let hide = drive.goes_in_shed(idle_without_bay, in_shed, sim_secs);
            let off_bay = if idle_without_bay && !hide { drive.lingers_at(road) } else { road };
            let before = drive.clone();
            // On the road until now, it faces along that.
            let faced = heading.map(|h| h.0).or_else(|| pull?.on_road).unwrap_or(Vec2::Y);
            let mut place = drive.follow(bay.unwrap_or(off_bay), bay, reach);
            if in_yards.contains_key(&tp.vehicle_id) || drive.driving {
                let others = in_yards.iter().filter(|(id, _)| **id != tp.vehicle_id).map(|(_, o)| *o);
                if drive.driving && !hide && drive.pad.as_ref().is_some_and(|p| p.doors.is_none()) {
                    place = drive.give_way(before, place, faced, others, secs);
                    in_yards.insert(tp.vehicle_id, (place.0, place.1.unwrap_or(faced)));
                }
            }
            drive.stood = parked.contains(&tp.vehicle_id);
            (hide, place)
        } else {
            // Never drawn before: nothing in sight to keep.
            let target = bay.unwrap_or(road);
            let pad = pad_of.get(&tp.vehicle_id).cloned().flatten();
            commands.entity(e).try_insert(YardDrive { pad, ..YardDrive::start(target, bay) });
            (idle_without_bay, (target, None))
        };
        tf.translation.x = at.x;
        tf.translation.y = at.y;
        match way.or(bay.map(|_| nose)) {
            Some(h) if heading.is_none_or(|old| old.0 != h) => {
                commands.entity(e).try_insert(ParkedHeading(h));
            }
            None if heading.is_some() => {
                commands.entity(e).remove::<ParkedHeading>();
            }
            _ => {}
        }
        if hide && !in_shed {
            commands.entity(e).try_insert((InDepotShed, Visibility::Hidden));
        } else if !hide && in_shed {
            commands.entity(e).remove::<InDepotShed>().try_insert(Visibility::Inherited);
        }
    }
}

/// An idle truck (no job) — it may wait in a shed even before its depot has a yard. A machine sent
/// out stands idle where it works, and there is no shed there.
fn is_depot_idle(sim: &LogisticsOrderSimRes, id: VehicleId) -> bool {
    sim.sim.vehicles.get(&id).is_some_and(|v| matches!(v.phase, VehiclePhase::Idle) && (v.at == v.home || !v.mode.is_machine()))
}

fn facing_from_motion(
    v: &crate::economy::logistics::orders::Vehicle,
    registry: &LogisticsSiteRegistry,
) -> u8 {
    let Some(at) = site_xz(registry, v.at) else {
        return 0;
    };
    let dest = match &v.phase {
        VehiclePhase::ToPickup(_) => v
            .assignment
            .as_ref()
            .and_then(|a| site_xz(registry, a.source)),
        VehiclePhase::Hauling(_) => v
            .assignment
            .as_ref()
            .and_then(|a| site_xz(registry, a.sink)),
        VehiclePhase::Returning(_) => site_xz(registry, v.mode.drive_goal(v.home)),
        _ => None,
    };
    let Some(dest) = dest else {
        return 0;
    };
    super::vehicle_atlas::facing_from_dir(dest - at)
}

#[cfg(test)]
mod parked_tests {
    use super::*;

    #[test]
    fn a_parked_truck_keeps_its_bay_when_another_leaves() {
        let bays = [Vec2::X, Vec2::X * 2.0, Vec2::X * 3.0];
        let [a, b, c, d] = [1, 2, 3, 4].map(VehicleId);
        let first = assign_bays(&[a, b, c, d], &bays, &HashMap::new());
        assert_eq!(first, vec![(a, Some(bays[0])), (b, Some(bays[1])), (c, Some(bays[2])), (d, None)]);
        // `a` has gone: `b` and `c` stay put and `d` takes the empty bay.
        let held = first.into_iter().filter_map(|(id, bay)| Some((id, bay?))).collect();
        let next = assign_bays(&[b, c, d], &bays, &held);
        assert_eq!(next, vec![(b, Some(bays[1])), (c, Some(bays[2])), (d, Some(bays[0]))]);
    }

    #[test]
    fn a_truck_drives_from_its_bay_to_the_road_and_back() {
        let (bay, road) = (Vec2::new(0.0, -80.0), Vec2::ZERO);
        let mut drive = YardDrive::start(bay, Some(bay));
        // Leaving: the sim already has it on the road, 80 m off; it is drawn driving there.
        let (mut at, mut steps) = (bay, 0);
        loop {
            let (next, way) = drive.follow(road, None, 24.0);
            assert!(next.distance(at) <= 24.0 + 1e-3, "hop {at} -> {next}");
            at = next;
            steps += 1;
            if way.is_none() {
                break;
            }
            assert_eq!(way, Some(Vec2::Y), "nose to the road");
        }
        assert_eq!((at, steps), (road, 4));
        // On the road the sim's place is drawn as it is; only yard moves are driven.
        assert_eq!(drive.follow(Vec2::new(100.0, 0.0), None, 24.0), (Vec2::new(100.0, 0.0), None));
        let (first, way) = drive.follow(bay, Some(bay), 24.0);
        assert!(way.is_some() && first.distance(bay) > 0.0, "parking is driven too");
        // A loaded save is not a drive.
        let far = Vec2::splat(4000.0);
        assert_eq!(drive.follow(far, None, 24.0), (far, None));
    }

    #[test]
    fn a_truck_leaves_and_enters_a_works_pad_through_its_road_side() {
        let gate = Vec2::new(48.0, 24.0);
        let pad = PadGate::new(Vec2::ZERO, Vec2::splat(48.0), &[gate]).expect("a way out");
        let bay = Vec2::new(12.0, 8.0);
        let mut drive = YardDrive { pad: Some(pad), ..YardDrive::start(bay, Some(bay)) };
        // The sim sets off from the pad's centre: the truck drives to the gate and waits there.
        let centre = Vec2::splat(24.0);
        for _ in 0..10 {
            drive.follow(centre, None, 10.0);
        }
        assert_eq!(drive.follow(centre, None, 10.0), (gate, Some(Vec2::X)));
        let road = Vec2::new(80.0, 24.0);
        assert_eq!(drive.follow(road, None, 40.0), (gate, Some(Vec2::X)));
        assert_eq!(drive.follow(road, None, 40.0), (road, None));
        // Back in: by the gate first, then to the bay.
        let (mut at, mut through) = (road, false);
        for _ in 0..20 {
            at = drive.follow(bay, Some(bay), 10.0).0;
            through |= at.distance(gate) < 1e-3;
        }
        assert!(through && at == bay, "{at}");
    }

    #[test]
    fn a_truck_follows_the_built_way_between_its_bay_and_the_road() {
        // Out of the pad's right edge, on to a bend, then up to the road.
        let way = [Vec2::new(48.0, 24.0), Vec2::new(96.0, 24.0), Vec2::new(96.0, 72.0)];
        let pad = PadGate::new(Vec2::ZERO, Vec2::splat(48.0), &way).expect("a way out");
        let bay = Vec2::new(12.0, 8.0);
        let mut drive = YardDrive { pad: Some(pad), ..YardDrive::start(bay, Some(bay)) };
        let road = Vec2::new(160.0, 72.0);
        for (target, to_bay) in [(road, None), (bay, Some(bay))] {
            let mut passed = [false; 3];
            for _ in 0..60 {
                let at = drive.follow(target, to_bay, 8.0).0;
                for (k, p) in way.iter().enumerate() {
                    passed[k] |= at.distance(*p) < 1e-3;
                }
            }
            assert!(passed == [true; 3] && drive.at == target, "{passed:?} {}", drive.at);
        }
    }

    /// Road depot, 2026-12-31: trucks cut across the marked bays, through the ones parked there.
    #[test]
    fn a_truck_never_drives_over_another_bay() {
        use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
        use crate::construction::site_staging::{DepotYard, YARD_BAY_L, YARD_BAY_W};
        use crate::strategic::BuildSiteTile;
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let yard = DepotYard::over(&(0..5).flat_map(|x| (10..14).map(move |z| IVec2::new(x, z))).collect::<Vec<_>>());
        let yard = yard.expect("a yard");
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        let road = |a: (u32, u32), b: (u32, u32)| {
            let mut net = CorridorNetwork::default();
            net.add_segment(kind.clone(), BuildSiteTile { x: a.0, z: a.1 }, BuildSiteTile { x: b.0, z: b.1 }).expect("road");
            net
        };
        // Along the front, the back and the side of the yard.
        for (net, far) in [
            (road((0, 9), (20, 9)), Vec2::new(15.0, 9.5)),
            (road((0, 14), (20, 14)), Vec2::new(15.0, 14.5)),
            (road((5, 2), (5, 22)), Vec2::new(5.5, 20.0)),
        ] {
            let exit = yard_way_out(yard.lo, yard.hi, &[], Some(&net)).expect("the road runs along the yard");
            for bay in &yard.bays {
                let pad = PadGate::of(&yard, &exit, *bay).expect("a round");
                let home = *bay * tm;
                let mut drive = YardDrive { pad: Some(pad), ..YardDrive::start(home, Some(home)) };
                // Out and in, then turning back after a while on the way in or out.
                let trips = [1600, 1600, 40, 1600, 90, 1600, 1600, 60, 1600, 110, 1600, 1600];
                for (i, steps) in trips.into_iter().enumerate() {
                    let (target, to_bay) = if i % 2 == 0 { (far * tm, None) } else { (home, Some(home)) };
                    for _ in 0..steps {
                        let at = drive.follow(target, to_bay, 0.5).0 / tm;
                        let over = yard.bays.iter().filter(|b| *b != bay).find(|b| {
                            let off = (at - **b).abs();
                            off.x < YARD_BAY_W * 0.4 && off.y < YARD_BAY_L * 0.45
                        });
                        assert_eq!(over, None, "from {bay} at {at}");
                    }
                    assert!(steps < 1600 || drive.at == target, "from {bay}, trip {i}: {drive:?}");
                }
            }
        }
    }

    /// Trucks in and out of one yard at the same time, by a road along it and by a driveway.
    #[test]
    fn trucks_in_a_yard_never_drive_through_each_other() {
        use crate::construction::site_staging::DepotYard;
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let yard = DepotYard::over(&(0..5).flat_map(|x| (10..13).map(move |z| IVec2::new(x, z))).collect::<Vec<_>>());
        let yard = yard.expect("a yard");
        let v = Vec2::new;
        let exits = [
            ("road in front", YardExit { way: vec![v(2.5, 10.0), v(2.5, 9.5)], along: Some((v(-9.0, 9.5), v(20.0, 9.5))), laid: false }),
            ("road at the side", YardExit { way: vec![v(5.0, 11.5), v(5.5, 11.5)], along: Some((v(5.5, 0.0), v(5.5, 30.0))), laid: false }),
            ("driveway in front", YardExit { way: vec![v(2.5, 10.0), v(2.5, 6.0)], along: None, laid: false }),
            ("driveway at the side", YardExit { way: vec![v(5.0, 11.5), v(9.0, 11.5)], along: None, laid: false }),
            ("driveway at the other side", YardExit { way: vec![v(0.0, 11.5), v(-4.0, 11.5)], along: None, laid: false }),
            ("driveway at the back", YardExit { way: vec![v(1.5, 13.0), v(1.5, 17.0)], along: None, laid: false }),
        ];
        for (name, exit) in exits {
            let mut trucks: Vec<(YardDrive, Vec2, Vec2)> = yard
                .bays
                .iter()
                .step_by(2)
                .enumerate()
                .map(|(k, bay)| {
                    let pad = PadGate::of(&yard, &exit, *bay).expect("a round");
                    let home = *bay * tm;
                    // Every other one is still on its way in, one behind the other.
                    let away = pad.way[0] + (pad.way[0] - pad.way[1]).normalize() * (12.0 * k as f32);
                    let at = if k % 2 == 0 { home } else { away };
                    let bay = (k % 2 == 0).then_some(home);
                    (YardDrive { pad: Some(pad), ..YardDrive::start(at, bay) }, Vec2::Y, home)
                })
                .collect();
            // On along the road, away from where they come in, or on along the driveway.
            let way = &trucks[0].0.pad.as_ref().expect("a round").way;
            let (first, end, last) = (way[0], way[way.len() - 1], way[way.len() - 2]);
            let far = end + (if exit.along.is_some() { end - first } else { end - last }).normalize() * 400.0;
            for step in 0..6000 {
                for k in 0..trucks.len() {
                    let others: Vec<(Vec2, Vec2)> =
                        trucks.iter().enumerate().filter(|(i, t)| *i != k && t.0.at != far).map(|(_, t)| (t.0.at, t.1)).collect();
                    let (drive, nose, home) = &mut trucks[k];
                    let (target, bay) = if k % 2 == 0 { (far, None) } else { (*home, Some(*home)) };
                    let before = drive.clone();
                    let was: Vec<bool> = others.iter().map(|o| trucks_touch((before.at, *nose), *o)).collect();
                    let to = drive.follow(target, bay, 0.5);
                    let (at, way) = if drive.driving { drive.give_way(before, to, *nose, others.iter().copied(), 0.06) } else { to };
                    *nose = way.unwrap_or(Vec2::Y);
                    for (o, was) in others.iter().zip(was) {
                        // Beyond the way it is the road's matter who follows whom.
                        let pad = drive.pad.as_ref().expect("a round");
                        let near = (0..pad.way.len()).any(|i| pad.off_leg(i, at).is_some_and(|d| d < 0.5));
                        assert!(was || !near || !trucks_touch((at, *nose), *o), "{name}: step {step}, truck {k} at {} into {}", at / tm, o.0 / tm);
                    }
                }
            }
            for (k, (drive, _, home)) in trucks.iter().enumerate() {
                assert_eq!(drive.at, if k % 2 == 0 { far } else { *home }, "{name}: truck {k} never got there");
            }
        }
    }

    #[test]
    fn the_way_out_of_a_yard_is_its_track_or_its_driveway_and_nothing_else() {
        use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
        use crate::strategic::BuildSiteTile;
        let (lo, hi) = (Vec2::ZERO, Vec2::splat(3.0));
        // A works track is stored road first, as driven in.
        let track = [Vec2::new(5.5, 1.5), Vec2::new(2.5, 1.5), Vec2::new(1.5, 1.5)];
        assert_eq!(yard_way_out(lo, hi, &track, None).map(|e| e.way), Some(vec![Vec2::new(3.0, 1.5), Vec2::new(5.5, 1.5)]));
        let mut net = CorridorNetwork::default();
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 1 };
        net.add_segment(kind.clone(), BuildSiteTile { x: 8, z: 0 }, BuildSiteTile { x: 8, z: 9 }).expect("main road");
        assert_eq!(yard_way_out(lo, hi, &[], Some(&net)), None, "a road that only passes is no way in");
        net.add_segment(kind, BuildSiteTile { x: 8, z: 1 }, BuildSiteTile { x: 2, z: 1 }).expect("driveway");
        assert_eq!(yard_way_out(lo, hi, &[], Some(&net)).map(|e| e.way), Some(vec![Vec2::new(3.0, 1.5), Vec2::new(8.5, 1.5)]));
    }

    /// Road lab, 2026-12-31: with a joint of the road beside the yard one driveway went off aslant.
    #[test]
    fn a_road_laid_in_pieces_is_one_road_beside_a_yard() {
        use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
        use crate::strategic::BuildSiteTile;
        let mut net = CorridorNetwork::default();
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        for (a, b) in [(0, 6), (6, 20)] {
            net.add_segment(kind.clone(), BuildSiteTile { x: a, z: 9 }, BuildSiteTile { x: b, z: 9 }).expect("road");
        }
        let (lo, hi) = (Vec2::new(4.0, 10.0), Vec2::new(9.0, 13.0));
        let exit = yard_way_out(lo, hi, &[], Some(&net)).expect("the road runs along it");
        let (a, b) = exit.along.expect("alongside");
        assert!(a.x.min(b.x) <= lo.x && a.x.max(b.x) >= hi.x, "{a} {b}");
        for x in [lo.x, hi.x] {
            let bay = Vec2::new(5.0, 10.5);
            let round = yard_loop(lo, hi, bay, &exit).expect("a round");
            assert!(round.way.contains(&Vec2::new(x, 9.5)), "square to the road at {x}: {:?}", round.way);
        }
    }

    /// Dam game: trucks at a road works drop-off stood on the grass beside the pad.
    #[test]
    fn a_truck_unloading_at_a_works_yard_stands_in_a_bay_on_the_pad() {
        use crate::construction::corridor_works::CorridorWorksSite;
        use crate::construction::site_staging::{DepotYard, SiteStagingArea};
        use crate::economy::logistics::orders::{CargoClassMask, Leg, LogisticsOrderCommand, OwnerId};
        let works = SiteId(1);
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<SimTimeMicros>()
            .add_systems(Update, park_trucks_in_yard_bays);
        let tiles: Vec<IVec2> = (0..3).flat_map(|x| (10..13).map(move |z| IVec2::new(x, z))).collect();
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let bays: Vec<Vec2> = DepotYard::over(&tiles).expect("a pad").bays.iter().map(|b| *b * tm).collect();
        let area = SiteStagingArea { tiles, centre: Vec2::new(1.5, 11.5) };
        let site = app.world_mut().spawn((CorridorWorksSite { owner: OwnerId(0), anchor: Vec2::new(1.5, 8.5) }, area)).id();
        app.world_mut().resource_mut::<LogisticsSiteRegistry>().entity_of.insert(works, site);
        app.world_mut()
            .resource_mut::<LogisticsSiteRegistry>()
            .travel
            .positions
            .insert(works, [1.5 * tm, 11.5 * tm]);
        let vehicle_id = {
            let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
            res.sim.apply(LogisticsOrderCommand::RegisterSite { site: works, name: "Works".into() });
            res.sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId(0),
                home: works,
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 10.0,
            });
            let (id, truck) = res.sim.vehicles.iter_mut().next().expect("one truck");
            truck.phase = VehiclePhase::Unloading(Leg::new(5));
            *id
        };
        let truck = app.world_mut().spawn((TruckPresentation { vehicle_id, wagons: 0 }, Transform::default())).id();
        app.update();
        let place = app.world().get::<Transform>(truck).expect("truck").translation.truncate();
        assert!(bays.iter().any(|b| b.distance(place) < 0.1), "{place} is not in a bay");

        // The same beside a building, until it stands: then the pad is gone.
        use crate::strategic::{ConstructionSite, SiteArchetype, SiteConstructionPhase};
        for (phase, on_pad) in [(SiteConstructionPhase::UnderConstruction, true), (SiteConstructionPhase::Operational, false)] {
            let building = ConstructionSite {
                site_id: 1,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase,
                operational_readiness: 0.0,
            };
            app.world_mut().entity_mut(site).remove::<CorridorWorksSite>().insert(building);
            app.world_mut().entity_mut(truck).remove::<YardDrive>().insert(Transform::default());
            app.update();
            let place = app.world().get::<Transform>(truck).expect("truck").translation.truncate();
            assert_eq!(bays.iter().any(|b| b.distance(place) < 0.1), on_pad, "{phase:?}: {place}");
        }

        // A road that a depot serves has a site in the depot's yard and no pad of its own.
        app.world_mut().entity_mut(site).remove::<ConstructionSite>();
        let yard = DepotYard::over(&(0..5).flat_map(|x| (20..24).map(move |z| IVec2::new(x, z))).collect::<Vec<_>>());
        let yard = yard.expect("a yard");
        let (bays, middle): (Vec<Vec2>, _) = (yard.bays.iter().map(|b| *b * tm).collect(), yard.lo.midpoint(yard.hi) * tm);
        let depot = app.world_mut().spawn(yard).id();
        app.world_mut().entity_mut(site).remove::<SiteStagingArea>();
        let mut registry = app.world_mut().resource_mut::<LogisticsSiteRegistry>();
        registry.entity_of.insert(SiteId(2), depot);
        registry.travel.positions.insert(works, middle.to_array());
        app.world_mut().entity_mut(truck).remove::<YardDrive>().insert(Transform::from_translation(middle.extend(0.0)));
        app.update();
        let place = app.world().get::<Transform>(truck).expect("truck").translation.truncate();
        assert!(bays.iter().any(|b| b.distance(place) < 0.1), "{place} is not in a bay of the depot");
    }

    #[test]
    fn a_fire_engine_leaves_and_comes_home_through_its_own_door() {
        let station = StationBays::on_plot(Vec2::new(10.0, 23.0), Vec2::new(13.0, 25.0), Some(Vec2::new(11.5, 22.5)));
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let far = Vec2::new(5.0, 22.5) * tm;
        for bay in &station.bays {
            let pad = PadGate::of_station(&station, *bay).expect("a door");
            let door = station.way_out(*bay)[0] * tm;
            let bay = *bay * tm;
            let mut drive = YardDrive { pad: Some(pad.clone()), ..YardDrive::start(bay, Some(bay)) };
            assert_eq!(drive.at_doors(), None, "parked");
            for (target, to_bay) in [(far, None), (bay, Some(bay))] {
                let mut through = false;
                for _ in 0..400 {
                    let before = pad.holds(drive.at);
                    let at = drive.follow(target, to_bay, 1.0).0;
                    through |= at.distance(door) < 1e-3;
                    // Never through a wall.
                    assert!(before == pad.holds(at) || at.distance(door) < 2.0, "{at} is not at the door {door}");
                }
                assert!(through && drive.at == target && drive.at_doors().is_none());
            }
        }
    }

    /// No free bay, and a job given and taken back every three seconds: the truck was drawn while it
    /// had the job and hidden while it had none.
    #[test]
    fn a_job_given_and_taken_back_does_not_make_a_truck_blink() {
        use crate::economy::logistics::orders::{CargoClassMask, Leg, LogisticsOrderCommand, OwnerId};
        let depot = SiteId(1);
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<SimTimeMicros>()
            .add_systems(Update, park_trucks_in_yard_bays);
        app.world_mut().resource_mut::<LogisticsSiteRegistry>().travel.positions.insert(depot, [0.0, 0.0]);
        let vehicle_id = {
            let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
            res.sim.apply(LogisticsOrderCommand::RegisterSite { site: depot, name: "Depot".into() });
            res.sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId(0),
                home: depot,
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 10.0,
            });
            let id = res.sim.vehicles.keys().next().copied();
            id.expect("one truck")
        };
        let truck = app.world_mut().spawn((TruckPresentation { vehicle_id, wagons: 0 }, Transform::default())).id();
        // One simulated second. The order view places the truck anew each frame: beside the road
        // with a job, on the depot's point without one.
        let beside_road = Vec2::new(10.0, 0.0);
        let mut second = |job: bool| {
            let world = app.world_mut();
            world.resource_mut::<SimTimeMicros>().0 += 1_000_000;
            world.resource_mut::<LogisticsOrderSimRes>().sim.vehicles.get_mut(&vehicle_id).expect("truck").phase =
                if job { VehiclePhase::Loading(Leg::new(5)) } else { VehiclePhase::Idle };
            let at = if job { beside_road } else { Vec2::ZERO };
            world.get_mut::<Transform>(truck).expect("truck").translation = at.extend(2.0);
            app.update();
            let place = app.world().get::<Transform>(truck).expect("truck").translation.truncate();
            (app.world().get::<InDepotShed>(truck).is_none(), place)
        };
        assert!(!second(false).0, "no job yet: in the shed from the start");
        for s in 0..60 {
            assert_eq!(second(s / 3 % 2 == 0), (true, beside_road), "second {s}");
        }
        let hidden_after = (0..60).position(|_| !second(false).0);
        assert!(hidden_after.is_some_and(|s| s > 20), "still goes into the shed in the end: {hidden_after:?}");
    }

    /// Fire engines vanished from the picture half a minute after they stopped, still spraying.
    #[test]
    fn a_machine_at_work_away_from_home_never_goes_in_the_shed() {
        use crate::economy::logistics::orders::{LogisticsOrderCommand, OwnerId};
        let mut res = LogisticsOrderSimRes::default();
        let home = SiteId(1);
        res.sim.apply(LogisticsOrderCommand::RegisterSite { site: home, name: "Fire station".into() });
        res.sim.apply(LogisticsOrderCommand::AddFireEngine { owner: OwnerId(0), home });
        let id = *res.sim.vehicles.keys().next().expect("one engine");
        assert!(is_depot_idle(&res, id), "at home it waits inside");
        res.sim.vehicles.get_mut(&id).expect("engine").at = SiteId(99);
        assert!(!is_depot_idle(&res, id));
    }

    /// Dam opening: trucks that arrived with a load to fetch at their own depot were first drawn on
    /// the depot's point and drove over the grass to their bay.
    #[test]
    fn a_new_truck_that_loads_at_its_own_depot_is_first_seen_in_its_bay() {
        use crate::construction::site_staging::DepotYard;
        use crate::economy::logistics::orders::{Assignment, CargoClassMask, Leg, LogisticsOrderCommand, OrderId, OwnerId};
        let depot = SiteId(1);
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<SimTimeMicros>()
            .add_systems(Update, park_trucks_in_yard_bays);
        let yard = DepotYard::over(&(0..5).flat_map(|x| (10..13).map(move |z| IVec2::new(x, z))).collect::<Vec<_>>());
        let yard = yard.expect("a yard");
        let bays: Vec<Vec2> =
            yard.bays.iter().map(|b| *b * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY).collect();
        let site = app.world_mut().spawn(yard).id();
        {
            let mut registry = app.world_mut().resource_mut::<LogisticsSiteRegistry>();
            registry.travel.positions.insert(depot, [0.0, 0.0]);
            registry.entity_of.insert(depot, site);
        }
        let vehicle_id = {
            let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
            res.sim.apply(LogisticsOrderCommand::RegisterSite { site: depot, name: "Depot".into() });
            res.sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OwnerId(0),
                home: depot,
                class_mask: CargoClassMask::FREIGHT,
                capacity_units: 10,
                speed_mps: 10.0,
            });
            let (id, truck) = res.sim.vehicles.iter_mut().next().expect("one truck");
            truck.phase = VehiclePhase::ToPickup(Leg::new(1));
            truck.assignment = Some(Assignment {
                order: OrderId(1),
                source: depot,
                sink: SiteId(2),
                cargo: crate::economy::logistics::orders::CargoKind::new("Gravel"),
                load: 5,
            });
            *id
        };
        let truck = app.world_mut().spawn((TruckPresentation { vehicle_id, wagons: 0 }, Transform::default())).id();
        app.update();
        let place = app.world().get::<Transform>(truck).expect("truck").translation.truncate();
        assert!(bays.iter().any(|b| b.distance(place) < 0.1), "{place} is not in a bay");
    }

    /// Truck #1 in DamFlood: it unloaded at the paved bridge line's works (registered mid-river
    /// at tile 320.5,236.5) after driving in to the west bank; idle, it was drawn on the bridge.
    #[test]
    fn a_truck_at_a_site_stands_where_it_pulled_up_not_on_the_sites_point() {
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let works = Vec2::new(320.5, 236.5) * tm;
        let route = vec![Vec2::new(280.5, 280.5) * tm, Vec2::new(296.5, 236.5) * tm, Vec2::new(312.5, 243.5) * tm];
        assert_eq!(parked_xz(works, &route), Vec2::new(312.5, 243.5) * tm);
        // No route yet (fresh truck at its depot), or the last route ended elsewhere (sent home):
        // the site's own point.
        assert_eq!(parked_xz(works, &[]), works);
        let home = Vec2::new(280.5, 280.5) * tm;
        assert_eq!(parked_xz(home, &route), home);
    }
}

#[cfg(test)]
mod spacing_tests {
    use super::*;

    fn moving(id: u32, along: f32, route: &[Vec2]) -> Placed {
        let (at, heading) = point_on_route(route, along).unwrap();
        Placed {
            entity: Entity::from_raw_u32(id + 1).unwrap(),
            id: VehicleId(id),
            at,
            heading,
            is_rail: false,
            confirmed: false,
            off_road: false,
            stopped: false,
            along: Some((7, along)),
            route: route.to_vec(),
        }
    }

    #[test]
    fn nobody_queues_behind_a_broken_down_truck() {
        let route = vec![Vec2::ZERO, Vec2::new(100.0, 0.0)];
        let mut placed = vec![moving(1, 25.0, &route), moving(2, 20.0, &route)];
        placed[0].stopped = true;
        space_out(&mut placed, &mut StandSlots::default(), |_| true);
        assert!(placed[1].at.distance(Vec2::new(20.0, 0.0)) < 1e-3, "held back: {}", placed[1].at);
    }

    /// One truck heading east on a road along y = 100 m; `steps` sim seconds of drawing.
    fn drawn(app: &mut App, truck: Entity, stopped: bool, steps: usize) -> Vec2 {
        let lane = in_lane(Vec2::new(104.0, 100.0), Vec2::X);
        for _ in 0..steps {
            let world = app.world_mut();
            world.resource_mut::<SimTimeMicros>().0 += 1_000_000;
            let mut pull = world.get_mut::<VergePull>(truck).expect("truck");
            (pull.heading, pull.stopped) = (Some(Vec2::X), stopped);
            world.get_mut::<Transform>(truck).expect("truck").translation = lane.extend(2.0);
            app.update();
        }
        app.world().get::<Transform>(truck).expect("truck").translation.truncate()
    }

    fn verge_app() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<SimTimeMicros>().add_systems(Update, pull_broken_trucks_onto_verge);
        let truck = TruckPresentation { vehicle_id: VehicleId(1), wagons: 0 };
        let e = app.world_mut().spawn((truck, VergePull::default(), Transform::default())).id();
        (app, e)
    }

    #[test]
    fn a_broken_down_truck_eases_onto_the_verge_and_back() {
        let (mut app, truck) = verge_app();
        let first = drawn(&mut app, truck, true, 1);
        assert!(first.y < 97.2 && first.y > 90.0, "eased, not a hop: {first}");
        assert!(drawn(&mut app, truck, true, 10).distance(Vec2::new(104.0, 90.0)) < 1e-3);
        assert!(drawn(&mut app, truck, false, 10).distance(Vec2::new(104.0, 97.2)) < 1e-3);
    }

    #[test]
    fn a_broken_down_truck_with_no_room_stays_in_its_lane() {
        use crate::systems::navigation::offroad_speed::OffroadSpeedField;
        let (mut app, truck) = verge_app();
        // A wall along the whole verge row (tile y = 5).
        let mut mul = vec![1.0; 100];
        mul[50..60].fill(0.0);
        app.insert_resource(OffroadSpeedField { width: 10, height: 10, mul, ..Default::default() });
        assert!(drawn(&mut app, truck, true, 10).distance(Vec2::new(104.0, 97.2)) < 1e-3);
    }

    /// Through bends a truck in its lane moves the way it faces: no sideways hop, no step back,
    /// and it still starts and arrives exactly where the route does.
    #[test]
    fn a_truck_in_its_lane_does_not_hop_sideways_in_a_bend() {
        const STEP_M: f32 = 0.8;
        let corner = Vec2::new(40.3, 0.0);
        let right = vec![Vec2::ZERO, corner, Vec2::new(40.3, -40.0)];
        let left = vec![Vec2::ZERO, corner, Vec2::new(40.3, 40.0)];
        let s_bend = vec![Vec2::ZERO, corner, Vec2::new(40.3, -8.0), Vec2::new(80.0, -8.0)];
        let u_bend = vec![Vec2::ZERO, corner, Vec2::new(40.3, -8.0), Vec2::new(0.0, -8.0)];
        for route in [right, left, s_bend, u_bend] {
            let len = crate::systems::navigation::polyline_length(&route);
            let pose = |along: f32| {
                let (at, heading) = point_on_route(&route, along).expect("on the route");
                (in_lane(at, heading), heading)
            };
            let (mut at, mut heading) = pose(0.0);
            for i in 1..=(len / STEP_M) as usize {
                let (next, turned) = pose(i as f32 * STEP_M);
                let (step, facing) = (next - at, (heading + turned).normalize());
                assert!(step.dot(right_of(facing)).abs() < 0.05, "hopped sideways at step {i} of {route:?}: {step}");
                assert!(step.dot(facing) > 0.0, "went backwards at step {i} of {route:?}: {step}");
                assert!(step.length() < 1.5 * STEP_M, "jumped at step {i} of {route:?}: {step}");
                assert!(heading.angle_to(turned).abs() < 0.25, "snapped round at step {i} of {route:?}");
                (at, heading) = (next, turned);
            }
            let ends = (point_on_route(&route, 0.0).unwrap().0, point_on_route(&route, len).unwrap().0);
            assert!(ends.0.distance(route[0]) < 1e-3 && ends.1.distance(route[route.len() - 1]) < 1e-3);
        }
    }

    fn standing(id: u32, at: Vec2) -> Placed {
        Placed {
            stopped: false,
            entity: Entity::from_raw_u32(id + 1).unwrap(),
            id: VehicleId(id),
            at,
            heading: Vec2::ZERO,
            is_rail: false,
            confirmed: false,
            off_road: false,
            along: None,
            route: Vec::new(),
        }
    }

    #[test]
    fn trucks_setting_off_together_queue_behind_the_start() {
        // Three trucks on one leg at the same spot (the depot junction): none drawn on another.
        let route = [Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0)];
        let mut p = vec![moving(3, 0.0, &route), moving(1, 0.0, &route), moving(2, 0.0, &route)];
        space_out(&mut p, &mut StandSlots::new(), |_| true);
        for i in 0..p.len() {
            for j in (i + 1)..p.len() {
                assert!(p[i].at.distance(p[j].at) >= TRUCK_FOLLOW_GAP_M - 1e-3, "{:?} vs {:?}", p[i].at, p[j].at);
            }
        }
        // Lowest id leads; the others line up behind the start along the road's line.
        let lead = p.iter().find(|q| q.id.0 == 1).unwrap();
        assert!(lead.at.x.abs() < 1e-3);
        assert!(p.iter().all(|q| q.at.y.abs() < 1e-3 && q.at.x <= 1e-3));
    }

    #[test]
    fn trucks_unloading_at_road_work_stand_on_the_closed_lane() {
        use crate::construction::corridor_works::lane_closure::LaneClosure;
        use crate::economy::logistics::orders::wrecks::road_narrows;
        let work = LaneClosure { works: 1, at_m: Vec2::new(200.0, 0.0), way: Vec2::X, half_m: 16.0 };
        let mut roads = RoadWrecks::default();
        roads.narrows = road_narrows([].iter(), &[work], |_| Some(2), |_| true);
        // They come from either side.
        for from in [0.0, 400.0] {
            let route = [Vec2::new(from, 0.0), Vec2::new(200.0, 0.0)];
            let (at, heading) = standing_pose(route[1], &route, &roads);
            assert_eq!((at, heading), (Vec2::new(200.0, -TRUCK_LANE_OFFSET_M), Vec2::X));
            let mut p: Vec<Placed> = (1..=4).map(|i| Placed { heading, ..standing(i, at) }).collect();
            space_out(&mut p, &mut StandSlots::new(), |_| true);
            assert!(p.iter().all(|t| t.at.y <= -TRUCK_LANE_OFFSET_M + 1e-3), "the other lane is free");
        }
        let route = [Vec2::ZERO, Vec2::new(200.0, 0.0)];
        assert_eq!(standing_pose(route[1], &route, &RoadWrecks::default()), parked_pose(route[1], &route));
    }

    #[test]
    fn unloading_trucks_leave_the_lane_free() {
        // Twelve trucks unload at the end of an eastbound road.
        let route = [Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0)];
        let (at, heading) = parked_pose(route[1], &route);
        let mut p: Vec<Placed> = (1..=12).map(|i| Placed { heading, ..standing(i, at) }).collect();
        space_out(&mut p, &mut StandSlots::new(), |_| true);
        for i in 0..p.len() {
            assert!(p[i].at.y.abs() >= PULL_OVER_M - 1e-3, "in the lane: {:?}", p[i].at);
            for j in (i + 1)..p.len() {
                assert!(p[i].at.distance(p[j].at) >= PARK_SLOT_ACROSS_M - 1e-3);
            }
        }
        assert_eq!(parked_pose(Vec2::new(5000.0, 0.0), &route), (Vec2::new(5000.0, 0.0), Vec2::ZERO), "did not drive in");
    }

    /// A truck that drove in along `route` and is pulled over at its end.
    fn drove_in(id: u32, route: &[Vec2]) -> Placed {
        let (at, heading) = parked_pose(route[route.len() - 1], route);
        Placed { heading, ..standing(id, at) }
    }

    fn place_of(placed: &[Placed], id: u32) -> Vec2 {
        placed.iter().find(|p| p.id.0 == id).unwrap().at
    }

    #[test]
    fn arrivals_and_reordering_leave_parked_trucks_in_place() {
        let parks: [fn(u32) -> Placed; 2] = [
            |i| standing(i, Vec2::new(4488.0, 4488.0)),
            |i| drove_in(i, &[Vec2::ZERO, Vec2::new(200.0, 0.0)]),
        ];
        for park in parks {
            let mut slots = StandSlots::new();
            let mut first = vec![park(5)];
            space_out(&mut first, &mut slots, |_| true);
            assert_eq!(first[0].at, park(5).at, "a lone truck keeps its spot");
            let mut two = vec![park(5), park(8)];
            space_out(&mut two, &mut slots, |_| true);
            // A lower id arrives and the list comes in another order.
            let mut three = vec![park(8), park(2), park(5)];
            space_out(&mut three, &mut slots, |_| true);
            assert_eq!(place_of(&three, 5), place_of(&two, 5));
            assert_eq!(place_of(&three, 8), place_of(&two, 8));
            assert!(place_of(&three, 2).distance(place_of(&three, 5)) >= PARK_SLOT_ACROSS_M - 1e-3);
            assert!(place_of(&three, 2).distance(place_of(&three, 8)) >= PARK_SLOT_ACROSS_M - 1e-3);
        }
    }

    #[test]
    fn trucks_beside_water_do_not_stand_in_it() {
        // An eastbound road with water along the whole right-hand side (tile y < 0).
        let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let route = [Vec2::new(0.0, 8.0), Vec2::new(200.0, 8.0)];
        let dry = |t: IVec2| t.y >= 0 && t.x >= 0;
        let mut p: Vec<Placed> = (1..=5).map(|i| drove_in(i, &route)).collect();
        let mut slots = StandSlots::new();
        space_out(&mut p, &mut slots, dry);
        for (i, a) in p.iter().enumerate() {
            assert!(dry((a.at / tm).floor().as_ivec2()), "in the water: {}", a.at);
            assert!(p[i + 1..].iter().all(|b| a.at.distance(b.at) >= PARK_SLOT_ACROSS_M - 1e-3));
        }
        // A sixth arrives first in the list: nobody else moves.
        let mut more: Vec<Placed> = [6, 3, 1, 5, 2, 4].into_iter().map(|i| drove_in(i, &route)).collect();
        space_out(&mut more, &mut slots, dry);
        assert!((1..=5).all(|i| place_of(&more, i) == place_of(&p, i)));
    }

    #[test]
    fn a_queue_with_no_dry_ground_behind_it_closes_up_on_the_route() {
        // The route starts at the water's edge: nothing west of x = 0 is dry.
        let route = [Vec2::new(8.0, 8.0), Vec2::new(200.0, 8.0)];
        let mut p = vec![moving(1, 0.0, &route), moving(2, 0.0, &route), moving(3, 0.0, &route)];
        space_out(&mut p, &mut StandSlots::new(), |t| t.x >= 0);
        assert!(p.iter().all(|t| t.at.x - TRUCK_HALF_LENGTH_M >= -1e-3), "{:?}", p.iter().map(|t| t.at).collect::<Vec<_>>());
    }

    #[test]
    fn a_row_beside_the_road_stays_on_the_verge() {
        let route = [Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0)];
        let mut p: Vec<Placed> = (1..=8).map(|i| drove_in(i, &route)).collect();
        space_out(&mut p, &mut StandSlots::new(), |_| true);
        // The road tile and its one-tile verge reach a tile and a half from the centre line.
        let edge = 1.5 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        assert!(p.iter().all(|t| t.at.y.abs() < edge), "{:?}", p.iter().map(|t| t.at.y).collect::<Vec<_>>());
    }

    #[test]
    fn spaced_trucks_keep_their_places() {
        let route = [Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0)];
        let mut p = vec![moving(1, 50.0, &route), moving(2, 100.0, &route)];
        space_out(&mut p, &mut StandSlots::new(), |_| true);
        assert!((p[0].at.x - 50.0).abs() < 1e-3 && (p[1].at.x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn trucks_standing_at_one_site_park_apart() {
        let site = Vec2::new(4488.0, 4488.0);
        let mut p: Vec<Placed> = (1..=6).map(|i| standing(i, site)).collect();
        space_out(&mut p, &mut StandSlots::new(), |_| true);
        for i in 0..p.len() {
            for j in (i + 1)..p.len() {
                assert!(p[i].at.distance(p[j].at) >= PARK_SLOT_ACROSS_M - 1e-3);
            }
        }
        // A lone truck stays on its spot.
        let mut one = vec![standing(9, site)];
        space_out(&mut one, &mut StandSlots::new(), |_| true);
        assert_eq!(one[0].at, site);
    }

    #[test]
    fn the_shipped_role_file_picks_the_old_family_for_every_truck() {
        let registry = crate::presentation::vehicle_grammar::load_vehicle_grammar_registry();
        let path = crate::presentation::vehicle_roles::vehicle_roles_path();
        let (roles, _) = crate::presentation::vehicle_roles::load_vehicle_role_table(&path, &registry);
        let atlas = VehicleAtlasCatalog { default_family: "civ_truck_01".into(), ..default() };
        for capacity in 0..=60 {
            let road = if capacity >= 40 {
                "bus_01"
            } else if capacity >= 20 {
                "ural_01"
            } else {
                "civ_truck_01"
            };
            let role = truck_role(false, CargoClassMask::FREIGHT, capacity);
            assert_eq!(roles.family(role), road, "{capacity}");
            assert_eq!(flat_family(role, &atlas, &roles), road, "{capacity}");
            let rail = truck_role(true, CargoClassMask::FREIGHT, capacity);
            assert_eq!(roles.family(rail), "train_engine_01", "{capacity}");
            assert_eq!(flat_family(rail, &atlas, &roles), "civ_truck_01", "{capacity}");
        }
        let tanker = truck_role(false, CargoClassMask::TANKER, 20);
        assert_eq!(roles.family(tanker), "tanker_01");
        assert_eq!(flat_family(tanker, &atlas, &roles), "tanker_01");
        assert_eq!(roles.family(VehicleRole::RailWagon), "train_wagon_01");
    }
}
