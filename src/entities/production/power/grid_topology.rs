//! Rebuild **electrical grid membership** from the utility graph (PG-0).
//! Hosts collect connected loads on the same feeder island — no radius hack.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::entities::production::power::components::{
    ElectricalComponent, ElectricalGrid, PowerLineComponent, TransformerComponent,
};
use crate::entities::structure::components::Building;
use crate::infrastructure::{
    power_blocked_link_ids, reachable_utility_node_ids_with_buses, AttachRect, NodeCellIndex,
    PowerAttachBook, UtilityConnection, UtilityGraph, UtilityNetworkKind, POWER_ATTACH_SNAP_M,
};

/// Fired when a host bus `ElectricalGrid` exceeds capacity (legacy `check_for_overloads_system` parity).
#[derive(Message, Debug, Clone)]
pub struct GridOverloadEvent {
    pub grid_entity: Entity,
    pub total_load: f32,
    pub total_capacity: f32,
}

/// Hosts and loads attach by footprint ([`PowerAttachBook`], PG-7); entities the book does not
/// cover (bare power runtime hosts) attach by the snap ring around their transform cell.
pub fn rebuild_electrical_grid_topology(
    utility: Option<Res<UtilityGraph>>,
    presentation: Option<Res<crate::render::PowerMapOverlayPresentation>>,
    book: Option<Res<PowerAttachBook>>,
    mut hosts: Query<
        (Entity, &Transform, &mut ElectricalGrid),
        Or<(With<TransformerComponent>, With<PowerLineComponent>)>,
    >,
    buildings: Query<
        (Entity, &Transform, &UtilityConnection),
        (With<Building>, With<ElectricalComponent>),
    >,
) {
    let Some(utility) = utility else {
        for (_, _, mut grid) in &mut hosts {
            grid.members.clear();
        }
        return;
    };
    let blocked: HashSet<u64> = power_blocked_link_ids(&utility, presentation.as_deref(), None, None);
    let index = NodeCellIndex::build(&utility);
    let book = book.as_deref();
    let buses = book.map_or(&[][..], |b| b.buses.as_slice());
    let attach_of = |entity: Entity, tf: &Transform| -> Vec<u64> {
        book.and_then(|b| b.attach.get(&entity).cloned())
            .unwrap_or_else(|| index.attach(&[AttachRect::cell_under(tf)], POWER_ATTACH_SNAP_M))
    };

    for (host_entity, host_tf, mut grid) in &mut hosts {
        grid.members.clear();
        let host_nodes = attach_of(host_entity, host_tf);
        if host_nodes.is_empty() {
            continue;
        }
        let island = reachable_utility_node_ids_with_buses(&utility, host_nodes, &blocked, buses);
        if island.is_empty() {
            continue;
        }
        for (b_entity, b_tf, utility_conn) in buildings.iter() {
            if utility_conn.kind != UtilityNetworkKind::Power || !utility_conn.connected {
                continue;
            }
            if attach_of(b_entity, b_tf).iter().any(|id| island.contains(id)) {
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

/// PG-15 — fire the same [`GridOverloadEvent`] from flow yard loading (authority) so UX /
/// embers / thermal can leave the radius-era [`ElectricalGrid`] totals.
pub fn emit_grid_overload_from_flow_system(
    flow: Res<super::flow::PowerFlowBook>,
    mut writer: MessageWriter<GridOverloadEvent>,
) {
    let mut yards: Vec<_> = flow.yard_loading.iter().collect();
    yards.sort_by_key(|(e, _)| e.to_bits());
    for (entity, loading) in yards {
        if loading.overloaded() {
            writer.write(GridOverloadEvent {
                grid_entity: *entity,
                total_load: loading.mw,
                total_capacity: loading.rating_mw,
            });
        }
    }
}
