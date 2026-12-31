//! Road depot: a long, low garage of raw shuttered concrete under one heavy roof slab, with a pair
//! of ribbed gravel silos at its end. The sign is a road running away, lit amber with power.

use super::*;

/// Height of the roof in 3 m storeys.
pub(super) const FLOORS: u8 = 3;
const ROOF_M: f32 = 3.0 * FLOORS as f32;
const SLAB_M: [f32; 2] = [6.4, 9.8];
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
pub(super) const SIGN_OUT_M: f32 = 3.05;
pub(super) const SIGN_TOP_M: f32 = 9.5;
pub(super) const SIGN_PX_M: f32 = 0.3;

impl Station<'_> {
    pub(super) fn draw_depot(mut self) {
        let [front, back, side, other] = self.walls();
        self.garage_front(front);
        self.garage_back(back);
        for w in [side, other] {
            self.garage_end(w);
        }
        self.garage_roof();
        self.silos(front);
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
        self.symbol(w, 0.5 * bay, SIGN_OUT_M, SIGN_TOP_M, SIGN_PX_M);
        if !self.coarse {
            self.streaks(w, 2.9, SLAB_M[0] + 0.25, SLAB_M[1]);
        }
    }

    /// Buttresses with a strip of high windows between them.
    fn garage_back(&mut self, w: Wall) {
        let parts = (w.len_m / 6.0).round().max(2.0) as usize;
        let step = w.len_m / parts as f32;
        self.on(w, [0.0, w.len_m], [0.0, 0.8], [0.0, 4.4], Skin::Concrete(0.9));
        for k in 0..parts {
            let a = step * k as f32;
            self.pane(w, [a + 0.6, a + step - 0.6], 0.5, [4.4, SLAB_M[0]], None);
        }
        for k in 0..=parts {
            let a = (step * k as f32).clamp(0.6, w.len_m - 0.6);
            self.on(w, [a - 0.6, a + 0.6], [0.0, 1.7], [0.0, SLAB_M[0]], Skin::Concrete(0.98));
        }
        self.on(w, [0.0, w.len_m], [0.0, 1.9], SLAB_M, Skin::Concrete(1.02));
        if !self.coarse {
            self.streaks(w, 1.9, SLAB_M[0], SLAB_M[1]);
        }
    }

    fn garage_end(&mut self, w: Wall) {
        self.on(w, [0.0, w.len_m], [0.0, 0.9], [0.0, SLAB_M[0]], Skin::Concrete(0.94));
        for k in 1..3 {
            let a = w.len_m * k as f32 / 3.0;
            self.on(w, [a - 0.5, a + 0.5], [0.0, 1.5], [0.0, SLAB_M[0]], Skin::Concrete(1.0));
        }
        self.on(w, [0.0, w.len_m], [0.0, 1.8], SLAB_M, Skin::Concrete(1.02));
        if !self.coarse {
            self.streaks(w, 1.8, SLAB_M[0], SLAB_M[1]);
        }
    }

    fn garage_roof(&mut self) {
        let m = 1.0 / TILE_METRES_GAMEPLAY;
        let (min, max) = (self.hall.min, self.hall.max);
        self.solid(min, max, ROOF_M, ROOF_M + 0.1, Skin::Gravel);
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
            self.solid(at(u - 2.2, deep * 0.2), at(u + 2.2, deep * 0.8), ROOF_M, 10.6, Skin::Concrete(1.05));
            self.solid(at(u - 1.6, deep * 0.26), at(u + 1.6, deep * 0.74), 10.6, 10.7, Skin::Flat([0.10, 0.16, 0.20]));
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
