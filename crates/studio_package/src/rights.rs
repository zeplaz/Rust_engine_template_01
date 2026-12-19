//! Package rights (`use`, `source`, `trade`), part of the revision manifest (PAR-REV rule 1).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rights {
    #[serde(rename = "use")]
    pub use_: bool,
    pub source: bool,
    pub trade: bool,
}

