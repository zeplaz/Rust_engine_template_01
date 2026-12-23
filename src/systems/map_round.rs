//! Going round the map a part at a time: a slow whole-map field (drying wood, soil water, growth) is
//! worked on for the same number of cells every frame, whatever the size of the map. Each chunk is
//! told how long ago it was last visited, so its rates over time do not depend on the map size.

use std::hash::Hash;
use std::ops::Range;

use bevy::platform::collections::HashMap;

/// Cells one system works through per frame (640 x 640 tiles: 25 frames for a round).
pub const ROUND_CELLS_PER_FRAME: usize = 16_384;

/// Where one system is on its way round the chunks. Keep it in a `Local`.
#[derive(Clone, Debug)]
pub struct MapRound<K> {
    clock: f64,
    next: usize,
    seen: HashMap<K, f64>,
}

impl<K> Default for MapRound<K> {
    fn default() -> Self {
        Self { clock: 0.0, next: 0, seen: HashMap::default() }
    }
}

impl<K: Eq + Hash> MapRound<K> {
    /// Let `dt` pass and take the next chunks, by position in the caller's iteration order. A round
    /// begins at 0 and is complete when the range ends at `count`. The first turn takes every chunk,
    /// so nothing starts out unset.
    pub fn turn(&mut self, dt: f32, count: usize, cells_per_chunk: usize) -> Range<usize> {
        self.clock += f64::from(dt);
        let from = if self.next < count { self.next } else { 0 };
        let to = if self.seen.is_empty() {
            count
        } else {
            (from + (ROUND_CELLS_PER_FRAME / cells_per_chunk.max(1)).max(1)).min(count)
        };
        self.next = if to >= count { 0 } else { to };
        from..to
    }

    /// The next turn begins a new round.
    #[must_use]
    pub fn at_start(&self) -> bool {
        self.next == 0
    }

    /// Time since `chunk` was last visited (`dt` the first time); it counts as visited now.
    pub fn elapsed(&mut self, chunk: K, dt: f32) -> f32 {
        self.seen.insert(chunk, self.clock).map_or(dt, |last| (self.clock - last) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_costs_the_same_on_any_map_and_no_time_is_lost() {
        for count in [400_usize, 4000] {
            let mut round = MapRound::<usize>::default();
            let mut time = vec![0.0_f32; count];
            let mut visit = |round: &mut MapRound<usize>| {
                let turn = round.turn(0.5, count, 1024);
                for c in turn.clone() {
                    time[c] += round.elapsed(c, 0.5);
                }
                turn
            };
            assert_eq!(visit(&mut round), 0..count, "the first turn takes them all");
            let frames = count.div_ceil(16);
            for k in 0..frames {
                let turn = visit(&mut round);
                assert!(turn.len() <= 16, "{} chunks in one frame", turn.len());
                assert_eq!(turn.end == count, k + 1 == frames);
            }
            // Every chunk was visited again; the last ones are up to date.
            assert!(time.iter().all(|t| *t > 0.5));
            assert!((time[count - 1] - 0.5 * (frames + 1) as f32).abs() < 1e-3);
        }
    }

    #[test]
    fn a_map_that_shrinks_starts_a_new_round() {
        let mut round = MapRound::<usize>::default();
        for c in round.turn(1.0, 100, 1024) {
            round.elapsed(c, 1.0);
        }
        assert_eq!(round.turn(1.0, 100, 1024), 0..16);
        assert_eq!(round.turn(1.0, 10, 1024), 0..10);
        assert_eq!(round.turn(1.0, 0, 1024), 0..0);
    }
}
