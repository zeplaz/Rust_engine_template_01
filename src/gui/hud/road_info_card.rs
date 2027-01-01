//! Road selection + info card (Bevy UI), 2D and voxel 3D alike: a click on a drawn road or bridge
//! selects that committed segment; the card shows its kind, endpoints, length, condition
//! (open / flooded / debris-blocked) and the trucks routed over it.
//!
//! Pick: the shared map cursor (`FrontMapCursor`, fed by the ortho pick in 2D and by the voxel
//! ray pick, which hits bridge decks, in 3D). Writes only [`HudRoadFocus`]. A damaged road shows
//! what its repair costs or waits for; the buttons send a [`RoadRepairRequest`] or a
//! [`RoadRepairCancel`]. A fallen bridge on the player's road shows what rebuilding it costs; the
//! button queues that [`BridgeRebuild`].

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::construction::bridges::{bridge_rebuild, line_on_order, BridgeBook, BridgeRebuild};
use crate::construction::corridor_works::road_repair::{
    repair_status, BrokenRun, RoadDamageRead, RoadRepairCancel, RoadRepairQueue, RoadRepairRequest,
};
use crate::construction::corridor_works::{is_local_works_cargo, CorridorWorksBook};
use crate::construction::site_staging::bill_text;
use crate::construction::{find_edge_id_for_segment, ActiveBuildTool, BuildingDefinitionRegistry, ConstructionPlanQueue, CorridorNetwork};
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::plugin::LogisticsOrdersSnapshotRes;
use crate::economy::shortage_hint::shortage_lines;
use crate::gui::DeprecatedInteraction;
use crate::infrastructure::road_lamps::{road_lamp_rules, tier_takes_lamps, RoadLampCoverage, RoadLampPlan};
use crate::infrastructure::RoadTier;
use crate::render::pixel_world::power_lights::lamp_kinds::{LampFinish, LampKind};
use crate::render::pixel_world::power_lights::{PowerLightState, StreetLightKind, StreetPowerLight};
use crate::render::pixel_world::power_lights::lamp_supply::StreetLampReads;
use crate::render::pixel_world::street_lamps::{
    lamp_cause, lamp_run_label, StreetLampCorridorBook, StreetLampPaintBook, StreetLampResidualBook, StreetLampStroke,
    StreetLampStrokeQueue, StreetLampStyle, StreetLampStyleBook,
};
use crate::gui::style::widgets::{
    spawn_button, spawn_section_header, ui_button_fired, UiButton, UiButtonLabel, UiButtonVariant, UiKit,
    UiTooltip, FONT_SMALL, GAP,
};
use crate::strategic::BuildSiteTile;
use crate::systems::transport::TransportEdgeDirectory;
use crate::construction::road_look::RoadLookReads;
use crate::entities::components::Waypoints;
use crate::gui::front_controls::{build_tool_blocks_front_orders, FrontMapCursor, SelectedFormation};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::logistics_focus::{HudLogisticsFocus, HudRoadFocus, HudRoadReport};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::WorldPresentationMode;
use crate::presentation::TruckPresentation;
use crate::render::pixel_world::PixelWorldRoadSurface;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Half the drawn ribbon width (tiles) added to the click radius.
const ROAD_RIBBON_HALF: f32 = 0.11;

fn centre(t: BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = if d.length_squared() < 1e-6 { 0.0 } else { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
    p.distance(a + d * t)
}

/// Nearest committed road segment within `radius` tiles of `xy`.
#[must_use]
pub fn pick_road_segment(roads: &CorridorNetwork, xy: Vec2, radius: f32) -> Option<(IVec2, IVec2)> {
    roads
        .road_spans()
        .map(|(_, a, b)| (dist_to_segment(xy, centre(a), centre(b)), a, b))
        .filter(|(d, ..)| *d <= radius + ROAD_RIBBON_HALF)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, a, b)| (IVec2::new(a.x as i32, a.z as i32), IVec2::new(b.x as i32, b.z as i32)))
}

/// Idle LMB on a road or bridge selects it. Yields to build tools, formation selection and sites
/// (a site hit keeps the site card).
pub fn map_pick_road_focus_system(
    buttons: Res<ButtonInput<MouseButton>>,
    cursor: Res<FrontMapCursor>,
    tool: Option<Res<ActiveBuildTool>>,
    selected: Res<SelectedFormation>,
    roads: Res<CorridorNetwork>,
    site_focus: Res<HudLogisticsFocus>,
    mut focus: ResMut<HudRoadFocus>,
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
    let picked = match (cursor.xy, site_focus.tracked_entity) {
        (Some(xy), None) => {
            let radius = (7.0 / cursor.px_per_tile.max(0.05)).clamp(0.35, 2.0);
            pick_road_segment(&roads, xy, radius)
        }
        _ => None,
    };
    if focus.segment != picked {
        focus.segment = picked;
    }
}

/// Build the card lines for the selected road (empty when nothing is selected or it was removed).
#[allow(clippy::too_many_arguments)]
pub fn sync_road_report_system(
    focus: Res<HudRoadFocus>,
    roads: Res<CorridorNetwork>,
    mode: Option<Res<WorldPresentationMode>>,
    surface: Option<Res<PixelWorldRoadSurface>>,
    state: RoadLookReads,
    trucks: Query<&Waypoints, With<TruckPresentation>>,
    mut report: ResMut<HudRoadReport>,
) {
    let as_iv = |t: crate::strategic::BuildSiteTile| IVec2::new(t.x as i32, t.z as i32);
    let lines = focus
        .segment
        .and_then(|(a, b)| {
            roads
                .road_spans()
                .find(|(_, p, q)| as_iv(*p) == a && as_iv(*q) == b)
                .and_then(|(seg, ..)| seg.kind.road_tier().map(|tier| (a, b, tier, state.progress(seg))))
        })
        .map(|(a, b, tier, building)| {
            let (ca, cb) = (a.as_vec2() + Vec2::splat(0.5), b.as_vec2() + Vec2::splat(0.5));
            let bridge = mode.as_deref().is_some_and(|m| m.is_pixel_world())
                && surface.as_deref().is_some_and(|s| {
                    {
                        // The deck is the bridged part of this span (road ramps either side).
                        let on_span = |p: Vec2| {
                            let d = cb - ca;
                            let t = ((p - ca).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                            p.distance(ca + d * t) < 0.01
                        };
                        s.0.iter().any(|g| g.deck.is_some() && on_span(g.a) && on_span(g.b))
                    }
                });
            // Same reading as the drawn road: debris under an open bridge deck does not close it.
            let now = state.state(tile_of(a), tile_of(b), tier);
            let condition = match (now.flooded, now.blocked) {
                (true, true) => "BLOCKED: flooded + debris",
                (true, false) => "BLOCKED: flooded",
                (false, true) => "BLOCKED: debris / crater",
                _ => "open",
            };
            let condition = building.as_ref().map_or_else(|| condition.to_owned(), |now| format!("being built, {now}\nRough going until it is rolled"));
            let (ma, mb) = (ca * TILE_METRES_GAMEPLAY, cb * TILE_METRES_GAMEPLAY);
            let traffic = trucks
                .iter()
                .filter(|wp| {
                    wp.points.windows(2).any(|w| {
                        (w[0].distance(ma) < 1.0 && w[1].distance(mb) < 1.0) || (w[0].distance(mb) < 1.0 && w[1].distance(ma) < 1.0)
                    })
                })
                .count();
            vec![
                if bridge { format!("{} bridge", tier.label()) } else { tier.label().to_owned() },
                format!("Speed: {:.0} km/h, {}", tier.spec().speed_kmh, crate::gui::style::widgets::counted(tier.spec().lanes_default as usize, "lane")),
                format!("From ({},{}) to ({},{})", a.x, a.y, b.x, b.y),
                format!("Length: {:.0} m", ca.distance(cb) * TILE_METRES_GAMEPLAY),
                format!("Condition: {condition}"),
                format!("Traffic: {} routed", crate::gui::style::widgets::counted(traffic, "truck")),
            ]
        })
        .unwrap_or_default();
    if report.0 != lines {
        report.0 = lines;
    }
}

/// Lamp read for the selected road. Written by [`sync_road_lamp_report_system`] only.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct HudRoadLampReport {
    pub line: String,
    /// Transport edge of the stretch; `None` = no lamp run to edit (controls are disabled).
    pub edge: Option<u64>,
    /// Painted style id; `None` = the road type's own style.
    pub style: Option<String>,
    pub removed: bool,
    pub night_hours: bool,
    /// The player's choice in place of the rule.
    pub coverage: Option<RoadLampCoverage>,
    /// Lit along its length, by the rule or the player.
    pub street: bool,
    /// Gap the player set (m); `None` = the style's own.
    pub gap_m: Option<u16>,
}

fn tile_of(t: IVec2) -> BuildSiteTile {
    BuildSiteTile { x: t.x.max(0) as u32, z: t.y.max(0) as u32 }
}

/// Publish the selected stretch's lamp state for the road card.
pub fn sync_road_lamp_report_system(
    focus: Res<HudRoadFocus>,
    directory: Option<Res<TransportEdgeDirectory>>,
    corridors: Option<Res<StreetLampCorridorBook>>,
    paint: Option<Res<StreetLampPaintBook>>,
    residual: Option<Res<StreetLampResidualBook>>,
    plan: Option<Res<RoadLampPlan>>,
    lamps: StreetLampReads,
    mut report: ResMut<HudRoadLampReport>,
) {
    let next = focus
        .segment
        .map(|(a, b)| {
            let Some(edge) = directory.as_deref().and_then(|d| find_edge_id_for_segment(d, tile_of(a), tile_of(b))) else {
                // Say so instead of leaving dead buttons.
                return HudRoadLampReport { line: "Lamps: no lamp run on this stretch yet".into(), ..default() };
            };
            let tier = directory.as_deref().and_then(|d| RoadTier::from_profile_id(&d.by_edge.get(&edge)?.profile));
            if tier.is_some_and(|t| !tier_takes_lamps(t)) {
                return HudRoadLampReport { line: "Lamps: none. Tracks and dirt roads have no lamps".into(), ..default() };
            }
            let corridor = corridors.as_deref().and_then(|c| c.rows.iter().find(|r| r.edge == edge.0));
            let paint_row = paint.as_deref().and_then(|p| p.by_edge.get(&edge.0));
            let burnt = residual.as_deref().is_some_and(|r| r.burnt.get(&edge.0) == Some(&true));
            let removed = paint_row.is_some_and(|p| p.removed);
            let coverage = paint_row.and_then(|p| p.coverage);
            let here: Vec<&StreetPowerLight> =
                lamps.lights().iter().filter(|l| l.kind == StreetLightKind::Road && l.edge == edge.0).collect();
            let middle = (a.as_vec2() + b.as_vec2()) * 0.5 + Vec2::splat(0.5);
            let street = coverage.map_or_else(
                || here.iter().any(|l| l.in_row) || plan.as_deref().is_some_and(|p| p.in_town(middle)),
                |c| c == RoadLampCoverage::Full,
            );
            let gap_m = paint_row.and_then(|p| p.spacing_m).map(|m| m.round() as u16);
            let mut line = lamp_run_label(corridor, paint_row, burnt);
            let open = corridor.is_some_and(|c| !c.washed_out && !c.seg.fallen && !c.flooded && !c.blocked);
            if open && !removed && !burnt {
                if here.is_empty() {
                    line = "Lamps: none".into();
                }
                let feeds: Vec<PowerLightState> = here.iter().map(|l| l.feed).collect();
                line = format!("{line}\n{}", lamps.supply_text(edge.0, &here, lamp_cause(&feeds, street)));
            }
            if let Some(gap) = gap_m {
                line.push_str(&format!("\nGap: {gap} m"));
            }
            HudRoadLampReport {
                line,
                edge: Some(edge.0),
                style: paint_row.and_then(|p| p.style.clone()),
                removed,
                night_hours: paint_row.is_some_and(|p| p.hours.is_some()),
                coverage,
                street,
                gap_m,
            }
        })
        .unwrap_or_default();
    if *report != next {
        *report = next;
    }
}

/// Repair read for the selected road. Written by [`sync_road_repair_report_system`] only.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct HudRoadRepairReport {
    /// Damage, and the price of its repair or why none can be ordered.
    pub line: String,
    /// The stretch the button orders a repair for; `None` = the button is disabled.
    pub order: Option<(BuildSiteTile, BuildSiteTile)>,
    /// The stretch whose repair the player can call off; `None` = that button is disabled.
    pub cancel: Option<(BuildSiteTile, BuildSiteTile)>,
}

/// Publish the selected stretch's damage, repair price and repair progress for the road card.
pub fn sync_road_repair_report_system(
    focus: Res<HudRoadFocus>,
    network: Res<CorridorNetwork>,
    roads: RoadDamageRead,
    repairs: Option<Res<RoadRepairQueue>>,
    works: Option<Res<CorridorWorksBook>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    catalog: Option<Res<BuildingDefinitionRegistry>>,
    mut report: ResMut<HudRoadRepairReport>,
) {
    let next = focus
        .segment
        .map(|(a, b)| {
            let (a, b) = (tile_of(a), tile_of(b));
            let damage = roads.damage_map();
            let surface = format!("Surface: {:.0}% damaged", damage.at(a, b) * 100.0);
            if let Some(job) = repairs.as_deref().and_then(|r| r.job_on(a, b)) {
                let mut status = repair_status(job, works.as_deref(), roads.wait_on(&job.spans));
                let open = works.as_deref().and_then(|w| w.works.get(&job.works_id)).filter(|row| !row.closed && !job.closing);
                if let (Some(row), Some(snapshot)) = (open, snapshot.as_deref()) {
                    for l in shortage_lines(&snapshot.0, catalog.as_deref(), row.owner, &row.short()) {
                        status.push('\n');
                        status.push_str(&l);
                    }
                }
                let own = job.owner_slot == OwnerId::PLAYER.0 && !job.mended && !job.closing;
                return HudRoadRepairReport {
                    line: format!("{surface}\n{status}"),
                    cancel: own.then_some((a, b)),
                    ..default()
                };
            }
            let Some(run) = BrokenRun::around(&network, a, b, &damage) else {
                return HudRoadRepairReport { line: "Surface: sound, nothing to repair".into(), ..default() };
            };
            if run.owner_slot != OwnerId::PLAYER.0 {
                return HudRoadRepairReport {
                    line: format!("{surface}\nRepair: this road belongs to another faction"),
                    ..default()
                };
            }
            let bill: Vec<(String, u32)> = run.bill().into_iter().map(|(cargo, n)| (cargo, n as u32)).collect();
            let wait = roads.wait_on(&run.spans).map(|w| format!("\nOnce ordered it {}", w.text())).unwrap_or_default();
            HudRoadRepairReport {
                line: format!("{surface}\nRepair of {:.0} m: {}{wait}", run.length_m(), bill_text(&bill)),
                order: Some((a, b)),
                cancel: None,
            }
        })
        .unwrap_or_default();
    if *report != next {
        *report = next;
    }
}

#[derive(Component)]
pub struct RoadRepairCardText;

#[derive(Component)]
pub struct RoadRepairButton;

#[derive(Component)]
pub struct RoadRepairCancelButton;

type RepairButtons = Or<(With<RoadRepairButton>, With<RoadRepairCancelButton>)>;

/// Repair line and button state on the open card.
pub fn sync_road_repair_section_system(
    repair: Res<HudRoadRepairReport>,
    mut texts: Query<&mut Text, With<RoadRepairCardText>>,
    mut buttons: Query<(&mut UiButton, Has<RoadRepairCancelButton>), RepairButtons>,
) {
    for mut text in &mut texts {
        if text.0 != repair.line {
            text.0.clone_from(&repair.line);
        }
    }
    for (mut button, is_cancel) in &mut buttons {
        let off = if is_cancel { repair.cancel.is_none() } else { repair.order.is_none() };
        if button.disabled != off {
            button.disabled = off;
        }
    }
}

/// Orders or calls off the repair of the selected road for the player.
pub fn road_repair_button_system(
    buttons: Query<
        (&DeprecatedInteraction, &UiButton, Has<RoadRepairCancelButton>),
        (Changed<DeprecatedInteraction>, RepairButtons),
    >,
    repair: Res<HudRoadRepairReport>,
    mut orders: Option<MessageWriter<RoadRepairRequest>>,
    mut cancels: Option<MessageWriter<RoadRepairCancel>>,
) {
    let owner_slot = OwnerId::PLAYER.0;
    for (interaction, state, is_cancel) in &buttons {
        if !ui_button_fired(interaction, state) {
            continue;
        }
        if is_cancel {
            if let (Some((a, b)), Some(cancels)) = (repair.cancel, cancels.as_mut()) {
                cancels.write(RoadRepairCancel { owner_slot, a, b });
            }
        } else if let (Some((a, b)), Some(orders)) = (repair.order, orders.as_mut()) {
            orders.write(RoadRepairRequest { owner_slot, a, b });
        }
    }
}

/// Fallen-bridge read for the selected road. Written by [`sync_road_rebuild_report_system`] only.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct HudRoadRebuildReport {
    /// Price or progress of the rebuild; empty = no fallen bridge of the player's here.
    pub line: String,
    /// What the button orders; `None` = no button.
    pub order: Option<BridgeRebuild>,
}

/// Publish the rebuild price, or how far the ordered rebuild is, for the road card.
pub fn sync_road_rebuild_report_system(
    focus: Res<HudRoadFocus>,
    network: Res<CorridorNetwork>,
    bridges: Option<Res<BridgeBook>>,
    queue: Option<Res<ConstructionPlanQueue>>,
    works: Option<Res<CorridorWorksBook>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    catalog: Option<Res<BuildingDefinitionRegistry>>,
    mut report: ResMut<HudRoadRebuildReport>,
) {
    let player = OwnerId::PLAYER;
    let shortages = |line: &mut String, bill: &[(String, f32)]| {
        if let Some(snapshot) = snapshot.as_deref() {
            for l in shortage_lines(&snapshot.0, catalog.as_deref(), player, bill) {
                line.push('\n');
                line.push_str(&l);
            }
        }
    };
    let next = focus
        .segment
        .zip(bridges.as_deref())
        .and_then(|((a, b), book)| {
            let (p, q) = (centre(tile_of(a)), centre(tile_of(b)));
            let fallen = book.bridges.iter().find(|d| {
                !d.is_overpass
                    && !d.rail
                    && d.fallen_sections() > 0
                    && d.overlaps(p, q)
                    && network.segment(d.segment_id).is_some_and(|s| s.owner_slot == player.0)
            })?;
            let text = |line: &str| Some(HudRoadRebuildReport { line: line.to_owned(), order: None });
            if let Some(id) = line_on_order(&network, fallen) {
                let Some(row) = works.as_deref().and_then(|w| w.works.get(&id)) else {
                    return text("Bridge rebuild ordered");
                };
                let short: Vec<String> = row
                    .short()
                    .into_iter()
                    .filter(|(cargo, _)| !is_local_works_cargo(cargo))
                    .map(|(cargo, n)| format!("{:.0} {cargo}", n.ceil()))
                    .collect();
                let needs = if short.is_empty() { "crew time".to_owned() } else { short.join(", ") };
                let mut line = format!("Bridge rebuild under way: still needs {needs}");
                shortages(&mut line, &row.short());
                return text(&line);
            }
            if fallen.overtopped {
                return text("Fallen bridge: its rebuild waits for the water to go");
            }
            let order = bridge_rebuild(&network, fallen)?;
            if queue.as_deref().is_some_and(|queue| order.queued(queue)) {
                return text("Bridge rebuild ordered");
            }
            let need = order.bill(&network, book);
            let bill: Vec<(String, u32)> = need.iter().map(|(cargo, n)| (cargo.clone(), *n as u32)).collect();
            let length_m = centre(order.a).distance(centre(order.b)) * TILE_METRES_GAMEPLAY;
            let mut line = format!("Fallen bridge\nRebuild of {length_m:.0} m, road and deck: {}", bill_text(&bill));
            shortages(&mut line, &need);
            Some(HudRoadRebuildReport { line, order: Some(order) })
        })
        .unwrap_or_default();
    if *report != next {
        *report = next;
    }
}

#[derive(Component)]
pub struct RoadRebuildCardText;

#[derive(Component)]
pub struct RoadRebuildButton;

/// Rebuild line and button on the open card; both are gone without something to show.
pub fn sync_road_rebuild_section_system(
    rebuild: Res<HudRoadRebuildReport>,
    mut texts: Query<(&mut Text, &mut Node), With<RoadRebuildCardText>>,
    mut buttons: Query<&mut Node, (With<RoadRebuildButton>, Without<RoadRebuildCardText>)>,
) {
    let shown = |on: bool| if on { Display::Flex } else { Display::None };
    for (mut text, mut node) in &mut texts {
        if text.0 != rebuild.line {
            text.0.clone_from(&rebuild.line);
        }
        let display = shown(!rebuild.line.is_empty());
        if node.display != display {
            node.display = display;
        }
    }
    for mut node in &mut buttons {
        let display = shown(rebuild.order.is_some());
        if node.display != display {
            node.display = display;
        }
    }
}

/// Orders the rebuild of the fallen bridge on the selected road.
pub fn road_rebuild_button_system(
    buttons: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<RoadRebuildButton>)>,
    rebuild: Res<HudRoadRebuildReport>,
    queue: Option<ResMut<ConstructionPlanQueue>>,
) {
    let (Some(order), Some(mut queue)) = (rebuild.order, queue) else {
        return;
    };
    if buttons.iter().any(|(interaction, state)| ui_button_fired(interaction, state)) {
        order.queue(&mut queue);
    }
}

#[derive(Component)]
pub struct RoadInfoCardRoot;

#[derive(Component)]
pub struct RoadInfoCardText;

#[derive(Component)]
pub struct RoadLampCardText;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadLampCardButton {
    Strip,
    Restore,
    /// Lamps along the whole stretch, or back to the rule.
    WholeRoad,
    /// Only the single lamps, or back to the rule.
    KeyPoints,
    /// The next gap between lamps, then the style's own.
    Gap,
    /// Open / close the style picker.
    PickStyle,
    NightHours,
    Relight,
}

/// Style picker row under the lamp buttons (hidden until "Lamp style" is pressed).
#[derive(Component)]
pub struct RoadLampStylePicker;

/// One style choice in the picker: a drawn lamp with its name, height and spacing.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct RoadLampStyleSwatch(pub String);

fn srgba(c: [f32; 4]) -> Color {
    Color::srgba(c[0], c[1], c[2], c[3])
}

/// Night plate a lamp is drawn on (px).
const LAMP_PLATE: Vec2 = Vec2::new(40.0, 60.0);

/// Draw a lamp kind from the side, as large as the plate allows but never over 6 px per metre.
fn spawn_kind_drawing(plate: &mut ChildSpawnerCommands<'_>, kind: &LampKind, colour: [f32; 4]) {
    const GROUND: f32 = 3.0;
    let reach = kind.parts.iter().map(|p| p.bounds()).fold(0.1_f32, |m, (lo, hi)| m.max(hi.x).max(-lo.x));
    let scale = ((LAMP_PLATE.y - GROUND - 6.0) / kind.height_m().max(0.1)).min((LAMP_PLATE.x - 4.0) * 0.5 / reach).min(6.0);
    let mut rect = |left: f32, bottom: f32, size: Vec2, fill: Color| {
        plate.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                bottom: Val::Px(bottom),
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                ..default()
            },
            BackgroundColor(fill),
        ));
    };
    rect(0.0, 0.0, Vec2::new(LAMP_PLATE.x, GROUND), Color::srgb(0.25, 0.25, 0.27));
    for part in &kind.parts {
        let (lo, hi) = part.bounds();
        let lit = part.finish() == LampFinish::Lit;
        // Thin parts stay visible, the light most of all.
        let size = (Vec2::new(hi.x - lo.x, hi.y - lo.y) * scale).max(Vec2::splat(if lit { 2.0 } else { 1.5 }));
        let left = LAMP_PLATE.x * 0.5 + (lo.x + hi.x) * 0.5 * scale - size.x * 0.5;
        let bottom = GROUND + lo.y * scale;
        if lit {
            let glow = size + Vec2::splat(6.0);
            rect(left - 3.0, bottom - 3.0, glow, srgba([colour[0], colour[1], colour[2], 0.25]));
        }
        let fill = match part.finish() {
            LampFinish::Lit => srgba(colour),
            LampFinish::Concrete => Color::srgb(0.66, 0.65, 0.62),
            LampFinish::Steel | LampFinish::Dark => Color::srgb(0.55, 0.56, 0.58),
        };
        rect(left, bottom, size, fill);
    }
}

/// Spawn one style swatch: a small drawing of the lamp (pole to scale, bulb in its colour).
fn spawn_style_swatch(parent: &mut ChildSpawnerCommands<'_>, kit: &UiKit, style: &StreetLampStyle) {
    // 6 px per metre of pole, so a motorway mast stands visibly taller than a gravel post.
    let pole_px = (style.pole_h_m * 6.0).clamp(18.0, 52.0);
    let bulb_px = (style.bulb_half * 80.0).clamp(4.0, 8.0);
    parent
        .spawn((
            bevy::ui_widgets::Button,
            UiButton::new(UiButtonVariant::Tab),
            RoadLampStyleSwatch(style.id.clone()),
            UiTooltip(format!(
                "{} lamps: {:.1} m posts every {:.0} m, on from {:.0}% night",
                style.label(),
                style.pole_h_m,
                style.spacing_m,
                style.on_from_night * 100.0
            )),
            Node {
                width: Val::Px(62.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(GAP)),
                border: UiRect::all(Val::Px(1.0)),
                row_gap: Val::Px(2.0),
                ..default()
            },
        ))
        .with_children(|sw| {
            // Night-sky plate with the lamp standing on it.
            sw.spawn((
                Node {
                    width: Val::Px(LAMP_PLATE.x),
                    height: Val::Px(LAMP_PLATE.y),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::FlexEnd,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(kit.palette.bevy_bg_deep()),
            ))
            .with_children(|plate| {
                if let Some(kind) = style.kind {
                    spawn_kind_drawing(plate, kind, style.colour);
                    return;
                }
                // Glow, bulb, arm-less post, ground strip.
                plate.spawn((
                    Node { width: Val::Px(bulb_px * 3.0), height: Val::Px(bulb_px * 1.5), ..default() },
                    BackgroundColor(srgba([style.colour[0], style.colour[1], style.colour[2], 0.25])),
                ));
                plate.spawn((
                    Node { width: Val::Px(bulb_px), height: Val::Px(bulb_px), ..default() },
                    BackgroundColor(srgba(style.colour)),
                ));
                plate.spawn((
                    Node { width: Val::Px(2.0), height: Val::Px(pole_px), ..default() },
                    BackgroundColor(Color::srgb(0.55, 0.56, 0.58)),
                ));
                plate.spawn((
                    Node { width: Val::Percent(100.0), height: Val::Px(3.0), ..default() },
                    BackgroundColor(Color::srgb(0.25, 0.25, 0.27)),
                ));
            });
            sw.spawn((UiButtonLabel, Text::new(style.label()), kit.text_font(FONT_SMALL), TextColor(kit.palette.bevy_primary_text())));
            sw.spawn((
                Text::new(format!("{:.0} m · /{:.0} m", style.pole_h_m, style.spacing_m)),
                kit.text_font(FONT_SMALL),
                TextColor(kit.palette.bevy_text_muted()),
            ));
        });
}

/// Spawn / update / despawn the card from [`HudRoadReport`] (same look as the plant info card).
#[allow(clippy::too_many_arguments)]
pub fn sync_road_info_card_system(
    mut commands: Commands,
    report: Res<HudRoadReport>,
    roots: Query<Entity, With<RoadInfoCardRoot>>,
    mut texts: Query<&mut Text, With<RoadInfoCardText>>,
    palette: Option<Res<UiPalette>>,
    mono: Option<Res<CmdUiMonoFont>>,
    placements: Res<crate::gui::hud::panel_drag::HudCardPlacements>,
    styles: Option<Res<StreetLampStyleBook>>,
) {
    if report.0.is_empty() {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    let body = report.0.join("\n");
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != body {
            text.0 = body;
        }
        return;
    }
    let (Some(palette), Some(mono)) = (palette, mono) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    let default_styles = StreetLampStyleBook::default();
    let styles = styles.as_deref().unwrap_or(&default_styles);
    // Movable like every info card; reopens where the player left it.
    let (anchor, drag, right, top) = placements.card("road_card", Vec2::new(12.0, 120.0));
    commands
        .spawn((
            RoadInfoCardRoot,
            anchor,
            drag,
            Node {
                position_type: PositionType::Absolute,
                top,
                right,
                width: Val::Px(300.0),
                padding: UiRect::all(Val::Px(crate::gui::style::UiSpacing::SPACE_SM)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(crate::gui::style::UiSpacing::SPACE_SM),
                border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                border_radius: BorderRadius::all(Val::Px(
                    crate::gui::style::UiSpacing::FRAME_RADIUS,
                )),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            crate::gui::style::FloatingWindowRoot { focused: false },
            ZIndex(950),
        ))
        .with_children(|root| {
            let font = TextFont::from_font_size(11.5).with_font(mono.0.clone());
            root.spawn((
                RoadInfoCardText,
                Text::new(body),
                font.clone(),
                TextColor(palette.bevy_primary_text()),
            ));
            spawn_section_header(root, &kit, "REPAIR");
            root.spawn((
                RoadRepairCardText,
                Text::new(""),
                font.clone(),
                TextColor(palette.bevy_primary_text()),
            ));
            spawn_button(root, &kit, "Repair road", UiButton::new(UiButtonVariant::Normal).disabled(true), RoadRepairButton)
                .insert(UiTooltip("Haul the material and mend the whole broken stretch".into()));
            spawn_button(root, &kit, "Cancel repair", UiButton::new(UiButtonVariant::Normal).disabled(true), RoadRepairCancelButton)
                .insert(UiTooltip("Call the repair off; material at its yard goes back to a depot".into()));
            root.spawn((
                RoadRebuildCardText,
                Text::new(""),
                font.clone(),
                TextColor(palette.bevy_primary_text()),
            ));
            spawn_button(root, &kit, "Rebuild bridge", UiButton::new(UiButtonVariant::Normal), RoadRebuildButton)
                .insert(UiTooltip("Lay the road over the fallen bridge again; the material is hauled".into()));
            spawn_section_header(root, &kit, "STREET LAMPS");
            root.spawn((
                RoadLampCardText,
                Text::new(""),
                font.clone(),
                TextColor(palette.bevy_primary_text()),
            ));
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(GAP),
                row_gap: Val::Px(GAP),
                ..default()
            })
            .with_children(|row| {
                for (label, which, tip) in [
                    ("Whole road", RoadLampCardButton::WholeRoad, "Light this stretch along its length, also in the country (toggle)"),
                    ("Key points", RoadLampCardButton::KeyPoints, "Lamps only at junctions, crossings, bridges and drives (toggle)"),
                    ("Gap", RoadLampCardButton::Gap, "Change the distance between lamps"),
                    ("Lamp style…", RoadLampCardButton::PickStyle, "Choose how this stretch's lamps look"),
                    ("Night hours", RoadLampCardButton::NightHours, "Light only 18:00–06:00 (toggle)"),
                    ("Strip", RoadLampCardButton::Strip, "Remove the lamps from this stretch"),
                    ("Restore", RoadLampCardButton::Restore, "Put stripped or punched lamps back"),
                    ("Relight", RoadLampCardButton::Relight, "Relight burnt-out posts after a rebuild"),
                ] {
                    spawn_button(row, &kit, label, UiButton::new(UiButtonVariant::Normal).disabled(true), which)
                        .insert(UiTooltip(tip.into()));
                }
            });
            root.spawn((
                RoadLampStylePicker,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(GAP),
                    row_gap: Val::Px(GAP),
                    ..default()
                },
            ))
            .with_children(|picker| {
                for style in styles.ordered() {
                    spawn_style_swatch(picker, &kit, style);
                }
            });
        });
}

/// Keep the lamp line on the road card in step with [`HudRoadLampReport`].
pub fn sync_road_lamp_card_text_system(
    lamps: Res<HudRoadLampReport>,
    mut texts: Query<&mut Text, With<RoadLampCardText>>,
) {
    if let Some(mut text) = texts.iter_mut().next() {
        if text.0 != lamps.line {
            text.0 = lamps.line.clone();
        }
    }
}

/// Lamp button / swatch states from [`HudRoadLampReport`]: disabled without a lamp run, the
/// current style and the night-hours toggle shown selected, the style button lit while the picker
/// is open.
pub fn sync_road_lamp_controls_system(
    lamps: Res<HudRoadLampReport>,
    mut pickers: Query<&mut Node, With<RoadLampStylePicker>>,
    mut buttons: Query<(&RoadLampCardButton, &mut UiButton), Without<RoadLampStyleSwatch>>,
    mut swatches: Query<(&RoadLampStyleSwatch, &mut UiButton), Without<RoadLampCardButton>>,
) {
    let none = lamps.edge.is_none();
    let unavailable = none || lamps.removed;
    let mut open = false;
    for mut picker in &mut pickers {
        if unavailable && picker.display != Display::None {
            picker.display = Display::None;
        }
        open |= picker.display != Display::None;
    }
    for (which, mut b) in &mut buttons {
        let (selected, disabled) = match which {
            RoadLampCardButton::WholeRoad => (lamps.coverage == Some(RoadLampCoverage::Full), unavailable),
            RoadLampCardButton::KeyPoints => (lamps.coverage == Some(RoadLampCoverage::KeyPoints), unavailable),
            RoadLampCardButton::Gap => (lamps.gap_m.is_some(), unavailable || !lamps.street),
            RoadLampCardButton::PickStyle => (open, none || lamps.removed),
            RoadLampCardButton::NightHours => (lamps.night_hours, none || lamps.removed),
            RoadLampCardButton::Strip => (false, none || lamps.removed),
            RoadLampCardButton::Restore => (false, none),
            RoadLampCardButton::Relight => (false, none || lamps.removed),
        };
        b.set(selected, disabled);
    }
    for (swatch, mut b) in &mut swatches {
        b.set(lamps.style.as_deref() == Some(swatch.0.as_str()), unavailable);
    }
}

/// Road-card lamp strokes and the style picker. Presentation only: strokes go to the lamp stroke
/// queue, never to sim; the picker is this card's own layout.
pub fn road_lamp_card_button_system(
    buttons: Query<(&DeprecatedInteraction, &RoadLampCardButton, &UiButton), Changed<DeprecatedInteraction>>,
    swatches: Query<(&DeprecatedInteraction, &RoadLampStyleSwatch, &UiButton), Changed<DeprecatedInteraction>>,
    mut pickers: Query<&mut Node, With<RoadLampStylePicker>>,
    lamps: Res<HudRoadLampReport>,
    mut queue: Option<ResMut<StreetLampStrokeQueue>>,
) {
    let (Some(edge), Some(queue)) = (lamps.edge, queue.as_mut()) else {
        return;
    };
    let mut set_picker = |open: bool| {
        for mut n in &mut pickers {
            let d = if open { Display::Flex } else { Display::None };
            if n.display != d {
                n.display = d;
            }
        }
    };
    for (interaction, which, state) in &buttons {
        if !ui_button_fired(interaction, state) {
            continue;
        }
        let toggle = |coverage| StreetLampStroke::SetCoverage { edge, coverage: Some(coverage).filter(|c| lamps.coverage != Some(*c)) };
        match which {
            RoadLampCardButton::WholeRoad => queue.push(toggle(RoadLampCoverage::Full)),
            RoadLampCardButton::KeyPoints => queue.push(toggle(RoadLampCoverage::KeyPoints)),
            RoadLampCardButton::Gap => {
                let spacing_m = road_lamp_rules().next_gap(lamps.gap_m).map(f32::from);
                queue.push(StreetLampStroke::SetSpacing { edge, spacing_m });
            }
            RoadLampCardButton::Strip => queue.push(StreetLampStroke::RemoveRun { edge }),
            RoadLampCardButton::Restore => queue.push(StreetLampStroke::RestoreRun { edge }),
            RoadLampCardButton::PickStyle => {
                let open = state.selected;
                set_picker(!open);
            }
            RoadLampCardButton::NightHours => {
                let hours = if lamps.night_hours { None } else { Some((18, 6)) };
                queue.push(StreetLampStroke::SetHours { edge, hours });
            }
            RoadLampCardButton::Relight => queue.push(StreetLampStroke::Relight { edge }),
        }
    }
    for (interaction, swatch, state) in &swatches {
        if !lamps.removed && ui_button_fired(interaction, state) {
            queue.push(StreetLampStroke::SetStyle { edge, style: swatch.0.clone() });
            set_picker(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::bridges::{bridge_for_run, WetRun};
    use crate::construction::corridor_network::CorridorKind;
    use crate::construction::corridor_works::register_corridor_works_system;

    const KIND: CorridorKind = CorridorKind::Road { tier: RoadTier::Paved, lanes: 2 };

    #[test]
    fn stripping_an_open_lamp_run_closes_the_picker_and_keeps_restore_available() {
        let mut app = App::new();
        app.insert_resource(HudRoadLampReport { edge: Some(7), removed: true, ..default() })
            .add_systems(Update, sync_road_lamp_controls_system);
        let picker = app.world_mut().spawn((RoadLampStylePicker, Node { display: Display::Flex, ..default() })).id();
        let button = || UiButton::new(UiButtonVariant::Normal);
        let swatch = app.world_mut().spawn((RoadLampStyleSwatch("test".into()), button())).id();
        let restore = app.world_mut().spawn((RoadLampCardButton::Restore, button())).id();
        app.update();
        assert_eq!(app.world().get::<Node>(picker).unwrap().display, Display::None);
        assert!(app.world().get::<UiButton>(swatch).unwrap().disabled);
        assert!(!app.world().get::<UiButton>(restore).unwrap().disabled);
        app.world_mut().resource_mut::<HudRoadLampReport>().removed = false;
        app.update();
        assert!(!app.world().get::<UiButton>(swatch).unwrap().disabled);
        assert_eq!(app.world().get::<Node>(picker).unwrap().display, Display::None);
    }

    /// A paved road of `owner` along z 10 with a bridge over x 13.5 → 27, its card open on the deck.
    fn card(owner: u8, fallen: bool) -> App {
        let t = |x| BuildSiteTile { x, z: 10 };
        let mut net = CorridorNetwork::default();
        let road = net.add_segment(KIND, t(0), t(40)).expect("road");
        net.mark_charged(road, owner);
        net.finish_works(road);
        let on_deck = net.segments[0].spans().find(|(a, b)| a.x <= 20 && b.x >= 20).expect("span");
        let run = WetRun { a: Vec2::new(13.5, 10.5), b: Vec2::new(27.0, 10.5), top_m: 0.0, depth_m: 3.0, current_mps: 1.0 };
        let mut bridge = bridge_for_run(road, &KIND, run, 5.0, None);
        bridge.sections[0].fallen = fallen;
        let mut book = BridgeBook::default();
        book.bridges.push(bridge);
        let tile = |t: BuildSiteTile| IVec2::new(t.x as i32, t.z as i32);
        let mut app = App::new();
        app.insert_resource(net)
            .insert_resource(book)
            .insert_resource(HudRoadFocus { segment: Some((tile(on_deck.0), tile(on_deck.1))) })
            .init_resource::<ConstructionPlanQueue>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<HudRoadRebuildReport>()
            .add_systems(Update, (sync_road_rebuild_report_system, road_rebuild_button_system).chain());
        app.update();
        app
    }

    fn press(app: &mut App) {
        app.world_mut().spawn((RoadRebuildButton, UiButton::new(UiButtonVariant::Normal), DeprecatedInteraction::Pressed));
        app.update();
    }

    #[test]
    fn the_price_shown_is_the_bill_of_the_order() {
        let app = card(OwnerId::PLAYER.0, true);
        let shown = app.world().resource::<HudRoadRebuildReport>().clone();
        let order = shown.order.expect("button");
        let mut net = app.world().resource::<CorridorNetwork>().clone();
        let line = net.add_segment(KIND, order.a, order.b).expect("laid over");
        net.mark_charged(line, 0);
        let book = app.world().resource::<BridgeBook>().clone();
        let mut built = App::new();
        built.insert_resource(net)
            .insert_resource(book)
            .init_resource::<CorridorWorksBook>()
            .add_systems(Update, register_corridor_works_system);
        built.update();
        let bill: Vec<(String, u32)> = built.world().resource::<CorridorWorksBook>().works[&line]
            .bill
            .iter()
            .map(|m| (m.cargo.clone(), m.needed as u32))
            .collect();
        assert!(shown.line.contains(&bill_text(&bill)), "{} / {bill:?}", shown.line);
        assert!(bill.iter().any(|(cargo, _)| cargo == "Concrete" || cargo == "Steel" || cargo == "Timber"), "{bill:?}");
    }

    #[test]
    fn a_second_click_orders_nothing() {
        let mut app = card(OwnerId::PLAYER.0, true);
        press(&mut app);
        press(&mut app);
        assert_eq!(app.world().resource::<ConstructionPlanQueue>().plans.len(), 1);
        let report = app.world().resource::<HudRoadRebuildReport>();
        assert!(report.order.is_none() && report.line.contains("ordered"), "{}", report.line);
    }

    #[test]
    fn an_intact_bridge_or_another_sides_bridge_has_no_button() {
        for app in [card(OwnerId::PLAYER.0, false), card(1, true)] {
            assert_eq!(*app.world().resource::<HudRoadRebuildReport>(), HudRoadRebuildReport::default());
        }
    }
}
