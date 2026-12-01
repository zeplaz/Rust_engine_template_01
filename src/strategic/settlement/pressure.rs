//! District development pressure (ECON-OG-1-B).

use bevy::prelude::*;

use crate::infrastructure::utility::{plant_reaches_consumer, UtilityGraph};
use crate::strategic::{ChunkStrategicOverlay, MAX_STRATEGIC_FACTION_SLOTS};

use super::district::{
    DevelopmentPressure, DevelopmentPressureBook, DistrictBook, DistrictMetrics,
    DistrictMetricsBook, DistrictRecord,
};
use super::town::TownBook;

/// Roll live district access metrics from strategic overlays (+ utility graph fallback).
/// Covers every town/district — not only `default_town`.
pub fn rollup_district_metrics_system(
    town_book: Res<TownBook>,
    district_book: Res<DistrictBook>,
    overlays: Query<&ChunkStrategicOverlay>,
    utility: Option<Res<UtilityGraph>>,
    mut metrics: ResMut<DistrictMetricsBook>,
) {
    let plant_ok = utility
        .as_ref()
        .map(|g| plant_reaches_consumer(g, &std::collections::HashSet::new()))
        .unwrap_or(true);
    let plant_service = if plant_ok { 1.0 } else { 0.15 };

    metrics.by_district.clear();
    for district in district_book.districts.values() {
        let Some(town) = town_book.towns.get(&district.town_id) else {
            continue;
        };
        let area = (district.tile_rect.width().max(1) * district.tile_rect.height().max(1)) as f32;
        let pop_norm = (town.population as f32 / area).clamp(0.0, 1.0);
        let jobs_norm = (town.jobs as f32 / town.population.max(1) as f32).clamp(0.0, 1.0);
        let housing_norm = (town.housing as f32 / town.population.max(1) as f32).clamp(0.0, 1.0);
        let access = sample_district_overlay_access(&overlays, district, town.faction);
        let utility_service = if access.samples > 0 {
            (access.power * 0.7 + plant_service * 0.3).clamp(0.0, 1.0)
        } else {
            plant_service
        };
        metrics.by_district.insert(
            district.id.clone(),
            DistrictMetrics {
                population_density: pop_norm,
                employment_density: jobs_norm,
                employment_demand: (jobs_norm - 0.5).clamp(0.0, 1.0),
                housing_deficit: (1.0 - housing_norm).clamp(0.0, 1.0),
                transport_access: access.transport,
                freight_access: access.freight,
                utility_service,
                desirability: access.desirability,
                pollution: access.pollution,
                services: utility_service,
                ..Default::default()
            },
        );
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct OverlayAccessSample {
    transport: f32,
    freight: f32,
    power: f32,
    desirability: f32,
    pollution: f32,
    samples: u32,
}

fn sample_district_overlay_access(
    overlays: &Query<&ChunkStrategicOverlay>,
    district: &DistrictRecord,
    faction: u8,
) -> OverlayAccessSample {
    let slot = faction as usize;
    if slot >= MAX_STRATEGIC_FACTION_SLOTS {
        return OverlayAccessSample::default();
    }
    let probes = district_probe_tiles(district);
    let mut transport = 0.0_f32;
    let mut freight = 0.0_f32;
    let mut power = 0.0_f32;
    let mut desirability = 0.0_f32;
    let mut pollution = 0.0_f32;
    let mut samples = 0u32;
    for tile in probes {
        let Some(cell) = read_overlay_at(overlays, tile, slot) else {
            continue;
        };
        transport += cell.0;
        freight += cell.1;
        power += cell.2;
        desirability += cell.3;
        pollution += cell.4;
        samples = samples.saturating_add(1);
    }
    if samples == 0 {
        return OverlayAccessSample::default();
    }
    let n = samples as f32;
    OverlayAccessSample {
        transport: (transport / n).clamp(0.0, 1.0),
        freight: (freight / n).clamp(0.0, 1.0),
        power: (power / n).clamp(0.0, 1.0),
        desirability: (desirability / n).clamp(0.0, 1.0),
        pollution: (pollution / n).clamp(0.0, 1.0),
        samples,
    }
}

fn district_probe_tiles(district: &DistrictRecord) -> [IVec2; 5] {
    let r = district.tile_rect;
    let cx = (r.min.x + r.max.x.saturating_sub(1)) / 2;
    let cy = (r.min.y + r.max.y.saturating_sub(1)) / 2;
    let max_x = r.max.x.saturating_sub(1).max(r.min.x);
    let max_y = r.max.y.saturating_sub(1).max(r.min.y);
    [
        IVec2::new(cx, cy),
        IVec2::new(r.min.x, r.min.y),
        IVec2::new(max_x, r.min.y),
        IVec2::new(r.min.x, max_y),
        IVec2::new(max_x, max_y),
    ]
}

fn read_overlay_at(
    overlays: &Query<&ChunkStrategicOverlay>,
    tile: IVec2,
    slot: usize,
) -> Option<(f32, f32, f32, f32, f32)> {
    for overlay in overlays {
        let Some(index) = overlay_cell_index(overlay, tile) else {
            continue;
        };
        let logistics = overlay
            .logistics_strength
            .get(index)
            .map(|row| row[slot])
            .unwrap_or(0.0);
        let flow = overlay
            .logistics_flow
            .get(index)
            .copied()
            .unwrap_or(0.0)
            .max(
                overlay
                    .logistics_throughput
                    .get(index)
                    .copied()
                    .unwrap_or(0.0),
            );
        let power = overlay.power_flow.get(index).copied().unwrap_or(0.0);
        let stability = overlay
            .civilian_stability
            .get(index)
            .copied()
            .unwrap_or(0.5);
        let fire = overlay.fire_risk.get(index).copied().unwrap_or(0.0);
        let transport = logistics.max(flow).clamp(0.0, 1.0);
        let freight = flow.max(logistics * 0.85).clamp(0.0, 1.0);
        return Some((
            transport,
            freight,
            power.clamp(0.0, 1.0),
            stability.clamp(0.0, 1.0),
            fire.clamp(0.0, 1.0),
        ));
    }
    None
}

fn overlay_cell_index(overlay: &ChunkStrategicOverlay, tile: IVec2) -> Option<usize> {
    let sx = overlay.size.x as i32;
    let sy = overlay.size.y as i32;
    if sx <= 0 || sy <= 0 {
        return None;
    }
    let origin_x = overlay.chunk_coord.x.saturating_mul(sx);
    let origin_y = overlay.chunk_coord.y.saturating_mul(sy);
    let lx = tile.x.checked_sub(origin_x)?;
    let ly = tile.y.checked_sub(origin_y)?;
    if lx < 0 || ly < 0 || lx >= sx || ly >= sy {
        return None;
    }
    let index = (ly as usize)
        .saturating_mul(sx as usize)
        .saturating_add(lx as usize);
    if index >= overlay.len_cells() {
        None
    } else {
        Some(index)
    }
}

pub fn compute_district_pressure_system(
    metrics: Res<DistrictMetricsBook>,
    mut pressure: ResMut<DevelopmentPressureBook>,
) {
    pressure.by_district.clear();
    for (district_id, m) in &metrics.by_district {
        pressure.by_district.insert(
            district_id.clone(),
            DevelopmentPressure {
                residential: (m.housing_deficit * 0.7 + m.desirability * 0.3).clamp(0.0, 1.0),
                commercial: (m.employment_demand * 0.6 + m.transport_access * 0.4).clamp(0.0, 1.0),
                industrial: (m.freight_access * 0.5 + m.employment_demand * 0.5).clamp(0.0, 1.0),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::settlement::ids::{DistrictId, TownId};
    use crate::strategic::settlement::town::{TownAccessPolicy, TownRecord};
    use crate::strategic::settlement::zoning::ZoningClass;
    use bevy::math::UVec2;

    #[test]
    fn rollup_samples_overlay_transport_not_hardcoded() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let town_id = TownId("t".into());
        let district_id = DistrictId("d".into());
        let mut towns = TownBook::default();
        towns.default_town = Some(town_id.clone());
        towns.towns.insert(
            town_id.clone(),
            TownRecord {
                id: town_id.clone(),
                name: "T".into(),
                region_name: "R".into(),
                center_tile: IVec2::new(2, 2),
                population: 100,
                jobs: 40,
                housing: 50,
                faction: 0,
                access: TownAccessPolicy::FreeLabor,
                required_clearance: 0,
            },
        );
        let mut districts = DistrictBook::default();
        districts.districts.insert(
            district_id.clone(),
            DistrictRecord {
                id: district_id.clone(),
                town_id,
                name: "D".into(),
                tile_rect: IRect::from_corners(IVec2::new(0, 0), IVec2::new(4, 4)),
                zoning_default: ZoningClass::MixedUse,
                ring: Vec::new(),
                style_rules: Default::default(),
                site_ids: Vec::new(),
            },
        );
        let mut overlay = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::new(8, 8));
        for i in 0..overlay.len_cells() {
            overlay.logistics_strength[i][0] = 0.42;
            overlay.logistics_flow[i] = 0.55;
            overlay.power_flow[i] = 0.31;
            overlay.civilian_stability[i] = 0.7;
            overlay.fire_risk[i] = 0.1;
        }
        app.world_mut().spawn(overlay);
        app.insert_resource(towns);
        app.insert_resource(districts);
        app.init_resource::<DistrictMetricsBook>();
        app.add_systems(Update, rollup_district_metrics_system);
        app.update();
        let metrics = app.world().resource::<DistrictMetricsBook>();
        let m = metrics.by_district.get(&district_id).expect("metrics");
        assert!((m.transport_access - 0.55).abs() < 0.02, "got {}", m.transport_access);
        assert!((m.freight_access - 0.55).abs() < 0.02);
        assert!((m.utility_service - 0.31_f32.max(0.15)).abs() < 0.35);
        assert!(m.transport_access < 0.89, "must not keep hard-coded 0.9");
    }
}
