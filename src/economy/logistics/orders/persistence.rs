//! Save/load of order state (plan LO-7) — RON overlay `overlays/logistics_orders.ron`.
//!
//! The sim is saved whole (orders, vehicles, stock, demands keep their ids). Site entities are
//! re-created by their own lanes after a load and get fresh entities, so each saved site also
//! stores its identity (name, owner, role, position); the adapter rebinds re-registering
//! endpoints to their saved [`SiteId`] by [`saved_site_matches`].

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::model::{OwnerId, SiteId};
use super::sim::LogisticsOrderSim;
use super::snapshot::{SiteMeta, SiteRole, METRES_PER_TILE};

pub const LOGISTICS_ORDERS_SAVE_SCHEMA: u32 = 1;
pub const LOGISTICS_ORDERS_OVERLAY_NAME: &str = "logistics_orders";
/// Bundle-relative artifact path.
pub const LOGISTICS_ORDERS_OVERLAY_REL_PATH: &str = "overlays/logistics_orders.ron";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSite {
    pub id: SiteId,
    pub name: String,
    pub owner: OwnerId,
    pub role: SiteRole,
    pub world_xz: [f32; 2],
}

impl SavedSite {
    #[must_use]
    pub fn from_meta(id: SiteId, meta: &SiteMeta) -> Self {
        Self {
            id,
            name: meta.name.clone(),
            owner: meta.owner,
            role: meta.role,
            world_xz: meta.world_xz,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogisticsOrdersSave {
    pub schema_version: u32,
    pub sim: LogisticsOrderSim,
    pub sites: Vec<SavedSite>,
    /// Last published plant mirror. Absent on older saves; those rebase from physical stock.
    #[serde(default)]
    pub plant_stock_mirror: std::collections::BTreeMap<(SiteId, super::model::CargoKind), u32>,
}

/// Same endpoint after a reload: same name, owner and role, within one tile. Older saves name a
/// plant `<catalog id> #<entity>`, a number that means nothing in another session.
#[must_use]
pub fn saved_site_matches(saved: &SavedSite, meta: &SiteMeta) -> bool {
    let dx = saved.world_xz[0] - meta.world_xz[0];
    let dz = saved.world_xz[1] - meta.world_xz[1];
    let old_plant_name = || {
        saved.role == SiteRole::Plant
            && saved.name.rsplit_once(" #").is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    (saved.name == meta.name || old_plant_name())
        && saved.owner == meta.owner
        && saved.role == meta.role
        // A fire station's place moves to the road that reaches it; its name carries its id.
        && (saved.role == SiteRole::FireStation || dx * dx + dz * dz <= METRES_PER_TILE * METRES_PER_TILE)
}

pub fn logistics_orders_save_to_ron(save: &LogisticsOrdersSave) -> Result<String, String> {
    ron::ser::to_string_pretty(save, ron::ser::PrettyConfig::default()).map_err(|e| e.to_string())
}

/// Validate saved cursors and normalize compatibility state before installing an overlay.
/// With no managed planner, missing geometry alone is not evidence of a managed road trip.
pub(super) fn normalize_legacy_road_positions(sim: &mut LogisticsOrderSim, managed_roads: bool) -> Result<(), String> {
    let distance = |a: [f32; 2], b: [f32; 2]| (f64::from(b[0]) - f64::from(a[0])).hypot(f64::from(b[1]) - f64::from(a[1]));
    for vehicle in sim.vehicles.values_mut() {
        let id = vehicle.id.0;
        let err = || format!("invalid managed road cursor for vehicle {id}");
        let active = vehicle.driving().filter(|(pair, _)| (pair.0 != pair.1 || vehicle.road_trip.is_some()) && !vehicle.mode.is_rail());
        if vehicle.unknown_legacy_held {
            if active.is_none() || vehicle.road_trip.is_some() { return Err(err()); }
            continue;
        }
        let Some((pair, leg)) = active else {
            if vehicle.road_trip.is_some() { return Err(err()); }
            continue;
        };
        if leg.remaining > leg.total { return Err(err()); }
        let elapsed = leg.remaining < leg.total || leg.total == 0;
        let Some(trip) = &vehicle.road_trip else {
            if managed_roads && elapsed { vehicle.unknown_legacy_held = true; }
            continue;
        };
        if trip.pair() != pair || !trip.pose_m.iter().all(|n| n.is_finite()) || !trip.driven_m.is_finite()
            || !trip.length_m.is_finite() || !trip.segment_offset_m.is_finite() { return Err(err()); }
        if trip.points_m.is_empty() {
            // The previous implementation stored -1 m and a projected guess in a held trip.
            if trip.segment != 0 || trip.segment_offset_m != 0.0 || trip.length_m != 0.0
                || !trip.held || (trip.driven_m != -1.0 && trip.driven_m != 0.0) { return Err(err()); }
            if trip.driven_m == -1.0 || elapsed {
                vehicle.road_trip = None;
                vehicle.unknown_legacy_held = true;
            }
            continue;
        }
        if trip.points_m.len() < 2 || trip.segment >= trip.points_m.len() || trip.driven_m < 0.0
            || trip.segment_offset_m < 0.0 || !trip.points_m.iter().flatten().all(|n| n.is_finite()) { return Err(err()); }
        if !trip.prior_driven_m.is_finite() || trip.prior_driven_m < 0.0
            || (!trip.is_suffix && trip.prior_driven_m != 0.0)
            || (!trip.provenance.is_empty() && trip.provenance.len() + 1 != trip.points_m.len())
            || (!trip.caps_mps.is_empty() && trip.caps_mps.len() + 1 != trip.points_m.len())
            || trip.caps_mps.iter().any(|c| !c.is_finite() || *c <= 0.0)
            || (trip.is_suffix && (trip.provenance.len() + 1 != trip.points_m.len() || trip.caps_mps.len() + 1 != trip.points_m.len())) { return Err(err()); }
        let total: f64 = trip.points_m.windows(2).map(|w| distance(w[0], w[1])).sum();
        let traversed: f64 = trip.points_m[..=trip.segment].windows(2).map(|w| distance(w[0], w[1])).sum();
        if (total - trip.length_m).abs() > 1e-6 || (traversed + trip.segment_offset_m - trip.driven_m).abs() > 1e-5 { return Err(err()); }
        let start = trip.points_m[trip.segment];
        let expected = if let Some(&end) = trip.points_m.get(trip.segment + 1) {
            let length = distance(start, end);
            if trip.segment_offset_m > length { return Err(err()); }
            if length > 0.0 {
                let t = (trip.segment_offset_m / length) as f32;
                [start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t]
            } else { start }
        } else {
            if trip.segment_offset_m != 0.0 { return Err(err()); }
            start
        };
        if expected != trip.pose_m { return Err(err()); }
    }
    Ok(())
}

pub fn logistics_orders_save_from_ron(text: &str) -> Result<LogisticsOrdersSave, String> {
    let mut save: LogisticsOrdersSave = ron::de::from_str(text).map_err(|e| e.to_string())?;
    if save.schema_version != LOGISTICS_ORDERS_SAVE_SCHEMA {
        return Err(format!(
            "logistics orders save schema {} (expected {LOGISTICS_ORDERS_SAVE_SCHEMA})",
            save.schema_version
        ));
    }
    normalize_legacy_road_positions(&mut save.sim, false)?;
    Ok(save)
}

pub fn write_logistics_orders_overlay(bundle_dir: &Path, save: &LogisticsOrdersSave) -> std::io::Result<()> {
    let path = bundle_dir.join(LOGISTICS_ORDERS_OVERLAY_REL_PATH);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = logistics_orders_save_to_ron(save)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, body)
}

/// `Ok(None)` when the bundle has no orders overlay (older saves).
pub fn read_logistics_orders_overlay(bundle_dir: &Path) -> std::io::Result<Option<LogisticsOrdersSave>> {
    let path = bundle_dir.join(LOGISTICS_ORDERS_OVERLAY_REL_PATH);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)?;
    logistics_orders_save_from_ron(&text)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}
