//! Dev capture of flood-killed stands (`FLOOD_ECO_CAPTURE=1`, env-gated, never play UI).
//!
//! Three window stills under `debug_runs/captures/`, each centred on the stands concerned:
//! - `flood_eco_1_flooded.png` — the first stands standing in flood water (still alive);
//! - `flood_eco_2_drowned.png` — the first stands past their flood tolerance (dead, submerged);
//! - `flood_eco_3_after.png` — after recession: most drowned stands exposed as dead.
//!
//! Two narrow systems: [`plan_flood_ecology_capture_system`] reads the stands (ecology, read
//! only) and publishes a [`FloodEcoCaptureCue`]; [`apply_flood_ecology_capture_system`] turns
//! the cue into a camera focus request and the screenshot. Capture runs only.

use std::path::Path;

use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};

use crate::dev::sim_run_dump_ecology_flood::flood_state_code;
use crate::systems::ecology::{ChunkCellStand, StandBurnConfig};
use crate::systems::sim_control::SimTimeMicros;
use crate::systems::water::SlowDomainElapsedSecs;
use crate::terrain::generation::cell_matrix::ChunkCellMatrix;
use crate::terrain::generation::chunk::Chunk;

/// Env key arming the flood ecology capture.
pub const FLOOD_ECO_CAPTURE_ENV: &str = "FLOOD_ECO_CAPTURE";
const CAPTURE_DIR: &str = "debug_runs/captures";
/// Frames the camera eases onto its subject before the shot.
const FOLLOW_FRAMES: u32 = 40;
/// Frames between stand counts (a whole-map pass).
const COUNT_EVERY_FRAMES: u32 = 10;

#[must_use]
pub fn flood_ecology_capture_enabled() -> bool {
    std::env::var(FLOOD_ECO_CAPTURE_ENV).is_ok()
}

/// One still to take, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloodEcoShot {
    Flooded,
    Drowned,
    After,
}

impl FloodEcoShot {
    #[must_use]
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Flooded => "flood_eco_1_flooded.png",
            Self::Drowned => "flood_eco_2_drowned.png",
            Self::After => "flood_eco_3_after.png",
        }
    }
}

/// Stand counts of one pass and a representative tile of each state (the cell of that state
/// nearest the state's centroid, so a scattered set still lands on a cell of it).
#[derive(Clone, Copy, Debug, Default)]
pub struct FloodEcoCounts {
    pub flooded: u32,
    pub drowned: u32,
    pub dead: u32,
    pub flooded_at: Option<Vec2>,
    pub drowned_at: Option<Vec2>,
    pub dead_at: Option<Vec2>,
}

#[derive(Default, Debug)]
pub struct FloodEcoPlan {
    next: Option<FloodEcoShot>,
    started: bool,
    lining_up: Option<(FloodEcoShot, Vec2, u32)>,
    peak_drowned: u32,
}

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct FloodEcoCaptureCue {
    pub focus_tile: Option<Vec2>,
    pub shoot: Option<FloodEcoShot>,
}

/// Next cue from the latest counts (`None` counts = no fresh pass this frame).
pub fn plan_flood_eco_capture(plan: &mut FloodEcoPlan, counts: Option<&FloodEcoCounts>) -> FloodEcoCaptureCue {
    if !plan.started {
        plan.started = true;
        plan.next = Some(FloodEcoShot::Flooded);
    }
    if let Some(c) = counts {
        plan.peak_drowned = plan.peak_drowned.max(c.drowned);
        if plan.lining_up.is_none() {
            let due = match plan.next {
                Some(FloodEcoShot::Flooded) if c.flooded > 0 => c.flooded_at.map(|t| (FloodEcoShot::Flooded, t)),
                Some(FloodEcoShot::Drowned) if c.drowned > 0 => c.drowned_at.map(|t| (FloodEcoShot::Drowned, t)),
                // Recession: most of the peak drowned set is out of the water and reads dead.
                Some(FloodEcoShot::After) if c.dead > 0 && c.drowned * 4 <= plan.peak_drowned => {
                    c.dead_at.map(|t| (FloodEcoShot::After, t))
                }
                _ => None,
            };
            if let Some((shot, at)) = due {
                plan.lining_up = Some((shot, at, FOLLOW_FRAMES));
            }
        }
    }
    let Some((shot, at, left)) = plan.lining_up else {
        return FloodEcoCaptureCue::default();
    };
    if left > 0 {
        plan.lining_up = Some((shot, at, left - 1));
        return FloodEcoCaptureCue { focus_tile: Some(at), shoot: None };
    }
    plan.lining_up = None;
    plan.next = match shot {
        FloodEcoShot::Flooded => Some(FloodEcoShot::Drowned),
        FloodEcoShot::Drowned => Some(FloodEcoShot::After),
        FloodEcoShot::After => None,
    };
    FloodEcoCaptureCue { focus_tile: Some(at), shoot: Some(shot) }
}

/// Reads the stands (ecology); writes the cue.
pub fn plan_flood_ecology_capture_system(
    stands: Query<(&Chunk, &ChunkCellMatrix, &ChunkCellStand)>,
    cfg: Res<StandBurnConfig>,
    sim_time: Res<SimTimeMicros>,
    slow_elapsed: Option<Res<SlowDomainElapsedSecs>>,
    mut frame: Local<u32>,
    mut plan: Local<FloodEcoPlan>,
    mut cue: ResMut<FloodEcoCaptureCue>,
) {
    *frame = frame.wrapping_add(1);
    let counts = (*frame).is_multiple_of(COUNT_EVERY_FRAMES).then(|| {
        let now = (sim_time.0 as f64 / 1_000_000.0 + slow_elapsed.map(|s| s.0).unwrap_or(0.0)) as f32;
        let mut tiles: [Vec<Vec2>; 3] = Default::default();
        for (chunk, m, stand) in &stands {
            let (sx, sy) = (m.size.x as i32, m.size.y as i32);
            if stand.kind.len() != (sx * sy) as usize {
                continue;
            }
            for i in 0..stand.kind.len() {
                let slot = match flood_state_code(stand, i, now, &cfg, m.moisture.get(i).copied().unwrap_or(0.4)) {
                    b'f' => 0,
                    b'w' => 1,
                    b'd' => 2,
                    _ => continue,
                };
                let (x, y) = (i as i32 % sx, i as i32 / sx);
                tiles[slot].push(Vec2::new((chunk.coord.x * sx + x) as f32 + 0.5, (chunk.coord.y * sy + y) as f32 + 0.5));
            }
        }
        let rep = |t: &[Vec2]| {
            if t.is_empty() {
                return None;
            }
            let c = t.iter().copied().sum::<Vec2>() / t.len() as f32;
            t.iter().copied().min_by(|a, b| a.distance_squared(c).total_cmp(&b.distance_squared(c)))
        };
        FloodEcoCounts {
            flooded: tiles[0].len() as u32,
            drowned: tiles[1].len() as u32,
            dead: tiles[2].len() as u32,
            flooded_at: rep(&tiles[0]),
            drowned_at: rep(&tiles[1]),
            dead_at: rep(&tiles[2]),
        }
    });
    *cue = plan_flood_eco_capture(&mut plan, counts.as_ref());
}

/// Cue → camera focus and screenshot.
pub fn apply_flood_ecology_capture_system(
    mut commands: Commands,
    cue: Res<FloodEcoCaptureCue>,
    mut focus: Option<ResMut<crate::gui::hud::ops_strip::OpsStripIntelFocusRequest>>,
) {
    if let (Some(tile), Some(f)) = (cue.focus_tile, focus.as_mut()) {
        f.pending_world = Some(tile);
    }
    if let Some(shot) = cue.shoot {
        if std::fs::create_dir_all(CAPTURE_DIR).is_ok() {
            let path = Path::new(CAPTURE_DIR).join(shot.file_name());
            info!(target: "flood_eco_capture", "FLOOD-ECO-CAPTURE: {shot:?} at {:?} -> {}", cue.focus_tile, path.display());
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }
    }
}

pub struct FloodEcologyCapturePlugin;

impl Plugin for FloodEcologyCapturePlugin {
    fn build(&self, app: &mut App) {
        if !flood_ecology_capture_enabled() {
            return;
        }
        app.init_resource::<FloodEcoCaptureCue>().add_systems(
            Update,
            (plan_flood_ecology_capture_system, apply_flood_ecology_capture_system)
                .chain()
                .run_if(in_state(crate::engine::states::BaseState::Simulation)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(flooded: u32, drowned: u32, dead: u32) -> FloodEcoCounts {
        let at = Some(Vec2::new(10.5, 20.5));
        FloodEcoCounts { flooded, drowned, dead, flooded_at: at, drowned_at: at, dead_at: at }
    }

    fn run_until_shot(plan: &mut FloodEcoPlan, c: &FloodEcoCounts) -> Option<FloodEcoShot> {
        let mut cue = plan_flood_eco_capture(plan, Some(c));
        for _ in 0..=FOLLOW_FRAMES {
            if cue.shoot.is_some() {
                break;
            }
            assert!(cue.focus_tile.is_none() || cue.focus_tile == c.flooded_at);
            cue = plan_flood_eco_capture(plan, None);
        }
        cue.shoot
    }

    /// Shots come in order — flooded, drowned, after — each after the camera eased on; "after"
    /// waits until most of the peak drowned set is exposed, and nothing fires twice.
    #[test]
    fn shots_follow_flood_drown_recession_order() {
        let mut plan = FloodEcoPlan::default();
        assert_eq!(plan_flood_eco_capture(&mut plan, Some(&counts(0, 0, 0))), FloodEcoCaptureCue::default());
        assert_eq!(run_until_shot(&mut plan, &counts(50, 0, 0)), Some(FloodEcoShot::Flooded));
        assert_eq!(run_until_shot(&mut plan, &counts(50, 0, 0)), None, "waits for drowned");
        assert_eq!(run_until_shot(&mut plan, &counts(10, 400, 0)), Some(FloodEcoShot::Drowned));
        assert_eq!(run_until_shot(&mut plan, &counts(0, 300, 100)), None, "still mostly submerged");
        assert_eq!(run_until_shot(&mut plan, &counts(0, 20, 380)), Some(FloodEcoShot::After));
        assert_eq!(run_until_shot(&mut plan, &counts(0, 0, 400)), None, "done");
    }
}
