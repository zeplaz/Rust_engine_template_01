//! Presentation contracts (sprite ASM, visual phases) — never write sim truth.

pub mod formation_turrets;
pub mod formation_view;
pub mod site_operating;
pub mod truck_view;
pub mod wreck_view;
pub mod vehicle_atlas;
pub mod vehicle_grammar;
pub mod vehicle_roles;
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
use vehicle_roles::load_vehicle_role_table_system;
use vehicle_voxel_mesher::bake_vehicle_voxel_meshes_system;
use visual_asm::tick_visual_action_age;

use crate::combat::{Formation, Posture};
use crate::entities::production::core::ManufacturingNode;
use crate::systems::fire::SiteFireState;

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
pub use vehicle_roles::{VehicleRole, VehicleRoleTable};
pub use vehicle_voxel_mesher::{MovingGroup, MovingPart, VehicleVoxelMesh, VehicleVoxelMeshCatalog};
pub use site_operating::{
    load_share, operating_role, publish_site_operating_frame, resolve_operating_load,
    resolve_site_phase, resolve_site_visual_phase, BackupRun, OperatingRole, SiteOperatingFrame,
    SiteOperatingRow, MFG_WORK_THRESHOLD,
};
pub use visual_asm::{VisualActionPhase, VisualActionState};

/// Stamp [`VisualActionState`] on formations / plants; sync truck + formation proxies; tick age.
pub struct PresentationAsmPlugin;

impl Plugin for PresentationAsmPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TruckPresentationIndex>()
            .init_resource::<FormationPresentationIndex>()
            .init_resource::<VehicleAtlasCatalog>()
            .init_resource::<VehicleGrammarRegistryRes>()
            .init_resource::<VehicleRoleTable>()
            .init_resource::<VehicleVoxelMeshCatalog>()
            .init_resource::<site_operating::SiteOperatingFrame>()
            .add_systems(
                Startup,
                (
                    load_vehicle_atlas_catalog_system,
                    load_vehicle_grammar_registry_system,
                    load_vehicle_role_table_system.after(load_vehicle_grammar_registry_system),
                    bake_vehicle_voxel_meshes_system.after(load_vehicle_grammar_registry_system),
                ),
            )
            .add_systems(
                Update,
                (
                    stamp_visual_action_on_formations,
                    stamp_visual_action_on_plants,
                    stamp_visual_action_on_sites,
                    stamp_visual_action_on_power_plants,
                    stamp_visual_action_on_planned_sites,
                    sync_formation_visual_phase,
                    site_operating::resolve_site_visual_phase,
                    site_operating::publish_site_operating_frame
                        .after(site_operating::resolve_site_visual_phase),
                    sync_truck_presentation,
                    truck_view::pull_broken_trucks_onto_verge.after(sync_truck_presentation),
                    truck_view::park_trucks_in_yard_bays.after(truck_view::pull_broken_trucks_onto_verge),
                    wreck_view::sync_wreck_presentation,
                    sync_formation_presentation,
                    formation_turrets::turn_member_turrets.after(sync_formation_presentation),
                    spawn_formation_wrecks_system,
                    tick_formation_wrecks_system,
                    tick_visual_action_age.run_if(site_presentation_running),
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

fn stamp_visual_action_on_power_plants(
    mut commands: Commands,
    q: Query<
        Entity,
        (
            Added<crate::entities::production::power::PowerPlant>,
            Without<VisualActionState>,
        ),
    >,
) {
    for e in &q {
        commands.entity(e).insert(VisualActionState::default());
    }
}

fn stamp_visual_action_on_planned_sites(
    mut commands: Commands,
    q: Query<Entity, (Added<crate::strategic::PlannedSite>, Without<VisualActionState>)>,
) {
    for e in &q {
        commands.entity(e).insert(VisualActionState::default());
    }
}

fn site_presentation_running(
    ctrl: Option<Res<crate::systems::sim_control::SimControlState>>,
) -> bool {
    ctrl.is_none_or(|c| c.should_tick())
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

