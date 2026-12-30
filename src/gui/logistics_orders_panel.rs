//! Logistics orders panel — Bevy UI for standing lines / one-off runs
//! (PLAN-LOGISTICS-ORDERS-v1 §6). Presentation only: reads [`LogisticsOrdersSnapshotRes`],
//! writes [`LogisticsOrderRequest`]. F6 toggles the drawer; Shift+F6 opens the order form.
//!
//! Every button carries a [`PanelAction`]; [`apply_panel_action`] is the single pure funnel from
//! a widget activation to draft edits / [`LogisticsOrderCommand`]s, so the whole command path is headless-testable.

use std::hash::{Hash, Hasher};

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::ecs::system::{ParamSet, SystemParam};
use crate::gui::DeprecatedInteraction;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::ui_widgets::{Activate, Button};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::ui::{FocusPolicy, InteractionDisabled, RelativeCursorPosition, UiGlobalTransform};

use crate::economy::logistics::orders::{
    best_source_for, suggest_lines_for_unserved, AdvisorGap, CargoKind,
    ConsumerKind, DemandHealth, DemandRow, LogisticsOrderCommand, LogisticsOrderRequest,
    LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes, OrderEnd, OrderId, OrderRefusal, OrderRow, OrderStatus, OwnerId,
    Priority, SiteId, SiteRole, SiteRow, site_priority_share, SITE_PRIORITY_DEFAULT,
    SITE_PRIORITY_MAX, SITE_PRIORITY_MIN,
};
use crate::gui::input_bindings::InputBindings;
use crate::gui::hud::blocked_haul::{BlockedHaulPrompt, format_blocked_haul_line};
use crate::gui::hud::{ContextTrayTab, ContextTrayTabButton};
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::entities::production::core::LogisticsSiteRoot;
use crate::gui::style::widgets::{button_colors, UiButton, UiButtonLabel, UiButtonVariant};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;

#[path = "logistics_orders_advice.rs"]
mod advice;
pub use advice::{blocked_advice, focus_slot, focus_successor, line_advice_for_demand, FocusSlot};

/// Cargo offered in the picker besides whatever the source currently stocks.
pub const COMMON_CARGO: &[&str] = &["ammo", "diesel", "personnel", "Cement", "Steel", "food"];

/// Site buttons shown per picker before the rest is folded into "+N more" (Sites tab has all).
const PICKER_CAP: usize = 12;
/// Rows shown in the long lists (fleet, sites) before folding.
const LIST_CAP: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OrdersTab {
    New,
    Runs,
    Lines,
    /// Start with the supply problems the player can act on.
    #[default]
    Demands,
    Fleet,
    Sites,
    /// Delivery priority 1..=15 of every receiving site, highest first.
    Priorities,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DraftKind {
    /// Continuous: keep the destination supplied (driven by its draw demand).
    #[default]
    Line,
    /// One-off: deliver a quantity, repeat trips as needed, then finish.
    Run,
}

/// Unsent order form.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderDraft {
    pub kind: DraftKind,
    pub owner: OwnerId,
    pub source: Option<SiteId>,
    pub sink: Option<SiteId>,
    pub cargo: String,
    pub quantity: u32,
    pub priority: Priority,
    pub cap_vehicles: bool,
    pub vehicle_cap: u32,
    /// Line only: demand published at the destination when it has none.
    pub buffer_target: u32,
    pub reorder_point: u32,
    pub draw_rate_per_min: u32,
}

impl Default for OrderDraft {
    fn default() -> Self {
        Self {
            kind: DraftKind::Line,
            owner: OwnerId::PLAYER,
            source: None,
            sink: None,
            cargo: "ammo".into(),
            quantity: 40,
            priority: Priority::Normal,
            cap_vehicles: false,
            vehicle_cap: 2,
            buffer_target: 40,
            reorder_point: 15,
            draw_rate_per_min: 0,
        }
    }
}

#[derive(Resource, Debug, Clone, Default)]
pub struct LogisticsOrdersPanelState {
    pub visible: bool,
    pub tab: OrdersTab,
    pub draft: OrderDraft,
    /// Why the last submit / action was refused (shown in the danger colour).
    pub last_error: Option<String>,
    /// What the last submit / action did (shown in the data colour).
    pub last_status: Option<String>,
    pub show_finished: bool,
    /// Keep order routes on the map while the panel is closed.
    pub always_show_routes: bool,
    /// Mirror of `AutoSupplyPolicy::enabled(draft.owner)` (the policy resource is the authority).
    pub auto_supply: bool,
    /// Player drag offset, kept while the window is closed.
    pub panel_offset: Vec2,
}

impl LogisticsOrdersPanelState {
    pub(crate) fn toggle(&mut self, section: Option<OrdersTab>) {
        if let Some(section) = section {
            self.visible = !self.visible || self.tab != section;
            self.tab = section;
        } else {
            self.visible = !self.visible;
        }
    }

    pub(crate) fn close(&mut self) {
        if self.visible {
            self.visible = false;
        }
    }

    fn fail(&mut self, msg: impl Into<String>) {
        self.last_error = Some(msg.into());
        self.last_status = None;
    }

    fn ok(&mut self, msg: impl Into<String>) {
        self.last_error = None;
        self.last_status = Some(msg.into());
    }
}

/// Consumer kind implied by a destination's role.
#[must_use]
pub fn consumer_for_role(role: SiteRole) -> ConsumerKind {
    match role {
        SiteRole::Front => ConsumerKind::Front,
        SiteRole::Construction => ConsumerKind::Construction,
        SiteRole::Plant => ConsumerKind::Plant,
        SiteRole::Unit => ConsumerKind::Unit,
        // A yard holds goods in transit like a depot (RD-7).
        // A ruin only gives rubble up; nothing draws on it like a depot.
        SiteRole::Depot | SiteRole::Yard | SiteRole::Ruin | SiteRole::Clearing | SiteRole::FireStation => ConsumerKind::Depot,
    }
}

/// Validate the draft against the snapshot and produce the commands to send.
pub fn draft_commands(
    draft: &OrderDraft,
    snap: &LogisticsOrdersSnapshot,
) -> Result<Vec<LogisticsOrderCommand>, String> {
    let source = draft.source.ok_or("pick a source")?;
    let sink = draft.sink.ok_or("pick a destination")?;
    if source == sink {
        return Err("source and destination must differ".into());
    }
    // Refused here, so no demand gets published on a site the order cannot serve.
    for (end, id) in [(OrderEnd::Source, source), (OrderEnd::Destination, sink)] {
        if let Some(site) = snap.site(id).filter(|s| snap.hostile.contains(&(draft.owner, s.owner))) {
            let refusal = OrderRefusal::HostileSite { end, site: id, name: site.name.clone(), holder: site.owner };
            return Err(refusal.to_string());
        }
    }
    let cargo = draft.cargo.trim();
    if cargo.is_empty() {
        return Err("pick a cargo".into());
    }
    let cargo = CargoKind::new(cargo);
    let vehicle_cap = draft.cap_vehicles.then_some(draft.vehicle_cap.max(1));
    let mut out = Vec::new();
    match draft.kind {
        DraftKind::Run => {
            if draft.quantity == 0 {
                return Err("quantity must be above zero".into());
            }
            out.push(LogisticsOrderCommand::CreateOneOffRun {
                owner: draft.owner,
                source,
                sink,
                cargo,
                quantity: draft.quantity,
                priority: draft.priority,
                vehicle_cap,
            });
        }
        DraftKind::Line => {
            let has_demand = snap
                .demands
                .iter()
                .any(|d| d.site == sink && d.cargo == cargo.0);
            if !has_demand {
                if draft.buffer_target == 0 {
                    return Err("set a buffer target for the destination".into());
                }
                let role = snap.site(sink).map_or(SiteRole::Depot, |s| s.role);
                out.push(LogisticsOrderCommand::PublishDemand {
                    site: sink,
                    cargo: cargo.clone(),
                    consumer: consumer_for_role(role),
                    buffer_target: draft.buffer_target,
                    reorder_point: draft.reorder_point.min(draft.buffer_target),
                    draw_rate_per_min: draft.draw_rate_per_min,
                    priority: draft.priority,
                });
            }
            out.push(LogisticsOrderCommand::CreateStandingLine {
                owner: draft.owner,
                source,
                sink,
                cargo,
                priority: draft.priority,
                vehicle_cap,
            });
        }
    }
    Ok(out)
}

/// Units a one-off run must bring to fill the demand to its buffer target.
#[must_use]
pub fn demand_deficit(d: &DemandRow) -> u32 {
    d.buffer_target.saturating_sub(d.on_hand.saturating_add(d.inbound))
}

/// Fill the order form from a demand row.
pub fn prefill_from_demand(
    state: &mut LogisticsOrdersPanelState,
    snap: &LogisticsOrdersSnapshot,
    d: &DemandRow,
    kind: DraftKind,
) {
    state.draft.kind = kind;
    state.draft.owner = d.owner;
    state.draft.sink = Some(d.site);
    state.draft.cargo = d.cargo.clone();
    state.draft.priority = d.priority;
    if let Some(src) = best_source_for(snap, d) {
        state.draft.source = Some(src);
    }
    if kind == DraftKind::Run {
        state.draft.quantity = demand_deficit(d).max(1);
    }
}

/// `m:ss` from order-sim ticks (1 tick = 1 simulated second).
#[must_use]
pub fn format_eta(ticks: u32) -> String {
    format!("{}:{:02}", ticks / 60, ticks % 60)
}

/// Headline for a one-off run row, e.g. `24/40 t · trip 3/5`.
#[must_use]
pub fn run_progress_text(row: &OrderRow) -> String {
    let planned = row.trips_planned.max(row.trips_done);
    let current = (row.trips_done + u32::from(row.vehicles > 0)).min(planned.max(1));
    format!(
        "{}/{} {} · trip {}/{}",
        row.delivered,
        row.quantity.unwrap_or(0),
        row.unit,
        current,
        planned
    )
}

/// Headline for a standing line row, e.g. `fill 62% · 12.0 t/min`.
#[must_use]
pub fn line_progress_text(row: &OrderRow) -> String {
    format!(
        "fill {:.0}% · {:.1} {}/min",
        row.fill_ratio.unwrap_or(0.0) * 100.0,
        row.throughput_per_min,
        row.unit
    )
}

/// Standing line detail with the sink's demand: stock vs buffer target and the draw rate.
#[must_use]
pub fn line_detail_text(row: &OrderRow, demand: Option<&DemandRow>) -> String {
    match demand {
        Some(d) => format!(
            "stock {}/{} {} (+{} inbound) · draw {} {}/min · delivering {:.1} {}/min",
            d.on_hand,
            d.buffer_target,
            d.unit,
            d.inbound,
            d.draw_rate_per_min,
            d.unit,
            row.throughput_per_min,
            row.unit
        ),
        None => line_progress_text(row),
    }
}

/// Demand a standing line feeds (`(sink, cargo)`).
#[must_use]
pub fn demand_for_line<'a>(
    snap: &'a LogisticsOrdersSnapshot,
    row: &OrderRow,
) -> Option<&'a DemandRow> {
    snap.demands
        .iter()
        .find(|d| d.site == row.sink && d.cargo == row.cargo)
}

/// One-line order title: `RUN #3  ammo  Depot → Front` / `LINE #4 …`.
#[must_use]
pub fn order_title(row: &OrderRow) -> String {
    format!(
        "{} #{}  {}  {} → {}",
        if row.standing { "LINE" } else { "RUN" },
        row.id.0,
        row.cargo,
        row.source_name,
        row.sink_name
    )
}

/// Which row controls make sense for an order in its current state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrderControls {
    pub pause: bool,
    pub resume: bool,
    pub cancel: bool,
    pub priority: bool,
}

#[must_use]
pub fn order_controls(row: &OrderRow) -> OrderControls {
    if row.status.is_terminal() {
        return OrderControls::default();
    }
    let cancelling = row.status == OrderStatus::Cancelling;
    OrderControls {
        pause: !cancelling && row.status != OrderStatus::Paused,
        resume: row.status == OrderStatus::Paused,
        cancel: !cancelling,
        priority: !cancelling,
    }
}

#[must_use]
pub fn priority_up(p: Priority) -> Priority {
    match p {
        Priority::Low => Priority::Normal,
        Priority::Normal => Priority::High,
        Priority::High | Priority::Critical => Priority::Critical,
    }
}

#[must_use]
pub fn priority_down(p: Priority) -> Priority {
    match p {
        Priority::Critical => Priority::High,
        Priority::High => Priority::Normal,
        Priority::Normal | Priority::Low => Priority::Low,
    }
}

fn priority_cycle(p: Priority) -> Priority {
    match p {
        Priority::Low => Priority::Normal,
        Priority::Normal => Priority::High,
        Priority::High => Priority::Critical,
        Priority::Critical => Priority::Low,
    }
}

/// Waiting orders and stockouts for the owner shown in the Logistics drawer.
#[must_use]
pub fn attention_count(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> usize {
    snap.orders
        .iter()
        .filter(|o| o.owner == owner && matches!(o.status, OrderStatus::Waiting(_)))
        .count()
        + snap
            .demands
            .iter()
            .filter(|d| d.owner == owner && d.health == DemandHealth::Starving)
            .count()
}

/// Rows of one order kind, live ones first.
#[must_use]
pub fn visible_orders(
    snap: &LogisticsOrdersSnapshot,
    standing: bool,
    show_finished: bool,
) -> Vec<&OrderRow> {
    let mut rows: Vec<&OrderRow> = snap
        .orders
        .iter()
        .filter(|o| o.standing == standing && (show_finished || !o.status.is_terminal()))
        .collect();
    rows.sort_by_key(|o| (o.status.is_terminal(), o.id));
    rows
}

/// Source picker: the owner's depots / plants that hold anything.
#[must_use]
pub fn source_sites(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Vec<&SiteRow> {
    snap.sites
        .iter()
        .filter(|s| {
            s.owner == owner
                && matches!(s.role, SiteRole::Depot | SiteRole::Plant)
                && s.stock.iter().any(|r| r.on_hand > 0)
        })
        .collect()
}

/// Destination picker: any site of the owner (depots, plants, fronts, construction, units).
#[must_use]
pub fn sink_sites(
    snap: &LogisticsOrdersSnapshot,
    owner: OwnerId,
    source: Option<SiteId>,
) -> Vec<&SiteRow> {
    snap.sites
        .iter()
        .filter(|s| s.owner == owner && Some(s.id) != source)
        .collect()
}

/// Cargo picker: what the source stocks first, then the common tags.
#[must_use]
pub fn cargo_options(snap: &LogisticsOrdersSnapshot, source: Option<SiteId>) -> Vec<String> {
    let mut out: Vec<String> = source
        .and_then(|id| snap.site(id))
        .map(|s| {
            s.stock
                .iter()
                .filter(|r| r.on_hand > 0)
                .map(|r| r.cargo.clone())
                .collect()
        })
        .unwrap_or_default();
    for c in COMMON_CARGO {
        if !out.iter().any(|o| o == c) {
            out.push((*c).to_string());
        }
    }
    out
}

fn stock_of<'a>(site: &'a SiteRow, cargo: &str) -> Option<&'a crate::economy::logistics::orders::StockRow> {
    site.stock.iter().find(|r| r.cargo == cargo)
}

/// Everything a panel button can do.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Close,
    Tab(OrdersTab),
    Kind(DraftKind),
    Source(SiteId),
    Sink(SiteId),
    Cargo(String),
    Quantity(i32),
    Buffer(i32),
    DrawRate(i32),
    CyclePriority,
    ToggleCap,
    CapDelta(i32),
    Submit,
    Pause(OrderId),
    Resume(OrderId),
    Cancel(OrderId),
    SetOrderPriority(OrderId, Priority),
    ToggleShowFinished,
    ToggleAlwaysRoutes,
    AutoSupply,
    /// Flip the faction's `AutoSupplyPolicy` (applied by the click system, not the pure funnel).
    ToggleAutoSupply,
    PrefillDemand {
        site: SiteId,
        cargo: String,
        kind: DraftKind,
    },
    /// Set a site's delivery priority (clamped to 1..=15 by the sim).
    SitePriority(SiteId, u8),
    TrackSite(Entity),
}

fn step(value: u32, delta: i32, min: u32, max: u32) -> u32 {
    (i64::from(value) + i64::from(delta)).clamp(i64::from(min), i64::from(max)) as u32
}

fn describe_draft(draft: &OrderDraft, snap: &LogisticsOrdersSnapshot) -> String {
    let name = |id: Option<SiteId>| {
        id.and_then(|i| snap.site(i))
            .map_or("?".to_string(), |s| s.name.clone())
    };
    let unit = CargoKind::new(draft.cargo.trim()).unit_label();
    match draft.kind {
        DraftKind::Run => format!(
            "Dispatched run: {} {unit} {} {} → {}",
            draft.quantity,
            draft.cargo.trim(),
            name(draft.source),
            name(draft.sink)
        ),
        DraftKind::Line => format!(
            "Started supply line: {} {} → {}",
            draft.cargo.trim(),
            name(draft.source),
            name(draft.sink)
        ),
    }
}

/// The single click funnel: edits the draft / panel state and returns the commands to send.
pub fn apply_panel_action(
    state: &mut LogisticsOrdersPanelState,
    snap: &LogisticsOrdersSnapshot,
    action: PanelAction,
) -> Vec<LogisticsOrderCommand> {
    let mut out = Vec::new();
    match action {
        PanelAction::Close => state.close(),
        PanelAction::TrackSite(_) => {},
        PanelAction::Tab(t) => state.tab = t,
        PanelAction::Kind(k) => state.draft.kind = k,
        PanelAction::Source(id) => {
            state.draft.source = Some(id);
            if state.draft.sink == Some(id) {
                state.draft.sink = None;
            }
            // Offer something the source can actually ship.
            if let Some(site) = snap.site(id) {
                let stocked: Vec<&str> = site
                    .stock
                    .iter()
                    .filter(|r| r.on_hand > 0)
                    .map(|r| r.cargo.as_str())
                    .collect();
                if !stocked.is_empty() && !stocked.contains(&state.draft.cargo.trim()) {
                    state.draft.cargo = stocked[0].to_string();
                }
            }
            state.last_error = None;
        }
        PanelAction::Sink(id) => {
            state.draft.sink = Some(id);
            if state.draft.source == Some(id) {
                state.draft.source = None;
            }
            state.last_error = None;
        }
        PanelAction::Cargo(c) => state.draft.cargo = c,
        PanelAction::Quantity(d) => state.draft.quantity = step(state.draft.quantity, d, 1, 100_000),
        PanelAction::Buffer(d) => {
            state.draft.buffer_target = step(state.draft.buffer_target, d, 1, 100_000);
            state.draft.reorder_point = (state.draft.buffer_target * 3 / 8).max(1);
        }
        PanelAction::DrawRate(d) => {
            state.draft.draw_rate_per_min = step(state.draft.draw_rate_per_min, d, 0, 10_000);
        }
        PanelAction::CyclePriority => state.draft.priority = priority_cycle(state.draft.priority),
        PanelAction::ToggleCap => state.draft.cap_vehicles = !state.draft.cap_vehicles,
        PanelAction::CapDelta(d) => state.draft.vehicle_cap = step(state.draft.vehicle_cap, d, 1, 64),
        PanelAction::Submit => match draft_commands(&state.draft, snap) {
            Ok(cmds) => {
                let msg = describe_draft(&state.draft, snap);
                state.tab = match state.draft.kind {
                    DraftKind::Line => OrdersTab::Lines,
                    DraftKind::Run => OrdersTab::Runs,
                };
                state.ok(msg);
                out = cmds;
            }
            Err(e) => state.fail(e),
        },
        PanelAction::SitePriority(site, priority) => {
            let priority = priority.clamp(SITE_PRIORITY_MIN, SITE_PRIORITY_MAX);
            let name = snap.site(site).map_or("site", |s| s.name.as_str());
            state.ok(format!("{name}: priority {priority}"));
            out.push(LogisticsOrderCommand::SetSitePriority { site, priority });
        }
        PanelAction::Pause(order) => out.push(LogisticsOrderCommand::Pause { order }),
        PanelAction::Resume(order) => out.push(LogisticsOrderCommand::Resume { order }),
        PanelAction::Cancel(order) => out.push(LogisticsOrderCommand::Cancel { order }),
        PanelAction::SetOrderPriority(order, priority) => {
            out.push(LogisticsOrderCommand::SetPriority { order, priority });
        }
        PanelAction::ToggleShowFinished => state.show_finished = !state.show_finished,
        PanelAction::ToggleAlwaysRoutes => state.always_show_routes = !state.always_show_routes,
        PanelAction::AutoSupply => {
            let advice = suggest_lines_for_unserved(snap, state.draft.owner);
            if advice.commands.is_empty() {
                state.ok("nothing to supply: every demand has a line or no depot holds the cargo");
            } else {
                state.ok(format!("Started {}", crate::gui::style::widgets::counted(advice.commands.len(), "supply line")));
                out = advice.commands.into_iter().map(LogisticsOrderCommand::automatic).collect();
            }
        }
        PanelAction::ToggleAutoSupply => {}
        PanelAction::PrefillDemand { site, cargo, kind } => {
            match snap.demands.iter().find(|d| d.site == site && d.cargo == cargo) {
                Some(d) => {
                    prefill_from_demand(state, snap, d, kind);
                    state.tab = OrdersTab::New;
                    if state.draft.source.is_none() {
                        state.fail("no depot holds this cargo — pick a source");
                    } else {
                        state.ok("form filled from demand — review and send");
                    }
                }
                None => state.fail("demand no longer exists"),
            }
        }

    }
    out
}

#[derive(Component)]
pub struct LogisticsOrdersBevyRoot;

#[derive(Component)]
struct OrdersPanelContent;

#[derive(Component)]
struct OrdersPanelScroll;

#[derive(Component)]
struct OrdersPanelHaulNotice;

#[derive(Component)]
struct OrdersPanelSitePicker;

/// A panel button; clicking sends its [`PanelAction`] through [`apply_panel_action`].
#[derive(Component, Clone, Debug, PartialEq)]
pub struct LogisticsOrdersAction(pub PanelAction);

#[derive(Default)]
struct OrdersPanelStamp {
    key: u64,
    /// Frames since the last rebuild (data-only changes wait for ~0.5 s).
    frames: u32,
    tab: Option<OrdersTab>,
    scroll: Vec2,
}

/// Frames between rebuilds for data-only changes.
const ORDERS_PANEL_DATA_REFRESH_FRAMES: u32 = 30;

/// The panel control that had keyboard focus before this frame's rebuild.
#[derive(Resource, Default)]
struct OrdersPanelFocusMemo(Option<(Entity, FocusSlot)>);

pub struct LogisticsOrdersPanelPlugin;

impl Plugin for LogisticsOrdersPanelPlugin {
    fn build(&self, app: &mut App) {
        // A windowed game leaves the player's supply lines to the player; the panel toggles it.
        app.init_resource::<crate::economy::logistics::orders::AutoSupplyPolicy>();
        app.world_mut()
            .resource_mut::<crate::economy::logistics::orders::AutoSupplyPolicy>()
            .player_default = false;
        app.init_resource::<LogisticsOrdersPanelState>()
            .init_resource::<HudLogisticsFocus>()
            .init_resource::<OrdersPanelFocusMemo>()
            .add_observer(activate_logistics_order_action)
            .add_systems(
                // Before `Update`, so the map camera never sees a key the window has taken.
                PreUpdate,
                (release_orders_panel_focus, orders_panel_keyboard)
                    .chain()
                    .after(InputSystems)
                    .after(crate::gui::hud::sim_build_picker_panel::sim_library_keyboard)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                // Clicks before the rebuild: a rebuild respawns the buttons, which would eat a
                // press that landed this frame.
                (
                    toggle_logistics_orders_panel,
                    sync_auto_supply_mirror,
                    remember_orders_panel_focus,
                    sync_logistics_orders_bevy_panel,
                    logistics_orders_panel_scroll,
                    position_orders_panel.after(crate::gui::hud::panel_drag::drag_hud_panels_system),
                    sync_orders_haul_notice,
                    sync_orders_site_picker,
                    restore_orders_panel_focus,
                    paint_orders_panel_focus,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            );
    }
}

fn toggle_logistics_orders_panel(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut state: ResMut<LogisticsOrdersPanelState>,
    mut tray: Option<ResMut<crate::gui::hud::context_tray::ContextTrayState>>,
) {
    if keys.just_pressed(bindings.toggle_logistics_targets_panel) {
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        state.toggle(shift.then_some(OrdersTab::New));
        if let Some(tray) = tray.as_mut() {
            tray.panel_state.collapse_unpinned();
        }
    }
}

fn site_label(snap: &LogisticsOrdersSnapshot, id: Option<SiteId>) -> String {
    id.and_then(|id| snap.site(id))
        .map_or_else(|| "—".into(), |s| format!("{} ({})", s.name, s.role.label()))
}

/// Cheap change key: panel state + the snapshot parts the panel shows. The snapshot is rebuilt
/// every frame, so comparing `tick` + per-row state avoids respawning the panel needlessly.
fn panel_stamp(snap: &LogisticsOrdersSnapshot, state: &LogisticsOrdersPanelState) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{state:?}").hash(&mut h);
    snap.orders.len().hash(&mut h);
    snap.demands.len().hash(&mut h);
    snap.vehicles.len().hash(&mut h);
    snap.sites.len().hash(&mut h);
    snap.events.len().hash(&mut h);
    snap.rejected.len().hash(&mut h);
    snap.cancel_refused.hash(&mut h);
    for o in &snap.orders {
        (o.id.0, &o.status_label, o.priority, o.delivered, o.in_flight, o.trips_done, o.vehicles)
            .hash(&mut h);
    }
    for v in &snap.vehicles {
        (v.id.0, v.phase, v.unknown_legacy_held, v.load, v.order).hash(&mut h);
    }
    for d in &snap.demands {
        (d.on_hand, d.inbound, d.served_by, d.health.severity()).hash(&mut h);
    }
    for s in &snap.sites {
        s.priority.hash(&mut h);
        for r in &s.stock {
            (r.on_hand, r.reserved_out, r.inbound).hash(&mut h);
        }
    }
    h.finish()
}

// ───────────────────────────── Bevy UI building ─────────────────────────────

struct Look<'a> {
    tf: TextFont,
    p: &'a UiPalette,
}

fn rgba(c: crate::gui::UiRgba) -> Color {
    Color::srgba_u8(c.r, c.g, c.b, c.a)
}

impl Look<'_> {
    fn text_color(&self) -> Color {
        self.p.bevy_primary_text()
    }
    fn muted(&self) -> Color {
        self.p.bevy_text_muted()
    }
    fn warn(&self) -> Color {
        rgba(self.p.warn)
    }
    fn danger(&self) -> Color {
        rgba(self.p.danger)
    }
    fn data(&self) -> Color {
        rgba(self.p.fg_data)
    }
    fn status_color(&self, status: OrderStatus) -> Color {
        match status {
            OrderStatus::Waiting(_) | OrderStatus::Paused | OrderStatus::Cancelling => self.warn(),
            OrderStatus::Failed(_) | OrderStatus::Cancelled => self.danger(),
            OrderStatus::Completed | OrderStatus::Idle => self.muted(),
            OrderStatus::Pending | OrderStatus::Active => self.data(),
        }
    }
    fn health_color(&self, h: DemandHealth) -> Color {
        match h {
            DemandHealth::Satisfied => self.data(),
            DemandHealth::Low => self.warn(),
            DemandHealth::Starving => self.danger(),
        }
    }
}

fn label(parent: &mut ChildSpawnerCommands<'_>, look: &Look, text: impl Into<String>, color: Color) {
    parent.spawn((Text::new(text), look.tf.clone(), TextColor(color)));
}

fn heading(parent: &mut ChildSpawnerCommands<'_>, look: &Look, text: &str) {
    label(parent, look, text, look.p.bevy_accent_terminal());
}

#[derive(Clone, Copy)]
enum BtnStyle {
    /// Toggle / picker; `true` = currently selected.
    Pick(bool),
    /// One-shot command.
    Act,
}

fn button(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &Look,
    text: impl Into<String>,
    action: PanelAction,
    style: BtnStyle,
) {
    // Shared kit paint: hover / pressed / selected follow `UiButton` (UiWidgetsPlugin).
    let state = match style {
        BtnStyle::Pick(on) => UiButton::new(UiButtonVariant::Tab).selected(on),
        BtnStyle::Act => UiButton::new(UiButtonVariant::Normal),
    };
    let (bg, border, fg) = button_colors(look.p, &state, DeprecatedInteraction::None);
    parent
        .spawn((
            LogisticsOrdersAction(action),
            state,
            Button,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
            // Inset keyboard focus ring: an outer one would be clipped by the scroll body.
            Outline::new(Val::Px(2.0), Val::Px(-2.0), Color::NONE),
        ))
        .with_children(|b| {
            b.spawn((UiButtonLabel, Text::new(text), look.tf.clone(), TextColor(fg)));
        });
}

/// A command the sim would refuse: painted disabled, and without a [`LogisticsOrdersAction`], so
/// neither a click nor keyboard focus can land on it.
fn refused_button(parent: &mut ChildSpawnerCommands<'_>, look: &Look, text: &str) {
    let state = UiButton::new(UiButtonVariant::Normal).disabled(true);
    let (bg, border, fg) = button_colors(look.p, &state, DeprecatedInteraction::None);
    parent
        .spawn((
            state,
            InteractionDisabled,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn((UiButtonLabel, Text::new(text), look.tf.clone(), TextColor(fg)));
        });
}

fn wrap_row(parent: &mut ChildSpawnerCommands<'_>, f: impl FnOnce(&mut ChildSpawnerCommands<'_>)) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(3.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(f);
}

fn card(parent: &mut ChildSpawnerCommands<'_>, look: &Look, f: impl FnOnce(&mut ChildSpawnerCommands<'_>)) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                padding: UiRect::all(Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(look.p.bevy_bg_deep()),
            BorderColor::all(look.p.bevy_border_subtle()),
        ))
        .with_children(f);
}

fn progress_bar(parent: &mut ChildSpawnerCommands<'_>, look: &Look, fraction: f32, color: Color) {
    parent
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(look.p.bevy_bg_elevated()),
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: Val::Percent(fraction.clamp(0.0, 1.0) * 100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(color),
            ));
        });
}

fn stepper(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &Look,
    caption: &str,
    value: String,
    make: fn(i32) -> PanelAction,
    steps: [i32; 2],
) {
    wrap_row(parent, |r| {
        label(r, look, format!("{caption:<14}"), look.muted());
        button(r, look, format!("-{}", steps[1]), make(-steps[1]), BtnStyle::Act);
        button(r, look, format!("-{}", steps[0]), make(-steps[0]), BtnStyle::Act);
        label(r, look, value, look.text_color());
        button(r, look, format!("+{}", steps[0]), make(steps[0]), BtnStyle::Act);
        button(r, look, format!("+{}", steps[1]), make(steps[1]), BtnStyle::Act);
    });
}

fn site_pick_row(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &Look,
    caption: &str,
    sites: &[&SiteRow],
    selected: Option<SiteId>,
    make: fn(SiteId) -> PanelAction,
    text: impl Fn(&SiteRow) -> String,
    empty_hint: &str,
) {
    label(parent, look, caption, look.muted());
    if sites.is_empty() {
        label(parent, look, empty_hint, look.warn());
        return;
    }
    let mut shown: Vec<&SiteRow> = sites.iter().copied().take(PICKER_CAP).collect();
    if let Some(sel) = selected.and_then(|id| sites.iter().find(|s| s.id == id)) {
        if !shown.iter().any(|s| s.id == sel.id) {
            shown.push(sel);
        }
    }
    let hidden = sites.len().saturating_sub(shown.len());
    wrap_row(parent, |r| {
        for s in &shown {
            button(r, look, text(s), make(s.id), BtnStyle::Pick(selected == Some(s.id)));
        }
        if hidden > 0 {
            label(r, look, format!("+{hidden} more (Sites tab)"), look.muted());
        }
    });
}

fn build_header(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    let fleet = snap.fleet(state.draft.owner);
    wrap_row(root, |r| {
        label(
            r,
            look,
            format!(
                "{} need attention · {} of {} vehicles available",
                attention_count(snap, state.draft.owner),
                fleet.free,
                fleet.total
            ),
            look.text_color(),
        );
    });
    if let Some(err) = &state.last_error {
        label(root, look, format!("! {err}"), look.danger());
    }
    if let Some(msg) = &state.last_status {
        label(root, look, msg.clone(), look.data());
    }
    if let Some(r) = snap.rejected.last() {
        label(root, look, format!("sim rejected {r}"), look.warn());
    }
}

fn build_tabs(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    let live = |standing: bool| {
        snap.orders
            .iter()
            .filter(|o| o.owner == state.draft.owner && o.standing == standing && !o.status.is_terminal())
            .count()
    };
    let starving = snap
        .demands
        .iter()
        .filter(|d| d.owner == state.draft.owner && d.health == DemandHealth::Starving)
        .count();
    let demands = if starving > 0 {
        format!("Supply needs ({starving} urgent)")
    } else {
        "Supply needs".to_string()
    };
    let tabs = [
        (OrdersTab::Demands, demands),
        (OrdersTab::Runs, format!("Deliveries ({})", live(false))),
        (OrdersTab::Lines, format!("Supply lines ({})", live(true))),
        (OrdersTab::Fleet, "Fleet".to_string()),
        (OrdersTab::Sites, "Sites".to_string()),
        (OrdersTab::Priorities, "Priorities".to_string()),
    ];
    wrap_row(root, |r| {
        for (tab, text) in tabs {
            button(r, look, text, PanelAction::Tab(tab), BtnStyle::Pick(state.tab == tab));
        }
    });
}

fn build_new_order(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    let draft = &state.draft;
    if draft.source.is_some() || draft.sink.is_some() {
        label(root, look, format!("{} → {}", site_label(snap, draft.source), site_label(snap, draft.sink)),
            look.text_color());
    }
    wrap_row(root, |r| {
        button(r, look, "Supply line", PanelAction::Kind(DraftKind::Line), BtnStyle::Pick(draft.kind == DraftKind::Line));
        button(r, look, "Supply run", PanelAction::Kind(DraftKind::Run), BtnStyle::Pick(draft.kind == DraftKind::Run));
    });
    label(
        root,
        look,
        match draft.kind {
            DraftKind::Line => "Continuous: trucks keep the destination topped up whenever its stock falls below the reorder point.",
            DraftKind::Run => "One-off: deliver a fixed amount using free trucks, repeating trips until done, then release them.",
        },
        look.muted(),
    );

    let cargo = draft.cargo.trim().to_string();
    let sources = source_sites(snap, draft.owner);
    site_pick_row(
        root,
        look,
        "From (depots / plants with stock)",
        &sources,
        draft.source,
        PanelAction::Source,
        |s| match stock_of(s, &cargo) {
            Some(r) => format!("{} · {} {}", s.name, r.on_hand, r.unit),
            None => format!("{} · no {cargo}", s.name),
        },
        "No depot or plant has stock available.",
    );
    let sinks = sink_sites(snap, draft.owner, draft.source);
    site_pick_row(
        root,
        look,
        "To (any site)",
        &sinks,
        draft.sink,
        PanelAction::Sink,
        |s| format!("{} ({})", s.name, s.role.label()),
        "no other site registered",
    );

    label(root, look, "Cargo", look.muted());
    wrap_row(root, |r| {
        for c in cargo_options(snap, draft.source) {
            let selected = c == cargo;
            button(r, look, c.clone(), PanelAction::Cargo(c), BtnStyle::Pick(selected));
        }
    });

    let unit = CargoKind::new(cargo.clone()).unit_label();
    match draft.kind {
        DraftKind::Run => stepper(
            root,
            look,
            "Quantity",
            format!("{} {unit}", draft.quantity),
            PanelAction::Quantity,
            [1, 10],
        ),
        DraftKind::Line => {
            let existing = draft.sink.and_then(|sink| {
                snap.demands
                    .iter()
                    .find(|d| d.site == sink && d.cargo == cargo)
            });
            if let Some(d) = existing {
                label(
                    root,
                    look,
                    format!(
                        "Demand: keep {} {unit}, reorder below {} (published by {})",
                        d.buffer_target,
                        d.reorder_point,
                        d.consumer.label()
                    ),
                    look.text_color(),
                );
            } else {
                stepper(root, look, "Keep on hand", format!("{} {unit}", draft.buffer_target), PanelAction::Buffer, [10, 100]);
                label(root, look, format!("Reorder below {} {unit}", draft.reorder_point.min(draft.buffer_target)), look.muted());
                stepper(root, look, "Consumption", format!("{} {unit}/min", draft.draw_rate_per_min), PanelAction::DrawRate, [1, 10]);
            }
        }
    }

    wrap_row(root, |r| {
        label(r, look, "Priority", look.muted());
        button(r, look, draft.priority.label(), PanelAction::CyclePriority, BtnStyle::Act);
        label(r, look, "Vehicles", look.muted());
        button(
            r,
            look,
            if draft.cap_vehicles { "cap on" } else { "no cap" },
            PanelAction::ToggleCap,
            BtnStyle::Pick(draft.cap_vehicles),
        );
        if draft.cap_vehicles {
            button(r, look, "-", PanelAction::CapDelta(-1), BtnStyle::Act);
            label(r, look, format!("{}", draft.vehicle_cap), look.text_color());
            button(r, look, "+", PanelAction::CapDelta(1), BtnStyle::Act);
        }
    });
    button(
        root,
        look,
        match draft.kind {
            DraftKind::Line => "Start supply line",
            DraftKind::Run => "Dispatch supply run",
        },
        PanelAction::Submit,
        BtnStyle::Act,
    );
}

fn build_order_row(root: &mut ChildSpawnerCommands<'_>, look: &Look, snap: &LogisticsOrdersSnapshot, row: &OrderRow) {
    card(root, look, |c| {
        if let Some(advice) = blocked_advice(row) {
            label(c, look, advice, look.status_color(row.status));
        }
        label(c, look, order_title(row), look.text_color());
        if snap.auto_made.contains(&row.id) {
            label(c, look, "Supplied automatically", look.text_color());
        }
        progress_bar(c, look, row.progress(), look.status_color(row.status));
        label(
            c,
            look,
            if row.standing {
                line_detail_text(row, demand_for_line(snap, row))
            } else {
                run_progress_text(row)
            },
            look.text_color(),
        );
        let mut info = format!("{} · {}", row.status_label, row.priority.label());
        if row.vehicles > 0 {
            info.push_str(&format!(" · trucks x{}", row.vehicles));
        }
        if let Some(cap) = row.vehicle_cap {
            info.push_str(&format!(" (cap {cap})"));
        }
        if let Some(eta) = row.next_eta_ticks {
            info.push_str(&format!(" · next drop {}", format_eta(eta)));
        }
        if row.lost > 0 {
            info.push_str(&format!(" · lost {} {}", row.lost, row.unit));
        }
        label(c, look, info, look.status_color(row.status));
        let ctl = order_controls(row);
        let refusal = snap.cancel_refused.get(&row.id).copied().filter(|_| ctl.cancel);
        if ctl.pause || ctl.resume || ctl.cancel || ctl.priority {
            wrap_row(c, |r| {
                if ctl.pause {
                    button(r, look, "Pause", PanelAction::Pause(row.id), BtnStyle::Act);
                }
                if ctl.resume {
                    button(r, look, "Resume", PanelAction::Resume(row.id), BtnStyle::Act);
                }
                if refusal.is_some() {
                    refused_button(r, look, "Cancel");
                } else if ctl.cancel {
                    button(r, look, "Cancel", PanelAction::Cancel(row.id), BtnStyle::Act);
                }
                if ctl.priority {
                    button(r, look, "Prio +", PanelAction::SetOrderPriority(row.id, priority_up(row.priority)), BtnStyle::Act);
                    button(r, look, "Prio -", PanelAction::SetOrderPriority(row.id, priority_down(row.priority)), BtnStyle::Act);
                }
            });
        }
        if let Some(reason) = refusal {
            label(c, look, reason, look.warn());
        }
    });
}

fn build_orders_tab(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot, standing: bool) {
    heading(root, look, if standing { "Standing lines" } else { "One-off runs" });
    button(
        root,
        look,
        if state.show_finished { "hide finished" } else { "show finished" },
        PanelAction::ToggleShowFinished,
        BtnStyle::Pick(state.show_finished),
    );
    let mut rows = visible_orders(snap, standing, state.show_finished);
    rows.retain(|row| row.owner == state.draft.owner);
    if rows.is_empty() {
        label(
            root,
            look,
            if standing {
                "No supply lines. Use the New order tab."
            } else {
                "No supply runs. Use the New order tab."
            },
            look.muted(),
        );
    }
    for row in rows {
        build_order_row(root, look, snap, row);
    }
}

fn build_demands_tab(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    heading(root, look, "Supply needs");
    let mut needs: Vec<_> = snap.demands.iter().filter(|d| d.owner == state.draft.owner).collect();
    if needs.is_empty() {
        label(root, look, "No sites are requesting supplies.", look.muted());
    }
    button(
        root,
        look,
        if state.auto_supply {
            "Auto-supply ON: new demands get lines from the nearest stocked depot"
        } else {
            "Auto-supply OFF: click to start lines for new demands automatically"
        },
        PanelAction::ToggleAutoSupply,
        BtnStyle::Pick(state.auto_supply),
    );
    let advice = suggest_lines_for_unserved(snap, state.draft.owner);
    if !advice.commands.is_empty() {
        button(
            root,
            look,
            format!("Auto-supply: start {} from nearest stocked depots", crate::gui::style::widgets::counted(advice.commands.len(), "line")),
            PanelAction::AutoSupply,
            BtnStyle::Act,
        );
    }
    for gap in &advice.gaps {
        let AdvisorGap::NoSourceWithStock { site, cargo } = gap;
        let name = snap.site(*site).map_or("?", |s| s.name.as_str());
        label(root, look, format!("{name}: no depot holds {cargo}"), look.warn());
    }
    needs.sort_by_key(|d| (std::cmp::Reverse(d.health.severity()), d.served_by != 0));
    for d in needs {
        // Held-up supply leads with what to do about it.
        let lead = if d.served_by > 0 {
            line_advice_for_demand(snap, d.site, &d.cargo)
        } else if d.health == DemandHealth::Satisfied {
            None
        } else if advice.gaps.iter().any(|AdvisorGap::NoSourceWithStock { site, cargo }| *site == d.site && *cargo == d.cargo) {
            Some(format!("Do: Stock {} at a depot · Why: no depot holds it", d.cargo))
        } else {
            Some(format!("Do: Press + Create line · Why: nothing supplies {}", d.site_name))
        };
        card(root, look, |c| {
            if let Some(lead) = &lead {
                label(c, look, lead.clone(), look.health_color(d.health));
            }
            label(
                c,
                look,
                format!("{} · {} · {} · {}", d.site_name, d.cargo, d.consumer.label(), d.priority.label()),
                look.health_color(d.health),
            );
            progress_bar(c, look, d.fill_ratio(), look.health_color(d.health));
            label(
                c,
                look,
                format!(
                    "{}/{} {} (+{} inbound) · reorder < {} · draw {} {}/min",
                    d.on_hand, d.buffer_target, d.unit, d.inbound, d.reorder_point, d.draw_rate_per_min, d.unit
                ),
                look.text_color(),
            );
            let mut extra = Vec::new();
            if let Some(t) = d.time_to_empty_ticks {
                extra.push(format!("empty in {}", format_eta(t)));
            }
            if let (Some(n), Some(rt)) = (d.trucks_needed, d.round_trip_ticks) {
                extra.push(format!("needs {} (round trip {})", crate::gui::style::widgets::counted(n as usize, "truck"), format_eta(rt)));
            }
            if d.shortfall_total > 0 {
                extra.push(format!("short {} {}", d.shortfall_total, d.unit));
            }
            if !extra.is_empty() {
                label(c, look, extra.join(" · "), look.muted());
            }
            if d.served_by == 0 {
                wrap_row(c, |r| {
                    label(r, look, "no supply line", look.warn());
                    button(
                        r,
                        look,
                        "+ Create line",
                        PanelAction::PrefillDemand { site: d.site, cargo: d.cargo.clone(), kind: DraftKind::Line },
                        BtnStyle::Act,
                    );
                    let deficit = demand_deficit(d);
                    if deficit > 0 {
                        button(
                            r,
                            look,
                            format!("+ Run {deficit} {}", d.unit),
                            PanelAction::PrefillDemand { site: d.site, cargo: d.cargo.clone(), kind: DraftKind::Run },
                            BtnStyle::Act,
                        );
                    }
                });
            } else {
                label(c, look, format!("served by {}", crate::gui::style::widgets::counted(d.served_by as usize, "line")), look.muted());
            }
        });
    }
}

fn build_fleet_tab(root: &mut ChildSpawnerCommands<'_>, look: &Look, snap: &LogisticsOrdersSnapshot, owner: OwnerId) {
    heading(root, look, "Fleet");
    let fleet = snap.fleet(owner);
    if fleet.total == 0 {
        label(root, look, "No vehicles are assigned to logistics.", look.muted());
    }
    let mut vehicles: Vec<_> = snap.vehicles.iter().filter(|v| v.owner == owner).collect();
    // Held trucks have no map marker, so this list must never cut them off.
    vehicles.sort_by_key(|v| !v.unknown_legacy_held);
    for v in vehicles.iter().take(LIST_CAP) {
        let at = snap.site(v.at).map_or("?", |s| s.name.as_str());
        let job = match (v.order, &v.cargo) {
            (Some(o), Some(c)) => format!("#{} {} {}", o.0, v.load, c),
            _ => String::new(),
        };
        if v.unknown_legacy_held {
            let claims = crate::economy::logistics::orders::snapshot::held_claim_line(v.load, v.phase.ends_with("(loaded)"));
            label(root, look, format!("veh {} · {} · {job} · {claims}", v.id.0, v.phase), look.muted());
            label(root, look, "Keep held or load a verified earlier save. No position or ETA is available.", look.muted());
        } else {
            label(root, look, format!("veh {} cap {} · {} · near {at} {job}", v.id.0, v.capacity_units, v.phase), look.muted());
        }
    }
    if vehicles.len() > LIST_CAP {
        label(root, look, format!("{} more vehicles", vehicles.len() - LIST_CAP), look.muted());
    }
}

fn build_sites_tab(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    root.spawn((OrdersPanelSitePicker, Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(4.0),
        flex_shrink: 0.0,
        ..default()
    }));
    heading(root, look, "Stock and order endpoints");
    let sites: Vec<_> = snap.sites.iter().filter(|s| s.owner == state.draft.owner).collect();
    for s in sites.iter().take(LIST_CAP) {
        card(root, look, |c| {
            label(c, look, format!("{} · {} · faction {} · tile {},{}", s.name, s.role.label(), s.owner.0, s.tile[0], s.tile[1]), look.text_color());
            wrap_row(c, |r| {
                button(r, look, "Use as source", PanelAction::Source(s.id), BtnStyle::Pick(state.draft.source == Some(s.id)));
                button(r, look, "Use as destination", PanelAction::Sink(s.id), BtnStyle::Pick(state.draft.sink == Some(s.id)));
            });
            for r in &s.stock {
                label(
                    c,
                    look,
                    format!("  {}: {} {} (reserved {}, inbound {})", r.cargo, r.on_hand, r.unit, r.reserved_out, r.inbound),
                    look.muted(),
                );
            }
        });
    }
    if sites.len() > LIST_CAP {
        label(root, look, format!("{} more sites", sites.len() - LIST_CAP), look.muted());
    }
}

/// Sites sharing this owner's fleet, with a draw demand or a live inbound order.
#[must_use]
pub fn receiving_sites(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> Vec<&SiteRow> {
    let mut ids: std::collections::BTreeSet<SiteId> = snap.demands.iter().map(|d| d.site).collect();
    ids.extend(snap.orders.iter().filter(|o| !o.status.is_terminal()).map(|o| o.sink));
    let mut rows: Vec<&SiteRow> = snap.sites.iter().filter(|s| s.owner == owner && ids.contains(&s.id)).collect();
    rows.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.name.cmp(&b.name)).then(a.id.0.cmp(&b.id.0)));
    rows
}

/// Expected share of trucks per site from the priority curve alone, over `sites` (0..1).
#[must_use]
pub fn priority_share_fraction(sites: &[&SiteRow], site: SiteId) -> f32 {
    let total: u32 = sites.iter().map(|s| site_priority_share(s.priority)).sum();
    let own = sites.iter().find(|s| s.id == site).map_or(0, |s| site_priority_share(s.priority));
    if total == 0 { 0.0 } else { own as f32 / total as f32 }
}

fn build_priorities_tab(root: &mut ChildSpawnerCommands<'_>, look: &Look, snap: &LogisticsOrdersSnapshot, owner: OwnerId) {
    heading(root, look, "Delivery priority");
    label(
        root,
        look,
        format!(
            "Higher priority gives a site a larger share of available trucks. Normal is {SITE_PRIORITY_DEFAULT}."
        ),
        look.muted(),
    );
    let rows = receiving_sites(snap, owner);
    if rows.is_empty() {
        label(root, look, "No site is waiting for deliveries yet.", look.muted());
        return;
    }
    for s in rows.iter().take(LIST_CAP) {
        let share = priority_share_fraction(&rows, s.id);
        card(root, look, |c| {
            wrap_row(c, |r| {
                label(r, look, format!("{:<22}", s.name), look.text_color());
                if s.priority > SITE_PRIORITY_MIN {
                    button(r, look, "-", PanelAction::SitePriority(s.id, s.priority - 1), BtnStyle::Act);
                } else {
                    refused_button(r, look, "-");
                }
                label(r, look, format!("{:>2}", s.priority), look.p.bevy_accent_terminal());
                if s.priority < SITE_PRIORITY_MAX {
                    button(r, look, "+", PanelAction::SitePriority(s.id, s.priority + 1), BtnStyle::Act);
                } else {
                    refused_button(r, look, "+");
                }
                for (text, p) in [("low", 4u8), ("normal", SITE_PRIORITY_DEFAULT), ("high", 12), ("top", SITE_PRIORITY_MAX)] {
                    button(r, look, text, PanelAction::SitePriority(s.id, p), BtnStyle::Pick(s.priority == p));
                }
            });
            label(c, look, format!("{} · estimated truck share {:.0}%", s.role.label(), share * 100.0), look.muted());
            progress_bar(c, look, share, look.p.bevy_accent_terminal());
        });
    }
    if rows.len() > LIST_CAP {
        label(root, look, format!("+{} more", rows.len() - LIST_CAP), look.muted());
    }
}

fn build_footer(root: &mut ChildSpawnerCommands<'_>, look: &Look, state: &LogisticsOrdersPanelState, snap: &LogisticsOrdersSnapshot) {
    button(
        root,
        look,
        "Keep routes visible after closing",
        PanelAction::ToggleAlwaysRoutes,
        BtnStyle::Pick(state.always_show_routes),
    );
    if !snap.events.is_empty() {
        heading(root, look, "Recent logistics activity");
        for e in snap.events.iter().rev().take(5) {
            label(root, look, format!("t{} {}", e.tick, e.text), look.muted());
        }
    }
}

fn spawn_orders_panel(commands: &mut Commands, look: &Look) -> Entity {
    let root = commands
        .spawn((
            LogisticsOrdersBevyRoot,
            crate::gui::hud::panel_drag::HudPanelDrag::default(),
            Node {
                position_type: PositionType::Absolute,
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            RelativeCursorPosition::default(),
            BackgroundColor(look.p.bevy_hud_panel_fill()),
            BorderColor {
                bottom: look.p.bevy_accent_terminal(),
                ..BorderColor::all(look.p.bevy_border_subtle())
            },
            FocusPolicy::Block,
            ZIndex(955),
        ))
        .id();
    commands.entity(root).with_children(|root| {
        root.spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        }).with_children(|bar| {
            heading(bar, look, "Logistics  ·  drag the title bar");
            wrap_row(bar, |actions| {
                button(actions, look, "New order", PanelAction::Tab(OrdersTab::New), BtnStyle::Act);
                button(actions, look, "Close", PanelAction::Close, BtnStyle::Act);
            });
        });
        root.spawn((
            OrdersPanelHaulNotice,
            Node { flex_shrink: 0.0, ..default() },
            Text::new(""),
            look.tf.clone(),
            TextColor(look.warn()),
        ));
    });
    root
}

fn refresh_orders_panel(
    commands: &mut Commands,
    root: Entity,
    content: Option<Entity>,
    look: &Look,
    state: &LogisticsOrdersPanelState,
    snap: &LogisticsOrdersSnapshot,
    scroll: Vec2,
) {
    if let Some(content) = content {
        commands.entity(content).despawn();
    }
    commands.entity(root).with_children(|root| {
        root.spawn((OrdersPanelContent, Node {
            flex_direction: FlexDirection::Column,
            min_height: Val::Px(0.0),
            row_gap: Val::Px(6.0),
            ..default()
        })).with_children(|content| {
            content.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            }).with_children(|header| {
                build_header(header, look, state, snap);
                build_tabs(header, look, state, snap);
            });
            content.spawn((
                OrdersPanelScroll,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    min_height: Val::Px(0.0),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                RelativeCursorPosition::default(),
                ScrollPosition(scroll),
            )).with_children(|body| {
                match state.tab {
                    OrdersTab::New => build_new_order(body, look, state, snap),
                    OrdersTab::Runs => build_orders_tab(body, look, state, snap, false),
                    OrdersTab::Lines => build_orders_tab(body, look, state, snap, true),
                    OrdersTab::Demands => build_demands_tab(body, look, state, snap),
                    OrdersTab::Fleet => build_fleet_tab(body, look, snap, state.draft.owner),
                    OrdersTab::Sites => build_sites_tab(body, look, state, snap),
                    OrdersTab::Priorities => build_priorities_tab(body, look, snap, state.draft.owner),
                }
                build_footer(body, look, state, snap);
            });
        });
    });
}

fn orders_panel_placed(left: f32, tray_height: f32, offset: Vec2) -> (f32, f32) {
    (left + offset.x, (tray_height - offset.y).max(0.0))
}

fn orders_panel_bounds(window_size: Vec2, tray_height: f32) -> (Vec2, f32) {
    let left = crate::gui::in_game_hud::CONTEXT_TRAY_LEFT_INSET_PX;
    let width = (window_size.x - left - 12.0).clamp(1.0, 660.0);
    let available_height = (window_size.y - tray_height - 64.0).max(1.0);
    (Vec2::new(width, available_height.min(window_size.y * 0.58)), left)
}

fn position_orders_panel(
    windows: Query<&Window, With<PrimaryWindow>>,
    tray: Res<crate::gui::hud::context_tray::ContextTrayState>,
    tray_nodes: Query<&ComputedNode, With<crate::gui::hud::context_tray::ContextTrayRoot>>,
    mut state: ResMut<LogisticsOrdersPanelState>,
    mut roots: Query<(&mut Node, &mut crate::gui::hud::panel_drag::HudPanelDrag), With<LogisticsOrdersBevyRoot>>,
) {
    let Ok(window) = windows.single() else { return };
    let fallback = crate::gui::hud::simulation_pointer_gate::context_tray_chrome_height(&tray);
    let rail = tray_nodes
        .single()
        .ok()
        .filter(|node| !node.is_empty())
        .map(|node| node.size().y * node.inverse_scale_factor)
        .unwrap_or(fallback);
    let (size, left) = orders_panel_bounds(Vec2::new(window.width(), window.height()), rail);
    for (mut node, mut drag) in &mut roots {
        if drag.offset == Vec2::ZERO && state.panel_offset != Vec2::ZERO {
            drag.offset = state.panel_offset;
        }
        if state.panel_offset != drag.offset {
            state.panel_offset = drag.offset;
        }
        let (placed_left, placed_bottom) = orders_panel_placed(left, rail, drag.offset);
        let geometry = (
            Val::Px(placed_left),
            Val::Px(placed_bottom),
            Val::Px(size.x),
            Val::Px(size.y),
        );
        if (node.left, node.bottom, node.width, node.max_height) != geometry {
            (node.left, node.bottom, node.width, node.max_height) = geometry;
        }
    }
}

fn sync_orders_haul_notice(
    prompt: Option<Res<BlockedHaulPrompt>>,
    mut labels: Query<(&mut Text, &mut Node), With<OrdersPanelHaulNotice>>,
) {
    if labels.is_empty() {
        return;
    }
    let notice = prompt.as_deref().and_then(format_blocked_haul_line);
    for (mut text, mut node) in &mut labels {
        let display = if notice.is_some() { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        crate::gui::style::widgets::set_text_if_changed(&mut text, notice.as_deref().unwrap_or_default().to_string());
    }
}

fn sync_orders_site_picker(
    mut commands: Commands,
    picker: Query<Entity, With<OrdersPanelSitePicker>>,
    sites: Query<(Entity, Option<&Name>), With<LogisticsSiteRoot>>,
    focus: Res<HudLogisticsFocus>,
    palette: Res<UiPalette>,
    mono: Res<CmdUiMonoFont>,
    mut previous: Local<Option<(Entity, Option<Entity>, Vec<(Entity, String)>)>>,
) {
    let Ok(picker) = picker.single() else {
        *previous = None;
        return;
    };
    let mut rows: Vec<_> = sites.iter().map(|(entity, name)| {
        (entity, name.map_or_else(|| "Supply hub".to_string(), ToString::to_string))
    }).collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let key = (picker, focus.tracked_entity, rows);
    if previous.as_ref() == Some(&key) {
        return;
    }
    let look = Look {
        tf: TextFont::from_font_size(12.0).with_font(mono.0.clone()),
        p: &palette,
    };
    commands.entity(picker).despawn_related::<Children>().with_children(|panel| {
        heading(panel, &look, "Track a supply hub");
        if key.2.is_empty() {
            label(panel, &look, "No supply hubs are available to track.", look.muted());
        }
        wrap_row(panel, |row| {
            for (entity, name) in &key.2 {
                button(row, &look, name.clone(), PanelAction::TrackSite(*entity),
                    BtnStyle::Pick(key.1 == Some(*entity)));
            }
        });
    });
    *previous = Some(key);
}

/// The two resources that style the panel.
#[derive(SystemParam)]
struct PanelStyle<'w> {
    palette: Res<'w, UiPalette>,
    mono: Res<'w, CmdUiMonoFont>,
}

fn sync_logistics_orders_bevy_panel(
    mut commands: Commands,
    state: Res<LogisticsOrdersPanelState>,
    snap: Option<Res<LogisticsOrdersSnapshotRes>>,
    style: PanelStyle,
    mut window: ParamSet<(
        Query<Entity, With<LogisticsOrdersBevyRoot>>,
        Query<Entity, With<OrdersPanelContent>>,
        Query<&ScrollPosition, With<OrdersPanelScroll>>,
        Query<&LogisticsOrdersAction>,
        Query<(Entity, &ContextTrayTabButton)>,
    )>,
    mut stamp: Local<OrdersPanelStamp>,
    mut focus: Option<ResMut<InputFocus>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
) {
    let root = window.p0().single().ok();
    if !state.visible {
        if let Some(root) = root {
            if let Some(focus) = focus.as_mut() {
                if focus.get().is_some_and(|entity| window.p3().contains(entity)) {
                    if let Some((button, _)) = window.p4().iter().find(|(_, tab)| tab.0 == ContextTrayTab::Logistics) {
                        focus.set(button, FocusCause::Navigated);
                    } else {
                        focus.clear();
                    }
                }
            }
            commands.entity(root).despawn();
        }
        stamp.key = 0;
        return;
    }

    let empty = LogisticsOrdersSnapshot::default();
    let snapshot = snap.as_deref().map_or(&empty, |snap| &snap.0);
    let next = panel_stamp(snapshot, state.as_ref());
    stamp.frames = stamp.frames.saturating_add(1);
    // A data rebuild between press and release would swallow the click.
    let held = mouse.is_some_and(|mouse| mouse.pressed(MouseButton::Left));
    if root.is_some() && (stamp.key == next
        || (!state.is_changed() && (held || stamp.frames < ORDERS_PANEL_DATA_REFRESH_FRAMES)))
    {
        return;
    }
    stamp.frames = 0;
    if let Ok(pos) = window.p2().single() {
        stamp.scroll = pos.0;
    }
    if stamp.tab != Some(state.tab) {
        stamp.scroll = Vec2::ZERO;
        stamp.tab = Some(state.tab);
    }
    let content = window.p1().single().ok();
    let look = Look {
        tf: TextFont::from_font_size(12.0).with_font(style.mono.0.clone()),
        p: &style.palette,
    };
    let root = root.unwrap_or_else(|| spawn_orders_panel(&mut commands, &look));
    refresh_orders_panel(&mut commands, root, content, &look, state.as_ref(), snapshot, stamp.scroll);
    stamp.key = next;
}

/// Panel buttons in on-screen order.
fn panel_controls(
    root: Entity,
    children: &Query<&Children>,
    actions: &Query<&LogisticsOrdersAction>,
) -> (Vec<Entity>, Vec<PanelAction>) {
    children
        .iter_descendants_depth_first::<Children>(root)
        .filter_map(|e| actions.get(e).ok().map(|a| (e, a.0.clone())))
        .unzip()
}

fn remember_orders_panel_focus(
    focus: Option<Res<InputFocus>>,
    roots: Query<Entity, With<LogisticsOrdersBevyRoot>>,
    children: Query<&Children>,
    actions: Query<&LogisticsOrdersAction>,
    mut memo: ResMut<OrdersPanelFocusMemo>,
) {
    memo.0 = None;
    let (Some(focused), Ok(root)) = (focus.and_then(|f| f.get()), roots.single()) else { return };
    let (entities, controls) = panel_controls(root, &children, &actions);
    let index = entities.iter().position(|e| *e == focused);
    memo.0 = index.and_then(|i| focus_slot(&controls, i)).map(|slot| (focused, slot));
}

/// Hand focus to the rebuilt copy of the focused button (content or hub picker rebuilds).
fn restore_orders_panel_focus(
    focus: Option<ResMut<InputFocus>>,
    roots: Query<Entity, With<LogisticsOrdersBevyRoot>>,
    children: Query<&Children>,
    actions: Query<&LogisticsOrdersAction>,
    mut memo: ResMut<OrdersPanelFocusMemo>,
) {
    let (Some(mut focus), Ok(root)) = (focus, roots.single()) else { return };
    let Some((old, slot)) = memo.0.take() else { return };
    if focus.get() != Some(old) || actions.contains(old) {
        return;
    }
    let (entities, controls) = panel_controls(root, &children, &actions);
    if let Some(i) = focus_successor(&controls, &slot) {
        focus.set(entities[i], FocusCause::Navigated);
    }
}

/// The window's controls as keyboard navigation reads them.
#[derive(SystemParam)]
struct OrdersPanelTree<'w, 's> {
    roots: Query<'w, 's, Entity, With<LogisticsOrdersBevyRoot>>,
    children: Query<'w, 's, &'static Children>,
    buttons: Query<
        'w,
        's,
        (&'static UiButton, Has<InteractionDisabled>, &'static ComputedNode, &'static UiGlobalTransform),
        With<LogisticsOrdersAction>,
    >,
    bodies: Query<
        'w,
        's,
        (Entity, &'static ComputedNode, &'static UiGlobalTransform, &'static mut ScrollPosition),
        With<OrdersPanelScroll>,
    >,
    tabs: Query<'w, 's, &'static ContextTrayTabButton>,
}

/// Next enabled control in on-screen order, wrapping; enters at either end.
pub(crate) fn next_control(enabled: &[bool], current: Option<usize>, back: bool) -> Option<usize> {
    let len = enabled.len();
    let start = current.unwrap_or(if back { 0 } else { len.saturating_sub(1) });
    (1..=len)
        .map(|step| (start + if back { len - step } else { step }) % len)
        .find(|&i| enabled[i])
}

/// How far to scroll (logical px) so a span shows inside the view; zero when it already does.
pub(crate) fn reveal_delta(view_top: f32, view_height: f32, top: f32, height: f32) -> f32 {
    let below = (top + height - (view_top + view_height)).max(0.0);
    below.min(top - view_top)
}

/// A click outside the window hands the keys back to the map.
fn release_orders_panel_focus(
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    focus: Option<ResMut<InputFocus>>,
    roots: Query<(Entity, &RelativeCursorPosition), With<LogisticsOrdersBevyRoot>>,
    children: Query<&Children>,
) {
    let (Some(mouse), Some(mut focus), Ok((root, cursor))) = (mouse, focus, roots.single()) else { return };
    let clicked = [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
        .into_iter()
        .any(|button| mouse.just_pressed(button));
    if clicked
        && !cursor.cursor_over()
        && focus
            .get()
            .is_some_and(|f| children.iter_descendants::<Children>(root).any(|e| e == f))
    {
        focus.clear();
    }
}

/// Tab / Shift+Tab and arrows move between the window's buttons. Enter is pressed by the focused
/// widget itself; this only keeps it, and the camera keys, away from the map.
fn orders_panel_keyboard(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    state: Res<LogisticsOrdersPanelState>,
    focus: Option<ResMut<InputFocus>>,
    mut tree: OrdersPanelTree,
) {
    let (true, Some(mut focus), Ok(root)) = (state.visible, focus, tree.roots.single()) else { return };
    let (entities, enabled): (Vec<Entity>, Vec<bool>) = tree
        .children
        .iter_descendants_depth_first::<Children>(root)
        .filter_map(|e| tree.buttons.get(e).ok().map(|(b, off, ..)| (e, !b.disabled && !off)))
        .unzip();
    let focused = focus.get();
    let current = entities.iter().position(|e| Some(*e) == focused);
    // Focus on some other widget keeps its keys; the tray launcher leads into the window.
    let launcher = focused
        .is_some_and(|f| tree.tabs.get(f).is_ok_and(|tab| tab.0 == ContextTrayTab::Logistics));
    if current.is_none() && focused.is_some() && !launcher {
        return;
    }
    let tab = keys.just_pressed(KeyCode::Tab);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let back = (tab && shift) || keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::ArrowLeft]);
    let forward = tab || keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::ArrowRight]);
    // Until Tab enters the window, arrows still pan the map.
    let target = if (current.is_some() && (back || forward)) || tab {
        next_control(&enabled, current, back)
    } else {
        None
    };
    if current.is_some() {
        for code in [
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::Enter,
            KeyCode::NumpadEnter,
            KeyCode::Space,
            bindings.map_pan_north,
            bindings.map_pan_south,
            bindings.map_pan_west,
            bindings.map_pan_east,
            bindings.map_mouse_grip,
            bindings.map_zoom_in,
            bindings.map_zoom_out,
            bindings.map_rotate_ccw,
            bindings.map_rotate_cw,
            bindings.map_recenter_world,
            bindings.map_reset_zoom,
            bindings.map_frame_world,
            bindings.map_cycle_camera_mode,
        ] {
            keys.reset(code);
        }
    }
    if tab {
        keys.reset(KeyCode::Tab);
    }
    let Some(target) = target.map(|i| entities[i]) else { return };
    focus.set(target, FocusCause::Navigated);

    let Ok((_, _, node, at)) = tree.buttons.get(target) else { return };
    for (body, view, view_at, mut scroll) in &mut tree.bodies {
        if !tree.children.iter_descendants::<Children>(body).any(|e| e == target) {
            continue;
        }
        let logical = view.inverse_scale_factor;
        let delta = reveal_delta(
            (view_at.translation.y - view.size.y * 0.5) * logical,
            view.size.y * logical,
            (at.translation.y - node.size.y * 0.5) * logical,
            node.size.y * logical,
        );
        if delta != 0.0 {
            scroll.0.y = (scroll.0.y.min(advice::max_scroll_y(view)) + delta).max(0.0);
        }
    }
}

fn paint_orders_panel_focus(
    focus: Option<Res<InputFocus>>,
    palette: Res<UiPalette>,
    mut buttons: Query<(Entity, &mut Outline), With<LogisticsOrdersAction>>,
) {
    let focused = focus.and_then(|f| f.get());
    for (entity, mut outline) in &mut buttons {
        let color = if focused == Some(entity) { palette.bevy_accent_hot() } else { Color::NONE };
        if outline.color != color {
            outline.color = color;
        }
    }
}

fn logistics_orders_panel_scroll(
    mut wheel: MessageReader<MouseWheel>,
    mut roots: Query<(&RelativeCursorPosition, &ComputedNode, &mut ScrollPosition), With<OrdersPanelScroll>>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy += match ev.unit {
            MouseScrollUnit::Line => ev.y * 28.0,
            MouseScrollUnit::Pixel => ev.y,
        };
    }
    if dy == 0.0 {
        return;
    }
    for (cursor, node, mut pos) in &mut roots {
        if cursor.cursor_over() {
            pos.0.y = advice::scrolled(pos.0.y, dy, advice::max_scroll_y(node));
        }
    }
}

fn sync_auto_supply_mirror(
    policy: Res<crate::economy::logistics::orders::AutoSupplyPolicy>,
    mut state: ResMut<LogisticsOrdersPanelState>,
) {
    let on = policy.enabled(state.draft.owner);
    if state.auto_supply != on {
        state.auto_supply = on;
    }
}

fn activate_logistics_order_action(
    event: On<Activate>,
    mut state: ResMut<LogisticsOrdersPanelState>,
    mut policy: ResMut<crate::economy::logistics::orders::AutoSupplyPolicy>,
    snap: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    buttons: Query<&LogisticsOrdersAction>,
    sites: Query<(), With<LogisticsSiteRoot>>,
    mut focus: ResMut<HudLogisticsFocus>,
) {
    let Ok(action) = buttons.get(event.entity) else { return };
    if !state.visible {
        return;
    }
    match action.0 {
        PanelAction::TrackSite(entity) => {
            if sites.contains(entity) {
                focus.tracked_entity = Some(entity);
            }
        }
        PanelAction::ToggleAutoSupply => {
            let owner = state.draft.owner;
            let on = !policy.enabled(owner);
            policy.set(owner, on);
            state.ok(if on { "Auto-supply enabled" } else { "Auto-supply disabled" });
        }
        _ => {
            let empty = LogisticsOrdersSnapshot::default();
            let snap = snap.as_deref().map_or(&empty, |s| &s.0);
            if state.tab == OrdersTab::Sites
                && matches!(action.0, PanelAction::Source(_) | PanelAction::Sink(_))
            {
                state.tab = OrdersTab::New;
            }
            for cmd in apply_panel_action(&mut state, snap, action.0.clone()) {
                requests.write(LogisticsOrderRequest(cmd));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn logistics_drawer_fits_directly_above_the_bottom_tray() {
        for size in [Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0)] {
            let (panel, left) = orders_panel_bounds(size, 90.0);
            assert_eq!(left, crate::gui::in_game_hud::CONTEXT_TRAY_LEFT_INSET_PX);
            assert!(left + panel.x < size.x);
            assert!(size.y - 90.0 - panel.y >= 64.0);
        }
    }

    #[test]
    fn dragged_orders_panel_keeps_the_title_bar_on_screen() {
        let (left, bottom) = orders_panel_placed(104.0, 28.0, Vec2::new(40.0, -12.0));
        assert_eq!((left, bottom), (144.0, 40.0));
        let (_, floored) = orders_panel_placed(104.0, 28.0, Vec2::new(0.0, 80.0));
        assert_eq!(floored, 0.0);
    }

    #[test]
    fn logistics_shortcut_and_close_preserve_the_order_draft() {
        let mut state = LogisticsOrdersPanelState::default();
        assert_eq!(state.tab, OrdersTab::Demands);
        state.toggle(None);
        state.draft.cargo = "cement".to_string();
        state.toggle(Some(OrdersTab::New));
        assert!(state.visible);
        assert_eq!(state.tab, OrdersTab::New);
        apply_panel_action(&mut state, &LogisticsOrdersSnapshot::default(), PanelAction::Close);
        assert!(!state.visible);
        state.toggle(None);
        assert_eq!(state.draft.cargo, "cement");
    }

    #[test]
    fn logistics_drawer_uses_one_root_accepts_close_and_restores_launcher_focus() {
        let mut app = App::new();
        app.init_resource::<LogisticsOrdersPanelState>()
            .init_resource::<HudLogisticsFocus>()
            .init_resource::<crate::economy::logistics::orders::AutoSupplyPolicy>()
            .init_resource::<UiPalette>()
            .init_resource::<InputFocus>()
            .insert_resource(CmdUiMonoFont(Handle::default()))
            .add_message::<LogisticsOrderRequest>()
            .add_observer(activate_logistics_order_action)
            .add_systems(Update, sync_logistics_orders_bevy_panel);
        let launcher = app.world_mut().spawn(ContextTrayTabButton(ContextTrayTab::Logistics)).id();
        app.world_mut().resource_mut::<LogisticsOrdersPanelState>().toggle(None);
        app.update();

        let world = app.world_mut();
        let mut roots = world.query_filtered::<Entity, With<LogisticsOrdersBevyRoot>>();
        let root = roots.single(world).unwrap();
        let mut controls = world.query::<(Entity, &LogisticsOrdersAction)>();
        let close = controls.iter(world).find(|(_, control)| control.0 == PanelAction::Close).unwrap().0;
        world.trigger(Activate { entity: close });
        assert!(!world.resource::<LogisticsOrdersPanelState>().visible);
        world.resource_mut::<InputFocus>().set(close, FocusCause::Navigated);
        app.update();
        assert!(app.world().get_entity(root).is_err());
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(launcher));
    }
    use super::*;
    use crate::economy::logistics::orders::{SiteRow, StockRow};

    #[test]
    fn tab_skips_disabled_buttons_and_the_focused_window_keeps_camera_keys() {
        let mut app = App::new();
        app.init_resource::<LogisticsOrdersPanelState>()
            .init_resource::<InputBindings>()
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, orders_panel_keyboard);
        let world = app.world_mut();
        let root = world.spawn(LogisticsOrdersBevyRoot).id();
        let [first, _off, last] = [false, true, false].map(|off| {
            world
                .spawn((
                    LogisticsOrdersAction(PanelAction::Close),
                    UiButton::new(UiButtonVariant::Normal).disabled(off),
                    ComputedNode::default(),
                    UiGlobalTransform::default(),
                    ChildOf(root),
                ))
                .id()
        });
        let press = |app: &mut App, code: KeyCode| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(code);
            app.update();
        };
        let focused = |app: &App| app.world().resource::<InputFocus>().get();
        let held = |app: &App, code: KeyCode| app.world().resource::<ButtonInput<KeyCode>>().pressed(code);

        press(&mut app, KeyCode::Tab);
        assert_eq!(focused(&app), None, "closed window ignores keys");

        app.world_mut().resource_mut::<LogisticsOrdersPanelState>().toggle(None);
        press(&mut app, KeyCode::ArrowRight);
        assert!(held(&app, KeyCode::ArrowRight), "map keeps arrows until Tab enters");
        press(&mut app, KeyCode::Tab);
        assert_eq!(focused(&app), Some(first));
        press(&mut app, KeyCode::Tab);
        assert_eq!(focused(&app), Some(last));
        press(&mut app, KeyCode::ArrowRight);
        assert_eq!(focused(&app), Some(first));
        assert!(!held(&app, KeyCode::ArrowRight));
        press(&mut app, KeyCode::KeyW);
        assert!(!held(&app, KeyCode::KeyW));
    }

    #[test]
    fn a_focused_button_outside_the_view_is_scrolled_to() {
        assert_eq!(reveal_delta(100.0, 200.0, 150.0, 20.0), 0.0);
        assert_eq!(reveal_delta(100.0, 200.0, 310.0, 20.0), 30.0);
        assert_eq!(reveal_delta(100.0, 200.0, 70.0, 20.0), -30.0);
    }

    #[test]
    fn a_refresh_keeps_scroll_and_the_focused_button() {
        let mut app = App::new();
        app.init_resource::<LogisticsOrdersPanelState>()
            .init_resource::<OrdersPanelFocusMemo>()
            .init_resource::<UiPalette>()
            .init_resource::<InputFocus>()
            .insert_resource(CmdUiMonoFont(Handle::default()))
            .add_systems(
                Update,
                (remember_orders_panel_focus, sync_logistics_orders_bevy_panel, restore_orders_panel_focus).chain(),
            );
        app.world_mut().resource_mut::<LogisticsOrdersPanelState>().toggle(None);
        app.update();

        let world = app.world_mut();
        let mut controls = world.query::<(Entity, &LogisticsOrdersAction)>();
        let fleet = PanelAction::Tab(OrdersTab::Fleet);
        let old = controls.iter(world).find(|(_, c)| c.0 == fleet).unwrap().0;
        world.resource_mut::<InputFocus>().set(old, FocusCause::Navigated);
        let mut bodies = world.query_filtered::<&mut ScrollPosition, With<OrdersPanelScroll>>();
        bodies.single_mut(world).unwrap().0.y = 40.0;
        world.resource_mut::<LogisticsOrdersPanelState>().last_status = Some("sent".into());
        app.update();

        let world = app.world_mut();
        let new = world.resource::<InputFocus>().get().unwrap();
        assert_ne!(new, old);
        assert_eq!(world.get::<LogisticsOrdersAction>(new).map(|c| &c.0), Some(&fleet));
        let mut bodies = world.query_filtered::<&ScrollPosition, With<OrdersPanelScroll>>();
        assert_eq!(bodies.single(world).unwrap().0.y, 40.0);
    }

    fn site(id: u32, role: SiteRole) -> SiteRow {
        SiteRow {
            priority: 8,
            id: SiteId(id),
            name: format!("S{id}"),
            owner: OwnerId::PLAYER,
            role,
            world_xz: [0.0, 0.0],
            tile: [0, 0],
            stock: vec![StockRow {
                cargo: "ammo".into(),
                unit: "t",
                on_hand: 10,
                reserved_out: 0,
                inbound: 0,
            }],
        }
    }

    fn snap_with_sites() -> LogisticsOrdersSnapshot {
        LogisticsOrdersSnapshot {
            sites: vec![site(1, SiteRole::Depot), site(2, SiteRole::Front)],
            ..Default::default()
        }
    }

    #[test]
    fn submit_without_picks_reports_error_then_picked_form_emits_run_and_line() {
        let snap = snap_with_sites();
        let mut st = LogisticsOrdersPanelState::default();
        assert!(apply_panel_action(&mut st, &snap, PanelAction::Submit).is_empty());
        assert_eq!(st.last_error.as_deref(), Some("pick a source"));

        apply_panel_action(&mut st, &snap, PanelAction::Kind(DraftKind::Run));
        apply_panel_action(&mut st, &snap, PanelAction::Source(SiteId(1)));
        apply_panel_action(&mut st, &snap, PanelAction::Sink(SiteId(2)));
        apply_panel_action(&mut st, &snap, PanelAction::Quantity(10));
        let cmds = apply_panel_action(&mut st, &snap, PanelAction::Submit);
        assert_eq!(
            cmds,
            vec![LogisticsOrderCommand::CreateOneOffRun {
                owner: OwnerId::PLAYER,
                source: SiteId(1),
                sink: SiteId(2),
                cargo: CargoKind::new("ammo"),
                quantity: 50,
                priority: Priority::Normal,
                vehicle_cap: None,
            }]
        );
        assert!(st.last_error.is_none());

        apply_panel_action(&mut st, &snap, PanelAction::Kind(DraftKind::Line));
        let cmds = apply_panel_action(&mut st, &snap, PanelAction::Submit);
        assert!(matches!(
            cmds[..],
            [
                LogisticsOrderCommand::PublishDemand { .. },
                LogisticsOrderCommand::CreateStandingLine { source: SiteId(1), sink: SiteId(2), .. }
            ]
        ));
        assert_eq!(
            apply_panel_action(&mut st, &snap, PanelAction::Pause(OrderId(7))),
            vec![LogisticsOrderCommand::Pause { order: OrderId(7) }]
        );
    }

    fn pending_order(id: u32) -> OrderRow {
        OrderRow {
            id: OrderId(id), owner: OwnerId::PLAYER, standing: false, source: SiteId(1), sink: SiteId(2),
            source_name: "S1".into(), sink_name: "S2".into(), cargo: "ammo".into(), unit: "t",
            priority: Priority::Normal, status: OrderStatus::Pending, status_label: "pending".into(),
            quantity: Some(10), delivered: 0, in_flight: 0, remaining: 10, trips_done: 0, trips_planned: 1,
            vehicles: 0, vehicle_cap: None, next_eta_ticks: None, fill_ratio: None,
            throughput_per_min: 0.0, lost: 0, created_tick: 0, finished_tick: None,
        }
    }

    #[test]
    fn site_card_and_drawer_share_only_the_sites_owners_fleet() {
        let mut snap = snap_with_sites();
        snap.sites[0].owner = OwnerId(1);
        snap.orders = vec![pending_order(1), pending_order(2), pending_order(3)];
        snap.orders[2].sink = SiteId(1);
        snap.orders[2].owner = OwnerId(1);
        let waiting = receiving_sites(&snap, OwnerId::PLAYER);
        assert_eq!(waiting.len(), 1);
        assert_eq!(priority_share_fraction(&waiting, SiteId(2)), 1.0);
        let line = crate::gui::hud::site_priority_card_section::site_priority_line(&snap, SiteId(2));
        assert!(line.contains("100% of trucks among 1 site"), "{line}");
    }

    #[test]
    fn a_refused_cancel_is_disabled_unfocusable_and_says_why() {
        let reason = "cannot be cancelled, because of a test";
        let mut snap = snap_with_sites();
        snap.orders = vec![pending_order(1), pending_order(2)];
        snap.cancel_refused.insert(OrderId(1), reason);
        let mut app = App::new();
        app.init_resource::<LogisticsOrdersPanelState>()
            .init_resource::<UiPalette>()
            .insert_resource(CmdUiMonoFont(Handle::default()))
            .insert_resource(LogisticsOrdersSnapshotRes(snap))
            .add_systems(Update, sync_logistics_orders_bevy_panel);
        app.world_mut().resource_mut::<LogisticsOrdersPanelState>().toggle(Some(OrdersTab::Runs));
        app.update();

        let world = app.world_mut();
        let mut actions = world.query::<&LogisticsOrdersAction>();
        assert!(!actions.iter(world).any(|a| a.0 == PanelAction::Cancel(OrderId(1))));
        assert!(actions.iter(world).any(|a| a.0 == PanelAction::Cancel(OrderId(2))));
        let mut off = world.query_filtered::<&UiButton, With<InteractionDisabled>>();
        assert_eq!(off.iter(world).filter(|b| b.disabled).count(), 1);
        let mut texts = world.query::<&Text>();
        assert!(texts.iter(world).any(|t| t.0 == reason));
    }

    #[test]
    fn a_hostile_destination_is_refused_before_any_demand_is_published() {
        let mut snap = snap_with_sites();
        snap.sites[1].owner = OwnerId(1);
        snap.hostile.insert((OwnerId::PLAYER, OwnerId(1)));
        let mut st = LogisticsOrdersPanelState::default();
        apply_panel_action(&mut st, &snap, PanelAction::Source(SiteId(1)));
        apply_panel_action(&mut st, &snap, PanelAction::Sink(SiteId(2)));
        assert!(apply_panel_action(&mut st, &snap, PanelAction::Submit).is_empty());
        assert_eq!(st.last_error.as_deref(), Some("order refused: destination S2 is held by hostile faction 1"));
    }
}
