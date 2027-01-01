//! Panel of the lamp tool. It is there while the tool is out, and can be dragged.

use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use super::plan::{LampMode, Sides};
use super::{LampPreview, LampToolState, GAP_M};
use crate::construction::{ActiveBuildTool, BuildTool, ToolContext};
use crate::gui::hud::build_rail::build_rail_slot_anchor_xy;
use crate::gui::hud::panel_drag::HudPanelDrag;
use crate::gui::style::widgets::{
    panel_bundle, set_text_if_changed, spawn_button, spawn_header, spawn_note, spawn_stepper, ui_button_fired, ui_slider_drag,
    UiButton, UiButtonVariant, UiKit, UiSlider, UiTooltip, GAP,
};
use crate::gui::style::CmdUiMonoFont;
use crate::gui::{DeprecatedInteraction, UiPalette};

const PANEL_W_PX: f32 = 300.0;

#[derive(Component)]
pub(crate) struct LampPanelRoot;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) enum LampControl {
    Close,
    Mode(LampMode),
    Sides(Sides),
    Gap(f32),
}

/// What only a new lamp needs: sides and gap.
#[derive(Component)]
pub(crate) struct LampAddSection;

#[derive(Component)]
pub(crate) struct LampGapSlider;

#[derive(Component)]
pub(crate) struct LampGapText;

#[derive(Component)]
pub(crate) struct LampLineText;

fn gap_of(fraction: f32) -> f32 {
    let (low, step, high) = GAP_M;
    ((low + (high - low) * fraction) / step).round() * step
}

fn gap_words(gap_m: f32) -> String {
    format!("{gap_m:.0} m")
}

/// Buttons and the gap slider.
pub(crate) fn lamp_panel_buttons_system(
    controls: Query<(&DeprecatedInteraction, &UiButton, &LampControl), Changed<DeprecatedInteraction>>,
    sliders: Query<(&DeprecatedInteraction, &RelativeCursorPosition), With<LampGapSlider>>,
    mut state: ResMut<LampToolState>,
    mut tool: ResMut<ActiveBuildTool>,
) {
    for (_, _, control) in controls.iter().filter(|(i, b, _)| ui_button_fired(i, b)) {
        match *control {
            LampControl::Close => tool.tool = BuildTool::None,
            LampControl::Mode(mode) => state.mode = mode,
            LampControl::Sides(sides) => state.sides = sides,
            LampControl::Gap(by) => state.gap_m = (state.gap_m + by).clamp(GAP_M.0, GAP_M.2),
        }
    }
    if let Some(gap_m) = sliders.iter().find_map(|(i, at)| ui_slider_drag(i, at)).map(gap_of) {
        if state.gap_m != gap_m {
            state.gap_m = gap_m;
        }
    }
}

fn corner(moved_px: Vec2) -> Vec2 {
    build_rail_slot_anchor_xy(ToolContext::Roads, true) + moved_px
}

/// Spawns the panel with the tool and takes it away with it.
pub(crate) fn sync_lamp_panel_system(
    mut commands: Commands,
    tool: Res<ActiveBuildTool>,
    state: Res<LampToolState>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    roots: Query<Entity, With<LampPanelRoot>>,
) {
    if tool.tool != BuildTool::Lamps {
        roots.iter().for_each(|root| commands.entity(root).despawn());
        return;
    }
    let (Some(palette), Some(mono)) = style else { return };
    if !roots.is_empty() {
        return;
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    let at = corner(state.moved_px);
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(at.x),
        top: Val::Px(at.y),
        width: Val::Px(PANEL_W_PX),
        ..default()
    };
    let drag = HudPanelDrag { offset: state.moved_px, ..HudPanelDrag::card() };
    commands
        .spawn((LampPanelRoot, panel_bundle(&palette, node), drag, ZIndex(950), Name::new("lamp_panel")))
        .with_children(|root| fill(root, &kit, state.gap_m));
}

fn choices(root: &mut ChildSpawnerCommands<'_>, kit: &UiKit, all: [(&str, LampControl, &str); 3]) {
    root.spawn(Node { width: Val::Percent(100.0), column_gap: Val::Px(GAP), ..default() }).with_children(|row| {
        for (label, control, tip) in all {
            spawn_button(row, kit, label, UiButton::new(UiButtonVariant::Normal), control).insert(UiTooltip(tip.into()));
        }
    });
}

fn fill(root: &mut ChildSpawnerCommands<'_>, kit: &UiKit, gap_m: f32) {
    spawn_header(root, kit, "Street lamps", (), Some(LampControl::Close));
    choices(
        root,
        kit,
        [
            ("Add", LampControl::Mode(LampMode::Add), "Put up one lamp or a row"),
            ("Remove", LampControl::Mode(LampMode::Remove), "Take lamps away. The place stays empty"),
            ("Move", LampControl::Mode(LampMode::Move), "Move one lamp, or change its side"),
        ],
    );
    let column = Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() };
    root.spawn((LampAddSection, column)).with_children(|add| {
        choices(
            add,
            kit,
            [
                ("One side", LampControl::Sides(Sides::One), "The side you start on"),
                ("Both", LampControl::Sides(Sides::Both), "A lamp on each side"),
                ("In turn", LampControl::Sides(Sides::InTurn), "Left, right, left"),
            ],
        );
        let step = GAP_M.1;
        let (less, more) = (LampControl::Gap(-step), LampControl::Gap(step));
        spawn_stepper(add, kit, "Gap in a row", less, more, LampGapText, &gap_words(gap_m), LampGapSlider, 0.0);
    });
    spawn_note(root, kit, "", false, LampLineText);
    spawn_note(root, kit, "Green comes, red goes. Ctrl+Z undoes, Esc puts the tool away.", true, ());
}

/// Keeps the open panel in step, in place: a slider made anew would end the player's drag.
pub(crate) fn refresh_lamp_panel_system(
    state: Res<LampToolState>,
    preview: Res<LampPreview>,
    mut lines: Query<&mut Text, With<LampLineText>>,
    mut gaps: Query<&mut Text, (With<LampGapText>, Without<LampLineText>)>,
    mut buttons: Query<(&LampControl, &mut UiButton)>,
    mut sliders: Query<&mut UiSlider, With<LampGapSlider>>,
    mut sections: Query<&mut Node, With<LampAddSection>>,
) {
    for mut text in &mut lines {
        set_text_if_changed(&mut text, &preview.line);
    }
    for mut text in &mut gaps {
        set_text_if_changed(&mut text, gap_words(state.gap_m));
    }
    for (control, mut button) in &mut buttons {
        let on = match *control {
            LampControl::Mode(mode) => mode == state.mode,
            LampControl::Sides(sides) => sides == state.sides,
            LampControl::Close | LampControl::Gap(_) => false,
        };
        if button.selected != on {
            button.selected = on;
        }
    }
    let fraction = (state.gap_m - GAP_M.0) / (GAP_M.2 - GAP_M.0);
    for mut slider in &mut sliders {
        if slider.fraction != fraction {
            slider.fraction = fraction;
        }
    }
    let display = if state.mode == LampMode::Add { Display::Flex } else { Display::None };
    for mut node in &mut sections {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Keeps the panel where the player drags it, also for the next time.
pub(crate) fn place_lamp_panel_system(
    mut state: ResMut<LampToolState>,
    mut roots: Query<(&mut Node, &HudPanelDrag), (With<LampPanelRoot>, Changed<HudPanelDrag>)>,
) {
    for (mut node, drag) in &mut roots {
        let at = corner(drag.offset);
        (node.left, node.top) = (Val::Px(at.x), Val::Px(at.y));
        if state.moved_px != drag.offset {
            state.moved_px = drag.offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gap_slider_runs_from_narrow_to_wide_in_steps() {
        assert_eq!([0.0, 0.5, 1.0].map(gap_of), [10.0, 45.0, 80.0]);
        assert_eq!(gap_of(0.03), 10.0);
    }
}
