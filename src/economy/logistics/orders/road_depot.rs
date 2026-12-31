//! Road depots in four sizes ([`DepotSize`]): a building with its own yard in front, or
//! for the smallest only the yard. Roads being built
//! in reach get their material from there, and it is a depot like any other: it keeps stock, trucks
//! and road machines.

use bevy::prelude::*;

use super::fire_station::{plot, HallModel, StationHall};
use super::plugin::{owner_of, FactionSlot, LogisticsOrderSite};
use super::snapshot::{SiteRole, METRES_PER_TILE};
use crate::construction::corridor_works::yard_slots::RoadDepot;
use crate::construction::driveway::nearest_road_points;
use crate::construction::site_staging::{DepotYard, YardTier};
use crate::construction::CorridorNetwork;
use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};

/// Size of a road depot, smallest first.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DepotSize {
    /// Graded ground between marker posts, without a building.
    Yard,
    /// A container office on a gravel lot.
    Small,
    /// A workshop with a paved yard.
    Medium,
    /// The garage hall with silos.
    #[default]
    Large,
}

impl DepotSize {
    pub const ALL: [Self; 4] = [Self::Yard, Self::Small, Self::Medium, Self::Large];

    #[must_use]
    pub fn of_catalog(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.catalog_id() == id)
    }

    #[must_use]
    pub const fn catalog_id(self) -> &'static str {
        match self {
            Self::Yard => "road_depot_yard_v1",
            Self::Small => "road_depot_small_v1",
            Self::Medium => "road_depot_medium_v1",
            Self::Large => "road_depot_v1",
        }
    }

    /// Loaders that belong to the depot and always help there.
    #[must_use]
    pub const fn loaders(self) -> usize {
        match self {
            Self::Yard | Self::Small => 0,
            Self::Medium => 1,
            Self::Large => 2,
        }
    }

    /// Surface of its yard as built.
    #[must_use]
    pub const fn tier(self) -> YardTier {
        match self {
            Self::Yard | Self::Small => YardTier::Gravel,
            Self::Medium | Self::Large => YardTier::Paved,
        }
    }

    /// Search radius until the player sets another (km).
    #[must_use]
    pub const fn search_km(self) -> f32 {
        match self {
            Self::Yard => 0.5,
            Self::Small => 0.75,
            Self::Medium => 1.5,
            Self::Large => 3.0,
        }
    }

    /// Longest road it builds (m); a depot with a limit builds no bridges either.
    #[must_use]
    pub const fn longest_road_m(self) -> Option<f32> {
        match self {
            Self::Yard => Some(400.0),
            Self::Small | Self::Medium | Self::Large => None,
        }
    }

    /// Most bays its yard has as built; a road machine takes two.
    const fn most_bays(self) -> usize {
        match self {
            Self::Yard => 3,
            Self::Small | Self::Medium | Self::Large => usize::MAX,
        }
    }

    /// Depth of the building at the back of the plot (tiles). The yard starts at the next whole tile.
    /// Of the smallest depot only the post of its sign stands there, and all the plot is yard.
    #[must_use]
    pub const fn hall_depth(self) -> f32 {
        match self {
            Self::Yard => 0.02,
            Self::Small => 0.35,
            Self::Medium | Self::Large => 1.0,
        }
    }

    /// Share of the plot's front the building takes; material lies on the rest.
    #[must_use]
    pub const fn hall_share(self) -> f32 {
        match self {
            Self::Yard => 0.01,
            Self::Small => 0.55,
            Self::Medium => 0.75,
            Self::Large => 1.0,
        }
    }

    /// The next size up, if there is one.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Yard => Some(Self::Small),
            Self::Small => Some(Self::Medium),
            Self::Medium => Some(Self::Large),
            Self::Large => None,
        }
    }

    /// Plot of this size (tiles).
    #[must_use]
    pub const fn plot(self) -> IVec2 {
        match self {
            Self::Yard => IVec2::new(2, 2),
            Self::Small => IVec2::new(3, 2),
            Self::Medium => IVec2::new(4, 3),
            Self::Large => IVec2::new(5, 4),
        }
    }

    /// Whether a site of this name is a road depot.
    #[must_use]
    pub fn names(site: &str) -> bool {
        Self::ALL.iter().any(|size| site.strip_prefix(size.site_name()).is_some_and(|rest| rest.starts_with(" #")))
    }

    /// Start of the site's name. The two larger ones share it: saves find a depot by its name.
    const fn site_name(self) -> &'static str {
        match self {
            Self::Yard => "Works yard",
            Self::Small => "Roadside depot",
            Self::Medium | Self::Large => "Road depot",
        }
    }
}

/// Turns the hall's back away from the nearest road, from the plan on. A finished depot stays as it
/// was built.
pub fn lay_out_road_depots_system(
    mut commands: Commands,
    network: Option<Res<CorridorNetwork>>,
    depots: Query<(Entity, &PlannedSite, &ConstructionSite, &SiteFootprint, Option<&StationHall>)>,
) {
    for (entity, planned, site, footprint, old) in &depots {
        let Some(size) = planned.catalog_id.as_deref().and_then(DepotSize::of_catalog) else { continue };
        if old.is_some_and(|h| h.size == size) && site.phase.is_built() {
            continue;
        }
        let Some((lo, hi)) = plot(footprint) else { continue };
        let road = network.as_deref().and_then(|n| nearest_road_points(lo, hi, n).into_iter().next());
        let hall = StationHall::laid_out(lo, hi, road.map(|(_, at)| at), HallModel::RoadDepot(size));
        if old != Some(&hall) {
            commands.entity(entity).try_insert(hall);
        }
    }
}

/// The plot's tiles that lie in front of the building.
fn yard_tiles(footprint: &SiteFootprint, hall: &StationHall) -> Vec<IVec2> {
    let front = hall.front_left();
    footprint.tiles.iter().copied().filter(|t| (t.as_vec2() + 0.5 - front).dot(hall.out) > 0.45).collect()
}

/// The yard as built. Where the size allows fewer bays than fit, those in the middle stay.
fn yard_of(footprint: &SiteFootprint, hall: &StationHall) -> Option<DepotYard> {
    let mut yard = DepotYard::over(&yard_tiles(footprint, hall))?;
    let most = hall.size.most_bays();
    let spare = yard.bays.len().saturating_sub(most);
    yard.bays.drain(..spare / 2);
    yard.bays.truncate(most);
    Some(yard)
}

/// A finished road depot becomes a depot with a yard of its size, keeping the id it had while built. One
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
        Option<&YardTier>,
        Option<&DepotSize>,
    )>,
    slots: Query<&FactionSlot>,
) {
    for (entity, site, def, footprint, hall, existing, serving, tier, tagged) in sites {
        let id = registry.as_ref().map_or(def.catalog_id.as_str(), |r| r.process_catalog_id(&def.catalog_id));
        let Some(size) = DepotSize::of_catalog(id) else { continue };
        if !matches!(site.phase, SiteConstructionPhase::Operational | SiteConstructionPhase::Offline) {
            if serving.is_some() {
                commands.entity(entity).remove::<(RoadDepot, DepotSize)>();
            }
            continue;
        }
        if serving.is_some() && tagged == Some(&size) {
            continue;
        }
        let Some(yard) = yard_of(footprint, hall) else { continue };
        let at = yard.lo.midpoint(yard.hi);
        let row = LogisticsOrderSite {
            name: format!("{} #{}", size.site_name(), site.site_id),
            owner: owner_of(&slots, site.owner),
            role: SiteRole::Depot,
            position_m: Some((at * METRES_PER_TILE).to_array()),
        };
        match existing {
            Some(mut s) => (s.role, s.name, s.position_m) = (row.role, row.name, row.position_m),
            None => _ = commands.entity(entity).insert(row),
        }
        // Paving the player added stays through repairs.
        let tier = tier.copied().unwrap_or_default().max(size.tier());
        commands.entity(entity).insert((RoadDepot { at }, size, yard, tier));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_has_a_yard_in_front_of_its_building() {
        let lo = Vec2::new(10.0, 20.0);
        for (size, plot, bays) in [
            (DepotSize::Yard, IVec2::new(2, 2), 2),
            (DepotSize::Small, IVec2::new(3, 2), 4),
            (DepotSize::Medium, IVec2::new(4, 3), 10),
            (DepotSize::Large, IVec2::new(5, 4), 20),
        ] {
            let hi = lo + plot.as_vec2();
            let tiles = (0..plot.y).flat_map(|z| (0..plot.x).map(move |x| IVec2::new(10 + x, 20 + z))).collect();
            let footprint = SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface };
            let mid = lo.midpoint(hi);
            for (road, out) in [
                (Vec2::new(mid.x, lo.y - 1.5), Vec2::NEG_Y),
                (Vec2::new(mid.x, hi.y + 1.5), Vec2::Y),
                (Vec2::new(lo.x - 1.5, mid.y), Vec2::NEG_X),
                (Vec2::new(hi.x + 1.5, mid.y), Vec2::X),
            ] {
                let hall = StationHall::laid_out(lo, hi, Some(road), HallModel::RoadDepot(size));
                assert_eq!((hall.out, hall.size), (out, size));
                assert!(hall.min.cmpge(lo - 1e-4).all() && hall.max.cmple(hi + 1e-4).all(), "{hall:?}");
                assert!(hall.min.cmplt(hall.max).all(), "{hall:?}");
                let yard = yard_of(&footprint, &hall).expect("a yard");
                assert!(yard.capacity() >= bays, "{size:?} {out}: {} bays", yard.capacity());
                assert!(yard.bays.iter().all(|b| !hall.contains(*b)));
                assert!(yard.capacity() <= size.most_bays());
                // Only the post of a sign may stand on the edge of a yard.
                let on_yard = yard_tiles(&footprint, &hall).iter().any(|t| hall.stands_on(*t));
                assert_eq!(on_yard, size == DepotSize::Yard);
                let (hall_mid, yard_mid) = (hall.min.midpoint(hall.max), yard.lo.midpoint(yard.hi));
                assert!((yard_mid - hall_mid).dot(out) > 0.0);
            }
        }
    }

    #[test]
    fn the_catalogue_has_a_plot_for_every_size_and_larger_ones_cost_more() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let reg = crate::construction::building_definitions::load_building_definitions(
            &root.join("assets/configs/buildings"),
            std::path::Path::new("__no_studio_packages__"),
        );
        let rows = DepotSize::ALL.map(|size| reg.get(size.catalog_id()).expect("in the catalogue"));
        let plots = rows.map(|d| (d.footprint.width, d.footprint.depth));
        assert_eq!(plots, [(2, 2), (3, 2), (4, 3), (5, 4)]);
        assert!(rows.windows(2).all(|d| d[0].construction_cost < d[1].construction_cost));
        let no_material = |d: &crate::construction::building_definitions::BuildingDefinition| d.construction_materials == Some(Default::default());
        assert_eq!(rows.map(no_material), [true, false, false, false], "graded ground is free");
        let works = crate::strategic::SiteArchetype::Factory;
        assert!(rows.iter().all(|d| d.site_archetype == works), "a small yard is no house");
    }

    #[test]
    fn a_demolished_depot_leaves_its_stock_to_the_nearest_of_its_side() {
        use crate::economy::logistics::orders::{CargoKind, LogisticsOrderCommand, LogisticsOrderSimRes, LogisticsOrderSiteId, LogisticsOrdersPlugin, OwnerId};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_resource::<crate::terrain::generation::world_generator_enhanced::WorldGenParams>()
            .add_plugins(crate::systems::terrain::MaterialUnificationPlugin)
            .add_plugins(LogisticsOrdersPlugin);
        let mut depot = |name: &str, owner: OwnerId, x: f32| {
            let row = LogisticsOrderSite { name: name.into(), owner, role: SiteRole::Depot, position_m: Some([x, 0.0]) };
            app.world_mut().spawn(row).id()
        };
        let gone = depot(&format!("{} #4", DepotSize::Small.site_name()), OwnerId::PLAYER, 0.0);
        let [far, near, _] = [("HQ", OwnerId::PLAYER, 900.0), ("HQ 2", OwnerId::PLAYER, 300.0), ("HQ 3", OwnerId(1), 100.0)].map(|(n, o, x)| depot(n, o, x));
        app.update();
        let id = |app: &App, e| app.world().get::<LogisticsOrderSiteId>(e).expect("registered").0;
        let (from, near, far) = (id(&app, gone), id(&app, near), id(&app, far));
        let gravel = CargoKind::new("Gravel");
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.apply(LogisticsOrderCommand::AddStock { site: from, cargo: gravel.clone(), amount: 70 });
        app.world_mut().despawn(gone);
        app.update();
        let mut res = app.world_mut().resource_mut::<LogisticsOrderSimRes>();
        let mut held = |site| res.sim.stock.entry_mut(site, &gravel).on_hand;
        assert_eq!((held(near), held(far)), (70, 0));
    }
}
