//! A tank that goes up hits what stands around it.
//!
//! The vapour of its contents flashes over: a shock that wears off with distance, and plates of the
//! shell that fly at some of the neighbours. A light fuel, a full tank and a shell that burst from
//! inside make it worse. A neighbour whose shell gives way spills in turn, so one tank can set off
//! a row, or none. Damage goes through [`StudioEquipmentRequestQueue`] like any other.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::site_addition::SiteEquipmentAdditions;
use super::studio_entrance::EquipmentSpecBook;
use super::studio_equipment_blast::{site_unit_rects, EquipmentStrike};
use super::studio_equipment_parts::EquipmentComponentsTable;
use super::studio_equipment_state::{EquipmentHitMark, StudioEquipmentRequestQueue, StudioEquipmentState};
use crate::economy::resource_flow::{EscapeCause, IncidentId};
use crate::strategic::PlannedSite;
use crate::systems::fire::contents_spill::{ContentsSpill, ContentsSpillBook};
use crate::systems::fire::ember_physics::hash01;
use crate::systems::fire::entity_exposure::tile_center_world_m;

/// Damage (0..1) of the strongest burst to what touches it.
const SHOCK: f32 = 0.95;
/// Chance that a plate of the strongest burst strikes a unit beside it; above 1 it is certain
/// close by.
const PLATE_CHANCE: f32 = 1.6;
/// Damage (0..1) of a plate that strikes.
const PLATE: f32 = 0.95;

/// How hard a tank goes up, 0..1.
fn burst_power(spill: &ContentsSpill) -> f32 {
    let vapour = ((100.0 - spill.fuel.law().flash_point_c) / 140.0).clamp(0.0, 1.0);
    let sealed = match spill.escape.cause {
        EscapeCause::Split => 1.0,
        // Already open to the air when it lights.
        EscapeCause::Struck => 0.4,
    };
    vapour * sealed * spill.escape.force
}

/// How far the shock is felt (m).
fn burst_reach_m(spill: &ContentsSpill) -> f32 {
    14.0 + 1.5 * spill.pool_radius_m()
}

/// Share of the blow left for a unit on `lo..hi`; `None` for the tank itself and what is too far.
fn share_at(centre: Vec2, reach_m: f32, lo: Vec2, hi: Vec2) -> Option<f32> {
    let gap = centre.distance(centre.clamp(lo, hi));
    (gap > 0.01 && gap < reach_m).then(|| 1.0 - gap / reach_m)
}

/// Every tank that opened since the last call, once.
pub fn burst_hits_neighbours_system(
    book: Res<ContentsSpillBook>,
    registry: Res<BuildingDefinitionRegistry>,
    specs: Res<EquipmentSpecBook>,
    table: Option<Res<EquipmentComponentsTable>>,
    sites: Query<(Entity, &PlannedSite, Option<&SiteEquipmentAdditions>), With<StudioEquipmentState>>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut seen: Local<BTreeSet<(u64, u32, u64)>>,
) {
    if !book.is_changed() {
        return;
    }
    let key = |i: IncidentId| (i.owner, i.instance_generation, i.sequence);
    let strike = EquipmentStrike { registry: &registry, specs: &specs, table: table.as_deref() };
    for spill in &book.spills {
        // A loaded game brings back pools whose tanks went up long ago.
        if !seen.insert(key(spill.incident)) || spill.age_secs > 1.0 {
            continue;
        }
        let power = burst_power(spill);
        if power < 0.05 {
            continue;
        }
        let (centre, reach, seed) = (tile_center_world_m(spill.tile) + spill.place_m, burst_reach_m(spill), spill.seed());
        let id = EquipmentHitMark::NEIGHBOUR_BURST | u64::from(seed);
        for (entity, site, added) in &sites {
            strike.site(&mut queue, entity, site, added, (id, centre, reach, SHOCK * power), &|lo, hi| {
                share_at(centre, reach, lo, hi).is_some()
            });
            for (n, (.., lo, hi)) in (0u32..).zip(site_unit_rects(site, &registry, &specs, added)) {
                let Some(share) = share_at(centre, reach, lo, hi) else { continue };
                if hash01(seed, 300 + n) > PLATE_CHANCE * power * share.sqrt() {
                    continue;
                }
                let (middle, near) = ((lo + hi) * 0.5, centre.clamp(lo, hi));
                let at = near.lerp(middle, 0.3 + 0.5 * hash01(seed, 600 + n));
                let plate = (id ^ u64::from(n + 1), at, (hi - lo).min_element() * 0.3, PLATE);
                strike.site(&mut queue, entity, site, added, plate, &|l, h| (l, h) == (lo, hi));
            }
        }
    }
    let open: BTreeSet<_> = book.spills.iter().map(|s| key(s.incident)).collect();
    seen.retain(|k| open.contains(k));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::Escape;
    use crate::systems::fire::contents_spill::SpillFuel;

    fn spill(fuel: SpillFuel, amount: f32, cause: EscapeCause) -> ContentsSpill {
        let mut s = ContentsSpill::new(IncidentId { owner: 1, instance_generation: 1, sequence: 1 }, 1, IVec2::ZERO, fuel, amount);
        s.escape = Escape { cause, toward: Vec2::X, force: amount / (amount + 50.0) };
        s
    }

    #[test]
    fn light_fuel_a_full_tank_and_a_closed_shell_burst_harder() {
        let split = |fuel, amount| burst_power(&spill(fuel, amount, EscapeCause::Split));
        assert!(split(SpillFuel::Gasoline, 200.0) > 0.75);
        assert!(split(SpillFuel::Gasoline, 200.0) > 1.5 * split(SpillFuel::Diesel, 200.0));
        assert!(split(SpillFuel::Gasoline, 200.0) > split(SpillFuel::Gasoline, 40.0));
        assert!(split(SpillFuel::Gasoline, 200.0) > 2.0 * burst_power(&spill(SpillFuel::Gasoline, 200.0, EscapeCause::Struck)));
        assert!(split(SpillFuel::Solid, 200.0) < 0.05, "coal does not burst");
    }

    #[test]
    fn the_tank_itself_and_far_units_are_spared() {
        let reach = burst_reach_m(&spill(SpillFuel::Gasoline, 200.0, EscapeCause::Split));
        let unit = |x: f32| share_at(Vec2::ZERO, reach, Vec2::new(x, -4.0), Vec2::new(x + 8.0, 4.0));
        assert_eq!(unit(-4.0), None);
        assert!(unit(10.0).unwrap() > unit(20.0).unwrap());
        assert_eq!(unit(80.0), None);
    }
}
