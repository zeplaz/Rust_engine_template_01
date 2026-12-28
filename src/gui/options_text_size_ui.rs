//! **Options → Text size** — 100, 125 and 150 percent, the same scale the Ctrl +/− keys change.
//!
//! The section sends [`HudUiScaleRequest`]; [`crate::gui::hud::hud_ui_scale`] writes
//! [`HudDensityProfile`]. The chosen value is stored with the other per-user options.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;
use serde::{Deserialize, Serialize};

use super::hud::hud_ui_scale::HudUiScaleRequest;
use super::input_bindings::{load_user_ron, save_user_ron, user_options_root};
use super::options_keybindings_ui::KeybindingsBevyRoot;
use super::style::{CmdUiMonoFont, HudDensityProfile, UiPalette, UI_TEXT_SIZE_PRESETS};
use crate::gui::DeprecatedInteraction;

/// Saved HUD text size.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextSizeSettings {
    pub global_scale: f32,
}

impl Default for TextSizeSettings {
    fn default() -> Self {
        Self {
            global_scale: crate::gui::style::DEFAULT_UI_GLOBAL_SCALE,
        }
    }
}

impl TextSizeSettings {
    fn default_ron_path() -> PathBuf {
        user_options_root().join("text_size.ron")
    }

    fn load(path: &Path) -> Self {
        load_user_ron(path)
    }

    pub(crate) fn store(&self) -> Result<(), String> {
        save_user_ron(self, &Self::default_ron_path())
    }

    #[cfg(test)]
    fn store_at(&self, path: &Path) -> Result<(), String> {
        save_user_ron(self, path)
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct TextSizeButton(f32);

#[derive(Component)]
struct TextSizeOptionsSection;

pub(crate) struct TextSizeOptionsPlugin;

impl Plugin for TextSizeOptionsPlugin {
    fn build(&self, app: &mut App) {
        let stored = TextSizeSettings::load(&TextSizeSettings::default_ron_path());
        app.insert_resource(stored);
        if let Some(mut density) = app.world_mut().get_resource_mut::<HudDensityProfile>() {
            density.set_global_scale(stored.global_scale);
        } else {
            let mut density = HudDensityProfile::default();
            density.set_global_scale(stored.global_scale);
            app.insert_resource(density);
        }
        app.add_systems(
            Update,
            (
                text_size_option_clicks,
                persist_text_size,
                sync_text_size_options_section,
            )
                .chain(),
        );
    }
}

fn percent_label(scale: f32) -> String {
    format!("{}%", (scale * 100.0).round() as u32)
}

fn sync_text_size_options_section(
    mut commands: Commands,
    roots: Query<Entity, With<KeybindingsBevyRoot>>,
    sections: Query<(Entity, &ChildOf), With<TextSizeOptionsSection>>,
    density: Res<HudDensityProfile>,
    mut shown: Local<Option<u32>>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let Some(root) = roots.iter().next() else {
        return;
    };
    let key = density.text_size_percent();
    let current = sections.iter().find(|(_, p)| p.parent() == root).map(|(e, _)| e);
    if current.is_some() && *shown == Some(key) {
        return;
    }
    *shown = Some(key);
    if let Some(e) = current {
        commands.entity(e).despawn();
    }
    let tf = TextFont::from_font_size(12.0).with_font(mono.0.clone());
    let section = commands
        .spawn((
            TextSizeOptionsSection,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|s| {
            s.spawn((Text::new("Text size"), tf.clone(), TextColor(palette.bevy_primary_text())));
            s.spawn((
                Text::new("Same scale as Ctrl + and Ctrl −. Applied at once."),
                tf.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            s.spawn(Node {
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                for preset in UI_TEXT_SIZE_PRESETS {
                    let selected = (density.clamped_global_scale() - preset).abs() < 0.001;
                    row.spawn((
                        TextSizeButton(preset),
                        Button,
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(if selected {
                            palette.bevy_selection_wash()
                        } else {
                            palette.bevy_button_idle()
                        }),
                        BorderColor::all(palette.bevy_wire_magenta()),
                        FocusPolicy::Block,
                        children![(
                            Text::new(percent_label(preset)),
                            tf.clone(),
                            TextColor(palette.bevy_primary_text())
                        )],
                    ));
                }
                row.spawn((
                    Text::new(format!("Now {}%", key)),
                    tf.clone(),
                    TextColor(palette.bevy_primary_text()),
                ));
            });
        })
        .id();
    commands.entity(root).insert_children(3, &[section]);
}

fn persist_text_size(density: Res<HudDensityProfile>, mut stored: ResMut<TextSizeSettings>) {
    let scale = density.clamped_global_scale();
    if (stored.global_scale - scale).abs() < 1e-5 {
        return;
    }
    stored.global_scale = scale;
    if let Err(err) = stored.store() {
        warn!("text size was not saved: {err}");
    }
}

fn text_size_option_clicks(
    interactions: Query<(&DeprecatedInteraction, &TextSizeButton), Changed<DeprecatedInteraction>>,
    mut requests: MessageWriter<HudUiScaleRequest>,
) {
    for (interaction, which) in &interactions {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        requests.write(HudUiScaleRequest::Set(which.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_size_is_read_back() {
        let dir = std::env::temp_dir().join(format!("text_size_{}", std::process::id()));
        let path = dir.join("text_size.ron");
        assert!((TextSizeSettings::load(&path).global_scale - TextSizeSettings::default().global_scale).abs() < 1e-5);
        TextSizeSettings { global_scale: 1.5 }.store_at(&path).unwrap();
        assert!((TextSizeSettings::load(&path).global_scale - 1.5).abs() < 1e-5);
        let _ = std::fs::remove_dir_all(dir);
    }
}
