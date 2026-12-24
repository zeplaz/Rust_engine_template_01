//! **Options → Window**: the game in a framed window or filling the screen without a frame. Also on
//! Alt+Enter.
//!
//! Without a frame the drawn picture and the window share one corner, so a graphics driver that
//! places the picture by the outer corner cannot shift it away from the pointer.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use serde::{Deserialize, Serialize};

use super::input_bindings::{load_user_ron, save_user_ron, user_options_root};
use super::options_toggle_section::{add_option_toggle, OptionToggle};
use crate::render::probes::vfx_capture_env::vfx_capture_enabled;

/// How the game window sits on the screen.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WindowSettings {
    /// Fills the monitor it is on, without a frame.
    full_screen: bool,
}

impl WindowSettings {
    fn default_ron_path() -> PathBuf {
        user_options_root().join("window.ron")
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        save_user_ron(self, path)
    }

    fn mode(&self) -> WindowMode {
        if self.full_screen {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        }
    }
}

impl OptionToggle for WindowSettings {
    const NOTE: &'static str = "Fill the screen, or play in a window (Alt+Enter)";

    fn label(&self) -> &'static str {
        if self.full_screen { "Window: full screen" } else { "Window: framed" }
    }

    fn flip(&mut self) {
        self.full_screen = !self.full_screen;
    }

    fn store(&self) -> Result<(), String> {
        self.save(&Self::default_ron_path())
    }
}

pub(crate) struct WindowOptionsPlugin;

impl Plugin for WindowOptionsPlugin {
    fn build(&self, app: &mut App) {
        // Captured pictures are compared with each other and need one size.
        let settings =
            if vfx_capture_enabled() { WindowSettings::default() } else { load_user_ron(&WindowSettings::default_ron_path()) };
        app.insert_resource::<WindowSettings>(settings);
        add_option_toggle::<WindowSettings>(app);
        app.add_systems(Update, (window_shortcut, apply_window_mode).chain());
    }
}

fn window_shortcut(keys: Res<ButtonInput<KeyCode>>, mut settings: ResMut<WindowSettings>) {
    if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) && keys.just_pressed(KeyCode::Enter) {
        settings.flip_and_store();
    }
}

/// Sole writer of the primary window's mode.
fn apply_window_mode(settings: Res<WindowSettings>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if !settings.is_changed() {
        return;
    }
    for mut window in &mut windows {
        if window.mode != settings.mode() {
            window.mode = settings.mode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_follows_the_choice_and_the_choice_survives_a_save() {
        let mut app = App::new();
        app.init_resource::<WindowSettings>().add_systems(Update, apply_window_mode);
        let window = app.world_mut().spawn((Window::default(), PrimaryWindow)).id();
        app.update();
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, WindowMode::Windowed);
        app.world_mut().resource_mut::<WindowSettings>().flip();
        app.update();
        let mode = app.world().get::<Window>(window).unwrap().mode;
        assert_eq!(mode, WindowMode::BorderlessFullscreen(MonitorSelection::Current));

        let dir = std::env::temp_dir().join(format!("window_option_{}", std::process::id()));
        let path = dir.join("window.ron");
        app.world().resource::<WindowSettings>().save(&path).unwrap();
        assert!(load_user_ron::<WindowSettings>(&path).full_screen);
        let _ = std::fs::remove_dir_all(dir);
    }
}
