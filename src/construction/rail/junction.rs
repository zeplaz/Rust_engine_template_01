//! Rail junction / switch authority (Round 3-F).

use bevy::prelude::*;

use crate::strategic::BuildSiteTile;

use super::super::roads::IntersectionId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailNodeKind {
    Switch,
    Junction,
}

#[derive(Debug, Clone)]
pub struct RailJunctionRecord {
    pub tile: BuildSiteTile,
    pub kind: RailNodeKind,
    pub intersection: Option<IntersectionId>,
}

#[derive(Resource, Default, Debug)]
pub struct RailJunctionAuthority {
    pub junctions: Vec<RailJunctionRecord>,
}

impl RailJunctionAuthority {
    pub fn register_switch(&mut self, tile: BuildSiteTile, intersection: Option<IntersectionId>) {
        if self.junctions.iter().any(|j| j.tile == tile) {
            return;
        }
        self.junctions.push(RailJunctionRecord {
            tile,
            kind: RailNodeKind::Switch,
            intersection,
        });
    }

    /// J-5: rebuild rail switches from corridor rail nodes with degree ≥ 3.
    pub fn sync_from_network(&mut self, network: &crate::construction::CorridorNetwork) {
        self.junctions.clear();
        for ((x, z), deg) in network.rail_incident_degree() {
            if deg >= 3 {
                self.register_switch(BuildSiteTile { x, z }, None);
            }
        }
    }
}
