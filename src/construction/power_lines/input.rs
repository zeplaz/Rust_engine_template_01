//! Power line path input (PG-1): LMB add bend, live rubber-band, Enter / double-click finish.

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
use super::routing::regenerate_power_line_segments;
use super::snap::{snap_power_endpoint, PowerSnapTarget};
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
        placement.generated_segments = regenerate_power_line_segments(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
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
    mut placement: ResMut<ActivePowerLinePlacement>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
) {
    if !power_line_tool_active(tool.tool) {
        placement.generated_segments.clear();
        return;
    }
    match simulation_tool_pointer(pointer_gate.as_deref()) {
        SimulationToolPointer::Unavailable => return,
        SimulationToolPointer::HeldByChrome => {
            placement.generated_segments.clear();
            return;
        }
        SimulationToolPointer::Free => {}
    }
    let Ok(window) = win.single() else {
        return;
    };
    // PG-1: live rubber-band always (no Ctrl).
    let cursor = cursor_world_on_map(
        &window,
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
        placement.snap_to = target.label();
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
    placement.generated_segments = regenerate_power_line_segments(
        &placement.control_points,
        cursor,
        placement.routing_mode,
        placement.grid_snap,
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

#[derive(Default)]
pub struct PowerClicks {
    last_click: Option<(f64, Vec2)>,
}

const DOUBLE_CLICK_S: f64 = 0.35;
const DOUBLE_CLICK_TILES: f32 = 1.0;

pub fn power_line_path_input_system(
    tool: Res<ActiveBuildTool>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    win: Query<&Window, With<PrimaryWindow>>,
    authority: Option<Res<ViewProjectionAuthority>>,
    desired: Res<MapCameraDesiredRes>,
    map_vp: Res<SimulationMapViewport>,
    params: Res<WorldGenParams>,
    mut placement: ResMut<ActivePowerLinePlacement>,
    mut snap_res: ResMut<UtilityNetworkSnapshotResource>,
    mut graph: ResMut<UtilityGraph>,
    mut works: ResMut<PowerLineWorksBook>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
    mut clicks: Local<PowerClicks>,
) {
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
        placement.generated_segments = regenerate_power_line_segments(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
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
        &window,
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
    let c2 = Vec2::new(world.x, world.z);

    if buttons.just_pressed(MouseButton::Left) {
        let now = time.elapsed_secs_f64();
        let double = clicks.last_click.is_some_and(|(t, p)| {
            now - t <= DOUBLE_CLICK_S && p.distance(c2) <= DOUBLE_CLICK_TILES
        });
        clicks.last_click = Some((now, c2));

        if double && !placement.control_points.is_empty() {
            // Double-click finishes; ensure the end point is on the path.
            if placement
                .control_points
                .last()
                .is_none_or(|last| (*last - world).length_squared() > 0.01)
            {
                placement.control_points.push(world);
                placement.snap_to = target.label();
                placement.generated_segments = regenerate_power_line_segments(
                    &placement.control_points,
                    None,
                    placement.routing_mode,
                    placement.grid_snap,
                );
            }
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

        // Ending on an existing node / tee with ≥1 prior point finishes (like road join).
        let joins = matches!(
            target,
            PowerSnapTarget::Node { .. } | PowerSnapTarget::Tee { .. }
        ) && !placement.control_points.is_empty();

        placement.control_points.push(world);
        if placement.control_points.len() == 1 {
            placement.snap_from = target.label();
        }
        placement.snap_to = target.label();
        placement.generated_segments = regenerate_power_line_segments(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
        );
        if joins {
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
        placement.generated_segments = regenerate_power_line_segments(
            &placement.control_points,
            None,
            placement.routing_mode,
            placement.grid_snap,
        );
    }
}
