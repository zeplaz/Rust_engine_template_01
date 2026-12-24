//! RD-7 rail leg planner (PLAN-ROADS-v1): the rail route between every pair of one owner's freight
//! yards. Sole writer of [`SiteRailLegBook`]; the order sim times train trips from it and train
//! presentation draws trains along it. Re-plans when the transport network or the yard list
//! changes (a flooded, buried or cut line drops the pair: trains stop, the intermodal planner
//! reverts to road).

use bevy::prelude::*;

use crate::economy::logistics::orders::model::SiteId;
use crate::economy::logistics::orders::snapshot::SiteRole;
use crate::economy::logistics::orders::{LogisticsSiteRegistry, PlannedLeg, SiteRailLegBook};
use crate::economy::logistics::rail_dispatch::RailPath;
use crate::economy::logistics::routes::{TruckRoadNetwork, TruckRoute};
use crate::systems::sim_control::SimStepClock;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// The same route driven the other way.
#[must_use]
pub fn reversed(route: &TruckRoute) -> TruckRoute {
    let mut points = route.points.clone();
    points.reverse();
    let mut caps_mps = route.caps_mps.clone();
    caps_mps.reverse();
    TruckRoute { points, caps_mps, provenance: Vec::new() }
}

/// Plan every yard pair (same owner) over rail; keep the book in step with the network.
pub fn plan_rail_legs_system(
    registry: Option<Res<LogisticsSiteRegistry>>,
    roads: TruckRoadNetwork,
    clock: Option<Res<SimStepClock>>,
    mut book: ResMut<SiteRailLegBook>,
    mut last: Local<Option<(u64, u64)>>,
) {
    let Some(registry) = registry else {
        return;
    };
    let stamp = (roads.stamp(), registry.revision);
    if *last == Some(stamp) {
        return;
    }
    *last = Some(stamp);
    let tick = clock.as_ref().map_or(0, |c| c.steps);
    let yards: Vec<(SiteId, crate::economy::logistics::orders::model::OwnerId, Vec2)> = registry
        .meta
        .iter()
        .filter(|(_, m)| m.role == SiteRole::Yard)
        .map(|(id, m)| (*id, m.owner, Vec2::from(m.world_xz) / TILE_METRES_GAMEPLAY))
        .collect();
    let block_m = crate::infrastructure::road_tier_table().rail.block_m;
    let mut legs = std::collections::BTreeMap::new();
    let mut paths = std::collections::BTreeMap::new();
    for (i, (a, owner_a, pa)) in yards.iter().enumerate() {
        for (b, owner_b, pb) in &yards[i + 1..] {
            if owner_a != owner_b {
                continue;
            }
            let Some(route) = roads.rail_route(tick, *pa, *pb) else {
                continue;
            };
            let back = reversed(&route);
            for ((from, to), r) in [((*a, *b), route), ((*b, *a), back)] {
                let version = book.legs.get(&(from, to)).map_or(1, |l| if l.route == r { l.version } else { l.version + 1 });
                paths.insert((from, to), RailPath::from_points(&r.points, TILE_METRES_GAMEPLAY, block_m, &|_, _| 1));
                legs.insert(
                    (from, to),
                    PlannedLeg { route: r, version, network_stamp: stamp.0, last_used_tick: tick, planned_tick: tick, ..Default::default() },
                );
            }
        }
    }
    if book.legs != legs || book.paths != paths {
        book.legs = legs;
        book.paths = paths;
        book.revision = book.revision.wrapping_add(1);
        bevy::log::debug!(target: "logistics::rail", pairs = book.legs.len(), "rail legs planned");
    }
}

/// Signal aspects for the map. Reads the order sim's board and the planned blocks.
pub fn publish_rail_signal_frame_system(
    sim: Option<Res<crate::economy::logistics::orders::LogisticsOrderSimRes>>,
    book: Res<SiteRailLegBook>,
    mut frame: ResMut<crate::economy::logistics::rail_dispatch::RailSignalFrame>,
) {
    let Some(sim) = sim else {
        return;
    };
    let pairs: Vec<_> = book.paths.keys().copied().collect();
    let legs = pairs.iter().filter_map(|pair| {
        let path = book.paths.get(pair)?;
        let points = book.legs.get(pair).map(|l| l.route.points.as_slice())?;
        Some((path, points))
    });
    let next = crate::economy::logistics::rail_dispatch::signal_frame(
        &sim.sim.rail_board,
        legs,
        TILE_METRES_GAMEPLAY,
        book.revision,
    );
    // Aspects and occupancy follow the trains, not only the planned lines.
    if *frame != next {
        *frame = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reversed_route_runs_the_same_stretches_backwards() {
        let r = TruckRoute { points: vec![Vec2::ZERO, Vec2::X, Vec2::new(1.0, 5.0)], caps_mps: vec![4.0, 22.0], provenance: Vec::new() };
        let b = reversed(&r);
        assert_eq!(b.points, vec![Vec2::new(1.0, 5.0), Vec2::X, Vec2::ZERO]);
        assert_eq!(b.caps_mps, vec![22.0, 4.0]);
        assert!((b.time_s(30.0) - r.time_s(30.0)).abs() < 1e-3);
    }

    #[test]
    fn signals_follow_a_train_while_the_lines_stay_the_same() {
        use crate::economy::logistics::orders::model::VehicleId;
        use crate::economy::logistics::orders::LogisticsOrderSimRes;
        use crate::economy::logistics::rail_dispatch::{RailSignalFrame, SignalAspect};

        let points = vec![Vec2::new(0.5, 0.5), Vec2::new(100.5, 0.5)];
        let path = RailPath::from_points(&points, TILE_METRES_GAMEPLAY, 400.0, &|_, _| 1);
        let pair = (SiteId(1), SiteId(2));
        let mut book = SiteRailLegBook::default();
        book.paths.insert(pair, path.clone());
        let route = TruckRoute { points, caps_mps: vec![20.0], provenance: Vec::new() };
        book.legs.insert(pair, PlannedLeg { route, ..Default::default() });

        let mut app = App::new();
        app.insert_resource(book)
            .init_resource::<LogisticsOrderSimRes>()
            .init_resource::<RailSignalFrame>()
            .add_systems(Update, publish_rail_signal_frame_system);
        let step = |app: &mut App, at_m: Option<f32>| {
            let board = &mut app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.rail_board;
            board.begin_tick();
            if let Some(m) = at_m {
                board.claim(VehicleId(1), &path, m);
            }
            app.update();
            app.world().resource::<RailSignalFrame>().clone()
        };
        let red = |f: &RailSignalFrame| f.signals.iter().filter(|s| s.aspect == SignalAspect::Red).count();

        let first = step(&mut app, Some(100.0));
        let second = step(&mut app, Some(1100.0));
        let clear = step(&mut app, None);
        assert_eq!(first.revision, second.revision, "the planned lines did not change");
        assert_eq!((first.occupied.len(), second.occupied.len()), (1, 1));
        assert_ne!(first.occupied, second.occupied, "the train moved to another block");
        assert!(red(&first) > 0);
        assert_eq!((red(&clear), clear.occupied.len()), (0, 0), "an empty line shows no red");
    }
}
