//! Extend a road depot in place to the next size.
//!
//! The card asks ([`DepotGrowQueue`]). [`plan_depot_grow_system`] checks the ground on the same terms
//! as a truck yard and orders the works from the site upgrade funnel, which bills the price
//! difference, hauls it in and takes building time. [`execute_depot_grow_system`] then lays the
//! larger plot on the same site, so stock, trucks, jobs and the radius the player set stay.

use std::collections::HashSet;

use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::corridor_works::yard_slots::RoadDepot;
use super::corridor_works::CorridorWorksBook;
use super::site_staging::{bill_text, LotGround};
use super::site_upgrade::{
    powerhouse_bill, SiteUpgradeBook, SiteUpgradeKind, SiteUpgradeQueue, SiteUpgradeRequest,
};
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::economy::logistics::orders::fire_station::StationHall;
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId};
use crate::strategic::{
    BuildSiteTile, ConstructionSite, FootprintTiles, PlannedSite, SiteConstructionPhase, SiteFootprint, SiteId,
    SiteWeightedFootprint, TileOccupationBook, VoxelOccupationBook, VoxelOccupationConfig,
};

/// Frames between two looks at the ground round the depot on the card.
const OFFER_CHECK_FRAMES: u32 = 30;

/// What the card says about extending the depot it shows.
#[derive(Clone, Debug, PartialEq)]
pub enum GrowOffer {
    /// There is ground: the next size and its bill.
    Ready { to: DepotSize, bill: String },
    /// Why it cannot grow.
    Cannot(String),
    /// The works are on, and may be called off.
    Busy(String),
}

/// A finished extension with the ground it takes.
#[derive(Clone, Debug, PartialEq)]
struct GrownPlot {
    depot: Entity,
    size: DepotSize,
    plot: IVec2,
    origin: IVec2,
    tiles: Vec<IVec2>,
}

/// Asks to extend a depot or to call that off, and what the card may offer.
#[derive(Resource, Debug, Default, Clone)]
pub struct DepotGrowQueue {
    /// The depot whose card is open.
    pub card: Option<Entity>,
    pub requests: Vec<Entity>,
    pub call_off: Vec<Entity>,
    /// For the depot it names. Sole writer: [`plan_depot_grow_system`].
    pub offer: Option<(Entity, GrowOffer)>,
    built: Vec<GrownPlot>,
}

/// The depot grew: jobs and the saved radius still name the old yard middle.
#[derive(Component, Clone, Copy, Debug)]
pub struct DepotGrew {
    pub owner: OwnerId,
    pub from: Vec2,
}

/// The next size of a depot on `own` ground, turned as the depot is, and where it goes.
fn next_plot(
    (size, phase, turns): (DepotSize, SiteConstructionPhase, u8),
    own: &[IVec2],
    taken: impl Fn(IVec2) -> bool,
) -> Result<GrownPlot, String> {
    if !matches!(phase, SiteConstructionPhase::Operational | SiteConstructionPhase::Offline) {
        return Err("Repair the depot before extending it".into());
    }
    let Some(next) = size.next() else {
        return Err("This is the largest depot".into());
    };
    let plot = if turns % 2 == 1 { next.plot().yx() } else { next.plot() };
    let (origin, tiles) = grown_plot(own, plot, |t| !own.contains(&t) && taken(t))?;
    Ok(GrownPlot { depot: Entity::PLACEHOLDER, size: next, plot, origin, tiles })
}

/// A plot of `want` tiles that covers `old` and takes no blocked tile.
fn grown_plot(old: &[IVec2], want: IVec2, blocked: impl Fn(IVec2) -> bool) -> Result<(IVec2, Vec<IVec2>), String> {
    let (Some(lo), Some(hi)) = (old.iter().copied().reduce(IVec2::min), old.iter().copied().reduce(IVec2::max)) else {
        return Err("The depot has no ground".into());
    };
    let extra = want - (hi - lo + IVec2::ONE);
    if extra.min_element() < 0 {
        return Err("The next size does not fit over this plot".into());
    }
    (0..=extra.y)
        .flat_map(|z| (0..=extra.x).map(move |x| lo - IVec2::new(x, z)))
        .map(|origin| (origin, (0..want.y).flat_map(|z| (0..want.x).map(move |x| origin + IVec2::new(x, z))).collect::<Vec<_>>()))
        .find(|(_, tiles)| !tiles.iter().any(|t| blocked(*t)))
        .ok_or_else(|| format!("Needs {} x {} tiles free of roads, water and buildings", want.x, want.y))
}

/// Orders extensions, finds the ground for finished ones and says what the card may offer.
#[allow(clippy::type_complexity)]
pub fn plan_depot_grow_system(
    mut queue: ResMut<DepotGrowQueue>,
    works: Res<SiteUpgradeBook>,
    mut upgrades: ResMut<SiteUpgradeQueue>,
    depots: Query<(&ConstructionSite, &SiteFootprint, &PlannedSite, &DepotSize, &LogisticsOrderSite)>,
    ground: LotGround,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    mut frames: Local<u32>,
) {
    let finished: Vec<Entity> = works
        .works
        .values()
        .filter(|w| w.kind == SiteUpgradeKind::DepotSize && w.supplied && w.build_left_s <= 0.0)
        .map(|w| w.target)
        .collect();
    *frames += 1;
    let card = queue.card;
    let look = queue.offer.as_ref().map(|(e, _)| *e) != card || (card.is_some() && *frames >= OFFER_CHECK_FRAMES);
    let idle = queue.requests.is_empty() && queue.call_off.is_empty() && finished.is_empty();
    if idle && !look {
        return;
    }
    *frames = 0;
    upgrades.cancel.append(&mut queue.call_off);
    let taken: HashSet<IVec2> = ground.taken(&[]);
    let plot = |e: Entity| {
        let (site, footprint, planned, size, _) = depots.get(e).map_err(|_| "This is not a road depot".to_owned())?;
        let about = (*size, site.phase, planned.rotation_quarter_turns());
        let found = next_plot(about, &footprint.tiles, |t| ground.unusable(t) || taken.contains(&t))?;
        Ok::<_, String>(GrownPlot { depot: e, ..found })
    };
    for e in std::mem::take(&mut queue.requests) {
        if let (Ok(found), Ok((.., order))) = (plot(e), depots.get(e)) {
            upgrades.enqueue(SiteUpgradeRequest {
                site: e,
                kind: SiteUpgradeKind::DepotSize,
                owner_slot: order.owner.0,
                to_catalog: Some(found.size.catalog_id().into()),
            });
        }
    }
    queue.built = finished.iter().filter_map(|&e| plot(e).ok()).collect();
    queue.offer = card.filter(|e| depots.contains(*e)).map(|e| {
        let offer = if let Some(w) = works.for_site(e) {
            match plot(e) {
                Err(why) if finished.contains(&e) => GrowOffer::Busy(format!("The extension waits. {why}")),
                _ => GrowOffer::Busy(format!("Being extended: {:.0}%", w.progress() * 100.0)),
            }
        } else if let Some(w) = works.waiting_for(e) {
            GrowOffer::Busy(format!("The extension is {}", w.shortage))
        } else {
            match (plot(e), depots.get(e), registry.as_deref()) {
                (Ok(found), Ok((.., now, _)), Some(registry)) => {
                    let bill = powerhouse_bill(now.catalog_id(), found.size.catalog_id(), registry);
                    let bill: Vec<_> = bill.into_iter().map(|m| (m.cargo, m.needed.ceil() as u32)).collect();
                    GrowOffer::Ready { to: found.size, bill: bill_text(&bill) }
                }
                (Err(why), ..) => GrowOffer::Cannot(why),
                _ => GrowOffer::Cannot("No price for the next size".into()),
            }
        };
        (e, offer)
    });
}

/// Lays the plot of finished extensions.
#[allow(clippy::type_complexity)]
pub fn execute_depot_grow_system(
    mut commands: Commands,
    mut queue: ResMut<DepotGrowQueue>,
    mut sites: Query<(
        &ConstructionSite,
        &mut PlannedSite,
        &mut SiteFootprint,
        Option<&mut SiteWeightedFootprint>,
        &mut BuildingDefinitionRef,
        Option<&RoadDepot>,
        Option<&LogisticsOrderSite>,
    )>,
    mut occupation: Option<ResMut<TileOccupationBook>>,
    mut voxel: Option<ResMut<VoxelOccupationBook>>,
    voxel_cfg: Option<Res<VoxelOccupationConfig>>,
) {
    if queue.built.is_empty() {
        return;
    }
    let by_voxel = voxel_cfg.as_ref().is_some_and(|c| c.commit_authority_enabled);
    for grown in std::mem::take(&mut queue.built) {
        let Ok((site, mut planned, mut footprint, weighted, mut def, depot, order)) = sites.get_mut(grown.depot) else { continue };
        if def.catalog_id == grown.size.catalog_id() {
            continue;
        }
        let weights: Vec<(IVec2, f32)> = grown.tiles.iter().map(|t| (*t, 1.0)).collect();
        let id = SiteId(site.site_id);
        match (occupation.as_mut(), voxel.as_mut()) {
            (occupation, Some(voxel)) if by_voxel => {
                voxel.remove_site_commit(id);
                voxel.apply_site_commit(id, &weights);
                if let Some(occupation) = occupation {
                    occupation.replace_from_voxel(voxel);
                }
            }
            (Some(occupation), _) => {
                occupation.remove_site(id);
                occupation.apply_site(id, &weights);
            }
            _ => {}
        }
        planned.origin = BuildSiteTile { x: grown.origin.x as u32, z: grown.origin.y as u32 };
        planned.footprint = FootprintTiles { width: grown.plot.x as u32, depth: grown.plot.y as u32 };
        planned.catalog_id = Some(grown.size.catalog_id().into());
        if let Some(mut weighted) = weighted {
            weighted.weights.clone_from(&weights);
        }
        let origin = planned.origin;
        if let Some(placed) = planned.placement.as_mut() {
            (placed.origin, placed.weights) = (origin, weights);
        }
        def.catalog_id = grown.size.catalog_id().into();
        footprint.tiles = grown.tiles;
        let mut entity = commands.entity(grown.depot);
        entity.remove::<(StationHall, IndustrialFacilityActivated)>();
        if let (Some(depot), Some(order)) = (depot, order) {
            entity.insert(DepotGrew { owner: order.owner, from: depot.at });
        }
    }
}

/// Jobs and the radius follow the depot when its yard middle moves.
pub fn remap_grown_depots_system(
    mut commands: Commands,
    mut book: ResMut<CorridorWorksBook>,
    grown: Query<(Entity, &DepotGrew, &RoadDepot), Changed<RoadDepot>>,
) {
    // Its yard is laid out a little after the depot itself has grown.
    for (entity, grew, depot) in grown.iter().filter(|(_, g, d)| d.at != g.from) {
        book.remap_depot(grew.owner, grew.from, depot.at);
        book.revision = book.revision.wrapping_add(1);
        commands.entity(entity).remove::<DepotGrew>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::strategic::{LayerType, SiteArchetype};

    fn roadside() -> Vec<IVec2> {
        (0..2).flat_map(|z| (0..3).map(move |x| IVec2::new(10 + x, 20 + z))).collect()
    }

    fn next(size: DepotSize, turns: u8, taken: impl Fn(IVec2) -> bool) -> Result<GrownPlot, String> {
        next_plot((size, SiteConstructionPhase::Operational, turns), &roadside(), taken)
    }

    #[test]
    fn a_roadside_plot_grows_onto_the_side_that_is_free() {
        let old = roadside();
        for (blocked, origin) in [(IVec2::new(-1, -1), IVec2::new(10, 20)), (IVec2::new(13, 20), IVec2::new(9, 20)), (IVec2::new(11, 22), IVec2::new(10, 19))] {
            let grown = next(DepotSize::Small, 0, |t| t == blocked).expect("ground");
            assert_eq!((grown.origin, grown.tiles.len(), grown.size), (origin, 12, DepotSize::Medium));
            assert!(old.iter().all(|t| grown.tiles.contains(t)) && !grown.tiles.contains(&blocked));
        }
        assert_eq!(next(DepotSize::Small, 1, |_| false).expect("turned").plot, IVec2::new(3, 4));
    }

    #[test]
    fn a_depot_without_room_or_a_larger_size_says_why() {
        assert!(next(DepotSize::Small, 0, |t| !roadside().contains(&t)).expect_err("shut in").contains("free of roads"));
        assert!(next(DepotSize::Large, 0, |_| false).expect_err("top").contains("largest"));
        let hit = next_plot((DepotSize::Small, SiteConstructionPhase::Damaged, 0), &roadside(), |_| false);
        assert!(hit.expect_err("damaged").contains("Repair"));
    }

    #[test]
    fn plots_match_the_shipped_catalogue_and_each_size_costs_more() {
        let registry = load_building_definitions_from_dir(default_buildings_dir());
        for size in DepotSize::ALL {
            let def = registry.get(size.catalog_id()).expect("shipped");
            assert_eq!(IVec2::new(def.footprint.width as i32, def.footprint.depth as i32), size.plot(), "{size:?}");
            if let Some(next) = size.next() {
                assert!(registry.get(next.catalog_id()).expect("shipped").construction_cost > def.construction_cost);
            }
        }
    }

    #[test]
    fn a_finished_extension_keeps_the_site_its_jobs_and_its_radius() {
        let mut app = App::new();
        let (from, to) = (Vec2::new(11.5, 21.5), Vec2::new(12.0, 22.0));
        let id = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 7,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                PlannedSite {
                    site_id: SiteId(7),
                    origin: BuildSiteTile { x: 10, z: 20 },
                    footprint: FootprintTiles { width: 3, depth: 2 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some(DepotSize::Small.catalog_id().into()),
                    placement: None,
                },
                SiteFootprint { tiles: roadside(), layer: LayerType::Surface },
                BuildingDefinitionRef { catalog_id: DepotSize::Small.catalog_id().into() },
                RoadDepot { at: from },
                LogisticsOrderSite { name: "depot".into(), owner: OwnerId::PLAYER, role: default(), position_m: None },
            ))
            .id();
        let mut book = super::super::corridor_works::yard_slots::tests::book(&[(1, 11.5)]);
        book.works.get_mut(&1).expect("line").slot.depot = Some(from);
        app.insert_resource(book).init_resource::<TileOccupationBook>();
        app.insert_resource(DepotGrowQueue {
            built: vec![GrownPlot { depot: id, ..next(DepotSize::Small, 0, |_| false).expect("ground") }],
            ..default()
        });
        app.add_systems(Update, (execute_depot_grow_system, remap_grown_depots_system).chain());
        app.update();
        assert_eq!(app.world().get::<BuildingDefinitionRef>(id).expect("def").catalog_id, DepotSize::Medium.catalog_id());
        assert_eq!(app.world().get::<SiteFootprint>(id).expect("ground").tiles.len(), 12);
        assert!(app.world().resource::<TileOccupationBook>().weight_at(IVec2::new(13, 22)) > 0.0);
        app.world_mut().entity_mut(id).insert(RoadDepot { at: to });
        app.update();
        assert_eq!(app.world().resource::<CorridorWorksBook>().works[&1].slot.depot, Some(to), "its job follows");
        assert!(app.world().get::<DepotGrew>(id).is_none());
    }
}
