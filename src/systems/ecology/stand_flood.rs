//! DF-5 â€” flood drown clock from the live water field into [`ChunkCellStand`] (WM-4: the field
//! only, through [`WaterTileProbe`]; no static-depth fallback).

use bevy::prelude::*;

use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::{SlowDomainElapsedSecs, WaterTileProbe, WET_DEPTH_M};
use crate::terrain::generation::chunk::Chunk;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;

use super::cell_stand::ChunkCellStand;

/// Sim seconds between flood scans of the stands.
const FLOOD_SCAN_PERIOD_S: f32 = 1.0;

/// Sole writer of flood submergence clocks on stands (ecology domain).
pub fn stand_flood_from_water_system(
    water: WaterTileProbe,
    sim_time: Res<SimTimeMicros>,
    slow_elapsed: Option<Res<SlowDomainElapsedSecs>>,
    mut q: Query<(
        &Chunk,
        &ChunkCellMatrix,
        &mut ChunkCellStand,
        Option<&mut super::fuel_moisture::ChunkCellFuelMoisture>,
    )>,
    mut scratch: Local<(Vec<f32>, Vec<usize>)>,
    mut last_scan_s: Local<Option<f32>>,
    mut round: Local<crate::systems::map_round::MapRound<IVec2>>,
) {
    let _perf = crate::render::PerfScope::new("upd_eco_stand_flood_from_water_system");
    // No live field yet (world still loading): nothing is submerged.
    if !water.seeded() {
        return;
    }
    // DF-1 D4: time-skip adds ecology seconds so drown/dead clocks can finish in a benchmark.
    let now = ((sim_time.0 as f64 / 1_000_000.0)
        + slow_elapsed.map(|s| s.0).unwrap_or(0.0)) as f32;
    // Drown clocks run in days and a flood front takes tens of seconds to cross a forest: one
    // look per sim second is enough, and a big map's look is spread over frames.
    if round.at_start() {
        if last_scan_s.is_some_and(|l| now >= l && now - l < FLOOD_SCAN_PERIOD_S) {
            return;
        }
        *last_scan_s = Some(now);
    }
    let cells = q.iter().next().map_or(1, |(_, _, stand, _)| stand.kind.len());
    let turn = round.turn(0.0, q.iter().len(), cells);
    for (chunk, matrix, mut stand, fuel_m) in q.iter_mut().skip(turn.start).take(turn.len()) {
        round.elapsed(chunk.coord, 0.0);
        let sx = matrix.size.x as i32;
        let sy = matrix.size.y as i32;
        if sx <= 0 || sy <= 0 {
            continue;
        }
        let n = (sx * sy) as usize;
        if stand.kind.len() != n {
            continue;
        }
        let (depth, swept) = &mut *scratch;
        depth.clear();
        depth.resize(n, 0.0);
        swept.clear();
        for y in 0..sy {
            for x in 0..sx {
                let tile = IVec2::new(chunk.coord.x * sx + x, chunk.coord.y * sy + y);
                let i = (y * sx + x) as usize;
                let d = water.depth_m(tile);
                if d < WET_DEPTH_M {
                    continue;
                }
                depth[i] = d;
                if stand.swept_by_flow(i, d, water.flow(tile).length()) {
                    swept.push(i);
                }
            }
        }
        // Flow strong enough to uproot: the stand is carried off, the ground left bare.
        if !swept.is_empty() {
            for &i in swept.iter() {
                stand.clear_cell(i);
            }
        }
        let wet: &[f32] = depth;
        // Read-only checks first: most chunks are dry and unflooded every frame, and the write
        // path cloned the flood flags and rewrote both components for every chunk each frame.
        let fuel_floor_due = fuel_m.as_deref().is_some_and(|f| {
            (0..n).any(|i| {
                stand.flood_dead.get(i).copied().unwrap_or(false)
                    && stand.submerged_since.get(i).copied().unwrap_or(-1.0) < 0.0
                    && f.fine_01.get(i).copied().unwrap_or(0.0) < 0.98
            })
        }) || fuel_m.as_deref().is_some_and(|f| f.fine_01.len() != n);
        if !stand.flood_submergence_would_change(wet, now) && !fuel_floor_due {
            continue;
        }
        let was_dead = stand.flood_dead.clone();
        stand.apply_flood_submergence(wet, now);
        // DF-9 recession: newly Dead (dry after tolerance) saturates fine fuel moisture.
        if let Some(mut fuel) = fuel_m {
            fuel.resize_to(n, 0.5);
            for i in 0..n {
                if stand.flood_dead.get(i).copied().unwrap_or(false)
                    && !was_dead.get(i).copied().unwrap_or(false)
                    && wet.get(i).copied().unwrap_or(1.0) <= 0.0
                {
                    fuel.fine_01[i] = 1.0;
                } else if stand.flood_dead.get(i).copied().unwrap_or(false)
                    && stand.submerged_since.get(i).copied().unwrap_or(-1.0) < 0.0
                {
                    fuel.fine_01[i] = fuel.fine_01[i].max(0.98);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::ecology::cell_stand::{StandKind, StandPhase, StandBurnConfig};

    /// WM-4: submergence comes from the live field alone. A static river stamp (here none at all)
    /// is not consulted; a cell under field water starts the drown clock, a dry one does not.
    #[test]
    fn stand_under_field_water_drowns_without_any_static_fallback() {
        use crate::systems::water::SurfaceWaterField;
        use bevy::math::UVec2;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 2, 1, vec![0.0; 2], 0.0);
        field.depth_m[0] = 1.0;
        let mut app = App::new();
        app.insert_resource(field)
            .init_resource::<SimTimeMicros>()
            .add_systems(Update, stand_flood_from_water_system);
        let mut stand = ChunkCellStand::new(2);
        for i in 0..2 {
            stand.kind[i] = StandKind::Grass;
            stand.full_cap[i] = 0.5;
            stand.fuel_cap[i] = 0.5;
        }
        let chunk = app
            .world_mut()
            .spawn((Chunk { coord: IVec2::ZERO }, ChunkCellMatrix::new(UVec2::new(2, 1)), stand))
            .id();
        app.update();
        let at = |app: &App| app.world().get::<ChunkCellStand>(chunk).unwrap().clone();
        assert!(at(&app).submerged_since[0] >= 0.0, "wet cell starts the clock");
        assert!(at(&app).submerged_since[1] < 0.0, "dry cell does not");
        // Past the tolerance the wet cell is dead (Drowned phase), the dry one lives.
        app.world_mut().resource_mut::<SimTimeMicros>().0 =
            ((ChunkCellStand::FLOOD_TOLERANCE_S + 1.0) * 1.0e6) as u64;
        app.update();
        let s = at(&app);
        assert!(s.flood_dead[0] && !s.flood_dead[1]);
    }

    #[test]
    fn flood_does_not_delete_stand_marks_drowned_after_tolerance() {
        let mut stand = ChunkCellStand::new(1);
        stand.kind[0] = StandKind::Grass;
        stand.full_cap[0] = 0.5;
        stand.fuel_cap[0] = 0.5;
        stand.apply_flood_submergence(&[1.0], 0.0);
        assert!(stand.submerged_since[0] >= 0.0);
        assert!(!stand.flood_dead[0]);
        stand.apply_flood_submergence(&[1.0], ChunkCellStand::FLOOD_TOLERANCE_S + 1.0);
        assert!(stand.flood_dead[0]);
        let cfg = StandBurnConfig::default();
        assert_eq!(
            stand.phase(0, ChunkCellStand::FLOOD_TOLERANCE_S + 1.0, &cfg, 0, 1, 0.4),
            StandPhase::Drowned
        );
        stand.apply_flood_submergence(&[0.0], ChunkCellStand::FLOOD_TOLERANCE_S + 2.0);
        assert_eq!(
            stand.phase(0, ChunkCellStand::FLOOD_TOLERANCE_S + 2.0, &cfg, 0, 1, 0.4),
            StandPhase::Dead
        );
        assert!(stand.fuel_cap[0] > 0.0 || stand.full_cap[0] > 0.0);
    }

    #[test]
    fn short_flood_does_not_drown() {
        let mut stand = ChunkCellStand::new(1);
        stand.kind[0] = StandKind::Grass;
        stand.full_cap[0] = 0.4;
        stand.fuel_cap[0] = 0.4;
        stand.apply_flood_submergence(&[1.0], 0.0);
        // Recede well before species tolerance.
        stand.apply_flood_submergence(&[0.0], 3600.0);
        assert!(!stand.flood_dead[0]);
        assert!(stand.submerged_since[0] < 0.0);
        let cfg = StandBurnConfig::default();
        assert_eq!(stand.phase(0, 3600.0, &cfg, 0, 1, 0.4), StandPhase::Live);
    }

    #[test]
    fn recession_after_tolerance_marks_dead_and_saturates_fine() {
        use crate::systems::ecology::fuel_moisture::ChunkCellFuelMoisture;
        let mut stand = ChunkCellStand::new(1);
        stand.kind[0] = StandKind::Grass;
        stand.full_cap[0] = 0.5;
        stand.fuel_cap[0] = 0.5;
        stand.apply_flood_submergence(&[1.0], 0.0);
        stand.apply_flood_submergence(&[1.0], ChunkCellStand::FLOOD_TOLERANCE_S + 1.0);
        assert!(stand.flood_dead[0]);
        let was_dead = stand.flood_dead.clone();
        stand.apply_flood_submergence(&[0.0], ChunkCellStand::FLOOD_TOLERANCE_S + 2.0);
        let cfg = StandBurnConfig::default();
        assert_eq!(
            stand.phase(0, ChunkCellStand::FLOOD_TOLERANCE_S + 2.0, &cfg, 0, 1, 0.4),
            StandPhase::Dead
        );
        let mut fuel = ChunkCellFuelMoisture::new(1, 0.2);
        fuel.fine_01[0] = 0.3;
        // Mirror recession saturate hook used by the system.
        if stand.flood_dead[0] && was_dead[0] && stand.submerged_since[0] < 0.0 {
            fuel.fine_01[0] = fuel.fine_01[0].max(0.98);
        }
        assert!(fuel.fine_01[0] >= 0.98);
    }

    fn one_stand(kind: StandKind) -> ChunkCellStand {
        let mut stand = ChunkCellStand::new(1);
        stand.kind[0] = kind;
        stand.full_cap[0] = 0.5;
        stand.fuel_cap[0] = 0.5;
        stand
    }

    /// A crown under water drowns within about a week; wet roots under a crown above water last
    /// weeks, longer for timber.
    #[test]
    fn deep_water_drowns_sooner_than_wet_roots() {
        const DAY: f32 = crate::systems::ecology::cell_stand::GAME_DAY_SECS;
        for (kind, deep, shallow, dies_deep, lives_shallow) in [
            (StandKind::Grass, 1.0, 0.2, 6.0, 10.0),
            (StandKind::Brush, 3.0, 1.0, 8.0, 10.0),
            (StandKind::Timber, 15.0, 2.0, 8.0, 20.0),
        ] {
            let mut a = one_stand(kind);
            a.apply_flood_submergence(&[deep], 0.0);
            a.apply_flood_submergence(&[deep], dies_deep * DAY);
            assert!(a.flood_dead[0], "{kind:?} under {deep} m dead after {dies_deep} days");
            let mut b = one_stand(kind);
            b.apply_flood_submergence(&[shallow], 0.0);
            b.apply_flood_submergence(&[shallow], lives_shallow * DAY);
            assert!(!b.flood_dead[0], "{kind:?} in {shallow} m still alive after {lives_shallow} days");
        }
        // Hours of a reservoir do not kill anything: drowning is a matter of days.
        let mut c = one_stand(StandKind::Timber);
        c.apply_flood_submergence(&[15.0], 0.0);
        c.apply_flood_submergence(&[15.0], 8.0 * 3600.0);
        assert!(!c.flood_dead[0]);
    }

    /// Momentum flux `hÂ·vÂ²` decides uprooting: a dam-break front carries off brush and timber,
    /// floodplain overflow and a deep still reservoir do not, and grass only bends.
    #[test]
    fn fast_deep_flow_sweeps_woody_stands_not_slow_or_still_water() {
        let timber = one_stand(StandKind::Timber);
        let brush = one_stand(StandKind::Brush);
        let grass = one_stand(StandKind::Grass);
        assert!(timber.swept_by_flow(0, 5.0, 5.0), "dam-break front");
        assert!(brush.swept_by_flow(0, 1.5, 2.0));
        assert!(!timber.swept_by_flow(0, 1.0, 1.0), "overbank flow");
        assert!(!timber.swept_by_flow(0, 15.0, 0.1), "still reservoir");
        assert!(!timber.swept_by_flow(0, 0.3, 8.0), "thin fast film");
        assert!(!grass.swept_by_flow(0, 5.0, 5.0), "grass bends, recovers");
    }

    /// The system clears a stand under a fast deep flow and leaves one under still water standing.
    #[test]
    fn system_clears_swept_stand_and_keeps_still_water_stand() {
        use crate::systems::water::SurfaceWaterField;
        use bevy::math::UVec2;
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 2, 1, vec![0.0; 2], 0.0);
        field.depth_m[0] = 5.0;
        field.depth_m[1] = 5.0;
        // 5 m/s across a 16 m face of cell 0; cell 1 still.
        field.qx_m3s[0] = 5.0 * 5.0 * field.dx_m;
        let mut app = App::new();
        app.insert_resource(field)
            .init_resource::<SimTimeMicros>()
            .add_systems(Update, stand_flood_from_water_system);
        let mut stand = ChunkCellStand::new(2);
        for i in 0..2 {
            stand.kind[i] = StandKind::Timber;
            stand.full_cap[i] = 0.8;
            stand.fuel_cap[i] = 0.8;
        }
        let chunk = app
            .world_mut()
            .spawn((Chunk { coord: IVec2::ZERO }, ChunkCellMatrix::new(UVec2::new(2, 1)), stand))
            .id();
        app.update();
        let s = app.world().get::<ChunkCellStand>(chunk).unwrap();
        assert!(s.is_cleared(0) && s.kind[0] == StandKind::Bare, "swept off");
        assert!(!s.is_cleared(1) && s.kind[1] == StandKind::Timber && s.submerged_since[1] >= 0.0);
    }
}
