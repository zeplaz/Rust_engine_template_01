//! `ScenarioStep::PlaceCorridor` (PLAN-ROADS-v1 RD-6): a scripted player draws a path with the
//! corridor tool. Same checks ([`check_corridor_path`]) and the same commit
//! ([`commit_corridor_path_for`]) as a click-drawn path, so captures test what players get. Each run is
//! logged in [`CorridorPlacementLog`] for the `roads` dump section.

use bevy::prelude::*;

use crate::construction::corridor_tool::{
    check_corridor_path, commit_corridor_path_for, summarize_path, CorridorToolKind, StretchVerdict,
};
use crate::construction::terrain_conform::{live_height_grid_ready, sample_height_norm};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::construction::corridor_link::{CorridorLinkRequest, LinkKind};
use crate::construction::{ConstructionPlanQueue, CorridorNetwork};
use crate::construction::land_clearing::{box_tiles, clear_box, LandClearingRequest};
use crate::economy::logistics::orders::OwnerId;
use crate::infrastructure::RoadTier;
use crate::systems::water::WaterTileProbe;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;

/// One scripted placement and what the tool made of it.
#[derive(Clone, Debug, PartialEq)]
pub struct CorridorPlacementRecord {
    pub kind: String,
    pub stretches: Vec<String>,
    pub queued: usize,
    pub length_m: f32,
    /// Wall time of the stretch checks (µs): the live preview runs the same per frame.
    pub check_us: u128,
}

/// Scripted placements this run. Sole writer: [`run_place_corridor_step_system`].
#[derive(Resource, Clone, Debug, Default)]
pub struct CorridorPlacementLog(pub Vec<CorridorPlacementRecord>);

/// `dirt` / `gravel` / `paved` / `concrete` / `motorway` / `rail` / `firebreak`.
#[must_use]
pub fn corridor_kind_from_name(name: &str) -> Option<CorridorToolKind> {
    match name.trim().to_ascii_lowercase().as_str() {
        "rail" => Some(CorridorToolKind::Rail),
        "firebreak" => Some(CorridorToolKind::Firebreak),
        other => RoadTier::from_profile_id(&format!("road_{other}")).map(CorridorToolKind::Road),
    }
}

/// Runs a front `PlaceCorridor` step: check, commit, log, pop.
pub fn run_place_corridor_step_system(
    mut host: ResMut<EngineScriptHost>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    water: WaterTileProbe,
    roads: Option<Res<CorridorNetwork>>,
    queue: Option<ResMut<ConstructionPlanQueue>>,
    mut links: MessageWriter<crate::construction::CorridorLinkCommand>,
    mut log: ResMut<CorridorPlacementLog>,
) {
    let Some(ScenarioStep::PlaceCorridor { kind, points, assist, owner }) = host.pending_steps.front() else {
        return;
    };
    // Wait until terrain, water, the network and the plan queue can answer.
    let (Some(params), Some(roads), Some(mut queue)) = (params, roads, queue) else {
        return;
    };
    if !live_height_grid_ready(heights.as_deref()) || !water.ready() {
        return;
    }
    let (name, pts, assist, owner_slot) = (kind.clone(), points.clone(), *assist, *owner);
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    let Some(kind) = corridor_kind_from_name(&name) else {
        host.execution_log.push(format!("PlaceCorridor: unknown kind {name:?}"));
        return;
    };
    let mut path: Vec<Vec2> = pts.iter().map(|p| Vec2::new(p.tile_x as f32 + 0.5, p.tile_z as f32 + 0.5)).collect();
    let params = params.as_ref();
    let grid = heights.as_deref();
    let ground = |p: Vec2| sample_height_norm(p.x, p.y, params, grid) * params.elevation_range_m;
    let wet = |t: IVec2| water.depth_m(t);
    if assist && path.len() >= 2 {
        let map = UVec2::new(params.width, params.height);
        let mut routed = vec![path[0]];
        for w in path.windows(2) {
            match crate::construction::corridor_tool::assist_route(w[0], w[1], kind, &ground, &wet, roads.as_ref(), map) {
                Some(rest) => routed.extend(rest),
                None => routed.push(w[1]),
            }
        }
        // Collapse assist duplicates so check never invents "too short" ghost stretches.
        let mut cleaned = vec![routed[0]];
        for &p in routed.iter().skip(1) {
            if cleaned.last().is_some_and(|q| q.distance(p) >= 0.5) {
                cleaned.push(p);
            }
        }
        path = cleaned;
    }
    let started = std::time::Instant::now();
    let checks = check_corridor_path(&path, kind, &ground, &wet, roads.as_ref(), UVec2::new(params.width, params.height));
    let check_us = started.elapsed().as_micros();
    let queued = commit_corridor_path_for(&checks, kind, &mut queue, owner_slot);
    if let (Some(first), Some(last)) = (path.first(), path.last()) {
        let link_kind = match kind {
            CorridorToolKind::Road(t) => Some(LinkKind::Road(t)),
            CorridorToolKind::Rail => Some(LinkKind::Rail),
            CorridorToolKind::Firebreak => None,
        };
        if let Some(lk) = link_kind {
            links.write(crate::construction::CorridorLinkCommand::NotePlacementGaps {
                owner_slot,
                kind: lk,
                from: *first,
                to: *last,
                checks: checks.clone(),
                queued: queued as u32,
            });
        }
    }
    let summary = summarize_path(&checks, kind);
    let stretches = checks
        .iter()
        .map(|c| match &c.verdict {
            StretchVerdict::Ok => format!("{:.0} m ok", c.length_m),
            StretchVerdict::Works(w) => format!("{:.0} m works: {}", c.length_m, w.join(", ")),
            StretchVerdict::Blocked(why) => format!("{:.0} m blocked: {why}", c.length_m),
        })
        .collect::<Vec<_>>();
    host.execution_log.push(format!("PlaceCorridor {name}: {queued} stretch(es) queued; {}", stretches.join(" | ")));
    let rec = CorridorPlacementRecord { kind: name, stretches, queued, length_m: summary.length_m, check_us };
    log.0.push(rec);
}

/// Front `LinkCorridor` → [`CorridorLinkRequest`] (assist/retry owned by CorridorLinkBook).
pub fn run_link_corridor_step_system(
    mut host: ResMut<EngineScriptHost>,
    mut requests: MessageWriter<CorridorLinkRequest>,
) {
    let Some(ScenarioStep::LinkCorridor { kind, from, to }) = host.pending_steps.front() else {
        return;
    };
    let name = kind.clone();
    let (fx, fz, tx, tz) = (from.tile_x, from.tile_z, to.tile_x, to.tile_z);
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    let Some(tool) = corridor_kind_from_name(&name) else {
        host.execution_log
            .push(format!("LinkCorridor: unknown kind {name:?}"));
        return;
    };
    let link_kind = match tool {
        CorridorToolKind::Road(t) => LinkKind::Road(t),
        CorridorToolKind::Rail => LinkKind::Rail,
        CorridorToolKind::Firebreak => {
            host.execution_log
                .push("LinkCorridor: firebreak not supported — use PlaceCorridor".into());
            return;
        }
    };
    let from = Vec2::new(fx as f32 + 0.5, fz as f32 + 0.5);
    let to = Vec2::new(tx as f32 + 0.5, tz as f32 + 0.5);
    requests.write(CorridorLinkRequest {
        owner_slot: 0,
        kind: link_kind,
        from,
        to,
    });
    host.execution_log.push(format!(
        "LinkCorridor {name}: intent ({fx},{fz}) → ({tx},{tz})"
    ));
}

/// Front `ClearArea` → the order the Clear area tool gives. Waits until the trees have grown in:
/// before that nothing stands there and the order would be empty.
pub fn run_clear_area_step_system(
    mut host: ResMut<EngineScriptHost>,
    stands: Query<&crate::systems::ecology::ChunkCellStand>,
    mut requests: MessageWriter<LandClearingRequest>,
) {
    let Some(ScenarioStep::ClearArea { from, to }) = host.pending_steps.front() else {
        return;
    };
    if stands.is_empty() || stands.iter().any(|s| !s.is_seeded()) {
        return;
    }
    let tile = |t: &super::scenario_steps::ScenarioWorldTile| IVec2::new(t.tile_x as i32, t.tile_z as i32);
    let area = clear_box(tile(from), tile(to));
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
    requests.write(LandClearingRequest::Start { tiles: box_tiles(area).collect(), owner: OwnerId::PLAYER });
    host.execution_log.push(format!("ClearArea: {} to {}", area.0, area.1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_map_to_tiers_and_rail() {
        assert_eq!(corridor_kind_from_name("Gravel"), Some(CorridorToolKind::Road(RoadTier::Gravel)));
        assert_eq!(corridor_kind_from_name("motorway"), Some(CorridorToolKind::Road(RoadTier::Motorway)));
        assert_eq!(corridor_kind_from_name("rail"), Some(CorridorToolKind::Rail));
        assert_eq!(corridor_kind_from_name("street"), None);
    }
}
