//! Corridor grading (PLAN-ROADS-v1 R-6): a placed road or railway is cut and filled into the
//! terrain, not just labelled. Between two nodes the line's bed runs straight from one node's
//! ground height to the next. The whole formation (carriageway + shoulders, [`GradeProfile`]) is
//! cut down or filled up to that bed, and past its edges a cut face (1V:1.5H) or embankment
//! (1V:2H) runs back out until it meets natural ground; every change is at most the mode's
//! cut/fill limit (`corridor_tool::mode_spec`). Bridge spans and water are left alone. The change
//! goes through the terrain's own queue (`GroundDeformOp::Corridor`), so terrain stays the single
//! writer of ground height, and water, fire and the voxel field all see it.
//!
//! Terrain height is one value per 16 m map tile, so the cross-section is resolved per tile:
//! a tile the formation overlaps takes the bed; a tile beyond takes the slope face at its
//! nearest point.
//!
//! Only lines built to order are graded (`CorridorSegment::charged`); lines the world starts
//! with sit on the ground as generated.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::bridges::BridgeBook;
use super::corridor_network::{CorridorKind, CorridorNetwork};
use super::corridor_tool::{mode_spec, CorridorToolKind};
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Counts-only grading totals for `sim_run_dump` (R-6 measure residual).
#[derive(Resource, Debug, Clone, Default)]
pub struct CorridorGradingStats {
    pub segments_graded: u32,
    pub tiles_cut: u32,
    pub tiles_fill: u32,
    /// Earthworks volume (m³): |Δh| × the 16 m map tile's area, summed over graded tiles.
    pub cut_m3: f32,
    pub fill_m3: f32,
    /// Tiles under the formation (road width + shoulders), graded to the bed.
    pub formation_tiles: u32,
    /// Tiles on a cut or fill side slope, graded back to natural ground.
    pub slope_tiles: u32,
}

/// Height changes smaller than this (m) are left to the road surface.
const MIN_GRADE_M: f32 = 0.25;
/// Water deeper than this (m) is not graded (a bridge or ford carries the line).
const WET_M: f32 = 0.3;
/// Shoulder (m, each side) graded with the carriageway: the formation is the road width plus
/// these.
pub const GRADED_SHOULDER_M: f32 = 1.5;
/// Cut side slope, horizontal run per metre of rise (1V : 1.5H).
pub const CUT_SLOPE_RUN: f32 = 1.5;
/// Fill side slope (embankment), horizontal run per metre of fall (1V : 2H).
pub const FILL_SLOPE_RUN: f32 = 2.0;
/// Map tile edge (m); terrain height is one value per tile.
const TILE_M: f32 = TILE_METRES_GAMEPLAY;
/// Centreline sampling step (tiles).
const SAMPLE_TILES: f32 = 0.25;

fn tool_kind(kind: &CorridorKind) -> CorridorToolKind {
    match kind {
        CorridorKind::Road { tier, .. } => CorridorToolKind::Road(*tier),
        CorridorKind::Rail { .. } => CorridorToolKind::Rail,
    }
}

/// Cross-section a line is graded to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradeProfile {
    /// Half the formation (carriageway + shoulders), m.
    pub half_formation_m: f32,
    /// Deepest cut / highest fill (m) at any tile.
    pub max_cut_m: f32,
}

impl GradeProfile {
    /// Profile for a corridor kind: the tier's drawn width (lanes) plus [`GRADED_SHOULDER_M`]
    /// a side.
    #[must_use]
    pub fn for_kind(kind: &CorridorKind) -> Self {
        let width_m = match kind {
            CorridorKind::Road { tier, lanes } => super::road_look::tier_width(*tier, *lanes),
            CorridorKind::Rail { .. } => mode_spec(CorridorToolKind::Rail).width,
        };
        Self { half_formation_m: width_m * 0.5 + GRADED_SHOULDER_M, max_cut_m: mode_spec(tool_kind(kind)).max_cut_m }
    }

    /// Farthest a side slope can reach from the centreline (m).
    #[must_use]
    pub fn reach_m(&self) -> f32 {
        self.half_formation_m + self.max_cut_m * CUT_SLOPE_RUN.max(FILL_SLOPE_RUN)
    }
}

/// One graded tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradedCell {
    pub tile: IVec2,
    /// Cut (negative) / fill (positive), m.
    pub delta_m: f32,
    /// Under the formation (else a side slope).
    pub formation: bool,
}

/// Distance (m) from a point (tiles) to a tile's square.
fn tile_box_distance_m(p: Vec2, tile: IVec2) -> f32 {
    let lo = tile.as_vec2();
    let hi = lo + Vec2::ONE;
    (lo - p).max(p - hi).max(Vec2::ZERO).length() * TILE_M
}

/// Grade a line through `nodes` (tile centres) to its full formation with side slopes.
///
/// Between two nodes the bed runs straight from one node's ground height to the next; a node in
/// water or under a deck takes the height where its stretch comes ashore, so the approach is never
/// cut down towards the lake or river bed (and flooded). A tile
/// the formation overlaps is cut / filled to the bed at its nearest centreline point. Past the
/// formation edge, `s` m out, the cut face rises `s / CUT_SLOPE_RUN` above the bed and the
/// embankment falls `s / FILL_SLOPE_RUN` below it: ground above the cut face is cut down to it,
/// ground below the embankment is filled up to it, so each side meets natural ground where its
/// slope daylights. Every change is clamped to `max_cut_m`. `ground(tile)` = height m;
/// `skip(tile)` = water or bridge.
#[must_use]
pub fn grade_corridor(
    nodes: &[Vec2],
    profile: GradeProfile,
    ground: &dyn Fn(IVec2) -> Option<f32>,
    skip: &dyn Fn(IVec2) -> bool,
) -> Vec<GradedCell> {
    // Per tile: nearest centreline distance (m) and the bed there.
    let mut nearest: HashMap<IVec2, (f32, f32)> = HashMap::new();
    let reach_m = profile.reach_m();
    let reach_tiles = (reach_m / TILE_M).ceil() as i32 + 1;
    for w in nodes.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = (a.distance(b) / SAMPLE_TILES).ceil().max(1.0) as usize;
        // Height a stretch is graded from at its `from` end: there, or where it comes ashore.
        let anchor = |from: Vec2, to: Vec2| {
            (0..=n)
                .map(|k| (from + (to - from) * (k as f32 / n as f32)).floor().as_ivec2())
                .find(|t| !skip(*t))
                .and_then(ground)
                .or_else(|| ground(from.floor().as_ivec2()))
        };
        let (Some(ha), Some(hb)) = (anchor(a, b), anchor(b, a)) else {
            continue;
        };
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let p = a + (b - a) * t;
            let bed = ha + (hb - ha) * t;
            let c = p.floor().as_ivec2();
            for dz in -reach_tiles..=reach_tiles {
                for dx in -reach_tiles..=reach_tiles {
                    let tile = c + IVec2::new(dx, dz);
                    let d = tile_box_distance_m(p, tile);
                    if d > reach_m {
                        continue;
                    }
                    let e = nearest.entry(tile).or_insert((f32::INFINITY, bed));
                    if d < e.0 {
                        *e = (d, bed);
                    }
                }
            }
        }
    }
    let mut out: Vec<GradedCell> = nearest
        .into_iter()
        .filter(|(tile, _)| !skip(*tile))
        .filter_map(|(tile, (d, bed))| {
            let h = ground(tile)?;
            let formation = d <= profile.half_formation_m;
            let target = if formation {
                bed
            } else {
                let s = d - profile.half_formation_m;
                let cut_face = bed + s / CUT_SLOPE_RUN;
                let toe = bed - s / FILL_SLOPE_RUN;
                if h > cut_face {
                    cut_face
                } else if h < toe {
                    toe
                } else {
                    return None; // between the faces: natural ground stays
                }
            };
            let delta_m = (target - h).clamp(-profile.max_cut_m, profile.max_cut_m);
            (delta_m.abs() >= MIN_GRADE_M).then_some(GradedCell { tile, delta_m, formation })
        })
        .collect();
    out.sort_by_key(|c| (c.tile.y, c.tile.x));
    out
}

/// Earthworks volume (m³) of graded cells: (cut, fill), |Δh| × tile area.
#[must_use]
pub fn grading_volume_m3(cells: &[GradedCell]) -> (f32, f32) {
    let area = TILE_M * TILE_M;
    cells.iter().fold((0.0, 0.0), |(cut, fill), c| {
        if c.delta_m < 0.0 {
            (cut - c.delta_m * area, fill)
        } else {
            (cut, fill + c.delta_m * area)
        }
    })
}

/// Grades each new line built to order once (needs live terrain heights).
pub fn grade_new_corridors_system(
    network: Res<CorridorNetwork>,
    bridges: Res<BridgeBook>,
    water: WaterTileProbe,
    params: Option<Res<WorldGenParams>>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    mut queue: ResMut<GroundDeformQueue>,
    mut stats: ResMut<CorridorGradingStats>,
    mut graded: Local<HashSet<u32>>,
) {
    if !network.is_changed() && !bridges.is_changed() {
        return;
    }
    let (Some(params), Some(dense)) = (params, dense) else {
        return;
    };
    if dense.elevation.is_empty() {
        return;
    }
    graded.retain(|id| network.segment(*id).is_some());
    let range = params.elevation_range_m;
    let (w, h) = (dense.width as i32, dense.height as i32);
    let ground = |t: IVec2| {
        (t.x >= 0 && t.y >= 0 && t.x < w && t.y < h).then(|| dense.elevation[(t.y * w + t.x) as usize] * range)
    };
    let fresh: Vec<&super::corridor_network::CorridorSegment> =
        network.segments.iter().filter(|s| s.charged && !graded.contains(&s.id)).collect();
    for seg in fresh {
        graded.insert(seg.id);
        let nodes: Vec<Vec2> = seg.nodes.iter().map(|t| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)).collect();
        let spans: Vec<(Vec2, Vec2)> =
            bridges.bridges.iter().filter(|b| b.segment_id == seg.id).map(|b| (b.a, b.b)).collect();
        let on_bridge = |t: IVec2| {
            let p = t.as_vec2() + Vec2::splat(0.5);
            spans.iter().any(|(a, b)| {
                let d = *b - *a;
                let s = ((p - *a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (*a + d * s).distance(p) < 1.0
            })
        };
        // Channel depth, not live depth: a riverbed that is shallow or not yet reached when the
        // line is built must not be filled up to the road bed (it dams the river later on).
        let skip = |t: IVec2| water.channel_depth_m(t) > WET_M || on_bridge(t);
        let cells = grade_corridor(&nodes, GradeProfile::for_kind(&seg.kind), &ground, &skip);
        if !cells.is_empty() {
            bevy::log::debug!(target: "construction::grading", segment = seg.id, tiles = cells.len(), "line graded");
            stats.segments_graded = stats.segments_graded.saturating_add(1);
            let (cut_m3, fill_m3) = grading_volume_m3(&cells);
            stats.cut_m3 += cut_m3;
            stats.fill_m3 += fill_m3;
            for c in &cells {
                if c.delta_m < 0.0 {
                    stats.tiles_cut = stats.tiles_cut.saturating_add(1);
                } else {
                    stats.tiles_fill = stats.tiles_fill.saturating_add(1);
                }
                if c.formation {
                    stats.formation_tiles = stats.formation_tiles.saturating_add(1);
                } else {
                    stats.slope_tiles = stats.slope_tiles.saturating_add(1);
                }
            }
            let cells = cells.into_iter().map(|c| (c.tile, c.delta_m)).collect();
            queue.push(GroundDeformOp::Corridor { cells });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::RoadTier;

    /// A two-lane paved road: 8 m carriageway + 1.5 m shoulders = 5.5 m half formation.
    const PAVED: GradeProfile = GradeProfile { half_formation_m: 5.5, max_cut_m: 12.0 };

    /// Straight line along tile row z = 10 from x = 0 to x = 20.
    fn line() -> [Vec2; 2] {
        [Vec2::new(0.5, 10.5), Vec2::new(20.5, 10.5)]
    }

    fn at(cells: &[GradedCell], x: i32, z: i32) -> Option<GradedCell> {
        cells.iter().copied().find(|c| c.tile == IVec2::new(x, z))
    }

    /// A node out in a lake must not drag the bed down to the lake floor: the bank it leaves was
    /// cut below the water and flooded, road and trucks with it.
    #[test]
    fn the_approach_to_a_crossing_is_not_cut_towards_the_lake_bed() {
        let ground = |t: IVec2| Some(if t.x <= 10 { 97.0 } else { 100.0 });
        let skip = |t: IVec2| t.x <= 10;
        for nodes in [line(), [line()[1], line()[0]]] {
            let cells = grade_corridor(&nodes, PAVED, &ground, &skip);
            assert!(cells.is_empty(), "flat bank stays as it is: {cells:?}");
        }
    }

    #[test]
    fn a_bump_is_cut_a_dip_is_filled_water_is_left_alone() {
        // Flat at 100 m with a 3 m bump at x = 5 and a 2 m dip at x = 8; water at x = 10.
        let ground = |t: IVec2| {
            Some(match t.x {
                5 => 103.0,
                8 => 98.0,
                _ => 100.0,
            })
        };
        let skip = |t: IVec2| t.x == 10;
        let cells = grade_corridor(&line(), PAVED, &ground, &skip);
        assert_eq!(at(&cells, 5, 10).map(|c| c.delta_m), Some(-3.0), "cut the bump");
        assert_eq!(at(&cells, 8, 10).map(|c| c.delta_m), Some(2.0), "fill the dip");
        assert!(at(&cells, 10, 10).is_none() && at(&cells, 10, 9).is_none(), "water is bridged, not filled");
        assert!(at(&cells, 3, 10).is_none(), "already on the bed");
    }

    #[test]
    fn grading_stops_at_the_modes_cut_limit() {
        let ground = |t: IVec2| Some(if t.x == 4 { 130.0 } else { 100.0 });
        let profile = GradeProfile { max_cut_m: 8.0, ..PAVED };
        let cells = grade_corridor(&line(), profile, &ground, &|_| false);
        assert_eq!(at(&cells, 4, 10).map(|c| c.delta_m), Some(-8.0));
        assert!(cells.iter().all(|c| c.delta_m.abs() <= 8.0 + 1e-4));
    }

    /// A 6 m ridge (x 5..=15, every row) across the line: the formation row is cut to the bed,
    /// the rows either side are cut back on a 1V:1.5H face, and the face daylights before the
    /// next row out. Old grading cut only the centre row (11 tiles × 6 m).
    #[test]
    fn cutting_grades_the_full_width_with_side_slopes_back_to_natural_ground() {
        let ground = |t: IVec2| Some(if (5..=15).contains(&t.x) { 106.0 } else { 100.0 });
        let cells = grade_corridor(&line(), PAVED, &ground, &|_| false);
        // Formation row: down to the 100 m bed.
        for x in 5..=15 {
            let c = at(&cells, x, 10).expect("formation tile");
            assert!(c.formation && (c.delta_m + 6.0).abs() < 1e-4, "{c:?}");
        }
        // Rows 9 and 11: tile edge 8 m out = 2.5 m past the formation edge → face at
        // 100 + 2.5 / 1.5 = 101.67 m, so 4.33 m of cut.
        let face = 100.0 + (8.0 - PAVED.half_formation_m) / CUT_SLOPE_RUN;
        for z in [9, 11] {
            for x in 5..=15 {
                let c = at(&cells, x, z).expect("slope tile");
                assert!(!c.formation, "{c:?}");
                assert!((106.0 + c.delta_m - face).abs() < 1e-3, "{c:?}");
                // Slope: rise over run from the formation edge is the cut slope, never steeper.
                let rise = 106.0 + c.delta_m - 100.0;
                assert!(rise / (8.0 - PAVED.half_formation_m) <= 1.0 / CUT_SLOPE_RUN + 1e-4);
            }
        }
        // Rows 8 and 12 (24 m out): the face is above the ridge there, natural ground stays.
        assert!(cells.iter().all(|c| (9..=11).contains(&c.tile.y)), "slope daylights by row 8/12");
        assert!(cells.iter().all(|c| (5..=15).contains(&c.tile.x)), "flat ground untouched");
        // Volume: (11 × 6 m + 22 × 4.33 m) × 256 m² per tile.
        let (cut, fill) = grading_volume_m3(&cells);
        let want = (11.0 * 6.0 + 22.0 * (106.0 - face)) * TILE_M * TILE_M;
        assert!((cut - want).abs() < 1.0, "cut {cut} m³, want {want}");
        assert_eq!(fill, 0.0);
        let centre_strip = 11.0 * 6.0 * TILE_M * TILE_M;
        assert!(cut > 2.0 * centre_strip, "full width moves more than the old centre strip");
    }

    /// A 5 m hollow: the formation row is filled to the bed and the rows either side carry a
    /// 1V:2H embankment down to the hollow floor.
    #[test]
    fn filling_builds_an_embankment_with_side_slopes() {
        let ground = |t: IVec2| Some(if (5..=15).contains(&t.x) { 95.0 } else { 100.0 });
        let cells = grade_corridor(&line(), PAVED, &ground, &|_| false);
        let toe = 100.0 - (8.0 - PAVED.half_formation_m) / FILL_SLOPE_RUN;
        assert!((at(&cells, 10, 10).unwrap().delta_m - 5.0).abs() < 1e-4);
        assert!((95.0 + at(&cells, 10, 9).unwrap().delta_m - toe).abs() < 1e-3);
        assert!((95.0 + at(&cells, 10, 11).unwrap().delta_m - toe).abs() < 1e-3);
        assert!(at(&cells, 10, 8).is_none() && at(&cells, 10, 12).is_none());
        let (cut, fill) = grading_volume_m3(&cells);
        let want = (11.0 * 5.0 + 22.0 * (toe - 95.0)) * TILE_M * TILE_M;
        assert_eq!(cut, 0.0);
        assert!((fill - want).abs() < 1.0, "fill {fill} m³, want {want}");
    }

    #[test]
    fn a_wide_road_flattens_more_rows_than_a_lane() {
        let wide = GradeProfile::for_kind(&CorridorKind::Road { tier: RoadTier::Motorway, lanes: 4 });
        let lane = GradeProfile::for_kind(&CorridorKind::Road { tier: RoadTier::Dirt, lanes: 1 });
        assert!(wide.half_formation_m > TILE_M * 0.5, "{wide:?}");
        assert!(lane.half_formation_m < TILE_M * 0.5, "{lane:?}");
        let ground = |t: IVec2| Some(if (5..=15).contains(&t.x) { 103.0 } else { 100.0 });
        let rows = |p: GradeProfile| {
            let cells = grade_corridor(&line(), p, &ground, &|_| false);
            let mut r: Vec<i32> = cells.iter().filter(|c| c.formation).map(|c| c.tile.y).collect();
            r.sort_unstable();
            r.dedup();
            r
        };
        assert_eq!(rows(wide), vec![9, 10, 11]);
        assert_eq!(rows(lane), vec![10]);
    }
}
