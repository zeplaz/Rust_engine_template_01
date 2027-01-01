//! Which roads get lamps, and what the players changed by hand.
//!
//! [`RoadLampPlan`] is the rule's answer: the tiles where streets are lit in full, and the single
//! lamps at junctions, drives, crossings and bridges. It is worked out again only when a road, a
//! building, a bridge or a crossing changes. [`StreetLampPaintBook`] holds the players' choices and
//! always wins. Lamps read power and never write it. The renderer draws from both books
//! (`render::pixel_world::power_lights`). Numbers: `assets/configs/lighting/road_lamps.ron`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::bridges::BridgeBook;
use crate::construction::corridor_network::CorridorNetwork;
use crate::construction::{ConstructionAction, ConstructionActionKind, ConstructionHistory};
use crate::construction::driveway::{archetype_takes_driveway, DRIVEWAY_TOUCH_TILES};
use crate::economy::logistics::level_crossings::LevelCrossingBook;
use crate::economy::logistics::road_condition::{lies_along, parse_tile};
use crate::infrastructure::{RoadTier, UtilityConnection, UtilityNetworkKind};
use crate::strategic::{BuildSiteTile, ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Two lamps closer than this (tiles) are the same lamp.
pub const SAME_SPOT_TILES: f32 = 0.25;
/// A spot this near a road's middle (tiles) is on that road.
const ON_ROAD_TILES: f32 = 0.75;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadLampRules {
    pub town_buildings: usize,
    pub town_group_m: f32,
    pub street_reach_m: f32,
    pub street_gap_m: f32,
    pub key_gap_m: f32,
    pub crossing_off_m: f32,
    pub bridge_spacing_m: f32,
    pub bridge_long_m: f32,
    pub wide_road_m: f32,
    pub junction_kind: String,
    pub bridge_kind: String,
    pub gaps_m: Vec<u16>,
}

static RULES: LazyLock<RoadLampRules> = LazyLock::new(|| {
    ron::from_str(include_str!("../../assets/configs/lighting/road_lamps.ron")).expect("valid road lamp rules")
});

#[must_use]
pub fn road_lamp_rules() -> &'static RoadLampRules {
    &RULES
}

impl RoadLampRules {
    /// The gap the road card offers after `now`; `None` is the style's own.
    #[must_use]
    pub fn next_gap(&self, now: Option<u16>) -> Option<u16> {
        self.gaps_m.iter().copied().find(|g| now.is_none_or(|n| *g > n))
    }
}

/// What a player chose for a stretch of road in place of the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoadLampCoverage {
    /// Only at junctions, drives, crossings and bridges, also in town.
    KeyPoints,
    /// Along the whole stretch, also in the country.
    Full,
}

/// A lamp a player put up, on the middle of its road (tile XY).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandLamp {
    pub at: [f32; 2],
    /// Right of the road as it was laid; otherwise left, where the rule puts them.
    pub right: bool,
}

impl HandLamp {
    #[must_use]
    pub fn place(&self) -> Vec2 {
        Vec2::from_array(self.at)
    }
}

/// Node tiles at the two ends of a stretch.
pub type RoadEnds = (IVec2, IVec2);

/// A player's choices for one stretch. Missing fields keep the rule and the tier default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreetLampRunPaint {
    pub style: Option<String>,
    pub removed: bool,
    pub punched: Vec<u16>,
    pub spacing_m: Option<f32>,
    pub on_from_night: Option<f32>,
    /// Inclusive start hour and exclusive end hour on the 24 h clock.
    pub hours: Option<(u8, u8)>,
    pub coverage: Option<RoadLampCoverage>,
    /// Where the stretch lies: edge numbers are given out anew when roads change.
    pub ends: Option<RoadEnds>,
    /// Its lamps stay lit in a shortage, at the cost of homes and works.
    pub protected: bool,
}

/// What players changed (sole writer in play: [`drain_street_lamp_strokes`]; a load fills it).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampPaintBook {
    pub by_edge: HashMap<u64, StreetLampRunPaint>,
    /// Choices for stretches that are not there now: from a save, or of a road taken up.
    pub waiting: Vec<StreetLampRunPaint>,
    pub hand: Vec<HandLamp>,
    /// Where a player took a lamp of the rule away (tile XY): the gap stays.
    pub cleared: Vec<Vec2>,
    pub revision: u64,
}

/// Everything players chose, as one undo puts it back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampChoices {
    pub by_edge: HashMap<u64, StreetLampRunPaint>,
    pub waiting: Vec<StreetLampRunPaint>,
    pub hand: Vec<HandLamp>,
    pub cleared: Vec<Vec2>,
}

/// One edit: the choices before and after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampChange {
    pub before: LampChoices,
    pub after: LampChoices,
}

fn ends_at(directory: &TransportEdgeDirectory, edge: u64) -> Option<RoadEnds> {
    let meta = directory.by_edge.get(&TransportEdgeId(edge))?;
    Some((parse_tile(&meta.head_key)?, parse_tile(&meta.tail_key)?))
}

impl StreetLampPaintBook {
    #[must_use]
    pub fn choices(&self) -> LampChoices {
        LampChoices {
            by_edge: self.by_edge.clone(),
            waiting: self.waiting.clone(),
            hand: self.hand.clone(),
            cleared: self.cleared.clone(),
        }
    }

    /// The book as it would be after `strokes`.
    #[must_use]
    pub fn with(&self, strokes: &[StreetLampStroke], directory: Option<&TransportEdgeDirectory>) -> Self {
        let mut out = self.clone();
        for stroke in strokes {
            out.apply_stroke(stroke.clone(), directory);
        }
        out
    }

    /// Moves each choice to the edge now lying where it was made. A split road keeps it on both
    /// pieces. `true` when something moved.
    pub fn follow_roads(&mut self, directory: &TransportEdgeDirectory) -> bool {
        if directory.by_edge.is_empty() {
            return false;
        }
        for (edge, row) in &mut self.by_edge {
            if row.ends.is_none() {
                row.ends = ends_at(directory, *edge);
            }
        }
        let in_place = self.by_edge.iter().all(|(edge, row)| row.ends.is_none() || row.ends == ends_at(directory, *edge));
        if in_place && self.waiting.is_empty() {
            return false;
        }
        let before = self.by_edge.clone();
        let mut rows = std::mem::take(&mut self.waiting);
        let mut next: HashMap<u64, StreetLampRunPaint> = HashMap::new();
        for (edge, row) in self.by_edge.drain() {
            if row.ends.is_some() {
                rows.push(row);
            } else {
                next.insert(edge, row);
            }
        }
        rows.sort_by_key(|r| r.ends.map(|(a, b)| (a.to_array(), b.to_array())));
        let mut placed = vec![false; rows.len()];
        for id in directory.by_edge.keys() {
            let Some(at) = ends_at(directory, id.0) else {
                continue;
            };
            let same = rows.iter().position(|r| r.ends == Some(at) || r.ends == Some((at.1, at.0)));
            let Some(i) = same.or_else(|| rows.iter().position(|r| r.ends.is_some_and(|was| lies_along(at, was)))) else {
                continue;
            };
            // Pieces joined into one road are all done with.
            for (done, row) in placed.iter_mut().zip(&rows) {
                *done |= row.ends.is_some_and(|was| lies_along(at, was));
            }
            let mut row = rows[i].clone();
            row.ends = Some(at);
            if same.is_none() {
                // Lamp numbers of the old stretch mean nothing on a piece of it.
                row.punched.clear();
            }
            next.insert(id.0, row);
        }
        self.waiting = rows.into_iter().zip(placed).filter(|(_, placed)| !placed).map(|(row, _)| row).collect();
        self.by_edge = next;
        self.by_edge != before
    }

    /// Takes the player's own lamp at `at` down, or keeps the rule from putting one there.
    fn take_away(&mut self, at: Vec2) {
        let off = |l: &HandLamp| l.place().distance(at);
        let own = (0..self.hand.len())
            .filter(|i| off(&self.hand[*i]) <= SAME_SPOT_TILES)
            .min_by(|a, b| off(&self.hand[*a]).total_cmp(&off(&self.hand[*b])));
        if let Some(i) = own {
            self.hand.remove(i);
        } else if !self.cleared.iter().any(|c| c.distance(at) <= SAME_SPOT_TILES) {
            self.cleared.push(at);
        }
    }

    fn apply_stroke(&mut self, stroke: StreetLampStroke, directory: Option<&TransportEdgeDirectory>) {
        match stroke {
            StreetLampStroke::SetStyle { edge, style } => self.by_edge.entry(edge).or_default().style = Some(style),
            StreetLampStroke::SetCoverage { edge, coverage } => self.by_edge.entry(edge).or_default().coverage = coverage,
            StreetLampStroke::SetSpacing { edge, spacing_m } => self.by_edge.entry(edge).or_default().spacing_m = spacing_m,
            StreetLampStroke::SetHours { edge, hours } => self.by_edge.entry(edge).or_default().hours = hours,
            StreetLampStroke::SetProtected { edge, protected } => self.by_edge.entry(edge).or_default().protected = protected,
            StreetLampStroke::RemoveRun { edge } => self.by_edge.entry(edge).or_default().removed = true,
            StreetLampStroke::RestoreRun { edge } => {
                let row = self.by_edge.entry(edge).or_default();
                row.removed = false;
                row.punched.clear();
                if let Some((a, b)) = directory.and_then(|d| ends_at(d, edge)) {
                    let (a, b) = (a.as_vec2() + 0.5, b.as_vec2() + 0.5);
                    self.cleared.retain(|c| nearest_on(a, b, *c).distance(*c) > ON_ROAD_TILES);
                }
            }
            StreetLampStroke::Punch { edge, index } => {
                let row = self.by_edge.entry(edge).or_default();
                if !row.punched.contains(&index) {
                    row.punched.push(index);
                    row.punched.sort_unstable();
                }
            }
            StreetLampStroke::AddLamp(lamp) => self.hand.push(lamp),
            StreetLampStroke::RemoveLamp { at } => self.take_away(at),
            StreetLampStroke::MoveLamp { from, to } => {
                self.take_away(from);
                self.hand.push(to);
            }
            StreetLampStroke::PutBack(was) => {
                let LampChoices { by_edge, waiting, hand, cleared } = *was;
                (self.by_edge, self.waiting, self.hand, self.cleared) = (by_edge, waiting, hand, cleared);
            }
            StreetLampStroke::Relight { .. } | StreetLampStroke::RelightAll => {}
        }
    }
}

/// Relight requests drained with the paint strokes (sole writer: [`drain_street_lamp_strokes`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetLampResidualOps {
    pub relight: Vec<u64>,
    pub relight_all: bool,
}

/// One change a player asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum StreetLampStroke {
    SetStyle { edge: u64, style: String },
    /// `None` gives the stretch back to the rule.
    SetCoverage { edge: u64, coverage: Option<RoadLampCoverage> },
    /// `None` gives the stretch back the gap of its style.
    SetSpacing { edge: u64, spacing_m: Option<f32> },
    RemoveRun { edge: u64 },
    RestoreRun { edge: u64 },
    Punch { edge: u64, index: u16 },
    SetHours { edge: u64, hours: Option<(u8, u8)> },
    /// Keep its lamps lit in a shortage.
    SetProtected { edge: u64, protected: bool },
    AddLamp(HandLamp),
    /// One lamp, by its place on the middle of the road.
    RemoveLamp { at: Vec2 },
    MoveLamp { from: Vec2, to: HandLamp },
    /// Undo and redo: every choice as it was.
    PutBack(Box<LampChoices>),
    Relight { edge: u64 },
    RelightAll,
}

/// Pending strokes, drained by the paint owner.
#[derive(Resource, Debug, Default)]
pub struct StreetLampStrokeQueue {
    pub strokes: Vec<StreetLampStroke>,
}

impl StreetLampStrokeQueue {
    pub fn push(&mut self, stroke: StreetLampStroke) {
        self.strokes.push(stroke);
    }
}

/// Applies the strokes, and keeps every choice on its road when roads change. What a player asks
/// for in one go is one step for undo.
pub(crate) fn drain_street_lamp_strokes(
    directory: Option<Res<TransportEdgeDirectory>>,
    mut queue: ResMut<StreetLampStrokeQueue>,
    mut paint: ResMut<StreetLampPaintBook>,
    mut ops: ResMut<StreetLampResidualOps>,
    history: Option<ResMut<ConstructionHistory>>,
) {
    if !ops.relight.is_empty() || ops.relight_all {
        *ops = StreetLampResidualOps::default();
    }
    let roads = directory.as_deref();
    let roads_moved = paint.is_changed() || directory.as_ref().is_some_and(|d| d.is_changed());
    let mut changed = roads_moved && roads.is_some_and(|d| paint.bypass_change_detection().follow_roads(d));
    if !queue.strokes.is_empty() {
        let undoing = queue.strokes.iter().any(|s| matches!(s, StreetLampStroke::PutBack(_)));
        let before = paint.choices();
        for stroke in std::mem::take(&mut queue.strokes) {
            match stroke {
                StreetLampStroke::Relight { edge } => ops.relight.push(edge),
                StreetLampStroke::RelightAll => ops.relight_all = true,
                other => {
                    paint.apply_stroke(other, roads);
                    changed = true;
                }
            }
        }
        // Notes where new choices lie.
        if let Some(d) = roads {
            paint.bypass_change_detection().follow_roads(d);
        }
        let after = paint.choices();
        if let Some(mut history) = history.filter(|_| !undoing && before != after) {
            history.push(ConstructionAction::Lamps(Box::new(LampChange { before, after })), ConstructionActionKind::Lamps);
        }
    }
    if changed {
        paint.revision = paint.revision.wrapping_add(1);
    }
}

/// Style of a lamp: what the player chose for the road, else the kind for its place, else (an empty
/// name) the road's own.
#[must_use]
pub fn lamp_style_id(painted: Option<&str>, tier: RoadTier, key: Option<KeyPlace>) -> &str {
    let rules = road_lamp_rules();
    painted.unwrap_or(match key {
        // The tall junction mast would dwarf a gravel road.
        Some(KeyPlace::Junction) if tier != RoadTier::Gravel => &rules.junction_kind,
        Some(KeyPlace::Bridge) => &rules.bridge_kind,
        _ => "",
    })
}

/// True when `hour` sits in `[start, end)` on a 24 h clock, wrapping midnight.
#[must_use]
pub fn hour_in_window(hour: u8, window: (u8, u8)) -> bool {
    let (start, end) = (window.0 % 24, window.1 % 24);
    if start == end {
        return true;
    }
    if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPlace {
    /// Three or more roads that can have lamps meet.
    Junction,
    /// A drive or side road comes in, or a building stands right at the road.
    Drive,
    Crossing,
    Bridge,
}

/// A single lamp of the rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLamp {
    /// On the middle of the road (tile XY).
    pub at: Vec2,
    pub place: KeyPlace,
    /// From there to its foot, in half road widths.
    pub out: Vec2,
    /// The second lamp of a junction, for wide roads.
    pub wide_only: bool,
}

/// Where the rule lights the roads (sole writer: [`plan_road_lamps`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct RoadLampPlan {
    pub keys: Vec<KeyLamp>,
    /// Tiles whose streets are lit along their length.
    pub town: HashSet<IVec2>,
    pub revision: u64,
}

impl RoadLampPlan {
    #[must_use]
    pub fn in_town(&self, p: Vec2) -> bool {
        self.town.contains(&p.floor().as_ivec2())
    }
}

/// Lights the gaps of at most `most` steps between two lit lamps of one street.
pub fn close_street_gaps(lit: &mut [bool], most: usize) {
    let mut last: Option<usize> = None;
    for i in 0..lit.len() {
        if !lit[i] {
            continue;
        }
        if let Some(from) = last.filter(|from| i - from <= most) {
            lit[from..i].fill(true);
        }
        last = Some(i);
    }
}

/// Ground a building stands on: tile box, `hi` past the last tile.
type BuildingBox = (IVec2, IVec2);

/// Everything the rule reads.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct LampPlanInputs {
    roads: Option<u64>,
    buildings: Vec<BuildingBox>,
    bridges: Vec<(Vec2, Vec2)>,
    crossings: Vec<Vec2>,
}

fn centre(t: BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

fn nearest_on(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0)
}

/// A road that can have lamps. Tracks and dirt roads never do.
#[must_use]
pub fn tier_takes_lamps(tier: RoadTier) -> bool {
    !matches!(tier, RoadTier::Track | RoadTier::Dirt)
}

/// Tiles near a building that stands among enough others.
fn town_tiles(buildings: &[BuildingBox], rules: &RoadLampRules) -> HashSet<IVec2> {
    let group = rules.town_group_m / TILE_METRES_GAMEPLAY;
    let reach = rules.street_reach_m / TILE_METRES_GAMEPLAY;
    let apart = |a: &BuildingBox, b: &BuildingBox| (b.0 - a.1).max(a.0 - b.1).max(IVec2::ZERO).as_vec2().length();
    let mut out = HashSet::new();
    for home in buildings {
        // It counts itself.
        if buildings.iter().filter(|b| apart(home, b) <= group).count() < rules.town_buildings {
            continue;
        }
        let pad = IVec2::splat(reach.ceil() as i32);
        let (lo, hi) = (home.0.as_vec2(), home.1.as_vec2());
        for y in home.0.y - pad.y..home.1.y + pad.y {
            for x in home.0.x - pad.x..home.1.x + pad.x {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if p.distance(p.clamp(lo, hi)) <= reach {
                    out.insert(IVec2::new(x, y));
                }
            }
        }
    }
    out
}

/// Corners between the roads leaving a junction, the widest first: from its middle to the point
/// where the edges of the two roads meet, in half road widths.
fn corners(roads: &[Vec2]) -> Vec<Vec2> {
    let mut angles: Vec<f32> = roads.iter().map(|d| d.to_angle()).collect();
    angles.sort_by(f32::total_cmp);
    let mut gaps: Vec<(f32, f32)> = (0..angles.len())
        .map(|i| {
            let next = angles.get(i + 1).copied().unwrap_or(angles[0] + TAU);
            (next - angles[i], angles[i])
        })
        .collect();
    gaps.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
    gaps.into_iter()
        .map(|(gap, from)| {
            let far = if gap >= PI { 1.0 } else { (1.0 / (gap * 0.5).sin().max(1e-3)).min(3.0) };
            Vec2::from_angle(from + gap * 0.5) * far
        })
        .collect()
}

fn key_lamps(network: &CorridorNetwork, inputs: &LampPlanInputs, town: &HashSet<IVec2>, rules: &RoadLampRules) -> Vec<KeyLamp> {
    let key_gap = rules.key_gap_m / TILE_METRES_GAMEPLAY;
    let mut lit: Vec<(Vec2, Vec2)> = Vec::new();
    let mut ways: BTreeMap<(u32, u32), Vec<(Vec2, bool)>> = BTreeMap::new();
    for (seg, a, b) in network.road_spans() {
        let Some(tier) = seg.kind.road_tier().filter(|t| *t != RoadTier::Track && !network.awaits_works(seg.id)) else {
            continue;
        };
        let (p, q) = (centre(a), centre(b));
        let takes = tier_takes_lamps(tier);
        ways.entry((a.x, a.z)).or_default().push((q - p, takes));
        ways.entry((b.x, b.z)).or_default().push((p - q, takes));
        if takes {
            lit.push((p, q));
        }
    }
    let mut out: Vec<KeyLamp> = Vec::new();
    let mut drives: Vec<KeyLamp> = Vec::new();
    for ((x, z), roads) in &ways {
        let with_lamps = roads.iter().filter(|(_, takes)| *takes).count();
        if roads.len() < 3 || with_lamps == 0 {
            continue;
        }
        let at = centre(BuildSiteTile { x: *x, z: *z });
        let dirs: Vec<Vec2> = roads.iter().map(|(d, _)| *d).collect();
        let corners = corners(&dirs);
        if with_lamps >= 3 {
            for (i, corner) in corners.iter().take(2).enumerate() {
                out.push(KeyLamp { at, place: KeyPlace::Junction, out: *corner, wide_only: i == 1 });
            }
        } else if let Some(corner) = corners.first() {
            drives.push(KeyLamp { at, place: KeyPlace::Drive, out: *corner, wide_only: false });
        }
    }
    // Buildings right at a road have no drive.
    let touch = DRIVEWAY_TOUCH_TILES;
    for (lo, hi) in &inputs.buildings {
        let (lo, hi) = (lo.as_vec2(), hi.as_vec2());
        let middle = (lo + hi) * 0.5;
        let mut best: Option<(f32, Vec2, Vec2)> = None;
        for &(a, b) in lit.iter().filter(|(a, b)| a.max(*b).cmpge(lo - touch).all() && a.min(*b).cmple(hi + touch).all()) {
            let p = nearest_on(a, b, middle);
            let off = p.distance(p.clamp(lo, hi));
            if off <= touch && best.is_none_or(|(d, ..)| off < d) {
                let left = (b - a).normalize_or_zero().perp();
                let away = if left.dot(p - middle) < 0.0 { -left } else { left };
                best = Some((off, p, away));
            }
        }
        if let Some((_, at, away)) = best {
            drives.push(KeyLamp { at, place: KeyPlace::Drive, out: away, wide_only: false });
        }
    }
    for drive in drives {
        if !out.iter().any(|k| k.at.distance(drive.at) < key_gap) {
            out.push(drive);
        }
    }
    for &p in &inputs.crossings {
        let Some(&(a, b)) = lit.iter().find(|(a, b)| nearest_on(*a, *b, p).distance(p) < 0.1) else {
            continue;
        };
        let along = if p.distance(a) > p.distance(b) { a - p } else { b - p }.normalize_or_zero();
        let at = p + along * (rules.crossing_off_m / TILE_METRES_GAMEPLAY);
        out.push(KeyLamp { at, place: KeyPlace::Crossing, out: along.perp(), wide_only: false });
    }
    for &(a, b) in &inputs.bridges {
        let long = a.distance(b) * TILE_METRES_GAMEPLAY;
        let in_town = |p: Vec2| town.contains(&p.floor().as_ivec2());
        if long <= rules.bridge_long_m && !in_town(a) && !in_town(b) {
            continue;
        }
        let pairs = (long / rules.bridge_spacing_m).floor().max(1.0) as u32;
        let side = (b - a).normalize_or_zero().perp();
        for i in 0..pairs {
            let at = a.lerp(b, (i as f32 + 0.5) / pairs as f32);
            out.extend([side, -side].map(|out| KeyLamp { at, place: KeyPlace::Bridge, out, wide_only: false }));
        }
    }
    out
}

/// A building people use or work in, standing: it makes the road by it a street.
fn lights_its_street(site: &PlannedSite, phase: SiteConstructionPhase, grid: &UtilityConnection) -> bool {
    use SiteConstructionPhase::{Damaged, Offline, Operational, Provisioning};
    // Whether it has power now does not matter: in an outage a town stays a town.
    grid.kind == UtilityNetworkKind::Power
        && archetype_takes_driveway(site.archetype)
        && matches!(phase, Provisioning | Operational | Offline | Damaged)
}

type LampSites = (&'static PlannedSite, &'static ConstructionSite, &'static SiteFootprint, &'static UtilityConnection);
type LampSiteChange = Or<(Changed<ConstructionSite>, Changed<SiteFootprint>, Added<UtilityConnection>)>;

/// Works the rule out again when a road, building, bridge or crossing changed.
pub(crate) fn plan_road_lamps(
    sites: Query<LampSites>,
    changed: Query<(), LampSiteChange>,
    mut gone: RemovedComponents<SiteFootprint>,
    network: Option<Res<CorridorNetwork>>,
    bridges: Option<Res<BridgeBook>>,
    crossings: Option<Res<LevelCrossingBook>>,
    mut plan: ResMut<RoadLampPlan>,
    mut last: Local<LampPlanInputs>,
) {
    let Some(network) = network else {
        return;
    };
    let sites_changed = gone.read().count() > 0 || !changed.is_empty();
    if !sites_changed
        && last.roads == Some(network.revision)
        && !bridges.as_ref().is_some_and(|b| b.is_changed())
        && !crossings.as_ref().is_some_and(|c| c.is_changed())
    {
        return;
    }
    let mut buildings: Vec<BuildingBox> = sites
        .iter()
        .filter(|(planned, site, _, grid)| lights_its_street(planned, site.phase, grid))
        .filter_map(|(_, _, ground, _)| {
            let lo = ground.tiles.iter().copied().reduce(IVec2::min)?;
            Some((lo, ground.tiles.iter().copied().reduce(IVec2::max)? + IVec2::ONE))
        })
        .collect();
    buildings.sort_by_key(|(lo, hi)| (lo.to_array(), hi.to_array()));
    let mut points: Vec<Vec2> = crossings.iter().flat_map(|c| c.by_edge.values()).flat_map(|c| c.points.iter().copied()).collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let inputs = LampPlanInputs {
        roads: Some(network.revision),
        buildings,
        bridges: bridges.iter().flat_map(|b| b.bridges.iter()).filter(|b| !b.rail).map(|b| (b.a, b.b)).collect(),
        crossings: points,
    };
    if *last == inputs {
        return;
    }
    let rules = road_lamp_rules();
    let town = town_tiles(&inputs.buildings, rules);
    let keys = key_lamps(&network, &inputs, &town, rules);
    *last = inputs;
    if plan.keys != keys || plan.town != town {
        plan.keys = keys;
        plan.town = town;
        plan.revision = plan.revision.wrapping_add(1);
    }
}

/// The lamp books are written here, in `PostUpdate`; the views read them after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RoadLampSet;

pub struct RoadLampsPlugin;

impl Plugin for RoadLampsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StreetLampPaintBook>()
            .init_resource::<StreetLampResidualOps>()
            .init_resource::<StreetLampStrokeQueue>()
            .init_resource::<RoadLampPlan>()
            .add_systems(PostUpdate, (drain_street_lamp_strokes, plan_road_lamps).in_set(RoadLampSet));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::construction::corridor_network::CorridorKind;
    use crate::systems::transport::TransportEdgeMeta;

    fn t(x: u32, z: u32) -> BuildSiteTile {
        BuildSiteTile { x, z }
    }

    fn road(tier: RoadTier) -> CorridorKind {
        CorridorKind::Road { tier, lanes: 2 }
    }

    /// A house of 2 x 2 tiles.
    fn house(x: i32, y: i32) -> BuildingBox {
        (IVec2::new(x, y), IVec2::new(x + 2, y + 2))
    }

    fn keys(network: &CorridorNetwork, inputs: &LampPlanInputs) -> Vec<KeyLamp> {
        let rules = road_lamp_rules();
        key_lamps(network, inputs, &town_tiles(&inputs.buildings, rules), rules)
    }

    pub(crate) fn directory(edges: &[(u64, (i32, i32), (i32, i32))]) -> TransportEdgeDirectory {
        let mut out = TransportEdgeDirectory::default();
        for (id, a, b) in edges {
            let key = |p: &(i32, i32)| format!("t{}_{}", p.0, p.1);
            out.by_edge.insert(TransportEdgeId(*id), TransportEdgeMeta { head_key: key(a), tail_key: key(b), ..default() });
        }
        out
    }

    #[test]
    fn a_house_on_a_country_road_gets_one_lamp_opposite_its_drive() {
        let mut network = CorridorNetwork::default();
        network.add_segment(road(RoadTier::Paved), t(0, 10), t(40, 10));
        assert!(keys(&network, &LampPlanInputs::default()).is_empty(), "a plain country road stays dark");
        network.add_segment(road(RoadTier::Dirt), t(20, 16), t(20, 10));
        let inputs = LampPlanInputs { buildings: vec![house(19, 17)], ..default() };
        let found = keys(&network, &inputs);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].at, found[0].place), (Vec2::new(20.5, 10.5), KeyPlace::Drive));
        assert!(found[0].out.distance(Vec2::NEG_Y) < 1e-3, "away from the drive: {}", found[0].out);
        assert!(town_tiles(&inputs.buildings, road_lamp_rules()).is_empty(), "one house is no town");
    }

    #[test]
    fn a_house_right_at_the_road_gets_its_lamp_without_a_drive() {
        let mut network = CorridorNetwork::default();
        network.add_segment(road(RoadTier::Gravel), t(0, 10), t(40, 10));
        let found = keys(&network, &LampPlanInputs { buildings: vec![house(20, 11)], ..default() });
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].out.distance(Vec2::NEG_Y) < 1e-3, "{}", found[0].out);
    }

    #[test]
    fn a_junction_has_a_lamp_in_its_widest_corner_and_worn_tracks_make_none() {
        let mut network = CorridorNetwork::default();
        network.add_segment(road(RoadTier::Paved), t(0, 20), t(40, 20));
        network.add_segment(road(RoadTier::Track), t(10, 30), t(10, 20));
        assert!(keys(&network, &LampPlanInputs::default()).is_empty());
        network.add_segment(road(RoadTier::Paved), t(20, 40), t(20, 20));
        let found = keys(&network, &LampPlanInputs::default());
        assert_eq!(found.iter().filter(|k| !k.wide_only).count(), 1, "{found:?}");
        assert!(found.iter().all(|k| k.place == KeyPlace::Junction && k.at == Vec2::new(20.5, 20.5)));
        // On a crossroads the corner lies off both roads.
        let corner = corners(&[Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y])[0];
        assert!((corner.x.abs() - 1.0).abs() < 1e-3 && (corner.y.abs() - 1.0).abs() < 1e-3, "{corner}");
    }

    #[test]
    fn long_bridges_and_bridges_in_town_have_lamps_on_both_sides() {
        let network = CorridorNetwork::default();
        let bridge = |tiles: f32, buildings: Vec<BuildingBox>| {
            let inputs = LampPlanInputs { bridges: vec![(Vec2::new(10.5, 10.5), Vec2::new(10.5 + tiles, 10.5))], buildings, ..default() };
            keys(&network, &inputs)
        };
        assert!(bridge(3.0, vec![]).is_empty(), "48 m in the country");
        let long = bridge(5.0, vec![]);
        assert_eq!(long.len(), 8, "80 m: four pairs");
        assert_eq!(long[0].out, -long[1].out);
        assert!(!bridge(3.0, vec![house(7, 11), house(4, 11), house(1, 11)]).is_empty());
    }

    #[test]
    fn a_crossing_lamp_stands_beside_the_road_clear_of_the_rails() {
        let mut network = CorridorNetwork::default();
        network.add_segment(road(RoadTier::Paved), t(0, 10), t(8, 10));
        let rails = Vec2::new(5.5, 10.5);
        let found = keys(&network, &LampPlanInputs { crossings: vec![rails], ..default() });
        assert_eq!(found.len(), 1);
        assert!((found[0].at.distance(rails) * TILE_METRES_GAMEPLAY - road_lamp_rules().crossing_off_m).abs() < 1e-2);
        assert!(found[0].out.x.abs() < 1e-3);
    }

    #[test]
    fn three_houses_make_a_town_and_its_street_has_no_short_gaps() {
        let rules = road_lamp_rules();
        let town = town_tiles(&[house(0, 0), house(5, 0), house(10, 0), house(200, 200)], rules);
        assert!(town.contains(&IVec2::new(6, 4)) && !town.contains(&IVec2::new(6, 8)));
        assert!(!town.contains(&IVec2::new(200, 203)), "a lone house");
        let mut lit = [false, true, false, false, true, false, false, false, true, false];
        close_street_gaps(&mut lit, 3);
        assert_eq!(lit, [false, true, true, true, true, false, false, false, true, false]);
    }

    #[test]
    fn a_choice_stays_on_its_road_when_edges_are_renumbered_split_or_gone() {
        let mut book = StreetLampPaintBook::default();
        book.apply_stroke(StreetLampStroke::SetCoverage { edge: 3, coverage: Some(RoadLampCoverage::Full) }, None);
        book.follow_roads(&directory(&[(3, (0, 0), (8, 0)), (4, (0, 9), (8, 9))]));
        // A drive splits it, and the numbers move on.
        assert!(book.follow_roads(&directory(&[(3, (0, 9), (8, 9)), (5, (0, 0), (4, 0)), (6, (4, 0), (8, 0))])));
        let mut on: Vec<u64> = book.by_edge.keys().copied().collect();
        on.sort_unstable();
        assert_eq!(on, [5, 6]);
        // Taken up and laid again.
        book.follow_roads(&directory(&[(1, (0, 9), (8, 9))]));
        assert!(book.by_edge.is_empty() && book.waiting.len() == 2);
        book.follow_roads(&directory(&[(2, (0, 0), (8, 0))]));
        assert_eq!(book.by_edge[&2].coverage, Some(RoadLampCoverage::Full));
    }

    #[test]
    fn strokes_reach_the_book_and_lamps_are_added_removed_and_moved() {
        let mut app = App::new();
        app.insert_resource(directory(&[(7, (0, 0), (8, 0))])).add_plugins(RoadLampsPlugin);
        let mut send = |strokes: Vec<StreetLampStroke>| {
            app.world_mut().resource_mut::<StreetLampStrokeQueue>().strokes = strokes;
            app.update();
            app.world().resource::<StreetLampPaintBook>().clone()
        };
        let lamp = |x: f32| HandLamp { at: [x, 0.5], right: false };
        let spot = |x: f32| Vec2::new(x, 0.5);
        let book = send(vec![StreetLampStroke::AddLamp(lamp(2.0)), StreetLampStroke::RemoveLamp { at: spot(5.0) }]);
        assert_eq!((book.hand.as_slice(), book.cleared.as_slice()), ([lamp(2.0)].as_slice(), [spot(5.0)].as_slice()));
        let book = send(vec![StreetLampStroke::MoveLamp { from: spot(2.0), to: lamp(3.0) }]);
        assert_eq!((book.hand, book.cleared.len()), (vec![lamp(3.0)], 1), "the player's own lamp leaves no gap");
        let book = send(vec![StreetLampStroke::SetSpacing { edge: 7, spacing_m: Some(20.0) }, StreetLampStroke::RestoreRun { edge: 7 }]);
        assert!(book.cleared.is_empty() && book.hand.len() == 1);
        assert_eq!(book.by_edge[&7].spacing_m, Some(20.0));
        let revision = book.revision;
        assert_eq!(send(vec![]).revision, revision, "nothing to do");
    }

    #[test]
    fn gaps_on_the_card_end_at_the_styles_own() {
        let rules = road_lamp_rules();
        let mut gap = None;
        for want in &rules.gaps_m {
            gap = rules.next_gap(gap);
            assert_eq!(gap, Some(*want));
        }
        assert_eq!(rules.next_gap(gap), None);
    }
}
