//! The rolling doors of fire stations. A door rolls up while an engine drives through it and comes
//! down behind it. Presentation only: engines are placed by `presentation::truck_view`.

use bevy::prelude::*;

use super::super::camera::PixelWorldCameraFrame;
use super::super::field::PixelWorldTerrainField;
use super::super::power_lights::broken_roof_tiles;
use super::super::terrain::MeshBuf;
use super::fire_station_look::{door_panel, door_tops, floors};
use super::{layer, p3, pixel_world_on, site_vertical_extent, LayerAssets};
use crate::economy::logistics::orders::fire_station::{HallKind, StationBays, StationHall};
use crate::economy::logistics::orders::LogisticsSiteRegistry;
use crate::gui::WorldPresentationMode;
use crate::presentation::truck_view::YardDrive;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};
use crate::systems::sim_control::SimTimeMicros;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim seconds a door takes to roll all the way up.
const ROLL_SECS: f32 = 1.2;
/// A door is wanted open for an engine this far inside and outside of it (tiles).
const INSIDE: f32 = 1.3;
const OUTSIDE: f32 = 0.95;
/// What still shows of a door that is rolled up.
const ROLLED: f32 = 0.05;

/// One door: which way it faces, where, and how far it is rolled up (0 shut, 1 open).
#[derive(Component)]
pub(crate) struct StationDoor {
    station: Entity,
    foot: Vec2,
    out: Vec2,
    half: f32,
    open: f32,
}

impl StationDoor {
    fn wanted_by(&self, engine: Vec2) -> bool {
        let to = engine - self.foot;
        to.perp_dot(self.out).abs() < self.half && (-INSIDE..OUTSIDE).contains(&to.dot(self.out))
    }

    /// Rolls towards open or shut for `secs`; whether it moved.
    fn roll(&mut self, open: bool, secs: f32) -> bool {
        let to = if open { 1.0 } else { 0.0 };
        let step = secs / ROLL_SECS;
        let next = self.open + (to - self.open).clamp(-step, step);
        std::mem::replace(&mut self.open, next) != next
    }

    fn shown(&self) -> Vec3 {
        Vec3::new(1.0, 1.0 - self.open * (1.0 - ROLLED), 1.0)
    }
}

/// What a station's doors were last put up for.
#[derive(PartialEq)]
pub(crate) struct Hung {
    station: Entity,
    hall: StationHall,
    ground: f32,
    broken: Vec<IVec2>,
}

#[derive(Default)]
pub(crate) struct DoorLayerState {
    hung: Vec<Hung>,
    material: Option<Handle<StandardMaterial>>,
    micros: u64,
}

/// The voxel view (one domain).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DoorView<'w> {
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    time: Option<Res<'w, SimTimeMicros>>,
    registry: Option<Res<'w, LogisticsSiteRegistry>>,
}

/// Hangs the doors of every finished station and rolls them for the engines driving through.
pub(crate) fn sync_fire_station_doors(
    mut commands: Commands,
    view: DoorView,
    stations: Query<(
        Entity,
        &StationBays,
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&crate::construction::SiteColumnIntegrity>,
        Option<&crate::construction::DestructibleDamage>,
    )>,
    engines: Query<&YardDrive>,
    mut doors: Query<(Entity, &mut StationDoor, &mut Transform)>,
    mut assets: LayerAssets,
    mut state: Local<DoorLayerState>,
) {
    let field = view.field.as_ref();
    let mut hung = Vec::new();
    if pixel_world_on(&view.mode, &view.cam, &view.field) {
        for (station, bays, planned, site, fp, columns, damage) in &stations {
            if site.phase != SiteConstructionPhase::Operational {
                continue;
            }
            let Some(broken) = broken_roof_tiles(&fp.tiles, columns, damage, None) else { continue };
            let Some((_, roof)) = site_vertical_extent(planned, site, 1.0, fp.tiles.iter(), field) else { continue };
            let ground = roof - 3.0 * f32::from(floors(HallKind::FireStation)) * field.units_per_metre;
            hung.push(Hung { station, hall: bays.hall, ground, broken });
        }
        hung.sort_by_key(|h| h.station);
    }
    if state.hung != hung {
        // Doors of stations that stay as they were are left alone, open or shut.
        let same = |s: Entity| hung.iter().any(|h| h.station == s && state.hung.contains(h));
        for (entity, ..) in doors.iter().filter(|(_, d, _)| !same(d.station)) {
            commands.entity(entity).despawn();
        }
        let material = state.material.clone().unwrap_or_else(|| {
            assets.materials.add(StandardMaterial { perceptual_roughness: 0.7, double_sided: true, cull_mode: None, ..default() })
        });
        for h in hung.iter().filter(|h| !state.hung.contains(h)) {
            hang(&mut commands, &mut assets, &material, h, field.units_per_metre);
        }
        state.material = Some(material);
        state.hung = hung;
    }

    let now = view.time.as_ref().map_or(0, |t| t.0);
    let secs = now.saturating_sub(state.micros) as f32 / 1e6 * view.registry.as_ref().map_or(1.0, |r| r.travel.seconds_per_tick);
    state.micros = now;
    let driving: Vec<Vec2> = engines.iter().filter_map(|d| Some(d.at_doors()? / TILE_METRES_GAMEPLAY)).collect();
    for (_, mut door, mut at) in &mut doors {
        let open = driving.iter().any(|e| door.wanted_by(*e));
        if door.bypass_change_detection().roll(open, secs) {
            at.scale = door.shown();
        }
    }
}

fn hang(commands: &mut Commands, assets: &mut LayerAssets, material: &Handle<StandardMaterial>, h: &Hung, units_per_metre: f32) {
    let (tops, top_m, wide_m) = door_tops(h.hall);
    let right = h.hall.right();
    let mut buf = MeshBuf::default();
    door_panel(&mut buf, wide_m, p3(right.x, right.y, 0.0), units_per_metre);
    let mesh = assets.meshes.add(buf.into_mesh());
    for top in tops {
        let tile = top.clamp(h.hall.min, h.hall.max - Vec2::splat(0.01)).floor().as_ivec2();
        if h.broken.contains(&tile) {
            continue;
        }
        commands.spawn((
            StationDoor { station: h.station, foot: top, out: h.hall.out, half: 0.5 * wide_m / TILE_METRES_GAMEPLAY, open: 0.0 },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(p3(top.x, top.y, h.ground + top_m * units_per_metre)),
            layer(),
            Pickable::IGNORE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_door_an_engine_drives_through_opens_and_it_shuts_again() {
        let station = StationBays::on_plot(Vec2::new(10.0, 23.0), Vec2::new(13.0, 25.0), Some(Vec2::new(11.5, 22.5)));
        let (tops, _, wide_m) = door_tops(station.hall);
        let mut doors: Vec<StationDoor> = tops
            .iter()
            .map(|t| StationDoor { station: Entity::PLACEHOLDER, foot: *t, out: station.hall.out, half: 0.5 * wide_m / TILE_METRES_GAMEPLAY, open: 0.0 })
            .collect();
        let way = station.way_out(station.bays[1]);
        for at in [station.bays[1], way[0], way[1]] {
            let open: Vec<bool> = doors.iter().map(|d| d.wanted_by(at)).collect();
            assert_eq!(open.iter().filter(|o| **o).count(), 1, "{at}");
            assert!(open[1]);
        }
        assert!(!doors[1].wanted_by(way[2]), "shut once it is on the road");
        assert!(doors[1].roll(true, ROLL_SECS * 0.5) && doors[1].open == 0.5);
        doors[1].roll(true, ROLL_SECS);
        assert!(doors[1].shown().y < 0.1 && !doors[1].roll(true, 1.0));
        doors[1].roll(false, ROLL_SECS);
        assert_eq!(doors[1].shown(), Vec3::ONE);
    }
}
