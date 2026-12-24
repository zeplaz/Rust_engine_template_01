//! Power hookup planner: how a builder (an AI faction, or the opt-in prebuilt-grid layer) wires
//! its plants to the buildings that draw power. Pure; callers turn the actions into a substation
//! site commit (the site funnel) and [`PowerLineRequest`](super::request::PowerLineRequest)s (the
//! power-line commit funnel).
//!
//! Shape of a grid it lays (PG-12, [`HookupTuning::distribution`]):
//! plant ─HV─ substation ─MV─ distribution transformer ─LV─ each load.
//! - A load joins the nearest transformer within [`HookupTuning::xfmr_reach_m`] that still has
//!   room ([`HookupTuning::xfmr_mva`]); otherwise a new transformer stands beside it, on the side
//!   facing the nearest plant.
//! - A transformer is fed by MV from the nearest substation within [`HookupTuning::mv_reach_m`];
//!   otherwise a new substation stands beside the transformer.
//! - A substation is fed by HV from the nearest plant.
//! - A load too big for an LV drop takes an MV feeder straight from a substation.
//! - Yard buses are where the voltage changes (PG-0).
//! - Every plant no line touches is then tied by HV to the nearest substation, so all of a
//!   builder's plants feed its grid (a plant that cannot run yet never leaves a town on a dead
//!   feeder).
//!
//! With `distribution` off (the pre-PG-12 shape) loads take LV drops straight from a substation
//! within [`HookupTuning::lv_reach_m`].
//!
//! Units: metres (world XZ); footprints are boxes `[lo, hi]` in metres.

use bevy::prelude::*;

use super::super::corridor_works::is_local_works_cargo;
use super::routing::{route_power_xz, PowerBlockRect};
use crate::entities::production::power::line_rating_mw;
use crate::infrastructure::VoltageClass;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// A building as the planner sees it: id and footprint box in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSite {
    pub id: u64,
    pub lo: Vec2,
    pub hi: Vec2,
}

impl GridSite {
    #[must_use]
    pub fn centre(&self) -> Vec2 {
        (self.lo + self.hi) * 0.5
    }

    /// Distance from `p` to the box (0 inside).
    #[must_use]
    pub fn distance(&self, p: Vec2) -> f32 {
        (self.lo - p).max(p - self.hi).max(Vec2::ZERO).length()
    }

    fn overlaps(&self, other: &GridSite, gap_m: f32) -> bool {
        self.lo.x < other.hi.x + gap_m
            && other.lo.x < self.hi.x + gap_m
            && self.lo.y < other.hi.y + gap_m
            && other.lo.y < self.hi.y + gap_m
    }

    /// A line end inside the footprint, on the side facing `toward`, at a 1 m cell centre at
    /// least half a metre in from the edge (so the attach book picks it up).
    #[must_use]
    pub fn edge_point(&self, toward: Vec2) -> Vec2 {
        let inset = Vec2::splat(0.5);
        let lo = self.lo + inset;
        let hi = (self.hi - inset).max(lo);
        toward.clamp(lo, hi).floor() + Vec2::splat(0.5)
    }
}

/// A load the builder wants on the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLoad {
    pub site: GridSite,
    /// Peak draw (MW): picks the drop voltage.
    pub mw: f32,
    /// A line already touches it (built or under works): nothing to do.
    pub attached: bool,
}

/// Which yard: a substation (HV in, MV / LV out) or a distribution transformer (MV in, LV out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YardKind {
    Substation,
    Transformer,
}

/// A substation / transformer yard the builder owns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridYard {
    pub site: GridSite,
    /// Its feeder already touches it (HV for a substation, MV or HV for a transformer).
    pub fed: bool,
    pub kind: YardKind,
    /// MW it already carries (last solved flow). A planner fills the rest of its room: counting
    /// existing yards as empty piled a 17.5 MW terminal onto a loaded 10 MVA transformer.
    pub load_mw: f32,
}

/// What the builder owns and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HookupView {
    pub plants: Vec<GridSite>,
    /// Ids of plants a line already touches (tied into a grid).
    pub tied_plants: Vec<u64>,
    pub yards: Vec<GridYard>,
    pub loads: Vec<GridLoad>,
    /// Every other footprint a new yard must not overlap (other factions, houses, depots).
    pub obstacles: Vec<GridSite>,
    /// Map size in metres (yards stay inside).
    pub map_m: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookupTuning {
    /// Without a distribution level: farthest a load is from its substation (box to box).
    pub lv_reach_m: f32,
    /// New substation footprint (tiles).
    pub yard_tiles: UVec2,
    /// Clear gap between a new yard and anything else (metres).
    pub yard_gap_m: f32,
    /// Lay the transformer level (PG-12). Off: LV drops straight from substations.
    pub distribution: bool,
    /// New transformer footprint (tiles).
    pub xfmr_tiles: UVec2,
    /// Farthest a load is from its transformer (box to box) before it gets its own.
    pub xfmr_reach_m: f32,
    /// Transformer rating (MVA); a planner fills it to 80 %.
    pub xfmr_mva: f32,
    /// Farthest a transformer is from the substation that feeds it.
    pub mv_reach_m: f32,
}

impl Default for HookupTuning {
    fn default() -> Self {
        Self {
            lv_reach_m: 1600.0,
            yard_tiles: UVec2::new(2, 2),
            yard_gap_m: 16.0,
            distribution: true,
            xfmr_tiles: UVec2::new(2, 2),
            xfmr_reach_m: 640.0,
            xfmr_mva: 40.0,
            mv_reach_m: 4000.0,
        }
    }
}

/// One step of laying the grid.
#[derive(Clone, Debug, PartialEq)]
pub enum HookupAction {
    /// Commit a yard site with its origin tile and footprint.
    Yard { origin_tile: UVec2, kind: YardKind, tiles: UVec2 },
    /// Lay a line along `points` (metres). The polyline already bends around buildings.
    Line { points: Vec<Vec2>, voltage: VoltageClass },
}

impl HookupAction {
    /// Units of hauled material on a line's works bill (a yard is billed as a site: 0 here).
    #[must_use]
    pub fn material_units(&self) -> f32 {
        let Self::Line { points, voltage } = self else {
            return 0.0;
        };
        let length_m: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        super::works::power_line_materials_per_m(*voltage)
            .iter()
            .filter(|(cargo, _)| !is_local_works_cargo(cargo))
            .map(|(_, per_m)| per_m * length_m)
            .sum()
    }
}

impl HookupView {
    /// High-voltage line from one of the builder's footprints to another, around the rest.
    #[must_use]
    pub fn tie_line(&self, from: &GridSite, to: &GridSite) -> HookupAction {
        routed_line(self, from.edge_point(to.centre()), to.edge_point(from.centre()), VoltageClass::High, &[])
    }
}

/// How far a routed line keeps off footprints it does not land on. With none, lines graze yard
/// edges: a pole on a transformer's boundary attaches to it, and power for the next row of the
/// town ran through that transformer (12-09 town test: 33 MW on a 10 MVA yard), and 1 m
/// staircases squeezed between box corners.
const ROUTE_CLEARANCE_M: f32 = 4.0;

/// Orthogonal line from `from` to `to` that goes around `sites` (and the view's obstacles /
/// plants / loads / yards). Footprints that cover an end stay open so the line can land.
#[must_use]
pub fn routed_line(
    view: &HookupView,
    from: Vec2,
    to: Vec2,
    voltage: VoltageClass,
    extra: &[GridSite],
) -> HookupAction {
    let end_ok = |s: &GridSite| s.distance(from) < 1.0 || s.distance(to) < 1.0;
    let blocked: Vec<PowerBlockRect> = view
        .plants
        .iter()
        .chain(view.yards.iter().map(|y| &y.site))
        .chain(view.loads.iter().map(|l| &l.site))
        .chain(view.obstacles.iter())
        .chain(extra.iter())
        .filter(|s| !end_ok(s))
        .map(|s| PowerBlockRect::from_box(s.lo - Vec2::splat(ROUTE_CLEARANCE_M), s.hi + Vec2::splat(ROUTE_CLEARANCE_M)))
        .collect();
    HookupAction::Line {
        // 1 m grain matches graph node keys / attach snap; 16 m tile grain misses footprints.
        points: route_power_xz(from, to, &blocked, 1.0),
        voltage,
    }
}

/// Lowest voltage whose line rating carries `mw` with 25 % headroom.
#[must_use]
pub fn drop_voltage_for(mw: f32) -> VoltageClass {
    [VoltageClass::Low, VoltageClass::Medium]
        .into_iter()
        .find(|v| line_rating_mw(*v) >= mw * 1.25)
        .unwrap_or(VoltageClass::High)
}

/// Drop voltage for a load in a distribution plan: LV through a transformer only when the load
/// fits one transformer's room (80 % of its MVA); bigger customers (a 15 MW steel mill vs 10 MVA
/// yards) take an MV drop straight from the substation. Fed LV, they overloaded and tripped their
/// transformer at map start (12-09 power-town batch) and re-planned a new yard every AI pass.
#[must_use]
pub fn drop_voltage_for_load(mw: f32, xfmr_mva: f32) -> VoltageClass {
    match drop_voltage_for(mw) {
        VoltageClass::Low if mw > xfmr_mva * 0.8 => VoltageClass::Medium,
        v => v,
    }
}

fn nearest<'a>(sites: impl Iterator<Item = &'a GridSite>, p: Vec2) -> Option<&'a GridSite> {
    sites.min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
}

/// A free spot for a `size_tiles` building beside `anchor`, on the side facing `toward` (else
/// turned 90° / 180°), `gap_m` clear of every footprint the view knows and inside the map.
/// Returns the origin tile and the footprint box. `accept` vetoes origin tiles (road access,
/// refused spots); the search moves on to the next candidate.
#[must_use]
pub fn place_site_beside(
    anchor: &GridSite,
    toward: Vec2,
    size_tiles: UVec2,
    gap_m: f32,
    view: &HookupView,
    planned: &[GridSite],
    accept: impl Fn(UVec2) -> bool,
) -> Option<(UVec2, GridSite)> {
    let size = size_tiles.as_vec2() * TILE_METRES_GAMEPLAY;
    let ahead = (toward - anchor.centre()).normalize_or(Vec2::X);
    let dirs = [ahead, ahead.perp(), -ahead.perp(), -ahead];
    // A town is several footprints a few tiles apart. The first ring can overlap a neighbour,
    // so try the same four sides again one and two yard-widths farther out.
    for step in 1..=3 {
        for d in dirs {
            let half = (anchor.hi - anchor.lo) * 0.5;
            let edge = anchor.centre() + d * (half * d.abs()).length();
            let centre = edge + d * (gap_m + size.max_element() * (0.5 * step as f32));
            let origin = ((centre - size * 0.5) / TILE_METRES_GAMEPLAY).round();
            if origin.x < 1.0 || origin.y < 1.0 {
                continue;
            }
            let lo = origin * TILE_METRES_GAMEPLAY;
            let site = GridSite { id: 0, lo, hi: lo + size };
            if view.map_m != Vec2::ZERO
                && (site.hi.x >= view.map_m.x - TILE_METRES_GAMEPLAY
                    || site.hi.y >= view.map_m.y - TILE_METRES_GAMEPLAY)
            {
                continue;
            }
            let blocked = view
                .plants
                .iter()
                .chain(view.loads.iter().map(|l| &l.site))
                .chain(view.yards.iter().map(|y| &y.site))
                .chain(planned.iter())
                .chain(view.obstacles.iter())
                .any(|s| site.overlaps(s, gap_m * 0.5));
            if !blocked && accept(origin.as_uvec2()) {
                return Some((origin.as_uvec2(), site));
            }
        }
    }
    None
}

/// Every action to wire the builder's unattached loads, nearest-to-a-plant first. A builder that
/// acts one step at a time takes the first; the prebuilt layer takes them all in one go (yards it
/// plans are reused by later loads in the same pass).
#[must_use]
pub fn plan_power_hookup(view: &HookupView, t: &HookupTuning) -> Vec<HookupAction> {
    if view.plants.is_empty() {
        return Vec::new();
    }
    if t.distribution {
        return Distribution::new(view).plan(view, t);
    }
    plan_direct(view, t)
}

/// Loads, nearest a plant first (ties by id): the order every planner wires them in.
fn unattached_by_plant_distance(view: &HookupView) -> Vec<&GridLoad> {
    let plant_dist = |l: &GridLoad| nearest(view.plants.iter(), l.site.centre()).map_or(f32::MAX, |p| p.distance(l.site.centre()));
    let mut loads: Vec<&GridLoad> = view.loads.iter().filter(|l| !l.attached).collect();
    loads.sort_by(|a, b| plant_dist(a).total_cmp(&plant_dist(b)).then(a.site.id.cmp(&b.site.id)));
    loads
}

/// Working state of a distribution plan: yards (existing then planned), MW each transformer
/// takes in this plan, and the actions so far.
struct Distribution {
    yards: Vec<GridYard>,
    used_mw: Vec<f32>,
    planned: Vec<GridSite>,
    tied: Vec<u64>,
    out: Vec<HookupAction>,
    /// MV lines laid in this plan: (substation yard index, feeder, index of the line in `out`).
    mv_lines: Vec<(usize, usize, usize)>,
    /// MW reserved on each feeder (one transformer's room per tap).
    feeder_mw: Vec<f32>,
    /// LV drops laid in this plan: (yard index, index of the line in `out`).
    lv_lines: Vec<(usize, usize)>,
}

/// Tap candidates on the orthogonal polyline `pts`, kept on its metre grain: every tile along
/// each segment plus the foot of `p` on it, as (segment index, point). Points within a tile of the
/// far end (the transformer it already feeds) or of any footprint in `clear` are left out: a pole
/// there attaches to that yard / building, and the tap would run through it.
fn tap_points(pts: &[Vec2], p: Vec2, clear: &[GridSite]) -> Vec<(usize, Vec2)> {
    let Some(&last) = pts.last() else {
        return Vec::new();
    };
    let ok = |q: Vec2| q.distance(last) > TILE_METRES_GAMEPLAY && !clear.iter().any(|s| s.distance(q) < TILE_METRES_GAMEPLAY);
    let mut out = Vec::new();
    for (k, w) in pts.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        if len < 1.0 {
            continue;
        }
        let dir = (b - a) / len;
        let foot = (p - a).dot(dir).clamp(0.0, len).round();
        let steps = (len / TILE_METRES_GAMEPLAY).floor() as i32;
        for t in (0..=steps).map(|i| i as f32 * TILE_METRES_GAMEPLAY).chain(std::iter::once(foot)) {
            let q = a + dir * t.round();
            if ok(q) {
                out.push((k, q));
            }
        }
    }
    out
}

impl Distribution {
    fn new(view: &HookupView) -> Self {
        Self {
            yards: view.yards.clone(),
            used_mw: view.yards.iter().map(|y| y.load_mw.max(0.0)).collect(),
            planned: Vec::new(),
            tied: view.tied_plants.clone(),
            out: Vec::new(),
            mv_lines: Vec::new(),
            feeder_mw: Vec::new(),
            lv_lines: Vec::new(),
        }
    }

    fn closest_yard(&self, kind: YardKind, p: Vec2, reach: f32, fits: impl Fn(usize) -> bool) -> Option<usize> {
        self.yards
            .iter()
            .enumerate()
            .filter(|(i, y)| y.kind == kind && y.site.distance(p) <= reach && fits(*i))
            .min_by(|(_, a), (_, b)| a.site.distance(p).total_cmp(&b.site.distance(p)))
            .map(|(i, _)| i)
    }

    fn add_yard(&mut self, view: &HookupView, beside: &GridSite, kind: YardKind, tiles: UVec2, gap_m: f32) -> Option<usize> {
        let plant = nearest(view.plants.iter(), beside.centre())?;
        let (origin_tile, site) = place_site_beside(beside, plant.centre(), tiles, gap_m, view, &self.planned, |_| true)?;
        self.out.push(HookupAction::Yard { origin_tile, kind, tiles });
        self.planned.push(site);
        self.yards.push(GridYard { site, fed: false, kind, load_mw: 0.0 });
        self.used_mw.push(0.0);
        Some(self.yards.len() - 1)
    }

    /// The substation that serves `near`: one in MV reach, else a new one beside it.
    fn substation_for(&mut self, view: &HookupView, t: &HookupTuning, near: &GridSite) -> Option<usize> {
        let reach = t.mv_reach_m;
        self.closest_yard(YardKind::Substation, near.centre(), reach, |_| true)
            .or_else(|| self.add_yard(view, near, YardKind::Substation, t.yard_tiles, t.yard_gap_m))
    }

    fn feed_substation(&mut self, view: &HookupView, i: usize) {
        if self.yards[i].fed {
            return;
        }
        let yard = self.yards[i].site;
        if let Some(plant) = nearest(view.plants.iter(), yard.centre()) {
            let extra: Vec<_> = self.yards.iter().map(|y| y.site).collect();
            self.out.push(routed_line(
                view,
                plant.edge_point(yard.centre()),
                yard.edge_point(plant.centre()),
                VoltageClass::High,
                &extra,
            ));
            self.yards[i].fed = true;
            self.tied.push(plant.id);
        }
    }

    /// MV line to transformer `x` from substation `s`, laid like a real radial distribution
    /// feeder: a tap on the nearest feeder this plan already runs from `s` (one trunk down to a
    /// town with laterals, not a comb of parallel lines back to the yard). A new feeder leaves
    /// the substation only when no feeder in reach has room for one more transformer (80 % of
    /// the MV line rating), so parallel lines appear only where the load needs them.
    fn feed_transformer(&mut self, view: &HookupView, t: &HookupTuning, s: usize, x: usize) {
        let (sub, xfmr) = (self.yards[s].site, self.yards[x].site);
        let target = xfmr.centre();
        let from_sub = sub.edge_point(target);
        let reserve = t.xfmr_mva * 0.8;
        let feeder_room = line_rating_mw(VoltageClass::Medium) * 0.8;
        let clear: Vec<GridSite> = view
            .plants
            .iter()
            .chain(view.loads.iter().map(|l| &l.site))
            .chain(self.yards.iter().map(|y| &y.site))
            .copied()
            .collect();
        let tap = self
            .mv_lines
            .iter()
            .filter(|(fs, f, _)| *fs == s && self.feeder_mw[*f] + reserve <= feeder_room)
            .flat_map(|&(_, f, li)| match &self.out[li] {
                HookupAction::Line { points, .. } => {
                    tap_points(points, target, &clear).into_iter().map(|(k, q)| (f, li, k, q)).collect()
                }
                HookupAction::Yard { .. } => Vec::new(),
            })
            .min_by(|a, b| a.3.distance(target).total_cmp(&b.3.distance(target)));
        let (from, feeder) = match tap {
            Some((f, li, k, q)) if q.distance(target) < from_sub.distance(target) - TILE_METRES_GAMEPLAY => {
                if let HookupAction::Line { points, .. } = &mut self.out[li] {
                    if points[k].distance(q) > 0.5 && points[k + 1].distance(q) > 0.5 {
                        points.insert(k + 1, q);
                    }
                }
                (q, f)
            }
            _ => {
                self.feeder_mw.push(0.0);
                (from_sub, self.feeder_mw.len() - 1)
            }
        };
        self.feeder_mw[feeder] += reserve;
        let extra: Vec<_> = self.yards.iter().map(|y| y.site).collect();
        self.out.push(routed_line(view, from, xfmr.edge_point(sub.centre()), VoltageClass::Medium, &extra));
        self.mv_lines.push((s, feeder, self.out.len() - 1));
    }

    fn plan(mut self, view: &HookupView, t: &HookupTuning) -> Vec<HookupAction> {
        // A standing substation without its HV feeder serves nothing: feed it before anything else.
        for i in 0..self.yards.len() {
            if self.yards[i].kind == YardKind::Substation {
                self.feed_substation(view, i);
            }
        }
        for load in unattached_by_plant_distance(view) {
            let c = load.site.centre();
            let reach_pad = (load.site.hi - load.site.lo).max_element() * 0.5;
            let voltage = drop_voltage_for_load(load.mw, t.xfmr_mva);
            let feeder = if voltage == VoltageClass::Low {
                let room = t.xfmr_mva * 0.8;
                let used = self.used_mw.clone();
                let found = self.closest_yard(YardKind::Transformer, c, t.xfmr_reach_m + reach_pad, |i| used[i] + load.mw <= room);
                let Some(x) = found.or_else(|| self.add_yard(view, &load.site, YardKind::Transformer, t.xfmr_tiles, t.yard_gap_m)) else {
                    continue;
                };
                if !self.yards[x].fed {
                    let xfmr = self.yards[x].site;
                    let Some(s) = self.substation_for(view, t, &xfmr) else { continue };
                    self.feed_transformer(view, t, s, x);
                    self.yards[x].fed = true;
                    self.feed_substation(view, s);
                }
                x
            } else {
                let Some(s) = self.substation_for(view, t, &load.site) else { continue };
                self.feed_substation(view, s);
                s
            };
            self.used_mw[feeder] += load.mw;
            let yard = self.yards[feeder].site;
            let mut extra: Vec<_> = self.yards.iter().map(|y| y.site).collect();
            if voltage == VoltageClass::Low {
                // Each transformer's LV circuit stays its own: graph nodes are 1 m cells, so a
                // drop sharing a cell with a neighbour's drop would join the two circuits and
                // feed one town block through the wrong transformer.
                extra.extend(self.lv_lines.iter().filter(|(y, _)| *y != feeder).flat_map(|&(_, li)| match &self.out[li] {
                    HookupAction::Line { points, .. } => points
                        .windows(2)
                        .map(|w| GridSite { id: 0, lo: w[0].min(w[1]), hi: w[0].max(w[1]) })
                        .collect::<Vec<_>>(),
                    HookupAction::Yard { .. } => Vec::new(),
                }));
            }
            self.out.push(routed_line(view, yard.edge_point(c), load.site.edge_point(yard.centre()), voltage, &extra));
            if voltage == VoltageClass::Low {
                self.lv_lines.push((feeder, self.out.len() - 1));
            }
        }
        for plant in view.plants.iter().filter(|p| !self.tied.contains(&p.id)) {
            let subs = self.yards.iter().filter(|y| y.kind == YardKind::Substation).map(|y| &y.site);
            let Some(yard) = nearest(subs, plant.centre()) else { break };
            let extra: Vec<_> = self.yards.iter().map(|y| y.site).collect();
            self.out.push(routed_line(
                view,
                plant.edge_point(yard.centre()),
                yard.edge_point(plant.centre()),
                VoltageClass::High,
                &extra,
            ));
        }
        self.out
    }
}

/// Pre-PG-12 shape: plant ─HV─ substation ─LV─ load.
fn plan_direct(view: &HookupView, t: &HookupTuning) -> Vec<HookupAction> {
    let mut yards = view.yards.clone();
    let mut new_yards: Vec<GridYard> = Vec::new();
    let loads = unattached_by_plant_distance(view);
    let mut out = Vec::new();
    let mut tied: Vec<u64> = view.tied_plants.clone();
    for load in loads {
        let c = load.site.centre();
        let in_reach = |y: &&mut GridYard| y.site.distance(c) - (load.site.hi - load.site.lo).max_element() * 0.5 <= t.lv_reach_m;
        let idx = yards
            .iter_mut()
            .enumerate()
            .filter(|(_, y)| in_reach(y))
            .min_by(|(_, a), (_, b)| a.site.distance(c).total_cmp(&b.site.distance(c)))
            .map(|(i, _)| i);
        let idx = match idx {
            Some(i) => i,
            None => {
                let Some(plant) = nearest(view.plants.iter(), c) else { continue };
                let planned: Vec<GridSite> = new_yards.iter().map(|y| y.site).collect();
                let Some((origin_tile, site)) = place_site_beside(&load.site, plant.centre(), t.yard_tiles, t.yard_gap_m, view, &planned, |_| true) else {
                    continue;
                };
                out.push(HookupAction::Yard { origin_tile, kind: YardKind::Substation, tiles: t.yard_tiles });
                let y = GridYard { site, fed: false, kind: YardKind::Substation, load_mw: 0.0 };
                new_yards.push(y);
                yards.push(y);
                yards.len() - 1
            }
        };
        let yard = yards[idx].site;
        let extra: Vec<_> = yards.iter().map(|y| y.site).collect();
        if !yards[idx].fed {
            if let Some(plant) = nearest(view.plants.iter(), yard.centre()) {
                out.push(routed_line(
                    view,
                    plant.edge_point(yard.centre()),
                    yard.edge_point(plant.centre()),
                    VoltageClass::High,
                    &extra,
                ));
                yards[idx].fed = true;
                tied.push(plant.id);
            }
        }
        out.push(routed_line(
            view,
            yard.edge_point(c),
            load.site.edge_point(yard.centre()),
            drop_voltage_for(load.mw),
            &extra,
        ));
    }
    // Tie every remaining plant into the nearest substation.
    for plant in view.plants.iter().filter(|p| !tied.contains(&p.id)) {
        let Some(yard) = nearest(yards.iter().map(|y| &y.site), plant.centre()) else {
            break;
        };
        let extra: Vec<_> = yards.iter().map(|y| y.site).collect();
        out.push(routed_line(
            view,
            plant.edge_point(yard.centre()),
            yard.edge_point(plant.centre()),
            VoltageClass::High,
            &extra,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(id: u64, tx: f32, tz: f32, w: f32, d: f32) -> GridSite {
        let lo = Vec2::new(tx, tz) * TILE_METRES_GAMEPLAY;
        GridSite { id, lo, hi: lo + Vec2::new(w, d) * TILE_METRES_GAMEPLAY }
    }

    fn load(id: u64, tx: f32, tz: f32) -> GridLoad {
        GridLoad { site: site(id, tx, tz, 3.0, 3.0), mw: 0.7, attached: false }
    }

    fn direct() -> HookupTuning {
        HookupTuning { distribution: false, ..Default::default() }
    }

    fn count(a: &[HookupAction], kind: Option<YardKind>, voltage: Option<VoltageClass>) -> usize {
        a.iter()
            .filter(|x| match x {
                HookupAction::Yard { kind: k, .. } => kind == Some(*k),
                HookupAction::Line { voltage: v, .. } => voltage == Some(*v),
            })
            .count()
    }

    /// A far town needing several transformers gets one MV trunk with taps, not a comb of
    /// parallel lines back to the substation (12-09 dam valley run: 5 x 1.5 km parallel feeders).
    #[test]
    fn far_town_transformers_tap_one_mv_trunk() {
        // A substation already stands by the plant; four 7 MW loads 100 tiles away each need
        // their own 10 MVA transformer (80 % room = 8 MW).
        let big = |id, tx, tz| GridLoad { site: site(id, tx, tz, 3.0, 3.0), mw: 7.0, attached: false };
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            yards: vec![GridYard { site: site(9, 16.0, 10.0, 2.0, 2.0), fed: true, kind: YardKind::Substation, load_mw: 0.0 }],
            loads: vec![big(2, 20.0, 110.0), big(3, 40.0, 110.0), big(4, 60.0, 110.0), big(5, 80.0, 110.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning { xfmr_mva: 10.0, ..Default::default() });
        assert_eq!(count(&a, Some(YardKind::Substation), None), 0, "uses the standing substation: {a:?}");
        let xfmrs = count(&a, Some(YardKind::Transformer), None);
        assert_eq!(xfmrs, 4, "{a:?}");
        let mv_m: f32 = a
            .iter()
            .filter_map(|x| match x {
                HookupAction::Line { points, voltage: VoltageClass::Medium } => {
                    Some(points.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>())
                }
                _ => None,
            })
            .sum();
        // One substation-to-town run (~100 tiles) plus short taps, not one run per transformer.
        let run_m = 100.0 * TILE_METRES_GAMEPLAY;
        assert!(mv_m < run_m * 2.0, "MV {mv_m:.0} m for {xfmrs} transformers: {a:?}");
        // Every tap lands on a vertex of an earlier MV line (shared graph node).
        let mv: Vec<&Vec<Vec2>> = a
            .iter()
            .filter_map(|x| match x {
                HookupAction::Line { points, voltage: VoltageClass::Medium } => Some(points),
                _ => None,
            })
            .collect();
        for (i, l) in mv.iter().enumerate().skip(1) {
            let start = l[0];
            let on_earlier = mv[..i].iter().any(|e| e.iter().any(|p| p.distance(start) < 0.01));
            assert!(on_earlier, "tap {i} starts off the trunk: {start:?}");
        }
    }

    #[test]
    fn no_plant_no_grid() {
        let v = HookupView { loads: vec![load(1, 10.0, 10.0)], ..Default::default() };
        assert!(plan_power_hookup(&v, &HookupTuning::default()).is_empty());
    }

    #[test]
    fn a_town_gets_substation_mv_transformer_and_a_drop_each() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 60.0, 10.0), load(3, 66.0, 10.0), load(4, 60.0, 16.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        let shape = (
            count(&a, Some(YardKind::Substation), None),
            count(&a, Some(YardKind::Transformer), None),
            count(&a, None, Some(VoltageClass::High)),
            count(&a, None, Some(VoltageClass::Medium)),
            count(&a, None, Some(VoltageClass::Low)),
        );
        assert_eq!(shape, (1, 1, 1, 1, 3), "{a:?}");
        let HookupAction::Yard { kind: YardKind::Transformer, origin_tile, .. } = a[0] else { panic!("transformer first: {a:?}") };
        assert!(origin_tile.x < 60 && origin_tile.x > 14, "beside the town, toward the plant: {origin_tile:?}");
    }

    #[test]
    fn a_full_transformer_makes_the_next_loads_take_another() {
        let heavy = |id, tx| GridLoad { site: site(id, tx, 10.0, 3.0, 3.0), mw: 12.0, attached: false };
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![heavy(2, 60.0), heavy(3, 64.0), heavy(4, 68.0), heavy(5, 72.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        assert_eq!(count(&a, Some(YardKind::Transformer), None), 2, "32 MVA usable per transformer: {a:?}");
        assert_eq!(count(&a, Some(YardKind::Substation), None), 1, "both fed from one substation");
        assert_eq!(count(&a, None, Some(VoltageClass::Medium)), 2);
    }

    #[test]
    fn a_big_load_takes_mv_straight_from_the_substation() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![GridLoad { site: site(2, 80.0, 10.0, 6.0, 6.0), mw: 60.0, attached: false }],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        assert_eq!(count(&a, Some(YardKind::Transformer), None), 0, "{a:?}");
        assert_eq!(count(&a, Some(YardKind::Substation), None), 1);
        assert_eq!(count(&a, None, Some(VoltageClass::Medium)), 1);
    }

    #[test]
    fn a_second_town_reuses_the_substation_in_mv_reach() {
        let mut v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 60.0, 10.0), load(3, 160.0, 10.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        assert_eq!(count(&a, Some(YardKind::Substation), None), 1, "{a:?}");
        assert_eq!(count(&a, Some(YardKind::Transformer), None), 2, "one per town");
        // Built, fed and attached: nothing left to do.
        for act in &a {
            if let HookupAction::Yard { origin_tile, kind, tiles } = act {
                let lo = origin_tile.as_vec2() * TILE_METRES_GAMEPLAY;
                let site = GridSite { id: 9, lo, hi: lo + tiles.as_vec2() * TILE_METRES_GAMEPLAY };
                v.yards.push(GridYard { site, fed: true, kind: *kind, load_mw: 0.0 });
            }
        }
        v.tied_plants = vec![1];
        for l in &mut v.loads {
            l.attached = true;
        }
        assert!(plan_power_hookup(&v, &HookupTuning::default()).is_empty());
    }

    #[test]
    fn a_cluster_gets_one_fed_substation_and_a_drop_each() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 60.0, 10.0), load(3, 66.0, 10.0), load(4, 60.0, 16.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &direct());
        let yards = a.iter().filter(|x| matches!(x, HookupAction::Yard { .. })).count();
        let hv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::High, .. })).count();
        let lv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::Low, .. })).count();
        assert_eq!((yards, hv, lv), (1, 1, 3), "{a:?}");
        // The yard sits between the cluster and the plant (west of the loads), clear of them.
        let HookupAction::Yard { origin_tile, .. } = a[0] else { panic!("yard first: {a:?}") };
        assert!(origin_tile.x < 60 && origin_tile.x > 14, "{origin_tile:?}");
    }

    #[test]
    fn a_tight_pair_away_from_the_plant_still_gets_a_drop_each() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 120.0, 40.0), load(3, 126.0, 46.0)],
            ..Default::default()
        };
        for t in [direct(), HookupTuning::default()] {
            let a = plan_power_hookup(&v, &t);
            let lv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::Low, .. })).count();
            assert_eq!(lv, 2, "{a:?}");
        }
    }

    #[test]
    fn line_ends_land_inside_the_footprints_they_join() {
        let plant = site(1, 10.0, 10.0, 4.0, 4.0);
        let v = HookupView { plants: vec![plant], loads: vec![load(2, 80.0, 40.0)], ..Default::default() };
        for a in plan_power_hookup(&v, &HookupTuning::default()) {
            if let HookupAction::Line { ref points, .. } = a {
                assert!(points.len() >= 2, "{a:?}");
                assert!(points.first() != points.last());
                let from = points[0];
                assert!((from.fract() - Vec2::splat(0.5)).length() < 1e-4, "1 m cell centre");
            }
        }
        let p = plant.edge_point(Vec2::new(5000.0, 5000.0));
        assert_eq!(plant.distance(p), 0.0);
        assert!(p.x < plant.hi.x && p.y < plant.hi.y);
    }

    #[test]
    fn a_far_load_gets_its_own_substation_and_a_near_one_reuses_it() {
        let mut v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 60.0, 10.0), load(3, 300.0, 10.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &direct());
        assert_eq!(a.iter().filter(|x| matches!(x, HookupAction::Yard { .. })).count(), 2);
        // With the near yard built and fed, and load 2 attached, only load 3's work is left.
        let HookupAction::Yard { origin_tile, .. } = a[0] else { panic!() };
        let lo = origin_tile.as_vec2() * TILE_METRES_GAMEPLAY;
        v.yards = vec![GridYard { site: GridSite { id: 9, lo, hi: lo + Vec2::splat(32.0) }, fed: true, kind: YardKind::Substation, load_mw: 0.0 }];
        v.loads[0].attached = true;
        let b = plan_power_hookup(&v, &direct());
        assert_eq!(b.iter().filter(|x| matches!(x, HookupAction::Yard { .. })).count(), 1);
        assert_eq!(b.iter().filter(|x| matches!(x, HookupAction::Line { .. })).count(), 2, "{b:?}");
    }

    #[test]
    fn every_plant_is_tied_into_the_grid_once() {
        let mut v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0), site(5, 10.0, 30.0, 6.0, 6.0)],
            loads: vec![load(2, 60.0, 10.0)],
            ..Default::default()
        };
        for t in [direct(), HookupTuning::default()] {
            let a = plan_power_hookup(&v, &t);
            let hv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::High, .. })).count();
            assert_eq!(hv, 2, "feeder from the nearest plant + a tie from the other: {a:?}");
        }
        v.tied_plants = vec![1, 5];
        v.loads[0].attached = true;
        assert!(plan_power_hookup(&v, &HookupTuning::default()).is_empty());
    }

    #[test]
    fn drop_voltage_follows_the_load() {
        assert_eq!(drop_voltage_for(0.7), VoltageClass::Low);
        assert_eq!(drop_voltage_for(60.0), VoltageClass::Medium);
        assert_eq!(drop_voltage_for(500.0), VoltageClass::High);
        // Distribution plan: a 15 MW mill exceeds a 10 MVA transformer's 8 MW room → MV drop.
        assert_eq!(drop_voltage_for_load(15.0, 10.0), VoltageClass::Medium);
        assert_eq!(drop_voltage_for_load(4.0, 10.0), VoltageClass::Low);
        assert_eq!(drop_voltage_for_load(15.0, 40.0), VoltageClass::Low);
    }
}
