//! Auto-build policy + proposal ghost hook (PROC-OG-3-001).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::construction::PendingConstructionQueue;

use super::actors::BuildingUsage;
use super::district::DistrictBook;
use super::execute::{
    approve_growth_proposal_into_pending, enqueue_approved_growth_proposal,
};
use super::growth::{GrowthProposal, GrowthProposalQueue};
use super::growth_site::{growth_days, GrowthPace};
use super::ids::DistrictId;
use crate::systems::sim_control::SimDayClock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoBuildPolicy {
    /// Player must approve each proposal (Build tray).
    #[default]
    Manual,
    /// Auto-approve commercial / office only.
    AutoCommercial,
    /// Auto-approve every usage class.
    AutoAll,
}

impl AutoBuildPolicy {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::AutoCommercial => "Auto commercial",
            Self::AutoAll => "Auto all",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Manual => Self::AutoCommercial,
            Self::AutoCommercial => Self::AutoAll,
            Self::AutoAll => Self::Manual,
        }
    }
}

#[derive(Resource, Debug, Default, Clone)]
pub struct AutoBuildPolicyBook {
    pub by_district: HashMap<DistrictId, AutoBuildPolicy>,
}

#[derive(Resource, Debug, Default, Clone)]
pub struct GrowthProposalGhostState {
    pub active: Vec<GrowthProposal>,
}

/// Missing district rows default to AutoAll so seeded towns keep growing until the player
/// switches a district to Manual in the Build tray.
pub fn ensure_auto_build_policy_defaults_system(
    districts: Res<DistrictBook>,
    mut book: ResMut<AutoBuildPolicyBook>,
) {
    for id in districts.districts.keys() {
        book.by_district
            .entry(id.clone())
            .or_insert(AutoBuildPolicy::AutoAll);
    }
}

#[must_use]
pub fn policy_allows(policy: AutoBuildPolicy, usage: BuildingUsage) -> bool {
    match policy {
        AutoBuildPolicy::Manual => false,
        AutoBuildPolicy::AutoAll => true,
        AutoBuildPolicy::AutoCommercial => matches!(
            usage,
            BuildingUsage::Commercial | BuildingUsage::Office
        ),
    }
}

/// Release at most one waiting proposal per district when its [`GrowthPace`] is due. Block lots go
/// first because they know their street, then the highest priority. The rest stay visible.
pub fn apply_auto_build_policy_system(
    policy_book: Res<AutoBuildPolicyBook>,
    clock: Option<Res<SimDayClock>>,
    mut pace: ResMut<GrowthPace>,
    mut queue: ResMut<GrowthProposalQueue>,
    mut pending: Option<ResMut<PendingConstructionQueue>>,
) {
    let Some(pending) = pending.as_mut() else {
        return;
    };
    let now = clock.as_deref().map_or(0.0, growth_days);
    let mut best: HashMap<DistrictId, usize> = HashMap::new();
    for (i, proposal) in queue.proposals.iter().enumerate() {
        let policy = policy_book
            .by_district
            .get(&proposal.district_id)
            .copied()
            .unwrap_or(AutoBuildPolicy::AutoAll);
        if !policy_allows(policy, proposal.usage) || !pace.due(&proposal.district_id, now) {
            continue;
        }
        let better = best.get(&proposal.district_id).is_none_or(|&held| {
            let held = &queue.proposals[held];
            proposal
                .block_id
                .is_some()
                .cmp(&held.block_id.is_some())
                .then(proposal.priority.total_cmp(&held.priority))
                .is_gt()
        });
        if better {
            best.insert(proposal.district_id.clone(), i);
        }
    }
    let mut released: Vec<usize> = best.into_values().collect();
    released.sort_unstable();
    for i in released.into_iter().rev() {
        let proposal = queue.proposals.remove(i);
        pace.mark_started(&proposal.district_id, now);
        let _ = enqueue_approved_growth_proposal(proposal, pending);
    }
}

/// Approve the highest-priority waiting proposal (Manual path / Build tray).
pub fn approve_top_waiting_growth_proposal(
    queue: &mut GrowthProposalQueue,
    pending: &mut PendingConstructionQueue,
) -> bool {
    let Some(idx) = queue
        .proposals
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            a.priority
                .partial_cmp(&b.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.seed.cmp(&a.seed))
        })
        .map(|(i, _)| i)
    else {
        return false;
    };
    approve_growth_proposal_into_pending(queue, idx, pending)
}

/// Drop the highest-priority waiting proposal without enqueueing construction.
pub fn reject_top_waiting_growth_proposal(queue: &mut GrowthProposalQueue) -> bool {
    let Some(idx) = queue
        .proposals
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            a.priority
                .partial_cmp(&b.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.seed.cmp(&a.seed))
        })
        .map(|(i, _)| i)
    else {
        return false;
    };
    queue.proposals.remove(idx);
    true
}

/// Cycle policy for one district (Build tray). Returns the new value.
pub fn cycle_district_auto_build_policy(
    book: &mut AutoBuildPolicyBook,
    district: &DistrictId,
) -> AutoBuildPolicy {
    let next = book
        .by_district
        .get(district)
        .copied()
        .unwrap_or(AutoBuildPolicy::AutoAll)
        .next();
    book.by_district.insert(district.clone(), next);
    next
}

pub fn sync_growth_proposal_ghosts_system(
    queue: Res<GrowthProposalQueue>,
    mut ghosts: ResMut<GrowthProposalGhostState>,
) {
    ghosts.active = queue.proposals.clone();
}

pub fn push_proposal_ghosts_to_visual_requests(
    ghosts: Res<GrowthProposalGhostState>,
    mut requests: Option<ResMut<crate::construction::ConstructionVisualRequests>>,
) {
    let Some(requests) = requests.as_mut() else {
        return;
    };
    for proposal in &ghosts.active {
        requests.footprint_tiles.push(crate::construction::FootprintTileRequest {
            tile: proposal.anchor_tile,
            color_kind: crate::construction::FootprintTileColorKind::Risky,
            weight: 0.45,
            fill_override: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::settlement::actors::{BuildingUsage, GrowthActorLayer};
    use crate::strategic::settlement::ids::ArchetypeId;

    fn proposal(usage: BuildingUsage, district: &str) -> GrowthProposal {
        GrowthProposal {
            district_id: DistrictId(district.into()),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId("shop".into()),
            usage,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(1, 1),
            priority: 0.5,
            seed: 1,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        }
    }

    #[test]
    fn manual_policy_leaves_proposals_waiting() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let district = DistrictId("d".into());
        let mut book = AutoBuildPolicyBook::default();
        book.by_district
            .insert(district.clone(), AutoBuildPolicy::Manual);
        let mut queue = GrowthProposalQueue::default();
        queue.enqueue(proposal(BuildingUsage::Commercial, "d"));
        app.insert_resource(book);
        app.insert_resource(queue);
        app.init_resource::<PendingConstructionQueue>();
        app.init_resource::<GrowthPace>();
        app.add_systems(Update, apply_auto_build_policy_system);
        app.update();
        assert_eq!(
            app.world().resource::<GrowthProposalQueue>().proposals.len(),
            1
        );
        assert!(app
            .world()
            .resource::<PendingConstructionQueue>()
            .entries
            .is_empty());
    }

    #[test]
    fn auto_all_drains_into_pending() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let district = DistrictId("d".into());
        let mut book = AutoBuildPolicyBook::default();
        book.by_district
            .insert(district, AutoBuildPolicy::AutoAll);
        let mut queue = GrowthProposalQueue::default();
        queue.enqueue(proposal(BuildingUsage::Residential, "d"));
        app.insert_resource(book);
        app.insert_resource(queue);
        app.init_resource::<PendingConstructionQueue>();
        app.init_resource::<GrowthPace>();
        app.add_systems(Update, apply_auto_build_policy_system);
        app.update();
        assert!(app
            .world()
            .resource::<GrowthProposalQueue>()
            .proposals
            .is_empty());
        assert_eq!(
            app.world()
                .resource::<PendingConstructionQueue>()
                .entries
                .len(),
            1
        );
    }

    #[test]
    fn auto_commercial_skips_residential() {
        assert!(!policy_allows(
            AutoBuildPolicy::AutoCommercial,
            BuildingUsage::Residential
        ));
        assert!(policy_allows(
            AutoBuildPolicy::AutoCommercial,
            BuildingUsage::Commercial
        ));
    }

    #[test]
    fn a_district_releases_its_best_proposal_then_waits() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let mut queue = GrowthProposalQueue::default();
        let mut row = |district: &str, archetype: &str, priority: f32, lot: bool| {
            let mut p = proposal(BuildingUsage::Commercial, district);
            p.archetype_id = ArchetypeId(archetype.into());
            p.priority = priority;
            p.block_id = lot.then(|| crate::strategic::settlement::ids::BlockId("b".into()));
            queue.enqueue(p);
        };
        row("a", "low", 0.2, false);
        row("a", "high", 0.9, false);
        row("b", "need", 12.0, false);
        row("b", "lot", 0.5, true);
        app.insert_resource(queue);
        app.init_resource::<AutoBuildPolicyBook>();
        app.init_resource::<PendingConstructionQueue>();
        app.init_resource::<GrowthPace>();
        app.insert_resource(SimDayClock::at(0, 7_200));
        app.add_systems(Update, apply_auto_build_policy_system);
        let built = |app: &App| {
            let mut names: Vec<String> = app
                .world()
                .resource::<PendingConstructionQueue>()
                .entries
                .iter()
                .filter_map(|e| e.catalog_id.clone())
                .collect();
            names.sort();
            names
        };
        app.update();
        app.update();
        assert_eq!(built(&app), vec!["high", "lot"], "one each, lots before needs");
        app.insert_resource(SimDayClock::at(3_600 * 1_000_000, 7_200));
        app.update();
        assert_eq!(built(&app), vec!["high", "lot", "low", "need"]);
    }
}
