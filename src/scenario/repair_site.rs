//! `ScenarioStep::RepairSite` orders the repair of a placed building or dam, as the site card's
//! "Repair" button does ([`crate::construction::SiteRepairQueue`]).

use bevy::prelude::*;

use crate::construction::SiteRepairQueue;
use crate::strategic::PlannedSite;

use super::scenario_steps::ScenarioStep;
use super::script_host::{scenario_catalog_matches, EngineScriptHost};

pub fn run_repair_site_step_system(
    mut host: ResMut<EngineScriptHost>,
    queue: Option<ResMut<SiteRepairQueue>>,
    sites: Query<(Entity, &PlannedSite)>,
) {
    let Some(ScenarioStep::RepairSite { catalog_id }) = host.pending_steps.front() else {
        return;
    };
    let catalog_id = catalog_id.clone();
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    let site = sites.iter().filter(|(_, p)| scenario_catalog_matches(p.catalog_id.as_deref(), &catalog_id)).map(|(e, _)| e).min();
    let line = match (site, queue) {
        (Some(site), Some(mut queue)) => {
            queue.enqueue(site);
            format!("RepairSite: {catalog_id}")
        }
        _ => format!("RepairSite: no {catalog_id} (skipped)"),
    };
    host.execution_log.push(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_step_parses_and_moves_on_without_a_site() {
        let step: ScenarioStep = ron::from_str(r#"RepairSite(catalog_id: "dam_embankment_hydro_v1")"#).expect("parse");
        let mut app = App::new();
        app.init_resource::<EngineScriptHost>().init_resource::<SiteRepairQueue>().add_systems(Update, run_repair_site_step_system);
        app.world_mut().resource_mut::<EngineScriptHost>().pending_steps.push_back(step);
        app.update();
        assert!(app.world().resource::<EngineScriptHost>().pending_steps.is_empty());
        assert!(app.world().resource::<SiteRepairQueue>().entities.is_empty());
    }
}
