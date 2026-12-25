//! `WorldSubstrateRegistry` + paging/persist stubs (WSS-PLAN-002).

use std::collections::{HashMap, HashSet};

use bevy::math::DVec2;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::substrate::slab::{ChunkKey, ChunkSlab};
use crate::substrate::types::{DynamicOverlaySlice, WorldChunkState};

/// Persisted slab slice for one chunk (PR-4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistChunkRecord {
    pub dynamic: DynamicOverlaySlice,
    pub version: u32,
}

/// In-memory save slot — dirty resident keys flushed from slab.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SubstratePersistSnapshot {
    pub chunks: HashMap<ChunkKey, PersistChunkRecord>,
}

#[derive(Resource, Debug, Default)]
pub struct ChunkPagingState {
    pub focus: DVec2,
    pub radius_chunks: i32,
}

#[derive(Resource, Debug, Default)]
pub struct SubstratePersistBook {
    pub last_flush_tick: u64,
    pub pending_slots: u32,
    /// PR-4 in-memory save slots (dirty resident keys flushed on write).
    pub snapshots: Vec<SubstratePersistSnapshot>,
}

#[derive(Resource, Debug)]
pub struct WorldSubstrateRegistry {
    pub chunks: ChunkSlab<WorldChunkState>,
    pub paging: ChunkPagingState,
    pub persist: SubstratePersistBook,
    /// Chunks with a height delta waiting for the deformation tick.
    pub(super) pending_deformation: HashSet<ChunkKey>,
}

impl Default for WorldSubstrateRegistry {
    fn default() -> Self {
        Self {
            chunks: ChunkSlab::default(),
            paging: ChunkPagingState::default(),
            persist: SubstratePersistBook::default(),
            pending_deformation: HashSet::new(),
        }
    }
}

#[derive(Resource, Debug)]
pub struct WssSubstrateStats {
    pub hydrate_wired: bool,
    pub paging_wired: bool,
    /// SubstratePlugin does not reorder `ChunkEnvironmentSet` in PR-1.
    pub chunk_environment_order_preserved: bool,
}

impl Default for WssSubstrateStats {
    fn default() -> Self {
        Self {
            hydrate_wired: false,
            paging_wired: false,
            chunk_environment_order_preserved: true,
        }
    }
}

impl WorldSubstrateRegistry {
    #[must_use]
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// Queue a height change (metres) for one cell; applied once the chunk is resident.
    /// False when the chunk or cell does not exist.
    pub fn add_height_delta(&mut self, key: ChunkKey, cell: usize, delta_m: f32) -> bool {
        let cells = self.chunks.get(key).map_or(0, |c| {
            c.deformation.height_delta.len().min(c.terrain.height.len())
        });
        if cell >= cells {
            return false;
        }
        let Some(chunk) = self.chunks.get_mut(key) else {
            return false;
        };
        chunk.deformation.height_delta[cell] += delta_m;
        self.pending_deformation.insert(key);
        true
    }
}
