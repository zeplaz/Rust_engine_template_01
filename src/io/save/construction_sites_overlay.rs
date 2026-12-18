//! Play save P2 — construction sites overlay (Wave S).

use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::building_definitions::{studio_variant_base_id, BuildingDefinitionRegistry};
use crate::construction::{parametric_placement_snapshot, FootprintMatrix};
use crate::economy::activation::BuildingDefinitionRef;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::{
    BuildSiteTile, CommitConstructionSiteEvent, ConstructionSite, FootprintTiles, LayerType, PlannedSite,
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
    /// Presence indicates a committed placement, including an unrotated one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarter_turns: Option<u8>,
    #[serde(default)]
    pub mirror_x: bool,
    /// Occupied offsets in world orientation for a non-rectangular placement.
    /// Keep these across subsequent saves even after a variant disappears.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupied_offsets: Option<Vec<(u32, u32)>>,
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
        let mut catalog_id = self.catalog_id.as_deref();
        if let (Some(registry), Some(id)) = (catalog, catalog_id) {
            if registry.get(id).is_none() {
                if let Some(base) = studio_variant_base_id(id).filter(|base| registry.get(base).is_some()) {
                    catalog_id = Some(base);
                }
            }
        }
        let placement = self.quarter_turns.map(|turns| {
            let turns = turns % 4;
            let definition = catalog_id.and_then(|id| catalog?.get(id));
            let (width, depth) = if turns % 2 == 0 {
                (footprint.width, footprint.depth)
            } else {
                (footprint.depth, footprint.width)
            };
            let fallback;
            let family = definition.map(|d| d.family).unwrap_or_default();
            let matrix = if let Some(definition) = definition.filter(|d| {
                self.occupied_offsets.is_none() && catalog_id == self.catalog_id.as_deref()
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
                if !cells.is_empty() && cells.len() == offsets.len() {
                    placement.weights = cells;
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
            catalog_id: catalog_id.map(str::to_owned),
            placement,
            start_built: parse_site_phase(&self.phase).is_built(),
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
        )>,
    ) -> Self {
        let mut rows = Vec::new();
        for (site, footprint, def, manifest, planned) in sites.iter() {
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
            let placement = planned.and_then(|site| site.placement.as_ref());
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
        Option<&PlannedSite>,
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
    catalog: Option<Res<BuildingDefinitionRegistry>>,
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
    let mut missing = std::collections::HashSet::new();
    for row in &snap.sites {
        let commit = row.commit_event(catalog.as_deref());
        if let (Some(id), Some(base)) = (&row.catalog_id, &commit.catalog_id) {
            if id != base && missing.insert(id) {
                warn!(target: "save::sites", "missing variant {id}, restoring {base} with saved footprint");
            }
        }
        commits.write(commit);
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

    #[test]
    fn archetype_roundtrip_names() {
        assert_eq!(parse_site_archetype("Dam"), SiteArchetype::Dam);
        assert_eq!(
            parse_site_phase("Operational"),
            SiteConstructionPhase::Operational
        );
    }
}
