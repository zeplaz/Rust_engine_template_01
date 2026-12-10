//! `ScenarioStep::ScaleLoadDemand` — a demand peak (heat wave / cold snap): scale the electrical
//! demand of one faction's loads. Transformers are sized to ~80 % of their load, so a peak of
//! +60 % overloads them and the protection trips (PG-18) — the way real distribution trips.

use bevy::prelude::*;

use crate::economy::logistics::orders::FactionSlot;
use crate::entities::production::power::components::ElectricalComponent;
use crate::entities::production::power::PowerPlant;
use crate::strategic::ConstructionSite;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// Apply [`ScenarioStep::ScaleLoadDemand`] once: `base_load *= factor` on the slot's loads.
pub fn run_scale_load_demand_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut loads: Query<(&mut ElectricalComponent, Option<&ConstructionSite>), Without<PowerPlant>>,
    slots: Query<&FactionSlot>,
) {
    let Some(ScenarioStep::ScaleLoadDemand { owner_slot, factor }) = host.pending_steps.front() else {
        return;
    };
    let (slot, factor) = (*owner_slot, factor.clamp(0.0, 10.0));
    let (mut hit, mut before, mut after) = (0u32, 0.0f32, 0.0f32);
    for (mut e, site) in &mut loads {
        let site_slot = site.and_then(|s| slots.get(s.owner).ok()).map_or(0, |f| f.0);
        if site_slot != slot || e.base_load <= 0.0 {
            continue;
        }
        before += e.base_load;
        e.base_load *= factor;
        after += e.base_load;
        hit += 1;
    }
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    host.execution_log.push(format!(
        "ScaleLoadDemand slot={slot} x{factor:.2} loads={hit} {before:.0} -> {after:.0} MW"
    ));
}
