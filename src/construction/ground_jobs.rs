//! Ground jobs (PLAN-CONSTRUCTION-MACHINES-v1, MACH-JOB): a site no truck can reach gets the
//! planned cut and fill of its way in worked off, tile by tile from the reachable end.
//!
//! [`GroundJobBook`] is written only here. The ground changes only through [`GroundDeformQueue`];
//! machines are ordered only by [`LogisticsOrderRequest`]. Machines at the work place work at
//! their kind's rate, otherwise a hand crew does, slowly. [`GroundJobsFrame`] is what a card and
//! the map read.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{route_to, Route, WayIn, WayInBlocked, WayInSet, SIDES};
use crate::construction::corridor_network::CorridorNetwork;
use crate::construction::site_staging::road_tiles;
use crate::economy::logistics::debris_block::tile_debris_impassable;
use crate::economy::logistics::orders::model::{MachineKind, OwnerId, SiteId, VehicleId};
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::machines::MACHINE_SPECS_PATH;
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineRow, MachineState, SiteRole, SiteRow};
use crate::economy::logistics::orders::travel::SiteLegRouteBook;
use crate::systems::sim_control::{SimControlState, SimStepClock};
use crate::terrain::ground_deform::{
    GroundDeformOp, GroundDeformQueue, GroundDeformSet, GroundDeltaBook, GroundDeltaJournal,
};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const TILE_AREA_M2: f32 = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;
/// Work (m of earth over a tile) to make a tile drivable where no earth has to move.
const SURFACE_M: f32 = 0.25;
/// Height goes to the ground queue in steps of at least this (m).
const PUSH_STEP_M: f32 = 0.25;
/// Less work than this (m3) left on a tile is none.
const DONE_M3: f32 = 0.5;
/// A machine this close (tiles) to the way or its near end is at the work place.
const WORK_REACH_TILES: i32 = 2;
/// An order to a machine not seen in the snapshot after this (sim s) was refused.
const SEND_WAIT_S: f32 = 10.0;
/// A job whose site has been gone this long (sim s) is dropped.
const SITE_GONE_S: f32 = 60.0;
/// After a load, routes are planned on the restored ground before a job may end (sim s).
const LOAD_GRACE_S: f32 = 30.0;

/// The kinds of earthwork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkKind {
    Rubble,
    Cut,
    SteepCut,
    Fill,
    /// Making a tile drivable without moving earth.
    Surface,
}

/// m3 per sim second by kind of work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct KindRates {
    pub rubble: f32,
    pub cut: f32,
    pub steep: f32,
    pub fill: f32,
    pub surface: f32,
}

impl KindRates {
    const fn new(rubble: f32, cut: f32, steep: f32, fill: f32, surface: f32) -> Self {
        Self { rubble, cut, steep, fill, surface }
    }

    #[must_use]
    pub fn get(&self, work: WorkKind) -> f32 {
        match work {
            WorkKind::Rubble => self.rubble,
            WorkKind::Cut => self.cut,
            WorkKind::SteepCut => self.steep,
            WorkKind::Fill => self.fill,
            WorkKind::Surface => self.surface,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MachineWork {
    pub work: KindRates,
}

/// Work rates, from the same file as the machine prices ([`MACHINE_SPECS_PATH`]).
#[derive(Resource, Clone, Debug, PartialEq, Deserialize)]
pub struct MachineWorkRates {
    pub dozer: MachineWork,
    pub excavator: MachineWork,
    pub loader: MachineWork,
    pub grader: MachineWork,
    pub hand_share: f32,
    pub steep_cut_m: f32,
}

impl Default for MachineWorkRates {
    fn default() -> Self {
        let of = |rubble, cut, steep, fill, surface| MachineWork { work: KindRates::new(rubble, cut, steep, fill, surface) };
        Self {
            dozer: of(8.0, 4.0, 0.0, 8.0, 8.0),
            excavator: of(5.0, 6.0, 5.0, 3.0, 0.0),
            loader: of(5.0, 1.5, 0.0, 5.0, 0.0),
            grader: of(0.0, 0.0, 0.0, 0.0, 10.0),
            hand_share: 0.1,
            steep_cut_m: 2.0,
        }
    }
}

impl MachineWorkRates {
    #[must_use]
    pub fn rate(&self, kind: MachineKind, work: WorkKind) -> f32 {
        let machine = match kind {
            MachineKind::Dozer => &self.dozer,
            MachineKind::Excavator => &self.excavator,
            MachineKind::Loader => &self.loader,
            MachineKind::Grader => &self.grader,
        };
        machine.work.get(work).max(0.0)
    }

    /// A hand crew: a share of the best machine's rate, never nothing, so no side is stuck.
    #[must_use]
    pub fn hand(&self, work: WorkKind) -> f32 {
        let best = MachineKind::ALL.into_iter().map(|k| self.rate(k, work)).fold(0.0, f32::max);
        (best.max(1.0) * self.hand_share).max(0.05)
    }

    /// The rates of a file; an unreadable one gives the built-in values and says why.
    #[must_use]
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str::<Self>(&text).map_err(|e| e.to_string()));
        match read {
            Ok(rates) => (rates, None),
            Err(why) => (Self::default(), Some(why)),
        }
    }
}

/// The work of one tile. Volumes in m3, done in this order: rubble, cut, fill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobTile {
    pub tile: [i32; 2],
    pub rubble_m3: f32,
    /// Natural (or built) ground dug.
    pub cut_m3: f32,
    pub fill_m3: f32,
    /// Work without volume ([`SURFACE_M`]).
    pub surface_m3: f32,
    pub done_m3: f32,
    /// Height change (m) already sent to the ground queue.
    pub pushed_m: f32,
}

impl JobTile {
    #[must_use]
    pub fn total_m3(&self) -> f32 {
        self.rubble_m3 + self.cut_m3 + self.fill_m3 + self.surface_m3
    }

    fn finished(&self) -> bool {
        self.total_m3() - self.done_m3 <= DONE_M3
    }

    fn cut_done_m3(&self) -> f32 {
        self.done_m3.min(self.rubble_m3 + self.cut_m3)
    }

    fn fill_done_m3(&self) -> f32 {
        (self.done_m3 - self.rubble_m3 - self.cut_m3).clamp(0.0, self.fill_m3)
    }

    /// What is worked next and how much of it is left.
    fn next_work(&self, steep_cut_m: f32) -> Option<(WorkKind, f32)> {
        let cut = if self.cut_m3 > steep_cut_m * TILE_AREA_M2 { WorkKind::SteepCut } else { WorkKind::Cut };
        let mut end = 0.0;
        [
            (WorkKind::Rubble, self.rubble_m3),
            (cut, self.cut_m3),
            (WorkKind::Fill, self.fill_m3),
            (WorkKind::Surface, self.surface_m3),
        ]
        .into_iter()
        .find_map(|(kind, m3)| {
            end += m3;
            (end - self.done_m3 > 1e-2).then(|| (kind, end - self.done_m3))
        })
    }

    /// Height change (m) the work done so far stands for.
    fn height_m(&self) -> f32 {
        (self.fill_done_m3() - self.cut_done_m3()) / TILE_AREA_M2
    }
}

/// Tiles of a planned way that need work, in way order. A tile whose damage still closes it counts
/// even when the plan moves no earth there.
#[must_use]
pub fn job_tiles(way: &WayIn) -> Vec<JobTile> {
    way.tiles
        .iter()
        .filter(|w| w.needs_work() || tile_debris_impassable(w.damage_m))
        .map(|w| {
            let cut = w.cut_m.max(0.0) * TILE_AREA_M2;
            let rubble = (w.damage_m.max(0.0) * TILE_AREA_M2).min(cut);
            let fill = w.fill_m.max(0.0) * TILE_AREA_M2;
            let surface = if cut + fill > DONE_M3 { 0.0 } else { SURFACE_M * TILE_AREA_M2 };
            JobTile {
                tile: w.tile.to_array(),
                rubble_m3: rubble,
                cut_m3: cut - rubble,
                fill_m3: fill,
                surface_m3: surface,
                ..Default::default()
            }
        })
        .collect()
}

/// A machine this job ordered to its work place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SentMachine {
    pub id: VehicleId,
    /// The order sim has taken the order.
    pub seen: bool,
    pub waited_s: f32,
}

/// One job: the way to one blocked site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundJob {
    /// Name of the works site: the same after a load.
    pub name: String,
    pub owner: OwnerId,
    pub drop: [i32; 2],
    /// Reachable tile machines are sent to.
    pub stand: [i32; 2],
    pub way: Vec<[i32; 2]>,
    /// What blocked the site when the job opened.
    pub reason: String,
    pub tiles: Vec<JobTile>,
    /// Finished tiles still to be marked as built surface: (tile, journal seq at the last step).
    pub to_seal: Vec<([i32; 2], u64)>,
    /// Work done under earlier plans of this job.
    pub carried_cut_m3: f32,
    pub carried_fill_m3: f32,
    pub carried_m3: f32,
    pub sent: Vec<SentMachine>,
    /// Machines the player ordered by hand while this job was open.
    pub barred: BTreeSet<VehicleId>,
    /// Off once the player takes one of the job's machines.
    pub auto_send: bool,
    pub absent_s: f32,
    pub grace_s: f32,
    /// Journal seq when all work was in the ground.
    #[serde(skip)]
    pub done_seq: Option<u64>,
    #[serde(skip)]
    pub at_work: Vec<(VehicleId, MachineKind)>,
    #[serde(skip)]
    pub by_hand: bool,
}

impl GroundJob {
    /// The tile worked now.
    #[must_use]
    pub fn front(&self) -> Option<usize> {
        self.tiles.iter().position(|t| !t.finished())
    }

    /// (cut, fill) done, m3.
    #[must_use]
    pub fn moved_m3(&self) -> (f32, f32) {
        self.tiles.iter().fold((self.carried_cut_m3, self.carried_fill_m3), |(c, f), t| {
            (c + t.cut_done_m3(), f + t.fill_done_m3())
        })
    }

    #[must_use]
    pub fn progress_01(&self) -> f32 {
        let total = self.carried_m3 + self.tiles.iter().map(JobTile::total_m3).sum::<f32>();
        let done = self.carried_m3 + self.tiles.iter().map(|t| t.done_m3).sum::<f32>();
        if self.front().is_none() || total <= 0.0 {
            1.0
        } else {
            (done / total).clamp(0.0, 1.0)
        }
    }

    fn near_work(&self, tile: [i32; 2]) -> bool {
        let at = IVec2::from_array(tile);
        std::iter::once(&self.stand)
            .chain(&self.way)
            .any(|t| (at - IVec2::from_array(*t)).abs().max_element() <= WORK_REACH_TILES)
    }
}

/// The tile before the first one to be worked, or a road beside the start of the way.
fn stand_tile(way: &[[i32; 2]], tiles: &[JobTile], roads: &HashSet<IVec2>) -> [i32; 2] {
    let first = tiles.first().and_then(|t| way.iter().position(|w| *w == t.tile)).unwrap_or(0);
    if first > 0 {
        return way[first - 1];
    }
    let start = way.first().copied().unwrap_or_default();
    SIDES
        .map(|s| IVec2::from_array(start) + s)
        .into_iter()
        .find(|t| roads.contains(t))
        .map_or(start, |t| t.to_array())
}

/// Ground jobs. Sole writer: this module (the save overlay hands rows to [`Self::restore`]).
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GroundJobBook {
    pub jobs: Vec<GroundJob>,
    /// Depot sites (`SiteId.0`) whose machines are only sent by hand.
    pub manual_depots: BTreeSet<u32>,
    /// Orders to write.
    #[serde(skip)]
    outbox: Vec<LogisticsOrderCommand>,
    /// Orders written by the jobs, to tell them from the player's.
    #[serde(skip)]
    ordered: Vec<LogisticsOrderCommand>,
}

/// What a planned way says about one blocked site.
pub struct BlockedWay<'a> {
    pub site: &'a SiteRow,
    pub way: &'a WayIn,
    pub reason: String,
    /// Journal seq the plan was made under.
    pub plan_seq: u64,
}

impl GroundJobBook {
    pub fn restore(&mut self, saved: Self) {
        *self = saved;
        for job in &mut self.jobs {
            job.grace_s = LOAD_GRACE_S;
        }
    }

    /// Open the job of a blocked site; a finished job still blocked takes a newer plan.
    pub fn take_way(&mut self, blocked: BlockedWay, roads: &HashSet<IVec2>) {
        let BlockedWay { site, way, reason, plan_seq } = blocked;
        let tiles = job_tiles(way);
        if tiles.is_empty() {
            return;
        }
        let line: Vec<[i32; 2]> = way.tiles.iter().map(|w| w.tile.to_array()).collect();
        let stand = stand_tile(&line, &tiles, roads);
        if let Some(job) = self.jobs.iter_mut().find(|j| j.name == site.name && j.drop == site.tile) {
            let done = job.front().is_none() && job.to_seal.is_empty();
            if done && job.done_seq.is_some_and(|seq| plan_seq >= seq) {
                let (cut, fill) = job.moved_m3();
                job.carried_m3 += job.tiles.iter().map(|t| t.done_m3).sum::<f32>();
                (job.carried_cut_m3, job.carried_fill_m3) = (cut, fill);
                (job.tiles, job.way, job.reason, job.done_seq) = (tiles, line, reason, None);
                if job.sent.is_empty() {
                    job.stand = stand;
                }
            }
            return;
        }
        self.jobs.push(GroundJob {
            name: site.name.clone(),
            owner: site.owner,
            drop: site.tile,
            stand,
            way: line,
            reason,
            tiles,
            to_seal: Vec::new(),
            carried_cut_m3: 0.0,
            carried_fill_m3: 0.0,
            carried_m3: 0.0,
            sent: Vec::new(),
            barred: BTreeSet::new(),
            auto_send: true,
            absent_s: 0.0,
            grace_s: 0.0,
            done_seq: None,
            at_work: Vec::new(),
            by_hand: false,
        });
    }

    /// Ends jobs whose site is gone or reachable again, and calls their machines back.
    fn close(
        &mut self,
        snap: &LogisticsOrdersSnapshot,
        legs: &SiteLegRouteBook,
        listed: impl Fn(SiteId) -> bool,
        secs: f32,
    ) {
        let Self { jobs, outbox, .. } = self;
        jobs.retain_mut(|job| {
            job.grace_s = (job.grace_s - secs).max(0.0);
            let works = |s: &&SiteRow| s.role == SiteRole::Construction && s.name == job.name;
            let over = match snap.sites.iter().filter(works).find(|s| s.tile == job.drop) {
                None => {
                    job.absent_s += secs;
                    // The drop point moved: a new job takes over at once.
                    snap.sites.iter().any(|s| works(&s)) || job.absent_s >= SITE_GONE_S
                }
                Some(site) => {
                    job.absent_s = 0.0;
                    let idle = job.front().is_none() && job.to_seal.is_empty();
                    job.grace_s <= 0.0
                        && match route_to(snap, legs, site.id) {
                            Route::Open => true,
                            Route::NoOrders => idle && !listed(site.id),
                            _ => false,
                        }
                }
            };
            if over {
                call_back(job, snap, outbox);
            }
            !over
        });
    }

    /// Follows the machines sent, sends the nearest free one that can do the work at the front,
    /// and calls them back when there is no work left.
    pub fn dispatch(&mut self, snap: &LogisticsOrdersSnapshot, rates: &MachineWorkRates, secs: f32) {
        let Self { jobs, outbox, manual_depots, .. } = self;
        let mut taken: BTreeSet<VehicleId> = jobs.iter().flat_map(|j| j.sent.iter().map(|s| s.id)).collect();
        for job in jobs {
            let stand = job.stand;
            job.sent.retain_mut(|sent| match snap.machines.iter().find(|m| m.id == sent.id) {
                None => false,
                Some(m) if m.tile == Some(stand) => {
                    sent.seen = true;
                    true
                }
                // Sent elsewhere or home since.
                Some(_) if sent.seen => false,
                Some(_) => {
                    sent.waited_s += secs;
                    sent.waited_s < SEND_WAIT_S
                }
            });
            let Some(front) = job.front() else {
                call_back(job, snap, outbox);
                continue;
            };
            let Some((work, _)) = job.tiles[front].next_work(rates.steep_cut_m) else { continue };
            let able = |kind| rates.rate(kind, work) > 0.0;
            let served = job.at_work.iter().any(|(_, kind)| able(*kind))
                || job.sent.iter().any(|s| snap.machines.iter().any(|m| m.id == s.id && able(m.kind)));
            if !job.auto_send || served {
                continue;
            }
            let distance = |m: &MachineRow| {
                snap.site(m.home)
                    .map_or(i32::MAX, |s| IVec2::from_array(s.tile).distance_squared(IVec2::from_array(stand)))
            };
            let pick = snap
                .machines
                .iter()
                .filter(|m| {
                    m.owner == job.owner
                        && m.tile.is_none()
                        && matches!(m.state, MachineState::InYard | MachineState::Returning)
                        && !m.held
                        && able(m.kind)
                        && !job.barred.contains(&m.id)
                        && !taken.contains(&m.id)
                        && !manual_depots.contains(&m.home.0)
                })
                .min_by(|a, b| {
                    rates
                        .rate(b.kind, work)
                        .total_cmp(&rates.rate(a.kind, work))
                        .then(distance(a).cmp(&distance(b)))
                        .then(a.id.cmp(&b.id))
                });
            if let Some(m) = pick {
                taken.insert(m.id);
                job.sent.push(SentMachine { id: m.id, seen: false, waited_s: 0.0 });
                outbox.push(LogisticsOrderCommand::SendMachine { owner: job.owner, vehicle: m.id, tile: stand });
            }
        }
    }

    /// An order that is not the jobs' own: the player's. It stands.
    pub fn note_order(&mut self, order: &LogisticsOrderCommand) {
        if let Some(i) = self.ordered.iter().position(|o| o == order) {
            self.ordered.remove(i);
            return;
        }
        let (LogisticsOrderCommand::SendMachine { vehicle, .. }
        | LogisticsOrderCommand::CallBackMachine { vehicle, .. }) = order
        else {
            return;
        };
        for job in &mut self.jobs {
            job.barred.insert(*vehicle);
            let before = job.sent.len();
            job.sent.retain(|s| s.id != *vehicle);
            if job.sent.len() != before {
                job.auto_send = false;
            }
        }
    }

    /// `secs` of work on every job. `queue_idle`: nothing was waiting for the ground, so all
    /// earlier steps are in `ground`.
    pub fn work(
        &mut self,
        snap: &LogisticsOrdersSnapshot,
        rates: &MachineWorkRates,
        secs: f32,
        ground: &GroundDeltaBook,
        journal_seq: u64,
        queue: &mut GroundDeformQueue,
    ) {
        let queue_idle = queue.is_empty();
        let mut busy: BTreeSet<VehicleId> = BTreeSet::new();
        for job in &mut self.jobs {
            let at_work: Vec<(VehicleId, MachineKind)> = snap
                .machines
                .iter()
                .filter(|m| {
                    m.owner == job.owner
                        && m.state == MachineState::OnSite
                        && !m.held
                        && !busy.contains(&m.id)
                        && m.tile.is_some_and(|t| job.near_work(t))
                })
                .map(|m| (m.id, m.kind))
                .collect();
            busy.extend(at_work.iter().map(|m| m.0));
            job.at_work = at_work;

            if job.front().is_none() && job.to_seal.is_empty() && job.done_seq.is_none() {
                job.done_seq = Some(journal_seq);
            }
            // A finished tile is the planned surface now: what is left of a hole or a heap on it
            // is no damage.
            job.to_seal.retain(|&(tile, after)| {
                if !queue_idle && journal_seq <= after {
                    return true;
                }
                let t = IVec2::from_array(tile);
                let delta = ground.delta_at(t.x, t.y);
                queue.push(GroundDeformOp::Restore { cells: vec![(t, delta, delta)] });
                false
            });

            let mut left_s = secs;
            while left_s > 1e-4 {
                let Some(front) = job.front() else { break };
                let Some((work, m3)) = job.tiles[front].next_work(rates.steep_cut_m) else { break };
                let machines: f32 = job.at_work.iter().map(|(_, kind)| rates.rate(*kind, work)).sum();
                job.by_hand = machines <= 0.0;
                let rate = if job.by_hand { rates.hand(work) } else { machines };
                let amount = m3.min(rate * left_s);
                left_s -= amount / rate;
                let tile = &mut job.tiles[front];
                tile.done_m3 += amount;
                let finished = tile.finished();
                if finished {
                    tile.done_m3 = tile.total_m3();
                }
                let step = tile.height_m() - tile.pushed_m;
                if step.abs() >= PUSH_STEP_M || (finished && step != 0.0) {
                    tile.pushed_m += step;
                    queue.push(GroundDeformOp::Grade { cells: vec![(IVec2::from_array(tile.tile), step)] });
                }
                if finished {
                    job.to_seal.push((tile.tile, journal_seq));
                }
            }
        }
    }
}

fn call_back(job: &mut GroundJob, snap: &LogisticsOrdersSnapshot, outbox: &mut Vec<LogisticsOrderCommand>) {
    for sent in job.sent.drain(..) {
        // Only one still on the job's own order (or not taken yet).
        if snap.machines.iter().any(|m| m.id == sent.id && (!sent.seen || m.tile == Some(job.stand))) {
            outbox.push(LogisticsOrderCommand::CallBackMachine { owner: job.owner, vehicle: sent.id });
        }
    }
}

/// Player control of the automatic sending.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundJobRequest {
    /// Whether the machines of a depot's yard are sent to jobs by themselves.
    SetAutoSend { depot: SiteId, on: bool },
}

/// Why a job stands still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundJobWait {
    Paused,
    NoGround,
    /// All planned work is done and trucks still have no way.
    StillBlocked,
}

impl GroundJobWait {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::NoGround => "the ground is not ready",
            Self::StillBlocked => "graded, still no way for trucks",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundJobStatus {
    Working { by_hand: bool },
    Waiting(GroundJobWait),
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundJobMachine {
    pub id: VehicleId,
    pub kind: MachineKind,
    /// At the work place; otherwise on the way.
    pub at_work: bool,
}

/// One job as a card or the map sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundJobState {
    /// `None` for a moment after a load.
    pub site: Option<SiteId>,
    pub name: String,
    pub owner: OwnerId,
    pub reason: String,
    /// Planned way, from the reachable end to the drop point.
    pub way: Vec<[i32; 2]>,
    pub stand: [i32; 2],
    /// Tile worked now.
    pub front: Option<[i32; 2]>,
    /// Kind of work due on that tile.
    pub next_work: Option<WorkKind>,
    pub progress_01: f32,
    pub machines: Vec<GroundJobMachine>,
    pub auto_send: bool,
    pub status: GroundJobStatus,
    /// Done so far. `cut + borrowed == fill + spoil`.
    pub cut_m3: f32,
    pub fill_m3: f32,
    /// Dug and hauled off or left over.
    pub spoil_m3: f32,
    /// Fill brought in.
    pub borrowed_m3: f32,
}

/// Published jobs. Sole writer: [`publish_ground_jobs_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct GroundJobsFrame {
    pub jobs: Vec<GroundJobState>,
    /// Depot sites (`SiteId.0`) whose machines are only sent by hand.
    pub manual_depots: BTreeSet<u32>,
}

fn job_state(job: &GroundJob, snap: &LogisticsOrdersSnapshot, paused: bool, ground_ready: bool) -> GroundJobState {
    let (cut, fill) = job.moved_m3();
    let mut machines: Vec<GroundJobMachine> = job
        .at_work
        .iter()
        .map(|&(id, kind)| GroundJobMachine { id, kind, at_work: true })
        .collect();
    for sent in &job.sent {
        if job.at_work.iter().all(|m| m.0 != sent.id) {
            if let Some(m) = snap.machines.iter().find(|m| m.id == sent.id) {
                machines.push(GroundJobMachine { id: m.id, kind: m.kind, at_work: false });
            }
        }
    }
    let status = if paused {
        GroundJobStatus::Waiting(GroundJobWait::Paused)
    } else if !ground_ready {
        GroundJobStatus::Waiting(GroundJobWait::NoGround)
    } else if job.front().is_none() {
        GroundJobStatus::Waiting(GroundJobWait::StillBlocked)
    } else {
        GroundJobStatus::Working { by_hand: job.by_hand || job.at_work.is_empty() }
    };
    GroundJobState {
        site: snap.sites.iter().find(|s| s.name == job.name && s.tile == job.drop).map(|s| s.id),
        name: job.name.clone(),
        owner: job.owner,
        reason: job.reason.clone(),
        way: job.way.clone(),
        stand: job.stand,
        front: job.front().map(|i| job.tiles[i].tile),
        // Set by the publisher, which has the rates.
        next_work: None,
        progress_01: job.progress_01(),
        machines,
        auto_send: job.auto_send,
        status,
        cut_m3: cut,
        fill_m3: fill,
        spoil_m3: (cut - fill).max(0.0),
        borrowed_m3: (fill - cut).max(0.0),
    }
}

/// Seconds of sim time due now: none on pause, more at speed.
fn due_secs(clock: Option<&SimStepClock>) -> f32 {
    clock.map_or(0.0, |c| c.due as f32 * c.step_secs())
}

pub fn load_machine_work_rates_system(mut rates: ResMut<MachineWorkRates>) {
    let path = crate::construction::pilot_catalog::repo_asset_path(MACHINE_SPECS_PATH);
    let (loaded, problem) = MachineWorkRates::load(&path);
    if let Some(why) = problem {
        warn!("construction machine work rates: {why}; using built-in values");
    }
    *rates = loaded;
}

/// Every frame: the player's machine orders and switches.
pub fn note_hand_machine_orders_system(
    mut orders: MessageReader<LogisticsOrderRequest>,
    mut switches: MessageReader<GroundJobRequest>,
    mut book: ResMut<GroundJobBook>,
) {
    for LogisticsOrderRequest(order) in orders.read() {
        if matches!(
            order,
            LogisticsOrderCommand::SendMachine { .. } | LogisticsOrderCommand::CallBackMachine { .. }
        ) {
            book.note_order(order);
        }
    }
    for &GroundJobRequest::SetAutoSend { depot, on } in switches.read() {
        if on {
            book.manual_depots.remove(&depot.0);
        } else {
            book.manual_depots.insert(depot.0);
        }
    }
}

pub fn open_ground_jobs_system(
    blocked: Res<WayInBlocked>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    network: Option<Res<CorridorNetwork>>,
    mut book: ResMut<GroundJobBook>,
) {
    if blocked.sites.is_empty() {
        return;
    }
    let roads = network.as_deref().map(road_tiles).unwrap_or_default();
    for row in blocked.sites.values() {
        let (Some(Ok(way)), Some((stamp, _)), Some(site)) = (&row.plan, row.planned, snapshot.0.site(row.site)) else {
            continue;
        };
        book.take_way(BlockedWay { site, way, reason: row.line(), plan_seq: stamp.2 }, &roads);
    }
}

pub fn close_ground_jobs_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    legs: Res<SiteLegRouteBook>,
    blocked: Res<WayInBlocked>,
    clock: Option<Res<SimStepClock>>,
    mut book: ResMut<GroundJobBook>,
) {
    let secs = due_secs(clock.as_deref());
    if secs > 0.0 && !book.jobs.is_empty() {
        book.close(&snapshot.0, &legs, |id| blocked.sites.contains_key(&id), secs);
    }
}

pub fn send_ground_job_machines_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    rates: Res<MachineWorkRates>,
    clock: Option<Res<SimStepClock>>,
    mut book: ResMut<GroundJobBook>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let secs = due_secs(clock.as_deref());
    if secs <= 0.0 {
        return;
    }
    book.dispatch(&snapshot.0, &rates, secs);
    for order in std::mem::take(&mut book.outbox) {
        book.ordered.push(order.clone());
        requests.write(LogisticsOrderRequest(order));
    }
    let extra = book.ordered.len().saturating_sub(64);
    book.ordered.drain(..extra);
}

pub fn work_ground_jobs_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    rates: Res<MachineWorkRates>,
    clock: Option<Res<SimStepClock>>,
    ground: Option<Res<GroundDeltaBook>>,
    journal: Option<Res<GroundDeltaJournal>>,
    mut book: ResMut<GroundJobBook>,
    mut queue: ResMut<GroundDeformQueue>,
) {
    let secs = due_secs(clock.as_deref());
    let (Some(ground), Some(journal)) = (ground, journal) else {
        return;
    };
    if secs <= 0.0 || ground.width == 0 || book.jobs.is_empty() {
        return;
    }
    book.work(&snapshot.0, &rates, secs, &ground, journal.seq, &mut queue);
}

pub fn publish_ground_jobs_system(
    book: Res<GroundJobBook>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    control: Option<Res<SimControlState>>,
    ground: Option<Res<GroundDeltaBook>>,
    rates: Res<MachineWorkRates>,
    mut frame: ResMut<GroundJobsFrame>,
) {
    let paused = control.is_some_and(|c| c.paused);
    let ready = ground.is_some_and(|g| g.width > 0);
    let next = |j: &GroundJob| j.front().and_then(|i| j.tiles[i].next_work(rates.steep_cut_m)).map(|(work, _)| work);
    let jobs: Vec<GroundJobState> = book
        .jobs
        .iter()
        .map(|j| GroundJobState { next_work: next(j), ..job_state(j, &snapshot.0, paused, ready) })
        .collect();
    if frame.jobs != jobs {
        frame.jobs = jobs;
    }
    if frame.manual_depots != book.manual_depots {
        frame.manual_depots.clone_from(&book.manual_depots);
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum GroundJobsSet {
    /// Player orders, every frame.
    Orders,
    /// Open, close and send.
    Manage,
    /// Earthwork into the ground queue. Nothing is ordered before it, so it cannot close a cycle.
    Work,
    Publish,
}

/// Registers the resources and systems of this module (called by the way-in registration).
pub fn add_ground_jobs(app: &mut App) {
    app.init_resource::<GroundJobBook>()
        .init_resource::<GroundJobsFrame>()
        .init_resource::<MachineWorkRates>()
        .init_resource::<GroundDeformQueue>()
        .add_message::<GroundJobRequest>()
        .add_message::<LogisticsOrderRequest>()
        .configure_sets(
            Update,
            (
                GroundJobsSet::Orders.before(GroundJobsSet::Manage),
                GroundJobsSet::Manage.after(WayInSet::Plan),
                GroundJobsSet::Work.before(GroundDeformSet::Drain),
                GroundJobsSet::Publish.after(GroundJobsSet::Manage),
            ),
        )
        .add_systems(Startup, load_machine_work_rates_system)
        .add_systems(
            Update,
            (
                note_hand_machine_orders_system.in_set(GroundJobsSet::Orders),
                (open_ground_jobs_system, close_ground_jobs_system, send_ground_job_machines_system)
                    .chain()
                    .in_set(GroundJobsSet::Manage)
                    .run_if(resource_exists::<LogisticsOrdersSnapshotRes>)
                    .run_if(resource_exists::<SiteLegRouteBook>)
                    .run_if(crate::systems::sim_control::sim_step_due),
                work_ground_jobs_system
                    .in_set(GroundJobsSet::Work)
                    .run_if(resource_exists::<LogisticsOrdersSnapshotRes>)
                    .run_if(crate::systems::sim_control::sim_step_due),
                publish_ground_jobs_system
                    .in_set(GroundJobsSet::Publish)
                    .run_if(resource_exists::<LogisticsOrdersSnapshotRes>),
            )
                .run_if(crate::gui::in_simulation_or_editor),
        );
}

#[cfg(test)]
mod tests {
    use super::super::WayTile;
    use super::*;
    use crate::economy::logistics::orders::sim::machines::MachineSpecs;
    use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
    use crate::terrain::generation::WorldGenDenseTerrainCache;
    use crate::terrain::ground_deform::GroundDeformPlugin;
    use crate::economy::logistics::orders::sim::LogisticsOrderCommand as C;

    const DROP: [i32; 2] = [14, 10];
    const CRATER: IVec2 = IVec2::new(13, 10);
    const HEAP: IVec2 = IVec2::new(12, 10);

    fn way() -> WayIn {
        let tile = |x, cut_m, fill_m, damage_m| WayTile { tile: IVec2::new(x, 10), cut_m, fill_m, damage_m };
        WayIn {
            tiles: vec![
                tile(11, 0.0, 0.0, 0.0),
                tile(12, 2.0, 0.0, 2.0),
                // A crater filled only as far as the grade needs.
                tile(13, 0.0, 2.0, -4.0),
                tile(14, 0.0, 0.0, 0.0),
            ],
            cut_m3: 2.0 * TILE_AREA_M2,
            fill_m3: 2.0 * TILE_AREA_M2,
        }
    }

    fn site() -> SiteRow {
        SiteRow {
            id: SiteId(9),
            name: "Repair works 1".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Construction,
            world_xz: [0.0, 0.0],
            tile: DROP,
            stock: Vec::new(),
            priority: 8,
        }
    }

    fn take(book: &mut GroundJobBook, way: &WayIn) {
        let row = site();
        book.take_way(BlockedWay { site: &row, way, reason: "rubble".into(), plan_seq: 0 }, &HashSet::new());
    }

    fn opened() -> GroundJobBook {
        let mut book = GroundJobBook::default();
        take(&mut book, &way());
        book
    }

    fn machine(id: u32, on_site: bool) -> MachineRow {
        MachineRow {
            id: VehicleId(id),
            owner: OwnerId::PLAYER,
            kind: MachineKind::Dozer,
            home: SiteId(1),
            state: if on_site { MachineState::OnSite } else { MachineState::InYard },
            tile: on_site.then_some([11, 10]),
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn snap(machines: Vec<MachineRow>) -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot { sites: vec![site()], machines, ..Default::default() }
    }

    fn work(book: &mut GroundJobBook, snap: &LogisticsOrdersSnapshot, secs: f32) {
        let mut queue = GroundDeformQueue::default();
        book.work(snap, &MachineWorkRates::default(), secs, &GroundDeltaBook::default(), 0, &mut queue);
    }

    #[test]
    fn a_blocked_site_gets_one_job_with_its_work() {
        let mut book = opened();
        take(&mut book, &way());
        assert_eq!(book.jobs.len(), 1);
        let job = &book.jobs[0];
        assert_eq!(job.tiles.iter().map(|t| t.tile).collect::<Vec<_>>(), vec![HEAP.to_array(), CRATER.to_array()]);
        assert_eq!(job.stand, [11, 10], "the tile before the first one worked");
        assert_eq!((job.tiles[0].rubble_m3, job.tiles[1].fill_m3), (2.0 * TILE_AREA_M2, 2.0 * TILE_AREA_M2));
    }

    #[test]
    fn work_starts_at_the_reachable_end_and_a_machine_is_ten_times_a_hand_crew() {
        let (mut by_hand, mut by_machine) = (opened(), opened());
        work(&mut by_hand, &snap(Vec::new()), 10.0);
        work(&mut by_machine, &snap(vec![machine(1, true)]), 10.0);
        for (book, m3) in [(&by_hand, 8.0), (&by_machine, 80.0)] {
            let tiles = &book.jobs[0].tiles;
            assert!((tiles[0].done_m3 - m3).abs() < 1e-3, "{}", tiles[0].done_m3);
            assert_eq!(tiles[1].done_m3, 0.0);
        }
        assert!(by_hand.jobs[0].by_hand && !by_machine.jobs[0].by_hand);
    }

    #[test]
    fn volume_balances() {
        let mut book = opened();
        for secs in [30.0, 40.0, 1000.0] {
            work(&mut book, &snap(vec![machine(1, true)]), secs);
            let state = job_state(&book.jobs[0], &snap(Vec::new()), false, true);
            assert!((state.cut_m3 + state.borrowed_m3 - state.fill_m3 - state.spoil_m3).abs() < 1e-2);
        }
        let state = job_state(&book.jobs[0], &snap(Vec::new()), false, true);
        assert_eq!((state.cut_m3, state.fill_m3), (2.0 * TILE_AREA_M2, 2.0 * TILE_AREA_M2));
        assert_eq!((state.progress_01, state.status), (1.0, GroundJobStatus::Waiting(GroundJobWait::StillBlocked)));
    }

    #[test]
    fn the_nearest_free_machine_is_sent_once_and_a_lost_one_leaves_the_job_open() {
        let rates = MachineWorkRates::default();
        let mut book = opened();
        let free = snap(vec![machine(1, false), machine(2, false)]);
        book.dispatch(&free, &rates, 1.0);
        book.dispatch(&free, &rates, 1.0);
        assert_eq!(book.outbox, vec![C::SendMachine { owner: OwnerId::PLAYER, vehicle: VehicleId(1), tile: [11, 10] }]);
        book.dispatch(&snap(vec![machine(1, true)]), &rates, 1.0);
        work(&mut book, &snap(vec![machine(1, true)]), 10.0);
        let done = book.jobs[0].tiles[0].done_m3;
        book.outbox.clear();
        book.dispatch(&snap(Vec::new()), &rates, 1.0);
        work(&mut book, &snap(Vec::new()), 10.0);
        assert!(book.jobs[0].sent.is_empty() && book.jobs[0].tiles[0].done_m3 > done);
    }

    #[test]
    fn a_player_who_calls_a_machine_back_is_not_overruled() {
        let rates = MachineWorkRates::default();
        let mut book = opened();
        let free = snap(vec![machine(1, false), machine(2, false)]);
        book.dispatch(&free, &rates, 1.0);
        let own = book.outbox.remove(0);
        book.ordered.push(own.clone());
        book.note_order(&own);
        assert!(book.jobs[0].auto_send, "its own order is not the player's");
        book.note_order(&C::CallBackMachine { owner: OwnerId::PLAYER, vehicle: VehicleId(1) });
        book.dispatch(&free, &rates, 1.0);
        assert!(book.outbox.is_empty() && !book.jobs[0].auto_send);
    }

    #[test]
    fn a_yard_switched_off_sends_nothing() {
        let mut book = opened();
        book.manual_depots.insert(1);
        book.dispatch(&snap(vec![machine(1, false)]), &MachineWorkRates::default(), 1.0);
        assert!(book.outbox.is_empty());
    }

    fn ground_app() -> App {
        let mut app = App::new();
        app.init_resource::<WorldGenParams>();
        app.add_plugins(GroundDeformPlugin);
        let n = 32 * 32;
        app.insert_resource(WorldGenDenseTerrainCache {
            width: 32,
            height: 32,
            elevation: vec![0.5; n],
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        });
        app.insert_resource(opened())
            .insert_resource(LogisticsOrdersSnapshotRes(snap(vec![machine(1, true)])))
            .init_resource::<MachineWorkRates>()
            .insert_resource(SimStepClock { due: 0, step_micros: 10_000_000, ..Default::default() })
            .add_systems(Update, work_ground_jobs_system.before(GroundDeformSet::Drain));
        app.world_mut()
            .resource_mut::<GroundDeformQueue>()
            .push(GroundDeformOp::Loose { cells: vec![(HEAP, 2.0), (CRATER, -4.0)] });
        app.update();
        app
    }

    #[test]
    fn pause_stops_the_work_and_the_finished_way_lets_trucks_pass() {
        let mut app = ground_app();
        let debris = |app: &App, t: IVec2| app.world().resource::<GroundDeltaBook>().debris_at(t.x, t.y);
        assert!(tile_debris_impassable(debris(&app, HEAP)) && tile_debris_impassable(debris(&app, CRATER)));
        app.update();
        assert_eq!(app.world().resource::<GroundJobBook>().jobs[0].tiles[0].done_m3, 0.0, "paused");
        app.world_mut().resource_mut::<SimStepClock>().due = 1;
        for _ in 0..30 {
            app.update();
        }
        let job = &app.world().resource::<GroundJobBook>().jobs[0];
        assert!(job.front().is_none() && job.to_seal.is_empty());
        for t in [HEAP, CRATER] {
            assert!(!tile_debris_impassable(debris(&app, t)), "{t}: {}", debris(&app, t));
        }
        let height = |t: IVec2| app.world().resource::<GroundDeltaBook>().delta_at(t.x, t.y);
        assert!(height(HEAP).abs() < 1e-2 && (height(CRATER) + 2.0).abs() < 1e-2);
    }

    #[test]
    fn a_save_keeps_the_progress() {
        let mut book = opened();
        work(&mut book, &snap(vec![machine(1, true)]), 10.0);
        let mut loaded = GroundJobBook::default();
        loaded.restore(ron::from_str(&ron::to_string(&book).expect("ron")).expect("load"));
        assert_eq!(loaded.jobs[0].tiles, book.jobs[0].tiles);
        assert_eq!(loaded.jobs[0].grace_s, LOAD_GRACE_S);
    }

    #[test]
    fn the_shipped_file_gives_prices_and_work_rates() {
        let path = crate::construction::pilot_catalog::repo_asset_path(MACHINE_SPECS_PATH);
        assert_eq!(MachineWorkRates::load(&path), (MachineWorkRates::default(), None));
        assert_eq!(MachineSpecs::load(&path).1, None);
    }
}
