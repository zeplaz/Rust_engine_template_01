//! Play save P2 — construction sites overlay (Wave S).

use std::path::Path;

use bevy::prelude::*;
use crate::construction::studio_equipment_state::StudioEquipmentState;
use crate::construction::DamControl;
use crate::economy::petroleum_inventory::CrudeGrade;
use crate::economy::refinery_operation::{PendingRefineryFeeds, RefineryOperation};
use serde::{Deserialize, Serialize};

use crate::construction::building_definitions::{studio_variant_base_id, BuildingDefinitionRegistry};
use crate::construction::{parametric_placement_snapshot, FootprintMatrix};
use crate::economy::activation::BuildingDefinitionRef;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType, PlannedSite,
    SiteArchetype, SiteConstructionBook, SiteConstructionPhase, SiteConstructionStatus,
    SiteFootprint, SiteId, SitePackagePin, SiteRecallNote, SiteResourceManifest,
};

pub const CONSTRUCTION_SITES_OVERLAY_NAME: &str = "construction_sites";
pub const CONSTRUCTION_SITES_OVERLAY_REL_PATH: &str = "overlays/construction_sites.ron";
pub const CONSTRUCTION_SITES_SCHEMA_V1: u32 = 1;

fn default_package_revision() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ConstructionSitesOverlaySnapshot {
    pub schema_version: u32,
    pub sites: Vec<SavedConstructionSite>,
}

/// The player's gate, outlet and turbine settings of one dam.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedDamControl {
    pub gate_open01: f32,
    pub outlet_open01: f32,
    pub mid_outlet_open01: f32,
    /// Per unit: (setpoint m3/s, available 0..1).
    pub turbines: Vec<(f32, f32)>,
}

impl SavedDamControl {
    fn capture(control: &DamControl) -> Self {
        Self {
            gate_open01: control.gate_open01,
            outlet_open01: control.outlet_open01,
            mid_outlet_open01: control.mid_outlet_open01,
            turbines: control.turbines.iter().map(|t| (t.setpoint_m3s, t.available01)).collect(),
        }
    }

    fn restore_into(&self, control: &mut DamControl) {
        control.gate_open01 = self.gate_open01;
        control.outlet_open01 = self.outlet_open01;
        control.mid_outlet_open01 = self.mid_outlet_open01;
        for (unit, &(setpoint, available)) in control.turbines.iter_mut().zip(&self.turbines) {
            unit.setpoint_m3s = setpoint;
            unit.available01 = available;
        }
        control.sync_turbine_aggregate();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedConstructionSite {
    pub site_id: u64,
    pub archetype: String,
    pub phase: String,
    pub operational_readiness: f32,
    pub origin_x: u32,
    pub origin_z: u32,
    pub footprint_w: u32,
    pub footprint_d: u32,
    pub layer: String,
    pub catalog_id: Option<String>,
    /// Looks pin. Legacy saves without the field load as revision 1.
    #[serde(default = "default_package_revision")]
    pub package_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recall_from: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recall_reason: Option<String>,
    /// Presence indicates a committed placement, including an unrotated one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarter_turns: Option<u8>,
    #[serde(default)]
    pub mirror_x: bool,
    /// Occupied offsets in world orientation for a non-rectangular placement.
    /// Keep these across subsequent saves even after a variant disappears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupied_offsets: Option<Vec<(u32, u32)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment_state: Option<StudioEquipmentState>,
    /// Refinery feed grade; absent in older saves (loads as the default, LightSweet).
    /// Queued repair jobs are not saved: no materials are consumed before work starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refinery_feed: Option<CrudeGrade>,
    /// Dam sites only; absent in older saves (the dam keeps its default settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dam_control: Option<SavedDamControl>,
    /// Commissioned plot additions. Older saves omit the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment_additions: Option<crate::construction::SiteEquipmentAdditions>,
    /// Open addition works. Older saves omit the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addition_works: Option<crate::construction::SavedSiteAdditionWorks>,
    pub concrete_required: f32,
    pub steel_required: f32,
    pub fuel_required: f32,
    pub machinery_required: f32,
    pub delivered_concrete: f32,
    pub delivered_steel: f32,
    pub delivered_fuel: f32,
    pub delivered_machinery: f32,
    pub consumed_concrete: f32,
    pub consumed_steel: f32,
    pub consumed_fuel: f32,
    pub consumed_machinery: f32,
}

impl SavedConstructionSite {
    fn commit_event(&self, catalog: Option<&BuildingDefinitionRegistry>) -> CommitConstructionSiteEvent {
        let origin = BuildSiteTile { x: self.origin_x, z: self.origin_z };
        let footprint = FootprintTiles {
            width: self.footprint_w.max(1),
            depth: self.footprint_d.max(1),
        };
        let mut catalog_id = self.catalog_id.clone();
        let mut package_revision = self.package_revision.max(1);
        let mut recall_from = self.recall_from;
        let mut recall_reason = self.recall_reason.clone();
        if let (Some(registry), Some(id)) = (catalog, catalog_id.clone()) {
            if registry.get(&id).is_none() {
                let package = crate::construction::building_definitions::studio_package_id(&id);
                if let Some(pin) = registry.variant_pins.get(package) {
                    catalog_id = Some(pin.live_profile_id.clone());
                    package_revision = pin.live_revision.max(1);
                } else if let Some(base) = studio_variant_base_id(package)
                    .filter(|base| registry.get(base).is_some())
                {
                    catalog_id = Some(base.to_owned());
                }
            } else {
                let (profile, revision) = registry.resolve_placement(&id, package_revision);
                catalog_id = Some(profile);
                package_revision = revision;
                if let Some((fix, fix_rev, reason)) = registry.recall_fix(&id, package_revision) {
                    catalog_id = Some(fix);
                    recall_from = Some(package_revision);
                    recall_reason = Some(reason);
                    package_revision = fix_rev;
                }
            }
        }
        let placement = self.quarter_turns.map(|turns| {
            let turns = turns % 4;
            let definition = catalog_id.as_deref().and_then(|id| catalog?.get(id));
            let (width, depth) = if turns % 2 == 0 {
                (footprint.width, footprint.depth)
            } else {
                (footprint.depth, footprint.width)
            };
            let fallback;
            let family = definition.map(|d| d.family).unwrap_or_default();
            let same_package = catalog_id.as_deref().map(crate::construction::building_definitions::studio_package_id)
                == self.catalog_id.as_deref().map(crate::construction::building_definitions::studio_package_id);
            let matrix = if let Some(definition) = definition.filter(|d| {
                self.occupied_offsets.is_none()
                    && same_package
                    && (d.footprint.width, d.footprint.depth) == (width, depth)
            }) {
                &definition.footprint
            } else {
                fallback = FootprintMatrix::from_size(width, depth, true);
                &fallback
            };
            let mut placement = parametric_placement_snapshot(matrix, family, origin, turns, self.mirror_x, None);
            if let Some(offsets) = &self.occupied_offsets {
                let occupied: std::collections::HashSet<_> = offsets.iter().copied().collect();
                let cells: Vec<_> = placement.weights.iter().copied().filter(|(tile, _)| {
                    occupied.contains(&(tile.x as u32 - origin.x, tile.y as u32 - origin.z))
                }).collect();
                if cells.len() == offsets.len() {
                    placement.weights = cells;
                } else {
                    // Never refill holes with the envelope: keep the saved cells that still fit.
                    warn!(
                        target: "save::sites",
                        "site {}: {} of {} saved cells fit the {}x{} envelope",
                        self.site_id, cells.len(), offsets.len(), footprint.width, footprint.depth
                    );
                    if !cells.is_empty() {
                        placement.weights = cells;
                    }
                }
            }
            placement
        });
        CommitConstructionSiteEvent {
            site_id: SiteId(self.site_id),
            owner: Entity::PLACEHOLDER,
            archetype: parse_site_archetype(&self.archetype),
            origin,
            footprint,
            layer: parse_layer(&self.layer),
            catalog_id,
            placement,
            start_built: parse_site_phase(&self.phase).is_built(),
            package_revision,
            recall_from,
            recall_reason,
            equipment_state: self.equipment_state.clone(),
        }
    }
}

impl ConstructionSitesOverlaySnapshot {
    #[must_use]
    pub fn capture(
        sites: &Query<(
            &ConstructionSite,
            &SiteFootprint,
            Option<&BuildingDefinitionRef>,
            Option<&SiteResourceManifest>,
            Option<&PlannedSite>,
            Option<&SitePackagePin>,
            Option<&SiteRecallNote>,
            Option<&StudioEquipmentState>,
        )>,
    ) -> Self {
        let mut rows = Vec::new();
        for (site, footprint, def, manifest, planned, pin, recall, equipment) in sites.iter() {
            let Some(origin) = footprint.tiles.iter().copied().reduce(|a, b| IVec2::new(a.x.min(b.x), a.y.min(b.y)))
            else {
                continue;
            };
            let max = footprint
                .tiles
                .iter()
                .copied()
                .reduce(|a, b| IVec2::new(a.x.max(b.x), a.y.max(b.y)))
                .unwrap_or(origin);
            let mut width = (max.x - origin.x + 1).max(1) as u32;
            let mut depth = (max.y - origin.y + 1).max(1) as u32;
            let mut origin = origin;
            let placement = planned.and_then(|site| site.placement.as_ref());
            // ART-PLACE: a masked site's footprint lists only occupied cells, so its bounding box
            // can be smaller than the committed envelope. Save the envelope the commit used.
            if let Some(site) = planned.filter(|_| placement.is_some()) {
                origin = IVec2::new(site.origin.x as i32, site.origin.z as i32);
                width = site.footprint.width.max(1);
                depth = site.footprint.depth.max(1);
            }
            let m = manifest.cloned().unwrap_or_default();
            rows.push(SavedConstructionSite {
                site_id: site.site_id,
                archetype: format!("{:?}", site.archetype),
                phase: format!("{:?}", site.phase),
                operational_readiness: site.operational_readiness,
                origin_x: origin.x.max(0) as u32,
                origin_z: origin.y.max(0) as u32,
                footprint_w: width,
                footprint_d: depth,
                layer: format!("{:?}", footprint.layer),
                catalog_id: def.map(|d| d.catalog_id.clone()),
                package_revision: pin.map(|pin| pin.package_revision).unwrap_or(1).max(1),
                recall_from: recall
                    .map(|note| note.from_revision)
                    .or_else(|| pin.and_then(|pin| pin.recall_from)),
                recall_reason: recall
                    .map(|note| note.reason.clone())
                    .or_else(|| pin.and_then(|pin| pin.recall_reason.clone())),
                quarter_turns: placement.map(|placement| placement.rotation_quarter_turns),
                mirror_x: placement.is_some_and(|placement| placement.mirror_x),
                occupied_offsets: placement.and_then(|p| {
                    (p.weights.len() < width as usize * depth as usize).then(|| {
                        p.weights.iter().map(|(tile, _)| {
                            ((tile.x - origin.x) as u32, (tile.y - origin.y) as u32)
                        }).collect()
                    })
                }),
                concrete_required: m.concrete_required,
                equipment_state: equipment.cloned(),
                refinery_feed: None,
                dam_control: None,
                equipment_additions: None,
                addition_works: None,
                steel_required: m.steel_required,
                fuel_required: m.fuel_required,
                machinery_required: m.machinery_required,
                delivered_concrete: m.delivered_concrete,
                delivered_steel: m.delivered_steel,
                delivered_fuel: m.delivered_fuel,
                delivered_machinery: m.delivered_machinery,
                consumed_concrete: m.consumed_concrete,
                consumed_steel: m.consumed_steel,
                consumed_fuel: m.consumed_fuel,
                consumed_machinery: m.consumed_machinery,
            });
        }
        rows.sort_by(|a, b| a.site_id.cmp(&b.site_id));
        Self {
            schema_version: CONSTRUCTION_SITES_SCHEMA_V1,
            sites: rows,
        }
    }
}

#[must_use]
pub fn parse_site_archetype(name: &str) -> SiteArchetype {
    match name {
        "Factory" => SiteArchetype::Factory,
        "PowerPlant" => SiteArchetype::PowerPlant,
        "RailDepot" => SiteArchetype::RailDepot,
        "MilitaryBase" => SiteArchetype::MilitaryBase,
        "Airbase" => SiteArchetype::Airbase,
        "RadarSite" => SiteArchetype::RadarSite,
        "SensorPost" => SiteArchetype::SensorPost,
        "TrenchLine" => SiteArchetype::TrenchLine,
        "BunkerComplex" => SiteArchetype::BunkerComplex,
        "DefensiveWall" => SiteArchetype::DefensiveWall,
        "DragonTeeth" => SiteArchetype::DragonTeeth,
        "Minefield" => SiteArchetype::Minefield,
        "FuelDepot" => SiteArchetype::FuelDepot,
        "WaterPlant" => SiteArchetype::WaterPlant,
        "Dam" => SiteArchetype::Dam,
        _ => SiteArchetype::CivilHousing,
    }
}

#[must_use]
pub fn parse_site_phase(name: &str) -> SiteConstructionPhase {
    match name {
        "Surveying" => SiteConstructionPhase::Surveying,
        "Clearing" => SiteConstructionPhase::Clearing,
        "Foundation" => SiteConstructionPhase::Foundation,
        "UnderConstruction" => SiteConstructionPhase::UnderConstruction,
        "Provisioning" => SiteConstructionPhase::Provisioning,
        "Operational" => SiteConstructionPhase::Operational,
        "Damaged" => SiteConstructionPhase::Damaged,
        "Offline" => SiteConstructionPhase::Offline,
        "Abandoned" => SiteConstructionPhase::Abandoned,
        _ => SiteConstructionPhase::Planned,
    }
}

#[must_use]
pub fn parse_layer(name: &str) -> LayerType {
    match name {
        "Subsurface" => LayerType::Subsurface,
        "DeepSubsurface" => LayerType::DeepSubsurface,
        _ => LayerType::Surface,
    }
}

#[must_use]
pub fn build_construction_sites_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: CONSTRUCTION_SITES_OVERLAY_NAME.into(),
        artifact_path: CONSTRUCTION_SITES_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_construction_sites_ron(path: impl AsRef<Path>, snap: &ConstructionSitesOverlaySnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snap)
}

pub fn write_construction_sites_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    sites: Query<(
        &ConstructionSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
        Option<&SiteResourceManifest>,
        Option<&PlannedSite>,
        Option<&SitePackagePin>,
        Option<&SiteRecallNote>,
        Option<&StudioEquipmentState>,
    )>,
    refineries: Query<(&ConstructionSite, &RefineryOperation)>,
    dams: Query<(&ConstructionSite, &DamControl)>,
    additions: Query<(Entity, &ConstructionSite, Option<&crate::construction::SiteEquipmentAdditions>)>,
    addition_book: Option<Res<crate::construction::SiteAdditionBook>>,
) {
    if !flush.0 {
        return;
    }
    let mut snap = ConstructionSitesOverlaySnapshot::capture(&sites);
    for (site, op) in &refineries {
        if let Some(row) = snap.sites.iter_mut().find(|row| row.site_id == site.site_id) {
            row.refinery_feed = Some(op.feed);
        }
    }
    for (site, control) in &dams {
        if let Some(row) = snap.sites.iter_mut().find(|row| row.site_id == site.site_id) {
            row.dam_control = Some(SavedDamControl::capture(control));
        }
    }
    for (_, site, added) in &additions {
        if let (Some(row), Some(added)) = (snap.sites.iter_mut().find(|row| row.site_id == site.site_id), added) {
            row.equipment_additions = Some(added.clone());
        }
    }
    if let Some(book) = addition_book {
        for works in &book.works {
            let Some((_, site, _)) = additions.iter().find(|(entity, _, _)| *entity == works.target) else {
                continue;
            };
            if let Some(row) = snap.sites.iter_mut().find(|row| row.site_id == site.site_id) {
                row.addition_works = Some(crate::construction::SavedSiteAdditionWorks {
                    piece_id: works.piece_id.clone(),
                    x: works.x,
                    y: works.y,
                    turn: works.turn,
                    bill: works.bill.clone(),
                    supplied: works.supplied,
                    build_left_s: works.build_left_s,
                    package_revision: works.package_revision,
                });
            }
        }
    }
    let path = settings.bundle_dir.join(CONSTRUCTION_SITES_OVERLAY_REL_PATH);
    if let Err(e) = write_construction_sites_ron(&path, &snap) {
        bevy::log::warn!(target: "save::sites", "write {}: {e}", path.display());
    }
}

/// The restore of saved construction sites. Ordered before the site commit and the logistics
/// demands, so no frame of a load asks for materials from the old site rows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConstructionSitesRestoreSet;

#[derive(Resource, Debug, Default)]
pub struct ConstructionSitesHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
    /// Addition rows waiting for their site to exist after a load.
    pub pending_additions: Vec<(u64, Option<crate::construction::SiteEquipmentAdditions>, Option<crate::construction::SavedSiteAdditionWorks>)>,
}

type HydrateSiteData = (
    &'static mut ConstructionSite,
    Option<&'static mut SiteResourceManifest>,
    Option<&'static mut StudioEquipmentState>,
    Option<&'static mut DamControl>,
);

/// A dam gets its `DamControl` a frame after its commit: each row waits until it is there.
fn apply_saved_dam_controls(pending: &mut Vec<(u64, SavedDamControl)>, sites: &mut Query<HydrateSiteData>) {
    if pending.is_empty() {
        return;
    }
    for (site, _, _, control) in sites.iter_mut() {
        let Some(mut control) = control else {
            continue;
        };
        if let Some(i) = pending.iter().position(|(id, _)| *id == site.site_id) {
            pending.swap_remove(i).1.restore_into(&mut control);
        }
    }
}

/// Re-commit saved sites through the construction funnel, then patch phase/materials.
pub fn try_hydrate_construction_sites_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<ConstructionSitesHydrateState>,
    mut commits: MessageWriter<CommitConstructionSiteEvent>,
    mut book: Option<ResMut<SiteConstructionBook>>,
    mut sites: Query<HydrateSiteData>,
    catalog: Option<Res<BuildingDefinitionRegistry>>,
    mut pending_feeds: Option<ResMut<PendingRefineryFeeds>>,
    mut pending_dams: Local<Vec<(u64, SavedDamControl)>>,
) {
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        apply_saved_dam_controls(&mut pending_dams, &mut sites);
        return;
    }
    state.last_bundle_dir = Some(bundle.clone());
    state.hydrate_attempted = true;
    state.hydrated = false;
    pending_dams.clear();
    let path = bundle.join(CONSTRUCTION_SITES_OVERLAY_REL_PATH);
    if !path.is_file() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(snap) = ron::from_str::<ConstructionSitesOverlaySnapshot>(&text) else {
        bevy::log::warn!(target: "save::sites", "bad overlay {}", path.display());
        return;
    };
    let mut missing = std::collections::HashSet::new();
    let mut recalls: std::collections::BTreeMap<(String, u32, u32, String), u32> =
        std::collections::BTreeMap::new();
    for row in &snap.sites {
        let commit = row.commit_event(catalog.as_deref());
        if let (Some(id), Some(restored)) = (&row.catalog_id, &commit.catalog_id) {
            let saved_pkg = crate::construction::building_definitions::studio_package_id(id);
            let restored_pkg = crate::construction::building_definitions::studio_package_id(restored);
            if saved_pkg != restored_pkg && missing.insert(id) {
                warn!(target: "save::sites", "missing variant {id}, restoring {restored} with saved footprint");
            }
        }
        if let (Some(from), Some(reason), Some(id)) =
            (commit.recall_from, commit.recall_reason.clone(), commit.catalog_id.as_deref())
        {
            let variant = crate::construction::building_definitions::studio_package_id(id).to_owned();
            *recalls
                .entry((variant, from, commit.package_revision, reason))
                .or_insert(0) += 1;
        }
        commits.write(commit);
        if let (Some(feed), Some(pending)) = (row.refinery_feed, pending_feeds.as_mut()) {
            pending.0.insert(row.site_id, feed);
        }
        if let Some(control) = &row.dam_control {
            pending_dams.push((row.site_id, control.clone()));
        }
        if row.equipment_additions.is_some() || row.addition_works.is_some() {
            state.pending_additions.push((row.site_id, row.equipment_additions.clone(), row.addition_works.clone()));
        }
    }
    // Patch live site components that already exist (same-session reload).
    for (mut site, manifest, equipment, _) in &mut sites {
        if let Some(row) = snap.sites.iter().find(|r| r.site_id == site.site_id) {
            // Only for a site that is already here: the commit refuses an id the book holds,
            // and writes the row of a new site itself.
            if let Some(book) = book.as_mut() {
                book.by_site.insert(
                    SiteId(row.site_id),
                    SiteConstructionStatus {
                        phase: parse_site_phase(&row.phase),
                        progress: row.operational_readiness.clamp(0.0, 1.0),
                    },
                );
            }
            site.phase = parse_site_phase(&row.phase);
            site.operational_readiness = row.operational_readiness;
            if let (Some(mut equipment), Some(saved)) = (equipment, &row.equipment_state) {
                equipment.restore_condition(saved);
            }
            if let Some(mut manifest) = manifest {
                manifest.concrete_required = row.concrete_required;
                manifest.steel_required = row.steel_required;
                manifest.fuel_required = row.fuel_required;
                manifest.machinery_required = row.machinery_required;
                manifest.delivered_concrete = row.delivered_concrete;
                manifest.delivered_steel = row.delivered_steel;
                manifest.delivered_fuel = row.delivered_fuel;
                manifest.delivered_machinery = row.delivered_machinery;
                manifest.consumed_concrete = row.consumed_concrete;
                manifest.consumed_steel = row.consumed_steel;
                manifest.consumed_fuel = row.consumed_fuel;
                manifest.consumed_machinery = row.consumed_machinery;
            }
        }
    }
    apply_saved_dam_controls(&mut pending_dams, &mut sites);
    for ((variant, from, to, reason), count) in recalls {
        info!(
            target: "save::sites",
            "recalled {variant}: {count} site(s) {from} -> {to}: {reason}"
        );
    }
    state.hydrated = true;
}

/// Put saved additions and open works back once the loaded site exists.
pub fn apply_saved_site_additions_system(
    mut commands: Commands,
    mut state: ResMut<ConstructionSitesHydrateState>,
    mut book: Option<ResMut<crate::construction::SiteAdditionBook>>,
    mut sites: Query<(
        Entity,
        &ConstructionSite,
        &PlannedSite,
        Option<&mut StudioEquipmentState>,
    )>,
    owners: Query<&crate::economy::logistics::orders::plugin::FactionSlot>,
) {
    if state.pending_additions.is_empty() {
        return;
    }
    let mut left = Vec::new();
    for (site_id, added, works) in state.pending_additions.drain(..) {
        let Some((entity, site, planned, equipment)) = sites.iter_mut().find(|(_, site, _, _)| site.site_id == site_id) else {
            left.push((site_id, added, works));
            continue;
        };
        if let Some(added) = added {
            if let Some(mut equipment) = equipment {
                for instance in &added.instances {
                    equipment.adopt_instance(&instance.instance_id);
                }
            }
            commands.entity(entity).insert(added);
        }
        if let (Some(works), Some(book)) = (works, book.as_mut()) {
            if book.works.iter().any(|w| w.target == entity) {
                continue;
            }
            book.next_works = book.next_works.saturating_add(1);
            let works_id = book.next_works;
            book.works.push(crate::construction::SiteAdditionWorks {
                id: works_id,
                request_id: works_id,
                target: entity,
                piece_id: works.piece_id,
                x: works.x,
                y: works.y,
                turn: works.turn,
                owner: crate::economy::logistics::orders::model::OwnerId(owners.get(site.owner).map_or(0, |slot| slot.0)),
                at: Vec2::new(planned.origin.x as f32, planned.origin.z as f32),
                bill: works.bill,
                last_source: None,
                site: None,
                supplied: works.supplied,
                build_left_s: works.build_left_s,
                waiting: !works.supplied,
                shortage: if works.supplied { String::new() } else { "Waiting for materials".into() },
                package_revision: works.package_revision,
            });
            book.revision = book.revision.wrapping_add(1);
        }
    }
    state.pending_additions = left;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_row() -> SavedConstructionSite {
        let legacy = r#"(
            site_id: 7, archetype: "Factory", phase: "Operational",
            operational_readiness: 1.0, origin_x: 10, origin_z: 20,
            footprint_w: 2, footprint_d: 3, layer: "Surface", catalog_id: None,
            concrete_required: 0.0, steel_required: 0.0, fuel_required: 0.0,
            machinery_required: 0.0, delivered_concrete: 0.0, delivered_steel: 0.0,
            delivered_fuel: 0.0, delivered_machinery: 0.0, consumed_concrete: 0.0,
            consumed_steel: 0.0, consumed_fuel: 0.0, consumed_machinery: 0.0,
        )"#;
        ron::from_str(legacy).unwrap()
    }

    #[test]
    fn variant_roundtrip_preserves_occupied_cells_when_package_is_removed() {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir,
        };
        let mut catalog = load_building_definitions_from_dir(default_buildings_dir());
        let base = "aluminum_alumina_refinery";
        for (name, width, depth) in [("compact", 2, 3), ("wide", 5, 4)] {
            let id = format!("{base}.{name}");
            let mut def = catalog.get(base).unwrap().clone();
            def.id = id.clone();
            def.footprint = FootprintMatrix::from_size(width, depth, true);
            def.footprint.cells[1] = 0;
            catalog.by_id.insert(id.clone(), def);
            let mut row = legacy_row();
            row.footprint_w = depth;
            row.footprint_d = width;
            row.quarter_turns = Some(1);
            row.mirror_x = true;
            row.catalog_id = Some(id.clone());
            let commit = row.commit_event(Some(&catalog));
            let expected = commit.placement.as_ref().unwrap().weights.clone();
            assert_eq!(expected.len(), (width * depth - 1) as usize);
            let mut world = World::new();
            world.spawn((
                ConstructionSite {
                    site_id: commit.site_id.0,
                    owner: commit.owner,
                    archetype: commit.archetype,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint {
                    tiles: (10..10 + depth as i32)
                        .flat_map(|x| (20..20 + width as i32).map(move |z| IVec2::new(x, z)))
                        .collect(),
                    layer: commit.layer,
                },
                BuildingDefinitionRef { catalog_id: id.clone() },
                PlannedSite {
                    site_id: commit.site_id,
                    archetype: commit.archetype,
                    origin: commit.origin,
                    footprint: commit.footprint,
                    layer: commit.layer,
                    catalog_id: commit.catalog_id,
                    placement: commit.placement,
                },
            ));
            let mut query = bevy::ecs::system::SystemState::<Query<(
                &ConstructionSite,
                &SiteFootprint,
                Option<&BuildingDefinitionRef>,
                Option<&SiteResourceManifest>,
                Option<&PlannedSite>,
                Option<&SitePackagePin>,
                Option<&SiteRecallNote>,
                Option<&StudioEquipmentState>,
            )>>::new(&mut world);
            let saved = ConstructionSitesOverlaySnapshot::capture(&query.get(&world).unwrap());
            let text = ron::to_string(&saved).unwrap();
            let loaded: ConstructionSitesOverlaySnapshot = ron::from_str(&text).unwrap();
            for expected_id in [id.as_str(), base] {
                let restored = loaded.sites[0].commit_event(Some(&catalog));
                assert_eq!(restored.catalog_id.as_deref(), Some(expected_id));
                assert_eq!((restored.footprint.width, restored.footprint.depth), (depth, width));
                assert_eq!(restored.placement.unwrap().weights, expected);
                catalog.by_id.remove(&id);
            }
        }
    }

    #[test]
    fn footprint_hollow_asymmetric_mask_and_revision_survive_save_reload() {
        // 5 x 3 with an empty interior tile (1,1), a notch (4,0) and a fully empty last column
        // so the occupied bounding box is smaller than the committed envelope.
        let matrix = FootprintMatrix {
            width: 5,
            depth: 3,
            cells: vec![1, 1, 1, 0, 0, 1, 0, 1, 1, 0, 1, 1, 1, 1, 0],
        };
        let origin = BuildSiteTile { x: 30, z: 12 };
        for turns in [1u8, 2, 3] {
            for mirror in [false, true] {
                let placement = parametric_placement_snapshot(
                    &matrix, crate::construction::BuildingFamily::Industry, origin, turns, mirror, None,
                );
                let mask: Vec<IVec2> = placement.weights.iter().map(|(t, _)| *t).collect();
                let footprint = if turns % 2 == 0 {
                    FootprintTiles { width: 5, depth: 3 }
                } else {
                    FootprintTiles { width: 3, depth: 5 }
                };
                let mut world = World::new();
                world.spawn((
                    ConstructionSite {
                        site_id: 9,
                        owner: Entity::PLACEHOLDER,
                        archetype: SiteArchetype::Factory,
                        phase: SiteConstructionPhase::Operational,
                        operational_readiness: 1.0,
                    },
                    SiteFootprint { tiles: mask.clone(), layer: LayerType::Surface },
                    PlannedSite {
                        site_id: SiteId(9),
                        archetype: SiteArchetype::Factory,
                        origin,
                        footprint,
                        layer: LayerType::Surface,
                        catalog_id: None,
                        placement: Some(placement.clone()),
                    },
                    SitePackagePin { package_revision: 3, recall_from: None, recall_reason: None },
                ));
                let mut query = bevy::ecs::system::SystemState::<Query<(
                    &ConstructionSite,
                    &SiteFootprint,
                    Option<&BuildingDefinitionRef>,
                    Option<&SiteResourceManifest>,
                    Option<&PlannedSite>,
                    Option<&SitePackagePin>,
                    Option<&SiteRecallNote>,
                    Option<&StudioEquipmentState>,
                )>>::new(&mut world);
                let saved = ConstructionSitesOverlaySnapshot::capture(&query.get(&world).unwrap());
                let text = ron::to_string(&saved).unwrap();
                let loaded: ConstructionSitesOverlaySnapshot = ron::from_str(&text).unwrap();
                let restored = loaded.sites[0].commit_event(None);
                assert_eq!(restored.origin, origin, "turn {turns} mirror {mirror}");
                assert_eq!(
                    (restored.footprint.width, restored.footprint.depth),
                    (footprint.width, footprint.depth)
                );
                assert_eq!(restored.package_revision, 3);
                let back = restored.placement.unwrap();
                assert_eq!((back.rotation_quarter_turns, back.mirror_x), (turns, mirror));
                let mut got: Vec<IVec2> = back.weights.iter().map(|(t, _)| *t).collect();
                let mut want = mask.clone();
                got.sort_by_key(|t| (t.x, t.y));
                want.sort_by_key(|t| (t.x, t.y));
                assert_eq!(got, want, "holes stay open after reload");
            }
        }
    }

    #[test]
    fn placement_roundtrips_all_rotations_and_defaults_legacy_rows() {
        let mut row = legacy_row();
        assert!(row.commit_event(None).placement.is_none());
        assert!(!row.mirror_x);
        let legacy_commit = row.commit_event(None);
        let legacy_site = PlannedSite {
            site_id: legacy_commit.site_id,
            archetype: legacy_commit.archetype,
            origin: legacy_commit.origin,
            footprint: legacy_commit.footprint,
            layer: legacy_commit.layer,
            catalog_id: legacy_commit.catalog_id,
            placement: legacy_commit.placement,
        };
        assert_eq!(legacy_site.rotation_quarter_turns(), 0);

        let mut world = World::new();
        let mut query = bevy::ecs::system::SystemState::<Query<(
            &ConstructionSite,
            &SiteFootprint,
            Option<&BuildingDefinitionRef>,
            Option<&SiteResourceManifest>,
            Option<&PlannedSite>,
            Option<&SitePackagePin>,
            Option<&SiteRecallNote>,
            Option<&StudioEquipmentState>,
        )>>::new(&mut world);
        for turns in 0..4 {
            row.quarter_turns = Some(turns);
            row.mirror_x = turns % 2 == 1;
            let commit = row.commit_event(None);
            let entity = world.spawn((
                ConstructionSite {
                    site_id: commit.site_id.0,
                    owner: commit.owner,
                    archetype: commit.archetype,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint {
                    tiles: (10..12).flat_map(|x| (20..23).map(move |z| IVec2::new(x, z))).collect(),
                    layer: commit.layer,
                },
                PlannedSite {
                    site_id: commit.site_id,
                    archetype: commit.archetype,
                    origin: commit.origin,
                    footprint: commit.footprint,
                    layer: commit.layer,
                    catalog_id: commit.catalog_id,
                    placement: commit.placement,
                },
            )).id();
            let saved = ConstructionSitesOverlaySnapshot::capture(&query.get(&world).unwrap());
            let text = ron::to_string(&saved).unwrap();
            let loaded: ConstructionSitesOverlaySnapshot = ron::from_str(&text).unwrap();
            let placement = loaded.sites[0].commit_event(None).placement.unwrap();
            assert_eq!(placement.rotation_quarter_turns, turns);
            assert_eq!(placement.mirror_x, row.mirror_x);
            assert_eq!(placement.weights.len(), 6);
            assert!(placement.weights.iter().all(|(tile, _)| {
                (10..12).contains(&tile.x) && (20..23).contains(&tile.y)
            }));
            world.despawn(entity);
        }
    }

    #[derive(Resource, Default)]
    struct HydratedRotation(Vec<Option<(u8, bool, usize)>>);

    fn record_hydrated_rotation(
        mut reader: MessageReader<CommitConstructionSiteEvent>,
        mut seen: ResMut<HydratedRotation>,
    ) {
        for ev in reader.read() {
            seen.0.push(ev.placement.as_ref().map(|p| {
                (p.rotation_quarter_turns, p.mirror_x, p.weights.len())
            }));
        }
    }

    #[test]
    fn hydrate_restores_facing_through_the_save_reload_path() {
        // SEI-0 gap "Check facing after reload": exercise the real player save→reload path — the
        // overlay RON written on flush, re-committed through `try_hydrate_construction_sites_on_bundle_dir`
        // — not just the in-memory `capture` → `commit_event` round trip. The committed placement
        // (rotation quarter turns + mirror, and its cells) must come back, not merely the footprint.
        for (turns, mirror) in [(1u8, false), (2, true), (3, true)] {
            let dir = std::env::temp_dir().join(format!(
                "sei_rot_hydrate_{}_{}_{}",
                std::process::id(),
                turns,
                mirror as u8
            ));
            let _ = std::fs::remove_dir_all(&dir);

            let mut row = legacy_row();
            row.footprint_w = 2;
            row.footprint_d = 3;
            row.quarter_turns = Some(turns);
            row.mirror_x = mirror;
            let snap = ConstructionSitesOverlaySnapshot {
                schema_version: CONSTRUCTION_SITES_SCHEMA_V1,
                sites: vec![row],
            };
            write_construction_sites_ron(&dir.join(CONSTRUCTION_SITES_OVERLAY_REL_PATH), &snap).unwrap();

            let mut app = App::new();
            app.add_message::<CommitConstructionSiteEvent>()
                .insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
                .init_resource::<ConstructionSitesHydrateState>()
                .init_resource::<HydratedRotation>()
                .add_systems(
                    Update,
                    (try_hydrate_construction_sites_on_bundle_dir, record_hydrated_rotation).chain(),
                );
            app.update();

            let seen = &app.world().resource::<HydratedRotation>().0;
            assert_eq!(seen, &vec![Some((turns, mirror, 6))], "turn {turns} mirror {mirror}");

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    fn dam_site(site_id: u64) -> ConstructionSite {
        ConstructionSite {
            site_id,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    fn load_app(dir: &Path) -> App {
        let mut app = App::new();
        app.add_message::<CommitConstructionSiteEvent>()
            .insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.to_path_buf() })
            .init_resource::<ConstructionSitesHydrateState>()
            .init_resource::<SiteConstructionBook>()
            .add_systems(Update, try_hydrate_construction_sites_on_bundle_dir);
        app
    }

    #[test]
    fn dam_settings_come_back_once_the_loaded_dam_exists() {
        let dir = std::env::temp_dir().join(format!("dam_control_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut set = DamControl {
            gate_open01: 0.9,
            outlet_open01: 0.1,
            mid_outlet_open01: 0.6,
            ..DamControl::default()
        };
        set.turbines[1].setpoint_m3s = 40.0;
        set.turbines[1].available01 = 0.5;
        set.sync_turbine_aggregate();

        let mut save = App::new();
        save.insert_resource(crate::io::save::SaveFlushRequested(true))
            .insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .add_systems(Update, write_construction_sites_overlay_on_save_flush);
        for (id, control) in [(1u64, set.clone()), (2, DamControl::default())] {
            let footprint = SiteFootprint {
                tiles: vec![IVec2::new(10 * id as i32, 20)],
                layer: LayerType::Surface,
            };
            save.world_mut().spawn((dam_site(id), footprint, control));
        }
        save.update();

        let mut load = load_app(&dir);
        load.update();
        // A new site's book row is the commit's to write; a row here makes it refuse the site.
        assert!(load.world().resource::<SiteConstructionBook>().by_site.is_empty());

        // The commit spawns the sites; the dam control is attached after that.
        let first = load.world_mut().spawn(dam_site(1)).id();
        let second = load.world_mut().spawn(dam_site(2)).id();
        load.update();
        load.world_mut().entity_mut(first).insert(DamControl::default());
        load.world_mut().entity_mut(second).insert(DamControl::default());
        load.update();

        let got = load.world().get::<DamControl>(first).unwrap();
        assert_eq!(SavedDamControl::capture(got), SavedDamControl::capture(&set));
        assert_eq!(got.turbine_setpoint_m3s, 20.0);
        let got = load.world().get::<DamControl>(second).unwrap();
        assert_eq!(SavedDamControl::capture(got), SavedDamControl::capture(&DamControl::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_without_dam_settings_still_loads() {
        let dir = std::env::temp_dir().join(format!("dam_control_old_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let row = legacy_row();
        assert!(row.dam_control.is_none());
        let snap = ConstructionSitesOverlaySnapshot {
            schema_version: CONSTRUCTION_SITES_SCHEMA_V1,
            sites: vec![row],
        };
        write_construction_sites_ron(dir.join(CONSTRUCTION_SITES_OVERLAY_REL_PATH), &snap).unwrap();

        let mut load = load_app(&dir);
        let dam = load.world_mut().spawn((dam_site(7), DamControl::default())).id();
        load.update();

        assert!(load.world().resource::<ConstructionSitesHydrateState>().hydrated);
        let got = load.world().get::<DamControl>(dam).unwrap();
        assert_eq!(SavedDamControl::capture(got), SavedDamControl::capture(&DamControl::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn archetype_roundtrip_names() {
        assert_eq!(parse_site_archetype("Dam"), SiteArchetype::Dam);
        assert_eq!(
            parse_site_phase("Operational"),
            SiteConstructionPhase::Operational
        );
    }

    #[test]
    fn equipment_health_isolation_and_refinery_feed_roundtrip() {
        use crate::construction::studio_equipment_state::StudioEquipmentInstance;

        let instances = vec![
            StudioEquipmentInstance { instance_id: "cdu".into(), piece_id: "cdu_column".into(), x: 0, y: 0, turn: 0 },
            StudioEquipmentInstance { instance_id: "hc1".into(), piece_id: "hydrocracker".into(), x: 1, y: 0, turn: 0 },
        ];
        let mut equipment = StudioEquipmentState::new(&instances);
        equipment.apply_damage("hc1", 400);
        equipment.set_isolated("cdu", true);

        let mut row = legacy_row();
        row.catalog_id = Some("industrial_fuel_refinery".into());
        row.package_revision = 5;
        row.equipment_state = Some(equipment.clone());
        row.refinery_feed = Some(CrudeGrade::HeavySour);

        let snap = ConstructionSitesOverlaySnapshot {
            schema_version: CONSTRUCTION_SITES_SCHEMA_V1,
            sites: vec![row],
        };
        let text = ron::to_string(&snap).unwrap();
        let loaded: ConstructionSitesOverlaySnapshot = ron::from_str(&text).unwrap();
        let saved = &loaded.sites[0];
        // Feed grade and the looks pin survive the overlay round trip.
        assert_eq!(saved.refinery_feed, Some(CrudeGrade::HeavySour));
        assert_eq!(saved.package_revision, 5);

        // The commit event carries the saved condition; the commit system restores only the IDs
        // still present in the pinned design (replayed here via `restore_condition`).
        let commit = saved.commit_event(None);
        assert_eq!(commit.package_revision, 5);
        let saved_state = commit.equipment_state.as_ref().unwrap();
        let mut restored = StudioEquipmentState::new(&instances);
        restored.restore_condition(saved_state);
        assert_eq!(restored.health("hc1"), Some(600));
        assert_eq!(restored.health("cdu"), Some(1000));
        assert!(restored.is_isolated("cdu"));
        assert!(!restored.is_isolated("hc1"));

        // A design that no longer carries an instance drops its saved condition.
        let mut fewer = StudioEquipmentState::new(&instances[..1]);
        fewer.restore_condition(saved_state);
        assert_eq!(fewer.health("cdu"), Some(1000));
        assert_eq!(fewer.health("hc1"), None);
        assert!(fewer.instances().all(|(id, _)| id == "cdu"));
    }

    #[test]
    fn legacy_fuel_resource_type_loads_as_diesel() {
        use crate::entities::types::p_enumz::ResourceType;

        // Old saves and legacy text tables wrote the generic `Fuel`; both read as Diesel.
        assert_eq!(ron::from_str::<ResourceType>("Fuel").unwrap(), ResourceType::Diesel);
        assert_eq!(ron::from_str::<ResourceType>("Diesel").unwrap(), ResourceType::Diesel);
        assert_eq!(
            crate::economy::resource_flow::resource_type_from_tag("Fuel"),
            Some(ResourceType::Diesel)
        );
    }

    /// A registry whose `twin` variant has two published profiles (`p1` at power 40, `p2` at
    /// power 60), mirroring what the loader derives from `revisions.json` + `sim_profile.json`.
    fn pinned_registry() -> BuildingDefinitionRegistry {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir, profile_id, VariantPin,
            VariantRevision,
        };
        let mut registry = load_building_definitions_from_dir(default_buildings_dir());
        let base = registry.get("industrial_fuel_refinery").expect("base role").clone();
        let bare = "industrial_fuel_refinery.twin";
        let mut p1 = base.clone();
        p1.id = profile_id(bare, 1);
        p1.power_consumption = 40.0;
        let mut p2 = base.clone();
        p2.id = profile_id(bare, 2);
        p2.power_consumption = 60.0;
        let mut bare_def = p2.clone();
        bare_def.id = bare.to_owned();
        registry.by_id.insert(bare.to_owned(), bare_def);
        registry.profile_defs.insert(profile_id(bare, 1), p1);
        registry.profile_defs.insert(profile_id(bare, 2), p2);
        registry.variant_pins.insert(
            bare.to_owned(),
            VariantPin {
                live_profile_id: profile_id(bare, 2),
                live_revision: 2,
                revisions: vec![
                    VariantRevision {
                        revision: 1,
                        profile: 1,
                        status: "published".into(),
                        reason: None,
                        fix_revision: None,
                    },
                    VariantRevision {
                        revision: 2,
                        profile: 2,
                        status: "published".into(),
                        reason: None,
                        fix_revision: None,
                    },
                ],
                replaced_by: None,
            },
        );
        registry
    }

    #[test]
    fn site_saved_on_p1_keeps_p1_after_p2_publishes() {
        let registry = pinned_registry();
        let mut row = legacy_row();
        row.catalog_id = Some("industrial_fuel_refinery.twin-p1".into());
        row.package_revision = 1;
        let commit = row.commit_event(Some(&registry));
        assert_eq!(
            commit.catalog_id.as_deref(),
            Some("industrial_fuel_refinery.twin-p1"),
            "the pinned profile id is preserved"
        );
        assert_eq!(commit.package_revision, 1);
        let p1 = registry.get("industrial_fuel_refinery.twin-p1").unwrap();
        let p2 = registry.get("industrial_fuel_refinery.twin-p2").unwrap();
        assert_eq!(p1.power_consumption, 40.0, "p1's power is kept, not p2's");
        assert_eq!(p2.power_consumption, 60.0);
    }

    #[test]
    fn bare_legacy_id_loads_as_p1() {
        let registry = pinned_registry();
        let mut row = legacy_row();
        row.catalog_id = Some("industrial_fuel_refinery.twin".into());
        assert_eq!(row.package_revision, 1, "legacy save defaults the revision to 1");
        let commit = row.commit_event(Some(&registry));
        assert_eq!(
            commit.catalog_id.as_deref(),
            Some("industrial_fuel_refinery.twin-p1"),
            "a bare legacy variant id loads as p1"
        );
        assert_eq!(commit.package_revision, 1);
        assert_eq!(
            registry.get("industrial_fuel_refinery.twin-p1").unwrap().power_consumption,
            40.0
        );
    }

    /// A registry whose `twin` variant has revision 2 `recalled` with `fix_revision` 3, so the
    /// recall path can remap a saved site and carry the note across a second save.
    fn recalled_registry() -> BuildingDefinitionRegistry {
        use crate::construction::building_definitions::{
            default_buildings_dir, load_building_definitions_from_dir, profile_id, VariantPin,
            VariantRevision,
        };
        let mut registry = load_building_definitions_from_dir(default_buildings_dir());
        let base = registry.get("industrial_fuel_refinery").expect("base role").clone();
        let bare = "industrial_fuel_refinery.twin";
        for (profile, power) in [(1u32, 40.0f32), (2, 60.0), (3, 70.0)] {
            let mut def = base.clone();
            def.id = profile_id(bare, profile);
            def.power_consumption = power;
            registry.profile_defs.insert(profile_id(bare, profile), def);
        }
        let mut bare_def = registry.profile_defs.get(&profile_id(bare, 3)).unwrap().clone();
        bare_def.id = bare.to_owned();
        registry.by_id.insert(bare.to_owned(), bare_def);
        registry.variant_pins.insert(
            bare.to_owned(),
            VariantPin {
                live_profile_id: profile_id(bare, 3),
                live_revision: 3,
                revisions: vec![
                    VariantRevision {
                        revision: 1,
                        profile: 1,
                        status: "published".into(),
                        reason: None,
                        fix_revision: None,
                    },
                    VariantRevision {
                        revision: 2,
                        profile: 2,
                        status: "recalled".into(),
                        reason: Some("blocked door".into()),
                        fix_revision: Some(3),
                    },
                    VariantRevision {
                        revision: 3,
                        profile: 3,
                        status: "published".into(),
                        reason: None,
                        fix_revision: None,
                    },
                ],
                replaced_by: None,
            },
        );
        registry
    }

    #[test]
    fn recalled_revision_remaps_to_fix_and_second_save_keeps_the_note() {
        let registry = recalled_registry();

        // A site saved on the recalled revision 2 loads on its fix revision 3's profile.
        let mut row = legacy_row();
        row.catalog_id = Some("industrial_fuel_refinery.twin-p2".into());
        row.package_revision = 2;
        let commit = row.commit_event(Some(&registry));
        assert_eq!(
            commit.catalog_id.as_deref(),
            Some("industrial_fuel_refinery.twin-p3"),
            "recalled revision remaps to its fix profile"
        );
        assert_eq!(commit.package_revision, 3);
        assert_eq!(commit.recall_from, Some(2));
        assert_eq!(commit.recall_reason.as_deref(), Some("blocked door"));

        // The committed site carries the pin and note; capture writes them back out.
        let mut world = World::new();
        world.spawn((
            ConstructionSite {
                site_id: commit.site_id.0,
                owner: commit.owner,
                archetype: commit.archetype,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            SiteFootprint {
                tiles: vec![IVec2::new(10, 20), IVec2::new(11, 20)],
                layer: commit.layer,
            },
            BuildingDefinitionRef { catalog_id: "industrial_fuel_refinery.twin-p3".into() },
            SitePackagePin {
                package_revision: 3,
                recall_from: Some(2),
                recall_reason: Some("blocked door".into()),
            },
            SiteRecallNote { from_revision: 2, to_revision: 3, reason: "blocked door".into() },
        ));
        let mut query = bevy::ecs::system::SystemState::<Query<(
            &ConstructionSite,
            &SiteFootprint,
            Option<&BuildingDefinitionRef>,
            Option<&SiteResourceManifest>,
            Option<&PlannedSite>,
            Option<&SitePackagePin>,
            Option<&SiteRecallNote>,
            Option<&StudioEquipmentState>,
        )>>::new(&mut world);
        let saved = ConstructionSitesOverlaySnapshot::capture(&query.get(&world).unwrap());
        let row = &saved.sites[0];
        assert_eq!(row.catalog_id.as_deref(), Some("industrial_fuel_refinery.twin-p3"));
        assert_eq!(row.package_revision, 3);
        assert_eq!(row.recall_from, Some(2));
        assert_eq!(row.recall_reason.as_deref(), Some("blocked door"));

        // A second save re-commits the already-fixed site without re-triggering a recall, but the
        // note is preserved so the applied recall is still recorded.
        let again = row.commit_event(Some(&registry));
        assert_eq!(again.catalog_id.as_deref(), Some("industrial_fuel_refinery.twin-p3"));
        assert_eq!(again.package_revision, 3);
        assert_eq!(again.recall_from, Some(2));
        assert_eq!(again.recall_reason.as_deref(), Some("blocked door"));
    }
}
