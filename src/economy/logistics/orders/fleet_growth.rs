//! Fleets grow with the economy: a faction's depot builds a vehicle when that faction's fleet of a
//! cargo class cannot keep up (plan LO-5 / spine P4, vehicle production feeds the pool).
//!
//! Reads only the snapshot; writes only [`LogisticsOrderCommand::BuildVehicle`] requests, which the
//! order sim applies atomically (materials debited from the depot's stock, or rejected). Runs for
//! factions whose logistics are automated ([`AutoSupplyPolicy::enabled`]); a player who runs
//! logistics by hand adds vehicles from the orders panel.
//!
//! **P4:** class of waiting orders resolves through [`CargoKindRegistry`] when present (Steel /
//! Machinery / munitions / personnel), so growth tracks registry classes — not a second vehicle ECS.
//! Logistics **formations** that amplify haul capacity remain DEFER (see plan charter).

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::auto_supply::AutoSupplyPolicy;
use super::cargo_registry::CargoKindRegistry;
use super::model::{CargoClassMask, CargoKind, DemandHealth, OrderStatus, OwnerId, Priority, WaitReason};
use super::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use super::sim::LogisticsOrderCommand;
use super::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use super::model::SiteId;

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

/// The recipe to build for `owner`, among classes whose fleet is at least `busy_fraction` busy:
/// one with orders waiting for a vehicle (at least `min_waiting_orders`) or short demands that
/// lack trucks ([`demand_vehicle_deficit`]). Front (`High`+) shortage first, then most wanted.
#[must_use]
pub fn saturated_recipe<'a>(
    policy: &'a FleetGrowthPolicy,
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    registry: Option<&CargoKindRegistry>,
) -> Option<&'a VehicleRecipe> {
    let mut waiting: BTreeMap<u8, u32> = BTreeMap::new();
    for o in snap.orders.iter().filter(|o| o.owner == owner) {
        if o.status == OrderStatus::Waiting(WaitReason::NoVehicles) {
            *waiting
                .entry(cargo_class_bit(registry, o.cargo.as_str()))
                .or_default() += 1;
        }
    }
    let deficit = demand_vehicle_deficit(snap, owner, registry);
    let sum = |m: &BTreeMap<u8, u32>, mask: CargoClassMask| -> u32 {
        m.iter().filter(|(bit, _)| mask.0 & **bit != 0).map(|(_, n)| *n).sum()
    };
    policy
        .recipes
        .iter()
        .filter_map(|r| {
            let wait = sum(&waiting, r.class_mask);
            let (short, short_high) = deficit
                .iter()
                .filter(|(bit, _)| r.class_mask.0 & **bit != 0)
                .fold((0, 0), |(a, h), (_, (s, sh))| (a + s, h + sh));
            if wait < policy.min_waiting_orders.max(1) && short == 0 {
                return None;
            }
            let (total, busy) = snap
                .vehicles
                .iter()
                .filter(|v| v.owner == owner && v.class_mask == r.class_mask)
                .fold((0u32, 0u32), |(t, b), v| (t + 1, b + u32::from(v.order.is_some())));
            let saturated = total == 0 || busy as f32 >= policy.busy_fraction * total as f32;
            saturated.then_some(((short_high, wait + short), r))
        })
        .max_by_key(|(key, _)| *key)
        .map(|(_, r)| r)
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

/// Build one vehicle per saturated faction per `interval_ticks`, at its depot that holds the
/// materials (lowest id first; a depot short of materials builds nothing).
pub fn grow_depot_fleets_system(
    policy: Res<FleetGrowthPolicy>,
    auto: Res<AutoSupplyPolicy>,
    registry: Res<CargoKindRegistry>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut last_build: Local<BTreeMap<OwnerId, u64>>,
) {
    let snap = &snapshot.0;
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
        let fleet = snap.fleet(owner);
        // Trucks on their way in are not a shortage: nothing is bought before they are here.
        if fleet.arriving > 0 || fleet.total >= policy.max_fleet {
            continue;
        }
        let Some(recipe) = saturated_recipe(&policy, snap, owner, Some(&registry)) else {
            continue;
        };
        // Refuse builds whose materials are not registry cargo (P4).
        if recipe.cost.iter().any(|(tag, _)| !registry.contains(tag)) {
            continue;
        }
        // Trucks are built from stock the owner's open demands do not still need (a truck must
        // not eat the steel of the dam it is meant to supply).
        let depot = snap.sites_of(owner, SiteRole::Depot).find(|d| {
            recipe.cost.iter().all(|(tag, n)| {
                d.stock.iter().find(|r| r.cargo == *tag).is_some_and(|r| {
                    r.on_hand.saturating_sub(r.reserved_out) >= n + open_need(snap, owner, tag)
                })
            })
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
    use crate::economy::logistics::orders::model::CargoClass;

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
}
