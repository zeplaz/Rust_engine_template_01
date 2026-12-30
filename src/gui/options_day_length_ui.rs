//! **Options → Day length** — how many sim seconds one day/night takes on the game clock.
//! Shown as a section inside the Options panel ([`KeybindingsBevyRoot`]).
//!
//! The value is an operator control on [`SimControlState::day_length_secs`] (beside speed and
//! pause); the sim's [`crate::systems::sim_control::SimDayClock`] keeps the time of day when it
//! changes. The HUD clock, sun, sky and lamps all follow it.

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;

use super::options_keybindings_ui::KeybindingsBevyRoot;
use super::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;
use crate::systems::sim_control::SimControlState;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum DayLengthButton {
    Shorter,
    Longer,
}

#[derive(Component)]
struct DayLengthOptionsSection;

pub(crate) struct DayLengthOptionsPlugin;

impl Plugin for DayLengthOptionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (day_length_option_clicks, sync_day_length_options_section).chain());
    }
}

/// "2 h" / "20 min" for a day length in sim seconds.
#[must_use]
pub fn day_length_label(secs: u64) -> String {
    if secs % 3_600 == 0 {
        format!("{} h", secs / 3_600)
    } else {
        format!("{} min", (secs + 30) / 60)
    }
}

/// Real time one day takes at `speed` (for the hint line).
#[must_use]
pub fn real_day_label(secs: u64, speed: f32) -> String {
    let real = secs as f32 / speed.max(0.01);
    if real >= 3_600.0 {
        format!("{:.1} h", real / 3_600.0)
    } else if real >= 60.0 {
        format!("{:.0} min", real / 60.0)
    } else {
        format!("{real:.0} s")
    }
}

fn sync_day_length_options_section(
    mut commands: Commands,
    roots: Query<Entity, With<KeybindingsBevyRoot>>,
    sections: Query<(Entity, &ChildOf), With<DayLengthOptionsSection>>,
    ctrl: Option<Res<SimControlState>>,
    mut shown: Local<Option<(u64, i32)>>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let (Some(root), Some(ctrl)) = (roots.iter().next(), ctrl) else {
        return;
    };
    let key = (ctrl.day_length_secs, (ctrl.speed * 100.0).round() as i32);
    let current = sections.iter().find(|(_, p)| p.parent() == root).map(|(e, _)| e);
    if current.is_some() && *shown == Some(key) {
        return;
    }
    *shown = Some(key);
    if let Some(e) = current {
        commands.entity(e).despawn();
    }
    let tf = TextFont::from_font_size(12.0).with_font(mono.0.clone());
    let button = |label: &str, which: DayLengthButton| {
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
            DayLengthOptionsSection,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                margin: UiRect::vertical(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|s| {
            s.spawn((Text::new("Day length"), tf.clone(), TextColor(palette.bevy_primary_text())));
            s.spawn((
                Text::new(format!(
                    "One day and night on the HUD clock. At x{:.0} it takes {} of real time.",
                    ctrl.speed,
                    real_day_label(ctrl.day_length_secs, ctrl.speed)
                )),
                tf.clone(),
                TextColor(palette.bevy_text_muted()),
            ));
            s.spawn(Node { column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..default() })
                .with_children(|row| {
                    row.spawn(button("−", DayLengthButton::Shorter));
                    row.spawn((
                        Text::new(format!("{} of sim time", day_length_label(ctrl.day_length_secs))),
                        tf.clone(),
                        TextColor(palette.bevy_primary_text()),
                    ));
                    row.spawn(button("+", DayLengthButton::Longer));
                });
        })
        .id();
    commands.entity(root).insert_children(3, &[section]);
}

fn day_length_option_clicks(
    ctrl: Option<ResMut<SimControlState>>,
    interactions: Query<(&DeprecatedInteraction, &DayLengthButton), Changed<DeprecatedInteraction>>,
) {
    let Some(mut ctrl) = ctrl else {
        return;
    };
    for (interaction, which) in &interactions {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        ctrl.nudge_day_length(if *which == DayLengthButton::Longer { 1 } else { -1 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::sim_control::{SIM_DAY_LENGTH_DEFAULT_SECS, SIM_DAY_LENGTH_LADDER};

    #[test]
    fn day_length_steps_through_the_ladder_and_labels_read_plainly() {
        let mut c = SimControlState::default();
        assert_eq!(c.day_length_secs, SIM_DAY_LENGTH_DEFAULT_SECS);
        assert_eq!(day_length_label(c.day_length_secs), "2 h");
        for _ in 0..10 {
            c.nudge_day_length(-1);
        }
        assert_eq!(c.day_length_secs, SIM_DAY_LENGTH_LADDER[0]);
        assert_eq!(day_length_label(c.day_length_secs), "20 min");
        for _ in 0..10 {
            c.nudge_day_length(1);
        }
        assert_eq!(c.day_length_secs, 86_400);
        // A scenario's off-ladder value steps to its neighbours.
        c.set_day_length_secs(5_000);
        c.nudge_day_length(1);
        assert_eq!(c.day_length_secs, 7_200);
        c.set_day_length_secs(1);
        assert_eq!(c.day_length_secs, 60, "clamped to the 60 s floor");
        assert_eq!(real_day_label(7_200, 10.0), "12 min");
        assert_eq!(real_day_label(86_400, 10.0), "2.4 h");
    }
}
