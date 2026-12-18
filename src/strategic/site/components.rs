//! ECS components for operational construction sites (P2-A).

use bevy::prelude::*;

use super::resources::{FootprintTiles, SiteConstructionPhase, SiteId};
use crate::strategic::build_order::BuildSiteTile;
use crate::strategic::spatial_network::LayerType;

pub use crate::construction::SiteStageProgress;

// -----------------------------------------------------------------------------
// Site identity & lifecycle
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SiteArchetype {
    CivilHousing,
    Factory,
    PowerPlant,
    RailDepot,
    MilitaryBase,
    /// Fixed-wing / sortie airbase (fire-control Air domain).
    Airbase,
    RadarSite,
    SensorPost,
    TrenchLine,
    BunkerComplex,
    /// Strip fortification (Defense catalog Defensive wall) — not a base compound.
    DefensiveWall,
    /// Manufactured heavy deployable (Dragon's teeth) — COD-DEPLOYABLE-PLACE-001.
    DragonTeeth,
    /// Manufactured light deployable (Minefield) — COD-DEPLOYABLE-PLACE-001.
    Minefield,
    FuelDepot,
    WaterPlant,
    /// Embankment / gravity dam spanning a river channel (DF-4).
    Dam,
}

/// Bitmask of required / connected [`crate::strategic::spatial_network::NetworkType`] lanes (expand as graphs mature).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetworkMask(pub u32);

#[derive(Component, Debug, Clone)]
pub struct ConstructionSite {
    pub site_id: u64,
    pub owner: Entity,
    pub archetype: SiteArchetype,
    pub phase: SiteConstructionPhase,
    pub operational_readiness: f32,
}

#[derive(Component, Debug, Clone)]
pub struct SiteFootprint {
    pub tiles: Vec<IVec2>,
    pub layer: LayerType,
}

/// Authoritative sparse weights for a committed parametric site.
#[derive(Component, Debug, Clone)]
pub struct SiteWeightedFootprint {
    pub weights: Vec<(IVec2, f32)>,
}

/// Scale exponents applied at industrial activation (Phase 4 hooks).
#[derive(Component, Debug, Clone, Copy)]
pub struct BuildingScaleParams {
    pub scale_factor: f32,
    pub effective_scale: f32,
}

/// PG-3 — procedural assembly request derived at commit; read by render extract + tile atlas stamp.
#[derive(Component, Debug, Clone)]
pub struct ProceduralBuildingSpec(pub crate::construction::procedural::ProceduralBuildingRequest);

#[derive(Component, Debug, Clone)]
pub struct SiteResourceManifest {
    pub concrete_required: f32,
    pub steel_required: f32,
    pub fuel_required: f32,
    pub machinery_required: f32,

    pub delivered_concrete: f32,
    pub delivered_steel: f32,
    pub delivered_fuel: f32,
    pub delivered_machinery: f32,

    /// Cumulative units built into the building (written by the construction stage tick as
    /// progress advances; logistics removes the same units from the site's stock).
    pub consumed_concrete: f32,
    pub consumed_steel: f32,
    pub consumed_fuel: f32,
    pub consumed_machinery: f32,
}

impl Default for SiteResourceManifest {
    fn default() -> Self {
        Self {
            concrete_required: 0.0,
            steel_required: 0.0,
            fuel_required: 0.0,
            machinery_required: 0.0,
            delivered_concrete: 0.0,
            delivered_steel: 0.0,
            delivered_fuel: 0.0,
            delivered_machinery: 0.0,
            consumed_concrete: 0.0,
            consumed_steel: 0.0,
            consumed_fuel: 0.0,
            consumed_machinery: 0.0,
        }
    }
}

impl SiteResourceManifest {
    /// The authored structural quantities, or the legacy catalog bill when no plan is present.
    #[must_use]
    pub fn for_construction(
        cost: u32,
        materials: Option<crate::construction::studio_estimate::StudioMaterials>,
    ) -> Self {
        let Some(materials) = materials else {
            return Self::bill_for_construction_cost(cost);
        };
        Self {
            concrete_required: materials.concrete as f32,
            steel_required: materials.steel as f32,
            fuel_required: materials.fuel as f32,
            machinery_required: materials.machinery as f32,
            ..Self::default()
        }
    }

    /// Smallest delivered / required over the materials with a bill; 1 without a bill.
    /// Progressive construction can only reach this fraction: the scarcest material limits it.
    #[must_use]
    pub fn min_delivered_ratio(&self) -> f32 {
        [
            (self.concrete_required, self.delivered_concrete),
            (self.steel_required, self.delivered_steel),
            (self.fuel_required, self.delivered_fuel),
            (self.machinery_required, self.delivered_machinery),
        ]
        .into_iter()
        .filter(|(required, _)| *required > 0.0)
        .map(|(required, delivered)| (delivered / required).clamp(0.0, 1.0))
        .fold(1.0, f32::min)
    }

    /// Materials with a bill not yet fully delivered, with the whole units still missing.
    #[must_use]
    pub fn short_materials(&self) -> Vec<(&'static str, u32)> {
        [
            ("Concrete", self.concrete_required, self.delivered_concrete),
            ("Steel", self.steel_required, self.delivered_steel),
            ("Diesel", self.fuel_required, self.delivered_fuel),
            ("Machinery", self.machinery_required, self.delivered_machinery),
        ]
        .into_iter()
        .filter(|(_, required, delivered)| delivered < required)
        .map(|(tag, required, delivered)| (tag, (required - delivered).ceil() as u32))
        .collect()
    }

    /// Mark `progress` (0..=1) of the bill as built into the building. Never decreases.
    pub fn consume_to_progress(&mut self, progress: f32) {
        let p = progress.clamp(0.0, 1.0);
        self.consumed_concrete = self.consumed_concrete.max(self.concrete_required * p);
        self.consumed_steel = self.consumed_steel.max(self.steel_required * p);
        self.consumed_fuel = self.consumed_fuel.max(self.fuel_required * p);
        self.consumed_machinery = self.consumed_machinery.max(self.machinery_required * p);
    }

    /// The bill as already met and built in (a structure that stands at map start / on load).
    #[must_use]
    pub fn as_built(mut self) -> Self {
        self.delivered_concrete = self.concrete_required;
        self.delivered_steel = self.steel_required;
        self.delivered_fuel = self.fuel_required;
        self.delivered_machinery = self.machinery_required;
        self.consumed_concrete = self.concrete_required;
        self.consumed_steel = self.steel_required;
        self.consumed_fuel = self.fuel_required;
        self.consumed_machinery = self.machinery_required;
        self
    }

    /// Bill of materials for a catalog building: whole units scaled from its `construction_cost`
    /// (cost 500 gives 100 concrete, 40 steel, 20 fuel, 10 machinery, the old stub bill).
    #[must_use]
    pub fn bill_for_construction_cost(construction_cost: u32) -> Self {
        let c = construction_cost.max(1) as f32;
        Self {
            concrete_required: (c * 0.20).ceil(),
            steel_required: (c * 0.08).ceil(),
            fuel_required: (c * 0.04).ceil(),
            machinery_required: (c * 0.02).ceil(),
            ..Self::default()
        }
    }

    /// Aggregate delivered / required in [0, 1]; 1 = fully supplied for construction phase.
    #[inline]
    pub fn delivered_ratio(&self) -> f32 {
        let mut num = 0u32;
        let mut acc = 0.0f32;
        if self.concrete_required > 0.0 {
            num += 1;
            acc += (self.delivered_concrete / self.concrete_required).clamp(0.0, 1.0);
        }
        if self.steel_required > 0.0 {
            num += 1;
            acc += (self.delivered_steel / self.steel_required).clamp(0.0, 1.0);
        }
        if self.fuel_required > 0.0 {
            num += 1;
            acc += (self.delivered_fuel / self.fuel_required).clamp(0.0, 1.0);
        }
        if self.machinery_required > 0.0 {
            num += 1;
            acc += (self.delivered_machinery / self.machinery_required).clamp(0.0, 1.0);
        }
        if num == 0 {
            return 1.0;
        }
        acc / num as f32
    }
}

/// A staged site in `UnderConstruction` whose progress is held back by missing materials
/// (written by `construction::advance_site_construction_tick_system`, cleared once the bill is
/// delivered). Presentation reads it to show why a site is not advancing.
#[derive(Component, Debug, Clone)]
pub struct SiteMaterialStarved {
    /// Scarcest delivered / required fraction across the bill, `[0, 1)`.
    pub delivered_ratio: f32,
    /// Materials still short, with whole units missing (`("Steel", 40)`).
    pub missing: Vec<(&'static str, u32)>,
}

#[derive(Component, Debug, Clone)]
pub struct SiteNetworkAttachment {
    pub required_networks: NetworkMask,
    pub connected_networks: NetworkMask,
}

impl Default for SiteNetworkAttachment {
    fn default() -> Self {
        Self {
            required_networks: NetworkMask(0),
            connected_networks: NetworkMask(0),
        }
    }
}

#[derive(Component, Debug, Clone)]
pub struct SiteTerrainValidation {
    pub slope_ok: bool,
    pub hydrology_ok: bool,
    pub geology_ok: bool,
    pub flood_risk: f32,
}

impl Default for SiteTerrainValidation {
    fn default() -> Self {
        Self {
            slope_ok: true,
            hydrology_ok: true,
            geology_ok: true,
            flood_risk: 0.0,
        }
    }
}

#[derive(Component, Debug, Clone)]
pub struct SiteOperationalStats {
    pub workforce_ratio: f32,
    pub supply_ratio: f32,
    pub power_ratio: f32,
    pub integrity: f32,
}

impl Default for SiteOperationalStats {
    fn default() -> Self {
        Self {
            workforce_ratio: 0.0,
            supply_ratio: 0.0,
            power_ratio: 0.0,
            integrity: 1.0,
        }
    }
}

/// Player / AI **planned** site — inspectable; pairs with [`ConstructionSite`] after commit.
#[derive(Component, Clone, Debug)]
pub struct PlannedSite {
    pub site_id: SiteId,
    pub origin: BuildSiteTile,
    pub footprint: FootprintTiles,
    pub archetype: SiteArchetype,
    pub layer: LayerType,
    pub catalog_id: Option<String>,
    pub placement: Option<super::parametric::CommittedPlacementSnapshot>,
}

/// Looks pin and optional recall applied on load (PAR-REV / CSP-SAVE-REV).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SitePackagePin {
    pub package_revision: u32,
    pub recall_from: Option<u32>,
    pub recall_reason: Option<String>,
}

/// Card note after a recalled revision was remapped to its fix.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SiteRecallNote {
    pub from_revision: u32,
    pub to_revision: u32,
    pub reason: String,
}

impl PlannedSite {
    #[must_use]
    pub fn rotation_quarter_turns(&self) -> u8 {
        self.placement.as_ref().map_or(0, |placement| placement.rotation_quarter_turns)
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct SiteConstructionRate {
    pub labor_efficiency: f32,
    pub machinery_efficiency: f32,
    pub weather_penalty: f32,
}

impl Default for SiteConstructionRate {
    fn default() -> Self {
        Self {
            labor_efficiency: 1.0,
            machinery_efficiency: 1.0,
            weather_penalty: 1.0,
        }
    }
}

/// Marks entities that contribute fields into [`crate::strategic::ChunkStrategicOverlay`] (P2-E).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ZoneEmitter {
    pub supply_strength: f32,
    pub fire_control_strength: f32,
    pub sensor_strength: f32,
    pub civil_authority_strength: f32,
}
