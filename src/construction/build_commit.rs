//! Commit helper — emits the same message as AI / scenarios.

use bevy::prelude::*;

use crate::construction::building_definitions::BuildingDefinitionRegistry;
use crate::construction::parametric_commit::parametric_placement_snapshot;
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, CommittedPlacementSnapshot, FootprintTiles,
    LayerType, SiteArchetype, SiteId,
};

/// `package_revision: 0` is the documented "new placement" sentinel: the commit funnel resolves it
/// to the newest published revision through `BuildingDefinitionRegistry::resolve_placement`.
pub fn queue_commit_construction_site(
    writer: &mut MessageWriter<CommitConstructionSiteEvent>,
    owner: Entity,
    archetype: SiteArchetype,
    origin: BuildSiteTile,
    footprint: FootprintTiles,
    layer: LayerType,
    catalog_id: Option<String>,
    placement: Option<CommittedPlacementSnapshot>,
) {
    writer.write(CommitConstructionSiteEvent {
        site_id: SiteId::UNASSIGNED,
        owner,
        archetype,
        origin,
        footprint,
        layer,
        catalog_id,
        placement,
        start_built: false,
        package_revision: 0,
        recall_from: None,
        recall_reason: None,
        equipment_state: None,
    });
}

/// ART-PLACE: resolve the occupied tiles of one commit inside the site funnel.
///
/// * A sparse catalog mask (courtyard, L, hollow) must match the site envelope at the commit's
///   quarter turn, else the commit is rejected with the offending coordinates.
/// * A direct event for a sparse catalog row without a placement (AI, scripts) receives the
///   catalog mask at turn 0, so it occupies the same cells a player placement would.
/// * Snapshot cells outside the envelope are rejected, never cropped.
///
/// Solid catalog rows keep the legacy rectangle and are not size-checked (legacy callers pass
/// their own envelope). Returns the exact tiles the site stamps and releases. Runs before any
/// book is written, so a rejection leaves nothing partially occupied.
pub fn resolve_commit_footprint(
    ev: &mut CommitConstructionSiteEvent,
    registry: Option<&BuildingDefinitionRegistry>,
) -> Result<Vec<IVec2>, String> {
    let def = ev
        .catalog_id
        .as_deref()
        .and_then(|id| registry.and_then(|r| r.get(id)));
    let sparse = def.filter(|d| d.footprint.is_non_rectangular());
    let turns = ev.placement.as_ref().map_or(0, |p| p.rotation_quarter_turns);
    if let Some(message) = super::preview_commit_guard::footprint_mask_mismatch(
        ev.origin,
        ev.footprint,
        sparse.map(|d| &d.footprint),
        turns,
        ev.placement.as_ref(),
    ) {
        return Err(message);
    }
    if ev.placement.is_none() {
        if let Some(def) = sparse {
            ev.placement = Some(parametric_placement_snapshot(
                &def.footprint,
                def.family,
                ev.origin,
                0,
                false,
                None,
            ));
        }
    }
    Ok(super::preview_commit_guard::placement_tiles(
        ev.origin,
        ev.footprint,
        ev.placement.as_ref(),
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::construction::building_catalog::FootprintMatrix;
    use crate::construction::preview_commit_guard::{
        footprint_rect_tiles, placement_tiles, FOOTPRINT_MASK_MISMATCH_ERROR,
    };
    use crate::construction::BuildingFamily;
    use crate::strategic::{
        ConstructionSite, PlannedSite, SiteConstructionBook, SiteFootprint, SiteIdIssuer,
        TileOccupationBook,
    };

    pub(crate) const HOLLOW_ID: &str = "art_place_hollow_test";

    /// 4 x 3 asymmetric hollow (non-square so odd turns swap the envelope). Empty interior
    /// (1,1) and a notch at (3,0).
    /// ```text
    /// z0: X X X .
    /// z1: X . X X
    /// z2: X X X X
    /// ```
    pub(crate) fn hollow_wide() -> FootprintMatrix {
        FootprintMatrix { width: 4, depth: 3, cells: vec![1, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1] }
    }

    /// Registry with one catalog row `id` using `matrix` (cloned from a builtin row).
    pub(crate) fn registry_with(id: &str, matrix: FootprintMatrix) -> BuildingDefinitionRegistry {
        let mut registry = crate::construction::building_definitions::load_building_definitions(
            std::path::Path::new("__art_place_missing__"),
            std::path::Path::new("__art_place_missing__"),
        );
        let mut def = registry.by_id.values().next().expect("builtin row").clone();
        def.id = id.into();
        def.base_catalog_id = id.into();
        def.family = BuildingFamily::Industry;
        def.footprint = matrix;
        registry.by_id.insert(id.into(), def);
        registry
    }

    fn event(origin: BuildSiteTile, footprint: FootprintTiles, placement: Option<CommittedPlacementSnapshot>) -> CommitConstructionSiteEvent {
        CommitConstructionSiteEvent {
            site_id: SiteId::UNASSIGNED,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            origin,
            footprint,
            layer: LayerType::Surface,
            catalog_id: Some(HOLLOW_ID.into()),
            placement,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        }
    }

    fn envelope(turns: u8) -> FootprintTiles {
        if turns % 2 == 0 {
            FootprintTiles { width: 4, depth: 3 }
        } else {
            FootprintTiles { width: 3, depth: 4 }
        }
    }

    #[test]
    fn footprint_player_ai_and_scenario_share_the_turned_mask() {
        let registry = registry_with(HOLLOW_ID, hollow_wide());
        let origin = BuildSiteTile { x: 20, z: 30 };
        let def = registry.get(HOLLOW_ID).unwrap();
        for turns in 0..4u8 {
            for mirror in [false, true] {
                let snap = parametric_placement_snapshot(
                    &def.footprint, def.family, origin, turns, mirror, None,
                );
                let bounds = envelope(turns);
                let preview = placement_tiles(origin, bounds, Some(&snap));
                let mut ev = event(origin, bounds, Some(snap.clone()));
                let committed = resolve_commit_footprint(&mut ev, Some(&registry)).unwrap();
                assert_eq!(preview, committed, "turn {turns} mirror {mirror}");
                assert_eq!(committed.len(), 10);
                let rect = footprint_rect_tiles(20, 30, bounds.width, bounds.depth);
                let holes = rect.iter().filter(|t| !committed.contains(t)).count();
                assert_eq!(holes, 2, "interior + notch stay open at turn {turns}");
            }
        }
        // AI / scenario direct event without a placement: same cells as an unturned player commit.
        let mut ai = event(origin, envelope(0), None);
        let tiles = resolve_commit_footprint(&mut ai, Some(&registry)).unwrap();
        let player = parametric_placement_snapshot(&def.footprint, def.family, origin, 0, false, None);
        assert_eq!(ai.placement.as_ref().unwrap().weights, player.weights);
        assert_eq!(tiles.len(), 10);
        assert!(!tiles.contains(&IVec2::new(21, 31)), "interior tile stays free");
    }

    #[test]
    fn footprint_old_rectangular_rows_are_unchanged() {
        let registry = registry_with(HOLLOW_ID, FootprintMatrix::from_size(4, 3, true));
        let origin = BuildSiteTile { x: 2, z: 3 };
        // Legacy direct event: rectangle, no synthesised placement, no size check.
        for bounds in [FootprintTiles { width: 4, depth: 3 }, FootprintTiles { width: 6, depth: 2 }] {
            let mut ev = event(origin, bounds, None);
            let tiles = resolve_commit_footprint(&mut ev, Some(&registry)).unwrap();
            assert!(ev.placement.is_none());
            assert_eq!(tiles, footprint_rect_tiles(2, 3, bounds.width, bounds.depth));
        }
        // No registry at all (headless callers) keeps the rectangle too.
        let mut ev = event(origin, FootprintTiles { width: 2, depth: 2 }, None);
        assert_eq!(resolve_commit_footprint(&mut ev, None).unwrap().len(), 4);
    }

    #[test]
    fn footprint_mismatch_rejects_with_coordinates() {
        let registry = registry_with(HOLLOW_ID, hollow_wide());
        let origin = BuildSiteTile { x: 5, z: 6 };
        // Unturned 4x3 mask committed into a 3x3 envelope: would crop column x=8.
        let mut ev = event(origin, FootprintTiles { width: 3, depth: 3 }, None);
        let err = resolve_commit_footprint(&mut ev, Some(&registry)).unwrap_err();
        assert!(err.starts_with(FOOTPRINT_MASK_MISMATCH_ERROR), "{err}");
        assert!(err.contains("(8,6)") && err.contains("(8,8)"), "{err}");
        assert!(ev.placement.is_none(), "no stretched placement is synthesised");
        // Odd turn with the unswapped envelope: rejected, not stretched.
        let def = registry.get(HOLLOW_ID).unwrap();
        let snap = parametric_placement_snapshot(&def.footprint, def.family, origin, 1, false, None);
        let mut ev = event(origin, FootprintTiles { width: 4, depth: 3 }, Some(snap));
        let err = resolve_commit_footprint(&mut ev, Some(&registry)).unwrap_err();
        assert!(err.contains("at turn 1 is 3x4"), "{err}");
        assert!(err.contains("(5,9)") && err.contains("(8,6)"), "{err}");
        // Snapshot reaching outside a solid row's envelope is rejected with its cells.
        let solid = registry_with(HOLLOW_ID, FootprintMatrix::from_size(2, 2, true));
        let full = parametric_placement_snapshot(
            &FootprintMatrix::from_size(3, 2, true), BuildingFamily::Industry, origin, 0, false, None,
        );
        let mut ev = event(origin, FootprintTiles { width: 2, depth: 2 }, Some(full));
        let err = resolve_commit_footprint(&mut ev, Some(&solid)).unwrap_err();
        assert!(err.contains("(7,6)") && err.contains("(7,7)"), "{err}");
        // Bad cell count on the mask itself.
        let broken = registry_with(HOLLOW_ID, FootprintMatrix { width: 3, depth: 3, cells: vec![1, 0, 1, 1] });
        let mut ev = event(origin, FootprintTiles { width: 3, depth: 3 }, None);
        let err = resolve_commit_footprint(&mut ev, Some(&broken)).unwrap_err();
        assert!(err.contains("carries 4 cells, expected 9"), "{err}");
    }

    fn commit_app(registry: BuildingDefinitionRegistry) -> App {
        let mut app = App::new();
        app.init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<TileOccupationBook>()
            .insert_resource(registry)
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, crate::strategic::commit_construction_site_system);
        app
    }

    #[test]
    fn footprint_commit_demolish_and_undo_touch_exactly_the_mask() {
        use crate::construction::demolish::execute_demolish_at_tile;
        use crate::construction::destruction::DestroyCause;
        use crate::economy::activation::BuildingDefinitionRef;
        use bevy::ecs::system::SystemState;

        let registry = registry_with(HOLLOW_ID, hollow_wide());
        let def = registry.get(HOLLOW_ID).unwrap().clone();
        let mut app = commit_app(registry);
        let origin = BuildSiteTile { x: 40, z: 40 };
        let snap = parametric_placement_snapshot(&def.footprint, def.family, origin, 3, true, None);
        let mask: Vec<IVec2> = snap.weights.iter().map(|(t, _)| *t).collect();
        app.world_mut().write_message(event(origin, envelope(3), Some(snap)));
        // A direct AI event with a mismatched envelope never reaches the books.
        app.world_mut().write_message(event(BuildSiteTile { x: 80, z: 80 }, FootprintTiles { width: 2, depth: 2 }, None));
        app.update();

        let world = app.world_mut();
        let footprints: Vec<Vec<IVec2>> =
            world.query::<&SiteFootprint>().iter(world).map(|f| f.tiles.clone()).collect();
        assert_eq!(footprints.len(), 1, "mismatched direct event rejected");
        assert_eq!(footprints[0], mask, "site footprint is the mask, not the rectangle");
        let rect = footprint_rect_tiles(40, 40, 3, 4);
        let courtyard: Vec<IVec2> = rect.iter().copied().filter(|t| !mask.contains(t)).collect();
        assert_eq!(courtyard.len(), 2);
        {
            let book = world.resource::<TileOccupationBook>();
            assert!(mask.iter().all(|t| book.weight_at(*t) > 0.0));
            assert!(courtyard.iter().all(|t| book.weight_at(*t) == 0.0), "courtyard stays buildable");
            assert!(world.query::<&SiteFootprint>().iter(world).all(|f| !f.tiles.contains(&IVec2::new(80, 80))));
        }

        type Sites<'w, 's> = Query<'w, 's, (
            Entity,
            &'static ConstructionSite,
            &'static PlannedSite,
            &'static SiteFootprint,
            Option<&'static BuildingDefinitionRef>,
        )>;
        let mut state: SystemState<(Commands, Sites, ResMut<TileOccupationBook>)> =
            SystemState::new(world);
        let restored = {
            let (mut commands, sites, mut book) = state.get_mut(world).unwrap();
            let hole = BuildSiteTile { x: courtyard[0].x as u32, z: courtyard[0].y as u32 };
            let (n, _) = execute_demolish_at_tile(
                &mut commands, hole, &sites, Some(&mut *book), None, false, None, DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 0, "picking the courtyard does not demolish the building");
            let wall = BuildSiteTile { x: mask[0].x as u32, z: mask[0].y as u32 };
            let (n, restored) = execute_demolish_at_tile(
                &mut commands, wall, &sites, Some(&mut *book), None, false, None, DestroyCause::PlayerDemolish,
            );
            assert_eq!(n, 1);
            assert!(mask.iter().all(|t| book.weight_at(*t) == 0.0), "release exactly the mask");
            restored
        };
        state.apply(world);
        assert_eq!(world.query::<&SiteFootprint>().iter(world).count(), 0);

        // Undo restore re-enters the funnel and stamps the same cells again.
        let undo = restored.into_iter().next().unwrap();
        assert_eq!(undo.placement.as_ref().unwrap().rotation_quarter_turns, 3);
        app.world_mut().write_message(undo);
        app.update();
        let world = app.world_mut();
        let again = world.query::<&SiteFootprint>().single(world).unwrap().tiles.clone();
        assert_eq!(again, mask);
        let book = world.resource::<TileOccupationBook>();
        assert!(courtyard.iter().all(|t| book.weight_at(*t) == 0.0));
    }

    /// G3: the central court and the notch stay buildable, a wall cell does not, and a second
    /// hollow anchor fits flush beside the first, at all four quarter turns.
    #[test]
    fn footprint_court_and_adjacent_anchors_at_four_turns() {
        let registry = registry_with(HOLLOW_ID, hollow_wide());
        let def = registry.get(HOLLOW_ID).unwrap().clone();
        for turns in 0..4u8 {
            let mut app = commit_app(registry_with(HOLLOW_ID, hollow_wide()));
            let origin = BuildSiteTile { x: 10, z: 10 };
            let bounds = envelope(turns);
            let snap = parametric_placement_snapshot(&def.footprint, def.family, origin, turns, false, None);
            let mask: Vec<IVec2> = snap.weights.iter().map(|(t, _)| *t).collect();
            let court: Vec<IVec2> = footprint_rect_tiles(10, 10, bounds.width, bounds.depth)
                .into_iter()
                .filter(|t| !mask.contains(t))
                .collect();
            app.world_mut().write_message(event(origin, bounds, Some(snap)));
            app.update();
            let single = |tile: IVec2| {
                let at = BuildSiteTile { x: tile.x as u32, z: tile.y as u32 };
                let mut ev = event(at, FootprintTiles { width: 1, depth: 1 }, Some(
                    parametric_placement_snapshot(
                        &FootprintMatrix::from_size(1, 1, true), BuildingFamily::Industry, at, 0, false, None,
                    ),
                ));
                ev.catalog_id = None;
                ev
            };
            for &tile in &court {
                app.world_mut().write_message(single(tile));
            }
            app.world_mut().write_message(single(mask[0]));
            // Adjacent anchor flush against the east edge, same turn.
            let east = BuildSiteTile { x: 10 + bounds.width, z: 10 };
            let east_snap = parametric_placement_snapshot(&def.footprint, def.family, east, turns, false, None);
            app.world_mut().write_message(event(east, bounds, Some(east_snap)));
            app.update();
            let world = app.world_mut();
            let sites = world.query::<&SiteFootprint>().iter(world).count();
            assert_eq!(sites, 2 + court.len(), "turn {turns}: court + anchor accepted, wall rejected");
            let book = world.resource::<TileOccupationBook>();
            assert!(court.iter().all(|t| book.weight_at(*t) > 0.0), "court cells now used at turn {turns}");
        }
    }
}
