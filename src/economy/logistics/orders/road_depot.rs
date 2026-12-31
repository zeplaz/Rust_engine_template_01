//! Road depots: a garage hall with its own paved yard in front. Lines being built in reach unload
//! there instead of at a small yard of their own ([`yard_slots`](crate::construction::corridor_works::yard_slots)),
//! and it is a depot like any other: it keeps stock, trucks and road machines.

use bevy::prelude::*;

use super::fire_station::{plot, HallKind, StationHall};
use super::plugin::{owner_of, FactionSlot, LogisticsOrderSite};
use super::snapshot::{SiteRole, METRES_PER_TILE};
use crate::construction::corridor_works::yard_slots::RoadDepot;
use crate::construction::driveway::nearest_road_points;
use crate::construction::site_staging::{DepotYard, YardTier};
use crate::construction::CorridorNetwork;
use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};

pub const ROAD_DEPOT_CATALOG_ID: &str = "road_depot_v1";
/// Loaders that belong to the depot and always help to unload there.
pub const DEPOT_LOADERS: usize = 2;

/// Turns the hall's back away from the nearest road, from the plan on. A finished depot stays as it
/// was built.
pub fn lay_out_road_depots_system(
    mut commands: Commands,
    network: Option<Res<CorridorNetwork>>,
    depots: Query<(Entity, &PlannedSite, &ConstructionSite, &SiteFootprint, Option<&StationHall>)>,
) {
    for (entity, planned, site, footprint, old) in &depots {
        if planned.catalog_id.as_deref() != Some(ROAD_DEPOT_CATALOG_ID) || (old.is_some() && site.phase.is_built()) {
            continue;
        }
        let Some((lo, hi)) = plot(footprint) else { continue };
        let road = network.as_deref().and_then(|n| nearest_road_points(lo, hi, n).into_iter().next());
        let hall = StationHall::laid_out(lo, hi, road.map(|(_, at)| at), HallKind::RoadDepot);
        if old != Some(&hall) {
            commands.entity(entity).try_insert(hall);
        }
    }
}

/// The open part of the plot.
fn yard_tiles(footprint: &SiteFootprint, hall: &StationHall) -> Vec<IVec2> {
    footprint.tiles.iter().copied().filter(|t| !hall.contains(t.as_vec2() + 0.5)).collect()
}

/// A finished road depot becomes a depot with a paved yard, keeping the id it had while built. One
/// that is knocked out serves no lines until it stands again.
#[allow(clippy::type_complexity)]
pub fn tag_road_depots_as_order_sites(
    mut commands: Commands,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    sites: Query<(
        Entity,
        &ConstructionSite,
        &BuildingDefinitionRef,
        &SiteFootprint,
        &StationHall,
        Option<&mut LogisticsOrderSite>,
        Option<&RoadDepot>,
    )>,
    slots: Query<&FactionSlot>,
) {
    for (entity, site, def, footprint, hall, existing, serving) in sites {
        let id = registry.as_ref().map_or(def.catalog_id.as_str(), |r| r.process_catalog_id(&def.catalog_id));
        if id != ROAD_DEPOT_CATALOG_ID {
            continue;
        }
        if !matches!(site.phase, SiteConstructionPhase::Operational | SiteConstructionPhase::Offline) {
            if serving.is_some() {
                commands.entity(entity).remove::<RoadDepot>();
            }
            continue;
        }
        if serving.is_some() {
            continue;
        }
        let Some(yard) = DepotYard::over(&yard_tiles(footprint, hall)) else { continue };
        let at = yard.lo.midpoint(yard.hi);
        let row = LogisticsOrderSite {
            name: format!("Road depot #{}", site.site_id),
            owner: owner_of(&slots, site.owner),
            role: SiteRole::Depot,
            position_m: Some((at * METRES_PER_TILE).to_array()),
        };
        match existing {
            Some(mut s) => (s.role, s.name, s.position_m) = (row.role, row.name, row.position_m),
            None => _ = commands.entity(entity).insert(row),
        }
        commands.entity(entity).insert((RoadDepot { at }, yard, YardTier::Paved));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_yard_lies_between_the_hall_and_the_road() {
        let (lo, hi) = (Vec2::new(10.0, 20.0), Vec2::new(15.0, 24.0));
        let tiles = (20..24).flat_map(|z| (10..15).map(move |x| IVec2::new(x, z))).collect();
        let footprint = SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface };
        for road in [Vec2::new(12.0, 18.5), Vec2::new(12.0, 25.5), Vec2::new(8.5, 22.0), Vec2::new(16.5, 22.0)] {
            let hall = StationHall::laid_out(lo, hi, Some(road), HallKind::RoadDepot);
            let yard = DepotYard::over(&yard_tiles(&footprint, &hall)).expect("a yard");
            let deep = (hall.max - hall.min).dot(hall.out.abs());
            assert_eq!(deep, 1.0, "{hall:?}");
            assert!(yard.capacity() >= 20, "{} bays", yard.capacity());
            assert!(yard.bays.iter().all(|b| !hall.contains(*b)));
            assert_eq!(footprint.tiles.iter().filter(|t| hall.stands_on(**t)).count() + yard_tiles(&footprint, &hall).len(), 20);
            let (hall_mid, yard_mid) = (hall.min.midpoint(hall.max), yard.lo.midpoint(yard.hi));
            assert!(yard_mid.distance(road) < hall_mid.distance(road));
        }
    }
}
