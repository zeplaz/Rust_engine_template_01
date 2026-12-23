//! Immutable navigation results for exact-position road recovery. Order simulation accepts them.
use super::model::{OrderId, SiteId, Vehicle, VehicleId, VehiclePhase};
use crate::economy::logistics::routes::TruckRoute;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuffixKey {
    pub vehicle: VehicleId,
    /// `None`: driving home without a job.
    pub order: Option<OrderId>,
    pub hauling: bool,
    pub pair: (SiteId, SiteId),
    pub generation: u64,
    pub revision: u64,
    pub segment: usize,
    pub offset_bits: u64,
    pub pose_bits: [u32; 2],
}

impl SuffixKey {
    pub fn of(v: &Vehicle) -> Option<Self> {
        if v.mode.is_rail() || v.unknown_legacy_held { return None; }
        let trip = v.road_trip.as_ref()?;
        if trip.segment + 1 >= trip.points_m.len() || trip.driven_m < 0.0 { return None; }
        let hauling = match v.phase {
            VehiclePhase::ToPickup(_) | VehiclePhase::Returning(_) => false,
            VehiclePhase::Hauling(_) => true,
            _ => return None,
        };
        let order = v.assignment.as_ref().map(|a| a.order);
        if order.is_none() && !matches!(v.phase, VehiclePhase::Returning(_)) { return None; }
        Some(Self { vehicle: v.id, order, hauling,
            pair: trip.pair(), generation: trip.generation, revision: trip.accepted_revision,
            segment: trip.segment, offset_bits: trip.segment_offset_m.to_bits(),
            pose_bits: trip.confirmed_pose_m().map(f32::to_bits) })
    }

    pub fn pose_m(&self) -> [f32; 2] { self.pose_bits.map(f32::from_bits) }
}

#[derive(Clone, Debug)]
pub struct SuffixResult {
    pub key: SuffixKey,
    pub revision: u64,
    pub route: Option<TruckRoute>,
    pub failure: Option<SuffixFailure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SuffixFailure { UnknownProvenance, BlockedOccupied, BlockedSuffix, MissingAccess, NoRoute }

impl SuffixFailure {
    pub fn label(self) -> &'static str {
        match self {
            Self::UnknownProvenance => "Occupied span not proven",
            Self::BlockedOccupied => "Occupied span closed",
            Self::BlockedSuffix => "Continuation blocked",
            Self::MissingAccess => "Access disconnected or changed",
            Self::NoRoute => "No validated continuation",
        }
    }
}

pub type SuffixAccessKey = [(Option<[u32; 2]>, Option<Vec<[u32; 2]>>); 2];

/// A route search from a held truck that found nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoWay {
    /// Road network it was searched on.
    pub roads: (u64, u32, u64),
    pub from: [u32; 2],
    pub goal: [u32; 2],
    pub tick: u64,
    /// Ground or water has moved since, but the search was put off.
    pub put_off: bool,
}

impl NoWay {
    /// Sim steps before the same search is tried again while only water, rubble or walls move.
    pub const RETRY_STEPS: u64 = 60;

    /// The search would most likely fail again: same trip on the same roads, tried just now.
    #[must_use]
    pub fn stands_for(&self, next: &Self) -> bool {
        (self.roads, self.from, self.goal) == (next.roads, next.from, next.goal)
            && next.tick.saturating_sub(self.tick) < Self::RETRY_STEPS
    }

    /// A search that was put off and has waited long enough.
    #[must_use]
    pub fn due(&self, tick: u64) -> bool {
        self.put_off && tick.saturating_sub(self.tick) >= Self::RETRY_STEPS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SuffixClearance {
    pub generation: u64,
    pub revision: u64,
}
