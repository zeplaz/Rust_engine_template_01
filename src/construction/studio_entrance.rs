//! Construction receives only frontage geometry. The render package and masks stay in PixelWorld.
use crate::strategic::{BuildSiteTile, FootprintTiles};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct Cell {
    x: u32,
    y: u32,
    entrance_face: Option<u32>,
    #[serde(default)]
    primary: bool,
}
#[derive(Deserialize)]
struct Frontage {
    width: u32,
    depth: u32,
    cells: Vec<Cell>,
    span: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct DoorLayout {
    pub size: UVec2,
    // Anchor bay -> first reserved bay and contiguous width, in unrotated street coordinates.
    pub spans: Vec<(u32, u32, u32)>,
}
impl DoorLayout {
    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let Frontage {
            width,
            depth,
            cells,
            span,
        } = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if !(2..=24).contains(&width) || !(2..=24).contains(&depth) {
            return Err("invalid frontage dimensions".into());
        }
        let mut occupied = HashSet::new();
        for c in &cells {
            if c.x >= width || c.y >= depth || !occupied.insert((c.x, c.y)) {
                return Err("invalid frontage cell".into());
            }
        }
        let mut doors: Vec<_> = cells
            .iter()
            .filter(|c| c.entrance_face == Some(1) && c.y + 1 == depth)
            .collect();
        doors.sort_by_key(|c| (!c.primary, (2 * c.x + 1).abs_diff(width), c.x));
        let anchors: HashSet<_> = doors.iter().map(|c| c.x).collect();
        let mut reserved = HashSet::new();
        let mut spans = Vec::new();
        for c in doors {
            let n = span
                .filter(|s| (1..=width).contains(s))
                .ok_or("missing or invalid door span")?;
            let first = (c.x.saturating_sub(n - 1)..=c.x.min(width - n))
                .filter(|&i| {
                    (i..i + n).all(|x| {
                        occupied.contains(&(x, depth - 1))
                            && !reserved.contains(&x)
                            && (x == c.x || !anchors.contains(&x))
                    })
                })
                .min_by_key(|i| ((2 * i + n).abs_diff(2 * c.x + 1), *i))
                .ok_or_else(|| format!("blocked or overlapping street entrance at bay {}", c.x))?;
            reserved.extend(first..first + n);
            spans.push((c.x, first, n));
        }
        Ok(Self {
            size: UVec2::new(width, depth),
            spans,
        })
    }
    pub fn placed(
        &self,
        origin: BuildSiteTile,
        fp: FootprintTiles,
        turns: u8,
        mirror: bool,
    ) -> Option<SiteEntrances> {
        let dims = (self.size + UVec2::splat(3)) / 4;
        let (w, d) = (fp.width, fp.depth);
        if dims
            != if turns % 2 == 0 {
                UVec2::new(w, d)
            } else {
                UVec2::new(d, w)
            }
            || self.spans.is_empty()
        {
            return None;
        }
        let start = Vec2::new(origin.x as f32, origin.z as f32);
        let spans = self
            .spans
            .iter()
            .map(|&(_, first, n)| {
                let edge = |i: u32| {
                    let width = self.size.x.div_ceil(4) * 4;
                    let x = if mirror { width - i } else { i };
                    let r = (width - x) as f32 / 4.;
                    let x = x as f32 / 4.;
                    start
                        + match turns % 4 {
                            0 => Vec2::new(x, d as f32),
                            1 => Vec2::new(0., x),
                            2 => Vec2::new(r, 0.),
                            _ => Vec2::new(w as f32, r),
                        }
                };
                [edge(first), edge(first + n)]
            })
            .collect();
        Some(SiteEntrances {
            spans,
            facing: [Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X][turns as usize % 4],
        })
    }
}
#[derive(Component)]
pub struct SiteEntrances {
    pub spans: Vec<[Vec2; 2]>,
    pub facing: Vec2,
}
/// Tiles kept clear in front of painted Studio doors. Sole writers: site commit and demolish.
#[derive(Resource, Default, Debug)]
pub struct DoorApproachBook {
    by_site: HashMap<u64, Vec<IVec2>>,
    tiles: HashMap<IVec2, u64>,
}
impl DoorApproachBook {
    #[must_use]
    pub fn reserved_by(&self, tile: IVec2) -> Option<u64> {
        self.tiles.get(&tile).copied()
    }
    pub fn footprint_hits_other(&self, tiles: &[IVec2], site_id: u64) -> bool {
        tiles
            .iter()
            .any(|t| self.tiles.get(t).is_some_and(|&owner| owner != site_id))
    }
    pub fn reserve(&mut self, site_id: u64, tiles: Vec<IVec2>) {
        self.release(site_id);
        for tile in &tiles {
            self.tiles.insert(*tile, site_id);
        }
        self.by_site.insert(site_id, tiles);
    }
    pub fn release(&mut self, site_id: u64) {
        if let Some(tiles) = self.by_site.remove(&site_id) {
            for tile in tiles {
                if self.tiles.get(&tile) == Some(&site_id) {
                    self.tiles.remove(&tile);
                }
            }
        }
    }
    /// True when this footprint covers another site's approach, or this site's own
    /// approaches sit on a reserved or occupied tile. Preview and commit share this check.
    pub fn placement_blocked(
        &self,
        footprint: &[IVec2],
        site_id: u64,
        own_approaches: &[IVec2],
        occupied: impl Fn(IVec2) -> bool,
    ) -> bool {
        if self.footprint_hits_other(footprint, site_id) {
            return true;
        }
        own_approaches.iter().copied().any(|tile| {
            self.reserved_by(tile).is_some_and(|owner| owner != site_id) || occupied(tile)
        })
    }
}

/// Tiles covered by a site footprint rectangle (test fixture; production reads
/// `preview_commit_guard::placement_tiles`, which keeps mask holes).
#[cfg(test)]
#[must_use]
pub fn footprint_tiles(origin: BuildSiteTile, fp: FootprintTiles) -> Vec<IVec2> {
    let ox = origin.x as i32;
    let oz = origin.z as i32;
    let mut tiles = Vec::with_capacity((fp.width * fp.depth) as usize);
    for dz in 0..fp.depth {
        for dx in 0..fp.width {
            tiles.push(IVec2::new(ox + dx as i32, oz + dz as i32));
        }
    }
    tiles
}
impl SiteEntrances {
    /// Tile just outside the primary door span.
    pub fn approach(&self) -> Vec2 {
        self.approaches()[0]
    }
    /// World tiles just outside each painted door span, primary first.
    pub fn approach_tiles(&self) -> Vec<IVec2> {
        self.approaches()
            .into_iter()
            .map(|p| IVec2::new(p.x.floor() as i32, p.y.floor() as i32))
            .collect()
    }
    /// Tile just outside each door span, primary first (the order `DoorLayout::parse` resolved).
    /// A blocked primary driveway retries from these, never from a wall without a door.
    pub fn approaches(&self) -> Vec<Vec2> {
        let mut out: Vec<Vec2> = Vec::with_capacity(self.spans.len());
        for &[a, b] in &self.spans {
            let p = ((a + b) * 0.5 + self.facing * 0.5).floor() + Vec2::splat(0.5);
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }
}

#[derive(Resource, Default)]
/// Studio package placement data construction owns: door layouts by package id (`.0`) and the
/// equipment verdict per package id (`.1`, `Some` reason = placement rejected; see
/// [`StudioEntrances::with_equipment_verdicts`]).
pub struct StudioEntrances(pub(crate) HashMap<String, DoorLayout>, pub(crate) HashMap<String, String>);
impl StudioEntrances {
    pub fn load(ids: impl Iterator<Item = String>) -> Self {
        let mut layouts = HashMap::new();
        for id in ids {
            if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                continue;
            }
            let path = std::path::Path::new("assets/buildings/studio")
                .join(&id)
                .join("frontage.json");
            if !path.is_file() {
                continue;
            }
            match std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_slice(&s).map_err(|e| e.to_string()))
                .and_then(DoorLayout::parse)
            {
                Ok(layout) => {
                    layouts.insert(id, layout);
                }
                Err(e) => warn!("Studio frontage {id}: {e}"),
            }
        }
        Self(layouts, HashMap::new())
    }
    /// Add the equipment verdicts (one check at registry load; preview and commit read it).
    #[must_use]
    pub fn with_equipment_verdicts(mut self, verdicts: StudioEquipmentVerdicts) -> Self {
        self.1 = verdicts.0;
        self
    }
    /// Skipped equipment rows (with reasons) for a catalog or profile id (`-p<k>` maps to its
    /// package); a warning, never a reject.
    #[must_use]
    pub fn equipment_problem(&self, catalog_id: &str) -> Option<&str> {
        self.1
            .get(super::building_definitions::studio_package_id(catalog_id))
            .map(String::as_str)
    }
}

// ---------------------------------------------------------------------------------------------
// PK-0 / ART-PLACE G1: equipment placement check. Pure package data: the render package
// (`StudioPackage::resolve_equipment`) and the construction gates (preview + commit funnel) call
// the same function, so construction never reads render code and both agree on every row.
// ---------------------------------------------------------------------------------------------

/// Bay size in metres (Studio `bay_m`).
const EQUIPMENT_BAY_M: f32 = 4.0;

/// Where a kit piece may stand (kit `mount`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentMount {
    Ground,
    Roof,
    Either,
}

/// One kit port: kit-local metres `(x, y, z)`; `x`/`y` are plan, `z` height.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct EquipmentPortSpec {
    #[serde(default)]
    pub id: String,
    pub local_m: (f32, f32, f32),
}

/// The placement-relevant part of a kit piece (footprint, mount, ports). Read from the same
/// `process_kits/*.ron` files as the render-side kit book; other fields are ignored.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct EquipmentSpec {
    pub piece_id: String,
    pub footprint_bays: (u32, u32),
    pub mount: EquipmentMount,
    #[serde(default)]
    pub ports: Vec<EquipmentPortSpec>,
}

impl EquipmentSpec {
    /// Rotated footprint in bays for `turn` clockwise quarter turns.
    #[must_use]
    pub fn footprint(&self, turn: u8) -> (u32, u32) {
        let (w, d) = self.footprint_bays;
        if turn % 2 == 1 { (d, w) } else { (w, d) }
    }
    /// Kit-local plan metres -> rotated local metres inside the rotated footprint (Studio
    /// `rotate_point`, clockwise turns).
    #[must_use]
    pub fn rotate_local(&self, x: f32, y: f32, turn: u8) -> (f32, f32) {
        let d0 = self.footprint_bays.1 as f32 * EQUIPMENT_BAY_M;
        let w0 = self.footprint_bays.0 as f32 * EQUIPMENT_BAY_M;
        let (mut x, mut y, mut d, mut w) = (x, y, d0, w0);
        for _ in 0..turn % 4 {
            (x, y) = (d - y, x);
            (w, d) = (d, w);
        }
        let _ = w;
        (x, y)
    }
}

#[derive(Deserialize)]
struct EquipmentSpecFile {
    pieces: Vec<KitPlacement>,
    #[serde(default)]
    recipes: Vec<KitRecipe>,
}

// Kit metadata stays with the construction reader. Render geometry has no say in clearance.
#[derive(Deserialize)]
struct KitPlacement {
    piece_id: String,
    footprint_bays: (u32, u32),
    mount: EquipmentMount,
    #[serde(default)]
    ports: Vec<EquipmentPortSpec>,
    #[serde(default)]
    studio_variant_of: String,
    #[serde(default)]
    studio_clearance_bays: u32,
    #[serde(default, deserialize_with = "explicit_radius")]
    studio_variant_clearance_bays: Option<u32>,
    #[serde(default)]
    workers_required: u32,
    #[serde(default)]
    power_draw: f32,
    #[serde(default)]
    rated_capacity_per_tick: Option<f32>,
    #[serde(default)]
    install_cost: u32,
    #[serde(default)]
    install_labour: u32,
}

/// Per-unit equipment numbers from the kit (game design values; Studio reads the same file).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EquipmentNumbers {
    pub workers_required: u32,
    /// Same units as `BuildingDefinition.power_consumption`.
    pub power_draw: f32,
    /// Resource units per sim tick; `None` means the unit has no rate.
    pub rated_capacity_per_tick: Option<f32>,
    pub install_cost: u32,
    pub install_labour: u32,
}

fn explicit_radius<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct KitRecipe {
    target: RecipeTarget,
    #[serde(default)]
    keep_out: Vec<KeepOut>,
    #[serde(default)]
    required: Vec<KitStage>,
    #[serde(default)]
    optional: Vec<KitStage>,
}

#[derive(Deserialize)]
struct KitStage {
    name: String,
    pieces: Vec<String>,
}

/// Process stages a kit recipe names for one catalog id: stage name and the piece ids that
/// provide it. Read by the economy (sim side); never from the render-side kit book.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KitStages {
    pub required: Vec<(String, Vec<String>)>,
    pub optional: Vec<(String, Vec<String>)>,
}

impl KitStages {
    /// Stage name that `piece_id` provides, if any.
    #[must_use]
    pub fn stage_of(&self, piece_id: &str) -> Option<&str> {
        self.required.iter().chain(&self.optional)
            .find(|(_, pieces)| pieces.iter().any(|p| p == piece_id))
            .map(|(name, _)| name.as_str())
    }
}

#[derive(Deserialize)]
enum RecipeTarget {
    Catalog(String),
    Subcategory(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct KeepOut {
    piece_id: String,
    radius_bays: u32,
}

#[derive(Debug)]
struct Clearance {
    source: String,
    default: u32,
    override_bays: Option<u32>,
}

/// Piece placement specs by id (construction side). A file that fails to parse is reported and
/// leaves the other families working (PK-0 failure rule).
#[derive(Resource, Default, Debug)]
pub struct EquipmentSpecBook {
    pub pieces: HashMap<String, EquipmentSpec>,
    clearances: HashMap<String, Clearance>,
    recipes: HashMap<String, HashMap<String, u32>>,
    kit_stages: HashMap<String, KitStages>,
    numbers: HashMap<String, EquipmentNumbers>,
    pub errors: Vec<String>,
}

impl EquipmentSpecBook {
    /// Required and optional process stages of the kit recipe for a base catalog id.
    #[must_use]
    pub fn kit_stages(&self, catalog_id: &str) -> Option<&KitStages> {
        self.kit_stages.get(catalog_id)
    }

    /// Install cost and labour summed over placed piece ids (unknown ids add nothing).
    #[must_use]
    pub fn install_totals<'a>(&self, piece_ids: impl IntoIterator<Item = &'a str>) -> (u32, u32) {
        piece_ids.into_iter().filter_map(|id| self.numbers.get(id)).fold((0, 0), |(c, l), n| {
            (c.saturating_add(n.install_cost), l.saturating_add(n.install_labour))
        })
    }

    pub fn load_dir(dir: &std::path::Path) -> Self {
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
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| ron::from_str::<EquipmentSpecFile>(&t).map_err(|e| e.to_string()))
            {
                Ok(file) => {
                    for recipe in file.recipes {
                        if let RecipeTarget::Catalog(id) = recipe.target {
                            if !recipe.required.is_empty() || !recipe.optional.is_empty() {
                                let conv = |v: Vec<KitStage>| v.into_iter().map(|s| (s.name, s.pieces)).collect();
                                book.kit_stages.insert(id.clone(), KitStages {
                                    required: conv(recipe.required),
                                    optional: conv(recipe.optional),
                                });
                            }
                            book.recipes.insert(id, recipe.keep_out.into_iter()
                                .map(|rule| (rule.piece_id, rule.radius_bays)).collect());
                        }
                    }
                    for piece in file.pieces {
                        let (w, d) = piece.footprint_bays;
                        if (1..=24).contains(&w) && (1..=24).contains(&d) {
                            let id = piece.piece_id;
                            book.numbers.insert(id.clone(), EquipmentNumbers {
                                workers_required: piece.workers_required,
                                power_draw: piece.power_draw,
                                rated_capacity_per_tick: piece.rated_capacity_per_tick,
                                install_cost: piece.install_cost,
                                install_labour: piece.install_labour,
                            });
                            book.clearances.insert(id.clone(), Clearance {
                                source: if piece.studio_variant_of.is_empty() { id.clone() } else { piece.studio_variant_of },
                                default: piece.studio_clearance_bays,
                                override_bays: piece.studio_variant_clearance_bays,
                            });
                            book.pieces.insert(id.clone(), EquipmentSpec {
                                piece_id: id, footprint_bays: (w, d), mount: piece.mount, ports: piece.ports,
                            });
                        }
                    }
                }
                Err(e) => book.errors.push(format!("{}: {e}", path.display())),
            }
        }
        book
    }
    pub fn load_default() -> Self {
        Self::load_dir(std::path::Path::new("assets/configs/buildings/process_kits"))
    }
}

/// One placed row in package bay coordinates (corner of the rotated footprint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentRowRef<'a> {
    pub piece_id: &'a str,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
}

/// The package a row is checked against (unrotated package space).
pub struct EquipmentPlot<'a> {
    /// Package size in bays.
    pub size: UVec2,
    /// Built bays and their floors (absent = open ground).
    pub floors: &'a HashMap<(u32, u32), u32>,
    /// Open bay in front of each hinted entrance; ground equipment never stands there.
    pub approaches: &'a HashSet<(u32, u32)>,
    /// Authored variant tile mask (library footprint). `Some` = every covered bay and port must
    /// lie on an occupied tile; `None` = the plot rectangle only (draft packages).
    pub tile_mask: Option<&'a super::building_catalog::FootprintMatrix>,
}

/// Approach bay per hinted entrance (`entrance_face` 0..3 = +x, +y, -x, -y; Studio `SIDES`).
#[must_use]
pub fn door_approach_bays(doors: impl IntoIterator<Item = (u32, u32, u32)>) -> HashSet<(u32, u32)> {
    const SIDES: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    doors
        .into_iter()
        .filter_map(|(x, y, face)| {
            let (dx, dy) = SIDES.get(face as usize)?;
            let ax = u32::try_from(x as i32 + dx).ok()?;
            let ay = u32::try_from(y as i32 + dy).ok()?;
            Some((ax, ay))
        })
        .collect()
}

/// Rows a draft package lacks to fill whole tiles. Readers pad at the rear (-y) so the street
/// row stays on the front tile edge, like the canonical export.
#[must_use]
pub fn rear_pad_bays(depth_bays: u32) -> u32 {
    depth_bays.div_ceil(4) * 4 - depth_bays
}

fn tile_occupied(mask: &super::building_catalog::FootprintMatrix, bay: (u32, u32), pad: u32) -> bool {
    let (tx, ty) = (bay.0 / 4, (bay.1 + pad) / 4);
    tx < mask.width && ty < mask.depth && mask.cells.get((ty * mask.width + tx) as usize).is_some_and(|&c| c != 0)
}

/// Why each row cannot stand where it is (`None` = valid), in row order. Mirrors the Studio's
/// `study_equipment.placement_problem` (off plot, overlap, mount, flat roof, door approach) and
/// adds the engine checks: every covered bay and every rotated port on an occupied tile of the
/// variant mask. An overlap fails the later row. Reasons name the piece and bay coordinates.
#[must_use]
pub fn equipment_row_problems(
    plot: &EquipmentPlot<'_>,
    rows: &[EquipmentRowRef<'_>],
    specs: &HashMap<String, EquipmentSpec>,
) -> Vec<Option<String>> {
    let mut taken: HashMap<(u32, u32), &str> = HashMap::new();
    let pad = rear_pad_bays(plot.size.y);
    rows.iter()
        .map(|row| {
            let at = format!("{} at bay ({},{}) turn {}", row.piece_id, row.x, row.y, row.turn);
            let Some(spec) = specs.get(row.piece_id) else {
                return Some(format!("{at}: piece is not in the kit library"));
            };
            let (w, d) = spec.footprint(row.turn);
            if row.turn > 3 || row.x.saturating_add(w) > plot.size.x || row.y.saturating_add(d) > plot.size.y {
                return Some(format!(
                    "{at}: needs {w}x{d} bays and runs off the {}x{} plot",
                    plot.size.x, plot.size.y
                ));
            }
            let covered: Vec<(u32, u32)> = (row.y..row.y + d)
                .flat_map(|y| (row.x..row.x + w).map(move |x| (x, y)))
                .collect();
            if let Some(mask) = plot.tile_mask {
                if let Some(&(bx, by)) = covered.iter().find(|&&b| !tile_occupied(mask, b, pad)) {
                    return Some(format!("{at}: bay ({bx},{by}) lies on empty tile ({},{})", bx / 4, (by + pad) / 4));
                }
            }
            if let Some((bay, other)) = covered.iter().find_map(|b| taken.get(b).map(|o| (*b, *o))) {
                return Some(format!("{at}: overlaps {other} at bay ({},{})", bay.0, bay.1));
            }
            let built: Vec<u32> = covered.iter().map(|b| plot.floors.get(b).copied().unwrap_or(0)).collect();
            let on_roof = built.iter().all(|&f| f > 0);
            let on_ground = built.iter().all(|&f| f == 0);
            match spec.mount {
                EquipmentMount::Ground if !on_ground => return Some(format!("{at}: stands on open ground only")),
                EquipmentMount::Roof if !on_roof => return Some(format!("{at}: needs floors under every bay")),
                EquipmentMount::Either if !(on_roof || on_ground) => {
                    return Some(format!("{at}: straddles a roof edge"));
                }
                _ => {}
            }
            if on_roof && built.iter().any(|&f| f != built[0]) {
                return Some(format!("{at}: needs a flat roof"));
            }
            if on_ground {
                if let Some(b) = covered.iter().find(|b| plot.approaches.contains(b)) {
                    return Some(format!("{at}: blocks the door approach at bay ({},{})", b.0, b.1));
                }
            }
            for port in &spec.ports {
                let (px, py) = spec.rotate_local(port.local_m.0, port.local_m.1, row.turn);
                let (wm, dm) = (w as f32 * EQUIPMENT_BAY_M, d as f32 * EQUIPMENT_BAY_M);
                if !(px.is_finite() && py.is_finite()) || px < -1e-3 || py < -1e-3 || px > wm + 1e-3 || py > dm + 1e-3 {
                    return Some(format!("{at}: port {} leaves the piece", port.id));
                }
                let bay = (
                    row.x + ((px / EQUIPMENT_BAY_M) as u32).min(w - 1),
                    row.y + ((py / EQUIPMENT_BAY_M) as u32).min(d - 1),
                );
                if plot.tile_mask.is_some_and(|m| !tile_occupied(m, bay, pad)) {
                    return Some(format!("{at}: port {} at bay ({},{}) lies on an empty tile", port.id, bay.0, bay.1));
                }
            }
            for b in covered {
                taken.insert(b, row.piece_id);
            }
            None
        })
        .collect()
}

/// Minimal package view for the construction-side verdict (`building_bays.json`).
#[derive(Deserialize)]
struct BaysForEquipment {
    width: u32,
    depth: u32,
    cells: Vec<BayForEquipment>,
    #[serde(default)]
    equipment: Vec<RowForEquipment>,
}
#[derive(Deserialize)]
struct BayForEquipment {
    x: u32,
    y: u32,
    floors: u32,
    #[serde(default)]
    entrance_face: Option<u32>,
    #[serde(default)]
    door_hint: Option<String>,
}
#[derive(Deserialize)]
struct RowForEquipment {
    piece_id: String,
    x: u32,
    y: u32,
    turn: u8,
}

impl EquipmentSpecBook {
    /// Validate the immutable design once, before registering any playable revision.
    /// All quarter turns and reflections preserve this square distance in bay space.
    pub(super) fn validate_clearance(
        &self, layout: &serde_json::Value, role: &str, recipe_id: Option<&str>,
        mask: &super::building_catalog::FootprintMatrix,
    ) -> Result<(), String> {
        if layout.get("equipment").is_none() {
            return Ok(());
        }
        let plan = BaysForEquipment::deserialize(layout).map_err(|e| e.to_string())?;
        let rules = self.recipes.get(recipe_id.unwrap_or(role));
        if recipe_id.is_some() && rules.is_none() {
            return Err(format!("unknown equipment recipe for {role}"));
        }
        let floors: HashMap<_, _> = plan.cells.iter().map(|c| ((c.x, c.y), c.floors)).collect();
        let approaches = door_approach_bays(plan.cells.iter().filter_map(|c| {
            c.entrance_face.map(|face| (c.x, c.y, face))
        }));
        let plot = EquipmentPlot {
            size: UVec2::new(plan.width, plan.depth),
            floors: &floors,
            approaches: &approaches,
            tile_mask: Some(mask),
        };
        let rows: Vec<_> = plan.equipment.iter().map(|r| EquipmentRowRef {
            piece_id: &r.piece_id, x: r.x, y: r.y, turn: r.turn,
        }).collect();
        if let Some(reason) = equipment_row_problems(&plot, &rows, &self.pieces).into_iter().flatten().next() {
            return Err(reason);
        }
        let mut occupied = HashMap::<(u32, u32, u32), &str>::new();
        let mut reserved = HashMap::<(u32, u32, u32), (&str, u32)>::new();
        for r in &plan.equipment {
            let id = r.piece_id.as_str();
            let Some(spec) = self.pieces.get(id) else {
                return Err(format!("cannot resolve clearance for unknown piece {id}"));
            };
            let rule = &self.clearances[id];
            let radius = rule.override_bays
                .or_else(|| rules.and_then(|m| m.get(&rule.source).copied()))
                .unwrap_or(rule.default);
            let (w, d) = spec.footprint(r.turn);
            if radius > 12 || r.turn > 3 || r.x.saturating_add(w) > plan.width
                || r.y.saturating_add(d) > plan.depth {
                return Err(format!("invalid clearance or placement for {id} at ({},{})", r.x, r.y));
            }
            let level = floors.get(&(r.x, r.y)).copied().unwrap_or(0);
            for y in r.y..r.y + d {
                for x in r.x..r.x + w {
                    if let Some((other, gap)) = reserved.get(&(x, y, level)) {
                        return Err(format!("{id} at ({x},{y}) enters {other} clearance ({gap} bays)"));
                    }
                }
            }
            for y in r.y.saturating_sub(radius)..(r.y + d + radius).min(plan.depth) {
                for x in r.x.saturating_sub(radius)..(r.x + w + radius).min(plan.width) {
                    let key = (x, y, level);
                    if (r.x..r.x + w).contains(&x) && (r.y..r.y + d).contains(&y) {
                        occupied.insert(key, id);
                        continue;
                    }
                    if level == 0 && floors.get(&(x, y)).copied().unwrap_or(0) > 0 {
                        return Err(format!("{id} needs {radius} clear bays, building at ({x},{y})"));
                    }
                    if let Some(other) = occupied.get(&key) {
                        return Err(format!("{other} at ({x},{y}) enters {id} clearance ({radius} bays)"));
                    }
                    reserved.insert(key, (id, radius));
                }
            }
        }
        Ok(())
    }
}

/// Package-level verdict from raw `building_bays.json`: the first equipment problem against
/// the variant mask, or `None`. Errors in the package itself are left to the package readers.
#[cfg(test)]
#[must_use]
pub fn package_equipment_problem(
    bays: &serde_json::Value,
    tile_mask: Option<&super::building_catalog::FootprintMatrix>,
    specs: &HashMap<String, EquipmentSpec>,
) -> Option<String> {
    package_equipment_problems(bays, tile_mask, specs).into_iter().next()
}

/// Every rejected row of a package, in row order (PK-0: each is skipped, never the variant).
#[must_use]
pub fn package_equipment_problems(
    bays: &serde_json::Value,
    tile_mask: Option<&super::building_catalog::FootprintMatrix>,
    specs: &HashMap<String, EquipmentSpec>,
) -> Vec<String> {
    let Ok(parsed) = serde_json::from_value::<BaysForEquipment>(bays.clone()) else {
        return Vec::new();
    };
    let floors: HashMap<(u32, u32), u32> = parsed.cells.iter().map(|c| ((c.x, c.y), c.floors)).collect();
    let approaches = door_approach_bays(parsed.cells.iter().filter_map(|c| {
        c.door_hint.as_ref().and(c.entrance_face).map(|f| (c.x, c.y, f))
    }));
    let rows: Vec<EquipmentRowRef<'_>> = parsed
        .equipment
        .iter()
        .map(|r| EquipmentRowRef { piece_id: &r.piece_id, x: r.x, y: r.y, turn: r.turn })
        .collect();
    let plot = EquipmentPlot {
        size: UVec2::new(parsed.width, parsed.depth),
        floors: &floors,
        approaches: &approaches,
        tile_mask,
    };
    equipment_row_problems(&plot, &rows, specs).into_iter().flatten().collect()
}

/// Skipped equipment rows per Studio package id (PK-0: a bad row is skipped, logged once at
/// registry load and reported; the variant still places). Folded into [`StudioEntrances`];
/// preview shows it as a non-blocking warning. Footprint-level problems (mask mismatch,
/// frontage, reserved space) stay hard rejects elsewhere.
#[derive(Default, Debug)]
pub struct StudioEquipmentVerdicts(pub HashMap<String, String>);

impl StudioEquipmentVerdicts {
    /// Check `assets/buildings/studio/<id>/building_bays.json` for each Studio variant against
    /// its registry mask.
    pub fn load(registry: &super::BuildingDefinitionRegistry, specs: &EquipmentSpecBook) -> Self {
        let mut out = HashMap::new();
        for (id, def) in &registry.by_id {
            if super::building_definitions::studio_variant_base_id(id).is_none() {
                continue;
            }
            let path = std::path::Path::new("assets/buildings/studio").join(id).join("building_bays.json");
            let Some(bays) = std::fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            else {
                continue;
            };
            let mask = def.footprint.is_non_rectangular().then_some(&def.footprint);
            let skipped = package_equipment_problems(&bays, mask, &specs.pieces);
            if !skipped.is_empty() {
                let reason = skipped.join("; ");
                warn!("Studio variant {id}: equipment rows skipped: {reason}");
                out.insert(id.clone(), reason);
            }
        }
        Self(out)
    }
}

/// Preview warning prefix when some of a Studio package's equipment rows are skipped.
pub const EQUIPMENT_PLACEMENT_WARNING: &str = "equipment_placement";

/// Frontage as `studio_promote.write_frontage` emits it for a refinery: 16 x 12 bays (4 x 3
/// tiles), a full street row, doors at bays 5 and 11, span 2. Without a `primary` flag the
/// door nearest the facade centre (bay 5) leads.
#[cfg(test)]
pub(crate) fn promoted_refinery_frontage() -> serde_json::Value {
    let mut cells: Vec<_> = (0..16u32)
        .map(|x| {
            let face = (x == 5 || x == 11).then_some(1u32);
            serde_json::json!({"x": x, "y": 11, "entrance_face": face})
        })
        .collect();
    cells.extend((0..16u32).map(|x| serde_json::json!({"x": x, "y": 0, "entrance_face": null})));
    serde_json::json!({"width": 16, "depth": 12, "span": 2, "cells": cells})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_promoted_refinery_leads_with_the_central_door_unless_flagged_primary() {
        let doors = DoorLayout::parse(promoted_refinery_frontage()).unwrap();
        assert_eq!(doors.size, UVec2::new(16, 12));
        assert_eq!(doors.spans, vec![(5, 4, 2), (11, 10, 2)]);
        let mut flagged = promoted_refinery_frontage();
        flagged["cells"][11]["primary"] = serde_json::json!(true);
        assert_eq!(DoorLayout::parse(flagged).unwrap().spans[0], (11, 10, 2));
    }
    fn layout(span: u32) -> serde_json::Value {
        serde_json::json!({"width":8,"depth":4,"span":span,"cells":[{"x":2,"y":3},{"x":3,"y":3,"entrance_face":1},{"x":4,"y":3},{"x":5,"y":3,"entrance_face":1}]})
    }
    #[test]
    fn studio_doors_reserve_whole_spans_and_follow_rotation() {
        let doors = DoorLayout::parse(layout(2)).unwrap();
        assert_eq!(doors.spans, vec![(3, 2, 2), (5, 4, 2)]);
        for turns in 0..4 {
            let (width, depth) = if turns % 2 == 0 { (2, 1) } else { (1, 2) };
            let site = doors
                .placed(
                    BuildSiteTile { x: 5, z: 6 },
                    FootprintTiles { width, depth },
                    turns,
                    false,
                )
                .unwrap();
            assert_eq!(site.spans[0][0].distance(site.spans[0][1]), 0.5);
            assert_eq!(
                site.approach(),
                [
                    Vec2::new(5.5, 7.5),
                    Vec2::new(4.5, 6.5),
                    Vec2::new(6.5, 5.5),
                    Vec2::new(6.5, 7.5)
                ][turns as usize]
            );
        }
        assert!(DoorLayout::parse(layout(3)).is_err());
    }
    #[test]
    fn door_approach_book_keeps_the_frontage_clear_until_release() {
        let doors = DoorLayout::parse(promoted_refinery_frontage())
            .unwrap()
            .placed(
                BuildSiteTile { x: 50, z: 50 },
                crate::strategic::FootprintTiles { width: 4, depth: 3 },
                0,
                false,
            )
            .unwrap();
        let tiles = doors.approach_tiles();
        assert_eq!(tiles.len(), 2);
        let mut book = DoorApproachBook::default();
        book.reserve(7, tiles.clone());
        assert!(book.footprint_hits_other(&[tiles[0]], 8));
        assert!(!book.footprint_hits_other(&[tiles[0]], 7));
        book.release(7);
        assert!(book.reserved_by(tiles[0]).is_none());
    }
    #[test]
    fn neighbour_footprint_or_blocked_approach_fails_the_shared_placement_check() {
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = crate::strategic::FootprintTiles { width: 4, depth: 3 };
        let doors = DoorLayout::parse(promoted_refinery_frontage())
            .unwrap()
            .placed(origin, fp, 0, false)
            .unwrap();
        let tiles = doors.approach_tiles();
        let mut book = DoorApproachBook::default();
        book.reserve(7, tiles.clone());
        let neighbour = footprint_tiles(
            BuildSiteTile {
                x: tiles[0].x as u32,
                z: tiles[0].y as u32,
            },
            crate::strategic::FootprintTiles {
                width: 1,
                depth: 1,
            },
        );
        assert!(book.placement_blocked(&neighbour, 0, &[], |_| false));
        let own = footprint_tiles(origin, fp);
        assert!(book.placement_blocked(&own, 0, &tiles, |tile| tile == tiles[0]));
        assert!(!book.placement_blocked(&own, 7, &tiles, |_| false));
    }

    // ---- D4 / G1: shared equipment placement check ----

    fn spec(id: &str, w: u32, d: u32, mount: EquipmentMount, ports: &[(f32, f32)]) -> EquipmentSpec {
        EquipmentSpec {
            piece_id: id.into(),
            footprint_bays: (w, d),
            mount,
            ports: ports
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| EquipmentPortSpec { id: format!("p{i}"), local_m: (x, y, 1.0) })
                .collect(),
        }
    }

    fn specs() -> HashMap<String, EquipmentSpec> {
        [
            // 1x3 ground tank, port on the south end (kit-local (2, 0)).
            spec("tank", 1, 3, EquipmentMount::Ground, &[(2.0, 0.0)]),
            spec("vent", 1, 1, EquipmentMount::Roof, &[]),
            spec("pump", 1, 1, EquipmentMount::Either, &[]),
            spec("wide", 2, 1, EquipmentMount::Either, &[]),
            spec("bad_port", 1, 1, EquipmentMount::Ground, &[(9.0, 0.0)]),
        ]
        .into_iter()
        .map(|s| (s.piece_id.clone(), s))
        .collect()
    }

    fn row(piece_id: &str, x: u32, y: u32, turn: u8) -> EquipmentRowRef<'_> {
        EquipmentRowRef { piece_id, x, y, turn }
    }

    #[test]
    fn equipment_check_rejects_rotated_bounds_overlap_mount_roof_and_door_approach() {
        // 8x8 bays; a 2-floor block at x 0..4, y 0..4 and one 3-floor bay at (3, 0).
        let mut floors: HashMap<(u32, u32), u32> =
            (0..4).flat_map(|y| (0..4).map(move |x| ((x, y), 2))).collect();
        floors.insert((3, 0), 3);
        let approaches = door_approach_bays([(1, 3, 1)]); // door on (1,3) facing +y -> (1,4)
        assert_eq!(approaches, HashSet::from([(1, 4)]));
        let plot = EquipmentPlot { size: UVec2::new(8, 8), floors: &floors, approaches: &approaches, tile_mask: None };
        let specs = specs();
        let check = |rows: &[EquipmentRowRef<'_>]| equipment_row_problems(&plot, rows, &specs);

        // Tank 1x3 turned once = 3x1: fits at (5, 7), runs off at (6, 7); turn 0 fits at (7, 5).
        assert_eq!(check(&[row("tank", 5, 7, 1)]), vec![None]);
        assert!(check(&[row("tank", 6, 7, 1)])[0].as_deref().unwrap().contains("runs off the 8x8 plot"));
        assert_eq!(check(&[row("tank", 7, 5, 0)]), vec![None]);
        // Rotated multibay exclusion: a turned tank across (5..8, 6) and an upright one at (6, 5..8).
        let both = check(&[row("tank", 5, 6, 1), row("tank", 6, 5, 0)]);
        assert_eq!(both[0], None);
        assert!(both[1].as_deref().unwrap().contains("overlaps tank at bay (6,6)"), "{both:?}");
        // Mounts.
        assert!(check(&[row("tank", 0, 0, 0)])[0].as_deref().unwrap().contains("open ground"));
        assert!(check(&[row("vent", 6, 6, 0)])[0].as_deref().unwrap().contains("needs floors"));
        assert_eq!(check(&[row("vent", 1, 1, 0)]), vec![None]);
        assert!(check(&[row("wide", 3, 5, 0)]).iter().all(Option::is_none), "all ground");
        assert!(check(&[row("wide", 3, 3, 0)])[0].as_deref().unwrap().contains("straddles"));
        assert!(check(&[row("wide", 2, 0, 0)])[0].as_deref().unwrap().contains("flat roof"));
        // Door approach.
        assert!(check(&[row("pump", 1, 4, 0)])[0].as_deref().unwrap().contains("door approach at bay (1,4)"));
        // Unknown piece and a port outside its piece.
        assert!(check(&[row("nope", 6, 6, 0)])[0].as_deref().unwrap().contains("not in the kit library"));
        assert!(check(&[row("bad_port", 6, 6, 0)])[0].as_deref().unwrap().contains("port p0 leaves the piece"));
    }

    #[test]
    fn equipment_check_keeps_bounds_and_ports_on_occupied_tiles_of_the_variant_mask() {
        // 2x2 tiles (8x8 bays), tile (1, 0) empty.
        let mask = crate::construction::FootprintMatrix { width: 2, depth: 2, cells: vec![1, 0, 1, 1] };
        let floors = HashMap::new();
        let approaches = HashSet::new();
        let plot = EquipmentPlot { size: UVec2::new(8, 8), floors: &floors, approaches: &approaches, tile_mask: Some(&mask) };
        let specs = specs();
        // Upright tank at (5, 4): bays (5, 4..7), tile (1, 1): fine.
        assert_eq!(equipment_row_problems(&plot, &[row("tank", 5, 4, 0)], &specs), vec![None]);
        // Upright tank at (5, 2) reaches into empty tile (1, 0).
        let p = equipment_row_problems(&plot, &[row("tank", 5, 2, 0)], &specs);
        assert!(p[0].as_deref().unwrap().contains("bay (5,2) lies on empty tile (1,0)"), "{p:?}");
        // Tank turned twice: the kit-south port (2, 0) moves to the far end (2, 12) -> last bay.
        let tank = &specs["tank"];
        assert_eq!(tank.rotate_local(2.0, 0.0, 0), (2.0, 0.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 1), (12.0, 2.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 2), (2.0, 12.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 3), (0.0, 2.0));
        // Turned once at (2, 3): bays (2..5, 3) -> tile (0,0) and (1,0)=empty for bays 4..5.
        let p = equipment_row_problems(&plot, &[row("tank", 2, 3, 1)], &specs);
        assert!(p[0].as_deref().unwrap().contains("empty tile (1,0)"), "{p:?}");
        // Without a mask (draft package) the same row passes.
        let draft = EquipmentPlot { tile_mask: None, ..plot };
        assert_eq!(equipment_row_problems(&draft, &[row("tank", 2, 3, 1)], &specs), vec![None]);
    }

    #[test]
    fn shipped_kit_ports_stay_inside_their_rotated_piece_at_every_turn() {
        let book = EquipmentSpecBook::load_default();
        assert!(book.errors.is_empty(), "{:?}", book.errors);
        assert!(book.pieces.len() > 10);
        let mut ports = 0;
        for spec in book.pieces.values() {
            for turn in 0..4u8 {
                let (w, d) = spec.footprint(turn);
                for port in &spec.ports {
                    let (x, y) = spec.rotate_local(port.local_m.0, port.local_m.1, turn);
                    assert!(
                        (-1e-3..=w as f32 * 4.0 + 1e-3).contains(&x) && (-1e-3..=d as f32 * 4.0 + 1e-3).contains(&y),
                        "{} port {} turn {turn}: ({x}, {y}) outside {w}x{d}",
                        spec.piece_id,
                        port.id
                    );
                    ports += 1;
                }
            }
        }
        assert!(ports > 0);
    }

    #[test]
    fn package_report_names_the_first_skipped_row_and_entrances_expose_it_by_profile_id() {
        let bays = serde_json::json!({
            "width": 8, "depth": 8,
            "cells": [{"x": 0, "y": 0, "floors": 2}],
            "equipment": [
                {"piece_id": "tank", "x": 2, "y": 2, "turn": 0},
                {"piece_id": "tank", "x": 0, "y": 0, "turn": 0}
            ]
        });
        // PK-0: only the bad row is reported (and skipped); the good tank stays.
        assert_eq!(package_equipment_problems(&bays, None, &specs()).len(), 1);
        assert_eq!(rear_pad_bays(5), 3);
        assert_eq!(rear_pad_bays(8), 0);
        let reason = package_equipment_problem(&bays, None, &specs()).unwrap();
        assert!(reason.starts_with("tank at bay (0,0) turn 0"), "{reason}");
        let entrances = StudioEntrances::default().with_equipment_verdicts(StudioEquipmentVerdicts(
            HashMap::from([("refinery.v1".to_owned(), reason.clone())]),
        ));
        assert_eq!(entrances.equipment_problem("refinery.v1-p2"), Some(reason.as_str()));
        assert_eq!(entrances.equipment_problem("other"), None);
    }
}
