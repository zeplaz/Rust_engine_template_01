//! Fire station: raw shuttered concrete in the brutalist manner. Red doors sit between piers under
//! a heavy overhanging upper floor with deep fins, and a hose tower marks the corner.
//!
//! Everything is laid over the plain shell and split at tile lines, so a hit takes away the parts
//! on the tiles it broke and leaves the rest of the building standing.

use bevy::prelude::*;

use super::super::site_submit::{SIGN_MARK_Y, WINDOW_MARK_Y};
use super::super::terrain::MeshBuf;
use super::studio_facade::textured_box;
use super::{column, mix64, p3, shade};
use crate::economy::logistics::orders::fire_station::{HallKind, HallModel, StationHall};
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Atlas finishes the building samples; the package book packs them for it.
pub(crate) const FINISHES: [&str; 2] = [CONCRETE, GRAVEL];
const CONCRETE: &str = "concrete_shell_01";
const GRAVEL: &str = "gravel_yard_01";

#[path = "road_depot_look.rs"]
mod road_depot_look;

/// Height of a building's main roof in 3 m storeys.
#[must_use]
pub(crate) fn floors(model: impl Into<HallModel>) -> u8 {
    let model: HallModel = model.into();
    match model {
        HallModel::FireStation => FLOORS,
        HallModel::RoadDepot(size) => road_depot_look::floors(size),
    }
}

const FLOORS: u8 = 5;
const ROOF_M: f32 = 3.0 * FLOORS as f32;
/// Shell colours behind the concrete: shaded wall and roof felt.
pub(super) const SHELL_WALL: [f32; 3] = [0.20, 0.20, 0.19];
pub(super) const SHELL_ROOF: [f32; 3] = [0.24, 0.24, 0.23];

const CONCRETE_RGB: [f32; 3] = [0.34, 0.34, 0.31];
const GRAVEL_RGB: [f32; 3] = [0.30, 0.29, 0.26];
const RED: [f32; 3] = [0.50, 0.035, 0.025];
const RED_DARK: [f32; 3] = [0.30, 0.02, 0.015];
const STEEL: [f32; 3] = [0.10, 0.11, 0.12];
const GLASS: [f32; 3] = [0.12, 0.20, 0.26];
const HALL_DARK: [f32; 3] = [0.03, 0.03, 0.035];

const DOOR_TOP_M: f32 = 4.9;
/// How far the doors and the upper windows stand out from the shell.
const DOOR_OUT_M: f32 = 1.9;
const GLASS_OUT_M: f32 = 1.9;
/// Underside of the overhanging floors.
const SOFFIT_M: f32 = 6.0;

/// Flame on the band under the roof, nine columns, top row first. No lettering: it reads in any language.
const FLAME: [u16; 10] = [
    0b000010000, 0b000011000, 0b000111000, 0b001111010, 0b011110110, 0b011101110, 0b111101111, 0b111000111, 0b011000110,
    0b001101100,
];

#[derive(Clone, Copy)]
enum Skin {
    /// Shuttered concrete; the number darkens it.
    Concrete(f32),
    Gravel,
    Flat([f32; 3]),
}

/// One outer wall: `a` runs along it to the right as seen from outside, `out` leaves it (metres).
#[derive(Clone, Copy)]
struct Wall {
    origin: Vec2,
    out: Vec2,
    len_m: f32,
}

impl Wall {
    fn at(&self, a: f32, out: f32) -> Vec2 {
        let right = Vec2::new(-self.out.y, self.out.x);
        self.origin + (right * a + self.out * out) / TILE_METRES_GAMEPLAY
    }
}

/// What the station is drawn into and from.
pub(super) struct Station<'a> {
    pub buf: &'a mut MeshBuf,
    /// The hall on its plot (tiles), how deep walls reach into a slope, the ground and the roof
    /// (display units). `lo` is as far under the roof as `floors` of the hall's kind says.
    pub hall: StationHall,
    pub foot: f32,
    pub lo: f32,
    pub hi: f32,
    pub dim: f32,
    /// Share of the windows' light the power supply gives.
    pub supply: f32,
    pub concrete: Option<[Vec2; 4]>,
    pub gravel: Option<[Vec2; 4]>,
    /// Small parts are left out from far away.
    pub coarse: bool,
    /// Whether the building still stands on a tile (and the tile is drawn now).
    pub stands: &'a dyn Fn(IVec2) -> bool,
}

impl Station<'_> {
    fn z(&self, m: f32) -> f32 {
        self.lo + (self.hi - self.lo) * m / (3.0 * f32::from(floors(self.hall.model())))
    }

    fn owner(&self, p: Vec2) -> IVec2 {
        p.clamp(self.hall.min, self.hall.max - Vec2::ONE * 0.01).floor().as_ivec2()
    }

    /// A box between two corners (tiles), `z0..z1` metres up, cut at the tile lines.
    fn solid(&mut self, a: Vec2, b: Vec2, z0: f32, z1: f32, skin: Skin) {
        let (lo, hi) = (a.min(b), a.max(b));
        let (xs, ys) = (cuts(lo.x, hi.x, self.hall.min.x, self.hall.max.x), cuts(lo.y, hi.y, self.hall.min.y, self.hall.max.y));
        // What stands on the ground reaches down into it.
        let d0 = if z0 <= 0.0 { self.foot.min(self.lo) } else { self.z(z0) };
        let d1 = self.z(z1);
        let tall_m = (z1 - z0) * (d1 - d0) / (d1 - self.z(z0)).max(1e-4);
        for x in xs.windows(2) {
            for y in ys.windows(2) {
                let (lo, hi) = (Vec2::new(x[0], y[0]), Vec2::new(x[1], y[1]));
                if !(self.stands)(self.owner((lo + hi) * 0.5)) {
                    continue;
                }
                let (slot, rgb, k) = match skin {
                    Skin::Concrete(k) => (self.concrete, CONCRETE_RGB, k),
                    Skin::Gravel => (self.gravel, GRAVEL_RGB, 1.0),
                    Skin::Flat(rgb) => (None, rgb, 1.0),
                };
                let dim = self.dim * k;
                match slot {
                    Some(slot) => textured_box(self.buf, lo, hi, d0, d1, tall_m, &slot, dim),
                    None => column(self.buf, lo.x, lo.y, hi.x, hi.y, d0, d1, shade(rgb, dim, 1.0), shade(rgb, dim * 0.85, 1.0)),
                }
            }
        }
    }

    fn on(&mut self, w: Wall, a: [f32; 2], out: [f32; 2], z: [f32; 2], skin: Skin) {
        self.solid(w.at(a[0], out[0]), w.at(a[1], out[1]), z[0], z[1], skin);
    }

    /// A flat face `out` metres off a wall; `None` is glass, lit at night in a few rooms.
    fn pane(&mut self, w: Wall, a: [f32; 2], out: f32, z: [f32; 2], paint: Option<[f32; 3]>) {
        let room = mix64(u64::from(w.at(a[0], out).x.to_bits()) << 32 ^ u64::from(w.at(a[0], out).y.to_bits()) ^ u64::from(z[0].to_bits()));
        let lit = if room % 10 == 0 { self.supply.clamp(0.0, 1.0) } else { 0.0 };
        self.face(w, a, out, z, paint.unwrap_or(GLASS), paint.is_none().then_some([lit, WINDOW_MARK_Y]));
    }

    fn face(&mut self, w: Wall, a: [f32; 2], out: f32, z: [f32; 2], rgb: [f32; 3], mark: Option<[f32; 2]>) {
        let (p, q) = (w.at(a[0], out), w.at(a[1], out));
        let (d0, d1) = (self.z(z[0]), self.z(z[1]));
        let color = shade(rgb, self.dim, 1.0);
        let (lo, hi) = (p.min(q), p.max(q));
        let (xs, ys) = (cuts(lo.x, hi.x, self.hall.min.x, self.hall.max.x), cuts(lo.y, hi.y, self.hall.min.y, self.hall.max.y));
        // It runs along one axis, so only one of the two is ever cut.
        for x in xs.windows(2) {
            for y in ys.windows(2) {
                let (p, q) = (Vec2::new(x[0], y[0]), Vec2::new(x[1], y[1]));
                if !(self.stands)(self.owner((p + q) * 0.5)) {
                    continue;
                }
                let from = self.buf.positions.len();
                let corners = [p3(p.x, p.y, d0), p3(q.x, q.y, d0), p3(q.x, q.y, d1), p3(p.x, p.y, d1)];
                self.buf.quad(corners, p3(w.out.x, w.out.y, 0.0), [Vec2::ZERO; 4], color);
                if let Some(mark) = mark {
                    self.buf.mark_since(from, mark);
                }
            }
        }
    }

    fn walls(&self) -> [Wall; 4] {
        walls(self.hall)
    }

    pub fn draw(mut self) {
        if self.hall.kind == HallKind::RoadDepot {
            // Smaller depots have fewer storeys than their kind.
            let storey = (self.hi - self.lo) / f32::from(floors(self.hall.kind));
            self.lo = self.hi - storey * f32::from(floors(self.hall.model()));
            return match self.hall.size {
                DepotSize::Yard => self.draw_yard(),
                DepotSize::Small => self.draw_roadside(),
                DepotSize::Medium => self.draw_workshop(),
                DepotSize::Large => self.draw_depot(),
            };
        }
        let [front, back, side, other] = self.walls();
        self.door_side(front, true);
        self.door_side(back, false);
        for w in [side, other] {
            self.blank_side(w);
        }
        self.roof();
        self.tower(front);
    }

    /// Engine bays between piers (tall windows at the back), the overhanging floors with their
    /// fins, and the flame. The doors themselves move, so `fire_station_doors` draws them.
    fn door_side(&mut self, w: Wall, doors: bool) {
        let (_, bays) = self.hall.front();
        let bay = w.len_m / bays as f32;
        // Doors and glass stand well forward: seen from above, the overhang would hide them.
        self.on(w, [0.0, w.len_m], [0.0, DOOR_OUT_M - 0.05], [0.0, SOFFIT_M], Skin::Concrete(0.8));
        // Solid ends; the right one of the front carries the tower.
        for a in [0.0, w.len_m - bay] {
            self.on(w, [a, a + bay], [0.0, DOOR_OUT_M + 0.3], [0.0, SOFFIT_M], Skin::Concrete(0.92));
        }
        self.pane(w, [1.7, 4.0], DOOR_OUT_M + 0.34, [0.2, 3.0], None);
        self.on(w, [1.1, 4.6], [DOOR_OUT_M, DOOR_OUT_M + 1.3], [3.2, 3.6], Skin::Concrete(1.0));
        for k in 1..bays - 1 {
            let a = bay * k as f32;
            let (d0, d1) = (a + 0.75, a + bay - 0.75);
            if doors {
                // The hall behind an open door: dark by day, lamplight at night.
                let mark = [0.55 * self.supply.clamp(0.0, 1.0), WINDOW_MARK_Y];
                self.face(w, [d0, d1], DOOR_OUT_M, [0.0, DOOR_TOP_M], HALL_DARK, Some(mark));
                continue;
            }
            let panes = if self.coarse { 1 } else { 3 };
            let light = (d1 - d0) / panes as f32;
            for n in 0..panes {
                let g = d0 + light * n as f32;
                self.pane(w, [g + 0.12, g + light - 0.12], DOOR_OUT_M, [0.8, DOOR_TOP_M], None);
            }
        }
        for k in 1..bays {
            let a = bay * k as f32;
            self.on(w, [a - 0.7, a + 0.7], [0.0, DOOR_OUT_M + 0.7], [0.0, SOFFIT_M], Skin::Concrete(0.95));
        }
        // Upper floors: sill beam, floor slab and a deep band under the roof, glass behind.
        self.on(w, [0.0, w.len_m], [0.0, 2.6], [SOFFIT_M, 7.4], Skin::Concrete(1.0));
        self.on(w, [0.0, w.len_m], [0.0, 2.4], [9.5, 10.0], Skin::Concrete(0.96));
        self.on(w, [0.0, w.len_m], [0.0, 2.9], [12.2, 16.0], Skin::Concrete(1.04));
        let fins = if self.coarse { bays } else { bays * 2 };
        let step = w.len_m / fins as f32;
        for k in 0..fins {
            let a = step * k as f32;
            for z in [[7.4, 9.5], [10.0, 12.2]] {
                self.pane(w, [a, a + step], GLASS_OUT_M, z, None);
            }
        }
        for k in 0..=fins {
            let a = (step * k as f32).clamp(0.4, w.len_m - 0.4);
            self.on(w, [a - 0.4, a + 0.4], [0.0, 2.5], [7.4, 12.2], Skin::Concrete(0.98));
        }
        self.symbol(w, sign_at(w, bays), SIGN_OUT_M, SIGN_TOP_M, SIGN_PX_M);
        if self.coarse {
            return;
        }
        self.streaks(w, 2.6, SOFFIT_M, 7.4);
        self.streaks(w, 2.9, 12.2, 16.0);
    }

    /// Dark runs where rain comes down the concrete, each of its own width and length.
    fn streaks(&mut self, w: Wall, out: f32, z0: f32, z1: f32) {
        let mut a = 1.0;
        let mut seed = mix64(u64::from(w.origin.x.to_bits()) ^ u64::from((w.origin.y + z0).to_bits()) << 20);
        while a < w.len_m - 1.5 {
            seed = mix64(seed);
            let part = |shift: u32| (seed >> shift & 0xff) as f32 / 255.0;
            let (wide, long) = (0.15 + 0.5 * part(0), (0.35 + 0.6 * part(8)) * (z1 - z0));
            self.on(w, [a, a + wide], [out, out + 0.03], [z1 - long, z1 - 0.02], Skin::Concrete(0.80 + 0.12 * part(16)));
            a += wide + 0.8 + 3.2 * part(24);
        }
    }

    /// The building's symbol, `px` metres to a square, centred at `mid` along the wall.
    fn symbol(&mut self, w: Wall, mid: f32, out: f32, top: f32, px: f32) {
        let (picture, colour) = match self.hall.kind {
            HallKind::FireStation => (FLAME, RED),
            HallKind::RoadDepot => (road_depot_look::ROAD, road_depot_look::AMBER),
        };
        let mark = [self.supply.clamp(0.0, 1.0), SIGN_MARK_Y];
        if self.coarse {
            // One patch of light from far away.
            let half = 2.5 * px;
            self.face(w, [mid - half, mid + half], out, [top - 9.0 * px, top - 2.0 * px], colour, Some(mark));
            return;
        }
        for (r, bits) in picture.iter().enumerate() {
            let z = top - px * (r + 1) as f32;
            let mut col = 0;
            while col < 9 {
                let run = (col..9).take_while(|c| bits & (0b1_0000_0000 >> c) != 0).count();
                if run > 0 {
                    let from = mid + px * (col as f32 - 4.5);
                    self.face(w, [from, from + px * run as f32], out, [z, z + px], colour, Some(mark));
                }
                col += run.max(1);
            }
        }
    }

    /// Closed gable: tall concrete slabs with slits of glass between them.
    fn blank_side(&mut self, w: Wall) {
        const SLIT_M: f32 = 1.4;
        let slabs = (w.len_m / 6.5).round().max(2.0);
        let step = w.len_m / slabs;
        for k in 0..slabs as usize {
            let a = step * k as f32;
            // Every other slab stands forward and reaches a little higher.
            let forward = k % 2 == 1;
            let (out, top) = if forward { (1.7, 16.6) } else { (1.0, 16.0) };
            let end = if k + 1 == slabs as usize { w.len_m } else { a + step - SLIT_M };
            self.on(w, [a, end], [0.0, out], [0.0, top], Skin::Concrete(if forward { 1.0 } else { 0.93 }));
            if k + 1 < slabs as usize {
                for z in [[1.0, 4.6], [5.4, 9.0], [9.8, 13.4]] {
                    self.pane(w, [end, a + step], 0.3, z, None);
                }
                self.on(w, [end, a + step], [0.0, 0.7], [13.4, 16.0], Skin::Concrete(0.85));
            }
        }
        if !self.coarse {
            self.streaks(w, 1.7, 9.0, 16.0);
        }
    }

    /// Gravel behind a parapet, rooflights, the plant room and its louvres.
    fn roof(&mut self) {
        let m = 1.0 / TILE_METRES_GAMEPLAY;
        let (min, max) = (self.hall.min, self.hall.max);
        self.solid(min, max, ROOF_M, ROOF_M + 0.1, Skin::Gravel);
        let rim = 0.9 * m;
        for (a, b) in [
            (min, Vec2::new(max.x, min.y + rim)),
            (Vec2::new(min.x, max.y - rim), max),
            (min, Vec2::new(min.x + rim, max.y)),
            (Vec2::new(max.x - rim, min.y), max),
        ] {
            self.solid(a, b, ROOF_M, 16.0, Skin::Concrete(1.0));
        }
        if self.coarse {
            return;
        }
        let size = (max - min) / m;
        let long_x = size.x >= size.y;
        let (len, deep) = if long_x { (size.x, size.y) } else { (size.y, size.x) };
        let at = |u: f32, v: f32| min + if long_x { Vec2::new(u, v) } else { Vec2::new(v, u) } * m;
        // Two rows of rooflights over the engine hall.
        for row in [0.32, 0.68] {
            for k in 0..5 {
                let (u, v) = (len * (0.12 + 0.105 * k as f32), deep * row);
                self.solid(at(u, v - 1.6), at(u + 3.2, v + 1.6), ROOF_M, 16.1, Skin::Concrete(1.05));
                self.solid(at(u + 0.45, v - 1.15), at(u + 2.75, v + 1.15), 16.1, 16.2, Skin::Flat([0.10, 0.16, 0.20]));
            }
        }
        let (u, v) = (len * 0.68, deep * 0.5);
        self.solid(at(u, v - 5.0), at(u + 7.0, v + 5.0), ROOF_M, 18.4, Skin::Concrete(0.94));
        self.solid(at(u - 0.4, v - 5.4), at(u + 7.4, v + 5.4), 18.4, 18.9, Skin::Concrete(1.05));
        for k in 0..5 {
            let z = 15.7 + 0.45 * k as f32;
            self.solid(at(u - 0.12, v - 3.6), at(u, v + 3.6), z, z + 0.25, Skin::Flat(STEEL));
        }
        for k in 0..3 {
            let v = v - 3.0 + 3.0 * k as f32;
            self.solid(at(u + 2.6, v - 0.5), at(u + 3.6, v + 0.5), 18.9, 20.4, Skin::Flat([0.30, 0.31, 0.32]));
        }
    }

    /// The hose tower on the right corner of `w`.
    fn tower(&mut self, w: Wall) {
        const TOP: f32 = TOWER_TOP_M;
        let ([a0, a1], [back, front]) = tower_plan(w);
        // Four corner piers with a recess between them that holds the ladder slot.
        self.on(w, [a0 + 0.5, a1 - 0.5], [back + 0.5, front - 0.5], [0.0, TOP - 1.0], Skin::Concrete(0.72));
        for a in [a0, a1 - 1.7] {
            for out in [back, front - 1.7] {
                self.on(w, [a, a + 1.7], [out, out + 1.7], [0.0, TOP], Skin::Concrete(1.0));
            }
        }
        for z in [8.0, 14.0, 20.0] {
            self.on(w, [a0 + 0.3, a1 - 0.3], [back + 0.3, front - 0.3], [z, z + 0.7], Skin::Concrete(0.95));
        }
        self.on(w, [a0 - 0.5, a1 + 0.5], [back - 0.5, front + 0.5], [TOP - 1.4, TOP], Skin::Concrete(1.04));
        self.on(w, [a0 - 0.54, a1 + 0.54], [back - 0.54, front + 0.54], [TOP - 1.9, TOP - 1.4], Skin::Flat(RED));
        for z in [[2.0, 7.4], [9.4, 13.4], [15.4, 19.4], [21.4, 24.6]] {
            self.pane(w, [a0 + 2.1, a1 - 2.1], front - 0.44, z, None);
        }
        // Behind the beacon.
        self.on(w, [a0 + 0.9, a0 + 1.14], [back + 0.9, back + 1.14], [TOP, TOP + 5.0], Skin::Flat([0.55, 0.55, 0.53]));
    }
}

/// The four walls: the front with the doors, the back, then the gables.
fn walls(hall: StationHall) -> [Wall; 4] {
    let StationHall { min, max, out, .. } = hall;
    let size = (max - min) * TILE_METRES_GAMEPLAY;
    let south = Wall { origin: min, out: Vec2::NEG_Y, len_m: size.x };
    let north = Wall { origin: max, out: Vec2::Y, len_m: size.x };
    let east = Wall { origin: Vec2::new(max.x, min.y), out: Vec2::X, len_m: size.y };
    let west = Wall { origin: Vec2::new(min.x, max.y), out: Vec2::NEG_X, len_m: size.y };
    if out.y < 0.0 {
        [south, north, east, west]
    } else if out.y > 0.0 {
        [north, south, east, west]
    } else if out.x > 0.0 {
        [east, west, south, north]
    } else {
        [west, east, south, north]
    }
}

/// Where the flame hangs on a door side, and its size.
const SIGN_OUT_M: f32 = 2.97;
const SIGN_TOP_M: f32 = 15.9;
const SIGN_PX_M: f32 = 0.36;

const TOWER_TOP_M: f32 = 27.0;

/// The hose tower along and out of the wall it stands at (m).
fn tower_plan(w: Wall) -> ([f32; 2], [f32; 2]) {
    const WIDE: f32 = 5.6;
    let a0 = w.len_m - WIDE + 1.9;
    ([a0, a0 + WIDE], [-3.0, 3.4])
}

/// Lights on the tower: the beacon in the middle, the four corners (tiles) and the roof (m).
pub(crate) fn tower_lights(hall: StationHall) -> (Vec2, [Vec2; 4], f32) {
    let [front, ..] = walls(hall);
    let ([a0, a1], [o0, o1]) = tower_plan(front);
    let corners = [(a0, o0), (a1, o0), (a1, o1), (a0, o1)].map(|(a, o)| front.at(a, o));
    (front.at((a0 + a1) * 0.5, (o0 + o1) * 0.5), corners, TOWER_TOP_M)
}

/// A door shut, its top edge on the origin: `right` along the wall, metres to display units `k`.
pub(super) fn door_panel(buf: &mut MeshBuf, wide_m: f32, right: Vec3, k: f32) {
    let normal = right.cross(Vec3::Y);
    let mut face = |a: [f32; 2], z: [f32; 2], out: f32, rgb: [f32; 3]| {
        let at = |a: f32, z: f32| right * ((a - 0.5) * wide_m * k) + Vec3::Y * ((z - DOOR_TOP_M) * k) + normal * (out * k);
        buf.quad([at(a[0], z[0]), at(a[1], z[0]), at(a[1], z[1]), at(a[0], z[1])], normal, [Vec2::ZERO; 4], shade(rgb, 1.0, 1.0));
    };
    face([0.0, 1.0], [0.0, DOOR_TOP_M], 0.0, RED);
    for z in [0.9, 1.8, 3.7] {
        face([0.0, 1.0], [z, z + 0.12], 0.04, RED_DARK);
    }
    for n in 0..4 {
        let a = 0.25 * n as f32;
        face([a + 0.04, a + 0.21], [2.6, 3.4], 0.06, GLASS);
    }
}

/// Middle of each door's top edge (tiles), how far up it is (m) and how wide a door is (m).
pub(super) fn door_tops(hall: StationHall) -> (Vec<Vec2>, f32, f32) {
    let (len_m, bays) = hall.front();
    let out = hall.out * ((DOOR_OUT_M + 0.03) / TILE_METRES_GAMEPLAY);
    (hall.doors().iter().map(|d| *d + out).collect(), DOOR_TOP_M, len_m / bays as f32 - 1.5)
}

fn sign_at(w: Wall, bays: usize) -> f32 {
    0.5 * w.len_m / bays as f32
}

/// Middle of each illuminated symbol (tiles, metres up) and the way it faces, for the light it throws.
pub(crate) fn sign_places(hall: StationHall) -> Vec<(Vec2, f32, Vec2)> {
    let [front, back, ..] = walls(hall);
    if hall.kind == HallKind::RoadDepot {
        let sign = road_depot_look::sign(&hall, front.len_m);
        let up = sign.top_m - 0.5 * sign.px_m * road_depot_look::ROAD.len() as f32;
        return vec![(front.at(sign.mid_m, sign.out_m + 0.2), up, front.out)];
    }
    let (_, bays) = hall.front();
    [front, back].map(|w| (w.at(sign_at(w, bays), SIGN_OUT_M + 0.2), SIGN_TOP_M - 0.5 * SIGN_PX_M * FLAME.len() as f32, w.out)).to_vec()
}

/// `lo..hi` cut at the whole numbers inside `min..max`, which are the tile lines.
fn cuts(lo: f32, hi: f32, min: f32, max: f32) -> Vec<f32> {
    let mut at = vec![lo];
    at.extend((min.floor() as i32 + 1..max.ceil() as i32).map(|c| c as f32).filter(|c| *c > lo + 1e-3 && *c < hi - 1e-3));
    at.push(hi);
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(max: Vec2, coarse: bool, stands: &dyn Fn(IVec2) -> bool) -> MeshBuf {
        let mut buf = MeshBuf::default();
        let (concrete, gravel) = (Some([Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]), None);
        let hall = StationHall { min: Vec2::ZERO, max, out: if max.x >= max.y { Vec2::NEG_Y } else { Vec2::X }, ..default() };
        Station { buf: &mut buf, hall, foot: -0.4, lo: 0.0, hi: 0.9375, dim: 1.0, supply: 1.0, concrete, gravel, coarse, stands }.draw();
        buf
    }

    #[test]
    fn a_broken_tile_loses_its_parts_and_the_rest_stays() {
        let size = Vec2::new(3.0, 2.0);
        let whole = station(size, false, &|_| true);
        let hit = station(size, false, &|t| t != IVec2::ZERO);
        assert!(hit.positions.len() < whole.positions.len());
        // Nothing hangs over the broken corner tile, and the far end is untouched.
        assert!(hit.positions.iter().all(|p| p[0] >= 0.99 || -p[2] >= 0.99), "parts over the gap");
        let far = |b: &MeshBuf| b.positions.iter().filter(|p| p[0] > 2.01).count();
        assert_eq!(far(&hit), far(&whole));
    }

    #[test]
    fn windows_and_sign_light_only_with_power() {
        let lit = |supply: f32| {
            let mut buf = MeshBuf::default();
            let stands = |_: IVec2| true;
            let hall = StationHall { min: Vec2::ZERO, max: Vec2::new(3.0, 2.0), out: Vec2::NEG_Y, ..default() };
            Station { buf: &mut buf, hall, foot: -0.4, lo: 0.0, hi: 0.9375, dim: 1.0, supply, concrete: None, gravel: None, coarse: false, stands: &stands }.draw();
            let count = |mark: f32, on: bool| buf.tiles.iter().filter(|t| t[1] == mark && (t[0] > 0.0 || !on)).count();
            (count(WINDOW_MARK_Y, true), count(WINDOW_MARK_Y, false), count(SIGN_MARK_Y, true))
        };
        let (windows, all, sign) = lit(1.0);
        assert!(windows >= 8 && windows * 5 < all, "a few rooms: {windows} of {all}");
        assert!(sign > 0);
        let (windows, _, sign) = lit(0.0);
        assert_eq!((windows, sign), (0, 0));
    }

    #[test]
    fn it_turns_with_its_plot_and_stays_near_it() {
        for size in [Vec2::new(3.0, 2.0), Vec2::new(2.0, 3.0)] {
            let buf = station(size, false, &|_| true);
            for p in &buf.positions {
                assert!(p[0] > -0.25 && p[0] < size.x + 0.25 && -p[2] > -0.25 && -p[2] < size.y + 0.25, "{p:?}");
            }
            assert!(station(size, true, &|_| true).positions.len() * 2 < buf.positions.len(), "less from far away");
        }
    }

    #[test]
    fn every_road_depot_stays_on_its_plot_and_shows_its_sign_only_with_power() {
        for (size, plot, storeys) in [
            (DepotSize::Yard, Vec2::new(2.0, 2.0), 1.0),
            (DepotSize::Small, Vec2::new(3.0, 2.0), 1.0),
            (DepotSize::Medium, Vec2::new(4.0, 3.0), 2.0),
            (DepotSize::Large, Vec2::new(5.0, 4.0), 3.0),
        ] {
            let mid = plot * 0.5;
            for road in [Vec2::new(mid.x, -1.0), Vec2::new(mid.x, plot.y + 1.0), Vec2::new(-1.0, mid.y), Vec2::new(plot.x + 1.0, mid.y)] {
                let hall = StationHall::laid_out(Vec2::ZERO, plot, Some(road), HallModel::RoadDepot(size));
                // The roof stands `storeys` of 3 m above ground at zero.
                let hi = storeys * 0.1875;
                let draw = |supply: f32, coarse: bool| {
                    let mut buf = MeshBuf::default();
                    Station { buf: &mut buf, hall, foot: 0.0, lo: hi - 3.0 * 0.1875, hi, dim: 1.0, supply, concrete: None, gravel: None, coarse, stands: &|_| true }.draw();
                    buf
                };
                let (on, off) = (draw(1.0, false), draw(0.0, false));
                for p in &on.positions {
                    assert!(p[0] > -0.25 && p[0] < plot.x + 0.25 && -p[2] > -0.25 && -p[2] < plot.y + 0.25, "{size:?} {road}: {p:?}");
                    assert!(p[1] > -1e-3, "{size:?} under the ground: {p:?}");
                }
                let sign = |b: &MeshBuf| b.tiles.iter().filter(|t| t[1] == SIGN_MARK_Y && t[0] > 0.0).count();
                assert!(sign(&on) > 0 && sign(&off) == 0);
                assert!(draw(1.0, true).positions.len() < on.positions.len(), "less from far away");
                let (at, up, out) = sign_places(hall)[0];
                assert!(at.cmpge(Vec2::ZERO).all() && at.cmple(plot).all() && up > 0.0 && out == hall.out);
            }
        }
    }
}
