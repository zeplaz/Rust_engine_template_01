//! Burnt-out vehicles on the ground: one entity per wreck of the order sim, with the charred body
//! of the vehicle it was. Reads the sim; sole writer of [`WreckPresentation`] entities.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::truck_view::{machine_role, truck_role, TruckVoxelDraw};
use super::vehicle_roles::VehicleRoleTable;
use super::vehicle_voxel_mesher::DamageLook;
use super::VehicleMeshState;
use crate::economy::logistics::orders::model::VehicleId;
use crate::economy::logistics::orders::LogisticsOrderSimRes;

/// A drawn wreck and the way it faces.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct WreckPresentation {
    pub id: VehicleId,
    pub heading: Vec2,
}

pub fn sync_wreck_presentation(
    mut commands: Commands,
    sim: Option<Res<LogisticsOrderSimRes>>,
    roles: Res<VehicleRoleTable>,
    drawn: Query<(Entity, &WreckPresentation, &Transform)>,
) {
    let Some(sim) = sim else { return };
    let wrecks = &sim.sim.wrecks;
    let mut have = BTreeSet::new();
    for (entity, wreck, at) in &drawn {
        // A loaded game may use the same number for another wreck.
        if wrecks.get(&wreck.id).is_some_and(|w| w.place_m() == at.translation.truncate()) {
            have.insert(wreck.id);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for wreck in wrecks.values().filter(|w| !have.contains(&w.id)) {
        let role = machine_role(wreck.mode).unwrap_or_else(|| truck_role(false, wreck.class_mask, wreck.capacity_units));
        commands.spawn((
            Name::new(format!("wreck:{}", wreck.id.0)),
            WreckPresentation { id: wreck.id, heading: Vec2::from(wreck.heading) },
            TruckVoxelDraw {
                family_id: roles.family(role).to_owned(),
                state: VehicleMeshState::Wreck,
                damage: DamageLook::default(),
            },
            Transform::from_translation(wreck.place_m().extend(1.9)),
            Sprite { color: Color::srgb(0.10, 0.09, 0.08), custom_size: Some(Vec2::new(8.0, 3.0)), ..default() },
        ));
    }
}
