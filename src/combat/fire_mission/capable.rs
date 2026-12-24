//! ECS runtime components for fire platforms (not authoring books).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::types::{FireDomain, PlatformMobility};

/// Ordered mission refs waiting on this asset (package_id + target_id).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalMissionRef {
    pub package_id: String,
    pub target_id: String,
    pub queue_priority: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DeployState {
    #[default]
    Undeployed,
    MovingToRange,
    Deploying,
    Deployed,
    Packing,
    Displacing,
    Reloading,
    Busy,
}

/// Capability + local execution queue on batteries / TELs / airbases / drone hubs.
#[derive(Component, Clone, Debug)]
pub struct FireCapable {
    pub domain: FireDomain,
    pub mobility: PlatformMobility,
    pub min_range_m: f32,
    pub max_range_m: f32,
    pub setup_duration_sec: f32,
    pub packup_duration_sec: f32,
    pub deploy_state: DeployState,
    pub deploy_timer_sec: f32,
    pub reload_timer_sec: f32,
    pub scoot_distance_m: f32,
    pub callsign: String,
    pub local_mission_queue: Vec<LocalMissionRef>,
    /// World XZ goal while `MovingToRange` / displace (metres).
    pub move_goal_xz: Option<Vec2>,
}

impl Default for FireCapable {
    fn default() -> Self {
        Self {
            domain: FireDomain::Artillery,
            mobility: PlatformMobility::Fixed,
            min_range_m: 500.0,
            max_range_m: 30_000.0,
            setup_duration_sec: 45.0,
            packup_duration_sec: 30.0,
            deploy_state: DeployState::Deployed,
            deploy_timer_sec: 0.0,
            reload_timer_sec: 0.0,
            scoot_distance_m: 200.0,
            callsign: "FIRE-01".into(),
            local_mission_queue: Vec::new(),
            move_goal_xz: None,
        }
    }
}

impl FireCapable {
    #[must_use]
    pub fn artillery_fixed(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Artillery,
            mobility: PlatformMobility::Fixed,
            min_range_m: 2_000.0,
            max_range_m: 25_000.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Deployed,
            ..Default::default()
        }
    }

    #[must_use]
    pub fn artillery_spg(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Artillery,
            mobility: PlatformMobility::MobileShootAndScoot,
            min_range_m: 3_000.0,
            max_range_m: 40_000.0,
            setup_duration_sec: 60.0,
            packup_duration_sec: 40.0,
            scoot_distance_m: 220.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Undeployed,
            ..Default::default()
        }
    }

    /// Towed / emplaced: mobile into position, no auto shoot-and-scoot.
    #[must_use]
    pub fn artillery_emplaced(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Artillery,
            mobility: PlatformMobility::MobileEmplaced,
            min_range_m: 2_500.0,
            max_range_m: 30_000.0,
            setup_duration_sec: 90.0,
            packup_duration_sec: 75.0,
            scoot_distance_m: 0.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Undeployed,
            ..Default::default()
        }
    }

    #[must_use]
    pub fn missile_tel(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Missile,
            mobility: PlatformMobility::MobileShootAndScoot,
            // Map play scales (~256 tiles × 16 m) need sub-km minimums; 5 km locked every on-map TEL.
            min_range_m: 500.0,
            max_range_m: 120_000.0,
            setup_duration_sec: 90.0,
            packup_duration_sec: 60.0,
            scoot_distance_m: 280.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Undeployed,
            ..Default::default()
        }
    }

    #[must_use]
    pub fn drone_hub(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Drone,
            mobility: PlatformMobility::Fixed,
            min_range_m: 0.0,
            max_range_m: 40_000.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Deployed,
            ..Default::default()
        }
    }

    #[must_use]
    pub fn airbase(callsign: impl Into<String>) -> Self {
        Self {
            domain: FireDomain::Air,
            mobility: PlatformMobility::Fixed,
            min_range_m: 0.0,
            max_range_m: 500_000.0,
            setup_duration_sec: 60.0,
            callsign: callsign.into(),
            deploy_state: DeployState::Deployed,
            ..Default::default()
        }
    }

    #[must_use]
    pub fn in_range(&self, origin: Vec2, target: Vec2) -> bool {
        let d = origin.distance(target);
        d >= self.min_range_m && d <= self.max_range_m
    }

    pub fn enqueue(&mut self, r: LocalMissionRef) {
        self.local_mission_queue.push(r);
        self.local_mission_queue
            .sort_by_key(|x| std::cmp::Reverse(x.queue_priority));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MissionTaskState {
    #[default]
    MovingToRange,
    Deploying,
    Aiming,
    Firing,
    Reloading,
    Scrambling,
    Holding,
    Rtb,
}

/// Active row execution on a unit (runtime; not saved as sole authoring truth).
#[derive(Component, Clone, Debug)]
pub struct ActiveMissionTask {
    pub package_id: String,
    pub target_id: String,
    pub remaining_rounds_in_volley: u32,
    pub locked_target_pos: Vec2,
    pub state: MissionTaskState,
    pub timer_sec: f32,
}

/// Artillery tube magazine (shell counts by tag).
#[derive(Component, Clone, Debug, Default, Serialize, Deserialize)]
pub struct ArtilleryMagazine {
    pub he: u32,
    pub smoke: u32,
    pub dpicm: u32,
}

impl ArtilleryMagazine {
    #[must_use]
    pub fn total(&self) -> u32 {
        self.he.saturating_add(self.smoke).saturating_add(self.dpicm)
    }

    /// Shells left of the kind a target row asks for.
    #[must_use]
    pub fn count(&self, tag: &str) -> u32 {
        match tag.to_ascii_uppercase().as_str() {
            "SMOKE" => self.smoke,
            "DPICM" => self.dpicm,
            _ => self.he,
        }
    }

    pub fn take_shell(&mut self, tag: &str) -> bool {
        match tag.to_ascii_uppercase().as_str() {
            "SMOKE" => {
                if self.smoke == 0 {
                    return false;
                }
                self.smoke -= 1;
                true
            }
            "DPICM" => {
                if self.dpicm == 0 {
                    return false;
                }
                self.dpicm -= 1;
                true
            }
            _ => {
                if self.he == 0 {
                    return false;
                }
                self.he -= 1;
                true
            }
        }
    }
}

/// Spawned UAV loiter (runtime).
#[derive(Component, Clone, Debug)]
pub struct DroneLoiter {
    pub package_id: String,
    pub zone_center: Vec2,
    pub zone_radius_m: f32,
    pub battery_remaining: f32,
    pub target_filter: String,
    pub one_way: bool,
}

/// Flight-group sortie (runtime).
#[derive(Component, Clone, Debug)]
pub struct AirSortie {
    pub package_id: String,
    pub home_airbase: Entity,
    pub role: String,
    pub waypoints: Vec<Vec2>,
    pub tot_timestamp_sec: f32,
    pub bingo_fuel: f32,
    pub armed: bool,
    pub taxi_timer_sec: f32,
}

/// Marker: this site is an airbase (typed away from MilitaryBase launcher cheat).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AirbaseSite;
