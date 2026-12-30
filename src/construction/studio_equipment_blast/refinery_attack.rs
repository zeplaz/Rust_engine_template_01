//! Headless integration of the published twin-hydrocracker site, from the
//! construction blast queue through the plant balance to the spill overlay.
use super::*;
use crate::construction::{
    blast::{execute_blast_intents_system, BlastIntent, BlastIntentQueue, BlastProfile},
    building_definitions::{default_buildings_dir, load_building_definitions_from_dir},
    studio_contents_release::enqueue_studio_contents_release_system,
    studio_equipment_state::apply_studio_equipment_requests_system,
};
use crate::economy::{
    activation::BuildingDefinitionRef,
    logistics::orders::plugin::{
        allocate_plant_contents_system, settle_contents_releases_system, LogisticsOrderSimRes,
        LogisticsSiteRegistry, PlantStockMirror,
    },
    resource_flow::{
        canonical_slot_from_tag, flow_node_from_definition, node_slot_amount, AcceptedReleaseInbox,
        CanonicalSlot, ContentsReleaseQueue, PlantContentsBook, ResourceFlowNode,
    },
};
use crate::strategic::{
    BuildSiteTile, ConstructionSite, FootprintTiles, LayerType, SiteArchetype,
    SiteConstructionPhase, SiteFootprint, SiteId,
};
use crate::systems::{
    fire::{
        contents_spill::{
            consume_accepted_releases_system, ContentsSpillBook, SpillFuel,
        },
        entity_exposure::xz_to_world_tile,
        ChunkFireOverlay,
    },
    sim_control::SimStepClock,
};
use crate::terrain::generation::{Chunk, ChunkCellMatrix};

const DESIGN: &str = "industrial_fuel_refinery.tank_farm";
const SIDE: u32 = 32;
const CELLS: usize = (SIDE * SIDE) as usize;
const FUELS: [&str; 5] = ["Diesel", "Gasoline", "JetFuel", "Residue", "Oil"];

/// Fill every tank (or none), hit the one that holds `fuel`, and return its health and body.
fn attack(fuel: &str, loaded: bool) -> (u16, u16) {
    let registry = load_building_definitions_from_dir(default_buildings_dir());
    let def = registry.get(DESIGN).expect("published refinery");
    let mut flow = flow_node_from_definition(def);
    let amount = if loaded { flow.output_buffer_cap } else { 0.0 };
    for tag in FUELS {
        match canonical_slot_from_tag(tag) {
            CanonicalSlot::Typed(resource) => flow.inventory.insert(resource, amount),
            CanonicalSlot::Tag(tag) => flow.buffer_by_tag.insert(tag, amount),
        };
    }
    let origin = BuildSiteTile { x: 2, z: 3 };
    let width = def.footprint.width;
    let planned = PlannedSite {
        site_id: SiteId(5),
        origin,
        footprint: FootprintTiles {
            width,
            depth: def.footprint.depth,
        },
        archetype: SiteArchetype::Factory,
        layer: LayerType::Surface,
        catalog_id: Some(DESIGN.to_owned()),
        placement: None,
    };
    let tiles = def
        .footprint
        .cells
        .iter()
        .enumerate()
        .filter_map(|(i, &occupied)| {
            let i = i as u32;
            (occupied != 0).then(|| {
                IVec2::new(
                    origin.x as i32 + (i % width) as i32,
                    origin.z as i32 + (i / width) as i32,
                )
            })
        })
        .collect();
    let instances = registry.equipment_instances(DESIGN);
    let state = StudioEquipmentState::new(instances);
    let specs = EquipmentSpecBook::load_default();
    let rects = site_unit_rects(&planned, &registry, &specs, None);
    assert_eq!(rects.len(), instances.len(), "all kit footprints resolved");
    let mut app = App::new();
    app.insert_resource(registry)
        .insert_resource(specs)
        .insert_resource(SimStepClock {
            due: 1,
            steps: 1,
            ..default()
        })
        .init_resource::<BlastIntentQueue>()
        .init_resource::<BlastCraterBook>()
        .init_resource::<BlastProfile>()
        .init_resource::<EquipmentComponentsTable>()
        .init_resource::<StudioEquipmentRequestQueue>()
        .init_resource::<PlantContentsBook>()
        .init_resource::<ContentsReleaseQueue>()
        .init_resource::<AcceptedReleaseInbox>()
        .init_resource::<LogisticsSiteRegistry>()
        .init_resource::<LogisticsOrderSimRes>()
        .init_resource::<PlantStockMirror>()
        .init_resource::<ContentsSpillBook>()
        .add_systems(
            Update,
            (
                allocate_plant_contents_system,
                execute_blast_intents_system,
                enqueue_studio_equipment_blast_damage_system,
                apply_studio_equipment_requests_system,
                enqueue_studio_contents_release_system,
                settle_contents_releases_system,
                consume_accepted_releases_system,
            )
                .chain(),
        );
    let site = app
        .world_mut()
        .spawn((
            planned,
            state,
            flow,
            SiteFootprint {
                tiles,
                layer: LayerType::Surface,
            },
            BuildingDefinitionRef {
                catalog_id: DESIGN.to_owned(),
            },
            ConstructionSite {
                site_id: 5,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
        ))
        .id();
    let chunk = app
        .world_mut()
        .spawn((
            Chunk { coord: IVec2::ZERO },
            ChunkCellMatrix::new(UVec2::splat(SIDE)),
            ChunkFireOverlay {
                heat: vec![0.0; CELLS],
                fuel: vec![0.0; CELLS],
                smoke: vec![0.0; CELLS],
                toxic: vec![0.0; CELLS],
                burn_hold: vec![0; CELLS],
            },
        ))
        .id();
    app.update();
    let key = (5, canonical_slot_from_tag(fuel));
    let tanks = &app.world().resource::<PlantContentsBook>().slots[&key].compartments;
    assert_eq!(tanks.len(), 1, "{fuel} has a tank of its own");
    let (id, held) = tanks.first_key_value().map(|(id, held)| (id.clone(), *held)).unwrap();
    assert_eq!(held, amount);
    let (tank, _, lo, hi) = rects.iter().find(|(unit, _, _, _)| *unit == id.0).unwrap();
    let center = (*lo + *hi) * 0.5;
    let tile = xz_to_world_tile(center);
    app.world_mut()
        .resource_mut::<BlastIntentQueue>()
        .enqueue(BlastIntent {
            center_xz: center,
            radius_m: 6.0,
            damage: 1.0,
            penetration_m: 0.0,
            source_flight: 1,
        });
    app.update();
    // The liquid warms to its flash point first.
    for _ in 0..15 {
        if app.world().resource::<ContentsSpillBook>().spills.iter().any(|s| s.consumed <= 0.0) {
            app.update();
        }
    }
    let world = app.world();
    let state = world.get::<StudioEquipmentState>(site).unwrap();
    let health = (
        state.health(tank).unwrap(),
        state.component_health(tank, "Body").unwrap(),
    );
    assert!(state.containment_breached(tank));
    for (id, _, _, _) in &rects {
        if id != tank {
            assert_eq!(state.health(id), Some(1000), "untouched sibling {id}");
        }
    }
    let node = world.get::<ResourceFlowNode>(site).unwrap();
    for tag in FUELS {
        let left = if tag == fuel { 0.0 } else { amount };
        assert_eq!(node_slot_amount(node, &canonical_slot_from_tag(tag)), left, "{tag} after a hit on {fuel}");
    }
    let balance = &world.resource::<PlantContentsBook>().slots[&key];
    assert_eq!(balance.physical, 0.0);
    assert_eq!(balance.compartments[&id], 0.0);
    let spills = &world.resource::<ContentsSpillBook>().spills;
    assert_eq!(spills.len(), usize::from(loaded));
    let i = (tile.y * SIDE as i32 + tile.x) as usize;
    let heat = &world.get::<ChunkFireOverlay>(chunk).unwrap().heat;
    assert_eq!(heat[i] > 0.0, loaded);
    assert_eq!(heat[i + 1], 0.0);
    if let Some(spill) = spills.first() {
        assert_eq!(spill.tile, tile);
        assert_eq!(spill.fuel, SpillFuel::from_slot(&key.1));
        assert!(spill.consumed > 0.0 && spill.consumed < amount);
        assert!((spill.remaining + spill.consumed - amount).abs() < 1e-3);
    }
    eprintln!(
        "{DESIGN} {tank} {fuel}={amount} health={health:?} spill={spills:?} heat={}",
        heat[i]
    );
    // Thin fuel reaches the next tile in a second or two, crude takes far longer.
    let mut neighbour_heated = false;
    for _ in 0..1000 {
        app.update();
        neighbour_heated |= app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[i + 1] > 0.0;
    }
    assert_eq!(neighbour_heated, loaded, "{fuel}");
    let book = app.world().resource::<ContentsSpillBook>();
    assert!(book.spills.is_empty());
    assert_eq!(book.consumed_ids.len(), usize::from(loaded));
    assert_eq!(app.world().resource::<BlastCraterBook>().blasts_applied, 1);
    if loaded {
        repair_refill_and_strike_again(&mut app, site, &key, tank, center);
    }
    health
}

/// New stock stays out of the broken tank, fills the repaired one, and a second hit spills it.
fn repair_refill_and_strike_again(app: &mut App, site: Entity, key: &(u64, CanonicalSlot), tank: &str, center: Vec2) {
    let held = |app: &App| {
        let slot = &app.world().resource::<PlantContentsBook>().slots[key];
        slot.compartments.iter().find(|(id, _)| id.0 == tank).map_or(0.0, |(_, held)| *held)
    };
    let mut node = app.world_mut().get_mut::<ResourceFlowNode>(site).unwrap();
    match &key.1 {
        CanonicalSlot::Typed(resource) => node.inventory.insert(*resource, 10.0),
        CanonicalSlot::Tag(tag) => node.buffer_by_tag.insert(tag.clone(), 10.0),
    };
    app.update();
    assert_eq!(held(app), 0.0, "a broken tank takes nothing");
    app.world_mut().get_mut::<StudioEquipmentState>(site).unwrap().repair(tank, 1000);
    app.update();
    app.update();
    assert_eq!(held(app), 10.0, "a repaired tank refills");
    app.world_mut().resource_mut::<BlastIntentQueue>().enqueue(BlastIntent {
        center_xz: center,
        radius_m: 6.0,
        damage: 1.0,
        penetration_m: 0.0,
        source_flight: 2,
    });
    app.update();
    assert_eq!(held(app), 0.0);
    assert_eq!(app.world().resource::<ContentsSpillBook>().consumed_ids.len(), 2, "the second rupture spills too");
}

#[test]
fn refinery_layout_fuel_attack() {
    for fuel in FUELS {
        assert_eq!(attack(fuel, true), attack(fuel, false), "{fuel}: fill changes the spill, not direct damage");
    }
}
