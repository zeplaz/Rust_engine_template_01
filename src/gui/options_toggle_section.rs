//! One two-way choice as a section inside the Options panel ([`KeybindingsBevyRoot`]): a note and a
//! button that flips and stores it. Each option says what it is through [`OptionToggle`].

use std::marker::PhantomData;

use bevy::ecs::component::Mutable;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;

use super::options_keybindings_ui::KeybindingsBevyRoot;
use super::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// A stored per-user choice between two states.
pub(super) trait OptionToggle: Resource<Mutability = Mutable> + Sized {
    /// What the choice does, shown above its button.
    const NOTE: &'static str;
    /// Button text for the current state.
    fn label(&self) -> &'static str;
    fn flip(&mut self);
    fn store(&self) -> Result<(), String>;

    /// Flips the choice and keeps it for the next start.
    fn flip_and_store(&mut self) {
        self.flip();
        if let Err(e) = self.store() {
            warn!("option \"{}\" not saved: {e}", self.label());
        }
    }
}

#[derive(Component)]
struct ToggleSection<S>(PhantomData<S>);

#[derive(Component)]
struct ToggleButton<S>(PhantomData<S>);

/// Draws and runs the section of `S`. The option's own plugin inserts the resource.
pub(super) fn add_option_toggle<S: OptionToggle>(app: &mut App) {
    app.add_systems(Update, (toggle_clicks::<S>, sync_toggle_section::<S>).chain());
}

fn sync_toggle_section<S: OptionToggle>(
    mut commands: Commands,
    roots: Query<Entity, With<KeybindingsBevyRoot>>,
    sections: Query<(Entity, &ChildOf), With<ToggleSection<S>>>,
    settings: Res<S>,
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
    let section = commands
        .spawn((
            ToggleSection::<S>(PhantomData),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|s| {
            s.spawn((Text::new(S::NOTE), tf.clone(), TextColor(palette.bevy_text_muted())));
            s.spawn((
                ToggleButton::<S>(PhantomData),
                Button,
                Node {
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(palette.bevy_button_idle()),
                BorderColor::all(palette.bevy_wire_magenta()),
                FocusPolicy::Block,
                children![(Text::new(settings.label()), tf.clone(), TextColor(palette.bevy_primary_text()))],
            ));
        })
        .id();
    commands.entity(root).insert_children(3, &[section]);
}

fn toggle_clicks<S: OptionToggle>(
    mut settings: ResMut<S>,
    interactions: Query<&DeprecatedInteraction, (With<ToggleButton<S>>, Changed<DeprecatedInteraction>)>,
) {
    for _ in interactions.iter().filter(|i| **i == DeprecatedInteraction::Pressed) {
        settings.flip_and_store();
    }
}
