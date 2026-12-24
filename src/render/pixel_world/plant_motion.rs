//! Moving parts and firelight of working plants in the voxel view: the fans in the cooling cells and
//! the light a burning flare throws on the ground.
//!
//! **Read only.** Both follow [`PlantOutlets`] (sole writer: the exhaust domain), the same outlets
//! the plumes and the flare flame rise from, so a fan stops and a flare goes dark with its plant.
//! With reduced motion the blades and the firelight hold still; the exhaust domain's still mark
//! keeps showing which plants run.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, p3, pixel_world_on};
use super::power_lights::lamp_night_strength;
use super::terrain::MeshBuf;
use crate::gui::WorldPresentationMode;
use crate::render::particle_domains::{EmitterKind, PlantOutlet, PlantOutlets};
use crate::systems::sim_control::{SimVisualTime, SIM_VISUAL_WRAP_S};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Blade tip radius (m): just inside the 3 m fan housing of the kit's cooling cells.
const FAN_RADIUS_M: f32 = 1.35;
/// Turns per second at full load.
const FAN_TURNS_PER_S: f32 = 1.1;
/// Seconds a fan takes to get most of the way to a new speed.
const FAN_SPIN_UP_S: f32 = 3.0;
/// Below this zoom a fan is smaller than a few pixels and is not drawn.
const FAN_MIN_PX_PER_TILE: f32 = 14.0;
/// Flares that light the ground at once (nearest the camera focus).
const FLARE_LIGHTS: usize = 4;
const FLARE_LUMENS: f32 = 90_000.0;
/// Reach of the firelight in tiles.
const FLARE_RANGE: f32 = 9.0;

#[derive(Component)]
pub(crate) struct PlantFan;

struct FanSpin {
    entity: Entity,
    angle: f32,
    speed: f32,
}

pub(crate) struct PlantFanState {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    fans: HashMap<(Entity, u16), FanSpin>,
    last_secs: Option<f32>,
}

impl FromWorld for PlantFanState {
    fn from_world(world: &mut World) -> Self {
        let mesh = world.get_resource_mut::<Assets<Mesh>>().map(|mut m| m.add(fan_mesh().into_mesh()));
        let material = world.get_resource_mut::<Assets<StandardMaterial>>().map(|mut m| {
            m.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.8,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        Self {
            mesh: mesh.unwrap_or_default(),
            material: material.unwrap_or_default(),
            fans: HashMap::new(),
            last_secs: None,
        }
    }
}

/// Unit-radius fan (heights in metres): a dark well with four pale blades and a hub over it.
fn fan_mesh() -> MeshBuf {
    let mut buf = MeshBuf::default();
    let uv = [Vec2::ZERO; 4];
    let rim = |k: usize, r: f32, y: f32| {
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        Vec3::new(a.cos() * r, y, a.sin() * r)
    };
    let mut disc = |r: f32, y: f32, colour: [f32; 4]| {
        for k in (0..12).step_by(2) {
            buf.quad([Vec3::new(0.0, y, 0.0), rim(k, r, y), rim(k + 1, r, y), rim(k + 2, r, y)], Vec3::Y, uv, colour);
        }
    };
    disc(1.0, 0.1, [0.02, 0.02, 0.025, 1.0]);
    disc(0.2, 0.55, [0.30, 0.31, 0.33, 1.0]);
    for k in 0..4 {
        let turn = Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2);
        let blade = [
            Vec3::new(0.12, 0.45, -0.10),
            Vec3::new(0.94, 0.45, -0.20),
            Vec3::new(0.94, 0.25, 0.20),
            Vec3::new(0.12, 0.25, 0.10),
        ].map(|p| turn * p);
        buf.quad(blade, Vec3::Y, uv, [0.62, 0.64, 0.66, 1.0]);
    }
    buf
}

/// Fan speed (rad/s) the plant's load asks for.
fn fan_target_speed(work: f32) -> f32 {
    if work <= 0.0 {
        return 0.0;
    }
    std::f32::consts::TAU * FAN_TURNS_PER_S * (0.4 + 0.6 * work.min(1.0))
}

/// One step of a fan: it eases to its target speed, so it spins up and coasts down.
fn spin(angle: f32, speed: f32, target: f32, dt: f32) -> (f32, f32) {
    let speed = speed + (target - speed) * (1.0 - (-dt / FAN_SPIN_UP_S).exp());
    ((angle + speed * dt).rem_euclid(std::f32::consts::TAU), speed)
}

/// [`spin`], or with reduced motion the blades held where they are. The speed still follows the
/// load, so turning the option off shows the right motion at once.
fn turn_fan(angle: f32, speed: f32, target: f32, dt: f32, still: bool) -> (f32, f32) {
    if still {
        return (angle, target);
    }
    spin(angle, speed, target, dt)
}

/// Where an outlet stands in the voxel world, on the highest ground under its site.
fn outlet_pos(o: &PlantOutlet, field: &PixelWorldTerrainField, above_m: f32) -> Option<Vec3> {
    let mut ground = f32::NEG_INFINITY;
    for y in o.site_min.y..=o.site_max.y {
        for x in o.site_min.x..=o.site_max.x {
            if let Some(i) = field.index(x, y) {
                ground = ground.max(field.ground[i]);
            }
        }
    }
    ground.is_finite().then(|| p3(o.xy.x, o.xy.y, ground + (o.height_m + above_m) * field.units_per_metre.max(1e-4)))
}

pub(crate) fn sync_plant_fans(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    outlets: Option<Res<PlantOutlets>>,
    time: Option<Res<SimVisualTime>>,
    mut placed: Query<(&mut Transform, &mut Visibility), With<PlantFan>>,
    mut state: Local<PlantFanState>,
) {
    let secs = time.as_deref().map_or(0.0, |t| t.secs);
    let dt = state.last_secs.replace(secs).map_or(0.0, |last| (secs - last).rem_euclid(SIM_VISUAL_WRAP_S));
    let on = pixel_world_on(&mode, &cam, &field) && cam.px_per_tile >= FAN_MIN_PX_PER_TILE;
    let still = outlets.as_deref().is_some_and(|o| o.still);
    let fans: Vec<&PlantOutlet> = outlets.as_deref().filter(|_| on)
        .map_or_else(Vec::new, |o| o.rows.iter().filter(|o| o.fan).collect());
    let PlantFanState { mesh, material, fans: known, .. } = &mut *state;
    known.retain(|key, fan| {
        let keep = fans.iter().any(|o| (o.site, o.slot) == *key);
        if !keep {
            commands.entity(fan.entity).despawn();
        }
        keep
    });
    for o in fans {
        let Some(at) = outlet_pos(o, &field, 0.05) else { continue };
        let target = fan_target_speed(o.work);
        let across = FAN_RADIUS_M / TILE_METRES_GAMEPLAY;
        let pose = |angle: f32| Transform {
            translation: at,
            rotation: Quat::from_rotation_y(angle),
            scale: Vec3::new(across, field.units_per_metre, across),
        };
        if let Some(fan) = known.get_mut(&(o.site, o.slot)) {
            (fan.angle, fan.speed) = turn_fan(fan.angle, fan.speed, target, dt, still);
            if let Ok((mut tf, mut vis)) = placed.get_mut(fan.entity) {
                tf.set_if_neq(pose(fan.angle));
                vis.set_if_neq(Visibility::Inherited);
            }
            continue;
        }
        // A fan that comes into view is already at speed.
        let angle = f32::from(o.slot) * 0.7;
        let entity = commands.spawn((
            PlantFan,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            pose(angle),
            Visibility::Inherited,
            NotShadowCaster,
            layer(),
            Pickable::IGNORE,
        )).id();
        known.insert((o.site, o.slot), FanSpin { entity, angle, speed: target });
    }
}

#[derive(Component)]
pub(crate) struct FlareLightSlot(usize);

/// Unsteady brightness of burning gas, 0.7..1.
fn flare_flicker(secs: f32, phase: f32) -> f32 {
    let t = secs + phase;
    0.85 + 0.09 * (t * 9.1).sin() + 0.06 * (t * 15.7 + 1.3).sin()
}

/// Firelight brightness; reduced motion holds it at the flicker's middle.
fn flare_brightness(secs: f32, phase: f32, still: bool) -> f32 {
    if still { 0.85 } else { flare_flicker(secs, phase) }
}

/// Night firelight under the burning flares nearest the camera.
pub(crate) fn sync_flare_lights(
    mut commands: Commands,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    outlets: Option<Res<PlantOutlets>>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    time: Option<Res<SimVisualTime>>,
    mut slots: Query<(&FlareLightSlot, &mut PointLight, &mut Transform, &mut Visibility)>,
) {
    let night_k = lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor));
    // By day the sun drowns the flame's light, as it does the lamps'.
    let on = cam.active && field.is_ready() && night_k > 0.4;
    let still = outlets.as_deref().is_some_and(|o| o.still);
    let mut burning: Vec<&PlantOutlet> = outlets.as_deref().filter(|_| on).map_or_else(Vec::new, |o| {
        o.rows.iter().filter(|o| o.kind == EmitterKind::Flare && o.work > 0.0).collect()
    });
    if slots.is_empty() {
        if !burning.is_empty() {
            for i in 0..FLARE_LIGHTS {
                commands.spawn((
                    FlareLightSlot(i),
                    PointLight {
                        intensity: 0.0,
                        color: Color::srgb(1.0, 0.58, 0.24),
                        range: FLARE_RANGE,
                        radius: 0.15,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::default(),
                    Visibility::Hidden,
                    layer(),
                ));
            }
        }
        return;
    }
    burning.sort_by(|a, b| a.xy.distance_squared(cam.focus).total_cmp(&b.xy.distance_squared(cam.focus)));
    let secs = time.as_deref().map_or(0.0, |t| t.secs);
    for (slot, mut light, mut tf, mut vis) in &mut slots {
        let lit = burning.get(slot.0).and_then(|o| Some((o, outlet_pos(o, &field, 3.0)?)));
        let Some((o, at)) = lit else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        tf.translation = at;
        light.intensity = FLARE_LUMENS * night_k * o.work.min(1.0).sqrt() * flare_brightness(secs, f32::from(o.slot), still);
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fan_spins_up_with_its_plant_and_coasts_to_a_stop() {
        let full = fan_target_speed(1.0);
        assert!(full > fan_target_speed(0.3) && fan_target_speed(0.3) > 0.0);
        let mut speed = 0.0;
        for _ in 0..600 {
            speed = spin(0.0, speed, full, 1.0 / 30.0).1;
        }
        assert!((speed - full).abs() < 0.02 * full, "{speed}");
        let coasting = spin(0.0, speed, 0.0, 1.0).1;
        assert!(coasting > 0.0 && coasting < speed, "it slows, it does not snap to a stop");
        for _ in 0..1200 {
            speed = spin(0.0, speed, fan_target_speed(0.0), 1.0 / 30.0).1;
        }
        assert!(speed < 0.01);
        assert_eq!(spin(1.0, full, full, 0.0).0, 1.0, "a paused game holds the blades still");
    }

    #[test]
    fn reduced_motion_holds_the_blades_and_the_firelight() {
        let full = fan_target_speed(1.0);
        assert_eq!(turn_fan(1.0, full, full, 0.5, true).0, 1.0, "a running fan stands still");
        assert!(turn_fan(1.0, full, full, 0.1, false).0 > 1.0, "and turns again with the option off");
        assert_eq!(turn_fan(1.0, full, 0.0, 0.5, true), (1.0, 0.0), "a plant that stopped stays stopped");
        assert!((0..50).all(|i| flare_brightness(i as f32 * 0.05, 0.0, true) == 0.85));
    }

    #[test]
    fn firelight_flickers_but_never_goes_out() {
        let samples: Vec<f32> = (0..500).map(|i| flare_flicker(i as f32 * 0.05, 0.0)).collect();
        assert!(samples.iter().all(|v| (0.69..=1.01).contains(v)));
        assert!(samples.iter().any(|v| *v < 0.8) && samples.iter().any(|v| *v > 0.93));
    }
}
