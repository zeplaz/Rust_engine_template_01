//! Read-only snapshot for Fire Control UI (presentation never mutates the book).

use bevy::prelude::*;

use super::book::StrikePackageBook;
use super::capable::{ArtilleryMagazine, DeployState, FireCapable};
use super::types::{FireDomain, PackageStatus, StrikePackage};
use crate::combat::missile_supply::MissilePackage;

#[derive(Clone, Debug)]
pub struct AssetStripRow {
    pub entity_bits: u64,
    pub callsign: String,
    pub domain: FireDomain,
    pub dist_to_selected_m: Option<f32>,
    pub max_range_m: f32,
    pub ready_label: String,
    pub ammo_remaining: u32,
    pub queue_len: usize,
    pub assigned: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FireControlSnapshot {
    pub packages: Vec<StrikePackage>,
    pub selected_id: Option<String>,
    pub counts: StatusCounts,
    pub assets: Vec<AssetStripRow>,
    pub targeting_mode: bool,
}

#[derive(Clone, Debug, Default)]
pub struct StatusCounts {
    pub draft: u32,
    pub pending: u32,
    pub queued: u32,
    pub active: u32,
    pub paused: u32,
    pub completed: u32,
    pub aborted: u32,
    pub weather_held: u32,
    pub weather_override: u32,
}

#[derive(Resource, Debug, Default)]
pub struct FireControlSnapshotRes(pub FireControlSnapshot);

#[derive(Resource, Debug, Default)]
pub struct FireControlUiState {
    pub targeting_mode: bool,
    pub domain_filter: Option<FireDomain>,
    pub panel_open: bool,
    /// Pending area-radius drag (metres).
    pub area_drag_radius: f32,
    /// Package id + desired override polarity waiting for inline confirm (must not fire Override intent yet).
    pub wx_override_pending: Option<(String, bool)>,
}

pub fn publish_fire_control_snapshot_system(
    book: Res<StrikePackageBook>,
    ui: Res<FireControlUiState>,
    mut snap: ResMut<FireControlSnapshotRes>,
    platforms: Query<(
        Entity,
        &Transform,
        &FireCapable,
        Option<&MissilePackage>,
        Option<&ArtilleryMagazine>,
    )>,
) {
    let mut counts = StatusCounts::default();
    for p in &book.packages {
        match p.status {
            PackageStatus::Draft => counts.draft += 1,
            PackageStatus::Pending => counts.pending += 1,
            PackageStatus::Queued => counts.queued += 1,
            PackageStatus::Active => counts.active += 1,
            PackageStatus::Paused => counts.paused += 1,
            PackageStatus::Completed => counts.completed += 1,
            PackageStatus::Aborted => counts.aborted += 1,
        }
        if p.weather_hold && !p.weather_override {
            counts.weather_held += 1;
        }
        if p.weather_override {
            counts.weather_override += 1;
        }
    }

    let selected = book
        .selected_package_id
        .as_ref()
        .and_then(|id| book.get(id));
    let focus_pos = selected
        .and_then(|p| p.targets.first())
        .map(|t| t.pos_vec2());
    let assigned = selected
        .map(|p| p.assigned_assets.clone())
        .unwrap_or_default();
    let domain = selected.map(|p| p.domain_type);

    let mut assets = Vec::new();
    for (e, xf, fc, missiles, arty) in platforms.iter() {
        if let Some(d) = domain {
            if fc.domain != d {
                continue;
            }
        } else if let Some(f) = ui.domain_filter {
            if fc.domain != f {
                continue;
            }
        }
        let origin = Vec2::new(xf.translation.x, xf.translation.z);
        let dist = focus_pos.map(|p| origin.distance(p));
        let ammo = match fc.domain {
            FireDomain::Missile => missiles.map(|m| m.counts.iter().sum()).unwrap_or(0),
            FireDomain::Artillery => arty.map(|a| a.total()).unwrap_or(0),
            FireDomain::Drone | FireDomain::Air => 0,
        };
        let ready_label = match fc.deploy_state {
            DeployState::Deployed if dist.is_some_and(|d| d > fc.max_range_m) => {
                "OOR+Move".into()
            }
            DeployState::Deployed => "READY".into(),
            DeployState::Deploying | DeployState::MovingToRange => {
                format!("DEPLOYING:{:.0}s", fc.deploy_timer_sec)
            }
            DeployState::Busy => format!("BUSY (Queue:{})", fc.local_mission_queue.len()),
            DeployState::Packing | DeployState::Displacing => "SCOOT".into(),
            DeployState::Reloading => "RELOAD".into(),
            DeployState::Undeployed => "STOWED".into(),
        };
        assets.push(AssetStripRow {
            entity_bits: e.to_bits(),
            callsign: fc.callsign.clone(),
            domain: fc.domain,
            dist_to_selected_m: dist,
            max_range_m: fc.max_range_m,
            ready_label,
            ammo_remaining: ammo,
            queue_len: fc.local_mission_queue.len(),
            assigned: assigned.contains(&e.to_bits()),
        });
    }
    assets.sort_by(|a, b| a.callsign.cmp(&b.callsign));

    snap.0 = FireControlSnapshot {
        packages: book.packages.clone(),
        selected_id: book.selected_package_id.clone(),
        counts,
        assets,
        targeting_mode: ui.targeting_mode,
    };
}
