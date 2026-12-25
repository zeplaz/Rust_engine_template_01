//! Trucks slow for the truck ahead of them on the same stretch, and for nothing else: an empty road
//! is driven at its full speed and a queue forms only where trucks really are close together.
//! Rebuilt each tick from where the trucks stood when it began, so the order they move in does not
//! matter. Trucks held or waiting to pull out are not in the way: nobody waits behind a truck that
//! cannot move. Where stretches cross, the truck nearer the shared corner goes first and the other
//! slows as if something stood there; it still creeps, so a junction never locks up.

use std::collections::BTreeMap;

use super::model::{RoadTrip, Vehicle, VehicleId};

/// Time a driver keeps to the truck ahead (s), on top of the standing gap.
pub(super) const HEADWAY_S: f64 = 1.5;
/// Slowest a truck rolls behind another, as a share of its free speed (no queue ever locks up).
const CREEP_SHARE: f64 = 0.15;
/// No truck further ahead than this (m) matters.
const LOOK_AHEAD_M: f64 = 120.0;
/// A crossing truck this near the corner (m) is given way to.
const GIVE_WAY_M: f64 = 30.0;

/// A stretch and the direction it is driven in: where it ends (exact) and the way it points, so a
/// trip that joins the stretch half-way is on it too.
type Lane = (u32, u32, i8, i8);

fn lane(a: [f32; 2], b: [f32; 2]) -> Option<(Lane, f64)> {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dz);
    (len > 1e-3).then(|| {
        let way = |d: f32| (d / len * 8.0).round() as i8;
        ((b[0].to_bits(), b[1].to_bits(), way(dx), way(dz)), f64::from(len))
    })
}

/// Trucks on each stretch: metres left to its end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoadQueue {
    lanes: BTreeMap<Lane, Vec<(f64, VehicleId)>>,
}

impl RoadQueue {
    pub fn rebuild<'a>(&mut self, vehicles: impl Iterator<Item = (&'a VehicleId, &'a Vehicle)>) {
        self.lanes.clear();
        for (id, v) in vehicles {
            let Some(trip) = v.road_trip.as_ref().filter(|t| !t.held && t.delay_ticks == 0) else { continue };
            let Some(ends) = trip.points_m.get(trip.segment..trip.segment + 2) else { continue };
            if let Some((lane, len)) = lane(ends[0], ends[1]) {
                self.lanes.entry(lane).or_default().push(((len - trip.segment_offset_m).max(0.0), *id));
            }
        }
    }

    /// Metres of road to the next truck ahead of `id` on its way.
    #[must_use]
    pub fn gap_ahead(&self, id: VehicleId, trip: &RoadTrip) -> Option<f64> {
        let ends = trip.points_m.get(trip.segment..trip.segment + 2)?;
        let (here, len) = lane(ends[0], ends[1])?;
        let mut left = (len - trip.segment_offset_m).max(0.0);
        let ahead = self.lanes.get(&here).into_iter().flatten();
        // Side by side: the lower id goes first.
        let next = ahead.filter(|(l, o)| *o != id && (*l < left || (*l == left && *o < id))).map(|x| x.0);
        let crossing = self.crossing_ahead(id, here, left);
        if let Some(l) = next.max_by(f64::total_cmp) {
            return Some(crossing.map_or(left - l, |c| c.min(left - l)));
        }
        if crossing.is_some() {
            return crossing;
        }
        for w in trip.points_m[trip.segment + 1..].windows(2) {
            if left > LOOK_AHEAD_M {
                break;
            }
            let Some((on, len)) = lane(w[0], w[1]) else { continue };
            let trucks = self.lanes.get(&on).into_iter().flatten().filter(|(l, o)| *o != id && *l <= len + 1e-3);
            if let Some(l) = trucks.map(|x| x.0).max_by(f64::total_cmp) {
                return Some(left + (len - l).max(0.0));
            }
            left += len;
        }
        None
    }

    /// Metres to the corner `id` must give way at: a truck on a crossing stretch ending there is
    /// about to take it first (nearer, or level with a lower id).
    fn crossing_ahead(&self, id: VehicleId, here: Lane, left: f64) -> Option<f64> {
        let (x, y, dx, dy) = here;
        let first = (x, y, i8::MIN, i8::MIN);
        let last = (x, y, i8::MAX, i8::MAX);
        let mut others = self.lanes.range(first..=last).filter(|((_, _, ox, oy), _)| {
            // Headings are 8 units long: crossing is 45 to 135 degrees apart.
            let dot = i16::from(dx) * i16::from(*ox) + i16::from(dy) * i16::from(*oy);
            dot.abs() <= 45
        });
        others
            .any(|(_, trucks)| trucks.iter().any(|(l, o)| *l <= GIVE_WAY_M && (*l < left || (*l == left && *o < id))))
            .then_some(left)
    }
}

/// Speed (m/s) of a truck that could do `free` with `gap` metres to the truck ahead, keeping
/// `stand_m` nose to nose when both stand. `step_s`: length of a sim step.
#[must_use]
pub fn following_speed(free: f64, gap: Option<f64>, stand_m: f64, step_s: f64) -> f64 {
    match gap {
        Some(gap) if stand_m > 0.0 => free.min(((gap - stand_m) / HEADWAY_S.max(step_s)).max(free * CREEP_SHARE)),
        _ => free,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_truck_slows_only_for_the_truck_right_ahead() {
        assert_eq!(following_speed(15.0, None, 13.0, 1.0), 15.0, "empty road");
        assert_eq!(following_speed(15.0, Some(200.0), 13.0, 1.0), 15.0, "far behind");
        assert!((following_speed(15.0, Some(28.0), 13.0, 1.0) - 10.0).abs() < 1e-9, "closing up");
        assert!((following_speed(15.0, Some(5.0), 13.0, 1.0) - 2.25).abs() < 1e-9, "bunched: still rolls");
        assert_eq!(following_speed(15.0, Some(5.0), 0.0, 1.0), 15.0, "spacing switched off");
    }

    #[test]
    fn a_crossing_truck_gives_way_to_the_one_nearer_the_corner() {
        let (east, _) = lane([0.0, 0.0], [100.0, 0.0]).unwrap();
        let (north, _) = lane([100.0, -100.0], [100.0, 0.0]).unwrap();
        let (west, _) = lane([200.0, 0.0], [100.0, 0.0]).unwrap();
        let mut q = RoadQueue::default();
        q.lanes.insert(east, vec![(20.0, VehicleId(1))]);
        q.lanes.insert(north, vec![(25.0, VehicleId(2))]);
        assert_eq!(q.crossing_ahead(VehicleId(2), north, 25.0), Some(25.0), "farther one waits");
        assert_eq!(q.crossing_ahead(VehicleId(1), east, 20.0), None, "nearer one goes");
        // Level: the lower id goes, so exactly one of them does.
        q.lanes.insert(north, vec![(20.0, VehicleId(2))]);
        assert_eq!(q.crossing_ahead(VehicleId(1), east, 20.0), None);
        assert_eq!(q.crossing_ahead(VehicleId(2), north, 20.0), Some(20.0));
        // Oncoming traffic keeps its own lane, and a truck still far off is nobody's concern.
        q.lanes.remove(&north);
        q.lanes.insert(west, vec![(5.0, VehicleId(3))]);
        assert_eq!(q.crossing_ahead(VehicleId(1), east, 20.0), None);
        q.lanes.insert(north, vec![(60.0, VehicleId(4))]);
        assert_eq!(q.crossing_ahead(VehicleId(1), east, 80.0), None);
    }

    /// A convoy behind a slow truck closes up to a safe gap, never drives through it, and is back
    /// at full speed once the slow truck is gone.
    #[test]
    fn a_convoy_bunches_behind_a_slow_truck_and_then_clears() {
        let mut at: Vec<f64> = (0..10).map(|i| 400.0 - 40.0 * f64::from(i)).collect();
        let step = |at: &mut Vec<f64>, lead: f64| {
            let was = at.clone();
            for i in 0..at.len() {
                let gap = (i > 0).then(|| was[i - 1] - was[i]);
                at[i] += following_speed(if i == 0 { lead } else { 15.0 }, gap, 13.0, 1.0);
            }
            at.windows(2).all(|w| w[0] - w[1] >= 13.0 - 1e-6)
        };
        for _ in 0..200 {
            assert!(step(&mut at, 4.0), "drove into the truck ahead: {at:?}");
        }
        let last = at[9];
        step(&mut at, 4.0);
        assert!((at[9] - last - 4.0).abs() < 0.2, "the whole queue moves at the slow truck's pace");
        at.remove(0);
        for _ in 0..120 {
            assert!(step(&mut at, 15.0));
        }
        let last = at[8];
        step(&mut at, 15.0);
        assert!((at[8] - last - 15.0).abs() < 0.2, "the queue has cleared");
    }
}
