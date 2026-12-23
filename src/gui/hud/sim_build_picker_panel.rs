//! **HUD-NAT-001** — rail-anchored Bevy build picker (sim). Built on the shared widget kit.
//!
//! The panel is spawned once on entering Simulation. The rail slot that opened it decides the
//! category (no second tab strip), the list is rebuilt only when the category or catalog
//! changes, and selection / hover / pressed states are painted in place. Every pick arms a
//! tool (intent only) and closes the sheet so the next click goes to the map.

use bevy::prelude::*;
use crate::gui::DeprecatedInteraction;

use crate::construction::building_definitions::menu_rows::{
    affordability, player_depot_stock, MenuItem, MenuRow,
};
use crate::economy::logistics::orders::LogisticsOrdersSnapshotRes;
use crate::construction::{
    ActiveBuildTool, BuildStripState, BuildTool, BuildingDefinitionRegistry,
    DefenseKind, PendingConstructionQueue, RailType, RoadTier, ToolContext,
};
use crate::engine::states::BaseState;
use crate::gui::hud::sim_build_picker_sheet::{
    BuildPickerCategory, SimBuildPickerState, BUILD_PICKER_MAX_H_PX, BUILD_PICKER_SHEET_W_PX,
};
use crate::gui::hud::sim_hud_copy::{
    PICKER_DEFENSE_FOOTER_HINT, PICKER_DEFENSE_LEAD, PICKER_EMPTY_CATEGORY,
    PICKER_ROW_BUNKER, PICKER_ROW_CAPTION_DEFENSIVE_WALL, PICKER_ROW_CAPTION_DRAGON_TEETH,
    PICKER_ROW_CAPTION_MINEFIELD, PICKER_ROW_DEFENSIVE_WALL, PICKER_ROW_DEMOLISH,
    PICKER_ROW_DRAGON_TEETH, PICKER_ROW_MINEFIELD, PICKER_ROW_TRENCH_LINE,
    PICKER_SECTION_DEPLOYABLES, PICKER_SECTION_FORTIFICATION, PICKER_SECTION_TRENCHES,
    PICKER_SECTION_WALLS, PICKER_LAND_TOOLS_NOTE, PICKER_ROW_CAPTION_FIREBREAK,
    PICKER_ROW_CAPTION_CLEAR_AREA, PICKER_ROW_CLEAR_AREA, PICKER_ROW_FIREBREAK, PICKER_SECTION_LAND,
};
use crate::gui::hud::build_rail::build_rail_slot_anchor_xy;
use crate::gui::hud::power_hud_icon_atlas::{PowerHudDrawnIcon, PowerHudIconId};
use crate::gui::style::widgets::{
    panel_bundle, scroll_column_bundle, spawn_header, spawn_list_button, spawn_note,
    spawn_section_header, ui_button_fired, UiButton, UiButtonLabel, UiKit, UiTooltip, FONT_SMALL,
    GAP, SECTION_GAP,
};
use crate::gui::style::CmdUiMonoFont;
use crate::gui::UiPalette;

/// Catalog row hit target — `design_build_place_feel_v1.md`.
pub const BUILD_PICKER_ROW_MIN_H_PX: f32 = 40.0;
/// Row symbol (power atlas cell drawn at this size), its left edge, and the text inset beside it.
const PICKER_ICON_PX: f32 = 20.0;
const PICKER_ICON_LEFT_PX: f32 = 6.0;
const PICKER_ICON_INSET_PX: f32 = PICKER_ICON_LEFT_PX + PICKER_ICON_PX + 6.0;

#[derive(Component)]
pub struct SimBuildPickerPanelRoot;

#[derive(Component)]
pub struct PickerTitle;

#[derive(Component)]
pub struct PickerList;

#[derive(Component)]
pub struct PickerClose;

#[derive(Component, Clone, Copy)]
pub struct PickerItem(pub usize);

/// Material requirement / shortfall line of a row (updated from depot stock).
#[derive(Component, Clone, Copy)]
pub struct PickerReq(pub usize);

/// What a picker row arms. Intent only — placement stays in the construction funnel.
#[derive(Clone, Debug)]
enum PickerAction {
    Menu(MenuItem),
    Road(RoadTier),
    Rail,
    Lot,
    ClearLand,
    Firebreak,
    Defense(DefenseKind),
    Demolish,
}

impl PickerAction {
    fn apply(&self, tool: &mut ActiveBuildTool, pending: &mut PendingConstructionQueue) {
        match self {
            Self::Menu(item) => item.apply(tool),
            Self::Road(rt) => {
                tool.clear_building_intent();
                tool.tool = BuildTool::Road(*rt);
            }
            Self::Rail => {
                tool.clear_building_intent();
                tool.tool = BuildTool::Rail(RailType::Standard);
            }
            Self::Lot => {
                tool.clear_building_intent();
                tool.tool = BuildTool::Lot;
            }
            Self::ClearLand => {
                tool.clear_building_intent();
                tool.tool = BuildTool::ClearLand;
            }
            Self::Firebreak => {
                tool.clear_building_intent();
                tool.tool = BuildTool::Firebreak;
            }
            Self::Defense(kind) => {
                tool.clear_building_intent();
                pending.clear_demolish_pending();
                tool.tool = BuildTool::Defense(*kind);
            }
            Self::Demolish => {
                tool.clear_building_intent();
                tool.tool = BuildTool::Demolish;
            }
        }
    }

    fn is_selected(&self, tool: &ActiveBuildTool) -> bool {
        match self {
            Self::Menu(item) => item.is_selected(tool),
            Self::Road(rt) => tool.tool == BuildTool::Road(*rt),
            Self::Rail => matches!(tool.tool, BuildTool::Rail(_)),
            Self::Lot => tool.tool == BuildTool::Lot,
            Self::ClearLand => tool.tool == BuildTool::ClearLand,
            Self::Firebreak => tool.tool == BuildTool::Firebreak,
            Self::Defense(kind) => tool.tool == BuildTool::Defense(*kind),
            Self::Demolish => tool.tool == BuildTool::Demolish,
        }
    }
}

#[derive(Clone, Debug)]
enum PickerRow {
    Section(String),
    Note(String),
    Item { label: String, detail: String, action: PickerAction },
}

fn item(label: &str, detail: &str, action: PickerAction) -> PickerRow {
    PickerRow::Item { label: label.to_string(), detail: detail.to_string(), action }
}

/// Icon (power atlas) and tooltip text of a picker row, from the catalog entry it arms.
fn row_symbol(
    action: &PickerAction,
    registry: &BuildingDefinitionRegistry,
) -> (Option<PowerHudIconId>, String) {
    use crate::construction::building_definitions::menu_rows::MenuPick;
    let PickerAction::Menu(item) = action else {
        return (None, String::new());
    };
    match &item.pick {
        MenuPick::PowerLine(v) => (
            Some(PowerHudIconId::for_voltage(*v)),
            power_line_tooltip(*v).to_string(),
        ),
        MenuPick::Building(arch, preview) => {
            let def = preview.catalog_id.as_deref().and_then(|id| registry.get(id));
            let icon = def
                .and_then(|d| d.power_kind.as_deref())
                .and_then(PowerHudIconId::for_power_kind)
                .or(match arch {
                    crate::construction::BuildingArchetypeId::WaterPlant => Some(PowerHudIconId::WaterWorks),
                    crate::construction::BuildingArchetypeId::Dam => Some(PowerHudIconId::Dam),
                    _ => None,
                });
            let mut lines = vec![item.label.clone()];
            if let Some(d) = def {
                let mut power = Vec::new();
                if d.power_generation > 0.0 {
                    power.push(format!("generates up to {:.0} MW", d.power_generation));
                }
                if d.transfer_capacity_mva > 0.0 {
                    power.push(format!("carries up to {:.0} MVA", d.transfer_capacity_mva));
                }
                if d.power_consumption > 0.0 {
                    power.push(format!("draws {:.0} MW", d.power_consumption));
                }
                if !power.is_empty() {
                    lines.push(power.join(" · "));
                }
                if !d.description.is_empty() && d.description != item.label {
                    lines.push(d.description.clone());
                }
            }
            (icon, lines.join("\n"))
        }
        MenuPick::Zone(_) => (None, String::new()),
    }
}

/// What each line voltage is for (tooltip).
fn power_line_tooltip(v: crate::infrastructure::VoltageClass) -> &'static str {
    use crate::infrastructure::VoltageClass as V;
    match v {
        V::Low => "Distribution line (low voltage): from a transformer to the buildings it feeds",
        V::Medium => "Medium-voltage line: from a substation to the transformers of a district",
        V::High => "Transmission line (high voltage): from power plants to substations, over long distances",
    }
}

fn from_menu(rows: Vec<MenuRow>) -> Vec<PickerRow> {
    rows.into_iter()
        .map(|r| match r {
            MenuRow::Section(s) => PickerRow::Section(s),
            MenuRow::Note(n) => PickerRow::Note(n),
            MenuRow::Item(i) => PickerRow::Item {
                label: i.label.clone(),
                detail: i.detail.clone(),
                action: PickerAction::Menu(i),
            },
        })
        .collect()
}

/// Player-visible roles declared under one library category (CAT-2), as one section.
fn library_rows(
    registry: &BuildingDefinitionRegistry,
    category: &str,
    archetype: crate::construction::BuildingArchetypeId,
    section: &str,
) -> Vec<PickerRow> {
    from_menu(crate::construction::building_definitions::menu_rows::category_section(
        registry, category, section, archetype,
    ))
}

fn category_rows(
    category: BuildPickerCategory,
    registry: &BuildingDefinitionRegistry,
) -> Vec<PickerRow> {
    use crate::construction::BuildingArchetypeId as Arch;
    match category {
        BuildPickerCategory::Roads => vec![
            PickerRow::Section("Roads".into()),
            item("Dirt road", "35 km/h", PickerAction::Road(RoadTier::Dirt)),
            item("Gravel road", "55 km/h", PickerAction::Road(RoadTier::Gravel)),
            item("Paved road", "80 km/h", PickerAction::Road(RoadTier::Paved)),
            item("Concrete road", "90 km/h", PickerAction::Road(RoadTier::Concrete)),
            item("Motorway", "110 km/h, interchanges only", PickerAction::Road(RoadTier::Motorway)),
            PickerRow::Section("Rail".into()),
            item("Rail - Standard", "", PickerAction::Rail),
            PickerRow::Section("Yards".into()),
            item("Truck lot", "drag a box; joins a depot yard it squares off", PickerAction::Lot),
        ],
        BuildPickerCategory::Industry => {
            from_menu(crate::construction::building_definitions::menu_rows::industrial_rows(registry))
        }
        BuildPickerCategory::Zone => {
            let mut rows = from_menu(crate::construction::draw_residential_submenu(registry));
            rows.extend(library_rows(registry, "civic", Arch::Housing, "Civic"));
            rows
        }
        BuildPickerCategory::Utilities => {
            from_menu(crate::construction::draw_utilities_submenu(registry))
        }
        BuildPickerCategory::ShopsLogistics => {
            let generic = [Arch::Office, Arch::Retail].map(|arch| {
                MenuRow::Item(MenuItem::building(
                    arch,
                    crate::construction::building_definitions::intent_from_archetype(arch, registry),
                    Some(format!("Generic {arch:?}")),
                ))
            });
            let mut rows = vec![PickerRow::Section("Generic".into())];
            rows.extend(from_menu(generic.into()));
            rows.extend(library_rows(registry, "shops", Arch::Retail, "Shops"));
            rows.extend(library_rows(registry, "logistics", Arch::Depot, "Logistics"));
            rows
        }
        BuildPickerCategory::Shapes => vec![
            PickerRow::Note(PICKER_LAND_TOOLS_NOTE.into()),
            PickerRow::Section(PICKER_SECTION_LAND.into()),
            item(PICKER_ROW_CLEAR_AREA, PICKER_ROW_CAPTION_CLEAR_AREA, PickerAction::ClearLand),
            item(PICKER_ROW_FIREBREAK, PICKER_ROW_CAPTION_FIREBREAK, PickerAction::Firebreak),
        ],
        BuildPickerCategory::Defense => {
            let mut rows = vec![
                PickerRow::Note(PICKER_DEFENSE_LEAD.into()),
                PickerRow::Section(PICKER_SECTION_WALLS.into()),
                item(
                    PICKER_ROW_DEFENSIVE_WALL,
                    PICKER_ROW_CAPTION_DEFENSIVE_WALL,
                    PickerAction::Defense(DefenseKind::DefensiveWall),
                ),
                PickerRow::Section(PICKER_SECTION_TRENCHES.into()),
                item(PICKER_ROW_TRENCH_LINE, "", PickerAction::Defense(DefenseKind::TrenchLine)),
                PickerRow::Section(PICKER_SECTION_FORTIFICATION.into()),
                item(PICKER_ROW_BUNKER, "", PickerAction::Defense(DefenseKind::Bunker)),
                PickerRow::Section(PICKER_SECTION_DEPLOYABLES.into()),
                item(
                    PICKER_ROW_DRAGON_TEETH,
                    PICKER_ROW_CAPTION_DRAGON_TEETH,
                    PickerAction::Defense(DefenseKind::DragonTeeth),
                ),
                item(
                    PICKER_ROW_MINEFIELD,
                    PICKER_ROW_CAPTION_MINEFIELD,
                    PickerAction::Defense(DefenseKind::Minefield),
                ),
            ];
            // Catalog defense roles (SAM, SHORAD, ABM, radar) by declared placement.
            rows.extend(library_rows(registry, "defense", Arch::Factory, "Air defense"));
            rows.push(PickerRow::Section("Editing".into()));
            rows.push(item(PICKER_ROW_DEMOLISH, "", PickerAction::Demolish));
            rows.push(PickerRow::Note(PICKER_DEFENSE_FOOTER_HINT.into()));
            rows
        }
    }
}

/// Items of the built list, indexed by [`PickerItem`].
#[derive(Resource, Default)]
pub struct SimBuildPickerCache {
    actions: Vec<PickerAction>,
    built_for: Option<BuildPickerCategory>,
}

pub fn spawn_sim_build_picker_panel(
    mut commands: Commands,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let kit = UiKit::new(&palette, mono.0.clone());
    commands
        .spawn((
            panel_bundle(
                &palette,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(BUILD_PICKER_SHEET_W_PX),
                    max_height: Val::Px(BUILD_PICKER_MAX_H_PX),
                    ..default()
                },
            ),
            Visibility::Hidden,
            ZIndex(940),
            SimBuildPickerPanelRoot,
            crate::gui::hud::panel_drag::HudPanelDrag::default(),
            Name::new("sim_build_picker_bevy"),
        ))
        .with_children(|root| {
            spawn_header(root, &kit, "Build", PickerTitle, Some(PickerClose));
            root.spawn((
                scroll_column_bundle(Node {
                    width: Val::Percent(100.0),
                    row_gap: Val::Px(GAP),
                    min_height: Val::Px(0.0),
                    flex_shrink: 1.0,
                    ..default()
                }),
                PickerList,
            ));
        });
}

/// The build catalog stays hidden while the power sheet is the open sheet.
#[must_use]
pub fn picker_visible_beside_power(
    picker_open: bool,
    power_open: bool,
    tool_is_power: bool,
) -> bool {
    picker_open && !(power_open && tool_is_power)
}

pub fn sync_sim_build_picker_panel_layout(
    base: Res<State<BaseState>>,
    picker: Res<SimBuildPickerState>,
    strip: Res<BuildStripState>,
    tool: Res<ActiveBuildTool>,
    power_sheet: Res<crate::gui::hud::sim_power_tool_sheet::SimPowerToolSheetState>,
    left_stack: Res<crate::gui::CommandLeftStackState>,
    mut root: Query<(&mut Node, &mut Visibility, Option<&crate::gui::hud::panel_drag::HudPanelDrag>), With<SimBuildPickerPanelRoot>>,
    mut title: Query<&mut Text, With<PickerTitle>>,
) {
    let Ok((mut node, mut vis, drag)) = root.single_mut() else {
        return;
    };
    let tool_is_power = matches!(tool.tool, BuildTool::PowerLine(_));
    // Roads / Rail: the road sheet carries the type list, so the catalog stays closed there.
    let line_slot = matches!(picker.anchor_slot, ToolContext::Roads | ToolContext::Rail);
    let show = matches!(base.get(), BaseState::Simulation)
        && picker_visible_beside_power(picker.open, power_sheet.open, tool_is_power)
        && strip.active != ToolContext::None
        && !line_slot;
    let want = if show { Visibility::Visible } else { Visibility::Hidden };
    if *vis != want {
        *vis = want;
    }
    // A closed picker must not keep a laid-out rect: the rect-based pointer gate would otherwise
    // keep blocking the map under it.
    let want_display = if show { Display::Flex } else { Display::None };
    if node.display != want_display {
        node.display = want_display;
    }
    if !show {
        return;
    }
    let anchor = crate::gui::hud::panel_drag::HudPanelDrag::place(
        build_rail_slot_anchor_xy(picker.anchor_slot, left_stack.collapsed),
        drag,
    );
    if node.left != Val::Px(anchor.x) {
        node.left = Val::Px(anchor.x);
    }
    if node.top != Val::Px(anchor.y) {
        node.top = Val::Px(anchor.y);
    }
    let label = picker.sheet_title();
    for mut t in &mut title {
        if t.0 != label {
            t.0 = label.to_string();
        }
    }
}

/// Rebuild the list only when the category or catalog changes.
pub fn rebuild_sim_build_picker_panel_list(
    mut commands: Commands,
    picker: Res<SimBuildPickerState>,
    registry: Res<BuildingDefinitionRegistry>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
    mut cache: ResMut<SimBuildPickerCache>,
    list: Query<Entity, With<PickerList>>,
) {
    if !picker.open {
        return;
    }
    let Ok(list) = list.single() else {
        cache.built_for = None;
        return;
    };
    if cache.built_for == Some(picker.category) && !registry.is_changed() {
        return;
    }
    cache.built_for = Some(picker.category);
    commands.entity(list).despawn_related::<Children>();
    let rows = category_rows(picker.category, &registry);
    let kit = UiKit::new(&palette, mono.0.clone());
    let mut actions: Vec<PickerAction> = Vec::new();
    commands.entity(list).with_children(|col| {
        if !rows.iter().any(|r| matches!(r, PickerRow::Item { .. })) {
            spawn_note(col, &kit, PICKER_EMPTY_CATEGORY, true, ());
        }
        for row in rows {
            match row {
                PickerRow::Section(s) => spawn_section_header(col, &kit, &s),
                PickerRow::Note(n) => spawn_note(col, &kit, &n, true, ()),
                PickerRow::Item { label, detail, action } => {
                    let idx = actions.len();
                    let (icon, tip) = row_symbol(&action, &registry);
                    let mut ec = spawn_list_button(
                        col,
                        &kit,
                        &label,
                        UiButton::default(),
                        PickerItem(idx),
                    );
                    ec.insert(Node {
                        width: Val::Percent(100.0),
                        min_height: Val::Px(BUILD_PICKER_ROW_MIN_H_PX),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::FlexStart,
                        padding: UiRect {
                            left: Val::Px(if icon.is_some() { PICKER_ICON_INSET_PX } else { SECTION_GAP }),
                            right: Val::Px(SECTION_GAP),
                            top: Val::Px(GAP),
                            bottom: Val::Px(GAP),
                        },
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    });
                    if !tip.is_empty() {
                        ec.insert(UiTooltip(tip));
                    }
                    let bill = match &action {
                        PickerAction::Menu(m) => m.bill.clone(),
                        _ => Vec::new(),
                    };
                    ec.with_children(|b| {
                        if let Some(icon) = icon {
                            b.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(PICKER_ICON_LEFT_PX),
                                    top: Val::Px(GAP + 2.0),
                                    width: Val::Px(PICKER_ICON_PX),
                                    height: Val::Px(PICKER_ICON_PX),
                                    ..default()
                                },
                                PowerHudDrawnIcon(icon),
                                ImageNode::default(),
                            ));
                        }
                        if !detail.is_empty() {
                            b.spawn((
                                UiButtonLabel,
                                Text::new(detail.clone()),
                                kit.text_font(FONT_SMALL),
                                TextColor(palette.bevy_text_muted()),
                            ));
                        }
                        if !bill.is_empty() {
                            b.spawn((
                                UiButtonLabel,
                                PickerReq(idx),
                                Text::new(affordability(&bill, None).text),
                                kit.text_font(FONT_SMALL),
                                TextColor(palette.bevy_text_muted()),
                            ));
                        }
                    });
                    actions.push(action);
                }
            }
        }
    });
    cache.actions = actions;
}

/// Highlight the armed tool's row, and gate rows on the player's depot stock — in place.
pub fn sync_sim_build_picker_panel_selection(
    tool: Res<ActiveBuildTool>,
    cache: Res<SimBuildPickerCache>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut items: Query<(&PickerItem, &mut UiButton)>,
    mut reqs: Query<(&PickerReq, &mut Text)>,
) {
    let stock = snapshot.as_deref().and_then(|s| player_depot_stock(&s.0));
    let bill_of = |idx: usize| -> Vec<(&'static str, u32)> {
        match cache.actions.get(idx) {
            Some(PickerAction::Menu(m)) => m.bill.clone(),
            _ => Vec::new(),
        }
    };
    for (item, mut btn) in &mut items {
        let Some(action) = cache.actions.get(item.0) else { continue };
        let sel = action.is_selected(&tool);
        let disabled = !affordability(&bill_of(item.0), stock.as_ref()).affordable;
        if btn.selected != sel || btn.disabled != disabled {
            btn.selected = sel;
            btn.disabled = disabled;
        }
    }
    for (req, mut text) in &mut reqs {
        let next = affordability(&bill_of(req.0), stock.as_ref()).text;
        if text.0 != next {
            text.0 = next;
        }
    }
}

/// True while the click that opened the sheet is still down, so sheet buttons under that
/// pointer cannot immediately fire.
fn swallow_opening_press(
    open: bool,
    mouse_down: bool,
    was_open: &mut bool,
    block: &mut bool,
) -> bool {
    if open && !*was_open {
        *block = true;
    }
    *was_open = open;
    if !*block {
        return false;
    }
    if mouse_down {
        return true;
    }
    *block = false;
    true
}

pub fn sim_build_picker_panel_actions(
    close: Query<(&DeprecatedInteraction, &UiButton), (Changed<DeprecatedInteraction>, With<PickerClose>)>,
    items: Query<(&DeprecatedInteraction, &UiButton, &PickerItem), Changed<DeprecatedInteraction>>,
    cache: Res<SimBuildPickerCache>,
    mut tool: ResMut<ActiveBuildTool>,
    mut picker: ResMut<SimBuildPickerState>,
    mut pending: ResMut<PendingConstructionQueue>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut was_open: Local<bool>,
    mut block: Local<bool>,
) {
    if swallow_opening_press(
        picker.open,
        mouse.pressed(MouseButton::Left),
        &mut was_open,
        &mut block,
    ) {
        return;
    }
    for (interaction, btn) in &close {
        if ui_button_fired(interaction, btn) {
            picker.close();
            tool.close_submenus();
        }
    }
    for (interaction, btn, item) in &items {
        if !ui_button_fired(interaction, btn) {
            continue;
        }
        if let Some(action) = cache.actions.get(item.0) {
            action.apply(&mut tool, &mut pending);
            picker.close();
            tool.close_submenus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_panel_spawns_cleanly() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(crate::gui::UiPalette::default());
        world.insert_resource(crate::gui::style::CmdUiMonoFont(Handle::default()));
        world.run_system_once(spawn_sim_build_picker_panel).expect("spawn");
    }
    use crate::gui::style::widgets::test_support::init_ok;

    #[test]
    fn picker_systems_have_disjoint_queries() {
        init_ok(sync_sim_build_picker_panel_layout);
        init_ok(rebuild_sim_build_picker_panel_list);
        init_ok(sync_sim_build_picker_panel_selection);
        init_ok(sim_build_picker_panel_actions);
    }


    #[test]
    fn cityfix_one_power_sheet_visible() {
        assert!(!picker_visible_beside_power(true, true, true));
        assert!(picker_visible_beside_power(true, false, true));
        assert!(picker_visible_beside_power(true, true, false));
    }

    #[test]
    fn every_category_offers_a_pick_and_defense_rows_arm_defense() {
        let reg = BuildingDefinitionRegistry::default();
        for cat in BuildPickerCategory::all() {
            let rows = category_rows(cat, &reg);
            assert!(
                rows.iter().any(|r| matches!(r, PickerRow::Item { .. })),
                "{cat:?} must have a pick"
            );
        }
        let mut tool = ActiveBuildTool::default();
        let mut pending = PendingConstructionQueue::default();
        let rows = category_rows(BuildPickerCategory::Defense, &reg);
        let action = rows
            .iter()
            .find_map(|r| match r {
                PickerRow::Item { action: a @ PickerAction::Defense(_), .. } => Some(a.clone()),
                _ => None,
            })
            .expect("defense item");
        assert!(!action.is_selected(&tool));
        action.apply(&mut tool, &mut pending);
        assert!(action.is_selected(&tool));
    }

    /// CAT-2 play-check rows: the SAM site is under Defense, warehouses under Logistics (the
    /// Shops and logistics slot), and no pilot, mock or dev row is in any player tab.
    #[test]
    fn declared_placement_reaches_defense_and_logistics_tabs() {
        use crate::construction::building_definitions::menu_rows::MenuPick;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/configs/buildings");
        let reg = crate::construction::building_definitions::load_building_definitions_from_dir(&dir);
        let ids = |cat| -> Vec<String> {
            category_rows(cat, &reg)
                .iter()
                .filter_map(|r| match r {
                    PickerRow::Item { action: PickerAction::Menu(m), .. } => match &m.pick {
                        MenuPick::Building(_, p) => p.catalog_id.clone(),
                        _ => None,
                    },
                    _ => None,
                })
                .collect()
        };
        assert!(ids(BuildPickerCategory::Defense).iter().any(|i| i == "sam_site_medium_v1"));
        assert!(ids(BuildPickerCategory::ShopsLogistics).iter().any(|i| i == "logistics_rail_warehouse"));
        assert!(ids(BuildPickerCategory::Shapes).is_empty(), "Ecology holds land tools, not buildings");
        let shop_slot = ids(BuildPickerCategory::ShopsLogistics);
        for category in ["shops", "logistics"] {
            for d in reg.player_defs_in_category(category) {
                assert!(shop_slot.contains(&d.id), "{} is not under Shops and logistics", d.id);
            }
        }
        for cat in BuildPickerCategory::all() {
            for id in ids(cat) {
                let d = reg.get(&id).expect("listed row exists");
                assert!(d.is_player_visible(), "{cat:?} lists non-player row {id}");
            }
        }
    }

    #[test]
    fn firebreak_is_listed_and_armed_under_ecology_only() {
        let reg = BuildingDefinitionRegistry::default();
        let has = |cat| {
            category_rows(cat, &reg)
                .iter()
                .any(|r| matches!(r, PickerRow::Item { action: PickerAction::Firebreak, .. }))
        };
        for cat in BuildPickerCategory::all() {
            assert_eq!(has(cat), cat == BuildPickerCategory::Shapes, "{cat:?}");
        }
        let mut tool = ActiveBuildTool::default();
        let mut pending = PendingConstructionQueue::default();
        PickerAction::Firebreak.apply(&mut tool, &mut pending);
        assert_eq!(tool.tool, BuildTool::Firebreak);
        assert!(PickerAction::Firebreak.is_selected(&tool));
    }

    /// The Power tab lists every catalog building with a power role (plants, grid, dams), each
    /// under a heading, with a symbol and a tooltip that says what it does.
    #[test]
    fn power_tab_lists_every_power_building_with_symbol_and_tooltip() {
        use crate::construction::building_definitions::menu_rows::MenuPick;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/configs/buildings");
        let reg = crate::construction::building_definitions::load_building_definitions_from_dir(&dir);
        let rows = category_rows(BuildPickerCategory::Utilities, &reg);
        let sections: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                PickerRow::Section(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        for want in ["Lines", "Generation", "Grid", "Dams and hydro", "Water"] {
            assert!(sections.contains(&want), "missing heading {want}: {sections:?}");
        }
        let listed: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                PickerRow::Item { action: PickerAction::Menu(m), .. } => match &m.pick {
                    MenuPick::Building(_, p) => p.catalog_id.clone(),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut power: Vec<&str> = reg
            .by_id
            .values()
            .filter(|d| matches!(d.power_kind.as_deref(), Some("power_plant" | "nuclear" | "gas" | "solar" | "wind" | "hydro" | "dam" | "substation" | "transformer")))
            .map(|d| d.id.as_str())
            .collect();
        power.sort_unstable();
        assert!(power.len() >= 10, "catalog power buildings: {power:?}");
        for id in &power {
            assert!(listed.iter().any(|l| l == id), "{id} is not on the Power tab");
        }
        for r in &rows {
            if let PickerRow::Item { label, action, .. } = r {
                let (icon, tip) = row_symbol(action, &reg);
                assert!(icon.is_some(), "{label}: no symbol");
                assert!(!tip.is_empty(), "{label}: no tooltip");
            }
        }
    }
}

/// Build picker panel beside the build rail: layout → list → selection → actions.
pub struct SimBuildPickerPanelPlugin;

impl Plugin for SimBuildPickerPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::gui::hud::sim_build_picker_sheet::SimBuildPickerState>()
            .init_resource::<SimBuildPickerCache>()
            .add_systems(
                Update,
                (
                    sync_sim_build_picker_panel_layout,
                    rebuild_sim_build_picker_panel_list,
                    sync_sim_build_picker_panel_selection,
                    sim_build_picker_panel_actions,
                )
                    .chain()
                    .after(crate::gui::hud::panel_drag::drag_hud_panels_system)
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            );
    }
}
