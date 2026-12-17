//! Shared geometry for picking and the site mesh. Local coordinates are 4 m bays.
use super::super::studio_package::{yard_hash, Bay, PropKind, PropModule, YardCell, YardFill};
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) struct Facade<'a> {
    pub package: &'a StudioPackage,
    /// Prop hint -> registry module (book-wide); a missing hint draws the proxy look.
    props: &'a BTreeMap<String, PropModule>,
    origin: Vec2,
    turns: u8,
    mirror: bool,
    lo: f32,
    ground: f32,
    storey: f32,
    /// Display units per metre (vertical); horizontal is one unit per 16 m tile.
    upm: f32,
    atlas_side: f32,
}
/// Horizontal display units per metre (tile = 16 m, validated by the package loader).
const TILE_PER_M: f32 = 1.0 / 16.0;
/// Courtyard deck lift over grade (z-fight clearance), metres.
const YARD_LIFT_M: f32 = 0.08;
/// Pool water sits this far below the coping top, metres.
const POOL_DEPTH_M: f32 = 0.4;
/// Pool coping width, metres.
const POOL_COPING_M: f32 = 0.5;
const GRASS_RGB: [f32; 3] = [0.30, 0.46, 0.22];
const PAVED_RGB: [f32; 3] = [0.52, 0.52, 0.5];
const COPING_RGB: [f32; 3] = [0.66, 0.65, 0.61];
const WATER_RGB: [f32; 3] = [0.16, 0.38, 0.5];
const TRUNK_RGB: [f32; 3] = [0.36, 0.26, 0.17];
const CANOPY_RGB: [f32; 3] = [0.2, 0.4, 0.17];
/// Bay edge, metres (local bay units are 4 m).
const BAY_M: f32 = 4.0;
const PROP_DARK_RGB: [f32; 3] = [0.16, 0.16, 0.17];
const BUSHING_RGB: [f32; 3] = [0.52, 0.36, 0.24];
/// Proxy body colour per kind when the registry has no module for the hint.
fn proxy_rgb(kind: PropKind) -> [f32; 3] {
    match kind {
        PropKind::Smokestack => [0.47, 0.36, 0.3],
        PropKind::Vent => [0.55, 0.57, 0.58],
        PropKind::Tank => [0.66, 0.66, 0.62],
        PropKind::Transformer => [0.42, 0.45, 0.4],
        PropKind::Ac => [0.72, 0.73, 0.72],
        PropKind::Generic => [0.5, 0.5, 0.5],
    }
}
/// One box of a prop: centre offset and half extents in metres (local bay frame), height span
/// in metres above the roof, and whether it takes the body or the dark trim colour.
type PropPart = ([f32; 2], [f32; 2], [f32; 2], bool);
/// Silhouette in metres, centred on the bay; every part stays within +-2 m (inside the bay).
fn prop_parts(kind: PropKind) -> Vec<PropPart> {
    match kind {
        // Tall column on a plinth with a dark cap band.
        PropKind::Smokestack => vec![
            ([0., 0.], [0.9, 0.9], [0., 1.0], true),
            ([0., 0.], [0.6, 0.6], [1.0, 8.6], true),
            ([0., 0.], [0.7, 0.7], [8.6, 9.0], false),
        ],
        // Small box with a wider hood.
        PropKind::Vent => vec![
            ([0., 0.], [0.5, 0.5], [0., 0.9], true),
            ([0., 0.], [0.65, 0.65], [0.9, 1.1], false),
        ],
        // Squat column: two crossed boxes read as an octagon, plus a hatch.
        PropKind::Tank => vec![
            ([0., 0.], [1.3, 0.9], [0., 2.4], true),
            ([0., 0.], [0.9, 1.3], [0., 2.4], true),
            ([0., 0.], [0.25, 0.25], [2.4, 2.6], false),
        ],
        // Box with cooling fins across its long sides and three bushings on top.
        PropKind::Transformer => {
            let mut parts = vec![([0., 0.], [1.0, 0.7], [0., 1.8], true)];
            parts.extend((0..4).map(|i| ([-0.75 + 0.5 * i as f32, 0.], [0.06, 0.95], [0.2, 1.6], false)));
            parts.extend((0..3).map(|i| ([-0.5 + 0.5 * i as f32, 0.], [0.08, 0.08], [1.8, 2.3], false)));
            parts
        }
        // Flat box with two fan grilles.
        PropKind::Ac => vec![
            ([0., 0.], [0.9, 0.6], [0., 0.8], true),
            ([-0.4, 0.], [0.3, 0.3], [0.8, 0.85], false),
            ([0.4, 0.], [0.3, 0.3], [0.8, 0.85], false),
        ],
        PropKind::Generic => vec![([0., 0.], [0.7, 0.7], [0., 1.2], true)],
    }
}
/// Props show once the shell is finished (not while it rises).
fn props_visible(phase: SiteConstructionPhase) -> bool {
    !matches!(
        phase,
        SiteConstructionPhase::Planned
            | SiteConstructionPhase::Surveying
            | SiteConstructionPhase::Clearing
            | SiteConstructionPhase::Foundation
            | SiteConstructionPhase::UnderConstruction
    )
}
impl<'a> Facade<'a> {
    pub fn new(
        book: Option<&'a StudioPackageBook>,
        plan: &PlannedSite,
        fp: &SiteFootprint,
        site: &ConstructionSite,
        progress: f32,
        field: &PixelWorldTerrainField,
        lo: f32,
    ) -> Option<Self> {
        let book = book?;
        let package = book.get(plan.catalog_id.as_deref()?)?;
        let (frac, _, _) = phase_look(site.phase, progress);
        if frac <= 0. || plan.archetype == SiteArchetype::Dam {
            return None;
        }
        let min = fp.tiles.iter().copied().reduce(IVec2::min)?;
        let max = fp.tiles.iter().copied().reduce(IVec2::max)?;
        let turns = plan.rotation_quarter_turns();
        if !package.fits((max - min + IVec2::ONE).as_uvec2(), turns) {
            return None;
        }
        let ground = fp
            .tiles
            .iter()
            .filter_map(|t| field.index(t.x, t.y))
            .map(|i| field.ground[i])
            .reduce(f32::max)?;
        Some(Self {
            package,
            props: &book.prop_modules,
            atlas_side: book.atlas_side,
            origin: min.as_vec2(),
            turns,
            mirror: plan.placement.as_ref().is_some_and(|p| p.mirror_x),
            lo,
            ground,
            storey: 3. * field.units_per_metre * frac,
            upm: field.units_per_metre,
        })
    }
    fn point(&self, x: f32, y: f32) -> Vec2 {
        self.origin + self.package.local_point(x, y, self.turns, self.mirror)
    }
    /// Lower corner of local bay `(x, y)` after rotation / mirror; its floor is the owning tile.
    fn cell_min(&self, x: u32, y: u32) -> Vec2 {
        self.point(x as f32 + 0.5, y as f32 + 0.5) - Vec2::splat(0.125)
    }
    pub fn min(&self, b: &Bay) -> Vec2 {
        self.cell_min(b.x, b.y)
    }
    /// World rectangle of a local bay-space rectangle (quarter turns keep it axis-aligned).
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> (Vec2, Vec2) {
        let (a, b) = (self.point(x0, y0), self.point(x1, y1));
        (a.min(b), a.max(b))
    }
    /// Courtyard fill: grade-level decks, seeded trees and pools on authored open bays.
    fn draw_yard(&self, buf: &mut MeshBuf, tiles: &HashSet<IVec2>, damage: &HashMap<IVec2, f32>, dim: f32) {
        let deck = self.ground + YARD_LIFT_M * self.upm;
        let pools: HashSet<(i64, i64)> = self
            .package
            .yard
            .iter()
            .filter(|c| c.fill == YardFill::Pool)
            .map(|c| (i64::from(c.x), i64::from(c.y)))
            .collect();
        let is_pool = |x: i64, y: i64| pools.contains(&(x, y));
        for c in &self.package.yard {
            let tile = self.cell_min(c.x, c.y).floor().as_ivec2();
            // Same ownership test as bays; damaged ground shows its rubble / terrain instead.
            if !tiles.contains(&tile) || damage.get(&tile).copied().unwrap_or(1.) < 0.999 {
                continue;
            }
            let (x, y) = (c.x as f32, c.y as f32);
            let (lo, hi) = self.rect(x, y, x + 1., y + 1.);
            let surface = match c.fill {
                YardFill::Grass | YardFill::Trees => GRASS_RGB,
                YardFill::Paved => PAVED_RGB,
                YardFill::Pool => WATER_RGB,
            };
            // A plinth down to the lowest footprint grade so the deck never floats on a slope.
            column(
                buf,
                lo.x,
                lo.y,
                hi.x,
                hi.y,
                self.lo.min(self.ground),
                deck,
                shade(surface, dim, 1.),
                shade(PAVED_RGB, dim * 0.85, 1.),
            );
            match c.fill {
                YardFill::Pool => self.draw_coping(buf, c, deck, dim, &is_pool),
                YardFill::Trees if c.tree => self.draw_tree(buf, c, deck, dim),
                _ => {}
            }
        }
    }
    /// Coping strips on pool edges that do not continue into another pool bay; the water lies
    /// `POOL_DEPTH_M` below their tops.
    fn draw_coping(&self, buf: &mut MeshBuf, c: &YardCell, deck: f32, dim: f32, is_pool: &dyn Fn(i64, i64) -> bool) {
        let (x, y) = (c.x as f32, c.y as f32);
        let w = POOL_COPING_M / 4.0; // bay units (4 m bays)
        let top = deck + POOL_DEPTH_M * self.upm;
        let (cx, cy) = (i64::from(c.x), i64::from(c.y));
        for (dx, dy, rect) in [
            (1, 0, [x + 1. - w, y, x + 1., y + 1.]),
            (0, 1, [x, y + 1. - w, x + 1., y + 1.]),
            (-1, 0, [x, y, x + w, y + 1.]),
            (0, -1, [x, y, x + 1., y + w]),
        ] {
            if is_pool(cx + dx, cy + dy) {
                continue;
            }
            let (lo, hi) = self.rect(rect[0], rect[1], rect[2], rect[3]);
            column(
                buf,
                lo.x,
                lo.y,
                hi.x,
                hi.y,
                deck,
                top,
                shade(COPING_RGB, dim, 1.),
                shade(COPING_RGB, dim * 0.8, 1.),
            );
        }
    }
    /// Small voxel tree (trunk + two canopy tiers), seeded size and offset inside the bay.
    fn draw_tree(&self, buf: &mut MeshBuf, c: &YardCell, deck: f32, dim: f32) {
        let h = yard_hash(self.package.yard_seed ^ 0x7EE5, c.x, c.y);
        let unit = |shift: u32| ((h >> shift) & 0xFF) as f32 / 255.0;
        let k = 0.8 + 0.4 * unit(8);
        // Up to 0.4 m off the bay centre (bay units); the widest canopy (1.56 m) stays in the bay.
        let off = Vec2::new(unit(16) - 0.5, unit(24) - 0.5) * 0.2;
        let centre = self.point(c.x as f32 + 0.5 + off.x, c.y as f32 + 0.5 + off.y);
        let tier = |buf: &mut MeshBuf, half_m: f32, lo_m: f32, hi_m: f32, top: [f32; 3], side: [f32; 3]| {
            let r = half_m * k * TILE_PER_M;
            column(
                buf,
                centre.x - r,
                centre.y - r,
                centre.x + r,
                centre.y + r,
                deck + lo_m * k * self.upm,
                deck + hi_m * k * self.upm,
                shade(top, dim, 1.),
                shade(side, dim, 1.),
            );
        };
        tier(buf, 0.2, 0.0, 2.2, TRUNK_RGB, TRUNK_RGB);
        tier(buf, 1.3, 2.0, 4.2, CANOPY_RGB, CANOPY_RGB.map(|v| v * 0.8));
        tier(buf, 0.8, 4.2, 5.6, CANOPY_RGB.map(|v| v * 1.1), CANOPY_RGB.map(|v| v * 0.75));
    }
    /// Roof equipment for one intact bay, rotated / mirrored with the facade. Body colour comes
    /// from the resolved module's material; a hint without a module draws the proxy colour.
    fn draw_prop(&self, buf: &mut MeshBuf, b: &Bay, hint: &str, dim: f32) {
        let kind = PropKind::from_hint(hint);
        let body = self
            .props
            .get(hint)
            .and_then(|m| m.rgb)
            .unwrap_or_else(|| proxy_rgb(kind));
        let roof = self.top(b);
        let (cx, cy) = (b.x as f32 + 0.5, b.y as f32 + 0.5);
        for ([dx, dy], [hx, hy], [lo_m, hi_m], is_body) in prop_parts(kind) {
            let (lo, hi) = self.rect(
                cx + (dx - hx) / BAY_M,
                cy + (dy - hy) / BAY_M,
                cx + (dx + hx) / BAY_M,
                cy + (dy + hy) / BAY_M,
            );
            let rgb = if is_body {
                body
            } else if kind == PropKind::Transformer && hi_m > 2.0 {
                BUSHING_RGB
            } else {
                PROP_DARK_RGB
            };
            column(
                buf,
                lo.x,
                lo.y,
                hi.x,
                hi.y,
                roof + lo_m * self.upm,
                roof + hi_m * self.upm,
                shade(rgb, dim, 1.),
                shade(rgb, dim * 0.8, 1.),
            );
        }
    }
    pub fn top(&self, b: &Bay) -> f32 {
        self.ground + self.storey * b.floors as f32
    }
    /// One pick box per bay on an owned tile; its top is the drawn roof ([`Self::top`]).
    pub fn pick_boxes(&self, owns: impl Fn(IVec2) -> bool) -> Vec<SitePickBox> {
        self.package
            .cells
            .iter()
            .filter_map(|b| {
                let min = self.min(b);
                owns(min.floor().as_ivec2()).then(|| SitePickBox {
                    min,
                    max: min + Vec2::splat(0.25),
                    lo: self.lo,
                    hi: self.top(b),
                })
            })
            .collect()
    }
    pub fn draw(
        &self,
        buf: &mut MeshBuf,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        dim: f32,
        night: f32,
        supply: PowerLightState,
        phase: SiteConstructionPhase,
    ) {
        let mask = &self.package.masks[match supply {
            PowerLightState::Powered => 0,
            PowerLightState::Short => 1,
            _ => 2,
        }];
        let glow = crate::render::window_glow_alpha(night, supply.window_output() > 0., phase);
        let mut heights = HashMap::new();
        for b in &self.package.cells {
            let min = self.min(b);
            let tile = min.floor().as_ivec2();
            if !tiles.contains(&tile) {
                continue;
            }
            let f = damage.get(&tile).copied().unwrap_or(1.);
            if f <= BROKEN_COLUMN_GONE_FRAC {
                continue;
            }
            if f < 0.999 {
                let h = self.lo + (self.top(b) - self.lo) * f;
                let rock = shade([0.42, 0.38, 0.33], dim, 1.);
                column(
                    buf,
                    min.x,
                    min.y,
                    min.x + 0.25,
                    min.y + 0.25,
                    self.lo,
                    h,
                    rock,
                    rock,
                );
                continue;
            }
            heights.insert(IVec2::new(b.x as i32, b.y as i32), b.floors);
        }
        self.draw_yard(buf, tiles, damage, dim);
        if props_visible(phase) {
            // Only intact bays (in `heights`) carry equipment; broken / gone tiles drop it.
            for (b, hint) in self.package.props() {
                if heights.contains_key(&IVec2::new(b.x as i32, b.y as i32)) {
                    self.draw_prop(buf, b, hint, dim);
                }
            }
        }
        for b in &self.package.cells {
            let ij = IVec2::new(b.x as i32, b.y as i32);
            if !heights.contains_key(&ij) {
                continue;
            }
            let (x, y) = (b.x as f32, b.y as f32);
            let corners = [
                self.point(x, y),
                self.point(x + 1., y),
                self.point(x + 1., y + 1.),
                self.point(x, y + 1.),
            ];
            let center = self.min(b) + Vec2::splat(0.125);
            buf.quad(
                corners.map(|v| p3(v.x, v.y, self.top(b))),
                Vec3::Y,
                [Vec2::ZERO; 4],
                shade([0.32, 0.35, 0.37], dim, 1.),
            );
            let roof_light = mask.get_pixel(b.column, mask.height() - 1)[1] as f32 / 255.0 * glow;
            if roof_light > 0.0 {
                let top = self.top(b);
                column(
                    buf,
                    center.x - 0.022,
                    center.y - 0.022,
                    center.x + 0.022,
                    center.y + 0.022,
                    top,
                    top + 0.04,
                    shade([1., 0.86, 0.64], roof_light, 1.),
                    shade([0.72, 0.64, 0.5], roof_light, 1.),
                );
            }
            for (face, offset) in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                .into_iter()
                .enumerate()
            {
                let a = corners[(face + 1) % 4];
                let z = corners[(face + 2) % 4];
                let out = ((a + z) * 0.5 - center).normalize();
                let normal = p3(out.x, out.y, 0.);
                let bottom = heights.get(&(ij + offset)).copied().unwrap_or(0);
                for floor in bottom..b.floors {
                    let h = self.ground + floor as f32 * self.storey;
                    let top = h + self.storey;
                    let quad = |l: f32, r: f32, low: f32, high: f32, lift: f32| {
                        let p = a.lerp(z, l) + out * lift;
                        let q = a.lerp(z, r) + out * lift;
                        [
                            p3(p.x, p.y, low),
                            p3(q.x, q.y, low),
                            p3(q.x, q.y, high),
                            p3(p.x, p.y, high),
                        ]
                    };
                    let base = if floor == 0 { self.lo } else { h };
                    let tint = if self.package.uv[0] == Vec2::ZERO {
                        [0.55, 0.48, 0.4]
                    } else {
                        [1.; 3]
                    };
                    buf.quad(
                        quad(0., 1., base, top, 0.),
                        normal,
                        self.package.uv,
                        shade(tint, dim, 1.),
                    );
                    let span = self.package.doors.spans.iter().find(|&&(_, start, n)| {
                        floor == 0
                            && face == 1
                            && b.y + 1 == self.package.size.y
                            && (start..start + n).contains(&b.x)
                    });
                    let anchor = span
                        .and_then(|&(x, _, _)| {
                            self.package.cells.iter().find(|c| c.x == x && c.y == b.y)
                        })
                        .unwrap_or(b);
                    let door = floor == 0
                        && anchor.entrance_face == Some(face as u32)
                        && anchor.door_hint.is_some();
                    let intensity = mask.get_pixel(anchor.column, 4 * floor + face as u32)
                        [if door { 2 } else { 0 }] as f32
                        / 255.
                        * glow;
                    let (l, low) = if door {
                        (
                            if span.is_some_and(|s| s.2 > 1)
                                || matches!(
                                    anchor.door_hint.as_deref(),
                                    Some(
                                        "door_warehouse"
                                            | "door_factory"
                                            | "door_garage"
                                            | "door_gate_industrial"
                                    )
                                )
                            {
                                0.045
                            } else {
                                0.27
                            },
                            h,
                        )
                    } else {
                        (0.18, h + 0.32 * self.storey)
                    };
                    let upper = h + self.storey * 0.84;
                    buf.quad(
                        quad(l, 1. - l, low, upper, 0.002),
                        normal,
                        [Vec2::ZERO; 4],
                        shade([0.075, 0.084, 0.095], dim, 1.),
                    );
                    let glow_uv = if intensity > 0.0 {
                        Vec2::new(0.5 + 126.0 * intensity.min(1.), 64.5) / self.atlas_side
                    } else {
                        Vec2::ZERO
                    };
                    let glass =
                        Vec3::new(0.12, 0.2, 0.26) * dim + Vec3::new(1., 0.75, 0.34) * intensity;
                    let sill = if door {
                        h + 0.48 * self.storey
                    } else {
                        low + 0.04 * self.storey
                    };
                    for (start, end) in [(l + 0.025, 0.486), (0.514, 0.975 - l)] {
                        buf.quad(
                            quad(start, end, sill, upper - 0.04 * self.storey, 0.003),
                            normal,
                            [glow_uv; 4],
                            glass.extend(1.).to_array(),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(yard: Vec<YardCell>) -> StudioPackage {
        StudioPackage {
            bays: serde_json::Value::Null,
            cells: Vec::new(),
            yard,
            yard_seed: 3,
            doors: crate::construction::studio_entrance::DoorLayout {
                size: UVec2::new(6, 4),
                spans: Vec::new(),
            },
            size: UVec2::new(6, 4),
            masks: std::array::from_fn(|_| image::RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
        }
    }

    static NO_PROPS: BTreeMap<String, PropModule> = BTreeMap::new();

    fn facade(package: &StudioPackage, turns: u8) -> Facade<'_> {
        with_props(package, &NO_PROPS, turns)
    }

    fn with_props<'a>(package: &'a StudioPackage, props: &'a BTreeMap<String, PropModule>, turns: u8) -> Facade<'a> {
        Facade {
            package,
            props,
            origin: Vec2::new(10., 20.),
            turns,
            mirror: false,
            lo: 1.,
            ground: 1.,
            storey: 3. / 16.,
            upm: 1. / 16.,
            atlas_side: 128.,
        }
    }

    fn draw(f: &Facade, tiles: &HashSet<IVec2>, damage: &HashMap<IVec2, f32>) -> MeshBuf {
        let mut buf = MeshBuf::default();
        f.draw(
            &mut buf,
            tiles,
            damage,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
        );
        buf
    }

    /// Footprint tiles for the 6x4-bay package (2x1 tiles, 1x2 when turned).
    fn footprint(turns: u8) -> HashSet<IVec2> {
        let dims = if turns % 2 == 0 { IVec2::new(2, 1) } else { IVec2::new(1, 2) };
        (0..dims.x)
            .flat_map(|x| (0..dims.y).map(move |y| IVec2::new(10 + x, 20 + y)))
            .collect()
    }

    fn inside(buf: &MeshBuf, tile: IVec2) -> bool {
        buf.positions.iter().all(|p| {
            let (x, y) = (p[0], -p[2]);
            x >= tile.x as f32 - 1e-5
                && x <= tile.x as f32 + 1. + 1e-5
                && y >= tile.y as f32 - 1e-5
                && y <= tile.y as f32 + 1. + 1e-5
        })
    }

    #[test]
    fn grass_deck_sits_at_grade_in_the_bay_tile_for_every_turn() {
        let pkg = package(vec![YardCell { x: 5, y: 1, fill: YardFill::Grass, tree: false }]);
        // Bay (5,1) of a 6x4 (padded 8x4) layout, by quarter turn.
        let expected = [IVec2::new(11, 20), IVec2::new(10, 21), IVec2::new(10, 20), IVec2::new(10, 20)];
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            assert_eq!(f.cell_min(5, 1).floor().as_ivec2(), expected[turns as usize]);
            let buf = draw(&f, &footprint(turns), &HashMap::new());
            assert!(!buf.positions.is_empty(), "turn {turns}: grass drawn");
            assert!(inside(&buf, expected[turns as usize]), "turn {turns}: inside bay tile");
            let deck = 1. + YARD_LIFT_M / 16.;
            let top = buf.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!((top - deck).abs() < 1e-6, "turn {turns}: deck {top}");
            assert!(buf.colors.iter().any(|c| c[..3] == GRASS_RGB));
            // One bay (4 m) wide on both axes.
            let xs = buf.positions.iter().map(|p| p[0]);
            let span = xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min);
            assert!((span - 0.25).abs() < 1e-5);
        }
    }

    #[test]
    fn pool_water_is_recessed_below_its_coping_and_damage_hides_yard() {
        let pkg = package(vec![YardCell { x: 4, y: 2, fill: YardFill::Pool, tree: false }]);
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            let tile = f.cell_min(4, 2).floor().as_ivec2();
            let buf = draw(&f, &footprint(turns), &HashMap::new());
            assert!(inside(&buf, tile));
            let deck = 1. + YARD_LIFT_M / 16.;
            let coping = deck + POOL_DEPTH_M / 16.;
            let water: Vec<_> = buf
                .positions
                .iter()
                .zip(&buf.colors)
                .filter(|(_, c)| c[..3] == WATER_RGB)
                .collect();
            assert!(!water.is_empty());
            assert!(water.iter().all(|(p, _)| (p[1] - deck).abs() < 1e-6 || p[1] <= deck));
            let top = buf.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            assert!((top - coping).abs() < 1e-6, "turn {turns}: coping {top}");
            // Damaged / gone tile, or a tile outside the footprint: nothing drawn.
            let damage = HashMap::from([(tile, 0.5)]);
            assert!(draw(&f, &footprint(turns), &damage).positions.is_empty());
            let mut tiles = footprint(turns);
            tiles.remove(&tile);
            assert!(draw(&f, &tiles, &HashMap::new()).positions.is_empty());
        }
    }

    #[test]
    fn planted_tree_stands_inside_its_bay() {
        let pkg = package(vec![
            YardCell { x: 1, y: 1, fill: YardFill::Trees, tree: true },
            YardCell { x: 2, y: 1, fill: YardFill::Trees, tree: false },
        ]);
        let f = facade(&pkg, 1);
        let buf = draw(&f, &footprint(1), &HashMap::new());
        let top = buf.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        // Tree height 5.6 m x (0.8..1.2) above the deck.
        let deck = 1. + YARD_LIFT_M / 16.;
        assert!(top > deck + 4. / 16. && top < deck + 7. / 16., "tree top {top}");
        let (lo, hi) = f.rect(1., 1., 2., 2.);
        assert!(buf.positions.iter().filter(|p| p[1] > deck + 1e-4).all(|p| {
            p[0] >= lo.x - 1e-5 && p[0] <= hi.x + 1e-5 && -p[2] >= lo.y - 1e-5 && -p[2] <= hi.y + 1e-5
        }));
    }

    /// 6x4 package with one 2-floor bay at (5, 1) carrying `hint` (door bay when `door`).
    fn equipped(hint: &str, door: bool) -> StudioPackage {
        let mut pkg = package(Vec::new());
        pkg.cells = vec![serde_json::from_value(serde_json::json!({
            "x": 5, "y": 1, "column": 0, "floors": 2, "bay_in_tile": [1, 1],
            "entrance_face": if door { Some(0) } else { None },
            "door_hint": if door { Some("door_shop") } else { None },
            "prop_hint": hint,
        }))
        .unwrap()];
        // Window rows 4 per floor + the roof lamp row.
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(1, 9));
        pkg
    }

    /// Roof of the 2-floor test bay: ground 1 + 2 storeys of 3 m.
    const ROOF: f32 = 1. + 2. * 3. / 16.;

    fn above_roof(buf: &MeshBuf) -> Vec<[f32; 3]> {
        buf.positions.iter().copied().filter(|p| p[1] > ROOF + 1e-4).collect()
    }

    #[test]
    fn smokestack_stays_on_its_bay_for_every_turn_and_mirror() {
        let pkg = equipped("stack_chimney_1u", false);
        let expected = [IVec2::new(11, 20), IVec2::new(10, 21), IVec2::new(10, 20), IVec2::new(10, 20)];
        for mirror in [false, true] {
            for turns in 0..4u8 {
                let mut f = facade(&pkg, turns);
                f.mirror = mirror;
                let tile = f.cell_min(5, 1).floor().as_ivec2();
                if !mirror {
                    assert_eq!(tile, expected[turns as usize]);
                }
                let buf = draw(&f, &footprint(turns), &HashMap::new());
                let prop = above_roof(&buf);
                assert!(!prop.is_empty(), "turn {turns}: stack drawn");
                let (lo, hi) = f.rect(5., 1., 6., 2.);
                assert!(prop.iter().all(|p| {
                    p[0] >= lo.x - 1e-5 && p[0] <= hi.x + 1e-5 && -p[2] >= lo.y - 1e-5 && -p[2] <= hi.y + 1e-5
                }), "turn {turns} mirror {mirror}: stack leaves its bay");
                assert!(inside(&buf, tile), "turn {turns}: inside the bay tile");
                let top = prop.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                assert!((top - (ROOF + 9. / 16.)).abs() < 1e-5, "9 m stack, got {top}");
            }
        }
    }

    #[test]
    fn broken_or_gone_tile_and_door_bay_drop_the_prop() {
        let pkg = equipped("prop_vent", false);
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            let tile = f.cell_min(5, 1).floor().as_ivec2();
            assert!(!above_roof(&draw(&f, &footprint(turns), &HashMap::new())).is_empty());
            for frac in [0.5, 0.0] {
                let damage = HashMap::from([(tile, frac)]);
                assert!(above_roof(&draw(&f, &footprint(turns), &damage)).is_empty(), "frac {frac}");
            }
        }
        let door = equipped("prop_vent", true);
        assert!(above_roof(&draw(&facade(&door, 0), &footprint(0), &HashMap::new())).is_empty());
        // Unfinished shells carry no equipment.
        let mut buf = MeshBuf::default();
        facade(&pkg, 0).draw(&mut buf, &footprint(0), &HashMap::new(), 1., 0., PowerLightState::Powered, SiteConstructionPhase::UnderConstruction);
        assert!(above_roof(&buf).is_empty());
    }

    #[test]
    fn missing_module_draws_proxy_and_resolved_module_takes_its_material() {
        let pkg = equipped("prop_tank", false);
        let proxy = proxy_rgb(PropKind::Tank);
        let buf = draw(&facade(&pkg, 2), &footprint(2), &HashMap::new());
        assert!(buf.colors.iter().any(|c| c[..3] == proxy), "proxy look without a module");
        let steel = [0.6, 0.62, 0.64];
        let props = BTreeMap::from([(
            "prop_tank".to_owned(),
            PropModule { module_id: "prop_tank".into(), rgb: Some(steel) },
        )]);
        let buf = draw(&with_props(&pkg, &props, 2), &footprint(2), &HashMap::new());
        assert!(buf.colors.iter().any(|c| c[..3] == steel));
        assert!(!buf.colors.iter().any(|c| c[..3] == proxy));
        // Every kind keeps its silhouette inside the 4 m bay.
        for kind in [PropKind::Smokestack, PropKind::Vent, PropKind::Tank, PropKind::Transformer, PropKind::Ac, PropKind::Generic] {
            assert!(prop_parts(kind).iter().all(|([dx, dy], [hx, hy], [lo, hi], _)| {
                dx.abs() + hx <= BAY_M / 2. && dy.abs() + hy <= BAY_M / 2. && lo < hi
            }), "{kind:?}");
        }
    }

    /// 6x4 package: every bay 3 storeys except bay (1, 1) at 12 (the loader's maximum).
    fn uneven() -> StudioPackage {
        let mut pkg = package(Vec::new());
        pkg.cells = (0..4u32)
            .flat_map(|y| (0..6u32).map(move |x| (x, y)))
            .map(|(x, y)| {
                serde_json::from_value(serde_json::json!({
                    "x": x, "y": y, "column": 0,
                    "floors": if (x, y) == (1, 1) { 12 } else { 3 },
                    "bay_in_tile": [x % 4, y % 4],
                }))
                .unwrap()
            })
            .collect();
        // Window rows 4 per floor + the roof lamp row.
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(1, 4 * 12 + 1));
        pkg
    }

    fn top_in(buf: &MeshBuf, lo: Vec2, hi: Vec2) -> f32 {
        buf.positions
            .iter()
            .filter(|p| p[0] >= lo.x - 1e-5 && p[0] <= hi.x + 1e-5 && -p[2] >= lo.y - 1e-5 && -p[2] <= hi.y + 1e-5)
            .map(|p| p[1])
            .fold(f32::MIN, f32::max)
    }

    #[test]
    fn twelve_storey_bay_lands_on_its_rotated_tile_and_pick_matches_mesh_top() {
        let pkg = uneven();
        // Ground 1 + n storeys of 3 m at 1/16 display unit per metre.
        let tall = 1. + 12. * 3. / 16.;
        let low = 1. + 3. * 3. / 16.;
        // Bay (1, 1) lower corner per quarter turn (origin (10, 20), padded 8x4 bays).
        let bay_min = [
            Vec2::new(10.25, 20.25),
            Vec2::new(10.5, 20.25),
            Vec2::new(11.5, 20.5),
            Vec2::new(10.25, 21.5),
        ];
        let tall_tile = [IVec2::new(10, 20), IVec2::new(10, 20), IVec2::new(11, 20), IVec2::new(10, 21)];
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            // Same transform as `local_point`: turn 1 sends the +y street side to -X, turn 3 to +X.
            let street = f.point(0., 4.) - f.point(0., 0.);
            match turns {
                1 => assert!(street.x < 0. && street.y == 0.),
                3 => assert!(street.x > 0. && street.y == 0.),
                _ => {}
            }
            assert_eq!(f.cell_min(1, 1), bay_min[turns as usize], "turn {turns}");
            let tile = tall_tile[turns as usize];
            assert_eq!(f.cell_min(1, 1).floor().as_ivec2(), tile);
            let tiles = footprint(turns);
            let buf = draw(&f, &tiles, &HashMap::new());
            // Mesh: 36 m on the tall bay, its tile tops out there, the other tile stays at 9 m.
            let (lo, hi) = f.rect(1., 1., 2., 2.);
            let mesh_top = top_in(&buf, lo, hi);
            assert!((mesh_top - tall).abs() < 1e-5, "turn {turns}: tall bay top {mesh_top}");
            assert!(((mesh_top - 1.) * 16. - 36.).abs() < 1e-3, "turn {turns}: 12 x 3 m");
            assert!(buf
                .positions
                .iter()
                .filter(|p| p[1] > low + 1e-4)
                .all(|p| p[0] >= lo.x - 0.01 && p[0] <= hi.x + 0.01 && -p[2] >= lo.y - 0.01 && -p[2] <= hi.y + 0.01));
            let other = *tiles.iter().find(|t| **t != tile).unwrap();
            let other_top = top_in(&buf, other.as_vec2() + Vec2::splat(0.01), other.as_vec2() + Vec2::splat(0.99));
            assert!((other_top - low).abs() < 1e-5, "turn {turns}: other tile {other_top}");
            // Pick: one box per bay, the tall box sits on the same tile at the mesh top.
            let boxes = f.pick_boxes(|t| tiles.contains(&t));
            assert_eq!(boxes.len(), 24);
            let pick = boxes.iter().copied().max_by(|a, b| a.hi.total_cmp(&b.hi)).unwrap();
            assert_eq!(pick.min, bay_min[turns as usize]);
            assert_eq!(pick.min.floor().as_ivec2(), tile);
            assert!((pick.hi - mesh_top).abs() < 1e-6, "turn {turns}: pick {} mesh {mesh_top}", pick.hi);
            assert_eq!(pick.lo, f.lo);
            assert!(boxes.iter().filter(|b| b.min != pick.min).all(|b| (b.hi - low).abs() < 1e-6));
            // Boxes outside the owned tiles drop out.
            assert!(f.pick_boxes(|t| t != tile).iter().all(|b| b.min.floor().as_ivec2() != tile));
        }
    }
}
