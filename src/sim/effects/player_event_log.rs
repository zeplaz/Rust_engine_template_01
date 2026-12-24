//! Player-facing event log projection from sim-effect drain (DESIGN-EVENT-LOG-001 / P3).

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use super::event::{SimEffectEvent, SimEffectKind, SimEffectSource};
use crate::strategic::SiteFootprint;

pub const PLAYER_EVENT_LOG_CAP: usize = 512;
pub const PLAYER_EVENT_DEDUPE_TICKS: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerEventCategory {
    Fire,
    Grid,
    Weather,
    Build,
    Script,
    Combat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerEventSeverity {
    Info,
    Warn,
    Crit,
}

#[derive(Clone, Debug)]
pub struct PlayerEventRow {
    pub tick: u64,
    pub category: PlayerEventCategory,
    pub severity: PlayerEventSeverity,
    pub target_ref: String,
    pub label: String,
    pub effect_id: u64,
    pub parent_id: Option<u64>,
    pub dispatch_ok: bool,
}

#[derive(Resource, Debug, Default, Clone)]
pub struct PlayerEventLog {
    pub rows: VecDeque<PlayerEventRow>,
    pub unread_crit: u32,
    pub last_projected_effect_id: u64,
    /// Rows pushed out by the cap, so readers can tell which rows are new.
    pub dropped: u64,
    dedupe_last_tick: HashMap<(String, u8), u64>,
}

fn category_for_source(source: SimEffectSource) -> Option<PlayerEventCategory> {
    match source {
        SimEffectSource::Ecology => Some(PlayerEventCategory::Fire),
        SimEffectSource::Lightning => Some(PlayerEventCategory::Weather),
        SimEffectSource::GridOverload => Some(PlayerEventCategory::Grid),
        SimEffectSource::Construction => Some(PlayerEventCategory::Build),
        SimEffectSource::ScenarioScript => Some(PlayerEventCategory::Script),
        SimEffectSource::SimEffectTest => None,
    }
}

fn severity_for(event: &SimEffectEvent, ok: bool) -> PlayerEventSeverity {
    if !ok {
        return PlayerEventSeverity::Info;
    }
    match &event.kind {
        SimEffectKind::StructureHeat { .. } => PlayerEventSeverity::Crit,
        SimEffectKind::LightningStrike { spark, cell_indices, .. } => {
            if *spark >= 0.8 || cell_indices.len() >= 8 {
                PlayerEventSeverity::Crit
            } else {
                PlayerEventSeverity::Warn
            }
        }
        SimEffectKind::IgniteCells { cells } => {
            let heat_max = cells.iter().map(|(_, h)| *h).fold(0.0_f32, f32::max);
            if heat_max >= 0.7 {
                PlayerEventSeverity::Crit
            } else {
                PlayerEventSeverity::Warn
            }
        }
        SimEffectKind::HydroDirty(_) => PlayerEventSeverity::Info,
        SimEffectKind::LandscapeDisturbance { .. } => PlayerEventSeverity::Info,
    }
}

fn target_ref_for(event: &SimEffectEvent) -> String {
    match &event.kind {
        SimEffectKind::IgniteCells { cells } => cells
            .first()
            .map(|(k, _)| format!("cell({}, {}, #{})", k.chunk.x, k.chunk.y, k.cell_index))
            .unwrap_or_else(|| "cell(?)".into()),
        SimEffectKind::LightningStrike { chunk, .. } => {
            format!("ch({}, {})", chunk.x, chunk.y)
        }
        SimEffectKind::HydroDirty(ev) => format!("ch({}, {})", ev.key.x, ev.key.y),
        SimEffectKind::StructureHeat { chunk, .. } => format!("ch({}, {})", chunk.x, chunk.y),
        SimEffectKind::LandscapeDisturbance { chunk, .. } => format!("ch({}, {})", chunk.x, chunk.y),
    }
}

fn label_for(event: &SimEffectEvent) -> String {
    match &event.kind {
        SimEffectKind::IgniteCells { cells } => format!("Fire ignition · {} cells", cells.len()),
        SimEffectKind::LightningStrike { cell_indices, .. } => {
            format!("Lightning strike · {} cells", cell_indices.len())
        }
        SimEffectKind::HydroDirty(_) => format!("Hydrology update · {}", event.cause_id),
        SimEffectKind::StructureHeat { .. } => format!("Structure overload · {}", event.cause_id),
        SimEffectKind::LandscapeDisturbance { harvest, .. } => {
            if *harvest {
                format!("Vegetation harvest · {}", event.cause_id)
            } else {
                format!("Vegetation clear · {}", event.cause_id)
            }
        }
    }
}

#[must_use]
pub fn format_player_event_row_line(row: &PlayerEventRow) -> String {
    let cat = match row.category {
        PlayerEventCategory::Fire => "FIRE",
        PlayerEventCategory::Grid => "GRID",
        PlayerEventCategory::Weather => "WX",
        PlayerEventCategory::Build => "BUILD",
        PlayerEventCategory::Script => "SCRIPT",
        PlayerEventCategory::Combat => "COMBAT",
    };
    let sev = match row.severity {
        PlayerEventSeverity::Info => "INFO",
        PlayerEventSeverity::Warn => "WARN",
        PlayerEventSeverity::Crit => "CRIT",
    };
    format!(
        "T+{:05}  {sev} {cat}  {}  {}",
        row.tick, row.target_ref, row.label
    )
}

#[must_use]
pub fn format_ops_strip_event_crit_line(row: &PlayerEventRow) -> String {
    format!("ALERT  {} · {}", row.target_ref, row.label)
}

/// Context tray Events tab — newest-first, capped lines (DESIGN-EVENT-LOG-001).
pub const PLAYER_EVENT_TRAY_BODY_MAX_ROWS: usize = 8;

#[must_use]
pub fn format_player_event_tray_row_line(row: &PlayerEventRow) -> String {
    let cat = player_event_category_ops_tag(row.category);
    let parent = row
        .parent_id
        .map(|id| format!("  ←#{id}"))
        .unwrap_or_default();
    format!(
        "T{}  [{cat}]  {}  @ {}{parent}",
        row.tick, row.label, row.target_ref
    )
}

/// `target_ref` for a row about a building: `kind(x,z)` at the middle of its footprint (tiles),
/// so the row can move the view. `None` when there is no footprint to point at.
#[must_use]
pub fn player_event_site_ref(kind: &str, footprint: Option<&SiteFootprint>) -> Option<String> {
    let tiles = &footprint?.tiles;
    let n = i32::try_from(tiles.len()).ok().filter(|n| *n > 0)?;
    let mid = tiles.iter().fold(IVec2::ZERO, |sum, t| sum + *t) / n;
    Some(format!("{kind}({},{})", mid.x, mid.y))
}

fn short_label(label: &str, max_chars: usize) -> String {
    if label.chars().count() <= max_chars {
        return label.to_string();
    }
    label.chars().take(max_chars).collect()
}

fn player_event_category_ops_tag(category: PlayerEventCategory) -> &'static str {
    match category {
        PlayerEventCategory::Fire => "FIRE",
        PlayerEventCategory::Grid => "GRID",
        PlayerEventCategory::Weather => "WEATHER",
        PlayerEventCategory::Build => "BUILD",
        PlayerEventCategory::Script => "SCRIPT",
        PlayerEventCategory::Combat => "COMBAT",
    }
}

/// Ops strip ALERTS zone — tier badge + count (DES-SIM-HUD-OPS-002 / EVENT-LOG-UI-001).
#[must_use]
pub fn ops_strip_alert_tier_counts(log: &PlayerEventLog) -> (usize, usize) {
    let p0 = log.unread_crit as usize;
    let p1 = log
        .rows
        .iter()
        .filter(|r| r.severity == PlayerEventSeverity::Warn && r.dispatch_ok)
        .count();
    (p0, p1)
}

#[must_use]
pub fn format_ops_strip_alert_badge_v2(p0: usize, p1: usize) -> String {
    // UI-2: numeric badge only (severity colour lives on the chrome, not a glyph prefix).
    let n = if p0 > 0 { p0 } else { p1 };
    if n > 99 {
        "99+".to_string()
    } else {
        format!("{n}")
    }
}

#[must_use]
pub fn format_ops_strip_alerts_line(n_missions: usize, log: &PlayerEventLog) -> String {
    let (p0, p1) = ops_strip_alert_tier_counts(log);
    let n = p0 + p1;
    let badge = format_ops_strip_alert_badge_v2(p0, p1);
    if p0 > 0 {
        if let Some(row) = log
            .rows
            .iter()
            .rev()
            .find(|r| r.severity == PlayerEventSeverity::Crit && r.dispatch_ok)
        {
            return format!(
                "Alerts · {n} · {}",
                short_label(&row.label, 24)
            );
        }
    }
    if p1 > 0 && p0 == 0 {
        if let Some(row) = log
            .rows
            .iter()
            .rev()
            .find(|r| r.severity == PlayerEventSeverity::Warn && r.dispatch_ok)
        {
            return format!(
                "Alerts · {n} · {}",
                short_label(&row.label, 24)
            );
        }
    }
    let _ = (n_missions, badge);
    format!("Alerts · {n}")
}

/// The ops strip's alert line: the latest critical (else warning) alert's own words, or
/// "No alerts". The count is the badge beside it, not repeated here. A longer notice shows its
/// first sentence; [`ops_strip_alert_full_text`] is the hover text.
#[must_use]
pub fn format_ops_strip_alert_text(log: &PlayerEventLog) -> String {
    let full = ops_strip_alert_full_text(log);
    if full.chars().count() <= OPS_STRIP_ALERT_CHARS {
        return full;
    }
    let first = full.split_inclusive(". ").next().unwrap_or(&full).trim_end();
    if first.chars().count() <= OPS_STRIP_ALERT_CHARS {
        return first.to_owned();
    }
    format!("{}…", short_label(first, OPS_STRIP_ALERT_CHARS - 1).trim_end())
}

/// Characters the alert zone holds at 1280 px, the narrowest supported window.
const OPS_STRIP_ALERT_CHARS: usize = 56;

/// Every word of the alert the strip shows.
#[must_use]
pub fn ops_strip_alert_full_text(log: &PlayerEventLog) -> String {
    let latest = |sev: PlayerEventSeverity| log.rows.iter().rev().find(|r| r.severity == sev && r.dispatch_ok);
    let (p0, _) = ops_strip_alert_tier_counts(log);
    let row = if p0 > 0 { latest(PlayerEventSeverity::Crit) } else { None }.or_else(|| latest(PlayerEventSeverity::Warn));
    row.map_or_else(|| "No alerts".to_owned(), |r| r.label.clone())
}

pub fn clear_player_event_crit_unread(log: &mut PlayerEventLog) {
    log.unread_crit = 0;
}

/// Push a row from non-drain producers (e.g. nuclear SCRAM). Caps + unread_crit for Crit.
pub fn push_player_event_row(log: &mut PlayerEventLog, row: PlayerEventRow) {
    if row.severity == PlayerEventSeverity::Crit && row.dispatch_ok {
        log.unread_crit = log.unread_crit.saturating_add(1);
    }
    log.rows.push_back(row);
    while log.rows.len() > PLAYER_EVENT_LOG_CAP {
        log.dropped += u64::from(log.rows.pop_front().is_some());
    }
}

pub const DAM_REPAIRED_LABEL: &str = "Dam repaired";
pub const OFFSITE_RESTORED_LABEL: &str = "Nuclear · offsite power restored · plant still shut down";

/// Whether a row says its subject recovered (the notice list shows when).
#[must_use]
pub fn is_recovery_label(label: &str) -> bool {
    label.contains(" rallied · ") || label == DAM_REPAIRED_LABEL || label == OFFSITE_RESTORED_LABEL
}

/// Push the Info row for a recovery. `target_ref` must match the trouble's row so they group.
pub fn push_recovery_row(
    log: &mut PlayerEventLog,
    tick: u64,
    category: PlayerEventCategory,
    target_ref: String,
    label: &str,
) {
    push_player_event_row(
        log,
        PlayerEventRow {
            tick,
            category,
            severity: PlayerEventSeverity::Info,
            target_ref,
            label: label.to_owned(),
            effect_id: 0,
            parent_id: None,
            dispatch_ok: true,
        },
    );
}

pub fn project_player_event_log_from_drain(
    tick: u64,
    drained: &[(&SimEffectEvent, u64, bool)],
    log: &mut PlayerEventLog,
) {
    for (event, effect_id, ok) in drained {
        if *effect_id <= log.last_projected_effect_id {
            continue;
        }
        let Some(category) = category_for_source(event.source) else {
            continue;
        };
        let dedupe_key = (event.cause_id.clone(), event.kind.dedupe_tag());
        if let Some(last) = log.dedupe_last_tick.get(&dedupe_key) {
            if tick.saturating_sub(*last) < PLAYER_EVENT_DEDUPE_TICKS {
                continue;
            }
        }
        log.dedupe_last_tick.insert(dedupe_key, tick);

        let severity = severity_for(event, *ok);
        if severity == PlayerEventSeverity::Crit && *ok {
            log.unread_crit = log.unread_crit.saturating_add(1);
        }

        log.rows.push_back(PlayerEventRow {
            tick,
            category,
            severity,
            target_ref: target_ref_for(event),
            label: label_for(event),
            effect_id: *effect_id,
            parent_id: event.parent_effect_id,
            dispatch_ok: *ok,
        });
        while log.rows.len() > PLAYER_EVENT_LOG_CAP {
            log.dropped += u64::from(log.rows.pop_front().is_some());
        }
        log.last_projected_effect_id = log.last_projected_effect_id.max(*effect_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{apply_site_repairs_system, DamBody, DestructibleDamageStage, SiteRepairQueue};
    use crate::gui::hud::event_log_panel::group_player_event_notices;

    #[test]
    fn a_repaired_dam_records_recovery_on_its_own_notices() {
        let mut app = App::new();
        app.init_resource::<PlayerEventLog>()
            .init_resource::<SiteRepairQueue>()
            .add_systems(Update, apply_site_repairs_system);
        let footprint = SiteFootprint {
            tiles: vec![IVec2::new(8, 3), IVec2::new(10, 3)],
            layer: crate::strategic::LayerType::Surface,
        };
        let at = player_event_site_ref("dam", Some(&footprint)).unwrap();
        let body = DamBody {
            integrity_01: 0.4,
            damage_stage: DestructibleDamageStage::Compromised,
            ..Default::default()
        };
        let dam = app.world_mut().spawn((body, footprint)).id();
        push_recovery_row(
            &mut app.world_mut().resource_mut::<PlayerEventLog>(),
            1,
            PlayerEventCategory::Build,
            at,
            "Breached — 40% integrity",
        );
        app.world_mut().resource_mut::<SiteRepairQueue>().enqueue(dam);
        app.update();
        let groups = group_player_event_notices(app.world().resource::<PlayerEventLog>());
        assert_eq!(groups.len(), 1);
        assert_eq!((groups[0].count, groups[0].recovery_tick), (2, Some(0)));
        assert_eq!(groups[0].latest_label, DAM_REPAIRED_LABEL);
    }
}
