//! **Options → Reduced motion** — the player's choice to keep plant plumes still, shown as a section
//! inside the Options panel ([`super::options_toggle_section`]).
//!
//! [`ReducedMotionSettings`] is a stored per-user view option (sole writer: its section). Views
//! read it to hold moving or blinking effects still at every zoom; it has no gameplay effect.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::input_bindings::{load_user_ron, save_user_ron, user_options_root};
use super::options_toggle_section::{add_option_toggle, OptionToggle};

/// Reduced-motion view option.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReducedMotionSettings {
    /// Moving and blinking effects rest; what they show stays on screen.
    pub enabled: bool,
}

impl ReducedMotionSettings {
    fn default_ron_path() -> PathBuf {
        user_options_root().join("reduced_motion.ron")
    }

    /// The stored choice, or the default when the file is missing or invalid.
    fn load(path: &Path) -> Self {
        load_user_ron(path)
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        save_user_ron(self, path)
    }
}

impl OptionToggle for ReducedMotionSettings {
    const NOTE: &'static str =
        "Holds plant plumes and fans, flames, burning trees, front pulses, cloud flicker, heat haze, engine smoke, flare light, warning blinks and the selection pulse still";

    fn label(&self) -> &'static str {
        if self.enabled { "Reduced motion: on" } else { "Reduced motion: off" }
    }

    fn flip(&mut self) {
        self.enabled = !self.enabled;
    }

    fn store(&self) -> Result<(), String> {
        self.save(&Self::default_ron_path())
    }
}

pub(crate) struct ReducedMotionOptionsPlugin;

impl Plugin for ReducedMotionOptionsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ReducedMotionSettings::load(&ReducedMotionSettings::default_ron_path()));
        add_option_toggle::<ReducedMotionSettings>(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_is_off_by_default_and_survives_a_save() {
        let dir = std::env::temp_dir().join(format!("reduced_motion_{}", std::process::id()));
        let path = dir.join("reduced_motion.ron");
        assert!(!ReducedMotionSettings::load(&path).enabled);
        ReducedMotionSettings { enabled: true }.save(&path).unwrap();
        assert!(ReducedMotionSettings::load(&path).enabled);
        let _ = std::fs::remove_dir_all(dir);
    }
}
