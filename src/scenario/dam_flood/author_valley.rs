//! Authored valley for DamFlood — bed + corridor depth (PLAN-WATER-DEPTH-TRUTH-v1 W4).
//! Look class on `WorldWaterGrid` is a bake hint only; gameplay wet is depth.

use bevy::prelude::*;

use crate::engine::test_harness::ActiveTestScene;
use crate::render::fx_spine::water_surface_visual::WaterSurfaceVisualCatalog;
use crate::systems::water::WorldStaticWaterDepth;
use crate::terrain::family::default_terrain_families;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::water_class::{WaterClass, WorldWaterGrid};
use crate::terrain::generation::{DenseTerrainHydrationGate, WorldGenDenseTerrainCache};
use crate::terrain::generation::world_generator_enhanced::{WorldGenParams, WorldGenProgress};
use crate::terrain::stamp::{apply_terrain_stamp, TerrainEdited, TerrainStampBuffers};

use super::fixture::load_dam_valley_fixture;
use super::scene_seed::DamFloodWaterConfigLatch;

const RIVER_HALF_WIDTH: u32 = 6;
/// Fallback soil/fuel moisture when a plot omits a value (0..1).
pub const WOODLAND_TEST_MOISTURE: f32 = 0.38;
/// Width (tiles) of the bare stone firebreak around each woodland fire plot.
pub const WOODLAND_FIREBREAK_TILES: i32 = 8;
/// Authored channel depth (metres) — matrix wet / inundation threshold uses [`WET_DEPTH_M`].
const CORRIDOR_DEPTH_M: f32 = 3.5;

/// Valley profile (OP-12). Heights are metres above the channel bed at the same z; the author
/// converts to the matrix's normalised elevation with `WorldGenParams::elevation_range_m`.
///
/// The old profile put the banks at `water_line + 0.10` (~310 m above the bed) and rising, so a
/// 40 m embankment could only ever fill a 7-tile canyon and the forest floodplain stayed dry. Now
/// the floodplain is a low terrace inside the crest, hills close the valley at the narrows (dam
/// abutments) and at its head, and walls bound it on both sides, so the reservoir is real
/// topography filled by the real solver.
///
/// Channel bed fall per tile. Uniform flow of the baseflow in the 7-tile channel at the static
/// depth (`CORRIDOR_DEPTH_M`) needs a water-surface fall of about 0.02 m/tile on the solver's
/// conductance (`Q = 16*dx*sqrt(g*h) * dEta` per cell); a steeper bed (it was 0.15 m/tile) makes
/// the solver run the river as a ~7 cm film while world static water says 3.5 m (OP-10 seam).
pub const CHANNEL_FALL_M_PER_TILE: f32 = 0.02;
/// Floodplain terrace above the channel bed once the bank ramp finishes, and its cross-slope.
pub const TERRACE_ABOVE_BED_M: f32 = 6.0;
pub const TERRACE_SLOPE_M_PER_TILE: f32 = 0.15;
/// Dry tiles over which terrace height ramps from [`BANK_LIP_ABOVE_BED_M`] to [`TERRACE_ABOVE_BED_M`].
pub const BANK_RAMP_TILES: u32 = 6;
/// First dry tile above the bed (soft lip — avoids a full terrace cliff at the wet edge).
pub const BANK_LIP_ABOVE_BED_M: f32 = 2.5;
/// Lowest dry cell above the world water line (see [`ValleyProfile::bed0_m`]).
pub const LAND_ABOVE_WATER_LINE_M: f32 = 2.0;
/// Valley walls: start this many tiles from the river axis, rise this fast, plateau at this height.
pub const WALL_START_TILES: u32 = 100;
/// How far (tiles) each wall line wanders in or out along the valley (mean = `WALL_START_TILES`).
pub const WALL_WANDER_TILES: f32 = 16.0;
pub const WALL_RISE_M_PER_TILE: f32 = 12.0;
pub const WALL_PLATEAU_M: f32 = 100.0;
/// Dam abutment hills across the narrows (must stand above crest + freeboard).
pub const ABUTMENT_M: f32 = 90.0;
/// Rows fully abutment-high either side of the dam centre row.
pub const ABUTMENT_FULL_ROWS: f32 = 8.0;
/// Upstream fade (reservoir side): short so the floodplain stays below crest.
pub const ABUTMENT_FADE_UPSTREAM_ROWS: f32 = 18.0;
/// Downstream fade (construction approach): long enough for gravel ≤12% HQ→dam pad.
pub const ABUTMENT_FADE_DOWNSTREAM_ROWS: f32 = 64.0;
/// The valley head closes (hills across the floodplain) this many rows upstream of the dam.
pub const HEAD_START_ROWS: i32 = 88;
pub const HEAD_RISE_ROWS: i32 = 32;
pub const HEAD_RISE_M: f32 = 70.0;

/// Geometry that places the narrows in the profile.
#[derive(Clone, Copy, Debug)]
pub struct ValleyProfile {
    pub river_x: i32,
    /// Dam centre row (a 2-row footprint centred on the narrows covers `dam_z` +- 1).
    pub dam_z: f32,
    pub dam_half_span: i32,
    pub head_z: i32,
}

impl ValleyProfile {
    #[must_use]
    pub fn from_fixture(f: &super::fixture::DamValleyFixture) -> Self {
        Self {
            river_x: f.narrows_tile.0,
            dam_z: f.narrows_tile.1 as f32 - 0.5,
            dam_half_span: (f.dam_span_tiles.max(4) / 2) as i32,
            head_z: f.narrows_tile.1 + HEAD_START_ROWS,
        }
    }

    /// Ground height above the channel bed (same z) at tile `(x, z)`; 0 inside the channel.
    #[must_use]
    pub fn above_channel_m(&self, x: i32, z: i32) -> f32 {
        let dx = (x - self.river_x).unsigned_abs();
        if dx <= RIVER_HALF_WIDTH {
            return 0.0;
        }
        let (xf, zf) = (x as f32, z as f32);
        // Soft bank: lip at BANK_LIP, then ramp to full terrace — channel is a hole with a slope,
        // not a 6 m cliff at the wet edge (matches world-gen bank soften).
        let from_edge = dx - RIVER_HALF_WIDTH;
        let ramp = (from_edge as f32 / BANK_RAMP_TILES as f32).clamp(0.0, 1.0);
        let terrace =
            BANK_LIP_ABOVE_BED_M + (TERRACE_ABOVE_BED_M - BANK_LIP_ABOVE_BED_M) * ramp;
        // Gentle swells on the floodplain (0..+2 m: never below the lip, so the lowest dry
        // ground stays above the world water line and is never stamped as lake).
        let swell = 1.0 + 0.6 * (xf * 0.21 + zf * 0.13).sin() + 0.4 * (zf * 0.17 - xf * 0.07).sin();
        let mut m = terrace
            + from_edge as f32 * TERRACE_SLOPE_M_PER_TILE
            + swell.max(0.0) * ramp;
        // Valley walls wander along the valley (each bank its own line), so a full reservoir
        // has a natural shoreline instead of a ruler-straight edge.
        let side = if x >= self.river_x { 1.3 } else { 0.0 };
        let wall_start = WALL_START_TILES as f32
            + WALL_WANDER_TILES * (0.6 * (zf * 0.11 + side).sin() + 0.4 * (zf * 0.27 + 2.0 * side).sin());
        let into_wall = dx as f32 - wall_start;
        if into_wall > 0.0 {
            m += (into_wall * WALL_RISE_M_PER_TILE).min(WALL_PLATEAU_M);
        }
        // Abutments: only outside the dam span, so the dam closes exactly the gap between them.
        // Asymmetric Z fade — short upstream (keep reservoir floodplain below crest), long
        // downstream so HQ→dam gravel can climb the face within gravel max grade (12%).
        if dx as i32 >= self.dam_half_span {
            let signed = z as f32 - self.dam_z;
            let fade = if signed < 0.0 {
                ABUTMENT_FADE_DOWNSTREAM_ROWS
            } else {
                ABUTMENT_FADE_UPSTREAM_ROWS
            };
            let dz = signed.abs();
            let t = ((fade - dz) / (fade - ABUTMENT_FULL_ROWS)).clamp(0.0, 1.0);
            m += ABUTMENT_M * t;
        }
        // Valley head, curved across the valley.
        let head = self.head_z as f32 + 6.0 * (xf * 0.09).sin() + 3.0 * (xf * 0.23 + 0.7).sin();
        let h = ((zf - head) / HEAD_RISE_ROWS as f32).clamp(0.0, 1.0);
        m += HEAD_RISE_M * h * h * (3.0 - 2.0 * h);
        m
    }

    /// Channel bed at row 0 (metres above the world datum). The datum is chosen so the lowest dry
    /// bank lip ([`BANK_LIP_ABOVE_BED_M`]) stands [`LAND_ABOVE_WATER_LINE_M`] above the world water
    /// line: terrain stamping (`stamp_water_class`) turns any cell at or under the water line into
    /// a Lake, which made the whole forest floodplain open water to ecology (no vegetation,
    /// `CELL_WATER`) while the water grid and the voxel field still called it dry land.
    #[must_use]
    pub fn bed0_m(water_line: f32, range_m: f32) -> f32 {
        water_line * range_m + LAND_ABOVE_WATER_LINE_M - BANK_LIP_ABOVE_BED_M
    }

    /// Channel bed height above the world datum at row `z` given the bed at row 0.
    #[must_use]
    pub fn channel_bed_m(bed0_m: f32, z: i32) -> f32 {
        bed0_m + CHANNEL_FALL_M_PER_TILE * z as f32
    }
}

#[derive(Resource, Debug, Default)]
pub struct DamFloodValleyAuthorLatch {
    pub done: bool,
}

/// A dam world that asks for no rivers or lakes skips hydrology, so no water grid is made. The valley
/// is stamped onto one: give it an all-dry grid of map size once the world job has finished.
pub fn dry_dam_water_grid_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    params: Res<WorldGenParams>,
    progress: Option<Res<WorldGenProgress>>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    grid: Option<Res<WorldWaterGrid>>,
    mut commands: Commands,
) {
    if (!crate::scenario::dam_flood_session_active(launch.as_deref())
        && !scene.is_some_and(|s| s.0.is_dam_flood()))
        || params.river_count > 0
        || params.lake_count > 0
        || progress.is_some_and(|p| p.running)
    {
        return;
    }
    let (width, height) = (params.width, params.height);
    let Some(dense) = dense else {
        return;
    };
    if !dense.is_live_height_grid() || dense.width != width || dense.height != height {
        return;
    }
    let n = (width as usize) * (height as usize);
    if grid.is_some_and(|g| g.width == width && g.height == height && g.classes.len() == n) {
        return;
    }
    commands.insert_resource(WorldWaterGrid {
        width,
        height,
        classes: vec![WaterClass::Dry; n],
        stamp: params.seed,
    });
}

pub fn author_dam_flood_valley_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut latch: ResMut<DamFloodValleyAuthorLatch>,
    params: Res<WorldGenParams>,
    mut grid: Option<ResMut<WorldWaterGrid>>,
    mut dense: Option<ResMut<WorldGenDenseTerrainCache>>,
    mut static_depth: Option<ResMut<WorldStaticWaterDepth>>,
    mut chunks: Query<(&Chunk, &mut ChunkCellMatrix)>,
    mut gate: Option<ResMut<DenseTerrainHydrationGate>>,
    mut edited: MessageWriter<TerrainEdited>,
) {
    if latch.done
        || (!crate::scenario::dam_flood_session_active(launch.as_deref())
            && !scene.is_some_and(|s| s.0.is_dam_flood()))
    {
        return;
    }
    let Some(grid) = grid.as_mut() else {
        return;
    };
    let Some(dense) = dense.as_mut() else {
        return;
    };
    if !dense.is_live_height_grid() || grid.width == 0 || grid.height == 0 || chunks.is_empty() {
        return;
    }

    let fixture = load_dam_valley_fixture();
    let cx = fixture.narrows_tile.0.max(0) as u32;
    let cz = fixture.narrows_tile.1.max(0) as u32;
    let w = grid.width.min(dense.width);
    let h = grid.height.min(dense.height);
    let n = (w as usize) * (h as usize);
    if grid.classes.len() < n || dense.elevation.len() < n {
        return;
    }

    let water_line = params.biome_tuning.shallow_water_height_max;
    let range_m = params.elevation_range_m.max(1.0);
    let bed0_m = ValleyProfile::bed0_m(water_line, range_m);
    let profile = ValleyProfile::from_fixture(&fixture);
    let families = default_terrain_families();
    let grassland = families
        .id("Grassland")
        .unwrap_or(crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID);
    // CLOSE-T3: the fixture's forest floodplain is forest ground (S0 "forest on the floodplain");
    // grassland everywhere capped every stand at shrub, so no tree stage could exist.
    let forest = families.id("Forest").unwrap_or(grassland);
    // Firebreak rings (cleared stone) around each woodland fire plot so the three moisture
    // bands stay isolated and cannot run into the dam / floodplain test.
    let stone = families.id("Stone").unwrap_or(grassland);
    let fp = &fixture.forest_floodplain;
    let plots = if fixture.woodland_fire_plots.is_empty() {
        vec![super::fixture::WoodlandFirePlot {
            id: "legacy".into(),
            aabb: fixture.woodland_test_zone.clone(),
            moisture: WOODLAND_TEST_MOISTURE,
            strike_tile: (
                (fixture.woodland_test_zone.min.0 + fixture.woodland_test_zone.max.0) / 2,
                (fixture.woodland_test_zone.min.1 + fixture.woodland_test_zone.max.1) / 2,
            ),
        }]
    } else {
        fixture.woodland_fire_plots.clone()
    };
    let in_floodplain = |x: u32, z: u32| {
        let (x, z) = (x as i32, z as i32);
        x >= fp.min.0 && x <= fp.max.0 && z >= fp.min.1 && z <= fp.max.1
    };
    let plot_at = |x: i32, z: i32| -> Option<&super::fixture::WoodlandFirePlot> {
        plots.iter().find(|p| p.aabb.contains(x, z))
    };
    let in_any_firebreak = |x: i32, z: i32| -> bool {
        plots.iter().any(|p| {
            !p.aabb.contains(x, z) && p.aabb.contains_padded(x, z, WOODLAND_FIREBREAK_TILES)
        })
    };

    let mut elevation = dense.elevation[..n].to_vec();
    let mut moisture = dense.moisture[..n].to_vec();
    let mut family = dense.family[..n].to_vec();
    let mut water_class = vec![WaterClass::Dry; n];
    let mut static_depth_m = vec![0.0_f32; n];
    let mut restore_beds = Vec::new();

    for z in 0..h {
        for x in 0..w {
            let dx = (x as i32 - cx as i32).unsigned_abs();
            let i = (z as usize) * (w as usize) + (x as usize);
            if dx <= RIVER_HALF_WIDTH {
                water_class[i] = WaterClass::River;
                let bed_m = ValleyProfile::channel_bed_m(bed0_m, z as i32);
                elevation[i] = (bed_m / range_m).clamp(0.02, 0.98);
                moisture[i] = 0.95;
                static_depth_m[i] = CORRIDOR_DEPTH_M;
                restore_beds.push((x, z, bed_m));
            } else {
                let ground_m = ValleyProfile::channel_bed_m(bed0_m, z as i32)
                    + profile.above_channel_m(x as i32, z as i32);
                elevation[i] = (ground_m / range_m).clamp(0.02, 0.98);
                moisture[i] = moisture[i].min(0.55);
                let (xi, zi) = (x as i32, z as i32);
                let plot = plot_at(xi, zi);
                let in_woodland = plot.is_some();
                let in_firebreak = !in_woodland && in_any_firebreak(xi, zi);
                family[i] = if in_firebreak {
                    stone
                } else if in_floodplain(x, z) || in_woodland {
                    forest
                } else {
                    grassland
                };
                if let Some(p) = plot {
                    moisture[i] = moisture[i].min(p.moisture.clamp(0.05, 0.95));
                }
                static_depth_m[i] = 0.0;
            }
        }
    }

    let buffers = TerrainStampBuffers {
        width: w,
        height: h,
        elevation,
        moisture,
        family,
        water_class,
        static_depth_m: Some(static_depth_m),
        restore_channel_beds: Some(restore_beds),
    };
    let Some(stamp) = apply_terrain_stamp(
        &buffers,
        true,
        true,
        true,
        params.as_ref(),
        dense,
        grid,
        static_depth.as_deref_mut(),
        &mut chunks,
        gate.as_deref_mut(),
    ) else {
        return;
    };
    edited.write(TerrainEdited {
        stamp,
        width: w,
        height: h,
    });
    latch.done = true;
    info!(
        target: "dam_flood::author_valley",
        "stamped bed+depth corridor at x={cx} z≈{cz} half_width={RIVER_HALF_WIDTH} depth_m={CORRIDOR_DEPTH_M} stamp={stamp}"
    );
}

/// DamFlood-only: after a valley stamp, re-arm scene baseflow / gauge config.
/// Generic water/raster rearm is [`crate::terrain::stamp::react_terrain_edited_rearm_water_system`].
pub fn author_dam_flood_valley_rearm_water_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut edited: MessageReader<TerrainEdited>,
    mut rear_latch: Local<bool>,
    mut water_cfg: Option<ResMut<DamFloodWaterConfigLatch>>,
) {
    if *rear_latch
        || (!crate::scenario::dam_flood_session_active(launch.as_deref())
            && !scene.is_some_and(|s| s.0.is_dam_flood()))
    {
        return;
    }
    let mut any = false;
    for _ in edited.read() {
        any = true;
    }
    if !any {
        return;
    }
    *rear_latch = true;
    if let Some(cfg) = water_cfg.as_mut() {
        cfg.enqueued = false;
    }
}

/// Presentation-only corridor inject after bed+depth author (look, not gameplay).
pub fn author_dam_flood_valley_catalog_look_system(
    scene: Option<Res<ActiveTestScene>>,
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    latch: Res<DamFloodValleyAuthorLatch>,
    grid: Option<Res<WorldWaterGrid>>,
    mut catalog: Option<ResMut<WaterSurfaceVisualCatalog>>,
    mut done: Local<bool>,
) {
    if *done
        || !latch.done
        || (!crate::scenario::dam_flood_session_active(launch.as_deref())
            && !scene.is_some_and(|s| s.0.is_dam_flood()))
    {
        return;
    }
    let Some(grid) = grid.as_ref() else {
        return;
    };
    let Some(cat) = catalog.as_mut() else {
        return;
    };
    let fixture = load_dam_valley_fixture();
    let cx = fixture.narrows_tile.0.max(0) as u32;
    let w = grid.width;
    let h = grid.height;
    **cat = WaterSurfaceVisualCatalog::default();
    cat.grid_width = w;
    cat.grid_height = h;
    cat.stamp = grid.stamp;
    cat.inject_ns_river_corridor(cx, 4, h.saturating_sub(4), RIVER_HALF_WIDTH);
    *done = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dam_world_without_rivers_or_lakes_gets_a_dry_water_grid_once_finished() {
        let mut app = App::new();
        let mut params = WorldGenParams::default();
        (params.width, params.height) = (8, 4);
        (params.river_count, params.lake_count) = (0, 0);
        app.insert_resource(params)
            .insert_resource(ActiveTestScene(crate::engine::TestScene::DamFlood))
            .insert_resource(WorldGenProgress { running: true, ..default() })
            .insert_resource(WorldGenDenseTerrainCache {
                width: 8,
                height: 4,
                elevation: vec![0.5; 32],
                moisture: vec![0.5; 32],
                temperature: vec![0.5; 32],
                family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; 32],
                region_index: vec![0; 32],
            })
            .add_systems(Update, dry_dam_water_grid_system);
        app.update();
        assert!(app.world().get_resource::<WorldWaterGrid>().is_none(), "world job still running");

        app.world_mut().resource_mut::<WorldGenProgress>().running = false;
        app.update();
        let grid = app.world().resource::<WorldWaterGrid>();
        assert_eq!((grid.width, grid.height), (8, 4));
        assert_eq!(grid.classes, vec![WaterClass::Dry; 32]);

        // A grid left from a smaller world is replaced; a fitting one is kept.
        app.insert_resource(WorldWaterGrid::default());
        app.update();
        assert_eq!(app.world().resource::<WorldWaterGrid>().classes.len(), 32);
        app.world_mut().resource_mut::<WorldWaterGrid>().classes[0] = WaterClass::River;
        app.update();
        assert_eq!(app.world().resource::<WorldWaterGrid>().classes[0], WaterClass::River);
    }

    /// 640² production narrows (fixture `dam_valley_v1`).
    fn profile() -> ValleyProfile {
        ValleyProfile {
            river_x: 320,
            dam_z: 319.5,
            dam_half_span: 12,
            head_z: 320 + HEAD_START_ROWS,
        }
    }

    /// Dam crest height above the lowest bed in its footprint (catalog `dam_embankment_v1`).
    const CREST_M: f32 = 40.0;

    #[test]
    fn floodplain_sits_below_the_crest_so_the_reservoir_can_cover_it() {
        let p = profile();
        // Upstream of the short abutment fade (dz ≥ 18 → z ≥ 338): forest floodplain must stay
        // below crest so the reservoir can cover it.
        for z in 340..=400 {
            for x in 240..=400 {
                if (x - p.river_x).unsigned_abs() <= RIVER_HALF_WIDTH {
                    continue;
                }
                let above = p.above_channel_m(x, z);
                assert!(
                    (0.0..CREST_M - 10.0).contains(&above),
                    "({x},{z}) is {above} m above the bed, a {CREST_M} m dam cannot flood it"
                );
            }
        }
    }

    /// T-5: terrain stamping makes every cell at/under the water line a Lake (open water: no
    /// vegetation, `CELL_WATER`). The dry floodplain must stamp as land, the channel stays River.
    #[test]
    fn dry_valley_ground_stamps_as_land_not_lake() {
        use crate::terrain::generation::passes::stamp_water_class;
        let tuning = crate::terrain::biome::BiomeTuning::default();
        let (wl, range) = (tuning.shallow_water_height_max, 1200.0_f32);
        let bed0 = ValleyProfile::bed0_m(wl, range);
        let p = profile();
        const N: usize = 640;
        let mut grid = WorldWaterGrid {
            width: N as u32,
            height: N as u32,
            classes: vec![WaterClass::Dry; N * N],
            stamp: 0,
        };
        let mut m = ChunkCellMatrix::new(UVec2::new(N as u32, 1));
        for z in [0_i32, 200, 340, 400, 639] {
            for x in 0..N as i32 {
                let river = (x - p.river_x).unsigned_abs() <= RIVER_HALF_WIDTH;
                let m_above = if river { 0.0 } else { p.above_channel_m(x, z) };
                let i = m.idx(x as u32, 0);
                m.elevation[i] = ((ValleyProfile::channel_bed_m(bed0, z) + m_above) / range).clamp(0.02, 0.98);
                grid.classes[(z as usize) * N + x as usize] =
                    if river { WaterClass::River } else { WaterClass::Dry };
            }
            stamp_water_class(&mut m, IVec2::new(0, z), wl, Some(&grid));
            for x in 0..N as i32 {
                let river = (x - p.river_x).unsigned_abs() <= RIVER_HALF_WIDTH;
                let got = m.water[m.idx(x as u32, 0)];
                assert_eq!(
                    got,
                    if river { WaterClass::River } else { WaterClass::Dry },
                    "({x},{z}) stamped {got:?}"
                );
            }
        }
    }

    #[test]
    fn abutments_close_the_narrows_above_crest() {
        let p = profile();
        // Outside the dam span / river: abutment hills must clear crest + freeboard.
        for z in [319, 320] {
            for x in (0..=307).chain(333..640) {
                assert!(
                    p.above_channel_m(x, z) > CREST_M + 20.0,
                    "gap beside the dam at ({x},{z})"
                );
            }
        }
        // Inside the dam half-span but outside the river: soft bank / terrace only (below crest).
        // Abutment contribution starts at dx >= dam_half_span (the feet at 308 / 332).
        for x in 309..=331 {
            if (x - p.river_x).unsigned_abs() <= RIVER_HALF_WIDTH {
                assert_eq!(p.above_channel_m(x, 319), 0.0);
            } else {
                assert!(
                    p.above_channel_m(x, 319) < CREST_M,
                    "dam gap terrace at {x} should stay below crest"
                );
            }
        }
    }

    #[test]
    fn downstream_abutment_face_is_gravel_climbable() {
        // HQ downstream → west pad must stay within gravel max grade 12%.
        let p = profile();
        let hq = (280_i32, 280_i32);
        let pad = (304_i32, 320_i32);
        let steps = 48;
        let mut max_grade = 0.0_f32;
        let mut prev_h = p.above_channel_m(hq.0, hq.1);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let x = (hq.0 as f32 + (pad.0 - hq.0) as f32 * t).round() as i32;
            let z = (hq.1 as f32 + (pad.1 - hq.1) as f32 * t).round() as i32;
            let h = p.above_channel_m(x, z);
            let run = ((pad.0 - hq.0) as f32).hypot((pad.1 - hq.1) as f32) / steps as f32
                * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
            max_grade = max_grade.max((h - prev_h).abs() / run.max(1.0));
            prev_h = h;
        }
        assert!(
            max_grade <= 0.12 + 1e-3,
            "HQ→dam pad grade {max_grade:.3} exceeds gravel 12%"
        );
    }

    #[test]
    fn valley_is_bounded_by_walls_and_head() {
        let p = profile();
        // WALL_START=100 with ±16 wander — sample well past the wander band.
        assert!(p.above_channel_m(320 + 130, 360) > CREST_M + 20.0, "east wall");
        assert!(p.above_channel_m(320 - 130, 360) > CREST_M + 20.0, "west wall");
        assert!(
            p.above_channel_m(280, 320 + HEAD_START_ROWS + HEAD_RISE_ROWS) > CREST_M + 20.0,
            "valley head"
        );
        assert_eq!(p.above_channel_m(320, 360), 0.0, "channel stays the bed");
    }

    #[test]
    fn channel_fall_is_the_slope_the_static_river_depth_needs() {
        // ~128 ROI rows fall only a few metres: the 3.5 m static river is equilibrium on it.
        let drop = ValleyProfile::channel_bed_m(231.0, 448) - ValleyProfile::channel_bed_m(231.0, 192);
        assert!(drop > 0.0 && drop < 8.0, "drop {drop}");
    }

    /// The production DamFlood dam reads its river as flowing -z (reservoir north), from the
    /// authored valley itself: the long downstream abutment fade must not flip it.
    #[test]
    fn dam_flood_dam_reads_its_river_flowing_south() {
        let p = profile();
        let bed0 = 300.0_f32;
        let ground = |t: IVec2| {
            let above = if (t.x - p.river_x).unsigned_abs() <= RIVER_HALF_WIDTH { 0.0 } else { p.above_channel_m(t.x, t.y) };
            Some(ValleyProfile::channel_bed_m(bed0, t.y) + above)
        };
        // The 2-row footprint centred on the narrows (dam_z = 319.5 -> rows 319, 320).
        let dam: Vec<IVec2> = (319..=320)
            .flat_map(|z| (p.river_x - p.dam_half_span..=p.river_x + p.dam_half_span).map(move |x| IVec2::new(x, z)))
            .collect();
        assert_eq!(crate::terrain::valley_axis::downstream_across(&dam, ground), IVec2::NEG_Y);
    }
}
