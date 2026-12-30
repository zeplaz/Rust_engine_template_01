//! RD-2 off-road speed field (PLAN-ROADS-v1): how fast a wheeled vehicle crosses each tile off the
//! road network, as a multiplier on the off-road speed (`road_tiers.ron` `offroad_speed_kmh`).
//! `0` is a wall (too steep, deep water, a `blocked` mobility rule).
//!
//! Inputs, each from its owner (read only):
//! - land: the cell's tags through the `wheeled_logistics` mobility profile
//!   ([`crate::terrain::mobility::evaluate_tile`]; cost multiplier → speed, `blocked` → wall);
//! - stands: young/old/dead/burning woody [`ChunkCellStand`] cells are walls; shrubs slow;
//! - slope: the dense terrain height (ground deformation included) against the profile's `max_grade`;
//! - water: [`WaterTileProbe`] depth — a shallow ford is slow, deeper than `ford_max_m` is a wall. A
//!   river channel keeps its usual depth here while it is drawn down or dry;
//! - rubble / craters: [`DebrisRouteBlockBook`] tiles (hard), plus graduated cost from
//!   [`GroundDeltaBook`] shallow bowls / heaps (VD-6);
//! - wetness: chunk weather soil moisture (mud) and snow cover.
//!
//! Sole writer: [`publish_offroad_speed_field_system`] (rebuilt when terrain changes and every
//! [`REBUILD_EVERY_STEPS`] sim steps for water and weather; sim time only — deterministic). Readers: the cross-country truck path
//! and its trip time ([`super::road_vehicles_motion`]), road on/off ramps
//! ([`crate::economy::logistics::routes::truck_road_route`]) and formations
//! ([`crate::combat::formation::advance_formations_system`]).

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rayon::prelude::*;

use super::logistics_floodfill::LogisticsTile;
use crate::economy::logistics::debris_block::{
    tile_debris_impassable, DebrisRouteBlockBook, DEBRIS_ROUTE_CRATER_M, DEBRIS_ROUTE_RUBBLE_M,
};
use crate::construction::site_staging::DepotYard;
use crate::economy::logistics::orders::fire_station::StationBays;
use crate::infrastructure::road_tier::OffroadTuning;
use crate::terrain::ground_deform::{GroundDeltaBook, GroundDeltaJournal};
use crate::systems::sim_control::SimStepClock;
use crate::systems::terrain::material_plugin::TerrainRegistriesHandles;
use crate::systems::water::WaterTileProbe;
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::{Chunk, ChunkCellMatrix, WorldGenDenseTerrainCache};
use crate::terrain::material::{TagRegistry, TagSet};
use crate::systems::ecology::{
    ChunkCellStand, CELL_BURNING, CELL_DEAD, CELL_OLD, CELL_SHRUB, CELL_YOUNG,
};
use crate::terrain::mobility::{evaluate_tile, MobilityProfile, MobilityProfileRegistry};
use crate::terrain::world_scale_contract::{CHUNK_TILES_SIM, TILE_METRES_GAMEPLAY};

/// Woody stand codes that block wheeled off-road travel (need a road or a clearing).
#[inline]
#[must_use]
fn stand_blocks_wheeled(code: u8) -> bool {
    matches!(code, CELL_YOUNG | CELL_OLD | CELL_DEAD | CELL_BURNING)
}

/// Understory that slows trucks but does not wall them.
const SHRUB_COST_MUL: f32 = 2.0;

/// Water and weather move; the field is rebuilt this often (sim steps = sim seconds) even when
/// terrain did not. Sim time only, so the field (and the routes it feeds) is the same on every
/// machine; 5 sim minutes keeps fast-forward cheap (a rebuild walks every tile).
pub const REBUILD_EVERY_STEPS: u64 = 300;
/// Fewest sim steps between rebuilds driven only by ground height edits.
pub const GROUND_REBUILD_MIN_STEPS: u64 = 30;
/// Mobility profile trucks use.
pub const WHEELED_PROFILE: &str = "wheeled_logistics";
/// Slowest a passable tile gets (keeps times finite).
pub const MIN_PASSABLE_MUL: f32 = 0.05;

/// Wall revisions whose deltas are kept; a leg older than that re-plans.
pub const WALL_DELTAS_KEPT: usize = 16;

/// Wall changes of one [`OffroadSpeedField::wall_revision`] bump.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct WallDelta {
    pub revision: u64,
    /// Tiles that became walls.
    pub closed: Vec<IVec2>,
    /// Tiles that stopped being walls.
    pub opened: u32,
}

/// Speed multiplier per tile (row-major `width × height`); empty until terrain is ready.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct OffroadSpeedField {
    pub width: u32,
    pub height: u32,
    pub mul: Vec<f32>,
    pub revision: u64,
    /// Bumps only when the set of wall tiles changes (reachability). Water depth and soil
    /// moisture move speeds on every rebuild; routes need re-planning only when walls move.
    pub wall_revision: u64,
    /// What the last few wall revisions changed, oldest first (at most [`WALL_DELTAS_KEPT`]).
    /// Route planners re-plan a leg only when a new wall lands on it, or (unreachable legs) when
    /// a wall opened somewhere.
    pub wall_deltas: std::collections::VecDeque<WallDelta>,
    /// Wall tiles (dump).
    pub walls: u32,
    /// Times the whole map was recomputed (dump: rebuild cost watch).
    pub rebuilds: u32,
    /// Times only edited tiles were re-solved (ground edits, debris blocks).
    pub patches: u32,
}

impl OffroadSpeedField {
    /// Wall changes since `since` (exclusive): `(tiles that became walls, any wall opened)`, or
    /// `None` when the kept deltas do not reach back that far.
    #[must_use]
    pub fn walls_since(&self, since: u64) -> Option<(Vec<IVec2>, bool)> {
        if since == self.wall_revision {
            return Some((Vec::new(), false));
        }
        let first = self.wall_deltas.front()?.revision;
        if since.wrapping_add(1) < first || since > self.wall_revision {
            return None;
        }
        let mut closed = Vec::new();
        let mut opened = false;
        for d in self.wall_deltas.iter().filter(|d| d.revision > since) {
            closed.extend_from_slice(&d.closed);
            opened |= d.opened > 0;
        }
        Some((closed, opened))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.mul.is_empty()
    }

    /// Multiplier at a tile: `1` while the field is empty, `0` off the map.
    #[must_use]
    pub fn mul_at(&self, t: IVec2) -> f32 {
        if self.is_empty() {
            return 1.0;
        }
        if t.x < 0 || t.y < 0 || t.x >= self.width as i32 || t.y >= self.height as i32 {
            return 0.0;
        }
        self.mul[(t.y * self.width as i32 + t.x) as usize]
    }

    /// Path-grid cell for the cross-country planner (time cost = 1 / multiplier).
    #[must_use]
    pub fn logistics_tile(&self, t: IVec2) -> LogisticsTile {
        let m = self.mul_at(t);
        LogisticsTile { blocked: m <= 0.0, cost_mul: 1.0 / m.max(MIN_PASSABLE_MUL), env_risk: 0.0 }
    }

    /// Mean multiplier over the straight stretch `a → b` (tile units), by time (harmonic mean of
    /// tile samples); `0` if it crosses a wall.
    #[must_use]
    pub fn line_mul(&self, a: Vec2, b: Vec2) -> f32 {
        if self.is_empty() {
            return 1.0;
        }
        let len = a.distance(b);
        let n = (len.ceil() as usize).max(1);
        let mut inv = 0.0;
        for i in 0..n {
            let p = a.lerp(b, (i as f32 + 0.5) / n as f32);
            let m = self.mul_at(p.floor().as_ivec2());
            if m <= 0.0 {
                return 0.0;
            }
            inv += 1.0 / m;
        }
        n as f32 / inv
    }
}

/// Graduated speed hit from a shallow crater / rubble heap (before the hard debris book threshold).
#[must_use]
pub fn ground_scar_speed_mul(delta_m: f32, t: &OffroadTuning) -> f32 {
    if tile_debris_impassable(delta_m) {
        return t.rubble_mul;
    }
    let severity = if delta_m >= 0.0 {
        (delta_m / DEBRIS_ROUTE_RUBBLE_M).clamp(0.0, 1.0)
    } else {
        ((-delta_m) / DEBRIS_ROUTE_CRATER_M).clamp(0.0, 1.0)
    };
    if severity < 0.05 {
        return 1.0;
    }
    1.0 - severity * (1.0 - t.rubble_mul)
}

/// One tile's multiplier from its land rule result, water depth, rubble and wetness.
#[must_use]
pub fn offroad_cell_mul(
    land_cost_mul: f32,
    land_blocked: bool,
    depth_m: f32,
    rubble: bool,
    soil_moisture: f32,
    snow: f32,
    t: &OffroadTuning,
) -> f32 {
    offroad_cell_mul_with_scar(land_cost_mul, land_blocked, depth_m, rubble, 0.0, soil_moisture, snow, t)
}

/// Like [`offroad_cell_mul`], plus VD-6 scar cost from the live ground delta (m).
#[must_use]
pub fn offroad_cell_mul_with_scar(
    land_cost_mul: f32,
    land_blocked: bool,
    depth_m: f32,
    rubble: bool,
    ground_delta_m: f32,
    soil_moisture: f32,
    snow: f32,
    t: &OffroadTuning,
) -> f32 {
    if land_blocked || depth_m > t.ford_max_m {
        return 0.0;
    }
    let mut m = 1.0 / land_cost_mul.max(1e-3);
    if depth_m > t.wet_m {
        m *= t.ford_mul;
    }
    if rubble {
        m *= t.rubble_mul;
    } else {
        m *= ground_scar_speed_mul(ground_delta_m, t);
    }
    let mud = ((soil_moisture - t.mud_from_moisture) / (1.0 - t.mud_from_moisture).max(1e-3)).clamp(0.0, 1.0);
    m *= 1.0 - t.mud_slow * mud;
    m *= 1.0 - t.snow_slow * snow.clamp(0.0, 1.0);
    m.clamp(MIN_PASSABLE_MUL, 1.0)
}

/// Steepest grade to a 4-neighbour (rise / run), from normalised heights × `range_m`.
#[must_use]
pub fn tile_grade(elev: &[f32], w: i32, h: i32, x: i32, y: i32, range_m: f32) -> f32 {
    let at = |x: i32, y: i32| elev[(y * w + x) as usize];
    let h0 = at(x, y);
    let mut g: f32 = 0.0;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (nx, ny) = (x + dx, y + dy);
        if nx >= 0 && ny >= 0 && nx < w && ny < h {
            g = g.max((at(nx, ny) - h0).abs() * range_m / TILE_METRES_GAMEPLAY);
        }
    }
    g
}

/// Terrain inputs of the field (one domain: ground shape and cover; read only).
#[derive(SystemParam)]
pub struct OffroadTerrainReads<'w, 's> {
    dense: Option<Res<'w, WorldGenDenseTerrainCache>>,
    params: Option<Res<'w, WorldGenParams>>,
    chunks: Query<
        'w,
        's,
        (
            Ref<'static, ChunkCellMatrix>,
            &'static Chunk,
            Option<&'static ChunkWeather>,
            Option<&'static ChunkCellStand>,
        ),
    >,
    handles: Option<Res<'w, TerrainRegistriesHandles>>,
    tag_assets: Option<Res<'w, Assets<TagRegistry>>>,
    mobility_assets: Option<Res<'w, Assets<MobilityProfileRegistry>>>,
}

/// Default truck profile when the registries are not loaded (slope limit only).
fn fallback_profile() -> MobilityProfile {
    MobilityProfile {
        id: WHEELED_PROFILE.into(),
        traction_requirement: 0.0,
        max_grade: 0.4,
        amphibious: false,
        rules: Vec::new(),
    }
}

/// Ground-damage inputs of the field (one domain: the ground deformation record and the hard
/// debris blocks derived from it; read only).
#[derive(SystemParam)]
pub struct OffroadGroundReads<'w> {
    book: Option<Res<'w, GroundDeltaBook>>,
    journal: Option<Res<'w, GroundDeltaJournal>>,
    debris: Option<Res<'w, DebrisRouteBlockBook>>,
    paved: Option<Res<'w, PavedTiles>>,
}

/// Tiles a yard or a building has paved: level and firm in any weather.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PavedTiles(pub HashSet<IVec2>);

/// Sole writer of [`PavedTiles`]: truck yards and fire station aprons.
pub fn publish_paved_tiles_system(
    yards: Query<&DepotYard>,
    stations: Query<&StationBays>,
    changed: Query<(), Or<(Changed<DepotYard>, Changed<StationBays>)>>,
    mut seen: Local<usize>,
    mut out: ResMut<PavedTiles>,
) {
    let n = yards.iter().count() + stations.iter().count();
    if changed.is_empty() && *seen == n {
        return;
    }
    *seen = n;
    let yard_tiles = yards.iter().flat_map(|y| {
        let (lo, hi) = (y.lo.round().as_ivec2(), y.hi.round().as_ivec2());
        (lo.y..hi.y).flat_map(move |z| (lo.x..hi.x).map(move |x| IVec2::new(x, z)))
    });
    let tiles = yard_tiles.chain(stations.iter().flat_map(StationBays::paved_tiles)).collect();
    if out.0 != tiles {
        out.0 = tiles;
    }
}

/// What the field was last built from, so a ground edit re-solves only its own tiles.
#[derive(Default)]
pub struct OffroadRebuildState {
    /// Sim step of the last whole-map rebuild.
    last_full: Option<u64>,
    /// Sim step of the last ground patch.
    last_patch: Option<u64>,
    /// Ground journal `(seq, epoch)` already folded in.
    journal: (u64, u64),
    /// Tiles a ground edit touched (with their 4-neighbours: slope) not yet re-solved.
    pending: HashSet<IVec2>,
    /// Hard debris tiles the field was built with.
    rubble: HashSet<IVec2>,
}

fn rubble_tiles(debris: Option<&DebrisRouteBlockBook>) -> HashSet<IVec2> {
    debris
        .map(|b| {
            b.blocked_keys()
                .filter_map(|k| {
                    let (x, z) = k.strip_prefix('t')?.split_once('_')?;
                    Some(IVec2::new(x.parse().ok()?, z.parse().ok()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Everything one tile's multiplier reads, resolved once per (re)build.
struct TileSolver<'a> {
    elevation: &'a [f32],
    w: i32,
    h: i32,
    range_m: f32,
    tag_reg: Option<&'a TagRegistry>,
    profile: MobilityProfile,
    tuning: &'a OffroadTuning,
    water: &'a WaterTileProbe<'a>,
    ground: Option<&'a GroundDeltaBook>,
    rubble: &'a HashSet<IVec2>,
    paved: Option<&'a PavedTiles>,
}

impl TileSolver<'_> {
    /// Water a driver counts on at `t`: at least the river's usual depth, even while a dam holds it
    /// back and the bed lies dry, because it comes back without warning. Ground raised by `delta` m
    /// (fill) lifts the tile out of the channel.
    fn crossing_depth_m(&self, t: IVec2, delta: f32) -> f32 {
        self.water.depth_m(t).max(self.water.channel_depth_m(t) - delta.max(0.0))
    }

    /// Speed multiplier of tile `t` (0 = wall) from its land tags, stand code and wetness.
    fn mul(&self, t: IVec2, tags: Option<&TagSet>, stand: u8, wet: (f32, f32)) -> f32 {
        let grade = tile_grade(self.elevation, self.w, self.h, t.x, t.y, self.range_m);
        let (mut cost, mut blocked) = match (self.tag_reg, tags) {
            (Some(reg), Some(ts)) => {
                let hint = evaluate_tile(&self.profile, ts, grade, 1.0, reg, 1.0);
                (hint.cost_mul, hint.blocked)
            }
            _ => (1.0, grade > self.profile.max_grade),
        };
        if stand_blocks_wheeled(stand) {
            blocked = true;
        } else if stand == CELL_SHRUB {
            cost = cost.max(SHRUB_COST_MUL);
        }
        let mut wet = wet;
        if self.paved.is_some_and(|p| p.0.contains(&t)) {
            (cost, blocked, wet) = (1.0, false, (0.0, 0.0));
        }
        let delta = self.ground.map_or(0.0, |g| g.delta_at(t.x, t.y));
        offroad_cell_mul_with_scar(
            cost,
            blocked,
            self.crossing_depth_m(t, delta),
            self.rubble.contains(&t),
            delta,
            wet.0,
            wet.1,
            self.tuning,
        )
    }
}

/// Sole writer of [`OffroadSpeedField`]. The whole map (409,600 tiles at 640²) is solved for a
/// new world, cleared works and every [`REBUILD_EVERY_STEPS`] (water, weather); a ground edit or
/// a debris block change re-solves only the tiles it touched (plus slope neighbours). DamFlood
/// edits the ground every few frames while the dam fills, and solving the map on each edit cost
/// ~9-11 ms a frame on average.
pub fn publish_offroad_speed_field_system(
    terrain: OffroadTerrainReads,
    water: WaterTileProbe,
    ground: OffroadGroundReads,
    clock: Option<Res<SimStepClock>>,
    cleared: Option<Res<crate::systems::ecology::stand_works::StandClearingRevision>>,
    mut field: ResMut<OffroadSpeedField>,
    mut state: Local<OffroadRebuildState>,
) {
    let (Some(dense), Some(params)) = (terrain.dense.as_deref(), terrain.params.as_deref()) else {
        return;
    };
    if !dense.is_live_height_grid() {
        return;
    }
    let step = clock.as_ref().map_or(0, |c| c.steps);
    let (w, h) = (dense.width as i32, dense.height as i32);

    // Ground edits since the last look: their tiles and slope neighbours wait for a patch.
    let mut journal_reset = false;
    if let Some(j) = ground.journal.as_deref() {
        if (j.seq, j.epoch) != state.journal {
            let (seq, epoch) = state.journal;
            match j.since(seq).filter(|_| epoch == j.epoch) {
                Some(cells) => {
                    let mut add = Vec::new();
                    for c in cells {
                        add.push(c.tile);
                        for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                            add.push(c.tile + d);
                        }
                    }
                    state.pending.extend(add.into_iter().filter(|t| t.x >= 0 && t.y >= 0 && t.x < w && t.y < h));
                }
                None => journal_reset = true,
            }
            state.journal = (j.seq, j.epoch);
        }
    }
    // Blocking debris is felt at once (a truck must not drive into a heap); plain ground edits
    // patch at most every GROUND_REBUILD_MIN_STEPS.
    let debris_changed = ground.debris.as_ref().is_some_and(|d| d.is_changed());
    let fresh = (debris_changed || field.is_empty()).then(|| rubble_tiles(ground.debris.as_deref()));
    let rubble_diff: Vec<IVec2> =
        fresh.as_ref().map(|r| state.rubble.symmetric_difference(r).copied().collect()).unwrap_or_default();
    let rubble = fresh.unwrap_or_else(|| std::mem::take(&mut state.rubble));

    let since_full = state.last_full.map_or(u64::MAX, |s| step.saturating_sub(s));
    let full = field.is_empty()
        || field.width != dense.width
        || field.height != dense.height
        || journal_reset
        || terrain.dense.as_ref().is_some_and(|d| d.is_changed())
        // Works cleared the stand under a site / track: trucks can drive there now.
        || cleared.as_ref().is_some_and(|c| c.is_changed() && !c.is_added())
        || ground.paved.as_ref().is_some_and(|p| p.is_changed() && !p.is_added())
        || since_full >= REBUILD_EVERY_STEPS;
    let since_patch = state.last_patch.map_or(u64::MAX, |s| step.saturating_sub(s));
    let ground_due = !state.pending.is_empty() && since_patch >= GROUND_REBUILD_MIN_STEPS;
    if !full && !ground_due && rubble_diff.is_empty() {
        state.rubble = rubble;
        return;
    }

    let tag_reg = terrain
        .handles
        .as_deref()
        .zip(terrain.tag_assets.as_deref())
        .and_then(|(hd, a)| a.get(&hd.tag_registry));
    let profile = terrain
        .handles
        .as_deref()
        .zip(terrain.mobility_assets.as_deref())
        .and_then(|(hd, a)| a.get(&hd.mobility_profiles))
        .and_then(|reg| reg.profiles.iter().find(|p| p.id == WHEELED_PROFILE).cloned())
        .unwrap_or_else(fallback_profile);
    let solver = TileSolver {
        elevation: &dense.elevation,
        w,
        h,
        range_m: params.elevation_range_m,
        tag_reg,
        profile,
        tuning: &crate::infrastructure::road_tier_table().offroad,
        water: &water,
        ground: ground.book.as_deref(),
        rubble: &rubble,
        paved: ground.paved.as_deref(),
    };

    if full {
        field.rebuilds = field.rebuilds.wrapping_add(1);
        let mul = solve_whole_map(&solver, &terrain);
        publish_whole_map(&mut field, mul, dense.width, dense.height);
        state.last_full = Some(step);
        state.last_patch = Some(step);
        state.pending.clear();
    } else {
        let mut tiles: Vec<IVec2> = rubble_diff;
        if ground_due {
            tiles.extend(state.pending.drain());
            state.last_patch = Some(step);
        }
        tiles.sort_unstable_by_key(|t| (t.y, t.x));
        tiles.dedup();
        field.patches = field.patches.wrapping_add(1);
        let changes = solve_tiles(&solver, &terrain, &tiles);
        publish_patch(&mut field, &changes);
    }
    state.rubble = rubble;
}

/// Per-chunk tile inputs: land tags, stand code, (soil moisture, snow).
fn chunk_inputs(
    matrix: &ChunkCellMatrix,
    weather: Option<&ChunkWeather>,
    stand: Option<&ChunkCellStand>,
    li: usize,
) -> (Option<TagSet>, u8, (f32, f32)) {
    let wet = weather.map_or((0.45, 0.0), |c| (c.soil_moisture, c.snow_depth));
    let code = stand.and_then(|s| s.render.get(li).copied()).unwrap_or(0);
    (matrix.tags.get(li).copied(), code, wet)
}

/// Every tile's multiplier, solved on all cores (each row reads only the inputs).
fn solve_whole_map(solver: &TileSolver, terrain: &OffroadTerrainReads) -> Vec<f32> {
    let (w, h) = (solver.w, solver.h);
    let side = CHUNK_TILES_SIM as i32;
    let across = (w + side - 1) / side;
    let mut grid: Vec<Option<_>> = Vec::new();
    grid.resize_with((across * ((h + side - 1) / side)) as usize, || None);
    for (matrix, chunk, weather, stand) in &terrain.chunks {
        let c = chunk.coord;
        if c.x >= 0 && c.y >= 0 && c.x < across {
            if let Some(slot) = grid.get_mut((c.y * across + c.x) as usize) {
                *slot = Some((matrix, weather, stand));
            }
        }
    }
    let mut mul = vec![0.0; (w * h) as usize];
    mul.par_chunks_mut(w as usize).enumerate().for_each(|(y, row)| {
        let y = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (lx, ly) = (x % side, y % side);
            let inputs = grid[(y / side * across + x / side) as usize].as_ref().and_then(|(m, weather, stand)| {
                (lx < m.size.x as i32 && ly < m.size.y as i32)
                    .then(|| chunk_inputs(m, *weather, *stand, (ly * m.size.x as i32 + lx) as usize))
            });
            let (tags, stand, wet) = inputs.unwrap_or((None, 0, (0.45, 0.0)));
            *out = solver.mul(IVec2::new(x, y), tags.as_ref(), stand, wet);
        }
    });
    mul
}

/// New multipliers of `tiles` (in bounds), as `(index, mul)`.
fn solve_tiles(solver: &TileSolver, terrain: &OffroadTerrainReads, tiles: &[IVec2]) -> Vec<(usize, f32)> {
    let chunks: std::collections::HashMap<IVec2, _> =
        terrain.chunks.iter().map(|(m, c, wx, st)| (c.coord, (m, wx, st))).collect();
    let side = CHUNK_TILES_SIM as i32;
    tiles
        .iter()
        .filter(|t| t.x >= 0 && t.y >= 0 && t.x < solver.w && t.y < solver.h)
        .map(|&t| {
            let local = IVec2::new(t.x.rem_euclid(side), t.y.rem_euclid(side));
            let inputs = chunks.get(&IVec2::new(t.x.div_euclid(side), t.y.div_euclid(side))).and_then(|(m, wx, st)| {
                (local.x < m.size.x as i32 && local.y < m.size.y as i32).then(|| {
                    let li = (local.y * m.size.x as i32 + local.x) as usize;
                    chunk_inputs(m, *wx, *st, li)
                })
            });
            let (tags, stand, wet) = inputs.unwrap_or((None, 0, (0.45, 0.0)));
            ((t.y * solver.w + t.x) as usize, solver.mul(t, tags.as_ref(), stand, wet))
        })
        .collect()
}

fn push_wall_delta(field: &mut OffroadSpeedField, delta: WallDelta) {
    if delta.closed.is_empty() && delta.opened == 0 {
        return;
    }
    field.wall_revision = field.wall_revision.wrapping_add(1);
    let mut delta = delta;
    delta.revision = field.wall_revision;
    field.wall_deltas.push_back(delta);
    while field.wall_deltas.len() > WALL_DELTAS_KEPT {
        field.wall_deltas.pop_front();
    }
}

fn publish_whole_map(field: &mut OffroadSpeedField, mul: Vec<f32>, width: u32, height: u32) {
    if field.width == width && field.height == height && field.mul == mul {
        return;
    }
    if field.mul.len() != mul.len() {
        // New extent: everything is new; deltas cannot describe it.
        field.wall_revision = field.wall_revision.wrapping_add(1);
        field.wall_deltas.clear();
    } else {
        let w = width as i32;
        let mut delta = WallDelta::default();
        for (i, (a, b)) in field.mul.iter().zip(&mul).enumerate() {
            match (*a <= 0.0, *b <= 0.0) {
                (false, true) => delta.closed.push(IVec2::new(i as i32 % w, i as i32 / w)),
                (true, false) => delta.opened += 1,
                _ => {}
            }
        }
        push_wall_delta(field, delta);
    }
    field.width = width;
    field.height = height;
    field.walls = mul.iter().filter(|m| **m <= 0.0).count() as u32;
    field.mul = mul;
    field.revision = field.revision.wrapping_add(1);
}

fn publish_patch(field: &mut OffroadSpeedField, changes: &[(usize, f32)]) {
    let w = field.width as i32;
    let mut delta = WallDelta::default();
    let mut any = false;
    for &(i, m) in changes {
        let Some(old) = field.mul.get(i).copied() else {
            continue;
        };
        if old == m {
            continue;
        }
        any = true;
        match (old <= 0.0, m <= 0.0) {
            (false, true) => {
                delta.closed.push(IVec2::new(i as i32 % w, i as i32 / w));
                field.walls += 1;
            }
            (true, false) => {
                delta.opened += 1;
                field.walls = field.walls.saturating_sub(1);
            }
            _ => {}
        }
        field.mul[i] = m;
    }
    if any {
        push_wall_delta(field, delta);
        field.revision = field.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walls_since_reports_closed_tiles_and_openings_within_the_kept_window() {
        let mut f = OffroadSpeedField { width: 4, height: 1, mul: vec![1.0; 4], wall_revision: 5, ..Default::default() };
        f.wall_deltas.push_back(WallDelta { revision: 4, closed: vec![IVec2::new(0, 0)], opened: 0 });
        f.wall_deltas.push_back(WallDelta { revision: 5, closed: vec![IVec2::new(2, 0)], opened: 1 });
        assert_eq!(f.walls_since(5), Some((vec![], false)));
        assert_eq!(f.walls_since(4), Some((vec![IVec2::new(2, 0)], true)));
        assert_eq!(f.walls_since(3), Some((vec![IVec2::new(0, 0), IVec2::new(2, 0)], true)));
        assert_eq!(f.walls_since(2), None, "older than the kept deltas");
    }

    fn tuning() -> OffroadTuning {
        OffroadTuning::default()
    }

    #[test]
    fn deep_water_and_blocked_land_are_walls_a_ford_is_slow() {
        let t = tuning();
        assert_eq!(offroad_cell_mul(1.0, false, t.ford_max_m + 0.1, false, 0.45, 0.0, &t), 0.0);
        assert_eq!(offroad_cell_mul(1.0, true, 0.0, false, 0.45, 0.0, &t), 0.0);
        let dry = offroad_cell_mul(1.0, false, 0.0, false, 0.45, 0.0, &t);
        let ford = offroad_cell_mul(1.0, false, t.ford_max_m * 0.5, false, 0.45, 0.0, &t);
        assert!((dry - 1.0).abs() < 1e-5 && ford < dry * 0.5, "dry {dry} ford {ford}");
    }

    #[test]
    fn sparse_forest_mud_snow_and_rubble_slow_a_tile_dense_forest_is_a_wall() {
        let t = tuning();
        let open = offroad_cell_mul(1.0, false, 0.0, false, 0.45, 0.0, &t);
        let sparse = offroad_cell_mul(3.0, false, 0.0, false, 0.45, 0.0, &t);
        let mud = offroad_cell_mul(1.0, false, 0.0, false, 1.0, 0.0, &t);
        let snow = offroad_cell_mul(1.0, false, 0.0, false, 0.45, 1.0, &t);
        let rubble = offroad_cell_mul(1.0, false, 0.0, true, 0.45, 0.0, &t);
        let shallow_crater = offroad_cell_mul_with_scar(1.0, false, 0.0, false, -0.75, 0.45, 0.0, &t);
        let shallow_heap = offroad_cell_mul_with_scar(1.0, false, 0.0, false, 0.5, 0.45, 0.0, &t);
        assert!(shallow_crater < open && shallow_crater > rubble * 0.9, "shallow crater slows");
        assert!(shallow_heap < open && shallow_heap > rubble, "shallow heap slows less than hard debris");
        for (name, m) in [("sparse", sparse), ("mud", mud), ("snow", snow), ("rubble", rubble)] {
            assert!(m < open && m >= MIN_PASSABLE_MUL, "{name} {m}");
        }
        assert_eq!(offroad_cell_mul(1.0, true, 0.0, false, 0.45, 0.0, &t), 0.0);
        assert!(stand_blocks_wheeled(CELL_OLD) && stand_blocks_wheeled(CELL_YOUNG));
        assert!(!stand_blocks_wheeled(CELL_SHRUB));
    }

    #[test]
    fn a_line_is_timed_by_its_slow_tiles_and_stopped_by_a_wall() {
        let mut f = OffroadSpeedField { width: 4, height: 1, mul: vec![1.0, 0.5, 1.0, 1.0], ..Default::default() };
        let m = f.line_mul(Vec2::new(0.5, 0.5), Vec2::new(3.5, 0.5));
        assert!(m < 1.0 && m > 0.5, "harmonic mean of 1, 0.5, 1: {m}");
        f.mul[2] = 0.0;
        assert_eq!(f.line_mul(Vec2::new(0.5, 0.5), Vec2::new(3.5, 0.5)), 0.0);
        assert!(f.logistics_tile(IVec2::new(2, 0)).blocked);
        assert_eq!(OffroadSpeedField::default().line_mul(Vec2::ZERO, Vec2::ONE), 1.0, "empty field = plain off-road");
    }

    #[test]
    fn steep_ground_reads_as_a_steep_grade() {
        // 1 normalised unit × 100 m range over one 16 m tile.
        let elev = vec![0.0, 1.0, 0.0, 0.0];
        let g = tile_grade(&elev, 2, 2, 0, 0, 100.0);
        assert!((g - 100.0 / TILE_METRES_GAMEPLAY).abs() < 1e-4, "{g}");
    }

    /// A 20 × 12 map with a river (wall) down x = 10, fordable only at y = 10.
    fn river_map() -> OffroadSpeedField {
        let (w, h) = (20u32, 12u32);
        let mut mul = vec![1.0; (w * h) as usize];
        for y in 0..h {
            if y != 10 {
                mul[(y * w + 10) as usize] = 0.0;
            }
        }
        mul[(10 * w + 10) as usize] = 0.35;
        OffroadSpeedField { width: w, height: h, mul, ..Default::default() }
    }

    #[test]
    fn the_cross_country_path_goes_round_a_river_through_its_ford() {
        use crate::systems::navigation::{plan_truck_tile_waypoints, LogisticsNodeArray, LogisticsPathConcern};
        let field = river_map();
        let mut scratch = LogisticsNodeArray::default();
        let (a, b) = (Vec2::new(3.5, 2.5), Vec2::new(16.5, 2.5));
        let pts = plan_truck_tile_waypoints(&mut scratch, a, b, LogisticsPathConcern::DEFAULT, None, 0, Some(&field));
        let crosses_at_ford = pts.windows(2).any(|w| {
            let (lo, hi) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
            w[0].y.floor() == 10.0 && w[1].y.floor() == 10.0 && lo < 10.0 && hi > 11.0
        });
        assert!(crosses_at_ford, "crosses the river at the ford row: {pts:?}");
        for w in pts.windows(2) {
            assert!(field.line_mul(w[0], w[1]) > 0.0, "no stretch through the river: {w:?}");
        }
        // Timed over the field: slower than the straight line at the plain off-road speed.
        let route = crate::systems::navigation::offroad_route(pts, 5.0, Some(&field));
        let straight = crate::economy::logistics::routes::TruckRoute::uniform(vec![a, b], 5.0);
        assert!(route.time_s(12.0) > straight.time_s(12.0) * 1.5, "the detour and ford cost time");
    }

    #[test]
    fn sealed_river_does_not_get_a_straight_line_through_water() {
        use crate::systems::navigation::{plan_truck_tile_waypoints, LogisticsNodeArray, LogisticsPathConcern};
        // Same river map but the ford is sealed — no land path should invent a water crossing.
        let mut field = river_map();
        field.mul[(10 * field.width + 10) as usize] = 0.0;
        let mut scratch = LogisticsNodeArray::default();
        let (a, b) = (Vec2::new(3.5, 2.5), Vec2::new(16.5, 2.5));
        let pts = plan_truck_tile_waypoints(&mut scratch, a, b, LogisticsPathConcern::DEFAULT, None, 0, Some(&field));
        assert!(pts.len() < 2, "unreachable stays put, got {pts:?}");
    }

    #[test]
    fn a_formation_steps_round_a_wall_and_holds_when_boxed_in() {
        use crate::combat::formation::next_formation_step;
        let field = river_map();
        // Heading east into the river: sidesteps along y toward a target that is also south.
        assert_eq!(next_formation_step(IVec2::new(9, 3), IVec2::new(15, 5), Some(&field)), Some(IVec2::new(9, 4)));
        // Straight east into the wall with nothing to the side: holds.
        assert_eq!(next_formation_step(IVec2::new(9, 3), IVec2::new(15, 3), Some(&field)), None);
        // At the ford it crosses.
        assert_eq!(next_formation_step(IVec2::new(9, 10), IVec2::new(15, 10), Some(&field)), Some(IVec2::new(10, 10)));
    }

    /// A dam holds the river back: the live bed is dry, yet trucks must still take the bridge. Fill
    /// up to the bank makes it land; a brook shallow enough to ford stays a ford.
    #[test]
    fn a_river_bed_run_dry_is_still_a_wall_until_it_is_filled() {
        use crate::systems::water::{SurfaceWaterField, WorldStaticWaterDepth};
        let (w, h) = (8_u32, 1_u32);
        let n = (w * h) as usize;
        let mut live = SurfaceWaterField::default();
        live.allocate(0, 0, w, h, vec![10.0; n], 0.0);
        let mut usual = vec![0.0; n];
        usual[3] = 3.5;
        usual[5] = 0.2;
        let mut app = App::new();
        app.insert_resource(live)
            .insert_resource(WorldStaticWaterDepth { width: w, height: h, depth_m: usual, stamp: 1 })
            .add_systems(Update, |water: WaterTileProbe| {
                assert!(water.seeded());
                assert_eq!(water.depth_m(IVec2::new(3, 0)), 0.0, "the bed lies dry");
                let (tuning, rubble, paved) = (tuning(), HashSet::new(), PavedTiles([IVec2::new(1, 0), IVec2::new(3, 0)].into()));
                let solver = TileSolver {
                    elevation: &[0.5; 8],
                    w: 8,
                    h: 1,
                    range_m: 100.0,
                    tag_reg: None,
                    profile: fallback_profile(),
                    tuning: &tuning,
                    water: &water,
                    ground: None,
                    rubble: &rubble,
                    paved: Some(&paved),
                };
                let mul = |x| solver.mul(IVec2::new(x, 0), None, 0, (0.3, 0.0));
                assert_eq!(mul(3), 0.0, "river bed");
                let in_mud = |x| solver.mul(IVec2::new(x, 0), None, 0, (1.0, 0.5));
                assert!(in_mud(1) == 1.0 && in_mud(0) < 1.0, "paving stays firm in mud and snow");
                assert!(mul(5) > 0.0 && mul(5) < mul(0), "brook is a slow ford");
                assert_eq!(solver.crossing_depth_m(IVec2::new(3, 0), 3.5), 0.0, "filled to the bank");
            });
        app.update();
    }

    /// A ground edit re-solves only its own tiles (no whole-map rebuild), and the patched field
    /// equals what a whole-map solve of the same ground gives.
    #[test]
    fn a_ground_edit_patches_its_tiles_and_matches_a_full_rebuild() {
        use crate::economy::logistics::debris_block::publish_debris_route_blocks_system;
        use crate::economy::logistics::LogisticsRouteDirtyTiles;
        use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformPlugin, GroundDeformQueue, GroundDeformSet};
        let (w, h) = (48_u32, 48_u32);
        let n = (w * h) as usize;
        let mut app = App::new();
        app.init_resource::<WorldGenParams>()
            .add_plugins(GroundDeformPlugin)
            .insert_resource(WorldGenDenseTerrainCache {
                width: w,
                height: h,
                elevation: vec![0.5; n],
                moisture: vec![0.3; n],
                temperature: vec![0.3; n],
                family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
                region_index: vec![0; n],
            })
            .init_resource::<DebrisRouteBlockBook>()
            .init_resource::<LogisticsRouteDirtyTiles>()
            .init_resource::<SimStepClock>()
            .init_resource::<OffroadSpeedField>()
            .add_systems(
                Update,
                (publish_debris_route_blocks_system, publish_offroad_speed_field_system)
                    .chain()
                    .after(GroundDeformSet::Drain),
            );
        app.update();
        let flat = app.world().resource::<OffroadSpeedField>().clone();
        assert_eq!((flat.rebuilds, flat.patches), (1, 0));

        // A tall heap (blocks its centre) and a shallow bowl elsewhere.
        app.world_mut().resource_mut::<GroundDeformQueue>().push(GroundDeformOp::Heap {
            centre_m: Vec2::new(20.5 * 16.0, 20.5 * 16.0),
            inner_radius_m: 0.0,
            outer_radius_m: 12.0,
            volume_m3: 16.0 * 16.0 * 3.0,
        });
        app.world_mut().resource_mut::<GroundDeformQueue>().push(GroundDeformOp::Bowl {
            centre_m: Vec2::new(35.5 * 16.0, 10.5 * 16.0),
            radius_m: 30.0,
            depth_m: 0.8,
        });
        app.world_mut().resource_mut::<SimStepClock>().steps += GROUND_REBUILD_MIN_STEPS;
        app.update();
        let patched = app.world().resource::<OffroadSpeedField>().clone();
        assert_eq!(patched.rebuilds, 1, "no whole-map rebuild for a ground edit");
        assert!(patched.patches >= 1);
        assert_ne!(patched.mul, flat.mul, "the edit changed the field");
        assert!(app.world().resource::<DebrisRouteBlockBook>().blocks_tile(20, 20));
        let heap = IVec2::new(20, 20);
        assert!(patched.mul_at(heap) < flat.mul_at(heap), "the heap's rubble slows its tile at once");

        // A whole-map solve of the same ground gives the same field.
        app.world_mut().resource_mut::<SimStepClock>().steps += REBUILD_EVERY_STEPS;
        app.update();
        let full = app.world().resource::<OffroadSpeedField>();
        assert_eq!(full.rebuilds, 2);
        assert_eq!(full.mul, patched.mul);
        assert_eq!(full.walls, patched.walls);
    }
}
