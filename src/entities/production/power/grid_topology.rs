//! Rebuild **electrical grid membership** from the utility graph (PG-0).
//! Hosts collect connected loads on the same feeder island — no radius hack.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::entities::production::power::components::{
    ElectricalComponent, ElectricalGrid, PowerLineComponent, TransformerComponent,
};
use crate::entities::structure::components::Building;
use crate::infrastructure::{
    graph_node_id_at_transform, reachable_utility_node_ids, UtilityConnection, UtilityGraph,
    UtilityNetworkKind,
};

/// Legacy radius resource retained for tests/plugins that still insert it (unused by rebuild).
#[derive(Resource, Clone, Copy, Debug)]
pub struct GridConnectionRadiusSq(pub f32);

impl Default for GridConnectionRadiusSq {
    fn default() -> Self {
        Self(48.0 * 48.0)
    }
}

/// Fired when a host bus `ElectricalGrid` exceeds capacity (legacy `check_for_overloads_system` parity).
#[derive(Message, Debug, Clone)]
pub struct GridOverloadEvent {
    pub grid_entity: Entity,
    pub total_load: f32,
    pub total_capacity: f32,
}

pub fn rebuild_electrical_grid_topology(
    utility: Option<Res<UtilityGraph>>,
    presentation: Option<Res<crate::render::PowerMapOverlayPresentation>>,
    mut hosts: Query<
        (&Transform, &mut ElectricalGrid),
        Or<(With<TransformerComponent>, With<PowerLineComponent>)>,
    >,
    buildings: Query<
        (Entity, &Transform, &UtilityConnection),
        (With<Building>, With<ElectricalComponent>),
    >,
) {
    let Some(utility) = utility else {
        for (_, mut grid) in &mut hosts {
            grid.members.clear();
        }
        return;
    };
    let blocked: HashSet<u64> = presentation
        .as_deref()
        .map(|p| {
            p.damaged_link_ids
                .iter()
                .chain(p.destroyed_link_ids.iter())
                .copied()
                .collect()
        })
        .unwrap_or_default();

    for (host_tf, mut grid) in &mut hosts {
        grid.members.clear();
        let Some(host_node) = graph_node_id_at_transform(&utility, host_tf) else {
            continue;
        };
        let island = reachable_utility_node_ids(&utility, [host_node], &blocked);
        if island.is_empty() {
            continue;
        }
        for (b_entity, b_tf, utility_conn) in buildings.iter() {
            if utility_conn.kind != UtilityNetworkKind::Power || !utility_conn.connected {
                continue;
            }
            let Some(b_node) = graph_node_id_at_transform(&utility, b_tf) else {
                continue;
            };
            if island.contains(&b_node) {
                grid.members.insert(b_entity);
            }
        }
    }
}

pub fn recalculate_grid_totals_from_members(
    mut grids: Query<(Entity, &mut ElectricalGrid, &ElectricalComponent)>,
    loads: Query<&ElectricalComponent>,
) {
    for (_host, mut grid, host_ec) in &mut grids {
        let members: Vec<Entity> = grid.members.iter().copied().collect();
        grid.total_load = 0.0;
        grid.total_capacity = host_ec.capacity;
        for member in members {
            if let Ok(ec) = loads.get(member) {
                grid.total_load += ec.current_load;
                grid.total_capacity += ec.capacity;
            }
        }
    }
}

pub fn purge_removed_power_components_from_grids(
    mut grids: Query<&mut ElectricalGrid>,
    mut removed: RemovedComponents<ElectricalComponent>,
) {
    for entity in removed.read() {
        for mut grid in &mut grids {
            grid.members.remove(&entity);
            grid.connected_grids.remove(&entity);
        }
    }
}

pub fn purge_stale_grid_references(
    mut grids: Query<&mut ElectricalGrid>,
    live_grid_host: Query<Entity, Or<(With<TransformerComponent>, With<PowerLineComponent>)>>,
    valid_member: Query<Entity, (With<Building>, With<ElectricalComponent>)>,
) {
    for mut grid in &mut grids {
        grid.members.retain(|&e| valid_member.contains(e));
        grid.connected_grids
            .retain(|&e| live_grid_host.contains(e));
    }
}

pub fn emit_grid_overload_signals(
    grids: Query<
        (Entity, &ElectricalGrid),
        Or<(With<TransformerComponent>, With<PowerLineComponent>)>,
    >,
    mut writer: MessageWriter<GridOverloadEvent>,
) {
    for (entity, grid) in &grids {
        if grid.total_load > grid.total_capacity && grid.total_capacity > f32::EPSILON {
            writer.write(GridOverloadEvent {
                grid_entity: entity,
                total_load: grid.total_load,
                total_capacity: grid.total_capacity,
            });
        }
    }
}
