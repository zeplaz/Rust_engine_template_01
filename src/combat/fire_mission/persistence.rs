//! RON save/load overlay for StrikePackageBook (+ FireCapable queue snapshots).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::book::StrikePackageBook;
use super::capable::{ArtilleryMagazine, DeployState, FireCapable, LocalMissionRef};
const OVERLAY_NAME: &str = "strike_packages_v1.ron";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StrikePackageOverlay {
    pub schema_version: u32,
    pub book: StrikePackageBook,
    pub platforms: Vec<PlatformPersist>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatformPersist {
    pub entity_bits: u64,
    pub callsign: String,
    pub deploy_state: DeployState,
    pub deploy_timer_sec: f32,
    pub reload_timer_sec: f32,
    pub local_mission_queue: Vec<LocalMissionRef>,
    pub artillery_magazine: Option<ArtilleryMagazine>,
}

fn overlay_path(bundle_dir: &std::path::Path) -> std::path::PathBuf {
    bundle_dir.join(OVERLAY_NAME)
}

pub fn write_strike_package_overlay(
    bundle_dir: &std::path::Path,
    book: &StrikePackageBook,
    platforms: &[(u64, &FireCapable, Option<&ArtilleryMagazine>)],
) -> Result<(), String> {
    let overlay = StrikePackageOverlay {
        schema_version: 1,
        book: book.clone(),
        platforms: platforms
            .iter()
            .map(|(bits, fc, mag)| PlatformPersist {
                entity_bits: *bits,
                callsign: fc.callsign.clone(),
                deploy_state: fc.deploy_state,
                deploy_timer_sec: fc.deploy_timer_sec,
                reload_timer_sec: fc.reload_timer_sec,
                local_mission_queue: fc.local_mission_queue.clone(),
                artillery_magazine: mag.cloned(),
            })
            .collect(),
    };
    let text = ron::ser::to_string_pretty(&overlay, ron::ser::PrettyConfig::new())
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(bundle_dir).map_err(|e| e.to_string())?;
    std::fs::write(overlay_path(bundle_dir), text).map_err(|e| e.to_string())
}

pub fn read_strike_package_overlay(
    bundle_dir: &std::path::Path,
) -> Result<StrikePackageOverlay, String> {
    let text = std::fs::read_to_string(overlay_path(bundle_dir)).map_err(|e| e.to_string())?;
    ron::from_str(&text).map_err(|e| e.to_string())
}

pub fn write_strike_package_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    book: Res<StrikePackageBook>,
    platforms: Query<(Entity, &FireCapable, Option<&ArtilleryMagazine>)>,
) {
    if !flush.0 {
        return;
    }
    let dir = settings.bundle_dir.clone();
    let snap: Vec<(u64, &FireCapable, Option<&ArtilleryMagazine>)> = platforms
        .iter()
        .map(|(e, fc, mag)| (e.to_bits(), fc, mag))
        .collect();
    if let Err(e) = write_strike_package_overlay(&dir, &book, &snap) {
        warn!("strike_packages overlay write failed: {e}");
    }
}

pub fn hydrate_strike_package_overlay_system(
    mut book: ResMut<StrikePackageBook>,
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut platforms: Query<(Entity, &mut FireCapable, Option<&mut ArtilleryMagazine>)>,
    mut hydrated: Local<bool>,
) {
    if *hydrated {
        return;
    }
    let Some(settings) = settings else {
        return;
    };
    let path = overlay_path(&settings.bundle_dir);
    if !path.exists() {
        *hydrated = true;
        return;
    }
    match read_strike_package_overlay(&settings.bundle_dir) {
        Ok(overlay) => {
            *book = overlay.book;
            for p in overlay.platforms {
                for (e, mut fc, mut mag) in platforms.iter_mut() {
                    if e.to_bits() != p.entity_bits && fc.callsign != p.callsign {
                        continue;
                    }
                    fc.deploy_state = p.deploy_state;
                    fc.deploy_timer_sec = p.deploy_timer_sec;
                    fc.reload_timer_sec = p.reload_timer_sec;
                    fc.local_mission_queue = p.local_mission_queue.clone();
                    if let (Some(src), Some(dst)) = (&p.artillery_magazine, mag.as_mut()) {
                        **dst = src.clone();
                    }
                }
            }
            *hydrated = true;
        }
        Err(e) => {
            warn!("strike_packages overlay hydrate failed: {e}");
            *hydrated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::fire_mission::types::{FireDomain, StrikePackage};

    #[test]
    fn ron_roundtrip_book() {
        let mut book = StrikePackageBook::default();
        book.insert(StrikePackage::new_draft("SP-0001", "Alpha", FireDomain::Missile));
        let dir = std::env::temp_dir().join("strike_pkg_test_overlay");
        let _ = std::fs::remove_dir_all(&dir);
        write_strike_package_overlay(&dir, &book, &[]).expect("write");
        let loaded = read_strike_package_overlay(&dir).expect("read");
        assert_eq!(loaded.book.packages.len(), 1);
        assert_eq!(loaded.book.packages[0].name, "Alpha");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
