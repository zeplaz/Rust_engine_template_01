//! **INFRA-E1-001** — Bevy plugin: authoritative [`TransportGraph`] resource.

use bevy::prelude::*;

use super::graph::TransportGraph;
use crate::infrastructure::authoring::CorridorAuthoringSession;
use crate::infrastructure::road_lamps::RoadLampsPlugin;

pub struct InfrastructureTransportPlugin;

impl Plugin for InfrastructureTransportPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TransportGraph>()
            .init_resource::<CorridorAuthoringSession>()
            .add_plugins(RoadLampsPlugin);
    }
}
