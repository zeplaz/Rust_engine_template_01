//! Fire stations as order sites: a finished station is a site of its own and keeps four engines.
//! The engines are machines ([`MachineKind::FireEngine`]); `systems::fire::fire_department` sends them.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::model::{MachineKind, SiteId, VehicleMode};
use super::plugin::{owner_of, FactionSlot, LogisticsOrderSimRes, LogisticsOrderSite, LogisticsOrderSiteId};
use super::sim::LogisticsOrderCommand;
use super::snapshot::{SiteRole, METRES_PER_TILE};
use crate::economy::activation::BuildingDefinitionRef;
use crate::construction::driveway::nearest_road_points;
use crate::construction::CorridorNetwork;
use crate::strategic::{ConstructionSite, SiteConstructionPhase, SiteFootprint};
use crate::systems::sim_control::FixedSimSteps;

pub const FIRE_STATION_CATALOG_ID: &str = "fire_station_v1";
pub const ENGINES_PER_STATION: usize = 4;
/// Seconds until a lost engine is replaced.
const REPLACE_SECS: f32 = 600.0;
const DOOR_REACH_TILES: f32 = 2.0;

/// Seconds the station has been short of an engine.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FireStationShort(f32);

/// A finished fire station becomes a [`SiteRole::FireStation`], keeping the id it had while built.
pub fn tag_fire_stations_as_order_sites(
    mut commands: Commands,
    registry: Option<Res<crate::construction::BuildingDefinitionRegistry>>,
    sites: Query<(Entity, &ConstructionSite, &BuildingDefinitionRef, Option<&mut LogisticsOrderSite>)>,
    slots: Query<&FactionSlot>,
) {
    for (entity, site, def, existing) in sites {
        let id = registry.as_ref().map_or(def.catalog_id.as_str(), |r| r.process_catalog_id(&def.catalog_id));
        if id != FIRE_STATION_CATALOG_ID || site.phase != SiteConstructionPhase::Operational {
            continue;
        }
        let name = || format!("Fire station #{}", site.site_id);
        match existing {
            None => {
                let owner = owner_of(&slots, site.owner);
                let site = LogisticsOrderSite { name: name(), owner, role: SiteRole::FireStation, position_m: None };
                commands.entity(entity).insert((site, FireStationShort::default()));
            }
            Some(mut s) if s.role != SiteRole::FireStation => {
                (s.role, s.name) = (SiteRole::FireStation, name());
                commands.entity(entity).insert(FireStationShort::default());
            }
            Some(_) => {}
        }
    }
}

/// Engines drive off the road at the station's doors, not over the builders' yard beside it.
pub fn place_station_exits_system(
    network: Option<Res<CorridorNetwork>>,
    mut stations: Query<(&SiteFootprint, &mut LogisticsOrderSite), With<FireStationShort>>,
) {
    let Some(network) = network else { return };
    for (footprint, mut site) in &mut stations {
        let exit = station_exit_m(footprint, &network);
        if site.position_m != exit {
            site.position_m = exit;
        }
    }
}

/// The road (m) at the station, if one runs within [`DOOR_REACH_TILES`].
fn station_exit_m(footprint: &SiteFootprint, network: &CorridorNetwork) -> Option<[f32; 2]> {
    let lo = footprint.tiles.iter().copied().reduce(IVec2::min)?.as_vec2();
    let hi = footprint.tiles.iter().copied().reduce(IVec2::max)?.as_vec2() + Vec2::ONE;
    let (gap, at) = nearest_road_points(lo, hi, network).into_iter().next()?;
    (gap <= DOOR_REACH_TILES).then(|| (at * METRES_PER_TILE).to_array())
}

/// A new station gets its engines at once; one that lost an engine gets another after a while.
pub fn staff_fire_stations_system(
    steps: FixedSimSteps,
    mut res: ResMut<LogisticsOrderSimRes>,
    mut stations: Query<(&LogisticsOrderSiteId, &LogisticsOrderSite, &mut FireStationShort)>,
) {
    let Some((_, dt)) = steps.whole_steps() else { return };
    if stations.is_empty() {
        return;
    }
    let mut based: BTreeMap<SiteId, usize> = BTreeMap::new();
    for v in res.sim.vehicles.values() {
        if matches!(v.mode, VehicleMode::Machine { kind: MachineKind::FireEngine, .. }) {
            *based.entry(v.home).or_default() += 1;
        }
    }
    for (id, site, mut short) in &mut stations {
        let have = based.get(&id.0).copied().unwrap_or(0);
        if have >= ENGINES_PER_STATION {
            continue;
        }
        short.0 += dt;
        let due = if have == 0 { ENGINES_PER_STATION } else { usize::from(short.0 >= REPLACE_SECS) };
        for _ in 0..due {
            res.sim.apply(LogisticsOrderCommand::AddFireEngine { owner: site.owner, home: id.0 });
        }
        if due > 0 {
            short.0 = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_leave_from_the_road_at_the_doors_and_a_far_road_is_no_exit() {
        let footprint = SiteFootprint { tiles: vec![IVec2::new(44, 20), IVec2::new(46, 21)], layer: crate::strategic::LayerType::Surface };
        let road = |z: u32| {
            let mut network = CorridorNetwork::default();
            let kind = crate::construction::CorridorKind::Road { tier: crate::infrastructure::RoadTier::Paved, lanes: 2 };
            let at = |x| crate::strategic::BuildSiteTile { x, z };
            network.add_segment(kind, at(20), at(60));
            network
        };
        let exit = station_exit_m(&footprint, &road(22)).expect("a road at the doors");
        assert_eq!(exit[1], 22.5 * METRES_PER_TILE);
        assert!(exit[0] >= 44.0 * METRES_PER_TILE && exit[0] <= 47.0 * METRES_PER_TILE, "{exit:?}");
        assert_eq!(station_exit_m(&footprint, &road(30)), None);
        assert_eq!(station_exit_m(&footprint, &CorridorNetwork::default()), None);
    }
}
