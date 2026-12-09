//! `ScenarioStep::SetPlantFuel` — PG-16 haul-cut cheat: stamp thermal [`Fuel`] cover.

use bevy::prelude::*;

use crate::economy::logistics::orders::FactionSlot;
use crate::entities::production::power::components::Fuel;
use crate::entities::production::power::power_states::ResourceMechanism;
use crate::entities::production::power::{PowerPlant, PowerPlantType};
use crate::strategic::ConstructionSite;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

const TANK_MAX: f32 = 100.0;

fn type_matches(plant: &PowerPlant, want: Option<&str>) -> bool {
    match want {
        None => matches!(
            plant.plant_type,
            PowerPlantType::Coal | PowerPlantType::Gas | PowerPlantType::Oil | PowerPlantType::Biomass
        ),
        Some(t) => format!("{:?}", plant.plant_type).eq_ignore_ascii_case(t),
    }
}

/// Apply [`ScenarioStep::SetPlantFuel`]: ensure a Fuel tank and set `current = cover * max`.
pub fn run_set_plant_fuel_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut commands: Commands,
    plants: Query<(Entity, &PowerPlant, Option<&ConstructionSite>)>,
    slots: Query<&FactionSlot>,
) {
    let Some(ScenarioStep::SetPlantFuel {
        owner_slot,
        plant_type,
        cover,
    }) = host.pending_steps.front()
    else {
        return;
    };
    let slot = *owner_slot;
    let want_type = plant_type.clone();
    let cover = cover.clamp(0.0, 1.0);
    let target = cover * TANK_MAX;

    let mut hit = 0u32;
    for (entity, plant, site) in &plants {
        if !type_matches(plant, want_type.as_deref()) {
            continue;
        }
        let site_slot = site
            .and_then(|s| slots.get(s.owner).ok())
            .map(|f| f.0)
            .unwrap_or(0);
        if site_slot != slot {
            continue;
        }
        commands.entity(entity).insert(Fuel {
            name: format!("{:?}", plant.plant_type).to_ascii_lowercase(),
            current_fuel: target,
            max_fuel: TANK_MAX,
            property: ResourceMechanism::Storable,
        });
        hit = hit.saturating_add(1);
    }

    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    host.execution_log.push(format!(
        "SetPlantFuel slot={slot} type={} cover={cover:.2} plants={hit}",
        want_type.as_deref().unwrap_or("thermal"),
    ));
}
