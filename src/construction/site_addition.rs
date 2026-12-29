//! Additive equipment on a pinned Studio design.
//!
//! A design with no `expansion` mask accepts no additions. The plant card only sends a request.
//! Construction rechecks the mask, occupancy and current works, then opens one works order.
//! Output changes only when that order commissions.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::building_definitions::{studio_package_id, BuildingDefinitionRegistry};
use super::corridor_works::{supply_works_bill, WorksBillRow, WorksMaterial, WorksSupplyPass};
use super::site_upgrade::SiteUpgradeBook;
use super::studio_entrance::EquipmentSpecBook;
use super::studio_equipment_state::StudioEquipmentInstance;
use crate::economy::logistics::orders::model::{OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    FactionSlot, LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::resource_flow::ResourceFlowNode;
use crate::entities::production::core::InstalledProductionCapacity;
use crate::strategic::{ConstructionSite, PlannedSite};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Half-open bay rectangle `[x0, x1) × [y0, y1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpansionRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl ExpansionRect {
    #[must_use]
    pub fn contains_footprint(self, x: u32, y: u32, w: u32, d: u32) -> bool {
        x >= self.x0 && y >= self.y0 && x.saturating_add(w) <= self.x1 && y.saturating_add(d) <= self.y1
    }
}

/// Read the published expansion mask. A missing or empty mask means no additions.
#[must_use]
pub fn parse_expansion_mask(layout: &Value) -> Vec<ExpansionRect> {
    let Some(block) = layout.get("expansion") else {
        return Vec::new();
    };
    let rows = block
        .get("rects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for row in rows {
        let Some(vals) = row.as_array() else { continue };
        if vals.len() != 4 {
            continue;
        }
        let nums: Option<Vec<u32>> = vals.iter().map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok())).collect();
        let Some(n) = nums else { continue };
        if n[2] > n[0] && n[3] > n[1] {
            out.push(ExpansionRect { x0: n[0], y0: n[1], x1: n[2], y1: n[3] });
        }
    }
    out
}

/// Pieces commissioned onto one site. Identity is never reused.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteEquipmentAdditions {
    pub next_seq: u32,
    pub instances: Vec<StudioEquipmentInstance>,
}

impl SiteEquipmentAdditions {
    fn alloc_id(&mut self) -> String {
        self.next_seq = self.next_seq.saturating_add(1);
        format!("add{}", self.next_seq)
    }
}

/// Design instances plus this site's commissioned additions.
#[must_use]
pub fn site_instances(
    design: &[StudioEquipmentInstance],
    added: Option<&SiteEquipmentAdditions>,
) -> Vec<StudioEquipmentInstance> {
    let mut out = design.to_vec();
    if let Some(added) = added {
        out.extend(added.instances.iter().cloned());
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteAdditionRequest {
    pub request_id: u64,
    pub site: Entity,
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    pub owner_slot: u8,
    pub layout_generation: u32,
    /// Pinned package revision captured when the piece was chosen.
    pub package_revision: u32,
}

#[derive(Resource, Debug, Default)]
pub struct SiteAdditionQueue {
    pub requests: Vec<SiteAdditionRequest>,
    pub cancel: Vec<(Entity, Entity)>,
    pub next_request: u64,
}

impl SiteAdditionQueue {
    pub fn push(&mut self, mut request: SiteAdditionRequest) -> u64 {
        self.next_request = self.next_request.saturating_add(1);
        request.request_id = self.next_request;
        let id = request.request_id;
        self.requests.push(request);
        id
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SiteAdditionWorks {
    pub id: u64,
    pub request_id: u64,
    pub target: Entity,
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    pub owner: OwnerId,
    pub at: Vec2,
    pub bill: Vec<WorksMaterial>,
    pub last_source: Option<SiteId>,
    pub site: Option<SiteId>,
    pub supplied: bool,
    pub build_left_s: f32,
    pub waiting: bool,
    pub shortage: String,
    pub package_revision: u32,
}

/// Called-off addition works that already received material. The drop stays on site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteAdditionLeftover {
    pub works_id: u64,
    pub at: Vec2,
    pub owner: OwnerId,
}

/// Map marks for the plot editor. Presentation only; construction publishes the tiles.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct PlotPlacementPreview {
    pub yard: Vec<IVec2>,
    pub piece: Vec<IVec2>,
    pub ports: Vec<IVec2>,
    pub valid: bool,
    pub locked: bool,
}

#[derive(Resource, Debug, Default)]
pub struct SiteAdditionBook {
    pub works: Vec<SiteAdditionWorks>,
    pub commissioned: Vec<(u64, StudioEquipmentInstance)>,
    pub leftovers: Vec<SiteAdditionLeftover>,
    pub last_refusal: Option<(Entity, String)>,
    pub revision: u64,
    pub next_works: u64,
}

impl SiteAdditionBook {
    #[must_use]
    pub fn busy_on(&self, site: Entity) -> bool {
        self.works.iter().any(|w| w.target == site)
    }

    #[must_use]
    pub fn works_on(&self, site: Entity) -> Option<&SiteAdditionWorks> {
        self.works.iter().find(|w| w.target == site)
    }
}

/// A same-count layout change is not enough. The pinned revision must still match.
#[must_use]
pub fn addition_revision_problem(pinned: Option<u32>, requested: u32) -> Option<String> {
    match pinned {
        Some(revision) if revision == requested => None,
        Some(_) => Some("The site's pinned revision has changed".into()),
        None => Some("Site has no pinned revision".into()),
    }
}

/// Why a preview or order is refused. `None` means the placement is currently legal.
#[must_use]
pub fn addition_problem(
    mask: &[ExpansionRect],
    layout_w: u32,
    layout_d: u32,
    specs: &EquipmentSpecBook,
    occupied: &[StudioEquipmentInstance],
    reserved: &[(u32, u32, u32, u32)],
    piece_id: &str,
    x: u32,
    y: u32,
    turn: u8,
) -> Option<String> {
    if mask.is_empty() {
        return Some("This design has no expansion yard".into());
    }
    if turn > 3 {
        return Some("Turn must be a quarter turn".into());
    }
    let Some(spec) = specs.pieces.get(piece_id) else {
        return Some(format!("Unknown piece {piece_id}"));
    };
    let (w, d) = spec.footprint(turn);
    if x.saturating_add(w) > layout_w || y.saturating_add(d) > layout_d {
        return Some("Footprint leaves the lot".into());
    }
    if !mask.iter().any(|rect| rect.contains_footprint(x, y, w, d)) {
        return Some("Footprint is outside the expansion yard".into());
    }
    let overlaps = |ox: u32, oy: u32, ow: u32, od: u32| x < ox + ow && ox < x + w && y < oy + od && oy < y + d;
    for inst in occupied {
        let Some(other) = specs.pieces.get(&inst.piece_id) else { continue };
        let (ow, od) = other.footprint(inst.turn);
        if overlaps(inst.x, inst.y, ow, od) {
            return Some(format!("Overlaps {}", inst.piece_id));
        }
    }
    for &(ox, oy, ow, od) in reserved {
        if overlaps(ox, oy, ow, od) {
            return Some("Those bays are already reserved".into());
        }
    }
    None
}

fn layout_size(registry: &BuildingDefinitionRegistry, catalog_id: &str) -> (u32, u32) {
    registry
        .get(catalog_id)
        .map(|def| (def.footprint.width.saturating_mul(4), def.footprint.depth.saturating_mul(4)))
        .unwrap_or((0, 0))
}

fn bill_for(specs: &EquipmentSpecBook, piece_id: &str) -> Vec<WorksMaterial> {
    let cost = specs.numbers(piece_id).map(|n| n.install_cost).unwrap_or(1).max(1);
    let m = crate::strategic::SiteResourceManifest::bill_for_construction_cost(cost);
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

pub(crate) fn build_seconds(specs: &EquipmentSpecBook, piece_id: &str) -> f32 {
    let labour = specs.numbers(piece_id).map(|n| n.install_labour).unwrap_or(1).max(1);
    (labour as f32 * 10.0).max(30.0)
}

/// Slowest required stage limits capacity. A missing rate stays unknown.
#[must_use]
pub fn installed_capacity(specs: &EquipmentSpecBook, catalog_id: &str, pieces: &[StudioEquipmentInstance]) -> Option<f32> {
    let stages = specs.kit_stages(studio_package_id(catalog_id)).or_else(|| specs.kit_stages(catalog_id))?;
    if stages.required.is_empty() {
        return None;
    }
    let mut rates = Vec::new();
    for (_, ids) in &stages.required {
        let units: Vec<_> = pieces.iter().filter(|p| ids.iter().any(|id| id == &p.piece_id)).collect();
        if units.is_empty() {
            return Some(0.0);
        }
        let mut sum = 0.0;
        for unit in units {
            let rate = specs.numbers(&unit.piece_id).and_then(|n| n.rated_capacity_per_tick)?;
            if !rate.is_finite() || rate < 0.0 {
                return None;
            }
            sum += rate;
        }
        rates.push(sum);
    }
    rates.into_iter().reduce(f32::min)
}

pub fn execute_site_addition_requests_system(
    mut queue: ResMut<SiteAdditionQueue>,
    mut book: ResMut<SiteAdditionBook>,
    upgrades: Option<Res<SiteUpgradeBook>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(
        &ConstructionSite,
        &PlannedSite,
        Option<&SiteEquipmentAdditions>,
        Option<&crate::economy::activation::BuildingDefinitionRef>,
        Option<&crate::strategic::SitePackagePin>,
    )>,
    owners: Query<&FactionSlot>,
) {
    for (site, requester) in std::mem::take(&mut queue.cancel) {
        if !sites.get(site).is_ok_and(|(s, ..)| s.owner == requester) {
            book.last_refusal = Some((site, "Cannot cancel work on an unowned site".into()));
            book.revision = book.revision.wrapping_add(1);
            continue;
        }
        cancel_addition(&mut book, site);
    }
    if queue.requests.is_empty() {
        return;
    }
    let Some(registry) = registry else { return };
    let specs = registry.equipment_specs();
    for req in std::mem::take(&mut queue.requests) {
        let refuse = |book: &mut SiteAdditionBook, reason: String| {
            book.last_refusal = Some((req.site, reason));
            book.revision = book.revision.wrapping_add(1);
        };
        let Ok((site, planned, added, def_ref, pin)) = sites.get(req.site) else {
            refuse(&mut book, "Site is gone".into());
            continue;
        };
        if owners.get(site.owner).map_or(0, |slot| slot.0) != req.owner_slot {
            refuse(&mut book, "Site belongs to another faction".into());
            continue;
        }
        if !site.phase.is_built() {
            refuse(&mut book, "Site is not built yet".into());
            continue;
        }
        if book.busy_on(req.site) || upgrades.as_ref().is_some_and(|u| u.busy_on(req.site)) {
            refuse(&mut book, "Site works are already under way".into());
            continue;
        }
        if book.works.iter().any(|w| w.request_id == req.request_id) {
            refuse(&mut book, "That order was already accepted".into());
            continue;
        }
        let Some(catalog_id) = def_ref.map(|d| d.catalog_id.as_str()).or(planned.catalog_id.as_deref()) else {
            refuse(&mut book, "Site has no pinned design".into());
            continue;
        };
        if req.layout_generation != added.map_or(0, |a| a.next_seq) {
            refuse(&mut book, "Plot changed. Review the placement again.".into());
            continue;
        }
        if let Some(reason) = addition_revision_problem(pin.map(|p| p.package_revision), req.package_revision) {
            refuse(&mut book, reason);
            continue;
        }
        let mask = registry.expansion_mask(catalog_id);
        let (layout_w, layout_d) = layout_size(&registry, catalog_id);
        let design = registry.equipment_instances(catalog_id);
        let occupied = site_instances(design, added);
        let reserved: Vec<_> = book
            .works
            .iter()
            .filter(|w| w.target == req.site)
            .filter_map(|w| {
                let spec = specs.pieces.get(&w.piece_id)?;
                let (fw, fd) = spec.footprint(w.turn);
                Some((w.x, w.y, fw, fd))
            })
            .collect();
        if let Some(reason) = addition_problem(
            mask, layout_w, layout_d, specs, &occupied, &reserved, &req.piece_id, req.x, req.y, req.turn,
        ) {
            refuse(&mut book, reason);
            continue;
        }
        let at = Vec2::new(planned.origin.x as f32, planned.origin.z as f32);
        book.next_works = book.next_works.saturating_add(1);
        let works_id = book.next_works;
        book.works.push(SiteAdditionWorks {
            id: works_id,
            request_id: req.request_id,
            target: req.site,
            piece_id: req.piece_id.clone(),
            x: req.x,
            y: req.y,
            turn: req.turn,
            owner: OwnerId(req.owner_slot),
            at,
            bill: bill_for(specs, &req.piece_id),
            last_source: None,
            site: None,
            supplied: false,
            build_left_s: build_seconds(specs, &req.piece_id),
            waiting: true,
            shortage: "Waiting for materials".into(),
            package_revision: req.package_revision,
        });
        book.last_refusal = None;
        book.revision = book.revision.wrapping_add(1);
    }
}

pub fn sync_site_addition_works_sites_system(
    mut commands: Commands,
    book: Res<SiteAdditionBook>,
    sites: Query<(Entity, &SiteAdditionWorksSite)>,
) {
    if !book.is_changed() {
        return;
    }
    let live: Vec<u64> = book
        .works
        .iter()
        .filter(|w| !w.supplied)
        .map(|w| w.id)
        .chain(book.leftovers.iter().map(|l| l.works_id))
        .collect();
    for (entity, marker) in &sites {
        if !live.contains(&marker.works_id) {
            commands.entity(entity).despawn();
        }
    }
    let have: Vec<u64> = sites.iter().map(|(_, m)| m.works_id).collect();
    for leftover in book.leftovers.iter().filter(|l| !have.contains(&l.works_id)) {
        let at_m = leftover.at * TILE_METRES_GAMEPLAY;
        let name = format!("Addition works {}", leftover.works_id);
        commands.spawn((
            Name::new(name.clone()),
            SiteAdditionWorksSite { works_id: leftover.works_id },
            LogisticsOrderSite {
                name,
                owner: leftover.owner,
                role: crate::economy::logistics::orders::snapshot::SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
    }
    let have: Vec<u64> = sites.iter().map(|(_, m)| m.works_id).collect();
    for works in book.works.iter().filter(|w| !w.supplied && !have.contains(&w.id)) {
        let at_m = works.at * TILE_METRES_GAMEPLAY;
        let name = format!("Addition works {}", works.id);
        commands.spawn((
            Name::new(name.clone()),
            SiteAdditionWorksSite { works_id: works.id },
            LogisticsOrderSite {
                name,
                owner: works.owner,
                role: crate::economy::logistics::orders::snapshot::SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
    }
}

#[derive(Component)]
pub struct SiteAdditionWorksSite {
    pub works_id: u64,
}

pub fn supply_site_addition_works_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<SiteAdditionBook>,
    sites: Query<(&SiteAdditionWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<std::collections::HashMap<(SiteId, String), u32>>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else { return };
    if snapshot.is_changed() {
        asked.clear();
    }
    if clock.due == 0 {
        return;
    }
    let site_of: std::collections::BTreeMap<u64, SiteId> = sites.iter().map(|(w, id)| (w.works_id, id.0)).collect();
    let works_sites: Vec<SiteId> = site_of.values().copied().collect();
    let mut pass = WorksSupplyPass {
        snap: &snapshot.0,
        works_sites: &works_sites,
        asked: &mut asked,
        requests: &mut requests,
    };
    let mut changed = false;
    for works in book.works.iter_mut().filter(|w| !w.supplied) {
        let Some(&site) = site_of.get(&works.id) else { continue };
        works.site = Some(site);
        let row = WorksBillRow {
            owner: works.owner,
            mid: works.at,
            bill: &mut works.bill,
            last_source: &mut works.last_source,
            closed: &mut works.supplied,
        };
        let (delivered, _) = supply_works_bill(row, site, &mut pass);
        if delivered {
            works.waiting = false;
            works.shortage.clear();
            changed = true;
        } else {
            works.waiting = !works.supplied;
            works.shortage = "Waiting for materials".into();
        }
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

pub fn complete_site_additions_system(
    mut commands: Commands,
    clock: Res<SimStepClock>,
    mut book: ResMut<SiteAdditionBook>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    mut sites: Query<(
        Entity,
        &PlannedSite,
        Option<&mut SiteEquipmentAdditions>,
        Option<&mut ResourceFlowNode>,
        Option<&mut crate::construction::studio_equipment_state::StudioEquipmentState>,
        Option<&crate::economy::activation::BuildingDefinitionRef>,
    )>,
    pins: Query<&crate::strategic::SitePackagePin>,
) {
    if book.works.is_empty() {
        return;
    }
    let dt = clock.step_micros.saturating_mul(u64::from(clock.due)) as f32 * 1e-6;
    let mut done = Vec::new();
    for works in &mut book.works {
        if !works.supplied {
            continue;
        }
        works.build_left_s = (works.build_left_s - dt).max(0.0);
        if works.build_left_s > 0.0 {
            continue;
        }
        done.push(works.id);
    }
    if done.is_empty() {
        if dt > 0.0 {
            book.revision = book.revision.wrapping_add(1);
        }
        return;
    }
    let Some(registry) = registry else { return };
    for id in done {
        let Some(works) = book.works.iter().find(|w| w.id == id).cloned() else { continue };
        let Ok((entity, planned, added, node, equipment, def_ref)) = sites.get_mut(works.target) else {
            book.works.retain(|w| w.id != id);
            continue;
        };
        let catalog = def_ref
            .map(|d| d.catalog_id.clone())
            .or_else(|| planned.catalog_id.clone())
            .unwrap_or_default();
        let pinned = pins.get(works.target).ok().map(|p| p.package_revision);
        let mask = registry.expansion_mask(&catalog);
        let (layout_w, layout_d) = layout_size(&registry, &catalog);
        let design = registry.equipment_instances(&catalog);
        let occupied = site_instances(design, added.as_ref().map(|a| &**a));
        let blocked = addition_revision_problem(pinned, works.package_revision).or_else(|| {
            addition_problem(
                mask,
                layout_w,
                layout_d,
                registry.equipment_specs(),
                &occupied,
                &[],
                &works.piece_id,
                works.x,
                works.y,
                works.turn,
            )
        });
        if let Some(reason) = blocked {
            book.last_refusal = Some((works.target, reason));
            if works.bill.iter().any(|m| m.delivered > 0.0) {
                book.leftovers.push(SiteAdditionLeftover {
                    works_id: works.id,
                    at: works.at,
                    owner: works.owner,
                });
            }
            book.works.retain(|w| w.id != id);
            book.revision = book.revision.wrapping_add(1);
            continue;
        }
        let mut additions = added.map(|a| a.clone()).unwrap_or_default();
        let instance = StudioEquipmentInstance {
            instance_id: additions.alloc_id(),
            piece_id: works.piece_id.clone(),
            x: works.x,
            y: works.y,
            turn: works.turn,
        };
        additions.instances.push(instance.clone());
        if let Some(mut equipment) = equipment {
            equipment.adopt_piece(&instance.instance_id, &instance.piece_id);
        } else {
            let mut equipment = crate::construction::studio_equipment_state::StudioEquipmentState::default();
            equipment.adopt_piece(&instance.instance_id, &instance.piece_id);
            commands.entity(entity).insert(equipment);
        }
        let pieces = site_instances(registry.equipment_instances(&catalog), Some(&additions));
        if let Some(capacity) = installed_capacity(registry.equipment_specs(), &catalog, &pieces) {
            if let Some(mut node) = node {
                node.throughput_limit = capacity;
            }
            commands.entity(entity).insert(InstalledProductionCapacity(capacity.max(0.0)));
        }
        commands.entity(entity).insert(additions);
        book.commissioned.push((works.target.to_bits(), instance));
        book.works.retain(|w| w.id != id);
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Save row for one site's additions and any open works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteAdditions {
    pub site_id: u64,
    pub next_seq: u32,
    pub instances: Vec<StudioEquipmentInstance>,
    #[serde(default)]
    pub works: Option<SavedSiteAdditionWorks>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteAdditionWorks {
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    pub bill: Vec<WorksMaterial>,
    pub supplied: bool,
    pub build_left_s: f32,
    #[serde(default)]
    pub package_revision: u32,
}

fn cancel_addition(book: &mut SiteAdditionBook, site: Entity) {
    let Some(works) = book.works.iter().find(|w| w.target == site).cloned() else {
        return;
    };
    book.works.retain(|w| w.target != site);
    if works.bill.iter().any(|m| m.delivered > 0.0) {
        book.leftovers.push(SiteAdditionLeftover {
            works_id: works.id,
            at: works.at,
            owner: works.owner,
        });
    }
    book.revision = book.revision.wrapping_add(1);
}

/// Paint the yard, piece footprint and ports after the frame clear.
pub fn sync_plot_placement_visual_requests(
    preview: Res<PlotPlacementPreview>,
    mut requests: ResMut<crate::construction::ConstructionVisualRequests>,
) {
    let yard = crate::gui::UiRgba { r: 70, g: 170, b: 120, a: 180 };
    let piece = if preview.valid {
        crate::gui::UiRgba { r: 80, g: 210, b: 120, a: 220 }
    } else {
        crate::gui::UiRgba { r: 220, g: 70, b: 60, a: 220 }
    };
    let port = crate::gui::UiRgba { r: 240, g: 210, b: 70, a: 230 };
    for tile in &preview.yard {
        requests.mark(*tile, 0.35, yard);
    }
    for tile in &preview.piece {
        requests.mark(*tile, if preview.locked { 1.0 } else { 0.7 }, piece);
    }
    for tile in &preview.ports {
        requests.mark(*tile, 1.0, port);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specs() -> EquipmentSpecBook {
        EquipmentSpecBook::load_default()
    }

    #[test]
    fn missing_mask_refuses_additions() {
        let specs = specs();
        let mask = parse_expansion_mask(&serde_json::json!({}));
        assert!(mask.is_empty());
        let reason = addition_problem(&mask, 108, 72, &specs, &[], &[], "hydrocracker_block", 39, 45, 0);
        assert_eq!(reason.as_deref(), Some("This design has no expansion yard"));
    }

    #[test]
    fn hydrocracker_fits_the_compact_yard_and_a_second_claim_conflicts() {
        let specs = specs();
        let mask = parse_expansion_mask(&serde_json::json!({ "expansion": { "rects": [[33, 43, 57, 59]] } }));
        assert_eq!(mask.len(), 1);
        assert!(addition_problem(&mask, 112, 76, &specs, &[], &[], "hydrocracker_block", 39, 45, 0).is_none());
        assert!(addition_problem(&mask, 108, 72, &specs, &[], &[], "hydrocracker_block", 39, 45, 0).is_none());
        assert_eq!(
            addition_revision_problem(Some(4), 4),
            None
        );
        assert_eq!(
            addition_revision_problem(Some(5), 4).as_deref(),
            Some("The site's pinned revision has changed")
        );
        let spec = specs.pieces.get("hydrocracker_block").expect("hydrocracker");
        let (w, d) = spec.footprint(0);
        let reserved = [(39, 45, w, d)];
        let reason = addition_problem(&mask, 112, 76, &specs, &[], &reserved, "hydrocracker_block", 39, 45, 0);
        assert_eq!(reason.as_deref(), Some("Those bays are already reserved"));
    }

    #[test]
    fn footprint_outside_the_yard_is_refused() {
        let specs = specs();
        let mask = parse_expansion_mask(&serde_json::json!({ "expansion": { "rects": [[33, 43, 57, 59]] } }));
        let reason = addition_problem(&mask, 112, 76, &specs, &[], &[], "hydrocracker_block", 2, 2, 0);
        assert_eq!(reason.as_deref(), Some("Footprint is outside the expansion yard"));
    }

    #[test]
    fn cancelling_after_partial_delivery_keeps_the_drop() {
        let mut book = SiteAdditionBook::default();
        book.works.push(SiteAdditionWorks {
            id: 3,
            request_id: 3,
            target: Entity::PLACEHOLDER,
            piece_id: "hydrocracker_block".into(),
            x: 39,
            y: 45,
            turn: 0,
            owner: OwnerId(0),
            at: Vec2::new(10.0, 12.0),
            bill: vec![WorksMaterial { cargo: "Steel".into(), needed: 4.0, delivered: 1.0 }],
            last_source: None,
            site: None,
            supplied: false,
            build_left_s: 30.0,
            waiting: false,
            shortage: String::new(),
            package_revision: 1,
        });
        cancel_addition(&mut book, Entity::PLACEHOLDER);
        assert!(book.works.is_empty());
        assert_eq!(book.leftovers.len(), 1);
    }
}
