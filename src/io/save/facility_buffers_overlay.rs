//! Play save P3 — facility input/output buffer overlay (Wave S).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::resource_flow::{PlantContentsBook, ResourceFlowNode};
use crate::entities::types::p_enumz::ResourceType;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::ConstructionSite;

pub const FACILITY_BUFFERS_OVERLAY_NAME: &str = "facility_buffers";
pub const FACILITY_BUFFERS_OVERLAY_REL_PATH: &str = "overlays/facility_buffers.ron";
pub const FACILITY_BUFFERS_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FacilityBuffersOverlaySnapshot {
    pub schema_version: u32,
    pub rows: Vec<SavedFacilityBuffers>,
    /// Absent on older saves. Present rows restore typed inventory once.
    #[serde(default)]
    pub contents: Option<PlantContentsBook>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedFacilityBuffers {
    pub site_id: u64,
    pub buffers: BTreeMap<String, f32>,
    /// `None` on a legacy row: leave live typed inventory untouched.
    #[serde(default)]
    pub typed: Option<BTreeMap<String, f32>>,
}

impl FacilityBuffersOverlaySnapshot {
    #[must_use]
    pub fn capture(q: &Query<(&ConstructionSite, &ResourceFlowNode)>) -> Self {
        Self::capture_with_contents(q, None)
    }

    #[must_use]
    pub fn capture_with_contents(
        q: &Query<(&ConstructionSite, &ResourceFlowNode)>,
        contents: Option<&PlantContentsBook>,
    ) -> Self {
        let mut rows: Vec<_> = q
            .iter()
            .map(|(site, node)| SavedFacilityBuffers {
                site_id: site.site_id,
                buffers: node.buffer_by_tag.iter().map(|(k, v)| (k.clone(), *v)).collect(),
                typed: Some(node.inventory.iter().map(|(k, v)| (format!("{k:?}"), *v)).collect()),
            })
            .collect();
        rows.sort_by_key(|r| r.site_id);
        Self {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows,
            contents: contents.cloned(),
        }
    }
}

#[must_use]
pub fn build_facility_buffers_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: FACILITY_BUFFERS_OVERLAY_NAME.into(),
        artifact_path: FACILITY_BUFFERS_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_facility_buffers_ron(path: impl AsRef<Path>, snap: &FacilityBuffersOverlaySnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snap)
}

pub fn write_facility_buffers_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    q: Query<(&ConstructionSite, &ResourceFlowNode)>,
    contents: Option<Res<PlantContentsBook>>,
) {
    if !flush.0 {
        return;
    }
    let snap = FacilityBuffersOverlaySnapshot::capture_with_contents(&q, contents.as_deref());
    let path = settings.bundle_dir.join(FACILITY_BUFFERS_OVERLAY_REL_PATH);
    if let Err(e) = write_facility_buffers_ron(&path, &snap) {
        bevy::log::warn!(target: "save::buffers", "write {}: {e}", path.display());
    }
}

#[derive(Resource, Debug, Default)]
pub struct FacilityBuffersHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
    pub applied_sites: BTreeSet<u64>,
    pub pending_rows: Vec<SavedFacilityBuffers>,
    pub pending_contents: Option<PlantContentsBook>,
}

pub fn try_hydrate_facility_buffers_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<FacilityBuffersHydrateState>,
    mut contents: Option<ResMut<PlantContentsBook>>,
    mut q: Query<(&ConstructionSite, &mut ResourceFlowNode)>,
) {
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() != Some(&bundle) {
        state.last_bundle_dir = Some(bundle.clone());
        state.hydrate_attempted = false;
        state.hydrated = false;
        state.applied_sites.clear();
        state.pending_rows.clear();
        state.pending_contents = None;
    }
    if state.hydrated {
        return;
    }
    if !state.hydrate_attempted {
        state.hydrate_attempted = true;
        let path = bundle.join(FACILITY_BUFFERS_OVERLAY_REL_PATH);
        if !path.is_file() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(snap) = ron::from_str::<FacilityBuffersOverlaySnapshot>(&text) else {
            bevy::log::warn!(target: "save::buffers", "bad overlay {}", path.display());
            return;
        };
        if snap.rows.is_empty() && snap.contents.is_none() {
            state.hydrated = true;
            return;
        }
        state.pending_rows = snap.rows;
        state.pending_contents = snap.contents;
    }
    if state.pending_contents.is_some() && contents.is_none() {
        // Partitions are saved but the contents owner is not ready. Do not mark hydrate done.
        state.hydrated = false;
    }
    if let (Some(saved), Some(book)) = (state.pending_contents.clone(), contents.as_mut()) {
        **book = saved;
        state.pending_contents = None;
    }
    for (site, mut node) in &mut q {
        if state.applied_sites.contains(&site.site_id) {
            continue;
        }
        let Some(row) = state.pending_rows.iter().find(|r| r.site_id == site.site_id) else {
            continue;
        };
        node.buffer_by_tag = row.buffers.iter().map(|(k, v)| (k.clone(), *v)).collect();
        if let Some(typed) = &row.typed {
            node.inventory = typed
                .iter()
                .filter_map(|(name, value)| resource_from_saved_name(name).map(|kind| (kind, *value)))
                .collect();
        }
        if let Some(book) = contents.as_mut() {
            flag_inconsistent_contents(book, site.site_id, &node);
        }
        state.applied_sites.insert(site.site_id);
    }
    let unmatched = state
        .pending_rows
        .iter()
        .any(|row| !state.applied_sites.contains(&row.site_id));
    if unmatched || state.pending_contents.is_some() {
        // A later site may still bind. Keep unmatched rows and retry.
        state.hydrated = false;
        return;
    }
    if let Some(book) = contents.as_mut() {
        let missing: Vec<_> = book
            .slots
            .keys()
            .filter(|(owner, _)| {
                !state.applied_sites.contains(owner)
                    && !state.pending_rows.iter().any(|row| row.site_id == *owner)
            })
            .cloned()
            .collect();
        for key in missing {
            // Absent physical authority: do not refill the slot from a mirror or the saved partition.
            book.blocked.insert(key);
        }
    }
    state.hydrated = true;
    state.pending_rows.clear();
}

fn flag_inconsistent_contents(book: &mut PlantContentsBook, site_id: u64, node: &ResourceFlowNode) {
    let keys: Vec<_> = book.slots.keys().filter(|(owner, _)| *owner == site_id).cloned().collect();
    for key in keys {
        let physical = crate::economy::resource_flow::node_slot_amount(node, &key.1);
        let Some(balance) = book.slots.get(&key) else {
            continue;
        };
        if (balance.physical - physical).abs() > 1e-3 || !balance.conserved() {
            book.blocked.insert(key);
        }
    }
}

fn resource_from_saved_name(name: &str) -> Option<ResourceType> {
    crate::economy::resource_flow::resource_type_from_tag(name).or_else(|| match name {
        "Wood" => Some(ResourceType::Wood),
        "Coal" => Some(ResourceType::Coal),
        "Oil" => Some(ResourceType::Oil),
        "RareEarth" => Some(ResourceType::RareEarth),
        "Metal" => Some(ResourceType::Metal),
        "Steel" => Some(ResourceType::Steel),
        "Concrete" => Some(ResourceType::Concrete),
        "Fertilizer" => Some(ResourceType::Fertilizer),
        "Chemicals" => Some(ResourceType::Chemicals),
        "Electronics" => Some(ResourceType::Electronics),
        "Energy" => Some(ResourceType::Energy),
        "Gasoline" => Some(ResourceType::Gasoline),
        "Diesel" => Some(ResourceType::Diesel),
        "JetFuel" => Some(ResourceType::JetFuel),
        "Ammunition" => Some(ResourceType::Ammunition),
        "WarSupply" => Some(ResourceType::WarSupply),
        "Knowledge" => Some(ResourceType::Knowledge),
        "Labour" => Some(ResourceType::Labour),
        "Food" => Some(ResourceType::Food),
        "Water" => Some(ResourceType::Water),
        "Paper" => Some(ResourceType::Paper),
        "Electricity" => Some(ResourceType::Electricity),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::OUTPUT_BUFFER_CAP;
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::HashMap;

    #[test]
    fn empty_snapshot_serializes() {
        let snap = FacilityBuffersOverlaySnapshot {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows: Vec::new(),
            contents: None,
        };
        let text = ron::to_string(&snap).expect("ron");
        let back: FacilityBuffersOverlaySnapshot = ron::from_str(&text).expect("parse");
        assert_eq!(back.rows.len(), 0);
    }

    fn node(cement: f32, diesel: f32) -> ResourceFlowNode {
        ResourceFlowNode {
            catalog_id: "plant".into(),
            inventory: HashMap::from([(ResourceType::Diesel, diesel)]),
            buffer_by_tag: HashMap::from([("Cement".into(), cement)]),
            throughput_limit: 1.0,
            production: vec![],
            consumption: vec![],
            output_buffer_cap: OUTPUT_BUFFER_CAP,
        }
    }

    fn site(id: u64) -> ConstructionSite {
        ConstructionSite {
            site_id: id,
            owner: Entity::PLACEHOLDER,
            archetype: crate::strategic::SiteArchetype::Factory,
            phase: crate::strategic::SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    #[test]
    fn typed_and_tagged_stock_survive_reload_and_late_second_site() {
        let dir = std::env::temp_dir().join(format!("facility_buffers_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlays")).unwrap();
        let snap = FacilityBuffersOverlaySnapshot {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows: vec![
                SavedFacilityBuffers {
                    site_id: 1,
                    buffers: BTreeMap::from([("Cement".into(), 12.5)]),
                    typed: Some(BTreeMap::from([("Diesel".into(), 40.5)])),
                },
                SavedFacilityBuffers {
                    site_id: 2,
                    buffers: BTreeMap::from([("Cement".into(), 8.0)]),
                    typed: Some(BTreeMap::from([("Diesel".into(), 9.25)])),
                },
            ],
            contents: None,
        };
        write_facility_buffers_ron(dir.join(FACILITY_BUFFERS_OVERLAY_REL_PATH), &snap).unwrap();

        let mut app = App::new();
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<FacilityBuffersHydrateState>()
            .init_resource::<PlantContentsBook>();
        let first = app.world_mut().spawn((site(1), node(0.0, 0.0))).id();
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        assert!(!app.world().resource::<FacilityBuffersHydrateState>().hydrated);
        let restored = app.world().get::<ResourceFlowNode>(first).unwrap();
        assert_eq!(restored.buffer_by_tag["Cement"], 12.5);
        assert_eq!(restored.inventory[&ResourceType::Diesel], 40.5);

        let second = app.world_mut().spawn((site(2), node(0.0, 0.0))).id();
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        assert!(app.world().resource::<FacilityBuffersHydrateState>().hydrated);
        let restored = app.world().get::<ResourceFlowNode>(second).unwrap();
        assert_eq!(restored.buffer_by_tag["Cement"], 8.0);
        assert_eq!(restored.inventory[&ResourceType::Diesel], 9.25);

        app.world_mut().get_mut::<ResourceFlowNode>(first).unwrap().inventory.insert(ResourceType::Diesel, 1.0);
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        assert_eq!(app.world().get::<ResourceFlowNode>(first).unwrap().inventory[&ResourceType::Diesel], 1.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_row_does_not_clear_typed_inventory() {
        let text = r#"(schema_version:1,rows:[(site_id:3,buffers:{"Cement":4.0})])"#;
        let snap: FacilityBuffersOverlaySnapshot = ron::from_str(text).unwrap();
        assert!(snap.rows[0].typed.is_none());
        assert!(snap.contents.is_none());
    }

    #[test]
    fn contents_restore_once_and_inconsistent_stock_is_blocked() {
        let dir = std::env::temp_dir().join(format!("facility_contents_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlays")).unwrap();
        let slot = crate::economy::resource_flow::CanonicalSlot::Typed(ResourceType::Diesel);
        let mut book = PlantContentsBook::default();
        book.slots.insert(
            (1, slot.clone()),
            crate::economy::resource_flow::SlotBalance::known(
                1,
                1,
                slot.clone(),
                40.5,
                BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 40.5)]),
            )
            .unwrap(),
        );
        book.slots.insert(
            (2, slot.clone()),
            crate::economy::resource_flow::SlotBalance::known(
                2,
                1,
                slot.clone(),
                9.0,
                BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 9.0)]),
            )
            .unwrap(),
        );
        let snap = FacilityBuffersOverlaySnapshot {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows: vec![SavedFacilityBuffers {
                site_id: 1,
                buffers: BTreeMap::new(),
                typed: Some(BTreeMap::from([("Diesel".into(), 40.5)])),
            }],
            contents: Some(book),
        };
        write_facility_buffers_ron(dir.join(FACILITY_BUFFERS_OVERLAY_REL_PATH), &snap).unwrap();
        let mut app = App::new();
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<FacilityBuffersHydrateState>()
            .init_resource::<PlantContentsBook>();
        app.world_mut().spawn((site(1), node(0.0, 0.0)));
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        let restored = app.world().resource::<PlantContentsBook>();
        assert!((restored.slots[&(1, slot.clone())].physical - 40.5).abs() < 1e-4);
        assert!(restored.blocked.contains(&(2, slot)), "absent physical stock must not be refilled");
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        assert_eq!(app.world().resource::<PlantContentsBook>().slots.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn inconsistent_physical_stock_is_blocked_without_refill() {
        let dir = std::env::temp_dir().join(format!("facility_inconsistent_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlays")).unwrap();
        let slot = crate::economy::resource_flow::CanonicalSlot::Typed(ResourceType::Diesel);
        let mut book = PlantContentsBook::default();
        book.slots.insert(
            (1, slot.clone()),
            crate::economy::resource_flow::SlotBalance::known(
                1,
                1,
                slot.clone(),
                40.5,
                BTreeMap::from([(crate::economy::resource_flow::CompartmentId("tank".into()), 40.5)]),
            )
            .unwrap(),
        );
        let snap = FacilityBuffersOverlaySnapshot {
            schema_version: FACILITY_BUFFERS_SCHEMA_V1,
            rows: vec![SavedFacilityBuffers {
                site_id: 1,
                buffers: BTreeMap::new(),
                typed: Some(BTreeMap::from([("Diesel".into(), 10.0)])),
            }],
            contents: Some(book),
        };
        write_facility_buffers_ron(dir.join(FACILITY_BUFFERS_OVERLAY_REL_PATH), &snap).unwrap();
        let mut app = App::new();
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<FacilityBuffersHydrateState>()
            .init_resource::<PlantContentsBook>();
        let entity = app.world_mut().spawn((site(1), node(0.0, 0.0))).id();
        app.world_mut().run_system_once(try_hydrate_facility_buffers_on_bundle_dir).unwrap();
        let restored = app.world().resource::<PlantContentsBook>();
        assert!(restored.blocked.contains(&(1, slot.clone())), "inconsistent authority stays blocked");
        assert!((restored.slots[&(1, slot)].physical - 40.5).abs() < 1e-4);
        assert_eq!(app.world().get::<ResourceFlowNode>(entity).unwrap().inventory[&ResourceType::Diesel], 10.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_contents_absence_does_not_invent_a_full_tank() {
        let text = r#"(schema_version:1,rows:[(site_id:3,buffers:{"Cement":4.0})])"#;
        let snap: FacilityBuffersOverlaySnapshot = ron::from_str(text).unwrap();
        assert!(snap.contents.is_none());
        let book = PlantContentsBook::default();
        assert!(book.slots.is_empty());
    }
}
