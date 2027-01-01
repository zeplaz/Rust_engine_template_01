//! Construction undo stack (Round 2 — Wave C).

use std::collections::{HashMap, HashSet};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::economy::activation::BuildingDefinitionRef;
use crate::infrastructure::road_lamps::{LampChange, StreetLampStroke, StreetLampStrokeQueue};
use crate::strategic::{
    BuildSiteTile, ChunkStrategicOverlay,
    CommitConstructionSiteEvent, ConstructionSite, CorridorConstructionBook, NetworkDirtyMask,
    PlannedSite, SiteConstructionBook, SiteConstructionPhase, SiteFootprint, SiteId, Zone,
};
use crate::systems::transport::{TransportEdgeDirectory, TransportFieldStore, TransportTopology};

use super::bridges::BridgeBook;
use super::construction_pipeline::{
    rebuild_corridor_transport, ConstructionIntent, ConstructionPlanQueue, ConstructionType,
    SimRailSegmentMarker, SimRoadSegmentMarker,
};
use super::corridor_works::{kept_after_undo, CorridorWorksBook};
use super::corridor_network::{CorridorKind, CorridorNetwork};

const MAX_UNDO: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructionActionKind {
    Road,
    Rail,
    Site,
    Zone,
    Lamps,
}

#[derive(Clone, Debug)]
pub enum ConstructionAction {
    /// One committed road/rail line: undo removes exactly this network segment.
    RoadSegment {
        segment_id: u32,
        kind: CorridorKind,
        head: BuildSiteTile,
        tail: BuildSiteTile,
        tiles_added: Vec<BuildSiteTile>,
        marker_entities: Vec<Entity>,
        /// Lines placed as one path share a group (0 = alone); undo / redo take the group.
        group: u64,
    },
    Site {
        entity: Entity,
        site_id: SiteId,
    },
    Zones {
        entities: Vec<Entity>,
    },
    /// Sites removed by demolish — undo restores via [`CommitConstructionSiteEvent`].
    DemolishedSites(Vec<CommitConstructionSiteEvent>),
    /// Street lamps a player changed in one go.
    Lamps(Box<LampChange>),
}

/// Sites committed this frame — resolved to [`ConstructionAction::Site`] after spawn.
#[derive(Clone, Debug)]
pub struct PendingSiteHistory {
    pub origin: BuildSiteTile,
}

/// What a redo needs to order an undone line again.
#[derive(Clone, Debug, Default)]
pub struct UndoneLine {
    pub owner_slot: u8,
    pub bridge: Option<crate::infrastructure::bridge_types::BridgeType>,
    /// Material it already had (cargo, units).
    pub kept: Vec<(String, f32)>,
}

#[derive(Resource, Default, Debug)]
pub struct ConstructionHistory {
    pub undo_stack: Vec<ConstructionAction>,
    pub redo_stack: Vec<ConstructionAction>,
    pub pending_sites: Vec<PendingSiteHistory>,
    pub last_action_kind: Option<ConstructionActionKind>,
    /// Undone lines by their old segment id.
    pub undone: HashMap<u32, UndoneLine>,
    /// Path groups queued by redo: recording them keeps the rest of the redo stack.
    pub redo_groups: HashSet<u64>,
}

impl ConstructionHistory {
    pub fn push(&mut self, action: ConstructionAction, kind: ConstructionActionKind) {
        self.redo_stack.clear();
        self.undone.clear();
        self.record(action, kind);
    }

    fn record(&mut self, action: ConstructionAction, kind: ConstructionActionKind) {
        self.last_action_kind = Some(kind);
        self.undo_stack.push(action);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
    }

    pub fn queue_site(&mut self, origin: BuildSiteTile) {
        self.pending_sites.push(PendingSiteHistory { origin });
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Pops the top action and every action under it in the same path group.
    pub fn pop_step(stack: &mut Vec<ConstructionAction>) -> Vec<ConstructionAction> {
        let Some(first) = stack.pop() else {
            return Vec::new();
        };
        let group = first.group();
        let mut out = vec![first];
        while group != 0 && stack.last().is_some_and(|a| a.group() == group) {
            out.extend(stack.pop());
        }
        out
    }
}

impl ConstructionAction {
    /// Path group (0 = not grouped).
    #[must_use]
    pub fn group(&self) -> u64 {
        match self {
            ConstructionAction::RoadSegment { group, .. } => *group,
            _ => 0,
        }
    }
}

pub fn finalize_site_history_records(
    mut history: ResMut<ConstructionHistory>,
    sites: Query<(Entity, &PlannedSite), Added<PlannedSite>>,
) {
    if history.pending_sites.is_empty() {
        return;
    }
    let pending: Vec<_> = std::mem::take(&mut history.pending_sites);
    for p in pending {
        for (entity, planned) in sites.iter() {
            if planned.origin == p.origin {
                history.push(
                    ConstructionAction::Site {
                        entity,
                        site_id: planned.site_id,
                    },
                    ConstructionActionKind::Site,
                );
                break;
            }
        }
    }
}

/// Transport topology writers for construction undo.
#[derive(SystemParam)]
pub struct UndoTransportWriters<'w> {
    roads: ResMut<'w, CorridorNetwork>,
    topology: ResMut<'w, TransportTopology>,
    fields: ResMut<'w, TransportFieldStore>,
    directory: ResMut<'w, TransportEdgeDirectory>,
    corridor_book: ResMut<'w, CorridorConstructionBook>,
}

/// Site / zone / marker entity queries for undo despawn.
#[derive(SystemParam)]
pub struct UndoEntityQueries<'w, 's> {
    overlays: Query<'w, 's, &'static mut NetworkDirtyMask, With<ChunkStrategicOverlay>>,
    road_markers: Query<'w, 's, Entity, With<SimRoadSegmentMarker>>,
    rail_markers: Query<'w, 's, Entity, With<SimRailSegmentMarker>>,
    sites: Query<'w, 's, Entity, With<ConstructionSite>>,
    zones: Query<'w, 's, Entity, With<Zone>>,
}

/// History + site book + commit events for undo.
#[derive(SystemParam)]
pub struct UndoHistoryState<'w> {
    history: ResMut<'w, ConstructionHistory>,
    site_events: MessageWriter<'w, CommitConstructionSiteEvent>,
    book: ResMut<'w, SiteConstructionBook>,
}

pub fn construction_undo_input_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    hist: UndoHistoryState,
    transport: UndoTransportWriters,
    entities: UndoEntityQueries,
    works: Res<CorridorWorksBook>,
    bridges: Res<BridgeBook>,
    mut lamps: Option<ResMut<StreetLampStrokeQueue>>,
) {
    let UndoHistoryState {
        mut history,
        mut site_events,
        mut book,
    } = hist;
    let UndoTransportWriters {
        mut roads,
        mut topology,
        mut fields,
        mut directory,
        mut corridor_book,
    } = transport;
    let UndoEntityQueries {
        mut overlays,
        road_markers,
        rail_markers,
        sites,
        zones,
    } = entities;

    let ctrl = keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::ControlRight);
    if !ctrl || !keyboard.just_pressed(KeyCode::KeyZ) {
        return;
    }
    let step = ConstructionHistory::pop_step(&mut history.undo_stack);
    // What each line had, read before any of the step's lines goes.
    let mut going: Vec<u32> = step
        .iter()
        .filter_map(|a| match a {
            ConstructionAction::RoadSegment { segment_id, .. } => Some(*segment_id),
            _ => None,
        })
        .collect();
    // A road two depots build is two lines, undone and redone as the one that was drawn.
    going.extend(going.iter().filter_map(|id| roads.far_half_of(*id)).collect::<Vec<_>>());
    for &id in &going {
        let Some(seg) = roads.segment(id) else { continue };
        let mut kept = kept_after_undo(&roads, &works, &bridges, id, &going);
        for (cargo, n) in roads.far_half_of(id).into_iter().flat_map(|far| kept_after_undo(&roads, &works, &bridges, far, &going)) {
            match kept.iter_mut().find(|(c, _)| *c == cargo) {
                Some((_, had)) => *had += n,
                None => kept.push((cargo, n)),
            }
        }
        let line = UndoneLine { owner_slot: seg.owner_slot, bridge: seg.bridge_pref, kept };
        history.undone.insert(id, line);
    }
    for action in step {
        history.redo_stack.push(action.clone());
        match action {
            ConstructionAction::RoadSegment {
                segment_id,
                marker_entities,
                ..
            } => {
                for entity in marker_entities {
                    if road_markers.get(entity).is_ok() || rail_markers.get(entity).is_ok() {
                        commands.entity(entity).despawn();
                    }
                }
                let far = roads.far_half_of(segment_id);
                for id in far.into_iter().chain([segment_id]) {
                    roads.remove_segment(id);
                }
                rebuild_corridor_transport(
                    &roads,
                    &mut topology,
                    &mut fields,
                    &mut directory,
                    &mut corridor_book,
                    &mut overlays,
                );
            }
            ConstructionAction::Site { entity, site_id } => {
                if sites.get(entity).is_ok() {
                    commands.entity(entity).despawn();
                }
                book.by_site.remove(&site_id);
            }
            ConstructionAction::Zones { entities } => {
                for entity in entities {
                    if zones.get(entity).is_ok() {
                        commands.entity(entity).despawn();
                    }
                }
            }
            ConstructionAction::DemolishedSites(events) => {
                for ev in &events {
                    site_events.write(ev.clone());
                }
            }
            ConstructionAction::Lamps(change) => {
                if let Some(lamps) = lamps.as_mut() {
                    lamps.push(StreetLampStroke::PutBack(Box::new(change.before)));
                }
            }
        }
    }
}

/// Redo-specific site query + history writers.
#[derive(SystemParam)]
pub struct RedoHistoryState<'w, 's> {
    history: ResMut<'w, ConstructionHistory>,
    sites: Query<
        'w,
        's,
        (
            Entity,
            &'static ConstructionSite,
            &'static PlannedSite,
            &'static SiteFootprint,
            Option<&'static BuildingDefinitionRef>,
        ),
    >,
}

/// Redo of a road or rail line is a new order through the construction funnel, bill and all.
pub fn construction_redo_input_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut queue: ResMut<ConstructionPlanQueue>,
    hist: RedoHistoryState,
    mut lamps: Option<ResMut<StreetLampStrokeQueue>>,
) {
    let RedoHistoryState { mut history, sites } = hist;

    let ctrl = keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::ControlRight);
    if !ctrl || !keyboard.just_pressed(KeyCode::KeyY) {
        return;
    }
    let step = ConstructionHistory::pop_step(&mut history.redo_stack);
    // One new group for the whole step: it undoes together again.
    let group = queue.begin_group();
    // Popped newest first; lines are laid again in the order they were placed.
    for action in step.into_iter().rev() {
        match action {
            ConstructionAction::RoadSegment { segment_id, kind, head, tail, .. } => {
                let line = history.undone.remove(&segment_id).unwrap_or_default();
                let entity_type = match kind {
                    CorridorKind::Road { tier, .. } => ConstructionType::RoadSegment { head, tail, tier },
                    CorridorKind::Rail { .. } => ConstructionType::RailSegment { head, tail },
                };
                let middle = Vec2::new((head.x + tail.x) as f32, (head.z + tail.z) as f32) * 0.5;
                let intent = ConstructionIntent { entity_type, world_position: middle, rotation: 0.0 };
                let id = queue.enqueue_in_group(intent, group);
                if let Some(plan) = queue.plans.last_mut() {
                    plan.bridge = line.bridge;
                    plan.charged = true;
                    plan.owner_slot = line.owner_slot;
                }
                queue.keep_for(id, line.kept);
                history.redo_groups.insert(group);
            }
            ConstructionAction::DemolishedSites(events) => {
                history.undo_stack.push(ConstructionAction::DemolishedSites(events.clone()));
                for ev in events {
                    super::demolish::execute_demolish_at_tile(
                        &mut commands,
                        ev.origin,
                        &sites,
                        None,
                        None,
                        false,
                        None,
                        // Redo of a player demolish.
                        super::destruction::DestroyCause::PlayerDemolish,
                    );
                }
            }
            ConstructionAction::Lamps(change) => {
                if let Some(lamps) = lamps.as_mut() {
                    lamps.push(StreetLampStroke::PutBack(Box::new(change.after.clone())));
                }
                history.undo_stack.push(ConstructionAction::Lamps(change));
            }
            // Site/zone redo needs spawn replay (undo despawn only); demolish redo above.
            action @ (ConstructionAction::Site { .. } | ConstructionAction::Zones { .. }) => {
                history.undo_stack.push(action);
            }
        }
    }
}

pub fn record_road_execution(
    history: &mut ConstructionHistory,
    segment_id: u32,
    kind: CorridorKind,
    (head, tail): (BuildSiteTile, BuildSiteTile),
    tiles_added: Vec<BuildSiteTile>,
    marker_entities: Vec<Entity>,
    edge_id: Option<crate::systems::transport::TransportEdgeId>,
    construction_record: Option<crate::systems::transport::TransportConstructionRecord>,
    group: u64,
) {
    if let (Some(eid), Some(rec)) = (edge_id, construction_record.as_ref()) {
        bevy::log::debug!(
            target: "construction::history",
            edge = eid.0,
            phase = %rec.phase,
            progress = rec.progress,
            "recorded corridor execute"
        );
    }
    let action_kind = if kind.is_rail() { ConstructionActionKind::Rail } else { ConstructionActionKind::Road };
    let action = ConstructionAction::RoadSegment {
        segment_id,
        kind,
        head,
        tail,
        tiles_added,
        marker_entities,
        group,
    };
    if history.redo_groups.contains(&group) {
        history.record(action, action_kind);
    } else {
        history.push(action, action_kind);
    }
}

pub fn record_zone_spawns(history: &mut ConstructionHistory, entities: Vec<Entity>) {
    if entities.is_empty() {
        return;
    }
    history.push(
        ConstructionAction::Zones { entities },
        ConstructionActionKind::Zone,
    );
}

pub fn record_demolish_execution(
    history: &mut ConstructionHistory,
    events: Vec<CommitConstructionSiteEvent>,
) {
    if events.is_empty() {
        return;
    }
    history.push(
        ConstructionAction::DemolishedSites(events),
        ConstructionActionKind::Site,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, SiteArchetype};

    #[test]
    fn road_redo_stack_records_and_replays_tiles() {
        let mut history = ConstructionHistory::default();
        let tiles = vec![BuildSiteTile { x: 1, z: 2 }, BuildSiteTile { x: 2, z: 2 }];
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        record_road_execution(&mut history, 7, kind, (tiles[0], tiles[1]), tiles.clone(), vec![], None, None, 0);
        assert!(history.can_undo());
        let action = history.undo_stack.pop().unwrap();
        history.redo_stack.push(action.clone());
        match action {
            ConstructionAction::RoadSegment { tiles_added, segment_id, .. } => {
                assert_eq!(tiles_added, tiles);
                assert_eq!(segment_id, 7, "undo removes exactly the committed segment");
            }
            _ => panic!("expected road segment action"),
        }
    }

    #[test]
    fn redo_orders_the_line_again_and_keeps_the_rest_of_the_redo_stack() {
        let t = |x| BuildSiteTile { x, z: 3 };
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        let mut history = ConstructionHistory::default();
        for id in [1, 2] {
            record_road_execution(&mut history, id, kind.clone(), (t(0), t(4)), vec![], vec![], None, None, 0);
        }
        let undone: Vec<_> = history.undo_stack.drain(..).rev().collect();
        history.redo_stack.extend(undone);
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyY);
        let mut app = App::new();
        app.insert_resource(history)
            .insert_resource(keys)
            .init_resource::<ConstructionPlanQueue>()
            .add_systems(Update, construction_redo_input_system);
        app.update();

        let queue = app.world().resource::<ConstructionPlanQueue>();
        assert_eq!(queue.plans.len(), 1, "a new order, not a line laid directly");
        assert!(queue.plans[0].charged);
        let group = queue.plans[0].group;
        let mut history = app.world_mut().resource_mut::<ConstructionHistory>();
        record_road_execution(&mut history, 3, kind, (t(0), t(4)), vec![], vec![], None, None, group);
        assert_eq!(history.undo_stack.len(), 1);
        assert_eq!(history.redo_stack.len(), 1, "the other line can still be redone");
    }

    #[test]
    fn a_lamp_edit_is_undone_and_done_again_in_one_step() {
        use crate::infrastructure::road_lamps::{HandLamp, RoadLampsPlugin, StreetLampPaintBook};
        let mut app = App::new();
        app.add_plugins(RoadLampsPlugin)
            .init_resource::<ConstructionHistory>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ConstructionPlanQueue>()
            .init_resource::<CorridorNetwork>()
            .init_resource::<TransportTopology>()
            .init_resource::<TransportFieldStore>()
            .init_resource::<TransportEdgeDirectory>()
            .init_resource::<CorridorConstructionBook>()
            .init_resource::<SiteConstructionBook>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<BridgeBook>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_systems(Update, (construction_undo_input_system, construction_redo_input_system).chain());
        let lamp = |x: f32| HandLamp { at: [x, 0.5], right: false };
        let mut queue = app.world_mut().resource_mut::<StreetLampStrokeQueue>();
        queue.push(StreetLampStroke::AddLamp(lamp(2.0)));
        queue.push(StreetLampStroke::AddLamp(lamp(4.0)));
        queue.push(StreetLampStroke::RemoveLamp { at: Vec2::new(9.0, 0.5) });
        app.update();
        let steps = |app: &App| {
            let (history, paint) = (app.world().resource::<ConstructionHistory>(), app.world().resource::<StreetLampPaintBook>());
            (history.undo_stack.len(), history.redo_stack.len(), paint.hand.len(), paint.cleared.len())
        };
        assert_eq!(steps(&app), (1, 0, 2, 1));
        for (key, want) in [(KeyCode::KeyZ, (0, 1, 0, 0)), (KeyCode::KeyY, (1, 0, 2, 1))] {
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::ControlLeft);
            keys.press(key);
            app.insert_resource(keys);
            app.update();
            assert_eq!(steps(&app), want, "{key:?}");
        }
    }

    #[test]
    fn a_placed_path_undoes_as_one_step() {
        let mut history = ConstructionHistory::default();
        let t = |x| BuildSiteTile { x, z: 3 };
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        record_road_execution(&mut history, 1, kind.clone(), (t(0), t(4)), vec![], vec![], None, None, 0);
        for (i, id) in [2_u32, 3, 4].into_iter().enumerate() {
            let x = 4 + i as u32 * 4;
            record_road_execution(&mut history, id, kind.clone(), (t(x), t(x + 4)), vec![], vec![], None, None, 9);
        }
        let step = ConstructionHistory::pop_step(&mut history.undo_stack);
        assert_eq!(step.len(), 3, "the three stretches of path 9 go together");
        assert_eq!(history.undo_stack.len(), 1, "the earlier lone line stays");
        assert_eq!(ConstructionHistory::pop_step(&mut history.undo_stack).len(), 1);
    }

    #[test]
    fn demolish_undo_action_stores_restore_events() {
        let mut history = ConstructionHistory::default();
        let ev = CommitConstructionSiteEvent {
            site_id: SiteId(42),
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::MilitaryBase,
            origin: BuildSiteTile { x: 5, z: 7 },
            footprint: FootprintTiles { width: 2, depth: 2 },
            layer: LayerType::Surface,
            catalog_id: Some("test_factory".into()),
            placement: None,
            start_built: false,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        };
        record_demolish_execution(&mut history, vec![ev.clone()]);
        match &history.undo_stack[0] {
            ConstructionAction::DemolishedSites(events) => {
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].origin, ev.origin);
            }
            _ => panic!("expected demolished sites action"),
        }
    }
}

/// Advance survey phases before strategic logistics takes UnderConstruction.
/// Superseded by [`advance_site_construction_tick_system`]; remove when CON-P2 schedule lands.
#[allow(dead_code)]
pub fn advance_early_construction_phases_system(
    time: Res<Time>,
    mut q: Query<(&mut ConstructionSite, &PlannedSite)>,
    mut book: ResMut<SiteConstructionBook>,
) {
    let dt = time.delta_secs();
    const STEP_SECS: f32 = 1.25;
    for (mut site, planned) in &mut q {
        let next = match site.phase {
            SiteConstructionPhase::Planned => Some(SiteConstructionPhase::Surveying),
            SiteConstructionPhase::Surveying => Some(SiteConstructionPhase::Clearing),
            SiteConstructionPhase::Clearing => Some(SiteConstructionPhase::Foundation),
            SiteConstructionPhase::Foundation => Some(SiteConstructionPhase::UnderConstruction),
            _ => None,
        };
        let Some(next_phase) = next else {
            continue;
        };
        if let Some(st) = book.by_site.get_mut(&planned.site_id) {
            st.progress = (st.progress + dt / STEP_SECS).clamp(0.0, 1.0);
            if st.progress >= 1.0 {
                site.phase = next_phase;
                st.phase = next_phase;
                st.progress = 0.0;
                site.operational_readiness = match next_phase {
                    SiteConstructionPhase::UnderConstruction => 0.05,
                    _ => 0.0,
                };
            }
        }
    }
}
