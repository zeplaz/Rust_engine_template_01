//! Split-pane Fire Control drawer (registry + domain grid + asset strip).

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::combat::fire_mission::{
    DistributionMode, DomainParams, FireControlSnapshot, FireControlSnapshotRes, FireControlUiState,
    FireDomain, PackageStatus, RowStatus, StrikePackageIntent, StrikePackageIntentQueue,
};
use crate::gui::hud::panel_drag::HudPanelDrag;
use crate::gui::input_bindings::InputBindings;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::DeprecatedInteraction;
use bevy::ui::FocusPolicy;

#[derive(Component)]
struct FireControlRoot;

#[derive(Component)]
struct FireControlBody;

#[derive(Component, Clone, Debug)]
enum FireAction {
    ClosePanel,
    NewPackage(FireDomain),
    Select(String),
    FilterDomain(Option<FireDomain>),
    ToggleTargeting,
    SetDistribution(String, DistributionMode),
    Stage(String),
    Execute(String),
    Pause(String),
    Resume(String),
    Abort(String),
    ClonePkg(String),
    ToggleAsset {
        package_id: String,
        asset: u64,
        assigned: bool,
    },
    DeleteTarget(String, String),
    OverrideWeather { package_id: String, enabled: bool },
    SetVolley { package_id: String, target_id: String, volley: u32 },
    SetContinuous { package_id: String, target_id: String, continuous: bool },
}

#[derive(Resource, Debug, Default)]
struct FireControlRebuildStamp(u64);

pub struct FireControlPanelPlugin;

impl Plugin for FireControlPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FireControlRebuildStamp>()
            .add_systems(
                Update,
                (
                    toggle_panel_hotkey,
                    apply_fire_actions,
                    rebuild_fire_control_panel,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            );
    }
}

fn toggle_panel_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut ui: ResMut<FireControlUiState>,
) {
    if keys.just_pressed(bindings.toggle_fire_control_panel) {
        ui.panel_open = !ui.panel_open;
    }
}

fn apply_fire_actions(
    mut interactions: Query<(&DeprecatedInteraction, &FireAction), Changed<DeprecatedInteraction>>,
    mut intents: ResMut<StrikePackageIntentQueue>,
    mut ui: ResMut<FireControlUiState>,
) {
    for (interaction, action) in interactions.iter_mut() {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        match action {
            FireAction::ClosePanel => {
                ui.panel_open = false;
                ui.targeting_mode = false;
            }
            FireAction::NewPackage(d) => {
                intents.push(StrikePackageIntent::Create {
                    name: format!("{} Package", d.label()),
                    domain: *d,
                });
                ui.panel_open = true;
            }
            FireAction::Select(id) => {
                intents.push(StrikePackageIntent::Select {
                    package_id: Some(id.clone()),
                });
            }
            FireAction::FilterDomain(f) => ui.domain_filter = *f,
            FireAction::ToggleTargeting => ui.targeting_mode = !ui.targeting_mode,
            FireAction::SetDistribution(id, mode) => {
                intents.push(StrikePackageIntent::SetDistribution {
                    package_id: id.clone(),
                    mode: *mode,
                });
            }
            FireAction::Stage(id) => {
                intents.push(StrikePackageIntent::Stage {
                    package_id: id.clone(),
                });
            }
            FireAction::Execute(id) => {
                intents.push(StrikePackageIntent::Execute {
                    package_id: id.clone(),
                });
            }
            FireAction::Pause(id) => {
                intents.push(StrikePackageIntent::Pause {
                    package_id: id.clone(),
                });
            }
            FireAction::Resume(id) => {
                intents.push(StrikePackageIntent::Resume {
                    package_id: id.clone(),
                });
            }
            FireAction::Abort(id) => {
                intents.push(StrikePackageIntent::Abort {
                    package_id: id.clone(),
                });
            }
            FireAction::ClonePkg(id) => {
                intents.push(StrikePackageIntent::CloneCompleted {
                    package_id: id.clone(),
                });
            }
            FireAction::ToggleAsset {
                package_id,
                asset,
                assigned,
            } => {
                intents.push(StrikePackageIntent::AssignAsset {
                    package_id: package_id.clone(),
                    asset: *asset,
                    assigned: *assigned,
                });
            }
            FireAction::DeleteTarget(pid, tid) => {
                intents.push(StrikePackageIntent::RemoveTarget {
                    package_id: pid.clone(),
                    target_id: tid.clone(),
                });
            }
            FireAction::OverrideWeather {
                package_id,
                enabled,
            } => {
                intents.push(StrikePackageIntent::OverrideWeatherHold {
                    package_id: package_id.clone(),
                    enabled: *enabled,
                });
            }
            FireAction::SetVolley {
                package_id,
                target_id,
                volley,
            } => {
                intents.push(StrikePackageIntent::UpdateTarget {
                    package_id: package_id.clone(),
                    target_id: target_id.clone(),
                    volley_size: Some(*volley),
                    continuous: None,
                    area_radius: None,
                });
            }
            FireAction::SetContinuous {
                package_id,
                target_id,
                continuous,
            } => {
                intents.push(StrikePackageIntent::UpdateTarget {
                    package_id: package_id.clone(),
                    target_id: target_id.clone(),
                    volley_size: None,
                    continuous: Some(*continuous),
                    area_radius: None,
                });
            }
        }
    }
}

fn rebuild_fire_control_panel(
    mut commands: Commands,
    ui: Res<FireControlUiState>,
    snap: Res<FireControlSnapshotRes>,
    mono: Option<Res<CmdUiMonoFont>>,
    palette: Res<UiPalette>,
    mut stamp: ResMut<FireControlRebuildStamp>,
    roots: Query<Entity, With<FireControlRoot>>,
) {
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ui.panel_open.hash(&mut h);
        ui.targeting_mode.hash(&mut h);
        snap.0.packages.len().hash(&mut h);
        snap.0.selected_id.hash(&mut h);
        for p in &snap.0.packages {
            p.status.hash(&mut h);
            p.targets.len().hash(&mut h);
            p.assigned_assets.len().hash(&mut h);
            p.weather_hold.hash(&mut h);
            p.weather_override.hash(&mut h);
        }
        snap.0.assets.len().hash(&mut h);
        h.finish()
    };
    if hash == stamp.0 && !roots.is_empty() {
        return;
    }
    stamp.0 = hash;

    for e in roots.iter() {
        commands.entity(e).despawn();
    }
    if !ui.panel_open {
        return;
    }

    let font = mono.map(|m| m.0.clone());
    let look = palette.clone();

    commands
        .spawn((
            FireControlRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(88.0),
                width: Val::Percent(72.0),
                height: Val::Percent(48.0),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(look.bevy_hud_panel_fill()),
            BorderColor::all(look.bevy_border_subtle()),
            FocusPolicy::Block,
            HudPanelDrag::default(),
            ZIndex(960),
        ))
        .with_children(|root| {
            build_top_bar(root, &look, font.as_ref(), &ui, &snap.0);
            root.spawn((
                FireControlBody,
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Row,
                    ..default()
                },
            ))
            .with_children(|body| {
                build_registry(body, &look, font.as_ref(), &ui, &snap.0);
                build_editor(body, &look, font.as_ref(), &snap.0);
            });
        });
}

fn build_top_bar(
    root: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    ui: &FireControlUiState,
    snap: &FireControlSnapshot,
) {
    root.spawn(Node {
        width: Val::Percent(100.0),
        height: Val::Px(44.0),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
        ..default()
    })
    .with_children(|bar| {
        label(bar, font, "FIRE CONTROL", look.bevy_accent_terminal());
        chip(bar, look, font, "+ New ARTY", FireAction::NewPackage(FireDomain::Artillery));
        chip(bar, look, font, "+ MSLE", FireAction::NewPackage(FireDomain::Missile));
        chip(bar, look, font, "+ DRONE", FireAction::NewPackage(FireDomain::Drone));
        chip(bar, look, font, "+ AIR", FireAction::NewPackage(FireDomain::Air));
        let tgt = if ui.targeting_mode {
            "Targeting ON"
        } else {
            "Targeting OFF"
        };
        chip(bar, look, font, tgt, FireAction::ToggleTargeting);
        let c = &snap.counts;
        label(
            bar,
            font,
            &format!(
                "D{} P{} Q{} A{} ||{} C{} X{}",
                c.draft, c.pending, c.queued, c.active, c.paused, c.completed, c.aborted
            ),
            look.bevy_text_muted(),
        );
        chip(bar, look, font, "Close", FireAction::ClosePanel);
    });
}

fn build_registry(
    body: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    ui: &FireControlUiState,
    snap: &FireControlSnapshot,
) {
    body.spawn(Node {
        width: Val::Px(280.0),
        height: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(4.0),
        padding: UiRect::all(Val::Px(8.0)),
        border: UiRect::right(Val::Px(1.0)),
        ..default()
    })
    .with_children(|col| {
        col.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|pills| {
            chip(pills, look, font, "ALL", FireAction::FilterDomain(None));
            chip(
                pills,
                look,
                font,
                "ARTY",
                FireAction::FilterDomain(Some(FireDomain::Artillery)),
            );
            chip(
                pills,
                look,
                font,
                "MSLE",
                FireAction::FilterDomain(Some(FireDomain::Missile)),
            );
            chip(
                pills,
                look,
                font,
                "DRONE",
                FireAction::FilterDomain(Some(FireDomain::Drone)),
            );
            chip(
                pills,
                look,
                font,
                "AIR",
                FireAction::FilterDomain(Some(FireDomain::Air)),
            );
        });
        for p in &snap.packages {
            if let Some(f) = ui.domain_filter {
                if p.domain_type != f {
                    continue;
                }
            }
            let selected = snap.selected_id.as_deref() == Some(p.package_id.as_str());
            let done = p
                .targets
                .iter()
                .filter(|t| matches!(t.row_status, RowStatus::Done))
                .count();
            let title = format!(
                "{} [{}] {}/{}",
                p.name,
                p.status.label(),
                done,
                p.targets.len()
            );
            let action = FireAction::Select(p.package_id.clone());
            if selected {
                selected_chip(col, look, font, &title, action);
            } else {
                chip(col, look, font, &title, action);
            }
        }
    });
}

fn build_editor(
    body: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    snap: &FireControlSnapshot,
) {
    let Some(pid) = snap.selected_id.clone() else {
        label(
            body,
            font,
            "Select or create a package",
            look.bevy_text_muted(),
        );
        return;
    };
    let Some(pkg) = snap.packages.iter().find(|p| p.package_id == pid) else {
        return;
    };

    body.spawn(Node {
        flex_grow: 1.0,
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(8.0)),
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|ed| {
        ed.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|hdr| {
            label(
                hdr,
                font,
                &format!("{} · {}", pkg.name, pkg.domain_type.label()),
                look.bevy_primary_text(),
            );
            chip(
                hdr,
                look,
                font,
                "Focus",
                FireAction::SetDistribution(pid.clone(), DistributionMode::Focus),
            );
            chip(
                hdr,
                look,
                font,
                "Distribute",
                FireAction::SetDistribution(pid.clone(), DistributionMode::Distribute),
            );
            match pkg.status {
                PackageStatus::Draft => {
                    chip(hdr, look, font, "Stage", FireAction::Stage(pid.clone()));
                    chip(hdr, look, font, "Execute", FireAction::Execute(pid.clone()));
                }
                PackageStatus::Pending | PackageStatus::Queued => {
                    chip(hdr, look, font, "Execute", FireAction::Execute(pid.clone()));
                }
                PackageStatus::Active => {
                    chip(hdr, look, font, "Pause", FireAction::Pause(pid.clone()));
                    chip(hdr, look, font, "Abort", FireAction::Abort(pid.clone()));
                }
                PackageStatus::Paused => {
                    chip(hdr, look, font, "Resume", FireAction::Resume(pid.clone()));
                    chip(hdr, look, font, "Abort", FireAction::Abort(pid.clone()));
                }
                PackageStatus::Completed | PackageStatus::Aborted => {
                    chip(hdr, look, font, "Clone", FireAction::ClonePkg(pid.clone()));
                }
            }
            if pkg.weather_hold {
                let wx_txt = if pkg.weather_override {
                    format!("WX OVERRIDE ({:.0}%)", pkg.weather_severity * 100.0)
                } else {
                    format!("WEATHER HOLD ({:.0}%)", pkg.weather_severity * 100.0)
                };
                label(hdr, font, &wx_txt, look.bevy_accent_action());
                let cost = crate::combat::fire_mission::WeatherConsequence::from_severity(
                    pkg.domain_type,
                    pkg.weather_severity,
                );
                label(
                    hdr,
                    font,
                    &format!(
                        "cost CEP×{:.2} abort {:.0}% attn {:.0}%",
                        cost.cep_mul,
                        cost.abort_risk * 100.0,
                        cost.drone_attention * 100.0
                    ),
                    look.bevy_text_muted(),
                );
                chip(
                    hdr,
                    look,
                    font,
                    if pkg.weather_override {
                        "Clear override"
                    } else {
                        "Override wx"
                    },
                    FireAction::OverrideWeather {
                        package_id: pid.clone(),
                        enabled: !pkg.weather_override,
                    },
                );
            }
        });

        ed.spawn(Node {
            height: Val::Px(88.0),
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            overflow: Overflow::scroll_x(),
            ..default()
        })
        .with_children(|strip| {
            for a in &snap.assets {
                let mark = if a.assigned { "[x]" } else { "[ ]" };
                let dist = a
                    .dist_to_selected_m
                    .map(|d| format!("{:.0}m", d))
                    .unwrap_or_else(|| "-".into());
                let line = format!(
                    "{} {} {} {}\nammo:{} q:{}",
                    mark, a.callsign, dist, a.ready_label, a.ammo_remaining, a.queue_len
                );
                chip(
                    strip,
                    look,
                    font,
                    &line,
                    FireAction::ToggleAsset {
                        package_id: pid.clone(),
                        asset: a.entity_bits,
                        assigned: !a.assigned,
                    },
                );
            }
            if snap.assets.is_empty() {
                label(
                    strip,
                    font,
                    "No FireCapable assets for domain",
                    look.bevy_text_muted(),
                );
            }
        });

        ed.spawn(Node {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            overflow: Overflow::scroll_y(),
            ..default()
        })
        .with_children(|grid| {
            label(
                grid,
                font,
                &header_for_domain(pkg.domain_type),
                look.bevy_text_muted(),
            );
            for t in &pkg.targets {
                let lock = if t.row_status.is_locked() { "L" } else { "" };
                let cfg = domain_cell(pkg.domain_type, &t.domain_params);
                let line = format!(
                    "#{:02} {} ({:.0},{:.0}) x{} {} {} [{:?}]{}",
                    t.priority_index,
                    t.target_id,
                    t.position[0],
                    t.position[1],
                    t.volley_size,
                    if t.continuous { "CONT" } else { "ONCE" },
                    cfg,
                    t.row_status,
                    lock
                );
                grid.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(6.0),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|row| {
                    label(row, font, &line, look.bevy_primary_text());
                    if !t.row_status.is_locked() {
                        chip(
                            row,
                            look,
                            font,
                            "x-",
                            FireAction::SetVolley {
                                package_id: pid.clone(),
                                target_id: t.target_id.clone(),
                                volley: t.volley_size.saturating_sub(1).max(1),
                            },
                        );
                        chip(
                            row,
                            look,
                            font,
                            "x+",
                            FireAction::SetVolley {
                                package_id: pid.clone(),
                                target_id: t.target_id.clone(),
                                volley: t.volley_size.saturating_add(1).min(32),
                            },
                        );
                        chip(
                            row,
                            look,
                            font,
                            if t.continuous { "ONCE" } else { "CONT" },
                            FireAction::SetContinuous {
                                package_id: pid.clone(),
                                target_id: t.target_id.clone(),
                                continuous: !t.continuous,
                            },
                        );
                        chip(
                            row,
                            look,
                            font,
                            "X",
                            FireAction::DeleteTarget(pid.clone(), t.target_id.clone()),
                        );
                    }
                });
            }
        });
    });
}

fn header_for_domain(d: FireDomain) -> String {
    match d {
        FireDomain::Artillery => "Order | Target | Rounds | Mode | Shell/MRSI | Radius | Status".into(),
        FireDomain::Missile => "Order | Target | Salvo | Mode | Arc/TOT | Offset | Status".into(),
        FireDomain::Drone => "Order | Zone | UAVs | Loiter/OW | Filter | Alt | Status".into(),
        FireDomain::Air => "Order | WP/IP | Size | Pass/CAP | Role | TOT | Status".into(),
    }
}

fn domain_cell(d: FireDomain, p: &DomainParams) -> String {
    match (d, p) {
        (
            FireDomain::Artillery,
            DomainParams::Artillery {
                shell,
                mrsi,
                radius_m,
                ..
            },
        ) => format!("{shell} mrsi:{mrsi} r:{radius_m:.0}"),
        (
            FireDomain::Missile,
            DomainParams::Missile {
                trajectory,
                tot_offset_sec,
                ..
            },
        ) => format!("{trajectory} tot:{tot_offset_sec:.0}s"),
        (
            FireDomain::Drone,
            DomainParams::Drone {
                filter,
                one_way,
                altitude,
                ..
            },
        ) => format!("{filter} ow:{one_way} {altitude}"),
        (
            FireDomain::Air,
            DomainParams::Air {
                role,
                tot_clock_sec,
                flight_size,
            },
        ) => format!("{role} n:{flight_size} tot:{tot_clock_sec:.0}"),
        _ => "-".into(),
    }
}

fn label(parent: &mut ChildSpawnerCommands<'_>, font: Option<&Handle<Font>>, text: &str, color: Color) {
    let mut tf = TextFont::from_font_size(12.0);
    if let Some(f) = font {
        tf = tf.with_font(f.clone());
    }
    parent.spawn((Text::new(text), tf, TextColor(color)));
}

fn chip(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    text: &str,
    action: FireAction,
) {
    parent
        .spawn((
            Button,
            action,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(look.bevy_button_idle()),
            BorderColor::all(look.bevy_border_subtle()),
        ))
        .with_children(|b| {
            label(b, font, text, look.bevy_primary_text());
        });
}

fn selected_chip(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    text: &str,
    action: FireAction,
) {
    parent
        .spawn((
            Button,
            action,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(look.bevy_accent_terminal().with_alpha(0.35)),
            BorderColor::all(look.bevy_accent_terminal()),
        ))
        .with_children(|b| {
            label(b, font, text, look.bevy_primary_text());
        });
}
