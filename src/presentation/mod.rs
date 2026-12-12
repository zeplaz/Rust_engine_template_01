//! Presentation contracts (sprite ASM, visual phases) — never write sim truth.

pub mod formation_view;
pub mod truck_view;
pub mod vehicle_atlas;
pub mod vehicle_grammar;
pub mod vehicle_voxel_mesher;
pub mod visual_asm;

use bevy::prelude::*;

use formation_view::{
    spawn_formation_wrecks_system, sync_formation_presentation, tick_formation_wrecks_system,
    FormationPresentationIndex,
};
use truck_view::{sync_truck_presentation, TruckPresentationIndex};
use vehicle_atlas::load_vehicle_atlas_catalog_system;
use vehicle_grammar::load_vehicle_grammar_registry_system;
use vehicle_voxel_mesher::bake_vehicle_voxel_meshes_system;
use visual_asm::tick_visual_action_age;

use crate::combat::{Formation, Posture};
use crate::entities::production::core::ManufacturingNode;
use crate::systems::fire::{SiteFireStage, SiteFireState};

pub use formation_view::{
    FormationMemberPresentation, FormationWreck, FORMATION_VEHICLE_PX_MIN,
};
pub use truck_view::{InDepotShed, ParkedHeading, TruckPresentation, TruckVoxelDraw};
pub use vehicle_atlas::{
    family_for_unit_kind, sprite_size_for_family, VehicleAtlasCatalog, VehicleLightingKey,
    VehicleLoadKey,
};
pub use vehicle_grammar::{
    VehicleGrammar, VehicleGrammarRegistry, VehicleGrammarRegistryRes, VehicleMeshState,
};
pub use vehicle_voxel_mesher::{VehicleVoxelMesh, VehicleVoxelMeshCatalog};
pub use visual_asm::{VisualActionPhase, VisualActionState};

/// Stamp [`VisualActionState`] on formations / plants; sync truck + formation proxies; tick age.
pub struct PresentationAsmPlugin;

impl Plugin for PresentationAsmPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TruckPresentationIndex>()
            .init_resource::<FormationPresentationIndex>()
            .init_resource::<VehicleAtlasCatalog>()
            .init_resource::<VehicleGrammarRegistryRes>()
            .init_resource::<VehicleVoxelMeshCatalog>()
            .add_systems(
                Startup,
                (
                    load_vehicle_atlas_catalog_system,
                    load_vehicle_grammar_registry_system,
                    bake_vehicle_voxel_meshes_system.after(load_vehicle_grammar_registry_system),
                ),
            )
            .add_systems(
                Update,
                (
                    stamp_visual_action_on_formations,
                    stamp_visual_action_on_plants,
                    stamp_visual_action_on_sites,
                    sync_formation_visual_phase,
                    sync_plant_visual_from_mfg,
                    sync_site_visual_from_fire,
                    sync_truck_presentation,
                    truck_view::park_trucks_in_yard_bays.after(sync_truck_presentation),
                    sync_formation_presentation,
                    spawn_formation_wrecks_system,
                    tick_formation_wrecks_system,
                    tick_visual_action_age,
                ),
            );
    }
}

fn stamp_visual_action_on_formations(
    mut commands: Commands,
    q: Query<(Entity, &Formation), (Added<Formation>, Without<VisualActionState>)>,
) {
    for (e, f) in &q {
        let phase = match f.posture {
            Posture::Move | Posture::Attack => VisualActionPhase::Move,
            Posture::Retreat => VisualActionPhase::Damaged,
            Posture::Hold => {
                if f.fortify {
                    VisualActionPhase::Work
                } else {
                    VisualActionPhase::Idle
                }
            }
        };
        commands.entity(e).insert(VisualActionState {
            phase,
            phase_age_secs: 0.0,
            facing: 0,
        });
    }
}

fn stamp_visual_action_on_plants(
    mut commands: Commands,
    q: Query<Entity, (Added<ManufacturingNode>, Without<VisualActionState>)>,
) {
    for e in &q {
        commands.entity(e).insert(VisualActionState::default());
    }
}

fn stamp_visual_action_on_sites(
    mut commands: Commands,
    q: Query<Entity, (Added<SiteFireState>, Without<VisualActionState>)>,
) {
    for e in &q {
        commands.entity(e).insert(VisualActionState::default());
    }
}

fn sync_formation_visual_phase(
    mut q: Query<(&Formation, &mut VisualActionState), Changed<Formation>>,
) {
    for (f, mut vis) in &mut q {
        let phase = match f.posture {
            Posture::Move | Posture::Attack => VisualActionPhase::Move,
            Posture::Retreat => VisualActionPhase::Damaged,
            Posture::Hold => {
                if f.engaged {
                    VisualActionPhase::Alert
                } else if f.fortify {
                    VisualActionPhase::Work
                } else {
                    VisualActionPhase::Idle
                }
            }
        };
        vis.set_phase(phase);
    }
}

fn sync_plant_visual_from_mfg(
    mut q: Query<(&ManufacturingNode, &mut VisualActionState)>,
) {
    for (node, mut vis) in &mut q {
        let phase = if node.current_throughput > 0.05 {
            VisualActionPhase::Work
        } else {
            VisualActionPhase::Idle
        };
        vis.set_phase(phase);
    }
}

/// Presentation only: burn stages drive Damaged / Destroyed ASM (never writes sim).
fn sync_site_visual_from_fire(
    mut q: Query<(&SiteFireState, &mut VisualActionState)>,
) {
    for (fire, mut vis) in &mut q {
        let phase = match fire.stage {
            SiteFireStage::Clear | SiteFireStage::Threatened => continue,
            SiteFireStage::Disrupted => VisualActionPhase::Alert,
            SiteFireStage::Deteriorating => VisualActionPhase::Damaged,
            SiteFireStage::Collapsing => VisualActionPhase::Destroyed,
        };
        vis.set_phase(phase);
    }
}
