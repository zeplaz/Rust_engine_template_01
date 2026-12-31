//! Render-only Studio interchange. Decode once per catalog change, before light extraction.
extern crate studio_package as studio_pkg;
use crate::construction::BuildingDefinitionRegistry;
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use image::{imageops, RgbImage, RgbaImage};
use serde::Deserialize;
use serde_json::Value;
pub(super) use studio_pkg::{ConnectorKind, ConnectorRow};
use studio_pkg::{revision_dirs, revision_records, verify_revision, RevisionRecord};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Deserialize)]
pub(super) struct Bay {
    pub x: u32,
    pub y: u32,
    pub floors: u32,
    pub column: u32,
    pub entrance_face: Option<u32>,
    pub door_hint: Option<String>,
    #[serde(rename = "bay_in_tile")]
    pub _bay_in_tile: [u32; 2],
    /// Studio equipment module id on this bay's roof (`study_plan.PROP_MODULES`), e.g.
    /// `prop_vent`, `stack_chimney_1u`, `prop_tank`, `prop_transformer`, `prop_ac`.
    #[serde(default)]
    pub prop_hint: Option<String>,
}
/// Roof equipment silhouette named by a bay's `prop_hint`. Module ids come from the Studio
/// exporter; feature labels are accepted as aliases. Unknown hints draw a generic box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PropKind {
    Smokestack,
    Vent,
    Tank,
    Transformer,
    Ac,
    Generic,
}
impl PropKind {
    pub fn from_hint(hint: &str) -> Self {
        match hint {
            "stack_chimney_1u" | "prop_chimney" | "Smokestack" => Self::Smokestack,
            "prop_vent" | "Vent" => Self::Vent,
            "prop_tank" | "Tank" => Self::Tank,
            "prop_transformer" | "Transformer" => Self::Transformer,
            "prop_ac" | "AC" => Self::Ac,
            _ => Self::Generic,
        }
    }
}
/// A prop hint resolved through [`crate::construction::ProceduralModuleRegistry`]: the
/// canonical stylepack-visible module and its material tint. Absent = proxy look.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PropModule {
    pub module_id: String,
    pub rgb: Option<[f32; 3]>,
}
/// Base colour for a module `material_profile` family (`steel_panel_01` -> steel).
fn material_rgb(profile: &str) -> Option<[f32; 3]> {
    let family = profile.split('_').next()?;
    Some(match family {
        "steel" | "galvanized" => [0.6, 0.62, 0.64],
        "brick" => [0.52, 0.3, 0.24],
        "concrete" => [0.6, 0.6, 0.57],
        "wood" => [0.45, 0.33, 0.22],
        _ => return None,
    })
}
/// Hint -> module through the registry's stylepack path (never smoke-tier rows).
pub(super) fn resolve_prop_module(
    hint: &str,
    registry: &crate::construction::ProceduralModuleRegistry,
) -> Option<PropModule> {
    let entry = registry.stylepack_entry(hint)?;
    Some(PropModule {
        module_id: entry.module_id.clone(),
        rgb: material_rgb(&entry.material_profile),
    })
}
/// Studio courtyard surface for one open in-grid bay. `ground` cells are not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum YardFill {
    Grass,
    Paved,
    Trees,
    Pool,
}
/// One authored courtyard bay (local bay coordinates, like [`Bay`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct YardCell {
    pub x: u32,
    pub y: u32,
    pub fill: YardFill,
    /// Seeded planting on `trees` cells, never next to a door.
    pub tree: bool,
}
/// One `equipment` row as exported by the Studio (PK-0): bay of the rotated footprint's corner.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct EquipmentRow {
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    /// PK-9 finish override for the piece body; `None` = kit finish.
    #[serde(default)]
    pub material: Option<String>,
    /// Studio instance ID (PK-7); `None` for packages exported before IDs. Presentation only here; simulation state is keyed in construction.
    #[serde(default)]
    pub instance_id: Option<String>,
}
/// An equipment row whose piece the kit book knows and whose footprint fits the plot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlacedPiece {
    pub piece: super::equipment_kits::Piece,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    pub material: Option<String>,
    /// Studio instance ID (PK-7); `None` for packages exported before IDs. Presentation only here; simulation state is keyed in construction.
    pub instance_id: Option<String>,
}
/// Outlet ids the Studio derives for a placed piece: `<piece>_<xx>_<yy>_<outlet>`.
fn equipment_outlet_prefix(row: &EquipmentRow) -> String {
    format!("{}_{:02}_{:02}_", row.piece_id, row.x, row.y)
}
/// One FB-3 outlet row exported by the Studio package.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OutletAnchor {
    pub id: String,
    pub kind: String,
    pub local_m: [f32; 3],
    pub particles_per_s: f32,
}
pub(crate) struct StudioPackage {
    pub(super) bays: Value,
    pub(super) cells: Vec<Bay>,
    /// Optional `yard` block; empty when absent (terrain shows through).
    pub(super) yard: Vec<YardCell>,
    pub(super) yard_seed: u64,
    pub(super) doors: crate::construction::studio_entrance::DoorLayout,
    pub(super) size: UVec2,
    pub(super) masks: [RgbImage; 3],
    pub(super) uv: [Vec2; 4],
    /// `None` when the package has no outlet table; `Some` is the authored list, even if empty.
    pub(crate) outlets: Option<Vec<OutletAnchor>>,
    /// Valid `equipment` rows as read (piece ids not yet checked against the kit book).
    pub(super) equipment_rows: Vec<EquipmentRow>,
    /// Rows resolved against [`super::equipment_kits::EquipmentKitBook`]; drawn by the facade.
    pub(super) equipment: Vec<PlacedPiece>,
    pub(super) wall_sections: BTreeMap<[u32; 4], WallSection>,
}

#[derive(Clone, Copy, Default, Deserialize)]
pub(super) enum WallStyle {
    #[default]
    Inherited,
    Blank,
    Single,
    Paired,
    Divided,
    Ribbon,
    Gabled,
    Infill,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WallSection {
    x: u32,
    y: u32,
    storey: u32,
    face: u32,
    #[serde(default)]
    pub(super) style: WallStyle,
    pub(super) material: Option<String>,
    /// Baked sign atlas reference (`sign_<sha1>`); sampled from the shared sign atlas.
    pub(super) sign_ref: Option<String>,
}

pub(super) fn parse_wall_sections(bays: &Value, cells: &[Bay]) -> Result<BTreeMap<[u32; 4], WallSection>, String> {
    let mut out = BTreeMap::new();
    let Some(rows) = bays.get("wall_sections") else { return Ok(out) };
    let rows = rows.as_array().ok_or("invalid wall_sections list")?;
    let floors: std::collections::HashMap<_, _> = cells.iter().map(|b| (IVec2::new(b.x as i32, b.y as i32), b.floors)).collect();
    let offsets = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
    let max_rows = cells.iter().map(|b| 4 * b.floors as usize).sum::<usize>();
    if rows.len() > max_rows {
        return Err("invalid wall_sections row count".into());
    }
    for (i, value) in rows.iter().enumerate() {
        let row: WallSection = serde_json::from_value(value.clone())
            .map_err(|e| format!("invalid wall_sections row {i}: {e}"))?;
        let key = [row.x, row.y, row.storey, row.face];
        let at = IVec2::new(row.x as i32, row.y as i32);
        let is_exposed = floors.get(&at).zip(offsets.get(row.face as usize))
            .is_some_and(|(&height, &offset)| row.storey < height
                && row.storey >= floors.get(&(at + offset)).copied().unwrap_or(0));
        if !is_exposed {
            return Err(format!("invalid wall_sections row {i}: {key:?} is not an exposed wall"));
        }
        if row.material.as_deref().is_some_and(|id| {
            super::equipment_kits::finish_albedo(id).is_none_or(|path| !path.is_file())
        }) {
            return Err(format!("invalid wall_sections row {i}: unknown material"));
        }
        if row.sign_ref.as_deref().is_some_and(|id| id.trim().is_empty() || id.len() > 128) {
            return Err(format!("invalid wall_sections row {i}: invalid sign reference"));
        }
        if out.insert(key, row).is_some() {
            return Err(format!("invalid wall_sections row {i}: duplicate wall {key:?}"));
        }
    }
    Ok(out)
}
/// Validates the optional `yard` block: in-grid, off building bays, unique, known fill.
fn parse_yard(
    yard: &Value,
    size: UVec2,
    cells: &[Bay],
    doors: &crate::construction::studio_entrance::DoorLayout,
) -> Result<(u64, Vec<YardCell>), String> {
    if yard.is_null() {
        return Ok((0, Vec::new()));
    }
    let seed = match yard.get("seed") {
        None => 0,
        Some(v) => v.as_u64().ok_or("invalid yard seed")?,
    };
    let rows: Vec<(u32, u32, String)> =
        serde_json::from_value(yard.get("cells").cloned().ok_or("missing yard cells")?)
            .map_err(|e| format!("invalid yard cells: {e}"))?;
    let built: std::collections::HashSet<_> = cells.iter().map(|c| (c.x, c.y)).collect();
    // Bays carrying a door (front spans and hinted entrances); trees keep clear of them.
    let mut door_bays: Vec<(u32, u32)> = cells
        .iter()
        .filter(|c| c.door_hint.is_some() && c.entrance_face.is_some())
        .map(|c| (c.x, c.y))
        .collect();
    for &(_, start, n) in &doors.spans {
        door_bays.extend((start..start + n).map(|x| (x, size.y - 1)));
    }
    let near_door = |x: u32, y: u32| {
        door_bays
            .iter()
            .any(|&(dx, dy)| dx.abs_diff(x) <= 1 && dy.abs_diff(y) <= 1)
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, (x, y, fill)) in rows.into_iter().enumerate() {
        if x >= size.x || y >= size.y || built.contains(&(x, y)) || !seen.insert((x, y)) {
            return Err(format!("invalid yard cell {i}"));
        }
        let fill = match fill.as_str() {
            "ground" => continue,
            "grass" => YardFill::Grass,
            "paved" => YardFill::Paved,
            "trees" => YardFill::Trees,
            "pool" => YardFill::Pool,
            _ => return Err(format!("unknown yard fill {i}")),
        };
        let tree = fill == YardFill::Trees
            && !near_door(x, y)
            && yard_hash(seed, x, y) & 1 == 0;
        out.push(YardCell { x, y, fill, tree });
    }
    Ok((seed, out))
}
/// Deterministic per-bay hash for courtyard planting and tree variation.
pub(super) fn yard_hash(seed: u64, x: u32, y: u32) -> u64 {
    super::layers::mix64(seed ^ super::layers::mix64((u64::from(x) << 32) | u64::from(y)))
}
#[path = "finish_response.rs"]
pub(crate) mod finish_response;

/// One finish albedo at atlas slot size; `None` (flat colour) when missing or unreadable.
fn load_finish(id: &str) -> Option<RgbaImage> {
    let path = super::equipment_kits::finish_albedo(id)?;
    match image::open(&path) {
        Ok(img) => Some(img.resize_exact(128, 128, imageops::FilterType::Triangle).to_rgba8()),
        Err(e) => {
            warn!(target: "studio_plot", "Studio finish {id}: {e}, drawing the default surface");
            None
        }
    }
}
/// Load the package's baked `signs.png` strip and slice it into one panel per unique `sign_ref`
/// (ascending). Absent atlas or no sign rows -> empty; a present-but-malformed atlas is a blocking
/// export error, mirroring the strict `albedo.png`/mask checks.
fn load_signs(
    dir: &Path,
    wall_sections: &BTreeMap<[u32; 4], WallSection>,
) -> Result<Vec<(String, RgbaImage)>, String> {
    let refs: Vec<String> = wall_sections
        .values()
        .filter_map(|s| s.sign_ref.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let path = dir.join("signs.png");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let (w, h) = image::image_dimensions(&path).map_err(|e| e.to_string())?;
    let n = refs.len() as u32;
    if h == 0 || h > 64 || w % n != 0 || w / n == 0 {
        return Err("invalid signs.png atlas dimensions".into());
    }
    let atlas = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let panel_w = w / n;
    Ok(refs
        .into_iter()
        .enumerate()
        .map(|(i, sign_ref)| {
            let panel = imageops::crop_imm(&atlas, i as u32 * panel_w, 0, panel_w, h).to_image();
            (sign_ref, panel)
        })
        .collect())
}
/// Keep valid `equipment` rows (in-grid corner, quarter turn 0-3, plain id). Others are skipped.
fn parse_equipment(bays: &Value, size: UVec2) -> Vec<EquipmentRow> {
    let Some(rows) = bays.get("equipment").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| serde_json::from_value::<EquipmentRow>(row.clone()).ok())
        .filter(|r| {
            r.x < size.x && r.y < size.y && r.turn < 4 && !r.piece_id.is_empty() && r.piece_id.len() <= 64
                && r.piece_id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                && r.material.as_deref().is_none_or(super::equipment_kits::valid_finish_id)
        })
        .take(200)
        .collect()
}
/// Keep valid `connectors` rows (known kind, tier 0-7, 2..=64 in-grid bay points). Others are
/// skipped (reported as fallback).
pub(super) fn parse_connectors(bays: &Value, size: UVec2) -> Vec<ConnectorRow> {
    let Some(rows) = bays.get("connectors").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| serde_json::from_value::<ConnectorRow>(row.clone()).ok())
        .filter(|r| r.valid_geometry(size.x, size.y))
        .take(200)
        .collect()
}

/// Check pinned runs against the equipment placements accepted by the render reader.
fn check_placed_connector_pins(bays: &Value, size: UVec2, equipment: &[PlacedPiece]) -> Result<(), String> {
    crate::construction::studio_entrance::validate_connector_pins(bays, size, |pin| {
        let piece = equipment.iter().find(|p| p.instance_id.as_deref() == Some(pin.instance_id.as_str())
            && p.piece.piece_id == pin.piece_id)?;
        Some((piece.x, piece.y, piece.turn, piece.piece.spec()))
    })
}
/// `connectors` report value: `{read, skipped}` when the key is present, else `"absent"`.
pub(super) fn connector_report(bays: &Value, size: UVec2) -> Value {
    match bays.get("connectors").and_then(Value::as_array) {
        Some(rows) => {
            let read = parse_connectors(bays, size).len() as u32;
            serde_json::json!({"read": read, "skipped": (rows.len() as u32).saturating_sub(read)})
        }
        None => serde_json::json!("absent"),
    }
}
const OUTLET_KINDS: [&str; 7] = [
    "diesel_exhaust",
    "gas_exhaust",
    "stack_smoke",
    "pipe_steam",
    "cooling_vapour",
    "vent_heat",
    "flare",
];
/// Keep valid FB-3 outlet rows. Invalid rows are skipped; a non-array table is ignored.
fn parse_outlets(bays: &Value, size: UVec2, cells: &[Bay], equipment: &[EquipmentRow]) -> Option<Vec<OutletAnchor>> {
    let prefixes: Vec<String> = equipment.iter().map(equipment_outlet_prefix).collect();
    let rows = bays.get("outlets")?.as_array()?;
    let built: std::collections::HashSet<_> = cells.iter().map(|c| (c.x, c.y)).collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for row in rows {
        let Some(id) = row.get("outlet_id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        if !seen.insert(id.to_owned()) {
            continue;
        }
        let Some(kind) = row
            .get("kind")
            .and_then(Value::as_str)
            .filter(|k| OUTLET_KINDS.contains(k))
        else {
            continue;
        };
        let Some(local) = row.get("local_m").and_then(Value::as_array) else {
            continue;
        };
        if local.len() != 3 {
            continue;
        }
        let mut local_m = [0.0f32; 3];
        let mut finite = true;
        for (i, n) in local.iter().enumerate() {
            match n.as_f64().map(|v| v as f32).filter(|v| v.is_finite()) {
                Some(v) => local_m[i] = v,
                None => finite = false,
            }
        }
        if !finite {
            continue;
        }
        let bay_x = (local_m[0] / 4.0).floor();
        let bay_y = (local_m[2] / 4.0).floor();
        if bay_x < 0.0
            || bay_y < 0.0
            || bay_x as u32 >= size.x
            || bay_y as u32 >= size.y
            || (!built.contains(&(bay_x as u32, bay_y as u32))
                && !prefixes.iter().any(|p| id.starts_with(p.as_str())))
        {
            continue;
        }
        let Some(rate) = row
            .get("particles_per_s")
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            continue;
        };
        out.push(OutletAnchor {
            id: id.to_owned(),
            kind: kind.to_owned(),
            local_m,
            particles_per_s: rate,
        });
    }
    Some(out)
}
impl StudioPackage {
    /// Bays carrying an entrance: hinted doors and the street-row door spans.
    fn is_door_bay(&self, b: &Bay) -> bool {
        (b.door_hint.is_some() && b.entrance_face.is_some())
            || (b.y + 1 == self.size.y
                && self
                    .doors
                    .spans
                    .iter()
                    .any(|&(_, start, n)| (start..start + n).contains(&b.x)))
    }
    /// Roof props to draw: hinted bays, never on an entrance bay.
    pub(super) fn props(&self) -> impl Iterator<Item = (&Bay, &str)> + '_ {
        self.cells.iter().filter_map(move |b| {
            let hint = b.prop_hint.as_deref().filter(|h| !h.is_empty())?;
            let row = self.equipment.iter().any(|r| r.x == b.x && r.y == b.y);
            (!self.is_door_bay(b) && !row).then_some((b, hint))
        })
    }
    /// Painted roof props as (bay x, bay y, floors, hint) for the shared exhaust path.
    pub(crate) fn emitter_props(&self) -> impl Iterator<Item = (u32, u32, u32, &str)> + '_ {
        self.props().map(|(b, hint)| (b.x, b.y, b.floors, hint))
    }
    /// Per-row placement problems from the shared construction check (rotated bounds, overlap,
    /// mount, flat roof, door approach, ports); `None` = the row may stand. The render package and
    /// the construction gates call the same pure function, so they never disagree.
    pub fn equipment_problems(&self, kits: &super::equipment_kits::EquipmentKitBook) -> Vec<Option<String>> {
        use crate::construction::studio_entrance as se;
        let specs: std::collections::HashMap<String, se::EquipmentSpec> = self
            .equipment_rows
            .iter()
            .filter_map(|r| kits.pieces.get(&r.piece_id))
            .map(|p| (p.piece_id.clone(), p.spec()))
            .collect();
        let floors: std::collections::HashMap<(u32, u32), u32> =
            self.cells.iter().map(|c| ((c.x, c.y), c.floors)).collect();
        let approaches = se::door_approach_bays(
            self.cells
                .iter()
                .filter_map(|c| c.door_hint.as_ref().and(c.entrance_face).map(|f| (c.x, c.y, f))),
        );
        let rows: Vec<se::EquipmentRowRef<'_>> = self
            .equipment_rows
            .iter()
            .map(|r| se::EquipmentRowRef { piece_id: &r.piece_id, x: r.x, y: r.y, turn: r.turn })
            .collect();
        let plot = se::EquipmentPlot { size: self.size, floors: &floors, approaches: &approaches, tile_mask: None };
        se::equipment_row_problems(&plot, &rows, &specs)
    }
    /// Resolve `equipment_rows` against the kit book. Rows the shared placement check rejects
    /// (unknown piece, off the plot, overlap, mount, door approach, ports) are skipped, and so are
    /// the outlets the Studio derived for them over open ground. Returns (drawn, skipped).
    pub fn resolve_equipment(&mut self, kits: &super::equipment_kits::EquipmentKitBook) -> (u32, u32) {
        let problems = self.equipment_problems(kits);
        let mut placed = Vec::new();
        let mut dropped = Vec::new();
        for (row, problem) in self.equipment_rows.iter().zip(&problems) {
            if let Some(reason) = problem {
                debug!(target: "studio_plot", "equipment row skipped: {reason}");
            }
            let fits = kits.pieces.get(&row.piece_id).filter(|_| problem.is_none());
            match fits {
                Some(piece) => placed.push(PlacedPiece {
                    piece: piece.clone(),
                    x: row.x,
                    y: row.y,
                    turn: row.turn,
                    material: row.material.clone(),
                    instance_id: row.instance_id.clone(),
                }),
                None => dropped.push(equipment_outlet_prefix(row)),
            }
        }
        if let Some(outlets) = self.outlets.as_mut() {
            let built: std::collections::HashSet<_> = self.cells.iter().map(|c| (c.x, c.y)).collect();
            outlets.retain(|o| {
                let bay = ((o.local_m[0] / 4.0) as u32, (o.local_m[2] / 4.0) as u32);
                built.contains(&bay) || !dropped.iter().any(|p| o.id.starts_with(p.as_str()))
            });
        }
        let counts = (placed.len() as u32, dropped.len() as u32);
        self.equipment = placed;
        self.fill_kit_outlets();
        counts
    }
    /// Painted roof props as FB-3 anchors, matching Studio export ids and heights.
    fn painted_outlet_anchors(&self) -> Vec<OutletAnchor> {
        self.emitter_props()
            .filter_map(|(x, y, floors, hint)| {
                let (kind, rate) = match hint {
                    "stack_chimney_1u" | "prop_chimney" | "Smokestack" => ("stack_smoke", 8.0),
                    "prop_vent" | "Vent" => ("pipe_steam", 6.0),
                    "prop_tank" | "Tank" => ("pipe_steam", 4.0),
                    "prop_transformer" | "Transformer" | "prop_ac" | "AC" => ("vent_heat", 3.0),
                    _ => return None,
                };
                Some(OutletAnchor {
                    id: format!("{kind}_{x:02}_{y:02}"),
                    kind: kind.to_owned(),
                    local_m: [4.0 * x as f32 + 2.0, 3.0 * floors as f32, 4.0 * y as f32 + 2.0],
                    particles_per_s: rate,
                })
            })
            .collect()
    }
    /// Storey height under a roof-mounted piece; yard pieces sit on the ground.
    fn piece_base_m(&self, placed: &PlacedPiece) -> f32 {
        let (w, d) = super::equipment_kits::footprint(&placed.piece, placed.turn);
        let mut floors = Vec::new();
        for dy in 0..d {
            for dx in 0..w {
                let Some(cell) = self.cells.iter().find(|c| c.x == placed.x + dx && c.y == placed.y + dy) else {
                    return 0.0;
                };
                if cell.floors == 0 {
                    return 0.0;
                }
                floors.push(cell.floors);
            }
        }
        3.0 * floors.into_iter().max().unwrap_or(0) as f32
    }
    /// Kit outlets follow the placed piece. A stale or missing package table cannot silence a flare,
    /// a fan bank or a fired heater; painted stacks stay unless the same bay already carries that piece.
    fn fill_kit_outlets(&mut self) {
        let prefixes: Vec<String> = self
            .equipment
            .iter()
            .filter(|p| !p.piece.outlets.is_empty())
            .map(|p| format!("{}_{:02}_{:02}_", p.piece.piece_id, p.x, p.y))
            .collect();
        let mut kept = match self.outlets.take() {
            Some(rows) => rows
                .into_iter()
                .filter(|o| !prefixes.iter().any(|p| o.id.starts_with(p)))
                .collect::<Vec<_>>(),
            None => self.painted_outlet_anchors(),
        };
        kept.retain(|o| {
            let bay = ((o.local_m[0] / 4.0).floor() as u32, (o.local_m[2] / 4.0).floor() as u32);
            !self.equipment.iter().any(|p| {
                p.x == bay.0
                    && p.y == bay.1
                    && matches!(
                        p.piece.piece_id.as_str(),
                        "stack_chimney_1u" | "prop_vent" | "prop_tank" | "prop_transformer" | "prop_ac"
                    )
            })
        });
        let mut seen: std::collections::HashSet<String> = kept.iter().map(|o| o.id.clone()).collect();
        for placed in &self.equipment {
            let prefix = format!("{}_{:02}_{:02}_", placed.piece.piece_id, placed.x, placed.y);
            let base = self.piece_base_m(placed);
            for outlet in &placed.piece.outlets {
                let id = format!("{prefix}{}", outlet.outlet_id);
                if !seen.insert(id.clone()) {
                    continue;
                }
                let (lx, ly) = super::equipment_kits::rotate_local(
                    &placed.piece,
                    outlet.local_m.0,
                    outlet.local_m.1,
                    placed.turn,
                );
                kept.push(OutletAnchor {
                    id,
                    kind: outlet.kind.clone(),
                    local_m: [
                        placed.x as f32 * 4.0 + lx,
                        base + outlet.local_m.2,
                        placed.y as f32 * 4.0 + ly,
                    ],
                    particles_per_s: outlet.particles_per_s,
                });
            }
        }
        self.outlets = Some(kept);
    }
    pub fn local_point(&self, x: f32, y: f32, turns: u8, mirror: bool) -> Vec2 {
        // Rotate about the padded commit footprint so partial tiles stay in their occupied column.
        // Missing rows are padded at the rear (-y), like the canonical export, so the street row
        // stays on the front tile edge and a draft draws where its promoted copy does.
        let w = (self.size.x.div_ceil(4) * 4) as f32;
        let d = (self.size.y.div_ceil(4) * 4) as f32;
        let y = y + crate::construction::studio_entrance::rear_pad_bays(self.size.y) as f32;
        let x = if mirror { w - x } else { x };
        (match turns % 4 {
            0 => Vec2::new(x, y),
            1 => Vec2::new(d - y, x),
            2 => Vec2::new(w - x, d - y),
            _ => Vec2::new(y, w - x),
        }) * 0.25
    }
    pub fn fits(&self, tiles: UVec2, turns: u8) -> bool {
        let dims = if turns % 2 == 0 {
            self.size
        } else {
            UVec2::new(self.size.y, self.size.x)
        };
        (dims + UVec2::splat(3)) / 4 == tiles
    }
    fn load(dir: &Path) -> Result<(Self, Option<RgbaImage>, Vec<(String, RgbaImage)>), String> {
        let bays: Value = serde_json::from_slice(
            &std::fs::read(dir.join("building_bays.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        // Limits, verdicts and the footprint budget come from the leaf crate's single validator
        // (PAR-SCHEMA): the fixed 6-tile / 24-bay caps are gone, and the storeys / schema /
        // light-pool / spot-slot / footprint-budget checks all live in `studio_package::check_bays`.
        let report = studio_pkg::check_bays(&bays, studio_pkg::Limits::shared());
        if !report.ok {
            let v = &report.verdicts[0];
            return Err(format!("{}: {}", v.id, v.reason));
        }
        let dim = |k: &str| bays[k].as_u64().map(|n| n as u32).ok_or("invalid dimensions");
        let size = UVec2::new(dim("width")?, dim("depth")?);
        let cells: Vec<Bay> =
            serde_json::from_value(bays["cells"].clone()).map_err(|e| e.to_string())?;
        if let Some(rows) = bays.get("lights") {
            for row in rows.as_array().ok_or("invalid light list")? {
                let lamp: super::power_lights::AuthoredLightRow =
                    serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
                if !lamp.valid(size) {
                    return Err("invalid light fixture".into());
                }
            }
        }
        let doors = crate::construction::studio_entrance::DoorLayout::parse(serde_json::json!({
            "width": size.x, "depth": size.y, "cells": bays["cells"], "span": bays["entrance_review"]["span"]
        }))?;
        let equipment_rows = parse_equipment(&bays, size);
        let wall_sections = parse_wall_sections(&bays, &cells)?;
        let outlets = parse_outlets(&bays, size, &cells, &equipment_rows);
        let (yard_seed, yard) = parse_yard(&bays["yard"], size, &cells, &doors)?;
        let rows = cells.iter().map(|c| c.floors).max().ok_or("empty layout")? * 4;
        if bays["emission"]["lamp_row"] != rows {
            return Err("incorrect roof row".into());
        }
        let read = |state: &str| -> Result<RgbImage, String> {
            let name = format!("emission_{state}.png");
            if bays["emission"]["maps"][state] != name {
                return Err(format!("invalid {state} map"));
            }
            let path = dir.join(name);
            if image::image_dimensions(&path).map_err(|e| e.to_string())?
                != (cells.len() as u32, rows + 1)
            {
                return Err("wrong mask dimensions".into());
            }
            Ok(image::open(path).map_err(|e| e.to_string())?.to_rgb8())
        };
        let masks = [read("powered")?, read("brownout")?, read("off")?];
        let path = dir.join("albedo.png");
        let texture = if path.is_file() {
            let (w, h) = image::image_dimensions(&path).map_err(|e| e.to_string())?;
            if w.max(h) > 4096 {
                return Err("oversized albedo".into());
            }
            Some(
                image::open(path)
                    .map_err(|e| e.to_string())?
                    .resize_exact(128, 128, imageops::FilterType::Triangle)
                    .to_rgba8(),
            )
        } else {
            None
        };
        let signs = load_signs(dir, &wall_sections)?;
        Ok((
            Self {
                bays,
                doors,
                cells,
                yard,
                yard_seed,
                size,
                masks,
                uv: [Vec2::ZERO; 4],
                outlets,
                equipment_rows,
                equipment: Vec::new(),
                wall_sections,
            },
            texture,
            signs,
        ))
    }
}
#[derive(Resource, Default)]
pub(crate) struct StudioPackageBook {
    packages: BTreeMap<String, BTreeMap<u32, StudioPackage>>,
    unavailable: BTreeMap<String, BTreeMap<u32, RevisionRecord>>,
    missing_reports: Mutex<BTreeSet<(String, u32, bool)>>,
    preview_active: bool,
    pub(super) revision: u64,
    pub(super) atlas: Option<Handle<Image>>,
    pub(super) emission: Option<Handle<Image>>,
    pub(super) finish_response: finish_response::FinishMaps,
    pub(super) atlas_side: f32,
    /// One texel per atlas slot: the slot's mean colour, what a finish fades in from.
    pub(super) slot_means: Option<Handle<Image>>,
    pub(crate) reports: BTreeMap<String, Value>,
    /// Prop hint -> registry module, for every hint any package uses (missing = proxy).
    pub(super) prop_modules: BTreeMap<String, PropModule>,
    /// PK-9 finish id -> atlas slot UVs, for every finish a placed piece uses (missing = flat colour).
    pub(super) finishes: BTreeMap<String, [Vec2; 4]>,
    /// Baked `sign_ref` -> atlas slot UVs, for every unique sign any package carries. One shared
    /// slot per distinct sign content; a `sign_ref` with no slot is counted, never silently drawn.
    pub(super) signs: BTreeMap<String, [Vec2; 4]>,
}
impl StudioPackageBook {
    /// The newest `published` revision — what a new placement draws. Withdrawn and recalled
    /// revisions are not published, so they never surface here.
    pub(crate) fn get(&self, id: &str) -> Option<(u32, &StudioPackage)> {
        self.packages.get(id)?.last_key_value().map(|(&n, package)| (n, package))
    }

    fn get_revision(&self, id: &str, revision: u32) -> Option<(u32, &StudioPackage)> {
        let revisions = self.packages.get(id)?;
        if let Some(package) = revisions.get(&revision) {
            return Some((revision, package));
        }
        let record = self.unavailable.get(id).and_then(|rows| rows.get(&revision));
        let fallback = match record.map(|r| r.status.as_str()) {
            Some("withdrawn") => revisions.range(..revision).next_back(),
            Some("recalled") => record.and_then(|r| revisions.get_key_value(&r.fix_revision?)),
            _ => None,
        };
        fallback.or_else(|| revisions.last_key_value()).map(|(&n, p)| (n, p))
    }

    /// Pick the look for a saved site. Both possible extents come from committed geometry.
    pub(crate) fn site_package(
        &self,
        id: &str,
        revision: Option<u32>,
        occupied: (IVec2, UVec2),
        planned: (IVec2, UVec2),
        turns: u8,
    ) -> Option<(&StudioPackage, Vec2)> {
        let id = crate::construction::building_definitions::studio_package_id(id);
        let selected = match revision {
            Some(n) => self.get_revision(id, n),
            None => self.get(id),
        };
        let fit = selected.and_then(|(n, package)| {
            [planned, occupied].into_iter().find(|(_, size)| package.fits(*size, turns))
                .map(|(origin, _)| (n, package, origin.as_vec2()))
        });
        if let Some(requested) = revision {
            if self.reports.contains_key(id)
                && (fit.is_none() || selected.is_some_and(|(n, _)| n != requested))
                && self.missing_reports.lock().is_ok_and(|mut reported| {
                    reported.insert((id.to_owned(), requested, fit.is_some()))
                })
            {
                let reason = self.unavailable.get(id).and_then(|rows| rows.get(&requested))
                    .and_then(|row| row.reason.as_deref()).unwrap_or("missing or incompatible art");
                if let Some((n, _, _)) = fit {
                    warn!("Studio {id} revision {requested}: {reason}; drawing revision {n}");
                } else {
                    warn!("Studio {id} revision {requested}: {reason}; drawing engine geometry");
                }
            }
        }
        fit.map(|(_, package, origin)| (package, origin))
    }
}

/// Discover one id's revision layout: the `rev_<n>/` folders, the variant-level `revisions.json`
/// rows, and whether the folder is a legacy flat package (`building_bays.json` with no `rev_*`).
fn revision_plan(dir: &Path) -> Result<(BTreeMap<u32, PathBuf>, BTreeMap<u32, RevisionRecord>, bool), String> {
    let files = revision_dirs(dir)?;
    let records = revision_records(dir)?;
    let flat = files.is_empty() && records.is_empty() && dir.join("building_bays.json").is_file();
    Ok((files, records, flat))
}

/// One id's resolved revisions: loaded packages, skipped records, atlas albedos, the prop modules
/// it referenced, and the report rows. The report is the newest loaded revision's detail (or a
/// fallback with a reason when none loaded); `revisions` and substitute enrichment are added by
/// the caller once every id is in the book.
struct IdLoad {
    packages: BTreeMap<u32, StudioPackage>,
    unavailable: BTreeMap<u32, RevisionRecord>,
    albedos: Vec<(u32, RgbaImage)>,
    /// Unique baked sign panels (`sign_ref` -> strip panel), for the shared sign atlas.
    signs: Vec<(String, RgbaImage)>,
    prop_modules: BTreeMap<String, PropModule>,
    report: Value,
    summaries: Vec<Value>,
}

/// Load every revision of one package id from `dir` and build its report. `files` lists the
/// `rev_<n>/` folders, `records` holds the variant-level `revisions.json` rows, and `flat` marks a
/// legacy folder (revision 1). A revision whose manifest or hash does not verify, or that fails to
/// load, is skipped with a reason and recorded as `invalid`.
fn resolve_id_revisions(
    dir: &Path,
    id: &str,
    files: &BTreeMap<u32, PathBuf>,
    mut records: BTreeMap<u32, RevisionRecord>,
    flat: bool,
    kits: Option<&super::equipment_kits::EquipmentKitBook>,
    modules: Option<&crate::construction::ProceduralModuleRegistry>,
    finish_textures: &mut BTreeMap<String, Option<RgbaImage>>,
) -> IdLoad {
    let revisions: BTreeSet<u32> = if flat { BTreeSet::from([1]) }
        else { files.keys().chain(records.keys()).copied().collect() };
    let mut out = IdLoad {
        packages: BTreeMap::new(),
        unavailable: BTreeMap::new(),
        albedos: Vec::new(),
        signs: Vec::new(),
        prop_modules: BTreeMap::new(),
        report: serde_json::json!({"package":"fallback"}),
        summaries: Vec::new(),
    };
    for n in revisions {
        let row = records.get(&n);
        let status = row.map_or("published", |r| r.status.as_str());
        if matches!(status, "withdrawn" | "recalled") {
            out.summaries.push(serde_json::json!({
                "n": n, "status": status, "sha256": row.and_then(|r| r.sha256.as_deref()),
                "reason": row.and_then(|r| r.reason.as_deref()),
                "fix_revision": row.and_then(|r| r.fix_revision)
            }));
            continue;
        }
        // A pre-manifest root plan plus an exclusively numeric revision is not a
        // published art package. Preserve the existing invalid/fallback semantics,
        // but identify the retained historical data rather than a broken manifest.
        let legacy_numeric_only = !flat && row.is_none() && studio_pkg::is_legacy_numeric_only_revision(dir, n);
        let result = if flat {
            StudioPackage::load(dir).map(|(p, tex, signs)| (p, tex, signs, None))
        } else if legacy_numeric_only {
            Err("numeric-only legacy revision; no published art".to_owned())
        } else if status != "published" {
            Err(format!("unknown revision status {status}"))
        } else {
            files.get(&n).ok_or_else(|| "missing revision directory".to_owned())
                .and_then(|path| verify_revision(path, id, n, row)
                    .and_then(|hash| StudioPackage::load(path).map(|(p, tex, signs)| (p, tex, signs, Some(hash)))))
        };
        let result = result.and_then(|(mut package, texture, signs, hash)| {
            let (drawn, skipped) = kits.map_or((0, package.equipment_rows.len() as u32), |k| package.resolve_equipment(k));
            check_placed_connector_pins(&package.bays, package.size, &package.equipment)?;
            Ok((package, texture, signs, hash, drawn, skipped))
        });
        match result {
            Ok((package, texture, signs, hash, drawn, skipped)) => {
                let (mut kit_module, mut kit_primitive) = (0u32, 0u32);
                for placed in &package.equipment {
                    let key = placed.piece.module_id.clone().unwrap_or_else(|| placed.piece.piece_id.clone());
                    match modules.and_then(|m| resolve_prop_module(&key, m)) {
                        Some(module) => {
                            kit_module += 1;
                            out.prop_modules.insert(key, module);
                        }
                        None => kit_primitive += 1,
                    }
                }
                // Sign panels slice the baked strip by unique `sign_ref`; a section whose reference
                // has no panel stays counted (unsupported) rather than silently drawn or dropped.
                let covered: BTreeSet<String> = signs.iter().map(|(sign_ref, _)| sign_ref.clone()).collect();
                let mut wall_materials = 0;
                let mut wall_fallbacks = 0;
                let mut wall_signs = 0;
                let mut supported_signs = 0;
                for section in package.wall_sections.values() {
                    let has_sign = section.sign_ref.is_some();
                    wall_signs += usize::from(has_sign);
                    supported_signs += usize::from(
                        has_sign && section.sign_ref.as_deref().is_some_and(|r| covered.contains(r)),
                    );
                    if let Some(finish) = section.material.as_ref() {
                        let image = finish_textures.entry(finish.clone()).or_insert_with(|| load_finish(finish));
                        wall_materials += usize::from(image.is_some());
                        wall_fallbacks += usize::from(image.is_none());
                    }
                }
                let (mut textured, mut flat) = (0u32, 0u32);
                for placed in &package.equipment {
                    let used = super::equipment_kits::piece_finishes(&placed.piece).into_iter().chain(placed.material.as_deref());
                    for finish in used {
                        let image = finish_textures.entry(finish.to_owned()).or_insert_with(|| load_finish(finish));
                        if image.is_some() { textured += 1 } else { flat += 1 }
                    }
                }
                info!(target: "studio_plot", "Studio package {id}: {} bays, texture={}, equipment {drawn} drawn / {skipped} skipped", package.cells.len(), texture.is_some());
                let (mut resolved, mut proxy) = (0u32, 0u32);
                for (_, hint) in package.props() {
                    let module = modules.and_then(|m| resolve_prop_module(hint, m));
                    if module.is_some() { resolved += 1 } else { proxy += 1 }
                    if let Some(module) = module {
                        out.prop_modules.insert(hint.to_owned(), module);
                    }
                }
                out.report = serde_json::json!({"revision":n,"sha256":hash,"cells":"read","emission":"read","albedo":if texture.is_some(){"read"}else{"fallback"},"lights":if package.bays["lights"].is_array(){"read"}else{"fallback"},"yard":if package.bays["yard"].is_object(){"read"}else{"fallback"},"door_hint":"read","usage_tags":"ignored","prop_hint":if proxy == 0 {"read"} else {"fallback"},"outlets":if package.outlets.is_some(){"read"}else{"fallback"},"prop_modules":{"module":resolved,"proxy":proxy},"equipment":{"read":drawn,"skipped":skipped,"module":kit_module,"primitive":kit_primitive},"connectors":connector_report(&package.bays, package.size),"finishes":{"textured":textured,"flat":flat}});
                out.report["wall_sections"] = serde_json::json!({
                    "sections":package.wall_sections.len(),"textured":wall_materials,
                    "material_fallback":wall_fallbacks,
                    "unsupported_signs":wall_signs - supported_signs,"signs":supported_signs
                });
                out.signs.extend(signs);
                out.summaries.push(serde_json::json!({"n":n,"status":"published","sha256":hash}));
                if let Some(texture) = texture {
                    out.albedos.push((n, texture));
                }
                out.packages.insert(n, package);
            }
            Err(reason) => {
                if legacy_numeric_only {
                    info!("Studio {id} revision {n}: {reason}");
                } else {
                    warn!("Studio {id} revision {n}: {reason}");
                }
                out.summaries.push(serde_json::json!({"n":n,"status":"invalid","reason":reason}));
                if out.report.get("revision").is_none() {
                    out.report["reason"] = serde_json::json!(reason);
                }
                records.insert(n, RevisionRecord { revision: n, status: "invalid".into(), reason: Some(reason), sha256: None, fix_revision: None });
            }
        }
    }
    if !records.is_empty() {
        out.unavailable = records;
    }
    out
}

/// Mean colour of each 128 px atlas slot, averaged in linear light.
fn slot_means(atlas: &RgbaImage, stride: u32) -> RgbaImage {
    let linear: Vec<f32> = (0..=255u8).map(|c| LinearRgba::from(Srgba::rgb_u8(c, c, c)).red).collect();
    RgbaImage::from_fn(stride, stride, |sx, sy| {
        let mut sum = [0f32; 3];
        for y in sy * 128..(sy + 1) * 128 {
            for x in sx * 128..(sx + 1) * 128 {
                let p = atlas.get_pixel(x, y);
                for (s, c) in sum.iter_mut().zip(p.0) {
                    *s += linear[usize::from(c)];
                }
            }
        }
        let [r, g, b] = sum.map(|s| s / (128. * 128.));
        image::Rgba(Srgba::from(LinearRgba::rgb(r, g, b)).to_u8_array())
    })
}

pub(super) fn refresh_packages(
    reg: Option<Res<BuildingDefinitionRegistry>>,
    mut book: ResMut<StudioPackageBook>,
    mut images: ResMut<Assets<Image>>,
    scene: Option<Res<crate::engine::test_harness::ActiveTestScene>>,
    modules: Option<Res<crate::construction::ProceduralModuleRegistry>>,
    kits: Option<Res<super::equipment_kits::EquipmentKitBook>>,
) {
    let Some(reg) = reg else { return };
    // The harness activates its test scene after the catalog can already be loaded.
    let preview_active = scene
        .as_ref()
        .is_some_and(|s| matches!(s.0, crate::engine::TestScene::StudioPlot));
    let modules_changed = modules.as_ref().is_some_and(|m| m.is_changed())
        || kits.as_ref().is_some_and(|k| k.is_changed());
    if !reg.is_changed()
        && !modules_changed
        && book.revision != 0
        && book.preview_active == preview_active
    {
        return;
    }
    let mut next = StudioPackageBook {
        revision: book.revision + 1,
        preview_active,
        ..default()
    };
    let mut textures = Vec::new();
    // PK-9 finishes used by placed pieces, each loaded once into its own atlas slot.
    let mut finish_textures: BTreeMap<String, Option<RgbaImage>> = BTreeMap::new();
    // Baked sign panels by `sign_ref`, deduplicated across packages (one shared slot per content).
    let mut sign_textures: BTreeMap<String, RgbaImage> = BTreeMap::new();
    let preview = preview_active
        .then(|| std::env::var_os(crate::scenario::studio_plot::STUDIO_PLOT_ENV))
        .flatten()
        .and_then(|p| {
            let p = std::path::PathBuf::from(p);
            let v: Value = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
            Some((v["catalog_id"].as_str()?.to_owned(), p.parent()?.to_owned()))
        });
    let ids: BTreeSet<_> = reg.by_id.keys()
        .map(|id| crate::construction::building_definitions::studio_package_id(id)).collect();
    for id in ids {
        if id.is_empty()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
            || matches!(id, "." | "..")
        {
            continue;
        }
        let installed = Path::new("assets/buildings/studio").join(id);
        let draft = preview.as_ref().filter(|(k, p)| {
            crate::construction::building_definitions::studio_package_id(k) == id
                && p.join("building_bays.json").is_file()
        });
        let dir = draft.map_or(installed.as_path(), |(_, p)| p.as_path());
        if !dir.exists() {
            continue;
        }
        let (files, records, flat) = if draft.is_some() {
            (BTreeMap::new(), BTreeMap::new(), true)
        } else {
            match revision_plan(dir) {
                Ok(plan) => plan,
                Err(reason) => {
                    warn!("Studio {id}: {reason}; drawing engine geometry");
                    next.reports.insert(id.to_owned(), serde_json::json!({"package":"fallback","reason":reason}));
                    continue;
                }
            }
        };
        let mut resolved = resolve_id_revisions(
            dir,
            id,
            &files,
            records,
            flat,
            kits.as_deref(),
            modules.as_deref(),
            &mut finish_textures,
        );
        if !resolved.unavailable.is_empty() {
            next.unavailable.insert(id.to_owned(), resolved.unavailable);
        }
        next.prop_modules.extend(resolved.prop_modules);
        for (sign_ref, panel) in resolved.signs.drain(..) {
            sign_textures.entry(sign_ref).or_insert(panel);
        }
        for (n, texture) in resolved.albedos.drain(..) {
            textures.push((id.to_owned(), n, texture));
        }
        // The book must already hold this id's packages before `get_revision` can name a
        // withdrawn or recalled revision's substitute in the report.
        if !resolved.packages.is_empty() {
            next.packages.insert(id.to_owned(), resolved.packages);
        }
        for row in &mut resolved.summaries {
            if matches!(row["status"].as_str(), Some("withdrawn" | "recalled")) {
                let n = row["n"].as_u64().unwrap() as u32;
                row["substitute_revision"] = serde_json::json!(next.get_revision(id, n).map(|(substitute, _)| substitute));
            }
        }
        resolved.report["revisions"] = serde_json::json!(resolved.summaries);
        next.reports.insert(id.to_owned(), resolved.report);
    }
    // Finishes of buildings the engine draws itself.
    use crate::economy::logistics::orders::{fire_station::FIRE_STATION_CATALOG_ID, road_depot::ROAD_DEPOT_CATALOG_ID};
    if reg.by_id.keys().any(|id| id == FIRE_STATION_CATALOG_ID || id == ROAD_DEPOT_CATALOG_ID) {
        for id in super::layers::fire_station_look::FINISHES {
            finish_textures.entry(id.to_owned()).or_insert_with(|| load_finish(id));
        }
    }
    if !next.packages.is_empty() || !finish_textures.is_empty() {
        // Slot zero is white for legacy vertices with UV (0,0). Package albedos first, then
        // finishes, then baked sign panels (one shared slot per unique `sign_ref`).
        let finishes: Vec<(String, RgbaImage)> =
            finish_textures.into_iter().filter_map(|(id, tex)| Some((id, tex?))).collect();
        let signs: Vec<(String, RgbaImage)> = sign_textures.into_iter().collect();
        let (packages, finish_len, sign_len) = (textures.len(), finishes.len(), signs.len());
        let stride = ((1 + packages + finish_len + sign_len) as f32).sqrt().ceil() as u32;
        let side = stride * 128;
        let mut atlas = RgbaImage::from_pixel(side, side, image::Rgba([255; 4]));
        let profiles = finish_response::profiles();
        let mut response = finish_response::Atlas::new(side);
        let slot = |n: u32| {
            let (x, y) = (n % stride * 128, n / stride * 128);
            let uv = [(0, 127), (127, 127), (127, 0), (0, 0)].map(|(u, v)| {
                (Vec2::new((x + u) as f32, (y + v) as f32) + Vec2::splat(0.5)) / side as f32
            });
            (x, y, uv)
        };
        for (i, (id, revision, tex)) in textures.into_iter().enumerate() {
            let (x, y, uv) = slot(i as u32 + 1);
            imageops::replace(&mut atlas, &tex, x.into(), y.into());
            let package = next.packages.get_mut(&id).unwrap().get_mut(&revision).unwrap();
            package.uv = uv;
            if let Some(finish) = package.bays["wall_finish"].as_str() {
                finish_response::write_slot(&mut response, x, y, finish, &profiles);
            }
        }
        for (i, (id, tex)) in finishes.into_iter().enumerate() {
            let (x, y, uv) = slot((packages + i) as u32 + 1);
            imageops::replace(&mut atlas, &tex, x.into(), y.into());
            finish_response::write_slot(&mut response, x, y, &id, &profiles);
            next.finishes.insert(id, uv);
        }
        for (i, (sign_ref, panel)) in signs.into_iter().enumerate() {
            let (x, y, uv) = slot((1 + packages + finish_len + i) as u32);
            let panel = imageops::resize(&panel, 128, 128, imageops::FilterType::Triangle);
            imageops::replace(&mut atlas, &panel, x.into(), y.into());
            next.signs.insert(sign_ref, uv);
        }
        // Slot zero is untextured white. The companion map holds a linear
        // intensity ramp inside that slot. Legacy UV (0,0) stays black.
        next.atlas_side = side as f32;
        next.slot_means = Some(images.add(Image::new(
            Extent3d { width: stride, height: stride, depth_or_array_layers: 1 },
            TextureDimension::D2,
            slot_means(&atlas, stride).into_raw(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )));
        next.finish_response = response.upload(&mut images);
        let mut emission = RgbaImage::new(side, side);
        for x in 1..=126 {
            let level = (255 * x / 126) as u8;
            emission.put_pixel(x, 64, image::Rgba([level, level, level, 255]));
        }
        next.emission = Some(images.add(Image::new(
            Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            emission.into_raw(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        )));
        next.atlas = Some(images.add(Image::new(
            Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            atlas.into_raw(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )));
    }
    *book = next;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;
    use studio_pkg::revision_hash;

    #[test]
    fn wall_sections_reject_duplicate_buried_and_invalid_keys() {
        let cells = [bay(0, 0, 0, false), bay(1, 0, 1, false)];
        let row = serde_json::json!({"x":0,"y":0,"storey":0,"face":2,"style":"Blank"});
        let parse = |rows| parse_wall_sections(&serde_json::json!({"wall_sections": rows}), &cells);
        assert_eq!(parse(vec![row.clone()]).unwrap().len(), 1);
        assert!(parse(vec![row.clone(), row.clone()]).err().unwrap().contains("duplicate"));
        for (name, invalid) in [
            ("face", serde_json::json!(0)),
            ("storey", serde_json::json!(12)),
            ("x", serde_json::json!(2)),
            ("style", serde_json::json!("unknown")),
            ("material", serde_json::json!("no_such_studio_material")),
        ] {
            let mut bad = row.clone();
            bad[name] = invalid;
            assert!(parse(vec![bad]).err().unwrap().contains("invalid wall_sections row 0"));
        }
    }

    #[test]
    fn wall_sections_round_trip_style_and_material_and_validate_sign_ref() {
        let cells = [bay(0, 0, 0, false), bay(1, 0, 1, false)];
        let parse = |rows| parse_wall_sections(&serde_json::json!({"wall_sections": rows}), &cells);
        // Style and material land on the exact (x, y, storey, face) key, and a baked sign
        // reference is carried through (the facade counts it; there is no sign atlas to draw it).
        let parsed = parse(vec![serde_json::json!({
            "x": 0, "y": 0, "storey": 0, "face": 2,
            "style": "Ribbon", "material": "paint_oxide_red_01", "sign_ref": "sign_deadbeef"
        })]).unwrap();
        let row = parsed.get(&[0, 0, 0, 2]).unwrap();
        assert!(matches!(row.style, WallStyle::Ribbon));
        assert_eq!(row.material.as_deref(), Some("paint_oxide_red_01"));
        // An empty or oversized sign reference blocks the package as an invalid explicit row.
        for bad_sign in [String::new(), "x".repeat(129)] {
            let mut bad = serde_json::json!({"x": 0, "y": 0, "storey": 0, "face": 2, "style": "Blank"});
            bad["sign_ref"] = serde_json::Value::String(bad_sign.clone());
            assert!(parse(vec![bad]).err().unwrap().contains("invalid sign reference"), "{bad_sign:?}");
        }
        // Absent style and material inherit defaults without blocking.
        let inherited = parse(vec![serde_json::json!({"x": 0, "y": 0, "storey": 0, "face": 2})]).unwrap();
        let row = inherited.get(&[0, 0, 0, 2]).unwrap();
        assert!(matches!(row.style, WallStyle::Inherited));
        assert_eq!(row.material, None);
    }

    #[test]
    fn wall_sections_report_counts_sections_and_unsupported_signs() {
        let dir = temp_dir("studio-wall-signs");
        let id = "test.variant";
        let mut layout = serde_json::json!({
            "schema": "artist_bays_v1", "bay_m": 4, "storey_m": 3, "tile_m": 16,
            "width": 2, "depth": 2,
            "cells": [{"x": 0, "y": 0, "column": 0, "floors": 2, "bay_in_tile": [0, 0]}],
            "wall_sections": [
                {"x": 0, "y": 0, "storey": 0, "face": 0, "style": "Single", "sign_ref": "sign_cafe_01"},
                {"x": 0, "y": 0, "storey": 1, "face": 1, "style": "Blank"}
            ],
            "emission": {"lamp_row": 8, "maps": {}}
        });
        for (state, value) in [("powered", 255u8), ("brownout", 75u8), ("off", 0u8)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, 9, image::Rgb([value, 0, 0])).save(dir.join(&name)).unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        std::fs::write(dir.join("building_bays.json"), layout.to_string()).unwrap();
        let (files, records, flat) = revision_plan(&dir).unwrap();
        assert!(flat);
        let resolved = resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert_eq!(resolved.packages.len(), 1);
        assert_eq!(
            resolved.report["wall_sections"],
            serde_json::json!({"sections": 2, "textured": 0, "material_fallback": 0, "unsupported_signs": 1, "signs": 0})
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sign_panels_slice_the_baked_strip_by_sorted_ref_and_report_resolved_signs() {
        let dir = temp_dir("studio-sign-atlas");
        let id = "test.variant";
        // Two exposed faces on one 2-floor bay, each carrying a distinct baked sign.
        let mut layout = serde_json::json!({
            "schema": "artist_bays_v1", "bay_m": 4, "storey_m": 3, "tile_m": 16,
            "width": 2, "depth": 2,
            "cells": [{"x": 0, "y": 0, "column": 0, "floors": 2, "bay_in_tile": [0, 0]}],
            "wall_sections": [
                {"x": 0, "y": 0, "storey": 0, "face": 0, "style": "Single", "sign_ref": "sign_bbb"},
                {"x": 0, "y": 0, "storey": 0, "face": 2, "style": "Blank", "sign_ref": "sign_aaa"}
            ],
            "emission": {"lamp_row": 8, "maps": {}}
        });
        for (state, value) in [("powered", 255u8), ("brownout", 75u8), ("off", 0u8)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, 9, image::Rgb([value, 0, 0])).save(dir.join(&name)).unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        std::fs::write(dir.join("building_bays.json"), layout.to_string()).unwrap();
        // A 2-panel strip (229 x 23 each), ordered ascending by sign_ref: sign_aaa then sign_bbb.
        let mut strip = RgbaImage::from_pixel(229 * 2, 23, image::Rgba([16, 16, 16, 255]));
        for (i, px) in [(0usize, 7u8), (1, 200u8)] {
            imageops::replace(&mut strip, &RgbaImage::from_pixel(229, 23, image::Rgba([px, px, px, 255])), (i * 229) as i64, 0);
        }
        strip.save(dir.join("signs.png")).unwrap();

        let (_package, _albedo, signs) = StudioPackage::load(&dir).unwrap();
        let refs: Vec<&str> = signs.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(refs, vec!["sign_aaa", "sign_bbb"]);
        assert_eq!(signs[0].1.dimensions(), (229, 23));
        assert_ne!(signs[0].1, signs[1].1);

        // Both references have a panel, so the report resolves both and leaves none unsupported.
        let (files, records, flat) = revision_plan(&dir).unwrap();
        assert!(flat);
        let resolved = resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert_eq!(
            resolved.report["wall_sections"],
            serde_json::json!({"sections": 2, "textured": 0, "material_fallback": 0, "unsupported_signs": 0, "signs": 2})
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn revision_manifest_verifies_nested_files_and_excludes_its_own_bytes() {
        let dir = std::env::temp_dir().join(format!("studio-revision-hash-{}", std::process::id()));
        let revision = dir.join("rev_1");
        fs::create_dir_all(revision.join("nested")).unwrap();
        fs::write(revision.join("building_bays.json"), b"bays").unwrap();
        fs::write(revision.join("nested/finish"), b"finish").unwrap();
        let mut expected = Sha256::new();
        expected.update(b"building_bays.json\0baysnested/finish\0finish");
        let hash = format!("{:x}", expected.finalize());
        let manifest = serde_json::json!({"package_id":"test.variant","revision":1,"sha256":hash});
        fs::write(revision.join("manifest.json"), manifest.to_string()).unwrap();
        assert_eq!(revision_dirs(&dir).unwrap().get(&1), Some(&revision));
        assert_eq!(verify_revision(&revision, "test.variant", 1, None), Ok(hash));
        assert!(verify_revision(&revision, "other.variant", 1, None).is_err());
        fs::write(revision.join("nested/finish"), b"tampered").unwrap();
        assert!(verify_revision(&revision, "test.variant", 1, None).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pinned_look_resolves_profile_id_and_uses_only_a_fitting_fallback() {
        let id = "test.variant";
        let profile = "test.variant-p2";
        let bounds = (IVec2::new(4, 5), UVec2::new(2, 1));
        let mut book = StudioPackageBook::default();
        book.packages.insert(id.into(), BTreeMap::from([
            (1, posed(UVec2::new(5, 4), |_, _| true)),
            (2, posed(UVec2::new(6, 4), |_, _| true)),
            (4, posed(UVec2::new(7, 4), |_, _| true)),
        ]));
        let selected = |book: &StudioPackageBook, requested| {
            book.site_package(profile, Some(requested), bounds, bounds, 0).map(|(pkg, origin)| (pkg.size.x, origin))
        };
        assert_eq!(selected(&book, 1), Some((5, bounds.0.as_vec2())));
        assert_eq!(selected(&book, 99), Some((7, bounds.0.as_vec2())));
        assert!(book.site_package(profile, Some(99), bounds, bounds, 1).is_none());
        let withdraw = |book: &mut StudioPackageBook, n| {
            book.packages.get_mut(id).unwrap().remove(&n);
            book.unavailable.entry(id.into()).or_default().insert(n, RevisionRecord {
                revision: n, status: "withdrawn".into(), reason: Some("bad finish".into()),
                sha256: None, fix_revision: None,
            });
        };
        withdraw(&mut book, 2);
        assert_eq!(selected(&book, 2), Some((5, bounds.0.as_vec2())));
        withdraw(&mut book, 1);
        assert_eq!(selected(&book, 1), Some((7, bounds.0.as_vec2())));
    }

    #[test]
    fn withdrawn_oldest_resolves_to_the_newest_working_revision() {
        // A site pinned to revision 1 keeps its saved definition id (and so its power profile);
        // only the look follows the pin. When revision 1 is withdrawn, the nearest working art is
        // the newest published revision 2 — not engine geometry.
        let id = "test.variant";
        let bounds = (IVec2::new(4, 5), UVec2::new(2, 1));
        let mut book = StudioPackageBook::default();
        book.packages.insert(id.into(), BTreeMap::from([
            (1, posed(UVec2::new(5, 4), |_, _| true)),
            (2, posed(UVec2::new(6, 4), |_, _| true)),
        ]));
        let selected = |book: &StudioPackageBook, requested| {
            book.site_package(id, Some(requested), bounds, bounds, 0).map(|(pkg, _)| pkg.size.x)
        };
        // Both revisions draw themselves while they work.
        assert_eq!(selected(&book, 1), Some(5));
        assert_eq!(selected(&book, 2), Some(6));
        // Withdraw the oldest revision: a site pinned to revision 1 now draws revision 2.
        book.packages.get_mut(id).unwrap().remove(&1);
        book.unavailable.entry(id.into()).or_default().insert(1, RevisionRecord {
            revision: 1, status: "withdrawn".into(), reason: Some("bad finish".into()),
            sha256: None, fix_revision: None,
        });
        assert_eq!(selected(&book, 1), Some(6));
        assert_eq!(selected(&book, 2), Some(6));
    }

    /// One package id's directory under a unique temp path.
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn numeric_only_legacy_revision_remains_unavailable_for_art() {
        let dir = temp_dir("numeric-only-art");
        let id = "fixture";
        write_package_files(&dir, 1);
        let revision = dir.join("rev_1");
        std::fs::create_dir(&revision).unwrap();
        std::fs::write(revision.join("sim_profile.json"),
            b"{\"schema\":\"sim_profile_v1\",\"equipment_power\":39.0,\"equipment_workers\":24}").unwrap();
        let (files, records, flat) = revision_plan(&dir).unwrap();
        let resolved = resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert!(resolved.packages.is_empty());
        assert_eq!(resolved.unavailable[&1].status, "invalid");
        assert_eq!(resolved.report["reason"], "numeric-only legacy revision; no published art");
        assert_eq!(resolved.summaries[0]["status"], "invalid");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A minimal 1x1 package (no `manifest.json`): `building_bays.json` plus the three emission
    /// masks. Used for both `rev_<n>/` folders and the legacy flat-folder test.
    fn write_package_files(dir: &Path, floors: u32) {
        std::fs::create_dir_all(dir).unwrap();
        let mut layout = serde_json::json!({
            "schema": "artist_bays_v1", "bay_m": 4, "storey_m": 3, "tile_m": 16,
            "width": 2, "depth": 2,
            "cells": [{"x": 0, "y": 0, "column": 0, "floors": floors, "bay_in_tile": [0, 0]}],
            "emission": {"lamp_row": floors * 4, "maps": {}}
        });
        for (state, value) in [("powered", 255u8), ("brownout", 75u8), ("off", 0u8)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, floors * 4 + 1, image::Rgb([value, 0, 0]))
                .save(dir.join(&name))
                .unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        std::fs::write(dir.join("building_bays.json"), layout.to_string()).unwrap();
    }

    /// Write `rev_<n>/` package files plus a manifest whose `sha256` matches the folder content,
    /// and return that hash.
    fn write_revision(dir: &Path, id: &str, n: u32, floors: u32) -> String {
        write_package_files(dir, floors);
        let hash = revision_hash(dir).unwrap();
        let manifest = serde_json::json!({"package_id": id, "revision": n, "sha256": hash});
        std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        hash
    }

    #[test]
    fn two_revisions_load_the_newest_and_report_both_hashes() {
        let dir = temp_dir("studio-revs-two");
        let id = "test.variant";
        let hash1 = write_revision(&dir.join("rev_1"), id, 1, 2);
        let hash2 = write_revision(&dir.join("rev_2"), id, 2, 3);
        assert_ne!(hash1, hash2, "distinct revisions carry distinct content hashes");
        let (files, records, flat) = revision_plan(&dir).unwrap();
        assert!(!flat);
        assert_eq!(files.len(), 2);
        let resolved =
            resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert_eq!(resolved.packages.len(), 2);
        // The report names the newest revision and every summary carries its own hash.
        assert_eq!(resolved.report["revision"], serde_json::json!(2));
        assert_eq!(resolved.report["sha256"], serde_json::json!(hash2));
        let hashes: Vec<String> = resolved
            .summaries
            .iter()
            .map(|row| row["sha256"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(hashes, vec![hash1.clone(), hash2.clone()]);
        // A book folded from the load selects the newest published revision.
        let mut book = StudioPackageBook::default();
        book.packages.insert(id.into(), resolved.packages);
        assert_eq!(book.get(id).map(|(n, _)| n), Some(2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bad_hash_skips_revision_and_falls_back_to_the_previous_one() {
        let dir = temp_dir("studio-revs-badhash");
        let id = "test.variant";
        let hash1 = write_revision(&dir.join("rev_1"), id, 1, 2);
        write_revision(&dir.join("rev_2"), id, 2, 3);
        // Tamper with a revision-2 file so its content no longer matches the manifest hash.
        std::fs::write(dir.join("rev_2/emission_off.png"), b"tampered").unwrap();
        let (files, records, flat) = revision_plan(&dir).unwrap();
        let resolved =
            resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        // Revision 2 is skipped with a reason; only revision 1 loads.
        assert_eq!(resolved.packages.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert_eq!(resolved.report["revision"], serde_json::json!(1));
        assert_eq!(resolved.unavailable[&2].status, "invalid");
        assert!(resolved.unavailable[&2]
            .reason
            .as_deref()
            .unwrap()
            .contains("SHA-256 mismatch"));
        let mut book = StudioPackageBook::default();
        book.packages.insert(id.into(), resolved.packages);
        book.unavailable.insert(id.into(), resolved.unavailable);
        assert_eq!(book.get(id).map(|(n, _)| n), Some(1));
        assert_eq!(book.get_revision(id, 2).map(|(n, _)| n), Some(1));
        // The published summary still names revision 1 with its own hash.
        assert_eq!(resolved.summaries[0]["sha256"], serde_json::json!(hash1));
        assert_eq!(resolved.summaries[1]["status"], serde_json::json!("invalid"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn withdrawn_newest_makes_get_return_the_earlier_revision() {
        let dir = temp_dir("studio-revs-withdrawn");
        let id = "test.variant";
        let hash1 = write_revision(&dir.join("rev_1"), id, 1, 2);
        let hash2 = write_revision(&dir.join("rev_2"), id, 2, 3);
        std::fs::write(
            dir.join("revisions.json"),
            serde_json::json!({
                "revisions": [{
                    "revision": 2, "sha256": hash2, "status": "withdrawn",
                    "reason": "broken mesh", "fix_revision": null
                }]
            })
            .to_string(),
        )
        .unwrap();
        let (files, records, flat) = revision_plan(&dir).unwrap();
        assert!(!flat);
        assert!(records.contains_key(&2));
        let resolved =
            resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert_eq!(resolved.packages.keys().copied().collect::<Vec<_>>(), vec![1]);
        let mut book = StudioPackageBook::default();
        book.packages.insert(id.into(), resolved.packages);
        book.unavailable.insert(id.into(), resolved.unavailable);
        // The newest (withdrawn) revision is skipped, so `get` and a pinned `get_revision` both
        // resolve to the earlier published revision.
        assert_eq!(book.get(id).map(|(n, _)| n), Some(1));
        assert_eq!(book.get_revision(id, 2).map(|(n, _)| n), Some(1));
        assert_eq!(resolved.summaries[0]["sha256"], serde_json::json!(hash1));
        assert_eq!(resolved.summaries[1]["status"], serde_json::json!("withdrawn"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_flat_folder_loads_as_revision_1() {
        let dir = temp_dir("studio-revs-flat");
        let id = "test.variant";
        write_package_files(&dir, 2);
        let (files, records, flat) = revision_plan(&dir).unwrap();
        assert!(flat, "a folder with building_bays.json and no rev_* is legacy");
        assert!(files.is_empty());
        assert!(records.is_empty());
        let resolved =
            resolve_id_revisions(&dir, id, &files, records, flat, None, None, &mut BTreeMap::new());
        assert_eq!(resolved.packages.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert_eq!(resolved.report["revision"], serde_json::json!(1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn studio_package_accepts_twelve_floors_and_rejects_bad_masks() {
        let dir = std::env::temp_dir().join(format!(
            "studio-bays-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut layout = serde_json::json!({
            "schema":"artist_bays_v1", "bay_m":4,"storey_m":3,"tile_m":16,
            "width":6,"depth":4,
            "cells":[{"x":5,"y":3,"column":0,"floors":12,"bay_in_tile":[1,3]}],
            "emission":{"lamp_row":48,"maps":{}}
        });
        for (state, value) in [("powered", 255), ("brownout", 75), ("off", 0)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, 49, image::Rgb([value, 0, 0]))
                .save(dir.join(&name))
                .unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        let path = dir.join("building_bays.json");
        std::fs::write(&path, layout.to_string()).unwrap();
        let (package, texture, _signs) = StudioPackage::load(&dir).unwrap();
        assert!(texture.is_none());
        assert!(package.yard.is_empty(), "absent yard means all ground");
        // Yard on a building bay / unknown fill rejects the package; a valid pool loads.
        for (cells, ok) in [
            (serde_json::json!([[5, 3, "grass"]]), false),
            (serde_json::json!([[0, 0, "lava"]]), false),
            (serde_json::json!([[0, 0, "pool"], [1, 0, "ground"]]), true),
        ] {
            layout["yard"] = serde_json::json!({"seed": 7, "cells": cells});
            std::fs::write(&path, layout.to_string()).unwrap();
            let loaded = StudioPackage::load(&dir);
            assert_eq!(loaded.is_ok(), ok, "{cells}");
            if let Ok((p, _, _)) = loaded {
                assert_eq!(p.yard_seed, 7);
                assert_eq!(
                    p.yard,
                    vec![YardCell { x: 0, y: 0, fill: YardFill::Pool, tree: false }]
                );
            }
        }
        layout.as_object_mut().unwrap().remove("yard");
        std::fs::write(&path, layout.to_string()).unwrap();
        assert_eq!(package.masks[1].get_pixel(0, 47)[0], 75);
        assert_eq!(
            package.local_point(5.5, 3.5, 1, false),
            Vec2::new(0.125, 1.375)
        );
        assert_eq!(
            package.local_point(5.5, 3.5, 0, true),
            Vec2::new(0.625, 0.875)
        );
        RgbImage::new(2, 49)
            .save(dir.join("emission_off.png"))
            .unwrap();
        assert!(StudioPackage::load(&dir).is_err());
        layout["cells"][0]["floors"] = Value::from(13);
        std::fs::write(&path, layout.to_string()).unwrap();
        assert!(StudioPackage::load(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn bay(x: u32, y: u32, column: u32, door: bool) -> Bay {
        serde_json::from_value(serde_json::json!({
            "x": x, "y": y, "column": column, "floors": 2, "bay_in_tile": [x % 4, y % 4],
            "entrance_face": if door { Some(1) } else { None },
            "door_hint": if door { Some("door_shop") } else { None },
        }))
        .unwrap()
    }

    #[test]
    fn yard_rejects_bad_cells_and_keeps_trees_off_doors() {
        let size = UVec2::new(8, 8);
        // Ring of bays on the street row, with a door in the middle of the front.
        let cells: Vec<Bay> = (0..8).map(|x| bay(x, 7, x, x == 4)).collect();
        let doors = crate::construction::studio_entrance::DoorLayout::new(size, vec![(4, 4, 1)]);
        let parse = |v: Value| parse_yard(&v, size, &cells, &doors);
        assert_eq!(parse(Value::Null).unwrap(), (0, Vec::new()));
        for bad in [
            serde_json::json!({"seed": 1, "cells": [[8, 0, "grass"]]}),
            serde_json::json!({"seed": 1, "cells": [[0, 7, "grass"]]}),
            serde_json::json!({"seed": 1, "cells": [[0, 0, "grass"], [0, 0, "paved"]]}),
            serde_json::json!({"seed": 1, "cells": [[0, 0, "moss"]]}),
            serde_json::json!({"seed": -1, "cells": []}),
            serde_json::json!({"seed": 1, "cells": [[0, 0]]}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
        let all: Vec<_> = (0..8)
            .flat_map(|x| (0..7).map(move |y| serde_json::json!([x, y, "trees"])))
            .collect();
        let (seed, yard) = parse(serde_json::json!({"seed": 42, "cells": all})).unwrap();
        assert_eq!(seed, 42);
        assert_eq!(yard.len(), 56);
        assert!(yard.iter().all(|c| c.fill == YardFill::Trees));
        let planted = yard.iter().filter(|c| c.tree).count();
        assert!((10..=46).contains(&planted), "about one tree per two bays, got {planted}");
        assert!(yard
            .iter()
            .filter(|c| c.tree)
            .all(|c| c.x.abs_diff(4) > 1 || c.y < 6));
        // Deterministic for a seed.
        let (_, again) = parse(serde_json::json!({"seed": 42, "cells": all})).unwrap();
        assert_eq!(yard, again);
    }

    fn module(id: &str, tier: crate::construction::procedural::DevelopmentTier) -> crate::construction::ProceduralModuleEntry {
        crate::construction::ProceduralModuleEntry {
            module_id: id.into(),
            job_id: format!("{id}_run001"),
            category: "prop".into(),
            glb_path: String::new(),
            glb_asset: String::new(),
            grid_units: (1, 1),
            style_tags: Vec::new(),
            batch_id: String::new(),
            development_tier: tier,
            pbr_status: String::new(),
            stylepack_visible: true,
            replaced_by: None,
            archetype: "module_prop".into(),
            style_pack: String::new(),
            snap: "roof_ridge".into(),
            material_profile: "steel_panel_01".into(),
            palette_family: String::new(),
            palette_variation_count: 0,
            default_variation_id: String::new(),
        }
    }

    #[test]
    fn prop_hints_map_to_kinds_and_resolve_through_the_registry() {
        for (hint, kind) in [
            ("stack_chimney_1u", PropKind::Smokestack),
            ("prop_vent", PropKind::Vent),
            ("prop_tank", PropKind::Tank),
            ("prop_transformer", PropKind::Transformer),
            ("prop_ac", PropKind::Ac),
            ("Smokestack", PropKind::Smokestack),
            ("AC", PropKind::Ac),
            ("prop_satellite_dish", PropKind::Generic),
        ] {
            assert_eq!(PropKind::from_hint(hint), kind, "{hint}");
        }
        use crate::construction::procedural::DevelopmentTier;
        let mut reg = crate::construction::ProceduralModuleRegistry::default();
        reg.entries = vec![
            module("prop_tank", DevelopmentTier::Production),
            module("prop_vent", DevelopmentTier::Smoke),
        ];
        assert_eq!(
            resolve_prop_module("prop_tank", &reg),
            Some(PropModule { module_id: "prop_tank".into(), rgb: Some([0.6, 0.62, 0.64]) })
        );
        // Smoke-tier and unknown rows fall back to the proxy look.
        assert_eq!(resolve_prop_module("prop_vent", &reg), None);
        assert_eq!(resolve_prop_module("prop_ac", &reg), None);
        // The shipped index carries every hint the Studio exporter writes.
        let shipped = crate::construction::load_procedural_module_registry();
        for hint in ["stack_chimney_1u", "prop_vent", "prop_tank", "prop_transformer", "prop_ac"] {
            assert!(resolve_prop_module(hint, &shipped).is_some(), "{hint}");
        }
    }

    #[test]
    fn props_read_hints_and_skip_entrance_bays() {
        let size = UVec2::new(8, 8);
        let mut cells: Vec<Bay> = (0..8).map(|x| bay(x, 7, x, x == 1)).collect();
        cells.push(bay(2, 2, 8, false));
        for c in &mut cells {
            c.prop_hint = Some("prop_vent".into());
        }
        cells[3].prop_hint = Some(String::new());
        let package = StudioPackage {
            bays: Value::Null,
            cells,
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(size, vec![(5, 5, 2)]),
            size,
            masks: std::array::from_fn(|_| RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: BTreeMap::new(),
        };
        let at: Vec<_> = package.props().map(|(b, h)| (b.x, b.y, h)).collect();
        // x=1 hinted door, x=3 empty hint, x=5..6 street door span.
        assert_eq!(
            at,
            vec![(0, 7, "prop_vent"), (2, 7, "prop_vent"), (4, 7, "prop_vent"), (7, 7, "prop_vent"), (2, 2, "prop_vent")]
        );
        let parsed: Bay = serde_json::from_value(serde_json::json!({
            "x": 0, "y": 0, "column": 0, "floors": 1, "bay_in_tile": [0, 0], "prop_hint": "prop_ac"
        }))
        .unwrap();
        assert_eq!(parsed.prop_hint.as_deref(), Some("prop_ac"));
    }

    #[test]
    fn exported_outlets_keep_valid_rows_and_skip_invalid() {
        let dir = std::env::temp_dir().join(format!(
            "studio-outlets-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut layout = serde_json::json!({
            "schema":"artist_bays_v1", "bay_m":4,"storey_m":3,"tile_m":16,
            "width":6,"depth":4,
            "cells":[{"x":5,"y":3,"column":0,"floors":12,"bay_in_tile":[1,3]}],
            "emission":{"lamp_row":48,"maps":{}}
        });
        for (state, value) in [("powered", 255), ("brownout", 75), ("off", 0)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, 49, image::Rgb([value, 0, 0]))
                .save(dir.join(&name))
                .unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        let path = dir.join("building_bays.json");
        std::fs::write(&path, layout.to_string()).unwrap();
        let (absent, _, _) = StudioPackage::load(&dir).unwrap();
        assert!(absent.outlets.is_none());

        layout["outlets"] = serde_json::json!([]);
        std::fs::write(&path, layout.to_string()).unwrap();
        let (empty, _, _) = StudioPackage::load(&dir).unwrap();
        assert_eq!(empty.outlets.as_deref(), Some(&[][..]));

        layout["outlets"] = serde_json::json!([
            {"outlet_id":"stack_smoke_05_03","kind":"stack_smoke","local_m":[22.0,36.0,14.0],"particles_per_s":8.0},
            {"outlet_id":"bad","kind":"unknown","local_m":[22.0,36.0,14.0],"particles_per_s":8.0},
            {"outlet_id":"off","kind":"pipe_steam","local_m":[2.0,3.0,2.0],"particles_per_s":4.0}
        ]);
        std::fs::write(&path, layout.to_string()).unwrap();
        let (package, _, _) = StudioPackage::load(&dir).unwrap();
        let outlets = package.outlets.as_ref().unwrap();
        assert_eq!(outlets.len(), 1);
        assert_eq!(outlets[0].id, "stack_smoke_05_03");
        assert_eq!(outlets[0].local_m, [22.0, 36.0, 14.0]);
        assert_eq!(
            package.local_point(outlets[0].local_m[0] / 4.0, outlets[0].local_m[2] / 4.0, 0, false),
            Vec2::new(1.375, 0.875)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn placed_kit_pieces_fill_missing_flare_fan_and_heater_flame() {
        let dir = std::env::temp_dir().join(format!(
            "studio-kit-outlets-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut layout = serde_json::json!({
            "schema":"artist_bays_v1", "bay_m":4,"storey_m":3,"tile_m":16,
            "width":8,"depth":8,
            "cells":[{"x":7,"y":7,"column":0,"floors":1,"bay_in_tile":[3,3]}],
            "equipment": [
                {"piece_id":"flare_stack","x":0,"y":0,"turn":0},
                {"piece_id":"cooling_cells","x":2,"y":0,"turn":0},
                {"piece_id":"fired_heater","x":5,"y":0,"turn":0}
            ],
            "outlets": [],
            "emission":{"lamp_row":4,"maps":{}}
        });
        for (state, value) in [("powered", 255), ("brownout", 75), ("off", 0)] {
            let name = format!("emission_{state}.png");
            RgbImage::from_pixel(1, 5, image::Rgb([value, 0, 0])).save(dir.join(&name)).unwrap();
            layout["emission"]["maps"][state] = Value::String(name);
        }
        std::fs::write(dir.join("building_bays.json"), layout.to_string()).unwrap();
        let (mut package, _, _) = StudioPackage::load(&dir).unwrap();
        assert_eq!(package.outlets.as_deref(), Some(&[][..]));
        let kits = super::super::equipment_kits::EquipmentKitBook::load_default();
        assert_eq!(package.resolve_equipment(&kits), (3, 0));
        let outlets = package.outlets.as_ref().unwrap();
        assert!(outlets.iter().any(|o| o.id == "flare_stack_00_00_flare" && o.kind == "flare"));
        assert_eq!(outlets.iter().filter(|o| o.id.starts_with("cooling_cells_02_00_fan")).count(), 4);
        assert!(outlets.iter().any(|o| o.id == "fired_heater_05_00_firebox" && o.kind == "flare"));
        assert!(outlets.iter().any(|o| o.id == "fired_heater_05_00_stack" && o.kind == "stack_smoke"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn connectors_parse_keep_valid_rows_and_report_read_and_skipped() {
        let size = UVec2::new(6, 4);
        let bays = serde_json::json!({"equipment": [
            {"instance_id": "first", "piece_id": "reactor_stirred", "x": 2, "y": 2, "turn": 1},
            {"instance_id": "last", "piece_id": "reactor_stirred", "x": 5, "y": 2, "turn": 0}
        ], "connectors": [
            {"kind": "PipeRack", "tier": 1, "points": [[0.0, 0.0], [5.0, 0.0]]},
            {"kind": "no_such_kind", "tier": 0, "points": [[0.0, 0.0], [1.0, 0.0]]},
            {"kind": "PipeRun", "tier": 9, "points": [[0.0, 0.0], [1.0, 0.0]]},
            {"kind": "Cable", "tier": 0, "points": [[0.0, 0.0]]},
            {"kind": "Conveyor", "tier": 0, "points": [[0.0, 0.0], [9.0, 0.0]]},
            {"kind": "RailSpur", "tier": 0, "points": [[0.0, 0.0], [0.0, 3.0]]}
        ]});
        let rows = parse_connectors(&bays, size);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, "PipeRack");
        assert_eq!(rows[0].tier, 1);
        assert_eq!(rows[1].kind, "RailSpur");
        assert_eq!(connector_report(&bays, size), serde_json::json!({"read": 2, "skipped": 4}));
        // Absent key reports "absent"; a present key with only bad rows reports all-skipped.
        assert_eq!(connector_report(&serde_json::json!({}), size), serde_json::json!("absent"));
        let bad = serde_json::json!({"connectors": [{"kind": "PipeRun", "tier": 0, "points": [[0.0, 0.0]]}]});
        assert_eq!(connector_report(&bad, size), serde_json::json!({"read": 0, "skipped": 1}));
    }

    #[test]
    fn pinned_connectors_check_rotated_placement_and_ordered_port_semantics() {
        use crate::construction::studio_entrance::EquipmentPortDirection::{Input, Output};
        let kits = super::super::equipment_kits::EquipmentKitBook::load_default();
        let mut piece = kits.pieces["reactor_stirred"].clone();
        piece.ports.iter_mut().find(|p| p.id == "feed").unwrap().direction = Input;
        piece.ports.iter_mut().find(|p| p.id == "out").unwrap().direction = Output;
        let mut placed = [
            PlacedPiece { piece: piece.clone(), x: 2, y: 2, turn: 1, material: None, instance_id: Some("first".into()) },
            PlacedPiece { piece, x: 5, y: 2, turn: 0, material: None, instance_id: Some("last".into()) },
        ];
        let size = UVec2::new(8, 6);
        let bays = serde_json::json!({"equipment": [
            {"piece_id": "reactor_stirred", "x": 2, "y": 2, "turn": 1, "instance_id": "first"},
            {"piece_id": "reactor_stirred", "x": 5, "y": 2, "turn": 0, "instance_id": "last"}
        ], "connectors": [
            {"kind": "PipeRun", "tier": 1, "points": [[3.0, 2.5], [5.0, 2.5]], "pins": [
                {"instance_id": "first", "piece_id": "reactor_stirred", "port_id": "out"},
                {"instance_id": "last", "piece_id": "reactor_stirred", "port_id": "feed"}
            ]}
        ]});
        assert!(check_placed_connector_pins(&bays, size, &placed).is_ok());
        let mut reversed = bays.clone();
        let row = &mut reversed["connectors"][0];
        row["points"].as_array_mut().unwrap().reverse();
        row["pins"].as_array_mut().unwrap().reverse();
        assert!(check_placed_connector_pins(&reversed, size, &placed).unwrap_err().contains("directions"));
        assert!(check_placed_connector_pins(&bays, size, &placed[..1]).unwrap_err().contains("placement"));
        placed[1].turn = 1;
        assert!(check_placed_connector_pins(&bays, size, &placed).unwrap_err().contains("no longer snapped"));
    }

    // ---- D3 Pose: quarter turns transform area corners, directions and ports once ----

    fn posed(size: UVec2, built: impl Fn(u32, u32) -> bool) -> StudioPackage {
        let mut cells = Vec::new();
        for y in 0..size.y {
            for x in 0..size.x {
                if built(x, y) {
                    let n = cells.len() as u32;
                    cells.push(bay(x, y, n, false));
                }
            }
        }
        StudioPackage {
            bays: Value::Null,
            cells,
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(size, Vec::new()),
            size,
            masks: std::array::from_fn(|_| RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: BTreeMap::new(),
        }
    }

    /// Tile mask of the package (tile occupied when any bay in it is built).
    fn mask_of(pkg: &StudioPackage) -> crate::construction::FootprintMatrix {
        let (w, d) = (pkg.size.x.div_ceil(4), pkg.size.y.div_ceil(4));
        let mut m = crate::construction::FootprintMatrix::from_size(w, d, false);
        let pad = crate::construction::studio_entrance::rear_pad_bays(pkg.size.y);
        for c in &pkg.cells {
            m.cells[(((c.y + pad) / 4) * w + c.x / 4) as usize] = 1;
        }
        m
    }

    fn quarter(v: Vec2, turns: u8) -> Vec2 {
        (0..turns).fold(v, |v, _| Vec2::new(-v.y, v.x))
    }

    /// Every built bay lands in the tile the commit snapshot occupies for that turn; area corners
    /// stay in the rotated padded envelope; a +x step turns exactly `turns` quarter turns; a kit
    /// port lands inside its piece's posed rectangle.
    fn assert_pose(pkg: &StudioPackage, label: &str) {
        let mask = mask_of(pkg);
        let spec = crate::construction::studio_entrance::EquipmentSpec {
            piece_id: "tank".into(),
            footprint_bays: (1, 3),
            mount: crate::construction::studio_entrance::EquipmentMount::Ground,
            ports: vec![crate::construction::studio_entrance::EquipmentPortSpec { id: "fill".into(), local_m: (2.0, 0.0, 2.0), ..Default::default() }],
        };
        for turns in 0..4u8 {
            let snap = crate::construction::parametric_placement_snapshot(
                &mask,
                crate::construction::BuildingFamily::Industry,
                crate::strategic::BuildSiteTile { x: 0, z: 0 },
                turns,
                false,
                None,
            );
            let occupied: std::collections::HashSet<IVec2> = snap.weights.iter().map(|(t, _)| *t).collect();
            let drawn: std::collections::HashSet<IVec2> = pkg
                .cells
                .iter()
                .map(|c| pkg.local_point(c.x as f32 + 0.5, c.y as f32 + 0.5, turns, false).floor().as_ivec2())
                .collect();
            assert_eq!(drawn, occupied, "{label} turn {turns}: drawn tiles vs commit mask");
            let env = if turns % 2 == 0 { Vec2::new(mask.width as f32, mask.depth as f32) } else { Vec2::new(mask.depth as f32, mask.width as f32) };
            for (x, y) in [(0., 0.), (pkg.size.x as f32, 0.), (pkg.size.x as f32, pkg.size.y as f32), (0., pkg.size.y as f32)] {
                let p = pkg.local_point(x, y, turns, false);
                assert!(p.x >= -1e-5 && p.y >= -1e-5 && p.x <= env.x + 1e-5 && p.y <= env.y + 1e-5, "{label} turn {turns}: corner ({x},{y}) -> {p}");
            }
            let o = pkg.local_point(1.0, 1.0, turns, false);
            let step_x = pkg.local_point(2.0, 1.0, turns, false) - o;
            let step_y = pkg.local_point(1.0, 2.0, turns, false) - o;
            assert!((step_x - quarter(Vec2::new(0.25, 0.), turns)).length() < 1e-5, "{label} turn {turns}: +x {step_x}");
            assert!((step_y - quarter(Vec2::new(0., 0.25), turns)).length() < 1e-5, "{label} turn {turns}: +y {step_y}");
            // A tank turned `piece_turn` at bay (0, 0): its port, posed by the piece then the
            // package, lies inside the posed piece rectangle (one transform each, never twice).
            for piece_turn in 0..4u8 {
                let (w, d) = spec.footprint(piece_turn);
                let (px, py) = spec.rotate_local(2.0, 0.0, piece_turn);
                let port = pkg.local_point(px / 4.0, py / 4.0, turns, false);
                let a = pkg.local_point(0.0, 0.0, turns, false);
                let b = pkg.local_point(w as f32, d as f32, turns, false);
                let (lo, hi) = (a.min(b), a.max(b));
                assert!(port.x >= lo.x - 1e-5 && port.y >= lo.y - 1e-5 && port.x <= hi.x + 1e-5 && port.y <= hi.y + 1e-5,
                    "{label} turn {turns} piece turn {piece_turn}: port {port} outside {lo}..{hi}");
            }
        }
    }

    #[test]
    fn pose_asymmetric_partial_tile_variant_maps_bays_corners_directions_and_ports_once() {
        // 6 x 5 bays (rear-padded to 8 x 8 -> 2 x 2 tiles): an L with tile (1, 0) empty.
        let pkg = posed(UVec2::new(6, 5), |x, y| x < 2 || y == 4);
        assert_eq!(mask_of(&pkg).cells, vec![1, 0, 1, 1]);
        assert_pose(&pkg, "6x5 partial");
    }

    #[test]
    fn pose_exact_size_variant_maps_bays_corners_directions_and_ports_once() {
        // 8 x 4 bays = 2 x 1 tiles exactly; asymmetric built pattern inside.
        let pkg = posed(UVec2::new(8, 4), |x, y| x < 3 || y == 3);
        assert_eq!(mask_of(&pkg).cells, vec![1, 1]);
        assert_pose(&pkg, "8x4 exact");
        // Exact size: the area corners land exactly on the rotated envelope corners.
        for turns in 0..4u8 {
            let corners: Vec<Vec2> = [(0., 0.), (8., 0.), (8., 4.), (0., 4.)]
                .into_iter()
                .map(|(x, y)| pkg.local_point(x, y, turns, false))
                .collect();
            let env = if turns % 2 == 0 { Vec2::new(2., 1.) } else { Vec2::new(1., 2.) };
            for c in [Vec2::ZERO, Vec2::new(env.x, 0.), env, Vec2::new(0., env.y)] {
                assert!(corners.iter().any(|p| (*p - c).length() < 1e-5), "turn {turns}: corner {c} missing in {corners:?}");
            }
        }
    }

    /// A canonical package (lot 6 x 5 padded at the rear to 8 x 8, every bay key shifted +3 in
    /// y) and the unpadded draft draw doors, equipment, outlets and yard at identical world
    /// positions at every turn, and both load.
    #[test]
    fn padded_canonical_package_keeps_doors_equipment_outlets_and_yard_together() {
        let shift = 3u32;
        let raw = |dy: u32, width: u32, depth: u32| {
            let built = |x: u32, y: u32| x < 2 || y == 4;
            let mut cells = Vec::new();
            for y in 0..5u32 {
                for x in 0..6u32 {
                    if built(x, y) {
                        let n = cells.len() as u32;
                        let door = x == 1 && y == 4;
                        cells.push(serde_json::json!({
                            "x": x, "y": y + dy, "column": n, "floors": 2, "bay_in_tile": [x % 4, (y + dy) % 4],
                            "entrance_face": if door { Some(1) } else { None },
                            "door_hint": if door { Some("door_shop") } else { None },
                        }));
                    }
                }
            }
            serde_json::json!({
                "schema": "artist_bays_v1", "bay_m": 4, "storey_m": 3, "tile_m": 16,
                "width": width, "depth": depth, "cells": cells,
                "entrance_review": {"span": 1},
                "equipment": [{"piece_id": "bullet_tank", "x": 3, "y": 1 + dy, "turn": 1}],
                "outlets": [{"outlet_id": format!("bullet_tank_03_{:02}_vent", 1 + dy), "kind": "vent_heat", "local_m": [14.0, 2.0, 6.0 + 4.0 * dy as f32], "particles_per_s": 2.0}],
                "yard": {"seed": 5, "cells": [[4, 2 + dy, "paved"]]},
                "emission": {"lamp_row": 8, "maps": {}}
            })
        };
        let dir = std::env::temp_dir().join(format!(
            "studio-padded-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let kits = super::super::equipment_kits::EquipmentKitBook::load_default();
        let mut loaded = Vec::new();
        for (label, dy, w, d) in [("exact", 0u32, 6u32, 5u32), ("padded", shift, 8, 8)] {
            let sub = dir.join(label);
            std::fs::create_dir_all(&sub).unwrap();
            let mut layout = raw(dy, w, d);
            let n = layout["cells"].as_array().unwrap().len() as u32;
            for state in ["powered", "brownout", "off"] {
                let name = format!("emission_{state}.png");
                RgbImage::new(n, 9).save(sub.join(&name)).unwrap();
                layout["emission"]["maps"][state] = Value::String(name);
            }
            std::fs::write(sub.join("building_bays.json"), layout.to_string()).unwrap();
            let (mut pkg, _, _) = StudioPackage::load(&sub).unwrap_or_else(|e| panic!("{label}: {e}"));
            assert_eq!(pkg.resolve_equipment(&kits), (1, 0), "{label}: tank resolves");
            assert_eq!(pkg.outlets.as_ref().map(Vec::len), Some(1), "{label}: outlet kept");
            assert_eq!(pkg.doors.spans, vec![(1, 1, 1)], "{label}: street door");
            loaded.push(pkg);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        let (exact, padded) = (&loaded[0], &loaded[1]);
        let shift_f = shift as f32;
        for turns in 0..4u8 {
            let offset = padded.local_point(0.0, shift_f, turns, false) - exact.local_point(0.0, 0.0, turns, false);
            let same = |p: (f32, f32)| {
                let a = exact.local_point(p.0, p.1, turns, false) + offset;
                let b = padded.local_point(p.0, p.1 + shift_f, turns, false);
                assert!((a - b).length() < 1e-5, "turn {turns}: ({},{}) exact {a} vs padded {b}", p.0, p.1);
            };
            let door = exact.doors.spans[0];
            same((door.1 as f32 + 0.5, 4.5));
            let (t, tp) = (&exact.equipment[0], &padded.equipment[0]);
            assert_eq!((t.x, t.y + shift), (tp.x, tp.y));
            same((t.x as f32, t.y as f32));
            let (o, op) = (&exact.outlets.as_ref().unwrap()[0], &padded.outlets.as_ref().unwrap()[0]);
            assert!((op.local_m[2] - o.local_m[2] - 4.0 * shift_f).abs() < 1e-5);
            same((o.local_m[0] / 4.0, o.local_m[2] / 4.0));
            let (y, yp) = (exact.yard[0], padded.yard[0]);
            assert_eq!((y.x, y.y + shift), (yp.x, yp.y));
            same((y.x as f32 + 0.5, y.y as f32 + 0.5));
            // The draft is padded at the rear like the canonical export: identical world
            // positions, not just the same shape.
            assert!(offset.length() < 1e-5, "turn {turns}: draft vs canonical offset {offset}");
        }
    }
}
