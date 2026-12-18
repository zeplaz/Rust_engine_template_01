//! Construction / site planning — uses [`evaluate_site_placement_in_world`](crate::strategic::evaluate_site_placement_in_world); no bypass.

use bevy::prelude::*;

use crate::construction::{
    apply_deployable_staging_gate_archetype, enqueue_deployable_staging_debit_for_archetype,
    note_ai_commit_gated, CorridorNetwork,
};
use crate::economy::logistics::{InTransitLedger, PendingSiteStagingDebits, SiteStagingStock};
use crate::strategic::{
    evaluate_site_placement_in_world, BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles,
    LayerType, PlacementWorldContext, SiteArchetype, SiteId,
};
use crate::terrain::generation::WorldGenDenseTerrainCache;

#[derive(Resource, Clone, Copy, Debug)]
pub struct ConstructionAiOwner(pub Entity);

#[derive(Resource, Clone, Debug)]
pub struct ConstructionAiConfig {
    /// When true, periodically commits a probe [`CommitConstructionSiteEvent`] if validation passes.
    pub enabled: bool,
    pub frames_between_probes: u32,
    pub origin_tile: BuildSiteTile,
    pub archetype: SiteArchetype,
    /// Inclusive tile radius around [`Self::origin_tile`] evaluated each probe.
    pub search_radius: i32,
    /// Footprint for deployable / site probes (defaults 1×1; set for DragonTeeth/Minefield).
    pub footprint: FootprintTiles,
}

impl Default for ConstructionAiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            frames_between_probes: 480,
            origin_tile: BuildSiteTile { x: 4, z: 4 },
            archetype: SiteArchetype::FuelDepot,
            search_radius: 2,
            footprint: FootprintTiles { width: 1, depth: 1 },
        }
    }
}

#[derive(Resource, Default)]
struct ConstructionAiCandidate {
    frame: u32,
    origin: Option<BuildSiteTile>,
}

fn construction_ai_pick_candidate_system(
    cfg: Res<ConstructionAiConfig>,
    mut candidate: ResMut<ConstructionAiCandidate>,
    overlay: Query<&crate::strategic::ChunkStrategicOverlay>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    corridors: Option<Res<CorridorNetwork>>,
    staging: Option<Res<SiteStagingStock>>,
    pending_staging: Option<Res<PendingSiteStagingDebits>>,
    ledger: Option<Res<InTransitLedger>>,
) {
    candidate.origin = None;
    if !cfg.enabled {
        return;
    }
    candidate.frame = candidate.frame.wrapping_add(1);
    if !candidate.frame.is_multiple_of(cfg.frames_between_probes.max(1)) {
        return;
    }

    let fp = cfg.footprint;
    let r = cfg.search_radius.max(0);
    let mut best: Option<(BuildSiteTile, f32)> = None;
    let world = PlacementWorldContext::with_world(dense.as_deref(), corridors.as_deref());

    for dz in -r..=r {
        for dx in -r..=r {
            let xi = cfg.origin_tile.x as i32 + dx;
            let zi = cfg.origin_tile.z as i32 + dz;
            if xi < 0 || zi < 0 {
                continue;
            }
            let origin = BuildSiteTile {
                x: xi as u32,
                z: zi as u32,
            };
            let mut report = evaluate_site_placement_in_world(origin, fp, &overlay, world);
            // COD-DEPLOYABLE-PLACE-001 — same staging gate as player place (no AI bypass).
            if let (Some(staging), Some(pending), Some(ledger)) = (
                staging.as_deref(),
                pending_staging.as_deref(),
                ledger.as_deref(),
            ) {
                apply_deployable_staging_gate_archetype(
                    cfg.archetype,
                    fp,
                    staging,
                    pending,
                    ledger,
                    &mut report,
                );
            } else if matches!(
                cfg.archetype,
                SiteArchetype::DragonTeeth | SiteArchetype::Minefield
            ) {
                report.allows_commit = false;
            }
            if !report.allows_commit {
                if matches!(
                    cfg.archetype,
                    SiteArchetype::DragonTeeth | SiteArchetype::Minefield
                ) {
                    note_ai_commit_gated();
                }
                continue;
            }
            let score = report.terrain_score + report.logistics_score + report.strategic_score;
            if best.as_ref().is_none_or(|(_, s)| score > *s) {
                best = Some((origin, score));
            }
        }
    }

    candidate.origin = best.map(|(o, _)| o);
}

fn construction_ai_commit_candidate_system(
    cfg: Res<ConstructionAiConfig>,
    owner: Res<ConstructionAiOwner>,
    mut candidate: ResMut<ConstructionAiCandidate>,
    mut writer: MessageWriter<CommitConstructionSiteEvent>,
    staging: Option<Res<SiteStagingStock>>,
    mut pending_staging: Option<ResMut<PendingSiteStagingDebits>>,
) {
    let Some(origin) = candidate.origin.take() else {
        return;
    };
    let fp = cfg.footprint;

    // Enqueue staging debit before the sole commit funnel (FreightDispatch applies try_debit).
    if let (Some(staging), Some(pending)) = (staging.as_deref(), pending_staging.as_deref_mut()) {
        if enqueue_deployable_staging_debit_for_archetype(cfg.archetype, fp, staging, pending)
            .is_err()
        {
            return;
        }
    } else if matches!(
        cfg.archetype,
        SiteArchetype::DragonTeeth | SiteArchetype::Minefield
    ) {
        note_ai_commit_gated();
        return;
    }

    writer.write(CommitConstructionSiteEvent {
        site_id: SiteId::UNASSIGNED,
        owner: owner.0,
        archetype: cfg.archetype,
        origin,
        footprint: fp,
        layer: LayerType::Surface,
        catalog_id: None,
        placement: None,
        start_built: false,
        package_revision: 0,
        recall_from: None,
        recall_reason: None,
        equipment_state: None,
    });
}

pub struct ConstructionAiPlugin;

impl Plugin for ConstructionAiPlugin {
    fn build(&self, app: &mut App) {
        let owner = app.world_mut().spawn_empty().id();
        app.insert_resource(ConstructionAiOwner(owner))
            .init_resource::<ConstructionAiConfig>()
            .init_resource::<ConstructionAiCandidate>()
            .init_resource::<crate::economy::logistics::intent_draw::AiConstructionIntent>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(
                Update,
                (
                    construction_ai_pick_candidate_system,
                    construction_ai_commit_candidate_system,
                    crate::economy::logistics::intent_draw::record_ai_construction_intent_system,
                )
                    .chain(),
            );
    }
}
