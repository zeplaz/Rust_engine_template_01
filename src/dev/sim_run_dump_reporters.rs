//! CQ-68 per-domain dump reporters. Each writes one `SimRunDump` section.
//! The JSON writer in `sim_run_dump` only reads the section map + run state.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde_json::{json, Map, Value};

use crate::ai::faction::{
    AiOrder, FactionAiDecisionLog, FactionAiRoster, FactionHq, FactionStartConfig,
};
use crate::combat::{
    AirVehicleCatalog, DeploymentOutcomes, DronePackage, DroneRole, Formation, FormationMember,
    TheaterBook, UnitKind,
};
use crate::economy::logistics::orders::{
    LogisticsOrderSimRes, LogisticsOrdersSnapshotRes, OrderStatus,
};
use crate::economy::resource_flow::{
    FacilityFlowState, ResourceFlowNode, ResourceFlowSimStats,
};
use crate::engine::states::BaseState;
use crate::engine::EngineLaunchArgs;
use crate::gui::ViewId;
use crate::render::pixel_world::ShownLook;
use crate::render::extraction::RenderProjectionGraph;
use crate::render::extraction::sim_visual_extract::FIRE_VISUAL_ACTIVE_HEAT_EPS;
use crate::render::{FrameHitchLog, WorldFireParticleFrame};
use crate::strategic::{
    ChunkStrategicOverlay, ConstructionSite, FrontlineState, SiteConstructionPhase,
};
use crate::systems::ecology::{
    ChunkCellStand, CELL_BURNING, CELL_BURNT, CELL_GRASS, CELL_OLD, CELL_REGROWTH, CELL_SHRUB,
    CELL_WATER, CELL_YOUNG,
};
use crate::systems::fire::{ChunkFireOverlay, FireEcologyStats, FireEntityExposureStats};
use crate::systems::sim_control::SimTick;
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::{Chunk, ChunkCellMatrix, WaterClass};

use super::sim_run_dump::{
    push_history, SimDumpArm, SimRunDump, SimRunDumpState, SIM_RUN_DUMP_SCHEMA, TERRITORY_CONTROL_MIN,
};

fn count_water(matrices: &Query<&ChunkCellMatrix>) -> (u32, u32, u32, u32, u32) {
    let mut cells = 0u32;
    let mut open = 0u32;
    let mut river = 0u32;
    let mut standing = 0u32;
    let mut wetland = 0u32;
    for m in matrices {
        for w in &m.water {
            cells = cells.saturating_add(1);
            match *w {
                WaterClass::River => {
                    open = open.saturating_add(1);
                    river = river.saturating_add(1);
                }
                WaterClass::Lake | WaterClass::Ocean => {
                    open = open.saturating_add(1);
                    standing = standing.saturating_add(1);
                }
                WaterClass::Wetland => wetland = wetland.saturating_add(1),
                WaterClass::Dry => {}
            }
        }
    }
    (cells, open, river, standing, wetland)
}

fn count_veg(stands: &Query<&ChunkCellStand>) -> (u32, u32, u32, u32) {
    let mut live = 0u32;
    let mut burning = 0u32;
    let mut burnt = 0u32;
    let mut water = 0u32;
    for stand in stands {
        for c in stand.render.iter() {
            match *c {
                CELL_GRASS | CELL_SHRUB | CELL_YOUNG | CELL_OLD | CELL_REGROWTH => {
                    live = live.saturating_add(1);
                }
                CELL_BURNING => burning = burning.saturating_add(1),
                CELL_BURNT => burnt = burnt.saturating_add(1),
                CELL_WATER => water = water.saturating_add(1),
                _ => {}
            }
        }
    }
    (live, burning, burnt, water)
}

pub fn dump_construction_section(
    arm: Res<SimDumpArm>,
    sites: Query<(&ConstructionSite, Option<&crate::construction::DestructibleDamage>)>,
    hqs: Query<&FactionHq>,
    start: Option<Res<FactionStartConfig>>,
    collapse: Res<crate::construction::StructuralCollapseQueue>,
    cascade: Res<crate::construction::StructuralCascadeDump>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let mut by_phase: BTreeMap<String, u32> = BTreeMap::new();
    let mut operational = 0u32;
    let mut total = 0u32;
    let mut by_archetype: BTreeMap<String, u32> = BTreeMap::new();
    let mut by_stage: BTreeMap<String, u32> = BTreeMap::new();
    for (site, damage) in &sites {
        total += 1;
        *by_phase.entry(format!("{:?}", site.phase)).or_default() += 1;
        *by_archetype.entry(format!("{:?}", site.archetype)).or_default() += 1;
        if let Some(d) = damage {
            *by_stage.entry(format!("{:?}", d.stage)).or_default() += 1;
        }
        if site.phase == SiteConstructionPhase::Operational {
            operational += 1;
        }
    }
    let hq_slots: Vec<u8> = hqs.iter().map(|h| h.slot).collect();
    let configured = start.as_ref().map_or(0, |c| c.factions.len() as u32);
    dump.put_value(
        "construction",
        json!({
            "sites_total": total,
            "sites_operational": operational,
            "sites_by_phase": by_phase,
            "sites_by_archetype": by_archetype,
            "sites_by_damage_stage": by_stage,
            "hq_present": hq_slots.len(),
            "hq_configured": configured,
            "hq_slots": hq_slots,
            // VD-1: flood-proxy collapses through the demolish funnel; cascade-marked tiles.
            "structural_collapsed": collapse.collapsed,
            "cascade_tiles_marked": cascade.tiles_marked,
        }),
    );
}

/// Vegetation draw inputs: extract row density + stand codes (counts only, no verdicts).
pub fn dump_vegetation_section(
    arm: Res<SimDumpArm>,
    veg: Option<Res<crate::render::extraction::VegetationExtractFrame>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(veg) = veg else {
        dump.put_value("vegetation", json!({ "extract_present": false }));
        return;
    };
    let n = veg.rows.len();
    let dens: Vec<f32> = veg.rows.iter().map(|r| r.modifiers.mean_density).collect();
    let mean = if n == 0 { 0.0 } else { dens.iter().sum::<f32>() / n as f32 };
    let min = dens.iter().copied().fold(f32::INFINITY, f32::min);
    let max = dens.iter().copied().fold(0.0_f32, f32::max);
    let low = dens.iter().filter(|d| **d < 0.02).count();
    let with_cells = veg.rows.iter().filter(|r| r.cells.is_some()).count();
    let mut codes: BTreeMap<u8, u64> = BTreeMap::new();
    for r in &veg.rows {
        if let Some(c) = r.cells.as_deref() {
            for code in c {
                *codes.entry(*code).or_default() += 1;
            }
        }
    }
    dump.put_value(
        "vegetation",
        json!({
            "extract_present": true,
            "rows": n,
            "rows_with_cells": with_cells,
            "density_mean": mean,
            "density_min": if min.is_finite() { min } else { 0.0 },
            "density_max": max,
            "rows_density_lt_002": low,
            "cell_codes": codes.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<String, Value>>(),
        }),
    );
}

/// Ecology canopy chain per chunk (counts only): succession stage, canopy, target, cap.
pub fn dump_canopy_section(
    arm: Res<SimDumpArm>,
    chunks: Query<(
        &crate::systems::ecology::VegetationField,
        &crate::systems::ecology::CanopyDrivers,
        Option<&crate::systems::ecology::SuccessionState>,
    )>,
    matrices: Query<(&Chunk, &ChunkCellMatrix)>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    // Family + water class histogram inside the dam fixture floodplain box (120..=200)^2.
    let fams = crate::terrain::family::default_terrain_families();
    let mut fp_family: BTreeMap<String, u32> = BTreeMap::new();
    let mut fp_water: BTreeMap<String, u32> = BTreeMap::new();
    for (chunk, m) in &matrices {
        for y in 0..m.size.y {
            for x in 0..m.size.x {
                let wx = chunk.coord.x * m.size.x as i32 + x as i32;
                let wy = chunk.coord.y * m.size.y as i32 + y as i32;
                if !(120..=200).contains(&wx) || !(120..=200).contains(&wy) {
                    continue;
                }
                let i = m.idx(x, y);
                let name = m.family.get(i).and_then(|f| fams.def(*f)).map_or("?".to_string(), |d| d.name.clone());
                *fp_family.entry(name).or_default() += 1;
                *fp_water.entry(format!("{:?}", m.water.get(i).copied().unwrap_or_default())).or_default() += 1;
            }
        }
    }
    let mut cap_max = 0.0f32;
    let mut stages: BTreeMap<String, u32> = BTreeMap::new();
    let (mut n, mut canopy, mut cmax, mut target, mut cap, mut growth) = (0u32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut bands = [0u32; 4];
    for (veg, drv, succ) in &chunks {
        n += 1;
        canopy += veg.canopy_density;
        cmax = cmax.max(veg.canopy_density);
        target += drv.population_density.unwrap_or(-1.0);
        cap += drv.suitability_cap;
        cap_max = cap_max.max(drv.suitability_cap);
        growth += drv.growth_scale;
        let b = match veg.canopy_density {
            c if c < 0.2 => 0,
            c if c < 0.45 => 1,
            c if c < 0.75 => 2,
            _ => 3,
        };
        bands[b] += 1;
        if let Some(s) = succ {
            *stages.entry(format!("{:?}", s.stage)).or_default() += 1;
        }
    }
    let nf = n.max(1) as f32;
    dump.put_value(
        "canopy",
        json!({
            "chunks": n,
            "canopy_mean": canopy / nf,
            "canopy_max": cmax,
            "population_target_mean": target / nf,
            "suitability_cap_mean": cap / nf,
            "suitability_cap_max": cap_max,
            "floodplain_family": fp_family,
            "floodplain_water": fp_water,
            "growth_scale_mean": growth / nf,
            "canopy_bands_grass_shrub_young_old": bands,
            "succession_stages": stages,
        }),
    );
}

pub fn dump_economy_section(
    arm: Res<SimDumpArm>,
    plants: Query<(
        &ResourceFlowNode,
        &FacilityFlowState,
        Option<&crate::economy::facility_inputs::FacilityInputs>,
    )>,
    flow_stats: Option<Res<ResourceFlowSimStats>>,
    logistics: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let (mut operational, mut idle, mut starved) = (0u32, 0u32, 0u32);
    let (mut buf_units, mut buf_cap) = (0.0f64, 0.0f64);
    let mut rows: Vec<Value> = Vec::new();
    for (node, state, inputs) in &plants {
        let supply = inputs.map_or(1.0, |i| i.factor());
        rows.push(json!({
            "catalog_id": node.catalog_id,
            "produces": node.production.iter().map(|r| r.tag.clone()).collect::<Vec<_>>(),
            "starved": state.starved,
            "output_full": state.output_full,
            "output_scale": state.output_scale,
            "workforce": inputs.map(|i| i.workforce),
            "power": inputs.map(|i| i.power),
            "power_state": inputs.map(|i| format!("{:?}", i.power_state)),
            "grid_fed": inputs.map(|i| i.grid_fed),
        }));
        if state.starved {
            starved += 1;
        } else if state.output_full || supply <= 0.0 {
            idle += 1;
        } else {
            operational += 1;
        }
        for rate in &node.production {
            let have = match rate.resource {
                Some(rt) => node.inventory.get(&rt).copied().unwrap_or(0.0),
                None => node.buffer_by_tag.get(&rate.tag).copied().unwrap_or(0.0),
            };
            buf_units += f64::from(have);
            buf_cap += f64::from(node.output_buffer_cap);
        }
    }
    let produced: BTreeMap<String, f64> = flow_stats
        .as_ref()
        .map(|s| {
            s.produced_by_tag
                .iter()
                .map(|(k, v)| (k.clone(), f64::from(*v)))
                .collect()
        })
        .unwrap_or_default();
    let produced_total: f64 = produced.values().sum();
    let depot_stock_units: u64 = logistics.as_ref().map_or(0, |l| {
        l.0.sites
            .iter()
            .flat_map(|s| s.stock.iter())
            .map(|r| u64::from(r.on_hand))
            .sum()
    });
    dump.put_value(
        "economy",
        json!({
            "plants_total": operational + idle + starved,
            "plants_operational": operational,
            "plants_idle": idle,
            "plants_starved": starved,
            "produced_total": produced_total,
            "produced_by_tag": produced,
            "storage_units": buf_units,
            "storage_capacity": buf_cap,
            "storage_fill": if buf_cap > 0.0 { buf_units / buf_cap } else { 0.0 },
            "depot_stock_units": depot_stock_units,
            "plants": rows,
        }),
    );
}

/// Units delivered over the run. The order sim drops finished orders, so the live sum falls; this
/// adds each order's growth and never goes down.
#[derive(Debug, Default)]
pub struct DeliveredTotal {
    seen: BTreeMap<u32, u32>,
    units: u64,
}

impl DeliveredTotal {
    fn observe(&mut self, orders: impl Iterator<Item = (u32, u32)>) {
        for (id, delivered) in orders {
            let before = self.seen.insert(id, delivered).unwrap_or(0);
            self.units += u64::from(delivered.saturating_sub(before));
        }
    }
}

/// Tick of first observation of each change. Each reporter owns a separate local buffer.
#[derive(Default)]
pub struct DumpChanges {
    pub(super) rows: std::collections::VecDeque<Value>,
    last_tick: u64,
}

impl DumpChanges {
    pub(super) fn observe(&mut self, tick: u64, sample: Value) {
        if tick < self.last_tick {
            self.rows.clear();
        }
        self.last_tick = tick;
        if self.rows.back().is_some_and(|row| row["sample"] == sample) {
            return;
        }
        if self.rows.len() == 64 {
            self.rows.pop_front();
        }
        self.rows.push_back(json!({"tick": tick, "sample": sample}));
    }
}

pub fn dump_logistics_section(
    arm: Res<SimDumpArm>,
    logistics: Option<Res<LogisticsOrdersSnapshotRes>>,
    logistics_sim: Option<Res<LogisticsOrderSimRes>>,
    mut delivered_total: Local<DeliveredTotal>,
    mut fleet_changes: Local<DumpChanges>,
    mut dump: ResMut<SimRunDump>,
) {
    // Every frame, so an order is seen before it is pruned.
    if let Some(l) = logistics.as_ref() {
        delivered_total.observe(l.0.orders.iter().map(|o| (o.id.0, o.delivered)));
    }
    if !arm.due {
        return;
    }
    let Some(snap) = logistics.as_ref().map(|l| &l.0) else {
        dump.put_value("logistics", json!({ "available": false }));
        return;
    };
    // The flood owner publishes the set, not the specific depth, current or fallen deck.
    if let Some(s) = logistics_sim.as_ref() {
        let waits = &s.sim.vehicle_water_wait;
        fleet_changes.observe(arm.tick, json!({
            "water_wait_count": waits.len(),
            "water_wait_vehicle_ids": waits.iter().take(32).map(|id| id.0).collect::<Vec<_>>(),
            "flood_shelter_count": s.sim.flood_shelters.len(),
            "in_flood_shelter": s.sim.vehicles.values().filter(|v| v.in_shelter()).count(),
            "lost_to_fire_total": s.sim.vehicles_lost_to_fire,
            "lost_to_flood_total": s.sim.vehicles_lost_to_flood,
            "lost_to_blast_total": s.sim.vehicles_lost_to_blast,
            "wrecks": s.sim.wrecks.len(),
            "lanes_closed_by_work": s.sim.road_wrecks.narrows.iter().filter(|n| n.works_way.is_some()).count(),
            "wreck_places": s.sim.road_wrecks.narrows.iter().filter(|n| n.works_way.is_none()).map(|n| format!("{:?}", n.pass)).collect::<Vec<_>>(),
            "waiting_at_wrecks": s.sim.vehicles.values().filter(|v| v.road_trip.as_ref().is_some_and(|t| t.at_wreck)).count(),
        }));
    }
    let standing = snap.standing_lines().count();
    let one_off = snap.one_off_runs().count();
    let one_off_completed = snap
        .one_off_runs()
        .filter(|o| matches!(o.status, OrderStatus::Completed))
        .count();
    let trips_done: u64 = snap.orders.iter().map(|o| u64::from(o.trips_done)).sum();
    let delivered_units: u64 = snap.orders.iter().map(|o| u64::from(o.delivered)).sum();
    let draw_total = snap.demands.iter().filter(|d| d.draw_rate_per_min > 0).count();
    let unserved = snap
        .demands
        .iter()
        .filter(|d| d.draw_rate_per_min > 0 && d.served_by == 0)
        .count();
    let starving = snap
        .demands
        .iter()
        .filter(|d| d.starved_ticks > 0 || d.on_hand == 0 && d.draw_rate_per_min > 0)
        .count();
    let vehicles_busy = snap.fleets.iter().map(|f| u64::from(f.busy)).sum::<u64>();
    let vehicles_total = snap.fleets.iter().map(|f| u64::from(f.total)).sum::<u64>();
    let (fire_delayed, vehicles_lost, cargo_lost) = logistics_sim.as_ref().map_or((0, 0, 0), |s| {
        (
            s.sim.fire_delayed_trips,
            s.sim.vehicles_lost_to_fire,
            s.sim.cargo_lost_to_fire,
        )
    });
    dump.put_value(
        "logistics",
        json!({
            "available": true,
            "sites": snap.sites.len(),
            "orders_total": snap.orders.len(),
            "standing_lines": standing,
            "one_off_orders": one_off,
            "one_off_completed": one_off_completed,
            "deliveries_completed": trips_done,
            "delivered_units": delivered_units,
            "delivered_units_total": delivered_total.units,
            "draw_demands": draw_total,
            "unserved_draw_demands": unserved,
            "draw_demand_rows": snap
                .demands
                .iter()
                .filter(|d| d.draw_rate_per_min > 0)
                .map(|d| format!(
                    "owner {} {} site {} {} draw {}/min on_hand {} served_by {} health {:?} round_trip_ticks {} trucks_needed {}",
                    d.owner.0, d.consumer.label(), d.site.0, d.cargo, d.draw_rate_per_min, d.on_hand, d.served_by,
                    d.health,
                    d.round_trip_ticks.map_or(-1, i64::from),
                    d.trucks_needed.map_or(-1, i64::from)
                ))
                .collect::<Vec<_>>(),
            "starving_demands": starving,
            // Per-endpoint stock by cargo (on hand, units): depot inventory vs outbound demand.
            "site_stock": snap
                .sites
                .iter()
                .map(|s| json!({
                    "id": s.id.0, "name": s.name, "owner": s.owner.0, "role": s.role.label(),
                    "tile": s.tile,
                    "stock": s.stock.iter().map(|r| json!([r.cargo, r.on_hand])).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>(),
            // Why each line / run is (not) moving: the dispatcher's status label per order.
            "order_rows_owner_src_sink_cargo_priority_status_trips_vehicles_remaining": snap
                .orders
                .iter()
                .take(400)
                .map(|o| json!([
                    o.owner.0, o.source.0, o.sink.0, o.cargo, o.priority.label(), o.status_label,
                    o.trips_done, o.vehicles, o.remaining
                ]))
                .collect::<Vec<_>>(),
            // Where each vehicle is: owner, class mask, phase, order, cargo, load, from, to, fraction.
            "vehicle_rows_owner_mask_phase_order_cargo_load_from_to_frac": snap
                .vehicles
                .iter()
                .take(400)
                .map(|v| json!([
                    v.owner.0, v.class_mask.0, v.phase, v.order.map(|o| o.0), v.cargo, v.load,
                    v.from.0, v.to.0, v.fraction
                ]))
                .collect::<Vec<_>>(),
            "vehicles_total": vehicles_total,
            "vehicles_busy": vehicles_busy,
            "fleet_changes": logistics_sim.as_ref().map(|_| &fleet_changes.rows),
            "rejected_requests": snap.rejected.len(),
            "fire_delayed_trips": fire_delayed,
            "vehicles_lost_to_fire": vehicles_lost,
            "cargo_lost_to_fire": cargo_lost,
            "vehicles_lost_to_flood": logistics_sim.as_ref().map_or(0, |s| s.sim.vehicles_lost_to_flood),
            "cargo_lost_to_flood": logistics_sim.as_ref().map_or(0, |s| s.sim.cargo_lost_to_flood),
            "vehicle_flood_wear": logistics_sim.as_ref().map(|s| s.sim.vehicle_flood_wear.iter().map(|(id, w)| (id.0, *w)).collect::<Vec<_>>()),
        }),
    );
}

pub fn dump_ai_section(
    arm: Res<SimDumpArm>,
    ai_log: Option<Res<FactionAiDecisionLog>>,
    roster: Option<Res<FactionAiRoster>>,
    mut state: ResMut<SimRunDumpState>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    if let Some(log) = ai_log.as_ref() {
        for rec in &log.records {
            let t = state.ai.entry(rec.slot).or_default();
            if t.last_seen_tick.is_some_and(|seen| rec.sim_tick <= seen) {
                continue;
            }
            t.last_seen_tick = Some(rec.sim_tick);
            t.decisions += 1;
            t.last_goal = rec.goal.label().to_string();
            for (order, _) in &rec.orders {
                match order {
                    AiOrder::StandingLine { .. }
                    | AiOrder::SupplyRun { .. }
                    | AiOrder::SupplyLine { .. } => {
                        t.orders_logistics += 1;
                    }
                    AiOrder::Deploy { .. } | AiOrder::Reinforce { .. } | AiOrder::Attack { .. } => {
                        t.orders_deployment += 1;
                    }
                    AiOrder::Build { .. } | AiOrder::Develop { .. } | AiOrder::FoundDepot { .. } => {
                        t.orders_build += 1;
                    }
                }
            }
        }
    }
    let roster_slots: Vec<u8> = roster
        .as_ref()
        .map(|r| r.slots.iter().map(|(s, _)| *s).collect())
        .unwrap_or_default();
    let mut factions = Map::new();
    let mut slots: Vec<u8> = roster_slots.clone();
    for s in state.ai.keys() {
        if !slots.contains(s) {
            slots.push(*s);
        }
    }
    slots.sort_unstable();
    for slot in &slots {
        let t = state.ai.get(slot).cloned().unwrap_or_default();
        factions.insert(
            slot.to_string(),
            json!({
                "decisions": t.decisions,
                "orders_logistics": t.orders_logistics,
                "orders_deployment": t.orders_deployment,
                "orders_build": t.orders_build,
                "orders_total": t.orders_logistics + t.orders_deployment + t.orders_build,
                "last_goal": t.last_goal,
            }),
        );
    }
    dump.put_value(
        "ai",
        json!({
            "roster_slots": roster_slots,
            "total_decisions": ai_log.as_ref().map_or(0, |l| l.total_decisions),
            "goal_switches": ai_log.as_ref().map_or(0, |l| l.total_goal_switches),
            "factions": Value::Object(factions),
        }),
    );
}

/// Control relaxation cadence (counts only): chunks relaxed last frame, passes, and due chunks
/// skipped because their inputs had not changed since they settled.
pub fn dump_control_relax_section(
    arm: Res<SimDumpArm>,
    relax: Option<Res<crate::combat::ControlRelaxation>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(r) = relax else {
        return;
    };
    dump.put_value(
        "control_relax",
        json!({
            "steps": r.steps,
            "last_chunks": r.last_chunks,
            "last_dt_s": r.last_dt_s,
            "settled_skips": r.settled_skips,
            "chunks_relaxed": r.chunks_relaxed,
        }),
    );
}

pub fn dump_combat_section(
    arm: Res<SimDumpArm>,
    formations: Query<&Formation>,
    strategic: Query<&ChunkStrategicOverlay>,
    frontline: Option<Res<FrontlineState>>,
    theaters: Option<Res<TheaterBook>>,
    outcomes: Option<Res<DeploymentOutcomes>>,
    fire_entities: Option<Res<FireEntityExposureStats>>,
    mut state: ResMut<SimRunDumpState>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let engaged = formations.iter().filter(|f| f.engaged).count();
    state.track("engaged_formations", engaged as f64);
    let mut held: BTreeMap<u8, u32> = BTreeMap::new();
    for ov in &strategic {
        for control in &ov.faction_control {
            let (slot, best) = control
                .iter()
                .enumerate()
                .fold((0usize, 0.0f32), |a, (i, v)| if *v > a.1 { (i, *v) } else { a });
            if best > TERRITORY_CONTROL_MIN {
                *held.entry(slot as u8).or_default() += 1;
            }
        }
    }
    if state.territory_first.is_empty() && !held.is_empty() {
        state.territory_first = held.clone();
    }
    let mut changed = 0i64;
    let mut slots: Vec<u8> = held.keys().chain(state.territory_first.keys()).copied().collect();
    slots.sort_unstable();
    slots.dedup();
    for s in &slots {
        let now = i64::from(held.get(s).copied().unwrap_or(0));
        let first = i64::from(state.territory_first.get(s).copied().unwrap_or(0));
        changed += (now - first).abs();
    }
    let (ok, rejected) = outcomes.as_ref().map_or((0, 0), |o| {
        let ok = o.recent.iter().filter(|r| r.result.is_ok()).count();
        (ok, o.recent.len() - ok)
    });
    let fire_exposed = fire_entities.as_ref().map_or(0u32, |e| e.formations_exposed);
    let fire_heat_mean = fire_entities.as_ref().map_or(0.0f32, |e| {
        if e.formations_exposed == 0 {
            0.0
        } else {
            e.formation_heat_sum / e.formations_exposed as f32
        }
    });
    state.track("fire_exposed_formations", f64::from(fire_exposed));
    dump.put_value(
        "combat",
        json!({
            "front_segments": frontline.as_ref().map_or(0, |f| f.segments.len()),
            "front_cells": frontline.as_ref().map_or(0, |f| f.segments.iter().map(|s| s.cells.len()).sum::<usize>()),
            "contested_cells": frontline.as_ref().map_or(0, |f| f.segments.iter().map(|s| s.contested_cells as usize).sum::<usize>()),
            "theaters": theaters.as_ref().map_or(0, |t| t.theaters.len()),
            "formations": formations.iter().count(),
            "engaged_formations": engaged,
            "engaged_formations_series": state.series_json("engaged_formations"),
            "fire_exposed_formations": fire_exposed,
            "fire_exposed_formations_series": state.series_json("fire_exposed_formations"),
            "fire_exposed_mean_heat": fire_heat_mean,
            "deployment_orders_resolved_ok": ok,
            "deployment_orders_resolved_rejected": rejected,
            "territory_cells_by_slot": held,
            "territory_cells_first_by_slot": state.territory_first,
            "territory_change_cells": changed,
        }),
    );
}

/// Mismatching bodies listed by id; the counts cover all of them.
const FACTION_LOOK_MISMATCH_CAP: usize = 20;

/// One drawn body: member id, the look it was built for, and what the simulation says now.
type LookRow = (u64, (UnitKind, u8), Option<(UnitKind, u8)>);

fn faction_looks_value(mut rows: Vec<LookRow>) -> Value {
    rows.sort_unstable_by_key(|r| r.0);
    let mut shown_by_slot: BTreeMap<u8, u32> = BTreeMap::new();
    let (mut matched, mut mismatched, mut orphaned) = (0u32, 0u32, 0u32);
    let mut mismatches = Vec::new();
    for &(member, shown, expected) in &rows {
        *shown_by_slot.entry(shown.1).or_default() += 1;
        match expected {
            None => orphaned += 1,
            Some(e) if e == shown => matched += 1,
            Some(e) => {
                mismatched += 1;
                if mismatches.len() < FACTION_LOOK_MISMATCH_CAP {
                    mismatches.push(json!({
                        "member": member,
                        "shown_slot": shown.1,
                        "expected_slot": e.1,
                        "shown_kind": format!("{:?}", shown.0),
                        "expected_kind": format!("{:?}", e.0),
                    }));
                }
            }
        }
    }
    json!({
        "shown": rows.len(),
        "matched": matched,
        "mismatched": mismatched,
        "without_formation": orphaned,
        "shown_by_slot": shown_by_slot,
        "mismatches": mismatches,
    })
}

/// DR-4: faction look of each drawn formation body against its formation. Bodies exist only while
/// the 3D view is zoomed in, so `shown: 0` means nothing was on screen, not that all matched.
pub(crate) fn dump_faction_looks_section(
    arm: Res<SimDumpArm>,
    bodies: Query<&ShownLook>,
    members: Query<&FormationMember>,
    formations: Query<&Formation>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let rows = bodies
        .iter()
        .map(|look| {
            let expected = members
                .get(look.member)
                .and_then(|m| formations.get(m.formation))
                .ok()
                .map(|f| (f.kind, f.faction_slot));
            (look.member.to_bits(), (look.kind, look.faction_slot), expected)
        })
        .collect();
    dump.put_value("faction_looks", faction_looks_value(rows));
}

/// Stock of every drone package by role and by catalog id, in stable key order, so a save and its
/// reload can be compared. `untracked` is role stock that no catalog id accounts for.
fn drone_inventory_value<'a>(
    packages: impl Iterator<Item = &'a DronePackage>,
    catalog: &AirVehicleCatalog,
) -> Value {
    let mut by_role: BTreeMap<String, u64> =
        DroneRole::ALL.iter().map(|r| (format!("{r:?}"), 0)).collect();
    let mut by_catalog: BTreeMap<&str, u64> = BTreeMap::new();
    let mut count = 0u32;
    for package in packages {
        count += 1;
        for role in DroneRole::ALL {
            *by_role.entry(format!("{role:?}")).or_default() += u64::from(package.count(role));
        }
        for (id, &n) in &package.by_catalog {
            *by_catalog.entry(id.as_str()).or_default() += u64::from(n);
        }
    }
    let role_total: u64 = by_role.values().sum();
    let catalog_total: u64 = by_catalog.values().sum();
    let rows: BTreeMap<&str, Value> = by_catalog
        .into_iter()
        .map(|(id, n)| {
            // A variant row binds no role of its own; its base does.
            let role = catalog.get(id).and_then(|d| {
                d.drone_role.or_else(|| {
                    d.faction_variant_of.as_deref().and_then(|b| catalog.get(b)?.drone_role)
                })
            });
            (id, json!({ "role": role.map(|r| format!("{r:?}")), "count": n }))
        })
        .collect();
    json!({
        "packages": count,
        "by_role": by_role,
        "by_catalog": rows,
        "role_total": role_total,
        "catalog_total": catalog_total,
        "untracked": role_total as i64 - catalog_total as i64,
    })
}

/// DR-3: see [`drone_inventory_value`].
pub fn dump_drone_inventory_section(
    arm: Res<SimDumpArm>,
    packages: Query<&DronePackage>,
    catalog: Option<Res<AirVehicleCatalog>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let catalog = catalog.as_deref().unwrap_or_else(|| AirVehicleCatalog::embedded());
    dump.put_value("drone_inventory", drone_inventory_value(packages.iter(), catalog));
}

fn fire_wind_spread_ratio(
    overlays: &Query<(&Chunk, &ChunkFireOverlay, Option<&ChunkWeather>)>,
) -> (f64, f64, f64) {
    let mut wind = Vec2::ZERO;
    let mut wn = 0u32;
    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    let mut hot = 0u32;
    for (chunk, ovl, wx) in overlays {
        if let Some(wx) = wx {
            wind += wx.wind_mps;
            wn += 1;
        }
        let sx = (ovl.heat.len() as f32).sqrt() as i32;
        if sx <= 0 {
            continue;
        }
        for (i, h) in ovl.heat.iter().enumerate() {
            if *h < 0.08 {
                continue;
            }
            hot = hot.saturating_add(1);
            let lx = (i as i32) % sx;
            let ly = (i as i32) / sx;
            let x = chunk.coord.x.wrapping_mul(sx).wrapping_add(lx);
            let y = chunk.coord.y.wrapping_mul(sx).wrapping_add(ly);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if hot == 0 || wn == 0 {
        return (0.0, 0.0, 0.0);
    }
    let wind = wind / wn as f32;
    let speed = wind.length();
    let (dx, dy) = ((max_x - min_x).max(0) as f64, (max_y - min_y).max(0) as f64);
    let along = if speed < 0.5 {
        1.0
    } else if wind.x.abs() >= wind.y.abs() {
        (dx + 1.0) / (dy + 1.0)
    } else {
        (dy + 1.0) / (dx + 1.0)
    };
    (along, speed as f64, f64::from(hot))
}

pub fn dump_fire_section(
    arm: Res<SimDumpArm>,
    stands: Query<&ChunkCellStand>,
    overlays: Query<(&Chunk, &ChunkFireOverlay, Option<&ChunkWeather>)>,
    ecology: Option<Res<FireEcologyStats>>,
    fire_entities: Option<Res<FireEntityExposureStats>>,
    mut state: ResMut<SimRunDumpState>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let veg = count_veg(&stands);
    let regrowth = stands
        .iter()
        .map(|s| s.render.iter().filter(|c| **c == CELL_REGROWTH).count() as u32)
        .sum::<u32>();
    let mut heat_cells = 0u32;
    for (_chunk, overlay, _wx) in &overlays {
        for h in &overlay.heat {
            if *h > 0.04 {
                heat_cells = heat_cells.saturating_add(1);
            }
        }
    }
    let ever = u64::from(veg.1) + u64::from(veg.2);
    state.ignited_cells_cum += ever.saturating_sub(state.prev_ever_burning);
    state.prev_ever_burning = ever;
    state.track("burning_cells", f64::from(veg.1));
    state.track("burnt_cells", f64::from(veg.2));
    state.track("regrowth_cells", f64::from(regrowth));
    state.track("heat_cells", f64::from(heat_cells));
    state.track("veg_live_cells", f64::from(veg.0));
    let land = veg.0.saturating_add(veg.1).saturating_add(veg.2).max(1);
    state.track("burnt_fraction", f64::from(veg.2) / f64::from(land));
    let (lb_ratio, mean_wind, hot_n) = fire_wind_spread_ratio(&overlays);
    state.track("fire_length_breadth", lb_ratio);
    state.track("fire_mean_wind_mps", mean_wind);
    let ember_emitted = ecology.as_ref().map_or(0u64, |e| e.ember_spots_emitted);
    let ember_applied = ecology.as_ref().map_or(0u64, |e| e.ember_spots_applied);
    state.track("ember_spots_emitted", ember_emitted as f64);
    state.track("ember_spots_applied", ember_applied as f64);
    let collapsed = fire_entities
        .as_ref()
        .map_or(0u64, |e| e.sites_collapsed_to_fire);
    let threatened = fire_entities.as_ref().map_or(0u32, |e| e.sites_threatened);
    let disrupted = fire_entities.as_ref().map_or(0u32, |e| e.sites_disrupted);
    let deteriorating = fire_entities
        .as_ref()
        .map_or(0u32, |e| e.sites_deteriorating);
    state.track("sites_collapsed_to_fire", collapsed as f64);
    state.track("sites_threatened", f64::from(threatened));
    state.track("sites_disrupted", f64::from(disrupted));
    state.track("sites_deteriorating", f64::from(deteriorating));
    dump.put_value(
        "fire",
        json!({
            "ignited_cells_cum": state.ignited_cells_cum,
            "burning_cells": state.series_json("burning_cells"),
            "burnt_cells": state.series_json("burnt_cells"),
            "regrowth_cells": state.series_json("regrowth_cells"),
            "heat_cells": state.series_json("heat_cells"),
            "veg_live_cells": state.series_json("veg_live_cells"),
            "burnt_fraction": state.series_json("burnt_fraction"),
            "length_breadth": state.series_json("fire_length_breadth"),
            "mean_wind_mps": state.series_json("fire_mean_wind_mps"),
            "ember_spots_emitted": state.series_json("ember_spots_emitted"),
            "ember_spots_applied": state.series_json("ember_spots_applied"),
            "sites_collapsed_to_fire": state.series_json("sites_collapsed_to_fire"),
            "sites_threatened": state.series_json("sites_threatened"),
            "sites_disrupted": state.series_json("sites_disrupted"),
            "sites_deteriorating": state.series_json("sites_deteriorating"),
            "hot_cells_bbox": hot_n,
            "max_heat": ecology.as_ref().map_or(0.0, |e| e.max_heat),
        }),
    );
}

pub fn dump_fire_chain_section(
    arm: Res<SimDumpArm>,
    overlays: Query<(&Chunk, &ChunkFireOverlay, Option<&ChunkWeather>)>,
    graph: Option<Res<RenderProjectionGraph>>,
    index: Option<Res<crate::render::ChunkFireEntityIndex>>,
    residency: Option<Res<crate::io::streaming::ChunkResidencyTable>>,
    fire_chunks: Query<
        Entity,
        (
            With<Chunk>,
            With<ChunkCellMatrix>,
            With<crate::systems::fire::ChunkSurfaceFire>,
        ),
    >,
    snapshot: Option<Res<crate::render::FireSimulationSnapshot>>,
    extract: Option<Res<crate::render::FireExtractDiagnostics>>,
    active: Option<Res<crate::render::ActiveFireChunkSet>>,
    visible: Option<Res<crate::render::VisibleFireChunkSet>>,
    by_view: Option<Res<crate::render::FireVisualFramesByView>>,
    fence: Option<Res<crate::render::CommittedVisualSnapshotFence>>,
    policy: Option<Res<crate::gui::RepresentationResult>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let mut emitting_cells = 0u32;
    for (_chunk, o, _wx) in &overlays {
        for (i, h) in o.heat.iter().enumerate() {
            let fuel = o.fuel.get(i).copied().unwrap_or(0.0);
            let hold = o.burn_hold.get(i).copied().unwrap_or(0);
            if *h >= FIRE_VISUAL_ACTIVE_HEAT_EPS && (fuel > 0.0 || hold > 0) {
                emitting_cells += 1;
            }
        }
    }
    let view_rows =
        |id: ViewId| by_view.as_ref().and_then(|b| b.by_id.get(&id)).map_or(0, |fr| fr.instances.len());
    let visible_n =
        |id: ViewId| visible.as_ref().and_then(|v| v.per_view.get(&id)).map_or(-1, |s| s.len() as i64);
    let r = extract.as_ref().map(|d| d.last.clone()).unwrap_or_default();
    let index_resolving = index.as_ref().map_or(0, |ix| {
        ix.by_coord
            .values()
            .filter(|e| fire_chunks.contains(**e))
            .count()
    });
    let residency_bounds = residency.as_ref().and_then(|t| {
        let mut it = t.entries.keys();
        let first = *it.next()?;
        Some(
            t.entries
                .keys()
                .fold((first, first), |(lo, hi), c| (lo.min(*c), hi.max(*c))),
        )
    });
    dump.put_value(
        "fire_chain",
        json!({
            "index_len": index.as_ref().map_or(0, |ix| ix.by_coord.len()),
            "index_resolving": index_resolving,
            "fire_chunk_entities": fire_chunks.iter().count(),
            "residency_bounds": residency_bounds.map(|(lo, hi)| [lo.x, lo.y, hi.x, hi.y]),
            "emitting_cells": emitting_cells,
            "snapshot_instances": snapshot.as_ref().map_or(0, |s| s.instances.len()),
            "snapshot_chunk_heat": snapshot.as_ref().map_or(0, |s| s.chunk_heat.len()),
            "snapshot_tick": snapshot.as_ref().map_or(0, |s| s.stamp.tick),
            "fence_tick": fence.as_ref().map_or(0, |s| s.fire.tick),
            "graph_snapshot_tick": graph.as_ref().map_or(0, |g| g.fire.snapshot_stamp),
            "active_chunks": active.as_ref().map_or(0, |a| a.chunks.len()),
            "visible_world_main": visible_n(ViewId::WorldMain),
            "visible_sim_map": visible_n(ViewId::SimulationMap),
            "view_rows_world_main": view_rows(ViewId::WorldMain),
            "view_rows_sim_map": view_rows(ViewId::SimulationMap),
            "graph_rows": graph.as_ref().map_or(0, |g| g.fire.instance_buffer.len()),
            "policy_fire_instances": policy.as_ref().is_some_and(|p| p.extract_plan.fire_instances),
            "policy_fire_cap": policy.as_ref().map_or(0, |p| p.extract_plan.fire_instance_cap.min(1 << 30)),
            "extract": {
                "ran_full_scan": r.ran_full_scan,
                "full_reconcile": r.full_reconcile,
                "cadence_skipped": r.cadence_skipped,
                "fingerprint_skipped": r.fingerprint_skipped,
                "scan_set_len": r.scan_set_len,
                "residency_len": r.residency_len,
                "chunks_iterated": r.chunks_iterated,
                "chunks_profiled": r.chunks_profiled,
                "instances_written": r.instances_written,
                "extract_ms": r.extract_ms,
            },
        }),
    );
}

/// World envelope + history (terrain counts, launch meta). Runs after domain sections.
pub fn dump_world_envelope_section(
    arm: Res<SimDumpArm>,
    tick: Res<SimTick>,
    params: Option<Res<WorldGenParams>>,
    launch: Option<Res<EngineLaunchArgs>>,
    base: Option<Res<State<BaseState>>>,
    matrices: Query<&ChunkCellMatrix>,
    stands: Query<&ChunkCellStand>,
    overlays: Query<(&Chunk, &ChunkFireOverlay, Option<&ChunkWeather>)>,
    ecology: Option<Res<FireEcologyStats>>,
    graph: Option<Res<RenderProjectionGraph>>,
    particles: Option<Res<WorldFireParticleFrame>>,
    mut state: ResMut<SimRunDumpState>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let water = count_water(&matrices);
    let veg = count_veg(&stands);
    let regrowth = stands
        .iter()
        .map(|s| s.render.iter().filter(|c| **c == CELL_REGROWTH).count() as u32)
        .sum::<u32>();
    let mut fire_heat_cells = 0u32;
    for (_chunk, overlay, _wx) in &overlays {
        for h in &overlay.heat {
            if *h > 0.04 {
                fire_heat_cells = fire_heat_cells.saturating_add(1);
            }
        }
    }
    let cells = water.0.max(1);
    let scene = launch
        .as_ref()
        .map(|l| format!("{:?}", l.test_scene))
        .unwrap_or_else(|| "None".into());
    let presentation_kind = dump
        .get("presentation")
        .and_then(|p| p.get("kind"))
        .and_then(|k| k.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let sites_operational = dump
        .get("construction")
        .and_then(|c| c.get("sites_operational"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let deliveries = dump
        .get("logistics")
        .and_then(|l| l.get("deliveries_completed"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let produced = dump
        .get("economy")
        .and_then(|e| e.get("produced_total"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let engaged = dump
        .get("combat")
        .and_then(|c| c.get("engaged_formations"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let frame_ms_last = state.frame_ms.last().copied().unwrap_or(0.0);
    push_history(
        &mut state,
        json!({
            "tick": tick.0,
            "burning": veg.1,
            "burnt": veg.2,
            "regrowth": regrowth,
            "heat_cells": fire_heat_cells,
            "fire_inst": graph.as_ref().map_or(0, |g| g.fire.instance_buffer.len()),
            "sites_operational": sites_operational,
            "deliveries": deliveries,
            "produced": produced,
            "engaged": engaged,
            "frame_ms": frame_ms_last,
        }),
    );
    let spark_view = particles
        .as_ref()
        .map_or("", |p| p.spark_witness.projection_view);
    dump.put_value(
        "envelope",
        json!({
            "tick": tick.0,
            "seed": params.as_ref().map_or(0, |p| p.seed),
            "launch": {
                "test_scene": scene,
                "presentation": presentation_kind,
            },
            "world": {
                "width": params.as_ref().map_or(0, |p| p.width),
                "height": params.as_ref().map_or(0, |p| p.height),
                "cells": cells,
            },
            "flags": {
                "world_generated": cells > 1,
                "simulation_entered": base.as_ref().is_some_and(|s| matches!(*s.get(), BaseState::Simulation)),
            },
            "counts": {
                "terrain_cells": water.0,
                "water_open_cells": water.1,
                "river_cells": water.2,
                "lake_or_ocean_cells": water.3,
                "wetland_cells": water.4,
                "veg_live_cells": veg.0,
                "veg_burning_cells": veg.1,
                "veg_burnt_cells": veg.2,
                "veg_water_cells": veg.3,
                "fire_heat_cells": fire_heat_cells,
                "fire_instance_rows": graph.as_ref().map_or(0, |g| g.fire.instance_buffer.len() as u32),
                "spark_rows": particles.as_ref().map_or(0, |p| p.spark_witness.rows as u32),
            },
            "frac": { "river": water.2 as f32 / cells as f32 },
            "max": {
                "fire_heat": ecology.as_ref().map_or(0.0, |e| e.max_heat),
                "mean_heat": ecology.as_ref().map_or(0.0, |e| e.mean_heat),
                "mean_fuel": ecology.as_ref().map_or(0.0, |e| e.mean_fuel),
            },
            "spark_projection_view": spark_view,
            "schema": SIM_RUN_DUMP_SCHEMA,
            "proof_grade": "sim_dump",
            "debug": cfg!(debug_assertions),
            "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        }),
    );
}

pub fn dump_series_sections(
    arm: Res<SimDumpArm>,
    weather: Option<Res<super::sim_run_dump_weather::WeatherDumpSeries>>,
    fidelity: Option<Res<super::sim_run_dump_fidelity::FidelityDumpSeries>>,
    presentation: Option<Res<super::sim_run_dump_massing::PresentationDumpSeries>>,
    atmosphere: Option<Res<crate::systems::atmosphere::AtmosphereDiagnostics>>,
    atmosphere_frame: Option<Res<crate::systems::atmosphere::AtmosphereFrame>>,
    voxel_occupation: Option<Res<crate::strategic::VoxelOccupationBook>>,
    voxel_occupation_cfg: Option<Res<crate::strategic::VoxelOccupationConfig>>,
    precip: Option<Res<crate::render::WeatherPrecipFrame>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let mut weather_v = super::sim_run_dump_weather::weather_json(weather.as_deref());
    if let Some(inst) = precip.as_ref().map(|p| p.instance_count) {
        if let Some(obj) = weather_v.as_object_mut() {
            obj.insert("precip_instances".into(), json!(inst));
        }
    }
    dump.put_value("weather", weather_v);
    dump.put_value(
        "fidelity",
        super::sim_run_dump_fidelity::fidelity_json(fidelity.as_deref()),
    );
    dump.put_value(
        "presentation",
        super::sim_run_dump_massing::presentation_json(presentation.as_deref()),
    );
    dump.put_value(
        "atmosphere",
        super::sim_run_dump_atmosphere::atmosphere_json(
            atmosphere.as_deref(),
            atmosphere_frame.as_deref(),
        ),
    );
    dump.put_value(
        "occupation",
        super::sim_run_dump_occupation::occupation_json(
            voxel_occupation.as_deref(),
            voxel_occupation_cfg.as_deref(),
        ),
    );
}

/// Assemble final JSON from sections only (CQ-68).
pub fn flush_sim_run_dump(
    arm: Res<SimDumpArm>,
    mut dump: ResMut<SimRunDump>,
    mut state: ResMut<SimRunDumpState>,
    hitch: Option<Res<FrameHitchLog>>,
    launch: Option<Res<EngineLaunchArgs>>,
) {
    if !arm.due {
        return;
    }
    if !super::sim_run_dump::sim_dump_enabled(launch.as_deref()) {
        return;
    }
    // Handed over, not copied: the next dump starts from empty sections anyway.
    let mut sections = std::mem::take(&mut dump.sections);
    let mut body = sections.remove("envelope").unwrap_or_else(|| json!({}));
    let obj = body.as_object_mut().expect("envelope object");
    // Every section the per-domain dump systems wrote (a fixed key list here silently dropped new
    // sections). A null dam_flood section (no dam in the scene) is left out.
    for (key, v) in sections {
        if key == "dam_flood" && v.is_null() {
            continue;
        }
        obj.insert(key.into(), v);
    }
    obj.insert("perf".into(), state.perf_json(hitch.as_deref()));
    obj.insert("history".into(), Value::Array(state.history.clone()));
    if super::sim_run_dump::write_dump_in_background(body, arm.exiting) {
        state.last_tick = arm.tick;
    }
}

/// DX-1: PixelWorld remesh / live chunk counts (presentation measure book).
pub fn dump_pixel_world_measure_section(
    arm: Res<SimDumpArm>,
    measure: Option<Res<crate::render::pixel_world::PixelWorldMeasure>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(m) = measure.as_deref() else {
        dump.put_value("pixel_world", json!(null));
        return;
    };
    dump.put_value(
        "pixel_world",
        json!({
            "active": m.pixel_world_active,
            "remesh_chunks_frame": m.remesh_chunks_frame,
            "remesh_chunks_cum": m.remesh_chunks_cum,
            "remesh_pending": m.remesh_pending,
            "remesh_ms_frame": m.remesh_ms_frame,
            "tree_rebuild_chunks_frame": m.tree_rebuild_chunks_frame,
            "tree_rebuild_ms_frame": m.tree_rebuild_ms_frame,
            "ground_chunks_live": m.ground_chunks_live,
            "tree_chunks_live": m.tree_chunks_live,
            "site_roots_live": m.site_roots_live,
            "site_rebuild_chunks_frame": m.site_rebuild_chunks_frame,
            "site_chunks_submitted": m.site_chunks_submitted,
            "site_chunks_culled": m.site_chunks_culled,
            "site_instances_submitted": m.site_instances_submitted,
            "site_instances_culled": m.site_instances_culled,
            "water_view_mismatch_cells": m.water_view_mismatch,
            "water_view_worst": m.water_view_worst.iter().map(|(t, sim, drawn)| json!({ "tile": [t.x, t.y], "sim_m": sim, "drawn_m": drawn })).collect::<Vec<_>>(),
            "water_bed_mismatch_cells": m.water_bed_mismatch,
            "water_gpu_mismatch_cells": m.water_gpu_mismatch,
            "water_gpu_worst": m.water_gpu_worst.iter().map(|(t, sim, drawn)| json!({ "tile": [t.x, t.y], "sim_m": sim, "gpu_m": drawn })).collect::<Vec<_>>(),
            "water_bed_worst": m.water_bed_worst.iter().map(|(t, bed, g)| json!({ "tile": [t.x, t.y], "sim_bed_m": bed, "drawn_ground_m": g })).collect::<Vec<_>>(),
            "studio_shell_height_m": m.studio_shell_height_m,
            "studio_shell_vertices": m.studio_shell_vertices,
            "studio_equipment_height_m": m.studio_equipment_height_m,
            "studio_equipment_vertices": m.studio_equipment_vertices,
            "studio_packages_measured": m.studio_packages_measured,
            "studio_mesh_ms": m.studio_mesh_ms,
            "site_draw_disabled": m.site_draw_disabled,
            "site_occlusion_cull": m.site_occlusion_cull,
            "shadows_disabled": m.shadows_disabled,
            "site_live_chunks": m.site_live_chunks,
            "site_mesh_vertices": m.site_mesh_vertices,
            "site_mesh_triangles": m.site_mesh_triangles,
            "site_roof_triangles": m.site_roof_triangles,
            "site_instance_triangles": m.site_instance_triangles,
            "site_cached_row_clones_frame": m.site_cached_row_clones_frame,
            "site_mesh_buf_clones_frame": m.site_mesh_buf_clones_frame,
            "site_mesh_uploads_frame": m.site_mesh_uploads_frame,
            "site_row_copies_frame": m.site_row_copies_frame,
            "site_gpu_uploads_frame": m.site_gpu_uploads_frame,
            "site_visibility_rebuilds_frame": m.site_visibility_rebuilds_frame,
            "site_visibility_skips_frame": m.site_visibility_skips_frame,
            "site_visibility_block": m.site_visibility_block,
            "site_camera_move_m": m.site_camera_move_m,
            "site_instances_occluded": m.site_instances_occluded,
            "cpu_ms": m.cpu_ms,
            "sync_wait_ms": m.sync_wait_ms,
            "gpu_exec_ms": m.gpu_exec_ms,
            "shadow_gpu_ms": m.shadow_gpu_ms,
            "fragment_invocations": m.fragment_invocations,
            "vertex_invocations": m.vertex_invocations,
            "overdraw": m.overdraw,
            "split_samples": m.split_samples,
            "cpu_ms_mean": mean(m.cpu_ms_sum, m.split_samples),
            "sync_wait_ms_mean": mean(m.sync_wait_ms_sum, m.split_samples),
            "gpu_exec_ms_mean": mean(m.gpu_exec_ms_sum, m.split_samples),
            "shadow_gpu_ms_mean": mean(m.shadow_gpu_ms_sum, m.split_samples),
            "overdraw_mean": mean(m.overdraw_sum, m.split_samples),
            "copy_samples": m.copy_samples,
            "site_mesh_uploads_mean": mean64(m.site_mesh_uploads_sum, m.copy_samples),
            "site_row_copies_mean": mean64(m.site_row_copies_sum, m.copy_samples),
            "site_gpu_uploads_mean": mean64(m.site_gpu_uploads_sum, m.copy_samples),
            "site_visibility_skips_mean": mean64(m.site_visibility_skips_sum, m.copy_samples),
            "site_visibility_rebuilds_mean": mean64(m.site_visibility_rebuilds_sum, m.copy_samples),
            "site_instances_occluded_max": m.site_instances_occluded_max,
            "gpu_passes": m.gpu_passes.iter().map(|(name, ms)| json!({ "pass": name, "gpu_ms": ms })).collect::<Vec<_>>(),
        }),
    );
}

fn mean(sum: f64, samples: u32) -> f64 {
    if samples == 0 {
        0.0
    } else {
        sum / f64::from(samples)
    }
}

fn mean64(sum: u64, samples: u32) -> f64 {
    mean(sum as f64, samples)
}

/// Water sheet render chain (debug attribution): field texture -> bed texture -> sheet entity,
/// and whether the sheet's bed matches the drawn ground (see `probe_water_sheet`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn dump_water_render_section(
    arm: Res<SimDumpArm>,
    field: Option<Res<crate::render::pixel_world::PixelWorldTerrainField>>,
    gpu: Option<Res<crate::systems::water::SurfaceWaterGpuField>>,
    bed: Option<Res<crate::render::pixel_world::PixelWorldWaterBed>>,
    sheet: Option<Res<crate::render::pixel_world::PixelWorldWaterSheet>>,
    images: Res<Assets<Image>>,
    vis: Query<&InheritedVisibility, With<crate::render::pixel_world::PixelWorldGpuWater>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let (Some(field), Some(gpu), Some(bed), Some(sheet)) = (field, gpu, bed, sheet) else {
        dump.put_value("water_render", json!(null));
        return;
    };
    let visible = vis.iter().next().map(|v| v.get());
    let p = crate::render::pixel_world::probe_water_sheet(&field, &gpu, &bed, &sheet, &images, visible);
    dump.put_value(
        "water_render",
        json!({
            "gpu_wired": p.gpu_wired,
            "wet_texels": p.wet_texels,
            "texture": [p.texture.0, p.texture.1, p.texture.2],
            "bed_ready": p.bed_ready,
            "bed_current": p.bed_current,
            "sheet_spawned": p.sheet_spawned,
            "sheet_visible": p.sheet_visible,
            "bed_encode": [p.bed_encode.0, p.bed_encode.1],
            "field_h": [p.field_h.0, p.field_h.1],
            "bed_err_max_m": p.bed_err_max_m,
            "wet_checked": p.wet_checked,
            "wet_under_ground": p.wet_under_ground,
        }),
    );
}

/// Rivers on any world: wet share of River / Lake class cells in the live field, moats beside
/// channels (dry land below an adjacent river bed), spill water off the channels.
pub fn dump_water_rivers_section(
    arm: Res<SimDumpArm>,
    field: Option<Res<crate::systems::water::SurfaceWaterField>>,
    grid: Option<Res<crate::terrain::generation::WorldWaterGrid>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let census = field
        .as_deref()
        .zip(grid.as_deref())
        .and_then(|(f, g)| crate::systems::water::river_census(f, g));
    let Some(c) = census else {
        dump.put_value("water_rivers", json!(null));
        return;
    };
    dump.put_value(
        "water_rivers",
        json!({
            "river_cells": c.river_cells,
            "river_wet_frac": c.river_wet_frac(),
            "river_depth_mean_m": c.river_depth_mean_m,
            "lake_cells": c.lake_cells,
            "lake_wet_frac": c.lake_wet_frac(),
            "moat_cells": c.moat_cells,
            "moat_drop_max_m": c.moat_drop_max_m,
            "wet_off_channel": c.wet_off_channel,
        }),
    );
}

/// Terrain sync: live chunk elevation against the dense cache that hydrated it (metres).
pub fn dump_terrain_sync_section(
    arm: Res<SimDumpArm>,
    params: Res<crate::terrain::generation::world_generator_enhanced::WorldGenParams>,
    dense: Option<Res<crate::terrain::generation::WorldGenDenseTerrainCache>>,
    chunks: Query<(&crate::terrain::generation::Chunk, &crate::terrain::generation::ChunkCellMatrix)>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(dense) = dense.as_deref().filter(|d| d.width > 0 && d.height > 0) else {
        dump.put_value("terrain_sync", json!(null));
        return;
    };
    let range_m = params.elevation_range_m.max(1.0);
    let (max, over) = crate::terrain::generation::chunk_dense_elevation_gap(dense, chunks.iter(), 0.5 / range_m);
    dump.put_value(
        "terrain_sync",
        json!({ "chunk_dense_gap_max_m": max * range_m, "cells_over_0_5m": over }),
    );
}

/// PH-0: mean `PerfScope` ms per label (water / fire / steering / …).
pub fn dump_system_ms_section(
    arm: Res<SimDumpArm>,
    scopes: Option<Res<crate::render::ScopeMsAccum>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(scopes) = scopes.as_deref() else {
        dump.put_value("system_ms", json!(null));
        return;
    };
    let mut rows = serde_json::Map::new();
    for (label, (sum, n)) in &scopes.totals {
        if *n == 0 {
            continue;
        }
        rows.insert(
            (*label).into(),
            json!({
                "avg_ms": sum / *n as f64,
                "hits": n,
                "sum_ms": sum,
            }),
        );
    }
    dump.put_value("system_ms", Value::Object(rows));
}

/// Per-system busy ms per frame from Bevy's system spans (feature `perf_spans`), plus the
/// costliest systems of the slowest frames (over the 30 fps budget). `null` without the feature.
pub fn dump_system_span_section(arm: Res<SimDumpArm>, mut dump: ResMut<SimRunDump>) {
    if !arm.due {
        return;
    }
    #[cfg(feature = "perf_spans")]
    if let Some((frames, slow, rows, slowest)) = crate::dev::system_span_timing::system_span_snapshot(60) {
        let systems: Vec<Value> = rows
            .into_iter()
            .map(|(name, avg, hits)| json!({ "name": name, "avg_ms_per_frame": avg, "frames_ran": hits }))
            .collect();
        let slow_frames: Vec<Value> = slowest
            .into_iter()
            .map(|f| {
                json!({
                    "frame": f.frame,
                    "wall_ms": f.wall_ms,
                    "top": f.top.into_iter().map(|(n, ms)| json!([n, ms])).collect::<Vec<_>>(),
                })
            })
            .collect();
        let recent = crate::dev::system_span_timing::recent_span_snapshot(60).map(|(slow, fast, rows)| {
            json!({
                "slower_half_wall_ms": slow,
                "faster_half_wall_ms": fast,
                "systems": rows.into_iter().map(|(n, s, f)| json!([n, s, f])).collect::<Vec<_>>(),
            })
        });
        dump.put_value(
            "system_span_ms",
            json!({
                "recent": recent,
                "slowest_recent": crate::dev::system_span_timing::slowest_recent_snapshot(),
                "last_frames": crate::dev::system_span_timing::last_frames_snapshot(60, 14),
                "frames": frames,
                "slow_frames": slow,
                "slow_frame_ms": crate::dev::system_span_timing::SLOW_FRAME_MS,
                "systems": systems,
                "slowest_frames": slow_frames,
            }),
        );
        return;
    }
    dump.put_value("system_span_ms", json!(null));
}

/// Which entities draw a mesh asset (dump attribution only): the game's own component names on
/// the first entity found with that `Mesh3d`.
#[cfg(feature = "perf_spans")]
#[derive(bevy::ecs::system::SystemParam)]
pub struct MeshOwnerNames<'w, 's> {
    drawn: Query<'w, 's, (Entity, &'static Mesh3d)>,
    entities: &'w bevy::ecs::entity::Entities,
    archetypes: &'w bevy::ecs::archetype::Archetypes,
    components: &'w bevy::ecs::component::Components,
}

#[cfg(feature = "perf_spans")]
impl MeshOwnerNames<'_, '_> {
    fn owner_of(&self, id: AssetId<Mesh>) -> Vec<String> {
        let Some((e, _)) = self.drawn.iter().find(|(_, m)| m.0.id() == id) else {
            return Vec::new();
        };
        let Ok(Some(loc)) = self.entities.get(e) else {
            return Vec::new();
        };
        let Some(arch) = self.archetypes.get(loc.archetype_id) else {
            return Vec::new();
        };
        arch.components().iter()
            .filter_map(|c| self.components.get_info(*c).map(|i| format!("{}", i.name())))
            .filter(|n| n.starts_with("proc_A_dine01::"))
            .map(|n| n.rsplit("::").next().unwrap_or(&n).to_string())
            .collect()
    }
}

/// Asset churn (feature `perf_spans`): image / mesh rewrites per frame, the most-rewritten images
/// by texture label and meshes by vertex count and the game components of the entity drawing them.
#[cfg(feature = "perf_spans")]
pub fn dump_asset_churn_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::dev::system_span_timing::AssetChurnBook>>,
    images: Res<Assets<Image>>,
    meshes: Res<Assets<Mesh>>,
    owners: MeshOwnerNames,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let Some(b) = book else {
        return;
    };
    let frames = b.frames.max(1) as f64;
    let mut top_images: Vec<(&AssetId<Image>, &u64)> = b.by_image.iter().collect();
    top_images.sort_unstable_by(|a, b| b.1.cmp(a.1));
    let images_rows: Vec<Value> = top_images
        .into_iter()
        .take(12)
        .map(|(id, n)| {
            let img = images.get(*id);
            json!({
                "label": img.and_then(|i| i.texture_descriptor.label).unwrap_or("?"),
                "size": img.map(|i| [i.width(), i.height()]),
                "per_frame": *n as f64 / frames,
            })
        })
        .collect();
    let mut top_meshes: Vec<(&AssetId<Mesh>, &u64)> = b.by_mesh.iter().collect();
    top_meshes.sort_unstable_by(|a, b| b.1.cmp(a.1));
    let mesh_rows: Vec<Value> = top_meshes
        .into_iter()
        .take(12)
        .map(|(id, n)| {
            json!({
                "vertices": meshes.get(*id).map(|m| m.count_vertices()),
                "drawn_by": owners.owner_of(*id),
                "per_frame": *n as f64 / frames,
            })
        })
        .collect();
    dump.put_value(
        "asset_churn",
        json!({
            "frames": b.frames,
            "image_modified_per_frame": b.image_modified as f64 / frames,
            "image_added_per_frame": b.image_added as f64 / frames,
            "mesh_modified_per_frame": b.mesh_modified as f64 / frames,
            "mesh_added_per_frame": b.mesh_added as f64 / frames,
            "distinct_meshes_touched": b.by_mesh.len(),
            "top_images": images_rows,
            "top_meshes": mesh_rows,
        }),
    );
}

/// Voxel camera / pick rectangle (counts only): the map fill rect the click maths uses, and where
/// the dam centre projects with that maths — compare against the screenshot to measure an offset.
pub fn dump_voxel_camera_section(
    arm: Res<SimDumpArm>,
    cam: Option<Res<crate::render::pixel_world::PixelWorldCameraFrame>>,
    fill: Option<Res<crate::gui::tactical::sim_map_rtt::TacticalMapFillRect>>,
    field: Option<Res<crate::render::pixel_world::PixelWorldTerrainField>>,
    window: Query<&bevy::window::Window, With<bevy::window::PrimaryWindow>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let win = window.single().ok().map(|w| json!({
        "logical": [w.width(), w.height()],
        "physical": [w.physical_width(), w.physical_height()],
        "scale_factor": w.scale_factor(),
    }));
    let proj = |tile: Vec2| -> Option<[f32; 2]> {
        let (cam, field) = (cam.as_deref()?, field.as_deref()?);
        let h = field.surface_at(tile)?;
        let p = crate::render::pixel_world::tile_to_world3(tile, h);
        cam.world_to_screen(p).map(|v| [v.x, v.y])
    };
    dump.put_value(
        "voxel_camera",
        json!({
            "active": cam.as_deref().is_some_and(|c| c.active),
            "screen_min": cam.as_deref().map(|c| [c.screen_min.x, c.screen_min.y]),
            "screen_max": cam.as_deref().map(|c| [c.screen_max.x, c.screen_max.y]),
            "aspect": cam.as_deref().map(|c| c.aspect),
            "fill_valid": fill.as_deref().map(|f| f.valid),
            "fill_min": fill.as_deref().map(|f| [f.min.x, f.min.y]),
            "fill_max": fill.as_deref().map(|f| [f.max.x, f.max.y]),
            "window": win,
            "dam_centre_screen": proj(Vec2::new(160.0, 160.0)),
            "valley_south_screen": proj(Vec2::new(160.0, 120.0)),
        }),
    );
}

#[cfg(test)]
mod delivered_total_tests {
    use super::DeliveredTotal;

    #[test]
    fn dump_changes_keep_first_observation_drop_oldest_and_reset_on_rewind() {
        let mut history = super::DumpChanges::default();
        for tick in 0..65 {
            history.observe(tick, serde_json::json!({"count": tick}));
        }
        history.observe(80, serde_json::json!({"count": 64}));
        assert_eq!(history.rows.len(), 64);
        assert_eq!(history.rows[0]["tick"], 1);
        assert_eq!(history.rows[63]["tick"], 64);
        history.observe(70, serde_json::json!({"count": 64}));
        assert_eq!(history.rows.len(), 1);
        assert_eq!(history.rows[0]["tick"], 70);
    }

    #[test]
    fn pruned_orders_stay_in_the_total() {
        let mut total = DeliveredTotal::default();
        total.observe([(1, 10), (2, 5)].into_iter());
        total.observe([(1, 30), (2, 5)].into_iter());
        assert_eq!(total.units, 35);
        // Order 1 pruned, order 3 new.
        total.observe([(2, 5), (3, 4)].into_iter());
        assert_eq!(total.units, 39);
    }
}

#[cfg(test)]
mod faction_look_and_inventory_tests {
    use super::*;

    #[test]
    fn dr4_matching_and_mismatching_looks_are_counted_apart() {
        let v = faction_looks_value(vec![
            (7, (UnitKind::Armor, 0), Some((UnitKind::Armor, 1))),
            (3, (UnitKind::Armor, 1), Some((UnitKind::Armor, 1))),
        ]);
        assert_eq!(v["shown"], 2);
        assert_eq!(v["matched"], 1);
        assert_eq!(v["mismatched"], 1);
        assert_eq!(v["mismatches"][0]["member"], 7);
        assert_eq!(v["mismatches"][0]["expected_slot"], 1);
    }

    #[test]
    fn dr3_inventory_counts_do_not_depend_on_package_order() {
        let cat = AirVehicleCatalog::embedded();
        let a = DronePackage::with_catalog("owa_prop_g1", DroneRole::AttritCruise, 3);
        let b = DronePackage::with_count(DroneRole::FpvStrike, 2);
        let v = drone_inventory_value([&a, &b].into_iter(), cat);
        assert_eq!(v.to_string(), drone_inventory_value([&b, &a].into_iter(), cat).to_string());
        assert_eq!(v["by_catalog"]["owa_prop_g1"]["role"], "AttritCruise");
        assert_eq!(v["by_catalog"]["owa_prop_g1"]["count"], 3);
        assert_eq!(v["untracked"], 2);
    }
}
