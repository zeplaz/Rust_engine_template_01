//! Several depots on one road. A helper brings an equal part of what is still missing from its own
//! stock, so trucks of both load at once. Where the road's far end meets an open road, the part that
//! has no material yet is split in two instead: the helper builds its half from that end and the two
//! meet. Each half is then a road of its own on the list, with one bill, so it can be moved, paused
//! or stopped like any other.

use super::*;
use super::road_tip::meets_open_road;

/// Depots that may help the one that builds a road.
pub const MAX_HELPERS: usize = 2;
/// Half of what is left must be at least this long (tiles) to be worth a second end.
const SHORTEST_HALF_TILES: f32 = 4.0;
/// Stock counts as the helper's own this near its yard (m).
const OWN_STOCK_M: f32 = 120.0;

impl CorridorWorksBook {
    /// The depot at `at` helps with line `id`, which another depot builds.
    pub(super) fn add_helper(&mut self, id: u32, owner: OwnerId, at: Vec2) -> bool {
        let Some(depot) = self.depots.iter().find(|d| d.owner == owner && d.at == at).copied() else { return false };
        let Some(w) = self.works.get_mut(&id).filter(|w| w.owner == owner && !w.closed && w.shares_its_yard()) else { return false };
        let slot = &mut w.slot;
        let taken = slot.depot == Some(at) || slot.at_depot || slot.stopping || slot.helpers.contains(&at);
        if taken || slot.helpers.len() >= MAX_HELPERS || !depot.can_build(w) {
            return false;
        }
        if w.slot.depot.is_none() {
            // Nobody to help: it is simply this depot's road.
            (w.slot.depot, w.slot.by_hand, w.slot.recall) = (Some(at), true, true);
            return true;
        }
        w.slot.helpers.push(at);
        // Loads nobody has fetched yet are asked for again, shared out.
        w.slot.recall = true;
        true
    }

    pub(super) fn drop_helper(&mut self, id: u32, owner: OwnerId, at: Vec2) -> bool {
        let Some(w) = self.works.get_mut(&id).filter(|w| w.owner == owner && w.slot.helpers.contains(&at)) else { return false };
        w.slot.helpers.retain(|h| *h != at);
        w.slot.recall = true;
        true
    }

    /// Unfinished lines the depot at `at` helps with.
    pub fn helped_by(&self, owner: OwnerId, at: Vec2) -> impl Iterator<Item = &CorridorWorks> {
        self.works.values().filter(move |w| w.owner == owner && !w.closed && w.slot.helpers.contains(&at))
    }

    /// Helpers whose depot is gone help no more.
    pub(super) fn drop_lost_helpers(&mut self) -> bool {
        let Self { works, depots, .. } = self;
        let mut changed = false;
        for w in works.values_mut().filter(|w| !w.slot.helpers.is_empty()) {
            let before = w.slot.helpers.len();
            let (owner, main) = (w.owner, w.slot.depot);
            w.slot.helpers.retain(|h| Some(*h) != main && depots.iter().any(|d| d.owner == owner && d.at == *h));
            if w.slot.helpers.len() != before {
                w.slot.recall = true;
                changed = true;
            }
        }
        changed
    }
}

/// Runs that bring each helper's equal part of what `bill` still lacks, from the helper's own stock.
/// The depot itself asks for the rest afterwards.
pub(super) fn helper_runs(
    owner: OwnerId,
    helpers: &[Vec2],
    bill: &[WorksMaterial],
    site: SiteId,
    pass: &WorksSupplyPass<'_, '_>,
) -> Vec<WorksRun> {
    let mut runs: Vec<WorksRun> = Vec::new();
    for (k, helper) in helpers.iter().enumerate() {
        let parts = (helpers.len() - k + 1) as u32;
        for run in plan_works_runs_for(owner, *helper, bill, site, pass.snap, pass.works_sites, pass.asked) {
            let own = pass.snap.site(run.source).is_some_and(|s| Vec2::from(s.world_xz).distance(*helper * TILE_METRES_GAMEPLAY) <= OWN_STOCK_M);
            let before: u32 = runs.iter().filter(|r| r.cargo == run.cargo).map(|r| r.quantity).sum();
            let quantity = run.quantity.saturating_sub(before).div_ceil(parts);
            if own && quantity > 0 {
                runs.push(WorksRun { quantity, ..run });
            }
        }
    }
    runs
}

/// Where to split a line for its helper: the node nearest the middle of the part without material,
/// counted from the first node.
fn split_at(w: &CorridorWorks, seg: &CorridorSegment) -> Option<usize> {
    let has = w
        .bill
        .iter()
        .filter(|m| m.needed > 0.0 && !is_local_works_cargo(&m.cargo))
        .map(|m| m.delivered / m.needed)
        .fold(0.0, f32::max);
    let total = line_length_m(seg) / TILE_METRES_GAMEPLAY;
    let half = total * (1.0 - has) * 0.5;
    if half < SHORTEST_HALF_TILES {
        return None;
    }
    let want = if w.slot.backwards { half } else { total - half };
    let mut along = 0.0;
    let mut best: Option<(f32, usize)> = None;
    for (i, (a, b)) in seg.spans().enumerate().take(seg.nodes.len().saturating_sub(2)) {
        along += centre(a).distance(centre(b));
        // The part that stays must still cover what it has material for.
        let stays = if w.slot.backwards { total - along } else { along } / total;
        let off = (along - want).abs();
        if stays >= has && best.is_none_or(|(d, _)| off < d) {
            best = Some((off, i + 1));
        }
    }
    best.map(|(_, i)| i)
}

/// Gives a helper the far half of a road whose other end meets an open road.
pub fn split_shared_roads_system(
    mut book: ResMut<CorridorWorksBook>,
    mut network: ResMut<CorridorNetwork>,
    bridges: Res<BridgeBook>,
    clock: Option<Res<SimStepClock>>,
) {
    let shared: Vec<u32> = book
        .works
        .values()
        .filter(|w| !w.slot.helpers.is_empty() && !w.slot.waits && w.slot.tips && !w.closed && !w.slot.held() && w.other_bank.is_none())
        .map(|w| w.segment_id)
        .collect();
    if shared.is_empty() || clock.is_none_or(|c| c.due == 0) {
        return;
    }
    for id in shared {
        let w = &book.works[&id];
        let Some(seg) = network.segment(id).filter(|s| !s.kind.is_rail()) else { continue };
        let far_end = if w.slot.backwards { seg.head() } else { seg.tail() };
        let deck = bridges.bridges.iter().any(|b| b.segment_id == id);
        if deck || !meets_open_road(far_end, seg, &book.works, &network) {
            continue;
        }
        let Some(node) = split_at(w, seg) else { continue };
        let Some(new) = network.split_unfinished(id, node, w.slot.backwards) else { continue };
        let (Some(near), Some(far)) = (network.segment(id), network.segment(new)) else { continue };
        let (near_m, far_m) = (line_length_m(near), line_length_m(far));
        let nodes = &far.nodes;
        let mid = centre(nodes[nodes.len() / 2]);
        let near_mid = centre(near.nodes[near.nodes.len() / 2]);
        let Some(w) = book.works.get_mut(&id) else { continue };
        let mut half = w.clone();
        let helper = w.slot.helpers.remove(0);
        for (stays, goes) in w.bill.iter_mut().zip(&mut half.bill) {
            goes.needed = stays.needed * far_m / (near_m + far_m);
            goes.delivered = 0.0;
            stays.needed -= goes.needed;
        }
        (w.length_m, w.mid, w.slot.recall) = (near_m, near_mid, true);
        (half.segment_id, half.length_m, half.mid, half.yard) = (new, far_m, mid, mid);
        (half.site, half.last_source) = (None, None);
        half.slot = YardSlot { waits: true, turn: w.slot.turn, depot: Some(helper), by_hand: true, ..default() };
        book.works.insert(new, half);
        book.revision = book.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::yard_reach::{apply_yard_search_commands_system, YardSearchChange, YardSearchCommand};
    use crate::economy::logistics::orders::road_depot::DepotSize;
    use crate::infrastructure::RoadTier;
    use crate::strategic::BuildSiteTile;

    const ME: OwnerId = OwnerId::PLAYER;
    const MAIN: Vec2 = Vec2::new(0.5, 5.5);
    const HELPER: Vec2 = Vec2::new(40.5, 5.5);

    /// A road 40 tiles long that starts on an open road, and ends on one too when `far_open`.
    fn world(far_open: bool, delivered: f32) -> (App, u32) {
        let mut net = CorridorNetwork::default();
        let kind = || CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let t = |x, z| BuildSiteTile { x, z };
        net.add_segment(kind(), t(0, 0), t(0, 20)).expect("road");
        if far_open {
            net.add_segment(kind(), t(40, 0), t(40, 20)).expect("road");
        }
        let id = net.add_segment(kind(), t(0, 10), t(40, 10)).expect("road");
        net.mark_charged(id, 0);
        let mut book = super::super::yard_slots::tests::book(&[(id, 20.5)]);
        for at in [MAIN, HELPER] {
            book.depots.push(DepotSpot { owner: ME, at, size: DepotSize::Large });
        }
        let w = book.works.get_mut(&id).expect("line");
        (w.slot.waits, w.slot.tips, w.slot.depot, w.bill[0].delivered) = (false, true, Some(MAIN), delivered);
        let mut app = App::new();
        app.insert_resource(book)
            .insert_resource(net)
            .init_resource::<BridgeBook>()
            .insert_resource(SimStepClock { due: 1, ..default() })
            .add_message::<YardSearchCommand>()
            .add_systems(Update, (apply_yard_search_commands_system, split_shared_roads_system).chain());
        (app, id)
    }

    fn ask(app: &mut App, change: YardSearchChange) {
        app.world_mut().write_message(YardSearchCommand { owner: ME, at: HELPER, change });
        app.update();
    }

    #[test]
    fn a_helper_at_the_far_end_builds_its_half_and_the_two_meet() {
        let (mut app, id) = world(true, 20.0);
        ask(&mut app, YardSearchChange::Help(id));
        let (book, net) = (app.world().resource::<CorridorWorksBook>(), app.world().resource::<CorridorNetwork>());
        assert_eq!(book.works.len(), 2, "two roads now");
        let (near, far) = (&book.works[&id], book.works.values().find(|w| w.segment_id != id).expect("half"));
        assert_eq!((far.slot.depot, far.slot.by_hand, near.slot.depot), (Some(HELPER), true, Some(MAIN)));
        assert!((near.bill[0].needed + far.bill[0].needed - 100.0).abs() < 1e-3, "nothing is asked for twice");
        assert_eq!((near.bill[0].delivered, far.bill[0].delivered), (20.0, 0.0));
        let (a, b) = (net.segment(id).expect("near"), net.segment(far.segment_id).expect("far"));
        assert_eq!(a.tail(), b.head(), "they meet");
        assert!(net.awaits_works(far.segment_id));
        let start = super::super::road_tip::lines_to_start(&book.works, net);
        assert_eq!(start, [(far.segment_id, true)], "built from its own end");
        app.update();
        assert_eq!(app.world().resource::<CorridorWorksBook>().works.len(), 2, "split once");
    }

    #[test]
    fn a_helper_that_cannot_reach_the_far_end_brings_its_part_until_it_is_given_back() {
        let (mut app, id) = world(false, 0.0);
        ask(&mut app, YardSearchChange::Help(id));
        ask(&mut app, YardSearchChange::Help(id));
        let slot = |app: &App| app.world().resource::<CorridorWorksBook>().works[&id].slot.clone();
        assert_eq!((slot(&app).helpers, slot(&app).depot), (vec![HELPER], Some(MAIN)));
        assert_eq!(app.world().resource::<CorridorWorksBook>().helped_by(ME, HELPER).count(), 1);
        ask(&mut app, YardSearchChange::StopHelping(id));
        assert!(slot(&app).helpers.is_empty() && slot(&app).recall);
    }

    #[test]
    fn helpers_and_depot_share_what_is_missing_from_their_own_stock() {
        let site = |id: u32, at: Vec2, gravel: u32| {
            let mut s = super::super::tests::site(id, at.x * TILE_METRES_GAMEPLAY, gravel);
            s.world_xz = (at * TILE_METRES_GAMEPLAY).into();
            s
        };
        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, MAIN, 500), site(2, HELPER, 500)], ..default() };
        let bill = [WorksMaterial { cargo: "Gravel".into(), needed: 100.0, delivered: 20.0 }];
        let share = |helper: Vec2| {
            let mut world = World::new();
            world.init_resource::<Messages<LogisticsOrderRequest>>();
            let mut state = bevy::ecs::system::SystemState::<MessageWriter<LogisticsOrderRequest>>::new(&mut world);
            let mut asked = HashMap::new();
            let mut requests = state.get_mut(&mut world).expect("writer");
            let pass = WorksSupplyPass { snap: &snap, works_sites: &[], asked: &mut asked, requests: &mut requests };
            helper_runs(ME, &[helper], &bill, SiteId(9), &pass)
        };
        assert_eq!(share(HELPER), [WorksRun { source: SiteId(2), cargo: "Gravel".into(), quantity: 40 }]);
        assert!(share(Vec2::new(400.5, 5.5)).is_empty(), "a helper without stock of its own brings nothing");
    }
}
