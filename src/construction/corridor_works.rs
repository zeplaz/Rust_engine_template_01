//! Corridor works (PLAN-ROADS-v1, RD-6 cost item): a road, railway or bridge the player places
//! has a **material bill** — the line's surface per metre by tier (`road_tiers.ron`
//! `materials_per_m`, rail `rail_materials_per_m`) plus each bridge's `materials_per_m` × length.
//! Trucks haul the bill to the line's **works site** in the logistics order sim: the end of the part
//! already laid, before a bridge that does not stand yet ([`road_tip`]). A road depot in reach
//! supplies it ([`yard_slots`]). One-off runs bring each cargo from there, or from the owner's
//! stocked site nearest to it, and what has unloaded is delivered. The line's construction progress
//! never runs ahead of the share delivered (a starved line stops, like a starved building site).
//! No money: materials + local Labour (Labour is billed but auto-delivered — not trucked).
//!
//! - [`register_corridor_works_system`]: sole writer of [`CorridorWorksBook`] rows (new charged
//!   lines → bill; removed lines → dropped).
//! - [`sync_corridor_works_sites_system`]: one [`CorridorWorksSite`] endpoint per line being built
//!   (spawned with a [`LogisticsOrderSite`], despawned when no open line uses it).
//! - [`supply_corridor_works_system`]: reads the published orders snapshot, books what has unloaded
//!   at each works site (sole writer of `delivered` / `site` / `closed`) and sends one-off runs for
//!   what is neither delivered nor already on the way ([`plan_works_runs`]).
//! - [`publish_corridor_works_caps_system`]: per transport edge of an unfinished line, the progress
//!   cap = share the crews have finished ([`CorridorWorksCaps`], read by the corridor construction tick).
//!
//! Repairs of damaged roads are billed in the same book ([`road_repair`]).
//! Work on an open road closes one lane where it is going on ([`lane_closure`]).
//!
//! Truck lots and yard paving are billed in the same book. Each has a works site of its own on its
//! own ground, kept until the yard owner is done with it; called-off work sends its material back.
//!
//! Lines the world starts with (scenario fixtures, settlement skeletons) are not charged.

pub mod lane_closure;
pub mod road_repair;
pub mod road_share;
pub mod road_tip;
pub mod yard_reach;
pub mod yard_slots;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use self::road_repair::{is_road_repair_works, RoadRepairQueue};
use self::yard_reach::YardSearchRow;
use self::yard_slots::{settle_closing_yards, ClosingYard, DepotSpot, YardSlot};
use super::bridges::{BridgeBook, BridgeRecord};
use super::corridor_network::{CorridorKind, CorridorNetwork, CorridorSegment};
use super::way_in::ground_jobs::GroundJobBook;
use super::site_staging::{is_lot_works, LotPlanQueue, SiteAccessTrack, SiteStagingArea, WaitingLot};
use crate::economy::logistics::orders::model::{CargoKind, OrderStatus, OwnerId, Priority, SiteId, WaitReason};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::systems::sim_control::SimStepClock;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Largest single run sent to a works site (several trucks share it; keeps a source from being
/// emptied by one order while other lines wait).
const MAX_RUN_UNITS: u32 = 400;

/// Crew time billed on the line but never hauled (same rule as facility `Labour` inputs).
#[must_use]
pub fn is_local_works_cargo(cargo: &str) -> bool {
    cargo.eq_ignore_ascii_case("Labour") || cargo.eq_ignore_ascii_case("Labor")
}

/// One cargo of a bill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorksMaterial {
    pub cargo: String,
    pub needed: f32,
    pub delivered: f32,
}

/// The works of one line.
#[derive(Clone, Debug, PartialEq)]
pub struct CorridorWorks {
    pub segment_id: u32,
    pub owner: OwnerId,
    /// What is being built ("Gravel road", "Railway"), for the yard's card.
    pub what: String,
    /// The line's own unload point (tile units): the middle of the line, or one bank of a line
    /// that carries a bridge.
    pub mid: Vec2,
    /// Tells its works site from others: `mid`, or a depot's yard in an old save.
    pub yard: Vec2,
    /// The other bank of a line that carries a bridge: tried when no truck can reach `mid`, since
    /// the way across is the very thing being built.
    pub other_bank: Option<Vec2>,
    pub length_m: f32,
    pub bill: Vec<WorksMaterial>,
    /// Site the last run was sent from (dump / readout).
    pub last_source: Option<SiteId>,
    /// This line's works site in the order sim (set once registered).
    pub site: Option<SiteId>,
    /// Supplied and closed: open runs cancelled, works site released.
    pub closed: bool,
    pub slot: YardSlot,
}

impl CorridorWorks {
    /// Whether this line is unfinished and supplied from `site`'s yard.
    #[must_use]
    pub fn uses(&self, site: CorridorWorksSite) -> bool {
        !self.closed && !self.slot.waits && self.owner == site.owner && self.yard == site.anchor
    }

    /// Whether this unfinished line is supplied from a yard that other lines may use as well.
    #[must_use]
    pub fn has_yard(&self) -> bool {
        !self.closed && !self.slot.waits && self.shares_its_yard()
    }

    /// Whether other lines may unload at this one's yard. A lot's or a repair's is its own.
    #[must_use]
    pub fn shares_its_yard(&self) -> bool {
        !is_lot_works(self.segment_id) && !is_road_repair_works(self.segment_id)
    }

    /// Whether anything has to be brought for it.
    #[must_use]
    pub fn has_bill(&self) -> bool {
        self.bill.iter().any(|m| m.needed > 0.0)
    }

    /// Scarcest delivered share (1 = fully supplied, or nothing to supply).
    #[must_use]
    pub fn delivered_ratio(&self) -> f32 {
        self.bill
            .iter()
            .filter(|m| m.needed > 0.0)
            .map(|m| (m.delivered / m.needed).clamp(0.0, 1.0))
            .fold(1.0, f32::min)
    }

    #[must_use]
    pub fn supplied(&self) -> bool {
        self.delivered_ratio() >= 1.0 - 1e-4
    }

    /// Cargos still short, with how many units.
    #[must_use]
    pub fn short(&self) -> Vec<(String, f32)> {
        self.bill
            .iter()
            .filter(|m| m.delivered + 1e-3 < m.needed)
            .map(|m| (m.cargo.clone(), m.needed - m.delivered))
            .collect()
    }
}

/// Material bills of placed lines. Rows: [`register_corridor_works_system`]; deliveries:
/// [`supply_corridor_works_system`].
#[derive(Resource, Debug, Default, Clone)]
pub struct CorridorWorksBook {
    pub works: BTreeMap<u32, CorridorWorks>,
    pub revision: u64,
    /// Units ordered onto trucks so far (dump).
    pub ordered_total: f32,
    /// Material that went into finished lines, per yard still open for others (the order sim
    /// keeps it on the yard's books until the yard goes).
    pub used: BTreeMap<SiteId, BTreeMap<String, f32>>,
    /// Yards a load put back that have not met their stock in the order sim yet.
    restored_yards: Vec<SavedWorksYard>,
    /// Called-off truck lots whose material is back in their owner's stock.
    pub returned: BTreeSet<u32>,
    /// Standing road depots.
    pub depots: Vec<DepotSpot>,
    /// Yards that stand only until the trucks loaded for them have been.
    closing: Vec<ClosingYard>,
    /// Depots set to find their work another way than the ordinary one.
    searches: Vec<YardSearchRow>,
}

/// The part of [`CorridorWorksBook`] a play save keeps: lines still waiting for material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedWorks {
    pub lines: Vec<SavedLineWorks>,
    pub yards: Vec<SavedWorksYard>,
    #[serde(default)]
    pub searches: Vec<YardSearchRow>,
}

/// One unfinished line. The bill is kept whole: its bridges were priced at build time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLineWorks {
    pub segment_id: u32,
    pub mid: Vec2,
    pub yard: Vec2,
    pub other_bank: Option<Vec2>,
    pub bill: Vec<WorksMaterial>,
    #[serde(default)]
    pub slot: YardSlot,
}

/// One drop-off yard in use. The order sim finds a saved site's stock and runs again by its name
/// and place, so both must come back as they were.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWorksYard {
    pub site: CorridorWorksSite,
    pub name: String,
    /// Where trucks unload (tile units).
    pub centre: Vec2,
    /// Cleared ground; empty when there was no room for any.
    pub tiles: Vec<IVec2>,
    /// Material of finished lines still on the yard's books.
    pub used: BTreeMap<String, f32>,
}

impl CorridorWorksBook {
    /// `yards`: the works sites as they stand.
    #[must_use]
    pub fn to_save<'a>(
        &self,
        network: &CorridorNetwork,
        yards: impl Iterator<
            Item = (&'a CorridorWorksSite, &'a LogisticsOrderSite, Option<&'a SiteStagingArea>, Option<&'a LogisticsOrderSiteId>),
        >,
    ) -> SavedWorks {
        let lines = self
            .works
            .values()
            .filter(|w| network.awaits_works(w.segment_id))
            .map(|w| SavedLineWorks {
                segment_id: w.segment_id,
                mid: w.mid,
                yard: w.yard,
                other_bank: w.other_bank,
                bill: w.bill.clone(),
                slot: w.slot.clone(),
            })
            .collect();
        let yards = yards
            .filter(|(site, ..)| {
                self.open_at(**site).any(|w| !is_lot_works(w.segment_id)) || self.repair_at(**site)
            })
            .map(|(site, order, area, id)| {
                let waiting = self.restored_yards.iter().find(|y| y.site == *site).map(|y| &y.used);
                SavedWorksYard {
                    site: *site,
                    name: order.name.clone(),
                    centre: order.position_m.map_or(site.anchor, |p| Vec2::from(p) / TILE_METRES_GAMEPLAY),
                    tiles: area.map(|a| a.tiles.clone()).unwrap_or_default(),
                    used: waiting.or_else(|| id.and_then(|id| self.used.get(&id.0))).cloned().unwrap_or_default(),
                }
            })
            .collect();
        SavedWorks { lines, yards, searches: self.searches.clone() }
    }

    /// Replaces every bill by a loaded save's (after the network). An unfinished line the save has
    /// no bill for is billed like a new one.
    pub fn restore(&mut self, saved: SavedWorks, network: &CorridorNetwork) {
        let works = saved
            .lines
            .into_iter()
            .filter_map(|l| {
                let seg = network.segment(l.segment_id).filter(|s| s.charged && network.awaits_works(s.id))?;
                let mut w = CorridorWorks {
                    segment_id: seg.id,
                    owner: OwnerId(seg.owner_slot),
                    what: line_label(seg),
                    mid: l.mid,
                    yard: l.yard,
                    other_bank: l.other_bank,
                    length_m: line_length_m(seg),
                    bill: l.bill,
                    last_source: None,
                    site: None,
                    closed: false,
                    slot: l.slot,
                };
                w.closed = w.supplied();
                Some((seg.id, w))
            })
            .collect::<BTreeMap<u32, CorridorWorks>>();
        let revision = self.revision.wrapping_add(1);
        // Taken as standing until the buildings themselves are back.
        let mut depots: Vec<DepotSpot> = Vec::new();
        let main = |w: &CorridorWorks| w.slot.depot.or((w.has_yard() && w.slot.at_depot).then_some(w.yard));
        for (w, at) in works.values().flat_map(|w| main(w).into_iter().chain(w.slot.helpers.iter().copied()).map(move |at| (w, at))) {
            let known = depots.iter().any(|d| d.owner == w.owner && d.at == at);
            if !known {
                depots.push(DepotSpot { owner: w.owner, at, size: Default::default() });
            }
        }
        *self = Self { works, revision, restored_yards: saved.yards, searches: saved.searches, depots, ..Self::default() };
    }

    /// Unfinished lines supplied from `site`'s yard, oldest first.
    pub fn open_at(&self, site: CorridorWorksSite) -> impl Iterator<Item = &CorridorWorks> {
        self.works.values().filter(move |w| w.uses(site))
    }

    /// Whether a road repair, supplied or not, still has this yard: its material stays returnable.
    fn repair_at(&self, site: CorridorWorksSite) -> bool {
        self.works
            .values()
            .any(|w| is_road_repair_works(w.segment_id) && w.owner == site.owner && w.yard == site.anchor)
    }

    /// Hauled material waiting at `site`'s yard for its unfinished lines (cargo, units).
    #[must_use]
    pub fn waiting_at(&self, site: CorridorWorksSite) -> Vec<(String, u32)> {
        merged_bill(None, self.open_at(site))
            .into_iter()
            .filter(|m| !is_local_works_cargo(&m.cargo))
            .map(|m| (m.cargo, m.delivered as u32))
            .collect()
    }
}

/// One bill for a yard: what its finished lines `used`, plus its open lines' needs and deliveries,
/// without what those got at other yards before.
#[must_use]
pub fn merged_bill<'a>(
    used: Option<&BTreeMap<String, f32>>,
    open: impl Iterator<Item = &'a CorridorWorks>,
) -> Vec<WorksMaterial> {
    let mut sum: BTreeMap<String, (f32, f32)> =
        used.into_iter().flatten().map(|(cargo, n)| (cargo.clone(), (*n, *n))).collect();
    for (w, m) in open.flat_map(|w| w.bill.iter().map(move |m| (w, m))) {
        let row = sum.entry(m.cargo.clone()).or_default();
        let before = w.slot.got_before(&m.cargo);
        // A line on hold keeps what it got and asks for no more.
        row.0 += if w.slot.held() { m.delivered } else { m.needed } - before;
        row.1 += m.delivered - before;
    }
    sum.into_iter().map(|(cargo, (needed, delivered))| WorksMaterial { cargo, needed, delivered }).collect()
}

/// Share a yard's deliveries (`total`, finished lines' material included) out to its open lines,
/// first in turn first. A line never loses what it was already credited, and one on hold gets no
/// more. A line that is now supplied closes and its material moves to `used`.
fn credit_lines(
    total: &[WorksMaterial],
    used: &mut BTreeMap<String, f32>,
    open: &mut [&mut CorridorWorks],
) {
    for t in total {
        let here = |w: &CorridorWorks, m: &WorksMaterial| m.delivered - w.slot.got_before(&m.cargo);
        let held: f32 =
            open.iter().flat_map(|w| w.bill.iter().filter(|m| m.cargo == t.cargo).map(|m| here(w, m))).sum();
        let mut free = (t.delivered - used.get(&t.cargo).copied().unwrap_or(0.0) - held).max(0.0);
        for m in open.iter_mut().filter(|w| !w.slot.held()).flat_map(|w| &mut w.bill).filter(|m| m.cargo == t.cargo) {
            let give = free.min(m.needed - m.delivered).max(0.0);
            m.delivered += give;
            free -= give;
        }
    }
    for w in open.iter_mut().filter(|w| w.supplied() && !w.slot.held()) {
        w.closed = true;
        for m in &w.bill {
            *used.entry(m.cargo.clone()).or_default() += m.needed - w.slot.got_before(&m.cargo);
        }
    }
}

/// First supply pass of a yard a load put back: takes over what its finished lines had `used`.
/// Where the order sim did not give the yard all its stock back, `used` is lowered (below zero if
/// need be) so that material credited before the save is not expected on the ground again.
/// `false` while the sim does not list the yard yet.
fn meet_restored_yard(
    restored: &mut Vec<SavedWorksYard>,
    used: &mut BTreeMap<SiteId, BTreeMap<String, f32>>,
    (site, yard): (SiteId, CorridorWorksSite),
    open: &[&mut CorridorWorks],
    snap: &LogisticsOrdersSnapshot,
) -> bool {
    let Some(k) = restored.iter().position(|y| y.site == yard) else {
        return true;
    };
    if snap.site(site).is_none_or(|s| s.name != restored[k].name) {
        return false;
    }
    let mut taken = restored.swap_remove(k).used;
    for m in merged_bill(None, open.iter().map(|w| &**w)).iter().filter(|m| !is_local_works_cargo(&m.cargo)) {
        let spare = on_hand(snap, site, &m.cargo) as f32 - m.delivered;
        let n = taken.entry(m.cargo.clone()).or_default();
        *n = n.min(spare);
    }
    used.insert(site, taken);
    true
}

/// Progress cap per transport edge of an unfinished line (missing ⇒ no cap).
#[derive(Resource, Debug, Default, Clone)]
pub struct CorridorWorksCaps {
    pub by_edge: std::collections::BTreeMap<TransportEdgeId, f32>,
}

/// Materials per metre of line for a corridor kind (cargo, units).
#[must_use]
pub fn line_materials_per_m(kind: &CorridorKind) -> Vec<(String, f32)> {
    let table = crate::infrastructure::road_tier_table();
    match kind {
        CorridorKind::Road { tier, .. } => tier.spec().materials_per_m.clone(),
        CorridorKind::Rail { .. } => table.rail_materials_per_m.clone(),
    }
}

/// Adds `per_m × length_m` of each cargo to `bill`.
pub fn add_to_bill(bill: &mut Vec<(String, f32)>, per_m: &[(String, f32)], length_m: f32) {
    for (cargo, q) in per_m {
        let units = q * length_m;
        if units <= 0.0 {
            continue;
        }
        match bill.iter_mut().find(|(c, _)| c == cargo) {
            Some((_, n)) => *n += units,
            None => bill.push((cargo.clone(), units)),
        }
    }
}

fn line_length_m(seg: &CorridorSegment) -> f32 {
    seg.spans().map(|(a, b)| centre(a).distance(centre(b))).sum::<f32>() * TILE_METRES_GAMEPLAY
}

/// Fallen decks of other lines that `seg` is laid across, and so rebuilds; each water once.
fn fallen_decks_under<'a>(seg: &CorridorSegment, bridges: &'a BridgeBook) -> Vec<&'a BridgeRecord> {
    let mut under: Vec<&BridgeRecord> = Vec::new();
    for b in &bridges.bridges {
        if b.is_overpass || b.rail != seg.kind.is_rail() || b.segment_id == seg.id || b.fallen_sections() == 0 {
            continue;
        }
        let counted = under.iter().any(|o| o.overlaps(b.a, b.b))
            || bridges
                .bridges
                .iter()
                .any(|own| own.segment_id == seg.id && own.fallen_sections() > 0 && own.overlaps(b.a, b.b));
        if !counted && seg.spans().any(|(p, q)| b.carries(centre(p), centre(q))) {
            under.push(b);
        }
    }
    under
}

/// The bill a line `a`-`b` of `kind` would get if it were laid now.
#[must_use]
pub(super) fn bill_if_laid(
    network: &CorridorNetwork,
    bridges: &BridgeBook,
    kind: CorridorKind,
    a: crate::strategic::BuildSiteTile,
    b: crate::strategic::BuildSiteTile,
) -> Vec<(String, f32)> {
    let mut with_line = network.clone();
    let id = with_line.add_segment(kind, a, b);
    let line = id.and_then(|id| with_line.segment(id));
    line.map_or_else(Vec::new, |seg| line_bill(seg, bridges))
}

/// The whole bill of a line: its surface, its own bridges and the fallen decks it rebuilds, in
/// whole units. Over a fallen deck it pays that deck, however the water stands now.
fn line_bill(seg: &CorridorSegment, bridges: &BridgeBook) -> Vec<(String, f32)> {
    let mut bill = Vec::new();
    add_to_bill(&mut bill, &line_materials_per_m(&seg.kind), line_length_m(seg));
    let rebuilt = fallen_decks_under(seg, bridges);
    let own = bridges
        .bridges
        .iter()
        .filter(|b| b.segment_id == seg.id && !rebuilt.iter().any(|r| r.overlaps(b.a, b.b)));
    for b in own.chain(rebuilt.iter().copied()) {
        add_to_bill(&mut bill, &b.bridge_type.spec().materials_per_m, b.length_m());
    }
    bill.iter_mut().for_each(|(_, n)| *n = n.ceil());
    bill
}

/// What an undone line leaves for its redo (cargo, units); call before the lines in `undone`
/// (one undo step) are removed. Undo itself refunds nothing to any stock: material built in or
/// waiting at a yard of its own is remembered here and only a redo gets it back. Hauled material
/// at a yard that other lines keep open stays there for them, so it is not remembered too. The
/// material of the line's own fallen bridges is lost with them.
#[must_use]
pub fn kept_after_undo(
    network: &CorridorNetwork,
    works: &CorridorWorksBook,
    bridges: &BridgeBook,
    segment_id: u32,
    undone: &[u32],
) -> Vec<(String, f32)> {
    let Some(seg) = network.segment(segment_id) else {
        return Vec::new();
    };
    let row = works.works.get(&segment_id);
    let yard_stays = row.is_some_and(|r| {
        !r.closed
            && works.works.values().any(|w| {
                !w.closed && w.owner == r.owner && w.yard == r.yard && !undone.contains(&w.segment_id)
            })
    });
    let mut kept = line_bill(seg, bridges);
    // No works row on an uncharged line: it is finished and paid (a loaded save).
    if let Some(row) = row {
        for (cargo, n) in &mut kept {
            let m = row.bill.iter().find(|m| m.cargo == *cargo);
            let (needed, delivered) = m.map_or((0.0, 0.0), |m| (m.needed, m.delivered));
            let hauled = if yard_stays { 0.0 } else { delivered };
            *n = (*n - needed).max(0.0) + hauled;
        }
    } else if seg.charged {
        kept.clear();
    }
    for b in bridges.bridges.iter().filter(|b| b.segment_id == segment_id && b.fallen_sections() > 0) {
        for (cargo, per_m) in &b.bridge_type.spec().materials_per_m {
            if let Some((_, n)) = kept.iter_mut().find(|(c, _)| c == cargo) {
                *n = (*n - (per_m * b.length_m()).ceil()).max(0.0);
            }
        }
    }
    kept.retain(|(_, n)| *n > 0.0);
    kept
}

/// Takes what a redone line already had off its `bill`. A fallen bridge under the line is not
/// covered: the deck material must be brought again, or redo would rebuild it for nothing.
fn apply_kept(bill: &mut [(String, f32)], seg: &CorridorSegment, network: &CorridorNetwork, bridges: &BridgeBook) {
    let kept = network.kept(seg.id);
    if kept.is_empty() {
        return;
    }
    let over_fallen = bridges.bridges.iter().any(|b| {
        !b.is_overpass
            && b.rail == seg.kind.is_rail()
            && b.fallen_sections() > 0
            && seg.spans().any(|(p, q)| b.carries(centre(p), centre(q)))
    });
    let mut deck = Vec::new();
    if over_fallen {
        for b in bridges.bridges.iter().filter(|b| b.segment_id == seg.id) {
            add_to_bill(&mut deck, &b.bridge_type.spec().materials_per_m, b.length_m());
        }
    }
    for (cargo, needed) in bill {
        let have = kept.iter().find(|(c, _)| c == cargo).map_or(0.0, |(_, n)| *n);
        let blocked = deck.iter().find(|(c, _)| c == cargo).map_or(0.0, |(_, n)| n.ceil());
        let open = (*needed - have.min((*needed - blocked).max(0.0))).max(0.0);
        // Joins can shift a relaid line's length by a rounding unit.
        *needed = if open <= 1.0 { 0.0 } else { open };
    }
}

fn centre(t: crate::strategic::BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

fn line_label(seg: &CorridorSegment) -> String {
    seg.kind.road_tier().map_or("Railway", |tier| tier.label()).to_owned()
}

/// Where a line's material is unloaded (tile units), and the same on the far bank of a bridged line.
/// Never a point where lines meet (the line's own ends, or `busy`) while the line has another one:
/// trucks standing there would block the crossing. A bridged line unloads between its end and the
/// deck, so the works never need the bridge they build.
fn unload_points(pts: &[Vec2], decks: &[(Vec2, Vec2)], busy: &dyn Fn(Vec2) -> bool) -> (Vec2, Option<Vec2>) {
    /// Clear of the deck and the water's edge.
    const DECK_CLEAR_TILES: f32 = 1.0;
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else {
        return (Vec2::ZERO, None);
    };
    let inner = 1..pts.len() - 1;
    let pick = |wanted: usize, ok: &dyn Fn(usize) -> bool| {
        inner.clone().filter(|i| ok(*i) && !busy(pts[*i])).min_by_key(|i| (i.abs_diff(wanted), *i)).map(|i| pts[i])
    };
    if decks.is_empty() || pts.len() < 2 {
        let middle = pts.len() / 2;
        return (pick(middle, &|_| true).unwrap_or(pts[middle]), None);
    }
    let mut along = vec![0.0_f32];
    for w in pts.windows(2) {
        along.push(along[along.len() - 1] + w[0].distance(w[1]));
    }
    // Distance along the line of the place nearest `p`.
    let place = |p: Vec2| {
        pts.windows(2)
            .zip(&along)
            .map(|(w, s)| {
                let d = w[1] - w[0];
                let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (p.distance(w[0] + d * t), s + d.length() * t)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0.0, |x| x.1)
    };
    let ends = decks.iter().flat_map(|(a, b)| [place(*a), place(*b)]);
    let (lo, hi) = ends.fold((f32::INFINITY, 0.0_f32), |(lo, hi), s| (lo.min(s), hi.max(s)));
    let near = |i: usize| along[i] < lo - DECK_CLEAR_TILES;
    let far = |i: usize| along[i] > hi + DECK_CLEAR_TILES;
    let near_last = (0..pts.len()).rev().find(|i| near(*i)).unwrap_or(0);
    let far_first = (0..pts.len()).find(|i| far(*i)).unwrap_or(pts.len() - 1);
    (
        pick(near_last.div_ceil(2), &near).unwrap_or(first),
        Some(pick((far_first + pts.len() - 1) / 2, &far).unwrap_or(last)),
    )
}

/// `p`, or solid ground when `p` is where the line's own bridge meets another line's: that joint is
/// out in the water, so nothing can be unloaded there. The bank is then at the far side of the other
/// bridge: the nearest road point clear of every deck on the lines whose bridges join up from `p`.
fn off_joined_bridges(
    p: Vec2,
    own: u32,
    network: &CorridorNetwork,
    bridges: &BridgeBook,
    busy: &dyn Fn(Vec2) -> bool,
) -> Vec2 {
    /// Decks whose ends are this close (tiles) join up.
    const JOINED_TILES: f32 = 0.25;
    const DECK_CLEAR_TILES: f32 = 1.0;
    let water: Vec<_> = bridges.bridges.iter().filter(|b| !b.is_overpass).collect();
    let Some(mine) = water.iter().find(|b| b.segment_id == own && b.distance_to(p) < JOINED_TILES) else {
        return p;
    };
    let mut joints = vec![p];
    let mut joined: Vec<u32> = Vec::new();
    while let Some(joint) = joints.pop() {
        for b in water.iter().filter(|b| b.segment_id != own && b.rail == mine.rail) {
            if !joined.contains(&b.segment_id) && b.distance_to(joint) < JOINED_TILES {
                joined.push(b.segment_id);
                joints.extend([b.a, b.b]);
            }
        }
    }
    joined
        .iter()
        .filter_map(|id| network.segment(*id))
        .flat_map(|s| s.nodes.iter().copied().map(centre))
        .filter(|n| water.iter().all(|b| b.distance_to(*n) > DECK_CLEAR_TILES))
        .min_by(|x, y| busy(*x).cmp(&busy(*y)).then(x.distance(p).total_cmp(&y.distance(p))))
        .unwrap_or(p)
}

/// The works of a truck lot or a paving, unloaded on its own ground.
/// `before`: what a save says had been delivered (cargo, units).
fn lot_works(lot: &WaitingLot, before: &[(String, f32)]) -> CorridorWorks {
    let had = |cargo: &str| before.iter().find(|(c, _)| c == cargo).map_or(0.0, |(_, n)| *n);
    CorridorWorks {
        segment_id: lot.works_id,
        owner: lot.owner(),
        what: if lot.upgrade { "Yard paving" } else { "Truck lot" }.to_owned(),
        mid: lot.anchor(),
        yard: lot.anchor(),
        other_bank: None,
        // The long side, for the yard card.
        length_m: lot.plan.size().max_element() as f32 * TILE_METRES_GAMEPLAY,
        bill: lot
            .bill()
            .into_iter()
            .map(|(cargo, needed)| {
                let needed = needed as f32;
                WorksMaterial { delivered: had(&cargo).clamp(0.0, needed), cargo, needed }
            })
            .collect(),
        last_source: None,
        site: None,
        closed: false,
        slot: YardSlot::default(),
    }
}

/// New charged lines get their bill (line surface + their bridges); removed lines drop theirs.
/// Truck lots waiting for material are billed too, called-off ones no longer, and so are road repairs.
/// Runs after bridge registration so a line's bridges are known.
pub fn register_corridor_works_system(
    network: Res<CorridorNetwork>,
    bridges: Res<BridgeBook>,
    mut book: ResMut<CorridorWorksBook>,
    lots: Option<Res<LotPlanQueue>>,
    repairs: Option<Res<RoadRepairQueue>>,
    choice: Option<Res<RoadDepotChoice>>,
) {
    if !network.is_changed()
        && !bridges.is_changed()
        && !lots.as_ref().is_some_and(|l| l.is_changed())
        && !repairs.as_ref().is_some_and(|r| r.is_changed())
    {
        return;
    }
    let repairs = repairs.as_ref().map_or(&[][..], |r| r.jobs.as_slice());
    let waiting = lots.as_ref().map_or(&[][..], |l| l.waiting.as_slice());
    let before = book.works.len();
    book.works.retain(|id, _| {
        if is_lot_works(*id) {
            waiting.iter().any(|l| l.works_id == *id && !l.closing)
        } else if is_road_repair_works(*id) {
            repairs.iter().any(|r| r.works_id == *id)
        } else {
            network.segment(*id).is_some()
        }
    });
    book.returned.retain(|id| {
        waiting.iter().any(|l| l.works_id == *id) || repairs.iter().any(|r| r.closing && r.works_id == *id)
    });
    let mut changed = book.works.len() != before;
    for lot in waiting.iter().filter(|l| !l.closing) {
        if !book.works.contains_key(&lot.works_id) {
            let before = lots.as_ref().and_then(|l| l.delivered_before.get(&lot.works_id));
            book.works.insert(lot.works_id, lot_works(lot, before.map_or(&[][..], Vec::as_slice)));
            changed = true;
        }
    }
    for job in repairs {
        if !book.works.contains_key(&job.works_id) {
            if let Some(row) = job.works_row() {
                book.works.insert(job.works_id, row);
                changed = true;
            }
        }
    }
    // A called-off repair asks for nothing more; what it had is free for other works at its yard.
    for job in repairs.iter().filter(|j| j.closing) {
        if book.works.get(&job.works_id).is_none_or(|w| w.bill.is_empty()) {
            continue;
        }
        let CorridorWorksBook { works, used, .. } = &mut *book;
        let Some(row) = works.get_mut(&job.works_id) else {
            continue;
        };
        if let Some(used) = row.site.filter(|_| row.closed).and_then(|s| used.get_mut(&s)) {
            for m in &row.bill {
                if let Some(n) = used.get_mut(&m.cargo) {
                    *n -= m.needed;
                }
            }
        }
        row.bill.clear();
        row.closed = true;
        changed = true;
    }
    let fresh: Vec<&CorridorSegment> =
        network.segments.iter().filter(|s| s.charged && !book.works.contains_key(&s.id)).collect();
    let junctions: Vec<Vec2> =
        if fresh.is_empty() { Vec::new() } else { network.road_junction_tiles().into_iter().map(centre).collect() };
    for seg in fresh {
        let pts: Vec<Vec2> = seg.nodes.iter().copied().map(centre).collect();
        let length_m = line_length_m(seg);
        let mut bill = line_bill(seg, &bridges);
        apply_kept(&mut bill, seg, &network, &bridges);
        let paid = bill.iter().all(|(_, n)| *n <= 0.0);
        let decks: Vec<(Vec2, Vec2)> =
            bridges.bridges.iter().filter(|b| b.segment_id == seg.id).map(|b| (b.a, b.b)).collect();
        let busy = |p: Vec2| junctions.iter().any(|j| j.distance(p) < 0.5);
        let (mid, other_bank) = unload_points(&pts, &decks, &busy);
        let ashore = |p: Vec2| off_joined_bridges(p, seg.id, &network, &bridges, &busy);
        let (mid, other_bank) = (ashore(mid), other_bank.map(ashore));
        let owner = OwnerId(seg.owner_slot);
        let turn = book.works.values().map(|w| w.slot.turn).max().map_or(0, |t| t.saturating_add(1));
        let depot = choice.as_ref().and_then(|c| c.0).filter(|at| owner == OwnerId::PLAYER && book.is_depot(owner, *at));
        book.works.insert(
            seg.id,
            CorridorWorks {
                segment_id: seg.id,
                owner,
                what: line_label(seg),
                mid,
                yard: mid,
                other_bank,
                length_m,
                bill: bill
                    .into_iter()
                    .map(|(cargo, needed)| WorksMaterial { cargo, needed, delivered: 0.0 })
                    .collect(),
                last_source: None,
                site: None,
                closed: paid,
                // `assign_works_yards_system` starts it and finds its depot.
                slot: YardSlot { waits: !paid, turn, depot, by_hand: depot.is_some(), ..default() },
            },
        );
        changed = true;
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Depot the player's next roads are built from; `None`: the nearest one that finds them.
/// Written by the road sheet.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadDepotChoice(pub Option<Vec2>);

/// The order-sim endpoint of one line being built (where its material is unloaded).
#[derive(Component, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorridorWorksSite {
    pub owner: OwnerId,
    /// [`CorridorWorks::yard`] of its line, which stays while the tipping place moves along.
    pub anchor: Vec2,
}

/// Takes the old world's works sites away on a play load, before the order sim gives its saved sites
/// out again: the yards of the loaded lines are spawned anew.
pub fn clear_corridor_works_sites_on_play_load(
    mut commands: Commands,
    flag: Res<crate::io::save::PlayHydrateResetRequested>,
    sites: Query<Entity, With<CorridorWorksSite>>,
) {
    if flag.0 {
        for e in &sites {
            commands.entity(e).despawn();
        }
    }
}

/// One works site per line being built: spawned where its trucks tip, despawned when no open line uses
/// it (supplied or removed, or unloading on another bank now). A truck lot's site
/// stands on the lot itself, and stays until the lot is laid or its material is back in stock.
pub fn sync_corridor_works_sites_system(
    mut commands: Commands,
    book: Res<CorridorWorksBook>,
    sites: Query<(Entity, &CorridorWorksSite, &LogisticsOrderSite)>,
    network: Res<CorridorNetwork>,
    lots: Option<Res<LotPlanQueue>>,
) {
    let waiting = lots.as_ref().map_or(&[][..], |l| l.waiting.as_slice());
    // By name as well: a yard's paving unloads where the lot itself once did.
    let stands = |l: &WaitingLot, site: &CorridorWorksSite, order: &LogisticsOrderSite| {
        l.anchor() == site.anchor && l.owner() == site.owner && l.site_name() == order.name
    };
    // A load may take a lot's site away after the last change was seen here.
    let all_stand = waiting.iter().all(|l| sites.iter().any(|(_, s, o)| stands(l, s, o)));
    if !book.is_changed() && !lots.as_ref().is_some_and(|l| l.is_changed()) && all_stand {
        return;
    }
    let mut have = Vec::new();
    let mut have_lots: Vec<u32> = Vec::new();
    for (entity, site, order_site) in &sites {
        if let Some(lot) = waiting.iter().find(|l| stands(l, site, order_site)) {
            have_lots.push(lot.works_id);
        } else if book.open_at(*site).any(|w| !is_lot_works(w.segment_id))
            || book.repair_at(*site)
            || book.is_closing(*site)
        {
            have.push(*site);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for lot in waiting.iter().filter(|l| !have_lots.contains(&l.works_id)) {
        let anchor = lot.anchor();
        let at_m = anchor * TILE_METRES_GAMEPLAY;
        let mut site = commands.spawn((
            Name::new(lot.site_name()),
            CorridorWorksSite { owner: lot.owner(), anchor },
            LogisticsOrderSite {
                name: lot.site_name(),
                owner: lot.owner(),
                role: SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
        // A yard being paved already has its pad.
        if !lot.upgrade {
            site.insert((SiteStagingArea { tiles: lot.plan.tiles(), centre: anchor }, SiteAccessTrack::default()));
        }
    }
    let mut fresh: Vec<(CorridorWorksSite, &CorridorWorks)> = Vec::new();
    let wants_yard = |w: &&CorridorWorks| {
        !is_lot_works(w.segment_id) && !w.slot.waits && (!w.closed || is_road_repair_works(w.segment_id))
    };
    for w in book.works.values().filter(wants_yard) {
        let site = CorridorWorksSite { owner: w.owner, anchor: w.yard };
        if !have.contains(&site) {
            have.push(site);
            fresh.push((site, w));
        }
    }
    for (works_site, first) in fresh {
        let first_line = first.segment_id;
        let saved = book.restored_yards.iter().find(|y| y.site == works_site);
        // Only a yard from an old save has ground of its own.
        let yard = saved
            .filter(|s| !s.tiles.is_empty())
            .map(|s| SiteStagingArea { tiles: s.tiles.clone(), centre: s.centre });
        let at = saved.map(|s| s.centre).unwrap_or_else(|| {
            let line = network.segment(first_line).filter(|_| first.slot.tips);
            line.map_or(works_site.anchor, |seg| road_tip::tip_of(first, seg, 0.0))
        });
        let at_m = at * TILE_METRES_GAMEPLAY;
        let new_name = || match works_site.anchor.floor().as_ivec2() {
            at if is_road_repair_works(first_line) => format!("Road repair {},{}", at.x, at.y),
            _ => format!("Works {first_line}"),
        };
        let name = saved.map_or_else(new_name, |s| s.name.clone());
        let mut site = commands.spawn((
            Name::new(format!("Corridor works {first_line}")),
            works_site,
            LogisticsOrderSite {
                name,
                owner: works_site.owner,
                role: SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
        if let Some(yard) = yard {
            site.insert((yard, SiteAccessTrack::default()));
        }
    }
}

/// A one-off run to send to a works site.
#[derive(Clone, Debug, PartialEq)]
pub struct WorksRun {
    pub source: SiteId,
    pub cargo: String,
    pub quantity: u32,
}

/// Units of `cargo` on hand at `site`.
#[must_use]
fn on_hand(snap: &LogisticsOrdersSnapshot, site: SiteId, cargo: &str) -> u32 {
    snap.site(site)
        .and_then(|s| s.stock.iter().find(|r| r.cargo == cargo))
        .map_or(0, |r| r.on_hand)
}

/// Units of `cargo` still on the way to `site` (open orders, loaded or not).
#[must_use]
fn on_the_way(snap: &LogisticsOrdersSnapshot, site: SiteId, cargo: &str) -> u32 {
    snap.orders
        .iter()
        .filter(|o| o.sink == site && o.cargo == cargo && !o.status.is_terminal())
        .map(|o| o.remaining)
        .sum()
}

/// Units of `cargo` at `site` that open one-off runs will still fetch, no truck on them yet: the
/// stock row does not show them as reserved. Without this one small pile was promised again to a
/// new run each time the orders were read.
fn promised_out(snap: &LogisticsOrdersSnapshot, site: SiteId, cargo: &str) -> u32 {
    snap.orders
        .iter()
        .filter(|o| o.source == site && o.cargo == cargo && !o.standing && !o.status.is_terminal())
        .map(|o| o.remaining.saturating_sub(o.in_flight))
        .sum()
}

/// The owner's nearest site with free `cargo` (stock not promised or already asked for), and how much.
fn nearest_free_stock(
    owner: OwnerId,
    mid_m: Vec2,
    cargo: &str,
    snap: &LogisticsOrdersSnapshot,
    works_sites: &[SiteId],
    asked: &HashMap<(SiteId, String), u32>,
) -> Option<(SiteId, u32)> {
    snap.sites
        .iter()
        .filter(|s| s.owner == owner && !works_sites.contains(&s.id))
        // Felled wood is already ordered to the depot; works draw it from there. What lies at another
        // building site or repair is for that one.
        .filter(|s| !matches!(s.role, SiteRole::Clearing | SiteRole::Construction))
        .filter_map(|s| {
            let row = s.stock.iter().find(|r| r.cargo == cargo)?;
            let a = asked.get(&(s.id, cargo.to_owned())).copied().unwrap_or(0);
            let promised = row.reserved_out + promised_out(snap, s.id, cargo) + a;
            let free = row.on_hand.saturating_sub(promised);
            (free > 0).then(|| (s.id, free, Vec2::from(s.world_xz).distance(mid_m)))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
        .map(|(id, free, _)| (id, free))
}

/// Runs to `site` stuck at a source that has run out while another of the owner's sites has the
/// cargo free: calling them off lets the bill ask there. None is loaded or on the road.
fn runs_to_send_elsewhere(
    owner: OwnerId,
    mid_tiles: Vec2,
    site: SiteId,
    snap: &LogisticsOrdersSnapshot,
    works_sites: &[SiteId],
    asked: &HashMap<(SiteId, String), u32>,
) -> Vec<(crate::economy::logistics::orders::model::OrderId, String)> {
    snap.orders
        .iter()
        .filter(|o| o.sink == site && !o.standing && o.in_flight == 0)
        .filter(|o| o.status == OrderStatus::Waiting(WaitReason::SourceEmpty))
        // An entry for this yard means it already asked for or called off runs of this cargo
        // since the snapshot was taken.
        .filter(|o| !asked.contains_key(&(site, o.cargo.clone())))
        .filter(|o| {
            nearest_free_stock(owner, mid_tiles * TILE_METRES_GAMEPLAY, &o.cargo, snap, works_sites, asked)
                .is_some_and(|(s, _)| s != o.source)
        })
        .map(|o| (o.id, o.cargo.clone()))
        .collect()
}

/// Runs to send for a works bill (corridor or power): nearest owner stock for each short cargo.
#[must_use]
pub fn plan_works_runs_for(
    owner: OwnerId,
    mid_tiles: Vec2,
    bill: &[WorksMaterial],
    site: SiteId,
    snap: &LogisticsOrdersSnapshot,
    works_sites: &[SiteId],
    asked: &HashMap<(SiteId, String), u32>,
) -> Vec<WorksRun> {
    let mid_m = mid_tiles * TILE_METRES_GAMEPLAY;
    let mut runs = Vec::new();
    for m in bill.iter().filter(|m| m.delivered + 1e-3 < m.needed) {
        // Labour is local crew time — never trucked (facility_inputs: not a stock buffer).
        if is_local_works_cargo(&m.cargo) {
            continue;
        }
        let covered = m.delivered.ceil() as u32
            + on_the_way(snap, site, &m.cargo)
            + asked.get(&(site, m.cargo.clone())).copied().unwrap_or(0);
        let short = (m.needed.ceil() as u32).saturating_sub(covered);
        if short == 0 {
            continue;
        }
        if let Some((source, free)) = nearest_free_stock(owner, mid_m, &m.cargo, snap, works_sites, asked) {
            runs.push(WorksRun {
                source,
                cargo: m.cargo.clone(),
                quantity: short.min(free).min(MAX_RUN_UNITS),
            });
        }
    }
    runs
}

/// Runs to send for one corridor line (wrapper over [`plan_works_runs_for`]).
#[must_use]
pub fn plan_works_runs(
    w: &CorridorWorks,
    site: SiteId,
    snap: &LogisticsOrdersSnapshot,
    works_sites: &[SiteId],
    asked: &HashMap<(SiteId, String), u32>,
) -> Vec<WorksRun> {
    plan_works_runs_for(w.owner, w.mid, &w.bill, site, snap, works_sites, asked)
}

/// One open works bill being supplied (corridor line, power link, site upgrade): the shared kernel
/// every works book runs per row, so the protocol lives once ([`supply_works_bill`]).
pub struct WorksBillRow<'a> {
    pub owner: OwnerId,
    pub mid: Vec2,
    pub bill: &'a mut Vec<WorksMaterial>,
    pub last_source: &'a mut Option<SiteId>,
    pub closed: &'a mut bool,
}

/// Shared inputs of one supply pass over a works book.
pub struct WorksSupplyPass<'a, 'w> {
    pub snap: &'a LogisticsOrdersSnapshot,
    /// Every works site of this book (never picked as a source).
    pub works_sites: &'a [SiteId],
    /// Runs sent since the snapshot refreshed (not in it yet).
    pub asked: &'a mut HashMap<(SiteId, String), u32>,
    pub requests: &'a mut MessageWriter<'w, LogisticsOrderRequest>,
}

/// Book what has unloaded at `site` for this bill and send one-off runs for the rest; a supplied
/// bill cancels its leftover runs and closes. Returns `(changed, units ordered)`.
pub fn supply_works_bill(row: WorksBillRow<'_>, site: SiteId, pass: &mut WorksSupplyPass<'_, '_>) -> (bool, f32) {
    let snap = pass.snap;
    let mut changed = false;
    // Delivered = unloaded at the works site (nothing is drawn from it until the bill closes).
    // Labour is local crew — mark delivered immediately so caps are not stuck on Labour.
    for m in row.bill.iter_mut() {
        if is_local_works_cargo(&m.cargo) {
            if m.delivered + 1e-3 < m.needed {
                m.delivered = m.needed;
                changed = true;
            }
            continue;
        }
        let here = (on_hand(snap, site, &m.cargo) as f32).min(m.needed);
        if here > m.delivered {
            m.delivered = here;
            changed = true;
        }
    }
    let supplied = row
        .bill
        .iter()
        .filter(|m| m.needed > 0.0)
        .all(|m| m.delivered + 1e-4 * m.needed.max(1.0) >= m.needed);
    if supplied {
        for o in snap.orders.iter().filter(|o| o.sink == site && !o.status.is_terminal()) {
            pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
        }
        *row.closed = true;
        return (true, 0.0);
    }
    for (order, cargo) in runs_to_send_elsewhere(row.owner, row.mid, site, snap, pass.works_sites, pass.asked) {
        pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order }));
        pass.asked.entry((site, cargo)).or_insert(0);
    }
    let mut ordered = 0.0;
    for run in plan_works_runs_for(row.owner, row.mid, row.bill, site, snap, pass.works_sites, pass.asked) {
        *row.last_source = Some(run.source);
        ordered += run.quantity as f32;
        send_works_run(row.owner, site, run, pass);
        changed = true;
    }
    (changed, ordered)
}

/// Asks for one run to a works site and notes it until the snapshot shows it.
fn send_works_run(owner: OwnerId, site: SiteId, run: WorksRun, pass: &mut WorksSupplyPass<'_, '_>) {
    *pass.asked.entry((run.source, run.cargo.clone())).or_insert(0) += run.quantity;
    *pass.asked.entry((site, run.cargo.clone())).or_insert(0) += run.quantity;
    pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CreateOneOffRun {
        owner,
        source: run.source,
        sink: site,
        cargo: CargoKind::new(run.cargo),
        quantity: run.quantity,
        priority: Priority::Normal,
        vehicle_cap: None,
    }));
}

/// Where a cut-off yard moves to: every open run to it is waiting for a way there, nothing has been
/// unloaded or is on the road, and one of its lines carries a bridge. That line's own bank first,
/// then its other one (swapped on the line). The whole yard moves, so its lines stay together.
fn move_to_other_bank(open: &mut [&mut CorridorWorks], site: SiteId, snap: &LogisticsOrdersSnapshot) -> bool {
    let stocked = snap.site(site).is_some_and(|s| s.stock.iter().any(|r| r.on_hand > 0));
    if stocked || !no_way_to_yard(site, snap) {
        return false;
    }
    let Some(bridge) = open.iter_mut().find(|w| w.other_bank.is_some()) else {
        return false;
    };
    if bridge.yard == bridge.mid {
        let own = bridge.mid;
        bridge.mid = bridge.other_bank.replace(own).unwrap_or(own);
    }
    let to = bridge.mid;
    for w in open.iter_mut() {
        w.yard = to;
        w.site = None;
    }
    true
}

/// Every open run to `site` is waiting for a way there; none has delivered or is on the road.
#[must_use]
fn no_way_to_yard(site: SiteId, snap: &LogisticsOrdersSnapshot) -> bool {
    let mut open = snap.orders.iter().filter(|o| o.sink == site && !o.status.is_terminal()).peekable();
    open.peek().is_some()
        && open.all(|o| {
            o.delivered == 0 && o.in_flight == 0 && matches!(o.status, OrderStatus::Waiting(WaitReason::Unreachable))
        })
}

/// Empty a called-off works site: its runs are cancelled (loaded trucks still unload there) and what
/// it holds goes to the owner's nearest depot. True once nothing is left there or on its way. With
/// no depot standing the material waits where it is.
pub(crate) fn send_material_back(owner: OwnerId, site: SiteId, pass: &mut WorksSupplyPass<'_, '_>) -> bool {
    let snap = pass.snap;
    let Some(row) = snap.site(site) else {
        return false;
    };
    let mut coming = pass.asked.keys().any(|(s, _)| *s == site);
    for o in snap.orders.iter().filter(|o| o.sink == site && !o.status.is_terminal()) {
        coming = true;
        if o.status != OrderStatus::Cancelling {
            pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
        }
    }
    if row.stock.iter().all(|r| r.on_hand == 0) {
        return !coming;
    }
    let here = Vec2::from(row.world_xz);
    let depot = snap
        .sites
        .iter()
        .filter(|s| s.owner == owner && s.role == SiteRole::Depot)
        .min_by(|a, b| Vec2::from(a.world_xz).distance(here).total_cmp(&Vec2::from(b.world_xz).distance(here)));
    if let Some(depot) = depot {
        pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::ReturnStock { from: site, to: depot.id }));
    }
    false
}

/// Books what has unloaded at each yard, sends one-off runs for the rest and shares deliveries out
/// to the yard's lines. A supplied line closes; the last one cancels leftover runs and the yard goes.
/// Called-off truck lots and road repairs get their material sent back instead.
pub fn supply_corridor_works_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<CorridorWorksBook>,
    sites: Query<(&CorridorWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<HashMap<(SiteId, String), u32>>,
    lots: Option<Res<LotPlanQueue>>,
    repairs: Option<Res<RoadRepairQueue>>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else {
        return;
    };
    // Runs sent since the snapshot last refreshed are not in it yet.
    if snapshot.is_changed() {
        asked.clear();
    }
    let called_off: Vec<WaitingLot> =
        lots.iter().flat_map(|l| l.waiting.iter()).filter(|l| l.closing).copied().collect();
    let cancelled: Vec<_> = repairs.iter().flat_map(|r| &r.jobs).filter(|j| j.closing).collect();
    let repairs_off: Vec<(u32, OwnerId, Vec2)> = cancelled
        .iter()
        .filter(|j| !book.returned.contains(&j.works_id))
        .filter_map(|j| book.works.get(&j.works_id).filter(|w| w.closed))
        .map(|w| (w.segment_id, w.owner, w.yard))
        .collect();
    let idle = called_off.is_empty()
        && repairs_off.is_empty()
        && book.closing.is_empty()
        && book.works.values().all(|w| w.closed);
    if clock.due == 0 || idle {
        return;
    }
    let yards: BTreeMap<SiteId, CorridorWorksSite> = sites.iter().map(|(w, id)| (id.0, *w)).collect();
    let works_sites: Vec<SiteId> = yards.keys().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    let mut ordered = 0.0;
    let mut changed = false;
    // Only a real change may mark the book (it re-lays yards and the caps).
    let CorridorWorksBook { works, used, restored_yards, returned, closing, .. } =
        book.bypass_change_detection();
    used.retain(|site, _| yards.contains_key(site));
    for lot in called_off.iter().filter(|l| !returned.contains(&l.works_id)).copied().collect::<Vec<_>>() {
        let site = yards.iter().find(|(_, y)| y.owner == lot.owner() && y.anchor == lot.anchor()).map(|(id, _)| *id);
        if site.is_some_and(|site| send_material_back(lot.owner(), site, &mut pass)) {
            returned.insert(lot.works_id);
            changed = true;
        }
    }
    for (id, owner, at) in repairs_off {
        // Other works at the same yard keep the material there.
        let shared = works.values().any(|w| {
            let live = !w.closed
                || (is_road_repair_works(w.segment_id) && cancelled.iter().all(|j| j.works_id != w.segment_id));
            w.segment_id != id && w.owner == owner && w.yard == at && live
        });
        let site = yards.iter().find(|(_, y)| y.owner == owner && y.anchor == at).map(|(id, _)| *id);
        if shared || site.is_none_or(|site| send_material_back(owner, site, &mut pass)) {
            returned.insert(id);
            changed = true;
        }
    }
    let (settled, coming) = settle_closing_yards(closing, works, used, &yards, &mut pass);
    changed |= settled;
    // The first job in turn asks for material and trucks first.
    let mut in_turn: Vec<(u32, SiteId, CorridorWorksSite)> = yards
        .iter()
        .filter_map(|(&id, &yard)| Some((works.values().filter(|w| w.uses(yard)).map(|w| w.slot.turn).min()?, id, yard)))
        .collect();
    in_turn.sort_by_key(|(turn, id, _)| (*turn, *id));
    for (_, site, yard) in in_turn {
        let mut open: Vec<&mut CorridorWorks> = works.values_mut().filter(|w| w.uses(yard)).collect();
        open.sort_by_key(|w| (w.slot.turn, w.segment_id));
        // A lot's row meets its site: material the row counts from a save but the site does not hold
        // is noted as used below zero, so it is not waited for again.
        let unmet = lots
            .iter()
            .flat_map(|l| l.waiting.iter())
            .find(|l| l.works_id == open[0].segment_id && open[0].site != Some(site));
        if let Some(lot) = unmet {
            if snapshot.0.site(site).is_none_or(|s| s.name != lot.site_name()) {
                continue;
            }
            let missing = open[0]
                .bill
                .iter()
                .map(|m| (m.cargo.clone(), (on_hand(&snapshot.0, site, &m.cargo) as f32 - m.delivered).min(0.0)))
                .collect();
            used.insert(site, missing);
        }
        for w in open.iter_mut().filter(|w| w.site != Some(site)) {
            w.site = Some(site);
            changed = true;
        }
        if !meet_restored_yard(restored_yards, used, (site, yard), &open, &snapshot.0) {
            continue;
        }
        if move_to_other_bank(&mut open, site, &snapshot.0) {
            changed = true;
            continue;
        }
        if open.iter().any(|w| w.slot.recall) {
            for w in open.iter_mut() {
                w.slot.recall = false;
            }
            for o in snapshot.0.orders.iter().filter(|o| o.sink == site && !o.status.is_terminal()) {
                pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
            }
        }
        if open.iter().all(|w| w.slot.held()) {
            // Loaded trucks still unload; what they bring is credited when a line goes on.
            continue;
        }
        // One bill per yard: a run on its way there is counted once, whichever line it ends up in.
        let mut bill = merged_bill(used.get(&site), open.iter().map(|w| &**w));
        let (mut source, mut supplied) = (None, false);
        let row = WorksBillRow {
            owner: yard.owner,
            // The depot itself first, then what is nearest to it.
            mid: open[0].slot.depot.unwrap_or(yard.anchor),
            bill: &mut bill,
            last_source: &mut source,
            closed: &mut supplied,
        };
        // Loads on their way to the yard this one replaced need not be sent again.
        let elsewhere = || coming.iter().filter(|(to, ..)| *to == yard);
        for (_, cargo, n) in elsewhere() {
            *pass.asked.entry((site, cargo.clone())).or_insert(0) += n;
        }
        let mut helped = 0.0;
        for run in road_share::helper_runs(yard.owner, &open[0].slot.helpers, row.bill, site, &pass) {
            helped += run.quantity as f32;
            send_works_run(yard.owner, site, run, &mut pass);
        }
        let (c, o) = supply_works_bill(row, site, &mut pass);
        let o = o + helped;
        for (_, cargo, n) in elsewhere() {
            if let Some(asked) = pass.asked.get_mut(&(site, cargo.clone())) {
                *asked = asked.saturating_sub(*n);
            }
        }
        if source.is_some() {
            open.iter_mut().for_each(|w| w.last_source = source);
        }
        if supplied {
            // The yard's rounding allowance must not leave its last line a unit short for good.
            bill.iter_mut().for_each(|m| m.delivered = m.needed);
        }
        if c {
            credit_lines(&bill, used.entry(site).or_default(), &mut open);
        }
        changed |= c;
        ordered += o;
    }
    if changed {
        book.ordered_total += ordered;
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Stopped jobs: loaded trucks finish, unused material goes to the nearest depot, and the line
/// keeps the part already laid.
pub fn settle_stopped_jobs_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<CorridorWorksBook>,
    mut network: ResMut<CorridorNetwork>,
    crews: Option<Res<GroundJobBook>>,
    sites: Query<(&CorridorWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else { return };
    let stopping: Vec<u32> = book.works.values().filter(|w| w.slot.stopping && !w.closed).map(|w| w.segment_id).collect();
    if clock.due == 0 || stopping.is_empty() {
        return;
    }
    let mut asked = HashMap::new();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &[], asked: &mut asked, requests: &mut requests };
    for id in stopping {
        let laid = crews.as_ref().and_then(|c| c.roads.iter().find(|j| j.line == id)).map_or(0.0, |j| j.laid);
        let site = sites.iter().find(|(y, _)| book.works[&id].uses(**y)).map(|(y, id)| (id.0, *y));
        if site.is_some_and(|site| !clear_stopped_yard(&mut book, id, laid, site, &mut pass)) {
            continue;
        }
        network.keep_laid_share(id, laid, book.works[&id].slot.backwards);
        book.works.remove(&id);
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Books the laid share of stopped line `id` into the road and sends the rest of its yard back.
/// `true` once nothing is left to do there.
fn clear_stopped_yard(
    book: &mut CorridorWorksBook,
    id: u32,
    laid: f32,
    (site, yard): (SiteId, CorridorWorksSite),
    pass: &mut WorksSupplyPass<'_, '_>,
) -> bool {
    let w = &book.works[&id];
    let in_road: Vec<(String, f32)> = w
        .bill
        .iter()
        .filter(|m| !is_local_works_cargo(&m.cargo))
        .map(|m| (m.cargo.clone(), (m.needed * laid.clamp(0.0, 1.0) - w.slot.got_before(&m.cargo)).max(0.0)))
        .collect();
    let (owner, booked) = (w.owner, w.slot.stopping_kept);
    if book.works.values().any(|o| o.segment_id != id && o.uses(yard)) {
        // The other lines of the yard go on with what this one leaves.
        let used = book.used.entry(site).or_default();
        in_road.into_iter().for_each(|(cargo, n)| *used.entry(cargo).or_default() += n);
        return true;
    }
    if pass.snap.orders.iter().any(|o| o.sink == site && !o.status.is_terminal() && o.in_flight > 0) {
        return false;
    }
    if booked {
        let depot = pass.snap.sites.iter().any(|s| s.owner == owner && s.role == SiteRole::Depot);
        return !depot || send_material_back(owner, site, pass);
    }
    for (cargo, n) in in_road {
        // Lines finished here before took their share from the same pile.
        let n = n + book.used.get(&site).and_then(|u| u.get(&cargo)).copied().unwrap_or(0.0);
        let amount = (n.max(0.0).round() as u32).min(on_hand(pass.snap, site, &cargo));
        if amount > 0 {
            pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::ConsumeStock { site, cargo: CargoKind::new(cargo), amount }));
        }
    }
    if let Some(w) = book.works.get_mut(&id) {
        w.slot.stopping_kept = true;
    }
    false
}

/// One pass over the directory and one over ranked sections per topology change.
/// Keep the first directory match, including when two profiles share endpoints,
/// just as find_edge_id_for_segment does. Only the immutable IDs survive this pass.
fn index_work_edges(
    network: &CorridorNetwork,
    directory: &TransportEdgeDirectory,
) -> HashMap<u32, Vec<TransportEdgeId>> {
    use super::corridor_transport::transport_tile_node_key;
    fn pair<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
        (a.min(b), a.max(b))
    }
    let mut edges = HashMap::with_capacity(directory.by_edge.len());
    for (&id, meta) in &directory.by_edge {
        edges.entry(pair(&meta.head_key, &meta.tail_key)).or_insert(id);
    }
    let mut result = HashMap::<u32, Vec<TransportEdgeId>>::new();
    for (segment, a, b) in network.sections() {
        let head = transport_tile_node_key(a);
        let tail = transport_tile_node_key(b);
        if let Some(&id) = edges.get(&pair(&head, &tail)) {
            result.entry(segment.id).or_default().push(id);
        }
    }
    result
}

/// Progress caps for the transport edges of unfinished lines, and the word to the network once a
/// line has its material and the crews have finished it. Sections where an older road still carries the traffic are not capped.
pub fn publish_corridor_works_caps_system(
    book: Res<CorridorWorksBook>,
    mut network: ResMut<CorridorNetwork>,
    directory: Res<TransportEdgeDirectory>,
    crews: Option<Res<GroundJobBook>>,
    mut caps: ResMut<CorridorWorksCaps>,
    mut index: Local<Option<HashMap<u32, Vec<TransportEdgeId>>>>,
) {
    let worked = crews.as_ref().is_some_and(|c| c.is_changed() && !c.roads.is_empty());
    if !worked && !book.is_changed() && !directory.is_changed() && !network.is_changed() {
        return;
    }
    let mut pending = Vec::new();
    for w in book.works.values() {
        let id = w.segment_id;
        // Lots and repairs share the delivery book but never own network sections.
        if is_lot_works(id) || is_road_repair_works(id) {
            continue;
        }
        let finished = match crews.as_deref() {
            Some(c) if w.has_bill() && network.awaits_works(id) => c.road_finished(id),
            _ => 1.0,
        };
        let share = w.delivered_ratio().min(finished);
        if !w.supplied() || share < 1.0 {
            pending.push((id, share));
        } else if network.awaits_works(id) {
            network.finish_works(id);
        }
    }
    // Completion can change the leader of a shared section in this same update.
    if network.is_changed() || directory.is_changed() {
        *index = None;
    }
    let mut by_edge = std::collections::BTreeMap::new();
    if !pending.is_empty() && !directory.by_edge.is_empty() {
        let leaders = index.get_or_insert_with(|| index_work_edges(&network, &directory));
        for (id, ratio) in pending {
            if let Some(edges) = leaders.get(&id) {
                by_edge.extend(edges.iter().map(|&edge| (edge, ratio)));
            }
        }
    }
    if caps.by_edge != by_edge {
        caps.by_edge = by_edge;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use super::yard_slots::assign_works_yards_system;
    use crate::economy::logistics::orders::{model::OrderId, snapshot::OrderRow};
    use crate::construction::site_staging::{LotPlan, YardTier};
    use crate::infrastructure::RoadTier;

    fn lay(app: &mut App) -> u32 {
        use crate::strategic::BuildSiteTile;
        let mut net = app.world_mut().resource_mut::<CorridorNetwork>();
        let kind = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let id = net.add_segment(kind, BuildSiteTile { x: 6, z: 2 }, BuildSiteTile { x: 14, z: 2 }).expect("segment");
        net.mark_charged(id, 0);
        id
    }

    #[test]
    fn caps_track_reversed_edges_replacement_delivery_and_completion() {
        use super::super::corridor_transport::{find_edge_id_for_segment, transport_tile_node_key};
        use crate::systems::transport::TransportEdgeMeta;
        let mut app = App::new();
        app.init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<CorridorWorksCaps>()
            .init_resource::<TransportEdgeDirectory>()
            .add_systems(Update, (register_corridor_works_system, publish_corridor_works_caps_system).chain());
        let id = lay(&mut app);
        let (a, b) = app.world().resource::<CorridorNetwork>().sections_led_by(id)[0];
        let edge = TransportEdgeMeta {
            head_key: transport_tile_node_key(b),
            tail_key: transport_tile_node_key(a),
            ..default()
        };
        {
            let mut dir = app.world_mut().resource_mut::<TransportEdgeDirectory>();
            dir.by_edge.insert(TransportEdgeId(7), edge.clone());
            dir.by_edge.insert(TransportEdgeId(9), edge.clone());
        }
        app.update();
        let first = find_edge_id_for_segment(app.world().resource(), a, b).unwrap();
        let caps = |app: &App| app.world().resource::<CorridorWorksCaps>().by_edge.clone();
        assert_eq!(caps(&app).len(), 1);
        assert!(caps(&app).contains_key(&first));
        app.world_mut().resource_mut::<TransportEdgeDirectory>().by_edge.clear();
        app.update();
        assert!(caps(&app).is_empty());
        let new = TransportEdgeId(11);
        app.world_mut().resource_mut::<TransportEdgeDirectory>().by_edge.insert(new, edge);
        app.update();
        assert!(caps(&app).contains_key(&new));
        for share in [0.5, 1.0] {
            {
                let mut book = app.world_mut().resource_mut::<CorridorWorksBook>();
                for m in &mut book.works.get_mut(&id).unwrap().bill {
                    m.delivered = m.needed * share;
                }
            }
            app.update();
            if share < 1.0 {
                assert_eq!(caps(&app)[&new], share);
            } else {
                assert!(caps(&app).is_empty());
                assert!(!app.world().resource::<CorridorNetwork>().awaits_works(id));
            }
        }
    }

    #[test]
    fn a_supplied_road_opens_only_once_the_crews_have_rolled_it() {
        use super::super::way_in::ground_jobs::road_crews::RoadJob;
        let mut app = App::new();
        app.init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .init_resource::<CorridorWorksCaps>()
            .init_resource::<TransportEdgeDirectory>()
            .init_resource::<GroundJobBook>()
            .add_systems(Update, (register_corridor_works_system, publish_corridor_works_caps_system).chain());
        let id = lay(&mut app);
        app.update();
        for m in &mut app.world_mut().resource_mut::<CorridorWorksBook>().works.get_mut(&id).unwrap().bill {
            m.delivered = m.needed;
        }
        for (rolled, open) in [(0.0, false), (0.99, false), (1.0, true)] {
            app.world_mut().resource_mut::<GroundJobBook>().roads = vec![RoadJob { line: id, rolled, ..Default::default() }];
            app.update();
            assert_eq!(!app.world().resource::<CorridorNetwork>().awaits_works(id), open, "rolled {rolled}");
        }
    }

    /// Lays a line, books `share` of its bill, undoes and lays it again: `(first, redone)` rows.
    fn undo_redo(share: f32, fallen: bool) -> (CorridorWorks, CorridorWorks) {
        use super::super::bridges::{bridge_for_run, WetRun};
        let mut app = App::new();
        app.init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .add_systems(Update, register_corridor_works_system);
        let id = lay(&mut app);
        if fallen {
            // Another line's bridge under the route, with a span down.
            let run = WetRun { a: Vec2::new(8.5, 2.5), b: Vec2::new(11.5, 2.5), top_m: 0.0, depth_m: 2.0, current_mps: 0.5 };
            let kind = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
            let mut b = bridge_for_run(id + 100, &kind, run, 0.0, None);
            b.sections[0].fallen = true;
            let mut own = b.clone();
            own.segment_id = id;
            own.sections[0].fallen = false;
            app.world_mut().resource_mut::<BridgeBook>().bridges.extend([b, own]);
        }
        app.update();
        let mut first = app.world().resource::<CorridorWorksBook>().works[&id].clone();
        first.bill.iter_mut().for_each(|m| m.delivered = m.needed * share);
        first.closed = share >= 1.0;
        app.world_mut().resource_mut::<CorridorWorksBook>().works.insert(id, first.clone());
        let world = app.world();
        let kept = kept_after_undo(
            world.resource::<CorridorNetwork>(),
            world.resource::<CorridorWorksBook>(),
            world.resource::<BridgeBook>(),
            id,
            &[id],
        );
        app.world_mut().resource_mut::<CorridorNetwork>().remove_segment(id);
        app.world_mut().resource_mut::<BridgeBook>().bridges.retain(|b| b.segment_id != id);
        app.update();
        let again = lay(&mut app);
        app.world_mut().resource_mut::<CorridorNetwork>().set_kept(again, kept);
        if let Some(mut own) = app.world().resource::<BridgeBook>().bridges.first().cloned() {
            own.segment_id = again;
            own.sections[0].fallen = false;
            app.world_mut().resource_mut::<BridgeBook>().bridges.push(own);
        }
        app.update();
        (first, app.world().resource::<CorridorWorksBook>().works[&again].clone())
    }

    #[test]
    fn redo_of_an_unpaid_road_needs_its_material_and_of_a_paid_one_nothing() {
        let (first, redone) = undo_redo(0.0, false);
        assert!(!redone.closed);
        assert_eq!(redone.bill, first.bill);
        let (_, redone) = undo_redo(1.0, false);
        assert!(redone.closed && redone.supplied() && redone.short().is_empty());
    }

    #[test]
    fn redo_does_not_repair_a_fallen_bridge_for_nothing() {
        let (_, redone) = undo_redo(1.0, true);
        assert!(!redone.closed && !redone.short().is_empty(), "the deck must be brought again: {:?}", redone.bill);
    }

    #[test]
    fn a_waiting_lot_is_billed_once_and_its_row_goes_with_it() {
        let mut queue = LotPlanQueue::default();
        let plan = LotPlan::between(IVec2::new(3, 4), IVec2::new(4, 6), 2);
        queue.accept(plan, YardTier::Gravel, false);
        let id = queue.waiting[0].works_id;
        let mut app = App::new();
        app.init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .insert_resource(queue)
            .add_systems(Update, register_corridor_works_system);
        app.update();
        app.update();
        let book = app.world().resource::<CorridorWorksBook>();
        assert_eq!((book.works.len(), book.revision), (1, 1));
        assert_eq!(book.works[&id].short(), vec![("Gravel".to_owned(), 60.0)]);
        app.world_mut().resource_mut::<LotPlanQueue>().waiting.clear();
        app.update();
        assert!(app.world().resource::<CorridorWorksBook>().works.is_empty());
    }

    /// Works draw from the depot, not from the pile of a nearer building site or repair.
    #[test]
    fn works_leave_the_material_of_other_building_sites_alone() {
        let mut other = site(2, 4.0, 500);
        other.role = SiteRole::Construction;
        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 40.0, 500), other], ..Default::default() };
        let from = nearest_free_stock(OwnerId::PLAYER, Vec2::ZERO, "Gravel", &snap, &[], &HashMap::new());
        assert_eq!(from.map(|f| f.0), Some(SiteId(1)));
    }

    /// A lot loaded with 40 of 60 Gravel asks for 20 more, whether or not its pile came back.
    #[test]
    fn a_loaded_lot_only_asks_for_what_was_still_missing() {
        for pile in [40, 0] {
            let mut queue = LotPlanQueue::default();
            queue.accept(LotPlan::between(IVec2::new(3, 4), IVec2::new(4, 6), 0), YardTier::Gravel, false);
            let lot = queue.waiting[0];
            queue.delivered_before.insert(lot.works_id, vec![("Gravel".to_owned(), 40.0)]);
            let mut works = site(2, 4.0, pile);
            (works.name, works.role) = (lot.site_name(), SiteRole::Construction);
            let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 40.0, 500), works], ..Default::default() };
            let mut app = App::new();
            app.insert_resource(SimStepClock { due: 1, ..Default::default() })
                .insert_resource(LogisticsOrdersSnapshotRes(snap))
                .init_resource::<CorridorNetwork>()
                .init_resource::<BridgeBook>()
                .init_resource::<CorridorWorksBook>()
                .insert_resource(queue)
                .add_message::<LogisticsOrderRequest>()
                .add_systems(Update, (register_corridor_works_system, supply_corridor_works_system).chain());
            app.world_mut().spawn((
                CorridorWorksSite { owner: lot.owner(), anchor: lot.anchor() },
                LogisticsOrderSiteId(SiteId(2)),
            ));
            app.update();
            let asked: Vec<u32> = app
                .world_mut()
                .resource_mut::<Messages<LogisticsOrderRequest>>()
                .drain()
                .filter_map(|r| match r.0 {
                    LogisticsOrderCommand::CreateOneOffRun { quantity, .. } => Some(quantity),
                    _ => None,
                })
                .collect();
            assert_eq!(asked, [20], "pile {pile}");
        }
    }

    #[test]
    fn a_cancelled_lot_gives_its_gravel_back_before_it_goes() {
        use crate::economy::logistics::orders::sim::LogisticsOrderSim;
        let (depot, lot_site) = (SiteId(1), SiteId(2));
        let mut sim = LogisticsOrderSim::default();
        for site in [depot, lot_site] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site, name: format!("s{}", site.0) });
        }
        let gravel = CargoKind::new("Gravel");
        sim.apply(LogisticsOrderCommand::SetStock { site: lot_site, cargo: gravel.clone(), on_hand: 40 });

        let mut queue = LotPlanQueue::default();
        queue.accept(LotPlan::between(IVec2::new(3, 4), IVec2::new(4, 6), 0), YardTier::Gravel, false);
        queue.waiting[0].closing = true;
        let lot = queue.waiting[0];
        let snapshot = |sim: &LogisticsOrderSim| {
            let on_hand = |s| sim.stock.get(s, &CargoKind::new("Gravel")).on_hand;
            let mut works = site(2, 4.0, on_hand(SiteId(2)));
            works.role = SiteRole::Construction;
            LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot {
                sites: vec![site(1, 40.0, on_hand(SiteId(1))), works],
                ..Default::default()
            })
        };
        let mut app = App::new();
        app.insert_resource(SimStepClock { due: 1, ..Default::default() })
            .insert_resource(snapshot(&sim))
            .init_resource::<CorridorWorksBook>()
            .insert_resource(queue)
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, supply_corridor_works_system);
        app.world_mut().spawn((
            CorridorWorksSite { owner: lot.owner(), anchor: lot.anchor() },
            LogisticsOrderSiteId(lot_site),
        ));
        app.update();
        assert!(app.world().resource::<CorridorWorksBook>().returned.is_empty(), "gravel still there");
        let sent: Vec<LogisticsOrderRequest> =
            app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().collect();
        assert_eq!(sent.len(), 1);
        // Asked twice before the sim answers: nothing is doubled.
        sim.apply(sent[0].0.clone());
        sim.apply(sent[0].0.clone());
        assert_eq!(sim.stock.get(depot, &gravel).on_hand, 40);
        assert_eq!(sim.stock.get(lot_site, &gravel).on_hand, 0);
        app.insert_resource(snapshot(&sim));
        app.update();
        assert!(app.world().resource::<CorridorWorksBook>().returned.contains(&lot.works_id));
    }

    #[test]
    fn a_line_bills_its_surface_and_its_bridges() {
        let mut bill = Vec::new();
        let gravel = line_materials_per_m(&CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 });
        assert!(gravel.iter().any(|(c, q)| c == "Gravel" && *q > 0.0), "{gravel:?}");
        add_to_bill(&mut bill, &gravel, 500.0);
        let bailey = crate::infrastructure::bridge_types::BridgeType::Bailey.spec().materials_per_m.clone();
        add_to_bill(&mut bill, &bailey, 60.0);
        assert!(bill.iter().any(|(c, q)| c == "Steel" && *q > 0.0));
        let track = line_materials_per_m(&CorridorKind::Road { tier: RoadTier::Track, lanes: 1 });
        assert!(
            track.iter().all(|(c, _)| is_local_works_cargo(c)),
            "track bills only local Labour, not hauled materials: {track:?}"
        );
        assert!(gravel.iter().any(|(c, _)| c == "Labour"), "{gravel:?}");
    }

    /// Dam scene, 2026-12-22: the bridged main road (296 → 344) unloaded at its first point, the
    /// junction with the gravel road, and trucks piled up in the crossing.
    #[test]
    fn works_never_unload_in_a_junction_or_beyond_the_bridge() {
        let line: Vec<Vec2> = (0..7).map(|i| Vec2::new(296.5 + 8.0 * i as f32, 236.5)).collect();
        let deck = [(Vec2::new(316.0, 236.5), Vec2::new(328.0, 236.5))];
        let (near, far) = unload_points(&line, &deck, &|_| false);
        assert_eq!((near, far), (line[1], Some(line[5])), "between the line's ends and the deck");
        let (near, _) = unload_points(&line, &deck, &|p| p == line[1]);
        assert_eq!(near, line[2], "a side road joins at the first choice");
        // No bridge: the middle, or beside it when lines meet there.
        assert_eq!(unload_points(&line, &[], &|_| false), (line[3], None));
        assert_eq!(unload_points(&line, &[], &|p| p == line[3]), (line[2], None));
        // Nothing but ends: they are all there is.
        let short = [line[0], line[1]];
        assert_eq!(unload_points(&short, &[], &|_| false), (line[1], None));
        assert_eq!(unload_points(&short, &[(Vec2::new(299.0, 236.5), Vec2::new(302.0, 236.5))], &|_| false), (line[0], Some(line[1])));
    }

    /// Dam scene, 2026-12-23: a line began at the end of another line's bridge, out in the river, and
    /// its near drop-off was that joint. No truck could unload there, so its own bridge never stood.
    #[test]
    fn a_line_that_starts_at_another_bridges_end_unloads_on_solid_ground() {
        use super::super::bridges::{bridge_for_run, WetRun};
        use crate::strategic::BuildSiteTile;
        let road = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let node = |x: u32| BuildSiteTile { x, z: 40 };
        let mut net = CorridorNetwork::default();
        let mut book = BridgeBook::default();
        let mut ids = Vec::new();
        for (nodes, a, b) in [([20, 28, 36, 50], 37.5, 50.5), ([50, 57, 64, 71], 50.5, 51.5)] {
            let id = net.add_segment(road.clone(), node(nodes[0]), node(nodes[3])).expect("line");
            net.segments.iter_mut().find(|s| s.id == id).expect("added").nodes = nodes.map(node).to_vec();
            let run = WetRun { a: Vec2::new(a, 40.5), b: Vec2::new(b, 40.5), top_m: 0.0, depth_m: 2.0, current_mps: 0.0 };
            book.bridges.push(bridge_for_run(id, &road, run, 0.0, None));
            ids.push(id);
        }
        let joint = Vec2::new(50.5, 40.5);
        let ashore = |p: Vec2, busy: &dyn Fn(Vec2) -> bool| off_joined_bridges(p, ids[1], &net, &book, busy);
        assert_eq!(ashore(joint, &|_| false), Vec2::new(28.5, 40.5), "over the other bridge, clear of its deck");
        assert_eq!(ashore(joint, &|p| p.x == 28.5), Vec2::new(20.5, 40.5), "not in a junction");
        let dry = Vec2::new(57.5, 40.5);
        assert_eq!(ashore(dry, &|_| false), dry, "solid ground stays");
    }

    #[test]
    fn a_line_is_capped_at_its_scarcest_delivered_share() {
        let w = CorridorWorks {
            segment_id: 1,
            owner: OwnerId::PLAYER,
            what: "Gravel road".into(),
            mid: Vec2::ZERO,
            yard: Vec2::ZERO,
            other_bank: None,
            length_m: 100.0,
            bill: vec![
                WorksMaterial { cargo: "Gravel".into(), needed: 100.0, delivered: 80.0 },
                WorksMaterial { cargo: "Steel".into(), needed: 10.0, delivered: 2.0 },
            ],
            last_source: None,
            site: None,
            closed: false,
            slot: YardSlot::default(),
        };
        assert!((w.delivered_ratio() - 0.2).abs() < 1e-5);
        assert!(!w.supplied());
        assert_eq!(w.short().len(), 2);
    }

    use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};

    pub(crate) fn site(id: u32, x_tiles: f32, gravel: u32) -> SiteRow {
        SiteRow {
            priority: 8,
            id: SiteId(id),
            name: format!("s{id}"),
            owner: OwnerId::PLAYER,
            role: SiteRole::Depot,
            world_xz: [x_tiles * TILE_METRES_GAMEPLAY, 0.0],
            tile: [x_tiles as i32, 0],
            stock: vec![StockRow { cargo: "Gravel".into(), unit: "t", on_hand: gravel, reserved_out: 0, inbound: 0 }],
        }
    }

    pub(crate) fn gravel_works(needed: f32) -> CorridorWorks {
        CorridorWorks {
            segment_id: 7,
            owner: OwnerId::PLAYER,
            what: "Gravel road".into(),
            mid: Vec2::new(10.0, 0.0),
            yard: Vec2::new(10.0, 0.0),
            other_bank: None,
            length_m: 100.0,
            bill: vec![WorksMaterial { cargo: "Gravel".into(), needed, delivered: 0.0 }],
            last_source: None,
            site: None,
            closed: false,
            slot: YardSlot::default(),
        }
    }

    #[test]
    fn works_runs_come_from_the_nearest_stock_never_another_works_site() {
        let snap = LogisticsOrdersSnapshot {
            sites: vec![site(1, 1000.0, 1000), site(2, 12.0, 50), site(99, 10.0, 500)],
            ..Default::default()
        };
        let works = SiteId(50);
        let runs = plan_works_runs(&gravel_works(120.0), works, &snap, &[SiteId(99), works], &HashMap::new());
        assert_eq!(runs, vec![WorksRun { source: SiteId(2), cargo: "Gravel".into(), quantity: 50 }]);
    }

    #[test]
    fn works_leave_a_clearings_pile_to_the_depot_it_is_ordered_to() {
        let pile = SiteRow { role: SiteRole::Clearing, ..site(3, 11.0, 40) };
        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 1000.0, 1000), pile], ..Default::default() };
        let runs = plan_works_runs(&gravel_works(30.0), SiteId(50), &snap, &[], &HashMap::new());
        assert_eq!(runs, vec![WorksRun { source: SiteId(1), cargo: "Gravel".into(), quantity: 30 }]);
    }

    /// Dam run, 2026-12-22: 11 gravel runs waited at the empty HQ while another yard held 149 t.
    #[test]
    fn a_run_waiting_at_an_empty_source_is_called_off_only_when_another_has_stock() {
        let works = SiteId(50);
        let order = |status, in_flight| OrderRow {
            id: OrderId(4), owner: OwnerId::PLAYER, standing: false, source: SiteId(1), sink: works,
            source_name: String::new(), sink_name: String::new(), cargo: "Gravel".into(), unit: "t",
            priority: Priority::Normal, status, status_label: String::new(), quantity: Some(10), delivered: 0, in_flight,
            remaining: 10, trips_done: 0, trips_planned: 1, vehicles: 0, vehicle_cap: None, next_eta_ticks: None,
            fill_ratio: None, throughput_per_min: 0.0, lost: 0, created_tick: 0, finished_tick: None,
        };
        let called_off = |other: u32, o: OrderRow, asked: &HashMap<(SiteId, String), u32>| {
            let snap = LogisticsOrdersSnapshot {
                sites: vec![site(1, 12.0, 0), site(2, 200.0, other)],
                orders: vec![o],
                ..Default::default()
            };
            runs_to_send_elsewhere(OwnerId::PLAYER, Vec2::new(10.0, 0.0), works, &snap, &[works], asked).len()
        };
        let empty = OrderStatus::Waiting(WaitReason::SourceEmpty);
        let none = HashMap::new();
        assert_eq!(called_off(149, order(empty, 0), &none), 1);
        assert_eq!(called_off(0, order(empty, 0), &none), 0, "nowhere better to go");
        assert_eq!(called_off(149, order(empty, 5), &none), 0, "a truck is on it");
        assert_eq!(called_off(149, order(OrderStatus::Waiting(WaitReason::NoVehicles), 0), &none), 0);
        let asked = HashMap::from([((works, "Gravel".to_owned()), 0)]);
        assert_eq!(called_off(149, order(empty, 0), &asked), 0, "called off once per snapshot");

        // Dam run, 2026-12-24: 38 runs of 16 t were booked on one pile of 16 t.
        let sent = |far: u32| {
            let booked = OrderRow { remaining: 16, ..order(OrderStatus::Waiting(WaitReason::NoVehicles), 0) };
            let snap = LogisticsOrdersSnapshot {
                sites: vec![site(1, 12.0, 16), site(2, 200.0, far)],
                orders: vec![booked],
                ..Default::default()
            };
            let runs = plan_works_runs(&gravel_works(106.0), works, &snap, &[works], &HashMap::new());
            runs.iter().map(|r| (r.source, r.quantity)).collect::<Vec<_>>()
        };
        assert_eq!(sent(100), [(SiteId(2), 90)], "the pile is spoken for, so the rest comes from the next one");
        assert_eq!(sent(0), [], "nothing free, nothing booked");
    }

    /// Road lab, 2026-12-22: both lake bridges had their works site on the far bank, so the steel
    /// for the crossing had to cross it first and neither was ever finished.
    #[test]
    fn a_bridge_line_nobody_can_reach_unloads_on_its_other_bank() {
        let site = SiteId(50);
        let order = |status: OrderStatus, delivered: u32, in_flight: u32| OrderRow {
            id: OrderId(1), owner: OwnerId::PLAYER, standing: false, source: SiteId(1), sink: site,
            source_name: String::new(), sink_name: String::new(), cargo: "Gravel".into(), unit: "t",
            priority: Priority::Normal, status, status_label: String::new(), quantity: Some(10), delivered, in_flight,
            remaining: 10, trips_done: 0, trips_planned: 1, vehicles: 0, vehicle_cap: None, next_eta_ticks: None,
            fill_ratio: None, throughput_per_min: 0.0, lost: 0, created_tick: 0, finished_tick: None,
        };
        let cut = OrderStatus::Waiting(WaitReason::Unreachable);
        let snap = |orders: Vec<OrderRow>| LogisticsOrdersSnapshot { orders, ..Default::default() };
        let (near, far) = (Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0));
        let mut road = gravel_works(120.0);
        assert!(!move_to_other_bank(&mut [&mut road], site, &snap(vec![order(cut, 0, 0)])), "a plain road has no other bank");
        let mut w = gravel_works(120.0);
        w.other_bank = Some(far);
        for orders in [
            vec![],                                                          // nothing asked for yet
            vec![order(cut, 4, 0)],                                          // some of it got here
            vec![order(cut, 0, 4)],                                          // a truck is on its way
            vec![order(OrderStatus::Waiting(WaitReason::NoVehicles), 0, 0)], // only short of trucks
        ] {
            assert!(!move_to_other_bank(&mut [&mut road, &mut w], site, &snap(orders)));
        }
        // A road at the same site goes along; cut off again, both come back.
        assert!(move_to_other_bank(&mut [&mut road, &mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((road.yard, w.yard, w.mid, w.other_bank), (far, far, far, Some(near)));
        assert!(move_to_other_bank(&mut [&mut road, &mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((road.yard, w.yard), (near, near));
        // A bridge line in someone else's cut-off yard tries its own bank before crossing.
        w.yard = Vec2::new(40.0, 0.0);
        assert!(move_to_other_bank(&mut [&mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((w.yard, w.mid), (near, near));
    }

    #[test]
    fn a_shared_yards_deliveries_are_never_counted_twice() {
        let (mut a, mut b) = (gravel_works(100.0), gravel_works(50.0));
        let mut used = BTreeMap::new();
        let total = |n: f32| vec![WorksMaterial { cargo: "Gravel".into(), needed: 150.0, delivered: n }];
        credit_lines(&total(120.0), &mut used, &mut [&mut a, &mut b]);
        assert!(a.closed && !b.closed, "the older line is filled first");
        assert_eq!((b.bill[0].delivered, used["Gravel"]), (20.0, 100.0));
        // The first line's 100 still lie on the yard's books: only 30 more arrive for the second.
        let bill = merged_bill(Some(&used), [&b].into_iter());
        assert_eq!((bill[0].needed, bill[0].delivered), (150.0, 120.0));
        credit_lines(&total(120.0), &mut used, &mut [&mut b]);
        assert_eq!(b.bill[0].delivered, 20.0, "nothing new, nothing credited");
        credit_lines(&total(150.0), &mut used, &mut [&mut b]);
        assert!(b.closed && used["Gravel"] == 150.0);
    }

    #[test]
    fn a_line_on_hold_keeps_its_material_and_the_next_one_is_not_given_it() {
        let (mut a, mut b) = (gravel_works(100.0), gravel_works(50.0));
        (a.bill[0].delivered, a.slot.paused) = (40.0, true);
        let mut used = BTreeMap::new();
        let mut bill = merged_bill(None, [&a, &b].into_iter());
        assert_eq!((bill[0].needed, bill[0].delivered), (90.0, 40.0), "only the second still asks");
        bill[0].delivered = 60.0;
        credit_lines(&bill, &mut used, &mut [&mut a, &mut b]);
        assert_eq!((a.bill[0].delivered, b.bill[0].delivered), (40.0, 20.0));
    }

    /// 60 of 100 brought and 40 laid: 40 stay in the road and 20 go back, once no truck is loaded.
    #[test]
    fn a_stopped_road_sends_back_only_what_is_not_laid() {
        use crate::strategic::BuildSiteTile;
        let mut app = App::new();
        let mut net = CorridorNetwork::default();
        let kind = CorridorKind::Road { tier: crate::infrastructure::RoadTier::Gravel, lanes: 2 };
        let road = net.add_segment(kind, BuildSiteTile { x: 0, z: 0 }, BuildSiteTile { x: 20, z: 0 }).expect("road");
        net.mark_charged(road, 0);
        let mut w = gravel_works(100.0);
        (w.segment_id, w.bill[0].delivered, w.slot.stopping) = (road, 60.0, true);
        let yard = CorridorWorksSite { owner: w.owner, anchor: w.yard };
        let snap = |pile: u32| {
            let depot = site(1, 1000.0, 0);
            let mut works = site(9, 10.0, pile);
            works.role = SiteRole::Construction;
            LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot { sites: vec![works, depot], ..Default::default() })
        };
        let mut crews = GroundJobBook::default();
        crews.roads.push(serde_json::from_value(serde_json::json!({
            "line": road, "owner": w.owner, "levelled": 0.6, "laid": 0.4, "rolled": 0.0, "sent": [null, null], "auto_send": true
        })).expect("job"));
        app.insert_resource(CorridorWorksBook { works: BTreeMap::from([(road, w)]), ..default() })
            .insert_resource(net)
            .insert_resource(crews)
            .insert_resource(SimStepClock { due: 1, ..default() })
            .insert_resource(snap(60))
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, settle_stopped_jobs_system);
        app.world_mut().spawn((yard, LogisticsOrderSiteId(SiteId(9))));
        let sent = |app: &mut App| {
            app.update();
            app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().map(|r| r.0).collect::<Vec<_>>()
        };
        let first = sent(&mut app);
        assert!(matches!(first.as_slice(), [LogisticsOrderCommand::ConsumeStock { amount: 40, .. }]), "{first:?}");
        app.insert_resource(snap(20));
        let second = sent(&mut app);
        assert!(matches!(second.as_slice(), [LogisticsOrderCommand::ReturnStock { from: SiteId(9), to: SiteId(1) }]), "{second:?}");
        app.insert_resource(snap(0));
        assert!(sent(&mut app).is_empty());
        assert!(app.world().resource::<CorridorWorksBook>().works.is_empty());
        let net = app.world().resource::<CorridorNetwork>();
        let kept = net.segment(road).expect("the laid part stays");
        assert!(!net.awaits_works(road));
        assert_eq!((kept.head().x, kept.tail().x), (0, 8), "40% of 20 tiles");
    }

    /// A line saved with 60 of 100 delivered needs 40 more, whether or not its yard's pile came back.
    #[test]
    fn a_restored_yard_never_waits_for_material_it_was_already_credited() {
        let yard = CorridorWorksSite { owner: OwnerId::PLAYER, anchor: Vec2::new(10.0, 0.0) };
        for (pile, taken) in [(80, 20.0), (0, -60.0)] {
            let mut line = gravel_works(100.0);
            line.bill[0].delivered = 60.0;
            let mut restored = vec![SavedWorksYard {
                site: yard,
                name: "s99".into(),
                centre: yard.anchor,
                tiles: Vec::new(),
                used: BTreeMap::from([("Gravel".to_string(), 20.0)]),
            }];
            let mut used = BTreeMap::new();
            let at = (SiteId(99), yard);
            let unlisted = LogisticsOrdersSnapshot::default();
            assert!(!meet_restored_yard(&mut restored, &mut used, at, &[&mut line], &unlisted));
            let snap = LogisticsOrdersSnapshot { sites: vec![site(99, 10.0, pile)], ..Default::default() };
            assert!(meet_restored_yard(&mut restored, &mut used, at, &[&mut line], &snap));
            assert!(restored.is_empty());
            let used = used.get_mut(&SiteId(99)).expect("met");
            assert_eq!(used["Gravel"], taken);
            let mut bill = merged_bill(Some(&*used), [&line].into_iter());
            assert_eq!((bill[0].needed - bill[0].delivered, bill[0].delivered), (40.0, pile as f32));
            bill[0].delivered += 40.0;
            credit_lines(&bill, used, &mut [&mut line]);
            assert!(line.closed, "{:?}", line.bill);
        }
    }

    #[test]
    fn works_runs_skip_what_is_already_asked_for() {
        let snap = LogisticsOrdersSnapshot { sites: vec![site(1, 1000.0, 1000), site(2, 12.0, 50)], ..Default::default() };
        let works = SiteId(50);
        let mut asked = HashMap::new();
        asked.insert((works, "Gravel".to_string()), 50);
        asked.insert((SiteId(2), "Gravel".to_string()), 50);
        let runs = plan_works_runs(&gravel_works(120.0), works, &snap, &[works], &asked);
        assert_eq!(runs, vec![WorksRun { source: SiteId(1), cargo: "Gravel".into(), quantity: 70 }]);
        asked.insert((works, "Gravel".to_string()), 120);
        assert!(plan_works_runs(&gravel_works(120.0), works, &snap, &[works], &asked).is_empty());
    }

    /// A charged gravel road is supplied by trucks from the HQ: nothing counts as delivered before
    /// a truck unloads at the works site, and the line closes once its bill has arrived.
    #[test]
    fn trucks_haul_a_roads_bill_to_its_works_site() {
        use bevy::asset::AssetPlugin;
        use crate::economy::logistics::orders::{LogisticsOrdersPlugin, LogisticsOrdersSnapshotRes};
        use crate::infrastructure::RoadTier;
        use crate::strategic::BuildSiteTile;
        use crate::systems::sim_control::{SimControlState, SimTick, SimTimeMicros};

        fn frame(app: &mut App) {
            app.world_mut().resource_mut::<SimTick>().0 += 1;
            app.world_mut().resource_mut::<SimTimeMicros>().0 += 1_000_000;
            app.update();
        }

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_resource::<crate::terrain::generation::world_generator_enhanced::WorldGenParams>()
            .add_plugins(crate::systems::terrain::MaterialUnificationPlugin)
            .init_resource::<SimControlState>()
            .init_resource::<SimTick>()
            .init_resource::<SimTimeMicros>()
            .add_plugins(LogisticsOrdersPlugin)
            .init_resource::<CorridorNetwork>()
            .init_resource::<BridgeBook>()
            .init_resource::<CorridorWorksBook>()
            .add_systems(
                Update,
                (register_corridor_works_system, assign_works_yards_system, sync_corridor_works_sites_system, supply_corridor_works_system).chain(),
            );
        let mut start = crate::ai::faction::FactionStartConfig::load_default().expect("shipped start config");
        start.factions.retain(|f| f.slot == 0);
        start.factions[0].hq = crate::ai::faction::start::HqPlacement::Tile { x: 0, z: 0 };
        app.insert_resource(start);
        app.add_plugins(crate::ai::faction::FactionStartPlugin);
        for _ in 0..3 {
            frame(&mut app);
        }
        crate::economy::logistics::orders::fleet_arrival::lay_yards_at_bases(&mut app);
        for _ in 0..30 {
            frame(&mut app);
        }
        // A short gravel road a few tiles from the HQ, placed to order.
        {
            let mut net = app.world_mut().resource_mut::<CorridorNetwork>();
            let id = net
                .add_segment(
                    CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 },
                    BuildSiteTile { x: 6, z: 2 },
                    BuildSiteTile { x: 14, z: 2 },
                )
                .expect("segment");
            net.segments.iter_mut().find(|s| s.id == id).expect("seg").charged = true;
        }
        frame(&mut app);
        frame(&mut app);
        {
            let mut sites = app.world_mut().query::<(&CorridorWorksSite, &LogisticsOrderSite)>();
            let (_, site) = sites.single(app.world()).expect("one works site");
            let at = Vec2::from(site.position_m.expect("placed")) / TILE_METRES_GAMEPLAY;
            assert_eq!(at, Vec2::new(7.5, 2.5), "where the road starts, clear of its end");
        }
        let (needed_haul, early_haul, labour_early) = {
            let book = app.world().resource::<CorridorWorksBook>();
            let w = book.works.values().next().expect("bill registered");
            let haul: Vec<_> = w.bill.iter().filter(|m| !is_local_works_cargo(&m.cargo)).collect();
            let labour: Vec<_> = w.bill.iter().filter(|m| is_local_works_cargo(&m.cargo)).collect();
            (
                haul.iter().map(|m| m.needed).sum::<f32>(),
                haul.iter().map(|m| m.delivered).sum::<f32>(),
                labour.iter().map(|m| m.delivered).sum::<f32>(),
            )
        };
        assert!(
            needed_haul > 0.0 && needed_haul < 700.0,
            "a short gravel road fits the HQ stock: {needed_haul}"
        );
        assert_eq!(early_haul, 0.0, "hauled cargo is not delivered before a truck arrives");
        assert!(labour_early > 0.0, "local Labour auto-delivers");
        let mut closed = false;
        for _ in 0..600 {
            frame(&mut app);
            if app.world().resource::<CorridorWorksBook>().works.values().all(|w| w.closed) {
                closed = true;
                break;
            }
        }
        let book = app.world().resource::<CorridorWorksBook>();
        let w = book.works.values().next().expect("works");
        assert!(closed && w.supplied(), "the bill arrives by truck: {:?}", w.bill);
        assert!(book.ordered_total >= needed_haul, "runs were sent for the hauled bill");
        let site = w.site.expect("works site registered");
        let snap = &app.world().resource::<LogisticsOrdersSnapshotRes>().0;
        let hauled: u32 = snap.orders.iter().filter(|o| o.sink == site).map(|o| o.delivered).sum();
        assert!(
            hauled as f32 >= needed_haul - 1.0,
            "it came by truck runs to the works site: {hauled} of {needed_haul}"
        );
    }
}
