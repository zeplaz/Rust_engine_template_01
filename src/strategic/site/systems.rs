//! Site orchestration systems: commit, validation pass, ordering via [`InfrastructureSiteSet`](crate::strategic::InfrastructureSiteSet).

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::components::{
    BuildingScaleParams, ConstructionSite, PlannedSite, SiteConstructionRate, SiteFootprint,
    SiteNetworkAttachment, SiteOperationalStats, SiteResourceManifest, SiteStageProgress,
    SiteTerrainValidation, SiteWeightedFootprint,
};
use super::tile_occupation::TileOccupationBook;
use super::events::CommitConstructionSiteEvent;
use super::refusal::{
    EarlySiteRefusal, SiteCommitRefusal, SiteCommitRefusals, SiteRefusalReason,
};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::FactionSlot;

use super::overlays::zone_emitter_for_archetype;
use super::resources::{
    FootprintTiles, SiteConstructionBook, SiteConstructionPhase, SiteConstructionStatus, SiteId,
    SiteIdIssuer,
};
use super::validation::evaluate_site_placement_stubs;
use crate::strategic::build_order::BuildSiteTile;
use crate::strategic::network_flow::{NetworkDirtyMask, NETWORK_DIRTY_FLOW};
use crate::strategic::transport_bridge::StrategicRasterConfig;
use crate::strategic::ChunkStrategicOverlay;
use crate::terrain::material::{invalidate_world, InvalidationReason, WorldPreviewState};

/// Chunk coordinates (strategic raster space) touched by a site footprint.
pub fn footprint_affected_chunk_coords(origin: BuildSiteTile, fp: FootprintTiles, cells_per_chunk: UVec2) -> Vec<IVec2> {
    let cw = cells_per_chunk.x.max(1) as i32;
    let ch = cells_per_chunk.y.max(1) as i32;
    let mut seen = HashSet::new();
    for dz in 0..fp.depth {
        for dx in 0..fp.width {
            let tx = origin.x as i32 + dx as i32;
            let tz = origin.z as i32 + dz as i32;
            let ccx = tx.div_euclid(cw);
            let ccz = tz.div_euclid(ch);
            seen.insert(IVec2::new(ccx, ccz));
        }
    }
    seen.into_iter().collect()
}

/// Site book / occupation writers for site commit.
#[derive(SystemParam)]
pub struct SiteCommitBooks<'w> {
    book: ResMut<'w, SiteConstructionBook>,
    issuer: ResMut<'w, SiteIdIssuer>,
    occupation_book: Option<ResMut<'w, TileOccupationBook>>,
    voxel_occupation: Option<ResMut<'w, super::voxel_occupation::VoxelOccupationBook>>,
    voxel_occupation_cfg: Option<Res<'w, super::voxel_occupation::VoxelOccupationConfig>>,
    cfg: Option<Res<'w, StrategicRasterConfig>>,
    door_approaches: Option<ResMut<'w, crate::construction::studio_entrance::DoorApproachBook>>,
    refusals: Option<ResMut<'w, SiteCommitRefusals>>,
}

/// Overlay / preview / hydro writers for site commit.
#[derive(SystemParam)]
pub struct SiteCommitSideEffects<'w, 's> {
    overlays: Query<'w, 's, (&'static ChunkStrategicOverlay, &'static mut NetworkDirtyMask)>,
    preview_state: Option<ResMut<'w, WorldPreviewState>>,
    hydro_queue: Option<ResMut<'w, crate::substrate::hydrology::HydrologyEventQueue>>,
    hydro_coupling:
        Option<ResMut<'w, crate::substrate::hydrology::HydrologyConstructionCouplingStats>>,
    /// Read only, to name the slot on a refusal record.
    owners: Query<'w, 's, &'static FactionSlot>,
    /// Refusals from gates ahead of the funnel, recorded here with its own.
    early: Option<MessageReader<'w, 's, EarlySiteRefusal>>,
}

/// Settlement / building / water reads for site commit.
#[derive(SystemParam)]
pub struct SiteCommitSettlement<'w> {
    district_book: Option<Res<'w, super::super::settlement::DistrictBook>>,
    block_book: Option<ResMut<'w, super::super::settlement::BlockBook>>,
    buildings: Option<Res<'w, crate::construction::building_definitions::BuildingDefinitionRegistry>>,
    water: crate::systems::water::WaterTileProbe<'w>,
    dense: Option<Res<'w, crate::terrain::generation::WorldGenDenseTerrainCache>>,
}

pub fn commit_construction_site_system(
    mut commands: Commands,
    mut reader: MessageReader<CommitConstructionSiteEvent>,
    books: SiteCommitBooks,
    side: SiteCommitSideEffects,
    settlement: SiteCommitSettlement,
    entrances: Option<Res<crate::construction::studio_entrance::StudioEntrances>>,
    ruins: Option<Res<crate::construction::ruin::RuinBook>>,
    corridors: Option<Res<crate::construction::CorridorNetwork>>,
) {
    let SiteCommitBooks {
        mut book,
        mut issuer,
        mut occupation_book,
        mut voxel_occupation,
        voxel_occupation_cfg,
        cfg,
        mut door_approaches,
        mut refusals,
    } = books;
    let SiteCommitSideEffects {
        mut overlays,
        mut preview_state,
        mut hydro_queue,
        mut hydro_coupling,
        owners,
        early,
    } = side;
    let SiteCommitSettlement {
        district_book,
        mut block_book,
        buildings,
        water,
        dense,
    } = settlement;

    // Every `continue` below that drops a commit tells why first.
    let mut refuse = |ev: &CommitConstructionSiteEvent, reason: SiteRefusalReason| {
        if let Some(refusals) = refusals.as_mut() {
            refusals.push(SiteCommitRefusal {
                site_id: ev.site_id,
                catalog_id: ev.catalog_id.clone(),
                origin: ev.origin,
                owner_slot: owners.get(ev.owner).map_or(0, |slot| slot.0),
                reason,
            });
        }
    };

    if let Some(mut early) = early {
        for refused in early.read() {
            refuse(&refused.commit, refused.reason.clone());
        }
    }

    for incoming in reader.read() {
        let mut ev = incoming.clone();
        if ev.site_id != SiteId::UNASSIGNED && book.by_site.contains_key(&ev.site_id) {
            warn!("commit_construction_site: site {:?} already exists", ev.site_id);
            refuse(&ev, SiteRefusalReason::AlreadyExists);
            continue;
        }
        if ev.package_revision == 0 {
            if let (Some(registry), Some(id)) = (buildings.as_deref(), ev.catalog_id.as_deref()) {
                let (profile, revision) = registry.resolve_placement(id, 0);
                ev.catalog_id = Some(profile);
                ev.package_revision = revision;
            } else {
                ev.package_revision = 1;
            }
        }
        // ART-PLACE: one resolved footprint (mask cells, never the bounding box); rejects a
        // mask/envelope mismatch before any book is written.
        let tiles = match crate::construction::resolve_commit_footprint(&mut ev, buildings.as_deref()) {
            Ok(tiles) => tiles,
            Err(err) => {
                warn!("commit_construction_site: {err} ({:?})", ev.catalog_id);
                refuse(&ev, SiteRefusalReason::FootprintMismatch(err));
                continue;
            }
        };
        // RUIN-1: a ruin holds its footprint until it is cleared.
        if ruins.as_deref().is_some_and(|r| crate::construction::ruin::footprint_on_ruin(r, &tiles)) {
            warn!(
                "commit_construction_site: footprint on a ruin rejected at {:?} ({:?})",
                ev.origin, ev.catalog_id
            );
            refuse(&ev, SiteRefusalReason::OnRuin);
            continue;
        }
        let (turns, mirror) = ev.placement.as_ref()
            .map_or((0, false), |p| (p.rotation_quarter_turns, p.mirror_x));
        let access = match crate::construction::resolve_site_access(
            entrances.as_deref(),
            ev.catalog_id.as_deref(),
            ev.origin,
            ev.footprint,
            turns,
            mirror,
            &tiles,
        ) {
            Ok(access) => access,
            Err(error) => {
                warn!(
                    "commit_construction_site: {error} at {:?} ({:?})",
                    ev.origin, ev.catalog_id,
                );
                refuse(&ev, SiteRefusalReason::InvalidPackage(error));
                continue;
            }
        };
        // Newly proposed sites use the ghost's terrain and access verdict, regardless of origin.
        // Restored site IDs and scenario-set standing structures retain their saved placement.
        if ev.site_id == SiteId::UNASSIGNED && !ev.start_built {
            let world = crate::strategic::PlacementWorldContext::with_world(
                dense.as_deref(), corridors.as_deref(),
            ).with_authored_access(
                access.entrances.as_ref().and_then(|site| site.authored_access()),
            );
            let placement = world.evaluate_placement(ev.origin, ev.footprint, None, ev.placement.as_ref());
            if !placement.allows_commit {
                warn!("commit_construction_site: placement at {:?} refused: {:?}", ev.origin, placement.errors);
                refuse(&ev, SiteRefusalReason::Placement(placement.errors));
                continue;
            }
        }
        // Load restores occupation before sites. The saved site already owns those
        // weights, so drop them here and let this commit write them again.
        if ev.site_id != SiteId::UNASSIGNED && !book.by_site.contains_key(&ev.site_id) {
            let released = voxel_occupation
                .as_mut()
                .is_some_and(|voxel| voxel.remove_site_commit(ev.site_id).is_some());
            if released {
                if let (Some(voxel), Some(occ)) = (voxel_occupation.as_ref(), occupation_book.as_mut()) {
                    occ.replace_from_voxel(voxel);
                }
            } else if let Some(occ) = occupation_book.as_mut() {
                let _ = occ.remove_site(ev.site_id);
            }
        }
        if let Some(error) = access.conflict(
            &tiles,
            ev.site_id.0,
            door_approaches.as_deref(),
            occupation_book.as_deref(),
            corridors.as_deref(),
        ) {
            warn!(
                "commit_construction_site: {error} at {:?} ({:?})",
                ev.origin, ev.catalog_id,
            );
            refuse(&ev, SiteRefusalReason::Access(error));
            continue;
        }
        if water.available()
            && crate::construction::land_building_blocked_on_water(
                ev.catalog_id.as_deref(),
                &tiles,
                |x, z| water.is_water(x, z),
            ) {
                warn!(
                    "commit_construction_site: land building on water rejected at {:?} ({:?})",
                    ev.origin, ev.catalog_id
                );
                refuse(&ev, SiteRefusalReason::OnWater);
                continue;
            }
        let commit_auth = voxel_occupation_cfg
            .as_ref()
            .is_some_and(|c| c.commit_authority_enabled);

        if let Some(placement) = ev.placement.as_ref() {
            // X2-P2: under commit authority, voxel is sole overlap gate; else tile-only.
            if commit_auth {
                let Some(voxel) = voxel_occupation.as_ref() else {
                    warn!(
                        "commit_construction_site: commit authority on without VoxelOccupationBook at {:?}",
                        placement.origin
                    );
                    refuse(&ev, SiteRefusalReason::RecordsMissing);
                    continue;
                };
                if !voxel.can_apply_weights(&placement.weights) {
                    warn!(
                        "commit_construction_site: voxel occupation overlap/reserve rejected at {:?}",
                        placement.origin
                    );
                    refuse(&ev, SiteRefusalReason::Overlap);
                    continue;
                }
            } else {
                let Some(occ) = occupation_book.as_mut() else {
                    warn!(
                        "commit_construction_site: parametric placement without TileOccupationBook at {:?}",
                        placement.origin
                    );
                    refuse(&ev, SiteRefusalReason::RecordsMissing);
                    continue;
                };
                if !occ.can_apply(&placement.weights) {
                    warn!(
                        "commit_construction_site: weighted overlap rejected at {:?}",
                        placement.origin
                    );
                    refuse(&ev, SiteRefusalReason::Overlap);
                    continue;
                }
            }
        }

        let mut next_issuer = SiteIdIssuer(issuer.0);
        let id = if ev.site_id == SiteId::UNASSIGNED {
            let mut candidate = next_issuer.next();
            while book.by_site.contains_key(&candidate) {
                candidate = next_issuer.next();
            }
            candidate
        } else {
            ev.site_id
        };
        if let Some(approaches) = door_approaches.as_mut() {
            if let Err(tile) = approaches.replace_claims(id.0, access.claims) {
                warn!("commit_construction_site: reservation owner changed at {tile:?}");
                refuse(&ev, SiteRefusalReason::Access(format!("door_approach: reservation owner changed at {tile:?}")));
                continue;
            }
        }
        if ev.site_id == SiteId::UNASSIGNED {
            issuer.0 = next_issuer.0;
        }

        if let Some(placement) = ev.placement.as_ref() {
            if commit_auth {
                // Sole voxel write → refresh derived tile cache (no independent tile apply).
                if let Some(voxel) = voxel_occupation.as_mut() {
                    voxel.apply_site_commit(id, &placement.weights);
                    if let Some(occ) = occupation_book.as_mut() {
                        occ.replace_from_voxel(voxel);
                    }
                }
            } else if let Some(occ) = occupation_book.as_mut() {
                occ.apply_site(id, &placement.weights);
            }
        }

        // A standing structure (map start / load) enters Operational with its bill met; a new
        // build starts Planned. Everything downstream (activation, power, cooling, logistics)
        // keys off the phase, so both paths attach the same way.
        let (start_phase, start_progress) = if ev.start_built {
            (SiteConstructionPhase::Operational, 1.0)
        } else {
            (SiteConstructionPhase::Planned, 0.0)
        };
        book.by_site.insert(
            id,
            SiteConstructionStatus {
                phase: start_phase,
                progress: start_progress,
            },
        );

        let block_tiles = tiles.clone();
        let emitter = zone_emitter_for_archetype(ev.archetype);
        // Catalog buildings carry a material bill; logistics fills it and the stage tick gates on it.
        let manifest = ev
            .catalog_id
            .as_deref()
            .and_then(|cid| buildings.as_deref().and_then(|b| b.get(cid)))
            .map_or_else(SiteResourceManifest::default, |def| {
                SiteResourceManifest::for_construction(
                    def.construction_cost,
                    def.construction_materials,
                )
            });
        let manifest = if ev.start_built { manifest.as_built() } else { manifest };
        let mut entity = commands.spawn((
            PlannedSite {
                site_id: id,
                origin: ev.origin,
                footprint: ev.footprint,
                archetype: ev.archetype,
                layer: ev.layer,
                catalog_id: ev.catalog_id.clone(),
                placement: ev.placement.clone(),
            },
            ConstructionSite {
                site_id: id.0,
                owner: ev.owner,
                archetype: ev.archetype,
                phase: start_phase,
                operational_readiness: start_progress,
            },
            SiteStageProgress {
                progress: start_progress,
                ..Default::default()
            },
            SiteFootprint {
                tiles,
                layer: ev.layer,
            },
            manifest,
            SiteNetworkAttachment::default(),
            SiteTerrainValidation::default(),
            SiteOperationalStats::default(),
            SiteConstructionRate::default(),
            emitter,
        ));
        if let Some(doors) = access.entrances {
            entity.insert(doors);
        }
        if let Some(cid) = ev.catalog_id.clone() {
            let instances = buildings.as_deref().map_or(&[][..], |registry| {
                registry.equipment_instances(&cid)
            });
            let mut equipment = crate::construction::studio_equipment_state::StudioEquipmentState::new(instances);
            if let Some(saved) = &ev.equipment_state {
                equipment.restore_condition(saved);
            }
            if !instances.is_empty() {
                entity.insert(equipment);
            }
            entity.insert(BuildingDefinitionRef { catalog_id: cid });
        }
        entity.insert(crate::strategic::SitePackagePin {
            package_revision: ev.package_revision.max(1),
            recall_from: ev.recall_from,
            recall_reason: ev.recall_reason.clone(),
        });
        if let (Some(from_revision), Some(reason)) = (ev.recall_from, ev.recall_reason.clone()) {
            entity.insert(crate::strategic::SiteRecallNote {
                from_revision,
                to_revision: ev.package_revision.max(1),
                reason,
            });
        }
        if let Some(placement) = ev.placement.as_ref() {
            entity.insert((
                SiteWeightedFootprint {
                    weights: placement.weights.clone(),
                },
                BuildingScaleParams {
                    scale_factor: placement.scale_factor,
                    effective_scale: placement.effective_scale,
                },
            ));
        }
        if let Some(request) = crate::construction::procedural_building_request_from_commit(
            id,
            ev.archetype,
            ev.footprint,
            ev.placement.as_ref(),
            ev.catalog_id.as_deref(),
            buildings.as_deref(),
        ) {
            entity.insert(super::components::ProceduralBuildingSpec(request));
        }

        if let Some(cfg) = cfg.as_ref() {
            let coords =
                footprint_affected_chunk_coords(ev.origin, ev.footprint, cfg.cells_per_chunk);
            let affected: HashSet<IVec2> = coords.iter().copied().collect();
            if !affected.is_empty() {
                for (ov, mut mask) in overlays.iter_mut() {
                    if affected.contains(&ov.chunk_coord) {
                        mask.mask |= NETWORK_DIRTY_FLOW;
                    }
                }
            }
            if let Some(preview) = preview_state.as_mut() {
                invalidate_world(
                    InvalidationReason::StrategicInfrastructure,
                    preview,
                    coords.into_iter(),
                );
            }
        }

        if let (Some(districts), Some(blocks)) = (district_book.as_ref(), block_book.as_mut()) {
            crate::strategic::register_site_on_commit(districts, blocks, id, &block_tiles);
        }

        if let (Some(cfg), Some(hydro), Some(coupling)) = (
            cfg.as_ref(),
            hydro_queue.as_mut(),
            hydro_coupling.as_mut(),
        ) {
            crate::construction::emit_site_execute_hydro_dirty(
                hydro,
                coupling,
                id.0,
                ev.origin,
                ev.footprint,
                cfg.cells_per_chunk,
            );
        }
    }
}

pub fn validate_committed_site_terrain_system(mut q: Query<&mut SiteTerrainValidation, With<ConstructionSite>>) {
    let stub = evaluate_site_placement_stubs();
    for mut terrain in &mut q {
        terrain.slope_ok = stub.valid;
        terrain.hydrology_ok = stub.valid;
        terrain.geology_ok = stub.valid;
        terrain.flood_risk = (1.0 - stub.terrain_score).max(0.0);
    }
}

/// When terrain checks pass, move from **Planned** → **UnderConstruction** and seed manifest requirements (stub curve).
pub fn site_advance_planned_to_under_construction_system(
    mut q: Query<(
        &mut ConstructionSite,
        &SiteTerrainValidation,
        &PlannedSite,
        &mut SiteResourceManifest,
    ), Without<SiteStageProgress>>,
    mut book: ResMut<SiteConstructionBook>,
) {
    for (mut site, terrain, planned, mut manifest) in &mut q {
        if site.phase != SiteConstructionPhase::Planned {
            continue;
        }
        if !(terrain.slope_ok && terrain.hydrology_ok && terrain.geology_ok) {
            continue;
        }
        site.phase = SiteConstructionPhase::UnderConstruction;
        site.operational_readiness = 0.0;
        if let Some(st) = book.by_site.get_mut(&planned.site_id) {
            st.phase = SiteConstructionPhase::UnderConstruction;
            st.progress = 0.0;
        }
        if manifest.concrete_required == 0.0
            && manifest.steel_required == 0.0
            && manifest.fuel_required == 0.0
            && manifest.machinery_required == 0.0
        {
            manifest.concrete_required = 100.0;
            manifest.steel_required = 40.0;
            manifest.fuel_required = 20.0;
            manifest.machinery_required = 10.0;
        }
    }
}

#[cfg(test)]
mod studio_frontage_tests {
    //! A promoted studio package in normal play: commit through the funnel at every facing, then
    //! the driveway owner asks for the primary door's approach.
    use super::*;
    use crate::construction::corridor_link::CorridorLinkCommand;
    use crate::construction::driveway::queue_driveways_for_new_sites_system;
    use crate::construction::studio_entrance::{
        promoted_refinery_frontage, DoorLayout, SiteEntrances, StudioEntrances,
    };
    use crate::construction::{
        parametric_placement_snapshot, BuildingFamily, CorridorKind, CorridorNetwork,
        FootprintMatrix,
    };
    use crate::economy::logistics::orders::FactionSlot;
    use crate::infrastructure::RoadTier;
    use crate::strategic::{LayerType, SiteArchetype};

    const CID: &str = "studio_refinery_test";
    const ORIGIN: BuildSiteTile = BuildSiteTile { x: 50, z: 50 };

    #[test]
    fn authored_access_reserves_only_open_tiles_across_commit_demolish_and_restore() {
        use crate::construction::studio_entrance::DoorApproachBook;
        use bevy::ecs::system::SystemState;

        let plan = serde_json::json!({
            "width": 12, "depth": 8, "cells": [{"x": 0, "y": 0}],
            "access": {"version": 1, "lot": [0, 0, 12, 8],
                "doors": [], "ties": [], "routes": [], "pads": [],
                "reserved_open": [[1, 1], [5, 1], [9, 5]]}
        });
        // Tile (0,0) has structure, (1,0) has equipment and (2,1) is fully open.
        let mask = FootprintMatrix { width: 3, depth: 2, cells: vec![1, 1, 0, 0, 0, 0] };
        let expected = [
            [(2, 1), (0, 2), (0, 0), (1, 0)],
            [(0, 1), (0, 0), (2, 0), (1, 2)],
        ];
        for mirror in [false, true] {
            for turns in 0..4u8 {
                let mut entrances = StudioEntrances::default();
                entrances.0.insert(CID.into(), DoorLayout::parse(plan.clone()).unwrap());
                let mut app = App::new();
                app.init_resource::<SiteConstructionBook>()
                    .init_resource::<SiteIdIssuer>()
                    .init_resource::<TileOccupationBook>()
                    .init_resource::<DoorApproachBook>()
                    .insert_resource(entrances)
                    .add_message::<CommitConstructionSiteEvent>()
                    .add_systems(Update, commit_construction_site_system);
                let (width, depth) = if turns % 2 == 0 { (3, 2) } else { (2, 3) };
                let footprint = FootprintTiles { width, depth };
                let placement = parametric_placement_snapshot(
                    &mask, BuildingFamily::Industry, ORIGIN, turns, mirror, None,
                );
                let occupied: Vec<_> = placement.weights.iter().map(|&(tile, _)| tile).collect();
                let (x, z) = expected[mirror as usize][usize::from(turns)];
                let court = IVec2::new(ORIGIN.x as i32 + x, ORIGIN.z as i32 + z);
                let preview = crate::construction::resolve_site_access(
                    Some(app.world().resource::<StudioEntrances>()),
                    Some(CID), ORIGIN, footprint, turns, mirror, &occupied,
                ).unwrap();
                assert_eq!(preview.reserved_tiles, [court]);
                let mut road = CorridorNetwork::default();
                road.add_segment(CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 },
                    BuildSiteTile { x: court.x as u32 - 1, z: court.y as u32 },
                    BuildSiteTile { x: court.x as u32 + 1, z: court.y as u32 },
                ).expect("road crosses intended reservation");
                assert!(preview.conflict(&occupied, 0,
                    Some(app.world().resource::<DoorApproachBook>()), None, Some(&road),
                ).is_some());

                let event = CommitConstructionSiteEvent {
                    site_id: SiteId::UNASSIGNED,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    origin: ORIGIN,
                    footprint,
                    layer: LayerType::Surface,
                    catalog_id: Some(CID.into()),
                    placement: Some(placement),
                    start_built: false,
                    package_revision: 0,
                    recall_from: None,
                    recall_reason: None,
                    equipment_state: None,
                };
                app.insert_resource(road);
                app.world_mut().write_message(event.clone());
                app.update();
                assert!(app.world().resource::<SiteConstructionBook>().by_site.is_empty());
                assert!(app.world().resource::<DoorApproachBook>().reserved_by(court).is_none());
                let _ = app.world_mut().remove_resource::<CorridorNetwork>();

                app.world_mut().write_message(event.clone());
                app.update();
                let reservation = app.world().resource::<DoorApproachBook>();
                let site = reservation.reserved_by(court).expect("court reserved");
                assert!(occupied.iter().all(|&tile| reservation.reserved_by(tile).is_none()));
                assert_eq!(app.world().resource::<TileOccupationBook>().weight_at(court), 0.0);

                let world = app.world_mut();
                type Sites<'w, 's> = Query<'w, 's, (
                    Entity, &'static ConstructionSite, &'static PlannedSite,
                    &'static SiteFootprint, Option<&'static BuildingDefinitionRef>,
                )>;
                let mut state: SystemState<(Commands, Sites, ResMut<TileOccupationBook>)> =
                    SystemState::new(world);
                let (mut commands, sites, mut occupation) = state.get_mut(world).unwrap();
                let tile = occupied[0];
                let (count, mut restored) = crate::construction::execute_demolish_at_tile(
                    &mut commands, BuildSiteTile { x: tile.x as u32, z: tile.y as u32 },
                    &sites, Some(&mut *occupation), None, false, None,
                    crate::construction::destruction::DestroyCause::PlayerDemolish,
                );
                assert_eq!(count, 1);
                state.apply(world);
                assert!(world.resource::<DoorApproachBook>().reserved_by(court).is_none());
                world.write_message(restored.pop().expect("site restore event"));
                app.update();
                assert_eq!(app.world().resource::<DoorApproachBook>().reserved_by(court), Some(site));
            }
        }
    }

    /// Rotated footprint, plus the world tile a single local tile `(x, z)` of the unrotated 4 x 3
    /// plan lands on under the commit transform.
    fn rotated_tile(turns: u8, x: u32, z: u32) -> IVec2 {
        let mut cells = vec![0u8; 12];
        cells[(z * 4 + x) as usize] = 1;
        let m = FootprintMatrix { width: 4, depth: 3, cells };
        parametric_placement_snapshot(&m, BuildingFamily::Industry, ORIGIN, turns, false, None).weights[0].0
    }

    fn commit_and_drive(turns: u8, road: (BuildSiteTile, BuildSiteTile)) -> (App, Entity) {
        let mut app = App::new();
        let mut entrances = StudioEntrances::default();
        entrances
            .0
            .insert(CID.into(), DoorLayout::parse(promoted_refinery_frontage()).unwrap());
        let mut net = CorridorNetwork::default();
        net.add_segment(CorridorKind::Road { tier: RoadTier::Gravel, lanes: 1 }, road.0, road.1)
            .expect("street");
        app.init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<TileOccupationBook>()
            .init_resource::<crate::construction::studio_entrance::DoorApproachBook>()
            .insert_resource(entrances)
            .insert_resource(net)
            .add_message::<CommitConstructionSiteEvent>()
            .add_message::<CorridorLinkCommand>()
            .add_systems(
                Update,
                (commit_construction_site_system, queue_driveways_for_new_sites_system).chain(),
            );
        let owner = app.world_mut().spawn(FactionSlot(3)).id();
        let full = FootprintMatrix { width: 4, depth: 3, cells: vec![1; 12] };
        let placement =
            parametric_placement_snapshot(&full, BuildingFamily::Industry, ORIGIN, turns, false, None);
        let footprint = if turns % 2 == 0 {
            FootprintTiles { width: 4, depth: 3 }
        } else {
            FootprintTiles { width: 3, depth: 4 }
        };
        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner,
            archetype: SiteArchetype::Factory,
            origin: ORIGIN,
            footprint,
            layer: LayerType::Surface,
            catalog_id: Some(CID.into()),
            placement: Some(placement),
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        app.update();
        let world = app.world_mut();
        let site = world
            .query_filtered::<Entity, With<SiteEntrances>>()
            .single(world)
            .expect("committed studio site carries its doors");
        (app, site)
    }

    #[test]
    fn studio_refinery_doors_land_on_the_rotated_street_edge_and_driveway_targets_the_primary() {
        // Street road six tiles out from each facing's street edge (+Z, -X, -Z, +X).
        let roads = [
            ((30, 59), (80, 59)),
            ((43, 30), (43, 80)),
            ((30, 43), (80, 43)),
            ((59, 30), (59, 80)),
        ];
        for turns in 0..4u8 {
            let ((ax, az), (bx, bz)) = roads[turns as usize];
            let (mut app, site) = commit_and_drive(
                turns,
                (BuildSiteTile { x: ax, z: az }, BuildSiteTile { x: bx, z: bz }),
            );
            let doors = app.world().get::<SiteEntrances>(site).unwrap();
            let facing = [Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X][turns as usize];
            assert_eq!(doors.facing, facing, "turns {turns}");
            assert_eq!(doors.spans.len(), 2, "both street doors reserved, turns {turns}");
            // Each span is half a tile (2 bays) on the outer face of the rotated street tile that
            // carries its door: local tile column 1 (bays 4..6) and 2 (bays 10..12), row 2.
            for (span, col) in doors.spans.iter().zip([1u32, 2]) {
                let tile = rotated_tile(turns, col, 2).as_vec2() + Vec2::splat(0.5);
                let mid = (span[0] + span[1]) * 0.5;
                assert!((span[0].distance(span[1]) - 0.5).abs() < 1e-5, "turns {turns}: {span:?}");
                assert!(
                    ((mid - tile).dot(facing) - 0.5).abs() < 1e-5,
                    "turns {turns}: span {span:?} not on the street face of tile {tile}"
                );
                assert!((mid - tile).perp_dot(facing).abs() < 0.5, "turns {turns}: {span:?} off tile {tile}");
            }
            // Approach: the tile just outside the primary (bay 5) door.
            let approach = doors.approach().expect("primary legacy door approach");
            let painted = doors.approaches();
            assert_eq!(painted.len(), 2, "turns {turns}: one approach per door span");
            assert_eq!(approach, rotated_tile(turns, 1, 2).as_vec2() + Vec2::splat(0.5) + facing, "turns {turns}");
            let sent: Vec<_> = app
                .world_mut()
                .resource_mut::<Messages<CorridorLinkCommand>>()
                .drain()
                .collect();
            assert_eq!(sent.len(), 1, "turns {turns}: {sent:?}");
            let CorridorLinkCommand::Driveway { owner_slot, from, to, painted_approaches, .. } = sent[0].clone() else {
                panic!("expected a driveway, turns {turns}: {sent:?}");
            };
            assert_eq!(owner_slot, 3);
            assert_eq!(from, approach, "turns {turns}: driveway leaves the primary door");
            assert_eq!(painted_approaches, painted, "turns {turns}: both doors ride the request");
            // Straight out along the facing to the street road.
            assert!((to - from).perp_dot(facing).abs() < 1e-4, "turns {turns}: {from} -> {to}");
            assert!(((to - from).dot(facing) - 6.0).abs() < 1e-4, "turns {turns}: {from} -> {to}");
        }
    }

    #[test]
    fn neighbour_cannot_cover_a_reserved_door_approach() {
        let (mut app, site) = commit_and_drive(0, (BuildSiteTile { x: 30, z: 59 }, BuildSiteTile { x: 80, z: 59 }));
        let approach = app.world().get::<SiteEntrances>(site).unwrap().approach_tiles()[0];
        let owner = app.world_mut().spawn(FactionSlot(3)).id();
        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile {
                x: approach.x as u32,
                z: approach.y as u32,
            },
            footprint: FootprintTiles { width: 1, depth: 1 },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        app.update();
        let count = app
            .world_mut()
            .query::<&ConstructionSite>()
            .iter(app.world())
            .count();
        assert_eq!(count, 1, "a neighbour must not occupy the door approach");
        assert!(
            app.world()
                .resource::<crate::construction::studio_entrance::DoorApproachBook>()
                .reserved_by(approach)
                .is_some()
        );
    }
}

#[cfg(test)]
mod load_occupation_tests {
    use super::*;
    use crate::construction::{parametric_placement_snapshot, BuildingFamily, FootprintMatrix};
    use crate::strategic::site::tile_occupation::TileOccupationBook;
    use crate::strategic::site::voxel_occupation::{
        VoxelOccupationBook, VoxelOccupationCellRecord, VoxelOccupationConfig, VoxelOccupationSnapshot,
        VOXEL_OCCUPATION_SNAPSHOT_SCHEMA_V1,
    };
    use crate::strategic::{LayerType, SiteArchetype};

    fn restore_app() -> App {
        let mut app = App::new();
        app.init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<TileOccupationBook>()
            .init_resource::<VoxelOccupationBook>()
            .init_resource::<VoxelOccupationConfig>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, commit_construction_site_system);
        app
    }

    fn placement() -> crate::strategic::CommittedPlacementSnapshot {
        let full = FootprintMatrix { width: 1, depth: 1, cells: vec![1] };
        parametric_placement_snapshot(
            &full,
            BuildingFamily::Industry,
            BuildSiteTile { x: 4, z: 7 },
            0,
            false,
            None,
        )
    }

    fn commit(app: &mut App, site_id: SiteId) {
        let placement = placement();
        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 4, z: 7 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: Some(placement),
            start_built: true,
            package_revision: 1,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        app.update();
    }

    fn site_count(app: &mut App) -> usize {
        app.world_mut().query::<&ConstructionSite>().iter(app.world()).count()
    }

    #[test]
    fn restored_site_reclaims_its_hydrated_occupation() {
        let mut app = restore_app();
        let tile = placement().weights[0].0;
        app.world_mut().resource_mut::<VoxelOccupationBook>().apply_snapshot(&VoxelOccupationSnapshot {
            schema_version: VOXEL_OCCUPATION_SNAPSHOT_SCHEMA_V1,
            cells: vec![VoxelOccupationCellRecord {
                x: tile.x,
                y: tile.y,
                layer_index: 0,
                weight: 1.0,
                z_layers: 1,
                site_id: Some(4),
                corridor_reserve: false,
            }],
        });
        let voxel = app.world().resource::<VoxelOccupationBook>().clone();
        app.world_mut().resource_mut::<TileOccupationBook>().replace_from_voxel(&voxel);

        commit(&mut app, SiteId(4));
        assert_eq!(site_count(&mut app), 1);
        let weight = app.world().resource::<VoxelOccupationBook>().weight_at(tile);
        assert!((weight - 1.0).abs() < 1e-4, "restored weight {weight}");

        commit(&mut app, SiteId(5));
        assert_eq!(site_count(&mut app), 1, "another site must still be refused on the restored tile");
    }
}
