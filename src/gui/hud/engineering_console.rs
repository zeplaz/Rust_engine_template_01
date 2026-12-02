//! Engineering quality console — PLAN-ENGINEERING-QUALITY-FLOWS EQ-3…EQ-5.
//! Reads [`EngineeringFrame`]; enqueues [`EngineeringCommandQueue`] only.

use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::gui::DeprecatedInteraction;
use crate::gui::hud::panel_drag::HudPanelDrag;
use crate::gui::style::{UiPalette, UiSpacing};
use crate::research::{
    EngineeringAspect, EngineeringCmd, EngineeringCommandQueue, EngineeringFrame,
    EngineeringStream, EngineeringUiFilter, EngineeringWindowRequest, ProductionDoctrine,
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

#[derive(Component)]
pub struct EngineeringFlowNudge {
    pub stream: EngineeringStream,
    pub aspect: EngineeringAspect,
    pub delta: f32,
}

pub struct EngineeringConsolePlugin;

impl Plugin for EngineeringConsolePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                open_engineering_console_system,
                engineering_close_click_system,
                engineering_doctrine_click_system,
                engineering_flow_nudge_system,
                sync_engineering_console_body_system,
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
                height: Val::Px(420.0),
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
                    EngineeringCloseButton,
                    DeprecatedInteraction::default(),
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(look.bevy_button_idle()),
                ))
                .with_children(|b| {
                    b.spawn((
                        Text::new("Close"),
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
                for (label, doctrine) in [
                    ("Mass", ProductionDoctrine::Mass),
                    ("Iterate", ProductionDoctrine::Iterate),
                    ("Prototype", ProductionDoctrine::Prototype),
                ] {
                    row.spawn((
                        Button,
                        EngineeringDoctrineButton { doctrine },
                        DeprecatedInteraction::default(),
                        Node {
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
                            ..default()
                        },
                        BackgroundColor(look.bevy_button_idle()),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new(label),
                            TextFont::from_font_size(11.0),
                            TextColor(look.bevy_primary_text()),
                        ));
                    });
                }
                for (label, aspect, delta) in [
                    ("+Qual", EngineeringAspect::Quality, 0.2),
                    ("+Spare", EngineeringAspect::Spares, 0.2),
                    ("+Std", EngineeringAspect::Standardization, 0.2),
                ] {
                    row.spawn((
                        Button,
                        EngineeringFlowNudge {
                            stream: EngineeringStream::Military,
                            aspect,
                            delta,
                        },
                        DeprecatedInteraction::default(),
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                            ..default()
                        },
                        BackgroundColor(look.bevy_button_idle()),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new(label),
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

fn engineering_doctrine_click_system(
    q: Query<(&DeprecatedInteraction, &EngineeringDoctrineButton), Changed<DeprecatedInteraction>>,
    frame: Res<EngineeringFrame>,
    mut queue: ResMut<EngineeringCommandQueue>,
) {
    for (interaction, btn) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let Some(row) = frame.designs.first() else {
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

fn engineering_flow_nudge_system(
    q: Query<(&DeprecatedInteraction, &EngineeringFlowNudge), Changed<DeprecatedInteraction>>,
    frame: Res<EngineeringFrame>,
    mut queue: ResMut<EngineeringCommandQueue>,
) {
    for (interaction, nudge) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let mut weights = std::collections::BTreeMap::new();
        for a in EngineeringAspect::ALL {
            let base = frame
                .streams
                .iter()
                .find(|s| s.stream == nudge.stream)
                .and_then(|s| s.flow.get(&a).copied())
                .unwrap_or(0.2);
            let v = if a == nudge.aspect {
                base + nudge.delta
            } else {
                base
            };
            weights.insert(a, v.max(0.01));
        }
        queue.push(EngineeringCmd::SetFlow {
            faction_slot: frame.faction_slot,
            stream: nudge.stream,
            weights,
        });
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
    for d in frame.designs.iter().take(6) {
        lines.push(format!(
            "{} · {} · n={} q={:.2} spare={:.2} fail={:.2} thru×{:.2}",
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
