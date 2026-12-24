//! Leads the loose upper end of every river on to the nearest lake or river, so a river comes from
//! somewhere instead of beginning in the middle of a forest.
//!
//! Water decides the direction. A higher lake or river feeds the loose end. A lower one is fed from it, so
//! the two rivers share a spring. Where both are level the spring lies halfway.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use bevy::prelude::Vec2;

use super::water_class::{WaterClass, WorldWaterGrid};

/// Longest link (tiles, more where it climbs or runs beside a river).
const REACH: f32 = 160.0;
const MIN_TILES: usize = 4;
/// A link falls at least and at most this much (m per tile).
const LEAST_FALL_M: f32 = 0.02;
const MOST_FALL_M: f32 = 1.0;
/// Deepest cut (m) from the ground to the bed of a link.
const DEEPEST_CUT_M: f32 = 55.0;
/// Tiles kept free on both sides of a link.
const LINK_ROOM: i32 = 5;
/// A link goes on the way the river came, and turns back no further than this (tiles).
const BACK_TILES: f32 = 2.0;
/// River tiles that give the way it came.
const COURSE_TILES: usize = 12;
/// A link out of higher water starts over a sill this high (m), so it takes little from the river or lake
/// there instead of becoming its main way out.
const SILL_M: f32 = 0.8;
/// Extra cost of a tile this close to a river or a lake.
const BESIDE_TILES: i32 = 3;
const BESIDE_COST: f32 = 1.5;
/// Some ground is this much harder to cut (tiles of cost), in patches this wide (tiles), so a link winds
/// around it instead of running straight over even land.
const WANDER_COST: f32 = 2.0;
const WANDER_TILES: f32 = 9.0;

/// How hard the ground is to cut at `(x, y)`, 0 to 1, changing smoothly.
fn hardness(x: i32, y: i32) -> f32 {
    let (fx, fy) = (x as f32 / WANDER_TILES, y as f32 / WANDER_TILES);
    let corner = |cx: f32, cy: f32| {
        let key = (cx as u64) << 32 | cy as u64;
        (crate::ai::faction::rng::mix64(key ^ 0x51AB_0C3D) >> 40) as f32 / (1u64 << 24) as f32
    };
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (x0, y0, tx, ty) = (fx.floor(), fy.floor(), smooth(fx.fract()), smooth(fy.fract()));
    let row = |cy: f32| corner(x0, cy) * (1.0 - tx) + corner(x0 + 1.0, cy) * tx;
    row(y0) * (1.0 - ty) + row(y0 + 1.0) * ty
}

/// The rivers as laid so far.
pub(super) struct Rivers<'a> {
    pub centre: &'a [bool],
    pub downstream: &'a [Option<usize>],
    /// Bed (m) of each centreline tile, and of a lake tile the bed at which the lake flows out.
    pub bed: &'a [f32],
    /// Which lake each tile belongs to.
    pub lake: &'a [Option<usize>],
    pub ground_m: &'a [f32],
}

/// A new stretch of river, downstream order, with the bed (m) of each tile.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Link {
    pub tiles: Vec<usize>,
    pub bed: Vec<f32>,
}

/// Links for the loose ends `heads`, the ones with most water first.
pub(super) fn link_heads(rivers: &Rivers, heads: &[usize], grid: &WorldWaterGrid) -> Vec<Link> {
    let (w, h) = (grid.width as i32, grid.height as i32);
    let mut beside = vec![false; rivers.centre.len()];
    for i in (0..rivers.centre.len()).filter(|&i| rivers.centre[i] || rivers.lake[i].is_some()) {
        let (x, y) = (i as i32 % w, i as i32 / w);
        for ny in (y - BESIDE_TILES).max(0)..=(y + BESIDE_TILES).min(h - 1) {
            for nx in (x - BESIDE_TILES).max(0)..=(x + BESIDE_TILES).min(w - 1) {
                beside[(ny * w + nx) as usize] = true;
            }
        }
    }
    let mut taken = vec![false; rivers.centre.len()];
    let mut linked = vec![false; rivers.centre.len()];
    let mut out = Vec::new();
    for &head in heads {
        if linked[head] {
            continue;
        }
        let Some((way, links)) = nearest_water(rivers, head, grid, &beside, &taken) else { continue };
        // Room for the channel, so that no other link crosses it and takes its water.
        for &i in &way {
            let (x, y) = (i as i32 % w, i as i32 / w);
            for ny in (y - LINK_ROOM).max(0)..=(y + LINK_ROOM).min(h - 1) {
                for nx in (x - LINK_ROOM).max(0)..=(x + LINK_ROOM).min(w - 1) {
                    taken[(ny * w + nx) as usize] = true;
                }
            }
        }
        linked[way[way.len() - 1]] = true;
        out.extend(links);
    }
    out
}

/// The cheapest way from `head` to other water that a river can run along, and the links that make it.
fn nearest_water(
    rivers: &Rivers,
    head: usize,
    grid: &WorldWaterGrid,
    beside: &[bool],
    taken: &[bool],
) -> Option<(Vec<usize>, Vec<Link>)> {
    let (w, h) = (grid.width as i32, grid.height as i32);
    // Everything this river runs into: a link to it would make a ring.
    let course: Vec<usize> =
        std::iter::successors(Some(head), |&i| rivers.downstream[i]).collect();
    let end = *course.iter().take_while(|&&i| rivers.centre[i]).last()?;
    let below: Vec<usize> = course.iter().filter_map(|&i| rivers.lake[i]).collect();
    let at = |i: usize| Vec2::new((i as i32 % w) as f32, (i as i32 / w) as f32);
    let ahead = (at(head) - at(course[COURSE_TILES.min(course.len() - 1)])).normalize_or_zero();
    let mut system: HashMap<usize, bool> = HashMap::new();
    let mut own = |i: usize| {
        *system.entry(i).or_insert_with(|| {
            let last = std::iter::successors(Some(i), |&j| {
                rivers.downstream[j].filter(|&d| rivers.centre[d])
            });
            last.last() == Some(end)
        })
    };

    // Costs are in hundredths of a tile.
    let mut best: HashMap<usize, (u32, usize)> = HashMap::from([(head, (0, head))]);
    let mut heap = BinaryHeap::from([Reverse((0u32, head))]);
    while let Some(Reverse((cost, i))) = heap.pop() {
        if best[&i].0 < cost {
            continue;
        }
        if i != head && (rivers.centre[i] || rivers.lake[i].is_some()) {
            let back = |&j: &usize| Some(best[&j].1).filter(|&p| p != j);
            let mut way: Vec<usize> = std::iter::successors(Some(i), back).collect();
            way.reverse();
            if let Some(links) = grade(rivers, &way) {
                return Some((way, links));
            }
            continue;
        }
        let (x, y) = (i as i32 % w, i as i32 / w);
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            let (nx, ny) = (x + dx, y + dy);
            if (dx, dy) == (0, 0) || nx < 1 || ny < 1 || nx >= w - 1 || ny >= h - 1 {
                continue;
            }
            let j = (ny * w + nx) as usize;
            let wrong_water = match rivers.lake[j] {
                // A lake is entered over a tile side, where water can cross.
                Some(lake) => below.contains(&lake) || (dx != 0 && dy != 0),
                None => grid.classes[j] == WaterClass::Ocean || (rivers.centre[j] && own(j)),
            };
            let back = (at(j) - at(head)).dot(ahead) < -BACK_TILES;
            // A diagonal step may not slip between the tiles of a river.
            let between = [(ny * w + x) as usize, (y * w + nx) as usize];
            let crosses = dx != 0
                && dy != 0
                && between.iter().any(|&k| rivers.centre[k] && k != head)
                && !rivers.centre[j];
            if wrong_water || taken[j] || back || crosses {
                continue;
            }
            let climb = (rivers.ground_m[j] - rivers.ground_m[i]).abs() * 0.15;
            let near_river = if beside[j] { BESIDE_COST } else { 0.0 };
            let step = ((dx * dx + dy * dy) as f32).sqrt() * (1.0 + WANDER_COST * hardness(nx, ny)) + climb + near_river;
            let next = cost + (step * 100.0) as u32;
            if next as f32 <= REACH * 100.0 && best.get(&j).is_none_or(|b| next < b.0) {
                best.insert(j, (next, i));
                heap.push(Reverse((next, j)));
            }
        }
    }
    None
}

/// Beds along `way`, which runs from a loose end to other water. `None` where no river could run.
fn grade(rivers: &Rivers, way: &[usize]) -> Option<Vec<Link>> {
    let last = way.len() - 1;
    let (from_m, to_m) = (rivers.bed[way[0]], rivers.bed[way[last]]);
    if way.len() < MIN_TILES || !from_m.is_finite() || !to_m.is_finite() {
        return None;
    }
    let fall = (from_m - to_m).abs();
    if fall > MOST_FALL_M * last as f32 {
        return None;
    }
    let sill = if to_m > from_m && fall >= LEAST_FALL_M * last as f32 { SILL_M } else { 0.0 };
    let to_m = to_m + sill;
    let bed: Vec<f32> = if fall >= LEAST_FALL_M * last as f32 {
        (0..=last).map(|k| from_m + (to_m - from_m) * k as f32 / last as f32).collect()
    } else {
        // Level: a low divide halfway, from which water runs both ways.
        let top = from_m.max(to_m) + LEAST_FALL_M * last as f32;
        let middle = last / 2;
        let side = |end: f32, k: usize, tiles: usize| end + (top - end) * k as f32 / tiles as f32;
        let bed = |k: usize| {
            if k <= middle { side(from_m, k, middle) } else { side(to_m, last - k, last - middle) }
        };
        (0..=last).map(bed).collect()
    };
    if way.iter().zip(&bed).any(|(&i, b)| rivers.ground_m[i] - b > DEEPEST_CUT_M) {
        return None;
    }
    let highest = (0..=last).max_by(|&a, &b| bed[a].total_cmp(&bed[b]))?;
    // Downstream order. A link that leaves a lake starts on the first tile of land.
    let up = |range: std::ops::RangeInclusive<usize>| Link {
        tiles: range.clone().rev().filter(|&k| k != last || rivers.lake[way[k]].is_none()).map(|k| way[k]).collect(),
        bed: range.rev().filter(|&k| k != last || rivers.lake[way[k]].is_none()).map(|k| bed[k]).collect(),
    };
    let down = Link { tiles: way[highest..].to_vec(), bed: bed[highest..].to_vec() };
    let links = [up(0..=highest), down];
    Some(links.into_iter().filter(|l| l.tiles.len() > 1).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 60;

    /// A lake at x 5..10 and a river that begins at (30, 20) and runs east.
    fn links(lake_bed_m: f32, hill_m: f32) -> Vec<Link> {
        links_from(lake_bed_m, hill_m, false)
    }

    /// The same with the river running west instead, past the lake's south side.
    fn links_from(lake_bed_m: f32, hill_m: f32, west: bool) -> Vec<Link> {
        let n = W * W;
        let at = |i: usize| (i % W, i / W);
        let is_lake = |i: usize| (5..10).contains(&at(i).0) && (15..25).contains(&at(i).1);
        let centre: Vec<bool> = (0..n).map(|i| if west { at(i).1 == 30 && at(i).0 <= 30 } else { at(i).1 == 20 && at(i).0 >= 30 }).collect();
        let downstream: Vec<Option<usize>> =
            (0..n).map(|i| match (centre[i], west) {
                (true, true) => i.checked_sub(1).filter(|_| at(i).0 > 0),
                (true, false) => Some(i + 1).filter(|_| at(i).0 + 1 < W),
                _ => None,
            }).collect();
        let bed: Vec<f32> = (0..n)
            .map(|i| match (is_lake(i), centre[i]) {
                (true, _) => lake_bed_m,
                (_, true) => 100.0 - (at(i).0 as f32 - 30.0).abs() * 0.1,
                _ => f32::INFINITY,
            })
            .collect();
        let lake: Vec<Option<usize>> = (0..n).map(|i| is_lake(i).then_some(0)).collect();
        let ground_m: Vec<f32> =
            (0..n).map(|i| if (15..20).contains(&at(i).0) { 105.0 + hill_m } else { 105.0 }).collect();
        let classes = (0..n).map(|i| if is_lake(i) { WaterClass::Lake } else { WaterClass::Dry });
        let grid = WorldWaterGrid { width: 60, height: 60, classes: classes.collect(), stamp: 1 };
        let rivers = Rivers {
            centre: &centre,
            downstream: &downstream,
            bed: &bed,
            lake: &lake,
            ground_m: &ground_m,
        };
        link_heads(&rivers, &[if west { 30 * W + 30 } else { 20 * W + 30 }], &grid)
    }

    fn falls(link: &Link) -> bool {
        link.tiles.len() == link.bed.len() && link.bed.windows(2).all(|b| b[1] < b[0])
    }

    #[test]
    fn a_higher_lake_feeds_the_loose_end() {
        let links = links(103.0, 0.0);
        assert_eq!(links.len(), 1);
        assert!(falls(&links[0]));
        assert_eq!(links[0].tiles.last(), Some(&(20 * W + 30)));
        assert_eq!(links[0].tiles[0] % W, 10, "starts beside the lake");
    }

    #[test]
    fn a_lower_lake_is_fed_from_the_loose_end() {
        let links = links(97.0, 0.0);
        assert_eq!(links.len(), 1);
        assert!(falls(&links[0]));
        assert_eq!(links[0].tiles[0], 20 * W + 30);
        assert_eq!(links[0].tiles.last().unwrap() % W, 9, "ends in the lake");
    }

    #[test]
    fn level_water_gets_a_spring_halfway() {
        let links = links(100.0, 0.0);
        assert_eq!(links.len(), 2);
        assert!(links.iter().all(falls));
        assert_eq!(links[0].tiles[0], links[1].tiles[0], "both run from the same spring");
    }

    #[test]
    fn a_river_is_not_led_through_a_mountain() {
        assert!(links(103.0, 300.0).is_empty());
    }

    /// Two rivers led to the same lake keep clear of each other.
    #[test]
    fn links_never_cross() {
        let n = W * W;
        let at = |i: usize| (i % W, i / W);
        // One begins at (18, 14) and one at (18, 38); both run east. The lake lies to the west.
        let heads = [14 * W + 18, 38 * W + 18];
        let centre: Vec<bool> =
            (0..n).map(|i| at(i).0 >= 18 && (at(i).1 == 14 || at(i).1 == 38)).collect();
        let downstream: Vec<Option<usize>> =
            (0..n).map(|i| Some(i + 1).filter(|_| centre[i] && at(i).0 + 1 < W)).collect();
        let is_lake = |i: usize| (5..10).contains(&at(i).0) && (22..30).contains(&at(i).1);
        let lake: Vec<Option<usize>> = (0..n).map(|i| is_lake(i).then_some(0)).collect();
        let bed: Vec<f32> = (0..n)
            .map(|i| if is_lake(i) { 103.0 } else if centre[i] { 100.0 } else { f32::INFINITY })
            .collect();
        let classes = (0..n).map(|i| if is_lake(i) { WaterClass::Lake } else { WaterClass::Dry });
        let grid = WorldWaterGrid { width: 60, height: 60, classes: classes.collect(), stamp: 1 };
        let ground_m = vec![105.0; n];
        let rivers = Rivers {
            centre: &centre,
            downstream: &downstream,
            bed: &bed,
            lake: &lake,
            ground_m: &ground_m,
        };
        let links = link_heads(&rivers, &heads, &grid);
        assert_eq!(links.len(), 2);
        let near = |a: usize, b: usize| at(a).0.abs_diff(at(b).0).max(at(a).1.abs_diff(at(b).1));
        assert!(links[0].tiles.iter().all(|&a| links[1].tiles.iter().all(|&b| near(a, b) > 5)));
    }

    #[test]
    fn a_link_does_not_turn_back_beside_its_river() {
        assert!(links_from(103.0, 0.0, true).is_empty());
    }
}
