//! Power line path input (PG-1): LMB places a node, live rubber-band tail, double-click locks the
//! ghost (tail pinned off, nodes kept), Enter / "Build line" commits the placed nodes.
//! Esc follows the line-tool cascade in `build_mode::apply_build_escape_cancel`: Esc1 pins the
//! tail, Esc2 clears the path, Esc3 drops the tool.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::gui::hud::simulation_pointer_gate::{
    simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer,
};
use crate::gui::{MapCameraDesiredRes, SimulationMapViewport};
use crate::infrastructure::utility::graph::{UtilityGraph, UtilityNetworkSnapshotResource};
use crate::infrastructure::UtilityAuthoringMode;
use crate::infrastructure::UtilityAuthoringTool;
use crate::infrastructure::UtilityNetworkKind;
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::render::PowerMapOverlayPresentation;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use crate::construction::build_tool_authority::{ActiveBuildTool, BuildTool};
use crate::construction::path_feedback::ConstructionPathFeedback;
use crate::construction::roads::cursor_world_on_map;

use super::commit::commit_power_line_to_utility_graph_with_works;
use super::placement::{ActivePowerLinePlacement, PowerLineRoutingMode};
use super::routing::{regenerate_power_line_segments_avoiding, PowerLineBlockers};
use super::snap::{snap_label_for_voltage, snap_power_endpoint, PowerSnapTarget};
use super::works::PowerLineWorksBook;

#[inline]
fn power_line_tool_active(tool: BuildTool) -> bool {
    matches!(tool, BuildTool::PowerLine(_))
}

fn power_path_leaves_map(placement: &ActivePowerLinePlacement, width: u32, height: u32) -> bool {
    crate::construction::path_commit_leaves_generated_map(
        &placement.control_points,
        placement
            .generated_segments
            .iter()
            .flat_map(|seg| [seg.start, seg.end]),
        width,
        height,
    )
}

fn resolve_voltage(tool: BuildTool) -> crate::infrastructure::VoltageClass {
    match tool {
        BuildTool::PowerLine(v) => v,
        _ => crate::infrastructure::VoltageClass::Medium,
    }
}

fn try_finish_power_path(
    placement: &mut ActivePowerLinePlacement,
    snap_res: &mut UtilityNetworkSnapshotResource,
    graph: &mut UtilityGraph,
    works: &mut PowerLineWorksBook,
    voltage: crate::infrastructure::VoltageClass,
    width: u32,
    height: u32,
) {
    // Commit what was placed, never the stretch out to the cursor.
    placement.regenerate_placed_segments();
    if placement.generated_segments.iter().filter(|s| s.valid).count() == 0 {
        return;
    }
    if power_path_leaves_map(placement, width, height) {
        return;
    }
    commit_power_line_to_utility_graph_with_works(
        placement,
        &mut snap_res.0,
        graph,
        Some(works),
        voltage,
    );
}

pub fn sync_power_line_from_build_tool(
    tool: Res<ActiveBuildTool>,
    mut placement: ResMut<ActivePowerLinePlacement>,
    mut authoring: ResMut<UtilityAuthoringTool>,
) {
    if !power_line_tool_active(tool.tool) {
        if authoring.mode == UtilityAuthoringMode::PlacePower {
            authoring.mode = UtilityAuthoringMode::Idle;
        }
        return;
    }
    placement.voltage = resolve_voltage(tool.tool);
    placement.grid_snap = placement.routing_mode == PowerLineRoutingMode::Orthogonal90;
    authoring.mode = UtilityAuthoringMode::PlacePower;
    authoring.active_kind = UtilityNetworkKind::Power;
}

pub fn power_line_routing_mode_hotkey_system(
    keys: Res<ButtonInput<KeyCode>>,
    tool: Res<ActiveBuildTool>,
    mut placement: ResMut<ActivePowerLinePlacement>,
) {
    if !power_line_tool_active(tool.tool) {
        return;
    }
    if keys.just_pressed(KeyCode::KeyO)
        || keys.just_pressed(KeyCode::BracketLeft)
        || keys.just_pressed(KeyCode::BracketRight)
    {
        placement.routing_mode = if keys.just_pressed(KeyCode::BracketLeft) {
            PowerLineRoutingMode::Curved
        } else if keys.just_pressed(KeyCode::BracketRight) {
            PowerLineRoutingMode::Orthogonal90
        } else {
            placement.routing_mode.cycle()
        };
        placement.grid_snap = placement.routing_mode == PowerLineRoutingMode::Orthogonal90;
        placement.generated_segments = regenerate_power_line_segments_avoiding(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
            &placement.blockers_tiles,
        );
    }
}

pub fn update_power_line_path_preview_system(
    tool: Res<ActiveBuildTool>,
    win: Query<&Window, With<PrimaryWindow>>,
    authority: Option<Res<ViewProjectionAuthority>>,
    desired: Res<MapCameraDesiredRes>,
    map_vp: Res<SimulationMapViewport>,
    params: Res<WorldGenParams>,
    graph: Option<Res<UtilityGraph>>,
    blockers: Option<Res<PowerLineBlockers>>,
    mut placement: ResMut<ActivePowerLinePlacement>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
) {
    if let Some(b) = blockers.as_deref() {
        placement.set_blockers_metres(&b.metres);
    }
    if !power_line_tool_active(tool.tool) {
        placement.generated_segments.clear();
        return;
    }
    match power_tail_policy(
        simulation_tool_pointer(pointer_gate.as_deref()),
        placement.snake_suppressed,
    ) {
        PowerTailPolicy::Skip => return,
        PowerTailPolicy::PlacedOnly => {
            // Pointer over a panel or tail pinned: keep the placed ghost (Build stays live).
            placement.regenerate_placed_segments();
            return;
        }
        PowerTailPolicy::FollowCursor => {}
    }
    let Ok(window) = win.single() else {
        return;
    };
    // PG-1: live rubber-band always (no Ctrl).
    let cursor = cursor_world_on_map(
        window,
        pointer_gate.as_deref(),
        authority.as_deref(),
        desired.as_ref(),
        map_vp.as_ref(),
        params.as_ref(),
    )
    .map(|raw| {
        let target = graph.as_deref().map_or_else(
            || PowerSnapTarget::Grid(raw),
            |g| snap_power_endpoint(raw, g, placement.grid_snap),
        );
        placement.snap_to = graph
            .as_deref()
            .map_or_else(|| target.label(), |g| snap_label_for_voltage(&target, g, placement.voltage));
        target.world()
    });
    if let Some(first) = placement.control_points.first() {
        if placement.snap_from.is_empty() {
            placement.snap_from = format!(
                "({}, {})",
                first.x.floor() as i32,
                first.z.floor() as i32
            );
        }
    }
    placement.generated_segments = regenerate_power_line_segments_avoiding(
        &placement.control_points,
        cursor,
        placement.routing_mode,
        placement.grid_snap,
        &placement.blockers_tiles,
    );
}

pub fn sync_power_line_build_preview(
    tool: Res<ActiveBuildTool>,
    placement: Res<ActivePowerLinePlacement>,
    mut preview: ResMut<crate::construction::BuildPlacementPreview>,
    mut feedback: ResMut<ConstructionPathFeedback>,
) {
    if !power_line_tool_active(tool.tool) {
        return;
    }
    let valid_count = placement
        .generated_segments
        .iter()
        .filter(|s| s.valid)
        .count();
    let invalid = placement
        .generated_segments
        .iter()
        .any(|s| !s.valid && placement.generated_segments.len() > 1);
    preview.report = crate::strategic::SitePlacementValidation {
        allows_commit: valid_count > 0 && !invalid,
        errors: if invalid {
            vec!["invalid power line segment in path".into()]
        } else {
            Vec::new()
        },
        ..Default::default()
    };
    feedback.required_actions.clear();
    let summary = placement.path_summary();
    if invalid {
        feedback
            .required_actions
            .push("blocked: diagonal not allowed in 90° mode".into());
    } else if !summary.notes.is_empty() {
        feedback.required_actions.push(summary.notes);
    }
}

pub fn sync_power_line_preview_overlay_system(
    tool: Res<ActiveBuildTool>,
    placement: Res<ActivePowerLinePlacement>,
    mut presentation: ResMut<PowerMapOverlayPresentation>,
) {
    presentation.preview_segments.clear();
    if !power_line_tool_active(tool.tool) {
        return;
    }
    for seg in &placement.generated_segments {
        if !seg.valid {
            continue;
        }
        presentation.preview_segments.push((
            Vec2::new(seg.start.x, seg.start.z),
            Vec2::new(seg.end.x, seg.end.z),
            placement.voltage,
        ));
    }
}

/// What the live preview draws this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerTailPolicy {
    /// No pointer information: leave last frame's preview.
    Skip,
    /// Placed nodes only (pointer over UI chrome, or tail pinned by Esc / double-click).
    PlacedOnly,
    /// Placed nodes plus the rubber-band tail to the cursor.
    FollowCursor,
}

#[must_use]
pub(crate) fn power_tail_policy(pointer: SimulationToolPointer, snake_suppressed: bool) -> PowerTailPolicy {
    match pointer {
        SimulationToolPointer::Unavailable => PowerTailPolicy::Skip,
        SimulationToolPointer::HeldByChrome => PowerTailPolicy::PlacedOnly,
        SimulationToolPointer::Free if snake_suppressed => PowerTailPolicy::PlacedOnly,
        SimulationToolPointer::Free => PowerTailPolicy::FollowCursor,
    }
}

#[derive(Default)]
pub struct PowerClicks {
    last_click: Option<(f64, Vec2)>,
}

const DOUBLE_CLICK_S: f64 = 0.35;
const DOUBLE_CLICK_TILES: f32 = 1.0;

/// Result of one left click on the map with the power line tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerClickOutcome {
    /// A node was added; the tail keeps following the cursor.
    Placed,
    /// Double-click: the ghost is locked (tail pinned) so the player can press "Build line".
    Locked,
    /// The click snapped onto an existing node / tee: commit the path now (like a road join).
    Finish,
    /// Second click of a double-click with nothing to lock.
    Ignored,
}

/// Pure click step (place / double-click lock / join-finish) — shared by the system and tests.
pub(crate) fn apply_power_line_click(
    placement: &mut ActivePowerLinePlacement,
    clicks: &mut PowerClicks,
    now: f64,
    world: Vec3,
    snap_label: String,
    snaps_to_existing: bool,
) -> PowerClickOutcome {
    let c2 = Vec2::new(world.x, world.z);
    let double = clicks
        .last_click
        .is_some_and(|(t, p)| now - t <= DOUBLE_CLICK_S && p.distance(c2) <= DOUBLE_CLICK_TILES);
    clicks.last_click = Some((now, c2));

    if double {
        // A third click starts a fresh gesture, not another double.
        clicks.last_click = None;
        if placement.control_points.is_empty() {
            // The first click already finished on a node: don't start a stray path.
            return PowerClickOutcome::Ignored;
        }
        // The first click of the double already placed the node (within DOUBLE_CLICK_TILES of
        // this one): never add a near-duplicate node at the lock point.
        if placement.control_points.len() < 2 {
            return PowerClickOutcome::Ignored;
        }
        placement.suppress_snake();
        return PowerClickOutcome::Locked;
    }

    // A map click after an Esc-pin / lock resumes the tail for the next stretch.
    placement.snake_suppressed = false;
    let joins = snaps_to_existing && !placement.control_points.is_empty();
    placement.control_points.push(world);
    if placement.control_points.len() == 1 {
        placement.snap_from = snap_label.clone();
    }
    placement.snap_to = snap_label;
    placement.regenerate_placed_segments();
    if joins {
        PowerClickOutcome::Finish
    } else {
        PowerClickOutcome::Placed
    }
}

/// Pointer / keyboard / tool inputs for power-line pathing.
#[derive(SystemParam)]
pub struct PowerLinePathDevices<'w, 's> {
    tool: Res<'w, ActiveBuildTool>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    time: Res<'w, Time<Real>>,
    win: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    pointer_gate: Option<Res<'w, SimulationMapPointerGate>>,
    clicks: Local<'s, PowerClicks>,
}

/// Camera / map projection reads for power-line pathing.
#[derive(SystemParam)]
pub struct PowerLinePathMapReads<'w> {
    authority: Option<Res<'w, ViewProjectionAuthority>>,
    desired: Res<'w, MapCameraDesiredRes>,
    map_vp: Res<'w, SimulationMapViewport>,
    params: Res<'w, WorldGenParams>,
}

/// Placement / graph / works writers for power-line pathing.
#[derive(SystemParam)]
pub struct PowerLinePathWriters<'w> {
    placement: ResMut<'w, ActivePowerLinePlacement>,
    snap_res: ResMut<'w, UtilityNetworkSnapshotResource>,
    graph: ResMut<'w, UtilityGraph>,
    works: ResMut<'w, PowerLineWorksBook>,
}

pub fn power_line_path_input_system(
    devices: PowerLinePathDevices,
    map: PowerLinePathMapReads,
    writers: PowerLinePathWriters,
) {
    let PowerLinePathDevices {
        tool,
        buttons,
        keys,
        time,
        win,
        pointer_gate,
        mut clicks,
    } = devices;
    let PowerLinePathMapReads {
        authority,
        desired,
        map_vp,
        params,
    } = map;
    let PowerLinePathWriters {
        mut placement,
        mut snap_res,
        mut graph,
        mut works,
    } = writers;

    if !power_line_tool_active(tool.tool) {
        return;
    }
    let voltage = resolve_voltage(tool.tool);

    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        try_finish_power_path(
            placement.as_mut(),
            snap_res.as_mut(),
            graph.as_mut(),
            works.as_mut(),
            voltage,
            params.width,
            params.height,
        );
        return;
    }
    if keys.just_pressed(KeyCode::Backspace) {
        placement.control_points.pop();
        if placement.control_points.is_empty() {
            placement.snap_from.clear();
        }
        placement.generated_segments = regenerate_power_line_segments_avoiding(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
            &placement.blockers_tiles,
        );
        return;
    }

    if simulation_tool_pointer(pointer_gate.as_deref()) != SimulationToolPointer::Free {
        return;
    }
    let Ok(window) = win.single() else {
        return;
    };
    let Some(raw) = cursor_world_on_map(
        window,
        pointer_gate.as_deref(),
        authority.as_deref(),
        desired.as_ref(),
        map_vp.as_ref(),
        params.as_ref(),
    ) else {
        return;
    };
    let target = snap_power_endpoint(raw, graph.as_ref(), placement.grid_snap);
    let world = target.world();

    if buttons.just_pressed(MouseButton::Left) {
        let joins = matches!(
            target,
            PowerSnapTarget::Node { .. } | PowerSnapTarget::Tee { .. }
        );
        let outcome = apply_power_line_click(
            placement.as_mut(),
            &mut clicks,
            time.elapsed_secs_f64(),
            world,
            snap_label_for_voltage(&target, graph.as_ref(), voltage),
            joins,
        );
        if outcome == PowerClickOutcome::Finish {
            try_finish_power_path(
                placement.as_mut(),
                snap_res.as_mut(),
                graph.as_mut(),
                works.as_mut(),
                voltage,
                params.width,
                params.height,
            );
        }
    }

    if buttons.just_pressed(MouseButton::Right) {
        placement.control_points.pop();
        if placement.control_points.is_empty() {
            placement.snap_from.clear();
            placement.snap_to.clear();
        }
        placement.generated_segments = regenerate_power_line_segments_avoiding(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
            &placement.blockers_tiles,
        );
    }
}

#[cfg(test)]
mod power_line_tool_state_tests {
    use super::*;

    fn p(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    /// Place nodes at well-separated times (no accidental double-click).
    fn placed_path(points: &[Vec3]) -> (ActivePowerLinePlacement, PowerClicks) {
        let mut placement = ActivePowerLinePlacement::default();
        let mut clicks = PowerClicks::default();
        for (i, &pt) in points.iter().enumerate() {
            let out = apply_power_line_click(&mut placement, &mut clicks, i as f64 * 2.0, pt, String::new(), false);
            assert_eq!(out, PowerClickOutcome::Placed);
        }
        (placement, clicks)
    }

    #[test]
    fn power_line_click_places_node_and_keeps_tail_live() {
        let (placement, _) = placed_path(&[p(2.5, 2.5), p(10.5, 2.5)]);
        assert_eq!(placement.control_points.len(), 2);
        assert!(!placement.snake_suppressed);
        assert!(placement.generated_segments.iter().any(|s| s.valid), "placed nodes give a ghost");
    }

    #[test]
    fn power_line_double_click_locks_ghost_without_committing() {
        let (mut placement, mut clicks) = placed_path(&[p(2.5, 2.5)]);
        let t = 10.0;
        let first = apply_power_line_click(&mut placement, &mut clicks, t, p(10.5, 2.5), String::new(), false);
        assert_eq!(first, PowerClickOutcome::Placed);
        let second = apply_power_line_click(&mut placement, &mut clicks, t + 0.1, p(10.6, 2.5), String::new(), false);
        assert_eq!(second, PowerClickOutcome::Locked);
        assert!(placement.snake_suppressed, "double-click pins the tail");
        assert_eq!(placement.control_points.len(), 2, "no duplicate node at the lock point");
        assert!(placement.generated_segments.iter().any(|s| s.valid), "locked ghost stays buildable");
        // Pinned tail: the preview draws placed nodes only, even with the pointer on the map.
        assert_eq!(
            power_tail_policy(SimulationToolPointer::Free, placement.snake_suppressed),
            PowerTailPolicy::PlacedOnly
        );
        // A later map click resumes the tail and places the next node.
        let next = apply_power_line_click(&mut placement, &mut clicks, t + 5.0, p(10.5, 12.5), String::new(), false);
        assert_eq!(next, PowerClickOutcome::Placed);
        assert!(!placement.snake_suppressed);
        assert_eq!(placement.control_points.len(), 3);
    }

    #[test]
    fn power_line_double_click_on_single_node_is_ignored() {
        let mut placement = ActivePowerLinePlacement::default();
        let mut clicks = PowerClicks::default();
        apply_power_line_click(&mut placement, &mut clicks, 1.0, p(2.5, 2.5), String::new(), false);
        let out = apply_power_line_click(&mut placement, &mut clicks, 1.1, p(2.5, 2.5), String::new(), false);
        assert_eq!(out, PowerClickOutcome::Ignored);
        assert_eq!(placement.control_points.len(), 1);
        assert!(!placement.snake_suppressed);
    }

    #[test]
    fn power_line_click_on_existing_node_requests_finish() {
        let (mut placement, mut clicks) = placed_path(&[p(2.5, 2.5)]);
        let out = apply_power_line_click(&mut placement, &mut clicks, 50.0, p(10.5, 2.5), "node".into(), true);
        assert_eq!(out, PowerClickOutcome::Finish);
    }

    #[test]
    fn power_line_pointer_over_ui_keeps_placed_nodes() {
        let (mut placement, _) = placed_path(&[p(2.5, 2.5), p(10.5, 2.5)]);
        // Pointer moves onto the tool card: preview falls back to placed-only, never clears.
        let policy = power_tail_policy(SimulationToolPointer::HeldByChrome, placement.snake_suppressed);
        assert_eq!(policy, PowerTailPolicy::PlacedOnly);
        placement.regenerate_placed_segments();
        assert_eq!(placement.control_points.len(), 2);
        assert!(placement.generated_segments.iter().any(|s| s.valid), "Build line stays enabled");
        assert_eq!(
            power_tail_policy(SimulationToolPointer::Free, false),
            PowerTailPolicy::FollowCursor
        );
        assert_eq!(
            power_tail_policy(SimulationToolPointer::Unavailable, false),
            PowerTailPolicy::Skip
        );
    }

    #[test]
    fn power_line_commit_builds_placed_nodes_not_the_tail() {
        let (mut placement, _) = placed_path(&[p(2.5, 2.5), p(10.5, 2.5)]);
        let placed = placement.generated_segments.len();
        // Live tail out to the cursor.
        placement.generated_segments = regenerate_power_line_segments_avoiding(
            &placement.control_points,
            Some(p(10.5, 20.5)),
            placement.routing_mode,
            placement.grid_snap,
            &placement.blockers_tiles,
        );
        assert!(placement.generated_segments.len() > placed);
        placement.regenerate_placed_segments();
        assert_eq!(placement.generated_segments.len(), placed);
    }
}
