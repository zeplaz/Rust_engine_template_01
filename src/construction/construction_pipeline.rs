//! Minimal construction spine — **RoadSegment** vertical slice.
//!
//! UI / preview enqueue [`ConstructionPlan`] rows; only [`execute_construction_plans_system`] mutates
//! transport topology and sim road markers.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use crate::strategic::{
    align_corridor_book_with_transport_directory, ChunkStrategicOverlay, CorridorConstructionBook,
    NetworkDirtyMask, NETWORK_DIRTY_CONNECTIVITY, NETWORK_DIRTY_FLOW,
};
use crate::systems::transport::{
    hydrate_transport_from_snapshot, TransportEdgeDirectory, TransportEdgeId, TransportFieldStore,
    TransportTopology,
};

use super::corridor_network::{CorridorKind, CorridorNetwork};
use super::corridor_transport::{
    find_edge_id_for_segment, planned_construction_record, transport_edge_from_binding,
    SimCorridorEdgeBinding,
};
use crate::infrastructure::RoadTier;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use super::terrain_conform::ConstructionTerrainConform;
use super::driveway::{road_claims_along_path, road_reservation_verdict, RoadEndpoint, RoadReservationVerdict};
use super::studio_entrance::{DoorApproachBook, OwnedAccessClaim};
use crate::strategic::BuildSiteTile;

pub const ROAD_MARKER_Y_SCALE: f32 = 20.0;
pub const ROAD_MARKER_Y_BIAS: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructionType {
    RoadSegment {
        head: BuildSiteTile,
        tail: BuildSiteTile,
        tier: RoadTier,
    },
    RailSegment {
        head: BuildSiteTile,
        tail: BuildSiteTile,
    },
    /// Fuel-only clear strip (W2 firebreak) — no transport topology.
    FirebreakSegment {
        head: BuildSiteTile,
        tail: BuildSiteTile,
    },
}

#[derive(Clone, Debug)]
pub struct ConstructionIntent {
    pub entity_type: ConstructionType,
    pub world_position: Vec2,
    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructionStatus {
    Requested,
    Validated,
    Building,
    Completed,
    Failed,
}

#[derive(Clone, Debug)]
pub struct ConstructionPlan {
    pub id: u64,
    pub intent: ConstructionIntent,
    pub status: ConstructionStatus,
    pub progress: f32,
    /// Plans queued together from one placed path share a group (0 = alone): one undo step.
    pub group: u64,
    /// Bridge type picked in the tool for this line's water crossing (else the cheapest fits).
    pub bridge: Option<crate::infrastructure::bridge_types::BridgeType>,
    /// Ordered by a player / AI: the line's material bill is taken from stock.
    pub charged: bool,
    /// Faction slot that ordered it (0 = the player).
    pub owner_slot: u8,
}

#[derive(Clone, Debug, Default)]
pub struct ConstructionValidation {
    pub valid: bool,
    pub required_actions: Vec<String>,
}

#[derive(Resource, Default, Debug)]
pub struct ConstructionPlanQueue {
    pub plans: Vec<ConstructionPlan>,
    next_id: u64,
    next_group: u64,
    road_permits: HashMap<u64, RoadPlanPermit>,
    /// Per plan id: material a redone line already had (see [`CorridorNetwork::set_kept`]).
    kept: HashMap<u64, Vec<(String, f32)>>,
}

type RoadPlanSpec = (ConstructionType, Option<crate::infrastructure::bridge_types::BridgeType>);

#[derive(Debug)]
struct RoadPlanPermit {
    path: Vec<Vec2>,
    tier: RoadTier,
    endpoint: RoadEndpoint,
    claims: Vec<(IVec2, OwnedAccessClaim)>,
    allow_soft: bool,
    plans: Vec<RoadPlanSpec>,
}

fn plan_spec(plan: &ConstructionPlan) -> RoadPlanSpec {
    (plan.intent.entity_type, plan.bridge)
}

impl ConstructionPlanQueue {
    pub(super) fn record_road_permit(
        &mut self,
        group: u64,
        path: Vec<Vec2>,
        tier: RoadTier,
        endpoint: RoadEndpoint,
        reservations: Option<&DoorApproachBook>,
        allow_soft: bool,
    ) {
        let plans = self.plans.iter()
            .filter(|plan| plan.group == group)
            .map(plan_spec)
            .collect();
        let claims = road_claims_along_path(reservations, &path);
        self.road_permits.insert(group, RoadPlanPermit { path, tier, endpoint, claims, allow_soft, plans });
    }

    /// Hands the plan's line what it already had when it was undone.
    pub(super) fn keep_for(&mut self, plan_id: u64, kept: Vec<(String, f32)>) {
        self.kept.insert(plan_id, kept);
    }

    pub fn enqueue(&mut self, intent: ConstructionIntent) -> u64 {
        self.enqueue_in_group(intent, 0)
    }

    /// A fresh group id for plans that undo together (one placed path).
    pub fn begin_group(&mut self) -> u64 {
        self.next_group = self.next_group.wrapping_add(1).max(1);
        self.next_group
    }

    pub fn enqueue_in_group(&mut self, intent: ConstructionIntent, group: u64) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.plans.push(ConstructionPlan {
            id,
            intent,
            status: ConstructionStatus::Requested,
            progress: 0.0,
            group,
            bridge: None,
            charged: false,
            owner_slot: 0,
        });
        id
    }
}

/// Bumps when execution mutates sim road / transport truth (presentation may subscribe).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct ConstructionWorldRevision {
    pub revision: u64,
}


#[derive(Component, Debug, Clone, Copy)]
pub struct SimRoadSegmentMarker;

#[derive(Component, Debug, Clone, Copy)]
pub struct SimRailSegmentMarker;

#[must_use]
pub fn validate_road_segment(
    head: BuildSiteTile,
    tail: BuildSiteTile,
    params: &WorldGenParams,
) -> ConstructionValidation {
    let mut required_actions = Vec::new();
    if head == tail {
        return ConstructionValidation {
            valid: false,
            required_actions: vec!["segment needs distinct endpoints".into()],
        };
    }
    if params.width == 0 || params.height == 0 {
        return ConstructionValidation {
            valid: false,
            required_actions: vec!["world bounds unavailable".into()],
        };
    }
    for tile in [head, tail] {
        if tile.x >= params.width || tile.z >= params.height {
            required_actions.push(format!("tile ({},{}) outside world", tile.x, tile.z));
        }
    }
    ConstructionValidation {
        valid: required_actions.is_empty(),
        required_actions,
    }
}

pub fn validate_construction_plans_system(
    mut queue: ResMut<ConstructionPlanQueue>,
    params: Res<WorldGenParams>,
    rail: Res<super::rail::ActiveRailPlacement>,
) {
    for plan in &mut queue.plans {
        if plan.status != ConstructionStatus::Requested {
            continue;
        }
        let validation = match plan.intent.entity_type {
            ConstructionType::RoadSegment { head, tail, .. }
            | ConstructionType::FirebreakSegment { head, tail } => {
                validate_road_segment(head, tail, &params)
            }
            ConstructionType::RailSegment { head, tail } => {
                super::rail::validate_rail_segment(head, tail, 0.0, 0.0, rail.max_slope, &params)
            }
        };
        plan.status = if validation.valid {
            ConstructionStatus::Validated
        } else {
            ConstructionStatus::Failed
        };
    }
}

struct SegmentApplyResult {
    /// The network segment this commit added (undo removes exactly it).
    segment_id: Option<u32>,
    tiles_added: Vec<BuildSiteTile>,
    marker_entities: Vec<Entity>,
    edge_id: Option<TransportEdgeId>,
    construction_record: Option<crate::systems::transport::TransportConstructionRecord>,
}

#[derive(SystemParam)]
pub struct ExecuteHydroOpt<'w> {
    queue: Option<ResMut<'w, crate::substrate::hydrology::HydrologyEventQueue>>,
    coupling: Option<ResMut<'w, crate::substrate::hydrology::HydrologyConstructionCouplingStats>>,
}

/// Bundles fuel-break + optional voxel corridor reserve (keeps execute system ≤16 params).
#[derive(SystemParam)]
pub struct ExecuteSideEffects<'w> {
    fuel_breaks: ResMut<'w, crate::systems::ecology::PendingFuelBreaks>,
    voxel_book: Option<ResMut<'w, crate::strategic::VoxelOccupationBook>>,
    voxel_cfg: Option<Res<'w, crate::strategic::VoxelOccupationConfig>>,
}

/// Corridor network + transport topology writers for plan execute.
#[derive(SystemParam)]
pub struct ExecuteTransportWriters<'w> {
    roads: ResMut<'w, CorridorNetwork>,
    revision: ResMut<'w, ConstructionWorldRevision>,
    topology: ResMut<'w, TransportTopology>,
    fields: ResMut<'w, TransportFieldStore>,
    directory: ResMut<'w, TransportEdgeDirectory>,
    corridor_book: ResMut<'w, CorridorConstructionBook>,
}

/// History / intersection / overlay writers for plan execute.
#[derive(SystemParam)]
pub struct ExecuteHistoryWriters<'w, 's> {
    overlays: Query<'w, 's, &'static mut NetworkDirtyMask, With<ChunkStrategicOverlay>>,
    history: ResMut<'w, super::history::ConstructionHistory>,
    intersections: ResMut<'w, super::roads::IntersectionRegistry>,
}

/// Rail / raster / terrain reads for plan execute.
#[derive(SystemParam)]
pub struct ExecutePlanReads<'w> {
    terrain: ConstructionTerrainConform<'w>,
    rail: Res<'w, super::rail::ActiveRailPlacement>,
    raster_cfg: Option<Res<'w, crate::strategic::StrategicRasterConfig>>,
}

pub fn execute_construction_plans_system(
    mut commands: Commands,
    mut queue: ResMut<ConstructionPlanQueue>,
    transport: ExecuteTransportWriters,
    history_w: ExecuteHistoryWriters,
    reads: ExecutePlanReads,
    mut hydro: ExecuteHydroOpt,
    mut side: ExecuteSideEffects,
    approaches: Option<Res<DoorApproachBook>>,
) {
    let ExecuteTransportWriters {
        mut roads,
        mut revision,
        mut topology,
        mut fields,
        mut directory,
        mut corridor_book,
    } = transport;
    let ExecuteHistoryWriters {
        mut overlays,
        mut history,
        mut intersections,
    } = history_w;
    let ExecutePlanReads {
        terrain,
        rail,
        raster_cfg,
    } = reads;
    let mut executed = false;
    let cells_per_chunk = raster_cfg
        .as_deref()
        .map(|c| c.cells_per_chunk)
        .unwrap_or(bevy::math::UVec2::new(32, 32));
    let blocked_groups = preflight_road_groups(&mut queue, approaches.as_deref(), &roads);
    let queue = &mut *queue;
    for plan in &mut queue.plans {
        if plan.status != ConstructionStatus::Validated {
            continue;
        }
        if blocked_groups.contains(&road_group(plan)) {
            plan.status = ConstructionStatus::Failed;
            continue;
        }
        plan.status = ConstructionStatus::Building;
        let endpoints = match plan.intent.entity_type {
            ConstructionType::RoadSegment { head, tail, .. }
            | ConstructionType::RailSegment { head, tail }
            | ConstructionType::FirebreakSegment { head, tail } => (head, tail),
        };
        let result = match plan.intent.entity_type {
            ConstructionType::RoadSegment { head, tail, tier } => apply_road_segment_to_world(
                &mut commands,
                &mut roads,
                terrain.params.as_ref(),
                &mut topology,
                &mut fields,
                &mut directory,
                &mut corridor_book,
                &mut overlays,
                head,
                tail,
                SimRoadSegmentMarker,
                CorridorKind::Road { tier, lanes: tier.spec().lanes_default },
            ),
            // Grade, curve and water are judged per stretch by the corridor tool
            // (`corridor_tool::check_corridor_path`) before a plan is queued; execute only
            // re-checks bounds (in `apply_road_segment_to_world`).
            ConstructionType::RailSegment { head, tail } => {
                {
                    apply_road_segment_to_world(
                        &mut commands,
                        &mut roads,
                        terrain.params.as_ref(),
                        &mut topology,
                        &mut fields,
                        &mut directory,
                        &mut corridor_book,
                        &mut overlays,
                        head,
                        tail,
                        SimRailSegmentMarker,
                        CorridorKind::Rail { profile: rail.profile_id.clone() },
                    )
                }
            }
            ConstructionType::FirebreakSegment { head, tail } => {
                let tiles = super::tile_visual::build_site_tiles_between(head, tail);
                if tiles.is_empty() {
                    None
                } else {
                    Some(SegmentApplyResult {
                        segment_id: None,
                        tiles_added: tiles,
                        marker_entities: Vec::new(),
                        edge_id: None,
                        construction_record: None,
                    })
                }
            }
        };
        if let Some(apply) = result {
            plan.status = ConstructionStatus::Completed;
            plan.progress = 1.0;
            executed = true;
            let (head, tail) = endpoints;
            for &entity in &apply.marker_entities {
                intersections.register_or_extend(head, entity);
                if tail != head {
                    intersections.register_or_extend(tail, entity);
                }
            }
            if let (Some(segment_id), Some(t)) = (apply.segment_id, plan.bridge) {
                roads.set_bridge_pref(segment_id, t);
            }
            if let (Some(segment_id), true) = (apply.segment_id, plan.charged) {
                roads.mark_charged(segment_id, plan.owner_slot);
            }
            if let (Some(segment_id), Some(kept)) = (apply.segment_id, queue.kept.remove(&plan.id)) {
                roads.set_kept(segment_id, kept);
            }
            if let Some(segment_id) = apply.segment_id {
                super::history::record_road_execution(
                    history.as_mut(),
                    segment_id,
                    roads.segment(segment_id).map_or(
                        CorridorKind::Road { tier: RoadTier::default(), lanes: 2 },
                        |seg| seg.kind.clone(),
                    ),
                    endpoints,
                    apply.tiles_added.clone(),
                    apply.marker_entities,
                    apply.edge_id,
                    apply.construction_record,
                    plan.group,
                );
            }
            // Natural breaks (road/rail) and player firebreaks clear fuel along the strip.
            side.fuel_breaks
                .push(crate::systems::ecology::FuelBreakCommitEvent {
                    tiles: apply.tiles_added.clone(),
                    cells_per_chunk,
                });
            // X2-P1: road/rail corridor reserve into voxel occupation (flag default off).
            if !matches!(
                plan.intent.entity_type,
                ConstructionType::FirebreakSegment { .. }
            ) && side
                .voxel_cfg
                .as_ref()
                .is_some_and(|c| c.commit_authority_enabled)
            {
                if let Some(voxel) = side.voxel_book.as_mut() {
                    let reserve_tiles: Vec<bevy::prelude::IVec2> = apply
                        .tiles_added
                        .iter()
                        .map(|t| bevy::prelude::IVec2::new(t.x as i32, t.z as i32))
                        .collect();
                    voxel.apply_corridor_reserve_mask(&reserve_tiles, true);
                }
            }
            if let (Some(hydro), Some(coupling)) = (hydro.queue.as_mut(), hydro.coupling.as_mut()) {
                if !matches!(plan.intent.entity_type, ConstructionType::FirebreakSegment { .. }) {
                    super::hydro_coupling::emit_road_execute_hydro_dirty(
                        hydro,
                        coupling,
                        plan.id,
                        &apply.tiles_added,
                        cells_per_chunk,
                    );
                }
            }
        } else {
            plan.status = ConstructionStatus::Failed;
        }
    }
    // A line ordered over a standing road, or one whose works just finished, changes which of them
    // a shared section is.
    if roads.graph_is_stale()
        && rebuild_corridor_transport(&roads, &mut topology, &mut fields, &mut directory, &mut corridor_book, &mut overlays)
    {
        roads.graph_rebuilt();
        executed = true;
    }
    if executed {
        revision.revision = revision.revision.wrapping_add(1);
    }
}

fn road_group(plan: &ConstructionPlan) -> (u64, u64) {
    (plan.group, if plan.group == 0 { plan.id } else { 0 })
}

fn tile_center(tile: BuildSiteTile) -> Vec2 {
    Vec2::new(tile.x as f32 + 0.5, tile.z as f32 + 0.5)
}

/// Derive actual network endpoints, not the unrounded assistant/control-point geometry.
/// A discontinuous group is safe only when it touches no claims at all.
fn exact_road_group(
    plans: &[RoadPlanSpec],
    approaches: Option<&DoorApproachBook>,
) -> (Vec<(IVec2, OwnedAccessClaim)>, Option<Vec<Vec2>>) {
    let mut claims = Vec::new();
    let mut path = Vec::new();
    let mut contiguous = true;
    for (intent, _) in plans {
        let ConstructionType::RoadSegment { head, tail, .. } = *intent else {
            contiguous = false;
            continue;
        };
        let (a, b) = (tile_center(head), tile_center(tail));
        claims.extend(road_claims_along_path(approaches, &[a, b]));
        if path.is_empty() {
            path.push(a);
        } else if path.last() != Some(&a) {
            contiguous = false;
        }
        path.push(b);
    }
    claims.sort_by_key(|(tile, _)| (tile.y, tile.x));
    claims.dedup_by_key(|(tile, _)| *tile);
    (claims, contiguous.then_some(path))
}

/// Same line, same ends: the rebuild occupies no tile the standing road does not.
fn rebuilds_standing_road((intent, _): &RoadPlanSpec, roads: &CorridorNetwork) -> bool {
    let ConstructionType::RoadSegment { head, tail, tier } = *intent else { return false };
    tier != RoadTier::Motorway
        && roads.segments.iter().any(|seg| {
            !seg.kind.is_rail()
                && ((seg.head(), seg.tail()) == (head, tail) || (seg.head(), seg.tail()) == (tail, head))
        })
}

/// Recheck complete groups at the sole topology writer. New/changed/removed claims invalidate
/// a preview decision before any sibling writes or bills. Enqueuers without proof cannot take
/// protected tiles; they may only rebuild a line that already stands there (upgrade, repair).
fn preflight_road_groups(
    queue: &mut ConstructionPlanQueue,
    approaches: Option<&DoorApproachBook>,
    roads: &CorridorNetwork,
) -> HashSet<(u64, u64)> {
    let mut groups: HashMap<_, Vec<_>> = HashMap::new();
    let mut pending = HashSet::new();
    for plan in &queue.plans {
        if plan.status == ConstructionStatus::Requested {
            pending.insert(plan.group);
        }
        if plan.status == ConstructionStatus::Validated
            && matches!(plan.intent.entity_type, ConstructionType::RoadSegment { .. })
        {
            groups.entry(road_group(plan)).or_default().push(plan_spec(plan));
        }
    }
    let mut blocked = HashSet::new();
    for (group, plans) in groups {
        let (actual_claims, actual_path) = exact_road_group(&plans, approaches);
        let allowed = if let Some(proof) = queue.road_permits.remove(&group.0) {
            plans == proof.plans
                && road_claims_along_path(approaches, &proof.path) == proof.claims
                && actual_claims == proof.claims
                && match road_reservation_verdict(approaches, &proof.path, proof.tier, proof.endpoint) {
                    RoadReservationVerdict::Clear => true,
                    RoadReservationVerdict::Soft(_) => proof.allow_soft,
                    RoadReservationVerdict::Blocked(_) => false,
                }
                && (actual_claims.is_empty() || actual_path.is_some_and(|path| {
                    match road_reservation_verdict(approaches, &path, proof.tier, proof.endpoint) {
                        RoadReservationVerdict::Clear => true,
                        RoadReservationVerdict::Soft(_) => proof.allow_soft,
                        RoadReservationVerdict::Blocked(_) => false,
                    }
                }))
        } else {
            actual_claims.is_empty() || plans.iter().all(|plan| rebuilds_standing_road(plan, roads))
        };
        if !allowed {
            warn!("construction: road group {group:?} refused due to access reservations");
            blocked.insert(group);
        }
    }
    queue.road_permits.retain(|group, _| pending.contains(group));
    blocked
}

/// J-5: keep intersection / rail-switch books derived from the corridor graph.
pub fn sync_junction_books_from_corridor_system(
    roads: Res<CorridorNetwork>,
    mut intersections: ResMut<super::roads::IntersectionRegistry>,
    mut rail_junctions: ResMut<super::rail::RailJunctionAuthority>,
) {
    if !roads.is_changed() {
        return;
    }
    intersections.sync_junction_tiles_from_network(&roads);
    rail_junctions.sync_from_network(&roads);
}

/// Rebuild the transport graph from the corridor network (one edge per span, road tiers priced
/// by time). The only path from built roads/rail into transport truth.
pub(crate) fn rebuild_corridor_transport(
    roads: &CorridorNetwork,
    topology: &mut TransportTopology,
    fields: &mut TransportFieldStore,
    directory: &mut TransportEdgeDirectory,
    corridor_book: &mut CorridorConstructionBook,
    overlays: &mut Query<&mut NetworkDirtyMask, With<ChunkStrategicOverlay>>,
) -> bool {
    let snap = roads.bake_snapshot(0.5 * ROAD_MARKER_Y_SCALE + ROAD_MARKER_Y_BIAS);
    let before = std::mem::take(&mut directory.by_edge);
    if hydrate_transport_from_snapshot(topology, fields, directory, &snap).is_err() {
        // The old graph still stands, so it needs its directory back.
        directory.by_edge = before;
        return false;
    }
    corridor_book.follow_sections(&before, &directory.by_edge);
    align_corridor_book_with_transport_directory(directory, corridor_book);
    for mut mask in overlays.iter_mut() {
        mask.mask |= NETWORK_DIRTY_FLOW | NETWORK_DIRTY_CONNECTIVITY;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn apply_road_segment_to_world<M: Component + Copy>(
    commands: &mut Commands,
    roads: &mut CorridorNetwork,
    params: &WorldGenParams,
    topology: &mut TransportTopology,
    fields: &mut TransportFieldStore,
    directory: &mut TransportEdgeDirectory,
    corridor_book: &mut CorridorConstructionBook,
    overlays: &mut Query<&mut NetworkDirtyMask, With<ChunkStrategicOverlay>>,
    head: BuildSiteTile,
    tail: BuildSiteTile,
    marker_component: M,
    kind: CorridorKind,
) -> Option<SegmentApplyResult> {
    let validation = validate_road_segment(head, tail, params);
    if !validation.valid {
        if !validation.required_actions.is_empty() {
            bevy::log::debug!(
                target: "construction::pipeline",
                ?head,
                ?tail,
                actions = ?validation.required_actions,
                "road segment rejected"
            );
        }
        return None;
    }
    let segment_id = roads.add_segment(kind, head, tail)?;
    if !rebuild_corridor_transport(roads, topology, fields, directory, corridor_book, overlays) {
        roads.remove_segment(segment_id);
        return None;
    }
    // Only what is new waits to be built: a road that already stood there stays open.
    let spans = roads.sections_of_its_own(segment_id);
    let edges: Vec<TransportEdgeId> =
        spans.iter().filter_map(|(a, b)| find_edge_id_for_segment(directory, *a, *b)).collect();
    for &e in &edges {
        corridor_book.plan_edge(e);
    }
    let bound_edge = edges.first().copied();
    let construction_record = bound_edge.map(planned_construction_record);
    let tiles_added = super::tile_visual::build_site_tiles_between(head, tail);
    let marker_entities = vec![
        spawn_path_marker(commands, roads, head, marker_component, "path", bound_edge),
        spawn_path_marker(commands, roads, tail, marker_component, "path", edges.last().copied()),
    ];
    Some(SegmentApplyResult {
        segment_id: Some(segment_id),
        tiles_added,
        marker_entities,
        edge_id: bound_edge,
        construction_record,
    })
}

fn spawn_path_marker<M: Component + Copy>(
    commands: &mut Commands,
    roads: &mut CorridorNetwork,
    tile: BuildSiteTile,
    marker: M,
    label: &str,
    edge_id: Option<TransportEdgeId>,
) -> Entity {
    let seq = roads.marker_seq;
    roads.marker_seq = roads.marker_seq.saturating_add(1);
    let y = 0.5 * ROAD_MARKER_Y_SCALE + ROAD_MARKER_Y_BIAS;
    let entity = commands
        .spawn((
            marker,
            Transform::from_translation(Vec3::new(tile.x as f32, y, tile.z as f32)),
            Name::new(format!("Sim {label} ({},{}) seq={seq}", tile.x, tile.z)),
        ))
        .id();
    if let Some(eid) = edge_id {
        let binding = SimCorridorEdgeBinding { edge_id: eid };
        debug_assert_eq!(transport_edge_from_binding(&binding), eid);
        commands.entity(entity).insert(binding);
    }
    entity
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::ConstructionPhase;
    use bevy::ecs::system::RunSystemOnce;

    fn rebuild(
        roads: Res<CorridorNetwork>,
        mut topology: ResMut<TransportTopology>,
        mut fields: ResMut<TransportFieldStore>,
        mut directory: ResMut<TransportEdgeDirectory>,
        mut book: ResMut<CorridorConstructionBook>,
        mut overlays: Query<&mut NetworkDirtyMask, With<ChunkStrategicOverlay>>,
    ) {
        assert!(rebuild_corridor_transport(&roads, &mut topology, &mut fields, &mut directory, &mut book, &mut overlays));
    }

    #[test]
    fn roads_keep_their_construction_state_when_one_before_them_goes_or_a_side_road_joins() {
        let t = |x, z| BuildSiteTile { x, z };
        let gravel = || CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 0), t(8, 0));
        let middle = net.add_segment(gravel(), t(0, 20), t(8, 20)).unwrap();
        net.add_segment(gravel(), t(0, 40), t(8, 40));
        net.add_segment(gravel(), t(0, 60), t(8, 60));
        let mut world = World::new();
        world.insert_resource(net);
        world.init_resource::<TransportTopology>();
        world.init_resource::<TransportFieldStore>();
        world.init_resource::<TransportEdgeDirectory>();
        world.init_resource::<CorridorConstructionBook>();
        world.run_system_once(rebuild).unwrap();
        let edge = |world: &World, a, b| {
            find_edge_id_for_segment(world.resource::<TransportEdgeDirectory>(), a, b).expect("section has an edge")
        };
        let phase = |world: &World, a, b| world.resource::<CorridorConstructionBook>().rows[&edge(world, a, b)].phase;
        let unfinished = edge(&world, t(0, 40), t(8, 40));
        world.resource_mut::<CorridorConstructionBook>().plan_edge(unfinished);

        world.resource_mut::<CorridorNetwork>().remove_segment(middle);
        world.run_system_once(rebuild).unwrap();
        assert_ne!(edge(&world, t(0, 40), t(8, 40)), unfinished, "the ids moved up");
        assert_eq!(phase(&world, t(0, 40), t(8, 40)), ConstructionPhase::Planned);
        assert_eq!(phase(&world, t(0, 60), t(8, 60)), ConstructionPhase::Completed);

        world.resource_mut::<CorridorNetwork>().add_segment(gravel(), t(4, 40), t(4, 48));
        world.run_system_once(rebuild).unwrap();
        assert_eq!(phase(&world, t(0, 40), t(4, 40)), ConstructionPhase::Planned);
        assert_eq!(phase(&world, t(4, 40), t(8, 40)), ConstructionPhase::Planned);
        assert_eq!(phase(&world, t(0, 60), t(8, 60)), ConstructionPhase::Completed);
    }

    /// Damages one of four roads, takes up the one before it, then joins a side road to its middle.
    /// Returns the damage on all sections but the two halves of the damaged road.
    fn damage_after_a_removal_and_a_split() -> [f32; 3] {
        let t = |x, z| BuildSiteTile { x, z };
        let gravel = || CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 0), t(8, 0));
        let before = net.add_segment(gravel(), t(0, 20), t(8, 20)).unwrap();
        net.add_segment(gravel(), t(0, 40), t(8, 40));
        net.add_segment(gravel(), t(0, 60), t(8, 60));
        let mut world = World::new();
        world.insert_resource(net);
        world.init_resource::<TransportTopology>();
        world.init_resource::<TransportFieldStore>();
        world.init_resource::<TransportEdgeDirectory>();
        world.init_resource::<CorridorConstructionBook>();
        world.run_system_once(rebuild).unwrap();
        let edge = |world: &World, a, b| {
            find_edge_id_for_segment(world.resource::<TransportEdgeDirectory>(), a, b).expect("section has an edge")
        };
        let hit = edge(&world, t(0, 40), t(8, 40));
        world.resource_mut::<TransportFieldStore>().by_edge.get_mut(&hit).expect("field row").damage = 0.5;

        world.resource_mut::<CorridorNetwork>().remove_segment(before);
        world.run_system_once(rebuild).unwrap();
        world.resource_mut::<CorridorNetwork>().add_segment(gravel(), t(4, 40), t(4, 48));
        world.run_system_once(rebuild).unwrap();
        let damage = |a, b| world.resource::<TransportFieldStore>().by_edge[&edge(&world, a, b)].damage;
        [damage(t(0, 0), t(8, 0)), damage(t(0, 60), t(8, 60)), damage(t(4, 40), t(4, 48))]
    }

    /// T10 of `src/dev/handoff/inv_domain_v1.md`: edge ids shift, the damage must not go to another road.
    /// This pressure fades in seconds; lasting damage is in `RoadConditionBook`, which follows its road.
    #[test]
    fn road_damage_never_moves_to_another_road() {
        assert_eq!(damage_after_a_removal_and_a_split(), [0.0; 3]);
    }

    #[test]
    fn road_segment_validation_rejects_identical_tiles() {
        let tile = BuildSiteTile { x: 2, z: 3 };
        let params = WorldGenParams {
            width: 64,
            height: 64,
            ..Default::default()
        };
        let validation = validate_road_segment(tile, tile, &params);
        assert!(!validation.valid);
    }

    #[test]
    fn road_segment_validation_accepts_in_bounds_pair() {
        let head = BuildSiteTile { x: 1, z: 1 };
        let tail = BuildSiteTile { x: 2, z: 1 };
        let params = WorldGenParams {
            width: 64,
            height: 64,
            ..Default::default()
        };
        let validation = validate_road_segment(head, tail, &params);
        assert!(validation.valid);
    }
}
