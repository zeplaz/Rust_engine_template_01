//! FEAT-13 — Events tab: category filter, grouped notices and click-to-pan.
//!
//! Reads [`PlayerEventLog`]; never writes it. A located row asks the camera owners to pan
//! ([`OpsStripIntelFocusRequest`] for the map, the AIR edge pill's minimap focus request).

use std::collections::HashMap;

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::engine::states::BaseState;
use crate::gui::style::widgets::{
    spawn_button, spawn_list_button, scroll_column_bundle, set_text_if_changed, UiButton,
    UiButtonVariant, UiKit, FONT_SMALL, FRAME_BORDER_PX, GAP, ROW_H, SECTION_GAP,
};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::MinimapShellState;
use crate::sim::effects::{
    is_recovery_label,
    PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity, PLAYER_EVENT_LOG_CAP,
};
use crate::terrain::generation::{chunk_cell_world_center, chunk_world_center};
use crate::terrain::world_scale_contract::{CHUNK_TILES_SIM, TILE_METRES_GAMEPLAY};

use super::context_tray::{ContextTrayBodyLine, ContextTrayBodyRoot, ContextTrayState, ContextTrayTab};
use super::ops_strip::OpsStripIntelFocusRequest;
use super::panel_state::HudPanelState;

/// Newest groups shown; older ones are counted in the note under the list.
const ROW_SLOTS: usize = 40;

const FILTERS: [(Option<PlayerEventCategory>, &str); 7] = [
    (None, "All"),
    (Some(PlayerEventCategory::Fire), "Fire"),
    (Some(PlayerEventCategory::Grid), "Grid"),
    (Some(PlayerEventCategory::Weather), "Weather"),
    (Some(PlayerEventCategory::Build), "Build"),
    (Some(PlayerEventCategory::Script), "Script"),
    (Some(PlayerEventCategory::Combat), "Combat"),
];

/// Repeated notices about one subject, folded in log order.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerEventNoticeGroup {
    pub key: String,
    pub category: PlayerEventCategory,
    pub count: usize,
    pub first_tick: u64,
    pub first_label: String,
    pub first_parent_id: Option<u64>,
    pub latest_tick: u64,
    pub latest_label: String,
    pub latest_severity: PlayerEventSeverity,
    pub latest_applied: bool,
    pub target_ref: String,
    /// Last recorded recovery ([`is_recovery_label`]).
    pub recovery_tick: Option<u64>,
}

fn notice_key(row: &PlayerEventRow) -> String {
    let category = row.category as u8;
    // A unit breaking and rallying is one story, wherever it happens.
    for verb in [" broke · ", " rallied · "] {
        if let Some((kind, unit)) = row.label.split_once(verb) {
            return format!("{category}|morale|{kind}|{unit}");
        }
    }
    // Offsite power lost and restored are one story for that plant.
    if row.label.starts_with("Nuclear · offsite power ") {
        return format!("{category}|offsite|{}", row.target_ref);
    }
    // A dam's card line changes with its damage state; the dam is the subject.
    if row.target_ref.starts_with("dam(") {
        return format!("{category}|{}", row.target_ref);
    }
    let mut label = String::with_capacity(row.label.len());
    if row.label.contains("entity(") {
        label.push_str(&row.label);
    } else {
        // "12 cells" and "7 cells" are the same notice.
        push_without_counts(&mut label, &row.label);
    }
    // A spreading fire names a new cell each time; its chunk is the subject. A ref that names no
    // place ("flood_trucks_3") carries a running count.
    let mut target = String::with_capacity(row.target_ref.len());
    if let Some((chunk, _)) = row.target_ref.split_once(", #") {
        target.push_str(chunk);
    } else if row.target_ref.contains('(') {
        target.push_str(&row.target_ref);
    } else {
        push_without_counts(&mut target, &row.target_ref);
    }
    format!("{category}|{target}|{label}")
}

/// Appends `text` with every run of digits folded to one `#`.
fn push_without_counts(out: &mut String, text: &str) {
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
}

/// Most groups remembered; the least recently updated are forgotten first.
const MAX_GROUPS: usize = PLAYER_EVENT_LOG_CAP;

/// Groups built up as rows arrive, so the first cause and count outlast the log's row cap.
#[derive(Resource, Default)]
struct EventNoticeLedger {
    /// Rows taken from the log so far, counting those it has since dropped.
    seen: u64,
    /// By key, with the position of the newest row in each group.
    groups: HashMap<String, (u64, PlayerEventNoticeGroup)>,
}

impl EventNoticeLedger {
    fn ingest(&mut self, log: &PlayerEventLog) {
        let total = log.dropped + log.rows.len() as u64;
        if total < self.seen {
            // The log was replaced.
            *self = Self::default();
        }
        let start = self.seen.saturating_sub(log.dropped) as usize;
        for (index, row) in log.rows.iter().enumerate().skip(start) {
            let key = notice_key(row);
            let (last, group) = self.groups.entry(key.clone()).or_insert_with(|| {
                let group = PlayerEventNoticeGroup {
                    key,
                    category: row.category,
                    count: 0,
                    first_tick: row.tick,
                    first_label: row.label.clone(),
                    first_parent_id: row.parent_id,
                    latest_tick: row.tick,
                    latest_label: String::new(),
                    latest_severity: row.severity,
                    latest_applied: row.dispatch_ok,
                    target_ref: String::new(),
                    recovery_tick: None,
                };
                (0, group)
            });
            *last = log.dropped + index as u64;
            group.count += 1;
            group.latest_tick = row.tick;
            group.latest_label.clone_from(&row.label);
            group.latest_severity = row.severity;
            group.latest_applied = row.dispatch_ok;
            group.target_ref.clone_from(&row.target_ref);
            if is_recovery_label(&row.label) {
                group.recovery_tick = Some(row.tick);
            }
        }
        self.seen = total;
        if self.groups.len() > MAX_GROUPS {
            let mut ages: Vec<u64> = self.groups.values().map(|(last, _)| *last).collect();
            ages.sort_unstable();
            let oldest_kept = ages[ages.len() - MAX_GROUPS];
            self.groups.retain(|_, (last, _)| *last >= oldest_kept);
        }
    }

    /// Most recently updated first.
    fn newest_first(&self) -> Vec<&PlayerEventNoticeGroup> {
        let mut groups: Vec<_> = self.groups.values().collect();
        groups.sort_by(|a, b| b.0.cmp(&a.0));
        groups.into_iter().map(|(_, group)| group).collect()
    }
}

/// Groups the rows now in the log by subject, most recently updated first.
#[must_use]
pub fn group_player_event_notices(log: &PlayerEventLog) -> Vec<PlayerEventNoticeGroup> {
    let mut ledger = EventNoticeLedger::default();
    ledger.ingest(log);
    let groups = ledger.newest_first().into_iter().cloned().collect();
    groups
}

fn fold_event_notices(log: Option<Res<PlayerEventLog>>, mut ledger: ResMut<EventNoticeLedger>) {
    let Some(log) = log else {
        return;
    };
    // Only touch the ledger when rows arrived, so its change flag means new notices.
    if log.dropped + log.rows.len() as u64 != ledger.seen {
        ledger.ingest(&log);
    }
}

/// Map position (tiles) named by a log row's `target_ref`; `None` when the writer recorded none.
#[must_use]
pub fn player_event_target_tile(target_ref: &str) -> Option<Vec2> {
    let (kind, rest) = target_ref.split_once('(')?;
    let mut parts = rest.strip_suffix(')')?.split(',').map(str::trim);
    let (a, b) = (parts.next()?, parts.next()?);
    let chunk = || Some(IVec2::new(a.parse().ok()?, b.parse().ok()?));
    let size = UVec2::splat(CHUNK_TILES_SIM);
    match kind {
        // A dam row keeps its own word so its states group together.
        "tile" | "dam" => Some(chunk()?.as_vec2() + Vec2::splat(0.5)),
        "ch" => Some(chunk_world_center(chunk()?, size)),
        "cell" => {
            let cell = parts.next()?.strip_prefix('#')?.parse().ok()?;
            Some(chunk_cell_world_center(chunk()?, size, cell))
        }
        // Metres. The air-defence writer records (0, 0) when it has no position.
        "air" => {
            let metres = Vec2::new(a.parse().ok()?, b.parse().ok()?);
            (metres != Vec2::ZERO).then(|| metres / TILE_METRES_GAMEPLAY)
        }
        _ => None,
    }
}

fn notice_text(group: &PlayerEventNoticeGroup) -> String {
    let category = FILTERS
        .iter()
        .find(|(filter, _)| *filter == Some(group.category))
        .map_or("", |(_, name)| *name);
    let severity = match group.latest_severity {
        PlayerEventSeverity::Info => "INFO",
        PlayerEventSeverity::Warn => "WARN",
        PlayerEventSeverity::Crit => "CRIT",
    };
    let applied = if group.latest_applied { "" } else { " (not applied)" };
    let mut text = format!(
        "{severity} {category}  x{}  {}{applied}  @ {}\n",
        group.count, group.latest_label, group.target_ref
    );
    if group.count == 1 {
        text.push_str(&format!("T{}", group.first_tick));
    } else {
        text.push_str(&format!(
            "latest T{} · first T{} {}",
            group.latest_tick, group.first_tick, group.first_label
        ));
    }
    if let Some(parent) = group.first_parent_id {
        text.push_str(&format!(" ←#{parent}"));
    }
    match group.recovery_tick {
        Some(tick) => text.push_str(&format!(" · recovered T{tick}")),
        // A single notice has nothing to recover from yet; keep its row short.
        None if group.count > 1 => text.push_str(" · recovery not recorded"),
        None => {}
    }
    text.push_str(if player_event_target_tile(&group.target_ref).is_some() {
        " · show on map"
    } else {
        " · no map location"
    });
    text
}

#[derive(Resource, Default)]
struct EventLogFilter(Option<PlayerEventCategory>);

#[derive(Component)]
struct EventLogPanel;

#[derive(Component)]
struct EventFilterChip(Option<PlayerEventCategory>);

#[derive(Component)]
struct EventLogRow {
    slot: usize,
    key: String,
    tile: Option<Vec2>,
}

/// Empty-list and overflow note.
#[derive(Component)]
struct EventLogNote;

pub(super) struct EventLogPanelPlugin;

impl Plugin for EventLogPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EventLogFilter>()
            .init_resource::<EventNoticeLedger>()
            .add_observer(activate_event_filter)
            .add_observer(activate_event_row)
            .add_systems(
                Update,
                (
                    fold_event_notices,
                    spawn_event_log_panel,
                    sync_event_log_visibility,
                    sync_event_log_rows,
                )
                    .chain()
                    .run_if(in_simulation_or_editor),
            );
    }
}

fn spawn_event_log_panel(
    mut commands: Commands,
    parents: Query<Entity, With<ContextTrayBodyRoot>>,
    panels: Query<(), With<EventLogPanel>>,
    palette: Option<Res<UiPalette>>,
    mono: Option<Res<CmdUiMonoFont>>,
) {
    let (Some(parent), Some(palette), Some(mono)) = (parents.iter().next(), palette, mono) else {
        return;
    };
    if !panels.is_empty() {
        return;
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    commands
        .spawn((
            EventLogPanel,
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    column_gap: Val::Px(GAP),
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|bar| {
                    for (filter, name) in FILTERS {
                        spawn_button(
                            bar,
                            &kit,
                            name,
                            UiButton::new(UiButtonVariant::Tab),
                            EventFilterChip(filter),
                        );
                    }
                });
            panel
                .spawn(scroll_column_bundle(Node {
                    width: Val::Percent(100.0),
                    row_gap: Val::Px(GAP),
                    flex_grow: 1.0,
                    min_height: Val::Px(0.0),
                    ..default()
                }))
                .with_children(|list| {
                    for slot in 0..ROW_SLOTS {
                        spawn_list_button(
                            list,
                            &kit,
                            "",
                            UiButton::new(UiButtonVariant::Normal).disabled(true),
                            EventLogRow { slot, key: String::new(), tile: None },
                        )
                        .insert(Node {
                            width: Val::Percent(100.0),
                            min_height: Val::Px(ROW_H),
                            flex_shrink: 0.0,
                            padding: UiRect::axes(Val::Px(SECTION_GAP), Val::Px(GAP)),
                            border: UiRect::all(Val::Px(FRAME_BORDER_PX)),
                            justify_content: JustifyContent::FlexStart,
                            display: Display::None,
                            ..default()
                        });
                    }
                    list.spawn((
                        EventLogNote,
                        Text::new(""),
                        kit.text_font(FONT_SMALL),
                        TextColor(palette.bevy_text_muted()),
                    ));
                });
        });
}

/// The Events tab replaces the tray's text body with this panel.
fn sync_event_log_visibility(
    tray: Res<ContextTrayState>,
    panels: Query<Entity, With<EventLogPanel>>,
    body_lines: Query<&ChildOf, With<ContextTrayBodyLine>>,
    mut nodes: Query<&mut Node>,
) {
    let events = tray.active_tab == ContextTrayTab::Events;
    let panel = panels.iter().map(|entity| (entity, events));
    let copy = body_lines.iter().map(|line| (line.parent(), !events));
    for (entity, shown) in panel.chain(copy) {
        let display = if shown { Display::Flex } else { Display::None };
        if let Ok(mut node) = nodes.get_mut(entity) {
            if node.display != display {
                node.display = display;
            }
        }
    }
}

fn sync_event_log_rows(
    tray: Res<ContextTrayState>,
    ledger: Res<EventNoticeLedger>,
    filter: Res<EventLogFilter>,
    mut rows: Query<(Entity, &mut EventLogRow, &mut UiButton, &mut Node, &Children), Without<EventFilterChip>>,
    mut chips: Query<(&EventFilterChip, &mut UiButton), Without<EventLogRow>>,
    mut texts: ParamSet<(Query<&mut Text>, Query<&mut Text, With<EventLogNote>>)>,
    mut focus: Option<ResMut<InputFocus>>,
) {
    if tray.active_tab != ContextTrayTab::Events {
        return;
    }
    let spawned = rows.iter_mut().any(|(_, row, ..)| row.is_added());
    if !(spawned || ledger.is_changed() || tray.is_changed() || filter.is_changed()) {
        return;
    }
    let groups = ledger.newest_first();
    for (chip, mut button) in &mut chips {
        let empty = chip.0.is_some() && !groups.iter().any(|g| Some(g.category) == chip.0);
        let selected = chip.0 == filter.0;
        let mut next = *button;
        if next.set(selected, empty && !selected) {
            *button = next;
        }
    }
    let shown: Vec<_> = groups
        .iter()
        .copied()
        .filter(|g| filter.0.is_none_or(|category| g.category == category))
        .collect();
    let focused = focus.as_deref().and_then(InputFocus::get);
    let focused_key = focused
        .and_then(|entity| rows.get(entity).ok())
        .map(|(_, row, ..)| row.key.clone());
    let mut refocus = None;
    for (entity, mut row, mut button, mut node, children) in &mut rows {
        let group = shown.get(row.slot);
        let display = if group.is_some() { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        row.key = group.map_or_else(String::new, |g| g.key.clone());
        row.tile = group.and_then(|g| player_event_target_tile(&g.target_ref));
        let mut next = *button;
        if next.set(false, row.tile.is_none()) {
            *button = next;
        }
        let Some(group) = group else {
            continue;
        };
        if focused_key.as_ref() == Some(&group.key) {
            refocus = Some(entity);
        }
        let line = notice_text(group);
        let mut labels = texts.p0();
        for child in children.iter() {
            if let Ok(mut text) = labels.get_mut(child) {
                set_text_if_changed(&mut text, &line);
            }
        }
    }
    // Keyboard focus stays on the notice when newer ones push it down the list.
    if let (Some(focus), Some(entity)) = (focus.as_mut(), refocus) {
        if focused != Some(entity) {
            focus.set(entity, FocusCause::Navigated);
        }
    }
    let note = if shown.is_empty() {
        "No events yet · sim effects will appear here".to_owned()
    } else if shown.len() > ROW_SLOTS {
        format!("{} older notices not shown · filter by category", shown.len() - ROW_SLOTS)
    } else {
        String::new()
    };
    let mut notes = texts.p1();
    for mut text in &mut notes {
        set_text_if_changed(&mut text, &note);
    }
}

fn events_tab_open(tray: &ContextTrayState) -> bool {
    tray.active_tab == ContextTrayTab::Events && tray.panel_state != HudPanelState::Collapsed
}

fn activate_event_filter(
    event: On<Activate>,
    chips: Query<(&EventFilterChip, &UiButton)>,
    state: Res<State<BaseState>>,
    tray: Res<ContextTrayState>,
    mut filter: ResMut<EventLogFilter>,
    mut focus: Option<ResMut<InputFocus>>,
) {
    let Ok((chip, button)) = chips.get(event.entity) else {
        return;
    };
    if button.disabled || !in_simulation_or_editor(state) || !events_tab_open(&tray) {
        return;
    }
    filter.0 = chip.0;
    if let Some(focus) = focus.as_mut() {
        focus.set(event.entity, FocusCause::Navigated);
    }
}

fn activate_event_row(
    event: On<Activate>,
    rows: Query<(&EventLogRow, &UiButton)>,
    state: Res<State<BaseState>>,
    tray: Res<ContextTrayState>,
    mut focus: Option<ResMut<InputFocus>>,
    mut map: ResMut<OpsStripIntelFocusRequest>,
    mut minimap: ResMut<MinimapShellState>,
) {
    let Ok((row, button)) = rows.get(event.entity) else {
        return;
    };
    let Some(tile) = row.tile else {
        return;
    };
    if button.disabled || !in_simulation_or_editor(state) || !events_tab_open(&tray) {
        return;
    }
    map.pending_world = Some(tile);
    minimap.pending_camera_focus_world = Some(tile);
    if let Some(focus) = focus.as_mut() {
        focus.set(event.entity, FocusCause::Navigated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tick: u64, category: PlayerEventCategory, target: &str, label: &str) -> PlayerEventRow {
        PlayerEventRow {
            tick,
            category,
            severity: PlayerEventSeverity::Warn,
            target_ref: target.into(),
            label: label.into(),
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        }
    }

    fn log_of(rows: impl IntoIterator<Item = PlayerEventRow>) -> PlayerEventLog {
        let mut log = PlayerEventLog::default();
        log.rows.extend(rows);
        log
    }

    #[test]
    fn repeated_notices_keep_first_cause_count_and_latest_state() {
        let mut first = row(10, PlayerEventCategory::Fire, "ch(1, 2)", "Fire ignition · 12 cells");
        first.parent_id = Some(7);
        let mut last = row(90, PlayerEventCategory::Fire, "ch(1, 2)", "Fire ignition · 3 cells");
        last.severity = PlayerEventSeverity::Crit;
        let elsewhere = row(50, PlayerEventCategory::Fire, "ch(4, 4)", "Fire ignition · 3 cells");
        let groups = group_player_event_notices(&log_of([first, elsewhere, last]));
        assert_eq!(groups.len(), 2);
        let g = &groups[0];
        assert_eq!((g.count, g.first_tick, g.latest_tick), (2, 10, 90));
        assert_eq!(g.first_label, "Fire ignition · 12 cells");
        assert_eq!(g.first_parent_id, Some(7));
        assert_eq!(g.latest_severity, PlayerEventSeverity::Crit);
        assert_eq!(g.recovery_tick, None);
        assert!(notice_text(g).contains("recovery not recorded"));
    }

    #[test]
    fn first_cause_and_count_outlast_the_log_cap() {
        let flood = |tick: u64| {
            row(tick, PlayerEventCategory::Weather, &format!("flood_trucks_{tick}"), "Flood took 1 truck")
        };
        let mut log = PlayerEventLog::default();
        let mut ledger = EventNoticeLedger::default();
        let total = PLAYER_EVENT_LOG_CAP as u64 + 40;
        for tick in 1..=total {
            crate::sim::effects::push_player_event_row(&mut log, flood(tick));
            ledger.ingest(&log);
        }
        let groups = ledger.newest_first();
        assert_eq!(groups.len(), 1);
        let g = groups[0];
        assert_eq!((g.count as u64, g.first_tick, g.latest_tick), (total, 1, total));
    }

    #[test]
    fn a_spreading_fire_is_one_notice_per_chunk() {
        let fire = |tick, target| row(tick, PlayerEventCategory::Fire, target, "Fire ignition · 2 cells");
        let groups = group_player_event_notices(&log_of([
            fire(1, "cell(1, 0, #33)"),
            fire(2, "cell(1, 0, #34)"),
            fire(3, "cell(2, 0, #1)"),
        ]));
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[1].count, groups[1].target_ref.as_str()), (2, "cell(1, 0, #34)"));
    }

    #[test]
    fn rally_records_recovery_for_the_same_unit_only() {
        let c = PlayerEventCategory::Combat;
        let groups = group_player_event_notices(&log_of([
            row(1, c, "tile(2,2)", "Infantry broke · entity(5v1)"),
            row(2, c, "tile(2,2)", "Infantry broke · entity(6v1)"),
            row(9, c, "tile(3,2)", "Infantry rallied · entity(5v1)"),
        ]));
        assert_eq!(groups.len(), 2);
        assert_eq!((groups[0].count, groups[0].recovery_tick), (2, Some(9)));
        assert_eq!(groups[0].first_label, "Infantry broke · entity(5v1)");
        assert_eq!(groups[1].recovery_tick, None);
    }

    #[test]
    fn only_recorded_positions_are_located() {
        assert_eq!(player_event_target_tile("tile(3,4)"), Some(Vec2::new(3.5, 4.5)));
        assert_eq!(player_event_target_tile("ch(1, 0)"), Some(Vec2::new(48.0, 16.0)));
        assert_eq!(player_event_target_tile("cell(1, 0, #33)"), Some(Vec2::new(33.5, 1.5)));
        assert_eq!(player_event_target_tile("air(160,32)"), Some(Vec2::new(10.0, 2.0)));
        for unlocated in ["air(0,0)", "cell(?)", "dam(5v1)", "entity(5v1)"] {
            assert_eq!(player_event_target_tile(unlocated), None, "{unlocated}");
        }
    }

    fn panel_app(log: PlayerEventLog) -> App {
        let mut app = App::new();
        app.insert_resource(State::new(BaseState::Simulation))
            .insert_resource(ContextTrayState {
                active_tab: ContextTrayTab::Events,
                panel_state: HudPanelState::Expanded,
            })
            .insert_resource(log)
            .insert_resource(UiPalette::default())
            .insert_resource(CmdUiMonoFont(Handle::default()))
            .init_resource::<OpsStripIntelFocusRequest>()
            .init_resource::<MinimapShellState>()
            .add_plugins(EventLogPanelPlugin);
        app.world_mut().spawn((ContextTrayBodyRoot, Node::default()));
        app.update();
        app
    }

    fn row_entity(app: &mut App, slot: usize) -> Entity {
        let mut rows = app.world_mut().query::<(Entity, &EventLogRow)>();
        rows.iter(app.world()).find(|(_, r)| r.slot == slot).map(|(e, _)| e).unwrap()
    }

    fn chip_entity(app: &mut App, filter: Option<PlayerEventCategory>) -> Entity {
        let mut chips = app.world_mut().query::<(Entity, &EventFilterChip)>();
        chips.iter(app.world()).find(|(_, c)| c.0 == filter).map(|(e, _)| e).unwrap()
    }

    #[test]
    fn located_row_requests_pan_and_unlocated_row_is_disabled() {
        let mut app = panel_app(log_of([
            row(1, PlayerEventCategory::Combat, "tile(3,4)", "Infantry broke · entity(5v1)"),
            row(2, PlayerEventCategory::Grid, "entity(9v1)", "Nuclear · manual SCRAM initiated"),
        ]));
        let unlocated = row_entity(&mut app, 0);
        assert!(app.world().get::<UiButton>(unlocated).unwrap().disabled);
        app.world_mut().trigger(Activate { entity: unlocated });
        assert_eq!(app.world().resource::<OpsStripIntelFocusRequest>().pending_world, None);
        assert_eq!(app.world().resource::<MinimapShellState>().pending_camera_focus_world, None);

        let located = row_entity(&mut app, 1);
        assert!(!app.world().get::<UiButton>(located).unwrap().disabled);
        app.world_mut().trigger(Activate { entity: located });
        let tile = Some(Vec2::new(3.5, 4.5));
        assert_eq!(app.world().resource::<OpsStripIntelFocusRequest>().pending_world, tile);
        assert_eq!(app.world().resource::<MinimapShellState>().pending_camera_focus_world, tile);
    }

    #[test]
    fn category_chip_filters_rows_and_empty_categories_are_disabled() {
        let mut app = panel_app(log_of([
            row(1, PlayerEventCategory::Combat, "tile(3,4)", "Infantry broke · entity(5v1)"),
            row(2, PlayerEventCategory::Grid, "entity(9v1)", "Nuclear · manual SCRAM initiated"),
        ]));
        let fire = chip_entity(&mut app, Some(PlayerEventCategory::Fire));
        assert!(app.world().get::<UiButton>(fire).unwrap().disabled);
        let combat = chip_entity(&mut app, Some(PlayerEventCategory::Combat));
        app.world_mut().trigger(Activate { entity: combat });
        app.update();
        let first = row_entity(&mut app, 0);
        let second = row_entity(&mut app, 1);
        assert_eq!(app.world().get::<EventLogRow>(first).unwrap().tile, Some(Vec2::new(3.5, 4.5)));
        assert_eq!(app.world().get::<Node>(second).unwrap().display, Display::None);
    }
}
