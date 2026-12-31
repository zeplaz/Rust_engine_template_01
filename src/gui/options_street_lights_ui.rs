//! **Options → Street lights** — the player's street-light choice, shown as a section inside the
//! Options panel ([`KeybindingsBevyRoot`]): lamps along roads on/off, their spacing in metres,
//! and lamps at building entrances on/off.
//!
//! [`StreetLightSettings`] is a per-user view option (sole writer: [`street_light_option_clicks`]).
//! The voxel view reads it to derive lamps from the drawn roads
//! (`render::pixel_world::power_lights`); it has no gameplay effect.

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::input_bindings::{load_user_ron, save_user_ron, user_options_root};
use super::options_keybindings_ui::KeybindingsBevyRoot;
use super::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// Street-light view option.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreetLightSettings {
    /// Master switch for both road and entrance lamps.
    pub enabled: bool,
    /// Distance between road lamps (m). `None`: each road style keeps its own.
    pub own_spacing_m: Option<f32>,
    /// One lamp at each power-consumer building's entrance.
    pub at_entrances: bool,
}

impl StreetLightSettings {
    pub const SPACING_MIN_M: f32 = 10.0;
    pub const SPACING_MAX_M: f32 = 120.0;
    pub const SPACING_STEP_M: f32 = 5.0;
    /// First distance offered when leaving the road styles' own.
    pub const SPACING_START_M: f32 = 30.0;

    fn path() -> PathBuf {
        user_options_root().join("street_lights.ron")
    }

    fn load(path: &Path) -> Self {
        let mut settings: Self = load_user_ron(path);
        settings.own_spacing_m = settings
            .own_spacing_m
            .filter(|m| m.is_finite())
            .map(|m| m.clamp(Self::SPACING_MIN_M, Self::SPACING_MAX_M));
        settings
    }

    fn spacing_label(&self) -> String {
        self.own_spacing_m.map_or_else(|| "Spacing by road style".into(), |m| format!("Spacing {m} m"))
    }

    /// Moves the spacing by `delta_m`, kept inside the allowed band. The first press sets
    /// [`Self::SPACING_START_M`].
    pub fn nudge_spacing(&mut self, delta_m: f32) {
        self.own_spacing_m = Some(
            self.own_spacing_m
                .map_or(Self::SPACING_START_M, |m| (m + delta_m).clamp(Self::SPACING_MIN_M, Self::SPACING_MAX_M)),
        );
    }
}

impl Default for StreetLightSettings {
    fn default() -> Self {
        Self { enabled: true, own_spacing_m: None, at_entrances: true }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum StreetLightOptionButton {
    ToggleRoads,
    SpacingDown,
    SpacingUp,
    SpacingByStyle,
    ToggleEntrances,
    RelightBurnt,
}

#[derive(Component)]
struct StreetLightOptionsSection;

pub(crate) struct StreetLightOptionsPlugin;

impl Plugin for StreetLightOptionsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(StreetLightSettings::load(&StreetLightSettings::path())).add_systems(
            Update,
            (street_light_option_clicks, sync_street_light_options_section).chain(),
        );
    }
}

fn on_off(v: bool) -> &'static str {
    if v {
        "on"
    } else {
        "off"
    }
}

fn sync_street_light_options_section(
    mut commands: Commands,
    roots: Query<Entity, With<KeybindingsBevyRoot>>,
    sections: Query<(Entity, &ChildOf), With<StreetLightOptionsSection>>,
    settings: Res<StreetLightSettings>,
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
    let button = |label: String, which: StreetLightOptionButton| {
        (
            which,
            Button,
            UiButton::new(UiButtonVariant::Normal),
            button_node(),
            BackgroundColor(palette.bevy_button_idle()),
            BorderColor::all(palette.bevy_wire_magenta()),
            FocusPolicy::Block,
            children![(UiButtonLabel, Text::new(label), tf.clone(), TextColor(palette.bevy_primary_text()))],
        )
    };
    let section = commands
        .spawn((
            StreetLightOptionsSection,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|s| {
            s.spawn((Text::new("Street lights"), tf.clone(), TextColor(palette.bevy_primary_text())));
            s.spawn((
                Text::new("Without power, street and entrance lamps go dark. Red warnings appear on buildings."),
                tf.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            s.spawn(button(
                format!("Street and entrance lamps: {}", on_off(settings.enabled)),
                StreetLightOptionButton::ToggleRoads,
            ));
            s.spawn(Node { column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..default() })
                .with_children(|row| {
                    row.spawn(button("−".into(), StreetLightOptionButton::SpacingDown));
                    row.spawn((
                        Text::new(settings.spacing_label()),
                        tf.clone(),
                        TextColor(palette.bevy_primary_text()),
                    ));
                    row.spawn(button("+".into(), StreetLightOptionButton::SpacingUp));
                    if settings.own_spacing_m.is_some() {
                        row.spawn(button("Use road style".into(), StreetLightOptionButton::SpacingByStyle));
                    }
                });
            s.spawn(button(
                format!("Include entrances when enabled: {}", on_off(settings.at_entrances)),
                StreetLightOptionButton::ToggleEntrances,
            ));
            s.spawn((
                Text::new("Washed-out roads lose their posts. After the road is rebuilt, burnt-out posts stay dark until relit."),
                tf.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            s.spawn(button("Relight burnt-out lamps".into(), StreetLightOptionButton::RelightBurnt));
        })
        .id();
    // Under the panel title lines (title, subtitle, capture hint), above the key rows.
    commands.entity(root).insert_children(3, &[section]);
}

fn street_light_option_clicks(
    mut settings: ResMut<StreetLightSettings>,
    mut strokes: Option<ResMut<crate::render::pixel_world::street_lamps::StreetLampStrokeQueue>>,
    interactions: Query<(&DeprecatedInteraction, &StreetLightOptionButton), Changed<DeprecatedInteraction>>,
) {
    let before = settings.clone();
    for (interaction, which) in &interactions {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        match which {
            StreetLightOptionButton::ToggleRoads => settings.enabled = !settings.enabled,
            StreetLightOptionButton::ToggleEntrances => settings.at_entrances = !settings.at_entrances,
            StreetLightOptionButton::SpacingDown => settings.nudge_spacing(-StreetLightSettings::SPACING_STEP_M),
            StreetLightOptionButton::SpacingUp => settings.nudge_spacing(StreetLightSettings::SPACING_STEP_M),
            StreetLightOptionButton::SpacingByStyle => settings.own_spacing_m = None,
            StreetLightOptionButton::RelightBurnt => {
                if let Some(queue) = strokes.as_mut() {
                    queue.push(crate::render::pixel_world::street_lamps::StreetLampStroke::RelightAll);
                }
            }
        }
    }
    if *settings != before {
        if let Err(error) = save_user_ron(&*settings, &StreetLightSettings::path()) {
            warn!("Could not save street light options: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn street_light_preferences_survive_restart_and_reject_bad_spacing() {
        let dir = std::env::temp_dir().join(format!("street_lights_{}", std::process::id()));
        let path = dir.join("street_lights.ron");
        let mut saved = StreetLightSettings { enabled: false, own_spacing_m: Some(35.0), at_entrances: false };
        save_user_ron(&saved, &path).unwrap();
        assert_eq!(StreetLightSettings::load(&path), saved);
        for (value, expected) in [(f32::NAN, None), (-5.0, Some(10.0)), (30.0, Some(30.0)), (500.0, Some(120.0))] {
            saved.own_spacing_m = Some(value);
            save_user_ron(&saved, &path).unwrap();
            let loaded = StreetLightSettings::load(&path);
            assert_eq!(loaded.own_spacing_m, expected);
            assert!(!loaded.enabled && !loaded.at_entrances);
        }
        std::fs::write(&path, "broken").unwrap();
        assert_eq!(StreetLightSettings::load(&path), StreetLightSettings::default());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir(dir);
    }

    #[test]
    fn spacing_follows_the_road_style_until_set_and_stays_in_band() {
        let mut s = StreetLightSettings::default();
        assert_eq!(s.own_spacing_m, None);
        s.nudge_spacing(StreetLightSettings::SPACING_STEP_M);
        assert_eq!(s.own_spacing_m, Some(30.0), "30 m can be chosen");
        for _ in 0..100 {
            s.nudge_spacing(-StreetLightSettings::SPACING_STEP_M);
        }
        assert_eq!(s.own_spacing_m, Some(StreetLightSettings::SPACING_MIN_M));
        for _ in 0..100 {
            s.nudge_spacing(StreetLightSettings::SPACING_STEP_M);
        }
        assert_eq!(s.own_spacing_m, Some(StreetLightSettings::SPACING_MAX_M));
    }
}
