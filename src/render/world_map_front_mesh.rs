//! FC-8/9 — fronts, theaters, pressure points and formations on the TacticalFlat2D world map.
//!
//! Reads the front lane's books and nothing else about them ([`FrontlineState`], [`TheaterBook`],
//! [`PressurePointBook`], [`Formation`]); it writes no sim state except through
//! [`DeploymentOrderQueue::enqueue`] (the one order funnel the AI also uses).
//!
//! * **Territory** — soft per-cell ownership wash from [`FrontlineState::ownership`] (alpha by control;
//!   contested cells hatch in the rival colour). Toggle: Digit6 / front controls.
//! * **Growth pressure** — light district bands while a Homes / Shops / Industry switch is on: the
//!   minimap's own bands and hues ([`MinimapPressureMarkers`]), washed on the ground. It is its own
//!   cached mesh, so a front pulse never rebuilds it.
//! * **ZoC** — faint control-radius rings per formation (kind radius × strength). Toggle: Digit7.
//! * **Fronts** — Chaikin-smoothed two-tone ribbons (left/right faction colours + soft glow);
//!   contested stretches pulse/dash; firm stretches get push chevrons; thickness scales with flux.
//! * **Theaters** — outline of the area of responsibility (front cells bbox plus the depth band) and a
//!   `T<id>` label at the centroid.
//! * **Pressure points** — triangles for Threatened, diamonds for Opportunity; rank 1 is largest and
//!   brightest; the label carries the rank.
//! * **Formations** — APP-6-style symbols: frame by affiliation to the viewer (friend rectangle,
//!   hostile diamond) filled with the faction colour, icon by unit kind, strength + morale bars, posture
//!   arrow (attack toward the target, retreat back, move chevron), dig-in underline.
//!
//! All geometry goes into one merged vertex-coloured mesh on one entity (like the vegetation layer);
//! labels are `Text2d`. The mesh and labels rebuild only when a content hash (books, formations,
//! selection, zoom band) changes. Symbol size is a screen-pixel size converted to tiles, so symbols stay
//! readable at every zoom. The layer is never mesh-pickable (`Pickable::IGNORE`); formation symbols are
//! selected by the cursor-tile test in [`select_and_order_formations_system`], which runs
//! `.after(PointerGateSet::Publish)` and honours the pointer gate.
//!
//! **Presentation modes:** this flat layer draws under TacticalFlat2D. PixelWorld3D drapes the same
//! geometry ([`FrontOverlaySources::build_geometry`]) over its voxel surface (`render::pixel_world`);
//! selection and ordering pick through the pointer gate in both.
//!
//! Selection, orders, hotkeys, feedback and the readout panel live in `gui::front_controls`; this file
//! only draws their state (selection rings, the drag box, order markers and refusal flashes).

use std::collections::BTreeSet;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use crate::combat::air_defense::terrain_los_clear_raw;
use crate::combat::{
    BallisticPresentFrame, CellOwnership, CombatContactFlashBook, DeploymentKind, DroneAo,
    Formation, FormationMember, FrontBalance, MemberDamage, MissionBook, Posture, PressureKind, PressurePointBook, TheaterBook,
    UnitKind, UnitSymbol,
};
use crate::construction::terrain_conform::sample_height_norm;
use crate::engine::states::BaseState;
use crate::gui::drone_mission_chrome::{drone_ao_preview_rect, DroneAoTool};
use crate::terrain::generation::water_class::WorldWaterGrid;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::gui::front_controls::{
    reject_text, FrontControlsSet, FrontDragBox, FrontOrderFeedback, FrontOverlaySettings, MarkerState, OrderMarker,
    SelectedFormation, PLAYER_SLOT,
};
use crate::gui::hud::minimap_markers::{marker_colour, MinimapMarkerKind, MinimapPressureMarkers};
use crate::gui::{MainWorldCameraOrthoTrace, WorldPresentationMode};
use crate::strategic::FrontlineState;
use bevy::ecs::system::SystemParam;

/// Above the network ribbons (1.04); below nothing the player needs to click.
pub const FRONT_Z: f32 = 1.10;
/// Territory wash and hatch: the lowest front layer (the voxel view drapes it on the ground).
pub(crate) const TERRITORY_Z: f32 = 1.05;
const ZOC_Z: f32 = 1.06;
const THEATER_Z: f32 = 1.08;
const DRONE_AO_Z: f32 = 1.09;
const BALLISTIC_Z: f32 = 1.11;
const PRESSURE_Z: f32 = 1.12;
const CONTACT_Z: f32 = 1.13;
const SYMBOL_Z: f32 = 1.15;
const LABEL_Z: f32 = 1.2;


/// Symbol edge in screen pixels (converted to tiles per zoom).
const SYMBOL_PX: f32 = 20.0;
const SYMBOL_MIN_TILES: f32 = 0.9;
const SYMBOL_MAX_TILES: f32 = 12.0;

#[derive(Component)]
pub(crate) struct WorldMapFrontLayer;

#[derive(Component)]
pub(crate) struct WorldMapFrontLabel;

// ---------------------------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct Geo {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

type Rgba = [f32; 4];

impl Geo {
    fn vertex(&mut self, p: Vec2, z: f32, c: Rgba) -> u32 {
        let i = self.positions.len() as u32;
        self.positions.push([p.x, p.y, z]);
        self.colors.push(c);
        i
    }

    fn tri(&mut self, a: Vec2, b: Vec2, c: Vec2, z: f32, col: Rgba) {
        let (i, j, k) = (self.vertex(a, z, col), self.vertex(b, z, col), self.vertex(c, z, col));
        self.indices.extend([i, j, k]);
    }

    fn quad(&mut self, a: Vec2, b: Vec2, c: Vec2, d: Vec2, z: f32, col: Rgba) {
        self.tri(a, b, c, z, col);
        self.tri(a, c, d, z, col);
    }

    /// Ribbon of `width` (tiles) from `a` to `b`.
    fn line(&mut self, a: Vec2, b: Vec2, width: f32, z: f32, col: Rgba) {
        let d = b - a;
        if d.length_squared() < 1e-10 {
            return;
        }
        let n = Vec2::new(-d.y, d.x).normalize() * (width * 0.5);
        self.quad(a - n, a + n, b + n, b - n, z, col);
    }

    fn polyline(&mut self, pts: &[Vec2], closed: bool, width: f32, z: f32, col: Rgba) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], width, z, col);
        }
        if closed && pts.len() > 2 {
            self.line(pts[pts.len() - 1], pts[0], width, z, col);
        }
    }

    fn fan(&mut self, centre: Vec2, ring: &[Vec2], z: f32, col: Rgba) {
        for i in 0..ring.len() {
            self.tri(centre, ring[i], ring[(i + 1) % ring.len()], z, col);
        }
    }

    fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Distinct faction colours (slot-indexed, 16 slots).
#[must_use]
pub fn faction_color(slot: u8) -> Rgba {
    const PALETTE: [[f32; 3]; 16] = [
        [0.20, 0.45, 0.95],
        [0.90, 0.25, 0.25],
        [0.25, 0.75, 0.35],
        [0.95, 0.75, 0.20],
        [0.65, 0.35, 0.85],
        [0.20, 0.80, 0.80],
        [0.95, 0.50, 0.15],
        [0.80, 0.80, 0.80],
        [0.55, 0.30, 0.15],
        [0.90, 0.45, 0.70],
        [0.50, 0.75, 0.15],
        [0.15, 0.30, 0.55],
        [0.70, 0.15, 0.30],
        [0.35, 0.60, 0.55],
        [0.60, 0.60, 0.25],
        [0.45, 0.45, 0.55],
    ];
    let c = PALETTE[slot as usize % 16];
    [c[0], c[1], c[2], 1.0]
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], a]
}

fn lerp_col(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

/// Minimum visible stroke: `px` screen pixels in tiles.
fn px_to_tiles(px: f32, px_per_tile: f32) -> f32 {
    px / px_per_tile.max(0.05)
}

/// Mean `|margin|` of the front cells touching a boundary edge (`None` when the edge has none).
fn edge_margin(cells: &std::collections::HashMap<(i32, i32), f32>, a: IVec2, b: IVec2) -> Option<f32> {
    let (lo, hi) = (a.min(b), a.max(b));
    let tiles: [(i32, i32); 2] = if lo.y == hi.y {
        // Horizontal edge: tiles above and below, per unit step along it.
        [(lo.x, lo.y - 1), (lo.x, lo.y)]
    } else {
        [(lo.x - 1, lo.y), (lo.x, lo.y)]
    };
    let (mut sum, mut n) = (0.0, 0.0);
    let steps = ((hi - lo).abs().max_element()).max(1);
    for s in 0..steps {
        for t in tiles {
            let t = if lo.y == hi.y { (t.0 + s, t.1) } else { (t.0, t.1 + s) };
            if let Some(m) = cells.get(&t) {
                sum += m.abs();
                n += 1.0;
            }
        }
    }
    (n > 0.0).then(|| sum / n)
}

/// Chaikin corner-cutting — softens tile-edge polylines into readable fronts.
#[must_use]
pub(crate) fn chaikin_smooth(points: &[Vec2], closed: bool, iters: u32) -> Vec<Vec2> {
    if points.len() < 2 || iters == 0 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    for _ in 0..iters {
        let n = pts.len();
        if n < 2 {
            break;
        }
        let mut next = Vec::with_capacity(n * 2);
        if !closed {
            next.push(pts[0]);
        }
        let pairs = if closed { n } else { n.saturating_sub(1) };
        for i in 0..pairs {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            next.push(a.lerp(b, 0.25));
            next.push(a.lerp(b, 0.75));
        }
        if !closed {
            next.push(pts[n - 1]);
        }
        pts = next;
    }
    pts
}

fn push_arrow(geo: &mut Geo, a: Vec2, b: Vec2, toward: Vec2, size: f32, z: f32, col: Rgba) {
    let d = b - a;
    let len = d.length();
    if len < 1e-4 {
        return;
    }
    let dir = d / len;
    let tip = (a + b) * 0.5 + toward * (size * 0.55);
    let base = tip - toward * size;
    let side = Vec2::new(-toward.y, toward.x) * (size * 0.45);
    geo.tri(tip, base + side, base - side, z, col);
    let _ = dir;
}

/// Any front edge contested enough to pulse in [`build_front_lines`] (firmness < 0.4 of the band).
/// Edge margins average their cells, so a contested edge needs at least one cell under that margin.
#[must_use]
pub(crate) fn front_has_contested_stretch(front: &FrontlineState, contest_band: f32) -> bool {
    let limit = 0.4 * contest_band.max(1e-3);
    front.segments.iter().any(|s| !s.polylines.is_empty() && s.cells.iter().any(|c| c.margin < limit))
}

/// Front ribbons: Chaikin-smoothed two-tone stroke + glow; contested stretches pulse.
pub(crate) fn build_front_lines(
    geo: &mut Geo,
    front: &FrontlineState,
    px_per_tile: f32,
    contest_band: f32,
    pulse_t: f32,
) {
    let pressure = 1.0 + front.flux * 0.55;
    let pulse = (pulse_t * std::f32::consts::TAU * 0.7).sin() * 0.5 + 0.5;
    for seg in &front.segments {
        let margins: std::collections::HashMap<(i32, i32), f32> =
            seg.cells.iter().map(|c| ((c.tile.x, c.tile.y), c.margin)).collect();
        for pl in &seg.polylines {
            let left_col = faction_color(pl.left_slot);
            let right_col = faction_color(pl.right_slot);
            let raw: Vec<Vec2> = pl.points.iter().map(|p| p.as_vec2()).collect();
            if raw.len() < 2 {
                continue;
            }
            // Sample firmness on original edges, then paint along the smoothed path.
            let mut edge_samples: Vec<(Vec2, Vec2, f32)> = Vec::new();
            let mut edges: Vec<(IVec2, IVec2)> = pl.points.windows(2).map(|w| (w[0], w[1])).collect();
            if pl.closed && pl.points.len() > 2 {
                edges.push((pl.points[pl.points.len() - 1], pl.points[0]));
            }
            for (a, b) in &edges {
                let m = edge_margin(&margins, *a, *b).unwrap_or(1.0);
                let firm = (m / contest_band.max(1e-3)).clamp(0.0, 1.0);
                edge_samples.push((a.as_vec2(), b.as_vec2(), firm));
            }
            let smooth = chaikin_smooth(&raw, pl.closed, 2);
            let n = smooth.len();
            let segs = if pl.closed { n } else { n.saturating_sub(1) };
            for i in 0..segs {
                let a = smooth[i];
                let b = smooth[(i + 1) % n];
                let mid = (a + b) * 0.5;
                let firm = edge_samples
                    .iter()
                    .map(|(ea, eb, f)| {
                        let ab = *eb - *ea;
                        let t = if ab.length_squared() < 1e-8 {
                            0.0
                        } else {
                            ((mid - *ea).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
                        };
                        let closest = *ea + ab * t;
                        ((mid - closest).length_squared(), *f)
                    })
                    .min_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(_, f)| f)
                    .unwrap_or(1.0);
                let d = b - a;
                let len = d.length();
                if len < 1e-5 {
                    continue;
                }
                let nrm = Vec2::new(-d.y, d.x) / len;
                // Thickness: contested thick, firm thin; pressure (front flux) scales both.
                let width = ((0.38 - 0.16 * firm) * pressure).max(px_to_tiles(2.4, px_per_tile));
                let half = width * 0.5;
                // Soft glow under the ribbon.
                let glow_a = if firm < 0.4 { 0.18 + 0.14 * pulse } else { 0.10 };
                geo.line(a, b, width * 2.2, FRONT_Z - 0.002, [1.0, 0.45, 0.15, glow_a]);
                // Two-tone: left of travel = left_slot, right = right_slot.
                let la = a - nrm * half * 0.15;
                let lb = b - nrm * half * 0.15;
                let ra = a + nrm * half * 0.15;
                let rb = b + nrm * half * 0.15;
                geo.line(la, lb, half, FRONT_Z, with_alpha(left_col, 0.88));
                geo.line(ra, rb, half, FRONT_Z, with_alpha(right_col, 0.88));
                // Contested: flowing dash / pulse on the centreline.
                if firm < 0.4 {
                    let phase = (mid.x + mid.y) * 0.55 + pulse_t * 2.4;
                    let on = ((phase.sin() * 0.5 + 0.5) > 0.35) || pulse > 0.65;
                    if on {
                        let hot = [1.0, 0.32, 0.08, 0.55 + 0.35 * pulse];
                        geo.line(a, b, width * 0.35, FRONT_Z + 0.002, hot);
                    }
                }
                // Firm stretches: chevrons push toward the weaker (right) side.
                if firm > 0.55 && len > 0.35 {
                    let step = 1.1_f32;
                    let mut t = 0.35;
                    while t < len - 0.25 {
                        let p0 = a + d * ((t - 0.12) / len);
                        let p1 = a + d * ((t + 0.12) / len);
                        push_arrow(
                            geo,
                            p0,
                            p1,
                            nrm,
                            (width * 0.85).clamp(0.12, 0.45),
                            FRONT_Z + 0.003,
                            with_alpha(left_col, 0.75),
                        );
                        t += step;
                    }
                }
            }
        }
    }
}

/// Short-lived contact flashes from [`CombatContactFlashBook`] (MP-3).
pub(crate) fn build_contact_flashes(
    geo: &mut Geo,
    book: &CombatContactFlashBook,
    px_per_tile: f32,
    pulse_t: f32,
) {
    let pulse = (pulse_t * std::f32::consts::TAU * 2.0).sin() * 0.5 + 0.5;
    let w = px_to_tiles(2.0, px_per_tile).max(0.08);
    for f in &book.flashes {
        let c = f.tile.as_vec2() + Vec2::splat(0.5);
        let r = if f.destroyed { 0.55 + 0.2 * pulse } else { 0.35 + 0.12 * pulse };
        let col = if f.destroyed {
            [1.0, 0.2, 0.08, 0.7 + 0.25 * pulse]
        } else {
            [1.0, 0.75, 0.2, 0.45 + 0.35 * pulse]
        };
        let ring: Vec<Vec2> = (0..12)
            .map(|i| {
                let ang = std::f32::consts::TAU * (i as f32) / 12.0;
                c + Vec2::new(ang.cos(), ang.sin()) * r
            })
            .collect();
        geo.fan(c, &ring, CONTACT_Z, with_alpha(col, col[3] * 0.35));
        geo.polyline(&ring, true, w, CONTACT_Z + 0.001, col);
    }
}

/// Soft per-cell territory tint from ownership (alpha by control; contested get a hatch).
pub(crate) fn build_territory_tints(geo: &mut Geo, ownership: &[(IVec2, CellOwnership)]) {
    for (tile, o) in ownership {
        let lo = tile.as_vec2();
        let hi = lo + Vec2::ONE;
        // Soft wash — not flat blocks: alpha tracks control strength.
        let a = if o.contested {
            0.10 + 0.16 * o.owner_control.clamp(0.0, 1.0)
        } else {
            0.06 + 0.18 * o.owner_control.clamp(0.0, 1.0)
        };
        let fill = with_alpha(faction_color(o.owner), a);
        geo.quad(
            Vec2::new(lo.x, lo.y),
            Vec2::new(hi.x, lo.y),
            Vec2::new(hi.x, hi.y),
            Vec2::new(lo.x, hi.y),
            TERRITORY_Z,
            fill,
        );
        if o.contested {
            let hatch = with_alpha(faction_color(o.rival.map_or(o.owner, |(r, _)| r)), 0.28);
            let w = 0.06;
            geo.line(lo, hi, w, TERRITORY_Z + 0.001, hatch);
            geo.line(Vec2::new(lo.x, hi.y), Vec2::new(hi.x, lo.y), w, TERRITORY_Z + 0.001, hatch);
        }
    }
}

/// Main-map strength of a minimap pressure band: at most ~0.28 alpha, so streets and roofs read.
const GROWTH_WASH_ALPHA: f32 = 0.5;

/// Largest wash piece (tiles). The voxel drape drops a triangle covering more than 16 384 cells, and
/// a third of a starting 256-tile district is already bigger than that.
const GROWTH_PIECE_TILES: f32 = 64.0;

/// Pressure level in 16 steps: small drifts must not re-mesh the whole layer.
fn growth_level_step(level: u8) -> u8 {
    level / 17 * 17
}

/// District growth pressure: one light wash per band plus a thin edge, so a weak band still shows
/// where it ends. Stays inside the ground-wash layers, so the voxel view lays it on the ground.
pub(crate) fn build_growth_pressure_wash(geo: &mut Geo, bands: &MinimapPressureMarkers, px_per_tile: f32) {
    let edge_w = px_to_tiles(1.5, px_per_tile);
    for band in &bands.0 {
        let MinimapMarkerKind::Pressure { usage, level } = band.kind else {
            continue;
        };
        let c = marker_colour(MinimapMarkerKind::Pressure { usage, level: growth_level_step(level) }).to_linear();
        let fill = [c.red, c.green, c.blue, c.alpha * GROWTH_WASH_ALPHA];
        let corners = [band.a, Vec2::new(band.b.x, band.a.y), band.b, Vec2::new(band.a.x, band.b.y)];
        let mut y = band.a.y;
        while y < band.b.y {
            let y1 = (y + GROWTH_PIECE_TILES).min(band.b.y);
            let mut x = band.a.x;
            while x < band.b.x {
                let x1 = (x + GROWTH_PIECE_TILES).min(band.b.x);
                geo.quad(Vec2::new(x, y), Vec2::new(x1, y), Vec2::new(x1, y1), Vec2::new(x, y1), TERRITORY_Z + 0.002, fill);
                x = x1;
            }
            y = y1;
        }
        geo.polyline(&corners, true, edge_w, TERRITORY_Z + 0.003, with_alpha(fill, 0.45));
    }
}

/// Warm ochre / olive control tint — distinct from faction blue and open water.
fn zoc_tint(slot: u8, a: f32) -> Rgba {
    // Player lean: amber. Rival lean: olive. Never water-blue.
    let (r, g, b) = if slot.is_multiple_of(2) {
        (0.82, 0.55, 0.14)
    } else {
        (0.62, 0.68, 0.22)
    };
    with_alpha([r, g, b, 1.0], a)
}

/// Facing for the influence lobe: toward target when ordered; else map-north.
fn zoc_facing(f: &Formation) -> Vec2 {
    let center = f.tile.as_vec2() + Vec2::splat(0.5);
    match f.posture {
        Posture::Attack | Posture::Move => f
            .target
            .map(|t| (t.as_vec2() + Vec2::splat(0.5) - center).normalize_or_zero())
            .filter(|d| d.length_squared() > 1e-6)
            .unwrap_or(Vec2::Y),
        Posture::Retreat => f
            .target
            .map(|t| (center - (t.as_vec2() + Vec2::splat(0.5))).normalize_or_zero())
            .filter(|d| d.length_squared() > 1e-6)
            .unwrap_or(-Vec2::Y),
        Posture::Hold => Vec2::Y,
    }
}

/// Front / back reach multipliers by unit kind (front-heavy for mobile combat arms).
fn zoc_front_back(kind: UnitKind) -> (f32, f32) {
    match kind {
        UnitKind::Recon => (1.20, 0.32),
        UnitKind::Armor | UnitKind::Mechanized => (1.10, 0.42),
        UnitKind::Infantry => (1.05, 0.38),
        UnitKind::Engineer => (0.95, 0.50),
        UnitKind::Artillery | UnitKind::AirDefense => (0.90, 0.65),
    }
}

fn zoc_angular_scale(facing: Vec2, dir: Vec2, front: f32, back: f32) -> f32 {
    let f = if facing.length_squared() < 1e-6 {
        Vec2::Y
    } else {
        facing.normalize()
    };
    let d = if dir.length_squared() < 1e-6 {
        f
    } else {
        dir.normalize()
    };
    let cos = f.dot(d).clamp(-1.0, 1.0);
    // Front hemisphere gets most of the lobe; rear stays a stub.
    let t = (0.5 + 0.5 * cos).powf(1.4);
    back + (front - back) * t
}

fn zoc_ground_m(
    tile_x: f32,
    tile_z: f32,
    params: &WorldGenParams,
    heights: Option<&WorldGenDenseTerrainCache>,
) -> f32 {
    sample_height_norm(tile_x, tile_z, params, heights) * params.elevation_range_m
}

/// Walk a ray out to `r_max`; stop early at open water or a terrain ridge (observer eye ~1.7 m).
fn zoc_ray_reach(
    origin: Vec2,
    dir: Vec2,
    r_max: f32,
    params: Option<&WorldGenParams>,
    heights: Option<&WorldGenDenseTerrainCache>,
    water: Option<&WorldWaterGrid>,
) -> f32 {
    let steps = 16u32;
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let mut reach = r_max;
    for i in 1..=steps {
        let t = (i as f32 / steps as f32) * r_max;
        let p = origin + dir * t;
        let tx = p.x.floor() as i32;
        let tz = p.y.floor() as i32;
        if water.is_some_and(|w| {
            w.class_at(tx, tz)
                .is_some_and(|c| c.is_open_water())
        }) {
            // Soft edge: keep a little of the previous step so the lobe kisses the bank.
            reach = ((i.saturating_sub(1)) as f32 / steps as f32) * r_max;
            break;
        }
        if let Some(params) = params {
            let o_h = zoc_ground_m(origin.x, origin.y, params, heights) + 1.7;
            let p_h = zoc_ground_m(p.x, p.y, params, heights) + 0.5;
            if !terrain_los_clear_raw(origin * tm, o_h, p * tm, p_h, params, heights) {
                reach = ((i.saturating_sub(1)) as f32 / steps as f32) * r_max;
                break;
            }
        }
    }
    reach.max(0.45)
}

/// ZoC lobes from each formation's control radius — front-biased, LOS/water clipped, ochre tint.
pub(crate) fn build_zoc_halos(
    geo: &mut Geo,
    formations: &[(Entity, &Formation)],
    balance: &FrontBalance,
    px_per_tile: f32,
    params: Option<&WorldGenParams>,
    heights: Option<&WorldGenDenseTerrainCache>,
    water: Option<&WorldWaterGrid>,
) {
    let stroke = px_to_tiles(1.25, px_per_tile).max(0.04);
    const RING_N: usize = 28;
    for (_, f) in formations {
        let r0 = balance.metres_to_tiles(balance.unit(f.kind).control_radius_m);
        let r = (r0 * (0.5 + 0.5 * f.strength)).max(1.0);
        let c = f.tile.as_vec2() + Vec2::splat(0.5);
        let facing = zoc_facing(f);
        let (front, back) = zoc_front_back(f.kind);
        let a = (0.14 + 0.24 * f.strength * (0.5 + 0.5 * f.morale)).clamp(0.10, 0.38);
        let col = zoc_tint(f.faction_slot, a);
        let fill = zoc_tint(f.faction_slot, a * 0.38);
        let ring: Vec<Vec2> = (0..RING_N)
            .map(|i| {
                let ang = std::f32::consts::TAU * (i as f32) / RING_N as f32;
                let dir = Vec2::new(ang.cos(), ang.sin());
                let scale = zoc_angular_scale(facing, dir, front, back);
                let reach = zoc_ray_reach(c, dir, r * scale, params, heights, water);
                c + dir * reach
            })
            .collect();
        geo.fan(c, &ring, ZOC_Z, fill);
        geo.polyline(&ring, true, stroke, ZOC_Z + 0.001, col);
    }
}

/// Outline of each theater's area of responsibility.
pub(crate) fn build_theater_outlines(geo: &mut Geo, book: &TheaterBook, px_per_tile: f32) {
    let w = px_to_tiles(1.5, px_per_tile).max(0.06);
    for t in &book.theaters {
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for c in &t.cells {
            lo = lo.min(c.tile.as_vec2());
            hi = hi.max(c.tile.as_vec2() + Vec2::ONE);
        }
        if lo.x > hi.x {
            continue;
        }
        let (lo, hi) = (lo - Vec2::splat(book.depth_tiles), hi + Vec2::splat(book.depth_tiles));
        let col = lerp_col(faction_color(t.pair.0), faction_color(t.pair.1), 0.5);
        let ring = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        geo.polyline(&ring, true, w, THEATER_Z, with_alpha(col, 0.55));
    }
}

/// Hatched and outlined ground that hills hide from the shown radars.
pub(crate) fn build_radar_hidden(geo: &mut Geo, cells: &[IVec2], px_per_tile: f32) {
    let w = px_to_tiles(1.5, px_per_tile).clamp(0.08, 0.6);
    for (a, b, outline) in crate::combat::air_defense::hidden_area_strokes(cells) {
        let (width, alpha) = if outline { (w * 1.6, 0.85) } else { (w, 0.55) };
        geo.line(a, b, width, BALLISTIC_Z, [0.06, 0.05, 0.10, alpha]);
    }
}

/// D7 — player drone AO rectangles (+ in-progress draw preview).
/// DF-7 / AD-6: projectile trails + impact / intercept flashes + coverage rings
/// from [`BallisticPresentFrame`] (metres → tiles).
pub(crate) fn build_ballistic_present(
    geo: &mut Geo,
    frame: &BallisticPresentFrame,
    px_per_tile: f32,
) {
    use crate::combat::ballistic_present::{BallisticFlashKind, BallisticTrailRole};
    use crate::combat::flight_kinematics::FlightPhase;

    let m_per_tile = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let w = px_to_tiles(2.0, px_per_tile).clamp(0.08, 0.45);

    // Coverage / envelope rings under trails (faint).
    for ring in &frame.coverage_rings {
        let c = Vec2::new(ring.center_m.x / m_per_tile, ring.center_m.y / m_per_tile);
        let r = (ring.radius_m / m_per_tile).clamp(0.5, 80.0);
        let col = if ring.ew {
            [0.20, 0.70, 0.95, 0.18]
        } else {
            [0.30, 0.95, 0.40, 0.22]
        };
        let n = 24usize;
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let a = (i as f32 / n as f32) * std::f32::consts::TAU;
            pts.push(c + Vec2::new(a.cos(), a.sin()) * r);
        }
        geo.polyline(&pts, true, w * 0.6, BALLISTIC_Z, col);
    }

    let trails = if frame.trails.is_empty() {
        None
    } else {
        Some(&frame.trails)
    };
    if let Some(segs) = trails {
        for seg in segs {
            let a_t = Vec2::new(seg.a.x / m_per_tile, seg.a.y / m_per_tile);
            let b_t = Vec2::new(seg.b.x / m_per_tile, seg.b.y / m_per_tile);
            // Altitude thickens the stroke slightly so high arcs read on the flat map.
            let alt_boost = (seg.alt_m / 20_000.0).clamp(0.0, 0.6);
            let ww = w * (1.0 + alt_boost);
            let mut col = match seg.role {
                BallisticTrailRole::Threat => [0.95, 0.45, 0.20, 0.90],
                BallisticTrailRole::Interceptor => [0.35, 0.95, 0.85, 0.90],
                BallisticTrailRole::Decoy => [0.85, 0.85, 0.40, 0.70],
            };
            // Phase tint: boost warmer, terminal brighter.
            match seg.phase {
                FlightPhase::Boost => {
                    col[0] = (col[0] + 0.1_f32).min(1.0);
                }
                FlightPhase::Terminal => {
                    col[3] = 1.0;
                }
                _ => {}
            }
            geo.line(a_t, b_t, ww, BALLISTIC_Z, col);
        }
    } else {
        let trail = [0.95, 0.85, 0.35, 0.85];
        for &(a, b) in &frame.trail_segments {
            let a_t = Vec2::new(a.x / m_per_tile, a.y / m_per_tile);
            let b_t = Vec2::new(b.x / m_per_tile, b.y / m_per_tile);
            geo.line(a_t, b_t, w, BALLISTIC_Z, trail);
        }
    }

    let flashes: Vec<(Vec2, f32, BallisticFlashKind)> = if frame.flashes.is_empty() {
        frame
            .impacts
            .iter()
            .map(|&(p, a)| (p, a, BallisticFlashKind::Impact))
            .collect()
    } else {
        frame
            .flashes
            .iter()
            .map(|f| (f.pos, f.age_s, f.kind))
            .collect()
    };
    for (pos, age, kind) in flashes {
        let t = Vec2::new(pos.x / m_per_tile, pos.y / m_per_tile);
        let fade = (1.0 - (age / 2.5).clamp(0.0, 1.0)).clamp(0.15, 1.0);
        let r = px_to_tiles(6.0, px_per_tile).clamp(0.2, 1.2) * fade;
        let col = match kind {
            BallisticFlashKind::Impact => [1.0, 0.45 + 0.4 * fade, 0.12, 0.95 * fade],
            BallisticFlashKind::Intercept => [0.35, 1.0, 0.95, 0.95 * fade],
        };
        let ring = [
            t + Vec2::new(0.0, r),
            t + Vec2::new(r, 0.0),
            t + Vec2::new(0.0, -r),
            t + Vec2::new(-r, 0.0),
        ];
        geo.fan(t, &ring, BALLISTIC_Z, col);
    }
}

pub(crate) fn build_drone_ao_outlines(
    geo: &mut Geo,
    aos: &[DroneAo],
    preview: Option<(Vec2, Vec2)>,
    px_per_tile: f32,
) {
    let w = px_to_tiles(1.75, px_per_tile).max(0.07);
    let col = [0.35, 0.85, 1.0, 0.65];
    let paused = [0.55, 0.55, 0.6, 0.45];
    for ao in aos {
        let lo = ao.min.as_vec2();
        let hi = ao.max.as_vec2() + Vec2::ONE;
        let ring = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        geo.polyline(&ring, true, w, DRONE_AO_Z, if ao.paused { paused } else { col });
    }
    if let Some((lo, hi)) = preview {
        let ring = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        geo.polyline(&ring, true, w, DRONE_AO_Z, [0.55, 0.95, 1.0, 0.85]);
    }
}

/// Triangles (Threatened) and diamonds (Opportunity); rank 1 is the largest and brightest.
pub(crate) fn build_pressure_markers(geo: &mut Geo, book: &PressurePointBook, px_per_tile: f32) {
    let unit = px_to_tiles(14.0, px_per_tile).clamp(0.7, 8.0);
    for (rank, p) in pressure_ranks(book).into_iter().map(|(r, p)| (r, *p)) {
        let k = 1.0 - 0.18 * rank as f32;
        let size = unit * k.max(0.55);
        let c = p.tile.as_vec2() + Vec2::splat(0.5);
        match p.kind {
            PressureKind::Threatened => {
                let col = [1.0, 0.2, 0.2, 0.55 + 0.4 * k.max(0.0)];
                geo.tri(c + Vec2::new(0.0, size * 0.6), c + Vec2::new(-size * 0.5, -size * 0.4), c + Vec2::new(size * 0.5, -size * 0.4), PRESSURE_Z, col);
            }
            PressureKind::Opportunity => {
                let col = [0.2, 0.95, 0.45, 0.55 + 0.4 * k.max(0.0)];
                geo.quad(
                    c + Vec2::new(0.0, size * 0.55),
                    c + Vec2::new(-size * 0.5, 0.0),
                    c + Vec2::new(0.0, -size * 0.55),
                    c + Vec2::new(size * 0.5, 0.0),
                    PRESSURE_Z,
                    col,
                );
            }
        }
        // A ring in the owning faction's colour says whose point it is.
        let ring: Vec<Vec2> = (0..8)
            .map(|i| c + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 8.0) * (size * 0.62))
            .collect();
        geo.polyline(&ring, true, px_to_tiles(1.5, px_per_tile), PRESSURE_Z + 0.001, faction_color(p.side));
    }
}

/// `(rank within theater/side/kind starting at 0, point)`; the book keeps each group strongest first.
pub(crate) fn pressure_ranks(book: &PressurePointBook) -> Vec<(usize, &crate::combat::PressurePoint)> {
    let mut out = Vec::with_capacity(book.points.len());
    let mut last: Option<(u32, u8, PressureKind)> = None;
    let mut rank = 0;
    for p in &book.points {
        let key = (p.theater.0, p.side, p.kind);
        rank = if last == Some(key) { rank + 1 } else { 0 };
        last = Some(key);
        out.push((rank, p));
    }
    out
}

fn unit_icon(geo: &mut Geo, kind: UnitKind, c: Vec2, h: f32, w: f32, z: f32, ink: Rgba) {
    let ring = |rx: f32, ry: f32| -> Vec<Vec2> {
        (0..12).map(|i| c + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 12.0) * Vec2::new(rx, ry)).collect()
    };
    let x = |geo: &mut Geo| {
        geo.line(c + Vec2::new(-h, -h), c + Vec2::new(h, h), w, z, ink);
        geo.line(c + Vec2::new(-h, h), c + Vec2::new(h, -h), w, z, ink);
    };
    match kind {
        UnitKind::Infantry => x(geo),
        UnitKind::Armor => geo.polyline(&ring(h * 1.2, h * 0.7), true, w, z, ink),
        UnitKind::Mechanized => {
            x(geo);
            geo.polyline(&ring(h * 1.2, h * 0.7), true, w, z, ink);
        }
        UnitKind::Artillery => geo.fan(c, &ring(h * 0.35, h * 0.35), z, ink),
        UnitKind::Recon => geo.line(c + Vec2::new(-h, -h), c + Vec2::new(h, h), w, z, ink),
        UnitKind::Engineer => {
            geo.line(c + Vec2::new(-h * 0.6, -h), c + Vec2::new(-h * 0.6, h), w, z, ink);
            for dy in [-h, 0.0, h] {
                geo.line(c + Vec2::new(-h * 0.6, dy), c + Vec2::new(h * 0.7, dy), w, z, ink);
            }
        }
        UnitKind::AirDefense => {
            let arc: Vec<Vec2> = (0..=6)
                .map(|i| c + Vec2::new(0.0, -h * 0.5) + Vec2::from_angle(i as f32 * std::f32::consts::PI / 6.0) * h * 1.1)
                .collect();
            geo.polyline(&arc, false, w, z, ink);
            geo.line(c + Vec2::new(-h * 1.1, -h * 0.5), c + Vec2::new(h * 1.1, -h * 0.5), w, z, ink);
        }
    }
}

/// Edge length (tiles) of a formation symbol at this zoom.
#[must_use]
pub fn symbol_size_tiles(px_per_tile: f32) -> f32 {
    px_to_tiles(SYMBOL_PX, px_per_tile).clamp(SYMBOL_MIN_TILES, SYMBOL_MAX_TILES)
}

/// Amber corner mark on a symbol: some vehicle of this formation is missing a part.
fn build_damage_mark(geo: &mut Geo, tile: IVec2, px_per_tile: f32) {
    let s = symbol_size_tiles(px_per_tile);
    let c = tile.as_vec2() + Vec2::splat(0.5) + Vec2::new(s * 0.5, s * 0.375);
    let r = s * 0.2;
    let pts = [c + Vec2::new(0.0, -r), c + Vec2::new(r, 0.0), c + Vec2::new(0.0, r), c + Vec2::new(-r, 0.0)];
    geo.quad(pts[0], pts[1], pts[2], pts[3], SYMBOL_Z + 0.003, [1.0, 0.72, 0.05, 1.0]);
    geo.polyline(&pts, true, px_to_tiles(1.2, px_per_tile).min(r * 0.4), SYMBOL_Z + 0.004, [0.05, 0.05, 0.08, 1.0]);
}

/// One APP-6-style symbol from the shared [`UnitSymbol`] contract (MP-4).
pub(crate) fn build_formation_symbol(
    geo: &mut Geo,
    f: &Formation,
    viewer_slot: u8,
    selected: bool,
    px_per_tile: f32,
    pulse_t: f32,
) {
    let sym = UnitSymbol::from_formation(viewer_slot, f);
    let s = symbol_size_tiles(px_per_tile);
    let c = sym.tile.as_vec2() + Vec2::splat(0.5);
    let half = s * 0.5;
    let line_w = px_to_tiles(1.6, px_per_tile).min(s * 0.2);
    let fill = with_alpha(faction_color(sym.faction_slot), 0.62);
    let edge = [0.05, 0.05, 0.08, 1.0];
    let ink = [0.97, 0.97, 0.97, 1.0];
    let z = SYMBOL_Z;
    if sym.friend_frame() {
        let (a, b, d, e) = (c + Vec2::new(-half, -half * 0.75), c + Vec2::new(half, -half * 0.75), c + Vec2::new(half, half * 0.75), c + Vec2::new(-half, half * 0.75));
        geo.quad(a, b, d, e, z, fill);
        geo.polyline(&[a, b, d, e], true, line_w, z + 0.001, edge);
    } else {
        // Hostile diamond (Neutral/Unknown reuse diamond until dedicated frames ship).
        let r = half * 1.1;
        let pts = [c + Vec2::new(0.0, -r), c + Vec2::new(r, 0.0), c + Vec2::new(0.0, r), c + Vec2::new(-r, 0.0)];
        geo.quad(pts[0], pts[1], pts[2], pts[3], z, fill);
        geo.polyline(&pts, true, line_w, z + 0.001, edge);
    }
    // Engaged / broken: pulse contact halo (hotter when broken).
    if sym.status.engaged || sym.status.broken {
        let pulse = (pulse_t * std::f32::consts::TAU * 1.4).sin() * 0.5 + 0.5;
        let r = half * (1.25 + 0.18 * pulse);
        let ring: Vec<Vec2> = (0..16)
            .map(|i| {
                let ang = std::f32::consts::TAU * (i as f32) / 16.0;
                c + Vec2::new(ang.cos(), ang.sin()) * r
            })
            .collect();
        let col = if sym.status.broken {
            [0.95, 0.55, 0.15, 0.5 + 0.35 * pulse]
        } else {
            [1.0, 0.35 + 0.25 * pulse, 0.08, 0.55 + 0.35 * pulse]
        };
        geo.polyline(&ring, true, line_w * 1.4, z - 0.002, col);
    }
    unit_icon(geo, sym.kind, c, half * 0.45, line_w, z + 0.002, ink);

    // Strength (green to red) and morale (blue) bars under the frame.
    let bar_h = (s * 0.09).max(px_to_tiles(2.0, px_per_tile));
    let base_y = c.y - half * 0.75 - bar_h * 1.6;
    for (i, (v, col)) in [
        (f.strength, lerp_col([0.9, 0.15, 0.1, 1.0], [0.2, 0.85, 0.25, 1.0], f.strength)),
        (f.morale, [0.35, 0.6, 1.0, 1.0]),
    ]
    .into_iter()
    .enumerate()
    {
        let y = base_y - i as f32 * bar_h * 1.4;
        let (x0, x1) = (c.x - half, c.x + half);
        geo.quad(Vec2::new(x0, y - bar_h * 0.5), Vec2::new(x1, y - bar_h * 0.5), Vec2::new(x1, y + bar_h * 0.5), Vec2::new(x0, y + bar_h * 0.5), z, [0.0, 0.0, 0.0, 0.7]);
        let xv = x0 + (x1 - x0) * v.clamp(0.0, 1.0);
        geo.quad(Vec2::new(x0, y - bar_h * 0.5), Vec2::new(xv, y - bar_h * 0.5), Vec2::new(xv, y + bar_h * 0.5), Vec2::new(x0, y + bar_h * 0.5), z + 0.001, col);
    }
    // Dig-in: a brown underline growing with the works.
    if f.dug_in > 0.02 {
        let y = c.y + half * 0.75 + bar_h;
        geo.line(Vec2::new(c.x - half, y), Vec2::new(c.x - half + s * f.dug_in.clamp(0.0, 1.0), y), bar_h * 1.2, z, [0.55, 0.38, 0.18, 1.0]);
    }
    // Posture arrow.
    let toward = f.target.map(|t| (t.as_vec2() + Vec2::splat(0.5) - c).normalize_or_zero()).filter(|d| *d != Vec2::ZERO);
    let arrow = |geo: &mut Geo, dir: Vec2, len: f32, col: Rgba| {
        let tip = c + dir * (half + len);
        let from = c + dir * half;
        geo.line(from, tip, line_w * 1.6, z + 0.003, col);
        let side = Vec2::new(-dir.y, dir.x);
        geo.tri(tip + dir * (len * 0.3), tip + side * (len * 0.3), tip - side * (len * 0.3), z + 0.003, col);
    };
    match f.posture {
        Posture::Attack => arrow(geo, toward.unwrap_or(Vec2::X), s * 0.9, [1.0, 0.25, 0.15, 1.0]),
        Posture::Move => arrow(geo, toward.unwrap_or(Vec2::X), s * 0.5, [0.95, 0.9, 0.3, 1.0]),
        Posture::Retreat => arrow(geo, -toward.unwrap_or(Vec2::X), s * 0.7, [1.0, 0.6, 0.1, 1.0]),
        Posture::Hold => {}
    }
    if selected {
        let r = half * 1.35;
        let ring = [c + Vec2::new(-r, -r), c + Vec2::new(r, -r), c + Vec2::new(r, r), c + Vec2::new(-r, r)];
        geo.polyline(&ring, true, line_w * 1.8, z + 0.004, [1.0, 0.92, 0.2, 1.0]);
    }
}

// ---------------------------------------------------------------------------------------------
// Controls feedback: drag box and order markers
// ---------------------------------------------------------------------------------------------

/// Rubber-band box while the player drags a selection.
pub(crate) fn build_drag_box(geo: &mut Geo, lo: Vec2, hi: Vec2, px_per_tile: f32) {
    let ring = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    geo.quad(ring[0], ring[1], ring[2], ring[3], SYMBOL_Z - 0.01, [1.0, 0.92, 0.2, 0.12]);
    geo.polyline(&ring, true, px_to_tiles(1.5, px_per_tile), SYMBOL_Z - 0.005, [1.0, 0.92, 0.2, 0.9]);
}

/// Brief marker for an issued order: a shape by kind at the target, a red X over the formation when the
/// order was refused. It fades over its lifetime.
pub(crate) fn build_order_marker(geo: &mut Geo, m: &OrderMarker, px_per_tile: f32) {
    let z = SYMBOL_Z + 0.02;
    let size = px_to_tiles(18.0, px_per_tile).clamp(0.8, 10.0);
    let w = px_to_tiles(2.0, px_per_tile).max(0.05);
    let fade = (1.0 - m.age_s / 3.5).clamp(0.25, 1.0);
    let ring = |geo: &mut Geo, c: Vec2, r: f32, col: Rgba| {
        let pts: Vec<Vec2> =
            (0..12).map(|i| c + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 12.0) * r).collect();
        geo.polyline(&pts, true, w, z, col);
    };
    match m.state {
        MarkerState::Rejected(_) => {
            let c = m.from;
            let h = size * 0.5;
            let col = [1.0, 0.2, 0.15, fade.max(0.5)];
            geo.line(c + Vec2::new(-h, -h), c + Vec2::new(h, h), w * 1.8, z, col);
            geo.line(c + Vec2::new(-h, h), c + Vec2::new(h, -h), w * 1.8, z, col);
            ring(geo, c, size * 0.75, col);
        }
        MarkerState::Pending | MarkerState::Accepted => {
            let c = m.target;
            let a = if matches!(m.state, MarkerState::Accepted) { fade } else { 0.6 };
            match m.kind {
                DeploymentKind::Move(_) => {
                    let col = [0.95, 0.9, 0.3, a];
                    ring(geo, c, size * 0.5, col);
                    geo.fan(c, &[c + Vec2::new(0.1, 0.0), c + Vec2::new(0.0, 0.1), c + Vec2::new(-0.1, 0.0), c + Vec2::new(0.0, -0.1)], z, col);
                }
                DeploymentKind::Attack(_) => {
                    let col = [1.0, 0.25, 0.15, a];
                    ring(geo, c, size * 0.5, col);
                    geo.line(c + Vec2::new(-size * 0.7, 0.0), c + Vec2::new(size * 0.7, 0.0), w, z, col);
                    geo.line(c + Vec2::new(0.0, -size * 0.7), c + Vec2::new(0.0, size * 0.7), w, z, col);
                }
                DeploymentKind::Reinforce { .. } => ring(geo, c, size * 0.55, [0.3, 0.6, 1.0, a]),
                DeploymentKind::Fortify(_) => {
                    let h = size * 0.4;
                    let corners = [c + Vec2::new(-h, -h), c + Vec2::new(h, -h), c + Vec2::new(h, h), c + Vec2::new(-h, h)];
                    geo.polyline(&corners, true, w, z, [0.7, 0.5, 0.25, a]);
                }
                DeploymentKind::Hold => ring(geo, c, size * 0.45, [0.85, 0.85, 0.9, a]),
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Sync
// ---------------------------------------------------------------------------------------------

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn px_per_tile(trace: &MainWorldCameraOrthoTrace) -> f32 {
    if trace.fixed_width > 0.0 && trace.view_pixels.x > 0.0 {
        trace.view_pixels.x / trace.fixed_width
    } else {
        1.0
    }
}

/// Zoom band: strokes are pixel-sized, so rebuild when px/tile moves by roughly 12%.
fn zoom_band(px: f32) -> i64 {
    (px.max(0.05).log2() * 6.0).round() as i64
}

#[derive(Default)]
pub(crate) struct LayerState {
    wash: WashLayer,
    built_key: Option<u64>,
    mesh: Option<Handle<Mesh>>,
    material: Option<Handle<ColorMaterial>>,
    /// Last build produced geometry (empty builds never reach `Assets<Mesh>`; see `upload_layer_mesh`).
    has_geometry: bool,
}

/// The district wash part: its own mesh and entity, present only while a growth switch is on.
#[derive(Default)]
struct WashLayer {
    key: Option<u64>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
    shown: bool,
}

impl WashLayer {
    /// `key` is [`FrontOverlaySources::growth_key`]; `show` is false outside the top-down view.
    #[allow(clippy::too_many_arguments)]
    fn sync(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<ColorMaterial>,
        material: &mut Option<Handle<ColorMaterial>>,
        key: Option<u64>,
        show: bool,
        build: impl FnOnce() -> Geo,
    ) {
        let Some(key) = key else {
            if let Some(e) = self.entity {
                commands.entity(e).try_despawn();
            }
            *self = Self::default();
            return;
        };
        let want = if show { Visibility::Visible } else { Visibility::Hidden };
        let alive = self.entity.filter(|e| commands.get_entity(*e).is_ok());
        let mut drawn = self.mesh.as_ref().map(Handle::id);
        if show && self.key != Some(key) && crate::render::upload_layer_mesh(meshes, &mut self.mesh, build().into_mesh()) {
            self.key = Some(key);
        }
        let Some(mesh) = self.mesh.clone() else {
            return;
        };
        match alive {
            Some(e) => {
                if drawn.replace(mesh.id()) != Some(mesh.id()) {
                    commands.entity(e).try_insert(Mesh2d(mesh));
                }
                if self.shown != show {
                    commands.entity(e).try_insert(want);
                }
            }
            None if show => {
                let material = material.get_or_insert_with(|| materials.add(ColorMaterial::from_color(Color::WHITE))).clone();
                self.entity = Some(
                    commands.spawn((Mesh2d(mesh), MeshMaterial2d(material), Transform::default(), want, Pickable::IGNORE)).id(),
                );
            }
            None => {}
        }
        self.shown = show;
    }
}

/// The controls' state this layer draws (bundled to stay under the system parameter limit).
#[derive(SystemParam)]
pub(crate) struct FrontControlsView<'w> {
    selected: Option<Res<'w, SelectedFormation>>,
    drag: Option<Res<'w, FrontDragBox>>,
    feedback: Option<Res<'w, FrontOrderFeedback>>,
    settings: Option<Res<'w, FrontOverlaySettings>>,
    motion: Option<Res<'w, crate::gui::ReducedMotionSettings>>,
}

/// Everything the front overlay draws, read once per frame. Shared by this top-down layer and the
/// PixelWorld3D drape (`render::pixel_world`), so both views draw the same books the same way.
#[derive(SystemParam)]
pub(crate) struct FrontOverlaySources<'w, 's> {
    ctl: FrontControlsView<'w>,
    front: Option<Res<'w, FrontlineState>>,
    theaters: Option<Res<'w, TheaterBook>>,
    pressure: Option<Res<'w, PressurePointBook>>,
    balance: Option<Res<'w, FrontBalance>>,
    missions: Option<Res<'w, MissionBook>>,
    drone_tool: Option<Res<'w, DroneAoTool>>,
    ballistic: Option<Res<'w, BallisticPresentFrame>>,
    contacts: Option<Res<'w, CombatContactFlashBook>>,
    growth: Option<Res<'w, MinimapPressureMarkers>>,
    world_gen: Option<Res<'w, WorldGenParams>>,
    heights: Option<Res<'w, WorldGenDenseTerrainCache>>,
    water: Option<Res<'w, WorldWaterGrid>>,
    formations: Query<'w, 's, (Entity, &'static Formation)>,
    damage: Query<'w, 's, (&'static FormationMember, &'static MemberDamage)>,
}

impl FrontOverlaySources<'_, '_> {
    pub(crate) fn settings(&self) -> FrontOverlaySettings {
        self.ctl.settings.as_deref().copied().unwrap_or_default()
    }

    fn still(&self) -> bool {
        crate::render::pixel_world::motion_still(self.ctl.motion.as_deref())
    }

    fn selected(&self) -> Vec<Entity> {
        self.ctl.selected.as_deref().map(|s| s.0.clone()).unwrap_or_default()
    }

    fn drag_rect(&self) -> Option<(Vec2, Vec2)> {
        self.ctl.drag.as_deref().and_then(FrontDragBox::rect)
    }

    fn markers(&self) -> Vec<OrderMarker> {
        self.ctl.feedback.as_deref().map(|f| f.markers.clone()).unwrap_or_default()
    }

    fn sorted_formations(&self) -> Vec<(Entity, &Formation)> {
        let mut fs: Vec<(Entity, &Formation)> = self.formations.iter().collect();
        fs.sort_by_key(|(e, _)| e.to_bits());
        fs
    }

    /// Formations with at least one vehicle missing a part.
    fn damaged_formations(&self) -> BTreeSet<Entity> {
        self.damage.iter().filter(|(_, d)| d.lost.any()).map(|(m, _)| m.formation).collect()
    }

    /// Content key: books, formations, selection, drag box, markers, zoom band, and front pulse.
    pub(crate) fn content_key(&self, px: f32, pulse_t: f32) -> u64 {
        let settings = self.settings();
        let mut key = mix64(
            zoom_band(px) as u64
                ^ (u64::from(settings.fronts)
                    | u64::from(settings.theaters) << 1
                    | u64::from(settings.pressure) << 2
                    | u64::from(settings.formations) << 3
                    | u64::from(settings.labels) << 4
                    | u64::from(settings.territory) << 5
                    | u64::from(settings.zoc) << 6
                    | u64::from(self.still()) << 7)
                    << 40,
        );
        // Contested dash / engaged halo animate ~5 Hz — only while something actually pulses: with
        // the fronts overlay on but no contested stretch, the whole layer re-meshed 5x a second.
        let contest_band = self.balance.as_deref().map_or(0.3, |b| b.front.contest_band);
        let needs_pulse = (settings.fronts && self.front.as_deref().is_some_and(|f| front_has_contested_stretch(f, contest_band)))
            || self.sorted_formations().iter().any(|(_, f)| f.engaged)
            || self.contacts.as_deref().is_some_and(|c| !c.flashes.is_empty());
        if needs_pulse && !self.still() {
            key = mix64(key ^ ((pulse_t * 5.0).floor() as i64 as u64));
        }
        if let Some(f) = self.front.as_deref() {
            key = mix64(key ^ f.revision);
        }
        if let Some(t) = self.theaters.as_deref() {
            key = mix64(key ^ t.source_revision ^ (t.theaters.len() as u64) << 32);
        }
        if let Some(p) = self.pressure.as_deref() {
            // Not `source_tick`: it moves on every derive even when no marker changed (points are hashed below).
            key = mix64(key ^ (p.source_theater_revision << 20) ^ p.points.len() as u64);
            for pt in &p.points {
                key = mix64(key ^ (pt.tile.x as u32 as u64) ^ (pt.tile.y as u32 as u64) << 32 ^ (pt.score * 64.0) as u64);
            }
        }
        for (e, f) in &self.sorted_formations() {
            key = mix64(
                key ^ e.to_bits()
                    ^ (f.tile.x as u32 as u64) << 8
                    ^ (f.tile.y as u32 as u64) << 24
                    ^ ((f.strength * 32.0) as u64) << 40
                    ^ ((f.morale * 32.0) as u64) << 46
                    ^ (f.posture as u64) << 52
                    ^ ((f.dug_in * 8.0) as u64) << 56
                    ^ u64::from(f.engaged) << 60
                    ^ f.target.map_or(0, |t| (t.x as u32 as u64) ^ (t.y as u32 as u64) << 16),
            );
        }
        for e in self.damaged_formations() {
            key = mix64(key ^ e.to_bits().rotate_left(29));
        }
        if let Some(c) = self.contacts.as_deref() {
            key = mix64(key ^ c.flashes.len() as u64);
            for f in &c.flashes {
                key = mix64(
                    key ^ (f.tile.x as u32 as u64)
                        ^ (f.tile.y as u32 as u64) << 16
                        ^ f.until_tick << 32
                        ^ u64::from(f.destroyed) << 48,
                );
            }
        }
        for e in &self.selected() {
            key = mix64(key ^ e.to_bits());
        }
        if let Some((lo, hi)) = self.drag_rect() {
            key = mix64(
                key ^ ((lo.x * 16.0) as i64 as u64)
                    ^ ((lo.y * 16.0) as i64 as u64) << 16
                    ^ ((hi.x * 16.0) as i64 as u64) << 32
                    ^ ((hi.y * 16.0) as i64 as u64) << 48,
            );
        }
        for m in &self.markers() {
            let state = match m.state {
                MarkerState::Pending => 1u64,
                MarkerState::Accepted => 2,
                MarkerState::Rejected(_) => 3,
            };
            // Age in 0.2 s steps: markers fade, so the mesh rebuilds a few times a second while one is alive.
            key = mix64(key ^ m.id ^ state << 40 ^ ((m.age_s * 5.0) as u64) << 44 ^ ((m.target.x * 4.0) as i64 as u64) << 8);
        }
        if let Some(book) = self.missions.as_deref() {
            key = mix64(key ^ book.drone_aos.len() as u64 ^ book.sorties_ok);
            for ao in book.drone_aos.values() {
                key = mix64(
                    key ^ ao.id
                        ^ (ao.min.x as u32 as u64) << 8
                        ^ (ao.max.y as u32 as u64) << 24
                        ^ u64::from(ao.paused),
                );
            }
        }
        if let Some(t) = self.drone_tool.as_deref() {
            key = mix64(key ^ u64::from(t.armed) ^ t.next_ao_id);
            if let Some((lo, hi)) = drone_ao_preview_rect(t, px) {
                key = mix64(
                    key ^ ((lo.x * 16.0) as i64 as u64)
                        ^ ((hi.y * 16.0) as i64 as u64) << 32,
                );
            }
        }
        if let Some(b) = self.ballistic.as_deref() {
            // The frame is rebuilt (revision bumped) every tick; only moving content needs that.
            // With nothing in flight or flashing, key on the static coverage rings instead.
            key = mix64(key ^ b.radar_hidden_revision.rotate_left(41));
            let live = b.in_flight > 0 || !b.trail_segments.is_empty() || !b.impacts.is_empty() || !b.flashes.is_empty();
            if live {
                key = mix64(
                    key ^ b.revision
                        ^ b.in_flight as u64
                        ^ (b.trail_segments.len() as u64) << 16
                        ^ (b.impacts.len() as u64) << 32,
                );
            } else {
                key = mix64(key ^ (b.coverage_rings.len() as u64) << 20);
                for r in &b.coverage_rings {
                    key = mix64(
                        key ^ r.center_m.x.to_bits() as u64
                            ^ (r.center_m.y.to_bits() as u64) << 32
                            ^ (r.radius_m.to_bits() as u64).rotate_left(17)
                            ^ u64::from(r.ew) << 63,
                    );
                }
            }
        }
        key
    }

    /// Content key of the district wash: switches, strength steps, district shape and zoom band (the
    /// edge is pixel-sized). No clock, so pulses leave it alone. `None` while every switch is off.
    pub(crate) fn growth_key(&self, px: f32) -> Option<u64> {
        let bands = &self.growth.as_deref().filter(|g| !g.0.is_empty())?.0;
        let mut key = mix64(zoom_band(px) as u64);
        for band in bands {
            let MinimapMarkerKind::Pressure { usage, level } = band.kind else {
                continue;
            };
            key = mix64(key ^ (usage as u64) << 8 ^ u64::from(growth_level_step(level)));
            key = mix64(key ^ u64::from(band.a.x.to_bits()) ^ u64::from(band.a.y.to_bits()) << 32);
            key = mix64(key ^ u64::from(band.b.x.to_bits()) ^ u64::from(band.b.y.to_bits()) << 32);
        }
        Some(key)
    }

    /// The district wash alone; [`Self::build_geometry`] leaves it out so each view can cache it.
    pub(crate) fn growth_geometry(&self, px: f32) -> Geo {
        let mut geo = Geo::default();
        if let Some(g) = self.growth.as_deref() {
            build_growth_pressure_wash(&mut geo, g, px);
        }
        geo
    }

    /// Tile-space geometry of every enabled layer at `px` screen pixels per tile.
    pub(crate) fn build_geometry(&self, px: f32, pulse_t: f32) -> Geo {
        let settings = self.settings();
        let contest_band = self.balance.as_deref().map_or(0.3, |b| b.front.contest_band);
        // Reduced motion: every pulse and dash rests at its mid point, still marking the contact.
        let pulse_t = if self.still() { 0.0 } else { pulse_t };
        let selected = self.selected();
        let mut geo = Geo::default();
        if settings.territory {
            if let Some(f) = self.front.as_deref() {
                build_territory_tints(&mut geo, &f.ownership);
            }
        }
        if settings.zoc {
            if let Some(b) = self.balance.as_deref() {
                build_zoc_halos(
                    &mut geo,
                    &self.sorted_formations(),
                    b,
                    px,
                    self.world_gen.as_deref(),
                    self.heights.as_deref(),
                    self.water.as_deref(),
                );
            }
        }
        if settings.theaters {
            if let Some(t) = self.theaters.as_deref() {
                build_theater_outlines(&mut geo, t, px);
            }
        }
        if settings.fronts {
            if let Some(f) = self.front.as_deref() {
                build_front_lines(&mut geo, f, px, contest_band, pulse_t);
            }
        }
        if settings.pressure {
            if let Some(p) = self.pressure.as_deref() {
                build_pressure_markers(&mut geo, p, px);
            }
        }
        {
            let aos: Vec<DroneAo> = self
                .missions
                .as_deref()
                .map(|b| {
                    b.drone_aos
                        .values()
                        .filter(|a| a.faction_slot == PLAYER_SLOT)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let preview = self
                .drone_tool
                .as_deref()
                .and_then(|t| drone_ao_preview_rect(t, px));
            if !aos.is_empty() || preview.is_some() {
                build_drone_ao_outlines(&mut geo, &aos, preview, px);
            }
        }
        if let Some(b) = self.ballistic.as_deref() {
            if !b.trail_segments.is_empty() || !b.impacts.is_empty() {
                build_ballistic_present(&mut geo, b, px);
            }
            build_radar_hidden(&mut geo, &b.radar_hidden, px);
        }
        if let Some(c) = self.contacts.as_deref() {
            build_contact_flashes(&mut geo, c, px, pulse_t);
        }
        // MP-5 zoom band: APP-6 symbols far; near zoom defers to formation_view vehicle sprites
        // (selected units keep a symbol so the selection ring still reads).
        if settings.formations {
            let near = px >= crate::presentation::FORMATION_VEHICLE_PX_MIN;
            let damaged = self.damaged_formations();
            for (e, f) in &self.sorted_formations() {
                let is_sel = selected.contains(e);
                if near && !is_sel {
                    continue;
                }
                build_formation_symbol(
                    &mut geo,
                    f,
                    PLAYER_SLOT,
                    is_sel,
                    px,
                    pulse_t,
                );
                if !near && damaged.contains(e) {
                    build_damage_mark(&mut geo, f.tile, px);
                }
            }
        }
        if let Some((lo, hi)) = self.drag_rect() {
            build_drag_box(&mut geo, lo, hi, px);
        }
        for m in &self.markers() {
            build_order_marker(&mut geo, m, px);
        }
        geo
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_world_map_front_overlay(
    mut commands: Commands,
    base: Res<State<BaseState>>,
    mode: Option<Res<WorldPresentationMode>>,
    src: FrontOverlaySources,
    time: Res<Time>,
    trace: Option<Res<MainWorldCameraOrthoTrace>>,
    mut layer: Query<(Entity, &mut Visibility, &Mesh2d), With<WorldMapFrontLayer>>,
    labels: Query<Entity, With<WorldMapFrontLabel>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut state: Local<LayerState>,
) {
    let tactical = mode.as_deref().is_none_or(|m| m.is_tactical());
    if !matches!(base.get(), BaseState::Simulation) || !tactical {
        // PixelWorld3D (or leaving the sim): hide the layer and drop labels; the mesh is kept for the way back.
        // PixelWorld3D drapes the same geometry over its voxel terrain (`render::pixel_world`).
        for (_, mut v, _) in &mut layer {
            v.set_if_neq(Visibility::Hidden);
        }
        for e in &labels {
            commands.entity(e).despawn();
        }
        state.built_key = None;
        let LayerState { wash, material, .. } = &mut *state;
        wash.sync(&mut commands, &mut meshes, &mut materials, material, src.growth_key(1.0), false, Geo::default);
        return;
    }
    let settings = src.settings();
    let default_trace = MainWorldCameraOrthoTrace::default();
    let px = px_per_tile(trace.as_deref().unwrap_or(&default_trace));
    let markers = src.markers();
    let pulse_t = time.elapsed_secs();
    let key = src.content_key(px, pulse_t);
    let theaters = src.theaters.as_ref();
    let pressure = src.pressure.as_ref();

    let material = state.material.get_or_insert_with(|| materials.add(ColorMaterial::from_color(Color::WHITE))).clone();
    {
        let LayerState { wash, material, .. } = &mut *state;
        wash.sync(&mut commands, &mut meshes, &mut materials, material, src.growth_key(px), true, || src.growth_geometry(px));
    }

    if state.built_key != Some(key) {
        let geo = src.build_geometry(px, pulse_t);
        state.has_geometry = crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh, geo.into_mesh());

        for e in &labels {
            commands.entity(e).despawn();
        }
        if px >= 1.5 && (settings.labels || markers.iter().any(|m| matches!(m.state, MarkerState::Rejected(_)))) {
            let scale = px_to_tiles(13.0, px) / 32.0;
            let mut spawn_label = |text: String, at: Vec2, color: Color| {
                commands.spawn((
                    WorldMapFrontLabel,
                    Text2d::new(text),
                    TextFont { font_size: FontSize::Px(32.0), ..default() },
                    TextColor(color),
                    bevy::sprite::Anchor::CENTER,
                    Transform::from_translation(at.extend(LABEL_Z)).with_scale(Vec3::splat(scale)),
                    Pickable::IGNORE,
                ));
            };
            for m in &markers {
                if let MarkerState::Rejected(why) = m.state {
                    spawn_label(
                        format!("refused: {}", reject_text(why)),
                        m.from + Vec2::new(0.0, px_to_tiles(26.0, px)),
                        Color::srgba(1.0, 0.35, 0.3, 1.0),
                    );
                }
            }
            if settings.labels && settings.theaters {
                if let Some(t) = theaters.as_deref() {
                    for th in &t.theaters {
                        spawn_label(
                            format!("T{} ({}v{})", th.id.0, th.pair.0, th.pair.1),
                            th.centroid + Vec2::splat(0.5),
                            Color::srgba(0.92, 0.95, 1.0, 0.9),
                        );
                    }
                }
            }
            if settings.labels && settings.pressure {
                if let Some(p) = pressure.as_deref() {
                    let unit = px_to_tiles(14.0, px).clamp(0.7, 8.0);
                    for (rank, pt) in pressure_ranks(p) {
                        spawn_label(
                            format!("{}", rank + 1),
                            pt.tile.as_vec2() + Vec2::new(0.5, 0.5 - unit * 0.75),
                            Color::srgba(1.0, 1.0, 1.0, 0.85),
                        );
                    }
                }
            }
        }
        state.built_key = Some(key);
    }

    let want = if state.has_geometry { Visibility::Visible } else { Visibility::Hidden };
    let Some(mesh_handle) = state.mesh.clone() else {
        return;
    };
    if layer.is_empty() {
        commands.spawn((
            WorldMapFrontLayer,
            Mesh2d(mesh_handle),
            MeshMaterial2d(material),
            // Just above the district wash (z 0), so fronts and symbols always sort over it.
            Transform::from_xyz(0.0, 0.0, 0.001),
            want,
            Pickable::IGNORE,
        ));
    } else {
        for (e, mut v, drawn) in &mut layer {
            v.set_if_neq(want);
            if drawn.0 != mesh_handle {
                // Re-point after a stale-handle reallocation.
                commands.entity(e).try_insert(Mesh2d(mesh_handle.clone()));
            }
        }
    }
}

pub struct WorldMapFrontMeshPlugin;

impl Plugin for WorldMapFrontMeshPlugin {
    fn build(&self, app: &mut App) {
        // Drawing only; the controls (`gui::front_controls`) own selection, orders and feedback.
        app.add_systems(Update, sync_world_map_front_overlay.after(FrontControlsSet));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::front::{FrontCell, FrontPolyline, FrontSegment};

    fn front_with_margin(margin: f32) -> FrontlineState {
        // Vertical boundary at x = 3 between slot 0 (x = 2) and slot 1 (x = 3), 4 rows.
        let mut cells = Vec::new();
        for y in 0..4 {
            cells.push(FrontCell { tile: IVec2::new(2, y), owner: 0, facing: 1, contested: false, margin });
            cells.push(FrontCell { tile: IVec2::new(3, y), owner: 1, facing: 0, contested: false, margin });
        }
        FrontlineState {
            segments: vec![FrontSegment {
                pair: (0, 1),
                cells,
                polylines: vec![FrontPolyline {
                    points: vec![IVec2::new(3, 0), IVec2::new(3, 4)],
                    left_slot: 0,
                    right_slot: 1,
                    closed: false,
                    edge_count: 4,
                }],
                contested_cells: 0,
                length_m: 100.0,
            }],
            revision: 1,
            ..default()
        }
    }

    #[test]
    fn contested_front_is_hotter_and_thicker_than_a_firm_one() {
        let mut hot = Geo::default();
        let mut firm = Geo::default();
        build_front_lines(&mut hot, &front_with_margin(0.02), 20.0, 0.3, 0.0);
        build_front_lines(&mut firm, &front_with_margin(0.9), 20.0, 0.3, 0.0);
        assert!(!hot.positions.is_empty() && !firm.positions.is_empty());
        // Contested glow is red-hot; firm two-tone starts with a soft glow then faction colours.
        assert!(hot.colors.iter().any(|c| c[0] > 0.9 && c[1] < 0.55), "{:?}", hot.colors[0]);
        assert!(firm.colors.len() > hot.colors.len() / 2, "firm draws two-tone + arrows");
        let width = |g: &Geo| (g.positions[1][0] - g.positions[0][0]).abs().max((g.positions[1][1] - g.positions[0][1]).abs());
        assert!(width(&hot) >= width(&firm) * 0.9, "contested glow at least as wide");
    }

    #[test]
    fn a_damaged_formation_gets_one_mark_far_out_until_repaired() {
        use crate::combat::{LostParts, OverwatchRole, VehiclePart};
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let formation = world.spawn(Formation::new(0, UnitKind::Armor, IVec2::new(5, 5))).id();
        let member = world
            .spawn(FormationMember {
                formation,
                slot_id: 0,
                slot_offset: IVec2::ZERO,
                tile: IVec2::new(5, 5),
                overwatch: OverwatchRole::Cover,
            })
            .id();
        let drawn = |world: &mut World, px: f32| {
            world
                .run_system_once(move |src: FrontOverlaySources| {
                    (src.build_geometry(px, 0.0).positions.len(), src.content_key(px, 0.0))
                })
                .unwrap()
        };
        let mut mark = Geo::default();
        build_damage_mark(&mut mark, IVec2::new(5, 5), 4.0);
        let whole = drawn(&mut world, 4.0);
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::Engine);
        lost.lose(VehiclePart::Gun);
        world.entity_mut(member).insert(MemberDamage { lost, ..default() });
        let broken = drawn(&mut world, 4.0);
        assert_eq!(broken.0, whole.0 + mark.positions.len(), "one mark for two lost parts");
        assert_ne!(broken.1, whole.1, "the layer rebuilds");
        world.entity_mut(member).remove::<MemberDamage>();
        assert_eq!(drawn(&mut world, 4.0), whole, "repaired");
    }

    #[test]
    fn growth_switches_wash_each_district_and_off_draws_nothing() {
        use crate::gui::construction_growth_inspector::GrowthUsage;
        use crate::gui::hud::minimap_markers::MinimapMarker;
        use bevy::ecs::system::RunSystemOnce;

        let band = |usage, level, x: f32| MinimapMarker {
            kind: MinimapMarkerKind::Pressure { usage, level },
            a: Vec2::new(x, 0.0),
            b: Vec2::new(x + 80.0, 256.0),
        };
        let bands = [band(GrowthUsage::Homes, 255, 0.0), band(GrowthUsage::Homes, 0, 100.0), band(GrowthUsage::Industry, 255, 200.0)];
        let mut world = World::new();
        world.init_resource::<MinimapPressureMarkers>();
        let drawn = |world: &mut World| {
            world
                .run_system_once(|src: FrontOverlaySources| (src.growth_geometry(4.0), src.growth_key(4.0)))
                .unwrap()
        };
        let (off, off_key) = drawn(&mut world);
        assert!(off.positions.is_empty(), "off draws nothing");

        world.resource_mut::<MinimapPressureMarkers>().0 = bands.to_vec();
        let (on, on_key) = drawn(&mut world);
        assert!(off_key.is_none() && on_key.is_some(), "the wash exists only while a switch is on");
        assert!(on.positions.iter().all(|p| p[2] <= TERRITORY_Z + 0.005), "stays on the ground in the voxel view");
        for tri in on.indices.chunks_exact(3) {
            let v: Vec<Vec2> = tri.iter().map(|&i| Vec2::new(on.positions[i as usize][0], on.positions[i as usize][1])).collect();
            let size = v[0].max(v[1]).max(v[2]) - v[0].min(v[1]).min(v[2]);
            assert!(size.x * size.y <= 4096.0, "a big district is cut small enough for the voxel drape: {size}");
        }
        for b in &bands {
            // The fill's first corner sits exactly on the band's corner; edge strokes are offset from it.
            let i = on.positions.iter().position(|p| p[0] == b.a.x && p[1] == b.a.y).expect("district drawn");
            let c = marker_colour(b.kind).to_linear();
            assert_eq!(on.colors[i], [c.red, c.green, c.blue, c.alpha * GROWTH_WASH_ALPHA]);
            assert!(on.colors[i][3] < 0.3, "streets stay visible");
        }

        world.resource_mut::<MinimapPressureMarkers>().0.clear();
        let (cleared, cleared_key) = drawn(&mut world);
        assert!(cleared.positions.is_empty() && cleared_key == off_key);
    }

    #[test]
    fn a_pulse_keeps_the_district_wash_and_a_new_strength_rebuilds_it() {
        use crate::gui::construction_growth_inspector::GrowthUsage;
        use crate::gui::hud::minimap_markers::MinimapMarker;

        let band = |level| MinimapMarker {
            kind: MinimapMarkerKind::Pressure { usage: GrowthUsage::Homes, level },
            a: Vec2::ZERO,
            b: Vec2::new(80.0, 256.0),
        };
        let mut world = World::new();
        world.insert_resource(State::new(BaseState::Simulation));
        world.init_resource::<Time>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<ColorMaterial>>();
        world.insert_resource(front_with_margin(0.02));
        world.insert_resource(MinimapPressureMarkers(vec![band(255)]));
        let sync = world.register_system(sync_world_map_front_overlay);
        world.run_system(sync).unwrap();

        // The wash is the only mesh entity without the front layer marker.
        let wash_mesh = |world: &mut World| {
            let mut q = world.query_filtered::<&Mesh2d, Without<WorldMapFrontLayer>>();
            q.iter(world).map(|m| m.0.clone()).next()
        };
        let handle = wash_mesh(&mut world).expect("wash drawn");
        let count = |world: &World| world.resource::<Assets<Mesh>>().get(&handle).map(Mesh::count_vertices);
        let built = count(&world);
        // Stand-in contents: they survive unless the wash is uploaded again.
        let mut marker = Geo::default();
        marker.tri(Vec2::ZERO, Vec2::X, Vec2::Y, TERRITORY_Z, [1.0; 4]);
        let _ = world.resource_mut::<Assets<Mesh>>().insert(&handle, marker.into_mesh());

        world.resource_mut::<Time>().advance_by(std::time::Duration::from_millis(450));
        world.run_system(sync).unwrap();
        assert_eq!(count(&world), Some(3), "a pulse does not rebuild the wash");

        world.resource_mut::<MinimapPressureMarkers>().0 = vec![band(0)];
        world.run_system(sync).unwrap();
        assert_eq!(count(&world), built, "a changed strength does");

        world.resource_mut::<MinimapPressureMarkers>().0.clear();
        world.run_system(sync).unwrap();
        assert!(wash_mesh(&mut world).is_none(), "off leaves nothing");
    }

    #[test]
    fn chaikin_adds_points_and_preserves_ends() {
        let raw = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 4.0), Vec2::new(0.0, 8.0)];
        let s = chaikin_smooth(&raw, false, 2);
        assert!(s.len() > raw.len());
        assert!((s[0] - raw[0]).length() < 1e-5);
        assert!((s[s.len() - 1] - raw[2]).length() < 1e-5);
    }

    #[test]
    fn friend_and_hostile_frames_differ_and_every_kind_has_an_icon() {
        let mut f = Formation::new(0, UnitKind::Infantry, IVec2::new(5, 5));
        let (mut a, mut b) = (Geo::default(), Geo::default());
        build_formation_symbol(&mut a, &f, 0, false, 10.0, 0.0);
        f.faction_slot = 1;
        build_formation_symbol(&mut b, &f, 0, false, 10.0, 0.0);
        assert_ne!(a.positions, b.positions);
        for kind in UnitKind::ALL {
            let mut with = Geo::default();
            unit_icon(&mut with, kind, Vec2::new(5.0, 5.0), 0.3, 0.05, 1.0, [1.0; 4]);
            assert!(!with.positions.is_empty(), "{kind:?}");
        }
    }

    #[test]
    fn order_markers_and_drag_box_draw_and_refusals_are_red_x() {
        use crate::combat::DeploymentReject;
        let mk = |state| OrderMarker {
            id: 1,
            kind: DeploymentKind::Attack(IVec2::new(8, 8)),
            target: Vec2::new(8.5, 8.5),
            from: Vec2::new(2.5, 2.5),
            state,
            age_s: 0.5,
        };
        let (mut ok, mut bad, mut boxg) = (Geo::default(), Geo::default(), Geo::default());
        build_order_marker(&mut ok, &mk(MarkerState::Accepted), 20.0);
        build_order_marker(&mut bad, &mk(MarkerState::Rejected(DeploymentReject::Broken)), 20.0);
        build_drag_box(&mut boxg, Vec2::new(1.0, 1.0), Vec2::new(5.0, 4.0), 20.0);
        assert!(!ok.positions.is_empty() && !bad.positions.is_empty() && !boxg.positions.is_empty());
        // The refusal sits on the formation, the order marker on the target.
        let near = |g: &Geo, p: Vec2| g.positions.iter().any(|v| (Vec2::new(v[0], v[1]) - p).length() < 1.5);
        assert!(near(&bad, Vec2::new(2.5, 2.5)) && !near(&bad, Vec2::new(8.5, 8.5)));
        assert!(near(&ok, Vec2::new(8.5, 8.5)));
    }

    #[test]
    fn territory_tint_alpha_tracks_control_and_contested_adds_hatch() {
        let firm = CellOwnership {
            owner: 0,
            owner_control: 0.9,
            rival: None,
            contested: false,
        };
        let weak = CellOwnership {
            owner: 0,
            owner_control: 0.3,
            rival: None,
            contested: false,
        };
        let contest = CellOwnership {
            owner: 0,
            owner_control: 0.55,
            rival: Some((1, 0.45)),
            contested: true,
        };
        let (mut a, mut b, mut c) = (Geo::default(), Geo::default(), Geo::default());
        build_territory_tints(&mut a, &[(IVec2::new(0, 0), firm)]);
        build_territory_tints(&mut b, &[(IVec2::new(1, 0), weak)]);
        build_territory_tints(&mut c, &[(IVec2::new(2, 0), contest)]);
        assert!(a.colors[0][3] > b.colors[0][3], "stronger control → higher alpha");
        assert!(c.positions.len() > a.positions.len(), "contested adds hatch strokes");
    }

    #[test]
    fn zoc_halo_draws_a_ring_scaled_by_strength() {
        let bal = FrontBalance::default();
        let strong = Formation::new(0, UnitKind::Armor, IVec2::new(4, 4));
        let mut weak = Formation::new(1, UnitKind::Infantry, IVec2::new(10, 10));
        weak.strength = 0.2;
        let (mut a, mut b) = (Geo::default(), Geo::default());
        build_zoc_halos(
            &mut a,
            &[(Entity::from_bits(1), &strong)],
            &bal,
            16.0,
            None,
            None,
            None,
        );
        build_zoc_halos(
            &mut b,
            &[(Entity::from_bits(2), &weak)],
            &bal,
            16.0,
            None,
            None,
            None,
        );
        assert!(!a.positions.is_empty() && !b.positions.is_empty());
        let span = |g: &Geo| {
            let xs: Vec<f32> = g.positions.iter().map(|p| p[0]).collect();
            xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
        };
        assert!(span(&a) > span(&b), "armor ZoC wider than weak infantry");
    }

    #[test]
    fn zoc_halo_front_bias_extends_forward() {
        let bal = FrontBalance::default();
        let mut f = Formation::new(0, UnitKind::Infantry, IVec2::new(10, 10));
        f.posture = Posture::Attack;
        f.target = Some(IVec2::new(10, 20)); // face +Y
        let mut geo = Geo::default();
        build_zoc_halos(
            &mut geo,
            &[(Entity::from_bits(1), &f)],
            &bal,
            16.0,
            None,
            None,
            None,
        );
        let ys: Vec<f32> = geo.positions.iter().map(|p| p[1]).collect();
        let y_min = ys.iter().cloned().fold(f32::MAX, f32::min);
        let y_max = ys.iter().cloned().fold(f32::MIN, f32::max);
        let center_y = 10.5;
        assert!(
            (y_max - center_y) > (center_y - y_min) * 1.15,
            "attack lobe should reach farther forward than back"
        );
    }

    #[test]
    fn reduced_motion_holds_a_contested_front_still_and_marked() {
        fn draw(In(t): In<f32>, src: FrontOverlaySources) -> (u64, Vec<[f32; 3]>, Vec<[f32; 4]>) {
            let geo = src.build_geometry(20.0, t);
            (src.content_key(20.0, t), geo.positions, geo.colors)
        }
        let two = |enabled: bool| {
            let mut world = World::new();
            world.insert_resource(front_with_margin(0.02));
            world.insert_resource(crate::gui::ReducedMotionSettings { enabled });
            let id = world.register_system(draw);
            let a = world.run_system_with(id, 0.25).unwrap();
            let b = world.run_system_with(id, 0.6).unwrap();
            (a, b)
        };
        let (a, b) = two(false);
        assert!(a.0 != b.0 && a.2 != b.2, "off: the front pulses");
        let (c, d) = two(true);
        assert!(c == d, "on: the front holds");
        assert!(c.0 != a.0, "toggling rebuilds");
        // The hot centreline dash is still drawn.
        assert!(c.2.iter().any(|col| col[0] == 1.0 && col[1] == 0.32));
    }
}
