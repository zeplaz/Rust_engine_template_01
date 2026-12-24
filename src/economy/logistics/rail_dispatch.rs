//! Rail dispatcher kernel (PLAN-RAIL-v2 RL-2 blocks, RL-1 double track, RL-3 passing loops).
//!
//! One kernel for every place a train may be stopped: block signals on the line, the yard throat,
//! the ends of a passing loop or a double-track stretch. A rail leg is a [`RailPath`]: blocks
//! between signals, each with its track count. A train has a length: it holds every block from its
//! locomotive back to the end of its last car.
//!
//! Rules (all in [`RailBoard::check_enter`]):
//! - **Blocks.** A train enters a block only when no other train holds that block (occupies it or
//!   has it reserved). It frees a block only when its last car has left it, so a following train
//!   waits behind the tail, and a train longer than a block holds several. A claim on a block
//!   another train holds fails: the first holder keeps it and the other waits.
//! - **Single track, direction.** Entering a run of single-track blocks (a *section*) from a
//!   passing place (yard, loop, double track), the train locks the section's direction up to the
//!   next passing place: an opposing train waits at its end. Followers in the same direction may
//!   enter behind it (block by block). On a line that is single track throughout, the whole
//!   yard-to-yard run is one section, claimed before leaving the yard, so two trains can never
//!   meet head-on inside it.
//! - **No head-on deadlock (RL-3).** A train enters a section only if it can also reserve its own
//!   track in the passing place at the far end (a loop's track for its direction). A yard has
//!   room for everyone, so a section ending in a yard reserves nothing.
//! - **Double track (RL-1).** Each direction runs on its own track: opposing trains never meet.
//!
//! The order sim owns a [`RailBoard`], rebuilt every tick from where the trains are (nothing to
//! save or drift), and gates train movement on it. The look reads [`RailSignalFrame`] only.

use std::collections::BTreeMap;

use bevy::math::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

use super::orders::model::{SiteId, VehicleId};

/// Length of the locomotive or of one wagon, metres (the spacing the look draws).
pub const CAR_M: f32 = 15.2;

/// Locomotive plus `wagons` wagons, metres.
#[must_use]
pub fn train_length_m(wagons: u8) -> f32 {
    CAR_M * (f32::from(wagons) + 1.0)
}

/// A block of track between two signals: a `block_m` grid cell of the map (so every leg running
/// over the same track sees the same block), split where the track count changes; or a whole
/// yard-to-yard line when no track geometry is known (`Line`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BlockId {
    Cell { x: i32, z: i32, double: bool },
    Line { a: u32, b: u32 },
}

impl BlockId {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Cell { x, z, double } => format!("{x},{z}{}", if *double { "=" } else { "" }),
            Self::Line { a, b } => format!("line {a}-{b}"),
        }
    }
}

/// One track of a block: single track is track 0 both ways; on double track each direction keeps
/// to its own track (0 for `dir > 0`, 1 otherwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TrackKey {
    pub block: BlockId,
    pub track: u8,
}

impl TrackKey {
    #[must_use]
    pub fn label(&self) -> String {
        if matches!(self.block, BlockId::Cell { double: true, .. }) {
            format!("{}/{}", self.block.label(), self.track)
        } else {
            self.block.label()
        }
    }
}

/// One block along a path: `[start_m, end_m)` from the path start; `dir` is the way the path runs
/// through the block (+1 / −1 on the block's canonical orientation, 0 = unclear: conflicts with
/// everyone); `tracks` 1 or 2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockSpan {
    pub block: BlockId,
    pub start_m: f32,
    pub end_m: f32,
    pub dir: i8,
    pub tracks: u8,
}

impl BlockSpan {
    #[must_use]
    pub fn key(&self) -> TrackKey {
        TrackKey { block: self.block, track: u8::from(self.tracks >= 2 && self.dir < 0) }
    }

    /// Double track (or a loop): a place where trains pass each other.
    #[must_use]
    pub const fn passing(&self) -> bool {
        self.tracks >= 2
    }
}

/// A rail leg as blocks, from the departure yard to the arrival yard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RailPath {
    pub spans: Vec<BlockSpan>,
}

impl RailPath {
    #[must_use]
    pub fn length_m(&self) -> f32 {
        self.spans.last().map_or(0.0, |s| s.end_m)
    }

    /// The block a train at `pos_m` is in; `None` at the departure yard (`pos_m <= 0`).
    #[must_use]
    pub fn span_at(&self, pos_m: f32) -> Option<usize> {
        if pos_m <= 0.0 || self.spans.is_empty() {
            return None;
        }
        Some(self.spans.iter().position(|s| pos_m < s.end_m).unwrap_or(self.spans.len() - 1))
    }

    /// A line with no geometry: one single-track block between the two yards.
    #[must_use]
    pub fn whole_line(from: u32, to: u32, length_m: f32) -> Self {
        let (a, b) = (from.min(to), from.max(to));
        Self {
            spans: vec![BlockSpan {
                block: BlockId::Line { a, b },
                start_m: 0.0,
                end_m: length_m.max(1e-3),
                dir: if from <= to { 1 } else { -1 },
                tracks: 1,
            }],
        }
    }

    /// Cut a polyline (tile units) into blocks: a signal at every `block_m` grid line and at every
    /// change of track count. `tracks(a, b)` is the track count of the stretch between two tiles.
    #[must_use]
    pub fn from_points(points: &[Vec2], tile_m: f32, block_m: f32, tracks: &dyn Fn(IVec2, IVec2) -> u8) -> Self {
        let cell_tiles = (block_m / tile_m.max(1e-3)).max(1.0);
        // (cell, double, metres, signed metres along the canonical orientation)
        let mut runs: Vec<(IVec2, bool, f32, f32)> = Vec::new();
        for w in points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            if len < 1e-5 {
                continue;
            }
            let double = tracks(a.floor().as_ivec2(), b.floor().as_ivec2()) >= 2;
            let d = b - a;
            let sign = if d.x > 1e-6 || (d.x.abs() <= 1e-6 && d.y > 0.0) { 1.0 } else { -1.0 };
            let n = (len / 0.5).ceil().max(1.0) as usize;
            let piece = len / n as f32;
            for k in 0..n {
                let mid = a + d * ((k as f32 + 0.5) / n as f32);
                let cell = (mid / cell_tiles).floor().as_ivec2();
                let m = piece * tile_m;
                match runs.last_mut() {
                    Some(r) if r.0 == cell && r.1 == double => {
                        r.2 += m;
                        r.3 += sign * m;
                    }
                    _ => runs.push((cell, double, m, sign * m)),
                }
            }
        }
        // A corner grazing the next cell for a few metres is not a block of its own.
        let graze = 0.2 * block_m;
        let mut i = 0;
        while i + 2 < runs.len() {
            if runs[i + 1].2 < graze && runs[i].0 == runs[i + 2].0 && runs[i].1 == runs[i + 2].1 {
                let (m, s) = (runs[i + 1].2 + runs[i + 2].2, runs[i + 1].3 + runs[i + 2].3);
                runs[i].2 += m;
                runs[i].3 += s;
                runs.drain(i + 1..i + 3);
            } else {
                i += 1;
            }
        }
        let mut spans = Vec::with_capacity(runs.len());
        let mut at = 0.0;
        for (cell, double, m, signed) in runs {
            let dir = if signed > 0.1 * m {
                1
            } else if signed < -0.1 * m {
                -1
            } else {
                0
            };
            spans.push(BlockSpan {
                block: BlockId::Cell { x: cell.x, z: cell.y, double },
                start_m: at,
                end_m: at + m,
                dir,
                tracks: if double { 2 } else { 1 },
            });
            at += m;
        }
        Self { spans }
    }

    /// The single-track section a train entering span `i` from a passing place must lock:
    /// `i..end`, and the passing place's track it must reserve at the far end (`None`: a yard).
    fn section(&self, i: usize) -> (std::ops::Range<usize>, Option<TrackKey>) {
        let end = (i..self.spans.len()).find(|&j| self.spans[j].passing()).unwrap_or(self.spans.len());
        (i..end, self.spans.get(end).map(BlockSpan::key))
    }
}

/// Why a train stands at a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HoldCause {
    /// The block ahead holds another train (following too close).
    BlockOccupied,
    /// The single-track section ahead is in use the other way.
    OpposingTrain,
    /// The loop / double-track track at the far end of the section is taken.
    PassingTrackBusy,
}

impl HoldCause {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::BlockOccupied => "block_occupied",
            Self::OpposingTrain => "opposing_train",
            Self::PassingTrackBusy => "passing_track_busy",
        }
    }
}

/// A train held this tick: the signal (the block it may not enter) and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailHold {
    pub at: TrackKey,
    pub cause: HoldCause,
}

/// Signals and reservations: what each train holds right now. Owned by the order sim, rebuilt
/// each tick from train positions ([`Self::begin_tick`] + [`Self::claim`]), then updated as trains
/// move in id order.
#[derive(Clone, Debug, Default)]
pub struct RailBoard {
    /// Track a train occupies or has reserved (the passing track at the end of its section).
    held: BTreeMap<TrackKey, VehicleId>,
    /// Direction locks on single-track blocks: every train in the section, with its direction.
    locks: BTreeMap<BlockId, Vec<(VehicleId, i8)>>,
    /// Trains held at a signal this tick.
    holds: BTreeMap<VehicleId, RailHold>,
    /// Ticks trains spent held, by signal and cause (cumulative; dump).
    pub held_ticks: BTreeMap<(TrackKey, HoldCause), u64>,
    /// Own yards joined by rail to the one each train was last in: `(ticks, yard)`, nearest
    /// first. Kept across ticks.
    pub reach: BTreeMap<VehicleId, Vec<(u32, SiteId)>>,
}

impl RailBoard {
    /// Forget positions (kept: cumulative hold counts).
    pub fn begin_tick(&mut self) {
        self.held.clear();
        self.locks.clear();
        self.holds.clear();
    }

    /// [`Self::claim_train`] for a train of the length yards build.
    pub fn claim(&mut self, train: VehicleId, path: &RailPath, pos_m: f32) -> bool {
        let wagons = crate::infrastructure::road_tier_table().rail.build_wagons;
        self.claim_train(train, path, pos_m, train_length_m(wagons))
    }

    /// Record what a train holds with its locomotive at `pos_m` on `path` and its last car
    /// `length_m` behind. At a yard (`span_at` = `None`) nothing. `false` if another train already
    /// holds a block under this one: that train keeps it, and [`Self::check_enter`] makes this
    /// one wait.
    pub fn claim_train(&mut self, train: VehicleId, path: &RailPath, pos_m: f32, length_m: f32) -> bool {
        let Some(head) = path.span_at(pos_m) else {
            return true;
        };
        // The part of the train still inside the departure yard holds no block.
        let tail = path.span_at(pos_m - length_m).unwrap_or(0);
        let mut clear = true;
        for j in tail..=head {
            let s = path.spans[j];
            clear &= *self.held.entry(s.key()).or_insert(train) == train;
            if !s.passing() {
                self.lock(train, s);
            }
        }
        if path.spans[head].passing() {
            return clear;
        }
        let (run, exit) = path.section(head);
        for j in run {
            self.lock(train, path.spans[j]);
        }
        if let Some(k) = exit {
            self.held.entry(k).or_insert(train);
        }
        clear
    }

    fn lock(&mut self, train: VehicleId, s: BlockSpan) {
        let l = self.locks.entry(s.block).or_default();
        if !l.iter().any(|(t, _)| *t == train) {
            l.push((train, s.dir));
        }
    }

    /// Drop everything `train` holds (it is about to claim its new position).
    pub fn release(&mut self, train: VehicleId) {
        self.held.retain(|_, t| *t != train);
        for l in self.locks.values_mut() {
            l.retain(|(t, _)| *t != train);
        }
        self.locks.retain(|_, l| !l.is_empty());
    }

    fn held_by_other(&self, key: TrackKey, train: VehicleId) -> bool {
        self.held.get(&key).is_some_and(|t| *t != train)
    }

    /// May `train` enter span `i` of `path` now? From a passing place (or the departure yard) into
    /// single track it also needs the whole section's direction and the far passing track.
    pub fn check_enter(&self, train: VehicleId, path: &RailPath, i: usize) -> Result<(), RailHold> {
        let Some(s) = path.spans.get(i).copied() else {
            return Ok(());
        };
        let at = s.key();
        if self.held_by_other(at, train) {
            return Err(RailHold { at, cause: HoldCause::BlockOccupied });
        }
        if s.passing() || (i > 0 && !path.spans[i - 1].passing()) {
            return Ok(());
        }
        let (run, exit) = path.section(i);
        for j in run {
            let sj = path.spans[j];
            let opposed = self
                .locks
                .get(&sj.block)
                .is_some_and(|l| l.iter().any(|(t, d)| *t != train && (*d != sj.dir || sj.dir == 0)));
            if opposed {
                return Err(RailHold { at, cause: HoldCause::OpposingTrain });
            }
        }
        if exit.is_some_and(|k| self.held_by_other(k, train)) {
            return Err(RailHold { at, cause: HoldCause::PassingTrackBusy });
        }
        Ok(())
    }

    /// Is the train holding `at` coming the other way along `path`? Signals never let two trains
    /// into that position; a train that turned round between signals can get there.
    #[must_use]
    pub fn head_on(&self, train: VehicleId, path: &RailPath, at: TrackKey) -> bool {
        let Some(mine) = path.spans.iter().find(|s| s.key() == at) else {
            return false;
        };
        let Some(&other) = self.held.get(&at).filter(|t| **t != train) else {
            return false;
        };
        self.locks
            .get(&at.block)
            .is_some_and(|l| l.iter().any(|(t, d)| *t == other && (*d != mine.dir || *d == 0)))
    }

    /// Note that `train` stands at a signal this tick.
    pub fn hold(&mut self, train: VehicleId, h: RailHold) {
        self.holds.insert(train, h);
        *self.held_ticks.entry((h.at, h.cause)).or_default() += 1;
    }

    /// Why `train` is held this tick, if it is.
    #[must_use]
    pub fn hold_of(&self, train: VehicleId) -> Option<RailHold> {
        self.holds.get(&train).copied()
    }

    /// Track held (occupied or reserved) and by which train.
    pub fn occupied(&self) -> impl Iterator<Item = (&TrackKey, &VehicleId)> {
        self.held.iter()
    }

    /// Is entering span `i` of `path` closed to any train right now (for signal aspects)?
    #[must_use]
    pub fn closed(&self, path: &RailPath, i: usize) -> bool {
        self.check_enter(VehicleId(u32::MAX), path, i).is_err()
    }
}

/// Signal aspect for the look, most restrictive first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SignalAspect {
    /// The block it protects is closed.
    Red,
    /// Open, but the next signal shows red.
    Yellow,
    Green,
}

/// One signal: at the start of a block, facing trains that run `dir_xz` (tile units).
#[derive(Clone, Debug, PartialEq)]
pub struct RailSignal {
    pub at_tile: Vec2,
    pub dir_xz: Vec2,
    pub protects: TrackKey,
    pub aspect: SignalAspect,
}

/// Read-only signal states for the look (RL-8) and the map. Sole writer:
/// `publish_rail_signal_frame_system`, from the order sim's [`RailBoard`] and the rail leg book.
#[derive(bevy::prelude::Resource, Clone, Debug, Default, PartialEq)]
pub struct RailSignalFrame {
    pub signals: Vec<RailSignal>,
    /// Track occupied or reserved, with the train.
    pub occupied: Vec<(TrackKey, VehicleId)>,
    pub revision: u64,
}

/// Point `m` metres along a polyline (tile units) and the direction there.
fn point_along(points: &[Vec2], tile_m: f32, m: f32) -> (Vec2, Vec2) {
    let mut left = m / tile_m.max(1e-3);
    for w in points.windows(2) {
        let len = w[0].distance(w[1]);
        if len > 1e-6 && left <= len {
            let d = (w[1] - w[0]) / len;
            return (w[0] + d * left, d);
        }
        left -= len;
    }
    let n = points.len();
    let d = if n >= 2 { (points[n - 1] - points[n - 2]).normalize_or_zero() } else { Vec2::ZERO };
    (points.last().copied().unwrap_or(Vec2::ZERO), d)
}

/// Build the signal frame: a signal at the start of every block of every planned leg (one per
/// block track and direction), red when the block is closed, yellow before a red one. Where legs
/// share a signal it shows the most restrictive of their aspects.
#[must_use]
pub fn signal_frame<'a>(
    board: &RailBoard,
    legs: impl Iterator<Item = (&'a RailPath, &'a [Vec2])>,
    tile_m: f32,
    revision: u64,
) -> RailSignalFrame {
    let mut at_signal = BTreeMap::new();
    let mut signals: Vec<RailSignal> = Vec::new();
    for (path, points) in legs {
        let closed: Vec<bool> = (0..path.spans.len()).map(|i| board.closed(path, i)).collect();
        for (i, s) in path.spans.iter().enumerate() {
            let aspect = if closed[i] {
                SignalAspect::Red
            } else if closed.get(i + 1).copied().unwrap_or(false) {
                SignalAspect::Yellow
            } else {
                SignalAspect::Green
            };
            let n = *at_signal.entry((s.key(), s.dir)).or_insert(signals.len());
            if let Some(signal) = signals.get_mut(n) {
                signal.aspect = signal.aspect.min(aspect);
            } else {
                let (at_tile, dir_xz) = point_along(points, tile_m, s.start_m);
                signals.push(RailSignal { at_tile, dir_xz, protects: s.key(), aspect });
            }
        }
    }
    RailSignalFrame { signals, occupied: board.occupied().map(|(k, t)| (*k, *t)).collect(), revision }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(_: IVec2, _: IVec2) -> u8 {
        1
    }

    /// A straight line 100 tiles (1.6 km at 16 m) cut into 400 m blocks.
    fn line() -> RailPath {
        RailPath::from_points(&[Vec2::new(0.5, 0.5), Vec2::new(100.5, 0.5)], 16.0, 400.0, &single)
    }

    #[test]
    fn a_line_is_cut_into_blocks_at_the_grid_and_reversed_paths_share_them() {
        let p = line();
        assert!((p.length_m() - 1600.0).abs() < 1.0);
        assert_eq!(p.spans.len(), 5, "{:?}", p.spans);
        let back = RailPath::from_points(&[Vec2::new(100.5, 0.5), Vec2::new(0.5, 0.5)], 16.0, 400.0, &single);
        let fwd: Vec<_> = p.spans.iter().map(|s| (s.block, s.dir)).collect();
        let mut rev: Vec<_> = back.spans.iter().map(|s| (s.block, -s.dir)).collect();
        rev.reverse();
        assert_eq!(fwd, rev, "same blocks, opposite directions");
    }

    #[test]
    fn followers_wait_one_block_behind_and_opposers_wait_for_the_section() {
        let p = line();
        let mut board = RailBoard::default();
        let (a, b) = (VehicleId(1), VehicleId(2));
        board.claim(a, &p, 200.0);
        assert_eq!(board.check_enter(b, &p, 0).map_err(|h| h.cause), Err(HoldCause::BlockOccupied));
        board.release(a);
        board.claim(a, &p, 700.0);
        assert!(board.check_enter(b, &p, 0).is_ok(), "one block behind is fine");
        let back = RailPath::from_points(&[Vec2::new(100.5, 0.5), Vec2::new(0.5, 0.5)], 16.0, 400.0, &single);
        assert_eq!(board.check_enter(b, &back, 0).map_err(|h| h.cause), Err(HoldCause::OpposingTrain));
    }

    #[test]
    fn a_follower_waits_until_the_last_car_has_cleared() {
        let p = line();
        let mut board = RailBoard::default();
        let (a, b) = (VehicleId(1), VehicleId(2));
        // The locomotive is in the second block, the last car still in the first.
        assert!(board.claim_train(a, &p, 500.0, 200.0));
        assert_eq!(board.check_enter(b, &p, 0).map_err(|h| h.cause), Err(HoldCause::BlockOccupied));
        board.release(a);
        assert!(board.claim_train(a, &p, 600.0, 200.0));
        assert!(board.check_enter(b, &p, 0).is_ok());
    }

    #[test]
    fn a_train_longer_than_a_block_holds_every_block_under_it() {
        let p = line();
        let mut board = RailBoard::default();
        assert!(board.claim_train(VehicleId(1), &p, 1000.0, 900.0));
        assert_eq!(board.occupied().count(), 3);
        for i in 0..3 {
            assert!(board.check_enter(VehicleId(2), &p, i).is_err(), "block {i}");
        }
    }

    #[test]
    fn a_claim_on_a_held_block_fails_and_the_first_holder_keeps_it() {
        let p = line();
        let mut board = RailBoard::default();
        let (a, b) = (VehicleId(1), VehicleId(2));
        assert!(board.claim(a, &p, 700.0));
        assert!(!board.claim(b, &p, 700.0));
        assert!(board.occupied().all(|(_, t)| *t == a));
        let i = p.span_at(700.0).expect("on line");
        assert!(board.check_enter(a, &p, i).is_ok());
        assert_eq!(board.check_enter(b, &p, i).map_err(|h| h.cause), Err(HoldCause::BlockOccupied));
    }

    #[test]
    fn double_track_lets_opposing_trains_pass() {
        let double = |_: IVec2, _: IVec2| 2u8;
        let p = RailPath::from_points(&[Vec2::new(0.5, 0.5), Vec2::new(100.5, 0.5)], 16.0, 400.0, &double);
        let back = RailPath::from_points(&[Vec2::new(100.5, 0.5), Vec2::new(0.5, 0.5)], 16.0, 400.0, &double);
        let mut board = RailBoard::default();
        board.claim(VehicleId(1), &p, 1000.0);
        let i = back.span_at(600.0).expect("on line");
        assert!(board.check_enter(VehicleId(2), &back, i).is_ok());
        assert!(board.check_enter(VehicleId(2), &back, 0).is_ok());
    }

    /// Run a train out from each end of `out`/`back`, the second called `delay` ticks later, by
    /// the order sim's rules. Returns the holds and whether both once stood in passing track.
    fn run_opposing(out: &RailPath, back: &RailPath, delay: usize) -> (Vec<(VehicleId, HoldCause)>, bool) {
        const STEP_M: f32 = 50.0;
        const TRAIN_M: f32 = 200.0;
        let paths = [out, back];
        let mut pos = [0.0_f32; 2];
        let mut board = RailBoard::default();
        let mut holds = Vec::new();
        let mut met = false;
        let running = |p: f32, path: &RailPath| p > 0.0 && p < path.length_m();
        for tick in 0..300 {
            board.begin_tick();
            for n in 0..2 {
                if running(pos[n], paths[n]) {
                    board.claim_train(VehicleId(n as u32), paths[n], pos[n], TRAIN_M);
                }
            }
            for n in 0..2 {
                let (id, path) = (VehicleId(n as u32), paths[n]);
                if pos[n] >= path.length_m() || (n == 1 && tick < delay) {
                    continue;
                }
                let to = (pos[n] + STEP_M).min(path.length_m());
                let first = path.span_at(pos[n]).unwrap_or(0);
                let last = path.span_at(to).expect("on the line");
                if let Some(h) = (first..=last).find_map(|i| board.check_enter(id, path, i).err()) {
                    holds.push((id, h.cause));
                    continue;
                }
                pos[n] = to;
                board.release(id);
                if running(to, path) {
                    assert!(board.claim_train(id, path, to, TRAIN_M), "tick {tick}: track shared");
                }
            }
            // No single-track block ever has both trains on it.
            let on = |n: usize| {
                let (p, path) = (pos[n], paths[n]);
                path.spans
                    .iter()
                    .filter(move |s| running(p, path) && s.start_m < p && s.end_m > p - TRAIN_M)
            };
            for a in on(0).filter(|s| !s.passing()) {
                assert!(on(1).all(|b| b.block != a.block), "tick {tick}: both on {:?}", a.block);
            }
            met |= (0..2).all(|n| on(n).any(BlockSpan::passing));
        }
        for n in 0..2 {
            assert!(pos[n] >= paths[n].length_m(), "train {n} stuck at {} m: {holds:?}", pos[n]);
        }
        (holds, met)
    }

    /// The 1.6 km line and its way back; double track between tiles `from` and `to`.
    fn both_ways(from: i32, to: i32) -> (RailPath, RailPath) {
        let mut points: Vec<Vec2> =
            [0, from, to, 100].iter().map(|&x| Vec2::new(x as f32 + 0.5, 0.5)).collect();
        let tracks = move |a: IVec2, b: IVec2| if a.x.min(b.x) >= from && a.x.max(b.x) <= to { 2u8 } else { 1 };
        let out = RailPath::from_points(&points, 16.0, 400.0, &tracks);
        points.reverse();
        (out, RailPath::from_points(&points, 16.0, 400.0, &tracks))
    }

    #[test]
    fn one_shared_track_makes_the_second_train_wait_and_two_tracks_do_not() {
        let back = RailPath::from_points(&[Vec2::new(100.5, 0.5), Vec2::new(0.5, 0.5)], 16.0, 400.0, &single);
        let (holds, met) = run_opposing(&line(), &back, 0);
        assert!(!met);
        // Held from the start until the first train is in, about 32 ticks of 50 m.
        assert!((30..=33).contains(&holds.len()), "{holds:?}");
        assert!(holds.iter().all(|h| *h == (VehicleId(1), HoldCause::OpposingTrain)));
        let (out, back) = both_ways(0, 100);
        let (holds, met) = run_opposing(&out, &back, 0);
        assert!(holds.is_empty() && met, "{holds:?}");
    }

    #[test]
    fn opposing_trains_meet_at_a_passing_loop_and_both_get_through() {
        // A 320 m loop in the middle, over two blocks, for a 200 m train.
        let (out, back) = both_ways(40, 60);
        assert_eq!(out.spans.iter().filter(|s| s.passing()).count(), 2);
        let (holds, met) = run_opposing(&out, &back, 0);
        assert!(met, "they crossed in the loop");
        assert!(holds.len() < 8, "a short wait for the tail, not for the line: {holds:?}");
        // Whenever the other train is called, both still arrive.
        for delay in 1..40 {
            run_opposing(&out, &back, delay);
        }
    }

    #[test]
    fn a_signal_shared_by_two_routes_shows_the_more_restrictive_aspect() {
        let route = |branch: i32| RailPath {
            spans: [0, branch]
                .iter()
                .enumerate()
                .map(|(i, &x)| BlockSpan {
                    block: BlockId::Cell { x, z: 0, double: false },
                    start_m: i as f32 * 1000.0,
                    end_m: (i + 1) as f32 * 1000.0,
                    dir: 1,
                    tracks: 1,
                })
                .collect(),
        };
        let (open, taken) = (route(1), route(2));
        let mut board = RailBoard::default();
        board.claim_train(VehicleId(1), &taken, 1500.0, 200.0);
        let points = [Vec2::new(0.5, 0.5), Vec2::new(125.5, 0.5)];
        let shared = TrackKey { block: open.spans[0].block, track: 0 };
        for legs in [[&open, &taken], [&taken, &open]] {
            let frame = signal_frame(&board, legs.into_iter().map(|p| (p, &points[..])), 16.0, 1);
            let at: Vec<_> = frame.signals.iter().filter(|s| s.protects == shared).collect();
            assert_eq!(at.len(), 1);
            assert_eq!(at[0].aspect, SignalAspect::Yellow);
        }
    }
}
