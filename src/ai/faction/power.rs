//! AI factions grow their own power grid as they build. Every [`AI_POWER_INTERVAL_STEPS`] sim
//! steps each enabled faction takes at most one step, through the same funnels a player uses
//! (billed to the faction, built by its trucks):
//!
//! 1. Its buildings draw power but it has no plant: commit one ([`AI_PLANT_CATALOG`]) beside
//!    them (from its first power-drawing building, [`AI_PLANT_MIN_LOADS`]).
//! 2. Otherwise the next step of [`plan_power_hookup`]: a substation beside an unwired load, the
//!    HV feeder from the nearest plant to it, or the LV drop to the load.
//!
//! A step whose works are still being hauled is not repeated: a line touching the footprint
//! counts as wired and a committed substation counts as a yard. Nothing here runs at map
//! generation; a fresh map has no grid until someone builds one.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::FactionAiController;
use crate::construction::{
    hookup_commands, place_site_beside, plan_power_hookup, HookupAction, HookupTuning, HookupView,
    PowerHookupInputs, PowerLineRequest, PowerLineSource, SUBSTATION_CATALOG,
};
use crate::strategic::{BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteId};
use crate::systems::sim_control::SimStepClock;

/// Sim steps between a faction's power decisions.
pub const AI_POWER_INTERVAL_STEPS: u64 = 120;
/// Plant an AI faction builds for its first grid.
pub const AI_PLANT_CATALOG: &str = "utilities_coal_plant";
/// Power-drawing buildings a faction has before it builds a plant for them.
pub const AI_PLANT_MIN_LOADS: usize = 1;

/// One power decision.
#[derive(Clone, Debug, PartialEq)]
pub enum PowerStep {
    /// Commit a plant with this origin tile.
    BuildPlant { origin_tile: UVec2 },
    /// A grid step from the hookup planner.
    Hookup(HookupAction),
}

/// The faction's next power step, if any.
#[must_use]
pub fn plan_power_step(view: &HookupView, plants_any_phase: usize, plant_tiles: UVec2, t: &HookupTuning) -> Option<PowerStep> {
    if view.plants.is_empty() {
        if plants_any_phase > 0 || view.loads.len() < AI_PLANT_MIN_LOADS {
            return None; // one is being built, or nothing worth a plant yet
        }
        // Beside the load nearest the loads' centroid, on its outward side.
        let centroid = view.loads.iter().map(|l| l.site.centre()).sum::<Vec2>() / view.loads.len() as f32;
        let anchor = view.loads.iter().min_by(|a, b| a.site.distance(centroid).total_cmp(&b.site.distance(centroid)))?;
        let outward = anchor.site.centre() * 2.0 - centroid + Vec2::X;
        let (origin_tile, _) = place_site_beside(&anchor.site, outward, plant_tiles, t.yard_gap_m * 2.0, view, &[])?;
        return Some(PowerStep::BuildPlant { origin_tile });
    }
    plan_power_hookup(view, t).into_iter().next().map(PowerStep::Hookup)
}

/// Each enabled AI faction takes at most one power step per [`AI_POWER_INTERVAL_STEPS`].
pub fn ai_power_grid_system(
    clock: Option<Res<SimStepClock>>,
    controllers: Query<(Entity, &FactionAiController)>,
    inputs: PowerHookupInputs,
    mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>,
    mut lines: Option<ResMut<Messages<PowerLineRequest>>>,
    mut last: Local<BTreeMap<u8, u64>>,
) {
    let Some(clock) = clock else {
        return;
    };
    let tuning = HookupTuning { yard_tiles: inputs.yard_tiles(HookupTuning::default().yard_tiles), ..Default::default() };
    for (owner, c) in &controllers {
        if !c.enabled {
            continue;
        }
        // Stagger factions so they do not all plan in the same step.
        let due = last
            .get(&c.slot)
            .map_or(clock.steps >= 60 + u64::from(c.slot) * 11, |s| clock.steps >= s + AI_POWER_INTERVAL_STEPS);
        if !due {
            continue;
        }
        last.insert(c.slot, clock.steps);
        let view = inputs.view(owner, |_| true);
        let plants_any_phase = inputs.plants_owned(owner);
        let Some(step) = plan_power_step(&view, plants_any_phase, inputs.footprint_tiles(AI_PLANT_CATALOG, UVec2::new(4, 4)), &tuning) else {
            continue;
        };
        info!(target: "ai::power", slot = c.slot, ?step, "AI power step");
        match step {
            PowerStep::BuildPlant { origin_tile } => {
                let fp = inputs.footprint_tiles(AI_PLANT_CATALOG, UVec2::new(4, 4));
                let Some(commits) = commits.as_deref_mut() else { continue };
                commits.write(CommitConstructionSiteEvent {
                    site_id: SiteId::UNASSIGNED,
                    owner,
                    archetype: inputs.archetype_of(AI_PLANT_CATALOG),
                    origin: BuildSiteTile { x: origin_tile.x, z: origin_tile.y },
                    footprint: FootprintTiles { width: fp.x, depth: fp.y },
                    layer: LayerType::Surface,
                    catalog_id: Some(AI_PLANT_CATALOG.into()),
                    placement: None,
                    start_built: false,
                });
            }
            PowerStep::Hookup(action) => {
                let (sites, reqs) = hookup_commands(
                    &[action],
                    owner,
                    c.slot,
                    PowerLineSource::Ai,
                    tuning.yard_tiles,
                    inputs.archetype_of(SUBSTATION_CATALOG),
                );
                if let Some(commits) = commits.as_deref_mut() {
                    commits.write_batch(sites);
                }
                if let Some(lines) = lines.as_deref_mut() {
                    lines.write_batch(reqs);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{GridLoad, GridSite};
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

    fn load(id: u64, tx: f32, tz: f32) -> GridLoad {
        let lo = Vec2::new(tx, tz) * TILE_METRES_GAMEPLAY;
        GridLoad { site: GridSite { id, lo, hi: lo + Vec2::splat(3.0 * TILE_METRES_GAMEPLAY) }, mw: 0.5, attached: false }
    }

    #[test]
    fn a_faction_builds_a_plant_for_its_first_load_and_only_once() {
        let t = HookupTuning::default();
        let mut v = HookupView::default();
        assert_eq!(plan_power_step(&v, 0, UVec2::new(4, 4), &t), None, "nothing draws power yet");
        v.loads.push(load(2, 46.0, 40.0));
        assert!(matches!(plan_power_step(&v, 0, UVec2::new(4, 4), &t), Some(PowerStep::BuildPlant { .. })));
        assert_eq!(plan_power_step(&v, 1, UVec2::new(4, 4), &t), None, "a plant is already being built");
    }

    #[test]
    fn with_a_plant_the_first_hookup_step_is_a_substation() {
        let t = HookupTuning::default();
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView { plants: vec![plant], loads: vec![load(1, 60.0, 10.0)], ..Default::default() };
        assert!(matches!(plan_power_step(&v, 1, UVec2::new(4, 4), &t), Some(PowerStep::Hookup(HookupAction::Yard { .. }))));
    }
}
