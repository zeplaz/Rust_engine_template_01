//! Player UI scale: `Ctrl` + `+` / `-` and Options text size write the same
//! [`HudUiScaleRequest`]. [`HudDensityProfile`] stays the one stored value.

use bevy::prelude::*;
use bevy::ui::UiScale;

use crate::gui::style::{HudDensityProfile, UI_GLOBAL_SCALE_STEP};

/// One change to the HUD scale. Keyboard and Options both send this.
#[derive(Message, Clone, Copy, Debug)]
pub enum HudUiScaleRequest {
    Step(f32),
    Set(f32),
}

pub struct HudUiScalePlugin;

impl Plugin for HudUiScalePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<HudUiScaleRequest>().add_systems(
            Update,
            (
                hud_ui_scale_keyboard,
                apply_hud_ui_scale_requests,
                apply_hud_ui_scale,
            )
                .chain(),
        );
    }
}

fn hud_ui_scale_keyboard(keys: Res<ButtonInput<KeyCode>>, mut requests: MessageWriter<HudUiScaleRequest>) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if !ctrl {
        return;
    }
    if keys.just_pressed(KeyCode::Equal) || keys.just_pressed(KeyCode::NumpadAdd) {
        requests.write(HudUiScaleRequest::Step(UI_GLOBAL_SCALE_STEP));
    }
    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::NumpadSubtract) {
        requests.write(HudUiScaleRequest::Step(-UI_GLOBAL_SCALE_STEP));
    }
}

/// Sole writer of [`HudDensityProfile::global_scale`] after startup.
fn apply_hud_ui_scale_requests(
    mut requests: MessageReader<HudUiScaleRequest>,
    mut density: ResMut<HudDensityProfile>,
) {
    for request in requests.read() {
        match *request {
            HudUiScaleRequest::Step(delta) => density.adjust_global_scale(delta),
            HudUiScaleRequest::Set(scale) => density.set_global_scale(scale),
        }
    }
}

fn apply_hud_ui_scale(density: Res<HudDensityProfile>, mut ui_scale: ResMut<UiScale>) {
    let next = density.clamped_global_scale();
    if (ui_scale.0 - next).abs() > f32::EPSILON {
        ui_scale.0 = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::style::UI_TEXT_SIZE_PRESETS;

    fn scale_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<HudDensityProfile>()
            .insert_resource(UiScale(0.86))
            .add_plugins(HudUiScalePlugin);
        app
    }

    #[test]
    fn options_set_and_the_scale_key_leave_the_same_value() {
        let mut keyed = scale_app();
        keyed.world_mut().write_message(HudUiScaleRequest::Set(1.0));
        keyed.update();
        keyed.world_mut().write_message(HudUiScaleRequest::Step(UI_GLOBAL_SCALE_STEP));
        keyed.update();
        let from_key = keyed.world().resource::<HudDensityProfile>().clamped_global_scale();

        let mut option = scale_app();
        option
            .world_mut()
            .write_message(HudUiScaleRequest::Set(UI_TEXT_SIZE_PRESETS[0] + UI_GLOBAL_SCALE_STEP));
        option.update();
        let from_option = option.world().resource::<HudDensityProfile>().clamped_global_scale();

        assert!((from_key - from_option).abs() < 1e-5);
        assert!((from_key - 1.05).abs() < 1e-5);
        assert!((option.world().resource::<UiScale>().0 - from_option).abs() < 1e-5);
    }
}
