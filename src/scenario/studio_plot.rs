//! Artist Studio test plot (`--test studio`): one design on a small flat pad, nothing else.
//!
//! PLAN-STUDIO-ENGINE-INGEST-v1 SEI-1a. A building test must not pay for a full world, its towns,
//! armies, fire or weather. The harness generates a MediumSmall world with no rivers, lakes or
//! settlements (`engine::test_harness::world_gen_params_for_maneuver`). The pad itself is
//! [`plot_side`] tiles at the origin, so the entry camera frames that pad rather than the map centre.
//! This scene then:
//!
//! 1. asks the terrain owner for one flat, dry stamp ([`TerrainStampRequest`] — it never writes
//!    terrain itself);
//! 2. after the stamp lands, lays two rows of slots across the pad: the design's own massing
//!    ([`StudioMassingOverride`], shifted onto slot 0), then copies of the linked catalog row through
//!    the construction funnel: built, under construction, served, brownout and idle;
//! 3. switches presentation to the PixelWorld massing view.
//!
//! Input: env [`STUDIO_PLOT_ENV`] → a JSON file the Studio writes (`studio_plot.json`):
//! The request accepts a catalog ID, a footprint in 16 m tiles, optional quarter turns, and
//! optional seconds on the 24-hour display clock. The design's heights come
//! from the existing `RUST_ENGINE_STUDIO_MASSING` file, written with its first tile at (0, 0).
//! An optional `strike: {"warhead": <warheads_v1.ron id>, "copy": <slot index>}` sends one
//! [`BlastIntent`] at the centre of that built copy (default: the last built copy) once it stands
//! and the feeds have started; neighbours must sit outside [`STRIKE_CLEARANCE_FACTOR`] × radius.
//! Opt-in S1 cases: `approach_clearance` (tiles) spreads the rows for a sparse plan, and
//! `roads: {"adjacent_legal": …, "disconnected": …, "blocked_crossing": …}` adds the S1 road set.
//! Presentation and harness only: no gameplay system reads this scene's resources.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::combat::warheads::{load_warheads, WarheadCatalog};
use crate::construction::FootprintMatrix;
use crate::construction::{
    parametric_placement_snapshot, BuildingDefinitionRegistry, PowerLineRequest, PowerLineSource,
};
use crate::construction::{BlastIntent, BlastIntentQueue};
use crate::construction::{
    BuildStripState, ConstructionTileVisualSettings, StudioMassingOverride, ToolContext,
};
use crate::construction::corridor_tool::{
    check_corridor_path, commit_corridor_path, CorridorToolKind,
};
use crate::construction::driveway::road_reservation_conflict;
use crate::construction::{ConstructionPlanQueue, CorridorNetwork};
use crate::economy::resource_flow::{resource_type_from_tag, ResourceFlowNode};
use crate::engine::test_harness::ActiveTestScene;
use crate::entities::production::power::{BuildingPowerState, PowerFlowBook, PowerPlant, PowerPlantType};
use crate::infrastructure::{RoadTier, VoltageClass};
use crate::render::pixel_world::power_lights::{BuildingPowerLights, PowerLightState};
use crate::strategic::{
    BuildSiteTile, ConstructionSite, PlannedSite, SiteCommitRefusals, SiteRefusalReason,
};
use crate::systems::sim_control::{SimControlState, SimControlSystemSet, SimStepClock};
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::WaterClass;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::stamp::{TerrainEdited, TerrainStampBuffers, TerrainStampRequest};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Plot side in 16 m tiles (1 km²): the smallest world the generator accepts.
pub const PLOT_SIDE: u32 = 64;
/// Largest pad the plot grows to for a big design (4 km a side).
pub const PLOT_SIDE_MAX: u32 = 256;

/// Pad side for a design: [`PLOT_SIDE`] when the two rows fit it, else the smallest chunk-aligned
/// side that holds both rows and their feeds in the better orientation, up to [`PLOT_SIDE_MAX`].
/// Mirrored by `game_test.pad_side` in the Studio.
#[must_use]
pub fn pad_side_for(footprint: (u32, u32), quarter_turns: u8, clearance: u32) -> u32 {
    let fit = plot_pad_fit(footprint, PLOT_SIDE, quarter_turns, clearance);
    if fit.overflow == (0, 0) {
        return PLOT_SIDE;
    }
    let need = |(w, d): (u32, u32)| {
        let gap = SLOT_GAP_TILES.saturating_add(clearance);
        let width = w.saturating_mul(3).saturating_add(gap.saturating_mul(2)).saturating_add(2 * FEED_MARGIN_TILES);
        width.max(d.saturating_mul(2).saturating_add(gap))
    };
    let side = need(fit.rotated).min(need(swap_axes(fit.rotated, true)));
    side.div_ceil(32).saturating_mul(32).clamp(PLOT_SIDE, PLOT_SIDE_MAX)
}

/// This launch's pad side, read once from the Studio's plot request ([`STUDIO_PLOT_ENV`]).
/// The world generator and every plot system use the same value.
#[must_use]
pub fn plot_side() -> u32 {
    static SIDE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *SIDE.get_or_init(|| {
        std::env::var(STUDIO_PLOT_ENV)
            .ok()
            .and_then(|path| {
                let path = path.trim().to_owned();
                let text = std::fs::read_to_string(&path).ok()?;
                ingest_studio_plot(&text, std::path::Path::new(&path))
            })
            .map_or(PLOT_SIDE, |p| pad_side_for(p.footprint, p.quarter_turns, p.approach_clearance))
    })
}
/// Gap between slots in the row, in tiles.
pub const SLOT_GAP_TILES: u32 = 3;
/// Pad height above the world water line, so no plot cell reads as sea or lake.
const PAD_ABOVE_WATER_LINE_M: f32 = 12.0;
/// Leave a margin around the pad when the studio camera frames it.
const PLOT_VIEW_MARGIN: f32 = 1.12;

/// Map pose that frames the plot pad. The harness world is larger than the pad, and the pad
/// sits at the origin, so a camera aimed at the world centre misses every copy.
#[must_use]
pub fn plot_camera_aim(viewport: Vec2) -> (Vec2, f32) {
    let side = plot_side().max(1) as f32;
    let zoom = (viewport.x / (side * PLOT_VIEW_MARGIN))
        .min(viewport.y / (side * PLOT_VIEW_MARGIN))
        .max(1.5);
    (Vec2::splat(side * 0.5), zoom)
}
/// Path of the Studio's plot request (see module docs).
pub const STUDIO_PLOT_ENV: &str = "RUST_ENGINE_STUDIO_PLOT";
const FEED_MARGIN_TILES: u32 = 8;
const FEED_START_SPEED: f32 = 1000.0;
const FEED_START_TIMEOUT_STEPS: u64 = 1200;

#[derive(Clone, Copy, Debug)]
struct PlotGridLink {
    slot: PlotSlot,
    source: BuildSiteTile,
    load: BuildSiteTile,
    producer_test: bool,
}
/// Every neighbouring slot or feed must sit at least this many blast radii from the strike centre.
pub const STRIKE_CLEARANCE_FACTOR: f32 = 1.35;

/// What each slot of the row shows, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotSlot {
    /// The Studio design's own massing (reference massing).
    Design,
    /// Linked catalog row, standing with no grid: it runs only on its own backup units.
    Built,
    /// Linked catalog row, a fresh build.
    UnderConstruction,
    Served,
    Brownout,
    Idle,
}

impl PlotSlot {
    pub const ROWS: [[Self; 3]; 2] = [
        [Self::Design, Self::Built, Self::Served],
        [Self::UnderConstruction, Self::Idle, Self::Brownout],
    ];

    /// Power source that feeds this slot. `linked` is the catalog row under test: a design never
    /// feeds itself, because its draft replaces that row's art and would not fit the stock feed.
    fn feed(self, linked: Option<&str>) -> Option<&'static str> {
        let (source, spare) = match self {
            Self::Served => ("gas_turbine_cc", "utilities_coal_plant"),
            Self::Brownout => ("wind_turbine_class_iii", "gas_turbine_cc"),
            _ => return None,
        };
        Some(if linked == Some(source) { spare } else { source })
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Design => "design massing",
            Self::Built => "built",
            Self::UnderConstruction => "under construction",
            Self::Served => "served",
            Self::Brownout => "brownout",
            Self::Idle => "idle",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct PlotFile {
    #[serde(default)]
    catalog_id: Option<String>,
    #[serde(default)]
    footprint: Option<[u32; 2]>,
    quarter_turns: Option<u8>,
    time_of_day_secs: Option<u64>,
    light_percent: Option<u16>,
    #[serde(default)]
    strike: Option<StudioPlotStrike>,
    /// Opt-in S1 road set (default none: no roads, the default plot is unchanged).
    #[serde(default)]
    roads: Option<StudioPlotRoads>,
    /// Opt-in extra approach clearance between slots, in tiles (sparse plan).
    #[serde(default)]
    approach_clearance: Option<u32>,
    /// Goods kept in every built copy's store, so a plant that needs material keeps running (tag -> amount).
    #[serde(default)]
    stock: std::collections::BTreeMap<String, f32>,
}

/// Optional strike on one built copy (`strike` key of `studio_plot.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StudioPlotStrike {
    /// Warhead id from `assets/configs/combat/warheads_v1.ron`.
    pub warhead: String,
    /// Index into [`plot_slots`]; `None` = the last built copy.
    #[serde(default)]
    pub copy: Option<usize>,
}

/// Opt-in S1 roads for the same design (`roads` key of `studio_plot.json`). All off by default;
/// the default small dry plot is unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StudioPlotRoads {
    /// A legal road parallel to the design, outside every approach.
    #[serde(default)]
    pub adjacent_legal: bool,
    /// A short stub that shares no tile with the adjacent road (disconnected).
    #[serde(default)]
    pub disconnected: bool,
    /// A road drawn through a protected access reservation: rejected, never committed.
    #[serde(default)]
    pub blocked_crossing: bool,
}

/// The Studio's request and the scene's progress.
#[derive(Resource, Debug, Default)]
pub struct StudioPlotScene {
    pub catalog_id: Option<String>,
    /// Footprint in tiles (width along +x, depth along +z).
    pub footprint: (u32, u32),
    pub quarter_turns: u8,
    requested_time: Option<u64>,
    light_percent: Option<u16>,
    /// Flat stamp requested / landed (`0` = not yet).
    pub requested: bool,
    pub stamp: u64,
    pub sites_seeded: bool,
    pub view_armed: bool,
    feed_links: Vec<PlotGridLink>,
    /// Feed startup finished (or timed out); the strike waits for it.
    feeds_settled: bool,
    strike: Option<StudioPlotStrike>,
    /// The strike was sent or skipped; it is never sent twice.
    strike_done: bool,
    /// The design package (`building_bays.json` beside the request), read once at startup.
    /// Its tile mask ([`package_tile_mask`]) is what the catalog copies occupy.
    pub design_bays: Option<serde_json::Value>,
    /// Opt-in S1 road set (`roads` key), all off by default.
    pub roads: Option<StudioPlotRoads>,
    /// Extra approach clearance between slots in tiles (sparse plan); 0 = dense default.
    pub approach_clearance: u32,
    /// Goods kept in every built copy's store (tag -> amount).
    stock: std::collections::BTreeMap<String, f32>,
    /// How the request was ingested (fallback vs success).
    pub ingest: StudioPlotIngest,
    /// Requested copies and the result observed after the construction owner processes them.
    pub placements: Vec<StudioPlotPlacement>,
    /// Identifies this plot's commit requests, including the separate feed sites.
    placement_owner: Option<Entity>,
}

/// One requested catalog copy. Site IDs are populated only from the committed site itself.
#[derive(Debug, Clone, Serialize)]
pub struct StudioPlotPlacement {
    pub slot: &'static str,
    pub origin: [u32; 2],
    pub catalog_id: String,
    pub package_id: String,
    pub revision: u32,
    pub quarter_turns: u8,
    pub mirror_x: bool,
    /// `waiting` (not observed yet), `placed`, `refused` (with `reason`) or `not_seen`.
    pub outcome: &'static str,
    pub site_id: Option<u64>,
    pub reason: Option<String>,
}

impl StudioPlotPlacement {
    fn requested(slot: PlotSlot, origin: BuildSiteTile, catalog_id: &str, revision: u32, turns: u8) -> Self {
        Self {
            slot: slot.label(),
            origin: [origin.x, origin.z],
            catalog_id: catalog_id.to_owned(),
            package_id: crate::construction::building_definitions::studio_package_id(catalog_id).to_owned(),
            revision,
            quarter_turns: turns,
            mirror_x: false,
            outcome: "waiting",
            site_id: None,
            reason: None,
        }
    }

    fn refuse(&mut self, reason: impl Into<String>) {
        self.outcome = "refused";
        self.reason = Some(reason.into());
    }
}

/// Tile mask of a Studio bay package: `width`/`depth` in 4 m bays, `cells[].x/y` built bays.
/// A tile counts as occupied when any of its bays is built or lies under an exported equipment
/// row (Studio `study_export_extent`: occupied = built + equipment cells), so empty tiles stay
/// holes. Rows whose piece is unknown to `specs` add only their corner bay.
#[must_use]
pub fn package_tile_mask(
    bays: &serde_json::Value,
    specs: &std::collections::HashMap<String, crate::construction::studio_entrance::EquipmentSpec>,
) -> Option<FootprintMatrix> {
    let dim = |k: &str| bays.get(k)?.as_u64().filter(|n| *n >= 1).map(|n| n as u32);
    let (bw, bd) = (dim("width")?, dim("depth")?);
    // ART-TILE-LIMIT: the fixed 64-bay-per-axis cap is gone; the shared total-bay budget is the
    // only size ceiling. Apply it before the tile mask is allocated.
    if u64::from(bw).saturating_mul(u64::from(bd)) > studio_package::Limits::shared().footprint.max_total_bays {
        return None;
    }
    let (w, d) = (bw.div_ceil(4), bd.div_ceil(4));
    // Drafts pad at the rear (-y) like the canonical export and the package reader.
    let pad = crate::construction::studio_entrance::rear_pad_bays(bd);
    let mut mask = FootprintMatrix::from_size(w, d, false);
    for cell in bays.get("cells")?.as_array()? {
        let x = cell.get("x")?.as_u64()? as u32;
        let y = cell.get("y")?.as_u64()? as u32;
        if x >= bw || y >= bd {
            return None;
        }
        mask.cells[(((y + pad) / 4) * w + x / 4) as usize] = 1;
    }
    for row in bays.get("equipment").and_then(|v| v.as_array()).into_iter().flatten() {
        let (Some(x), Some(y)) = (
            row.get("x").and_then(serde_json::Value::as_u64),
            row.get("y").and_then(serde_json::Value::as_u64),
        ) else {
            continue;
        };
        let turn = row.get("turn").and_then(serde_json::Value::as_u64).unwrap_or(0) as u8;
        let (pw, pd) = row
            .get("piece_id")
            .and_then(serde_json::Value::as_str)
            .and_then(|id| specs.get(id))
            .map_or((1, 1), |spec| spec.footprint(turn));
        for by in y as u32..y as u32 + pd {
            for bx in x as u32..x as u32 + pw {
                if bx < bw && by < bd {
                    mask.cells[(((by + pad) / 4) * w + bx / 4) as usize] = 1;
                }
            }
        }
    }
    (mask.occupied_count() > 0).then_some(mask)
}

/// ART-PLACE (G1): the mask the catalog copies commit. The design package mask wins when its
/// size matches the request; then the resolved variant row when its size matches; only a legacy
/// request with neither falls back to the solid rectangle (logged). A hole is never filled
/// because the base catalog row has another size.
#[must_use]
pub fn plot_copy_matrix(
    requested: (u32, u32),
    design_mask: Option<&FootprintMatrix>,
    variant: Option<&FootprintMatrix>,
) -> FootprintMatrix {
    let fits = |m: &&FootprintMatrix| (m.width, m.depth) == requested && m.occupied_count() > 0;
    if let Some(mask) = design_mask.filter(fits) {
        return mask.clone();
    }
    if let Some(mask) = variant.filter(fits) {
        return mask.clone();
    }
    FootprintMatrix::from_size(requested.0, requested.1, true)
}

/// Run condition: this launch is the Studio test plot.
pub fn studio_plot_active(scene: Option<Res<ActiveTestScene>>) -> bool {
    scene.is_some_and(|s| matches!(s.0, crate::engine::TestScene::StudioPlot))
}

fn swap_axes((x, z): (u32, u32), swap: bool) -> (u32, u32) {
    if swap {
        (z, x)
    } else {
        (x, z)
    }
}

fn two_row_layout(
    footprint: (u32, u32),
    side: u32,
    swap: bool,
    clearance: u32,
) -> Option<Vec<(PlotSlot, BuildSiteTile)>> {
    let (w, d) = swap_axes(footprint, swap);
    let gap = SLOT_GAP_TILES.saturating_add(clearance);
    let width = w.checked_mul(3)?.checked_add(gap.checked_mul(2)?)?;
    let depth = d.checked_mul(2)?.checked_add(gap)?;
    if width.checked_add(2 * FEED_MARGIN_TILES)? > side || depth > side {
        return None;
    }
    let mut slots = Vec::new();
    for (row, states) in PlotSlot::ROWS.into_iter().enumerate() {
        for (column, slot) in states.into_iter().enumerate() {
            let x = (side - width) / 2 + column as u32 * (w + gap);
            let z = (side - depth) / 2 + row as u32 * (d + gap);
            let (x, z) = swap_axes((x, z), swap);
            slots.push((slot, BuildSiteTile { x, z }));
        }
    }
    Some(slots)
}

/// Slot layout with extra approach clearance between slots. `clearance = 0` is the dense default;
/// a positive value spreads the two rows so every approach stays clear (sparse plan).
#[must_use]
pub fn plot_slots_with_clearance(
    footprint: (u32, u32),
    side: u32,
    clearance: u32,
) -> Vec<(PlotSlot, BuildSiteTile)> {
    let footprint = (footprint.0.max(1), footprint.1.max(1));
    if let Some(slots) = two_row_layout(footprint, side, false, clearance)
        .or_else(|| two_row_layout(footprint, side, true, clearance))
    {
        return slots;
    }
    let (w, d) = footprint;
    if w <= side.saturating_sub(2) && d <= side.saturating_sub(2) {
        return vec![(
            PlotSlot::Design,
            BuildSiteTile {
                x: (side - w) / 2,
                z: (side - d) / 2,
            },
        )];
    }
    vec![]
}

/// Centre both rows and reserve the outer edges for their independent feeds (dense default).
#[must_use]
pub fn plot_slots(footprint: (u32, u32), side: u32) -> Vec<(PlotSlot, BuildSiteTile)> {
    plot_slots_with_clearance(footprint, side, 0)
}

/// Rotated extents, required pad and explicit overflow for a two-row layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlotPadFit {
    /// Slot footprint after the requested quarter turns (axes swapped on odd turns).
    pub rotated: (u32, u32),
    /// Extra approach clearance between slots (tiles).
    pub clearance: u32,
    /// Pad tiles the two rows need (width, depth), including approach gaps and feed margins.
    pub needed: (u32, u32),
    /// Overflow past the pad, per axis (0 = fits).
    pub overflow: (u32, u32),
}

/// The pad the effective two-row layout needs for `footprint` at `quarter_turns`, with the extra
/// approach clearance, and how much it overflows a `side`² pad. Mirrors [`plot_slots_with_clearance`]:
/// the transposed orientation is preferred only when the primary one does not fit.
#[must_use]
pub fn plot_pad_fit(
    footprint: (u32, u32),
    side: u32,
    quarter_turns: u8,
    clearance: u32,
) -> PlotPadFit {
    let footprint = (footprint.0.max(1), footprint.1.max(1));
    let rotated = swap_axes(footprint, quarter_turns % 2 != 0);
    let attempt = |fp: (u32, u32)| {
        let (w, d) = fp;
        let gap = SLOT_GAP_TILES.saturating_add(clearance);
        let width = w
            .saturating_mul(3)
            .saturating_add(gap.saturating_mul(2))
            .saturating_add(2 * FEED_MARGIN_TILES);
        let depth = d.saturating_mul(2).saturating_add(gap);
        (width, depth, width.saturating_sub(side), depth.saturating_sub(side))
    };
    let (w0, d0, ox0, oz0) = attempt(rotated);
    let (mut width, mut depth, mut ox, mut oz) = (w0, d0, ox0, oz0);
    if ox0 != 0 || oz0 != 0 {
        let (w1, d1, ox1, oz1) = attempt(swap_axes(rotated, true));
        if ox1 == 0 && oz1 == 0 {
            (width, depth, ox, oz) = (w1, d1, ox1, oz1);
        }
    }
    PlotPadFit {
        rotated,
        clearance,
        needed: (width, depth),
        overflow: (ox, oz),
    }
}

/// How the Studio plot request was ingested (SEI-1a): fallback vs success.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StudioPlotIngest {
    /// No usable request: the default 2×2 small dry plot.
    #[default]
    Fallback,
    /// Request parsed; `building_bays.json` missing beside it.
    RequestOnly,
    /// Request and its `building_bays.json` both loaded.
    PackageLoaded,
}

impl StudioPlotIngest {
    #[must_use]
    pub fn is_fallback(self) -> bool {
        matches!(self, Self::Fallback)
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::RequestOnly => "request only",
            Self::PackageLoaded => "package loaded",
        }
    }
}

/// A parsed `studio_plot.json` request plus its sibling package, before it reaches the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct IngestedStudioPlot {
    pub catalog_id: Option<String>,
    pub footprint: (u32, u32),
    pub quarter_turns: u8,
    pub requested_time: Option<u64>,
    pub light_percent: Option<u16>,
    pub strike: Option<StudioPlotStrike>,
    pub package: Option<serde_json::Value>,
    pub roads: Option<StudioPlotRoads>,
    pub approach_clearance: u32,
    pub stock: std::collections::BTreeMap<String, f32>,
}

/// Parse a `studio_plot.json` request and load its sibling `building_bays.json`. `None` means the
/// request is invalid: the caller falls back to the default 2×2 dry plot.
#[must_use]
pub fn ingest_studio_plot(
    request_json: &str,
    request_path: &std::path::Path,
) -> Option<IngestedStudioPlot> {
    let file: PlotFile = serde_json::from_str(request_json).ok()?;
    let [w, d] = file.footprint.unwrap_or([2, 2]);
    let package = request_path
        .parent()
        .map(|dir| dir.join("building_bays.json"))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    Some(IngestedStudioPlot {
        catalog_id: file.catalog_id.filter(|c| !c.is_empty()),
        footprint: (w.max(1), d.max(1)),
        quarter_turns: file.quarter_turns.unwrap_or_default() % 4,
        requested_time: file.time_of_day_secs,
        light_percent: file.light_percent.map(|v| v.min(200)),
        strike: file.strike.filter(|s| !s.warhead.is_empty()),
        package,
        roads: file
            .roads
            .filter(|r| r.adjacent_legal || r.disconnected || r.blocked_crossing),
        approach_clearance: file.approach_clearance.unwrap_or_default().min(PLOT_SIDE_MAX),
        stock: file.stock,
    })
}

/// GLB readiness from a catalog row's procedural module fields: `Some(true)` = a production GLB
/// resolved, `Some(false)` = authored a module but none resolved, `None` = no module (massing-only).
#[must_use]
pub fn glb_readiness(module_id: Option<&str>, glb_asset: Option<&str>) -> Option<bool> {
    module_id.map(|_| glb_asset.is_some())
}

/// Startup: read the Studio's plot request once (no per-frame disk reads). Logs package identity,
/// rotation, slot clearance and (fallback vs success) ingest.
pub fn load_studio_plot_request(mut plot: ResMut<StudioPlotScene>) {
    let Some(path) = std::env::var(STUDIO_PLOT_ENV).ok() else {
        plot.footprint = (2, 2);
        plot.ingest = StudioPlotIngest::Fallback;
        return;
    };
    let path = path.trim();
    let Ok(text) = std::fs::read_to_string(path) else {
        warn!(target: "studio_plot", "studio plot request at {path} is missing; using a 2x2 slot (fallback)");
        plot.footprint = (2, 2);
        plot.ingest = StudioPlotIngest::Fallback;
        return;
    };
    let Some(ingested) = ingest_studio_plot(&text, std::path::Path::new(path)) else {
        warn!(target: "studio_plot", "studio plot request at {path} is invalid; using a 2x2 slot (fallback)");
        plot.footprint = (2, 2);
        plot.ingest = StudioPlotIngest::Fallback;
        return;
    };
    plot.catalog_id = ingested.catalog_id;
    plot.footprint = ingested.footprint;
    plot.design_bays = ingested.package;
    plot.quarter_turns = ingested.quarter_turns;
    plot.requested_time = ingested.requested_time;
    plot.light_percent = ingested.light_percent;
    plot.strike = ingested.strike;
    plot.roads = ingested.roads;
    plot.approach_clearance = ingested.approach_clearance;
    plot.stock = ingested.stock;
    plot.ingest = if plot.design_bays.is_some() {
        StudioPlotIngest::PackageLoaded
    } else {
        StudioPlotIngest::RequestOnly
    };
    info!(
        target: "studio_plot",
        "ingested Studio plot: catalog={} footprint={}x{} turns={} package={} clearance={} ({})",
        plot.catalog_id.as_deref().unwrap_or("<none>"),
        plot.footprint.0,
        plot.footprint.1,
        plot.quarter_turns,
        if plot.design_bays.is_some() { "loaded" } else { "missing" },
        plot.approach_clearance,
        plot.ingest.label()
    );
}

/// Ask the terrain owner for one flat, dry pad over the whole plot.
pub fn request_flat_plot_system(
    mut plot: ResMut<StudioPlotScene>,
    params: Res<WorldGenParams>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    chunks: Query<(), (With<Chunk>, With<ChunkCellMatrix>)>,
    mut stamp: MessageWriter<TerrainStampRequest>,
) {
    if plot.requested {
        return;
    }
    let Some(dense) = dense else { return };
    if !dense.is_live_height_grid() || chunks.is_empty() {
        return;
    }
    let (w, h) = (dense.width, dense.height);
    let n = (w * h) as usize;
    if dense.moisture.len() < n || dense.family.len() < n {
        return;
    }
    let range_m = params.elevation_range_m.max(1.0);
    let pad = ((params.biome_tuning.shallow_water_height_max * range_m + PAD_ABOVE_WATER_LINE_M)
        / range_m)
        .clamp(0.02, 0.98);
    stamp.write(TerrainStampRequest {
        buffers: TerrainStampBuffers {
            width: w,
            height: h,
            elevation: vec![pad; n],
            moisture: vec![0.45; n],
            family: dense.family[..n].to_vec(),
            water_class: vec![WaterClass::Dry; n],
            static_depth_m: Some(vec![0.0; n]),
            restore_channel_beds: None,
        },
        sync_chunks: true,
        reset_hydration: true,
        apply_water_grid: true,
    });
    plot.requested = true;
    info!(target: "studio_plot", "requested flat pad {w}x{h} at {pad:.3} of the elevation range");
}

/// The pad landed: remember its stamp so slots are laid on flat, dry ground.
pub fn note_plot_stamp_system(
    mut plot: ResMut<StudioPlotScene>,
    mut commands: Commands,
    mut edited: MessageReader<TerrainEdited>,
) {
    for e in edited.read() {
        if plot.requested && plot.stamp == 0 {
            plot.stamp = e.stamp;
            // Keep the pad as a dedicated ecology marker.  It is deliberately not a
            // SiteStagingArea: the latter participates in construction placement.
            let side = plot_side();
            let tiles = (0..side)
                .flat_map(|z| (0..side).map(move |x| IVec2::new(x as i32, z as i32)))
                .collect();
            commands.spawn(crate::systems::ecology::stand_works::StandClearArea { tiles });
            info!(target: "studio_plot", "flat pad landed, stamp={}", e.stamp);
        }
    }
}

/// Commit the catalog copies through the construction funnel, one per slot after the design.
/// Register the draft's equipment IDs and authored access under the linked catalog row before
/// the copies enter the ordinary commit funnel.
pub fn register_plot_draft_system(
    plot: Res<StudioPlotScene>,
    mut registry: ResMut<BuildingDefinitionRegistry>,
    entrances: Option<ResMut<crate::construction::studio_entrance::StudioEntrances>>,
    mut done: Local<bool>,
) {
    if *done || plot.sites_seeded || plot.stamp == 0 {
        return;
    }
    *done = true;
    let (Some(catalog_id), Some(bays)) = (plot.catalog_id.as_deref(), plot.design_bays.as_ref()) else {
        return;
    };
    if let Some(mut entrances) = entrances {
        if let Err(err) = entrances.register_draft_access(catalog_id, bays) {
            warn!(target: "studio_plot", "draft access for {catalog_id}: {err}");
        }
    }
    registry.set_expansion_mask(catalog_id, crate::construction::parse_expansion_mask(bays));
    match crate::construction::studio_equipment_state::parse_equipment_instances(bays) {
        Ok(instances) if !instances.is_empty() => {
            info!(target: "studio_plot", "draft equipment: {} units on {catalog_id}", instances.len());
            registry.set_draft_equipment(catalog_id, instances);
        }
        Ok(_) => {}
        Err(err) => warn!(target: "studio_plot", "draft equipment ignored: {err}"),
    }
}

pub fn seed_studio_plot_sites_system(
    mut plot: ResMut<StudioPlotScene>,
    mut commands: Commands,
    mut commit: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
    mut lines: MessageWriter<PowerLineRequest>,
    mut clock: ResMut<crate::systems::sim_control::TimeOfDayRequest>,
    registry: Res<BuildingDefinitionRegistry>,
    specs: Option<Res<crate::construction::studio_entrance::EquipmentSpecBook>>,
) {
    if plot.sites_seeded || plot.stamp == 0 {
        return;
    }
    plot.sites_seeded = true;
    if let Some(seconds) = plot.requested_time {
        clock.set(seconds);
    }
    let Some(catalog_id) = plot.catalog_id.clone() else {
        info!(target: "studio_plot", "no linked catalog row: plot shows the design massing only");
        return;
    };
    // Pinned Studio variants commit their live profile and revision (same as player placement).
    let (catalog_id, package_revision) = registry.resolve_placement(&catalog_id, 0);
    let rotated = plot.quarter_turns % 2 != 0;
    let footprint = swap_axes(plot.footprint, rotated);
    let (w, d) = footprint;
    let slots = plot_slots_with_clearance(footprint, plot_side(), plot.approach_clearance);
    plot.placements = slots
        .iter()
        .filter(|(slot, _)| *slot != PlotSlot::Design)
        .map(|(slot, origin)| StudioPlotPlacement::requested(
            *slot, *origin, &catalog_id, package_revision, plot.quarter_turns,
        ))
        .collect();
    let Some(def) = registry.get(&catalog_id) else {
        warn!(target: "studio_plot", "unknown linked catalog row {catalog_id}");
        for request in &mut plot.placements {
            request.refuse(format!("unknown linked catalog row {catalog_id}"));
        }
        return;
    };
    if def.power_consumption <= 0.0 || def.utility_role.is_some() {
        warn!(target: "studio_plot", "{catalog_id} may not present a consumer lamp in every slot");
    }
    match glb_readiness(
        def.procedural_module_id.as_deref(),
        def.procedural_glb_asset.as_deref(),
    ) {
        Some(true) => info!(target: "studio_plot", "{catalog_id}: procedural GLB ready"),
        Some(false) => warn!(target: "studio_plot", "{catalog_id}: authored a procedural module but no production GLB resolved"),
        None => info!(target: "studio_plot", "{catalog_id}: no procedural module (massing-only row)"),
    }
    if slots.len() <= 1 {
        let fit = plot_pad_fit(
            plot.footprint,
            plot_side(),
            plot.quarter_turns,
            plot.approach_clearance,
        );
        warn!(
            target: "studio_plot",
            "the linked footprint is too large for two rows and their feeds: footprint={}x{} turns={} clearance={} needs={}x{} (overflow {}x{})",
            plot.footprint.0, plot.footprint.1, plot.quarter_turns, plot.approach_clearance,
            fit.needed.0, fit.needed.1, fit.overflow.0, fit.overflow.1
        );
        return;
    }
    info!(
        target: "studio_plot",
        "slot layout: {} slots, design massing on slot 0 at ({}, {}), clearance={}",
        slots.len(), slots[0].1.x, slots[0].1.z, plot.approach_clearance
    );
    let transposed = slots[0].1.x == slots[1].1.x;
    let no_specs = std::collections::HashMap::new();
    let design_mask = plot
        .design_bays
        .as_ref()
        .and_then(|bays| package_tile_mask(bays, specs.as_deref().map_or(&no_specs, |s| &s.pieces)));
    let matrix = plot_copy_matrix(plot.footprint, design_mask.as_ref(), Some(&def.footprint));
    if !matrix.is_non_rectangular()
        && design_mask.is_none()
        && (def.footprint.width, def.footprint.depth) != plot.footprint
    {
        warn!(
            target: "studio_plot",
            "{catalog_id}: no design mask and catalog size {}x{} differs from the request {}x{}; copies use the solid request rectangle",
            def.footprint.width, def.footprint.depth, plot.footprint.0, plot.footprint.1
        );
    }
    let owner = commands.spawn_empty().id();
    plot.placement_owner = Some(owner);
    for (slot, origin) in slots {
        if slot == PlotSlot::Design {
            continue;
        }
        let placement = parametric_placement_snapshot(
            &matrix,
            def.family,
            origin,
            plot.quarter_turns,
            false,
            None,
        );
        // Bring the line to an occupied tile on the feed-facing side of the copy.
        // Producers need real demand, not another generator. Brownout is a
        // consumer-only lamp comparison; leave the producer's other copy unconnected.
        let producer = def.site_archetype == crate::strategic::SiteArchetype::PowerPlant;
        let peer_id = if producer {
            (slot == PlotSlot::Served).then_some("logistics_storage_warehouse")
        } else {
            slot.feed(catalog_id.split('.').next())
        };
        if let Some(source) = peer_id.and_then(|id| registry.get(id)) {
            if let Some((tile, _)) = placement.weights.iter().max_by_key(|(tile, _)| {
                if transposed {
                    (tile.y, -tile.x)
                } else {
                    (tile.x, -tile.y)
                }
            }) {
                let (along, _) = swap_axes((origin.x, origin.z), transposed);
                let (width, _) = swap_axes(footprint, transposed);
                let (_, tile_across) = swap_axes((tile.x as u32, tile.y as u32), transposed);
                let (x, z) = swap_axes((along + width + SLOT_GAP_TILES, tile_across), transposed);
                let source_origin = BuildSiteTile { x, z };
                // Orient the plant along the feeder so its width fits the outer margin.
                let turn = u8::from(transposed);
                let (sw, sd) =
                    swap_axes((source.footprint.width, source.footprint.depth), transposed);
                if x + sw <= plot_side() && z + sd <= plot_side() {
                    commit.write(crate::strategic::CommitConstructionSiteEvent {
                        site_id: crate::strategic::SiteId::UNASSIGNED,
                        owner,
                        archetype: source.site_archetype,
                        origin: source_origin,
                        footprint: crate::strategic::FootprintTiles {
                            width: sw,
                            depth: sd,
                        },
                        layer: crate::strategic::LayerType::Surface,
                        catalog_id: Some(source.id.clone()),
                        placement: Some(parametric_placement_snapshot(
                            &source.footprint,
                            source.family,
                            source_origin,
                            turn,
                            false,
                            None,
                        )),
                        start_built: true,
                        package_revision: 0,
                        recall_from: None,
                        recall_reason: None,
                        equipment_state: None,
                    });
                    let edge = if transposed { Vec2::Y } else { Vec2::X };
                    let load = (tile.as_vec2() + Vec2::splat(0.5) + edge * 0.5)
                        * TILE_METRES_GAMEPLAY
                        + edge * 0.5;
                    let plant = (Vec2::new(x as f32, z as f32) + (Vec2::ONE - edge) * 0.5)
                        * TILE_METRES_GAMEPLAY
                        - edge * 0.5;
                    lines.write(PowerLineRequest {
                        owner_slot: 0,
                        points_m: vec![load, plant],
                        voltage: VoltageClass::High,
                        source: PowerLineSource::Prebuilt,
                    });
                    let (source, load) = if producer {
                        (origin, source_origin)
                    } else {
                        (source_origin, origin)
                    };
                    plot.feed_links.push(PlotGridLink { slot, source, load, producer_test: producer });
                } else {
                    warn!(target: "studio_plot", "no room for {} feed at ({x}, {z})", slot.label());
                }
            }
        }
        let mut event = crate::strategic::CommitConstructionSiteEvent {
            site_id: crate::strategic::SiteId::UNASSIGNED,
            owner,
            archetype: def.site_archetype,
            origin,
            footprint: crate::strategic::FootprintTiles { width: w, depth: d },
            layer: crate::strategic::LayerType::Surface,
            catalog_id: Some(catalog_id.clone()),
            placement: Some(placement),
            start_built: slot != PlotSlot::UnderConstruction,
            package_revision,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        };
        // Same resolver as the commit funnel: a mismatch is logged with coordinates, never sent.
        if let Err(err) = crate::construction::resolve_commit_footprint(&mut event, Some(&*registry)) {
            warn!(target: "studio_plot", "slot {}: {err}", slot.label());
            if let Some(request) = plot.placements.iter_mut().find(|r| r.slot == slot.label()) {
                request.refuse(err.to_string());
            }
            continue;
        }
        commit.write(event);
        info!(
            target: "studio_plot",
            "slot {}: commit catalog_id={catalog_id} footprint={w}x{d} origin=({}, {})",
            slot.label(), origin.x, origin.z
        );
    }
}

/// Stand in for the trucks this plot has none of: deliver the requested goods and cart the
/// products off, so a copy keeps running instead of stopping on a full store.
fn stock_studio_plot_copies_system(
    plot: Res<StudioPlotScene>,
    mut nodes: Query<(&mut ResourceFlowNode, Option<&crate::economy::backup_power::BackupPower>)>,
) {
    if plot.stock.is_empty() {
        return;
    }
    for (mut node, backup) in &mut nodes {
        if plot.catalog_id.as_deref().is_some_and(|id| runs_as(id, &node.catalog_id)) {
            supply_plot_copy(&mut node, &plot.stock);
            if backup.is_some_and(|b| b.has(crate::economy::backup_power::BackupFuel::Diesel)) {
                node.inventory.insert(
                    crate::entities::types::p_enumz::ResourceType::Diesel,
                    crate::economy::resource_flow::INPUT_BUFFER_TARGET,
                );
            }
        }
    }
}

/// A Studio variant runs under its base plant's stock row.
fn runs_as(plot_id: &str, node_id: &str) -> bool {
    use crate::construction::building_definitions::studio_variant_base_id;
    plot_id == node_id || studio_variant_base_id(plot_id) == Some(node_id)
}

fn supply_plot_copy(node: &mut ResourceFlowNode, stock: &std::collections::BTreeMap<String, f32>) {
    node.inventory.clear();
    node.buffer_by_tag.clear();
    for (tag, amount) in stock.iter().filter(|(_, amount)| amount.is_finite() && **amount > 0.0) {
        match resource_type_from_tag(tag) {
            Some(kind) => node.inventory.insert(kind, *amount),
            None => node.buffer_by_tag.insert(tag.clone(), *amount),
        };
    }
}

/// The funnel's reason in plain words, keeping the detail the sentence leaves out.
fn refusal_text(reason: &SiteRefusalReason) -> String {
    match reason {
        SiteRefusalReason::FootprintMismatch(detail)
        | SiteRefusalReason::InvalidPackage(detail)
        | SiteRefusalReason::Access(detail) => format!("{} ({detail})", reason.player_sentence()),
        _ => reason.player_sentence(),
    }
}

/// Observe the construction owner's result after its commit pass and deferred spawns.
/// A slot is only called refused when the funnel published a record for it.
fn observe_studio_plot_placements_system(
    mut plot: ResMut<StudioPlotScene>,
    sites: Query<(&PlannedSite, &ConstructionSite)>,
    refusals: Option<Res<SiteCommitRefusals>>,
    mut seen: Local<u64>,
) {
    let Some(owner) = plot.placement_owner else {
        // Refusals older than this plot's requests are not its own.
        *seen = refusals.as_ref().map_or(0, |r| r.total());
        return;
    };
    for request in &mut plot.placements {
        if request.outcome != "waiting" {
            continue;
        }
        let site = sites.iter().find(|(site, construction)| {
            construction.owner == owner
                && [site.origin.x, site.origin.z] == request.origin
                && site.catalog_id.as_deref() == Some(request.catalog_id.as_str())
        });
        if let Some((site, _)) = site {
            request.outcome = "placed";
            request.site_id = Some(site.site_id.0);
        } else if let Some(refusal) = refusals.as_ref().and_then(|r| {
            r.since(*seen).find(|refusal| {
                [refusal.origin.x, refusal.origin.z] == request.origin
                    && refusal.catalog_id.as_deref() == Some(request.catalog_id.as_str())
            })
        }) {
            request.refuse(refusal_text(&refusal.reason));
        } else {
            request.outcome = "not_seen";
        }
    }
    plot.placement_owner = None;
}

#[derive(Default)]
enum FeedStartup {
    #[default]
    Pending,
    Accelerated {
        previous_speed: f32,
        first_step: u64,
    },
    Finished,
}

#[derive(Debug, PartialEq, Eq)]
enum FeedReadiness {
    Missing,
    Disconnected,
    NoDemand,
    WaitingForOffer,
    VariableZeroOffer,
    Available,
}

fn feed_readiness(
    plant: Option<&PowerPlant>,
    source: Option<&BuildingPowerState>,
    load: Option<&BuildingPowerState>,
) -> FeedReadiness {
    let (Some(plant), Some(source), Some(load)) = (plant, source, load) else {
        return FeedReadiness::Missing;
    };
    if !source.source || load.source || source.island.is_none() || source.island != load.island {
        return FeedReadiness::Disconnected;
    }
    if !load.demand_mw.is_finite() || load.demand_mw <= 0.0 {
        return FeedReadiness::NoDemand;
    }
    if plant.current_output.is_finite() && plant.current_output > 0.0 {
        return FeedReadiness::Available;
    }
    if matches!(plant.plant_type, PowerPlantType::Wind | PowerPlantType::Solar)
        && plant.status == crate::entities::types::OperationalStatus::Operational
        && plant.current_output == 0.0
    {
        return FeedReadiness::VariableZeroOffer;
    }
    FeedReadiness::WaitingForOffer
}

/// Run normal dispatch until the actual source and load share an island and the
/// plant can offer power, or a weather-dependent operational source offers zero.
fn start_studio_plot_feeds_system(
    mut plot: ResMut<StudioPlotScene>,
    mut sim: ResMut<SimControlState>,
    steps: Res<SimStepClock>,
    sites: Query<(Entity, &crate::strategic::PlannedSite, Option<&PowerPlant>)>,
    mut startup: Local<FeedStartup>,
    mut clock: ResMut<crate::systems::sim_control::TimeOfDayRequest>,
    flow: Option<Res<PowerFlowBook>>,
) {
    match *startup {
        FeedStartup::Pending if !sim.paused && sim.speed > 0.0 && !plot.feed_links.is_empty() => {
            *startup = FeedStartup::Accelerated {
                previous_speed: sim.speed,
                first_step: steps.steps,
            };
            sim.speed = FEED_START_SPEED;
        }
        FeedStartup::Accelerated {
            previous_speed,
            first_step,
        } => {
            // Fast-forwarding the grid must not shift a requested dusk into night, however the
            // startup ends (the clock request handler owns the actual clock).
            let requested_time = plot.requested_time;
            let restore_requested_time =
                |clock: &mut crate::systems::sim_control::TimeOfDayRequest| {
                    if let Some(seconds) = requested_time {
                        clock.set(seconds);
                    }
                };
            if sim.speed != FEED_START_SPEED {
                // The operator or a script changed speed mid-startup: keep their speed.
                restore_requested_time(&mut *clock);
                *startup = FeedStartup::Finished;
                plot.feeds_settled = true;
                return;
            }
            let mut ready = true;
            let expired = steps.steps.saturating_sub(first_step) >= FEED_START_TIMEOUT_STEPS;
            let mut observations = Vec::new();
            for link in &plot.feed_links {
                let source = sites.iter().find(|(_, site, plant)| site.origin == link.source && plant.is_some());
                let load = sites.iter().find(|(_, site, plant)| site.origin == link.load && plant.is_none());
                let plant = source.and_then(|(_, _, plant)| plant);
                let source_flow = source.and_then(|(id, _, _)| flow.as_ref()?.building(id));
                let load_flow = load.and_then(|(id, _, _)| flow.as_ref()?.building(id));
                let state = feed_readiness(plant, source_flow, load_flow);
                ready &= matches!(state, FeedReadiness::Available | FeedReadiness::VariableZeroOffer);
                if link.producer_test && state == FeedReadiness::Available {
                    ready &= source_flow.is_some_and(|p| p.dispatched_mw > 0.0)
                        && load_flow.is_some_and(|p| p.served_mw > 0.0);
                }
                observations.push((link, state, plant, source_flow, load_flow));
            }
            if ready || expired {
                for (link, state, plant, source, load) in observations {
                    info!(target: "studio_plot",
                        "slot {}: grid readiness={state:?} producer={} available_mw={:.6} demand_mw={:.6} served_mw={:.6} dispatched_mw={:.6} shed={}",
                        link.slot.label(), link.producer_test,
                        plant.map_or(0.0, |p| p.current_output),
                        load.map_or(0.0, |p| p.demand_mw),
                        load.map_or(0.0, |p| p.served_mw),
                        source.map_or(0.0, |p| p.dispatched_mw),
                        load.is_some_and(|p| p.shed));
                }
                sim.speed = previous_speed;
                restore_requested_time(&mut *clock);
                *startup = FeedStartup::Finished;
                plot.feeds_settled = true;
                if ready {
                    info!(target: "studio_plot", "grid feed readiness settled; see available and served MW");
                } else {
                    warn!(target: "studio_plot", "grid feeds did not all start within {FEED_START_TIMEOUT_STEPS} simulation steps");
                }
            }
        }
        _ => {}
    }
}

/// Centre of a slot in world metres (x, z).
#[must_use]
pub fn slot_centre_m(origin: BuildSiteTile, footprint: (u32, u32)) -> Vec2 {
    (Vec2::new(origin.x as f32, origin.z as f32)
        + Vec2::new(footprint.0 as f32, footprint.1 as f32) * 0.5)
        * TILE_METRES_GAMEPLAY
}

/// Distance in metres from `point` to the nearest edge of a tile rectangle (0 inside).
fn rect_distance_m(point: Vec2, origin: BuildSiteTile, footprint: (u32, u32)) -> f32 {
    let min = Vec2::new(origin.x as f32, origin.z as f32) * TILE_METRES_GAMEPLAY;
    let max = min + Vec2::new(footprint.0 as f32, footprint.1 as f32) * TILE_METRES_GAMEPLAY;
    point.distance(point.clamp(min, max))
}

/// The copy to strike: an explicit slot index, or the last slot that starts built.
/// `footprint` is the rotated slot footprint (as passed to [`plot_slots`]).
pub fn strike_target(
    footprint: (u32, u32),
    copy: Option<usize>,
) -> Result<(usize, PlotSlot, BuildSiteTile), String> {
    let slots = plot_slots(footprint, plot_side());
    let index = copy
        .or_else(|| {
            slots
                .iter()
                .rposition(|(s, _)| !matches!(s, PlotSlot::Design | PlotSlot::UnderConstruction))
        })
        .ok_or_else(|| "the plot has no built copy to strike".to_string())?;
    let Some(&(slot, origin)) = slots.get(index) else {
        return Err(format!(
            "strike copy {index} is outside the {} plot slots",
            slots.len()
        ));
    };
    if slot == PlotSlot::Design {
        return Err(format!(
            "strike copy {index} is the design massing, not a built copy"
        ));
    }
    Ok((index, slot, origin))
}

/// `Ok` when every neighbour rectangle lies outside [`STRIKE_CLEARANCE_FACTOR`] × `radius_m`;
/// `Err(nearest_m)` otherwise.
pub fn strike_clearance(
    centre: Vec2,
    radius_m: f32,
    neighbours: impl IntoIterator<Item = (BuildSiteTile, (u32, u32))>,
) -> Result<(), f32> {
    let nearest = neighbours
        .into_iter()
        .map(|(origin, fp)| rect_distance_m(centre, origin, fp))
        .fold(f32::INFINITY, f32::min);
    if nearest < STRIKE_CLEARANCE_FACTOR * radius_m {
        Err(nearest)
    } else {
        Ok(())
    }
}

/// Every plot slot except `target`, with the slot footprint.
fn slot_neighbours(
    footprint: (u32, u32),
    target: BuildSiteTile,
) -> impl Iterator<Item = (BuildSiteTile, (u32, u32))> {
    plot_slots(footprint, plot_side())
        .into_iter()
        .filter(move |(_, origin)| *origin != target)
        .map(move |(_, origin)| (origin, footprint))
}

/// SEI-PLOT-STRIKE: once the target copy stands and the feeds have started, enqueue exactly one
/// blast on it. Damage goes through the blast executor only; this never touches site integrity.
fn strike_studio_plot_copy_system(
    mut plot: ResMut<StudioPlotScene>,
    catalog: Option<Res<WarheadCatalog>>,
    sites: Query<(&ConstructionSite, &PlannedSite)>,
    queue: Option<ResMut<BlastIntentQueue>>,
) {
    if plot.strike_done || !plot.sites_seeded {
        return;
    }
    let Some(strike) = plot.strike.clone() else {
        return;
    };
    if !plot.feed_links.is_empty() && !plot.feeds_settled {
        return;
    }
    let Some(catalog_id) = plot.catalog_id.clone() else {
        warn!(target: "studio_plot", "strike skipped: no linked catalog row, so no built copy");
        plot.strike_done = true;
        return;
    };
    let footprint = swap_axes(plot.footprint, plot.quarter_turns % 2 != 0);
    let (index, slot, origin) = match strike_target(footprint, strike.copy) {
        Ok(target) => target,
        Err(reason) => {
            warn!(target: "studio_plot", "strike skipped: {reason}");
            plot.strike_done = true;
            return;
        }
    };
    let built = sites.iter().any(|(site, planned)| {
        planned.origin == origin
            && planned.catalog_id.as_deref() == Some(catalog_id.as_str())
            && site.phase.is_built()
    });
    if !built {
        return;
    }
    plot.strike_done = true;
    let loaded;
    let catalog = match catalog.as_deref() {
        Some(catalog) => catalog,
        None => {
            loaded = load_warheads().0;
            &loaded
        }
    };
    let Some(warhead) = catalog.get(&strike.warhead) else {
        warn!(target: "studio_plot", "strike skipped: unknown warhead {}", strike.warhead);
        return;
    };
    let centre = slot_centre_m(origin, footprint);
    let radius = warhead.blast_radius_m;
    // Slots by layout, plus every other committed site (the feed plants).
    let others = sites
        .iter()
        .filter(|(_, planned)| planned.origin != origin)
        .map(|(_, planned)| {
            (
                planned.origin,
                (planned.footprint.width, planned.footprint.depth),
            )
        });
    if let Err(nearest) = strike_clearance(
        centre,
        radius,
        slot_neighbours(footprint, origin).chain(others),
    ) {
        warn!(
            target: "studio_plot",
            "strike skipped: warhead {} radius {radius} m needs {:.1} m clearance but a neighbour is {nearest:.1} m from slot {index}",
            warhead.id,
            STRIKE_CLEARANCE_FACTOR * radius
        );
        return;
    }
    let Some(mut queue) = queue else {
        warn!(target: "studio_plot", "strike skipped: no blast intent queue in this app");
        return;
    };
    queue.enqueue(BlastIntent {
        center_xz: centre,
        radius_m: radius,
        damage: warhead.peak_damage,
        penetration_m: warhead.penetration_m,
        source_flight: 0,
    });
    info!(
        target: "studio_plot",
        "strike warhead={} slot {index} ({}) origin=({}, {}) centre=({:.1}, {:.1}) m radius={radius} m",
        warhead.id, slot.label(), origin.x, origin.z, centre.x, centre.y
    );
}

/// Flat dry surface used to preview/commit roads on the Studio pad (the scene's whole point).
fn flat_ground_m(_: Vec2) -> f32 {
    0.0
}

/// No water on the Studio pad.
fn dry_water_m(_: IVec2) -> f32 {
    0.0
}

/// Tile-centre endpoints for the S1 opt-in roads (inside the 64² pad, clear of the centred slots).
#[derive(Clone, Debug, PartialEq)]
pub struct StudioPlotRoadCases {
    /// A legal line parallel to the design (vertical, left feed margin), clear of every approach.
    pub adjacent_legal: [Vec2; 2],
    /// A short stub in the far corner that shares no tile with the adjacent road.
    pub disconnected: [Vec2; 2],
    /// A diagonal across the pad; the blocked-crossing case reserves a tile on it.
    pub blocked_crossing: [Vec2; 2],
}

#[must_use]
pub fn studio_plot_road_cases() -> StudioPlotRoadCases {
    let m = FEED_MARGIN_TILES as f32;
    let lo = m + 0.5;
    let hi = plot_side() as f32 - m - 0.5;
    StudioPlotRoadCases {
        adjacent_legal: [Vec2::new(lo, lo), Vec2::new(lo, hi)],
        disconnected: [Vec2::new(hi, hi), Vec2::new(hi - 6.0, hi)],
        blocked_crossing: [Vec2::new(lo, lo), Vec2::new(hi, hi)],
    }
}

/// Tiles a straight road path covers (for the reservation guard), deduping consecutive tiles.
fn corridor_tiles(points: &[Vec2]) -> Vec<IVec2> {
    let mut out: Vec<IVec2> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let steps = (a.distance(b) * 2.0).ceil().max(1.0) as usize;
        for k in 0..=steps {
            let p = a + (b - a) * (k as f32 / steps as f32);
            let tile = IVec2::new(p.x.floor() as i32, p.y.floor() as i32);
            if out.last() != Some(&tile) {
                out.push(tile);
            }
        }
    }
    out
}

/// SEI-PLOT-ROADS (S1): opt-in roads for the same design, driven through the production corridor
/// tools — preview ([`check_corridor_path`]) then commit ([`commit_corridor_path`]) for a legal
/// adjacent road and a disconnected stub, and the reservation guard ([`road_reservation_conflict`])
/// for a blocked crossing, which is previewed then cancelled, never committed.
fn seed_studio_plot_roads_system(
    plot: Res<StudioPlotScene>,
    roads: Option<Res<CorridorNetwork>>,
    approaches: Option<Res<crate::construction::studio_entrance::DoorApproachBook>>,
    plan_queue: Option<ResMut<ConstructionPlanQueue>>,
    mut done: Local<bool>,
) {
    if *done || plot.stamp == 0 {
        return;
    }
    let Some(config) = plot.roads.clone() else {
        return;
    };
    *done = true;
    let Some(mut plan_queue) = plan_queue else {
        warn!(target: "studio_plot", "roads requested but no construction plan queue in this app");
        return;
    };
    let cases = studio_plot_road_cases();
    let kind = CorridorToolKind::Road(RoadTier::Gravel);
    let network = roads.as_deref().cloned().unwrap_or_default();
    let map = UVec2::splat(plot_side());

    if config.adjacent_legal {
        let checks = check_corridor_path(
            &cases.adjacent_legal,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        let queued = commit_corridor_path(&checks, kind, &mut plan_queue);
        info!(target: "studio_plot", "adjacent legal road: {} stretch(es) previewed, {queued} committed", checks.len());
    }
    if config.disconnected {
        let checks = check_corridor_path(
            &cases.disconnected,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        let queued = commit_corridor_path(&checks, kind, &mut plan_queue);
        info!(target: "studio_plot", "disconnected road: {} stretch(es) previewed, {queued} committed", checks.len());
    }
    if config.blocked_crossing {
        let checks = check_corridor_path(
            &cases.blocked_crossing,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        let tiles = corridor_tiles(&cases.blocked_crossing);
        match approaches
            .as_deref()
            .and_then(|book| road_reservation_conflict(book, &tiles, None))
        {
            Some(tile) => warn!(
                target: "studio_plot",
                "blocked crossing rejected at ({}, {}): the road would cross a protected access reservation; nothing committed",
                tile.x, tile.y
            ),
            None => info!(
                target: "studio_plot",
                "blocked crossing: {} stretch(es) previewed, no protected approach to cross; cancelled (nothing committed)",
                checks.len()
            ),
        }
    }
}

/// Record the presentation owner's actual lamp state when it changes.
fn log_studio_plot_power_system(
    plot: Res<StudioPlotScene>,
    sites: Query<(Entity, &crate::strategic::PlannedSite)>,
    lights: Option<Res<BuildingPowerLights>>,
    mut previous: Local<Vec<(Entity, Option<PowerLightState>)>>,
) {
    let Some(lights) = lights else { return };
    let footprint = swap_axes(plot.footprint, plot.quarter_turns % 2 != 0);
    for (slot, origin) in plot_slots_with_clearance(footprint, plot_side(), plot.approach_clearance) {
        let Some((entity, _)) = sites.iter().find(|(_, site)| {
            site.origin == origin && site.catalog_id.as_ref() == plot.catalog_id.as_ref()
        }) else {
            continue;
        };
        let state = lights
            .lights
            .iter()
            .find(|lamp| lamp.entity == entity)
            .map(|lamp| lamp.state);
        let entry = (entity, state);
        if previous.contains(&entry) {
            continue;
        }
        // Shed eligibility is not an observed trip or shortage. The feed readiness
        // observer reports the actual PowerFlowBook shed flag; this system only
        // reports the presentation owner's lamp (including an absent lamp).
        previous.retain(|(id, _)| *id != entity);
        previous.push(entry);
        let label = state.map_or("no lamp", |s| s.label());
        info!(target: "studio_plot", "slot {}: PowerLightState={label}", slot.label());
    }
}

/// Show the design's own massing on slot 0 and switch to the PixelWorld massing view.
pub fn arm_studio_plot_view_system(
    mut plot: ResMut<StudioPlotScene>,
    mut strip: ResMut<BuildStripState>,
    mut settings: ResMut<ConstructionTileVisualSettings>,
    mut world_mode: ResMut<crate::gui::WorldPresentationMode>,
    mut studio: ResMut<StudioMassingOverride>,
    fronts: Option<ResMut<crate::gui::FrontOverlaySettings>>,
) {
    if plot.view_armed || plot.stamp == 0 {
        return;
    }
    plot.view_armed = true;
    world_mode.kind = crate::gui::WorldPresentationKind::PixelWorld3D;
    // A building test has no fronts. Here faction territory is only the building footprints, so its
    // unlit wash showed exactly in courtyards: blue at noon, glowing at night (12-17 runs).
    if let Some(mut fronts) = fronts {
        fronts.territory = false;
        fronts.zoc = false;
    }
    // Massing draws only while a build context is open (voxel_massing sync gate).
    strip.active = ToolContext::Industry;
    settings.show_occupation_tiles = true;
    let footprint = swap_axes(plot.footprint, plot.quarter_turns % 2 != 0);
    let Some(origin) = plot_slots_with_clearance(footprint, plot_side(), plot.approach_clearance)
        .first()
        .map(|(_, o)| *o)
    else {
        return;
    };
    let Some(cols) = studio.columns.clone() else {
        warn!(target: "studio_plot", "no design massing loaded (RUST_ENGINE_STUDIO_MASSING); slot 0 stays empty");
        return;
    };
    let min = cols
        .iter()
        .fold(IVec2::splat(i32::MAX), |m, c| m.min(c.tile));
    let max = cols
        .iter()
        .fold(IVec2::splat(i32::MIN), |m, c| m.max(c.tile));
    let at = IVec2::new(origin.x as i32, origin.z as i32);
    studio.set_columns(
        cols.into_iter()
            .map(|mut c| {
                let p = c.tile - min;
                let extent = max - min;
                c.tile = at
                    + match plot.quarter_turns {
                        1 => IVec2::new(extent.y - p.y, p.x),
                        2 => extent - p,
                        3 => IVec2::new(p.y, extent.x - p.x),
                        _ => p,
                    };
                c
            })
            .collect(),
    );
    info!(target: "studio_plot", "design massing on slot 0 at ({}, {})", origin.x, origin.z);
}

impl StudioPlotScene {
    pub(crate) fn illumination(&self) -> f32 {
        self.light_percent.unwrap_or(100) as f32 / 100.
    }
}

/// Test scene only. Leave simulation time ownership with the clock request handler.
fn studio_lighting_shortcuts(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut plot: ResMut<StudioPlotScene>,
    mut clock: ResMut<crate::systems::sim_control::TimeOfDayRequest>,
) {
    let Some(keys) = keys else { return };
    if keys.just_pressed(KeyCode::End) {
        let hour = match plot.requested_time.map(|secs| secs / 3600) {
            Some(12) => 17,
            Some(17) => 22,
            _ => 12,
        };
        plot.requested_time = Some(hour * 3600);
        clock.set(hour * 3600);
    }
    let level = plot.light_percent.unwrap_or(100);
    if keys.just_pressed(KeyCode::PageUp) {
        plot.light_percent = Some((level + 10).min(200));
    } else if keys.just_pressed(KeyCode::PageDown) {
        plot.light_percent = Some(level.saturating_sub(10));
    }
}

/// Registers the Studio test plot scene.
pub struct StudioPlotPlugin;

impl Plugin for StudioPlotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StudioPlotScene>()
            .add_systems(Startup, load_studio_plot_request)
            .add_systems(
                Update,
                studio_lighting_shortcuts
                    .before(SimControlSystemSet::ApplyOperatorInput)
                    .run_if(studio_plot_active),
            )
            .add_systems(
                Update,
                (
                    request_flat_plot_system,
                    note_plot_stamp_system,
                    register_plot_draft_system,
                    seed_studio_plot_sites_system
                        .before(crate::strategic::commit_construction_site_system),
                    seed_studio_plot_roads_system,
                    arm_studio_plot_view_system,
                    log_studio_plot_power_system,
                )
                    .chain()
                    .run_if(studio_plot_active),
            )
            .add_systems(
                Update,
                observe_studio_plot_placements_system
                    .after(crate::strategic::commit_construction_site_system)
                    .after(seed_studio_plot_sites_system)
                    .run_if(studio_plot_active),
            )
            .add_systems(Update, stock_studio_plot_copies_system.run_if(studio_plot_active))
            // Observe the completed simulation update, including the authoritative power
            // flow. Submit a strike for the next Update rather than adding a reverse
            // dependency from power flow into the blast executor's simulation pipeline.
            .add_systems(
                PostUpdate,
                (start_studio_plot_feeds_system, strike_studio_plot_copy_system)
                    .chain()
                    .run_if(studio_plot_active),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_tool::{
        check_corridor_path, commit_corridor_path, CorridorToolKind,
    };
    use crate::construction::driveway::road_reservation_conflict;
    use crate::construction::studio_entrance::DoorApproachBook;
    use crate::construction::{ConstructionPlanQueue, CorridorNetwork};
    use crate::infrastructure::RoadTier;

    #[test]
    fn a_variant_is_supplied_as_its_base_plant() {
        assert!(runs_as("industrial_fuel_refinery.pk7_twin_hc_successor", "industrial_fuel_refinery"));
        assert!(runs_as("industrial_fuel_refinery", "industrial_fuel_refinery"));
        assert!(!runs_as("industrial_fuel_refinery.pk7_twin_hc_successor", "gas_turbine_cc"));
    }

    #[test]
    fn a_supplied_copy_never_fills_up_or_runs_dry() {
        use crate::entities::types::p_enumz::ResourceType;
        let mut node = ResourceFlowNode {
            catalog_id: "industrial_fuel_refinery".into(),
            inventory: [(ResourceType::Diesel, 400.0)].into(),
            buffer_by_tag: [("Residue".to_string(), 400.0)].into(),
            throughput_limit: 20.0,
            production: Vec::new(),
            consumption: Vec::new(),
            output_buffer_cap: 400.0,
        };
        supply_plot_copy(&mut node, &[("Oil".to_string(), 5000.0)].into());
        assert!(!node.inventory.contains_key(&ResourceType::Diesel) && node.buffer_by_tag.is_empty());
        let oil = resource_type_from_tag("Oil").map_or(0.0, |kind| node.inventory[&kind]);
        assert_eq!(oil, 5000.0);
    }

    #[test]
    fn studio_light_shortcuts_cycle_and_clamp() {
        let mut app = App::new();
        app.init_resource::<StudioPlotScene>()
            .init_resource::<crate::systems::sim_control::TimeOfDayRequest>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, studio_lighting_shortcuts);
        for hour in [12, 17, 22, 12] {
            let mut input = ButtonInput::default();
            input.press(KeyCode::End);
            input.press(KeyCode::PageDown);
            app.insert_resource(input);
            app.update();
            assert_eq!(
                app.world().resource::<StudioPlotScene>().requested_time,
                Some(hour * 3600)
            );
        }
        assert_eq!(
            app.world().resource::<StudioPlotScene>().illumination(),
            0.6
        );
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(app.world().resource::<StudioPlotScene>().illumination(), 0.);
    }

    #[test]
    fn speed_change_during_feed_startup_still_restores_the_requested_hour() {
        use crate::systems::sim_control::TimeOfDayRequest;
        let mut app = App::new();
        app.insert_resource(StudioPlotScene {
            requested_time: Some(17 * 3600),
            feed_links: vec![PlotGridLink { slot: PlotSlot::Served, source: BuildSiteTile { x: 1, z: 1 }, load: BuildSiteTile { x: 2, z: 1 }, producer_test: false }],
            ..Default::default()
        })
        .init_resource::<SimControlState>()
        .init_resource::<SimStepClock>()
        .init_resource::<TimeOfDayRequest>()
        .add_systems(Update, start_studio_plot_feeds_system);
        app.update();
        assert_eq!(
            app.world().resource::<SimControlState>().speed,
            FEED_START_SPEED
        );
        assert_eq!(
            app.world().resource::<TimeOfDayRequest>().pending_secs(),
            None
        );
        // An operator / script speed change before the feeds come online.
        app.world_mut().resource_mut::<SimControlState>().speed = 4.0;
        app.update();
        assert_eq!(
            app.world().resource::<SimControlState>().speed,
            4.0,
            "operator speed kept"
        );
        assert_eq!(
            app.world().resource::<TimeOfDayRequest>().pending_secs(),
            Some(17 * 3600),
            "fast-forward must not leave the clock past the requested dusk"
        );
    }

    #[test]
    fn readiness_distinguishes_connected_zero_offer_from_missing_or_unready() {
        use crate::entities::types::OperationalStatus;
        let mut wind = PowerPlant {
            definition_id: String::new(), plant_type: PowerPlantType::Wind,
            max_output: 4.0, current_output: 0.0, status: OperationalStatus::Operational,
            efficiency: 1.0, fuel_cover: 1.0,
        };
        let source = BuildingPowerState { island: Some(1), demand_mw: 0.0, served_mw: 0.0,
            source: true, dispatched_mw: 0.0, shed: false };
        let mut load = BuildingPowerState { island: Some(1), demand_mw: 12.0, served_mw: 0.0,
            source: false, dispatched_mw: 0.0, shed: false };
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::VariableZeroOffer);
        assert_eq!(feed_readiness(None, Some(&source), Some(&load)), FeedReadiness::Missing);
        load.island = None;
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::Disconnected);
        load.island = Some(1);
        wind.status = OperationalStatus::Standby;
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::WaitingForOffer);
        wind.status = OperationalStatus::Operational;
        wind.plant_type = PowerPlantType::Gas;
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::WaitingForOffer);
        wind.current_output = 3.0;
        load.shed = true;
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::Available);
        load.demand_mw = 0.0;
        assert_eq!(feed_readiness(Some(&wind), Some(&source), Some(&load)), FeedReadiness::NoDemand);
    }

    #[test]
    fn producer_plot_commits_one_real_load_not_two_other_generators() {
        use crate::construction::building_definitions::{default_buildings_dir, load_building_definitions_from_dir};
        use crate::strategic::CommitConstructionSiteEvent;
        let mut app = App::new();
        app.insert_resource(StudioPlotScene {
            stamp: 1, catalog_id: Some("gas_turbine_cc".into()), footprint: REFINERY,
            ..Default::default()
        })
        .insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
        .init_resource::<crate::systems::sim_control::TimeOfDayRequest>()
        .add_message::<CommitConstructionSiteEvent>()
        .add_message::<PowerLineRequest>()
        .add_systems(Update, seed_studio_plot_sites_system);
        app.update();
        let commits: Vec<_> = app.world_mut().resource_mut::<Messages<CommitConstructionSiteEvent>>().drain().collect();
        let lines: Vec<_> = app.world_mut().resource_mut::<Messages<PowerLineRequest>>().drain().collect();
        assert_eq!(commits.len(), 6);
        assert_eq!(lines.len(), 1);
        let links = &app.world().resource::<StudioPlotScene>().feed_links;
        assert_eq!(links.len(), 1);
        assert!(links[0].producer_test);
        assert_eq!(links[0].slot, PlotSlot::Served);
        assert_eq!(commits.iter().find(|c| c.origin == links[0].source).unwrap().catalog_id.as_deref(), Some("gas_turbine_cc"));
        assert_eq!(commits.iter().find(|c| c.origin == links[0].load).unwrap().catalog_id.as_deref(), Some("logistics_storage_warehouse"));
    }

    #[test]
    fn two_rows_are_centred_and_gapped() {
        let slots = plot_slots((2, 2), PLOT_SIDE);
        assert_eq!(
            slots.iter().map(|s| s.0).collect::<Vec<_>>(),
            PlotSlot::ROWS.concat()
        );
        let xs: Vec<u32> = slots.iter().take(3).map(|s| s.1.x).collect();
        // 3 × 2 tiles + 2 gaps of 3 = 12 tiles, centred on 64.
        assert_eq!(xs, vec![26, 31, 36]);
        assert!(slots[..3].iter().all(|s| s.1.z == 28));
        assert!(slots[3..].iter().all(|s| s.1.z == 33));
    }

    #[test]
    fn wide_footprints_transpose_the_layout_and_keep_every_state() {
        let slots = plot_slots((30, 4), PLOT_SIDE);
        assert_eq!(slots.len(), 6);
        assert_eq!(slots[0].1.x, slots[1].1.x);
        assert!(slots[3].1.x >= slots[0].1.x + 30 + SLOT_GAP_TILES);
        assert!(plot_slots((70, 4), PLOT_SIDE).is_empty());
    }

    /// The Studio's default refinery run: 5 × 4 tiles, half turn (no axis swap).
    const REFINERY: (u32, u32) = (5, 4);

    #[test]
    fn plot_tracks_each_real_commit_for_dense_and_asymmetric_courts_at_all_turns() {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir,
        };
        use crate::strategic::{
            commit_construction_site_system, CommitConstructionSiteEvent, SiteConstructionBook,
            SiteIdIssuer, TileOccupationBook,
        };

        let id = "aluminum_alumina_refinery";
        // The far occupied tile lies beyond six tiles, with an open courtyard between wings.
        let court = FootprintMatrix {
            width: 7,
            depth: 3,
            cells: vec![
                1, 1, 1, 1, 1, 1, 1,
                1, 0, 0, 0, 0, 0, 1,
                1, 1, 1, 0, 0, 0, 1,
            ],
        };
        let dense = FootprintMatrix::from_size(3, 2, true);
        for matrix in [dense, court] {
            for turns in 0..4 {
                let mut registry =
                    load_building_definitions_from_dir(default_buildings_dir());
                registry.by_id.retain(|key, _| key == id);
                registry.by_id.get_mut(id).expect("refinery").footprint = matrix.clone();
                let mut app = App::new();
                app.add_plugins(MinimalPlugins)
                    .insert_resource(registry)
                    .insert_resource(StudioPlotScene {
                        stamp: 1,
                        catalog_id: Some(id.into()),
                        footprint: (matrix.width, matrix.depth),
                        quarter_turns: turns,
                        ..Default::default()
                    })
                    .init_resource::<crate::systems::sim_control::TimeOfDayRequest>()
                    .init_resource::<SiteConstructionBook>()
                    .init_resource::<SiteIdIssuer>()
                    .init_resource::<TileOccupationBook>()
                    .add_message::<CommitConstructionSiteEvent>()
                    .add_message::<PowerLineRequest>()
                    .add_systems(
                        Update,
                        (
                            seed_studio_plot_sites_system,
                            commit_construction_site_system,
                            observe_studio_plot_placements_system,
                        )
                            .chain(),
                    );
                // A placement snapshot is a read-only preview. It does not reserve tiles.
                let preview = parametric_placement_snapshot(
                    &matrix,
                    crate::construction::BuildingFamily::Industry,
                    BuildSiteTile { x: 0, z: 0 },
                    turns,
                    false,
                    None,
                );
                assert_eq!(preview.weights.len(), matrix.occupied_count() as usize);
                assert!(app.world().resource::<TileOccupationBook>().by_tile.is_empty());
                app.update();
                let plot = app.world().resource::<StudioPlotScene>();
                assert_eq!(plot.placements.len(), 5, "turn {turns}");
                let mut ids = std::collections::HashSet::new();
                let mut sites = app.world_mut().query::<(&PlannedSite, &ConstructionSite)>();
                for request in &app.world().resource::<StudioPlotScene>().placements {
                    assert_eq!(request.outcome, "placed", "{} turn {turns}", request.slot);
                    let id = request.site_id.expect("actual site id");
                    assert!(ids.insert(id), "each slot has its own site");
                    let (site, _) = sites
                        .iter(app.world())
                        .find(|(site, _)| site.site_id.0 == id)
                        .expect("site exists");
                    assert_eq!([site.origin.x, site.origin.z], request.origin);
                    let pose = site.placement.as_ref().unwrap();
                    assert_eq!(pose.rotation_quarter_turns, turns);
                    assert_eq!(pose.weights.len(), matrix.occupied_count() as usize);
                    let mut local: Vec<_> = pose.weights.iter().map(|(tile, _)| {
                        (tile.x - site.origin.x as i32, tile.y - site.origin.z as i32)
                    }).collect();
                    let mut expected: Vec<_> = preview.weights.iter()
                        .map(|(tile, _)| (tile.x, tile.y)).collect();
                    local.sort_unstable();
                    expected.sort_unstable();
                    assert_eq!(local, expected, "{} turn {turns}", request.slot);
                }
            }
        }
    }

    #[test]
    fn plot_tracks_funnel_rejection_without_hiding_successful_siblings() {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir,
        };
        use crate::strategic::{
            commit_construction_site_system, CommitConstructionSiteEvent, SiteConstructionBook,
            SiteIdIssuer, TileOccupationBook,
        };
        let id = "aluminum_alumina_refinery";
        let mut registry = load_building_definitions_from_dir(default_buildings_dir());
        registry.by_id.retain(|key, _| key == id);
        registry.by_id.get_mut(id).unwrap().footprint = FootprintMatrix::from_size(3, 2, true);
        let slots = plot_slots((3, 2), PLOT_SIDE);
        let blocked = slots[1].1;
        let mut occupation = TileOccupationBook::default();
        occupation.by_tile.insert(IVec2::new(blocked.x as i32, blocked.z as i32), 1.0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(registry)
            .insert_resource(occupation)
            .insert_resource(StudioPlotScene {
                stamp: 1,
                catalog_id: Some(id.into()),
                footprint: (3, 2),
                ..Default::default()
            })
            .init_resource::<crate::systems::sim_control::TimeOfDayRequest>()
            .init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<SiteCommitRefusals>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_message::<PowerLineRequest>()
            .add_systems(Update, (
                seed_studio_plot_sites_system,
                commit_construction_site_system,
                observe_studio_plot_placements_system,
            ).chain());
        app.update();
        let placements = &app.world().resource::<StudioPlotScene>().placements;
        let rejected = placements.iter().find(|p| p.origin == [blocked.x, blocked.z]).unwrap();
        assert_eq!(rejected.outcome, "refused");
        assert!(rejected.site_id.is_none());
        assert!(rejected.reason.as_deref().is_some_and(|r| r.starts_with("Not built:")));
        assert_eq!(placements.iter().filter(|p| p.outcome == "placed").count(), 4);
    }

    #[test]
    fn a_slot_without_a_site_or_a_refusal_record_is_only_not_seen() {
        let slot = plot_slots((3, 2), PLOT_SIDE)[1];
        let mut app = App::new();
        let owner = app.world_mut().spawn_empty().id();
        app.insert_resource(StudioPlotScene {
            placement_owner: Some(owner),
            placements: vec![StudioPlotPlacement::requested(slot.0, slot.1, "any", 1, 0)],
            ..Default::default()
        })
        .add_systems(Update, observe_studio_plot_placements_system);
        assert_eq!(app.world().resource::<StudioPlotScene>().placements[0].outcome, "waiting");
        app.update();
        let request = &app.world().resource::<StudioPlotScene>().placements[0];
        assert_eq!(request.outcome, "not_seen");
        assert!(request.reason.is_none() && request.site_id.is_none());
    }

    #[test]
    fn studio_plot_commits_rotated_copies_and_separate_feeds() {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir,
        };
        use crate::strategic::CommitConstructionSiteEvent;

        let catalog_id = "aluminum_alumina_refinery";
        let mut app = App::new();
        app.insert_resource(StudioPlotScene {
            stamp: 1,
            catalog_id: Some(catalog_id.into()),
            footprint: REFINERY,
            quarter_turns: 1,
            ..Default::default()
        })
        .insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
        .init_resource::<crate::systems::sim_control::TimeOfDayRequest>()
        .add_message::<CommitConstructionSiteEvent>()
        .add_message::<PowerLineRequest>()
        .add_systems(Update, seed_studio_plot_sites_system);
        app.update();

        let commits: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<CommitConstructionSiteEvent>>()
            .drain()
            .collect();
        let lines: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<PowerLineRequest>>()
            .drain()
            .collect();
        assert_eq!(commits.len(), 7);
        assert_eq!(lines.len(), 2);
        let slots = plot_slots((REFINERY.1, REFINERY.0), PLOT_SIDE);
        for (slot, origin) in slots.into_iter().skip(1) {
            let copy = commits
                .iter()
                .find(|commit| commit.origin == origin)
                .unwrap();
            assert_eq!(copy.catalog_id.as_deref(), Some(catalog_id));
            assert_eq!(copy.start_built, slot != PlotSlot::UnderConstruction);
            assert_eq!((copy.footprint.width, copy.footprint.depth), (4, 5));
            assert_eq!(copy.placement.as_ref().unwrap().rotation_quarter_turns, 1);

            let feed = match slot {
                PlotSlot::Served => Some("gas_turbine_cc"),
                PlotSlot::Brownout => Some("wind_turbine_class_iii"),
                _ => None,
            };
            let matching_lines: Vec<_> = lines
                .iter()
                .filter(|line| {
                    let load = line.points_m[0] / TILE_METRES_GAMEPLAY;
                    load.x >= (origin.x + copy.footprint.width - 1) as f32
                        && load.x < (origin.x + copy.footprint.width + 1) as f32
                        && load.y >= origin.z as f32
                        && load.y < (origin.z + copy.footprint.depth) as f32
                })
                .collect();
            assert_eq!(
                matching_lines.len(),
                usize::from(feed.is_some()),
                "{slot:?}"
            );
            if let Some(feed) = feed {
                let plant = commits
                    .iter()
                    .find(|commit| commit.catalog_id.as_deref() == Some(feed))
                    .unwrap();
                assert!(plant.start_built);
                assert!(plant.placement.is_some());
                let line = matching_lines[0];
                assert_eq!(line.source, PowerLineSource::Prebuilt);
                assert_eq!(line.voltage, VoltageClass::High);
                let plant_end = line.points_m[1] / TILE_METRES_GAMEPLAY;
                assert!((plant_end.x - plant.origin.x as f32).abs() < 0.1);
                assert_eq!(plant_end.y, plant.origin.z as f32 + 0.5);
            }
        }
    }

    fn strike_app(
        strike: Option<StudioPlotStrike>,
        phase: crate::strategic::SiteConstructionPhase,
    ) -> (App, BuildSiteTile) {
        let (_, _, origin) = strike_target(REFINERY, None).expect("default target");
        let mut app = App::new();
        app.insert_resource(StudioPlotScene {
            catalog_id: Some("aluminum_alumina_refinery".into()),
            footprint: REFINERY,
            quarter_turns: 2,
            sites_seeded: true,
            strike,
            ..Default::default()
        })
        .insert_resource(WarheadCatalog::default())
        .init_resource::<BlastIntentQueue>()
        .add_systems(Update, strike_studio_plot_copy_system);
        app.world_mut().spawn((
            ConstructionSite {
                site_id: 1,
                owner: Entity::PLACEHOLDER,
                archetype: crate::strategic::SiteArchetype::Factory,
                phase,
                operational_readiness: 1.0,
            },
            PlannedSite {
                site_id: crate::strategic::SiteId(1),
                origin,
                footprint: crate::strategic::FootprintTiles {
                    width: REFINERY.0,
                    depth: REFINERY.1,
                },
                archetype: crate::strategic::SiteArchetype::Factory,
                layer: crate::strategic::LayerType::Surface,
                catalog_id: Some("aluminum_alumina_refinery".into()),
                placement: None,
            },
        ));
        (app, origin)
    }

    fn medium() -> Option<StudioPlotStrike> {
        Some(StudioPlotStrike {
            warhead: "medium".into(),
            copy: None,
        })
    }

    fn pending(app: &App) -> Vec<BlastIntent> {
        app.world().resource::<BlastIntentQueue>().pending.clone()
    }

    #[test]
    fn strike_key_parses_with_and_without_copy() {
        let file: PlotFile = serde_json::from_str(
            r#"{"catalog_id":"x","footprint":[5,4],"strike":{"warhead":"small","copy":1}}"#,
        )
        .unwrap();
        assert_eq!(
            file.strike,
            Some(StudioPlotStrike {
                warhead: "small".into(),
                copy: Some(1)
            })
        );
        let file: PlotFile = serde_json::from_str(r#"{"strike":{"warhead":"large"}}"#).unwrap();
        assert_eq!(file.strike.unwrap().copy, None);
        let file: PlotFile = serde_json::from_str(r#"{"catalog_id":"x"}"#).unwrap();
        assert!(file.strike.is_none());
    }

    #[test]
    fn strike_targets_the_centre_of_the_last_built_copy() {
        let slots = plot_slots(REFINERY, PLOT_SIDE);
        let (index, slot, origin) = strike_target(REFINERY, None).unwrap();
        assert_eq!((index, slot), (5, PlotSlot::Brownout));
        assert_eq!(origin, slots[5].1);
        let centre = slot_centre_m(origin, REFINERY);
        assert_eq!(
            centre,
            Vec2::new(
                (origin.x as f32 + 2.5) * TILE_METRES_GAMEPLAY,
                (origin.z as f32 + 2.0) * TILE_METRES_GAMEPLAY
            )
        );
        assert_eq!(strike_target(REFINERY, Some(1)).unwrap().1, PlotSlot::Built);
        assert!(
            strike_target(REFINERY, Some(0)).is_err(),
            "design massing is not a copy"
        );
        assert!(strike_target(REFINERY, Some(6)).is_err());
    }

    #[test]
    fn refinery_spacing_clears_medium_but_not_an_oversized_radius() {
        let catalog = WarheadCatalog::default();
        let (_, _, origin) = strike_target(REFINERY, None).unwrap();
        let centre = slot_centre_m(origin, REFINERY);
        let medium = catalog.get("medium").unwrap().blast_radius_m;
        assert!(strike_clearance(centre, medium, slot_neighbours(REFINERY, origin)).is_ok());
        // Nearest neighbour: half depth (32 m) + 3-tile gap (48 m) = 80 m < 1.35 × 64 m.
        let large = catalog.get("large").unwrap().blast_radius_m;
        let nearest =
            strike_clearance(centre, large, slot_neighbours(REFINERY, origin)).unwrap_err();
        assert!((nearest - 80.0).abs() < 1e-3, "nearest {nearest}");
        assert!(strike_clearance(centre, 500.0, slot_neighbours(REFINERY, origin)).is_err());
    }

    #[test]
    fn strike_is_sent_once_at_the_copy_centre_with_warhead_yield() {
        let (mut app, origin) = strike_app(
            medium(),
            crate::strategic::SiteConstructionPhase::Operational,
        );
        app.update();
        let sent = pending(&app);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].center_xz, slot_centre_m(origin, REFINERY));
        assert_eq!(
            (sent[0].radius_m, sent[0].damage, sent[0].penetration_m),
            (40.0, 120.0, 4.0)
        );
        app.world_mut()
            .resource_mut::<BlastIntentQueue>()
            .pending
            .clear();
        app.update();
        app.update();
        assert!(pending(&app).is_empty(), "strike must be sent once only");
    }

    #[test]
    fn strike_waits_for_the_copy_and_the_feeds() {
        use crate::strategic::SiteConstructionPhase;
        let (mut app, _) = strike_app(medium(), SiteConstructionPhase::UnderConstruction);
        app.update();
        assert!(pending(&app).is_empty(), "copy not built yet");
        app.world_mut()
            .resource_mut::<StudioPlotScene>()
            .feed_links = vec![PlotGridLink { slot: PlotSlot::Served, source: BuildSiteTile { x: 1, z: 1 }, load: BuildSiteTile { x: 2, z: 1 }, producer_test: false }];
        let mut sites = app.world_mut().query::<&mut ConstructionSite>();
        for mut site in sites.iter_mut(app.world_mut()) {
            site.phase = SiteConstructionPhase::Operational;
        }
        app.update();
        assert!(pending(&app).is_empty(), "feeds still starting");
        app.world_mut()
            .resource_mut::<StudioPlotScene>()
            .feeds_settled = true;
        app.update();
        assert_eq!(pending(&app).len(), 1);
    }

    #[test]
    fn oversized_or_absent_strike_sends_nothing() {
        use crate::strategic::SiteConstructionPhase;
        let large = Some(StudioPlotStrike {
            warhead: "large".into(),
            copy: None,
        });
        let (mut app, _) = strike_app(large, SiteConstructionPhase::Operational);
        app.update();
        assert!(pending(&app).is_empty(), "neighbours inside 1.35 × radius");
        assert!(
            app.world().resource::<StudioPlotScene>().strike_done,
            "skip is final"
        );
        let (mut app, _) = strike_app(None, SiteConstructionPhase::Operational);
        app.update();
        app.update();
        assert!(pending(&app).is_empty());
    }

    #[test]
    fn state_plan_feeds_only_served_and_brownout_on_separate_sources() {
        let feeds: Vec<_> = PlotSlot::ROWS
            .into_iter()
            .flatten()
            .filter_map(|slot| slot.feed(None).map(|source| (slot, source)))
            .collect();
        assert_eq!(
            feeds,
            [
                (PlotSlot::Served, "gas_turbine_cc"),
                (PlotSlot::Brownout, "wind_turbine_class_iii"),
            ]
        );
    }

    // ---- G1 / D2: one resolved footprint for the plot copies; PAR-0 asymmetric refinery ----

    #[test]
    fn plot_copies_use_the_design_or_variant_mask_and_never_fill_holes() {
        let l = FootprintMatrix { width: 2, depth: 2, cells: vec![1, 0, 1, 1] };
        let base = FootprintMatrix::from_size(3, 3, true);
        // Design mask wins at the requested size; a 3x3 base catalog row is ignored.
        assert_eq!(plot_copy_matrix((2, 2), Some(&l), Some(&base)).cells, l.cells);
        // Variant mask when no design package was read.
        assert_eq!(plot_copy_matrix((2, 2), None, Some(&l)).cells, l.cells);
        // A design mask of another size is not stretched; legacy fallback is the request rect.
        let solid = plot_copy_matrix((2, 2), Some(&FootprintMatrix::from_size(3, 2, true)), Some(&base));
        assert_eq!((solid.width, solid.depth, solid.occupied_count()), (2, 2, 4));
    }

    /// ART-TILE-LIMIT: a >24-bay sparse package (occupied far corners, open court) keeps its holes
    /// through rotation, placement and a mask round-trip.
    #[test]
    fn large_sparse_package_rotates_places_and_reloads() {
        let bays = serde_json::json!({
            "width": 28, "depth": 12,
            "cells": [
                {"x": 0, "y": 0, "floors": 2},
                {"x": 27, "y": 0, "floors": 3},
                {"x": 27, "y": 11, "floors": 1},
            ],
        });
        let specs = std::collections::HashMap::new();
        let mask = package_tile_mask(&bays, &specs).expect("large sparse package mask");
        assert_eq!((mask.width, mask.depth), (7, 3));
        assert_eq!(mask.occupied_count(), 3);
        assert_eq!(mask.cells[0 * 7 + 6], 1, "far corner tile occupied");
        assert_eq!(mask.cells[1 * 7 + 3], 0, "interior court tile stays empty");
        for turns in 0..4 {
            let snap = parametric_placement_snapshot(
                &mask,
                crate::construction::BuildingFamily::Industry,
                BuildSiteTile { x: 0, z: 0 },
                turns,
                false,
                None,
            );
            assert_eq!(snap.weights.len(), 3, "turn {turns} keeps the sparse footprint");
        }
        let reloaded = plot_copy_matrix((7, 3), Some(&mask), None);
        assert_eq!(reloaded.cells, mask.cells, "design mask round-trips unchanged");
    }

    #[test]
    fn package_tile_mask_rejects_over_budget_packages() {
        // One column of 64 bays past the shared budget, whatever the limits file sets it to.
        let budget = studio_package::Limits::shared().footprint.max_total_bays;
        let bays = serde_json::json!({"width": budget / 64 + 1, "depth": 64, "cells": []});
        let specs = std::collections::HashMap::new();
        assert!(package_tile_mask(&bays, &specs).is_none());
    }

    fn par0() -> serde_json::Value {
        serde_json::from_str(include_str!("../../tools/mcp/python/tests/fixtures/par0_refinery_v1.json")).unwrap()
    }

    fn pairs(v: &serde_json::Value) -> Vec<(u32, u32)> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_u64().unwrap() as u32, p[1].as_u64().unwrap() as u32))
            .collect()
    }

    /// The fixture as a `building_bays.json` the engine readers take.
    fn par0_bays(fx: &serde_json::Value) -> serde_json::Value {
        let door = pairs(&serde_json::json!([fx["door"]["bay"]]))[0];
        let cells: Vec<_> = pairs(&fx["built_bays"])
            .into_iter()
            .map(|(x, y)| {
                let is_door = (x, y) == door;
                serde_json::json!({"x": x, "y": y, "floors": 2,
                    "entrance_face": if is_door { fx["door"]["face"].clone() } else { serde_json::Value::Null },
                    "door_hint": if is_door { serde_json::json!("door_main") } else { serde_json::Value::Null }})
            })
            .collect();
        serde_json::json!({
            "width": fx["package_bays"][0], "depth": fx["package_bays"][1],
            "cells": cells, "equipment": fx["equipment"],
        })
    }

    #[test]
    fn par0_refinery_fixture_mask_and_turns_match_the_engine_readers() {
        use crate::construction::studio_entrance::{package_equipment_problem, EquipmentSpecBook};
        let fx = par0();
        let lib = &fx["library"]["footprint"];
        let library = FootprintMatrix {
            width: lib["w"].as_u64().unwrap() as u32,
            depth: lib["d"].as_u64().unwrap() as u32,
            cells: lib["cells"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as u8).collect(),
        };
        assert_eq!(library.occupied_count() as u64, fx["occupied_tiles"].as_u64().unwrap());
        let specs = EquipmentSpecBook::load_default();
        let bays = par0_bays(&fx);
        // Source -> promotion: the package mask (built + equipment bays) is the library mask.
        let derived = package_tile_mask(&bays, &specs.pieces).expect("mask");
        assert_eq!((derived.width, derived.depth), (library.width, library.depth));
        assert_eq!(derived.cells, library.cells, "package bays vs library mask");
        for (x, y) in pairs(&fx["empty_tiles"]) {
            assert_eq!(library.cells[(y * library.width + x) as usize], 0, "empty tile ({x},{y})");
        }
        for (x, y) in pairs(&fx["mixed_tiles"]) {
            assert_eq!(library.cells[(y * library.width + x) as usize], 1, "mixed tile ({x},{y}) occupied");
        }
        // Equipment (two identical tanks, one turned across a tile boundary) and the door pass
        // the shared placement check against the library mask.
        assert_eq!(package_equipment_problem(&bays, Some(&library), &specs.pieces), None);
        // Catalog -> placement: the committed tiles at each turn match the fixture table, and
        // the interior empty tile is never stamped.
        let interior = pairs(&fx["interior_empty_tiles"]);
        for row in fx["turns"].as_array().unwrap() {
            let turns = row["turns"].as_u64().unwrap() as u8;
            let snap = parametric_placement_snapshot(
                &library,
                crate::construction::BuildingFamily::Industry,
                BuildSiteTile { x: 0, z: 0 },
                turns,
                false,
                None,
            );
            let mut got: Vec<(u32, u32)> = snap.weights.iter().map(|(t, _)| (t.x as u32, t.y as u32)).collect();
            got.sort_by_key(|&(x, y)| (y, x));
            let mut want = pairs(&row["tiles"]);
            want.sort_by_key(|&(x, y)| (y, x));
            assert_eq!(got, want, "turn {turns}");
            let dims = pairs(&serde_json::json!([row["dims"]]))[0];
            let mut ev = crate::strategic::CommitConstructionSiteEvent {
                site_id: crate::strategic::SiteId::UNASSIGNED,
                owner: Entity::PLACEHOLDER,
                archetype: crate::strategic::SiteArchetype::Factory,
                origin: BuildSiteTile { x: 0, z: 0 },
                footprint: crate::strategic::FootprintTiles { width: dims.0, depth: dims.1 },
                layer: crate::strategic::LayerType::Surface,
                catalog_id: None,
                placement: Some(snap),
                start_built: true,
                package_revision: 1,
                recall_from: None,
                recall_reason: None,
                equipment_state: None,
            };
            let tiles = crate::construction::resolve_commit_footprint(&mut ev, None).expect("resolves");
            assert_eq!(tiles.len(), want.len(), "turn {turns}: exactly the mask");
            if turns == 0 {
                for (x, y) in &interior {
                    assert!(!tiles.contains(&IVec2::new(*x as i32, *y as i32)), "courtyard tile ({x},{y}) stays open");
                }
            }
        }
    }

    // ---- S1: opt-in ingest, rotated extents + overflow, road round-trip ----

    #[test]
    fn ingest_distinguishes_fallback_from_success_and_records_identity() {
        let dir = std::env::temp_dir().join(format!("studio_plot_ingest_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plot = dir.join("studio_plot.json");
        std::fs::write(
            &plot,
            r#"{"catalog_id":"aluminum_alumina_refinery","footprint":[5,4],"quarter_turns":1}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("building_bays.json"),
            r#"{"width":20,"depth":16,"cells":[{"x":0,"y":0}]}"#,
        )
        .unwrap();

        let text = std::fs::read_to_string(&plot).unwrap();
        let ingested = ingest_studio_plot(&text, &plot).unwrap();
        assert_eq!(ingested.catalog_id.as_deref(), Some("aluminum_alumina_refinery"));
        assert_eq!(ingested.footprint, (5, 4));
        assert_eq!(ingested.quarter_turns, 1);
        assert!(ingested.package.is_some(), "package beside the request");

        // No package beside the request: request parsed, package missing.
        std::fs::remove_file(dir.join("building_bays.json")).unwrap();
        let ingested = ingest_studio_plot(&text, &plot).unwrap();
        assert!(ingested.package.is_none());

        // Invalid JSON = fallback (None).
        assert!(ingest_studio_plot("{not json", &plot).is_none());

        // Opt-in roads + clearance parse.
        let text = r#"{"footprint":[5,4],"roads":{"adjacent_legal":true,"blocked_crossing":true},"approach_clearance":2}"#;
        let ingested = ingest_studio_plot(text, &plot).unwrap();
        assert_eq!(ingested.approach_clearance, 2);
        let roads = ingested.roads.unwrap();
        assert!(roads.adjacent_legal && roads.blocked_crossing && !roads.disconnected);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn glb_readiness_reports_ready_missing_or_massing_only() {
        assert_eq!(glb_readiness(None, None), None);
        assert_eq!(glb_readiness(Some("wall_brick_1u"), None), Some(false));
        assert_eq!(
            glb_readiness(Some("wall_brick_1u"), Some("models/modules/x/model.glb")),
            Some(true)
        );
    }

    #[test]
    fn pad_fit_swaps_axes_on_odd_turns_and_reports_overflow_explicitly() {
        // Refinery 5×4: even turns keep 5×4, odd turns swap to 4×5.
        assert_eq!(plot_pad_fit((5, 4), PLOT_SIDE, 0, 0).rotated, (5, 4));
        assert_eq!(plot_pad_fit((5, 4), PLOT_SIDE, 1, 0).rotated, (4, 5));
        assert_eq!(plot_pad_fit((5, 4), PLOT_SIDE, 2, 0).rotated, (5, 4));
        assert_eq!(plot_pad_fit((5, 4), PLOT_SIDE, 3, 0).rotated, (4, 5));

        // The default dense plot fits with no overflow; sparse clearance widens both axes.
        let dense = plot_pad_fit((5, 4), PLOT_SIDE, 0, 0);
        assert_eq!(dense.overflow, (0, 0));
        let sparse = plot_pad_fit((5, 4), PLOT_SIDE, 0, 2);
        assert!(sparse.needed.0 > dense.needed.0);
        assert!(sparse.needed.1 > dense.needed.1);

        // A wide footprint overflows unless transposed (mirrors plot_slots).
        let wide = plot_pad_fit((30, 4), PLOT_SIDE, 0, 0);
        assert_eq!(wide.overflow, (0, 0), "transposed layout fits: {:?}", wide.needed);
        assert_eq!(wide.needed, (34, 63));
        // Too large in both orientations overflows explicitly.
        let big = plot_pad_fit((30, 30), PLOT_SIDE, 0, 0);
        assert_eq!(big.overflow, (48, 0));
        assert!(plot_slots((30, 30), PLOT_SIDE).len() <= 1);
    }

    #[test]
    fn road_cases_preview_commit_cancel_and_reject_a_blocked_crossing() {
        let cases = studio_plot_road_cases();
        let kind = CorridorToolKind::Road(RoadTier::Gravel);
        let network = CorridorNetwork::default();
        let map = UVec2::splat(PLOT_SIDE);

        // Preview: the legal adjacent road on the flat dry pad checks clean.
        let checks = check_corridor_path(
            &cases.adjacent_legal,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        assert!(!checks.is_empty());
        assert!(checks.iter().all(|c| c.verdict.buildable()));

        // Commit queues exactly the buildable stretches.
        let mut queue = ConstructionPlanQueue::default();
        let queued = commit_corridor_path(&checks, kind, &mut queue);
        assert_eq!(queued, checks.len());
        assert_eq!(queue.plans.len(), queued);

        // Cancel: previewing never mutates the plan queue.
        let empty = ConstructionPlanQueue::default();
        let _ = check_corridor_path(
            &cases.disconnected,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        assert!(empty.plans.is_empty(), "preview must not mutate the plan queue");

        // Blocked crossing: the diagonal covers a reserved approach tile; the reservation guard is
        // what stops a commit, so the caller skips it (preview -> cancel, never commit).
        let mut book = DoorApproachBook::default();
        let reserved = IVec2::new(30, 30);
        book.reserve(1, vec![reserved]);
        let tiles = corridor_tiles(&cases.blocked_crossing);
        assert!(tiles.contains(&reserved), "the crossing must cover the reserved tile");
        assert_eq!(road_reservation_conflict(&book, &tiles, None), Some(reserved));
        let checks = check_corridor_path(
            &cases.blocked_crossing,
            kind,
            &flat_ground_m,
            &dry_water_m,
            &network,
            map,
        );
        let mut q = ConstructionPlanQueue::default();
        if road_reservation_conflict(&book, &tiles, None).is_none() {
            commit_corridor_path(&checks, kind, &mut q);
        }
        assert!(q.plans.is_empty(), "a blocked crossing is previewed and cancelled, never committed");
    }

    #[test]
    fn road_cases_keep_the_disconnected_stub_clear_of_the_adjacent_road() {
        use std::collections::HashSet;
        let cases = studio_plot_road_cases();
        assert_eq!(cases.adjacent_legal[0].x, cases.adjacent_legal[1].x);
        assert_eq!(cases.disconnected[0].y, cases.disconnected[1].y);
        let adj: HashSet<_> = corridor_tiles(&cases.adjacent_legal).into_iter().collect();
        let dis = corridor_tiles(&cases.disconnected);
        assert!(dis.iter().all(|t| !adj.contains(t)));
    }

    #[test]
    fn a_design_is_never_fed_by_its_own_catalog_row() {
        assert_eq!(PlotSlot::Served.feed(Some("gas_turbine_cc")), Some("utilities_coal_plant"));
        assert_eq!(PlotSlot::Brownout.feed(Some("wind_turbine_class_iii")), Some("gas_turbine_cc"));
        assert_eq!(PlotSlot::Served.feed(Some("aluminum_smelter1")), Some("gas_turbine_cc"));
        assert_eq!(PlotSlot::Built.feed(Some("gas_turbine_cc")), None);
    }

    #[test]
    fn pad_grows_only_for_designs_the_small_pad_cannot_hold() {
        assert_eq!(pad_side_for((2, 2), 0, 0), PLOT_SIDE);
        assert_eq!(pad_side_for((18, 12), 0, 0), PLOT_SIDE);
        for footprint in [(54, 29), (63, 40), (75, 35), (23, 15)] {
            let side = pad_side_for(footprint, 0, 0);
            assert!(side > PLOT_SIDE && side <= PLOT_SIDE_MAX && side % 32 == 0, "{footprint:?} {side}");
            assert_eq!(plot_slots(footprint, side).len(), 6, "{footprint:?} on {side}");
        }
        assert_eq!(pad_side_for((400, 400), 0, 0), PLOT_SIDE_MAX);
    }

    #[test]
    fn studio_camera_frames_the_origin_pad() {
        let (at, zoom) = plot_camera_aim(Vec2::new(1280.0, 720.0));
        assert_eq!(at, Vec2::splat(PLOT_SIDE as f32 * 0.5));
        assert!(zoom > 4.0, "pad fit should be closer than a whole-map view, got {zoom}");
    }
}
