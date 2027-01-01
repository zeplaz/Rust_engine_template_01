//! LIGHT-LOAD: what the street lamps take from the grid.
//!
//! The lamps come from the simulation's own lamp books ([`RoadLampPlan`] and the players'
//! [`StreetLampPaintBook`]), never from the renderer. They are counted by length of lit road, so
//! there is one row per stretch and grid point and none per lamp:
//!
//! ```text
//! UtilityGraph + PowerAttachBook + sites      -> LampFeeds         (publish_lamp_feeds)
//! lamp books + CorridorNetwork + LampFeeds    -> StreetLampLoads   (plan_lamp_loads)
//! StreetLampLoads + SimDayClock               -> burning, MW by grid point (switch_lamp_loads)
//! ```
//!
//! Each step runs only when what it reads has changed. [`super::flow`] takes `burning` as load and
//! decides what the lamps get: in a shortage they dim and go off before any building is cut
//! ([`super::protection::RelayState`]), except on roads the player protects.
//! Numbers: `assets/configs/lighting/lamp_power.ron`.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::Deserialize;

use crate::construction::corridor_network::{CorridorKind, CorridorNetwork};
use crate::economy::logistics::road_condition::parse_tile;
use crate::infrastructure::road_lamps::{
    close_street_gaps, hour_in_window, lamp_style_id, road_lamp_rules, tier_takes_lamps, KeyPlace, RoadLampCoverage,
    RoadLampPlan, StreetLampPaintBook, SAME_SPOT_TILES,
};
use crate::infrastructure::utility::utility_node_cell;
use crate::infrastructure::{PowerAttachBook, RoadTier, UtilityGraph};
use crate::strategic::SiteFootprint;
use crate::systems::sim_control::SimDayClock;
use crate::systems::transport::TransportEdgeDirectory;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Farthest a single lamp may lie from the sample of its road that stands for it (tiles).
const ON_ROAD_TILES: f32 = 1.5;
const MW_PER_W: f32 = 1e-6;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampPowerStyle {
    pub id: String,
    pub watts: f32,
    pub gap_m: f32,
    pub on_from_night: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampPowerRules {
    pub reach_m: f32,
    pub styles: Vec<LampPowerStyle>,
}

static RULES: LazyLock<LampPowerRules> = LazyLock::new(|| {
    ron::from_str(include_str!("../../../../assets/configs/lighting/lamp_power.ron")).expect("valid lamp power table")
});

#[must_use]
pub fn lamp_power_rules() -> &'static LampPowerRules {
    &RULES
}

impl LampPowerRules {
    /// Row of a style; without one, the plain style of the road.
    #[must_use]
    pub fn style(&self, id: &str, tier: RoadTier) -> &LampPowerStyle {
        let plain = match tier {
            RoadTier::Motorway => "motorway",
            RoadTier::Concrete => "concrete",
            RoadTier::Paved => "paved",
            RoadTier::Gravel | RoadTier::Dirt | RoadTier::Track => "gravel",
        };
        let row = |id: &str| self.styles.iter().find(|s| s.id == id);
        row(id).or_else(|| row(plain)).unwrap_or(&self.styles[0])
    }
}

/// How dark it is at a time of day (0 midnight, 0.5 noon): 1 at midnight, 0 at noon.
#[must_use]
pub fn night_at(time_of_day: f64) -> f32 {
    (0.5 + 0.5 * (time_of_day * std::f64::consts::TAU).cos()) as f32
}

/// Points on the map, found by place.
#[derive(Clone, Debug, PartialEq)]
struct Nearby<T> {
    /// Farthest a point is found (tiles).
    reach: f32,
    cells: HashMap<IVec2, Vec<(Vec2, T)>>,
}

impl<T: Copy + Ord> Nearby<T> {
    fn new(reach: f32) -> Self {
        Self { reach, cells: HashMap::new() }
    }

    fn cell(&self, p: Vec2) -> IVec2 {
        (p / self.reach).floor().as_ivec2()
    }

    fn push(&mut self, p: Vec2, what: T) {
        self.cells.entry(self.cell(p)).or_default().push((p, what));
    }

    /// The nearest point within reach, and how far it is. Of two at one distance, the smaller.
    fn nearest(&self, p: Vec2) -> Option<(f32, T)> {
        let middle = self.cell(p);
        (-1..=1)
            .flat_map(|y| (-1..=1).map(move |x| middle + IVec2::new(x, y)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .map(|(at, what)| (at.distance(p), *what))
            .filter(|(d, _)| *d <= self.reach)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    fn within(&self, p: Vec2, tiles: f32) -> bool {
        self.nearest(p).is_some_and(|(d, _)| d < tiles - 1e-4)
    }
}

/// Grid points that lamps can take power from (sole writer: [`publish_lamp_feeds`]).
#[derive(Resource, Debug)]
pub struct LampFeeds {
    points: Nearby<u64>,
    revision: u64,
}

impl Default for LampFeeds {
    fn default() -> Self {
        Self { points: Nearby::new(RULES.reach_m / TILE_METRES_GAMEPLAY), revision: 0 }
    }
}

/// Every grid node, and every building that hangs on one: a street along a connected building is
/// on the grid too.
pub(super) fn publish_lamp_feeds(
    utility: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    sites: Query<(Entity, &SiteFootprint)>,
    moved: Query<(), Changed<SiteFootprint>>,
    mut feeds: ResMut<LampFeeds>,
    mut attached: Local<usize>,
) {
    let (Some(utility), Some(attach)) = (utility, attach) else {
        return;
    };
    if !utility.is_changed() && moved.is_empty() && *attached == attach.attach.len() {
        return;
    }
    *attached = attach.attach.len();
    let mut points = LampFeeds::default().points;
    for node in &utility.nodes {
        if let Some(cell) = utility_node_cell(&node.key) {
            points.push((cell.as_vec2() + 0.5) / TILE_METRES_GAMEPLAY, node.id);
        }
    }
    for (entity, ground) in &sites {
        let node = attach.attach.get(&entity).and_then(|nodes| nodes.first());
        if let (Some(&node), false) = (node, ground.tiles.is_empty()) {
            let sum: Vec2 = ground.tiles.iter().map(|t| t.as_vec2() + 0.5).sum();
            points.push(sum / ground.tiles.len() as f32, node);
        }
    }
    for cell in points.cells.values_mut() {
        cell.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.x.total_cmp(&b.0.x)).then(a.0.y.total_cmp(&b.0.y)));
    }
    if feeds.points != points {
        feeds.points = points;
        feeds.revision += 1;
    }
}

/// The lamps of one stretch of road that hang on one grid point and come on together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampDraw {
    /// Transport edge of the stretch; 0 when it has none yet.
    pub stretch: u64,
    pub node: u64,
    pub watts: f32,
    /// Stays lit in a shortage.
    pub protected: bool,
    pub on_from_night: f32,
    pub hours: Option<(u8, u8)>,
}

impl LampDraw {
    fn burns(&self, night: f32, hour: u8) -> bool {
        night + 1e-4 >= self.on_from_night && self.hours.is_none_or(|w| hour_in_window(hour, w))
    }
}

/// Lamp load on a grid point or an island (MW).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LampMw {
    /// Dims and goes off when supply is short.
    pub plain: f32,
    pub protected: f32,
}

impl LampMw {
    /// With the plain lamps dimmed to `on` (0..1).
    #[must_use]
    pub fn drawn(self, on: f32) -> f32 {
        self.plain * on + self.protected
    }

    pub(super) fn add(&mut self, other: Self) {
        self.plain += other.plain;
        self.protected += other.protected;
    }
}

/// Load of the street lamps (writers: [`plan_lamp_loads`] the rows, [`switch_lamp_loads`] which burn).
#[derive(Resource, Debug, Default)]
pub struct StreetLampLoads {
    pub draws: Vec<LampDraw>,
    /// Lamps that burn now, by grid node.
    pub burning: BTreeMap<u64, LampMw>,
    revision: u64,
}

impl StreetLampLoads {
    /// Full load of a stretch (kW), whether or not its lamps burn now.
    #[must_use]
    pub fn stretch_kw(&self, stretch: u64) -> f32 {
        self.draws.iter().filter(|d| d.stretch == stretch).map(|d| d.watts).sum::<f32>() / 1000.0
    }
}

/// A stretch that can have lamps, in tiles.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    edge: u64,
    tier: RoadTier,
    lanes: u8,
    a: Vec2,
    b: Vec2,
}

impl Stretch {
    /// Places along it, one in the middle of each piece of at most a tile.
    fn samples(&self) -> Vec<Vec2> {
        let n = (self.a.distance(self.b).ceil() as usize).max(1);
        (0..n).map(|i| self.a.lerp(self.b, (i as f32 + 0.5) / n as f32)).collect()
    }
}

/// Rows of [`StreetLampLoads`] while they are put together: by stretch, node and dusk.
#[derive(Default)]
struct Draws(BTreeMap<(u64, u64, u32), LampDraw>);

impl Draws {
    fn add(&mut self, road: &Stretch, paint: &StreetLampPaintBook, node: u64, style: &LampPowerStyle, lamps: f32) {
        let row = paint.by_edge.get(&road.edge);
        let on_from_night = row.and_then(|p| p.on_from_night).unwrap_or(style.on_from_night);
        let draw = self.0.entry((road.edge, node, on_from_night.to_bits())).or_insert(LampDraw {
            stretch: road.edge,
            node,
            watts: 0.0,
            protected: row.is_some_and(|p| p.protected),
            on_from_night,
            hours: row.and_then(|p| p.hours),
        });
        draw.watts += style.watts * lamps;
    }
}

/// Counts the lamps as the view lays them: single ones first, then rows that give way to them.
fn lamp_draws(roads: &[Stretch], plan: &RoadLampPlan, paint: &StreetLampPaintBook, feeds: &LampFeeds) -> Vec<LampDraw> {
    let rules = road_lamp_rules();
    let chosen = |road: &Stretch| paint.by_edge.get(&road.edge);
    let gone = |road: &Stretch| chosen(road).is_some_and(|p| p.removed);
    let style_of = |road: &Stretch, key: Option<KeyPlace>| {
        RULES.style(lamp_style_id(chosen(road).and_then(|p| p.style.as_deref()), road.tier, key), road.tier)
    };
    let gap_of = |road: &Stretch| {
        let set = chosen(road).and_then(|p| p.spacing_m);
        set.unwrap_or(style_of(road, None).gap_m).max(1.0) / TILE_METRES_GAMEPLAY
    };
    let mut on_road = Nearby::new(ON_ROAD_TILES);
    let samples: Vec<Vec<Vec2>> = roads.iter().map(Stretch::samples).collect();
    for (i, points) in samples.iter().enumerate() {
        // Where roads meet, the better one has the lamp.
        points.iter().for_each(|p| on_road.push(*p, (std::cmp::Reverse(roads[i].tier as u8), i)));
    }
    // Half the widest gap is as far as a single lamp can matter.
    let widest = roads.iter().map(gap_of).fold(rules.bridge_spacing_m / TILE_METRES_GAMEPLAY, f32::max);
    let (mut cleared, mut singles) = (Nearby::new(widest), Nearby::new(widest));
    paint.cleared.iter().for_each(|p| cleared.push(*p, ()));
    let mut draws = Draws::default();
    let mut single = |at: Vec2, key: Option<KeyPlace>, road: &Stretch| {
        if let Some((_, node)) = feeds.points.nearest(at).filter(|_| !gone(road)) {
            draws.add(road, paint, node, style_of(road, key), 1.0);
        }
    };
    for lamp in &paint.hand {
        if let Some((_, (_, road))) = on_road.nearest(lamp.place()) {
            single(lamp.place(), None, &roads[road]);
        }
    }
    for key in &plan.keys {
        let Some((_, (_, road))) = on_road.nearest(key.at) else {
            continue;
        };
        let road = &roads[road];
        let wanted = match (key.place, chosen(road).and_then(|p| p.coverage)) {
            (KeyPlace::Drive, None) => !plan.in_town(key.at),
            (KeyPlace::Drive, Some(RoadLampCoverage::Full)) => false,
            // Two lanes are as wide as `wide_road_m`.
            _ => !key.wide_only || road.lanes > 2,
        };
        let gap = if key.place == KeyPlace::Bridge { rules.bridge_spacing_m / TILE_METRES_GAMEPLAY } else { gap_of(road) };
        let by_hand = paint.hand.iter().any(|l| l.place().distance(key.at) < SAME_SPOT_TILES);
        if wanted && !by_hand && !cleared.within(key.at, gap * 0.5) {
            single(key.at, Some(key.place), road);
            singles.push(key.at, ());
        }
    }
    for lamp in &paint.hand {
        singles.push(lamp.place(), ());
    }
    for (road, points) in roads.iter().zip(&samples).filter(|(road, _)| !gone(road)) {
        let coverage = chosen(road).and_then(|p| p.coverage);
        let mut lit: Vec<bool> = match coverage {
            Some(c) => vec![c == RoadLampCoverage::Full; points.len()],
            None => points.iter().map(|p| plan.in_town(*p)).collect(),
        };
        let piece = road.a.distance(road.b) / points.len() as f32;
        if coverage.is_none() && piece > 0.0 {
            close_street_gaps(&mut lit, (rules.street_gap_m / TILE_METRES_GAMEPLAY / piece) as usize);
        }
        let gap = gap_of(road);
        let free = |p: &Vec2| !singles.within(*p, gap * 0.5) && !cleared.within(*p, gap * 0.5);
        let burning: Vec<Vec2> = points.iter().zip(&lit).filter(|(p, lit)| **lit && free(*p)).map(|(p, _)| *p).collect();
        let lamps = burning.len() as f32 * piece / gap;
        let taken = chosen(road).map_or(0, |p| p.punched.len()) as f32;
        if lamps <= taken {
            continue;
        }
        let each = (lamps - taken) / burning.len() as f32;
        let style = style_of(road, None);
        for p in burning {
            if let Some((_, node)) = feeds.points.nearest(p) {
                draws.add(road, paint, node, style, each);
            }
        }
    }
    draws.0.into_values().collect()
}

/// Number each stretch by the transport edge that lies on it, as the players' choices are.
fn stretches(network: &CorridorNetwork, directory: &TransportEdgeDirectory) -> Vec<Stretch> {
    let pair = |a: IVec2, b: IVec2| (a.to_array().min(b.to_array()), a.to_array().max(b.to_array()));
    let mut edges: HashMap<_, u64> = HashMap::new();
    for (id, meta) in &directory.by_edge {
        if let (Some(a), Some(b)) = (parse_tile(&meta.head_key), parse_tile(&meta.tail_key)) {
            let edge = edges.entry(pair(a, b)).or_insert(id.0);
            *edge = id.0.min(*edge);
        }
    }
    network
        .road_spans()
        .filter(|(segment, ..)| !network.awaits_works(segment.id))
        .filter_map(|(segment, a, b)| {
            let CorridorKind::Road { tier, lanes } = segment.kind else { return None };
            let (a, b) = (IVec2::new(a.x as i32, a.z as i32), IVec2::new(b.x as i32, b.z as i32));
            let edge = edges.get(&pair(a, b)).copied().unwrap_or(0);
            tier_takes_lamps(tier).then(|| Stretch { edge, tier, lanes, a: a.as_vec2() + 0.5, b: b.as_vec2() + 0.5 })
        })
        .collect()
}

/// Revisions of everything the rows come from.
type LampLoadKey = [u64; 5];

pub(super) fn plan_lamp_loads(
    plan: Option<Res<RoadLampPlan>>,
    paint: Option<Res<StreetLampPaintBook>>,
    network: Option<Res<CorridorNetwork>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    feeds: Res<LampFeeds>,
    mut loads: ResMut<StreetLampLoads>,
    mut last: Local<Option<LampLoadKey>>,
) {
    let (Some(plan), Some(paint), Some(network), Some(directory)) = (plan, paint, network, directory) else {
        return;
    };
    let key = [plan.revision, paint.revision, network.revision, feeds.revision, directory.by_edge.len() as u64];
    if *last == Some(key) && !directory.is_changed() {
        return;
    }
    *last = Some(key);
    let draws = lamp_draws(&stretches(&network, &directory), &plan, &paint, &feeds);
    if loads.draws != draws {
        loads.draws = draws;
        loads.revision += 1;
    }
}

fn burning(draws: &[LampDraw], night: f32, hour: u8) -> BTreeMap<u64, LampMw> {
    let mut out: BTreeMap<u64, LampMw> = BTreeMap::new();
    for d in draws.iter().filter(|d| d.burns(night, hour)) {
        let mw = d.watts * MW_PER_W;
        out.entry(d.node).or_default().add(if d.protected {
            LampMw { protected: mw, plain: 0.0 }
        } else {
            LampMw { plain: mw, protected: 0.0 }
        });
    }
    out
}

/// Switches the lamps on at dusk and off at dawn, on the game's clock.
pub(super) fn switch_lamp_loads(
    clock: Option<Res<SimDayClock>>,
    mut loads: ResMut<StreetLampLoads>,
    mut last: Local<Option<(u32, u8, u64)>>,
) {
    let Some(clock) = clock else { return };
    let time = clock.time_of_day();
    // Steps of a hundredth, so the rows are not read again in every picture.
    let (step, hour) = ((night_at(time) * 100.0).round() as u32, ((time * 24.0).floor() as u8) % 24);
    let key = (step, hour, loads.revision);
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    let now = burning(&loads.draws, step as f32 / 100.0, hour);
    if loads.burning != now {
        loads.burning = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::road_lamps::{HandLamp, KeyLamp, StreetLampRunPaint};

    /// A paved road of 30 tiles (480 m) with a grid point every 5 tiles.
    fn road() -> Vec<Stretch> {
        vec![Stretch { edge: 7, tier: RoadTier::Paved, lanes: 2, a: Vec2::new(0.0, 0.5), b: Vec2::new(30.0, 0.5) }]
    }

    fn feeds(until: i32) -> LampFeeds {
        let mut out = LampFeeds::default();
        for i in 0..=until {
            out.points.push(Vec2::new(5.0 * i as f32, 1.5), 100 + i as u64);
        }
        out
    }

    fn town(tiles: i32) -> RoadLampPlan {
        RoadLampPlan { town: (0..tiles).map(|x| IVec2::new(x, 0)).collect(), ..default() }
    }

    fn painted(row: StreetLampRunPaint) -> StreetLampPaintBook {
        let mut paint = StreetLampPaintBook::default();
        paint.by_edge.insert(7, row);
        paint
    }

    fn watts(draws: &[LampDraw]) -> f32 {
        draws.iter().map(|d| d.watts).sum()
    }

    #[test]
    fn a_street_is_a_few_loads_of_100_w_a_lamp() {
        let plain = StreetLampPaintBook::default();
        let draws = lamp_draws(&road(), &town(30), &plain, &feeds(6));
        // 480 m at 30 m: 16 lamps, whatever grid point each hangs on.
        assert!((watts(&draws) - 1600.0).abs() < 1.0, "{draws:?}");
        assert!(draws.len() <= 7, "one row per grid point: {}", draws.len());
        assert!(lamp_draws(&road(), &town(0), &plain, &feeds(6)).is_empty(), "a country road stays dark");
        // Grid points only at its start: the far end is out of reach and takes nothing.
        let part = watts(&lamp_draws(&road(), &town(30), &plain, &feeds(0)));
        assert!((200.0..400.0).contains(&part), "{part}");
    }

    #[test]
    fn what_the_player_chose_counts() {
        let of = |paint: &StreetLampPaintBook| watts(&lamp_draws(&road(), &town(0), paint, &feeds(6)));
        let full = || StreetLampRunPaint { coverage: Some(RoadLampCoverage::Full), ..default() };
        assert!((of(&painted(full())) - 1600.0).abs() < 1.0);
        assert!((of(&painted(StreetLampRunPaint { spacing_m: Some(60.0), ..full() })) - 800.0).abs() < 1.0);
        assert!((of(&painted(StreetLampRunPaint { punched: vec![1, 4], ..full() })) - 1400.0).abs() < 1.0);
        assert_eq!(of(&painted(StreetLampRunPaint { removed: true, ..full() })), 0.0);
        let mut by_hand = StreetLampPaintBook::default();
        by_hand.hand.push(HandLamp { at: [9.5, 0.5], right: true });
        assert_eq!(of(&by_hand), 100.0);
    }

    #[test]
    fn a_junction_lamp_takes_more_than_a_street_lamp() {
        let key = KeyLamp { at: Vec2::new(9.5, 0.5), place: KeyPlace::Junction, out: Vec2::ONE, wide_only: false };
        let plan = RoadLampPlan { keys: vec![key, KeyLamp { wide_only: true, ..key }], ..default() };
        assert_eq!(watts(&lamp_draws(&road(), &plan, &StreetLampPaintBook::default(), &feeds(6))), 250.0);
    }

    #[test]
    fn lamps_take_power_only_while_they_burn() {
        let hours = Some((18, 23));
        let paint = painted(StreetLampRunPaint { hours, protected: true, ..default() });
        let draws = lamp_draws(&road(), &town(30), &paint, &feeds(6));
        let mw = |time: f64| {
            let hour = (time * 24.0) as u8;
            burning(&draws, night_at(time), hour).values().fold(0.0, |sum, l| {
                assert_eq!(l.plain, 0.0, "the road is protected");
                sum + l.protected
            })
        };
        assert_eq!((mw(0.5), mw(0.1)), (0.0, 0.0), "noon, and after its hours");
        assert!((mw(0.9) - 0.0016).abs() < 1e-5, "{}", mw(0.9));
    }

    /// The power side keeps its own short table; it must say what the lamps are drawn with.
    #[test]
    fn the_power_table_and_the_drawn_styles_agree() {
        use crate::gui::tactical::sim_map_rtt::daylight_at;
        use crate::render::pixel_world::street_lamps::{load_style_pack, STYLE_PACK_PATH};
        let drawn = load_style_pack(std::path::Path::new(STYLE_PACK_PATH));
        for style in drawn.ordered() {
            let row = RULES.styles.iter().find(|r| r.id == style.id).unwrap_or_else(|| panic!("no row for {}", style.id));
            assert!((row.gap_m - style.spacing_m).abs() < 1e-3, "{}", style.id);
            assert!((row.on_from_night - style.on_from_night).abs() < 1e-3, "{}", style.id);
            assert!(row.watts > 0.0);
        }
        for time in [0.0, 0.2, 0.25, 0.5, 0.8] {
            assert!((night_at(time) + daylight_at(time) - 1.0).abs() < 1e-5);
        }
    }
}
