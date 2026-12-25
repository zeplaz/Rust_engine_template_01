//! AI orders repairs of its damaged buildings and dams through the same queue as the player's site card
//! ([`crate::construction::SiteRepairQueue`]), so it pays and hauls the same.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::dam_works::DamWorks;
use crate::construction::building_definitions::BuildingDefinitionRegistry;
use crate::construction::{lost_tiles, repair_rate, DamBody, SiteColumnIntegrity, SiteRepairBook, SiteRepairQueue};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::model::OwnerId;
use crate::strategic::{ConstructionSite, SiteFootprint};
use crate::systems::sim_control::SimStepClock;

/// Repairs one faction has under way at once, so its trucks still build and supply.
pub const AI_REPAIRS_AT_ONCE: usize = 2;
/// Sim steps between two looks at its buildings.
const LOOK_EVERY_STEPS: u64 = 60;
/// Share of a building that must be lost before the AI repairs it.
const WORTH_REPAIRING: f32 = 0.05;

/// Each enabled AI faction orders the repair of its worst damaged building, a few at a time.
pub fn ai_order_site_repairs_system(
    clock: Option<Res<SimStepClock>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    book: Option<Res<SiteRepairBook>>,
    queue: Option<ResMut<SiteRepairQueue>>,
    controllers: Query<(Entity, &FactionAiController)>,
    sites: Query<(
        Entity,
        &ConstructionSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
        Option<&SiteColumnIntegrity>,
        Option<&DamBody>,
        Option<&DamWorks>,
    )>,
    mut last: Local<BTreeMap<u8, u64>>,
) {
    let (Some(clock), Some(book), Some(mut queue)) = (clock, book, queue) else {
        return;
    };
    for (owner, c) in controllers.iter().filter(|(_, c)| c.enabled) {
        if last.get(&c.slot).is_some_and(|s| clock.steps < s + LOOK_EVERY_STEPS) {
            continue;
        }
        last.insert(c.slot, clock.steps);
        if book.jobs.values().filter(|j| !j.closing && j.owner == OwnerId(c.slot)).count() >= AI_REPAIRS_AT_ONCE {
            continue;
        }
        let worst = sites
            .iter()
            .filter(|(e, site, ..)| site.owner == owner && site.phase.is_built() && book.for_site(*e).is_none())
            .filter(|(.., works)| works.is_none_or(|w| w.done()))
            .map(|(e, _, fp, def, cols, dam, _)| {
                let rate = repair_rate(def.map(|d| d.catalog_id.as_str()), fp.tiles.len(), registry.as_deref());
                (e, lost_tiles(cols, dam, &rate) / (fp.tiles.len().max(1) as f32 + rate.powerhouse_tiles))
            })
            .filter(|(_, share)| *share >= WORTH_REPAIRING)
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        if let Some((e, share)) = worst {
            queue.enqueue(e);
            bevy::log::info!(target: "ai::repair", slot = c.slot, ?e, share, "AI orders a repair");
        }
    }
}
