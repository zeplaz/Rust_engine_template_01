//! Shape of a road works drop-off yard: how big it is for its job, where it goes, and the player's
//! say in both, before the line is ordered (road sheet) and while the yard stands (yard card).
//!
//! - [`YardSize`]: a yard is as big as the material it has to take, unless the player picks a size.
//! - [`preview_works_yard_system`]: sole writer of [`WorksYardGhost`]. While a line is drawn it puts
//!   the yard that line would get into [`ActiveRoadPlacement::yard`], which finishing the line orders
//!   with it; while a standing yard is being moved it shows the new ground.
//! - [`apply_works_yard_commands_system`]: resizes, swaps or closes a standing yard.
//!
//! The preview never changes the game; the yards themselves are spawned by `corridor_works`.

use std::collections::HashSet;

use bevy::prelude::*;

use super::build_tool_authority::ActiveBuildTool;
use super::corridor_tool::{CorridorToolKind, StretchCheck};
use super::corridor_works::yard_slots::RoadWorksRules;
use super::corridor_works::{is_local_works_cargo, CorridorWorks, CorridorWorksBook, CorridorWorksSite};
use super::roads::{corridor_tool_kind, ActiveRoadPlacement};
use super::site_staging::{LotGround, LotPlanQueue, SiteAccessTrack, SiteStagingArea};
use crate::economy::logistics::orders::{LogisticsOrderSite, OwnerId};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// How far from its line (tiles, to the yard's nearest edge) a player may put a works yard.
pub const YARD_REACH_TILES: f32 = 12.0;

/// How big a works yard is. New ones are small or medium; more room is what a road depot is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum YardSize {
    Small,
    Medium,
    Large,
}

impl YardSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
    /// Sizes a yard can be given.
    pub const OFFERED: [Self; 2] = [Self::Small, Self::Medium];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Tiles along the road and away from it.
    #[must_use]
    pub const fn tiles(self) -> IVec2 {
        match self {
            Self::Small => IVec2::new(2, 2),
            Self::Medium => IVec2::new(3, 2),
            Self::Large => IVec2::new(4, 3),
        }
    }

    /// The size for `units` of hauled material: about 400 m of gravel road fits a small yard.
    #[must_use]
    pub fn for_units(units: f32) -> Self {
        if units <= 250.0 { Self::Small } else { Self::Medium }
    }

    /// The size of a standing yard, by its ground.
    #[must_use]
    pub fn of(area: &SiteStagingArea) -> Self {
        let n = area.tiles.len() as i32;
        Self::ALL.into_iter().find(|s| n <= s.tiles().element_product()).unwrap_or(Self::Large)
    }

    #[must_use]
    pub fn larger(self) -> Option<Self> {
        Self::OFFERED.into_iter().find(|s| *s > self)
    }

    #[must_use]
    pub fn smaller(self) -> Option<Self> {
        Self::OFFERED.into_iter().rev().find(|s| *s < self)
    }
}

/// Units of a bill that trucks have to bring.
#[must_use]
pub fn hauled_units<'a>(bill: impl Iterator<Item = (&'a str, f32)>) -> f32 {
    bill.filter(|(cargo, _)| !is_local_works_cargo(cargo)).map(|(_, n)| n).sum()
}

fn area_at(lo: IVec2, size: IVec2) -> SiteStagingArea {
    let hi = lo + size;
    SiteStagingArea {
        tiles: (lo.y..hi.y).flat_map(|z| (lo.x..hi.x).map(move |x| IVec2::new(x, z))).collect(),
        centre: (lo + hi).as_vec2() * 0.5,
    }
}

fn bounds(area: &SiteStagingArea) -> Option<(IVec2, IVec2)> {
    let lo = area.tiles.iter().copied().reduce(IVec2::min)?;
    let hi = area.tiles.iter().copied().reduce(IVec2::max)?;
    Some((lo, hi + IVec2::ONE))
}

/// A free yard beside the road tile `at`, as near to it as the ground allows: right where the road's
/// verge ends, or slid along or out a little where the road slants or bends.
#[must_use]
pub fn yard_beside_road(at: IVec2, size: YardSize, taken: &dyn Fn(IVec2) -> bool) -> Option<SiteStagingArea> {
    /// Road tile and one row of verge.
    const CLEAR: i32 = 2;
    const SLIDES: [i32; 5] = [0, -1, 1, -2, 2];
    let (long, deep) = (size.tiles().x, size.tiles().y);
    let along = -(long / 2);
    // A yard's storage lies at its high rows: with the road at its low side, trucks do not drive in
    // over the material. The other way round is the last choice.
    let sides = |out: i32, slide: i32| {
        let (near, far, side) = (CLEAR + out, 1 - CLEAR - deep - out, along + slide);
        [
            (IVec2::new(side, near), IVec2::new(long, deep)),
            (IVec2::new(far, side), IVec2::new(deep, long)),
            (IVec2::new(near, side), IVec2::new(deep, long)),
            (IVec2::new(side, far), IVec2::new(long, deep)),
        ]
    };
    (0..=2)
        .flat_map(|out| (0..4).flat_map(move |k| SLIDES.map(|slide| (out, k, slide))))
        .map(|(out, k, slide)| sides(out, slide)[k])
        .map(|(lo, size)| area_at(at + lo, size))
        .find(|a| !a.tiles.iter().any(|t| taken(*t)))
}

/// `area` cut down to `size`, keeping the part nearest `anchor`.
#[must_use]
pub fn trimmed(area: &SiteStagingArea, size: YardSize, anchor: Vec2) -> SiteStagingArea {
    let Some((lo, hi)) = bounds(area) else { return area.clone() };
    let have = hi - lo;
    let want = if have.x >= have.y { size.tiles() } else { size.tiles().yx() }.min(have);
    let near = anchor.floor().as_ivec2() - want / 2;
    area_at(near.clamp(lo, hi - want), want)
}

/// A yard of `size` with its middle at `place`, long side along the line at `anchor`.
#[must_use]
pub fn yard_at(place: IVec2, size: YardSize, anchor: Vec2) -> SiteStagingArea {
    let out = (place.as_vec2() + 0.5 - anchor).abs();
    let size = if out.y >= out.x { size.tiles() } else { size.tiles().yx() };
    area_at(place - size / 2, size)
}

/// Why a yard cannot stand on `area`.
fn yard_problem(area: &SiteStagingArea, anchor: Vec2, taken: &dyn Fn(IVec2) -> bool) -> Option<&'static str> {
    let (lo, hi) = bounds(area)?;
    if anchor.distance(anchor.clamp(lo.as_vec2(), hi.as_vec2())) > YARD_REACH_TILES {
        return Some("Too far from the road");
    }
    area.tiles.iter().any(|t| taken(*t)).then_some("Something is in the way")
}

/// `area` grown or cut to `size` where it stands: every place that still covers its middle or lies
/// inside it is tried, the one nearest its old middle first.
fn resized(area: &SiteStagingArea, size: YardSize, taken: &dyn Fn(IVec2) -> bool) -> Option<SiteStagingArea> {
    let (lo, hi) = bounds(area)?;
    let have = hi - lo;
    let want = if have.x >= have.y { size.tiles() } else { size.tiles().yx() };
    let (from, to) = ((hi - want).min(lo), (hi - want).max(lo));
    (from.y..=to.y)
        .flat_map(|z| (from.x..=to.x).map(move |x| area_at(IVec2::new(x, z), want)))
        .filter(|a| !a.tiles.iter().any(|t| taken(*t)))
        .min_by(|a, b| a.centre.distance_squared(area.centre).total_cmp(&b.centre.distance_squared(area.centre)))
}

/// The yard ordered with a line (tile units).
#[derive(Clone, Debug, PartialEq)]
pub struct WorksYardPlan {
    /// Point on the line the yard belongs to.
    pub anchor: Vec2,
    pub area: SiteStagingArea,
    /// Stretches of the line it serves.
    pub stretches: Vec<(Vec2, Vec2)>,
}

impl WorksYardPlan {
    /// Whether a new line `a`-`b` is one of the stretches this yard was ordered with.
    #[must_use]
    pub fn serves(&self, a: Vec2, b: Vec2) -> bool {
        let on = |p: Vec2, (s, e): &(Vec2, Vec2)| {
            let d = *e - *s;
            let t = ((p - *s).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(*s + d * t) <= 1.5
        };
        self.stretches.iter().any(|s| on(a, s) && on(b, s))
    }
}

/// What the player is pointing out on the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YardPick {
    /// Ground for the yard of the line being drawn.
    ForLine,
    /// New ground for this standing yard.
    Move(Entity),
}

/// The player's choices for works yards (tool state, like the snap settings).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct WorksYardTool {
    /// `None`: as big as the line needs.
    pub size: Option<YardSize>,
    /// Middle tile for the next line's yard; `None`: beside its middle.
    pub place: Option<IVec2>,
    pub picking: Option<YardPick>,
    /// Tile under the pointer while picking.
    pub hover: Option<IVec2>,
}

/// The yard shown before it stands, and what is wrong with it.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct WorksYardGhost {
    pub area: Option<SiteStagingArea>,
    pub problem: Option<&'static str>,
    /// One line for the road sheet.
    pub note: String,
    /// What it was worked out from; worked out again when any of it changes.
    from: Option<GhostInputs>,
}

#[derive(Clone, Debug, PartialEq)]
struct GhostInputs {
    line: Option<CorridorToolKind>,
    checks: Vec<StretchCheck>,
    units: f32,
    tool: WorksYardTool,
    works: u64,
}

/// Points along the line, a tile apart, where its yard may join: clear of its ends, before the
/// first bridge or blocked stretch.
fn joining_points(checks: &[StretchCheck]) -> Vec<Vec2> {
    let near: Vec<&StretchCheck> =
        checks.iter().take_while(|c| c.verdict.buildable() && c.bridge.is_none()).collect();
    let mut points: Vec<Vec2> = Vec::new();
    for c in &near {
        let n = c.a.distance(c.b).round().max(1.0) as usize;
        points.extend((0..=n).map(|k| c.a.lerp(c.b, k as f32 / n as f32).floor() + 0.5));
    }
    points.dedup();
    if points.len() > 4 {
        points = points[2..points.len() - 2].to_vec();
    }
    points
}

/// The yard the drawn line would get.
fn line_yard(
    checks: &[StretchCheck],
    units: f32,
    tool: &WorksYardTool,
    taken: &dyn Fn(IVec2) -> bool,
) -> Result<WorksYardPlan, (Option<SiteStagingArea>, &'static str)> {
    let points = joining_points(checks);
    let size = tool.size.unwrap_or_else(|| YardSize::for_units(units));
    let stretches: Vec<(Vec2, Vec2)> = checks.iter().map(|c| (c.a, c.b)).collect();
    let on_line = |t: IVec2| {
        let p = t.as_vec2() + 0.5;
        stretches.iter().any(|(a, b)| {
            let d = *b - *a;
            let s = ((p - *a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            (p - (*a + d * s)).abs().max_element() < 1.5
        })
    };
    let taken = |t: IVec2| on_line(t) || taken(t);
    if let Some(place) = tool.hover.filter(|_| tool.picking == Some(YardPick::ForLine)).or(tool.place) {
        let at = place.as_vec2() + 0.5;
        let anchor = points.iter().copied().min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
        let anchor = anchor.ok_or((None, "Draw the road first"))?;
        let area = yard_at(place, size, anchor);
        return match yard_problem(&area, anchor, &taken) {
            Some(why) => Err((Some(area), why)),
            None => Ok(WorksYardPlan { anchor, area, stretches }),
        };
    }
    // From the middle outwards.
    let mid = points.len() / 2;
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by_key(|i| i.abs_diff(mid));
    order
        .into_iter()
        .map(|i| points[i])
        .find_map(|anchor| {
            let area = yard_beside_road(anchor.floor().as_ivec2(), size, &taken)?;
            Some(WorksYardPlan { anchor, area, stretches: stretches.clone() })
        })
        .ok_or((None, "No free ground beside the road"))
}

/// Shows the yard of the line being drawn, or the new ground of a yard being moved.
pub fn preview_works_yard_system(
    active: Res<ActiveBuildTool>,
    tool: Res<WorksYardTool>,
    book: Res<CorridorWorksBook>,
    ground: LotGround,
    lots: Res<LotPlanQueue>,
    (yards, rules): (Query<(&CorridorWorksSite, &SiteStagingArea)>, Res<RoadWorksRules>),
    mut placement: ResMut<ActiveRoadPlacement>,
    mut ghost: ResMut<WorksYardGhost>,
) {
    let line = corridor_tool_kind(active.tool).filter(|k| *k != CorridorToolKind::Firebreak);
    let checks = if placement.checks.is_empty() { &placement.live_checks } else { &placement.checks };
    let units = hauled_units(placement.summary.materials.iter().map(|(c, n)| (c.as_str(), *n)));
    let same = ghost.from.as_ref().is_some_and(|f| {
        f.line == line && f.units == units && f.tool == *tool && f.works == book.revision && f.checks == *checks
    });
    if same {
        return;
    }
    let from = GhostInputs { line, checks: checks.clone(), units, tool: tool.clone(), works: book.revision };
    let mut next = WorksYardGhost { from: Some(from), ..default() };
    let mut plan = None;
    let blocked = || {
        let mut taken = ground.taken(&lots.waiting);
        taken.extend(lots.waiting_tiles());
        taken
    };
    let is_taken = |taken: &HashSet<IVec2>, t: IVec2| taken.contains(&t) || ground.unusable(t);
    if let Some(YardPick::Move(yard)) = tool.picking {
        if let (Ok((site, area)), Some(place)) = (yards.get(yard), tool.hover) {
            let mut taken = blocked();
            area.tiles.iter().for_each(|t| _ = taken.remove(t));
            let new = yard_at(place, YardSize::of(area), site.anchor);
            next.problem = yard_problem(&new, site.anchor, &|t| is_taken(&taken, t));
            next.area = Some(new);
        }
    } else if line.is_some() {
        if !checks.is_empty() && units > 0.0 {
            let me = OwnerId::PLAYER;
            let near = checks.iter().find_map(|c| book.yard_in_reach(me, (c.a + c.b) * 0.5, &rules));
            let own = tool.place.is_some() || tool.picking.is_some() || tool.size.is_some();
            let (open, limit) = (book.yards_open(me), book.yard_limit(me, &rules));
            if let Some((_, depot)) = near.filter(|_| !own) {
                next.note = if depot { "unloads at your road depot" } else { "uses your open yard nearby" }.to_owned();
            } else {
                let taken = blocked();
                match line_yard(checks, units, &tool, &|t| is_taken(&taken, t)) {
                    Ok(p) => {
                        let bays = super::site_staging::DepotYard::over(&p.area.tiles).map_or(0, |y| y.capacity());
                        let size = YardSize::of(&p.area).label();
                        next.note = if open < limit {
                            format!("{size}, unloads {bays} trucks at once (yard {} of {limit})", open + 1)
                        } else {
                            format!("{size}, waits until one of your {limit} yards is free")
                        };
                        next.area = Some(p.area.clone());
                        plan = Some(p);
                    }
                    Err((area, why)) => {
                        next.note = why.to_owned();
                        next.area = area;
                        next.problem = Some(why);
                    }
                }
            }
        }
    }
    if placement.yard != plan {
        placement.yard = plan;
    }
    *ghost = next;
}

/// A change to a standing works yard.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct WorksYardCommand {
    pub yard: Entity,
    pub change: YardChange,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum YardChange {
    Size(YardSize),
    /// A new yard with its middle on this tile takes over; this one closes.
    MoveTo(IVec2),
    /// Closes it: its lines wait for the next free yard, and a line that waited can go first.
    Release,
}

/// Resizes standing yards, swaps them for one elsewhere, or closes them. Trucks loaded for a yard
/// that is swapped or closed still unload there, and it goes when the last has been.
pub fn apply_works_yard_commands_system(
    mut asks: MessageReader<WorksYardCommand>,
    mut yards: Query<(&CorridorWorksSite, &mut LogisticsOrderSite, &mut SiteAccessTrack)>,
    mut commands: Commands,
    ground: LotGround,
    lots: Res<LotPlanQueue>,
    mut book: ResMut<CorridorWorksBook>,
) {
    for ask in asks.read() {
        let Ok((site, mut order, mut track)) = yards.get_mut(ask.yard) else { continue };
        if ask.change == YardChange::Release {
            if book.open_at(*site).any(CorridorWorks::has_yard) {
                book.release_yard(*site);
            }
            continue;
        }
        let Some(area) = ground.pad(ask.yard).cloned() else { continue };
        let mut taken = ground.taken(&lots.waiting);
        taken.extend(lots.waiting_tiles());
        area.tiles.iter().for_each(|t| _ = taken.remove(t));
        let is_taken = |t: IVec2| taken.contains(&t) || ground.unusable(t);
        let next = match ask.change {
            YardChange::Size(size) => resized(&area, size, &is_taken),
            YardChange::MoveTo(place) => {
                let new = yard_at(place, YardSize::of(&area), site.anchor);
                if new != area && yard_problem(&new, site.anchor, &is_taken).is_none() {
                    book.swap_yard(*site, &new);
                }
                continue;
            }
            YardChange::Release => continue,
        };
        let Some(next) = next.filter(|n| *n != area) else { continue };
        let at = next.centre * TILE_METRES_GAMEPLAY;
        order.position_m = Some(at.to_array());
        *track = SiteAccessTrack::default();
        commands.entity(ask.yard).try_insert(next);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::construction::corridor_tool::StretchVerdict;

    fn check(a: (f32, f32), b: (f32, f32)) -> StretchCheck {
        StretchCheck { a: a.into(), b: b.into(), length_m: 320.0, verdict: StretchVerdict::Ok, bridge: None }
    }

    pub(crate) fn truck_at(at: crate::economy::logistics::orders::SiteId) -> crate::economy::logistics::orders::snapshot::VehicleRow {
        crate::economy::logistics::orders::snapshot::VehicleRow {
            id: crate::economy::logistics::orders::VehicleId(1),
            owner: OwnerId::PLAYER,
            class_mask: crate::economy::logistics::orders::CargoClassMask::FREIGHT,
            capacity_units: 20,
            phase: "unloading",
            order: None,
            cargo: None,
            load: 0,
            at,
            from: at,
            to: at,
            fraction: Some(0.0),
            unknown_legacy_held: false,
            confirmed_pose_m: None,
            road_held: false,
            rail: false,
        }
    }

    fn box_of(a: &SiteStagingArea) -> (IVec2, IVec2) {
        bounds(a).expect("tiles")
    }

    #[test]
    fn a_yard_is_as_big_as_its_job() {
        assert_eq!(YardSize::for_units(120.0), YardSize::Small);
        assert_eq!(YardSize::for_units(570.0), YardSize::Medium);
        assert_eq!(YardSize::for_units(5000.0), YardSize::Medium, "more is a road depot's job");
        assert_eq!(hauled_units([("Gravel", 90.0), ("Labour", 400.0)].into_iter()), 90.0);
        for s in YardSize::ALL {
            let a = yard_beside_road(IVec2::new(20, 20), s, &|_| false).expect("open ground");
            assert_eq!((a.tiles.len() as i32, YardSize::of(&a)), (s.tiles().element_product(), s));
            assert!(a.tiles.iter().all(|t| (t.y - 20).abs() >= 2), "clear of the road and its verge");
        }
    }

    #[test]
    fn a_yard_beside_a_slanted_road_stays_close_to_it() {
        // Road along the diagonal with its verge.
        let road = |t: IVec2| (t.x - t.y).abs() <= 2;
        for s in YardSize::ALL {
            let a = yard_beside_road(IVec2::new(20, 20), s, &road).expect("ground");
            let gap = a.tiles.iter().map(|t| (t.x - t.y).abs()).min();
            assert!(gap.is_some_and(|g| (3..=4).contains(&g)), "{s:?} {gap:?}");
        }
    }

    #[test]
    fn a_drawn_line_gets_a_yard_at_its_middle_or_where_the_player_says() {
        let line = [check((10.5, 20.5), (30.5, 20.5)), check((30.5, 20.5), (50.5, 20.5))];
        let mut tool = WorksYardTool::default();
        let auto = line_yard(&line, 300.0, &tool, &|_| false).expect("a yard");
        assert!((auto.anchor.x - 30.5).abs() <= 1.0, "{}", auto.anchor);
        assert!(auto.serves(Vec2::new(10.5, 20.5), Vec2::new(30.5, 20.5)) && !auto.serves(Vec2::ZERO, Vec2::ONE));

        tool.place = Some(IVec2::new(42, 25));
        tool.size = Some(YardSize::Large);
        let own = line_yard(&line, 300.0, &tool, &|_| false).expect("a yard");
        assert_eq!((own.anchor.x, own.area.tiles.len()), (42.5, 12));
        assert!(own.area.tiles.contains(&IVec2::new(42, 25)));
        // On the drawn road, and out of reach.
        for place in [IVec2::new(42, 20), IVec2::new(42, 50)] {
            tool.place = Some(place);
            assert!(line_yard(&line, 300.0, &tool, &|_| false).is_err(), "{place}");
        }
    }

    #[test]
    fn a_bridged_line_keeps_its_yard_on_the_near_bank() {
        let mut line = [check((10.5, 20.5), (30.5, 20.5)), check((30.5, 20.5), (50.5, 20.5))];
        line[1].verdict = StretchVerdict::Blocked("water".into());
        let plan = line_yard(&line, 300.0, &WorksYardTool::default(), &|_| false).expect("a yard");
        assert!(plan.anchor.x < 30.5, "{}", plan.anchor);
    }

    #[test]
    fn a_standing_yard_grows_round_what_is_beside_it() {
        let small = area_at(IVec2::new(10, 10), YardSize::Small.tiles());
        let wall = |t: IVec2| t.x >= 12;
        let grown = resized(&small, YardSize::Medium, &wall).expect("room to the west");
        assert_eq!(box_of(&grown), (IVec2::new(9, 10), IVec2::new(12, 12)));
        assert!(resized(&small, YardSize::Large, &|t| !small.tiles.contains(&t)).is_none(), "hemmed in");
        let back = resized(&grown, YardSize::Small, &wall).expect("smaller always fits");
        assert!(back.tiles.iter().all(|t| grown.tiles.contains(t)));
    }

    #[test]
    fn a_fallback_yard_keeps_the_end_nearest_its_road() {
        let big = area_at(IVec2::new(10, 10), IVec2::new(5, 3));
        let cut = trimmed(&big, YardSize::Small, Vec2::new(14.5, 5.5));
        assert_eq!(box_of(&cut), (IVec2::new(13, 10), IVec2::new(15, 12)));
    }

    #[test]
    fn a_standing_yard_is_resized_on_its_ground_and_swapped_for_one_elsewhere() {
        use crate::economy::logistics::orders::SiteRole;
        let mut app = App::new();
        app.add_message::<WorksYardCommand>()
            .init_resource::<LotPlanQueue>()
            .init_resource::<CorridorWorksBook>()
            .add_systems(Update, apply_works_yard_commands_system);
        let anchor = Vec2::new(20.5, 20.5);
        let area = yard_beside_road(IVec2::new(20, 20), YardSize::Small, &|_| false).expect("ground");
        let order = LogisticsOrderSite { name: "Works".into(), owner: OwnerId::PLAYER, role: SiteRole::Construction, position_m: None };
        let site = CorridorWorksSite { owner: OwnerId::PLAYER, anchor };
        let yard = app.world_mut().spawn((site, area, order, SiteAccessTrack::default())).id();
        let ask = |app: &mut App, change| {
            app.world_mut().write_message(WorksYardCommand { yard, change });
            app.update();
            app.world().get::<SiteStagingArea>(yard).expect("still there").clone()
        };
        let medium = ask(&mut app, YardChange::Size(YardSize::Medium));
        assert_eq!(YardSize::of(&medium), YardSize::Medium);
        app.world_mut().resource_mut::<CorridorWorksBook>().works.insert(
            1,
            CorridorWorks {
                segment_id: 1,
                owner: OwnerId::PLAYER,
                what: "Gravel road".into(),
                mid: anchor,
                yard: anchor,
                other_bank: None,
                length_m: 100.0,
                bill: Vec::new(),
                last_source: None,
                site: None,
                closed: false,
                slot: Default::default(),
            },
        );
        let line = |app: &App| app.world().resource::<CorridorWorksBook>().works[&1].clone();
        assert_eq!(ask(&mut app, YardChange::MoveTo(IVec2::new(80, 80))), medium, "out of reach");
        assert_eq!(line(&app).yard, anchor);
        assert_eq!(ask(&mut app, YardChange::MoveTo(IVec2::new(28, 26))), medium, "the old yard never moves");
        assert!(line(&app).yard != anchor && line(&app).has_yard(), "its line has the new one");
        app.world_mut().get_mut::<CorridorWorksSite>(yard).expect("site").anchor = line(&app).yard;
        ask(&mut app, YardChange::Release);
        assert!(line(&app).slot.waits);
    }
}
