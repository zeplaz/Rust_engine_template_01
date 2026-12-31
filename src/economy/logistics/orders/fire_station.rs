//! Fire stations as order sites: a finished station is a site of its own and keeps four engines.
//! The engines are machines ([`MachineKind::FireEngine`]); `systems::fire::fire_department` sends them.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::model::{MachineKind, SiteId, VehicleMode};
use super::road_depot::DepotSize;
use super::plugin::{owner_of, FactionSlot, LogisticsOrderSimRes, LogisticsOrderSite, LogisticsOrderSiteId};
use super::sim::LogisticsOrderCommand;
use super::snapshot::{SiteRole, METRES_PER_TILE};
use crate::economy::activation::BuildingDefinitionRef;
use crate::construction::driveway::nearest_road_points;
use crate::construction::CorridorNetwork;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};
use crate::systems::sim_control::FixedSimSteps;

pub const FIRE_STATION_CATALOG_ID: &str = "fire_station_v1";
pub const ENGINES_PER_STATION: usize = 4;
/// Seconds until a lost engine is replaced.
const REPLACE_SECS: f32 = 600.0;
const DOOR_REACH_TILES: f32 = 2.0;

/// Paving kept clear in front of the hall, inside the plot (tiles): an engine stands on it off the road.
pub(crate) const APRON: f32 = 0.625;
/// Width of one door and the pier beside it (m).
const DOOR_BAY_M: f32 = 6.0;
/// How far behind the hall's front an engine's middle stands, first and second row (tiles).
const BAY_ROWS: [f32; 2] = [0.42, 1.04];

/// Buildings the engine draws itself, on part of their plot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HallKind {
    #[default]
    FireStation,
    RoadDepot,
}

/// Such a building with everything its shape depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HallModel {
    FireStation,
    RoadDepot(DepotSize),
}

impl HallModel {
    #[must_use]
    pub const fn kind(self) -> HallKind {
        match self {
            Self::FireStation => HallKind::FireStation,
            Self::RoadDepot(_) => HallKind::RoadDepot,
        }
    }
}

/// A road depot of unknown size counts as a large one.
impl From<HallKind> for HallModel {
    fn from(kind: HallKind) -> Self {
        match kind {
            HallKind::FireStation => Self::FireStation,
            HallKind::RoadDepot => Self::RoadDepot(DepotSize::Large),
        }
    }
}

impl HallKind {
    /// The building the engine draws for this plan, if it draws one.
    #[must_use]
    pub fn of(planned: &PlannedSite) -> Option<HallModel> {
        let id = planned.catalog_id.as_deref()?;
        if id == FIRE_STATION_CATALOG_ID {
            return Some(HallModel::FireStation);
        }
        DepotSize::of_catalog(id).map(HallModel::RoadDepot)
    }
}

/// The building on its plot (tile units) and the way its doors face.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct StationHall {
    pub kind: HallKind,
    /// Size of a road depot; a fire station does not use it.
    pub size: DepotSize,
    pub min: Vec2,
    pub max: Vec2,
    pub out: Vec2,
    /// Open ground of the plot in front of the doors (tiles).
    pub apron: f32,
}

impl StationHall {
    /// A fire station on the plot `lo..hi`.
    #[must_use]
    pub fn on_plot(lo: Vec2, hi: Vec2, road: Option<Vec2>) -> Self {
        Self::laid_out(lo, hi, road, HallModel::FireStation)
    }

    /// On the plot `lo..hi`: the doors face `road`, or a long side where there is none.
    #[must_use]
    pub fn laid_out(lo: Vec2, hi: Vec2, road: Option<Vec2>, model: HallModel) -> Self {
        let size = hi - lo;
        let to_road = road.map_or(Vec2::ZERO, |r| r - r.clamp(lo, hi));
        let out = if to_road == Vec2::ZERO {
            if size.x >= size.y { Vec2::NEG_Y } else { Vec2::X }
        } else if to_road.x.abs() > to_road.y.abs() {
            Vec2::new(to_road.x.signum(), 0.0)
        } else {
            Vec2::new(0.0, to_road.y.signum())
        };
        let (depot, apron) = match model {
            HallModel::FireStation => (DepotSize::default(), APRON),
            HallModel::RoadDepot(depot) => (depot, (size.dot(out.abs()) - depot.hall_depth()).max(1.0)),
        };
        let (min, max) = (lo - out.min(Vec2::ZERO) * apron, hi - out.max(Vec2::ZERO) * apron);
        let mut hall = Self { kind: model.kind(), size: depot, min, max, out, apron };
        if hall.kind == HallKind::RoadDepot && depot.hall_share() < 1.0 {
            // It keeps to the left end of the front.
            let (left, right) = (hall.front_left(), hall.right());
            let far = left + right * ((max - min).dot(right.abs()) * depot.hall_share()) - out * (max - min).dot(out.abs());
            (hall.min, hall.max) = (left.min(far), left.max(far));
        }
        hall
    }

    #[must_use]
    pub const fn model(&self) -> HallModel {
        match self.kind {
            HallKind::FireStation => HallModel::FireStation,
            HallKind::RoadDepot => HallModel::RoadDepot(self.size),
        }
    }

    /// Along the front, to the right as seen from outside.
    #[must_use]
    pub fn right(&self) -> Vec2 {
        Vec2::new(-self.out.y, self.out.x)
    }

    /// Left end of the front as seen from outside.
    #[must_use]
    pub fn front_left(&self) -> Vec2 {
        let to = self.out - self.right();
        Vec2::new(if to.x > 0.0 { self.max.x } else { self.min.x }, if to.y > 0.0 { self.max.y } else { self.min.y })
    }

    /// Length of the front (m) and its parts: a closed one at each end, a door in every other.
    #[must_use]
    pub fn front(&self) -> (f32, usize) {
        let len_m = (self.max - self.min).dot(self.right().abs()) * METRES_PER_TILE;
        (len_m, (len_m / DOOR_BAY_M).round().max(3.0) as usize)
    }

    /// Middle of each door on the front line.
    #[must_use]
    pub fn doors(&self) -> Vec<Vec2> {
        let (len_m, parts) = self.front();
        let step = len_m / parts as f32 / METRES_PER_TILE;
        (1..parts - 1).map(|k| self.front_left() + self.right() * (step * (k as f32 + 0.5))).collect()
    }

    /// Whether `p` is on the ground engines cross between the doors and the road.
    #[must_use]
    pub fn in_drive(&self, p: Vec2) -> bool {
        let to = p - self.front_left();
        let wide = (self.max - self.min).dot(self.right().abs());
        (0.0..=wide).contains(&to.dot(self.right())) && (0.0..=self.apron + DOOR_REACH_TILES).contains(&to.dot(self.out))
    }

    /// Whether part of the building stands on this tile.
    #[must_use]
    pub fn stands_on(&self, tile: IVec2) -> bool {
        let lo = tile.as_vec2();
        lo.cmplt(self.max).all() && (lo + 1.0).cmpgt(self.min).all()
    }

    #[must_use]
    pub fn contains(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }
}

/// Where a station's engines stand, and the road their doors open to. Tile units.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct StationBays {
    pub hall: StationHall,
    /// Engine places, one row behind the doors and then the next.
    pub bays: Vec<Vec2>,
    pub road: Option<Vec2>,
}

impl StationBays {
    #[must_use]
    pub fn on_plot(lo: Vec2, hi: Vec2, road: Option<Vec2>) -> Self {
        let hall = StationHall::on_plot(lo, hi, road);
        let doors = hall.doors();
        let bays = BAY_ROWS.iter().flat_map(|back| doors.iter().map(move |d| *d - hall.out * *back)).collect();
        Self { hall, bays, road }
    }

    /// The way from the engine place `bay` to the road: its door, the apron, the road.
    #[must_use]
    pub fn way_out(&self, bay: Vec2) -> Vec<Vec2> {
        let out = self.hall.out;
        let door = bay + out * (self.hall.front_left() - bay).dot(out);
        let mut way = vec![door, door + out * APRON];
        way.extend(self.road);
        way
    }

    /// Plot tiles with paving on them.
    pub fn paved_tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        let (left, right) = (self.hall.front_left(), self.hall.right());
        let wide = (self.hall.max - self.hall.min).dot(right.abs()).round() as i32;
        (0..wide).map(move |k| (left + right * (k as f32 + 0.5) + self.hall.out * (APRON * 0.5)).floor().as_ivec2())
    }
}

/// Lays out every fire station on its plot, from the plan on: which way it faces and where its engines stand.
pub fn lay_out_fire_stations_system(
    mut commands: Commands,
    network: Option<Res<CorridorNetwork>>,
    stations: Query<(Entity, &PlannedSite, &SiteFootprint, Option<&StationBays>)>,
) {
    for (entity, planned, footprint, old) in &stations {
        if planned.catalog_id.as_deref() != Some(FIRE_STATION_CATALOG_ID) {
            continue;
        }
        let Some((lo, hi)) = plot(footprint) else { continue };
        let road = network.as_deref().and_then(|n| station_exit_m(footprint, n));
        let bays = StationBays::on_plot(lo, hi, road.map(|r| Vec2::from(r) / METRES_PER_TILE));
        if old != Some(&bays) {
            commands.entity(entity).try_insert((bays.hall, bays));
        }
    }
}

pub(super) fn plot(footprint: &SiteFootprint) -> Option<(Vec2, Vec2)> {
    let lo = footprint.tiles.iter().copied().reduce(IVec2::min)?.as_vec2();
    Some((lo, footprint.tiles.iter().copied().reduce(IVec2::max)?.as_vec2() + Vec2::ONE))
}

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
    mut stations: Query<(&StationBays, &mut LogisticsOrderSite), With<FireStationShort>>,
) {
    for (bays, mut site) in &mut stations {
        let exit = bays.road.map(|r| (r * METRES_PER_TILE).to_array());
        if site.position_m != exit {
            site.position_m = exit;
        }
    }
}

/// The road (m) at the station, if one runs within [`DOOR_REACH_TILES`].
fn station_exit_m(footprint: &SiteFootprint, network: &CorridorNetwork) -> Option<[f32; 2]> {
    let (lo, hi) = plot(footprint)?;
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

    #[test]
    fn doors_face_the_road_with_paving_and_a_place_for_every_engine_behind_them() {
        let (lo, hi) = (Vec2::new(10.0, 20.0), Vec2::new(13.0, 22.0));
        for (road, out) in [
            (Vec2::new(11.5, 19.5), Vec2::NEG_Y),
            (Vec2::new(11.5, 22.5), Vec2::Y),
            (Vec2::new(9.5, 21.0), Vec2::NEG_X),
            (Vec2::new(13.5, 21.0), Vec2::X),
        ] {
            let station = StationBays::on_plot(lo, hi, Some(road));
            let hall = station.hall;
            assert_eq!(hall.out, out);
            assert!(station.bays.len() >= ENGINES_PER_STATION);
            for bay in &station.bays {
                assert!(hall.contains(*bay), "{bay} in {hall:?}");
                let way = station.way_out(*bay);
                assert!((way[0] - *bay).perp_dot(out).abs() < 1e-4, "straight out of its door");
                assert!((way[1] - way[0]).dot(out) > 0.5 && way[2] == road);
            }
            assert!(station.paved_tiles().all(|t| t.as_vec2().cmpge(lo).all() && t.as_vec2().cmplt(hi).all()));
        }
    }
}
