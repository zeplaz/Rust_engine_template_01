//! Engineering quality console — PLAN-ENGINEERING-QUALITY-FLOWS EQ-3…EQ-5.
//! Reads [`EngineeringFrame`]; enqueues [`EngineeringCommandQueue`] only.

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::gui::DeprecatedInteraction;
use crate::gui::hud::panel_drag::HudPanelDrag;
use crate::gui::style::{UiPalette, UiSpacing};
use crate::research::{
    EngineeringAspect, EngineeringCmd, EngineeringCommandQueue, EngineeringFrame,
    EngineeringUiFilter, EngineeringWindowRequest, ProductionDoctrine,
};

#[derive(Component)]
pub struct EngineeringConsoleRoot;

#[derive(Component)]
pub struct EngineeringConsoleBody;

#[derive(Component)]
pub struct EngineeringChartBars;

#[derive(Component)]
pub struct EngineeringCloseButton;

#[derive(Component)]
pub struct EngineeringDoctrineButton {
    pub doctrine: ProductionDoctrine,
}

/// Spends banked design points on one aspect of the selected design.
#[derive(Component)]
pub struct EngineeringAspectButton {
    pub aspect: EngineeringAspect,
}

/// Moves the selection to the next or previous design.
#[derive(Component)]
pub struct EngineeringDesignStepButton {
    pub forward: bool,
}

/// Line that names the design the buttons below it act on.
#[derive(Component)]
pub struct EngineeringSelectedLabel;

pub struct EngineeringConsolePlugin;

impl Plugin for EngineeringConsolePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                open_engineering_console_system,
                engineering_close_click_system,
                engineering_design_step_system,
                engineering_doctrine_click_system,
                engineering_aspect_click_system,
                sync_engineering_console_body_system,
                sync_engineering_selected_label_system,
                sync_engineering_chart_bars_system,
            )
                .chain(),
        );
    }
}

fn open_engineering_console_system(
    mut commands: Commands,
    mut req: ResMut<EngineeringWindowRequest>,
    mut filter: ResMut<EngineeringUiFilter>,
    roots: Query<Entity, With<EngineeringConsoleRoot>>,
    palette: Res<UiPalette>,
) {
    if !req.open {
        return;
    }
    req.open = false;
    if let Some(stream) = req.focus_stream.take() {
        filter.stream = Some(stream);
    }
    filter.window_open = true;
    if !roots.is_empty() {
        return;
    }
    spawn_engineering_console(&mut commands, &palette);
}

/// Shown until a plant has finished its first unit.
const NO_DESIGN_TEXT: &str = "No design built yet";

fn spawn_engineering_console(commands: &mut Commands, look: &UiPalette) {
    let spacing = UiSpacing::default();
    commands
        .spawn((
            EngineeringConsoleRoot,
            HudPanelDrag::card(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(120.0),
                top: Val::Px(80.0),
                width: Val::Px(520.0),
                height: Val::Px(460.0),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                padding: UiRect::all(Val::Px(spacing.sm)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(look.bevy_hud_panel_fill()),
            BorderColor::all(look.bevy_border_subtle()),
            ZIndex(40),
            Name::new("EngineeringConsole"),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(spacing.bar_title),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(look.bevy_header_bar()),
            ))
            .with_children(|bar| {
                bar.spawn((
                    Text::new("Engineering"),
                    TextFont::from_font_size(16.0),
                    TextColor(look.bevy_primary_text()),
                ));
                bar.spawn((
                    Button,
                    UiButton::new(UiButtonVariant::Normal),
                    EngineeringCloseButton,
                    DeprecatedInteraction::default(),
                    button_node(),
                    BackgroundColor(look.bevy_button_idle()),
                ))
                .with_children(|b| {
                    b.spawn((
                        UiButtonLabel, Text::new("Close"),
                        TextFont::from_font_size(12.0),
                        TextColor(look.bevy_primary_text()),
                    ));
                });
            });

            root.spawn((
                EngineeringConsoleBody,
                Text::new("Loading engineering snapshot…"),
                TextFont::from_font_size(12.0),
                TextColor(look.bevy_primary_text()),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    margin: UiRect::top(Val::Px(spacing.sm)),
                    ..default()
                },
            ));

            root.spawn((
                EngineeringChartBars,
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(72.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::FlexEnd,
                    column_gap: Val::Px(2.0),
                    margin: UiRect::top(Val::Px(spacing.sm)),
                    ..default()
                },
            ));

            root.spawn((Node {
                width: Val::Percent(100.0),
                height: Val::Px(28.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },))
            .with_children(|row| {
                for (label, forward) in [("Previous", false), ("Next", true)] {
                    row.spawn((
                        Button,
                        UiButton::new(UiButtonVariant::Normal),
                        EngineeringDesignStepButton { forward },
                        DeprecatedInteraction::default(),
                        button_node(),
                        BackgroundColor(look.bevy_button_idle()),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            UiButtonLabel, Text::new(label),
                            TextFont::from_font_size(11.0),
                            TextColor(look.bevy_primary_text()),
                        ));
                    });
                }
                row.spawn((
                    EngineeringSelectedLabel,
                    Text::new(NO_DESIGN_TEXT),
                    TextFont::from_font_size(11.0),
                    TextColor(look.bevy_primary_text()),
                ));
            });

            root.spawn((Node {
                width: Val::Percent(100.0),
                height: Val::Px(28.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },))
            .with_children(|row| {
                for (label, doctrine) in [
                    ("Mass", ProductionDoctrine::Mass),
                    ("Iterate", ProductionDoctrine::Iterate),
                    ("Prototype", ProductionDoctrine::Prototype),
                ] {
                    row.spawn((
                        Button,
                        UiButton::new(UiButtonVariant::Normal),
                        EngineeringDoctrineButton { doctrine },
                        DeprecatedInteraction::default(),
                        button_node(),
                        BackgroundColor(look.bevy_button_idle()),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            UiButtonLabel, Text::new(label),
                            TextFont::from_font_size(11.0),
                            TextColor(look.bevy_primary_text()),
                        ));
                    });
                }
                for (label, aspect) in [
                    ("+Qual", EngineeringAspect::Quality),
                    ("+Spare", EngineeringAspect::Spares),
                    ("+Std", EngineeringAspect::Standardization),
                ] {
                    row.spawn((
                        Button,
                        UiButton::new(UiButtonVariant::Normal),
                        EngineeringAspectButton { aspect },
                        DeprecatedInteraction::default(),
                        button_node(),
                        BackgroundColor(look.bevy_button_idle()),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            UiButtonLabel, Text::new(label),
                            TextFont::from_font_size(11.0),
                            TextColor(look.bevy_primary_text()),
                        ));
                    });
                }
            });
        });
}

fn engineering_close_click_system(
    mut commands: Commands,
    mut filter: ResMut<EngineeringUiFilter>,
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<EngineeringCloseButton>)>,
    roots: Query<Entity, With<EngineeringConsoleRoot>>,
) {
    for interaction in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        filter.window_open = false;
        for e in &roots {
            commands.entity(e).despawn();
        }
    }
}

fn engineering_design_step_system(
    q: Query<(&DeprecatedInteraction, &EngineeringDesignStepButton), Changed<DeprecatedInteraction>>,
    frame: Res<EngineeringFrame>,
    mut filter: ResMut<EngineeringUiFilter>,
) {
    for (interaction, btn) in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            filter.selected_design = frame.design_beside_selected(btn.forward);
        }
    }
}

fn engineering_doctrine_click_system(
    q: Query<(&DeprecatedInteraction, &EngineeringDoctrineButton), Changed<DeprecatedInteraction>>,
    frame: Res<EngineeringFrame>,
    mut queue: ResMut<EngineeringCommandQueue>,
) {
    for (interaction, btn) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let Some(row) = frame.selected_row() else {
            continue;
        };
        queue.push(EngineeringCmd::SetDoctrine {
            faction_slot: frame.faction_slot,
            design_id: row.design_id.clone(),
            stream: row.stream,
            doctrine: btn.doctrine,
        });
    }
}

fn engineering_aspect_click_system(
    q: Query<(&DeprecatedInteraction, &EngineeringAspectButton), Changed<DeprecatedInteraction>>,
    frame: Res<EngineeringFrame>,
    mut queue: ResMut<EngineeringCommandQueue>,
) {
    for (interaction, btn) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let Some(row) = frame.selected_row() else {
            continue;
        };
        // The book refuses the step when the stream's bank is too low; the label shows both figures.
        queue.push(EngineeringCmd::SpendAspect {
            faction_slot: frame.faction_slot,
            design_id: row.design_id.clone(),
            stream: row.stream,
            aspect: btn.aspect,
            steps: 1,
        });
    }
}

fn selected_design_text(frame: &EngineeringFrame) -> String {
    let Some(row) = frame.selected_row() else {
        return NO_DESIGN_TEXT.into();
    };
    let bank = frame
        .streams
        .iter()
        .find(|s| s.stream == row.stream)
        .map_or(0.0, |s| s.pool);
    let retool = if row.recipe.retool_active { ", retooling" } else { "" };
    format!(
        "{}: {}{retool} · {bank:.1} DP, a step costs {:.1}",
        row.design_id,
        row.doctrine.as_str(),
        frame.aspect_step_cost
    )
}

fn sync_engineering_selected_label_system(
    frame: Res<EngineeringFrame>,
    mut q: Query<&mut Text, With<EngineeringSelectedLabel>>,
) {
    let Ok(mut text) = q.single_mut() else {
        return;
    };
    let next = selected_design_text(&frame);
    if text.0 != next {
        text.0 = next;
    }
}

fn sync_engineering_console_body_system(
    frame: Res<EngineeringFrame>,
    mut q: Query<&mut Text, With<EngineeringConsoleBody>>,
) {
    let Ok(mut text) = q.single_mut() else {
        return;
    };
    let mut lines = Vec::new();
    lines.push(format!(
        "Faction {} · rev {} · designs {}",
        frame.faction_slot,
        frame.revision,
        frame.designs.len()
    ));
    for s in &frame.streams {
        lines.push(format!("[{}] pool {:.1} DP", s.stream.as_str(), s.pool));
    }
    // Six rows fit; scroll them so the selected design is always one of them.
    let selected = frame.selected_index();
    let first = selected.map_or(0, |at| at.saturating_sub(5));
    for (i, d) in frame.designs.iter().enumerate().skip(first).take(6) {
        let mark = if selected == Some(i) { "> " } else { "" };
        lines.push(format!(
            "{mark}{} · {} · n={} q={:.2} spare={:.2} fail={:.2} thru×{:.2}",
            d.design_id,
            d.doctrine.as_str(),
            d.units_produced,
            d.last_batch_quality,
            d.spare_depth_01,
            d.failure_bias_01,
            d.recipe.throughput_mul
        ));
    }
    if let Some(b) = frame.recent_batches.last() {
        lines.push(format!(
            "Last batch #{} {} q={:.2} ({})",
            b.batch_id,
            b.design_id,
            b.quality_01,
            b.doctrine.as_str()
        ));
    }
    *text = Text::new(lines.join("\n"));
}

fn sync_engineering_chart_bars_system(
    mut commands: Commands,
    frame: Res<EngineeringFrame>,
    charts: Query<Entity, With<EngineeringChartBars>>,
    look: Res<UiPalette>,
) {
    let Ok(chart) = charts.single() else {
        return;
    };
    if !frame.is_changed() {
        return;
    }
    commands.entity(chart).despawn_related::<Children>();
    let samples: Vec<f32> = if frame.dp_income_history.is_empty() {
        frame
            .designs
            .iter()
            .map(|d| d.last_batch_quality)
            .collect()
    } else {
        frame.dp_income_history.clone()
    };
    let max_v = samples.iter().copied().fold(0.05_f32, f32::max);
    let start = samples.len().saturating_sub(24);
    for (i, v) in samples[start..].iter().copied().enumerate() {
        let h = ((v / max_v) * 68.0).clamp(2.0, 68.0);
        let color = if i % 2 == 0 {
            look.bevy_accent_terminal()
        } else {
            look.bevy_border_subtle()
        };
        commands.entity(chart).with_children(|c| {
            c.spawn((
                Node {
                    width: Val::Px(8.0),
                    height: Val::Px(h),
                    ..default()
                },
                BackgroundColor(color),
            ));
        });
    }
}

/// Tray overview text builder (EQ-5).
#[must_use]
pub fn format_engineering_tray_overview(frame: &EngineeringFrame) -> String {
    let mut lines = vec!["Engineering overview".to_string()];
    if frame.streams.is_empty() {
        lines.push("No DP streams yet — labs / production will fill this.".into());
        lines.push("Pop out → full Engineering window.".into());
        return lines.join("\n");
    }
    for s in &frame.streams {
        lines.push(format!("{} pool {:.1}", s.stream.as_str(), s.pool));
    }
    if let Some(worst) = frame
        .designs
        .iter()
        .min_by(|a, b| a.last_batch_quality.total_cmp(&b.last_batch_quality))
    {
        lines.push(format!(
            "Worst batch quality: {} {:.2}",
            worst.design_id, worst.last_batch_quality
        ));
    }
    if let Some(spare) = frame
        .designs
        .iter()
        .min_by(|a, b| a.spare_depth_01.total_cmp(&b.spare_depth_01))
    {
        lines.push(format!(
            "Spare pressure: {} {:.0}%",
            spare.design_id,
            spare.spare_depth_01 * 100.0
        ));
    }
    lines.push("Pop out → full Engineering window (sliders / doctrine / charts).".into());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::{engineering::publish_engineering_frame_system, DesignPointBook, EngineeringStream};

    #[test]
    fn engineering_buttons_act_on_the_design_named_in_the_window() {
        let mut book = DesignPointBook::default();
        for id in ["mfg_a", "mfg_b"] {
            book.record_production(0, id, EngineeringStream::Military, 1, 1);
        }
        let mut app = App::new();
        app.insert_resource(book)
            .init_resource::<EngineeringFrame>()
            .init_resource::<EngineeringUiFilter>()
            .init_resource::<EngineeringCommandQueue>()
            .add_systems(
                Update,
                (
                    engineering_design_step_system,
                    publish_engineering_frame_system,
                    engineering_doctrine_click_system,
                    engineering_aspect_click_system,
                )
                    .chain(),
            );
        app.update();
        assert!(selected_design_text(app.world().resource::<EngineeringFrame>()).starts_with("mfg_a: mass"));

        let pressed = DeprecatedInteraction::Pressed;
        app.world_mut().spawn((pressed, EngineeringDesignStepButton { forward: true }));
        app.world_mut().spawn((pressed, EngineeringDoctrineButton { doctrine: ProductionDoctrine::Iterate }));
        app.world_mut().spawn((pressed, EngineeringAspectButton { aspect: EngineeringAspect::Quality }));
        app.update();
        assert!(selected_design_text(app.world().resource::<EngineeringFrame>()).starts_with("mfg_b: mass"));
        let cmds = &app.world().resource::<EngineeringCommandQueue>().cmds;
        assert_eq!(cmds.len(), 2);
        assert!(cmds.iter().all(|c| matches!(
            c,
            EngineeringCmd::SetDoctrine { design_id, .. } | EngineeringCmd::SpendAspect { design_id, .. }
                if design_id == "mfg_b"
        )));
    }
}
