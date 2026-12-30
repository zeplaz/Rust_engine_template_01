//! Damaged authored storage requests a contents release. Construction never writes stock.

use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::site_addition::{site_instances, SiteEquipmentAdditions};
use super::studio_equipment_blast::site_unit_rects;
use super::studio_equipment_state::StudioEquipmentState;
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::resource_flow::{
    CompartmentId, ContentsReleaseQueue, ContentsReleaseRequest, IncidentId,
    PlantContentsBook, ReleaseRequest,
};
use crate::strategic::{ConstructionSite, PlannedSite, SiteFootprint};
use crate::systems::fire::contents_spill::spill_tile_for_site;
use crate::systems::fire::entity_exposure::{tile_center_world_m, xz_to_world_tile};

/// After equipment condition is applied, a breached tank asks the stock owner to release.
pub fn enqueue_studio_contents_release_system(
    mut queue: ResMut<ContentsReleaseQueue>,
    mut book: ResMut<PlantContentsBook>,
    registry: Res<BuildingDefinitionRegistry>,
    sites: Query<(
        &ConstructionSite,
        &StudioEquipmentState,
        &BuildingDefinitionRef,
        Option<&SiteEquipmentAdditions>,
        Option<&SiteFootprint>,
        Option<&PlannedSite>,
    )>,
) {
    for (site, equipment, def, added, footprint, planned) in &sites {
        let instances = site_instances(registry.equipment_instances(&def.catalog_id), added);
        let rects = planned.map(|planned| {
            site_unit_rects(planned, &registry, registry.equipment_specs(), added)
        });
        for instance in instances {
            let Some(slot) = book.slot_of_tank(site.site_id, &instance.instance_id, &instance.piece_id) else {
                continue;
            };
            if equipment.is_isolated(&instance.instance_id) {
                continue;
            }
            if !equipment.containment_breached(&instance.instance_id) {
                continue;
            }
            let breach = (site.site_id, instance.instance_id.clone());
            if book.breached.contains(&breach) {
                continue;
            }
            if queue.pending.iter().any(|queued| {
                queued.site_id == site.site_id && queued.request.compartment.0 == instance.instance_id
            }) {
                continue;
            }
            let key = (site.site_id, slot.clone());
            if book.blocked.contains(&key) {
                warn!(
                    "contents release rejected: blocked storage at site {} instance {}",
                    site.site_id, instance.instance_id
                );
                continue;
            }
            let Some(balance) = book.slots.get(&key) else {
                warn!(
                    "contents release rejected: missing storage binding for site {} instance {}",
                    site.site_id, instance.instance_id
                );
                continue;
            };
            if balance.generation != 1 {
                warn!(
                    "contents release rejected: stale storage generation at site {} instance {}",
                    site.site_id, instance.instance_id
                );
                continue;
            }
            let compartment = CompartmentId(instance.instance_id.clone());
            let Some(available) = balance.compartments.get(&compartment).copied() else {
                warn!(
                    "contents release rejected: missing compartment {} at site {}",
                    instance.instance_id, site.site_id
                );
                continue;
            };
            let generation = balance.generation;
            if available <= 0.0 {
                continue;
            }
            let sequence = book.take_incident_sequence(site.site_id, &instance.instance_id);
            let centre = rects.as_ref().and_then(|rects| {
                let (_, _, lo, hi) = rects.iter().find(|(id, _, _, _)| id == &instance.instance_id)?;
                Some((*lo + *hi) * 0.5)
            });
            let tile = centre.map(xz_to_world_tile).unwrap_or_else(|| {
                spill_tile_for_site(footprint.map(|f| f.tiles.as_slice()).unwrap_or(&[]), None)
            });
            let place_m = centre.map_or(Vec2::ZERO, |at| at - tile_center_world_m(tile));
            queue.push(ContentsReleaseRequest {
                site_id: site.site_id,
                slot,
                tile,
                place_m,
                request: ReleaseRequest {
                    incident: IncidentId {
                        owner: site.site_id,
                        instance_generation: generation,
                        sequence,
                    },
                    compartment,
                    requested: available,
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::construction::studio_equipment_state::StudioEquipmentInstance;
    use crate::economy::resource_flow::{CanonicalSlot, PlacementState, SlotBalance};
    use crate::entities::types::p_enumz::ResourceType;
    use crate::strategic::{
        BuildSiteTile, CommittedPlacementSnapshot, FootprintTiles, LayerType, SiteArchetype,
        SiteConstructionPhase, SiteId,
    };
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::BTreeMap;

    fn tank() -> StudioEquipmentInstance {
        StudioEquipmentInstance {
            instance_id: "tank".into(),
            piece_id: "product_tank_pen".into(),
            x: 1,
            y: 1,
            turn: 0,
        }
    }

    fn sibling() -> StudioEquipmentInstance {
        StudioEquipmentInstance {
            instance_id: "column".into(),
            piece_id: "cdu_column".into(),
            x: 4,
            y: 1,
            turn: 0,
        }
    }

    fn book_with(site: u64, amount: f32) -> PlantContentsBook {
        let mut book = PlantContentsBook::default();
        book.slots.insert(
            (site, CanonicalSlot::Typed(ResourceType::Diesel)),
            SlotBalance::known(
                site,
                1,
                CanonicalSlot::Typed(ResourceType::Diesel),
                amount,
                BTreeMap::from([(CompartmentId("tank".into()), amount)]),
            )
            .unwrap(),
        );
        book.assigned.insert((site, "tank".into()), CanonicalSlot::Typed(ResourceType::Diesel));
        book
    }

    fn spawn_site(app: &mut App, amount_damage: u16, isolated: bool, turns: u8, mirror: bool) -> Entity {
        let instances = vec![tank(), sibling()];
        let mut state = StudioEquipmentState::new(&instances);
        let rules = crate::construction::studio_equipment_parts::EquipmentComponentsTable::default()
            .piece("product_tank_pen")
            .unwrap()
            .clone();
        if amount_damage > 0 {
            state.apply_component_damage("tank", "Body", amount_damage, &rules);
        }
        if isolated {
            state.set_isolated("tank", true);
        }
        let origin = BuildSiteTile { x: 2, z: 3 };
        app.world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 5,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                state,
                BuildingDefinitionRef { catalog_id: "industrial_fuel_refinery".into() },
                SiteFootprint { tiles: vec![IVec2::new(2, 3)], layer: LayerType::Surface },
                PlannedSite {
                    site_id: SiteId(5),
                    origin,
                    footprint: FootprintTiles { width: 8, depth: 8 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some("industrial_fuel_refinery".into()),
                    placement: Some(CommittedPlacementSnapshot {
                        origin,
                        scale_factor: 1.0,
                        effective_scale: 1.0,
                        rotation_quarter_turns: turns,
                        mirror_x: mirror,
                        weights: Vec::new(),
                    }),
                },
            ))
            .id()
    }

    fn app_with(book: PlantContentsBook) -> App {
        let mut app = App::new();
        let mut registry = load_building_definitions_from_dir(default_buildings_dir());
        registry.set_draft_equipment("industrial_fuel_refinery", vec![tank(), sibling()]);
        app.insert_resource(registry)
            .insert_resource(book)
            .init_resource::<ContentsReleaseQueue>();
        app
    }

    #[test]
    fn empty_loaded_isolation_missing_binding_and_eight_poses() {
        let mut empty = app_with(book_with(5, 0.0));
        spawn_site(&mut empty, 800, false, 0, false);
        empty.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
        assert!(empty.world().resource::<ContentsReleaseQueue>().pending.is_empty());

        let mut isolated = app_with(book_with(5, 40.0));
        spawn_site(&mut isolated, 800, true, 0, false);
        isolated.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
        assert!(isolated.world().resource::<ContentsReleaseQueue>().pending.is_empty());

        let mut missing = app_with(PlantContentsBook::default());
        spawn_site(&mut missing, 800, false, 0, false);
        missing.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
        assert!(missing.world().resource::<ContentsReleaseQueue>().pending.is_empty());

        let mut tiles = Vec::new();
        for turns in 0..4 {
            for mirror in [false, true] {
                let mut loaded = app_with(book_with(5, 40.0));
                spawn_site(&mut loaded, 800, false, turns, mirror);
                loaded.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
                let queue = loaded.world().resource::<ContentsReleaseQueue>();
                assert_eq!(queue.pending.len(), 1, "pose {turns} mirror {mirror}");
                assert!((queue.pending[0].request.requested - 40.0).abs() < 1e-4);
                tiles.push(queue.pending[0].tile);
                loaded.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
                assert_eq!(loaded.world().resource::<ContentsReleaseQueue>().pending.len(), 1);
            }
        }
        assert!(tiles.iter().any(|tile| *tile != tiles[0]), "posed tanks do not all spill on one tile: {tiles:?}");
        let _ = PlacementState::Known;
        let _ = SiteArchetype::Factory;
    }

    #[test]
    fn storage_hit_leaves_the_sibling_column_and_asks_only_for_the_tank() {
        let mut loaded = app_with(book_with(5, 40.0));
        let site = spawn_site(&mut loaded, 800, false, 0, false);
        loaded.world_mut().run_system_once(enqueue_studio_contents_release_system).unwrap();
        let queue = loaded.world().resource::<ContentsReleaseQueue>();
        assert_eq!(queue.pending.len(), 1);
        assert_eq!(queue.pending[0].request.compartment.0, "tank");
        let state = loaded.world().get::<StudioEquipmentState>(site).unwrap();
        assert!(state.containment_breached("tank"));
        assert!(!state.containment_breached("column"));
        assert_eq!(state.published_capacity_permille("column"), Some(1000));
    }
}
