//! Ground jobs (PLAN-CONSTRUCTION-MACHINES-v1, MACH-JOB): a site no truck can reach gets the
//! planned cut and fill of its way in worked off, tile by tile from the reachable end. A player
//! may also order earthwork on any area ([`GroundJobRequest::OrderLand`]): the same job, with no
//! works site behind it.
//!
//! [`GroundJobBook`] is written only here. The ground changes only through [`GroundDeformQueue`];
//! machines are ordered only by [`LogisticsOrderRequest`]. Machines at the work place work at
//! their kind's rate, otherwise a hand crew does, slowly. [`GroundJobsFrame`] is what a card and
//! the map read.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[path = "road_crews.rs"]
pub mod road_crews;
#[path = "wreck_clearing.rs"]
pub mod wreck_clearing;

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
/// Most tiles of one land order.
pub const LAND_MAX_TILES: usize = 400;
/// Deepest dig (rubble and cut together) and highest fill ordered on one tile (m).
pub const LAND_MAX_M: f32 = 6.0;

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
    #[serde(default = "no_earthwork")]
    pub roller: MachineWork,
    pub hand_share: f32,
    pub steep_cut_m: f32,
}

/// A roller only finishes roads ([`road_crews`]).
const fn no_earthwork() -> MachineWork {
    MachineWork { work: KindRates::new(0.0, 0.0, 0.0, 0.0, 0.0) }
}

impl Default for MachineWorkRates {
    fn default() -> Self {
        let of = |rubble, cut, steep, fill, surface| MachineWork { work: KindRates::new(rubble, cut, steep, fill, surface) };
        Self {
            dozer: of(8.0, 4.0, 0.0, 8.0, 8.0),
            excavator: of(5.0, 6.0, 5.0, 3.0, 0.0),
            loader: of(5.0, 1.5, 0.0, 5.0, 0.0),
            grader: of(0.0, 0.0, 0.0, 0.0, 10.0),
            roller: no_earthwork(),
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
            MachineKind::Roller => &self.roller,
            MachineKind::FireEngine => return 0.0,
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

/// What the player orders on one tile: separate amounts (m, never negative). `rubble_m` is pushed
/// off, `cut_m` of ground under it dug, `fill_m` brought in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LandTile {
    pub tile: [i32; 2],
    pub rubble_m: f32,
    pub cut_m: f32,
    pub fill_m: f32,
}

/// Why a land order is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandOrderProblem {
    Nothing,
    TooManyTiles,
    OffMap,
    TooDeep,
    BadValue,
    /// Every tile with work is in another open job.
    Taken,
    NoGround,
}

impl LandOrderProblem {
    /// Reads after "Cannot order: ".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nothing => "there is nothing to do there",
            Self::TooManyTiles => "the area has too many tiles (400 at most)",
            Self::OffMap => "part of the area is off the map",
            Self::TooDeep => "a tile is too deep or too high (6 m at most)",
            Self::BadValue => "a height is below zero or not a number",
            Self::Taken => "that ground is already being worked",
            Self::NoGround => "the ground is not ready",
        }
    }
}

/// The last refused land order of one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LandRefusal {
    pub problem: LandOrderProblem,
    /// Higher for every refusal, so the same one twice is seen twice.
    pub seq: u32,
}

/// The tiles of an order as job tiles; a tile named twice counts once.
fn land_tiles(tiles: &[LandTile]) -> Vec<JobTile> {
    let mut seen = HashSet::new();
    tiles
        .iter()
        .filter(|t| seen.insert(t.tile))
        .map(|t| JobTile {
            tile: t.tile,
            rubble_m3: t.rubble_m.max(0.0) * TILE_AREA_M2,
            cut_m3: t.cut_m.max(0.0) * TILE_AREA_M2,
            fill_m3: t.fill_m.max(0.0) * TILE_AREA_M2,
            ..Default::default()
        })
        .collect()
}

/// `None`: the order can be taken on a map of `map_size` tiles.
#[must_use]
pub fn land_order_problem(tiles: &[LandTile], map_size: UVec2) -> Option<LandOrderProblem> {
    if tiles.is_empty() {
        return Some(LandOrderProblem::Nothing);
    }
    if tiles.len() > LAND_MAX_TILES {
        return Some(LandOrderProblem::TooManyTiles);
    }
    for t in tiles {
        if [t.rubble_m, t.cut_m, t.fill_m].iter().any(|m| !m.is_finite() || *m < 0.0) {
            return Some(LandOrderProblem::BadValue);
        }
        let at = IVec2::from_array(t.tile);
        if at.cmplt(IVec2::ZERO).any() || at.as_uvec2().cmpge(map_size).any() {
            return Some(LandOrderProblem::OffMap);
        }
        if t.rubble_m + t.cut_m > LAND_MAX_M || t.fill_m > LAND_MAX_M {
            return Some(LandOrderProblem::TooDeep);
        }
    }
    land_tiles(tiles).iter().all(JobTile::finished).then_some(LandOrderProblem::Nothing)
}

/// Seconds of work an order takes, driving not counted. `None` is a hand crew; work the kind
/// cannot do goes at the hand rate.
#[must_use]
pub fn land_work_secs(tiles: &[LandTile], kind: Option<MachineKind>, rates: &MachineWorkRates) -> f32 {
    let mut secs = 0.0;
    for mut tile in land_tiles(tiles) {
        while !tile.finished() {
            let Some((work, m3)) = tile.next_work(rates.steep_cut_m) else { break };
            let machine = kind.map_or(0.0, |k| rates.rate(k, work));
            secs += m3 / if machine > 0.0 { machine } else { rates.hand(work) };
            tile.done_m3 += m3;
        }
    }
    secs
}

/// Work order from the stand: always the nearest tile left, of equals the one with the fewest
/// neighbours left, so no corner is left behind.
fn in_work_order(mut left: Vec<JobTile>, stand: [i32; 2]) -> Vec<JobTile> {
    let mut open: HashSet<IVec2> = left.iter().map(|t| IVec2::from_array(t.tile)).collect();
    let stand = IVec2::from_array(stand);
    let mut at = stand;
    let mut out = Vec::with_capacity(left.len());
    while let Some(i) = (0..left.len()).min_by_key(|&i| {
        let t = IVec2::from_array(left[i].tile);
        let step = (t - at).abs();
        let around = SIDES.iter().filter(|s| open.contains(&(t + **s))).count();
        (step.x + step.y, around, t.distance_squared(stand), t.y, t.x)
    }) {
        let tile = left.swap_remove(i);
        at = IVec2::from_array(tile.tile);
        open.remove(&at);
        out.push(tile);
    }
    out
}

/// A machine this job ordered to its work place.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SentMachine {
    pub id: VehicleId,
    /// The order sim has taken the order.
    pub seen: bool,
    pub waited_s: f32,
}

/// One job: the way to one blocked site, or a land order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundJob {
    /// Name of the works site: the same after a load.
    pub name: String,
    pub owner: OwnerId,
    /// Number of a land order; `None` for the way in to a works site.
    #[serde(default)]
    pub land: Option<u32>,
    /// The machine kind a land order asked for.
    #[serde(default)]
    pub prefer: Option<MachineKind>,
    /// The drop point of the site; the stand of a land order.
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
    /// The side's hand crew is at an earlier land order.
    #[serde(skip)]
    pub no_crew: bool,
}

impl GroundJob {
    fn fresh(name: String, owner: OwnerId, drop: [i32; 2], stand: [i32; 2], reason: String) -> Self {
        Self {
            name,
            owner,
            land: None,
            prefer: None,
            drop,
            stand,
            way: Vec::new(),
            reason,
            tiles: Vec::new(),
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
            no_crew: false,
        }
    }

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
    /// Number of the last land order; none is used twice.
    #[serde(default)]
    pub next_land: u32,
    /// Burnt-out vehicles being cleared.
    #[serde(default)]
    pub wrecks: Vec<wreck_clearing::WreckJob>,
    /// Roads and railways being built.
    #[serde(default)]
    pub roads: Vec<road_crews::RoadJob>,
    /// The last refused land order of each side.
    #[serde(skip)]
    refused: BTreeMap<OwnerId, LandRefusal>,
    #[serde(skip)]
    refusals: u32,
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
    /// Every machine sent to a job of any kind.
    fn machines_in_use(&self) -> BTreeSet<VehicleId> {
        let ground = self.jobs.iter().flat_map(|j| j.sent.iter());
        let wrecks = self.wrecks.iter().filter_map(|j| j.sent.as_ref());
        let roads = self.roads.iter().flat_map(|j| j.sent.iter().flatten()).map(|m| &m.sent);
        ground.chain(wrecks).chain(roads).map(|s| s.id).collect()
    }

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
        let same = |j: &&mut GroundJob| j.land.is_none() && j.name == site.name && j.drop == site.tile;
        let new_ground: HashSet<[i32; 2]> = tiles.iter().map(|t| t.tile).collect();
        if let Some(job) = self.jobs.iter_mut().find(same) {
            let done = job.front().is_none() && job.to_seal.is_empty();
            if done && job.done_seq.is_some_and(|seq| plan_seq >= seq) {
                let (cut, fill) = job.moved_m3();
                job.carried_m3 += job.tiles.iter().map(|t| t.done_m3).sum::<f32>();
                (job.carried_cut_m3, job.carried_fill_m3) = (cut, fill);
                (job.tiles, job.way, job.reason, job.done_seq) = (tiles, line, reason, None);
                if job.sent.is_empty() {
                    job.stand = stand;
                }
                self.leave_to_way(&new_ground);
            }
            return;
        }
        self.leave_to_way(&new_ground);
        let job = GroundJob::fresh(site.name.clone(), site.owner, site.tile, stand, reason);
        self.jobs.push(GroundJob { way: line, tiles, ..job });
    }

    /// A way in to a site goes before land orders: they leave the tiles it needs, so no tile is
    /// graded by two jobs. What they moved there stays counted.
    fn leave_to_way(&mut self, way: &HashSet<[i32; 2]>) {
        for job in self.jobs.iter_mut().filter(|j| j.land.is_some()) {
            let (left, kept): (Vec<_>, Vec<_>) =
                std::mem::take(&mut job.tiles).into_iter().partition(|t| !t.finished() && way.contains(&t.tile));
            job.tiles = kept;
            for t in &left {
                job.carried_cut_m3 += t.cut_done_m3();
                job.carried_fill_m3 += t.fill_done_m3();
                job.carried_m3 += t.done_m3;
            }
            job.way.retain(|t| !way.contains(t));
        }
    }

    /// Takes a land order: its job number, or the refusal is noted for the side.
    pub fn order_land(
        &mut self,
        owner: OwnerId,
        kind: MachineKind,
        tiles: &[LandTile],
        snap: &LogisticsOrdersSnapshot,
        map_size: UVec2,
    ) -> Option<u32> {
        match self.open_land(owner, kind, tiles, snap, map_size) {
            Ok(number) => {
                self.refused.remove(&owner);
                Some(number)
            }
            Err(problem) => {
                self.refusals += 1;
                self.refused.insert(owner, LandRefusal { problem, seq: self.refusals });
                None
            }
        }
    }

    fn open_land(
        &mut self,
        owner: OwnerId,
        kind: MachineKind,
        tiles: &[LandTile],
        snap: &LogisticsOrdersSnapshot,
        map_size: UVec2,
    ) -> Result<u32, LandOrderProblem> {
        if map_size.min_element() == 0 {
            return Err(LandOrderProblem::NoGround);
        }
        if let Some(problem) = land_order_problem(tiles, map_size) {
            return Err(problem);
        }
        // A land order holds its whole area, also the tiles with nothing to move.
        let taken: HashSet<[i32; 2]> = self
            .jobs
            .iter()
            .flat_map(|j| {
                let area = j.land.map(|_| j.way.iter().copied()).into_iter().flatten();
                j.tiles.iter().map(|t| t.tile).chain(area)
            })
            .collect();
        let mut area = land_tiles(tiles);
        area.retain(|t| !taken.contains(&t.tile));
        if area.iter().all(JobTile::finished) {
            return Err(LandOrderProblem::Taken);
        }
        let depots: Vec<IVec2> =
            snap.sites_of(owner, SiteRole::Depot).map(|s| IVec2::from_array(s.tile)).collect();
        let far = |t: &&JobTile| {
            let at = IVec2::from_array(t.tile);
            (depots.iter().map(|d| d.distance_squared(at)).min().unwrap_or(0), at.y, at.x)
        };
        let Some(stand) = area.iter().min_by_key(far).map(|t| t.tile) else {
            return Err(LandOrderProblem::Taken);
        };
        let mut work = in_work_order(area, stand);
        let line: Vec<[i32; 2]> = work.iter().map(|t| t.tile).collect();
        work.retain(|t| !t.finished());
        self.next_land += 1;
        let number = self.next_land;
        let name = format!("Ground work {number}");
        let job = GroundJob::fresh(name, owner, stand, stand, "Ground work ordered".to_owned());
        self.jobs.push(GroundJob { land: Some(number), prefer: Some(kind), way: line, tiles: work, ..job });
        Ok(number)
    }

    /// Ends a land order where it stands: its machines are called back and the ground stays.
    /// Tiles already finished are still sealed before the job goes.
    pub fn cancel_land(&mut self, number: u32, snap: &LogisticsOrdersSnapshot) {
        let Some(i) = self.jobs.iter().position(|j| j.land == Some(number)) else {
            return;
        };
        let Self { jobs, outbox, .. } = self;
        let job = &mut jobs[i];
        call_back(job, snap, outbox);
        job.tiles.retain(JobTile::finished);
        // The area is free and no longer shown as open work.
        job.way.clear();
        if job.to_seal.is_empty() {
            jobs.remove(i);
        }
    }

    /// Ends jobs whose site is gone or reachable again, and land orders that are done, and calls
    /// their machines back.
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
            // A land order has no works site: it ends when its work is in the ground.
            if job.land.is_some() {
                let over = job.front().is_none() && job.to_seal.is_empty();
                if over {
                    call_back(job, snap, outbox);
                }
                return !over;
            }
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
        let mut taken = self.machines_in_use();
        let Self { jobs, outbox, manual_depots, .. } = self;
        for job in jobs {
            let stand = job.stand;
            job.sent.retain_mut(|sent| follow_sent(sent, stand, snap, secs));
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
                    free_to_send(m, job.owner, &taken, manual_depots) && able(m.kind) && !job.barred.contains(&m.id)
                })
                .min_by(|a, b| {
                    // The kind a land order asked for comes first.
                    (Some(a.kind) != job.prefer)
                        .cmp(&(Some(b.kind) != job.prefer))
                        .then_with(|| rates.rate(b.kind, work).total_cmp(&rates.rate(a.kind, work)))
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
        for job in self.wrecks.iter_mut().filter(|j| j.sent.is_some_and(|s| s.id == *vehicle)) {
            (job.sent, job.auto_send) = (None, false);
        }
        for job in &mut self.roads {
            for sent in job.sent.iter_mut().filter(|m| m.is_some_and(|m| m.sent.id == *vehicle)) {
                (*sent, job.auto_send) = (None, false);
            }
        }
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
        // One hand crew per side for all its land orders, so many small orders are no faster.
        let mut crews: BTreeSet<OwnerId> = BTreeSet::new();
        // One op each for all sealing and grading: a flooded queue drops its oldest.
        let mut seals: Vec<(IVec2, f32, f32)> = Vec::new();
        let mut grades: Vec<(IVec2, f32)> = Vec::new();
        for job in &mut self.jobs {
            let at_work: Vec<(VehicleId, MachineKind)> = snap
                .machines
                .iter()
                .filter(|m| {
                    m.owner == job.owner
                        && m.kind != MachineKind::FireEngine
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
                seals.push((t, delta, delta));
                false
            });

            let mut left_s = secs;
            let mut has_crew = job.land.is_none();
            job.no_crew = false;
            while left_s > 1e-4 {
                let Some(front) = job.front() else { break };
                let Some((work, m3)) = job.tiles[front].next_work(rates.steep_cut_m) else { break };
                let machines: f32 = job.at_work.iter().map(|(_, kind)| rates.rate(*kind, work)).sum();
                job.by_hand = machines <= 0.0;
                if job.by_hand && !has_crew {
                    has_crew = crews.insert(job.owner);
                    if !has_crew {
                        job.no_crew = true;
                        break;
                    }
                }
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
                    grades.push((IVec2::from_array(tile.tile), step));
                }
                if finished {
                    job.to_seal.push((tile.tile, journal_seq));
                }
            }
        }
        if !seals.is_empty() {
            queue.push(GroundDeformOp::Restore { cells: seals });
        }
        if !grades.is_empty() {
            queue.push(GroundDeformOp::Grade { cells: grades });
        }
    }
}

/// Whether a machine sent to `stand` is still on that order.
fn follow_sent(sent: &mut SentMachine, stand: [i32; 2], snap: &LogisticsOrdersSnapshot, secs: f32) -> bool {
    match snap.machines.iter().find(|m| m.id == sent.id) {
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
    }
}

/// A machine of `owner` without work that may be sent by itself.
fn free_to_send(m: &MachineRow, owner: OwnerId, taken: &BTreeSet<VehicleId>, manual_depots: &BTreeSet<u32>) -> bool {
    m.owner == owner
        && m.tile.is_none()
        && matches!(m.state, MachineState::InYard | MachineState::Returning)
        && !m.held
        && !taken.contains(&m.id)
        && !manual_depots.contains(&m.home.0)
}

/// Only one still on the job's own order (or not taken yet) is called back.
fn still_ours(sent: &SentMachine, stand: [i32; 2], snap: &LogisticsOrdersSnapshot) -> bool {
    snap.machines.iter().any(|m| m.id == sent.id && (!sent.seen || m.tile == Some(stand)))
}

fn call_back(job: &mut GroundJob, snap: &LogisticsOrdersSnapshot, outbox: &mut Vec<LogisticsOrderCommand>) {
    for sent in job.sent.drain(..) {
        if still_ours(&sent, job.stand, snap) {
            outbox.push(LogisticsOrderCommand::CallBackMachine { owner: job.owner, vehicle: sent.id });
        }
    }
}

/// Player control of the ground jobs.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum GroundJobRequest {
    /// Whether the machines of a depot's yard are sent to jobs by themselves.
    SetAutoSend { depot: SiteId, on: bool },
    /// Earthwork on any area, with machines of `kind` first.
    OrderLand { owner: OwnerId, kind: MachineKind, tiles: Vec<LandTile> },
    /// Ends the land order with this number ([`GroundJobState::land`]).
    CancelLand { job: u32 },
}

/// Why a job stands still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundJobWait {
    Paused,
    NoGround,
    /// All planned work is done and trucks still have no way.
    StillBlocked,
    /// A land order without a machine, while the hand crew is at an earlier one.
    NoCrew,
}

impl GroundJobWait {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::NoGround => "the ground is not ready",
            Self::StillBlocked => "graded, still no way for trucks",
            Self::NoCrew => "no machine free, and the hand crew is at an earlier order",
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
    /// Number for cancelling a land order; `None` for the way in to a works site.
    pub land: Option<u32>,
    pub reason: String,
    /// Planned way, from the reachable end to the drop point. A land order: all tiles of its area
    /// in work order.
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
    /// The last refused land order of each side; gone once that side's next order is taken.
    pub refused: BTreeMap<OwnerId, LandRefusal>,
    /// Roads and railways being built, by line.
    pub roads: BTreeMap<u32, road_crews::RoadJob>,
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
    } else if job.front().is_none() && job.land.is_none() {
        GroundJobStatus::Waiting(GroundJobWait::StillBlocked)
    } else if job.no_crew {
        GroundJobStatus::Waiting(GroundJobWait::NoCrew)
    } else {
        // A land order with no front is only being sealed.
        GroundJobStatus::Working { by_hand: job.front().is_some() && (job.by_hand || job.at_work.is_empty()) }
    };
    GroundJobState {
        site: snap
            .sites
            .iter()
            .find(|s| job.land.is_none() && s.name == job.name && s.tile == job.drop)
            .map(|s| s.id),
        name: job.name.clone(),
        owner: job.owner,
        land: job.land,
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

/// Every frame: the player's machine orders, switches and land orders.
pub fn note_hand_machine_orders_system(
    mut orders: MessageReader<LogisticsOrderRequest>,
    mut requests: MessageReader<GroundJobRequest>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    ground: Option<Res<GroundDeltaBook>>,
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
    let empty = LogisticsOrdersSnapshot::default();
    let snap = snapshot.as_deref().map_or(&empty, |s| &s.0);
    let map_size = ground.as_deref().map_or(UVec2::ZERO, |g| UVec2::new(g.width, g.height));
    for request in requests.read() {
        match request {
            GroundJobRequest::SetAutoSend { depot, on: true } => {
                book.manual_depots.remove(&depot.0);
            }
            GroundJobRequest::SetAutoSend { depot, on: false } => {
                book.manual_depots.insert(depot.0);
            }
            GroundJobRequest::OrderLand { owner, kind, tiles } => {
                book.order_land(*owner, *kind, tiles, snap, map_size);
            }
            GroundJobRequest::CancelLand { job } => book.cancel_land(*job, snap),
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
    book.clear_wrecks(&snapshot.0, secs);
    for order in std::mem::take(&mut book.outbox) {
        if !matches!(order, LogisticsOrderCommand::ClearWreck { .. }) {
            book.ordered.push(order.clone());
        }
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
    if frame.refused != book.refused {
        frame.refused.clone_from(&book.refused);
    }
    let same = frame.roads.len() == book.roads.len() && book.roads.iter().all(|r| frame.roads.get(&r.line) == Some(r));
    if !same {
        frame.roads = book.roads.iter().map(|r| (r.line, r.clone())).collect();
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
                (open_ground_jobs_system, close_ground_jobs_system, road_crews::build_roads_system, send_ground_job_machines_system)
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

    const MAP: UVec2 = UVec2::new(32, 32);

    /// A 3 x 3 area with its west column at `x`, `cut_m` to dig on every tile.
    fn area(x: i32, cut_m: f32) -> Vec<LandTile> {
        (5..8)
            .flat_map(|z| (x..x + 3).map(move |x| LandTile { tile: [x, z], cut_m, ..Default::default() }))
            .collect()
    }

    fn depot() -> SiteRow {
        SiteRow { id: SiteId(1), name: "Depot".into(), role: SiteRole::Depot, tile: [2, 5], ..site() }
    }

    fn yard(machines: Vec<MachineRow>) -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot { sites: vec![depot()], machines, ..Default::default() }
    }

    fn order(book: &mut GroundJobBook, tiles: &[LandTile]) -> Option<u32> {
        book.order_land(OwnerId::PLAYER, MachineKind::Dozer, tiles, &yard(Vec::new()), MAP)
    }

    fn close(book: &mut GroundJobBook, secs: f32) {
        book.close(&yard(Vec::new()), &SiteLegRouteBook::default(), |_| false, secs);
    }

    #[test]
    fn a_land_order_opens_one_job_and_works_all_its_tiles() {
        let mut book = GroundJobBook::default();
        assert_eq!(order(&mut book, &area(20, 0.5)), Some(1));
        assert_eq!(book.jobs.len(), 1);
        let job = &book.jobs[0];
        assert_eq!((job.tiles.len(), job.stand), (9, [20, 5]), "the tile nearest the depot");
        assert_eq!(job.way[0], job.stand);
        for pair in job.way.windows(2) {
            let step = (IVec2::from_array(pair[0]) - IVec2::from_array(pair[1])).abs();
            assert_eq!(step.x + step.y, 1, "{pair:?}");
        }
        close(&mut book, 1000.0);
        assert_eq!(book.jobs.len(), 1, "no works site is no reason to drop it");
        work(&mut book, &yard(Vec::new()), 1.0e6);
        assert!(book.jobs[0].front().is_none());
        work(&mut book, &yard(Vec::new()), 1.0);
        close(&mut book, 1.0);
        assert!(book.jobs.is_empty());
        assert_eq!(order(&mut book, &area(20, 0.5)), Some(2), "a number is not used again");
    }

    #[test]
    fn a_cancelled_order_calls_its_machines_back_and_leaves_the_ground() {
        let mut app = App::new();
        app.init_resource::<GroundJobBook>()
            .add_message::<GroundJobRequest>()
            .add_message::<LogisticsOrderRequest>()
            .insert_resource(GroundDeltaBook { width: 32, height: 32, ..Default::default() })
            .insert_resource(LogisticsOrdersSnapshotRes(yard(Vec::new())))
            .add_systems(Update, note_hand_machine_orders_system);
        app.world_mut().write_message(GroundJobRequest::OrderLand {
            owner: OwnerId::PLAYER,
            kind: MachineKind::Dozer,
            tiles: area(20, 0.5),
        });
        app.update();
        app.insert_resource(LogisticsOrdersSnapshotRes(yard(vec![machine(1, false)])));
        let mut book = app.world_mut().resource_mut::<GroundJobBook>();
        book.dispatch(&yard(vec![machine(1, false)]), &MachineWorkRates::default(), 1.0);
        book.outbox.clear();
        app.world_mut().write_message(GroundJobRequest::CancelLand { job: 1 });
        app.update();
        let book = app.world().resource::<GroundJobBook>();
        assert!(book.jobs.is_empty());
        assert_eq!(book.outbox, vec![C::CallBackMachine { owner: OwnerId::PLAYER, vehicle: VehicleId(1) }]);
    }

    #[test]
    fn cancel_keeps_finished_tiles_until_they_are_sealed() {
        let mut book = GroundJobBook::default();
        order(&mut book, &area(20, 0.5));
        let one = book.jobs[0].tiles[0].total_m3() / MachineWorkRates::default().hand(WorkKind::Cut);
        work(&mut book, &yard(Vec::new()), 1.5 * one);
        book.cancel_land(1, &yard(Vec::new()));
        assert_eq!((book.jobs[0].tiles.len(), book.jobs[0].to_seal.len()), (1, 1));
        work(&mut book, &yard(Vec::new()), 1.0);
        close(&mut book, 1.0);
        assert!(book.jobs.is_empty());
    }

    #[test]
    fn the_ordered_kind_comes_first_then_another_then_a_hand_crew() {
        let rates = MachineWorkRates::default();
        let loader = MachineRow { kind: MachineKind::Loader, ..machine(2, false) };
        let send = |machines: Vec<MachineRow>| {
            let mut book = GroundJobBook::default();
            book.order_land(OwnerId::PLAYER, MachineKind::Loader, &area(20, 0.5), &yard(Vec::new()), MAP);
            book.dispatch(&yard(machines), &rates, 1.0);
            book
        };
        let sent = |book: &GroundJobBook| book.jobs[0].sent.iter().map(|s| s.id.0).collect::<Vec<_>>();
        assert_eq!(sent(&send(vec![machine(1, false), loader.clone()])), vec![2]);
        assert_eq!(sent(&send(vec![machine(1, false)])), vec![1], "a substitute");
        let mut none = send(Vec::new());
        work(&mut none, &yard(Vec::new()), 1.0);
        assert!(sent(&none).is_empty() && none.jobs[0].by_hand && none.jobs[0].tiles[0].done_m3 > 0.0);
    }

    #[test]
    fn a_second_order_loses_the_shared_tiles() {
        let mut book = GroundJobBook::default();
        order(&mut book, &area(20, 0.5));
        assert_eq!(order(&mut book, &area(22, 0.5)), Some(2));
        assert_eq!((book.jobs[1].tiles.len(), book.jobs[1].way.len()), (6, 6));
        let other = book.order_land(OwnerId(1), MachineKind::Dozer, &area(20, 0.5), &yard(Vec::new()), MAP);
        assert_eq!((other, book.jobs.len()), (None, 2));
        assert_eq!(book.refused.get(&OwnerId(1)).map(|r| r.problem), Some(LandOrderProblem::Taken));
    }

    #[test]
    fn a_way_in_takes_its_tiles_from_a_land_order() {
        let mut book = GroundJobBook::default();
        let needed: Vec<[i32; 2]> = job_tiles(&way()).iter().map(|t| t.tile).collect();
        let mut tiles: Vec<LandTile> =
            needed.iter().map(|&tile| LandTile { tile, cut_m: 0.5, ..Default::default() }).collect();
        tiles.extend(area(20, 0.5));
        order(&mut book, &tiles);
        take(&mut book, &way());
        assert_eq!((book.jobs.len(), book.jobs[0].tiles.len(), book.jobs[0].way.len()), (2, 9, 9));
        assert_eq!(book.jobs[1].tiles.len(), needed.len());
    }

    #[test]
    fn one_hand_crew_works_the_land_orders_one_after_another() {
        let mut book = GroundJobBook::default();
        order(&mut book, &area(20, 0.5));
        order(&mut book, &area(25, 0.5));
        work(&mut book, &yard(Vec::new()), 1.0);
        assert!(book.jobs[0].moved_m3().0 > 0.0 && !book.jobs[0].no_crew);
        assert!(book.jobs[1].moved_m3().0 == 0.0 && book.jobs[1].no_crew);
        let shown = job_state(&book.jobs[1], &yard(Vec::new()), false, true);
        assert_eq!(shown.status, GroundJobStatus::Waiting(GroundJobWait::NoCrew));
        book.cancel_land(1, &yard(Vec::new()));
        work(&mut book, &yard(Vec::new()), 1.0);
        assert!(book.jobs.iter().any(|j| j.land == Some(2) && j.moved_m3().0 > 0.0));
    }

    #[test]
    fn each_thing_wrong_with_an_order_is_named() {
        use LandOrderProblem as P;
        let tile = |tile, cut_m, fill_m| LandTile { tile, cut_m, fill_m, rubble_m: 0.0 };
        let cases = [
            (Vec::new(), P::Nothing),
            (vec![tile([1, 1], 0.0, 0.0)], P::Nothing),
            (vec![tile([1, 1], 1.0, 0.0); LAND_MAX_TILES + 1], P::TooManyTiles),
            (vec![tile([32, 1], 1.0, 0.0)], P::OffMap),
            (vec![tile([-1, 1], 1.0, 0.0)], P::OffMap),
            (vec![tile([1, 1], 6.5, 0.0)], P::TooDeep),
            (vec![tile([1, 1], 0.0, 6.5)], P::TooDeep),
            (vec![tile([1, 1], f32::NAN, 0.0)], P::BadValue),
            (vec![tile([1, 1], 0.0, -1.0)], P::BadValue),
        ];
        for (tiles, problem) in cases {
            assert_eq!(land_order_problem(&tiles, MAP), Some(problem));
            let mut book = GroundJobBook::default();
            assert_eq!(order(&mut book, &tiles), None);
            assert_eq!(book.refused.get(&OwnerId::PLAYER).map(|r| r.problem), Some(problem));
            assert!(book.jobs.is_empty() && book.next_land == 0);
        }
        assert_eq!(land_order_problem(&area(20, 6.0), MAP), None);
    }

    #[test]
    fn a_save_keeps_a_land_order_and_an_older_save_still_loads() {
        let mut book = GroundJobBook::default();
        order(&mut book, &area(20, 0.5));
        let mut loaded = GroundJobBook::default();
        loaded.restore(ron::from_str(&ron::to_string(&book).expect("ron")).expect("load"));
        let job = &loaded.jobs[0];
        assert_eq!((loaded.next_land, job.land, job.prefer), (1, Some(1), Some(MachineKind::Dozer)));
        assert_eq!(job.tiles, book.jobs[0].tiles);
        let older = ron::to_string(&opened())
            .expect("ron")
            .replace("land:None,", "")
            .replace("prefer:None,", "")
            .replace(",next_land:0", "");
        assert!(!older.contains("land") && !older.contains("prefer"), "{older}");
        let old: GroundJobBook = ron::from_str(&older).expect("older save");
        assert_eq!((old.next_land, old.jobs[0].land), (0, None));
    }

    #[test]
    fn the_time_figure_is_the_work_done() {
        let rates = MachineWorkRates::default();
        let tiles = area(20, 0.5);
        let dozer = MachineRow { tile: Some([20, 5]), ..machine(1, true) };
        for (kind, machines) in [(None, Vec::new()), (Some(MachineKind::Dozer), vec![dozer])] {
            let secs = land_work_secs(&tiles, kind, &rates);
            let mut book = GroundJobBook::default();
            order(&mut book, &tiles);
            work(&mut book, &yard(machines.clone()), secs * 0.9);
            assert!(book.jobs[0].front().is_some(), "{kind:?}");
            work(&mut book, &yard(machines), secs * 0.1 + 1.0);
            assert!(book.jobs[0].front().is_none(), "{kind:?}");
        }
        let grader = land_work_secs(&tiles, Some(MachineKind::Grader), &rates);
        assert_eq!(grader, land_work_secs(&tiles, None, &rates));
    }
}
