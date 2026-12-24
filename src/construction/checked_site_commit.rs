//! Placement-checked site commit: a commit that is not drawn with the build ghost (scripted
//! scenarios, tools) runs the same placement gates the ghost preview runs before it reaches the
//! construction funnel, so it can only build where a player could.
//!
//! Gates (same functions as `build_interaction`'s preview systems): slope + road access
//! ([`crate::strategic::PlacementWorldContext`]), land buildings off water, dams spanning both banks,
//! and footprint occupancy. Requests wait while the water probe has no data yet, so a dam is not
//! rejected for "no water" before the river is seeded.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::preview_commit_guard::{
    apply_dam_banks_reject, apply_rect_occupancy_reject, apply_water_footprint_reject,
    apply_weighted_overlap_reject, stamp_empty_footprint, FOOTPRINT_OCCUPIED_ERROR,
    WATER_FOOTPRINT_ERROR,
};
use super::CorridorNetwork;
use crate::strategic::{
    CommitConstructionSiteEvent, EarlySiteRefusal, SitePlacementValidation, SiteRefusalReason,
    TileOccupationBook,
};
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// A commit to validate like a player placement before it enters the funnel.
#[derive(Message, Clone, Debug)]
pub struct PlacementCheckedCommitRequest(pub CommitConstructionSiteEvent);

/// Requests waiting for world data, and the ones the gates refused (with their errors).
#[derive(Resource, Default, Debug)]
pub struct PlacementCheckedCommitBook {
    pub waiting: Vec<CommitConstructionSiteEvent>,
    pub rejected: Vec<(Option<String>, Vec<String>)>,
}

/// Construction catalog inputs for the checked-commit gate: building definitions and authored
/// access layouts (single domain, so the drain system stays within the ≤8 param rule).
#[derive(SystemParam)]
pub struct CheckedCatalogInputs<'w> {
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    entrances: Option<Res<'w, super::studio_entrance::StudioEntrances>>,
    approaches: Option<Res<'w, super::studio_entrance::DoorApproachBook>>,
}

/// Resolve a checked request before probing it, so the event forwarded to the commit
/// funnel carries the same profile and occupied cells used for these placement gates.
#[must_use]
pub fn placement_report_for_commit(
    ev: &mut CommitConstructionSiteEvent,
    registry: Option<&BuildingDefinitionRegistry>,
    dense: Option<&WorldGenDenseTerrainCache>,
    corridors: Option<&CorridorNetwork>,
    entrances: Option<&super::studio_entrance::StudioEntrances>,
    is_water: Option<&dyn Fn(i32, i32) -> bool>,
    occupation: Option<&TileOccupationBook>,
    approaches: Option<&super::studio_entrance::DoorApproachBook>,
) -> SitePlacementValidation {
    let mut report = SitePlacementValidation::default();
    if stamp_empty_footprint(&mut report, ev.footprint.width, ev.footprint.depth) {
        return report;
    }
    if ev.package_revision == 0 {
        if let (Some(registry), Some(id)) = (registry, ev.catalog_id.as_deref()) {
            let (profile, revision) = registry.resolve_placement(id, 0);
            ev.catalog_id = Some(profile);
            ev.package_revision = revision;
        }
    }
    let tiles = match super::build_commit::resolve_commit_footprint(ev, registry) {
        Ok(tiles) => tiles,
        Err(error) => {
            report.errors.push(error);
            return report;
        }
    };
    // Authored access switches the network gate from the legacy radius to tie-to-network.
    let (turns, mirror) = ev
        .placement
        .as_ref()
        .map_or((0, false), |p| (p.rotation_quarter_turns, p.mirror_x));
    let resolved_access = match crate::construction::resolve_site_access(
        entrances, ev.catalog_id.as_deref(), ev.origin, ev.footprint, turns, mirror, &tiles,
    ) {
        Ok(access) => access,
        Err(error) => {
            report.errors.push(error);
            return report;
        }
    };
    let world = crate::strategic::PlacementWorldContext::with_world(dense, corridors)
        .with_authored_access(
            resolved_access
                .entrances.as_ref()
                .and_then(|site| site.authored_access()),
        );
    let mut report = world.evaluate_placement(ev.origin, ev.footprint, None, ev.placement.as_ref());
    if let Some(error) = resolved_access.conflict(&tiles, ev.site_id.0, approaches, occupation, corridors) {
        report.valid = false;
        report.allows_commit = false;
        report.errors.push(error);
    }
    let catalog_id = ev.catalog_id.as_deref();
    if let Some(is_water) = is_water {
        apply_water_footprint_reject(&mut report, catalog_id, &tiles, is_water);
        apply_dam_banks_reject(&mut report, catalog_id, &tiles, is_water);
    }
    if let Some(book) = occupation {
        if let Some(snapshot) = &ev.placement {
            apply_weighted_overlap_reject(&mut report, book, snapshot);
        } else {
            apply_rect_occupancy_reject(&mut report, book, &tiles);
        }
    }
    report
}

/// Where a checked request goes: on to the funnel, or back to it as a refusal to record.
#[derive(SystemParam)]
pub struct CheckedCommitOutputs<'w> {
    commit: MessageWriter<'w, CommitConstructionSiteEvent>,
    refused: MessageWriter<'w, EarlySiteRefusal>,
}

/// The funnel's wording for gate errors it names itself; the rest read as placement errors.
fn refusal_reason(errors: &[String]) -> SiteRefusalReason {
    let has = |token: &str| errors.iter().any(|e| e == token);
    if has(WATER_FOOTPRINT_ERROR) {
        SiteRefusalReason::OnWater
    } else if has(FOOTPRINT_OCCUPIED_ERROR) || has("weighted_overlap") {
        SiteRefusalReason::Overlap
    } else {
        SiteRefusalReason::Placement(errors.to_vec())
    }
}

/// Sole drain of [`PlacementCheckedCommitRequest`]: passes accepted commits to the funnel.
pub fn commit_placement_checked_sites_system(
    mut requests: MessageReader<PlacementCheckedCommitRequest>,
    catalog: CheckedCatalogInputs,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    corridors: Option<Res<CorridorNetwork>>,
    water: WaterTileProbe,
    occupation: Option<Res<TileOccupationBook>>,
    mut out: CheckedCommitOutputs,
    mut book: ResMut<PlacementCheckedCommitBook>,
) {
    book.waiting.extend(requests.read().map(|r| r.0.clone()));
    if book.waiting.is_empty() || !water.ready() {
        return;
    }
    let is_water = |x: i32, z: i32| water.is_water(x, z);
    for mut ev in std::mem::take(&mut book.waiting) {
        let report = placement_report_for_commit(
            &mut ev,
            catalog.registry.as_deref(),
            dense.as_deref(),
            corridors.as_deref(),
            catalog.entrances.as_deref(),
            Some(&is_water),
            occupation.as_deref(),
            catalog.approaches.as_deref(),
        );
        if report.allows_commit {
            out.commit.write(ev);
        } else {
            error!(
                target: "construction::placement",
                "placement refused for {:?} at ({},{}) {}x{}: {:?}",
                ev.catalog_id, ev.origin.x, ev.origin.z, ev.footprint.width, ev.footprint.depth,
                report.errors
            );
            book.rejected.push((ev.catalog_id.clone(), report.errors.clone()));
            out.refused.write(EarlySiteRefusal { reason: refusal_reason(&report.errors), commit: ev });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::build_commit::tests::{hollow_wide, registry_with, HOLLOW_ID};
    use crate::construction::building_catalog::FootprintMatrix;
    use crate::strategic::{
        BuildSiteTile, ConstructionSite, FootprintTiles, LayerType, SiteArchetype,
        SiteConstructionBook, SiteFootprint, SiteId, SiteIdIssuer,
    };

    fn catalog_event() -> CommitConstructionSiteEvent {
        CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 20, z: 30 },
            footprint: FootprintTiles { width: 4, depth: 3 },
            layer: LayerType::Surface,
            catalog_id: Some(HOLLOW_ID.into()),
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        }
    }

    /// Row-major `width x height` elevation grid with every cell flat except the listed cliffs.
    fn dense_with_cliff(width: u32, height: u32, cliffs: &[IVec2]) -> crate::terrain::generation::WorldGenDenseTerrainCache {
        let n = (width * height) as usize;
        let mut elevation = vec![0.1_f32; n];
        for cliff in cliffs {
            elevation[(cliff.y as usize) * (width as usize) + (cliff.x as usize)] = 0.9;
        }
        crate::terrain::generation::WorldGenDenseTerrainCache {
            width,
            height,
            elevation,
            moisture: vec![0.0; n],
            temperature: vec![0.0; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        }
    }

    #[test]
    fn checked_catalog_event_probes_the_hollow_mask_before_forwarding() {
        let registry = registry_with(HOLLOW_ID, hollow_wide());
        let court = IVec2::new(21, 31);
        let wall = IVec2::new(20, 30);
        let mut occupation = TileOccupationBook::default();
        occupation.apply_site(SiteId(15), &[(court, 1.0)]);
        let mut event = catalog_event();
        let report = placement_report_for_commit(
            &mut event,
            Some(&registry),
            None,
            None,
            None,
            Some(&|x, z| IVec2::new(x, z) == court),
            Some(&occupation),
            None,
        );
        assert!(report.allows_commit, "{report:?}");
        assert_eq!(event.package_revision, 1);
        let snapshot = event.placement.as_ref().expect("resolved catalog footprint");
        assert_eq!(snapshot.weights.len(), 10);
        assert!(!snapshot.weights.iter().any(|&(tile, _)| tile == court));

        occupation.apply_site(SiteId(16), &[(wall, 1.0)]);
        let report = placement_report_for_commit(
            &mut catalog_event(),
            Some(&registry),
            None,
            None,
            None,
            Some(&|x, z| IVec2::new(x, z) == wall),
            Some(&occupation),
            None,
        );
        assert!(!report.allows_commit);
        assert!(report.errors.iter().any(|error| error == "footprint_on_water"));
        assert!(report.errors.iter().any(|error| error == "weighted_overlap"));
    }

    #[test]
    fn direct_empty_catalog_mask_does_not_create_a_rectangular_site() {
        let mut app = App::new();
        app.init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<TileOccupationBook>()
            .insert_resource(registry_with(HOLLOW_ID, FootprintMatrix::from_size(4, 3, false)))
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, crate::strategic::commit_construction_site_system);
        app.world_mut().write_message(catalog_event());
        app.update();

        let world = app.world_mut();
        assert_eq!(world.query::<&SiteFootprint>().iter(world).count(), 0);
        assert!(world.resource::<TileOccupationBook>().by_tile.is_empty());
    }

    /// ART-PLACE G3 (AI terrain policy): the checked / scenario / direct-AI funnel resolves the
    /// authored mask before probing terrain, so a cliff inside a courtyard hole is ignored and a
    /// cliff under an occupied cell is rejected with a clear reason (no silent hole-fill).
    #[test]
    fn checked_sparse_placement_skips_terrain_in_its_own_holes() {
        let registry = registry_with(HOLLOW_ID, hollow_wide());
        // hollow_wide (4x3) holes at local (3,0)->(23,30) and (1,1)->(21,31). Occupied cells span
        // x in 20..=23, z in 30..=32 at origin (20,30).
        let court_cliff = dense_with_cliff(64, 64, &[IVec2::new(23, 30)]);
        let mut event = catalog_event();
        let report = placement_report_for_commit(
            &mut event,
            Some(&registry),
            Some(&court_cliff),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(report.allows_commit, "{report:?}");
        assert!(!report.errors.iter().any(|e| e == "terrain_slope"), "{report:?}");
        let cells: Vec<IVec2> = event
            .placement
            .as_ref()
            .unwrap()
            .weights
            .iter()
            .map(|&(tile, _)| tile)
            .collect();
        assert!(!cells.contains(&IVec2::new(23, 30)), "the courtyard hole stays out of the mask");

        // The same cliff under an occupied cell rejects before any book is written.
        let wall_cliff = dense_with_cliff(64, 64, &[IVec2::new(20, 30)]);
        let mut event = catalog_event();
        let report = placement_report_for_commit(
            &mut event,
            Some(&registry),
            Some(&wall_cliff),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(!report.allows_commit);
        assert!(report.errors.iter().any(|e| e == "terrain_slope"), "{report:?}");
    }

    /// ART-PLACE G2 (save/reload): a committed sparse site captured into the save overlay and
    /// round-tripped through RON re-commits through the funnel to the same occupied cells,
    /// authored open reservation and buildable courtyard. Reservations are re-derived from the
    /// placement (not persisted), so the reload event must carry the same mask geometry.
    #[test]
    fn masked_site_save_reload_recommits_cells_reservation_and_open_court() {
        use crate::construction::parametric_placement_snapshot;
        use crate::construction::studio_entrance::{DoorApproachBook, DoorLayout, StudioEntrances};

        const CID: &str = "art_place_save_reload_test";
        let plan = serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [], "pads": [],
                "reserved_open": [[1, 1], [5, 1], [9, 5]]}
        });
        // 3x2 mask: occupied (0,0),(1,0); holes (2,0),(0,1),(1,1),(2,1). Authored reserved_open
        // bay (9,5) lands on the open tile (2,1), so it is the reserved courtyard.
        let mask = FootprintMatrix { width: 3, depth: 2, cells: vec![1, 1, 0, 0, 0, 0] };
        let origin = BuildSiteTile { x: 50, z: 50 };
        let footprint = FootprintTiles { width: 3, depth: 2 };
        let placement =
            parametric_placement_snapshot(&mask, crate::construction::BuildingFamily::Industry, origin, 0, false, None);
        let occupied: Vec<IVec2> = placement.weights.iter().map(|&(tile, _)| tile).collect();
        let court = IVec2::new(origin.x as i32 + 2, origin.z as i32 + 1);

        let spawn_entrances = || {
            let mut entrances = StudioEntrances::default();
            entrances.0.insert(CID.into(), DoorLayout::parse(plan.clone()).unwrap());
            entrances
        };
        let commit_app = || {
            let mut app = App::new();
            app.init_resource::<SiteConstructionBook>()
                .init_resource::<SiteIdIssuer>()
                .init_resource::<TileOccupationBook>()
                .init_resource::<DoorApproachBook>()
                .insert_resource(spawn_entrances())
                .add_message::<CommitConstructionSiteEvent>()
                .add_systems(Update, crate::strategic::commit_construction_site_system);
            app
        };
        let event = CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin,
            footprint,
            layer: LayerType::Surface,
            catalog_id: Some(CID.into()),
            placement: Some(placement.clone()),
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        };

        // First commit.
        let mut app = commit_app();
        app.world_mut().write_message(event.clone());
        app.update();
        let reservation = app.world().resource::<DoorApproachBook>().reserved_by(court);
        assert!(reservation.is_some(), "authored open tile is reserved at commit");
        let first_footprint: Vec<IVec2> = {
            let world = app.world_mut();
            world
                .query::<&SiteFootprint>()
                .single(world)
                .unwrap()
                .tiles
                .clone()
        };
        assert_eq!(first_footprint, occupied, "committed footprint is the mask, not the rectangle");
        assert_eq!(app.world().resource::<TileOccupationBook>().weight_at(court), 0.0);

        // Capture the save overlay and round-trip it through RON (the persisted format).
        let mut state = bevy::ecs::system::SystemState::<bevy::prelude::Query<(
            &ConstructionSite,
            &SiteFootprint,
            Option<&crate::economy::activation::BuildingDefinitionRef>,
            Option<&crate::strategic::SiteResourceManifest>,
            Option<&crate::strategic::PlannedSite>,
            Option<&crate::strategic::SitePackagePin>,
            Option<&crate::strategic::SiteRecallNote>,
            Option<&crate::construction::studio_equipment_state::StudioEquipmentState>,
        )>>::new(app.world_mut());
        let captured = crate::io::save::ConstructionSitesOverlaySnapshot::capture(&state.get(app.world()).unwrap());
        let text = ron::to_string(&captured).unwrap();
        let loaded: crate::io::save::ConstructionSitesOverlaySnapshot = ron::from_str(&text).unwrap();
        assert_eq!(captured, loaded, "RON round-trip preserves the saved site rows");

        // Reload: re-commit the same resolved placement into a fresh world (what hydrate emits).
        let mut reloaded = commit_app();
        reloaded.world_mut().write_message(event.clone());
        reloaded.update();
        let reloaded_reservation = reloaded.world().resource::<DoorApproachBook>().reserved_by(court);
        assert_eq!(reloaded_reservation, reservation, "reload re-derives the same reservation");
        let reloaded_footprint: Vec<IVec2> = {
            let world = reloaded.world_mut();
            world
                .query::<&SiteFootprint>()
                .single(world)
                .unwrap()
                .tiles
                .clone()
        };
        assert_eq!(reloaded_footprint, occupied, "reload re-commits the same mask cells");
        assert_eq!(reloaded.world().resource::<TileOccupationBook>().weight_at(court), 0.0);
        // The other mask holes stay buildable too.
        for hole in [IVec2::new(origin.x as i32 + 2, origin.z as i32), IVec2::new(origin.x as i32, origin.z as i32 + 1)] {
            assert_eq!(reloaded.world().resource::<TileOccupationBook>().weight_at(hole), 0.0);
        }
    }
}
