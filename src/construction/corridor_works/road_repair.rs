//! Repair of roads broken by floods and blasts (RD-10): ordered by the player (road card) or an AI
//! faction, supplied like any corridor works.
//!
//! An order covers the whole broken run around the ordered stretch. Once the water is off it (and a
//! fallen bridge under it stands again) it is priced: the road's own material bill for that run
//! times its damage. The row goes into the works book, trucks haul it to a yard at the end of the
//! run that the owner's stock can reach without crossing the break, and when all of it is there the
//! damage it was billed for comes off.
//!
//! A priced repair that is called off stays until the material at its yard is back in stock (the
//! works book sends it, like a cancelled truck lot's) or is left to other works there.
//!
//! [`tend_road_repairs_system`] is the sole writer of [`RoadRepairQueue`]. It never touches the
//! road condition itself: finished stretches go to its writer as [`RoadMend`]s.

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{add_to_bill, centre, is_local_works_cargo, line_materials_per_m, CorridorWorks, CorridorWorksBook, WorksMaterial};
use crate::construction::bridges::{BridgeBook, BridgeEdgeState};
use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::plugin::LogisticsOrdersSnapshotRes;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::economy::logistics::road_condition::{
    lies_along, RoadConditionBook, RoadMend, RoadMendQueue, WASHED_OUT_DAMAGE,
};
use crate::strategic::BuildSiteTile;
use crate::systems::transport::TransportEdgeDirectory;
use crate::systems::water::FloodRouteBlockBook;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Works row ids of repairs: above every network segment id, below those of truck lots.
const ROAD_REPAIR_WORKS_IDS: std::ops::Range<u32> = 1 << 30..1 << 31;

/// Less damage than this is ordinary wear: nothing to order a repair for.
pub const REPAIR_FROM_DAMAGE: f32 = 0.05;

/// Repairs an AI faction may have ordered at once (those under water only wait).
const AI_OPEN_REPAIRS: usize = 3;

/// Whether a works row belongs to a road repair, not to a line.
#[must_use]
pub fn is_road_repair_works(id: u32) -> bool {
    ROAD_REPAIR_WORKS_IDS.contains(&id)
}

/// Order to repair the broken road around the stretch `a`–`b`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct RoadRepairRequest {
    pub owner_slot: u8,
    pub a: BuildSiteTile,
    pub b: BuildSiteTile,
}

/// Order to call off the repair on the stretch `a`–`b`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct RoadRepairCancel {
    pub owner_slot: u8,
    pub a: BuildSiteTile,
    pub b: BuildSiteTile,
}

/// One damaged stretch (node tiles `x, z`) and the damage a repair takes off it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepairSpan {
    pub a: [u32; 2],
    pub b: [u32; 2],
    pub damage: f32,
}

impl RepairSpan {
    fn new(a: BuildSiteTile, b: BuildSiteTile, damage: f32) -> Self {
        Self { a: [a.x, a.z], b: [b.x, b.z], damage }
    }

    #[must_use]
    pub fn ends(&self) -> (BuildSiteTile, BuildSiteTile) {
        (BuildSiteTile { x: self.a[0], z: self.a[1] }, BuildSiteTile { x: self.b[0], z: self.b[1] })
    }

    fn key(&self) -> SpanKey {
        let (a, b) = self.ends();
        span_key(a, b)
    }

    fn length_m(&self) -> f32 {
        let (a, b) = self.ends();
        centre(a).distance(centre(b)) * TILE_METRES_GAMEPLAY
    }
}

/// An ordered repair. Saved as it is, with its row's deliveries ([`RoadRepairQueue::to_save`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadRepairJob {
    /// Row in the works book.
    pub works_id: u32,
    pub owner_slot: u8,
    /// The stretch that was ordered.
    pub at: RepairSpan,
    /// The broken run it lies in; fixed once priced.
    pub spans: Vec<RepairSpan>,
    /// Priced: the works row stands and material is hauled.
    pub priced: bool,
    /// Where material is unloaded (tile units), and the far end of the run.
    pub bank: Vec2,
    pub other_bank: Option<Vec2>,
    pub bill: Vec<WorksMaterial>,
    /// Handed to the road condition; the job goes once the damage is off.
    pub mended: bool,
    /// Called off; the job goes once its material is back in stock.
    #[serde(default)]
    pub closing: bool,
}

impl RoadRepairJob {
    #[must_use]
    pub fn covers(&self, a: BuildSiteTile, b: BuildSiteTile) -> bool {
        let on = |s: &RepairSpan| {
            let (p, q) = s.ends();
            lies_along((tile_iv(a), tile_iv(b)), (tile_iv(p), tile_iv(q)))
        };
        on(&self.at) || self.spans.iter().any(on)
    }

    /// Its row in the works book, once priced.
    pub(super) fn works_row(&self) -> Option<CorridorWorks> {
        if !self.priced {
            return None;
        }
        let mut row = CorridorWorks {
            segment_id: self.works_id,
            owner: OwnerId(self.owner_slot),
            what: "Road repair".to_owned(),
            mid: self.bank,
            yard: self.bank,
            other_bank: self.other_bank,
            length_m: self.spans.iter().map(RepairSpan::length_m).sum(),
            bill: self.bill.clone(),
            last_source: None,
            site: None,
            closed: false,
            slot: Default::default(),
        };
        row.closed = row.supplied();
        Some(row)
    }
}

/// Ordered road repairs, oldest first. Sole writer: [`tend_road_repairs_system`].
#[derive(Resource, Debug, Default, Clone)]
pub struct RoadRepairQueue {
    pub jobs: Vec<RoadRepairJob>,
}

impl RoadRepairQueue {
    #[must_use]
    pub fn job_on(&self, a: BuildSiteTile, b: BuildSiteTile) -> Option<&RoadRepairJob> {
        self.jobs.iter().find(|j| j.covers(a, b))
    }

    /// Whether AI faction `slot` may order another repair: one being supplied at a time.
    #[must_use]
    pub fn ai_may_order(&self, slot: u8) -> bool {
        let own = || self.jobs.iter().filter(move |j| j.owner_slot == slot);
        own().all(|j| !j.priced) && own().count() < AI_OPEN_REPAIRS
    }

    fn free_id(&self) -> Option<u32> {
        ROAD_REPAIR_WORKS_IDS.clone().find(|id| self.jobs.iter().all(|j| j.works_id != *id))
    }

    /// The jobs with what `works` has booked for them so far.
    #[must_use]
    pub fn to_save(&self, works: &CorridorWorksBook) -> Vec<RoadRepairJob> {
        let mut jobs = self.jobs.clone();
        for job in &mut jobs {
            // A mend on its way into the road condition is not saved: it is handed in again.
            job.mended = false;
            if let Some(row) = works.works.get(&job.works_id) {
                (job.bank, job.other_bank) = (row.yard, row.other_bank);
                job.bill.clone_from(&row.bill);
            }
        }
        jobs
    }

    pub fn restore(&mut self, jobs: Vec<RoadRepairJob>) {
        self.jobs = jobs;
    }
}

/// What a repair waits for before crews can work on the road.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepairWait {
    Water,
    Bridge,
}

impl RepairWait {
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Water => "waits for the water to go",
            Self::Bridge => "waits for the fallen bridge",
        }
    }
}

type SpanKey = ((u32, u32), (u32, u32));

fn tile_iv(t: BuildSiteTile) -> IVec2 {
    IVec2::new(t.x as i32, t.z as i32)
}

fn span_key(a: BuildSiteTile, b: BuildSiteTile) -> SpanKey {
    let (p, q) = ((a.x, a.z), (b.x, b.z));
    (p.min(q), p.max(q))
}

/// Damage of every damaged stretch, by its ends.
#[derive(Clone, Debug, Default)]
pub struct RoadDamageMap(HashMap<SpanKey, f32>);

impl RoadDamageMap {
    #[must_use]
    pub fn at(&self, a: BuildSiteTile, b: BuildSiteTile) -> f32 {
        self.0.get(&span_key(a, b)).copied().unwrap_or(0.0)
    }

    /// Worst damage on any stretch running along `a`–`b` (it may have been split or joined).
    fn along(&self, a: BuildSiteTile, b: BuildSiteTile) -> f32 {
        let iv = |(x, z): (u32, u32)| IVec2::new(x as i32, z as i32);
        self.0
            .iter()
            .filter(|((p, q), _)| lies_along((tile_iv(a), tile_iv(b)), (iv(*p), iv(*q))))
            .fold(0.0_f32, |worst, (_, d)| worst.max(*d))
    }
}

/// What state the roads are in (read only).
#[derive(SystemParam)]
pub struct RoadDamageRead<'w> {
    directory: Option<Res<'w, TransportEdgeDirectory>>,
    condition: Option<Res<'w, RoadConditionBook>>,
    flood: Option<Res<'w, FloodRouteBlockBook>>,
    bridges: Option<Res<'w, BridgeBook>>,
}

impl RoadDamageRead<'_> {
    #[must_use]
    pub fn damage_map(&self) -> RoadDamageMap {
        let (Some(directory), Some(condition)) = (self.directory.as_deref(), self.condition.as_deref()) else {
            return RoadDamageMap::default();
        };
        let tile = |t: IVec2| Some(BuildSiteTile { x: u32::try_from(t.x).ok()?, z: u32::try_from(t.y).ok()? });
        let rows = condition
            .damaged(directory)
            .filter_map(|((a, b), damage)| Some((span_key(tile(a)?, tile(b)?), damage)));
        RoadDamageMap(rows.collect())
    }

    /// Why crews cannot work on the stretch `a`–`b` now. A standing deck keeps them out of the river
    /// under it; water over the deck does not.
    #[must_use]
    pub fn wait(&self, a: BuildSiteTile, b: BuildSiteTile) -> Option<RepairWait> {
        let (p, q) = (centre(a), centre(b));
        if let Some(book) = self.bridges.as_deref() {
            if book.bridges.iter().any(|d| d.fallen_sections() > 0 && d.overlaps(p, q)) {
                return Some(RepairWait::Bridge);
            }
            if let Some(state) = book.edge_state(p, q) {
                return (state == BridgeEdgeState::Closed).then_some(RepairWait::Water);
            }
        }
        (self.under_water(a) || self.under_water(b)).then_some(RepairWait::Water)
    }

    #[must_use]
    pub fn wait_on(&self, spans: &[RepairSpan]) -> Option<RepairWait> {
        spans.iter().map(RepairSpan::ends).find_map(|(a, b)| self.wait(a, b))
    }

    fn under_water(&self, t: BuildSiteTile) -> bool {
        self.flood.as_deref().is_some_and(|f| f.blocks_tile(t.x as i32, t.z as i32))
    }

    /// Solid, dry road: a yard can be laid out beside it.
    fn is_bank(&self, t: BuildSiteTile) -> bool {
        !self.under_water(t) && self.bridges.as_deref().is_none_or(|b| b.deck_at(centre(t)).is_none())
    }

    fn is_changed(&self) -> bool {
        self.condition.as_ref().is_some_and(|c| c.is_changed())
    }

    /// `false` just after a load, before the saved damage is back on the roads.
    fn settled(&self) -> bool {
        self.condition.as_deref().is_some_and(RoadConditionBook::settled)
    }
}

/// The unbroken row of damaged stretches around `a`–`b` on its line.
#[derive(Clone, Debug, PartialEq)]
pub struct BrokenRun {
    pub kind: CorridorKind,
    /// Faction the road belongs to.
    pub owner_slot: u8,
    /// In line order, each `a → b` along the line.
    pub spans: Vec<RepairSpan>,
}

impl BrokenRun {
    /// `None` when there is no such road or it is sound.
    #[must_use]
    pub fn around(network: &CorridorNetwork, a: BuildSiteTile, b: BuildSiteTile, damage: &RoadDamageMap) -> Option<Self> {
        let key = span_key(a, b);
        if damage.at(a, b) < REPAIR_FROM_DAMAGE {
            return None;
        }
        let (seg, ..) = network.road_spans().find(|(_, p, q)| span_key(*p, *q) == key)?;
        let all: Vec<RepairSpan> = seg.spans().map(|(p, q)| RepairSpan::new(p, q, damage.at(p, q))).collect();
        let at = all.iter().position(|s| s.key() == key)?;
        let sound = |s: &RepairSpan| s.damage < REPAIR_FROM_DAMAGE;
        let from = all[..at].iter().rposition(sound).map_or(0, |i| i + 1);
        let to = all[at..].iter().position(sound).map_or(all.len(), |i| at + i);
        Some(Self { kind: seg.kind.clone(), owner_slot: seg.owner_slot, spans: all[from..to].to_vec() })
    }

    #[must_use]
    pub fn length_m(&self) -> f32 {
        self.spans.iter().map(RepairSpan::length_m).sum()
    }

    /// Price (cargo, whole units): the road's own bill for each stretch, times its damage.
    #[must_use]
    pub fn bill(&self) -> Vec<(String, f32)> {
        let per_m = line_materials_per_m(&self.kind);
        let mut bill = Vec::new();
        for s in &self.spans {
            add_to_bill(&mut bill, &per_m, s.length_m() * s.damage);
        }
        bill.iter_mut().for_each(|(_, n)| *n = n.ceil());
        bill
    }
}

/// Where a repair of `spans` is unloaded (tile units), and the far end. First the end whose roads
/// lead to one of the `depots` without the break itself or any other road that is `shut`; the
/// nearer one when both do. Each is the nearest road point past the run that `is_bank`.
fn choose_banks(
    network: &CorridorNetwork,
    spans: &[RepairSpan],
    shut: &dyn Fn(BuildSiteTile, BuildSiteTile) -> bool,
    is_bank: &dyn Fn(BuildSiteTile) -> bool,
    depots: &[Vec2],
) -> Option<(Vec2, Option<Vec2>)> {
    /// How far (tiles) from the break a yard may be before its own end is taken instead.
    const BANK_REACH_TILES: f32 = 32.0;
    let ends = [spans.first()?.ends().0, spans.last()?.ends().1];
    let broken: HashSet<SpanKey> = spans.iter().map(RepairSpan::key).collect();
    let mut next: HashMap<(u32, u32), Vec<BuildSiteTile>> = HashMap::new();
    for end in ends {
        next.entry((end.x, end.z)).or_default();
    }
    for (_, a, b) in network.road_spans() {
        if !broken.contains(&span_key(a, b)) && !shut(a, b) {
            next.entry((a.x, a.z)).or_default().push(b);
            next.entry((b.x, b.z)).or_default().push(a);
        }
    }
    let tile_at = |(x, z): (u32, u32)| BuildSiteTile { x, z };
    // The road point each depot is reached from.
    let doors: Vec<(Vec2, (u32, u32))> = depots
        .iter()
        .filter_map(|d| {
            let to = |k: &(u32, u32)| centre(tile_at(*k)).distance(*d);
            let near = next.keys().copied().min_by(|a, b| to(a).total_cmp(&to(b)).then(a.cmp(b)))?;
            Some((*d, near))
        })
        .collect();
    let [near, far] = ends.map(|end| {
        let mut seen: HashSet<(u32, u32)> = HashSet::from([(end.x, end.z)]);
        let mut open = VecDeque::from([end]);
        let mut bank = None;
        while let Some(t) = open.pop_front() {
            let past = t != end && centre(t).distance(centre(end)) <= BANK_REACH_TILES;
            // A junction is left clear: trucks unloading there would block it.
            let around = next.get(&(t.x, t.z)).map_or(&[][..], Vec::as_slice);
            if bank.is_none() && past && around.len() < 3 && is_bank(t) {
                bank = Some(t);
            }
            open.extend(around.iter().copied().filter(|n| seen.insert((n.x, n.z))));
        }
        let at = centre(end);
        let haul = doors.iter().filter(|(_, door)| seen.contains(door)).map(|(d, _)| d.distance(at));
        (centre(bank.unwrap_or(end)), haul.fold(f32::INFINITY, f32::min))
    });
    let (bank, other) = if far.1 < near.1 { (far.0, near.0) } else { (near.0, far.0) };
    Some((bank, (other != bank).then_some(other)))
}

/// Where `owner` can haul `bill` from (tile units): its sites that hold some of it, else its depots.
fn stock_places(snap: &LogisticsOrdersSnapshot, owner: OwnerId, bill: &[(String, f32)]) -> Vec<Vec2> {
    let own = || {
        snap.sites.iter().filter(move |s| {
            s.owner == owner && !matches!(s.role, SiteRole::Construction | SiteRole::Clearing | SiteRole::Ruin)
        })
    };
    let wanted = |cargo: &str| !is_local_works_cargo(cargo) && bill.iter().any(|(c, _)| c == cargo);
    let place = |xz: [f32; 2]| Vec2::from(xz) / TILE_METRES_GAMEPLAY;
    let stocked: Vec<Vec2> = own()
        .filter(|s| s.stock.iter().any(|r| r.on_hand > 0 && wanted(&r.cargo)))
        .map(|s| place(s.world_xz))
        .collect();
    if !stocked.is_empty() {
        return stocked;
    }
    own().filter(|s| s.role == SiteRole::Depot).map(|s| place(s.world_xz)).collect()
}

/// Takes repair orders, prices each once its road is out of the water, and hands a supplied one to
/// the road condition. A repair whose damage is gone (upgraded, removed or mended road) is dropped.
pub fn tend_road_repairs_system(
    mut requests: MessageReader<RoadRepairRequest>,
    mut queue: ResMut<RoadRepairQueue>,
    network: Option<Res<CorridorNetwork>>,
    roads: RoadDamageRead,
    works: Option<Res<CorridorWorksBook>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut mends: ResMut<RoadMendQueue>,
    mut cancels: MessageReader<RoadRepairCancel>,
) {
    let asked: Vec<RoadRepairRequest> = requests.read().copied().collect();
    let called_off: Vec<RoadRepairCancel> = cancels.read().copied().collect();
    let Some(network) = network else {
        return;
    };
    let news = roads.is_changed() || works.as_ref().is_some_and(|w| w.is_changed());
    let idle = asked.is_empty() && called_off.is_empty() && (queue.jobs.is_empty() || !news);
    if idle || !roads.settled() {
        return;
    }
    let damage = roads.damage_map();
    let mut next = queue.clone();
    for c in called_off {
        let own = |j: &RoadRepairJob| j.owner_slot == c.owner_slot && !j.mended && j.covers(c.a, c.b);
        let Some(i) = next.jobs.iter().position(own) else {
            continue;
        };
        // Nothing is hauled before it is priced.
        if !next.jobs[i].priced {
            next.jobs.remove(i);
            continue;
        }
        let job = &mut next.jobs[i];
        if let Some(row) = works.as_ref().and_then(|w| w.works.get(&job.works_id)) {
            job.bank = row.yard;
        }
        job.closing = true;
    }
    for r in asked {
        let Some(run) = BrokenRun::around(&network, r.a, r.b, &damage) else {
            continue;
        };
        // Another faction's road, or one a repair is already on.
        let taken = run.spans.iter().any(|s| {
            let (a, b) = s.ends();
            next.job_on(a, b).is_some()
        });
        let Some(works_id) = next.free_id().filter(|_| run.owner_slot == r.owner_slot && !taken) else {
            continue;
        };
        next.jobs.push(RoadRepairJob {
            works_id,
            owner_slot: r.owner_slot,
            at: RepairSpan::new(r.a, r.b, damage.at(r.a, r.b)),
            spans: run.spans,
            priced: false,
            bank: Vec2::ZERO,
            other_bank: None,
            bill: Vec::new(),
            mended: false,
            closing: false,
        });
    }
    next.jobs.retain_mut(|job| {
        if job.closing {
            return !works.as_ref().is_some_and(|w| w.returned.contains(&job.works_id));
        }
        if job.mended {
            return !mends.mends.is_empty();
        }
        if !job.priced {
            // The water may still be at work on it: priced as it is when it comes out.
            let (a, b) = job.at.ends();
            // The ordered stretch may have been split since.
            let run = BrokenRun::around(&network, a, b, &damage).or_else(|| {
                let ordered = (tile_iv(a), tile_iv(b));
                network
                    .road_spans()
                    .filter(|(_, p, q)| lies_along(ordered, (tile_iv(*p), tile_iv(*q))))
                    .find_map(|(_, p, q)| BrokenRun::around(&network, p, q, &damage))
            });
            let Some(run) = run else {
                return false;
            };
            if roads.wait_on(&run.spans).is_none() {
                let bill = run.bill();
                let depots =
                    snapshot.as_ref().map_or_else(Vec::new, |s| stock_places(&s.0, OwnerId(job.owner_slot), &bill));
                let shut = |a, b| damage.at(a, b) >= WASHED_OUT_DAMAGE || roads.wait(a, b).is_some();
                let Some(banks) = choose_banks(&network, &run.spans, &shut, &|t| roads.is_bank(t), &depots) else {
                    return false;
                };
                (job.bank, job.other_bank) = banks;
                job.bill = bill
                    .into_iter()
                    .map(|(cargo, needed)| WorksMaterial { cargo, needed, delivered: 0.0 })
                    .collect();
                job.priced = true;
            }
            job.spans = run.spans;
            return true;
        }
        if job.spans.iter().map(RepairSpan::ends).all(|(a, b)| damage.along(a, b) <= 0.0) {
            return false;
        }
        let supplied = works.as_ref().and_then(|w| w.works.get(&job.works_id)).is_some_and(|w| w.closed);
        if supplied && roads.wait_on(&job.spans).is_none() {
            mends.mends.extend(job.spans.iter().map(|s| RoadMend {
                head_key: format!("t{}_{}", s.a[0], s.a[1]),
                tail_key: format!("t{}_{}", s.b[0], s.b[1]),
                damage: s.damage,
            }));
            job.mended = true;
        }
        true
    });
    if next.jobs != queue.jobs {
        *queue = next;
    }
}

/// How far a repair is, for the road card.
#[must_use]
pub fn repair_status(job: &RoadRepairJob, works: Option<&CorridorWorksBook>, wait: Option<RepairWait>) -> String {
    let row = works.and_then(|w| w.works.get(&job.works_id));
    if job.closing {
        return "Repair cancelled: its material is going back".to_owned();
    }
    match (wait, row) {
        (Some(wait), Some(row)) if row.closed => format!("Repair: material is there, {}", wait.text()),
        (Some(wait), None) => format!("Repair ordered: {}", wait.text()),
        (_, Some(row)) if !row.closed => {
            let short: Vec<String> = row
                .short()
                .into_iter()
                .filter(|(cargo, _)| !is_local_works_cargo(cargo))
                .map(|(cargo, n)| format!("{:.0} {cargo}", n.ceil()))
                .collect();
            format!("Repair under way: still needs {}", if short.is_empty() { "crew time".to_owned() } else { short.join(", ") })
        }
        (None, None) => "Repair ordered".to_owned(),
        _ => "Repair: finishing".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_works::{
        register_corridor_works_system, supply_corridor_works_system, CorridorWorksSite,
    };
    use crate::economy::logistics::orders::model::SiteId;
    use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrderSiteId};
    use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
    use crate::systems::sim_control::SimStepClock;
    use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};
    use crate::economy::logistics::road_condition::RoadCondition;
    use crate::infrastructure::RoadTier;
    use crate::systems::transport::{TransportEdgeId, TransportEdgeMeta};

    /// A gravel road x 5 → 45 along z 10 (a node every 8 tiles), its middle stretch washed out and
    /// under water, and a depot with gravel beside its far (east) end.
    fn game() -> (App, BuildSiteTile, BuildSiteTile) {
        let t = |x| BuildSiteTile { x, z: 10 };
        let mut net = CorridorNetwork::default();
        net.add_segment(CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 }, t(5), t(45)).expect("road");
        let nodes = net.segments[0].nodes.clone();
        assert_eq!(nodes.len(), 6);
        let mut directory = TransportEdgeDirectory::default();
        for (i, (a, b)) in net.segments[0].spans().enumerate() {
            let meta = TransportEdgeMeta {
                profile: RoadTier::Gravel.profile_id().into(),
                head_key: format!("t{}_{}", a.x, a.z),
                tail_key: format!("t{}_{}", b.x, b.z),
                ..Default::default()
            };
            directory.by_edge.insert(TransportEdgeId(i as u64), meta);
        }
        let mut condition = RoadConditionBook::default();
        let worn = |damage| RoadCondition { profile: RoadTier::Gravel.profile_id().into(), mud_mul: 1.0, damage };
        condition.by_edge.insert(2, worn(0.9));
        let mut flood = FloodRouteBlockBook::default();
        flood.blocked.insert(format!("t{}_10", nodes[2].x));
        let depot = SiteRow {
            id: SiteId(1),
            name: "Depot".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            world_xz: [44.0 * TILE_METRES_GAMEPLAY, 13.0 * TILE_METRES_GAMEPLAY],
            tile: [44, 13],
            stock: vec![StockRow { cargo: "Gravel".into(), unit: "t", on_hand: 500, reserved_out: 0, inbound: 0 }],
            priority: 8,
        };
        let mut app = App::new();
        app.insert_resource(net)
            .insert_resource(directory)
            .insert_resource(condition)
            .insert_resource(flood)
            .insert_resource(LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot { sites: vec![depot], ..Default::default() }))
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<RoadRepairQueue>()
            .init_resource::<RoadMendQueue>()
            .add_message::<RoadRepairRequest>()
            .add_message::<RoadRepairCancel>()
            .add_systems(Update, (tend_road_repairs_system, register_corridor_works_system).chain());
        app.update();
        (app, nodes[2], nodes[3])
    }

    fn look_again(app: &mut App) {
        app.world_mut().resource_mut::<RoadConditionBook>().revision += 1;
        app.update();
    }

    #[test]
    fn a_washed_out_road_is_priced_when_dry_and_mended_when_its_material_is_there() {
        let (mut app, a, b) = game();
        app.world_mut().write_message(RoadRepairRequest { owner_slot: 0, a: b, b: a });
        app.world_mut().write_message(RoadRepairRequest { owner_slot: 0, a, b });
        app.update();
        assert_eq!(app.world().resource::<RoadRepairQueue>().jobs.len(), 1, "ordered once");
        assert!(app.world().resource::<CorridorWorksBook>().works.is_empty(), "still under water");

        app.world_mut().resource_mut::<FloodRouteBlockBook>().blocked.clear();
        look_again(&mut app);
        let job = app.world().resource::<RoadRepairQueue>().jobs[0].clone();
        let row = app.world().resource::<CorridorWorksBook>().works[&job.works_id].clone();
        let whole = 8.0 * TILE_METRES_GAMEPLAY;
        for (cargo, per_m) in line_materials_per_m(&CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 }) {
            let needed = row.bill.iter().find(|m| m.cargo == cargo).map_or(0.0, |m| m.needed);
            assert!((needed - (per_m * whole * 0.9).ceil()).abs() <= 1.0, "{cargo} {needed}");
        }
        assert!(row.yard.x > b.x as f32 + 1.0, "unloaded on the depot's side: {}", row.yard);
        assert!(row.other_bank.is_some_and(|p| p.x < a.x as f32), "{:?}", row.other_bank);

        look_again(&mut app);
        assert!(app.world().resource::<RoadMendQueue>().mends.is_empty(), "nothing delivered yet");
        {
            let mut book = app.world_mut().resource_mut::<CorridorWorksBook>();
            let row = book.works.get_mut(&job.works_id).expect("row");
            row.bill.iter_mut().for_each(|m| m.delivered = m.needed);
            row.closed = true;
        }
        app.update();
        let mends = std::mem::take(&mut app.world_mut().resource_mut::<RoadMendQueue>().mends);
        assert_eq!(mends.len(), 1);
        assert!((mends[0].damage - 0.9).abs() < 1e-5);
        look_again(&mut app);
        assert!(app.world().resource::<RoadRepairQueue>().jobs.is_empty());
        assert!(app.world().resource::<CorridorWorksBook>().works.is_empty());
    }

    #[test]
    fn a_cancelled_repair_sends_its_gravel_back_before_it_goes() {
        let (mut app, a, b) = game();
        app.world_mut().resource_mut::<FloodRouteBlockBook>().blocked.clear();
        app.world_mut().write_message(RoadRepairRequest { owner_slot: 0, a, b });
        app.update();
        let job = app.world().resource::<RoadRepairQueue>().jobs[0].clone();
        let yard = app.world().resource::<CorridorWorksBook>().works[&job.works_id].yard;
        let depot = app.world().resource::<LogisticsOrdersSnapshotRes>().0.sites[0].clone();
        let holding = |on_hand| {
            let mut site = depot.clone();
            (site.id, site.role) = (SiteId(2), SiteRole::Construction);
            site.stock[0].on_hand = on_hand;
            LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot { sites: vec![depot.clone(), site], ..Default::default() })
        };
        app.insert_resource(holding(40))
            .insert_resource(SimStepClock { due: 1, ..Default::default() })
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, supply_corridor_works_system.after(register_corridor_works_system));
        app.world_mut()
            .spawn((CorridorWorksSite { owner: OwnerId::PLAYER, anchor: yard }, LogisticsOrderSiteId(SiteId(2))));

        app.world_mut().write_message(RoadRepairCancel { owner_slot: 0, a, b });
        app.update();
        let sent: Vec<LogisticsOrderRequest> =
            app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().collect();
        assert!(
            sent.iter().any(|r| matches!(r.0, LogisticsOrderCommand::ReturnStock { from: SiteId(2), to: SiteId(1) })),
            "gravel goes to the depot"
        );
        assert!(app.world().resource::<RoadRepairQueue>().jobs[0].closing, "stays while gravel is there");

        app.insert_resource(holding(0));
        app.update();
        app.update();
        assert!(app.world().resource::<RoadRepairQueue>().jobs.is_empty());
        assert!(app.world().resource::<CorridorWorksBook>().works.is_empty());
    }

    #[test]
    fn nobody_repairs_another_factions_road_and_a_sound_one_needs_nothing() {
        let (mut app, a, b) = game();
        app.world_mut().write_message(RoadRepairRequest { owner_slot: 1, a, b });
        let head = app.world().resource::<CorridorNetwork>().segments[0].head();
        let second = app.world().resource::<CorridorNetwork>().segments[0].nodes[1];
        app.world_mut().write_message(RoadRepairRequest { owner_slot: 0, a: head, b: second });
        app.update();
        assert!(app.world().resource::<RoadRepairQueue>().jobs.is_empty());
    }
}
