//! Artist Studio test plot (`--test studio`): one design on a small flat pad, nothing else.
//!
//! PLAN-STUDIO-ENGINE-INGEST-v1 SEI-1a. A building test must not pay for a full world, its towns,
//! armies, fire or weather. The harness generates the smallest world ([`PLOT_SIDE`]², no rivers,
//! lakes or settlements; see `engine::test_harness::world_gen_params_for_maneuver`). This scene then:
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
//! Presentation and harness only: no gameplay system reads this scene's resources.

use bevy::prelude::*;
use serde::Deserialize;

use crate::combat::warheads::{load_warheads, WarheadCatalog};
use crate::construction::FootprintMatrix;
use crate::construction::{
    parametric_placement_snapshot, BuildingDefinitionRegistry, PowerLineRequest, PowerLineSource,
};
use crate::construction::{BlastIntent, BlastIntentQueue};
use crate::construction::{
    BuildStripState, ConstructionTileVisualSettings, StudioMassingOverride, ToolContext,
};
use crate::engine::test_harness::ActiveTestScene;
use crate::entities::production::power::PowerPlant;
use crate::infrastructure::VoltageClass;
use crate::render::pixel_world::power_lights::{BuildingPowerLights, PowerLightState};
use crate::strategic::{BuildSiteTile, ConstructionSite, PlannedSite};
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
/// Gap between slots in the row, in tiles.
pub const SLOT_GAP_TILES: u32 = 3;
/// Pad height above the world water line, so no plot cell reads as sea or lake.
const PAD_ABOVE_WATER_LINE_M: f32 = 12.0;
/// Path of the Studio's plot request (see module docs).
pub const STUDIO_PLOT_ENV: &str = "RUST_ENGINE_STUDIO_PLOT";
const FEED_MARGIN_TILES: u32 = 8;
const FEED_START_SPEED: f32 = 1000.0;
const FEED_START_TIMEOUT_STEPS: u64 = 1200;
/// Every neighbouring slot or feed must sit at least this many blast radii from the strike centre.
pub const STRIKE_CLEARANCE_FACTOR: f32 = 1.35;

/// What each slot of the row shows, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotSlot {
    /// The Studio design's own massing (reference massing).
    Design,
    /// Linked catalog row, standing and operational.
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

    fn feed(self) -> Option<&'static str> {
        match self {
            Self::Served => Some("gas_turbine_cc"),
            Self::Brownout => Some("wind_turbine_class_iii"),
            _ => None,
        }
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
    feed_origins: Vec<BuildSiteTile>,
    /// Feed startup finished (or timed out); the strike waits for it.
    feeds_settled: bool,
    strike: Option<StudioPlotStrike>,
    /// The strike was sent or skipped; it is never sent twice.
    strike_done: bool,
    /// The design package (`building_bays.json` beside the request), read once at startup.
    /// Its tile mask ([`package_tile_mask`]) is what the catalog copies occupy.
    pub design_bays: Option<serde_json::Value>,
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
    let dim = |k: &str| bays.get(k)?.as_u64().filter(|n| (1..=64).contains(n)).map(|n| n as u32);
    let (bw, bd) = (dim("width")?, dim("depth")?);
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
) -> Option<Vec<(PlotSlot, BuildSiteTile)>> {
    let (w, d) = swap_axes(footprint, swap);
    let width = w.checked_mul(3)?.checked_add(2 * SLOT_GAP_TILES)?;
    let depth = d.checked_mul(2)?.checked_add(SLOT_GAP_TILES)?;
    if width.checked_add(2 * FEED_MARGIN_TILES)? > side || depth > side {
        return None;
    }
    let mut slots = Vec::new();
    for (row, states) in PlotSlot::ROWS.into_iter().enumerate() {
        for (column, slot) in states.into_iter().enumerate() {
            let x = (side - width) / 2 + column as u32 * (w + SLOT_GAP_TILES);
            let z = (side - depth) / 2 + row as u32 * (d + SLOT_GAP_TILES);
            let (x, z) = swap_axes((x, z), swap);
            slots.push((slot, BuildSiteTile { x, z }));
        }
    }
    Some(slots)
}

/// Centre both rows and reserve the outer edges for their independent feeds.
#[must_use]
pub fn plot_slots(footprint: (u32, u32), side: u32) -> Vec<(PlotSlot, BuildSiteTile)> {
    let footprint = (footprint.0.max(1), footprint.1.max(1));
    if let Some(slots) =
        two_row_layout(footprint, side, false).or_else(|| two_row_layout(footprint, side, true))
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

/// Startup: read the Studio's plot request once (no per-frame disk reads).
pub fn load_studio_plot_request(mut plot: ResMut<StudioPlotScene>) {
    let Ok(path) = std::env::var(STUDIO_PLOT_ENV) else {
        plot.footprint = (2, 2);
        return;
    };
    let file = std::fs::read_to_string(path.trim())
        .ok()
        .and_then(|t| serde_json::from_str::<PlotFile>(&t).ok());
    let Some(file) = file else {
        warn!(target: "studio_plot", "studio plot request at {path} is missing or invalid; using a 2x2 slot");
        plot.footprint = (2, 2);
        return;
    };
    let [w, d] = file.footprint.unwrap_or([2, 2]);
    plot.footprint = (w.max(1), d.max(1));
    plot.design_bays = std::path::Path::new(path.trim())
        .parent()
        .map(|dir| dir.join("building_bays.json"))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    plot.catalog_id = file.catalog_id.filter(|c| !c.is_empty());
    plot.quarter_turns = file.quarter_turns.unwrap_or_default() % 4;
    plot.requested_time = file.time_of_day_secs;
    plot.light_percent = file.light_percent.map(|v| v.min(200));
    plot.strike = file.strike.filter(|s| !s.warhead.is_empty());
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
            let tiles = (0..PLOT_SIDE)
                .flat_map(|z| (0..PLOT_SIDE).map(move |x| IVec2::new(x as i32, z as i32)))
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
    let Some(def) = registry.get(&catalog_id) else {
        warn!(target: "studio_plot", "unknown linked catalog row {catalog_id}");
        return;
    };
    if def.power_consumption <= 0.0 || def.utility_role.is_some() {
        warn!(target: "studio_plot", "{catalog_id} may not present a consumer lamp in every slot");
    }
    let rotated = plot.quarter_turns % 2 != 0;
    let footprint = swap_axes(plot.footprint, rotated);
    let (w, d) = footprint;
    let slots = plot_slots(footprint, PLOT_SIDE);
    if slots.len() <= 1 {
        warn!(target: "studio_plot", "the linked footprint is too large for two rows and their feeds");
        return;
    }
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
        if let Some(source) = slot.feed().and_then(|id| registry.get(id)) {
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
                if x + sw <= PLOT_SIDE && z + sd <= PLOT_SIDE {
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
                    plot.feed_origins.push(source_origin);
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

/// Run normal generation dispatch at scenario speed until the feeds come online.
fn start_studio_plot_feeds_system(
    mut plot: ResMut<StudioPlotScene>,
    mut sim: ResMut<SimControlState>,
    steps: Res<SimStepClock>,
    plants: Query<(&crate::strategic::PlannedSite, &PowerPlant)>,
    mut startup: Local<FeedStartup>,
    mut clock: ResMut<crate::systems::sim_control::TimeOfDayRequest>,
) {
    match *startup {
        FeedStartup::Pending if !sim.paused && sim.speed > 0.0 && !plot.feed_origins.is_empty() => {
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
            let ready = plot.feed_origins.iter().all(|origin| {
                plants
                    .iter()
                    .any(|(site, plant)| site.origin == *origin && plant.current_output > 0.0)
            });
            let expired = steps.steps.saturating_sub(first_step) >= FEED_START_TIMEOUT_STEPS;
            if ready || expired {
                sim.speed = previous_speed;
                restore_requested_time(&mut *clock);
                *startup = FeedStartup::Finished;
                plot.feeds_settled = true;
                if ready {
                    info!(target: "studio_plot", "grid feeds have started");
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
    let slots = plot_slots(footprint, PLOT_SIDE);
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
    plot_slots(footprint, PLOT_SIDE)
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
    if !plot.feed_origins.is_empty() && !plot.feeds_settled {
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

/// Record the presentation owner's actual lamp state when it changes.
fn log_studio_plot_power_system(
    plot: Res<StudioPlotScene>,
    sites: Query<(Entity, &crate::strategic::PlannedSite)>,
    lights: Option<Res<BuildingPowerLights>>,
    registry: Res<BuildingDefinitionRegistry>,
    mut previous: Local<Vec<(Entity, Option<PowerLightState>)>>,
) {
    let Some(lights) = lights else { return };
    let footprint = swap_axes(plot.footprint, plot.quarter_turns % 2 != 0);
    for (slot, origin) in plot_slots(footprint, PLOT_SIDE) {
        let Some((entity, planned)) = sites.iter().find(|(_, site)| {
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
        if slot == PlotSlot::Brownout
            && previous.iter().all(|(id, _)| *id != entity)
            && crate::entities::production::power::systems::resolve_overload_shed_rank(
                &registry,
                Some(planned),
                None,
            )
            .is_some()
        {
            warn!(target: "studio_plot", "the grid sheds this catalog row before it can show a brownout");
        }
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
    let Some(origin) = plot_slots(footprint, PLOT_SIDE).first().map(|(_, o)| *o) else {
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
                    seed_studio_plot_sites_system,
                    arm_studio_plot_view_system,
                    log_studio_plot_power_system,
                )
                    .chain()
                    .run_if(studio_plot_active),
            )
            .add_systems(
                Update,
                start_studio_plot_feeds_system
                    .after(seed_studio_plot_sites_system)
                    .after(SimControlSystemSet::AdvanceSimTick)
                    .run_if(studio_plot_active),
            )
            .add_systems(
                Update,
                strike_studio_plot_copy_system
                    .after(start_studio_plot_feeds_system)
                    .before(crate::construction::execute_blast_intents_system)
                    .run_if(studio_plot_active),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            feed_origins: vec![BuildSiteTile { x: 1, z: 1 }],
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
            .feed_origins = vec![BuildSiteTile { x: 1, z: 1 }];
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
            .filter_map(|slot| slot.feed().map(|source| (slot, source)))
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
}
