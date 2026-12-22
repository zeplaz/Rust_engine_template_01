//! Growth proposal → construction pending queue (PROC-OG-APPROVE-001).

use bevy::prelude::*;

use crate::construction::{
    parametric_placement_snapshot, BuildingDefinitionRegistry, BuildingFamily, FootprintMatrix, PendingBuildBlueprint,
    PendingConstructionQueue, PendingEntryKind,
};
use crate::strategic::{
    BuildSiteTile, CommittedPlacementSnapshot, FootprintTiles, LayerType, SiteArchetype,
};

use super::actors::{growth_actor_may_enqueue, BuildingUsage, GrowthActorLayer};
use super::growth::{GrowthProposal, GrowthProposalQueue};
use super::growth_site::{GrowthLand, GROWTH_LOT_LABEL};
use super::ids::ArchetypeId;

/// Resolve a growth token's catalog mask into the same committed placement snapshot the player
/// and AI build, so the settlement's commit carries the exact occupied cells (a courtyard stays
/// open) instead of the bounding-box broad phase. `None` when the catalog id or registry is absent.
#[must_use]
pub fn growth_catalog_snapshot(
    registry: Option<&BuildingDefinitionRegistry>,
    catalog_id: &str,
    origin: BuildSiteTile,
    rotation_quarter_turns: u8,
    mirror_x: bool,
) -> Option<CommittedPlacementSnapshot> {
    let def = registry.and_then(|reg| reg.get(catalog_id))?;
    Some(parametric_placement_snapshot(
        &def.footprint,
        def.family,
        origin,
        rotation_quarter_turns,
        mirror_x,
        None,
    ))
}

#[must_use]
pub fn site_archetype_for_growth_proposal(proposal: &GrowthProposal) -> SiteArchetype {
    match proposal.usage {
        BuildingUsage::Residential => SiteArchetype::CivilHousing,
        BuildingUsage::Industrial | BuildingUsage::Logistics => SiteArchetype::Factory,
        BuildingUsage::Office | BuildingUsage::Commercial => SiteArchetype::Factory,
        _ => SiteArchetype::Factory,
    }
}

#[must_use]
pub fn default_footprint_for_archetype(archetype: &ArchetypeId) -> FootprintTiles {
    if archetype.0.contains("warehouse") {
        FootprintTiles {
            width: 4,
            depth: 2,
        }
    } else {
        FootprintTiles {
            width: 1,
            depth: 1,
        }
    }
}

#[must_use]
pub fn pending_blueprint_from_growth_proposal(proposal: &GrowthProposal) -> PendingBuildBlueprint {
    let origin = BuildSiteTile {
        x: proposal.anchor_tile.x.max(0) as u32,
        z: proposal.anchor_tile.y.max(0) as u32,
    };
    PendingBuildBlueprint {
        kind: PendingEntryKind::BuildSite,
        label: if proposal.block_id.is_some() {
            format!("{GROWTH_LOT_LABEL}{}", proposal.archetype_id.0)
        } else {
            format!("growth:{}", proposal.archetype_id.0)
        },
        archetype: site_archetype_for_growth_proposal(proposal),
        origin,
        footprint: proposal
            .footprint
            .unwrap_or_else(|| default_footprint_for_archetype(&proposal.archetype_id)),
        layer: LayerType::Surface,
        rotation_quarter_turns: 0,
        mirror_x: false,
        approved: true,
        catalog_id: Some(proposal.archetype_id.0.clone()),
    }
}

pub fn enqueue_approved_growth_proposal(
    proposal: GrowthProposal,
    pending: &mut PendingConstructionQueue,
) -> bool {
    if !growth_actor_may_enqueue(proposal.actor_layer) {
        return false;
    }
    pending.push(pending_blueprint_from_growth_proposal(&proposal));
    true
}

pub fn approve_growth_proposal_into_pending(
    queue: &mut GrowthProposalQueue,
    index: usize,
    pending: &mut PendingConstructionQueue,
) -> bool {
    if index >= queue.proposals.len() {
        return false;
    }
    let proposal = queue.proposals.remove(index);
    enqueue_approved_growth_proposal(proposal, pending)
}

/// Highest-priority district proposal with no block id. Staged lots stay for rollout.
pub fn commit_top_district_growth(
    queue: &mut GrowthProposalQueue,
    pending: &mut PendingConstructionQueue,
) -> bool {
    let Some(idx) = queue
        .proposals
        .iter()
        .enumerate()
        .filter(|(_, proposal)| {
            proposal.block_id.is_none() && growth_actor_may_enqueue(proposal.actor_layer)
        })
        .max_by(|(_, a), (_, b)| {
            a.priority
                .partial_cmp(&b.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.seed.cmp(&a.seed))
                .then_with(|| a.archetype_id.0.cmp(&b.archetype_id.0))
        })
        .map(|(idx, _)| idx)
    else {
        return false;
    };
    approve_growth_proposal_into_pending(queue, idx, pending)
}

/// Approved growth blueprints enter the same commit message as player and AI placement, carrying
/// the resolved occupancy mask (never the bounding box) when the catalog row is available.
#[must_use]
pub fn growth_pending_commit_event(
    owner: Entity,
    entry: &PendingBuildBlueprint,
    registry: Option<&BuildingDefinitionRegistry>,
) -> Option<crate::strategic::CommitConstructionSiteEvent> {
    if !entry.approved || entry.kind != PendingEntryKind::BuildSite {
        return None;
    }
    if !entry.label.starts_with("growth:") {
        return None;
    }
    let placement = entry.catalog_id.as_deref().and_then(|catalog_id| {
        growth_catalog_snapshot(
            registry,
            catalog_id,
            entry.origin,
            entry.rotation_quarter_turns,
            entry.mirror_x,
        )
    });
    // Without a catalog row the whole footprint is solid, so the building still holds its land.
    let placement = placement.or_else(|| {
        Some(parametric_placement_snapshot(
            &FootprintMatrix::from_size(entry.footprint.width, entry.footprint.depth, true),
            BuildingFamily::default(),
            entry.origin,
            0,
            false,
            None,
        ))
    });
    Some(crate::strategic::CommitConstructionSiteEvent {
        site_id: crate::strategic::SiteId::UNASSIGNED,
        owner,
        archetype: entry.archetype,
        origin: entry.origin,
        footprint: entry.footprint,
        layer: entry.layer,
        catalog_id: entry.catalog_id.clone(),
        placement,
        start_built: false,
        package_revision: 0,
        recall_from: None,
        recall_reason: None,
        equipment_state: None,
    })
}

#[must_use]
pub fn archetype_for_zoning(zone: super::zoning::ZoningClass) -> &'static str {
    use super::zoning::ZoningClass;
    match zone {
        ZoningClass::Residential | ZoningClass::Rural => "house",
        ZoningClass::Industrial => "warehouse",
        ZoningClass::Commercial | ZoningClass::MixedUse => "corner_shop",
        ZoningClass::Civic => "civic_hall",
    }
}

#[must_use]
pub fn usage_for_zoning(zone: super::zoning::ZoningClass) -> BuildingUsage {
    use super::zoning::ZoningClass;
    match zone {
        ZoningClass::Residential | ZoningClass::Rural => BuildingUsage::Residential,
        ZoningClass::Industrial => BuildingUsage::Industrial,
        ZoningClass::Commercial | ZoningClass::MixedUse => BuildingUsage::Commercial,
        ZoningClass::Civic => BuildingUsage::Civic,
    }
}

pub fn growth_site_at_town_center(
    town: &super::town::TownRecord,
    district: &super::district::DistrictRecord,
) -> PendingBuildBlueprint {
        let proposal = GrowthProposal {
            district_id: district.id.clone(),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId(archetype_for_zoning(district.zoning_default).into()),
            usage: usage_for_zoning(district.zoning_default),
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: town.center_tile,
        priority: 1.0,
        seed: town.center_tile.x.max(0) as u64,
        reason_codes: Vec::new(),
        saturation_at_submit: 0.0,
    };
    pending_blueprint_from_growth_proposal(&proposal)
}

/// One growth site per town that has a district. Sorted by town id.
#[must_use]
pub fn growth_sites_for_towns(
    towns: &super::town::TownBook,
    districts: &super::district::DistrictBook,
) -> Vec<PendingBuildBlueprint> {
    let mut ids: Vec<_> = towns.towns.keys().cloned().collect();
    ids.sort_by(|a, b| a.0.cmp(&b.0));
    let mut sites = Vec::new();
    for id in ids {
        let Some(town) = towns.towns.get(&id) else {
            continue;
        };
        let Some(district) = districts
            .districts
            .values()
            .find(|district| district.town_id == town.id)
        else {
            continue;
        };
        sites.push(growth_site_at_town_center(town, district));
    }
    sites
}

/// Pushes one growth site per town the first time it is called. Later calls add nothing.
/// Rows already in `pending` stay, including player blueprints.
pub fn enqueue_town_growth_once(
    towns: &super::town::TownBook,
    districts: &super::district::DistrictBook,
    pending: &mut PendingConstructionQueue,
    placed: &mut bool,
) -> usize {
    if *placed {
        return 0;
    }
    let sites = growth_sites_for_towns(towns, districts);
    let mut added = 0usize;
    for site in sites {
        let taken = pending.entries.iter().any(|entry| {
            entry.origin.x == site.origin.x && entry.origin.z == site.origin.z
        });
        if taken {
            continue;
        }
        pending.push(site);
        added += 1;
    }
    *placed = true;
    added
}

/// A second building sits two tiles east of the center. An origin already queued is skipped.
pub fn enqueue_second_town_growth(
    towns: &super::town::TownBook,
    districts: &super::district::DistrictBook,
    pending: &mut PendingConstructionQueue,
) -> usize {
    let mut ids: Vec<_> = towns.towns.keys().cloned().collect();
    ids.sort_by(|a, b| a.0.cmp(&b.0));
    let mut added = 0usize;
    for id in ids {
        let Some(town) = towns.towns.get(&id) else {
            continue;
        };
        let Some(district) = districts
            .districts
            .values()
            .find(|district| district.town_id == town.id)
        else {
            continue;
        };
        let mut site = growth_site_at_town_center(town, district);
        let ox = town.center_tile.x.saturating_add(2).max(0) as u32;
        let oz = town.center_tile.y.max(0) as u32;
        site.origin.x = ox;
        site.origin.z = oz;
        let taken = pending.entries.iter().any(|entry| {
            entry.origin.x == site.origin.x && entry.origin.z == site.origin.z
        });
        if taken {
            continue;
        }
        pending.push(site);
        added += 1;
    }
    added
}

#[derive(Resource, Default)]
pub struct TownGrowthEnqueueGate {
    pub placed: bool,
}

#[derive(Resource, Default)]
pub struct TownSecondGrowthGate {
    pub placed: bool,
}

#[derive(Resource, Default)]
pub struct TownRoadSkeletonGate {
    pub placed: bool,
}

/// PCG-07: after initial town growth, enqueue MST/subdivided road skeleton via construction funnel.
pub fn enqueue_settlement_roads_once_system(
    towns: Option<Res<super::town::TownBook>>,
    districts: Option<Res<super::district::DistrictBook>>,
    queue: Option<ResMut<crate::construction::ConstructionPlanQueue>>,
    gate: Option<ResMut<TownRoadSkeletonGate>>,
) {
    let (Some(towns), Some(districts), Some(mut queue), Some(mut gate)) =
        (towns, districts, queue, gate)
    else {
        return;
    };
    if gate.placed || towns.towns.is_empty() {
        return;
    }
    let seed = towns.towns.len() as u64 ^ 0x5054_4737;
    let segs = super::road_skeleton::settlement_road_skeleton(
        &towns,
        &districts,
        seed,
        2,
        4,
    );
    let n = super::road_skeleton::enqueue_settlement_road_skeleton(&mut queue, &segs);
    if n > 0 {
        gate.placed = true;
    }
}

pub fn enqueue_generated_town_growth_once_system(
    towns: Option<Res<super::town::TownBook>>,
    districts: Option<Res<super::district::DistrictBook>>,
    pending: Option<ResMut<PendingConstructionQueue>>,
    gate: Option<ResMut<TownGrowthEnqueueGate>>,
) {
    let (Some(towns), Some(districts), Some(mut pending), Some(mut gate)) =
        (towns, districts, pending, gate)
    else {
        return;
    };
    enqueue_town_growth_once(&towns, &districts, &mut pending, &mut gate.placed);
}

pub fn enqueue_second_town_growth_system(
    towns: Option<Res<super::town::TownBook>>,
    districts: Option<Res<super::district::DistrictBook>>,
    pending: Option<ResMut<PendingConstructionQueue>>,
    gate: Option<ResMut<TownSecondGrowthGate>>,
) {
    let (Some(towns), Some(districts), Some(mut pending), Some(mut gate)) =
        (towns, districts, pending, gate)
    else {
        return;
    };
    if gate.placed {
        return;
    }
    enqueue_second_town_growth(&towns, &districts, &mut pending);
    gate.placed = true;
}

pub fn commit_growth_pending_to_funnel_system(
    pending: Option<ResMut<PendingConstructionQueue>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    land: GrowthLand,
    mut events: MessageWriter<crate::strategic::CommitConstructionSiteEvent>,
) {
    let Some(mut pending) = pending else {
        return;
    };
    if !pending.entries.iter().any(|entry| entry.label.starts_with("growth:")) {
        return;
    }
    let mut taken = land.taken();
    let owner = Entity::PLACEHOLDER;
    let mut kept = Vec::new();
    for entry in pending.entries.drain(..) {
        if let Some(event) = growth_pending_commit_event(owner, &entry, registry.as_deref()) {
            let fixed = entry.label.starts_with(GROWTH_LOT_LABEL);
            if let Some(event) = land.place(event, fixed, &mut taken) {
                events.write(event);
            } else {
                debug!("growth: no free land for {} near {:?}", entry.label, entry.origin);
            }
        } else {
            kept.push(entry);
        }
    }
    pending.entries = kept;
}

pub fn approve_all_growth_proposals_into_pending(
    queue: &mut GrowthProposalQueue,
    pending: &mut PendingConstructionQueue,
) -> usize {
    let mut count = 0usize;
    while let Some(proposal) = queue.proposals.pop() {
        if enqueue_approved_growth_proposal(proposal, pending) {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_top_district_growth_keeps_lower_priority_and_staged_lots() {
        use super::super::actors::{BuildingUsage, GrowthActorLayer};
        use super::super::ids::{ArchetypeId, BlockId, DistrictId};

        let mut queue = GrowthProposalQueue::default();
        queue.enqueue(GrowthProposal {
            district_id: DistrictId("d".into()),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId("house".into()),
            usage: BuildingUsage::Residential,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(2, 2),
            priority: 0.2,
            seed: 2,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        });
        queue.enqueue(GrowthProposal {
            district_id: DistrictId("d".into()),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId("shop".into()),
            usage: BuildingUsage::Commercial,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(3, 3),
            priority: 0.8,
            seed: 1,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        });
        queue.enqueue(GrowthProposal {
            district_id: DistrictId("d".into()),
            block_id: Some(BlockId("lot".into())),
            footprint: None,
            archetype_id: ArchetypeId("staged".into()),
            usage: BuildingUsage::Industrial,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(9, 9),
            priority: 0.99,
            seed: 9,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        });
        let mut pending = PendingConstructionQueue::default();
        assert!(commit_top_district_growth(&mut queue, &mut pending));
        assert_eq!(pending.entries.len(), 1);
        assert_eq!(pending.entries[0].catalog_id.as_deref(), Some("shop"));
        assert_eq!(queue.proposals.len(), 2);
        assert!(queue.proposals.iter().any(|p| p.block_id.is_some()));
        assert!(queue.proposals.iter().any(|p| p.archetype_id.0 == "house"));
    }

    #[test]
    fn growth_pending_uses_commit_funnel() {
        use super::super::actors::{BuildingUsage, GrowthActorLayer};
        use super::super::ids::ArchetypeId;

        let owner = Entity::PLACEHOLDER;
        let pending = pending_blueprint_from_growth_proposal(&GrowthProposal {
            district_id: super::super::ids::DistrictId("d".into()),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId("shop".into()),
            usage: BuildingUsage::Commercial,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(4, 4),
            priority: 0.5,
            seed: 1,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        });
        let event = growth_pending_commit_event(owner, &pending, None).expect("growth commits");
        assert_eq!(event.catalog_id.as_deref(), Some("shop"));
        assert_eq!(event.origin.x, 4);
        let mut player = pending.clone();
        player.label = "player".into();
        assert!(growth_pending_commit_event(owner, &player, None).is_none());
    }

    #[test]
    fn generated_town_center_growth_uses_commit_funnel() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;

        let towns = generated_town_book(99_001, 4);
        let districts = generated_districts_for_towns(&towns);
        let town = towns
            .towns
            .get(towns.default_town.as_ref().expect("default"))
            .expect("town");
        let district = districts
            .districts
            .values()
            .find(|d| d.town_id == town.id)
            .expect("district");
        let pending = growth_site_at_town_center(town, district);
        let event = growth_pending_commit_event(Entity::PLACEHOLDER, &pending, None).expect("commit");
        assert_eq!(event.origin.x, town.center_tile.x.max(0) as u32);
        assert_eq!(event.origin.z, town.center_tile.y.max(0) as u32);
        assert!(pending.label.starts_with("growth:"));
    }

    #[test]
    fn every_generated_town_gets_a_growth_site() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;

        let towns = generated_town_book(99_001, 4);
        let districts = generated_districts_for_towns(&towns);
        let sites = growth_sites_for_towns(&towns, &districts);
        assert_eq!(sites.len(), 4);
        let mut origins = Vec::new();
        for site in &sites {
            let event = growth_pending_commit_event(Entity::PLACEHOLDER, site, None).expect("commit");
            origins.push((event.origin.x, event.origin.z));
        }
        origins.sort_unstable();
        origins.dedup();
        assert_eq!(origins.len(), 4);
    }

    #[test]
    fn town_growth_enqueues_once_and_keeps_player_rows() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;

        let towns = generated_town_book(42, 4);
        let districts = generated_districts_for_towns(&towns);
        let mut pending = PendingConstructionQueue::default();
        let mut player = growth_sites_for_towns(&towns, &districts)[0].clone();
        player.label = "player".into();
        // A player row at a growth site's origin would (by design) suppress that site, so park
        // the player blueprint away from every town to isolate the once-only / keep-rows invariant.
        player.origin.x += 10_000;
        pending.push(player);
        let mut placed = false;
        assert_eq!(
            enqueue_town_growth_once(&towns, &districts, &mut pending, &mut placed),
            4
        );
        assert_eq!(
            enqueue_town_growth_once(&towns, &districts, &mut pending, &mut placed),
            0
        );
        assert_eq!(pending.entries.len(), 5);
        assert!(pending.entries.iter().any(|entry| entry.label == "player"));
    }

    #[test]
    fn zoning_picks_the_growth_archetype() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;
        use super::super::zoning::ZoningClass;

        let towns = generated_town_book(7, 1);
        let mut districts = generated_districts_for_towns(&towns);
        let town = towns.towns.values().next().expect("town");
        let district = districts.districts.values_mut().next().expect("district");
        district.zoning_default = ZoningClass::Industrial;
        let site = growth_site_at_town_center(town, district);
        assert_eq!(site.catalog_id.as_deref(), Some("warehouse"));
        district.zoning_default = ZoningClass::Residential;
        let house = growth_site_at_town_center(town, district);
        assert_eq!(house.catalog_id.as_deref(), Some("house"));
    }

    #[test]
    fn civic_zoning_queues_a_hall() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;
        use super::super::zoning::ZoningClass;

        let towns = generated_town_book(9, 1);
        let mut districts = generated_districts_for_towns(&towns);
        let town = towns.towns.values().next().expect("town");
        let district = districts.districts.values_mut().next().expect("district");
        district.zoning_default = ZoningClass::Civic;
        let hall = growth_site_at_town_center(town, district);
        district.zoning_default = ZoningClass::Commercial;
        let shop = growth_site_at_town_center(town, district);
        assert_eq!(hall.catalog_id.as_deref(), Some("civic_hall"));
        assert_eq!(shop.catalog_id.as_deref(), Some("corner_shop"));
    }

    #[test]
    fn second_growth_tick_uses_a_new_origin_and_does_not_repeat() {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;

        let towns = generated_town_book(11, 2);
        let districts = generated_districts_for_towns(&towns);
        let mut pending = PendingConstructionQueue::default();
        let mut placed = false;
        assert_eq!(enqueue_town_growth_once(&towns, &districts, &mut pending, &mut placed), 2);
        let first = pending.entries.len();
        assert_eq!(enqueue_second_town_growth(&towns, &districts, &mut pending), 2);
        assert_eq!(enqueue_second_town_growth(&towns, &districts, &mut pending), 0);
        assert_eq!(pending.entries.len(), first + 2);
        let mut origins = pending
            .entries
            .iter()
            .map(|entry| (entry.origin.x, entry.origin.z))
            .collect::<Vec<_>>();
        origins.sort_unstable();
        origins.dedup();
        assert_eq!(origins.len(), pending.entries.len());
    }

    fn labeled_growth(label: &str) -> PendingBuildBlueprint {
        use super::super::actors::{BuildingUsage, GrowthActorLayer};
        use super::super::ids::{ArchetypeId, DistrictId};

        let mut row = pending_blueprint_from_growth_proposal(&GrowthProposal {
            district_id: DistrictId("d".into()),
            block_id: None,
            footprint: None,
            archetype_id: ArchetypeId("shop".into()),
            usage: BuildingUsage::Commercial,
            actor_layer: GrowthActorLayer::Growth,
            anchor_tile: IVec2::new(4, 4),
            priority: 0.5,
            seed: 1,
            reason_codes: Vec::new(),
            saturation_at_submit: 0.0,
        });
        row.label = label.into();
        row
    }

    fn labels_after_funnel(label: &str) -> Vec<String> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<PendingConstructionQueue>()
            .add_message::<crate::strategic::CommitConstructionSiteEvent>()
            .add_systems(Update, commit_growth_pending_to_funnel_system);
        app.world_mut()
            .resource_mut::<PendingConstructionQueue>()
            .push(labeled_growth(label));
        app.update();
        app.world()
            .resource::<PendingConstructionQueue>()
            .entries
            .iter()
            .map(|entry| entry.label.clone())
            .collect()
    }

    #[test]
    fn over_bare_growth_prefix_stays_queued() {
        let kept = labels_after_funnel("growth");
        assert_eq!(kept, vec!["growth".to_string()]);
        assert!(growth_pending_commit_event(Entity::PLACEHOLDER, &labeled_growth("growth"), None).is_none());
    }

    #[test]
    fn over_capital_growth_label_is_not_a_funnel_row() {
        let kept = labels_after_funnel("Growth:");
        assert_eq!(kept, vec!["Growth:".to_string()]);
        assert!(
            growth_pending_commit_event(Entity::PLACEHOLDER, &labeled_growth("Growth:shop"), None).is_none()
        );
    }

    // --- AI-MASK-PLACE: settlement growth resolves the authored mask and agrees with player/AI. ---

    use crate::construction::{parametric_placement_snapshot, BuildingFamily, FootprintMatrix};
    use crate::strategic::{PlacementWorldContext, SiteId};
    use crate::terrain::generation::WorldGenDenseTerrainCache;

    const SETTLE_CID: &str = "settlement_mask_place_test";

    fn settle_registry(id: &str, matrix: FootprintMatrix) -> BuildingDefinitionRegistry {
        let mut registry = crate::construction::building_definitions::load_building_definitions(
            std::path::Path::new("__settlement_mask_place_missing__"),
            std::path::Path::new("__settlement_mask_place_missing__"),
        );
        let mut def = registry.by_id.values().next().expect("builtin row").clone();
        def.id = id.into();
        def.base_catalog_id = id.into();
        def.family = BuildingFamily::Industry;
        def.footprint = matrix;
        registry.by_id.insert(id.into(), def);
        registry
    }

    fn settle_entry(origin: BuildSiteTile, turns: u8, catalog: &str) -> PendingBuildBlueprint {
        PendingBuildBlueprint {
            kind: PendingEntryKind::BuildSite,
            label: format!("growth:{catalog}"),
            archetype: SiteArchetype::Factory,
            origin,
            footprint: FootprintTiles { width: 3, depth: 3 },
            layer: LayerType::Surface,
            rotation_quarter_turns: turns,
            mirror_x: false,
            approved: true,
            catalog_id: Some(catalog.into()),
        }
    }

    /// The settlement's commit event carries the resolved mask (courtyard open) for a sparse row
    /// and the full rectangle for a solid row.
    #[test]
    fn settlement_growth_carries_the_resolved_mask() {
        let hollow = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 1, 1, 1, 0, 1, 1, 1, 1] };
        let origin = BuildSiteTile { x: 10, z: 10 };
        let registry = settle_registry(SETTLE_CID, hollow.clone());
        let entry = settle_entry(origin, 0, SETTLE_CID);
        let event = growth_pending_commit_event(Entity::PLACEHOLDER, &entry, Some(&registry))
            .expect("growth commit");
        let snapshot = event.placement.expect("resolved placement");
        let occupied: Vec<IVec2> = snapshot.weights.iter().map(|(t, _)| *t).collect();
        assert_eq!(occupied.len(), 8);
        assert!(!occupied.contains(&IVec2::new(11, 11)), "courtyard stays open");

        // Solid row: full rectangle, unchanged.
        let solid = FootprintMatrix::from_size(3, 3, true);
        let registry = settle_registry(SETTLE_CID, solid);
        let event = growth_pending_commit_event(Entity::PLACEHOLDER, &entry, Some(&registry))
            .expect("growth commit");
        assert_eq!(event.placement.as_ref().map(|s| s.weights.len()), Some(9));
    }

    /// A courtyard left open by the settlement's resolved mask can be reserved as an approach and
    /// the shared reservation read rule still protects it.
    #[test]
    fn settlement_reserved_approach_protected() {
        use crate::construction::driveway::road_reservation_conflict;
        use crate::construction::studio_entrance::DoorApproachBook;

        let hollow = FootprintMatrix { width: 3, depth: 3, cells: vec![1, 1, 1, 1, 0, 1, 1, 1, 1] };
        let origin = BuildSiteTile { x: 10, z: 10 };
        let registry = settle_registry(SETTLE_CID, hollow.clone());
        let event = growth_pending_commit_event(
            Entity::PLACEHOLDER,
            &settle_entry(origin, 0, SETTLE_CID),
            Some(&registry),
        )
        .expect("growth commit");
        let occupied: Vec<IVec2> = event
            .placement
            .as_ref()
            .expect("placement")
            .weights
            .iter()
            .map(|(t, _)| *t)
            .collect();
        let court = IVec2::new(11, 11);
        assert!(!occupied.contains(&court));

        let mut book = DoorApproachBook::default();
        book.reserve(7, vec![court]);
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(10, 11), court, IVec2::new(12, 11)], None),
            Some(court)
        );
        assert_eq!(
            road_reservation_conflict(&book, &[IVec2::new(10, 10), IVec2::new(12, 10)], None),
            None
        );
    }

    /// Player, AI and settlement all resolve the same rotated hollow mask to the same occupied
    /// cells, and the shared placement gates give the same verdict at every quarter turn.
    #[test]
    fn player_ai_settlement_rotated_mask_verdicts_agree() {
        use crate::ai::faction::economy::catalog_placement_snapshot;
        use crate::construction::resolve_commit_footprint;
        use crate::strategic::CommitConstructionSiteEvent;

        // 4x3 hollow: interior (1,1) open plus a notch at (3,0). Odd turns swap the envelope.
        let hollow = FootprintMatrix {
            width: 4,
            depth: 3,
            cells: vec![1, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1],
        };
        let origin = BuildSiteTile { x: 20, z: 30 };
        let registry = settle_registry(SETTLE_CID, hollow.clone());
        let family = registry.get(SETTLE_CID).expect("row").family;

        for turns in 0..4u8 {
            let bounds = if turns % 2 == 0 {
                FootprintTiles { width: 4, depth: 3 }
            } else {
                FootprintTiles { width: 3, depth: 4 }
            };
            let player = parametric_placement_snapshot(&hollow, family, origin, turns, false, None);
            let ai = catalog_placement_snapshot(Some(&registry), SETTLE_CID, origin, turns, false)
                .expect("ai mask");
            let settlement = growth_catalog_snapshot(Some(&registry), SETTLE_CID, origin, turns, false)
                .expect("settlement mask");
            assert_eq!(ai.weights, player.weights, "turn {turns}");
            assert_eq!(settlement.weights, player.weights, "turn {turns}");

            // The player commit funnel resolves the same cells.
            let mut ev = CommitConstructionSiteEvent {
                site_id: SiteId::UNASSIGNED,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                origin,
                footprint: bounds,
                layer: LayerType::Surface,
                catalog_id: Some(SETTLE_CID.into()),
                placement: Some(player.clone()),
                start_built: false,
                package_revision: 0,
                recall_from: None,
                recall_reason: None,
                equipment_state: None,
            };
            let funnel_tiles = resolve_commit_footprint(&mut ev, Some(&registry)).expect("mask fits");
            let ai_tiles: Vec<IVec2> = ai.weights.iter().map(|(t, _)| *t).collect();
            assert_eq!(funnel_tiles, ai_tiles, "turn {turns}");

            // One flat world: all three resolutions pass the terrain/access gate identically.
            let dense = WorldGenDenseTerrainCache {
                width: 8,
                height: 8,
                elevation: vec![0.1_f32; 64],
                moisture: vec![0.0; 64],
                temperature: vec![0.0; 64],
                family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; 64],
                region_index: vec![0; 64],
            };
            let ctx = PlacementWorldContext::with_world(Some(&dense), None);
            let vp = ctx.evaluate_placement(origin, bounds, None, Some(&player)).allows_commit;
            let va = ctx.evaluate_placement(origin, bounds, None, Some(&ai)).allows_commit;
            let vs = ctx.evaluate_placement(origin, bounds, None, Some(&settlement)).allows_commit;
            assert_eq!(vp, va, "turn {turns}");
            assert_eq!(va, vs, "turn {turns}");
            assert!(vp, "turn {turns} flat world accepts");
        }
    }

    /// The world tile a local footprint cell lands on after the exact transform the commit funnel
    /// uses, so a test can assert the sparse courtyard interior (never the bounding box) stays free
    /// under mirror and rotation.
    fn transformed_local_cell(
        matrix: &FootprintMatrix,
        family: BuildingFamily,
        origin: BuildSiteTile,
        turns: u8,
        mirror_x: bool,
        local_x: u32,
        local_z: u32,
    ) -> IVec2 {
        let mut probe = FootprintMatrix {
            width: matrix.width,
            depth: matrix.depth,
            cells: vec![0; (matrix.width * matrix.depth) as usize],
        };
        probe.cells[(local_z * matrix.width + local_x) as usize] = 1;
        let snap = parametric_placement_snapshot(&probe, family, origin, turns, mirror_x, None);
        assert_eq!(snap.weights.len(), 1, "probe cell {local_x},{local_z} stays one cell");
        snap.weights[0].0
    }

    /// A settlement entry with the orientation-aware envelope (the footprint the commit funnel
    /// expects at `turns`) and the mirror flag, so mirrored + rotated plans reach the funnel intact.
    fn settle_entry_oriented(
        origin: BuildSiteTile,
        turns: u8,
        mirror_x: bool,
        catalog: &str,
        matrix: &FootprintMatrix,
    ) -> PendingBuildBlueprint {
        let (width, depth) = if turns % 2 == 0 {
            (matrix.width, matrix.depth)
        } else {
            (matrix.depth, matrix.width)
        };
        PendingBuildBlueprint {
            kind: PendingEntryKind::BuildSite,
            label: format!("growth:{catalog}"),
            archetype: SiteArchetype::Factory,
            origin,
            footprint: FootprintTiles { width, depth },
            layer: LayerType::Surface,
            rotation_quarter_turns: turns,
            mirror_x,
            approved: true,
            catalog_id: Some(catalog.into()),
        }
    }

    /// Mirrored and nonzero-turn settlement placement resolves the same occupied edges as the AI and
    /// player paths, so the sparse courtyard interior stays free (occupied edges only, never the
    /// bounding box).
    #[test]
    fn settlement_mirrored_and_rotated_mask_preserves_courtyard() {
        use crate::ai::faction::economy::catalog_placement_snapshot;

        // 4x3 hollow: interior (1,1) open plus a notch at (3,0). Odd turns swap the envelope.
        let hollow = FootprintMatrix {
            width: 4,
            depth: 3,
            cells: vec![1, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1],
        };
        let origin = BuildSiteTile { x: 20, z: 30 };
        let registry = settle_registry(SETTLE_CID, hollow.clone());
        let family = registry.get(SETTLE_CID).expect("row").family;

        for mirror in [false, true] {
            for turns in 0..4u8 {
                let player =
                    parametric_placement_snapshot(&hollow, family, origin, turns, mirror, None);
                let ai =
                    catalog_placement_snapshot(Some(&registry), SETTLE_CID, origin, turns, mirror)
                        .expect("ai mask");
                let settlement =
                    growth_catalog_snapshot(Some(&registry), SETTLE_CID, origin, turns, mirror)
                        .expect("settlement mask");
                assert_eq!(settlement.weights, player.weights, "mirror {mirror} turn {turns}");
                assert_eq!(ai.weights, player.weights, "mirror {mirror} turn {turns}");

                // Occupied edges only: the resolved mask carries exactly the authored 1-cells.
                let occupied: Vec<IVec2> = settlement.weights.iter().map(|(t, _)| *t).collect();
                assert_eq!(
                    occupied.len(),
                    hollow.occupied_count() as usize,
                    "mirror {mirror} turn {turns}: mask keeps the two holes open"
                );

                // The interior (1,1) and notch (3,0) land inside the envelope but stay free.
                let interior = transformed_local_cell(&hollow, family, origin, turns, mirror, 1, 1);
                let notch = transformed_local_cell(&hollow, family, origin, turns, mirror, 3, 0);
                assert!(
                    !occupied.contains(&interior),
                    "mirror {mirror} turn {turns}: courtyard interior stays free"
                );
                assert!(
                    !occupied.contains(&notch),
                    "mirror {mirror} turn {turns}: notch stays free"
                );
                assert_ne!(interior, notch, "mirror {mirror} turn {turns}: two distinct holes");
            }
        }
    }

    /// A mirrored, rotated settlement commit reserves exactly the occupied edges, so the courtyard
    /// interior stays free and the player can still build there.
    #[test]
    fn settlement_mirrored_courtyard_reserves_edges_and_player_uses_interior() {
        use crate::strategic::commit_construction_site_system;

        let hollow = FootprintMatrix {
            width: 4,
            depth: 3,
            cells: vec![1, 1, 1, 0, 1, 0, 1, 1, 1, 1, 1, 1],
        };
        let origin = BuildSiteTile { x: 40, z: 40 };
        let registry = settle_registry(SETTLE_CID, hollow.clone());
        let family = registry.get(SETTLE_CID).expect("row").family;
        let (mirror, turns) = (true, 1u8);

        let entry = settle_entry_oriented(origin, turns, mirror, SETTLE_CID, &hollow);
        let event = growth_pending_commit_event(Entity::PLACEHOLDER, &entry, Some(&registry))
            .expect("growth commit");
        let occupied: Vec<IVec2> = event
            .placement
            .as_ref()
            .expect("placement")
            .weights
            .iter()
            .map(|(t, _)| *t)
            .collect();
        let interior = transformed_local_cell(&hollow, family, origin, turns, mirror, 1, 1);
        let notch = transformed_local_cell(&hollow, family, origin, turns, mirror, 3, 0);
        assert!(!occupied.contains(&interior), "courtyard interior stays free");
        assert!(!occupied.contains(&notch), "notch stays free");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<crate::strategic::SiteConstructionBook>()
            .init_resource::<crate::strategic::SiteIdIssuer>()
            .init_resource::<crate::strategic::TileOccupationBook>()
            .insert_resource(registry)
            .add_message::<crate::strategic::CommitConstructionSiteEvent>()
            .add_systems(Update, commit_construction_site_system);
        app.world_mut().write_message(event);
        app.update();

        let book = app.world().resource::<crate::strategic::TileOccupationBook>();
        assert!(
            occupied.iter().all(|t| book.weight_at(*t) > 0.0),
            "occupied edges are reserved"
        );
        assert_eq!(book.weight_at(interior), 0.0, "courtyard interior stays buildable");
        assert_eq!(book.weight_at(notch), 0.0, "notch stays buildable");
        assert!(book.can_apply(&[(interior, 1.0)]), "player can build in the interior");
        assert!(book.can_apply(&[(notch, 1.0)]), "player can build in the notch");
        assert!(
            !book.can_apply(&[(occupied[0], 1.0)]),
            "an occupied edge is reserved for the settlement"
        );
    }

    // --- Growth under the default AutoAll policy: free land and pace. ---

    /// Commit events written by the growth funnel, one row per frame.
    #[derive(Resource, Default)]
    struct FunnelWrites(Vec<usize>);

    fn count_funnel_writes(
        mut reader: MessageReader<crate::strategic::CommitConstructionSiteEvent>,
        mut log: ResMut<FunnelWrites>,
    ) {
        log.0.push(reader.read().count());
    }

    #[derive(Debug, Default)]
    struct GrowthRun {
        /// Committed sites in the site book after each frame.
        sites: Vec<usize>,
        /// Rows left in the pending queue after each frame.
        pending: Vec<usize>,
        /// Commit events the funnel wrote in each frame.
        written: Vec<usize>,
        /// Events read by the commit system in each frame that produced no site.
        refused: Vec<usize>,
        /// Origin of every committed site.
        origins: Vec<(u32, u32)>,
        /// Tiles of every committed site.
        tiles: Vec<Vec<IVec2>>,
    }

    impl GrowthRun {
        fn assert_no_shared_tile(&self) {
            let all: Vec<IVec2> = self.tiles.iter().flatten().copied().collect();
            let unique: std::collections::HashSet<IVec2> = all.iter().copied().collect();
            assert_eq!(all.len(), unique.len(), "two buildings share a tile: {self:?}");
        }
    }

    /// Real growth and commit systems, chained as in the plugins: the site commit
    /// (`InfrastructureSiteSet::Planning`) runs before settlement growth, so it reads the previous
    /// frame's events. The plugin does not order `apply_auto_build_policy_system` against
    /// `commit_growth_pending_to_funnel_system`, so the caller picks which one goes first.
    /// Pressure comes from a saturated logistics overlay. No terrain, roads or water are present.
    fn run_growth_frames(
        towns: super::super::TownBook,
        districts: super::super::DistrictBook,
        registry: BuildingDefinitionRegistry,
        policy_before_funnel: bool,
        frames: usize,
        days_per_frame: f64,
    ) -> GrowthRun {
        use super::super::{
            apply_auto_build_policy_system, compute_district_pressure_system,
            compute_market_saturation_system, ensure_auto_build_policy_defaults_system,
            growth_proposal_tick_system, rollup_district_metrics_system, AutoBuildPolicyBook,
            BlockBook, DevelopmentPressureBook, DistrictMetricsBook, GrowthProposalQueue,
            MarketSaturationBook,
        };
        use crate::strategic::{
            commit_construction_site_system, ChunkStrategicOverlay, PlannedSite,
            SiteConstructionBook, SiteIdIssuer, TileOccupationBook, VoxelOccupationBook,
            VoxelOccupationConfig,
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(towns)
            .insert_resource(districts)
            .insert_resource(registry)
            .init_resource::<BlockBook>()
            .init_resource::<DistrictMetricsBook>()
            .init_resource::<DevelopmentPressureBook>()
            .init_resource::<MarketSaturationBook>()
            .init_resource::<GrowthProposalQueue>()
            .init_resource::<AutoBuildPolicyBook>()
            .init_resource::<super::super::GrowthPace>()
            .init_resource::<crate::systems::sim_control::SimDayClock>()
            .init_resource::<PendingConstructionQueue>()
            .init_resource::<SiteConstructionBook>()
            .init_resource::<SiteIdIssuer>()
            .init_resource::<TileOccupationBook>()
            .init_resource::<VoxelOccupationBook>()
            .insert_resource(VoxelOccupationConfig::default())
            .init_resource::<crate::construction::studio_entrance::DoorApproachBook>()
            .init_resource::<FunnelWrites>()
            .add_message::<crate::strategic::CommitConstructionSiteEvent>();
        if policy_before_funnel {
            app.add_systems(
                Update,
                (
                    commit_construction_site_system,
                    ensure_auto_build_policy_defaults_system,
                    rollup_district_metrics_system,
                    compute_district_pressure_system,
                    compute_market_saturation_system,
                    growth_proposal_tick_system,
                    apply_auto_build_policy_system,
                    commit_growth_pending_to_funnel_system,
                    count_funnel_writes,
                )
                    .chain(),
            );
        } else {
            app.add_systems(
                Update,
                (
                    commit_construction_site_system,
                    ensure_auto_build_policy_defaults_system,
                    rollup_district_metrics_system,
                    compute_district_pressure_system,
                    compute_market_saturation_system,
                    growth_proposal_tick_system,
                    commit_growth_pending_to_funnel_system,
                    apply_auto_build_policy_system,
                    count_funnel_writes,
                )
                    .chain(),
            );
        }
        let mut overlay = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::new(256, 256));
        overlay.logistics_flow.fill(1.0);
        app.world_mut().spawn(overlay);

        let mut run = GrowthRun::default();
        let mut in_flight = 0usize;
        for frame in 0..frames {
            const DAY_SECS: u64 = 7_200;
            let micros = frame as f64 * days_per_frame * DAY_SECS as f64 * 1e6;
            app.insert_resource(crate::systems::sim_control::SimDayClock::at(
                micros.round() as u64,
                DAY_SECS,
            ));
            let before = app.world().resource::<SiteConstructionBook>().by_site.len();
            app.update();
            let after = app.world().resource::<SiteConstructionBook>().by_site.len();
            run.sites.push(after);
            run.refused.push(in_flight - (after - before));
            in_flight = *app
                .world()
                .resource::<FunnelWrites>()
                .0
                .last()
                .expect("counter ran");
            run.written.push(in_flight);
            run.pending
                .push(app.world().resource::<PendingConstructionQueue>().entries.len());
        }
        let mut query = app
            .world_mut()
            .query::<(&PlannedSite, &crate::strategic::SiteFootprint)>();
        for (site, footprint) in query.iter(app.world()) {
            run.origins.push((site.origin.x, site.origin.z));
            run.tiles.push(footprint.tiles.clone());
        }
        run
    }

    /// One generated town with its generated district (only `corner_shop` allowed). The center is
    /// moved onto the test overlay; the district's anchor is then (8, 8).
    fn generated_growth_books() -> (super::super::TownBook, super::super::DistrictBook) {
        use super::super::district::generated_districts_for_towns;
        use super::super::town::generated_town_book;

        let mut towns = generated_town_book(99_001, 1);
        for town in towns.towns.values_mut() {
            town.center_tile = IVec2::new(16, 16);
        }
        let districts = generated_districts_for_towns(&towns);
        (towns, districts)
    }

    fn shipped_registry() -> BuildingDefinitionRegistry {
        crate::construction::load_building_definitions_from_dir(
            crate::construction::default_buildings_dir(),
        )
    }

    /// The shipped data has no catalog row for these archetypes. The building must hold its land
    /// anyway. Both legal system orders give the same town.
    #[test]
    fn growth_generated_town_spreads_shops_over_free_tiles() {
        let registry = shipped_registry();
        for id in ["corner_shop", "grocery", "warehouse"] {
            assert!(registry.get(id).is_none(), "{id} has no catalog row");
        }
        for policy_first in [true, false] {
            let (towns, districts) = generated_growth_books();
            let run =
                run_growth_frames(towns, districts, shipped_registry(), policy_first, 12, 0.5);
            run.assert_no_shared_tile();
            assert_eq!(run.origins[0], (8, 8), "{run:?}");
            assert!((2..=4).contains(&run.origins.len()), "{run:?}");
            assert_eq!(run.refused, vec![0; 12], "{run:?}");
        }
    }

    /// Frames inside one wait must not start a second building, however many there are.
    #[test]
    fn growth_starts_one_building_per_wait_not_per_frame() {
        let towns = super::super::town::portland_fixture_town();
        let districts = super::super::district::portland_fixture_district(&towns);
        let run = run_growth_frames(towns, districts, shipped_registry(), true, 20, 0.01);
        assert_eq!(run.written.iter().sum::<usize>(), 1, "{run:?}");
        assert_eq!(run.sites.last(), Some(&1), "{run:?}");
    }

    #[test]
    fn growth_portland_warehouses_never_share_land() {
        let towns = super::super::town::portland_fixture_town();
        let districts = super::super::district::portland_fixture_district(&towns);
        let run = run_growth_frames(towns, districts, shipped_registry(), true, 12, 0.5);
        run.assert_no_shared_tile();
        assert!(run.written.iter().all(|n| *n <= 1), "{run:?}");
        assert!(run.origins.len() >= 5, "{run:?}");
        assert_eq!(run.refused, vec![0; 12], "{run:?}");
    }

    #[test]
    fn growth_with_a_catalog_row_moves_on_instead_of_being_refused() {
        let registry = settle_registry("corner_shop", FootprintMatrix::from_size(1, 1, true));
        let (towns, districts) = generated_growth_books();
        let run = run_growth_frames(towns, districts, registry, true, 12, 0.5);
        run.assert_no_shared_tile();
        assert!(run.origins.len() >= 2, "{run:?}");
        assert_eq!(run.refused, vec![0; 12], "{run:?}");
    }

    /// One batch, before any site exists: rows for the same tile still get separate land. A full
    /// district builds nothing, and a block lot is dropped rather than moved off its street.
    #[test]
    fn growth_batch_shares_no_land_and_stops_when_the_district_is_full() {
        use super::super::district::{DistrictBook, DistrictRecord};
        use super::super::ids::{DistrictId, TownId};

        #[derive(Resource, Default)]
        struct Seen(Vec<(u32, u32)>);
        fn see(
            mut reader: MessageReader<crate::strategic::CommitConstructionSiteEvent>,
            mut seen: ResMut<Seen>,
        ) {
            seen.0.extend(reader.read().map(|e| (e.origin.x, e.origin.z)));
        }
        let row = |label: &str| PendingBuildBlueprint {
            kind: PendingEntryKind::BuildSite,
            label: label.into(),
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 10, z: 10 },
            footprint: FootprintTiles { width: 1, depth: 1 },
            layer: LayerType::Surface,
            rotation_quarter_turns: 0,
            mirror_x: false,
            approved: true,
            catalog_id: Some("corner_shop".into()),
        };
        let id = DistrictId("tiny".into());
        let mut districts = DistrictBook::default();
        districts.districts.insert(
            id.clone(),
            DistrictRecord {
                id,
                town_id: TownId("t".into()),
                name: "Tiny".into(),
                tile_rect: IRect { min: IVec2::new(10, 10), max: IVec2::new(12, 11) },
                zoning_default: super::super::zoning::ZoningClass::Commercial,
                ring: super::super::district::core_ring_for_rect(IRect {
                    min: IVec2::new(10, 10),
                    max: IVec2::new(12, 11),
                }),
                style_rules: Default::default(),
                site_ids: Vec::new(),
            },
        );
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(districts)
            .insert_resource(PendingConstructionQueue {
                entries: vec![
                    row("growth:corner_shop"),
                    row(&format!("{GROWTH_LOT_LABEL}corner_shop")),
                    row("growth:corner_shop"),
                    row("growth:corner_shop"),
                    row("player:corner_shop"),
                ],
            })
            .init_resource::<Seen>()
            .add_message::<crate::strategic::CommitConstructionSiteEvent>()
            .add_systems(Update, (commit_growth_pending_to_funnel_system, see).chain());
        app.update();
        assert_eq!(app.world().resource::<Seen>().0, vec![(10, 10), (11, 10)]);
        let pending = app.world().resource::<PendingConstructionQueue>();
        assert_eq!(pending.entries.len(), 1);
        assert_eq!(pending.entries[0].label, "player:corner_shop");
    }
}
