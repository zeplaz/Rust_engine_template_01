//! The way into a depot's yard or a truck lot: a driveway with a kerb and a stop line, and at the
//! gate a sign with a symbol and two bollards with lamps. Presentation only; where trucks drive is
//! read from [`yard_loop`], and nothing stands in their way or on a road.

use bevy::prelude::*;

use super::power_lights::LampSize;
use super::road_mesh::FlatTris;
use super::terrain::MeshBuf;
use super::yard_lights::GateLamp;
use super::yards::{
    drive_ground, driveway_tris, slab_at, DriveRun, DRIVE_FLARE_L, DRIVE_HALF_W, DRIVE_MARK_Z, DRIVE_Z, GRAVEL_MARK_RGBA,
    KERB_RGBA, KERB_W, PAINT_RGBA,
};
use crate::construction::site_staging::{yard_driveways, yard_loop, DepotYard, DrivewayLeg, YardExit, YardLoop, YardTier};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Stop line: width along the driveway (tile units, 0.6 m).
const STOP_W: f32 = 0.04;
/// Room a truck needs either side of the middle of its way (tile units, 1.6 m).
const TRUCK_HALF: f32 = 0.1;
/// Bollards and sign from the middle of a driveway (tile units). A driveway that is a road of its
/// own has both lanes in one, so they stand further out there.
const BOLLARD_SIDE: f32 = 0.3;
const SIGN_SIDE: f32 = 0.5;
const LAID_EXTRA_SIDE: f32 = 0.25;
/// Places to try, nearest first: this far out from the yard's edge, or beside the yard (below 0).
const OUT: [f32; 5] = [0.2, 0.35, 0.5, -0.12, -0.3];
/// The same beyond the ground in front of a yard with a driveway that is a road.
const LAID_OUT: [f32; 3] = [0.58, 0.75, 0.95];
/// Half sizes taken up on the ground (tile units).
const BOLLARD_R: f32 = 0.02;
const SIGN_R: f32 = 0.08;

/// The loop of one truck per row of bays; every bay of a row is passed on it.
fn loops(lot: &DepotYard, exit: &YardExit) -> Vec<YardLoop> {
    let mut rows: Vec<Vec2> = lot.bays.clone();
    rows.dedup_by(|a, b| a.y == b.y);
    rows.into_iter().filter_map(|bay| yard_loop(lot.lo, lot.hi, bay, exit)).collect()
}

// ─────────────────────────── the ground ───────────────────────────

/// A yard's driveways with kerbs along their outer sides and a stop line where trucks leave.
pub(super) fn dressed_driveway_tris(lot: &DepotYard, exit: &YardExit, tier: YardTier, road_half: impl Fn(Vec2) -> f32, flat: &mut FlatTris) {
    let legs = yard_driveways(lot, exit);
    if exit.laid && frontage_tris(lot, exit, &legs, tier, &road_half, flat) {
        return;
    }
    driveway_tris(&legs, tier, &road_half, flat);
    let runs: Vec<(DriveRun, bool)> = legs.iter().filter_map(|l| Some((DriveRun::of(l, &road_half)?, l.at_yard))).collect();
    let yard = [lot.lo, Vec2::new(lot.hi.x, lot.lo.y), lot.hi, Vec2::new(lot.lo.x, lot.hi.y)];
    let gaps: Vec<[Vec2; 4]> = runs.iter().flat_map(|(run, _)| run.pieces()).chain([yard]).collect();
    for (run, at_yard) in &runs {
        // Where it joins another leg the kerb runs on round the corner.
        let on = if run.flare > 0.0 { 0.0 } else { KERB_W };
        let [straight, flare] = run.pieces();
        for (piece, wider, out) in [([straight[0], straight[1]], [flare[0], flare[1]], -1.0), ([straight[3], straight[2]], [flare[3], flare[2]], 1.0)] {
            let kerb = run.way.perp() * out * KERB_W;
            kerb_line(flat, piece[0] - run.way * on, piece[1] + run.way * if *at_yard { 0.0 } else { KERB_W }, kerb, &gaps);
            if run.flare > 0.0 {
                kerb_line(flat, wider[0], wider[1], kerb, &gaps);
            }
        }
    }
    let leaves = loops(lot, exit).first().and_then(|l| l.way.last().copied());
    for leg in legs.iter().filter(|l| l.at_road && leaves.is_some_and(|p| p.distance(l.from) < 1e-3)) {
        let Some(run) = DriveRun::of(leg, &road_half) else { continue };
        let paint = match tier {
            YardTier::Gravel => GRAVEL_MARK_RGBA,
            YardTier::Paved => PAINT_RGBA,
        };
        let long = run.from.distance(run.to);
        let at = run.from + run.way * (DRIVE_FLARE_L + STOP_W).min(long * 0.5);
        let (side, half) = (run.way.perp() * (DRIVE_HALF_W - KERB_W), run.way * STOP_W * 0.5);
        slab_at(flat, [at - side - half, at - side + half, at + side + half, at + side - half], DRIVE_MARK_Z, paint);
    }
}

/// The ground in front of a yard whose driveway is a road: one strip along the gate's side over all
/// the legs there, instead of a fan of them. `false` where the trucks also go round a corner.
fn frontage_tris(lot: &DepotYard, exit: &YardExit, legs: &[DrivewayLeg], tier: YardTier, road_half: impl Fn(Vec2) -> f32, flat: &mut FlatTris) -> bool {
    let (Some(gate), Some(next)) = (exit.way.first().copied(), exit.way.get(1).copied()) else { return false };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    let out = if near(gate.y, lot.lo.y) {
        Vec2::NEG_Y
    } else if near(gate.y, lot.hi.y) {
        Vec2::Y
    } else if near(gate.x, lot.hi.x) {
        Vec2::X
    } else {
        Vec2::NEG_X
    };
    let side = out.perp();
    let edge = gate.dot(out);
    let at = |a: f32, h: f32| side * a + out * h;
    // Ends of the legs along the edge and out from it; `true` for one on the yard.
    let mut ends: Vec<(f32, f32, bool)> = Vec::new();
    for p in legs.iter().flat_map(|l| [l.from, l.to]) {
        let on_yard = lot.contains(p, 1e-3);
        let h = p.dot(out);
        if !on_yard && h < edge {
            return false;
        }
        ends.push((p.dot(side), h.max(edge), on_yard));
    }
    if ends.is_empty() {
        return false;
    }
    let fold = |f: fn(f32, f32) -> f32, from: f32, pick: fn(&(f32, f32, bool)) -> f32| ends.iter().map(pick).fold(from, f);
    let a0 = fold(f32::min, f32::INFINITY, |e| e.0) - DRIVE_HALF_W;
    let a1 = fold(f32::max, f32::NEG_INFINITY, |e| e.0) + DRIVE_HALF_W;
    let far = fold(f32::max, edge, |e| e.1) + DRIVE_HALF_W;
    let ground = drive_ground(tier);
    slab_at(flat, [at(a0, edge), at(a1, edge), at(a1, far), at(a0, far)], DRIVE_Z, ground);
    // Over the yard's kerb where trucks cross it.
    for (a, ..) in ends.iter().filter(|e| e.2) {
        let (a, b) = (a - DRIVE_HALF_W, a + DRIVE_HALF_W);
        let inner = edge - KERB_W * 2.0;
        slab_at(flat, [at(a, inner), at(b, inner), at(b, edge), at(a, edge)], DRIVE_Z, ground);
    }
    let way = (next - gate).normalize_or_zero();
    let half = way.perp() * road_half(gate + way * 0.5).max(DRIVE_HALF_W);
    let end = gate + way * 2.0;
    let road = [gate - half, end - half, end + half, gate + half];
    kerb_line(flat, at(a0 - KERB_W, far), at(a1 + KERB_W, far), out * KERB_W, &[road]);
    kerb_line(flat, at(a0, edge), at(a0, far), -side * KERB_W, &[road]);
    kerb_line(flat, at(a1, edge), at(a1, far), side * KERB_W, &[road]);
    true
}

/// A kerb from `a` to `b`, `wide` to its outer side, left out inside `gaps`.
fn kerb_line(flat: &mut FlatTris, a: Vec2, b: Vec2, wide: Vec2, gaps: &[[Vec2; 4]]) {
    let mut open = vec![(0.0_f32, 1.0_f32)];
    for (t0, t1) in gaps.iter().filter_map(|quad| inside_quad(a, b, quad)) {
        open = open.into_iter().flat_map(|(s, e)| [(s, e.min(t0)), (s.max(t1), e)]).filter(|(s, e)| e - s > 1e-3).collect();
    }
    for (s, e) in open {
        let (p, q) = (a.lerp(b, s), a.lerp(b, e));
        slab_at(flat, [p, q, q + wide, p + wide], DRIVE_MARK_Z, KERB_RGBA);
    }
}

/// The part of `a → b` well inside a convex quad, as shares of its length.
fn inside_quad(a: Vec2, b: Vec2, quad: &[Vec2; 4]) -> Option<(f32, f32)> {
    let middle = (quad[0] + quad[1] + quad[2] + quad[3]) * 0.25;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for k in 0..4 {
        let (p, q) = (quad[k], quad[(k + 1) % 4]);
        let normal = (q - p).perp().normalize_or_zero();
        let normal = if normal.dot(middle - p) < 0.0 { -normal } else { normal };
        let (da, db) = (normal.dot(a - p) - 1e-4, normal.dot(b - p) - 1e-4);
        match (da > 0.0, db > 0.0) {
            (true, true) => {}
            (false, false) => return None,
            (true, false) => t1 = t1.min(da / (da - db)),
            (false, true) => t0 = t0.max(da / (da - db)),
        }
    }
    (t0 < t1).then_some((t0, t1))
}

// ─────────────────────────── the gate ───────────────────────────

/// What a yard's sign shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GateSign {
    /// A heap of material: a depot.
    Material,
    /// A truck: a truck lot.
    Trucks,
}

/// Where things stand at a yard's gate (tile units).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct GateSpots {
    pub bollards: Vec<Vec2>,
    /// Foot of the sign, and the way it faces (along an axis).
    pub sign: Option<(Vec2, Vec2)>,
}

fn off_line(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
}

/// Free places for the bollards, one each side of the way in, and for the sign on one side.
/// `on_road`: whether a point is on a road's tile. A place that is not free is left empty.
pub(super) fn gate_spots(lot: &DepotYard, exit: &YardExit, on_road: impl Fn(Vec2) -> bool) -> GateSpots {
    let loops = loops(lot, exit);
    let Some(first) = loops.first().map(|l| l.way.as_slice()).filter(|w| w.len() > 3) else { return GateSpots::default() };
    // Points on the yard's edge, each with the way out from there.
    let mouths: Vec<(Vec2, Vec2)> = match (exit.laid, exit.along.is_some(), exit.way.as_slice()) {
        (true, _, [gate, next, ..]) => vec![(*gate, *next - *gate)],
        (_, true, _) => vec![(first[1], first[0] - first[1]), (first[first.len() - 2], first[first.len() - 1] - first[first.len() - 2])],
        _ => return GateSpots::default(),
    };
    let (depths, extra) = if exit.laid { (&LAID_OUT[..], LAID_EXTRA_SIDE) } else { (&OUT[..], 0.0) };
    let free = |p: Vec2, r: f32| {
        let round = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];
        let clear = |way: &[Vec2]| {
            let last = way.len().saturating_sub(2);
            way.windows(2).enumerate().all(|(i, s)| {
                // The ends of the loop have a driveway with its kerb under them.
                let driveway = !exit.laid && (i == 0 || i == last);
                off_line(s[0], s[1], p) >= r + if driveway { DRIVE_HALF_W + KERB_W } else { TRUCK_HALF }
            })
        };
        !lot.contains(p, r) && round.iter().all(|d| !on_road(p + *d * r)) && loops.iter().all(|l| clear(&l.way))
    };
    let place = |(edge, out): (Vec2, Vec2), across: f32, r: f32| {
        let out = out.normalize_or_zero();
        depths.iter().map(|d| edge + out * *d + out.perp() * across).find(|p| free(*p, r))
    };
    let sides = |from: f32| [from + extra, -from - extra];
    let bollards = mouths.iter().flat_map(|m| sides(BOLLARD_SIDE).map(|s| place(*m, s, BOLLARD_R))).flatten().take(2).collect();
    let sign = mouths.iter().find_map(|m| {
        let at = sides(SIGN_SIDE).into_iter().find_map(|s| place(*m, s, SIGN_R))?;
        let out = if m.1.x.abs() > m.1.y.abs() { Vec2::new(m.1.x.signum(), 0.0) } else { Vec2::new(0.0, m.1.y.signum()) };
        Some((at, out))
    });
    GateSpots { bollards, sign }
}

const DARK: [f32; 3] = [0.09, 0.09, 0.10];
const STEEL: [f32; 3] = [0.46, 0.47, 0.49];
const CONCRETE: [f32; 3] = [0.62, 0.61, 0.58];
const TIMBER: [f32; 3] = [0.42, 0.31, 0.20];
/// Amber of the road depots' own sign, as paint.
const AMBER: [f32; 3] = [0.95, 0.55, 0.08];
const PALE: [f32; 3] = [0.84, 0.87, 0.88];

/// Bollard height and half width (m).
const BOLLARD_M: f32 = 0.9;
const BOLLARD_HALF_M: f32 = 0.2;
/// Sign panel: half width, bottom and top (m), and one dot of its symbol.
const PANEL_HALF_M: f32 = 1.2;
const PANEL_M: [f32; 2] = [1.4, 3.2];
const DOT_M: f32 = 0.19;

/// Eleven columns, top row first.
const HEAP: [u16; 6] =
    [0b00000100000, 0b00001110000, 0b00011111000, 0b00111011100, 0b01111111110, 0b11101111011];
const TRUCK: [u16; 7] = [
    0b11111110000, 0b11111110000, 0b11111110110, 0b11111110101, 0b11111110111, 0b11111111111, 0b01100000110,
];
const DOTS: u32 = 11;

/// Boxes round a foot (tile units), in metres: across, out, up. `out` is along an axis.
struct Post<'a> {
    buf: &'a mut MeshBuf,
    at: Vec2,
    out: Vec2,
    base: f32,
    upm: f32,
}

impl Post<'_> {
    fn boxed(&mut self, across: [f32; 2], out: [f32; 2], up: [f32; 2], c: [f32; 3]) {
        let corner = |k: usize| {
            let p = self.at + (self.out.perp() * across[k] + self.out * out[k]) / TILE_METRES_GAMEPLAY;
            Vec3::new(p.x, self.base + up[k] * self.upm, -p.y)
        };
        let (a, b) = (corner(0), corner(1));
        let side = [c[0] * 0.72, c[1] * 0.72, c[2] * 0.72, 1.0];
        self.buf.open_box(a.min(b), a.max(b), [c[0], c[1], c[2], 1.0], side);
    }

    /// A panel on its post with the symbol on both faces.
    fn sign(&mut self, sign: GateSign, post: [f32; 3]) {
        let (dots, ink): (&[u16], _) = match sign {
            GateSign::Material => (&HEAP[..], AMBER),
            GateSign::Trucks => (&TRUCK[..], PALE),
        };
        self.boxed([-0.12, 0.12], [-0.12, 0.12], [0.0, PANEL_M[0]], post);
        self.boxed([-PANEL_HALF_M, PANEL_HALF_M], [-0.1, 0.1], PANEL_M, DARK);
        self.boxed([-PANEL_HALF_M, PANEL_HALF_M], [-0.14, 0.14], [PANEL_M[1], PANEL_M[1] + 0.12], ink);
        let top = (PANEL_M[0] + PANEL_M[1] + dots.len() as f32 * DOT_M) * 0.5;
        for (row, bits) in dots.iter().enumerate() {
            let up = [top - (row + 1) as f32 * DOT_M, top - row as f32 * DOT_M];
            let mut k = 0;
            while k < DOTS {
                let run = (k..DOTS).take_while(|i| bits >> (DOTS - 1 - i) & 1 == 1).count() as u32;
                if run > 0 {
                    let x = |i: u32| (i as f32 - DOTS as f32 * 0.5) * DOT_M;
                    self.boxed([x(k), x(k + run)], [0.1, 0.18], up, ink);
                    self.boxed([x(k), x(k + run)], [-0.18, -0.1], up, ink);
                }
                k += run + 1;
            }
        }
    }

    /// A low post with a coloured band; its lamp stands on top.
    fn bollard(&mut self, post: [f32; 3], band: [f32; 3]) {
        let h = BOLLARD_HALF_M;
        self.boxed([-h, h], [-h, h], [0.0, BOLLARD_M], post);
        self.boxed([-h - 0.04, h + 0.04], [-h - 0.04, h + 0.04], [BOLLARD_M - 0.3, BOLLARD_M - 0.12], band);
    }
}

/// Sign and bollards on their spots; returns the bollards' lamps. Timber at a gravel yard, steel and
/// concrete at a paved one. `ground`: height of the ground at a point.
pub(super) fn push_gate(
    buf: &mut MeshBuf,
    spots: &GateSpots,
    tier: YardTier,
    sign: GateSign,
    ground: impl Fn(Vec2) -> f32,
    upm: f32,
) -> Vec<GateLamp> {
    let (post, bollard) = match tier {
        YardTier::Gravel => (TIMBER, TIMBER),
        YardTier::Paved => (STEEL, CONCRETE),
    };
    let band = match sign {
        GateSign::Material => AMBER,
        GateSign::Trucks => PALE,
    };
    if let Some((at, out)) = spots.sign {
        Post { buf: &mut *buf, at, out, base: ground(at), upm }.sign(sign, post);
    }
    let lamp_half = LampSize::Marker.measures().bulb_half;
    spots
        .bollards
        .iter()
        .map(|&at| {
            let base = ground(at);
            Post { buf: &mut *buf, at, out: Vec2::Y, base, upm }.bollard(bollard, band);
            GateLamp { at: Vec3::new(at.x, base + BOLLARD_M * upm + lamp_half, -at.y), ground: base }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4 x 4 yard, and a road past each of its sides with the way out to it.
    fn yard_with_roads() -> (DepotYard, [YardExit; 4]) {
        let tiles: Vec<IVec2> = (0..4).flat_map(|z| (0..4).map(move |x| IVec2::new(10 + x, 20 + z))).collect();
        let lot = DepotYard::over(&tiles).expect("a yard");
        let v = Vec2::new;
        let exit = |gate: Vec2, out: Vec2| {
            let road = gate + out * 1.5;
            YardExit { way: vec![gate, road], along: Some((road - out.perp() * 20.0, road + out.perp() * 20.0)), laid: false }
        };
        let exits = [
            exit(v(12.0, 20.0), Vec2::NEG_Y),
            exit(v(12.0, 24.0), Vec2::Y),
            exit(v(10.0, 22.0), Vec2::NEG_X),
            exit(v(14.0, 22.0), Vec2::X),
        ];
        (lot, exits)
    }

    fn on_road(exit: &YardExit) -> impl Fn(Vec2) -> bool + '_ {
        move |p| match exit.along {
            Some((a, b)) => off_line(a, b, p) <= 0.5,
            None => exit.way.windows(2).any(|w| off_line(w[0], w[1], p) <= 0.5),
        }
    }

    fn check_clear(lot: &DepotYard, exit: &YardExit, spots: &GateSpots) {
        let mut buf = MeshBuf::default();
        let lamps = push_gate(&mut buf, spots, YardTier::Gravel, GateSign::Material, |_| 0.0, 1.0 / 16.0);
        assert_eq!(lamps.len(), spots.bollards.len());
        let ways = loops(lot, exit);
        for p in &buf.positions {
            let at = Vec2::new(p[0], -p[2]);
            assert!(!on_road(exit)(at), "on the road: {at} {exit:?}");
            for way in ways.iter().flat_map(|l| l.way.windows(2)) {
                assert!(off_line(way[0], way[1], at) > 0.09, "in the lane: {at} {exit:?}");
            }
        }
    }

    #[test]
    fn the_gate_leaves_the_lane_and_the_road_free_on_every_side() {
        let (lot, exits) = yard_with_roads();
        for exit in &exits {
            let spots = gate_spots(&lot, exit, on_road(exit));
            assert_eq!(spots.bollards.len(), 2, "{exit:?}");
            assert!(spots.sign.is_some(), "{exit:?}");
            check_clear(&lot, exit, &spots);
            // The same yard with a road of its own up to the gate.
            let laid = YardExit { along: None, laid: true, ..exit.clone() };
            let spots = gate_spots(&lot, &laid, on_road(&laid));
            assert_eq!(spots.bollards.len(), 2, "{laid:?}");
            check_clear(&lot, &laid, &spots);
        }
    }

    #[test]
    fn kerbs_leave_the_mouths_open_and_the_way_out_has_a_stop_line() {
        let (lot, exits) = yard_with_roads();
        for exit in &exits {
            let mut flat = FlatTris::default();
            dressed_driveway_tris(&lot, exit, YardTier::Paved, |_| 0.25, &mut flat);
            let quads = |col: [f32; 4]| -> Vec<Vec2> {
                let of = flat.positions.chunks(4).zip(flat.colors.chunks(4)).filter(|(_, c)| c[0] == col);
                of.map(|(p, _)| p.iter().map(|v| Vec2::new(v[0], v[1])).sum::<Vec2>() * 0.25).collect()
            };
            assert_eq!(quads(PAINT_RGBA).len(), 1, "one stop line: {exit:?}");
            let first = loops(&lot, exit).remove(0).way;
            let leaves = [first[first.len() - 2], first[first.len() - 1]];
            assert!(off_line(leaves[0], leaves[1], quads(PAINT_RGBA)[0]) < 1e-3, "on the way out: {exit:?}");
            let kerbs = quads(KERB_RGBA);
            assert!(kerbs.len() >= 6, "{exit:?}: {kerbs:?}");
            for way in [[first[0], first[1]], leaves] {
                assert!(kerbs.iter().all(|k| off_line(way[0], way[1], *k) > DRIVE_HALF_W), "{exit:?}");
            }
        }
    }

    #[test]
    fn a_line_is_cut_where_it_runs_through_a_quad() {
        let v = Vec2::new;
        let quad = [v(1.0, -1.0), v(2.0, -1.0), v(2.0, 1.0), v(1.0, 1.0)];
        let (s, e) = inside_quad(v(0.0, 0.0), v(4.0, 0.0), &quad).expect("through it");
        assert!((s - 0.25).abs() < 1e-3 && (e - 0.5).abs() < 1e-3);
        assert_eq!(inside_quad(v(0.0, 1.0), v(4.0, 1.0), &quad), None, "along its edge");
    }
}
