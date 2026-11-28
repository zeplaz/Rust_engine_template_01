//! Map targeting mode: pins, area drag, range rings for overlay.

use bevy::prelude::*;

use crate::combat::fire_mission::{
    DeployState, FireCapable, FireControlUiState, RowStatus, StrikePackageBook, StrikePackageIntent,
    StrikePackageIntentQueue,
};
use crate::construction::cursor_world_on_map;
use crate::gui::hud::simulation_pointer_gate::SimulationMapPointerGate;
use crate::gui::in_game_hud::SimulationMapViewport;
use crate::gui::input_bindings::InputBindings;
use crate::gui::tactical::map_camera::MapCameraDesiredRes;
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::render::view_runtime::ViewProjectionAuthority;
use crate::terrain::generation::WorldGenParams;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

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
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            );
    }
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
