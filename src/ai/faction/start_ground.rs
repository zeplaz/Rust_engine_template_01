//! Ground a faction can start on: which tiles of a generated world suit a base, and the nearest
//! good one to where the start config asks for it.
//!
//! Reads world-gen output only (height, static water depth, terrain family), so the same world always
//! gives the same start. A base needs a clear, gentle, dry patch on a landmass big enough to play
//! on; every faction starts on the same landmass, so trucks and formations can reach each other
//! without a bridge. Tiles are 16 m; grades are rise / run.

use bevy::prelude::*;

use crate::construction::site_staging::{choose_level_depot_yard, yard_relief_m, YARD_RELIEF_BANDS_M};
use crate::systems::navigation::offroad_speed::tile_grade;
use crate::systems::water::{WorldStaticWaterDepth, WET_DEPTH_M};
use crate::terrain::family::default_terrain_families;
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// Steeper ground than this stops a truck (the `wheeled_logistics` mobility profile's limit).
const DRIVE_MAX_GRADE: f32 = 0.4;
/// Bases keep this far apart (tiles, 768 m) unless the map has no room.
const BASE_GAP_TILES: i32 = 48;
/// Where there is no room for that: apart enough that two start clearings do not overlap, and at
/// the very least not on one tile.
const TIGHT_GAPS_TILES: [i32; 2] = [BASE_GAP_TILES / 4, 1];
/// A landmass at least this share of the largest one is big enough to start on.
const PLAYABLE_SHARE: usize = 4;
/// Patches tried for a base, best first: half-width that must be gentle, dry and free of trees, and
/// steepest grade allowed in it.
const BASE_PATCHES: [(i32, f32); 4] = [(3, 0.15), (2, 0.25), (1, DRIVE_MAX_GRADE), (0, DRIVE_MAX_GRADE)];
/// A base may go this much further (tiles, 384 m) than its nearest good patch to give its depot yard
/// more level ground. The yard is levelled anyway, so it is never worth crossing the map for.
const YARD_SEARCH_TILES: i32 = 24;
/// Steps of yard relief (m) worth moving a base for: level by the yard's own rule, then doubling, so
/// a base does not move for a trivial gain.
const BASE_YARD_BANDS_M: [f32; 3] = [YARD_RELIEF_BANDS_M[1], YARD_RELIEF_BANDS_M[1] * 2.0, YARD_RELIEF_BANDS_M[1] * 4.0];
/// Yard band of a tile with no room for a yard at all: worse than any relief.
const NO_YARD: usize = usize::MAX;
/// Landmass id of a tile that is wet or too steep.
const NO_LAND: u32 = u32::MAX;

/// What a base tile has to offer: distance to the other bases, and the patch round it.
#[derive(Clone, Copy, Debug)]
struct BasePatch {
    gap: i32,
    half: i32,
    max_grade: f32,
}

/// Startable ground of one generated world.
#[derive(Clone, Debug, PartialEq)]
pub struct StartGround {
    size: IVec2,
    grade: Vec<f32>,
    /// Ground height (m).
    height: Vec<f32>,
    /// Landmass of each tile (4-connected ground, forest included: a player can fell it or build a
    /// road through it), or [`NO_LAND`] for water and cliffs.
    land: Vec<u32>,
    /// Tiles under closed forest: nothing starts under the trees, but a clearing is fine.
    wood: Vec<bool>,
    /// Tiles in each landmass.
    area: Vec<usize>,
}

impl StartGround {
    /// `None` until the world's height grid and its water stamp both exist and agree in size.
    #[must_use]
    pub fn survey(
        dense: &WorldGenDenseTerrainCache,
        water: &WorldStaticWaterDepth,
        elevation_range_m: f32,
    ) -> Option<Self> {
        if !dense.is_live_height_grid() || (water.width, water.height) != (dense.width, dense.height) {
            return None;
        }
        let closed_forest = default_terrain_families().id("DenseForest");
        let (w, h) = (dense.width as i32, dense.height as i32);
        let mut grade = Vec::with_capacity(dense.elevation.len());
        let mut open = Vec::with_capacity(dense.elevation.len());
        let mut wood = Vec::with_capacity(dense.elevation.len());
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let g = tile_grade(&dense.elevation, w, h, x, y, elevation_range_m);
                let wooded = closed_forest.is_some() && dense.family.get(i).copied() == closed_forest;
                let wet = water.depth_m.get(i).is_some_and(|d| *d >= WET_DEPTH_M);
                grade.push(g);
                open.push(g <= DRIVE_MAX_GRADE && !wet);
                wood.push(wooded);
            }
        }
        let height = dense.elevation.iter().map(|e| e * elevation_range_m).collect();
        Some(Self { height, ..Self::from_open(IVec2::new(w, h), grade, &open, wood) })
    }

    fn from_open(size: IVec2, grade: Vec<f32>, open: &[bool], wood: Vec<bool>) -> Self {
        let mut land = vec![NO_LAND; open.len()];
        let mut area = Vec::new();
        let mut stack = Vec::new();
        for start in 0..open.len() {
            if !open[start] || land[start] != NO_LAND {
                continue;
            }
            let id = area.len() as u32;
            let mut tiles = 0;
            land[start] = id;
            stack.push(start);
            while let Some(i) = stack.pop() {
                tiles += 1;
                let t = IVec2::new(i as i32 % size.x, i as i32 / size.x);
                for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                    let n = t + d;
                    if n.x < 0 || n.y < 0 || n.x >= size.x || n.y >= size.y {
                        continue;
                    }
                    let j = (n.y * size.x + n.x) as usize;
                    if open[j] && land[j] == NO_LAND {
                        land[j] = id;
                        stack.push(j);
                    }
                }
            }
            area.push(tiles);
        }
        Self { size, height: vec![0.0; grade.len()], grade, land, wood, area }
    }

    fn index(&self, t: IVec2) -> Option<usize> {
        (t.x >= 0 && t.y >= 0 && t.x < self.size.x && t.y < self.size.y).then(|| (t.y * self.size.x + t.x) as usize)
    }

    fn land_at(&self, t: IVec2) -> Option<u32> {
        self.index(t).map(|i| self.land[i]).filter(|id| *id != NO_LAND)
    }

    fn playable(&self, land: u32) -> bool {
        let largest = self.area.iter().copied().max().unwrap_or(0);
        self.area[land as usize] * PLAYABLE_SHARE >= largest
    }

    /// How level the depot yard's ground beside `t` is, by the rule that will place it: index into
    /// [`BASE_YARD_BANDS_M`] (its length when steeper than all), or [`NO_YARD`]. Trees there do not
    /// matter: the base's own clearing fells them.
    fn yard_band(&self, t: IVec2, land: u32) -> usize {
        let relief = |tiles: &[IVec2]| yard_relief_m(tiles, |p| self.index(p).map(|i| self.height[i]));
        choose_level_depot_yard(t, |p| self.land_at(p) != Some(land), relief).map_or(NO_YARD, |yard| {
            let uneven = relief(&yard.tiles);
            BASE_YARD_BANDS_M.iter().position(|m| uneven <= *m).unwrap_or(BASE_YARD_BANDS_M.len())
        })
    }

    /// Every tile within `half` of `t` is on `land`, no steeper than `max_grade` and not under trees.
    fn patch_ok(&self, t: IVec2, land: u32, half: i32, max_grade: f32) -> bool {
        // The middle first: it rejects most tiles at once.
        self.land_at(t) == Some(land)
            && (-half..=half).all(|dy| {
                (-half..=half).all(|dx| {
                    self.index(t + IVec2::new(dx, dy))
                        .is_some_and(|i| self.land[i] == land && self.grade[i] <= max_grade && !self.wood[i])
                })
            })
    }

    fn clear_of_trees(&self, t: IVec2) -> bool {
        self.index(t).is_some_and(|i| !self.wood[i])
    }

    /// A base may stay on `t`: dry, drivable, not under trees and on a playable landmass.
    #[must_use]
    pub fn holds_base(&self, t: IVec2) -> bool {
        self.clear_of_trees(t) && self.land_at(t).is_some_and(|land| self.playable(land))
    }

    /// Closest tile to `wish` that passes `ok`, searched in square rings.
    fn nearest(&self, wish: IVec2, ok: impl Fn(IVec2) -> bool) -> Option<IVec2> {
        let wish = wish.clamp(IVec2::ZERO, self.size - IVec2::ONE);
        (0..self.size.max_element()).find_map(|r| {
            let ring = (-r..=r).flat_map(move |dy| {
                let step = if dy.abs() == r { 1 } else { (2 * r).max(1) };
                (-r..=r).step_by(step as usize).map(move |dx| IVec2::new(dx, dy))
            });
            ring.map(|d| wish + d)
                .filter(|t| self.index(*t).is_some() && ok(*t))
                .min_by_key(|t| (t.distance_squared(wish), t.y, t.x))
        })
    }

    fn takes_base(&self, t: IVec2, land: u32, taken: &[IVec2], patch: BasePatch) -> bool {
        taken.iter().all(|o| t.distance_squared(*o) >= patch.gap * patch.gap)
            && self.patch_ok(t, land, patch.half, patch.max_grade)
    }

    /// The nearest patch to `wish` of the best kind there is, whatever its yard looks like.
    fn patch_near(&self, wish: IVec2, land: u32, taken: &[IVec2]) -> Option<(IVec2, BasePatch)> {
        [BASE_GAP_TILES, TIGHT_GAPS_TILES[0], TIGHT_GAPS_TILES[1]].into_iter().find_map(|gap| {
            BASE_PATCHES.into_iter().find_map(|(half, max_grade)| {
                let patch = BasePatch { gap, half, max_grade };
                self.nearest(wish, |t| self.takes_base(t, land, taken, patch)).map(|t| (t, patch))
            })
        })
    }

    /// Of the patches as good as `first` within [`YARD_SEARCH_TILES`] of it, the one in the best yard
    /// band, nearest to `wish` inside the band.
    fn level_yard_near(&self, wish: IVec2, first: IVec2, land: u32, taken: &[IVec2], patch: BasePatch) -> IVec2 {
        let r = YARD_SEARCH_TILES;
        let mut patches: Vec<IVec2> = (-r..=r)
            .flat_map(|dy| (-r..=r).map(move |dx| IVec2::new(dx, dy)))
            .filter(|d| d.length_squared() <= r * r)
            .map(|d| first + d)
            .filter(|t| self.takes_base(*t, land, taken, patch))
            .collect();
        patches.sort_unstable_by_key(|t| (t.distance_squared(wish), t.y, t.x));
        let mut best = (NO_YARD, first);
        for t in patches {
            let band = self.yard_band(t, land);
            if band < best.0 {
                best = (band, t);
            }
            // The yard check is the dear part: nothing further out can beat level ground.
            if band == 0 {
                break;
            }
        }
        best.1
    }

    fn base_near(&self, wish: IVec2, land: u32, taken: &[IVec2]) -> Option<IVec2> {
        let wish = wish.clamp(IVec2::ZERO, self.size - IVec2::ONE);
        self.patch_near(wish, land, taken)
            .map(|(first, patch)| self.level_yard_near(wish, first, land, taken, patch))
            // Forest from shore to shore: under the trees then, the depot yard clears its own ground.
            .or_else(|| self.nearest(wish, |t| self.land_at(t) == Some(land) && !taken.contains(&t)))
    }

    /// A base tile for every wish, all on the one landmass that moves them least. Empty when the
    /// world has no land at all.
    #[must_use]
    pub fn place_bases(&self, wishes: &[IVec2]) -> Vec<IVec2> {
        (0..self.area.len() as u32)
            .filter(|land| self.playable(*land))
            .filter_map(|land| {
                let mut bases = Vec::with_capacity(wishes.len());
                for wish in wishes {
                    let base = self.base_near(*wish, land, &bases)?;
                    bases.push(base);
                }
                let moved: i32 = bases.iter().zip(wishes).map(|(b, w)| b.distance_squared(*w)).sum();
                Some((moved, land, bases))
            })
            .min_by_key(|(moved, land, _)| (*moved, *land))
            .map(|(_, _, bases)| bases)
            .unwrap_or_default()
    }

    /// Tiles of the landmass `t` is on: what can be reached without a bridge.
    #[must_use]
    pub fn reach_tiles(&self, t: IVec2) -> usize {
        self.land_at(t).map_or(0, |land| self.area[land as usize])
    }

    /// Nearest drivable tile to `wish` on the landmass `base` stands on that no other unit has
    /// `taken` (`wish` when there is none).
    #[must_use]
    pub fn unit_near(&self, wish: IVec2, base: IVec2, taken: &[IVec2]) -> IVec2 {
        self.land_at(base)
            .and_then(|land| self.nearest(wish, |t| self.land_at(t) == Some(land) && self.clear_of_trees(t) && !taken.contains(&t)))
            .unwrap_or(wish)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::generation::world_generator_enhanced::generated_world_for_tests;
    use crate::terrain::world_map_scale::TileExtentPreset;

    const PLAYER: IVec2 = IVec2::new(24, 24);
    const RIVAL: IVec2 = IVec2::new(104, 104);

    /// A flat square world where `closed` says which tiles cannot be driven on.
    fn world(side: i32, closed: impl Fn(IVec2) -> bool) -> StartGround {
        let open: Vec<bool> = (0..side * side).map(|i| !closed(IVec2::new(i % side, i / side))).collect();
        StartGround::from_open(IVec2::splat(side), vec![0.0; open.len()], &open, vec![false; open.len()])
    }

    fn assert_good(ground: &StartGround, bases: &[IVec2]) {
        assert_eq!(bases.len(), 2);
        assert!(bases.iter().all(|b| ground.holds_base(*b)), "{bases:?}");
        assert_eq!(ground.land_at(bases[0]), ground.land_at(bases[1]), "trucks can reach the other base");
        assert!(bases[0].distance_squared(bases[1]) >= BASE_GAP_TILES * BASE_GAP_TILES, "{bases:?}");
    }

    #[test]
    fn good_ground_keeps_the_configured_tiles() {
        assert_eq!(world(192, |_| false).place_bases(&[PLAYER, RIVAL]), vec![PLAYER, RIVAL]);
    }

    #[test]
    fn a_lake_over_the_base_moves_it_to_a_clear_patch_on_the_shore() {
        let g = world(192, |t| t.distance_squared(PLAYER) < 15 * 15);
        let bases = g.place_bases(&[PLAYER, RIVAL]);
        assert_good(&g, &bases);
        assert!(g.patch_ok(bases[0], g.land_at(bases[0]).unwrap(), 3, 0.15), "not on the waterline");
        assert!(bases[0].distance_squared(PLAYER) < 25 * 25, "stays near the lake: {bases:?}");
        assert_eq!(bases[1], RIVAL, "the other base had no reason to move");
    }

    #[test]
    fn an_island_or_a_river_never_strands_one_base() {
        // The player's tile is a small dry island.
        let island = world(192, |t| (8..16).contains(&t.distance_squared(PLAYER).isqrt()));
        assert_good(&island, &island.place_bases(&[PLAYER, RIVAL]));
        // A river splits the map between the two bases.
        let river = world(192, |t| (60..66).contains(&t.x));
        let bases = river.place_bases(&[PLAYER, RIVAL]);
        assert_good(&river, &bases);
        let unit = river.unit_near(IVec2::new(63, 63), bases[0], &[]);
        assert_eq!(river.land_at(unit), river.land_at(bases[0]), "units join their base's side");
        assert_ne!(river.unit_near(IVec2::new(63, 63), bases[0], &[unit]), unit, "one unit per tile");
    }

    #[test]
    fn both_bases_pushed_to_one_shore_still_keep_their_distance() {
        let g = world(320, |t| t.x < 150 && t.y < 150);
        assert_good(&g, &g.place_bases(&[PLAYER, RIVAL]));
    }

    #[test]
    fn a_base_starts_in_a_forest_clearing_near_its_tile() {
        let side = 192;
        let n = (side * side) as usize;
        // Forest everywhere but one 9 x 9 clearing by each base's tile.
        let clearing = |t: IVec2| [IVec2::new(30, 26), RIVAL].iter().any(|c| (t - *c).abs().max_element() <= 4);
        let wood = (0..side * side).map(|i| !clearing(IVec2::new(i % side, i / side))).collect();
        let g = StartGround::from_open(IVec2::splat(side), vec![0.0; n], &vec![true; n], wood);
        let bases = g.place_bases(&[PLAYER, RIVAL]);
        assert_good(&g, &bases);
        assert!(bases.iter().all(|b| clearing(*b)) && bases[0].distance_squared(PLAYER) <= 40, "{bases:?}");
    }

    #[test]
    fn a_base_avoids_a_slope_trucks_could_still_climb() {
        let side = 192;
        let grade = (0..side * side).map(|i| if i % side < 40 { 0.3 } else { 0.0 }).collect();
        let g = StartGround::from_open(IVec2::splat(side), grade, &vec![true; (side * side) as usize], vec![false; (side * side) as usize]);
        assert!(g.place_bases(&[PLAYER, RIVAL])[0].x >= 43);
    }

    /// Gentle enough to drive all over, but a yard is only level near the foot of the slope.
    #[test]
    fn a_base_takes_level_yard_ground_close_by_but_never_crosses_the_map_for_it() {
        let side = 192;
        let n = (side * side) as usize;
        let slope_down_to = |foot: i32| {
            let height = (0..side * side).map(|i| (foot - i % side).max(0) as f32 * 1.25).collect();
            StartGround { height, ..StartGround::from_open(IVec2::splat(side), vec![0.125; n], &vec![true; n], vec![false; n]) }
        };
        let close = slope_down_to(50);
        let bases = close.place_bases(&[PLAYER, RIVAL]);
        let land = close.land_at(PLAYER).unwrap();
        assert!(close.yard_band(PLAYER, land) > 0 && close.yard_band(bases[0], land) == 0, "{bases:?}");
        assert_eq!(bases[0].y, PLAYER.y, "no further than it has to: {bases:?}");
        assert!(bases[0].distance_squared(PLAYER) <= YARD_SEARCH_TILES * YARD_SEARCH_TILES, "{bases:?}");
        assert_eq!(bases[1], RIVAL, "already level");
        assert_eq!(slope_down_to(100).place_bases(&[PLAYER, RIVAL]), vec![PLAYER, RIVAL], "level ground is too far");
    }

    /// The shipped start on a world from the real generator: each base is dry, has the most
    /// level yard ground near its nearest good patch and mostly open land round it, and
    /// trucks can drive from one to the other.
    fn assert_fair_start_on_generated_world(seed: u64, extent: TileExtentPreset) {
        let (params, _, grid, dense) = generated_world_for_tests(seed, extent);
        let water = WorldStaticWaterDepth::from_water_grid(
            &grid,
            &dense.elevation,
            params.biome_tuning.shallow_water_height_max,
            params.elevation_range_m,
        );
        let g = StartGround::survey(&dense, &water, params.elevation_range_m).expect("world ready");
        let bases = g.place_bases(&[PLAYER, RIVAL]);
        let at = format!("seed {seed}, {} tiles, {bases:?}", extent.tiles_per_axis());
        assert_eq!(bases.len(), 2, "{at}");
        for (i, (&base, wish)) in bases.iter().zip([PLAYER, RIVAL]).enumerate() {
            assert!(water.is_wet_world(base.x, base.y) == Some(false) && g.holds_base(base), "dry: {at}");
            let land = g.land_at(base).expect("on land");
            let taken = &bases[..i];
            let (first, patch) = g.patch_near(wish, land, taken).expect("a clear patch");
            let near = |t: IVec2| t.distance_squared(first) <= YARD_SEARCH_TILES * YARD_SEARCH_TILES;
            assert!(near(base) && g.takes_base(base, land, taken, patch), "strayed from {first}: {at}");
            let band = g.yard_band(base, land);
            assert_ne!(band, NO_YARD, "no room for a yard: {at}");
            let better = (0..g.size.x * g.size.y)
                .map(|i| IVec2::new(i % g.size.x, i / g.size.x))
                .filter(|t| near(*t) && g.takes_base(*t, land, taken, patch))
                .find(|t| g.yard_band(*t, land) < band);
            assert_eq!(better, None, "more level yard ground than band {band} near {first}: {at}");
            // Room to grow: at least half the ground within 24 tiles (384 m) can be driven to.
            let around: Vec<IVec2> = (-24..=24)
                .flat_map(|dy| (-24..=24).map(move |dx| base + IVec2::new(dx, dy)))
                .filter(|t| g.index(*t).is_some())
                .collect();
            let open = around.iter().filter(|t| g.land_at(**t) == Some(land)).count();
            assert!(open * 2 >= around.len(), "hemmed in ({open} of {}): {at}", around.len());
        }
        assert_eq!(g.land_at(bases[0]), g.land_at(bases[1]), "reachable by land: {at}");
        assert_ne!(bases[0], bases[1], "{at}");
    }

    #[test]
    fn a_generated_small_world_gives_both_sides_a_fair_start() {
        assert_fair_start_on_generated_world(7, TileExtentPreset::TacticalSmall);
    }

    #[test]
    #[ignore = "generates six worlds; run: powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib faction::start_ground -- --ignored"]
    fn generated_worlds_of_several_seeds_and_sizes_give_both_sides_a_fair_start() {
        for extent in [TileExtentPreset::TacticalSmall, TileExtentPreset::MediumSmall] {
            for seed in [77, 4242, 14_046_650_793_090_929_382] {
                assert_fair_start_on_generated_world(seed, extent);
            }
        }
    }

    #[test]
    fn a_lone_clearing_never_takes_both_bases_on_one_tile() {
        let side = 192;
        let n = (side * side) as usize;
        let wood = (0..side * side).map(|i| (IVec2::new(i % side, i / side) - IVec2::splat(60)).abs().max_element() > 3).collect();
        let g = StartGround::from_open(IVec2::splat(side), vec![0.0; n], &vec![true; n], wood);
        let bases = g.place_bases(&[PLAYER, RIVAL]);
        assert_eq!(bases.len(), 2);
        assert_ne!(bases[0], bases[1]);
    }

    /// Harsher than most generated worlds and cheap on large maps: scattered lakes and forest, the
    /// same for the same seed.
    #[test]
    fn scattered_lakes_and_forest_on_several_map_sizes_leave_every_base_dry_and_connected() {
        for side in [64, 128, 256, 512] {
            for seed in [77_u64, 4242, 14_046_650_793_090_929_382] {
                let mut state = seed;
                let mut next = |m: i32| {
                    state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    ((state >> 33) % m as u64) as i32
                };
                let mut blob = |radius: i32| (IVec2::new(next(side), next(side)), 2 + next(radius));
                let lakes: Vec<_> = (0..6).map(|_| blob(side / 8)).collect();
                let woods: Vec<_> = (0..12).map(|_| blob(side / 6)).collect();
                let inside = |list: &[(IVec2, i32)], i: i32| {
                    list.iter().any(|(c, r)| IVec2::new(i % side, i / side).distance_squared(*c) < r * r)
                };
                let open: Vec<bool> = (0..side * side).map(|i| !inside(&lakes, i)).collect();
                let wood = (0..side * side).map(|i| inside(&woods, i)).collect();
                let g = StartGround::from_open(IVec2::splat(side), vec![0.0; open.len()], &open, wood);
                let bases = g.place_bases(&[PLAYER, RIVAL]);
                assert_eq!(bases.len(), 2, "{side} {seed}");
                assert!(bases.iter().all(|b| g.land_at(*b).is_some_and(|l| g.playable(l))), "{side} {seed} {bases:?}");
                assert_eq!(g.land_at(bases[0]), g.land_at(bases[1]), "{side} {seed} {bases:?}");
                assert_ne!(bases[0], bases[1], "{side} {seed}");
            }
        }
    }

    #[test]
    fn a_world_without_land_or_smaller_than_the_config_does_not_panic() {
        assert!(world(64, |_| true).place_bases(&[PLAYER, RIVAL]).is_empty());
        let small = world(64, |_| false);
        assert!(small.place_bases(&[PLAYER, RIVAL]).iter().all(|b| small.holds_base(*b)));
    }

    #[test]
    fn the_survey_reads_water_slope_and_closed_forest() {
        let side = 96_u32;
        let n = (side * side) as usize;
        let forest = default_terrain_families().id("DenseForest").expect("DenseForest family");
        let mut dense = WorldGenDenseTerrainCache {
            width: side,
            height: side,
            elevation: vec![0.5; n],
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        };
        let mut water = WorldStaticWaterDepth { width: side, height: side, depth_m: vec![0.0; n], stamp: 1 };
        let at = |t: IVec2| (t.y * side as i32 + t.x) as usize;
        let (lake, wood, cliff) = (IVec2::new(10, 10), IVec2::new(30, 30), IVec2::new(50, 50));
        water.depth_m[at(lake)] = 2.0;
        dense.family[at(wood)] = forest;
        dense.elevation[at(cliff)] = 1.0;
        let g = StartGround::survey(&dense, &water, 400.0).expect("world ready");
        for bad in [lake, wood, cliff] {
            assert!(!g.holds_base(bad), "{bad}");
        }
        assert!(g.holds_base(IVec2::new(70, 70)));
        water.width = 1;
        assert!(StartGround::survey(&dense, &water, 400.0).is_none(), "water from another world");
    }
}
