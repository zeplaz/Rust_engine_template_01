//! PG-15 — overload signals from [`PowerFlowBook`] yard loading (one model).
//!
//! Legacy `ElectricalGrid` rebuild / recalc / purge / host-total emit were transitional and
//! retired once activation e2e + districts + UX read flow. Do not revive radius-era totals.

use bevy::prelude::*;

/// Fired when a yard (or legacy host) exceeds capacity — UX toast, embers, thermal stress.
#[derive(Message, Debug, Clone)]
pub struct GridOverloadEvent {
    pub grid_entity: Entity,
    pub total_load: f32,
    pub total_capacity: f32,
}

/// Fire [`GridOverloadEvent`] from flow yard loading (authority).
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
