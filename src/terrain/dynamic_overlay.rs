//! Transient simulation state — mud, weather, damage, congestion, etc.
//!
//! **Does not** replace fact [`TagSet`](super::material::TagSet) or static [`MaterialDef`](super::material::MaterialDef).
//! **PR4-2:** HashMap writes dual-write into [`WorldChunkState::dynamic`](crate::substrate::types::WorldChunkState)
//! when [`WorldSubstrateRegistry`](crate::substrate::registry::WorldSubstrateRegistry) is present.

use bevy::math::IVec2;
use bevy::prelude::{Query, Res, ResMut, Resource, Time};

use crate::substrate::{DualWriteShimState, WorldSubstrateRegistry};
use crate::substrate::{mirror_overlay_chunk_to_slab, ChunkKey};
use crate::terrain::generation::{Chunk, ChunkCellMatrix};

/// Chunk coordinate + linear index in row-major order (same as [`ChunkCellMatrix::idx`](super::generation::cell_matrix::ChunkCellMatrix)).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ChunkCellKey {
    pub chunk: IVec2,
    pub cell_index: u32,
}

impl ChunkCellKey {
    #[inline]
    pub fn new(chunk: IVec2, cell_index: u32) -> Self {
        Self { chunk, cell_index }
    }
}

/// Number of chunk slices the dynamic-overlay writers are spread over.
///
/// The overlay is a slow-moving field (mud / snow integrate over tens of seconds), but each full
/// pass touches every cell of every resident chunk (hash-map churn + slab mirror) — tens of ms.
/// Each frame now processes one chunk slice (`1 / DYNAMIC_OVERLAY_SLICES` of the map) with the
/// `dt` accumulated since that slice was last visited, so the cost is flat instead of spiking.
/// 32 slices (was 8): at 8 the three passes still cost ~7 ms/frame combined on a 320x320 world;
/// each slice is revisited every couple of seconds, which is far below the field's own timescale.
pub const DYNAMIC_OVERLAY_SLICES: usize = 32;

/// Minimum sim time between runs of one writer pass (~16 Hz): every slice is still revisited every
/// couple of seconds, which is far below the mud/snow timescale (tens of seconds).
const SLICE_PASS_INTERVAL_SECS: f32 = 1.0 / 16.0;
/// Decay runs at half that rate: one full cycle (32 slices) is 4 s, the `slice_acc` cap, and the
/// decay time constant is ~8 s.
const DECAY_PASS_INTERVAL_SECS: f32 = 1.0 / 8.0;
/// Writer pass slot of [`decay_dynamic_terrain_overlay`].
const DECAY_SLOT: usize = 2;

/// Chunk -> slice index (interleaved so neighbouring chunks land on different frames).
#[inline]
fn overlay_slice_of(chunk: IVec2) -> usize {
    let n = DYNAMIC_OVERLAY_SLICES as i32;
    (chunk.x.rem_euclid(n) + 3 * chunk.y.rem_euclid(n)).rem_euclid(n) as usize
}

/// One overlay field, kept per chunk: a writer pass goes straight to the chunks of its slice, so its
/// cost follows the slice and not the map. A cell at 0 is absent.
#[derive(Clone, Debug, Default)]
pub struct OverlayCellMap {
    chunks: bevy::platform::collections::HashMap<IVec2, Vec<f32>>,
}

impl OverlayCellMap {
    #[must_use]
    pub fn get(&self, key: &ChunkCellKey) -> Option<&f32> {
        self.cells(key.chunk).get(key.cell_index as usize).filter(|v| **v != 0.0)
    }

    pub fn insert(&mut self, key: ChunkCellKey, value: f32) {
        let i = key.cell_index as usize;
        self.cells_mut(key.chunk, i + 1)[i] = value;
    }

    /// Cells of one chunk in index order (empty when it holds nothing).
    #[must_use]
    pub fn cells(&self, chunk: IVec2) -> &[f32] {
        self.chunks.get(&chunk).map_or(&[], Vec::as_slice)
    }

    /// Cells of one chunk, at least `n` of them.
    fn cells_mut(&mut self, chunk: IVec2, n: usize) -> &mut [f32] {
        let cells = self.chunks.entry(chunk).or_default();
        if cells.len() < n {
            cells.resize(n, 0.0);
        }
        cells
    }

    /// Chunks holding any cell.
    pub fn chunks(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.chunks.keys().copied()
    }

    /// Every present cell.
    pub fn iter(&self) -> impl Iterator<Item = (ChunkCellKey, f32)> + '_ {
        self.chunks.iter().flat_map(|(chunk, cells)| {
            cells.iter().enumerate().filter(|(_, v)| **v != 0.0).map(|(i, v)| (ChunkCellKey::new(*chunk, i as u32), *v))
        })
    }

    /// Scale the cells of a slice by `k`, drop the faded ones and the chunks left empty; the chunks
    /// visited go to `visited`.
    fn decay_slice(&mut self, slice: usize, k: f32, visited: &mut Vec<IVec2>) {
        self.chunks.retain(|chunk, cells| {
            if overlay_slice_of(*chunk) != slice {
                return true;
            }
            visited.push(*chunk);
            let mut any = false;
            for v in cells {
                *v *= k;
                if *v > 1e-5 {
                    any = true;
                } else {
                    *v = 0.0;
                }
            }
            any
        });
    }
}

/// Transient scalars per cell.
#[derive(Resource, Debug)]
pub struct DynamicTerrainOverlay {
    pub mud: OverlayCellMap,
    pub snow: OverlayCellMap,
    pub danger: OverlayCellMap,
    pub congestion: OverlayCellMap,
    /// Bumped whenever a writer pass mutates the maps (lets slab migration skip idle frames).
    pub generation: u64,
    /// Accumulated sim dt per writer pass (`[accumulate, weather, decay]`) and slice.
    slice_acc: [[f32; DYNAMIC_OVERLAY_SLICES]; 3],
    /// Next slice each writer pass visits.
    slice_cursor: [usize; 3],
    /// Sim seconds since each writer pass last ran (see [`SLICE_PASS_INTERVAL_SECS`]).
    pass_clock: [f32; 3],
}

impl Default for DynamicTerrainOverlay {
    fn default() -> Self {
        Self {
            mud: OverlayCellMap::default(),
            snow: OverlayCellMap::default(),
            danger: OverlayCellMap::default(),
            congestion: OverlayCellMap::default(),
            generation: 0,
            slice_acc: [[0.0; DYNAMIC_OVERLAY_SLICES]; 3],
            // Offset so the three passes do not all hit the same slice on the same frame.
            slice_cursor: [0, 3, 5],
            pass_clock: [0.0; 3],
        }
    }
}

impl DynamicTerrainOverlay {
    /// Advance writer pass `slot` by `dt`; returns `(slice, batched_dt)` to process this frame, or `None`
    /// when the pass is not due yet; it runs at most [`SLICE_PASS_INTERVAL_SECS`] apart.
    fn begin_slice_pass(&mut self, slot: usize, dt: f32) -> Option<(usize, f32)> {
        for a in self.slice_acc[slot].iter_mut() {
            *a = (*a + dt).min(4.0);
        }
        self.pass_clock[slot] += dt;
        let interval = if slot == DECAY_SLOT { DECAY_PASS_INTERVAL_SECS } else { SLICE_PASS_INTERVAL_SECS };
        if self.pass_clock[slot] < interval {
            return None;
        }
        self.pass_clock[slot] = 0.0;
        let slice = self.slice_cursor[slot];
        self.slice_cursor[slot] = (slice + 1) % DYNAMIC_OVERLAY_SLICES;
        let due = std::mem::take(&mut self.slice_acc[slot][slice]);
        self.generation = self.generation.wrapping_add(1);
        Some((slice, due))
    }
}

/// Mirror a chunk's present cells into its slab.
fn mirror_chunk_to_slab(substrate: Option<&mut WorldSubstrateRegistry>, chunk: IVec2, overlay: &DynamicTerrainOverlay) {
    if let Some(reg) = substrate {
        mirror_overlay_chunk_to_slab(reg, chunk, overlay);
    }
}

/// Slab-first read when PR-2 dual-write shim is enabled and chunk is resident.
#[must_use]
pub fn overlay_mud_at(
    overlay: &DynamicTerrainOverlay,
    substrate: Option<&WorldSubstrateRegistry>,
    dual: Option<&DualWriteShimState>,
    key: &ChunkCellKey,
) -> f32 {
    if dual.is_some_and(|s| s.enabled) {
        if let Some(reg) = substrate {
            let slab_key = ChunkKey::from(key.chunk);
            if reg.chunks.is_resident(slab_key) {
                if let Some(state) = reg.chunks.get(slab_key) {
                    let i = key.cell_index as usize;
                    if i < state.dynamic.mud.len() {
                        return state.dynamic.mud[i];
                    }
                }
            }
        }
    }
    overlay.mud.get(key).copied().unwrap_or(0.0)
}

/// Exponential decay so overlay maps stay sparse and bounded during long editor sessions.
pub fn decay_dynamic_terrain_overlay(
    time: Option<Res<Time>>,
    mut overlay: ResMut<DynamicTerrainOverlay>,
    mut substrate: Option<ResMut<WorldSubstrateRegistry>>,
) {
    let Some(time) = time else {
        return;
    };
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let Some((slice, dt)) = overlay.begin_slice_pass(DECAY_SLOT, dt) else {
        return;
    };
    if dt <= 0.0 {
        return;
    }
    let k = (-0.12 * dt).exp();
    let mut visited: Vec<IVec2> = Vec::new();
    overlay.mud.decay_slice(slice, k, &mut visited);
    overlay.snow.decay_slice(slice, k, &mut visited);
    overlay.danger.decay_slice(slice, k, &mut visited);
    overlay.congestion.decay_slice(slice, k, &mut visited);
    visited.sort_unstable_by_key(|c| (c.x, c.y));
    visited.dedup();
    for chunk in visited {
        mirror_chunk_to_slab(substrate.as_deref_mut(), chunk, &overlay);
    }
}

/// Prototype **writer:** pushes mud/snow from per-cell moisture + temperature. Does not mutate tags or materials.
pub fn stub_accumulate_overlay_from_chunk_fields(
    time: Option<Res<Time>>,
    mut overlay: ResMut<DynamicTerrainOverlay>,
    mut substrate: Option<ResMut<WorldSubstrateRegistry>>,
    chunks: Query<(&Chunk, &ChunkCellMatrix)>,
) {
    let Some(time) = time else {
        return;
    };
    let dt = time.delta_secs().clamp(0.0, 0.1);
    if dt <= 0.0 {
        return;
    }
    let Some((slice, dt)) = overlay.begin_slice_pass(0, dt) else {
        return;
    };
    if dt <= 0.0 {
        return;
    }
    // Per-step caps below were tuned for ~60 Hz steps; scale with the batched step so the
    // per-second rate ceiling is unchanged.
    let step_scale = (dt / (1.0 / 60.0)).max(1.0);
    for (chunk, matrix) in chunks.iter() {
        if overlay_slice_of(chunk.coord) != slice {
            continue;
        }
        let w = matrix.size.x;
        let h = matrix.size.y;
        let expected = (w * h) as usize;
        if matrix.moisture.len() != expected || matrix.temperature.len() != expected {
            continue;
        }
        let field = &mut *overlay;
        let snow = field.snow.cells_mut(chunk.coord, expected);
        let mud = field.mud.cells_mut(chunk.coord, expected);
        let mut moved = false;
        // A cell already at the cap is unchanged: a chunk with nothing but those needs no mirror.
        let mut add = |cell: &mut f32, amount: f32| {
            if amount > 1e-7 {
                let v = (*cell + amount).min(2.0);
                moved |= v != *cell;
                *cell = v;
            }
        };
        for i in 0..expected {
            let (moisture, temperature) = (matrix.moisture[i], matrix.temperature[i]);
            add(&mut snow[i], ((1.0 - temperature).max(0.0) * moisture * 0.025 * dt).min(0.008 * step_scale));
            add(&mut mud[i], (moisture * moisture * (temperature + 0.15).max(0.0) * 0.02 * dt).min(0.008 * step_scale));
        }
        if moved {
            mirror_chunk_to_slab(substrate.as_deref_mut(), chunk.coord, &overlay);
        }
    }
}

/// Mud/snow overlay reads [`ChunkWeather`] (rain/snow depth) after field accumulation (S2 → dynamic overlay).
pub fn apply_chunk_weather_to_dynamic_overlay(
    time: Option<Res<Time>>,
    mut overlay: ResMut<DynamicTerrainOverlay>,
    mut substrate: Option<ResMut<WorldSubstrateRegistry>>,
    chunks: Query<(&Chunk, &ChunkCellMatrix, Option<&crate::systems::weather::ChunkWeather>)>,
) {
    let Some(time) = time else {
        return;
    };
    let dt = time.delta_secs().clamp(0.0, 0.1);
    if dt <= 0.0 {
        return;
    }
    let Some((slice, dt)) = overlay.begin_slice_pass(1, dt) else {
        return;
    };
    if dt <= 0.0 {
        return;
    }
    for (chunk, matrix, w_opt) in chunks.iter() {
        if overlay_slice_of(chunk.coord) != slice {
            continue;
        }
        let Some(w) = w_opt else {
            continue;
        };
        let dim_x = matrix.size.x;
        let dim_y = matrix.size.y;
        let expected = (dim_x * dim_y) as usize;
        if matrix.moisture.len() != expected {
            continue;
        }
        let boost_mud = 1.0 + 0.55 * w.rain_intensity + 0.2 * w.snow_depth.min(1.0);
        let boost_snow = 1.0 + 0.45 * w.snow_depth + 0.12 * w.rain_intensity;
        // Boosts were tuned as per-60 Hz-step multipliers; compound them over the batched step.
        let steps = (dt * 60.0).clamp(1.0, 120.0);
        let boost_mud_step = boost_mud.powf(steps);
        let boost_snow_step = boost_snow.powf(steps);
        let rain_mud = w.rain_intensity * 0.014 * dt;
        let fall_snow = w.snow_depth * 0.011 * dt;
        if boost_mud <= 1.001 && boost_snow <= 1.001 && rain_mud <= 1e-7 && fall_snow <= 1e-7 {
            continue;
        }
        // Boosts scale what is there; rain and snow add to every cell.
        let weather = |cells: &mut [f32], boost: f32, boost_step: f32, fall: f32| {
            for v in cells {
                if boost > 1.001 {
                    *v = (*v * boost_step).min(2.0);
                }
                if fall > 1e-7 {
                    *v = (*v + fall).min(2.0);
                }
            }
        };
        weather(overlay.mud.cells_mut(chunk.coord, expected), boost_mud, boost_mud_step, rain_mud);
        weather(overlay.snow.cells_mut(chunk.coord, expected), boost_snow, boost_snow_step, fall_snow);
        mirror_chunk_to_slab(substrate.as_deref_mut(), chunk.coord, &overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_pass_leaves_the_other_chunks_alone_and_drops_what_has_faded() {
        let mut map = OverlayCellMap::default();
        let (here, there) = (IVec2::new(0, 0), IVec2::new(1, 0));
        assert_ne!(overlay_slice_of(here), overlay_slice_of(there));
        map.insert(ChunkCellKey::new(here, 3), 1.0);
        map.insert(ChunkCellKey::new(here, 5), 1.5e-5);
        map.insert(ChunkCellKey::new(there, 3), 1.0);
        let mut visited = Vec::new();
        map.decay_slice(overlay_slice_of(here), 0.5, &mut visited);
        assert_eq!(visited, vec![here]);
        assert_eq!(map.get(&ChunkCellKey::new(here, 3)), Some(&0.5));
        assert_eq!(map.get(&ChunkCellKey::new(here, 5)), None, "faded");
        assert_eq!(map.get(&ChunkCellKey::new(there, 3)), Some(&1.0));
        assert_eq!(map.iter().count(), 2);
        map.decay_slice(overlay_slice_of(here), 0.0, &mut visited);
        assert!(map.cells(here).is_empty(), "an empty chunk is let go");
    }
}
