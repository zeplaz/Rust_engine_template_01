//! AI research picks (PLAN-DRONE-FAMILIES DR-2) — enqueue focus into the research domain queue.
//!
//! Does not write [`crate::research::ResearchCapabilityBook`]; research systems are the sole writers.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::research::{pick_research_for_doctrine, ResearchCapabilityBook, ResearchCommandQueue};
use crate::systems::sim_control::SimStepClock;

/// How often (sim steps) an idle AI faction may pick a new research focus.
pub const AI_RESEARCH_PICK_INTERVAL_STEPS: u64 = 45;

/// Each enabled AI faction with no active project enqueues one focus pick by doctrine.
pub fn ai_research_pick_system(
    clock: Option<Res<SimStepClock>>,
    book: Option<Res<ResearchCapabilityBook>>,
    mut queue: Option<ResMut<ResearchCommandQueue>>,
    controllers: Query<&FactionAiController>,
    mut last_pick: Local<BTreeMap<u8, u64>>,
) {
    let (Some(clock), Some(book), Some(queue)) = (clock, book, queue.as_mut()) else {
        return;
    };
    if clock.due == 0 {
        return;
    }

    for c in &controllers {
        if !c.enabled {
            continue;
        }
        let slot = c.slot;
        let due = last_pick
            .get(&slot)
            .map_or(true, |s| clock.steps >= s.saturating_add(AI_RESEARCH_PICK_INTERVAL_STEPS));
        if !due {
            continue;
        }
        last_pick.insert(slot, clock.steps);

        if book
            .faction(slot)
            .and_then(|f| f.active.as_ref())
            .is_some()
        {
            continue;
        }
        if queue.focus.iter().any(|f| f.faction_slot == slot) {
            continue;
        }
        let Some(id) = pick_research_for_doctrine(
            &book,
            slot,
            c.doctrine.aggression,
            c.doctrine.development_focus,
        ) else {
            continue;
        };
        queue.focus(slot, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::faction::decide::FactionDoctrine;
    use crate::research::{apply_research_commands_system, ids, tests_catalog};
    use crate::systems::sim_control::SimStepClock;

    #[test]
    fn ai_research_pick_enqueues_focus_for_idle_faction() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ResearchCapabilityBook {
                catalog: tests_catalog(),
                ..Default::default()
            })
            .init_resource::<ResearchCommandQueue>()
            .insert_resource(SimStepClock {
                due: 1,
                steps: 1,
                ..Default::default()
            })
            .add_systems(
                Update,
                (ai_research_pick_system, apply_research_commands_system).chain(),
            );
        app.world_mut().spawn(FactionAiController::new(
            1,
            FactionDoctrine {
                aggression: 0.8,
                development_focus: 0.4,
                ..FactionDoctrine::default()
            },
        ));
        app.update();
        let book = app.world().resource::<ResearchCapabilityBook>();
        let fac = book.faction(1).expect("faction state");
        assert_eq!(
            fac.active.as_deref(),
            Some(ids::MANUF_UAS_ASSEMBLY),
            "aggressive AI should start the manuf unlock chain"
        );
    }
}
