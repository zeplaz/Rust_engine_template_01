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
        .init_resource::<crate::entities::production::power::PowerRatings>()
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
        package_revision: 0,
        recall_from: None,
        recall_reason: None,
        equipment_state: None,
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
    let subs = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::SUBSTATION_CATALOG));
    let yards = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::TRANSFORMER_CATALOG));
    let plant = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some("utilities_coal_plant"))[0];
    let log = app.world().resource::<PowerGridBuildLog>().clone();
    assert!(!subs.is_empty() && subs.len() <= 2, "seed {seed}: substations: {}", subs.len());
    // 10 MVA transformers (PG-18): a town needs one per ~8 MW of LV load, never more than one per load.
    assert!(!yards.is_empty() && yards.len() <= loads.len(), "seed {seed}: transformers {} for {} loads", yards.len(), loads.len());
    assert!(log.links_prebuilt as usize >= loads.len() + 2, "seed {seed}: HV + MV feeders + a drop per load: {log:?}");
    assert!(log.length_m.iter().all(|m| *m > 0.0), "LV, MV and HV laid: {log:?}");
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

    // Strike a town's transformer: that town goes dark (and its production stops), the rest stays lit.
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
    let registry = load_building_definitions_from_dir(default_buildings_dir());
    let xfmr_mva = registry
        .get(super::grid_builders::TRANSFORMER_CATALOG)
        .map(|d| d.transfer_capacity_mva)
        .filter(|m| *m > 0.0)
        .unwrap_or(10.0);
    let mut dark = 0;
    for &l in &loads {
        let lp = app.world().get::<PlannedSite>(l).unwrap();
        let c = super::grid_builders::site_box_m(0, lp.origin, lp.footprint).centre();
        // Loads too big for a transformer take an MV drop from the substation: a struck
        // transformer does not reach them.
        if let super::grid_builders::SiteGridRole::Load(mw) =
            super::grid_builders::site_grid_role(Some(&registry), lp.catalog_id.as_deref(), lp.archetype)
        {
            if super::hookup::drop_voltage_for_load(mw, xfmr_mva) != crate::infrastructure::VoltageClass::Low {
                assert_eq!(served(&app, l), 1.0, "seed {seed}: MV-fed load stays lit");
                continue;
            }
        }
        // A load hangs off its nearest transformer (how the planner assigns drops).
        let own = (0..boxes.len()).min_by(|&i, &j| boxes[i].distance(c).total_cmp(&boxes[j].distance(c))).unwrap();
        if own == 0 {
            assert_eq!(served(&app, l), 0.0, "seed {seed}: behind the struck transformer");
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
            assert_eq!((i.power, i.power_state, i.grid_fed), (0.0, PowerState::Disconnected, false), "no line, no power");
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
    clock.due = 40;
}

#[test]
fn ai_faction_grows_its_grid_as_it_builds() {
    use crate::ai::faction::{FactionAiController, FactionDoctrine};
    let mut app = app(false);
    app.init_resource::<crate::ai::faction::power::PlantSpotMemory>();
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
    // A decision every 3 updates (120 steps): plant, transformer, substation, HV, MV, two drops,
    // then start-up.
    for _ in 0..100 {
        app.update();
    }
    // Nobody here makes coal, so the plant is the one that needs no fuel.
    let plants = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some("solar_field_pv"));
    let subs = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::SUBSTATION_CATALOG));
    let xfmrs = sites_with(&mut app, |p| p.catalog_id.as_deref() == Some(super::grid_builders::TRANSFORMER_CATALOG));
    // 10 MVA transformers (PG-18): the steel mill alone fills one, so the oil well may get its own —
    // but never more than one per load, and no extra yard on later planning passes.
    assert_eq!((plants.len(), subs.len()), (1, 1), "one plant and substation, built once");
    assert!((1..=2).contains(&xfmrs.len()), "transformers built once, at most one per load: {}", xfmrs.len());
    let log = app.world().resource::<PowerGridBuildLog>().clone();
    // Detours around footprints split one request into several graph edges / works bills.
    assert_eq!(log.requests as usize, 3 + xfmrs.len(), "HV + an MV feeder per transformer + two LV drops: {log:?}");
    assert!(log.links_ai >= 4, "routed feeders/drops may tee into more edges: {log:?}");
    let works = app.world().resource::<PowerLineWorksBook>();
    assert_eq!(works.works.len(), log.links_ai as usize, "each AI edge is billed: {log:?}");
    assert!(works.works.values().all(|w| w.owner.0 == 1));
    let site_owner = app.world().get::<ConstructionSite>(plants[0]).unwrap().owner;
    assert_eq!(site_owner, ai);
    // A field that is still starting up feeds about a third of its output, less than this town draws.
    let running = |app: &App| {
        app.world().get::<PowerPlant>(plants[0]).is_some_and(|p| p.status == crate::entities::types::e_flagz::OperationalStatus::Operational)
    };
    for _ in 0..1_000 {
        if running(&app) {
            break;
        }
        app.update();
    }
    assert!(running(&app), "the plant starts up");
    for _ in 0..5 {
        app.update();
    }
    for l in loads {
        assert_eq!(served(&app, l), 1.0);
        let i = app.world().get::<FacilityInputs>(l).cloned();
        if let Some(i) = i {
            assert!(i.grid_fed && i.power == 1.0, "{i:?}");
        }
    }
    let _ = TILE_METRES_GAMEPLAY;
}

fn blast(app: &mut App, centre: Vec2, radius_m: f32) {
    let mut craters = app.world_mut().resource_mut::<BlastCraterBook>();
    craters.blasts_applied += 1;
    let seq = craters.blasts_applied;
    craters.recent.push((seq, centre, radius_m, 500.0));
}

fn site_centre(app: &App, e: Entity) -> Vec2 {
    let p = app.world().get::<PlannedSite>(e).unwrap();
    super::grid_builders::site_box_m(0, p.origin, p.footprint).centre()
}

fn island_of(app: &App, e: Entity) -> Option<u32> {
    app.world().resource::<PowerFlowBook>().building(e).and_then(|b| b.island)
}

/// PG-11: the town scenario file itself (two factions, a town each, wired at map start), its
/// stages replayed on the grid systems: separate grids → interconnector → AI plant lost (its town
/// rides the tie) → player town transformers lost (that town drops out, the AI town stays lit).
#[test]
fn power_town_scenario_two_factions_islands_follow_tie_and_strikes() {
    use bevy::ecs::system::RunSystemOnce;
    use crate::ai::faction::{FactionAiController, FactionDoctrine, LocalPlayerOwner};
    use crate::scenario::scenario_map::{apply_scenario_map_initial_sites, commit_scenario_faction_sites_system};
    use crate::scenario::scenario_steps::ScenarioStep;
    use crate::scenario::script_host::EngineScriptHost;

    let text = std::fs::read_to_string("assets/scenarios/tests/dam_valley_power_town.scenario.ron").expect("town scenario");
    let file: crate::scenario::ScenarioFileV1 = ron::from_str(&text).expect("town scenario parses");
    let map = file.map.expect("map block");
    assert!(map.prebuilt_power_grid);

    let mut app = app(true);
    app.init_resource::<EngineScriptHost>().add_systems(
        Update,
        (
            commit_scenario_faction_sites_system.before(crate::strategic::commit_construction_site_system),
            crate::scenario::tie_grids::run_tie_grids_step_system.before(super::request::apply_power_line_requests_system),
            finish_builds.after(crate::strategic::commit_construction_site_system),
        ),
    );
    let ai = app
        .world_mut()
        .spawn((FactionAiController::new(1, FactionDoctrine::default()), crate::economy::logistics::orders::FactionSlot(1)))
        .id();
    app.world_mut()
        .run_system_once(move |mut c: Commands, mut w: MessageWriter<CommitConstructionSiteEvent>| {
            apply_scenario_map_initial_sites(&map, &mut c, &mut w);
        })
        .expect("apply map");
    let player = app.world().resource::<LocalPlayerOwner>().0.expect("player owner");
    for _ in 0..60 {
        app.update();
    }

    let owned = |app: &mut App, owner: Entity, catalog: &str| -> Vec<Entity> {
        let mut q = app.world_mut().query::<(Entity, &PlannedSite, &ConstructionSite)>();
        q.iter(app.world())
            .filter(|(_, p, s)| s.owner == owner && p.catalog_id.as_deref() == Some(catalog))
            .map(|(e, ..)| e)
            .collect()
    };
    let registry = load_building_definitions_from_dir(default_buildings_dir());
    let loads_of = |app: &mut App, owner: Entity| -> Vec<Entity> {
        let mut q = app.world_mut().query::<(Entity, &PlannedSite, &ConstructionSite)>();
        q.iter(app.world())
            .filter(|(_, p, s)| {
                s.owner == owner
                    && matches!(
                        super::grid_builders::site_grid_role(Some(&registry), p.catalog_id.as_deref(), p.archetype),
                        super::grid_builders::SiteGridRole::Load(_)
                    )
            })
            .map(|(e, ..)| e)
            .collect()
    };
    let (sub, xfmr) = (super::grid_builders::SUBSTATION_CATALOG, super::grid_builders::TRANSFORMER_CATALOG);
    let player_loads = loads_of(&mut app, player);
    let ai_loads = loads_of(&mut app, ai);
    assert!(player_loads.len() >= 12 && ai_loads.len() >= 12, "two mid-size towns: {} / {}", player_loads.len(), ai_loads.len());
    for (who, owner) in [("player", player), ("ai", ai)] {
        assert!(!owned(&mut app, owner, sub).is_empty(), "{who}: a substation");
        assert!(!owned(&mut app, owner, xfmr).is_empty(), "{who}: a distribution transformer");
    }
    let log = app.world().resource::<PowerGridBuildLog>().clone();
    assert!(log.length_m.iter().all(|m| *m > 0.0), "LV, MV and HV laid: {log:?}");

    // P0: one island per faction, every building fully served.
    let player_plant = owned(&mut app, player, "utilities_coal_plant")[0];
    let ai_plant = owned(&mut app, ai, "utilities_coal_plant")[0];
    let (pi, ai_i) = (island_of(&app, player_plant).expect("player plant on a grid"), island_of(&app, ai_plant).expect("ai plant on a grid"));
    assert_ne!(pi, ai_i, "P0: separate grids");
    let gas_plant = owned(&mut app, player, "gas_turbine_cc")[0];
    assert_eq!(island_of(&app, gas_plant), Some(pi), "P0: every plant of a faction is tied into its grid");
    let unserved: Vec<String> = player_loads
        .iter()
        .chain(&ai_loads)
        .filter(|&&l| served(&app, l) < 1.0)
        .map(|&l| {
            let p = app.world().get::<PlannedSite>(l).unwrap();
            let b = app.world().resource::<PowerFlowBook>().building(l).cloned();
            format!("{:?} @({},{}) flow={b:?}", p.catalog_id, p.origin.x, p.origin.z)
        })
        .collect();
    assert!(unserved.is_empty(), "P0: every building served: {unserved:#?}");
    // P0 at map-start load: no yard over its rating (a big mill on a 10 MVA transformer tripped it).
    let over: Vec<_> = app
        .world()
        .resource::<PowerFlowBook>()
        .yard_loading
        .iter()
        .filter(|(_, l)| l.overloaded())
        .map(|(e, l)| {
            let p = app.world().get::<PlannedSite>(*e);
            let at = p.map(|p| (p.catalog_id.clone(), p.origin.x, p.origin.z));
            format!("{e:?} {at:?} {l:?}")
        })
        .collect();
    if !over.is_empty() {
        let keys: std::collections::HashMap<u64, String> = app
            .world()
            .resource::<crate::infrastructure::utility::UtilityGraph>()
            .nodes
            .iter()
            .map(|n| (n.id, n.key.clone()))
            .collect();
        let key = |id: u64| keys.get(&id).cloned().unwrap_or_default();
        for e in &app.world().resource::<crate::infrastructure::utility::UtilityGraph>().power_edges {
            eprintln!("edge {:?} link {} {} -> {}", e.voltage, e.link_id, key(e.from), key(e.to));
        }
        let attach_map = app.world().resource::<PowerAttachBook>().attach.clone();
        let flow_b = app.world().resource::<PowerFlowBook>().buildings.clone();
        let mut q = app.world_mut().query::<(Entity, &PlannedSite)>();
        for (e, p) in q.iter(app.world()) {
            let nodes: Vec<String> = attach_map.get(&e).into_iter().flatten().map(|id| key(*id)).collect();
            let mw = flow_b.get(&e).map(|b| (b.demand_mw, b.served_mw));
            eprintln!("site {e:?} {:?} ({},{}) attach {nodes:?} mw {mw:?}", p.catalog_id, p.origin.x, p.origin.z);
        }
    }
    assert!(over.is_empty(), "P0: no overloaded yard: {over:#?}");

    // P1: interconnector → one island.
    let prebuilt_before = app.world().resource::<PowerGridBuildLog>().links_prebuilt;
    app.world_mut()
        .resource_mut::<EngineScriptHost>()
        .pending_steps
        .push_back(ScenarioStep::TieGrids {
            slot_a: 0,
            slot_b: 1,
            stand_built: true,
            normally_open: false,
        });
    for _ in 0..10 {
        app.update();
    }
    assert!(app.world().resource::<EngineScriptHost>().pending_steps.is_empty(), "tie requested");
    assert!(
        app.world().resource::<PowerGridBuildLog>().links_prebuilt > prebuilt_before,
        "stand-built tie adds a prebuilt link",
    );
    let why = {
        let gas = owned(&mut app, player, "gas_turbine_cc")[0];
        let all_subs: Vec<Entity> = [player, ai].into_iter().flat_map(|o| owned(&mut app, o, sub)).collect();
        let mut subs = Vec::new();
        for owner in [player, ai] {
            for s in owned(&mut app, owner, sub) {
                let c = site_centre(&app, s);
                let p = app.world().get::<PlannedSite>(s).unwrap();
                let g = app.world().resource::<crate::infrastructure::utility::graph::UtilityGraph>();
                let ids = app.world().resource::<PowerAttachBook>().attach.get(&s).cloned().unwrap_or_default();
                let keys: Vec<_> = ids.iter().filter_map(|id| g.nodes.iter().find(|n| n.id == *id).map(|n| n.key.clone())).collect();
                let fp = app.world().get::<crate::strategic::SiteFootprint>(s).map(|f| (f.tiles.first().copied(), f.tiles.last().copied()));
                subs.push(format!(
                    "{owner:?} sub {s:?} @({},{}) {}x{} centre {c} attach={keys:?} fp={fp:?}",
                    p.origin.x, p.origin.z, p.footprint.width, p.footprint.depth
                ));
            }
        }
        let g = app.world().resource::<crate::infrastructure::utility::graph::UtilityGraph>();
        let key = |id: u64| g.nodes.iter().find(|n| n.id == id).map(|n| n.key.clone());
        let tie: Vec<_> = g.power_edges.iter().rev().take(3).map(|e| (e.link_id, e.voltage, key(e.from), key(e.to))).collect();
        let attach = app.world().resource::<PowerAttachBook>();
        let buses: Vec<_> = attach.buses.iter().map(|b| (b.owner, b.node_ids.len())).collect();
        let flow = app.world().resource::<PowerFlowBook>();
        let isl = |e: Entity| attach.attach.get(&e).map(|ids| ids.iter().map(|i| flow.island_of_node.get(i).copied()).collect::<Vec<_>>());
        let islands = format!(
            "coal={:?} gas={:?} ai_plant={:?} subs={:?}",
            isl(player_plant),
            isl(gas),
            isl(ai_plant),
            all_subs.iter().map(|&s| isl(s)).collect::<Vec<_>>()
        );
        format!("tie={tie:?}\nsubs={subs:#?}\nbuses={buses:?}\nblocked={:?}\n{islands}", attach.blocked_links)
    };
    assert_eq!(island_of(&app, player_plant), island_of(&app, ai_plant), "P1: tied into one grid\n{why}");

    // P2: the AI plant is lost (stand-in for the strike demolishing its site; demolition is not
    // in this app). Its town rides the tie on the player's plants.
    app.world_mut().despawn(ai_plant);
    for _ in 0..5 {
        app.update();
    }
    for &l in &ai_loads {
        assert_eq!(served(&app, l), 1.0, "P2: AI town fed over the tie: {l:?}");
        assert_eq!(island_of(&app, l), island_of(&app, player_plant), "P2: AI town on the player's grid");
    }

    // P3: the player town's transformers are struck; that town drops out, the AI town stays lit.
    for x in owned(&mut app, player, xfmr) {
        let c = site_centre(&app, x);
        blast(&mut app, c, 25.0);
    }
    for _ in 0..5 {
        app.update();
    }
    let dark = player_loads.iter().filter(|&&l| served(&app, l) == 0.0).count();
    assert!(dark >= 10, "P3: the player town is dark: {dark}/{}", player_loads.len());
    for &l in &ai_loads {
        assert_eq!(served(&app, l), 1.0, "P3: AI town still lit: {l:?}");
    }
}
