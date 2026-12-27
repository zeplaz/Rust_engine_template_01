//! PAR-REVDIR manifest + SHA-256 recipe, moved unchanged from the render reader behind a shim.
//!
//! The hash is SHA-256 over every file in a revision folder except `manifest.json`, sorted by
//! `/`-separated relative path, each fed as the path bytes, one 0 byte, then the file bytes.

use crate::Rights;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Debug, Clone)]
pub struct Manifest {
    pub package_id: String,
    pub revision: u32,
    pub sha256: String,
    #[serde(default)]
    pub parent_sha256: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub rights: Rights,
}

#[derive(Deserialize, Debug, Clone)]
pub struct RevisionRecord {
    pub revision: u32,
    #[serde(default)]
    pub sha256: Option<String>,
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub fix_revision: Option<u32>,
}

/// Recursively collect a revision folder's files keyed by `/`-separated relative path, skipping
/// `manifest.json` (whose own bytes are never hashed).
pub fn revision_files(dir: &Path, relative: &str, files: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_str().ok_or("invalid revision filename")?;
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        let key = format!("{relative}{name}");
        if file_type.is_dir() {
            revision_files(&entry.path(), &format!("{key}/"), files)?;
        } else if file_type.is_file() {
            if key != "manifest.json" {
                files.insert(key, entry.path());
            }
        } else {
            return Err(format!("unsupported revision entry {key}"));
        }
    }
    Ok(())
}

/// PAR-REVDIR recipe: SHA-256 over every file except `manifest.json`, sorted by `/`-separated
/// relative path, each fed as path bytes, one 0 byte, then the file bytes.
pub fn revision_hash(dir: &Path) -> Result<String, String> {
    let mut files = BTreeMap::new();
    revision_files(dir, "", &mut files)?;
    let mut digest = Sha256::new();
    for (rel, path) in files {
        digest.update(rel);
        digest.update([0]);
        digest.update(fs::read(path).map_err(|e| e.to_string())?);
    }
    Ok(format!("{:x}", digest.finalize()))
}

/// Discover the `rev_<n>/` folders of one package directory, keyed by revision number.
pub fn revision_dirs(dir: &Path) -> Result<BTreeMap<u32, PathBuf>, String> {
    let mut revisions = BTreeMap::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if let Some(n) = name.to_str().and_then(|name| name.strip_prefix("rev_"))
            .and_then(|n| n.parse::<u32>().ok()).filter(|&n| n > 0)
        {
            if name.to_str() != Some(format!("rev_{n}").as_str())
                || !entry.file_type().map_err(|e| e.to_string())?.is_dir()
            {
                return Err(format!("invalid revision directory {}", name.to_string_lossy()));
            }
            revisions.insert(n, entry.path());
        }
    }
    Ok(revisions)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Recognize the pre-manifest numeric-only layout for diagnostics, not publication.
/// An indexed revision or partially present art is still subject to normal manifest
/// verification. This does not change the simulation profile or art fallback policy.
pub fn is_legacy_numeric_only_revision(dir: &Path, n: u32) -> bool {
    if n == 0 || dir.join("revisions.json").exists() || !dir.join("building_bays.json").is_file() {
        return false;
    }
    let revision = dir.join(format!("rev_{n}"));
    let Ok(mut entries) = fs::read_dir(&revision) else { return false };
    let Some(Ok(entry)) = entries.next() else { return false };
    if entry.file_name() != "sim_profile.json" || !entry.file_type().is_ok_and(|ty| ty.is_file())
        || entries.next().is_some()
    {
        return false;
    }
    let Ok(profile) = read_json::<serde_json::Value>(&entry.path()) else { return false };
    profile.get("schema").and_then(|v| v.as_str()) == Some("sim_profile_v1")
        && profile.get("equipment_power").and_then(|v| v.as_f64()).is_some_and(|v| v.is_finite() && v >= 0.0)
        && profile.get("equipment_workers").and_then(|v| v.as_u64()).is_some_and(|v| u32::try_from(v).is_ok())
}

/// Parse the variant-level `revisions.json` rows (an empty map when the file is absent).
pub fn revision_records(dir: &Path) -> Result<BTreeMap<u32, RevisionRecord>, String> {
    let path = dir.join("revisions.json");
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let rows: serde_json::Value = read_json(&path)?;
    let records: Vec<RevisionRecord> = serde_json::from_value(if rows.is_array() {
        rows
    } else {
        rows.get("revisions").cloned().ok_or("missing revision records")?
    })
    .map_err(|e| e.to_string())?;
    let mut by_revision = BTreeMap::new();
    for row in records {
        if row.revision == 0 || by_revision.insert(row.revision, row).is_some() {
            return Err("invalid or duplicate revision record".into());
        }
    }
    Ok(by_revision)
}

/// Verify a revision folder's manifest identity and SHA-256, returning the manifest hash.
pub fn verify_revision(dir: &Path, id: &str, n: u32, row: Option<&RevisionRecord>) -> Result<String, String> {
    let manifest: Manifest = read_json(&dir.join("manifest.json"))?;
    if manifest.package_id != id || manifest.revision != n {
        return Err("revision manifest identity mismatch".into());
    }
    if row.and_then(|r| r.sha256.as_deref()).is_some_and(|hash| hash != manifest.sha256)
        || revision_hash(dir)? != manifest.sha256
    {
        return Err("revision SHA-256 mismatch".into());
    }
    Ok(manifest.sha256)
}

