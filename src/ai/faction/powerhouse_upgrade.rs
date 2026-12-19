//! AI orders powerhouse retrofits on its storage dams through the construction funnel
//! ([`crate::construction::SiteUpgradeQueue`]) — same path as the dam ops card.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::building_definitions::BuildingDefinitionRegistry;
use crate::construction::{
    validate_powerhouse_upgrade, DamBody, SiteUpgradeBook, SiteUpgradeKind, SiteUpgradeQueue,
    SiteUpgradeRequest,
};
use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::ConstructionSite;
use crate::systems::sim_control::SimStepClock;

/// Each enabled AI faction queues at most one powerhouse upgrade when it owns a built storage
/// dam that can take a hydro variant and is not already being upgraded.
pub fn ai_queue_powerhouse_upgrades_system(
    clock: Option<Res<SimStepClock>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    book: Option<Res<SiteUpgradeBook>>,
    mut queue: Option<ResMut<SiteUpgradeQueue>>,
    controllers: Query<(Entity, &FactionAiController)>,
    dams: Query<(
        Entity,
        &ConstructionSite,
        &DamBody,
        Option<&BuildingDefinitionRef>,
    )>,
    mut last: Local<BTreeMap<u8, u64>>,
) {
    let (Some(clock), Some(registry), Some(book), Some(queue)) =
        (clock, registry, book, queue.as_mut())
    else {
        return;
    };

    for (owner, c) in &controllers {
        if !c.enabled {
            continue;
        }
        let due = last
            .get(&c.slot)
            .map_or(clock.steps >= u64::from(c.slot) * 11, |s| {
                clock.steps >= s + 90
            });
        if !due {
            continue;
        }
        last.insert(c.slot, clock.steps);

        if queue
            .requests
            .iter()
            .any(|r| r.owner_slot == c.slot && r.kind == SiteUpgradeKind::Powerhouse)
        {
            continue;
        }

        let Some((entity, site, body, def)) = dams.iter().find(|(e, site, body, def)| {
            site.owner == owner
                && !body.powerhouse
                && book.for_site(*e).is_none()
                && !queue.requests.iter().any(|r| r.site == *e)
                && validate_powerhouse_upgrade(
                    site,
                    Some(body),
                    def.map(|d| d.catalog_id.as_str()),
                    false,
                    &registry,
                )
                .is_ok()
        }) else {
            continue;
        };
        let _ = (site, body, def);

        queue.requests.push(SiteUpgradeRequest {
            site: entity,
            kind: SiteUpgradeKind::Powerhouse,
            owner_slot: c.slot,
            to_catalog: None,
        });
        bevy::log::info!(
            target: "ai::powerhouse",
            slot = c.slot,
            ?entity,
            "AI ordered powerhouse upgrade"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::strategic::{SiteArchetype, SiteConstructionPhase};

    #[test]
    fn storage_dam_without_powerhouse_validates_for_ai() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let site = ConstructionSite {
            site_id: 1,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        };
        let dam = DamBody::default();
        assert!(validate_powerhouse_upgrade(
            &site,
            Some(&dam),
            Some("dam_embankment_v1"),
            false,
            &reg
        )
        .is_ok());
    }
}
