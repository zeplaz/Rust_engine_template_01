use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::sim::effects::SimEffectSource;

use super::objectives::ScenarioObjectiveV1;

/// One ignite cell for [`ScenarioStep::EmitSimEffect`] (RON: `chunk_x`, `chunk_y`, `cell`, `spark`).
#[derive(Debug, Clone, Serialize, Deserialize, Reflect, PartialEq)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioIgniteCell {
    pub chunk_x: i32,
    pub chunk_y: i32,
    pub cell: u32,
    pub spark: f32,
}

/// World tile for [`ScenarioStep::IgniteAt`] — same axes as map editor / [`crate::strategic::BuildSiteTile`].
#[derive(Debug, Clone, Serialize, Deserialize, Reflect, PartialEq)]
#[reflect(Serialize, Deserialize)]
pub struct ScenarioWorldTile {
    pub tile_x: u32,
    pub tile_z: u32,
}

fn default_ignite_spark() -> f32 {
    0.55
}

fn default_scenario_ignite_cause_id() -> String {
    "CAUSE-scenario-ignite".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Reflect)]
#[reflect(Serialize, Deserialize)]
pub enum ScenarioStep {
    NoOp,
    SimAdvance { ticks: u32 },
    Log { message: String },
    /// Spawn [`super::objectives::ScenarioObjectiveMarker`] entities (Wave 3).
    RegisterObjectives {
        clear_existing: bool,
        objectives: Vec<ScenarioObjectiveV1>,
    },
    /// **SCENARIO-TRIGGER-001 / G-PLAY-FIRE-001** — enqueue sim-effect ignite (Path A, not harness seed).
    EmitSimEffect {
        source: SimEffectSource,
        cause_id: String,
        #[serde(default)]
        parent_effect_id: Option<u64>,
        cells: Vec<ScenarioIgniteCell>,
    },
    /// **VSS-T2-002** — single world-tile ignite via SimEffect waist (product path).
    IgniteAt {
        tile: ScenarioWorldTile,
        #[serde(default = "default_ignite_spark")]
        spark: f32,
        #[serde(default = "default_scenario_ignite_cause_id")]
        cause_id: String,
    },
    /// **VSS-T2-002** — resolve `assets/scenarios/triggers/{effect_id}.trigger.ron` → SimEffect ignite.
    TriggerEffect {
        effect_id: String,
    },
    /// DF-1 — hold until `SimStepClock.steps >= tick` (do not pop until ready).
    WaitUntilTick {
        tick: u64,
    },
    /// Sim speed multiplier (1.0 = real time), same control as the player's fast-forward.
    SetSimSpeed {
        speed: f32,
    },
    /// Sim seconds in one day on the game clock (sun, sky, lamps, HUD clock). Kept between
    /// 60 s and 7 days; the time of day carries on from where it was.
    SetDayLength {
        secs: u64,
    },
    /// Move the game clock within its current day using seconds on a 24-hour face.
    SetTimeOfDay {
        secs: u64,
    },
    /// Block the script until a committed site with this catalog id is Operational (built through
    /// the real construction + logistics path), or `max_ticks` sim steps have passed since the
    /// step was reached (a stalled build then shows in the dump instead of hanging the run).
    /// Gate: `gate_wait_until_site_operational_system`.
    WaitUntilSiteOperational {
        catalog_id: String,
        #[serde(default)]
        max_ticks: Option<u64>,
    },
    /// Hold until the dam's reservoir stands at `fraction` of its crest height above the invert
    /// (filled by the river through the real water solver), or `max_ticks` sim steps have passed
    /// since the step was reached. Gate: `gate_wait_until_reservoir_full_system`.
    WaitUntilReservoirFull {
        fraction: f32,
        #[serde(default)]
        max_ticks: Option<u64>,
    },
    /// DF-1 — commit a construction site through the sole funnel (stub until DF-4 dam archetype).
    CommitSite {
        origin_x: i32,
        origin_z: i32,
        width: u32,
        depth: u32,
        #[serde(default)]
        catalog_id: Option<String>,
    },
    /// Dam gate / outlet / turbine setpoints → [`crate::construction::DamControlRequest`].
    SetDamControl {
        #[serde(default)]
        gate_open01: f32,
        #[serde(default)]
        outlet_open01: f32,
        #[serde(default)]
        turbine_flow_setpoint_m3s: f32,
    },
    /// Mark a named benchmark / narrative stage (scenario-specific observers interpret `name`).
    MarkStage {
        name: String,
    },
    /// DF-2 — install barrier crest on the general water field (post-commit / player build).
    InstallBarrier {
        world_z: i32,
        #[serde(default = "default_barrier_crest")]
        crest_m: f32,
        #[serde(default = "default_barrier_half_span")]
        half_span: u32,
        #[serde(default)]
        center_world_x: Option<i32>,
    },
    /// DF-2 / destroy cascade — clear crest and/or arm breach outflow (stage falls → intakes trip).
    ApplyBreach {
        #[serde(default = "default_true")]
        clear_crest: bool,
        #[serde(default = "default_breach_flow")]
        breach_flow_m3s: f32,
    },
    /// DF-1 / DF-7 — Fire Control strike: Create/AddTarget/Assign/Stage/Execute on a missile TEL
    /// (`fire_strike::run_scenario_fire_strike_system` → StrikePackageIntentQueue → launch adapter).
    StrikeOrder {
        target_x: i32,
        target_z: i32,
        #[serde(default = "default_warhead_tag")]
        warhead: String,
    },
    /// PLAN-ROADS-v1 RD-6 — draw a path with the corridor tool and finish it (same checks and
    /// commit as a player). `kind`: `dirt` | `gravel` | `paved` | `concrete` | `motorway` | `rail`.
    /// Run by `run_place_corridor_step_system` (own domain), logged in `CorridorPlacementLog`.
    PlaceCorridor {
        kind: String,
        points: Vec<ScenarioWorldTile>,
        /// Join each pair of points with the tool's route assist (the player's G): a path that
        /// holds the mode's grade and cut limits instead of straight lines.
        #[serde(default)]
        assist: bool,
        /// Faction slot that orders and pays (`0` = player).
        #[serde(default)]
        owner: u8,
    },
    /// PLAN-CORRIDOR-LINK-INTENT — continuous link between two tiles (assist + retry book).
    /// Prefer this over multi-`PlaceCorridor` bends for HQ↔site / yard↔yard proof.
    LinkCorridor {
        kind: String,
        from: ScenarioWorldTile,
        to: ScenarioWorldTile,
    },
    /// Drag the Clear area tool over a box (corner tiles, inclusive): the same order as a player's.
    /// Run by `run_clear_area_step_system`.
    ClearArea {
        from: ScenarioWorldTile,
        to: ScenarioWorldTile,
    },
    /// RD-7 — scripted freight between nearest sites (yards preferred when `require_rail`).
    /// Writes ordinary [`LogisticsOrderRequest`]s so the train/trucks move on the real order sim.
    StandingHaul {
        from: ScenarioWorldTile,
        to: ScenarioWorldTile,
        cargo: String,
        /// `Some(n)` = one-off run of n units; `None` = standing line (needs `demand_target`).
        #[serde(default)]
        quantity: Option<u32>,
        /// Wait until a rail leg joins the resolved sites (yard shuttle / intermodal proof).
        #[serde(default)]
        require_rail: bool,
        /// Optional sink demand for a standing line (`None` / 0 = skip PublishDemand).
        #[serde(default)]
        demand_target: Option<u32>,
    },
    /// Buy a construction machine for the player at the depot nearest to `at`, at its usual price.
    BuyMachine {
        at: ScenarioWorldTile,
        kind: crate::economy::logistics::orders::model::MachineKind,
    },
    /// Opens the card of the player's works yard or road depot near `at` and sets how it finds its
    /// work: automatic or manual, search radius, a road under construction given to it by hand.
    /// Run by `run_yard_search_step_system`.
    YardSearch {
        at: ScenarioWorldTile,
        #[serde(default)]
        auto: Option<bool>,
        #[serde(default)]
        km: Option<f32>,
        #[serde(default)]
        add_line: Option<ScenarioWorldTile>,
    },
    /// Gives the road nearest to `at` a lamp kind, as the road card does.
    /// Run by `run_paint_lamps_step_system`.
    PaintLamps {
        at: ScenarioWorldTile,
        kind: String,
    },
    /// DF-1 / D4 — coarse-step time skip for slow domains.
    SetTimeSkip {
        enabled: bool,
        #[serde(default = "default_dt_slow")]
        dt_slow_secs: u32,
    },
    /// DR-2 — force-unlock a research capability for a faction (scenario cheat / era start).
    /// Applied by `unlock_research::run_unlock_research_step_system` → research command queue.
    UnlockResearch {
        capability_id: String,
        /// Overlay faction slot (`0` = player).
        #[serde(default)]
        faction_slot: u8,
    },
    /// AD-1 — scripted threat wave into [`crate::combat::FlightLaunchQueue`].
    /// Applied by `launch_salvo::run_launch_salvo_step_system` (staggered by `interval_s`).
    LaunchSalvo {
        /// Attacker faction (DamFlood AD uses `1`).
        #[serde(default = "default_attacker_faction")]
        faction_slot: u8,
        origin: ScenarioWorldTile,
        target: ScenarioWorldTile,
        /// Catalog id from `assets/configs/combat/air_vehicles_v1.ron` (e.g. `cruise_subsonic`).
        class: String,
        #[serde(default = "default_salvo_count")]
        count: u32,
        /// Sim seconds between rounds (≥ 1).
        #[serde(default = "default_salvo_interval")]
        interval_s: u32,
        #[serde(default)]
        warhead: Option<String>,
    },
    /// PG-11 — interconnector: an HV line between the closest operational substations of two
    /// faction slots, through the power-line request funnel. Waits until both slots have one.
    /// Applied by `tie_grids::run_tie_grids_step_system`.
    TieGrids {
        slot_a: u8,
        slot_b: u8,
        /// When true (default for the town proof), the line stands built with no works bill
        /// (`PowerLineSource::Prebuilt`). When false, it is billed to `slot_a` like a player line.
        #[serde(default = "default_tie_stand_built")]
        stand_built: bool,
        /// When true, the new HV link is registered as a normally-open switch (islands stay
        /// separate until [`ScenarioStep::OperateSwitch`] closes it).
        #[serde(default)]
        normally_open: bool,
    },
    /// PG-13 — close or open the HV interconnect between two faction slots' substations.
    OperateSwitch {
        slot_a: u8,
        slot_b: u8,
        /// true = close (conduct), false = open.
        close: bool,
    },
    /// Wire a faction's untied plants (e.g. a dam's hydro powerhouse built mid-run) into its grid:
    /// one hookup-planner pass for `owner_slot`, through the yard + line funnels. Waits (bounded)
    /// for an operational untied plant. Applied by `hookup_grid::run_hookup_grid_step_system`.
    HookupGrid {
        owner_slot: u8,
        #[serde(default = "default_tie_stand_built")]
        stand_built: bool,
    },
    /// PG-16 — stamp thermal [`crate::entities::production::power::components::Fuel`] cover on
    /// plants of `owner_slot` (haul-cut proof). `plant_type`: `Coal` / `Gas` / …; omit = all thermal.
    /// `cover` 1.0 = full tank, 0.0 = dry (dispatch skips / MW gates).
    SetPlantFuel {
        owner_slot: u8,
        #[serde(default)]
        plant_type: Option<String>,
        cover: f32,
    },
    /// Demand peak: multiply one faction's load demand by `factor` (restore with 1/factor).
    /// Gate: `run_scale_load_demand_step_system`.
    ScaleLoadDemand {
        owner_slot: u8,
        factor: f32,
    },
    /// Damage one Studio equipment instance on the site placed from `catalog_id`
    /// (request queue; applied by the equipment-state writer). Handler: `equipment_step`.
    DamageEquipment {
        catalog_id: String,
        instance_id: String,
        amount: u16,
    },
    /// Repair one Studio equipment instance on the site placed from `catalog_id`.
    RepairEquipment {
        catalog_id: String,
        instance_id: String,
        amount: u16,
    },
    /// Order the repair of the damaged building or dam placed from `catalog_id`. Handler: `repair_site`.
    RepairSite {
        catalog_id: String,
    },
}

fn default_tie_stand_built() -> bool {
    true
}

fn default_attacker_faction() -> u8 {
    1
}
fn default_salvo_count() -> u32 {
    1
}
fn default_salvo_interval() -> u32 {
    2
}

fn default_warhead_tag() -> String {
    "medium".into()
}

fn default_dt_slow() -> u32 {
    600
}

fn default_barrier_crest() -> f32 {
    40.0
}

fn default_barrier_half_span() -> u32 {
    6
}

fn default_true() -> bool {
    true
}

fn default_breach_flow() -> f32 {
    400.0
}

impl ScenarioStep {
    /// True when the step enqueues fire through the SimEffect spine (not harness seed).
    #[must_use]
    pub fn routes_fire_via_sim_effect(&self) -> bool {
        matches!(
            self,
            Self::EmitSimEffect { .. } | Self::IgniteAt { .. } | Self::TriggerEffect { .. }
        )
    }
}
