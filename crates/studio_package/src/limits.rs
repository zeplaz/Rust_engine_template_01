//! The single limits file. The Studio may read it for display; only this crate enforces it.

use serde::Deserialize;
use std::path::Path;
use std::sync::OnceLock;

/// Where the limits file lives, relative to the repository root (the game's working directory).
pub const LIMITS_FILE: &str = "assets/configs/buildings/studio_package_limits_v1.json";

/// Total bays a package may span when the limits file is absent. A test holds it equal to the
/// shipped file, which is the one source (SCALE-LIMIT). 65 536 bays is 1024 m by 1024 m.
pub const DEFAULT_MAX_TOTAL_BAYS: u64 = 65536;

/// Bounds on the playable tile mask (four bays per tile, no fixed per-axis ceiling; a total bay
/// budget guards allocation).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct FootprintLimits {
    pub min_bays_per_axis: u32,
    pub bays_per_tile: u32,
    pub max_total_bays: u64,
}

impl Default for FootprintLimits {
    fn default() -> Self {
        Self { min_bays_per_axis: 2, bays_per_tile: 4, max_total_bays: DEFAULT_MAX_TOTAL_BAYS }
    }
}

/// Mask rules (descriptive; the [`crate::check`] module enforces the exact invariants).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct MaskLimits {
    pub rule: String,
}

impl Default for MaskLimits {
    fn default() -> Self {
        Self { rule: "row-major, cells 0 or 1, at least one occupied".into() }
    }
}

/// The canonical Studio package limits, loaded from
/// `assets/configs/buildings/studio_package_limits_v1.json`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct Limits {
    pub schema: String,
    pub storeys: u32,
    pub light_pool: u32,
    pub spot_slots: u32,
    pub spot_shadowed: u32,
    pub bay_m: u32,
    pub storey_m: u32,
    pub tile_m: u32,
    pub footprint: FootprintLimits,
    pub masks: MaskLimits,
    pub accepted_schemas: Vec<String>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            schema: "studio_package_limits_v1".into(),
            storeys: 12,
            light_pool: 24,
            spot_slots: 4,
            spot_shadowed: 2,
            bay_m: 4,
            storey_m: 3,
            tile_m: 16,
            footprint: FootprintLimits::default(),
            masks: MaskLimits::default(),
            accepted_schemas: vec!["artist_bays_v1".into()],
        }
    }
}

impl Limits {
    /// Load the limits file. Returns the parsed limits, or a descriptive error.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Load the limits file, falling back to [`Limits::default`] when the file is absent.
    #[must_use]
    pub fn load_or_default(path: &Path) -> Self {
        Self::load(path).unwrap_or_default()
    }

    /// The limits every reader in one process shares: the limits file, read once, or the defaults
    /// when it is absent. Estimate, plot and package load all take their budget from here.
    #[must_use]
    pub fn shared() -> &'static Self {
        static SHARED: OnceLock<Limits> = OnceLock::new();
        SHARED.get_or_init(|| Self::load_or_default(Path::new(LIMITS_FILE)))
    }
}

