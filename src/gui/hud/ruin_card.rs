//! Land-clearing card (Bevy UI): ruins (RUIN-1) and areas marked for felling (CLEAR-AREA).
//!
//! While the Clear area tool is armed the card says what the dragged box holds. A click on ground
//! still being felled selects the job; its button, **Stop**, ends the felling.
//!
//! Ruins: a click on a ruin's footprint selects it; the card
//! says what the building was and how much rubble is left. Its one button, **Clear**, sends
//! [`RuinClearRequest`] for the local player; after that the card shows the clearing progress.
//!
//! Pick: the shared map cursor (`FrontMapCursor`), after the site pick (a standing building on
//! the tile wins). Writes only [`HudRuinFocus`] / [`HudRuinReport`] and clear requests.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;

use crate::construction::land_work::{LandTool, LandWorkGhost, LAND_SIDE_TILES};
use crate::construction::land_clearing::{ClearAreaGhost, LandClearing, LandClearingRequest, CLEAR_MAX_SIDE_TILES};
use crate::construction::ruin::{Ruin, RuinBook, RuinClearRequest, RuinClearing};
use crate::construction::{ActiveBuildTool, BuildTool};
use crate::economy::logistics::orders::OwnerId;
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor, SelectedFormation};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::DeprecatedInteraction;

/// The selected ruin or clearing job, if any.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudRuinFocus {
    pub ruin: Option<Entity>,
}

/// Card lines for [`HudRuinFocus`] and the word on its button. Empty lines = no card.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudRuinReport {
    pub lines: Vec<String>,
    /// Button word (`None` hides the button).
    pub action: Option<&'static str>,
}

/// Orders the card's button gives.
pub const ACTION_CLEAR: &str = "Clear";
pub const ACTION_STOP: &str = "Stop felling";

/// Idle LMB on a ruin or an area being felled selects it; anywhere else (or on a standing site) deselects.
pub fn map_pick_ruin_focus_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    tool: Option<Res<ActiveBuildTool>>,
    selected: Res<SelectedFormation>,
    site_focus: Res<HudLogisticsFocus>,
    land: (Option<Res<RuinBook>>, Query<(Entity, &LandClearing)>),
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
    let (book, jobs) = land;
    let picked = cursor.xy.filter(|_| site_focus.tracked_entity.is_none()).and_then(|xy| {
        let tile = xy.floor().as_ivec2();
        book.and_then(|b| b.ruin_at(tile))
            .or_else(|| jobs.iter().find(|(_, j)| j.tiles.contains(&tile)).map(|(e, _)| e))
    });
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
    HudRuinReport { lines, action: clearing.is_none().then_some(ACTION_CLEAR) }
}

/// Card lines for one area being felled.
#[must_use]
pub fn clearing_report(job: &LandClearing) -> HudRuinReport {
    let mut lines = vec![
        "Clearing land".to_owned(),
        format!("Felled: {} / {} tiles", job.felled, job.tiles.len()),
        format!("Timber cut: {} t", job.timber_cut),
    ];
    if job.no_depot {
        lines.push("Wood is waiting: you have no depot to take it".to_owned());
    } else if job.no_way {
        lines.push("Wood is waiting: trucks cannot reach it. Clear a way or build a road to it.".to_owned());
    } else if job.done_felling() {
        lines.push("Felling done: trucks are fetching the wood".to_owned());
    }
    HudRuinReport { lines, action: (!job.done_felling()).then_some(ACTION_STOP) }
}

/// Card lines while a box is being marked.
#[must_use]
pub fn clear_area_report(ghost: &ClearAreaGhost) -> HudRuinReport {
    let mut lines = vec!["Clear area".to_owned()];
    match ghost.area.filter(|(lo, hi)| lo != hi) {
        None => lines.push(format!("Drag a box, up to {CLEAR_MAX_SIDE_TILES} x {CLEAR_MAX_SIDE_TILES} tiles")),
        Some(_) if ghost.cells.is_empty() => lines.push("Nothing grows here".to_owned()),
        Some((lo, hi)) => {
            let size = hi - lo + IVec2::ONE;
            lines.push(format!("Box: {} x {} tiles, {} to clear", size.x, size.y, ghost.cells.len()));
            lines.push(format!("Timber: about {:.0} t, hauled to your nearest depot", ghost.timber_t));
            lines.push("Let go to order, right-click to cancel".to_owned());
        }
    }
    HudRuinReport { lines, action: None }
}

/// Card lines while a machine's work is being marked.
#[must_use]
pub fn land_work_report(tool: LandTool, ghost: &LandWorkGhost) -> HudRuinReport {
    let machine = tool.machine().label();
    let mut lines = vec![format!("{} ({machine})", tool.label())];
    if let Some(seen) = ghost.seen {
        let by = if seen.by_hand { "by hand" } else { "with machines" };
        lines.push(format!("Work here: {:.0} % done, {by}", seen.progress_01 * 100.0));
        lines.push("Delete stops it; the ground moved so far stays".to_owned());
        return HudRuinReport { lines, action: None };
    }
    if tool == LandTool::LoaderFill {
        lines.push(format!("Raise by {:.1} m (PgUp / PgDn)", ghost.raise_m));
    }
    let Some((lo, hi)) = ghost.area.filter(|_| ghost.dragging()) else {
        lines.push(format!("Drag a box, up to {LAND_SIDE_TILES} x {LAND_SIDE_TILES} tiles"));
        lines.extend(ghost.refused.as_ref().map(|why| format!("Last order refused: {why}")));
        return HudRuinReport { lines, action: None };
    };
    let size = hi - lo + IVec2::ONE;
    lines.push(format!("Box: {} x {} tiles, {} to work", size.x, size.y, ghost.tiles.len()));
    if ghost.taken > 0 {
        lines.push(format!("{} tiles left out: built on or under water", ghost.taken));
    }
    if ghost.tiles.is_empty() {
        lines.push("Nothing to do here".to_owned());
    } else if let Some(problem) = &ghost.problem {
        lines.push(format!("Cannot order: {problem}"));
    } else {
        let (dug, fill) = ghost.earth_m3();
        lines.push(format!("Dig {dug:.0} m3, fill {fill:.0} m3"));
        let minutes = |s: f32| (s / 60.0).max(1.0);
        lines.push(format!("About {:.0} min; by hand {:.0} min", minutes(ghost.secs.0), minutes(ghost.secs.1)));
        if !ghost.has_machine {
            lines.push(format!("You have no {}: buy one at a depot, or a crew does it by hand", machine.to_lowercase()));
        }
        lines.push("Let go to order, right-click to cancel".to_owned());
    }
    HudRuinReport { lines, action: None }
}

/// Card lines for the armed tool, else the selected ruin or job (empty when neither, or it is gone).
pub fn sync_ruin_report_system(
    mut focus: ResMut<HudRuinFocus>,
    ruins: Query<(&Ruin, Option<&RuinClearing>)>,
    jobs: Query<&LandClearing>,
    tool: Option<Res<ActiveBuildTool>>,
    ghost: Option<Res<ClearAreaGhost>>,
    land: Option<Res<LandWorkGhost>>,
    mut report: ResMut<HudRuinReport>,
) {
    let working = tool.as_deref().zip(land.as_deref()).and_then(|(t, g)| match t.tool {
        BuildTool::LandWork(tool) => Some(land_work_report(tool, g)),
        _ => None,
    });
    let marking = ghost.filter(|_| tool.is_some_and(|t| t.tool == BuildTool::ClearLand));
    let next = match focus.ruin.map(|e| (ruins.get(e), jobs.get(e))) {
        _ if working.is_some() => working.unwrap_or_default(),
        _ if marking.is_some() => marking.map(|g| clear_area_report(&g)).unwrap_or_default(),
        Some((Ok((ruin, clearing)), _)) => ruin_report(ruin, clearing),
        Some((_, Ok(job))) => clearing_report(job),
        Some(_) => {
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

/// The word on the card's button.
#[derive(Component)]
pub struct RuinCardAction;

#[derive(Component)]
pub struct RuinCardClearButton;

/// Spawn / update / despawn the card from [`HudRuinReport`] (same look as the power line card).
pub fn sync_ruin_card_system(
    mut commands: Commands,
    report: Res<HudRuinReport>,
    roots: Query<Entity, With<RuinCardRoot>>,
    mut texts: Query<&mut Text, (With<RuinCardText>, Without<RuinCardAction>)>,
    mut action: Query<&mut Text, With<RuinCardAction>>,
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
    let display = if report.action.is_some() { Display::Flex } else { Display::None };
    let word = report.action.unwrap_or(ACTION_CLEAR);
    if let Some(mut text) = texts.iter_mut().next() {
        for mut t in &mut action {
            if t.0 != word {
                t.0 = word.to_owned();
            }
        }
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
                b.spawn((RuinCardAction, Text::new(word), font, TextColor(palette.bevy_primary_text())));
            });
        });
}

/// The card's button: clear the selected ruin with the local player's trucks, or stop the felling.
pub fn ruin_card_clear_button_system(
    buttons: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<RuinCardClearButton>)>,
    focus: Res<HudRuinFocus>,
    report: Res<HudRuinReport>,
    clear: Option<ResMut<Messages<RuinClearRequest>>>,
    fell: Option<ResMut<Messages<LandClearingRequest>>>,
) {
    let (Some(target), Some(action)) = (focus.ruin, report.action) else {
        return;
    };
    if !buttons.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    match (action, clear, fell) {
        (ACTION_STOP, _, Some(mut fell)) => {
            fell.write(LandClearingRequest::Stop { job: target });
        }
        (ACTION_CLEAR, Some(mut clear), _) => {
            clear.write(RuinClearRequest { ruin: target, owner: OwnerId::PLAYER });
        }
        _ => {}
    }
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
        assert_eq!(idle.action, Some(ACTION_CLEAR));
        assert_eq!(idle.lines[0], "Ruin of concrete cement kiln");
        assert!(idle.lines.iter().any(|l| l == "Rubble: 200 / 200 t"));
        let mut c = RuinClearing::new(OwnerId::PLAYER);
        let busy = ruin_report(&ruin(50), Some(&c));
        assert!(busy.action.is_none(), "one clear order per ruin");
        assert!(busy.lines.iter().any(|l| l == "Clearing: 75 % hauled"));
        c.no_sink = true;
        assert!(ruin_report(&r, Some(&c)).lines.iter().any(|l| l.contains("waiting for a depot")));
    }

    #[test]
    fn clearing_card_says_why_wood_waits_and_offers_stop_while_felling() {
        let mut job = LandClearing::new(OwnerId::PLAYER, vec![IVec2::ZERO, IVec2::X]);
        job.felled = 1;
        assert_eq!(clearing_report(&job).action, Some(ACTION_STOP));
        job.no_way = true;
        job.felled = 2;
        let r = clearing_report(&job);
        assert!(r.action.is_none(), "nothing left to stop");
        assert!(r.lines.iter().any(|l| l.contains("cannot reach it")));
    }

    #[test]
    fn marking_a_box_shows_its_trees_and_timber_before_it_is_ordered() {
        let mut ghost = ClearAreaGhost::default();
        assert!(clear_area_report(&ghost).lines[1].starts_with("Drag a box"));
        ghost.area = Some((IVec2::ZERO, IVec2::new(3, 1)));
        assert!(clear_area_report(&ghost).lines.contains(&"Nothing grows here".to_owned()));
        ghost.cells = vec![IVec2::ZERO; 5];
        ghost.timber_t = 21.4;
        let lines = clear_area_report(&ghost).lines;
        assert!(lines.contains(&"Box: 4 x 2 tiles, 5 to clear".to_owned()), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("Timber: about 21 t")));
    }
}
