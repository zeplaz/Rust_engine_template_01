//! Corridor path input (roads of every tier, rail, firebreaks — one tool, PLAN-ROADS-v1 RD-6).
//!
//! Click to start, click to add a bend; double-click, Enter, or click an existing line to finish;
//! Backspace / RMB removes the last point; Esc cancels; Shift locks the stretch to 15° steps;
//! drag a placed point to move it. The preview follows the cursor from the first click (no
//! modifier) and every stretch is judged live by [`check_corridor_path`]. Over a HUD panel the
//! rubber band drops so the ghost stays at the last clicked point (not the panel edge).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::construction::map_egui_projection::ConstructionMapProjection;
use crate::construction::map_pick_params::ConstructionMapPick;
use crate::gui::hud::simulation_pointer_gate::{
    simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer,
};
use crate::gui::{MapCameraDesired, SimulationMapViewport};
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use crate::construction::build_tool_authority::{ActiveBuildTool, BuildTool};
use crate::construction::construction_pipeline::ConstructionPlanQueue;
use crate::construction::corridor_link::{CorridorLinkCommand, LinkKind};
use crate::construction::corridor_tool::{
    check_corridor_path, commit_corridor_path, mode_spec, summarize_path, CorridorToolKind,
    StretchCheck, StretchVerdict,
};
use crate::construction::driveway::{
    road_plan_point, road_reservation_verdict, RoadEndpoint, RoadReservationVerdict,
};
use crate::construction::path_feedback::ConstructionPathFeedback;
use crate::construction::sessions::ActiveToolSession;
use crate::construction::snap::{snap_placement, RoadSnapSettings, SnapTarget};
use crate::construction::studio_entrance::{DoorApproachBook, OwnedAccessClaim};
use crate::construction::terrain_conform::{conform_vec3, sample_height_norm};

use super::placement::{ActiveRoadPlacement, RoadSegmentPreview};
use super::spline::catmull_rom_chain;

/// The corridor kind the active tool lays, if it is a path tool.
#[must_use]
pub fn corridor_tool_kind(tool: BuildTool) -> Option<CorridorToolKind> {
    match tool {
        BuildTool::Road(tier) => Some(CorridorToolKind::Road(tier)),
        BuildTool::Rail(_) => Some(CorridorToolKind::Rail),
        BuildTool::Firebreak => Some(CorridorToolKind::Firebreak),
        _ => None,
    }
}

/// Cursor → map point `Vec3(x, 0, row)` in the presentation on screen.
///
/// PixelWorld3D: the gate's voxel ray hit ([`SimulationMapPointerGate::pixel_world_pick`]) — never the
/// top-down ortho. Top-down: the tactical ortho via [`ConstructionMapProjection`].
#[must_use]
pub fn cursor_world_on_map(
    window: &Window,
    gate: Option<&SimulationMapPointerGate>,
    authority: Option<&ViewProjectionAuthority>,
    desired: &MapCameraDesired,
    map_vp: &SimulationMapViewport,
    params: &WorldGenParams,
) -> Option<Vec3> {
    if let Some(hit) = gate.and_then(SimulationMapPointerGate::pixel_world_pick) {
        return hit.map(|xy| Vec3::new(xy.x, 0.0, xy.y));
    }
    let cursor_px = window.cursor_position()?;
    let proj = ConstructionMapProjection::resolve(authority, desired, map_vp, params);
    let xy = proj.cursor_world_xy(cursor_px)?;
    Some(Vec3::new(xy.x, 0.0, xy.y))
}

/// Shift: keep the stretch from `from` to `to` on a 15° heading, same length.
fn angle_locked(from: Vec3, to: Vec3) -> Vec3 {
    let d = Vec2::new(to.x - from.x, to.z - from.z);
    let len = d.length();
    if len < 1e-3 {
        return to;
    }
    let step = 15f32.to_radians();
    let a = (d.y.atan2(d.x) / step).round() * step;
    Vec3::new(from.x + a.cos() * len, to.y, from.z + a.sin() * len)
}

/// Target spline piece length (tiles) and the shortest piece kept.
const CURVE_PIECE_TILES: f32 = 2.0;
const MIN_PIECE_TILES: f32 = 1.2;

/// Sampled path (tile units): straight between points, or a Catmull-Rom curve through them.
fn sample_path(points: &[Vec3], curved: bool) -> Vec<Vec2> {
    let chain = if curved && points.len() >= 3 {
        // Pieces about 2 tiles long (1–6 per control stretch).
        let longest = points.windows(2).map(|w| Vec2::new(w[1].x - w[0].x, w[1].z - w[0].z).length()).fold(0.0_f32, f32::max);
        let per = ((longest / CURVE_PIECE_TILES).round() as usize).clamp(1, 6);
        catmull_rom_chain(points, per)
    } else {
        points.to_vec()
    };
    let mut out: Vec<Vec2> = Vec::with_capacity(chain.len());
    for p in chain.iter().map(|p| Vec2::new(p.x, p.z)) {
        // Drop spline points closer than a piece to the last kept one (keeps the end point).
        if out.last().is_some_and(|l: &Vec2| l.distance(p) < MIN_PIECE_TILES) {
            continue;
        }
        out.push(p);
    }
    if let (Some(&end), Some(last)) = (chain.last(), out.last_mut()) {
        *last = Vec2::new(end.x, end.z);
    }
    out.dedup_by(|a, b| a.distance(*b) < 0.05);
    out
}

/// Width the active kind draws at.
pub fn sync_road_placement_width_from_tool(tool: Res<ActiveBuildTool>, mut placement: ResMut<ActiveRoadPlacement>) {
    if let Some(kind) = corridor_tool_kind(tool.tool) {
        let w = mode_spec(kind).width;
        if placement.width != w {
            placement.width = w;
        }
    }
}

/// Construction world reads the road path preview needs (keeps the system ≤ 8 params while it
/// also reads the live reservation book, ACCESS-ROAD-WRITE).
#[derive(SystemParam)]
pub struct RoadPathWorld<'w> {
    pub roads: Res<'w, crate::construction::CorridorNetwork>,
    pub approaches: Option<Res<'w, DoorApproachBook>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoadReservationConsent {
    kind: CorridorToolKind,
    stretches: Vec<([u32; 2], [u32; 2], Option<crate::infrastructure::bridge_types::BridgeType>)>,
    claims: Vec<(IVec2, OwnedAccessClaim)>,
}

fn reservations_for_checks(
    checks: &[StretchCheck],
    kind: CorridorToolKind,
    reservations: Option<&DoorApproachBook>,
) -> RoadReservationVerdict {
    let CorridorToolKind::Road(tier) = kind else { return RoadReservationVerdict::Clear };
    let path = road_proposal_path(checks);
    road_reservation_verdict(reservations, &path, tier, RoadEndpoint::Freehand)
}

fn road_proposal_path(checks: &[StretchCheck]) -> Vec<Vec2> {
    let mut path: Vec<_> = checks.first().map(|first| first.a).into_iter()
        .chain(checks.iter().map(|check| check.b))
        .map(road_plan_point)
        .collect();
    path.dedup();
    path
}

fn blocked_reservation_message(tile: IVec2) -> String {
    format!("road crosses a protected access reservation at ({},{})", tile.x, tile.y)
}

fn mark_reservation_blocked(
    checks: &mut [StretchCheck],
    kind: CorridorToolKind,
    reservations: Option<&DoorApproachBook>,
) {
    if let RoadReservationVerdict::Blocked(tile) = reservations_for_checks(checks, kind, reservations) {
        for check in checks {
            check.verdict = StretchVerdict::Blocked(blocked_reservation_message(tile));
            check.bridge = None;
        }
    }
}

/// Live preview: snapped cursor, the placed path and the stretch to the cursor, each judged.
#[allow(clippy::too_many_arguments)]
pub fn update_road_path_preview_system(
    tool: Res<ActiveBuildTool>,
    keys: Res<ButtonInput<KeyCode>>,
    pick: ConstructionMapPick,
    snap: Res<RoadSnapSettings>,
    world: RoadPathWorld,
    mut placement: ResMut<ActiveRoadPlacement>,
    mut feedback: ResMut<ConstructionPathFeedback>,
    water: WaterTileProbe,
) {
    let RoadPathWorld { roads, approaches } = world;
    let reservations_changed = approaches.as_ref().is_some_and(|book| book.is_changed());
    let approaches = approaches.as_deref();
    let Some(kind) = corridor_tool_kind(tool.tool) else {
        if !placement.generated_segments.is_empty() || placement.cursor.is_some() {
            placement.clear_path();
            placement.cursor = None;
        }
        return;
    };
    let rail = kind == CorridorToolKind::Rail;
    let pointer = crate::gui::hud::simulation_pointer_gate::simulation_tool_pointer(pick.gate.as_deref());
    let over_panel = pointer != SimulationToolPointer::Free && !placement.assist_requested;
    // Esc-pin or over a panel: no rubber-band snake — locked click points only (Build / Enter).
    let hold_snake = placement.snake_suppressed || over_panel;
    if hold_snake {
        placement.cursor = None;
        placement.cursor_joins_line = false;
    } else {
        let cursor = pick.cursor_world().map(|raw| {
            let placed = snap_placement(raw, snap.as_ref(), roads.as_ref(), rail);
            feedback.snap_hint = placed.target.as_ref().map(SnapTarget::hint_label);
            let joins = placed.target.as_ref().is_some_and(SnapTarget::joins_line);
            let mut w = placed.world;
            let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            if shift && !joins {
                if let Some(&last) = placement.control_points.last() {
                    w = angle_locked(last, w);
                }
            }
            (conform_vec3(w, pick.params.as_ref(), pick.height_grid()), joins)
        });
        placement.cursor = cursor.map(|c| c.0);
        placement.cursor_joins_line = cursor.is_some_and(|c| c.1);
    }

    // Nothing moved: the checks from last frame still hold.
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let q = |v: f32| (v * 64.0).round() as i64;
        for p in placement.control_points.iter().chain(placement.cursor.iter()) {
            (q(p.x), q(p.z)).hash(&mut h);
        }
        (placement.control_points.len(), placement.dragging, roads.revision, kind == CorridorToolKind::Rail).hash(&mut h);
        format!("{kind:?}{:?}{}", placement.bridge_choice, placement.use_curved_preview).hash(&mut h);
        h.finish()
    };
    if key == placement.preview_key && !reservations_changed && !placement.finish_requested
        && !placement.assist_requested && !placement.live_checks.is_empty()
    {
        return;
    }
    placement.preview_key = key;
    let params = pick.params.as_ref();
    let grid = pick.height_grid();
    let ground = |p: Vec2| sample_height_norm(p.x, p.y, params, grid) * params.elevation_range_m;
    let wet = |t: IVec2| water.depth_m(t);
    let map = UVec2::new(params.width, params.height);
    let curved = placement.use_curved_preview && kind != CorridorToolKind::Firebreak;

    // G: route assist from the last point to the cursor (adds the bends as control points).
    if std::mem::take(&mut placement.assist_requested) {
        if let (Some(last), Some(c)) = (placement.control_points.last().copied(), placement.cursor) {
            let route = crate::construction::corridor_tool::assist_route(
                Vec2::new(last.x, last.z),
                Vec2::new(c.x, c.z),
                kind,
                &ground,
                &wet,
                roads.as_ref(),
                map,
            );
            placement.assist_note = match route {
                Some(pts) => {
                    for p in pts {
                        placement.control_points.push(conform_vec3(Vec3::new(p.x, 0.0, p.y), params, grid));
                    }
                    None
                }
                None => Some("route assist: no way within this line's grade found".into()),
            };
        }
    }
    let placed = sample_path(&placement.control_points, curved);
    let mut checks = if placed.len() >= 2 {
        check_corridor_path(&placed, kind, &ground, &wet, roads.as_ref(), map)
    } else {
        Vec::new()
    };
    crate::construction::corridor_tool::apply_bridge_choice(&mut checks, placement.bridge_choice);
    let mut live_points = placement.control_points.clone();
    if let (Some(c), None) = (placement.cursor, placement.dragging) {
        if live_points.last().is_none_or(|l| Vec2::new(l.x - c.x, l.z - c.z).length() > 0.3) && !live_points.is_empty() {
            live_points.push(c);
        }
    }
    let live = sample_path(&live_points, curved);
    let mut live_checks = if live.len() >= 2 {
        check_corridor_path(&live, kind, &ground, &wet, roads.as_ref(), map)
    } else {
        Vec::new()
    };
    crate::construction::corridor_tool::apply_bridge_choice(&mut live_checks, placement.bridge_choice);
    mark_reservation_blocked(&mut live_checks, kind, approaches);
    let width = placement.width;
    let segs = live_checks
        .iter()
        .map(|c| RoadSegmentPreview {
            start: conform_vec3(Vec3::new(c.a.x, 0.0, c.a.y), params, grid),
            end: conform_vec3(Vec3::new(c.b.x, 0.0, c.b.y), params, grid),
            width,
            valid: c.verdict.buildable(),
            works: matches!(c.verdict, crate::construction::corridor_tool::StretchVerdict::Works(_)),
        })
        .collect();
    placement.summary = summarize_path(&live_checks, kind);
    if let RoadReservationVerdict::Soft(claims) = reservations_for_checks(&live_checks, kind, approaches) {
        if let Some((tile, _)) = claims.first() {
            placement.summary.notes.insert(0, format!(
                "Road overlaps {} soft access tile(s), first at ({},{}). Finish, then confirm with Build or Enter.",
                claims.len(), tile.x, tile.y,
            ));
        }
    }
    if let Some(note) = placement.assist_note.clone() {
        placement.summary.notes.insert(0, note);
    }
    placement.checks = checks;
    placement.live_checks = live_checks;
    placement.generated_segments = segs;
}

/// HUD feedback + placement report from the live checks.
pub fn sync_road_path_build_preview(
    tool: Res<ActiveBuildTool>,
    placement: Res<ActiveRoadPlacement>,
    mut preview: ResMut<crate::construction::BuildPlacementPreview>,
    mut feedback: ResMut<ConstructionPathFeedback>,
) {
    if corridor_tool_kind(tool.tool).is_none() {
        if !feedback.required_actions.is_empty() {
            feedback.required_actions.clear();
        }
        return;
    }
    if feedback.required_actions != placement.summary.notes {
        feedback.required_actions = placement.summary.notes.clone();
    }
    let ok = placement.checks.iter().any(|c| c.verdict.buildable())
        && placement.live_checks.iter().any(|c| c.verdict.buildable());
    preview.report = crate::strategic::SitePlacementValidation {
        valid: ok,
        allows_commit: ok,
        errors: placement
            .live_checks
            .iter()
            .filter_map(|c| match &c.verdict {
                crate::construction::corridor_tool::StretchVerdict::Blocked(why) => Some(why.clone()),
                _ => None,
            })
            .take(2)
            .collect(),
        ..Default::default()
    };
}

/// Commit the placed path's buildable stretches; keep the last point as the next start when the
/// session draws continuous paths. Partial / blocked finishes ask the link book (via its
/// [`CorridorLinkCommand`] queue) to record an intent.
pub fn finish_corridor_path(
    placement: &mut ActiveRoadPlacement,
    kind: CorridorToolKind,
    queue: &mut ConstructionPlanQueue,
    session: &mut ActiveToolSession,
    links: Option<&mut MessageWriter<CorridorLinkCommand>>,
    reservations: Option<&DoorApproachBook>,
    confirm: bool,
) -> usize {
    let from3 = placement.control_points.first().copied();
    let to3 = placement.control_points.last().copied();
    let reservation_verdict = reservations_for_checks(&placement.checks, kind, reservations);
    let allow_soft = matches!(&reservation_verdict, RoadReservationVerdict::Soft(_));
    match reservation_verdict {
        RoadReservationVerdict::Blocked(tile) => {
            placement.reservation_consent = None;
            placement.summary.notes.insert(0, blocked_reservation_message(tile));
            return 0;
        }
        RoadReservationVerdict::Soft(claims) => {
            let proposal = RoadReservationConsent {
                kind,
                stretches: placement.checks.iter().map(|check| (
                    check.a.to_array().map(f32::to_bits),
                    check.b.to_array().map(f32::to_bits),
                    check.bridge.map(|bridge| bridge.kind),
                )).collect(),
                claims,
            };
            if !confirm || placement.reservation_consent.as_ref() != Some(&proposal) {
                placement.reservation_consent = Some(proposal);
                placement.summary.notes.insert(0, "Confirm this road's soft access overlap with Build or Enter.".into());
                return 0;
            }
        }
        RoadReservationVerdict::Clear if placement.reservation_consent.take().is_some() => {
            placement.summary.notes.insert(0, "Access claims changed. Inspect the updated path before finishing.".into());
            return 0;
        }
        RoadReservationVerdict::Clear => {}
    }
    let checks = std::mem::take(&mut placement.checks);
    // ACCESS-ROAD-ATOMIC: a finish whose stretches are all blocked (or empty) is rejected
    // atomically — commit never runs, so the plan queue (and therefore the transport topology and
    // the bill the execute funnel writes) stays untouched. `commit_corridor_path` would otherwise
    // advance the queue's group counter even though it enqueues no plan.
    let n = if checks.iter().any(|c| c.verdict.buildable()) {
        commit_corridor_path(&checks, kind, queue)
    } else {
        0
    };
    if n > 0 {
        queue.yard_plans.extend(placement.yard.take());
        if let CorridorToolKind::Road(tier) = kind {
            let group = queue.plans.last().expect("committed road group").group;
            queue.record_road_permit(
                group, road_proposal_path(&checks), tier, RoadEndpoint::Freehand, reservations, allow_soft,
            );
        }
    }
    if let (Some(links), Some(from3), Some(to3), Some(link_kind)) = (links, from3, to3, link_kind_of(kind)) {
        links.write(CorridorLinkCommand::NotePlacementGaps {
            owner_slot: 0,
            kind: link_kind,
            from: Vec2::new(from3.x, from3.z),
            to: Vec2::new(to3.x, to3.z),
            checks: checks.clone(),
            queued: n as u32,
        });
    }
    let last = to3;
    placement.clear_path();
    if n > 0 {
        session.record_commit();
        if session.continuous_path {
            if let Some(p) = last {
                placement.control_points.push(p);
            }
        }
    }
    n
}

fn link_kind_of(kind: CorridorToolKind) -> Option<LinkKind> {
    match kind {
        CorridorToolKind::Road(t) => Some(LinkKind::Road(t)),
        CorridorToolKind::Rail => Some(LinkKind::Rail),
        CorridorToolKind::Firebreak => None,
    }
}

/// A right press released this soon (s) and this close (logical px) is a click (take back a
/// point); longer or further is a map pan.
const RMB_CLICK_S: f64 = 0.3;
const RMB_CLICK_PX: f32 = 6.0;

/// Click memory of the corridor tool: last left click (double-click) and the right press.
#[derive(Default)]
pub struct CorridorClicks {
    last_click: Option<(f64, Vec2)>,
    rmb_down: Option<(f64, Vec2)>,
}

/// A second click this soon (s) and this close (tiles) finishes the path.
const DOUBLE_CLICK_S: f64 = 0.35;
const DOUBLE_CLICK_TILES: f32 = 1.0;
/// A press this close (tiles) to a placed point grabs it for dragging.
const GRAB_TILES: f32 = 0.8;

/// Clicks and keys for the corridor tool.
#[allow(clippy::too_many_arguments)]
pub fn road_path_input_system(
    tool: Res<ActiveBuildTool>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mut placement: ResMut<ActiveRoadPlacement>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
    mut clicks: Local<CorridorClicks>,
) {
    if corridor_tool_kind(tool.tool).is_none() {
        return;
    }
    // Esc is handled by the build cancel (`build_mode::build_escape_cancel_system`): first Esc
    // clears the path, the next drops the tool.
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        placement.request_finish();
        return;
    }
    if keys.just_pressed(KeyCode::Backspace) {
        placement.control_points.pop();
        return;
    }
    if keys.just_pressed(KeyCode::KeyG) {
        placement.assist_requested = true;
        return;
    }
    // T: next bridge type that spans every crossing of the path (wraps back to the cheapest).
    if keys.just_pressed(KeyCode::KeyT) {
        let choices = crate::construction::corridor_tool::bridge_choices(&placement.live_checks);
        let now = placement.live_checks.iter().find_map(|c| c.bridge.map(|b| b.kind));
        let at = now.and_then(|t| choices.iter().position(|c| *c == t));
        placement.bridge_choice = match at {
            Some(i) if i + 1 < choices.len() => Some(choices[i + 1]),
            _ => choices.first().copied(),
        };
        return;
    }
    let pointer = simulation_tool_pointer(pointer_gate.as_deref());
    if pointer != SimulationToolPointer::Free {
        if buttons.just_pressed(MouseButton::Left) {
            let g = pointer_gate.as_deref();
            bevy::log::info!(
                target: "construction::corridor_tool",
                ?pointer,
                chrome_blocks = g.is_some_and(|g| g.chrome_blocks),
                egui_blocks = g.is_some_and(|g| g.egui_blocks),
                cursor_known = g.is_some_and(|g| g.cursor_known),
                cursor = ?g.map(|g| g.cursor),
                "line tool click ignored: pointer not on the map"
            );
        }
        return;
    }
    if buttons.just_pressed(MouseButton::Right) {
        clicks.rmb_down = Some((time.elapsed_secs_f64(), pointer_gate.as_deref().map(|g| g.cursor).unwrap_or_default()));
    }
    if buttons.just_released(MouseButton::Right) {
        let here = pointer_gate.as_deref().map(|g| g.cursor).unwrap_or_default();
        let click = clicks
            .rmb_down
            .take()
            .is_some_and(|(t, p)| time.elapsed_secs_f64() - t < RMB_CLICK_S && p.distance(here) < RMB_CLICK_PX);
        if click {
            placement.control_points.pop();
        }
        return;
    }
    let Some(cursor) = placement.cursor else {
        if buttons.just_pressed(MouseButton::Left) {
            bevy::log::info!(target: "construction::corridor_tool", "line tool click ignored: no map point under the cursor");
        }
        return;
    };
    let c2 = Vec2::new(cursor.x, cursor.z);
    if let Some(i) = placement.dragging {
        if buttons.pressed(MouseButton::Left) {
            if let Some(p) = placement.control_points.get_mut(i) {
                *p = cursor;
            }
        } else {
            placement.dragging = None;
        }
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    // A map click after Esc-pin resumes the rubber band for the next stretch.
    placement.snake_suppressed = false;
    let now = time.elapsed_secs_f64();
    let double = clicks.last_click.is_some_and(|(t, p)| now - t < DOUBLE_CLICK_S && p.distance(c2) < DOUBLE_CLICK_TILES);
    clicks.last_click = Some((now, c2));
    if double && placement.control_points.len() >= 2 {
        placement.finish_requested = true;
        clicks.last_click = None;
        return;
    }
    // Grab a placed point (not the one just placed by the first click of a double-click).
    let grab = placement
        .control_points
        .iter()
        .position(|p| Vec2::new(p.x, p.z).distance(c2) < GRAB_TILES);
    if let Some(i) = grab {
        placement.dragging = Some(i);
        return;
    }
    let joins = placement.cursor_joins_line && !placement.control_points.is_empty();
    placement.control_points.push(cursor);
    if joins {
        // Ending on an existing line finishes the path there (a junction). The checks are
        // recomputed next frame, so finish from fresh checks then.
        placement.dragging = None;
        placement.finish_requested = true;
    }
}

/// Finish a path that ended on an existing line once its checks include the last point.
pub fn finish_pending_corridor_path(
    tool: Res<ActiveBuildTool>,
    mut placement: ResMut<ActiveRoadPlacement>,
    mut queue: ResMut<ConstructionPlanQueue>,
    mut session: ResMut<ActiveToolSession>,
    mut links: MessageWriter<CorridorLinkCommand>,
    approaches: Option<Res<DoorApproachBook>>,
) {
    if !placement.finish_requested {
        return;
    }
    placement.finish_requested = false;
    let confirm = std::mem::take(&mut placement.confirm_requested);
    if let Some(kind) = corridor_tool_kind(tool.tool) {
        finish_corridor_path(
            &mut placement, kind, &mut queue, &mut session, Some(&mut links), approaches.as_deref(), confirm,
        );
    }
}

#[cfg(test)]
mod egr_tests {
    use super::update_road_path_preview_system;
    use crate::construction::build_tool_authority::{ActiveBuildTool, BuildTool, RoadTier};
    use crate::engine::states::BaseState;
    use crate::gui::hud::shell_diagnostics::ProductShellDiagnostics;
    use crate::gui::hud::simulation_pointer_gate::SimulationMapPointerGate;
    use bevy::input::ButtonInput;
    use bevy::prelude::*;
    use super::{finish_corridor_path, mark_reservation_blocked};
    use crate::construction::construction_pipeline::ConstructionPlanQueue;
    use crate::construction::corridor_network::CorridorNetwork;
    use crate::construction::corridor_tool::{CorridorToolKind, StretchCheck, StretchVerdict};
    use crate::construction::corridor_works::CorridorWorksBook;
    use crate::construction::roads::placement::ActiveRoadPlacement;
    use crate::construction::sessions::ActiveToolSession;
    use crate::construction::studio_entrance::DoorApproachBook;
    use crate::systems::transport::TransportTopology;

    #[test]
    fn egr_armed_road_preview_in_simulation_does_not_acquire_context() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin));
        app.init_state::<BaseState>();
        app.init_resource::<ProductShellDiagnostics>();
        /* no egui textures */
        /* no primary egui */
        app.init_resource::<ActiveBuildTool>();
        app.insert_resource(ButtonInput::<KeyCode>::default());
        app.init_resource::<crate::gui::MapCameraDesiredRes>();
        app.init_resource::<crate::gui::SimulationMapViewport>();
        app.init_resource::<crate::gui::MainWorldCameraOrthoTrace>();
        app.init_resource::<crate::terrain::generation::world_generator_enhanced::WorldGenParams>();
        app.init_resource::<crate::construction::snap::RoadSnapSettings>();
        app.init_resource::<crate::construction::CorridorNetwork>();
        app.init_resource::<super::super::placement::ActiveRoadPlacement>();
        app.init_resource::<crate::construction::path_feedback::ConstructionPathFeedback>();
        app.insert_resource(SimulationMapPointerGate {
            in_play_area: true,
            chrome_blocks: false,
            egui_blocks: false,
            ..Default::default()
        });
        {
            let mut tool = app.world_mut().resource_mut::<ActiveBuildTool>();
            tool.tool = BuildTool::Road(RoadTier::Gravel);
        }
        app.add_systems(Update, update_road_path_preview_system);

        app.world_mut()
            .resource_mut::<NextState<BaseState>>()
            .set(BaseState::Simulation);
        app.update();
        app.update();

        assert!(
            matches!(
                app.world().resource::<State<BaseState>>().get(),
                BaseState::Simulation
            ),
            "tool tick must run while Simulation is current"
        );
        assert_eq!(
            app.world()
                .resource::<ProductShellDiagnostics>()
                .sim_egui_context_acquires,
            0,
            "an armed simulation road tick must not acquire an egui context"
        );
    }

    /// ACCESS-ROAD-WRITE: a freehand road stretch crossing another site's reserved open tile is
    /// marked blocked with the tile named, a clear stretch stays buildable, and a firebreak
    /// (not a road) is left alone.
    #[test]
    fn road_preview_marks_a_reservation_crossing_blocked() {
        use super::mark_reservation_blocked;
        use crate::construction::corridor_tool::{CorridorToolKind, StretchCheck, StretchVerdict};
        use crate::construction::studio_entrance::DoorApproachBook;

        let mut reservations = DoorApproachBook::default();
        reservations.reserve(7, vec![IVec2::new(52, 51)]);

        let road = CorridorToolKind::Road(RoadTier::Gravel);
        let stretch = |a: Vec2, b: Vec2| StretchCheck {
            a,
            b,
            length_m: a.distance(b) * 16.0,
            verdict: StretchVerdict::Ok,
            bridge: None,
        };

        let raw = vec![stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5))];
        let mut crossing = raw.clone();
        mark_reservation_blocked(&mut crossing, road, Some(&reservations));
        match &crossing[0].verdict {
            StretchVerdict::Blocked(why) => assert!(why.contains("(52,51)"), "names the tile: {why}"),
            v => panic!("crossing must be blocked, got {v:?}"),
        }

        let mut clear = vec![stretch(Vec2::new(50.5, 50.5), Vec2::new(54.5, 50.5))];
        mark_reservation_blocked(&mut clear, road, Some(&reservations));
        assert!(clear[0].verdict.buildable(), "clear stretch stays buildable");

        let mut break_ = vec![stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5))];
        mark_reservation_blocked(&mut break_, CorridorToolKind::Firebreak, Some(&reservations));
        assert!(break_[0].verdict.buildable(), "a firebreak is not a road");
    }

    /// A buildable dry-road stretch (the reservation check downgrades it when it crosses a
    /// reserved frontage).
    fn stretch(a: Vec2, b: Vec2) -> StretchCheck {
        StretchCheck {
            a,
            b,
            length_m: a.distance(b) * 16.0,
            verdict: StretchVerdict::Ok,
            bridge: None,
        }
    }

    /// A minimal construction pipeline (validate → execute → register the works bill) with every
    /// transport / works resource the execute funnel and the bill register touch.
    fn corridor_pipeline_app() -> App {
        use crate::construction::bridges::BridgeBook;
        use crate::construction::construction_pipeline::{
            execute_construction_plans_system, validate_construction_plans_system,
            ConstructionWorldRevision,
        };
        use crate::construction::corridor_works::register_corridor_works_system;
        use crate::strategic::CorridorConstructionBook;
        use crate::systems::transport::{
            TransportCostCache, TransportCostWeights, TransportEdgeDirectory, TransportFieldStore,
        };
        use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

        let params = WorldGenParams {
            width: 256,
            height: 256,
            ..Default::default()
        };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_resource::<ConstructionPlanQueue>()
            .init_resource::<CorridorNetwork>()
            .init_resource::<ConstructionWorldRevision>()
            .init_resource::<TransportTopology>()
            .init_resource::<TransportFieldStore>()
            .init_resource::<TransportEdgeDirectory>()
            .init_resource::<TransportCostCache>()
            .init_resource::<TransportCostWeights>()
            .init_resource::<CorridorConstructionBook>()
            .init_resource::<crate::construction::rail::ActiveRailPlacement>()
            .init_resource::<crate::construction::roads::IntersectionRegistry>()
            .init_resource::<crate::construction::history::ConstructionHistory>()
            .init_resource::<crate::systems::ecology::PendingFuelBreaks>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .insert_resource(params)
            .add_systems(
                Update,
                (
                    validate_construction_plans_system,
                    execute_construction_plans_system,
                    register_corridor_works_system,
                )
                    .chain(),
            );
        app
    }

    /// ACCESS-ROAD-ATOMIC: driving the *actual finish* through a blocked path queues nothing, and
    /// after the construction pipeline runs the plan queue, transport topology (nodes/links) and
    /// the works bill are all unchanged — a rejected road is atomic.
    #[test]
    fn blocked_road_finish_is_atomic_no_charge_no_topology_no_queue_change() {
        let mut app = corridor_pipeline_app();

        // One protected access reservation the straight road would cross.
        let mut reservations = DoorApproachBook::default();
        reservations.reserve(7, vec![IVec2::new(52, 51)]);
        let kind = CorridorToolKind::Road(RoadTier::Gravel);

        // World state before the finish.
        let segments_before = app.world().resource::<CorridorNetwork>().segments.clone();
        let revision_before = app.world().resource::<CorridorNetwork>().revision;
        let links_before = app.world().resource::<TransportTopology>().neighbors.clone();
        let bill_before = app.world().resource::<CorridorWorksBook>().works.clone();

        // The actual finish, driven through a stretch the reservation blocks.
        let mut crossing = vec![stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5))];
        let raw = crossing.clone();
        mark_reservation_blocked(&mut crossing, kind, Some(&reservations));
        assert!(
            matches!(crossing[0].verdict, StretchVerdict::Blocked(ref why) if why.contains("(52,51)")),
            "the drawn road crosses the reserved frontage: {:?}",
            crossing[0].verdict
        );

        let mut placement = ActiveRoadPlacement::default();
        placement.control_points = vec![Vec3::new(50.5, 0.0, 51.5), Vec3::new(54.5, 0.0, 51.5)];
        placement.checks = raw;
        let mut queue = ConstructionPlanQueue::default();
        let queue_before = format!("{queue:?}");
        let mut session = ActiveToolSession::default();

        let n = finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true);
        assert_eq!(n, 0, "a fully blocked finish queues nothing");
        assert_eq!(format!("{queue:?}"), queue_before, "rejection must not touch the plan queue");

        // Run the funnel over the (empty) queue: nothing validates, executes or bills.
        app.insert_resource(queue);
        app.update();

        assert_eq!(
            app.world().resource::<CorridorNetwork>().segments,
            segments_before,
            "rejection must not add or change topology nodes/segments"
        );
        assert_eq!(
            app.world().resource::<CorridorNetwork>().revision,
            revision_before,
            "rejection must not bump the network revision"
        );
        assert_eq!(
            app.world().resource::<TransportTopology>().neighbors,
            links_before,
            "rejection must not add transport links"
        );
        assert_eq!(
            app.world().resource::<CorridorWorksBook>().works,
            bill_before,
            "rejection must not charge a bill"
        );
    }

    #[test]
    fn soft_road_finish_rechecks_exact_claim_evidence_before_queuing() {
        use crate::construction::studio_entrance::AccessClaim;

        let tile = IVec2::new(52, 51);
        let kind = CorridorToolKind::Road(RoadTier::Gravel);
        let mut reservations = DoorApproachBook::default();
        reservations.replace_claims(7, vec![(tile, AccessClaim::Soft)]).unwrap();
        let mut placement = ActiveRoadPlacement::default();
        placement.control_points = vec![Vec3::new(50.5, 0.0, 51.5), Vec3::new(54.5, 0.0, 51.5)];
        placement.checks = vec![stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5))];
        let mut queue = ConstructionPlanQueue::default();
        let queue_before = format!("{queue:?}");
        let mut session = ActiveToolSession::default();

        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true), 0);
        reservations.release(7);
        reservations.replace_claims(8, vec![(tile, AccessClaim::Soft)]).unwrap();
        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true), 0);
        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), false), 0);
        assert_eq!(format!("{queue:?}"), queue_before);
        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true), 1);
        assert_eq!(queue.plans.len(), 1);
    }

    #[test]
    fn queued_soft_road_rechecks_all_siblings_before_topology_and_cost() {
        use crate::construction::studio_entrance::AccessClaim;

        let tile = IVec2::new(52, 51);
        let kind = CorridorToolKind::Road(RoadTier::Gravel);
        let mut reservations = DoorApproachBook::default();
        reservations.replace_claims(7, vec![(tile, AccessClaim::Soft)]).unwrap();
        let mut placement = ActiveRoadPlacement::default();
        placement.checks = vec![
            stretch(Vec2::new(48.5, 51.5), Vec2::new(50.5, 51.5)),
            stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5)),
        ];
        let mut queue = ConstructionPlanQueue::default();
        let mut session = ActiveToolSession::default();
        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true), 0);
        assert_eq!(finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true), 2);

        reservations.release(7);
        reservations.replace_claims(8, vec![(tile, AccessClaim::Soft)]).unwrap();
        let mut app = corridor_pipeline_app();
        app.insert_resource(queue).insert_resource(reservations);
        app.update();
        let world = app.world();
        assert!(world.resource::<CorridorNetwork>().segments.is_empty());
        assert!(world.resource::<CorridorWorksBook>().works.is_empty());
        assert!(world.resource::<ConstructionPlanQueue>().plans.iter().all(|plan| {
            plan.status == crate::construction::construction_pipeline::ConstructionStatus::Failed
        }));
    }

    /// Upgrades and repairs queue without a permit: they may rebuild the road standing at a
    /// vehicle tie, while a new unpermitted road onto the same tie is refused.
    #[test]
    fn unpermitted_plan_rebuilds_a_standing_road_but_takes_no_new_claim() {
        use crate::construction::construction_pipeline::{
            ConstructionIntent, ConstructionStatus, ConstructionType,
        };
        use crate::construction::studio_entrance::{AccessClaim, AccessService};
        use crate::construction::CorridorKind;
        use crate::strategic::BuildSiteTile;

        let tie = BuildSiteTile { x: 52, z: 51 };
        let far = BuildSiteTile { x: 56, z: 51 };
        let run = |head, tail| {
            let mut reservations = DoorApproachBook::default();
            reservations.replace_claims(7, vec![(IVec2::new(52, 51), AccessClaim::Connection {
                tie_id: "loading".into(),
                service: AccessService::Vehicle,
                facing: IVec2::X,
            })]).unwrap();
            let mut app = corridor_pipeline_app();
            app.world_mut().resource_mut::<CorridorNetwork>()
                .add_segment(CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 }, tie, far)
                .expect("standing road");
            app.insert_resource(reservations);
            app.world_mut().resource_mut::<ConstructionPlanQueue>().enqueue(ConstructionIntent {
                entity_type: ConstructionType::RoadSegment { head, tail, tier: RoadTier::Paved },
                world_position: Vec2::ZERO,
                rotation: 0.0,
            });
            app.update();
            app.world().resource::<ConstructionPlanQueue>().plans[0].status
        };
        assert_eq!(run(tie, far), ConstructionStatus::Completed);
        assert_eq!(run(far, tie), ConstructionStatus::Completed);
        assert_eq!(run(BuildSiteTile { x: 48, z: 51 }, far), ConstructionStatus::Failed);
        assert_eq!(run(tie, BuildSiteTile { x: 56, z: 54 }), ConstructionStatus::Failed);
    }

    /// ACCESS-ROAD-ATOMIC: after a rejected crossing, rerouting around the reserved frontage is
    /// accepted once — exactly one charged write that does mutate topology and register a bill.
    #[test]
    fn reroute_around_reserved_frontage_commits_exactly_one_charged_write() {
        let mut app = corridor_pipeline_app();

        let mut reservations = DoorApproachBook::default();
        reservations.reserve(7, vec![IVec2::new(52, 51)]);
        let kind = CorridorToolKind::Road(RoadTier::Gravel);

        // Straight across the frontage: rejected.
        let mut crossing = vec![stretch(Vec2::new(50.5, 51.5), Vec2::new(54.5, 51.5))];
        mark_reservation_blocked(&mut crossing, kind, Some(&reservations));
        assert!(matches!(crossing[0].verdict, StretchVerdict::Blocked(_)));

        let mut placement = ActiveRoadPlacement::default();
        placement.control_points = vec![Vec3::new(50.5, 0.0, 51.5), Vec3::new(54.5, 0.0, 51.5)];
        placement.checks = crossing;
        let mut queue = ConstructionPlanQueue::default();
        let mut session = ActiveToolSession::default();
        let n = finish_corridor_path(&mut placement, kind, &mut queue, &mut session, None, Some(&reservations), true);
        assert_eq!(n, 0, "crossing the reserved frontage is rejected");
        assert!(queue.plans.is_empty());

        // Rerouted to the row above the frontage: buildable, a single stretch.
        let mut around = vec![stretch(Vec2::new(50.5, 50.5), Vec2::new(54.5, 50.5))];
        mark_reservation_blocked(&mut around, kind, Some(&reservations));
        assert!(around[0].verdict.buildable(), "the detour avoids the frontage: {:?}", around[0].verdict);

        let mut rerouted = ActiveRoadPlacement::default();
        rerouted.control_points = vec![Vec3::new(50.5, 0.0, 50.5), Vec3::new(54.5, 0.0, 50.5)];
        rerouted.checks = around;
        let mut queue2 = ConstructionPlanQueue::default();
        let n2 = finish_corridor_path(&mut rerouted, kind, &mut queue2, &mut session, None, Some(&reservations), true);
        assert_eq!(n2, 1, "the rerouted road queues exactly one stretch");
        assert_eq!(queue2.plans.len(), 1);
        assert!(queue2.plans[0].charged, "an accepted road is charged to the owner");

        // Run the funnel: exactly one charged write that mutates topology and registers a bill.
        app.insert_resource(queue2);
        app.update();

        let network = app.world().resource::<CorridorNetwork>();
        assert_eq!(network.segments.len(), 1, "exactly one segment written");
        assert!(network.segments[0].charged, "the accepted write is charged");
        assert_eq!(
            app.world().resource::<TransportTopology>().neighbors.len(),
            1,
            "exactly one transport link written"
        );
        assert_eq!(
            app.world().resource::<CorridorWorksBook>().works.len(),
            1,
            "exactly one works bill registered"
        );
    }
}
