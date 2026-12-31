//! An AI side with a ground job worked by hand buys the machine for its next work, with the request
//! the player's yard card sends ([`LogisticsOrderCommand::BuyMachine`]), from material to spare.
//! A yard with no two free bays is passed to [`super::truck_yard`] to extend.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::corridor_works::yard_slots::RoadWorksRules;
use crate::construction::way_in::ground_jobs::road_crews::{RoadCrewSpeeds, RoadJob};
use crate::construction::way_in::ground_jobs::{GroundJobState, GroundJobStatus, GroundJobsFrame, MachineWorkRates};
use crate::construction::SiteRepairBook;
use crate::economy::logistics::orders::model::{ConsumerKind, MachineKind, OwnerId, SiteId, VehicleId};
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::machines::MachineRefusal;
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineState, SiteRole};
use crate::systems::sim_control::SimStepClock;

/// Sim steps (1 s) between two looks at the ground jobs.
const MACHINE_CHECK_STEPS: u64 = 30;
/// A purchase not listed, or a new machine not sent off, after this many steps is waited for no more.
const BOUGHT_WAIT_STEPS: u64 = 60;

/// Units of each cargo a side's works still wait for.
pub type Awaited = BTreeMap<String, u64>;

/// What a side does about one ground job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineAsk {
    Buy {
        home: SiteId,
        kind: MachineKind,
    },
    /// Only the yard's space is missing.
    NeedBays {
        home: SiteId,
    },
}

#[derive(Clone, Copy, Debug)]
struct Bought {
    newest_before: Option<VehicleId>,
    at_step: u64,
}

/// AI machine purchases under way. `bays_wanted` is drained by the truck-yard extension system.
#[derive(Resource, Debug, Default)]
pub struct AiMachineBuying {
    /// Depot per faction slot whose yard has no room for a machine.
    pub bays_wanted: BTreeMap<u8, SiteId>,
    bought: BTreeMap<u8, Bought>,
    next_check: u64,
}

/// What `owner`'s building sites and plants (demands) and repairs (`repair_bill`: cargo, needed,
/// delivered) still wait for.
pub fn awaited_material<'a>(
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    repair_bill: impl Iterator<Item = (&'a str, f32, f32)>,
) -> Awaited {
    let mut out = Awaited::new();
    for d in snap
        .demands
        .iter()
        .filter(|d| d.owner == owner && matches!(d.consumer, ConsumerKind::Construction | ConsumerKind::Plant))
    {
        *out.entry(d.cargo.clone()).or_default() +=
            u64::from(d.buffer_target.saturating_sub(d.on_hand.saturating_add(d.inbound)));
    }
    for (cargo, needed, delivered) in repair_bill {
        *out.entry(cargo.to_string()).or_default() += (needed - delivered).max(0.0).ceil() as u64;
    }
    out
}

/// Free units of `cargo` at one of `owner`'s depots, or at all of them.
fn depot_stock(snap: &LogisticsOrdersSnapshot, owner: OwnerId, depot: Option<SiteId>, cargo: &str) -> u64 {
    snap.sites_of(owner, SiteRole::Depot)
        .filter(|s| depot.is_none_or(|d| s.id == d))
        .flat_map(|s| &s.stock)
        .filter(|row| row.cargo == cargo)
        .map(|row| u64::from(row.on_hand.saturating_sub(row.reserved_out)))
        .sum()
}

/// `None`: nothing to buy for `job`. Never for the player.
#[must_use]
pub fn plan_machine(
    owner: OwnerId,
    job: &GroundJobState,
    snap: &LogisticsOrdersSnapshot,
    rates: &MachineWorkRates,
    awaited: &Awaited,
) -> Option<MachineAsk> {
    let by_hand = job.status == GroundJobStatus::Working { by_hand: true };
    if owner == OwnerId::PLAYER || job.owner != owner || !job.auto_send || !by_hand {
        return None;
    }
    let work = job.next_work?;
    let rate = |kind| rates.rate(kind, work);
    if job.machines.iter().any(|m| rate(m.kind) > 0.0) {
        return None;
    }
    best_offer(owner, snap, awaited, job.stand, rate)
}

/// The same for a road stage a crew does by hand.
#[must_use]
pub fn plan_road_machine(
    owner: OwnerId,
    road: &RoadJob,
    snap: &LogisticsOrdersSnapshot,
    speeds: &RoadCrewSpeeds,
    awaited: &Awaited,
) -> Option<MachineAsk> {
    if owner == OwnerId::PLAYER || road.owner != owner {
        return None;
    }
    let stage = road.wants_machine()?;
    best_offer(owner, snap, awaited, road.front[stage.slot()], |kind| speeds.machine(stage, kind))
}

/// The machine to buy for work at `at`, which each kind does at `rate`; `None` while one that can
/// do it is free.
fn best_offer(
    owner: OwnerId,
    snap: &LogisticsOrdersSnapshot,
    awaited: &Awaited,
    at: [i32; 2],
    rate: impl Fn(MachineKind) -> f32,
) -> Option<MachineAsk> {
    let able = |kind| rate(kind) > 0.0;
    let covered = snap.machines.iter().any(|m| {
            m.owner == owner
                && able(m.kind)
                && !m.held
                && m.tile.is_none()
                && matches!(m.state, MachineState::InYard | MachineState::Returning)
        });
    if covered {
        return None;
    }
    let distance = |home: SiteId| {
        snap.site(home).map_or(i32::MAX, |s| IVec2::from_array(s.tile).distance_squared(IVec2::from_array(at)))
    };
    // Best rate first, then the nearest depot.
    let mut offers: Vec<_> = snap
        .machine_yards
        .iter()
        .filter(|yard| yard.owner == owner)
        .flat_map(|yard| yard.offers.iter().map(move |offer| (yard.site, offer)))
        .filter(|(_, offer)| {
            able(offer.kind)
                && offer.price.iter().all(|(cargo, units)| {
                    let kept = awaited.get(cargo).copied().unwrap_or(0);
                    depot_stock(snap, owner, None, cargo) >= kept + u64::from(*units)
                })
        })
        .collect();
    offers.sort_by(|(a_home, a), (b_home, b)| {
        rate(b.kind)
            .total_cmp(&rate(a.kind))
            .then(distance(*a_home).cmp(&distance(*b_home)))
            .then(a_home.cmp(b_home))
            .then(a.kind.cmp(&b.kind))
    });
    if let Some(&(home, offer)) = offers.iter().find(|(_, offer)| offer.refusal.is_none()) {
        return Some(MachineAsk::Buy { home, kind: offer.kind });
    }
    offers
        .iter()
        .find(|(home, offer)| {
            // A full yard is refused before the price is looked at.
            offer.refusal == Some(MachineRefusal::YardFull)
                && offer
                    .price
                    .iter()
                    .all(|(cargo, units)| depot_stock(snap, owner, Some(*home), cargo) >= u64::from(*units))
        })
        .map(|&(home, _)| MachineAsk::NeedBays { home })
}

fn newest_machine(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Option<VehicleId> {
    snap.machines.iter().filter(|m| m.owner == owner).map(|m| m.id).max()
}

/// Whether the machine bought last has still to set out and arrive.
fn still_coming(bought: Bought, snap: &LogisticsOrdersSnapshot, owner: OwnerId, step: u64) -> bool {
    let recent = step.abs_diff(bought.at_step) < BOUGHT_WAIT_STEPS;
    let mut new = snap.machines.iter().filter(|m| m.owner == owner && Some(m.id) > bought.newest_before).peekable();
    if new.peek().is_none() {
        return recent;
    }
    new.any(|m| !m.held && (m.state == MachineState::Outbound || (m.state == MachineState::InYard && recent)))
}

/// One purchase per AI side at a time, for the first of its hand-worked jobs that can use one.
pub fn ai_buy_machines_system(
    jobs: Option<Res<GroundJobsFrame>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    (rates, rules): (Option<Res<MachineWorkRates>>, Option<Res<RoadWorksRules>>),
    repairs: Option<Res<SiteRepairBook>>,
    controllers: Query<&FactionAiController>,
    clock: Option<Res<SimStepClock>>,
    requests: Option<ResMut<Messages<LogisticsOrderRequest>>>,
    mut state: ResMut<AiMachineBuying>,
) {
    let (Some(jobs), Some(snapshot), Some(rates), Some(clock), Some(mut requests)) =
        (jobs, snapshot, rates, clock, requests)
    else {
        return;
    };
    if clock.steps < state.next_check {
        return;
    }
    state.next_check = clock.steps + MACHINE_CHECK_STEPS;
    let snap = &snapshot.0;
    for c in controllers.iter().filter(|c| c.enabled) {
        let owner = OwnerId(c.slot);
        if state.bought.get(&c.slot).is_some_and(|b| still_coming(*b, snap, owner, clock.steps)) {
            continue;
        }
        state.bought.remove(&c.slot);
        let bill = repairs
            .iter()
            .flat_map(|book| book.jobs.values())
            .filter(|r| r.owner == owner && !r.closing)
            .flat_map(|r| r.bill.iter().map(|m| (m.cargo.as_str(), m.needed, m.delivered)));
        let awaited = awaited_material(snap, owner, bill);
        let speeds = rules.as_ref().map_or(RoadCrewSpeeds::BUILT_IN, |r| r.crews);
        let ask = jobs
            .jobs
            .iter()
            .find_map(|job| plan_machine(owner, job, snap, &rates, &awaited))
            .or_else(|| jobs.roads.values().find_map(|road| plan_road_machine(owner, road, snap, &speeds, &awaited)));
        match ask {
            Some(MachineAsk::Buy { home, kind }) => {
                requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuyMachine { owner, home, kind }));
                let newest_before = newest_machine(snap, owner);
                state.bought.insert(c.slot, Bought { newest_before, at_step: clock.steps });
                bevy::log::info!(target: "ai::machines", slot = c.slot, depot = home.0, ?kind, "AI buys a machine");
            }
            Some(MachineAsk::NeedBays { home }) => {
                state.bays_wanted.insert(c.slot, home);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::faction::FactionDoctrine;
    use crate::construction::way_in::ground_jobs::{GroundJobMachine, WorkKind};
    use crate::economy::logistics::orders::snapshot::{MachineOffer, MachineRow, MachineYardRow, SiteRow, StockRow};

    const HOME: SiteId = SiteId(1);
    const ME: OwnerId = OwnerId(1);

    fn job(owner: OwnerId) -> GroundJobState {
        GroundJobState {
            site: None,
            name: "Repair works 1".into(),
            owner,
            land: None,
            reason: "crater".into(),
            way: vec![[1, 0]],
            stand: [0, 0],
            front: Some([1, 0]),
            next_work: Some(WorkKind::Fill),
            progress_01: 0.0,
            machines: Vec::new(),
            auto_send: true,
            status: GroundJobStatus::Working { by_hand: true },
            cut_m3: 0.0,
            fill_m3: 0.0,
            spoil_m3: 0.0,
            borrowed_m3: 0.0,
        }
    }

    /// A depot with `stock` steel that offers every kind for 10 steel.
    fn snap(owner: OwnerId, stock: u32, refusal: Option<MachineRefusal>) -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot {
            sites: vec![SiteRow {
                id: HOME,
                name: "HQ".into(),
                owner,
                role: SiteRole::Depot,
                world_xz: [0.0, 0.0],
                tile: [0, 0],
                stock: vec![StockRow { cargo: "Steel".into(), unit: "t", on_hand: stock, reserved_out: 0, inbound: 0 }],
                priority: 8,
            }],
            machine_yards: vec![MachineYardRow {
                site: HOME,
                owner,
                machines: 0,
                offers: MachineKind::ALL
                    .into_iter()
                    .map(|kind| MachineOffer { kind, price: vec![("Steel".into(), 10)], refusal: refusal.clone() })
                    .collect(),
            }],
            ..Default::default()
        }
    }

    fn machine(state: MachineState, tile: Option<[i32; 2]>) -> MachineRow {
        MachineRow {
            id: VehicleId(7),
            owner: ME,
            kind: MachineKind::Dozer,
            home: HOME,
            state,
            tile,
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn plan(
        owner: OwnerId,
        job: &GroundJobState,
        snap: &LogisticsOrdersSnapshot,
        awaited: &Awaited,
    ) -> Option<MachineAsk> {
        plan_machine(owner, job, snap, &MachineWorkRates::default(), awaited)
    }

    const DOZER: Option<MachineAsk> = Some(MachineAsk::Buy { home: HOME, kind: MachineKind::Dozer });

    #[test]
    fn the_best_kind_for_the_next_work_is_bought() {
        let s = snap(ME, 10, None);
        assert_eq!(plan(ME, &job(ME), &s, &Awaited::new()), DOZER);
        let steep = GroundJobState { next_work: Some(WorkKind::SteepCut), ..job(ME) };
        assert_eq!(
            plan(ME, &steep, &s, &Awaited::new()),
            Some(MachineAsk::Buy { home: HOME, kind: MachineKind::Excavator })
        );
    }

    #[test]
    fn nothing_for_the_player_without_a_job_or_with_a_machine_to_hand() {
        let none = Awaited::new();
        let player = OwnerId::PLAYER;
        assert_eq!(plan(player, &job(player), &snap(player, 100, None), &none), None);
        assert_eq!(plan(ME, &job(OwnerId(2)), &snap(ME, 100, None), &none), None, "not its job");
        let mut s = snap(ME, 100, None);
        s.machines = vec![machine(MachineState::InYard, None)];
        assert_eq!(plan(ME, &job(ME), &s, &none), None, "free");
        s.machines = vec![machine(MachineState::Outbound, Some([0, 0]))];
        let mut coming = job(ME);
        coming.machines = vec![GroundJobMachine { id: VehicleId(7), kind: MachineKind::Dozer, at_work: false }];
        assert_eq!(plan(ME, &coming, &s, &none), None, "on the way");
        assert_eq!(plan(ME, &job(ME), &s, &none), DOZER, "busy elsewhere");
    }

    #[test]
    fn nothing_without_spare_stock_or_when_refused() {
        let s = snap(ME, 30, None);
        let waits = awaited_material(&s, ME, [("Steel", 25.0, 4.0)].into_iter());
        assert_eq!(waits.get("Steel"), Some(&21));
        assert_eq!(plan(ME, &job(ME), &s, &waits), None, "a repair waits");
        assert_eq!(plan(ME, &job(ME), &snap(ME, 9, None), &Awaited::new()), None);
        let refused = snap(ME, 100, Some(MachineRefusal::NoYard));
        assert_eq!(plan(ME, &job(ME), &refused, &Awaited::new()), None);
        let full = snap(ME, 100, Some(MachineRefusal::YardFull));
        assert_eq!(plan(ME, &job(ME), &full, &Awaited::new()), Some(MachineAsk::NeedBays { home: HOME }));
    }

    #[test]
    fn one_purchase_at_a_time_and_none_without_a_job() {
        let mut app = App::new();
        app.init_resource::<AiMachineBuying>()
            .init_resource::<GroundJobsFrame>()
            .init_resource::<MachineWorkRates>()
            .init_resource::<SimStepClock>()
            .insert_resource(LogisticsOrdersSnapshotRes(snap(ME, 100, None)))
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, ai_buy_machines_system);
        app.world_mut().spawn(FactionAiController::new(1, FactionDoctrine::default()));
        let sent = |app: &mut App| app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().count();
        app.update();
        assert_eq!(sent(&mut app), 0, "no job");
        app.world_mut().resource_mut::<GroundJobsFrame>().jobs.push(job(ME));
        app.world_mut().resource_mut::<SimStepClock>().steps += MACHINE_CHECK_STEPS;
        app.update();
        assert_eq!(sent(&mut app), 1);
        app.world_mut().resource_mut::<SimStepClock>().steps += MACHINE_CHECK_STEPS;
        app.update();
        assert_eq!(sent(&mut app), 0, "not listed yet");
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.machines =
            vec![machine(MachineState::Outbound, Some([0, 0]))];
        app.world_mut().resource_mut::<SimStepClock>().steps += BOUGHT_WAIT_STEPS;
        app.update();
        assert_eq!(sent(&mut app), 0, "on the way");
    }

    #[test]
    fn a_side_buys_a_roller_for_a_road_it_rolls_by_hand_and_the_player_decides_alone() {
        let road = RoadJob { owner: ME, levelled: 1.0, laid: 0.6, rolled: 0.1, auto_send: true, by_hand: [false, true], ..Default::default() };
        let ask = |owner, road: &RoadJob| {
            plan_road_machine(owner, road, &snap(ME, 10, None), &RoadCrewSpeeds::BUILT_IN, &Awaited::new())
        };
        assert_eq!(ask(ME, &road), Some(MachineAsk::Buy { home: HOME, kind: MachineKind::Roller }));
        let first = RoadJob { levelled: 0.1, by_hand: [true, true], ..road.clone() };
        assert_eq!(ask(ME, &first), Some(MachineAsk::Buy { home: HOME, kind: MachineKind::Grader }));
        assert_eq!(ask(ME, &RoadJob { rolled: 0.9, laid: 1.0, ..road.clone() }), None, "nearly done");
        assert_eq!(ask(OwnerId::PLAYER, &RoadJob { owner: OwnerId::PLAYER, ..road }), None);
    }
}
