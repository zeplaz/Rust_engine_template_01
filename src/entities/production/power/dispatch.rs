//! Plant start-up dispatch: a plant waits in `Standby` (0 MW) until it stands on a grid island
//! that has demand; then it starts (`StartingUp`) and synchronises (`Operational`) after the
//! durations its plant definition gives (`transition_hints`: `Standby → StartingUp` "dispatch",
//! `StartingUp → Operational` "synchronize"). Only `Standby` / `StartingUp` are touched: trips,
//! SCRAMs and damage keep their own owners.
//!
//! Reads [`PowerFlowBook`] (last pass); sole writer of [`PlantStartBook`] and of the
//! Standby → StartingUp → Operational steps on [`PowerPlant::status`].

use std::collections::HashMap;

use bevy::prelude::*;

use super::flow::PowerFlowBook;
use super::plant_registry::PlantDefinitionRegistry;
use super::PowerPlant;
use crate::entities::types::OperationalStatus;

/// Fallback start-up time (s) when a plant definition gives none.
pub const DEFAULT_PLANT_START_S: f32 = 120.0;

/// Plants starting up: sim seconds left before they synchronise.
#[derive(Resource, Debug, Default, Clone)]
pub struct PlantStartBook {
    pub starting: HashMap<Entity, f32>,
    /// Plants brought online since load.
    pub started_total: u32,
}

/// Seconds from `Standby` to `Operational` for a definition (sum of the two hints).
#[must_use]
pub fn start_up_seconds(defs: &PlantDefinitionRegistry, definition_id: &str) -> f32 {
    let Some(d) = defs.get(definition_id) else {
        return DEFAULT_PLANT_START_S;
    };
    let hint = |from: OperationalStatus, to: OperationalStatus| {
        d.operational
            .transition_hints
            .iter()
            .find(|h| h.from == from && h.to == to)
            .map(|h| h.typical_duration_s.max(0.0))
    };
    let a = hint(OperationalStatus::Standby, OperationalStatus::StartingUp);
    let b = hint(OperationalStatus::StartingUp, OperationalStatus::Operational);
    match (a, b) {
        (None, None) => DEFAULT_PLANT_START_S,
        (a, b) => a.unwrap_or(0.0) + b.unwrap_or(0.0),
    }
}

/// Is the plant's island asking for power?
#[must_use]
pub fn plant_has_demand(flow: &PowerFlowBook, plant: Entity) -> bool {
    flow.building(plant)
        .and_then(|b| b.island)
        .and_then(|i| flow.island(i))
        .is_some_and(|i| i.demand_mw > f32::EPSILON)
}

/// Advance start-ups by `dt` (sim seconds).
pub fn dispatch_power_plants_system(
    time: Res<Time>,
    defs: Res<PlantDefinitionRegistry>,
    flow: Res<PowerFlowBook>,
    mut plants: Query<(Entity, &mut PowerPlant)>,
    mut book: ResMut<PlantStartBook>,
) {
    let dt = time.delta_secs();
    for (e, mut plant) in &mut plants {
        match plant.status {
            // PG-16 — dry thermal stays Standby; fuel_cover is written by update_power_output_system.
            OperationalStatus::Standby
                if plant_has_demand(&flow, e) && plant.fuel_cover > f32::EPSILON =>
            {
                plant.status = OperationalStatus::StartingUp;
                book.starting.insert(e, start_up_seconds(&defs, &plant.definition_id));
            }
            OperationalStatus::StartingUp => {
                let left = book.starting.entry(e).or_insert(0.0);
                *left -= dt;
                if *left <= 0.0 {
                    plant.status = OperationalStatus::Operational;
                    book.starting.remove(&e);
                    book.started_total = book.started_total.saturating_add(1);
                }
            }
            _ => {
                book.starting.remove(&e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::{BuildingPowerState, IslandFlow, PowerPlantType};

    fn plant(def: &str) -> PowerPlant {
        PowerPlant {
            definition_id: def.into(),
            plant_type: PowerPlantType::Coal,
            max_output: 650.0,
            current_output: 0.0,
            status: OperationalStatus::Standby,
            efficiency: 1.0,
            fuel_cover: 1.0,
        }
    }

    #[test]
    fn start_up_time_comes_from_the_definition() {
        let defs = PlantDefinitionRegistry::from_embedded_json();
        let coal = start_up_seconds(&defs, "coal_ultra_supercritical_650mw_v1");
        assert!(coal > 0.0, "coal {coal}");
        assert_eq!(start_up_seconds(&defs, "no_such_plant"), DEFAULT_PLANT_START_S);
    }

    #[test]
    fn a_standby_plant_starts_only_with_demand_then_synchronises() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PlantDefinitionRegistry>()
            .init_resource::<PowerFlowBook>()
            .init_resource::<PlantStartBook>()
            .add_systems(Update, dispatch_power_plants_system);
        let idle = app.world_mut().spawn(plant("")).id();
        let fed = app.world_mut().spawn(plant("")).id();
        {
            let mut flow = app.world_mut().resource_mut::<PowerFlowBook>();
            flow.islands.push(IslandFlow { id: 1, demand_mw: 5.0, ..Default::default() });
            flow.islands.push(IslandFlow { id: 2, demand_mw: 0.0, ..Default::default() });
            flow.buildings.insert(fed, BuildingPowerState { island: Some(1), source: true, ..Default::default() });
            flow.buildings.insert(idle, BuildingPowerState { island: Some(2), source: true, ..Default::default() });
        }
        app.update();
        assert_eq!(app.world().get::<PowerPlant>(fed).unwrap().status, OperationalStatus::StartingUp);
        assert_eq!(app.world().get::<PowerPlant>(idle).unwrap().status, OperationalStatus::Standby, "no load, no start");
        app.world_mut().resource_mut::<PlantStartBook>().starting.insert(fed, 0.0);
        app.update();
        assert_eq!(app.world().get::<PowerPlant>(fed).unwrap().status, OperationalStatus::Operational);
        assert_eq!(app.world().resource::<PlantStartBook>().started_total, 1);
    }
}
