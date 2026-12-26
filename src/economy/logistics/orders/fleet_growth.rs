//! Fleets grow with the economy: a faction's depot builds a vehicle when that faction's fleet of a
//! cargo class cannot keep up (plan LO-5 / spine P4, vehicle production feeds the pool).
//!
//! Reads only the snapshot; writes only [`LogisticsOrderCommand::BuildVehicle`] requests, which the
//! order sim applies atomically (materials debited from the depot's stock, or rejected). Runs for
//! factions whose logistics are automated ([`AutoSupplyPolicy::enabled`]); a player who runs
//! logistics by hand adds vehicles from the orders panel.
//!
//! One truck per bay: a depot builds a truck only when a bay of its yard is free for it, counting
//! the trucks based there (also those on the road) and those still waiting. One exception: a full
//! yard still builds a truck for a cargo that none of the owner's trucks can carry, or that waits at
//! the depot while every truck for it is cut off.
//!
//! **P4:** class of waiting orders resolves through [`CargoKindRegistry`] when present (Steel /
//! Machinery / munitions / personnel), so growth tracks registry classes — not a second vehicle ECS.
//! Logistics **formations** that amplify haul capacity remain DEFER (see plan charter).

use std::collections::BTreeMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::auto_supply::AutoSupplyPolicy;
use super::cargo_registry::CargoKindRegistry;
use super::model::{CargoClassMask, CargoKind, DemandHealth, OrderId, OrderStatus, OwnerId, Priority, WaitReason};
use super::plugin::{
    LogisticsOrderRequest, LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use super::sim::LogisticsOrderCommand;
use super::snapshot::{LogisticsOrdersSnapshot, SiteRole, SiteRow};
use super::model::SiteId;
use crate::construction::site_staging::{site_bays, DepotYard, TruckLot};

/// Ticks an order stays out of every free truck's reach before its depot builds one, so a road that
/// closes for a moment builds nothing.
pub const CUT_OFF_TICKS: u64 = 600;

/// One buildable vehicle: what it carries and what it costs (tonnes from the depot's stock).
#[derive(Clone, Debug, PartialEq)]
pub struct VehicleRecipe {
    pub class_mask: CargoClassMask,
    pub capacity_units: u32,
    pub speed_mps: f32,
    pub cost: Vec<(&'static str, u32)>,
}

/// When and what depots build.
#[derive(Resource, Clone, Debug)]
pub struct FleetGrowthPolicy {
    /// Order-sim ticks (sim seconds) between two builds of one faction: the build time.
    pub interval_ticks: u64,
    /// Build when at least this share of the faction's vehicles of a class is busy...
    pub busy_fraction: f32,
    /// ...and at least this many of its orders wait for a vehicle of that class.
    pub min_waiting_orders: u32,
    /// No faction grows past this many vehicles.
    pub max_fleet: u32,
    pub recipes: Vec<VehicleRecipe>,
}

impl Default for FleetGrowthPolicy {
    fn default() -> Self {
        Self {
            interval_ticks: 120,
            busy_fraction: 0.85,
            min_waiting_orders: 2,
            max_fleet: 64,
            recipes: vec![
                // 10 t box truck: ~6 t of steel body/chassis, 2 t of drivetrain.
                VehicleRecipe {
                    class_mask: CargoClassMask::FREIGHT,
                    capacity_units: 10,
                    speed_mps: 12.0,
                    cost: vec![("Steel", 6), ("Machinery", 2)],
                },
                // 25 t bulk hauler (bulk only, slower; ~30 % more tonnes moved per tonne of steel than
                // the box truck, so it wins gravel / cement / coal runs).
                VehicleRecipe {
                    class_mask: CargoClassMask::BULK,
                    capacity_units: 25,
                    speed_mps: 10.0,
                    cost: vec![("Steel", 10), ("Machinery", 3)],
                },
                // 20 m3 tanker.
                VehicleRecipe {
                    class_mask: CargoClassMask::TANKER,
                    capacity_units: 20,
                    speed_mps: 11.0,
                    cost: vec![("Steel", 8), ("Machinery", 2)],
                },
                // Troop carrier (personnel class) — same Steel/Machinery spine.
                VehicleRecipe {
                    class_mask: CargoClassMask::TROOP,
                    capacity_units: 12,
                    speed_mps: 15.0,
                    cost: vec![("Steel", 5), ("Machinery", 2)],
                },
            ],
        }
    }
}

/// True when every recipe cost tag is present in the cargo registry (P4 gate).
#[must_use]
pub fn recipe_costs_in_registry(policy: &FleetGrowthPolicy, reg: &CargoKindRegistry) -> bool {
    policy
        .recipes
        .iter()
        .all(|r| r.cost.iter().all(|(tag, _)| reg.contains(tag)))
}

fn cargo_class_bit(reg: Option<&CargoKindRegistry>, tag: &str) -> u8 {
    let class = reg
        .map(|r| r.class_of(&CargoKind::new(tag)))
        .unwrap_or_else(|| CargoKind::new(tag).class());
    CargoClassMask::of(class).0
}

/// Vehicles `owner` is short, per cargo class bit: for each of its short demands (Low / Starving)
/// that a standing line serves, the trucks that line needs running ([`DemandRow::trucks_needed`],
/// 1 when unknown) minus the vehicles already on its lines. `(all, high)`: `high` counts only
/// demands at `High`+ (fronts), which are built for first.
///
/// [`DemandRow::trucks_needed`]: super::snapshot::DemandRow::trucks_needed
#[must_use]
pub fn demand_vehicle_deficit(
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    registry: Option<&CargoKindRegistry>,
) -> BTreeMap<u8, (u32, u32)> {
    let mut on_lines: BTreeMap<(super::model::SiteId, &str), u32> = BTreeMap::new();
    for o in snap.orders.iter().filter(|o| o.owner == owner && o.standing) {
        *on_lines.entry((o.sink, o.cargo.as_str())).or_default() += o.vehicles;
    }
    let mut out: BTreeMap<u8, (u32, u32)> = BTreeMap::new();
    for d in snap.demands.iter().filter(|d| {
        d.owner == owner && d.served_by > 0 && d.draw_rate_per_min > 0 && d.health != DemandHealth::Satisfied
    }) {
        let have = on_lines.get(&(d.site, d.cargo.as_str())).copied().unwrap_or(0);
        let short = d.trucks_needed.unwrap_or(1).max(1).saturating_sub(have);
        if short == 0 {
            continue;
        }
        let e = out.entry(cargo_class_bit(registry, &d.cargo)).or_default();
        e.0 += short;
        if d.priority >= Priority::High {
            e.1 += short;
        }
    }
    out
}

/// The recipe [`saturated_recipes`] puts first.
#[must_use]
pub fn saturated_recipe<'a>(
    policy: &'a FleetGrowthPolicy,
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    registry: Option<&CargoKindRegistry>,
) -> Option<&'a VehicleRecipe> {
    saturated_recipes(policy, snap, owner, registry).first().copied()
}

/// The recipes worth building for `owner`, most wanted first, among classes whose fleet is at least `busy_fraction` busy:
/// one with orders waiting for a vehicle (at least `min_waiting_orders`) or short demands that
/// lack trucks ([`demand_vehicle_deficit`]). Restore missing service first, then front
/// (`High`+) shortage, then most wanted.
#[must_use]
pub fn saturated_recipes<'a>(
    policy: &'a FleetGrowthPolicy,
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    registry: Option<&CargoKindRegistry>,
) -> Vec<&'a VehicleRecipe> {
    let mut waiting: BTreeMap<u8, u32> = BTreeMap::new();
    let mut replacement = 0u8;
    for o in snap.orders.iter().filter(|o| o.owner == owner) {
        let OrderStatus::Waiting(reason @ (WaitReason::NoVehicles | WaitReason::NoCompatibleVehicle)) = o.status else {
            continue;
        };
        let bit = cargo_class_bit(registry, &o.cargo);
        if reason == WaitReason::NoVehicles {
            *waiting.entry(bit).or_default() += 1;
        }
        // Losing the last carrier changes the wait reason. A run that lost its load may
        // also be stranded while the surviving trucks work other orders. A standing
        // line's lifetime loss count is not evidence of a shortage on its current trip.
        if (reason == WaitReason::NoCompatibleVehicle || (!o.standing && o.lost > 0))
            && ![o.source, o.sink].iter().all(|&id| snap.site(id).is_some_and(|s| s.role == SiteRole::Yard))
        {
            replacement |= bit;
        }
    }
    let deficit = demand_vehicle_deficit(snap, owner, registry);
    let sum = |m: &BTreeMap<u8, u32>, mask: CargoClassMask| -> u32 {
        m.iter().filter(|(bit, _)| mask.0 & **bit != 0).map(|(_, n)| *n).sum()
    };
    let mut wanted: Vec<_> = policy
        .recipes
        .iter()
        .filter_map(|r| {
            let wait = sum(&waiting, r.class_mask);
            let (short, short_high) = deficit
                .iter()
                .filter(|(bit, _)| r.class_mask.0 & **bit != 0)
                .fold((0, 0), |(a, h), (_, (s, sh))| (a + s, h + sh));
            let replace = replacement & r.class_mask.0 != 0;
            if !replace && wait < policy.min_waiting_orders.max(1) && short == 0 {
                return None;
            }
            let (total, busy) = snap
                .vehicles
                .iter()
                .filter(|v| v.owner == owner && v.class_mask == r.class_mask)
                .fold((0u32, 0u32), |(t, b), v| (t + 1, b + u32::from(v.order.is_some())));
            let saturated = total == 0 || busy as f32 >= policy.busy_fraction * total as f32;
            saturated.then_some(((replace, short_high, wait + short), r))
        })
        .collect();
    // Stable, then reversed: of two equally wanted the later recipe comes first.
    wanted.sort_by_key(|(key, _)| *key);
    wanted.into_iter().rev().map(|(_, r)| r).collect()
}

/// Units of `tag` the owner's demands still want: buffer target minus on hand and inbound.
#[must_use]
pub fn open_need(snap: &LogisticsOrdersSnapshot, owner: OwnerId, tag: &str) -> u32 {
    snap.demands
        .iter()
        .filter(|d| d.owner == owner && d.cargo == tag)
        .map(|d| d.buffer_target.saturating_sub(d.on_hand + d.inbound))
        .sum()
}

/// Cargo class bit → depot, for each order of `owner` that has been out of every free truck's reach
/// for [`CUT_OFF_TICKS`] (`since`: first tick seen), picks up at a depot of the owner (a truck built
/// there stands at the load) and has no truck of the class out working (that one will come).
fn stranded_pickups(
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    registry: Option<&CargoKindRegistry>,
    since: &BTreeMap<OrderId, u64>,
) -> BTreeMap<u8, SiteId> {
    let mut out = BTreeMap::new();
    for o in snap.orders.iter().filter(|o| o.owner == owner) {
        let long = since.get(&o.id).is_some_and(|t| snap.tick >= t + CUT_OFF_TICKS);
        if !long || !snap.sites_of(owner, SiteRole::Depot).any(|d| d.id == o.source) {
            continue;
        }
        let bit = cargo_class_bit(registry, o.cargo.as_str());
        let working = snap.vehicles.iter().any(|v| {
            v.owner == owner && !v.rail && v.class_mask.0 & bit != 0 && v.order.is_some() && !v.road_held
        });
        if !working {
            out.insert(bit, o.source);
        }
    }
    out
}

/// Whether a depot may build a truck: the `bays` of its yard (`None`: it has no yard yet), the bays
/// `based` vehicles claim there (a machine claims two) and the trucks still `waiting` for it. `missing_kind`: the owner has no truck that
/// can fetch some cargo this one carries.
#[must_use]
pub fn depot_may_build(bays: Option<usize>, based: usize, waiting: u32, missing_kind: bool) -> bool {
    match bays {
        Some(bays) if based >= bays => missing_kind,
        // Waiting trucks that have, or will get, a bay come before a new one.
        _ => waiting == 0,
    }
}

/// The depots' truck yards and the trucks that claim their bays.
#[derive(SystemParam)]
pub struct YardRoom<'w, 's> {
    sim: Res<'w, LogisticsOrderSimRes>,
    yards: Query<'w, 's, (&'static LogisticsOrderSiteId, &'static DepotYard), Without<TruckLot>>,
    lots: Query<'w, 's, &'static DepotYard, With<TruckLot>>,
}

impl YardRoom<'_, '_> {
    fn may_build(&self, depot: SiteId, missing_kind: bool) -> bool {
        let bays = self
            .yards
            .iter()
            .find(|(id, _)| id.0 == depot)
            .map(|(_, yard)| site_bays(yard, self.lots.iter()).len());
        let sim = &self.sim.sim;
        depot_may_build(bays, sim.bays_taken_at(depot), sim.trucks_waiting_at(depot), missing_kind)
    }
}

/// Build one vehicle per saturated faction per `interval_ticks`, at its depot that holds the
/// materials and has a bay for it (lowest id first; a depot short of materials builds nothing).
pub fn grow_depot_fleets_system(
    policy: Res<FleetGrowthPolicy>,
    auto: Res<AutoSupplyPolicy>,
    registry: Res<CargoKindRegistry>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    room: YardRoom,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut last_build: Local<BTreeMap<OwnerId, u64>>,
    mut cut_since: Local<BTreeMap<OrderId, u64>>,
) {
    let snap = &snapshot.0;
    cut_since.retain(|id, _| snap.pickup_cut.contains(id));
    for id in &snap.pickup_cut {
        cut_since.entry(*id).or_insert(snap.tick);
    }
    let mut owners: Vec<OwnerId> = snap
        .sites
        .iter()
        .filter(|s| s.role == SiteRole::Depot)
        .map(|s| s.owner)
        .collect();
    owners.sort();
    owners.dedup();
    for owner in owners.into_iter().filter(|o| auto.enabled(*o)) {
        if last_build
            .get(&owner)
            .is_some_and(|t| snap.tick < t + policy.interval_ticks)
        {
            continue;
        }
        if snap.fleet(owner).total >= policy.max_fleet {
            continue;
        }
        let carried = snap
            .vehicles
            .iter()
            .filter(|v| v.owner == owner && !v.rail)
            .fold(0u8, |mask, v| mask | v.class_mask.0);
        let stranded = stranded_pickups(snap, owner, Some(&registry), &cut_since);
        let cut_bits = stranded.keys().fold(0u8, |mask, bit| mask | bit);
        let missing = |r: &VehicleRecipe| r.class_mask.0 & (!carried | cut_bits) != 0;
        // A truck for a cut-off load is built where the load waits.
        let pickup = |r: &VehicleRecipe| {
            stranded.iter().find(|(bit, _)| r.class_mask.0 & **bit != 0).map(|(_, depot)| *depot)
        };
        // Trucks are built from stock the owner's open demands do not still need (a truck must
        // not eat the steel of the dam it is meant to supply).
        let affords = |d: &SiteRow, r: &VehicleRecipe| {
            r.cost.iter().all(|(tag, n)| {
                d.stock.iter().find(|row| row.cargo == *tag).is_some_and(|row| {
                    row.on_hand.saturating_sub(row.reserved_out) >= n + open_need(snap, owner, tag)
                })
            })
        };
        // Cut-off cargo first, then the most wanted truck that some depot has room for.
        let wanted = policy.recipes.iter().filter(|r| pickup(r).is_some()).chain(
            saturated_recipes(&policy, snap, owner, Some(&registry))
                .into_iter()
                .filter(|r| pickup(r).is_none()),
        );
        let Some(recipe) = wanted.into_iter().find(|r| {
            snap.sites_of(owner, SiteRole::Depot).any(|d| {
                room.may_build(d.id, missing(r))
                    // An unaffordable cut-off truck must not hold back the other kinds.
                    && pickup(r).is_none_or(|p| p == d.id && affords(d, r))
            })
        }) else {
            continue;
        };
        // Refuse builds whose materials are not registry cargo (P4).
        if recipe.cost.iter().any(|(tag, _)| !registry.contains(tag)) {
            continue;
        }
        let depot = snap.sites_of(owner, SiteRole::Depot).find(|d| {
            pickup(recipe).is_none_or(|p| p == d.id)
                && room.may_build(d.id, missing(recipe))
                && affords(d, recipe)
        });
        let Some(depot) = depot else { continue };
        requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuildVehicle {
            owner,
            home: depot.id,
            class_mask: recipe.class_mask,
            capacity_units: recipe.capacity_units,
            speed_mps: recipe.speed_mps,
            cost: recipe
                .cost
                .iter()
                .map(|(tag, n)| (CargoKind::new(*tag), *n))
                .collect(),
        }));
        last_build.insert(owner, snap.tick);
    }
}

/// Does `owner` need another train? Yes when a yard → yard order waits for a vehicle and every
/// train the owner has is busy (or it has none).
#[must_use]
pub fn owner_needs_a_train(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Option<SiteId> {
    let yard = |id: SiteId| snap.site(id).is_some_and(|s| s.role == SiteRole::Yard);
    let waiting = snap.orders.iter().find(|o| {
        o.owner == owner
            && yard(o.source)
            && yard(o.sink)
            && matches!(o.status, OrderStatus::Waiting(WaitReason::NoVehicles | WaitReason::NoCompatibleVehicle))
    })?;
    let trains: Vec<_> = snap.vehicles.iter().filter(|v| v.owner == owner && v.rail).collect();
    (trains.is_empty() || trains.iter().all(|v| v.order.is_some())).then_some(waiting.source)
}

/// Automated factions: a yard holding the materials builds a train when trains are short
/// (at most one per faction per `rail.build_interval_s`). The player builds from the yard's card.
pub fn grow_yard_trains_system(
    auto: Res<AutoSupplyPolicy>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut last_build: Local<BTreeMap<OwnerId, u64>>,
) {
    let snap = &snapshot.0;
    let rail = &crate::infrastructure::road_tier_table().rail;
    let mut owners: Vec<OwnerId> = snap.sites.iter().filter(|s| s.role == SiteRole::Yard).map(|s| s.owner).collect();
    owners.sort();
    owners.dedup();
    for owner in owners.into_iter().filter(|o| auto.enabled(*o)) {
        if last_build.get(&owner).is_some_and(|t| snap.tick < t + rail.build_interval_s) {
            continue;
        }
        let Some(wanted_at) = owner_needs_a_train(snap, owner) else {
            continue;
        };
        let cost = rail.train_cost();
        let has = |y: &&crate::economy::logistics::orders::snapshot::SiteRow| {
            cost.iter().all(|(tag, n)| y.stock.iter().find(|r| r.cargo == *tag).is_some_and(|r| r.on_hand.saturating_sub(r.reserved_out) >= *n))
        };
        // The yard the train is wanted at, else any yard of the owner with the materials.
        let Some(yard) = snap.site(wanted_at).filter(has).or_else(|| snap.sites_of(owner, SiteRole::Yard).find(has)) else {
            continue;
        };
        requests.write(LogisticsOrderRequest(LogisticsOrderCommand::BuildTrain {
            owner,
            home: yard.id,
            wagons: rail.build_wagons,
            wagon_capacity: rail.wagon_capacity,
            speed_mps: rail.speed_mps(),
            cost: cost.iter().map(|(t, n)| (CargoKind::new(*t), *n)).collect(),
        }));
        last_build.insert(owner, snap.tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::cargo_registry::load_cargo_kind_registry;
    use crate::economy::logistics::orders::model::{CargoClass, ConsumerKind, OrderId};
    use crate::economy::logistics::orders::snapshot::{build_snapshot, DemandRow, SiteRow, StockRow};
    use crate::economy::logistics::orders::sim::TravelModel;
    use bevy::ecs::message::Messages;

    #[test]
    fn default_recipes_cover_freight_tanker_troop_and_registry_steel_machinery() {
        let policy = FleetGrowthPolicy::default();
        let (reg, _) = load_cargo_kind_registry();
        assert!(recipe_costs_in_registry(&policy, &reg));
        assert!(policy
            .recipes
            .iter()
            .any(|r| r.class_mask == CargoClassMask::FREIGHT));
        assert!(policy
            .recipes
            .iter()
            .any(|r| r.class_mask == CargoClassMask::TANKER));
        assert!(policy
            .recipes
            .iter()
            .any(|r| r.class_mask == CargoClassMask::TROOP));
        assert_eq!(reg.get("Steel").unwrap().class, CargoClass::Bulk);
        assert_eq!(reg.get("Machinery").unwrap().class, CargoClass::Bulk);
    }

    const OWNER: OwnerId = OwnerId(1);
    const HOME: SiteId = SiteId(1);

    struct Near;

    impl TravelModel for Near {
        fn travel_ticks(&self, _: SiteId, _: SiteId, _: f32) -> Option<u32> {
            Some(10)
        }
    }

    fn short_demand(cargo: &str, priority: Priority) -> DemandRow {
        DemandRow {
            site: SiteId(9),
            site_name: "Site".into(),
            owner: OWNER,
            cargo: cargo.into(),
            unit: "t",
            consumer: ConsumerKind::Construction,
            on_hand: 0,
            inbound: 0,
            buffer_target: 10,
            reorder_point: 5,
            draw_rate_per_min: 10,
            priority,
            health: DemandHealth::Starving,
            served_by: 1,
            starved_ticks: 0,
            unmet_ticks: 0,
            shortfall_total: 0,
            time_to_empty_ticks: None,
            round_trip_ticks: None,
            trucks_needed: Some(5),
        }
    }

    /// A depot with `bays` bays, one busy box truck based there, `waiting` box trucks expected at
    /// `waiting_at`, and the materials for any truck. Returns the class of the truck it builds.
    fn built(bays: usize, waiting: u32, waiting_at: SiteId, demands: Vec<DemandRow>) -> Option<CargoClassMask> {
        let mut sim = LogisticsOrderSimRes::default();
        for site in [HOME, SiteId(2)] {
            let _ = sim.sim.apply(LogisticsOrderCommand::RegisterSite { site, name: "Depot".into() });
        }
        let _ = sim.sim.apply(LogisticsOrderCommand::AddVehicle {
            owner: OWNER,
            home: HOME,
            class_mask: CargoClassMask::FREIGHT,
            capacity_units: 10,
            speed_mps: 12.0,
        });
        sim.sim.expect_fleet(OWNER, waiting_at, &[(CargoClassMask::FREIGHT, 10, 12.0, waiting)]);
        let mut snap = build_snapshot(&sim.sim, &BTreeMap::new(), &Near);
        snap.vehicles[0].order = Some(OrderId(1));
        let stock = ["Steel", "Machinery"]
            .map(|cargo| StockRow { cargo: cargo.into(), unit: "t", on_hand: 1000, reserved_out: 0, inbound: 0 })
            .to_vec();
        snap.sites = vec![SiteRow {
            id: HOME,
            name: "HQ".into(),
            owner: OWNER,
            role: SiteRole::Depot,
            world_xz: [0.0; 2],
            tile: [0; 2],
            stock,
            priority: 8,
        }];
        snap.demands = demands;

        let mut app = App::new();
        app.init_resource::<FleetGrowthPolicy>()
            .init_resource::<AutoSupplyPolicy>()
            .init_resource::<CargoKindRegistry>()
            .insert_resource(LogisticsOrdersSnapshotRes(snap))
            .insert_resource(sim)
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, grow_depot_fleets_system);
        let mut yard = DepotYard::over(&[IVec2::new(10, 10), IVec2::new(14, 12)]).expect("yard");
        assert!(yard.bays.len() >= bays);
        yard.bays.truncate(bays);
        app.world_mut().spawn((LogisticsOrderSiteId(HOME), yard));
        app.update();
        let mut requests = app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>();
        let class = requests.drain().find_map(|r| match r.0 {
            LogisticsOrderCommand::BuildVehicle { class_mask, .. } => Some(class_mask),
            _ => None,
        });
        class
    }

    #[test]
    fn a_full_yard_builds_no_truck() {
        assert_eq!(built(1, 0, HOME, vec![short_demand("Gravel", Priority::Normal)]), None);
        assert!(built(2, 0, HOME, vec![short_demand("Gravel", Priority::Normal)]).is_some(), "a bay is free");
    }

    #[test]
    fn a_machine_leaves_two_bays_less_for_trucks() {
        let mut sim = LogisticsOrderSimRes::default();
        let _ = sim.sim.apply(LogisticsOrderCommand::RegisterSite { site: HOME, name: "Depot".into() });
        for cargo in ["Steel", "Machinery"] {
            let _ = sim.sim.apply(LogisticsOrderCommand::SetStock { site: HOME, cargo: CargoKind::new(cargo), on_hand: 100 });
        }
        sim.sim.yard_bays.insert(HOME, 2);
        let _ = sim.sim.apply(LogisticsOrderCommand::BuyMachine {
            owner: OWNER,
            home: HOME,
            kind: crate::economy::logistics::orders::model::MachineKind::Grader,
        });
        assert_eq!((sim.sim.bays_taken_at(HOME), sim.sim.trucks_based_at(HOME)), (2, 0));
        assert!(!depot_may_build(Some(2), sim.sim.bays_taken_at(HOME), 0, false));
    }

    #[test]
    fn a_full_yard_still_builds_the_kind_the_owner_has_none_of() {
        let demands = vec![short_demand("Gravel", Priority::High), short_demand("Diesel", Priority::Normal)];
        assert_eq!(built(1, 3, HOME, demands), Some(CargoClassMask::TANKER));
    }

    /// Site 3 is cut off from every other site.
    struct Cut;

    impl TravelModel for Cut {
        fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
            (from == to || (from != SiteId(3) && to != SiteId(3))).then_some(10)
        }
    }

    /// The depot's one bay is taken by a box truck, a tanker is based at each of `tankers`, and
    /// (`run`) Diesel waits at the depot for another site.
    fn tanker_depot(tankers: &[SiteId], run: bool) -> App {
        let mut sim = LogisticsOrderSimRes::default();
        for site in [HOME, SiteId(3), SiteId(9)] {
            let _ = sim.sim.apply(LogisticsOrderCommand::RegisterSite { site, name: "Site".into() });
        }
        let trucks = std::iter::once((HOME, CargoClassMask::FREIGHT))
            .chain(tankers.iter().map(|home| (*home, CargoClassMask::TANKER)));
        for (home, class_mask) in trucks {
            let _ = sim.sim.apply(LogisticsOrderCommand::AddVehicle {
                owner: OWNER,
                home,
                class_mask,
                capacity_units: 20,
                speed_mps: 11.0,
            });
        }
        if run {
            let _ = sim.sim.apply(LogisticsOrderCommand::SetStock {
                site: HOME,
                cargo: CargoKind::new("Diesel"),
                on_hand: 100,
            });
            let _ = sim.sim.apply(LogisticsOrderCommand::CreateOneOffRun {
                owner: OWNER,
                source: HOME,
                sink: SiteId(9),
                cargo: CargoKind::new("Diesel"),
                quantity: 80,
                priority: Priority::Normal,
                vehicle_cap: None,
            });
        }
        sim.sim.tick(&Cut);
        let mut snap = build_snapshot(&sim.sim, &BTreeMap::new(), &Cut);
        let stock = ["Steel", "Machinery"]
            .map(|cargo| StockRow { cargo: cargo.into(), unit: "t", on_hand: 1000, reserved_out: 0, inbound: 0 })
            .to_vec();
        snap.sites = vec![SiteRow {
            id: HOME,
            name: "HQ".into(),
            owner: OWNER,
            role: SiteRole::Depot,
            world_xz: [0.0; 2],
            tile: [0; 2],
            stock,
            priority: 8,
        }];
        let mut app = App::new();
        app.init_resource::<FleetGrowthPolicy>()
            .init_resource::<AutoSupplyPolicy>()
            .init_resource::<CargoKindRegistry>()
            .insert_resource(LogisticsOrdersSnapshotRes(snap))
            .insert_resource(sim)
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, grow_depot_fleets_system);
        let mut yard = DepotYard::over(&[IVec2::new(10, 10), IVec2::new(14, 12)]).expect("yard");
        yard.bays.truncate(1);
        app.world_mut().spawn((LogisticsOrderSiteId(HOME), yard));
        app
    }

    fn built_for_tankers(tankers: &[SiteId], run: bool) -> [Option<CargoClassMask>; 2] {
        let mut app = tanker_depot(tankers, run);
        [0, CUT_OFF_TICKS].map(|later| {
            app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.tick += later;
            app.update();
            let mut requests = app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>();
            let class = requests.drain().find_map(|r| match r.0 {
                LogisticsOrderCommand::BuildVehicle { class_mask, .. } => Some(class_mask),
                _ => None,
            });
            class
        })
    }

    #[test]
    fn flood_replaces_the_last_tanker_before_routine_growth_and_charges_the_depot() {
        use crate::economy::logistics::orders::vehicle_flood::FloodEffect;
        let mut app = tanker_depot(&[HOME], true);
        let mut snap = {
            let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
            let sim = &mut res.sim;
            let tanker = sim.vehicles.values().find(|v| v.class_mask == CargoClassMask::TANKER).unwrap().id;
            sim.apply_vehicle_flood(&[(tanker, FloodEffect::Swept)], 1.0);
            for (tag, on_hand) in [("Steel", 8), ("Machinery", 2)] {
                let _ = sim.apply(LogisticsOrderCommand::SetStock { site: HOME, cargo: CargoKind::new(tag), on_hand });
            }
            sim.tick(&Cut);
            build_snapshot(sim, &BTreeMap::new(), &Cut)
        };
        assert_eq!(snap.orders[0].status, OrderStatus::Waiting(WaitReason::NoCompatibleVehicle));
        let depot = snap.sites.iter_mut().find(|s| s.id == HOME).unwrap();
        depot.owner = OWNER;
        depot.role = SiteRole::Depot;
        snap.demands.push(short_demand("Gravel", Priority::High));
        assert_eq!(saturated_recipe(&FleetGrowthPolicy::default(), &snap, OWNER, None).unwrap().class_mask,
            CargoClassMask::TANKER);
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0 = snap;
        app.update();
        let mut requests = app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>();
        let mut builds: Vec<_> = requests.drain().collect();
        assert_eq!(builds.len(), 1);
        let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
        let sim = &mut res.sim;
        let _ = sim.apply(builds.pop().unwrap().0);
        assert_eq!(sim.vehicles.values().filter(|v| v.class_mask == CargoClassMask::TANKER).count(), 1);
        for tag in ["Steel", "Machinery"] {
            assert_eq!(sim.stock.get(HOME, &CargoKind::new(tag)).on_hand, 0);
        }
    }

    #[test]
    fn one_waiting_run_gets_replacement_priority_only_after_a_loss() {
        let app = tanker_depot(&[HOME], true);
        let mut snap = app.world().resource::<LogisticsOrdersSnapshotRes>().0.clone();
        // The surviving tanker is working a different order.
        let tanker = snap.vehicles.iter_mut().find(|v| v.class_mask == CargoClassMask::TANKER).unwrap();
        tanker.order = Some(OrderId(99));
        snap.orders[0].status = OrderStatus::Waiting(WaitReason::NoVehicles);
        snap.orders[0].vehicles = 0;
        snap.orders[0].in_flight = 0;
        let policy = FleetGrowthPolicy::default();
        assert!(saturated_recipe(&policy, &snap, OWNER, None).is_none());
        snap.orders[0].lost = 20;
        assert_eq!(saturated_recipe(&policy, &snap, OWNER, None).unwrap().class_mask, CargoClassMask::TANKER);
        snap.orders[0].standing = true;
        assert!(saturated_recipe(&policy, &snap, OWNER, None).is_none());
    }

    #[test]
    fn a_cut_off_tanker_is_replaced_after_a_while() {
        assert_eq!(built_for_tankers(&[SiteId(3)], true), [None, Some(CargoClassMask::TANKER)]);
    }

    #[test]
    fn an_idle_or_busy_tanker_builds_nothing() {
        assert_eq!(built_for_tankers(&[HOME], false), [None, None], "idle at home");
        assert_eq!(built_for_tankers(&[HOME], true), [None, None], "busy");
        assert_eq!(built_for_tankers(&[HOME, SiteId(3)], true), [None, None], "one cut off, one working");
    }

    #[test]
    fn trucks_waiting_elsewhere_do_not_stop_growth() {
        assert!(built(4, 2, SiteId(2), vec![short_demand("Gravel", Priority::Normal)]).is_some());
    }
}
