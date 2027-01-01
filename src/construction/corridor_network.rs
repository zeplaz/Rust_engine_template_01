//! Built corridor network (PLAN-ROADS-v1 RD-0/RD-1): every committed road or rail line is its own
//! segment with nodes along it, never a flat tile list (a flat list paired road A's end with road
//! B's start into a phantom segment). Sole writer: the construction execute funnel (and undo/redo);
//! a play load replaces the whole network ([`restore_corridor_network_on_play_load`]).
//!
//! - **Nodes along the way.** A segment carries a node at least every [`NODE_SPACING_TILES`] so a
//!   truck can join or leave it anywhere, not only at the two ends.
//! - **Junctions.** A new line whose end lies on an existing line of the same class, or that
//!   crosses it, shares a node there. A motorway (limited access) is joined only at its ends;
//!   other crossings of it are grade separated (no shared node). Road and rail never share nodes
//!   (level crossings are RD-7).
//! - **Doubled roads.** Where two roads run over each other they share the nodes of the first, and
//!   [`CorridorNetwork::road_spans`] gives one section, of the better road. The lines underneath
//!   stay separate: works, bridges and undo refer to them.
//! - **Graph.** [`CorridorNetwork::bake_snapshot`] turns the spans into transport edges (one per
//!   span, profile = road tier or rail profile) whose successors are the edges meeting them at a
//!   shared node.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::infrastructure::RoadTier;
use crate::io::save::{read_corridor_network_overlay, PlayHydrateResetRequested, WorldSaveBundleSettings};
use crate::strategic::BuildSiteTile;
use crate::systems::transport::{
    TransportEdgeRecord, TransportNetworkSnapshot, TransportNodeRecord, TRANSPORT_NETWORK_SCHEMA_V1,
};

use super::network_junction::{
    centre, joins_on_existing, joins_on_new_polyline, plan_joins, ExistingSpanRef, JoinKind,
    NewLineClass,
};

/// Longest span (tiles) between two nodes of one segment.
pub const NODE_SPACING_TILES: f32 = 8.0;

/// What a segment is.
#[derive(Clone, Debug, PartialEq)]
pub enum CorridorKind {
    Road { tier: RoadTier, lanes: u8 },
    Rail { profile: String },
}

impl CorridorKind {
    #[must_use]
    pub fn is_rail(&self) -> bool {
        matches!(self, CorridorKind::Rail { .. })
    }

    #[must_use]
    pub fn road_tier(&self) -> Option<RoadTier> {
        match self {
            CorridorKind::Road { tier, .. } => Some(*tier),
            CorridorKind::Rail { .. } => None,
        }
    }

    #[must_use]
    pub fn limited_access(&self) -> bool {
        self.road_tier().is_some_and(RoadTier::limited_access)
    }

    fn profile_id(&self) -> String {
        match self {
            CorridorKind::Road { tier, .. } => tier.profile_id().to_owned(),
            CorridorKind::Rail { profile } => profile.clone(),
        }
    }

    fn agents(&self) -> Vec<String> {
        if self.is_rail() {
            vec!["rail_train".into(), "train".into()]
        } else {
            vec!["road_vehicle".into()]
        }
    }
}

/// One committed line: ordered nodes head → tail.
#[derive(Clone, Debug, PartialEq)]
pub struct CorridorSegment {
    pub id: u32,
    pub kind: CorridorKind,
    pub nodes: Vec<BuildSiteTile>,
    /// Bridge type the builder picked for this line's water crossings (None = cheapest that fits).
    pub bridge_pref: Option<crate::infrastructure::bridge_types::BridgeType>,
    /// Built by a player / AI order: its material bill is taken from stock (`corridor_works`).
    pub charged: bool,
    /// Faction slot that ordered it (0 = the player): whose stock the bill comes from (RD-8).
    pub owner_slot: u8,
}

impl CorridorSegment {
    #[must_use]
    pub fn head(&self) -> BuildSiteTile {
        self.nodes[0]
    }

    #[must_use]
    pub fn tail(&self) -> BuildSiteTile {
        *self.nodes.last().expect("segment has nodes")
    }

    /// Consecutive node pairs.
    pub fn spans(&self) -> impl Iterator<Item = (BuildSiteTile, BuildSiteTile)> + '_ {
        self.nodes.windows(2).map(|w| (w[0], w[1]))
    }
}

/// The built network (roads + rail). Sole writer: construction execute + undo/redo.
#[derive(Resource, Debug, Default, Clone)]
pub struct CorridorNetwork {
    pub segments: Vec<CorridorSegment>,
    pub marker_seq: u32,
    next_id: u32,
    /// Bumps on every change (readers re-derive on change).
    pub revision: u64,
    /// Lines still waiting on their works bill: a road that already stood keeps its sections.
    unfinished: std::collections::HashSet<u32>,
    graph_stale: bool,
    /// Material a redone line already had when it was undone (cargo, units): taken off its bill.
    kept: HashMap<u32, Vec<(String, f32)>>,
    /// The far half of a line two depots build, by the line it was cut from: undone together.
    far_halves: HashMap<u32, u32>,
}

/// A saved network, checked and ready to put back.
#[derive(Clone, Debug, Default)]
pub struct SavedCorridorNetwork {
    /// Each with two nodes or more, and an id of its own.
    pub segments: Vec<CorridorSegment>,
    pub unfinished: HashSet<u32>,
    pub next_id: u32,
    pub marker_seq: u32,
    pub graph_stale: bool,
}

/// Puts a loaded save's network back, once per successful play load. Without one the network is
/// emptied: old roads must not be baked into the loaded transport graph.
pub fn restore_corridor_network_on_play_load(
    flag: Res<PlayHydrateResetRequested>,
    settings: Res<WorldSaveBundleSettings>,
    network: Option<ResMut<CorridorNetwork>>,
) {
    let Some(mut network) = network.filter(|_| flag.0) else {
        return;
    };
    match read_corridor_network_overlay(&settings.bundle_dir) {
        Some(saved) => network.restore(saved),
        None => network.clear_for_load(),
    }
}

use super::network_junction::tile_at;

/// Straight line head → tail with a node at least every [`NODE_SPACING_TILES`].
fn subdivide(head: BuildSiteTile, tail: BuildSiteTile) -> Vec<(f32, BuildSiteTile)> {
    let (a, b) = (centre(head), centre(tail));
    let n = (a.distance(b) / NODE_SPACING_TILES).ceil().max(1.0) as usize;
    let mut out: Vec<(f32, BuildSiteTile)> = (0..=n)
        .map(|k| {
            let t = k as f32 / n as f32;
            (
                t,
                if k == 0 {
                    head
                } else if k == n {
                    tail
                } else {
                    tile_at(a + (b - a) * t)
                },
            )
        })
        .collect();
    out.dedup_by(|x, y| x.1 == y.1);
    out
}

/// Roads closer in direction than this (sine, about 10 degrees) run along each other.
const ALONG_SIN: f32 = 0.17;

/// Length (tiles) over which span `p → q` runs along the line `a → b`, 0 when it does not.
fn runs_along(p: Vec2, q: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (line, span) = ((b - a).normalize_or_zero(), (q - p).normalize_or_zero());
    if line.perp_dot(span).abs() > ALONG_SIN {
        return 0.0;
    }
    let len = a.distance(b);
    let along = |v: Vec2| (v - a).dot(line).clamp(0.0, len);
    let (s, e) = (along(p).min(along(q)), along(p).max(along(q)));
    let apart = |d: f32| {
        let on_line = a + line * d;
        let (t, dist) = super::network_junction::project(on_line, p, q);
        if (0.0..=1.0).contains(&t) { dist } else { f32::INFINITY }
    };
    if e > s && apart(s).max(apart(e)) <= super::network_junction::JOIN_SNAP_TILES { e - s } else { 0.0 }
}

/// Insert `tile` into `nodes` between span `i` and `i + 1` unless it already is a node.
fn insert_node(nodes: &mut Vec<BuildSiteTile>, span: usize, tile: BuildSiteTile) {
    if !nodes.contains(&tile) {
        nodes.insert(span + 1, tile);
    }
}

impl CorridorNetwork {
    /// Id the next line gets.
    #[must_use]
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// Replaces the network by a saved one, ids and all. A finished line comes back uncharged: its
    /// bill is paid, and the works book (not saved) would otherwise bill it again.
    pub fn restore(&mut self, saved: SavedCorridorNetwork) {
        self.segments = saved.segments;
        self.kept.clear();
        self.far_halves.clear();
        self.unfinished = saved.unfinished;
        for s in &mut self.segments {
            s.charged &= self.unfinished.contains(&s.id);
        }
        let past_last = self.segments.iter().map(|s| s.id.saturating_add(1)).max().unwrap_or(0);
        self.next_id = saved.next_id.max(past_last);
        self.marker_seq = saved.marker_seq;
        self.graph_stale = saved.graph_stale;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Drops every line without asking for a new graph: the loaded transport graph stays as it is.
    /// Ids go on from here, so nothing kept for an old line matches a new one.
    fn clear_for_load(&mut self) {
        self.segments.clear();
        self.kept.clear();
        self.far_halves.clear();
        self.unfinished.clear();
        self.graph_stale = false;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Adds a straight line head → tail, joined via [`plan_joins`] (J-0 kernel). Returns the id.
    pub fn add_segment(&mut self, kind: CorridorKind, head: BuildSiteTile, tail: BuildSiteTile) -> Option<u32> {
        if head == tail {
            return None;
        }
        let new_class = NewLineClass {
            is_rail: kind.is_rail(),
            limited_access: kind.limited_access(),
        };
        let mut existing: Vec<ExistingSpanRef> = Vec::new();
        for seg in &self.segments {
            let (seg_head, seg_tail) = (seg.head(), seg.tail());
            for (i, (p, q)) in seg.spans().enumerate() {
                existing.push(ExistingSpanRef {
                    seg_id: seg.id,
                    span_index: i,
                    a: p,
                    b: q,
                    seg_head,
                    seg_tail,
                    is_rail: seg.kind.is_rail(),
                    limited_access: seg.kind.limited_access(),
                });
            }
        }
        let joins = plan_joins(&existing, head, tail, new_class);

        // Insert shared nodes onto existing segments (back-to-front per segment).
        let mut by_seg: HashMap<u32, Vec<_>> = HashMap::new();
        for j in joins_on_existing(&joins) {
            by_seg.entry(j.existing_seg).or_default().push(j.clone());
        }
        for seg in &mut self.segments {
            let Some(list) = by_seg.get_mut(&seg.id) else {
                continue;
            };
            // Back to front, also within one span: two ends landing on the same span went in the
            // wrong way round and folded the old road back over itself.
            let along = |j: &super::network_junction::PlannedJoin| {
                seg.nodes.get(j.existing_span).map_or(0.0, |n| centre(*n).distance_squared(centre(j.at)))
            };
            list.sort_by(|x, y| y.existing_span.cmp(&x.existing_span).then(along(y).total_cmp(&along(x))));
            for j in list.iter() {
                if matches!(
                    j.kind,
                    JoinKind::EndOnSpan | JoinKind::SpanCrossSpan | JoinKind::EndOnEnd
                ) {
                    // Skip grade-separated / level-crossing (filtered by shares_node already).
                    insert_node(&mut seg.nodes, j.existing_span, j.at);
                }
            }
        }

        let mut new_nodes = subdivide(head, tail);
        // Over an old road, use its nodes instead of new ones between them: the two are then the
        // same sections, and no junction is left where nothing joins.
        if !new_class.is_rail && !new_class.limited_access {
            let (a, b) = (centre(head), centre(tail));
            for span in existing.iter().filter(|s| !s.is_rail && !s.limited_access) {
                let (p, q) = (centre(span.a), centre(span.b));
                if runs_along(p, q, a, b) < 1.0 {
                    continue;
                }
                new_nodes.retain(|(_, t)| {
                    let (on, dist) = super::network_junction::project(centre(*t), p, q);
                    *t == head || *t == tail || dist > super::network_junction::JOIN_SNAP_TILES || on <= 0.0 || on >= 1.0
                });
                for tile in [span.a, span.b] {
                    let (t, dist) = super::network_junction::project(centre(tile), a, b);
                    if dist <= super::network_junction::JOIN_SNAP_TILES && t > 0.0 && t < 1.0 {
                        new_nodes.push((t, tile));
                    }
                }
            }
        }
        for (t, tile) in joins_on_new_polyline(&joins) {
            new_nodes.push((t, tile));
        }
        // Also keep EndOnSpan endpoints that land on existing (already head/tail) — ensure
        // old-line ends snapped onto the new line from SpanOnNewEnd are present.
        new_nodes.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut nodes: Vec<BuildSiteTile> = Vec::with_capacity(new_nodes.len());
        for (_, t) in new_nodes {
            if nodes.last() != Some(&t) && !nodes.contains(&t) {
                nodes.push(t);
            }
        }
        nodes.retain(|t| *t != head && *t != tail);
        nodes.insert(0, head);
        nodes.push(tail);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.segments.push(CorridorSegment {
            id,
            kind,
            nodes,
            bridge_pref: None,
            charged: false,
            owner_slot: 0,
        });
        self.revision = self.revision.wrapping_add(1);
        Some(id)
    }

    /// Records the bridge type picked for a line (read when its bridges register).
    pub fn set_bridge_pref(&mut self, id: u32, t: crate::infrastructure::bridge_types::BridgeType) {
        if let Some(s) = self.segments.iter_mut().find(|s| s.id == id) {
            s.bridge_pref = Some(t);
        }
    }

    /// Marks a line as built to order by faction `owner_slot` (its works bill is charged to it).
    pub fn mark_charged(&mut self, id: u32, owner_slot: u8) {
        if let Some(s) = self.segments.iter_mut().find(|s| s.id == id) {
            s.charged = true;
            s.owner_slot = owner_slot;
            self.unfinished.insert(id);
            self.graph_stale = true;
        }
    }

    /// Records what line `id` already has of its bill (read when its works register).
    pub fn set_kept(&mut self, id: u32, kept: Vec<(String, f32)>) {
        self.kept.insert(id, kept);
    }

    #[must_use]
    pub fn kept(&self, id: u32) -> &[(String, f32)] {
        self.kept.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Removes a segment (undo). Junction nodes it added to other lines stay as plain nodes.
    pub fn remove_segment(&mut self, id: u32) -> Option<CorridorSegment> {
        let i = self.segments.iter().position(|s| s.id == id)?;
        self.revision = self.revision.wrapping_add(1);
        self.unfinished.remove(&id);
        self.kept.remove(&id);
        Some(self.segments.remove(i))
    }

    /// Takes up a line nothing uses any more: it goes when at most one of its nodes is shared with
    /// another line (a spur). Returns `false` for a line other roads go on from.
    pub fn remove_spur(&mut self, id: u32) -> bool {
        let Some(spur) = self.segment(id) else { return false };
        let shared = |n: &BuildSiteTile| self.segments.iter().any(|s| s.id != id && s.nodes.contains(n));
        if spur.nodes.iter().filter(|n| shared(n)).count() > 1 {
            return false;
        }
        self.remove_segment(id);
        self.graph_stale = true;
        true
    }

    #[must_use]
    pub fn segment(&self, id: u32) -> Option<&CorridorSegment> {
        self.segments.iter().find(|s| s.id == id)
    }

    /// Any line has a node on `tile`.
    #[must_use]
    pub fn has_node(&self, tile: BuildSiteTile) -> bool {
        self.segments.iter().any(|s| s.nodes.contains(&tile))
    }

    /// A road (not rail) has a node on `tile`.
    #[must_use]
    pub fn has_road_node(&self, tile: BuildSiteTile) -> bool {
        self.segments.iter().any(|s| !s.kind.is_rail() && s.nodes.contains(&tile))
    }

    /// Every node tile of every line.
    pub fn node_tiles(&self) -> impl Iterator<Item = BuildSiteTile> + '_ {
        self.segments.iter().flat_map(|s| s.nodes.iter().copied())
    }

    /// Every section of the network with its segment. Where several lines share a section it comes
    /// once, as the best of them (a finished one before one still waiting on its works), in the
    /// place and direction the first was laid, so section order stays put as lines are added.
    /// Motorway, other road and each rail profile are kept apart.
    pub(super) fn sections(&self) -> Vec<(&CorridorSegment, BuildSiteTile, BuildSiteTile)> {
        let rank = |s: &CorridorSegment| match s.kind {
            CorridorKind::Road { tier, lanes } => (!self.unfinished.contains(&s.id), tier as u8, lanes),
            CorridorKind::Rail { .. } => (true, 0, 0),
        };
        let mut out: Vec<(&CorridorSegment, BuildSiteTile, BuildSiteTile)> = Vec::new();
        let mut at: HashMap<(&str, (u32, u32), (u32, u32)), usize> = HashMap::new();
        for s in &self.segments {
            let mode = match &s.kind {
                CorridorKind::Rail { profile } => profile.as_str(),
                kind if kind.limited_access() => "road_motorway",
                CorridorKind::Road { .. } => "road",
            };
            for (a, b) in s.spans() {
                let (p, q) = ((a.x, a.z), (b.x, b.z));
                let k = *at.entry((mode, p.min(q), p.max(q))).or_insert(out.len());
                if k == out.len() {
                    out.push((s, a, b));
                } else if rank(s) > rank(out[k].0) {
                    out[k].0 = s;
                }
            }
        }
        out
    }

    /// Road sections with their segment, one per stretch of road however many lines run over it.
    pub fn road_spans(&self) -> impl Iterator<Item = (&CorridorSegment, BuildSiteTile, BuildSiteTile)> + '_ {
        self.sections().into_iter().filter(|(s, ..)| !s.kind.is_rail())
    }

    /// Sections that only segment `id` runs over (none of them a road that stood before it).
    #[must_use]
    pub fn sections_of_its_own(&self, id: u32) -> Vec<(BuildSiteTile, BuildSiteTile)> {
        let Some(own) = self.segment(id) else { return Vec::new() };
        let pair = |a: BuildSiteTile, b: BuildSiteTile| ((a.x, a.z).min((b.x, b.z)), (a.x, a.z).max((b.x, b.z)));
        let same = |s: &CorridorSegment| {
            s.kind.is_rail() == own.kind.is_rail() && s.kind.limited_access() == own.kind.limited_access()
        };
        let others: std::collections::HashSet<_> = self
            .segments
            .iter()
            .filter(|s| s.id != id && same(s))
            .flat_map(CorridorSegment::spans)
            .map(|(a, b)| pair(a, b))
            .collect();
        own.spans().filter(|(a, b)| !others.contains(&pair(*a, *b))).collect()
    }

    /// Sections segment `id` stands for now: its own, and shared ones where it is the best line.
    #[must_use]
    pub fn sections_led_by(&self, id: u32) -> Vec<(BuildSiteTile, BuildSiteTile)> {
        self.sections().into_iter().filter(|(s, ..)| s.id == id).map(|(_, a, b)| (a, b)).collect()
    }

    /// Keeps the laid share of an unfinished line and drops the rest. A share near zero removes it.
    /// Returns whether the network changed.
    pub fn keep_laid_share(&mut self, id: u32, share: f32, backwards: bool) -> bool {
        if share <= 1e-3 {
            if self.remove_segment(id).is_some() {
                self.graph_stale = true;
                return true;
            }
            return false;
        }
        if share >= 1.0 - 1e-3 {
            let was = self.awaits_works(id);
            self.finish_works(id);
            if let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) {
                seg.charged = false;
            }
            return was;
        }
        let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) else { return false };
        if seg.nodes.len() < 2 {
            return false;
        }
        let mut nodes = seg.nodes.clone();
        if backwards {
            nodes.reverse();
        }
        let len = |a: BuildSiteTile, b: BuildSiteTile| {
            let (dx, dz) = ((b.x as f32) - (a.x as f32), (b.z as f32) - (a.z as f32));
            (dx * dx + dz * dz).sqrt()
        };
        let total: f32 = nodes.windows(2).map(|w| len(w[0], w[1])).sum();
        let want = (share.clamp(0.0, 1.0) * total).max(1.0);
        let mut kept = vec![nodes[0]];
        let mut walked = 0.0;
        for w in nodes.windows(2) {
            let step = len(w[0], w[1]);
            if walked + step > want + 0.5 {
                // It ends where the laying got to, not at the next node.
                let end = tile_at(centre(w[0]).lerp(centre(w[1]), (want - walked) / step));
                if end != w[0] {
                    kept.push(end);
                }
                break;
            }
            kept.push(w[1]);
            walked += step;
        }
        if backwards {
            kept.reverse();
        }
        if kept == seg.nodes {
            self.finish_works(id);
            if let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) {
                seg.charged = false;
            }
            return true;
        }
        seg.nodes = kept;
        seg.charged = false;
        self.unfinished.remove(&id);
        self.revision = self.revision.wrapping_add(1);
        self.graph_stale = true;
        true
    }

    /// Cuts an unfinished line at its node `node`. The line keeps the part from its first node (from
    /// its last one when `backwards`); the rest becomes a line of its own, unfinished too, whose id
    /// is returned.
    pub fn split_unfinished(&mut self, id: u32, node: usize, backwards: bool) -> Option<u32> {
        if !self.unfinished.contains(&id) {
            return None;
        }
        let new = self.next_id;
        let seg = self.segments.iter_mut().find(|s| s.id == id)?;
        if node == 0 || node + 1 >= seg.nodes.len() {
            return None;
        }
        let (first, last) = (seg.nodes[..=node].to_vec(), seg.nodes[node..].to_vec());
        let (stays, goes) = if backwards { (last, first) } else { (first, last) };
        let far = CorridorSegment { id: new, nodes: goes, ..seg.clone() };
        seg.nodes = stays;
        self.segments.push(far);
        self.next_id = self.next_id.wrapping_add(1);
        self.unfinished.insert(new);
        self.far_halves.insert(id, new);
        self.revision = self.revision.wrapping_add(1);
        self.graph_stale = true;
        Some(new)
    }

    #[must_use]
    pub fn far_half_of(&self, id: u32) -> Option<u32> {
        self.far_halves.get(&id).copied().filter(|far| self.segment(*far).is_some())
    }

    /// A line's works have all their material: from now on it can stand for the sections it shares.
    pub fn finish_works(&mut self, id: u32) {
        if self.unfinished.remove(&id) {
            self.revision = self.revision.wrapping_add(1);
            self.graph_stale = true;
        }
    }

    #[must_use]
    pub fn awaits_works(&self, id: u32) -> bool {
        self.unfinished.contains(&id)
    }

    /// The transport graph no longer matches which line stands for a section; the execute step
    /// (sole graph writer) rebuilds it and calls [`Self::graph_rebuilt`].
    #[must_use]
    pub fn graph_is_stale(&self) -> bool {
        self.graph_stale
    }

    pub fn graph_rebuilt(&mut self) {
        self.graph_stale = false;
    }

    /// Rail spans with their segment.
    pub fn rail_spans(&self) -> impl Iterator<Item = (&CorridorSegment, BuildSiteTile, BuildSiteTile)> + '_ {
        self.segments
            .iter()
            .filter(|s| s.kind.is_rail())
            .flat_map(|s| s.spans().map(move |(a, b)| (s, a, b)))
    }

    /// Incident span count per node among non-rail segments (J-2/J-4/J-5).
    #[must_use]
    pub fn road_incident_degree(&self) -> HashMap<(u32, u32), u32> {
        let mut deg: HashMap<(u32, u32), u32> = HashMap::new();
        for (_, a, b) in self.road_spans() {
            *deg.entry((a.x, a.z)).or_insert(0) += 1;
            *deg.entry((b.x, b.z)).or_insert(0) += 1;
        }
        deg
    }

    /// Incident span count per node among rail segments (J-5 switches).
    #[must_use]
    pub fn rail_incident_degree(&self) -> HashMap<(u32, u32), u32> {
        let mut deg: HashMap<(u32, u32), u32> = HashMap::new();
        for (_, a, b) in self.rail_spans() {
            *deg.entry((a.x, a.z)).or_insert(0) += 1;
            *deg.entry((b.x, b.z)).or_insert(0) += 1;
        }
        deg
    }

    /// Road tiles where three or more spans meet (at-grade junction).
    #[must_use]
    pub fn road_junction_tiles(&self) -> Vec<BuildSiteTile> {
        self.road_incident_degree()
            .into_iter()
            .filter(|(_, d)| *d >= 3)
            .map(|((x, z), _)| BuildSiteTile { x, z })
            .collect()
    }

    /// Transport snapshot: one edge per span; successors = edges of the same class meeting it at a
    /// node (a motorway's inner nodes meet only motorway edges of the same segment).
    #[must_use]
    pub fn bake_snapshot(&self, marker_y: f32) -> TransportNetworkSnapshot {
        let key = |t: BuildSiteTile| format!("t{}_{}", t.x, t.z);
        struct E {
            seg: usize,
            head: BuildSiteTile,
            tail: BuildSiteTile,
            head_open: bool,
            tail_open: bool,
        }
        let index: HashMap<u32, usize> = self.segments.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        // A limited-access line is open to other lines only at its ends.
        let edge = |s: &CorridorSegment, head: BuildSiteTile, tail: BuildSiteTile| {
            let open = |t: BuildSiteTile| !s.kind.limited_access() || t == s.head() || t == s.tail();
            E { seg: index[&s.id], head, tail, head_open: open(head), tail_open: open(tail) }
        };
        let edges: Vec<E> = self.sections().into_iter().map(|(s, a, b)| edge(s, a, b)).collect();
        // node tile → edges touching it
        let mut at: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, e) in edges.iter().enumerate() {
            at.entry((e.head.x, e.head.z)).or_default().push(i);
            at.entry((e.tail.x, e.tail.z)).or_default().push(i);
        }
        let open_at = |e: &E, t: BuildSiteTile| if e.head == t { e.head_open } else { e.tail_open };
        let mut nodes: Vec<TransportNodeRecord> = Vec::new();
        let mut node_seen = std::collections::HashSet::new();
        let mut records = Vec::with_capacity(edges.len());
        for (i, e) in edges.iter().enumerate() {
            for t in [e.head, e.tail] {
                if node_seen.insert((t.x, t.z)) {
                    nodes.push(TransportNodeRecord { key: key(t), position: [t.x as f32, marker_y, t.z as f32] });
                }
            }
            let seg = &self.segments[e.seg];
            let mut successors: Vec<u64> = Vec::new();
            for t in [e.head, e.tail] {
                for &j in at.get(&(t.x, t.z)).into_iter().flatten() {
                    if j == i {
                        continue;
                    }
                    let o = &edges[j];
                    let other = &self.segments[o.seg];
                    if other.kind.is_rail() != seg.kind.is_rail() {
                        continue;
                    }
                    let same_line = o.seg == e.seg;
                    if same_line || (open_at(e, t) && open_at(o, t)) {
                        successors.push(j as u64);
                    }
                }
            }
            successors.sort_unstable();
            successors.dedup();
            records.push(TransportEdgeRecord {
                id: i as u64,
                head: key(e.head),
                tail: key(e.tail),
                successors,
                control_points: vec![
                    [e.head.x as f32, marker_y, e.head.z as f32],
                    [e.tail.x as f32, marker_y, e.tail.z as f32],
                ],
                profile: seg.kind.profile_id(),
                allowed_agents: seg.kind.agents(),
                ..Default::default()
            });
        }
        TransportNetworkSnapshot {
            schema_version: TRANSPORT_NETWORK_SCHEMA_V1,
            nodes,
            edges: records,
            construction: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(x: u32, z: u32) -> BuildSiteTile {
        BuildSiteTile { x, z }
    }

    fn gravel() -> CorridorKind {
        CorridorKind::Road { tier: RoadTier::Gravel, lanes: 2 }
    }

    #[test]
    fn two_separate_roads_do_not_join_into_a_phantom_segment() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 0), t(10, 0));
        net.add_segment(gravel(), t(40, 40), t(50, 40));
        let snap = net.bake_snapshot(0.0);
        let phantom = snap.edges.iter().any(|e| {
            (e.head == "t10_0" && e.tail == "t40_40") || (e.head == "t40_40" && e.tail == "t10_0")
        });
        assert!(!phantom);
        assert!(snap.edges.iter().all(|e| e.control_points[0][0] < 11.0 || e.control_points[0][0] >= 40.0));
    }

    #[test]
    fn a_long_road_has_nodes_along_it() {
        let mut net = CorridorNetwork::default();
        let id = net.add_segment(gravel(), t(0, 0), t(40, 0)).unwrap();
        let seg = net.segment(id).unwrap();
        assert!(seg.nodes.len() >= 6, "{:?}", seg.nodes);
        assert!(seg.spans().all(|(a, b)| centre(a).distance(centre(b)) <= NODE_SPACING_TILES + 1.0));
    }

    #[test]
    fn a_road_ending_on_another_road_joins_it() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 10), t(40, 10));
        net.add_segment(gravel(), t(20, 30), t(21, 10));
        let snap = net.bake_snapshot(0.0);
        let at = |k: &str| snap.edges.iter().filter(|e| e.head == k || e.tail == k).count();
        assert!(at("t21_10") >= 3, "T junction shares the node");
    }

    #[test]
    fn crossing_roads_share_a_node_but_cross_a_motorway_without_one() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 20), t(40, 20));
        net.add_segment(gravel(), t(20, 0), t(20, 40));
        assert!(net.segments.iter().all(|s| s.nodes.contains(&t(20, 20))));

        let mut net = CorridorNetwork::default();
        net.add_segment(CorridorKind::Road { tier: RoadTier::Motorway, lanes: 4 }, t(0, 20), t(40, 20));
        net.add_segment(gravel(), t(20, 0), t(20, 40));
        let snap = net.bake_snapshot(0.0);
        let shared = snap.edges.iter().any(|e| {
            e.profile == "road_gravel"
                && e.successors.iter().any(|&s| snap.edges[s as usize].profile == "road_motorway")
        });
        assert!(!shared, "overpass: no access to the motorway mid-span");
    }

    #[test]
    fn rail_and_road_never_share_graph_edges() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 20), t(40, 20));
        net.add_segment(CorridorKind::Rail { profile: "standard_gauge_freight".into() }, t(20, 0), t(20, 40));
        let snap = net.bake_snapshot(0.0);
        for e in &snap.edges {
            for &s in &e.successors {
                assert_eq!(e.profile.starts_with("road_"), snap.edges[s as usize].profile.starts_with("road_"));
            }
        }
    }

    fn road(tier: RoadTier) -> CorridorKind {
        CorridorKind::Road { tier, lanes: 2 }
    }

    #[test]
    fn doubled_roads_are_one_section_of_the_better_road_with_no_junction() {
        let mut net = CorridorNetwork::default();
        net.add_segment(road(RoadTier::Dirt), t(0, 0), t(20, 0));
        let better = net.add_segment(road(RoadTier::Paved), t(20, 0), t(0, 0)).unwrap();
        net.add_segment(gravel(), t(0, 0), t(20, 0));
        let snap = net.bake_snapshot(0.0);
        assert!(snap.edges.iter().all(|e| e.profile == RoadTier::Paved.profile_id()), "{:?}", snap.edges);
        assert_eq!(snap.edges.len(), net.segments[0].nodes.len() - 1);
        assert!(net.road_junction_tiles().is_empty(), "{:?}", net.road_junction_tiles());
        // The lines stay underneath: undoing the paved one shows the next best.
        net.remove_segment(better);
        assert!(net.bake_snapshot(0.0).edges.iter().all(|e| e.profile == RoadTier::Gravel.profile_id()));
    }

    #[test]
    fn a_standing_road_stays_until_its_upgrade_has_its_material() {
        let mut net = CorridorNetwork::default();
        let old = net.add_segment(gravel(), t(0, 0), t(16, 0)).unwrap();
        let new = net.add_segment(road(RoadTier::Paved), t(0, 0), t(24, 0)).unwrap();
        net.mark_charged(new, 0);
        assert!(net.graph_is_stale());
        let led = |net: &CorridorNetwork, id| net.sections_led_by(id).iter().map(|(a, b)| a.x.max(b.x)).max();
        assert_eq!(led(&net, old), Some(16));
        assert_eq!(net.sections_led_by(new), net.sections_of_its_own(new), "only the new stretch waits");
        let ids = net.bake_snapshot(0.0).edges.len();
        net.finish_works(new);
        assert!(net.sections_led_by(old).is_empty());
        let snap = net.bake_snapshot(0.0);
        assert_eq!(snap.edges.len(), ids, "sections keep their place in the graph");
        assert!(snap.edges.iter().all(|e| e.profile == RoadTier::Paved.profile_id()));
    }

    #[test]
    fn a_new_road_does_not_renumber_the_sections_before_it() {
        let mut net = CorridorNetwork::default();
        net.add_segment(CorridorKind::Rail { profile: "standard_gauge_freight".into() }, t(0, 40), t(30, 40));
        net.add_segment(gravel(), t(0, 0), t(16, 0));
        let before = net.bake_snapshot(0.0).edges;
        net.add_segment(gravel(), t(60, 60), t(90, 60));
        let after = net.bake_snapshot(0.0).edges;
        assert!(before.iter().zip(&after).all(|(a, b)| (a.id, &a.head, &a.tail) == (b.id, &b.head, &b.tail)));
    }

    #[test]
    fn roads_that_overlap_part_way_merge_there_and_part_at_the_ends() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 10), t(30, 10));
        net.add_segment(road(RoadTier::Paved), t(13, 10), t(50, 10));
        let mut xs: Vec<(u32, u32)> = net.road_spans().map(|(_, a, b)| (a.x.min(b.x), a.x.max(b.x))).collect();
        xs.sort_unstable();
        assert_eq!((xs[0].0, xs[xs.len() - 1].1), (0, 50));
        assert!(xs.windows(2).all(|w| w[0].1 == w[1].0), "end to end, none over another: {xs:?}");
        assert!(net.road_junction_tiles().is_empty());
        let paved = net.road_spans().filter(|(s, ..)| s.kind.road_tier() == Some(RoadTier::Paved));
        assert!(paved.map(|(_, a, b)| a.x.min(b.x)).min() == Some(13));
    }

    #[test]
    fn a_short_road_over_one_section_does_not_fold_the_old_one() {
        let mut net = CorridorNetwork::default();
        let old = net.add_segment(gravel(), t(0, 0), t(8, 0)).unwrap();
        net.add_segment(road(RoadTier::Paved), t(6, 0), t(2, 0));
        assert_eq!(net.segment(old).unwrap().nodes, vec![t(0, 0), t(2, 0), t(6, 0), t(8, 0)]);
        assert_eq!(net.road_spans().count(), 3);
    }

    #[test]
    fn a_side_road_still_makes_a_junction_on_a_doubled_road() {
        let mut net = CorridorNetwork::default();
        net.add_segment(gravel(), t(0, 10), t(16, 10));
        net.add_segment(road(RoadTier::Paved), t(0, 10), t(16, 10));
        net.add_segment(gravel(), t(8, 10), t(8, 30));
        assert_eq!(net.road_junction_tiles(), vec![t(8, 10)]);
    }

    #[test]
    fn a_stopped_road_keeps_the_laid_part_and_is_not_billed_again() {
        let mut net = CorridorNetwork::default();
        let id = net.add_segment(gravel(), t(0, 0), t(20, 0)).unwrap();
        net.mark_charged(id, 0);
        let before = net.segment(id).unwrap().nodes.len();
        assert!(net.keep_laid_share(id, 0.5, false));
        let seg = net.segment(id).expect("laid part stays");
        assert!(seg.nodes.len() < before && seg.nodes.len() >= 2);
        assert!(!seg.charged && !net.awaits_works(id));
    }

    /// T5 of `src/dev/handoff/inv_domain_v1.md`, for baked graphs. A loaded file is not checked for it.
    #[test]
    fn every_successor_shares_a_node_with_its_edge() {
        let rail = || CorridorKind::Rail { profile: "standard_gauge_freight".into() };
        let motorway = CorridorKind::Road { tier: RoadTier::Motorway, lanes: 4 };
        let mut net = CorridorNetwork::default();
        let first = net.add_segment(gravel(), t(0, 20), t(40, 20)).unwrap();
        net.add_segment(gravel(), t(20, 0), t(20, 40));
        net.add_segment(motorway, t(0, 30), t(40, 30));
        net.add_segment(rail(), t(10, 0), t(10, 40));
        net.add_segment(rail(), t(10, 24), t(40, 24));
        net.add_segment(road(RoadTier::Paved), t(13, 20), t(50, 20));
        net.add_segment(gravel(), t(30, 20), t(30, 10));
        for removed in [None, Some(first)] {
            if let Some(id) = removed {
                net.remove_segment(id);
            }
            let snap = net.bake_snapshot(0.0);
            assert!(snap.edges.iter().any(|e| e.successors.len() > 2), "there are junctions");
            for e in &snap.edges {
                for &s in &e.successors {
                    let next = snap.edges.iter().find(|o| o.id == s).expect("a successor is an edge");
                    let shared = [&next.head, &next.tail].into_iter().any(|n| *n == e.head || *n == e.tail);
                    assert!(shared, "{} - {} leads to {} - {}", e.head, e.tail, next.head, next.tail);
                }
            }
        }
    }

    #[test]
    fn undo_removes_only_its_own_line() {
        let mut net = CorridorNetwork::default();
        let a = net.add_segment(gravel(), t(0, 0), t(10, 0)).unwrap();
        let b = net.add_segment(gravel(), t(10, 0), t(10, 10)).unwrap();
        net.remove_segment(b);
        assert!(net.segment(a).is_some());
        assert!(net.has_node(t(10, 0)));
        assert!(!net.has_node(t(10, 10)));
    }
}
