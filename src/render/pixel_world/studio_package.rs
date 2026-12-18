//! Render-only Studio interchange. Decode once per catalog change, before light extraction.
use crate::construction::BuildingDefinitionRegistry;
use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use image::{imageops, RgbImage, RgbaImage};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[derive(Deserialize)]
pub(super) struct Bay {
    pub x: u32,
    pub y: u32,
    pub floors: u32,
    pub column: u32,
    pub entrance_face: Option<u32>,
    pub door_hint: Option<String>,
    pub bay_in_tile: [u32; 2],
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
pub(super) struct StudioPackage {
    pub bays: Value,
    pub cells: Vec<Bay>,
    /// Optional `yard` block; empty when absent (terrain shows through).
    pub yard: Vec<YardCell>,
    pub yard_seed: u64,
    pub doors: crate::construction::studio_entrance::DoorLayout,
    pub size: UVec2,
    pub masks: [RgbImage; 3],
    pub uv: [Vec2; 4],
    /// `None` when the package has no outlet table; `Some` is the authored list, even if empty.
    pub outlets: Option<Vec<OutletAnchor>>,
    /// Valid `equipment` rows as read (piece ids not yet checked against the kit book).
    pub equipment_rows: Vec<EquipmentRow>,
    /// Rows resolved against [`super::equipment_kits::EquipmentKitBook`]; drawn by the facade.
    pub equipment: Vec<PlacedPiece>,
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
/// One finish albedo at atlas slot size; `None` (flat colour) when missing or unreadable.
fn load_finish(id: &str) -> Option<RgbaImage> {
    let path = super::equipment_kits::finish_albedo(id)?;
    match image::open(&path) {
        Ok(img) => Some(img.resize_exact(128, 128, imageops::FilterType::Triangle).to_rgba8()),
        Err(e) => {
            warn!(target: "studio_plot", "Equipment finish {id}: {e}, drawing a flat colour");
            None
        }
    }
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
const OUTLET_KINDS: [&str; 5] = [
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
    pub fn is_door_bay(&self, b: &Bay) -> bool {
        (b.door_hint.is_some() && b.entrance_face.is_some())
            || (b.y + 1 == self.size.y
                && self
                    .doors
                    .spans
                    .iter()
                    .any(|&(_, start, n)| (start..start + n).contains(&b.x)))
    }
    /// Roof props to draw: hinted bays, never on an entrance bay.
    pub fn props(&self) -> impl Iterator<Item = (&Bay, &str)> + '_ {
        self.cells.iter().filter_map(move |b| {
            let hint = b.prop_hint.as_deref().filter(|h| !h.is_empty())?;
            let row = self.equipment_rows.iter().any(|r| r.x == b.x && r.y == b.y && r.piece_id == hint);
            (!self.is_door_bay(b) && !row).then_some((b, hint))
        })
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
        counts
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
    fn load(dir: &Path) -> Result<(Self, Option<RgbaImage>), String> {
        let bays: Value = serde_json::from_slice(
            &std::fs::read(dir.join("building_bays.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let dim = |k: &str| {
            bays[k]
                .as_u64()
                .filter(|n| (2..=24).contains(n))
                .map(|n| n as u32)
                .ok_or("invalid dimensions")
        };
        let size = UVec2::new(dim("width")?, dim("depth")?);
        if bays["schema"] != "artist_bays_v1"
            || bays["bay_m"] != 4
            || bays["storey_m"] != 3
            || bays["tile_m"] != 16
        {
            return Err("unsupported bay layout".into());
        }
        let cells: Vec<Bay> =
            serde_json::from_value(bays["cells"].clone()).map_err(|e| e.to_string())?;
        let mut seen = std::collections::HashSet::new();
        for (i, c) in cells.iter().enumerate() {
            if c.column != i as u32
                || c.x >= size.x
                || c.y >= size.y
                || c.bay_in_tile != [c.x % 4, c.y % 4]
                || !(1..=12).contains(&c.floors)
                || !seen.insert((c.x, c.y))
                || c.entrance_face.is_some_and(|f| f > 3)
            {
                return Err(format!("invalid bay {i}"));
            }
        }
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
            },
            texture,
        ))
    }
}
#[derive(Resource, Default)]
pub(crate) struct StudioPackageBook {
    packages: BTreeMap<String, StudioPackage>,
    preview_active: bool,
    pub(super) revision: u64,
    pub(super) atlas: Option<Handle<Image>>,
    pub(super) emission: Option<Handle<Image>>,
    pub(super) atlas_side: f32,
    pub(crate) reports: BTreeMap<String, Value>,
    /// Prop hint -> registry module, for every hint any package uses (missing = proxy).
    pub(super) prop_modules: BTreeMap<String, PropModule>,
    /// PK-9 finish id -> atlas slot UVs, for every finish a placed piece uses (missing = flat colour).
    pub(super) finishes: BTreeMap<String, [Vec2; 4]>,
}
impl StudioPackageBook {
    fn package(&self, id: &str) -> Option<&StudioPackage> {
        self.packages.get(id).or_else(|| {
            self.packages
                .get(crate::construction::building_definitions::studio_package_id(id))
        })
    }
    pub(super) fn get(&self, id: &str) -> Option<&StudioPackage> {
        self.package(id)
    }
    /// Painted roof props as `(bay x, bay y, floors, hint)` for exhaust outlets.
    pub(crate) fn emitter_props(&self, id: &str) -> Option<Vec<(u32, u32, u32, String)>> {
        let pkg = self.package(id)?;
        Some(
            pkg.props()
                .map(|(b, hint)| (b.x, b.y, b.floors, hint.to_owned()))
                .collect(),
        )
    }
    pub(crate) fn emitter_local_point(
        &self,
        id: &str,
        x: f32,
        y: f32,
        turns: u8,
        mirror: bool,
    ) -> Option<Vec2> {
        Some(self.package(id)?.local_point(x, y, turns, mirror))
    }
    /// Authored FB-5 outlet table. `None` means the package still uses `prop_hint`.
    pub(crate) fn exported_outlets(&self, id: &str) -> Option<&[OutletAnchor]> {
        self.package(id)?.outlets.as_deref()
    }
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
    let preview = preview_active
        .then(|| std::env::var_os(crate::scenario::studio_plot::STUDIO_PLOT_ENV))
        .flatten()
        .and_then(|p| {
            let p = std::path::PathBuf::from(p);
            let v: Value = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
            Some((v["catalog_id"].as_str()?.to_owned(), p.parent()?.to_owned()))
        });
    let mut ids: Vec<_> = reg.by_id.keys().collect();
    ids.sort();
    for id in ids {
        if id.is_empty()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
            || matches!(id.as_str(), "." | "..")
        {
            continue;
        }
        let mut dir = Path::new("assets/buildings/studio").join(id);
        if let Some((_, p)) = preview
            .as_ref()
            .filter(|(k, p)| k == id && p.join("building_bays.json").exists())
        {
            dir = p.clone()
        }
        if !dir.exists() {
            continue;
        }
        match StudioPackage::load(&dir) {
            Ok((mut package, texture)) => {
                let (drawn, skipped) = kits.as_deref().map_or((0, package.equipment_rows.len() as u32), |k| package.resolve_equipment(k));
                let (mut kit_module, mut kit_primitive) = (0u32, 0u32);
                for placed in &package.equipment {
                    let key = placed.piece.module_id.clone().unwrap_or_else(|| placed.piece.piece_id.clone());
                    match modules.as_deref().and_then(|m| resolve_prop_module(&key, m)) {
                        Some(module) => {
                            kit_module += 1;
                            next.prop_modules.insert(key, module);
                        }
                        None => kit_primitive += 1,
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
                    let module = modules.as_deref().and_then(|m| resolve_prop_module(hint, m));
                    if module.is_some() { resolved += 1 } else { proxy += 1 }
                    if let Some(module) = module {
                        next.prop_modules.insert(hint.to_owned(), module);
                    }
                }
                next.reports.insert(id.clone(),serde_json::json!({"cells":"read","emission":"read","albedo":if texture.is_some(){"read"}else{"fallback"},"lights":if package.bays["lights"].is_array(){"read"}else{"fallback"},"yard":if package.bays["yard"].is_object(){"read"}else{"fallback"},"door_hint":"read","usage_tags":"ignored","prop_hint":if proxy == 0 {"read"} else {"fallback"},"outlets":if package.outlets.is_some(){"read"}else{"fallback"},"prop_modules":{"module":resolved,"proxy":proxy},"equipment":{"read":drawn,"skipped":skipped,"module":kit_module,"primitive":kit_primitive},"connectors":if package.bays.get("connectors").is_some(){"ignored"}else{"absent"},"finishes":{"textured":textured,"flat":flat}}));
                if let Some(texture) = texture {
                    textures.push((id.clone(), texture))
                }
                next.packages.insert(id.clone(), package);
            }
            Err(e) => {
                warn!("Studio {id}: {e}, using engine geometry");
                next.reports.insert(
                    id.clone(),
                    serde_json::json!({"package":"fallback","reason":e}),
                );
            }
        }
    }
    if !next.packages.is_empty() {
        // Slot zero is white for legacy vertices with UV (0,0). Package albedos first, then finishes.
        let finishes: Vec<(String, RgbaImage)> =
            finish_textures.into_iter().filter_map(|(id, tex)| Some((id, tex?))).collect();
        let stride = ((textures.len() + finishes.len() + 1) as f32).sqrt().ceil() as u32;
        let side = stride * 128;
        let mut atlas = RgbaImage::from_pixel(side, side, image::Rgba([255; 4]));
        let slot = |n: u32| {
            let (x, y) = (n % stride * 128, n / stride * 128);
            let uv = [(0, 127), (127, 127), (127, 0), (0, 0)].map(|(u, v)| {
                (Vec2::new((x + u) as f32, (y + v) as f32) + Vec2::splat(0.5)) / side as f32
            });
            (x, y, uv)
        };
        let packages = textures.len();
        for (i, (id, tex)) in textures.into_iter().enumerate() {
            let (x, y, uv) = slot(i as u32 + 1);
            imageops::replace(&mut atlas, &tex, x.into(), y.into());
            next.packages.get_mut(&id).unwrap().uv = uv;
        }
        for (i, (id, tex)) in finishes.into_iter().enumerate() {
            let (x, y, uv) = slot((packages + i) as u32 + 1);
            imageops::replace(&mut atlas, &tex, x.into(), y.into());
            next.finishes.insert(id, uv);
        }
        // Slot zero is untextured white. The companion map holds a linear
        // intensity ramp inside that slot. Legacy UV (0,0) stays black.
        next.atlas_side = side as f32;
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
        let (package, texture) = StudioPackage::load(&dir).unwrap();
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
            if let Ok((p, _)) = loaded {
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
        let doors = crate::construction::studio_entrance::DoorLayout {
            size,
            spans: vec![(4, 4, 1)],
        };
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
            doors: crate::construction::studio_entrance::DoorLayout { size, spans: vec![(5, 5, 2)] },
            size,
            masks: std::array::from_fn(|_| RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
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
        let (absent, _) = StudioPackage::load(&dir).unwrap();
        assert!(absent.outlets.is_none());

        layout["outlets"] = serde_json::json!([]);
        std::fs::write(&path, layout.to_string()).unwrap();
        let (empty, _) = StudioPackage::load(&dir).unwrap();
        assert_eq!(empty.outlets.as_deref(), Some(&[][..]));

        layout["outlets"] = serde_json::json!([
            {"outlet_id":"stack_smoke_05_03","kind":"stack_smoke","local_m":[22.0,36.0,14.0],"particles_per_s":8.0},
            {"outlet_id":"bad","kind":"unknown","local_m":[22.0,36.0,14.0],"particles_per_s":8.0},
            {"outlet_id":"off","kind":"pipe_steam","local_m":[2.0,3.0,2.0],"particles_per_s":4.0}
        ]);
        std::fs::write(&path, layout.to_string()).unwrap();
        let (package, _) = StudioPackage::load(&dir).unwrap();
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
            doors: crate::construction::studio_entrance::DoorLayout { size, spans: Vec::new() },
            size,
            masks: std::array::from_fn(|_| RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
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
            ports: vec![crate::construction::studio_entrance::EquipmentPortSpec { id: "fill".into(), local_m: (2.0, 0.0, 2.0) }],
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
            let (mut pkg, _) = StudioPackage::load(&sub).unwrap_or_else(|e| panic!("{label}: {e}"));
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
