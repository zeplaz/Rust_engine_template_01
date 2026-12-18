//! Site upgrades through the construction funnel: **add a powerhouse to a built dam** (retrofit a
//! storage / flood-control dam into a hydro dam).
//!
//! tool (dam ops card button) → intent ([`SiteUpgradeQueue`]) → validation
//! ([`validate_powerhouse_upgrade`]) → works ([`SiteUpgradeBook`] row with a material bill, hauled by
//! trucks to a works site at the dam toe, the same kernel as corridor / power works) → build time →
//! execute ([`complete_site_upgrades_system`]: the dam becomes its catalog's hydro variant,
//! `DamBody::powerhouse` set, re-activated as a power plant). Only construction writes here; the
//! dam's own phase never rolls back (it keeps holding water while the powerhouse is built).

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::corridor_works::{supply_works_bill, WorksBillRow, WorksMaterial, WorksSupplyPass};
use super::dam_barrier::{dam_def_has_powerhouse, dam_powerhouse_tiles, DamBody};
use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
use crate::economy::logistics::orders::model::{OwnerId, SiteId};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase, SiteFootprint};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Sim seconds the crew needs once the powerhouse's materials are all on site.
pub const POWERHOUSE_BUILD_S: f32 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteUpgradeKind {
    /// Turbine hall + penstocks at the dam toe.
    Powerhouse,
}

/// An ordered upgrade (player tool or AI): the intent the funnel validates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteUpgradeRequest {
    pub site: Entity,
    pub kind: SiteUpgradeKind,
    pub owner_slot: u8,
}

/// Upgrade intents waiting for validation (UI / AI push; [`execute_site_upgrade_requests_system`]
/// drains).
#[derive(Resource, Debug, Default)]
pub struct SiteUpgradeQueue {
    pub requests: Vec<SiteUpgradeRequest>,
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

/// Upgrades under way and the last refusal (readout). Sole writer: the systems in this module.
#[derive(Resource, Debug, Default, Clone)]
pub struct SiteUpgradeBook {
    pub works: BTreeMap<u64, SiteUpgradeWorks>,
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

/// Validate queued upgrade intents; valid ones open works (bill + works site at the toe).
pub fn execute_site_upgrade_requests_system(
    mut queue: ResMut<SiteUpgradeQueue>,
    mut book: ResMut<SiteUpgradeBook>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    sites: Query<(&ConstructionSite, &SiteFootprint, Option<&DamBody>, Option<&BuildingDefinitionRef>)>,
) {
    if queue.requests.is_empty() {
        return;
    }
    let Some(registry) = registry else {
        return;
    };
    for req in std::mem::take(&mut queue.requests) {
        let SiteUpgradeKind::Powerhouse = req.kind;
        let Ok((site, fp, dam, def_ref)) = sites.get(req.site) else {
            book.last_refusal = Some((req.site, "site is gone".into()));
            book.revision = book.revision.wrapping_add(1);
            continue;
        };
        let from = def_ref.map(|d| d.catalog_id.as_str());
        let busy = book.for_site(req.site).is_some();
        match validate_powerhouse_upgrade(site, dam, from, busy, &registry) {
            Err(why) => book.last_refusal = Some((req.site, why)),
            Ok(to) => {
                let tiles = dam_powerhouse_tiles(&fp.tiles);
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
            _ => commands.entity(entity).despawn(),
        }
    }
    for w in book.works.values().filter(|w| !w.supplied && !have.contains(&w.id)) {
        let at_m = w.at * TILE_METRES_GAMEPLAY;
        commands.spawn((
            Name::new(format!("Powerhouse works {}", w.id)),
            SiteUpgradeWorksSite { works_id: w.id },
            LogisticsOrderSite {
                name: format!("Powerhouse works {}", w.id),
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
    if clock.due == 0 || book.works.values().all(|w| w.supplied) {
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
/// set, catalog row swapped, facility re-activated (power plant + grid node). Drops works whose
/// dam is gone.
pub fn complete_site_upgrades_system(
    mut commands: Commands,
    clock: Res<SimStepClock>,
    mut book: ResMut<SiteUpgradeBook>,
    mut dams: Query<(&mut DamBody, &mut BuildingDefinitionRef, &mut PlannedSite)>,
) {
    if book.works.is_empty() {
        return;
    }
    let dt_s = clock.step_micros.saturating_mul(u64::from(clock.due)) as f32 * 1e-6;
    let mut done = Vec::new();
    for w in book.works.values_mut() {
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
        def_ref.catalog_id.clone_from(&w.to_catalog);
        planned.catalog_id = Some(w.to_catalog.clone());
        // Re-run facility activation with the hydro row (PowerPlant + utility connection).
        commands.entity(w.target).remove::<IndustrialFacilityActivated>();
        done.push(w.id);
    }
    if !done.is_empty() || dt_s > 0.0 {
        for id in done {
            book.works.remove(&id);
        }
        book.revision = book.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
