//! Road depots. The large one is a long, low garage of raw shuttered concrete under one heavy roof
//! slab, with a pair of ribbed gravel silos at its end. The medium one is a workshop of the same
//! concrete with two doors and open bays of gravel and sand. The small one is a pair of old containers
//! with a tarpaulin shelter, behind a fence of whatever panels were left over. The smallest is bare
//! ground between marker posts with a bank of earth the grader left. The sign of all of them is a road running away, lit amber with power.

use super::*;

/// Height of the roof in 3 m storeys.
pub(super) const fn floors(size: DepotSize) -> u8 {
    match size {
        DepotSize::Yard | DepotSize::Small => 1,
        DepotSize::Medium => 2,
        DepotSize::Large => 3,
    }
}

const ROOF_M: f32 = 9.0;
const SLAB_M: [f32; 2] = [6.4, 9.8];
const WORKSHOP_ROOF_M: f32 = 6.0;
const WORKSHOP_SLAB_M: [f32; 2] = [4.9, 7.0];
const WORKSHOP_DOOR_M: f32 = 4.4;
const SILO_TOP_M: f32 = 16.5;
const DOOR_M: f32 = 5.2;
const OCHRE: [f32; 3] = [0.42, 0.24, 0.05];
const OCHRE_DARK: [f32; 3] = [0.26, 0.14, 0.03];
pub(super) const AMBER: [f32; 3] = [0.62, 0.30, 0.025];

/// A road running away to the horizon with its centre line, nine columns, top row first.
pub(super) const ROAD: [u16; 10] = [
    0b000111000, 0b000101000, 0b001111100, 0b001101100, 0b001101100, 0b011111110, 0b011101110, 0b011101110, 0b111101111,
    0b111111111,
];

const TEAL: [f32; 3] = [0.10, 0.23, 0.24];
const RUST: [f32; 3] = [0.30, 0.12, 0.05];
const TIN: [f32; 3] = [0.30, 0.31, 0.31];
const WOOD: [f32; 3] = [0.27, 0.18, 0.10];
const TARP: [f32; 3] = [0.07, 0.17, 0.34];
const TARP_PATCH: [f32; 3] = [0.33, 0.27, 0.13];
const SACKING: [f32; 3] = [0.42, 0.36, 0.25];
const EARTH: [f32; 3] = [0.25, 0.17, 0.10];
const CHALK: [f32; 3] = [0.62, 0.60, 0.54];
const SAND: [f32; 3] = [0.48, 0.38, 0.22];
/// What the fence of a small depot is patched with.
const PANELS: [[f32; 3]; 6] = [TIN, WOOD, [0.16, 0.25, 0.15], TIN, [0.36, 0.20, 0.10], [0.20, 0.25, 0.31]];

/// Where the sign hangs on the front (m) and the size of one square of it.
pub(super) struct DepotSign {
    pub mid_m: f32,
    pub out_m: f32,
    pub top_m: f32,
    pub px_m: f32,
}

/// The sign of a depot whose front is `len_m` long.
pub(super) fn sign(hall: &StationHall, len_m: f32) -> DepotSign {
    match hall.size {
        DepotSize::Yard => DepotSign { mid_m: 1.25, out_m: 0.36, top_m: 3.2, px_m: 0.22 },
        DepotSize::Small => DepotSign { mid_m: 0.36 * len_m, out_m: 0.17, top_m: 5.6, px_m: 0.22 },
        DepotSize::Medium => DepotSign { mid_m: 2.8, out_m: 2.75, top_m: 8.3, px_m: 0.3 },
        DepotSize::Large => {
            let (_, parts) = hall.front();
            DepotSign { mid_m: 0.5 * len_m / parts as f32, out_m: 3.05, top_m: 9.5, px_m: 0.3 }
        }
    }
}

impl Station<'_> {
    pub(super) fn draw_depot(mut self) {
        let [front, back, side, other] = self.walls();
        self.garage_front(front);
        self.garage_back(back, SLAB_M);
        for w in [side, other] {
            self.garage_end(w, SLAB_M);
        }
        self.garage_roof(ROOF_M);
        self.silos(front);
    }

    pub(super) fn draw_workshop(mut self) {
        let [front, back, side, other] = self.walls();
        self.workshop_front(front);
        self.garage_back(back, WORKSHOP_SLAB_M);
        for w in [side, other] {
            self.garage_end(w, WORKSHOP_SLAB_M);
        }
        self.garage_roof(WORKSHOP_ROOF_M);
        self.material_bays(front);
    }

    /// Everything of the small depot is measured from its front; behind it `out` is negative.
    pub(super) fn draw_roadside(mut self) {
        let [front, ..] = self.walls();
        let back = -self.deep_m();
        let shelter = 0.5 * front.len_m;
        self.containers(front, shelter, back);
        self.shelter(front, shelter, back);
        let plot = self.plot_front_m(front);
        self.pipes_and_gravel([front.len_m, plot], front, back);
        // To the end of the tile row the building stands in; the yard begins there.
        let row = back + TILE_METRES_GAMEPLAY - 0.2;
        self.fence(front, [front.len_m + 0.5, plot - 0.2], back + 0.15, true);
        self.fence(front, [back + 0.3, row], plot - 0.3, false);
        self.fence(front, [0.7, row], 0.15, false);
    }

    /// The sign on two posts at the back corner, marker posts round the ground and, along the back,
    /// the bank of earth pushed off it.
    pub(super) fn draw_yard(mut self) {
        let [w, ..] = self.walls();
        let back = -self.deep_m();
        let plot = self.plot_front_m(w);
        let front = back + plot;
        self.on(w, [-0.2, 0.52], [back - 0.2, 0.2], [0.0, 3.3], Skin::Flat(WOOD));
        self.on(w, [2.2, 2.5], [-0.1, 0.2], [0.0, 3.3], Skin::Flat(WOOD));
        self.on(w, [0.0, 2.5], [0.2, 0.3], [0.85, 3.35], Skin::Flat(STEEL));
        self.sign_board(w);
        for [a, out] in [[0.5 * plot, back], [plot, back], [0.0, 0.5 * front], [plot, 0.5 * front], [0.0, front], [plot, front]] {
            let (a, out) = (a.clamp(0.2, plot - 0.2), out.clamp(back + 0.2, front - 0.2));
            self.on(w, [a - 0.15, a + 0.15], [out - 0.15, out + 0.15], [0.0, 1.0], Skin::Flat(WOOD));
            self.on(w, [a - 0.17, a + 0.17], [out - 0.17, out + 0.17], [1.0, 1.35], Skin::Flat(CHALK));
        }
        let lumps = if self.coarse { 1 } else { 6 };
        let step = (plot - 5.0) / lumps as f32;
        for k in 0..lumps {
            let a = 3.6 + step * k as f32;
            let part = (mix64(k as u64 + 7) & 0xff) as f32 / 255.0;
            self.on(w, [a, a + step], [back + 0.5, back + 1.7 + 0.5 * part], [0.0, 0.3 + 0.15 * part], Skin::Flat(EARTH));
            self.on(w, [a + 0.3, a + step - 0.3], [back + 0.7, back + 1.4], [0.0, 0.55 + 0.25 * part], Skin::Flat(EARTH));
        }
    }

    /// Depth of the building (m).
    fn deep_m(&self) -> f32 {
        (self.hall.max - self.hall.min).dot(self.hall.out.abs()) * TILE_METRES_GAMEPLAY
    }

    /// Length of the plot's front (m), of which the building takes a share.
    fn plot_front_m(&self, w: Wall) -> f32 {
        w.len_m / self.hall.size.hall_share()
    }

    fn sign_board(&mut self, w: Wall) {
        let s = sign(&self.hall, w.len_m);
        self.symbol(w, s.mid_m, s.out_m, s.top_m, s.px_m);
    }

    /// Two old containers back to back: the office in front, the store behind it.
    fn containers(&mut self, w: Wall, end: f32, back: f32) {
        let half = 0.5 * back;
        self.on(w, [-0.2, end], [half, 0.2], [0.0, 3.1], Skin::Flat(TEAL));
        self.on(w, [-0.2, end], [back - 0.2, half], [0.0, 3.25], Skin::Flat(RUST));
        let s = sign(&self.hall, w.len_m);
        let board = 5.4 * s.px_m;
        self.on(w, [s.mid_m - board, s.mid_m + board], [-0.05, s.out_m - 0.05], [3.1, s.top_m + 0.2], Skin::Flat(STEEL));
        self.sign_board(w);
        if self.coarse {
            return;
        }
        let ribs = (end / 1.1).floor() as usize;
        for k in 0..ribs {
            let a = 0.2 + 1.1 * k as f32;
            self.on(w, [a, a + 0.3], [0.2, 0.27], [0.15, 2.95], Skin::Flat(TEAL.map(|c| c * 0.8)));
            self.on(w, [a, a + 0.3], [back - 0.27, back - 0.2], [0.15, 3.1], Skin::Flat(RUST.map(|c| c * 0.8)));
        }
        // Door with a step and a tin roof over it, and one window.
        self.on(w, [0.9, 2.1], [0.2, 0.3], [0.2, 2.4], Skin::Flat(SACKING));
        self.on(w, [0.8, 2.2], [0.2, 1.0], [0.0, 0.2], Skin::Flat(WOOD));
        self.on(w, [0.6, 2.4], [0.2, 1.3], [2.55, 2.65], Skin::Flat(TIN));
        self.on(w, [2.9, 5.1], [0.2, 0.3], [0.9, 2.3], Skin::Flat(TIN));
        self.pane(w, [3.05, 4.95], 0.34, [1.05, 2.15], None);
        // A sheet nailed over a leak, and the stove pipe.
        self.on(w, [1.0, 3.6], [0.8 * half, 0.3 * half], [3.1, 3.17], Skin::Flat(OCHRE));
        self.on(w, [1.2, 1.55], [1.6 * half, 1.6 * half + 0.35], [3.25, 5.0], Skin::Flat(STEEL));
        self.on(w, [1.05, 1.7], [1.6 * half - 0.15, 1.6 * half + 0.5], [5.0, 5.12], Skin::Flat(TIN));
    }

    /// A lean-to of tin under a tarpaulin that comes down to the front in three folds.
    fn shelter(&mut self, w: Wall, from: f32, back: f32) {
        let end = w.len_m;
        self.on(w, [from, end + 0.2], [back - 0.2, 0.2], [0.0, 3.05], Skin::Flat(TIN));
        self.face(w, [from + 0.4, end - 0.2], 0.24, [0.0, 2.8], HALL_DARK, None);
        for (out, z) in [([back - 0.4, 0.45 * back], 4.1), ([0.45 * back, 1.2], 3.75), ([1.2, 4.4], 3.4)] {
            self.on(w, [from + 0.1, end + 0.4], out, [z - 0.37, z], Skin::Flat(TARP));
        }
        for a in [from + 0.3, end] {
            self.on(w, [a, a + 0.2], [4.0, 4.2], [0.0, 3.1], Skin::Flat(WOOD));
            self.on(w, [a, a + 0.2], [back, back + 0.2], [3.05, 3.8], Skin::Flat(WOOD));
        }
        if self.coarse {
            return;
        }
        self.on(w, [from + 1.6, from + 3.8], [0.35 * back, 0.6], [3.75, 3.8], Skin::Flat(TARP_PATCH));
        self.on(w, [end - 2.2, end - 0.9], [2.0, 3.4], [3.4, 3.45], Skin::Flat(TARP_PATCH));
        for (k, rgb) in [RUST, TARP, OCHRE].into_iter().enumerate() {
            let a = from + 1.2 + 1.0 * k as f32;
            self.on(w, [a, a + 0.7], [1.0, 1.7], [0.0, 1.0], Skin::Flat(rgb));
        }
        self.on(w, [end - 3.0, end - 0.8], [0.8, 2.6], [0.0, 0.25], Skin::Flat(WOOD));
        self.on(w, [end - 2.8, end - 1.0], [1.0, 2.4], [0.25, 1.2], Skin::Flat(SACKING));
    }

    /// Open ground beside the containers: a stack of concrete pipes and a heap of gravel.
    fn pipes_and_gravel(&mut self, [from, to]: [f32; 2], w: Wall, back: f32) {
        for (row, count) in [(0, 3), (1, 2)] {
            for k in 0..count {
                let out = back + 1.0 + 0.8 * k as f32 + 0.4 * row as f32;
                let z = 0.7 * row as f32;
                self.on(w, [from + 1.8, to - 2.0], [out, out + 0.68], [z, z + 0.68], Skin::Concrete(1.0 - 0.06 * k as f32));
            }
        }
        let mid = from.midpoint(to);
        for (wide, deep, z) in [(3.6, 2.8, 0.7), (2.6, 1.9, 1.4), (1.4, 1.0, 2.0)] {
            self.on(w, [mid - wide, mid + wide], [4.6 - deep, 4.6 + deep], [0.0, z], Skin::Gravel);
        }
    }

    /// Leftover panels between posts, each of its own colour and height. The run goes along the front
    /// (`along`) at `at` metres out of it, or out of the front at `at` metres along it.
    fn fence(&mut self, w: Wall, [from, to]: [f32; 2], at: f32, along: bool) {
        let count = ((to - from) / if self.coarse { 9.0 } else { 2.4 }).round().max(1.0) as usize;
        let step = (to - from) / count as f32;
        for k in 0..count {
            let p = from + step * k as f32;
            let look = mix64(k as u64 + 1 ^ u64::from(at.to_bits()) << 8);
            let rgb = PANELS[(look % PANELS.len() as u64) as usize];
            let top = 1.7 + 0.6 * (look >> 16 & 0xff) as f32 / 255.0;
            let mut part = |run: [f32; 2], thick: [f32; 2], z: [f32; 2], rgb: [f32; 3]| {
                let (a, out) = if along { (run, thick) } else { (thick, run) };
                self.on(w, a, out, z, Skin::Flat(rgb));
            };
            part([p + 0.06, p + step - 0.02], [at, at + 0.1], [0.12, top], rgb);
            part([p - 0.06, p + 0.06], [at - 0.03, at + 0.13], [0.0, 2.35], WOOD);
        }
    }

    /// Two wide doors, one of them open, and a raised panel of concrete that carries the sign.
    fn workshop_front(&mut self, w: Wall) {
        let len = w.len_m;
        let wide = len / 6.0;
        let doors = [0.4, 0.7].map(|mid| [mid * len - 0.5 * wide, mid * len + 0.5 * wide]);
        let [lintel, top] = WORKSHOP_SLAB_M;
        for a in [[0.0, doors[0][0]], [doors[0][1], doors[1][0]], [doors[1][1], len]] {
            self.on(w, a, [0.0, 1.6], [0.0, lintel], Skin::Concrete(0.94));
        }
        self.on(w, [0.0, len], [0.0, 1.6], [WORKSHOP_DOOR_M, lintel], Skin::Concrete(0.86));
        self.pane(w, [1.0, doors[0][0] - 1.4], 1.65, [1.1, 3.0], None);
        self.pane(w, [doors[1][1] + 1.2, len - 1.0], 1.65, [1.1, 3.0], None);
        self.face(w, doors[0], 1.0, [0.0, WORKSHOP_DOOR_M], OCHRE, None);
        let mark = [0.55 * self.supply.clamp(0.0, 1.0), WINDOW_MARK_Y];
        self.face(w, doors[1], 1.0, [0.0, WORKSHOP_DOOR_M], HALL_DARK, Some(mark));
        self.on(w, [0.0, len], [0.0, 2.6], WORKSHOP_SLAB_M, Skin::Concrete(1.04));
        self.on(w, [0.0, len], [0.0, 2.65], [lintel, lintel + 0.2], Skin::Flat(OCHRE_DARK));
        self.on(w, [0.6, 5.0], [0.0, 2.7], [lintel, 8.6], Skin::Concrete(1.0));
        self.sign_board(w);
        if self.coarse {
            return;
        }
        for z in [0.9, 1.8, 2.7, 3.6] {
            self.face(w, doors[0], 1.04, [z, z + 0.14], OCHRE_DARK, None);
        }
        // Bollards keep trucks off the piers.
        for a in doors.into_iter().flatten() {
            self.on(w, [a - 0.2, a + 0.2], [2.2, 2.6], [0.0, 1.0], Skin::Flat(OCHRE));
        }
        self.streaks(w, 2.6, lintel + 0.2, top);
    }

    /// Gravel and sand between concrete walls on the rest of the plot's front.
    fn material_bays(&mut self, w: Wall) {
        let (from, to) = (w.len_m + 2.2, self.plot_front_m(w) - 0.4);
        let back = -self.deep_m();
        self.on(w, [from, to], [back + 0.3, -1.0], [0.0, 0.12], Skin::Concrete(0.85));
        self.on(w, [from, to], [back + 0.3, back + 0.9], [0.0, 3.0], Skin::Concrete(0.95));
        let wide = (to - from - 0.5) / 2.0;
        for k in 0..3 {
            let a = from + wide * k as f32;
            self.on(w, [a, a + 0.5], [back + 0.9, -3.0], [0.0, 2.6], Skin::Concrete(1.0));
        }
        for (k, skin) in [Skin::Gravel, Skin::Flat(SAND)].into_iter().enumerate() {
            let (a0, a1) = (from + wide * k as f32 + 0.5, from + wide * (k + 1) as f32);
            for (inset, front, z) in [(0.0, -4.4, 0.8), (0.3, -6.2, 1.5), (0.8, -8.2, 2.1)] {
                self.on(w, [a0 + inset, a1 - inset], [back + 0.9, front], [0.0, z], skin);
            }
        }
    }

    /// Parts of the front: the sign's panel first, the silos last, garage doors between.
    fn garage_front(&mut self, w: Wall) {
        let (_, parts) = self.hall.front();
        let bay = w.len_m / parts as f32;
        self.on(w, [0.0, bay], [0.0, 1.6], [0.0, SLAB_M[0]], Skin::Concrete(0.93));
        self.pane(w, [0.9, bay - 1.2], 1.65, [1.0, 3.2], None);
        for k in 1..parts - 1 {
            let a = bay * k as f32;
            let (d0, d1) = (a + 0.7, a + bay - 0.7);
            self.on(w, [a - 0.6, a + 0.6], [0.0, 2.0], [0.0, SLAB_M[0]], Skin::Concrete(0.96));
            self.on(w, [a, a + bay], [0.0, 1.0], [DOOR_M, SLAB_M[0]], Skin::Concrete(0.8));
            // Every third door stands open on the dark garage.
            if k % 3 == 2 {
                let mark = [0.55 * self.supply.clamp(0.0, 1.0), WINDOW_MARK_Y];
                self.face(w, [d0, d1], 1.0, [0.0, DOOR_M], HALL_DARK, Some(mark));
                continue;
            }
            self.face(w, [d0, d1], 1.0, [0.0, DOOR_M], OCHRE, None);
            if !self.coarse {
                for z in [1.0, 2.0, 3.0, 4.0] {
                    self.face(w, [d0, d1], 1.04, [z, z + 0.14], OCHRE_DARK, None);
                }
            }
        }
        // The roof slab reaches far over the doors.
        self.on(w, [0.0, w.len_m], [0.0, 2.9], SLAB_M, Skin::Concrete(1.04));
        self.on(w, [0.0, w.len_m], [0.0, 2.95], [SLAB_M[0], SLAB_M[0] + 0.25], Skin::Flat(OCHRE_DARK));
        self.sign_board(w);
        if !self.coarse {
            self.streaks(w, 2.9, SLAB_M[0] + 0.25, SLAB_M[1]);
        }
    }

    /// Buttresses with a strip of high windows between them.
    fn garage_back(&mut self, w: Wall, slab: [f32; 2]) {
        let parts = (w.len_m / 6.0).round().max(2.0) as usize;
        let step = w.len_m / parts as f32;
        self.on(w, [0.0, w.len_m], [0.0, 0.8], [0.0, slab[0] - 2.0], Skin::Concrete(0.9));
        for k in 0..parts {
            let a = step * k as f32;
            self.pane(w, [a + 0.6, a + step - 0.6], 0.5, [slab[0] - 2.0, slab[0]], None);
        }
        for k in 0..=parts {
            let a = (step * k as f32).clamp(0.6, w.len_m - 0.6);
            self.on(w, [a - 0.6, a + 0.6], [0.0, 1.7], [0.0, slab[0]], Skin::Concrete(0.98));
        }
        self.on(w, [0.0, w.len_m], [0.0, 1.9], slab, Skin::Concrete(1.02));
        if !self.coarse {
            self.streaks(w, 1.9, slab[0], slab[1]);
        }
    }

    fn garage_end(&mut self, w: Wall, slab: [f32; 2]) {
        self.on(w, [0.0, w.len_m], [0.0, 0.9], [0.0, slab[0]], Skin::Concrete(0.94));
        for k in 1..3 {
            let a = w.len_m * k as f32 / 3.0;
            self.on(w, [a - 0.5, a + 0.5], [0.0, 1.5], [0.0, slab[0]], Skin::Concrete(1.0));
        }
        self.on(w, [0.0, w.len_m], [0.0, 1.8], slab, Skin::Concrete(1.02));
        if !self.coarse {
            self.streaks(w, 1.8, slab[0], slab[1]);
        }
    }

    fn garage_roof(&mut self, roof: f32) {
        let m = 1.0 / TILE_METRES_GAMEPLAY;
        let (min, max) = (self.hall.min, self.hall.max);
        self.solid(min, max, roof, roof + 0.1, Skin::Gravel);
        if self.coarse {
            return;
        }
        let size = (max - min) / m;
        let long_x = size.x >= size.y;
        let (len, deep) = if long_x { (size.x, size.y) } else { (size.y, size.x) };
        let at = |u: f32, v: f32| min + if long_x { Vec2::new(u, v) } else { Vec2::new(v, u) } * m;
        // Raised rooflights across the garage, one to every other bay.
        let lights = (len / 14.0).floor().max(1.0) as usize;
        for k in 0..lights {
            let u = len * (k as f32 + 0.5) / lights as f32;
            self.solid(at(u - 2.2, deep * 0.2), at(u + 2.2, deep * 0.8), roof, roof + 1.6, Skin::Concrete(1.05));
            self.solid(at(u - 1.6, deep * 0.26), at(u + 1.6, deep * 0.74), roof + 1.6, roof + 1.7, Skin::Flat([0.10, 0.16, 0.20]));
        }
    }

    /// Two silos over the last bay, ribbed, with a loading chute each and a walkway on top.
    fn silos(&mut self, w: Wall) {
        let (_, parts) = self.hall.front();
        let bay = w.len_m / parts as f32;
        let a0 = w.len_m - bay;
        self.on(w, [a0, w.len_m], [0.0, 1.2], [0.0, 3.6], Skin::Concrete(0.7));
        for k in 0..2 {
            // One behind the other, so both show over the roof.
            let (o0, o1) = (3.4 - 7.2 * k as f32 - 6.6, 3.4 - 7.2 * k as f32);
            let (a, b) = (a0 + 0.3, w.len_m + 0.3);
            // An eight-sided drum out of two boxes.
            self.on(w, [a + 1.2, b - 1.2], [o0, o1], [3.6, SILO_TOP_M], Skin::Concrete(0.98));
            self.on(w, [a, b], [o0 + 1.2, o1 - 1.2], [3.6, SILO_TOP_M], Skin::Concrete(1.0));
            for z in [6.0, 10.0, 14.0] {
                self.on(w, [a - 0.12, b + 0.12], [o0 + 1.1, o1 - 1.1], [z, z + 0.35], Skin::Flat(STEEL));
            }
            self.on(w, [a + 0.6, b - 0.6], [o0 + 0.6, o1 - 0.6], [SILO_TOP_M, SILO_TOP_M + 0.6], Skin::Concrete(1.06));
        }
        for a in [a0 + 0.3, w.len_m - 0.8] {
            self.on(w, [a, a + 0.8], [2.2, 3.0], [0.0, 3.6], Skin::Concrete(0.95));
        }
        self.on(w, [a0 + 0.4 * bay, a0 + 0.6 * bay], [1.4, 2.6], [2.8, 3.6], Skin::Flat(STEEL));
    }
}
