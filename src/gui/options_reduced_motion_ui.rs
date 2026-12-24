//! **Options → Reduced motion** — the player's choice to keep plant plumes still, shown as a section
//! inside the Options panel ([`KeybindingsBevyRoot`]).
//!
//! [`ReducedMotionSettings`] is a stored per-user view option (sole writer:
//! [`reduced_motion_option_clicks`]). The exhaust domain reads it and draws the static operating
//! mark at every zoom; it has no gameplay effect.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;
use serde::{Deserialize, Serialize};

use super::input_bindings::{load_user_ron, save_user_ron, user_options_root};
use super::options_keybindings_ui::KeybindingsBevyRoot;
use super::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// Reduced-motion view option.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReducedMotionSettings {
    /// A working plant shows a still mark instead of a moving plume.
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

#[derive(Component)]
struct ReducedMotionButton;

#[derive(Component)]
struct ReducedMotionOptionsSection;

pub(crate) struct ReducedMotionOptionsPlugin;

impl Plugin for ReducedMotionOptionsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ReducedMotionSettings::load(&ReducedMotionSettings::default_ron_path()))
            .add_systems(
                Update,
                (reduced_motion_option_clicks, sync_reduced_motion_options_section).chain(),
            );
    }
}

fn sync_reduced_motion_options_section(
    mut commands: Commands,
    roots: Query<Entity, With<KeybindingsBevyRoot>>,
    sections: Query<(Entity, &ChildOf), With<ReducedMotionOptionsSection>>,
    settings: Res<ReducedMotionSettings>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let Some(root) = roots.iter().next() else {
        return;
    };
    let current = sections.iter().find(|(_, p)| p.parent() == root).map(|(e, _)| e);
    if current.is_some() && !settings.is_changed() {
        return;
    }
    if let Some(e) = current {
        commands.entity(e).despawn();
    }
    let tf = TextFont::from_font_size(12.0).with_font(mono.0.clone());
    let label = if settings.enabled { "Reduced motion: on" } else { "Reduced motion: off" };
    let section = commands
        .spawn((
            ReducedMotionOptionsSection,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|s| {
            s.spawn((
                Text::new("A working plant shows a still mark instead of a moving plume"),
                tf.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            s.spawn((
                ReducedMotionButton,
                Button,
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(palette.bevy_button_idle()),
                BorderColor::all(palette.bevy_wire_magenta()),
                FocusPolicy::Block,
                children![(Text::new(label), tf.clone(), TextColor(palette.bevy_primary_text()))],
            ));
        })
        .id();
    commands.entity(root).insert_children(3, &[section]);
}

fn reduced_motion_option_clicks(
    mut settings: ResMut<ReducedMotionSettings>,
    interactions: Query<&DeprecatedInteraction, (With<ReducedMotionButton>, Changed<DeprecatedInteraction>)>,
) {
    for interaction in &interactions {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        settings.enabled = !settings.enabled;
        if let Err(e) = settings.save(&ReducedMotionSettings::default_ron_path()) {
            warn!("reduced motion option not saved: {e}");
        }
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
