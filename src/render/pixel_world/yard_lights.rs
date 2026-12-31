//! Lights of a working yard: the lamps on its lighting mast, and the beacon on the crew's hut. The
//! beacon stands still and yellow while the yard waits; while a truck is handled there it turns and
//! pulses from yellow to blue and back. Presentation only: the order sim says where trucks stand.

use bevy::prelude::*;

use super::layers::layer;
use super::motion_still;
use super::power_lights::{beacon_beams, beacon_lamp, lamp_dusk, lamp_night_strength, push_glow_disc, push_marker, BeaconTurn, LampAnchor, LampClock, LampSize, PowerLampMaterials};
use super::terrain::MeshBuf;
use super::yard_look::push_mast_lamps;
use crate::economy::logistics::orders::{LogisticsOrdersSnapshotRes, SiteId};
use crate::gui::ReducedMotionSettings;

/// One yard's lights (world 3D where not said otherwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct YardLightPlace {
    /// Where its trucks call; `None` never works.
    pub site: Option<SiteId>,
    /// Foot of the mast and the yard's corners (tile units).
    pub mast: Vec2,
    pub yard: [Vec2; 2],
    /// Ground height and display units per metre.
    pub base: f32,
    pub upm: f32,
    /// Roof of the crew's hut.
    pub beacon: Option<Vec3>,
}

/// A small lamp at a yard's gate, on at night only (world 3D).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GateLamp {
    pub at: Vec3,
    pub ground: f32,
}

/// Yards with lights; empty while the voxel view is off. Sole writer
/// [`super::yards::sync_pixel_world_yard_stock`].
#[derive(Resource, Debug, Default)]
pub(crate) struct YardLightPlaces {
    pub yards: Vec<YardLightPlace>,
    pub gate_lamps: Vec<GateLamp>,
}

impl YardLightPlaces {
    pub fn is_empty(&self) -> bool {
        self.yards.is_empty() && self.gate_lamps.is_empty()
    }
}

/// What the yards add to the lamps that throw real light. Sole writer [`sync_yard_lights`].
#[derive(Resource, Debug, Default)]
pub(crate) struct YardLampAnchors(pub Vec<LampAnchor>);

/// Yellow to blue and back (Hz). Two pulses a cycle, well under the 3 Hz flash limit.
const TINT_HZ: f32 = 0.5;
const YELLOW: LinearRgba = LinearRgba::rgb(1.0, 0.62, 0.02);
const BLUE: LinearRgba = LinearRgba::rgb(0.03, 0.22, 1.0);
/// Beams against those of a fire station: they stay over the yard.
const BEAM_SIZE: f32 = 0.7;

/// Colour of a working yard's beacon: it dims between its two colours, so each comes as a pulse.
/// At rest it holds blue, which still reads apart from a waiting yard's yellow.
#[must_use]
pub(super) fn beacon_tint(seconds: f32, still: bool) -> LinearRgba {
    if still {
        return BLUE;
    }
    let to_blue = 0.5 - 0.5 * (seconds * TINT_HZ * std::f32::consts::TAU).cos();
    let shine = 0.3 + 0.7 * (2.0 * to_blue - 1.0).powi(2);
    let mixed = YELLOW.mix(&BLUE, to_blue) * shine;
    mixed.with_alpha(1.0)
}

/// Lens and beams of working beacons, and bulbs and glow of gate lamps; [`animate_yard_beacons`]
/// tints them.
#[derive(Resource)]
pub(crate) struct YardBeaconMaterials {
    lens: Handle<StandardMaterial>,
    beams: Handle<StandardMaterial>,
    gate_bulb: Handle<StandardMaterial>,
    gate_glow: Handle<StandardMaterial>,
}

impl FromWorld for YardBeaconMaterials {
    fn from_world(world: &mut World) -> Self {
        let glow = world.get_resource_or_init::<PowerLampMaterials>().glow.clone();
        let mut mats = world.resource_mut::<Assets<StandardMaterial>>();
        // As the street lamps' glow, but with a strength of its own.
        let glow = mats.get(&glow).cloned().unwrap_or_default();
        let plain = StandardMaterial { unlit: true, fog_enabled: false, ..default() };
        Self {
            lens: mats.add(plain.clone()),
            gate_bulb: mats.add(plain.clone()),
            gate_glow: mats.add(glow),
            beams: mats.add(StandardMaterial { alpha_mode: AlphaMode::Add, double_sided: true, cull_mode: None, ..plain }),
        }
    }
}

pub(crate) fn animate_yard_beacons(
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    places: Res<YardLightPlaces>,
    materials: Res<YardBeaconMaterials>,
    mut assets: ResMut<Assets<StandardMaterial>>,
) {
    if places.is_empty() {
        return;
    }
    let tint = beacon_tint(clock.secs, motion_still(motion.as_deref()));
    // The beams have to show on sunlit gravel as well.
    let night = night.as_deref().map_or(0.0, |n| n.night_factor);
    let strength = lamp_night_strength(night).max(0.55);
    let dusk = (lamp_dusk(night) * 20.0).round() / 20.0;
    let grey = |k: f32| LinearRgba::rgb(k, k, k);
    for (handle, colour) in [
        (&materials.lens, tint),
        (&materials.beams, (tint * strength).with_alpha(1.0)),
        (&materials.gate_bulb, grey(0.25 + 0.75 * dusk)),
        (&materials.gate_glow, grey(dusk)),
    ] {
        if assets.get(handle).is_some_and(|m| m.base_color != colour.into()) {
            if let Some(mut material) = assets.get_mut(handle) {
                material.base_color = colour.into();
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct YardLightState {
    working: Vec<bool>,
    drawn: Vec<Entity>,
}

/// Draws the yards' lights anew when a yard, or whether it is working, changes.
pub(crate) fn sync_yard_lights(
    mut commands: Commands,
    places: Res<YardLightPlaces>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    lamps: Res<PowerLampMaterials>,
    beacons: Res<YardBeaconMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut anchors: ResMut<YardLampAnchors>,
    mut state: Local<YardLightState>,
) {
    let snapshot_changed = snapshot.as_ref().is_some_and(|s| s.is_changed());
    if !places.is_changed() && !snapshot_changed {
        return;
    }
    let busy = |site: SiteId| snapshot.as_ref().is_some_and(|s| s.0.truck_standing_at(site));
    let working: Vec<bool> = places.yards.iter().map(|p| p.beacon.is_some() && p.site.is_some_and(busy)).collect();
    if !places.is_changed() && state.working == working {
        return;
    }
    for entity in state.drawn.drain(..) {
        commands.entity(entity).despawn();
    }
    let mut lit = Vec::new();
    let (mut bulbs, mut glow) = (MeshBuf::default(), MeshBuf::default());
    let mut spawn = |mesh: MeshBuf, material: &Handle<StandardMaterial>, at: Vec3, turning: bool| {
        let mut drawn = commands.spawn((
            Mesh3d(meshes.add(mesh.into_mesh())),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at),
            bevy::light::NotShadowCaster,
            layer(),
            Pickable::IGNORE,
        ));
        if turning {
            drawn.insert(BeaconTurn { turning });
        }
        state.drawn.push(drawn.id());
    };
    let yellow = YELLOW.to_f32_array();
    for (place, works) in places.yards.iter().zip(&working) {
        let lamp = push_mast_lamps(&mut bulbs, place.mast, place.base, place.upm);
        // Four small lamps in one halo; together they throw as much as a flood light.
        push_glow_disc(&mut glow, lamp, Vec3::X, Vec3::Z, LampSize::Small.measures().halo_r, [1.0, 0.88, 0.62, 0.8]);
        let [lo, hi] = place.yard;
        let middle = lo.midpoint(hi);
        let pool = Vec3::new(middle.x, place.base + 0.03, -middle.y);
        push_glow_disc(&mut glow, pool, Vec3::X, Vec3::Z, (hi - lo).max_element() * 0.7, [1.0, 0.88, 0.62, 0.12]);
        // The lamps point at the yard, so their light falls round its middle.
        lit.push(LampAnchor::yard_mast(Vec3::new(middle.x, lamp.y, -middle.y)));
        let Some(roof) = place.beacon else { continue };
        let at = roof + Vec3::Y * 0.05;
        if *works {
            spawn(beacon_lamp([1.0; 4], [0.12, 0.12, 0.12, 1.0]), &beacons.lens, at, true);
            spawn(beacon_beams([1.0, 1.0, 1.0, 0.85], BEAM_SIZE), &beacons.beams, at, true);
            lit.push(LampAnchor::yard_beacon(at));
        } else {
            spawn(beacon_lamp(yellow, [0.16, 0.10, 0.01, 1.0]), &lamps.bulb, at, false);
        }
    }
    if !places.yards.is_empty() {
        spawn(bulbs, &lamps.bulb, Vec3::ZERO, false);
        spawn(glow, &lamps.glow, Vec3::ZERO, false);
    }
    if !places.gate_lamps.is_empty() {
        let (mut bulbs, mut glow) = (MeshBuf::default(), MeshBuf::default());
        for lamp in &places.gate_lamps {
            push_marker(&mut bulbs, &mut glow, lamp.at, lamp.ground);
        }
        spawn(bulbs, &beacons.gate_bulb, Vec3::ZERO, false);
        spawn(glow, &beacons.gate_glow, Vec3::ZERO, false);
    }
    anchors.0 = lit;
    state.working = working;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::snapshot::VehicleRow;
    use crate::economy::logistics::orders::{CargoClassMask, OwnerId, VehicleId};

    fn truck_at(at: SiteId) -> VehicleRow {
        VehicleRow {
            id: VehicleId(1),
            owner: OwnerId::PLAYER,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 20,
            phase: "unloading",
            order: None,
            cargo: None,
            load: 0,
            at,
            from: at,
            to: at,
            fraction: Some(0.0),
            unknown_legacy_held: false,
            confirmed_pose_m: None,
            road_held: false,
            rail: false,
        }
    }

    #[test]
    fn gate_lamps_glow_without_taking_a_light() {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<PowerLampMaterials>()
            .init_resource::<YardBeaconMaterials>()
            .init_resource::<YardLampAnchors>()
            .add_systems(Update, sync_yard_lights);
        let lamp = GateLamp { at: Vec3::new(1.0, 0.1, -1.0), ground: 0.0 };
        app.insert_resource(YardLightPlaces { yards: Vec::new(), gate_lamps: vec![lamp] });
        app.update();
        assert_eq!(app.world_mut().query::<&Mesh3d>().iter(app.world()).count(), 2, "bulbs and glow");
        assert!(app.world().resource::<YardLampAnchors>().0.is_empty());
    }

    #[test]
    fn the_beacon_pulses_between_yellow_and_blue_and_rests_blue() {
        let half = 0.5 / TINT_HZ;
        let near = |a: LinearRgba, b: LinearRgba| (a.to_vec4() - b.to_vec4()).length() < 1e-3;
        assert!(near(beacon_tint(0.0, false), YELLOW) && near(beacon_tint(half, false), BLUE));
        let sum = |c: LinearRgba| c.red + c.green + c.blue;
        let between = sum(beacon_tint(half * 0.5, false));
        assert!(between < 0.5 * sum(YELLOW) && between < 0.5 * sum(BLUE), "dim in between");
        assert!(near(beacon_tint(0.3, true), BLUE) && near(beacon_tint(1.3, true), BLUE), "no motion");
    }

    #[test]
    fn only_a_yard_with_a_truck_in_it_turns_its_beacon() {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<PowerLampMaterials>()
            .init_resource::<YardBeaconMaterials>()
            .init_resource::<YardLampAnchors>()
            .add_systems(Update, sync_yard_lights);
        let place = |site: u32, x: f32| YardLightPlace {
            site: Some(SiteId(site)),
            mast: Vec2::new(x, 0.3),
            yard: [Vec2::new(x, 0.0), Vec2::new(x + 2.0, 2.0)],
            base: 0.0,
            upm: 1.0 / 16.0,
            beacon: Some(Vec3::new(x + 1.0, 0.2, -1.0)),
        };
        app.insert_resource(YardLightPlaces { yards: vec![place(1, 0.0), place(2, 10.0)], gate_lamps: Vec::new() });
        let turning = |app: &mut App| {
            app.update();
            let mut found = app.world_mut().query::<(&BeaconTurn, &Transform)>();
            found.iter(app.world()).map(|(_, at)| at.translation.x).collect::<Vec<_>>()
        };
        assert!(turning(&mut app).is_empty(), "both wait");
        assert_eq!(app.world().resource::<YardLampAnchors>().0.len(), 2, "both lit");

        let mut snapshot = LogisticsOrdersSnapshotRes::default();
        snapshot.0.vehicles.push(truck_at(SiteId(2)));
        app.insert_resource(snapshot);
        assert_eq!(turning(&mut app), vec![11.0, 11.0], "lens and beams of the second");

        app.insert_resource(LogisticsOrdersSnapshotRes::default());
        assert!(turning(&mut app).is_empty(), "the truck has left");
        app.insert_resource(YardLightPlaces::default());
        app.update();
        assert_eq!(app.world_mut().query::<&Mesh3d>().iter(app.world()).count(), 0);
        assert!(app.world().resource::<YardLampAnchors>().0.is_empty());
    }
}
