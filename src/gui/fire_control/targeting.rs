//! Map targeting mode: pins, area drag, range rings for overlay.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::combat::fire_mission::{
    DeployState, FireCapable, FireControlSnapshotRes, FireControlUiState, RowStatus,
    StrikePackageBook, StrikePackageIntent, StrikePackageIntentQueue,
};
use crate::construction::cursor_world_on_map;
use crate::gui::hud::simulation_pointer_gate::SimulationMapPointerGate;
use crate::gui::in_game_hud::SimulationMapViewport;
use crate::gui::input_bindings::InputBindings;
use crate::gui::style::{CmdUiMonoFont, JewelKind, JewelLamp, JewelLabel, UiPalette};
use crate::gui::tactical::map_camera::MapCameraDesiredRes;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::terrain::generation::WorldGenParams;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Component)]
struct TargetingMapPill;

#[derive(Resource, Debug, Default, Clone)]
pub struct FireControlMapChrome {
    pub pins: Vec<FirePin>,
    pub spline: Vec<Vec2>,
    pub range_rings: Vec<RangeRing>,
    pub area_preview: Option<(Vec2, f32)>,
}

#[derive(Clone, Debug)]
pub struct FirePin {
    pub label: String,
    pub pos_xz_m: Vec2,
    pub status_hex: String,
}

#[derive(Clone, Debug)]
pub struct RangeRing {
    pub center_xz_m: Vec2,
    pub radius_m: f32,
    pub dashed_move: bool,
}

#[derive(Resource, Debug, Default)]
pub struct FireTargetDrag {
    pub start_xz: Option<Vec2>,
    pub current_xz: Option<Vec2>,
}

pub struct FireControlTargetingPlugin;

impl Plugin for FireControlTargetingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FireControlMapChrome>()
            .init_resource::<FireTargetDrag>()
            .add_systems(
                Update,
                (
                    toggle_targeting_mode_system,
                    fire_control_map_click_system,
                    publish_fire_control_map_chrome_system,
                    sync_targeting_map_pill,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            );
    }
}

fn sync_targeting_map_pill(
    mut commands: Commands,
    ui: Res<FireControlUiState>,
    snap: Res<FireControlSnapshotRes>,
    chrome: Res<FireControlMapChrome>,
    palette: Res<UiPalette>,
    mono: Option<Res<CmdUiMonoFont>>,
    pills: Query<Entity, With<TargetingMapPill>>,
) {
    for e in pills.iter() {
        commands.entity(e).despawn();
    }
    if !ui.targeting_mode {
        return;
    }
    let pkg = snap
        .0
        .selected_id
        .as_deref()
        .or_else(|| snap.0.packages.first().map(|p| p.package_id.as_str()))
        .unwrap_or("—");
    let short = if pkg.len() > 10 {
        format!("{}…", &pkg[..8])
    } else {
        pkg.to_string()
    };
    // Read published map chrome (pins / spline / rings) into the targeting pill.
    let pin_bit = chrome.pins.first().map(|p| {
        format!(
            "{}@({:.0},{:.0}){}",
            p.label,
            p.pos_xz_m.x,
            p.pos_xz_m.y,
            if p.status_hex.is_empty() {
                String::new()
            } else {
                format!(" {}", p.status_hex)
            }
        )
    });
    let ring_bit = chrome.range_rings.first().map(|r| {
        format!(
            "R{:.0}@({:.0},{:.0}){}",
            r.radius_m,
            r.center_xz_m.x,
            r.center_xz_m.y,
            if r.dashed_move { "…" } else { "" }
        )
    });
    let spline_n = chrome.spline.len();
    let short = match (pin_bit, ring_bit, spline_n) {
        (None, None, 0) => short,
        (p, r, n) => format!(
            "{short} · {}/{} · {n}pts",
            p.unwrap_or_else(|| format!("{}p", chrome.pins.len())),
            r.unwrap_or_else(|| format!("{}r", chrome.range_rings.len())),
        ),
    };
    let look = palette.clone();
    let font = mono.map(|m| m.0.clone());
    commands
        .spawn((
            TargetingMapPill,
            JewelLamp::new(JewelKind::Terminal, true),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(56.0),
                left: Val::Percent(50.0),
                margin: UiRect::left(Val::Px(-140.0)),
                width: Val::Px(280.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(2.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::ZERO,
                ..default()
            },
            BackgroundColor(look.bevy_accent_terminal()),
            BorderColor::all(look.bevy_accent_terminal()),
            FocusPolicy::Pass,
            ZIndex(980),
            Name::new("targeting_map_pill"),
        ))
        .with_children(|b| {
            let mut tf = TextFont::from_font_size(12.0);
            if let Some(f) = font.as_ref() {
                tf = tf.with_font(f.clone());
            }
            b.spawn((
                Text::new(format!("● AIM {short} · click map · Esc")),
                tf,
                TextColor(look.bevy_fg_on_accent()),
                JewelLabel,
            ));
        });
}

fn toggle_targeting_mode_system(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut ui: ResMut<FireControlUiState>,
) {
    if keys.just_pressed(bindings.toggle_fire_targeting) {
        ui.targeting_mode = !ui.targeting_mode;
        ui.panel_open = true;
    }
}

fn fire_control_map_click_system(
    ui: Res<FireControlUiState>,
    gate: Option<Res<SimulationMapPointerGate>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    authority: Option<Res<ViewProjectionAuthority>>,
    desired: Option<Res<MapCameraDesiredRes>>,
    map_vp: Option<Res<SimulationMapViewport>>,
    params: Option<Res<WorldGenParams>>,
    book: Res<StrikePackageBook>,
    mut intents: ResMut<StrikePackageIntentQueue>,
    mut drag: ResMut<FireTargetDrag>,
    mut chrome: ResMut<FireControlMapChrome>,
) {
    if !ui.targeting_mode {
        drag.start_xz = None;
        drag.current_xz = None;
        chrome.area_preview = None;
        return;
    }
    let Some(gate) = gate else {
        return;
    };
    if gate.chrome_blocks || !gate.in_play_area {
        return;
    }
    let (Ok(window), Some(desired), Some(map_vp), Some(params)) =
        (windows.single(), desired, map_vp, params)
    else {
        return;
    };
    let Some(tile) = cursor_world_on_map(
        window,
        Some(gate.as_ref()),
        authority.as_deref(),
        &desired.0,
        map_vp.as_ref(),
        params.as_ref(),
    ) else {
        return;
    };
    let xz = Vec2::new(tile.x, tile.z) * TILE_METRES_GAMEPLAY;
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

    if buttons.just_pressed(MouseButton::Left) {
        if shift {
            drag.start_xz = Some(xz);
            drag.current_xz = Some(xz);
        } else if let Some(pid) = book.selected_package_id.clone() {
            intents.push(StrikePackageIntent::AddTarget {
                package_id: pid,
                position: [xz.x, xz.y],
                area_radius: 0.0,
            });
        }
    }
    if shift && buttons.pressed(MouseButton::Left) {
        if let Some(start) = drag.start_xz {
            drag.current_xz = Some(xz);
            chrome.area_preview = Some((start, start.distance(xz).max(10.0)));
        }
    }
    if buttons.just_released(MouseButton::Left) && shift {
        if let (Some(start), Some(end)) = (drag.start_xz, drag.current_xz) {
            let r = start.distance(end).max(10.0);
            if let Some(pid) = book.selected_package_id.clone() {
                intents.push(StrikePackageIntent::AddTarget {
                    package_id: pid,
                    position: [start.x, start.y],
                    area_radius: r,
                });
            }
        }
        drag.start_xz = None;
        drag.current_xz = None;
        chrome.area_preview = None;
    }
}

fn publish_fire_control_map_chrome_system(
    book: Res<StrikePackageBook>,
    platforms: Query<(Entity, &Transform, &FireCapable)>,
    mut chrome: ResMut<FireControlMapChrome>,
) {
    let mut pins = Vec::new();
    let mut spline = Vec::new();
    let mut rings = Vec::new();

    if let Some(pkg) = book
        .selected_package_id
        .as_ref()
        .and_then(|id| book.get(id))
    {
        for t in &pkg.targets {
            let pos = t.pos_vec2();
            let status_hex = if pkg.weather_hold && !pkg.weather_override {
                "#F59E0B".into() // weather hold amber
            } else if pkg.weather_override {
                "#F97316".into() // override orange
            } else {
                match t.row_status {
                    RowStatus::Waiting => "#94A3B8".into(),
                    RowStatus::Engaging => "#22C55E".into(),
                    RowStatus::Done => "#64748B".into(),
                    RowStatus::OutOfRange => "#EF4444".into(),
                }
            };
            pins.push(FirePin {
                label: t.target_id.clone(),
                pos_xz_m: pos,
                status_hex,
            });
            spline.push(pos);
        }
        for (e, xf, fc) in platforms.iter() {
            if !pkg.assigned_assets.contains(&e.to_bits()) {
                continue;
            }
            rings.push(RangeRing {
                center_xz_m: Vec2::new(xf.translation.x, xf.translation.z),
                radius_m: fc.max_range_m,
                dashed_move: matches!(fc.deploy_state, DeployState::MovingToRange),
            });
        }
    }

    let preview = chrome.area_preview;
    *chrome = FireControlMapChrome {
        pins,
        spline,
        range_rings: rings,
        area_preview: preview,
    };
}
