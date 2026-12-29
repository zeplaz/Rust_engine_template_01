//! Fixed-site magazines and magazine-loss receipts — RON overlay (HAZ-MAG).
//!
//! Combat owns remaining rounds. Construction sites restore first; this overlay
//! then restores [`MagazineLossBook`] and overwrites [`SiteMagazine`] rounds so
//! [`ensure_air_defense_sites_system`] cannot refill a spent site.

use std::collections::BTreeSet;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::combat::air_defense::SiteMagazine;
use crate::combat::magazine_loss::MagazineLossBook;
use crate::combat::missile_supply::MissilePackage;
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::strategic::ConstructionSite;

pub const SITE_MAGAZINE_OVERLAY_NAME: &str = "site_magazines";
pub const SITE_MAGAZINE_OVERLAY_REL_PATH: &str = "overlays/site_magazines.ron";
pub const SITE_MAGAZINE_SCHEMA_V1: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedSiteMagazine {
    pub site_id: u64,
    pub rounds: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SiteMagazineOverlaySnapshot {
    pub schema_version: u32,
    pub sites: Vec<SavedSiteMagazine>,
    #[serde(default)]
    pub losses: MagazineLossBook,
}

impl SiteMagazineOverlaySnapshot {
    #[must_use]
    pub fn capture(
        q: &Query<(&ConstructionSite, &SiteMagazine)>,
        losses: Option<&MagazineLossBook>,
    ) -> Self {
        let mut sites: Vec<_> = q
            .iter()
            .map(|(site, magazine)| SavedSiteMagazine {
                site_id: site.site_id,
                rounds: magazine.rounds,
            })
            .collect();
        sites.sort_by_key(|row| row.site_id);
        Self {
            schema_version: SITE_MAGAZINE_SCHEMA_V1,
            sites,
            losses: losses.cloned().unwrap_or_default(),
        }
    }
}

#[must_use]
pub fn build_site_magazine_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![OverlaySnapshotRef {
        overlay_name: SITE_MAGAZINE_OVERLAY_NAME.into(),
        artifact_path: SITE_MAGAZINE_OVERLAY_REL_PATH.into(),
    }]
}

pub fn write_site_magazine_ron(path: impl AsRef<Path>, snap: &SiteMagazineOverlaySnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snap)
}

pub fn write_site_magazine_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    magazines: Query<(&ConstructionSite, &SiteMagazine)>,
    losses: Option<Res<MagazineLossBook>>,
) {
    if !flush.0 {
        return;
    }
    let snap = SiteMagazineOverlaySnapshot::capture(&magazines, losses.as_deref());
    let path = settings.bundle_dir.join(SITE_MAGAZINE_OVERLAY_REL_PATH);
    if let Err(e) = write_site_magazine_ron(&path, &snap) {
        bevy::log::warn!(target: "save::magazines", "write {}: {e}", path.display());
    }
}

#[derive(Resource, Debug, Default)]
pub struct SiteMagazineHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    pub hydrated: bool,
    pub applied_sites: BTreeSet<u64>,
    pub pending_rows: Vec<SavedSiteMagazine>,
    pub pending_losses: Option<MagazineLossBook>,
}

pub fn apply_play_hydrate_reset_c_system(
    flag: Res<crate::io::save::PlayHydrateResetRequested>,
    mut magazines: ResMut<SiteMagazineHydrateState>,
) {
    if !flag.0 {
        return;
    }
    *magazines = SiteMagazineHydrateState::default();
}

pub fn try_hydrate_site_magazines_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<SiteMagazineHydrateState>,
    mut losses: Option<ResMut<MagazineLossBook>>,
    mut magazines: Query<(&ConstructionSite, &mut SiteMagazine, Option<&mut MissilePackage>)>,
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
        state.pending_losses = None;
        if let Some(book) = losses.as_mut() {
            **book = MagazineLossBook::default();
        }
    }
    if state.hydrated {
        return;
    }
    if !state.hydrate_attempted {
        state.hydrate_attempted = true;
        let path = bundle.join(SITE_MAGAZINE_OVERLAY_REL_PATH);
        if !path.is_file() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(snap) = ron::from_str::<SiteMagazineOverlaySnapshot>(&text) else {
            bevy::log::warn!(target: "save::magazines", "bad overlay {}", path.display());
            return;
        };
        state.pending_rows = snap.sites;
        state.pending_losses = Some(snap.losses);
    }
    if state.pending_losses.is_some() && losses.is_none() {
        state.hydrated = false;
    }
    if let (Some(saved), Some(book)) = (state.pending_losses.clone(), losses.as_mut()) {
        **book = saved;
        state.pending_losses = None;
    }
    for (site, mut magazine, mut package) in &mut magazines {
        if state.applied_sites.contains(&site.site_id) {
            continue;
        }
        let Some(row) = state.pending_rows.iter().find(|row| row.site_id == site.site_id) else {
            continue;
        };
        magazine.rounds = row.rounds;
        if let Some(package) = package.as_mut() {
            package.counts[magazine.kind.missile_class().index()] = row.rounds;
        }
        state.applied_sites.insert(site.site_id);
    }
    let unmatched = state
        .pending_rows
        .iter()
        .any(|row| !state.applied_sites.contains(&row.site_id));
    if unmatched || state.pending_losses.is_some() {
        state.hydrated = false;
        return;
    }
    state.hydrated = true;
    state.pending_rows.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::air_defense::ensure_air_defense_sites_system;
    use crate::combat::ballistics::InterceptorKind;
    use crate::economy::activation::BuildingDefinitionRef;
    use crate::economy::resource_flow::{CompartmentId, IncidentId, ReleaseReceipt};
    use crate::strategic::SiteArchetype;
    use bevy::ecs::system::RunSystemOnce;

    fn site(id: u64) -> ConstructionSite {
        ConstructionSite {
            site_id: id,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Factory,
            phase: crate::strategic::SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    fn spent_book(site_id: u64) -> MagazineLossBook {
        MagazineLossBook {
            spent: ["site:".to_owned() + &site_id.to_string()].into_iter().collect(),
            receipts: vec![ReleaseReceipt {
                incident: IncidentId { owner: site_id, instance_generation: 1, sequence: 1 },
                compartment: CompartmentId("magazine".into()),
                requested: 6.0,
                accepted: 6.0,
                physical_after: 0.0,
                compartment_after: 0.0,
            }],
        }
    }

    #[test]
    fn magazine_overlay_round_trips_spent_and_partial_rounds() {
        let snap = SiteMagazineOverlaySnapshot {
            schema_version: SITE_MAGAZINE_SCHEMA_V1,
            sites: vec![
                SavedSiteMagazine { site_id: 7, rounds: 0 },
                SavedSiteMagazine { site_id: 8, rounds: 3 },
            ],
            losses: spent_book(7),
        };
        let text = ron::to_string(&snap).unwrap();
        let back: SiteMagazineOverlaySnapshot = ron::from_str(&text).unwrap();
        assert_eq!(back, snap);
        assert!(back.losses.spent.contains("site:7"));
        assert_eq!(back.sites[1].rounds, 3);
    }

    #[test]
    fn reload_does_not_refill_a_spent_or_partial_site_magazine() {
        let dir = std::env::temp_dir().join(format!("site_magazines_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlays")).unwrap();
        let snap = SiteMagazineOverlaySnapshot {
            schema_version: SITE_MAGAZINE_SCHEMA_V1,
            sites: vec![
                SavedSiteMagazine { site_id: 7, rounds: 0 },
                SavedSiteMagazine { site_id: 8, rounds: 3 },
            ],
            losses: spent_book(7),
        };
        write_site_magazine_ron(dir.join(SITE_MAGAZINE_OVERLAY_REL_PATH), &snap).unwrap();

        let mut app = App::new();
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<SiteMagazineHydrateState>()
            .init_resource::<MagazineLossBook>();
        let spent = app
            .world_mut()
            .spawn((
                site(7),
                BuildingDefinitionRef { catalog_id: "sam_site_medium_v1".into() },
            ))
            .id();
        let partial = app
            .world_mut()
            .spawn((
                site(8),
                BuildingDefinitionRef { catalog_id: "sam_site_medium_v1".into() },
            ))
            .id();

        app.world_mut().run_system_once(try_hydrate_site_magazines_on_bundle_dir).unwrap();
        assert!(app.world().resource::<MagazineLossBook>().spent.contains("site:7"));
        assert!(!app.world().resource::<SiteMagazineHydrateState>().hydrated);

        app.world_mut().run_system_once(ensure_air_defense_sites_system).unwrap();
        app.world_mut().flush();
        app.world_mut().run_system_once(try_hydrate_site_magazines_on_bundle_dir).unwrap();
        assert!(app.world().resource::<SiteMagazineHydrateState>().hydrated);
        assert_eq!(app.world().get::<SiteMagazine>(spent).unwrap().rounds, 0);
        assert_eq!(app.world().get::<SiteMagazine>(partial).unwrap().rounds, 3);
        assert_eq!(
            app.world().get::<MissilePackage>(spent).unwrap().count(InterceptorKind::SamMedium.missile_class()),
            0
        );
        assert_eq!(
            app.world().get::<MissilePackage>(partial).unwrap().count(InterceptorKind::SamMedium.missile_class()),
            3
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_magazine_overlay_clears_a_stale_spent_book() {
        let dir = std::env::temp_dir().join(format!("site_magazines_legacy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut app = App::new();
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() })
            .init_resource::<SiteMagazineHydrateState>()
            .insert_resource(spent_book(7));
        let live = app
            .world_mut()
            .spawn((
                site(7),
                BuildingDefinitionRef { catalog_id: "sam_site_medium_v1".into() },
            ))
            .id();
        app.world_mut().run_system_once(try_hydrate_site_magazines_on_bundle_dir).unwrap();
        assert!(app.world().resource::<MagazineLossBook>().spent.is_empty());
        app.world_mut().run_system_once(ensure_air_defense_sites_system).unwrap();
        app.world_mut().flush();
        let magazine = app.world().get::<SiteMagazine>(live).unwrap();
        assert_eq!(magazine.kind, InterceptorKind::SamMedium);
        assert!(magazine.rounds > 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
