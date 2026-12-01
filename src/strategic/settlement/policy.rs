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
use super::ids::DistrictId;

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

/// Drain proposals that the district's auto-build policy accepts into the construction pending queue.
pub fn apply_auto_build_policy_system(
    policy_book: Res<AutoBuildPolicyBook>,
    mut queue: ResMut<GrowthProposalQueue>,
    mut pending: Option<ResMut<PendingConstructionQueue>>,
) {
    let Some(pending) = pending.as_mut() else {
        return;
    };
    let mut keep = Vec::with_capacity(queue.proposals.len());
    for proposal in queue.proposals.drain(..) {
        let policy = policy_book
            .by_district
            .get(&proposal.district_id)
            .copied()
            .unwrap_or(AutoBuildPolicy::AutoAll);
        if policy_allows(policy, proposal.usage) {
            let _ = enqueue_approved_growth_proposal(proposal, pending);
        } else {
            keep.push(proposal);
        }
    }
    queue.proposals = keep;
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
}
