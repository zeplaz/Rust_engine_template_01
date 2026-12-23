//! Corridor works (PLAN-ROADS-v1, RD-6 cost item): a road, railway or bridge the player places
//! has a **material bill** — the line's surface per metre by tier (`road_tiers.ron`
//! `materials_per_m`, rail `rail_materials_per_m`) plus each bridge's `materials_per_m` × length.
//! Trucks haul the bill: each unsupplied line has a **works site** in the logistics order sim (a
//! cleared drop-off yard beside the line, near its middle or before its bridge, clear of junctions;
//! gone when the line is supplied); one-off runs bring each cargo from the owner's nearest stocked site,
//! and what has unloaded at the works site is what is delivered. The line's construction progress
//! never runs ahead of the share delivered (a starved line stops, like a starved building site).
//! No money: materials + local Labour (Labour is billed but auto-delivered — not trucked).
//!
//! - [`register_corridor_works_system`]: sole writer of [`CorridorWorksBook`] rows (new charged
//!   lines → bill; removed lines → dropped).
//! - [`sync_corridor_works_sites_system`]: one [`CorridorWorksSite`] endpoint per open line
//!   (spawned with a [`LogisticsOrderSite`], despawned when the line is supplied or removed).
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
    /// Where the line's material is unloaded (tile units): the middle of the line, or one bank of
    /// a line that carries a bridge.
    pub mid: Vec2,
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
        let (mid, other_bank) = unload_points(&pts, &decks, &|p| junctions.iter().any(|j| j.distance(p) < 0.5));
        book.works.insert(
            seg.id,
            CorridorWorks {
                segment_id: seg.id,
                owner: OwnerId(seg.owner_slot),
                mid,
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

/// The order-sim endpoint of one line's works (where its material is unloaded).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct CorridorWorksSite {
    pub segment_id: u32,
    /// Point on the line the drop-off serves ([`CorridorWorks::mid`] when it was laid out).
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

/// One works site per open line: spawned with its drop-off yard beside the line, despawned when the line
/// is supplied (its material went into the line), removed, or unloads on its other bank now.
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
        match book.works.get(&site.segment_id) {
            Some(w) if !w.closed && site.anchor == w.mid => have.push(site.segment_id),
            _ => commands.entity(entity).despawn(),
        }
    }
    let fresh: Vec<_> = book.works.values().filter(|w| !w.closed && !have.contains(&w.segment_id)).collect();
    if fresh.is_empty() {
        return;
    }
    let mut used = road_and_verge_tiles(Some(&*network));
    used.extend(buildings.iter().flat_map(|b| b.tiles.iter().copied()));
    used.extend(yards.iter().flat_map(|y| y.tiles.iter().copied()));
    for w in fresh {
        let yard = drop_off_yard(w.mid, &|t| {
            t.cmplt(IVec2::ZERO).any() || used.contains(&t) || (water.ready() && water.is_water(t.x, t.y))
        });
        let at_m = yard.as_ref().map_or(w.mid, |y| y.centre) * TILE_METRES_GAMEPLAY;
        let mut site = commands.spawn((
            Name::new(format!("Corridor works {}", w.segment_id)),
            CorridorWorksSite { segment_id: w.segment_id, anchor: w.mid },
            LogisticsOrderSite {
                name: format!("Works {}", w.segment_id),
                owner: w.owner,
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
        let pick = snap
            .sites
            .iter()
            .filter(|s| s.owner == owner && !works_sites.contains(&s.id))
            .filter_map(|s| {
                let row = s.stock.iter().find(|r| r.cargo == m.cargo)?;
                let a = asked.get(&(s.id, m.cargo.clone())).copied().unwrap_or(0);
                let free = row.on_hand.saturating_sub(row.reserved_out).saturating_sub(a);
                (free > 0).then(|| (s.id, free, Vec2::from(s.world_xz).distance(mid_m)))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
        if let Some((source, free, _)) = pick {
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

/// Every open run to this bridge line's works site is waiting for a way there, and nothing has been
/// unloaded or is on the road.
#[must_use]
fn no_way_to_bank(w: &CorridorWorks, site: SiteId, snap: &LogisticsOrdersSnapshot) -> bool {
    if w.other_bank.is_none() {
        return false;
    }
    let mut open = snap.orders.iter().filter(|o| o.sink == site && !o.status.is_terminal()).peekable();
    open.peek().is_some()
        && open.all(|o| {
            o.delivered == 0 && o.in_flight == 0 && matches!(o.status, OrderStatus::Waiting(WaitReason::Unreachable))
        })
}

/// Books what has unloaded at each works site and sends one-off runs for the rest. A supplied line
/// cancels its leftover runs and closes (its works site is then released).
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
    let site_of: BTreeMap<u32, SiteId> = sites.iter().map(|(w, id)| (w.segment_id, id.0)).collect();
    let works_sites: Vec<SiteId> = site_of.values().copied().collect();
    let mut pass = WorksSupplyPass { snap: &snapshot.0, works_sites: &works_sites, asked: &mut asked, requests: &mut requests };
    let mut ordered = 0.0;
    let mut changed = false;
    for w in book.works.values_mut().filter(|w| !w.closed) {
        let Some(&site) = site_of.get(&w.segment_id) else {
            continue;
        };
        if w.site != Some(site) {
            w.site = Some(site);
            changed = true;
        }
        if no_way_to_bank(w, site, &snapshot.0) {
            // Nothing got here yet: unload on the other bank (a new works site).
            let other = w.other_bank.replace(w.mid);
            w.mid = other.unwrap_or(w.mid);
            w.site = None;
            changed = true;
            continue;
        }
        let row = WorksBillRow { owner: w.owner, mid: w.mid, bill: &mut w.bill, last_source: &mut w.last_source, closed: &mut w.closed };
        let (c, o) = supply_works_bill(row, site, &mut pass);
        changed |= c;
        ordered += o;
    }
    if changed {
        book.ordered_total += ordered;
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Progress caps for the transport edges of unfinished lines.
pub fn publish_corridor_works_caps_system(
    book: Res<CorridorWorksBook>,
    network: Res<CorridorNetwork>,
    directory: Res<TransportEdgeDirectory>,
    mut caps: ResMut<CorridorWorksCaps>,
) {
    if !book.is_changed() && !directory.is_changed() {
        return;
    }
    let mut by_edge = HashMap::new();
    for w in book.works.values().filter(|w| !w.supplied()) {
        let Some(seg) = network.segment(w.segment_id) else {
            continue;
        };
        let ratio = w.delivered_ratio();
        for (a, b) in seg.spans() {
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
            mid: Vec2::ZERO,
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
            mid: Vec2::new(10.0, 0.0),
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
        let mut w = gravel_works(120.0);
        assert!(!no_way_to_bank(&w, site, &snap(vec![order(cut, 0, 0)])), "a plain road has no other bank");
        w.other_bank = Some(Vec2::new(10.0, 8.0));
        assert!(no_way_to_bank(&w, site, &snap(vec![order(cut, 0, 0)])));
        assert!(!no_way_to_bank(&w, site, &snap(vec![])), "nothing asked for yet");
        assert!(!no_way_to_bank(&w, site, &snap(vec![order(cut, 4, 0)])), "some of it got here");
        assert!(!no_way_to_bank(&w, site, &snap(vec![order(cut, 0, 4)])), "a truck is on its way");
        assert!(!no_way_to_bank(&w, site, &snap(vec![order(OrderStatus::Waiting(WaitReason::NoVehicles), 0, 0)])));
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
