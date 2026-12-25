//! **Control relaxation** (PLAN-FRONT-COMBAT-v1 FC-2): per-cell faction control evolves over sim time
//! so fronts move.
//!
//! Per cell and slot, with `presence` = `Zone{Control}` falloff, `sf = floor + (1-floor)·supply`:
//!
//! ```text
//! dc/dt =  gain · presence · sf                       (held ground is re-asserted)
//!        + spread · sf · max(0, max_nb(c) − c) · (1 − hostile_here)   (an advance creeps forward)
//!        − decay · c · (1 − presence)                 (abandoned ground fades)
//!        − pressure · c · F_hostile                  (hostile force here or next door erodes it)
//!        + transfer · (that loss, credited to the strongest hostile)   (conquest: ground changes hands)
//! ```
//!
//! Pure and deterministic ([`relax_step`], `BTreeMap` order, double-buffered). The Bevy wrapper
//! [`control_relaxation_system`] is the only writer of `faction_control` from `Zone{Control}` once
//! [`ControlRelaxation`] exists (the zone pass skips Control zones then; without the resource the
//! legacy additive latch is unchanged).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use bevy::prelude::*;

use super::balance::FrontBalance;
use super::front::{Hostility, SlotControl};
use crate::strategic::relations::{hostility_from_relations, FactionRelationBook};
use crate::strategic::{ChunkStrategicOverlay, Zone, ZoneKind, MAX_STRATEGIC_FACTION_SLOTS};
use crate::systems::sim_control::SimTimeMicros;

const SLOTS: usize = MAX_STRATEGIC_FACTION_SLOTS;
const NEIGHBORS4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
/// Share of fighting force a slot keeps with no troops present (its control alone still resists).
const FORCE_BASE: f32 = 0.25;
const SNAP_ZERO: f32 = 1e-3;
/// Most sub-steps one relaxation pass may run (bounds cost after a big sim-time jump).
const MAX_SUBSTEPS: usize = 16;
/// After a hitchy wall frame, only one sub-step — T-16 `upd_control_relax` catch-up was 100–240 ms.
const MAX_SUBSTEPS_AFTER_HITCH: usize = 1;
/// Cells (chunk + 1-tile halo) relaxed per frame at most. The pass is amortised: each frame
/// relaxes the chunks that waited longest, each over its own elapsed sim time, so a frame never
/// pays for the whole valley (one whole-box pass per frame was ~18 ms of every debug frame at
/// sim speed 10).
pub const RELAX_CELLS_PER_FRAME: usize = 32_768;

/// Tunables of one relaxation run (from the balance table).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelaxParams {
    pub decay_rate: f32,
    pub gain_per_s: f32,
    pub pressure_per_s: f32,
    pub spread_per_s: f32,
    pub supply_floor: f32,
    pub conquest_transfer: f32,
    pub max_substep_s: f32,
}

impl RelaxParams {
    #[must_use]
    pub fn from_balance(b: &FrontBalance) -> Self {
        Self {
            decay_rate: b.control_decay_rate(),
            gain_per_s: b.control.stamp_gain_per_s,
            pressure_per_s: b.control.pressure_per_s,
            spread_per_s: b.control.spread_per_s,
            supply_floor: b.control.supply_floor,
            conquest_transfer: b.control.conquest_transfer,
            max_substep_s: b.control.relax_max_substep_s.max(1e-3),
        }
    }
}

/// One tile's inputs and state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RelaxCell {
    pub control: SlotControl,
    /// `Zone{Control}` presence per slot (0..1).
    pub presence: SlotControl,
    /// `logistics_strength` per slot (0..1).
    pub supply: SlotControl,
}

pub type RelaxGrid = BTreeMap<(i32, i32), RelaxCell>;

/// Fighting force of one slot on one tile: control backed by present, supplied troops.
fn force(c: &RelaxCell, slot: usize, supply_floor: f32) -> f32 {
    let sf = supply_floor + (1.0 - supply_floor) * c.supply[slot].clamp(0.0, 1.0);
    c.control[slot] * (FORCE_BASE + (1.0 - FORCE_BASE) * c.presence[slot].clamp(0.0, 1.0)) * sf
}

/// Live-lane mask of one slot on one tile (CONC-08 · gea4v1 4.10.7 vector predication; LEGACY
/// `simd` gea_v1_e4 p324). A dead lane (no control, presence or friendly neighbour) must come out
/// of the step bit-identical and credit no conquest: the update is zero there, so the scalar
/// early-out and the fully predicated (compute-then-select) form agree. A lane batch may drop the
/// branch; `conc08_predicated_step_matches_early_out` locks the contract.
#[inline]
fn slot_live(c: f32, presence: f32, nb_c: f32) -> bool {
    !(c <= 0.0 && presence <= 0.0 && nb_c <= 0.0)
}

/// `SKIP_DEAD = true` is the production early-out; `false` evaluates every lane and selects by
/// [`slot_live`] (the SIMD-shaped form, used by the equivalence tripwire).
/// Dense, double-buffered view of a [`RelaxGrid`] over its bounding box (`None` = no tile).
/// The relaxation runs here: neighbours are index arithmetic and a sub-step copies one flat
/// buffer, instead of cloning a `BTreeMap` and doing four tree lookups per cell per sub-step
/// (that cost 60-190 ms per pass on a 100k-cell valley at high sim speed).
struct DenseRelax {
    x0: i32,
    y0: i32,
    w: usize,
    h: usize,
    cells: Vec<Option<RelaxCell>>,
}

impl DenseRelax {
    fn from_grid(grid: &RelaxGrid) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in grid.keys() {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let w = (x1 - x0 + 1).max(0) as usize;
        let h = (y1 - y0 + 1).max(0) as usize;
        let mut cells = vec![None; w * h];
        for (&(x, y), c) in grid {
            cells[(y - y0) as usize * w + (x - x0) as usize] = Some(*c);
        }
        Self { x0, y0, w, h, cells }
    }

    /// Dense grid over `[x0, x0+w) x [y0, y0+h)` filled from whichever overlays cover it (a chunk
    /// and the halo it reads from its neighbours).
    fn from_box<'a>(
        x0: i32,
        y0: i32,
        w: usize,
        h: usize,
        covering: impl Iterator<Item = &'a ChunkStrategicOverlay>,
        presence: &BTreeMap<(i32, i32), SlotControl>,
    ) -> Self {
        let mut cells = vec![None; w * h];
        let (x1, y1) = (x0 + w as i32, y0 + h as i32);
        for ov in covering {
            let (cw, ch) = (ov.size.x.max(1) as i32, ov.size.y.max(1) as i32);
            let (ox, oy) = (ov.chunk_coord.x * cw, ov.chunk_coord.y * ch);
            for y in oy.max(y0)..(oy + ch).min(y1) {
                for x in ox.max(x0)..(ox + cw).min(x1) {
                    let ci = ((y - oy) * cw + (x - ox)) as usize;
                    cells[(y - y0) as usize * w + (x - x0) as usize] = Some(RelaxCell {
                        control: ov.faction_control[ci],
                        presence: [0.0; SLOTS],
                        supply: ov.logistics_strength[ci],
                    });
                }
            }
        }
        // Presence sits on few tiles: walk those, column by column, not every cell.
        for x in x0..x1 {
            for (&(_, y), p) in presence.range((x, y0)..(x, y1)) {
                if let Some(cell) = &mut cells[(y - y0) as usize * w + (x - x0) as usize] {
                    cell.presence = *p;
                }
            }
        }
        Self { x0, y0, w, h, cells }
    }

    fn get(&self, x: i32, y: i32) -> Option<RelaxCell> {
        if x < self.x0 || y < self.y0 {
            return None;
        }
        let (dx, dy) = ((x - self.x0) as usize, (y - self.y0) as usize);
        if dx >= self.w || dy >= self.h {
            return None;
        }
        self.cells[dy * self.w + dx]
    }

    fn write_back(&self, grid: &mut RelaxGrid) {
        for (&(x, y), c) in grid.iter_mut() {
            if let Some(d) = self.cells[(y - self.y0) as usize * self.w + (x - self.x0) as usize] {
                *c = d;
            }
        }
    }

    fn step<const SKIP_DEAD: bool>(&mut self, hostility: &Hostility, p: &RelaxParams, dt: f32) {
        let old = self.cells.clone();
        let (w, h) = (self.w as i32, self.h as i32);
        for yi in 0..h {
            for xi in 0..w {
                let idx = (yi * w + xi) as usize;
                let Some(me) = old[idx] else { continue };
                let mut nb = [None; 4];
                for (k, (dx, dy)) in NEIGHBORS4.iter().enumerate() {
                    let (nx, ny) = (xi + dx, yi + dy);
                    if nx >= 0 && ny >= 0 && nx < w && ny < h {
                        nb[k] = old[(ny * w + nx) as usize];
                    }
                }
                // Empty ground (no control, presence or controlled neighbour in any slot) has every
                // lane dead and stays exactly as it is: skip the slot × hostile maths. Most of a
                // valley-sized box is empty; evaluating it was 300 ms catch-up passes in debug.
                if SKIP_DEAD
                    && me.control.iter().all(|v| *v <= 0.0)
                    && me.presence.iter().all(|v| *v <= 0.0)
                    && nb.iter().flatten().all(|n| n.control.iter().all(|v| *v <= 0.0))
                {
                    continue;
                }
                let out = relax_cell::<SKIP_DEAD>(&me, nb.iter().flatten(), hostility, p, dt);
                if let Some(c) = self.cells[idx].as_mut() {
                    c.control = out;
                }
            }
        }
    }
}

fn mix(h: u64, v: u64) -> u64 {
    (h.rotate_left(5) ^ v).wrapping_mul(0x517C_C1B7_2722_0A95)
}

/// Hash a run of slot values on four independent chains, two values per step.
fn absorb(lanes: &mut [u64; 4], values: &[f32]) {
    for block in values.chunks_exact(8) {
        for (lane, v) in lanes.iter_mut().zip(block.chunks_exact(2)) {
            *lane = mix(*lane, u64::from(v[0].to_bits()) << 32 | u64::from(v[1].to_bits()));
        }
    }
}

/// Stamp of every input chunk `c`'s pass reads: control and supply of the chunk and its 1-tile halo,
/// which of those cells exist, and the presence on them. Reads the overlays in place (`near` is the
/// 3x3 around `c`, row by row), so a settled chunk costs no box.
fn input_signature(
    c: (i32, i32),
    chunk: (i32, i32),
    near: &[Option<&ChunkStrategicOverlay>; 9],
    presence: &BTreeMap<(i32, i32), SlotControl>,
) -> u64 {
    let (x0, y0) = (c.0 * chunk.0 - 1, c.1 * chunk.1 - 1);
    let (x1, y1) = (x0 + chunk.0 + 2, y0 + chunk.1 + 2);
    let mut lanes = [1_u64, 2, 3, 4];
    for (i, ov) in near.iter().enumerate() {
        let Some(ov) = ov else {
            lanes[0] = mix(lanes[0], u64::MAX - i as u64);
            continue;
        };
        let (cw, ch) = (ov.size.x.max(1) as i32, ov.size.y.max(1) as i32);
        let (ox, oy) = (ov.chunk_coord.x * cw, ov.chunk_coord.y * ch);
        let (from, to) = (ox.max(x0), (ox + cw).min(x1));
        if from >= to {
            continue;
        }
        for y in oy.max(y0)..(oy + ch).min(y1) {
            let start = ((y - oy) * cw + (from - ox)) as usize;
            let end = start + (to - from) as usize;
            absorb(&mut lanes, ov.faction_control[start..end].as_flattened());
            absorb(&mut lanes, ov.logistics_strength[start..end].as_flattened());
        }
    }
    for x in x0..x1 {
        for (&(px, py), p) in presence.range((x, y0)..(x, y1)) {
            let (dx, dy) = (px.div_euclid(chunk.0) - c.0 + 1, py.div_euclid(chunk.1) - c.1 + 1);
            // Presence on a tile with no overlay is not an input.
            if near[(dy * 3 + dx) as usize].is_none() {
                continue;
            }
            lanes[0] = mix(lanes[0], u64::from(px as u32) << 32 | u64::from(py as u32));
            absorb(&mut lanes, p);
        }
    }
    lanes.into_iter().fold(0, mix)
}

/// The box to relax for chunk `c` with its input stamp, or `None` while `c` stays settled under
/// the `settled` stamp (decided before anything is allocated or copied).
fn unsettled_box(
    c: (i32, i32),
    chunk: (i32, i32),
    near: &[Option<&ChunkStrategicOverlay>; 9],
    presence: &BTreeMap<(i32, i32), SlotControl>,
    settled: Option<u64>,
) -> Option<(u64, DenseRelax)> {
    let sig = input_signature(c, chunk, near, presence);
    if settled == Some(sig) {
        return None;
    }
    let (x0, y0) = (c.0 * chunk.0 - 1, c.1 * chunk.1 - 1);
    let (w, h) = ((chunk.0 + 2) as usize, (chunk.1 + 2) as usize);
    Some((sig, DenseRelax::from_box(x0, y0, w, h, near.iter().flatten().copied(), presence)))
}

/// One tile's next control from its own state and its present 4-neighbours (unchanged maths).
fn relax_cell<'a, const SKIP_DEAD: bool>(
    me: &RelaxCell,
    near: impl Iterator<Item = &'a RelaxCell> + Clone,
    hostility: &Hostility,
    p: &RelaxParams,
    dt: f32,
) -> SlotControl {
    // Strongest friendly control next door (what an advance spills from) and fighting force
    // here or next door (what a hostile pushes with).
    let mut nb_c = [0.0f32; SLOTS];
    let mut push = [0.0f32; SLOTS];
    for s in 0..SLOTS {
        push[s] = force(me, s, p.supply_floor);
    }
    for n in near {
        for s in 0..SLOTS {
            nb_c[s] = nb_c[s].max(n.control[s]);
            push[s] = push[s].max(force(n, s, p.supply_floor));
        }
    }
    let mut conquest = [0.0f32; SLOTS];
    let mut next = me.control;
    for s in 0..SLOTS {
        let c = me.control[s];
        let presence = me.presence[s].clamp(0.0, 1.0);
        let live = slot_live(c, presence, nb_c[s]);
        if SKIP_DEAD && !live {
            continue;
        }
        // Strongest hostile pushing on this slot, and whether it is also in the cell itself.
        let mut top: Option<(usize, f32)> = None;
        let mut hostile_here = 0.0f32;
        for hh in 0..SLOTS {
            if hh != s && hostility.hostile(s as u8, hh as u8) {
                hostile_here = hostile_here.max(me.control[hh]);
                if push[hh] > 0.0 && top.is_none_or(|(_, best)| push[hh] > best) {
                    top = Some((hh, push[hh]));
                }
            }
        }
        // Dead lane: drop the pressure term so nothing is credited (select, not branch).
        if !live {
            top = None;
        }
        let sf = p.supply_floor + (1.0 - p.supply_floor) * me.supply[s].clamp(0.0, 1.0);
        let gain = p.gain_per_s * presence * sf;
        let spill = p.spread_per_s * sf * (nb_c[s] - c).max(0.0) * (1.0 - hostile_here.min(1.0));
        let decay = p.decay_rate * c * (1.0 - presence);
        let loss = top.map_or(0.0, |(_, f)| p.pressure_per_s * c * f);
        if let Some((hh, _)) = top {
            conquest[hh] += p.conquest_transfer * loss;
        }
        let updated = c + dt * (gain + spill - decay - loss);
        next[s] = if live { updated } else { c };
    }
    let mut out = [0.0f32; SLOTS];
    for s in 0..SLOTS {
        let v = (next[s] + dt * conquest[s]).clamp(0.0, 1.0);
        out[s] = if v < SNAP_ZERO { 0.0 } else { v };
    }
    out
}

#[cfg(test)]
fn step_once_lanes<const SKIP_DEAD: bool>(grid: &mut RelaxGrid, hostility: &Hostility, p: &RelaxParams, dt: f32) {
    if grid.is_empty() {
        return;
    }
    let mut dense = DenseRelax::from_grid(grid);
    dense.step::<SKIP_DEAD>(hostility, p, dt);
    dense.write_back(grid);
}

/// Integrate `dt_s` sim seconds (split into sub-steps ≤ `max_substep_s`, at most [`MAX_SUBSTEPS`]).
pub fn relax_step(grid: &mut RelaxGrid, hostility: &Hostility, params: &RelaxParams, dt_s: f32) {
    if dt_s <= 0.0 || grid.is_empty() {
        return;
    }
    let n = ((dt_s / params.max_substep_s).ceil() as usize).clamp(1, MAX_SUBSTEPS);
    let sub = dt_s / n as f32;
    // Densify once per pass; sub-steps double-buffer the flat grid.
    let mut dense = DenseRelax::from_grid(grid);
    for _ in 0..n {
        dense.step::<true>(hostility, params, sub);
    }
    dense.write_back(grid);
}

/// Cadence state of the relaxation pass. Its presence switches the zone pass off for Control zones.
#[derive(Resource, Clone, Debug, Default)]
pub struct ControlRelaxation {
    /// Active chunks, oldest relaxation first.
    queue: VecDeque<(i32, i32)>,
    /// Sim time each queued chunk was last relaxed to.
    chunk_micros: HashMap<(i32, i32), u64>,
    /// Pops left before the active set is re-derived (one full cycle).
    pops_to_rescan: usize,
    /// Frames that relaxed at least one chunk.
    pub steps: u64,
    /// Sim seconds integrated by the last chunk relaxed.
    pub last_dt_s: f32,
    /// Chunks relaxed by the last frame (dump / perf).
    pub last_chunks: u32,
    /// Settled chunks: the input signature of the box (chunk + halo) under which the last pass
    /// left every interior cell unchanged. Same inputs again: the pass would change nothing, so
    /// the sub-steps are skipped.
    settled: HashMap<(i32, i32), u64>,
    /// Due chunks skipped as settled (lifetime, dump / perf).
    pub settled_skips: u64,
    /// Chunks relaxed (lifetime, dump / perf).
    pub chunks_relaxed: u64,
}

/// Projected presence of one `Zone{Control}` into `out` (same falloff as the zone pass).
fn add_zone_presence(z: &Zone, out: &mut BTreeMap<(i32, i32), SlotControl>) {
    let r = z.radius_tiles.max(0.0);
    if r <= 0.0 || z.intensity <= 0.0 {
        return;
    }
    let slot = (z.faction_slot as usize).min(SLOTS - 1);
    let (cx, cy) = (z.center_tile.x as f32, z.center_tile.y as f32);
    for ty in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
        for tx in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
            let d = ((tx as f32 + 0.5 - cx).powi(2) + (ty as f32 + 0.5 - cy).powi(2)).sqrt();
            if d >= r {
                continue;
            }
            let w = z.intensity * (1.0 - d / r);
            let e = out.entry((tx, ty)).or_insert([0.0; SLOTS]);
            e[slot] = (e[slot] + w).min(1.0);
        }
    }
}

/// Presence projected from the Control zones, reused until one of them changes.
#[derive(Default)]
pub struct PresenceCache {
    /// Every input of the projection, in projection order.
    zones: Vec<(IVec2, u32, u32, usize)>,
    tiles: BTreeMap<(i32, i32), SlotControl>,
}

impl PresenceCache {
    fn refresh(&mut self, control: &[&Zone]) {
        let key: Vec<_> = control
            .iter()
            .map(|z| (z.center_tile, z.radius_tiles.to_bits(), z.intensity.to_bits(), z.faction_slot as usize))
            .collect();
        if key == self.zones {
            return;
        }
        self.tiles.clear();
        for z in control {
            add_zone_presence(z, &mut self.tiles);
        }
        self.zones = key;
    }
}

/// Chunks with control in them, plus their 8 neighbours (where control can spill next).
fn active_chunks<'a>(
    overlays: impl Iterator<Item = &'a ChunkStrategicOverlay>,
    presence: &BTreeMap<(i32, i32), SlotControl>,
    chunk: (i32, i32),
) -> BTreeSet<(i32, i32)> {
    let chunk_of = |t: (i32, i32)| (t.0.div_euclid(chunk.0), t.1.div_euclid(chunk.1));
    let mut live: BTreeSet<(i32, i32)> = presence.keys().map(|t| chunk_of(*t)).collect();
    for ov in overlays {
        if ov.faction_control.iter().any(|c| c.iter().any(|v| *v > 0.0)) {
            live.insert((ov.chunk_coord.x, ov.chunk_coord.y));
        }
    }
    let mut active = BTreeSet::new();
    for (x, y) in &live {
        for dy in -1..=1 {
            for dx in -1..=1 {
                active.insert((x + dx, y + dy));
            }
        }
    }
    active
}

/// Advance faction control by elapsed sim time (cadence: `control.relax_step_s` per chunk).
///
/// Amortised: each frame relaxes the chunks that waited longest (oldest first, up to
/// [`RELAX_CELLS_PER_FRAME`]), each over its own elapsed sim time in sub-steps of at most
/// `relax_max_substep_s`, reading its neighbours' current control through a 1-tile halo. The
/// active set is re-derived once per full cycle.
pub fn control_relaxation_system(
    balance: Res<FrontBalance>,
    relations: Option<Res<FactionRelationBook>>,
    time: Option<Res<SimTimeMicros>>,
    mut state: ResMut<ControlRelaxation>,
    zones: Query<&Zone>,
    mut overlays: Query<(Entity, &mut ChunkStrategicOverlay)>,
    hitch: Option<Res<crate::render::FrameHitchLog>>,
    mut cache: Local<PresenceCache>,
) {
    let _perf = crate::render::PerfScope::new("upd_control_relax");
    let Some(time) = time else { return };
    let now = time.0;
    let step_micros = (balance.control.relax_step_s.max(1e-3) * 1_000_000.0) as u64;
    let Some(chunk) = overlays.iter().next().map(|(_, ov)| (ov.size.x.max(1) as i32, ov.size.y.max(1) as i32))
    else {
        return;
    };
    // Nothing is due yet: skip the presence check and the chunk index too.
    if let Some(front) = state.queue.front() {
        let last = state.chunk_micros.get(front).copied().unwrap_or(now);
        if state.pops_to_rescan > 0 && now.saturating_sub(last) < step_micros {
            return;
        }
    }
    cache.refresh(&zones.iter().filter(|z| z.kind == ZoneKind::Control).collect::<Vec<_>>());
    let presence = &cache.tiles;
    if state.pops_to_rescan == 0 || state.queue.is_empty() {
        let active = active_chunks(overlays.iter().map(|(_, ov)| ov), presence, chunk);
        let st = &mut *state;
        st.queue.retain(|c| active.contains(c));
        st.chunk_micros.retain(|c, _| active.contains(c));
        st.settled.retain(|c, _| active.contains(c));
        for c in &active {
            if !st.chunk_micros.contains_key(c) {
                // Newly active: integrate from now on (it had nothing to relax before).
                st.chunk_micros.insert(*c, now);
                st.queue.push_back(*c);
            }
        }
        st.pops_to_rescan = st.queue.len();
    }
    let index: HashMap<(i32, i32), Entity> =
        overlays.iter().map(|(e, ov)| ((ov.chunk_coord.x, ov.chunk_coord.y), e)).collect();
    let hostility = hostility_from_relations(relations.as_deref());
    let params = RelaxParams::from_balance(&balance);
    let sub_cap = hitch_relax_substep_cap(hitch.as_deref());
    let max_dt_s = params.max_substep_s * sub_cap as f32;
    let halo_cells = (chunk.0 + 2) as usize * (chunk.1 + 2) as usize;
    let mut budget = RELAX_CELLS_PER_FRAME.max(halo_cells);
    let mut relaxed = 0u32;
    while budget >= halo_cells && state.pops_to_rescan > 0 {
        let Some(&c) = state.queue.front() else { break };
        let last = state.chunk_micros.get(&c).copied().unwrap_or(now);
        if now.saturating_sub(last) < step_micros {
            break;
        }
        state.queue.pop_front();
        state.queue.push_back(c);
        state.pops_to_rescan -= 1;
        state.chunk_micros.insert(c, now);
        budget -= halo_cells;
        let Some(&entity) = index.get(&c) else { continue };
        // Elapsed sim time beyond `max_dt_s` is dropped (a stall must not dump it into one pass).
        let dt_s = ((now - last) as f32 / 1_000_000.0).min(max_dt_s);
        let near: [Option<&ChunkStrategicOverlay>; 9] = std::array::from_fn(|i| {
            let k = (c.0 + (i % 3) as i32 - 1, c.1 + (i / 3) as i32 - 1);
            index.get(&k).and_then(|e| overlays.get(*e).ok().map(|(_, ov)| ov))
        });
        // Settled under the same inputs: the pass would leave every cell as it is.
        let Some((sig, mut dense)) = unsettled_box(c, chunk, &near, presence, state.settled.get(&c).copied()) else {
            state.settled_skips += 1;
            continue;
        };
        let n = ((dt_s / params.max_substep_s).ceil() as usize).clamp(1, sub_cap);
        let sub = dt_s / n as f32;
        for _ in 0..n {
            dense.step::<true>(&hostility, &params, sub);
        }
        let Ok((_, mut ov)) = overlays.get_mut(entity) else { continue };
        let (ox, oy) = (c.0 * chunk.0, c.1 * chunk.1);
        let cw = ov.size.x.max(1) as usize;
        let mut changed = false;
        for ci in 0..ov.len_cells() {
            if let Some(cell) = dense.get(ox + (ci % cw) as i32, oy + (ci / cw) as i32) {
                if ov.faction_control[ci] != cell.control {
                    ov.faction_control[ci] = cell.control;
                    changed = true;
                }
            }
        }
        if changed {
            state.settled.remove(&c);
        } else {
            state.settled.insert(c, sig);
        }
        relaxed += 1;
        state.last_dt_s = dt_s;
    }
    state.last_chunks = relaxed;
    state.chunks_relaxed += u64::from(relaxed);
    if relaxed > 0 {
        state.steps += 1;
    }
}

#[inline]
fn hitch_relax_substep_cap(hitch: Option<&crate::render::FrameHitchLog>) -> usize {
    let Some(h) = hitch else {
        return MAX_SUBSTEPS;
    };
    if h.this_frame.is_some() || h.last_frame_ms >= crate::render::STALL_MS * 0.5 {
        MAX_SUBSTEPS_AFTER_HITCH
    } else {
        MAX_SUBSTEPS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> RelaxParams {
        RelaxParams::from_balance(&FrontBalance::default())
    }

    /// 1-D strip of `n` tiles: slot 0 on x < split (presence `p0`), slot 1 on x >= split (presence `p1`).
    fn strip(n: i32, split: i32, p0: f32, p1: f32, supply1: f32) -> RelaxGrid {
        let mut g = RelaxGrid::new();
        for x in 0..n {
            let mut cell = RelaxCell::default();
            let s = usize::from(x >= split);
            cell.control[s] = 0.8;
            cell.presence[s] = if s == 0 { p0 } else { p1 };
            cell.supply[0] = 1.0;
            cell.supply[1] = supply1;
            g.insert((x, 0), cell);
        }
        g
    }

    fn boundary(g: &RelaxGrid) -> i32 {
        g.iter().filter(|(_, c)| c.control[0] > c.control[1] && c.control[0] >= 0.25).count() as i32
    }

    #[test]
    fn front_advances_under_one_sided_pressure() {
        let h = Hostility::pair(0, 1);
        let mut g = strip(12, 6, 1.0, 0.25, 1.0);
        let start = boundary(&g);
        for _ in 0..600 {
            relax_step(&mut g, &h, &params(), 1.0);
        }
        assert!(boundary(&g) > start, "slot 0 cells {} -> {}", start, boundary(&g));
    }

    #[test]
    fn balanced_pressure_holds_the_line() {
        let h = Hostility::pair(0, 1);
        let mut g = strip(12, 6, 1.0, 1.0, 1.0);
        let start = boundary(&g);
        for _ in 0..600 {
            relax_step(&mut g, &h, &params(), 1.0);
        }
        assert_eq!(boundary(&g), start);
    }

    #[test]
    fn starved_side_loses_ground() {
        let h = Hostility::pair(0, 1);
        let mut g = strip(12, 6, 1.0, 1.0, 0.0);
        let start = boundary(&g);
        for _ in 0..900 {
            relax_step(&mut g, &h, &params(), 1.0);
        }
        assert!(boundary(&g) > start);
    }

    #[test]
    fn abandoned_ground_decays_with_half_life() {
        let h = Hostility::pair(0, 1);
        let mut g = RelaxGrid::new();
        let mut c = RelaxCell::default();
        c.control[0] = 0.8;
        g.insert((0, 0), c);
        let b = FrontBalance::default();
        let mut t = 0.0;
        while t < b.control.half_life_s {
            relax_step(&mut g, &h, &params(), 1.0);
            t += 1.0;
        }
        assert!((g[&(0, 0)].control[0] - 0.4).abs() < 0.02, "{}", g[&(0, 0)].control[0]);
    }

    #[test]
    fn relaxation_is_deterministic_and_substep_stable() {
        let h = Hostility::pair(0, 1);
        let mut a = strip(12, 6, 1.0, 0.4, 0.7);
        let mut b = a.clone();
        relax_step(&mut a, &h, &params(), 8.0);
        relax_step(&mut b, &h, &params(), 8.0);
        assert_eq!(a, b);
        assert!(a.values().all(|c| c.control.iter().all(|v| (0.0..=1.0).contains(v))));
    }

    /// CONC-08 tripwire: the fully predicated step (every lane computed, selected by `slot_live`)
    /// is bit-identical to the production early-out over a sparse hashed grid, multi-step.
    #[test]
    fn conc08_predicated_step_matches_early_out() {
        let h = Hostility::pair(0, 1);
        let p = params();
        let mut g = RelaxGrid::new();
        let mut dead_slots = 0usize;
        for y in 0..9 {
            for x in 0..9 {
                let mut cell = RelaxCell::default();
                for s in 0..SLOTS {
                    let r = |salt: u32| {
                        let mut n = (x as u32).wrapping_mul(374_761_393)
                            ^ (y as u32).wrapping_mul(668_265_263)
                            ^ (s as u32 + 1).wrapping_mul(0x9E37_79B9)
                            ^ salt;
                        n = (n ^ (n >> 15)).wrapping_mul(0x85EB_CA6B);
                        n ^= n >> 13;
                        (n >> 8) as f32 / (1u32 << 24) as f32
                    };
                    // ~70% of lanes empty so dead lanes sit next to live ones.
                    if r(1) < 0.3 {
                        cell.control[s] = r(2);
                        cell.presence[s] = r(3);
                    }
                    cell.supply[s] = r(4);
                    if cell.control[s] <= 0.0 && cell.presence[s] <= 0.0 {
                        dead_slots += 1;
                    }
                }
                g.insert((x, y), cell);
            }
        }
        assert!(dead_slots > 0, "fixture must contain dead lanes");
        let (mut a, mut b) = (g.clone(), g);
        for _ in 0..24 {
            step_once_lanes::<true>(&mut a, &h, &p, 0.5);
            step_once_lanes::<false>(&mut b, &h, &p, 0.5);
            assert_eq!(a, b, "predicated lanes diverged from early-out");
        }
        // Mask contract: a lane with no control, presence or friendly neighbour stays exactly 0.
        let mut lone = RelaxGrid::new();
        lone.insert((0, 0), RelaxCell::default());
        step_once_lanes::<false>(&mut lone, &h, &p, 1.0);
        assert_eq!(lone[&(0, 0)], RelaxCell::default());
        assert!(!slot_live(0.0, 0.0, 0.0) && slot_live(0.0, 0.0, 0.1));
    }

    #[test]
    fn system_advances_overlay_control_over_sim_time() {
        let mut app = App::new();
        app.insert_resource(FrontBalance::default())
            .insert_resource(SimTimeMicros(0))
            .init_resource::<ControlRelaxation>()
            .add_systems(Update, control_relaxation_system);
        let mut ov = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::new(8, 1));
        ov.faction_control[0][0] = 0.8;
        let e = app.world_mut().spawn(ov).id();
        app.update();
        app.world_mut().resource_mut::<SimTimeMicros>().0 = 60_000_000;
        app.update();
        let ov = app.world().entity(e).get::<ChunkStrategicOverlay>().unwrap();
        assert!(ov.faction_control[0][0] < 0.8, "unheld control fades");
        assert!(ov.faction_control[1][0] > 0.0, "control spills into the neighbour");
        assert_eq!(app.world().resource::<ControlRelaxation>().steps, 1);
    }

    /// A map bigger than the per-frame budget is relaxed over several frames, never all at once,
    /// and every active chunk gets its turn.
    #[test]
    fn amortised_pass_respects_the_cell_budget_and_covers_every_chunk() {
        let mut app = App::new();
        app.insert_resource(FrontBalance::default())
            .insert_resource(SimTimeMicros(0))
            .init_resource::<ControlRelaxation>()
            .add_systems(Update, control_relaxation_system);
        let size = 32u32;
        let mut ents = Vec::new();
        for cy in 0..12 {
            for cx in 0..12 {
                let mut ov = ChunkStrategicOverlay::new(IVec2::new(cx, cy), UVec2::splat(size));
                for c in &mut ov.faction_control {
                    c[0] = 0.8;
                }
                ents.push(app.world_mut().spawn(ov).id());
            }
        }
        app.update();
        let per_frame = RELAX_CELLS_PER_FRAME / ((size as usize + 2) * (size as usize + 2));
        let mut frames = 0;
        let mut t = 0u64;
        while ents
            .iter()
            .any(|e| app.world().entity(*e).get::<ChunkStrategicOverlay>().unwrap().faction_control[0][0] >= 0.8)
        {
            t += 10_000_000;
            app.world_mut().resource_mut::<SimTimeMicros>().0 = t;
            app.update();
            let did = app.world().resource::<ControlRelaxation>().last_chunks as usize;
            assert!(did <= per_frame, "{did} chunks in one frame, budget {per_frame}");
            frames += 1;
            assert!(frames < 100, "some chunk never relaxed");
        }
        assert!(frames > 1, "144 chunks cannot fit one frame's budget");
    }

    /// A chunk whose pass changed nothing is skipped while its inputs stay the same, and relaxes
    /// again as soon as one input (here presence from a new control zone) changes.
    #[test]
    fn settled_chunks_skip_until_an_input_changes() {
        let mut balance = FrontBalance::default();
        // Gain far above decay: a held chunk sits clamped at full control (a fixed point).
        balance.control.stamp_gain_per_s = 50.0;
        let mut app = App::new();
        app.insert_resource(balance)
            .insert_resource(SimTimeMicros(0))
            .init_resource::<ControlRelaxation>()
            .add_systems(Update, control_relaxation_system);
        let mut ov = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::splat(4));
        for c in &mut ov.faction_control {
            c[0] = 1.0;
        }
        app.world_mut().spawn(ov);
        let z = app
            .world_mut()
            .spawn(Zone { kind: ZoneKind::Control, faction_slot: 0, center_tile: IVec2::new(2, 2), radius_tiles: 8.0, intensity: 1.0 })
            .id();
        let mut t = 0u64;
        let mut tick = |app: &mut App| {
            t += 10_000_000;
            app.world_mut().resource_mut::<SimTimeMicros>().0 = t;
            app.update();
        };
        for _ in 0..6 {
            tick(&mut app);
        }
        let skips = app.world().resource::<ControlRelaxation>().settled_skips;
        assert!(skips > 0, "a fixed-point chunk is skipped");
        app.world_mut().entity_mut(z).despawn();
        tick(&mut app);
        tick(&mut app);
        let c = app.world_mut().query::<&ChunkStrategicOverlay>().single(app.world()).unwrap().faction_control[0][0];
        assert!(c < 1.0, "losing presence relaxes the chunk again (control {c})");
    }

    #[test]
    fn settled_chunk_builds_no_box_until_it_or_a_neighbour_changes() {
        let size = (4, 4);
        let me = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::splat(4));
        let mut east = ChunkStrategicOverlay::new(IVec2::new(1, 0), UVec2::splat(4));
        let mut presence = BTreeMap::new();
        let stamp = |east: &ChunkStrategicOverlay, presence: &BTreeMap<(i32, i32), SlotControl>, settled: Option<u64>| {
            let mut near = [None; 9];
            near[4] = Some(&me);
            near[5] = Some(east);
            unsettled_box((0, 0), size, &near, presence, settled).map(|(sig, _)| sig)
        };
        let sig = stamp(&east, &presence, None);
        assert!(sig.is_some());
        assert_eq!(stamp(&east, &presence, sig), None);
        // Past the halo, or presence where there is no overlay: not an input.
        east.faction_control[1][0] = 0.5;
        presence.insert((-1, 0), [1.0; SLOTS]);
        assert_eq!(stamp(&east, &presence, sig), None);
        // The neighbour's tile on the shared edge.
        east.faction_control[0][0] = 0.5;
        assert!(stamp(&east, &presence, sig).is_some());
        east.faction_control[0][0] = 0.0;
        east.logistics_strength[0][SLOTS - 1] = 0.5;
        assert!(stamp(&east, &presence, sig).is_some());
        east.logistics_strength[0][SLOTS - 1] = 0.0;
        presence.insert((4, 2), [1.0; SLOTS]);
        assert!(stamp(&east, &presence, sig).is_some());
    }

    /// Skipping settled chunks gives the same bits as relaxing every due chunk.
    #[test]
    fn skipping_settled_chunks_matches_relaxing_all_on_a_mixed_map() {
        let run = |skip: bool| {
            let mut balance = FrontBalance::default();
            balance.control.stamp_gain_per_s = 50.0;
            let mut app = App::new();
            app.insert_resource(balance)
                .insert_resource(SimTimeMicros(0))
                .init_resource::<ControlRelaxation>()
                .add_systems(Update, control_relaxation_system);
            // Held ground that settles at full control, and apart from it ground that keeps decaying.
            let ents: Vec<_> = [(0, Some((0, 1.0))), (1, None), (2, None), (10, Some((1, 0.7))), (11, None)]
                .into_iter()
                .map(|(x, held)| {
                    let mut ov = ChunkStrategicOverlay::new(IVec2::new(x, 0), UVec2::splat(4));
                    if let Some((slot, share)) = held {
                        for c in &mut ov.faction_control {
                            c[slot] = share;
                        }
                    }
                    app.world_mut().spawn(ov).id()
                })
                .collect();
            let zone = Zone { kind: ZoneKind::Control, faction_slot: 0, center_tile: IVec2::new(2, 2), radius_tiles: 8.0, intensity: 1.0 };
            let z = app.world_mut().spawn(zone).id();
            let mut seen = Vec::new();
            for frame in 1..=40_u64 {
                if frame == 25 {
                    app.world_mut().get_mut::<Zone>(z).unwrap().center_tile.x = 9;
                }
                if !skip {
                    app.world_mut().resource_mut::<ControlRelaxation>().settled.clear();
                }
                app.world_mut().resource_mut::<SimTimeMicros>().0 = frame * 10_000_000;
                app.update();
                for e in &ents {
                    let ov = app.world().get::<ChunkStrategicOverlay>(*e).unwrap();
                    seen.extend(ov.faction_control.iter().flatten().map(|v| v.to_bits()));
                }
            }
            (seen, app.world().resource::<ControlRelaxation>().settled_skips)
        };
        let ((skipping, skips), (all, none)) = (run(true), run(false));
        assert!(skips > 0);
        assert_eq!(none, 0);
        assert_eq!(skipping, all);
    }
}
