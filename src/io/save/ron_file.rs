//! Shared read and write of one RON save file. Overlays keep their own capture, schema checks and migration.

use std::io::{Error, ErrorKind, Result};
use std::path::Path;

use serde::{de::DeserializeOwned, Serialize};

/// Write `value` as pretty RON, creating the parent folder when it is missing.
pub fn write_ron_file<T: Serialize>(path: impl AsRef<Path>, value: &T) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(value, ron::ser::PrettyConfig::default())
        .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
    std::fs::write(path, text)
}

/// Read one RON file. Text that does not parse as `T` is `InvalidData`.
pub fn read_ron_file<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T> {
    let text = std::fs::read_to_string(path)?;
    ron::from_str(&text).map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ron_file_creates_folders_round_trips_and_reports_bad_text() {
        let dir = std::env::temp_dir().join(format!("ron_file_{}", std::process::id()));
        let path = dir.join("overlays/rows.ron");
        let rows = vec![(1_u32, "a".to_string()), (2, "b".to_string())];
        write_ron_file(&path, &rows).unwrap();
        assert_eq!(read_ron_file::<Vec<(u32, String)>>(&path).unwrap(), rows);
        std::fs::write(&path, "[(1,").unwrap();
        assert_eq!(read_ron_file::<Vec<(u32, String)>>(&path).unwrap_err().kind(), ErrorKind::InvalidData);
        let missing = read_ron_file::<Vec<(u32, String)>>(dir.join("none.ron")).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
