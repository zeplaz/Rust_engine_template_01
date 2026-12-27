//! Bevy-free Studio package leaf crate.
//!
//! Owns the package DTOs (`artist_bays_v1`), the single limits file, validation verdicts with
//! stable ids, the PAR-REVDIR manifest + SHA-256 hash recipe, and package rights. The
//! [`studio_package_check`](check) binary is what the Studio calls for a verdict; nothing here
//! depends on Bevy, so it is a leaf of [`engine_core`](https://github.com/) in spirit (a sibling
//! under `crates/`, not a part of it).

pub mod bays;
pub mod check;
pub mod frontage;
pub mod limits;
pub mod manifest;
pub mod rights;
pub mod verdict;

pub use bays::{
    material_rgb, Bay, ConnectorKind, ConnectorPin, ConnectorRow, EquipmentRow, OutletAnchor, PropKind, PropModule,
    WallSection, WallStyle, YardCell, YardFill,
};
pub use check::{check_bays, check_package, connector_pin_verdicts, CheckReport};
pub use frontage::{
    AccessPadKind, AccessService, AuthoredAccess, AuthoredDoor, AuthoredPad, AuthoredRoute,
    AuthoredTie, Cell, Frontage,
};
pub use limits::{FootprintLimits, Limits, MaskLimits, DEFAULT_MAX_TOTAL_BAYS, LIMITS_FILE};
pub use manifest::{
    is_legacy_numeric_only_revision, revision_dirs, revision_files, revision_hash, revision_records, verify_revision, Manifest,
    RevisionRecord,
};
pub use rights::Rights;
pub use verdict::Verdict;

