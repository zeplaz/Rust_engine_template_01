//! Where a new road's trucks tip: at the end of the part that has been laid, which moves along the
//! line as it is built. A line starts where it joins a road already open, and one that only joins
//! lines still being built waits for them, so trucks always drive over finished ground.
//!
//! Trucks cannot drive on track or over a deck that is not there yet: a railway is served at one
//! place beside it, and a line with a bridge no farther than its near bank.
//!
//! A repair's trucks tip on the broken road itself, and before it where it is washed out.

use super::road_repair::{RoadDamageRead, RoadRepairJob};
use super::*;
use super::yard_slots::RoadDepot;
use crate::economy::logistics::road_condition::WASHED_OUT_DAMAGE;
use crate::infrastructure::RoadTier;

/// The place trucks tip moves on in steps of this many tiles: every step plans their routes anew.
const TIP_STEP_TILES: f32 = 2.0;
/// Clear of the crossing the line starts from and of its far end (tiles).
const TIP_CLEAR_TILES: f32 = 1.0;
/// A line's end this near another line (tiles) joins it.
const JOINED_TILES: f32 = 0.75;
/// A depot keeps material ready for this much road (m), gravel or paved.
const STOCK_FOR_ROAD_M: f32 = 400.0;

/// Distance of `p` along `pts`, at the place nearest to it.
#[must_use]
pub(super) fn along_line(pts: &[Vec2], p: Vec2) -> f32 {
    let (mut before, mut best) = (0.0, (f32::INFINITY, 0.0));
    for w in pts.windows(2) {
        let d = w[1] - w[0];
        let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let away = p.distance(w[0] + d * t);
        if away < best.0 {
            best = (away, before + d.length() * t);
        }
        before += d.length();
    }
    best.1
}

fn point_along(pts: &[Vec2], mut left: f32) -> Vec2 {
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        if left <= len && len > 0.0 {
            return w[0].lerp(w[1], left / len);
        }
        left -= len;
    }
    pts.last().copied().unwrap_or_default()
}

fn length(pts: &[Vec2]) -> f32 {
    pts.windows(2).map(|p| p[0].distance(p[1])).sum()
}

/// Distance of `p` from the stretch `a`-`b`.
pub(super) fn off_stretch(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
}

/// The points of a line from where it is started.
pub(super) fn built_points(w: &CorridorWorks, seg: &CorridorSegment) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = seg.nodes.iter().copied().map(centre).collect();
    if w.slot.backwards {
        pts.reverse();
    }
    pts
}

/// The place `share` of the way along `pts`, in steps, clear of both ends and not past `last`.
pub(super) fn stepped_along(pts: &[Vec2], share: f32, last: f32) -> Vec2 {
    let len = length(pts);
    let last = last.min((len - TIP_CLEAR_TILES).max(len * 0.5));
    let step = (share.clamp(0.0, 1.0) * len / TIP_STEP_TILES).floor() * TIP_STEP_TILES;
    point_along(pts, step.max(TIP_CLEAR_TILES).min(last))
}

/// The points of a repair's broken run from the side its material comes from (`yard`), and how far
/// along them (tiles) the first washed-out stretch begins.
pub(super) fn run_from_yard(job: &RoadRepairJob, yard: Vec2) -> (Vec<Vec2>, f32) {
    let ends = job.spans.iter().map(|s| (s.ends(), s.damage >= WASHED_OUT_DAMAGE));
    let mut run: Vec<(Vec2, Vec2, bool)> = ends.map(|((a, b), broken)| (centre(a), centre(b), broken)).collect();
    let (Some(first), Some(last)) = (run.first(), run.last()) else { return (Vec::new(), 0.0) };
    if last.1.distance(yard) < first.0.distance(yard) {
        run.reverse();
        for s in &mut run {
            *s = (s.1, s.0, s.2);
        }
    }
    let sound = run.iter().take_while(|s| !s.2).map(|s| s.0.distance(s.1)).sum();
    let pts = run.first().map(|s| s.0).into_iter().chain(run.iter().map(|s| s.1)).collect();
    (pts, sound)
}

/// Where trucks tip for the repair `job` with the works row `w`; `dry`: crews can work on the road.
fn repair_tip(w: &CorridorWorks, job: &RoadRepairJob, dry: bool) -> Vec2 {
    let (pts, sound) = run_from_yard(job, w.yard);
    let last = sound - TIP_CLEAR_TILES;
    if !dry || last < TIP_CLEAR_TILES {
        return w.yard;
    }
    stepped_along(&pts, w.delivered_ratio(), last)
}

/// Where trucks tip for `w` once `laid` (share) of it has its material.
#[must_use]
pub(super) fn tip_of(w: &CorridorWorks, seg: &CorridorSegment, laid: f32) -> Vec2 {
    if seg.kind.is_rail() {
        return w.mid;
    }
    let pts = built_points(w, seg);
    let mut last = f32::INFINITY;
    if let Some(far) = w.other_bank {
        let near = along_line(&pts, w.mid);
        if near >= along_line(&pts, far) {
            return w.mid;
        }
        last = near;
    }
    stepped_along(&pts, laid, last)
}

fn joins(a: &CorridorSegment, b: &CorridorSegment) -> bool {
    a.kind.is_rail() == b.kind.is_rail() && (end_on(a.head(), b) || end_on(a.tail(), b) || end_on(b.head(), a) || end_on(b.tail(), a))
}

fn end_on(end: crate::strategic::BuildSiteTile, line: &CorridorSegment) -> bool {
    let p = centre(end);
    line.spans().any(|(a, b)| {
        let (a, d) = (centre(a), centre(b) - centre(a));
        p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)) <= JOINED_TILES
    })
}

/// Whether `end` of the unfinished line `seg` lies on a road that is open.
pub(super) fn meets_open_road(
    end: crate::strategic::BuildSiteTile,
    seg: &CorridorSegment,
    works: &BTreeMap<u32, CorridorWorks>,
    network: &CorridorNetwork,
) -> bool {
    let being_built = |id: u32| network.awaits_works(id) && works.get(&id).is_none_or(|w| !w.closed);
    network.segments.iter().any(|s| s.id != seg.id && s.kind.is_rail() == seg.kind.is_rail() && !being_built(s.id) && end_on(end, s))
}

/// Waiting lines that can be started now, with whether they are built from their last point.
pub(super) fn lines_to_start(works: &BTreeMap<u32, CorridorWorks>, network: &CorridorNetwork) -> Vec<(u32, bool)> {
    let mut waiting: Vec<&CorridorWorks> = works.values().filter(|w| w.slot.waits && !w.closed).collect();
    waiting.sort_by_key(|w| (w.slot.turn, w.segment_id));
    if waiting.is_empty() {
        return Vec::new();
    }
    let being_built = |id: u32| network.awaits_works(id) && works.get(&id).is_none_or(|w| !w.closed);
    let (building, open): (Vec<_>, Vec<_>) = network.segments.iter().partition(|s| being_built(s.id));
    let mut out = Vec::new();
    // Lines that hang together but touch no open road start with the one drawn first.
    let mut settled: BTreeSet<u32> = BTreeSet::new();
    for w in waiting {
        let Some(seg) = network.segment(w.segment_id) else { continue };
        let rail = seg.kind.is_rail();
        let meets = |end| open.iter().any(|s| s.id != seg.id && s.kind.is_rail() == rail && end_on(end, s));
        let (head, tail) = (meets(seg.head()), meets(seg.tail()));
        if head || tail {
            out.push((w.segment_id, !head));
            settled.insert(w.segment_id);
            continue;
        }
        if settled.contains(&w.segment_id) {
            continue;
        }
        let (mut group, mut next) = (vec![seg], 0);
        while let Some(from) = group.get(next).copied() {
            next += 1;
            for s in building.iter().filter(|s| joins(from, s)) {
                if !group.iter().any(|g| g.id == s.id) {
                    group.push(s);
                }
            }
        }
        let started = |s: &&CorridorSegment| works.get(&s.id).is_some_and(|w| !w.slot.waits);
        let reaches_a_road = group.iter().any(|s| open.iter().any(|o| o.id != s.id && joins(s, o)));
        if !reaches_a_road && !group.iter().any(|s| started(&s)) {
            out.push((w.segment_id, false));
        }
        settled.extend(group.iter().map(|s| s.id));
    }
    out
}

/// Moves each tipping place to the end of what has been laid or repaired.
pub fn move_road_tips_system(
    book: Res<CorridorWorksBook>,
    crews: Option<Res<GroundJobBook>>,
    network: Res<CorridorNetwork>,
    repairs: Option<Res<RoadRepairQueue>>,
    roads: RoadDamageRead,
    mut sites: Query<(&CorridorWorksSite, &mut LogisticsOrderSite)>,
) {
    let jobs = repairs.as_ref().map_or(&[][..], |r| r.jobs.as_slice());
    let news = book.is_changed() || crews.as_ref().is_some_and(|c| c.is_changed());
    // Water comes back over a road under repair without news from the works.
    if !news && jobs.is_empty() {
        return;
    }
    for (site, mut order) in &mut sites {
        let Some(w) = book.open_at(*site).find(|w| w.slot.tips || is_road_repair_works(w.segment_id)) else { continue };
        let tip = if let Some(job) = jobs.iter().find(|j| j.works_id == w.segment_id) {
            repair_tip(w, job, roads.wait_on(&job.spans).is_none())
        } else {
            let (Some(crews), Some(seg)) = (crews.as_ref(), network.segment(w.segment_id)) else { continue };
            let laid = crews.roads.iter().find(|j| j.line == w.segment_id).map_or(0.0, |j| j.laid);
            tip_of(w, seg, laid)
        };
        let at = (tip * TILE_METRES_GAMEPLAY).to_array();
        if order.position_m != Some(at) {
            order.position_m = Some(at);
        }
    }
}

/// Fills road depots with road material while trucks have nothing better to do.
pub fn stock_road_depots_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    depots: Query<(&LogisticsOrderSiteId, &LogisticsOrderSite, &RoadDepot)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else { return };
    // Once for every new snapshot, which then holds what was asked for the last time.
    if clock.due == 0 || !snapshot.is_changed() {
        return;
    }
    let ids: Vec<SiteId> = depots.iter().map(|(id, ..)| id.0).collect();
    for (id, order, depot) in &depots {
        for run in depot_runs(order.owner, depot.at, id.0, &snapshot.0, &ids) {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CreateOneOffRun {
                owner: order.owner,
                source: run.source,
                sink: id.0,
                cargo: CargoKind::new(run.cargo),
                quantity: run.quantity,
                priority: Priority::Low,
                vehicle_cap: None,
            }));
        }
    }
}

/// What a depot still wants of the materials gravel and paved roads are made of. One depot never
/// takes from another.
fn depot_runs(owner: OwnerId, at: Vec2, site: SiteId, snap: &LogisticsOrdersSnapshot, depots: &[SiteId]) -> Vec<WorksRun> {
    if snap.site(site).is_none() {
        return Vec::new();
    }
    let mut wanted: BTreeMap<&str, f32> = BTreeMap::new();
    for (cargo, per_m) in [RoadTier::Gravel, RoadTier::Paved].iter().flat_map(|t| &t.spec().materials_per_m) {
        let units = wanted.entry(cargo).or_default();
        *units = units.max((per_m * STOCK_FOR_ROAD_M).ceil());
    }
    // Topped up in loads worth a trip.
    let bill: Vec<WorksMaterial> = wanted
        .into_iter()
        .map(|(c, needed)| WorksMaterial { cargo: c.to_owned(), needed, delivered: on_hand(snap, site, c) as f32 })
        .filter(|m| m.delivered <= m.needed * 0.5)
        .collect();
    plan_works_runs_for(owner, at, &bill, site, snap, depots, &HashMap::new())
}

#[cfg(test)]
mod tests {
    use super::super::yard_slots::tests::book;
    use super::*;
    use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};
    use crate::strategic::BuildSiteTile;

    fn net(lines: &[(i32, i32, bool)]) -> (CorridorNetwork, Vec<u32>) {
        let mut network = CorridorNetwork::default();
        let ids = lines
            .iter()
            .map(|&(a, b, new)| {
                let kind = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
                let at = |x: i32| BuildSiteTile { x: x as u32, z: 5 };
                let id = network.add_segment(kind, at(a), at(b)).expect("line");
                if new {
                    network.mark_charged(id, 0);
                }
                id
            })
            .collect();
        (network, ids)
    }

    fn waiting(ids: &[u32]) -> BTreeMap<u32, CorridorWorks> {
        book(&ids.iter().map(|id| (*id, 0.5)).collect::<Vec<_>>()).works
    }

    #[test]
    fn a_road_grows_from_the_end_that_joins_an_open_road() {
        let (network, ids) = net(&[(50, 80, false), (10, 50, true)]);
        assert_eq!(lines_to_start(&waiting(&ids[1..]), &network), [(ids[1], true)]);
        let (network, ids) = net(&[(1, 10, false), (10, 50, true)]);
        assert_eq!(lines_to_start(&waiting(&ids[1..]), &network), [(ids[1], false)]);
    }

    #[test]
    fn a_stretch_waits_for_the_one_that_leads_to_it() {
        let (network, ids) = net(&[(50, 80, false), (10, 30, true), (30, 50, true)]);
        let mut works = waiting(&ids[1..]);
        assert_eq!(lines_to_start(&works, &network), [(ids[2], true)], "the one at the road first");
        works.get_mut(&ids[2]).expect("line").slot.waits = false;
        assert!(lines_to_start(&works, &network).is_empty());
        works.get_mut(&ids[2]).expect("line").closed = true;
        assert_eq!(lines_to_start(&works, &network), [(ids[1], true)], "it has all its material");
        // Far from any road the first one drawn goes first.
        let (network, ids) = net(&[(10, 30, true), (30, 50, true)]);
        assert_eq!(lines_to_start(&waiting(&ids), &network), [(ids[0], false)]);
    }

    #[test]
    fn trucks_tip_where_the_road_ends_and_never_past_a_missing_bridge() {
        let (network, ids) = net(&[(10, 50, true)]);
        let mut w = waiting(&ids).remove(&ids[0]).expect("line");
        let seg = network.segment(ids[0]).expect("line");
        let at = |w: &CorridorWorks, laid| tip_of(w, seg, laid).x;
        assert_eq!([0.0, 0.5, 1.0].map(|laid| at(&w, laid)), [11.5, 30.5, 49.5]);
        w.slot.backwards = true;
        assert_eq!([0.0, 0.5, 1.0].map(|laid| at(&w, laid)), [49.5, 30.5, 11.5]);
        w.slot.backwards = false;
        (w.mid, w.other_bank) = (Vec2::new(24.5, 5.5), Some(Vec2::new(40.5, 5.5)));
        assert_eq!([0.2, 1.0].map(|laid| at(&w, laid)), [18.5, 24.5]);
        // Only the far bank can be reached: it stays there.
        (w.mid, w.other_bank) = (Vec2::new(40.5, 5.5), Some(Vec2::new(24.5, 5.5)));
        assert_eq!(at(&w, 0.5), 40.5);
    }

    #[test]
    fn a_depot_fills_up_from_other_stock_but_not_from_another_depot() {
        let depot = |id: u32, units: u32| SiteRow {
            priority: 8,
            id: SiteId(id),
            name: String::new(),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            world_xz: [0.0; 2],
            tile: [0; 2],
            stock: vec![StockRow { cargo: "Gravel".into(), unit: "t", on_hand: units, reserved_out: 0, inbound: 0 }],
        };
        let run = |sites: Vec<SiteRow>| {
            let snap = LogisticsOrdersSnapshot { sites, ..Default::default() };
            depot_runs(OwnerId::PLAYER, Vec2::ZERO, SiteId(1), &snap, &[SiteId(1), SiteId(2)])
        };
        assert!(run(vec![depot(1, 0), depot(2, 900)]).is_empty());
        let runs = run(vec![depot(1, 20), depot(2, 900), depot(3, 900)]);
        assert_eq!(runs, [WorksRun { source: SiteId(3), cargo: "Gravel".into(), quantity: 300 }]);
        assert!(run(vec![depot(1, 200), depot(3, 900)]).is_empty(), "not worth a trip");
    }
}
