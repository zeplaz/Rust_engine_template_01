//! MP-0: combat presentation event stream — one writer ([`crate::combat::combat_resolve_system`]).
//! Consumers (tracers, audio, log, symbols) read only.

use bevy::prelude::*;

use super::balance::UnitKind;
use super::resolve::{Combatant, Outcome};

/// Per-step combat facts for presentation (shots, hits, morale breaks, kills).
#[derive(Message, Clone, Debug, PartialEq)]
pub enum CombatEvent {
    Shot {
        from: Entity,
        to: Entity,
        from_tile: IVec2,
        to_tile: IVec2,
        /// Attacker role stands in as weapon class until a finer taxonomy ships.
        kind: UnitKind,
    },
    Hit {
        at: Entity,
        from_tile: IVec2,
        kind: UnitKind,
    },
    Broke {
        entity: Entity,
        tile: IVec2,
        kind: UnitKind,
    },
    Rallied {
        entity: Entity,
        tile: IVec2,
        kind: UnitKind,
    },
    Destroyed {
        entity: Entity,
        tile: IVec2,
        kind: UnitKind,
        faction_slot: u8,
    },
}

/// Emitted **before** the formation entity is despawned (same frame as [`CombatEvent::Destroyed`]).
#[derive(Message, Clone, Debug, PartialEq)]
pub struct FormationDestroyed {
    pub entity: Entity,
    pub tile: IVec2,
    pub kind: UnitKind,
    pub faction_slot: u8,
}

/// Pure: map resolve outcomes → presentation messages (deterministic order = `order` index).
#[must_use]
pub fn collect_combat_events(
    order: &[Entity],
    units: &[Combatant],
    outcomes: &[Outcome],
) -> (Vec<CombatEvent>, Vec<FormationDestroyed>) {
    let n = order.len().min(units.len()).min(outcomes.len());
    let mut events = Vec::new();
    let mut destroyed = Vec::new();
    for i in 0..n {
        let e = order[i];
        let u = &units[i];
        let o = &outcomes[i];
        if let Some(j) = o.fired_at {
            if j < n {
                events.push(CombatEvent::Shot {
                    from: e,
                    to: order[j],
                    from_tile: u.tile,
                    to_tile: units[j].tile,
                    kind: u.kind,
                });
            }
        }
        if let Some(from_tile) = o.hit_from {
            events.push(CombatEvent::Hit {
                at: e,
                from_tile,
                kind: u.kind,
            });
        }
        if o.broke {
            events.push(CombatEvent::Broke {
                entity: e,
                tile: u.tile,
                kind: u.kind,
            });
        }
        if o.rallied {
            events.push(CombatEvent::Rallied {
                entity: e,
                tile: u.tile,
                kind: u.kind,
            });
        }
        if o.destroyed {
            events.push(CombatEvent::Destroyed {
                entity: e,
                tile: u.tile,
                kind: u.kind,
                faction_slot: u.slot,
            });
            destroyed.push(FormationDestroyed {
                entity: e,
                tile: u.tile,
                kind: u.kind,
                faction_slot: u.slot,
            });
        }
    }
    (events, destroyed)
}

pub fn write_combat_event_stream(
    combat: &mut MessageWriter<CombatEvent>,
    destroyed_w: &mut MessageWriter<FormationDestroyed>,
    order: &[Entity],
    units: &[Combatant],
    outcomes: &[Outcome],
) {
    let (events, destroyed) = collect_combat_events(order, units, outcomes);
    for ev in events {
        combat.write(ev);
    }
    for d in destroyed {
        destroyed_w.write(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::formation::Posture;

    fn unit(key: u64, slot: u8, kind: UnitKind, x: i32) -> Combatant {
        Combatant {
            fire_share: 1.0,
            fixed_guns: Vec::new(),
            gun_share: 0.0,
            key,
            slot,
            kind,
            tile: IVec2::new(x, 0),
            strength: 1.0,
            morale: 1.0,
            supply: 1.0,
            posture: Posture::Hold,
            dug_in: 0.0,
            visibility_scale: 1.0,
            refitted: false,
            firepower_mul: 1.0,
            fire_exposure: 0.0,
        }
    }

    #[test]
    fn fight_emits_shot_and_hit() {
        let e0 = Entity::from_bits(1);
        let e1 = Entity::from_bits(2);
        let units = [
            unit(1, 0, UnitKind::Infantry, 0),
            unit(2, 1, UnitKind::Infantry, 4),
        ];
        let outcomes = [
            Outcome {
                fired_at: Some(1),
                hit_from: None,
                ..Default::default()
            },
            Outcome {
                fired_at: None,
                hit_from: Some(IVec2::new(0, 0)),
                ..Default::default()
            },
        ];
        let (ev, dest) = collect_combat_events(&[e0, e1], &units, &outcomes);
        assert!(dest.is_empty());
        assert!(ev.iter().any(|e| matches!(
            e,
            CombatEvent::Shot {
                from,
                to,
                ..
            } if *from == e0 && *to == e1
        )));
        assert!(ev.iter().any(|e| matches!(
            e,
            CombatEvent::Hit { at, .. } if *at == e1
        )));
    }

    #[test]
    fn destroyed_emits_event_and_formation_destroyed() {
        let e0 = Entity::from_bits(9);
        let units = [unit(9, 0, UnitKind::Armor, 3)];
        let outcomes = [Outcome {
            destroyed: true,
            ..Default::default()
        }];
        let (ev, dest) = collect_combat_events(&[e0], &units, &outcomes);
        assert_eq!(dest.len(), 1);
        assert_eq!(dest[0].entity, e0);
        assert_eq!(dest[0].kind, UnitKind::Armor);
        assert_eq!(dest[0].tile, IVec2::new(3, 0));
        assert!(matches!(
            &ev[0],
            CombatEvent::Destroyed {
                entity,
                kind: UnitKind::Armor,
                ..
            } if *entity == e0
        ));
    }
}
