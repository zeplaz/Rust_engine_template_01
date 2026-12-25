//! Repair of damaged buildings and dams (REPAIR-BILL), and clearing rubble so pads can be rebuilt.
//!
//! order (card button / AI → [`SiteRepairQueue`]) → bill (the building's cost times the share that is
//! lost) → trucks bring it to a works site at the building (the shared works kernel) → the crew puts
//! back one footprint tile after another, never more than the delivered material covers
//! ([`advance_site_repairs_system`]). More damage while the crew works makes the bill larger. The crew
//! waits while the building burns or stands in a flood; water through a dam's gap slows it down.
//! Calling a repair off sends the unused material back.
//!
//! Rubble pads: grade positive ground deltas back to flat (and drop debris route blocks) so the
//! construction funnel can commit again.
//!
//! Bridge / road / power repair stays in their own modules; this is the building / dam path.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

use super::building_definitions::BuildingDefinitionRegistry;
use super::corridor_works::{send_material_back, supply_works_bill, WorksBillRow, WorksMaterial, WorksSupplyPass};
use super::dam_barrier::{dam_def_has_powerhouse, dam_powerhouse_tiles, DamBody, DamControl, POWERHOUSE_FLOOD_DEPTH_M};
use super::demolish::{
    destructible_stage_from_integrity, DestructibleDamage, DestructibleDamageStage, SiteColumnIntegrity,
    DESTRUCTIBLE_COLLAPSE_INTEGRITY,
};
use super::disaster_proxy::{flood_at_footprint_tile, flood_effective_depth_m, FLOOD_FOUNDATION_DEPTH_M};
use super::site_staging::{choose_staging_area, SiteStagingArea};
use super::structural_role::{SiteStructuralRoles, StructuralRole};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::construction_demand::{manifest_material, CONSTRUCTION_MATERIALS};
use crate::economy::logistics::orders::model::{CargoKind, OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    FactionSlot, LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::economy::logistics::DebrisRouteBlockBook;
use crate::render::pixel_world::DestructionMaskBook;
use crate::strategic::{ConstructionSite, SiteFootprint, SiteResourceManifest};
use crate::systems::fire::SiteFireState;
use crate::systems::sim_control::SimStepClock;
use crate::systems::water::WaterTileProbe;
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue, GroundDeltaBook};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Integrity from which a column counts as whole.
const WHOLE: f32 = 0.999;
/// Lost structure (in tiles) too small to order a repair for.
const NOTHING_LOST_TILES: f32 = 1e-3;
/// Tiles the delivered material may fall short by (rounding). New damage above it is billed.
const PAID_SLACK_TILES: f32 = 0.01;
/// Construction cost and crew time per footprint tile of a building without a catalog row.
const PLAIN_COST_PER_TILE: u32 = 100;
const PLAIN_SECS_PER_TILE: f32 = 15.0;
/// Site heat (0..1) at which the crew keeps out.
const TOO_HOT_TO_WORK: f32 = 0.05;

/// What a building costs to put back, per whole footprint tile lost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepairRate {
    /// Units of each of [`CONSTRUCTION_MATERIALS`].
    pub per_tile: [f32; 4],
    pub secs_per_tile: f32,
    /// A wrecked powerhouse counts as this many tiles (0 without one).
    pub powerhouse_tiles: f32,
}

/// `share` of what a building with this construction bill took, by [`CONSTRUCTION_MATERIALS`].
fn material_share(bill: &SiteResourceManifest, share: f32) -> [f32; 4] {
    CONSTRUCTION_MATERIALS.map(|tag| manifest_material(bill, tag).0 * share)
}

/// The rate of a catalog building over `tiles` footprint tiles: its construction bill and time. A
/// hydro dam's cost above its plain dam is the powerhouse.
#[must_use]
pub fn repair_rate(catalog_id: Option<&str>, tiles: usize, registry: Option<&BuildingDefinitionRegistry>) -> RepairRate {
    let n = tiles.max(1) as f32;
    let Some((id, def, registry)) = catalog_id.zip(registry).and_then(|(id, r)| Some((id, r.get(id)?, r))) else {
        let per_tile = material_share(&SiteResourceManifest::bill_for_construction_cost(PLAIN_COST_PER_TILE), 1.0);
        return RepairRate { per_tile, secs_per_tile: PLAIN_SECS_PER_TILE, powerhouse_tiles: 0.0 };
    };
    let whole = def.construction_cost.max(1) as f32;
    let plain = dam_def_has_powerhouse(def)
        .then(|| registry.get(&id.replace("_hydro", "")))
        .flatten()
        .map_or(whole, |d| (d.construction_cost.max(1) as f32).min(whole));
    let bill = SiteResourceManifest::for_construction(def.construction_cost, def.construction_materials);
    RepairRate {
        per_tile: material_share(&bill, plain / whole / n),
        secs_per_tile: def.construction_time_ticks.max(1) as f32 / n,
        powerhouse_tiles: (whole - plain) / plain * n,
    }
}

impl RepairRate {
    /// Materials for `tiles` lost tiles.
    #[must_use]
    pub fn bill(&self, tiles: f32) -> Vec<WorksMaterial> {
        CONSTRUCTION_MATERIALS
            .iter()
            .zip(self.per_tile)
            .filter(|(_, per_tile)| *per_tile > 0.0)
            // A hair off, so a whole amount is not rounded up a unit.
            .map(|(cargo, per_tile)| WorksMaterial {
                cargo: (*cargo).into(),
                needed: (per_tile * tiles - 1e-3).ceil().max(1.0),
                delivered: 0.0,
            })
            .collect()
    }
}

/// Structure lost, in whole footprint tiles (a wrecked powerhouse counts as `rate.powerhouse_tiles`).
#[must_use]
pub fn lost_tiles(columns: Option<&SiteColumnIntegrity>, dam: Option<&DamBody>, rate: &RepairRate) -> f32 {
    let gone = |c: &[f32]| c.iter().filter(|i| **i < WHOLE).map(|i| 1.0 - i.clamp(0.0, 1.0)).sum::<f32>();
    match dam {
        Some(d) => gone(&d.column_integrity) + gone(&[d.powerhouse_integrity_01]) * rate.powerhouse_tiles,
        None => columns.map_or(0.0, |c| gone(&c.columns)),
    }
}

/// What the crew is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SiteRepairState {
    #[default]
    WaitingMaterials,
    Burning,
    Flooded,
    Working,
}

impl SiteRepairState {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WaitingMaterials => "waiting for materials",
            Self::Burning => "waiting for the fire to go out",
            Self::Flooded => "waiting for the water to go down",
            Self::Working => "crew at work",
        }
    }
}

/// One repair under way.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteRepair {
    pub target: Entity,
    /// Works site name; the same after a load, so its saved stock and orders come back to it.
    pub name: String,
    pub owner: OwnerId,
    /// Where the material is unloaded (tile units): beside the building, never in the gap that is
    /// being closed.
    pub at: Vec2,
    pub rate: RepairRate,
    /// Tiles the bill covers, and how many of them are back.
    pub planned: f32,
    pub restored: f32,
    /// Work done on the tile being put back.
    pub piece: f32,
    pub bill: Vec<WorksMaterial>,
    pub last_source: Option<SiteId>,
    /// All material is here.
    pub supplied: bool,
    /// Called off, or the building is gone: what was not used goes back.
    pub closing: bool,
    /// The used material has been taken from the works site (once, on closing).
    settled: bool,
    pub state: SiteRepairState,
}

impl SiteRepair {
    /// Scarcest delivered share of the bill.
    #[must_use]
    pub fn delivered_ratio(&self) -> f32 {
        self.bill.iter().filter(|m| m.needed > 0.0).map(|m| (m.delivered / m.needed).clamp(0.0, 1.0)).fold(1.0, f32::min)
    }

    /// Share of the ordered repair that is done.
    #[must_use]
    pub fn progress(&self) -> f32 {
        (self.restored / self.planned.max(1e-3)).clamp(0.0, 1.0)
    }

    /// The bill now covers `tiles`; what was delivered stays.
    fn plan_for(&mut self, tiles: f32) {
        self.planned = tiles;
        let mut bill = self.rate.bill(tiles);
        for m in &mut bill {
            m.delivered = self.bill.iter().find(|o| o.cargo == m.cargo).map_or(0.0, |o| o.delivered.min(m.needed));
        }
        self.supplied &= bill.iter().all(|m| m.delivered >= m.needed);
        self.bill = bill;
    }

    /// A called-off repair is wanted after all. Once its used material was taken from the works site,
    /// only what is still there counts towards a new bill.
    fn take_up_again(&mut self, lost: f32) {
        if self.settled {
            self.restored = 0.0;
            self.bill.clear();
            self.supplied = false;
        }
        self.plan_for(self.restored + lost);
    }
}

/// A repair in a save: the material is with its works site in the order book.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSiteRepair {
    pub owner_slot: u8,
    pub planned: f32,
    pub restored: f32,
    /// Called off: the unused material is on its way back.
    #[serde(default)]
    pub closing: bool,
    /// Where the material is unloaded; older saves pick it anew.
    #[serde(default)]
    pub at: Option<[f32; 2]>,
}

/// Orders for this module's one writer: repair a damaged site, or call its repair off.
#[derive(Resource, Debug, Default, Clone)]
pub struct SiteRepairQueue {
    pub entities: Vec<Entity>,
    pub cancel: Vec<Entity>,
    /// Repairs of a loaded save.
    pub restore: Vec<(Entity, SavedSiteRepair)>,
}

impl SiteRepairQueue {
    pub fn enqueue(&mut self, e: Entity) {
        if !self.entities.contains(&e) {
            self.entities.push(e);
        }
    }
}

/// Repairs under way, by `ConstructionSite::site_id`. Sole writer: the systems in this module.
#[derive(Resource, Debug, Default, Clone)]
pub struct SiteRepairBook {
    pub jobs: BTreeMap<u64, SiteRepair>,
    pub finished_total: u32,
    /// Finished this step: event-log reference and whether it is a dam.
    finished: Vec<(String, bool)>,
}

impl SiteRepairBook {
    /// The repair under way on `site` (not one being called off).
    #[must_use]
    pub fn for_site(&self, site: Entity) -> Option<&SiteRepair> {
        self.jobs.values().find(|j| j.target == site && !j.closing)
    }

    /// Counts a finished repair and hands it to the event log.
    pub(crate) fn note_finished(&mut self, at: String, dam: bool) {
        self.finished_total += 1;
        self.finished.push((at, dam));
    }

    #[must_use]
    pub fn to_save(&self, site_id: u64) -> Option<SavedSiteRepair> {
        let j = self.jobs.get(&site_id)?;
        // Once settled, the used material is gone from the works site: a load must not take it twice.
        let restored = if j.settled { 0.0 } else { j.restored };
        Some(SavedSiteRepair { owner_slot: j.owner.0, planned: j.planned, restored, closing: j.closing, at: Some(j.at.to_array()) })
    }
}

/// On a dam whose gap a repair crew holds: the sides of the gap are shored up, so it does not widen,
/// also while the crew waits for more material.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct DamGapHeld;

/// Where a repair of `tiles` takes its material: the building's own yard, else ground beside it.
fn drop_off(tiles: &[IVec2], yard: Option<&SiteStagingArea>) -> Vec2 {
    if let Some(yard) = yard {
        return yard.centre;
    }
    choose_staging_area(tiles, None, |t| t.x < 0 || t.y < 0).map_or_else(
        || tiles.iter().map(|t| t.as_vec2() + Vec2::splat(0.5)).sum::<Vec2>() / tiles.len().max(1) as f32,
        |pad| pad.centre,
    )
}

/// Works site of the repair of this `site_id`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteRepairWorksSite(pub u64);

/// Requests to clear rubble / crater heaps under footprint tiles (rebuild prep).
#[derive(Resource, Debug, Default, Clone)]
pub struct ClearRubbleQueue {
    pub tiles: Vec<IVec2>,
}

impl ClearRubbleQueue {
    pub fn enqueue_tiles(&mut self, tiles: impl IntoIterator<Item = IVec2>) {
        for t in tiles {
            if !self.tiles.contains(&t) {
                self.tiles.push(t);
            }
        }
    }
}

/// Restore a site's structural damage to intact (columns + ladder + dam body).
///
/// Returns how many columns were restored (0 if already intact / missing).
#[must_use]
pub fn repair_site_columns(
    columns: Option<&mut SiteColumnIntegrity>,
    damage: Option<&mut DestructibleDamage>,
    dam: Option<&mut DamBody>,
) -> u32 {
    let mut n = 0u32;
    if let Some(cols) = columns {
        for c in &mut cols.columns {
            if *c < 0.999 {
                *c = 1.0;
                n = n.saturating_add(1);
            }
        }
    }
    if let Some(dmg) = damage {
        if dmg.stage != DestructibleDamageStage::Intact {
            *dmg = DestructibleDamage::default();
            n = n.saturating_add(1);
        } else {
            // Columns can be worn with the ladder still Intact: forget that cause too.
            dmg.causes = Default::default();
        }
    }
    if let Some(body) = dam {
        let mut touched = false;
        for c in &mut body.column_integrity {
            if *c < 0.999 {
                *c = 1.0;
                touched = true;
            }
        }
        if body.integrity_01 < 0.999
            || body.damage_stage != DestructibleDamageStage::Intact
        {
            body.integrity_01 = 1.0;
            body.damage_stage = DestructibleDamageStage::Intact;
            touched = true;
        }
        if body.powerhouse_integrity_01 < 0.999 {
            body.powerhouse_integrity_01 = 1.0;
            touched = true;
        }
        body.powerhouse_causes = Default::default();
        if touched {
            n = n.saturating_add(1);
        }
    }
    n
}

/// Build a Grade op that flattens positive rubble heaps under `tiles` (and a 1-tile halo).
#[must_use]
pub fn clear_rubble_grade_cells(
    book: &GroundDeltaBook,
    tiles: &[IVec2],
) -> Vec<(IVec2, f32)> {
    if tiles.is_empty() || book.width == 0 {
        return Vec::new();
    }
    let mut cells = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &t in tiles {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let p = IVec2::new(t.x + dx, t.y + dz);
                if !seen.insert(p) {
                    continue;
                }
                // Loose heap only: graded fill under the site is its foundation, not rubble.
                let d = book.loose_at(p.x, p.y);
                if d > 0.05 {
                    // Negative grade cancels the heap (sole writer still drains via queue).
                    cells.push((p, -d));
                }
            }
        }
    }
    cells
}

/// Opens, calls off and (after a load) takes up repairs.
pub fn order_site_repairs_system(
    mut queue: ResMut<SiteRepairQueue>,
    mut book: ResMut<SiteRepairBook>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(
        &ConstructionSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
        Option<&SiteColumnIntegrity>,
        Option<&DamBody>,
        Option<&super::dam_works::DamWorks>,
        Option<&SiteStagingArea>,
    )>,
    slots: Query<&FactionSlot>,
    mut loaded: Local<Vec<(Entity, SavedSiteRepair)>>,
) {
    if queue.entities.is_empty() && queue.cancel.is_empty() && queue.restore.is_empty() && loaded.is_empty() {
        return;
    }
    let SiteRepairQueue { entities, cancel, restore } = std::mem::take(&mut *queue);
    // One frame later: the load puts the damage on the building in the frame it asks.
    let restore = std::mem::replace(&mut *loaded, restore);
    for e in cancel {
        if let Some(job) = book.jobs.values_mut().find(|j| j.target == e) {
            job.closing = true;
        }
    }
    let asked = entities.into_iter().map(|e| (e, None)).chain(restore.into_iter().map(|(e, s)| (e, Some(s))));
    for (e, saved) in asked {
        let Ok((site, fp, def, cols, dam, works, yard)) = sites.get(e) else {
            continue;
        };
        // A dam whose earthworks are open is not finished yet.
        if !site.phase.is_built() || fp.tiles.is_empty() || works.is_some_and(|w| !w.done()) {
            continue;
        }
        let rate = repair_rate(def.map(|d| d.catalog_id.as_str()), fp.tiles.len(), registry.as_deref());
        let lost = lost_tiles(cols, dam, &rate);
        let called_off = saved.is_some_and(|s| s.closing);
        if lost <= NOTHING_LOST_TILES && !called_off {
            continue;
        }
        if let Some(job) = book.jobs.get_mut(&site.site_id) {
            // Ordered again while its material was still on the way back.
            if std::mem::take(&mut job.closing) {
                job.take_up_again(lost);
            }
            continue;
        }
        let mut job = SiteRepair {
            target: e,
            name: format!("Repair works {}", site.site_id),
            owner: saved.map_or_else(|| slots.get(site.owner).map_or(OwnerId::PLAYER, |s| OwnerId(s.0)), |s| OwnerId(s.owner_slot)),
            at: saved.and_then(|s| s.at).map_or_else(|| drop_off(&fp.tiles, yard), Vec2::from_array),
            rate,
            planned: 0.0,
            restored: saved.map_or(0.0, |s| s.restored),
            piece: 0.0,
            bill: Vec::new(),
            last_source: None,
            supplied: false,
            closing: called_off,
            settled: false,
            state: SiteRepairState::default(),
        };
        job.plan_for(saved.map_or(lost, |s| s.planned.max(s.restored + lost)));
        book.jobs.insert(site.site_id, job);
    }
}

/// One works site per repair, there until the repair is done (a called-off one: until it is empty).
pub fn sync_site_repair_works_sites_system(
    mut commands: Commands,
    book: Res<SiteRepairBook>,
    sites: Query<(Entity, &SiteRepairWorksSite)>,
) {
    let mut have = HashSet::new();
    for (entity, s) in &sites {
        if !book.jobs.contains_key(&s.0) || !have.insert(s.0) {
            commands.entity(entity).despawn();
        }
    }
    for (id, job) in book.jobs.iter().filter(|(id, _)| !have.contains(*id)) {
        commands.spawn((
            Name::new(job.name.clone()),
            SiteRepairWorksSite(*id),
            LogisticsOrderSite {
                name: job.name.clone(),
                owner: job.owner,
                role: SiteRole::Construction,
                position_m: Some((job.at * TILE_METRES_GAMEPLAY).to_array()),
            },
        ));
    }
}

/// Books deliveries, sends runs for what is short (shared works kernel) and sends the unused material
/// of a called-off repair back.
pub fn supply_site_repairs_system(
    clock: Res<SimStepClock>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<SiteRepairBook>,
    sites: Query<(&SiteRepairWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<HashMap<(SiteId, String), u32>>,
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    if snapshot.is_changed() {
        asked.clear();
    }
    if clock.due == 0 || book.jobs.is_empty() {
        return;
    }
    let site_of: BTreeMap<u64, SiteId> = sites.iter().map(|(w, id)| (w.0, id.0)).collect();
    let works_sites: Vec<SiteId> = site_of.values().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    book.jobs.retain(|id, job| {
        // A works site just opened or loaded may not be registered yet: wait, so its stock is not dropped.
        let Some(site) = site_of.get(id).copied().filter(|s| pass.snap.site(*s).is_some()) else {
            return true;
        };
        if job.closing {
            if !std::mem::replace(&mut job.settled, true) {
                for m in &job.bill {
                    let amount = (m.needed * job.progress()).ceil() as u32;
                    pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::ConsumeStock {
                        site,
                        cargo: CargoKind::new(m.cargo.clone()),
                        amount,
                    }));
                }
            }
            return !send_material_back(job.owner, site, &mut pass);
        }
        // Taken up again: material not yet loaded for the way back stays.
        if std::mem::take(&mut job.settled) {
            for o in pass.snap.orders.iter().filter(|o| o.source == site && !o.status.is_terminal()) {
                pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
            }
        }
        if !job.supplied {
            let row = WorksBillRow {
                owner: job.owner,
                mid: job.at,
                bill: &mut job.bill,
                last_source: &mut job.last_source,
                closed: &mut job.supplied,
            };
            let _ = supply_works_bill(row, site, &mut pass);
        }
        true
    });
}

/// The tile the crew puts back next: load-bearing corners before the walls and floors they carry, then
/// from the sound part of the structure into the gap.
#[must_use]
fn next_piece(columns: &[f32], tiles: &[IVec2], roles: Option<&SiteStructuralRoles>) -> Option<usize> {
    let sound: Vec<IVec2> = columns.iter().zip(tiles).filter(|(c, _)| **c >= WHOLE).map(|(_, t)| *t).collect();
    let rank = |i: usize| match roles.and_then(|r| r.roles.get(i)) {
        Some(StructuralRole::Foundation) => 0,
        Some(StructuralRole::Column) => 1,
        _ => 2,
    };
    (0..columns.len().min(tiles.len())).filter(|i| columns[*i] < WHOLE).min_by_key(|&i| {
        let from_sound = sound.iter().map(|t| (*t - tiles[i]).abs().max_element()).min().unwrap_or(0);
        (rank(i), from_sound, i)
    })
}

/// Puts whole tiles back with `work` tiles' worth of crew time, as far as the delivered material goes.
/// `columns` ends with the powerhouse (weight `job.rate.powerhouse_tiles`) for a dam. Returns the
/// indices put back.
fn put_back(job: &mut SiteRepair, columns: &mut [f32], weight: &[f32], mut work: f32, next: impl Fn(&[f32]) -> Option<usize>) -> Vec<usize> {
    let mut done = Vec::new();
    let paid = job.delivered_ratio() * job.planned + PAID_SLACK_TILES;
    while let Some(i) = next(columns) {
        let missing = (1.0 - columns[i]) * weight[i];
        if job.restored + missing > paid {
            job.state = SiteRepairState::WaitingMaterials;
            break;
        }
        job.state = SiteRepairState::Working;
        job.piece += work;
        if job.piece < missing {
            break;
        }
        work = job.piece - missing;
        job.piece = 0.0;
        job.restored += missing;
        columns[i] = 1.0;
        done.push(i);
    }
    done
}

/// The crews' work of the steps due: tiles come back one after another ([`put_back`]).
#[allow(clippy::type_complexity)]
pub fn advance_site_repairs_system(
    mut commands: Commands,
    clock: Res<SimStepClock>,
    water: WaterTileProbe,
    mut book: ResMut<SiteRepairBook>,
    mut mask: Option<ResMut<DestructionMaskBook>>,
    mut clear: ResMut<ClearRubbleQueue>,
    mut sites: Query<(
        &SiteFootprint,
        Option<&mut SiteColumnIntegrity>,
        Option<&mut DestructibleDamage>,
        Option<&mut DamBody>,
        Option<&SiteStructuralRoles>,
        Option<&SiteFireState>,
        Option<&BuildingDefinitionRef>,
        Option<&mut DamControl>,
    )>,
) {
    if clock.due == 0 || book.jobs.is_empty() {
        return;
    }
    let dt_s = clock.step_secs() * clock.due as f32;
    let mut finished = Vec::new();
    book.jobs.retain(|_, job| {
        let Ok((fp, mut cols, mut dmg, mut dam, roles, fire, def, control)) = sites.get_mut(job.target) else {
            job.closing = true;
            return true;
        };
        // A building past saving leaves through the demolish funnel.
        if dam.is_none() && dmg.as_ref().is_some_and(|d| d.stage.is_terminal()) {
            job.closing = true;
        }
        if job.closing {
            if dam.is_some() {
                commands.entity(job.target).remove::<DamGapHeld>();
            }
            return true;
        }
        let lost = lost_tiles(cols.as_deref(), dam.as_deref(), &job.rate);
        if lost <= NOTHING_LOST_TILES {
            let _ = repair_site_columns(cols.as_deref_mut(), dmg.as_deref_mut(), dam.as_deref_mut());
            if let Some(mask) = mask.as_mut() {
                mask.clear_tiles(fp.tiles.iter().copied());
            }
            if dam.is_some() {
                commands.entity(job.target).remove::<DamGapHeld>();
            }
            // Damage tripped the turbines; the crew hands them back ready to run.
            for t in control.into_iter().flat_map(|c| &mut c.into_inner().turbines) {
                t.available01 = 1.0;
            }
            let kind = if dam.is_some() { "dam" } else { "building" };
            finished.extend(crate::sim::effects::player_event_site_ref(kind, Some(fp)).map(|at| (at, dam.is_some())));
            return false;
        }
        // Hit again since the bill was made.
        if job.restored + lost > job.planned + PAID_SLACK_TILES * 0.5 {
            let tiles = job.restored + lost;
            job.plan_for(tiles);
        }
        // The shoring is not saved: a gap with tiles already back is held again, also while waiting.
        if dam.is_some() && job.restored > 0.0 {
            commands.entity(job.target).insert(DamGapHeld);
        }
        if fire.is_some_and(|f| f.heat_mean > TOO_HOT_TO_WORK) {
            job.state = SiteRepairState::Burning;
            return true;
        }
        let mut work = dt_s / job.rate.secs_per_tile.max(1e-3);
        let begun = job.restored > 0.0;
        let back = if let Some(dam) = dam.as_deref_mut() {
            let current = fp.tiles.iter().map(|t| water.flow(*t).length()).fold(0.0, f32::max);
            work /= 1.0 + current;
            dam.ensure_columns(fp.tiles.len());
            let n = dam.column_integrity.len();
            let mut all = dam.column_integrity.clone();
            all.push(dam.powerhouse_integrity_01);
            let mut weight = vec![1.0; n];
            weight.push(job.rate.powerhouse_tiles);
            // Water that would wreck the powerhouse again keeps the crew off it.
            let house_dry = !dam.powerhouse
                || dam_powerhouse_tiles(&fp.tiles, dam.downstream).into_iter().all(|t| water.depth_m(t) <= POWERHOUSE_FLOOD_DEPTH_M);
            let back = put_back(job, &mut all, &weight, work, |c| {
                next_piece(&c[..n], &fp.tiles, None).or_else(|| (house_dry && c[n] < WHOLE).then_some(n))
            });
            if !house_dry && all[..n].iter().all(|c| *c >= WHOLE) {
                job.state = SiteRepairState::Flooded;
            }
            dam.powerhouse_integrity_01 = all[n];
            all.truncate(n);
            if !back.is_empty() {
                dam.integrity_01 = all.iter().sum::<f32>() / n.max(1) as f32;
                dam.column_integrity = all;
            }
            if job.state == SiteRepairState::Working {
                commands.entity(job.target).insert(DamGapHeld);
            }
            back
        } else if let Some(cols) = cols.as_deref_mut() {
            cols.ensure_len(fp.tiles.len());
            let by_design = super::preview_commit_guard::building_may_occupy_water(def.map(|d| d.catalog_id.as_str()));
            let tiles: HashSet<IVec2> = fp.tiles.iter().copied().collect();
            let flooded = !by_design
                && fp.tiles.iter().any(|t| {
                    let (depth, speed) = flood_at_footprint_tile(&water, *t, &tiles);
                    flood_effective_depth_m(depth, speed) >= FLOOD_FOUNDATION_DEPTH_M
                });
            if flooded {
                job.state = SiteRepairState::Flooded;
                return true;
            }
            let weight = vec![1.0; cols.columns.len()];
            let back = put_back(job, &mut cols.columns, &weight, work, |c| next_piece(c, &fp.tiles, roles));
            if let (Some(dmg), false) = (dmg.as_deref_mut(), back.is_empty()) {
                // Repair never makes the stage worse, however little of the building stands.
                let stage = destructible_stage_from_integrity(cols.mean(), DESTRUCTIBLE_COLLAPSE_INTEGRITY);
                if stage.rank() < dmg.stage.rank() {
                    dmg.stage = stage;
                }
            }
            back
        } else {
            Vec::new()
        };
        if !begun && (job.state == SiteRepairState::Working || !back.is_empty()) {
            clear.enqueue_tiles(fp.tiles.iter().copied());
        }
        if let Some(mask) = mask.as_mut() {
            mask.clear_tiles(back.iter().filter_map(|i| fp.tiles.get(*i)).copied());
        }
        true
    });
    for (at, dam) in finished {
        book.note_finished(at, dam);
    }
}

/// A finished repair closes its trouble in the player's event list.
pub fn log_finished_site_repairs_system(
    mut book: ResMut<SiteRepairBook>,
    mut log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
) {
    use crate::sim::effects::{push_recovery_row, PlayerEventCategory, BUILDING_REPAIRED_LABEL, DAM_REPAIRED_LABEL};
    if book.finished.is_empty() {
        return;
    }
    for (at, dam) in std::mem::take(&mut book.finished) {
        bevy::log::info!(target: "construction::site_repair", site = %at, "structure repaired");
        if let Some(log) = log.as_deref_mut() {
            let label = if dam { DAM_REPAIRED_LABEL } else { BUILDING_REPAIRED_LABEL };
            push_recovery_row(log, tick.as_ref().map_or(0, |t| t.0), PlayerEventCategory::Build, at, label);
        }
    }
}

/// Drops the old world's repairs and works sites on a play load, before the order sim gives its saved
/// sites out again.
pub fn clear_site_repairs_on_play_load(
    mut commands: Commands,
    flag: Res<crate::io::save::PlayHydrateResetRequested>,
    mut book: ResMut<SiteRepairBook>,
    mut queue: ResMut<SiteRepairQueue>,
    sites: Query<Entity, With<SiteRepairWorksSite>>,
) {
    if flag.0 {
        *book = SiteRepairBook::default();
        *queue = SiteRepairQueue::default();
        for e in &sites {
            commands.entity(e).despawn();
        }
    }
}

/// Drain [`ClearRubbleQueue`]: flatten heaps and drop debris route blocks on those tiles.
pub fn apply_clear_rubble_system(
    mut queue: ResMut<ClearRubbleQueue>,
    book: Option<Res<GroundDeltaBook>>,
    mut deform: Option<ResMut<GroundDeformQueue>>,
    mut debris: Option<ResMut<DebrisRouteBlockBook>>,
) {
    if queue.tiles.is_empty() {
        return;
    }
    let tiles = std::mem::take(&mut queue.tiles);
    if let (Some(book), Some(deform)) = (book.as_ref(), deform.as_mut()) {
        let cells = clear_rubble_grade_cells(book, &tiles);
        if !cells.is_empty() {
            deform.push(GroundDeformOp::Grade { cells });
        }
    }
    if let Some(debris) = debris.as_mut() {
        for t in &tiles {
            if debris.blocked.remove(&format!("t{}_{}", t.x, t.y)) {
                debris.revision = debris.revision.saturating_add(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::demolish::DESTRUCTIBLE_COLLAPSE_INTEGRITY;

    #[test]
    fn repair_restores_a_flooded_powerhouse_and_forgets_its_cause() {
        use crate::construction::destruction::DamageCause;
        let mut dam = DamBody { powerhouse: true, powerhouse_integrity_01: 1.0, ..Default::default() };
        let house = std::slice::from_mut(&mut dam.powerhouse_integrity_01);
        dam.powerhouse_causes.set(DamageCause::Flood, house, 0, 0.0);
        assert!(!dam.powerhouse_causes.is_empty());
        assert_eq!(repair_site_columns(None, None, Some(&mut dam)), 1);
        assert_eq!(dam.powerhouse_integrity_01, 1.0);
        assert!(dam.powerhouse_causes.is_empty());
    }

    #[test]
    fn repair_restores_columns_and_damage_stage() {
        let mut cols = SiteColumnIntegrity {
            columns: vec![0.2, 1.0, 0.4],
        };
        let mut dmg = DestructibleDamage {
            stage: DestructibleDamageStage::Compromised,
            held_micros: 0,
            ..Default::default()
        };
        let n = repair_site_columns(Some(&mut cols), Some(&mut dmg), None);
        assert!(n >= 2);
        assert!(cols.columns.iter().all(|&c| c >= 0.999));
        assert_eq!(dmg.stage, DestructibleDamageStage::Intact);
        let _ = DESTRUCTIBLE_COLLAPSE_INTEGRITY;
    }

    #[test]
    fn clear_rubble_grades_down_positive_heaps() {
        let mut book = GroundDeltaBook::default();
        book.width = 8;
        book.height = 8;
        book.delta_m = vec![0.0; 64];
        let i = 3 * 8 + 3;
        book.delta_m[i] = 2.5;
        let cells = clear_rubble_grade_cells(&book, &[IVec2::new(3, 3)]);
        assert!(cells.iter().any(|(t, d)| *t == IVec2::new(3, 3) && *d < -2.0));
    }

    fn clock() -> SimStepClock {
        SimStepClock { due: 1, step_micros: 1_000_000, ..Default::default() }
    }

    fn job(target: Entity, planned: f32, delivered: f32) -> SiteRepair {
        let rate = RepairRate { per_tile: [20.0, 8.0, 4.0, 2.0], secs_per_tile: 2.0, powerhouse_tiles: 0.0 };
        let mut job = SiteRepair {
            target,
            name: "Repair works 1".into(),
            owner: OwnerId::PLAYER,
            at: Vec2::ZERO,
            rate,
            planned: 0.0,
            restored: 0.0,
            piece: 0.0,
            bill: Vec::new(),
            last_source: None,
            supplied: false,
            closing: false,
            settled: false,
            state: SiteRepairState::default(),
        };
        job.plan_for(planned);
        for m in &mut job.bill {
            m.delivered = m.needed * delivered;
        }
        job
    }

    /// A row of `columns.len()` tiles with a repair of everything lost, `delivered` of its bill here.
    fn repair_app(columns: Vec<f32>, delivered: f32) -> (App, Entity) {
        let mut app = App::new();
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(16, 16);
        mask.mark_tile(2, 2, 2);
        let tiles = (0..columns.len() as i32).map(|x| IVec2::new(2 + x, 2)).collect();
        let lost = columns.iter().map(|c| 1.0 - c).sum();
        let e = app
            .world_mut()
            .spawn((
                SiteFootprint { tiles, layer: crate::strategic::LayerType::Surface },
                SiteColumnIntegrity { columns },
                DestructibleDamage { stage: DestructibleDamageStage::Scarred, ..Default::default() },
            ))
            .id();
        let jobs = BTreeMap::from([(1, job(e, lost, delivered))]);
        app.insert_resource(mask)
            .insert_resource(clock())
            .insert_resource(SiteRepairBook { jobs, ..Default::default() })
            .init_resource::<ClearRubbleQueue>()
            .add_systems(Update, advance_site_repairs_system);
        (app, e)
    }

    fn columns(app: &App, e: Entity) -> Vec<f32> {
        app.world().get::<SiteColumnIntegrity>(e).unwrap().columns.clone()
    }

    #[test]
    fn the_bill_follows_the_share_that_is_lost() {
        let rate = RepairRate { per_tile: [200.0, 80.0, 40.0, 20.0], secs_per_tile: 1.0, powerhouse_tiles: 3.0 };
        let need = |tiles: f32| rate.bill(tiles).iter().find(|m| m.cargo == "Concrete").unwrap().needed;
        assert_eq!((need(1.0), need(5.0)), (200.0, 1000.0));
        let dam = DamBody { column_integrity: vec![1.0, 0.0, 0.5], powerhouse_integrity_01: 0.0, ..Default::default() };
        assert!((lost_tiles(None, Some(&dam), &rate) - 4.5).abs() < 1e-5);
    }

    #[test]
    fn tiles_come_back_one_by_one_and_only_as_far_as_the_material_goes() {
        let (mut app, e) = repair_app(vec![1.0, 0.0, 0.0, 0.0, 0.0], 0.0);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(columns(&app, e), [1.0, 0.0, 0.0, 0.0, 0.0], "nothing without material");
        let half = |app: &mut App, share: f32| {
            for m in &mut app.world_mut().resource_mut::<SiteRepairBook>().jobs.get_mut(&1).unwrap().bill {
                m.delivered = m.needed * share;
            }
        };
        half(&mut app, 0.5);
        app.update();
        assert_eq!(columns(&app, e)[1], 0.0, "a tile takes two seconds");
        app.update();
        assert_eq!(columns(&app, e), [1.0, 1.0, 0.0, 0.0, 0.0], "from the sound end into the gap");
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(columns(&app, e), [1.0, 1.0, 1.0, 0.0, 0.0], "half the material, half the tiles");
        half(&mut app, 1.0);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(columns(&app, e), [1.0; 5]);
        assert_eq!(app.world().get::<DestructibleDamage>(e).unwrap().stage, DestructibleDamageStage::Intact);
        assert_eq!(app.world().resource::<DestructionMaskBook>().cell(2, 2), 0);
        let book = app.world().resource::<SiteRepairBook>();
        assert!(book.jobs.is_empty() && book.finished_total == 1);
    }

    #[test]
    fn another_hit_makes_the_bill_larger_and_fire_keeps_the_crew_out() {
        let (mut app, e) = repair_app(vec![1.0, 0.0, 1.0], 1.0);
        app.world_mut().entity_mut(e).insert(SiteFireState { heat_mean: 0.9, ..Default::default() });
        app.world_mut().get_mut::<SiteColumnIntegrity>(e).unwrap().columns[2] = 0.0;
        for _ in 0..10 {
            app.update();
        }
        let job = &app.world().resource::<SiteRepairBook>().jobs[&1];
        assert_eq!((job.planned, job.state), (2.0, SiteRepairState::Burning));
        assert!((job.delivered_ratio() - 0.5).abs() < 0.01, "{}", job.delivered_ratio());
        assert_eq!(columns(&app, e), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_little_new_damage_after_the_last_delivery_is_billed_too() {
        let (mut app, e) = repair_app(vec![1.0, 0.0, 0.97], 1.0);
        app.world_mut().get_mut::<SiteColumnIntegrity>(e).unwrap().columns[2] = 0.94;
        app.update();
        let job = &app.world().resource::<SiteRepairBook>().jobs[&1];
        assert!((job.planned - 1.06).abs() < 1e-4, "{}", job.planned);
        assert!(!job.supplied && job.bill.iter().any(|m| m.delivered < m.needed), "{:?}", job.bill);
    }

    #[test]
    fn a_mostly_lost_building_does_not_collapse_from_its_first_new_tile() {
        let (mut app, e) = repair_app(vec![0.0; 6], 1.0);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(columns(&app, e).iter().filter(|c| **c >= WHOLE).count(), 1);
        assert_eq!(app.world().get::<DestructibleDamage>(e).unwrap().stage, DestructibleDamageStage::Scarred);
        assert!(!app.world().resource::<SiteRepairBook>().jobs[&1].closing);
    }

    #[test]
    fn a_repaired_dam_gets_its_turbines_back() {
        let (mut app, e) = repair_app(vec![1.0, 1.0], 1.0);
        let mut control = DamControl::default();
        control.turbines[1].available01 = 0.0;
        let dam = DamBody { column_integrity: vec![1.0, 0.0], ..Default::default() };
        app.world_mut().entity_mut(e).remove::<SiteColumnIntegrity>().insert((dam, control));
        app.world_mut().resource_mut::<SiteRepairBook>().jobs.insert(1, job(e, 1.0, 1.0));
        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().resource::<SiteRepairBook>().jobs.is_empty());
        assert_eq!(app.world().get::<DamControl>(e).unwrap().turbines[1].available01, 1.0);
    }

    #[test]
    fn a_repair_of_a_lost_building_is_called_off() {
        let (mut app, e) = repair_app(vec![0.0, 1.0], 1.0);
        app.world_mut().despawn(e);
        app.update();
        assert!(app.world().resource::<SiteRepairBook>().jobs[&1].closing);
    }

    /// Dam run, 2026-12-24: material went to the middle of the dam, in the breach. The first tiles
    /// put back closed the way there and the repair stood still at 6 of 104 tiles.
    #[test]
    fn material_is_unloaded_beside_the_building_and_not_in_the_gap() {
        let dam: Vec<IVec2> = (0..4).flat_map(|z| (0..24).map(move |x| IVec2::new(308 + x, 318 + z))).collect();
        let yard = SiteStagingArea { tiles: vec![IVec2::new(305, 318)], centre: Vec2::new(306.0, 319.0) };
        assert_eq!(drop_off(&dam, Some(&yard)), yard.centre);
        assert!(!dam.contains(&drop_off(&dam, None).floor().as_ivec2()));
    }

    #[test]
    fn an_order_opens_one_repair_with_a_works_site_and_a_save_takes_it_up_again() {
        use crate::strategic::{SiteArchetype, SiteConstructionPhase};
        let mut app = App::new();
        app.init_resource::<SiteRepairQueue>()
            .init_resource::<SiteRepairBook>()
            .add_systems(Update, (order_site_repairs_system, sync_site_repair_works_sites_system).chain());
        let site = |id, columns| {
            (
                ConstructionSite {
                    site_id: id,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles: vec![IVec2::new(4, 4), IVec2::new(5, 4)], layer: crate::strategic::LayerType::Surface },
                SiteColumnIntegrity { columns },
            )
        };
        let hurt = app.world_mut().spawn(site(7, vec![1.0, 0.0])).id();
        let whole = app.world_mut().spawn(site(8, vec![1.0, 1.0])).id();
        for _ in 0..2 {
            let mut q = app.world_mut().resource_mut::<SiteRepairQueue>();
            q.enqueue(hurt);
            q.enqueue(whole);
            app.update();
        }
        let works = |app: &mut App| app.world_mut().query::<&SiteRepairWorksSite>().iter(app.world()).count();
        assert_eq!(works(&mut app), 1);
        let mut saved = {
            let mut book = app.world_mut().resource_mut::<SiteRepairBook>();
            assert_eq!(book.jobs.keys().collect::<Vec<_>>(), [&7]);
            assert_eq!(book.jobs[&7].planned, 1.0);
            let saved = book.to_save(7).unwrap();
            book.jobs.clear();
            saved
        };
        saved.planned = 4.0;
        saved.restored = 3.0;
        app.world_mut().resource_mut::<SiteRepairQueue>().restore.push((hurt, saved));
        app.update();
        app.update();
        let job = app.world().resource::<SiteRepairBook>().for_site(hurt).unwrap();
        assert_eq!((job.planned, job.restored), (4.0, 3.0));
        app.world_mut().resource_mut::<SiteRepairQueue>().cancel.push(hurt);
        app.update();
        let mut book = app.world_mut().resource_mut::<SiteRepairBook>();
        assert!(book.for_site(hurt).is_none());
        // Its used material is settled: a save keeps the job so what is left still goes back.
        book.jobs.get_mut(&7).unwrap().settled = true;
        let saved = book.to_save(7).unwrap();
        assert!(saved.closing && saved.restored == 0.0);
        app.world_mut().resource_mut::<SiteRepairQueue>().enqueue(hurt);
        app.update();
        let job = app.world().resource::<SiteRepairBook>().for_site(hurt).expect("ordered again");
        assert_eq!((job.planned, job.restored, job.supplied), (1.0, 0.0, false));
    }
}
