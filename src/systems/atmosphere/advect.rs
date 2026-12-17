//! Semi-Lagrangian drift for smoke / toxic / ash (`base_fire2_smoke.md` §3).
//!
//! **DEBT-011:** advect is clipmap L0 only — Field resource + Field-channel advect removed.
//! **W2:** per-texel wind from the previous tick's [`AtmosphereFrame`] tiles (CQ-39; runs before Frame rebuild).
//! **W4:** sole rain washout owner — uses previous-frame [`AtmosphereFrame`] rain (Frame runs after).

use bevy::prelude::*;

use crate::substrate::atmosphere::{
    advect_l0_with_wind_field, apply_l0_rain_washout, AtmosphereClipmapStack,
    L0_ADVECT_WRITER_WIND_ADVECT,
};
use crate::systems::sim_control::SimControlState;
use crate::systems::weather::WeatherField;

use super::diagnostics::AtmosphereDiagnostics;
use super::field::{ATMO_GRID_ORIGIN, ATMO_GRID_SIZE};
use super::frame::AtmosphereFrame;

pub fn advect_atmosphere_field(
    ctrl: Res<SimControlState>,
    sim_steps: crate::systems::sim_control::FixedSimSteps,
    // Bevy 0.20: missing Res panics — `If` skips this system when weather field absent (minimal test apps).
    If(field): If<Res<WeatherField>>,
    frame: Res<AtmosphereFrame>,
    mut stack: ResMut<AtmosphereClipmapStack>,
    mut diag: ResMut<AtmosphereDiagnostics>,
) {
    if !ctrl.should_tick() || !field.is_ready() || !frame.is_weather_ready() {
        return;
    }
    // PH-1: one fixed 0.2 s sub-step at a time, not frame time.
    for (_, dt) in sim_steps.sub_steps() {
        diag.advect_runs = diag.advect_runs.wrapping_add(1);

        let origin = ATMO_GRID_ORIGIN;
        let size = ATMO_GRID_SIZE;
        let frame_ready = frame.is_built();
        let frame_tiles = frame.tiles();
        let frame_w = frame.size().x;

        let mut advected = false;
        let mut washout = 0.0f32;
        if let Some(level0) = stack.levels.first_mut() {
            advect_l0_with_wind_field(level0, dt, |x, y| {
                if x >= size.x || y >= size.y {
                    return Vec2::ZERO;
                }
                let chunk = IVec2::new(origin.x + x as i32, origin.y + y as i32);
                frame
                    .weather_at_chunk(chunk)
                    .map(|w| w.wind_mps)
                    .unwrap_or(Vec2::ZERO)
            });
            // Previous-frame rain (AtmosphereFrame rebuilds after this set).
            washout = apply_l0_rain_washout(level0, dt, |x, y| {
                if !frame_ready || frame_w == 0 {
                    return 0.0;
                }
                let idx = (y * frame_w + x) as usize;
                frame_tiles
                    .get(idx)
                    .filter(|tile| tile.weather_valid)
                    .map(|tile| tile.weather.rain_mm_h)
                    .unwrap_or(0.0)
            });
            advected = true;
        }
        if washout > 0.0 {
            diag.rain_washout_mass = diag.rain_washout_mass + washout;
        }
        if advected {
            // W1: sole L0 advect writer; the dump reads `l0_advect_writers` from this mask.
            stack.note_advect_writer(L0_ADVECT_WRITER_WIND_ADVECT);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;

    use crate::substrate::atmosphere::{advect_l0_with_wind, AtmosphereClipLevel};

    #[test]
    fn calm_wind_leaves_l0_untouched_path() {
        let mut level = AtmosphereClipLevel {
            resolution: bevy::math::UVec2::new(4, 1),
            smoke_density: vec![0.5, 0.0, 0.0, 0.0],
            fog_density: vec![0.0; 4],
            toxicity: vec![0.0; 4],
            ash_density: vec![0.0; 4],
            ember_density: vec![0.0; 4],
            heat_distortion: vec![0.0; 4],
        };
        let before = level.smoke_density.clone();
        advect_l0_with_wind(&mut level, Vec2::X, 0.0, 1.0);
        assert_eq!(level.smoke_density, before);
    }

    fn toxicity_pulse_level() -> AtmosphereClipLevel {
        AtmosphereClipLevel {
            resolution: bevy::math::UVec2::new(4, 1),
            smoke_density: vec![0.0; 4],
            fog_density: vec![0.0; 4],
            toxicity: vec![0.0, 0.8, 0.0, 0.0],
            ash_density: vec![0.0; 4],
            ember_density: vec![0.0; 4],
            heat_distortion: vec![0.0; 4],
        }
    }

    #[test]
    fn toxicity_pulse_zero_motion_preserved_and_drift_deterministic() {
        // Zero speed: pulse untouched, smoke stays zero.
        let mut calm = toxicity_pulse_level();
        advect_l0_with_wind(&mut calm, Vec2::X, 0.0, 1.0);
        assert_eq!(calm.toxicity, vec![0.0, 0.8, 0.0, 0.0]);
        assert_eq!(calm.smoke_density, vec![0.0; 4]);

        // 256 m/s * 1 s * (2/512 texel per m/s) = exactly 1 texel toward +X.
        let mut a = toxicity_pulse_level();
        let mut b = toxicity_pulse_level();
        advect_l0_with_wind(&mut a, Vec2::X, 256.0, 1.0);
        advect_l0_with_wind(&mut b, Vec2::X, 256.0, 1.0);

        assert_eq!(a.toxicity, b.toxicity, "identical inputs must match");
        assert_eq!(a.smoke_density, b.smoke_density);
        assert_eq!(a.smoke_density, vec![0.0; 4], "smoke stays zero");

        // Pulse moved from cell 1 to cell 2 (downwind), decayed by 0.992.
        assert_eq!(a.toxicity[0], 0.0);
        assert_eq!(a.toxicity[1], 0.0);
        assert!((a.toxicity[2] - 0.8 * 0.992).abs() < 1e-5);
        assert_eq!(a.toxicity[3], 0.0);
    }
}
