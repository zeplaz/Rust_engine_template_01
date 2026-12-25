//! An AI faction whose trucks wait for a bay, or whose full yard keeps it from building the trucks
//! its haulage wants, extends its truck yard: the free sides the player's
//! yard card offers, queued through [`LotPlanQueue`]. The yard owner checks, bills and lays it.
//! The same is asked for a yard with no room for a construction machine ([`AiMachineBuying`]).

use bevy::prelude::*;

use super::machine_yard::AiMachineBuying;
use super::FactionAiController;
use crate::construction::lots::{free_yard_extensions, YardExtension};
use crate::construction::site_staging::{site_bays, DepotYard, LotGround, LotPlanQueue, TruckLot, YardTier};
use crate::economy::logistics::orders::{
    demand_vehicle_deficit, LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes,
    OrderStatus, OwnerId, SiteId, SiteRole, WaitReason,
};
use crate::economy::logistics::orders::snapshot::OrderRow;
use crate::systems::sim_control::SimStepClock;

/// Sim steps (1 s) between two looks at the waiting trucks.
const YARD_CHECK_STEPS: u64 = 30;

type Yards<'w, 's> = Query<
    'w,
    's,
    (Option<&'static LogisticsOrderSiteId>, &'static DepotYard, Option<&'static YardTier>, Has<TruckLot>),
>;

/// The yard of depot `home` itself (not a lot) and its surface.
fn depot_yard<'a>(yards: &'a Yards, home: SiteId) -> Option<(&'a DepotYard, YardTier)> {
    let (_, yard, tier, _) = yards.iter().find(|(id, _, _, lot)| !lot && id.is_some_and(|id| id.0 == home))?;
    Some((yard, tier.copied().unwrap_or_default()))
}

/// The free side of a yard with the cheapest bays the faction can pay.
fn cheapest_side(
    (yard, tier): (&DepotYard, YardTier),
    slot: u8,
    snap: &LogisticsOrdersSnapshot,
    ground: &LotGround,
    queue: &LotPlanQueue,
) -> Option<YardExtension> {
    free_yard_extensions(yard, slot, tier, ground, queue)
        .into_iter()
        .filter(|side| can_pay(snap, OwnerId(slot), &side.bill))
        .min_by_key(cost_per_bay)
}

/// Whether a lot of this faction is queued or being supplied.
fn lot_under_way(queue: &LotPlanQueue, slot: u8) -> bool {
    queue.pending.iter().any(|p| p.owner_slot == slot) || queue.waiting.iter().any(|w| w.plan.owner_slot == slot)
}

/// Whether the faction's depots together hold the whole bill.
fn can_pay(snap: &LogisticsOrdersSnapshot, owner: OwnerId, bill: &[(String, u32)]) -> bool {
    bill.iter().all(|(cargo, needed)| {
        let held: u32 = snap
            .sites_of(owner, SiteRole::Depot)
            .flat_map(|s| &s.stock)
            .filter(|row| row.cargo == *cargo)
            .map(|row| row.on_hand)
            .sum();
        held >= *needed
    })
}

/// Material units per added bay (times 1000, to compare as whole numbers).
fn cost_per_bay(side: &YardExtension) -> u64 {
    let units: u64 = side.bill.iter().map(|(_, n)| u64::from(*n)).sum();
    units * 1000 / (side.extra_bays.max(1) as u64)
}

/// Whether every road truck of `owner` has a job and there is work for more.
fn wants_more_trucks(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> bool {
    let all_busy = snap.vehicles.iter().filter(|v| v.owner == owner && !v.rail).all(|v| v.order.is_some());
    let waits = |o: &OrderRow| {
        o.owner == owner && o.status == OrderStatus::Waiting(WaitReason::NoVehicles)
    };
    all_busy && (snap.orders.iter().any(waits) || !demand_vehicle_deficit(snap, owner, None).is_empty())
}

/// One extension per faction at a time: while trucks wait at a full depot yard, or the faction wants
/// trucks its full yard has no bay for, and no lot of it is queued or being supplied, ask for the free side with the cheapest bays it can pay.
pub fn ai_extend_yard_for_waiting_trucks_system(
    sim: Option<Res<LogisticsOrderSimRes>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    controllers: Query<&FactionAiController>,
    yards: Yards,
    ground: LotGround,
    queue: Option<ResMut<LotPlanQueue>>,
    clock: Res<SimStepClock>,
    mut next_check: Local<u64>,
) {
    let (Some(sim), Some(snapshot), Some(mut queue)) = (sim, snapshot, queue) else {
        return;
    };
    if clock.steps < *next_check {
        return;
    }
    *next_check = clock.steps + YARD_CHECK_STEPS;
    for c in controllers.iter().filter(|c| c.enabled) {
        if lot_under_way(&queue, c.slot) {
            continue;
        }
        let owner = OwnerId(c.slot);
        let awaited = |home: SiteId| sim.sim.waiting_fleets.get(&home).is_some_and(|rows| rows.iter().any(|w| w.owner == owner));
        let wants_more = wants_more_trucks(&snapshot.0, owner);
        let side = snapshot
            .0
            .sites_of(owner, SiteRole::Depot)
            .map(|site| site.id)
            .filter(|home| wants_more || awaited(*home))
            .find_map(|home| {
                let (yard, tier) = depot_yard(&yards, home)?;
                let lots = yards.iter().filter(|(.., lot)| *lot).map(|(_, y, ..)| y);
                // A free bay takes the next truck.
                if site_bays(yard, lots).len() > sim.sim.bays_taken_at(home) {
                    return None;
                }
                cheapest_side((yard, tier), c.slot, &snapshot.0, &ground, &queue)
            });
        if let Some(side) = side {
            queue.pending.push(side.plan);
        }
    }
}

/// Drains the yards AI machine buying found full: the same extension, though trucks may have a bay.
pub fn ai_extend_yard_for_a_machine_system(
    wanted: Option<ResMut<AiMachineBuying>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    yards: Yards,
    ground: LotGround,
    queue: Option<ResMut<LotPlanQueue>>,
) {
    let (Some(mut wanted), Some(snapshot), Some(mut queue)) = (wanted, snapshot, queue) else {
        return;
    };
    if wanted.bays_wanted.is_empty() {
        return;
    }
    for (slot, home) in std::mem::take(&mut wanted.bays_wanted) {
        if lot_under_way(&queue, slot) {
            continue;
        }
        let side = depot_yard(&yards, home)
            .and_then(|yard| cheapest_side(yard, slot, &snapshot.0, &ground, &queue));
        if let Some(side) = side {
            queue.pending.push(side.plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::faction::FactionDoctrine;
    use crate::economy::logistics::orders::model::{ConsumerKind, DemandHealth, Priority};
    use crate::economy::logistics::orders::snapshot::DemandRow;
    use crate::economy::logistics::orders::CargoClassMask;

    const HOME: SiteId = SiteId(1);

    /// A slot-1 depot with a yard of no bays, two trucks waiting and `stock` of every material.
    fn app(stock: u32) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<LogisticsOrderSimRes>()
            .init_resource::<LogisticsOrdersSnapshotRes>()
            .init_resource::<LotPlanQueue>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, ai_extend_yard_for_waiting_trucks_system);
        app.world_mut()
            .resource_mut::<LogisticsOrderSimRes>()
            .sim
            .expect_fleet(OwnerId(1), HOME, &[(CargoClassMask::FREIGHT, 10, 12.0, 2)]);
        let rows = ["Gravel", "Cement"]
            .map(|cargo| crate::economy::logistics::orders::snapshot::StockRow {
                cargo: cargo.into(),
                unit: "t",
                on_hand: stock,
                reserved_out: 0,
                inbound: 0,
            })
            .to_vec();
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.sites.push(
            crate::economy::logistics::orders::snapshot::SiteRow {
                id: HOME,
                name: "HQ".into(),
                owner: OwnerId(1),
                role: SiteRole::Depot,
                world_xz: [0.0, 0.0],
                tile: [0, 0],
                stock: rows,
                priority: 8,
            },
        );
        app.world_mut().spawn(FactionAiController::new(1, FactionDoctrine::default()));
        let mut yard = DepotYard::over(&[IVec2::new(10, 10), IVec2::new(14, 12)]).expect("yard");
        yard.bays.clear();
        let depot = app.world_mut().spawn((LogisticsOrderSiteId(HOME), yard)).id();
        (app, depot)
    }

    fn pending(app: &App) -> Vec<u8> {
        app.world().resource::<LotPlanQueue>().pending.iter().map(|p| p.owner_slot).collect()
    }

    #[test]
    fn waiting_trucks_get_one_yard_extension_queued() {
        let (mut app, _) = app(10_000);
        app.update();
        assert_eq!(pending(&app), [1]);
        app.world_mut().resource_mut::<SimStepClock>().steps += YARD_CHECK_STEPS;
        app.update();
        assert_eq!(pending(&app), [1], "one at a time");
    }

    #[test]
    fn a_full_yard_with_work_for_more_trucks_is_extended() {
        let (mut app, _) = app(10_000);
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.waiting_fleets.clear();
        app.update();
        assert!(pending(&app).is_empty(), "nothing to carry");

        let (site, cargo) = (SiteId(9), "Gravel".to_string());
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.demands.push(DemandRow {
            site,
            site_name: "Works".into(),
            owner: OwnerId(1),
            cargo,
            unit: "t",
            consumer: ConsumerKind::Construction,
            on_hand: 0,
            inbound: 0,
            buffer_target: 10,
            reorder_point: 5,
            draw_rate_per_min: 10,
            priority: Priority::Normal,
            health: DemandHealth::Starving,
            served_by: 1,
            starved_ticks: 0,
            unmet_ticks: 0,
            shortfall_total: 0,
            time_to_empty_ticks: None,
            round_trip_ticks: None,
            trucks_needed: Some(5),
        });
        app.world_mut().resource_mut::<SimStepClock>().steps += YARD_CHECK_STEPS;
        app.update();
        assert_eq!(pending(&app), [1]);
    }

    #[test]
    fn a_yard_full_for_a_machine_is_extended_once() {
        let (mut app, _) = app(10_000);
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.waiting_fleets.clear();
        app.init_resource::<AiMachineBuying>().add_systems(Update, ai_extend_yard_for_a_machine_system);
        for _ in 0..2 {
            app.world_mut().resource_mut::<AiMachineBuying>().bays_wanted.insert(1, HOME);
            app.update();
        }
        assert_eq!(pending(&app), [1]);
    }

    #[test]
    fn no_extension_without_the_material_or_with_a_bay_free() {
        let (mut poor, _) = app(0);
        poor.update();
        assert!(pending(&poor).is_empty(), "cannot pay");

        let (mut roomy, depot) = app(10_000);
        roomy.world_mut().get_mut::<DepotYard>(depot).expect("yard").bays.push(Vec2::new(10.5, 10.5));
        roomy.update();
        assert!(pending(&roomy).is_empty(), "a bay is free");
    }
}
