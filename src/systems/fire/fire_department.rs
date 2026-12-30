//! The fire department: calls, the engines sent to them, and the water they throw.
//!
//! The player sends a number of engines to a round area ([`FireDispatchRequest`]). Each engine drives
//! by road to a spot from which its hose reaches a fire in that area, fights it, moves on to the
//! next one, and goes home for water when its tank is empty. Fire across its road is fought first:
//! it stops short of it, puts it out and then drives on. When every fire of a call is out, its
//! engines drive home and the call closes. A call with no fire yet keeps its engines standing by.
//!
//! [`run_fire_calls_system`] is the sole writer of [`FireDepartmentBook`] and [`FireHoses`]. Engines
//! are machines of the order sim, moved only by its commands. The owners of the burning things read
//! [`FireHoses`]: spills are covered with foam, hot equipment is cooled, burning ground is soaked.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::contents_spill::ContentsSpillBook;
use super::entity_exposure::tile_center_world_m;
use super::types::ChunkFireOverlay;
use crate::construction::site_staging::road_tiles;
use crate::construction::studio_equipment_fire::EquipmentHeatBook;
use crate::construction::studio_equipment_state::StudioEquipmentState;
use crate::construction::CorridorNetwork;
use crate::economy::logistics::orders::model::{MachineKind, OwnerId, SiteId, VehicleId};
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, MachineRow, MachineState, SiteRole};
use crate::economy::logistics::orders::{LogisticsOrderCommand, LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use crate::strategic::ConstructionSite;
use crate::systems::sim_control::FixedSimSteps;
use crate::terrain::generation::{Chunk, ChunkCellMatrix};

/// Water and foam an engine carries (litres), and what its monitor throws (litres per second).
pub const TANK_L: f32 = 8000.0;
const FLOW_L_PER_S: f32 = 35.0;
const REFILL_L_PER_S: f32 = 160.0;
/// How far the stream reaches from the engine (m).
pub const HOSE_REACH_M: f32 = 80.0;
/// An engine keeps this far from flames when the road lets it (m).
const KEEP_OFF_M: f32 = 22.0;
/// An engine under way stops when flames are this close (m), and stands at least [`CLEAR_M`] off.
const HALT_M: f32 = 36.0;
const CLEAR_M: f32 = 12.0;
/// Seconds without fire before a call that has had one is over.
const QUIET_SECS: f32 = 25.0;
/// Seconds before an order that was not followed is given again.
const RESEND_SECS: f32 = 12.0;
/// Ground hotter than this burns (0..1).
const BURNING_HEAT: f32 = 0.35;
/// Equipment is cooled from this temperature on (degrees C).
const HOT_EQUIPMENT_C: f32 = 140.0;
/// Seconds of water that put out one stretch of burning ground.
pub const SOAK_SECS: f32 = 5.0;
/// Open calls per side.
pub const CALLS_MAX: usize = 8;

#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum FireDispatchRequest {
    Send { owner: OwnerId, tile: [i32; 2], radius_m: f32, engines: u8 },
    Recall { owner: OwnerId, call: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FireTargetKind {
    Ground,
    Pool,
    /// A tank or other unit that will give way if nobody cools it.
    HotTank,
}

/// Something that burns or is about to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireTarget {
    pub at_m: Vec2,
    pub radius_m: f32,
    pub kind: FireTargetKind,
}

/// Everything on fire now. Sole writer: [`list_fires_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FireTargets(pub Vec<FireTarget>);

impl FireTargets {
    pub fn within(&self, centre_m: Vec2, radius_m: f32) -> impl Iterator<Item = &FireTarget> {
        self.0.iter().filter(move |t| t.at_m.distance(centre_m) <= radius_m + t.radius_m)
    }
}

/// One stream of water or foam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoseJet {
    pub engine: VehicleId,
    pub from_m: Vec2,
    pub hits_m: Vec2,
    pub kind: FireTargetKind,
    /// Seconds it has played on this target.
    pub secs: f32,
}

/// The streams in the air this step.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct FireHoses(pub Vec<HoseJet>);

impl FireHoses {
    /// Streams that land within `reach_m` of a rectangle on the ground.
    #[must_use]
    pub fn on_rect(&self, lo: Vec2, hi: Vec2, reach_m: f32) -> usize {
        self.0.iter().filter(|j| j.hits_m.distance(j.hits_m.clamp(lo, hi)) <= reach_m).count()
    }
}

/// An engine out on a call.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallEngine {
    pub water_l: f32,
    /// Home for water; it comes back by itself.
    pub refilling: bool,
    stand: Option<[i32; 2]>,
    since_order_s: f32,
    aim_m: Option<Vec2>,
    aim_s: f32,
}

impl Default for CallEngine {
    fn default() -> Self {
        Self { water_l: TANK_L, refilling: false, stand: None, since_order_s: 0.0, aim_m: None, aim_s: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FireCall {
    pub id: u32,
    pub owner: OwnerId,
    pub tile: [i32; 2],
    pub radius_m: f32,
    pub wanted: u8,
    pub engines: BTreeMap<VehicleId, CallEngine>,
    /// It has had a fire to fight.
    pub fought: bool,
    quiet_s: f32,
    /// There is fire in the area that no road comes close enough to.
    #[serde(default)]
    pub out_of_reach: bool,
}

impl FireCall {
    #[must_use]
    pub fn centre_m(&self) -> Vec2 {
        tile_center_world_m(IVec2::from_array(self.tile))
    }
}

/// Calls of every side. Saved with the fires.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FireDepartmentBook {
    pub calls: Vec<FireCall>,
    next_call: u32,
}

/// Engines of one side: `(free, all)`.
#[must_use]
pub fn engine_count(book: &FireDepartmentBook, snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> (usize, usize) {
    let mine = || snap.machines.iter().filter(|m| m.owner == owner && m.kind == MachineKind::FireEngine);
    let busy = |id: VehicleId| book.calls.iter().any(|c| c.engines.contains_key(&id));
    (mine().filter(|m| !busy(m.id)).count(), mine().count())
}

/// Flames, not just heat, within `gap_m` of `at`.
fn flames_near(fires: &[FireTarget], at: Vec2, gap_m: f32) -> bool {
    fires.iter().any(|f| f.kind != FireTargetKind::HotTank && f.at_m.distance(at) < f.radius_m + gap_m)
}

/// Where an engine at `from` on its way to `to` stops because the road ahead burns: the free road
/// tile closest to it that is clear of the flames.
fn halt_before_fire(from: Vec2, to: Vec2, roads: &HashSet<IVec2>, taken: &BTreeSet<[i32; 2]>, fires: &[FireTarget]) -> Option<[i32; 2]> {
    let ahead = |f: &&FireTarget| {
        let gap = f.at_m - from;
        f.kind != FireTargetKind::HotTank && gap.length() < f.radius_m + HALT_M && gap.dot(to - from) > 0.0
    };
    let across = |f: &&FireTarget| {
        let on_way = from + (to - from).normalize_or_zero() * (f.at_m - from).dot((to - from).normalize_or_zero()).clamp(0.0, from.distance(to));
        f.at_m.distance(on_way) < f.radius_m + 6.0
    };
    fires.iter().filter(ahead).find(across)?;
    let away = |t: &IVec2| tile_center_world_m(*t).distance(from);
    roads
        .iter()
        .filter(|t| away(t) < HOSE_REACH_M && !taken.contains(&t.to_array()) && !flames_near(fires, tile_center_world_m(**t), CLEAR_M))
        .min_by(|a, b| away(a).total_cmp(&away(b)).then_with(|| a.to_array().cmp(&b.to_array())))
        .map(|t| t.to_array())
}

fn stands_at(m: &MachineRow) -> Option<Vec2> {
    m.confirmed_pose_m.map(Vec2::from_array).or_else(|| m.tile.map(|t| tile_center_world_m(IVec2::from_array(t))))
}

/// Road tile to fight `target` from: within reach, clear of the flames, close to where a stream
/// carries best, and not taken by another engine.
fn stand_for(target: &FireTarget, from: Option<Vec2>, roads: &HashSet<IVec2>, taken: &BTreeSet<[i32; 2]>, fires: &[FireTarget]) -> Option<[i32; 2]> {
    let best_m = target.radius_m + KEEP_OFF_M + 6.0;
    let cost = |t: &IVec2| {
        let at = tile_center_world_m(*t);
        let far = (at.distance(target.at_m) - best_m).abs();
        // Between two that serve, the one on the engine's own side of the fire.
        let drive = from.map_or(0.0, |p| 0.25 * p.distance(at));
        far + drive + if flames_near(fires, at, CLEAR_M) { 400.0 } else { 0.0 }
    };
    roads
        .iter()
        .filter(|t| tile_center_world_m(**t).distance(target.at_m) - target.radius_m <= HOSE_REACH_M)
        .filter(|t| !taken.contains(&t.to_array()))
        .min_by(|a, b| cost(a).total_cmp(&cost(b)).then_with(|| a.to_array().cmp(&b.to_array())))
        .map(|t| t.to_array())
}

/// What an engine at `from` does next: stays on its target while that burns, else takes the most
/// urgent one in reach, and rather one nobody is at.
fn pick_target<'a>(from: Vec2, aim: Option<Vec2>, roads: &HashSet<IVec2>, fires: &'a [FireTarget], jets: &[HoseJet]) -> Option<&'a FireTarget> {
    let in_reach = |t: &&FireTarget| t.at_m.distance(from) - t.radius_m <= HOSE_REACH_M;
    let same = |t: &&FireTarget| aim.is_some_and(|a| t.at_m.distance(a) < 3.0);
    let rank = |t: &FireTarget| {
        let others = jets.iter().filter(|j| j.kind == t.kind && j.hits_m.distance(t.at_m) <= t.radius_m + 2.0).count();
        let (worth, crowd) = match t.kind {
            FireTargetKind::HotTank => (260.0, 140.0),
            // A pool goes out only under several streams.
            FireTargetKind::Pool => (200.0, 10.0),
            // Fire on the road shuts out every engine behind it.
            FireTargetKind::Ground if roads.contains(&super::entity_exposure::xz_to_world_tile(t.at_m)) => (300.0, 80.0),
            FireTargetKind::Ground => (100.0, 80.0),
        };
        worth - crowd * others as f32 - 0.5 * t.at_m.distance(from)
    };
    fires.iter().filter(in_reach).find(same).or_else(|| {
        fires.iter().filter(in_reach).max_by(|a, b| {
            rank(a).total_cmp(&rank(b)).then_with(|| (b.at_m.x, b.at_m.y).partial_cmp(&(a.at_m.x, a.at_m.y)).unwrap_or(std::cmp::Ordering::Equal))
        })
    })
}

impl FireDepartmentBook {
    pub fn take(&mut self, request: FireDispatchRequest) -> Vec<LogisticsOrderCommand> {
        match request {
            FireDispatchRequest::Send { owner, tile, radius_m, engines } => {
                if engines > 0 && self.calls.iter().filter(|c| c.owner == owner).count() < CALLS_MAX {
                    self.next_call += 1;
                    self.calls.push(FireCall {
                        id: self.next_call,
                        owner,
                        tile,
                        radius_m,
                        wanted: engines,
                        engines: BTreeMap::new(),
                        fought: false,
                        quiet_s: 0.0,
                        out_of_reach: false,
                    });
                }
                Vec::new()
            }
            FireDispatchRequest::Recall { owner, call } => {
                let Some(i) = self.calls.iter().position(|c| c.id == call && c.owner == owner) else { return Vec::new() };
                send_home(&self.calls.remove(i))
            }
        }
    }

    /// One step of every call. Returns the orders to give.
    pub fn step(
        &mut self,
        dt: f32,
        snap: &LogisticsOrdersSnapshot,
        targets: &FireTargets,
        roads: &HashSet<IVec2>,
        hoses: &mut Vec<HoseJet>,
    ) -> Vec<LogisticsOrderCommand> {
        let rows: BTreeMap<VehicleId, &MachineRow> =
            snap.machines.iter().filter(|m| m.kind == MachineKind::FireEngine).map(|m| (m.id, m)).collect();
        let home_of = |id: SiteId| snap.site(id).map(|s| Vec2::from_array(s.world_xz));
        let mut orders = Vec::new();
        for call in &mut self.calls {
            call.engines.retain(|id, _| rows.get(id).is_some_and(|m| m.owner == call.owner));
        }
        let mut busy: BTreeSet<VehicleId> = self.calls.iter().flat_map(|c| c.engines.keys().copied()).collect();
        let mut taken: BTreeSet<[i32; 2]> = self.calls.iter().flat_map(|c| c.engines.values().filter_map(|e| e.stand)).collect();
        for call in &mut self.calls {
            let centre = call.centre_m();
            while call.engines.len() < usize::from(call.wanted) {
                let near = |m: &MachineRow| stands_at(m).or_else(|| home_of(m.home)).map_or(f32::MAX, |p| p.distance(centre));
                let free = rows
                    .values()
                    .filter(|m| m.owner == call.owner && !busy.contains(&m.id) && !m.held)
                    .min_by(|a, b| near(a).total_cmp(&near(b)).then(a.id.cmp(&b.id)));
                let Some(m) = free else { break };
                busy.insert(m.id);
                call.engines.insert(m.id, CallEngine::default());
            }
            let fires: Vec<FireTarget> = targets.within(centre, call.radius_m).copied().collect();
            call.fought |= !fires.is_empty();
            call.quiet_s = if fires.is_empty() { call.quiet_s + dt } else { 0.0 };
            let mut reached = fires.is_empty();
            for (id, engine) in &mut call.engines {
                let row = rows[id];
                engine.since_order_s += dt;
                if engine.refilling {
                    if row.state == MachineState::InYard {
                        engine.water_l = (engine.water_l + REFILL_L_PER_S * dt).min(TANK_L);
                    }
                    engine.refilling = engine.water_l < TANK_L;
                    continue;
                }
                let on_site = row.state == MachineState::OnSite;
                let here = stands_at(row).filter(|_| on_site);
                // Too hot to stay: it looks for another place below.
                let driven_off = here.is_some_and(|at| engine.since_order_s > RESEND_SECS && flames_near(&targets.0, at, 0.0));
                if driven_off {
                    engine.stand.take().map(|s| taken.remove(&s));
                }
                let under_way = row.confirmed_pose_m.map(Vec2::from_array).filter(|_| row.state == MachineState::Outbound);
                if let (Some(from), Some(stand)) = (under_way, engine.stand) {
                    let to = tile_center_world_m(IVec2::from_array(stand));
                    let halt = halt_before_fire(from, to, roads, &taken, &targets.0).filter(|_| from.distance(to) > 24.0);
                    if let Some(tile) = halt {
                        taken.remove(&stand);
                        taken.insert(tile);
                        (engine.stand, engine.since_order_s) = (Some(tile), 0.0);
                        orders.push(LogisticsOrderCommand::SendMachine { owner: call.owner, vehicle: *id, tile });
                        reached = true;
                        continue;
                    }
                }
                let at_hand = here.filter(|_| !driven_off);
                if let Some(target) = at_hand.and_then(|from| pick_target(from, engine.aim_m, roads, &targets.0, hoses)) {
                    let from_m = here.unwrap_or_default();
                    reached = true;
                    engine.aim_s = if engine.aim_m.is_some_and(|a| a.distance(target.at_m) < 3.0) { engine.aim_s + dt } else { dt };
                    engine.aim_m = Some(target.at_m);
                    let gap = target.at_m - from_m;
                    // On the near part of a wide fire, and never past the reach.
                    let hits_m = from_m + gap.clamp_length_max((gap.length() - target.radius_m * 0.4).min(HOSE_REACH_M));
                    hoses.push(HoseJet { engine: *id, from_m, hits_m, kind: target.kind, secs: engine.aim_s });
                    engine.water_l = (engine.water_l - FLOW_L_PER_S * dt).max(0.0);
                    if engine.water_l <= 0.0 {
                        engine.stand.take().map(|s| taken.remove(&s));
                        (engine.refilling, engine.aim_m) = (true, None);
                        orders.push(LogisticsOrderCommand::CallBackMachine { owner: call.owner, vehicle: *id });
                    }
                    continue;
                }
                engine.aim_m = None;
                // Under way to a stand that still serves, or waiting at one with nothing to fight.
                let serves = |s: [i32; 2]| {
                    let at = tile_center_world_m(IVec2::from_array(s));
                    fires.is_empty() || targets.0.iter().any(|t| t.at_m.distance(at) - t.radius_m <= HOSE_REACH_M)
                };
                let late = engine.since_order_s > RESEND_SECS && matches!(row.state, MachineState::InYard | MachineState::Returning);
                if let Some(s) = engine.stand.filter(|s| serves(*s)) {
                    reached = true;
                    if late {
                        engine.since_order_s = 0.0;
                        orders.push(LogisticsOrderCommand::SendMachine { owner: call.owner, vehicle: *id, tile: s });
                    }
                    continue;
                }
                let near = |t: &&FireTarget| here.unwrap_or(centre).distance(t.at_m) - 60.0 * f32::from(t.kind as u8);
                let mut by_need: Vec<&FireTarget> = fires.iter().collect();
                by_need.sort_by(|a, b| near(a).total_cmp(&near(b)));
                let stand = by_need.iter().take(24).find_map(|t| stand_for(t, stands_at(row).or_else(|| home_of(row.home)), roads, &taken, &targets.0));
                reached |= stand.is_some();
                // Nothing a road comes near: wait on the road closest to the call.
                let stand = stand.or_else(|| {
                    let far = |t: &IVec2| t.distance_squared(IVec2::from_array(call.tile));
                    let free = roads.iter().filter(|t| !taken.contains(&t.to_array()));
                    engine.stand.or_else(|| free.min_by_key(|t| (far(t), t.to_array())).map(|t| t.to_array()))
                });
                if stand.is_some() && (stand != engine.stand || late) {
                    engine.stand.take().map(|s| taken.remove(&s));
                    engine.stand = stand;
                    engine.since_order_s = 0.0;
                    let tile = stand.unwrap_or_default();
                    taken.insert(tile);
                    orders.push(LogisticsOrderCommand::SendMachine { owner: call.owner, vehicle: *id, tile });
                }
            }
            call.out_of_reach = !reached && !call.engines.is_empty();
        }
        self.calls.retain(|call| {
            let over = call.fought && call.quiet_s > QUIET_SECS;
            if over {
                orders.extend(send_home(call));
            }
            !over
        });
        orders
    }
}

fn send_home(call: &FireCall) -> Vec<LogisticsOrderCommand> {
    call.engines.keys().map(|id| LogisticsOrderCommand::CallBackMachine { owner: call.owner, vehicle: *id }).collect()
}

/// Sole writer of [`FireTargets`].
pub fn list_fires_system(
    steps: FixedSimSteps,
    spills: Res<ContentsSpillBook>,
    heat: Option<Res<EquipmentHeatBook>>,
    sites: Query<(&ConstructionSite, &StudioEquipmentState)>,
    chunks: Query<(&Chunk, &ChunkCellMatrix, &ChunkFireOverlay)>,
    mut targets: ResMut<FireTargets>,
) {
    if steps.whole_steps().is_none() {
        return;
    }
    let mut list = Vec::new();
    let burst: BTreeSet<(u64, &str)> = sites
        .iter()
        .flat_map(|(site, state)| state.instances().map(move |(id, _)| (site.site_id, id, state)))
        .filter(|(_, id, state)| state.containment_breached(id))
        .map(|(site, id, _)| (site, id))
        .collect();
    for ((site, id), unit) in heat.iter().flat_map(|h| &h.units) {
        // Water saves what still holds; a burst tank is part of the pool.
        if unit.temp_c > HOT_EQUIPMENT_C && !burst.contains(&(*site, id.as_str())) {
            list.push(FireTarget { at_m: unit.centre_m, radius_m: unit.half_m.max_element(), kind: FireTargetKind::HotTank });
        }
    }
    let first_pool = list.len();
    for spill in spills.spills.iter().filter(|s| !s.suppressed && s.fire_secs > 0.0) {
        let origin = tile_center_world_m(spill.tile);
        for patch in spill.patches().iter().filter(|p| p.lit > 0.0 && !p.splash) {
            list.push(FireTarget { at_m: origin + patch.offset_m, radius_m: patch.radius_m, kind: FireTargetKind::Pool });
        }
    }
    let pools = list[first_pool..].to_vec();
    let mut ground: Vec<FireTarget> = Vec::new();
    for (chunk, matrix, overlay) in &chunks {
        let size = matrix.size.max(UVec2::ONE);
        for (i, _) in overlay.heat.iter().enumerate().filter(|(_, h)| **h > BURNING_HEAT) {
            let tile = chunk.coord * size.as_ivec2() + IVec2::new((i as u32 % size.x) as i32, (i as u32 / size.x) as i32);
            let at_m = tile_center_world_m(tile);
            // Ground under burning liquid burns as long as the liquid does.
            if !pools.iter().any(|p| p.at_m.distance(at_m) < p.radius_m + 10.0) {
                ground.push(FireTarget { at_m, radius_m: 8.0, kind: FireTargetKind::Ground });
            }
        }
    }
    ground.sort_by(|a, b| a.at_m.y.total_cmp(&b.at_m.y).then(a.at_m.x.total_cmp(&b.at_m.x)));
    list.extend(ground);
    if targets.0 != list {
        targets.0 = list;
    }
}

/// Every frame: the calls the player (or an AI side) makes and ends.
pub fn take_fire_requests_system(
    mut requests: MessageReader<FireDispatchRequest>,
    mut book: ResMut<FireDepartmentBook>,
    mut orders: MessageWriter<LogisticsOrderRequest>,
) {
    for request in requests.read() {
        orders.write_batch(book.take(*request).into_iter().map(LogisticsOrderRequest));
    }
}

/// Sends engines, points hoses and closes calls.
pub fn run_fire_calls_system(
    steps: FixedSimSteps,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    targets: Res<FireTargets>,
    network: Option<Res<CorridorNetwork>>,
    mut book: ResMut<FireDepartmentBook>,
    mut hoses: ResMut<FireHoses>,
    mut orders: MessageWriter<LogisticsOrderRequest>,
) {
    let Some((_, dt)) = steps.whole_steps() else { return };
    let mut jets = Vec::new();
    if let Some(snapshot) = snapshot.filter(|_| !book.calls.is_empty()) {
        let roads = network.as_deref().map(road_tiles).unwrap_or_default();
        let given = book.step(dt, &snapshot.0, &targets, &roads, &mut jets);
        orders.write_batch(given.into_iter().map(LogisticsOrderRequest));
    }
    if hoses.0 != jets {
        hoses.0 = jets;
    }
}

/// Water on burning ground: after [`SOAK_SECS`] it is out, and too wet to catch again while the
/// stream plays on it. Runs after the overlay tick and the spills.
pub fn soak_ground_system(
    steps: FixedSimSteps,
    hoses: Res<FireHoses>,
    mut chunks: Query<(&Chunk, &ChunkCellMatrix, &mut ChunkFireOverlay)>,
) {
    if steps.whole_steps().is_none() || hoses.0.is_empty() {
        return;
    }
    for jet in hoses.0.iter().filter(|j| j.kind != FireTargetKind::Pool) {
        let left = (1.0 - jet.secs / SOAK_SECS).max(0.0);
        let middle = super::entity_exposure::xz_to_world_tile(jet.hits_m);
        for (chunk, matrix, mut overlay) in &mut chunks {
            for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                let tile = middle + IVec2::new(dx, dy);
                if tile_center_world_m(tile).distance(jet.hits_m) > 12.0 {
                    continue;
                }
                let Some(i) = super::contents_spill::cell_in(chunk, matrix, tile).filter(|i| *i < overlay.heat.len()) else { continue };
                if overlay.heat[i] > left {
                    overlay.heat[i] = left;
                    if let Some(hold) = overlay.burn_hold.get_mut(i).filter(|_| left <= 0.0) {
                        *hold = super::cell_spread::BURNED_HOLD_TICKS;
                    }
                }
            }
        }
    }
}

/// Fire stations a side has.
#[must_use]
pub fn station_count(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> usize {
    snap.sites_of(owner, SiteRole::FireStation).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: OwnerId = OwnerId::PLAYER;

    fn engine(id: u32, state: MachineState, tile: Option<[i32; 2]>) -> MachineRow {
        MachineRow {
            id: VehicleId(id),
            owner: ME,
            kind: MachineKind::FireEngine,
            home: SiteId(1),
            state,
            tile,
            confirmed_pose_m: None,
            held: false,
        }
    }

    fn snap(machines: Vec<MachineRow>) -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot { machines, ..Default::default() }
    }

    fn road() -> HashSet<IVec2> {
        (0..60).map(|x| IVec2::new(x, 10)).collect()
    }

    fn fire(x: i32, z: i32, kind: FireTargetKind) -> FireTarget {
        FireTarget { at_m: tile_center_world_m(IVec2::new(x, z)), radius_m: 8.0, kind }
    }

    fn call(engines: u8) -> FireDepartmentBook {
        let mut book = FireDepartmentBook::default();
        book.take(FireDispatchRequest::Send { owner: ME, tile: [30, 12], radius_m: 100.0, engines });
        book
    }

    fn sent(orders: &[LogisticsOrderCommand]) -> Vec<(u32, [i32; 2])> {
        let of = |o: &LogisticsOrderCommand| match o {
            LogisticsOrderCommand::SendMachine { vehicle, tile, .. } => Some((vehicle.0, *tile)),
            _ => None,
        };
        orders.iter().filter_map(of).collect()
    }

    #[test]
    fn a_call_sends_only_the_engines_asked_for_to_road_within_reach() {
        let mut book = call(2);
        let fires = FireTargets(vec![fire(30, 12, FireTargetKind::Pool), fire(50, 40, FireTargetKind::Pool)]);
        let yard = snap((1..=4).map(|i| engine(i, MachineState::InYard, None)).collect());
        let orders = sent(&book.step(1.0, &yard, &fires, &road(), &mut Vec::new()));
        assert_eq!(orders.len(), 2);
        assert_ne!(orders[0].1, orders[1].1, "each has a place of its own");
        for (_, tile) in &orders {
            assert!(road().contains(&IVec2::from_array(*tile)));
            assert!(tile_center_world_m(IVec2::from_array(*tile)).distance(fires.0[0].at_m) <= HOSE_REACH_M + 8.0);
        }
        assert_eq!(engine_count(&book, &yard, ME), (2, 4));
        assert!(book.step(1.0, &yard, &fires, &road(), &mut Vec::new()).is_empty(), "ordered once");
    }

    #[test]
    fn an_engine_there_fights_runs_dry_refills_and_the_call_ends_when_the_fire_is_out() {
        let mut book = call(1);
        let fires = FireTargets(vec![fire(30, 12, FireTargetKind::Ground), fire(31, 12, FireTargetKind::HotTank)]);
        book.step(1.0, &snap(vec![engine(1, MachineState::InYard, None)]), &fires, &road(), &mut Vec::new());
        let there = snap(vec![engine(1, MachineState::OnSite, Some([30, 10]))]);
        let (mut jets, mut secs, mut home) = (Vec::new(), 0, Vec::new());
        while home.is_empty() && secs < 1000 {
            jets.clear();
            home = book.step(1.0, &there, &fires, &road(), &mut jets);
            assert_eq!(jets.len(), 1);
            assert_eq!(jets[0].kind, FireTargetKind::HotTank, "the tank comes first");
            secs += 1;
        }
        assert_eq!(secs, (TANK_L / FLOW_L_PER_S).ceil() as i32);
        let back = snap(vec![engine(1, MachineState::InYard, None)]);
        let mut again = Vec::new();
        for _ in 0..120 {
            again.extend(sent(&book.step(1.0, &back, &fires, &road(), &mut Vec::new())));
        }
        assert!(!again.is_empty(), "full again, it returns");
        for _ in 0..40 {
            home = book.step(1.0, &there, &FireTargets::default(), &road(), &mut Vec::new());
            if book.calls.is_empty() {
                break;
            }
        }
        assert!(book.calls.is_empty() && matches!(home[0], LogisticsOrderCommand::CallBackMachine { .. }));
    }

    #[test]
    fn a_call_without_fire_stands_by_and_a_lost_engine_is_replaced() {
        let mut book = call(1);
        let none = FireTargets::default();
        let orders = book.step(1.0, &snap(vec![engine(1, MachineState::InYard, None)]), &none, &road(), &mut Vec::new());
        assert_eq!(sent(&orders), [(1, [30, 10])], "the road closest to the place");
        for _ in 0..200 {
            book.step(1.0, &snap(vec![engine(1, MachineState::OnSite, Some([30, 10]))]), &none, &road(), &mut Vec::new());
        }
        assert_eq!(book.calls.len(), 1);
        let orders = book.step(1.0, &snap(vec![engine(2, MachineState::InYard, None)]), &none, &road(), &mut Vec::new());
        assert_eq!(sent(&orders).first().map(|o| o.0), Some(2));
        assert_eq!(book.take(FireDispatchRequest::Recall { owner: OwnerId(5), call: 1 }), Vec::new(), "not theirs");
        assert_eq!(book.take(FireDispatchRequest::Recall { owner: ME, call: 1 }).len(), 1);
    }

    #[test]
    fn an_engine_stops_short_of_fire_on_its_road_and_puts_it_out_before_driving_on() {
        let mut book = call(1);
        let pool = fire(30, 12, FireTargetKind::Pool);
        let row = |state, x: f32, tile| MachineRow { confirmed_pose_m: Some([x * 16.0, 168.0]), ..engine(1, state, tile) };
        let first = book.step(1.0, &snap(vec![engine(1, MachineState::InYard, None)]), &FireTargets(vec![pool]), &road(), &mut Vec::new());
        let goal = sent(&first)[0].1;
        // The road catches fire between the engine and its place.
        let blocked = FireTargets(vec![pool, fire(goal[0] + 6, 10, FireTargetKind::Ground)]);
        let from = (goal[0] + 9) as f32;
        let orders = book.step(1.0, &snap(vec![row(MachineState::Outbound, from, Some(goal))]), &blocked, &road(), &mut Vec::new());
        let halt = sent(&orders)[0].1;
        assert!(halt[0] > goal[0] + 6, "on its own side: {halt:?}");
        assert!(!flames_near(&blocked.0, tile_center_world_m(IVec2::from_array(halt)), CLEAR_M));
        let mut jets = Vec::new();
        let there = snap(vec![engine(1, MachineState::OnSite, Some(halt))]);
        book.step(1.0, &there, &blocked, &road(), &mut jets);
        assert_eq!(jets[0].kind, FireTargetKind::Ground, "the road first");
        let orders = book.step(1.0, &there, &FireTargets(vec![pool]), &road(), &mut Vec::new());
        assert!(sent(&orders).first().is_some_and(|o| o.1[0] < halt[0]), "then on to the pool: {orders:?}");
    }

    #[test]
    fn a_fire_no_road_comes_near_is_reported() {
        let mut book = call(1);
        let far = FireTargets(vec![fire(30, 17, FireTargetKind::Pool)]);
        book.step(1.0, &snap(vec![engine(1, MachineState::InYard, None)]), &far, &road(), &mut Vec::new());
        assert!(book.calls[0].out_of_reach);
        let near = FireTargets(vec![fire(30, 13, FireTargetKind::Pool)]);
        book.step(1.0, &snap(vec![engine(1, MachineState::InYard, None)]), &near, &road(), &mut Vec::new());
        assert!(!book.calls[0].out_of_reach);
    }
}
