//! AI naive engineering flow + doctrine (PLAN-ENGINEERING-QUALITY-FLOWS EQ-5).
//! Enqueues into [`EngineeringCommandQueue`] only — reads DesignPointBook, never writes it.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::research::{
    DesignPointBook, EngineeringAspect, EngineeringCmd, EngineeringCommandQueue, EngineeringStream,
    ProductionDoctrine,
};
use crate::systems::sim_control::SimStepClock;

pub const AI_ENGINEERING_INTERVAL_STEPS: u64 = 60;

pub fn ai_engineering_flow_system(
    clock: Option<Res<SimStepClock>>,
    mut queue: Option<ResMut<EngineeringCommandQueue>>,
    book: Option<Res<DesignPointBook>>,
    controllers: Query<&FactionAiController>,
    mut last: Local<BTreeMap<u8, u64>>,
) {
    let (Some(clock), Some(queue)) = (clock, queue.as_mut()) else {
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
        let due = last
            .get(&slot)
            .is_none_or(|s| clock.steps >= s.saturating_add(AI_ENGINEERING_INTERVAL_STEPS));
        if !due {
            continue;
        }
        last.insert(slot, clock.steps);

        // Aggression → military quality/opt; development → civil/power standardization/spares.
        let agr = c.doctrine.aggression.clamp(0.0, 1.0);
        let dev = c.doctrine.development_focus.clamp(0.0, 1.0);

        let mut mil = BTreeMap::new();
        mil.insert(EngineeringAspect::Quality, 0.25 + agr * 0.35);
        mil.insert(EngineeringAspect::Optimization, 0.15 + agr * 0.2);
        mil.insert(EngineeringAspect::Standardization, 0.2 + (1.0 - agr) * 0.2);
        mil.insert(EngineeringAspect::Spares, 0.15);
        mil.insert(EngineeringAspect::FieldAdapt, 0.1 + agr * 0.1);
        queue.push(EngineeringCmd::SetFlow {
            faction_slot: slot,
            stream: EngineeringStream::Military,
            weights: mil,
        });

        let mut civ = BTreeMap::new();
        civ.insert(EngineeringAspect::Standardization, 0.3 + dev * 0.25);
        civ.insert(EngineeringAspect::Spares, 0.25 + dev * 0.2);
        civ.insert(EngineeringAspect::Quality, 0.2);
        civ.insert(EngineeringAspect::Optimization, 0.15);
        civ.insert(EngineeringAspect::FieldAdapt, 0.1);
        queue.push(EngineeringCmd::SetFlow {
            faction_slot: slot,
            stream: EngineeringStream::Civil,
            weights: civ,
        });

        let doctrine = if agr > 0.65 {
            ProductionDoctrine::Iterate
        } else if dev > 0.55 {
            ProductionDoctrine::Mass
        } else {
            ProductionDoctrine::Prototype
        };
        // Only designs its plants have built are in the book; a new plant's design is picked up at
        // the next review.
        let Some(own) = book.as_ref().and_then(|b| b.faction(slot)) else {
            continue;
        };
        for design in own.plant_designs().filter(|d| d.doctrine != doctrine) {
            queue.push(EngineeringCmd::SetDoctrine {
                faction_slot: slot,
                design_id: design.design_id.clone(),
                stream: design.stream,
                doctrine,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::faction::decide::FactionDoctrine;

    #[test]
    fn ai_engineering_enqueues_flow_and_doctrine() {
        let mut book = DesignPointBook::default();
        book.record_production(1, "mfg_missile_body_v1", EngineeringStream::Military, 1, 1);
        book.record_production(2, "mfg_mine_unit_v1", EngineeringStream::Civil, 1, 1);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<EngineeringCommandQueue>()
            .insert_resource(book)
            .insert_resource(SimStepClock {
                due: 1,
                steps: 1,
                ..Default::default()
            })
            .add_systems(Update, ai_engineering_flow_system);
        app.world_mut().spawn(FactionAiController::new(
            1,
            FactionDoctrine {
                aggression: 0.8,
                development_focus: 0.3,
                ..FactionDoctrine::default()
            },
        ));
        app.update();
        let q = app.world().resource::<EngineeringCommandQueue>();
        assert!(
            !q.cmds.is_empty(),
            "AI should enqueue engineering flow/doctrine cmds"
        );
        let set: Vec<_> = q
            .cmds
            .iter()
            .filter_map(|c| match c {
                EngineeringCmd::SetDoctrine { faction_slot, design_id, doctrine, .. } => {
                    Some((*faction_slot, design_id.as_str(), *doctrine))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            set,
            [(1, "mfg_missile_body_v1", ProductionDoctrine::Iterate)],
            "doctrine goes to the designs its own plants build"
        );
    }
}
