//! Opt-in Studio fixture. Initialise just the first built copy, before the
//! stock owner partitions its stock. Only a BlastIntent is injected.
//! `RUST_ENGINE_REFINERY_ATTACK_FUEL` lists the products whose tanks are hit in the same step,
//! comma separated, or `all` (default Diesel). `RUST_ENGINE_REFINERY_ATTACK_SELECT=1` selects the
//! refinery, so the capture shows its card. `RUST_ENGINE_REFINERY_ATTACK=heat` keeps those full
//! tanks hot instead of hitting them, until they split by the ordinary rules.
//! `RUST_ENGINE_REFINERY_ATTACK_ENGINES=n` adds a road and a fire station beside the refinery, opens
//! the Emergency panel and calls `n` engines to the first spill.
use bevy::prelude::*;

use crate::construction::{
    building_definitions::studio_package_id, studio_equipment_blast::site_unit_rects,
    studio_equipment_fire::{weak_from_c, EquipmentHeatBook, HotUnit},
    studio_equipment_state::StudioEquipmentState, BlastIntent, BlastIntentQueue,
    BuildingDefinitionRegistry,
};
use crate::economy::resource_flow::{
    canonical_slot_from_tag, node_slot_amount, CanonicalSlot, PlantContentsBook, ResourceFlowNode,
    PRODUCT_TANK_TAGS,
};
use crate::engine::states::BaseState;
use crate::scenario::studio_plot::{studio_plot_active, StudioPlotScene};
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase};
use crate::construction::corridor_tool::{check_corridor_path, commit_corridor_path, CorridorToolKind};
use crate::construction::{ConstructionPlanQueue, CorridorNetwork, PowerLineRequest, PowerLineSource};
use crate::economy::logistics::orders::{fire_station::FIRE_STATION_CATALOG_ID, model::OwnerId};
use crate::gui::hud::emergency_panel::EmergencyPanelState;
use crate::infrastructure::RoadTier;
use crate::strategic::{BuildSiteTile, CommitConstructionSiteEvent, FootprintTiles, LayerType, SiteId};
use crate::systems::fire::fire_department::FireDispatchRequest;
use crate::systems::{fire::contents_spill::{ContentsSpillBook, SpillFuel}, sim_control::SimStepClock};

const DESIGN: &str = "industrial_fuel_refinery.tank_farm";
const STRIKE_FRAME: u32 = 200;
const HELD_AT_C: f32 = 950.0;
/// Row the road runs along, south of the built copy, with room for the station between them.
const ROAD_ROW: f32 = 20.5;
/// Between the road and the refinery above it, which starts at row 24.
const STATION: BuildSiteTile = BuildSiteTile { x: 44, z: 21 };
/// South edge of the gas turbine that feeds the built copy (m).
const TURBINE_M: Vec2 = Vec2::new(888.0, 384.5);
const CALL_RADIUS_M: f32 = 96.0;

/// Tanks kept hot until they split, by site id and instance.
#[derive(Resource, Default)]
struct HeldHot(Vec<((u64, String), HotUnit)>);

pub fn install(app: &mut App) {
    if !cfg!(debug_assertions) {
        return;
    }
    let loaded = match std::env::var("RUST_ENGINE_REFINERY_ATTACK").as_deref() {
        Ok("loaded" | "heat") => true,
        Ok("empty") => false,
        _ => return,
    };
    app.add_observer(move |event: On<Add<ResourceFlowNode>>,
                           plot: Option<Res<StudioPlotScene>>,
                           mut sites: Query<(&PlannedSite, &mut ResourceFlowNode)>| {
        let Some(plot) = plot else { return };
        let Ok((planned, mut node)) = sites.get_mut(event.entity) else { return };
        if !is_target(&plot, planned) || !node.inventory.is_empty() {
            return;
        }
        // Full product tanks also keep the plant idle, so the stock under test holds still.
        let amount = if loaded { node.output_buffer_cap } else { 0.0 };
        for tag in PRODUCT_TANK_TAGS.into_iter().chain(["Oil"]) {
            match canonical_slot_from_tag(tag) {
                CanonicalSlot::Typed(resource) => node.inventory.insert(resource, amount),
                CanonicalSlot::Tag(tag) => node.buffer_by_tag.insert(tag, amount),
            };
        }
        info!(target: "studio_plot", "refinery_attack seed site={} each={amount}", planned.site_id.0);
    });
    app.add_systems(
        PostUpdate,
        attack
            .run_if(in_state(BaseState::Simulation))
            .run_if(studio_plot_active),
    );
    if std::env::var("RUST_ENGINE_REFINERY_ATTACK").as_deref() == Ok("heat") {
        app.init_resource::<HeldHot>()
            .add_systems(PostUpdate, hold_hot.after(attack).run_if(in_state(BaseState::Simulation)).run_if(studio_plot_active));
    }
    if let Some(engines) = std::env::var("RUST_ENGINE_REFINERY_ATTACK_ENGINES").ok().and_then(|n| n.parse::<u8>().ok()) {
        app.add_systems(
            PostUpdate,
            (build_fire_station, move |spills: Res<ContentsSpillBook>, mut sent: Local<bool>, mut calls: MessageWriter<FireDispatchRequest>| {
                let Some(spill) = spills.spills.first().filter(|_| !*sent) else { return };
                *sent = true;
                calls.write(FireDispatchRequest::Send { owner: OwnerId::PLAYER, tile: spill.tile.to_array(), radius_m: CALL_RADIUS_M, engines });
            })
                .run_if(in_state(BaseState::Simulation))
                .run_if(studio_plot_active),
        );
    }
    if std::env::var("RUST_ENGINE_REFINERY_ATTACK_LOSE").is_ok() {
        app.add_systems(PostUpdate, lose_vehicles.run_if(in_state(BaseState::Simulation)).run_if(studio_plot_active));
    }
    if std::env::var("RUST_ENGINE_REFINERY_ATTACK_SELECT").is_ok() {
        app.add_systems(PostUpdate, select_target.run_if(in_state(BaseState::Simulation)).run_if(studio_plot_active));
    }
}

fn build_fire_station(
    plot: Res<StudioPlotScene>,
    roads: Res<CorridorNetwork>,
    mut plans: ResMut<ConstructionPlanQueue>,
    mut commands: Commands,
    mut commit: MessageWriter<CommitConstructionSiteEvent>,
    mut panel: ResMut<EmergencyPanelState>,
    mut lines: MessageWriter<PowerLineRequest>,
    mut step: Local<u8>,
) {
    if !plot.sites_seeded || *step > 1 {
        return;
    }
    *step += 1;
    // The station first: the road's supply yard then keeps clear of it.
    if *step == 1 {
        panel.open = true;
        commit.write(station(commands.spawn_empty().id()));
        // Power from the plot's gas turbine, end points just inside both buildings.
        lines.write(PowerLineRequest {
            owner_slot: 0,
            points_m: vec![Vec2::new(751.5, 360.0), TURBINE_M],
            voltage: crate::infrastructure::VoltageClass::High,
            source: PowerLineSource::Prebuilt,
        });
        return;
    }
    let kind = CorridorToolKind::Road(RoadTier::Paved);
    let path = [Vec2::new(18.5, ROAD_ROW), Vec2::new(56.5, ROAD_ROW)];
    let map = UVec2::splat(crate::scenario::studio_plot::plot_side());
    let checks = check_corridor_path(&path, kind, &|_| 0.0, &|_| 0.0, &roads, map);
    let queued = commit_corridor_path(&checks, kind, &mut plans);
    info!(target: "studio_plot", "refinery_attack road: {queued} of {} stretches", checks.len());
}

fn station(owner: Entity) -> CommitConstructionSiteEvent {
    CommitConstructionSiteEvent {
        site_id: SiteId::UNASSIGNED,
        owner,
        archetype: crate::strategic::SiteArchetype::Factory,
        origin: STATION,
        footprint: FootprintTiles { width: 3, depth: 2 },
        layer: LayerType::Surface,
        catalog_id: Some(FIRE_STATION_CATALOG_ID.into()),
        placement: None,
        start_built: true,
        package_revision: 0,
        recall_from: None,
        recall_reason: None,
        equipment_state: None,
    }
}

/// The first engine is lost on the open road, and the second while it squeezes past the first.
fn lose_vehicles(mut res: ResMut<crate::economy::logistics::orders::LogisticsOrderSimRes>, mut lost: Local<u8>) {
    let at_x = 40.5 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let there = |v: &crate::economy::logistics::orders::Vehicle| {
        let trip = v.road_trip.as_ref()?;
        let way = crate::economy::logistics::orders::wrecks::trip_way(trip)?;
        let at = Vec2::from(trip.confirmed_pose_m());
        let squeezing = res.sim.road_wrecks.lane_m(at, way) < -2.0;
        ((at.x - at_x).abs() < 16.0 && squeezing == (*lost == 1)).then_some(v.id)
    };
    if *lost < 2 {
        if let Some(id) = res.sim.vehicles.values().find_map(there) {
            res.sim.apply_vehicle_blast_losses(&[id]);
            *lost += 1;
            info!(target: "studio_plot", "refinery_attack lost vehicle={} narrows={:?}", id.0, res.sim.road_wrecks.narrows);
        }
    }
}

fn hold_hot(mut held: ResMut<HeldHot>, mut book: ResMut<EquipmentHeatBook>, sites: Query<(&ConstructionSite, &StudioEquipmentState)>) {
    held.0.retain(|((site_id, tank), _)| {
        sites.iter().any(|(site, equipment)| site.site_id == *site_id && !equipment.containment_breached(tank))
    });
    book.units.extend(held.0.iter().cloned());
}

fn select_target(
    plot: Res<StudioPlotScene>,
    sites: Query<(Entity, &PlannedSite)>,
    mut focus: ResMut<crate::gui::HudLogisticsFocus>,
) {
    let target = sites.iter().find(|(_, planned)| is_target(&plot, planned)).map(|(entity, _)| entity);
    if target.is_some() && focus.tracked_entity != target {
        focus.tracked_entity = target;
    }
}

fn struck_slots() -> Vec<CanonicalSlot> {
    let fuels = std::env::var("RUST_ENGINE_REFINERY_ATTACK_FUEL").unwrap_or_else(|_| "Diesel".into());
    if fuels == "all" {
        return PRODUCT_TANK_TAGS.into_iter().chain(["Oil"]).map(canonical_slot_from_tag).collect();
    }
    fuels.split(',').map(canonical_slot_from_tag).collect()
}

fn is_target(plot: &StudioPlotScene, planned: &PlannedSite) -> bool {
    plot.sites_seeded
        && plot.catalog_id.as_deref() == Some(DESIGN)
        && planned.catalog_id.as_deref().map(studio_package_id) == Some(DESIGN)
        && plot
            .placements
            .iter()
            .any(|row| row.slot == "built" && row.origin == [planned.origin.x, planned.origin.z])
}

#[derive(Default)]
struct Shot {
    frame: u32,
    /// The struck site and each tank with the slot it held.
    target: Option<(Entity, Vec<(CanonicalSlot, String)>)>,
    breached: usize,
    waiting: Option<&'static str>,
}

impl Shot {
    /// Log each reason the strike is held back once.
    fn wait(&mut self, frame: u32, why: &'static str) {
        if self.waiting != Some(why) {
            warn!(target: "studio_plot", "refinery_attack held frame={frame}: {why}");
            self.waiting = Some(why);
        }
    }
}

fn attack(
    mut shot: Local<Shot>,
    plot: Res<StudioPlotScene>,
    registry: Res<BuildingDefinitionRegistry>,
    sites: Query<(
        Entity,
        &PlannedSite,
        &ConstructionSite,
        &StudioEquipmentState,
        &ResourceFlowNode,
    )>,
    book: Res<PlantContentsBook>,
    spills: Res<ContentsSpillBook>,
    calls: Res<crate::systems::fire::fire_department::FireDepartmentBook>,
    clock: Res<SimStepClock>,
    mut queue: ResMut<BlastIntentQueue>,
    mut held: Option<ResMut<HeldHot>>,
) {
    shot.frame += 1;
    let frame = shot.frame;
    if frame < STRIKE_FRAME {
        return;
    }
    if let Some((entity, tanks)) = &shot.target {
        let Ok((_, _, site, equipment, node)) = sites.get(*entity) else {
            return;
        };
        let breached = tanks.iter().filter(|(_, tank)| equipment.containment_breached(tank)).count();
        if breached == shot.breached && !frame.is_multiple_of(200) {
            return;
        }
        for (slot, tank) in tanks {
            info!(target: "studio_plot",
                "refinery_attack frame={frame} tick={} tank={tank} slot={slot:?} health={} breached={} stock={}",
                clock.steps, equipment.health(tank).unwrap_or_default(), equipment.containment_breached(tank),
                node_slot_amount(node, slot));
        }
        let hurt: Vec<_> = equipment.instances().filter(|(_, health)| *health < 1000).collect();
        info!(target: "studio_plot", "refinery_attack frame={frame} hurt={hurt:?}");
        info!(target: "studio_plot", "refinery_attack frame={frame} calls={:?}", calls.calls);
        for s in spills.spills.iter().filter(|s| s.site_id == site.site_id) {
            info!(target: "studio_plot", "refinery_attack frame={frame} spill fuel={:?} tile={} remaining={:.1} consumed={:.1} fire_secs={:.0}",
                s.fuel, s.tile, s.remaining, s.consumed, s.fire_secs);
        }
        shot.breached = breached;
        return;
    }
    let Some((entity, planned, site, equipment, _)) = sites
        .iter()
        .find(|(_, planned, _, _, _)| is_target(&plot, planned))
    else {
        if frame == STRIKE_FRAME {
            warn!(target: "studio_plot", "refinery_attack waiting for the built successor and its stock node");
        }
        return;
    };
    if clock.due == 0 {
        return;
    }
    if site.phase != SiteConstructionPhase::Operational {
        shot.wait(frame, "the site is not operational");
        return;
    }
    let rects = site_unit_rects(planned, &registry, registry.equipment_specs(), None);
    let mut struck = Vec::new();
    for slot in struck_slots() {
        let Some((held, allocated)) = book
            .slots
            .get(&(site.site_id, slot.clone()))
            .and_then(|balance| balance.compartments.first_key_value())
        else {
            shot.wait(frame, "no tank holds a product under test");
            return;
        };
        let Some((tank, piece, lo, hi)) = rects.iter().find(|(id, _, _, _)| *id == held.0) else {
            shot.wait(frame, "a tank under test is not placed");
            return;
        };
        let unit = HotUnit {
            piece_id: piece.clone(),
            centre_m: (*lo + *hi) * 0.5,
            half_m: (*hi - *lo) * 0.5,
            temp_c: HELD_AT_C,
            exposure: 1.0,
            weak_from_c: weak_from_c(Some(SpillFuel::from_slot(&slot))),
        };
        struck.push((slot, tank.clone(), unit, *allocated));
    }
    for (slot, tank, unit, allocated) in &struck {
        let center = unit.centre_m;
        info!(target: "studio_plot",
            "refinery_attack launch frame={frame} tick={} site={} slot={slot:?} tank={tank} centre_m={center:?} health={:?} allocated={allocated}",
            clock.steps, site.site_id, equipment.health(tank));
        if let Some(held) = held.as_mut() {
            held.0.push(((site.site_id, tank.clone()), unit.clone()));
            continue;
        }
        queue.enqueue(BlastIntent {
            center_xz: center,
            radius_m: 6.0,
            damage: 1.0,
            penetration_m: 0.0,
            source_flight: 1,
        });
    }
    shot.target = Some((entity, struck.into_iter().map(|(slot, tank, _, _)| (slot, tank)).collect()));
}
