//! Serde types for `vehicle_grammar_v1` RON (PLAN-3D-UNITS-v1 U-1).

use std::collections::HashMap;

use serde::Deserialize;

/// Vehicle local frame: +X forward, +Y up, +Z right. Origin on the ground-contact plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    Truck,
    Bus,
    Armor,
    Ifv,
    Spg,
    Aa,
    Recon,
    TrainEngine,
    TrainWagon,
    Dozer,
    Excavator,
    Loader,
    Grader,
    Roller,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleMeshState {
    Empty,
    Full,
    Night,
    /// Night rule plus whatever the full rule adds. Derived, so the RON has no key for it.
    #[serde(skip_deserializing)]
    NightFull,
    Damaged,
    Burning,
    Wreck,
}

impl VehicleMeshState {
    pub const ALL: [Self; 7] = [
        Self::Empty,
        Self::Full,
        Self::Night,
        Self::NightFull,
        Self::Damaged,
        Self::Burning,
        Self::Wreck,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Full => "full",
            Self::Night => "night",
            Self::NightFull => "night_full",
            Self::Damaged => "damaged",
            Self::Burning => "burning",
            Self::Wreck => "wreck",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSlot {
    Body,
    Trim,
    Glass,
    Faction,
    Cargo,
    Charred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocketName {
    Muzzle,
    CargoBed,
    Headlights,
    Taillights,
    FirePlume,
    SmokeExhaust,
    WreckPivot,
    Antenna,
    Hatch,
    /// Where dust starts on a working machine; moves with the last implement.
    WorkTip,
}

impl SocketName {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Muzzle => "muzzle",
            Self::CargoBed => "cargo_bed",
            Self::Headlights => "headlights",
            Self::Taillights => "taillights",
            Self::FirePlume => "fire_plume",
            Self::SmokeExhaust => "smoke_exhaust",
            Self::WreckPivot => "wreck_pivot",
            Self::Antenna => "antenna",
            Self::Hatch => "hatch",
            Self::WorkTip => "work_tip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartId {
    Chassis,
    Cab,
    BedOrHull,
    Turret,
    Barrel,
    Wheels,
    Tracks,
    Cargo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatePalette {
    Default,
    Charred,
    Scorch,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Proportions {
    pub length_m: f32,
    pub width_m: f32,
    pub height_m: f32,
    #[serde(default)]
    pub length_class: String,
    #[serde(default)]
    pub width_class: String,
    #[serde(default)]
    pub height_class: String,
}

/// One cut on a box edge. `edge` names the two faces, for example `x+y+`.
/// `setback_m` is the cut depth along the first face, then the second.
#[derive(Debug, Clone, Deserialize)]
pub struct Chamfer {
    pub edge: String,
    pub setback_m: [f32; 2],
}

#[derive(Debug, Clone, Deserialize)]
pub struct BoxPart {
    pub size_m: [f32; 3],
    pub center_m: [f32; 3],
    #[serde(default = "default_body_slot")]
    pub color_slot: ColorSlot,
    #[serde(default)]
    pub chamfers: Vec<Chamfer>,
}

fn default_body_slot() -> ColorSlot {
    ColorSlot::Body
}

#[derive(Debug, Clone, Deserialize)]
pub struct TurretPart {
    pub size_m: [f32; 3],
    pub center_m: [f32; 3],
    pub pivot_m: [f32; 3],
    #[serde(default = "default_body_slot")]
    pub color_slot: ColorSlot,
    #[serde(default)]
    pub chamfers: Vec<Chamfer>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BarrelPart {
    pub size_m: [f32; 3],
    pub center_m: [f32; 3],
    pub elevation_pivot_m: [f32; 3],
    #[serde(default = "default_body_slot")]
    pub color_slot: ColorSlot,
}

/// Parent name that hangs an implement on the turret part (an excavator's upper body).
pub const HOUSE_PARENT: &str = "house";

/// A working part (boom, stick, blade) that turns about the Z axis through its pivot. Positive
/// angles raise the end forward of the pivot. All coordinates are with every implement at angle 0.
#[derive(Debug, Clone, Deserialize)]
pub struct ImplementSpec {
    pub name: String,
    /// Another implement listed earlier, [`HOUSE_PARENT`], or none for the hull.
    #[serde(default)]
    pub parent: Option<String>,
    pub pivot_m: [f32; 3],
    #[serde(default)]
    pub rest_deg: f32,
    /// (lowest, highest) angle.
    pub range_deg: [f32; 2],
    pub parts: Vec<BoxPart>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WheelsSpec {
    pub count: u32,
    pub diameter_m: f32,
    pub axle_spacing_m: f32,
    /// For three axles, middle axle position as a fraction of rear-to-front span.
    #[serde(default)]
    pub middle_fraction: Option<f32>,
    pub track_width_m: f32,
    #[serde(default = "default_body_slot")]
    pub color_slot: ColorSlot,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TracksSpec {
    pub run_length_m: f32,
    pub road_wheels: u32,
    pub height_m: f32,
    pub track_width_m: f32,
    #[serde(default = "default_body_slot")]
    pub color_slot: ColorSlot,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SocketSpec {
    pub name: SocketName,
    pub translation_m: [f32; 3],
    #[serde(default)]
    pub rotation_deg: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Livery {
    pub body: [f32; 4],
    pub trim: [f32; 4],
    pub glass: [f32; 4],
    #[serde(default)]
    pub faction_tint_mask: f32,
    #[serde(default)]
    pub camo_pattern_id: String,
    #[serde(default)]
    pub cargo: [f32; 4],
    #[serde(default)]
    pub charred: [f32; 4],
}

#[derive(Debug, Clone, Deserialize)]
pub struct StateRule {
    pub parts: Vec<PartId>,
    #[serde(default)]
    pub enable_sockets: Vec<SocketName>,
    #[serde(default)]
    pub lit_sockets: Vec<SocketName>,
    #[serde(default)]
    pub attach_sockets: Vec<SocketName>,
    #[serde(default)]
    pub drop_parts: Vec<PartId>,
    #[serde(default)]
    pub bend_factor: f32,
    #[serde(default)]
    pub collapse_socket: Option<SocketName>,
    #[serde(default)]
    pub palette: Option<StatePalette>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StateRules {
    pub empty: StateRule,
    pub full: StateRule,
    pub night: StateRule,
    pub damaged: StateRule,
    pub burning: StateRule,
    pub wreck: StateRule,
}

impl StateRules {
    #[must_use]
    pub fn for_state(&self, state: VehicleMeshState) -> &StateRule {
        match state {
            VehicleMeshState::Empty => &self.empty,
            VehicleMeshState::Full => &self.full,
            VehicleMeshState::Night | VehicleMeshState::NightFull => &self.night,
            VehicleMeshState::Damaged => &self.damaged,
            VehicleMeshState::Burning => &self.burning,
            VehicleMeshState::Wreck => &self.wreck,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct VehicleGrammar {
    pub schema_version: u32,
    pub family_id: String,
    pub kind: VehicleKind,
    pub seed: u64,
    pub proportions: Proportions,
    pub chassis: BoxPart,
    #[serde(default)]
    pub cab: Option<BoxPart>,
    #[serde(default)]
    pub bed_or_hull: Option<BoxPart>,
    #[serde(default)]
    pub turret: Option<TurretPart>,
    #[serde(default)]
    pub barrel: Option<BarrelPart>,
    #[serde(default)]
    pub wheels: Option<WheelsSpec>,
    #[serde(default)]
    pub tracks: Option<TracksSpec>,
    /// Parents come before their children.
    #[serde(default)]
    pub implements: Vec<ImplementSpec>,
    pub ground_contact_y: f32,
    pub voxel_resolution_m: f32,
    pub sockets: Vec<SocketSpec>,
    pub livery: Livery,
    pub state_rules: StateRules,
}

impl VehicleGrammar {
    #[must_use]
    pub fn socket(&self, name: SocketName) -> Option<&SocketSpec> {
        self.sockets.iter().find(|s| s.name == name)
    }
}

#[derive(Debug, Default, Clone)]
pub struct VehicleGrammarRegistry {
    pub by_family: HashMap<String, VehicleGrammar>,
    pub load_errors: Vec<String>,
}

impl VehicleGrammarRegistry {
    #[must_use]
    pub fn get(&self, family_id: &str) -> Option<&VehicleGrammar> {
        self.by_family.get(family_id)
    }

    #[must_use]
    pub fn family_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = self.by_family.keys().map(String::as_str).collect();
        ids.sort_unstable();
        ids
    }
}
