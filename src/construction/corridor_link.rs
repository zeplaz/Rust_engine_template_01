//! PLAN-CORRIDOR-LINK-INTENT-v1: link ends with assist/commit, surface gaps, retry, re-arm on loss.
//!
//! Blocked stretches stay blocked (grade/water). This book owns **intent continuity** — never
//! silently treat a partial commit as a finished HQ↔site link. Sole writer of [`CorridorLinkBook`].

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::bridges::BridgeBook;
use super::corridor_network::CorridorNetwork;
use super::corridor_tool::{
    assist_route_checked, check_corridor_path, commit_corridor_path_for, mode_spec, CorridorToolKind, RouteBlock,
    StretchCheck, StretchVerdict,
};
use super::terrain_conform::{live_height_grid_ready, sample_height_norm};
use super::site_staging::{is_depot_yard_link_key, AuthoredServicePath, service_path_usable};
use super::studio_entrance::DoorApproachBook;
use super::ConstructionPlanQueue;
use crate::infrastructure::RoadTier;
use crate::systems::sim_control::SimStepClock;
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;

/// How many assist→commit passes one intent may take before [`LinkPhase::Failed`].
/// Higher budget: each attempt can pick a different lateral via when the direct route cliffs.
pub const LINK_MAX_ATTEMPTS: u32 = 10;
/// Sim steps between automatic retries for open intents.
pub const LINK_RETRY_EVERY_STEPS: u64 = 90;
/// Tile reach when matching network nodes to intent ends.
/// Sites (e.g. dam 12×2) need a wide stub — road that stops at the pad edge must still
/// count as linked to the site centre (centre can be ~10 tiles from the approach).
pub const LINK_END_REACH_TILES: f32 = 14.0;
/// Other network points a link tries when the route from its own start fails.
pub const LINK_ALT_POINTS: usize = 3;
/// Least distance (tiles) between two points tried.
const LINK_ALT_SPACING_TILES: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkKind {
    Road(RoadTier),
    Rail,
}

impl LinkKind {
    #[must_use]
    pub fn tool(self) -> CorridorToolKind {
        match self {
            Self::Road(t) => CorridorToolKind::Road(t),
            Self::Rail => CorridorToolKind::Rail,
        }
    }

    #[must_use]
    pub fn is_rail(self) -> bool {
        matches!(self, Self::Rail)
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Road(t) => t.label(),
            Self::Rail => "Rail",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkPhase {
    Open,
    Building,
    Connected,
    Failed,
    Abandoned,
}

impl LinkPhase {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Building => "building",
            Self::Connected => "connected",
            Self::Failed => "failed",
            Self::Abandoned => "abandoned",
        }
    }

    #[must_use]
    pub fn needs_work(self) -> bool {
        matches!(self, Self::Open | Self::Building)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkGap {
    pub reason: String,
    pub a: [f32; 2],
    pub b: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorridorLinkIntent {
    pub id: u64,
    pub owner_slot: u8,
    pub kind: LinkKind,
    /// Tile centres (game map xz).
    pub from: Vec2,
    pub to: Vec2,
    pub phase: LinkPhase,
    pub gaps: Vec<LinkGap>,
    pub attempts: u32,
    pub max_attempts: u32,
    pub last_queued: u32,
    pub connected: bool,
    /// Committed segment ids once the funnel has placed them (L3).
    pub segment_ids: Vec<u32>,
    /// Head/tail tiles of the last queued stretches (match into the network).
    pub pending_spans: Vec<(u32, u32, u32, u32)>,
    /// Retry ticks spent waiting on the same pending spans (escape if they never land).
    pub pending_stalls: u32,
    /// Tile reach when matching network nodes to the ends ([`LINK_END_REACH_TILES`] for
    /// HQ↔site links, [`DRIVEWAY_END_REACH_TILES`] for a driveway: the road must reach the edge).
    pub reach_tiles: f32,
    /// Site id when this intent is a building's driveway (one per site).
    pub driveway_site: Option<u64>,
    /// Driveway site footprint box `(lo, hi)` (tiles): lets a blocked driveway retarget to another
    /// road from the right edge.
    pub driveway_box: Option<(Vec2, Vec2)>,
    /// Door approach tiles of a Studio site with painted doors, primary first. A blocked driveway
    /// retries from these only. Empty = legacy box-edge retarget.
    pub painted_approaches: Vec<Vec2>,
    /// Authored driveways use service paths and exact road nodes for their endpoints.
    pub authored: Option<AuthoredDriveway>,
    /// How the last queued route was found when the intent's own tier had none
    /// (e.g. "Dirt road", "switchback"). `None` = own tier, direct or lateral via.
    pub route_note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuthoredDriveway {
    pub paths: Vec<AuthoredServicePath>,
    pub blocked: HashSet<IVec2>,
    pub reserved: HashSet<IVec2>,
    pub selected: Option<usize>,
}

/// Player / AI / scenario ask for a continuous corridor between two points.
#[derive(Message, Clone, Debug)]
pub struct CorridorLinkRequest {
    pub owner_slot: u8,
    pub kind: LinkKind,
    pub from: Vec2,
    pub to: Vec2,
}

/// Tile reach for driveway ends: the road must come to the tile just outside the footprint edge.
pub const DRIVEWAY_END_REACH_TILES: f32 = 1.5;

/// Requests from outside the owner (HUD, road tool, scenario, site commit). Drained by
/// [`drain_corridor_link_requests_system`] — nobody else mutates [`CorridorLinkBook`].
#[derive(Message, Clone, Debug)]
pub enum CorridorLinkCommand {
    /// Re-open every unfinished intent of `owner_slot` and retry on the next tick.
    Retry { owner_slot: u8 },
    /// A freehand path finished with blocked stretches: record them as an intent.
    NotePlacementGaps {
        owner_slot: u8,
        kind: LinkKind,
        from: Vec2,
        to: Vec2,
        checks: Vec<StretchCheck>,
        queued: u32,
    },
    /// A committed building's driveway: footprint edge → nearest road.
    Driveway {
        owner_slot: u8,
        site_id: u64,
        /// Footprint box `(lo, hi)` in tiles.
        footprint: (Vec2, Vec2),
        kind: LinkKind,
        from: Vec2,
        to: Vec2,
        /// Studio door approach tiles, primary first; depot and legacy callers leave this empty.
        painted_approaches: Vec<Vec2>,
    },
    AuthoredDriveway {
        owner_slot: u8,
        site_id: u64,
        footprint: (Vec2, Vec2),
        paths: Vec<AuthoredServicePath>,
        blocked: HashSet<IVec2>,
        reserved: HashSet<IVec2>,
    },
    /// The site is gone: its driveway request goes, and the driveway built for it.
    DropDriveway { site_id: u64 },
}

/// Sole writer: [`drain_corridor_link_requests_system`] + [`tick_corridor_link_intents_system`] +
/// [`rearm_corridor_links_on_loss_system`].
#[derive(Resource, Debug, Default, Clone)]
pub struct CorridorLinkBook {
    pub intents: Vec<CorridorLinkIntent>,
    pub next_id: u64,
    /// Moves only when the links really change; so does the resource's change tick.
    pub revision: u64,
    /// Last sim step a retry ran.
    pub last_retry_step: u64,
    /// Lines of driveways that were planned again elsewhere: `(site, segment)`. Taken up once the
    /// site's new driveway stands.
    replaced: Vec<(u64, u32)>,
    /// Driveways of removed sites with stretches still in the plan queue, and the passes waited:
    /// what lands is taken up like a replaced line.
    dropped: Vec<(CorridorLinkIntent, u16)>,
}

/// The part of [`CorridorLinkBook`] a play save keeps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedCorridorLinks {
    pub intents: Vec<CorridorLinkIntent>,
    pub next_id: u64,
    pub replaced: Vec<(u64, u32)>,
}

impl CorridorLinkBook {
    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// The links worth saving. Yard driveways are keyed by entity: their yards ask again.
    #[must_use]
    pub fn to_save(&self) -> SavedCorridorLinks {
        let lasts = |site: u64| !is_depot_yard_link_key(site);
        SavedCorridorLinks {
            intents: self.intents.iter().filter(|i| i.driveway_site.is_none_or(lasts)).cloned().collect(),
            next_id: self.next_id,
            replaced: self.replaced.iter().copied().filter(|(site, _)| lasts(*site)).collect(),
        }
    }

    /// Replaces every link by a loaded save's (after the network). The retry timer stays: the step
    /// clock it counts by is not saved.
    pub fn restore(&mut self, saved: SavedCorridorLinks, network: &CorridorNetwork) {
        self.intents = saved.intents;
        for i in &mut self.intents {
            i.segment_ids.retain(|id| network.segment(*id).is_some());
        }
        self.next_id = saved.next_id;
        self.replaced = saved.replaced;
        self.dropped.clear();
        self.bump();
    }

    #[must_use]
    pub fn open_gaps(&self) -> impl Iterator<Item = (&CorridorLinkIntent, &LinkGap)> {
        self.intents
            .iter()
            .filter(|i| i.phase.needs_work())
            .flat_map(|i| i.gaps.iter().map(move |g| (i, g)))
    }

    #[must_use]
    pub fn primary_gap_line(&self) -> String {
        let parts: Vec<String> = self
            .intents
            .iter()
            .filter(|i| i.phase.needs_work() || i.phase == LinkPhase::Failed)
            .take(3)
            .map(|i| {
                let g = i
                    .gaps
                    .first()
                    .map(|g| g.reason.as_str())
                    .unwrap_or(i.phase.label());
                format!("{} {}→{}: {g}", i.kind.label(), fmt_tile(i.from), fmt_tile(i.to))
            })
            .collect();
        if parts.is_empty() {
            "links ok".into()
        } else {
            parts.join(" · ")
        }
    }
}

fn fmt_tile(p: Vec2) -> String {
    format!("({:.0},{:.0})", p.x, p.y)
}

/// Blocked stretches from a path check (L0).
#[must_use]
pub fn gaps_from_checks(checks: &[StretchCheck]) -> Vec<LinkGap> {
    checks
        .iter()
        .filter_map(|c| match &c.verdict {
            StretchVerdict::Blocked(why) => Some(LinkGap {
                reason: why.clone(),
                a: [c.a.x, c.a.y],
                b: [c.b.x, c.b.y],
            }),
            _ => None,
        })
        .collect()
}

/// True when the corridor graph of the right class joins points near `from` and `to`.
#[must_use]
pub fn corridor_ends_linked(
    network: &CorridorNetwork,
    from: Vec2,
    to: Vec2,
    rail: bool,
    reach_tiles: f32,
) -> bool {
    let mut adj: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    let key = |p: Vec2| (p.x.floor() as i32, p.y.floor() as i32);
    let centre = |t: crate::strategic::BuildSiteTile| {
        Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
    };
    for seg in &network.segments {
        if seg.kind.is_rail() != rail {
            continue;
        }
        let nodes: Vec<(i32, i32)> = seg.nodes.iter().map(|t| key(centre(*t))).collect();
        for w in nodes.windows(2) {
            adj.entry(w[0]).or_default().push(w[1]);
            adj.entry(w[1]).or_default().push(w[0]);
        }
    }
    if adj.is_empty() {
        return from.distance(to) <= reach_tiles;
    }
    let near = |p: Vec2| -> Vec<(i32, i32)> {
        adj.keys()
            .copied()
            .filter(|&(x, z)| {
                let c = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
                c.distance(p) <= reach_tiles
            })
            .collect()
    };
    let starts = near(from);
    let goals: HashSet<(i32, i32)> = near(to).into_iter().collect();
    if starts.is_empty() || goals.is_empty() {
        return false;
    }
    if starts.iter().any(|s| goals.contains(s)) {
        return true;
    }
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut q: VecDeque<(i32, i32)> = starts.into_iter().collect();
    for s in &q {
        seen.insert(*s);
    }
    while let Some(n) = q.pop_front() {
        if goals.contains(&n) {
            return true;
        }
        for &m in adj.get(&n).into_iter().flatten() {
            if seen.insert(m) {
                q.push_back(m);
            }
        }
    }
    false
}

/// Lateral vias for alternate corridor search (tile units). Index rotates with attempt.
fn link_via_points(from: Vec2, to: Vec2, attempt: u32) -> Vec<Vec2> {
    let delta = to - from;
    let len = delta.length();
    if len < 4.0 {
        return Vec::new();
    }
    let dir = delta / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let offsets = [0.0_f32, 14.0, -14.0, 28.0, -28.0, 42.0, -42.0, 20.0, -20.0, 35.0];
    let o = offsets[(attempt.saturating_sub(1) as usize) % offsets.len()];
    if o.abs() < 0.5 {
        return Vec::new();
    }
    let mid = from + delta * 0.5;
    vec![
        mid + perp * o,
        from + delta * 0.33 + perp * (o * 0.75),
        from + delta * 0.66 + perp * (o * 0.75),
    ]
}

fn clamp_via(p: Vec2, map_tiles: UVec2) -> Vec2 {
    Vec2::new(
        p.x.clamp(1.0, map_tiles.x.saturating_sub(2) as f32),
        p.y.clamp(1.0, map_tiles.y.saturating_sub(2) as f32),
    )
}

fn dedupe_path_points(path: &mut Vec<Vec2>) {
    if path.is_empty() {
        return;
    }
    let mut out = vec![path[0]];
    for &p in path.iter().skip(1) {
        if out.last().is_some_and(|q| q.distance(p) >= 0.5) {
            out.push(p);
        }
    }
    *path = out;
}

/// Route searches one pass may run. One that finds no way uses up all the ground in reach (up to
/// about 10 ms), and a link with no way tries around ten: together they froze a frame.
const LINK_SEARCHES_PER_PASS: usize = 1;

/// The searches of one link's attempt, spread over passes. Each pass runs the attempt from its
/// start; searches done before answer from here, so the route found is the one an undivided
/// attempt finds.
#[derive(Default)]
struct LinkSearch {
    done: Vec<((Vec2, Vec2, CorridorToolKind), Result<Vec<Vec2>, RouteBlock>)>,
    next: usize,
    left: usize,
    /// This pass ran out: its result means nothing yet.
    paused: bool,
}

impl LinkSearch {
    fn undivided() -> Self {
        Self { left: usize::MAX, ..Default::default() }
    }

    fn begin_pass(&mut self, searches: usize) {
        (self.next, self.left, self.paused) = (0, searches, false);
    }

    fn route(
        &mut self,
        way: (Vec2, Vec2, CorridorToolKind),
        run: impl FnOnce() -> Result<Vec<Vec2>, RouteBlock>,
    ) -> Result<Vec<Vec2>, Option<RouteBlock>> {
        if self.paused {
            return Err(None);
        }
        // Water or roads may have changed the way through the attempt: answers from there on are stale.
        if self.done.get(self.next).is_some_and(|(asked, _)| *asked != way) {
            self.done.truncate(self.next);
        }
        if self.next == self.done.len() {
            if self.left == 0 {
                self.paused = true;
                return Err(None);
            }
            self.left -= 1;
            self.done.push((way, run()));
        }
        self.next += 1;
        self.done[self.next - 1].1.clone().map_err(Some)
    }
}

/// Links waiting for their turn, and the search of the one at work.
#[derive(Default)]
pub struct LinkTurns {
    waiting: VecDeque<u64>,
    search: LinkSearch,
    searching: Option<u64>,
    /// Ends `(from, to)` each link had when it last got a turn outside the retry step.
    asked: HashMap<u64, (Vec2, Vec2)>,
}

/// Build a candidate path: start, then each via in order, then assist to `to`.
#[allow(clippy::too_many_arguments)]
fn build_link_path(
    start: Vec2,
    to: Vec2,
    vias: &[Vec2],
    kind: CorridorToolKind,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    network: &CorridorNetwork,
    map_tiles: UVec2,
    search: &mut LinkSearch,
) -> Result<Vec<Vec2>, Option<RouteBlock>> {
    let mut path = vec![start];
    let stages: Vec<Vec2> = vias
        .iter()
        .map(|&v| clamp_via(v, map_tiles))
        .chain(std::iter::once(to))
        .collect();
    let mut cursor = start;
    for goal in stages {
        path.extend(search.route((cursor, goal, kind), || {
            assist_route_checked(cursor, goal, kind, ground_m, water_m, network, map_tiles)
        })?);
        cursor = *path.last().unwrap_or(&goal);
    }
    dedupe_path_points(&mut path);
    if path.len() < 2 {
        return Err(None);
    }
    Ok(path)
}

/// [`build_link_path`] as it will be laid: roads run between tile centres, and moving a bend there
/// can push a stretch into a site the search had passed. Such a way is searched once more with a
/// tile more room round other sites; one that still has a stretch refused is no way.
#[allow(clippy::too_many_arguments)]
fn layable_link_path(
    start: Vec2,
    to: Vec2,
    vias: &[Vec2],
    kind: CorridorToolKind,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    network: &CorridorNetwork,
    map_tiles: UVec2,
    search: &mut LinkSearch,
) -> Result<Vec<Vec2>, Option<RouteBlock>> {
    let as_laid = |mut path: Vec<Vec2>| {
        if matches!(kind, CorridorToolKind::Road(_)) {
            for p in &mut path {
                *p = super::driveway::road_plan_point(*p);
            }
            path.dedup();
        }
        let checks = check_corridor_path(&path, kind, ground_m, water_m, network, map_tiles);
        let refused = checks
            .iter()
            .find(|c| !matches!(&c.verdict, StretchVerdict::Blocked(why) if why == "too short") && !c.verdict.buildable());
        match refused {
            Some(c) => Err(Some(RouteBlock::of_verdict(Some(&c.verdict)))),
            None => Ok(path),
        }
    };
    let refused = match as_laid(build_link_path(start, to, vias, kind, ground_m, water_m, network, map_tiles, search)?) {
        Err(refused) => refused,
        laid => return laid,
    };
    let roomy = |p: Vec2| {
        let h = ground_m(p);
        let beside_site = (-1..=1)
            .flat_map(|dz| (-1..=1).map(move |dx| Vec2::new(dx as f32, dz as f32)))
            .any(|d| ground_m(p + d) - h > SITE_KEEP_OUT_RISE_M * 0.5);
        if beside_site { h + SITE_KEEP_OUT_RISE_M } else { h }
    };
    build_link_path(start, to, vias, kind, &roomy, water_m, network, map_tiles, search).and_then(as_laid).map_err(|_| refused)
}

/// Road tiers below `tier` whose build limits differ from every tier already tried
/// (Track and Dirt share one spec, so only the first of them is tried).
#[must_use]
pub fn lower_tier_fallbacks(tier: RoadTier) -> Vec<RoadTier> {
    // Build limits only (speed cap differs per tier but does not change what can be laid).
    let limits = |t: RoadTier| {
        let m = mode_spec(CorridorToolKind::Road(t));
        [m.max_grade, m.max_cut_m, m.min_radius_m, m.max_bridge_m]
    };
    let mut seen = vec![limits(tier)];
    let mut out = Vec::new();
    let rank = RoadTier::ALL.iter().position(|&t| t == tier).unwrap_or(0);
    for &t in RoadTier::ALL[..rank].iter().rev() {
        let spec = limits(t);
        if seen.contains(&spec) {
            continue;
        }
        seen.push(spec);
        out.push(t);
    }
    out
}

/// Switchback vias: a zig-zag across the `from→to` axis (two turns on opposite sides) at a
/// wider swing than the lateral vias. The swing grows and flips side with `attempt`.
fn switchback_vias(from: Vec2, to: Vec2, attempt: u32) -> Vec<Vec2> {
    let delta = to - from;
    let len = delta.length();
    if len < 2.0 {
        return Vec::new();
    }
    let dir = delta / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let swings = [1.0_f32, -1.0, 1.6, -1.6, 2.4, -2.4];
    let k = swings[(attempt as usize) % swings.len()];
    // Swing ~ the run length (a short climb needs a zig-zag as wide as it is long), ≥ 6 tiles.
    let o = (len * 0.6).max(6.0) * k;
    vec![from + delta * 0.25 + perp * o, from + delta * 0.6 - perp * o]
}

/// Name of one way tried, for the report.
fn way_label(kind: CorridorToolKind, vias: usize) -> String {
    let tier = match kind {
        CorridorToolKind::Road(t) => t.label(),
        _ => "Rail",
    };
    match vias {
        0 => tier.to_string(),
        1 => format!("{tier} detour"),
        _ => format!("{tier} switchback"),
    }
}

/// Report line for one start point: each limit met, with the ways it stopped.
fn obstacle_report(from: Vec2, failed: &[(String, RouteBlock)]) -> String {
    let mut by_block: Vec<(RouteBlock, Vec<&str>)> = Vec::new();
    for (way, block) in failed {
        match by_block.iter_mut().find(|(b, _)| b == block) {
            Some((_, ways)) => {
                if !ways.contains(&way.as_str()) {
                    ways.push(way);
                }
            }
            None => by_block.push((*block, vec![way])),
        }
    }
    let limits: Vec<String> = by_block.iter().map(|(b, ways)| format!("{} ({})", b.label(), ways.join(", "))).collect();
    format!("no legal assist corridor from {}: {}", fmt_tile(from), limits.join("; "))
}

/// Up to [`LINK_ALT_POINTS`] other network points to try, nearest the far end first. Only points
/// already joined to one end of the link count, so a road from there closes it. Returns
/// `(point, far end)` pairs.
fn alternative_points(network: &CorridorNetwork, intent: &CorridorLinkIntent, tried: Vec2) -> Vec<(Vec2, Vec2)> {
    let rail = intent.kind.is_rail();
    let mut adj: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
    let mut joinable: HashSet<(u32, u32)> = HashSet::new();
    for seg in network.segments.iter().filter(|s| s.kind.is_rail() == rail) {
        for w in seg.nodes.windows(2) {
            let (a, b) = ((w[0].x, w[0].z), (w[1].x, w[1].z));
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
            if !seg.kind.limited_access() {
                joinable.extend([a, b]);
            }
        }
    }
    let at = |n: (u32, u32)| Vec2::new(n.0 as f32 + 0.5, n.1 as f32 + 0.5);
    for (anchor, goal) in [(intent.from, intent.to), (intent.to, intent.from)] {
        let mut queue: Vec<(u32, u32)> =
            adj.keys().copied().filter(|&n| at(n).distance(anchor) <= intent.reach_tiles).collect();
        if queue.is_empty() {
            continue;
        }
        let mut seen: HashSet<(u32, u32)> = queue.iter().copied().collect();
        while let Some(n) = queue.pop() {
            for &m in adj.get(&n).into_iter().flatten() {
                if seen.insert(m) {
                    queue.push(m);
                }
            }
        }
        let mut nodes: Vec<(u32, u32)> = seen.into_iter().filter(|n| joinable.contains(n)).collect();
        nodes.sort_by(|&a, &b| at(a).distance(goal).total_cmp(&at(b).distance(goal)).then(a.cmp(&b)));
        let mut out: Vec<(Vec2, Vec2)> = Vec::new();
        for p in nodes.into_iter().map(at) {
            if out.len() >= LINK_ALT_POINTS {
                break;
            }
            if std::iter::once(tried).chain(out.iter().map(|o| o.0)).all(|q| q.distance(p) >= LINK_ALT_SPACING_TILES) {
                out.push((p, goal));
            }
        }
        return out;
    }
    Vec::new()
}

/// Own tier direct, then lateral vias; then lower tiers (direct + one rotating via); then a
/// switchback on the lowest tier. Returns the path, the tool kind to build it with, and a note
/// when a fallback was needed.
#[allow(clippy::too_many_arguments)]
fn find_link_route(
    start: Vec2,
    to: Vec2,
    kind: LinkKind,
    attempt: u32,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    network: &CorridorNetwork,
    map_tiles: UVec2,
    failed: &mut Vec<(String, RouteBlock)>,
    search: &mut LinkSearch,
) -> Option<(Vec<Vec2>, CorridorToolKind, Option<String>)> {
    route_ladder(start, to, kind, attempt, &mut |vias, k| {
        layable_link_path(start, to, vias, k, ground_m, water_m, network, map_tiles, search)
            .map_err(|block| failed.extend(block.map(|b| (way_label(k, vias.len()), b))))
            .ok()
    })
}

/// The fallback order of [`find_link_route`]; `try_path(vias, kind)` builds one candidate.
fn route_ladder(
    start: Vec2,
    to: Vec2,
    kind: LinkKind,
    attempt: u32,
    try_path: &mut dyn FnMut(&[Vec2], CorridorToolKind) -> Option<Vec<Vec2>>,
) -> Option<(Vec<Vec2>, CorridorToolKind, Option<String>)> {
    let own = kind.tool();
    if let Some(p) = try_path(&[], own) {
        return Some((p, own, None));
    }
    for via in link_via_points(start, to, attempt) {
        if let Some(p) = try_path(&[via], own) {
            return Some((p, own, None));
        }
    }
    let lower: Vec<RoadTier> = match kind {
        LinkKind::Road(t) => lower_tier_fallbacks(t),
        LinkKind::Rail => Vec::new(),
    };
    let rotating_via = link_via_points(start, to, attempt.max(2)).into_iter().next();
    for &t in &lower {
        let k = CorridorToolKind::Road(t);
        if let Some(p) = try_path(&[], k) {
            return Some((p, k, Some(t.label().to_string())));
        }
        if let Some(via) = rotating_via {
            if let Some(p) = try_path(&[via], k) {
                return Some((p, k, Some(t.label().to_string())));
            }
        }
    }
    let lowest = lower.last().map_or(own, |&t| CorridorToolKind::Road(t));
    let sb = switchback_vias(start, to, attempt);
    if !sb.is_empty() {
        if let Some(p) = try_path(&sb, lowest) {
            let note = match lowest {
                CorridorToolKind::Road(t) if lowest != own => format!("{} switchback", t.label()),
                _ => "switchback".to_string(),
            };
            return Some((p, lowest, Some(note)));
        }
    }
    None
}

/// One assist → check → commit for an intent. Returns queued stretch count.
pub fn attempt_link_commit(
    intent: &mut CorridorLinkIntent,
    network: &CorridorNetwork,
    queue: &mut ConstructionPlanQueue,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    map_tiles: UVec2,
) -> u32 {
    attempt_link_commit_guarded(intent, network, queue, ground_m, water_m, map_tiles, None)
}

/// [`attempt_link_commit`] with the live reservation read: `reservations` is the committed
/// [`DoorApproachBook`], so the exact reservation geometry preview and commit consult is the same
/// (ACCESS-ROAD-WRITE). A road is never partially built through a protected reservation.
#[allow(clippy::too_many_arguments)]
pub fn attempt_link_commit_guarded(
    intent: &mut CorridorLinkIntent,
    network: &CorridorNetwork,
    queue: &mut ConstructionPlanQueue,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    map_tiles: UVec2,
    reservations: Option<&DoorApproachBook>,
) -> u32 {
    let mut search = LinkSearch::undivided();
    attempt_link_pass(intent, network, queue, ground_m, water_m, map_tiles, reservations, &mut search).unwrap_or(0)
}

/// One pass of [`attempt_link_commit_guarded`]. `None` = `search` ran out first: the intent is as it
/// was, and another pass goes on.
#[allow(clippy::too_many_arguments)]
fn attempt_link_pass(
    intent: &mut CorridorLinkIntent,
    network: &CorridorNetwork,
    queue: &mut ConstructionPlanQueue,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    map_tiles: UVec2,
    reservations: Option<&DoorApproachBook>,
    search: &mut LinkSearch,
) -> Option<u32> {
    if intent.authored.is_some() {
        return attempt_authored_driveway(intent, network, queue, ground_m, water_m, map_tiles, reservations, search);
    }
    let reach = intent.reach_tiles;
    let reserved = super::driveway::reserved_by_other(reservations, intent.driveway_site);
    let ground = |p: Vec2| {
        let h = ground_m(p);
        if reserved(p.floor().as_ivec2()) { h + SITE_KEEP_OUT_RISE_M } else { h }
    };
    // Use prior attempt count (tick increments only on no-progress passes).
    let start = if intent.attempts > 0 || intent.last_queued > 0 {
        farthest_linked_toward(network, intent.from, intent.to, intent.kind.is_rail(), reach)
            .unwrap_or(intent.from)
    } else {
        intent.from
    };

    // Near the goal only skips assist when the network already joins the ends. A tip that sits
    // inside reach without a graph path (or on a parallel spur) must keep laying / reporting gaps.
    if start.distance(intent.to) <= reach
        && corridor_ends_linked(network, intent.from, intent.to, intent.kind.is_rail(), reach)
    {
        intent.gaps.clear();
        intent.last_queued = 0;
        intent.pending_spans.clear();
        return Some(0);
    }

    // Prefer a legal assist path: own tier (direct, lateral vias), then a lower tier, then a
    // switchback. Never fall back to a bare straight line — that always cliffs on the dam
    // terrace and burned the attempt budget.
    let mut failed = Vec::new();
    let mut route = find_link_route(
        start,
        intent.to,
        intent.kind,
        intent.attempts,
        &ground,
        water_m,
        network,
        map_tiles,
        &mut failed,
        search,
    );
    if search.paused {
        return None;
    }
    // What stopped each start point tried, for the report. A driveway's door candidates all
    // count against the first: it stays one gap.
    let mut tried = vec![(start, failed)];
    // A blocked driveway may head for another road instead (one laid since commit, or one on this
    // side of the river / terrace), leaving from the edge that faces it.
    let mut start = start;
    if route.is_none() {
        if let Some((lo, hi)) = intent.driveway_box {
            // Painted Studio doors: retry from the other door spans only (APS-PROMO-DOOR).
            let candidates = if intent.painted_approaches.is_empty() {
                super::driveway::driveway_alternatives(lo, hi, network, 4)
                    .into_iter()
                    .filter(|(_, to)| to.distance(intent.to) >= 1.0)
                    .collect()
            } else {
                super::driveway::door_driveway_candidates(
                    &intent.painted_approaches,
                    lo,
                    hi,
                    network,
                    (intent.from, intent.to),
                )
            };
            for (from, to) in candidates {
                if let Some((p, k, _)) = find_link_route(
                    from,
                    to,
                    intent.kind,
                    intent.attempts,
                    &ground,
                    water_m,
                    network,
                    map_tiles,
                    &mut tried[0].1,
                    search,
                ) {
                    intent.from = from;
                    intent.to = to;
                    start = from;
                    route = Some((p, k, Some("retargeted".to_string())));
                    break;
                }
            }
        } else {
            // Other points on the network: direct only, own tier then the lowest, so the extra
            // cost stays a fixed number of capped searches.
            let own = intent.kind.tool();
            let lowest = match intent.kind {
                LinkKind::Road(t) => lower_tier_fallbacks(t).last().map(|&t| CorridorToolKind::Road(t)),
                LinkKind::Rail => None,
            };
            'points: for (from, to) in alternative_points(network, intent, start) {
                let mut failed = Vec::new();
                for k in std::iter::once(own).chain(lowest) {
                    match layable_link_path(from, to, &[], k, &ground, water_m, network, map_tiles, search) {
                        Ok(p) => {
                            start = from;
                            route = Some((p, k, Some("from another road point".to_string())));
                            break 'points;
                        }
                        Err(block) => failed.extend(block.map(|b| (way_label(k, 0), b))),
                    }
                }
                tried.push((from, failed));
            }
        }
    }
    if search.paused {
        return None;
    }
    let Some((mut path, kind, note)) = route else {
        intent.gaps = tried
            .iter()
            .map(|(from, failed)| LinkGap {
                reason: obstacle_report(*from, failed),
                a: from.to_array(),
                b: intent.to.to_array(),
            })
            .collect();
        intent.last_queued = 0;
        intent.pending_spans.clear();
        return Some(0);
    };
    // ACCESS-ROAD-WRITE: reject the whole route (never partial) if it would still cross a
    // protected reservation after routing — the assist grid can clip a thin reserved tile.
    use super::driveway::{road_plan_point, road_reservation_verdict, RoadEndpoint, RoadReservationVerdict};
    let endpoint = RoadEndpoint::Unspecified;
    let blocked = match kind {
        CorridorToolKind::Road(tier) => {
            for point in &mut path {
                *point = road_plan_point(*point);
            }
            path.dedup();
            road_reservation_verdict(reservations, &path, tier, endpoint)
                != RoadReservationVerdict::Clear
        }
        _ => !super::driveway::access_path_clear(&path, &reserved),
    };
    if blocked {
        intent.gaps = vec![LinkGap {
            reason: "road crosses a protected access reservation".into(),
            a: [start.x, start.y],
            b: [intent.to.x, intent.to.y],
        }];
        intent.last_queued = 0;
        intent.pending_spans.clear();
        return Some(0);
    }
    Some(record_link_path(intent, network, queue, &ground, water_m, map_tiles, path, kind, note, reservations, endpoint))
}

#[allow(clippy::too_many_arguments)]
fn attempt_authored_driveway(
    intent: &mut CorridorLinkIntent,
    network: &CorridorNetwork,
    queue: &mut ConstructionPlanQueue,
    ground: &dyn Fn(Vec2) -> f32,
    water: &dyn Fn(IVec2) -> f32,
    map: UVec2,
    reservations: Option<&DoorApproachBook>,
    search: &mut LinkSearch,
) -> Option<u32> {
    use super::driveway::{
        access_path_clear, authored_road_attached, authored_road_candidates, road_reservation_verdict, RoadEndpoint,
        RoadReservationVerdict, DRIVEWAY_MAX_TILES,
    };
    let authored = intent.authored.as_mut().expect("authored driveway");
    // ACCESS-ROAD-WRITE: read the live reservation book, not only the queue-time snapshot, so a
    // driveway never paves another site's yard/court/approach committed after this intent opened.
    let self_site = intent.driveway_site;
    let reserved_other = |tile| reservations.and_then(|book| book.reserved_by(tile))
        .is_some_and(|owner| Some(owner) != self_site);
    let blocked = |t: IVec2| t.cmplt(IVec2::ZERO).any()
        || t.x >= map.x as i32 || t.y >= map.y as i32 || authored.blocked.contains(&t) || reserved_other(t);
    let dry = |t: IVec2| blocked(t) || water(t) >= crate::systems::water::WET_DEPTH_M;
    for (index, service) in authored.paths.iter().enumerate() {
        if !service_path_usable(service, dry, ground) {
            continue;
        }
        let from = service.waypoints[0];
        let from_tile = from.floor().as_ivec2();
        let endpoint = self_site.map_or(RoadEndpoint::Unspecified, |owner| RoadEndpoint::Driveway {
            owner,
            facing: service.facing.as_ivec2(),
        });
        let road_blocked = |tile| blocked(tile) || authored.reserved.contains(&tile)
            || (tile != from_tile && reservations.and_then(|book| book.claim_at(tile)).is_some());
        let route_ground = |p: Vec2| ground(p) + if road_blocked(p.floor().as_ivec2()) { SITE_KEEP_OUT_RISE_M } else { 0.0 };
        for to in authored_road_candidates(from, service.facing, network) {
            if from == to {
                if !authored_road_attached(from, service.facing, network) {
                    continue;
                }
                if let Some(claim) = reservations.and_then(|book| book.claim_at(from_tile)) {
                    if !matches!(&claim.claim, super::studio_entrance::AccessClaim::Connection {
                        service: super::studio_entrance::AccessService::Vehicle, facing, ..
                    } if Some(claim.owner) == self_site && *facing == service.facing.as_ivec2()) {
                        continue;
                    }
                }
                intent.from = from;
                intent.to = to;
                authored.selected = Some(index);
                intent.gaps.clear();
                return Some(0);
            }
            let route = route_ladder(from, to, intent.kind, intent.attempts, &mut |vias, kind| {
                let mut path = build_link_path(from, to, vias, kind, &route_ground, water, network, map, search).ok()?;
                for p in &mut path {
                    *p = p.floor() + Vec2::splat(0.5);
                }
                path.dedup();
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                let first = path.get(1)?;
                let CorridorToolKind::Road(tier) = kind else { return None };
                (length <= DRIVEWAY_MAX_TILES && (*first - from).dot(service.facing) > 0.0
                    && access_path_clear(&path, road_blocked)
                    && road_reservation_verdict(reservations, &path, tier, endpoint) == RoadReservationVerdict::Clear
                    && check_corridor_path(&path, kind, ground, water, network, map)
                        .iter().all(|check| check.verdict.buildable())).then_some(path)
            });
            if search.paused {
                return None;
            }
            if let Some((path, kind, note)) = route {
                intent.from = from;
                intent.to = to;
                authored.selected = Some(index);
                return Some(record_link_path(
                    intent, network, queue, ground, water, map, path, kind, note, reservations, endpoint,
                ));
            }
        }
    }
    authored.selected = None;
    intent.gaps = vec![LinkGap {
        reason: "no usable vehicle tie reaches a road".into(),
        a: intent.from.to_array(),
        b: intent.to.to_array(),
    }];
    intent.last_queued = 0;
    intent.pending_spans.clear();
    Some(0)
}

fn record_link_path(
    intent: &mut CorridorLinkIntent,
    network: &CorridorNetwork,
    queue: &mut ConstructionPlanQueue,
    ground_m: &dyn Fn(Vec2) -> f32,
    water_m: &dyn Fn(IVec2) -> f32,
    map_tiles: UVec2,
    path: Vec<Vec2>,
    kind: CorridorToolKind,
    note: Option<String>,
    reservations: Option<&DoorApproachBook>,
    endpoint: super::driveway::RoadEndpoint,
) -> u32 {
    let start = path[0];
    intent.route_note = note;
    let checks = check_corridor_path(&path, kind, ground_m, water_m, network, map_tiles);
    intent.gaps = gaps_from_checks(&checks)
        .into_iter()
        .filter(|g| g.reason != "too short")
        .collect();
    // The whole way or nothing: laying the stretches that pass and leaving out the one that does
    // not left pieces of road that lead nowhere.
    if !intent.gaps.is_empty() {
        intent.last_queued = 0;
        intent.pending_spans.clear();
        return 0;
    }
    let queued = commit_corridor_path_for(&checks, kind, queue, intent.owner_slot) as u32;
    if queued > 0 {
        if let CorridorToolKind::Road(tier) = kind {
            let group = queue.plans.last().expect("committed road group").group;
            queue.record_road_permit(group, path, tier, endpoint, reservations, false);
        }
    }
    intent.last_queued = queued;
    intent.pending_spans.clear();
    for c in checks.iter().filter(|c| c.verdict.buildable()) {
        let a = tile_xz(c.a);
        let b = tile_xz(c.b);
        intent.pending_spans.push((a.0, a.1, b.0, b.1));
    }
    // No buildable stretches and no grade/water reason → still a gap so the attempt budget moves.
    if queued == 0 && intent.gaps.is_empty() {
        intent.gaps.push(LinkGap {
            reason: "remaining stub not buildable".into(),
            a: [start.x, start.y],
            b: [intent.to.x, intent.to.y],
        });
    }
    queued
}

fn tile_xz(p: Vec2) -> (u32, u32) {
    (p.x.floor().max(0.0) as u32, p.y.floor().max(0.0) as u32)
}

/// Network tip **reachable from `from`** closest to `to` inside the link corridor band.
///
/// Must shrink the remaining gap and stay near the `from→to` axis — otherwise a parallel spur
/// (DamFlood east terrace) can sit nearer the dam in Euclidean distance and steal the tip.
fn farthest_linked_toward(
    network: &CorridorNetwork,
    from: Vec2,
    to: Vec2,
    rail: bool,
    reach: f32,
) -> Option<Vec2> {
    let mut adj: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    let key = |t: crate::strategic::BuildSiteTile| (t.x as i32, t.z as i32);
    for seg in &network.segments {
        if seg.kind.is_rail() != rail {
            continue;
        }
        let nodes: Vec<(i32, i32)> = seg.nodes.iter().copied().map(key).collect();
        for w in nodes.windows(2) {
            adj.entry(w[0]).or_default().push(w[1]);
            adj.entry(w[1]).or_default().push(w[0]);
        }
    }
    if adj.is_empty() {
        return None;
    }
    let starts: Vec<(i32, i32)> = adj
        .keys()
        .copied()
        .filter(|&(x, z)| {
            Vec2::new(x as f32 + 0.5, z as f32 + 0.5).distance(from) <= reach
        })
        .collect();
    if starts.is_empty() {
        return None;
    }
    let from_dist = from.distance(to);
    let axis = to - from;
    let axis_len2 = axis.length_squared().max(1e-4);
    // Half-width of the intent corridor (tiles): tight enough to drop the east terrace spur.
    let lateral_max = (from_dist * 0.35).clamp(8.0, 20.0);
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut q: VecDeque<(i32, i32)> = starts.into_iter().collect();
    for s in &q {
        seen.insert(*s);
    }
    let mut best: Option<(f32, Vec2)> = None;
    while let Some(n) = q.pop_front() {
        let p = Vec2::new(n.0 as f32 + 0.5, n.1 as f32 + 0.5);
        let d = p.distance(to);
        if d + 0.75 < from_dist {
            let t = ((p - from).dot(axis) / axis_len2).clamp(0.0, 1.0);
            let on_axis = from + axis * t;
            let lateral = p.distance(on_axis);
            if lateral <= lateral_max && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, p));
            }
        }
        for &m in adj.get(&n).into_iter().flatten() {
            if seen.insert(m) {
                q.push_back(m);
            }
        }
    }
    best.map(|(_, p)| p)
}

fn pending_spans_outstanding(intent: &CorridorLinkIntent, network: &CorridorNetwork) -> bool {
    if intent.pending_spans.is_empty() {
        return false;
    }
    intent.pending_spans.iter().any(|&(ax, az, bx, bz)| {
        !network.segments.iter().any(|seg| {
            if seg.kind.is_rail() != intent.kind.is_rail() {
                return false;
            }
            let h = seg.head();
            let t = seg.tail();
            (h.x == ax && h.z == az && t.x == bx && t.z == bz)
                || (h.x == bx && h.z == bz && t.x == ax && t.z == az)
        })
    })
}

fn refresh_intent_connection(intent: &mut CorridorLinkIntent, network: &CorridorNetwork, bridges: Option<&BridgeBook>) {
    let authored_contact = intent.authored.as_ref().is_none_or(|a| {
        a.selected.and_then(|index| a.paths.get(index)).is_some_and(|path| {
            super::driveway::authored_road_attached(intent.from, path.facing, network)
        })
            && super::driveway::road_junctions(network).any(|p| p == intent.to)
    });
    let linked = authored_contact && corridor_ends_linked(
        network,
        intent.from,
        intent.to,
        intent.kind.is_rail(),
        intent.reach_tiles,
    );
    let bridge_ok = intent.segment_ids.iter().all(|&id| {
        bridges
            .map(|b| {
                b.bridges
                    .iter()
                    .filter(|br| br.segment_id == id)
                    .all(|br| !br.closed())
            })
            .unwrap_or(true)
    });
    intent.connected = linked && bridge_ok;
    if intent.connected {
        intent.phase = LinkPhase::Connected;
        intent.gaps.clear();
    } else if intent.phase == LinkPhase::Connected {
        intent.phase = LinkPhase::Open;
        if intent.gaps.is_empty() {
            intent.gaps.push(LinkGap {
                reason: "link lost — rebuild".into(),
                a: [intent.from.x, intent.from.y],
                b: [intent.to.x, intent.to.y],
            });
        }
    } else if pending_spans_outstanding(intent, network) {
        // Works in flight — stay Building; never fail while construction can still close the link.
        intent.phase = LinkPhase::Building;
    } else if intent.last_queued > 0 && intent.gaps.is_empty() && !intent.connected {
        // Pending absorbed but ends still open (gap / flood loss) — keep retrying.
        intent.phase = LinkPhase::Open;
    } else if intent.attempts >= intent.max_attempts && !intent.connected {
        intent.phase = LinkPhase::Failed;
    } else if intent.phase != LinkPhase::Failed && intent.phase != LinkPhase::Abandoned {
        intent.phase = LinkPhase::Open;
    }
}

fn bind_pending_segments(intent: &mut CorridorLinkIntent, network: &CorridorNetwork) {
    let mut still = Vec::new();
    for &(ax, az, bx, bz) in &intent.pending_spans {
        let mut landed = false;
        for seg in &network.segments {
            if seg.kind.is_rail() != intent.kind.is_rail() {
                continue;
            }
            let h = seg.head();
            let t = seg.tail();
            let match_fwd = h.x == ax && h.z == az && t.x == bx && t.z == bz;
            let match_back = h.x == bx && h.z == bz && t.x == ax && t.z == az;
            if match_fwd || match_back {
                landed = true;
                if !intent.segment_ids.contains(&seg.id) {
                    intent.segment_ids.push(seg.id);
                }
            }
        }
        if !landed {
            still.push((ax, az, bx, bz));
        }
    }
    intent.pending_spans = still;
}

/// Enqueue a new intent (dedupe same owner/kind/ends).
pub fn enqueue_link_request(book: &mut CorridorLinkBook, req: CorridorLinkRequest) -> u64 {
    let hit = book.intents.iter().position(|i| {
        i.authored.is_none() && i.owner_slot == req.owner_slot
            && i.kind == req.kind
            && i.from.distance(req.from) < 1.0
            && i.to.distance(req.to) < 1.0
            && i.phase != LinkPhase::Abandoned
    });
    if let Some(i) = hit {
        {
            let existing = &mut book.intents[i];
            if existing.phase == LinkPhase::Failed || existing.phase == LinkPhase::Connected {
                existing.phase = LinkPhase::Open;
                existing.attempts = 0;
                existing.gaps.clear();
                book.bump();
            }
        }
        return book.intents[i].id;
    }
    let id = book.next_id;
    book.next_id = book.next_id.wrapping_add(1);
    book.intents.push(CorridorLinkIntent {
        id,
        owner_slot: req.owner_slot,
        kind: req.kind,
        from: req.from,
        to: req.to,
        phase: LinkPhase::Open,
        gaps: Vec::new(),
        attempts: 0,
        max_attempts: LINK_MAX_ATTEMPTS,
        last_queued: 0,
        connected: false,
        segment_ids: Vec::new(),
        pending_spans: Vec::new(),
        pending_stalls: 0,
        reach_tiles: LINK_END_REACH_TILES,
        driveway_site: None,
        driveway_box: None,
        painted_approaches: Vec::new(),
        authored: None,
        route_note: None,
    });
    book.bump();
    id
}

/// Enqueue a building's driveway (one per site; a repeat request re-opens a failed one, and moves
/// it to a much nearer road).
pub fn enqueue_driveway(
    book: &mut CorridorLinkBook,
    owner_slot: u8,
    site_id: u64,
    footprint: (Vec2, Vec2),
    kind: LinkKind,
    from: Vec2,
    to: Vec2,
    painted_approaches: Vec<Vec2>,
) -> u64 {
    if let Some(existing) = book.intents.iter_mut().find(|i| i.driveway_site == Some(site_id)) {
        // A road laid since the request may be much nearer: move the driveway to it when the old
        // one is not built yet, or when the new one is under half as long (the far one stays a
        // road). A yard asked before the road beside it existed kept a 39-tile request south.
        // The site end moved (a yard re-sited or grown): the driveway always follows it.
        let site_moved = existing.from.distance(from) > 1.0;
        let moved = existing.to.distance(to) > 1.0;
        let shorter = from.distance(to) < 0.5 * existing.from.distance(existing.to);
        let before = existing.clone();
        if site_moved || (moved && (existing.phase != LinkPhase::Connected || shorter)) {
            existing.from = from;
            existing.to = to;
            existing.kind = kind;
            existing.driveway_box = Some(footprint);
            existing.painted_approaches = painted_approaches.clone();
            existing.phase = LinkPhase::Open;
            existing.connected = false;
            existing.attempts = 0;
            existing.gaps.clear();
            existing.pending_spans.clear();
            existing.pending_stalls = 0;
            existing.last_queued = 0;
            existing.route_note = None;
            let old = std::mem::take(&mut existing.segment_ids);
            book.replaced.extend(old.into_iter().map(|segment| (site_id, segment)));
        } else if existing.phase == LinkPhase::Failed {
            existing.phase = LinkPhase::Open;
            existing.attempts = 0;
            existing.gaps.clear();
        }
        let id = existing.id;
        if *existing != before {
            book.bump();
        }
        return id;
    }
    let id = enqueue_link_request(book, CorridorLinkRequest { owner_slot, kind, from, to });
    if let Some(i) = book.intents.iter_mut().find(|i| i.id == id) {
        i.reach_tiles = DRIVEWAY_END_REACH_TILES;
        i.driveway_site = Some(site_id);
        i.driveway_box = Some(footprint);
        i.painted_approaches = painted_approaches;
    }
    book.bump();
    id
}

/// Passes a dropped driveway's queued stretches are waited for.
const DROPPED_LANDING_PASSES: u16 = 120;

/// Forget the driveway of a removed site. Its road goes in [`rearm_corridor_links_on_loss_system`].
fn drop_driveway(book: &mut CorridorLinkBook, site_id: u64) {
    if let Some(k) = book.intents.iter().position(|i| i.driveway_site == Some(site_id)) {
        let gone = book.intents.remove(k);
        book.dropped.push((gone, 0));
        book.bump();
    }
}

/// Hand the lines of dropped driveways over to [`take_up_replaced_driveways`] as they land.
fn release_dropped_driveways(book: &mut CorridorLinkBook, network: &CorridorNetwork) {
    for (mut gone, passes) in std::mem::take(&mut book.dropped) {
        bind_pending_segments(&mut gone, network);
        let site = gone.driveway_site.unwrap_or_default();
        book.replaced.extend(gone.segment_ids.drain(..).map(|segment| (site, segment)));
        if !gone.pending_spans.is_empty() && passes < DROPPED_LANDING_PASSES {
            book.dropped.push((gone, passes + 1));
        }
    }
}

/// Re-open every unfinished intent of `owner_slot` and force a retry pass next tick.
pub fn retry_owner_links(book: &mut CorridorLinkBook, owner_slot: u8) {
    let mut changed = false;
    for intent in book.intents.iter_mut().filter(|i| {
        i.owner_slot == owner_slot
            && matches!(i.phase, LinkPhase::Open | LinkPhase::Failed | LinkPhase::Building)
    }) {
        changed |= intent.phase != LinkPhase::Open || intent.attempts != 0;
        intent.phase = LinkPhase::Open;
        intent.attempts = 0;
    }
    book.last_retry_step = 0;
    if changed {
        book.bump();
    }
}

/// Apply one queued command (owner side).
pub fn apply_link_command(book: &mut CorridorLinkBook, cmd: CorridorLinkCommand) {
    match cmd {
        CorridorLinkCommand::Retry { owner_slot } => retry_owner_links(book, owner_slot),
        CorridorLinkCommand::DropDriveway { site_id } => drop_driveway(book, site_id),
        CorridorLinkCommand::NotePlacementGaps { owner_slot, kind, from, to, checks, queued } => {
            note_placement_gaps(book, owner_slot, kind, from, to, &checks, queued);
        }
        CorridorLinkCommand::Driveway { owner_slot, site_id, footprint, kind, from, to, painted_approaches } => {
            enqueue_driveway(book, owner_slot, site_id, footprint, kind, from, to, painted_approaches);
        }
        CorridorLinkCommand::AuthoredDriveway { owner_slot, site_id, footprint, paths, blocked, reserved } => {
            let data = AuthoredDriveway { paths, blocked, reserved, selected: None };
            if let Some(intent) = book.intents.iter_mut().find(|i| i.driveway_site == Some(site_id)) {
                if intent.authored.as_ref().is_some_and(|old| old.paths == data.paths && old.blocked == data.blocked && old.reserved == data.reserved) {
                    return;
                }
                intent.authored = Some(data);
                intent.reach_tiles = 0.0;
                intent.phase = LinkPhase::Open;
                intent.attempts = 0;
                intent.pending_spans.clear();
                intent.last_queued = 0;
                intent.connected = false;
                intent.gaps.clear();
                book.bump();
                return;
            }
            let from = data.paths.first().map_or(footprint.0, |path| path.waypoints[0]);
            let id = enqueue_driveway(book, owner_slot, site_id, footprint, LinkKind::Road(super::driveway::DRIVEWAY_TIER), from, from, Vec::new());
            if let Some(intent) = book.intents.iter_mut().find(|i| i.id == id) {
                intent.authored = Some(data);
                intent.reach_tiles = 0.0;
                book.bump();
            }
        }
    }
}


/// Record gaps from a freehand finish (player line tool) as an intent when anything was blocked.
pub fn note_placement_gaps(
    book: &mut CorridorLinkBook,
    owner_slot: u8,
    kind: LinkKind,
    from: Vec2,
    to: Vec2,
    checks: &[StretchCheck],
    queued: u32,
) {
    // Degenerate duplicate samples ("too short") are not real grade/water gaps — don't open a
    // doomed intent that burns retries on collapsed end points.
    let gaps: Vec<LinkGap> = gaps_from_checks(checks)
        .into_iter()
        .filter(|g| g.reason != "too short")
        .collect();
    // Success with no real gaps: do not open a watch intent here. Continuous links are
    // owned by LinkCorridor / CorridorLinkRequest; PlaceCorridor success used to register
    // first→last watches that then Failed with ghost "too short" / no-assist noise.
    if gaps.is_empty() {
        let _ = (from, to, queued);
        return;
    }
    let id = enqueue_link_request(
        book,
        CorridorLinkRequest {
            owner_slot,
            kind,
            from,
            to,
        },
    );
    let mut changed = false;
    if let Some(i) = book.intents.iter_mut().find(|i| i.id == id) {
        let before = i.clone();
        i.gaps = gaps;
        i.last_queued = queued;
        i.phase = if queued > 0 {
            LinkPhase::Building
        } else {
            LinkPhase::Open
        };
        for c in checks.iter().filter(|c| c.verdict.buildable()) {
            let a = tile_xz(c.a);
            let b = tile_xz(c.b);
            i.pending_spans.push((a.0, a.1, b.0, b.1));
        }
        changed = *i != before;
    }
    if changed {
        book.bump();
    }
}

pub fn drain_corridor_link_requests_system(
    mut book: ResMut<CorridorLinkBook>,
    mut requests: MessageReader<CorridorLinkRequest>,
    mut commands: MessageReader<CorridorLinkCommand>,
) {
    // Marked changed only when a request really changed the book (the revision moved).
    let inner = book.bypass_change_detection();
    let before = inner.revision;
    for req in requests.read() {
        enqueue_link_request(inner, req.clone());
    }
    for cmd in commands.read() {
        apply_link_command(inner, cmd.clone());
    }
    if inner.revision != before {
        book.set_changed();
    }
}

/// Height (m) a link route sees another site's box raised by: a wall no grade, cut or bridge
/// takes (a deep-water mark would still float a pontoon over it), so the route goes round.
const SITE_KEEP_OUT_RISE_M: f32 = 1.0e3;

/// Margin (tiles) round each kept-out box: the path check samples every half tile, so a stretch
/// can clip a thin corner of the wall unseen; the margin takes the clip, the site stays clear.
const SITE_KEEP_OUT_MARGIN_TILES: f32 = 1.0;

/// Whether `p` (tile units) lies in the box `[lo, hi]` (tile edges).
fn in_box((lo, hi): (Vec2, Vec2), p: Vec2) -> bool {
    p.cmpge(lo).all() && p.cmple(hi).all()
}

/// What a link reads from the bridges: which lines have a closed one. The bridge book itself is
/// marked changed every frame.
fn closed_bridges(bridges: Option<&BridgeBook>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    for bridge in bridges.into_iter().flat_map(|b| &b.bridges).filter(|b| b.closed()) {
        bridge.segment_id.hash(&mut hash);
    }
    hash.finish()
}

/// Construction reads the link tick consults. Grouped so the tick system stays within the
/// ≤ 8 param rule while it reads the live reservation book (ACCESS-ROAD-WRITE).
#[derive(SystemParam)]
pub struct CorridorLinkTickReads<'w> {
    pub network: Res<'w, CorridorNetwork>,
    pub bridges: Option<Res<'w, BridgeBook>>,
    pub reservations: Option<Res<'w, DoorApproachBook>>,
}

pub fn tick_corridor_link_intents_system(
    mut book: ResMut<CorridorLinkBook>,
    mut queue: ResMut<ConstructionPlanQueue>,
    reads: CorridorLinkTickReads,
    clock: Option<Res<SimStepClock>>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    water: WaterTileProbe,
    mut seen: Local<Option<(u64, u64, u64)>>,
    mut turns: Local<LinkTurns>,
) {
    let CorridorLinkTickReads { network, bridges, reservations } = reads;
    let step = clock.as_ref().map_or(0, |c| c.steps);
    let (Some(params),) = (params,) else {
        return;
    };
    if !live_height_grid_ready(heights.as_deref()) || !water.ready() {
        return;
    }
    let bridges = bridges.as_deref();
    let reservations = reservations.as_deref();
    // Connections and segment binding depend only on the roads, closed bridges and the book itself.
    // A pass that changes the book moves its revision, so the next frame looks once more.
    let inputs = (network.revision, book.revision, closed_bridges(bridges));
    if seen.replace(inputs) != Some(inputs) || book.is_added() {
        let inner = book.bypass_change_detection();
        let before = inner.intents.clone();
        for intent in &mut inner.intents {
            bind_pending_segments(intent, &network);
            refresh_intent_connection(intent, &network, bridges);
        }
        if inner.intents != before {
            book.bump();
        }
    }

    // Ground, water and reservations are read for a link's retry only. Links take turns, and one
    // link's searches are spread over passes: all of them at once froze play.
    if step >= book.last_retry_step.saturating_add(LINK_RETRY_EVERY_STEPS) || book.last_retry_step == 0 {
        book.bypass_change_detection().last_retry_step = step;
        for i in book.intents.iter().filter(|i| i.phase.needs_work() && !i.connected) {
            if !turns.waiting.contains(&i.id) {
                turns.waiting.push_back(i.id);
            }
        }
    }
    // A new link, or one moved to new ends, takes its turn now: a yard's trucks set off long
    // before the next retry step, and until its driveway is laid they cut over the grass.
    for i in book.intents.iter().filter(|i| i.phase == LinkPhase::Open && !i.connected) {
        let ends = (i.from, i.to);
        if turns.asked.insert(i.id, ends) != Some(ends) && !turns.waiting.contains(&i.id) {
            turns.waiting.push_back(i.id);
        }
    }
    let turns = &mut *turns;
    let Some(next) = turns.waiting.pop_front() else {
        return;
    };
    if turns.searching.replace(next) != Some(next) {
        turns.search = LinkSearch::default();
    }
    turns.search.begin_pass(LINK_SEARCHES_PER_PASS);
    let mut unfinished = false;

    let grid = heights.as_deref();
    let ground = |p: Vec2| sample_height_norm(p.x, p.y, params.as_ref(), grid) * params.elevation_range_m;
    let map = UVec2::new(params.width, params.height);
    // Every site with a driveway (truck yards, buildings) is ground a new road goes round, never
    // across: a road laid through a yard put the lot under the road and sent the yard elsewhere,
    // leaving its first driveway as a road to nowhere.
    let boxes: Vec<(Vec2, Vec2)> = book.intents.iter().filter_map(|i| i.driveway_box).collect();
    let margin = Vec2::splat(SITE_KEEP_OUT_MARGIN_TILES);

    let inner = book.bypass_change_detection();
    let before = inner.intents.clone();
    for intent in inner.intents.iter_mut().filter(|i| i.id == next) {
        if !intent.phase.needs_work() || intent.connected {
            continue;
        }
        let keep_out: Vec<(Vec2, Vec2)> = boxes
            .iter()
            .copied()
            .filter(|b| Some(*b) != intent.driveway_box && !in_box(*b, intent.from) && !in_box(*b, intent.to))
            .map(|(lo, hi)| (lo - margin, hi + margin))
            .collect();
        let wet = |t: IVec2| water.depth_m(t);
        let ground = |p: Vec2| {
            let h = ground(p);
            if keep_out.iter().any(|b| in_box(*b, p)) { h + SITE_KEEP_OUT_RISE_M } else { h }
        };
        // Wait for previously queued stretches to land before another assist — but escape if
        // pending tiles never appear in the network (coord mismatch / cancelled works).
        if pending_spans_outstanding(intent, &network) {
            intent.pending_stalls = intent.pending_stalls.saturating_add(1);
            if intent.pending_stalls < 4 {
                continue;
            }
            intent.pending_spans.clear();
            intent.pending_stalls = 0;
        } else {
            intent.pending_stalls = 0;
        }
        if intent.attempts >= intent.max_attempts {
            // Only fail when there is nothing left building toward the ends.
            if intent.gaps.is_empty() && intent.last_queued > 0 {
                intent.phase = LinkPhase::Building;
            } else {
                intent.phase = LinkPhase::Failed;
            }
            continue;
        }
        let done = attempt_link_pass(intent, &network, &mut queue, &ground, &wet, map, reservations, &mut turns.search);
        if done.is_none() {
            unfinished = true;
            continue;
        }
        // Count an attempt only when gaps remain (blocked / no route). A fully legal queue
        // (or near-goal wait) must not race the attempt cap while works are still building.
        if !intent.gaps.is_empty() {
            intent.attempts = intent.attempts.saturating_add(1);
        }
        bind_pending_segments(intent, &network);
        refresh_intent_connection(intent, &network, bridges);
        // Ends the search itself moved wait for the retry step like any other try.
        turns.asked.insert(intent.id, (intent.from, intent.to));
    }
    if unfinished {
        turns.waiting.push_front(next);
    } else {
        turns.searching = None;
    }
    if inner.intents != before {
        book.bump();
    }
}

/// Take up the old driveway of every site whose new one is laid, from its loose end inward (a site
/// still joined only through the old one keeps it), and of every site that is gone. A piece
/// other roads or links use by now stays a road.
fn take_up_replaced_driveways(book: &mut CorridorLinkBook, network: &mut CorridorNetwork) -> bool {
    let laid = |ids: &[u32]| !ids.is_empty() && ids.iter().all(|id| network.segment(*id).is_some());
    let standing = |site: u64| {
        book.intents.iter().find(|i| i.driveway_site == Some(site)).is_none_or(|i| i.connected && laid(&i.segment_ids))
    };
    let (mut ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut book.replaced).into_iter().partition(|(site, _)| standing(*site));
    ready.retain(|(_, id)| !book.intents.iter().any(|i| i.segment_ids.contains(id)));
    book.replaced = waiting;
    let mut any = false;
    while let Some(k) = ready.iter().position(|(_, id)| network.remove_spur(*id)) {
        ready.swap_remove(k);
        any = true;
    }
    any
}

/// L3: connected intents whose path broke re-open for rebuild/detour; replaced driveways go.
pub fn rearm_corridor_links_on_loss_system(
    mut book: ResMut<CorridorLinkBook>,
    mut network: ResMut<CorridorNetwork>,
    bridges: Option<Res<BridgeBook>>,
    mut seen: Local<Option<(u64, u64)>>,
) {
    if !book.dropped.is_empty() {
        release_dropped_driveways(book.bypass_change_detection(), &network);
    }
    if !book.replaced.is_empty() {
        let inner = book.bypass_change_detection();
        let waiting = inner.replaced.len();
        take_up_replaced_driveways(inner, network.bypass_change_detection()).then(|| network.set_changed());
        if inner.replaced.len() != waiting {
            book.bump();
        }
    }
    let bridges = bridges.as_deref();
    let inputs = (network.revision, closed_bridges(bridges));
    let last = seen.replace(inputs);
    if last == Some(inputs) {
        return;
    }
    let roads_moved = last.is_none_or(|(revision, _)| revision != network.revision);
    let inner = book.bypass_change_detection();
    let before = inner.intents.clone();
    for intent in &mut inner.intents {
        let was = intent.phase;
        if roads_moved && intent.authored.is_some() && was == LinkPhase::Failed {
            intent.phase = LinkPhase::Open;
            intent.attempts = 0;
        }
        // Drop segment ids that no longer exist.
        intent.segment_ids.retain(|id| network.segment(*id).is_some());
        refresh_intent_connection(intent, &network, bridges);
        if was == LinkPhase::Connected && intent.phase == LinkPhase::Open {
            intent.attempts = intent.attempts.min(intent.max_attempts.saturating_sub(2));
        }
    }
    if inner.intents != before {
        book.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::corridor_tool::StretchCheck;

    fn blocked(a: Vec2, b: Vec2, why: &str) -> StretchCheck {
        StretchCheck {
            a,
            b,
            length_m: a.distance(b) * 16.0,
            verdict: StretchVerdict::Blocked(why.into()),
            bridge: None,
        }
    }

    fn ok_stretch(a: Vec2, b: Vec2) -> StretchCheck {
        StretchCheck {
            a,
            b,
            length_m: a.distance(b) * 16.0,
            verdict: StretchVerdict::Ok,
            bridge: None,
        }
    }

    #[test]
    fn gaps_from_partial_path_lists_blocked_only() {
        let checks = vec![
            ok_stretch(Vec2::new(0.5, 0.5), Vec2::new(4.5, 0.5)),
            blocked(Vec2::new(4.5, 0.5), Vec2::new(8.5, 8.5), "climb 40%: add a bend"),
        ];
        let g = gaps_from_checks(&checks);
        assert_eq!(g.len(), 1);
        assert!(g[0].reason.contains("climb"));
    }

    #[test]
    fn empty_network_is_not_linked_across_distance() {
        let net = CorridorNetwork::default();
        assert!(!corridor_ends_linked(
            &net,
            Vec2::new(0.5, 0.5),
            Vec2::new(40.5, 0.5),
            false,
            LINK_END_REACH_TILES
        ));
    }

    #[test]
    fn enqueue_dedupes_and_reopens_failed() {
        let mut book = CorridorLinkBook::default();
        let req = CorridorLinkRequest {
            owner_slot: 0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: Vec2::new(1.0, 1.0),
            to: Vec2::new(10.0, 10.0),
        };
        let a = enqueue_link_request(&mut book, req.clone());
        let b = enqueue_link_request(&mut book, req.clone());
        assert_eq!(a, b);
        assert_eq!(book.intents.len(), 1);
        book.intents[0].phase = LinkPhase::Failed;
        enqueue_link_request(&mut book, req);
        assert_eq!(book.intents[0].phase, LinkPhase::Open);
        assert_eq!(book.intents[0].attempts, 0);
    }

    #[test]
    fn note_placement_gaps_opens_intent_when_blocked() {
        let mut book = CorridorLinkBook::default();
        let checks = vec![blocked(
            Vec2::new(140.5, 168.5),
            Vec2::new(160.5, 160.5),
            "climb 17%: add a bend",
        )];
        note_placement_gaps(
            &mut book,
            0,
            LinkKind::Road(RoadTier::Gravel),
            Vec2::new(140.5, 168.5),
            Vec2::new(160.5, 160.5),
            &checks,
            0,
        );
        assert_eq!(book.intents.len(), 1);
        assert_eq!(book.intents[0].phase, LinkPhase::Open);
        assert_eq!(book.intents[0].gaps.len(), 1);
    }

    #[test]
    fn note_placement_gaps_ignores_too_short_ghosts() {
        let mut book = CorridorLinkBook::default();
        note_placement_gaps(
            &mut book,
            0,
            LinkKind::Road(RoadTier::Gravel),
            Vec2::new(140.5, 168.5),
            Vec2::new(188.5, 172.5),
            &[blocked(Vec2::new(188.5, 172.5), Vec2::new(188.5, 172.5), "too short")],
            0,
        );
        assert!(book.intents.is_empty(), "too-short-only must not open an intent");
    }

    #[test]
    fn refresh_stays_building_while_pending_spans_outstanding() {
        let mut intent = CorridorLinkIntent {
            id: 1,
            owner_slot: 0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: Vec2::new(140.5, 168.5),
            to: Vec2::new(160.5, 160.5),
            phase: LinkPhase::Building,
            gaps: Vec::new(),
            attempts: 10,
            max_attempts: 10,
            last_queued: 3,
            connected: false,
            segment_ids: Vec::new(),
            pending_spans: vec![(140, 168, 150, 164)],
            pending_stalls: 0,
            reach_tiles: LINK_END_REACH_TILES,
            driveway_site: None,
            driveway_box: None,
            painted_approaches: Vec::new(),
            authored: None,
            route_note: None,
        };
        refresh_intent_connection(&mut intent, &CorridorNetwork::default(), None);
        assert_eq!(intent.phase, LinkPhase::Building, "must not fail while works pending");
    }

    #[test]
    fn tip_prefers_closest_to_goal_over_parallel_east_spur() {
        use crate::construction::corridor_network::CorridorKind;
        use crate::strategic::BuildSiteTile;
        let mut net = CorridorNetwork::default();
        let hq = BuildSiteTile { x: 140, z: 168 };
        let approach = BuildSiteTile { x: 150, z: 164 };
        let east = BuildSiteTile { x: 188, z: 172 };
        let gravel = CorridorKind::Road {
            tier: RoadTier::Gravel,
            lanes: 1,
        };
        net.add_segment(gravel.clone(), hq, approach)
            .expect("approach");
        net.add_segment(gravel, hq, east).expect("east terrace");
        let from = Vec2::new(140.5, 168.5);
        let to = Vec2::new(160.5, 160.5);
        let tip = farthest_linked_toward(&net, from, to, false, LINK_END_REACH_TILES).expect("tip");
        assert!(
            tip.distance(Vec2::new(150.5, 164.5)) < 3.0,
            "tip must sit on the dam approach, not the east spur (tip={tip})"
        );
        assert!(
            tip.distance(to) < from.distance(to),
            "tip must shrink the remaining gap"
        );
    }

    #[test]
    fn lower_tiers_skip_same_spec_duplicates() {
        assert_eq!(lower_tier_fallbacks(RoadTier::Gravel), vec![RoadTier::Dirt]);
        assert_eq!(lower_tier_fallbacks(RoadTier::Paved), vec![RoadTier::Gravel, RoadTier::Dirt]);
        assert!(lower_tier_fallbacks(RoadTier::Dirt).is_empty(), "Track = Dirt spec");
        assert!(lower_tier_fallbacks(RoadTier::Track).is_empty());
    }

    #[test]
    fn ladder_falls_back_to_a_lower_tier_before_giving_up() {
        let (from, to) = (Vec2::new(10.5, 10.5), Vec2::new(40.5, 10.5));
        let mut tried = Vec::new();
        let got = route_ladder(from, to, LinkKind::Road(RoadTier::Gravel), 1, &mut |vias, k| {
            tried.push((vias.len(), k));
            (k == CorridorToolKind::Road(RoadTier::Dirt)).then(|| vec![from, to])
        });
        let (_, kind, note) = got.expect("dirt route");
        assert_eq!(kind, CorridorToolKind::Road(RoadTier::Dirt));
        assert_eq!(note.as_deref(), Some(RoadTier::Dirt.label()));
        assert_eq!(tried[0], (0, CorridorToolKind::Road(RoadTier::Gravel)), "own tier first");
    }

    #[test]
    fn a_link_road_goes_round_another_site_not_across_it() {
        let mut book = CorridorLinkBook::default();
        enqueue_link_request(
            &mut book,
            CorridorLinkRequest { owner_slot: 0, kind: LinkKind::Road(RoadTier::Gravel), from: Vec2::new(5.5, 40.5), to: Vec2::new(60.5, 40.5) },
        );
        // A yard straight across the line, seen as the keep-out wall the link system raises.
        let yard = (Vec2::new(28.0, 34.0), Vec2::new(36.0, 47.0));
        let m = Vec2::splat(SITE_KEEP_OUT_MARGIN_TILES);
        let wall = (yard.0 - m, yard.1 + m);
        let ground = |p: Vec2| if in_box(wall, p) { 100.0 + SITE_KEEP_OUT_RISE_M } else { 100.0 };
        let net = CorridorNetwork::default();
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &ground, &|_| 0.0, UVec2::new(128, 128));
        assert!(n > 0, "a way round exists: {:?}", book.intents[0].gaps);
        for &(ax, az, bx, bz) in &book.intents[0].pending_spans {
            let (a, b) = (Vec2::new(ax as f32 + 0.5, az as f32 + 0.5), Vec2::new(bx as f32 + 0.5, bz as f32 + 0.5));
            for k in 0..=40 {
                let p = a.lerp(b, k as f32 / 40.0);
                assert!(!in_box(yard, p), "span {a}..{b} crosses the yard at {p}");
            }
        }
    }

    /// A road from (10,40) to (100,40) with a spur north to `spur_z`; the goal is at (100,80).
    fn spur_net(spur_z: u32) -> CorridorNetwork {
        use crate::construction::corridor_network::CorridorKind;
        use crate::strategic::BuildSiteTile as T;
        let mut net = CorridorNetwork::default();
        let road = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        net.add_segment(road.clone(), T { x: 10, z: 40 }, T { x: 40, z: 40 });
        net.add_segment(road, T { x: 40, z: 40 }, T { x: 40, z: spur_z });
        net
    }

    fn link_to(from: Vec2, to: Vec2) -> CorridorLinkBook {
        let mut book = CorridorLinkBook::default();
        enqueue_link_request(
            &mut book,
            CorridorLinkRequest { owner_slot: 0, kind: LinkKind::Road(RoadTier::Gravel), from, to },
        );
        book
    }

    /// A driveway planned again elsewhere left its old road behind as a stub beside the yard.
    #[test]
    fn a_replaced_driveway_is_taken_up_once_the_new_one_stands() {
        use crate::construction::corridor_network::CorridorKind;
        use crate::strategic::BuildSiteTile as T;
        let gravel = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let mut net = CorridorNetwork::default();
        let main = net.add_segment(gravel.clone(), T { x: 10, z: 40 }, T { x: 60, z: 40 }).unwrap();
        let old = net.add_segment(gravel.clone(), T { x: 20, z: 30 }, T { x: 20, z: 40 }).unwrap();
        let mut book = CorridorLinkBook::default();
        let at = |x: f32, z: f32| Vec2::new(x, z);
        let ask = |book: &mut CorridorLinkBook, x: f32| {
            let yard = (at(x - 1.0, 28.0), at(x + 1.0, 31.0));
            enqueue_driveway(book, 0, 7, yard, LinkKind::Road(RoadTier::Gravel), at(x, 30.5), at(x, 40.5), Vec::new());
        };
        ask(&mut book, 20.5);
        book.intents[0].segment_ids = vec![old];
        book.intents[0].connected = true;
        ask(&mut book, 40.5);
        assert!(!take_up_replaced_driveways(&mut book, &mut net), "the old way in serves until then");
        book.intents[0].connected = true;
        assert!(!take_up_replaced_driveways(&mut book, &mut net), "joined only through the old one");
        let new = net.add_segment(gravel.clone(), T { x: 40, z: 30 }, T { x: 40, z: 40 }).unwrap();
        book.intents[0].segment_ids = vec![new];
        book.intents[0].connected = true;
        assert!(take_up_replaced_driveways(&mut book, &mut net));
        assert!(net.segment(old).is_none() && net.segment(new).is_some() && net.segment(main).is_some());
        assert!(net.graph_is_stale(), "trucks are told");
        // A road that others go on from stays.
        let used = net.add_segment(gravel.clone(), T { x: 50, z: 30 }, T { x: 50, z: 40 }).unwrap();
        net.add_segment(gravel, T { x: 50, z: 30 }, T { x: 58, z: 30 }).unwrap();
        book.replaced.push((7, used));
        assert!(!take_up_replaced_driveways(&mut book, &mut net) && net.segment(used).is_some());
    }

    #[test]
    fn a_road_with_one_stretch_refused_is_not_laid_at_all() {
        let mut book = link_to(Vec2::new(10.5, 40.5), Vec2::new(50.5, 40.5));
        let path = vec![Vec2::new(10.5, 40.5), Vec2::new(30.5, 40.5), Vec2::new(50.5, 40.5)];
        let cliff = |p: Vec2| if p.x > 38.0 { 400.0 } else { 100.0 };
        let mut queue = ConstructionPlanQueue::default();
        let mut lay = |ground: &dyn Fn(Vec2) -> f32| {
            let n = record_link_path(
                &mut book.intents[0], &CorridorNetwork::default(), &mut queue, ground, &|_| 0.0, UVec2::new(128, 128),
                path.clone(), CorridorToolKind::Road(RoadTier::Gravel), None, None,
                super::super::driveway::RoadEndpoint::Unspecified,
            );
            (n, queue.plans.len(), book.intents[0].gaps.is_empty())
        };
        assert_eq!(lay(&cliff), (0, 0, false), "nothing built, and it says why");
        assert!(lay(&|_| 100.0).0 > 0, "the same road on level ground is laid");
    }

    #[test]
    fn a_failed_link_succeeds_from_a_second_network_point() {
        let net = spur_net(80);
        let mut book = link_to(Vec2::new(10.5, 40.5), Vec2::new(100.5, 80.5));
        // A cliff across every row south of z = 70: only the spur's far end gets round it.
        let cliff = |p: Vec2| if p.x > 60.0 && p.x < 70.0 && p.y < 70.0 { 500.0 } else { 100.0 };
        let mut queue = ConstructionPlanQueue::default();
        // Wall the own start in so the ladder from it cannot detour.
        let ground = |p: Vec2| if p.distance(Vec2::new(10.5, 40.5)) > 3.0 && p.x < 19.0 && p.x > 3.0 { 500.0 } else { cliff(p) };
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &ground, &|_| 0.0, UVec2::new(128, 128));
        assert!(n > 0, "{:?}", book.intents[0].gaps);
        assert_eq!(book.intents[0].from, Vec2::new(10.5, 40.5), "the asked ends are kept");
    }

    #[test]
    fn a_link_with_no_way_names_the_obstacle_for_every_point_tried() {
        let net = spur_net(80);
        let goal = Vec2::new(100.5, 80.5);
        let mut book = link_to(Vec2::new(10.5, 40.5), goal);
        let mesa = |p: Vec2| if p.distance(goal) < 8.0 { 500.0 } else { 100.0 };
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit(&mut book.intents[0], &net, &mut queue, &mesa, &|_| 0.0, UVec2::new(128, 128));
        assert_eq!(n, 0);
        let gaps = &book.intents[0].gaps;
        assert!(gaps.len() > 1, "{gaps:?}");
        assert!(gaps.iter().all(|g| g.reason.contains("slope too steep")), "{gaps:?}");
    }

    #[test]
    fn alternative_points_are_bounded_distinct_and_in_order() {
        let net = spur_net(80);
        let book = link_to(Vec2::new(10.5, 40.5), Vec2::new(100.5, 80.5));
        let got = alternative_points(&net, &book.intents[0], Vec2::new(10.5, 40.5));
        assert!(!got.is_empty() && got.len() <= LINK_ALT_POINTS, "{got:?}");
        assert_eq!(got[0].0, Vec2::new(40.5, 80.5), "nearest the goal first");
        for (i, a) in got.iter().enumerate() {
            assert!(got[i + 1..].iter().all(|b| a.0.distance(b.0) >= LINK_ALT_SPACING_TILES));
        }
        assert_eq!(got, alternative_points(&net, &book.intents[0], Vec2::new(10.5, 40.5)));
    }

    #[test]
    fn ladder_tries_a_switchback_last() {
        let (from, to) = (Vec2::new(10.5, 10.5), Vec2::new(40.5, 10.5));
        let got = route_ladder(from, to, LinkKind::Road(RoadTier::Gravel), 0, &mut |vias, k| {
            (vias.len() == 2).then(|| {
                let mut p = vec![from];
                p.extend_from_slice(vias);
                p.push(to);
                let _ = k;
                p
            })
        });
        let (path, kind, note) = got.expect("switchback route");
        assert_eq!(kind, CorridorToolKind::Road(RoadTier::Dirt), "on the lowest tier");
        assert_eq!(note, Some(format!("{} switchback", RoadTier::Dirt.label())));
        // The two turns sit on opposite sides of the axis.
        assert!((path[1].y - 10.5) * (path[2].y - 10.5) < 0.0, "{path:?}");
        assert!(route_ladder(from, to, LinkKind::Rail, 0, &mut |_, _| None).is_none());
    }

    /// ACCESS-ROAD-WRITE: a later road (link) is routed round another site's protected reservation
    /// — the reserved tile reads as a keep-out wall, never paved across.
    #[test]
    fn a_link_road_goes_round_another_sites_reservation_not_across_it() {
        let mut book = CorridorLinkBook::default();
        enqueue_link_request(
            &mut book,
            CorridorLinkRequest {
                owner_slot: 0,
                kind: LinkKind::Road(RoadTier::Gravel),
                from: Vec2::new(5.5, 40.5),
                to: Vec2::new(60.5, 40.5),
            },
        );
        // Another site reserves a yard tile straight across the line.
        let reserved_tile = IVec2::new(33, 40);
        let mut reservations = DoorApproachBook::default();
        reservations.reserve(7, vec![reserved_tile]);
        let flat = |_: Vec2| 100.0;
        let dry = |_: IVec2| 0.0;
        let net = CorridorNetwork::default();
        let mut queue = ConstructionPlanQueue::default();
        let n = attempt_link_commit_guarded(
            &mut book.intents[0],
            &net,
            &mut queue,
            &flat,
            &dry,
            UVec2::new(128, 128),
            Some(&reservations),
        );
        assert!(n > 0, "a way round exists: {:?}", book.intents[0].gaps);
        for &(ax, az, bx, bz) in &book.intents[0].pending_spans {
            let (a, b) = (
                Vec2::new(ax as f32 + 0.5, az as f32 + 0.5),
                Vec2::new(bx as f32 + 0.5, bz as f32 + 0.5),
            );
            for k in 0..=40 {
                let p = a.lerp(b, k as f32 / 40.0);
                assert_ne!(
                    p.floor().as_ivec2(),
                    reserved_tile,
                    "span {a}..{b} crosses the reservation at {p}"
                );
            }
        }
    }

    #[test]
    fn hud_retry_goes_through_the_command_queue() {
        let mut book = CorridorLinkBook::default();
        let req = CorridorLinkRequest {
            owner_slot: 0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: Vec2::new(1.0, 1.0),
            to: Vec2::new(30.0, 1.0),
        };
        enqueue_link_request(&mut book, req.clone());
        enqueue_link_request(&mut book, CorridorLinkRequest { owner_slot: 1, ..req });
        for i in &mut book.intents {
            i.phase = LinkPhase::Failed;
            i.attempts = LINK_MAX_ATTEMPTS;
        }
        book.last_retry_step = 500;
        apply_link_command(&mut book, CorridorLinkCommand::Retry { owner_slot: 0 });
        assert_eq!(book.intents[0].phase, LinkPhase::Open);
        assert_eq!(book.intents[0].attempts, 0);
        assert_eq!(book.intents[1].phase, LinkPhase::Failed, "other factions untouched");
        assert_eq!(book.last_retry_step, 0, "retry runs on the next tick");
    }

    #[derive(Resource, Default)]
    struct BookChanged(bool);

    fn watch_book(book: Res<CorridorLinkBook>, mut changed: ResMut<BookChanged>) {
        changed.0 = book.is_changed();
    }

    /// The three link systems on flat dry ground at sim step 100.
    fn link_app() -> App {
        let mut app = App::new();
        app.add_message::<CorridorLinkRequest>()
            .add_message::<CorridorLinkCommand>()
            .init_resource::<CorridorLinkBook>()
            .init_resource::<CorridorNetwork>()
            .init_resource::<ConstructionPlanQueue>()
            .init_resource::<BridgeBook>()
            .init_resource::<DoorApproachBook>()
            .init_resource::<BookChanged>()
            .insert_resource(SimStepClock { steps: 100, ..Default::default() })
            .insert_resource(WorldGenParams { width: 64, height: 64, ..Default::default() })
            .insert_resource(WorldGenDenseTerrainCache {
                width: 64,
                height: 64,
                elevation: vec![0.5; 64 * 64],
                moisture: Vec::new(),
                temperature: Vec::new(),
                family: Vec::new(),
                region_index: Vec::new(),
            })
            .insert_resource(crate::systems::water::WorldStaticWaterDepth {
                width: 64,
                height: 64,
                depth_m: vec![0.0; 64 * 64],
                stamp: 1,
            })
            .add_systems(
                Update,
                (
                    drain_corridor_link_requests_system,
                    rearm_corridor_links_on_loss_system,
                    tick_corridor_link_intents_system,
                    watch_book,
                )
                    .chain(),
            );
        app
    }

    fn ask(app: &mut App, to_x: f32) {
        app.world_mut().write_message(CorridorLinkRequest {
            owner_slot: 0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: Vec2::new(10.5, 40.5),
            to: Vec2::new(to_x, 40.5),
        });
    }

    fn lay_road(app: &mut App) -> u32 {
        use crate::strategic::BuildSiteTile as T;
        let kind = crate::construction::corridor_network::CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        app.world_mut()
            .resource_mut::<CorridorNetwork>()
            .add_segment(kind, T { x: 10, z: 40 }, T { x: 40, z: 40 })
            .expect("road")
    }

    fn settle(app: &mut App) {
        for _ in 0..40 {
            app.update();
        }
        assert!(!app.world().resource::<BookChanged>().0, "the book must go quiet");
    }

    fn first(app: &App) -> &CorridorLinkIntent {
        &app.world().resource::<CorridorLinkBook>().intents[0]
    }

    fn changed_after_update(app: &mut App) -> bool {
        app.update();
        app.world().resource::<BookChanged>().0
    }

    #[test]
    fn idle_frames_leave_the_book_unchanged() {
        let mut app = link_app();
        lay_road(&mut app);
        ask(&mut app, 40.5);
        settle(&mut app);
        let revision = app.world().resource::<CorridorLinkBook>().revision;
        for _ in 0..3 {
            // Writers that mark these changed without changing them, and a due retry step.
            app.world_mut().resource_mut::<CorridorNetwork>().set_changed();
            app.world_mut().resource_mut::<BridgeBook>().set_changed();
            app.world_mut().resource_mut::<SimStepClock>().steps += LINK_RETRY_EVERY_STEPS;
            assert!(!changed_after_update(&mut app));
        }
        assert_eq!(app.world().resource::<CorridorLinkBook>().revision, revision);
    }

    #[test]
    fn roads_and_new_requests_wake_the_links() {
        let mut app = link_app();
        ask(&mut app, 40.5);
        settle(&mut app);
        assert_eq!(first(&app).phase, LinkPhase::Building);
        let road = lay_road(&mut app);
        assert!(changed_after_update(&mut app));
        assert_eq!(first(&app).phase, LinkPhase::Connected);
        settle(&mut app);
        ask(&mut app, 30.5);
        assert!(changed_after_update(&mut app));
        assert_eq!(app.world().resource::<CorridorLinkBook>().intents[1].phase, LinkPhase::Connected);
        settle(&mut app);
        app.world_mut().resource_mut::<CorridorNetwork>().remove_segment(road);
        assert!(changed_after_update(&mut app));
        assert!(!first(&app).connected && first(&app).phase != LinkPhase::Connected);
    }

    #[test]
    fn a_closing_and_a_reopening_bridge_wake_the_link() {
        use crate::construction::bridges::{bridge_for_run, WetRun};
        let mut app = link_app();
        let road = lay_road(&mut app);
        ask(&mut app, 40.5);
        app.update();
        app.world_mut().resource_mut::<CorridorLinkBook>().intents[0].segment_ids = vec![road];
        let run = WetRun { a: Vec2::new(20.5, 40.5), b: Vec2::new(23.5, 40.5), top_m: 0.0, depth_m: 2.0, current_mps: 0.5 };
        let kind = crate::construction::corridor_network::CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        app.world_mut().resource_mut::<BridgeBook>().bridges.push(bridge_for_run(road, &kind, run, 0.0, None));
        settle(&mut app);
        assert_eq!(first(&app).phase, LinkPhase::Connected);
        app.world_mut().resource_mut::<BridgeBook>().bridges[0].overtopped = true;
        assert!(changed_after_update(&mut app));
        assert!(!first(&app).connected);
        settle(&mut app);
        app.world_mut().resource_mut::<BridgeBook>().bridges[0].overtopped = false;
        assert!(changed_after_update(&mut app));
        assert_eq!(first(&app).phase, LinkPhase::Connected);
    }

    #[test]
    fn a_new_link_is_laid_without_waiting_for_the_retry_step() {
        let mut app = link_app();
        // The retry pass of this step has been and gone; the clock stays put.
        settle(&mut app);
        ask(&mut app, 40.5);
        settle(&mut app);
        assert!(first(&app).last_queued > 0, "{:?}", first(&app));
    }

    #[test]
    fn a_blocked_link_looks_again_on_the_retry_step_only() {
        let mut app = link_app();
        let wall: Vec<IVec2> = (24..27).flat_map(|x| (0..64).map(move |z| IVec2::new(x, z))).collect();
        app.world_mut().resource_mut::<DoorApproachBook>().reserve(7, wall);
        ask(&mut app, 40.5);
        settle(&mut app);
        assert_eq!((first(&app).attempts, first(&app).last_queued), (1, 0));
        // The same request again changes nothing.
        ask(&mut app, 40.5);
        assert!(!changed_after_update(&mut app));
        // The building goes: seen at the next retry step, not before.
        app.world_mut().resource_mut::<DoorApproachBook>().release(7);
        assert!(!changed_after_update(&mut app));
        app.world_mut().resource_mut::<SimStepClock>().steps += LINK_RETRY_EVERY_STEPS;
        assert!(changed_after_update(&mut app));
        assert!(first(&app).last_queued > 0, "{:?}", first(&app).gaps);
    }

    #[test]
    fn blocked_links_take_turns_instead_of_sharing_one_frame() {
        let mut app = link_app();
        let wall: Vec<IVec2> = (24..27).flat_map(|x| (0..64).map(move |z| IVec2::new(x, z))).collect();
        app.world_mut().resource_mut::<DoorApproachBook>().reserve(7, wall);
        ask(&mut app, 40.5);
        ask(&mut app, 50.5);
        let attempts = |app: &App| -> Vec<u32> {
            app.world().resource::<CorridorLinkBook>().intents.iter().map(|i| i.attempts).collect()
        };
        app.update();
        assert_eq!(attempts(&app), [0, 0], "one search a frame, and there are more ways to try");
        let mut seen = vec![attempts(&app)];
        for _ in 0..80 {
            app.update();
            if seen.last() != Some(&attempts(&app)) {
                seen.push(attempts(&app));
            }
        }
        assert_eq!(seen, [[0, 0], [1, 0], [1, 1]], "then the next turn waits for the retry step");
    }

    #[test]
    fn a_spread_search_ends_with_the_same_plan_as_an_undivided_one() {
        let wall = |p: Vec2| -> f32 { if (24.0..27.0).contains(&p.x) { 400.0 } else { 100.0 } };
        // A ridge with one gap well to the side, and one with none.
        let gap = |p: Vec2| -> f32 { if (24.0..27.0).contains(&p.x) && p.y < 56.0 { 400.0 } else { 100.0 } };
        for ground in [&wall as &dyn Fn(Vec2) -> f32, &gap] {
            let (net, map) = (CorridorNetwork::default(), UVec2::new(64, 64));
            let mut whole = link_to(Vec2::new(10.5, 40.5), Vec2::new(40.5, 40.5)).intents.remove(0);
            let mut spread = whole.clone();
            let (mut whole_queue, mut queue) = (ConstructionPlanQueue::default(), ConstructionPlanQueue::default());
            let n = attempt_link_commit(&mut whole, &net, &mut whole_queue, ground, &|_| 0.0, map);
            let untouched = spread.clone();
            let mut search = LinkSearch::default();
            let mut passes = 0;
            let m = loop {
                passes += 1;
                assert!(passes < 100, "the search ends");
                search.begin_pass(1);
                let done = attempt_link_pass(&mut spread, &net, &mut queue, ground, &|_| 0.0, map, None, &mut search);
                assert_eq!(search.done.len(), passes, "one search a pass");
                if let Some(m) = done {
                    break m;
                }
                assert_eq!(spread, untouched, "nothing is laid or reported half way");
                assert!(queue.plans.is_empty());
            };
            assert_eq!((n, &whole, whole_queue.plans.len()), (m, &spread, queue.plans.len()));
        }
    }

    #[test]
    fn a_removed_yard_takes_its_driveway_with_it() {
        use crate::construction::corridor_network::CorridorKind;
        use crate::strategic::BuildSiteTile as T;
        let gravel = CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 };
        let ask = |app: &mut App, site_id: u64, x: f32| {
            app.world_mut().write_message(CorridorLinkCommand::Driveway {
                owner_slot: 0,
                site_id,
                footprint: (Vec2::new(x - 2.0, 27.0), Vec2::new(x + 2.0, 31.0)),
                kind: LinkKind::Road(RoadTier::Gravel),
                from: Vec2::new(x, 30.5),
                to: Vec2::new(x, 40.5),
                painted_approaches: Vec::new(),
            });
        };
        let lay = |app: &mut App, a: (u32, u32), b: (u32, u32)| {
            let mut net = app.world_mut().resource_mut::<CorridorNetwork>();
            net.add_segment(gravel.clone(), T { x: a.0, z: a.1 }, T { x: b.0, z: b.1 }).expect("road")
        };
        let mut app = link_app();
        let main = lay(&mut app, (5, 40), (60, 40));
        for (site, x) in [(1, 20.5), (2, 30.5), (3, 40.5)] {
            ask(&mut app, site, x);
        }
        settle(&mut app);
        // The first is still only planned; the other two get their road, and one is built on.
        let built = lay(&mut app, (30, 30), (30, 40));
        let joined = lay(&mut app, (40, 30), (40, 40));
        lay(&mut app, (40, 30), (50, 30));
        settle(&mut app);
        for site_id in [1, 2, 3] {
            app.world_mut().write_message(CorridorLinkCommand::DropDriveway { site_id });
        }
        app.update();
        app.update();
        assert!(app.world().resource::<CorridorLinkBook>().intents.is_empty(), "no request, no blocked ground");
        let stands = |app: &App, id| app.world().resource::<CorridorNetwork>().segment(id).is_some();
        assert!(!stands(&app, built), "the driveway goes with its yard");
        assert!(stands(&app, joined) && stands(&app, main), "a road others use stays");
        // A stretch that was still in the queue is taken up when it lands.
        let late = lay(&mut app, (20, 30), (20, 40));
        app.update();
        assert!(!stands(&app, late));
    }

    #[test]
    fn retry_command_is_drained_by_the_owner_system() {
        let mut app = App::new();
        app.add_message::<CorridorLinkRequest>()
            .add_message::<CorridorLinkCommand>()
            .init_resource::<CorridorLinkBook>()
            .add_systems(Update, drain_corridor_link_requests_system);
        app.world_mut().write_message(CorridorLinkCommand::NotePlacementGaps {
            owner_slot: 0,
            kind: LinkKind::Road(RoadTier::Gravel),
            from: Vec2::new(140.5, 168.5),
            to: Vec2::new(160.5, 160.5),
            checks: vec![blocked(Vec2::new(140.5, 168.5), Vec2::new(160.5, 160.5), "climb 17%")],
            queued: 0,
        });
        app.update();
        assert_eq!(app.world().resource::<CorridorLinkBook>().intents.len(), 1);
    }
}
