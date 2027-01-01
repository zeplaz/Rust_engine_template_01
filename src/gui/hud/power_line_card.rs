//! Power line selection + info card (Bevy UI), 2D and voxel 3D alike: a click on a committed
//! power line selects that line (its `link_id`); the card shows voltage, owner, length, flow
//! against the line rating, switch / protection state and condition. On a line the local player
//! owns, one button opens or closes it through [`PowerSwitchRequest`] (the switch book's funnel).
//!
//! Pick: the shared map cursor (`FrontMapCursor`), like the road card. Writes only
//! [`HudPowerLineFocus`] / [`HudPowerLineReport`] and switch requests. Read-only otherwise.

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use crate::gui::DeprecatedInteraction;
use bevy::ui_widgets::Button;

use crate::construction::{node_metres_from_key, ActiveBuildTool, PowerLineDamageBook};
use crate::entities::production::power::{
    GridElement, PowerFlowBook, PowerRatings, PowerSwitchBook, PowerSwitchRequest, PowerSwitchState,
    PowerTripBook,
};
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor, SelectedFormation};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::logistics_focus::{HudLogisticsFocus, HudRoadFocus};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::infrastructure::utility::UtilityGraph;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Faction slot of the local player (lines they may switch).
const LOCAL_PLAYER_SLOT: u8 = 0;

/// The selected power line (`UtilityGraphEdge::link_id`), if any.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudPowerLineFocus {
    pub link: Option<u64>,
}

/// Card lines for [`HudPowerLineFocus`] plus the switch button label (`None` = not the player's
/// line, no button). Empty lines = no card.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudPowerLineReport {
    pub lines: Vec<String>,
    pub switch_label: Option<&'static str>,
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = if d.length_squared() < 1e-6 { 0.0 } else { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
    p.distance(a + d * t)
}

/// Each power edge as (link, a, b) in tiles.
fn edges_tiles(graph: &UtilityGraph) -> impl Iterator<Item = (u64, Vec2, Vec2)> + '_ {
    let pos = |id: u64| {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| node_metres_from_key(&n.key))
            .map(|m| m / TILE_METRES_GAMEPLAY)
    };
    graph
        .power_edges
        .iter()
        .filter_map(move |e| Some((e.link_id, pos(e.from)?, pos(e.to)?)))
}

/// Nearest committed power line within `radius` tiles of `xy`.
#[must_use]
pub fn pick_power_line(graph: &UtilityGraph, xy: Vec2, radius: f32) -> Option<u64> {
    edges_tiles(graph)
        .map(|(link, a, b)| (dist_to_segment(xy, a, b), link))
        .filter(|(d, _)| *d <= radius)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, link)| link)
}

/// Idle LMB on a power line selects it. Yields to build tools, formation selection, sites and a
/// road picked by the same click (the road card keeps it).
#[allow(clippy::too_many_arguments)]
pub fn map_pick_power_line_focus_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    tool: Option<Res<ActiveBuildTool>>,
    selected: Res<SelectedFormation>,
    graph: Option<Res<UtilityGraph>>,
    focus_other: (Res<HudLogisticsFocus>, Res<HudRoadFocus>),
    mut focus: ResMut<HudPowerLineFocus>,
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
    let (site_focus, road_focus) = focus_other;
    let picked = match (cursor.xy, site_focus.tracked_entity, road_focus.segment, graph) {
        (Some(xy), None, None, Some(graph)) => {
            // Wires are thin: a few screen pixels either side, at least a third of a tile.
            let radius = (6.0 / cursor.px_per_tile.max(0.05)).clamp(0.35, 1.5);
            pick_power_line(&graph, xy, radius)
        }
        _ => None,
    };
    if focus.link != picked {
        focus.link = picked;
    }
}

fn line_grids(flow: Option<&PowerFlowBook>, from: u64, to: u64) -> Vec<String> {
    let Some(flow) = flow else { return Vec::new() };
    let a = flow.island_of_node.get(&from);
    let b = flow.island_of_node.get(&to);
    [a, b.filter(|_| a != b)].into_iter().flatten()
        .filter_map(|id| flow.island(*id))
        .map(super::power_grid_copy::island_readout)
        .collect()
}

/// Card lines for the selected line (empty when nothing is selected or the line is gone).
pub fn sync_power_line_report_system(
    focus: Res<HudPowerLineFocus>,
    graph: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
    switches: Option<Res<PowerSwitchBook>>,
    trips: Option<Res<PowerTripBook>>,
    damage: Option<Res<PowerLineDamageBook>>,
    ratings: Option<Res<PowerRatings>>,
    mut report: ResMut<HudPowerLineReport>,
) {
    let mut next = HudPowerLineReport::default();
    if let (Some(link), Some(graph), Some(ratings)) = (focus.link, graph.as_deref(), ratings.as_deref()) {
        let edge = graph.power_edges.iter().find(|e| e.link_id == link);
        if let Some(edge) = edge {
            let length_m: f32 = edges_tiles(graph)
                .filter(|(l, ..)| *l == link)
                .map(|(_, a, b)| a.distance(b) * TILE_METRES_GAMEPLAY)
                .sum();
            let rating = ratings.line_mw(edge.voltage);
            let mw = flow.as_deref().and_then(|f| f.link_mw.get(&link)).copied().unwrap_or(0.0).abs();
            let grids = line_grids(flow.as_deref(), edge.from, edge.to);
            let sw = switches.as_deref().and_then(|s| s.by_link.get(&link));
            let tripped = trips.as_deref().and_then(|t| t.tripped.get(&GridElement::Line(link))).copied();
            let state = match (sw.map(|s| s.state), tripped) {
                (_, Some(left)) => format!("TRIPPED (protection), recloses in {left:.0} s"),
                (Some(PowerSwitchState::Open), _) if sw.is_some_and(|s| s.waits_hz.is_some()) => {
                    format!("WAITS: the two grids run {:.2} Hz apart", sw.and_then(|s| s.waits_hz).unwrap_or(0.0))
                }
                (Some(PowerSwitchState::Open), _) if sw.is_some_and(|s| s.normally_open) => "OPEN (normally-open tie)".to_owned(),
                (Some(PowerSwitchState::Open), _) => "OPEN (switched off)".to_owned(),
                (Some(PowerSwitchState::Tripped), _) => "TRIPPED".to_owned(),
                (Some(PowerSwitchState::LockedOut), _) => "LOCKED OUT".to_owned(),
                (Some(PowerSwitchState::Closed), _) if sw.is_some_and(|s| s.normally_open) => "CLOSED (tie in service)".to_owned(),
                _ => "closed".to_owned(),
            };
            let condition = damage.as_deref().and_then(|d| d.segments.get(&link)).map_or_else(
                || "intact".to_owned(),
                |h| if h.destroyed { "DOWN (cut)".to_owned() } else { format!("{:.0} % ({:.0}/{:.0} hp)", 100.0 * h.hp / h.max_hp.max(1e-3), h.hp, h.max_hp) },
            );
            let owner = if edge.owner_slot == LOCAL_PLAYER_SLOT { "yours".to_owned() } else { format!("faction {}", edge.owner_slot) };
            next.lines = vec![
                format!("{:?} voltage power line", edge.voltage),
                format!("Owner: {owner}"),
                format!("Length: {length_m:.0} m"),
                format!("Flow: {mw:.1} / {rating:.0} MW ({:.0} %)", 100.0 * mw / rating.max(1e-3)),
                format!("Switch: {state}"),
                format!("Condition: {condition}"),
            ];
            if let Some(flow) = flow.as_deref() {
                let volts = |id: u64| flow.node_voltage.get(&id);
                let ends = super::power_grid_copy::line_voltage(volts(edge.from), volts(edge.to), ratings.voltage.brownout);
                next.lines.extend(ends);
            }
            if grids.is_empty() {
                next.lines.push("Grid: none".into());
            } else {
                next.lines.extend(grids);
            }
            if edge.owner_slot == LOCAL_PLAYER_SLOT {
                let conducting = switches.as_deref().map_or(true, |s| s.is_conducting(link)) && tripped.is_none();
                // A waiting switch can be called off.
                let conducting = conducting || sw.is_some_and(|s| s.waits_hz.is_some());
                next.switch_label = Some(if conducting { "Open line" } else { "Close line" });
            }
        }
    }
    if *report != next {
        *report = next;
    }
}

#[derive(Component)]
pub struct PowerLineCardRoot;

#[derive(Component)]
pub struct PowerLineCardText;

#[derive(Component)]
pub struct PowerLineCardSwitchButton;

/// Spawn / update / despawn the card from [`HudPowerLineReport`] (same look as the road card).
pub fn sync_power_line_card_system(
    mut commands: Commands,
    report: Res<HudPowerLineReport>,
    roots: Query<Entity, With<PowerLineCardRoot>>,
    mut texts: Query<&mut Text, (With<PowerLineCardText>, Without<PowerLineCardSwitchButton>)>,
    mut buttons: Query<(&mut Node, &Children), With<PowerLineCardSwitchButton>>,
    mut labels: Query<&mut Text, Without<PowerLineCardText>>,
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
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != body {
            text.0 = body;
        }
        for (mut node, children) in &mut buttons {
            let display = if report.switch_label.is_some() { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
            for c in children.iter() {
                if let (Ok(mut t), Some(label)) = (labels.get_mut(c), report.switch_label) {
                    if t.0 != label {
                        t.0 = label.to_owned();
                    }
                }
            }
        }
        return;
    }
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let (anchor, drag, right, top) = placements.card("power_line_card", Vec2::new(12.0, 320.0));
    let font = TextFont::from_font_size(11.5).with_font(mono.0.clone());
    commands
        .spawn((
            PowerLineCardRoot,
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
            root.spawn((PowerLineCardText, Text::new(body), font.clone(), TextColor(palette.bevy_primary_text())));
            root.spawn((
                PowerLineCardSwitchButton,
                Button,
                UiButton::new(UiButtonVariant::Normal),
                Node { display: if report.switch_label.is_some() { Display::Flex } else { Display::None }, align_self: AlignSelf::FlexStart, ..button_node() },
                BorderColor::all(palette.bevy_border_subtle()),
                BackgroundColor(palette.bevy_hud_panel_fill()),
            ))
            .with_children(|b| {
                b.spawn((UiButtonLabel, Text::new(report.switch_label.unwrap_or("")), font, TextColor(palette.bevy_primary_text())));
            });
        });
}

/// The card's button: open or close the selected (player-owned) line.
pub fn power_line_card_switch_button_system(
    buttons: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<PowerLineCardSwitchButton>)>,
    focus: Res<HudPowerLineFocus>,
    report: Res<HudPowerLineReport>,
    requests: Option<ResMut<Messages<PowerSwitchRequest>>>,
) {
    let (Some(link), Some(label), Some(mut requests)) = (focus.link, report.switch_label, requests) else {
        return;
    };
    if !buttons.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    requests.write(if label == "Open line" { PowerSwitchRequest::Open { link_id: link } } else { PowerSwitchRequest::Close { link_id: link } });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{UtilityGraphEdge, UtilityGraphNode};
    use crate::infrastructure::VoltageClass;

    fn node(id: u64, x: i32, z: i32) -> UtilityGraphNode {
        UtilityGraphNode { id, key: format!("pwr_{x}_{z}"), position: Vec2::ZERO }
    }

    #[test]
    fn line_shows_both_grids_after_split_and_one_after_reconnection() {
        use crate::entities::production::power::IslandFlow;
        let mut flow = PowerFlowBook::default();
        flow.islands = vec![IslandFlow { id: 7, ..default() }, IslandFlow { id: 9, ..default() }];
        flow.islands[1].frequency.hz = 0.0;
        flow.island_of_node.extend([(1, 7), (2, 9)]);
        let lines = line_grids(Some(&flow), 1, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("#7  50.00 Hz Normal"));
        assert!(lines[1].contains("#9  0.00 Hz Off"));
        flow.island_of_node.insert(2, 7);
        assert_eq!(line_grids(Some(&flow), 1, 2), &lines[..1]);
        assert!(line_grids(None, 1, 2).is_empty());
    }

    #[test]
    fn click_near_a_line_picks_its_link() {
        let t = TILE_METRES_GAMEPLAY as i32;
        let graph = UtilityGraph {
            nodes: vec![node(1, 0, 0), node(2, 10 * t, 0), node(3, 0, 20 * t)],
            power_edges: vec![
                UtilityGraphEdge { from: 1, to: 2, link_id: 7, throughput: 0.0, voltage: VoltageClass::Medium, owner_slot: 0 },
                UtilityGraphEdge { from: 1, to: 3, link_id: 9, throughput: 0.0, voltage: VoltageClass::Low, owner_slot: 1 },
            ],
            hydrated_from_snapshot: false,
        };
        assert_eq!(pick_power_line(&graph, Vec2::new(5.0, 0.2), 0.5), Some(7));
        assert_eq!(pick_power_line(&graph, Vec2::new(0.1, 12.0), 0.5), Some(9));
        assert_eq!(pick_power_line(&graph, Vec2::new(5.0, 5.0), 0.5), None, "open ground");
    }
}
