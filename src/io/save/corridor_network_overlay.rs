//! Play save: the built corridor network (roads and rail as laid). The transport overlay holds only
//! the graph baked from it, and the next road built bakes that graph again from the network.
//! The network puts itself back (`construction::corridor_network`); this file reads and writes.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::corridor_network::{CorridorKind, CorridorNetwork, CorridorSegment, SavedCorridorNetwork};
use crate::infrastructure::bridge_types::BridgeType;
use crate::infrastructure::RoadTier;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::{read_ron_file, write_ron_file, SaveFlushRequested, WorldSaveBundleSettings};
use crate::strategic::BuildSiteTile;

pub const CORRIDOR_NETWORK_OVERLAY_NAME: &str = "corridor_network";
pub const CORRIDOR_NETWORK_OVERLAY_REL_PATH: &str = "overlays/corridor_network.ron";
pub const CORRIDOR_NETWORK_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorridorNetworkOverlaySnapshot {
    pub schema_version: u32,
    pub next_id: u32,
    pub marker_seq: u32,
    /// The transport graph saved beside this file was still waiting to be baked again.
    pub graph_stale: bool,
    pub segments: Vec<SavedCorridorSegment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCorridorSegment {
    pub id: u32,
    pub kind: SavedCorridorKind,
    /// Node tiles `[x, z]`, head to tail.
    pub nodes: Vec<[u32; 2]>,
    /// [`BridgeType`] variant name.
    pub bridge_pref: Option<String>,
    pub charged: bool,
    pub owner_slot: u8,
    /// Still waiting for its works material.
    pub unfinished: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SavedCorridorKind {
    /// `tier` is the [`RoadTier::profile_id`].
    Road { tier: String, lanes: u8 },
    Rail { profile: String },
}

fn bridge_name(t: BridgeType) -> String {
    format!("{t:?}")
}

impl SavedCorridorSegment {
    fn into_segment(self) -> Result<CorridorSegment, String> {
        let id = self.id;
        if self.nodes.len() < 2 {
            return Err(format!("line {id} has no length"));
        }
        let kind = match self.kind {
            SavedCorridorKind::Road { tier, lanes } => CorridorKind::Road {
                tier: RoadTier::from_profile_id(&tier).ok_or_else(|| format!("line {id}: unknown road {tier}"))?,
                lanes,
            },
            SavedCorridorKind::Rail { profile } => CorridorKind::Rail { profile },
        };
        let bridge_pref = match self.bridge_pref {
            Some(name) => Some(
                BridgeType::ALL
                    .into_iter()
                    .find(|t| bridge_name(*t) == name)
                    .ok_or_else(|| format!("line {id}: unknown bridge {name}"))?,
            ),
            None => None,
        };
        Ok(CorridorSegment {
            id,
            kind,
            nodes: self.nodes.into_iter().map(|[x, z]| BuildSiteTile { x, z }).collect(),
            bridge_pref,
            charged: self.charged,
            owner_slot: self.owner_slot,
        })
    }
}

impl CorridorNetworkOverlaySnapshot {
    #[must_use]
    pub fn capture(network: &CorridorNetwork) -> Self {
        let segments = network
            .segments
            .iter()
            .map(|s| SavedCorridorSegment {
                id: s.id,
                kind: match &s.kind {
                    CorridorKind::Road { tier, lanes } => {
                        SavedCorridorKind::Road { tier: tier.profile_id().to_owned(), lanes: *lanes }
                    }
                    CorridorKind::Rail { profile } => SavedCorridorKind::Rail { profile: profile.clone() },
                },
                nodes: s.nodes.iter().map(|t| [t.x, t.z]).collect(),
                bridge_pref: s.bridge_pref.map(bridge_name),
                charged: s.charged,
                owner_slot: s.owner_slot,
                unfinished: network.awaits_works(s.id),
            })
            .collect();
        Self {
            schema_version: CORRIDOR_NETWORK_SCHEMA_V1,
            next_id: network.next_id(),
            marker_seq: network.marker_seq,
            graph_stale: network.graph_is_stale(),
            segments,
        }
    }

    /// The network as saved, or why the file cannot be used. All or nothing: a network short of a
    /// line would drop that line from the transport graph at the next bake.
    pub fn into_saved(self) -> Result<SavedCorridorNetwork, String> {
        if self.schema_version != CORRIDOR_NETWORK_SCHEMA_V1 {
            return Err(format!("unknown version {}", self.schema_version));
        }
        let mut ids = HashSet::new();
        let mut unfinished = HashSet::new();
        let mut segments = Vec::with_capacity(self.segments.len());
        for s in self.segments {
            if !ids.insert(s.id) {
                return Err(format!("line {} is there twice", s.id));
            }
            if s.unfinished {
                unfinished.insert(s.id);
            }
            segments.push(s.into_segment()?);
        }
        Ok(SavedCorridorNetwork {
            segments,
            unfinished,
            next_id: self.next_id,
            marker_seq: self.marker_seq,
            graph_stale: self.graph_stale,
        })
    }
}

#[must_use]
pub fn build_corridor_network_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: CORRIDOR_NETWORK_OVERLAY_NAME.into(),
        artifact_path: CORRIDOR_NETWORK_OVERLAY_REL_PATH.into(),
    }]
}

/// Written even with no roads, so a slot saved over does not keep the old ones.
pub fn write_corridor_network_overlay_on_save_flush(
    flush: Res<SaveFlushRequested>,
    settings: Res<WorldSaveBundleSettings>,
    network: Option<Res<CorridorNetwork>>,
) {
    let Some(network) = network.filter(|_| flush.0) else {
        return;
    };
    let path = settings.bundle_dir.join(CORRIDOR_NETWORK_OVERLAY_REL_PATH);
    if let Err(e) = write_ron_file(&path, &CorridorNetworkOverlaySnapshot::capture(&network)) {
        bevy::log::warn!(target: "save::roads", "write {}: {e}", path.display());
    }
}

/// The network saved in a bundle; `None` when it has none (older saves) or it cannot be used.
#[must_use]
pub fn read_corridor_network_overlay(bundle_dir: &Path) -> Option<SavedCorridorNetwork> {
    let path = bundle_dir.join(CORRIDOR_NETWORK_OVERLAY_REL_PATH);
    let saved = match read_ron_file::<CorridorNetworkOverlaySnapshot>(&path) {
        Ok(snap) => snap.into_saved(),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            bevy::log::warn!(
                target: "save::roads",
                "{} is missing: the next road built replaces the loaded ones",
                path.display()
            );
            return None;
        }
        Err(e) => Err(e.to_string()),
    };
    saved.map_err(|e| bevy::log::warn!(target: "save::roads", "bad overlay {}: {e}", path.display())).ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::construction::corridor_network::restore_corridor_network_on_play_load;
    use crate::io::save::PlayHydrateResetRequested;

    fn t(x: u32, z: u32) -> BuildSiteTile {
        BuildSiteTile { x, z }
    }

    fn road(tier: RoadTier) -> CorridorKind {
        CorridorKind::Road { tier, lanes: 2 }
    }

    fn temp_bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("corridor_network_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn game(dir: &Path, network: CorridorNetwork) -> App {
        let mut app = App::new();
        app.insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<SaveFlushRequested>()
            .init_resource::<PlayHydrateResetRequested>()
            .insert_resource(network)
            .add_systems(
                Update,
                (write_corridor_network_overlay_on_save_flush, restore_corridor_network_on_play_load).chain(),
            );
        app
    }

    fn save(app: &mut App) {
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
    }

    fn load(app: &mut App) {
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = true;
        app.update();
        app.world_mut().resource_mut::<PlayHydrateResetRequested>().0 = false;
    }

    fn network(app: &App) -> &CorridorNetwork {
        app.world().resource::<CorridorNetwork>()
    }

    /// Another game's road, live when the save is loaded.
    fn other_world() -> CorridorNetwork {
        let mut net = CorridorNetwork::default();
        net.add_segment(road(RoadTier::Dirt), t(80, 80), t(100, 80)).expect("line");
        net
    }

    #[test]
    fn roads_come_back_with_their_ids_and_the_unfinished_one_still_waits() {
        let dir = temp_bundle("round");
        let mut net = CorridorNetwork::default();
        let gone = net.add_segment(road(RoadTier::Dirt), t(0, 60), t(9, 60)).expect("line");
        let rail = CorridorKind::Rail { profile: "standard_gauge_freight".into() };
        net.add_segment(rail, t(0, 40), t(30, 40)).expect("line");
        let done = net.add_segment(road(RoadTier::Gravel), t(0, 0), t(20, 0)).expect("line");
        let waits = net.add_segment(road(RoadTier::Paved), t(10, 0), t(10, 30)).expect("line");
        net.set_bridge_pref(waits, BridgeType::Bailey);
        net.mark_charged(done, 1);
        net.mark_charged(waits, 2);
        net.finish_works(done);
        net.graph_rebuilt();
        net.remove_segment(gone);
        let mut a = game(&dir, net.clone());
        save(&mut a);

        let mut b = game(&dir, other_world());
        let revision = network(&b).revision;
        load(&mut b);
        let back = network(&b);
        // A finished line has paid its bill: it must not be billed again.
        net.segments.iter_mut().find(|s| s.id == done).expect("line").charged = false;
        assert_eq!(back.segments, net.segments);
        assert!(back.awaits_works(waits) && !back.awaits_works(done));
        assert_eq!(back.next_id(), net.next_id());
        assert!(!back.graph_is_stale());
        assert_ne!(back.revision, revision, "readers derive again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_road_built_after_a_load_keeps_the_saved_ones_in_the_graph() {
        let dir = temp_bundle("build");
        let mut net = CorridorNetwork::default();
        let saved = net.add_segment(road(RoadTier::Gravel), t(0, 0), t(20, 0)).expect("line");
        let before = net.bake_snapshot(0.0).edges;
        save(&mut game(&dir, net));

        let mut app = game(&dir, other_world());
        load(&mut app);
        // Once per load: later frames leave the live network alone.
        let new = app
            .world_mut()
            .resource_mut::<CorridorNetwork>()
            .add_segment(road(RoadTier::Paved), t(0, 30), t(20, 30))
            .expect("line");
        app.update();
        assert_ne!(new, saved);
        let after = network(&app).bake_snapshot(0.0).edges;
        assert!(after.len() > before.len());
        assert!(before.iter().zip(&after).all(|(a, b)| (a.id, &a.head, &a.tail) == (b.id, &b.head, &b.tail)));
        assert!(after.iter().all(|e| e.head != "t80_80"), "the other world's road is gone");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_without_the_file_drops_the_old_worlds_roads_and_bakes_nothing() {
        let mut app = game(&temp_bundle("none"), other_world());
        let next_id = network(&app).next_id();
        load(&mut app);
        assert!(network(&app).segments.is_empty());
        assert!(!network(&app).graph_is_stale(), "the loaded transport graph stays");
        assert_eq!(network(&app).next_id(), next_id, "no new line takes an old line's id");
    }
}
