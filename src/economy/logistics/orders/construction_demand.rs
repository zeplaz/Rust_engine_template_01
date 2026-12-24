//! Construction sites as draw-demand consumers (plan §4, LO-8).
//!
//! A site under construction publishes one draw demand per material its
//! [`SiteResourceManifest`] still needs (`Concrete`, `Steel`, `Diesel`, `Machinery`). Materials on
//! hand at the site *are* the delivered amount: [`sync_construction_site_demands_system`] is the
//! sole production writer of `SiteResourceManifest::delivered_*`. When the site leaves
//! `UnderConstruction` its demands are retracted and the materials are consumed into the building.
//!
//! Each demand carries the site's scheduled draw: the material bill spread over the catalog's
//! `construction_time_ticks` (one tick per simulated second, the order sim's convention), so
//! standing lines are sized for steady flow. The stage tick still builds material in as it
//! arrives; the order sim does not draw the rate itself (`ConsumerKind::drawn_by_order_sim`).

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::construction::BuildingDefinitionRegistry;
use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::{ConstructionSite, SiteConstructionPhase, SiteResourceManifest};

use super::model::{CargoClass, CargoKind, ConsumerKind, OwnerId, Priority, SiteId};
use super::plugin::{LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId};
use super::sim::LogisticsOrderCommand;
use super::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use super::plugin::LogisticsOrdersSnapshotRes;

/// Manifest materials and their cargo tags. Same vocabulary as the industrial catalog
/// (`produces_resources`), so a plant making `Concrete` supplies the sites that need `Concrete`.
pub const CONSTRUCTION_MATERIALS: [&str; 4] = ["Concrete", "Steel", "Diesel", "Machinery"];

/// `(required, delivered)` for one material of a manifest.
#[must_use]
pub fn manifest_material(m: &SiteResourceManifest, tag: &str) -> (f32, f32) {
    match tag {
        "Concrete" => (m.concrete_required, m.delivered_concrete),
        "Steel" => (m.steel_required, m.delivered_steel),
        "Diesel" => (m.fuel_required, m.delivered_fuel),
        "Machinery" => (m.machinery_required, m.delivered_machinery),
        _ => (0.0, 0.0),
    }
}

/// Units of `tag` built into the building so far (construction writes, logistics applies).
#[must_use]
pub fn manifest_consumed(m: &SiteResourceManifest, tag: &str) -> f32 {
    match tag {
        "Concrete" => m.consumed_concrete,
        "Steel" => m.consumed_steel,
        "Diesel" => m.consumed_fuel,
        "Machinery" => m.consumed_machinery,
        _ => 0.0,
    }
}

fn set_delivered(m: &mut SiteResourceManifest, tag: &str, value: f32) {
    match tag {
        "Concrete" => m.delivered_concrete = value,
        "Steel" => m.delivered_steel = value,
        "Diesel" => m.delivered_fuel = value,
        "Machinery" => m.delivered_machinery = value,
        _ => {}
    }
}

/// Phases in which a site still accepts material deliveries.
#[must_use]
pub fn site_accepts_materials(phase: SiteConstructionPhase) -> bool {
    matches!(
        phase,
        SiteConstructionPhase::Planned
            | SiteConstructionPhase::Surveying
            | SiteConstructionPhase::Clearing
            | SiteConstructionPhase::Foundation
            | SiteConstructionPhase::UnderConstruction
    )
}

/// Demands to publish for a manifest: `(cargo, whole units required)` for materials with a bill.
#[must_use]
pub fn construction_demand_targets(m: &SiteResourceManifest) -> Vec<(&'static str, u32)> {
    CONSTRUCTION_MATERIALS
        .iter()
        .filter_map(|&tag| {
            let (required, _) = manifest_material(m, tag);
            (required > 0.0).then(|| (tag, required.ceil() as u32))
        })
        .collect()
}

fn on_hand(snap: &LogisticsOrdersSnapshot, site: SiteId, tag: &str) -> u32 {
    snap.site(site)
        .and_then(|s| s.stock.iter().find(|r| r.cargo == tag))
        .map_or(0, |r| r.on_hand)
}

/// Scheduled draw of `required` units over a build of `build_ticks` sim ticks, per simulated
/// minute. `0` when the site has no catalog build time (unknown schedule: target level only).
#[must_use]
pub fn construction_draw_per_min(required: u32, build_ticks: Option<u32>, ticks_per_minute: u32) -> u32 {
    match build_ticks {
        Some(t) if t > 0 && required > 0 => {
            (u64::from(required) * u64::from(ticks_per_minute)).div_ceil(u64::from(t)).min(u64::from(u32::MAX)) as u32
        }
        _ => 0,
    }
}

/// Minutes a construction haul is assumed to take when sizing the draw to the fleet.
pub const CONSTRUCTION_HAUL_MINUTES: u32 = 4;
/// Draw kept when the owner has no bulk trucks yet (one 10 t truck a minute).
pub const CONSTRUCTION_DRAW_FLOOR_PER_MIN: u32 = 10;

/// Bulk tonnes the owner's road trucks can carry at once.
#[must_use]
pub fn fleet_bulk_tonnes(snap: &LogisticsOrdersSnapshot, owner: OwnerId) -> u32 {
    snap.vehicles
        .iter()
        .filter(|v| v.owner == owner && !v.rail && v.class_mask.accepts(CargoClass::Bulk))
        .map(|v| v.capacity_units)
        .fold(0u32, u32::saturating_add)
}

/// Cap one schedule at what those trucks can deliver. A dam's raw schedule is over a
/// hundred tonnes a minute; the fleet cannot move that.
#[must_use]
pub fn scale_construction_draw(scheduled: u32, fleet_tonnes: u32) -> u32 {
    if scheduled == 0 {
        return 0;
    }
    share_construction_draws(&[scheduled], fleet_tonnes)[0]
}

/// Tonnes per minute the fleet can keep moving. No trucks yet still allows the floor,
/// once, for the whole owner — not once per material line.
#[must_use]
pub fn construction_haul_cap(fleet_tonnes: u32) -> u32 {
    let haul = fleet_tonnes / CONSTRUCTION_HAUL_MINUTES;
    if fleet_tonnes == 0 { CONSTRUCTION_DRAW_FLOOR_PER_MIN } else { haul }
}

/// Hand the fleet's haul cap to construction lines in order. The first site's materials
/// are filled up to their schedules; later sites get nothing until that cap is free.
/// Giving every line the full cap made four factories ask for ~300 t/min from a fleet
/// that can move a few dozen.
#[must_use]
pub fn share_construction_draws(scheduled: &[u32], fleet_tonnes: u32) -> Vec<u32> {
    let mut left = construction_haul_cap(fleet_tonnes);
    scheduled
        .iter()
        .map(|&s| {
            let give = s.min(left);
            left -= give;
            give
        })
        .collect()
}

struct PendingSite {
    id: SiteId,
    owner: OwnerId,
    still: Vec<(&'static str, u32)>,
    scheduled: Vec<u32>,
}

/// Make sites that still need materials logistics endpoints.
#[allow(clippy::type_complexity)]
pub fn tag_construction_sites_as_order_sites(
    mut commands: Commands,
    sites: Query<
        (Entity, &ConstructionSite, &SiteResourceManifest),
        (With<Transform>, Without<LogisticsOrderSite>),
    >,
    slots: Query<&super::plugin::FactionSlot>,
) {
    for (entity, site, manifest) in &sites {
        if !site_accepts_materials(site.phase) || construction_demand_targets(manifest).is_empty() {
            continue;
        }
        commands.entity(entity).insert(LogisticsOrderSite {
            name: format!("Site {}", site.site_id),
            // The site's owner entity carries its faction slot; no slot means the player.
            owner: slots.get(site.owner).map_or(OwnerId::PLAYER, |s| OwnerId(s.0)),
            role: SiteRole::Construction,
            // Trucks pull up at the site's passable approach tile, picked per leg by the route
            // planner (`site_approach_tile`) for every building, not a per-archetype pin.
            position_m: None,
        });
    }
}

/// What this system last published per site, so it only sends changes.
/// Each row is `(cargo, units still to come, draw per minute)`.
#[derive(Resource, Debug, Default)]
pub struct ConstructionDemandBook {
    pub published: BTreeMap<SiteId, Vec<(&'static str, u32, u32)>>,
    /// Units already removed from each site's stock as built-in material.
    pub consumed_applied: BTreeMap<(SiteId, &'static str), u32>,
}

/// Publish / retract construction demands and mirror on-site stock into the manifest.
pub fn sync_construction_site_demands_system(
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    mut book: ResMut<ConstructionDemandBook>,
    catalog: Option<Res<BuildingDefinitionRegistry>>,
    sim: Option<Res<super::plugin::LogisticsOrderSimRes>>,
    mut sites: Query<(
        &LogisticsOrderSiteId,
        &ConstructionSite,
        &mut SiteResourceManifest,
        Option<&BuildingDefinitionRef>,
    )>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let snap = &snapshot.0;
    let ticks_per_minute = sim.as_ref().map_or(60, |s| s.sim.config.ticks_per_minute.max(1));
    let mut live: Vec<SiteId> = Vec::new();
    let mut pending: Vec<PendingSite> = Vec::new();
    for (sid, site, mut manifest, def_ref) in &mut sites {
        let id = sid.0;
        if !site_accepts_materials(site.phase) {
            continue;
        }
        live.push(id);
        let targets = construction_demand_targets(&manifest);
        for &(tag, required) in &targets {
            // Delivered is cumulative: stock still on site plus what was built in already.
            // An empty book (new site, or reset by a load) takes what the order sim has already
            // removed, so built-in material never leaves the site's stock twice.
            let applied = *book.consumed_applied.entry((id, tag)).or_insert_with(|| {
                sim.as_ref()
                    .and_then(|s| s.sim.demands.get(&(id, CargoKind::new(tag))))
                    .map_or(0, |d| u32::try_from(d.consumed_total).unwrap_or(u32::MAX))
            });
            let on_site = on_hand(snap, id, tag);
            let delivered = (on_site + applied).min(required) as f32;
            if (manifest_material(&manifest, tag).1 - delivered).abs() > f32::EPSILON {
                set_delivered(&mut manifest, tag, delivered);
            }
            // Progressive consumption: remove what the stage tick has built in so far.
            let want = manifest_consumed(&manifest, tag).ceil() as u32;
            let delta = want.saturating_sub(applied).min(on_site);
            if delta > 0 {
                requests.write(LogisticsOrderRequest(LogisticsOrderCommand::ConsumeStock {
                    site: id,
                    cargo: CargoKind::new(tag),
                    amount: delta,
                }));
                book.consumed_applied.insert((id, tag), applied + delta);
            }
        }
        // The site's stock target is what is still to be built in, not the whole bill: material
        // already built in has left the site's stock, and refilling it to the full bill made
        // standing lines deliver far more than the bill (a dam emptied its HQ and stalled).
        let still_to_come: Vec<(&'static str, u32)> = targets
            .iter()
            .map(|&(tag, required)| {
                let applied = book.consumed_applied.get(&(id, tag)).copied().unwrap_or(0);
                (tag, required.saturating_sub(applied))
            })
            .collect();
        let build_ticks = def_ref
            .zip(catalog.as_deref())
            .and_then(|(d, reg)| reg.get(d.catalog_id.as_str()))
            .map(|def| def.construction_time_ticks);
        let owner = snap.site(id).map(|s| s.owner).unwrap_or(OwnerId::PLAYER);
        let scheduled: Vec<u32> = targets
            .iter()
            .map(|&(_, required)| construction_draw_per_min(required, build_ticks, ticks_per_minute))
            .collect();
        pending.push(PendingSite { id, owner, still: still_to_come, scheduled });
    }
    let mut by_owner: BTreeMap<OwnerId, Vec<usize>> = BTreeMap::new();
    for (i, p) in pending.iter().enumerate() {
        by_owner.entry(p.owner).or_default().push(i);
    }
    let mut draws: Vec<Vec<u32>> = pending.iter().map(|p| vec![0; p.scheduled.len()]).collect();
    for group in by_owner.values_mut() {
        group.sort_by_key(|&i| pending[i].id);
        let mut slots: Vec<(usize, usize)> = Vec::new();
        let mut scheduled = Vec::new();
        for &i in group.iter() {
            for (m, &s) in pending[i].scheduled.iter().enumerate() {
                slots.push((i, m));
                scheduled.push(s);
            }
        }
        let owner = pending[group[0]].owner;
        for ((i, m), give) in slots.into_iter().zip(share_construction_draws(&scheduled, fleet_bulk_tonnes(snap, owner))) {
            draws[i][m] = give;
        }
    }
    for (p, draw) in pending.iter().zip(&draws) {
        let record: Vec<(&'static str, u32, u32)> =
            p.still.iter().zip(draw).map(|(&(tag, left), &d)| (tag, left, d)).collect();
        if book.published.get(&p.id) == Some(&record) {
            continue;
        }
        for &(tag, left, rate) in &record {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::PublishDemand {
                site: p.id,
                cargo: CargoKind::new(tag),
                consumer: ConsumerKind::Construction,
                buffer_target: left,
                reorder_point: left,
                draw_rate_per_min: rate,
                priority: Priority::Normal,
            }));
        }
        book.published.insert(p.id, record);
    }
    // Sites that finished building (or vanished): retract and consume the materials.
    let done: Vec<SiteId> = book
        .published
        .keys()
        .copied()
        .filter(|id| !live.contains(id))
        .collect();
    for id in done {
        let targets = book.published.remove(&id).unwrap_or_default();
        book.consumed_applied.retain(|(s, _), _| *s != id);
        if snap.site(id).is_none() {
            continue;
        }
        // The building is done: close supply orders still pointed at it.
        for o in snap.orders.iter().filter(|o| o.sink == id && !o.status.is_terminal()) {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
        }
        for (tag, _, _) in targets {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::RetractDemand {
                site: id,
                cargo: CargoKind::new(tag),
            }));
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SetStock {
                site: id,
                cargo: CargoKind::new(tag),
                on_hand: 0,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dam_schedule_is_capped_at_what_the_trucks_can_haul() {
        let scheduled = construction_draw_per_min(7_000, Some(3_600), 60);
        assert!(scheduled > 100, "raw schedule {scheduled} t/min");
        assert_eq!(scale_construction_draw(scheduled, 0), CONSTRUCTION_DRAW_FLOOR_PER_MIN);
        // 12 trucks × 10 t, a 4 minute round trip → 30 t/min.
        assert_eq!(scale_construction_draw(scheduled, 120), 30);
        assert_eq!(scale_construction_draw(4, 120), 4, "a small bill stays on its schedule");
    }

    #[test]
    fn the_fleet_cap_is_shared_so_later_sites_wait() {
        // 12 trucks × 10 t / 4 min → 30 t/min for the whole owner.
        let draws = share_construction_draws(&[33, 25, 24, 25, 33, 24], 120);
        assert_eq!(draws, vec![30, 0, 0, 0, 0, 0]);
        assert_eq!(share_construction_draws(&[4, 4, 4], 120), vec![4, 4, 4]);
        assert_eq!(share_construction_draws(&[40, 40], 0), vec![10, 0]);
    }
}
