//! Power hookup planner: how a builder (an AI faction, or the opt-in prebuilt-grid layer) wires
//! its plants to the buildings that draw power. Pure; callers turn the actions into a substation
//! site commit (the site funnel) and [`PowerLineRequest`](super::request::PowerLineRequest)s (the
//! power-line commit funnel).
//!
//! Shape of a grid it lays: plant ─HV─ substation ─LV─ each load. A load joins the nearest
//! substation within [`HookupTuning::lv_reach_m`]; with none in reach, a new substation is placed
//! beside it on the side facing the nearest plant and fed by one HV line from that plant. The
//! substation's yard bus is where the voltage changes (PG-0). LV drops are sized to the load: a
//! load above the LV rating gets an MV drop. Every plant no line touches is then tied by HV to the
//! nearest substation, so all of a builder's plants feed its grid (and a plant that cannot run
//! yet — research, start-up — never leaves a town on a dead feeder).
//!
//! Units: metres (world XZ); footprints are boxes `[lo, hi]` in metres.

use bevy::prelude::*;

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

/// A substation / transformer yard the builder owns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridYard {
    pub site: GridSite,
    /// An HV feeder already touches it.
    pub fed: bool,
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
    /// Farthest a load is from its substation (box to box) before it gets its own.
    pub lv_reach_m: f32,
    /// New substation footprint (tiles).
    pub yard_tiles: UVec2,
    /// Clear gap between a new substation and anything else (metres).
    pub yard_gap_m: f32,
}

impl Default for HookupTuning {
    fn default() -> Self {
        Self { lv_reach_m: 1600.0, yard_tiles: UVec2::new(2, 2), yard_gap_m: 16.0 }
    }
}

/// One step of laying the grid.
#[derive(Clone, Debug, PartialEq)]
pub enum HookupAction {
    /// Commit a substation site with its origin tile (footprint = `HookupTuning::yard_tiles`).
    Yard { origin_tile: UVec2 },
    /// Lay a line between two points (metres).
    Line { from: Vec2, to: Vec2, voltage: VoltageClass },
}

/// Lowest voltage whose line rating carries `mw` with 25 % headroom.
#[must_use]
pub fn drop_voltage_for(mw: f32) -> VoltageClass {
    [VoltageClass::Low, VoltageClass::Medium]
        .into_iter()
        .find(|v| line_rating_mw(*v) >= mw * 1.25)
        .unwrap_or(VoltageClass::High)
}

fn nearest<'a>(sites: impl Iterator<Item = &'a GridSite>, p: Vec2) -> Option<&'a GridSite> {
    sites.min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
}

/// A free spot for a `size_tiles` building beside `anchor`, on the side facing `toward` (else
/// turned 90° / 180°), `gap_m` clear of every footprint the view knows and inside the map.
/// Returns the origin tile and the footprint box.
#[must_use]
pub fn place_site_beside(
    anchor: &GridSite,
    toward: Vec2,
    size_tiles: UVec2,
    gap_m: f32,
    view: &HookupView,
    planned: &[GridSite],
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
            if !blocked {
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
    let mut yards = view.yards.clone();
    let mut new_yards: Vec<GridYard> = Vec::new();
    let mut loads: Vec<&GridLoad> = view.loads.iter().filter(|l| !l.attached).collect();
    let plant_dist = |l: &GridLoad| nearest(view.plants.iter(), l.site.centre()).map_or(f32::MAX, |p| p.distance(l.site.centre()));
    loads.sort_by(|a, b| plant_dist(a).total_cmp(&plant_dist(b)).then(a.site.id.cmp(&b.site.id)));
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
                let Some((origin_tile, site)) = place_site_beside(&load.site, plant.centre(), t.yard_tiles, t.yard_gap_m, view, &planned) else {
                    continue;
                };
                out.push(HookupAction::Yard { origin_tile });
                let y = GridYard { site, fed: false };
                new_yards.push(y);
                yards.push(y);
                yards.len() - 1
            }
        };
        let yard = yards[idx].site;
        if !yards[idx].fed {
            if let Some(plant) = nearest(view.plants.iter(), yard.centre()) {
                out.push(HookupAction::Line {
                    from: plant.edge_point(yard.centre()),
                    to: yard.edge_point(plant.centre()),
                    voltage: VoltageClass::High,
                });
                yards[idx].fed = true;
                tied.push(plant.id);
            }
        }
        out.push(HookupAction::Line {
            from: yard.edge_point(c),
            to: load.site.edge_point(yard.centre()),
            voltage: drop_voltage_for(load.mw),
        });
    }
    // Tie every remaining plant into the nearest substation.
    for plant in view.plants.iter().filter(|p| !tied.contains(&p.id)) {
        let Some(yard) = nearest(yards.iter().map(|y| &y.site), plant.centre()) else {
            break;
        };
        out.push(HookupAction::Line {
            from: plant.edge_point(yard.centre()),
            to: yard.edge_point(plant.centre()),
            voltage: VoltageClass::High,
        });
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

    #[test]
    fn no_plant_no_grid() {
        let v = HookupView { loads: vec![load(1, 10.0, 10.0)], ..Default::default() };
        assert!(plan_power_hookup(&v, &HookupTuning::default()).is_empty());
    }

    #[test]
    fn a_cluster_gets_one_fed_substation_and_a_drop_each() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 60.0, 10.0), load(3, 66.0, 10.0), load(4, 60.0, 16.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        let yards = a.iter().filter(|x| matches!(x, HookupAction::Yard { .. })).count();
        let hv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::High, .. })).count();
        let lv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::Low, .. })).count();
        assert_eq!((yards, hv, lv), (1, 1, 3), "{a:?}");
        // The yard sits between the cluster and the plant (west of the loads), clear of them.
        let HookupAction::Yard { origin_tile } = a[0] else { panic!("yard first: {a:?}") };
        assert!(origin_tile.x < 60 && origin_tile.x > 14, "{origin_tile:?}");
    }

    #[test]
    fn a_tight_pair_away_from_the_plant_still_gets_a_drop_each() {
        let v = HookupView {
            plants: vec![site(1, 10.0, 10.0, 4.0, 4.0)],
            loads: vec![load(2, 120.0, 40.0), load(3, 126.0, 46.0)],
            ..Default::default()
        };
        let a = plan_power_hookup(&v, &HookupTuning::default());
        let lv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::Low, .. })).count();
        assert_eq!(lv, 2, "{a:?}");
    }

    #[test]
    fn line_ends_land_inside_the_footprints_they_join() {
        let plant = site(1, 10.0, 10.0, 4.0, 4.0);
        let v = HookupView { plants: vec![plant], loads: vec![load(2, 80.0, 40.0)], ..Default::default() };
        for a in plan_power_hookup(&v, &HookupTuning::default()) {
            if let HookupAction::Line { from, to, .. } = a {
                assert!(from != to);
                assert!((from.fract() - Vec2::splat(0.5)).length() < 1e-4, "1 m cell centre");
                let _ = to;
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
        let a = plan_power_hookup(&v, &HookupTuning::default());
        assert_eq!(a.iter().filter(|x| matches!(x, HookupAction::Yard { .. })).count(), 2);
        // With the near yard built and fed, and load 2 attached, only load 3's work is left.
        let HookupAction::Yard { origin_tile } = a[0] else { panic!() };
        let lo = origin_tile.as_vec2() * TILE_METRES_GAMEPLAY;
        v.yards = vec![GridYard { site: GridSite { id: 9, lo, hi: lo + Vec2::splat(32.0) }, fed: true }];
        v.loads[0].attached = true;
        let b = plan_power_hookup(&v, &HookupTuning::default());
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
        let a = plan_power_hookup(&v, &HookupTuning::default());
        let hv = a.iter().filter(|x| matches!(x, HookupAction::Line { voltage: VoltageClass::High, .. })).count();
        assert_eq!(hv, 2, "feeder from the nearest plant + a tie from the other: {a:?}");
        v.tied_plants = vec![1, 5];
        v.loads[0].attached = true;
        assert!(plan_power_hookup(&v, &HookupTuning::default()).is_empty());
    }

    #[test]
    fn drop_voltage_follows_the_load() {
        assert_eq!(drop_voltage_for(0.7), VoltageClass::Low);
        assert_eq!(drop_voltage_for(60.0), VoltageClass::Medium);
        assert_eq!(drop_voltage_for(500.0), VoltageClass::High);
    }
}
