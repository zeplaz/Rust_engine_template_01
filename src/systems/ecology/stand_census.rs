//! Ecology publishes a world-wide stand census (P4) — HUD / AI / dumps / scenarios read only this.

use bevy::prelude::*;

use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::SlowDomainElapsedSecs;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;

use super::cell_stand::{ChunkCellStand, StandBurnConfig, StandKind, StandPhase};
use super::fuel_moisture::{effective_fuel_moisture01, ChunkCellFuelMoisture};

/// Aggregated stand counters — sole writer: [`publish_stand_census_system`].
#[derive(Resource, Debug, Clone, Default)]
pub struct StandCensus {
    pub live: u32,
    pub drowned: u32,
    pub dead: u32,
    pub fuel_moisture_mean: f32,
    /// Mean burn rate proxy for live stands (kind rate × dryness).
    pub live_burn_mean: f32,
    /// Mean burn rate proxy for exposed dead / flood-dead stands.
    pub dead_burn_mean: f32,
    /// `dead_burn_mean / live_burn_mean` when both populations non-empty.
    pub burn_rate_dead_over_live: f32,
}

/// Real seconds between census counts.
const CENSUS_PERIOD_S: f32 = 0.25;

/// The count so far of a round over the map.
#[derive(Clone, Copy, Default)]
pub struct CensusCount {
    live: u32,
    drowned: u32,
    dead: u32,
    moist_sum: f32,
    moist_n: u32,
    live_burn: f32,
    dead_burn: f32,
    live_n: u32,
    dead_n: u32,
}

pub fn publish_stand_census_system(
    stands: Query<(Entity, &ChunkCellMatrix, &ChunkCellStand, Option<&ChunkCellFuelMoisture>)>,
    burn_cfg: Res<StandBurnConfig>,
    sim_time: Res<SimTimeMicros>,
    slow_elapsed: Option<Res<SlowDomainElapsedSecs>>,
    mut census: ResMut<StandCensus>,
    real: Res<Time<Real>>,
    mut last_count_s: Local<Option<f32>>,
    mut count: Local<(crate::systems::map_round::MapRound<Entity>, CensusCount)>,
) {
    // Whole-map count (all ~400k cells): a summary for stage latches and the dump, so a few
    // times a second is enough, and a big map's count is spread over frames.
    let (round, count) = &mut *count;
    if round.at_start() {
        let t = real.elapsed_secs();
        if last_count_s.is_some_and(|l| t - l < CENSUS_PERIOD_S) {
            return;
        }
        *last_count_s = Some(t);
        *count = CensusCount::default();
    }
    let chunks = stands.iter().len();
    let cells = stands.iter().next().map_or(1, |(_, _, stand, _)| stand.kind.len());
    let turn = round.turn(0.0, chunks, cells);
    let now = ((sim_time.0 as f64 / 1_000_000.0)
        + slow_elapsed.map(|s| s.0).unwrap_or(0.0)) as f32;
    let CensusCount { live, drowned, dead, moist_sum, moist_n, live_burn, dead_burn, live_n, dead_n } = count;
    for (chunk, matrix, stand, fuel_m) in stands.iter().skip(turn.start).take(turn.len()) {
        round.elapsed(chunk, 0.0);
        let n = stand.kind.len().min((matrix.size.x * matrix.size.y) as usize);
        for i in 0..n {
            if stand.kind[i] == StandKind::Bare {
                continue;
            }
            let m = matrix.moisture.get(i).copied().unwrap_or(0.4);
            let phase = stand.phase(i, now, &burn_cfg, 0, 1, m);
            match phase {
                StandPhase::Drowned => *drowned += 1,
                StandPhase::Dead => *dead += 1,
                StandPhase::Live => *live += 1,
                _ => {}
            }
            let fine = fuel_m.and_then(|f| f.fine_01.get(i).copied());
            let eff = effective_fuel_moisture01(
                m,
                stand.flood_dead.get(i).copied().unwrap_or(false),
                stand.submerged_since.get(i).copied().unwrap_or(-1.0) >= 0.0,
                fine,
            );
            *moist_sum += eff;
            *moist_n += 1;
            let rate = burn_cfg.rate(stand.kind[i]) * (1.0 - eff).max(0.05);
            let submerged = stand.submerged_since.get(i).copied().unwrap_or(-1.0) >= 0.0;
            match phase {
                StandPhase::Live => {
                    *live_burn += rate;
                    *live_n += 1;
                }
                StandPhase::Dead if !submerged => {
                    *dead_burn += rate;
                    *dead_n += 1;
                }
                _ if stand.flood_dead.get(i).copied().unwrap_or(false) && !submerged => {
                    *dead_burn += rate;
                    *dead_n += 1;
                }
                _ => {}
            }
        }
    }
    if turn.end < chunks {
        return;
    }
    let CensusCount { live, drowned, dead, moist_sum, moist_n, live_burn, dead_burn, live_n, dead_n } = *count;
    census.live = live;
    census.drowned = drowned;
    census.dead = dead;
    census.fuel_moisture_mean = if moist_n > 0 {
        moist_sum / moist_n as f32
    } else {
        0.0
    };
    census.live_burn_mean = if live_n > 0 {
        live_burn / live_n as f32
    } else {
        0.0
    };
    census.dead_burn_mean = if dead_n > 0 {
        dead_burn / dead_n as f32
    } else {
        0.0
    };
    census.burn_rate_dead_over_live = if live_n > 0 && dead_n > 0 {
        census.dead_burn_mean / census.live_burn_mean.max(1e-4)
    } else {
        0.0
    };
}
