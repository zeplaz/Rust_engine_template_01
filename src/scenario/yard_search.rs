//! `ScenarioStep::YardSearch`: a scripted player opens the card of a works yard or road depot and
//! sets there how it finds its work. The same requests as the card's buttons send.

use bevy::prelude::*;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;
use crate::construction::corridor_works::yard_reach::{YardSearchChange, YardSearchCommand};
use crate::construction::corridor_works::yard_slots::RoadDepot;
use crate::construction::corridor_works::{CorridorWorksBook, CorridorWorksSite};
use crate::construction::CorridorNetwork;
use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId};
use crate::gui::HudLogisticsFocus;

/// How far from its tile the yard and the road may be (tiles).
const NEAR_TILES: f32 = 12.0;

/// Front `YardSearch` → requests, once the player has a yard there (and the road is being built).
pub fn run_yard_search_step_system(
    mut host: ResMut<EngineScriptHost>,
    yards: Query<(Entity, &LogisticsOrderSite, Option<&RoadDepot>, Option<&CorridorWorksSite>)>,
    (book, network): (Option<Res<CorridorWorksBook>>, Option<Res<CorridorNetwork>>),
    focus: Option<ResMut<HudLogisticsFocus>>,
    mut requests: MessageWriter<YardSearchCommand>,
) {
    let Some(ScenarioStep::YardSearch { at, auto, km, add_line }) = host.pending_steps.front() else { return };
    let (Some(book), Some(network)) = (book, network) else { return };
    let owner = OwnerId::PLAYER;
    let point = Vec2::new(at.tile_x as f32 + 0.5, at.tile_z as f32 + 0.5);
    let nearest = yards
        .iter()
        .filter(|(_, order, ..)| order.owner == owner)
        // A road depot's own card, not that of the works site its lines unload at.
        .filter_map(|(e, _, depot, site)| Some((e, depot.map(|d| d.at).or(site.map(|s| s.anchor))?, depot.is_some())))
        .filter(|(_, p, _)| p.distance(point) <= NEAR_TILES)
        .min_by(|a, b| b.2.cmp(&a.2).then(a.1.distance(point).total_cmp(&b.1.distance(point))));
    let Some((yard, at, _)) = nearest else { return };
    let line = add_line.as_ref().map(|t| {
        let p = Vec2::new(t.tile_x as f32 + 0.5, t.tile_z as f32 + 0.5);
        book.line_at(&network, owner, p, NEAR_TILES).map(|w| w.segment_id)
    });
    if line == Some(None) {
        return;
    }
    let changes = [auto.map(YardSearchChange::Auto), km.map(YardSearchChange::Radius), line.flatten().map(YardSearchChange::AddLine)];
    for change in changes.into_iter().flatten() {
        requests.write(YardSearchCommand { owner, at, change });
        host.execution_log.push(format!("YardSearch at {at}: {change:?}"));
    }
    if let Some(mut focus) = focus {
        focus.tracked_entity = Some(yard);
    }
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
}
