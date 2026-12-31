//! GRID-FREQ: governor history follows saved construction sites across entity recreation.
//! Deserialization only posts a request. The power owner binds each plant as it comes online.
use std::collections::BTreeMap;
use std::io::ErrorKind;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::manifest::OverlaySnapshotRef;
use super::{
    read_ron_file, write_ron_file, PlayHydrateResetRequested, SaveFlushRequested,
    WorldSaveBundleSettings,
};
use crate::entities::production::power::frequency::{GovernorRestore, GovernorState};
use crate::entities::production::power::{PowerFlowBook, PowerPlant};
use crate::strategic::ConstructionSite;

const PATH: &str = "overlays/grid_frequency.ron";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    schema_version: u32,
    plants: BTreeMap<u64, GovernorState>,
}

pub(super) fn overlay_ref() -> OverlaySnapshotRef {
    OverlaySnapshotRef {
        overlay_name: "grid_frequency".into(),
        artifact_path: PATH.into(),
    }
}

pub(super) fn write_on_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    flow: Option<Res<PowerFlowBook>>,
    sites: Query<(Entity, &ConstructionSite), With<PowerPlant>>,
) {
    if !flush.0 {
        return;
    }
    let plants = sites
        .iter()
        .filter_map(|(entity, site)| {
            let governor = flow.as_ref()?.governors.get(&entity)?;
            Some((site.site_id, *governor))
        })
        .collect();
    let snap = Snapshot {
        schema_version: VERSION,
        plants,
    };
    let path = settings.bundle_dir.join(PATH);
    if let Err(e) = write_ron_file(&path, &snap) {
        bevy::log::warn!(target: "save::power", "write {}: {e}", path.display());
    }
}

pub(super) fn request_restore(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    mut request: ResMut<GovernorRestore>,
) {
    if !flag.0 {
        return;
    }
    // A missing overlay must also clear the previous session when reloading a legacy slot.
    let path = settings.bundle_dir.join(PATH);
    let mut rows = BTreeMap::new();
    match read_ron_file::<Snapshot>(&path) {
        Ok(snap) if snap.schema_version == VERSION => {
            rows = snap.plants;
            rows.retain(|_, state| {
                state.hz.is_finite()
                    && state.hz >= 0.0
                    && state.output_mw.is_finite()
                    && state.output_mw >= 0.0
            });
        }
        Ok(snap) => {
            bevy::log::warn!(target: "save::power", "{}: unknown version {}", path.display(), snap.schema_version)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => bevy::log::warn!(target: "save::power", "read {}: {e}", path.display()),
    }
    request.0 = Some(rows);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::frequency::{prepare_governors, GovernorInputs};
    use crate::entities::production::power::{
        compute_power_flow_system, PlantDefinitionRegistry, PowerPlantType,
    };
    use crate::entities::types::OperationalStatus;
    use crate::infrastructure::utility::UtilityGraphNode;
    use crate::infrastructure::{PowerAttachBook, UtilityGraph};
    use crate::strategic::{SiteArchetype, SiteConstructionPhase};
    use crate::systems::sim_control::SimControlState;
    use bevy::ecs::system::RunSystemOnce;

    fn plant(world: &mut World) -> Entity {
        world
            .spawn((
                ConstructionSite {
                    site_id: 42,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::PowerPlant,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                PowerPlant {
                    definition_id: String::new(),
                    plant_type: PowerPlantType::Gas,
                    max_output: 100.0,
                    current_output: 80.0,
                    status: OperationalStatus::Operational,
                    efficiency: 1.0,
                    fuel_cover: 1.0,
                },
            ))
            .id()
    }

    #[test]
    fn grid_frequency_overlay_survives_late_plant_and_same_slot_legacy_reload() {
        let dir = std::env::temp_dir().join(format!("grid_frequency_{}", std::process::id()));
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings {
            bundle_dir: dir.clone(),
        })
        .insert_resource(SaveFlushRequested(true))
        .insert_resource(PlayHydrateResetRequested(true))
        .init_resource::<GovernorRestore>()
        .init_resource::<GovernorInputs>()
        .init_resource::<SimControlState>()
        .init_resource::<PlantDefinitionRegistry>()
        .init_resource::<PowerAttachBook>()
        .init_resource::<PowerFlowBook>()
        .insert_resource(UtilityGraph {
            nodes: vec![UtilityGraphNode {
                id: 7,
                key: "pwr_0_0".into(),
                position: Vec2::ZERO,
            }],
            ..Default::default()
        })
        .add_systems(
            Update,
            (prepare_governors, compute_power_flow_system).chain(),
        );
        let first = plant(app.world_mut());
        let state = GovernorState {
            hz: 49.25,
            output_mw: 34.0,
        };
        app.world_mut()
            .resource_mut::<PowerFlowBook>()
            .governors
            .insert(first, state);
        app.world_mut().run_system_once(write_on_flush).unwrap();
        app.world_mut().despawn(first);
        app.world_mut().run_system_once(request_restore).unwrap();
        app.update();
        let second = plant(app.world_mut());
        assert_ne!(first, second);
        app.update();
        app.world_mut()
            .resource_mut::<PowerAttachBook>()
            .attach
            .insert(second, vec![7]);
        app.update();
        let flow = app.world().resource::<PowerFlowBook>();
        assert_eq!(flow.governors[&second], state);
        assert_eq!(flow.islands[0].frequency.hz, 49.25);
        assert_eq!(flow.islands[0].frequency.reserve_mw, 46.0);

        // Simulate loading an old bundle at exactly the same path with the same entities.
        std::fs::remove_file(dir.join(PATH)).unwrap();
        app.world_mut().run_system_once(request_restore).unwrap();
        app.update();
        assert_eq!(
            app.world().resource::<PowerFlowBook>().islands[0]
                .frequency
                .hz,
            50.0
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
