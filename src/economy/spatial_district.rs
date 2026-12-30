//! Spatial industrial districts — load clusters on transformer yards (I4-04).
//!
//! Reads [`PowerFlowBook`] + [`PowerAttachBook`] (PG-15). Legacy [`ElectricalGrid`]
//! membership is no longer consulted in production.

use bevy::prelude::*;

#[cfg(test)]
use crate::entities::production::power::components::ElectricalComponent;
use crate::entities::production::power::components::TransformerComponent;
use crate::entities::production::power::PowerFlowBook;
use crate::entities::structure::components::Building;
use crate::infrastructure::{PowerAttachBook, PowerBusRole};
use crate::strategic::{BuildSiteTile, PlannedSite, StrategicRasterConfig};
use crate::systems::sim_control::SimControlState;
use crate::terrain::ChunkCellKey;

/// Chunk anchor for an operational facility (logistics + district grouping).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IndustrialDistrictAnchor(pub ChunkCellKey);

#[must_use]
pub fn chunk_key_from_site_tile(origin: BuildSiteTile, cells: UVec2) -> ChunkCellKey {
    let sx = cells.x.max(1);
    let sy = cells.y.max(1);
    let tx = origin.x.max(0);
    let tz = origin.z.max(0);
    let cx = (tx / sx) as i32;
    let cz = (tz / sy) as i32;
    let lx = tx % sx;
    let lz = tz % sy;
    let cell = lz * sx + lx;
    ChunkCellKey::new(IVec2::new(cx, cz), cell)
}

/// Per-transformer-host snapshot after flow / attach publish.
#[derive(Clone, Debug)]
pub struct TransformerHostLoad {
    pub host: Entity,
    pub member_count: usize,
    pub total_load: f32,
    pub capacity: f32,
    pub load_ratio: f32,
    /// Mean distance (metres) from host to members — low = clustered district.
    pub mean_member_distance_m: f32,
}

/// Latest district measurement (proof + witness).
#[derive(Resource, Clone, Debug, Default)]
pub struct IndustrialDistrictSnapshot {
    pub hosts: Vec<TransformerHostLoad>,
}

impl IndustrialDistrictSnapshot {
    #[must_use]
    pub fn dominant_host_load_ratio(&self) -> f32 {
        self.hosts
            .iter()
            .map(|h| h.load_ratio)
            .fold(0.0f32, f32::max)
    }

    #[must_use]
    pub fn clustered_host_count(&self) -> usize {
        self.hosts
            .iter()
            .filter(|h| h.member_count >= 2 && h.mean_member_distance_m < 24.0)
            .count()
    }
}

pub fn attach_district_anchors_system(
    cfg: Option<Res<StrategicRasterConfig>>,
    mut commands: Commands,
    q: Query<(Entity, &PlannedSite), Without<IndustrialDistrictAnchor>>,
) {
    let cells = cfg
        .map(|c| c.cells_per_chunk)
        .unwrap_or(UVec2::new(32, 32));
    for (entity, planned) in &q {
        commands
            .entity(entity)
            .insert(IndustrialDistrictAnchor(chunk_key_from_site_tile(
                planned.origin, cells,
            )));
    }
}

/// District load from flow yard loading + loads on the same island (PG-15).
pub fn measure_spatial_industrial_district_system(
    mut snapshot: ResMut<IndustrialDistrictSnapshot>,
    flow: Option<Res<PowerFlowBook>>,
    attach: Option<Res<PowerAttachBook>>,
    hosts: Query<(Entity, &Transform), With<TransformerComponent>>,
    transforms: Query<&Transform, With<Building>>,
) {
    snapshot.hosts.clear();
    let Some(flow) = flow.as_deref() else {
        return;
    };
    let attach = attach.as_deref();

    for (host_entity, host_tf) in &hosts {
        let island = attach
            .and_then(|book| {
                book.buses
                    .iter()
                    .find(|b| b.owner == Some(host_entity) && b.role == PowerBusRole::Bridge)
            })
            .and_then(|bus| bus.node_ids.first().copied())
            .and_then(|id| flow.island_of_node.get(&id).copied())
            .or_else(|| flow.buildings.get(&host_entity).and_then(|s| s.island));

        let loading = flow.yard_loading.get(&host_entity);
        let rating = loading
            .map(|l| l.rating_mw)
            .filter(|r| *r > f32::EPSILON)
            .or_else(|| {
                attach.and_then(|book| {
                    book.buses
                        .iter()
                        .find(|b| b.owner == Some(host_entity))
                        .map(|b| b.rating_mw)
                })
            })
            .unwrap_or(0.0);
        let mw = loading.map(|l| l.mw).unwrap_or(0.0);

        let mut member_count = 0usize;
        let mut dist_sum = 0.0f32;
        let mut demand_sum = 0.0f32;
        for (entity, state) in &flow.buildings {
            if state.source || state.island != island || island.is_none() {
                continue;
            }
            member_count += 1;
            demand_sum += state.demand_mw;
            if let Ok(tf) = transforms.get(*entity) {
                dist_sum += host_tf.translation.distance(tf.translation);
            }
        }

        if member_count == 0 && mw <= f32::EPSILON && rating <= f32::EPSILON {
            continue;
        }

        let total_load = if mw > f32::EPSILON { mw } else { demand_sum };
        let cap = rating.max(f32::EPSILON);
        let n = member_count.max(1) as f32;
        snapshot.hosts.push(TransformerHostLoad {
            host: host_entity,
            member_count,
            total_load,
            capacity: cap,
            load_ratio: total_load / cap,
            mean_member_distance_m: dist_sum / n,
        });
    }
}

fn sim_running(ctrl: Res<SimControlState>) -> bool {
    ctrl.should_tick()
}

pub struct SpatialDistrictPlugin;

impl Plugin for SpatialDistrictPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<IndustrialDistrictSnapshot>()
            .init_resource::<StrategicRasterConfig>()
            .add_systems(
                Update,
                (
                    attach_district_anchors_system,
                    measure_spatial_industrial_district_system,
                )
                    .chain()
                    .run_if(sim_running),
            );
    }
}

/// Layout helper for tests: loads within `feeder_reach_m` of the host raise its ratio.
/// Does not use the retired radius-era [`ElectricalGrid`] rebuild path.
#[cfg(test)]
pub fn measure_layout_load_ratio(
    smelter_offsets_m: &[(f32, f32)],
    host_capacity: f32,
    feeder_reach_m: f32,
) -> f32 {
    use crate::entities::production::power::{BuildingPowerState, ElementLoading, PowerFlowBook};
    use crate::entities::types::s_flagz::BuildingType;
    use crate::infrastructure::{PowerAttachBook, PowerBus, PowerBusRole};

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.init_resource::<IndustrialDistrictSnapshot>();
    app.init_resource::<PowerFlowBook>();
    app.init_resource::<PowerAttachBook>();

    let host = app
        .world_mut()
        .spawn((
            Transform::from_translation(Vec3::new(0.5, 0.0, 0.5)),
            GlobalTransform::default(),
            TransformerComponent {
                input_voltage: 138_000.0,
                output_voltage: 13_800.0,
            },
            Building {
                building_type: BuildingType::Generic,
            },
        ))
        .id();

    let mut flow = PowerFlowBook::default();
    let mut attach = PowerAttachBook::default();
    // Hand island 0: host yard + in-reach smelters.
    attach.buses.push(
        PowerBus::new(PowerBusRole::Bridge, vec![1]).owned(host, host_capacity),
    );
    flow.island_of_node.insert(1, 0);
    flow.yard_loading.insert(
        host,
        ElementLoading {
            mw: 0.0,
            rating_mw: host_capacity,
        },
    );

    let mut load_mw = 0.0f32;
    let mut member_ids = Vec::new();
    for &(x, z) in smelter_offsets_m {
        let on_feeder = Vec2::new(x, z).length() <= feeder_reach_m;
        let e = app
            .world_mut()
            .spawn((
                Transform::from_translation(Vec3::new(x + 0.5, 0.0, z + 0.5)),
                GlobalTransform::default(),
                Building {
                    building_type: BuildingType::Generic,
                },
                ElectricalComponent {
                    base_load: 2.0,
                    current_load: 2.0,
                    max_transfer: 2.0,
                    capacity: 0.0,
                },
            ))
            .id();
        if on_feeder {
            load_mw += 2.0;
            member_ids.push(e);
            flow.buildings.insert(
                e,
                BuildingPowerState {
                    island: Some(0),
                    demand_mw: 2.0,
                    served_mw: 2.0,
                    source: false,
                    dispatched_mw: 0.0,
                    shed: false,
                },
            );
        }
    }
    if let Some(y) = flow.yard_loading.get_mut(&host) {
        y.mw = load_mw;
    }
    *app.world_mut().resource_mut::<PowerFlowBook>() = flow;
    *app.world_mut().resource_mut::<PowerAttachBook>() = attach;

    app.add_systems(Update, measure_spatial_industrial_district_system);
    app.update();

    let _ = member_ids;
    app.world()
        .resource::<IndustrialDistrictSnapshot>()
        .dominant_host_load_ratio()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clustered_smelters_raise_load_ratio_more_than_spread() {
        let clustered =
            measure_layout_load_ratio(&[(4.0, 0.0), (8.0, 0.0), (12.0, 0.0), (16.0, 0.0)], 4.0, 32.0);
        let spread = measure_layout_load_ratio(
            &[(4.0, 0.0), (200.0, 0.0), (0.0, 200.0), (200.0, 200.0)],
            4.0,
            32.0,
        );
        assert!(
            clustered > spread * 1.5,
            "clustered load ratio {clustered} should exceed spread {spread}"
        );
        assert!(clustered > 1.0, "clustered layout should overload host");
    }

    #[test]
    fn chunk_key_from_adjacent_tiles_differ() {
        let cells = UVec2::new(32, 32);
        let a = chunk_key_from_site_tile(BuildSiteTile { x: 0, z: 0 }, cells);
        let b = chunk_key_from_site_tile(BuildSiteTile { x: 40, z: 0 }, cells);
        assert_ne!(a, b);
    }
}
