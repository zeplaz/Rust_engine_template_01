//! Player grids use the same planner as an AI faction. Once the player has a plant, the next
//! hookup step (a transformer or substation, a feeder, or an LV drop) is committed through the
//! site and line funnels and billed to the player. A player with no plant is left alone.

use bevy::prelude::*;

use super::grid_builders::{hookup_commands, PowerHookupInputs};
use super::hookup::{plan_power_hookup, HookupAction, HookupTuning, HookupView};
use super::request::{PowerLineRequest, PowerLineSource};
use crate::construction::build_state::BuildCommandActor;
use crate::strategic::CommitConstructionSiteEvent;
use crate::systems::sim_control::SimStepClock;

/// Sim steps between player hookup steps (one action each time, same pace as an AI faction).
pub const PLAYER_HOOKUP_INTERVAL_STEPS: u64 = 120;

/// The next billed hookup, if the player already has a plant and something is still unwired.
#[must_use]
pub fn player_hookup_action(view: &HookupView, t: &HookupTuning) -> Option<HookupAction> {
    if view.plants.is_empty() {
        None
    } else {
        plan_power_hookup(view, t).into_iter().next()
    }
}

/// One hookup step for the local player's buildings.
pub fn player_power_hookup_system(
    clock: Option<Res<SimStepClock>>,
    actor: Option<Res<BuildCommandActor>>,
    inputs: PowerHookupInputs,
    mut commits: Option<ResMut<Messages<CommitConstructionSiteEvent>>>,
    mut lines: Option<ResMut<Messages<PowerLineRequest>>>,
    mut last: Local<u64>,
) {
    let (Some(clock), Some(actor)) = (clock, actor) else {
        return;
    };
    if actor.0 == Entity::PLACEHOLDER {
        return;
    }
    if clock.steps < *last + PLAYER_HOOKUP_INTERVAL_STEPS && *last != 0 {
        return;
    }
    let tuning = inputs.tuning();
    *last = clock.steps;
    let view = inputs.view(actor.0, |_| true);
    let Some(action) = player_hookup_action(&view, &tuning) else {
        return;
    };
    let (sites, reqs) = hookup_commands(&[action], actor.0, 0, PowerLineSource::Player, |id| inputs.archetype_of(id));
    if let Some(commits) = commits.as_deref_mut() {
        commits.write_batch(sites);
    }
    if let Some(lines) = lines.as_deref_mut() {
        lines.write_batch(reqs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{GridLoad, GridSite};
    use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

    fn load(id: u64, tx: f32, tz: f32) -> GridLoad {
        let lo = Vec2::new(tx, tz) * TILE_METRES_GAMEPLAY;
        GridLoad {
            site: GridSite { id, lo, hi: lo + Vec2::splat(3.0 * TILE_METRES_GAMEPLAY) },
            mw: 0.5,
            attached: false,
        }
    }

    #[test]
    fn a_player_without_a_plant_is_not_wired_for_them() {
        let t = HookupTuning::default();
        let mut v = HookupView::default();
        v.loads.push(load(1, 20.0, 20.0));
        assert_eq!(player_hookup_action(&v, &t), None);
    }

    #[test]
    fn a_player_plant_with_an_unwired_load_asks_for_a_yard() {
        let t = HookupTuning::default();
        let plant = GridSite { id: 9, lo: Vec2::splat(160.0), hi: Vec2::splat(224.0) };
        let v = HookupView { plants: vec![plant], loads: vec![load(1, 40.0, 10.0)], ..Default::default() };
        assert!(matches!(player_hookup_action(&v, &t), Some(HookupAction::Yard { .. })));
    }
}
