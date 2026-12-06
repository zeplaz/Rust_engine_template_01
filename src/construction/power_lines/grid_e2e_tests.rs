//! Grids built by the game, end to end through production systems: site commit funnel →
//! activation → hookup planner (prebuilt layer / AI brain) → line commit → graph registration →
//! attach book → flow → plant dispatch → plant output → facility inputs.
//!
//! - `prebuilt_grid_powers_map_start_industry_*`: a seeded map-start layout (one plant, two
//!   towns of industry) with the prebuilt layer on: every load ends on one live island with the
//!   plant, fully served and grid-fed; a strike on a town's substation starves that town only.
//! - `fresh_map_lays_no_grid`: the same layout with the layer off: no lines, nothing limited.
//! - `ai_faction_grows_its_grid_as_it_builds`: an AI faction with two power-drawing buildings
//!   commits a plant, then a substation, HV feeder and LV drops, one step per decision; once its
//!   builders finish (stand-in: phases and works completed by the test), its plants are powered.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use crate::construction::{
    default_buildings_dir, load_building_definitions_from_dir, BlastCraterBook, PowerGridBuildLog,
    PowerLineRequest, PowerLineWorksBook, PowerNodeDamageBook, PrebuiltInfrastructure,
};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::facility_inputs::{FacilityInputs, PowerState};
use crate::entities::production::power::{PlantDefinitionRegistry, PlantStartBook, PowerFlowBook, PowerPlant};
use crate::entities::types::OperationalStatus;
use crate::infrastructure::utility::graph::{hydrate_utility_graph_from_snapshot, UtilityNetworkSnapshotResource};
use crate::infrastructure::{PowerAttachBook, UtilityNetworkSnapshot};
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType, PlannedSite,
    SiteArchetype, SiteConstructionBook, SiteConstructionPhase, SiteId, SiteIdIssuer,
};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const LOAD_CATALOGS: [&str; 3] = ["industrial_steel_mill", "industrial_oil_well", "concrete_mixer_plant"];

fn app(prebuilt: bool) -> App {
    let snap = UtilityNetworkSnapshot {
        schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
        nodes: vec![],
        edges: vec![],
        power_lines: vec![],
        water_pipes: vec![],
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        // One update = one sim minute, so plant start-ups (15 min for coal) play out.
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(60)))
        .insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
        .init_resource::<PlantDefinitionRegistry>()
        .init_resource::<SiteConstructionBook>()
        .init_resource::<SiteIdIssuer>()
        .insert_resource(hydrate_utility_graph_from_snapshot(&snap))
        .insert_resource(UtilityNetworkSnapshotResource(snap))
        .insert_resource(PrebuiltInfrastructure { power: prebuilt })
        .init_resource::<PowerLineWorksBook>()
        .init_resource::<PowerGridBuildLog>()
        .init_resource::<PowerNodeDamageBook>()
        .init_resource::<BlastCraterBook>()
        .init_resource::<PowerAttachBook>()
        .init_resource::<PowerFlowBook>()
        .init_resource::<PlantStartBook>()
        .add_message::<CommitConstructionSiteEvent>()
        .add_message::<PowerLineRequest>()
        .add_systems(
            Update,
            (
                crate::strategic::commit_construction_site_system,
                crate::economy::site_placement::ensure_site_world_transform_system,
                crate::economy::activation::activate_industrial_facilities_system,
                crate::economy::resource_flow::register_resource_flow_nodes_system,
                super::grid_builders::lay_prebuilt_power_grid_system,
                super::request::apply_power_line_requests_system,
                crate::construction::register_utility_buildings_on_graph_system,
                crate::construction::register_power_nodes_from_graph_system,
                crate::construction::power_node_blast_damage_system,
                crate::infrastructure::publish_power_attach_book_system,
                crate::infrastructure::sync_utility_connection_power_system,
                crate::entities::production::power::compute_power_flow_system,
                crate::entities::production::power::dispatch_power_plants_system,
                crate::entities::production::power::systems::update_power_output_system,
                crate::economy::facility_inputs::update_facility_inputs_system,
            )
                .chain(),
        );
    app.world_mut().resource_mut::<Time<Virtual>>().set_max_delta(Duration::from_secs(120));
    app
}

fn commit(app: &mut App, owner: Entity, archetype: SiteArchetype, catalog: &str, origin: UVec2, size: UVec2, built: bool) {
    app.world_mut().write_message(CommitConstructionSiteEvent {
        site_id: SiteId::UNASSIGNED,
        owner,
        archetype,
        origin: BuildSiteTile { x: origin.x, z: origin.y },
        footprint: FootprintTiles { width: size.x, depth: size.y },
        layer: LayerType::Surface,
        catalog_id: Some(catalog.into()),
        placement: None,
        start_built: built,
    });
}

/// Seeded map-start layout on a 512-tile map: a plant and two towns of 2–3 industrial sites,
/// each town 60–140 tiles from the plant in a seeded direction.
fn generate_layout(app: &mut App, owner: Entity, seed: u64) {
    let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut next = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f32) / ((1u64 << 31) as f32)
    };
    let plant = UVec2::new(200 + (next() * 100.0) as u32, 200 + (next() * 100.0) as u32);
    commit(app, owner, SiteArchetype::PowerPlant, "utilities_coal_plant", plant, UVec2::new(4, 4), true);
    let base = next() * std::f32::consts::TAU;
    for town in 0..2 {
        let a = base + town as f32 * std::f32::consts::PI * (0.6 + next() * 0.6);
        let r = 60.0 + next() * 80.0;
        let centre = plant.as_vec2() + Vec2::from_angle(a) * r;
        let n = 2 + (next() * 2.0) as usize;
        for i in 0..n {
            let o = centre + Vec2::new(i as f32 * 6.0, (i % 2) as f32 * 6.0);
            let catalog = LOAD_CATALOGS[(i + town) % LOAD_CATALOGS.len()];
            commit(app, owner, SiteArchetype::Factory, catalog, o.max(Vec2::splat(4.0)).as_uvec2(), UVec2::new(3, 3), true);
        }
    }
}

fn sites_with(app: &mut App, pred: impl Fn(&PlannedSite) -> bool) -> Vec<Entity> {
    let mut q = app.world_mut().query::<(Entity, &PlannedSite)>();
    q.iter(app.world()).filter(|(_, p)| pred(p)).map(|(e, _)| e).collect()
}

fn is_load(p: &PlannedSite) -> bool {
    p.catalog_id.as_deref().is_some_and(|c| LOAD_CATALOGS.contains(&c))
}

fn served(app: &App, e: Entity) -> f32 {
    app.world().resource::<PowerFlowBook>().building(e).map_or(0.0, |b| b.served_ratio())
}

fn prebuilt_grid_on_seed(seed: u64) {
    let mut app = app(true);
    let owner = app.world_mut().spawn(Name::new("MapOwner")).id();
    generate_layout(&mut app, owner, seed);
    for _ in 0..40 {
        app.update();
    }
    let loads = sites_with(&mut app, is_load);
    let yards = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::SUBSTATION_CATALOG));
    let plant = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some("utilities_coal_plant"))[0];
    let log = app.world().resource::<PowerGridBuildLog>().clone();
    assert!(!yards.is_empty() && yards.len() <= 2, "seed {seed}: one substation per town: {}", yards.len());
    assert!(log.links_prebuilt as usize >= loads.len() + 1, "seed {seed}: HV feeder(s) + a drop per load: {log:?}");
    assert!(log.length_m[2] > 0.0 && log.length_m[0] > 0.0, "HV and LV laid: {log:?}");
    assert_eq!(app.world().resource::<PowerLineWorksBook>().works.len(), 0, "prebuilt lines carry no bill");

    // Plant dispatched and generating; every load on its island, fully served and grid-fed.
    let p = app.world().get::<PowerPlant>(plant).expect("plant activated");
    assert_eq!(p.status, OperationalStatus::Operational, "seed {seed}");
    assert!(p.current_output > 100.0, "seed {seed}: {} MW", p.current_output);
    let flow = app.world().resource::<PowerFlowBook>();
    let island = flow.building(plant).and_then(|b| b.island).expect("plant on a grid");
    for &l in &loads {
        let b = flow.building(l).unwrap_or_else(|| panic!("seed {seed}: load {l:?} not in the flow"));
        assert_eq!(b.island, Some(island), "seed {seed}: one connected grid");
        assert_eq!(served(&app, l), 1.0, "seed {seed}");
    }
    let mut fed = 0;
    for &l in &loads {
        if let Some(i) = app.world().get::<FacilityInputs>(l) {
            assert!(i.grid_fed && i.power == 1.0 && i.power_state == PowerState::Connected, "seed {seed}: {i:?}");
            fed += 1;
        }
    }
    assert!(fed > 0, "seed {seed}: production sees the grid");

    // Strike a substation: its town goes dark (and its production stops), the rest stays lit.
    let yard = yards[0];
    let centre = app.world().get::<Transform>(yard).map(|t| Vec2::new(t.translation.x, t.translation.z)).unwrap();
    {
        let mut craters = app.world_mut().resource_mut::<BlastCraterBook>();
        craters.blasts_applied += 1;
        let seq = craters.blasts_applied;
        craters.recent.push((seq, centre, 25.0, 500.0));
    }
    for _ in 0..3 {
        app.update();
    }
    let boxes: Vec<_> = yards
        .iter()
        .map(|&y| {
            let p = app.world().get::<PlannedSite>(y).unwrap();
            super::grid_builders::site_box_m(0, p.origin, p.footprint)
        })
        .collect();
    let mut dark = 0;
    for &l in &loads {
        let lp = app.world().get::<PlannedSite>(l).unwrap();
        let c = super::grid_builders::site_box_m(0, lp.origin, lp.footprint).centre();
        // A load hangs off its nearest substation (how the planner assigns drops).
        let own = (0..boxes.len()).min_by(|&i, &j| boxes[i].distance(c).total_cmp(&boxes[j].distance(c))).unwrap();
        if own == 0 {
            assert_eq!(served(&app, l), 0.0, "seed {seed}: behind the struck substation");
            if let Some(i) = app.world().get::<FacilityInputs>(l) {
                assert_eq!(i.power, 0.0, "seed {seed}: production starves: {i:?}");
            }
            dark += 1;
        } else {
            assert_eq!(served(&app, l), 1.0, "seed {seed}: the other town stays lit");
        }
    }
    assert!(dark > 0, "seed {seed}");
}

#[test]
fn prebuilt_grid_powers_map_start_industry_on_seeded_layouts() {
    for seed in [1_u64, 1234, 14_046_650_793] {
        prebuilt_grid_on_seed(seed);
    }
}

#[test]
fn fresh_map_lays_no_grid() {
    let mut app = app(false);
    let owner = app.world_mut().spawn(Name::new("MapOwner")).id();
    generate_layout(&mut app, owner, 1234);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(app.world().resource::<UtilityNetworkSnapshotResource>().0.edges.len(), 0);
    assert!(sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::SUBSTATION_CATALOG)).is_empty());
    for l in sites_with(&mut app, is_load) {
        if let Some(i) = app.world().get::<FacilityInputs>(l) {
            assert_eq!((i.power, i.power_state, i.grid_fed), (1.0, PowerState::Unmodelled, false), "off-grid, not limited");
        }
    }
}

/// Stand-in for the faction's builders and trucks: finish every planned site and supply every
/// line's works (the logistics path is tested on its own).
fn finish_builds(mut sites: Query<&mut ConstructionSite>, mut works: ResMut<PowerLineWorksBook>) {
    for mut s in &mut sites {
        if s.phase != SiteConstructionPhase::Operational {
            s.phase = SiteConstructionPhase::Operational;
        }
    }
    for w in works.works.values_mut() {
        for m in &mut w.bill {
            m.delivered = m.needed;
        }
    }
}

fn tick_clock(mut clock: ResMut<crate::systems::sim_control::SimStepClock>) {
    clock.steps += 40;
}

#[test]
fn ai_faction_grows_its_grid_as_it_builds() {
    use crate::ai::faction::{FactionAiController, FactionDoctrine};
    let mut app = app(false);
    app.init_resource::<crate::systems::sim_control::SimStepClock>().add_systems(
        Update,
        (
            tick_clock,
            crate::ai::faction::power::ai_power_grid_system,
            finish_builds,
        )
            .chain()
            .before(crate::strategic::commit_construction_site_system),
    );
    let ai = app
        .world_mut()
        .spawn((FactionAiController::new(1, FactionDoctrine::default()), crate::economy::logistics::orders::FactionSlot(1)))
        .id();
    commit(&mut app, ai, SiteArchetype::Factory, "industrial_steel_mill", UVec2::new(300, 300), UVec2::new(3, 3), true);
    commit(&mut app, ai, SiteArchetype::Factory, "industrial_oil_well", UVec2::new(308, 300), UVec2::new(3, 3), true);
    let loads: Vec<Entity> = {
        app.update();
        sites_with(&mut app, is_load)
    };
    assert_eq!(loads.len(), 2);
    // A decision every 3 updates (120 steps); plant, yard, HV, two drops, then start-up.
    for _ in 0..60 {
        app.update();
    }
    let plants = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(crate::ai::faction::power::AI_PLANT_CATALOG));
    let yards = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::SUBSTATION_CATALOG));
    assert_eq!((plants.len(), yards.len()), (1, 1), "one plant and one substation, built once");
    let log = app.world().resource::<PowerGridBuildLog>().clone();
    assert_eq!(log.links_ai, 3, "HV feeder + two LV drops: {log:?}");
    assert_eq!(app.world().resource::<PowerLineWorksBook>().works.len(), 3, "AI lines are billed");
    assert!(app.world().resource::<PowerLineWorksBook>().works.values().all(|w| w.owner.0 == 1));
    let site_owner = app.world().get::<ConstructionSite>(plants[0]).unwrap().owner;
    assert_eq!(site_owner, ai);
    for l in loads {
        assert_eq!(served(&app, l), 1.0);
        let i = app.world().get::<FacilityInputs>(l).cloned();
        if let Some(i) = i {
            assert!(i.grid_fed && i.power == 1.0, "{i:?}");
        }
    }
    let _ = TILE_METRES_GAMEPLAY;
}
