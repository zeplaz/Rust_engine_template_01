//! Where a growth building may stand, and how often a district may start one.
//!
//! Every growth source (district shops, faction step, block lots, first buildings) passes through
//! [`GrowthLand::place`] on its way to the commit message, so no source can stack buildings.
//! Reads only: occupancy is written by the site commit alone.

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::ruin::{footprint_on_ruin, RuinBook};
use crate::construction::studio_entrance::{DoorApproachBook, StudioEntrances};
use crate::construction::{
    land_building_blocked_on_water, placement_tiles, resolve_site_access, CorridorNetwork,
};
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, PlacementWorldContext, SiteFootprint,
    TileOccupationBook, VoxelOccupationBook,
};
use crate::systems::sim_control::SimDayClock;
use crate::terrain::generation::WorldGenDenseTerrainCache;

use super::assign::district_for_tile;
use super::district::{DistrictBook, DistrictRecord};
use super::ids::DistrictId;

/// Buildings one district may start on its own per game day. Player approval is not limited.
pub const GROWTH_BUILDINGS_PER_DAY: f64 = 2.0;
/// How far from the wanted tile growth looks for free land.
pub const GROWTH_SEARCH_RADIUS_TILES: i32 = 24;
/// Label prefix of a block lot: it keeps its place on the street or is not built.
pub const GROWTH_LOT_LABEL: &str = "growth:lot:";

/// Game days since the run began, from the published clock.
#[must_use]
pub fn growth_days(clock: &SimDayClock) -> f64 {
    clock.day().saturating_sub(1) as f64 + clock.time_of_day()
}

/// When each district may next start a building by itself. Sole writer: the auto-build policy.
#[derive(Resource, Debug, Default, Clone)]
pub struct GrowthPace {
    next_day: HashMap<DistrictId, f64>,
}

impl GrowthPace {
    /// A district that never built is due. So is one whose next start lies further ahead than a
    /// full wait, which happens when an earlier save is loaded.
    #[must_use]
    pub fn due(&self, district: &DistrictId, now_days: f64) -> bool {
        self.next_day.get(district).is_none_or(|next| {
            now_days >= *next || *next - now_days > 1.0 / GROWTH_BUILDINGS_PER_DAY + 1e-6
        })
    }

    pub fn mark_started(&mut self, district: &DistrictId, now_days: f64) {
        self.next_day
            .insert(district.clone(), now_days + 1.0 / GROWTH_BUILDINGS_PER_DAY);
    }
}

/// Tiles around `centre`, nearest ring first, then top to bottom and left to right.
pub fn tiles_by_distance(centre: IVec2, radius: i32) -> impl Iterator<Item = IVec2> {
    (0..=radius.max(0)).flat_map(move |r| {
        (-r..=r).flat_map(move |dy| {
            let step = if dy.abs() == r || r == 0 { 1 } else { 2 * r };
            (-r..=r)
                .step_by(step as usize)
                .map(move |dx| centre + IVec2::new(dx, dy))
        })
    })
}

/// Land growth may not use, gathered once per batch.
#[derive(Default)]
pub struct TakenLand {
    tiles: HashSet<IVec2>,
}

/// Read-only view of the land for growth placement (one domain: can a building stand here).
#[derive(SystemParam)]
pub struct GrowthLand<'w, 's> {
    districts: Option<Res<'w, DistrictBook>>,
    occupation: Option<Res<'w, TileOccupationBook>>,
    voxel: Option<Res<'w, VoxelOccupationBook>>,
    doors: Option<Res<'w, DoorApproachBook>>,
    entrances: Option<Res<'w, StudioEntrances>>,
    ruins: Option<Res<'w, RuinBook>>,
    corridors: Option<Res<'w, CorridorNetwork>>,
    dense: Option<Res<'w, WorldGenDenseTerrainCache>>,
    water: crate::systems::water::WaterTileProbe<'w>,
    sites: Query<'w, 's, &'static SiteFootprint>,
}

impl GrowthLand<'_, '_> {
    /// Buildings (including ones without occupancy from older worlds) and roads.
    #[must_use]
    pub fn taken(&self) -> TakenLand {
        let mut tiles: HashSet<IVec2> = self
            .sites
            .iter()
            .flat_map(|site| site.tiles.iter().copied())
            .collect();
        if let Some(network) = self.corridors.as_deref() {
            tiles.extend(crate::construction::site_staging::road_tiles(network));
        }
        TakenLand { tiles }
    }

    /// `event` on the nearest free land to its origin, inside the same district, or `None`.
    /// The land is added to `taken` so the next building of the batch cannot use it.
    /// `fixed` keeps the exact origin.
    #[must_use]
    pub fn place(
        &self,
        event: CommitConstructionSiteEvent,
        fixed: bool,
        taken: &mut TakenLand,
    ) -> Option<CommitConstructionSiteEvent> {
        let wanted = IVec2::new(event.origin.x as i32, event.origin.z as i32);
        let district = self.districts.as_deref().and_then(|book| {
            district_for_tile(book, wanted).and_then(|id| book.districts.get(&id))
        });
        let radius = if fixed { 0 } else { GROWTH_SEARCH_RADIUS_TILES };
        for origin in tiles_by_distance(wanted, radius) {
            if origin.x < 0 || origin.y < 0 {
                continue;
            }
            let candidate = moved_to(&event, origin);
            let tiles = placement_tiles(
                candidate.origin,
                candidate.footprint,
                candidate.placement.as_ref(),
            );
            if self.fits(&candidate, &tiles, district, taken) {
                taken.tiles.extend(tiles);
                return Some(candidate);
            }
        }
        None
    }

    /// The same questions the site commit asks, so a placed building is not refused later.
    fn fits(
        &self,
        event: &CommitConstructionSiteEvent,
        tiles: &[IVec2],
        district: Option<&DistrictRecord>,
        taken: &TakenLand,
    ) -> bool {
        if tiles.is_empty()
            || tiles.iter().any(|tile| taken.tiles.contains(tile))
            || district.is_some_and(|d| tiles.iter().any(|tile| !d.contains_tile(*tile)))
        {
            return false;
        }
        let weights: Vec<(IVec2, f32)> = tiles.iter().map(|tile| (*tile, 1.0)).collect();
        if self.voxel.as_deref().is_some_and(|book| !book.can_apply_weights(&weights))
            || self.occupation.as_deref().is_some_and(|book| !book.can_apply(&weights))
            || self.ruins.as_deref().is_some_and(|book| footprint_on_ruin(book, tiles))
        {
            return false;
        }
        let catalog = event.catalog_id.as_deref();
        if self.water.available()
            && land_building_blocked_on_water(catalog, tiles, |x, z| self.water.is_water(x, z))
        {
            return false;
        }
        let (turns, mirror) = event
            .placement
            .as_ref()
            .map_or((0, false), |p| (p.rotation_quarter_turns, p.mirror_x));
        let Ok(access) = resolve_site_access(
            self.entrances.as_deref(),
            catalog,
            event.origin,
            event.footprint,
            turns,
            mirror,
            tiles,
        ) else {
            return false;
        };
        if access
            .conflict(
                tiles,
                event.site_id.0,
                self.doors.as_deref(),
                self.occupation.as_deref(),
                self.corridors.as_deref(),
            )
            .is_some()
        {
            return false;
        }
        PlacementWorldContext::with_world(self.dense.as_deref(), self.corridors.as_deref())
            .with_authored_access(
                access.entrances.as_ref().and_then(|site| site.authored_access()),
            )
            .evaluate_placement(event.origin, event.footprint, None, event.placement.as_ref())
            .allows_commit
    }
}

fn moved_to(event: &CommitConstructionSiteEvent, origin: IVec2) -> CommitConstructionSiteEvent {
    let mut moved = event.clone();
    let shift = origin - IVec2::new(event.origin.x as i32, event.origin.z as i32);
    moved.origin = BuildSiteTile { x: origin.x as u32, z: origin.y as u32 };
    if let Some(placement) = moved.placement.as_mut() {
        placement.origin = moved.origin;
        for (tile, _) in &mut placement.weights {
            *tile += shift;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_visits_every_tile_once_nearest_first() {
        let centre = IVec2::new(5, 7);
        let tiles: Vec<IVec2> = tiles_by_distance(centre, 3).collect();
        assert_eq!(tiles[0], centre);
        assert_eq!(tiles.len(), 49);
        assert_eq!(tiles.iter().collect::<HashSet<_>>().len(), 49);
        let rings: Vec<i32> = tiles.iter().map(|t| (*t - centre).abs().max_element()).collect();
        assert!(rings.is_sorted());
    }

    #[test]
    fn pace_waits_between_buildings_and_recovers_after_loading_an_earlier_save() {
        let (a, b) = (DistrictId("a".into()), DistrictId("b".into()));
        let mut pace = GrowthPace::default();
        assert!(pace.due(&a, 9.0));
        pace.mark_started(&a, 9.0);
        assert!(!pace.due(&a, 9.0));
        assert!(!pace.due(&a, 9.49));
        assert!(pace.due(&a, 9.5));
        assert!(pace.due(&b, 9.0), "districts pace separately");
        assert!(pace.due(&a, 2.0), "an earlier save must not freeze the town");
    }
}
