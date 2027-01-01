//! Which depot builds a line. A line drawn anywhere gets a tipping place of its own ([`road_tip`]);
//! the nearest depot whose search finds it supplies it, or the one the player picked. Without a depot
//! the nearest stock does.
//!
//! Saves from before 2026-12-31 have lines that unload in a depot's own yard. They go on there; when
//! that depot is lost, loaded trucks still unload at its yard and the lines go on at a tipping place
//! ([`ClosingYard`]).

use super::*;
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::construction::way_in::ground_jobs::road_crews::RoadCrewSpeeds;

pub const ROAD_WORKS_PATH: &str = "assets/configs/construction/road_works.ron";
/// Step to another point of the same road tile, so that two yards there are told apart.
const NEXT_YARD: Vec2 = Vec2::new(1.0 / 64.0, 0.0);
/// Simulation steps a road depot has to be missing before its lines look for another yard. A load
/// brings the building back a little after its lines.
const DEPOT_GONE_STEPS: u32 = 60;

/// How depots find work and the speeds of road crews, from [`ROAD_WORKS_PATH`].
#[derive(Resource, Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RoadWorksRules {
    #[serde(default)]
    pub crews: RoadCrewSpeeds,
}

impl Default for RoadWorksRules {
    fn default() -> Self {
        Self {
            crews: RoadCrewSpeeds::BUILT_IN,
        }
    }
}

/// Reads the rules; an unreadable file gives the built-in ones and says why.
pub fn load_yard_rules(mut commands: Commands) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ROAD_WORKS_PATH);
    let read = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| ron::from_str::<RoadWorksRules>(&text).map_err(|e| e.to_string()));
    commands.insert_resource(read.unwrap_or_else(|why| {
        warn!("{ROAD_WORKS_PATH}: {why}; built-in rules used");
        RoadWorksRules::default()
    }));
}

/// A finished road depot: its yard, with its middle `at` (tile units), supplies the lines it builds.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RoadDepot {
    pub at: Vec2,
}

/// A standing road depot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepotSpot {
    pub owner: OwnerId,
    /// Middle of its yard (tile units).
    pub at: Vec2,
    pub size: DepotSize,
}

impl DepotSpot {
    /// The smallest depot builds only short roads without a bridge.
    #[must_use]
    pub fn can_build(&self, w: &CorridorWorks) -> bool {
        self.size.longest_road_m().is_none_or(|m| w.length_m <= m && w.other_bank.is_none())
    }
}

/// Who builds a line and where its material goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct YardSlot {
    /// Not started: the line that leads to it is still being built. Nothing is ordered for it.
    pub waits: bool,
    /// It unloads in a road depot's own yard (old saves).
    pub at_depot: bool,
    /// Of lines that hang together, the one with the lowest turn starts.
    pub turn: u32,
    /// Units it got at yards it no longer uses, by cargo.
    pub before: BTreeMap<String, f32>,
    /// The player gave it to its depot.
    #[serde(default)]
    pub by_hand: bool,
    /// Trucks tip at the end of the laid part.
    #[serde(default)]
    pub tips: bool,
    /// Built from its last point, which joins an open road.
    #[serde(default)]
    pub backwards: bool,
    /// The depot that builds it; without one the nearest stock supplies it.
    #[serde(default)]
    pub depot: Option<Vec2>,
    /// Depots that bring part of the material ([`road_share`]).
    #[serde(default)]
    pub helpers: Vec<Vec2>,
    /// Another depot builds it now: orders nobody has loaded are called off.
    #[serde(skip)]
    pub recall: bool,
    /// On hold: no new order, loaded trucks finish, the crew takes the next road.
    #[serde(default)]
    pub paused: bool,
    /// Stopped: what is laid stays, the rest of the material goes back.
    #[serde(default)]
    pub stopping: bool,
    /// The laid share has been booked into the road; unused stock can go back.
    #[serde(default)]
    pub stopping_kept: bool,
}

impl YardSlot {
    #[must_use]
    pub fn got_before(&self, cargo: &str) -> f32 {
        self.before.get(cargo).copied().unwrap_or(0.0)
    }

    /// Paused or stopping: crews leave it and no new load is asked for.
    #[must_use]
    pub fn held(&self) -> bool {
        self.paused || self.stopping
    }
}

/// A yard that takes no more orders and stands only until the trucks loaded for it have been.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosingYard {
    pub site: CorridorWorksSite,
    id: SiteId,
    /// Units there that lines were already credited.
    booked: BTreeMap<String, f32>,
    /// Lines that get what still arrives.
    lines: Vec<u32>,
}

impl CorridorWorksBook {
    /// The road depot nearest to `mid` whose search finds it, among those that `fits` takes.
    #[must_use]
    pub fn depot_in_reach(&self, owner: OwnerId, mid: Vec2, fits: impl Fn(&DepotSpot) -> bool) -> Option<Vec2> {
        self.depots
            .iter()
            .filter(|d| d.owner == owner && fits(d) && self.search_of(owner, d.at).finds(d.at.distance(mid)))
            .map(|d| d.at)
            .min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid)))
    }

    /// Unfinished lines that the depot at `at` builds, in the order it works them.
    pub fn built_by(&self, owner: OwnerId, at: Vec2) -> impl Iterator<Item = &CorridorWorks> {
        let mut jobs: Vec<_> = self
            .works
            .values()
            .filter(move |w| {
                let here = w.slot.depot == Some(at) || (w.slot.at_depot && w.yard == at);
                here && w.owner == owner && !w.closed && w.shares_its_yard()
            })
            .collect();
        jobs.sort_by_key(|w| (w.slot.turn, w.segment_id));
        jobs.into_iter()
    }

    /// Moves line `id` one place up or down among the jobs of the depot at `at`.
    pub(super) fn move_job(&mut self, id: u32, owner: OwnerId, at: Vec2, up: bool) -> bool {
        let mut ids: Vec<u32> = self.built_by(owner, at).map(|w| w.segment_id).collect();
        let Some(i) = ids.iter().position(|&n| n == id) else { return false };
        let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&n| n < ids.len()) };
        let Some(j) = j else { return false };
        ids.swap(i, j);
        for (turn, id) in ids.into_iter().enumerate() {
            if let Some(w) = self.works.get_mut(&id) {
                w.slot.turn = turn as u32;
            }
        }
        true
    }

    pub(super) fn hold_job(&mut self, id: u32, owner: OwnerId, at: Vec2, paused: bool) -> bool {
        let Some(w) = self.works.get_mut(&id).filter(|w| {
            w.owner == owner && !w.closed && w.shares_its_yard() && (w.slot.depot == Some(at) || (w.slot.at_depot && w.yard == at))
        }) else {
            return false;
        };
        if w.slot.stopping || w.slot.paused == paused {
            return false;
        }
        w.slot.paused = paused;
        w.slot.recall |= paused;
        true
    }

    pub(super) fn stop_job(&mut self, id: u32, owner: OwnerId, at: Vec2) -> bool {
        let Some(w) = self.works.get_mut(&id).filter(|w| {
            w.owner == owner && !w.closed && w.shares_its_yard() && (w.slot.depot == Some(at) || (w.slot.at_depot && w.yard == at))
        }) else {
            return false;
        };
        if w.slot.stopping {
            return false;
        }
        (w.slot.stopping, w.slot.paused, w.slot.recall) = (true, false, true);
        true
    }

    /// When a depot's yard moves, its jobs and the radius the player set move with it.
    pub fn remap_depot(&mut self, owner: OwnerId, from: Vec2, to: Vec2) {
        if from == to {
            return;
        }
        for d in &mut self.depots {
            if d.owner == owner && d.at == from {
                d.at = to;
            }
        }
        for r in &mut self.searches {
            if r.owner == owner && r.at == from {
                r.at = to;
            }
        }
        for w in self.works.values_mut() {
            if w.owner == owner && w.slot.depot == Some(from) {
                w.slot.depot = Some(to);
            }
            if w.owner == owner {
                w.slot.helpers.iter_mut().filter(|h| **h == from).for_each(|h| *h = to);
            }
            if w.owner == owner && w.slot.at_depot && w.yard == from {
                w.yard = to;
            }
        }
    }

    /// Starts the lines whose way is open (`ready`: line, whether it is built from its last point)
    /// and gives every line without a depot the one in reach. `true` when anything changed.
    pub(super) fn assign_lines(&mut self, ready: &[(u32, bool)]) -> bool {
        let lost: BTreeSet<u32> = self
            .works
            .values()
            .filter(|w| w.has_yard() && w.slot.at_depot && !self.is_depot(w.owner, w.yard))
            .map(|w| w.segment_id)
            .collect();
        let mut changed = !lost.is_empty();
        for id in lost {
            if let Some(w) = self.works.get(&id).filter(|w| !w.slot.waits) {
                let site = CorridorWorksSite { owner: w.owner, anchor: w.yard };
                for id in self.retire_yard(site) {
                    self.back_in_line(id);
                }
            }
        }
        changed |= self.drop_lost_helpers();
        self.searches.retain(|r| self.depots.iter().any(|d| d.owner == r.owner && d.at == r.at));
        for &(id, backwards) in ready {
            changed |= self.start_line(id, backwards);
        }
        let open: Vec<(u32, Option<Vec2>)> = self
            .works
            .values()
            .filter(|w| !w.closed && w.shares_its_yard() && !w.slot.at_depot)
            .map(|w| (w.segment_id, w.slot.depot))
            .collect();
        for (id, now) in open {
            let line = &self.works[&id];
            if now.is_some_and(|at| self.is_depot(line.owner, at)) {
                continue;
            }
            let next = self.depot_in_reach(line.owner, line.mid, |d| d.can_build(line));
            if let Some(w) = self.works.get_mut(&id).filter(|_| next != now) {
                w.slot.recall = now.is_some();
                (w.slot.depot, w.slot.by_hand) = (next, false);
                changed = true;
            }
        }
        changed
    }

    /// Gives a waiting line its tipping place.
    fn start_line(&mut self, id: u32, backwards: bool) -> bool {
        let Some(w) = self.works.get_mut(&id).filter(|w| w.slot.waits && !w.closed) else { return false };
        // Its own bank is the one it starts from.
        if let Some(far) = w.other_bank.as_mut().filter(|_| backwards && !w.slot.backwards) {
            std::mem::swap(far, &mut w.mid);
        }
        let (owner, mut at) = (w.owner, w.mid);
        // The place tells works sites apart, so no other may have it.
        let used = |book: &Self, at: Vec2| {
            book.is_closing(CorridorWorksSite { owner, anchor: at })
                || book.works.values().any(|o| o.segment_id != id && o.owner == owner && !o.slot.waits && !o.closed && o.yard == at)
        };
        while used(self, at) {
            at += NEXT_YARD;
        }
        if let Some(w) = self.works.get_mut(&id) {
            w.yard = at;
            (w.slot.waits, w.slot.tips, w.slot.at_depot, w.slot.backwards) = (false, true, false, backwards);
        }
        true
    }

    /// Behind every line that waits now.
    pub(super) fn back_in_line(&mut self, id: u32) {
        let last = self.works.values().map(|w| w.slot.turn).max().unwrap_or(0);
        if let Some(w) = self.works.get_mut(&id) {
            w.yard = w.mid;
            (w.slot.waits, w.slot.at_depot, w.slot.turn, w.slot.by_hand) = (true, false, last + 1, false);
            w.slot.depot = None;
        }
    }

    /// Takes `site` out of use: its lines keep what they got, and loaded trucks still unload there.
    /// Returns the lines, which have no works site now.
    pub(super) fn retire_yard(&mut self, site: CorridorWorksSite) -> Vec<u32> {
        let lines: Vec<u32> = self.works.values().filter(|w| w.uses(site) && w.shares_its_yard()).map(|w| w.segment_id).collect();
        let id = lines.iter().find_map(|l| self.works[l].site);
        let mut booked = id.and_then(|id| self.used.get(&id)).cloned().unwrap_or_default();
        for line in &lines {
            let Some(w) = self.works.get_mut(line) else { continue };
            for m in w.bill.iter().filter(|m| !is_local_works_cargo(&m.cargo)) {
                *booked.entry(m.cargo.clone()).or_default() += m.delivered - w.slot.got_before(&m.cargo);
                w.slot.before.insert(m.cargo.clone(), m.delivered);
            }
            w.site = None;
        }
        self.restored_yards.retain(|y| y.site != site);
        if let Some(id) = id {
            self.closing.push(ClosingYard { site, id, booked, lines: lines.clone() });
        }
        lines
    }

    #[must_use]
    pub fn is_closing(&self, site: CorridorWorksSite) -> bool {
        self.closing.iter().any(|c| c.site == site)
    }
}

/// Keeps the list of standing road depots, starts lines whose way is open and finds each its depot.
pub fn assign_works_yards_system(
    mut book: ResMut<CorridorWorksBook>,
    depots: Query<(&LogisticsOrderSite, &RoadDepot, Option<&DepotSize>)>,
    clock: Option<Res<SimStepClock>>,
    network: Res<CorridorNetwork>,
    mut missing: Local<u32>,
) {
    let mut now: Vec<DepotSpot> = depots.iter().map(|(s, d, size)| DepotSpot { owner: s.owner, at: d.at, size: size.copied().unwrap_or_default() }).collect();
    let gone = book.depots.iter().any(|d| !now.iter().any(|n| n.owner == d.owner && n.at == d.at));
    *missing = if gone { missing.saturating_add(clock.map_or(1, |c| c.due)) } else { 0 };
    if *missing < DEPOT_GONE_STEPS {
        now.extend(book.depots.iter().copied().filter(|d| !depots.iter().any(|(_, y, _)| y.at == d.at)));
    }
    let same = now.len() == book.depots.len() && now.iter().all(|d| book.depots.contains(d));
    if same && !book.is_changed() && !network.is_changed() {
        return;
    }
    let inner = book.bypass_change_detection();
    if !same {
        inner.depots = now;
    }
    let ready = road_tip::lines_to_start(&inner.works, &network);
    if inner.assign_lines(&ready) || !same {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Units still coming to closing yards, by the yard their lines use now.
pub(super) type ComingElsewhere = Vec<(CorridorWorksSite, String, u32)>;

/// Credits what has arrived at closing yards to their lines, calls off runs nobody has loaded and
/// drops yards nothing is coming to any more.
pub(super) fn settle_closing_yards(
    closing: &mut Vec<ClosingYard>,
    works: &mut BTreeMap<u32, CorridorWorks>,
    used: &mut BTreeMap<SiteId, BTreeMap<String, f32>>,
    yards: &BTreeMap<SiteId, CorridorWorksSite>,
    pass: &mut WorksSupplyPass<'_, '_>,
) -> (bool, ComingElsewhere) {
    let snap = pass.snap;
    let (mut changed, mut coming) = (false, Vec::new());
    closing.retain_mut(|c| {
        let Some(id) = yards.iter().find(|(_, y)| **y == c.site).map(|(id, _)| *id) else {
            changed = true;
            return false;
        };
        for r in snap.site(id).iter().flat_map(|s| &s.stock) {
            let booked = c.booked.entry(r.cargo.clone()).or_default();
            let mut free = r.on_hand as f32 - *booked;
            for line in &c.lines {
                let Some(w) = works.get_mut(line).filter(|w| !w.closed && free > 0.0) else { continue };
                let Some(m) = w.bill.iter_mut().find(|m| m.cargo == r.cargo) else { continue };
                let give = free.min(m.needed - m.delivered).max(0.0);
                m.delivered += give;
                *w.slot.before.entry(r.cargo.clone()).or_default() += give;
                *booked += give;
                free -= give;
                changed |= give > 0.0;
                close_if_supplied(w, used);
            }
        }
        let mut open = pass.asked.keys().any(|(s, _)| *s == id);
        for o in snap.orders.iter().filter(|o| o.sink == id && !o.status.is_terminal()) {
            open = true;
            if o.status != OrderStatus::Cancelling {
                pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
            }
            let heir = c.lines.iter().filter_map(|l| works.get(l)).find(|w| w.has_yard());
            if let Some(w) = heir.filter(|_| o.in_flight > 0) {
                coming.push((CorridorWorksSite { owner: w.owner, anchor: w.yard }, o.cargo.clone(), o.in_flight));
            }
        }
        changed |= !open;
        open
    });
    (changed, coming)
}

/// Closes a line that has all its material and moves what its present yard gave it to that yard's
/// used stock.
pub(super) fn close_if_supplied(w: &mut CorridorWorks, used: &mut BTreeMap<SiteId, BTreeMap<String, f32>>) {
    if w.closed || !w.supplied() {
        return;
    }
    w.closed = true;
    let Some(used) = w.site.map(|s| used.entry(s).or_default()) else { return };
    for m in &w.bill {
        *used.entry(m.cargo.clone()).or_default() += m.needed - w.slot.got_before(&m.cargo);
    }
}

#[cfg(test)]
pub(in crate::construction) mod tests {
    use super::*;

    fn line(id: u32, x: f32) -> CorridorWorks {
        CorridorWorks {
            segment_id: id,
            owner: OwnerId::PLAYER,
            what: "Gravel road".into(),
            mid: Vec2::new(x, 0.5),
            yard: Vec2::new(x, 0.5),
            other_bank: None,
            length_m: 100.0,
            bill: vec![WorksMaterial { cargo: "Gravel".into(), needed: 100.0, delivered: 0.0 }],
            last_source: None,
            site: None,
            closed: false,
            slot: YardSlot { waits: true, ..default() },
        }
    }

    pub(in crate::construction) fn book(lines: &[(u32, f32)]) -> CorridorWorksBook {
        let works = lines.iter().map(|&(id, x)| (id, line(id, x))).collect();
        CorridorWorksBook { works, ..default() }
    }

    #[test]
    fn the_shipped_limits_can_be_read() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ROAD_WORKS_PATH)).expect("file");
        assert_eq!(ron::from_str::<RoadWorksRules>(&text).expect("rules"), RoadWorksRules::default());
    }

    #[test]
    fn a_line_gets_the_nearest_depot_that_finds_it_and_starts_without_one() {
        let mut book = book(&[(1, 0.5), (2, 300.5), (3, 95.5)]);
        let depot = |x: f32| DepotSpot { owner: OwnerId::PLAYER, at: Vec2::new(x, 0.5), size: DepotSize::Large };
        book.depots.extend([depot(90.5), depot(60.5)]);
        assert!(book.assign_lines(&[(1, false), (2, false)]));
        let of = |b: &CorridorWorksBook, id: u32| (b.works[&id].slot.waits, b.works[&id].slot.depot.map(|d| d.x));
        assert_eq!((of(&book, 1), of(&book, 2), of(&book, 3)), ((false, Some(60.5)), (false, None), (true, Some(90.5))));
        assert!(!book.assign_lines(&[]), "nothing new");
        // Its depot is lost: the next one takes over and orders at the old one are called off.
        book.depots.retain(|d| d.at.x != 60.5);
        assert!(book.assign_lines(&[]));
        assert_eq!((of(&book, 1).1, book.works[&1].slot.recall), (Some(90.5), true));
    }

    #[test]
    fn a_works_yard_builds_only_short_roads_without_a_bridge() {
        let mut book = book(&[(1, 0.5), (2, 0.5), (3, 0.5)]);
        let at = Vec2::new(5.5, 0.5);
        book.depots.push(DepotSpot { owner: OwnerId::PLAYER, at, size: DepotSize::Yard });
        let longest = DepotSize::Yard.longest_road_m().expect("small jobs only");
        book.works.values_mut().for_each(|w| w.length_m = longest);
        book.works.get_mut(&2).expect("line").length_m += 1.0;
        book.works.get_mut(&3).expect("line").other_bank = Some(Vec2::new(20.5, 0.5));
        book.assign_lines(&[]);
        assert_eq!([1, 2, 3].map(|id| book.works[&id].slot.depot), [Some(at), None, None]);
    }

    #[test]
    fn two_lines_never_share_a_tipping_place() {
        let mut book = book(&[(1, 0.5), (2, 0.5)]);
        book.assign_lines(&[(1, false), (2, false)]);
        assert_ne!(book.works[&1].yard, book.works[&2].yard);
    }

    #[test]
    fn a_bridged_line_built_from_its_far_end_unloads_on_that_bank() {
        let mut book = book(&[(1, 0.5)]);
        book.works.get_mut(&1).expect("line").other_bank = Some(Vec2::new(40.5, 0.5));
        book.assign_lines(&[(1, true)]);
        assert_eq!((book.works[&1].yard.x, book.works[&1].other_bank.map(|p| p.x)), (40.5, Some(0.5)));
    }

    #[test]
    fn a_line_of_an_old_save_keeps_what_it_got_when_its_depot_is_lost() {
        let mut book = book(&[(1, 0.5)]);
        let at = Vec2::new(90.5, 0.5);
        book.depots.push(DepotSpot { owner: OwnerId::PLAYER, at, size: DepotSize::Large });
        let w = book.works.get_mut(&1).expect("line");
        (w.yard, w.slot.waits, w.slot.at_depot) = (at, false, true);
        (w.site, w.bill[0].delivered) = (Some(SiteId(5)), 30.0);
        assert_eq!(book.built_by(OwnerId::PLAYER, at).count(), 1);
        book.depots.clear();
        assert!(book.assign_lines(&[]));
        let w = &book.works[&1];
        assert!(w.slot.waits && book.is_closing(CorridorWorksSite { owner: OwnerId::PLAYER, anchor: at }));
        book.assign_lines(&[(1, false)]);
        let site = CorridorWorksSite { owner: OwnerId::PLAYER, anchor: book.works[&1].yard };
        let bill = merged_bill(None, book.open_at(site));
        assert_eq!((bill[0].needed, bill[0].delivered), (70.0, 0.0), "only the rest is asked for");
    }
}
