//! MP-3: combat presentation consumer — reads [`CombatEvent`], never writes sim combat state.
//!
//! Feeds tracers ([`ShotPulseBook`]), combat audio, the player event log, and a short-lived
//! contact-flash book for map / minimap paint.

use bevy::prelude::*;

use crate::audio::{AudioOneShotKind, AudioOneShotQueue};
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::strategic::{record_shot, ShotPulse, ShotPulseBook};
use crate::systems::sim_control::SimTick;
use crate::terrain::world_scale_contract::TILE_SIM_UNIT;

use super::balance::UnitKind;
use super::events::CombatEvent;
use super::formation::Formation;

/// How many sim ticks a contact flash stays on the map / minimap.
pub const CONTACT_FLASH_HOLD_TICKS: u64 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactFlash {
    pub tile: IVec2,
    pub until_tick: u64,
    pub kind: UnitKind,
    pub destroyed: bool,
}

/// Recent fight flashes for map / minimap (presentation only).
#[derive(Resource, Debug, Default, Clone)]
pub struct CombatContactFlashBook {
    pub flashes: Vec<ContactFlash>,
}

impl CombatContactFlashBook {
    pub fn prune(&mut self, tick: u64) {
        self.flashes.retain(|f| f.until_tick > tick);
    }

    pub fn push(&mut self, flash: ContactFlash) {
        if let Some(existing) = self
            .flashes
            .iter_mut()
            .find(|f| f.tile == flash.tile && f.destroyed == flash.destroyed)
        {
            *existing = flash;
        } else {
            self.flashes.push(flash);
        }
        self.flashes.sort_by_key(|f| (f.until_tick, f.tile.y, f.tile.x));
        const CAP: usize = 48;
        if self.flashes.len() > CAP {
            let drop = self.flashes.len() - CAP;
            self.flashes.drain(0..drop);
        }
    }
}

fn tile_xz(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIM_UNIT
}

fn kind_label(kind: UnitKind) -> &'static str {
    match kind {
        UnitKind::Infantry => "infantry",
        UnitKind::Armor => "armour",
        UnitKind::Mechanized => "mechanized",
        UnitKind::Artillery => "artillery",
        UnitKind::Recon => "recon",
        UnitKind::AirDefense => "air defence",
        UnitKind::Engineer => "engineers",
    }
}

/// Drain [`CombatEvent`] into tracers, audio, log rows, and contact flashes.
#[allow(clippy::too_many_arguments)]
pub fn present_combat_events_system(
    mut events: MessageReader<CombatEvent>,
    formations: Query<&Formation>,
    tick: Option<Res<SimTick>>,
    mut shots: Option<ResMut<ShotPulseBook>>,
    mut audio: Option<ResMut<AudioOneShotQueue>>,
    mut log: Option<ResMut<PlayerEventLog>>,
    mut flashes: ResMut<CombatContactFlashBook>,
) {
    let tick = tick.map(|t| t.0).unwrap_or(0);
    flashes.prune(tick);

    for ev in events.read() {
        match ev {
            CombatEvent::Shot {
                from,
                from_tile,
                to_tile,
                kind,
                ..
            } => {
                let faction = formations.get(*from).map(|f| f.faction_slot).unwrap_or(0);
                if let Some(book) = shots.as_mut() {
                    record_shot(
                        book,
                        ShotPulse {
                            origin: *from_tile,
                            target: *to_tile,
                            fired_tick: tick,
                            faction,
                        },
                    );
                }
                if let Some(q) = audio.as_mut() {
                    let kind = if matches!(kind, UnitKind::Artillery) {
                        AudioOneShotKind::Explosion
                    } else {
                        AudioOneShotKind::Shot
                    };
                    q.push_combat(kind, tile_xz(*from_tile));
                }
                flashes.push(ContactFlash {
                    tile: *to_tile,
                    until_tick: tick.saturating_add(CONTACT_FLASH_HOLD_TICKS),
                    kind: *kind,
                    destroyed: false,
                });
            }
            CombatEvent::Hit { at, from_tile, kind } => {
                let tile = formations.get(*at).map(|f| f.tile).unwrap_or(*from_tile);
                flashes.push(ContactFlash {
                    tile,
                    until_tick: tick.saturating_add(CONTACT_FLASH_HOLD_TICKS),
                    kind: *kind,
                    destroyed: false,
                });
                if let Some(q) = audio.as_mut() {
                    q.push_combat(AudioOneShotKind::Shot, tile_xz(tile));
                }
            }
            CombatEvent::Broke { entity, tile, kind } => {
                if let Some(log) = log.as_mut() {
                    push_player_event_row(
                        log,
                        PlayerEventRow {
                            tick,
                            category: PlayerEventCategory::Combat,
                            severity: PlayerEventSeverity::Warn,
                            target_ref: format!("tile({},{})", tile.x, tile.y),
                            label: format!("{} broke · entity({})", kind_label(*kind), entity),
                            effect_id: 0,
                            parent_id: None,
                            dispatch_ok: true,
                        },
                    );
                }
                flashes.push(ContactFlash {
                    tile: *tile,
                    until_tick: tick.saturating_add(CONTACT_FLASH_HOLD_TICKS),
                    kind: *kind,
                    destroyed: false,
                });
            }
            CombatEvent::Rallied { entity, tile, kind } => {
                if let Some(log) = log.as_mut() {
                    push_player_event_row(
                        log,
                        PlayerEventRow {
                            tick,
                            category: PlayerEventCategory::Combat,
                            severity: PlayerEventSeverity::Info,
                            target_ref: format!("tile({},{})", tile.x, tile.y),
                            label: format!("{} rallied · entity({})", kind_label(*kind), entity),
                            effect_id: 0,
                            parent_id: None,
                            dispatch_ok: true,
                        },
                    );
                }
            }
            CombatEvent::Destroyed {
                entity,
                tile,
                kind,
                ..
            } => {
                if let Some(q) = audio.as_mut() {
                    q.push_combat(AudioOneShotKind::Explosion, tile_xz(*tile));
                }
                if let Some(log) = log.as_mut() {
                    push_player_event_row(
                        log,
                        PlayerEventRow {
                            tick,
                            category: PlayerEventCategory::Combat,
                            severity: PlayerEventSeverity::Crit,
                            target_ref: format!("tile({},{})", tile.x, tile.y),
                            label: format!(
                                "{} destroyed at ({}, {}) · entity({})",
                                kind_label(*kind),
                                tile.x,
                                tile.y,
                                entity
                            ),
                            effect_id: 0,
                            parent_id: None,
                            dispatch_ok: true,
                        },
                    );
                }
                flashes.push(ContactFlash {
                    tile: *tile,
                    until_tick: tick.saturating_add(CONTACT_FLASH_HOLD_TICKS),
                    kind: *kind,
                    destroyed: true,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::events::CombatEvent;

    #[test]
    fn shot_records_tracer_and_flash() {
        let mut app = App::new();
        app.init_resource::<ShotPulseBook>()
            .init_resource::<CombatContactFlashBook>()
            .init_resource::<SimTick>()
            .add_message::<CombatEvent>()
            .add_systems(Update, present_combat_events_system);
        app.world_mut().resource_mut::<SimTick>().0 = 40;
        app.world_mut().write_message(CombatEvent::Shot {
            from: Entity::from_bits(1),
            to: Entity::from_bits(2),
            from_tile: IVec2::new(1, 1),
            to_tile: IVec2::new(4, 1),
            kind: UnitKind::Infantry,
        });
        app.update();
        let book = app.world().resource::<ShotPulseBook>();
        assert_eq!(book.recent.len(), 1);
        assert_eq!(book.recent[0].origin, IVec2::new(1, 1));
        assert_eq!(book.recent[0].target, IVec2::new(4, 1));
        assert_eq!(book.recent[0].fired_tick, 40);
        let flashes = app.world().resource::<CombatContactFlashBook>();
        assert_eq!(flashes.flashes.len(), 1);
        assert_eq!(flashes.flashes[0].tile, IVec2::new(4, 1));
    }

    #[test]
    fn destroyed_pushes_crit_log_row() {
        let mut app = App::new();
        app.init_resource::<PlayerEventLog>()
            .init_resource::<CombatContactFlashBook>()
            .init_resource::<SimTick>()
            .add_message::<CombatEvent>()
            .add_systems(Update, present_combat_events_system);
        app.world_mut().write_message(CombatEvent::Destroyed {
            entity: Entity::from_bits(9),
            tile: IVec2::new(7, 3),
            kind: UnitKind::Armor,
            faction_slot: 1,
        });
        app.update();
        let log = app.world().resource::<PlayerEventLog>();
        assert_eq!(log.rows.len(), 1);
        assert_eq!(log.rows[0].category, PlayerEventCategory::Combat);
        assert_eq!(log.rows[0].severity, PlayerEventSeverity::Crit);
        assert_eq!(log.unread_crit, 1);
        assert!(log.rows[0].label.contains("armour destroyed"));
    }
}
