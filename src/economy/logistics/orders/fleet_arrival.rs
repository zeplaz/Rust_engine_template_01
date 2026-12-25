//! A depot's starting trucks arrive when its first truck yard stands (PLAN-TRUCK-YARDS).
//!
//! When a depot registers, its [`super::DepotStartingFleet`] is written down as waiting
//! ([`LogisticsOrderSim::waiting_fleets`], saved with the vehicles). Once the depot has a
//! [`DepotYard`], [`arrive_waiting_fleets_system`] brings the trucks in one after another, one per
//! bay; the rest wait until the yard is bigger or a truck is gone.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::model::{CargoClassMask, OwnerId, SiteId};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::sim::{CommandOutcome, LogisticsOrderCommand, LogisticsOrderSim};
use super::snapshot::METRES_PER_TILE;
use crate::construction::site_staging::{site_bays, DepotYard, TruckLot};
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::systems::sim_control::{SimStepClock, SimTick};

/// Sim steps (1 s) between two trucks arriving at one depot.
pub const TRUCK_ARRIVAL_STEPS: u64 = 4;
/// Sim steps a depot that lays its own yard may be without one. Then its trucks come anyway: a
/// base with no room for a yard must not stay without trucks for ever.
pub const FLEET_WITHOUT_YARD_STEPS: u64 = 300;
/// Sim steps between two reminders of what the player's waiting trucks need.
const WAITING_REMINDER_STEPS: u64 = 600;

/// This depot's owner lays its first yard by hand; without the component the yard lays itself.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandLaidFirstYard {
    /// Trucks waited for that yard when the depot registered. `false` for a save from before
    /// trucks waited: its trucks are here, so the yard lays itself.
    pub needed: bool,
}

/// Trucks of one kind that wait for their depot's yard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WaitingTrucks {
    pub owner: OwnerId,
    pub class_mask: CargoClassMask,
    pub capacity_units: u32,
    pub speed_mps: f32,
    pub count: u32,
}

impl LogisticsOrderSim {
    /// Write down the fleet `home` gets once it has a yard:
    /// `(class_mask, capacity_units, speed_mps, count)`.
    pub fn expect_fleet(&mut self, owner: OwnerId, home: SiteId, fleet: &[(CargoClassMask, u32, f32, u32)]) {
        let rows: Vec<WaitingTrucks> = fleet
            .iter()
            .filter(|(.., count)| *count > 0)
            .map(|&(class_mask, capacity_units, speed_mps, count)| WaitingTrucks {
                owner,
                class_mask,
                capacity_units,
                speed_mps,
                count,
            })
            .collect();
        if !rows.is_empty() {
            self.waiting_fleets.insert(home, rows);
        }
    }

    /// Trucks that still wait for the yard of `home`.
    #[must_use]
    pub fn trucks_waiting_at(&self, home: SiteId) -> u32 {
        self.waiting_fleets.get(&home).map_or(0, |rows| rows.iter().map(|w| w.count).sum())
    }

    /// Road trucks based at `home`, wherever they are now. For free bays use
    /// [`Self::bays_taken_at`], which counts machines too.
    #[must_use]
    pub fn trucks_based_at(&self, home: SiteId) -> usize {
        self.vehicles.values().filter(|v| v.home == home && !v.mode.is_rail() && !v.mode.is_machine()).count()
    }

    /// The waiting kind (row of [`Self::waiting_fleets`]) with the smallest share of its trucks here;
    /// the first listed on a tie. Taking the rows in order filled a small yard with dry-goods trucks
    /// and left every tanker outside, so nothing that needs diesel could ever be built.
    fn next_waiting_kind(&self, home: SiteId) -> Option<usize> {
        let share = |w: &WaitingTrucks| {
            let here = self
                .vehicles
                .values()
                .filter(|v| v.home == home && v.class_mask == w.class_mask && v.capacity_units == w.capacity_units)
                .count() as u64;
            (here, here + u64::from(w.count))
        };
        // Compared as fractions by cross-multiplying: whole numbers, so every run agrees.
        let rows = self.waiting_fleets.get(&home)?;
        (0..rows.len()).min_by(|&a, &b| {
            let ((here_a, all_a), (here_b, all_b)) = (share(&rows[a]), share(&rows[b]));
            (here_a * all_b).cmp(&(here_b * all_a))
        })
    }

    /// Bring in the next waiting truck of `home`. `false` when none came.
    pub fn admit_waiting_truck(&mut self, home: SiteId) -> bool {
        if !self.sites.contains_key(&home) {
            return false;
        }
        let Some(kind) = self.next_waiting_kind(home) else {
            return false;
        };
        let Some(rows) = self.waiting_fleets.get_mut(&home) else {
            return false;
        };
        let next = rows.get_mut(kind).map(|w| {
            w.count = w.count.saturating_sub(1);
            LogisticsOrderCommand::AddVehicle {
                owner: w.owner,
                home,
                class_mask: w.class_mask,
                capacity_units: w.capacity_units,
                speed_mps: w.speed_mps,
            }
        });
        rows.retain(|w| w.count > 0);
        if rows.is_empty() {
            self.waiting_fleets.remove(&home);
        }
        next.is_some_and(|truck| matches!(self.apply(truck), CommandOutcome::CreatedVehicle(_)))
    }
}

/// Sole owner of arrivals: one truck every [`TRUCK_ARRIVAL_STEPS`] at each depot whose yard (with
/// the lots touching it) has a bay for it. Counts sim steps, so it stands still in a pause and follows the time scale.
pub fn arrive_waiting_fleets_system(
    mut res: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    depots: Query<(Option<&DepotYard>, Option<&HandLaidFirstYard>)>,
    lots: Query<&DepotYard, With<TruckLot>>,
    clock: Res<SimStepClock>,
    mut no_yard_since: Local<BTreeMap<SiteId, u64>>,
) {
    if clock.due == 0 || res.sim.waiting_fleets.is_empty() {
        return;
    }
    let before = clock.steps.saturating_sub(u64::from(clock.due));
    let arrivals = clock.steps / TRUCK_ARRIVAL_STEPS - before / TRUCK_ARRIVAL_STEPS;
    let homes: Vec<SiteId> = res.sim.waiting_fleets.keys().copied().collect();
    for home in homes {
        // A loaded depot that has not registered again yet is not here.
        let Some((yard, by_hand)) = registry.entity_of.get(&home).and_then(|e| depots.get(*e).ok()) else {
            continue;
        };
        if yard.is_some() {
            no_yard_since.remove(&home);
        } else {
            if by_hand.is_some_and(|h| h.needed) {
                continue;
            }
            let since = *no_yard_since.entry(home).or_insert(clock.steps);
            if clock.steps.saturating_sub(since) < FLEET_WITHOUT_YARD_STEPS {
                continue;
            }
        }
        let free = yard.map_or(usize::MAX, |y| site_bays(y, lots.iter()).len().saturating_sub(res.sim.bays_taken_at(home)));
        for _ in 0..arrivals.min(free as u64) {
            if !res.sim.admit_waiting_truck(home) {
                break;
            }
        }
    }
}

/// What the player reads while `trucks` wait for the first yard. The first sentence stands alone:
/// the alert strip shows only the start.
#[must_use]
pub fn missing_first_yard_text(trucks: u32) -> String {
    let (noun, verb) = if trucks == 1 { ("truck", "arrives") } else { ("trucks", "arrive") };
    format!(
        "Build a truck yard near your HQ. Your {trucks} {noun} {verb} when it is finished. \
         Use the Truck lot tool; the first yard is free."
    )
}

/// What the player reads while `trucks` wait because every bay is taken.
#[must_use]
pub fn yard_full_text(trucks: u32) -> String {
    let (noun, verb) = if trucks == 1 { ("truck", "waits") } else { ("trucks", "wait") };
    format!(
        "Truck yard full: {trucks} {noun} {verb} for a free bay. \
         Make the yard bigger with the Truck lot tool, or lay a lot against it."
    )
}

/// Tells the player what the waiting trucks need (alert strip and Events tab): a first yard, or
/// more bays. Said when it starts and again now and then while it lasts.
pub fn report_waiting_trucks_system(
    res: Res<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    depots: Query<(Option<&DepotYard>, Option<&HandLaidFirstYard>)>,
    lots: Query<&DepotYard, With<TruckLot>>,
    clock: Res<SimStepClock>,
    tick: Option<Res<SimTick>>,
    log: Option<ResMut<PlayerEventLog>>,
    mut told: Local<BTreeMap<(SiteId, bool), u64>>,
) {
    let Some(mut log) = log else { return };
    for (home, rows) in &res.sim.waiting_fleets {
        let trucks: u32 = rows.iter().filter(|w| w.owner == OwnerId::PLAYER).map(|w| w.count).sum();
        let Some((yard, by_hand)) = registry.entity_of.get(home).and_then(|e| depots.get(*e).ok()) else {
            continue;
        };
        let stuck = match yard {
            Some(y) => site_bays(y, lots.iter()).len() <= res.sim.bays_taken_at(*home),
            None => by_hand.is_some_and(|h| h.needed),
        };
        let subject = (*home, yard.is_some());
        let recent = told.get(&subject).is_some_and(|at| clock.steps.saturating_sub(*at) < WAITING_REMINDER_STEPS);
        let Some(meta) = registry.meta.get(home).filter(|_| trucks > 0 && stuck && !recent) else {
            continue;
        };
        told.insert(subject, clock.steps);
        let [x, z] = meta.world_xz.map(|m| (m / METRES_PER_TILE).floor() as i32);
        push_player_event_row(
            &mut log,
            PlayerEventRow {
                tick: tick.as_ref().map_or(0, |t| t.0),
                category: PlayerEventCategory::Build,
                severity: PlayerEventSeverity::Warn,
                target_ref: format!("tile({x},{z})"),
                label: if yard.is_some() { yard_full_text(trucks) } else { missing_first_yard_text(trucks) },
                effect_id: 0,
                parent_id: None,
                dispatch_ok: true,
            },
        );
    }
}

/// Lay a yard at every base that has none, for headless tests without the construction systems.
#[cfg(test)]
pub(crate) fn lay_yards_at_bases(app: &mut App) {
    let world = app.world_mut();
    let bases: Vec<Entity> =
        world.query_filtered::<Entity, (With<super::DepotStartingFleet>, Without<DepotYard>)>().iter(world).collect();
    let yard = DepotYard::over(&[IVec2::new(4, 4), IVec2::new(8, 7)]).expect("yard");
    for base in bases {
        world.entity_mut(base).insert(yard.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::super::plugin::{
        capture_logistics_orders_save, install_logistics_orders_save, sync_logistics_order_sites_system,
        DepotFleetSeed, DepotStartingFleet, LogisticsOrderSite, LogisticsOrderSiteId, PlantStockMirror,
    };
    use super::super::snapshot::SiteRole;
    use super::*;

    fn depot() -> (LogisticsOrderSite, DepotStartingFleet, HandLaidFirstYard) {
        (
            LogisticsOrderSite {
                name: "HQ".into(),
                owner: OwnerId::PLAYER,
                role: SiteRole::Depot,
                position_m: Some([160.0, 160.0]),
            },
            DepotStartingFleet(vec![(CargoClassMask::FREIGHT, 10, 12.0, 2), (CargoClassMask::TANKER, 20, 11.0, 1)]),
            HandLaidFirstYard { needed: true },
        )
    }

    fn game() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsSiteRegistry>()
            .init_resource::<PlantStockMirror>()
            .init_resource::<DepotFleetSeed>()
            .init_resource::<SimStepClock>()
            .init_resource::<PlayerEventLog>()
            .add_systems(
                Update,
                (sync_logistics_order_sites_system, arrive_waiting_fleets_system, report_waiting_trucks_system)
                    .chain(),
            );
        let hq = app.world_mut().spawn(depot()).id();
        (app, hq)
    }

    fn steps(app: &mut App, n: u32) {
        for _ in 0..n {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.steps += 1;
            clock.due = 1;
            app.update();
        }
    }

    fn trucks(app: &App) -> (usize, u32) {
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        (sim.vehicles.len(), sim.waiting_fleets.values().flatten().map(|w| w.count).sum())
    }

    fn lay(app: &mut App, hq: Entity) {
        let yard = DepotYard::over(&[IVec2::new(4, 4), IVec2::new(8, 7)]).expect("yard");
        app.world_mut().entity_mut(hq).insert(yard);
    }

    #[test]
    fn trucks_come_one_by_one_once_the_yard_stands_and_not_in_a_pause() {
        let (mut app, hq) = game();
        steps(&mut app, FLEET_WITHOUT_YARD_STEPS as u32 + 10);
        assert_eq!(trucks(&app), (0, 3), "no yard, no trucks");
        let log = app.world().resource::<PlayerEventLog>();
        assert_eq!(log.rows.len(), 1, "told once, not every step");
        assert!(log.rows[0].label.starts_with("Build a truck yard near your HQ. Your 3 trucks arrive"));

        lay(&mut app, hq);
        steps(&mut app, TRUCK_ARRIVAL_STEPS as u32);
        assert_eq!(trucks(&app), (1, 2));
        app.world_mut().resource_mut::<SimStepClock>().due = 0;
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(trucks(&app), (1, 2), "paused");
        steps(&mut app, 20);
        assert_eq!(trucks(&app), (3, 0));
    }

    #[test]
    fn a_small_yard_gets_some_of_every_kind_of_truck() {
        let (mut app, hq) = game();
        let home = SiteId(1);
        lay(&mut app, hq);
        app.world_mut().get_mut::<DepotYard>(hq).expect("yard").bays.truncate(4);
        app.update();
        let fleet = [(CargoClassMask::FREIGHT, 10, 12.0, 26), (CargoClassMask::TANKER, 20, 11.0, 13)];
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.expect_fleet(OwnerId::PLAYER, home, &fleet);
        steps(&mut app, 60);
        assert_eq!(trucks(&app), (4, 35));
        let sim = &app.world().resource::<LogisticsOrderSimRes>().sim;
        assert_eq!(sim.vehicles.values().filter(|v| v.class_mask == CargoClassMask::TANKER).count(), 1);
    }

    #[test]
    fn only_as_many_trucks_come_as_there_are_bays_and_a_bigger_yard_lets_the_rest_in() {
        let (mut app, hq) = game();
        lay(&mut app, hq);
        let all = app.world().get::<DepotYard>(hq).expect("yard").bays.clone();
        app.world_mut().get_mut::<DepotYard>(hq).expect("yard").bays.truncate(1);
        steps(&mut app, 40);
        assert_eq!(trucks(&app), (1, 2), "one bay, one truck");
        let log = app.world().resource::<PlayerEventLog>();
        assert_eq!(log.rows.len(), 1, "told once");
        assert!(log.rows[0].label.starts_with("Truck yard full: 2 trucks wait for a free bay."));

        app.world_mut().get_mut::<DepotYard>(hq).expect("yard").bays = all;
        steps(&mut app, 20);
        assert_eq!(trucks(&app), (3, 0));
    }

    #[test]
    fn a_save_keeps_waiting_trucks_and_an_old_one_never_gets_a_second_fleet() {
        let (mut app, hq) = game();
        lay(&mut app, hq);
        steps(&mut app, TRUCK_ARRIVAL_STEPS as u32);
        assert_eq!(trucks(&app), (1, 2));
        let save = capture_logistics_orders_save(
            app.world().resource::<LogisticsOrderSimRes>(),
            app.world().resource::<LogisticsSiteRegistry>(),
        );
        let text = super::super::persistence::logistics_orders_save_to_ron(&save).expect("ron");
        let load = |old: bool| {
            let mut save: super::super::LogisticsOrdersSave = ron::from_str(&text).expect("read back");
            if old {
                save.sim.waiting_fleets.clear();
            }
            let (mut app, hq) = game();
            app.world_mut().resource_scope(|world, mut res: Mut<LogisticsOrderSimRes>| {
                world.resource_scope(|world, mut registry: Mut<LogisticsSiteRegistry>| {
                    let mut mirror = world.resource_mut::<PlantStockMirror>();
                    install_logistics_orders_save(&mut res, &mut registry, &mut mirror, save, false).expect("install");
                });
            });
            app.update();
            assert!(app.world().get::<LogisticsOrderSiteId>(hq).is_some());
            let needed = app.world().get::<HandLaidFirstYard>(hq).expect("kept").needed;
            (trucks(&app), needed)
        };
        assert_eq!(load(false), ((1, 2), true), "the rest still waits for the yard");
        assert_eq!(load(true), ((1, 0), false), "trucks are here: the yard lays itself");
    }
}
