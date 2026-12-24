//! Refused site commits: the funnel records why, and the player's own refusals reach the event log.

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use super::events::CommitConstructionSiteEvent;
use super::resources::SiteId;
use crate::sim::effects::{
    push_player_event_row, PlayerEventCategory, PlayerEventLog, PlayerEventRow, PlayerEventSeverity,
    PLAYER_EVENT_DEDUPE_TICKS,
};
use crate::strategic::build_order::BuildSiteTile;
use crate::systems::sim_control::SimTick;

/// Records kept for readers that run behind the funnel.
pub const SITE_REFUSAL_CAP: usize = 32;
/// The local player's faction slot; an owner without a slot also means the player.
const PLAYER_SLOT: u8 = 0;

/// Why the commit funnel turned a building down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SiteRefusalReason {
    AlreadyExists,
    /// Catalog mask and placed envelope disagree.
    FootprintMismatch(String),
    OnRuin,
    /// The building package's own access plan cannot be used.
    InvalidPackage(String),
    /// Terrain / road gates, as `SitePlacementValidation` error tokens.
    Placement(Vec<String>),
    /// A door approach is taken, or a road crosses it.
    Access(String),
    OnWater,
    Overlap,
    /// An occupation book the funnel needs is not there.
    RecordsMissing,
}

impl SiteRefusalReason {
    /// Plain sentence leading with what to change (the ops strip shows only its start).
    #[must_use]
    pub fn player_sentence(&self) -> String {
        let text = match self {
            Self::AlreadyExists => "Not built: pick empty ground; this site is already there.",
            Self::FootprintMismatch(_) => {
                "Not built: turn or reselect the building; its shape does not fit this plot."
            }
            Self::OnRuin => "Not built: clear the ruin first (click it, press Clear).",
            Self::InvalidPackage(_) => {
                "Not built: pick another building; this one's door plan is broken."
            }
            Self::Placement(errors) if errors.iter().any(|e| e == "terrain_slope") => {
                "Not built: choose flatter ground; the slope here is too steep."
            }
            Self::Placement(errors) if errors.iter().any(|e| e == "network_access") => {
                "Not built: move next to a road, or extend one to this spot."
            }
            Self::Placement(errors) => {
                return format!("Not built: move it ({}).", errors.join(", ").replace('_', " "));
            }
            Self::Access(_) => "Not built: move or turn it; a door approach is blocked.",
            Self::OnWater => "Not built: move it onto dry land; it covers water.",
            Self::Overlap => "Not built: pick free ground; something already stands here.",
            Self::RecordsMissing => "Not built: try again; site records are not ready.",
        };
        text.to_owned()
    }
}

/// One refused commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteCommitRefusal {
    /// `SiteId::UNASSIGNED` for a new building.
    pub site_id: SiteId,
    pub catalog_id: Option<String>,
    pub origin: BuildSiteTile,
    pub owner_slot: u8,
    pub reason: SiteRefusalReason,
}

/// A commit turned down before it reached the funnel. The funnel drains these and records them,
/// so [`SiteCommitRefusals`] keeps one writer.
#[derive(Message, Clone, Debug)]
pub struct EarlySiteRefusal {
    pub commit: CommitConstructionSiteEvent,
    pub reason: SiteRefusalReason,
}

/// Recent refusals, written only by the commit funnel. Readers keep their own cursor.
#[derive(Resource, Debug, Default)]
pub struct SiteCommitRefusals {
    recent: VecDeque<SiteCommitRefusal>,
    total: u64,
}

impl SiteCommitRefusals {
    pub(super) fn push(&mut self, refusal: SiteCommitRefusal) {
        self.recent.push_back(refusal);
        while self.recent.len() > SITE_REFUSAL_CAP {
            self.recent.pop_front();
        }
        self.total += 1;
    }

    /// Records published after the first `seen`, oldest first (those past the cap are gone).
    pub fn since(&self, seen: u64) -> impl Iterator<Item = &SiteCommitRefusal> {
        let new = self.total.saturating_sub(seen).min(self.recent.len() as u64) as usize;
        self.recent.iter().skip(self.recent.len() - new)
    }

    /// Count of all refusals ever published.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total
    }
}

/// Puts the player's own refusals on the event line (ops strip alert and Events tab).
pub fn report_site_refusals_system(
    refusals: Option<Res<SiteCommitRefusals>>,
    tick: Option<Res<SimTick>>,
    log: Option<ResMut<PlayerEventLog>>,
    mut seen: Local<u64>,
    // Tick each tile and sentence was last told, so a re-asked spot does not flood the log.
    mut told: Local<HashMap<(u32, u32, String), u64>>,
) {
    let (Some(refusals), Some(mut log)) = (refusals, log) else {
        return;
    };
    let now = tick.as_ref().map_or(0, |t| t.0);
    // `abs_diff`: a loaded save can move the tick backwards.
    told.retain(|_, at| now.abs_diff(*at) < PLAYER_EVENT_DEDUPE_TICKS);
    for refusal in refusals.since(*seen).filter(|r| r.owner_slot == PLAYER_SLOT) {
        let label = refusal.reason.player_sentence();
        let key = (refusal.origin.x, refusal.origin.z, label.clone());
        if told.contains_key(&key) {
            continue;
        }
        told.insert(key, now);
        push_player_event_row(
            &mut log,
            PlayerEventRow {
                tick: now,
                category: PlayerEventCategory::Build,
                severity: PlayerEventSeverity::Warn,
                target_ref: format!("tile({},{})", refusal.origin.x, refusal.origin.z),
                label,
                effect_id: 0,
                parent_id: None,
                dispatch_ok: true,
            },
        );
    }
    *seen = refusals.total();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::FactionSlot;
    use crate::strategic::{
        commit_construction_site_system, FootprintTiles, LayerType, SiteArchetype,
        SiteConstructionBook, SiteIdIssuer,
    };

    fn funnel() -> App {
        let mut app = App::new();
        app.init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<SiteCommitRefusals>()
            .init_resource::<PlayerEventLog>()
            .add_message::<CommitConstructionSiteEvent>()
            .add_message::<EarlySiteRefusal>()
            .add_systems(
                Update,
                (commit_construction_site_system, report_site_refusals_system).chain(),
            );
        app
    }

    fn commit(app: &mut App, slot: u8, site_id: SiteId) {
        let owner = app.world_mut().spawn(FactionSlot(slot)).id();
        app.world_mut().write_message(CommitConstructionSiteEvent {
            site_id,
            owner,
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 4, z: 7 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
            start_built: true,
            package_revision: 0,
            recall_from: None,
            recall_reason: None,
            equipment_state: None,
        });
        app.update();
    }

    #[test]
    fn an_early_refusal_is_told_once_and_a_repeat_is_quiet() {
        let mut app = funnel();
        let owner = app.world_mut().spawn(FactionSlot(0)).id();
        let early = EarlySiteRefusal {
            commit: CommitConstructionSiteEvent {
                site_id: SiteId::UNASSIGNED,
                owner,
                archetype: SiteArchetype::Factory,
                origin: BuildSiteTile { x: 4, z: 7 },
                footprint: FootprintTiles { width: 1, depth: 1 },
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
                start_built: false,
                package_revision: 0,
                recall_from: None,
                recall_reason: None,
                equipment_state: None,
            },
            reason: SiteRefusalReason::OnWater,
        };
        app.world_mut().write_message(early.clone());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<SiteCommitRefusals>().total(), 1);
        assert_eq!(app.world().resource::<PlayerEventLog>().rows.len(), 1);
        app.world_mut().write_message(early);
        app.update();
        assert_eq!(app.world().resource::<SiteCommitRefusals>().total(), 2);
        assert_eq!(app.world().resource::<PlayerEventLog>().rows.len(), 1);
    }

    #[test]
    fn an_accepted_commit_publishes_nothing() {
        let mut app = funnel();
        commit(&mut app, 0, SiteId::UNASSIGNED);
        assert_eq!(app.world().resource::<SiteCommitRefusals>().total(), 0);
        assert!(app.world().resource::<PlayerEventLog>().rows.is_empty());
    }

    #[test]
    fn a_refused_commit_publishes_its_reason_once_and_tells_only_the_player() {
        for (slot, told) in [(0u8, 1usize), (2, 0)] {
            let mut app = funnel();
            commit(&mut app, slot, SiteId::UNASSIGNED);
            let taken = *app
                .world()
                .resource::<SiteConstructionBook>()
                .by_site
                .keys()
                .next()
                .expect("first commit accepted");
            commit(&mut app, slot, taken);
            app.update();
            let refusals = app.world().resource::<SiteCommitRefusals>();
            let records: Vec<_> = refusals.since(0).collect();
            assert_eq!(records.len(), 1, "{records:?}");
            assert_eq!(records[0].reason, SiteRefusalReason::AlreadyExists);
            assert_eq!((records[0].site_id, records[0].owner_slot), (taken, slot));
            assert_eq!(app.world().resource::<PlayerEventLog>().rows.len(), told);
        }
    }
}
