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
use crate::economy::activation::BuildingDefinitionRef;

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

fn footprint_tiles(origin: BuildSiteTile, fp: FootprintTiles) -> Vec<IVec2> {
    let ox = origin.x as i32;
    let oz = origin.z as i32;
    let mut tiles = Vec::with_capacity((fp.width * fp.depth) as usize);
    for dz in 0..fp.depth {
        for dx in 0..fp.width {
            tiles.push(IVec2::new(ox + dx as i32, oz + dz as i32));
        }
    }
    tiles
}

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
}

/// Overlay / preview / hydro writers for site commit.
#[derive(SystemParam)]
pub struct SiteCommitSideEffects<'w, 's> {
    overlays: Query<'w, 's, (&'static ChunkStrategicOverlay, &'static mut NetworkDirtyMask)>,
    preview_state: Option<ResMut<'w, WorldPreviewState>>,
    hydro_queue: Option<ResMut<'w, crate::substrate::hydrology::HydrologyEventQueue>>,
    hydro_coupling:
        Option<ResMut<'w, crate::substrate::hydrology::HydrologyConstructionCouplingStats>>,
}

/// Settlement / building / water reads for site commit.
#[derive(SystemParam)]
pub struct SiteCommitSettlement<'w> {
    district_book: Option<Res<'w, super::super::settlement::DistrictBook>>,
    block_book: Option<ResMut<'w, super::super::settlement::BlockBook>>,
    buildings: Option<Res<'w, crate::construction::building_definitions::BuildingDefinitionRegistry>>,
    water: crate::systems::water::WaterTileProbe<'w>,
}

pub fn commit_construction_site_system(
    mut commands: Commands,
    mut reader: MessageReader<CommitConstructionSiteEvent>,
    books: SiteCommitBooks,
    side: SiteCommitSideEffects,
    settlement: SiteCommitSettlement,
) {
    let SiteCommitBooks {
        mut book,
        mut issuer,
        mut occupation_book,
        mut voxel_occupation,
        voxel_occupation_cfg,
        cfg,
    } = books;
    let SiteCommitSideEffects {
        mut overlays,
        mut preview_state,
        mut hydro_queue,
        mut hydro_coupling,
    } = side;
    let SiteCommitSettlement {
        district_book,
        mut block_book,
        buildings,
        water,
    } = settlement;

    for ev in reader.read() {
        let tiles = footprint_tiles(ev.origin, ev.footprint);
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
                    continue;
                };
                if !voxel.can_apply_weights(&placement.weights) {
                    warn!(
                        "commit_construction_site: voxel occupation overlap/reserve rejected at {:?}",
                        placement.origin
                    );
                    continue;
                }
            } else {
                let Some(occ) = occupation_book.as_mut() else {
                    warn!(
                        "commit_construction_site: parametric placement without TileOccupationBook at {:?}",
                        placement.origin
                    );
                    continue;
                };
                if !occ.can_apply(&placement.weights) {
                    warn!(
                        "commit_construction_site: weighted overlap rejected at {:?}",
                        placement.origin
                    );
                    continue;
                }
            }
        }

        let id = if ev.site_id == SiteId::UNASSIGNED {
            issuer.next()
        } else {
            ev.site_id
        };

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

        let tiles = footprint_tiles(ev.origin, ev.footprint);
        let block_tiles = tiles.clone();
        let emitter = zone_emitter_for_archetype(ev.archetype);
        // Catalog buildings carry a material bill; logistics fills it and the stage tick gates on it.
        let manifest = ev
            .catalog_id
            .as_deref()
            .and_then(|cid| buildings.as_deref().and_then(|b| b.get(cid)))
            .map_or_else(SiteResourceManifest::default, |def| {
                SiteResourceManifest::bill_for_construction_cost(def.construction_cost)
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
        if let Some(cid) = ev.catalog_id.clone() {
            entity.insert(BuildingDefinitionRef { catalog_id: cid });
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
