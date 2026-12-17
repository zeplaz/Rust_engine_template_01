//! 3D road and rail cross-sections for the PixelWorld path layer (audit 12-06).
//!
//! Reads the committed path requests only (sole writer: `construction::visual_authority`) and
//! turns each into flat triangles that `layers::drape` lays on the ground:
//!
//! - roads: the tier's bands from [`road_cross_section`] (carriageway, shoulders, kerbs, edge /
//!   centre / lane lines, motorway median and barrier), vertex coloured from the stretch's state
//!   colour, so flooded / blocked / congested / damaged / muddy tints stay;
//! - corners: two stretches meeting at a tile are mitred, so a bend has no wedge gap;
//! - junctions: a pad on every road node shared by three stretches or more (or a hairpin), the
//!   same node tiles the 2D map's junction tiles sit on, so a crossing reads as one paved area;
//! - rail: a raised ballast bed with sloped sides, sleepers and two rails above it.
//!
//! Layers sit a little apart in height (surface < markings < junction pad; ballast < sleepers <
//! rails) so coplanar strips never z-fight. One mesh, one shared material, no per-road state.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::construction::road_look::{
    road_band_color, road_cross_section, RoadBand, RoadProfile, RAIL_BALLAST_BOTTOM_M, RAIL_BALLAST_HEIGHT_M,
    RAIL_BALLAST_TOP_M, RAIL_HALF_GAUGE_M, RAIL_HEAD_M, RAIL_SLEEPER_ALONG_M, RAIL_SLEEPER_COLOR, RAIL_SLEEPER_EVERY_M,
    RAIL_SLEEPER_HALF_M, RAIL_STEEL_COLOR,
};
use crate::construction::{PathLineRequest, VisualPathKind};
use crate::gui::UiRgba;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Metres to tile units (the path layer's XY unit; display height uses the same unit).
const M: f32 = 1.0 / TILE_METRES_GAMEPLAY;
/// Heights over the draped road surface (display units = tiles; 0.004 ≈ 6 cm).
const LIFT_MARKING: f32 = 0.004;
const LIFT_PAD: f32 = 0.008;
const LIFT_SLEEPER: f32 = RAIL_BALLAST_HEIGHT_M * M + 0.002;
const LIFT_RAIL: f32 = RAIL_BALLAST_HEIGHT_M * M + 0.006;
/// Mitre only up to this turn (cos of the angle between the two outgoing directions); sharper
/// bends get a pad, a mitre there would spike out.
const HAIRPIN_COS: f32 = 0.5;
/// Two stretches leaving a node this close to the same way are one line drawn twice.
const DUPLICATE_COS: f32 = 0.999;

/// Flat triangles in tactical XY; `z = 1 + lift / 4` is how `drape` reads a height over the
/// surface (`(z - 1) · 4`).
#[derive(Default)]
pub(crate) struct FlatTris {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl FlatTris {
    fn quad(&mut self, p: [Vec2; 4], lift: [f32; 4], col: [f32; 4]) {
        let base = self.positions.len() as u32;
        for (v, l) in p.into_iter().zip(lift) {
            self.positions.push([v.x, v.y, 1.0 + l * 0.25]);
            self.colors.push(col);
        }
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn disc(&mut self, c: Vec2, r: f32, lift: f32, col: [f32; 4]) {
        const N: u32 = 12;
        let base = self.positions.len() as u32;
        self.positions.push([c.x, c.y, 1.0 + lift * 0.25]);
        self.colors.push(col);
        for k in 0..N {
            let a = k as f32 / N as f32 * std::f32::consts::TAU;
            self.positions.push([c.x + r * a.cos(), c.y + r * a.sin(), 1.0 + lift * 0.25]);
            self.colors.push(col);
        }
        for k in 0..N {
            self.indices.extend([base, base + 1 + k, base + 1 + (k + 1) % N]);
        }
    }
}

fn rgba(c: UiRgba) -> [f32; 4] {
    let l = LinearRgba::from(Color::srgba_u8(c.r, c.g, c.b, c.a));
    [l.red, l.green, l.blue, l.alpha.max(0.85)]
}

/// Half width (tiles) a path draws at in 3D: a committed road its tier's full cross-section, a
/// committed rail its ballast bed, anything else (previews, detail lines) the old ribbon width.
#[must_use]
pub(crate) fn drawn_half_width(p: &PathLineRequest) -> f32 {
    match (p.committed, p.look.road, p.kind) {
        (true, Some(_), _) => p.width * M * 0.5,
        (true, None, VisualPathKind::Rail) if !p.look.overlay => RAIL_BALLAST_BOTTOM_M * M,
        _ => crate::render::world_map_network_mesh::world_ribbon_width(p.width) * 0.5,
    }
}

/// Base line the 3D view draws as a cross-section (overlay detail lines are part of it).
fn sectioned(p: &PathLineRequest) -> bool {
    p.committed && !p.look.overlay && (p.look.road.is_some() || matches!(p.kind, VisualPathKind::Rail))
}

/// A detail line the 3D cross-section already draws (rails, sleepers, median): skipped in 3D.
#[must_use]
pub(crate) fn drawn_by_section(p: &PathLineRequest) -> bool {
    p.committed && p.look.overlay
}

/// How a stretch's end meets its node: the point at sideways offset `o` (tiles, + = left of
/// start → end) is `node + m · o`. A butt end has `m` = the stretch's left normal; a mitre end
/// the scaled bisector of both stretches' normals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EndJoin(pub Vec2);

/// A junction pad: centre, radius (tiles), colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pad {
    pub at: Vec2,
    pub r: f32,
    pub color: [f32; 4],
}

/// Joins for every sectioned path (indexed like `paths`) and the junction pads.
pub(crate) struct Joins {
    pub ends: Vec<Option<(EndJoin, EndJoin)>>,
    pub pads: Vec<Pad>,
}

fn node_key(p: Vec2) -> (i32, i32) {
    ((p.x * 4.0).round() as i32, (p.y * 4.0).round() as i32)
}

fn left(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x).normalize_or_zero()
}

/// Work out mitres and pads. Roads and rails are separate networks (a level crossing does not
/// mitre a road into a rail); nodes are the stretches' end tiles.
#[must_use]
pub(crate) fn joins(paths: &[PathLineRequest], xy: impl Fn(Vec3) -> Vec2) -> Joins {
    let ends2: Vec<Option<(Vec2, Vec2)>> =
        paths.iter().map(|p| sectioned(p).then(|| (xy(p.start), xy(p.end))).filter(|(a, b)| (*b - *a).length_squared() > 1e-6)).collect();
    let mut ends: Vec<Option<(EndJoin, EndJoin)>> =
        ends2.iter().map(|e| e.map(|(a, b)| (EndJoin(left(b - a)), EndJoin(left(b - a))))).collect();
    let mut nodes: HashMap<(bool, (i32, i32)), Vec<(usize, bool)>> = HashMap::default();
    for (i, e) in ends2.iter().enumerate() {
        let Some((a, b)) = e else { continue };
        let rail = matches!(paths[i].kind, VisualPathKind::Rail);
        nodes.entry((rail, node_key(*a))).or_default().push((i, false));
        nodes.entry((rail, node_key(*b))).or_default().push((i, true));
    }
    let mut pads = Vec::new();
    // Direction out of the node along stretch `i`.
    let out_dir = |i: usize, at_end: bool| {
        let (a, b) = ends2[i].unwrap_or_default();
        if at_end { (a - b).normalize_or_zero() } else { (b - a).normalize_or_zero() }
    };
    let index = tile_index(&ends2);
    let mut keys: Vec<_> = nodes.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let inc = &nodes[&key];
        let (a, b) = ends2[inc[0].0].unwrap_or_default();
        let at = if inc[0].1 { b } else { a };
        // A stretch of the same network passing the node mid-way: side roads meet it in a tee.
        let host = tee_host(paths, &ends2, &index, inc[0].0, at);
        if host.is_none() {
            if inc.len() == 1 {
                continue;
            }
            let c = out_dir(inc[0].0, inc[0].1).dot(out_dir(inc[1].0, inc[1].1));
            if inc.len() == 2 && c > DUPLICATE_COS {
                // The same stretch twice (both leave the same way): nothing to join.
                continue;
            }
            if inc.len() == 2 && c <= HAIRPIN_COS {
                let ((i1, e1), (i2, e2)) = (inc[0], inc[1]);
                // Through the node: stretch 1 comes in, stretch 2 goes out.
                let n_in = left(-out_dir(i1, e1));
                let n_out = left(out_dir(i2, e2));
                let bis = (n_in + n_out).normalize_or_zero();
                let m = bis / bis.dot(n_in).max(0.5);
                // A stretch running the other way through the node sees the mitre negated.
                let mut own = |i: usize, at_end: bool, same: bool| {
                    let j = EndJoin(if same { m } else { -m });
                    if let Some(e) = ends[i].as_mut() {
                        if at_end { e.1 = j } else { e.0 = j }
                    }
                };
                own(i1, e1, e1);
                own(i2, e2, !e2);
                continue;
            }
        }
        // Junction, tee or hairpin: a pad as wide as the widest stretch there, in the colour of the
        // best surface meeting there (a gravel driveway onto a paved road keeps the paved road's
        // colour through the junction, not a gravel disc on the tarmac).
        let (mut r, mut best, mut color) = (0.0_f32, -1_i32, [0.5, 0.5, 0.5, 1.0]);
        for i in inc.iter().map(|e| e.0).chain(host) {
            r = r.max(drawn_half_width(&paths[i]));
            let rank = paths[i].look.road.map_or(0, |prof| prof.tier as i32 + 1);
            if rank > best {
                best = rank;
                color = pad_color(&paths[i]);
            }
        }
        pads.push(Pad { at, r: r * 1.04, color });
    }
    Joins { ends, pads }
}

/// Stretches by the tiles they cross (sampled every half tile), for the tee lookup.
fn tile_index(ends2: &[Option<(Vec2, Vec2)>]) -> HashMap<(i32, i32), Vec<usize>> {
    let mut idx: HashMap<(i32, i32), Vec<usize>> = HashMap::default();
    for (j, e) in ends2.iter().enumerate() {
        let Some((a, b)) = *e else { continue };
        let steps = (a.distance(b) * 2.0).ceil().max(1.0) as usize;
        for k in 0..=steps {
            let p = a.lerp(b, k as f32 / steps as f32);
            let v = idx.entry((p.x.floor() as i32, p.y.floor() as i32)).or_default();
            if v.last() != Some(&j) {
                v.push(j);
            }
        }
    }
    idx
}

/// A sectioned stretch of the same network whose interior (not its ends) passes through `at`.
fn tee_host(paths: &[PathLineRequest], ends2: &[Option<(Vec2, Vec2)>], index: &HashMap<(i32, i32), Vec<usize>>, me: usize, at: Vec2) -> Option<usize> {
    let rail = matches!(paths[me].kind, VisualPathKind::Rail);
    let near = index.get(&(at.x.floor() as i32, at.y.floor() as i32))?;
    near.iter().copied().find_map(|j| {
        let (a, b) = ends2[j]?;
        if j == me || matches!(paths[j].kind, VisualPathKind::Rail) != rail {
            return None;
        }
        let d = b - a;
        let t = (at - a).dot(d) / d.length_squared();
        let off = (at - (a + d * t)).length();
        (t > 1e-3 && t < 1.0 - 1e-3 && off < 0.05).then_some(j)
    })
}

fn surface_color(p: &PathLineRequest) -> UiRgba {
    p.look.color.unwrap_or(UiRgba::from_rgba_unmultiplied(120, 120, 120, 235))
}

fn pad_color(p: &PathLineRequest) -> [f32; 4] {
    rgba(surface_color(p))
}

/// Offset point at sideways `o` from `node` with join `j`.
fn at(node: Vec2, j: EndJoin, o: f32) -> Vec2 {
    node + j.0 * o
}

/// Push the cross-section of a sectioned path over its part `s → e` (a sub-range of `a → b`; a
/// bridge deck cuts the middle out). Joins apply only at the path's own ends.
pub(crate) fn push_section(out: &mut FlatTris, p: &PathLineRequest, ab: (Vec2, Vec2), se: (Vec2, Vec2), joins: (EndJoin, EndJoin)) {
    let ((a, b), (s, e)) = (ab, se);
    let d = e - s;
    let len = d.length();
    if len < 1e-3 {
        return;
    }
    let n = EndJoin(left(b - a));
    let js = if s.distance_squared(a) < 1e-6 { joins.0 } else { n };
    let je = if e.distance_squared(b) < 1e-6 { joins.1 } else { n };
    match p.look.road {
        Some(prof) => push_road(out, p, prof, (s, e), (js, je), n.0),
        None => push_rail(out, surface_color(p), (s, e), (js, je), n.0),
    }
}

fn push_road(out: &mut FlatTris, p: &PathLineRequest, prof: RoadProfile, (s, e): (Vec2, Vec2), (js, je): (EndJoin, EndJoin), n: Vec2) {
    let surface = surface_color(p);
    let dir = (e - s).normalize();
    let len = s.distance(e);
    for RoadBand { lo_m, hi_m, kind, dash } in road_cross_section(prof.tier, prof.lanes) {
        let col = rgba(road_band_color(prof.tier, kind, surface));
        let lift = if kind.is_marking() { LIFT_MARKING } else { 0.0 };
        let (lo, hi) = (lo_m * M, hi_m * M);
        match dash {
            None => out.quad([at(s, js, lo), at(s, js, hi), at(e, je, hi), at(e, je, lo)], [lift; 4], col),
            Some((paint, period)) => {
                let (paint, period) = (paint * M, period * M);
                // Centre the dash pattern on the stretch so both ends look alike.
                let count = (len / period).floor().max(0.0) as usize;
                let start = (len - count as f32 * period + period - paint) * 0.5;
                let mut t = start;
                while t + paint <= len + 1e-4 {
                    let (p0, p1) = (s + dir * t, s + dir * (t + paint));
                    out.quad([p0 + n * lo, p0 + n * hi, p1 + n * hi, p1 + n * lo], [lift; 4], col);
                    t += period;
                }
            }
        }
    }
}

fn push_rail(out: &mut FlatTris, ballast: UiRgba, (s, e): (Vec2, Vec2), (js, je): (EndJoin, EndJoin), n: Vec2) {
    let (bot, top, h) = (RAIL_BALLAST_BOTTOM_M * M, RAIL_BALLAST_TOP_M * M, RAIL_BALLAST_HEIGHT_M * M);
    let bed = rgba(ballast);
    let shade = |v: u8| (f32::from(v) * 0.82) as u8;
    let slope = rgba(UiRgba { r: shade(ballast.r), g: shade(ballast.g), b: shade(ballast.b), ..ballast });
    // Bed: two sloped sides from the ground up to the top, the flat top between them.
    out.quad([at(s, js, -bot), at(s, js, -top), at(e, je, -top), at(e, je, -bot)], [0.0, h, h, 0.0], slope);
    out.quad([at(s, js, -top), at(s, js, top), at(e, je, top), at(e, je, -top)], [h; 4], bed);
    out.quad([at(s, js, top), at(s, js, bot), at(e, je, bot), at(e, je, top)], [h, 0.0, 0.0, h], slope);
    // Sleepers across the bed.
    let dir = (e - s).normalize();
    let len = s.distance(e);
    let (every, along, half) = (RAIL_SLEEPER_EVERY_M * M, RAIL_SLEEPER_ALONG_M * M * 0.5, RAIL_SLEEPER_HALF_M * M);
    let sleeper = rgba(RAIL_SLEEPER_COLOR);
    let count = (len / every).floor() as usize;
    let first = (len - count as f32 * every) * 0.5;
    for k in 0..=count {
        let c = s + dir * (first + k as f32 * every);
        let (c0, c1) = (c - dir * along, c + dir * along);
        out.quad([c0 - n * half, c0 + n * half, c1 + n * half, c1 - n * half], [LIFT_SLEEPER; 4], sleeper);
    }
    // Two rails, mitred like the bed.
    let steel = rgba(RAIL_STEEL_COLOR);
    let (g, w) = (RAIL_HALF_GAUGE_M * M, RAIL_HEAD_M * M * 0.5);
    for side in [-g, g] {
        out.quad([at(s, js, side - w), at(s, js, side + w), at(e, je, side + w), at(e, je, side - w)], [LIFT_RAIL; 4], steel);
    }
}

/// Junction pads over the stretches meeting there.
pub(crate) fn push_pads(out: &mut FlatTris, pads: &[Pad]) {
    for pad in pads {
        out.disc(pad.at, pad.r, LIFT_PAD, pad.color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::road_look::{road_stretch_lines, RoadState};
    use crate::infrastructure::RoadTier;
    use crate::strategic::BuildSiteTile;

    fn xy(v: Vec3) -> Vec2 {
        Vec2::new(v.x, v.z)
    }

    fn road(a: (u32, u32), b: (u32, u32)) -> PathLineRequest {
        road_stretch_lines(BuildSiteTile { x: a.0, z: a.1 }, BuildSiteTile { x: b.0, z: b.1 }, RoadTier::Paved, 2, RoadState::default())
            .remove(0)
    }

    fn draw_section(path: &PathLineRequest, range: (Vec2, Vec2), ends: (EndJoin, EndJoin)) -> FlatTris {
        let mut mesh = FlatTris::default();
        push_section(&mut mesh, path, (xy(path.start), xy(path.end)), range, ends);
        mesh
    }

    #[test]
    fn a_bend_is_mitred_so_both_outer_edges_meet() {
        let paths = vec![road((0, 0), (4, 0)), road((4, 0), (4, 4))];
        let j = joins(&paths, xy);
        assert!(j.pads.is_empty(), "two stretches mitre, no pad");
        let (_, end1) = j.ends[0].unwrap();
        let (start2, _) = j.ends[1].unwrap();
        let node = Vec2::new(4.5, 0.5);
        for o in [-0.3_f32, 0.3] {
            let p1 = at(node, end1, o);
            let p2 = at(node, start2, o);
            assert!(p1.distance(p2) < 1e-4, "offset {o}: {p1} vs {p2} (wedge gap)");
        }
    }

    #[test]
    fn a_stretch_drawn_the_other_way_still_mitres() {
        let paths = vec![road((0, 0), (4, 0)), road((4, 4), (4, 0))];
        let j = joins(&paths, xy);
        let (_, end1) = j.ends[0].unwrap();
        let (_, end2) = j.ends[1].unwrap();
        let node = Vec2::new(4.5, 0.5);
        // Left of stretch 1 is right of stretch 2 (it runs towards the node).
        assert!(at(node, end1, 0.3).distance(at(node, end2, -0.3)) < 1e-4);
    }

    #[test]
    fn solid_markings_and_shoulders_share_the_bend_seam() {
        let paths = [road((0, 0), (4, 0)), road((4, 0), (4, 4))];
        let joins = joins(&paths, xy);
        let [a, b] = std::array::from_fn(|i| {
            let path = &paths[i];
            draw_section(path, (xy(path.start), xy(path.end)), joins.ends[i].unwrap())
        });
        // The two-lane paved profile emits its solid bands before its dashed centre line.
        let bands = road_cross_section(RoadTier::Paved, 2);
        for (i, band) in bands.iter().take_while(|band| band.dash.is_none()).enumerate() {
            let base = 4 * i;
            assert_eq!(
                &a.positions[base + 2..base + 4],
                &[b.positions[base + 1], b.positions[base]],
                "{:?} seam",
                band.kind,
            );
        }
    }

    #[test]
    fn three_stretches_at_a_tile_make_one_pad_as_wide_as_the_widest() {
        let paths = vec![road((0, 0), (4, 0)), road((4, 0), (8, 0)), road((4, 0), (4, 4))];
        let j = joins(&paths, xy);
        assert_eq!(j.pads.len(), 1);
        assert!(j.pads[0].r >= drawn_half_width(&paths[0]));
        assert!(j.pads[0].at.distance(Vec2::new(4.5, 0.5)) < 1e-4);
    }

    #[test]
    fn a_road_ending_on_the_middle_of_another_gets_a_tee_pad_in_the_wider_road() {
        let side = road_stretch_lines(BuildSiteTile { x: 4, z: 0 }, BuildSiteTile { x: 4, z: 4 }, RoadTier::Dirt, 1, RoadState::default()).remove(0);
        let paths = vec![road((0, 4), (8, 4)), side];
        let j = joins(&paths, xy);
        assert_eq!(j.pads.len(), 1);
        assert!(j.pads[0].at.distance(Vec2::new(4.5, 4.5)) < 1e-4);
        assert_eq!(j.pads[0].color, pad_color(&paths[0]), "paved through road wins");
        let mut two_sides = paths.clone();
        two_sides.push(road_stretch_lines(BuildSiteTile { x: 4, z: 4 }, BuildSiteTile { x: 6, z: 8 }, RoadTier::Dirt, 1, RoadState::default()).remove(0));
        let j = joins(&two_sides, xy);
        assert_eq!(j.pads.len(), 1);
        assert_eq!(j.pads[0].color, pad_color(&paths[0]), "two side roads on one tile still take the through road");
        let twice = vec![road((0, 0), (4, 0)), road((0, 0), (4, 0))];
        assert!(joins(&twice, xy).pads.is_empty(), "a duplicate line is not a junction");
    }

    #[test]
    fn diagonal_tee_pad_covers_the_approach_across_its_full_width() {
        let paths = [road((0, 0), (8, 8)), road((2, 6), (4, 4))];
        let joins = joins(&paths, xy);
        assert_eq!(joins.pads.len(), 1);
        let approach = &paths[1];
        let (a, b) = (xy(approach.start), xy(approach.end));
        let arm_mesh = draw_section(approach, (a, b), joins.ends[1].unwrap());
        let mut pad_mesh = FlatTris::default();
        push_pads(&mut pad_mesh, &joins.pads);
        let vertices = &pad_mesh.positions;

        // Check the emitted polygon rather than its radius. At this angle the outermost
        // approach vertices meet the pad between two of the disc's perimeter vertices.
        let half_width = drawn_half_width(approach);
        for offset in [-half_width, half_width] {
            let point = b + left(b - a) * offset;
            assert!(arm_mesh.positions.contains(&[point.x, point.y, 1.0]));
            assert!(vertices[0][2] > 1.0);
            for (p, q) in vertices[1..].iter().zip(vertices[1..].iter().cycle().skip(1)) {
                let p = Vec2::new(p[0], p[1]);
                let q = Vec2::new(q[0], q[1]);
                assert!((q - p).perp_dot(point - p) >= 0.0, "pad misses approach edge at {point}");
            }
        }
    }

    #[test]
    fn bridge_cut_uses_a_square_seam_even_on_a_mitred_stretch() {
        let paths = [road((0, 0), (4, 0)), road((4, 0), (4, 4)), road((4, 4), (8, 4))];
        let joins = joins(&paths, xy);
        let ends = joins.ends[1].unwrap();
        let path = &paths[1];
        let (a, b) = (xy(path.start), xy(path.end));
        let normal = left(b - a);
        assert_ne!(ends.0, EndJoin(normal));
        assert_ne!(ends.1, EndJoin(normal));
        let entry = a.lerp(b, 0.4);
        let exit = a.lerp(b, 0.6);
        let before = draw_section(path, (a, entry), ends);
        let after = draw_section(path, (exit, b), ends);
        let half_width = drawn_half_width(path);

        for offset in [-half_width, half_width] {
            for (mesh, cut) in [(&before, entry), (&after, exit)] {
                let edge = cut + normal * offset;
                assert!(mesh.positions.contains(&[edge.x, edge.y, 1.0]), "missing road edge at {edge}");
            }
        }
    }

    #[test]
    fn rail_and_road_through_one_tile_do_not_mitre_into_each_other() {
        let rail = crate::construction::road_look::rail_stretch_lines(BuildSiteTile { x: 4, z: 0 }, BuildSiteTile { x: 4, z: 4 }, RoadState::default()).remove(0);
        let paths = vec![road((0, 0), (4, 0)), rail];
        let j = joins(&paths, xy);
        assert!(j.pads.is_empty());
        let (_, end) = j.ends[0].unwrap();
        assert!((end.0 - Vec2::Y).length() < 1e-5, "road end stays butt: {end:?}");
    }

    #[test]
    fn road_layers_stack_markings_over_surface_and_rails_over_the_bed() {
        let p = road((0, 0), (4, 0));
        let (a, b) = (xy(p.start), xy(p.end));
        let n = EndJoin(left(b - a));
        let mut out = FlatTris::default();
        push_section(&mut out, &p, (a, b), (a, b), (n, n));
        let lifts: Vec<f32> = out.positions.iter().map(|v| (v[2] - 1.0) * 4.0).collect();
        assert!(lifts.contains(&0.0) && lifts.iter().any(|l| (*l - LIFT_MARKING).abs() < 1e-6));
        let rail = crate::construction::road_look::rail_stretch_lines(BuildSiteTile { x: 0, z: 0 }, BuildSiteTile { x: 4, z: 0 }, RoadState::default()).remove(0);
        let mut out = FlatTris::default();
        push_section(&mut out, &rail, (a, b), (a, b), (n, n));
        let top = out.positions.iter().map(|v| (v[2] - 1.0) * 4.0).fold(0.0_f32, f32::max);
        assert!((top - LIFT_RAIL).abs() < 1e-6 && LIFT_RAIL > LIFT_SLEEPER && LIFT_SLEEPER > RAIL_BALLAST_HEIGHT_M * M);
    }

    #[test]
    fn detail_lines_are_left_to_the_section_and_previews_keep_their_ribbon() {
        let lines = road_stretch_lines(BuildSiteTile { x: 0, z: 0 }, BuildSiteTile { x: 4, z: 0 }, RoadTier::Motorway, 4, RoadState::default());
        assert!(!drawn_by_section(&lines[0]) && drawn_by_section(&lines[1]), "median overlay is in the section");
        let mut preview = lines[0].clone();
        preview.committed = false;
        preview.look = Default::default();
        assert!(!sectioned(&preview));
        assert!((drawn_half_width(&lines[0]) - lines[0].width * M * 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_committed_road_is_wider_on_the_map_than_the_flat_ribbon() {
        let lines = road_stretch_lines(
            BuildSiteTile { x: 0, z: 0 },
            BuildSiteTile { x: 4, z: 0 },
            RoadTier::Motorway,
            4,
            RoadState::default(),
        );
        let full = drawn_half_width(&lines[0]) * 2.0;
        let flat = crate::render::world_map_network_mesh::world_ribbon_width(lines[0].width);
        assert!(full > flat, "tier ribbon {full} vs flat {flat}");
    }
}
