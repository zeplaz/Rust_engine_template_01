//! Water sheet tests: shader text contracts, grid alignment and the corner-height rule
//! ([`corner_surface`], the CPU mirror of `corner_y` in `water_field_3d.wesl`).

use super::*;

fn shader(p: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(root.join(p)).expect(p).replace("\r\n", "\n")
}

fn block(src: &str, start: &str, end: &str) -> String {
    let a = src.find(start).expect(start);
    let b = src.find(end).expect(end);
    src[a..b].to_string()
}

/// One water look: flat and voxel water shaders carry the identical colour/alpha block.
#[test]
fn water_look_ramps_match() {
    let flat = shader("assets/shaders/water/water_field.wgsl");
    let voxel = shader("assets/shaders/water/water_field_3d.wesl");
    assert_eq!(
        block(&flat, "const WATER_DEEP", "const WATER_ALPHA_MAX"),
        block(&voxel, "const WATER_DEEP", "const WATER_ALPHA_MAX")
    );
}

/// One flow look: both views advect the same ripple with the field's flow.
#[test]
fn water_flow_look_matches() {
    let flat = shader("assets/shaders/water/water_field.wgsl");
    let voxel = shader("assets/shaders/water/water_field_3d.wesl");
    let a = block(&flat, "// ONE flow look", "// END flow look");
    assert_eq!(a, block(&voxel, "// ONE flow look", "// END flow look"));
    // The ripple moves with the local flow, never along a fixed world direction.
    assert!(a.contains("p - travel * ph0"), "flow-advected sample");
    // So do the drawn waves and highlights: across a river's current they looked wrong.
    assert!(a.contains("let downstream = flow / max(current, 1e-4)"), "layers follow the current");
    for src in [&flat, &voxel] {
        assert!(src.contains("_xy, flow, "), "the layers get the local flow");
        assert!(!src.contains("vec2<f32>(0.31, 0.47)"), "fixed-direction scroll is gone");
        assert!(src.contains("flow_ripple(") && src.contains("water_tint("));
    }
}

#[test]
fn water_field_3d_wesl_lifts_corners_and_is_lit() {
    let src = shader("assets/shaders/water/water_field_3d.wesl");
    assert!(src.contains("@vertex"));
    assert!(src.contains("fn fragment"));
    assert!(src.contains("fn corner_y"));
    assert!(src.contains("fn texel_y"));
    assert!(src.contains("max(bed.x + d * d * hs, bed.y + FILM_FRAC * hs) + material.lift"), "true level, film over column");
    let film = src.split("const FILM_FRAC: f32 = ").nth(1).and_then(|r| r.split(';').next()).expect("FILM_FRAC");
    assert!((film.trim().parse::<f32>().unwrap() - FILM_FRAC).abs() < 1e-7, "FILM_FRAC drifted from WATER_FILM_M / DEPTH_SCALE_M");
    assert!(src.contains("textureLoad(field_tex, vec2<i32>(texel_f), 0).r < WET_R"), "nearest-texel wet mask");
    assert!(src.contains("apply_pbr_lighting"), "water takes the scene light like the ground");
    assert!(src.contains(&format!("const WET_R: f32 = {WET_R};")));
    assert!(src.contains(&format!("const DRY_TUCK: f32 = {DRY_TUCK:.1};")));
}

fn gpu_book(ox: i32, oz: i32, w: u32, h: u32, step: u32) -> SurfaceWaterGpuField {
    let mut g = SurfaceWaterGpuField::default();
    (g.origin_x, g.origin_z, g.width, g.height, g.step, g.wired) = (ox, oz, w, h, step, true);
    g
}

/// Texel `(tx, tz)` is the quad over its own tiles: its corners sit on tile corners, and the UV
/// the vertex shader reads maps the texel's centre onto the tile centre (the old grid put texel
/// centres on tile corners, half a tile off the voxel columns).
#[test]
fn water_grid_quads_sit_on_their_tiles() {
    let gpu = gpu_book(10, 20, 8, 6, 1);
    let mesh = build_static_water_grid(&gpu);
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("positions");
    };
    let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
        panic!("uvs");
    };
    assert_eq!(pos.len(), 9 * 7, "one vertex per texel corner");
    assert_eq!(mesh.indices().map(|i| i.len()), Some(8 * 6 * 6), "one quad per texel");
    assert_eq!(pos[0], [10.0, 0.0, -20.0]);
    assert_eq!(uv[0], [0.0, 0.0]);
    assert_eq!(*pos.last().unwrap(), [18.0, 0.0, -26.0]);
    assert_eq!(*uv.last().unwrap(), [1.0, 1.0]);
    // Every vertex: uv * size is an integer corner, and world = origin + corner.
    for (p, t) in pos.iter().zip(uv) {
        let (cx, cz) = (t[0] * 8.0, t[1] * 6.0);
        assert!((cx - cx.round()).abs() < 1e-5 && (cz - cz.round()).abs() < 1e-5);
        assert!((p[0] - (10.0 + cx)).abs() < 1e-5 && (-p[2] - (20.0 + cz)).abs() < 1e-5);
    }
    // The fragment's texel for a point in tile (13, 24) is texel (3, 4).
    let (wx, wy) = (13.5_f32, 24.5_f32);
    let tex = (((wx - 10.0) / 8.0 * 8.0).floor(), ((wy - 20.0) / 6.0 * 6.0).floor());
    assert_eq!(tex, (3.0, 4.0));
    // A subsampled field (2 tiles per texel) spans its whole ROI.
    let coarse = build_static_water_grid(&gpu_book(0, 0, 4, 4, 2));
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(cp)) = coarse.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("positions");
    };
    assert_eq!(*cp.last().unwrap(), [8.0, 0.0, -8.0]);
}

const HS: f32 = DEPTH_SCALE_M / 16.0;
/// Voxel terrace step (display units) — `field::HEIGHT_STEP`.
const TERRACE: f32 = 0.5;

fn wet(depth_m: f32, bed: f32) -> SheetTexel {
    wet_on(depth_m, bed, bed)
}

/// Water `depth_m` over exact ground `exact`, drawn on voxel column top `column`.
fn wet_on(depth_m: f32, exact: f32, column: f32) -> SheetTexel {
    SheetTexel { depth01: (depth_m / DEPTH_SCALE_M).sqrt(), bed: column, exact }
}

fn dry(bed: f32) -> SheetTexel {
    SheetTexel { depth01: 0.0, bed, exact: bed }
}

/// Every corner of a grid of texels, the way the vertex shader lifts them.
fn corners(grid: &[Vec<SheetTexel>]) -> Vec<Vec<f32>> {
    let (h, w) = (grid.len() as i32, grid[0].len() as i32);
    (0..=h)
        .map(|cz| {
            (0..=w)
                .map(|cx| {
                    let around: Vec<SheetTexel> = [(-1, -1), (0, -1), (-1, 0), (0, 0)]
                        .iter()
                        .map(|(dx, dz)| (cx + dx, cz + dz))
                        .filter(|(x, z)| *x >= 0 && *z >= 0 && *x < w && *z < h)
                        .map(|(x, z)| grid[z as usize][x as usize])
                        .collect();
                    corner_surface(&around, HS)
                })
                .collect()
        })
        .collect()
}

/// A shallow reservoir over 8 m voxel terraces: every wet texel's quad stays above its own
/// column on all four corners (the bilinear sheet dipped under every higher terrace — brown holes
/// in the lake), and the lake draws flat at its true stage (it used to step with the terraces).
#[test]
fn shallow_water_over_terraces_never_dips_under_its_columns() {
    let stage_m = 100.0_f32;
    let upm = 1.0 / 16.0;
    let (w, h) = (12usize, 9usize);
    let mut grid = vec![vec![dry(0.0); w]; h];
    for (z, row) in grid.iter_mut().enumerate() {
        for (x, t) in row.iter_mut().enumerate() {
            // True bed 84..99.5 m under a 100 m stage; columns are its 8 m terraces (three levels).
            let true_bed_m = 84.0 + ((x * 7 + z * 3) % 32) as f32 * 0.5;
            let column = ((true_bed_m * upm) / TERRACE).round() * TERRACE;
            *t = wet_on(stage_m - true_bed_m, true_bed_m * upm, column);
        }
    }
    let c = corners(&grid);
    for z in 0..h {
        for x in 0..w {
            let t = grid[z][x];
            let own = texel_surface(t, HS).expect("wet");
            for (cx, cz) in [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)] {
                assert!(c[cz][cx] >= own - 1e-5, "corner under its texel's surface at ({x},{z})");
                assert!(c[cz][cx] > t.bed + LIFT * 0.5, "column pokes through the sheet at ({x},{z})");
                // 8-bit depth code at ~16 m deep: about 0.13 m of rounding (well under a metre).
                assert!((c[cz][cx] - LIFT - stage_m * upm).abs() <= 1.0 * upm, "lake not at its stage: {}", c[cz][cx]);
            }
        }
    }
}

/// A dam row between a full reservoir and the river below it: the reservoir stays flat right up
/// to the dam and the river below is not ramped up toward the reservoir (dry vertices used to
/// borrow the highest water within 3 texels — a sheet sloping over the dam's downstream face).
#[test]
fn dry_dam_row_splits_reservoir_and_river_sheets() {
    let reservoir = 3.0_f32; // display units
    let river_bed = 1.0_f32;
    let w = 5;
    let mut grid = Vec::new();
    for _ in 0..3 {
        grid.push((0..w).map(|_| wet(30.0, reservoir - 30.0 / 16.0)).collect::<Vec<_>>());
    }
    grid.push((0..w).map(|_| dry(reservoir + 0.5)).collect()); // dam crest (dry)
    for _ in 0..3 {
        grid.push((0..w).map(|_| wet(1.0, river_bed)).collect());
    }
    let c = corners(&grid);
    let lake = texel_surface(grid[0][0], HS).unwrap();
    let river = texel_surface(grid[6][0], HS).unwrap();
    // Reservoir corners, including the ones on the dam's upstream edge (row 3), sit at the lake.
    for row in &c[0..=3] {
        assert!(row.iter().all(|y| (y - lake).abs() < 1e-5), "lake not flat: {row:?}");
    }
    // River corners, including the dam's downstream edge (row 4), sit at the river.
    for row in &c[4..=7] {
        assert!(row.iter().all(|y| (y - river).abs() < 1e-5), "river pulled toward the lake: {row:?}");
    }
}

/// A corner with no wet texel tucks under the ground; a single wet texel is never pulled down by
/// dry neighbours.
#[test]
fn dry_corners_tuck_and_wet_corners_ignore_dry_beds() {
    assert!((corner_surface(&[dry(2.0), dry(1.5)], HS) - (1.5 - DRY_TUCK)).abs() < 1e-6);
    let pond = wet(2.0, 1.0);
    let y = corner_surface(&[pond, dry(5.0), dry(0.0), dry(3.0)], HS);
    assert!((y - texel_surface(pond, HS).unwrap()).abs() < 1e-6);
    assert!(texel_surface(SheetTexel { depth01: WET_R * 0.99, bed: 0.0, exact: 0.0 }, HS).is_none());
}

/// Shallow water on a column the terrace rounded up above the true water level rides a film over
/// that column (never hidden under it); where the column is lower it draws at the true level.
#[test]
fn shallow_water_rides_a_film_over_a_rounded_up_column() {
    let upm = 1.0 / 16.0;
    let exact = 99.0 * upm;
    let high_column = 104.0 * upm; // terrace rounded 99 m up to 104 m: 5 m over the 1 m water
    let film = texel_surface(wet_on(1.0, exact, high_column), HS).unwrap();
    assert!((film - (high_column + WATER_FILM_M * upm + LIFT)).abs() < 1e-5);
    let low_column = 96.0 * upm;
    let true_level = texel_surface(wet_on(1.0, exact, low_column), HS).unwrap();
    assert!((true_level - (100.0 * upm + LIFT)).abs() < 1e-3);
    // Same rule as the CPU field's `water[]` (what roads and fords clear).
    let cpu = crate::render::pixel_world::field::drawn_water_surface(low_column, exact, 1.0, upm);
    assert!((true_level - LIFT - cpu).abs() < 1e-3);
}

/// The CPU bound overlays clear covers the new sheet: a point draws only from its own texel and
/// its corners reach one texel.
#[test]
fn sheet_bound_matches_the_corner_rule() {
    let mut f = PixelWorldTerrainField::default();
    f.width = 64;
    f.height = 64;
    f.units_per_metre = 1.0 / 16.0;
    f.min_h = 0.0;
    f.max_h = 4.0;
    let b = WaterSheetBound::of(&f);
    assert_eq!((b.visible, b.reach), (1, 2));
    assert!(b.over >= LIFT);
}

/// Fast-forward does not strobe the water: the ripple clock follows the presentation clock up to
/// 3x wall speed, stops on pause and survives the presentation clock's wrap.
#[test]
fn water_anim_clock_caps_fast_forward_and_stops_on_pause() {
    let mut c = WaterAnimClock::default();
    c.advance(100.0, 1.0 / 30.0); // first sight: no jump
    assert_eq!(c.secs, 0.0);
    c.advance(100.0 + 20.0 / 30.0, 1.0 / 30.0); // 20x
    assert!((c.secs - WATER_ANIM_SPEED_CAP / 30.0).abs() < 1e-5, "capped: {}", c.secs);
    let before = c.secs;
    c.advance(100.0 + 20.0 / 30.0, 1.0 / 30.0); // paused
    assert_eq!(c.secs, before);
    c.advance(100.0 + 20.0 / 30.0 + 1.0 / 30.0, 1.0 / 30.0); // 1x passes through
    assert!((c.secs - before - 1.0 / 30.0).abs() < 1e-5);
    let before = c.secs;
    c.advance(0.01, 1.0 / 30.0); // presentation clock wrapped
    assert!(c.secs > before && c.secs - before <= 1.0 / 30.0 + 1e-5);
}

#[test]
fn water_anim_clock_rests_and_resumes_without_catching_up() {
    use crate::gui::ReducedMotionSettings;
    use crate::systems::sim_control::SimVisualTime;
    let mut app = bevy::prelude::App::new();
    let mut time = Time::<Real>::default();
    time.advance_by(std::time::Duration::from_secs(1));
    app.insert_resource(time)
        .init_resource::<WaterAnimClock>()
        .add_systems(bevy::prelude::Update, advance_water_anim_clock);
    for (secs, enabled, expected) in [
        (1.0, false, 0.0),
        (2.0, false, 1.0),
        (90.0, true, 1.0),
        (0.0, true, 1.0),
        (30.0, true, 1.0),
        (30.5, false, 1.5),
    ] {
        app.insert_resource(SimVisualTime { secs })
            .insert_resource(ReducedMotionSettings { enabled });
        app.update();
        assert_eq!(app.world().resource::<WaterAnimClock>().secs, expected);
    }
}

#[test]
fn sheet_and_minimap_share_the_wet_depth() {
    // The 8-bit sqrt code the sheet starts drawing at lands within a code of WET_DEPTH_M.
    let code = (WET_R * 255.0).ceil() / 255.0;
    let d = code * code * crate::systems::water::DEPTH_SCALE_M;
    let one_code = (2.0 * code / 255.0) * crate::systems::water::DEPTH_SCALE_M;
    assert!((d - crate::systems::water::WET_DEPTH_M).abs() <= one_code, "sheet wet at {d} m");
}
