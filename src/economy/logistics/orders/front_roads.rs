//! Every front gets a road (chain review 12-06): a standing line that feeds a front supply point
//! along a leg that runs mostly off-road asks for a gravel road along that leg, for the player
//! and the AI alike (any owner whose logistics are automated, [`AutoSupplyPolicy::enabled`]).
//!
//! Off-road front legs were the slowest link of the supply chain: trucks crawl to the front at
//! off-road speed while construction hauls run on roads. The AI's infrastructure brain only paved
//! legs after every busy road was upgraded, and nothing paved the player's.
//!
//! Reads the logistics snapshot and the truck leg book; writes only [`CorridorLinkRequest`]s,
//! which the corridor link book owns (assist, commit billed to the owner, retry, gap report).
//! Thresholds are the AI's paving rule (`road_tiers.ron` `ai.pave_min_offroad_m` /
//! `pave_max_road_share`).

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::auto_supply::AutoSupplyPolicy;
use super::model::{OwnerId, SiteId};
use super::plugin::LogisticsOrdersSnapshotRes;
use super::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use super::travel::SiteLegRouteBook;
use crate::construction::corridor_link::{CorridorLinkRequest, LinkKind};
use crate::infrastructure::road_tier::AiRoadTuning;
use crate::infrastructure::RoadTier;

/// Order-sim ticks (sim seconds) between two looks.
pub const FRONT_ROAD_INTERVAL_TICKS: u64 = 60;
/// Ask again for a front once its leg end has moved this many tiles (the front point follows
/// the held territory).
pub const FRONT_ROAD_MOVE_TILES: f32 = 8.0;

/// One road wanted: owner, front site, leg ends (tile units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrontRoad {
    pub owner: OwnerId,
    pub front: SiteId,
    pub from: Vec2,
    pub to: Vec2,
}

/// Legs of standing lines into front sites that run mostly off-road (one per front: the one
/// with the most off-road metres).
#[must_use]
pub fn front_roads_wanted(
    snap: &LogisticsOrdersSnapshot,
    legs: &SiteLegRouteBook,
    tuning: &AiRoadTuning,
    offroad_mps: f32,
) -> Vec<FrontRoad> {
    let mut best: BTreeMap<SiteId, (f32, FrontRoad)> = BTreeMap::new();
    for o in snap.orders.iter().filter(|o| o.standing && !o.status.is_terminal()) {
        if !snap.site(o.sink).is_some_and(|s| s.role == SiteRole::Front) {
            continue;
        }
        let Some(leg) = legs.legs.get(&(o.source, o.sink)).filter(|l| l.is_reachable()) else {
            continue;
        };
        let (road, off) = leg.route.road_offroad_m(offroad_mps);
        if off < tuning.pave_min_offroad_m || road / (road + off).max(1.0) > tuning.pave_max_road_share {
            continue;
        }
        let want = FrontRoad { owner: o.owner, front: o.sink, from: leg.from_tile, to: leg.to_tile };
        if best.get(&o.sink).is_none_or(|(m, _)| off > *m) {
            best.insert(o.sink, (off, want));
        }
    }
    best.into_values().map(|(_, w)| w).collect()
}

/// Ask for the roads [`front_roads_wanted`] finds, once per front (again when the front moved).
pub fn request_front_roads_system(
    auto: Res<AutoSupplyPolicy>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    legs: Option<Res<SiteLegRouteBook>>,
    links: Option<ResMut<Messages<CorridorLinkRequest>>>,
    mut asked: Local<BTreeMap<(OwnerId, SiteId), Vec2>>,
    mut last_tick: Local<Option<u64>>,
) {
    let (Some(legs), Some(mut links)) = (legs, links) else { return };
    let snap = &snapshot.0;
    if last_tick.is_some_and(|t| snap.tick < t + FRONT_ROAD_INTERVAL_TICKS) {
        return;
    }
    *last_tick = Some(snap.tick);
    let table = crate::infrastructure::road_tier_table();
    for w in front_roads_wanted(snap, &legs, &table.ai, table.offroad_speed_mps()) {
        if !auto.enabled(w.owner) {
            continue;
        }
        if asked.get(&(w.owner, w.front)).is_some_and(|to| to.distance(w.to) < FRONT_ROAD_MOVE_TILES) {
            continue;
        }
        bevy::log::info!(target: "logistics::front_roads", owner = w.owner.0, front = w.front.0, from = ?w.from, to = ?w.to, "road to front");
        links.write(CorridorLinkRequest {
            owner_slot: w.owner.0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: w.from,
            to: w.to,
        });
        asked.insert((w.owner, w.front), w.to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::model::{OrderId, OrderStatus, Priority};
    use crate::economy::logistics::orders::snapshot::{OrderRow, SiteRow};
    use crate::economy::logistics::orders::travel::PlannedLeg;
    use crate::economy::logistics::routes::TruckRoute;

    fn site(id: u32, role: SiteRole) -> SiteRow {
        SiteRow { priority: 8, id: SiteId(id), name: String::new(), owner: OwnerId(0), role, world_xz: [0.0, 0.0], tile: [0, 0], stock: vec![] }
    }

    fn line(id: u32, source: u32, sink: u32) -> OrderRow {
        OrderRow {
            id: OrderId(id),
            owner: OwnerId(0),
            standing: true,
            source: SiteId(source),
            sink: SiteId(sink),
            source_name: String::new(),
            sink_name: String::new(),
            cargo: "ammo".into(),
            unit: "t",
            priority: Priority::High,
            status: OrderStatus::Active,
            status_label: String::new(),
            quantity: None,
            delivered: 0,
            in_flight: 0,
            remaining: 0,
            trips_done: 0,
            trips_planned: 0,
            vehicles: 1,
            vehicle_cap: None,
            next_eta_ticks: None,
            fill_ratio: None,
            throughput_per_min: 0.0,
            lost: 0,
            created_tick: 0,
            finished_tick: None,
        }
    }

    fn leg(route: TruckRoute) -> PlannedLeg {
        PlannedLeg { from_tile: route.points[0], to_tile: *route.points.last().unwrap(), route, ..PlannedLeg::default() }
    }

    #[test]
    fn off_road_front_leg_wants_a_road_and_a_road_leg_or_a_site_leg_does_not() {
        let mut snap = LogisticsOrdersSnapshot::default();
        snap.sites = vec![site(1, SiteRole::Depot), site(7, SiteRole::Front), site(3, SiteRole::Construction)];
        snap.orders = vec![line(1, 1, 7), line(2, 1, 3)];
        let off = 3.0;
        let mut legs = SiteLegRouteBook::default();
        // 80 tiles (1.28 km) off-road to the front, the same to a construction site.
        let far = TruckRoute::uniform(vec![Vec2::new(24.0, 24.0), Vec2::new(24.0, 62.0), Vec2::new(66.0, 62.0)], off);
        legs.legs.insert((SiteId(1), SiteId(7)), leg(far.clone()));
        legs.legs.insert((SiteId(1), SiteId(3)), leg(far));
        let t = AiRoadTuning::default();
        let wanted = front_roads_wanted(&snap, &legs, &t, off);
        assert_eq!(wanted.len(), 1, "only the front leg: {wanted:?}");
        assert_eq!(wanted[0].front, SiteId(7));
        assert_eq!(wanted[0].from, Vec2::new(24.0, 24.0));
        assert_eq!(wanted[0].to, Vec2::new(66.0, 62.0));
        // The same leg on a road (cap above off-road) wants nothing.
        let road = TruckRoute::uniform(vec![Vec2::new(24.0, 24.0), Vec2::new(66.0, 62.0)], 15.0);
        legs.legs.insert((SiteId(1), SiteId(7)), leg(road));
        assert!(front_roads_wanted(&snap, &legs, &t, off).is_empty());
    }
}
