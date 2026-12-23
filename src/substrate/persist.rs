//! WSS-SLAB-PR-4 — `SubstratePersistBook` flush + `DynamicTerrainOverlay` → slab `dynamic` slice.


use bevy::prelude::*;
use crate::substrate::registry::{
    PersistChunkRecord, SubstratePersistBook, SubstratePersistSnapshot, WorldSubstrateRegistry,
};
use crate::substrate::slab::ChunkKey;
use crate::substrate::types::{DynamicOverlaySlice, WorldChunkState};
use crate::terrain::{ChunkCellKey, DynamicTerrainOverlay};

#[derive(Resource, Clone, Debug, Default)]
pub struct SubstratePersistStats {
    pub substrate_persist_roundtrip_ok: bool,
    pub dynamic_overlay_migrated: bool,
}

impl SubstratePersistBook {
    /// Flush all dirty resident chunk keys into `slot` (sole persist writer for slab slices).
    pub fn flush_dirty_to_slot(
        &mut self,
        chunks: &crate::substrate::slab::ChunkSlab<WorldChunkState>,
        slot: usize,
    ) {
        while self.snapshots.len() <= slot {
            self.snapshots.push(SubstratePersistSnapshot::default());
        }
        let snapshot = &mut self.snapshots[slot];
        snapshot.chunks.clear();
        for &key in chunks.dirty.iter() {
            if !chunks.is_resident(key) {
                continue;
            }
            let Some(state) = chunks.get(key) else {
                continue;
            };
            snapshot.chunks.insert(
                key,
                PersistChunkRecord {
                    dynamic: state.dynamic.clone(),
                    version: state.version,
                },
            );
        }
        self.pending_slots = self.pending_slots.saturating_add(1);
        self.last_flush_tick = self.last_flush_tick.wrapping_add(1);
    }

    /// Restore `slot` dynamic slices into live slab rows (resident keys only).
    pub fn restore_slot_into_chunks(
        &self,
        chunks: &mut crate::substrate::slab::ChunkSlab<WorldChunkState>,
        slot: usize,
    ) -> bool {
        let Some(snapshot) = self.snapshots.get(slot) else {
            return false;
        };
        for (key, record) in &snapshot.chunks {
            let Some(state) = chunks.get_mut(*key) else {
                continue;
            };
            state.dynamic = record.dynamic.clone();
            state.version = record.version;
        }
        true
    }
}

#[inline]
fn write_overlay_cell(dynamic: &mut DynamicOverlaySlice, cell_index: u32, mud: f32, snow: f32, danger: f32, congestion: f32) {
    let i = cell_index as usize;
    if i >= dynamic.mud.len() {
        return;
    }
    if mud > 0.0 {
        dynamic.mud[i] = mud;
    }
    if snow > 0.0 {
        dynamic.snow_accum[i] = snow;
    }
    if danger > 0.0 {
        dynamic.danger[i] = danger;
    }
    if congestion > 0.0 {
        dynamic.congestion[i] = congestion;
    }
}

/// Copy sparse ECS overlay maps into per-chunk `WorldChunkState.dynamic` vectors.
pub fn migrate_dynamic_overlay_to_slab(
    registry: &mut WorldSubstrateRegistry,
    overlay: &DynamicTerrainOverlay,
) -> u32 {
    let mut migrated = 0_u32;
    for (key, value) in overlay.mud.iter() {
        if apply_overlay_cell(registry, &key, value, 0.0, 0.0, 0.0) {
            migrated += 1;
        }
    }
    for (key, value) in overlay.snow.iter() {
        if apply_overlay_cell(registry, &key, 0.0, value, 0.0, 0.0) {
            migrated += 1;
        }
    }
    for (key, value) in overlay.danger.iter() {
        if apply_overlay_cell(registry, &key, 0.0, 0.0, value, 0.0) {
            migrated += 1;
        }
    }
    for (key, value) in overlay.congestion.iter() {
        if apply_overlay_cell(registry, &key, 0.0, 0.0, 0.0, value) {
            migrated += 1;
        }
    }
    migrated
}

/// PR4-2: mirror a chunk's present overlay cells into its resident slab (`WorldSubstrateRegistry` sole
/// persist writer).
pub fn mirror_overlay_chunk_to_slab(
    registry: &mut WorldSubstrateRegistry,
    chunk: bevy::math::IVec2,
    overlay: &DynamicTerrainOverlay,
) {
    let key = ChunkKey::from(chunk);
    if registry.chunks.get(key).is_none_or(|s| s.dynamic.mud.is_empty()) {
        registry.chunks.insert(key, WorldChunkState::new_empty(key, 4));
        registry.chunks.set_resident(key, true);
    }
    let Some(state) = registry.chunks.get_mut(key) else {
        return;
    };
    let d = &mut state.dynamic;
    for (field, slab) in [
        (&overlay.mud, &mut d.mud),
        (&overlay.snow, &mut d.snow_accum),
        (&overlay.danger, &mut d.danger),
        (&overlay.congestion, &mut d.congestion),
    ] {
        for (to, from) in slab.iter_mut().zip(field.cells(chunk)) {
            if *from > 0.0 {
                *to = *from;
            }
        }
    }
}

fn apply_overlay_cell(
    registry: &mut WorldSubstrateRegistry,
    cell: &ChunkCellKey,
    mud: f32,
    snow: f32,
    danger: f32,
    congestion: f32,
) -> bool {
    let key = ChunkKey::from(cell.chunk);
    let n = registry
        .chunks
        .get(key)
        .map(|s| s.dynamic.mud.len())
        .unwrap_or(0);
    if n == 0 {
        let state = WorldChunkState::new_empty(key, 4);
        registry.chunks.insert(key, state);
        registry.chunks.set_resident(key, true);
    }
    let Some(state) = registry.chunks.get_mut(key) else {
        return false;
    };
    write_overlay_cell(
        &mut state.dynamic,
        cell.cell_index,
        mud,
        snow,
        danger,
        congestion,
    );
    true
}

#[must_use]
pub fn dynamic_overlay_matches_slab(
    registry: &WorldSubstrateRegistry,
    overlay: &DynamicTerrainOverlay,
) -> bool {
    fn map_ok(
        registry: &WorldSubstrateRegistry,
        sparse: &crate::terrain::dynamic_overlay::OverlayCellMap,
        read: impl Fn(&DynamicOverlaySlice, usize) -> f32,
    ) -> bool {
        for (cell_key, expected) in sparse.iter() {
            let slab_key = ChunkKey::from(cell_key.chunk);
            let Some(state) = registry.chunks.get(slab_key) else {
                return false;
            };
            let i = cell_key.cell_index as usize;
            if i >= state.dynamic.mud.len() {
                return false;
            }
            if (read(&state.dynamic, i) - expected).abs() > 1e-5 {
                return false;
            }
        }
        true
    }
    map_ok(registry, &overlay.mud, |d, i| d.mud[i])
        && map_ok(registry, &overlay.snow, |d, i| d.snow_accum[i])
        && map_ok(registry, &overlay.danger, |d, i| d.danger[i])
        && map_ok(registry, &overlay.congestion, |d, i| d.congestion[i])
}

#[must_use]
pub fn persist_roundtrip_ok(registry: &mut WorldSubstrateRegistry) -> bool {
    let key = registry
        .chunks
        .chunks
        .keys()
        .next()
        .copied()
        .unwrap_or_else(|| ChunkKey::new(0, 0));
    if !registry.chunks.contains(key) {
        let state = WorldChunkState::new_empty(key, 4);
        registry.chunks.insert(key, state);
        registry.chunks.set_resident(key, true);
    }
    registry.chunks.mark_dirty(key);
    if let Some(state) = registry.chunks.get_mut(key) {
        state.dynamic.mud[0] = 0.31;
        state.version = 7;
    }

    registry
        .persist
        .flush_dirty_to_slot(&registry.chunks, 0);

    if let Some(state) = registry.chunks.get_mut(key) {
        state.dynamic.mud[0] = 0.0;
        state.version = 0;
    }

    let restored = registry
        .persist
        .restore_slot_into_chunks(&mut registry.chunks, 0);
    if !restored {
        return false;
    }

    let Some(state) = registry.chunks.get(key) else {
        return false;
    };
    (state.dynamic.mud[0] - 0.31).abs() < 1e-5 && state.version == 7
}

pub fn sync_substrate_persist_witness_system(
    mut registry: ResMut<WorldSubstrateRegistry>,
    mut pr4: ResMut<SubstratePersistStats>,
    mut checked: Local<bool>,
) {
    if *checked {
        return;
    }
    *checked = true;
    pr4.substrate_persist_roundtrip_ok = persist_roundtrip_ok(&mut registry);
}

pub fn sync_dynamic_overlay_migrate_system(
    base: Res<State<crate::engine::states::BaseState>>,
    overlay: Option<Res<DynamicTerrainOverlay>>,
    dual: Res<crate::substrate::shim::DualWriteShimState>,
    mut registry: ResMut<WorldSubstrateRegistry>,
    mut pr4: ResMut<SubstratePersistStats>,
    time: Res<Time>,
    mut last_generation: Local<Option<u64>>,
    mut since_migrate_secs: Local<f32>,
    mut pass: Local<OverlayReconcile>,
) {
    if !matches!(base.get(), crate::engine::states::BaseState::Simulation) {
        return;
    }
    let Some(overlay) = overlay else {
        return;
    };
    // The writers already mirror every cell they touch into the slab, so this is a reconcile pass:
    // rarely, only after a writer pass changed something, and a few chunks a frame.
    *since_migrate_secs += time.delta_secs();
    if pass.todo.is_empty() {
        if last_generation.is_some() && *since_migrate_secs < 30.0 || *last_generation == Some(overlay.generation) {
            return;
        }
        *since_migrate_secs = 0.0;
        *last_generation = Some(overlay.generation);
        let chunks: std::collections::HashSet<_> =
            [&overlay.mud, &overlay.snow, &overlay.danger, &overlay.congestion].into_iter().flat_map(|m| m.chunks()).collect();
        *pass = OverlayReconcile { todo: chunks.into_iter().collect(), matches: true };
    }
    let from = pass.todo.len().saturating_sub(OVERLAY_RECONCILE_CHUNKS);
    for chunk in pass.todo.split_off(from) {
        mirror_overlay_chunk_to_slab(&mut registry, chunk, &overlay);
        pass.matches &= overlay_chunk_matches_slab(&registry, chunk, &overlay);
    }
    if pass.todo.is_empty() {
        pr4.dynamic_overlay_migrated = crate::substrate::shim::dual_write_shim_green(&dual) && pass.matches;
    }
}

/// Chunks the overlay reconcile pass checks per frame.
const OVERLAY_RECONCILE_CHUNKS: usize = 8;

/// A reconcile pass under way: chunks still to check, and whether all checked so far agree.
#[derive(Default)]
pub struct OverlayReconcile {
    todo: Vec<bevy::math::IVec2>,
    matches: bool,
}

/// Every present overlay cell of `chunk` has its value in the slab.
fn overlay_chunk_matches_slab(
    registry: &WorldSubstrateRegistry,
    chunk: bevy::math::IVec2,
    overlay: &DynamicTerrainOverlay,
) -> bool {
    let Some(state) = registry.chunks.get(ChunkKey::from(chunk)) else {
        return false;
    };
    let d = &state.dynamic;
    [
        (&overlay.mud, &d.mud),
        (&overlay.snow, &d.snow_accum),
        (&overlay.danger, &d.danger),
        (&overlay.congestion, &d.congestion),
    ]
    .into_iter()
    .all(|(field, slab)| {
        field.cells(chunk).iter().enumerate().all(|(i, v)| *v == 0.0 || slab.get(i).is_some_and(|s| (s - v).abs() <= 1e-5))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec2;

    #[test]
    fn substrate_persist_roundtrip_fixture() {
        let mut registry = WorldSubstrateRegistry::default();
        assert!(persist_roundtrip_ok(&mut registry));
    }

    #[test]
    fn dynamic_overlay_migrates_to_slab() {
        let mut registry = WorldSubstrateRegistry::default();
        let key = ChunkKey::from(IVec2::new(1, 2));
        registry
            .chunks
            .insert(key, WorldChunkState::new_empty(key, 4));
        registry.chunks.set_resident(key, true);

        let cell = ChunkCellKey::new(IVec2::new(1, 2), 1);
        let mut overlay = DynamicTerrainOverlay::default();
        overlay.mud.insert(cell, 0.55);
        overlay.congestion.insert(cell, 0.12);

        let n = migrate_dynamic_overlay_to_slab(&mut registry, &overlay);
        assert!(n >= 2);
        assert!(dynamic_overlay_matches_slab(&registry, &overlay));

        let state = registry.chunks.get(key).expect("chunk");
        assert!((state.dynamic.mud[1] - 0.55).abs() < 1e-5);
        assert!((state.dynamic.congestion[1] - 0.12).abs() < 1e-5);
    }
}
