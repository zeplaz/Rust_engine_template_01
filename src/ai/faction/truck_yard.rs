//! An AI faction whose trucks wait for a bay extends its truck yard: the free sides the player's
//! yard card offers, queued through [`LotPlanQueue`]. The yard owner checks, bills and lays it.

use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::lots::{free_yard_extensions, YardExtension};
use crate::construction::site_staging::{site_bays, DepotYard, LotGround, LotPlanQueue, TruckLot, YardTier};
use crate::economy::logistics::orders::{
    LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes, OwnerId, SiteRole,
};
use crate::systems::sim_control::SimStepClock;

/// Sim steps (1 s) between two looks at the waiting trucks.
const YARD_CHECK_STEPS: u64 = 30;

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

/// One extension per faction at a time: while trucks wait at a full depot yard and no lot of the
/// faction is queued or being supplied, ask for the free side with the cheapest bays it can pay.
pub fn ai_extend_yard_for_waiting_trucks_system(
    sim: Option<Res<LogisticsOrderSimRes>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    controllers: Query<&FactionAiController>,
    yards: Query<(Option<&LogisticsOrderSiteId>, &DepotYard, Option<&YardTier>, Has<TruckLot>)>,
    ground: LotGround,
    queue: Option<ResMut<LotPlanQueue>>,
    clock: Res<SimStepClock>,
    mut next_check: Local<u64>,
) {
    let (Some(sim), Some(snapshot), Some(mut queue)) = (sim, snapshot, queue) else {
        return;
    };
    if clock.steps < *next_check || sim.sim.waiting_fleets.is_empty() {
        return;
    }
    *next_check = clock.steps + YARD_CHECK_STEPS;
    for c in controllers.iter().filter(|c| c.enabled) {
        let busy = queue.pending.iter().any(|p| p.owner_slot == c.slot)
            || queue.waiting.iter().any(|w| w.plan.owner_slot == c.slot);
        if busy {
            continue;
        }
        let owner = OwnerId(c.slot);
        let side = sim
            .sim
            .waiting_fleets
            .iter()
            .filter(|(_, rows)| rows.iter().any(|w| w.owner == owner))
            .find_map(|(home, _)| {
                let (_, yard, tier, _) =
                    yards.iter().find(|(id, _, _, lot)| !lot && id.is_some_and(|id| id.0 == *home))?;
                let lots = yards.iter().filter(|(.., lot)| *lot).map(|(_, y, ..)| y);
                // A free bay means the trucks are on their way in.
                if site_bays(yard, lots).len() > sim.sim.trucks_based_at(*home) {
                    return None;
                }
                free_yard_extensions(yard, c.slot, tier.copied().unwrap_or_default(), &ground, &queue)
                    .into_iter()
                    .filter(|side| can_pay(&snapshot.0, owner, &side.bill))
                    .min_by_key(cost_per_bay)
            });
        if let Some(side) = side {
            queue.pending.push(side.plan);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::faction::FactionDoctrine;
    use crate::economy::logistics::orders::{CargoClassMask, SiteId};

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
