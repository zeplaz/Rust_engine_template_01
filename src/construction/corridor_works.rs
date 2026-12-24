//! Corridor works (PLAN-ROADS-v1, RD-6 cost item): a road, railway or bridge the player places
//! has a **material bill** — the line's surface per metre by tier (`road_tiers.ron`
//! `materials_per_m`, rail `rail_materials_per_m`) plus each bridge's `materials_per_m` × length.
//! Trucks haul the bill to a **works site** in the logistics order sim: a cleared drop-off yard
//! beside the line, near its middle or before its bridge, clear of junctions. Lines of one owner
//! within [`SHARED_YARD_TILES`] of an open yard use that yard instead of clearing another; it is
//! gone when every line it serves is supplied. One-off runs bring each cargo from the owner's
//! nearest stocked site; what has unloaded at the yard is credited to its lines oldest first, and
//! that is what is delivered. The line's construction progress
//! never runs ahead of the share delivered (a starved line stops, like a starved building site).
//! No money: materials + local Labour (Labour is billed but auto-delivered — not trucked).
//!
//! - [`register_corridor_works_system`]: sole writer of [`CorridorWorksBook`] rows (new charged
//!   lines → bill; removed lines → dropped).
//! - [`sync_corridor_works_sites_system`]: one [`CorridorWorksSite`] endpoint per yard in use
//!   (spawned with a [`LogisticsOrderSite`], despawned when no open line uses it).
//! - [`supply_corridor_works_system`]: reads the published orders snapshot, books what has unloaded
//!   at each works site (sole writer of `delivered` / `site` / `closed`) and sends one-off runs for
//!   what is neither delivered nor already on the way ([`plan_works_runs`]).
//! - [`publish_corridor_works_caps_system`]: per transport edge of an unfinished line, the progress
//!   cap = scarcest delivered share ([`CorridorWorksCaps`], read by the corridor construction tick).
//!
//! Lines the world starts with (scenario fixtures, settlement skeletons) are not charged.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;

use super::bridges::BridgeBook;
use super::corridor_network::{CorridorKind, CorridorNetwork};
use super::site_staging::{choose_depot_yard, choose_staging_area, road_and_verge_tiles, SiteAccessTrack, SiteStagingArea};
use crate::economy::logistics::orders::model::{CargoKind, OrderStatus, OwnerId, Priority, SiteId, WaitReason};
use crate::economy::logistics::orders::plugin::{
    LogisticsOrderRequest, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes,
};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::{LogisticsOrdersSnapshot, SiteRole};
use crate::strategic::SiteFootprint;
use crate::systems::sim_control::SimStepClock;
use crate::systems::water::WaterTileProbe;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Largest single run sent to a works site (several trucks share it; keeps a source from being
/// emptied by one order while other lines wait).
const MAX_RUN_UNITS: u32 = 400;

/// A new line this close (tiles, its own unload point to the yard's) to one of its owner's open
/// drop-off yards is supplied from there: 768 m at 16 m a tile.
pub const SHARED_YARD_TILES: f32 = 48.0;

/// Crew time billed on the line but never hauled (same rule as facility `Labour` inputs).
#[must_use]
pub fn is_local_works_cargo(cargo: &str) -> bool {
    cargo.eq_ignore_ascii_case("Labour") || cargo.eq_ignore_ascii_case("Labor")
}

/// One cargo of a bill.
#[derive(Clone, Debug, PartialEq)]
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
    /// Unload point of the drop-off yard that serves this line: `mid`, or a nearby open line's.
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
}

impl CorridorWorks {
    /// Whether this line is unfinished and supplied from `site`'s yard.
    #[must_use]
    pub fn uses(&self, site: CorridorWorksSite) -> bool {
        !self.closed && self.owner == site.owner && self.yard == site.anchor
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
}

impl CorridorWorksBook {
    /// Unfinished lines supplied from `site`'s yard, oldest first.
    pub fn open_at(&self, site: CorridorWorksSite) -> impl Iterator<Item = &CorridorWorks> {
        self.works.values().filter(move |w| w.uses(site))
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

    /// Where a new line of `owner` unloads: the nearest open yard within reach, else its own `mid`.
    fn yard_for(&self, owner: OwnerId, mid: Vec2) -> Vec2 {
        self.works
            .values()
            .filter(|w| !w.closed && w.owner == owner && w.yard.distance(mid) <= SHARED_YARD_TILES)
            .map(|w| w.yard)
            .min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid)))
            .unwrap_or(mid)
    }
}

/// One bill for a yard: what its finished lines `used`, plus its open lines' needs and deliveries.
#[must_use]
pub fn merged_bill<'a>(
    used: Option<&BTreeMap<String, f32>>,
    open: impl Iterator<Item = &'a CorridorWorks>,
) -> Vec<WorksMaterial> {
    let mut sum: BTreeMap<String, (f32, f32)> =
        used.into_iter().flatten().map(|(cargo, n)| (cargo.clone(), (*n, *n))).collect();
    for m in open.flat_map(|w| &w.bill) {
        let row = sum.entry(m.cargo.clone()).or_default();
        row.0 += m.needed;
        row.1 += m.delivered;
    }
    sum.into_iter().map(|(cargo, (needed, delivered))| WorksMaterial { cargo, needed, delivered }).collect()
}

/// Share a yard's deliveries (`total`, finished lines' material included) out to its open lines,
/// oldest first. A line never loses what it was already credited. A line that is now supplied
/// closes and its material moves to `used`.
fn credit_lines(
    total: &[WorksMaterial],
    used: &mut BTreeMap<String, f32>,
    open: &mut [&mut CorridorWorks],
) {
    for t in total {
        let held: f32 = open.iter().flat_map(|w| &w.bill).filter(|m| m.cargo == t.cargo).map(|m| m.delivered).sum();
        let mut free = (t.delivered - used.get(&t.cargo).copied().unwrap_or(0.0) - held).max(0.0);
        for m in open.iter_mut().flat_map(|w| &mut w.bill).filter(|m| m.cargo == t.cargo) {
            let give = free.min(m.needed - m.delivered).max(0.0);
            m.delivered += give;
            free -= give;
        }
    }
    for w in open.iter_mut().filter(|w| w.supplied()) {
        w.closed = true;
        for m in &w.bill {
            *used.entry(m.cargo.clone()).or_default() += m.needed;
        }
    }
}

/// Progress cap per transport edge of an unfinished line (missing ⇒ no cap).
#[derive(Resource, Debug, Default, Clone)]
pub struct CorridorWorksCaps {
    pub by_edge: HashMap<TransportEdgeId, f32>,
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

fn centre(t: crate::strategic::BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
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

/// New charged lines get their bill (line surface + their bridges); removed lines drop theirs.
/// Runs after bridge registration so a line's bridges are known.
pub fn register_corridor_works_system(
    network: Res<CorridorNetwork>,
    bridges: Res<BridgeBook>,
    mut book: ResMut<CorridorWorksBook>,
) {
    if !network.is_changed() && !bridges.is_changed() {
        return;
    }
    let before = book.works.len();
    book.works.retain(|id, _| network.segment(*id).is_some());
    let mut changed = book.works.len() != before;
    let fresh: Vec<&super::corridor_network::CorridorSegment> =
        network.segments.iter().filter(|s| s.charged && !book.works.contains_key(&s.id)).collect();
    let junctions: Vec<Vec2> =
        if fresh.is_empty() { Vec::new() } else { network.road_junction_tiles().into_iter().map(centre).collect() };
    for seg in fresh {
        let pts: Vec<Vec2> = seg.nodes.iter().copied().map(centre).collect();
        let length_m: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() * TILE_METRES_GAMEPLAY;
        let mut bill = Vec::new();
        let mut decks = Vec::new();
        add_to_bill(&mut bill, &line_materials_per_m(&seg.kind), length_m);
        for b in bridges.bridges.iter().filter(|b| b.segment_id == seg.id) {
            decks.push((b.a, b.b));
            add_to_bill(&mut bill, &b.bridge_type.spec().materials_per_m, b.length_m());
        }
        let busy = |p: Vec2| junctions.iter().any(|j| j.distance(p) < 0.5);
        let (mid, other_bank) = unload_points(&pts, &decks, &busy);
        let ashore = |p: Vec2| off_joined_bridges(p, seg.id, &network, &bridges, &busy);
        let (mid, other_bank) = (ashore(mid), other_bank.map(ashore));
        let owner = OwnerId(seg.owner_slot);
        let yard = book.yard_for(owner, mid);
        book.works.insert(
            seg.id,
            CorridorWorks {
                segment_id: seg.id,
                owner,
                what: seg.kind.road_tier().map_or("Railway", |tier| tier.label()).to_owned(),
                mid,
                yard,
                other_bank,
                length_m,
                bill: bill
                    .into_iter()
                    .map(|(cargo, needed)| WorksMaterial { cargo, needed: needed.ceil(), delivered: 0.0 })
                    .collect(),
                last_source: None,
                site: None,
                closed: false,
            },
        );
        changed = true;
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// The order-sim endpoint of one drop-off yard (where its lines' material is unloaded).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct CorridorWorksSite {
    pub owner: OwnerId,
    /// Point on a line the yard was laid out beside ([`CorridorWorks::yard`] of its lines).
    pub anchor: Vec2,
}

/// The drop-off for works at `anchor` (a point on the line): a cleared laydown yard beside the
/// road, clear of every road and its verge, of water, buildings and other yards. Where nothing is
/// quite clear, the best ground beside it. Never the road itself while there is any ground.
fn drop_off_yard(anchor: Vec2, taken: &dyn Fn(IVec2) -> bool) -> Option<SiteStagingArea> {
    let at = anchor.floor().as_ivec2();
    choose_depot_yard(at, taken).or_else(|| {
        let ring: Vec<IVec2> = (-2..=2).flat_map(|z| (-2..=2).map(move |x| at + IVec2::new(x, z))).collect();
        choose_staging_area(&ring, Some(anchor), taken)
    })
}

/// One works site per yard in use: spawned with its drop-off yard beside the line, despawned when no
/// open line uses it (all supplied or removed, or unloading on another bank now).
pub fn sync_corridor_works_sites_system(
    mut commands: Commands,
    book: Res<CorridorWorksBook>,
    sites: Query<(Entity, &CorridorWorksSite)>,
    network: Res<CorridorNetwork>,
    water: WaterTileProbe,
    buildings: Query<&SiteFootprint>,
    yards: Query<&SiteStagingArea>,
) {
    if !book.is_changed() {
        return;
    }
    let mut have = Vec::new();
    for (entity, site) in &sites {
        if book.open_at(*site).next().is_some() {
            have.push(*site);
        } else {
            commands.entity(entity).despawn();
        }
    }
    let mut fresh: Vec<(CorridorWorksSite, u32)> = Vec::new();
    for w in book.works.values().filter(|w| !w.closed) {
        let site = CorridorWorksSite { owner: w.owner, anchor: w.yard };
        if !have.contains(&site) {
            have.push(site);
            fresh.push((site, w.segment_id));
        }
    }
    if fresh.is_empty() {
        return;
    }
    let mut used = road_and_verge_tiles(Some(&*network));
    used.extend(buildings.iter().flat_map(|b| b.tiles.iter().copied()));
    used.extend(yards.iter().flat_map(|y| y.tiles.iter().copied()));
    for (works_site, first_line) in fresh {
        let yard = drop_off_yard(works_site.anchor, &|t| {
            t.cmplt(IVec2::ZERO).any() || used.contains(&t) || (water.ready() && water.is_water(t.x, t.y))
        });
        let at_m = yard.as_ref().map_or(works_site.anchor, |y| y.centre) * TILE_METRES_GAMEPLAY;
        let mut site = commands.spawn((
            Name::new(format!("Corridor works {first_line}")),
            works_site,
            LogisticsOrderSite {
                name: format!("Works {first_line}"),
                owner: works_site.owner,
                role: SiteRole::Construction,
                position_m: Some([at_m.x, at_m.y]),
            },
        ));
        if let Some(yard) = yard {
            used.extend(yard.tiles.iter().copied());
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
        // Felled wood is already ordered to the depot; works draw it from there.
        .filter(|s| s.role != SiteRole::Clearing)
        .filter_map(|s| {
            let row = s.stock.iter().find(|r| r.cargo == cargo)?;
            let a = asked.get(&(s.id, cargo.to_owned())).copied().unwrap_or(0);
            let free = row.on_hand.saturating_sub(row.reserved_out).saturating_sub(a);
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
        pass.requests.write(LogisticsOrderRequest(LogisticsOrderCommand::CreateOneOffRun {
            owner: row.owner,
            source: run.source,
            sink: site,
            cargo: CargoKind::new(run.cargo.clone()),
            quantity: run.quantity,
            priority: Priority::Normal,
            vehicle_cap: None,
        }));
        *pass.asked.entry((run.source, run.cargo.clone())).or_insert(0) += run.quantity;
        *pass.asked.entry((site, run.cargo)).or_insert(0) += run.quantity;
        *row.last_source = Some(run.source);
        ordered += run.quantity as f32;
        changed = true;
    }
    (changed, ordered)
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

/// Books what has unloaded at each yard, sends one-off runs for the rest and shares deliveries out
/// to the yard's lines. A supplied line closes; the last one cancels leftover runs and the yard goes.
pub fn supply_corridor_works_system(
    clock: Option<Res<SimStepClock>>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut book: ResMut<CorridorWorksBook>,
    sites: Query<(&CorridorWorksSite, &LogisticsOrderSiteId)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut asked: Local<HashMap<(SiteId, String), u32>>,
) {
    let (Some(clock), Some(snapshot)) = (clock, snapshot) else {
        return;
    };
    // Runs sent since the snapshot last refreshed are not in it yet.
    if snapshot.is_changed() {
        asked.clear();
    }
    if clock.due == 0 || book.works.values().all(|w| w.closed) {
        return;
    }
    let yards: BTreeMap<SiteId, CorridorWorksSite> = sites.iter().map(|(w, id)| (id.0, *w)).collect();
    let works_sites: Vec<SiteId> = yards.keys().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    let mut ordered = 0.0;
    let mut changed = false;
    // Only a real change may mark the book (it re-lays yards and the caps).
    let CorridorWorksBook { works, used, .. } = book.bypass_change_detection();
    used.retain(|site, _| yards.contains_key(site));
    for (&site, &yard) in &yards {
        let mut open: Vec<&mut CorridorWorks> = works.values_mut().filter(|w| w.uses(yard)).collect();
        if open.is_empty() {
            continue;
        }
        for w in open.iter_mut().filter(|w| w.site != Some(site)) {
            w.site = Some(site);
            changed = true;
        }
        if move_to_other_bank(&mut open, site, &snapshot.0) {
            changed = true;
            continue;
        }
        // One bill per yard: a run on its way there is counted once, whichever line it ends up in.
        let mut bill = merged_bill(used.get(&site), open.iter().map(|w| &**w));
        let (mut source, mut supplied) = (None, false);
        let row = WorksBillRow {
            owner: yard.owner,
            mid: yard.anchor,
            bill: &mut bill,
            last_source: &mut source,
            closed: &mut supplied,
        };
        let (c, o) = supply_works_bill(row, site, &mut pass);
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

/// Progress caps for the transport edges of unfinished lines, and the word to the network once a
/// line has its material. Sections where an older road still carries the traffic are not capped.
pub fn publish_corridor_works_caps_system(
    book: Res<CorridorWorksBook>,
    mut network: ResMut<CorridorNetwork>,
    directory: Res<TransportEdgeDirectory>,
    mut caps: ResMut<CorridorWorksCaps>,
) {
    if !book.is_changed() && !directory.is_changed() {
        return;
    }
    let finished: Vec<u32> =
        book.works.values().filter(|w| w.supplied() && network.awaits_works(w.segment_id)).map(|w| w.segment_id).collect();
    for id in finished {
        network.finish_works(id);
    }
    let mut by_edge = HashMap::new();
    for w in book.works.values().filter(|w| !w.supplied()) {
        let ratio = w.delivered_ratio();
        for (a, b) in network.sections_led_by(w.segment_id) {
            if let Some(e) = super::corridor_transport::find_edge_id_for_segment(&directory, a, b) {
                by_edge.insert(e, ratio);
            }
        }
    }
    if caps.by_edge != by_edge {
        caps.by_edge = by_edge;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::{model::OrderId, snapshot::OrderRow};
    use crate::infrastructure::RoadTier;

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
    fn a_drop_off_is_beside_the_road_never_on_it() {
        use crate::strategic::BuildSiteTile;
        let mut net = CorridorNetwork::default();
        let road = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        net.add_segment(road, BuildSiteTile { x: 20, z: 40 }, BuildSiteTile { x: 60, z: 40 }).expect("road");
        let roads = road_and_verge_tiles(Some(&net));
        // Open ground, then a lake along the whole north side.
        for lake in [false, true] {
            let yard = drop_off_yard(Vec2::new(40.5, 40.5), &|t| roads.contains(&t) || (lake && t.y < 38)).expect("room");
            assert!(yard.tiles.iter().all(|t| !roads.contains(t)), "{:?}", yard.tiles);
            assert!((yard.centre.y - 40.5).abs() >= 3.0 && (yard.centre.y - 40.5).abs() <= 8.0, "{}", yard.centre);
            assert!(!lake || yard.centre.y > 40.5);
        }
        assert!(drop_off_yard(Vec2::new(40.5, 40.5), &|_| true).is_none(), "no ground at all");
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
        };
        assert!((w.delivered_ratio() - 0.2).abs() < 1e-5);
        assert!(!w.supplied());
        assert_eq!(w.short().len(), 2);
    }

    use crate::economy::logistics::orders::snapshot::{SiteRow, StockRow};

    fn site(id: u32, x_tiles: f32, gravel: u32) -> SiteRow {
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

    fn gravel_works(needed: f32) -> CorridorWorks {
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
        // The road sharing the yard goes along; cut off again, both come back.
        assert!(move_to_other_bank(&mut [&mut road, &mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((road.yard, w.yard, w.mid, w.other_bank), (far, far, far, Some(near)));
        assert!(move_to_other_bank(&mut [&mut road, &mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((road.yard, w.yard), (near, near));
        // A bridge line in someone else's cut-off yard tries its own bank before crossing.
        w.yard = Vec2::new(40.0, 0.0);
        assert!(move_to_other_bank(&mut [&mut w], site, &snap(vec![order(cut, 0, 0)])));
        assert_eq!((w.yard, w.mid), (near, near));
    }

    /// Dam scene, 2026-12-23: every stretch cleared its own yard, 13 at once, some 7 tiles apart.
    #[test]
    fn nearby_lines_of_one_owner_share_an_open_yard() {
        let mut book = CorridorWorksBook::default();
        let at = Vec2::new(10.0, 0.0);
        book.works.insert(7, gravel_works(120.0));
        assert_eq!(book.yard_for(OwnerId::PLAYER, at + Vec2::X * SHARED_YARD_TILES), at);
        let beyond = at + Vec2::X * (SHARED_YARD_TILES + 1.0);
        assert_eq!(book.yard_for(OwnerId::PLAYER, beyond), beyond, "too far to share");
        let mid = Vec2::new(12.0, 0.0);
        assert_eq!(book.yard_for(OwnerId(1), mid), mid, "never another faction's yard");
        book.works.get_mut(&7).unwrap().closed = true;
        assert_eq!(book.yard_for(OwnerId::PLAYER, mid), mid, "a finished yard is gone");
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
                (register_corridor_works_system, sync_corridor_works_sites_system, supply_corridor_works_system).chain(),
            );
        let mut start = crate::ai::faction::FactionStartConfig::load_default().expect("shipped start config");
        start.factions.retain(|f| f.slot == 0);
        start.factions[0].hq = crate::ai::faction::start::HqPlacement::Tile { x: 0, z: 0 };
        app.insert_resource(start);
        app.add_plugins(crate::ai::faction::FactionStartPlugin);
        for _ in 0..3 {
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
            let roads = road_and_verge_tiles(Some(app.world().resource::<CorridorNetwork>()));
            let mut sites = app.world_mut().query::<(&CorridorWorksSite, &LogisticsOrderSite)>();
            let (_, site) = sites.single(app.world()).expect("one works site");
            let at = (Vec2::from(site.position_m.expect("placed")) / TILE_METRES_GAMEPLAY).floor().as_ivec2();
            assert!(!roads.contains(&at), "trucks unload on the road at {at}");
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
