//! The way in to a works site (PLAN-CONSTRUCTION-MACHINES-v1, MACH-WAY).
//!
//! [`plan_way_in`] finds the least earth work from the road a truck can reach to a drop point.
//! The systems list the works sites whose deliveries have had no route for [`CUT_OFF_TICKS`]
//! ([`WayInBlocked`]) and tell the player once when a way is lost and once when it is back.
//! Logistics and ground are only read.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::bridges::{BridgeBook, FORD_DEPTH_M};
use super::corridor_network::CorridorNetwork;
use super::corridor_tool::{mode_spec, CorridorToolKind};
use super::site_staging::{road_tiles, DepotYard, GroundHeights};
use crate::economy::logistics::orders::fleet_growth::CUT_OFF_TICKS;
use crate::economy::logistics::orders::model::{OrderStatus, SiteId};
use crate::economy::logistics::orders::plugin::{LogisticsOrdersSet, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::economy::logistics::orders::travel::SiteLegRouteBook;
use crate::economy::logistics::routes::TruckRoadNetwork;
use crate::infrastructure::RoadTier;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
};
use crate::strategic::SiteFootprint;
use crate::systems::ecology::stand_works::standing_cell;
use crate::systems::ecology::ChunkCellStand;
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::ground_deform::{GroundDeltaBook, GroundDeltaJournal};
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// The ground jobs that open a planned way (MACH-JOB).
#[path = "ground_jobs.rs"]
pub mod ground_jobs;

/// The search looks no further than this from the drop point (tiles, each way).
pub const WAY_IN_SEARCH_TILES: i32 = 48;
/// Height step (m) of the levels a tile may be graded to.
const LEVEL_STEP_M: f32 = 0.5;
/// Rubble or a hole smaller than this (m) is left as it is.
const MIN_WORK_M: f32 = 0.25;
/// What a tile of way costs beside its earth (cm of cut or fill): of equal work, the shorter way.
const TILE_COST_CM: u32 = 5;
/// Sites replanned in one sim step.
const PLANS_PER_STEP: usize = 1;
/// A site is not replanned sooner than this after its last plan (order ticks).
const REPLAN_MIN_TICKS: u64 = 300;
const SIDES: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
pub const WAY_OPEN_LABEL: &str = "Way in open again";

/// What the planner reads about the ground. Metres; tiles off `size` are never asked.
pub struct WayGround<G, W, R, C> {
    pub size: UVec2,
    pub ground_m: G,
    pub water_m: W,
    /// Loose material on the tile (> 0) or the depth of a hole in it (< 0).
    pub rubble_m: R,
    /// Buildings, ruins, lots.
    pub closed: C,
}

/// One tile of a way in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WayTile {
    pub tile: IVec2,
    pub cut_m: f32,
    pub fill_m: f32,
    /// Rubble (> 0) or hole (< 0) found on it (m).
    pub damage_m: f32,
}

impl WayTile {
    #[must_use]
    pub fn needs_work(&self) -> bool {
        self.cut_m + self.fill_m > 0.0
    }
}

/// Tiles in work order, from the reachable end to the drop point.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WayIn {
    pub tiles: Vec<WayTile>,
    pub cut_m3: f32,
    pub fill_m3: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoWayCause {
    DeepWater,
    Building,
    /// Standing trees the way cannot cross until they are cleared.
    Trees,
    /// Steeper than a track allows even with the deepest cut and highest fill.
    TooSteep,
    /// No road a truck can reach within the search.
    NoRoad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoWay {
    pub cause: NoWayCause,
    pub tile: IVec2,
}

/// Least earth work from any tile of `reach` to `drop`, holding the track grade. Water deeper than
/// a ford and closed tiles (the drop point excepted) are never crossed.
pub fn plan_way_in<G, W, R, C>(drop: IVec2, reach: &HashSet<IVec2>, ground: &WayGround<G, W, R, C>) -> Result<WayIn, NoWay>
where
    G: Fn(IVec2) -> f32,
    W: Fn(IVec2) -> f32,
    R: Fn(IVec2) -> f32,
    C: Fn(IVec2) -> bool,
{
    let no = |cause, tile| Err(NoWay { cause, tile });
    let size = ground.size.as_ivec2();
    if drop.cmplt(IVec2::ZERO).any() || drop.cmpge(size).any() {
        return no(NoWayCause::NoRoad, drop);
    }
    if (ground.water_m)(drop) > FORD_DEPTH_M {
        return no(NoWayCause::DeepWater, drop);
    }
    if reach.contains(&drop) {
        return Ok(WayIn::default());
    }
    let track = mode_spec(CorridorToolKind::Road(RoadTier::Track));
    let step_m = track.max_grade * TILE_METRES_GAMEPLAY + 1e-3;
    let k_max = (track.max_cut_m / LEVEL_STEP_M).floor() as i32;
    let levels = (2 * k_max + 1) as usize;
    let lo = (drop - IVec2::splat(WAY_IN_SEARCH_TILES)).max(IVec2::ZERO);
    let hi = (drop + IVec2::splat(WAY_IN_SEARCH_TILES + 1)).min(size);
    let width = (hi.x - lo.x) as usize;
    let tiles = width * (hi.y - lo.y) as usize;
    let inside = |t: IVec2| t.cmpge(lo).all() && t.cmplt(hi).all();
    let index = |t: IVec2| (t.y - lo.y) as usize * width + (t.x - lo.x) as usize;
    let tile_of = |i: usize| lo + IVec2::new((i % width) as i32, (i / width) as i32);
    let damage = |t: IVec2| Some((ground.rubble_m)(t)).filter(|d| d.abs() >= MIN_WORK_M).unwrap_or(0.0);
    // Cut and fill to bring a tile with damage `d` to `offset` over its base height, which is the
    // ground without its rubble, or with its hole filled.
    let work = |d: f32, offset: f32| {
        if d > 0.0 {
            (d + (-offset).max(0.0), offset.max(0.0))
        } else {
            let change = offset - d;
            ((-change).max(0.0), change.max(0.0))
        }
    };

    // First without heights: a drop point behind water or walls needs no search over levels.
    let mut stopped: Vec<Option<NoWayCause>> = vec![None; tiles];
    // Tiles the way may use, each with its base height and damage, read once.
    let mut free: Vec<Option<(f32, f32)>> = vec![None; tiles];
    let mut todo: Vec<IVec2> = reach.iter().copied().filter(|t| inside(*t)).collect();
    while let Some(t) = todo.pop() {
        for next in SIDES.map(|s| t + s) {
            if !inside(next) || reach.contains(&next) {
                continue;
            }
            let n = index(next);
            if free[n].is_some() || stopped[n].is_some() {
                continue;
            }
            if (ground.water_m)(next) > FORD_DEPTH_M {
                stopped[n] = Some(NoWayCause::DeepWater);
            } else if next != drop && (ground.closed)(next) {
                stopped[n] = Some(NoWayCause::Building);
            } else {
                let d = damage(next);
                free[n] = Some(((ground.ground_m)(next) - d, d));
                todo.push(next);
            }
        }
    }
    // Of what stopped the search, the tile nearest the drop point.
    let nearest = |stopped: &[Option<NoWayCause>]| {
        stopped
            .iter()
            .enumerate()
            .filter_map(|(i, cause)| cause.map(|c| (tile_of(i), c)))
            .min_by_key(|(t, _)| (t.distance_squared(drop), t.y, t.x))
            .map_or(NoWay { cause: NoWayCause::NoRoad, tile: drop }, |(tile, cause)| NoWay { cause, tile })
    };
    if free[index(drop)].is_none() {
        return Err(nearest(&stopped));
    }

    let mut best = vec![u32::MAX; tiles * levels];
    let mut parent = vec![u32::MAX; tiles * levels];
    let mut open = BinaryHeap::new();
    let mut reached = vec![false; tiles];
    for &t in reach.iter().filter(|t| inside(**t)) {
        let state = index(t) * levels + k_max as usize;
        best[state] = 0;
        open.push(Reverse((0u32, state)));
    }
    while let Some(Reverse((cost, state))) = open.pop() {
        if cost > best[state] {
            continue;
        }
        let (i, l) = (state / levels, state % levels);
        let t = tile_of(i);
        reached[i] = true;
        let height = free[i]
            .map_or_else(|| (ground.ground_m)(t), |(base, _)| base + (l as i32 - k_max) as f32 * LEVEL_STEP_M);
        if t == drop {
            let mut way = WayIn::default();
            let mut at = state;
            while parent[at] != u32::MAX {
                let tile = tile_of(at / levels);
                let damage_m = free[at / levels].map_or(0.0, |(_, d)| d);
                let (cut_m, fill_m) = work(damage_m, ((at % levels) as i32 - k_max) as f32 * LEVEL_STEP_M);
                way.tiles.push(WayTile { tile, cut_m, fill_m, damage_m });
                at = parent[at] as usize;
            }
            way.tiles.reverse();
            let area = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;
            way.cut_m3 = way.tiles.iter().map(|w| w.cut_m * area).sum();
            way.fill_m3 = way.tiles.iter().map(|w| w.fill_m * area).sum();
            return Ok(way);
        }
        for next in SIDES.map(|s| t + s) {
            if !inside(next) {
                continue;
            }
            let n = index(next);
            // Not a road tile, water or a building.
            let Some((from, d)) = free[n] else { continue };
            let mut fits = false;
            for k in -k_max..=k_max {
                let offset = k as f32 * LEVEL_STEP_M;
                if (from + offset - height).abs() > step_m {
                    continue;
                }
                fits = true;
                let (cut, fill) = work(d, offset);
                let total = cost + ((cut + fill) * 100.0).round() as u32 + TILE_COST_CM;
                let to = n * levels + (k + k_max) as usize;
                if total < best[to] {
                    best[to] = total;
                    parent[to] = state as u32;
                    open.push(Reverse((total, to)));
                }
            }
            if !fits {
                stopped[n] = Some(NoWayCause::TooSteep);
            }
        }
    }
    // Only what the search met counts: not a wall that lies behind ground too steep to reach.
    for i in 0..tiles {
        let t = tile_of(i);
        let met = SIDES.iter().any(|s| inside(t + *s) && reached[index(t + *s)]);
        if reached[i] || !met {
            stopped[i] = None;
        }
    }
    Err(nearest(&stopped))
}

/// Road tiles a truck can drive to from any of `starts` (tile units): from the road tile nearest
/// each start, along open road tiles.
fn road_reach(roads: &HashSet<IVec2>, starts: &[Vec2], open: impl Fn(IVec2) -> bool) -> HashSet<IVec2> {
    let mut todo: Vec<IVec2> = starts
        .iter()
        .filter_map(|s| {
            let at = s.floor().as_ivec2();
            roads.iter().copied().filter(|t| open(*t)).min_by_key(|t| (t.distance_squared(at), t.y, t.x))
        })
        .collect();
    let mut out: HashSet<IVec2> = todo.iter().copied().collect();
    while let Some(t) = todo.pop() {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let next = t + IVec2::new(dx, dz);
                if roads.contains(&next) && open(next) && out.insert(next) {
                    todo.push(next);
                }
            }
        }
    }
    out
}

/// A works site with no way in.
#[derive(Clone, Debug)]
pub struct BlockedSite {
    pub site: SiteId,
    pub name: String,
    /// Drop point tile.
    pub tile: IVec2,
    /// The planned way, or why there is none; `None` until planned.
    pub plan: Option<Result<WayIn, NoWay>>,
    planned: Option<(PlanStamp, u64)>,
    announced: bool,
}

impl BlockedSite {
    /// The card and event line.
    #[must_use]
    pub fn line(&self) -> String {
        let at = |t: IVec2| format!("{}, {}", t.x, t.y);
        match &self.plan {
            None => "No way in".to_owned(),
            Some(Err(no)) => match no.cause {
                NoWayCause::DeepWater => format!("No way in: deep water at {} · needs a bridge or lower water", at(no.tile)),
                NoWayCause::Building => format!("No way in: building at {}", at(no.tile)),
                NoWayCause::Trees => format!("No way in: trees at {}", at(no.tile)),
                NoWayCause::TooSteep => format!("No way in: too steep at {}", at(no.tile)),
                NoWayCause::NoRoad => format!("No way in: no road reaches {}", at(no.tile)),
            },
            Some(Ok(way)) => {
                let mut work = way.tiles.iter().filter(|w| w.needs_work());
                let Some(first) = work.next() else {
                    return format!("No way in: ground blocked at {}", at(self.tile));
                };
                let what = if first.damage_m > 0.0 {
                    "rubble"
                } else if first.damage_m < 0.0 {
                    "crater"
                } else {
                    "slope"
                };
                let n = 1 + work.count();
                let tiles = if n == 1 { "tile" } else { "tiles" };
                format!("No way in: {what} at {} · {n} {tiles} to grade", at(first.tile))
            }
        }
    }
}

/// Works sites with no way in. Sole writer: the systems in this module.
#[derive(Resource, Debug, Default)]
pub struct WayInBlocked {
    sites: BTreeMap<SiteId, BlockedSite>,
    /// Ways that came back, for the event list: (site name, drop tile).
    reopened: Vec<(String, IVec2)>,
}

impl WayInBlocked {
    pub fn iter(&self) -> impl Iterator<Item = &BlockedSite> {
        self.sites.values()
    }

    /// The entry of the works site with this name.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<&BlockedSite> {
        self.sites.values().find(|s| s.name == name)
    }
}

/// Deliveries to one site, as the leg book sees them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Open,
    Cut,
    /// A leg is not planned yet.
    Unknown,
    NoOrders,
}

fn route_to(snap: &LogisticsOrdersSnapshot, legs: &SiteLegRouteBook, site: SiteId) -> Route {
    let mut out = Route::NoOrders;
    for o in &snap.orders {
        if o.sink != site || o.remaining == 0 || !o.status.accepts_trips() || o.status == OrderStatus::Idle {
            continue;
        }
        let pair = (o.source, o.sink);
        match legs.legs.get(&pair).filter(|_| !legs.pending.contains(&pair)) {
            Some(leg) if leg.is_reachable() => return Route::Open,
            Some(_) if out != Route::Unknown => out = Route::Cut,
            Some(_) => {}
            None => out = Route::Unknown,
        }
    }
    out
}

/// Lists works sites cut off for [`CUT_OFF_TICKS`]; takes them off when a route is back.
pub fn detect_cut_off_works_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    legs: Res<SiteLegRouteBook>,
    mut blocked: ResMut<WayInBlocked>,
    mut since: Local<BTreeMap<SiteId, (u64, IVec2)>>,
) {
    let snap = &snapshot.0;
    let works: BTreeMap<SiteId, _> =
        snap.sites.iter().filter(|s| s.role == SiteRole::Construction).map(|s| (s.id, s)).collect();
    // A site that is gone, or whose drop point moved, starts again.
    let same = |id: &SiteId, tile: IVec2| works.get(id).is_some_and(|s| IVec2::from_array(s.tile) == tile);
    since.retain(|id, (_, tile)| same(id, *tile));
    if blocked.sites.iter().any(|(id, b)| !same(id, b.tile)) {
        blocked.sites.retain(|id, b| same(id, b.tile));
    }
    for (&id, site) in &works {
        let tile = IVec2::from_array(site.tile);
        match route_to(snap, &legs, id) {
            Route::Open => {
                since.remove(&id);
                if blocked.sites.contains_key(&id) {
                    if let Some(row) = blocked.sites.remove(&id).filter(|r| r.announced) {
                        blocked.reopened.push((row.name, row.tile));
                    }
                }
            }
            Route::Cut => {
                let first = &mut since.entry(id).or_insert((snap.tick, tile)).0;
                // A loaded world starts its ticks earlier.
                *first = (*first).min(snap.tick);
                if snap.tick >= *first + CUT_OFF_TICKS && !blocked.sites.contains_key(&id) {
                    let row = BlockedSite { site: id, name: site.name.clone(), tile, plan: None, planned: None, announced: false };
                    blocked.sites.insert(id, row);
                }
            }
            // Orders called off and placed again keep a listed site listed.
            Route::NoOrders if !blocked.sites.contains_key(&id) => {
                since.remove(&id);
            }
            Route::NoOrders | Route::Unknown => {}
        }
    }
}

/// Tiles of buildings, ruins and lots, each with what stands there.
#[derive(Resource, Debug, Default)]
pub struct WayInClosed {
    tiles: HashMap<IVec2, Entity>,
    revision: u64,
}

pub fn publish_way_in_closed_system(
    blocked: Res<WayInBlocked>,
    footprints: Query<(Entity, &SiteFootprint)>,
    yards: Query<(Entity, &DepotYard)>,
    ruins: Option<Res<super::ruin::RuinBook>>,
    mut closed: ResMut<WayInClosed>,
) {
    if blocked.sites.is_empty() {
        return;
    }
    let mut tiles = HashMap::new();
    for (e, fp) in &footprints {
        tiles.extend(fp.tiles.iter().map(|t| (*t, e)));
    }
    for (e, yard) in &yards {
        let (lo, hi) = (yard.lo.as_ivec2(), yard.hi.as_ivec2());
        tiles.extend((lo.y..hi.y).flat_map(|z| (lo.x..hi.x).map(move |x| (IVec2::new(x, z), e))));
    }
    if let Some(ruins) = ruins {
        tiles.extend(ruins.tiles.iter().map(|(t, e)| (*t, *e)));
    }
    if tiles != closed.tiles {
        closed.tiles = tiles;
        closed.revision += 1;
    }
}

/// Roads, floods, rubble, bridges; network; ground journal; closed tiles.
type PlanStamp = (u64, u64, u64, u64, u64);

#[derive(SystemParam)]
pub struct WayInTerrain<'w, 's> {
    heights: GroundHeights<'w>,
    dense: Option<Res<'w, WorldGenDenseTerrainCache>>,
    book: Option<Res<'w, GroundDeltaBook>>,
    journal: Option<Res<'w, GroundDeltaJournal>>,
    stands: Query<'w, 's, (&'static Chunk, &'static ChunkCellMatrix, &'static ChunkCellStand)>,
}

fn timber_at(stands: &Query<(&Chunk, &ChunkCellMatrix, &ChunkCellStand)>, t: IVec2) -> bool {
    let mut size = IVec2::ONE;
    for (chunk, matrix, stand) in stands.iter() {
        size = matrix.size.as_ivec2().max(IVec2::ONE);
        let origin = chunk.coord * size;
        if t.cmplt(origin).any() || t.cmpge(origin + size).any() {
            continue;
        }
        let at = t - origin;
        return standing_cell(stand, (at.y * size.x + at.x) as usize).is_some_and(|c| c.trees);
    }
    let _ = size;
    false
}

/// Plans the way for listed sites, a few per step, and again only after something changed.
pub fn plan_blocked_ways_system(
    mut blocked: ResMut<WayInBlocked>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    network: Option<Res<CorridorNetwork>>,
    bridges: Option<Res<BridgeBook>>,
    roads: TruckRoadNetwork,
    terrain: WayInTerrain,
    water: WaterTileProbe,
    closed: Res<WayInClosed>,
) {
    let stands = &terrain.stands;
    let (Some(network), Some(dense)) = (network, terrain.dense.as_deref()) else {
        return;
    };
    if blocked.sites.is_empty() || !terrain.heights.live() || !water.ready() {
        return;
    }
    let snap = &snapshot.0;
    let (seq, epoch) = terrain.journal.as_deref().map_or((0, 0), |j| (j.seq, j.epoch));
    let stamp: PlanStamp = (roads.stamp(), network.revision, seq, epoch, closed.revision);
    let due = |b: &BlockedSite| b.planned.is_none_or(|(s, at)| s != stamp && snap.tick >= at + REPLAN_MIN_TICKS);
    // Never planned first, then the longest waiting.
    let mut todo: Vec<(u64, SiteId)> =
        blocked.sites.values().filter(|b| due(b)).map(|b| (b.planned.map_or(0, |(_, at)| at + 1), b.site)).collect();
    if todo.is_empty() {
        return;
    }
    todo.sort_unstable();
    let road = road_tiles(&network);
    let deck = |t: IVec2| {
        bridges.as_deref().and_then(|b| b.deck_at(t.as_vec2() + Vec2::splat(0.5))).is_some_and(|d| !d.fallen)
    };
    let drivable = |t: IVec2| deck(t) || !roads.tile_hard_blocked(t);
    for &(_, id) in todo.iter().take(PLANS_PER_STEP) {
        let Some(owner) = snap.site(id).map(|s| s.owner) else { continue };
        let starts: Vec<Vec2> = snap
            .sites
            .iter()
            .filter(|s| {
                (s.owner == owner && s.role == SiteRole::Depot) || snap.orders.iter().any(|o| o.sink == id && o.source == s.id)
            })
            .map(|s| IVec2::from_array(s.tile).as_vec2())
            .collect();
        let mut reach = road_reach(&road, &starts, &drivable);
        // A deck is no place to start grading from: the ground under it is the river bed.
        reach.retain(|t| water.depth_m(*t) <= FORD_DEPTH_M);
        let Some(row) = blocked.sites.get_mut(&id) else { continue };
        let own = closed.tiles.get(&row.tile);
        let ground = WayGround {
            size: UVec2::new(dense.width, dense.height),
            ground_m: |t: IVec2| terrain.heights.at(t).unwrap_or(0.0),
            water_m: |t: IVec2| water.depth_m(t),
            rubble_m: |t: IVec2| terrain.book.as_deref().map_or(0.0, |b| b.debris_at(t.x, t.y)),
            closed: |t: IVec2| {
                closed.tiles.get(&t).is_some_and(|e| Some(e) != own)
                    || (t != row.tile && timber_at(stands, t))
            },
        };
        row.plan = Some(match plan_way_in(row.tile, &reach, &ground) {
            Err(no) if no.cause == NoWayCause::Building && timber_at(stands, no.tile) => {
                Err(NoWay { cause: NoWayCause::Trees, tile: no.tile })
            }
            other => other,
        });
        row.planned = Some((stamp, snap.tick));
    }
}

/// One event when a site is first found blocked, one when its way is back.
pub fn announce_way_in_system(
    mut blocked: ResMut<WayInBlocked>,
    mut log: Option<ResMut<PlayerEventLog>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
) {
    if blocked.reopened.is_empty() && blocked.sites.values().all(|s| s.announced || s.plan.is_none()) {
        return;
    }
    let tick = tick.map_or(0, |t| t.0);
    let mut push = |severity, tile: IVec2, label: String| {
        if let Some(log) = log.as_deref_mut() {
            let row = PlayerEventRow {
                tick,
                category: PlayerEventCategory::Build,
                severity,
                target_ref: format!("tile({},{})", tile.x, tile.y),
                label,
                effect_id: 0,
                parent_id: None,
                dispatch_ok: true,
            };
            push_player_event_row(log, row);
        }
    };
    for (name, tile) in std::mem::take(&mut blocked.reopened) {
        push(PlayerEventSeverity::Info, tile, format!("{WAY_OPEN_LABEL}: {name}"));
    }
    for site in blocked.sites.values_mut().filter(|s| !s.announced && s.plan.is_some()) {
        site.announced = true;
        push(PlayerEventSeverity::Warn, site.tile, site.line());
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum WayInSet {
    Detect,
    Plan,
    Announce,
}

/// Registers the resources and systems of this module.
pub fn add_way_in(app: &mut App) {
    ground_jobs::add_ground_jobs(app);
    app.init_resource::<WayInBlocked>()
        .init_resource::<WayInClosed>()
        .configure_sets(
            Update,
            (WayInSet::Detect, WayInSet::Plan, WayInSet::Announce)
                .chain()
                .after(LogisticsOrdersSet::Snapshot),
        )
        .add_systems(
            Update,
            (
                detect_cut_off_works_system
                    .in_set(WayInSet::Detect)
                    .run_if(resource_exists::<LogisticsOrdersSnapshotRes>)
                    .run_if(resource_exists::<SiteLegRouteBook>),
                (publish_way_in_closed_system, plan_blocked_ways_system)
                    .chain()
                    .in_set(WayInSet::Plan)
                    .run_if(resource_exists::<LogisticsOrdersSnapshotRes>),
                announce_way_in_system.in_set(WayInSet::Announce),
            )
                .run_if(crate::systems::sim_control::sim_step_due)
                .run_if(crate::gui::in_simulation_or_editor),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{OrderId, OwnerId, Priority, WaitReason};
    use crate::economy::logistics::orders::snapshot::{OrderRow, SiteRow};
    use crate::economy::logistics::orders::travel::PlannedLeg;

    type Height = fn(IVec2) -> f32;
    type Closed = fn(IVec2) -> bool;
    const DROP: IVec2 = IVec2::new(10, 4);
    const AREA: f32 = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;

    fn flat() -> WayGround<Height, Height, Height, Closed> {
        WayGround { size: UVec2::new(16, 9), ground_m: |_| 0.0, water_m: |_| 0.0, rubble_m: |_| 0.0, closed: |_| false }
    }

    /// The road down the west edge.
    fn west_road() -> HashSet<IVec2> {
        (0..9).map(|z| IVec2::new(0, z)).collect()
    }

    fn worked(way: &WayIn) -> Vec<IVec2> {
        way.tiles.iter().filter(|w| w.needs_work()).map(|w| w.tile).collect()
    }

    #[test]
    fn flat_way_runs_from_the_road_to_the_drop_without_work() {
        let way = plan_way_in(DROP, &west_road(), &flat()).unwrap();
        let tiles: Vec<IVec2> = way.tiles.iter().map(|w| w.tile).collect();
        assert_eq!(tiles, (1..=10).map(|x| IVec2::new(x, 4)).collect::<Vec<_>>());
        assert_eq!((way.cut_m3, way.fill_m3), (0.0, 0.0));
    }

    #[test]
    fn rubble_on_the_only_way_is_cut() {
        let mut g = flat();
        g.closed = |t| t.y != 4 && t.x > 0;
        g.ground_m = |t| if t == IVec2::new(5, 4) { 2.0 } else { 0.0 };
        g.rubble_m = g.ground_m;
        let way = plan_way_in(DROP, &west_road(), &g).unwrap();
        assert_eq!(worked(&way), vec![IVec2::new(5, 4)]);
        assert_eq!((way.cut_m3, way.fill_m3), (2.0 * AREA, 0.0));
    }

    #[test]
    fn a_crater_is_filled_only_as_far_as_the_grade_needs() {
        let mut g = flat();
        g.ground_m = |t| if t.x == 5 { -5.0 } else { 0.0 };
        g.rubble_m = g.ground_m;
        let way = plan_way_in(DROP, &west_road(), &g).unwrap();
        assert_eq!(worked(&way), vec![IVec2::new(5, 4)]);
        assert_eq!((way.cut_m3, way.fill_m3), (0.0, 3.0 * AREA));
    }

    #[test]
    fn a_low_cliff_is_graded_and_a_high_one_is_too_steep() {
        let mut g = flat();
        g.ground_m = |t| if t.x >= 6 { 4.0 } else { 0.0 };
        let way = plan_way_in(DROP, &west_road(), &g).unwrap();
        assert_eq!(way.cut_m3 + way.fill_m3, 2.0 * AREA);
        g.ground_m = |t| if t.x >= 6 { 20.0 } else { 0.0 };
        let no = plan_way_in(DROP, &west_road(), &g).unwrap_err();
        assert_eq!((no.cause, no.tile), (NoWayCause::TooSteep, IVec2::new(6, 4)));
    }

    #[test]
    fn a_river_is_never_filled() {
        let mut g = flat();
        g.water_m = |t| if t.x == 6 { 2.0 } else { 0.0 };
        let no = plan_way_in(DROP, &west_road(), &g).unwrap_err();
        assert_eq!((no.cause, no.tile), (NoWayCause::DeepWater, IVec2::new(6, 4)));
    }

    #[test]
    fn a_walled_yard_has_no_way_and_no_road_is_said() {
        let mut g = flat();
        g.closed = |t| (t - DROP).abs().max_element() == 1;
        assert_eq!(plan_way_in(DROP, &west_road(), &g).unwrap_err().cause, NoWayCause::Building);
        let none = plan_way_in(DROP, &HashSet::new(), &flat()).unwrap_err();
        assert_eq!((none.cause, none.tile), (NoWayCause::NoRoad, DROP));
    }

    #[test]
    fn trees_across_the_only_way_close_it() {
        let mut g = flat();
        g.closed = |t| t.x == 6;
        let no = plan_way_in(DROP, &west_road(), &g).unwrap_err();
        assert_eq!(no.cause, NoWayCause::Building);
        assert_eq!(no.tile, IVec2::new(6, 4));
    }

    #[test]
    fn equal_ways_give_the_same_one_every_time() {
        let mut g = flat();
        // A block in the middle: north and south round it cost the same.
        g.closed = |t| t.x == 5 && (3..=5).contains(&t.y);
        let road: HashSet<IVec2> = [IVec2::new(0, 4)].into();
        let first = plan_way_in(DROP, &road, &g).unwrap();
        for _ in 0..4 {
            assert_eq!(plan_way_in(DROP, &road, &g).unwrap(), first);
        }
        assert!(first.tiles[0].tile.distance_squared(IVec2::new(0, 4)) == 1, "starts at the road");
        assert_eq!(first.tiles.last().unwrap().tile, DROP);
    }

    #[test]
    fn road_reach_stops_at_a_closed_road_tile() {
        let road: HashSet<IVec2> = (0..10).map(|x| IVec2::new(x, 2)).collect();
        let reach = road_reach(&road, &[Vec2::new(0.0, 0.0)], |t| t.x != 5);
        assert_eq!(reach, (0..5).map(|x| IVec2::new(x, 2)).collect());
    }

    fn snap_with_order() -> LogisticsOrdersSnapshot {
        let site = SiteRow {
            id: SiteId(9),
            name: "Repair works 1".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Construction,
            world_xz: [0.0, 0.0],
            tile: DROP.to_array(),
            stock: Vec::new(),
            priority: 8,
        };
        let order = OrderRow {
            id: OrderId(1), owner: OwnerId::PLAYER, standing: false, source: SiteId(1), sink: SiteId(9),
            source_name: String::new(), sink_name: String::new(), cargo: "Concrete".into(), unit: "t",
            priority: Priority::Normal, status: OrderStatus::Waiting(WaitReason::Unreachable),
            status_label: String::new(), quantity: Some(10), delivered: 0, in_flight: 0, remaining: 10,
            trips_done: 0, trips_planned: 1, vehicles: 0, vehicle_cap: None, next_eta_ticks: None,
            fill_ratio: None, throughput_per_min: 0.0, lost: 0, created_tick: 0, finished_tick: None,
        };
        LogisticsOrdersSnapshot { sites: vec![site], orders: vec![order], ..Default::default() }
    }

    fn cut_off_app() -> App {
        let mut app = App::new();
        let mut legs = SiteLegRouteBook::default();
        legs.legs.insert((SiteId(1), SiteId(9)), PlannedLeg::unreachable(0, 0, 0));
        app.insert_resource(legs)
            .insert_resource(LogisticsOrdersSnapshotRes(snap_with_order()))
            .init_resource::<WayInBlocked>()
            .init_resource::<PlayerEventLog>()
            .add_systems(Update, (detect_cut_off_works_system, announce_way_in_system).chain());
        app
    }

    fn step_to(app: &mut App, tick: u64) -> usize {
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.tick = tick;
        app.update();
        app.world().resource::<WayInBlocked>().iter().count()
    }

    #[test]
    fn a_site_is_listed_only_after_the_wait_and_told_once_each_way() {
        let mut app = cut_off_app();
        assert_eq!(step_to(&mut app, 0), 0);
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS - 1), 0);
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS), 1);
        let mut blocked = app.world_mut().resource_mut::<WayInBlocked>();
        blocked.sites.get_mut(&SiteId(9)).unwrap().plan = Some(Err(NoWay { cause: NoWayCause::NoRoad, tile: DROP }));
        step_to(&mut app, CUT_OFF_TICKS + 1);
        step_to(&mut app, CUT_OFF_TICKS + 2);
        assert_eq!(app.world().resource::<PlayerEventLog>().rows.len(), 1);

        let mut legs = app.world_mut().resource_mut::<SiteLegRouteBook>();
        legs.legs.get_mut(&(SiteId(1), SiteId(9))).unwrap().route.points = vec![Vec2::ZERO, Vec2::X];
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS + 3), 0);
        step_to(&mut app, CUT_OFF_TICKS + 4);
        let rows = &app.world().resource::<PlayerEventLog>().rows;
        assert_eq!(rows.len(), 2);
        assert!(rows[1].label.starts_with(WAY_OPEN_LABEL));
    }

    #[test]
    fn a_listed_site_stays_listed_while_its_orders_are_called_off() {
        let mut app = cut_off_app();
        step_to(&mut app, 0);
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS), 1);
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.orders.clear();
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS + 1), 1);
        app.world_mut().resource_mut::<LogisticsOrdersSnapshotRes>().0.sites.clear();
        assert_eq!(step_to(&mut app, CUT_OFF_TICKS + 2), 0);
    }
}
