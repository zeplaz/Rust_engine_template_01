//! Concrete batching stub (I4-02) — local mix + cure timer on mixer sites.

use bevy::prelude::*;

/// Local batch state on concrete mixer / integrated plants.
#[derive(Component, Clone, Debug)]
pub struct ConcreteBatchState {
    pub volume_m3: f32,
    pub cure_ticks_remaining: u32,
}

impl Default for ConcreteBatchState {
    fn default() -> Self {
        Self {
            volume_m3: 0.0,
            cure_ticks_remaining: 0,
        }
    }
}

#[derive(Component, Clone, Copy, Debug)]
pub struct ConcreteBatchRegistered;

pub fn register_concrete_batch_on_activation_system(
    mut commands: Commands,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    q: Query<
        (Entity, &crate::economy::activation::BuildingDefinitionRef),
        (
            With<crate::economy::activation::IndustrialFacilityActivated>,
            Without<ConcreteBatchRegistered>,
        ),
    >,
) {
    for (entity, def_ref) in &q {
        use crate::construction::IndustrialSupplyChainRole as Role;
        let role = registry.as_ref()
            .and_then(|registry| registry.get(&def_ref.catalog_id))
            .and_then(|def| Role::resolve(&def.base_catalog_id, def.supply_chain_role))
            .or_else(|| Role::from_catalog_id(&def_ref.catalog_id));
        if matches!(role, Some(Role::ConcreteMixer | Role::IntegratedPlant)) {
            commands.entity(entity).insert((
                ConcreteBatchState {
                    volume_m3: 8.0,
                    cure_ticks_remaining: 30,
                },
                ConcreteBatchRegistered,
            ));
        }
    }
}

/// Cure ticks are gameplay steps ([`SimStepClock`]).
pub fn tick_concrete_batch_cure_system(
    clock: Res<crate::systems::sim_control::SimStepClock>,
    mut q: Query<&mut ConcreteBatchState>,
) {
    for mut batch in &mut q {
        batch.cure_ticks_remaining = batch.cure_ticks_remaining.saturating_sub(clock.due);
    }
}
