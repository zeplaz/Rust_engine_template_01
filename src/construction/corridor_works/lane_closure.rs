//! Which lane work on an open road closes, and where. Only the place where trucks tip (or, once all
//! the material is there, the place being rolled) is closed, and of it only the lane on the right of
//! the way the work moves, so the other one stays open. The place moves along the road with the work.
//! The order sim reads this and lets the two directions take turns past it, as at a wreck.
//!
//! Nothing is closed for a new road, which nobody drives on yet, for work that is paused, stopped,
//! called off or under water, or before any material has been sent for. The list is worked out anew
//! each step from the work that is going on, so a job that goes always opens its lane again.

use super::road_repair::{RoadDamageRead, RoadRepairJob};
use super::road_tip::{built_points, off_stretch, run_from_yard, stepped_along};
use super::*;

/// Half of the closed stretch (m): the tipping place moves on by a whole one.
const HALF_STRETCH_M: f32 = 16.0;
/// A road's middle line passes this near (tiles) the work on it. Joints may sit a little off it.
const ON_ROAD_TILES: f32 = 0.75;
/// Cosine between two roads that still run the same way.
const SAME_WAY: f32 = 0.7;

/// One lane closed by work on an open road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneClosure {
    /// Row in the works book.
    pub works: u32,
    /// Middle of the closed stretch, on the road's centre line (m).
    pub at_m: Vec2,
    /// The lane on the right of this way is closed (unit vector).
    pub way: Vec2,
    /// The stretch reaches this far (m) before and past the middle.
    pub half_m: f32,
}

/// Lanes closed now. Sole writer: [`publish_lane_closures_system`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct RoadLaneClosures {
    pub closed: Vec<LaneClosure>,
}

/// Way of the open road under `at` (tile units) that runs along `way`, pointing like it.
fn open_road_way(network: &CorridorNetwork, at: Vec2, way: Vec2) -> Option<Vec2> {
    network
        .segments
        .iter()
        .filter(|s| !s.kind.is_rail() && !network.awaits_works(s.id))
        .flat_map(CorridorSegment::spans)
        .map(|(a, b)| (centre(a), centre(b)))
        .filter(|(a, b)| off_stretch(*a, *b, at) <= ON_ROAD_TILES)
        .map(|(a, b)| (b - a).normalize_or_zero())
        .map(|d| (d.dot(way), d))
        .filter(|(along, _)| along.abs() >= SAME_WAY)
        .max_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
        .map(|(along, d)| d * along.signum())
}

/// Way of the stretch of `pts` nearest to `at`.
fn way_along(pts: &[Vec2], at: Vec2) -> Vec2 {
    pts.windows(2)
        .filter(|w| w[0] != w[1])
        .min_by(|a, b| off_stretch(a[0], a[1], at).total_cmp(&off_stretch(b[0], b[1], at)))
        .map_or(Vec2::ZERO, |w| (w[1] - w[0]).normalize_or_zero())
}

/// Whether material for `w` has been sent for or has come.
fn under_way(w: &CorridorWorks) -> bool {
    w.last_source.is_some() || w.bill.iter().any(|m| m.delivered > 0.0 && !is_local_works_cargo(&m.cargo))
}

/// Where a repair is being worked on (tile units) and which way: its trucks tip at `tip`.
fn repair_front(w: &CorridorWorks, job: &RoadRepairJob, tip: Vec2) -> (Vec2, Vec2) {
    let mut pts = vec![w.yard];
    pts.extend(run_from_yard(job, w.yard).0);
    (tip, way_along(&pts, tip))
}

/// The same for a line: where its trucks tip, then where it is being rolled.
fn line_front(w: &CorridorWorks, seg: &CorridorSegment, rolled: f32, tip: Option<Vec2>) -> Option<(Vec2, Vec2)> {
    let pts = built_points(w, seg);
    let at = if !w.closed && w.slot.tips { tip? } else { stepped_along(&pts, rolled, f32::INFINITY) };
    Some((at, way_along(&pts, at)))
}

/// Names the lane each work on an open road closes now.
pub fn publish_lane_closures_system(
    clock: Option<Res<SimStepClock>>,
    book: Res<CorridorWorksBook>,
    network: Res<CorridorNetwork>,
    crews: Option<Res<GroundJobBook>>,
    repairs: Option<Res<RoadRepairQueue>>,
    roads: RoadDamageRead,
    sites: Query<(&CorridorWorksSite, &LogisticsOrderSite)>,
    mut closures: ResMut<RoadLaneClosures>,
) {
    if clock.is_none_or(|c| c.due == 0) || (book.works.is_empty() && closures.closed.is_empty()) {
        return;
    }
    let jobs = repairs.as_ref().map_or(&[][..], |r| r.jobs.as_slice());
    let tip_of_works = |w: &CorridorWorks| {
        let (_, site) = sites.iter().find(|(yard, _)| w.uses(**yard))?;
        site.position_m.map(|p| Vec2::from(p) / TILE_METRES_GAMEPLAY)
    };
    let front = |w: &CorridorWorks| {
        let id = w.segment_id;
        if is_lot_works(id) || !under_way(w) {
            return None;
        }
        if is_road_repair_works(id) {
            let job = jobs.iter().find(|j| j.works_id == id && !j.closing && !j.mended)?;
            let dry = roads.wait_on(&job.spans).is_none();
            return tip_of_works(w).filter(|_| dry).map(|tip| repair_front(w, job, tip));
        }
        let seg = network.segment(id).filter(|s| !s.kind.is_rail() && network.awaits_works(id))?;
        if w.slot.waits || w.slot.held() {
            return None;
        }
        let rolled = crews.as_ref().and_then(|c| c.roads.iter().find(|j| j.line == id)).map_or(0.0, |j| j.rolled);
        line_front(w, seg, rolled, tip_of_works(w))
    };
    let now: Vec<LaneClosure> = book
        .works
        .values()
        .filter_map(|w| {
            let (at, way) = front(w)?;
            let way = open_road_way(&network, at, way)?;
            Some(LaneClosure { works: w.segment_id, at_m: at * TILE_METRES_GAMEPLAY, way, half_m: HALF_STRETCH_M })
        })
        .collect();
    if closures.closed != now {
        closures.closed = now;
    }
}

#[cfg(test)]
mod tests {
    use super::super::road_repair::RepairSpan;
    use super::super::road_tip::move_road_tips_system;
    use super::*;
    use crate::construction::way_in::ground_jobs::road_crews::RoadJob;
    use crate::infrastructure::RoadTier;
    use crate::strategic::BuildSiteTile;
    use crate::systems::water::FloodRouteBlockBook;

    const REPAIR: u32 = 1 << 30;

    fn road(net: &mut CorridorNetwork, tier: RoadTier, from: u32, to: u32) -> u32 {
        let t = |x| BuildSiteTile { x, z: 5 };
        net.add_segment(CorridorKind::Road { tier, lanes: 2 }, t(from), t(to)).expect("road")
    }

    fn app(net: CorridorNetwork, book: CorridorWorksBook, jobs: Vec<RoadRepairJob>) -> App {
        let mut app = App::new();
        for w in book.works.values() {
            app.world_mut().spawn((
                CorridorWorksSite { owner: w.owner, anchor: w.yard },
                LogisticsOrderSite { role: SiteRole::Construction, ..default() },
            ));
        }
        app.insert_resource(net)
            .insert_resource(book)
            .insert_resource(RoadRepairQueue { jobs })
            .insert_resource(SimStepClock { due: 1, ..default() })
            .init_resource::<GroundJobBook>()
            .init_resource::<FloodRouteBlockBook>()
            .init_resource::<RoadLaneClosures>()
            .add_systems(Update, (move_road_tips_system, publish_lane_closures_system).chain());
        app
    }

    fn closed(app: &mut App) -> Vec<LaneClosure> {
        app.update();
        app.world().resource::<RoadLaneClosures>().closed.clone()
    }

    fn works(app: &mut App, change: impl FnOnce(&mut CorridorWorks)) {
        change(app.world_mut().resource_mut::<CorridorWorksBook>().works.values_mut().next().expect("works"));
    }

    /// Where the trucks of the one works site are sent (m).
    fn tip(app: &mut App) -> Vec2 {
        let mut sites = app.world_mut().query::<&LogisticsOrderSite>();
        let at = sites.single(app.world()).expect("one site").position_m;
        Vec2::from(at.expect("placed"))
    }

    /// Paving of the road x 10 to 50, or of new ground when there is no road.
    fn paving(over_a_road: bool) -> (App, u32) {
        let mut net = CorridorNetwork::default();
        if over_a_road {
            road(&mut net, RoadTier::Gravel, 10, 50);
        }
        let id = road(&mut net, RoadTier::Paved, 10, 50);
        net.mark_charged(id, 0);
        let mut book = super::super::yard_slots::tests::book(&[(id, 30.5)]);
        let w = book.works.get_mut(&id).expect("line");
        (w.slot.waits, w.slot.tips, w.last_source) = (false, true, Some(SiteId(1)));
        (app(net, book, Vec::new()), id)
    }

    fn crew(app: &mut App, job: RoadJob) {
        app.world_mut().resource_mut::<GroundJobBook>().roads = vec![job];
    }

    #[test]
    fn a_road_being_paved_closes_one_lane_where_the_work_is() {
        let (mut app, id) = paving(true);
        let first = closed(&mut app);
        assert_eq!(first.len(), 1, "one lane, at one place");
        assert_eq!((first[0].works, first[0].way), (id, Vec2::X));
        assert_eq!(first[0].at_m, tip(&mut app), "its trucks stand there");
        crew(&mut app, RoadJob { line: id, laid: 0.5, ..default() });
        let half = closed(&mut app);
        assert_eq!((half.len(), half[0].at_m), (1, tip(&mut app)));
        assert!(half[0].at_m.x > first[0].at_m.x + 2.0 * HALF_STRETCH_M, "it moved along: {half:?}");
        // All the material is there: the place being rolled is closed until the road is done.
        works(&mut app, |w| w.closed = true);
        crew(&mut app, RoadJob { line: id, laid: 1.0, rolled: 0.2, ..default() });
        let rolled = closed(&mut app);
        assert!(rolled.len() == 1 && rolled[0].at_m.x < half[0].at_m.x, "{rolled:?}");
        app.world_mut().resource_mut::<CorridorNetwork>().finish_works(id);
        assert!(closed(&mut app).is_empty(), "open again");
    }

    #[test]
    fn a_new_road_and_work_nobody_has_material_for_close_nothing() {
        assert!(closed(&mut paving(false).0).is_empty(), "nobody drives there yet");
        let (mut app, _) = paving(true);
        works(&mut app, |w| w.last_source = None);
        assert!(closed(&mut app).is_empty());
    }

    #[test]
    fn paving_that_is_paused_stopped_or_removed_opens_its_lane() {
        let (mut app, _) = paving(true);
        assert_eq!(closed(&mut app).len(), 1);
        works(&mut app, |w| w.slot.paused = true);
        assert!(closed(&mut app).is_empty(), "paused");
        works(&mut app, |w| w.slot.paused = false);
        assert_eq!(closed(&mut app).len(), 1, "it goes on");
        works(&mut app, |w| w.slot.stopping = true);
        assert!(closed(&mut app).is_empty(), "stopped");
        works(&mut app, |w| w.slot.stopping = false);
        assert_eq!(closed(&mut app).len(), 1);
        app.world_mut().resource_mut::<CorridorWorksBook>().works.clear();
        assert!(closed(&mut app).is_empty(), "removed");
    }

    /// A road x 10 to 50 whose third stretch has this much `damage`, supplied from the west.
    fn repair(damage: f32) -> (App, [Vec2; 3]) {
        let mut net = CorridorNetwork::default();
        let id = road(&mut net, RoadTier::Gravel, 10, 50);
        let nodes = net.segment(id).expect("road").nodes.clone();
        let (a, b) = (nodes[2], nodes[3]);
        let span = RepairSpan { a: [a.x, a.z], b: [b.x, b.z], damage };
        let job = RoadRepairJob {
            works_id: REPAIR,
            owner_slot: 0,
            at: span,
            spans: vec![span],
            priced: true,
            bank: centre(nodes[1]),
            other_bank: Some(centre(nodes[4])),
            bill: vec![WorksMaterial { cargo: "Gravel".into(), needed: 100.0, delivered: 0.0 }],
            mended: false,
            closing: false,
        };
        let mut row = job.works_row().expect("priced");
        row.last_source = Some(SiteId(1));
        let mut book = CorridorWorksBook::default();
        book.works.insert(REPAIR, row);
        (app(net, book, vec![job]), [nodes[1], a, b].map(|n| centre(n) * TILE_METRES_GAMEPLAY))
    }

    #[test]
    fn the_trucks_of_a_repair_tip_on_the_lane_it_closes() {
        let (mut app, [_, a, b]) = repair(0.5);
        let mut last = a.x;
        for delivered in [0.0, 60.0] {
            works(&mut app, |w| w.bill[0].delivered = delivered);
            let now = closed(&mut app);
            assert_eq!((now.len(), now[0].way, now[0].at_m), (1, Vec2::X, tip(&mut app)));
            assert!(now[0].at_m.x > last && now[0].at_m.x < b.x, "on the broken stretch, further on: {now:?}");
            last = now[0].at_m.x;
        }
        // Nobody drives onto a washed-out road: they tip before it.
        let (mut app, [bank, ..]) = repair(0.9);
        let now = closed(&mut app);
        assert_eq!((now.len(), now[0].way, now[0].at_m), (1, Vec2::X, bank));
        assert_eq!(tip(&mut app), bank);
    }

    #[test]
    fn a_repair_that_waits_ends_or_is_called_off_opens_its_lane() {
        let (mut app, [bank, a, _]) = repair(0.5);
        assert_eq!(closed(&mut app).len(), 1);
        let wet = (a / TILE_METRES_GAMEPLAY).floor().as_ivec2();
        app.world_mut().resource_mut::<FloodRouteBlockBook>().blocked.insert(format!("t{}_{}", wet.x, wet.y));
        assert!(closed(&mut app).is_empty(), "under water");
        assert_eq!(tip(&mut app), bank, "its trucks tip on dry road");
        app.world_mut().resource_mut::<FloodRouteBlockBook>().blocked.clear();
        assert_eq!(closed(&mut app).len(), 1);
        app.world_mut().resource_mut::<RoadRepairQueue>().jobs[0].closing = true;
        assert!(closed(&mut app).is_empty(), "called off");
        app.world_mut().resource_mut::<RoadRepairQueue>().jobs[0].closing = false;
        works(&mut app, |w| w.closed = true);
        assert!(closed(&mut app).is_empty(), "all its material is there");
        works(&mut app, |w| w.closed = false);
        assert_eq!(closed(&mut app).len(), 1);
        app.world_mut().resource_mut::<RoadRepairQueue>().jobs.clear();
        app.world_mut().resource_mut::<CorridorWorksBook>().works.clear();
        assert!(closed(&mut app).is_empty(), "gone");
    }
}
