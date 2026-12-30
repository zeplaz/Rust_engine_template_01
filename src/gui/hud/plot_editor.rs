//! Plot editor for a selected Studio site. The panel sends requests. Construction owns the order.
//! Appearance, paid refit and additive equipment stay separate actions.

use crate::gui::style::widgets::{button_node, UiButton, UiButtonLabel, UiButtonVariant};
use super::simulation_pointer_gate::PointerGateSet;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::{Activate, Button};

use crate::ai::faction::LocalPlayerOwner;
use crate::construction::studio_equipment_blast::unplaced_bay_point;
use crate::construction::{
    BuildingDefinitionRegistry, PlotPlacementPreview, SiteAdditionBook, SiteAdditionQueue,
    SiteAdditionRequest, SiteEquipmentAdditions, SiteUpgradeBook, addition_problem,
    addition_revision_problem, installed_capacity, site_instances,
};
use crate::construction::studio_equipment_blast::placed_bay_rect;
use crate::economy::resource_flow::ResourceFlowNode;
use crate::strategic::SitePackagePin;
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::plugin::FactionSlot;
use crate::gui::hud::simulation_pointer_gate::SimulationMapPointerGate;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::strategic::{ConstructionSite, PlannedSite};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotEditorMode {
    #[default]
    Closed,
    Edit,
    Compare,
    Position,
    Confirm,
}

#[derive(Resource, Debug, Default)]
pub struct PlotEditorState {
    pub site: Option<Entity>,
    pub mode: PlotEditorMode,
    pub piece: Option<String>,
    pub compare: Option<String>,
    pub bay: Option<(u32, u32)>,
    pub hover: Option<(u32, u32)>,
    pub turn: u8,
    generation: u32,
    revision: u32,
    page: usize,
    awaiting: bool,
    switch_to: Option<Entity>,
    lost: bool,
    refit_busy: bool,
    pub note: String,
    forecast: String,
}

impl PlotEditorState {
    #[must_use]
    pub fn holds_map_pick(&self) -> bool {
        matches!(self.mode, PlotEditorMode::Position | PlotEditorMode::Confirm)
    }
}

#[derive(Component)]
pub struct PlotEditorRoot {
    site: Entity,
    mode: PlotEditorMode,
    body: String,
    pieces: Vec<String>,
    busy: bool,
    page: usize,
    switching: bool,
    awaiting: bool,
}

#[derive(Component, Clone)]
struct PlotEditorButton(PlotEditorAction);

#[derive(Clone)]
enum PlotEditorAction {
    Close,
    Pick(String),
    Compare(String),
    Turn,
    Order,
    CancelOrder,
    Page(usize),
    Stay,
    Discard,
}

#[derive(Component)]
struct PlotEditorBody;

#[derive(Component)]
pub(crate) struct EditPlotButton {
    pub site: Entity,
    label: &'static str,
}

/// What the focused card may offer. Active works stay reachable even when a new addition cannot start.
#[must_use]
pub fn plot_entry_label(
    built: bool,
    owned: bool,
    mask_ready: bool,
    kit_ready: bool,
    works_active: bool,
) -> Option<&'static str> {
    if !built || !owned {
        return None;
    }
    if works_active {
        return Some("Plot works");
    }
    (mask_ready && kit_ready).then_some("Edit plot")
}

#[derive(bevy::ecs::system::SystemParam)]
struct PlotEntryReads<'w> {
    registry: Option<Res<'w, BuildingDefinitionRegistry>>,
    player: Option<Res<'w, LocalPlayerOwner>>,
    book: Option<Res<'w, SiteAdditionBook>>,
}

/// Keep one plot entry on the focused site card.
fn sync_edit_plot_button_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    sites: Query<(&ConstructionSite, Option<&BuildingDefinitionRef>)>,
    cards: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    buttons: Query<(Entity, &EditPlotButton)>,
    palette: Option<Res<UiPalette>>,
    mono: Option<Res<CmdUiMonoFont>>,
    reads: PlotEntryReads,
) {
    let player = reads.player.and_then(|p| p.0);
    let offer = focus.tracked_entity.and_then(|entity| {
        let (site, def) = sites.get(entity).ok()?;
        let catalog = def.map(|d| d.catalog_id.as_str()).unwrap_or("");
        let mask_ready = reads
            .registry
            .as_ref()
            .is_some_and(|registry| !registry.expansion_mask(catalog).is_empty());
        let kit_ready = reads
            .registry
            .as_ref()
            .is_some_and(|registry| !compatible_pieces(registry, catalog).is_empty());
        let works = reads.book.as_ref().is_some_and(|book| book.busy_on(entity));
        let label = plot_entry_label(
            site.phase.is_built(),
            player == Some(site.owner),
            mask_ready,
            kit_ready,
            works,
        )?;
        Some((entity, label))
    });
    let mut have = false;
    for (entity, button) in &buttons {
        if offer == Some((button.site, button.label)) {
            have = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    let (Some((site, label)), Some(card), Some(palette), Some(mono)) =
        (offer, cards.iter().next(), palette, mono)
    else {
        return;
    };
    if have {
        return;
    }
    commands.entity(card).with_children(|card| {
        card.spawn((
            Button,
            UiButton::new(UiButtonVariant::Normal),
            EditPlotButton { site, label },
            button_node(),
            BackgroundColor(palette.bevy_border_subtle()),
            FocusPolicy::Block,
        ))
        .observe(open_plot_editor)
        .with_children(|button| {
            button.spawn((
                UiButtonLabel, Text::new(label),
                TextFont::from_font_size(11.5).with_font(mono.0.clone()),
                TextColor(palette.bevy_primary_text()),
            ));
        });
    });
}

fn open_plot_editor(
    event: On<Activate>,
    buttons: Query<&EditPlotButton>,
    mut editor: ResMut<PlotEditorState>,
    pins: Query<&SitePackagePin>,
) {
    let Ok(button) = buttons.get(event.entity) else {
        return;
    };
    editor.site = Some(button.site);
    editor.mode = PlotEditorMode::Edit;
    editor.piece = None;
    editor.compare = None;
    editor.bay = None;
    editor.hover = None;
    editor.turn = 0;
    editor.page = 0;
    editor.awaiting = false;
    editor.switch_to = None;
    editor.lost = false;
    editor.revision = pins.get(button.site).map(|pin| pin.package_revision).unwrap_or(0);
    editor.note = "Choose a piece for the expansion yard. The lot outside the yard stays protected.".into();
}

fn compatible_pieces(registry: &BuildingDefinitionRegistry, catalog_id: &str) -> Vec<String> {
    let base = crate::construction::building_definitions::studio_package_id(catalog_id);
    let catalog = registry
        .get(catalog_id)
        .map(|d| d.base_catalog_id.as_str())
        .unwrap_or(base);
    let Some(stages) = registry.equipment_specs().kit_stages(catalog) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = stages
        .required
        .iter()
        .chain(&stages.optional)
        .flat_map(|(_, pieces)| pieces.iter().cloned())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

pub fn plot_editor_escape_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut editor: ResMut<PlotEditorState>,
) {
    if !keys.just_pressed(KeyCode::Escape) || editor.mode == PlotEditorMode::Closed {
        return;
    }
    back(&mut editor);
}

fn back(editor: &mut PlotEditorState) {
    match editor.mode {
        PlotEditorMode::Confirm => {
            if editor.awaiting {
                editor.mode = PlotEditorMode::Edit;
                editor.note = "Order stays with works. Back only closed the review.".into();
                return;
            }
            editor.mode = PlotEditorMode::Position;
            editor.bay = None;
            editor.note = "Choose another position.".into();
        }
        PlotEditorMode::Position => {
            editor.mode = PlotEditorMode::Edit;
            editor.bay = None;
            editor.hover = None;
            editor.note = "Placement cancelled. No order was sent.".into();
        }
        PlotEditorMode::Compare => {
            editor.compare = None;
            editor.mode = PlotEditorMode::Edit;
            editor.note = "Choose a piece for the expansion yard.".into();
        }
        PlotEditorMode::Edit => {
            editor.mode = PlotEditorMode::Closed;
            editor.site = None;
            editor.lost = false;
            editor.switch_to = None;
        }
        PlotEditorMode::Closed => {}
    }
}

fn picked_bay(
    hit: Vec2,
    origin: Vec2,
    placed_tiles: Vec2,
    turns: u8,
    mirror: bool,
) -> Option<(u32, u32)> {
    let local = hit - origin;
    if !local.cmpge(Vec2::ZERO).all() || !local.cmplt(placed_tiles).all() {
        return None;
    }
    let size = if turns % 2 == 1 {
        Vec2::new(placed_tiles.y, placed_tiles.x)
    } else {
        placed_tiles
    } * 4.0;
    // Transform the centre of the selected bay so a mirrored edge stays inside its cell.
    let centre = (local * 4.0).floor() + Vec2::splat(0.5);
    let bay = unplaced_bay_point(size, turns, mirror, centre * (TILE_METRES_GAMEPLAY / 4.0));
    Some((bay.x.floor() as u32, bay.y.floor() as u32))
}

fn plot_editor_map_click_system(
    buttons: Res<ButtonInput<MouseButton>>,
    gate: Res<SimulationMapPointerGate>,
    mut editor: ResMut<PlotEditorState>,
    sites: Query<&PlannedSite>,
    authority: Option<Res<crate::render::view_runtime::ViewProjectionAuthority>>,
    desired: Res<crate::gui::MapCameraDesiredRes>,
    viewport: Res<crate::gui::SimulationMapViewport>,
    params: Res<crate::terrain::generation::world_generator_enhanced::WorldGenParams>,
) {
    if !matches!(editor.mode, PlotEditorMode::Position | PlotEditorMode::Confirm)
        || !gate.cursor_known
        || !gate.in_play_area
        || gate.chrome_blocks
        || gate.egui_blocks
    {
        return;
    }
    let lock = editor.mode == PlotEditorMode::Position && buttons.just_pressed(MouseButton::Left);
    if editor.mode == PlotEditorMode::Confirm && !lock {
        return;
    }
    let Some(site) = editor.site else { return };
    let Ok(planned) = sites.get(site) else { return };
    let Some(hit) = gate.pixel_world_pick().unwrap_or_else(|| {
        crate::construction::ConstructionMapProjection::resolve(
            authority.as_deref(),
            &desired,
            &viewport,
            &params,
        )
        .cursor_world_xy(gate.cursor)
    }) else {
        return;
    };
    let origin = Vec2::new(planned.origin.x as f32, planned.origin.z as f32);
    let tiles = Vec2::new(
        planned.footprint.width as f32,
        planned.footprint.depth as f32,
    );
    let mirror = planned.placement.as_ref().is_some_and(|p| p.mirror_x);
    let Some((x, y)) = picked_bay(hit, origin, tiles, planned.rotation_quarter_turns(), mirror)
    else {
        if lock {
            editor.note = "Choose a position inside the selected plot.".into();
        } else {
            editor.hover = None;
        }
        return;
    };
    if lock {
        editor.bay = Some((x, y));
        editor.hover = Some((x, y));
        editor.mode = PlotEditorMode::Confirm;
        editor.note = format!("Position locked at bay {x}, {y}.");
    } else if editor.mode == PlotEditorMode::Position {
        editor.hover = Some((x, y));
    }
}

fn plot_editor_button_system(
    event: On<Activate>,
    buttons: Query<&PlotEditorButton>,
    mut editor: ResMut<PlotEditorState>,
    mut queue: ResMut<SiteAdditionQueue>,
    player: Option<Res<LocalPlayerOwner>>,
    owners: Query<&FactionSlot>,
    sites: Query<(&ConstructionSite, Option<&SiteEquipmentAdditions>, Option<&SitePackagePin>)>,
    mut focus: ResMut<HudLogisticsFocus>,
) {
    let Ok(button) = buttons.get(event.entity) else {
        return;
    };
    match &button.0 {
        PlotEditorAction::Close => back(&mut editor),
        PlotEditorAction::Stay => {
            if let Some(site) = editor.site {
                focus.tracked_entity = Some(site);
            }
            editor.switch_to = None;
            editor.note = "Draft stays on this site.".into();
        }
        PlotEditorAction::Discard => {
            *editor = PlotEditorState::default();
        }
        PlotEditorAction::Page(page) => editor.page = *page,
        PlotEditorAction::Pick(piece) => {
            let Some(site) = editor.site else { return };
            let Ok((_, added, pin)) = sites.get(site) else {
                return;
            };
            editor.generation = added.map_or(0, |a| a.next_seq);
            editor.revision = pin.map(|p| p.package_revision).unwrap_or(editor.revision);
            editor.bay = None;
            editor.piece = Some(piece.clone());
            editor.mode = PlotEditorMode::Position;
            editor.note = format!(
                "Click the expansion yard to place {piece}. Right now the ghost is only a preview."
            );
        }
        PlotEditorAction::Compare(piece) => {
            if editor.piece.is_none() {
                editor.piece = Some(piece.clone());
                editor.note = "Choose a second piece to compare.".into();
            } else {
                editor.compare = Some(piece.clone());
                editor.note = "Choose a piece to position.".into();
            }
            editor.bay = None;
            editor.mode = PlotEditorMode::Compare;
        }
        PlotEditorAction::Turn => editor.turn = (editor.turn + 1) % 4,
        PlotEditorAction::CancelOrder => {
            if let Some(site) = editor.site {
                let Some(owner) = player.and_then(|p| p.0) else {
                    return;
                };
                if !sites.get(site).is_ok_and(|(s, ..)| s.owner == owner) {
                    return;
                }
                queue.cancel.push((site, owner));
                editor.note = "Cancellation requested.".into();
            }
        }
        PlotEditorAction::Order => {
            let (Some(site), Some(piece), Some((x, y))) =
                (editor.site, editor.piece.clone(), editor.bay)
            else {
                editor.note = "Place the piece before ordering works.".into();
                return;
            };
            let Some(owner) = player.and_then(|p| p.0) else {
                return;
            };
            if editor.awaiting {
                return;
            }
            if !sites.get(site).is_ok_and(|(s, ..)| s.owner == owner) {
                editor.note = "This site belongs to another faction.".into();
                return;
            }
            let pinned = sites.get(site).ok().and_then(|(_, _, pin)| pin.map(|p| p.package_revision));
            if let Some(reason) = addition_revision_problem(pinned, editor.revision) {
                editor.note = reason;
                return;
            }
            queue.push(SiteAdditionRequest {
                request_id: 0,
                site,
                piece_id: piece,
                x,
                y,
                turn: editor.turn,
                owner_slot: owners.get(owner).map_or(0, |s| s.0),
                layout_generation: editor.generation,
                package_revision: editor.revision,
            });
            editor.awaiting = true;
            editor.note =
                "Order sent. Output stays unchanged until the piece is commissioned.".into();
        }
    }
}

pub fn sync_plot_editor_system(
    mut commands: Commands,
    mut editor: ResMut<PlotEditorState>,
    focus: Res<HudLogisticsFocus>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    book: Option<Res<SiteAdditionBook>>,
    sites: Query<(
        &ConstructionSite,
        Option<&BuildingDefinitionRef>,
        Option<&SiteEquipmentAdditions>,
    )>,
    mut roots: Query<(Entity, &mut PlotEditorRoot)>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
) {
    if editor.mode != PlotEditorMode::Closed && editor.site.is_some_and(|site| sites.get(site).is_err()) {
        editor.lost = true;
        editor.bay = None;
        editor.hover = None;
        editor.piece = None;
        editor.note = "The site is gone. The placement was dropped.".into();
    }
    if editor.mode != PlotEditorMode::Closed
        && !editor.lost
        && editor.site != focus.tracked_entity
        && (editor.piece.is_some() || editor.bay.is_some() || editor.awaiting)
    {
        editor.switch_to = focus.tracked_entity;
        editor.note = "Another site is selected. Discard this draft or stay.".into();
    }
    if editor.mode == PlotEditorMode::Closed
        || (!editor.lost && editor.site != focus.tracked_entity && editor.switch_to.is_none())
        || (registry.is_none() && !editor.lost)
    {
        if editor.mode != PlotEditorMode::Closed && !editor.lost {
            *editor = PlotEditorState::default();
        }
        if editor.mode == PlotEditorMode::Closed || (!editor.lost && editor.switch_to.is_none() && editor.site != focus.tracked_entity) {
            for (entity, _) in &roots {
                commands.entity(entity).despawn();
            }
            if editor.mode != PlotEditorMode::Closed {
                *editor = PlotEditorState::default();
            }
            return;
        }
    }
    if editor.lost {
        let body = editor.note.clone();
        if roots.iter().any(|(_, root)| root.body == body && root.site == Entity::PLACEHOLDER) {
            return;
        }
        for (entity, _) in &roots {
            commands.entity(entity).despawn();
        }
        let (Some(palette), Some(mono)) = style else { return };
        spawn_plot_panel(
            &mut commands,
            &palette,
            &mono,
            Entity::PLACEHOLDER,
            0,
            PlotEditorMode::Edit,
            body,
            Vec::new(),
            false,
            false,
            false,
            false,
            false,
        );
        return;
    }
    let Some(site) = editor.site else { return };
    let Ok((construction, def, added)) = sites.get(site) else {
        return;
    };
    let Some(registry) = registry else { return };
    let catalog = def.map(|d| d.catalog_id.as_str()).unwrap_or("");
    let mask = registry.expansion_mask(catalog);
    let pieces = compatible_pieces(&registry, catalog);
    let mut lines = vec![
        format!(
            "Plot editor · {}",
            construction
                .phase
                .is_built()
                .then_some("built")
                .unwrap_or("not built")
        ),
        editor.note.clone(),
    ];
    if mask.is_empty() {
        lines.push("This design has no expansion yard, so equipment cannot be added.".into());
    } else {
        lines.push(format!("Expansion yard: {} rectangle(s).", mask.len()));
    }
    if let Some(piece) = &editor.piece {
        let specs = registry.equipment_specs();
        if let (Some(n), Some(spec)) = (specs.numbers(piece), specs.pieces.get(piece)) {
            let (width, depth) = spec.footprint(editor.turn);
            let seconds = crate::construction::addition_build_seconds(specs, piece);
            let rate = n
                .rated_capacity_per_tick
                .map_or("Unavailable".into(), |r| format!("{r:.2} / tick"));
            lines.push(format!(
                "{piece}: {width} × {depth} bays, build {seconds:.0} s after delivery, cost {}, labour {}, rate {rate}, {} workers, {:.0} MW",
                n.install_cost, n.install_labour, n.workers_required, n.power_draw
            ));
        }
        if let (Some(other), Some(n), Some(m)) = (
            editor.compare.as_ref(),
            specs.numbers(piece),
            editor.compare.as_ref().and_then(|id| specs.numbers(id)),
        ) {
            lines.push(format!(
                "Compare {other}: cost {} vs {}, rate {} vs {}",
                m.install_cost,
                n.install_cost,
                m.rated_capacity_per_tick
                    .map_or("Unavailable".into(), |r| format!("{r:.2}")),
                n.rated_capacity_per_tick
                    .map_or("Unavailable".into(), |r| format!("{r:.2}")),
            ));
        }
        if !editor.forecast.is_empty() {
            lines.push(editor.forecast.clone());
        }
        if let Some(spec) = specs.pieces.get(piece) {
            lines.push(format!(
                "Ports: {}. Access and aisles stay with the pinned lot.",
                spec.ports.len()
            ));
        }
    }
    let blocked = editor
        .piece
        .as_ref()
        .zip(editor.bay)
        .and_then(|(piece, (x, y))| {
            let design = registry.equipment_instances(catalog);
            let occupied = site_instances(design, added);
            let (w, d) = registry
                .get(catalog)
                .map(|def| {
                    (
                        def.footprint.width.saturating_mul(4),
                        def.footprint.depth.saturating_mul(4),
                    )
                })
                .unwrap_or((0, 0));
            addition_problem(
                mask,
                w,
                d,
                registry.equipment_specs(),
                &occupied,
                &[],
                piece,
                x,
                y,
                editor.turn,
            )
        });
    if editor.mode == PlotEditorMode::Confirm {
        if let Some(reason) = &blocked {
            lines.push(format!("Blocked: {reason}"));
        } else {
            lines.push("Placement is clear. Order works to start delivery.".into());
        }
    }
    if let Some(works) = book.as_ref().and_then(|b| b.works_on(site)) {
        let state = if works.waiting && !works.supplied {
            works.shortage.as_str()
        } else if works.supplied {
            "Building"
        } else {
            "In transit"
        };
        lines.push(format!("Works: {state} · {}", works.piece_id));
    }
    if let Some(reason) = book
        .as_ref()
        .and_then(|b| b.last_refusal.as_ref())
        .filter(|(e, _)| *e == site)
    {
        lines.push(format!("Refused: {}", reason.1));
        if editor.awaiting {
            editor.awaiting = false;
            editor.note = format!("Refused: {}. Position kept.", reason.1);
        }
    }
    if editor.awaiting && book.as_ref().is_some_and(|b| b.busy_on(site)) {
        editor.awaiting = false;
        editor.mode = PlotEditorMode::Edit;
        editor.bay = None;
        editor.hover = None;
    }
    if editor.switch_to.is_some() {
        lines.push("Discard the draft or stay on this site.".into());
    }

    let body = lines.join("\n");
    let busy = book.as_ref().is_some_and(|b| b.busy_on(site)) || editor.refit_busy;
    let switching = editor.switch_to.is_some();
    if let Some((_, mut root)) = roots.iter_mut().find(|(_, root)| {
        root.site == site
            && root.page == editor.page
            && root.mode == editor.mode
            && root.pieces == pieces
            && root.busy == busy
            && root.switching == switching
            && root.awaiting == editor.awaiting
    }) {
        root.body = body;
        return;
    }
    for (entity, _) in &roots {
        commands.entity(entity).despawn();
    }
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    spawn_plot_panel(
        &mut commands,
        &palette,
        &mono,
        site,
        editor.page,
        editor.mode,
        body,
        pieces,
        busy,
        switching,
        editor.awaiting,
        !busy && !mask.is_empty() && construction.phase.is_built() && !switching,
        blocked.is_none() && !editor.awaiting,
    );
}

fn spawn_plot_panel(
    commands: &mut Commands,
    palette: &UiPalette,
    mono: &CmdUiMonoFont,
    site: Entity,
    page: usize,
    mode: PlotEditorMode,
    body: String,
    pieces: Vec<String>,
    busy: bool,
    switching: bool,
    awaiting: bool,
    show_pieces: bool,
    order_ready: bool,
) {
    commands
        .spawn((
            PlotEditorRoot {
                site,
                page,
                mode,
                body: body.clone(),
                pieces: pieces.clone(),
                busy,
                switching,
                awaiting,
            },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(96.0),
                top: Val::Px(120.0),
                width: Val::Px(360.0),
                max_height: Val::Px(520.0),
                overflow: Overflow::scroll_y(),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(8.0)),
                row_gap: Val::Px(4.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            FocusPolicy::Block,
        ))
        .with_children(|root| {
            root.spawn((
                PlotEditorBody,
                Text::new(body),
                TextFont::from_font_size(12.0).with_font(mono.0.clone()),
                TextColor(palette.bevy_primary_text()),
            ));
            if switching {
                spawn_plot_button(root, palette, mono, "Stay", PlotEditorAction::Stay);
                spawn_plot_button(root, palette, mono, "Discard", PlotEditorAction::Discard);
            }
            if show_pieces {
                const PAGE_SIZE: usize = 3;
                let start = page * PAGE_SIZE;
                if page > 0 {
                    spawn_plot_button(root, palette, mono, "Previous pieces", PlotEditorAction::Page(page - 1));
                }
                for piece in pieces.iter().skip(start).take(PAGE_SIZE) {
                    spawn_plot_button(root, palette, mono, piece, PlotEditorAction::Pick(piece.clone()));
                    spawn_plot_button(
                        root,
                        palette,
                        mono,
                        &format!("Compare {piece}"),
                        PlotEditorAction::Compare(piece.clone()),
                    );
                }
                if start + PAGE_SIZE < pieces.len() {
                    spawn_plot_button(root, palette, mono, "More pieces", PlotEditorAction::Page(page + 1));
                }
                if mode == PlotEditorMode::Confirm {
                    spawn_plot_button(root, palette, mono, "Turn", PlotEditorAction::Turn);
                    if order_ready {
                        spawn_plot_button(root, palette, mono, "Order works", PlotEditorAction::Order);
                    }
                }
            }
            if busy {
                spawn_plot_button(root, palette, mono, "Cancel works", PlotEditorAction::CancelOrder);
            }
            spawn_plot_button(root, palette, mono, "Back", PlotEditorAction::Close);
        });
}

fn refresh_plot_editor_text_system(
    roots: Query<(&PlotEditorRoot, &Children)>,
    mut texts: Query<&mut Text, With<PlotEditorBody>>,
) {
    for (root, children) in &roots {
        for child in children.iter() {
            if let Ok(mut text) = texts.get_mut(child) {
                if text.0 != root.body {
                    text.0 = root.body.clone();
                }
            }
        }
    }
}

fn forecast_plot_addition_system(
    mut editor: ResMut<PlotEditorState>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    upgrades: Option<Res<SiteUpgradeBook>>,
    sites: Query<(
        Option<&BuildingDefinitionRef>,
        Option<&SiteEquipmentAdditions>,
        Option<&ResourceFlowNode>,
    )>,
) {
    let Some(site) = editor.site else {
        editor.forecast.clear();
        return;
    };
    let Some(registry) = registry else { return };
    let Ok((def, added, node)) = sites.get(site) else { return };
    let catalog = def.map(|d| d.catalog_id.as_str()).unwrap_or("");
    let mut lines = Vec::new();
    editor.refit_busy = upgrades.as_ref().is_some_and(|u| u.busy_on(site));
    if editor.refit_busy {
        lines.push("A refit is already under way. Finish or remove it before adding equipment.".into());
    }
    if let Some(piece) = editor.piece.clone() {
        let design = registry.equipment_instances(catalog);
        let mut pieces = site_instances(design, added);
        let before = installed_capacity(registry.equipment_specs(), catalog, &pieces);
        pieces.push(crate::construction::studio_equipment_state::StudioEquipmentInstance {
            instance_id: "preview".into(),
            piece_id: piece,
            x: 0,
            y: 0,
            turn: editor.turn,
        });
        let after = installed_capacity(registry.equipment_specs(), catalog, &pieces);
        let oil = node.and_then(|node| {
            node.inventory
                .get(&crate::entities::types::p_enumz::ResourceType::Oil)
                .copied()
        });
        lines.push(match (before, after, oil) {
            (Some(before), Some(after), Some(oil)) if oil <= 0.0 => format!(
                "Predicted gain 0. Feed is exhausted. Rated capacity {before:.2} → {after:.2} / tick."
            ),
            (Some(before), Some(after), _) => {
                format!("Net throughput {before:.2} → {after:.2} / tick.")
            }
            _ => "Net throughput Unavailable.".into(),
        });
    }
    editor.forecast = lines.join("\n");
}

fn publish_plot_placement_preview_system(
    editor: Res<PlotEditorState>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(
        &PlannedSite,
        Option<&BuildingDefinitionRef>,
        Option<&SiteEquipmentAdditions>,
    )>,
    mut preview: ResMut<PlotPlacementPreview>,
) {
    let mut next = PlotPlacementPreview::default();
    if editor.mode == PlotEditorMode::Closed || editor.lost {
        if *preview != next {
            *preview = next;
        }
        return;
    }
    let (Some(site), Some(registry)) = (editor.site, registry) else {
        if *preview != next {
            *preview = next;
        }
        return;
    };
    let Ok((planned, def, added)) = sites.get(site) else {
        *preview = next;
        return;
    };
    let catalog = def.map(|d| d.catalog_id.as_str()).unwrap_or("");
    let pkg = registry
        .get(catalog)
        .map(|d| Vec2::new(d.footprint.width as f32 * 4.0, d.footprint.depth as f32 * 4.0))
        .unwrap_or(Vec2::ZERO);
    let turns = planned.rotation_quarter_turns();
    let mirror = planned.placement.as_ref().is_some_and(|p| p.mirror_x);
    let origin = Vec2::new(planned.origin.x as f32, planned.origin.z as f32);
    let mask = registry.expansion_mask(catalog);
    for rect in mask {
        next.yard.extend(bay_tiles(
            origin,
            pkg,
            turns,
            mirror,
            rect.x0 as f32,
            rect.y0 as f32,
            (rect.x1 - rect.x0) as f32,
            (rect.y1 - rect.y0) as f32,
        ));
    }
    if let (Some(piece), Some((x, y))) = (editor.piece.as_ref(), editor.bay.or(editor.hover)) {
        if let Some(spec) = registry.equipment_specs().pieces.get(piece) {
            let (w, d) = spec.footprint(editor.turn);
            next.piece = bay_tiles(origin, pkg, turns, mirror, x as f32, y as f32, w as f32, d as f32);
            for port in &spec.ports {
                let (lx, ly) = spec.rotate_local(port.local_m.0, port.local_m.1, editor.turn);
                let px = x as f32 + lx / 4.0;
                let py = y as f32 + ly / 4.0;
                next.ports.extend(bay_tiles(origin, pkg, turns, mirror, px, py, 0.25, 0.25));
            }
        }
        let (layout_w, layout_d) = registry
            .get(catalog)
            .map(|d| (d.footprint.width.saturating_mul(4), d.footprint.depth.saturating_mul(4)))
            .unwrap_or((0, 0));
        let occupied = site_instances(registry.equipment_instances(catalog), added);
        next.valid = addition_problem(
            mask,
            layout_w,
            layout_d,
            registry.equipment_specs(),
            &occupied,
            &[],
            piece,
            x,
            y,
            editor.turn,
        )
        .is_none();
        next.locked = editor.bay.is_some();
    }
    if *preview != next {
        *preview = next;
    }
}

fn bay_tiles(
    origin: Vec2,
    pkg: Vec2,
    turns: u8,
    mirror: bool,
    x: f32,
    y: f32,
    w: f32,
    d: f32,
) -> Vec<IVec2> {
    let (a, b) = placed_bay_rect(pkg, turns, mirror, x, y, w, d);
    let min = origin + a / TILE_METRES_GAMEPLAY;
    let max = origin + b / TILE_METRES_GAMEPLAY;
    let mut tiles = Vec::new();
    for tz in min.y.floor() as i32..max.y.ceil() as i32 {
        for tx in min.x.floor() as i32..max.x.ceil() as i32 {
            tiles.push(IVec2::new(tx, tz));
        }
    }
    tiles
}

fn spawn_plot_button(
    root: &mut ChildSpawnerCommands<'_>,
    palette: &UiPalette,
    mono: &CmdUiMonoFont,
    label: &str,
    action: PlotEditorAction,
) {
    root.spawn((
        Button,
        UiButton::new(UiButtonVariant::Normal),
        PlotEditorButton(action),
        button_node(),
        BackgroundColor(palette.bevy_border_subtle()),
        FocusPolicy::Block,
    ))
    .observe(plot_editor_button_system)
    .with_children(|button| {
        button.spawn((
            UiButtonLabel, Text::new(label.to_owned()),
            TextFont::from_font_size(12.0).with_font(mono.0.clone()),
            TextColor(palette.bevy_primary_text()),
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_entry_hides_ineligible_sites_and_keeps_active_works() {
        assert_eq!(plot_entry_label(true, true, true, true, false), Some("Edit plot"));
        assert_eq!(plot_entry_label(true, false, true, true, false), None);
        assert_eq!(plot_entry_label(false, true, true, true, false), None);
        assert_eq!(plot_entry_label(true, true, false, true, false), None);
        assert_eq!(plot_entry_label(true, true, true, false, false), None);
        assert_eq!(plot_entry_label(true, true, false, false, true), Some("Plot works"));
        assert_eq!(plot_entry_label(false, true, true, true, true), None);
    }

    #[test]
    fn back_unlocks_before_leaving_the_site() {
        let mut editor = PlotEditorState {
            mode: PlotEditorMode::Confirm,
            bay: Some((39, 45)),
            site: Some(Entity::PLACEHOLDER),
            ..default()
        };
        back(&mut editor);
        assert_eq!(editor.mode, PlotEditorMode::Position);
        assert_eq!(editor.bay, None);
        back(&mut editor);
        assert_eq!(editor.mode, PlotEditorMode::Edit);
        assert!(editor.site.is_some());
        back(&mut editor);
        assert_eq!(editor.site, None);
    }

    #[test]
    fn plot_pick_round_trips_all_site_poses() {
        let origin = Vec2::new(20.0, 30.0);
        for turn in 0..4 {
            for mirror in [false, true] {
                let (a, b) = crate::construction::studio_equipment_blast::placed_bay_rect(
                    Vec2::new(112.0, 76.0),
                    turn,
                    mirror,
                    39.0,
                    45.0,
                    1.0,
                    1.0,
                );
                let hit = origin + (a + b) * (0.5 / TILE_METRES_GAMEPLAY);
                let size = if turn % 2 == 0 {
                    Vec2::new(28.0, 19.0)
                } else {
                    Vec2::new(19.0, 28.0)
                };
                assert_eq!(picked_bay(hit, origin, size, turn, mirror), Some((39, 45)));
            }
        }
    }

    #[test]
    fn plot_pick_uses_tile_coordinates_and_rejects_outside_hits() {
        let origin = Vec2::new(103.0, 211.0);
        let size = Vec2::new(28.0, 19.0);
        let hit = origin + Vec2::new(9.875, 11.375);
        assert_eq!(picked_bay(hit, origin, size, 0, false), Some((39, 45)));
        assert_eq!(picked_bay(origin, origin, size, 0, true), Some((111, 0)));
        assert_eq!(picked_bay(origin, origin, size, 1, false), Some((0, 111)));
        assert_eq!(picked_bay(origin + size, origin, size, 0, false), None);
        assert_eq!(picked_bay(origin - Vec2::X, origin, size, 0, false), None);
    }
}

pub struct PlotEditorPlugin;

impl Plugin for PlotEditorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlotEditorState>()
            .init_resource::<SiteAdditionQueue>()
            .init_resource::<SiteAdditionBook>()
            .init_resource::<PlotPlacementPreview>()
            .add_systems(
                Update,
                (
                    plot_editor_escape_system,
                    plot_editor_map_click_system.after(PointerGateSet::Publish),
                    sync_edit_plot_button_system,
                    forecast_plot_addition_system,
                    sync_plot_editor_system,
                    refresh_plot_editor_text_system,
                    publish_plot_placement_preview_system,
                )
                    .chain()
                    .run_if(in_state(crate::engine::states::BaseState::Simulation)),
            );
    }
}
