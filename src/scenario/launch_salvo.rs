//! AD-1 — `ScenarioStep::LaunchSalvo` → staggered pushes onto [`FlightLaunchQueue`].

use bevy::prelude::*;

use crate::combat::ballistics::{BallisticKind, FlightLaunchQueue, FlightLaunchRequest};
use crate::combat::flight_kinematics::FlightClass;
use crate::combat::air_vehicle_catalog::AirVehicleCatalog;
use crate::combat::missile_catalog::AirDefenseCounters;
use crate::combat::warheads::WarheadCatalog;
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::scenario_steps::{ScenarioStep, ScenarioWorldTile};
use super::script_host::EngineScriptHost;

#[derive(Clone, Debug)]
struct ActiveSalvo {
    faction_slot: u8,
    origin_m: Vec2,
    target_m: Vec2,
    class_id: String,
    class: FlightClass,
    speed_m_per_step: f32,
    blast_radius_m: f32,
    peak_damage: f32,
    penetration_m: f32,
    remaining: u32,
    interval_s: u32,
    next_fire_step: u64,
    is_decoy: bool,
    manoeuvre_amp_m: f32,
}

/// Inputs for [`LaunchSalvoBook::schedule_ex`] (helper — not a system).
pub struct SalvoScheduleArgs {
    pub faction_slot: u8,
    pub origin_m: Vec2,
    pub target_m: Vec2,
    pub class_id: String,
    pub class: FlightClass,
    pub speed_m_per_step: f32,
    pub blast_radius_m: f32,
    pub peak_damage: f32,
    pub penetration_m: f32,
    pub count: u32,
    pub interval_s: u32,
    pub now_step: u64,
    pub is_decoy: bool,
    pub manoeuvre_amp_m: f32,
}

/// Pending scripted / AI salvos drained one round at a time on [`SimStepClock`].
#[derive(Resource, Default, Debug)]
pub struct LaunchSalvoBook {
    active: Vec<ActiveSalvo>,
}

impl LaunchSalvoBook {
    /// Schedule a staggered salvo (scenario `LaunchSalvo` or AD-1b AI).
    pub fn schedule(
        &mut self,
        faction_slot: u8,
        origin_m: Vec2,
        target_m: Vec2,
        class_id: impl Into<String>,
        class: FlightClass,
        speed_m_per_step: f32,
        blast_radius_m: f32,
        peak_damage: f32,
        penetration_m: f32,
        count: u32,
        interval_s: u32,
        now_step: u64,
    ) {
        self.schedule_ex(SalvoScheduleArgs {
            faction_slot,
            origin_m,
            target_m,
            class_id: class_id.into(),
            class,
            speed_m_per_step,
            blast_radius_m,
            peak_damage,
            penetration_m,
            count,
            interval_s,
            now_step,
            is_decoy: false,
            manoeuvre_amp_m: 0.0,
        });
    }

    /// Schedule with AD-5 decoy / manoeuvre flags.
    pub fn schedule_ex(&mut self, args: SalvoScheduleArgs) {
        self.active.push(ActiveSalvo {
            faction_slot: args.faction_slot,
            origin_m: args.origin_m,
            target_m: args.target_m,
            class_id: args.class_id,
            class: args.class,
            speed_m_per_step: args.speed_m_per_step.max(1.0),
            blast_radius_m: args.blast_radius_m,
            peak_damage: args.peak_damage,
            penetration_m: args.penetration_m,
            remaining: args.count.max(1),
            interval_s: args.interval_s.max(1),
            next_fire_step: args.now_step,
            is_decoy: args.is_decoy,
            manoeuvre_amp_m: args.manoeuvre_amp_m.max(0.0),
        });
    }

    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active.len()
    }
}

fn tile_center_m(tile: &ScenarioWorldTile) -> Vec2 {
    let t = TILE_METRES_GAMEPLAY;
    Vec2::new(
        tile.tile_x as f32 * t + t * 0.5,
        tile.tile_z as f32 * t + t * 0.5,
    )
}

/// Pop `LaunchSalvo` from the script into [`LaunchSalvoBook`].
pub fn run_launch_salvo_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut book: ResMut<LaunchSalvoBook>,
    catalog: Option<Res<AirVehicleCatalog>>,
    warheads: Option<Res<WarheadCatalog>>,
    clock: Option<Res<SimStepClock>>,
) {
    let Some(ScenarioStep::LaunchSalvo {
        faction_slot,
        origin,
        target,
        class,
        count,
        interval_s,
        warhead,
    }) = host.pending_steps.front().cloned()
    else {
        return;
    };
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);

    let count = count.max(1);
    let interval_s = interval_s.max(1);
    let class_id = class;
    let threat = catalog.as_ref().and_then(|c| c.get(&class_id));
    let flight_class = threat
        .map(|t| t.class)
        .unwrap_or_else(|| FlightClass::from_catalog_id(&class_id));
    let speed = threat
        .map(|t| t.speed_m_per_step())
        .unwrap_or_else(|| flight_class.default_speed_m_per_step());
    let warhead_tag = warhead.unwrap_or_else(|| {
        threat
            .map(|t| t.warhead.clone())
            .unwrap_or_else(|| "medium".into())
    });
    let (blast, peak, pen) = warheads
        .as_ref()
        .and_then(|w| w.get(&warhead_tag))
        .map(|d| (d.blast_radius_m, d.peak_damage, d.penetration_m))
        .unwrap_or((40.0, 120.0, 4.0));

    let now = clock.map(|c| c.steps).unwrap_or(0);
    book.schedule(
        faction_slot,
        tile_center_m(&origin),
        tile_center_m(&target),
        class_id.clone(),
        flight_class,
        speed,
        blast,
        peak,
        pen,
        count,
        interval_s,
        now,
    );
    host.execution_log.push(format!(
        "LaunchSalvo: class={class_id} count={count} interval={interval_s}s faction={faction_slot}"
    ));
}

/// Fire due salvo rounds into the ballistics launch queue (one writer of flights).
pub fn tick_launch_salvo_book_system(
    clock: Res<SimStepClock>,
    mut book: ResMut<LaunchSalvoBook>,
    mut launches: Option<ResMut<FlightLaunchQueue>>,
    mut counters: Option<ResMut<AirDefenseCounters>>,
) {
    if clock.due == 0 {
        return;
    }
    let Some(launches) = launches.as_mut() else {
        return;
    };
    let step = clock.steps;
    let mut i = 0;
    while i < book.active.len() {
        let fire = {
            let s = &book.active[i];
            s.remaining > 0 && step >= s.next_fire_step
        };
        if fire {
            let s = &mut book.active[i];
            launches.enqueue(FlightLaunchRequest {
                origin: s.origin_m,
                target: s.target_m,
                speed_m_per_step: s.speed_m_per_step,
                blast_radius_m: s.blast_radius_m,
                peak_damage: s.peak_damage,
                penetration_m: s.penetration_m,
                kind: BallisticKind::Missile,
                class: s.class,
                faction_slot: s.faction_slot,
                launcher_id: None,
                wind: None,
                interceptor: None,
                is_decoy: s.is_decoy,
                manoeuvre_amp_m: s.manoeuvre_amp_m,
            });
            if let Some(c) = counters.as_mut() {
                c.note_launch(&s.class_id);
            }
            s.remaining = s.remaining.saturating_sub(1);
            s.next_fire_step = step.saturating_add(s.interval_s as u64);
        }
        if book.active[i].remaining == 0 {
            book.active.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Count attacking flights that reached the ground as leaks (interceptors falling back are not
/// leaks: counting every impact reported more leaks than launches).
pub fn sync_air_defense_leak_counters_system(
    flights: Option<Res<crate::combat::ballistics::BallisticFlightBook>>,
    mut counters: Option<ResMut<AirDefenseCounters>>,
    mut last_impacts: Local<u64>,
) {
    let (Some(book), Some(counters)) = (flights, counters.as_mut()) else {
        return;
    };
    if book.threat_impacts <= *last_impacts {
        return;
    }
    let delta = book.threat_impacts - *last_impacts;
    *last_impacts = book.threat_impacts;
    // Without per-impact class in the book summary, attribute leaks to cruise_subsonic baseline
    // when unknown; detailed class attribution lands with AD-4 kill path.
    for _ in 0..delta {
        counters.note_leak("impact");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ballistics::BallisticFlightBook;
    use crate::combat::missile_catalog::MissileCatalogPlugin;
    use crate::systems::sim_control::SimStepClock;
    use std::collections::VecDeque;

    #[test]
    fn launch_salvo_step_schedules_and_fires() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(MissileCatalogPlugin)
            .init_resource::<LaunchSalvoBook>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<BallisticFlightBook>()
            .init_resource::<SimStepClock>()
            .insert_resource(EngineScriptHost {
                pending_steps: VecDeque::from([ScenarioStep::LaunchSalvo {
                    faction_slot: 1,
                    origin: ScenarioWorldTile {
                        tile_x: 90,
                        tile_z: 200,
                    },
                    target: ScenarioWorldTile {
                        tile_x: 160,
                        tile_z: 160,
                    },
                    class: "cruise_subsonic".into(),
                    count: 2,
                    interval_s: 1,
                    warhead: None,
                }]),
                running: true,
                ..Default::default()
            })
            .add_systems(
                Update,
                (
                    run_launch_salvo_step_system,
                    tick_launch_salvo_book_system,
                )
                    .chain(),
            );

        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.due = 1;
            clock.steps = 1;
        }
        app.update();
        assert!(app.world().resource::<EngineScriptHost>().pending_steps.is_empty());
        assert_eq!(
            app.world().resource::<FlightLaunchQueue>().pending.len(),
            1,
            "first round fires on schedule step"
        );
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.due = 1;
            clock.steps = 2;
        }
        app.update();
        assert_eq!(
            app.world().resource::<FlightLaunchQueue>().pending.len(),
            2
        );
        let c = app.world().resource::<AirDefenseCounters>();
        assert_eq!(c.launched_total(), 2);
    }
}
