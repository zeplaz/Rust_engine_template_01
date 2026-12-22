//! TIME-DAY — play save of the game clock: day, time of day, day length and speed.
//!
//! Sim control stays the only writer of the clock; loading hands it a [`SimClockRestoreRequest`].
//! Sim time, tick and pause are not saved. Unlike the other overlays this one is read only after
//! a successful play load, so starting a game or saving into a used slot never moves the clock.

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::PlayLoadPending;
use crate::systems::sim_control::{
    SimClockRestore, SimClockRestoreRequest, SimControlState, SimDayClock,
};

pub const SIM_CLOCK_OVERLAY_NAME: &str = "sim_clock";
pub const SIM_CLOCK_OVERLAY_REL_PATH: &str = "overlays/sim_clock.ron";
pub const SIM_CLOCK_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SimClockOverlaySnapshot {
    pub schema_version: u32,
    /// [`SimDayClock::elapsed_days`].
    pub days: f64,
    pub day_length_secs: u64,
    pub speed: f32,
}

impl SimClockOverlaySnapshot {
    #[must_use]
    pub fn capture(clock: &SimDayClock, ctrl: &SimControlState) -> Self {
        Self {
            schema_version: SIM_CLOCK_SCHEMA_V1,
            days: clock.elapsed_days(),
            day_length_secs: ctrl.day_length_secs,
            speed: ctrl.speed,
        }
    }
}

#[must_use]
pub fn build_sim_clock_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: SIM_CLOCK_OVERLAY_NAME.into(),
        artifact_path: SIM_CLOCK_OVERLAY_REL_PATH.into(),
    }]
}

fn write_sim_clock_ron(path: &Path, snap: &SimClockOverlaySnapshot) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(snap, ron::ser::PrettyConfig::new())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

pub fn write_sim_clock_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    clock: Option<Res<SimDayClock>>,
    ctrl: Option<Res<SimControlState>>,
) {
    if !flush.0 {
        return;
    }
    let (Some(clock), Some(ctrl)) = (clock, ctrl) else {
        return;
    };
    let path = settings.bundle_dir.join(SIM_CLOCK_OVERLAY_REL_PATH);
    if let Err(e) = write_sim_clock_ron(&path, &SimClockOverlaySnapshot::capture(&clock, &ctrl)) {
        bevy::log::warn!(target: "save::clock", "write {}: {e}", path.display());
    }
}

/// The restore a bundle asks for: fresh defaults without a file, `None` (with a warning) when the
/// file is unreadable, of another version or out of range.
fn read_sim_clock_restore(bundle_dir: &Path) -> Option<SimClockRestore> {
    let path = bundle_dir.join(SIM_CLOCK_OVERLAY_REL_PATH);
    if !path.is_file() {
        return Some(SimClockRestore::default());
    }
    let snap = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| ron::from_str::<SimClockOverlaySnapshot>(&t).map_err(|e| e.to_string()));
    let snap = match snap {
        Ok(s) => s,
        Err(e) => {
            bevy::log::warn!(target: "save::clock", "bad overlay {}: {e}", path.display());
            return None;
        }
    };
    let restore = SimClockRestore {
        days: snap.days,
        day_length_secs: snap.day_length_secs,
        speed: snap.speed,
    };
    if snap.schema_version != SIM_CLOCK_SCHEMA_V1 || !restore.is_valid() {
        bevy::log::warn!(target: "save::clock", "rejected overlay {}: {snap:?}", path.display());
        return None;
    }
    Some(restore)
}

/// Hand the clock of a freshly loaded bundle to sim control.
pub fn restore_sim_clock_on_play_load(
    pending: Option<ResMut<PlayLoadPending>>,
    request: Option<ResMut<SimClockRestoreRequest>>,
) {
    let (Some(mut pending), Some(mut request)) = (pending, request) else {
        return;
    };
    if pending.loaded_bundle.is_none() {
        return;
    }
    let Some(bundle) = pending.loaded_bundle.take() else {
        return;
    };
    if let Some(restore) = read_sim_clock_restore(&bundle) {
        request.set(restore);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::io::save::{SaveFlushRequested, WorldSaveBundleSettings};
    use crate::systems::sim_control::{
        advance_sim_tick, apply_sim_clock_restore, publish_sim_day_clock, SimTick, SimTimeMicros,
        TimeOfDayRequest, SIM_DAY_LENGTH_DEFAULT_SECS,
    };

    fn temp_bundle(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("time_day_sim_clock_{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmpdir");
        dir
    }

    /// The real load, restore, time advance and publish systems, in schedule order.
    fn clock_app(dir: &Path) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<SimControlState>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .init_resource::<SimDayClock>()
            .init_resource::<TimeOfDayRequest>()
            .init_resource::<SimClockRestoreRequest>()
            .init_resource::<PlayLoadPending>()
            .init_resource::<SaveFlushRequested>()
            .insert_resource(WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .add_systems(
                Update,
                (
                    restore_sim_clock_on_play_load,
                    apply_sim_clock_restore,
                    advance_sim_tick,
                    publish_sim_day_clock,
                    write_sim_clock_overlay_on_save_flush,
                )
                    .chain(),
            );
        app
    }

    fn frame(app: &mut App, wall_secs: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(wall_secs));
        app.update();
    }

    fn save(app: &mut App) {
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = true;
        frame(app, 0.0);
        app.world_mut().resource_mut::<SaveFlushRequested>().0 = false;
    }

    fn load(app: &mut App, dir: &Path) {
        app.world_mut().resource_mut::<PlayLoadPending>().loaded_bundle = Some(dir.to_path_buf());
        frame(app, 0.0);
    }

    fn reading(app: &App) -> (u64, f64, u64) {
        let c = app.world().resource::<SimDayClock>();
        (c.day(), c.time_of_day(), c.day_length_secs())
    }

    fn assert_reading(app: &App, want: (u64, f64, u64)) {
        let got = reading(app);
        assert_eq!((got.0, got.2), (want.0, want.2), "{got:?}");
        assert!((got.1 - want.1).abs() < 1e-9, "{got:?} != {want:?}");
    }

    /// Run `secs` of sim time at x1.
    fn run(app: &mut App, secs: u32) {
        for _ in 0..secs / 10 {
            frame(app, 10.0);
        }
    }

    #[test]
    fn clock_round_trips_into_a_fresh_app_and_carries_on_without_a_jump() {
        let dir = temp_bundle("round");
        let mut a = clock_app(&dir);
        a.world_mut().resource_mut::<SimControlState>().day_length_secs = 1_200;
        run(&mut a, 3_000);
        a.world_mut().resource_mut::<SimControlState>().speed = 4.0;
        save(&mut a);
        let saved = reading(&a);
        assert_eq!(saved.0, 3);

        let mut b = clock_app(&dir);
        b.world_mut().resource_mut::<SimControlState>().paused = true;
        load(&mut b, &dir);
        assert_reading(&b, saved);
        let ctrl = b.world().resource::<SimControlState>();
        assert!(ctrl.paused, "loading leaves pause alone");
        assert_eq!(ctrl.speed, 4.0);
        assert_eq!(b.world().resource::<SimTimeMicros>().0, 0, "sim time is not moved");

        b.world_mut().resource_mut::<SimControlState>().paused = false;
        // 3 s of wall time at x4 is 12 s of a 1200 s day.
        frame(&mut b, 3.0);
        assert_reading(&b, (saved.0, saved.1 + 0.01, 1_200));
    }

    #[test]
    fn loading_an_earlier_save_in_the_same_session_returns_to_its_time() {
        let dir = temp_bundle("earlier");
        let mut app = clock_app(&dir);
        run(&mut app, 600);
        save(&mut app);
        let saved = reading(&app);
        run(&mut app, 20_000);
        assert!(reading(&app).0 > saved.0);
        load(&mut app, &dir);
        assert_reading(&app, saved);
        frame(&mut app, 0.0);
        assert_reading(&app, saved);
    }

    #[test]
    fn save_without_a_clock_file_loads_fresh_defaults() {
        let dir = temp_bundle("missing");
        let mut app = clock_app(&dir);
        load(&mut app, &dir);
        assert_reading(&app, (1, 8.0 / 24.0, SIM_DAY_LENGTH_DEFAULT_SECS));
        assert_eq!(app.world().resource::<SimControlState>().speed, 1.0);
    }

    #[test]
    fn malformed_clock_file_is_rejected_as_a_whole() {
        let dir = temp_bundle("bad");
        let path = dir.join(SIM_CLOCK_OVERLAY_REL_PATH);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut app = clock_app(&dir);
        run(&mut app, 600);
        let before = reading(&app);
        let good = SimClockOverlaySnapshot {
            schema_version: SIM_CLOCK_SCHEMA_V1,
            days: 5.5,
            day_length_secs: 3_600,
            speed: 2.0,
        };
        let bad = [
            SimClockOverlaySnapshot { days: -1.0, ..good.clone() },
            SimClockOverlaySnapshot { days: f64::NAN, ..good.clone() },
            SimClockOverlaySnapshot { days: f64::INFINITY, ..good.clone() },
            SimClockOverlaySnapshot { day_length_secs: 1, ..good.clone() },
            SimClockOverlaySnapshot { day_length_secs: u64::MAX, ..good.clone() },
            SimClockOverlaySnapshot { speed: -1.0, ..good.clone() },
            SimClockOverlaySnapshot { speed: f32::NAN, ..good.clone() },
            SimClockOverlaySnapshot { speed: 1e9, ..good.clone() },
            SimClockOverlaySnapshot { schema_version: 9, ..good.clone() },
        ];
        for snap in &bad {
            write_sim_clock_ron(&path, snap).unwrap();
            load(&mut app, &dir);
            assert_reading(&app, before);
            assert_eq!(app.world().resource::<SimControlState>().speed, 1.0, "{snap:?}");
        }
        std::fs::write(&path, "not ron").unwrap();
        load(&mut app, &dir);
        assert_reading(&app, before);
    }
}
