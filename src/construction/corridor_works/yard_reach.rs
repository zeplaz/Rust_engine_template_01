//! What a road depot works on. In automatic mode it takes every line of its side within its search
//! radius that has no depot; in manual mode only lines given to it by hand. A line can be given to it
//! by hand in either mode, however far away it is, also one that another depot builds now.
//!
//! Distance has its price in driving time.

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
    /// One place earlier (`true`) or later among this depot's jobs.
    Raise(u32, bool),
    /// Hold the job, or let it go on.
    Pause(u32, bool),
    /// Stop the job: laid work stays, unused material goes back.
    Stop(u32),
    /// This depot helps the one that builds the line.
    Help(u32),
    StopHelping(u32),
}

/// A change to how the yard or road depot at `at` finds its work.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct YardSearchCommand {
    pub owner: OwnerId,
    pub at: Vec2,
    pub change: YardSearchChange,
}

impl CorridorWorksBook {
    #[must_use]
    pub fn is_depot(&self, owner: OwnerId, at: Vec2) -> bool {
        self.depots.iter().any(|d| d.owner == owner && d.at == at)
    }

    #[must_use]
    pub fn search_of(&self, owner: OwnerId, at: Vec2) -> YardSearch {
        if let Some(row) = self.searches.iter().find(|r| r.owner == owner && r.at == at) {
            return row.search;
        }
        let size = self.depots.iter().find(|d| d.owner == owner && d.at == at).map(|d| d.size);
        YardSearch { auto: true, km: size.unwrap_or_default().search_km() }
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

    /// Gives line `id` to the depot at `at`, started or not. What it got stays credited to it, loaded
    /// trucks finish their trip and orders nobody has loaded are called off.
    fn add_line(&mut self, id: u32, owner: OwnerId, at: Vec2) -> bool {
        let known = self.works.get(&id).is_some_and(|w| w.owner == owner && !w.closed && w.shares_its_yard());
        let fits = self.depots.iter().any(|d| d.owner == owner && d.at == at && self.works.get(&id).is_some_and(|w| d.can_build(w)));
        if !known || !fits {
            return false;
        }
        self.leave_depot_yard(id);
        if let Some(w) = self.works.get_mut(&id) {
            w.slot.recall |= w.slot.depot != Some(at);
            (w.slot.depot, w.slot.by_hand) = (Some(at), true);
            w.slot.helpers.retain(|h| *h != at);
        }
        true
    }

    /// Takes a line away from the depot it was given to; it looks for one like any other line.
    fn drop_line(&mut self, id: u32) -> bool {
        if !self.works.get(&id).is_some_and(|w| w.slot.by_hand && !w.closed) {
            return false;
        }
        self.leave_depot_yard(id);
        if let Some(w) = self.works.get_mut(&id) {
            (w.slot.depot, w.slot.by_hand, w.slot.recall) = (None, false, true);
        }
        true
    }

    /// A line of an old save that unloads in a depot's yard gets a tipping place instead. The yard
    /// goes on for the others.
    fn leave_depot_yard(&mut self, id: u32) {
        let Some(w) = self.works.get(&id).filter(|w| w.has_yard() && w.slot.at_depot) else { return };
        let site = CorridorWorksSite { owner: w.owner, anchor: w.yard };
        if !self.works.values().any(|o| o.segment_id != id && o.uses(site)) {
            self.retire_yard(site);
        } else if let Some(w) = self.works.get_mut(&id) {
            let mut used = w.site.take().map(|s| self.used.entry(s).or_default());
            for m in w.bill.iter().filter(|m| !is_local_works_cargo(&m.cargo)) {
                let got = m.delivered - w.slot.got_before(&m.cargo);
                if let Some(used) = used.as_mut() {
                    *used.entry(m.cargo.clone()).or_default() += got;
                }
                w.slot.before.insert(m.cargo.clone(), m.delivered);
            }
        }
        self.back_in_line(id);
    }
}

/// Applies what was set on a yard's card.
pub fn apply_yard_search_commands_system(
    mut asks: MessageReader<YardSearchCommand>,
    mut book: ResMut<CorridorWorksBook>,
) {
    for ask in asks.read() {
        let now = book.search_of(ask.owner, ask.at);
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
            YardSearchChange::Raise(id, up) => book.move_job(id, ask.owner, ask.at, up),
            YardSearchChange::Pause(id, paused) => book.hold_job(id, ask.owner, ask.at, paused),
            YardSearchChange::Stop(id) => book.stop_job(id, ask.owner, ask.at),
            YardSearchChange::Help(id) => book.add_helper(id, ask.owner, ask.at),
            YardSearchChange::StopHelping(id) => book.drop_helper(id, ask.owner, ask.at),
            YardSearchChange::Auto(_) | YardSearchChange::Radius(_) => false,
        };
        if changed {
            book.revision = book.revision.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::yard_slots::tests::book;
    use crate::economy::logistics::orders::road_depot::DepotSize;
    use super::*;

    const ME: OwnerId = OwnerId::PLAYER;
    const DEPOT: Vec2 = Vec2::new(400.5, 0.5);

    fn with_depot(lines: &[(u32, f32)]) -> CorridorWorksBook {
        let mut book = book(lines);
        book.depots.push(DepotSpot { owner: ME, at: DEPOT, size: DepotSize::Large });
        book
    }

    fn ask(book: &mut CorridorWorksBook, at: Vec2, changes: &[YardSearchChange]) {
        let mut app = App::new();
        app.add_message::<YardSearchCommand>().insert_resource(std::mem::take(book));
        app.add_systems(Update, apply_yard_search_commands_system);
        for change in changes {
            app.world_mut().write_message(YardSearchCommand { owner: ME, at, change: *change });
        }
        app.update();
        *book = app.world_mut().remove_resource().expect("book");
        book.assign_lines(&[]);
    }

    #[test]
    fn a_wider_search_takes_far_lines_and_manual_mode_takes_none() {
        // 5.6 km from the depot.
        let mut b = with_depot(&[(3, 50.5)]);
        b.assign_lines(&[(3, false)]);
        assert!(b.works[&3].slot.depot.is_none() && !b.works[&3].slot.waits, "supplied by the nearest stock");
        let mut manual = b.clone();
        ask(&mut manual, DEPOT, &[YardSearchChange::Auto(false), YardSearchChange::Radius(50.0)]);
        assert_eq!(manual.works[&3].slot.depot, None);
        ask(&mut b, DEPOT, &[YardSearchChange::Radius(6.0)]);
        assert_eq!(b.works[&3].slot.depot, Some(DEPOT));
        ask(&mut b, DEPOT, &[YardSearchChange::Radius(0.5)]);
        assert_eq!(b.works[&3].slot.depot, Some(DEPOT), "a smaller radius drops nobody");
        ask(&mut b, DEPOT, &[YardSearchChange::Radius(900.0)]);
        assert_eq!(b.search_of(ME, DEPOT), YardSearch { auto: true, km: SEARCH_KM.1 });
    }

    #[test]
    fn a_line_moves_to_another_depot_with_what_it_got_and_comes_back() {
        let near = Vec2::new(10.5, 0.5);
        let mut b = with_depot(&[(1, 0.5)]);
        b.depots.push(DepotSpot { owner: ME, at: near, size: DepotSize::Large });
        b.assign_lines(&[(1, false)]);
        let w = b.works.get_mut(&1).expect("line");
        (w.site, w.bill[0].delivered) = (Some(SiteId(5)), 30.0);
        let yard = w.yard;
        ask(&mut b, DEPOT, &[YardSearchChange::AddLine(1)]);
        let w = &b.works[&1];
        assert_eq!((w.slot.depot, w.slot.by_hand, w.slot.recall), (Some(DEPOT), true, true));
        assert_eq!((w.yard, w.site, w.bill[0].delivered), (yard, Some(SiteId(5)), 30.0), "it goes on where it was");
        ask(&mut b, DEPOT, &[YardSearchChange::DropLine(1)]);
        assert_eq!((b.works[&1].slot.depot, b.works[&1].slot.by_hand), (Some(near), false));
        ask(&mut b, Vec2::new(3.5, 3.5), &[YardSearchChange::AddLine(1)]);
        assert_eq!(b.works[&1].slot.depot, Some(near), "no depot there");
    }

    #[test]
    fn a_depot_works_its_jobs_in_the_order_the_player_sets() {
        let mut b = with_depot(&[(1, 390.5), (2, 395.5)]);
        b.assign_lines(&[(1, false), (2, false)]);
        let ids = |b: &CorridorWorksBook| b.built_by(ME, DEPOT).map(|w| w.segment_id).collect::<Vec<_>>();
        assert_eq!(ids(&b), [1, 2]);
        ask(&mut b, DEPOT, &[YardSearchChange::Raise(2, true)]);
        assert_eq!(ids(&b), [2, 1]);
        ask(&mut b, DEPOT, &[YardSearchChange::Raise(2, true)]);
        assert_eq!(ids(&b), [2, 1], "the first job stays first");
    }

    #[test]
    fn a_paused_job_is_held_and_goes_on_when_let_go() {
        let mut b = with_depot(&[(1, 390.5), (2, 395.5)]);
        b.assign_lines(&[(1, false), (2, false)]);
        ask(&mut b, DEPOT, &[YardSearchChange::Pause(1, true)]);
        assert!(b.works[&1].slot.paused && b.works[&1].slot.held());
        assert!(!b.works[&2].slot.paused);
        ask(&mut b, DEPOT, &[YardSearchChange::Pause(1, false)]);
        assert!(!b.works[&1].slot.paused);
    }

    #[test]
    fn a_stopped_job_keeps_what_it_got_until_the_rest_goes_back() {
        let mut b = with_depot(&[(1, 390.5)]);
        b.assign_lines(&[(1, false)]);
        b.works.get_mut(&1).expect("line").bill[0].delivered = 30.0;
        ask(&mut b, DEPOT, &[YardSearchChange::Stop(1)]);
        let w = &b.works[&1];
        assert!(w.slot.stopping && w.slot.recall && !w.closed);
        assert_eq!(w.bill[0].delivered, 30.0);
    }

    #[test]
    fn a_line_of_an_old_save_leaves_the_depots_yard_to_the_others() {
        let mut b = with_depot(&[(1, 390.5), (2, 395.5)]);
        let other = Vec2::new(500.5, 0.5);
        b.depots.push(DepotSpot { owner: ME, at: other, size: DepotSize::Large });
        for (id, got) in [(1, 30.0), (2, 10.0)] {
            let w = b.works.get_mut(&id).expect("line");
            (w.yard, w.slot.waits, w.slot.at_depot) = (DEPOT, false, true);
            (w.site, w.bill[0].delivered) = (Some(SiteId(5)), got);
        }
        ask(&mut b, other, &[YardSearchChange::AddLine(2)]);
        assert!(b.works[&2].slot.waits && b.works[&2].slot.depot == Some(other));
        let yard = CorridorWorksSite { owner: ME, anchor: DEPOT };
        // The pile of 40 there is not counted for the first line again, nor asked for twice.
        let bill = merged_bill(b.used.get(&SiteId(5)), b.open_at(yard));
        assert_eq!((bill[0].needed, bill[0].delivered), (110.0, 40.0));
    }
}
