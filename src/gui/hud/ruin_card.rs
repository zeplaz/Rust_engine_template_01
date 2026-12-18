//! Ruin selection + card (RUIN-1, Bevy UI): a click on a ruin's footprint selects it; the card
//! says what the building was and how much rubble is left. Its one button, **Clear**, sends
//! [`RuinClearRequest`] for the local player; after that the card shows the clearing progress.
//!
//! Pick: the shared map cursor (`FrontMapCursor`), after the site pick (a standing building on
//! the tile wins). Writes only [`HudRuinFocus`] / [`HudRuinReport`] and clear requests.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;

use crate::construction::ruin::{Ruin, RuinBook, RuinClearRequest, RuinClearing};
use crate::construction::ActiveBuildTool;
use crate::economy::logistics::orders::OwnerId;
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor, SelectedFormation};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// The selected ruin, if any.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudRuinFocus {
    pub ruin: Option<Entity>,
}

/// Card lines for [`HudRuinFocus`]; `can_clear` shows the Clear button. Empty lines = no card.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudRuinReport {
    pub lines: Vec<String>,
    pub can_clear: bool,
}

/// Idle LMB on a ruin selects it; anywhere else (or on a standing site) deselects.
pub fn map_pick_ruin_focus_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    tool: Option<Res<ActiveBuildTool>>,
    selected: Res<SelectedFormation>,
    site_focus: Res<HudLogisticsFocus>,
    book: Option<Res<RuinBook>>,
    mut focus: ResMut<HudRuinFocus>,
    gate: Option<Res<SimulationMapPointerGate>>,
) {
    if !buttons.just_released(MouseButton::Left)
        || !cursor.free
        || simulation_tool_pointer(gate.as_deref()) != SimulationToolPointer::Free
        || build_tool_blocks_front_orders(tool.as_deref())
        || !selected.0.is_empty()
    {
        return;
    }
    let picked = match (cursor.xy, site_focus.tracked_entity, book) {
        (Some(xy), None, Some(book)) => book.ruin_at(IVec2::new(xy.x.floor() as i32, xy.y.floor() as i32)),
        _ => None,
    };
    if focus.ruin != picked {
        focus.ruin = picked;
    }
}

/// Human name of what the ruin was.
fn former_label(ruin: &Ruin) -> String {
    ruin.former_catalog_id
        .as_deref()
        .map_or_else(|| format!("{:?}", ruin.former), |id| id.replace('_', " "))
}

/// Card lines for one ruin.
#[must_use]
pub fn ruin_report(ruin: &Ruin, clearing: Option<&RuinClearing>) -> HudRuinReport {
    let mut lines = vec![
        format!("Ruin of {}", former_label(ruin)),
        format!("Footprint: {} tiles, blocks movement", ruin.tiles.len()),
        format!("Rubble: {} / {} t", ruin.rubble_left, ruin.rubble_total),
    ];
    match clearing {
        None => lines.push("Clear it to haul the rubble to your nearest depot.".to_owned()),
        Some(c) if c.no_sink => lines.push("Clearing: waiting for a depot to take the rubble".to_owned()),
        Some(_) => lines.push(format!("Clearing: {:.0} % hauled", 100.0 * (1.0 - ruin.left_fraction()))),
    }
    HudRuinReport { lines, can_clear: clearing.is_none() }
}

/// Card lines for the selected ruin (empty when nothing is selected or the ruin is gone).
pub fn sync_ruin_report_system(
    mut focus: ResMut<HudRuinFocus>,
    ruins: Query<(&Ruin, Option<&RuinClearing>)>,
    mut report: ResMut<HudRuinReport>,
) {
    let next = match focus.ruin.map(|e| ruins.get(e)) {
        Some(Ok((ruin, clearing))) => ruin_report(ruin, clearing),
        Some(Err(_)) => {
            // Cleared away: drop the selection with it.
            focus.ruin = None;
            HudRuinReport::default()
        }
        None => HudRuinReport::default(),
    };
    if *report != next {
        *report = next;
    }
}

#[derive(Component)]
pub struct RuinCardRoot;

#[derive(Component)]
pub struct RuinCardText;

#[derive(Component)]
pub struct RuinCardClearButton;

/// Spawn / update / despawn the card from [`HudRuinReport`] (same look as the power line card).
pub fn sync_ruin_card_system(
    mut commands: Commands,
    report: Res<HudRuinReport>,
    roots: Query<Entity, With<RuinCardRoot>>,
    mut texts: Query<&mut Text, With<RuinCardText>>,
    mut buttons: Query<&mut Node, With<RuinCardClearButton>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    placements: Res<crate::gui::hud::panel_drag::HudCardPlacements>,
) {
    if report.lines.is_empty() {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    let body = report.lines.join("\n");
    let display = if report.can_clear { Display::Flex } else { Display::None };
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != body {
            text.0 = body;
        }
        for mut node in &mut buttons {
            if node.display != display {
                node.display = display;
            }
        }
        return;
    }
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let (anchor, drag, right, top) = placements.card("ruin_card", Vec2::new(12.0, 320.0));
    let font = TextFont::from_font_size(11.5).with_font(mono.0.clone());
    commands
        .spawn((
            RuinCardRoot,
            anchor,
            drag,
            Node {
                position_type: PositionType::Absolute,
                top,
                right,
                width: Val::Px(300.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                padding: UiRect::all(Val::Px(crate::gui::style::UiSpacing::SPACE_SM)),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(crate::gui::style::UiSpacing::FRAME_RADIUS)),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            crate::gui::style::FloatingWindowRoot { focused: false },
            ZIndex(950),
        ))
        .with_children(|root| {
            root.spawn((RuinCardText, Text::new(body), font.clone(), TextColor(palette.bevy_primary_text())));
            root.spawn((
                RuinCardClearButton,
                Button,
                Node {
                    display,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BorderColor::all(palette.bevy_border_subtle()),
                BackgroundColor(palette.bevy_hud_panel_fill()),
            ))
            .with_children(|b| {
                b.spawn((Text::new("Clear"), font, TextColor(palette.bevy_primary_text())));
            });
        });
}

/// The card's button: order the selected ruin cleared by the local player's trucks.
pub fn ruin_card_clear_button_system(
    buttons: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<RuinCardClearButton>)>,
    focus: Res<HudRuinFocus>,
    report: Res<HudRuinReport>,
    requests: Option<ResMut<Messages<RuinClearRequest>>>,
) {
    let (Some(ruin), true, Some(mut requests)) = (focus.ruin, report.can_clear, requests) else {
        return;
    };
    if !buttons.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    requests.write(RuinClearRequest { ruin, owner: OwnerId::PLAYER });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::destruction::SiteMaterial;
    use crate::strategic::{BuildSiteTile, SiteArchetype};

    fn ruin(left: u32) -> Ruin {
        Ruin {
            tiles: vec![IVec2::new(1, 1), IVec2::new(2, 1)],
            origin: BuildSiteTile { x: 1, z: 1 },
            former: SiteArchetype::Factory,
            former_catalog_id: Some("concrete_cement_kiln".into()),
            material: SiteMaterial::Brick,
            pile_height_m: 3.0,
            rubble_total: 200,
            rubble_left: left,
        }
    }

    #[test]
    fn card_offers_clear_once_then_shows_progress() {
        let r = ruin(200);
        let idle = ruin_report(&r, None);
        assert!(idle.can_clear);
        assert_eq!(idle.lines[0], "Ruin of concrete cement kiln");
        assert!(idle.lines.iter().any(|l| l == "Rubble: 200 / 200 t"));
        let mut c = RuinClearing::new(OwnerId::PLAYER);
        let busy = ruin_report(&ruin(50), Some(&c));
        assert!(!busy.can_clear, "one clear order per ruin");
        assert!(busy.lines.iter().any(|l| l == "Clearing: 75 % hauled"));
        c.no_sink = true;
        assert!(ruin_report(&r, Some(&c)).lines.iter().any(|l| l.contains("waiting for a depot")));
    }
}
