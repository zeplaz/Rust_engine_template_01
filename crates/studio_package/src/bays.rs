//! Pure-data package DTOs: bays, cells, equipment/wall/yard/outlet/connector records and prop kinds.

use serde::{Deserialize, Serialize};

/// One built bay in an `artist_bays_v1` package (local bay coordinates).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Bay {
    pub x: u32,
    pub y: u32,
    pub floors: u32,
    pub column: u32,
    pub entrance_face: Option<u32>,
    pub door_hint: Option<String>,
    pub bay_in_tile: [u32; 2],
    /// Studio equipment module id on this bay's roof (`study_plan.PROP_MODULES`), e.g.
    /// `prop_vent`, `stack_chimney_1u`, `prop_tank`, `prop_transformer`, `prop_ac`.
    #[serde(default)]
    pub prop_hint: Option<String>,
}

/// Roof equipment silhouette named by a bay's `prop_hint`. Module ids come from the Studio
/// exporter; feature labels are accepted as aliases. Unknown hints draw a generic box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    Smokestack,
    Vent,
    Tank,
    Transformer,
    Ac,
    Generic,
}

impl PropKind {
    #[must_use]
    pub fn from_hint(hint: &str) -> Self {
        match hint {
            "stack_chimney_1u" | "prop_chimney" | "Smokestack" => Self::Smokestack,
            "prop_vent" | "Vent" => Self::Vent,
            "prop_tank" | "Tank" => Self::Tank,
            "prop_transformer" | "Transformer" => Self::Transformer,
            "prop_ac" | "AC" => Self::Ac,
            _ => Self::Generic,
        }
    }
}

/// A prop hint resolved through the registry: the canonical stylepack-visible module and its tint.
#[derive(Clone, Debug, PartialEq)]
pub struct PropModule {
    pub module_id: String,
    pub rgb: Option<[f32; 3]>,
}

/// Base colour for a module `material_profile` family (`steel_panel_01` -> steel).
#[must_use]
pub fn material_rgb(profile: &str) -> Option<[f32; 3]> {
    let family = profile.split('_').next()?;
    Some(match family {
        "steel" | "galvanized" => [0.6, 0.62, 0.64],
        "brick" => [0.52, 0.3, 0.24],
        "concrete" => [0.6, 0.6, 0.57],
        "wood" => [0.45, 0.33, 0.22],
        _ => return None,
    })
}

/// Studio courtyard surface for one open in-grid bay. `ground` cells are not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YardFill {
    Grass,
    Paved,
    Trees,
    Pool,
}

/// One authored courtyard bay (local bay coordinates, like [`Bay`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YardCell {
    pub x: u32,
    pub y: u32,
    pub fill: YardFill,
    /// Seeded planting on `trees` cells, never next to a door.
    pub tree: bool,
}

/// One `equipment` row as exported by the Studio (PK-0): bay of the rotated footprint's corner.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EquipmentRow {
    pub piece_id: String,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
    /// PK-9 finish override for the piece body; `None` = kit finish.
    #[serde(default)]
    pub material: Option<String>,
    /// Studio instance ID (PK-7); `None` for packages exported before IDs. Presentation only.
    #[serde(default)]
    pub instance_id: Option<String>,
}

/// One FB-3 outlet row exported by the Studio package.
#[derive(Clone, Debug, PartialEq)]
pub struct OutletAnchor {
    pub id: String,
    pub kind: String,
    pub local_m: [f32; 3],
    pub particles_per_s: f32,
}

/// One `connectors` row as exported by the Studio (PK-3): a polyline of bay points snapped to
/// equipment ports, with the run's tier height.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ConnectorRow {
    pub kind: String,
    /// Tier height per run (0 = grade, each step = one 4 m pipe tier).
    #[serde(default)]
    pub tier: u8,
    pub points: Vec<[f32; 2]>,
    /// Ordered first and last endpoints. Older visual runs omit their pins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<[ConnectorPin; 2]>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConnectorPin {
    pub instance_id: String,
    pub piece_id: String,
    pub port_id: String,
}

impl ConnectorRow {
    #[must_use]
    pub fn valid_geometry(&self, width: u32, depth: u32) -> bool {
        ConnectorKind::from_str(&self.kind).is_some()
            && self.tier < 8
            && (2..=64).contains(&self.points.len())
            && self.points.iter().all(|[x, y]| {
                (0.0..=width as f32).contains(x) && (0.0..=depth as f32).contains(y)
            })
    }
}

/// Connector kind drawn between equipment ports (PK-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectorKind {
    PipeRun,
    PipeRack,
    Conveyor,
    RailSpur,
    Cable,
}

impl ConnectorKind {
    #[must_use]
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "pipe_run" | "PipeRun" => Some(Self::PipeRun),
            "pipe_rack" | "PipeRack" => Some(Self::PipeRack),
            "conveyor" | "Conveyor" => Some(Self::Conveyor),
            "rail_spur" | "RailSpur" => Some(Self::RailSpur),
            "cable" | "Cable" => Some(Self::Cable),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Debug, PartialEq, Eq)]
pub enum WallStyle {
    #[default]
    Inherited,
    Blank,
    Single,
    Paired,
    Divided,
    Ribbon,
    Gabled,
    Infill,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WallSection {
    pub x: u32,
    pub y: u32,
    pub storey: u32,
    pub face: u32,
    #[serde(default)]
    pub style: WallStyle,
    pub material: Option<String>,
    pub sign_ref: Option<String>,
}

