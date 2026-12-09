//! Flood-ecology dump (data only — no verdicts): per-cell stand state under the drown clock
//! (`stand_flood_from_water_system`) as counts per sample and coarse world maps (first sample,
//! peak flood, latest, plus a thinned history). One narrow reader, one section
//! (`ecology_flood`). Chart: `tools/sim_review/ecology_flood_chart.py`.
//!
//! Map codes per cell: `.` no stand, `l` live, `f` flooded but alive (clock running),
//! `w` drowned (dead, still under water), `d` dead and exposed, `s` swept / cleared to bare,
//! `b` burnt or regrowing. A block shows its most common non-`.` code.

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::systems::ecology::{ChunkCellStand, StandBurnConfig, StandKind, StandPhase};
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::SlowDomainElapsedSecs;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;

/// Map codes, in tie-break priority order (rarer, more telling states win ties).
pub const FLOOD_CODES: [u8; 7] = [b's', b'd', b'w', b'f', b'b', b'l', b'.'];
/// Tiles per map block edge.
const BLOCK_TILES: i32 = 4;
/// Most history maps kept (thinned by halving once full; first, peak and latest kept apart).
const HISTORY_MAPS_CAP: usize = 12;

/// Flood state code of stand cell `i` at ecology time `now` (seconds).
#[must_use]
pub fn flood_state_code(stand: &ChunkCellStand, i: usize, now: f32, cfg: &StandBurnConfig, moisture: f32) -> u8 {
    let Some(kind) = stand.kind.get(i).copied() else { return b'.' };
    if kind == StandKind::Bare {
        return if stand.is_cleared(i) { b's' } else { b'.' };
    }
    match stand.phase(i, now, cfg, 0, 1, moisture) {
        StandPhase::Drowned => b'w',
        StandPhase::Dead => b'd',
        StandPhase::Burnt | StandPhase::Regrowth(_) => b'b',
        StandPhase::Live if stand.submerged_since.get(i).copied().unwrap_or(-1.0) >= 0.0 => b'f',
        StandPhase::Live => b'l',
    }
}

fn code_slot(c: u8) -> usize {
    FLOOD_CODES.iter().position(|x| *x == c).unwrap_or(FLOOD_CODES.len() - 1)
}

/// Most common non-`.` code of a block's per-code counts (ties to the earlier, rarer code).
#[must_use]
pub fn block_code(counts: &[u32; 7]) -> u8 {
    let mut best = (0u32, b'.');
    for (slot, c) in FLOOD_CODES.iter().enumerate().take(FLOOD_CODES.len() - 1) {
        if counts[slot] > best.0 {
            best = (counts[slot], *c);
        }
    }
    best.1
}

#[derive(Default)]
pub struct EcologyFloodDumpState {
    rows: Vec<Value>,
    first: Option<Value>,
    peak: Option<(u32, Value)>,
    history: Vec<Value>,
    samples: u32,
    stride: u32,
}

/// Writes the `ecology_flood` section.
pub fn dump_ecology_flood_section(
    arm: Res<SimDumpArm>,
    stands: Query<(&Chunk, &ChunkCellMatrix, &ChunkCellStand)>,
    cfg: Res<StandBurnConfig>,
    sim_time: Res<SimTimeMicros>,
    slow_elapsed: Option<Res<SlowDomainElapsedSecs>>,
    mut state: Local<EcologyFloodDumpState>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let eco_s = sim_time.0 as f64 / 1_000_000.0 + slow_elapsed.map(|s| s.0).unwrap_or(0.0);
    let now = eco_s as f32;
    // World extent in tiles from the loaded chunks.
    let (mut wx, mut wy) = (0i32, 0i32);
    for (chunk, m, _) in &stands {
        wx = wx.max((chunk.coord.x + 1) * m.size.x as i32);
        wy = wy.max((chunk.coord.y + 1) * m.size.y as i32);
    }
    if wx <= 0 || wy <= 0 {
        return;
    }
    let (bw, bh) = ((wx + BLOCK_TILES - 1) / BLOCK_TILES, (wy + BLOCK_TILES - 1) / BLOCK_TILES);
    let mut blocks = vec![[0u32; 7]; (bw * bh) as usize];
    let mut totals = [0u32; 7];
    for (chunk, m, stand) in &stands {
        let (sx, sy) = (m.size.x as i32, m.size.y as i32);
        if stand.kind.len() != (sx * sy) as usize || chunk.coord.x < 0 || chunk.coord.y < 0 {
            continue;
        }
        for y in 0..sy {
            for x in 0..sx {
                let i = (y * sx + x) as usize;
                let c = flood_state_code(stand, i, now, &cfg, m.moisture.get(i).copied().unwrap_or(0.4));
                let slot = code_slot(c);
                totals[slot] += 1;
                let (tx, ty) = (chunk.coord.x * sx + x, chunk.coord.y * sy + y);
                blocks[((ty / BLOCK_TILES) * bw + tx / BLOCK_TILES) as usize][slot] += 1;
            }
        }
    }
    let count = |c: u8| totals[code_slot(c)];
    state.rows.push(json!({
        "tick": arm.tick,
        "eco_s": (eco_s * 10.0).round() / 10.0,
        "live": count(b'l'),
        "flooded": count(b'f'),
        "drowned": count(b'w'),
        "dead": count(b'd'),
        "swept": count(b's'),
        "burnt": count(b'b'),
    }));
    // Map rows north-first (highest tile y first), one char per block.
    let map: Vec<String> = (0..bh)
        .rev()
        .map(|by| (0..bw).map(|bx| block_code(&blocks[(by * bw + bx) as usize]) as char).collect())
        .collect();
    let snap = json!({ "tick": arm.tick, "eco_s": (eco_s * 10.0).round() / 10.0, "rows_north_first": map });
    if state.first.is_none() {
        state.first = Some(snap.clone());
    }
    let wet = count(b'f') + count(b'w');
    if wet > 0 && state.peak.as_ref().is_none_or(|(p, _)| wet > *p) {
        state.peak = Some((wet, snap.clone()));
    }
    // Thinned history: every `stride`-th sample; halve (and double the stride) when full.
    state.stride = state.stride.max(1);
    if state.samples.is_multiple_of(state.stride) {
        state.history.push(snap.clone());
        if state.history.len() > HISTORY_MAPS_CAP {
            let kept: Vec<Value> = state.history.iter().step_by(2).cloned().collect();
            state.history = kept;
            state.stride *= 2;
        }
    }
    state.samples += 1;
    dump.put_value(
        "ecology_flood",
        json!({
            "block_tiles": BLOCK_TILES,
            "world_tiles": [wx, wy],
            "codes": {".": "no stand", "l": "live", "f": "flooded alive", "w": "drowned (submerged dead)",
                      "d": "dead exposed", "s": "swept/cleared", "b": "burnt/regrowth"},
            "rows": state.rows,
            "map_first": state.first,
            "map_peak_flood": state.peak.as_ref().map(|(_, v)| v.clone()),
            "map_latest": snap,
            "maps_history": state.history,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand(kind: StandKind) -> ChunkCellStand {
        let mut s = ChunkCellStand::new(1);
        s.kind[0] = kind;
        s.full_cap[0] = 0.6;
        s.fuel_cap[0] = 0.6;
        s
    }

    /// The code follows the drown clock: live → flooded → drowned → dead on recession; a swept
    /// stand reads `s`, never live, and bare ground with no history reads `.`.
    #[test]
    fn flood_code_tracks_live_flooded_drowned_dead_and_swept() {
        let cfg = StandBurnConfig::default();
        let tol = ChunkCellStand::flood_tolerance_s(StandKind::Timber, 15.0);
        let mut s = stand(StandKind::Timber);
        assert_eq!(flood_state_code(&s, 0, 0.0, &cfg, 0.4), b'l');
        s.apply_flood_submergence(&[15.0], 0.0);
        assert_eq!(flood_state_code(&s, 0, 10.0, &cfg, 0.4), b'f');
        s.apply_flood_submergence(&[15.0], tol + 1.0);
        assert_eq!(flood_state_code(&s, 0, tol + 1.0, &cfg, 0.4), b'w');
        s.apply_flood_submergence(&[0.0], tol + 2.0);
        assert_eq!(flood_state_code(&s, 0, tol + 2.0, &cfg, 0.4), b'd');
        // Stays dead long after the water is gone (no silent recovery).
        assert_eq!(flood_state_code(&s, 0, tol + 365.0 * 86_400.0, &cfg, 0.4), b'd');
        let mut swept = stand(StandKind::Timber);
        swept.clear_cell(0);
        assert_eq!(flood_state_code(&swept, 0, 0.0, &cfg, 0.4), b's');
        assert_eq!(flood_state_code(&stand(StandKind::Bare), 0, 0.0, &cfg, 0.4), b'.');
    }

    #[test]
    fn block_code_is_majority_with_rare_states_winning_ties() {
        let mut c = [0u32; 7];
        assert_eq!(block_code(&c), b'.');
        c[code_slot(b'.')] = 15;
        c[code_slot(b'l')] = 1;
        assert_eq!(block_code(&c), b'l', "any stand beats empty ground");
        c[code_slot(b'd')] = 1;
        assert_eq!(block_code(&c), b'd', "tie goes to the rarer dead state");
        c[code_slot(b'l')] = 5;
        assert_eq!(block_code(&c), b'l');
    }
}
