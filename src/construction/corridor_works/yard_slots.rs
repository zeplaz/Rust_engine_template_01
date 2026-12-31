//! Which yard supplies a line. A side has a limited number of small yards open at once
//! ([`RoadWorksRules`]); a road depot in reach serves lines without using one up. A line that finds
//! neither waits for the next yard to come free, in the order lines were drawn.
//!
//! A yard changes place by swapping: a new one opens for its lines, and the old one stays until the
//! trucks already loaded for it have unloaded ([`ClosingYard`]). What they bring counts for the lines.

use super::*;
use crate::construction::way_in::ground_jobs::road_crews::RoadCrewSpeeds;

pub const ROAD_WORKS_PATH: &str = "assets/configs/construction/road_works.ron";
/// A yard of a computer side that has got nothing for this long (sim s) lets another line go first.
const STALLED_S: f32 = 300.0;

/// Step to another point of the same road tile, so that two yards there are told apart.
const NEXT_YARD: Vec2 = Vec2::new(1.0 / 64.0, 0.0);
/// Simulation steps a road depot has to be missing before its lines look for another yard. A load
/// brings the building back a little after its lines.
const DEPOT_GONE_STEPS: u32 = 60;

/// Limits of works yards and the speeds of road crews, from [`ROAD_WORKS_PATH`].
#[derive(Resource, Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RoadWorksRules {
    pub yards: usize,
    pub yards_per_depot: usize,
    pub most_yards: usize,
    /// Search radius of a small yard and of a road depot until the player sets another (km).
    pub yard_search_km: f32,
    pub depot_search_km: f32,
    /// Material carried farther than this from its yard is laid more slowly (km).
    pub carry_km: f32,
    #[serde(default)]
    pub crews: RoadCrewSpeeds,
}

impl Default for RoadWorksRules {
    fn default() -> Self {
        Self {
            yards: 3,
            yards_per_depot: 1,
            most_yards: 6,
            yard_search_km: 0.75,
            depot_search_km: 1.5,
            carry_km: 1.5,
            crews: RoadCrewSpeeds::BUILT_IN,
        }
    }
}

/// Reads the limits; an unreadable file gives the built-in ones and says why.
pub fn load_yard_rules(mut commands: Commands) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ROAD_WORKS_PATH);
    let read = std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| ron::from_str::<RoadWorksRules>(&text).map_err(|e| e.to_string()));
    commands.insert_resource(read.unwrap_or_else(|why| {
        warn!("{ROAD_WORKS_PATH}: {why}; built-in yard limits used");
        RoadWorksRules::default()
    }));
}

/// A finished road depot: its yard, with its middle `at` (tile units), supplies lines in reach.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct RoadDepot {
    pub at: Vec2,
}

/// Where a road depot's trucks unload (tile units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepotSpot {
    pub owner: OwnerId,
    pub at: Vec2,
}

/// A line's claim on a yard.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct YardSlot {
    /// No yard yet: nothing is ordered for it.
    pub waits: bool,
    /// Its yard is a road depot's.
    pub at_depot: bool,
    /// Lines with a lower turn get a free yard first.
    pub turn: u32,
    /// Units it got at yards it no longer uses, by cargo.
    pub before: BTreeMap<String, f32>,
    /// The player gave it to its yard.
    #[serde(default)]
    pub by_hand: bool,
}

impl YardSlot {
    #[must_use]
    pub fn got_before(&self, cargo: &str) -> f32 {
        self.before.get(cargo).copied().unwrap_or(0.0)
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
    /// The small yards `owner` has open, each once.
    fn open_yards(&self, owner: OwnerId) -> Vec<Vec2> {
        let mut out: Vec<Vec2> = Vec::new();
        for w in self.works.values().filter(|w| w.owner == owner && w.has_yard() && !w.slot.at_depot) {
            if !out.contains(&w.yard) {
                out.push(w.yard);
            }
        }
        out
    }

    #[must_use]
    pub fn yards_open(&self, owner: OwnerId) -> usize {
        self.open_yards(owner).len()
    }

    #[must_use]
    pub fn yard_limit(&self, owner: OwnerId, rules: &RoadWorksRules) -> usize {
        let depots = self.depots.iter().filter(|d| d.owner == owner).count();
        (rules.yards + depots * rules.yards_per_depot).min(rules.most_yards.max(rules.yards))
    }

    /// Lines of `owner` without a yard, the next one first.
    #[must_use]
    pub fn waiting_for_yard(&self, owner: OwnerId) -> Vec<&CorridorWorks> {
        let mut out: Vec<&CorridorWorks> =
            self.works.values().filter(|w| w.owner == owner && w.slot.waits && !w.closed).collect();
        out.sort_by_key(|w| (w.slot.turn, w.segment_id));
        out
    }

    /// Where a line of `owner` at `mid` can unload without another yard: the nearest road depot whose
    /// search finds it, else the nearest such open yard, and whether it is a depot.
    #[must_use]
    pub fn yard_in_reach(&self, owner: OwnerId, mid: Vec2, rules: &RoadWorksRules) -> Option<(Vec2, bool)> {
        let depots = self.depots.iter().filter(|d| d.owner == owner).map(|d| (d.at, true));
        let yards = self.open_yards(owner).into_iter().map(|at| (at, false));
        depots
            .chain(yards)
            .filter(|(at, _)| self.search_of(owner, *at, rules).finds(at.distance(mid)))
            .filter(|(at, depot)| *depot || !self.is_closing(CorridorWorksSite { owner, anchor: *at }))
            .min_by(|a, b| b.1.cmp(&a.1).then(a.0.distance(mid).total_cmp(&b.0.distance(mid))))
    }

    /// Gives waiting lines a yard: one in reach, or a new one while the side may open another.
    /// Lines of a road depot that is gone wait again. `true` when anything changed.
    pub(super) fn assign_yards(&mut self, rules: &RoadWorksRules) -> bool {
        let lost: Vec<CorridorWorksSite> = self
            .works
            .values()
            .filter(|w| w.has_yard() && w.slot.at_depot)
            .filter(|w| !self.depots.contains(&DepotSpot { owner: w.owner, at: w.yard }))
            .map(|w| CorridorWorksSite { owner: w.owner, anchor: w.yard })
            .collect();
        let mut changed = false;
        for site in lost {
            for id in self.retire_yard(site) {
                self.back_in_line(id);
                changed = true;
            }
        }
        let kept: Vec<bool> =
            self.searches.iter().map(|r| r.depot || self.open_yards(r.owner).contains(&r.at)).collect();
        let mut kept = kept.into_iter();
        self.searches.retain(|_| kept.next().unwrap_or(false));
        let mut waiting: Vec<(u32, u32)> =
            self.works.values().filter(|w| w.slot.waits && !w.closed).map(|w| (w.slot.turn, w.segment_id)).collect();
        waiting.sort_unstable();
        for (_, id) in waiting {
            let w = &self.works[&id];
            let (owner, own) = (w.owner, w.yard);
            // The player drew its yard: it gets that one.
            let drawn = self.ordered_yards.iter().any(|p| p.anchor == own);
            let open = self.open_yards(owner);
            let found = if drawn && open.contains(&own) {
                Some((own, false))
            } else {
                self.yard_in_reach(owner, w.mid, rules).filter(|_| !drawn)
            };
            let at = found.or_else(|| {
                (open.len() < self.yard_limit(owner, rules)).then_some((if drawn { own } else { w.mid }, false))
            });
            let Some((mut yard, at_depot)) = at else { continue };
            if at_depot {
                self.reopen(CorridorWorksSite { owner, anchor: yard });
            }
            // A yard closing on the same spot keeps its own books.
            while self.is_closing(CorridorWorksSite { owner, anchor: yard }) {
                yard += NEXT_YARD;
            }
            if let Some(w) = self.works.get_mut(&id) {
                w.yard = yard;
                (w.slot.waits, w.slot.at_depot) = (false, at_depot);
                changed = true;
            }
        }
        changed
    }

    /// Behind every line that waits now.
    pub(super) fn back_in_line(&mut self, id: u32) {
        let last = self.works.values().map(|w| w.slot.turn).max().unwrap_or(0);
        if let Some(w) = self.works.get_mut(&id) {
            w.yard = w.mid;
            (w.slot.waits, w.slot.at_depot, w.slot.turn, w.slot.by_hand) = (true, false, last + 1, false);
        }
    }

    /// A road depot that was closing for want of lines goes on, with its books as they are.
    pub(super) fn reopen(&mut self, site: CorridorWorksSite) {
        if let Some(k) = self.closing.iter().position(|c| c.site == site) {
            let c = self.closing.remove(k);
            self.used.insert(c.id, c.booked);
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

    /// Opens a yard on `area` for the lines of `site`, which closes. Returns the new one.
    pub fn swap_yard(&mut self, site: CorridorWorksSite, area: &SiteStagingArea) -> Option<CorridorWorksSite> {
        let lines = self.retire_yard(site);
        let first = *lines.first()?;
        let anchor = site.anchor + NEXT_YARD;
        self.swaps = self.swaps.wrapping_add(1);
        for id in lines {
            if let Some(w) = self.works.get_mut(&id) {
                w.yard = anchor;
            }
        }
        self.searches.iter_mut().filter(|r| r.owner == site.owner && r.at == site.anchor).for_each(|r| r.at = anchor);
        let new = CorridorWorksSite { owner: site.owner, anchor };
        self.restored_yards.push(SavedWorksYard {
            site: new,
            name: format!("Works {first}, new yard {}", self.swaps),
            centre: area.centre,
            tiles: area.tiles.clone(),
            used: BTreeMap::new(),
        });
        self.revision = self.revision.wrapping_add(1);
        Some(new)
    }

    /// Closes `site` and puts its lines behind the ones that wait, so the next line gets a yard.
    pub fn release_yard(&mut self, site: CorridorWorksSite) {
        for id in self.retire_yard(site) {
            self.back_in_line(id);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    #[must_use]
    pub fn is_closing(&self, site: CorridorWorksSite) -> bool {
        self.closing.iter().any(|c| c.site == site)
    }
}

/// Keeps the list of standing road depots and gives every line that waits a yard, if there is one.
pub fn assign_works_yards_system(
    mut book: ResMut<CorridorWorksBook>,
    rules: Option<Res<RoadWorksRules>>,
    depots: Query<(&LogisticsOrderSite, &RoadDepot)>,
    clock: Option<Res<SimStepClock>>,
    mut missing: Local<u32>,
) {
    let mut now: Vec<DepotSpot> = depots.iter().map(|(s, d)| DepotSpot { owner: s.owner, at: d.at }).collect();
    let gone = book.depots.iter().any(|d| !now.contains(d));
    *missing = if gone { missing.saturating_add(clock.map_or(1, |c| c.due)) } else { 0 };
    if *missing < DEPOT_GONE_STEPS {
        now.extend(book.depots.iter().copied().filter(|d| !depots.iter().any(|(_, y)| y.at == d.at)));
    }
    let same = now.len() == book.depots.len() && now.iter().all(|d| book.depots.contains(d));
    if same && !book.is_changed() && !rules.as_ref().is_some_and(|r| r.is_changed()) {
        return;
    }
    let rules = rules.map_or_else(RoadWorksRules::default, |r| *r);
    let inner = book.bypass_change_detection();
    if !same {
        inner.depots = now;
    }
    if inner.assign_yards(&rules) || !same {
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

/// Counts how long each yard of a computer side has stood without a run while other lines wait.
/// Returns those that have to make room.
pub(super) fn stalled_yards(
    stalled: &mut BTreeMap<SiteId, f32>,
    idle: &[(SiteId, CorridorWorksSite)],
    waiting: impl Fn(OwnerId) -> bool,
    secs: f32,
) -> Vec<CorridorWorksSite> {
    stalled.retain(|id, _| idle.iter().any(|(i, y)| i == id && waiting(y.owner)));
    let mut out = Vec::new();
    for (id, yard) in idle.iter().filter(|(_, y)| y.owner != OwnerId::PLAYER && waiting(y.owner)) {
        let s = stalled.entry(*id).or_default();
        *s += secs;
        if *s >= STALLED_S {
            *s = 0.0;
            out.push(*yard);
        }
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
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

    pub(in super::super) fn book(lines: &[(u32, f32)]) -> CorridorWorksBook {
        let works = lines.iter().map(|&(id, x)| (id, line(id, x))).collect();
        CorridorWorksBook { works, ..default() }
    }

    pub(in super::super) const RULES: RoadWorksRules = RoadWorksRules {
        yards: 2,
        yards_per_depot: 1,
        most_yards: 4,
        yard_search_km: 0.75,
        depot_search_km: 1.5,
        carry_km: 1.5,
        crews: RoadCrewSpeeds::BUILT_IN,
    };

    fn waiting(book: &CorridorWorksBook) -> Vec<u32> {
        book.waiting_for_yard(OwnerId::PLAYER).iter().map(|w| w.segment_id).collect()
    }

    #[test]
    fn the_shipped_limits_can_be_read() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ROAD_WORKS_PATH)).expect("file");
        assert_eq!(ron::from_str::<RoadWorksRules>(&text).expect("rules"), RoadWorksRules::default());
    }

    #[test]
    fn a_line_beyond_the_limit_waits_until_a_yard_comes_free() {
        let mut book = book(&[(1, 0.5), (2, 100.5), (3, 200.5), (4, 110.5)]);
        assert!(book.assign_yards(&RULES));
        assert_eq!((book.yards_open(OwnerId::PLAYER), waiting(&book)), (2, vec![3]), "line 4 shares line 2's yard");
        assert!(!book.assign_yards(&RULES), "nothing free");
        book.works.get_mut(&1).expect("line").closed = true;
        assert!(book.assign_yards(&RULES) && waiting(&book).is_empty());
    }

    #[test]
    fn a_road_depot_serves_far_lines_uses_no_yard_and_allows_one_more() {
        let mut book = book(&[(1, 0.5), (2, 200.5), (3, 400.5), (4, 600.5)]);
        book.depots.push(DepotSpot { owner: OwnerId::PLAYER, at: Vec2::new(90.5, 0.5) });
        assert!(book.assign_yards(&RULES));
        assert!(book.works[&1].slot.at_depot && !book.works[&2].slot.at_depot);
        assert_eq!((book.yards_open(OwnerId::PLAYER), waiting(&book)), (3, vec![]));
        // The depot is lost: its line keeps what it got and waits.
        let w = book.works.get_mut(&1).expect("line");
        (w.site, w.bill[0].delivered) = (Some(SiteId(5)), 30.0);
        book.depots.clear();
        assert!(book.assign_yards(&RULES));
        assert_eq!((waiting(&book), book.works[&1].bill[0].delivered), (vec![1], 30.0));
    }

    #[test]
    fn a_new_line_goes_to_the_road_depot_even_if_a_small_yard_is_nearer() {
        let mut book = book(&[(1, 0.5)]);
        book.assign_yards(&RULES);
        book.depots.push(DepotSpot { owner: OwnerId::PLAYER, at: Vec2::new(40.5, 0.5) });
        book.works.insert(2, line(2, 5.5));
        assert!(book.assign_yards(&RULES));
        assert!(book.works[&2].slot.at_depot && !book.works[&1].slot.at_depot, "the first keeps the yard it has");
    }

    #[test]
    fn closing_a_yard_lets_the_next_line_go_first() {
        let mut book = book(&[(1, 0.5), (2, 100.5), (3, 200.5)]);
        book.assign_yards(&RULES);
        book.release_yard(CorridorWorksSite { owner: OwnerId::PLAYER, anchor: Vec2::new(0.5, 0.5) });
        book.assign_yards(&RULES);
        assert_eq!(waiting(&book), [1]);
    }

    #[test]
    fn a_swapped_yard_keeps_its_material_and_what_is_still_on_the_road() {
        let mut book = book(&[(1, 0.5)]);
        book.assign_yards(&RULES);
        let old = CorridorWorksSite { owner: OwnerId::PLAYER, anchor: Vec2::new(0.5, 0.5) };
        let w = book.works.get_mut(&1).expect("line");
        (w.site, w.bill[0].delivered) = (Some(SiteId(5)), 40.0);
        let area = SiteStagingArea { tiles: vec![IVec2::new(4, 4)], centre: Vec2::new(4.5, 4.5) };
        let new = book.swap_yard(old, &area).expect("a new yard");
        assert!(new != old && book.is_closing(old) && book.works[&1].uses(new));
        // The new yard is asked for the rest only.
        let bill = merged_bill(None, book.open_at(new));
        assert_eq!((bill[0].needed, bill[0].delivered), (60.0, 0.0));
        // 20 more unload at the old one.
        let CorridorWorksBook { works, used, closing, .. } = &mut book;
        let row = &mut closing[0];
        assert_eq!(row.booked["Gravel"], 40.0);
        row.booked.insert("Gravel".into(), 60.0);
        let w = works.get_mut(&1).expect("line");
        w.bill[0].delivered += 20.0;
        w.slot.before.insert("Gravel".into(), 60.0);
        let site = SiteId(6);
        w.site = Some(site);
        // The last 40 at the new yard finish the line, and only they are on its books.
        let total = [WorksMaterial { cargo: "Gravel".into(), needed: 40.0, delivered: 40.0 }];
        credit_lines(&total, used.entry(site).or_default(), &mut [w]);
        assert!(w.closed);
        assert_eq!(used[&site]["Gravel"], 40.0);
    }

    #[test]
    fn only_a_computer_sides_idle_yard_makes_room_by_itself() {
        let yard = |owner| CorridorWorksSite { owner, anchor: Vec2::ZERO };
        let idle = [(SiteId(1), yard(OwnerId::PLAYER)), (SiteId(2), yard(OwnerId(1)))];
        let mut counted = BTreeMap::new();
        assert!(stalled_yards(&mut counted, &idle, |_| true, STALLED_S - 1.0).is_empty());
        assert_eq!(stalled_yards(&mut counted, &idle, |_| true, 1.0), [yard(OwnerId(1))]);
        assert!(stalled_yards(&mut counted, &idle, |_| false, STALLED_S * 2.0).is_empty(), "nobody waits");
    }
}
