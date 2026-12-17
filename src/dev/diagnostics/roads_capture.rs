//! Dev capture of the 3D road look (`ROADS_CAPTURE=1`, env-gated, never play UI).
//!
//! Window stills under `debug_runs/captures/`, the camera zoomed in on each subject:
//! - `roads_junction.png` — a road node shared by three stretches or more;
//! - `roads_bend.png` — a road node where two stretches meet at an angle;
//! - `roads_rail.png` — the middle of a committed rail stretch;
//! - `roads_overview.png` — the junction again from further out.
//!
//! Subjects come from the committed path requests (read only); a subject the map lacks is
//! skipped. Two narrow systems: [`plan_roads_capture_system`] reads the requests and publishes a
//! [`RoadsCaptureCue`]; [`apply_roads_capture_system`] turns it into a camera pose and the shot.

use std::path::Path;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

use crate::construction::{ConstructionVisualRequests, PathLineRequest, VisualPathKind};

/// Env key arming the roads capture.
pub const ROADS_CAPTURE_ENV: &str = "ROADS_CAPTURE";
const CAPTURE_DIR: &str = "debug_runs/captures";
/// Frames in simulation before the first shot (world built, voxel layers drawn).
const SETTLE_FRAMES: u32 = 900;
/// Frames the camera eases onto each subject before the shot.
const FOLLOW_FRAMES: u32 = 60;
/// Shots wait for daylight at least this bright (stills at night read nothing).
const MIN_DAYLIGHT: f32 = 0.7;
/// Close-up and overview zoom (screen px per tile).
const ZOOM_CLOSE: f32 = 56.0;
const ZOOM_WIDE: f32 = 18.0;

#[must_use]
pub fn roads_capture_enabled() -> bool {
    std::env::var(ROADS_CAPTURE_ENV).is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadsShot {
    Junction,
    Bend,
    Rail,
    Overview,
}

impl RoadsShot {
    const ORDER: [Self; 4] = [Self::Junction, Self::Bend, Self::Rail, Self::Overview];

    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Junction => "roads_junction.png",
            Self::Bend => "roads_bend.png",
            Self::Rail => "roads_rail.png",
            Self::Overview => "roads_overview.png",
        }
    }

    fn zoom(self) -> f32 {
        if self == Self::Overview { ZOOM_WIDE } else { ZOOM_CLOSE }
    }
}

/// Subjects found on the map (tactical tile XY).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadsSubjects {
    pub junction: Option<Vec2>,
    pub bend: Option<Vec2>,
    pub rail: Option<Vec2>,
}

impl RoadsSubjects {
    fn of(&self, shot: RoadsShot) -> Option<Vec2> {
        match shot {
            RoadsShot::Junction | RoadsShot::Overview => self.junction,
            RoadsShot::Bend => self.bend,
            RoadsShot::Rail => self.rail,
        }
    }
}

fn xy(v: Vec3) -> Vec2 {
    crate::gui::tactical::map_camera::map_plane_horizontal_xy(v)
}

fn base_line(p: &PathLineRequest, kind: VisualPathKind) -> bool {
    p.committed && !p.look.overlay && std::mem::discriminant(&p.kind) == std::mem::discriminant(&kind)
}

/// The junction with the most road width meeting at it, the widest two-way bend short of a
/// hairpin, the longest rail stretch (so the main roads are framed, not a driveway).
#[must_use]
pub fn find_roads_subjects(paths: &[PathLineRequest]) -> RoadsSubjects {
    let key = |p: Vec2| ((p.x * 4.0).round() as i32, (p.y * 4.0).round() as i32);
    let mut nodes: HashMap<(i32, i32), (Vec2, Vec<(Vec2, f32)>)> = HashMap::default();
    for p in paths.iter().filter(|p| base_line(p, VisualPathKind::Road)) {
        let (a, b) = (xy(p.start), xy(p.end));
        if a.distance_squared(b) < 1e-6 {
            continue;
        }
        nodes.entry(key(a)).or_insert_with(|| (a, Vec::new())).1.push(((b - a).normalize(), p.width));
        nodes.entry(key(b)).or_insert_with(|| (b, Vec::new())).1.push(((a - b).normalize(), p.width));
    }
    let mut keys: Vec<_> = nodes.keys().copied().collect();
    keys.sort_unstable();
    let mut out = RoadsSubjects::default();
    let (mut best_junction, mut best_bend) = (0.0_f32, 0.0_f32);
    for k in keys {
        let (at, dirs) = &nodes[&k];
        let width: f32 = dirs.iter().map(|d| d.1).sum();
        if dirs.len() >= 3 && width > best_junction {
            best_junction = width;
            out.junction = Some(*at);
        }
        // Straight through = -1; a right angle = 0: a visible bend short of a hairpin.
        if dirs.len() == 2 && (-0.9..0.3).contains(&dirs[0].0.dot(dirs[1].0)) && width > best_bend {
            best_bend = width;
            out.bend = Some(*at);
        }
    }
    out.rail = paths
        .iter()
        .filter(|p| base_line(p, VisualPathKind::Rail))
        .max_by(|a, b| xy(a.start).distance(xy(a.end)).total_cmp(&xy(b.start).distance(xy(b.end))))
        .map(|p| (xy(p.start) + xy(p.end)) * 0.5);
    out
}

#[derive(Default, Debug)]
pub struct RoadsCapturePlan {
    frames: u32,
    next: usize,
    follow: u32,
    subjects: Option<RoadsSubjects>,
}

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct RoadsCaptureCue {
    /// Camera focus (tile XY) and zoom to hold.
    pub pose: Option<(Vec2, f32)>,
    pub shoot: Option<RoadsShot>,
}

/// Next cue: settle, find subjects once, then ease onto each one in turn and shoot.
pub fn plan_roads_capture(plan: &mut RoadsCapturePlan, paths: &[PathLineRequest], daylight: f32) -> RoadsCaptureCue {
    plan.frames += 1;
    if plan.frames < SETTLE_FRAMES {
        return RoadsCaptureCue::default();
    }
    let subjects = *plan.subjects.get_or_insert_with(|| find_roads_subjects(paths));
    while let Some(&shot) = RoadsShot::ORDER.get(plan.next) {
        let Some(at) = subjects.of(shot) else {
            plan.next += 1;
            continue;
        };
        let pose = Some((at, shot.zoom()));
        if plan.follow < FOLLOW_FRAMES || daylight < MIN_DAYLIGHT {
            plan.follow = (plan.follow + 1).min(FOLLOW_FRAMES);
            return RoadsCaptureCue { pose, shoot: None };
        }
        plan.follow = 0;
        plan.next += 1;
        return RoadsCaptureCue { pose, shoot: Some(shot) };
    }
    RoadsCaptureCue::default()
}

/// Reads the path requests; writes the cue.
pub fn plan_roads_capture_system(
    requests: Option<Res<ConstructionVisualRequests>>,
    day_clock: Option<Res<crate::systems::sim_control::SimDayClock>>,
    mut plan: Local<RoadsCapturePlan>,
    mut cue: ResMut<RoadsCaptureCue>,
) {
    let paths = requests.as_deref().map(|r| r.paths.as_slice()).unwrap_or(&[]);
    let daylight = day_clock.as_deref().map_or(1.0, crate::gui::tactical::sim_map_rtt::sim_map_daylight_factor);
    *cue = plan_roads_capture(&mut plan, paths, daylight);
}

/// Cue → camera pose (focus + zoom) and screenshot.
pub fn apply_roads_capture_system(
    mut commands: Commands,
    cue: Res<RoadsCaptureCue>,
    mut authority: ResMut<crate::render::view_runtime::ViewProjectionAuthority>,
    mut trace: ResMut<crate::render::view_runtime::ViewRuntimeTrace>,
) {
    if let Some((at, zoom)) = cue.pose {
        let mut desired = crate::gui::map_camera_desired_from_view_authority(&authority);
        desired.translation.x = at.x;
        desired.translation.y = at.y;
        desired.scale = Vec3::splat(zoom);
        crate::gui::commit_map_camera_pose_to_view_authority(&mut authority, &mut trace, &desired);
    }
    if let Some(shot) = cue.shoot {
        if std::fs::create_dir_all(CAPTURE_DIR).is_ok() {
            let path = Path::new(CAPTURE_DIR).join(shot.file_name());
            info!(target: "roads_capture", "ROADS-CAPTURE: {shot:?} at {:?} -> {}", cue.pose, path.display());
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }
    }
}

pub struct RoadsCapturePlugin;

impl Plugin for RoadsCapturePlugin {
    fn build(&self, app: &mut App) {
        if !roads_capture_enabled() {
            return;
        }
        app.init_resource::<RoadsCaptureCue>().add_systems(
            Update,
            (plan_roads_capture_system, apply_roads_capture_system)
                .chain()
                .run_if(in_state(crate::engine::states::BaseState::Simulation)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(a: (f32, f32), b: (f32, f32)) -> PathLineRequest {
        PathLineRequest {
            kind: VisualPathKind::Road,
            start: Vec3::new(a.0, 0.0, a.1),
            end: Vec3::new(b.0, 0.0, b.1),
            width: 8.0,
            valid: true,
            slope_ok: true,
            committed: true,
            look: Default::default(),
        }
    }

    #[test]
    fn finds_the_tee_and_the_corner_and_shoots_each_once() {
        let paths = vec![road((0.5, 0.5), (4.5, 0.5)), road((4.5, 0.5), (8.5, 0.5)), road((4.5, 0.5), (4.5, 4.5)), road((4.5, 4.5), (8.5, 4.5))];
        let s = find_roads_subjects(&paths);
        assert_eq!(s.junction, Some(Vec2::new(4.5, 0.5)));
        assert_eq!(s.bend, Some(Vec2::new(4.5, 4.5)));
        assert_eq!(s.rail, None);
        let mut plan = RoadsCapturePlan::default();
        let mut shots = Vec::new();
        for _ in 0..SETTLE_FRAMES + 4 * (FOLLOW_FRAMES + 2) {
            if let Some(s) = plan_roads_capture(&mut plan, &paths, 1.0).shoot {
                shots.push(s);
            }
        }
        assert_eq!(shots, vec![RoadsShot::Junction, RoadsShot::Bend, RoadsShot::Overview], "no rail on this map");
        let mut night = RoadsCapturePlan::default();
        let dark = (0..SETTLE_FRAMES + 4 * FOLLOW_FRAMES).filter_map(|_| plan_roads_capture(&mut night, &paths, 0.2).shoot).count();
        assert_eq!(dark, 0, "no shot at night");
    }
}
