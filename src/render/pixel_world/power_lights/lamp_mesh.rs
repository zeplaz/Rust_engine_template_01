//! Draws the lamps of [`super::lamp_kinds`]: their parts, glow and the light they throw.
use super::lamp_kinds::{LampFinish, LampMount};
use super::*;

/// The halo lies this far above a head, clear of the housing over it (m).
const HALO_RISE_M: f32 = 0.3;
/// Share of its height a broken lamp keeps.
const STUB: f32 = 0.35;

/// Where a lamp stands or hangs, and which way it looks.
pub(super) struct LampFrame {
    /// Foot of a road lamp; the wall behind a wall lamp.
    pub at: Vec3,
    /// Over the road or off the wall (unit, tile XY).
    pub out: Vec2,
    pub units_per_metre: f32,
}

impl LampFrame {
    /// World place of a point given in metres (out, up, along).
    fn place(&self, p: Vec3) -> Vec3 {
        let flat = self.out * p.x + self.out.perp() * p.z;
        self.at + p3(flat.x, flat.y, p.y) * self.units_per_metre
    }

    /// World direction of the kind's beam, if it has one.
    pub fn beam(&self, kind: &LampKind) -> Option<Vec3> {
        kind.beam.map(|b| (p3(self.out.x, self.out.y, 0.0) * b.out + Vec3::Y * b.up).normalize_or(Vec3::NEG_Y))
    }
}

fn finish_colour(finish: LampFinish) -> [f32; 4] {
    match finish {
        LampFinish::Steel => [0.30, 0.30, 0.32, 1.0],
        LampFinish::Concrete => [0.52, 0.51, 0.48, 1.0],
        LampFinish::Dark | LampFinish::Lit => [0.10, 0.10, 0.11, 1.0],
    }
}

/// An upright block between two corners, four-sided or round, without an underside.
fn push_block(buf: &mut MeshBuf, frame: &LampFrame, lo: Vec3, hi: Vec3, round: bool, col: [f32; 4]) {
    let (mid, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5);
    let ring: Vec<Vec2> = if round {
        (0..8).map(|i| Vec2::from_angle((i as f32 + 0.5) * std::f32::consts::FRAC_PI_4) * half.x).collect()
    } else {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, z)| Vec2::new(x * half.x, z * half.z)).to_vec()
    };
    let at = |q: Vec2, y: f32| frame.place(Vec3::new(mid.x + q.x, y, mid.z + q.y));
    let uv = [Vec2::ZERO; 4];
    for i in (1..ring.len() - 1).step_by(2) {
        buf.quad([ring[0], ring[i], ring[i + 1], ring[i + 2]].map(|q| at(q, hi.y)), Vec3::Y, uv, col);
    }
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        // Across the side, not towards its middle: a long box has sides far off centre.
        let side = -(b - a).perp();
        let normal = (at(side, lo.y) - at(Vec2::ZERO, lo.y)).normalize_or_zero();
        buf.quad([at(a, lo.y), at(b, lo.y), at(b, hi.y), at(a, hi.y)], normal, uv, col);
    }
}

/// The body of a lamp, with its lit parts in `bulb`.
pub(super) fn push_shape(bufs: &mut LampBufs, kind: &LampKind, frame: &LampFrame, fixture: StreetLampFixture, bulb: [f32; 4]) {
    let cut = if fixture == StreetLampFixture::Stub { kind.height_m() * STUB } else { f32::INFINITY };
    for part in &kind.parts {
        let (lo, mut hi) = part.bounds();
        if lo.y >= cut {
            continue;
        }
        hi.y = hi.y.min(cut);
        let (buf, col) = match (part.finish(), fixture) {
            (LampFinish::Lit, _) => (&mut bufs.bulbs, bulb),
            (_, StreetLampFixture::BurntOut) => (&mut bufs.posts, [0.16, 0.13, 0.11, 1.0]),
            (finish, _) => (&mut bufs.posts, finish_colour(finish)),
        };
        push_block(buf, frame, lo, hi, matches!(part, lamp_kinds::LampPart::Round { .. }), col);
    }
}

/// One road lamp of a kind: shape, halo at each head, light pool and the light it asks for.
pub(super) fn push_road_lamp(
    bufs: &mut LampBufs,
    lit: &mut Vec<LampAnchor>,
    kind: &'static LampKind,
    frame: &LampFrame,
    fixture: StreetLampFixture,
    look: LampLook,
    level: f32,
) {
    push_shape(bufs, kind, frame, fixture, look.bulb);
    let (Some([r, g, b, _]), LampMount::Road { heads, .. }) = (look.glow, &kind.mount) else { return };
    let heads: Vec<Vec3> = heads.iter().map(|h| Vec3::from_array(*h)).collect();
    let Some(&first) = heads.first() else { return };
    let m = kind.size.measures();
    for head in &heads {
        let halo = frame.place(*head + Vec3::Y * HALO_RISE_M);
        push_glow_disc(&mut bufs.glow, halo, Vec3::X, Vec3::Z, m.halo_r * kind.glow, [r, g, b, 0.8]);
    }
    let middle = frame.place(heads.iter().sum::<Vec3>() / heads.len() as f32);
    push_pool(&mut bufs.glow, Vec2::new(middle.x, -middle.z), frame.at.y, m.pool_r * kind.reach, [r, g, b, 0.30]);
    if kind.size.throws_light() {
        lit.push(LampAnchor {
            // One head, not the middle of them: the post stands there.
            pos: frame.place(first),
            building: false,
            warning: false,
            size: kind.size,
            level,
            facing: frame.beam(kind),
            authored: None,
            tint: look.glow,
            kind: Some(kind),
            group: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bufs() -> LampBufs {
        LampBufs { posts: MeshBuf::default(), bulbs: MeshBuf::default(), glow: MeshBuf::default(), warning: MeshBuf::default() }
    }

    fn top(buf: &MeshBuf) -> f32 {
        buf.positions.iter().map(|p| p[1]).fold(0.0, f32::max)
    }

    #[test]
    fn every_road_kind_stands_shines_and_breaks() {
        let frame = LampFrame { at: Vec3::new(3.0, 1.0, -4.0), out: Vec2::X, units_per_metre: 1.0 / 16.0 };
        for kind in lamp_table().kinds.iter().filter(|k| !k.on_wall()) {
            let drawn = |fixture: StreetLampFixture, state| {
                let (mut b, mut lit) = (bufs(), Vec::new());
                push_road_lamp(&mut b, &mut lit, kind, &frame, fixture, street_lamp_look(false, state, LAMP_WARM), 1.0);
                (b, lit)
            };
            let (on, lit) = drawn(StreetLampFixture::Standing, PowerLightState::Powered);
            assert!(!on.glow.is_empty(), "{}", kind.id);
            assert!((top(&on.posts).max(top(&on.bulbs)) - 1.0 - kind.height_m() / 16.0).abs() < 1e-4, "{}", kind.id);
            assert_eq!(lit.len(), usize::from(kind.size.throws_light()), "{}", kind.id);
            let (off, dark) = drawn(StreetLampFixture::Standing, PowerLightState::Unpowered);
            assert!(off.glow.is_empty() && dark.is_empty(), "{}", kind.id);
            let (stub, _) = drawn(StreetLampFixture::Stub, PowerLightState::Dark);
            assert!(top(&stub.posts) < top(&on.posts), "{}", kind.id);
        }
    }

    #[test]
    fn a_lamp_reaches_over_the_road_whichever_way_it_runs() {
        let kind = lamp_table().kind("main_road").expect("main road lamp");
        for out in [Vec2::X, Vec2::NEG_Y, Vec2::new(0.6, 0.8)] {
            let frame = LampFrame { at: Vec3::ZERO, out, units_per_metre: 1.0 };
            let (mut b, mut lit) = (bufs(), Vec::new());
            push_road_lamp(&mut b, &mut lit, kind, &frame, StreetLampFixture::Standing, lamp_look(false, PowerLightState::Powered), 1.0);
            let pos = lit[0].pos;
            assert!(Vec2::new(pos.x, -pos.z).dot(out) > 1.5);
            assert!(lit[0].facing.is_some_and(|d| d.y < -0.9 && Vec2::new(d.x, -d.z).dot(out) > 0.0));
            for (p, n) in b.posts.positions.iter().zip(&b.posts.normals) {
                assert!(Vec3::from_array(*n).is_normalized() && Vec3::from_array(*p).is_finite());
            }
        }
    }

    #[test]
    fn a_block_shows_its_sides_outward() {
        let frame = LampFrame { at: Vec3::ZERO, out: Vec2::new(0.6, 0.8), units_per_metre: 1.0 };
        for round in [false, true] {
            let mut buf = MeshBuf::default();
            push_block(&mut buf, &frame, Vec3::new(-2.0, 0.0, -2.0), Vec3::new(2.0, 1.0, 2.0), round, LAMP_OFF);
            for (p, n) in buf.positions.iter().zip(&buf.normals) {
                let (p, n) = (Vec3::from_array(*p), Vec3::from_array(*n));
                assert!(n == Vec3::Y || p.with_y(0.0).dot(n) > 1.0, "{p} {n}");
            }
        }
    }
}
