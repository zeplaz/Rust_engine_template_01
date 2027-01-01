//! `ScenarioStep::PaintLamps`: a scripted player picks a lamp kind on the card of the road nearest
//! to a tile. The same stroke as the card's picker sends.

use bevy::prelude::*;

use super::scenario_steps::ScenarioStep;
use super::script_host::EngineScriptHost;
use crate::economy::logistics::road_condition::parse_tile;
use crate::infrastructure::road_lamps::{StreetLampStroke, StreetLampStrokeQueue};
use crate::systems::transport::TransportEdgeDirectory;

/// How far from its tile the road may be (tiles).
const NEAR_TILES: f32 = 3.0;

fn off_line(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
}

/// Front `PaintLamps` → stroke, once a road lies there.
pub fn run_paint_lamps_step_system(
    mut host: ResMut<EngineScriptHost>,
    roads: Option<Res<TransportEdgeDirectory>>,
    queue: Option<ResMut<StreetLampStrokeQueue>>,
) {
    let Some(ScenarioStep::PaintLamps { at, kind }) = host.pending_steps.front().cloned() else { return };
    let (Some(roads), Some(mut queue)) = (roads, queue) else { return };
    let point = Vec2::new(at.tile_x as f32, at.tile_z as f32);
    let near = roads.by_edge.iter().filter_map(|(id, meta)| {
        let (a, b) = (parse_tile(&meta.head_key)?, parse_tile(&meta.tail_key)?);
        Some((off_line(a.as_vec2(), b.as_vec2(), point), id.0))
    });
    let Some((_, edge)) = near.filter(|(d, _)| *d <= NEAR_TILES).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))) else {
        return;
    };
    host.execution_log.push(format!("PaintLamps at {point}: {kind} on edge {edge}"));
    queue.push(StreetLampStroke::SetStyle { edge, style: kind });
    host.pending_steps.pop_front();
    host.current_step_index = host.current_step_index.saturating_add(1);
}
