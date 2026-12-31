//! PK-5 render-side kit library (PK-0 contract): piece definitions from
//! `assets/configs/buildings/process_kits/*.ron`, read once at startup. Placed rows live in the
//! Studio package (`StudioPackageBook`); this book only says what each `piece_id` looks like.
//! Presentation only: nothing here reaches `BuildingDefinition` or the simulation.
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) const KIT_DIR: &str = "assets/configs/buildings/process_kits";
const BAY_M: f32 = 4.0;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}
fn axis_x() -> Axis {
    Axis::X
}

/// One primitive of a piece's silhouette (kit file `primitive`). Sizes in game metres.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Column {
        d: f32,
        h: f32,
        #[serde(default)]
        platforms: u32,
    },
    Stack {
        d: f32,
        h: f32,
    },
    Drum {
        d: f32,
        l: f32,
        #[serde(default = "axis_x")]
        axis: Axis,
        #[serde(default)]
        lift_m: f32,
    },
    Sphere {
        d: f32,
        #[serde(default)]
        legs_m: f32,
    },
    #[serde(rename = "Box")]
    Block {
        w: f32,
        d: f32,
        h: f32,
    },
    Lattice {
        w: f32,
        d: f32,
        h: f32,
    },
    Dome {
        d: f32,
        h: f32,
    },
    Cone {
        d: f32,
        h: f32,
        #[serde(default)]
        top_d: f32,
    },
    Group(Vec<Part>),
}

/// A primitive placed at its base centre, in kit-local metres from the footprint corner.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Part {
    pub shape: Shape,
    pub offset_m: (f32, f32, f32),
    /// PK-9: this part's own finish (a heater's stack); `None` = the piece body finish.
    #[serde(default)]
    pub material: Option<String>,
    /// Optional presentation only. Travel is along kit-local +Y.
    #[serde(default)]
    pub motion: Option<PartMotion>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) struct PartMotion {
    pub kind: Drive,
    pub travel_m: f32,
    pub lift_m: f32,
    pub rgb: (f32, f32, f32),
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drive {
    Bridge,
    Rope,
    Suspended,
    Belt,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Damage {
    OpenFrame,
    PressureVessel,
    Tank,
    Building,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mount {
    Ground,
    Roof,
    Either,
}

/// One FB-5 outlet on a kit piece. Plan metres from the footprint corner, height above the piece base.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct KitOutlet {
    pub outlet_id: String,
    pub kind: String,
    pub local_m: (f32, f32, f32),
    pub particles_per_s: f32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub piece_id: String,
    pub footprint_bays: (u32, u32),
    pub game_height_m: f32,
    pub primitive: Shape,
    #[serde(default)]
    pub module_id: Option<String>,
    pub damage: Damage,
    pub mount: Mount,
    /// PK-9 body finish (material profile id); `None` = untextured damage-class colour.
    #[serde(default)]
    pub material: Option<String>,
    /// Finish of platforms, legs and frame decks.
    #[serde(default)]
    pub trim_material: Option<String>,
    /// Kit ports (plan position checked at placement by the shared construction check).
    #[serde(default)]
    pub ports: Vec<crate::construction::studio_entrance::EquipmentPortSpec>,
    /// Operating smoke, steam, fans and flames. The game reads these from the placed piece.
    #[serde(default)]
    pub outlets: Vec<KitOutlet>,
}

impl Piece {
    /// Placement view for the shared check
    /// ([`crate::construction::studio_entrance::equipment_row_problems`]).
    pub(crate) fn spec(&self) -> crate::construction::studio_entrance::EquipmentSpec {
        use crate::construction::studio_entrance::EquipmentMount;
        crate::construction::studio_entrance::EquipmentSpec {
            piece_id: self.piece_id.clone(),
            footprint_bays: self.footprint_bays,
            mount: match self.mount {
                Mount::Ground => EquipmentMount::Ground,
                Mount::Roof => EquipmentMount::Roof,
                Mount::Either => EquipmentMount::Either,
            },
            ports: self.ports.clone(),
        }
    }
}

/// Material profile id as the kit and package may name it (folder-safe).
pub(crate) fn valid_finish_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
/// Albedo of a finish (`assets/materials/textures/<id>/albedo.png`).
pub(crate) fn finish_albedo(id: &str) -> Option<std::path::PathBuf> {
    valid_finish_id(id).then(|| Path::new("assets/materials/textures").join(id).join("albedo.png"))
}

#[derive(Deserialize)]
struct KitFile {
    family: String,
    pieces: Vec<Piece>,
}

/// Piece definitions by id. Each family file loads on its own: a file that fails to parse is
/// reported and leaves the other families working.
#[derive(Resource, Default, Debug)]
pub(crate) struct EquipmentKitBook {
    pub pieces: BTreeMap<String, Piece>,
    pub families: Vec<String>,
    pub errors: Vec<String>,
}

impl EquipmentKitBook {
    pub fn load_dir(dir: &Path) -> Self {
        let mut book = Self::default();
        let Ok(entries) = std::fs::read_dir(dir) else {
            book.errors.push(format!("{} not found", dir.display()));
            return book;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ron"))
            .collect();
        files.sort();
        for path in files {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| ron::from_str::<KitFile>(&text).map_err(|e| e.to_string()));
            match parsed {
                Ok(kit) => {
                    for piece in kit.pieces {
                        if valid_piece(&piece) {
                            book.pieces.insert(piece.piece_id.clone(), piece);
                        } else {
                            book.errors.push(format!("{name}: invalid piece {}", piece.piece_id));
                        }
                    }
                    if !book.families.contains(&kit.family) {
                        book.families.push(kit.family);
                    }
                }
                Err(e) => book.errors.push(format!("{name}: {e}")),
            }
        }
        for e in &book.errors {
            warn!(target: "studio_plot", "Equipment kits: {e}");
        }
        book
    }
    pub fn load_default() -> Self {
        Self::load_dir(Path::new(KIT_DIR))
    }
}

fn valid_piece(p: &Piece) -> bool {
    let (w, d) = p.footprint_bays;
    (1..=24).contains(&w) && (1..=24).contains(&d) && p.game_height_m.is_finite() && p.game_height_m > 0.0
        && p.game_height_m <= 120.0 && matches!(p.primitive, Shape::Group(_))
        && p.spec().ports_problem(Some(p.game_height_m)).is_none()
}

/// Rotated footprint in bays for `turn` clockwise quarter turns.
pub(crate) fn footprint(piece: &Piece, turn: u8) -> (u32, u32) {
    let (w, d) = piece.footprint_bays;
    if turn % 2 == 1 { (d, w) } else { (w, d) }
}

/// Kit-local metres to rotated local metres inside the rotated footprint (Studio `rotate_point`).
pub(crate) fn rotate_local(piece: &Piece, x: f32, y: f32, turn: u8) -> (f32, f32) {
    let (mut w, mut d) = (piece.footprint_bays.0 as f32 * BAY_M, piece.footprint_bays.1 as f32 * BAY_M);
    let (mut x, mut y) = (x, y);
    for _ in 0..turn % 4 {
        (x, y) = (d - y, x);
        (w, d) = (d, w);
    }
    let _ = w;
    (x, y)
}

/// One drawn box of a piece: rotated local metres `[x0, y0, x1, y1]`, height span in metres
/// above the piece base, and whether it takes the body colour (else dark trim).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct KitBox {
    pub rect: [f32; 4],
    pub z: [f32; 2],
    pub body: bool,
    /// Index of the top-level part this box came from (its own finish wins over the body).
    pub part: usize,
}

fn centred(cx: f32, cy: f32, hx: f32, hy: f32, z0: f32, z1: f32, body: bool) -> KitBox {
    KitBox { rect: [cx - hx, cy - hy, cx + hx, cy + hy], z: [z0, z1], body, part: 0 }
}

/// Finish of one box: trim boxes wear the trim finish; body boxes wear the part's own finish,
/// else the placed row's override, else the piece body finish.
pub(crate) fn box_finish<'a>(piece: &'a Piece, b: &KitBox, row_override: Option<&'a str>) -> Option<&'a str> {
    if !b.body {
        return piece.trim_material.as_deref();
    }
    let Shape::Group(parts) = &piece.primitive else {
        return row_override.or(piece.material.as_deref());
    };
    parts.get(b.part).and_then(|p| p.material.as_deref()).or(row_override).or(piece.material.as_deref())
}

/// Every finish a piece can draw with (body, trim and part finishes), for atlas slots.
pub(crate) fn piece_finishes(piece: &Piece) -> Vec<&str> {
    let mut out: Vec<&str> = piece.material.iter().chain(piece.trim_material.iter()).map(String::as_str).collect();
    if let Shape::Group(parts) = &piece.primitive {
        out.extend(parts.iter().filter_map(|p| p.material.as_deref()));
    }
    out
}

/// Round section as two crossed boxes (reads as an octagon at game scale).
fn round(out: &mut Vec<KitBox>, cx: f32, cy: f32, r: f32, z0: f32, z1: f32, body: bool) {
    out.push(centred(cx, cy, r, r * 0.76, z0, z1, body));
    out.push(centred(cx, cy, r * 0.76, r, z0, z1, body));
}

fn shape_boxes(out: &mut Vec<KitBox>, shape: &Shape, cx: f32, cy: f32, z: f32, turn: u8) {
    let odd = turn % 2 == 1;
    match *shape {
        Shape::Column { d, h, platforms } => {
            round(out, cx, cy, d / 2.0, z, z + h, true);
            for k in 1..=platforms {
                let at = z + h * k as f32 / (platforms + 1) as f32;
                round(out, cx, cy, d * 0.65, at, at + 0.3, false);
            }
        }
        Shape::Stack { d, h } => {
            round(out, cx, cy, d / 2.0, z, z + h * 0.96, true);
            round(out, cx, cy, d * 0.55, z + h * 0.96, z + h, false);
        }
        Shape::Cone { d, h, top_d } => {
            let top = if top_d > 0.0 { top_d } else { d * 0.15 };
            for k in 0..4 {
                let t = (k as f32 + 0.5) / 4.0;
                round(out, cx, cy, (d + (top - d) * t) / 2.0, z + h * k as f32 / 4.0, z + h * (k + 1) as f32 / 4.0, true);
            }
        }
        Shape::Dome { d, h } => {
            for k in 0..3 {
                let a = std::f32::consts::FRAC_PI_2 * (k as f32 + 0.5) / 3.0;
                round(out, cx, cy, d / 2.0 * a.cos(), z + h * k as f32 / 3.0, z + h * (k + 1) as f32 / 3.0, true);
            }
        }
        Shape::Sphere { d, legs_m } => {
            let r = d / 2.0;
            for k in 0..5 {
                let (s0, s1) = (-1.0 + 2.0 * k as f32 / 5.0, -1.0 + 2.0 * (k + 1) as f32 / 5.0);
                let mid = (s0 + s1) / 2.0;
                let rr = r * (1.0 - mid * mid).max(0.04).sqrt();
                round(out, cx, cy, rr, z + legs_m + r + r * s0, z + legs_m + r + r * s1, true);
            }
            if legs_m > 0.0 {
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    out.push(centred(cx + sx * r * 0.6, cy + sy * r * 0.6, 0.15, 0.15, z, z + legs_m + r, false));
                }
            }
        }
        Shape::Drum { d, l, axis, lift_m } => {
            let along_x = (axis == Axis::X) != odd;
            let (r, half) = (d / 2.0, l / 2.0);
            let (z0, z1) = (z + lift_m, z + lift_m + d);
            let (hx, hy) = if along_x { (half, r) } else { (r, half) };
            let (nx, ny) = if along_x { (half, r * 0.76) } else { (r * 0.76, half) };
            out.push(centred(cx, cy, nx, ny, z0, z1, true));
            out.push(centred(cx, cy, hx, hy, z0 + d * 0.12, z1 - d * 0.12, true));
            if lift_m > 0.0 {
                for u in [-0.3, 0.3] {
                    let (ox, oy) = if along_x { (u * l, 0.0) } else { (0.0, u * l) };
                    out.push(centred(cx + ox, cy + oy, 0.3, 0.3, z, z0 + r, false));
                }
            }
        }
        Shape::Block { w, d, h } => {
            let (w, d) = if odd { (d, w) } else { (w, d) };
            out.push(centred(cx, cy, w / 2.0, d / 2.0, z, z + h, true));
        }
        Shape::Lattice { w, d, h } => {
            let (w, d) = if odd { (d, w) } else { (w, d) };
            let (hx, hy, t) = (w / 2.0, d / 2.0, 0.2);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                out.push(centred(cx + sx * (hx - t), cy + sy * (hy - t), t, t, z, z + h, true));
            }
            let mut level = 0.0;
            while level < h {
                let at = z + level.min(h - 0.3);
                out.push(centred(cx, cy - hy + t, hx, t, at, at + 0.3, false));
                out.push(centred(cx, cy + hy - t, hx, t, at, at + 0.3, false));
                out.push(centred(cx - hx + t, cy, t, hy, at, at + 0.3, false));
                out.push(centred(cx + hx - t, cy, t, hy, at, at + 0.3, false));
                level += 6.0;
            }
            // Top deck so the frame reads as a structure from above.
            out.push(centred(cx, cy, hx, hy, z + h - 0.3, z + h, false));
        }
        Shape::Group(ref parts) => {
            for part in parts {
                shape_boxes(out, &part.shape, cx + part.offset_m.0, cy + part.offset_m.1, z + part.offset_m.2, turn);
            }
        }
    }
}

/// Every box of a placed piece in rotated local metres (origin = rotated footprint corner).
pub(crate) fn piece_boxes(piece: &Piece, turn: u8) -> Vec<KitBox> {
    let mut out = Vec::new();
    let Shape::Group(parts) = &piece.primitive else {
        return out;
    };
    for (i, part) in parts.iter().enumerate() {
        let (x, y) = rotate_local(piece, part.offset_m.0, part.offset_m.1, turn);
        let start = out.len();
        shape_boxes(&mut out, &part.shape, x, y, part.offset_m.2, turn);
        for b in &mut out[start..] {
            b.part = i;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> EquipmentKitBook {
        EquipmentKitBook::load_default()
    }

    #[test]
    fn shipped_kit_files_load_without_errors() {
        let book = shipped();
        assert!(book.errors.is_empty(), "{:?}", book.errors);
        assert!(book.families.len() >= 9);
        for id in ["cdu_column", "fired_heater", "flare_stack", "prop_vent", "cooling_tower_hyperbolic", "porch"] {
            assert!(book.pieces.contains_key(id), "{id}");
        }
        let heater = &book.pieces["fired_heater"];
        assert!(heater.outlets.iter().any(|o| o.kind == "flare"), "fired heater burns");
        assert!(heater.outlets.iter().any(|o| o.kind == "stack_smoke"));
        assert!(book.pieces["flare_stack"].outlets.iter().any(|o| o.kind == "flare"));
        assert_eq!(
            book.pieces["cooling_cells"].outlets.iter().filter(|o| o.outlet_id.starts_with("fan")).count(),
            4
        );
        assert!(book.pieces["kiln_line"].outlets.iter().any(|o| o.kind == "flare"));
        assert!(book.pieces["blast_furnace_large"].outlets.iter().any(|o| o.kind == "flare"));
        assert!(book.pieces["reformer"].outlets.iter().any(|o| o.kind == "flare"));
        assert!(book.pieces["anode_plant"].outlets.iter().any(|o| o.kind == "flare"));
        assert!(book.pieces["sinter_plant"].outlets.iter().any(|o| o.kind == "stack_smoke"));
        assert!(book.pieces["gt_power_block"].outlets.iter().any(|o| o.kind == "stack_smoke"));
        assert_eq!(
            book.pieces["clinker_cooler"].outlets.iter().filter(|o| o.outlet_id.starts_with("fan")).count(),
            2
        );
    }

    #[test]
    fn every_piece_stays_inside_its_footprint_and_height_at_every_turn() {
        for piece in shipped().pieces.values() {
            for turn in 0..4u8 {
                let (w, d) = footprint(piece, turn);
                let boxes = piece_boxes(piece, turn);
                assert!(!boxes.is_empty(), "{}", piece.piece_id);
                for b in &boxes {
                    assert!(
                        b.rect[0] >= -0.05 && b.rect[1] >= -0.05
                            && b.rect[2] <= w as f32 * BAY_M + 0.05 && b.rect[3] <= d as f32 * BAY_M + 0.05,
                        "{} turn {turn}: {:?}", piece.piece_id, b.rect
                    );
                    assert!(b.z[0] < b.z[1] && b.z[1] <= piece.game_height_m * 1.1 + 0.5, "{} {:?}", piece.piece_id, b.z);
                }
                let top = boxes.iter().map(|b| b.z[1]).fold(0.0, f32::max);
                assert!((top - piece.game_height_m).abs() <= (0.1 * piece.game_height_m).max(0.5), "{} top {top}", piece.piece_id);
            }
        }
    }

    #[test]
    fn rotation_matches_the_studio() {
        let book = shipped();
        let heater = &book.pieces["fired_heater"]; // 2 x 3 bays
        assert_eq!(footprint(heater, 1), (3, 2));
        assert_eq!(rotate_local(heater, 0.0, 0.0, 1), (12.0, 0.0));
        assert_eq!(rotate_local(heater, 4.0, 10.8, 1), (12.0 - 10.8, 4.0));
        assert_eq!(rotate_local(heater, 3.0, 5.0, 4), (3.0, 5.0));
    }

    #[test]
    fn finishes_resolve_part_then_override_then_body_and_trim_for_trim() {
        let book = shipped();
        let heater = &book.pieces["fired_heater"];
        let boxes = piece_boxes(heater, 0);
        let body = boxes.iter().find(|b| b.body && b.part == 0).unwrap();
        let stack = boxes.iter().find(|b| b.body && b.part == 1).unwrap();
        assert_eq!(box_finish(heater, body, None), Some("refractory_casing_01"));
        assert_eq!(box_finish(heater, body, Some("paint_grey_vessel_01")), Some("paint_grey_vessel_01"));
        assert_eq!(box_finish(heater, stack, Some("paint_grey_vessel_01")), Some("weathered_steel_01"));
        let cdu = &book.pieces["cdu_column"];
        let trim = piece_boxes(cdu, 0).into_iter().find(|b| !b.body).unwrap();
        assert_eq!(box_finish(cdu, &trim, None), Some("steel_grating_01"));
        // Every finish the kits name has an albedo on disk.
        for piece in book.pieces.values() {
            for id in piece_finishes(piece) {
                assert!(finish_albedo(id).is_some_and(|p| p.is_file()), "{} -> {id}", piece.piece_id);
            }
        }
    }

    #[test]
    fn a_broken_family_file_leaves_the_others() {
        let dir = std::env::temp_dir().join(format!("pk5_kits_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(Path::new(KIT_DIR).join("common.ron"), dir.join("common.ron")).unwrap();
        std::fs::write(dir.join("broken.ron"), "( family: \"broken\", pieces: [ oops ] )").unwrap();
        let book = EquipmentKitBook::load_dir(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(book.families, vec!["common".to_owned()]);
        assert!(book.pieces.contains_key("cooling_cells"));
        assert_eq!(book.errors.len(), 1);
    }
}
