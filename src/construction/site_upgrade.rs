//! Site upgrades through the construction funnel: **add a powerhouse to a built dam** (retrofit a
//! storage / flood-control dam into a hydro dam) and **refit a placed Studio building to a newer
//! published revision** of its variant.
//!
//! tool (dam ops / info card button) → intent ([`SiteUpgradeQueue`]) → validation
//! ([`validate_powerhouse_upgrade`] / [`validate_refit`]) → works ([`SiteUpgradeBook`] row with a
//! material bill, hauled by trucks to a works site, the same kernel as corridor / power works) →
//! build time → execute ([`complete_site_upgrades_system`]: the dam becomes its catalog's hydro
//! variant, `DamBody::powerhouse` set, or the site swaps its pinned profile definition id and
//! revision and is re-activated as a facility). A refit to a revision with the same simulation
//! profile is a free look update (only `SitePackagePin::package_revision` changes, no works); across
//! profiles it is a paid works order. Only construction writes here; the dam's own phase never rolls
//! back (it keeps holding water while the powerhouse is built).

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;

use super::building_definitions::{
    profile_id, studio_package_id, studio_variant_base_id, BuildingDefinitionRegistry,
};
use super::corridor_works::{is_local_works_cargo, supply_works_bill, WorksBillRow, WorksMaterial, WorksSupplyPass};
use super::dam_barrier::{dam_def_has_powerhouse, dam_powerhouse_tiles, DamBody};
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::economy::logistics::orders::model::{OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    FactionSlot, LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use serde::{Deserialize, Serialize};
use crate::strategic::{
    ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase, SiteFootprint, SitePackagePin,
};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim seconds the crew needs once the powerhouse's materials are all on site.
pub const POWERHOUSE_BUILD_S: f32 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteUpgradeKind {
    /// Turbine hall + penstocks at the dam toe.
    Powerhouse,
    /// Refresh the art of the currently pinned profile to this exact published revision (same
    /// simulation profile — free and immediate, no works).
    LookUpdate { from_revision: u32, to_revision: u32 },
    /// Refit to a published revision whose simulation profile differs (a paid works order).
    Refit { from_revision: u32, to_revision: u32 },
    /// Extend a road depot to the next size. `depot_grow` checks the ground and lays the plot.
    DepotSize,
}

/// An ordered upgrade (player tool or AI): the intent the funnel validates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteUpgradeRequest {
    pub site: Entity,
    pub kind: SiteUpgradeKind,
    pub owner_slot: u8,
    /// For `Refit`: the target profile catalog id (`<variant>-p<k>`) the site becomes; for
    /// `DepotSize` the next size's row. `None` for powerhouse and look-update requests.
    pub to_catalog: Option<String>,
}

/// Upgrade intents waiting for validation (UI / AI push; [`execute_site_upgrade_requests_system`]
/// drains).
#[derive(Resource, Debug, Default)]
pub struct SiteUpgradeQueue {
    pub requests: Vec<SiteUpgradeRequest>,
    /// Sites whose waiting or under-way refit the player asked to remove.
    pub cancel: Vec<Entity>,
}

impl SiteUpgradeQueue {
    pub fn enqueue(&mut self, request: SiteUpgradeRequest) {
        if !self.requests.iter().any(|r| r.site == request.site) {
            self.requests.push(request);
        }
    }
}

/// One upgrade under way.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteUpgradeWorks {
    pub id: u64,
    pub target: Entity,
    pub kind: SiteUpgradeKind,
    /// Catalog row the site becomes when done (e.g. `dam_embankment_hydro_v1`).
    pub to_catalog: String,
    pub owner: OwnerId,
    /// Where the material is unloaded (tile units): the powerhouse cells at the dam toe.
    pub at: Vec2,
    pub bill: Vec<WorksMaterial>,
    pub last_source: Option<SiteId>,
    pub site: Option<SiteId>,
    /// All material delivered (runs cancelled, works site released); building now.
    pub supplied: bool,
    /// Crew time left once supplied (sim seconds).
    pub build_left_s: f32,
}

impl SiteUpgradeWorks {
    /// Scarcest delivered share (1 = all on site).
    #[must_use]
    pub fn delivered_ratio(&self) -> f32 {
        self.bill
            .iter()
            .filter(|m| m.needed > 0.0)
            .map(|m| (m.delivered / m.needed).clamp(0.0, 1.0))
            .fold(1.0, f32::min)
    }

    /// 0..1 over materials then build time (readout).
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.supplied {
            0.5 + 0.5 * (1.0 - self.build_left_s / POWERHOUSE_BUILD_S).clamp(0.0, 1.0)
        } else {
            0.5 * self.delivered_ratio()
        }
    }
}

/// A paid refit waiting for stock. No works site and no haul until a needed material is on hand.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteUpgradeWait {
    pub id: u64,
    pub target: Entity,
    pub kind: SiteUpgradeKind,
    pub to_catalog: String,
    pub owner: OwnerId,
    pub at: Vec2,
    pub bill: Vec<WorksMaterial>,
    /// Missing hauled cargo, named for the card.
    pub shortage: String,
}

/// Called-off works that already received material: the drop stays so the material stays on site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteUpgradeLeftover {
    pub works_id: u64,
    pub at: Vec2,
    pub owner: OwnerId,
}

/// Save of waiting refits and works. Site identity is `ConstructionSite::site_id`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteUpgradeBook {
    pub waiting: Vec<SavedSiteUpgradeWait>,
    pub works: Vec<SavedSiteUpgradeWorks>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteUpgradeWait {
    pub site_id: u64,
    pub to_catalog: String,
    pub from_revision: u32,
    pub to_revision: u32,
    pub owner_slot: u8,
    pub at: [f32; 2],
    pub bill: Vec<WorksMaterial>,
    pub shortage: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteUpgradeWorks {
    pub site_id: u64,
    pub to_catalog: String,
    pub from_revision: u32,
    pub to_revision: u32,
    pub owner_slot: u8,
    pub at: [f32; 2],
    pub bill: Vec<WorksMaterial>,
    pub supplied: bool,
    pub build_left_s: f32,
}

/// Upgrades under way and the last refusal (readout). Sole writer: the systems in this module.
#[derive(Resource, Debug, Default, Clone)]
pub struct SiteUpgradeBook {
    pub works: BTreeMap<u64, SiteUpgradeWorks>,
    pub waiting: BTreeMap<u64, SiteUpgradeWait>,
    pub leftovers: Vec<SiteUpgradeLeftover>,
    next_id: u64,
    pub revision: u64,
    pub ordered_total: f32,
    /// Why the last request was refused (shown on the card), with its target.
    pub last_refusal: Option<(Entity, String)>,
}

impl SiteUpgradeBook {
    /// The upgrade under way on `site`, if any.
    #[must_use]
    pub fn for_site(&self, site: Entity) -> Option<&SiteUpgradeWorks> {
        self.works.values().find(|w| w.target == site)
    }

    /// A paid refit waiting for stock on `site`.
    #[must_use]
    pub fn waiting_for(&self, site: Entity) -> Option<&SiteUpgradeWait> {
        self.waiting.values().find(|w| w.target == site)
    }

    #[must_use]
    pub fn busy_on(&self, site: Entity) -> bool {
        self.for_site(site).is_some() || self.waiting_for(site).is_some()
    }
}

/// The hydro variant of a dam catalog row (`dam_embankment_v1` → `dam_embankment_hydro_v1`) when
/// the catalog has one.
#[must_use]
pub fn powerhouse_variant_id(catalog_id: &str, registry: &BuildingDefinitionRegistry) -> Option<String> {
    let base = catalog_id.strip_suffix("_v1")?;
    let id = format!("{base}_hydro_v1");
    registry.get(&id).filter(|d| d.site_archetype == SiteArchetype::Dam && dam_def_has_powerhouse(d)).map(|_| id)
}

/// Validation for a powerhouse retrofit: a built dam without one, of a type that has a hydro
/// variant, with no upgrade already under way. `Ok(variant catalog id)` or the refusal.
pub fn validate_powerhouse_upgrade(
    site: &ConstructionSite,
    dam: Option<&DamBody>,
    catalog_id: Option<&str>,
    busy: bool,
    registry: &BuildingDefinitionRegistry,
) -> Result<String, String> {
    let Some(dam) = dam.filter(|_| site.archetype == SiteArchetype::Dam) else {
        return Err("not a dam".into());
    };
    if dam.powerhouse {
        return Err("already has a powerhouse".into());
    }
    if busy {
        return Err("powerhouse already being built".into());
    }
    if !matches!(site.phase, SiteConstructionPhase::Operational | SiteConstructionPhase::Offline) {
        return Err("finish (or repair) the dam first".into());
    }
    if dam.integrity_01 < 0.85 {
        return Err("dam too damaged to take a powerhouse".into());
    }
    catalog_id
        .and_then(|id| powerhouse_variant_id(id, registry))
        .ok_or_else(|| "this dam type has no powerhouse option".into())
}

/// Material bill for the powerhouse: the cost difference between the dam and its hydro variant,
/// split like any site bill (`SiteResourceManifest::bill_for_construction_cost`).
#[must_use]
pub fn powerhouse_bill(from: &str, to: &str, registry: &BuildingDefinitionRegistry) -> Vec<WorksMaterial> {
    let cost = |id: &str| registry.get(id).map_or(0.0, |d| d.construction_cost as f32);
    let extra = (cost(to) - cost(from)).max(1.0) as u32;
    let m = crate::strategic::SiteResourceManifest::bill_for_construction_cost(extra);
    [
        ("Concrete", m.concrete_required),
        ("Steel", m.steel_required),
        ("Diesel", m.fuel_required),
        ("Machinery", m.machinery_required),
    ]
    .into_iter()
    .filter(|(_, q)| *q > 0.0)
    .map(|(cargo, needed)| WorksMaterial { cargo: cargo.into(), needed, delivered: 0.0 })
    .collect()
}

/// Player-facing bill + change preview for a cross-profile refit: the target's looks, power and
/// workers against the site's current profile, plus the material bill (`powerhouse_bill`, the
/// construction-cost difference with a minimum of 1). Doors and access are re-checked by the
/// refit validation, not previewed here.
pub fn refit_change_lines(
    from: &str,
    to_catalog: &str,
    to_revision: u32,
    registry: &BuildingDefinitionRegistry,
) -> Vec<String> {
    let from_def = registry.get(from);
    let to_def = registry.get(to_catalog);
    let from_name = from_def.map(|d| d.display_name.as_str()).unwrap_or(from);
    let to_name = to_def.map(|d| d.display_name.as_str()).unwrap_or(to_catalog);
    let mut lines = vec![format!("Refit · {from_name} → {to_name} (revision {to_revision})")];
    let (Some(from_def), Some(to_def)) = (from_def, to_def) else {
        return lines;
    };
    let from_power = from_def.power_consumption - from_def.power_generation;
    let to_power = to_def.power_consumption - to_def.power_generation;
    if (to_power - from_power).abs() > 1e-3 {
        lines.push(format!("Power {from_power:.0} → {to_power:.0} kW"));
    }
    if to_def.workers_required != from_def.workers_required {
        lines.push(format!("Workers {} → {}", from_def.workers_required, to_def.workers_required));
    }
    let bill = powerhouse_bill(from, to_catalog, registry);
    if bill.is_empty() {
        lines.push("Bill · no materials".into());
    } else {
        let items = bill.iter().map(|m| format!("{} {}", m.needed, m.cargo)).collect::<Vec<_>>().join(", ");
        lines.push(format!("Bill · {items}"));
    }
    lines
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SiteLookUpdate {
    pub revision: u32,
    pub blocked: Option<String>,
}

/// A resolved refit target: the newest `published` revision of a pinned site's variant and its
/// profile catalog id. Withdrawn and recalled revisions are never targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RefitTarget {
    /// Catalog id (`<definition_id>-p<k>`) the site becomes when the refit completes.
    pub to_catalog: String,
    /// Target published revision.
    pub to_revision: u32,
    /// True when the target pins the same simulation profile (a free look update, not works).
    pub same_profile: bool,
}

impl BuildingDefinitionRegistry {
    /// The newest published revision of the current variant as a refit target. `None` when the
    /// variant is unknown or the site is already on the newest published revision. Withdrawn and
    /// recalled rows are skipped, so they are never offered.
    pub(crate) fn site_refit_target(
        &self,
        catalog_id: &str,
        pin: &SitePackagePin,
    ) -> Option<RefitTarget> {
        let package = studio_package_id(catalog_id);
        let variant = self.variant_pins.get(package)?;
        let from = variant.revisions.iter().find(|r| r.revision == pin.package_revision)?;
        let to = variant.revisions.iter().filter(|r| r.status == "published").max_by_key(|r| r.revision)?;
        if to.revision <= from.revision {
            return None;
        }
        Some(RefitTarget {
            to_catalog: profile_id(package, to.profile),
            to_revision: to.revision,
            same_profile: from.profile == to.profile,
        })
    }

    /// The only in-place look update is the newest published revision of the current variant.
    pub(crate) fn site_look_update(
        &self,
        catalog_id: &str,
        pin: &SitePackagePin,
    ) -> Option<SiteLookUpdate> {
        let package = studio_package_id(catalog_id);
        let target = self.site_refit_target(catalog_id, pin)?;
        let from = self.variant_pins.get(package)?.revisions.iter().find(|r| r.revision == pin.package_revision)?;
        let current_profile = profile_id(package, from.profile);
        let blocked = if catalog_id != current_profile || !self.profile_defs.contains_key(catalog_id)
            || !self.profile_defs.contains_key(&target.to_catalog)
        {
            Some("Pinned simulation profile is unavailable".into())
        } else if !target.same_profile {
            Some("This revision requires a paid refit".into())
        } else {
            None
        };
        Some(SiteLookUpdate { revision: target.to_revision, blocked })
    }

    /// The newest published revision of `variant_id` as a cross-variant refit target. Withdrawn and
    /// recalled rows are skipped.
    fn newest_published_target(&self, variant_id: &str) -> Option<RefitTarget> {
        let pin = self.variant_pins.get(variant_id)?;
        let to = pin.revisions.iter().filter(|r| r.status == "published").max_by_key(|r| r.revision)?;
        Some(RefitTarget {
            to_catalog: profile_id(variant_id, to.profile),
            to_revision: to.revision,
            same_profile: false,
        })
    }

    /// Two variants occupy the same cells when their authored footprints are identical. A variant
    /// never changes footprint across revisions, so the bare-definition footprints are authoritative.
    fn same_occupied_cells(&self, a: &str, b: &str) -> bool {
        let (Some(x), Some(y)) = (self.get(a), self.get(b)) else {
            return false;
        };
        x.footprint.width == y.footprint.width
            && x.footprint.depth == y.footprint.depth
            && x.footprint.cells == y.footprint.cells
    }

    /// Every eligible cross-profile refit target for a pinned site, in deterministic order:
    /// the current variant's newer revision with a different profile, the retired variant's
    /// `replaced_by` successor, and same-role sibling variants with identical occupied cells.
    /// Withdrawn and recalled rows and different-footprint successors are never offered.
    pub(crate) fn site_refit_targets(
        &self,
        catalog_id: &str,
        pin: &SitePackagePin,
    ) -> Vec<RefitTarget> {
        let package = studio_package_id(catalog_id);
        let Some(current) = self.variant_pins.get(package) else {
            return Vec::new();
        };
        if !current.revisions.iter().any(|r| r.revision == pin.package_revision) {
            return Vec::new();
        }
        let mut targets: Vec<RefitTarget> = Vec::new();

        // 1. Newer published revision of the current variant when it pins a different profile.
        if let Some(same) = self.site_refit_target(catalog_id, pin) {
            if !same.same_profile {
                targets.push(same);
            }
        }

        // 2. The retired variant's explicit successor (`replaced_by`), when it fits the cells.
        if let Some(successor) = current.replaced_by.as_deref() {
            if successor != package && self.same_occupied_cells(package, successor) {
                if let Some(target) = self.newest_published_target(successor) {
                    targets.push(target);
                }
            }
        }

        // 3. Same-role sibling variants with identical occupied cells (excluding the successor,
        // which is already listed).
        if let Some(base) = studio_variant_base_id(package) {
            for id in self.variant_pins.keys() {
                if id == package || studio_variant_base_id(id) != Some(base) {
                    continue;
                }
                if Some(id.as_str()) == current.replaced_by.as_deref() {
                    continue;
                }
                if !self.same_occupied_cells(package, id) {
                    continue;
                }
                if let Some(target) = self.newest_published_target(id) {
                    targets.push(target);
                }
            }
        }

        targets.sort_by(|a, b| a.to_catalog.cmp(&b.to_catalog).then_with(|| a.to_revision.cmp(&b.to_revision)));
        targets.dedup_by(|a, b| a.to_catalog == b.to_catalog && a.to_revision == b.to_revision);
        targets
    }
}

/// Verify the invariant promised by same-profile publishing before changing the live art pin.
/// The registry currently folds numbers into the profile definition but does not retain frontage.
/// Read the two immutable profiles on command and fail closed on legacy or incomplete data.
fn verify_look_update_profiles(
    catalog_id: &str,
    from: u32,
    to: u32,
) -> Result<(), String> {
    let package = studio_package_id(catalog_id);
    let folder = std::path::Path::new("assets/buildings/studio").join(package);
    if !package.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !package.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
    {
        return Err("Studio package ID is invalid".into());
    }
    let read = |revision| {
        let path = folder.join(format!("rev_{revision}")).join("sim_profile.json");
        let profile = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        verified_look_profile(profile).ok_or_else(|| format!("Revision {revision} has no verified frontage"))
    };
    compare_look_profiles(read(from)?, read(to)?)
}

fn verified_look_profile(profile: Option<serde_json::Value>) -> Option<serde_json::Value> {
    let profile = profile?;
    if profile.get("schema")?.as_str()? != "sim_profile_v1" {
        return None;
    }
    super::studio_entrance::DoorLayout::parse(profile.get("frontage")?.clone()).ok()?;
    Some(profile)
}

fn compare_look_profiles(from: serde_json::Value, to: serde_json::Value) -> Result<(), String> {
    if from.get("frontage") != to.get("frontage") {
        return Err("Doors or access reservations change and require a paid refit".into());
    }
    if from != to {
        return Err("Simulation inputs change and require a paid refit".into());
    }
    Ok(())
}

/// The placed footprint must still equal the target's authored cells. `current_catalog_id` is the
/// site's pinned profile (identity is unchanged until the refit completes); `target_catalog_id` is
/// the profile whose footprint the placed cells must reproduce. A variant never changes footprint
/// across revisions, and a refit to a different footprint is refused here.
fn verify_placed_footprint(
    footprint: &SiteFootprint,
    planned: &PlannedSite,
    current_catalog_id: &str,
    target_catalog_id: &str,
    registry: &BuildingDefinitionRegistry,
) -> Result<(), String> {
    let definition = registry.get(target_catalog_id).ok_or("Refit target profile is unavailable")?;
    if planned.catalog_id.as_deref() != Some(current_catalog_id)
        || footprint.layer != planned.layer
        || footprint.tiles.is_empty()
    {
        return Err("The placed footprint does not match the pinned site".into());
    }
    if let Some(error) = super::preview_commit_guard::footprint_mask_mismatch(
        planned.origin, planned.footprint, Some(&definition.footprint),
        planned.rotation_quarter_turns(), planned.placement.as_ref(),
    ) {
        return Err(error);
    }
    let expected = super::parametric_placement_snapshot(
        &definition.footprint,
        definition.family,
        planned.origin,
        planned.rotation_quarter_turns(),
        planned.placement.as_ref().is_some_and(|p| p.mirror_x),
        None,
    );
    let expected: HashSet<_> = expected.weights.into_iter().map(|(tile, _)| tile).collect();
    let actual: HashSet<_> = footprint.tiles.iter().copied().collect();
    if actual != expected || actual.len() != footprint.tiles.len() {
        return Err("The revision does not fit the site's occupied cells".into());
    }
    Ok(())
}

fn validate_look_update(
    site: &ConstructionSite,
    footprint: &SiteFootprint,
    planned: &PlannedSite,
    catalog_id: &str,
    pin: &SitePackagePin,
    registry: &BuildingDefinitionRegistry,
    kind: SiteUpgradeKind,
) -> Result<u32, String> {
    let SiteUpgradeKind::LookUpdate { from_revision, to_revision } = kind else {
        return Err("Look update required".into());
    };
    if !site.phase.is_built() {
        return Err("Finish building this site before updating its look".into());
    }
    if pin.package_revision != from_revision {
        return Err("The site's pinned revision has changed".into());
    }
    let update = registry.site_look_update(catalog_id, pin).ok_or("No published update is available")?;
    if update.revision != to_revision {
        return Err("The published revision has changed".into());
    }
    if let Some(reason) = update.blocked {
        return Err(reason);
    }
    verify_placed_footprint(footprint, planned, catalog_id, catalog_id, registry)?;
    verify_look_update_profiles(catalog_id, from_revision, to_revision)?;
    Ok(to_revision)
}

/// Validation for a cross-profile refit: a built site whose pinned revision can move to a newer
/// published revision with a different simulation profile, a sibling variant, or the retired
/// variant's replacement successor — always on a footprint whose cells still match the target. On
/// success returns the resolved target (profile catalog id + revision); any refusal is atomic (the
/// caller leaves the site, its pin and its reservations untouched).
fn validate_refit(
    site: &ConstructionSite,
    footprint: &SiteFootprint,
    planned: &PlannedSite,
    catalog_id: &str,
    pin: &SitePackagePin,
    registry: &BuildingDefinitionRegistry,
    kind: SiteUpgradeKind,
    to_catalog: Option<&str>,
) -> Result<RefitTarget, String> {
    let SiteUpgradeKind::Refit { from_revision, to_revision } = kind else {
        return Err("Refit required".into());
    };
    if !site.phase.is_built() {
        return Err("Finish building this site before refitting it".into());
    }
    if pin.package_revision != from_revision {
        return Err("The site's pinned revision has changed".into());
    }
    let target = registry
        .site_refit_targets(catalog_id, pin)
        .into_iter()
        .find(|t| t.to_revision == to_revision && to_catalog.map_or(true, |c| c == t.to_catalog.as_str()))
        .ok_or("No refit target is available")?;
    if target.same_profile {
        return Err("This revision is a free look update, not a paid refit".into());
    }
    if !registry.profile_defs.contains_key(&target.to_catalog) {
        return Err("Pinned simulation profile is unavailable".into());
    }
    verify_placed_footprint(footprint, planned, catalog_id, &target.to_catalog, registry)?;
    Ok(target)
}

/// Units of `cargo` the owner holds that no open works still wait for.
fn owner_free_stock(snap: &LogisticsOrdersSnapshot, works: &BTreeMap<u64, SiteUpgradeWorks>, owner: OwnerId, cargo: &str) -> f32 {
    let works_sites: Vec<SiteId> = works.values().filter_map(|w| w.site).collect();
    let open = |w: &&SiteUpgradeWorks| w.owner == owner && !w.supplied;
    let owed: f32 = works
        .values()
        .filter(open)
        .flat_map(|w| &w.bill)
        .filter(|m| m.cargo.eq_ignore_ascii_case(cargo))
        .map(|m| (m.needed - m.delivered).max(0.0))
        .sum();
    // Loads already on the road to works are no longer in a depot, nor still to be taken from one.
    let on_the_way: u32 = snap
        .vehicles
        .iter()
        .filter(|v| v.owner == owner && v.cargo.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(cargo)))
        .filter(|v| snap.orders.iter().any(|o| Some(o.id) == v.order && works_sites.contains(&o.sink)))
        .map(|v| v.load)
        .sum();
    let held: u32 = snap
        .sites
        .iter()
        .filter(|s| s.owner == owner && !works_sites.contains(&s.id))
        .flat_map(|s| s.stock.iter())
        .filter(|row| row.cargo.eq_ignore_ascii_case(cargo))
        .map(|row| row.on_hand)
        .sum();
    held as f32 - (owed - on_the_way as f32).max(0.0)
}

fn hauled_shortage(
    snap: &LogisticsOrdersSnapshot,
    works: &BTreeMap<u64, SiteUpgradeWorks>,
    owner: OwnerId,
    bill: &[WorksMaterial],
) -> Option<String> {
    let missing: Vec<&str> = bill
        .iter()
        .filter(|m| m.needed > 0.0 && !is_local_works_cargo(&m.cargo) && owner_free_stock(snap, works, owner, &m.cargo) < 1.0)
        .map(|m| m.cargo.as_str())
        .collect();
    let hauled = bill.iter().any(|m| m.needed > 0.0 && !is_local_works_cargo(&m.cargo));
    if hauled && missing.len() == bill.iter().filter(|m| m.needed > 0.0 && !is_local_works_cargo(&m.cargo)).count() {
        Some(format!("waiting for {}", missing.join(", ")))
    } else {
        None
    }
}

fn open_refit_works(book: &mut SiteUpgradeBook, wait: SiteUpgradeWait) {
    book.works.insert(
        wait.id,
        SiteUpgradeWorks {
            id: wait.id,
            target: wait.target,
            kind: wait.kind,
            to_catalog: wait.to_catalog,
            owner: wait.owner,
            at: wait.at,
            bill: wait.bill,
            last_source: None,
            site: None,
            supplied: false,
            build_left_s: POWERHOUSE_BUILD_S,
        },
    );
}

/// Bills a paid order to `wait.to_catalog`: works at once when its owner holds any of the material,
/// else a place in the queue.
fn order_paid_works(book: &mut SiteUpgradeBook, wait: SiteUpgradeWait, snapshot: Option<&LogisticsOrdersSnapshot>) {
    match snapshot.and_then(|s| hauled_shortage(s, &book.works, wait.owner, &wait.bill)) {
        Some(shortage) => _ = book.waiting.insert(wait.id, SiteUpgradeWait { shortage, ..wait }),
        None => open_refit_works(book, wait),
    }
    book.last_refusal = None;
}

fn footprint_middle(footprint: &SiteFootprint) -> Vec2 {
    let sum: Vec2 = footprint.tiles.iter().map(|t| t.as_vec2() + Vec2::splat(0.5)).sum();
    sum / footprint.tiles.len().max(1) as f32
}

fn cancel_refit(book: &mut SiteUpgradeBook, site: Entity) {
    if let Some(id) = book.waiting.iter().find(|(_, w)| w.target == site).map(|(id, _)| *id) {
        book.waiting.remove(&id);
        book.revision = book.revision.wrapping_add(1);
        return;
    }
    let Some(id) = book.works.iter().find(|(_, w)| w.target == site && is_paid_order(w.kind)).map(|(id, _)| *id) else {
        return;
    };
    let works = book.works.remove(&id).expect("found");
    let delivered = works.bill.iter().any(|m| m.delivered > 0.0 && !is_local_works_cargo(&m.cargo));
    if delivered {
        book.leftovers.push(SiteUpgradeLeftover { works_id: works.id, at: works.at, owner: works.owner });
    }
    book.revision = book.revision.wrapping_add(1);
}

/// Drain upgrade intents. A verified look update writes the art pin; a cross-profile refit waits
/// when stock is empty and otherwise opens a works order. A powerhouse still opens works at once.
pub fn execute_site_upgrade_requests_system(
    mut queue: ResMut<SiteUpgradeQueue>,
    mut book: ResMut<SiteUpgradeBook>,
    additions: Option<Res<crate::construction::SiteAdditionBook>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut sites: Query<(
        &ConstructionSite,
        &SiteFootprint,
        Option<&DamBody>,
        Option<&BuildingDefinitionRef>,
        Option<&PlannedSite>,
        Option<&mut SitePackagePin>,
    )>,
    owners: Query<&FactionSlot>,
) {
    for site in std::mem::take(&mut queue.cancel) {
        cancel_refit(&mut book, site);
    }
    if queue.requests.is_empty() {
        return;
    }
    let Some(registry) = registry else {
        return;
    };
    for req in std::mem::take(&mut queue.requests) {
        let Ok((site, fp, dam, def_ref, planned, pin)) = sites.get_mut(req.site) else {
            book.last_refusal = Some((req.site, "site is gone".into()));
            book.revision = book.revision.wrapping_add(1);
            continue;
        };
        let from = def_ref.map(|d| d.catalog_id.as_str());
        let busy = book.busy_on(req.site)
            || additions.as_ref().is_some_and(|book| book.busy_on(req.site));
        if matches!(req.kind, SiteUpgradeKind::LookUpdate { .. }) {
            let outcome = match (from, planned, pin) {
                _ if busy => Err("Site works are already under way".into()),
                _ if owners.get(site.owner).map_or(0, |slot| slot.0) != req.owner_slot =>
                    Err("Site belongs to another faction".into()),
                (Some(id), Some(planned), Some(mut pin)) => {
                    validate_look_update(site, fp, planned, id, &pin, &registry, req.kind)
                        .map(|revision| pin.package_revision = revision)
                }
                _ => Err("Site has no pinned Studio profile".into()),
            };
            book.last_refusal = outcome.err().map(|why| (req.site, why));
            book.revision = book.revision.wrapping_add(1);
            continue;
        }
        if matches!(req.kind, SiteUpgradeKind::Refit { .. }) {
            match (from, planned, pin) {
                (_, _, _) if busy =>
                    book.last_refusal = Some((req.site, "Site works are already under way".into())),
                (_, _, _) if owners.get(site.owner).map_or(0, |slot| slot.0) != req.owner_slot =>
                    book.last_refusal = Some((req.site, "Site belongs to another faction".into())),
                (Some(id), Some(planned), Some(pin)) => {
                    match validate_refit(site, fp, planned, id, &pin, &registry, req.kind, req.to_catalog.as_deref()) {
                        Err(why) => book.last_refusal = Some((req.site, why)),
                        Ok(target) => {
                            let at = footprint_middle(fp);
                            let works_id = book.next_id;
                            book.next_id += 1;
                            let bill = powerhouse_bill(id, &target.to_catalog, &registry);
                            let wait = SiteUpgradeWait {
                                id: works_id,
                                target: req.site,
                                kind: req.kind,
                                to_catalog: target.to_catalog,
                                owner: OwnerId(req.owner_slot),
                                at,
                                bill,
                                shortage: String::new(),
                            };
                            order_paid_works(&mut book, wait, snapshot.as_deref().map(|s| &s.0));
                        }
                    }
                }
                _ => book.last_refusal = Some((req.site, "Site has no pinned Studio profile".into())),
            }
            book.revision = book.revision.wrapping_add(1);
            continue;
        }
        if req.kind == SiteUpgradeKind::DepotSize {
            if let (false, Some(from), Some(to_catalog)) = (busy, from, req.to_catalog) {
                let id = book.next_id;
                book.next_id += 1;
                let bill = powerhouse_bill(from, &to_catalog, &registry);
                let (owner, at) = (OwnerId(req.owner_slot), footprint_middle(fp));
                let wait = SiteUpgradeWait { id, target: req.site, kind: req.kind, to_catalog, owner, at, bill, shortage: String::new() };
                order_paid_works(&mut book, wait, snapshot.as_deref().map(|s| &s.0));
            } else {
                book.last_refusal = Some((req.site, "Site works are already under way".into()));
            }
            book.revision = book.revision.wrapping_add(1);
            continue;
        }
        match validate_powerhouse_upgrade(site, dam, from, busy, &registry) {
            Err(why) => book.last_refusal = Some((req.site, why)),
            Ok(to) => {
                let tiles = dam_powerhouse_tiles(&fp.tiles, dam.map_or(IVec2::NEG_Y, |d| d.downstream));
                let at = if tiles.is_empty() {
                    Vec2::ZERO
                } else {
                    tiles.iter().map(|t| t.as_vec2() + Vec2::splat(0.5)).sum::<Vec2>() / tiles.len() as f32
                };
                let id = book.next_id;
                book.next_id += 1;
                let bill = powerhouse_bill(from.unwrap_or_default(), &to, &registry);
                book.works.insert(
                    id,
                    SiteUpgradeWorks {
                        id,
                        target: req.site,
                        kind: req.kind,
                        to_catalog: to,
                        owner: OwnerId(req.owner_slot),
                        at,
                        bill,
                        last_source: None,
                        site: None,
                        supplied: false,
                        build_left_s: POWERHOUSE_BUILD_S,
                    },
                );
                book.last_refusal = None;
            }
        }
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Order-sim endpoint of one upgrade's works (where its material is unloaded).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteUpgradeWorksSite {
    pub works_id: u64,
}

/// Works-site display name per upgrade kind (readout for the logistics list).
fn works_site_name(w: &SiteUpgradeWorks) -> String {
    match w.kind {
        SiteUpgradeKind::Powerhouse => format!("Powerhouse works {}", w.id),
        SiteUpgradeKind::Refit { .. } => format!("Refit works {}", w.id),
        SiteUpgradeKind::DepotSize => format!("Depot extension works {}", w.id),
        SiteUpgradeKind::LookUpdate { .. } => format!("Site upgrade works {}", w.id),
    }
}

/// One works site per upgrade still taking material; despawned once supplied or dropped.
pub fn sync_site_upgrade_works_sites_system(
    mut commands: Commands,
    book: Res<SiteUpgradeBook>,
    sites: Query<(Entity, &SiteUpgradeWorksSite)>,
) {
    if !book.is_changed() {
        return;
    }
    let mut have = Vec::new();
    for (entity, s) in &sites {
        match book.works.get(&s.works_id) {
            Some(w) if !w.supplied => have.push(s.works_id),
            _ if book.leftovers.iter().any(|l| l.works_id == s.works_id) => have.push(s.works_id),
            _ => commands.entity(entity).despawn(),
        }
    }
    for leftover in book.leftovers.iter().filter(|l| !have.contains(&l.works_id)) {
        let at_m = leftover.at * TILE_METRES_GAMEPLAY;
        let name = format!("Refit works {}", leftover.works_id);
        commands.spawn((
            Name::new(name.clone()),
            SiteUpgradeWorksSite { works_id: leftover.works_id },
            LogisticsOrderSite {
                name,
                owner: leftover.owner,
                role: SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
    }
    for w in book.works.values().filter(|w| !w.supplied && !have.contains(&w.id)) {
        let at_m = w.at * TILE_METRES_GAMEPLAY;
        let name = works_site_name(w);
        commands.spawn((
            Name::new(name.clone()),
            SiteUpgradeWorksSite { works_id: w.id },
            LogisticsOrderSite {
                name,
                owner: w.owner,
                role: SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
    }
}

/// Book deliveries and send runs for each upgrade still short (shared works kernel).
pub fn supply_site_upgrade_works_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<SiteUpgradeBook>,
    sites: Query<(&SiteUpgradeWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<HashMap<(SiteId, String), u32>>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else {
        return;
    };
    if snapshot.is_changed() {
        asked.clear();
    }
    if clock.due == 0 {
        return;
    }
    // One by one: what the first takes is not there for the next.
    let queued: Vec<u64> = book.waiting.keys().copied().collect();
    for id in queued {
        let wait = &book.waiting[&id];
        if hauled_shortage(&snapshot.0, &book.works, wait.owner, &wait.bill).is_some() {
            continue;
        }
        if let Some(wait) = book.waiting.remove(&id) {
            open_refit_works(&mut book, wait);
            book.revision = book.revision.wrapping_add(1);
        }
    }
    if book.works.values().all(|w| w.supplied) {
        return;
    }
    let site_of: BTreeMap<u64, SiteId> = sites.iter().map(|(w, id)| (w.works_id, id.0)).collect();
    let works_sites: Vec<SiteId> = site_of.values().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    let (mut ordered, mut changed) = (0.0, false);
    for w in book.works.values_mut().filter(|w| !w.supplied) {
        let Some(&site) = site_of.get(&w.id) else {
            continue;
        };
        if w.site != Some(site) {
            w.site = Some(site);
            changed = true;
        }
        let row = WorksBillRow { owner: w.owner, mid: w.at, bill: &mut w.bill, last_source: &mut w.last_source, closed: &mut w.supplied };
        let (c, o) = supply_works_bill(row, site, &mut pass);
        changed |= c;
        ordered += o;
    }
    if changed {
        book.ordered_total += ordered;
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Execute: once supplied and built, the dam becomes its hydro variant — `DamBody::powerhouse`
/// set, catalog row swapped, facility re-activated (power plant + grid node); a refit swaps the
/// site's pinned profile definition id and revision and re-activates the facility. Drops works whose
/// site is gone.
pub fn complete_site_upgrades_system(
    mut commands: Commands,
    clock: Res<SimStepClock>,
    mut book: ResMut<SiteUpgradeBook>,
    mut dams: Query<(&mut DamBody, &mut BuildingDefinitionRef, &mut PlannedSite)>,
    mut refits: Query<
        (&mut BuildingDefinitionRef, &mut PlannedSite, &mut SitePackagePin),
        Without<DamBody>,
    >,
    depots: Query<&BuildingDefinitionRef, (Without<DamBody>, Without<SitePackagePin>)>,
) {
    if book.works.is_empty() {
        return;
    }
    let dt_s = clock.step_micros.saturating_mul(u64::from(clock.due)) as f32 * 1e-6;
    let mut done = Vec::new();
    for w in book.works.values_mut() {
        match w.kind {
            SiteUpgradeKind::Powerhouse => {
                let Ok((mut body, mut def_ref, mut planned)) = dams.get_mut(w.target) else {
                    done.push(w.id);
                    continue;
                };
                if !w.supplied || dt_s <= 0.0 {
                    continue;
                }
                w.build_left_s -= dt_s;
                if w.build_left_s > 0.0 {
                    continue;
                }
                body.powerhouse = true;
                body.powerhouse_integrity_01 = 1.0;
                body.powerhouse_causes = Default::default();
                def_ref.catalog_id.clone_from(&w.to_catalog);
                planned.catalog_id = Some(w.to_catalog.clone());
                // Re-run facility activation with the hydro row (PowerPlant + utility connection).
                commands.entity(w.target).remove::<IndustrialFacilityActivated>();
                done.push(w.id);
            }
            SiteUpgradeKind::Refit { to_revision, .. } => {
                let Ok((mut def_ref, mut planned, mut pin)) = refits.get_mut(w.target) else {
                    done.push(w.id);
                    continue;
                };
                if !w.supplied || dt_s <= 0.0 {
                    continue;
                }
                w.build_left_s -= dt_s;
                if w.build_left_s > 0.0 {
                    continue;
                }
                def_ref.catalog_id.clone_from(&w.to_catalog);
                planned.catalog_id = Some(w.to_catalog.clone());
                pin.package_revision = to_revision;
                // Re-run facility activation with the new profile's power / workers / storage.
                commands.entity(w.target).remove::<IndustrialFacilityActivated>();
                done.push(w.id);
            }
            SiteUpgradeKind::DepotSize => match depots.get(w.target) {
                // `depot_grow` has laid the larger plot, or the depot is gone.
                Ok(def_ref) if def_ref.catalog_id == w.to_catalog => done.push(w.id),
                Err(_) => done.push(w.id),
                Ok(_) if w.supplied => w.build_left_s = (w.build_left_s - dt_s).max(0.0),
                Ok(_) => {}
            },
            SiteUpgradeKind::LookUpdate { .. } => {
                // A look update never opens works; drop any stray row defensively.
                done.push(w.id);
            }
        }
    }
    if !done.is_empty() || dt_s > 0.0 {
        for id in done {
            book.works.remove(&id);
        }
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Orders with a bill that the player can remove and a save keeps.
fn is_paid_order(kind: SiteUpgradeKind) -> bool {
    matches!(kind, SiteUpgradeKind::Refit { .. } | SiteUpgradeKind::DepotSize)
}

fn saved_kind(to_catalog: &str, from_revision: u32, to_revision: u32) -> SiteUpgradeKind {
    if DepotSize::of_catalog(to_catalog).is_some() {
        SiteUpgradeKind::DepotSize
    } else {
        SiteUpgradeKind::Refit { from_revision, to_revision }
    }
}

fn refit_revisions(kind: SiteUpgradeKind) -> (u32, u32) {
    match kind {
        SiteUpgradeKind::Refit { from_revision, to_revision } => (from_revision, to_revision),
        _ => (0, 0),
    }
}

/// Capture waiting refits and works. Sole writer stays this module; the save overlay reads the copy.
#[must_use]
pub fn site_upgrade_book_to_save(book: &SiteUpgradeBook, site_id_of: impl Fn(Entity) -> Option<u64>) -> SavedSiteUpgradeBook {
    let mut saved = SavedSiteUpgradeBook::default();
    for wait in book.waiting.values() {
        let Some(site_id) = site_id_of(wait.target) else { continue };
        let (from_revision, to_revision) = refit_revisions(wait.kind);
        saved.waiting.push(SavedSiteUpgradeWait {
            site_id,
            to_catalog: wait.to_catalog.clone(),
            from_revision,
            to_revision,
            owner_slot: wait.owner.0,
            at: wait.at.to_array(),
            bill: wait.bill.clone(),
            shortage: wait.shortage.clone(),
        });
    }
    for works in book.works.values().filter(|w| is_paid_order(w.kind)) {
        let Some(site_id) = site_id_of(works.target) else { continue };
        let (from_revision, to_revision) = refit_revisions(works.kind);
        saved.works.push(SavedSiteUpgradeWorks {
            site_id,
            to_catalog: works.to_catalog.clone(),
            from_revision,
            to_revision,
            owner_slot: works.owner.0,
            at: works.at.to_array(),
            bill: works.bill.clone(),
            supplied: works.supplied,
            build_left_s: works.build_left_s,
        });
    }
    saved
}

/// Put a saved queue back. The book stays the only writer.
pub fn restore_site_upgrade_book(
    book: &mut SiteUpgradeBook,
    saved: &SavedSiteUpgradeBook,
    entity_of: impl Fn(u64) -> Option<Entity>,
) {
    book.waiting.clear();
    book.works.retain(|_, w| !is_paid_order(w.kind));
    for row in &saved.waiting {
        let Some(target) = entity_of(row.site_id) else { continue };
        let id = book.next_id;
        book.next_id += 1;
        book.waiting.insert(
            id,
            SiteUpgradeWait {
                id,
                target,
                kind: saved_kind(&row.to_catalog, row.from_revision, row.to_revision),
                to_catalog: row.to_catalog.clone(),
                owner: OwnerId(row.owner_slot),
                at: Vec2::from_array(row.at),
                bill: row.bill.clone(),
                shortage: row.shortage.clone(),
            },
        );
    }
    for row in &saved.works {
        let Some(target) = entity_of(row.site_id) else { continue };
        let id = book.next_id;
        book.next_id += 1;
        book.works.insert(
            id,
            SiteUpgradeWorks {
                id,
                target,
                kind: saved_kind(&row.to_catalog, row.from_revision, row.to_revision),
                to_catalog: row.to_catalog.clone(),
                owner: OwnerId(row.owner_slot),
                at: Vec2::from_array(row.at),
                bill: row.bill.clone(),
                last_source: None,
                site: None,
                supplied: row.supplied,
                build_left_s: row.build_left_s,
            },
        );
    }
    book.revision = book.revision.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::{VariantPin, VariantRevision};
    use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};

    fn operational_dam() -> ConstructionSite {
        ConstructionSite {
            site_id: 1,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    fn look_registry() -> BuildingDefinitionRegistry {
        use crate::construction::build_commit::tests::{hollow_wide, registry_with};
        let mut registry = registry_with("test.look-p1", hollow_wide());
        let def = registry.by_id.remove("test.look-p1").unwrap();
        registry.profile_defs.insert(def.id.clone(), def);
        let row = |revision, profile, status: &str| VariantRevision {
            revision,
            profile,
            status: status.into(),
            reason: None,
            fix_revision: None,
        };
        registry.variant_pins.insert("test.look".into(), VariantPin {
            live_profile_id: "test.look-p1".into(),
            live_revision: 2,
            revisions: vec![
                row(1, 1, "published"),
                row(2, 1, "published"),
                row(3, 1, "withdrawn"),
                row(4, 1, "recalled"),
            ],
            replaced_by: None,
        });
        registry
    }

    fn look_pin() -> SitePackagePin {
        SitePackagePin { package_revision: 1, recall_from: None, recall_reason: None }
    }

    fn refit_registry() -> BuildingDefinitionRegistry {
        use crate::construction::build_commit::tests::registry_with;
        let matrix = crate::construction::FootprintMatrix::from_size(2, 2, true);
        let mut registry = registry_with("test.refit", matrix);
        let base = registry.by_id.remove("test.refit").unwrap();
        let mut p1 = base.clone();
        p1.id = "test.refit-p1".into();
        p1.power_consumption = 40.0;
        p1.power_generation = 0.0;
        p1.workers_required = 5;
        p1.construction_cost = 400;
        registry.profile_defs.insert(p1.id.clone(), p1);
        let mut p2 = base.clone();
        p2.id = "test.refit-p2".into();
        p2.power_consumption = 60.0;
        p2.power_generation = 0.0;
        p2.workers_required = 8;
        p2.construction_cost = 500;
        registry.profile_defs.insert(p2.id.clone(), p2);
        let row = |revision, profile, status: &str| VariantRevision {
            revision,
            profile,
            status: status.into(),
            reason: None,
            fix_revision: None,
        };
        registry.variant_pins.insert("test.refit".into(), VariantPin {
            live_profile_id: "test.refit-p2".into(),
            live_revision: 2,
            revisions: vec![
                row(1, 1, "published"),
                row(2, 2, "published"),
            ],
            replaced_by: None,
        });
        registry
    }

    /// The current variant `test.refit` plus a same-role sibling `test.sibling` with identical
    /// occupied cells, so sibling/successor refit targets can be exercised.
    fn sibling_registry() -> BuildingDefinitionRegistry {
        use crate::construction::build_commit::tests::registry_with;
        let matrix = crate::construction::FootprintMatrix::from_size(2, 2, true);
        let mut registry = registry_with("test.refit", matrix);
        let base = registry.by_id.remove("test.refit").unwrap();
        let row = |revision, profile, status: &str| VariantRevision {
            revision,
            profile,
            status: status.into(),
            reason: None,
            fix_revision: None,
        };
        let mut p1 = base.clone();
        p1.id = "test.refit-p1".into();
        p1.power_consumption = 40.0;
        p1.power_generation = 0.0;
        p1.construction_cost = 400;
        registry.profile_defs.insert(p1.id.clone(), p1);
        let mut p2 = base.clone();
        p2.id = "test.refit-p2".into();
        p2.power_consumption = 60.0;
        p2.power_generation = 0.0;
        p2.construction_cost = 500;
        registry.profile_defs.insert(p2.id.clone(), p2);
        // Keep a bare definition for the current variant so its footprint resolves for the
        // identical-occupied-cells comparison.
        let mut bare = base.clone();
        bare.id = "test.refit".into();
        registry.by_id.insert(bare.id.clone(), bare);
        registry.variant_pins.insert("test.refit".into(), VariantPin {
            live_profile_id: "test.refit-p2".into(),
            live_revision: 2,
            revisions: vec![row(1, 1, "published"), row(2, 2, "published")],
            replaced_by: None,
        });
        // A sibling of the same role with the identical footprint.
        let mut sibling = base.clone();
        sibling.id = "test.sibling-p1".into();
        sibling.base_catalog_id = "test".into();
        sibling.power_consumption = 70.0;
        sibling.power_generation = 0.0;
        sibling.construction_cost = 600;
        registry.profile_defs.insert(sibling.id.clone(), sibling.clone());
        let mut sibling_bare = sibling.clone();
        sibling_bare.id = "test.sibling".into();
        registry.by_id.insert(sibling_bare.id.clone(), sibling_bare);
        registry.variant_pins.insert("test.sibling".into(), VariantPin {
            live_profile_id: "test.sibling-p1".into(),
            live_revision: 1,
            revisions: vec![row(1, 1, "published")],
            replaced_by: None,
        });
        registry
    }

    fn matching_placed(def: &crate::construction::BuildingDefinition) -> (SiteFootprint, PlannedSite) {
        let origin = crate::strategic::BuildSiteTile { x: 0, z: 0 };
        let tiles: Vec<IVec2> = super::super::parametric_placement_snapshot(
            &def.footprint, def.family, origin, 0, false, None,
        ).weights.into_iter().map(|(tile, _)| tile).collect();
        let footprint = SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface };
        let planned = PlannedSite {
            site_id: crate::strategic::SiteId(1),
            origin,
            footprint: crate::strategic::FootprintTiles { width: def.footprint.width, depth: def.footprint.depth },
            archetype: SiteArchetype::Factory,
            layer: crate::strategic::LayerType::Surface,
            catalog_id: Some(def.id.clone()),
            placement: None,
        };
        (footprint, planned)
    }

    fn site_upgrade_app(registry: BuildingDefinitionRegistry) -> App {
        let mut app = App::new();
        app.init_resource::<SiteUpgradeBook>()
            .init_resource::<SiteUpgradeQueue>()
            .insert_resource(registry)
            .insert_resource(SimStepClock::default())
            .add_systems(Update, (execute_site_upgrade_requests_system, complete_site_upgrades_system).chain());
        app
    }

    fn spawn_pinned_site(
        app: &mut App,
        catalog_id: &str,
        revision: u32,
        footprint: SiteFootprint,
        planned: PlannedSite,
    ) -> Entity {
        app.world_mut().spawn((
            ConstructionSite {
                site_id: 1,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            footprint,
            BuildingDefinitionRef { catalog_id: catalog_id.into() },
            planned,
            SitePackagePin { package_revision: revision, recall_from: None, recall_reason: None },
            IndustrialFacilityActivated,
        )).id()
    }

    #[test]
    fn look_update_only_offers_the_newest_published_target() {
        let mut registry = look_registry();
        let pin = look_pin();
        assert_eq!(registry.site_look_update("test.look-p1", &pin), Some(SiteLookUpdate {
            revision: 2, blocked: None,
        }));
        let mut variant = registry.variant_pins.remove("test.look").unwrap();
        variant.revisions[1].profile = 2;
        registry.variant_pins.insert("test.look".into(), variant);
        assert!(registry.site_look_update("test.look-p1", &pin).unwrap().blocked.is_some());
    }

    #[test]
    fn look_update_refuses_a_hole_shift_and_preserves_the_pin() {
        let registry = look_registry();
        let pin = look_pin();
        let site = ConstructionSite { archetype: SiteArchetype::Factory, ..operational_dam() };
        let planned = PlannedSite {
            site_id: crate::strategic::SiteId(1),
            origin: crate::strategic::BuildSiteTile { x: 0, z: 0 },
            footprint: crate::strategic::FootprintTiles { width: 4, depth: 3 },
            archetype: site.archetype,
            layer: crate::strategic::LayerType::Surface,
            catalog_id: Some("test.look-p1".into()),
            placement: None,
        };
        let def = &registry.profile_defs["test.look-p1"];
        let mut tiles = super::super::parametric_placement_snapshot(
            &def.footprint, def.family, planned.origin, 0, false, None,
        ).weights.into_iter().map(|(tile, _)| tile).collect::<Vec<_>>();
        tiles[0] = IVec2::new(1, 1);
        let footprint = SiteFootprint { tiles, layer: planned.layer };
        let kind = SiteUpgradeKind::LookUpdate { from_revision: 1, to_revision: 2 };
        let error = validate_look_update(&site, &footprint, &planned, "test.look-p1", &pin, &registry, kind)
            .unwrap_err();
        assert!(error.contains("occupied cells"));
        assert_eq!(pin, look_pin());
    }

    #[test]
    fn same_profile_refit_is_free_and_cross_profile_is_paid() {
        let registry = look_registry();
        let pin = look_pin();
        let target = registry.site_refit_target("test.look-p1", &pin).unwrap();
        assert!(target.same_profile, "same profile -> free look update");
        assert_eq!(target.to_catalog, "test.look-p1", "same profile keeps the same definition id");
        assert_eq!(target.to_revision, 2, "withdrawn and recalled revisions are skipped");
        assert_eq!(registry.site_look_update("test.look-p1", &pin).unwrap().blocked, None, "free, not blocked");

        let registry = refit_registry();
        let target = registry.site_refit_target("test.refit-p1", &pin).unwrap();
        assert!(!target.same_profile, "different profile -> paid works order");
        assert_eq!(target.to_catalog, "test.refit-p2");
        assert_eq!(
            registry.site_look_update("test.refit-p1", &pin).unwrap().blocked.as_deref(),
            Some("This revision requires a paid refit"),
        );
    }

    #[test]
    fn cross_profile_refit_opens_a_paid_works_order_and_swaps_the_profile() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.step_micros = 1_000_000;
            clock.due = 1;
        }
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision: 1, to_revision: 2 },
            to_catalog: Some("test.refit-p2".into()),
        });
        app.update();

        let works_id = {
            let w = app.world();
            let works = w.resource::<SiteUpgradeBook>().for_site(site).expect("a works order opens");
            assert_eq!(works.to_catalog, "test.refit-p2");
            assert!(!works.bill.is_empty(), "a paid refit has a material bill");
            assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 1, "pin unchanged until complete");
            assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1", "profile unchanged until complete");
            works.id
        };

        {
            let mut book = app.world_mut().resource_mut::<SiteUpgradeBook>();
            let works = book.works.get_mut(&works_id).unwrap();
            works.supplied = true;
            works.build_left_s = 0.5;
        }
        app.update();

        let w = app.world();
        assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p2", "profile swaps");
        assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 2, "revision pins to the target");
        assert!(w.get::<IndustrialFacilityActivated>(site).is_none(), "re-activates with the new profile");
        assert!(w.resource::<SiteUpgradeBook>().works.is_empty(), "works completes and clears");
    }

    #[test]
    fn blocked_refit_rejects_atomically_leaving_the_site_intact() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (mut footprint, planned) = matching_placed(&def);
        footprint.tiles[0] = IVec2::new(99, 99);
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision: 1, to_revision: 2 },
            to_catalog: Some("test.refit-p2".into()),
        });
        app.update();

        let w = app.world();
        assert!(w.resource::<SiteUpgradeBook>().works.is_empty(), "no works for a blocked refit");
        assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 1, "pin preserved");
        assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1", "identity preserved");
        assert!(w.get::<IndustrialFacilityActivated>(site).is_some(), "activation preserved");
        let refusal = w.resource::<SiteUpgradeBook>().last_refusal.as_ref().expect("refusal recorded");
        assert_eq!(refusal.0, site);
        assert!(refusal.1.contains("occupied cells"), "{}", refusal.1);
    }

    #[test]
    fn sibling_refit_opens_a_paid_works_order_and_swaps_to_the_sibling_profile() {
        let registry = sibling_registry();
        let pin = look_pin();
        let targets = registry.site_refit_targets("test.refit-p1", &pin);
        assert!(
            targets.iter().any(|t| t.to_catalog == "test.sibling-p1" && t.to_revision == 1),
            "a same-role identical-cell sibling is offered: {targets:?}"
        );

        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.step_micros = 1_000_000;
            clock.due = 1;
        }
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision: 1, to_revision: 1 },
            to_catalog: Some("test.sibling-p1".into()),
        });
        app.update();

        let works_id = {
            let w = app.world();
            let works = w.resource::<SiteUpgradeBook>().for_site(site).expect("a works order opens");
            assert_eq!(works.to_catalog, "test.sibling-p1");
            assert!(!works.bill.is_empty(), "a sibling refit is a paid works order");
            works.id
        };
        {
            let mut book = app.world_mut().resource_mut::<SiteUpgradeBook>();
            let works = book.works.get_mut(&works_id).unwrap();
            works.supplied = true;
            works.build_left_s = 0.5;
        }
        app.update();

        let w = app.world();
        assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.sibling-p1", "profile swaps");
        assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 1, "revision pins to the sibling");
        assert!(w.get::<IndustrialFacilityActivated>(site).is_none(), "re-activates with the sibling profile");
    }

    #[test]
    fn replacement_target_resolves_the_retired_variants_successor() {
        let mut registry = sibling_registry();
        registry.variant_pins.get_mut("test.refit").unwrap().replaced_by = Some("test.sibling".into());
        let pin = look_pin();
        let targets = registry.site_refit_targets("test.refit-p1", &pin);
        let successor: Vec<_> = targets.iter().filter(|t| t.to_catalog == "test.sibling-p1").collect();
        assert_eq!(successor.len(), 1, "the successor is offered exactly once: {targets:?}");
        assert_eq!(successor[0].to_revision, 1);
        assert!(!successor[0].same_profile, "a successor is always a paid works order");
    }

    #[test]
    fn refit_change_preview_lists_power_workers_and_bill() {
        let registry = refit_registry();
        let lines = refit_change_lines("test.refit-p1", "test.refit-p2", 2, &registry);
        let joined = lines.join("\n");
        assert!(joined.contains("revision 2"), "{joined}");
        assert!(joined.contains("Power 40 → 60 kW"), "{joined}");
        assert!(joined.contains("Workers 5 → 8"), "{joined}");
        assert!(joined.contains("Bill ·"), "{joined}");
    }

    #[test]
    fn blocked_sibling_refit_rejects_atomically_leaving_the_site_intact() {
        let registry = sibling_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (mut footprint, planned) = matching_placed(&def);
        footprint.tiles[0] = IVec2::new(99, 99);
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision: 1, to_revision: 1 },
            to_catalog: Some("test.sibling-p1".into()),
        });
        app.update();

        let w = app.world();
        assert!(w.resource::<SiteUpgradeBook>().works.is_empty(), "no works for a blocked sibling refit");
        assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 1, "pin preserved");
        assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1", "identity preserved");
        assert!(w.get::<IndustrialFacilityActivated>(site).is_some(), "activation preserved");
        let refusal = w.resource::<SiteUpgradeBook>().last_refusal.as_ref().expect("refusal recorded");
        assert_eq!(refusal.0, site);
        assert!(refusal.1.contains("occupied cells"), "{}", refusal.1);
    }

    #[test]
    fn look_update_requires_equal_sim_inputs_and_known_access() {
        let profile = serde_json::json!({
            "schema": "sim_profile_v1",
            "frontage": { "width": 4, "depth": 4, "cells": [] },
            "utility": 0.2,
        });
        assert!(verified_look_profile(Some(profile.clone())).is_some());
        assert_eq!(compare_look_profiles(profile.clone(), profile.clone()), Ok(()));
        let mut different = profile.clone();
        different["frontage"]["depth"] = 8.into();
        assert!(compare_look_profiles(profile.clone(), different).unwrap_err().contains("access"));
        let mut missing = profile;
        missing.as_object_mut().unwrap().remove("frontage");
        assert!(verified_look_profile(Some(missing)).is_none());
    }

    #[test]
    fn a_built_storage_dam_can_take_a_powerhouse_others_are_refused() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let site = operational_dam();
        let dam = DamBody::default();
        assert_eq!(
            validate_powerhouse_upgrade(&site, Some(&dam), Some("dam_embankment_v1"), false, &reg),
            Ok("dam_embankment_hydro_v1".to_string())
        );
        assert_eq!(
            validate_powerhouse_upgrade(&site, Some(&dam), Some("dam_gravity_v1"), false, &reg),
            Ok("dam_gravity_hydro_v1".to_string())
        );
        let has = DamBody { powerhouse: true, ..default() };
        assert!(validate_powerhouse_upgrade(&site, Some(&has), Some("dam_embankment_hydro_v1"), false, &reg).is_err());
        assert!(validate_powerhouse_upgrade(&site, Some(&dam), Some("dam_embankment_v1"), true, &reg).is_err(), "busy");
        let building = ConstructionSite { phase: SiteConstructionPhase::UnderConstruction, ..operational_dam() };
        assert!(validate_powerhouse_upgrade(&building, Some(&dam), Some("dam_embankment_v1"), false, &reg).is_err());
        let hurt = DamBody { integrity_01: 0.5, ..default() };
        assert!(validate_powerhouse_upgrade(&site, Some(&hurt), Some("dam_embankment_v1"), false, &reg).is_err());
        assert!(validate_powerhouse_upgrade(&site, Some(&dam), Some("dam_weir_v1"), false, &reg).is_err(), "no variant");
    }

    #[test]
    fn powerhouse_bill_is_the_variant_cost_difference() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let bill = powerhouse_bill("dam_embankment_v1", "dam_embankment_hydro_v1", &reg);
        // 46000 - 28000 = 18000 -> concrete 3600, steel 1440, fuel 720, machinery 360.
        let get = |c: &str| bill.iter().find(|m| m.cargo == c).map_or(0.0, |m| m.needed);
        assert_eq!((get("Concrete"), get("Steel"), get("Diesel"), get("Machinery")), (3600.0, 1440.0, 720.0, 360.0));
    }

    #[test]
    fn supplied_and_built_upgrade_turns_the_dam_hydro() {
        let mut app = App::new();
        app.init_resource::<SiteUpgradeBook>()
            .insert_resource({
                let mut c = SimStepClock::default();
                c.step_micros = 1_000_000;
                c.due = 1;
                c
            })
            .add_systems(Update, complete_site_upgrades_system);
        let dam = app
            .world_mut()
            .spawn((
                DamBody::default(),
                BuildingDefinitionRef { catalog_id: "dam_embankment_v1".into() },
                PlannedSite {
                    site_id: crate::strategic::SiteId(1),
                    origin: crate::strategic::BuildSiteTile { x: 0, z: 0 },
                    footprint: crate::strategic::FootprintTiles { width: 4, depth: 2 },
                    archetype: SiteArchetype::Dam,
                    layer: crate::strategic::LayerType::Surface,
                    catalog_id: Some("dam_embankment_v1".into()),
                    placement: None,
                },
                IndustrialFacilityActivated,
            ))
            .id();
        let works = SiteUpgradeWorks {
            id: 0,
            target: dam,
            kind: SiteUpgradeKind::Powerhouse,
            to_catalog: "dam_embankment_hydro_v1".into(),
            owner: OwnerId::PLAYER,
            at: Vec2::ZERO,
            bill: Vec::new(),
            last_source: None,
            site: None,
            supplied: true,
            build_left_s: 1.5,
        };
        app.world_mut().resource_mut::<SiteUpgradeBook>().works.insert(0, works);
        app.update();
        assert!(!app.world().get::<DamBody>(dam).unwrap().powerhouse, "still building");
        app.update();
        let w = app.world();
        assert!(w.get::<DamBody>(dam).unwrap().powerhouse);
        assert_eq!(w.get::<BuildingDefinitionRef>(dam).unwrap().catalog_id, "dam_embankment_hydro_v1");
        assert!(w.get::<IndustrialFacilityActivated>(dam).is_none(), "re-activates as a power plant");
        assert!(w.resource::<SiteUpgradeBook>().works.is_empty());
    }

    fn empty_owner_snapshot() -> LogisticsOrdersSnapshotRes {
        LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot::default())
    }

    fn stocked_owner_snapshot(cargo: &str, on_hand: u32) -> LogisticsOrdersSnapshotRes {
        use crate::economy::logistics::orders::model::SiteId;
        use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};
        let mut snap = LogisticsOrdersSnapshot::default();
        snap.sites.push(SiteRow {
            id: SiteId(1),
            name: "depot".into(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            world_xz: [0.0, 0.0],
            tile: [0, 0],
            stock: vec![StockRow { cargo: cargo.into(), unit: "t", on_hand, reserved_out: 0, inbound: 0 }],
            priority: 8,
        });
        LogisticsOrdersSnapshotRes(snap)
    }

    fn order_refit(app: &mut App, site: Entity) {
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision: 1, to_revision: 2 },
            to_catalog: Some("test.refit-p2".into()),
        });
    }

    #[test]
    fn zero_stock_refit_waits_and_names_the_missing_material() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        app.insert_resource(empty_owner_snapshot());
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        order_refit(&mut app, site);
        app.update();
        let book = app.world().resource::<SiteUpgradeBook>();
        assert!(book.works.is_empty(), "no works row while stock is empty");
        let wait = book.waiting_for(site).expect("queue entry");
        assert!(wait.shortage.contains("Concrete") || wait.shortage.contains("Steel") || wait.shortage.contains("waiting for"), "{}", wait.shortage);
        assert_eq!(app.world().get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1");
    }

    #[test]
    fn stock_arriving_starts_refit_deliveries() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        app.insert_resource(empty_owner_snapshot());
        app.add_message::<LogisticsOrderRequest>()
            .add_systems(Update, supply_site_upgrade_works_system.after(execute_site_upgrade_requests_system));
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        order_refit(&mut app, site);
        app.update();
        assert!(app.world().resource::<SiteUpgradeBook>().works.is_empty());
        let cargo = app.world().resource::<SiteUpgradeBook>().waiting_for(site).unwrap().bill
            .iter()
            .find(|m| m.cargo != "Labour")
            .unwrap()
            .cargo
            .clone();
        app.insert_resource(stocked_owner_snapshot(&cargo, 20));
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.due = 1;
        }
        app.update();
        assert!(app.world().resource::<SiteUpgradeBook>().for_site(site).is_some(), "stock starts the works row");
        assert!(app.world().resource::<SiteUpgradeBook>().waiting_for(site).is_none());
    }

    #[test]
    fn removing_a_waiting_refit_costs_nothing() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        app.insert_resource(empty_owner_snapshot());
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        order_refit(&mut app, site);
        app.update();
        app.world_mut().resource_mut::<SiteUpgradeQueue>().cancel.push(site);
        app.update();
        let book = app.world().resource::<SiteUpgradeBook>();
        assert!(book.waiting.is_empty() && book.works.is_empty() && book.leftovers.is_empty());
        assert_eq!(app.world().get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1");
        assert_eq!(app.world().get::<SitePackagePin>(site).unwrap().package_revision, 1);
    }

    #[test]
    fn removing_a_refit_after_partial_delivery_keeps_the_old_profile_and_the_drop() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        order_refit(&mut app, site);
        app.update();
        let works_id = app.world().resource::<SiteUpgradeBook>().for_site(site).unwrap().id;
        {
            let mut book = app.world_mut().resource_mut::<SiteUpgradeBook>();
            let works = book.works.get_mut(&works_id).unwrap();
            if let Some(row) = works.bill.iter_mut().find(|m| m.cargo != "Labour") {
                row.delivered = 1.0;
            }
        }
        app.world_mut().resource_mut::<SiteUpgradeQueue>().cancel.push(site);
        app.update();
        let book = app.world().resource::<SiteUpgradeBook>();
        assert!(book.works.is_empty());
        assert_eq!(book.leftovers.len(), 1, "delivered material stays at the drop");
        assert_eq!(app.world().get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p1");
        assert_eq!(app.world().get::<SitePackagePin>(site).unwrap().package_revision, 1);
    }

    #[test]
    fn save_and_load_keep_the_refit_queue() {
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let mut app = site_upgrade_app(registry);
        app.insert_resource(empty_owner_snapshot());
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        order_refit(&mut app, site);
        app.update();
        let saved = site_upgrade_book_to_save(app.world().resource::<SiteUpgradeBook>(), |e| {
            app.world().get::<ConstructionSite>(e).map(|s| s.site_id)
        });
        assert_eq!(saved.waiting.len(), 1);
        let text = ron::to_string(&saved).expect("queue writes");
        let loaded: SavedSiteUpgradeBook = ron::from_str(&text).expect("queue reads");
        let mut book = SiteUpgradeBook::default();
        restore_site_upgrade_book(&mut book, &loaded, |id| (id == 1).then_some(site));
        assert_eq!(book.waiting.len(), 1);
        assert_eq!(book.waiting_for(site).unwrap().to_catalog, "test.refit-p2");
    }

    #[test]
    fn completing_a_refit_debits_once_and_keeps_site_identity() {
        use crate::economy::logistics::orders::{
            snapshot::build_snapshot, CargoClassMask, CargoKind, LogisticsOrderCommand as Cmd,
            LogisticsOrderSim, TravelModel,
        };
        struct ShortRoad;
        impl TravelModel for ShortRoad {
            fn travel_ticks(&self, from: SiteId, to: SiteId, _: f32) -> Option<u32> {
                Some(if from == to { 0 } else { 2 })
            }
        }
        let registry = refit_registry();
        let def = registry.profile_defs["test.refit-p1"].clone();
        let (footprint, planned) = matching_placed(&def);
        let tiles = footprint.tiles.clone();
        let mut app = site_upgrade_app(registry);
        let site = spawn_pinned_site(&mut app, "test.refit-p1", 1, footprint, planned);
        {
            let mut clock = app.world_mut().resource_mut::<SimStepClock>();
            clock.step_micros = 1_000_000;
            clock.due = 1;
        }
        order_refit(&mut app, site);
        app.update();
        let works = app.world().resource::<SiteUpgradeBook>().for_site(site).unwrap();
        let works_id = works.id;
        let bill: Vec<_> = works.bill.iter()
            .filter(|m| m.needed > 0.0 && !is_local_works_cargo(&m.cargo))
            .map(|m| (CargoKind::new(&m.cargo), m.needed.ceil() as u32))
            .collect();
        assert!(!bill.is_empty());
        let (depot, drop_site) = (SiteId(1), SiteId(2));
        let mut sim = LogisticsOrderSim::default();
        for (id, name) in [(depot, "Depot"), (drop_site, "Works")] {
            sim.apply(Cmd::RegisterSite { site: id, name: name.into() });
        }
        for (cargo, units) in &bill {
            sim.apply(Cmd::SetStock { site: depot, cargo: cargo.clone(), on_hand: 3 * units });
        }
        // The bill includes diesel, which a dry freight truck cannot haul.
        for class_mask in [CargoClassMask::FREIGHT, CargoClassMask::TANKER] {
            sim.apply(Cmd::AddVehicle {
                owner: OwnerId::PLAYER, home: depot, class_mask,
                capacity_units: 100, speed_mps: 10.0,
            });
        }
        app.world_mut().spawn((SiteUpgradeWorksSite { works_id }, LogisticsOrderSiteId(drop_site)));
        app.add_message::<LogisticsOrderRequest>().add_systems(Update,
            supply_site_upgrade_works_system.after(execute_site_upgrade_requests_system)
                .before(complete_site_upgrades_system));
        // Run past completion so repeat orders or a second withdrawal are visible.
        for _ in 0..500 {
            let mut snapshot = build_snapshot(&sim, &Default::default(), &ShortRoad);
            for row in &mut snapshot.sites {
                row.owner = OwnerId::PLAYER;
                if row.id == depot {
                    row.role = SiteRole::Depot;
                }
            }
            app.insert_resource(LogisticsOrdersSnapshotRes(snapshot));
            app.update();
            for request in app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain() {
                sim.apply(request.0);
            }
            sim.tick(&ShortRoad);
        }
        for (cargo, units) in bill {
            assert_eq!(sim.stock.get(depot, &cargo).on_hand, 2 * units, "{cargo:?}");
            assert_eq!(sim.stock.get(drop_site, &cargo).on_hand, units);
        }
        let w = app.world();
        assert_eq!(w.get::<BuildingDefinitionRef>(site).unwrap().catalog_id, "test.refit-p2");
        assert_eq!(w.get::<ConstructionSite>(site).unwrap().site_id, 1);
        assert_eq!(w.get::<SiteFootprint>(site).unwrap().tiles, tiles);
        assert_eq!(w.get::<SitePackagePin>(site).unwrap().package_revision, 2);
        assert!(w.resource::<SiteUpgradeBook>().works.is_empty());
    }
}
