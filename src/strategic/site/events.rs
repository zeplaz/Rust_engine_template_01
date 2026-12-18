//! Construction site events (P2-A).

use bevy::prelude::*;

use super::components::SiteArchetype;
use super::parametric::CommittedPlacementSnapshot;
use super::resources::{FootprintTiles, SiteId};
use crate::strategic::build_order::BuildSiteTile;
use crate::strategic::spatial_network::LayerType;

/// Commit a planned site: allocates [`SiteId`] when `site_id` is [`SiteId::UNASSIGNED`].
#[derive(Message, Clone, Debug)]
pub struct CommitConstructionSiteEvent {
    pub site_id: SiteId,
    pub owner: Entity,
    pub archetype: SiteArchetype,
    pub origin: BuildSiteTile,
    pub footprint: FootprintTiles,
    pub layer: LayerType,
    /// Catalog row from `BuildingDefinitionRegistry` when placed from JSON/builtin intent.
    pub catalog_id: Option<String>,
    /// Parametric weighted footprint (preview + commit share raster in `crate::construction`).
    pub placement: Option<CommittedPlacementSnapshot>,
    /// The structure already stands (a map's existing town / plant at scenario start, a loaded
    /// save): it enters the funnel `Operational` with its bill met, so activation, power, cooling
    /// and logistics attach exactly as they do when a build finishes. `false` = a new build.
    pub start_built: bool,
    /// Saved package revision. `0` means a new placement: commit uses the newest published revision.
    pub package_revision: u32,
    /// Set when load remapped a recalled revision; capture writes the note back.
    pub recall_from: Option<u32>,
    pub recall_reason: Option<String>,
    /// Condition preserved when restoring a site from a save.
    pub equipment_state: Option<crate::construction::studio_equipment_state::StudioEquipmentState>,
}
