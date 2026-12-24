//! Authoring types for Strike Packages (PLAN-FIRE-MISSION-CONTROL-v1).

use bevy::math::Vec2;
use bevy::prelude::Entity;
use serde::{Deserialize, Serialize};

use crate::combat::formation::FormationId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FireDomain {
    #[default]
    Artillery,
    Missile,
    Drone,
    Air,
}

impl FireDomain {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Artillery => "ARTILLERY",
            Self::Missile => "MISSILE",
            Self::Drone => "DRONE",
            Self::Air => "AIR",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PackageStatus {
    #[default]
    Draft,
    Pending,
    Queued,
    Active,
    Paused,
    Completed,
    Aborted,
}

impl PackageStatus {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Draft => "DRAFT",
            Self::Pending => "PENDING",
            Self::Queued => "QUEUED",
            Self::Active => "ACTIVE",
            Self::Paused => "PAUSED",
            Self::Completed => "COMPLETED",
            Self::Aborted => "ABORTED",
        }
    }

    /// Hex colour for UI badges (designer lock).
    #[must_use]
    pub const fn colour_hex(self) -> &'static str {
        match self {
            Self::Draft => "#64748B",
            Self::Pending => "#F59E0B",
            Self::Queued => "#3B82F6",
            Self::Active => "#22C55E",
            Self::Paused => "#F97316",
            Self::Completed => "#94A3B8",
            Self::Aborted => "#EF4444",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DistributionMode {
    #[default]
    Focus,
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExecutionMode {
    #[default]
    Sequential,
    Simultaneous,
    Continuous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TargetMode {
    #[default]
    Coordinate,
    EntityTrack,
    Zone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RowStatus {
    #[default]
    Waiting,
    Engaging,
    Done,
    OutOfRange,
}

impl RowStatus {
    #[must_use]
    pub const fn is_locked(self) -> bool {
        matches!(self, Self::Engaging)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PlatformMobility {
    #[default]
    Fixed,
    MobileEmplaced,
    MobileShootAndScoot,
}

/// Domain-specific payload on a target row (typed union).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DomainParams {
    Artillery {
        shell: String,
        radius_m: f32,
        mrsi: bool,
        shoot_and_scoot: bool,
    },
    Missile {
        munition: String,
        warhead_id: String,
        trajectory: String,
        tot_offset_sec: f32,
    },
    Drone {
        orbit_sec: f32,
        altitude: String,
        filter: String,
        one_way: bool,
    },
    Air {
        role: String,
        tot_clock_sec: f32,
        flight_size: u32,
    },
}

impl Default for DomainParams {
    fn default() -> Self {
        Self::Missile {
            munition: "GenericCruise".into(),
            warhead_id: "medium".into(),
            trajectory: "HIGH_ARC".into(),
            tot_offset_sec: 0.0,
        }
    }
}

impl DomainParams {
    #[must_use]
    pub fn for_domain(domain: FireDomain) -> Self {
        match domain {
            FireDomain::Artillery => Self::Artillery {
                shell: "HE".into(),
                radius_m: 30.0,
                mrsi: false,
                shoot_and_scoot: false,
            },
            FireDomain::Missile => Self::default(),
            FireDomain::Drone => Self::Drone {
                orbit_sec: 600.0,
                altitude: "LOW".into(),
                filter: "ANY".into(),
                one_way: false,
            },
            FireDomain::Air => Self::Air {
                role: "STRIKE".into(),
                tot_clock_sec: 0.0,
                flight_size: 4,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TargetEntry {
    pub target_id: String,
    pub priority_index: u32,
    pub target_mode: TargetMode,
    pub position: [f32; 2],
    pub tracked_entity: Option<u64>,
    pub area_radius: f32,
    pub volley_size: u32,
    pub salvos_fired: u32,
    pub continuous: bool,
    pub row_status: RowStatus,
    pub domain_params: DomainParams,
    /// Equipment unit the player snapped this aim to (damage stays geometric; this only
    /// records intent and the label shown in the panel).
    #[serde(default)]
    pub target_instance: Option<AimedUnit>,
    /// `None` is bare ground, which also covers rows from older saves.
    #[serde(default)]
    pub aimed_at: Option<AimedAt>,
}

/// What a point row was aimed at when planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AimedAt {
    /// Not looked at yet.
    Pending,
    Unit(FormationId),
    /// `ConstructionSite::site_id`.
    Site(u64),
    /// It is gone, so the row is finished.
    Gone,
}

/// One visible equipment unit on a placed site picked as aim point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AimedUnit {
    /// `Entity::to_bits()` of the site entity.
    pub site_bits: u64,
    pub instance_id: String,
    /// Piece type name only (no further internals).
    pub piece_label: String,
}

impl TargetEntry {
    #[must_use]
    pub fn new_coordinate(id: impl Into<String>, index: u32, pos: Vec2, domain: FireDomain) -> Self {
        Self {
            target_id: id.into(),
            priority_index: index,
            target_mode: if matches!(domain, FireDomain::Drone) {
                TargetMode::Zone
            } else {
                TargetMode::Coordinate
            },
            position: [pos.x, pos.y],
            tracked_entity: None,
            area_radius: if matches!(domain, FireDomain::Drone) {
                150.0
            } else {
                0.0
            },
            volley_size: 1,
            salvos_fired: 0,
            continuous: false,
            row_status: RowStatus::Waiting,
            domain_params: DomainParams::for_domain(domain),
            target_instance: None,
            aimed_at: Some(AimedAt::Pending),
        }
    }

    #[must_use]
    pub fn pos_vec2(&self) -> Vec2 {
        Vec2::new(self.position[0], self.position[1])
    }
}

/// A strike waiting for dry firing ground, in sim microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DryWait {
    pub since_us: u64,
    pub retry_at_us: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrikePackage {
    pub package_id: String,
    pub name: String,
    pub domain_type: FireDomain,
    pub status: PackageStatus,
    pub queue_priority: i32,
    pub distribution_mode: DistributionMode,
    pub execution_mode: ExecutionMode,
    pub assigned_assets: Vec<u64>,
    pub targets: Vec<TargetEntry>,
    pub salvo_cursor: u32,
    /// Bad weather is holding launches (drone/air/missile). Cleared when calm.
    #[serde(default)]
    pub weather_hold: bool,
    /// Player forced launches despite weather_hold (consequences apply).
    #[serde(default)]
    pub weather_override: bool,
    /// Last evaluated severity 0..1 (not sole truth; weather system writes).
    #[serde(default)]
    pub weather_severity: f32,
    /// Set while no dry firing position is in reach; a load starts the wait again.
    #[serde(skip)]
    pub dry_wait: Option<DryWait>,
}

impl StrikePackage {
    #[must_use]
    pub fn new_draft(id: impl Into<String>, name: impl Into<String>, domain: FireDomain) -> Self {
        Self {
            package_id: id.into(),
            name: name.into(),
            domain_type: domain,
            status: PackageStatus::Draft,
            queue_priority: 0,
            distribution_mode: DistributionMode::Focus,
            execution_mode: ExecutionMode::Sequential,
            assigned_assets: Vec::new(),
            targets: Vec::new(),
            salvo_cursor: 0,
            weather_hold: false,
            weather_override: false,
            weather_severity: 0.0,
            dry_wait: None,
        }
    }

    #[must_use]
    pub fn clone_as_draft(&self, new_id: impl Into<String>) -> Self {
        let mut p = self.clone();
        p.package_id = new_id.into();
        p.name = format!("{} (copy)", self.name);
        p.status = PackageStatus::Draft;
        p.salvo_cursor = 0;
        p.weather_hold = false;
        p.weather_override = false;
        p.weather_severity = 0.0;
        p.dry_wait = None;
        for t in &mut p.targets {
            t.row_status = RowStatus::Waiting;
            t.salvos_fired = 0;
            t.aimed_at = Some(AimedAt::Pending);
        }
        p
    }

    /// End the strike: nothing more is assigned, and rows in progress count as done.
    pub fn abort(&mut self) {
        if matches!(self.status, PackageStatus::Completed | PackageStatus::Aborted) {
            return;
        }
        self.status = PackageStatus::Aborted;
        for t in &mut self.targets {
            if matches!(t.row_status, RowStatus::Engaging) {
                t.row_status = RowStatus::Done;
            }
        }
    }

    pub fn next_waiting_index(&self) -> Option<usize> {
        self.targets
            .iter()
            .enumerate()
            .find(|(_, t)| matches!(t.row_status, RowStatus::Waiting))
            .map(|(i, _)| i)
    }
}

/// Stable asset key for save (entity bits when live).
#[must_use]
pub fn entity_key(e: Entity) -> u64 {
    e.to_bits()
}

#[must_use]
pub fn entity_from_key(k: u64) -> Entity {
    Entity::from_bits(k)
}
