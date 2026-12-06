//! Play save P2 — construction sites overlay (Wave S).

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::activation::BuildingDefinitionRef;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType,
    SiteArchetype, SiteConstructionBook, SiteConstructionPhase, SiteConstructionStatus,
    SiteFootprint, SiteId, SiteResourceManifest,
};

pub const CONSTRUCTION_SITES_OVERLAY_NAME: &str = "construction_sites";
pub const CONSTRUCTION_SITES_OVERLAY_REL_PATH: &str = "overlays/construction_sites.ron";
pub const CONSTRUCTION_SITES_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ConstructionSitesOverlaySnapshot {
    pub schema_version: u32,
    pub sites: Vec<SavedConstructionSite>,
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

impl ConstructionSitesOverlaySnapshot {
    #[must_use]
    pub fn capture(
        sites: &Query<(
            &ConstructionSite,
            &SiteFootprint,
            Option<&BuildingDefinitionRef>,
            Option<&SiteResourceManifest>,
        )>,
    ) -> Self {
        let mut rows = Vec::new();
        for (site, footprint, def, manifest) in sites.iter() {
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
            let width = (max.x - origin.x + 1).max(1) as u32;
            let depth = (max.y - origin.y + 1).max(1) as u32;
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
                concrete_required: m.concrete_required,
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

pub fn write_construction_sites_ron(
    path: impl AsRef<Path>,
    snap: &ConstructionSitesOverlaySnapshot,
) -> std::io::Result<()> {
    if let Some(parent) = path.as_ref().parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(snap, ron::ser::PrettyConfig::new())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

pub fn write_construction_sites_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    sites: Query<(
        &ConstructionSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
        Option<&SiteResourceManifest>,
    )>,
) {
    if !flush.0 {
        return;
    }
    let snap = ConstructionSitesOverlaySnapshot::capture(&sites);
    let path = settings.bundle_dir.join(CONSTRUCTION_SITES_OVERLAY_REL_PATH);
    if let Err(e) = write_construction_sites_ron(&path, &snap) {
        bevy::log::warn!(target: "save::sites", "write {}: {e}", path.display());
    }
}

#[derive(Resource, Debug, Default)]
pub struct ConstructionSitesHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
}

/// Re-commit saved sites through the construction funnel, then patch phase/materials.
pub fn try_hydrate_construction_sites_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<ConstructionSitesHydrateState>,
    mut commits: MessageWriter<CommitConstructionSiteEvent>,
    mut book: Option<ResMut<SiteConstructionBook>>,
    mut sites: Query<(&mut ConstructionSite, Option<&mut SiteResourceManifest>)>,
) {
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        return;
    }
    state.last_bundle_dir = Some(bundle.clone());
    state.hydrate_attempted = true;
    state.hydrated = false;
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
    for row in &snap.sites {
        commits.write(CommitConstructionSiteEvent {
            site_id: SiteId(row.site_id),
            owner: Entity::PLACEHOLDER,
            archetype: parse_site_archetype(&row.archetype),
            origin: BuildSiteTile {
                x: row.origin_x,
                z: row.origin_z,
            },
            footprint: FootprintTiles {
                width: row.footprint_w.max(1),
                depth: row.footprint_d.max(1),
            },
            layer: parse_layer(&row.layer),
            catalog_id: row.catalog_id.clone(),
            placement: None,
            start_built: parse_site_phase(&row.phase).is_built(),
        });
        if let Some(book) = book.as_mut() {
            book.by_site.insert(
                SiteId(row.site_id),
                SiteConstructionStatus {
                    phase: parse_site_phase(&row.phase),
                    progress: row.operational_readiness.clamp(0.0, 1.0),
                },
            );
        }
    }
    // Patch live site components that already exist (same-session reload).
    for (mut site, manifest) in &mut sites {
        if let Some(row) = snap.sites.iter().find(|r| r.site_id == site.site_id) {
            site.phase = parse_site_phase(&row.phase);
            site.operational_readiness = row.operational_readiness;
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
    state.hydrated = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archetype_roundtrip_names() {
        assert_eq!(parse_site_archetype("Dam"), SiteArchetype::Dam);
        assert_eq!(
            parse_site_phase("Operational"),
            SiteConstructionPhase::Operational
        );
    }
}
