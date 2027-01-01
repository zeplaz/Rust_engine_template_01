//! Unified build tool authority (parallel construction stage — not Stage 5).

use bevy::prelude::*;

pub use crate::infrastructure::RoadTier;

use crate::infrastructure::VoltageClass;
use crate::strategic::SiteArchetype;

use super::build_strip::ToolContext;
use super::building_catalog::BuildingIntentPreview;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneTool {
    ResidentialLow,
    ResidentialMedium,
    ResidentialHigh,
    Apartments,
    MixedUse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingArchetypeId {
    Housing,
    Office,
    Retail,
    Factory,
    Depot,
    PowerPlant,
    WaterPlant,
    /// Valley-spanning embankment (DF-4) — default stub span; drag-span placement follows.
    Dam,
}

impl BuildingArchetypeId {
    #[must_use]
    pub const fn site_archetype(self) -> SiteArchetype {
        match self {
            Self::Housing => SiteArchetype::CivilHousing,
            Self::Office | Self::Retail => SiteArchetype::Factory,
            Self::Factory | Self::Depot => SiteArchetype::Factory,
            Self::PowerPlant => SiteArchetype::PowerPlant,
            Self::WaterPlant => SiteArchetype::WaterPlant,
            Self::Dam => SiteArchetype::Dam,
        }
    }

    #[must_use]
    pub const fn footprint(self) -> crate::strategic::FootprintTiles {
        use crate::strategic::FootprintTiles;
        match self {
            Self::Housing => FootprintTiles { width: 2, depth: 2 },
            Self::Factory | Self::Depot | Self::PowerPlant | Self::WaterPlant => {
                FootprintTiles { width: 2, depth: 2 }
            }
            Self::Office | Self::Retail => FootprintTiles { width: 1, depth: 1 },
            // Default crest span across channel (tiles); player drag widens later.
            Self::Dam => FootprintTiles { width: 12, depth: 2 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RailType {
    #[default]
    Standard,
}

/// Military Defense catalog place kinds (**COD-MIL-DEFENSE-PLACE-001** + deployables).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefenseKind {
    /// Strip fortification → [`SiteArchetype::DefensiveWall`] (**COD-WALL-ARCHETYPE-001**).
    DefensiveWall,
    TrenchLine,
    Bunker,
    /// Heavy manufactured prefab → [`SiteArchetype::DragonTeeth`] (**COD-DEPLOYABLE-PLACE-001**).
    DragonTeeth,
    /// Light manufactured prefab → [`SiteArchetype::Minefield`] (**COD-DEPLOYABLE-PLACE-001**).
    Minefield,
}

impl DefenseKind {
    #[must_use]
    pub const fn site_archetype(self) -> SiteArchetype {
        match self {
            Self::DefensiveWall => SiteArchetype::DefensiveWall,
            Self::TrenchLine => SiteArchetype::TrenchLine,
            Self::Bunker => SiteArchetype::BunkerComplex,
            Self::DragonTeeth => SiteArchetype::DragonTeeth,
            Self::Minefield => SiteArchetype::Minefield,
        }
    }

    #[must_use]
    pub const fn footprint(self) -> crate::strategic::FootprintTiles {
        use crate::strategic::FootprintTiles;
        match self {
            Self::DefensiveWall => FootprintTiles { width: 4, depth: 1 },
            Self::TrenchLine => FootprintTiles { width: 6, depth: 1 },
            Self::Bunker => FootprintTiles { width: 2, depth: 2 },
            // Designer charter: strip 3×1 / field 3×3.
            Self::DragonTeeth => FootprintTiles { width: 3, depth: 1 },
            Self::Minefield => FootprintTiles { width: 3, depth: 3 },
        }
    }

    /// Player-facing row label (matches locked HUD copy / operational name).
    #[must_use]
    pub const fn player_label(self) -> &'static str {
        match self {
            Self::DefensiveWall => "Defensive wall",
            Self::TrenchLine => "Trench line",
            Self::Bunker => "Bunker",
            Self::DragonTeeth => "Dragon's teeth",
            Self::Minefield => "Minefield",
        }
    }

    /// Manufactured-prefab deployables (staging-gated); walls/trench/bunker are not.
    #[must_use]
    pub const fn is_manufactured_deployable(self) -> bool {
        matches!(self, Self::DragonTeeth | Self::Minefield)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BuildTool {
    #[default]
    None,
    Zone(ZoneTool),
    Building(BuildingArchetypeId),
    /// Walls / trenches / bunkers — shares building two-click FSM.
    Defense(DefenseKind),
    /// Road placement at a built tier (PLAN-ROADS-v1 RD-6).
    Road(RoadTier),
    Rail(RailType),
    PowerLine(VoltageClass),
    /// Bulldozed fuel strip (W2 firebreak) — path paint like road, execute clears fuel only.
    Firebreak,
    /// Truck lot: drag a box, laid as a yard extension or a standalone lot (TY-2).
    Lot,
    /// Put street lamps up, take them down, move them (`gui::hud::lamp_tool`).
    Lamps,
    /// Drag a box: crews fell what grows there and trucks take the wood to a depot.
    ClearLand,
    /// Drag a box: a bulldozer or front loader works the ground.
    LandWork(super::land_work::LandTool),
    /// Send fire engines to a place (Emergency panel).
    FireCall,
    Demolish,
}

impl BuildTool {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Zone(_) => "zone",
            Self::Building(_) => "building",
            Self::Defense(_) => "defense",
            Self::Road(_) => "road",
            Self::Rail(_) => "rail",
            Self::PowerLine(_) => "power_line",
            Self::Firebreak => "firebreak",
            Self::Lot => "lot",
            Self::Lamps => "lamps",
            Self::ClearLand => "clear_land",
            Self::LandWork(_) => "land_work",
            Self::FireCall => "fire_call",
            Self::Demolish => "demolish",
        }
    }

    /// Preview→Adjust→Place (buildings + defense).
    #[must_use]
    pub const fn uses_two_click_place(self) -> bool {
        matches!(self, Self::Building(_) | Self::Defense(_))
    }

    #[must_use]
    pub fn to_tool_context(self) -> ToolContext {
        match self {
            Self::None | Self::FireCall => ToolContext::None,
            Self::Zone(_) => ToolContext::Civil,
            Self::Building(id) => match id {
                BuildingArchetypeId::Housing => ToolContext::Civil,
                BuildingArchetypeId::Office
                | BuildingArchetypeId::Retail
                | BuildingArchetypeId::Depot => ToolContext::ShopsLogistics,
                BuildingArchetypeId::Factory => ToolContext::Industry,
                BuildingArchetypeId::PowerPlant
                | BuildingArchetypeId::WaterPlant
                | BuildingArchetypeId::Dam => ToolContext::Utilities,
            },
            Self::Defense(_) | Self::Demolish => ToolContext::Military,
            Self::Road(_) | Self::Lot | Self::Lamps => ToolContext::Roads,
            Self::Rail(_) => ToolContext::Rail,
            Self::PowerLine(_) => ToolContext::Utilities,
            Self::Firebreak | Self::ClearLand | Self::LandWork(_) => ToolContext::Ecology,
        }
    }

    #[must_use]
    pub fn from_tool_context(ctx: ToolContext) -> Self {
        match ctx {
            ToolContext::None => Self::None,
            ToolContext::Roads => Self::Road(RoadTier::Gravel),
            ToolContext::Rail => Self::Rail(RailType::Standard),
            ToolContext::Utilities => Self::PowerLine(VoltageClass::Medium),
            // Military opens Defense picker — do not auto-arm Demolish.
            ToolContext::Military => Self::None,
            ToolContext::Industry => Self::Building(BuildingArchetypeId::Factory),
            ToolContext::ShopsLogistics => Self::Building(BuildingArchetypeId::Retail),
            ToolContext::Ecology => Self::Firebreak,
            ToolContext::Civil => Self::Zone(ZoneTool::ResidentialLow),
        }
    }
}

/// Single source of truth for the active construction tool (UI + input read this).
#[derive(Resource, Debug, Clone, Default)]
pub struct ActiveBuildTool {
    pub tool: BuildTool,
    pub residential_menu_open: bool,
    pub commercial_menu_open: bool,
    pub industrial_menu_open: bool,
    pub utilities_menu_open: bool,
    pub mock_shapes_menu_open: bool,
    /// Catalog-backed intent panel (Duplex, Quadplex, …) — no land/housing value.
    pub building_intent: Option<BuildingIntentPreview>,
}

impl ActiveBuildTool {
    pub fn close_submenus(&mut self) {
        self.residential_menu_open = false;
        self.commercial_menu_open = false;
        self.industrial_menu_open = false;
        self.utilities_menu_open = false;
        self.mock_shapes_menu_open = false;
    }

    pub fn clear_building_intent(&mut self) {
        self.building_intent = None;
    }

    pub fn apply_to_strip(&self, strip: &mut super::BuildStripState) {
        strip.active = self.tool.to_tool_context();
    }
}

pub fn apply_build_rail_tool_selection(
    tool: &mut ActiveBuildTool,
    ctx: ToolContext,
    deselect: bool,
) {
    if deselect || ctx == ToolContext::None {
        tool.tool = BuildTool::None;
        tool.close_submenus();
        tool.clear_building_intent();
        return;
    }
    tool.close_submenus();
    tool.clear_building_intent();
    tool.tool = BuildTool::from_tool_context(ctx);
    match ctx {
        ToolContext::Roads | ToolContext::Rail | ToolContext::Military | ToolContext::Utilities => {
        }
        ToolContext::Civil
        | ToolContext::Industry
        | ToolContext::ShopsLogistics
        | ToolContext::Ecology
        | ToolContext::None => {}
    }
}

pub fn sync_active_build_tool_from_strip(
    strip: Res<super::BuildStripState>,
    mut tool: ResMut<ActiveBuildTool>,
) {
    if !strip.is_changed() {
        return;
    }
    // Keep a picked tool of the same rail slot (e.g. Paved road under Roads): only a slot change
    // re-arms that slot's default tool.
    if tool.tool.to_tool_context() != strip.active {
        tool.tool = BuildTool::from_tool_context(strip.active);
    }
    if strip.active != ToolContext::Civil {
        tool.residential_menu_open = false;
    }
}

pub fn apply_active_build_tool_to_strip(
    tool: Res<ActiveBuildTool>,
    mut strip: ResMut<super::BuildStripState>,
) {
    if !tool.is_changed() {
        return;
    }
    match tool.tool {
        // Picker-only Military: strip stays Military while tool is None until rail deselect/Esc.
        BuildTool::None if strip.active == ToolContext::Military => {}
        // Industry also offers a generic depot: picking it there keeps the Industry slot.
        BuildTool::Building(BuildingArchetypeId::Depot) if strip.active == ToolContext::Industry => {}
        other => {
            let ctx = other.to_tool_context();
            if strip.active != ctx {
                strip.active = ctx;
            }
        }
    }
}

/// Shift+LMB is only meaningful for zone paint and road path finalize — not building queue overlap.
#[must_use]
pub fn shift_lmb_applies_to_active_tool(tool: BuildTool) -> bool {
    matches!(
        tool,
        BuildTool::Zone(_) | BuildTool::Road(_) | BuildTool::Rail(_) | BuildTool::PowerLine(_)
    )
}

/// **PARAM-002** — buildings use Enter commit + scale drag; Shift+LMB queue removed.
#[must_use]
pub fn shift_lmb_queues_building_blueprint(_tool: BuildTool) -> bool {
    false
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn building_archetype_maps_to_distinct_sites() {
        assert_eq!(
            BuildingArchetypeId::WaterPlant.site_archetype(),
            SiteArchetype::WaterPlant
        );
        assert_eq!(
            BuildingArchetypeId::Office.site_archetype(),
            SiteArchetype::Factory
        );
    }



    #[test]
    fn military_rail_does_not_default_to_demolish() {
        assert_eq!(
            BuildTool::from_tool_context(ToolContext::Military),
            BuildTool::None
        );
        assert!(!BuildTool::from_tool_context(ToolContext::Military).uses_two_click_place());
        let wall = DefenseKind::DefensiveWall;
        assert_eq!(wall.site_archetype(), SiteArchetype::DefensiveWall);
        assert_eq!(wall.player_label(), "Defensive wall");
        assert!(BuildTool::Defense(wall).uses_two_click_place());
        assert_eq!(
            BuildTool::Defense(DefenseKind::TrenchLine).to_tool_context(),
            ToolContext::Military
        );
        assert_eq!(BuildTool::Demolish.to_tool_context(), ToolContext::Military);
    }

    #[test]
    fn shop_and_depot_tools_belong_to_the_shops_and_logistics_slot() {
        for id in [BuildingArchetypeId::Office, BuildingArchetypeId::Retail, BuildingArchetypeId::Depot] {
            assert_eq!(BuildTool::Building(id).to_tool_context(), ToolContext::ShopsLogistics);
        }
        assert_eq!(
            BuildTool::from_tool_context(ToolContext::ShopsLogistics).to_tool_context(),
            ToolContext::ShopsLogistics
        );
        assert_eq!(BuildTool::Firebreak.to_tool_context(), ToolContext::Ecology);
    }

    #[test]
    fn generic_depot_picked_under_industry_keeps_the_industry_slot() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(crate::construction::BuildStripState { active: ToolContext::Industry });
        world.insert_resource(ActiveBuildTool {
            tool: BuildTool::Building(BuildingArchetypeId::Depot),
            ..Default::default()
        });
        world.run_system_once(apply_active_build_tool_to_strip).expect("apply");
        assert_eq!(world.resource::<crate::construction::BuildStripState>().active, ToolContext::Industry);
    }

    #[test]
    fn shift_lmb_conflict_matrix() {
        assert!(shift_lmb_applies_to_active_tool(BuildTool::Zone(
            ZoneTool::ResidentialLow
        )));
        assert!(shift_lmb_applies_to_active_tool(BuildTool::Road(
            RoadTier::Gravel
        )));
        assert!(!shift_lmb_queues_building_blueprint(BuildTool::Building(
            BuildingArchetypeId::Factory
        )));
        assert!(!shift_lmb_queues_building_blueprint(BuildTool::Zone(
            ZoneTool::ResidentialLow
        )));
        // Enter→commit is measured in build_interaction (MinimalPlugins self-check), not here.
    }
}
