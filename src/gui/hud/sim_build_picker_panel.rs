//! **HUD-NAT-001 / LIB-2** — the building library window beside the build rail (sim, Bevy UI).
//!
//! Category tabs, subcategory list, variant card grid and detail pane. [`library_model`] is the
//! only place the published [`BuildingLibrary`] is read; the window paints that model. The rail slot
//! chooses the opening tab, and every pick arms a tool (intent only) and closes the window so the
//! next click goes to the map.

use std::collections::BTreeMap;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::{ButtonState, InputSystems};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use crate::gui::DeprecatedInteraction;

use crate::construction::land_work::LandTool;
use crate::economy::logistics::orders::model::MachineKind;
use crate::construction::building_definitions::menu_rows::{
    affordability, player_depot_stock, MenuItem, MenuPick, MenuRow,
};
use crate::construction::building_definitions::intent_from_archetype;
use crate::construction::library_taxonomy::{
    category_of, publish_building_library, BuildingLibrary, LibraryEntry, LibraryVisibility,
};
use crate::economy::logistics::orders::LogisticsOrdersSnapshotRes;
use crate::construction::{
    ActiveBuildTool, BuildStripState, BuildTool, BuildingArchetypeId, BuildingDefinitionRegistry,
    DefenseKind, PendingConstructionQueue, RailType, RoadTier, ToolContext,
};
use crate::engine::states::BaseState;
use crate::gui::hud::sim_build_picker_sheet::{
    SimBuildPickerState, BUILD_PICKER_MAX_H_PX, BUILD_PICKER_SHEET_W_PX,
};
use crate::gui::hud::sim_hud_copy::{
    human_chain_label, rail_player_label, PICKER_DEFENSE_FOOTER_HINT, PICKER_DEFENSE_LEAD,
    PICKER_EMPTY_CATEGORY, PICKER_ROW_BUNKER, PICKER_ROW_CAPTION_DEFENSIVE_WALL,
    PICKER_ROW_CAPTION_DRAGON_TEETH, PICKER_ROW_CAPTION_MINEFIELD, PICKER_ROW_DEFENSIVE_WALL,
    PICKER_ROW_DEMOLISH, PICKER_ROW_DRAGON_TEETH, PICKER_ROW_MINEFIELD, PICKER_ROW_TRENCH_LINE,
    PICKER_SECTION_DEPLOYABLES, PICKER_SECTION_FORTIFICATION, PICKER_SECTION_TRENCHES,
    PICKER_SECTION_WALLS, PICKER_LAND_TOOLS_NOTE, PICKER_ROW_CAPTION_FIREBREAK,
    PICKER_ROW_CAPTION_CLEAR_AREA, PICKER_ROW_CLEAR_AREA, PICKER_ROW_FIREBREAK, PICKER_SECTION_LAND, PICKER_SECTION_DOZER, PICKER_SECTION_LOADER,
};
use crate::gui::hud::build_rail::build_rail_slot_anchor_xy;
use crate::gui::hud::shell_persistence::LibraryPicksR8;
use crate::gui::hud::power_hud_icon_atlas::{PowerHudDrawnIcon, PowerHudIconId};
use crate::gui::style::widgets::{
    panel_bundle, scroll_column_bundle, spawn_button, spawn_header, spawn_label_row, spawn_list_button, spawn_note,
    spawn_section_header, ui_button_fired, UiButton, UiButtonLabel, UiButtonVariant, UiKit,
    UiTooltip, FONT_BODY, FONT_SMALL, GAP, SECTION_GAP,
};
use crate::gui::style::CmdUiMonoFont;
use crate::gui::UiPalette;

/// Catalog row hit target — `design_build_place_feel_v1.md`.
pub const BUILD_PICKER_ROW_MIN_H_PX: f32 = 40.0;
const PICKER_ICON_PX: f32 = 20.0;
const GRID_COLS: usize = 3;
const CARD_W_PX: f32 = 176.0;
const CARD_H_PX: f32 = 228.0;
const THUMB_PX: f32 = 56.0;
const SUBS_W_PX: f32 = 140.0;
const DETAIL_W_PX: f32 = 228.0;
const FOOTPRINT_PREVIEW_PX: f32 = 96.0;
const RECENT_MAX: usize = 5;
/// Pins the selected card. Not a default binding: P stays the pause key while the window is open.
const LIB_PIN_KEY: KeyCode = KeyCode::KeyI;
/// Compare stays inside the open library. It is not a global binding.
const LIB_COMPARE_KEY: KeyCode = KeyCode::KeyC;
/// Space kept between the window and the right / bottom screen edges.
const WINDOW_MARGIN_PX: f32 = 8.0;
/// Narrowest window that still holds the list, one card column and the detail pane.
const WINDOW_MIN_W_PX: f32 = SUBS_W_PX + CARD_W_PX + DETAIL_W_PX + 2.0 * SECTION_GAP + 40.0;
const WINDOW_MIN_H_PX: f32 = 240.0;

/// Window size capped to the screen, and the card columns that wrap inside it.
#[must_use]
fn window_fit(screen: Vec2) -> (Vec2, usize) {
    let room = screen - build_rail_slot_anchor_xy(ToolContext::Roads, false) - Vec2::splat(WINDOW_MARGIN_PX);
    let size = Vec2::new(
        room.x.clamp(WINDOW_MIN_W_PX, BUILD_PICKER_SHEET_W_PX),
        room.y.clamp(WINDOW_MIN_H_PX, BUILD_PICKER_MAX_H_PX),
    );
    // What is left of the full width after the other panes and the frame is the grid.
    let full_grid = GRID_COLS as f32 * CARD_W_PX + (GRID_COLS + 1) as f32 * GAP;
    let grid = full_grid - (BUILD_PICKER_SHEET_W_PX - size.x);
    let cols = ((grid - GAP) / (CARD_W_PX + GAP)).floor() as usize;
    (size, cols.clamp(1, GRID_COLS))
}

#[derive(Component)]
pub struct SimBuildPickerPanelRoot;

#[derive(Component)]
pub struct PickerTitle;

#[derive(Component)]
pub struct PickerClose;

/// Areas of the window; each one's children are rebuilt from the model.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibraryPane {
    Tabs,
    Bar,
    Quick,
    Subs,
    Grid,
    Detail,
}

/// A variant card (index into the library model).
#[derive(Component, Clone, Copy)]
pub struct PickerItem(pub usize);

/// Material requirement / shortfall line of a card (updated from depot stock).
#[derive(Component, Clone, Copy)]
pub struct PickerReq(pub usize);

/// Every other button of the window. Clicks and keys queue one of these for the owner system.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum LibraryControl {
    /// A card click: selects the card, or picks it when it is already the selected one.
    Card(usize),
    Tab(String),
    Sub(Option<String>),
    Search,
    Size,
    Style,
    Unit,
    Pin(usize),
    Compare(usize),
    Activate(usize),
}

/// What a picker row arms. Intent only — placement stays in the construction funnel.
#[derive(Clone, Debug)]
enum PickerAction {
    Menu(MenuItem),
    Road(RoadTier),
    Rail,
    Lot,
    ClearLand,
    LandWork(LandTool),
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
            Self::LandWork(t) => {
                tool.clear_building_intent();
                tool.tool = BuildTool::LandWork(*t);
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
            Self::LandWork(t) => tool.tool == BuildTool::LandWork(*t),
            Self::Firebreak => tool.tool == BuildTool::Firebreak,
            Self::Defense(kind) => tool.tool == BuildTool::Defense(*kind),
            Self::Demolish => tool.tool == BuildTool::Demolish,
        }
    }
}

/// Icon (power atlas) and tooltip text of a picker row, from the catalog entry it arms.
fn row_symbol(
    action: &PickerAction,
    library: &BuildingLibrary,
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
            let def = preview.catalog_id.as_deref().and_then(|id| library.get(id));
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
                if d.preview.power_consumption > 0.0 {
                    power.push(format!("draws {:.0} MW", d.preview.power_consumption));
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

#[derive(Clone, Debug)]
pub struct LibSub {
    id: String,
    label: String,
}

#[derive(Clone, Debug)]
pub struct LibTab {
    id: String,
    label: String,
    note: Option<String>,
    subs: Vec<LibSub>,
}

/// What a catalog card states. Absent data stays absent.
#[derive(Clone, Debug, Default)]
struct CardFacts {
    footprint: (u32, u32),
    /// Row-major occupancy. Empty means a filled rectangle of `footprint`.
    footprint_cells: Vec<u8>,
    cost: u32,
    power_draw: f32,
    power_generation: f32,
    workers: u32,
    outputs: Vec<String>,
    units: Vec<(String, usize)>,
    style: Option<String>,
    chain: Option<String>,
    research: Vec<String>,
    description: String,
    /// Asset path, only when the file exists.
    thumbnail: Option<String>,
}

#[derive(Clone, Debug)]
struct LibEntry {
    /// Stable across model rebuilds (recent and pinned lists).
    key: String,
    sub: String,
    label: String,
    caption: String,
    action: PickerAction,
    facts: Option<CardFacts>,
    /// Missing research, from the library.
    locked: Option<String>,
    /// Power atlas symbol and hover text of the armed row, when it has one.
    icon: Option<PowerHudIconId>,
    tip: String,
}

#[derive(Clone, Debug, Default)]
pub struct LibraryModel {
    tabs: Vec<LibTab>,
    entries: Vec<LibEntry>,
}

/// An entry plus the labels used when the taxonomy does not name its subcategory or category.
struct Draft {
    entry: LibEntry,
    tab_label: &'static str,
    sub_label: &'static str,
}

fn facts_of(
    preview: &crate::construction::BuildingIntentPreview,
    listed: Option<&LibraryEntry>,
) -> CardFacts {
    let mut facts = CardFacts {
        footprint: (preview.footprint.width, preview.footprint.depth),
        footprint_cells: preview.footprint.cells.clone(),
        cost: preview.construction_cost,
        power_draw: preview.power_consumption,
        workers: preview.workers_required,
        ..default()
    };
    let Some(e) = listed else { return facts };
    facts.power_generation = e.power_generation;
    facts.outputs = e.outputs.clone();
    facts.style = e.style.clone();
    facts.chain = e.supply_chain.as_deref().map(human_chain_label);
    facts.research = e.required_research.clone();
    facts.description = e.description.clone();
    facts.units = e.units.clone();
    facts.thumbnail = e.thumbnail.clone();
    facts
}

/// Rows that arm a tool rather than name a catalog building.
fn tool_drafts(registry: &BuildingDefinitionRegistry, library: &BuildingLibrary) -> Vec<Draft> {
    use BuildingArchetypeId as Arch;
    use PickerAction as P;
    let mut out: Vec<Draft> = Vec::new();
    let mut add = |sub: &str, sub_label: &'static str, tab_label: &'static str, label: &str, caption: &str, action: PickerAction| {
        let (facts, locked) = match &action {
            P::Menu(MenuItem { pick: MenuPick::Building(_, preview), .. }) => {
                let listed = preview.catalog_id.as_deref().and_then(|id| library.get(id));
                (Some(facts_of(preview, listed)), listed.and_then(|e| e.locked_reason.clone()))
            }
            _ => (None, None),
        };
        out.push(Draft {
            entry: LibEntry {
                key: format!("tool:{label}"),
                sub: sub.to_string(),
                label: label.to_string(),
                caption: caption.to_string(),
                action,
                facts,
                locked,
                icon: None,
                tip: String::new(),
            },
            tab_label,
            sub_label,
        });
    };
    for row in crate::construction::draw_residential_submenu(registry) {
        if let MenuRow::Item(i @ MenuItem { pick: MenuPick::Zone(_), .. }) = row {
            let label = i.label.clone();
            add("residential.zoning", "Zoning (district paint)", "Residential", &label,
                "Paints a zone overlay - not a building.", P::Menu(i));
        }
    }
    for (sub, group, arch) in [
        ("shops.generic", "Shops", Arch::Office),
        ("shops.generic", "Shops", Arch::Retail),
        ("industry.generic", "Industry", Arch::Factory),
        ("industry.generic", "Industry", Arch::Depot),
    ] {
        let label = format!("Generic {arch:?}");
        let preview = intent_from_archetype(arch, registry);
        add(sub, "Generic", group, &label, "", P::Menu(MenuItem::building(arch, preview, Some(label.clone()))));
    }
    for row in crate::construction::draw_utilities_submenu(registry) {
        let MenuRow::Item(i) = row else { continue };
        let (sub, sub_label) = match &i.pick {
            MenuPick::PowerLine(_) => ("utilities.grid", "Grid"),
            MenuPick::Building(Arch::WaterPlant, _) => ("utilities.water", "Water"),
            _ => continue,
        };
        let label = i.label.clone();
        add(sub, sub_label, "Utilities", &label, "", P::Menu(i));
    }
    for (label, caption, tier) in [
        ("Dirt road", "35 km/h", RoadTier::Dirt),
        ("Gravel road", "55 km/h", RoadTier::Gravel),
        ("Paved road", "80 km/h", RoadTier::Paved),
        ("Concrete road", "90 km/h", RoadTier::Concrete),
        ("Motorway", "110 km/h, interchanges only", RoadTier::Motorway),
    ] {
        add("transport.roads", "Roads", "Transport", label, caption, P::Road(tier));
    }
    add("transport.rail", "Rail", "Transport", "Rail - Standard", "", P::Rail);
    add("logistics.yards", "Yards", "Logistics", "Truck lot",
        "drag a box; joins a depot yard it squares off", P::Lot);
    let ecology = rail_player_label(ToolContext::Ecology);
    add("land.tools", PICKER_SECTION_LAND, ecology, PICKER_ROW_CLEAR_AREA, PICKER_ROW_CAPTION_CLEAR_AREA, P::ClearLand);
    add("land.tools", PICKER_SECTION_LAND, ecology, PICKER_ROW_FIREBREAK, PICKER_ROW_CAPTION_FIREBREAK, P::Firebreak);
    for tool in LandTool::ALL {
        let (sub, section) = match tool.machine() {
            MachineKind::Loader => ("land.loader", PICKER_SECTION_LOADER),
            _ => ("land.dozer", PICKER_SECTION_DOZER),
        };
        add(sub, section, ecology, tool.label(), tool.caption(), P::LandWork(tool));
    }
    for (sub, sub_label, label, caption, kind) in [
        ("defense.walls", PICKER_SECTION_WALLS, PICKER_ROW_DEFENSIVE_WALL,
            PICKER_ROW_CAPTION_DEFENSIVE_WALL, DefenseKind::DefensiveWall),
        ("defense.trenches", PICKER_SECTION_TRENCHES, PICKER_ROW_TRENCH_LINE, "", DefenseKind::TrenchLine),
        ("defense.fortification", PICKER_SECTION_FORTIFICATION, PICKER_ROW_BUNKER, "", DefenseKind::Bunker),
        ("defense.deployables", PICKER_SECTION_DEPLOYABLES, PICKER_ROW_DRAGON_TEETH,
            PICKER_ROW_CAPTION_DRAGON_TEETH, DefenseKind::DragonTeeth),
        ("defense.deployables", PICKER_SECTION_DEPLOYABLES, PICKER_ROW_MINEFIELD,
            PICKER_ROW_CAPTION_MINEFIELD, DefenseKind::Minefield),
    ] {
        add(sub, sub_label, "Defense", label, caption, P::Defense(kind));
    }
    add("defense.editing", "Editing", "Defense", PICKER_ROW_DEMOLISH, "", P::Demolish);
    out
}

/// The one adapter from construction data to the window: `player` rows of the published
/// [`BuildingLibrary`], then the tool rows (the registry only feeds their generic previews).
#[must_use]
pub fn library_model(
    registry: &BuildingDefinitionRegistry,
    library: &BuildingLibrary,
) -> LibraryModel {
    let mut drafts: Vec<Draft> = library
        .entries()
        .filter(|e| e.visibility == LibraryVisibility::Player)
        .map(|e| Draft {
            entry: LibEntry {
                key: e.id.clone(),
                sub: e.subcategory.clone(),
                label: e.label.clone(),
                caption: String::new(),
                action: PickerAction::Menu(e.menu_item()),
                facts: Some(facts_of(&e.preview, Some(e))),
                locked: e.locked_reason.clone(),
                icon: None,
                tip: String::new(),
            },
            tab_label: "",
            sub_label: "",
        })
        .collect();
    drafts.extend(tool_drafts(registry, library));
    for draft in &mut drafts {
        (draft.entry.icon, draft.entry.tip) = row_symbol(&draft.entry.action, library);
    }

    let mut tabs: Vec<LibTab> = library
        .categories
        .iter()
        .map(|c| LibTab {
            id: c.id.clone(),
            label: c.label.clone(),
            note: None,
            subs: c
                .subcategories
                .iter()
                .map(|s| LibSub { id: s.id.clone(), label: s.label.clone() })
                .collect(),
        })
        .collect();
    let named = |label: &str, id: &str| if label.is_empty() { id.to_string() } else { label.to_string() };
    for draft in &drafts {
        let sub = draft.entry.sub.as_str();
        let cat = category_of(sub);
        let at = tabs.iter().position(|t| t.id == cat).unwrap_or_else(|| {
            tabs.push(LibTab {
                id: cat.to_string(),
                label: named(draft.tab_label, cat),
                note: None,
                subs: Vec::new(),
            });
            tabs.len() - 1
        });
        if !tabs[at].subs.iter().any(|s| s.id == sub) {
            tabs[at].subs.push(LibSub { id: sub.to_string(), label: named(draft.sub_label, sub) });
        }
    }
    let entries: Vec<LibEntry> = drafts.into_iter().map(|d| d.entry).collect();
    for tab in &mut tabs {
        tab.subs.retain(|s| entries.iter().any(|e| e.sub == s.id));
        tab.note = match tab.id.as_str() {
            "land" => Some(PICKER_LAND_TOOLS_NOTE.to_string()),
            "defense" => Some(format!("{PICKER_DEFENSE_LEAD} {PICKER_DEFENSE_FOOTER_HINT}")),
            "industry" => Some("Place each supply-chain step separately; power loads sum on the grid.".into()),
            _ => None,
        };
    }
    tabs.retain(|t| !t.subs.is_empty());
    LibraryModel { tabs, entries }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeFilter {
    #[default]
    Any,
    Small,
    Medium,
    Large,
}

impl SizeFilter {
    const fn next(self) -> Self {
        match self {
            Self::Any => Self::Small,
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large => Self::Any,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Small => "up to 4 tiles",
            Self::Medium => "5-16 tiles",
            Self::Large => "over 16 tiles",
        }
    }

    fn admits(self, facts: Option<&CardFacts>) -> bool {
        if self == Self::Any {
            return true;
        }
        let Some(f) = facts else { return false };
        let tiles = f.footprint.0 * f.footprint.1;
        match self {
            Self::Any => true,
            Self::Small => tiles <= 4,
            Self::Medium => (5..=16).contains(&tiles),
            Self::Large => tiles > 16,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryFilter {
    sub: Option<String>,
    query: String,
    size: SizeFilter,
    style: Option<String>,
    unit: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusZone {
    Tabs,
    Subs,
    #[default]
    Grid,
}

/// Window state: filters, keyboard focus, recent and pinned (kept between sessions).
#[derive(Resource, Clone, Debug, Default)]
pub struct SimLibraryView {
    filter: LibraryFilter,
    zone: FocusZone,
    grid: usize,
    searching: bool,
    detail: Option<usize>,
    recent: Vec<String>,
    pinned: Vec<String>,
    /// Second card kept for a side-by-side comparison. At most one.
    compare: Option<String>,
    request: Option<LibraryControl>,
    shown: bool,
    slot: ToolContext,
    /// Card columns on this screen; 0 until the window has been fitted.
    cols: usize,
}

impl SimLibraryView {
    /// The Utilities window is up over the power sheet, so the armed line tool must not take
    /// map clicks (a click near an existing node would build a line).
    #[must_use]
    pub fn covers_line_tool(&self) -> bool {
        self.shown && self.slot == ToolContext::Utilities
    }

    fn with_picks(picks: &LibraryPicksR8) -> Self {
        let mut recent = picks.recent.clone();
        recent.truncate(RECENT_MAX);
        Self { recent, pinned: picks.pinned.clone(), ..default() }
    }

    fn cols(&self) -> usize {
        if self.cols == 0 { GRID_COLS } else { self.cols }
    }
}

/// The recent / pinned choices as last stored, and where.
#[derive(Resource, Clone, Debug)]
struct LibraryPicksFile {
    path: std::path::PathBuf,
    stored: LibraryPicksR8,
}

fn save_library_picks(view: Res<SimLibraryView>, mut file: ResMut<LibraryPicksFile>) {
    if view.recent == file.stored.recent && view.pinned == file.stored.pinned {
        return;
    }
    file.stored = LibraryPicksR8 { recent: view.recent.clone(), pinned: view.pinned.clone() };
    if let Err(err) = file.stored.save(&file.path) {
        warn!("library picks not saved: {err}");
    }
}

fn current_tab<'a>(model: &'a LibraryModel, tab: &str) -> Option<&'a LibTab> {
    model.tabs.iter().find(|t| t.id == tab).or_else(|| model.tabs.first())
}

/// Entry indices the grid shows. A search runs over every tab.
fn visible_entries(model: &LibraryModel, tab: &str, filter: &LibraryFilter) -> Vec<usize> {
    let Some(tab) = current_tab(model, tab) else { return Vec::new() };
    let query = filter.query.trim().to_lowercase();
    let sub = filter.sub.as_deref().filter(|s| tab.subs.iter().any(|t| t.id == *s));
    let mut out = Vec::new();
    for t in &model.tabs {
        if query.is_empty() && t.id != tab.id {
            continue;
        }
        for s in &t.subs {
            if query.is_empty() && sub.is_some_and(|want| want != s.id) {
                continue;
            }
            for (i, e) in model.entries.iter().enumerate().filter(|(_, e)| e.sub == s.id) {
                let facts = e.facts.as_ref();
                let found = query.is_empty() || {
                    let mut hay = format!("{} {} {}", e.label, s.label, e.caption);
                    if let Some(f) = facts {
                        for word in f.outputs.iter().chain(f.units.iter().map(|u| &u.0)) {
                            hay.push(' ');
                            hay.push_str(word);
                        }
                    }
                    hay.to_lowercase().contains(&query)
                };
                let style_ok = filter.style.is_none() || facts.and_then(|f| f.style.as_ref()) == filter.style.as_ref();
                let unit_ok = filter.unit.as_ref().is_none_or(|u| {
                    facts.is_some_and(|f| f.units.iter().any(|(name, _)| name == u))
                });
                if found && style_ok && unit_ok && filter.size.admits(facts) {
                    out.push(i);
                }
            }
        }
    }
    out
}

/// None -> first value -> ... -> None.
fn cycle(current: Option<&String>, mut values: Vec<String>) -> Option<String> {
    values.sort();
    values.dedup();
    let next = current.map_or(0, |c| values.iter().position(|v| v == c).map_or(0, |i| i + 1));
    values.into_iter().nth(next)
}

/// Why a card cannot be picked now: locked first, then material.
fn entry_block(entry: &LibEntry, stock: Option<&BTreeMap<String, u32>>) -> Option<String> {
    entry.locked.clone().or_else(|| disabled_reason(&entry.action, stock))
}

fn disabled_reason(action: &PickerAction, stock: Option<&BTreeMap<String, u32>>) -> Option<String> {
    let PickerAction::Menu(item) = action else { return None };
    let a = affordability(&item.bill, stock);
    (!a.affordable).then(|| format!("Not enough material in your depots ({})", a.text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibNav {
    Left,
    Right,
    Up,
    Down,
    Next,
    Prev,
    Activate,
    Pin,
    Compare,
}

/// Keyboard focus model: tabs, subcategory list, grid. Selection follows focus in the first two.
fn navigate(view: &mut SimLibraryView, tab: &mut String, model: &LibraryModel, nav: LibNav) {
    use FocusZone as Z;
    let Some(current) = current_tab(model, tab) else { return };
    let visible = visible_entries(model, tab, &view.filter);
    let tab_at = model.tabs.iter().position(|t| t.id == current.id).unwrap_or(0);
    let sub_at = view
        .filter
        .sub
        .as_ref()
        .and_then(|s| current.subs.iter().position(|t| t.id == *s))
        .map_or(0, |i| i + 1);
    let cols = view.cols();
    let g = view.grid.min(visible.len().saturating_sub(1));
    view.grid = g;
    let set_sub = |view: &mut SimLibraryView, at: usize| {
        view.filter.sub = at.checked_sub(1).map(|i| current.subs[i].id.clone());
        view.grid = 0;
    };
    let mut set_tab = |view: &mut SimLibraryView, at: usize| {
        *tab = model.tabs[at].id.clone();
        view.filter.sub = None;
        view.grid = 0;
    };
    match (view.zone, nav) {
        (Z::Tabs, LibNav::Next) | (Z::Grid, LibNav::Prev) => view.zone = Z::Subs,
        (Z::Subs, LibNav::Next) | (Z::Tabs, LibNav::Prev) => view.zone = Z::Grid,
        (Z::Grid, LibNav::Next) | (Z::Subs, LibNav::Prev) => view.zone = Z::Tabs,
        (Z::Tabs, LibNav::Left) => set_tab(view, tab_at.saturating_sub(1)),
        (Z::Tabs, LibNav::Right) => set_tab(view, (tab_at + 1).min(model.tabs.len() - 1)),
        (Z::Tabs, LibNav::Down | LibNav::Activate) => view.zone = Z::Subs,
        (Z::Subs, LibNav::Up) if sub_at == 0 => view.zone = Z::Tabs,
        (Z::Subs, LibNav::Up) => set_sub(view, sub_at - 1),
        (Z::Subs, LibNav::Down) => set_sub(view, (sub_at + 1).min(current.subs.len())),
        (Z::Subs, LibNav::Right | LibNav::Activate) => view.zone = Z::Grid,
        (Z::Grid, LibNav::Left) if g % cols == 0 => view.zone = Z::Subs,
        (Z::Grid, LibNav::Left) => view.grid = g - 1,
        (Z::Grid, LibNav::Right) if g + 1 < visible.len() => view.grid = g + 1,
        (Z::Grid, LibNav::Up) if g < cols => view.zone = Z::Tabs,
        (Z::Grid, LibNav::Up) => view.grid = g - cols,
        (Z::Grid, LibNav::Down) if !visible.is_empty() => {
            view.grid = (g + cols).min(visible.len() - 1);
        }
        (Z::Grid, LibNav::Activate) => {
            view.request = visible.get(g).map(|i| LibraryControl::Activate(*i));
        }
        (Z::Grid, LibNav::Pin) => view.request = visible.get(g).map(|i| LibraryControl::Pin(*i)),
        (Z::Grid, LibNav::Compare) => view.request = visible.get(g).map(|i| LibraryControl::Compare(*i)),
        _ => {}
    }
    if view.zone == Z::Grid {
        let shown = visible_entries(model, tab, &view.filter);
        view.detail = shown.get(view.grid).copied();
    }
}

type ListStamp = (u64, String, LibraryFilter, bool, Vec<String>, Vec<String>, Option<String>);

/// The model and what was last painted from it.
#[derive(Resource, Default)]
pub struct SimBuildPickerCache {
    model: LibraryModel,
    /// [`BuildingLibrary::revision`] the model was built from.
    revision: u64,
    built: Option<ListStamp>,
    visible: Vec<usize>,
    detail_built: Option<(u64, usize, bool, Option<String>, Option<String>)>,
}

pub fn spawn_sim_build_picker_panel(
    mut commands: Commands,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
) {
    let kit = UiKit::new(&palette, mono.0.clone());
    let row = |wrap: bool| Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        flex_wrap: if wrap { FlexWrap::Wrap } else { FlexWrap::NoWrap },
        column_gap: Val::Px(GAP),
        row_gap: Val::Px(GAP),
        flex_shrink: 0.0,
        ..default()
    };
    let column = |width: f32| {
        scroll_column_bundle(Node {
            width: Val::Px(width),
            height: Val::Percent(100.0),
            min_height: Val::Px(0.0),
            row_gap: Val::Px(GAP),
            flex_shrink: 0.0,
            ..default()
        })
    };
    commands
        .spawn((
            panel_bundle(
                &palette,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(BUILD_PICKER_SHEET_W_PX),
                    height: Val::Px(BUILD_PICKER_MAX_H_PX),
                    max_height: Val::Percent(85.0),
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
            root.spawn((row(true), LibraryPane::Tabs));
            root.spawn((row(true), LibraryPane::Bar));
            root.spawn((row(true), LibraryPane::Quick));
            root.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(SECTION_GAP),
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                ..default()
            })
            .with_children(|body| {
                body.spawn((column(SUBS_W_PX), LibraryPane::Subs));
                body.spawn((
                    column(GRID_COLS as f32 * CARD_W_PX + (GRID_COLS + 1) as f32 * GAP),
                    LibraryPane::Grid,
                ))
                .insert(Node {
                    // Takes what the side panes leave, so cards wrap on narrow screens.
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    height: Val::Percent(100.0),
                    min_height: Val::Px(0.0),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    align_content: AlignContent::FlexStart,
                    column_gap: Val::Px(GAP),
                    row_gap: Val::Px(GAP),
                    padding: UiRect::all(Val::Px(GAP * 0.5)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                });
                body.spawn((column(DETAIL_W_PX), LibraryPane::Detail))
                    .insert(Node {
                        width: Val::Px(DETAIL_W_PX),
                        overflow: Overflow::scroll_y(),
                        min_height: Val::Px(0.0),
                        ..default()
                    });
            });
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
    mut power_sheet: ResMut<crate::gui::hud::sim_power_tool_sheet::SimPowerToolSheetState>,
    mut view: ResMut<SimLibraryView>,
    mut root: Query<(&mut Node, &mut Visibility, Option<&crate::gui::hud::panel_drag::HudPanelDrag>), With<SimBuildPickerPanelRoot>>,
    mut title: Query<&mut Text, With<PickerTitle>>,
) {
    // The Utilities library lists the power lines itself; their sheet follows once it closes.
    power_sheet.cover(picker.open && picker.anchor_slot == ToolContext::Utilities);
    let Ok((mut node, mut vis, drag)) = root.single_mut() else {
        view.shown = false;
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
    view.shown = show;
    if !show || view.slot != picker.anchor_slot {
        view.slot = picker.anchor_slot;
        view.filter = LibraryFilter::default();
        view.searching = false;
        view.zone = FocusZone::Grid;
        view.grid = 0;
        view.detail = None;
    }
    if !show {
        return;
    }
    // Level with the top of the rail so the window fits whichever slot opened it.
    let anchor = crate::gui::hud::panel_drag::HudPanelDrag::place(
        build_rail_slot_anchor_xy(ToolContext::Roads, false),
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

fn fit_sim_library_window(
    window: Query<&Window, With<PrimaryWindow>>,
    mut view: ResMut<SimLibraryView>,
    mut root: Query<&mut Node, With<SimBuildPickerPanelRoot>>,
) {
    let (Ok(window), Ok(mut node)) = (window.single(), root.single_mut()) else {
        return;
    };
    let (size, cols) = window_fit(Vec2::new(window.width(), window.height()));
    if node.width != Val::Px(size.x) || node.height != Val::Px(size.y) {
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
    }
    if view.cols != cols {
        view.cols = cols;
    }
}

pub fn refresh_sim_library_model(
    registry: Res<BuildingDefinitionRegistry>,
    library: Res<BuildingLibrary>,
    mut cache: ResMut<SimBuildPickerCache>,
    mut view: ResMut<SimLibraryView>,
) {
    if cache.revision == library.revision {
        return;
    }
    cache.model = library_model(&registry, &library);
    cache.revision = library.revision;
    clear_missing_compare_key(&mut view, &cache.model);
}

/// Keep a comparison reference while it is only filtered out. Drop it when the model no longer has that key.
pub fn clear_missing_compare_key(view: &mut SimLibraryView, model: &LibraryModel) {
    if view
        .compare
        .as_ref()
        .is_some_and(|key| !model.entries.iter().any(|entry| entry.key == *key))
    {
        view.compare = None;
    }
}

fn footprint_occupied(facts: &CardFacts, x: u32, y: u32) -> bool {
    let (width, depth) = facts.footprint;
    if width == 0 || depth == 0 || x >= width || y >= depth {
        return false;
    }
    if facts.footprint_cells.len() == (width * depth) as usize {
        facts.footprint_cells[(y * width + x) as usize] != 0
    } else {
        true
    }
}

fn spawn_footprint_preview(
    parent: &mut ChildSpawnerCommands<'_>,
    kit: &UiKit,
    facts: &CardFacts,
    caption: &str,
    max_px: f32,
) {
    let (width, depth) = facts.footprint;
    parent.spawn((
        Text::new(caption),
        kit.text_font(FONT_SMALL),
        TextColor(kit.palette.bevy_primary_text()),
        Node { width: Val::Percent(100.0), ..default() },
    ));
    if width == 0 || depth == 0 {
        parent.spawn((
            Text::new("Footprint unavailable"),
            kit.text_font(FONT_SMALL),
            TextColor(kit.palette.bevy_text_muted()),
        ));
        return;
    }
    let cell = (max_px / width.max(depth) as f32).clamp(3.0, 10.0);
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(1.0),
            padding: UiRect::all(Val::Px(2.0)),
            border: UiRect::all(Val::Px(1.0)),
            flex_shrink: 0.0,
            ..default()
        })
        .insert(BorderColor::all(kit.palette.bevy_border_subtle()))
        .with_children(|grid| {
            for y in 0..depth {
                grid.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(1.0),
                    ..default()
                })
                .with_children(|row| {
                    for x in 0..width {
                        let filled = footprint_occupied(facts, x, y);
                        row.spawn((
                            Node {
                                width: Val::Px(cell),
                                height: Val::Px(cell),
                                ..default()
                            },
                            BackgroundColor(if filled {
                                kit.palette.bevy_accent_terminal()
                            } else {
                                kit.palette.bevy_hud_panel_fill()
                            }),
                        ));
                    }
                });
            }
        });
}

fn spawn_card(
    grid: &mut ChildSpawnerCommands<'_>,
    kit: &UiKit,
    idx: usize,
    entry: &LibEntry,
    thumbnail: Option<Handle<Image>>,
    pinned: bool,
    comparing: bool,
) {
    let text = kit.palette.bevy_primary_text();
    let bill = match &entry.action {
        PickerAction::Menu(m) => m.bill.clone(),
        _ => Vec::new(),
    };
    let mut card = spawn_list_button(grid, kit, &entry.label, UiButton::default(), PickerItem(idx));
    card.insert((
        Node {
            width: Val::Px(CARD_W_PX),
            min_height: Val::Px(CARD_H_PX),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::FlexStart,
            align_items: AlignItems::FlexStart,
            padding: UiRect::all(Val::Px(GAP)),
            row_gap: Val::Px(GAP),
            border: UiRect::all(Val::Px(1.0)),
            overflow: Overflow::visible(),
            ..default()
        },
        Outline::new(Val::Px(2.0), Val::Px(0.0), Color::NONE),
    ));
    if !entry.tip.is_empty() {
        card.insert(UiTooltip(entry.tip.clone()));
    }
    card.with_children(|b| {
        if let Some(why) = &entry.locked {
            b.spawn((
                UiButtonLabel,
                Text::new(format!("Locked. {why}")),
                kit.text_font(FONT_SMALL),
                TextColor(kit.palette.bevy_accent_hot()),
            ));
        }
        if !bill.is_empty() {
            b.spawn((
                UiButtonLabel,
                PickerReq(idx),
                Text::new(affordability(&bill, None).text),
                kit.text_font(FONT_SMALL),
                TextColor(text),
            ));
        }
        let picture = |size: f32| Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() };
        if let Some(image) = thumbnail {
            b.spawn((picture(THUMB_PX), ImageNode::new(image)));
        } else if let Some(icon) = entry.icon {
            b.spawn((picture(PICKER_ICON_PX), PowerHudDrawnIcon(icon), ImageNode::default()));
        }
        if let Some(f) = &entry.facts {
            spawn_footprint_preview(
                b,
                kit,
                f,
                &format!("{} × {} tiles", f.footprint.0, f.footprint.1),
                64.0,
            );
            b.spawn((
                UiButtonLabel,
                Text::new(format!("Cost {}", f.cost)),
                kit.text_font(FONT_BODY),
                TextColor(text),
            ));
            let power = if f.power_generation > 0.0 {
                format!("Makes {:.0} MW · {} workers", f.power_generation, f.workers)
            } else {
                format!("Draws {:.0} MW · {} workers", f.power_draw, f.workers)
            };
            b.spawn((
                UiButtonLabel,
                Text::new(power),
                kit.text_font(FONT_SMALL),
                TextColor(text),
            ));
        } else if !entry.caption.is_empty() {
            b.spawn((
                UiButtonLabel,
                Text::new(entry.caption.clone()),
                kit.text_font(FONT_SMALL),
                TextColor(text),
            ));
        }
        b.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(GAP),
            flex_wrap: FlexWrap::Wrap,
            ..default()
        })
        .with_children(|actions| {
            spawn_control(
                actions,
                kit,
                if pinned { "Unpin" } else { "Pin" },
                UiButtonVariant::Normal,
                pinned,
                LibraryControl::Pin(idx),
            );
            spawn_control(
                actions,
                kit,
                if comparing { "Clear" } else { "Compare" },
                UiButtonVariant::Normal,
                comparing,
                LibraryControl::Compare(idx),
            );
        });
    });
}

fn spawn_control(
    parent: &mut ChildSpawnerCommands<'_>,
    kit: &UiKit,
    label: &str,
    variant: UiButtonVariant,
    selected: bool,
    control: LibraryControl,
) {
    spawn_button(parent, kit, label, UiButton::new(variant).selected(selected), control)
        .insert(Outline::new(Val::Px(2.0), Val::Px(0.0), Color::NONE));
}

/// Rebuild the panes when the tab, filters, recent / pinned or catalog change.
pub fn rebuild_sim_build_picker_panel_list(
    mut commands: Commands,
    picker: Res<SimBuildPickerState>,
    view: Res<SimLibraryView>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
    mut cache: ResMut<SimBuildPickerCache>,
    panes: Query<(Entity, &LibraryPane)>,
    assets: Option<Res<AssetServer>>,
) {
    if !picker.open {
        return;
    }
    if panes.is_empty() {
        cache.built = None;
        return;
    }
    let stamp: ListStamp = (
        cache.revision,
        picker.tab.clone(),
        view.filter.clone(),
        view.searching,
        view.recent.clone(),
        view.pinned.clone(),
        view.compare.clone(),
    );
    if cache.built.as_ref() == Some(&stamp) {
        return;
    }
    let scrolled_away = cache.built.as_ref().is_none_or(|old| old.1 != stamp.1 || old.2 != stamp.2);
    cache.built = Some(stamp);
    cache.detail_built = None;
    cache.visible = visible_entries(&cache.model, &picker.tab, &view.filter);
    let model = &cache.model;
    let tab = current_tab(model, &picker.tab);
    let kit = UiKit::new(&palette, mono.0.clone());
    for (pane_entity, pane) in &panes {
        if *pane == LibraryPane::Detail {
            continue;
        }
        commands.entity(pane_entity).despawn_related::<Children>();
        if scrolled_away && *pane == LibraryPane::Grid {
            commands.entity(pane_entity).insert(ScrollPosition::default());
        }
        commands.entity(pane_entity).with_children(|p| match pane {
            LibraryPane::Tabs => {
                for t in &model.tabs {
                    let on = tab.is_some_and(|c| c.id == t.id);
                    spawn_control(p, &kit, &t.label, UiButtonVariant::Tab, on, LibraryControl::Tab(t.id.clone()));
                }
            }
            LibraryPane::Bar => {
                let cursor = if view.searching { "_" } else { "" };
                let search = if view.filter.query.is_empty() && !view.searching {
                    "Search ( / )".to_string()
                } else {
                    format!("Search: {}{cursor}", view.filter.query)
                };
                let any = |v: &Option<String>| v.clone().unwrap_or_else(|| "any".into());
                for (label, on, control) in [
                    (search, view.searching, LibraryControl::Search),
                    (format!("Size: {}", view.filter.size.label()), view.filter.size != SizeFilter::Any, LibraryControl::Size),
                    (format!("Style: {}", any(&view.filter.style)), view.filter.style.is_some(), LibraryControl::Style),
                    (format!("Unit: {}", any(&view.filter.unit)), view.filter.unit.is_some(), LibraryControl::Unit),
                ] {
                    spawn_control(p, &kit, &label, UiButtonVariant::Normal, on, control);
                }
            }
            LibraryPane::Quick => {
                let pinned = view.pinned.iter().map(|k| ("Pinned", k));
                let recent = view.recent.iter().filter(|k| !view.pinned.contains(k)).map(|k| ("Recent", k));
                for (kind, key) in pinned.chain(recent) {
                    if let Some(i) = model.entries.iter().position(|e| &e.key == key) {
                        let label = format!("{kind}: {}", model.entries[i].label);
                        spawn_control(p, &kit, &label, UiButtonVariant::Normal, false, LibraryControl::Activate(i));
                    }
                }
            }
            LibraryPane::Subs => {
                let Some(tab) = tab else { return };
                let chosen = view.filter.sub.as_ref().filter(|s| tab.subs.iter().any(|t| &t.id == *s));
                spawn_control(p, &kit, "All", UiButtonVariant::Tab, chosen.is_none(), LibraryControl::Sub(None));
                for s in &tab.subs {
                    let on = chosen == Some(&s.id);
                    spawn_control(p, &kit, &s.label, UiButtonVariant::Tab, on, LibraryControl::Sub(Some(s.id.clone())));
                }
                if let Some(note) = &tab.note {
                    spawn_note(p, &kit, note, true, ());
                }
            }
            LibraryPane::Grid => {
                if cache.visible.is_empty() {
                    spawn_note(p, &kit, PICKER_EMPTY_CATEGORY, true, ());
                }
                for &i in &cache.visible {
                    let entry = &model.entries[i];
                    let thumbnail = entry
                        .facts
                        .as_ref()
                        .and_then(|f| f.thumbnail.clone())
                        .zip(assets.as_deref())
                        .map(|(path, server)| server.load::<Image>(path));
                    let pinned = view.pinned.iter().any(|k| k == &entry.key);
                    let comparing = view.compare.as_deref() == Some(entry.key.as_str());
                    spawn_card(p, &kit, i, entry, thumbnail, pinned, comparing);
                }
            }
            LibraryPane::Detail => {}
        });
    }
}

/// Detail of the selected card (click or keyboard), else the first one shown.
pub fn sync_sim_library_detail(
    mut commands: Commands,
    view: Res<SimLibraryView>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
    mut cache: ResMut<SimBuildPickerCache>,
    panes: Query<(Entity, &LibraryPane)>,
) {
    if !view.shown {
        return;
    }
    let Some(pane) = panes.iter().find(|(_, p)| **p == LibraryPane::Detail).map(|(e, _)| e) else {
        return;
    };
    let target = view
        .detail
        .filter(|i| *i < cache.model.entries.len())
        .or_else(|| cache.visible.first().copied());
    let Some(idx) = target else {
        if cache.detail_built.take().is_some() {
            commands.entity(pane).despawn_related::<Children>();
        }
        return;
    };
    let Some(entry) = cache.model.entries.get(idx) else { return };
    let stock = snapshot.as_deref().and_then(|s| player_depot_stock(&s.0));
    let pinned = view.pinned.contains(&entry.key);
    let reason = entry_block(entry, stock.as_ref());
    let stamp = (cache.revision, idx, pinned, reason.clone(), view.compare.clone());
    if cache.detail_built.as_ref() == Some(&stamp) {
        return;
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    let comparing = view.compare.as_deref() == Some(entry.key.as_str());
    let compare_entry = view.compare.as_ref().and_then(|key| {
        cache.model.entries.iter().find(|other| other.key == *key && other.key != entry.key)
    });
    commands.entity(pane).despawn_related::<Children>();
    commands.entity(pane).with_children(|p| {
        spawn_section_header(p, &kit, &entry.label);
        if let Some(reason) = &reason {
            spawn_note(p, &kit, &format!("Unavailable: {reason}"), false, ());
        }
        if !entry.caption.is_empty() {
            spawn_note(p, &kit, &entry.caption, false, ());
        }
        if let Some(f) = &entry.facts {
            spawn_footprint_preview(
                p,
                &kit,
                f,
                &format!("Footprint {} × {} tiles", f.footprint.0, f.footprint.1),
                FOOTPRINT_PREVIEW_PX,
            );
            spawn_label_row(p, &kit, "Cost", &f.cost.to_string(), ());
            spawn_label_row(p, &kit, "Power draw", &format!("{:.0} MW", f.power_draw), ());
            if f.power_generation > 0.0 {
                spawn_label_row(p, &kit, "Makes", &format!("{:.0} MW", f.power_generation), ());
            }
            spawn_label_row(p, &kit, "Workers", &f.workers.to_string(), ());
            if let Some(chain) = &f.chain {
                spawn_label_row(p, &kit, "Supply", chain, ());
            }
            if !f.outputs.is_empty() {
                spawn_label_row(p, &kit, "Outputs", &f.outputs.join(", "), ());
            }
            for (name, count) in &f.units {
                spawn_label_row(p, &kit, name, &format!("×{count}"), ());
            }
            if let Some(style) = &f.style {
                spawn_label_row(p, &kit, "Style", style, ());
            }
            if !f.research.is_empty() {
                spawn_label_row(p, &kit, "Research", &f.research.join(", "), ());
            }
            if let Some(other) = compare_entry {
                spawn_section_header(p, &kit, &format!("Compare with {}", other.label));
                if let (Some(a), Some(b)) = (&entry.facts, &other.facts) {
                    spawn_footprint_preview(
                        p,
                        &kit,
                        b,
                        &format!("{} · {} × {} tiles", other.label, b.footprint.0, b.footprint.1),
                        FOOTPRINT_PREVIEW_PX,
                    );
                    spawn_label_row(
                        p,
                        &kit,
                        "Footprint",
                        &format!("{}×{} vs {}×{}", a.footprint.0, a.footprint.1, b.footprint.0, b.footprint.1),
                        (),
                    );
                    spawn_label_row(p, &kit, "Cost", &format!("{} vs {}", a.cost, b.cost), ());
                    spawn_label_row(
                        p,
                        &kit,
                        "Power",
                        &format!("{:.0} vs {:.0} MW", a.power_draw, b.power_draw),
                        (),
                    );
                    spawn_label_row(p, &kit, "Workers", &format!("{} vs {}", a.workers, b.workers), ());
                } else {
                    spawn_note(p, &kit, "Comparison facts unavailable", false, ());
                }
            } else if view.compare.is_some() && compare_entry.is_none() && !comparing {
                spawn_note(p, &kit, "Comparison reference is no longer in the catalog", false, ());
            }
            if !f.description.is_empty() && f.description != entry.label {
                spawn_note(p, &kit, &f.description, false, ());
            }
        }
        if reason.is_none() {
            spawn_control(p, &kit, "Use", UiButtonVariant::Primary, false, LibraryControl::Activate(idx));
        }
        spawn_control(
            p,
            &kit,
            if pinned { "Unpin  (I)" } else { "Pin  (I)" },
            UiButtonVariant::Normal,
            pinned,
            LibraryControl::Pin(idx),
        );
        spawn_control(
            p,
            &kit,
            if comparing { "Clear compare  (C)" } else { "Compare  (C)" },
            UiButtonVariant::Normal,
            comparing,
            LibraryControl::Compare(idx),
        );
    });
    cache.detail_built = Some(stamp);
}

/// Highlight the armed tool's card, and gate cards on the player's depot stock — in place.
pub fn sync_sim_build_picker_panel_selection(
    tool: Res<ActiveBuildTool>,
    cache: Res<SimBuildPickerCache>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut items: Query<(&PickerItem, &mut UiButton)>,
    mut reqs: Query<(&PickerReq, &mut Text)>,
) {
    let stock = snapshot.as_deref().and_then(|s| player_depot_stock(&s.0));
    for (item, mut btn) in &mut items {
        let Some(entry) = cache.model.entries.get(item.0) else { continue };
        let sel = entry.action.is_selected(&tool);
        let disabled = entry_block(entry, stock.as_ref()).is_some();
        if btn.selected != sel || btn.disabled != disabled {
            btn.selected = sel;
            btn.disabled = disabled;
        }
    }
    for (req, mut text) in &mut reqs {
        let Some(PickerAction::Menu(m)) = cache.model.entries.get(req.0).map(|e| &e.action) else {
            continue;
        };
        let next = affordability(&m.bill, stock.as_ref()).text;
        if text.0 != next {
            text.0 = next;
        }
    }
}

/// Focus ring on the keyboard-focused tab, subcategory or card; keeps that card in view.
pub fn sync_sim_library_focus_ring(
    view: Res<SimLibraryView>,
    picker: Res<SimBuildPickerState>,
    cache: Res<SimBuildPickerCache>,
    palette: Res<UiPalette>,
    mut focusables: Query<
        (Option<&LibraryControl>, Option<&PickerItem>, &mut Outline),
        Or<(With<LibraryControl>, With<PickerItem>)>,
    >,
    mut panes: Query<(&LibraryPane, &ComputedNode, &mut ScrollPosition)>,
    mut last: Local<usize>,
) {
    if !view.shown {
        return;
    }
    let Some(tab) = current_tab(&cache.model, &picker.tab) else { return };
    let sub = view.filter.sub.as_ref().filter(|s| tab.subs.iter().any(|t| &t.id == *s));
    let card = cache.visible.get(view.grid).copied();
    for (control, item, mut outline) in &mut focusables {
        let on = !view.searching
            && match view.zone {
                FocusZone::Tabs => matches!(control, Some(LibraryControl::Tab(id)) if *id == tab.id),
                FocusZone::Subs => matches!(control, Some(LibraryControl::Sub(id)) if id.as_ref() == sub),
                FocusZone::Grid => item.is_some_and(|i| Some(i.0) == card),
            };
        let color = if on { palette.bevy_accent_hot() } else { Color::NONE };
        if outline.color != color {
            outline.color = color;
        }
    }
    if view.zone != FocusZone::Grid || *last == view.grid {
        return;
    }
    *last = view.grid;
    for (pane, node, mut scroll) in &mut panes {
        if *pane != LibraryPane::Grid {
            continue;
        }
        let height = node.size().y * node.inverse_scale_factor;
        let top = (view.grid / view.cols()) as f32 * (CARD_H_PX + GAP);
        let low = (top + CARD_H_PX + GAP - height).max(0.0);
        scroll.0.y = scroll.0.y.min(top).max(low);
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
    items: Query<(&DeprecatedInteraction, &PickerItem), Changed<DeprecatedInteraction>>,
    controls: Query<(&DeprecatedInteraction, &UiButton, &LibraryControl), Changed<DeprecatedInteraction>>,
    mut view: ResMut<SimLibraryView>,
    mut tool: ResMut<ActiveBuildTool>,
    mut picker: ResMut<SimBuildPickerState>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut guard: Local<(bool, bool)>,
) {
    let (was_open, block) = &mut *guard;
    if swallow_opening_press(picker.open, mouse.pressed(MouseButton::Left), was_open, block) {
        return;
    }
    // Search swallows every key, so a click anywhere else ends it. A press on the search field
    // queues `Search` below, which turns it back on before the window repaints.
    if view.searching && mouse.just_pressed(MouseButton::Left) {
        view.searching = false;
    }
    for (interaction, btn) in &close {
        if ui_button_fired(interaction, btn) {
            picker.close();
            tool.close_submenus();
        }
    }
    // Hover only highlights: the way to the Pin button must not change which card it pins.
    // A disabled card can still be selected, to read why.
    for (interaction, item) in &items {
        if *interaction == DeprecatedInteraction::Pressed {
            view.request = Some(LibraryControl::Card(item.0));
        }
    }
    for (interaction, btn, control) in &controls {
        if ui_button_fired(interaction, btn) {
            view.request = Some(control.clone());
        }
    }
}

/// Owner of the queued window request (from clicks and keys).
pub fn apply_sim_library_request(
    mut view: ResMut<SimLibraryView>,
    cache: Res<SimBuildPickerCache>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut tool: ResMut<ActiveBuildTool>,
    mut picker: ResMut<SimBuildPickerState>,
    mut pending: ResMut<PendingConstructionQueue>,
) {
    let Some(request) = view.request.take() else { return };
    let facts = || cache.model.entries.iter().filter_map(|e| e.facts.as_ref());
    if request != LibraryControl::Search {
        view.searching = false;
    }
    let request = match request {
        LibraryControl::Card(idx) => {
            let selected = view
                .detail
                .filter(|i| *i < cache.model.entries.len())
                .or_else(|| cache.visible.first().copied());
            if selected != Some(idx) {
                view.detail = Some(idx);
                view.zone = FocusZone::Grid;
                if let Some(at) = cache.visible.iter().position(|i| *i == idx) {
                    view.grid = at;
                }
                return;
            }
            LibraryControl::Activate(idx)
        }
        other => other,
    };
    match request {
        // Turned into `Activate` above.
        LibraryControl::Card(_) => {}
        LibraryControl::Tab(id) => {
            picker.tab = id;
            view.filter.sub = None;
            view.filter.query.clear();
            view.grid = 0;
            view.detail = None;
        }
        LibraryControl::Sub(sub) => {
            view.filter.sub = sub;
            view.filter.query.clear();
            view.grid = 0;
            view.detail = None;
        }
        LibraryControl::Search => view.searching = true,
        LibraryControl::Size => view.filter.size = view.filter.size.next(),
        LibraryControl::Style => {
            let values = facts().filter_map(|f| f.style.clone()).collect();
            view.filter.style = cycle(view.filter.style.as_ref(), values);
        }
        LibraryControl::Unit => {
            let values = facts().flat_map(|f| f.units.iter().map(|u| u.0.clone())).collect();
            view.filter.unit = cycle(view.filter.unit.as_ref(), values);
        }
        LibraryControl::Compare(idx) => {
            let Some(key) = cache.model.entries.get(idx).map(|e| e.key.clone()) else { return };
            view.compare = if view.compare.as_deref() == Some(key.as_str()) { None } else { Some(key) };
            view.detail = Some(idx);
        }
        LibraryControl::Pin(idx) => {
            let Some(key) = cache.model.entries.get(idx).map(|e| e.key.clone()) else { return };
            view.detail = Some(idx);
            if let Some(at) = view.pinned.iter().position(|k| *k == key) {
                view.pinned.remove(at);
            } else {
                view.pinned.push(key);
            }
        }
        LibraryControl::Activate(idx) => {
            let Some(entry) = cache.model.entries.get(idx) else { return };
            let stock = snapshot.as_deref().and_then(|s| player_depot_stock(&s.0));
            if entry_block(entry, stock.as_ref()).is_some() {
                view.detail = Some(idx);
                return;
            }
            entry.action.apply(&mut tool, &mut pending);
            view.recent.retain(|k| *k != entry.key);
            view.recent.insert(0, entry.key.clone());
            view.recent.truncate(RECENT_MAX);
            picker.close();
            tool.close_submenus();
        }
    }
}

/// Keys of the open window, taken before game hotkeys see them. Tab / Shift+Tab moves between
/// tabs, list and grid; arrows move; Enter picks; I pins; `/` searches.
pub fn sim_library_keyboard(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut events: MessageReader<KeyboardInput>,
    mut picker: ResMut<SimBuildPickerState>,
    mut view: ResMut<SimLibraryView>,
    cache: Res<SimBuildPickerCache>,
) {
    if !picker.open || !view.shown {
        events.clear();
        return;
    }
    if view.searching {
        for ev in events.read().filter(|e| e.state == ButtonState::Pressed) {
            match &ev.logical_key {
                Key::Escape => {
                    view.searching = false;
                    view.filter.query.clear();
                }
                Key::Enter | Key::Tab => {
                    view.searching = false;
                    view.zone = FocusZone::Grid;
                }
                Key::Backspace => {
                    view.filter.query.pop();
                }
                _ => {
                    if let Some(text) = &ev.text {
                        view.filter.query.extend(text.chars().filter(|c| !c.is_control()));
                        view.grid = 0;
                        view.detail = None;
                    }
                }
            }
        }
        // Typing must not drive the camera, the clock or the Esc cascade.
        keys.reset_all();
        return;
    }
    events.clear();
    if keys.just_pressed(KeyCode::Slash) {
        keys.reset(KeyCode::Slash);
        view.searching = true;
        return;
    }
    let back = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (code, nav) in [
        (KeyCode::Tab, if back { LibNav::Prev } else { LibNav::Next }),
        (KeyCode::ArrowLeft, LibNav::Left),
        (KeyCode::ArrowRight, LibNav::Right),
        (KeyCode::ArrowUp, LibNav::Up),
        (KeyCode::ArrowDown, LibNav::Down),
        (KeyCode::Enter, LibNav::Activate),
        (LIB_PIN_KEY, LibNav::Pin),
        (LIB_COMPARE_KEY, LibNav::Compare),
    ] {
        if keys.just_pressed(code) {
            keys.reset(code);
            navigate(&mut view, &mut picker.tab, &cache.model, nav);
        }
    }
}

/// Drop widget focus when the window opens so Enter does not also press the button behind it.
fn release_focus_for_library(
    view: Res<SimLibraryView>,
    focus: Option<ResMut<InputFocus>>,
    mut was_shown: Local<bool>,
) {
    if view.shown && !*was_shown {
        if let Some(mut focus) = focus {
            focus.clear();
        }
    }
    *was_shown = view.shown;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::load_building_definitions_from_dir;
    use crate::construction::library_taxonomy::{
        build_library, LibraryTaxonomy, LIBRARY_TAXONOMY_RON,
    };
    use crate::gui::style::widgets::test_support::init_ok;

    fn taxonomy() -> LibraryTaxonomy {
        LibraryTaxonomy::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY_TAXONOMY_RON))
            .expect("taxonomy")
    }

    fn catalog() -> BuildingDefinitionRegistry {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/configs/buildings");
        load_building_definitions_from_dir(&dir)
    }

    fn library_of(reg: &BuildingDefinitionRegistry) -> BuildingLibrary {
        build_library(reg, &taxonomy(), None, None)
    }

    fn model_of(reg: &BuildingDefinitionRegistry) -> LibraryModel {
        library_model(reg, &library_of(reg))
    }

    fn in_tab<'a>(model: &'a LibraryModel, tab: &str) -> Vec<&'a LibEntry> {
        visible_entries(model, tab, &LibraryFilter::default())
            .into_iter()
            .map(|i| &model.entries[i])
            .collect()
    }

    fn building_ids(model: &LibraryModel, tab: &str) -> Vec<String> {
        in_tab(model, tab)
            .iter()
            .filter_map(|e| match &e.action {
                PickerAction::Menu(MenuItem { pick: MenuPick::Building(_, p), .. }) => p.catalog_id.clone(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn picker_panel_spawns_cleanly() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(crate::gui::UiPalette::default());
        world.insert_resource(crate::gui::style::CmdUiMonoFont(Handle::default()));
        world.run_system_once(spawn_sim_build_picker_panel).expect("spawn");
    }

    #[test]
    fn picker_systems_have_disjoint_queries() {
        init_ok(sync_sim_build_picker_panel_layout);
        init_ok(refresh_sim_library_model);
        init_ok(rebuild_sim_build_picker_panel_list);
        init_ok(sync_sim_library_detail);
        init_ok(sync_sim_build_picker_panel_selection);
        init_ok(sync_sim_library_focus_ring);
        init_ok(sim_build_picker_panel_actions);
        init_ok(apply_sim_library_request);
        init_ok(sim_library_keyboard);
        init_ok(release_focus_for_library);
        init_ok(fit_sim_library_window);
        init_ok(save_library_picks);
    }

    #[test]
    fn window_fits_small_screens_and_wraps_cards() {
        assert_eq!(window_fit(Vec2::new(1920.0, 1080.0)).1, GRID_COLS);
        let screen = Vec2::new(800.0, 450.0);
        let (size, cols) = window_fit(screen);
        let at = build_rail_slot_anchor_xy(ToolContext::Roads, false);
        assert!(at.x + size.x <= screen.x && at.y + size.y <= screen.y, "{size}");
        assert!((1..GRID_COLS).contains(&cols), "{cols}");
    }

    #[test]
    fn recent_and_pinned_survive_a_restart() {
        use bevy::ecs::system::RunSystemOnce;
        let path = std::env::temp_dir().join(format!("library_picks_{}.ron", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut world = World::new();
        let mut view = SimLibraryView::default();
        view.recent.push("tool:Dirt road".into());
        view.pinned.push("tool:Truck lot".into());
        world.insert_resource(view);
        world.insert_resource(LibraryPicksFile { path: path.clone(), stored: LibraryPicksR8::load(&path) });
        world.run_system_once(save_library_picks).expect("save");
        let next = SimLibraryView::with_picks(&LibraryPicksR8::load(&path));
        let _ = std::fs::remove_file(&path);
        assert_eq!(next.recent, ["tool:Dirt road"]);
        assert_eq!(next.pinned, ["tool:Truck lot"]);
    }

    #[test]
    fn cityfix_one_power_sheet_visible() {
        assert!(!picker_visible_beside_power(true, true, true));
        assert!(picker_visible_beside_power(true, false, true));
        assert!(picker_visible_beside_power(true, true, false));
    }

    #[test]
    fn every_rail_tab_offers_a_pick_and_defense_rows_arm_defense() {
        use crate::gui::hud::sim_build_picker_sheet::BuildPickerCategory;
        let model = model_of(&BuildingDefinitionRegistry::default());
        for cat in BuildPickerCategory::all() {
            assert!(model.tabs.iter().any(|t| t.id == cat.tab_id()), "{cat:?} has no tab");
        }
        let mut tool = ActiveBuildTool::default();
        let mut pending = PendingConstructionQueue::default();
        let action = in_tab(&model, "defense")
            .iter()
            .find_map(|e| matches!(e.action, PickerAction::Defense(_)).then(|| e.action.clone()))
            .expect("defense item");
        assert!(!action.is_selected(&tool));
        action.apply(&mut tool, &mut pending);
        assert!(action.is_selected(&tool));
    }

    /// CAT-2 play-check rows: the SAM site is under Defense, warehouses under Logistics, and no
    /// pilot, mock or dev row is in any player tab.
    #[test]
    fn declared_placement_reaches_defense_and_logistics_tabs() {
        let reg = catalog();
        let model = model_of(&reg);
        assert!(building_ids(&model, "defense").iter().any(|i| i == "sam_site_medium_v1"));
        assert!(building_ids(&model, "logistics").iter().any(|i| i == "logistics_rail_warehouse"));
        assert!(building_ids(&model, "land").is_empty(), "Ecology holds land tools, not buildings");
        for category in ["shops", "logistics"] {
            let listed = building_ids(&model, category);
            for d in reg.player_defs_in_category(category) {
                assert!(listed.contains(&d.id), "{} is not under {category}", d.id);
            }
        }
        for tab in &model.tabs {
            for id in building_ids(&model, &tab.id) {
                let d = reg.get(&id).expect("listed row exists");
                assert!(d.is_player_visible(), "{} lists non-player row {id}", tab.id);
            }
        }
    }

    #[test]
    fn picker_lists_library_player_rows_and_never_dev_rows() {
        let reg = catalog();
        let library = library_of(&reg);
        let model = model_of(&reg);
        for e in library.entries() {
            let listed = model.entries.iter().any(|m| m.key == e.id);
            assert_eq!(listed, e.visibility == LibraryVisibility::Player, "{}", e.id);
        }
    }

    #[test]
    fn locked_card_cannot_be_picked() {
        let model = model_of(&catalog());
        let mut entry = model.entries.first().expect("an entry").clone();
        entry.locked = Some("Needs research: x".into());
        assert_eq!(entry_block(&entry, None).as_deref(), Some("Needs research: x"));
    }

    #[test]
    fn new_variant_appears_under_its_subcategory() {
        let mut reg = catalog();
        let mut def = reg.player_defs_in_category("industry")[0].clone();
        def.id = format!("{}.test_variant", def.id);
        def.display_name = "Zz test variant".into();
        def.library_subcategory = Some("industry.refineries".into());
        let id = def.id.clone();
        reg.by_id.insert(id.clone(), def);
        let model = model_of(&reg);
        let filter = LibraryFilter { sub: Some("industry.refineries".into()), ..default() };
        let shown = visible_entries(&model, "industry", &filter);
        assert!(shown.iter().any(|&i| model.entries[i].key == id));
        assert!(shown.iter().all(|&i| model.entries[i].sub == "industry.refineries"));
    }

    #[test]
    fn search_and_size_filter_narrow_the_grid() {
        let model = model_of(&catalog());
        let mut filter = LibraryFilter { query: "MOTORway".into(), ..default() };
        let hit = visible_entries(&model, "industry", &filter);
        assert_eq!(hit.len(), 1, "search runs over every tab");
        assert_eq!(model.entries[hit[0]].label, "Motorway");
        filter.query.clear();
        filter.size = SizeFilter::Small;
        let small = visible_entries(&model, "industry", &filter);
        assert!(small.iter().all(|&i| {
            model.entries[i].facts.as_ref().is_some_and(|f| f.footprint.0 * f.footprint.1 <= 4)
        }));
        filter.unit = Some("no such unit".into());
        assert!(visible_entries(&model, "industry", &filter).is_empty());
    }

    #[test]
    fn keyboard_focus_moves_across_tabs_list_and_grid() {
        let model = model_of(&BuildingDefinitionRegistry::default());
        let mut view = SimLibraryView::default();
        let mut tab = "transport".to_string();
        navigate(&mut view, &mut tab, &model, LibNav::Right);
        assert_eq!((view.zone, view.grid), (FocusZone::Grid, 1));
        navigate(&mut view, &mut tab, &model, LibNav::Down);
        assert_eq!(view.grid, 1 + GRID_COLS);
        navigate(&mut view, &mut tab, &model, LibNav::Activate);
        assert!(matches!(view.request, Some(LibraryControl::Activate(_))));
        navigate(&mut view, &mut tab, &model, LibNav::Next);
        assert_eq!(view.zone, FocusZone::Tabs);
        navigate(&mut view, &mut tab, &model, LibNav::Left);
        assert_ne!(tab, "transport");
        navigate(&mut view, &mut tab, &model, LibNav::Down);
        navigate(&mut view, &mut tab, &model, LibNav::Down);
        assert_eq!(view.zone, FocusZone::Subs);
        assert!(view.filter.sub.is_some());
        navigate(&mut view, &mut tab, &model, LibNav::Right);
        assert_eq!(view.zone, FocusZone::Grid);
    }

    fn library_world(view: SimLibraryView, open: bool) -> World {
        let mut world = World::new();
        let model = model_of(&BuildingDefinitionRegistry::default());
        let visible = visible_entries(&model, "transport", &LibraryFilter::default());
        world.insert_resource(SimBuildPickerCache { model, visible, ..default() });
        world.insert_resource(SimBuildPickerState { open, tab: "transport".into(), ..default() });
        world.insert_resource(view);
        world.init_resource::<ActiveBuildTool>();
        world.init_resource::<PendingConstructionQueue>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<bevy::ecs::message::Messages<KeyboardInput>>();
        world
    }

    #[test]
    fn pin_key_leaves_pause_to_p() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = library_world(SimLibraryView { shown: true, ..default() }, true);
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyP);
        keys.press(LIB_PIN_KEY);
        world.run_system_once(sim_library_keyboard).expect("keys");
        let keys = world.resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::KeyP), "pause key reaches the game");
        assert!(!keys.just_pressed(LIB_PIN_KEY));
        assert!(matches!(world.resource::<SimLibraryView>().request, Some(LibraryControl::Pin(_))));
    }

    #[test]
    fn pin_selects_the_card_so_its_footprint_stays_visible() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = library_world(SimLibraryView { shown: true, zone: FocusZone::Grid, ..default() }, true);
        let idx = world
            .resource::<SimBuildPickerCache>()
            .model
            .entries
            .iter()
            .position(|entry| entry.facts.as_ref().is_some_and(|facts| facts.footprint.0 > 0))
            .expect("a catalog card with a footprint");
        world.resource_mut::<SimLibraryView>().request = Some(LibraryControl::Pin(idx));
        world.run_system_once(apply_sim_library_request).expect("pin");
        let view = world.resource::<SimLibraryView>();
        assert_eq!(view.detail, Some(idx));
        assert!(view.pinned.iter().any(|key| key == &world.resource::<SimBuildPickerCache>().model.entries[idx].key));
        assert!(matches!(world.resource::<ActiveBuildTool>().tool, BuildTool::None));
        let facts = world.resource::<SimBuildPickerCache>().model.entries[idx]
            .facts
            .as_ref()
            .expect("pinned card facts");
        assert!(facts.footprint.0 > 0 && facts.footprint.1 > 0);
        assert!(footprint_occupied(facts, 0, 0));
    }

    #[test]
    fn hollow_footprint_preview_keeps_empty_cells() {
        let facts = CardFacts {
            footprint: (2, 2),
            footprint_cells: vec![1, 0, 1, 1],
            ..default()
        };
        assert!(footprint_occupied(&facts, 0, 0));
        assert!(!footprint_occupied(&facts, 1, 0));
        assert!(footprint_occupied(&facts, 1, 1));
    }

    #[test]
    fn compare_key_sets_a_reference_without_arming_placement() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = library_world(SimLibraryView { shown: true, zone: FocusZone::Grid, ..default() }, true);
        world.resource_mut::<ButtonInput<KeyCode>>().press(LIB_COMPARE_KEY);
        world.run_system_once(sim_library_keyboard).expect("compare");
        let request = world.resource::<SimLibraryView>().request.clone();
        assert!(matches!(request, Some(LibraryControl::Compare(_))));
        world.run_system_once(apply_sim_library_request).expect("apply");
        let view = world.resource::<SimLibraryView>();
        assert!(view.compare.is_some());
        assert!(matches!(world.resource::<ActiveBuildTool>().tool, BuildTool::None));
        let kept = view.compare.clone();
        let model = world.resource::<SimBuildPickerCache>().model.clone();
        let mut filtered = view.clone();
        filtered.filter.query = "no-such-variant".into();
        clear_missing_compare_key(&mut filtered, &model);
        assert_eq!(filtered.compare, kept, "filtering keeps the reference");
        let mut removed = filtered;
        let mut empty = model;
        empty.entries.clear();
        clear_missing_compare_key(&mut removed, &empty);
        assert_eq!(removed.compare, None);
    }

    #[test]
    fn compare_pointer_sets_a_second_reference_without_arming_placement() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = library_world(SimLibraryView { shown: true, zone: FocusZone::Grid, ..default() }, true);
        let visible = world.resource::<SimBuildPickerCache>().visible.clone();
        assert!(visible.len() >= 2, "need two variants to compare");
        world.resource_mut::<SimLibraryView>().request = Some(LibraryControl::Compare(visible[0]));
        world.run_system_once(apply_sim_library_request).expect("pointer compare");
        let first = world.resource::<SimLibraryView>().compare.clone();
        assert!(first.is_some());
        world.resource_mut::<SimLibraryView>().request = Some(LibraryControl::Compare(visible[1]));
        world.run_system_once(apply_sim_library_request).expect("second compare");
        let view = world.resource::<SimLibraryView>();
        assert_ne!(view.compare, first);
        assert!(view.compare.is_some());
        assert!(matches!(world.resource::<ActiveBuildTool>().tool, BuildTool::None));
    }

    #[test]
    fn hover_keeps_the_selected_card_and_a_second_click_picks_it() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = library_world(SimLibraryView { shown: true, ..default() }, false);
        let other = world.resource::<SimBuildPickerCache>().visible[1];
        world.spawn((DeprecatedInteraction::Hovered, UiButton::default(), PickerItem(other)));
        world.run_system_once(sim_build_picker_panel_actions).expect("hover");
        let view = world.resource::<SimLibraryView>();
        assert_eq!((view.detail, view.request.clone()), (None, None));

        world.resource_mut::<SimBuildPickerState>().open = true;
        world.resource_mut::<SimLibraryView>().request = Some(LibraryControl::Card(other));
        world.run_system_once(apply_sim_library_request).expect("select");
        let view = world.resource::<SimLibraryView>();
        assert_eq!((view.detail, view.grid), (Some(other), 1));
        assert!(world.resource::<SimBuildPickerState>().open);

        world.resource_mut::<SimLibraryView>().request = Some(LibraryControl::Card(other));
        world.run_system_once(apply_sim_library_request).expect("pick");
        assert!(!world.resource::<SimBuildPickerState>().open);
    }

    #[test]
    fn click_outside_the_search_field_ends_search_and_line_tool_stays_off_the_map() {
        use crate::gui::hud::simulation_pointer_gate::{
            apply_bevy_panel_pointer_blocks_system, SimulationMapPointerGate,
        };
        use bevy::ecs::system::RunSystemOnce;
        let view = SimLibraryView {
            searching: true,
            shown: true,
            slot: ToolContext::Utilities,
            ..default()
        };
        let mut world = library_world(view, false);
        world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        world.run_system_once(sim_build_picker_panel_actions).expect("click");
        assert!(!world.resource::<SimLibraryView>().searching);

        world.resource_mut::<ActiveBuildTool>().tool =
            BuildTool::PowerLine(crate::infrastructure::VoltageClass::Medium);
        world.init_resource::<SimulationMapPointerGate>();
        world.run_system_once(apply_bevy_panel_pointer_blocks_system).expect("gate");
        assert!(world.resource::<SimulationMapPointerGate>().chrome_blocks);
    }

    #[test]
    fn disabled_card_says_which_material_is_short() {
        let model = model_of(&catalog());
        let action = model
            .entries
            .iter()
            .find(|e| matches!(&e.action, PickerAction::Menu(m) if !m.bill.is_empty()))
            .map(|e| &e.action)
            .expect("a row with a material bill");
        let why = disabled_reason(action, Some(&BTreeMap::new())).expect("disabled with empty depots");
        assert!(why.contains("short:"), "{why}");
        assert!(disabled_reason(action, None).is_none(), "no depot yet: nothing is gated");
    }

    #[test]
    fn firebreak_is_listed_and_armed_under_ecology_only() {
        let model = model_of(&BuildingDefinitionRegistry::default());
        for tab in &model.tabs {
            let has = in_tab(&model, &tab.id).iter().any(|e| matches!(e.action, PickerAction::Firebreak));
            assert_eq!(has, tab.id == "land", "{}", tab.id);
        }
        let mut tool = ActiveBuildTool::default();
        let mut pending = PendingConstructionQueue::default();
        PickerAction::Firebreak.apply(&mut tool, &mut pending);
        assert_eq!(tool.tool, BuildTool::Firebreak);
        assert!(PickerAction::Firebreak.is_selected(&tool));
    }

    #[test]
    fn ecology_has_a_submenu_for_the_bulldozer_and_the_front_loader() {
        let model = model_of(&BuildingDefinitionRegistry::default());
        let land = model.tabs.iter().find(|t| t.id == "land").expect("ecology tab");
        let subs: Vec<&str> = land.subs.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(subs, [PICKER_SECTION_LAND, PICKER_SECTION_DOZER, PICKER_SECTION_LOADER]);
        for tool in LandTool::ALL {
            let entry = model.entries.iter().find(|e| matches!(e.action, PickerAction::LandWork(t) if t == tool));
            let entry = entry.unwrap_or_else(|| panic!("{tool:?} has no card"));
            let mut armed = ActiveBuildTool::default();
            entry.action.apply(&mut armed, &mut PendingConstructionQueue::default());
            assert_eq!(armed.tool, BuildTool::LandWork(tool));
            assert_eq!(armed.tool.to_tool_context(), ToolContext::Ecology);
        }
    }

    /// The Power tab lists every catalog building with a power role (plants, grid, dams), each
    /// under a subcategory, with a symbol and a tooltip that says what it does.
    #[test]
    fn power_tab_lists_every_power_building_with_symbol_and_tooltip() {
        let reg = catalog();
        let model = model_of(&reg);
        let utilities = model.tabs.iter().find(|t| t.id == "utilities").expect("utilities tab");
        for want in ["Power", "Grid", "Dams and hydro", "Water"] {
            assert!(utilities.subs.iter().any(|s| s.label == want), "missing {want}");
        }
        let listed = building_ids(&model, "utilities");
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
        for e in in_tab(&model, "utilities") {
            let (icon, tip) = row_symbol(&e.action, &library_of(&reg));
            assert!(icon.is_some(), "{}: no symbol", e.label);
            assert!(!tip.is_empty(), "{}: no tooltip", e.label);
        }
    }
}

/// Library window beside the build rail: keys → layout → model → clicks → panes → paint.
pub struct SimBuildPickerPanelPlugin;

impl Plugin for SimBuildPickerPanelPlugin {
    fn build(&self, app: &mut App) {
        let path = crate::gui::user_options_root().join("library_picks.ron");
        let stored = LibraryPicksR8::load(&path);
        app.insert_resource(SimLibraryView::with_picks(&stored))
            .insert_resource(LibraryPicksFile { path, stored })
            .init_resource::<SimBuildPickerState>()
            .init_resource::<SimBuildPickerCache>()
            .init_resource::<BuildingLibrary>()
            .add_message::<KeyboardInput>()
            .add_systems(
                PreUpdate,
                sim_library_keyboard
                    .after(InputSystems)
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (
                    sync_sim_build_picker_panel_layout,
                    fit_sim_library_window,
                    release_focus_for_library,
                    refresh_sim_library_model.after(publish_building_library),
                    sim_build_picker_panel_actions,
                    apply_sim_library_request,
                    rebuild_sim_build_picker_panel_list,
                    sync_sim_library_detail,
                    sync_sim_build_picker_panel_selection,
                    sync_sim_library_focus_ring,
                    save_library_picks,
                )
                    .chain()
                    .after(crate::gui::hud::panel_drag::drag_hud_panels_system)
                    .run_if(crate::gui::ui_gates::in_simulation_or_editor),
            );
    }
}
