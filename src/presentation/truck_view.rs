//! Presentation entities for logistics trucks — read [`LogisticsOrderSimRes`], never write sim.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::economy::logistics::orders::{
    LogisticsOrderSimRes, LogisticsSiteRegistry, SiteId, VehicleId, VehiclePhase,
};
use crate::entities::components::Waypoints;
use crate::presentation::vehicle_atlas::{
    apply_vehicle_sprite as apply_atlas_sprite, sprite_size_for_family, VehicleAtlasCatalog,
    VehicleLightingKey, VehicleLoadKey,
};
use crate::presentation::vehicle_grammar::VehicleGrammarRegistryRes;
use crate::presentation::visual_asm::{VisualActionPhase, VisualActionState};
use crate::systems::navigation::{
    point_along_polyline, truck_leg_key, RoadVehicleKinematics, TruckMotionLeg,
};

/// Sideways distance (metres) of a moving truck from its route centre line: right-hand lane.
const TRUCK_LANE_OFFSET_M: f32 = 2.8;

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
}

#[derive(Resource, Default)]
pub struct TruckPresentationIndex {
    pub by_vehicle: HashMap<VehicleId, Entity>,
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

fn phase_to_visual(phase: &VehiclePhase) -> VisualActionPhase {
    match phase {
        VehiclePhase::Idle => VisualActionPhase::Idle,
        VehiclePhase::Loading(_) | VehiclePhase::Unloading(_) => VisualActionPhase::Work,
        VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_) => VisualActionPhase::Move,
    }
}

fn truck_world_xz(
    v: &crate::economy::logistics::orders::Vehicle,
    registry: &LogisticsSiteRegistry,
) -> Option<Vec2> {
    let at = site_xz(registry, v.at)?;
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
    match lighting {
        VehicleLightingKey::Night => super::VehicleMeshState::Night,
        VehicleLightingKey::Midday => match load {
            VehicleLoadKey::Full => super::VehicleMeshState::Full,
            VehicleLoadKey::Empty => super::VehicleMeshState::Empty,
        },
    }
}

fn voxel_family_id(
    is_rail: bool,
    prefer_bus: bool,
    prefer_ural: bool,
    atlas: &VehicleAtlasCatalog,
) -> String {
    if is_rail {
        return "train_engine_01".into();
    }
    if prefer_ural {
        return "ural_01".into();
    }
    atlas.family_for_mode(false, prefer_bus).to_string()
}

/// Sync presentation proxies from order-sim (sole writer of truck entities).
pub fn sync_truck_presentation(
    mut commands: Commands,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    atlas: Res<VehicleAtlasCatalog>,
    grammar: Res<VehicleGrammarRegistryRes>,
    sim_time: Option<Res<crate::systems::sim_control::SimTimeMicros>>,
    mut index: ResMut<TruckPresentationIndex>,
    mut q: Query<(
        &TruckPresentation,
        &mut Transform,
        &mut VisualActionState,
        &mut Sprite,
        &Waypoints,
        &TruckMotionLeg,
    )>,
) {
    let Some(sim) = sim else {
        return;
    };
    let Some(registry) = registry else {
        return;
    };

    let live: std::collections::HashSet<VehicleId> = sim.sim.vehicles.keys().copied().collect();
    // V2 night lighting driver — same sim-day sinusoid as map clear / voxel sun.
    let lighting = match sim_time.as_ref() {
        Some(t)
            if crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor(t.0) < 0.35 =>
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

    for (id, v) in &sim.sim.vehicles {
        let Some(xz) = truck_world_xz(v, &registry) else {
            continue;
        };
        let phase = phase_to_visual(&v.phase);
        let nav_driven = matches!(
            v.phase,
            VehiclePhase::ToPickup(_) | VehiclePhase::Hauling(_)
        );
        let is_rail = v.mode.is_rail();
        // Family pick: bus when capacity is large (passenger/freight bus sheet); else default truck
        // (civ_truck_01 / ural_01 via catalog default + ural when present for military-ish slots).
        let prefer_bus = !is_rail && v.capacity_units >= 40;
        let prefer_ural =
            !is_rail && !prefer_bus && atlas.by_id.contains_key("ural_01") && v.capacity_units >= 20;
        let family = if prefer_ural {
            "ural_01".to_string()
        } else {
            atlas.family_for_mode(is_rail, prefer_bus).to_string()
        };
        let load = load_key(&v.phase);
        let voxel = TruckVoxelDraw {
            family_id: voxel_family_id(is_rail, prefer_bus, prefer_ural, &atlas),
            state: voxel_mesh_state(load, lighting),
        };
        let sprite_size = sprite_size_for_family(&family, &grammar.registry);

        if let Some(&e) = index.by_vehicle.get(id) {
            commands.entity(e).insert(voxel.clone());
            if let Ok((_, mut tf, mut vis, mut sprite, wp, leg)) = q.get_mut(e) {
                let driven = nav_driven
                    .then(|| {
                        (leg.leg_key == truck_leg_key(v) && wp.points.len() >= 2)
                            .then_some(leg.draw_fraction)
                    })
                    .flatten()
                    .and_then(|f| point_along_polyline(&wp.points, f));
                // With the nav layer on, a truck without a planned route (not planned yet, or no
                // way there) waits at its origin site: the site-to-site lerp drew it gliding in a
                // straight line over rivers and hills. A truck standing at a site (loading,
                // unloading, idle) stands where its last leg ended — the tile it pulled up on — not
                // on the site's registered point, which for a bridge line's works is mid-river.
                let (pos, heading) = driven.unwrap_or_else(|| {
                    let at = site_xz(&registry, v.at).unwrap_or(xz);
                    let parked = if nav_driven { at } else { parked_xz(at, &wp.points) };
                    (parked, Vec2::ZERO)
                });
                let lane = if is_rail {
                    Vec2::ZERO
                } else {
                    Vec2::new(heading.y, -heading.x) * TRUCK_LANE_OFFSET_M
                };
                let pos = pos + lane;
                tf.translation.x = pos.x;
                tf.translation.y = pos.y;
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
                if atlas.ready && !is_rail && atlas.has_own_art(&family) {
                    apply_atlas_sprite(
                        &mut sprite,
                        &atlas,
                        &family,
                        load,
                        lighting,
                        vis.facing,
                        sprite_size,
                    );
                    sprite.color = Color::WHITE;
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
            };
            let mut sprite = Sprite {
                color,
                custom_size: Some(size),
                ..default()
            };
            if atlas.ready && !is_rail && atlas.has_own_art(&family) {
                apply_atlas_sprite(&mut sprite, &atlas, &family, load, lighting, facing, size);
                sprite.color = Color::WHITE;
            }
            let e = commands
                .spawn((
                    TruckPresentation {
                        vehicle_id: *id,
                        wagons: match v.mode {
                            crate::economy::logistics::orders::model::VehicleMode::Rail {
                                wagons,
                            } => wagons,
                            crate::economy::logistics::orders::model::VehicleMode::Road => 0,
                        },
                    },
                    voxel,
                    Transform::from_xyz(xz.x, xz.y, 2.0),
                    sprite,
                    VisualActionState {
                        phase,
                        phase_age_secs: 0.0,
                        facing,
                    },
                    Waypoints::default(),
                    RoadVehicleKinematics::default(),
                    TruckMotionLeg {
                        vehicle_id: *id,
                        leg_key: 0,
                        route_version: 0,
                        draw_fraction: 0.0,
                    },
                    Name::new(label),
                ))
                .id();
            index.by_vehicle.insert(*id, e);
        }
    }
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
        _ => None,
    };
    let Some(dest) = dest else {
        return 0;
    };
    let d = dest - at;
    if d.length_squared() < 1e-4 {
        return 0;
    }
    // 8-way facing from atan2 (iso bake grid / 3×3 sheet indices 0..7).
    let ang = d.y.atan2(d.x);
    let sector = ((ang + std::f32::consts::PI) / (std::f32::consts::TAU / 8.0)).floor() as i32;
    sector.rem_euclid(8) as u8
}

#[cfg(test)]
mod parked_tests {
    use super::*;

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
