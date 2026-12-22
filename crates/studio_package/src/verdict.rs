//! One stable verdict id plus one reason sentence per failure (PAR-SCHEMA rule 4).

use serde::{Deserialize, Serialize};

/// A single package failure: a stable id and one reason sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub id: String,
    pub reason: String,
}

/// Build a verdict from `id` and `reason`.
#[must_use]
pub fn verdict(id: impl Into<String>, reason: impl Into<String>) -> Verdict {
    Verdict { id: id.into(), reason: reason.into() }
}

/// Stable verdict ids (PAR-SCHEMA). Every surface shows the same id and reason.
pub mod ids {
    /// A bay has more storeys than the limits file allows.
    pub const STOREYS: &str = "limit.storeys";
    /// More authored lights than the shared light pool.
    pub const LIGHT_POOL: &str = "limit.light_pool";
    /// More aimed (spot) lights than the shared spot budget.
    pub const SPOT_SLOTS: &str = "limit.spot_slots";
    /// A mask rule failed (cells 0/1, at least one occupied, emission mask dimensions).
    pub const MASKS: &str = "limit.masks";
    /// A footprint bound failed (min per axis, four bays per tile, total bay budget).
    pub const FOOTPRINT: &str = "limit.footprint";
    /// The package `schema` value is not in the accepted list.
    pub const SCHEMA_VERSION: &str = "schema.version";
    /// A connector's ordered endpoint identities or geometry are invalid.
    pub const CONNECTOR_PINS: &str = "connector.pins";
}

