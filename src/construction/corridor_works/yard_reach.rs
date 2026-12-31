//! What a yard or road depot works on. In automatic mode it takes every line of its side that needs
//! a yard within its search radius; in manual mode only lines given to it by hand. A line can be
//! given to it by hand in either mode, however far away it is.
//!
//! Distance has its price: material for a line farther than [`RoadWorksRules::carry_km`] from its
//! yard is laid more slowly (`road_crews`).

use super::yard_slots::RoadWorksRules;
use super::*;

/// Smallest and largest search radius (km).
pub const SEARCH_KM: (f32, f32) = (0.25, 50.0);

#[must_use]
pub fn km_of(tiles: f32) -> f32 {
    tiles * TILE_METRES_GAMEPLAY / 1000.0
}

/// How one yard finds its work.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct YardSearch {
    pub auto: bool,
    pub km: f32,
}

impl YardSearch {
    /// Whether a line this far away (tiles) is taken without being asked.
    #[must_use]
    pub fn finds(&self, tiles: f32) -> bool {
        self.auto && km_of(tiles) <= self.km
    }
}

/// The player's setting for the yard at `at`; a yard without one has the ordinary one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct YardSearchRow {
    pub owner: OwnerId,
    pub at: Vec2,
    /// Kept while the depot is being repaired or no line uses it.
    pub depot: bool,
    pub search: YardSearch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum YardSearchChange {
    Auto(bool),
    /// Search radius (km).
    Radius(f32),
    /// Gives it a line (segment id), wherever it is.
    AddLine(u32),
    /// Takes a line given by hand away again.
    DropLine(u32),
}

/// A change to how the yard or road depot at `at` finds its work.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct YardSearchCommand {
    pub owner: OwnerId,
    pub at: Vec2,
    pub change: YardSearchChange,
}

impl RoadWorksRules {
    #[must_use]
    pub fn ordinary_search(&self, depot: bool) -> YardSearch {
        YardSearch { auto: true, km: if depot { self.depot_search_km } else { self.yard_search_km } }
    }
}

impl CorridorWorksBook {
    #[must_use]
    pub fn is_depot(&self, owner: OwnerId, at: Vec2) -> bool {
        self.depots.contains(&DepotSpot { owner, at })
    }

    #[must_use]
    pub fn search_of(&self, owner: OwnerId, at: Vec2, rules: &RoadWorksRules) -> YardSearch {
        self.searches
            .iter()
            .find(|r| r.owner == owner && r.at == at)
            .map_or_else(|| rules.ordinary_search(self.is_depot(owner, at)), |r| r.search)
    }

    fn set_search(&mut self, owner: OwnerId, at: Vec2, search: YardSearch) {
        let depot = self.is_depot(owner, at);
        self.searches.retain(|r| r.owner != owner || r.at != at);
        self.searches.push(YardSearchRow { owner, at, depot, search });
    }

    /// The unfinished line of `owner` nearest to `p`, at most `within` tiles away.
    #[must_use]
    pub fn line_at(&self, network: &CorridorNetwork, owner: OwnerId, p: Vec2, within: f32) -> Option<&CorridorWorks> {
        let away = |w: &CorridorWorks| {
            let seg = network.segment(w.segment_id)?;
            seg.spans()
                .map(|(a, b)| {
                    let (a, d) = (centre(a), centre(b) - centre(a));
                    p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
                })
                .min_by(f32::total_cmp)
        };
        self.works
            .values()
            .filter(|w| w.owner == owner && !w.closed && w.shares_its_yard())
            .filter_map(|w| Some((away(w)?, w)))
            .filter(|(d, _)| *d <= within)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, w)| w)
    }

    /// Gives line `id` to the yard at `at`. What it got elsewhere stays credited to it.
    fn add_line(&mut self, id: u32, owner: OwnerId, at: Vec2) -> bool {
        let site = CorridorWorksSite { owner, anchor: at };
        let depot = self.is_depot(owner, at);
        let stands = depot || self.works.values().any(|w| w.uses(site));
        let Some(w) = self.works.get(&id).filter(|w| w.owner == owner && !w.closed && w.shares_its_yard()) else {
            return false;
        };
        if !stands || (!depot && self.is_closing(site)) {
            return false;
        }
        if !w.uses(site) {
            if !w.slot.waits {
                self.leave_yard(id);
            }
            self.reopen(site);
        }
        if let Some(w) = self.works.get_mut(&id) {
            w.yard = at;
            (w.slot.waits, w.slot.at_depot, w.slot.by_hand) = (false, depot, true);
        }
        true
    }

    /// Takes a line away from the yard it was given to; it looks for one like any other line.
    fn drop_line(&mut self, id: u32) -> bool {
        if !self.works.get(&id).is_some_and(|w| w.slot.by_hand && w.has_yard()) {
            return false;
        }
        self.leave_yard(id);
        self.back_in_line(id);
        true
    }

    /// One line stops using its yard, which goes on for the others.
    fn leave_yard(&mut self, id: u32) {
        let Some(w) = self.works.get(&id) else { return };
        let site = CorridorWorksSite { owner: w.owner, anchor: w.yard };
        if !self.works.values().any(|o| o.segment_id != id && o.uses(site)) {
            self.retire_yard(site);
            return;
        }
        let Some(w) = self.works.get_mut(&id) else { return };
        let mut used = w.site.take().map(|s| self.used.entry(s).or_default());
        for m in w.bill.iter().filter(|m| !is_local_works_cargo(&m.cargo)) {
            let got = m.delivered - w.slot.got_before(&m.cargo);
            if let Some(used) = used.as_mut() {
                *used.entry(m.cargo.clone()).or_default() += got;
            }
            w.slot.before.insert(m.cargo.clone(), m.delivered);
        }
    }
}

/// Applies what was set on a yard's card.
pub fn apply_yard_search_commands_system(
    mut asks: MessageReader<YardSearchCommand>,
    rules: Option<Res<RoadWorksRules>>,
    mut book: ResMut<CorridorWorksBook>,
) {
    let rules = rules.map_or_else(RoadWorksRules::default, |r| *r);
    for ask in asks.read() {
        let now = book.search_of(ask.owner, ask.at, &rules);
        let changed = match ask.change {
            YardSearchChange::Auto(auto) if auto != now.auto => {
                book.set_search(ask.owner, ask.at, YardSearch { auto, ..now });
                true
            }
            YardSearchChange::Radius(km) if km.is_finite() && km != now.km => {
                let km = km.clamp(SEARCH_KM.0, SEARCH_KM.1);
                book.set_search(ask.owner, ask.at, YardSearch { km, ..now });
                true
            }
            YardSearchChange::AddLine(id) => book.add_line(id, ask.owner, ask.at),
            YardSearchChange::DropLine(id) => book.drop_line(id),
            YardSearchChange::Auto(_) | YardSearchChange::Radius(_) => false,
        };
        if changed {
            book.revision = book.revision.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::yard_slots::tests::{book, RULES};
    use super::*;

    const ME: OwnerId = OwnerId::PLAYER;
    const DEPOT: Vec2 = Vec2::new(400.5, 0.5);

    fn with_depot(lines: &[(u32, f32)]) -> CorridorWorksBook {
        let mut book = book(lines);
        book.depots.push(DepotSpot { owner: ME, at: DEPOT });
        book
    }

    fn ask(book: &mut CorridorWorksBook, at: Vec2, changes: &[YardSearchChange]) {
        let mut app = App::new();
        app.add_message::<YardSearchCommand>().insert_resource(RULES).insert_resource(std::mem::take(book));
        app.add_systems(Update, apply_yard_search_commands_system);
        for change in changes {
            app.world_mut().write_message(YardSearchCommand { owner: ME, at, change: *change });
        }
        app.update();
        *book = app.world_mut().remove_resource().expect("book");
        book.assign_yards(&RULES);
    }

    #[test]
    fn a_wider_search_takes_far_lines_and_manual_mode_takes_none() {
        // Lines 1 and 2 have the two yards; 3 waits, 5.6 km from the depot.
        let mut b = with_depot(&[(1, 0.5), (2, 800.5), (3, 750.5)]);
        let tight = RoadWorksRules { yards_per_depot: 0, ..RULES };
        b.works.get_mut(&3).expect("line").mid.x = 50.5;
        b.works.get_mut(&3).expect("line").slot.turn = 9;
        b.set_search(ME, Vec2::new(0.5, 0.5), YardSearch { auto: false, km: 50.0 });
        b.assign_yards(&tight);
        assert!(b.works[&3].slot.waits, "yard 1 is in manual mode and the depot does not reach");
        let mut manual = b.clone();
        ask(&mut manual, DEPOT, &[YardSearchChange::Auto(false), YardSearchChange::Radius(50.0)]);
        assert!(!manual.works[&3].slot.at_depot);
        ask(&mut b, DEPOT, &[YardSearchChange::Radius(6.0)]);
        assert!(b.works[&3].slot.at_depot && b.works[&3].has_yard());
        ask(&mut b, DEPOT, &[YardSearchChange::Radius(900.0)]);
        assert_eq!(b.search_of(ME, DEPOT, &RULES), YardSearch { auto: true, km: SEARCH_KM.1 });
    }

    #[test]
    fn a_line_is_given_by_hand_over_any_distance_and_taken_back() {
        let mut b = with_depot(&[(1, 0.5), (2, 10.5)]);
        b.assign_yards(&RULES);
        for (id, got) in [(1, 30.0), (2, 10.0)] {
            let w = b.works.get_mut(&id).expect("line");
            (w.site, w.bill[0].delivered) = (Some(SiteId(5)), got);
        }
        let yard = CorridorWorksSite { owner: ME, anchor: b.works[&1].yard };
        ask(&mut b, DEPOT, &[YardSearchChange::Auto(false), YardSearchChange::AddLine(2)]);
        assert!(b.works[&2].uses(CorridorWorksSite { owner: ME, anchor: DEPOT }) && b.works[&2].slot.by_hand);
        assert!(b.works[&1].uses(yard) && !b.is_closing(yard), "the first keeps its yard");
        // The old yard's pile of 40 is not counted for the first line again, nor asked for twice.
        let bill = merged_bill(b.used.get(&SiteId(5)), b.open_at(yard));
        assert_eq!((bill[0].needed, bill[0].delivered), (110.0, 40.0));
        let bill = merged_bill(None, b.open_at(CorridorWorksSite { owner: ME, anchor: DEPOT }));
        assert_eq!((bill[0].needed, bill[0].delivered), (90.0, 0.0));
        // Back again: the yard beside it finds it by itself.
        ask(&mut b, DEPOT, &[YardSearchChange::DropLine(2)]);
        assert!(b.works[&2].uses(yard) && !b.works[&2].slot.by_hand);
        ask(&mut b, DEPOT, &[YardSearchChange::DropLine(1)]);
        assert!(b.works[&1].uses(yard), "only lines given by hand are taken away");
    }

    #[test]
    fn a_depot_whose_last_line_left_takes_new_ones_at_once() {
        let mut b = with_depot(&[(1, 390.5), (2, 0.5)]);
        b.assign_yards(&RULES);
        let w = b.works.get_mut(&1).expect("line");
        (w.site, w.bill[0].delivered) = (Some(SiteId(7)), 25.0);
        let yard = b.works[&2].yard;
        ask(&mut b, yard, &[YardSearchChange::AddLine(1)]);
        let depot = CorridorWorksSite { owner: ME, anchor: DEPOT };
        assert!(b.works[&1].slot.by_hand && b.is_closing(depot));
        ask(&mut b, DEPOT, &[YardSearchChange::AddLine(2)]);
        assert!(b.works[&2].uses(depot) && !b.is_closing(depot));
        assert_eq!(b.used[&SiteId(7)]["Gravel"], 25.0, "what line 1 took is not line 2's");
    }
}
