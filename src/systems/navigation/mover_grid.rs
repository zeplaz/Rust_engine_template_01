//! **PH-2** — mover spatial hash grid and the tile field index (`plan_physics_scale_v1.md`).
//!
//! * [`MoverSpatialGrid`]: one uniform hash grid over mover positions (cell
//!   [`MOVER_GRID_CELL`] ≈ 2 tiles). Sole writer [`rebuild_mover_spatial_grid_system`], once per
//!   sim step (frames with no sub-step due keep the last grid). Consumers read it: steering
//!   separation / avoidance ([`SteeringNeighborView`]) today; blast casualty queries and air
//!   defence sensors later. A neighbour query visits the few cells around a point instead of every
//!   mover, so steering costs ~O(n) instead of O(n²).
//! * [`NavTileIndex`]: dense field of nav [`Tile`]s by grid coordinate. Sole writer
//!   [`index_nav_tiles_system`] (rebuilds only when a `Tile` is added, changed or removed);
//!   [`super::find_tile_at_position`] is a direct index into it instead of a scan of every tile.
//!
//! Exactness: steering runs up to [`crate::systems::sim_control::SIM_SUBSTEPS_MAX_PER_FRAME`]
//! sub-steps per frame against one grid. [`SteeringNeighborView`] widens the cell search by the
//! largest drift of any mover since the rebuild and then filters on the sub-step's own snapshot, so
//! every sub-step sees exactly the brute-force neighbour set (same members, same order).

use bevy::ecs::entity::EntityHashMap;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::entities::Waypoints;
use crate::systems::sim_control::FixedSimSteps;
use crate::terrain::Tile;

use super::motion::SpeedModifier;
use super::potental_feild_nav::{AVOIDANCE_HALF_ANGLE_COS, AVOIDANCE_LOOKAHEAD, SEPARATION_RADIUS};

/// Grid cell edge (world units = tiles): about two tiles (plan PH-2).
pub const MOVER_GRID_CELL: f32 = 2.0;

/// Farthest a neighbour can still change steering: separation radius, or the far corner of the
/// avoidance cone (look-ahead along forward / cos of the cone half-angle ≈ 2.83).
#[must_use]
pub fn steering_neighbor_radius() -> f32 {
    SEPARATION_RADIUS.max(AVOIDANCE_LOOKAHEAD / AVOIDANCE_HALF_ANGLE_COS)
}

/// One mover in the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoverGridEntry {
    pub entity: Entity,
    pub position: Vec2,
}

/// Uniform hash grid over mover positions, rebuilt once per sim step.
///
/// Entries are stored cell by cell (counting sort), so a cell is one contiguous slice.
#[derive(Resource, Debug, Clone)]
pub struct MoverSpatialGrid {
    cell_size: f32,
    /// Entries grouped by cell; within a cell in insertion order.
    entries: Vec<MoverGridEntry>,
    /// Cell → `(start, len)` into `entries`.
    cells: HashMap<IVec2, (u32, u32)>,
    /// Entity → index into `entries`.
    slot: EntityHashMap<u32>,
    /// Sub-step index the grid was built on (`None` before the first build).
    pub built_on_step: Option<u64>,
}

impl Default for MoverSpatialGrid {
    fn default() -> Self {
        Self::with_cell_size(MOVER_GRID_CELL)
    }
}

impl MoverSpatialGrid {
    #[must_use]
    pub fn with_cell_size(cell_size: f32) -> Self {
        Self {
            cell_size: cell_size.max(f32::EPSILON),
            entries: Vec::new(),
            cells: HashMap::default(),
            slot: EntityHashMap::default(),
            built_on_step: None,
        }
    }

    #[inline]
    #[must_use]
    pub fn cell_of(&self, p: Vec2) -> IVec2 {
        IVec2::new(
            (p.x / self.cell_size).floor() as i32,
            (p.y / self.cell_size).floor() as i32,
        )
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Position the grid holds for `entity` (its position at the last rebuild).
    #[must_use]
    pub fn position_of(&self, entity: Entity) -> Option<Vec2> {
        self.slot.get(&entity).map(|&i| self.entries[i as usize].position)
    }

    /// Replace the contents with `movers` (O(n): count per cell, prefix sums, place).
    pub fn rebuild(&mut self, movers: impl IntoIterator<Item = (Entity, Vec2)>) {
        let staged: Vec<(IVec2, MoverGridEntry)> = movers
            .into_iter()
            .map(|(entity, position)| (self.cell_of(position), MoverGridEntry { entity, position }))
            .collect();
        self.cells.clear();
        self.slot.clear();
        for (cell, _) in &staged {
            self.cells.entry(*cell).or_insert((0, 0)).1 += 1;
        }
        let mut next = 0u32;
        for range in self.cells.values_mut() {
            range.0 = next;
            next += range.1;
            range.1 = 0;
        }
        self.entries.clear();
        self.entries.resize(
            staged.len(),
            MoverGridEntry { entity: Entity::PLACEHOLDER, position: Vec2::ZERO },
        );
        for (cell, entry) in staged {
            let range = self.cells.get_mut(&cell).expect("counted above");
            let at = range.0 + range.1;
            range.1 += 1;
            self.entries[at as usize] = entry;
            self.slot.insert(entry.entity, at);
        }
    }

    /// Visit every entry whose stored position lies within `radius` of `center` (inclusive).
    pub fn for_each_within(&self, center: Vec2, radius: f32, mut f: impl FnMut(&MoverGridEntry)) {
        if self.entries.is_empty() || !(radius >= 0.0) {
            return;
        }
        let r2 = radius * radius;
        let lo = self.cell_of(center - Vec2::splat(radius));
        let hi = self.cell_of(center + Vec2::splat(radius));
        for cy in lo.y..=hi.y {
            for cx in lo.x..=hi.x {
                let Some(&(start, len)) = self.cells.get(&IVec2::new(cx, cy)) else {
                    continue;
                };
                for e in &self.entries[start as usize..(start + len) as usize] {
                    if e.position.distance_squared(center) <= r2 {
                        f(e);
                    }
                }
            }
        }
    }

    /// Entities within `radius` of `center` (convenience for one-off consumers, e.g. blasts).
    #[must_use]
    pub fn entities_within(&self, center: Vec2, radius: f32) -> Vec<Entity> {
        let mut out = Vec::new();
        self.for_each_within(center, radius, |e| out.push(e.entity));
        out
    }
}

/// Sole writer of [`MoverSpatialGrid`]: rebuild from mover positions once per sim step (before
/// steering). Movers are the steering agents (`Waypoints` + `SpeedModifier`).
pub fn rebuild_mover_spatial_grid_system(
    sim_steps: FixedSimSteps,
    movers: Query<(Entity, &Transform), (With<Waypoints>, With<SpeedModifier>)>,
    mut grid: ResMut<MoverSpatialGrid>,
) {
    let Some(&(first_step, _)) = sim_steps.sub_steps().first() else {
        return;
    };
    grid.rebuild(movers.iter().map(|(e, t)| (e, t.translation.truncate())));
    grid.built_on_step = Some(first_step);
}

/// One steering sub-step's neighbour lookup: the published grid plus that sub-step's position
/// snapshot (`positions`, in steering iteration order).
///
/// Candidates come from the grid with the search widened by the largest drift of any mover since
/// the rebuild; movers the grid does not hold (spawned after it) are checked by everyone. The
/// exact radius test and the order then come from the snapshot, so the result equals
/// [`brute_force_steering_neighbors`].
pub struct SteeringNeighborView<'a> {
    grid: &'a MoverSpatialGrid,
    positions: &'a [(Entity, Vec2)],
    index_of: EntityHashMap<usize>,
    /// Snapshot indices of movers missing from the grid.
    extras: Vec<usize>,
    drift: f32,
    radius: f32,
}

impl<'a> SteeringNeighborView<'a> {
    #[must_use]
    pub fn new(grid: &'a MoverSpatialGrid, positions: &'a [(Entity, Vec2)], radius: f32) -> Self {
        let mut index_of = EntityHashMap::default();
        index_of.reserve(positions.len());
        let mut extras = Vec::new();
        let mut drift = 0.0f32;
        for (i, &(e, p)) in positions.iter().enumerate() {
            index_of.insert(e, i);
            match grid.position_of(e) {
                Some(at) => drift = drift.max(at.distance(p)),
                None => extras.push(i),
            }
        }
        Self { grid, positions, index_of, extras, drift, radius }
    }

    /// Positions of every other mover within the steering radius of mover `i`, in snapshot order.
    pub fn neighbors_of(&self, i: usize, scratch: &mut Vec<usize>, out: &mut Vec<Vec2>) {
        scratch.clear();
        out.clear();
        let (_, p) = self.positions[i];
        let r2 = self.radius * self.radius;
        // Small epsilon keeps float rounding in the drift sum from dropping a boundary neighbour.
        let search = self.radius + self.drift + 1e-4;
        self.grid.for_each_within(p, search, |entry| {
            if let Some(&j) = self.index_of.get(&entry.entity) {
                if j != i && self.positions[j].1.distance_squared(p) <= r2 {
                    scratch.push(j);
                }
            }
        });
        for &j in &self.extras {
            if j != i && self.positions[j].1.distance_squared(p) <= r2 {
                scratch.push(j);
            }
        }
        scratch.sort_unstable();
        out.extend(scratch.iter().map(|&j| self.positions[j].1));
    }
}

/// Reference O(n) per mover: every other mover within `radius`, in snapshot order.
#[must_use]
pub fn brute_force_steering_neighbors(positions: &[(Entity, Vec2)], i: usize, radius: f32) -> Vec<Vec2> {
    let p = positions[i].1;
    let r2 = radius * radius;
    positions
        .iter()
        .enumerate()
        .filter(|&(j, &(_, q))| j != i && q.distance_squared(p) <= r2)
        .map(|(_, &(_, q))| q)
        .collect()
}

/// Dense field of nav tiles by grid coordinate (`Tile.grid_x`, `Tile.grid_y`).
#[derive(Resource, Debug, Clone, Default)]
pub struct NavTileIndex {
    origin: IVec2,
    width: u32,
    height: u32,
    cells: Vec<Option<Tile>>,
}

impl NavTileIndex {
    /// Build from tiles; a later tile on the same coordinate wins.
    #[must_use]
    pub fn from_tiles<'a>(tiles: impl IntoIterator<Item = &'a Tile>) -> Self {
        let tiles: Vec<&Tile> = tiles.into_iter().collect();
        let Some(first) = tiles.first() else {
            return Self::default();
        };
        let (mut lo, mut hi) = (IVec2::new(first.grid_x, first.grid_y), IVec2::new(first.grid_x, first.grid_y));
        for t in &tiles {
            let c = IVec2::new(t.grid_x, t.grid_y);
            lo = lo.min(c);
            hi = hi.max(c);
        }
        let width = (hi.x - lo.x + 1) as u32;
        let height = (hi.y - lo.y + 1) as u32;
        let mut cells = vec![None; width as usize * height as usize];
        for t in tiles {
            let i = (t.grid_y - lo.y) as usize * width as usize + (t.grid_x - lo.x) as usize;
            cells[i] = Some(t.clone());
        }
        Self { origin: lo, width, height, cells }
    }

    /// Tile at an integer grid coordinate.
    #[inline]
    #[must_use]
    pub fn get(&self, gx: i32, gy: i32) -> Option<&Tile> {
        let x = gx.checked_sub(self.origin.x)?;
        let y = gy.checked_sub(self.origin.y)?;
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        self.cells[y as usize * self.width as usize + x as usize].as_ref()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// Sole writer of [`NavTileIndex`]: rebuild when any nav `Tile` is added, changed or removed.
pub fn index_nav_tiles_system(
    tiles: Query<&Tile>,
    changed: Query<(), Changed<Tile>>,
    mut removed: RemovedComponents<Tile>,
    mut index: ResMut<NavTileIndex>,
) {
    let any_removed = removed.read().count() > 0;
    if !any_removed && changed.is_empty() {
        return;
    }
    *index = NavTileIndex::from_tiles(tiles.iter());
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    fn movers(n: usize, side: f32, seed: u64) -> Vec<(Entity, Vec2)> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        (0..n)
            .map(|i| {
                let p = Vec2::new(rng.gen_range(-side..side), rng.gen_range(-side..side));
                (Entity::from_raw_u32(i as u32 + 1).unwrap(), p)
            })
            .collect()
    }

    fn grid_of(positions: &[(Entity, Vec2)]) -> MoverSpatialGrid {
        let mut g = MoverSpatialGrid::default();
        g.rebuild(positions.iter().copied());
        g
    }

    #[test]
    fn ph2_query_matches_brute_force_set() {
        for seed in 0..8 {
            let pos = movers(600, 20.0, seed);
            let grid = grid_of(&pos);
            assert_eq!(grid.len(), pos.len());
            for r in [0.5, 1.25, 2.0, steering_neighbor_radius(), 5.0] {
                for &(_, c) in pos.iter().step_by(7) {
                    let mut got = grid.entities_within(c, r);
                    let mut want: Vec<Entity> = pos
                        .iter()
                        .filter(|(_, q)| q.distance_squared(c) <= r * r)
                        .map(|(e, _)| *e)
                        .collect();
                    got.sort();
                    want.sort();
                    assert_eq!(got, want, "seed {seed} r {r} at {c:?}");
                }
            }
        }
    }

    #[test]
    fn ph2_query_handles_negative_coords_and_cell_edges() {
        let pos: Vec<(Entity, Vec2)> = [
            Vec2::new(-2.0, -2.0),
            Vec2::new(-0.0001, 0.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(1.9999, 2.0),
            Vec2::new(4.0, -4.0),
        ]
        .iter()
        .enumerate()
        .map(|(i, p)| (Entity::from_raw_u32(i as u32 + 1).unwrap(), *p))
        .collect();
        let grid = grid_of(&pos);
        let mut got = grid.entities_within(Vec2::ZERO, 2.83);
        got.sort();
        assert_eq!(got.len(), 4, "all but (4,-4): {got:?}");
    }

    #[test]
    fn ph2_steering_neighbors_equal_brute_force_in_order() {
        let r = steering_neighbor_radius();
        for seed in 0..6 {
            let pos = movers(800, 18.0, seed);
            let grid = grid_of(&pos);
            let view = SteeringNeighborView::new(&grid, &pos, r);
            let (mut scratch, mut out) = (Vec::new(), Vec::new());
            for i in 0..pos.len() {
                view.neighbors_of(i, &mut scratch, &mut out);
                assert_eq!(out, brute_force_steering_neighbors(&pos, i, r), "seed {seed} mover {i}");
            }
        }
    }

    /// Later sub-steps in one frame read the grid built at the frame's first sub-step; movers have
    /// moved and a new one has spawned. The view must still give the exact brute-force answer.
    #[test]
    fn ph2_stale_grid_and_new_movers_still_exact() {
        let r = steering_neighbor_radius();
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let start = movers(500, 15.0, 7);
        let grid = grid_of(&start);
        let mut now: Vec<(Entity, Vec2)> = start
            .iter()
            .map(|&(e, p)| (e, p + Vec2::new(rng.gen_range(-3.0..3.0), rng.gen_range(-3.0..3.0))))
            .collect();
        now.push((Entity::from_raw_u32(9_999).unwrap(), now[3].1 + Vec2::new(0.3, 0.1)));
        now.swap(0, 10); // iteration order may differ from the grid's
        let view = SteeringNeighborView::new(&grid, &now, r);
        let (mut scratch, mut out) = (Vec::new(), Vec::new());
        for i in 0..now.len() {
            view.neighbors_of(i, &mut scratch, &mut out);
            assert_eq!(out, brute_force_steering_neighbors(&now, i, r), "mover {i}");
        }
    }

    /// Steering output is bit-identical with grid neighbours (same members, same order).
    #[test]
    fn ph2_combined_steering_identical_to_brute_force() {
        use super::super::potental_feild_nav::combine_steering_for_depot_queue;
        let r = steering_neighbor_radius();
        let pos = movers(400, 10.0, 3);
        let grid = grid_of(&pos);
        let view = SteeringNeighborView::new(&grid, &pos, r);
        let (mut scratch, mut out) = (Vec::new(), Vec::new());
        let all: Vec<Vec2> = pos.iter().map(|(_, p)| *p).collect();
        for i in 0..pos.len() {
            let p = pos[i].1;
            let seek = (Vec2::new(3.0, -1.0) - p).normalize_or_zero();
            view.neighbors_of(i, &mut scratch, &mut out);
            let everyone: Vec<Vec2> =
                all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, q)| *q).collect();
            assert_eq!(
                combine_steering_for_depot_queue(p, seek, &out),
                combine_steering_for_depot_queue(p, seek, &everyone),
                "mover {i}"
            );
        }
    }

    #[test]
    fn ph2_rebuild_system_runs_once_per_sim_step() {
        use crate::systems::sim_control::{SimStepClockPlugin, SimTimeMicros, SIM_SUBSTEP_MICROS};
        let mut app = App::new();
        app.add_plugins(SimStepClockPlugin)
            .init_resource::<MoverSpatialGrid>()
            .add_systems(
                Update,
                rebuild_mover_spatial_grid_system
                    .after(crate::systems::sim_control::SimControlSystemSet::AdvanceSimTick),
            );
        let a = app
            .world_mut()
            .spawn((Transform::from_xyz(1.0, 1.0, 0.0), Waypoints::default(), SpeedModifier::default()))
            .id();
        app.world_mut().spawn(Transform::from_xyz(1.5, 1.0, 0.0)); // not a mover
        app.update(); // clock primes, no step due
        assert!(app.world().resource::<MoverSpatialGrid>().built_on_step.is_none());
        app.world_mut().resource_mut::<SimTimeMicros>().0 += SIM_SUBSTEP_MICROS;
        app.update();
        let grid = app.world().resource::<MoverSpatialGrid>();
        assert_eq!(grid.len(), 1);
        assert_eq!(grid.position_of(a), Some(Vec2::new(1.0, 1.0)));
        let built = grid.built_on_step;
        assert!(built.is_some());
        app.world_mut().entity_mut(a).get_mut::<Transform>().unwrap().translation.x = 5.0;
        app.update(); // no new sub-step: grid unchanged
        assert_eq!(app.world().resource::<MoverSpatialGrid>().position_of(a), Some(Vec2::new(1.0, 1.0)));
    }

    #[test]
    fn ph2_tile_index_is_direct_lookup() {
        let tiles: Vec<Tile> = (-3..4)
            .flat_map(|y| (0..5).map(move |x| Tile { grid_x: x, grid_y: y, safety_rating: (x + y) as f32, ..Tile::default() }))
            .collect();
        let idx = NavTileIndex::from_tiles(tiles.iter());
        for t in &tiles {
            assert_eq!(idx.get(t.grid_x, t.grid_y).map(|x| x.safety_rating), Some(t.safety_rating));
        }
        assert!(idx.get(5, 0).is_none());
        assert!(idx.get(0, 4).is_none());
        assert!(idx.get(-1, 0).is_none());
        assert!(NavTileIndex::default().get(0, 0).is_none());
        let found = super::super::find_tile_at_position(Vec2::new(2.4, -2.6), &idx).unwrap();
        assert_eq!((found.grid_x, found.grid_y), (2, -3));
    }

    /// Timing note for the board: `cargo test -p proc_A_dine01 --lib ph2_bench -- --ignored --nocapture`
    /// (add `--release` for release numbers). One steering pass (neighbours + separation +
    /// avoidance) for every mover at a dense depot-queue density (~0.25 movers per tile²).
    #[test]
    #[ignore = "timing benchmark, run by hand"]
    fn ph2_bench_neighbors_grid_vs_brute() {
        use super::super::potental_feild_nav::combine_steering_for_depot_queue;
        use std::time::Instant;
        let r = steering_neighbor_radius();
        for n in [1_000usize, 2_000, 5_000] {
            let side = (n as f32 / 0.25).sqrt() * 0.5;
            let pos = movers(n, side, 11);
            let seek = Vec2::new(0.7, 0.7);
            // Old system: an n-1 neighbour Vec per mover, all of it fed to the steering kernels.
            let t0 = Instant::now();
            let mut brute_sum = Vec2::ZERO;
            for i in 0..n {
                let all: Vec<Vec2> =
                    pos.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, (_, p))| *p).collect();
                brute_sum += combine_steering_for_depot_queue(pos[i].1, seek, &all);
            }
            let brute = t0.elapsed();
            // PH-2: grid rebuild + view + the same kernels on the grid neighbours.
            let t1 = Instant::now();
            let grid = grid_of(&pos);
            let view = SteeringNeighborView::new(&grid, &pos, r);
            let (mut scratch, mut out) = (Vec::new(), Vec::new());
            let mut grid_sum = Vec2::ZERO;
            let mut pairs = 0usize;
            for i in 0..n {
                view.neighbors_of(i, &mut scratch, &mut out);
                pairs += out.len();
                grid_sum += combine_steering_for_depot_queue(pos[i].1, seek, &out);
            }
            let fast = t1.elapsed();
            assert_eq!(brute_sum, grid_sum, "same steering result");
            println!(
                "PH-2 n={n}: brute {:.2} ms | grid incl. rebuild {:.2} ms ({pairs} neighbour pairs) | x{:.1}",
                brute.as_secs_f64() * 1e3,
                fast.as_secs_f64() * 1e3,
                brute.as_secs_f64() / fast.as_secs_f64().max(1e-9)
            );
        }
    }
}
