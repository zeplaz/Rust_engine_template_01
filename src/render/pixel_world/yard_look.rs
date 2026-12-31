//! What stands in a working yard so its use can be read at a glance: concrete material bins along
//! the storage strip (one per cargo the job takes, empty while it is awaited), the crew's hut with
//! their roller and grader, a road works sign and barrier boards round the edge; tyres and fuel in a
//! truck lot. Drawn only: none of it is a vehicle or stock of the game.

use bevy::prelude::*;

use super::terrain::MeshBuf;
use crate::construction::site_staging::DepotYard;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Yard edge kept free of anything standing (tile units).
const EDGE: f32 = 0.05;
/// Strip kept open either side of the middle of the way in (tile units).
const GATE_HALF: f32 = 0.35;
/// Width of the crew's corner (tile units, 10 m).
const CREW_W: f32 = 0.625;
/// Depth of the bins from the back of the yard (tile units, 5.6 m).
const BIN_DEPTH: f32 = 0.35;
/// Widest bin (tile units, 8 m).
const BIN_MAX_W: f32 = 0.5;
/// Bin wall thickness (tile units) and height (m).
const WALL_W: f32 = 0.025;
const WALL_M: f32 = 1.6;

/// Corner of the crew's hut in the crew's part of the strip, and its height (m).
const HUT_AT: [f32; 2] = [2.6, 12.4];
const HUT_TOP_M: f32 = 2.8;

const LAMP: [f32; 3] = [1.0, 0.95, 0.80];
const CONCRETE: [f32; 3] = [0.62, 0.61, 0.58];
const HUT: [f32; 3] = [0.80, 0.82, 0.80];
const HUT_ROOF: [f32; 3] = [0.24, 0.36, 0.46];
const GLASS: [f32; 3] = [0.10, 0.14, 0.18];
const PLANT_YELLOW: [f32; 3] = [0.90, 0.64, 0.10];
const DARK: [f32; 3] = [0.09, 0.09, 0.10];
const STEEL: [f32; 3] = [0.46, 0.47, 0.49];
const ORANGE: [f32; 3] = [0.95, 0.42, 0.06];
const WHITE: [f32; 3] = [0.90, 0.90, 0.86];
const RED: [f32; 3] = [0.78, 0.12, 0.08];

/// Where bins and crew stand on a yard's storage strip (tile units, `x` ranges).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StripLayout {
    pub bins: [f32; 2],
    pub crew: Option<[f32; 2]>,
}

impl StripLayout {
    /// `gate`: where the way in enters the yard. Where it crosses the strip, nothing stands.
    #[must_use]
    pub fn of(lot: &DepotYard, gate: Option<Vec2>) -> Option<Self> {
        let (lo, hi) = (lot.store_lo.x + EDGE, lot.store_hi.x - EDGE);
        if lot.store_hi.y <= lot.store_lo.y {
            return None;
        }
        let mut parts = match gate.filter(|g| g.y >= lot.store_lo.y) {
            Some(g) => vec![[lo, g.x - GATE_HALF], [g.x + GATE_HALF, hi]],
            None => vec![[lo, hi]],
        };
        let wide = |p: &[f32; 2]| p[1] - p[0];
        parts.sort_by(|a, b| wide(b).total_cmp(&wide(a)));
        let first = parts[0];
        if wide(&first) <= 0.0 {
            return None;
        }
        Some(match parts.get(1).filter(|p| wide(p) >= CREW_W) {
            Some(second) => Self { bins: first, crew: Some(*second) },
            None if wide(&first) >= CREW_W * 2.0 => {
                let split = first[1] - CREW_W;
                Self { bins: [first[0], split], crew: Some([split, first[1]]) }
            }
            None => Self { bins: first, crew: None },
        })
    }

    /// Middle and half size of the inside of each of `n` bins.
    #[must_use]
    pub fn bin_slots(&self, lot: &DepotYard, n: usize) -> Vec<(Vec2, Vec2)> {
        let w = ((self.bins[1] - self.bins[0]) / n.max(1) as f32).min(BIN_MAX_W);
        let y = lot.store_hi.y - EDGE - BIN_DEPTH * 0.5;
        let half = Vec2::new(w * 0.5 - WALL_W, BIN_DEPTH * 0.5 - WALL_W);
        (0..n).map(|k| (Vec2::new(self.bins[0] + w * (k as f32 + 0.5), y), half)).collect()
    }
}

/// Boxes placed from a corner, in metres: `x` along the yard, `y` towards its back, `h` up.
struct Kit<'a> {
    buf: &'a mut MeshBuf,
    /// Corner (tile units).
    at: Vec2,
    base: f32,
    /// Display units per metre.
    upm: f32,
}

impl Kit<'_> {
    fn boxed(&mut self, x: [f32; 2], y: [f32; 2], h: [f32; 2], c: [f32; 3]) {
        let tm = TILE_METRES_GAMEPLAY;
        let p = |x: f32, y: f32, h: f32| Vec3::new(self.at.x + x / tm, self.base + h * self.upm, -(self.at.y + y / tm));
        let (a, b) = (p(x[0], y[0], h[0]), p(x[1], y[1], h[1]));
        let side = [c[0] * 0.72, c[1] * 0.72, c[2] * 0.72, 1.0];
        self.buf.open_box(a.min(b), a.max(b), [c[0], c[1], c[2], 1.0], side);
    }

    /// Site cabin, 6 x 2.5 m, door and windows to the front.
    fn hut(&mut self, x: f32, y: f32) {
        self.boxed([x, x + 6.0], [y, y + 2.5], [0.2, 2.6], HUT);
        self.boxed([x - 0.15, x + 6.15], [y - 0.15, y + 2.65], [2.6, HUT_TOP_M], HUT_ROOF);
        self.boxed([x + 0.5, x + 1.5], [y - 0.06, y], [0.2, 2.2], HUT_ROOF);
        for k in 0..2 {
            let w = x + 2.4 + k as f32 * 1.8;
            self.boxed([w, w + 1.2], [y - 0.06, y], [1.1, 2.1], GLASS);
        }
    }

    /// Road roller, 5 m long, a steel drum at either end.
    fn roller(&mut self, x: f32, y: f32) {
        for d in [0.0, 3.6] {
            // An eight-sided drum is three boxes at this size.
            self.boxed([x + d, x + d + 1.4], [y + 0.15, y + 2.05], [0.35, 1.05], STEEL);
            self.boxed([x + d + 0.3, x + d + 1.1], [y + 0.15, y + 2.05], [0.0, 1.4], STEEL);
        }
        self.boxed([x + 0.5, x + 4.5], [y + 0.3, y + 1.9], [1.1, 1.9], PLANT_YELLOW);
        for (px, py) in [(1.7, 0.4), (3.1, 0.4), (1.7, 1.7), (3.1, 1.7)] {
            self.boxed([x + px, x + px + 0.1], [y + py, y + py + 0.1], [1.9, 3.0], DARK);
        }
        self.boxed([x + 1.4, x + 3.5], [y + 0.2, y + 2.0], [3.0, 3.15], PLANT_YELLOW);
    }

    /// Motor grader, 8 m long: cab and engine behind, a long beam over the blade.
    fn grader(&mut self, x: f32, y: f32) {
        for wx in [0.2, 5.0, 6.5] {
            for wy in [0.0, 1.9] {
                self.boxed([x + wx, x + wx + 1.2], [y + wy, y + wy + 0.5], [0.0, 1.2], DARK);
            }
        }
        self.boxed([x + 0.2, x + 5.0], [y + 0.95, y + 1.45], [1.3, 1.8], PLANT_YELLOW);
        self.boxed([x + 2.4, x + 2.7], [y - 0.4, y + 2.8], [0.1, 0.8], STEEL);
        self.boxed([x + 5.8, x + 8.0], [y + 0.5, y + 1.9], [1.1, 2.1], PLANT_YELLOW);
        self.boxed([x + 4.4, x + 5.8], [y + 0.5, y + 1.9], [1.3, 2.9], GLASS);
        self.boxed([x + 4.3, x + 5.9], [y + 0.4, y + 2.0], [2.9, 3.1], PLANT_YELLOW);
    }

    /// Road works sign to the front: a figure with a shovel at a heap, no words.
    fn works_sign(&mut self, x: f32, y: f32) {
        self.boxed([x + 1.4, x + 1.6], [y, y + 0.2], [0.0, 1.6], STEEL);
        self.boxed([x, x + 3.0], [y - 0.1, y], [1.5, 4.5], ORANGE);
        let mut ink = |x0: f32, x1: f32, h0: f32, h1: f32| {
            self.boxed([x + x0, x + x1], [y - 0.16, y - 0.1], [1.5 + h0, 1.5 + h1], DARK);
        };
        ink(0.55, 0.95, 2.15, 2.55); // head
        ink(0.5, 1.0, 1.1, 2.05); // body
        ink(0.4, 0.62, 0.35, 1.1); // legs
        ink(0.88, 1.1, 0.35, 1.1);
        ink(1.0, 1.5, 1.5, 1.7); // arm
        ink(1.45, 1.65, 0.7, 1.75); // shovel
        ink(1.75, 2.75, 0.35, 0.7); // heap
        ink(1.95, 2.5, 0.7, 1.05);
    }

    /// Red and white barrier board along `x` or `y`, 2.4 m.
    fn board(&mut self, along_x: bool) {
        for k in 0..4 {
            let a = [-1.2 + k as f32 * 0.6, -0.6 + k as f32 * 0.6];
            let (x, y) = if along_x { (a, [-0.08, 0.08]) } else { ([-0.08, 0.08], a) };
            self.boxed(x, y, [0.5, 1.1], if k % 2 == 0 { RED } else { WHITE });
        }
        for e in [-1.0, 0.9] {
            let (x, y) = if along_x { ([e, e + 0.1], [-0.2, 0.2]) } else { ([-0.2, 0.2], [e, e + 0.1]) };
            self.boxed(x, y, [0.0, 0.5], DARK);
        }
    }

    /// Stack of tyres.
    fn tyres(&mut self, x: f32, y: f32, high: usize) {
        for k in 0..high {
            let h = k as f32 * 0.35;
            self.boxed([x, x + 1.1], [y, y + 1.1], [h, h + 0.3], DARK);
        }
    }

    /// Fuel tank on its plinth, with a pump beside it.
    fn fuel_point(&mut self, x: f32, y: f32) {
        self.boxed([x, x + 5.0], [y, y + 2.4], [0.0, 0.4], CONCRETE);
        self.boxed([x + 0.4, x + 4.6], [y + 0.3, y + 2.1], [0.6, 2.2], WHITE);
        self.boxed([x + 0.3, x + 4.7], [y + 0.5, y + 1.9], [0.9, 1.9], RED);
        self.boxed([x + 5.8, x + 6.5], [y + 0.2, y + 0.8], [0.0, 1.7], RED);
        self.boxed([x + 5.9, x + 6.4], [y + 0.14, y + 0.2], [1.0, 1.5], GLASS);
    }
}

/// Concrete walls round the back and sides of `n` bins.
pub(crate) fn push_bins(buf: &mut MeshBuf, lot: &DepotYard, strip: &StripLayout, n: usize, base: f32, upm: f32) {
    let tm = TILE_METRES_GAMEPLAY;
    let slots = strip.bin_slots(lot, n);
    let (Some(first), Some(last)) = (slots.first(), slots.last()) else { return };
    let (x0, x1) = (first.0.x - first.1.x - WALL_W, last.0.x + last.1.x + WALL_W);
    let front = lot.store_hi.y - EDGE - BIN_DEPTH;
    let mut kit = Kit { buf, at: Vec2::new(x0, front), base, upm };
    let (wide, deep, wall) = ((x1 - x0) * tm, BIN_DEPTH * tm, WALL_W * tm);
    kit.boxed([0.0, wide], [deep - wall, deep], [0.0, WALL_M], CONCRETE);
    for k in 0..=n {
        let x = (wide * k as f32 / n as f32 - wall * 0.5).clamp(0.0, wide - wall);
        kit.boxed([x, x + wall], [0.0, deep - wall], [0.0, WALL_M], CONCRETE);
    }
}

/// The crew's hut in its corner of the strip; with `road_crew`, their roller, grader and sign too.
pub(crate) fn push_crew(buf: &mut MeshBuf, lot: &DepotYard, strip: &StripLayout, road_crew: bool, base: f32, upm: f32) {
    let Some([x, _]) = strip.crew else { return };
    let mut kit = Kit { buf, at: Vec2::new(x, lot.store_lo.y), base, upm };
    kit.hut(HUT_AT[0], HUT_AT[1]);
    if road_crew {
        kit.roller(3.4, 7.6);
        kit.grader(1.4, 2.4);
        kit.works_sign(-0.8, 14.6);
    }
}

/// Height of the lighting mast's lamps (m).
const MAST_M: f32 = 7.0;
/// Middle of the lighting mast from the end of the strip and from its front (tile units).
const MAST_IN: Vec2 = Vec2::new(0.16, 0.3);

/// Where the lighting mast stands: the end of the strip the crew does not use. `None` in a yard
/// without a strip.
#[must_use]
pub(crate) fn mast_at(lot: &DepotYard, strip: Option<&StripLayout>) -> Option<Vec2> {
    if lot.store_hi.y <= lot.store_lo.y {
        return None;
    }
    let crew_left = strip.is_some_and(|s| s.crew.is_some_and(|c| c[0] < s.bins[0]));
    let x = if crew_left { lot.store_hi.x - MAST_IN.x } else { lot.store_lo.x + MAST_IN.x };
    Some(Vec2::new(x, lot.store_lo.y + MAST_IN.y))
}

/// The mast's four lamps on ground `base` (m from its middle; `heads` only), or the rest of it.
fn mast_parts(kit: &mut Kit, heads: bool) {
    if heads {
        for x in [-1.3, -0.6, 0.1, 0.8] {
            kit.boxed([x, x + 0.5], [-0.45, -0.1], [MAST_M - 0.25, MAST_M + 0.25], LAMP);
        }
        return;
    }
    kit.boxed([-1.0, 1.0], [-0.7, 0.7], [0.4, 1.4], PLANT_YELLOW);
    kit.boxed([-0.7, 0.7], [-0.8, 0.8], [0.0, 0.5], DARK);
    kit.boxed([-0.12, 0.12], [-0.12, 0.12], [1.4, MAST_M], STEEL);
    kit.boxed([-1.4, 1.4], [-0.1, 0.1], [MAST_M - 0.1, MAST_M + 0.1], STEEL);
}

/// A lighting mast on its trailer, its own generator below; the lamps are drawn lit
/// ([`push_mast_lamps`]).
pub(crate) fn push_mast(buf: &mut MeshBuf, at: Vec2, base: f32, upm: f32) {
    mast_parts(&mut Kit { buf, at, base, upm }, false);
}

/// The lit faces of the mast's lamps; returns their middle.
pub(crate) fn push_mast_lamps(buf: &mut MeshBuf, at: Vec2, base: f32, upm: f32) -> Vec3 {
    mast_parts(&mut Kit { buf, at, base, upm }, true);
    Vec3::new(at.x, base + MAST_M * upm, -at.y)
}

/// The beacon's place on the crew's hut: tile and height (m).
#[must_use]
pub(crate) fn beacon_at(lot: &DepotYard, strip: &StripLayout) -> Option<(Vec2, f32)> {
    let [x, _] = strip.crew?;
    let hut = Vec2::new(HUT_AT[0] + 3.0, HUT_AT[1] + 1.25) / TILE_METRES_GAMEPLAY;
    Some((Vec2::new(x, lot.store_lo.y) + hut, HUT_TOP_M))
}

/// Barrier boards round the yard, 8 m apart, open round the way in.
pub(crate) fn push_boards(buf: &mut MeshBuf, lot: &DepotYard, gate: Option<Vec2>, base: f32, upm: f32) {
    let (lo, hi) = (lot.lo + EDGE * 0.5, lot.hi - EDGE * 0.5);
    let mut put = |at: Vec2, along_x: bool| {
        if gate.is_none_or(|g| (at - g).abs().max_element() > 0.75) {
            Kit { buf: &mut *buf, at, base, upm }.board(along_x);
        }
    };
    let steps = |a: f32, b: f32| (0..((b - a) * 2.0).round() as i32).map(move |k| a.floor() + 0.25 + k as f32 * 0.5);
    for x in steps(lot.lo.x, lot.hi.x) {
        put(Vec2::new(x, lo.y), true);
        put(Vec2::new(x, hi.y), true);
    }
    for y in steps(lot.lo.y, lot.hi.y) {
        put(Vec2::new(lo.x, y), false);
        put(Vec2::new(hi.x, y), false);
    }
}

/// A truck lot's strip: tyres and a fuel point.
pub(crate) fn push_truck_service(buf: &mut MeshBuf, lot: &DepotYard, base: f32, upm: f32) {
    if lot.store_hi.y <= lot.store_lo.y {
        return;
    }
    let mut kit = Kit { buf, at: lot.store_lo, base, upm };
    kit.fuel_point(1.5, 11.5);
    for (k, high) in [4, 5, 3].into_iter().enumerate() {
        kit.tyres(9.6 + k as f32 * 1.5, 13.4, high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lot(w: i32, d: i32) -> DepotYard {
        let tiles: Vec<IVec2> = (0..d).flat_map(|z| (0..w).map(move |x| IVec2::new(10 + x, 20 + z))).collect();
        DepotYard::over(&tiles).expect("a yard")
    }

    #[test]
    fn bins_and_crew_share_the_strip_and_leave_the_way_in_open() {
        let yard = lot(3, 2);
        let open = StripLayout::of(&yard, Some(Vec2::new(11.5, 20.5))).expect("a strip");
        let crew = open.crew.expect("room for the crew");
        assert!(open.bins[1] <= crew[0] && crew[1] <= yard.hi.x);
        // The road comes in over the strip.
        let gate = Vec2::new(11.5, 21.5);
        let split = StripLayout::of(&yard, Some(gate)).expect("a strip");
        for r in [Some(split.bins), split.crew].into_iter().flatten() {
            assert!(r[1] <= gate.x - 0.3 || r[0] >= gate.x + 0.3, "{r:?}");
        }
        for (c, h) in open.bin_slots(&yard, 4) {
            assert!(c.x - h.x >= open.bins[0] && c.x + h.x <= open.bins[1] && c.y - h.y > yard.store_lo.y && c.y + h.y < yard.hi.y);
        }
    }

    #[test]
    fn the_mast_stands_clear_of_the_crew_and_the_beacon_on_their_hut() {
        // With the way in over the strip the crew's part may be at either end.
        for gate in [None, Some(Vec2::new(11.5, 21.5)), Some(Vec2::new(12.5, 21.5))] {
            let yard = lot(4, 2);
            let strip = StripLayout::of(&yard, gate).expect("a strip");
            let (mast, crew) = (mast_at(&yard, Some(&strip)).expect("a mast"), strip.crew.expect("a crew"));
            assert!(mast.x + 0.1 < crew[0] || mast.x - 0.1 > crew[1], "{gate:?}");
            assert!(gate.is_none_or(|g| (mast.x - g.x).abs() > GATE_HALF));
            let (beacon, _) = beacon_at(&yard, &strip).expect("a beacon");
            assert!(beacon.x > crew[0] && beacon.x < crew[1] && yard.contains(beacon, 0.0));
        }
    }

    #[test]
    fn everything_drawn_stands_on_its_own_yard() {
        for (w, d) in [(2, 2), (3, 2), (2, 3), (4, 3)] {
            let yard = lot(w, d);
            let strip = StripLayout::of(&yard, None).expect("a strip");
            let mut buf = MeshBuf::default();
            push_bins(&mut buf, &yard, &strip, 4, 0.0, 1.0 / 16.0);
            push_crew(&mut buf, &yard, &strip, true, 0.0, 1.0 / 16.0);
            push_boards(&mut buf, &yard, Some(Vec2::new(10.5, 20.5)), 0.0, 1.0 / 16.0);
            push_truck_service(&mut buf, &yard, 0.0, 1.0 / 16.0);
            let mast = mast_at(&yard, Some(&strip)).expect("a mast");
            push_mast(&mut buf, mast, 0.0, 1.0 / 16.0);
            push_mast_lamps(&mut buf, mast, 0.0, 1.0 / 16.0);
            for p in &buf.positions {
                let at = Vec2::new(p[0], -p[2]);
                assert!(yard.contains(at, 0.02), "{w}x{d}: {at}");
            }
        }
    }
}
