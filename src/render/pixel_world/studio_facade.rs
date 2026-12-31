//! Shared geometry for picking and the site mesh. Local coordinates are 4 m bays.
use super::super::equipment_kits::{self, Damage};
use super::super::studio_package::{parse_connectors, yard_hash, Bay, ConnectorKind, ConnectorRow, PlacedPiece, PropKind, PropModule, WallStyle, YardCell, YardFill};
use super::super::{DestructionMaskBook, MASK_DESTROYED};
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::world_serialization::WorldAssetRoot;

use crate::construction::procedural::ProceduralModuleRegistry;
use crate::construction::studio_equipment_state::{EquipmentHitMark, StudioEquipmentFrame, StudioEquipmentPieceFrame};
use crate::render::extraction::{scene_for_module, ProceduralModuleSceneCatalog, ProceduralModuleVisualPolicy};

#[derive(Clone)]
pub(super) struct Facade<'a> {
    pub package: &'a StudioPackage,
    /// Prop hint -> registry module (book-wide); a missing hint draws the proxy look.
    props: &'a BTreeMap<String, PropModule>,
    /// PK-9 finish id -> atlas slot (book-wide); a missing finish draws a flat colour.
    finishes: &'a BTreeMap<String, [Vec2; 4]>,
    /// Baked `sign_ref` -> sign atlas slot (book-wide); a missing sign draws nothing.
    signs: &'a BTreeMap<String, [Vec2; 4]>,
    origin: Vec2,
    turns: u8,
    mirror: bool,
    lo: f32,
    ground: f32,
    storey: f32,
    /// Display units per metre (vertical); horizontal is one unit per 16 m tile.
    upm: f32,
    /// Valid `connectors` rows from the package, drawn between equipment ports (PK-3).
    connectors: Vec<ConnectorRow>,
    /// GLB scene resolution for this view. `None` means GLB spawning is unavailable here, so
    /// every piece keeps its primitive; `Some` suppresses a piece's primitive only when its scene
    /// actually resolves (the missing-asset fallback stays visible).
    glb: Option<(&'a ProceduralModuleSceneCatalog, &'a ProceduralModuleRegistry)>,
    /// Published equipment looks for this site. Empty means every piece draws whole.
    looks: &'a [StudioEquipmentPieceFrame],
    /// Reduced motion holds smoke still by leaving it out.
    still: bool,
    /// Whether the zoom is close enough to carve hit damage out of pieces.
    carve: bool,
    /// Commissioned additions for this site. Drawn with the package pieces.
    extra: Vec<PlacedPiece>,
    /// When set, repeated windows and untextured boxes go here instead of the mesh.
    instances: Option<&'a std::cell::RefCell<Vec<super::super::site_gpu::GpuSiteInstance>>>,
    /// Chunk currently being written. Set by the chunk sink before each instance row.
    instance_chunk: Option<&'a std::cell::Cell<IVec2>>,
    /// Parallel to `instances`: the chunk that owns each row.
    instance_chunks: Option<&'a std::cell::RefCell<Vec<IVec2>>>,
}

/// Resolve commissioned additions against the kit book. Unknown pieces are skipped.
pub(super) fn placed_additions(
    rows: &[crate::construction::studio_equipment_state::StudioEquipmentInstance],
) -> Vec<PlacedPiece> {
    use std::sync::OnceLock;
    static KITS: OnceLock<super::super::equipment_kits::EquipmentKitBook> = OnceLock::new();
    let kits = KITS.get_or_init(super::super::equipment_kits::EquipmentKitBook::load_default);
    rows.iter()
        .filter_map(|row| {
            let piece = kits.pieces.get(&row.piece_id)?.clone();
            Some(PlacedPiece {
                piece,
                x: row.x,
                y: row.y,
                turn: row.turn,
                material: None,
                instance_id: Some(row.instance_id.clone()),
            })
        })
        .collect()
}

/// Changes when a piece has to be drawn anew. Health counts in steps of 50, so a unit that burns
/// slowly does not redraw its site every second.
pub(super) fn looks_key(pieces: &[StudioEquipmentPieceFrame]) -> u64 {
    pieces.iter().fold(0u64, |h, piece| {
        let step = if piece.health == 0 { 0 } else { 1 + u64::from(piece.health / 50) };
        let marks = piece.marks.iter().fold(piece.marks.len() as u64, |m, mark| {
            mix64(m ^ u64::from(mark.x_m.to_bits()) ^ u64::from(mark.y_m.to_bits()).rotate_left(21) ^ u64::from(mark.radius_m.to_bits()).rotate_left(42) ^ u64::from(mark.strength))
        });
        mix64(h ^ step ^ (u64::from(piece.isolated) << 16)
            ^ (u64::from(piece.stopped_by.is_some()) << 17) ^ marks)
    })
}

/// Voxel edge used when a hit removes material from a piece, metres.
const LOOK_VOXEL_M: f32 = 0.5;

fn piece_needs_carve(look: &StudioEquipmentPieceFrame) -> bool {
    if look.isolated && look.health > 0 && look.marks.is_empty() && look.health >= 700 {
        return false;
    }
    !look.marks.is_empty() || look.health < 700
}

fn look_marks(look: &StudioEquipmentPieceFrame, piece_id: &str, footprint_m: [f32; 2]) -> Vec<EquipmentHitMark> {
    if !look.marks.is_empty() || look.health >= 700 || (look.isolated && look.health > 0) {
        return look.marks.clone();
    }
    // The weakest spot belongs to the unit: it opens wider as the unit fails and does not wander.
    let seed = look.instance_id.bytes().chain(piece_id.bytes()).fold(1u64, |h, b| h.wrapping_mul(16777619) ^ u64::from(b));
    let x = if seed & 1 == 0 { 0.4 } else { (footprint_m[0] - 0.4).max(0.4) };
    let y = if seed & 2 == 0 { 0.4 } else { (footprint_m[1] - 0.4).max(0.4) };
    vec![EquipmentHitMark {
        x_m: x,
        y_m: y,
        radius_m: 0.7 + 1.6 * f32::from(700 - look.health) / 700.0,
        strength: 700,
        blast: seed,
        component: String::new(),
    }]
}

fn mark_radius(mark: &EquipmentHitMark) -> f32 {
    mark.radius_m * (0.35 + 0.65 * f32::from(mark.strength.min(1000)) / 1000.0)
}

fn mark_covers(marks: &[EquipmentHitMark], x_m: f32, y_m: f32, scale: f32) -> bool {
    marks.iter().any(|mark| {
        let dx = x_m - mark.x_m;
        let dy = y_m - mark.y_m;
        dx * dx + dy * dy <= (mark_radius(mark) * scale * ragged(mark.blast, dy.atan2(dx))).powi(2)
    })
}

fn chance(seed: u64, n: u64) -> f32 {
    (mix64(seed ^ n.wrapping_mul(0x9E37_79B9)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Uneven edge of a tear, 0.7..1.3 by direction. Every blast tears its own shape.
fn ragged(blast: u64, angle: f32) -> f32 {
    let phase = |n| chance(blast, n) * std::f32::consts::TAU;
    1.0 + 0.13 * (3.0 * angle + phase(1)).sin() + 0.1 * (5.0 * angle + phase(2)).sin() + 0.07 * (9.0 * angle + phase(3)).sin()
}

/// Share of the height left standing where a wreck was torn open: jagged shell along the rim and
/// a little scrap inside.
fn stub_share(marks: &[EquipmentHitMark], cx: f32, cy: f32, rim: bool) -> Option<f32> {
    let seed = marks.last().map_or(0, |m| m.blast);
    let spot = mix64(u64::from(cx.to_bits()) ^ u64::from(cy.to_bits()).rotate_left(32) ^ seed);
    // Neighbouring plates bend together: the profile runs in waves along the shell.
    let wave = 0.5 + 0.3 * (cx * 0.9 + chance(seed, 4) * 6.3).sin() + 0.2 * (cy * 1.3 + chance(seed, 5) * 6.3).sin();
    if rim {
        let left = 0.7 * wave + 0.2 * chance(spot, 1) - 0.08;
        (left > 0.12).then_some(left)
    } else {
        (chance(spot, 2) < 0.16).then(|| 0.04 + 0.1 * chance(spot, 3))
    }
}

/// How burnt one spot is, 0..0.85: soot comes in patches and covers more as the unit fails.
fn soot(health: u16, seed: u64, x_m: f32, y_m: f32) -> f32 {
    let lost = 1.0 - f32::from(health.min(1000)) / 1000.0;
    let patch = chance(seed, 7 + (x_m / 1.5) as u64 * 64 + (y_m / 1.5) as u64);
    ((lost * 1.9 - 0.7 * patch) * 1.1).clamp(0.0, 0.85)
}

/// One carving rule. The piece's damage class chooses how the same mark breaks it.
fn voxel_removed(damage: Damage, marks: &[EquipmentHitMark], x_m: f32, y_m: f32, rim: bool) -> bool {
    match damage {
        Damage::OpenFrame => mark_covers(marks, x_m, y_m, 1.2),
        Damage::Building => rim && mark_covers(marks, x_m, y_m, 1.0),
        Damage::Tank | Damage::PressureVessel => mark_covers(marks, x_m, y_m, 1.0),
    }
}

fn state_dim(look: Option<&StudioEquipmentPieceFrame>) -> f32 {
    let Some(look) = look else { return 1.0 };
    // Darkens steadily with the loss, so a slow burn shows no step.
    let health = f32::from(look.health.min(1000));
    if health >= 700.0 { 1.0 - 0.15 * (1000.0 - health) / 300.0 } else { 0.4 + 0.45 * health / 700.0 }
}

/// One resolved GLB spawn for a placed equipment piece (world pose in voxel display units).
#[derive(Clone, Debug, PartialEq)]
pub struct StudioEquipmentGlbSpawn {
    pub module_id: String,
    pub instance_id: Option<String>,
    /// World translation in voxel display units (`tile_to_world3` space).
    pub translation: Vec3,
    /// Yaw about +Y (radians) matching the facade's site + piece quarter turns.
    pub yaw: f32,
}

/// Marks a spawned Studio-equipment GLB module scene in the voxel view. Carries the module and the
/// Studio instance id so selection/condition can resolve to the authoritative equipment instance;
/// this scene is presentation-only and never mutates simulation state.
#[derive(Component, Clone, Debug)]
pub struct StudioEquipmentGlb {
    pub module_id: String,
    pub instance_id: Option<String>,
    pub site: Entity,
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
/// Height of one connector tier (4 m, one bay) — pipe racks / conveyors step by this.
const CONNECTOR_TIER_M: f32 = 4.0;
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
/// Metres covered by one finish tile (the generator draws 4 m x 4 m).
const FINISH_TILE_M: f32 = 4.0;
/// Point inside an atlas slot: `s` along (0 left .. 1 right), `t` up (0 bottom .. 1 top).
fn slot_uv(slot: &[Vec2; 4], s: f32, t: f32) -> Vec2 {
    Vec2::new(slot[0].x + (slot[1].x - slot[0].x) * s, slot[0].y + (slot[3].y - slot[0].y) * t)
}
/// Atlas slot corners for a baked wall sign, horizontally flipped when the facade is mirrored so
/// the text still reads left-to-right (legible under mirror).
fn sign_slot_uvs(slot: &[Vec2; 4], mirror: bool) -> [Vec2; 4] {
    if mirror { [slot[1], slot[0], slot[3], slot[2]] } else { *slot }
}
/// One quad for a face whose finish the site shader repeats every [`FINISH_TILE_M`]:
/// `corner(a, b)` maps face metres to a world point.
fn tile_face(buf: &mut MeshBuf, len_a: f32, len_b: f32, n: Vec3, slot: &[Vec2; 4], c: [f32; 4], corner: impl Fn(f32, f32) -> Vec3) {
    let (s, t) = (len_a / FINISH_TILE_M, len_b / FINISH_TILE_M);
    buf.tiled_quad(
        [corner(0., 0.), corner(len_a, 0.), corner(len_a, len_b), corner(0., len_b)],
        n,
        [slot_uv(slot, 0., 0.), slot_uv(slot, 1., 0.), slot_uv(slot, 1., 1.), slot_uv(slot, 0., 1.)],
        [Vec2::ZERO, Vec2::new(s, 0.), Vec2::new(s, t), Vec2::new(0., t)],
        c,
    );
}
/// Open box (no bottom) textured with a finish slot repeating every 4 m. `lo`/`hi` are tactical
/// corners in tiles, `z0`/`z1` display heights and `h_m` the height in metres.
pub(super) fn textured_box(buf: &mut MeshBuf, lo: Vec2, hi: Vec2, z0: f32, z1: f32, h_m: f32, slot: &[Vec2; 4], dim: f32) {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let (w_m, d_m) = ((hi.x - lo.x) / TILE_PER_M, (hi.y - lo.y) / TILE_PER_M);
    let (top, side_x, side_y) = (shade([1.; 3], dim, 1.), shade([1.; 3], dim * 0.85, 1.), shade([1.; 3], dim * 0.72, 1.));
    let at = |x: f32, y: f32, z: f32| p3(x, y, z);
    let mx = |m: f32| lo.x + m * TILE_PER_M;
    let my = |m: f32| lo.y + m * TILE_PER_M;
    let mz = |m: f32| z0 + (z1 - z0) * (m / h_m.max(1e-3));
    tile_face(buf, w_m, d_m, Vec3::Y, slot, top, |a, b| at(mx(a), my(b), z1));
    tile_face(buf, w_m, h_m, Vec3::NEG_Z, slot, side_y, |a, b| at(mx(a), hi.y, mz(b)));
    tile_face(buf, w_m, h_m, Vec3::Z, slot, side_y, |a, b| at(mx(w_m - a), lo.y, mz(b)));
    tile_face(buf, d_m, h_m, Vec3::X, slot, side_x, |a, b| at(hi.x, my(d_m - a), mz(b)));
    tile_face(buf, d_m, h_m, Vec3::NEG_X, slot, side_x, |a, b| at(lo.x, my(a), mz(b)));
}
/// Body colour of a kit piece with no resolved module, by its damage class.
fn kit_rgb(damage: Damage) -> [f32; 3] {
    match damage {
        Damage::PressureVessel => [0.62, 0.64, 0.66],
        Damage::Tank => [0.72, 0.72, 0.68],
        Damage::OpenFrame => [0.46, 0.43, 0.38],
        Damage::Building => [0.55, 0.55, 0.52],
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

/// Draw the glazing shape chosen for an exact exposed wall section. Fractions follow the Studio
/// opening template in wall-local coordinates.
fn draw_wall_style(
    buf: &mut MeshBuf,
    style: WallStyle,
    quad: impl Fn(f32, f32, f32, f32, f32) -> [Vec3; 4],
    normal: Vec3,
    h: f32,
    storey: f32,
    dim: f32,
    mask: f32,
    glass: [f32; 4],
) {
    let spans: &[(_, _)] = match style {
        WallStyle::Inherited | WallStyle::Blank => return,
        WallStyle::Single => &[(46. / 160., 114. / 160.)],
        WallStyle::Paired => &[(0.1, 70. / 160.), (90. / 160., 0.9)],
        WallStyle::Divided => &[(22. / 160., 138. / 160.)],
        WallStyle::Ribbon => &[(0., 1.)],
        WallStyle::Gabled => &[(38. / 160., 122. / 160.)],
        WallStyle::Infill => &[(36. / 160., 124. / 160.)],
    };
    let (bottom, top) = if matches!(style, WallStyle::Ribbon) { (0.46, 0.68) } else { (0.36, 0.773) };
    let (lo, hi) = (h + bottom * storey, h + top * storey);
    let trim = shade([0.12, 0.12, 0.11], dim, 1.);
    for &(left, right) in spans {
        buf.quad(quad(left, right, lo, hi, 0.002), normal, [Vec2::ZERO; 4], trim);
        if matches!(style, WallStyle::Infill) {
            buf.quad(quad(left + 0.025, right - 0.025, lo + 0.035 * storey, hi - 0.035 * storey, 0.003),
                normal, [Vec2::ZERO; 4], shade([0.37, 0.33, 0.29], dim, 1.));
            continue;
        }
        let sill = lo + 0.035 * storey;
        let head = hi - 0.035 * storey;
        if matches!(style, WallStyle::Divided) {
            let mid = (lo + hi) * 0.5;
            let bar = 0.018 * storey;
            for (a, z) in [(left + 0.025, 0.49), (0.51, right - 0.025)] {
                for (bottom, top) in [(sill, mid - bar), (mid + bar, head)] {
                    let from = buf.positions.len();
                    buf.quad(quad(a, z, bottom, top, 0.003), normal, [Vec2::ZERO; 4], glass);
                    buf.mark_since(from, [mask, super::super::site_submit::WINDOW_MARK_Y]);
                }
            }
        } else {
            let (a, z) = (left + 0.025, right - 0.025);
            let from = buf.positions.len();
            buf.quad(quad(a, z, sill, head, 0.003), normal, [Vec2::ZERO; 4], glass);
            buf.mark_since(from, [mask, super::super::site_submit::WINDOW_MARK_Y]);
            if matches!(style, WallStyle::Gabled) {
                let foot = quad(a, z, head, head, 0.003);
                let peak = quad(0.5, 0.5, h + 0.91 * storey, h + 0.91 * storey, 0.003)[0];
                let from = buf.positions.len();
                buf.quad([foot[0], foot[1], peak, peak], normal, [Vec2::ZERO; 4], glass);
                buf.mark_since(from, [mask, super::super::site_submit::WINDOW_MARK_Y]);
            }
        }
    }
}

/// Intact bay floors on the package grid. Zero means the bay is absent, broken, or unowned.
pub(super) struct BayGrid {
    width: u32,
    depth: u32,
    floors: Vec<u32>,
    /// Package cell index for each bay, or `u32::MAX` when the bay is empty.
    cells: Vec<u32>,
}

impl BayGrid {
    fn new(package: &StudioPackage) -> Self {
        let mut width = package.size.x.max(1);
        let mut depth = package.size.y.max(1);
        for bay in &package.cells {
            width = width.max(bay.x + 1);
            depth = depth.max(bay.y + 1);
        }
        let n = (width * depth) as usize;
        let mut grid = Self { width, depth, floors: vec![0; n], cells: vec![u32::MAX; n] };
        for (i, bay) in package.cells.iter().enumerate() {
            if let Some(slot) = grid.index(bay.x as i32, bay.y as i32) {
                grid.cells[slot] = i as u32;
            }
        }
        grid
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.depth)
            .then(|| y as usize * self.width as usize + x as usize)
    }

    fn floor(&self, x: i32, y: i32) -> u32 {
        self.index(x, y).map_or(0, |i| self.floors[i])
    }

    fn set(&mut self, x: u32, y: u32, floors: u32) {
        if let Some(i) = self.index(x as i32, y as i32) {
            self.floors[i] = floors;
        }
    }

    fn cell<'a>(&self, package: &'a StudioPackage, x: u32, y: u32) -> Option<&'a Bay> {
        let i = self.index(x as i32, y as i32)?;
        let cell = self.cells[i];
        (cell != u32::MAX).then(|| &package.cells[cell as usize])
    }
}

/// Footprint ownership and column damage on the site's tile rectangle.
struct TileLookup {
    min: IVec2,
    width: i32,
    depth: i32,
    owned: Vec<bool>,
    damage: Vec<f32>,
}

impl TileLookup {
    fn new(tiles: &HashSet<IVec2>, damage: &HashMap<IVec2, f32>) -> Self {
        let Some(min) = tiles.iter().copied().reduce(IVec2::min) else {
            return Self { min: IVec2::ZERO, width: 0, depth: 0, owned: Vec::new(), damage: Vec::new() };
        };
        let max = tiles.iter().copied().reduce(IVec2::max).unwrap_or(min);
        let width = max.x - min.x + 1;
        let depth = max.y - min.y + 1;
        let n = (width * depth) as usize;
        let mut lookup = Self { min, width, depth, owned: vec![false; n], damage: vec![1.0; n] };
        for tile in tiles {
            if let Some(i) = lookup.index(tile.x, tile.y) {
                lookup.owned[i] = true;
                lookup.damage[i] = damage.get(tile).copied().unwrap_or(1.0);
            }
        }
        lookup
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        let x = x - self.min.x;
        let y = y - self.min.y;
        (x >= 0 && y >= 0 && x < self.width && y < self.depth).then(|| (y * self.width + x) as usize)
    }

    fn contains(&self, tile: IVec2) -> bool {
        self.index(tile.x, tile.y).is_some_and(|i| self.owned[i])
    }

    fn damage(&self, tile: IVec2) -> f32 {
        self.index(tile.x, tile.y).filter(|&i| self.owned[i]).map_or(1.0, |i| self.damage[i])
    }
}

/// Tile rectangle a section rebuild may write. Inclusive `min`, exclusive `max`.
/// Heights still come from the whole footprint, so a chunk edge is not an exterior wall.
#[derive(Clone, Copy, Debug)]
pub(super) struct SiteEmit {
    pub min: IVec2,
    pub max: IVec2,
}

impl SiteEmit {
    pub fn contains(self, tile: IVec2) -> bool {
        tile.x >= self.min.x && tile.y >= self.min.y && tile.x < self.max.x && tile.y < self.max.y
    }
}

fn emits(emit: Option<SiteEmit>, tile: IVec2) -> bool {
    emit.is_none_or(|region| region.contains(tile))
}

/// Heights and ownership for one site draw. Built once, then reused for each dirty section.
struct PreparedDraw {
    owned: TileLookup,
    heights: BayGrid,
    floors: BayGrid,
}

const SITE_CHUNK_TILES: i32 = 8;

fn site_chunk(tile: IVec2) -> IVec2 {
    IVec2::new(tile.x.div_euclid(SITE_CHUNK_TILES), tile.y.div_euclid(SITE_CHUNK_TILES))
}

fn same_chunk(a: IVec2, b: IVec2) -> bool {
    site_chunk(a) == site_chunk(b)
}

/// One mesh, or one mesh per 8-tile section.
struct MeshSink<'a> {
    one: Option<&'a mut MeshBuf>,
    chunks: Option<&'a mut HashMap<IVec2, MeshBuf>>,
    /// When set, only these chunks are written.
    wanted: Option<&'a HashSet<IVec2>>,
    chunk_tag: Option<&'a std::cell::Cell<IVec2>>,
}

impl<'a> MeshSink<'a> {
    fn mesh(buf: &'a mut MeshBuf) -> Self {
        Self { one: Some(buf), chunks: None, wanted: None, chunk_tag: None }
    }
    fn writes(&self, emit: Option<SiteEmit>, tile: IVec2) -> bool {
        emits(emit, tile) && self.wanted.is_none_or(|wanted| wanted.contains(&site_chunk(tile)))
    }
    fn buf(&mut self, tile: IVec2) -> &mut MeshBuf {
        if let Some(tag) = self.chunk_tag {
            tag.set(site_chunk(tile));
        }
        if let Some(chunks) = self.chunks.as_mut() {
            chunks.entry(site_chunk(tile)).or_default()
        } else {
            self.one.as_mut().expect("site mesh sink")
        }
    }
}

impl<'a> Facade<'a> {
    pub fn new(
        book: Option<&'a StudioPackageBook>,
        revision: Option<u32>,
        plan: &PlannedSite,
        fp: &SiteFootprint,
        site: &ConstructionSite,
        progress: f32,
        field: &PixelWorldTerrainField,
        lo: f32,
    ) -> Option<Self> {
        let book = book?;
        let (frac, _, _) = phase_look(site.phase, progress);
        if frac <= 0. || plan.archetype == SiteArchetype::Dam {
            return None;
        }
        let min = fp.tiles.iter().copied().reduce(IVec2::min)?;
        let max = fp.tiles.iter().copied().reduce(IVec2::max)?;
        let turns = plan.rotation_quarter_turns();
        // A design whose edge tiles hold only open yard occupies fewer tiles than its package
        // covers; measure it by the committed rectangle instead, so it keeps its facade.
        let planned_min = IVec2::new(plan.origin.x as i32, plan.origin.z as i32);
        let planned_size = UVec2::new(plan.footprint.width, plan.footprint.depth);
        let (package, origin) = book.site_package(
            plan.catalog_id.as_deref()?, revision,
            (min, (max - min + IVec2::ONE).as_uvec2()), (planned_min, planned_size), turns,
        )?;
        let ground = fp
            .tiles
            .iter()
            .filter_map(|t| field.index(t.x, t.y))
            .map(|i| field.ground[i])
            .reduce(f32::max)?;
        Some(Self {
            package,
            props: &book.prop_modules,
            finishes: &book.finishes,
            signs: &book.signs,
            origin,
            turns,
            mirror: plan.placement.as_ref().is_some_and(|p| p.mirror_x),
            lo,
            ground,
            storey: 3. * field.units_per_metre * frac,
            upm: field.units_per_metre,
            connectors: parse_connectors(&package.bays, package.size),
            glb: None,
            looks: &[],
            still: true,
            carve: true,
            extra: Vec::new(),
            instances: None,
            instance_chunk: None,
            instance_chunks: None,
        })
    }
    pub fn with_instances(
        mut self,
        instances: &'a std::cell::RefCell<Vec<super::super::site_gpu::GpuSiteInstance>>,
    ) -> Self {
        self.instances = Some(instances);
        self
    }
    fn tag_instance(&self) {
        if let (Some(chunks), Some(chunk)) = (self.instance_chunks, self.instance_chunk) {
            chunks.borrow_mut().push(chunk.get());
        }
    }
    fn emit_quad(&self, buf: &mut MeshBuf, corners: [Vec3; 4], normal: Vec3, uv: [Vec2; 4], color: [f32; 4]) {
        if let Some(instances) = self.instances {
            instances.borrow_mut().push(super::super::site_gpu::GpuSiteInstance::quad(corners, color));
            self.tag_instance();
        } else {
            buf.quad(corners, normal, uv, color);
        }
    }
    /// Unlit window. `mask` is the supply mask; night glow is applied when the instance or mesh is drawn.
    fn emit_window(&self, buf: &mut MeshBuf, corners: [Vec3; 4], normal: Vec3, mask: f32, glass: [f32; 4]) {
        if let Some(instances) = self.instances {
            let mut color = glass;
            color[3] = mask.clamp(0.0, 1.0);
            instances.borrow_mut().push(super::super::site_gpu::GpuSiteInstance::quad(corners, color));
            self.tag_instance();
        } else {
            let from = buf.positions.len();
            buf.quad(corners, normal, [Vec2::ZERO; 4], glass);
            buf.mark_since(from, [mask.clamp(0.0, 1.0), super::super::site_submit::WINDOW_MARK_Y]);
        }
    }
    fn emit_box(&self, buf: &mut MeshBuf, lo: Vec3, hi: Vec3, top: [f32; 4], side: [f32; 4]) {
        if let Some(instances) = self.instances {
            instances.borrow_mut().push(super::super::site_gpu::GpuSiteInstance::open_box(lo, hi, top, side));
            self.tag_instance();
        } else {
            buf.open_box(lo, hi, top, side);
        }
    }
    /// Draw commissioned additions with the authored package pieces.
    pub fn with_additions(mut self, extra: Vec<PlacedPiece>) -> Self {
        self.extra = extra;
        self
    }
    fn pieces(&self) -> impl Iterator<Item = &PlacedPiece> {
        self.package.equipment.iter().chain(self.extra.iter())
    }
    /// Published looks and the reduced-motion hold. Pick boxes leave both unset.
    pub fn with_looks(mut self, looks: &'a [StudioEquipmentPieceFrame], still: bool) -> Self {
        self.looks = looks;
        self.still = still;
        self
    }
    pub fn with_carve(mut self, carve: bool) -> Self {
        self.carve = carve;
        self
    }
    fn look_for(&self, p: &PlacedPiece) -> Option<&StudioEquipmentPieceFrame> {
        let id = p.instance_id.as_deref()?;
        self.looks.iter().find(|row| row.instance_id == id)
    }
    /// Bind GLB scene availability so piece primitives are suppressed only when the scene
    /// actually resolves. The voxel site mesh builder passes this; pick-box callers leave it
    /// unset and never suppress primitives.
    pub fn with_glb(
        mut self,
        catalog: &'a ProceduralModuleSceneCatalog,
        registry: &'a ProceduralModuleRegistry,
    ) -> Self {
        self.glb = Some((catalog, registry));
        self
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
    fn draw_yard(
        &self,
        sink: &mut MeshSink,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        open_tile: impl Fn(IVec2) -> bool,
        dim: f32,
        emit: Option<SiteEmit>,
    ) {
        let deck = self.ground + YARD_LIFT_M * self.upm;
        let owned = TileLookup::new(tiles, damage);
        let built: HashSet<_> = self.package.cells.iter().map(|b| self.min(b).floor().as_ivec2()).collect();
        let visible = |c: &YardCell| {
            let tile = self.cell_min(c.x, c.y).floor().as_ivec2();
            (owned.contains(tile) || !built.contains(&tile) && open_tile(tile))
                && owned.damage(tile) >= 0.999
        };
        let pools: HashSet<(i64, i64)> = self
            .package
            .yard
            .iter()
            .filter(|c| c.fill == YardFill::Pool && visible(c))
            .map(|c| (i64::from(c.x), i64::from(c.y)))
            .collect();
        let is_pool = |x: i64, y: i64| pools.contains(&(x, y));
        for c in &self.package.yard {
            if !visible(c) || !sink.writes(emit, self.cell_min(c.x, c.y).floor().as_ivec2()) {
                continue;
            }
            let (x, y) = (c.x as f32, c.y as f32);
            let (lo, hi) = self.rect(x, y, x + 1., y + 1.);
            let surface = match c.fill {
                YardFill::Grass | YardFill::Trees => GRASS_RGB,
                YardFill::Paved => PAVED_RGB,
                YardFill::Pool => WATER_RGB,
            };
            let buf = sink.buf(self.cell_min(c.x, c.y).floor().as_ivec2());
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
        self.draw_prop_at(buf, b.x as f32 + 0.5, b.y as f32 + 0.5, self.top(b), kind, body, dim, None);
    }
    /// A starter silhouette centred on local bay point `(cx, cy)` with its base at `roof`.
    fn draw_prop_at(&self, buf: &mut MeshBuf, cx: f32, cy: f32, roof: f32, kind: PropKind, body: [f32; 3], dim: f32, placed: Option<&PlacedPiece>) {
        let turn = placed.map_or(0, |p| p.turn);
        for ([dx, dy], [hx, hy], [lo_m, hi_m], is_body) in prop_parts(kind) {
            let (dx, dy) = match turn % 4 {
                1 => (-dy, dx),
                2 => (-dx, -dy),
                3 => (dy, -dx),
                _ => (dx, dy),
            };
            let (hx, hy) = if turn % 2 == 0 { (hx, hy) } else { (hy, hx) };
            let (lo, hi) = self.rect(
                cx + (dx - hx) / BAY_M,
                cy + (dy - hy) / BAY_M,
                cx + (dx + hx) / BAY_M,
                cy + (dy + hy) / BAY_M,
            );
            let slot = placed.and_then(|p| {
                let finish = if is_body {
                    p.material.as_deref().or(p.piece.material.as_deref())
                } else {
                    p.piece.trim_material.as_deref()
                }?;
                self.finishes.get(finish)
            });
            if let Some(slot) = slot {
                textured_box(buf, lo, hi, roof + lo_m * self.upm, roof + hi_m * self.upm, hi_m - lo_m, slot, dim);
                continue;
            }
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
    /// PK-5: one placed kit piece. Base is the roof when every bay under it is built to one
    /// height, else grade. The five starter pieces keep their prop silhouettes; every other piece
    /// draws its primitive recipe as boxes. Body colour: resolved module, else damage class.
    fn draw_piece(&self, buf: &mut MeshBuf, p: &PlacedPiece, floors: &BayGrid, dim: f32, coarse: bool) {
        // GLB-SPAWN: a piece with a resolved module id is drawn by the GLB spawn system, never as
        // a primitive, so the two paths do not double-draw the same equipment instance — but only
        // once its scene actually resolves. A missing scene keeps the primitive (proxy) visible.
        let look = self.look_for(p);
        let carve = look.is_some_and(piece_needs_carve);
        // A carved piece keeps the primitive path so the hole is the piece's own voxels.
        if !carve && self.piece_glb_key(p).is_some() && self.piece_scene_ready(p) {
            return;
        }
        let dim = dim * state_dim(look);
        let base = self.piece_base(p, floors);
        if carve && !coarse && self.carve {
            self.draw_carved_piece(buf, p, base, dim, look.unwrap());
            self.draw_piece_cues(buf, p, base, dim, look);
            return;
        }
        let (w, d) = equipment_kits::footprint(&p.piece, p.turn);
        let key = p.piece.module_id.as_deref().unwrap_or(&p.piece.piece_id);
        let module = self.props.get(key).and_then(|m| m.rgb);
        let kind = PropKind::from_hint(&p.piece.piece_id);
        if kind != PropKind::Generic {
            let body = module.unwrap_or_else(|| proxy_rgb(kind));
            let (cx, cy) = (p.x as f32 + w as f32 / 2., p.y as f32 + d as f32 / 2.);
            self.draw_prop_at(buf, cx, cy, base, kind, body, dim, Some(p));
            self.draw_piece_cues(buf, p, base, dim, look);
            return;
        }
        let body = module.unwrap_or_else(|| kit_rgb(p.piece.damage));
        let boxes = equipment_kits::piece_boxes(&p.piece, p.turn);
        if coarse && !boxes.is_empty() {
            let mut bounds = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            let mut height: f32 = 0.;
            for b in &boxes {
                bounds[0] = bounds[0].min(b.rect[0]);
                bounds[1] = bounds[1].min(b.rect[1]);
                bounds[2] = bounds[2].max(b.rect[2]);
                bounds[3] = bounds[3].max(b.rect[3]);
                height = height.max(b.z[1]);
            }
            let (lo, hi) = self.rect(
                p.x as f32 + bounds[0] / BAY_M,
                p.y as f32 + bounds[1] / BAY_M,
                p.x as f32 + bounds[2] / BAY_M,
                p.y as f32 + bounds[3] / BAY_M,
            );
            // The far volume wears its largest body's finish, so the swap to the full shape keeps
            // its colour.
            let area = |b: &equipment_kits::KitBox| (b.rect[2] - b.rect[0]) * (b.rect[3] - b.rect[1]) * (b.z[1] - b.z[0]);
            let slot = boxes.iter().filter(|b| b.body).max_by(|a, b| area(a).total_cmp(&area(b)))
                .and_then(|b| equipment_kits::box_finish(&p.piece, b, p.material.as_deref()))
                .and_then(|f| self.finishes.get(f));
            if let Some(slot) = slot {
                textured_box(buf, lo, hi, base, base + height * self.upm, height, slot, dim);
            } else {
                self.emit_box(
                    buf,
                    p3(lo.x, lo.y, base).min(p3(hi.x, hi.y, base + height * self.upm)),
                    p3(lo.x, lo.y, base).max(p3(hi.x, hi.y, base + height * self.upm)),
                    shade(body, dim, 1.),
                    shade(body, dim * 0.8, 1.),
                );
            }
            self.draw_piece_cues(buf, p, base, dim, look);
            return;
        }
        for b in boxes {
            let (lo, hi) = self.rect(
                p.x as f32 + b.rect[0] / BAY_M,
                p.y as f32 + b.rect[1] / BAY_M,
                p.x as f32 + b.rect[2] / BAY_M,
                p.y as f32 + b.rect[3] / BAY_M,
            );
            if let (Some(rows), equipment_kits::Shape::Group(parts)) = (self.instances, &p.piece.primitive) {
                if let Some(m) = parts.get(b.part).and_then(|part| part.motion)
                    .filter(|_| !self.still && look.is_none_or(|l| !l.isolated && l.health > 0 && l.stopped_by.is_none()))
                {
                    let point = |y| {
                        let (u, v) = equipment_kits::rotate_local(&p.piece, 0.0, y, p.turn);
                        self.point(p.x as f32 + u / BAY_M, p.y as f32 + v / BAY_M)
                    };
                    let a = p3(lo.x, lo.y, base + b.z[0] * self.upm);
                    let z = p3(hi.x, hi.y, base + b.z[1] * self.upm);
                    rows.borrow_mut().push(GpuSiteInstance::moving_box(
                        a.min(z), a.max(z), [m.rgb.0 * dim, m.rgb.1 * dim, m.rgb.2 * dim],
                        m.kind, point(m.travel_m) - point(0.0), m.lift_m * self.upm,
                    ));
                    self.tag_instance();
                    continue;
                }
            }
            let slot = equipment_kits::box_finish(&p.piece, &b, p.material.as_deref())
                .and_then(|f| self.finishes.get(f));
            if let Some(slot) = slot {
                let (z0, z1) = (base + b.z[0] * self.upm, base + b.z[1] * self.upm);
                textured_box(buf, lo, hi, z0, z1, b.z[1] - b.z[0], slot, dim);
                continue;
            }
            let rgb = if b.body { body } else { PROP_DARK_RGB };
            let z0 = base + b.z[0] * self.upm;
            let z1 = base + b.z[1] * self.upm;
            self.emit_box(
                buf,
                p3(lo.x, lo.y, z0).min(p3(hi.x, hi.y, z1)),
                p3(lo.x, lo.y, z0).max(p3(hi.x, hi.y, z1)),
                shade(rgb, dim, 1.),
                shade(rgb, dim * 0.8, 1.),
            );
        }
        self.draw_piece_cues(buf, p, base, dim, look);
    }
    fn draw_carved_piece(
        &self,
        buf: &mut MeshBuf,
        p: &PlacedPiece,
        base: f32,
        dim: f32,
        look: &StudioEquipmentPieceFrame,
    ) {
        let (bw, bd) = p.piece.footprint_bays;
        let marks = look_marks(look, &p.piece.piece_id, [bw as f32 * BAY_M, bd as f32 * BAY_M]);
        let body = kit_rgb(p.piece.damage);
        let wrecked = look.health < 300;
        let seed = look.instance_id.bytes().fold(7u64, |h, b| mix64(h ^ u64::from(b)));
        for b in equipment_kits::piece_boxes(&p.piece, 0) {
            let mut x = b.rect[0];
            while x < b.rect[2] - 1e-4 {
                let mut y = b.rect[1];
                let x1 = (x + LOOK_VOXEL_M).min(b.rect[2]);
                while y < b.rect[3] - 1e-4 {
                    let y1 = (y + LOOK_VOXEL_M).min(b.rect[3]);
                    let cx = (x + x1) * 0.5;
                    let cy = (y + y1) * 0.5;
                    let rim = cx - b.rect[0] < LOOK_VOXEL_M
                        || b.rect[2] - cx < LOOK_VOXEL_M
                        || cy - b.rect[1] < LOOK_VOXEL_M
                        || b.rect[3] - cy < LOOK_VOXEL_M;
                    let standing = if !voxel_removed(p.piece.damage, &marks, cx, cy, rim) {
                        // The shell leans and tears beside the hole.
                        let torn = wrecked && mark_covers(&marks, cx, cy, 1.35);
                        Some(if torn { stub_share(&marks, cx, cy, true).map_or(0.45, |s| (s + 0.35).min(1.0)) } else { 1.0 })
                    } else if wrecked && b.z[0] < 0.5 {
                        stub_share(&marks, cx, cy, rim)
                    } else {
                        None
                    };
                    if let Some(standing) = standing {
                        let (rx0, ry0) = equipment_kits::rotate_local(&p.piece, x, y, p.turn);
                        let (rx1, ry1) = equipment_kits::rotate_local(&p.piece, x1, y1, p.turn);
                        let (lo, hi) = self.rect(
                            p.x as f32 + rx0.min(rx1) / BAY_M,
                            p.y as f32 + ry0.min(ry1) / BAY_M,
                            p.x as f32 + rx0.max(rx1) / BAY_M,
                            p.y as f32 + ry0.max(ry1) / BAY_M,
                        );
                        let scorched = mark_covers(&marks, cx, cy, 1.35);
                        let clean = if b.body { body } else { PROP_DARK_RGB };
                        let burnt = if scorched { 1.0 } else { soot(look.health, seed, cx, cy) };
                        let rgb = std::array::from_fn(|i| clean[i] + ([0.18, 0.14, 0.12][i] - clean[i]) * burnt);
                        column(
                            buf,
                            lo.x,
                            lo.y,
                            hi.x,
                            hi.y,
                            base + b.z[0] * self.upm,
                            base + (b.z[0] + (b.z[1] - b.z[0]) * standing) * self.upm,
                            shade(rgb, dim, 1.),
                            shade(rgb, dim * 0.8, 1.),
                        );
                    }
                    y = y1;
                }
                x = x1;
            }
        }
    }
    fn draw_piece_cues(
        &self,
        buf: &mut MeshBuf,
        p: &PlacedPiece,
        base: f32,
        dim: f32,
        look: Option<&StudioEquipmentPieceFrame>,
    ) {
        let Some(look) = look else { return };
        let (w, d) = equipment_kits::footprint(&p.piece, p.turn);
        let (cx, cy) = (p.x as f32 + w as f32 / 2., p.y as f32 + d as f32 / 2.);
        if look.isolated && look.health > 0 {
            let (lo, hi) = self.rect(cx - 0.08, cy - 0.08, cx + 0.08, cy + 0.08);
            column(buf, lo.x, lo.y, hi.x, hi.y, base, base + 1.2 * self.upm, shade([0.85, 0.75, 0.2], dim, 1.), shade([0.7, 0.6, 0.15], dim, 1.));
        }
        if !self.still && look.health < 300 {
            let (lo, hi) = self.rect(cx - 0.06, cy - 0.06, cx + 0.06, cy + 0.06);
            column(buf, lo.x, lo.y, hi.x, hi.y, base + 1.4 * self.upm, base + 2.6 * self.upm, shade([0.25, 0.25, 0.26], dim, 1.), shade([0.2, 0.2, 0.21], dim, 1.));
        }
    }
    /// The kit `module_id` of a piece whose GLB resolves through the registry stylepack path.
    /// `None` means the piece keeps its primitive/proxy look.
    fn piece_glb_key<'p>(&self, p: &'p PlacedPiece) -> Option<&'p str> {
        let id = p.piece.module_id.as_deref()?;
        self.props.contains_key(id).then_some(id)
    }
    /// Whether a placed piece's GLB scene actually resolves for this view, so its primitive is
    /// suppressed and the spawned scene takes over. False when GLB spawning is unavailable or the
    /// scene is missing, keeping the primitive (proxy) visible as the fallback.
    fn piece_scene_ready(&self, p: &PlacedPiece) -> bool {
        let Some((catalog, registry)) = self.glb else {
            return false;
        };
        p.piece
            .module_id
            .as_deref()
            .is_some_and(|id| scene_for_module(catalog, registry, id).is_some())
    }
    /// Base height of a piece: the roof when every bay under it is built to one height, else grade.
    fn piece_base(&self, p: &PlacedPiece, floors: &BayGrid) -> f32 {
        let (w, d) = equipment_kits::footprint(&p.piece, p.turn);
        let under: Vec<u32> = (0..d)
            .flat_map(|j| (0..w).map(move |i| (p.x + i, p.y + j)))
            .map(|(x, y)| floors.floor(x as i32, y as i32))
            .collect();
        let roof = under.iter().all(|f| *f > 0) && under.windows(2).all(|v| v[0] == v[1]);
        if roof { self.ground + self.storey * under[0] as f32 } else { self.ground }
    }
    /// A unit with a condition of its own stands on the ground until that condition breaks it, even
    /// where its tile burns. On a roof, or without a condition, it goes with the tile.
    fn piece_stands(&self, p: &PlacedPiece, floors: &BayGrid, owned: &TileLookup, tile: IVec2) -> bool {
        (self.look_for(p).is_some() && self.piece_base(p, floors) <= self.ground)
            || (owned.contains(tile) && owned.damage(tile) >= 0.999)
    }
    /// GLB spawn records for placed pieces that resolve to a GLB module and whose origin tile is
    /// intact. Mirrors the visibility rule in [`Self::draw`] so a GLB and its primitive never both
    /// draw, and a broken/gone origin tile drops the GLB exactly like the primitive.
    pub fn equipment_glb_spawns(
        &self,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        floors: &BayGrid,
    ) -> Vec<StudioEquipmentGlbSpawn> {
        let owned = TileLookup::new(tiles, damage);
        let mut out = Vec::new();
        for p in self.pieces() {
            let Some(module_id) = self.piece_glb_key(p) else {
                continue;
            };
            if self.look_for(p).is_some_and(piece_needs_carve) {
                continue;
            }
            let tile = self.cell_min(p.x, p.y).floor().as_ivec2();
            if !self.piece_stands(p, floors, &owned, tile) {
                continue;
            }
            let (w, d) = equipment_kits::footprint(&p.piece, p.turn);
            let (cx, cy) = (p.x as f32 + w as f32 / 2., p.y as f32 + d as f32 / 2.);
            let base = self.piece_base(p, floors);
            let center = self.point(cx, cy);
            let yaw = ((self.turns + p.turn) % 4) as f32 * std::f32::consts::FRAC_PI_2;
            out.push(StudioEquipmentGlbSpawn {
                module_id: module_id.to_owned(),
                instance_id: p.instance_id.clone(),
                translation: Vec3::new(center.x, base, -center.y),
                yaw,
            });
        }
        out
    }
    /// One straight connector span between two bay points: a box along its dominant axis, `half_m`
    /// to each side and at `lo_m..hi_m` above grade.
    fn connector_span(&self, buf: &mut MeshBuf, a: Vec2, b: Vec2, half_m: f32, lo_m: f32, hi_m: f32, col: [f32; 3], dim: f32) {
        let half = half_m * TILE_PER_M;
        let along_x = (b.x - a.x).abs() >= (b.y - a.y).abs();
        let (x0, y0, x1, y1) = if along_x {
            (a.x.min(b.x), a.y - half, a.x.max(b.x), a.y + half)
        } else {
            (a.x - half, a.y.min(b.y), a.x + half, a.y.max(b.y))
        };
        let (z0, z1) = (self.ground + lo_m * self.upm, self.ground + hi_m * self.upm);
        column(buf, x0, y0, x1, y1, z0, z1, shade(col, dim, 1.), shade(col, dim * 0.78, 1.));
    }
    /// PK-5: one connector polyline between equipment ports. Kinds read as pipe run, pipe rack,
    /// conveyor, rail spur or cable; the run sits on its tier. Far zoom collapses the run to one
    /// bounding volume that keeps its footprint and height.
    fn draw_connector(&self, buf: &mut MeshBuf, c: &ConnectorRow, dim: f32, coarse: bool) {
        let kind = ConnectorKind::from_str(&c.kind).unwrap_or(ConnectorKind::PipeRun);
        let tier_h = c.tier as f32 * CONNECTOR_TIER_M;
        let steel = [0.55, 0.56, 0.58];
        let dark = [0.32, 0.33, 0.34];
        let world: Vec<Vec2> = c.points.iter().map(|p| self.point(p[0], p[1])).collect();
        if coarse {
            let (mut lo, mut hi) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
            for w in &world {
                lo = lo.min(*w);
                hi = hi.max(*w);
            }
            let (half_m, top_m) = match kind {
                ConnectorKind::RailSpur => (0.4, 0.42),
                ConnectorKind::PipeRack => (0.6, tier_h + CONNECTOR_TIER_M + 0.35),
                ConnectorKind::Conveyor => (0.55, tier_h + 0.95),
                ConnectorKind::PipeRun => (0.3, tier_h + 0.5),
                ConnectorKind::Cable => (0.15, tier_h + 0.22),
            };
            let half = half_m * TILE_PER_M;
            column(buf, lo.x - half, lo.y - half, hi.x + half, hi.y + half,
                self.ground, self.ground + top_m * self.upm,
                shade(steel, dim, 1.), shade(steel, dim * 0.78, 1.));
            return;
        }
        for pair in world.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            match kind {
                ConnectorKind::RailSpur => {
                    self.connector_span(buf, a, b, 0.5, 0.0, 0.35, dark, dim);
                    self.connector_span(buf, a, b, 0.05, 0.35, 0.42, steel, dim);
                }
                ConnectorKind::PipeRun => self.connector_span(buf, a, b, 0.16, tier_h, tier_h + 0.5, steel, dim),
                ConnectorKind::Cable => self.connector_span(buf, a, b, 0.07, tier_h, tier_h + 0.22, dark, dim),
                ConnectorKind::Conveyor => {
                    self.connector_span(buf, a, b, 0.5, tier_h, tier_h + 0.7, [0.5, 0.5, 0.47], dim);
                    self.connector_span(buf, a, b, 0.42, tier_h + 0.7, tier_h + 0.95, [0.16, 0.17, 0.18], dim);
                    let blocked = c.pins.iter().flatten().any(|pin| self.looks.iter().any(|l|
                        l.instance_id == pin.instance_id && (l.isolated || l.health == 0 || l.stopped_by.is_some())));
                    let delta = b - a;
                    let axis = if delta.x.abs() >= delta.y.abs() { Vec2::X } else { Vec2::Y };
                    let length = delta.dot(axis);
                    let count = (length.abs() / (1.2 * TILE_PER_M)).floor() as usize;
                    if let Some(rows) = self.instances.filter(|_| !blocked && !self.still && count >= 2) {
                        let pitch = axis * (length / count as f32);
                        let half = (axis * 0.12 + Vec2::new(axis.y, axis.x) * 0.37) * TILE_PER_M;
                        for i in 0..count - 1 {
                            let center = a + pitch * (i as f32 + 0.5);
                            let bottom = self.ground + (tier_h + 0.95) * self.upm;
                            let lo = p3(center.x - half.x, center.y + half.y, bottom);
                            let hi = p3(center.x + half.x, center.y - half.y, bottom + 0.09 * self.upm);
                            rows.borrow_mut().push(GpuSiteInstance::moving_box(lo, hi,
                                [0.65 * dim, 0.54 * dim, 0.31 * dim], equipment_kits::Drive::Belt, pitch, 0.0));
                            self.tag_instance();
                        }
                    }
                    for t in [0.0, 1.0] {
                        let p = a.lerp(b, t);
                        let foot = 0.12 * TILE_PER_M;
                        column(buf, p.x - foot, p.y - foot, p.x + foot, p.y + foot,
                            self.ground, self.ground + tier_h * self.upm,
                            shade(steel, dim, 1.), shade(steel, dim * 0.78, 1.));
                    }
                }
                ConnectorKind::PipeRack => {
                    self.connector_span(buf, a, b, 0.55, tier_h, tier_h + 0.35, [0.5, 0.5, 0.47], dim);
                    self.connector_span(buf, a, b, 0.55, tier_h + CONNECTOR_TIER_M, tier_h + CONNECTOR_TIER_M + 0.35, [0.5, 0.5, 0.47], dim);
                    for t in [0.0, 1.0] {
                        let p = a.lerp(b, t);
                        let foot = 0.16 * TILE_PER_M;
                        column(buf, p.x - foot, p.y - foot, p.x + foot, p.y + foot,
                            self.ground, self.ground + (tier_h + CONNECTOR_TIER_M + 0.35) * self.upm,
                            shade(steel, dim, 1.), shade(steel, dim * 0.78, 1.));
                    }
                }
            }
        }
    }
    pub fn top(&self, b: &Bay) -> f32 {
        self.ground + self.storey * b.floors as f32
    }
    /// Top of the shell and kit piece vertex spans that [`Self::draw`] wrote into `buf`,
    /// in metres above the site ground, with each span's vertex count.
    pub(super) fn drawn_heights_m(&self, buf: &MeshBuf, spans: &FacadeSpans) -> (f32, u32, f32, u32) {
        let shell = &buf.positions[spans.shell.clone()];
        let equipment = &buf.positions[spans.equipment.clone()];
        (
            vertex_height_m(shell, self.ground, self.upm),
            shell.len() as u32,
            vertex_height_m(equipment, self.ground, self.upm),
            equipment.len() as u32,
        )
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
        open_yard_tile: impl Fn(IVec2) -> bool,
        dim: f32,
        night: f32,
        supply: PowerLightState,
        phase: SiteConstructionPhase,
        coarse: bool,
        emit: Option<SiteEmit>,
    ) -> FacadeSpans {
        let prepared = self.prepare(tiles, damage, night, supply, phase);
        let mut sink = MeshSink::mesh(buf);
        self.emit_prepared(&mut sink, tiles, damage, open_yard_tile, dim, supply, phase, coarse, emit, &prepared)
    }

    /// Draw each dirty section from one height pass.
    pub fn draw_chunks(
        &self,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        open_yard_tile: impl Fn(IVec2) -> bool + Copy,
        dim: f32,
        night: f32,
        supply: PowerLightState,
        phase: SiteConstructionPhase,
        coarse: bool,
        chunks: &[(IVec2, SiteEmit)],
        instances: bool,
    ) -> Vec<(IVec2, MeshBuf, Vec<super::super::site_gpu::GpuSiteInstance>)> {
        let prepared = self.prepare(tiles, damage, night, supply, phase);
        let rows = std::cell::RefCell::new(Vec::new());
        let row_chunks = std::cell::RefCell::new(Vec::new());
        let chunk_tag = std::cell::Cell::new(IVec2::ZERO);
        let mut drawn = self.clone();
        if instances {
            drawn.instances = Some(&rows);
            drawn.instance_chunk = Some(&chunk_tag);
            drawn.instance_chunks = Some(&row_chunks);
        }
        let wanted: HashSet<IVec2> = chunks.iter().map(|(chunk, _)| *chunk).collect();
        let mut meshes = HashMap::new();
        let mut sink = MeshSink {
            one: None,
            chunks: Some(&mut meshes),
            wanted: Some(&wanted),
            chunk_tag: Some(&chunk_tag),
        };
        drawn.emit_prepared(
            &mut sink,
            tiles,
            damage,
            open_yard_tile,
            dim,
            supply,
            phase,
            coarse,
            None,
            &prepared,
        );
        let rows = rows.into_inner();
        let row_chunks = row_chunks.into_inner();
        chunks
            .iter()
            .map(|(chunk, _)| {
                let buf = meshes.remove(chunk).unwrap_or_default();
                let kept = rows
                    .iter()
                    .zip(row_chunks.iter())
                    .filter_map(|(row, owner)| (*owner == *chunk).then_some(*row))
                    .collect();
                (*chunk, buf, kept)
            })
            .collect()
    }

    fn prepare(
        &self,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        night: f32,
        _supply: PowerLightState,
        phase: SiteConstructionPhase,
    ) -> PreparedDraw {
        // Night glow is a draw-time light. The mesh stores the window mask and stays put while glow moves.
        let _ = (night, phase);
        let owned = TileLookup::new(tiles, damage);
        let mut heights = BayGrid::new(self.package);
        let mut floors = BayGrid::new(self.package);
        for b in &self.package.cells {
            floors.set(b.x, b.y, b.floors);
            let tile = self.min(b).floor().as_ivec2();
            if !owned.contains(tile) {
                continue;
            }
            let f = owned.damage(tile);
            if f <= BROKEN_COLUMN_GONE_FRAC || f < 0.999 {
                continue;
            }
            heights.set(b.x, b.y, b.floors);
        }
        PreparedDraw { owned, heights, floors }
    }

    fn emit_prepared(
        &self,
        sink: &mut MeshSink,
        tiles: &HashSet<IVec2>,
        damage: &HashMap<IVec2, f32>,
        open_yard_tile: impl Fn(IVec2) -> bool,
        dim: f32,
        supply: PowerLightState,
        phase: SiteConstructionPhase,
        coarse: bool,
        emit: Option<SiteEmit>,
        prepared: &PreparedDraw,
    ) -> FacadeSpans {
        let mask = &self.package.masks[match supply {
            PowerLightState::Powered => 0,
            PowerLightState::Short => 1,
            _ => 2,
        }];
        let owned = &prepared.owned;
        let heights = &prepared.heights;
        for b in &self.package.cells {
            let min = self.min(b);
            let tile = min.floor().as_ivec2();
            if !owned.contains(tile) || !sink.writes(emit, tile) {
                continue;
            }
            let f = owned.damage(tile);
            if f <= BROKEN_COLUMN_GONE_FRAC || f >= 0.999 {
                continue;
            }
            let h = self.lo + (self.top(b) - self.lo) * f;
            let rock = shade([0.42, 0.38, 0.33], dim, 1.);
            column(sink.buf(tile), min.x, min.y, min.x + 0.25, min.y + 0.25, self.lo, h, rock, rock);
        }
        self.draw_yard(sink, tiles, damage, open_yard_tile, dim, emit);
        let mut equipment = 0..0;
        if props_visible(phase) {
            // Only intact bays (in `heights`) carry equipment; broken / gone tiles drop it.
            for (b, hint) in self.package.props() {
                if heights.floor(b.x as i32, b.y as i32) > 0
                    && sink.writes(emit, self.min(b).floor().as_ivec2())
                {
                    self.draw_prop(sink.buf(self.min(b).floor().as_ivec2()), b, hint, dim);
                }
            }
            // Kit pieces stand by their own condition (`piece_stands`).
            let pieces_from = sink.buf(IVec2::ZERO).positions.len();
            for p in self.pieces() {
                let tile = self.cell_min(p.x, p.y).floor().as_ivec2();
                if self.piece_stands(p, &prepared.floors, owned, tile) && sink.writes(emit, tile) {
                    self.draw_piece(sink.buf(tile), p, &prepared.floors, dim, coarse);
                }
            }
            equipment = pieces_from..sink.buf(IVec2::ZERO).positions.len();
            // Pinned endpoints use the same supporting tile as their equipment, even when the
            // port anchor sits directly on the edge. Intermediate bends may cross open bays.
            for c in &self.connectors {
                let point_tile = |p: &[f32; 2]| self.point(p[0], p[1]).floor().as_ivec2();
                let intact = |tile| owned.damage(tile) >= 0.999;
                let visible = if let Some(pins) = &c.pins {
                    let ends = |pin: &::studio_package::ConnectorPin| -> Option<(bool, bool)> {
                        self.pieces().find(|p| p.instance_id.as_deref() == Some(pin.instance_id.as_str()) && p.piece.piece_id == pin.piece_id).map(|p| {
                            let tile = self.cell_min(p.x, p.y).floor().as_ivec2();
                            let look = self.look_for(p);
                            (self.piece_stands(p, &prepared.floors, owned, tile) && look.is_none_or(|l| l.health > 0), look.is_some())
                        })
                    };
                    let ends: Vec<_> = pins.iter().map(ends).collect();
                    // A pipe between units with a condition falls with them, not with the ground.
                    ends.iter().all(|e| e.is_some_and(|(up, _)| up))
                        && (ends.iter().all(|e| e.is_some_and(|(_, own)| own))
                            || c.points[1..c.points.len() - 1].iter().all(|p| intact(point_tile(p))))
                } else {
                    c.points.iter().all(|p| {
                        let tile = point_tile(p);
                        owned.contains(tile) && intact(tile)
                    })
                };
                if visible && c.points.first().is_some_and(|p| sink.writes(emit, point_tile(p))) {
                    let tile = point_tile(&c.points[0]);
                    self.draw_connector(sink.buf(tile), c, dim, coarse);
                }
            }
        }
        let shell_from = sink.buf(IVec2::ZERO).positions.len();
        let roof = shade([0.32, 0.35, 0.37], dim, 1.);
        let mut roof_used = vec![false; heights.floors.len()];
        for y in 0..heights.depth {
            for x in 0..heights.width {
                let i = (y * heights.width + x) as usize;
                let floors = heights.floors[i];
                if floors == 0 || roof_used[i] || !sink.writes(emit, self.cell_min(x, y).floor().as_ivec2()) {
                    continue;
                }
                let mut span_x = 1;
                while x + span_x < heights.width
                    && heights.floor((x + span_x) as i32, y as i32) == floors
                    && !roof_used[(y * heights.width + x + span_x) as usize]
                    && sink.writes(emit, self.cell_min(x + span_x, y).floor().as_ivec2())
                    && (sink.chunks.is_none()
                        || same_chunk(
                            self.cell_min(x, y).floor().as_ivec2(),
                            self.cell_min(x + span_x, y).floor().as_ivec2(),
                        ))
                {
                    span_x += 1;
                }
                let mut span_y = 1;
                'grow: loop {
                    if y + span_y >= heights.depth {
                        break;
                    }
                    for dx in 0..span_x {
                        let next = ((y + span_y) * heights.width + x + dx) as usize;
                        if heights.floors[next] != floors
                            || roof_used[next]
                            || !sink.writes(emit, self.cell_min(x + dx, y + span_y).floor().as_ivec2())
                            || (sink.chunks.is_some()
                                && !same_chunk(
                                    self.cell_min(x, y).floor().as_ivec2(),
                                    self.cell_min(x + dx, y + span_y).floor().as_ivec2(),
                                ))
                        {
                            break 'grow;
                        }
                    }
                    span_y += 1;
                }
                for dy in 0..span_y {
                    for dx in 0..span_x {
                        roof_used[((y + dy) * heights.width + x + dx) as usize] = true;
                    }
                }
                let (x0, y0) = (x as f32, y as f32);
                let (x1, y1) = (x0 + span_x as f32, y0 + span_y as f32);
                let top = self.ground + self.storey * floors as f32;
                let corners = [self.point(x0, y0), self.point(x1, y0), self.point(x1, y1), self.point(x0, y1)];
                sink.buf(self.cell_min(x, y).floor().as_ivec2())
                    .quad(corners.map(|v| p3(v.x, v.y, top)), Vec3::Y, [Vec2::ZERO; 4], roof);
            }
        }
        for b in &self.package.cells {
            let ij = IVec2::new(b.x as i32, b.y as i32);
            if heights.floor(ij.x, ij.y) == 0 || !sink.writes(emit, self.min(b).floor().as_ivec2()) {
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
            let roof_light = mask.get_pixel(b.column, mask.height() - 1)[1] as f32 / 255.0;
            let tile = self.min(b).floor().as_ivec2();
            if roof_light > 0.0 {
                let top = self.top(b);
                let buf = sink.buf(tile);
                let from = buf.positions.len();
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
                buf.mark_since(from, [roof_light, super::super::site_submit::ROOF_LIGHT_MARK_Y]);
            }
            for (face, offset) in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                .into_iter()
                .enumerate()
            {
                let a = corners[(face + 1) % 4];
                let z = corners[(face + 2) % 4];
                let out = ((a + z) * 0.5 - center).normalize();
                let normal = p3(out.x, out.y, 0.);
                let bottom = heights.floor(ij.x + offset.x, ij.y + offset.y);
                for floor in bottom..b.floors {
                    let h = self.ground + floor as f32 * self.storey;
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
                    let section = self.package.wall_sections.get(&[b.x, b.y, floor, face as u32]);
                    // Baked sign: the wall section's `sign_ref` samples its shared sign atlas slot
                    // near the top of the storey on this exact exposed face. A `sign_ref` without a
                    // packed slot is unsupported (counted in the report) and draws nothing here.
                    if let Some(slot) = section
                        .and_then(|row| row.sign_ref.as_deref())
                        .and_then(|sign_ref| self.signs.get(sign_ref))
                    {
                        // Mirrors the Studio sign patch: 114/160 wide, 12/120 tall, top-centred.
                        let (l, r) = (23. / 160., 137. / 160.);
                        let (low, high) = (h + 1. / 120. * self.storey, h + 13. / 120. * self.storey);
                        sink.buf(tile).quad(quad(l, r, low, high, 0.004), normal, sign_slot_uvs(slot, self.mirror), shade([1.; 3], dim, 1.));
                    }
                    let span = self.package.doors.spans.iter().find(|&&(_, start, n)| {
                        floor == 0
                            && face == 1
                            && b.y + 1 == self.package.size.y
                            && (start..start + n).contains(&b.x)
                    });
                    let anchor = span
                        .and_then(|&(x, _, _)| heights.cell(self.package, x, b.y))
                        .unwrap_or(b);
                    let door = floor == 0
                        && anchor.entrance_face == Some(face as u32)
                        && anchor.door_hint.is_some();
                    let mask_i = mask.get_pixel(anchor.column, 4 * floor + face as u32)
                        [if door { 2 } else { 0 }] as f32
                        / 255.;
                    let glass = Vec3::new(0.12, 0.2, 0.26) * dim;
                    if let Some(row) = section.filter(|row| !door && !matches!(row.style, WallStyle::Inherited)) {
                        draw_wall_style(sink.buf(tile), row.style, quad, normal, h, self.storey, dim, mask_i, glass.extend(1.).to_array());
                        continue;
                    }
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
                    self.emit_quad(
                        sink.buf(tile),
                        quad(l, 1. - l, low, upper, 0.002),
                        normal,
                        [Vec2::ZERO; 4],
                        shade([0.075, 0.084, 0.095], dim, 1.),
                    );
                    let sill = if door {
                        h + 0.48 * self.storey
                    } else {
                        low + 0.04 * self.storey
                    };
                    for (start, end) in [(l + 0.025, 0.486), (0.514, 0.975 - l)] {
                        self.emit_window(
                            sink.buf(tile),
                            quad(start, end, sill, upper - 0.04 * self.storey, 0.003),
                            normal,
                            mask_i,
                            glass.extend(1.).to_array(),
                        );
                    }
                }
            }
        }
        self.draw_shell_walls(sink, &heights, dim, emit);
        FacadeSpans { shell: shell_from..sink.buf(IVec2::ZERO).positions.len(), equipment }
    }

    /// Finish and colour of one exposed wall bay.
    fn wall_finish(&self, x: u32, y: u32, floor: u32, face: u32, dim: f32) -> ([Vec2; 4], [f32; 4]) {
        let section = self.package.wall_sections.get(&[x, y, floor, face]);
        let uv = section
            .and_then(|row| row.material.as_ref())
            .and_then(|id| self.finishes.get(id))
            .copied()
            .unwrap_or(self.package.uv);
        let tint = if uv[0] == Vec2::ZERO { [0.55, 0.48, 0.4] } else { [1.; 3] };
        (uv, shade(tint, dim, 1.))
    }

    /// Merge contiguous wall bays that share a face, storey span, finish, and colour.
    fn draw_shell_walls(&self, sink: &mut MeshSink, heights: &BayGrid, dim: f32, emit: Option<SiteEmit>) {
        let offsets = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
        let max_floors = heights.floors.iter().copied().max().unwrap_or(0);
        for (face, offset) in offsets.into_iter().enumerate() {
            let face = face as u32;
            for floor in 0..max_floors {
                let lines = if face % 2 == 0 { heights.width } else { heights.depth };
                let along_n = if face % 2 == 0 { heights.depth } else { heights.width };
                for fixed in 0..lines {
                    let mut along = 0;
                    while along < along_n {
                        let (x, y) = if face % 2 == 0 { (fixed, along) } else { (along, fixed) };
                        let floors = heights.floor(x as i32, y as i32);
                        let bottom = heights.floor(x as i32 + offset.x, y as i32 + offset.y);
                        if floors <= floor
                            || bottom > floor
                            || !sink.writes(emit, self.cell_min(x, y).floor().as_ivec2())
                        {
                            along += 1;
                            continue;
                        }
                        let (uv, color) = self.wall_finish(x, y, floor, face, dim);
                        let base = if floor == 0 { self.lo } else { self.ground + floor as f32 * self.storey };
                        let top = self.ground + (floor + 1) as f32 * self.storey;
                        let start = along;
                        along += 1;
                        while along < along_n {
                            let (nx, ny) = if face % 2 == 0 { (fixed, along) } else { (along, fixed) };
                            let nf = heights.floor(nx as i32, ny as i32);
                            let nb = heights.floor(nx as i32 + offset.x, ny as i32 + offset.y);
                            if nf <= floor
                                || nb > floor
                                || !sink.writes(emit, self.cell_min(nx, ny).floor().as_ivec2())
                            || (sink.chunks.is_some()
                                && !same_chunk(
                                    self.cell_min(x, y).floor().as_ivec2(),
                                    self.cell_min(nx, ny).floor().as_ivec2(),
                                ))
                            {
                                break;
                            }
                            let (nuv, ncolor) = self.wall_finish(nx, ny, floor, face, dim);
                            let nbase = if floor == 0 { self.lo } else { self.ground + floor as f32 * self.storey };
                            if nuv != uv || ncolor != color || nbase != base {
                                break;
                            }
                            along += 1;
                        }
                        let end = along;
                        let (bx, by) = if face % 2 == 0 { (fixed, start) } else { (start, fixed) };
                        let tile = self.cell_min(bx, by).floor().as_ivec2();
                        self.emit_wall_run(sink.buf(tile), face, fixed, start, end, base, top, uv, color);
                    }
                }
            }
        }
    }

    fn emit_wall_run(
        &self,
        buf: &mut MeshBuf,
        face: u32,
        fixed: u32,
        start: u32,
        end: u32,
        base: f32,
        top: f32,
        uv: [Vec2; 4],
        color: [f32; 4],
    ) {
        let (a, z) = match face {
            0 => (self.point(fixed as f32 + 1., start as f32), self.point(fixed as f32 + 1., end as f32)),
            1 => (self.point(end as f32, fixed as f32 + 1.), self.point(start as f32, fixed as f32 + 1.)),
            2 => (self.point(fixed as f32, end as f32), self.point(fixed as f32, start as f32)),
            _ => (self.point(start as f32, fixed as f32), self.point(end as f32, fixed as f32)),
        };
        let local_mid = match face {
            0 => Vec2::new(fixed as f32 + 1., (start + end) as f32 * 0.5),
            1 => Vec2::new((start + end) as f32 * 0.5, fixed as f32 + 1.),
            2 => Vec2::new(fixed as f32, (start + end) as f32 * 0.5),
            _ => Vec2::new((start + end) as f32 * 0.5, fixed as f32),
        };
        let inward = match face {
            0 => Vec2::NEG_X,
            1 => Vec2::NEG_Y,
            2 => Vec2::X,
            _ => Vec2::Y,
        };
        let mid = self.point(local_mid.x, local_mid.y);
        let inside = self.point(local_mid.x + inward.x, local_mid.y + inward.y);
        let out = (mid - inside).normalize_or_zero();
        let normal = p3(out.x, out.y, 0.);
        let corners = [p3(a.x, a.y, base), p3(z.x, z.y, base), p3(z.x, z.y, top), p3(a.x, a.y, top)];
        if uv[0] == Vec2::ZERO {
            buf.quad(corners, normal, uv, color);
        } else {
            let repeats = (end - start) as f32;
            buf.tiled_quad(
                corners,
                normal,
                uv,
                [Vec2::ZERO, Vec2::new(repeats, 0.), Vec2::new(repeats, 1.), Vec2::new(0., 1.)],
                color,
            );
        }
    }
}

/// Vertex index ranges written by [`Facade::draw`].
pub(super) struct FacadeSpans {
    shell: std::ops::Range<usize>,
    equipment: std::ops::Range<usize>,
}

fn vertex_height_m(positions: &[[f32; 3]], ground: f32, upm: f32) -> f32 {
    let Some(max_y) = positions.iter().map(|p| p[1]).reduce(f32::max) else {
        return 0.0;
    };
    ((max_y - ground) / upm.max(1e-6)).max(0.0)
}

/// Render-only inputs for the Studio equipment GLB spawn (one domain: site representation).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct StudioGlbSpawnInputs<'w> {
    catalog: Res<'w, ProceduralModuleSceneCatalog>,
    registry: Res<'w, ProceduralModuleRegistry>,
    visual: Res<'w, ProceduralModuleVisualPolicy>,
    packages: Res<'w, StudioPackageBook>,
    field: Res<'w, PixelWorldTerrainField>,
    mask: Option<Res<'w, DestructionMaskBook>>,
    equipment: Option<Res<'w, StudioEquipmentFrame>>,
}

/// Despawn-and-respawn cache for spawned Studio-equipment GLB scene children.
#[derive(Default)]
pub(crate) struct StudioEquipmentGlbState {
    entities: Vec<Entity>,
    key: Option<u64>,
}

impl StudioEquipmentGlbState {
    /// Records a new spawn key and returns the previously spawned entities to despawn, or `None`
    /// when the key is unchanged (the cached set is still valid). Draining before respawn keeps a
    /// reload to exactly one instance per piece instead of stacking duplicates.
    fn take_on_key_change(&mut self, key: u64) -> Option<Vec<Entity>> {
        if self.key == Some(key) {
            return None;
        }
        self.key = Some(key);
        Some(std::mem::take(&mut self.entities))
    }
}

/// World transform for a resolved Studio-equipment GLB spawn: voxel display translation, site +
/// piece yaw, and a uniform `upm` (units per metre) scale so the authored metre-space GLB matches
/// the voxel grid.
fn equipment_glb_transform(spawn: &StudioEquipmentGlbSpawn, upm: f32) -> Transform {
    Transform {
        translation: spawn.translation,
        rotation: Quat::from_rotation_y(spawn.yaw),
        scale: Vec3::splat(upm),
    }
}

/// Spawn the real GLB module mesh for Studio equipment pieces that resolve a `module_id`, on the
/// voxel layer, at the same bay/rotation/base the primitive would use. A piece without a resolved
/// module keeps its primitive (drawn by [`Facade::draw_piece`]); a broken origin tile drops the GLB
/// exactly like the primitive. Presentation only: this spawns scene children and never writes sim.
pub(crate) fn sync_studio_equipment_glbs(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    inputs: StudioGlbSpawnInputs,
    sites: Query<(
        Entity,
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&crate::construction::DamBody>,
        Option<&crate::construction::SiteColumnIntegrity>,
        Option<&crate::construction::DestructibleDamage>,
        Option<&crate::construction::SiteStageProgress>,
        Option<&SitePackagePin>,
        Option<&crate::construction::SiteEquipmentAdditions>,
    )>,
    mut state: Local<StudioEquipmentGlbState>,
) {
    let StudioGlbSpawnInputs { catalog, registry, visual, packages, field, mask, equipment } = inputs;
    if !visual.meshes_active || !pixel_world_on(&mode, &cam, &field) {
        for e in state.entities.drain(..) {
            commands.entity(e).despawn();
        }
        state.key = None;
        return;
    }

    // Per-footprint-tile remaining structure (mirrors `sync_pixel_world_sites`): dam column crest
    // → per-column integrity → staged collapse.
    let col_fracs = |dam: Option<&crate::construction::DamBody>,
                     cols: Option<&crate::construction::SiteColumnIntegrity>,
                     dmg: Option<&crate::construction::DestructibleDamage>,
                     tiles: &[IVec2]|
     -> Option<Vec<f32>> {
        if let Some(d) = dam {
            return Some(d.column_integrity.iter().map(|i| crate::construction::dam_column_crest_fraction(*i)).collect());
        }
        if let Some(c) = cols {
            if c.columns.len() == tiles.len() {
                return Some(c.columns.clone());
            }
        }
        dmg.and_then(|d| damage_stage_column_fracs(d.stage, tiles))
    };

    let mut key = packages.revision ^ field.ground_revision ^ mask.as_ref().map_or(0, |m| m.revision);
    if let Some(frame) = equipment.as_ref() {
        for site in &frame.sites {
            key = mix64(key ^ looks_key(&site.pieces));
        }
    }
    for (entity, _planned, site, fp, dam, cols, damage, _stage, pin, additions) in &sites {
        let dmg = col_fracs(dam, cols, damage, &fp.tiles)
            .map_or(0u64, |f| f.iter().fold(0u64, |h, x| mix64(h ^ (x * 20.0) as u64)));
        key = mix64(
            key ^ dmg
                ^ entity.to_bits()
                ^ ((site.phase as u64) << 48)
                ^ (pin.map_or(0, |p| u64::from(p.package_revision)) << 32)
                ^ additions.map_or(0, |added| added.instances.len() as u64),
        );
    }
    let Some(to_despawn) = state.take_on_key_change(key) else {
        return;
    };
    for e in to_despawn {
        commands.entity(e).despawn();
    }

    for (entity, planned, site, fp, dam, cols, damage, stage, pin, additions) in &sites {
        if !props_visible(site.phase) {
            continue;
        }
        let looks = equipment
            .as_ref()
            .and_then(|frame| frame.sites.iter().find(|row| row.site == entity))
            .map(|row| row.pieces.as_slice())
            .unwrap_or(&[]);
        let Some(facade) = Facade::new(
            Some(packages.as_ref()),
            pin.map(|p| p.package_revision),
            planned,
            fp,
            site,
            stage.map_or(0.0, |s| s.progress),
            field.as_ref(),
            0.0,
        )
        .map(|facade| {
            let facade = facade.with_looks(looks, true);
            match additions {
                Some(added) => facade.with_additions(placed_additions(&added.instances)),
                None => facade,
            }
        }) else {
            continue;
        };
        // Owned, mask-filtered footprint tiles (same rule as `build_site`).
        let tiles: HashSet<IVec2> = fp
            .tiles
            .iter()
            .copied()
            .filter(|t| mask.as_deref().is_none_or(|m| m.cell(t.x, t.y) < MASK_DESTROYED))
            .collect();
        let col_damage: HashMap<IVec2, f32> = match col_fracs(dam, cols, damage, &fp.tiles) {
            Some(f) if f.len() == fp.tiles.len() => fp.tiles.iter().copied().zip(f).collect(),
            _ => HashMap::new(),
        };
        let mut floors = BayGrid::new(facade.package);
        for bay in &facade.package.cells {
            floors.set(bay.x, bay.y, bay.floors);
        }
        let upm = field.units_per_metre.max(1e-4);
        for spawn in facade.equipment_glb_spawns(&tiles, &col_damage, &floors) {
            let Some(scene) = scene_for_module(&catalog, &registry, &spawn.module_id).cloned() else {
                continue;
            };
            let module = StudioEquipmentGlb {
                module_id: spawn.module_id.clone(),
                instance_id: spawn.instance_id.clone(),
                site: entity,
            };
            let name = Name::new(format!("Studio {:?} / {} / {}", module.site,
                module.module_id, module.instance_id.as_deref().unwrap_or("unassigned")));
            let e = commands
                .spawn((
                    name,
                    WorldAssetRoot(scene),
                    equipment_glb_transform(&spawn, upm),
                    Visibility::Inherited,
                    layer(),
                    Pickable::IGNORE,
                    crate::render::mig_a_static_bulk_bundle(),
                    module,
                ))
                .id();
            state.entities.push(e);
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
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::new(6, 4), Vec::new()),
            size: UVec2::new(6, 4),
            masks: std::array::from_fn(|_| image::RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: BTreeMap::new(),
        }
    }

    static NO_PROPS: BTreeMap<String, PropModule> = BTreeMap::new();
    static NO_FINISHES: BTreeMap<String, [Vec2; 4]> = BTreeMap::new();
    static NO_SIGNS: BTreeMap<String, [Vec2; 4]> = BTreeMap::new();

    fn facade(package: &StudioPackage, turns: u8) -> Facade<'_> {
        with_props(package, &NO_PROPS, turns)
    }

    fn with_props<'a>(package: &'a StudioPackage, props: &'a BTreeMap<String, PropModule>, turns: u8) -> Facade<'a> {
        Facade {
            package,
            props,
            finishes: &NO_FINISHES,
            signs: &NO_SIGNS,
            origin: Vec2::new(10., 20.),
            turns,
            mirror: false,
            lo: 1.,
            ground: 1.,
            storey: 3. / 16.,
            upm: 1. / 16.,
            connectors: Vec::new(),
            glb: None,
            looks: &[],
            still: true,
            carve: true,
            extra: Vec::new(),
            instances: None,
            instance_chunk: None,
            instance_chunks: None,
        }
    }

    fn draw(f: &Facade, tiles: &HashSet<IVec2>, damage: &HashMap<IVec2, f32>) -> MeshBuf {
        let mut buf = MeshBuf::default();
        f.draw(
            &mut buf,
            tiles,
            damage,
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            None,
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
    fn sparse_plot_draws_healthy_open_yard_without_restoring_a_destroyed_tile() {
        let mut pkg = package(vec![YardCell { x: 5, y: 1, fill: YardFill::Grass, tree: false }]);
        for turns in 0..4 {
            let f = facade(&pkg, turns);
            let tile = f.cell_min(5, 1).floor().as_ivec2();
            let mut buf = MeshBuf::default();
            f.draw_yard(&mut MeshSink::mesh(&mut buf), &HashSet::new(), &HashMap::new(), |t| t == tile, 1., None);
            assert!(!buf.positions.is_empty());
            assert!(inside(&buf, tile));
            let mut blocked = MeshBuf::default();
            f.draw_yard(&mut MeshSink::mesh(&mut blocked), &HashSet::new(), &HashMap::new(), |_| false, 1., None);
            assert!(blocked.positions.is_empty());
        }
        // A second bay on the same tile carried the destroyed shell.
        pkg.cells.push(equipped("prop_vent", false).cells.remove(0));
        let mut destroyed = MeshBuf::default();
        facade(&pkg, 0).draw_yard(&mut MeshSink::mesh(&mut destroyed), &HashSet::new(), &HashMap::new(), |_| true, 1., None);
        assert!(destroyed.positions.is_empty());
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
    fn yard_deck_shares_wall_shading_and_stays_opaque_through_day_and_night() {
        let pkg = package(vec![YardCell { x: 5, y: 1, fill: YardFill::Grass, tree: false }]);
        let f = facade(&pkg, 0);
        let tile = f.cell_min(5, 1).floor().as_ivec2();
        for dim in [0.35f32, 1.0] {
            let mut buf = MeshBuf::default();
            f.draw_yard(&mut MeshSink::mesh(&mut buf), &HashSet::from([tile]), &HashMap::new(), |_| false, dim, None);
            assert!(!buf.positions.is_empty(), "dim {dim}");
            // The deck top reads exactly as grass scaled by the wall dim: dark at night, full at noon.
            let grass = shade(GRASS_RGB, dim, 1.);
            let top: Vec<_> = buf
                .normals
                .iter()
                .zip(&buf.colors)
                .filter(|(n, _)| n[1] > 0.5)
                .collect();
            assert!(!top.is_empty(), "dim {dim}: deck top present");
            assert!(top.iter().all(|(_, c)| {
                (c[0] - grass[0]).abs() < 1e-5
                    && (c[1] - grass[1]).abs() < 1e-5
                    && (c[2] - grass[2]).abs() < 1e-5
            }), "dim {dim}: deck top is shaded grass, never glowing");
            // Only the two shaded, opaque colours (grass top, paved side) exist: no emissive term,
            // no translucent slab. The fill never glows at night.
            let paved_side = shade(PAVED_RGB, dim * 0.85, 1.);
            assert!(buf.colors.iter().all(|c| {
                [grass, paved_side].iter().any(|a| {
                    (c[0] - a[0]).abs() < 1e-5
                        && (c[1] - a[1]).abs() < 1e-5
                        && (c[2] - a[2]).abs() < 1e-5
                        && c[3] == a[3]
                })
            }), "dim {dim}: only shaded, opaque colours");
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

    /// The 6x4 package with kit pieces from the shipped library placed by Studio rows.
    fn with_equipment(rows: &[(&str, u32, u32, u8)]) -> StudioPackage {
        let mut pkg = equipped("", false);
        pkg.cells[0].prop_hint = None;
        pkg.equipment_rows = rows
            .iter()
            .map(|&(id, x, y, turn)| super::super::super::studio_package::EquipmentRow { piece_id: id.into(), x, y, turn, material: None, instance_id: None })
            .collect();
        let kits = equipment_kits::EquipmentKitBook::load_default();
        pkg.resolve_equipment(&kits);
        pkg
    }

    fn top_of(buf: &MeshBuf) -> f32 {
        buf.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max)
    }

    #[test]
    fn drawn_shell_height_stays_two_storeys_when_equipment_is_taller() {
        let pkg = with_equipment(&[("flare_tall", 0, 0, 0)]);
        let f = facade(&pkg, 0);
        let mut buf = MeshBuf::default();
        let spans = f.draw(&mut buf, &footprint(0), &HashMap::new(), |_| false, 1., 0., PowerLightState::Powered, SiteConstructionPhase::Operational, false, None);
        let (shell_m, shell_verts, equipment_m, equipment_verts) = f.drawn_heights_m(&buf, &spans);
        assert!(shell_verts > 0);
        assert_eq!(spans.shell.end, buf.positions.len());
        assert!((top_of(&buf) - (f.ground + equipment_m * f.upm)).abs() < 1e-4);
        let mut empty = MeshBuf::default();
        let none = f.draw(&mut empty, &HashSet::new(), &HashMap::new(), |_| false, 1., 0., PowerLightState::Powered, SiteConstructionPhase::Operational, false, None);
        assert_eq!(f.drawn_heights_m(&empty, &none), (0.0, 0, 0.0, 0), "undrawn tiles add no height");
        assert!((shell_m - 6.0).abs() < 0.05, "shell {shell_m}");
        assert!(equipment_verts > 0);
        assert!(equipment_m > shell_m + 10.0, "equipment {equipment_m} shell {shell_m}");
    }

    #[test]
    fn coarse_equipment_keeps_height_and_reduces_geometry() {
        let pkg = with_equipment(&[("fired_heater", 2, 0, 1)]);
        let f = facade(&pkg, 0);
        let piece = &pkg.equipment[0];
        let mut fine = MeshBuf::default();
        let mut coarse = MeshBuf::default();
        f.draw_piece(&mut fine, piece, &BayGrid::new(f.package), 1., false);
        f.draw_piece(&mut coarse, piece, &BayGrid::new(f.package), 1., true);
        assert!(!coarse.positions.is_empty());
        assert!(coarse.positions.len() < fine.positions.len());
        assert!((top_of(&coarse) - top_of(&fine)).abs() < 1e-5);
    }

    /// A connector row placed on the 6x4 package for facade draw tests.
    #[test]
    fn connector_draws_at_its_tier_and_drops_when_a_point_tile_breaks() {
        let pkg = package(Vec::new());
        let points = vec![[0.5, 0.5], [5.5, 0.5]];
        for turns in 0..4u8 {
            let mut f = facade(&pkg, turns);
            f.connectors = vec![ConnectorRow { kind: "pipe_run".into(), tier: 1, points: points.clone(), pins: None }];
            let tiles = footprint(turns);
            let buf = draw(&f, &tiles, &HashMap::new());
            // A pipe run on tier 1 stands 4 m up and reads ~4.5 m tall at 1/16 unit per metre.
            let top = top_of(&buf);
            assert!((top - (1. + 4.5 / 16.)).abs() < 1e-4, "turn {turns}: pipe top {top}");
            assert!(!buf.positions.is_empty(), "turn {turns}: connector drawn");
            // A broken tile under any point drops the whole run (nothing else is in this package).
            let broken_tile = f.point(0.5, 0.5).floor().as_ivec2();
            let broken = draw(&f, &tiles, &HashMap::from([(broken_tile, 0.5)]));
            assert!(broken.positions.is_empty(), "turn {turns}: broken tile drops connector");
        }
    }

    #[test]
    fn pinned_connector_on_tile_edge_draws_from_its_equipment_support() {
        let mut pkg = with_equipment(&[("reactor_stirred", 3, 2, 1), ("reactor_stirred", 1, 2, 0)]);
        pkg.equipment[0].instance_id = Some("first".into());
        pkg.equipment[1].instance_id = Some("second".into());
        let mut f = facade(&pkg, 0);
        let owner = f.cell_min(3, 2).floor().as_ivec2();
        assert_ne!(owner, f.point(4.0, 2.5).floor().as_ivec2());
        let tiles = HashSet::from([owner]);
        let baseline = draw(&f, &tiles, &HashMap::new()).positions.len();
        let row = serde_json::json!({"kind":"PipeRun", "tier":1, "points":[[4.0, 2.5], [1.0, 2.5]], "pins":[
            {"instance_id":"first", "piece_id":"reactor_stirred", "port_id":"out"},
            {"instance_id":"second", "piece_id":"reactor_stirred", "port_id":"feed"}
        ]});
        f.connectors = vec![serde_json::from_value(row).unwrap()];
        assert!(draw(&f, &tiles, &HashMap::new()).positions.len() > baseline);
        assert!(draw(&f, &tiles, &HashMap::from([(owner, 0.5)])).positions.is_empty());
    }

    #[test]
    fn kit_drives_follow_orientation_and_keep_the_static_fallback() {
        // The 2x6 crane only fits the 6x4 plan lying along x clear of its cell, where local +Y points to -x.
        for (id, y, turn, travel, lift) in [("gantry_crane", 2, 1, Vec2::new(-6.25, 0.0), 2.4), ("mine_belt", 0, 0, Vec2::new(0.0, 1.05), 0.0)] {
            let pkg = with_equipment(&[(id, 0, y, turn)]);
            for turns in 0..4 {
                let rows = std::cell::RefCell::new(Vec::new());
                let f = facade(&pkg, turns).with_looks(&[], false).with_instances(&rows);
                let piece = &pkg.equipment[0];
                let floors = BayGrid::new(&pkg);
                f.draw_piece(&mut MeshBuf::default(), piece, &floors, 1., false);
                let delta = f.point(travel.x / BAY_M, travel.y / BAY_M) - f.point(0., 0.);
                let expected = p3(delta.x, delta.y, lift * f.upm);
                assert!(rows.borrow().iter().any(|r| r.excursion().distance(expected) < 1e-5), "{id} {turns}");
                rows.borrow_mut().clear();
                f.with_looks(&[], true).draw_piece(&mut MeshBuf::default(), piece, &floors, 1., false);
                assert!(rows.borrow().iter().all(|r| r.origin_kind[3] < 2.0));
                let mut fallback = MeshBuf::default();
                facade(&pkg, turns).draw_piece(&mut fallback, piece, &floors, 1., false);
                assert!(!fallback.positions.is_empty());
            }
        }
    }

    #[test]
    fn connectors_are_as_wide_as_the_studio_draws_them() {
        let pkg = package(Vec::new());
        let f = facade(&pkg, 0);
        for (kind, wide_m) in [("PipeRun", 0.32), ("PipeRack", 1.1), ("Conveyor", 1.0), ("RailSpur", 1.0), ("Cable", 0.14)] {
            let run = ConnectorRow { kind: kind.into(), tier: 0, points: vec![[1., 1.], [5., 1.]], pins: None };
            let mut buf = MeshBuf::default();
            f.draw_connector(&mut buf, &run, 1., false);
            let z = || buf.positions.iter().map(|p| p[2]);
            let width = z().fold(f32::MIN, f32::max) - z().fold(f32::MAX, f32::min);
            assert!((width / TILE_PER_M - wide_m).abs() < 1e-3, "{kind}: {} m", width / TILE_PER_M);
        }
    }

    #[test]
    fn conveyor_cleats_travel_in_the_order_of_the_connector_points() {
        let pkg = package(Vec::new());
        let rows = std::cell::RefCell::new(Vec::new());
        let f = facade(&pkg, 0).with_looks(&[], false).with_instances(&rows);
        let run = ConnectorRow { kind: "Conveyor".into(), tier: 0, points: vec![[3., 1.], [1., 1.], [1., 3.]], pins: None };
        f.draw_connector(&mut MeshBuf::default(), &run, 1., false);
        assert!(rows.borrow().iter().any(|r| r.excursion().x < 0.0));
        assert!(rows.borrow().iter().any(|r| r.excursion().z < 0.0));
    }

    #[test]
    fn coarse_connector_collapses_to_one_volume_with_the_same_height() {
        let pkg = package(Vec::new());
        let points = vec![[0.5, 0.5], [5.5, 0.5], [5.5, 3.5]];
        let mut f = facade(&pkg, 0);
        f.connectors = vec![ConnectorRow { kind: "pipe_rack".into(), tier: 1, points, pins: None }];
        let row = f.connectors[0].clone();
        let mut fine = MeshBuf::default();
        let mut coarse = MeshBuf::default();
        f.draw_connector(&mut fine, &row, 1., false);
        f.draw_connector(&mut coarse, &row, 1., true);
        assert!(!coarse.positions.is_empty());
        assert!(coarse.positions.len() < fine.positions.len(), "{} vs {}", coarse.positions.len(), fine.positions.len());
        assert!((top_of(&coarse) - top_of(&fine)).abs() < 1e-5);
    }

    #[test]
    fn ground_piece_stands_on_grade_inside_its_rotated_footprint_for_every_turn() {
        // Flare stack (1x1, 45 m) on open bay (0, 0); heater (2x3) turned once at (2, 0) -> 3x2.
        let pkg = with_equipment(&[("flare_stack", 0, 0, 0), ("fired_heater", 2, 0, 1)]);
        assert_eq!(pkg.equipment.len(), 2);
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            let buf = draw(&f, &footprint(turns), &HashMap::new());
            assert!((top_of(&buf) - (1. + 45. / 16.)).abs() < 1e-3, "turn {turns}: 45 m flare, got {}", top_of(&buf));
            let (lo, hi) = f.rect(0., 0., 1., 1.);
            let flare: Vec<_> = buf.positions.iter().filter(|p| p[1] > 1. + 36. / 16.).collect();
            assert!(!flare.is_empty());
            assert!(flare.iter().all(|p| p[0] >= lo.x - 1e-4 && p[0] <= hi.x + 1e-4 && -p[2] >= lo.y - 1e-4 && -p[2] <= hi.y + 1e-4),
                "turn {turns}: flare leaves its bay");
            let lowest = buf.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(lowest >= 1. - 1e-4, "nothing sinks below grade");
        }
    }

    #[test]
    fn roof_piece_sits_on_the_roof_and_damage_on_the_origin_tile_hides_it() {
        // Lift overrun (1x1 roof piece, 3 m) on the 2-floor bay at (5, 1).
        let pkg = with_equipment(&[("lift_overrun", 5, 1, 0)]);
        let f = facade(&pkg, 0);
        let buf = draw(&f, &footprint(0), &HashMap::new());
        assert!((top_of(&buf) - (ROOF + 3. / 16.)).abs() < 1e-4, "got {}", top_of(&buf));
        let tile = f.cell_min(5, 1).floor().as_ivec2();
        let broken = draw(&f, &footprint(0), &HashMap::from([(tile, 0.5)]));
        assert!(above_roof(&broken).is_empty());
    }

    #[test]
    fn equipment_row_replaces_the_matching_prop_hint_and_unknown_pieces_are_skipped() {
        let mut pkg = equipped("prop_ac", false);
        pkg.equipment_rows = vec![
            super::super::super::studio_package::EquipmentRow { piece_id: "prop_vent".into(), x: 5, y: 1, turn: 0, material: None, instance_id: None },
            super::super::super::studio_package::EquipmentRow { piece_id: "no_such_piece".into(), x: 0, y: 0, turn: 0, material: None, instance_id: None },
        ];
        let kits = equipment_kits::EquipmentKitBook::load_default();
        assert_eq!(pkg.resolve_equipment(&kits), (1, 1));
        assert_eq!(pkg.props().count(), 0, "the placed row wins even when the prior hint differs");
        let buf = draw(&facade(&pkg, 0), &footprint(0), &HashMap::new());
        // Still one vent silhouette (starter look), not two.
        let vent_top = ROOF + 1.1 / 16.;
        assert!((top_of(&buf) - vent_top).abs() < 1e-4, "got {}", top_of(&buf));
    }

    #[test]
    fn finished_piece_samples_its_atlas_slot_tiled_every_four_metres() {
        // Flare stack: 45 m weathered steel, no trim boxes. A slot spanning UV 0.5..1.0.
        let pkg = with_equipment(&[("flare_stack", 0, 0, 0)]);
        let slot = [Vec2::new(0.5, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.5), Vec2::new(0.5, 0.5)];
        let finishes = BTreeMap::from([("weathered_steel_01".to_owned(), slot)]);
        let mut f = facade(&pkg, 1);
        f.finishes = &finishes;
        let buf = draw(&f, &footprint(1), &HashMap::new());
        // Walls of the untextured test package keep UV (0,0); every piece vertex lies in the slot.
        let piece: Vec<_> = buf.uvs.iter().filter(|uv| **uv != [0.0, 0.0]).collect();
        assert!(!piece.is_empty());
        assert!(piece.iter().all(|uv| (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[0]) && (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[1])),
            "every vertex stays in the slot");
        // One quad per face: the shader repeats the finish, 11.25 times up a 45 m side.
        let plain = draw(&facade(&pkg, 1), &footprint(1), &HashMap::new());
        assert_eq!(buf.positions.len(), plain.positions.len());
        let repeats = buf.tiles.iter().map(|t| t[1]).fold(0f32, f32::max);
        assert!(repeats > 10. && repeats <= 45. / FINISH_TILE_M + 1e-3, "{repeats}");
        // The far volume wears the same finish.
        let mut far = MeshBuf::default();
        f.draw_piece(&mut far, &pkg.equipment[0], &BayGrid::new(f.package), 1., true);
        assert!(!far.tiles.is_empty() && far.tiles.iter().all(|t| t[0] >= 0.));
        assert!((top_of(&buf) - top_of(&plain)).abs() < 1e-4, "same silhouette height");
        // Without the slot the piece falls back to the flat look.
        assert!(plain.uvs.iter().all(|uv| uv == &[0.0, 0.0]));
    }

    #[test]
    fn finish_round_trip_row_material_reaches_box_finish_and_samples_its_slot() {
        // Studio -> package `material` (test_study_equipment.py) -> engine: the row's override is
        // the body finish `box_finish` resolves, and the facade samples that finish's atlas slot.
        let mut pkg = with_equipment(&[("flare_stack", 0, 0, 0)]);
        pkg.equipment_rows[0].material = Some("paint_oxide_red_01".into());
        pkg.resolve_equipment(&equipment_kits::EquipmentKitBook::load_default());
        assert_eq!(pkg.equipment[0].material.as_deref(), Some("paint_oxide_red_01"));
        // Only the override finish is packed; the kit body (weathered_steel_01) has no slot here.
        let slot = [Vec2::new(0.5, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.5), Vec2::new(0.5, 0.5)];
        let finishes = BTreeMap::from([("paint_oxide_red_01".to_owned(), slot)]);
        let mut f = facade(&pkg, 0);
        f.finishes = &finishes;
        let buf = draw(&f, &footprint(0), &HashMap::new());
        let textured: Vec<_> = buf.uvs.iter().filter(|uv| **uv != [0.0, 0.0]).collect();
        assert!(!textured.is_empty());
        assert!(textured.iter().all(|uv| (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[0]) && (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[1])),
            "the override finish fills the piece's vertices");
    }

    #[test]
    fn finished_kit_piece_tiles_its_slot_at_every_turn() {
        let pkg = with_equipment(&[("flare_stack", 0, 0, 0)]);
        let slot = [Vec2::new(0.5, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.5), Vec2::new(0.5, 0.5)];
        let finishes = BTreeMap::from([("weathered_steel_01".to_owned(), slot)]);
        for turns in 0..4u8 {
            let mut f = facade(&pkg, turns);
            f.finishes = &finishes;
            let buf = draw(&f, &footprint(turns), &HashMap::new());
            let plain = draw(&facade(&pkg, turns), &footprint(turns), &HashMap::new());
            let piece: Vec<_> = buf.uvs.iter().filter(|uv| **uv != [0.0, 0.0]).collect();
            assert!(!piece.is_empty(), "turn {turns}: finish sampled");
            assert!(piece.iter().all(|uv| (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[0]) && (0.5 - 1e-5..=1.0 + 1e-5).contains(&uv[1])),
                "turn {turns}: every vertex stays in the slot");
            assert!((top_of(&buf) - top_of(&plain)).abs() < 1e-4, "turn {turns}: same silhouette height");
        }
    }

    #[test]
    fn finish_without_a_packed_slot_falls_back_to_the_damage_class_colour() {
        // cdu_column names insulation_cladding_01, but no finish is packed (a finish with no albedo
        // loads as `None`), so the body draws the flat damage-class colour and trim stays dark.
        let pkg = with_equipment(&[("cdu_column", 0, 0, 0)]);
        let buf = draw(&facade(&pkg, 0), &footprint(0), &HashMap::new());
        assert!(buf.uvs.iter().all(|uv| *uv == [0.0, 0.0]), "flat look: no textured UVs");
        let body = kit_rgb(Damage::PressureVessel);
        assert!(buf.colors.iter().any(|c| c[..3] == body), "body wears the pressure-vessel colour");
        assert!(buf.colors.iter().any(|c| c[..3] == PROP_DARK_RGB), "trim stays dark");
    }

    #[test]
    fn local_wall_finish_stays_on_one_rotated_mirrored_face_and_drops_on_damage() {
        use super::super::super::studio_package::parse_wall_sections;

        let mut pkg = equipped("", false);
        let original = equipped("", false);
        pkg.wall_sections = parse_wall_sections(
            &serde_json::json!({"wall_sections":[
                {"x":5,"y":1,"storey":1,"face":0,"style":"Blank","material":"paint_oxide_red_01"}
            ]}),
            &pkg.cells,
        ).unwrap();
        let slot = [Vec2::splat(0.5), Vec2::new(0.75, 0.5), Vec2::splat(0.75), Vec2::new(0.5, 0.75)];
        let finishes = BTreeMap::from([("paint_oxide_red_01".to_owned(), slot)]);
        for mirror in [false, true] {
            for turns in 0..4 {
                let mut f = facade(&pkg, turns);
                f.mirror = mirror;
                f.finishes = &finishes;
                let tiles = footprint(turns);
                let full = draw(&f, &tiles, &HashMap::new());
                let baseline = draw(&facade(&original, turns), &tiles, &HashMap::new());
                assert_eq!(baseline.positions.len() - full.positions.len(), 12);
                let outward = (f.point(6., 1.5) - f.point(5.5, 1.5)).normalize();
                let expected = p3(outward.x, outward.y, 0.).to_array();
                let uses_slot = |uv: &[f32; 2]| uv[0] >= 0.5 && uv[1] >= 0.5;
                let textured: Vec<_> = full.uvs.iter().zip(&full.normals).filter(|(uv, _)| uses_slot(uv)).collect();
                assert_eq!(textured.len(), 4);
                assert!(textured.iter().all(|(_, normal)| **normal == expected));
                let tile = f.cell_min(5, 1).floor().as_ivec2();
                let damaged = draw(&f, &tiles, &HashMap::from([(tile, 0.5)]));
                assert!(!damaged.uvs.iter().any(uses_slot));
            }
        }
    }

    #[test]
    fn wall_sign_draws_its_slot_on_the_exact_face_at_every_turn_and_mirror_and_drops_on_damage() {
        use super::super::super::studio_package::parse_wall_sections;

        let mut pkg = equipped("", false);
        pkg.wall_sections = parse_wall_sections(
            &serde_json::json!({"wall_sections":[
                {"x":5,"y":1,"storey":1,"face":0,"style":"Blank","sign_ref":"sign_cafe_01"}
            ]}),
            &pkg.cells,
        ).unwrap();
        let slot = [Vec2::splat(0.5), Vec2::new(0.75, 0.5), Vec2::splat(0.75), Vec2::new(0.5, 0.75)];
        let signs = BTreeMap::from([("sign_cafe_01".to_owned(), slot)]);
        let floor_h = 1. + 3. / 16.;
        let top_h = 1. + 2. * 3. / 16.;
        for mirror in [false, true] {
            for turns in 0..4 {
                let mut f = facade(&pkg, turns);
                f.mirror = mirror;
                f.signs = &signs;
                let tiles = footprint(turns);
                let full = draw(&f, &tiles, &HashMap::new());
                let outward = (f.point(6., 1.5) - f.point(5.5, 1.5)).normalize();
                let expected = p3(outward.x, outward.y, 0.).to_array();
                let uses_slot = |uv: &[f32; 2]| uv[0] >= 0.5 && uv[1] >= 0.5;
                let sign: Vec<_> = full
                    .positions
                    .iter()
                    .zip(&full.uvs)
                    .zip(&full.normals)
                    .filter(|((_, uv), _)| uses_slot(uv))
                    .collect();
                assert_eq!(sign.len(), 4, "turn {turns} mirror {mirror}: one sign quad");
                assert!(sign.iter().all(|((_, _), n)| **n == expected), "turn {turns} mirror {mirror}: sign on the exposed face");
                // The sign hangs near the top of the storey, above the openings.
                assert!(sign.iter().all(|((p, _), _)| p[1] > floor_h && p[1] < top_h), "turn {turns} mirror {mirror}: sign near the storey top");
                // Damage on the owning tile hides the shell, so the sign never survives a broken bay.
                let tile = f.cell_min(5, 1).floor().as_ivec2();
                let damaged = draw(&f, &tiles, &HashMap::from([(tile, 0.5)]));
                assert!(!damaged.uvs.iter().any(uses_slot), "turn {turns} mirror {mirror}: damage hides the sign");
            }
        }
        // A `sign_ref` with no packed slot draws nothing and stays out of the mesh (it is counted
        // as unsupported by the package report, never silently dropped there).
        let mut f = facade(&pkg, 0);
        f.signs = &NO_SIGNS;
        let buf = draw(&f, &footprint(0), &HashMap::new());
        assert!(buf.uvs.iter().all(|uv| *uv == [0.0, 0.0]), "unsupported sign does not draw");
    }

    #[test]
    fn wall_style_override_draws_glazing_on_the_exact_face_at_every_turn_and_mirror() {
        use super::super::super::studio_package::parse_wall_sections;
        let trim: [f32; 3] = [0.12, 0.12, 0.11];
        let mut pkg = equipped("", false);
        pkg.wall_sections = parse_wall_sections(
            &serde_json::json!({"wall_sections": [
                {"x": 5, "y": 1, "storey": 1, "face": 0, "style": "Single"}
            ]}),
            &pkg.cells,
        ).unwrap();
        for mirror in [false, true] {
            for turns in 0..4u8 {
                let mut f = facade(&pkg, turns);
                f.mirror = mirror;
                let tiles = footprint(turns);
                let buf = draw(&f, &tiles, &HashMap::new());
                let outward = (f.point(6., 1.5) - f.point(5.5, 1.5)).normalize();
                let expected = p3(outward.x, outward.y, 0.).to_array();
                // "Single" draws exactly one trim quad, and it lies on the overridden exposed face.
                let styled: Vec<_> = buf.colors.iter().zip(&buf.normals).filter(|(c, _)| c[..3] == trim).collect();
                assert_eq!(styled.len(), 4, "turn {turns} mirror {mirror}: one Single trim quad");
                assert!(styled.iter().all(|(_, n)| **n == expected), "turn {turns} mirror {mirror}: trim on the overridden face");
                // Damage on the owning tile hides the shell, so the style never survives a broken bay.
                let tile = f.cell_min(5, 1).floor().as_ivec2();
                let damaged = draw(&f, &tiles, &HashMap::from([(tile, 0.5)]));
                assert!(!damaged.colors.iter().any(|c| c[..3] == trim), "turn {turns} mirror {mirror}: damage hides the style");
            }
        }
    }

    #[test]
    fn inherited_wall_section_draws_identically_to_an_absent_row() {
        use super::super::super::studio_package::parse_wall_sections;
        let mut overridden = equipped("", false);
        overridden.wall_sections = parse_wall_sections(
            &serde_json::json!({"wall_sections": [
                {"x": 5, "y": 1, "storey": 1, "face": 0}
            ]}),
            &overridden.cells,
        ).unwrap();
        let plain = equipped("", false);
        for turns in 0..4u8 {
            let buf = draw(&facade(&overridden, turns), &footprint(turns), &HashMap::new());
            let base = draw(&facade(&plain, turns), &footprint(turns), &HashMap::new());
            assert_eq!(buf.positions, base.positions, "turn {turns}: inherited style and absent material draw like no row");
        }
    }

    #[test]
    fn starter_kit_uses_the_selected_finish() {
        let mut pkg = with_equipment(&[("prop_vent", 5, 1, 0)]);
        pkg.equipment[0].material = Some("paint_oxide_red_01".into());
        let slot = [Vec2::splat(0.5), Vec2::new(0.75, 0.5), Vec2::splat(0.75), Vec2::new(0.5, 0.75)];
        let finishes = BTreeMap::from([("paint_oxide_red_01".to_owned(), slot)]);
        let mut f = facade(&pkg, 1);
        f.finishes = &finishes;
        let mut buf = MeshBuf::default();
        f.draw_piece(&mut buf, &pkg.equipment[0], &BayGrid::new(f.package), 1., false);
        assert!(buf.uvs.iter().any(|uv| uv[0] >= 0.5 && uv[1] >= 0.5));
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
        facade(&pkg, 0).draw(&mut buf, &footprint(0), &HashMap::new(), |_| false, 1., 0., PowerLightState::Powered, SiteConstructionPhase::UnderConstruction, false, None);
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

    // ---- D1 Damage under the PK-0 origin rule ----

    /// Positions the tank adds over the bare package for the same tiles and damage.
    fn tank_extra(pkg: &StudioPackage, bare: &StudioPackage, turns: u8, finishes: &BTreeMap<String, [Vec2; 4]>, tiles: &HashSet<IVec2>, damage: &HashMap<IVec2, f32>) -> usize {
        let mut f = facade(pkg, turns);
        f.finishes = finishes;
        let with = draw(&f, tiles, damage).positions.len();
        let without = draw(&facade(bare, turns), tiles, damage).positions.len();
        with - without
    }

    #[test]
    fn damage_follows_the_origin_rule_intact_partial_origin_distal_and_repaired() {
        // Bullet tank (1x3) turned once = 3x1 bays from (2, 0): bays 2..3 in tile 0, bay 4 in
        // tile 1. The origin (corner) bay is (2, 0).
        let pkg = with_equipment(&[("bullet_tank", 2, 0, 1)]);
        assert_eq!(pkg.equipment.len(), 1, "the shared placement check accepts it");
        let bare = with_equipment(&[]);
        let finished = BTreeMap::from([("paint_white_vessel_01".to_owned(), [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y])]);
        for turns in 0..4u8 {
            let f = facade(&pkg, turns);
            let origin = f.cell_min(2, 0).floor().as_ivec2();
            let distal = f.cell_min(4, 0).floor().as_ivec2();
            assert_ne!(origin, distal, "turn {turns}: the tank crosses a tile boundary");
            let tiles = footprint(turns);
            let intact = tank_extra(&pkg, &bare, turns, &NO_FINISHES, &tiles, &HashMap::new());
            assert!(intact > 0, "turn {turns}: intact tank draws");
            // Partial damage on the origin tile hides the piece.
            let partial = HashMap::from([(origin, 0.5)]);
            assert_eq!(tank_extra(&pkg, &bare, turns, &NO_FINISHES, &tiles, &partial), 0, "turn {turns}: partial origin");
            // Origin destroyed (tile gone) hides it.
            let mut gone = tiles.clone();
            gone.remove(&origin);
            assert_eq!(tank_extra(&pkg, &bare, turns, &NO_FINISHES, &gone, &HashMap::new()), 0, "turn {turns}: origin gone");
            // Distal tile destroyed: the adopted origin rule keeps the whole piece (no staged look).
            let distal_hit = HashMap::from([(distal, 0.0)]);
            assert_eq!(tank_extra(&pkg, &bare, turns, &NO_FINISHES, &tiles, &distal_hit), intact, "turn {turns}: distal");
            // Repaired: back to full health draws exactly the intact mesh.
            let repaired = HashMap::from([(origin, 1.0)]);
            assert_eq!(tank_extra(&pkg, &bare, turns, &NO_FINISHES, &tiles, &repaired), intact, "turn {turns}: repaired");
            // Finish (and turn = camera view) never change whether the piece shows: visibility
            // reads only owned tiles and their health. Draw takes `&self` and writes only the
            // mesh buffer, so presentation inputs cannot raise a gameplay incident.
            assert!(tank_extra(&pkg, &bare, turns, &finished, &tiles, &HashMap::new()) > 0);
            assert_eq!(tank_extra(&pkg, &bare, turns, &finished, &tiles, &partial), 0);
            assert_eq!(
                draw(&f, &tiles, &partial).positions,
                draw(&f, &tiles, &partial).positions,
                "deterministic for the same inputs"
            );
        }
    }

    fn glb_floors(pkg: &StudioPackage) -> BayGrid {
        let mut floors = BayGrid::new(pkg);
        for bay in &pkg.cells {
            floors.set(bay.x, bay.y, bay.floors);
        }
        floors
    }

    #[test]
    fn starter_piece_with_resolved_module_spawns_a_glb_at_its_bay() {
        let pkg = with_equipment(&[("prop_vent", 5, 1, 0)]);
        assert_eq!(pkg.equipment[0].piece.module_id.as_deref(), Some("prop_vent"));
        let props = BTreeMap::from([(
            "prop_vent".to_owned(),
            PropModule { module_id: "prop_vent".into(), rgb: None },
        )]);
        let floors = glb_floors(&pkg);
        for turns in 0..4u8 {
            let f = with_props(&pkg, &props, turns);
            let spawns = f.equipment_glb_spawns(&footprint(turns), &HashMap::new(), &floors);
            assert_eq!(spawns.len(), 1, "turn {turns}");
            assert_eq!(spawns[0].module_id, "prop_vent");
            // Bay centre maps through the facade's `point` and stands on the 2-floor roof.
            let center = f.point(5.5, 1.5);
            assert_eq!(spawns[0].translation, Vec3::new(center.x, ROOF, -center.y));
        }
    }

    #[test]
    fn piece_without_a_module_keeps_its_primitive() {
        let pkg = with_equipment(&[("cdu_column", 0, 0, 0)]);
        assert!(pkg.equipment[0].piece.module_id.is_none());
        let f = facade(&pkg, 0);
        let floors = glb_floors(&pkg);
        assert!(f.equipment_glb_spawns(&footprint(0), &HashMap::new(), &floors).is_empty());
        // The primitive recipe still draws.
        let mut buf = MeshBuf::default();
        f.draw_piece(&mut buf, &pkg.equipment[0], &floors, 1., false);
        assert!(!buf.positions.is_empty());
    }

    #[test]
    fn glb_piece_rotation_follows_site_and_piece_turns() {
        let pkg = with_equipment(&[("prop_transformer", 5, 1, 1)]);
        let props = BTreeMap::from([(
            "prop_transformer".to_owned(),
            PropModule { module_id: "prop_transformer".into(), rgb: None },
        )]);
        let floors = glb_floors(&pkg);
        for turns in 0..4u8 {
            let f = with_props(&pkg, &props, turns);
            let spawns = f.equipment_glb_spawns(&footprint(turns), &HashMap::new(), &floors);
            assert_eq!(spawns.len(), 1, "turn {turns}");
            let expected = ((turns + 1) % 4) as f32 * std::f32::consts::FRAC_PI_2;
            assert!((spawns[0].yaw - expected).abs() < 1e-5, "turn {turns}");
        }
    }

    #[test]
    fn glb_piece_drops_when_its_origin_tile_breaks() {
        let pkg = with_equipment(&[("prop_tank", 5, 1, 0)]);
        let props = BTreeMap::from([(
            "prop_tank".to_owned(),
            PropModule { module_id: "prop_tank".into(), rgb: None },
        )]);
        let f = with_props(&pkg, &props, 0);
        let floors = glb_floors(&pkg);
        let tiles = footprint(0);
        assert_eq!(f.equipment_glb_spawns(&tiles, &HashMap::new(), &floors).len(), 1);
        let origin = f.cell_min(5, 1).floor().as_ivec2();
        for frac in [0.5f32, 0.0] {
            let damage = HashMap::from([(origin, frac)]);
            assert!(f.equipment_glb_spawns(&tiles, &damage, &floors).is_empty(), "frac {frac}");
        }
        let mut gone = tiles.clone();
        gone.remove(&origin);
        assert!(f.equipment_glb_spawns(&gone, &HashMap::new(), &floors).is_empty());
    }

    #[test]
    fn glb_backed_piece_draws_a_primitive_only_when_its_scene_is_missing() {
        let pkg = with_equipment(&[("prop_vent", 5, 1, 0)]);
        let props = BTreeMap::from([(
            "prop_vent".to_owned(),
            PropModule { module_id: "prop_vent".into(), rgb: None },
        )]);
        let floors = glb_floors(&pkg);
        // A resolved module whose GLB scene is missing keeps its primitive (the proxy stays).
        let mut missing = MeshBuf::default();
        with_props(&pkg, &props, 0).draw_piece(&mut missing, &pkg.equipment[0], &floors, 1., false);
        assert!(!missing.positions.is_empty(), "missing scene keeps the proxy visible");
        // With a live scene the primitive is suppressed so the spawned scene takes over instead.
        let registry = crate::construction::procedural::load_procedural_module_registry();
        let mut catalog = ProceduralModuleSceneCatalog::default();
        for entry in registry.entries.iter().filter(|e| e.visible_in_stylepack()) {
            catalog.scenes.insert(entry.job_id.clone(), Handle::<bevy::world_serialization::WorldAsset>::default());
        }
        let mut glb = MeshBuf::default();
        with_props(&pkg, &props, 0)
            .with_glb(&catalog, &registry)
            .draw_piece(&mut glb, &pkg.equipment[0], &floors, 1., false);
        assert!(glb.positions.is_empty(), "available scene replaces the proxy");
        // An unresolved piece (no module id in the book) always keeps its primitive.
        let mut primitive = MeshBuf::default();
        facade(&pkg, 0).draw_piece(&mut primitive, &pkg.equipment[0], &floors, 1., false);
        assert!(!primitive.positions.is_empty(), "unresolved piece keeps its primitive");
    }

    #[test]
    fn equipment_glb_transform_scales_by_units_per_metre() {
        let spawn = StudioEquipmentGlbSpawn {
            module_id: "prop_vent".into(),
            instance_id: Some("i-1".into()),
            translation: Vec3::new(11.5, 1.0, -20.5),
            yaw: std::f32::consts::FRAC_PI_2,
        };
        let upm = 1.0 / 16.0;
        let t = equipment_glb_transform(&spawn, upm);
        // The `Vec3::splat(upm)` units-per-metre scale is asserted on every axis.
        assert_eq!(t.scale, Vec3::splat(upm));
        assert_eq!(t.scale.x, upm);
        assert_eq!(t.scale.y, upm);
        assert_eq!(t.scale.z, upm);
        assert_eq!(t.translation, spawn.translation);
        let (axis, angle) = t.rotation.to_axis_angle();
        assert!(axis.dot(Vec3::Y) > 0.999, "yaw is about +Y");
        assert!((angle - spawn.yaw).abs() < 1e-5);
        // A different display scale changes only the scale, never translation or yaw.
        let big = equipment_glb_transform(&spawn, upm * 2.0);
        assert_eq!(big.scale, Vec3::splat(upm * 2.0));
        assert_eq!(big.translation, spawn.translation);
        let (_, big_angle) = big.rotation.to_axis_angle();
        assert!((big_angle - spawn.yaw).abs() < 1e-5);
    }

    #[test]
    fn reload_key_change_drains_the_previous_glb_instance_once() {
        let mut state = StudioEquipmentGlbState::default();
        // First spawn: no cached key -> respawn with nothing to drain.
        assert!(state.take_on_key_change(1).unwrap().is_empty());
        state.entities.push(Entity::from_bits(7));
        // Unchanged key (no reload): the cached single instance is kept, no respawn.
        assert!(state.take_on_key_change(1).is_none());
        assert_eq!(state.entities, vec![Entity::from_bits(7)]);
        // Reload (key change): the previous instance is drained before the new set spawns, so the
        // scene never stacks a second instance.
        let drained = state.take_on_key_change(2).unwrap();
        assert_eq!(drained, vec![Entity::from_bits(7)]);
        assert!(state.entities.is_empty());
        // A second unchanged key after the reload is again a no-op.
        assert!(state.take_on_key_change(2).is_none());
    }

    #[test]
    fn wall_sign_draws_identically_at_near_and_far_zoom() {
        use super::super::super::studio_package::parse_wall_sections;
        let mut pkg = equipped("", false);
        pkg.wall_sections = parse_wall_sections(
            &serde_json::json!({"wall_sections":[
                {"x":5,"y":1,"storey":1,"face":0,"style":"Blank","sign_ref":"sign_cafe_01"}
            ]}),
            &pkg.cells,
        ).unwrap();
        let slot = [Vec2::splat(0.5), Vec2::new(0.75, 0.5), Vec2::splat(0.75), Vec2::new(0.5, 0.75)];
        let signs = BTreeMap::from([("sign_cafe_01".to_owned(), slot)]);
        for mirror in [false, true] {
            let mut f = facade(&pkg, 0);
            f.mirror = mirror;
            f.signs = &signs;
            let tiles = footprint(0);
            let mut near = MeshBuf::default();
            f.draw(&mut near, &tiles, &HashMap::new(), |_| false, 1., 0., PowerLightState::Powered, SiteConstructionPhase::Operational, false, None);
            let mut far = MeshBuf::default();
            f.draw(&mut far, &tiles, &HashMap::new(), |_| false, 1., 0., PowerLightState::Powered, SiteConstructionPhase::Operational, true, None);
            let uses_slot = |uv: &[f32; 2]| uv[0] >= 0.5 && uv[1] >= 0.5;
            // The sign is a decal that never degrades with zoom detail: one quad at both zooms.
            assert_eq!(near.uvs.iter().filter(|uv| uses_slot(uv)).count(), 4, "mirror {mirror}: near sign quad");
            assert_eq!(far.uvs.iter().filter(|uv| uses_slot(uv)).count(), 4, "mirror {mirror}: far sign quad");
            // This package has no equipment or connectors, so the coarse-only geometry is absent
            // and the sign (and shell) is bit-identical between near and far.
            assert_eq!(near.positions, far.positions, "mirror {mirror}: sign position stable");
            assert_eq!(near.uvs, far.uvs, "mirror {mirror}: sign UV stable");
        }
    }

    #[test]
    fn mirrored_wall_sign_keeps_its_text_legible() {
        // Distinct left/right atlas columns so a mirror flip is observable.
        let slot = [Vec2::new(0.5, 0.5), Vec2::new(0.75, 0.5), Vec2::new(0.75, 0.75), Vec2::new(0.5, 0.75)];
        // Unmirrored facades map the sign's atlas slot corners straight through.
        assert_eq!(sign_slot_uvs(&slot, false), slot);
        // A mirrored facade flips the atlas `s` axis so the text still reads left-to-right from
        // the outside instead of appearing backwards.
        assert_eq!(sign_slot_uvs(&slot, true), [slot[1], slot[0], slot[3], slot[2]]);
        // The flip is a pure permutation of the four corners: nothing is dropped or duplicated.
        let flipped = sign_slot_uvs(&slot, true);
        for corner in &slot {
            assert!(flipped.contains(corner));
        }
    }

    fn look(id: &str, health: u16, isolated: bool, marks: Vec<crate::construction::studio_equipment_state::EquipmentHitMark>) -> crate::construction::studio_equipment_state::StudioEquipmentPieceFrame {
        crate::construction::studio_equipment_state::StudioEquipmentPieceFrame {
            instance_id: id.into(),
            health,
            isolated,
            marks,
            components: Default::default(),
            stopped_by: None,
            lost_ports: Vec::new(),
            blocks_bay: false,
        }
    }

    fn hit(x_m: f32, y_m: f32, radius_m: f32, strength: u16) -> crate::construction::studio_equipment_state::EquipmentHitMark {
        crate::construction::studio_equipment_state::EquipmentHitMark {
            x_m,
            y_m,
            radius_m,
            strength,
            blast: 1,
            component: String::new(),
        }
    }

    fn drawn_tank(marks: Vec<crate::construction::studio_equipment_state::EquipmentHitMark>, health: u16, isolated: bool) -> MeshBuf {
        let mut pkg = with_equipment(&[("crude_tank_floating", 1, 1, 0)]);
        pkg.equipment[0].instance_id = Some("tank".into());
        let looks = [look("tank", health, isolated, marks)];
        let f = facade(&pkg, 0).with_looks(&looks, true);
        let mut buf = MeshBuf::default();
        f.draw_piece(&mut buf, &pkg.equipment[0], &BayGrid::new(f.package), 1., false);
        buf
    }

    fn east_share(buf: &MeshBuf) -> f32 {
        let xs: Vec<f32> = buf.positions.iter().map(|p| p[0]).collect();
        let mid = (xs.iter().copied().fold(f32::INFINITY, f32::min) + xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)) * 0.5;
        xs.iter().filter(|x| **x > mid).count() as f32 / xs.len().max(1) as f32
    }

    #[test]
    fn an_east_hit_removes_more_on_the_east_and_a_harder_hit_removes_more() {
        let voxel_whole = drawn_tank(vec![hit(-20.0, -20.0, 0.1, 100)], 800, false);
        let light = drawn_tank(vec![hit(10.4, 6.0, 1.4, 200)], 800, false);
        let hard = drawn_tank(vec![hit(10.4, 6.0, 1.4, 900)], 800, false);
        let elsewhere = drawn_tank(vec![hit(1.6, 6.0, 1.4, 900)], 800, false);
        assert!(light.positions.len() < voxel_whole.positions.len(), "a hit removes material");
        assert!(hard.positions.len() < light.positions.len(), "a harder hit removes more");
        assert!(east_share(&hard) < east_share(&voxel_whole), "the east hit takes the east side");
        assert_ne!(hard.positions, elsewhere.positions, "two hits at the same health look different");
        let again = drawn_tank(vec![hit(10.4, 6.0, 1.4, 900)], 800, false);
        assert_eq!(hard.positions, again.positions);
    }

    #[test]
    fn a_second_hit_adds_to_the_first_and_repair_restores_the_piece() {
        let one = drawn_tank(vec![hit(10.4, 6.0, 1.2, 700)], 700, false);
        let two = drawn_tank(vec![hit(10.4, 6.0, 1.2, 700), hit(1.6, 6.0, 1.2, 700)], 700, false);
        let repaired = drawn_tank(Vec::new(), 1000, false);
        let whole = drawn_tank(Vec::new(), 1000, false);
        assert!(two.positions.len() < one.positions.len());
        assert_eq!(repaired.positions, whole.positions);
    }

    #[test]
    fn isolated_healthy_piece_keeps_its_shape_and_shows_the_shut_off_mark() {
        let whole = drawn_tank(Vec::new(), 1000, false);
        let isolated = drawn_tank(Vec::new(), 1000, true);
        assert!(isolated.positions.len() > whole.positions.len());
        let damaged = drawn_tank(Vec::new(), 200, false);
        assert!(damaged.positions.len() != whole.positions.len(), "damage with no marks still changes the piece");
        let offline = drawn_tank(vec![hit(10.4, 6.0, 1.0, 300)], 200, false);
        let destroyed = drawn_tank(vec![hit(10.4, 6.0, 1.0, 300)], 0, false);
        assert_ne!(offline.colors, destroyed.colors, "offline and destroyed are told apart");
    }

    #[test]
    fn equal_bays_merge_roof_and_wall_runs() {
        let mut pkg = package(Vec::new());
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(4, 9));
        pkg.cells = (0..2)
            .flat_map(|y| {
                (0..2).map(move |x| Bay {
                    x,
                    y,
                    floors: 1,
                    column: x + y * 2,
                    entrance_face: None,
                    door_hint: None,
                    _bay_in_tile: [x, y],
                    prop_hint: None,
                })
            })
            .collect();
        let f = facade(&pkg, 0);
        let (ground, storey, lo) = (f.ground, f.storey, f.lo);
        let tiles = footprint(0);
        let buf = draw(&f, &tiles, &HashMap::new());
        let roof = ground + storey;
        let roofs = buf
            .positions
            .chunks(4)
            .zip(buf.normals.chunks(4))
            .filter(|(quad, normal)| normal.iter().all(|n| n[1] > 0.9) && quad.iter().all(|p| (p[1] - roof).abs() < 1e-4))
            .count();
        assert_eq!(roofs, 1, "four equal bays share one roof");
        let wall_runs = buf
            .positions
            .chunks(4)
            .zip(buf.normals.chunks(4))
            .filter(|(quad, normal)| {
                normal.iter().all(|n| n[1].abs() < 0.1)
                    && quad.iter().all(|p| (p[1] - lo).abs() < 1e-3 || (p[1] - roof).abs() < 1e-3)
                    && {
                        let xs: Vec<f32> = quad.iter().map(|p| p[0]).collect();
                        let zs: Vec<f32> = quad.iter().map(|p| p[2]).collect();
                        let span = (xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                            - xs.iter().copied().fold(f32::INFINITY, f32::min))
                        .max(
                            zs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                                - zs.iter().copied().fold(f32::INFINITY, f32::min),
                        );
                        (span - 0.5).abs() < 1e-3
                    }
            })
            .count();
        assert_eq!(wall_runs, 4, "each side of the 2x2 block is one wall run");

        pkg.cells[3].floors = 2;
        let stepped = draw(&facade(&pkg, 0), &tiles, &HashMap::new());
        let tall = ground + storey * 2.;
        assert!(
            stepped.positions.iter().any(|p| (p[1] - tall).abs() < 1e-4),
            "the taller bay keeps its own roof"
        );
    }

    #[test]
    fn a_section_keeps_the_shared_face_internal() {
        let mut pkg = package(Vec::new());
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(24, 5));
        pkg.cells = (0..4)
            .flat_map(|y| {
                (0..6).map(move |x| Bay {
                    x,
                    y,
                    floors: 1,
                    column: x + y * 6,
                    entrance_face: None,
                    door_hint: None,
                    _bay_in_tile: [x, y],
                    prop_hint: None,
                })
            })
            .collect();
        let f = facade(&pkg, 0);
        let tiles = footprint(0);
        let full = draw(&f, &tiles, &HashMap::new());
        let mut whole = MeshBuf::default();
        f.draw(
            &mut whole,
            &tiles,
            &HashMap::new(),
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            Some(SiteEmit { min: IVec2::new(10, 20), max: IVec2::new(12, 21) }),
        );
        assert_eq!(whole.positions, full.positions, "an emit that covers the footprint matches the unbounded draw");

        let mut left = MeshBuf::default();
        f.draw(
            &mut left,
            &tiles,
            &HashMap::new(),
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            Some(SiteEmit { min: IVec2::new(10, 20), max: IVec2::new(11, 21) }),
        );
        assert!(!left.positions.is_empty());
        let shared_wall = left.positions.chunks(4).zip(left.normals.chunks(4)).any(|(quad, normal)| {
            normal.iter().all(|n| n[0].abs() > 0.9)
                && quad.iter().all(|p| (p[0] - 11.0).abs() < 0.02)
        });
        assert!(!shared_wall, "the neighbour tile still owns the shared face");
    }

    #[test]
    fn repeated_windows_and_boxes_can_leave_the_baked_mesh() {
        let mut pkg = package(Vec::new());
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(24, 5));
        pkg.cells = (0..4)
            .flat_map(|y| {
                (0..6).map(move |x| Bay {
                    x,
                    y,
                    floors: 1,
                    column: x + y * 6,
                    entrance_face: None,
                    door_hint: None,
                    _bay_in_tile: [x, y],
                    prop_hint: None,
                })
            })
            .collect();
        let f = facade(&pkg, 0);
        let tiles = footprint(0);
        let baked = draw(&f, &tiles, &HashMap::new());
        let rows = std::cell::RefCell::new(Vec::new());
        let instanced = f.with_instances(&rows);
        let mut buf = MeshBuf::default();
        instanced.draw(
            &mut buf,
            &tiles,
            &HashMap::new(),
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            None,
        );
        let rows = rows.into_inner();
        assert!(!rows.is_empty(), "windows leave the mesh as instances");
        assert!(buf.positions.len() < baked.positions.len());
        assert!(rows.iter().any(|row| row.origin_kind[3] < 0.5));
    }

    #[test]
    fn a_chunk_draw_writes_only_the_requested_section() {
        let mut pkg = package(Vec::new());
        pkg.masks = std::array::from_fn(|_| image::RgbImage::new(24, 5));
        pkg.cells = (0..4)
            .flat_map(|y| {
                (0..6).map(move |x| Bay {
                    x,
                    y,
                    floors: 1,
                    column: x + y * 6,
                    entrance_face: None,
                    door_hint: None,
                    _bay_in_tile: [x, y],
                    prop_hint: None,
                })
            })
            .collect();
        let mut f = facade(&pkg, 0);
        // Origin on a chunk edge so the 6x4 bays occupy tiles 7 and 8.
        f.origin = Vec2::new(7., 20.);
        let tiles = HashSet::from([IVec2::new(7, 20), IVec2::new(8, 20)]);
        let left = site_chunk(IVec2::new(7, 20));
        let right = site_chunk(IVec2::new(8, 20));
        assert_ne!(left, right);
        let drawn = f.draw_chunks(
            &tiles,
            &HashMap::new(),
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            &[(left, SiteEmit { min: left * SITE_CHUNK_TILES, max: left * SITE_CHUNK_TILES + IVec2::splat(SITE_CHUNK_TILES) })],
            false,
        );
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].0, left);
        assert!(!drawn[0].1.positions.is_empty());
        assert!(drawn[0].1.positions.iter().all(|p| p[0] < 8.02), "the left section stays on tile 7");

        let both = f.draw_chunks(
            &tiles,
            &HashMap::new(),
            |_| false,
            1.,
            0.,
            PowerLightState::Powered,
            SiteConstructionPhase::Operational,
            false,
            &[
                (left, SiteEmit { min: left * SITE_CHUNK_TILES, max: left * SITE_CHUNK_TILES + IVec2::splat(SITE_CHUNK_TILES) }),
                (right, SiteEmit { min: right * SITE_CHUNK_TILES, max: right * SITE_CHUNK_TILES + IVec2::splat(SITE_CHUNK_TILES) }),
            ],
            true,
        );
        assert!(both.iter().all(|(_, buf, _)| !buf.positions.is_empty()));
        let rows: usize = both.iter().map(|(_, _, rows)| rows.len()).sum();
        assert!(rows > 0, "window instances stay with the section that drew them");
    }
}
