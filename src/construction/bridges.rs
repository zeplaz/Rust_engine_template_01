//! Bridges (PLAN-ROADS-v1): a road or rail line that crosses water is a bridge of a real structure
//! type (culvert, timber beam / trestle, pontoon, Bailey, steel girder, concrete beam, steel truss,
//! stone arch — `infrastructure::bridge_types`), built in **sections** pier to pier. Each section
//! has its own integrity: a flood loads the sections it reaches, a missile damages the sections
//! near its impact, so a strike drops a span or two, not the whole bridge. Sole writer: the
//! systems here.
//!
//! - [`register_bridges_system`]: a new line's wet stretches (depth > 0.3 m at build time) become
//!   bridges, bank to bank; the type is the cheapest that fits the line and the crossing. A bridge
//!   of a line still waiting on its works does not stand: it carries nothing, and the road in water
//!   too deep to ford ([`FORD_DEPTH_M`]) under it is closed.
//! - [`bridge_flood_damage_system`]: per section, water load (depth × speed²; deck hits ×4; speed
//!   capped at a physical flood current, [`structural_current_mps`]) over
//!   the type's strength costs integrity; pontoons fail in fast current instead and ride the water.
//! - [`bridge_blast_damage_system`]: every detonation (`BlastCraterBook.recent`) damages each
//!   section by the warhead's falloff at the section, over the type's blast toughness; the impact
//!   point is kept for the deck scorch.
//! - [`bridge_fire_damage_system`]: timber (and partly pontoon / Bailey deck) sections in fire
//!   heat burn down (`burns` in the type table); rain slows it.
//! - Routing ([`BridgeBook::edge_state`]): an intact bridge carries traffic over flooded river
//!   tiles; any fallen section or water over the deck closes it. Bridges that meet in water too deep
//!   to ford are one crossing: while the next one cannot be driven, neither can the one leading to it.

use std::collections::{BTreeSet, HashSet};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::corridor_network::{CorridorKind, CorridorNetwork};
use crate::infrastructure::bridge_types::{bridge_type_preference, choose_bridge_type, BridgeCarries, BridgeType};
use crate::systems::fire::rain_mm_h_blocks_neighbor_spread;
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Water this deep (m) under a line at build time makes that stretch a bridge.
pub const BRIDGE_WATER_DEPTH_M: f32 = 0.3;
/// Water this deep (m) wears a truck with no deck under it (the order sim's wading depth).
pub const FORD_DEPTH_M: f32 = 0.4;
/// A road too deep to ford opens again once the water is below this share of [`FORD_DEPTH_M`]
/// (water jitter must not re-plan every truck).
const FORD_REOPEN_FRAC: f32 = 0.75;
/// Ground with no more water than this (m) is where a bridge deck comes ashore.
const BANK_DRY_M: f32 = 0.1;
/// Furthest (tiles) a deck reaches past the water's edge to find such ground.
const BANK_APPROACH_TILES: f32 = 2.0;
/// Decks this close (tiles) meet: a truck drives from one onto the other.
const JOINT_TILES: f32 = 0.75;
/// Slack (tiles) at a deck's ends, so rounding does not put a truck on its last metre in the water.
const DECK_END_SLACK_TILES: f32 = 0.05;
/// Structure depth under the deck top (m): water above `deck_m - DECK_DEPTH_M` hits the deck.
pub const DECK_DEPTH_M: f32 = 1.5;
/// Load past `strength` (the design flood, taken indefinitely) up to this many times `strength`
/// only scours the piers slowly; past it the structure fails within seconds.
const ULTIMATE_OVER_STRENGTH: f32 = 3.0;
/// Integrity lost per second at the ultimate load while scouring (≈ 5 min of sustained load).
const SCOUR_PER_S: f32 = 0.003;
/// Integrity lost per second per multiple of the ultimate load beyond it.
const COLLAPSE_PER_S: f32 = 0.06;
/// Water on the deck counts this much more than on the piers (broad face, debris raft).
const DECK_LOAD_MUL: f32 = 4.0;
/// Fastest flood current a structure meets (m/s): dam-break fronts run ~5–10 m/s; the solver's
/// face flux over a thin film reads far higher (up to its 50 m/s clamp), which is not a load.
pub const FLOOD_MAX_SPEED_MPS: f32 = 9.0;
/// Froude bound: open-channel flow faster than this × √(g·depth) does not persist at a pier.
const MAX_FROUDE: f32 = 1.5;

/// Current speed a structure takes from water of `depth_m` reading `raw_mps` in the solver.
#[must_use]
pub fn structural_current_mps(raw_mps: f32, depth_m: f32) -> f32 {
    raw_mps.min(FLOOD_MAX_SPEED_MPS).min(MAX_FROUDE * (9.81 * depth_m.max(0.0)).sqrt())
}
/// Most sections one bridge is split into.
const MAX_SECTIONS: usize = 64;
/// Impact marks kept per section (render scorch).
const MAX_HITS: usize = 3;

/// One span, pier to pier, as fractions `t0..t1` along the bridge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BridgeSection {
    pub t0: f32,
    pub t1: f32,
    /// 1 = whole, 0 = down.
    pub integrity: f32,
    pub fallen: bool,
    /// Impact points on this section (tile units).
    pub hits: Vec<Vec2>,
    /// Integrity lost to blasts, floods and fire so far (dump: what wore it down).
    pub blast_loss: f32,
    pub flood_loss: f32,
    pub fire_loss: f32,
    /// Fire heat on it right now (0..1; render flames / char).
    pub fire_heat: f32,
    /// What dropped it, once fallen.
    pub dropped_by: Option<BridgeDamageCause>,
}

/// What took a bridge section down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BridgeDamageCause {
    Blast,
    Flood,
    Fire,
}

impl BridgeDamageCause {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            BridgeDamageCause::Blast => "blast",
            BridgeDamageCause::Flood => "flood",
            BridgeDamageCause::Fire => "fire",
        }
    }
}

/// Clearance (m) of a grade-separation overpass above ground at the crossing.
pub const OVERPASS_CLEARANCE_M: f32 = 5.5;
/// Half-length (tiles) of the drawn overpass deck around the crossing point.
pub const OVERPASS_HALF_SPAN_TILES: f32 = 1.6;

/// One bridge: the wet part of a line, bank to bank (tile units) — or a dry overpass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BridgeRecord {
    pub segment_id: u32,
    pub a: Vec2,
    pub b: Vec2,
    pub bridge_type: BridgeType,
    /// Deck top (world m) as built; floating bridges ride the water instead.
    pub deck_m: f32,
    pub sections: Vec<BridgeSection>,
    /// Water over the deck right now (closed until it drops).
    pub overtopped: bool,
    /// Highest flood load seen (dump).
    pub peak_load: f32,
    pub rail: bool,
    /// Dry grade-separation deck (motorway crossing); not flood-registered.
    pub is_overpass: bool,
}

impl BridgeRecord {
    #[must_use]
    pub fn length_m(&self) -> f32 {
        self.a.distance(self.b) * TILE_METRES_GAMEPLAY
    }

    #[must_use]
    pub fn fallen_sections(&self) -> usize {
        self.sections.iter().filter(|s| s.fallen).count()
    }

    #[must_use]
    pub fn closed(&self) -> bool {
        self.overtopped || self.sections.iter().any(|s| s.fallen)
    }

    /// Lowest section integrity.
    #[must_use]
    pub fn integrity(&self) -> f32 {
        self.sections.iter().map(|s| s.integrity).fold(1.0, f32::min)
    }

    /// The stretch `p → q` (tile units) runs over the middle of this bridge: a line laid across it
    /// (repair). Whether a road piece is on the bridge is [`Self::stretch_on`].
    #[must_use]
    pub(super) fn carries(&self, p: Vec2, q: Vec2) -> bool {
        let d = q - p;
        let l2 = d.length_squared();
        if l2 < 1e-6 {
            return false;
        }
        let mid = (self.a + self.b) * 0.5;
        let t = ((mid - p).dot(d) / l2).clamp(0.0, 1.0);
        let along = (self.b - self.a).normalize_or_zero().dot(d.normalize_or_zero()).abs() > 0.9;
        mid.distance(p + d * t) < 0.75 && along
    }

    /// Distance (tiles) along the deck's axis from `a`; below 0 and past the length on the approaches.
    #[must_use]
    pub fn along(&self, p: Vec2) -> f32 {
        (p - self.a).dot((self.b - self.a).normalize_or_zero())
    }

    /// The part of the straight stretch `p → q` (tile units, as shares of it, ascending) that runs on
    /// this bridge between `from` and `to` tiles along its axis, when longer than `min` tiles.
    /// The one test for "this road is on this bridge": routing, trucks and drawing all ask it. A long
    /// bridge spans several road pieces, so each piece answers for its own part.
    #[must_use]
    pub fn stretch_on(&self, p: Vec2, q: Vec2, from: f32, to: f32, min: f32) -> Option<(f32, f32)> {
        let (deck, d) = (self.b - self.a, q - p);
        let len = deck.length();
        if len < 1e-3 || d.length_squared() < 1e-6 {
            return None;
        }
        let axis = deck / len;
        if axis.dot(d.normalize()).abs() <= 0.9 {
            return None;
        }
        let (s, e) = (self.along(p), self.along(q));
        let (lo, hi) = (s.min(e).max(from), s.max(e).min(to));
        if hi - lo < min {
            return None;
        }
        let mid = self.a + axis * ((lo + hi) * 0.5);
        let t = ((mid - p).dot(d) / d.length_squared()).clamp(0.0, 1.0);
        if mid.distance(p + d * t) >= 0.75 {
            return None;
        }
        let share = |x: f32| ((x - s) / (e - s)).clamp(0.0, 1.0);
        let (u, v) = (share(lo), share(hi));
        Some((u.min(v), u.max(v)))
    }

    /// Any real length of the deck lies on the straight stretch `p → q` (tile units).
    #[must_use]
    pub fn overlaps(&self, p: Vec2, q: Vec2) -> bool {
        const MIN_OVERLAP_TILES: f32 = 0.25;
        self.stretch_on(p, q, 0.0, self.a.distance(self.b), MIN_OVERLAP_TILES).is_some()
    }

    /// Length (tiles, at most `most`) of road that runs straight on past the deck end `end`, before
    /// a bend or a junction: room for a ramp that no side road meets halfway up.
    fn straight_road_past(&self, end: Vec2, out: Vec2, pieces: &[(Vec2, Vec2)], most: f32) -> f32 {
        const ON_LINE_TILES: f32 = 0.25;
        let place = |p: Vec2| ((p - end).dot(out), (p - end).perp_dot(out).abs());
        let mut stop = most;
        let mut straight = Vec::new();
        for (p, q) in pieces {
            let (p, q) = (place(*p), place(*q));
            if p.0.max(q.0) < -DECK_END_SLACK_TILES || p.0.min(q.0) > most {
                continue;
            }
            if p.1 <= ON_LINE_TILES && q.1 <= ON_LINE_TILES {
                straight.push((p.0.min(q.0), p.0.max(q.0)));
            } else {
                for e in [p, q] {
                    if e.1 <= ON_LINE_TILES && e.0 >= -DECK_END_SLACK_TILES {
                        stop = stop.min(e.0.max(0.0));
                    }
                }
            }
        }
        let mut reach = 0.0_f32;
        while reach < stop {
            let next = straight
                .iter()
                .filter(|(lo, _)| *lo <= reach + DECK_END_SLACK_TILES)
                .map(|(_, hi)| *hi)
                .fold(reach, f32::max);
            if next <= reach + 1e-4 {
                break;
            }
            reach = next;
        }
        reach.min(stop)
    }

    /// Share of the way along the deck (0..1) at `p` (tile units), when `p` is on it.
    fn deck_share(&self, p: Vec2) -> Option<f32> {
        let d = self.b - self.a;
        let t = (p - self.a).dot(d) / d.length_squared().max(1e-6);
        let slack = DECK_END_SLACK_TILES / d.length().max(1e-3);
        ((-slack..=1.0 + slack).contains(&t) && p.distance(self.point(t)) < 0.75).then_some(t.clamp(0.0, 1.0))
    }

    /// Distance (tiles) from `p` to the nearest point of the deck.
    #[must_use]
    pub fn distance_to(&self, p: Vec2) -> f32 {
        let d = self.b - self.a;
        p.distance(self.point(((p - self.a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)))
    }

    /// This deck goes on past `other`, rather than lying alongside it.
    fn leads_on_from(&self, other: &BridgeRecord) -> bool {
        [self.a, self.b].into_iter().any(|end| other.distance_to(end) > 0.25)
    }

    /// The stretch `from → to` starts or stops at an end of this deck.
    fn meets_end(&self, from: Vec2, to: Vec2) -> bool {
        [self.a, self.b].into_iter().any(|end| end.distance(from).min(end.distance(to)) <= DECK_END_SLACK_TILES)
    }

    fn deck_at(&self, p: Vec2) -> Option<DeckUnder> {
        let t = self.deck_share(p)?;
        Some(DeckUnder {
            fallen: self.sections.iter().any(|s| s.fallen && (s.t0..=s.t1).contains(&t)),
            top_m: (!self.is_overpass && !self.bridge_type.spec().floating).then_some(self.deck_m),
        })
    }

    /// Bank (tile units, one tile past the deck) a truck at `p` can still drive to: no fallen
    /// section on the way, no water over the deck, and not `shut` itself. Nearest first.
    #[must_use]
    pub fn way_off(&self, p: Vec2, shut: &dyn Fn(Vec2) -> bool) -> Option<Vec2> {
        let t = self.deck_share(p).filter(|_| !self.overtopped)?;
        let clear = |lo: f32, hi: f32| !self.sections.iter().any(|s| s.fallen && s.t0 < hi && s.t1 > lo);
        let out = (self.b - self.a).normalize_or_zero();
        let banks = [(t, clear(0.0, t), self.a - out), (1.0 - t, clear(t, 1.0), self.b + out)];
        banks.into_iter().filter(|b| b.1 && !shut(b.2)).min_by(|x, y| x.0.total_cmp(&y.0)).map(|b| b.2)
    }

    fn point(&self, t: f32) -> Vec2 {
        self.a + (self.b - self.a) * t
    }
}

/// How routing treats a transport edge that runs over a bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeEdgeState {
    /// Carried over the water (flooded river tiles under it do not block).
    Open,
    /// A section is down or water is over the deck.
    Closed,
}

/// What a deck meets at one of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeckEnd {
    /// The road, which runs straight on for `room` tiles.
    Road { room: f32 },
    /// Another deck: both meet at this deck height (world m).
    Deck { top_m: f32 },
}

/// The bridge deck a truck is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckUnder {
    /// The section it is on is down.
    pub fallen: bool,
    /// Deck top (world m) that water must rise over; `None` where water cannot (overpass, floating).
    pub top_m: Option<f32>,
}

/// All bridges. Sole writer: this module's systems.
#[derive(Resource, Debug, Default, Clone)]
pub struct BridgeBook {
    pub bridges: Vec<BridgeRecord>,
    /// Bumps when a bridge appears, goes, or a section's state changes (routes re-plan, render).
    pub revision: u64,
    /// Lines whose water bridges are not built yet (their works still wait for material).
    unbuilt: HashSet<u32>,
    /// Points (tile units) under an unbuilt deck, too deep to ford, that no standing deck carries.
    deep: Vec<Vec2>,
    /// Ends (line, tile units) of sound bridges that stop in deep water because the bridge they
    /// lead onto cannot be driven. The whole bridge is closed until it can.
    dead_ends: Vec<(u32, Vec2)>,
    /// Lines whose crossings are decided, with or without a bridge: a later flood makes no new one.
    surveyed: BTreeSet<u32>,
}

/// The part of [`BridgeBook`] a play save keeps. Whole bridges, not only their damage: type, ends
/// and deck come from the water at build time, which is gone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedBridges {
    pub bridges: Vec<BridgeRecord>,
    pub surveyed: BTreeSet<u32>,
}

impl BridgeBook {
    #[must_use]
    pub fn to_save(&self) -> SavedBridges {
        SavedBridges { bridges: self.bridges.clone(), surveyed: self.surveyed.clone() }
    }

    /// Replaces every bridge by a loaded save's (after the network). Lines the save did not survey
    /// get their bridges like new ones; what is closed follows from the water.
    pub fn restore(&mut self, saved: SavedBridges, network: &CorridorNetwork) {
        let SavedBridges { mut bridges, mut surveyed } = saved;
        bridges.retain(|b| network.segment(b.segment_id).is_some());
        surveyed.retain(|id| network.segment(*id).is_some());
        let unbuilt = bridges
            .iter()
            .filter(|b| !b.is_overpass && network.awaits_works(b.segment_id))
            .map(|b| b.segment_id)
            .collect();
        let revision = self.revision.wrapping_add(1);
        *self = Self { bridges, revision, unbuilt, surveyed, ..Self::default() };
    }

    /// Which water bridges stand (`awaits_works(segment)` = not yet), and where the water under an
    /// unbuilt one is too deep to drive. Bumps the revision when either changes.
    fn update_standing(&mut self, awaits_works: &dyn Fn(u32) -> bool, depth: &dyn Fn(IVec2) -> f32) {
        let unbuilt: HashSet<u32> = self
            .bridges
            .iter()
            .filter(|b| !b.is_overpass && awaits_works(b.segment_id))
            .map(|b| b.segment_id)
            .collect();
        let mut deep = Vec::new();
        for b in self.bridges.iter().filter(|b| !b.is_overpass && unbuilt.contains(&b.segment_id)) {
            let n = (b.a.distance(b.b) / 0.5).ceil().max(1.0) as usize;
            for k in 0..=n {
                let p = b.point(k as f32 / n as f32);
                let limit = FORD_DEPTH_M * if self.deep.contains(&p) { FORD_REOPEN_FRAC } else { 1.0 };
                let carried = || {
                    self.bridges
                        .iter()
                        .any(|s| !s.is_overpass && !unbuilt.contains(&s.segment_id) && s.deck_share(p).is_some())
                };
                if depth(p.floor().as_ivec2()) >= limit && !carried() {
                    deep.push(p);
                }
            }
        }
        let dead_ends = self.find_dead_ends(&unbuilt, depth);
        if unbuilt != self.unbuilt || deep != self.deep || dead_ends != self.dead_ends {
            self.unbuilt = unbuilt;
            self.deep = deep;
            self.dead_ends = dead_ends;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Ends of sound water bridges that meet others in deep water, none of which can be driven on.
    /// A bridge closed this way closes the one before it in turn.
    fn find_dead_ends(&self, unbuilt: &HashSet<u32>, depth: &dyn Fn(IVec2) -> f32) -> Vec<(u32, Vec2)> {
        let water: Vec<&BridgeRecord> = self.bridges.iter().filter(|b| !b.is_overpass).collect();
        let mut drivable: Vec<bool> =
            water.iter().map(|b| !unbuilt.contains(&b.segment_id) && !b.closed()).collect();
        let mut out = Vec::new();
        if drivable.iter().all(|d| *d) {
            return out;
        }
        loop {
            let before = out.len();
            for (i, b) in water.iter().enumerate() {
                if !drivable[i] {
                    continue;
                }
                for end in [b.a, b.b] {
                    let was = self.dead_ends.contains(&(b.segment_id, end));
                    let limit = FORD_DEPTH_M * if was { FORD_REOPEN_FRAC } else { 1.0 };
                    if depth(end.floor().as_ivec2()) < limit {
                        continue;
                    }
                    let mut onward = water
                        .iter()
                        .enumerate()
                        .filter(|(k, o)| {
                            *k != i && o.rail == b.rail && o.distance_to(end) < JOINT_TILES && o.leads_on_from(b)
                        })
                        .map(|(k, _)| drivable[k])
                        .peekable();
                    if onward.peek().is_some() && !onward.any(|d| d) {
                        out.push((b.segment_id, end));
                    }
                }
                if out.iter().any(|(id, end)| *id == b.segment_id && (*end == b.a || *end == b.b)) {
                    drivable[i] = false;
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// This sound bridge stops at another one that cannot be driven, in deep water.
    fn is_dead_end(&self, b: &BridgeRecord) -> bool {
        !b.is_overpass && self.dead_ends.iter().any(|(id, end)| *id == b.segment_id && (*end == b.a || *end == b.b))
    }

    fn standing(&self) -> impl Iterator<Item = &BridgeRecord> {
        self.bridges.iter().filter(|b| !self.unbuilt.contains(&b.segment_id))
    }

    /// State of the edge `p → q` (tile centres) if any of it runs over a standing bridge, or
    /// through water too deep to ford where its bridge is not built.
    #[must_use]
    pub fn edge_state(&self, p: Vec2, q: Vec2) -> Option<BridgeEdgeState> {
        let d = q - p;
        let on_edge = |x: &Vec2| x.distance(p + d * ((*x - p).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0)) < 0.25;
        if self.deep.iter().any(on_edge) {
            return Some(BridgeEdgeState::Closed);
        }
        let mut out = None;
        for b in self.standing().filter(|b| b.overlaps(p, q)) {
            if b.closed() || self.is_dead_end(b) {
                return Some(BridgeEdgeState::Closed);
            }
            out = Some(BridgeEdgeState::Open);
        }
        out
    }

    /// The deck under a truck at `p` driving the stretch `from → to` (tile units). A truck held at
    /// the end of a deck already has the next stretch ahead of it, but still stands on this one.
    #[must_use]
    pub fn deck_under(&self, p: Vec2, from: Vec2, to: Vec2) -> Option<DeckUnder> {
        self.standing().filter(|b| b.overlaps(from, to) || b.meets_end(from, to)).find_map(|b| b.deck_at(p))
    }

    /// The water bridge under a truck that stands at `p` without a stretch to drive (between jobs).
    #[must_use]
    pub fn deck_at(&self, p: Vec2) -> Option<DeckUnder> {
        self.standing().filter(|b| !b.is_overpass).find_map(|b| b.deck_at(p))
    }

    /// The bank a truck standing on a deck at `p` can still drive to ([`BridgeRecord::way_off`]).
    /// A bank that is `shut` or in deep water is no way off a standing deck: the truck takes the
    /// other one, or stays. Nor is the end where the next bridge cannot be driven. Where the deck is not built there is nothing to fall or flood: it
    /// leaves by the nearer end, preferring one that is not itself in deep water. A bank on a sound
    /// standing deck is dry, whatever flows under it.
    #[must_use]
    pub fn way_off(&self, p: Vec2, shut: &dyn Fn(Vec2) -> bool) -> Option<Vec2> {
        let wet = |bank: Vec2| shut(bank) || self.deep.iter().any(|d| d.distance(bank) <= 0.5);
        if self.standing().any(|b| b.deck_share(p).is_some()) {
            return self.standing().find_map(|b| {
                // A bank is one tile past its end of the deck.
                let dead = |bank: Vec2| {
                    self.dead_ends.iter().any(|(id, end)| *id == b.segment_id && end.distance(bank) < 1.1)
                };
                b.way_off(p, &|bank| wet(bank) || dead(bank))
            });
        }
        let carried = |bank: Vec2| {
            self.standing().any(|b| !b.is_overpass && !b.closed() && b.deck_share(bank).is_some())
        };
        let wet = |bank: Vec2| !carried(bank) && wet(bank);
        self.bridges
            .iter()
            .filter(|b| self.unbuilt.contains(&b.segment_id))
            .filter_map(|b| b.deck_share(p).map(|t| (b, t)))
            .flat_map(|(b, t)| {
                let out = (b.b - b.a).normalize_or_zero();
                [(t * b.a.distance(b.b), b.a - out), ((1.0 - t) * b.a.distance(b.b), b.b + out)]
            })
            .min_by(|x, y| wet(x.1).cmp(&wet(y.1)).then(x.0.total_cmp(&y.0)))
            .map(|(_, bank)| bank)
    }

    /// An earlier bridge covers the same crossing (a road laid over an older bridge): only that one
    /// is drawn, along its whole length.
    #[must_use]
    pub fn is_shadowed(&self, i: usize) -> bool {
        let b = &self.bridges[i];
        let covers = |x: &BridgeRecord, y: &BridgeRecord| [y.a, y.b].into_iter().all(|end| x.distance_to(end) < JOINT_TILES);
        self.bridges[..i].iter().any(|o| o.is_overpass == b.is_overpass && (covers(o, b) || covers(b, o)))
    }

    /// What bridge `i` meets at its `a` and `b` ends, given the road `pieces` (tile units). Room for
    /// a ramp is at most `most` tiles, and half the gap to the next bridge.
    #[must_use]
    pub fn deck_ends(&self, i: usize, pieces: &[(Vec2, Vec2)], most: f32) -> [DeckEnd; 2] {
        let b = &self.bridges[i];
        let axis = (b.b - b.a).normalize_or_zero();
        [(b.a, -axis), (b.b, axis)].map(|(end, out)| {
            let mut most = most;
            for (k, o) in self.bridges.iter().enumerate() {
                let far = o.distance_to(end) > most.max(JOINT_TILES) * 2.0;
                if k == i || o.is_overpass || b.is_overpass || far || self.is_shadowed(k) {
                    continue;
                }
                let past = [o.a, o.b].map(|p| (p - end).dot(out));
                if o.rail == b.rail && o.distance_to(end) < JOINT_TILES && past[0].max(past[1]) > JOINT_TILES {
                    return DeckEnd::Deck { top_m: b.deck_m.min(o.deck_m) };
                }
                for (p, x) in [o.a, o.b].into_iter().zip(past) {
                    if x > 0.0 && (p - end).perp_dot(out).abs() < JOINT_TILES {
                        most = most.min(x * 0.5);
                    }
                }
            }
            DeckEnd::Road { room: b.straight_road_past(end, out, pieces, most) }
        })
    }
}

fn centre(t: crate::strategic::BuildSiteTile) -> Vec2 {
    Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5)
}

/// What a line carries, for the bridge type choice.
#[must_use]
pub fn bridge_carries(kind: &CorridorKind) -> BridgeCarries {
    match kind {
        CorridorKind::Rail { .. } => BridgeCarries::Rail,
        CorridorKind::Road { tier, .. } => BridgeCarries::Road(*tier),
    }
}

/// A wet run along a line: bank-to-bank ends, highest water surface (world m), deepest water (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WetRun {
    pub a: Vec2,
    pub b: Vec2,
    pub top_m: f32,
    pub depth_m: f32,
    /// Fastest structural current along the run (m/s) when it was surveyed.
    pub current_mps: f32,
}

/// Wet runs along `points` (tile units). `depth(tile)`, `surface(tile)`.
#[must_use]
pub fn wet_runs(
    points: &[Vec2],
    depth: &dyn Fn(IVec2) -> f32,
    surface: &dyn Fn(IVec2) -> Option<f32>,
    flow: &dyn Fn(IVec2) -> Vec2,
) -> Vec<WetRun> {
    let mut out = Vec::new();
    let mut run: Option<WetRun> = None;
    // Last place shallow enough to need no bridge, last dry one, and where the run left deep water.
    let (mut bank, mut dry, mut shore): (Option<Vec2>, Option<Vec2>, Option<Vec2>) = (None, None, None);
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = (a.distance(b) / 0.5).ceil().max(1.0) as usize;
        for k in 0..=n {
            let p = a + (b - a) * (k as f32 / n as f32);
            let t = IVec2::new(p.x.floor() as i32, p.y.floor() as i32);
            let d = depth(t);
            if d > BRIDGE_WATER_DEPTH_M {
                shore = None;
                let s = surface(t).unwrap_or(f32::NEG_INFINITY);
                let v = structural_current_mps(flow(t).length(), d);
                let a = bank.map_or(p, |bank| {
                    let back = dry.unwrap_or(points[0]);
                    if back.distance(bank) <= BANK_APPROACH_TILES { back } else { bank }
                });
                let r = run.get_or_insert(WetRun { a, b: p, top_m: s, depth_m: d, current_mps: v });
                r.top_m = r.top_m.max(s);
                r.depth_m = r.depth_m.max(d);
                r.current_mps = r.current_mps.max(v);
            } else {
                if run.is_some() {
                    let left = *shore.get_or_insert(p);
                    if d <= BANK_DRY_M || p.distance(left) >= BANK_APPROACH_TILES {
                        if let Some(mut r) = run.take() {
                            r.b = p;
                            out.push(r);
                        }
                    }
                }
                bank = Some(p);
                if d <= BANK_DRY_M {
                    dry = Some(p);
                }
            }
        }
    }
    if let (Some(mut r), Some(&end)) = (run, points.last()) {
        r.b = end;
        out.push(r);
    }
    out
}

/// Sections of a bridge of `length_m` built as `t`: one per pier span.
#[must_use]
pub fn bridge_sections(t: BridgeType, length_m: f32) -> Vec<BridgeSection> {
    let n = ((length_m / t.spec().span_m.max(1.0)).ceil() as usize).clamp(1, MAX_SECTIONS);
    (0..n)
        .map(|k| BridgeSection {
            t0: k as f32 / n as f32,
            t1: (k + 1) as f32 / n as f32,
            integrity: 1.0,
            fallen: false,
            hits: Vec::new(),
            blast_loss: 0.0,
            flood_loss: 0.0,
            fire_loss: 0.0,
            fire_heat: 0.0,
            dropped_by: None,
        })
        .collect()
}

/// The bridge a wet run of a line becomes.
#[must_use]
pub fn bridge_for_run(segment_id: u32, kind: &CorridorKind, run: WetRun, bank_ground_m: f32, pref: Option<BridgeType>) -> BridgeRecord {
    let carries = bridge_carries(kind);
    let length_m = run.a.distance(run.b) * TILE_METRES_GAMEPLAY;
    let fits = |t: &BridgeType| {
        let s = t.spec();
        bridge_type_preference(carries).contains(t)
            && length_m <= s.max_length_m * 1.1
            && (s.floating || run.depth_m <= s.max_depth_m * 1.1)
            && crate::infrastructure::bridge_types::current_allows(*t, run.current_mps)
            && crate::infrastructure::bridge_types::floating_is_last_resort(carries, *t, length_m, run.depth_m)
    };
    let bridge_type = pref
        .filter(fits)
        .or_else(|| choose_bridge_type(carries, length_m, run.depth_m, run.current_mps))
        .unwrap_or_else(|| *bridge_type_preference(carries).last().expect("every line has a type"));
    let spec = bridge_type.spec();
    let water = if run.top_m.is_finite() { run.top_m } else { bank_ground_m };
    let deck_m = if spec.floating { water + 0.5 } else { bank_ground_m.max(water + spec.clearance_m + DECK_DEPTH_M) };
    BridgeRecord {
        segment_id,
        a: run.a,
        b: run.b,
        bridge_type,
        deck_m,
        sections: bridge_sections(bridge_type, length_m),
        overtopped: false,
        peak_load: 0.0,
        rail: kind.is_rail(),
        is_overpass: false,
    }
}

/// Proper crossing of `a→b` and `c→d` (inner parameters only).
#[must_use]
pub fn line_crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let r = b - a;
    let s = d - c;
    let den = r.perp_dot(s);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    let inner = |x: f32| (0.02..=0.98).contains(&x);
    (inner(t) && inner(u)).then_some((t, u))
}

/// Dry overpass where a non-limited road/rail crosses a limited-access (motorway) line.
#[must_use]
pub fn overpass_for_crossing(
    segment_id: u32,
    kind: &CorridorKind,
    a: Vec2,
    b: Vec2,
    t_along: f32,
    ground_m: f32,
) -> BridgeRecord {
    let along = (b - a).normalize_or_zero();
    let mid = a + (b - a) * t_along;
    let half = along * OVERPASS_HALF_SPAN_TILES;
    let (pa, pb) = (mid - half, mid + half);
    let length_m = pa.distance(pb) * TILE_METRES_GAMEPLAY;
    let bridge_type = BridgeType::PrestressedConcrete;
    BridgeRecord {
        segment_id,
        a: pa,
        b: pb,
        bridge_type,
        deck_m: ground_m + OVERPASS_CLEARANCE_M,
        sections: bridge_sections(bridge_type, length_m.max(8.0)),
        overtopped: false,
        peak_load: 0.0,
        rail: kind.is_rail(),
        is_overpass: true,
    }
}

/// B-3: restore fallen / worn sections (roads-scoped repair; full rubble D-7 still deferred).
pub fn repair_bridge_record(b: &mut BridgeRecord) -> u32 {
    let mut n = 0u32;
    for s in &mut b.sections {
        if s.fallen || s.integrity < 0.999 {
            s.fallen = false;
            s.integrity = 1.0;
            s.dropped_by = None;
            s.fire_heat = 0.0;
            s.blast_loss = 0.0;
            s.flood_loss = 0.0;
            s.fire_loss = 0.0;
            s.hits.clear();
            n = n.saturating_add(1);
        }
    }
    b.overtopped = false;
    n
}

/// A water bridge on `segment_id` is still under the flood: its repair waits.
#[must_use]
pub fn repair_waits_for_water(book: &BridgeBook, segment_id: u32) -> bool {
    book.bridges.iter().any(|b| b.segment_id == segment_id && !b.is_overpass && b.overtopped)
}

/// Road line across the deck of `b` that still waits for its material.
#[must_use]
pub fn line_on_order(network: &CorridorNetwork, b: &BridgeRecord) -> Option<u32> {
    network
        .segments
        .iter()
        .find(|s| {
            !s.kind.is_rail() && network.awaits_works(s.id) && s.spans().any(|(p, q)| b.overlaps(centre(p), centre(q)))
        })
        .map(|s| s.id)
}

/// The order that rebuilds a fallen road bridge: the road laid over it again, billed, hauled and
/// built like any other line. The road card and the AI both use it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BridgeRebuild {
    pub a: crate::strategic::BuildSiteTile,
    pub b: crate::strategic::BuildSiteTile,
    pub tier: crate::infrastructure::RoadTier,
    /// The type that fell.
    pub bridge: BridgeType,
    /// Faction the road belongs to.
    pub owner_slot: u8,
}

/// The rebuild of `b`: the stretch of its own line from before the deck to past it. `None` while it
/// stands, water is over the deck or a road is already on order across it.
#[must_use]
pub fn bridge_rebuild(network: &CorridorNetwork, b: &BridgeRecord) -> Option<BridgeRebuild> {
    if b.is_overpass || b.rail || b.overtopped || b.fallen_sections() == 0 || line_on_order(network, b).is_some() {
        return None;
    }
    let seg = network.segment(b.segment_id)?;
    let tier = seg.kind.road_tier()?;
    let under: Vec<bool> = seg.spans().map(|(p, q)| b.overlaps(centre(p), centre(q))).collect();
    let mut first = under.iter().position(|u| *u)?;
    let mut last = under.iter().rposition(|u| *u)? + 1;
    // A node on the deck or at its foot: take the next one out.
    let len = b.a.distance(b.b);
    let clear = |n: crate::strategic::BuildSiteTile| {
        let along = b.along(centre(n));
        along < -1.0 || along > len + 1.0
    };
    if first > 0 && !clear(seg.nodes[first]) {
        first -= 1;
    }
    if last + 1 < seg.nodes.len() && !clear(seg.nodes[last]) {
        last += 1;
    }
    Some(BridgeRebuild { a: seg.nodes[first], b: seg.nodes[last], tier, bridge: b.bridge_type, owner_slot: seg.owner_slot })
}

impl BridgeRebuild {
    fn intent_type(&self) -> super::construction_pipeline::ConstructionType {
        super::construction_pipeline::ConstructionType::RoadSegment { head: self.a, tail: self.b, tier: self.tier }
    }

    /// Material the order will be billed (cargo, units).
    #[must_use]
    pub fn bill(&self, network: &CorridorNetwork, bridges: &BridgeBook) -> Vec<(String, f32)> {
        let kind = CorridorKind::Road { tier: self.tier, lanes: self.tier.spec().lanes_default };
        super::corridor_works::bill_if_laid(network, bridges, kind, self.a, self.b)
    }

    /// The order waits in the plan queue for the build step.
    #[must_use]
    pub fn queued(&self, queue: &super::construction_pipeline::ConstructionPlanQueue) -> bool {
        use super::construction_pipeline::ConstructionStatus as S;
        queue.plans.iter().any(|p| {
            matches!(p.status, S::Requested | S::Validated | S::Building) && p.intent.entity_type == self.intent_type()
        })
    }

    /// Queues the order, once.
    pub fn queue(&self, queue: &mut super::construction_pipeline::ConstructionPlanQueue) {
        if self.queued(queue) {
            return;
        }
        queue.enqueue(super::construction_pipeline::ConstructionIntent {
            entity_type: self.intent_type(),
            world_position: (centre(self.a) + centre(self.b)) * 0.5,
            rotation: 0.0,
        });
        if let Some(plan) = queue.plans.last_mut() {
            plan.charged = true;
            plan.owner_slot = self.owner_slot;
            plan.bridge = Some(self.bridge);
        }
    }
}

/// Segment ids waiting for a bridge rebuild (UI / AI / upgrade).
#[derive(Resource, Debug, Default, Clone)]
pub struct BridgeRepairQueue {
    pub segment_ids: Vec<u32>,
    /// Lines that had their material at the last look; `None` before the first one.
    supplied: Option<HashSet<u32>>,
}

impl BridgeRepairQueue {
    /// Replaces the queue by a loaded save's. The loaded lines are not newly laid: they repair nothing.
    pub fn restore(&mut self, segment_ids: Vec<u32>) {
        *self = Self { segment_ids, supplied: None };
    }

    pub fn enqueue(&mut self, segment_id: u32) {
        if !self.segment_ids.contains(&segment_id) {
            self.segment_ids.push(segment_id);
        }
    }
}

/// A line laid over a fallen water bridge rebuilds it (its own line, or an upgrade over it) once
/// that line has its material. Other changes to the network leave the bridge as it is; one still
/// under the flood is queued and waits in [`apply_bridge_repairs_system`].
pub fn enqueue_bridge_repair_on_corridor_revision_system(
    network: Res<CorridorNetwork>,
    book: Res<BridgeBook>,
    mut queue: ResMut<BridgeRepairQueue>,
    mut last_rev: Local<u64>,
) {
    if network.revision == *last_rev {
        return;
    }
    *last_rev = network.revision;
    let now: HashSet<u32> = network.segments.iter().map(|s| s.id).filter(|id| !network.awaits_works(*id)).collect();
    let Some(before) = queue.supplied.replace(now.clone()) else {
        return; // the lines found at the start are not newly laid
    };
    for seg in network.segments.iter().filter(|s| now.contains(&s.id) && !before.contains(&s.id)) {
        for b in book.bridges.iter().filter(|b| !b.is_overpass && b.rail == seg.kind.is_rail() && b.fallen_sections() > 0) {
            if seg.spans().any(|(p, q)| b.carries(centre(p), centre(q))) {
                queue.enqueue(b.segment_id);
            }
        }
    }
}

/// Drain [`BridgeRepairQueue`] into restored sections (sole writer of repair).
///
/// **D-7 / B-3 labour+materials gate:** if the segment still has an open
/// [`super::corridor_works::CorridorWorks`] bill, wait until `delivered_ratio() >= 1.0`
/// (Labour auto-delivers; hauled materials must arrive). Segments with no works row
/// (uncharged world bridges) repair immediately.
pub fn apply_bridge_repairs_system(
    mut queue: ResMut<BridgeRepairQueue>,
    mut book: ResMut<BridgeBook>,
    works: Option<Res<super::corridor_works::CorridorWorksBook>>,
) {
    if queue.segment_ids.is_empty() {
        return;
    }
    let ids = std::mem::take(&mut queue.segment_ids);
    let mut deferred = Vec::new();
    let mut changed = false;
    for id in ids {
        if let Some(works) = works.as_ref() {
            if let Some(w) = works.works.get(&id) {
                if !w.closed && w.delivered_ratio() + 1e-3 < 1.0 {
                    deferred.push(id);
                    continue;
                }
            }
        }
        // Crews do not rebuild into the flood that dropped the spans: wait for the water.
        if repair_waits_for_water(&book, id) {
            deferred.push(id);
            continue;
        }
        for b in book.bridges.iter_mut().filter(|b| b.segment_id == id) {
            if repair_bridge_record(b) > 0 {
                changed = true;
                bevy::log::info!(
                    target: "construction::bridges",
                    segment = id,
                    overpass = b.is_overpass,
                    "bridge sections repaired"
                );
            }
        }
    }
    for id in deferred {
        queue.enqueue(id);
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// New lines that cross water become bridges; removed lines lose theirs.
pub fn register_bridges_system(
    network: Res<CorridorNetwork>,
    water: WaterTileProbe,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    mut book: ResMut<BridgeBook>,
) {
    let live: HashSet<u32> = network.segments.iter().map(|s| s.id).collect();
    let before = book.bridges.len();
    book.bridges.retain(|b| live.contains(&b.segment_id));
    book.surveyed.retain(|id| live.contains(id));
    let mut changed = book.bridges.len() != before;
    if water.ready() {
        let ground = |p: Vec2| match params.as_deref() {
            Some(pr) => super::terrain_conform::sample_height_norm(p.x, p.y, pr, heights.as_deref()) * pr.elevation_range_m,
            None => 0.0,
        };
        let depth = |t: IVec2| water.depth_m(t);
        let surface = |t: IVec2| water.surface_m(t);
        let flow = |t: IVec2| water.flow(t);
        let fresh: Vec<&super::corridor_network::CorridorSegment> =
            network.segments.iter().filter(|s| !book.surveyed.contains(&s.id)).collect();
        for seg in fresh {
            book.surveyed.insert(seg.id);
            let pts: Vec<Vec2> = seg.nodes.iter().copied().map(centre).collect();
            for run in wet_runs(&pts, &depth, &surface, &flow) {
                let banks = ground(run.a).max(ground(run.b));
                book.bridges.push(bridge_for_run(seg.id, &seg.kind, run, banks, seg.bridge_pref));
                changed = true;
            }
        }
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
    if water.ready() {
        book.update_standing(&|id| network.awaits_works(id), &|t| water.depth_m(t));
    }
}

/// Grade-separation decks where a road/rail crosses a motorway without sharing a node (RD-9).
pub fn register_overpasses_system(
    network: Res<CorridorNetwork>,
    params: Option<Res<WorldGenParams>>,
    heights: Option<Res<WorldGenDenseTerrainCache>>,
    mut book: ResMut<BridgeBook>,
    mut fingerprint: Local<u64>,
) {
    let fp = network.revision ^ (network.segments.len() as u64) << 32;
    if fp == *fingerprint {
        return;
    }
    *fingerprint = fp;

    let before = book.bridges.len();
    book.bridges.retain(|b| !b.is_overpass || network.segments.iter().any(|s| s.id == b.segment_id));
    let mut changed = book.bridges.len() != before;

    let ground = |p: Vec2| match params.as_deref() {
        Some(pr) => {
            super::terrain_conform::sample_height_norm(p.x, p.y, pr, heights.as_deref()) * pr.elevation_range_m
        }
        None => 0.0,
    };

    let segs: Vec<&super::corridor_network::CorridorSegment> = network.segments.iter().collect();
    for lower in &segs {
        // Limited-access (motorway) stays at grade; the crossing line gets the elevated deck.
        if !lower.kind.limited_access() {
            continue;
        }
        let low_pts: Vec<Vec2> = lower.nodes.iter().copied().map(centre).collect();
        for upper in &segs {
            if upper.id == lower.id || upper.kind.limited_access() {
                continue;
            }
            let up_pts: Vec<Vec2> = upper.nodes.iter().copied().map(centre).collect();
            for w_u in up_pts.windows(2) {
                for w_l in low_pts.windows(2) {
                    let Some((t, _)) = line_crossing(w_u[0], w_u[1], w_l[0], w_l[1]) else {
                        continue;
                    };
                    let mid = w_u[0] + (w_u[1] - w_u[0]) * t;
                    let exists = book.bridges.iter().any(|b| {
                        b.is_overpass
                            && b.segment_id == upper.id
                            && ((b.a + b.b) * 0.5).distance(mid) < OVERPASS_HALF_SPAN_TILES
                    });
                    if exists {
                        continue;
                    }
                    book.bridges.push(overpass_for_crossing(
                        upper.id,
                        &upper.kind,
                        w_u[0],
                        w_u[1],
                        t,
                        ground(mid),
                    ));
                    changed = true;
                }
            }
        }
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Flood load on the stretch `t0..t1` of a bridge and whether the water reaches its deck.
#[must_use]
pub fn section_water_load(
    b: &BridgeRecord,
    t0: f32,
    t1: f32,
    depth: &dyn Fn(IVec2) -> f32,
    surface: &dyn Fn(IVec2) -> Option<f32>,
    flow: &dyn Fn(IVec2) -> Vec2,
) -> (f32, bool, f32) {
    let spec = b.bridge_type.spec();
    let exposure = spec.pier_exposure(b.length_m());
    let soffit = b.deck_m - DECK_DEPTH_M;
    let n = (((t1 - t0) * b.a.distance(b.b)) / 0.5).ceil().max(1.0) as usize;
    let (mut load, mut over, mut vmax) = (0.0_f32, false, 0.0_f32);
    for k in 0..=n {
        let p = b.point(t0 + (t1 - t0) * (k as f32 / n as f32));
        let t = IVec2::new(p.x.floor() as i32, p.y.floor() as i32);
        let d = depth(t);
        if d <= 0.0 {
            continue;
        }
        let v = structural_current_mps(flow(t).length(), d);
        let v2 = v * v;
        vmax = vmax.max(v);
        let mut l = d * v2 * exposure;
        if !spec.floating {
            if let Some(s) = surface(t) {
                if s > soffit {
                    over = true;
                    l += DECK_LOAD_MUL * spec.overtop_damage_mul * (s - soffit) * v2.max(1.0);
                }
            }
        }
        load = load.max(l);
    }
    (load, over, vmax)
}

/// Integrity after `dt_s` seconds of flood: load over strength (fixed), or current over the
/// pontoon's limit (floating).
#[must_use]
pub fn flood_integrity_after(t: BridgeType, integrity: f32, load: f32, current_mps: f32, dt_s: f32) -> f32 {
    let spec = t.spec();
    let rate = if spec.floating {
        (current_mps / spec.max_current_mps.max(0.1) - 1.0).max(0.0) * 3.0 * COLLAPSE_PER_S
    } else {
        // Real bridges: a design flood does nothing, a bigger one scours the piers over minutes,
        // a dam-break wall well past the design load takes a span out at once.
        let strength = spec.strength.max(1e-3);
        let ultimate = strength * ULTIMATE_OVER_STRENGTH;
        if load <= strength {
            0.0
        } else if load <= ultimate {
            SCOUR_PER_S * (load - strength) / (ultimate - strength)
        } else {
            SCOUR_PER_S + COLLAPSE_PER_S * (load / ultimate)
        }
    };
    (integrity - rate * dt_s).max(0.0)
}

/// Floods wear bridge sections down (sim time).
pub fn bridge_flood_damage_system(
    water: WaterTileProbe,
    sim_time: Option<Res<crate::systems::sim_control::SimTimeMicros>>,
    mut book: ResMut<BridgeBook>,
    mut last: Local<Option<u64>>,
) {
    let Some(now) = sim_time.map(|t| t.0) else {
        return;
    };
    let dt_s = last.map_or(0.0, |l| now.saturating_sub(l) as f32 / 1_000_000.0).min(60.0);
    *last = Some(now);
    if dt_s <= 0.0 || book.bridges.is_empty() || !water.seeded() {
        return;
    }
    let depth = |t: IVec2| water.depth_m(t);
    let surface = |t: IVec2| water.surface_m(t);
    let flow = |t: IVec2| water.flow(t);
    let mut changed = false;
    for i in 0..book.bridges.len() {
        if book.bridges[i].is_overpass || book.unbuilt.contains(&book.bridges[i].segment_id) {
            continue;
        }
        let rec = book.bridges[i].clone();
        let mut over_any = false;
        let mut peak = rec.peak_load;
        let mut sections = rec.sections.clone();
        for s in sections.iter_mut() {
            let (load, over, v) = section_water_load(&rec, s.t0, s.t1, &depth, &surface, &flow);
            // Fallen spans count too: a washed-out bridge stays "overtopped" until the water
            // drops, so its repair waits for that instead of re-building into the flood.
            over_any |= over;
            if s.fallen {
                continue;
            }
            peak = peak.max(load);
            let after = flood_integrity_after(rec.bridge_type, s.integrity, load, v, dt_s);
            s.flood_loss += s.integrity - after;
            s.integrity = after;
            if s.integrity <= 0.0 {
                s.fallen = true;
                s.dropped_by = Some(BridgeDamageCause::Flood);
                changed = true;
                bevy::log::info!(target: "construction::bridges", segment = rec.segment_id, kind = rec.bridge_type.label(), "bridge section washed out");
            }
        }
        let b = &mut book.bridges[i];
        if b.overtopped != over_any {
            b.overtopped = over_any;
            changed = true;
        }
        b.peak_load = peak;
        b.sections = sections;
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

/// One detonation applied to every bridge section (pure core). Returns whether anything fell.
pub fn apply_blast_to_bridges(book: &mut BridgeBook, centre_tiles: Vec2, radius_m: f32, damage: f32) -> bool {
    let mut fell = false;
    let BridgeBook { bridges, unbuilt, .. } = book;
    for b in bridges.iter_mut().filter(|b| !unbuilt.contains(&b.segment_id)) {
        let tough = b.bridge_type.spec().blast_toughness.max(1.0);
        let (a, d) = (b.a, b.b - b.a);
        for s in b.sections.iter_mut().filter(|s| !s.fallen) {
            let (p, q) = (a + d * s.t0, a + d * s.t1);
            let pq = q - p;
            let t = if pq.length_squared() < 1e-6 { 0.0 } else { ((centre_tiles - p).dot(pq) / pq.length_squared()).clamp(0.0, 1.0) };
            let near = p + pq * t;
            let dist_m = near.distance(centre_tiles) * TILE_METRES_GAMEPLAY;
            let fall = super::blast_radius_falloff(dist_m, radius_m);
            if fall <= 0.0 {
                continue;
            }
            let after = (s.integrity - damage * fall / tough).max(0.0);
            s.blast_loss += s.integrity - after;
            s.integrity = after;
            if fall > 0.3 && s.hits.len() < MAX_HITS {
                s.hits.push(near);
            }
            if s.integrity <= 0.0 {
                s.fallen = true;
                s.dropped_by = Some(BridgeDamageCause::Blast);
                fell = true;
            }
        }
    }
    fell
}

/// Detonations damage the bridge sections near them.
pub fn bridge_blast_damage_system(
    craters: Option<Res<super::BlastCraterBook>>,
    mut book: ResMut<BridgeBook>,
    mut cursor: Local<u64>,
) {
    let Some(craters) = craters else {
        return;
    };
    let from = *cursor;
    let fresh: Vec<(u64, Vec2, f32, f32)> = craters.recent.iter().copied().filter(|(s, ..)| *s > from).collect();
    if fresh.is_empty() || book.bridges.is_empty() {
        if let Some(max) = fresh.iter().map(|f| f.0).max() {
            *cursor = (*cursor).max(max);
        }
        return;
    }
    for (seq, centre_m, radius_m, damage) in fresh {
        *cursor = (*cursor).max(seq);
        let fell = apply_blast_to_bridges(&mut book, centre_m / TILE_METRES_GAMEPLAY, radius_m, damage);
        if fell {
            bevy::log::info!(target: "construction::bridges", ?centre_m, damage, "bridge section dropped by blast");
        }
        // Any hit changes the drawn bridge (scorch / damage tint).
        book.revision = book.revision.wrapping_add(1);
    }
}

/// Integrity a fully burning all-timber section loses per second (≈ 4 min to drop).
const BURN_PER_S: f32 = 0.004;
/// Fire heat below this does not char a structure.
const BURN_HEAT_MIN: f32 = 0.15;
/// Seconds between fire samples.
const FIRE_SAMPLE_S: f32 = 1.0;
/// Share of its heat a burning timber span keeps per sample (it burns until its wood is gone).
const DECK_BURN_KEEP: f32 = 0.97;
/// Share of a burning span's heat that reaches the spans either side per sample (× `burns`).
const DECK_BURN_PASS: f32 = 0.6;

/// Integrity after `dt_s` of fire heat `heat` (0..1) on a section of a type that `burns`.
#[must_use]
pub fn fire_integrity_after(burns: f32, integrity: f32, heat: f32, rain_mm_h: f32, dt_s: f32) -> f32 {
    if burns <= 0.0 || heat < BURN_HEAT_MIN {
        return integrity;
    }
    let wet = if rain_mm_h_blocks_neighbor_spread(rain_mm_h) { 0.25 } else { 1.0 };
    (integrity - BURN_PER_S * burns * heat * wet * dt_s).max(0.0)
}

/// Hottest fire cell (and its rain) at or next to `tile`.
fn fire_heat_near(index: &std::collections::HashMap<IVec2, (UVec2, &[f32], f32)>, tile: IVec2) -> (f32, f32) {
    let Some(size) = index.values().next().map(|v| v.0) else {
        return (0.0, 0.0);
    };
    let (cw, ch) = (size.x.max(1) as i32, size.y.max(1) as i32);
    let mut out = (0.0_f32, 0.0_f32);
    for dz in -1..=1 {
        for dx in -1..=1 {
            let t = tile + IVec2::new(dx, dz);
            if t.x < 0 || t.y < 0 {
                continue;
            }
            let c = IVec2::new(t.x / cw, t.y / ch);
            if let Some((sz, heat, rain)) = index.get(&c) {
                if *sz != size {
                    continue;
                }
                let i = ((t.y % ch) * cw + (t.x % cw)) as usize;
                if let Some(h) = heat.get(i) {
                    if *h > out.0 {
                        out = (*h, *rain);
                    }
                }
            }
        }
    }
    out
}

/// Fire burns combustible bridge sections (sim time, sampled once a second).
pub fn bridge_fire_damage_system(
    sim_time: Option<Res<crate::systems::sim_control::SimTimeMicros>>,
    chunks: Query<(
        &crate::terrain::generation::Chunk,
        &crate::terrain::generation::ChunkCellMatrix,
        &crate::systems::fire::types::ChunkFireOverlay,
        Option<&crate::systems::weather::ChunkWeather>,
    )>,
    mut book: ResMut<BridgeBook>,
    mut last: Local<Option<u64>>,
    mut effects: Option<ResMut<crate::sim::effects::SimEffectQueue>>,
    raster: Option<Res<crate::strategic::StrategicRasterConfig>>,
) {
    let Some(now) = sim_time.map(|t| t.0) else {
        return;
    };
    let Some(prev) = *last else {
        *last = Some(now);
        return;
    };
    let dt_s = now.saturating_sub(prev) as f32 / 1_000_000.0;
    if dt_s < FIRE_SAMPLE_S {
        return;
    }
    *last = Some(now);
    let dt_s = dt_s.min(60.0);
    if !book.bridges.iter().any(|b| b.bridge_type.spec().burns > 0.0) {
        return;
    }
    let index = crate::systems::fire::entity_exposure::build_heat_index(chunks.iter());
    let cells_per_chunk = raster
        .as_ref()
        .map(|r| r.cells_per_chunk)
        .unwrap_or_else(|| crate::strategic::StrategicRasterConfig::default().cells_per_chunk);
    let mut sparks: Vec<(IVec2, f32)> = Vec::new();
    let mut changed = false;
    let BridgeBook { bridges, unbuilt, .. } = &mut *book;
    for b in bridges.iter_mut().filter(|b| !unbuilt.contains(&b.segment_id)) {
        let burns = b.bridge_type.spec().burns;
        if burns <= 0.0 {
            continue;
        }
        let (a, d) = (b.a, b.b - b.a);
        let label = b.bridge_type.label();
        // The deck carries the fire itself: a burning span keeps burning while wood is left and
        // passes fire to the spans either side (water under it stops ground fire, not this).
        let prev_heat: Vec<f32> = b.sections.iter().map(|s| if s.fallen { 0.0 } else { s.fire_heat }).collect();
        let last_k = b.sections.len().saturating_sub(1);
        for (k, s) in b.sections.iter_mut().enumerate().filter(|(_, s)| !s.fallen) {
            let mid = a + d * ((s.t0 + s.t1) * 0.5);
            let (grid_heat, rain) = fire_heat_near(&index, IVec2::new(mid.x.floor() as i32, mid.y.floor() as i32));
            let wet = rain_mm_h_blocks_neighbor_spread(rain);
            let own = if s.integrity > 0.05 { prev_heat[k] * if wet { 0.6 } else { DECK_BURN_KEEP } } else { 0.0 };
            let side = [k.checked_sub(1), (k < last_k).then_some(k + 1)]
                .into_iter()
                .flatten()
                .map(|j| prev_heat[j] * DECK_BURN_PASS * burns)
                .fold(0.0_f32, f32::max);
            let heat = grid_heat.max(own).max(side).min(1.0);
            let was_hot = s.fire_heat >= BURN_HEAT_MIN;
            s.fire_heat = heat;
            // End spans set the bank they stand on alight.
            if heat >= BURN_HEAT_MIN && (k == 0 || k == last_k) {
                let end = if k == 0 { a } else { b.b };
                sparks.push((end.floor().as_ivec2(), (0.3 * heat * burns).clamp(0.2, 0.8)));
            }
            let after = fire_integrity_after(burns, s.integrity, heat, rain, dt_s);
            if after < s.integrity || was_hot != (heat >= BURN_HEAT_MIN) {
                changed = true;
            }
            s.fire_loss += s.integrity - after;
            s.integrity = after;
            if s.integrity <= 0.0 {
                s.fallen = true;
                s.dropped_by = Some(BridgeDamageCause::Fire);
                bevy::log::info!(target: "construction::bridges", kind = label, "bridge section burned through");
            }
        }
    }
    if let (Some(effects), false) = (effects.as_mut(), sparks.is_empty()) {
        let cells = sparks
            .into_iter()
            .filter(|(t, _)| t.x >= 0 && t.y >= 0)
            .map(|(t, spark)| {
                crate::scenario::ignite::ignite_cell_from_world_tile(
                    crate::scenario::scenario_steps::ScenarioWorldTile { tile_x: t.x as u32, tile_z: t.y as u32 },
                    cells_per_chunk,
                    spark,
                )
            })
            .collect();
        crate::scenario::ignite::enqueue_scenario_ignite_sim_effect(
            effects,
            crate::sim::effects::SimEffectSource::Construction,
            "bridge-fire",
            None,
            cells,
        );
    }
    if changed {
        book.revision = book.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::RoadTier;

    fn bridge(t: BridgeType, len_tiles: f32) -> BridgeRecord {
        let run = WetRun { a: Vec2::new(10.0, 5.5), b: Vec2::new(10.0 + len_tiles, 5.5), top_m: 100.0, depth_m: 4.0, current_mps: 0.0 };
        let mut b = bridge_for_run(0, &CorridorKind::Road { tier: RoadTier::Paved, lanes: 2 }, run, 100.0, None);
        b.bridge_type = t;
        b.sections = bridge_sections(t, b.length_m());
        b
    }

    #[test]
    fn the_river_under_a_line_is_one_wet_run_bank_to_bank() {
        let river = |t: IVec2| if (14..17).contains(&t.x) { 3.0 } else { 0.0 };
        let runs = wet_runs(&[Vec2::new(5.5, 5.5), Vec2::new(25.5, 5.5)], &river, &|_| Some(103.0), &|_| Vec2::ZERO);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].a.x < 14.0 && runs[0].b.x >= 17.0, "{:?}", runs[0]);
        assert_eq!((runs[0].top_m, runs[0].depth_m), (103.0, 3.0));
    }

    #[test]
    fn a_deck_reaches_past_the_shallows_to_dry_ground() {
        let line = [Vec2::new(5.5, 5.5), Vec2::new(25.5, 5.5)];
        let ends = |depth: &dyn Fn(IVec2) -> f32| {
            let runs = wet_runs(&line, depth, &|_| None, &|_| Vec2::ZERO);
            assert_eq!(runs.len(), 1, "{runs:?}");
            (runs[0].a.x, runs[0].b.x)
        };
        let narrow = |t: IVec2| match t.x {
            14..=16 => 3.0,
            13 | 17 => 0.2,
            _ => 0.0,
        };
        let (a, b) = ends(&narrow);
        assert!(a < 13.0 && b >= 18.0, "{a}..{b}");
        // A wide shallow shore does not draw the deck out for ever.
        let marsh = |t: IVec2| if (14..17).contains(&t.x) { 3.0 } else { 0.2 };
        let (a, b) = ends(&marsh);
        assert!(a >= 11.0 && b <= 19.5, "{a}..{b}");
    }

    #[test]
    fn an_unbuilt_bridge_carries_nothing_and_closes_only_deep_water() {
        let at = |x: f32| Vec2::new(x, 5.5);
        let river = |d: f32| move |t: IVec2| if (12..18).contains(&t.x) { d } else { 0.0 };
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        book.update_standing(&|_| true, &river(2.0));
        assert_eq!(book.edge_state(at(8.5), at(22.5)), Some(BridgeEdgeState::Closed));
        assert_eq!(book.edge_state(at(8.5), at(11.0)), None, "dry section");
        assert_eq!(book.deck_under(at(15.0), at(8.5), at(22.5)), None, "no deck yet");
        book.bridges[0].sections[0].fallen = true;
        assert_eq!(book.way_off(at(13.0), &|_| false), Some(at(9.0)), "a truck there can leave");
        book.bridges[0].sections[0].fallen = false;
        // Fordable water is left to the flood rules, with hysteresis on the way down.
        book.update_standing(&|_| true, &river(0.35));
        assert_eq!(book.edge_state(at(8.5), at(22.5)), Some(BridgeEdgeState::Closed));
        book.update_standing(&|_| true, &river(0.2));
        assert_eq!(book.edge_state(at(8.5), at(22.5)), None);
        assert_eq!(book.deck_at(at(15.0)), None, "nor under a truck that stands there");
        // An older standing bridge on the same stretch still carries it.
        let mut old = bridge(BridgeType::Bailey, 10.0);
        old.segment_id = 1;
        book.bridges.push(old);
        book.update_standing(&|id| id == 0, &river(2.0));
        assert_eq!(book.edge_state(at(8.5), at(22.5)), Some(BridgeEdgeState::Open));
        assert!(book.deck_at(at(15.0)).is_some_and(|d| !d.fallen), "a truck without a trip still stands on it");
        assert_eq!(book.deck_at(Vec2::new(15.0, 8.0)), None, "beside the bridge");
        book.bridges.pop();
        let before = book.revision;
        book.update_standing(&|_| false, &river(2.0));
        assert!(book.revision != before, "routes re-plan when it is built");
        assert_eq!(book.edge_state(at(8.5), at(22.5)), Some(BridgeEdgeState::Open));
    }

    /// Dam run of 2026-12-23: the road went on from a standing bridge over a short one that was
    /// never finished. Trucks backed off to the near bank, in deep water, and stood there.
    #[test]
    fn a_truck_leaves_a_deck_by_the_far_bank_when_the_near_one_is_under_water() {
        let at = |x: f32| Vec2::new(x, 5.5);
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        let mut next = bridge(BridgeType::Bailey, 1.5);
        (next.segment_id, next.a, next.b) = (1, at(20.0), at(21.5));
        book.bridges.push(next);
        let open = |_: Vec2| false;
        assert_eq!(book.way_off(at(18.0), &open), Some(at(21.0)), "nearest bank");
        book.update_standing(&|id| id == 1, &|t| if (12..22).contains(&t.x) { 2.0 } else { 0.0 });
        assert_eq!(book.way_off(at(18.0), &open), Some(at(9.0)), "the dry bank");
        assert_eq!(book.way_off(at(18.0), &|b| b.x < 10.0), None, "stays on the deck when both are under water");
    }

    #[test]
    fn a_truck_under_an_unbuilt_deck_steps_back_onto_the_standing_one() {
        let at = |x: f32| Vec2::new(x, 5.5);
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        let mut next = bridge(BridgeType::Bailey, 10.0);
        (next.segment_id, next.a, next.b) = (1, at(20.0), at(30.0));
        book.bridges.push(next);
        book.update_standing(&|id| id == 1, &|t| if (12..30).contains(&t.x) { 2.0 } else { 0.0 });
        let flooded = |p: Vec2| (12.0..30.0).contains(&p.x);
        assert_eq!(book.way_off(at(22.0), &flooded), Some(at(19.0)), "not on through the deep water");
        assert_eq!(book.way_off(at(19.0), &flooded), Some(at(9.0)), "then off by the dry bank");
        assert_eq!(book.way_off(at(27.0), &flooded), Some(at(31.0)), "the far bank is dry and nearer");
        book.bridges[0].overtopped = true;
        assert_eq!(book.way_off(at(22.0), &flooded), Some(at(31.0)), "a flooded deck is no refuge");
    }

    /// Two lines, two bridges, one river: the long one stands and the short one after it does not.
    fn two_bridges_over_one_river() -> BridgeBook {
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        let mut next = bridge(BridgeType::Bailey, 1.0);
        (next.segment_id, next.a, next.b) = (1, Vec2::new(20.0, 5.5), Vec2::new(20.96, 5.22));
        book.bridges.push(next);
        book
    }

    #[test]
    fn a_bridge_is_closed_while_the_one_it_leads_onto_in_deep_water_is_not_built() {
        let at = |x: f32| Vec2::new(x, 5.5);
        let river = |d: f32| move |t: IVec2| if (12..21).contains(&t.x) { d } else { 0.0 };
        let mut book = two_bridges_over_one_river();
        let first = |book: &BridgeBook| book.edge_state(at(13.0), at(20.0));
        book.update_standing(&|id| id == 1, &river(0.2));
        assert_eq!(first(&book), Some(BridgeEdgeState::Open), "the gap can be forded");
        let before = book.revision;
        book.update_standing(&|id| id == 1, &river(2.0));
        assert_eq!(first(&book), Some(BridgeEdgeState::Closed));
        assert_ne!(book.revision, before, "routes re-plan");
        assert_eq!(book.edge_state(at(5.0), at(9.5)), None, "the road before it stays open");
        assert_eq!(book.way_off(at(19.5), &|_| false), Some(at(9.0)), "back to the bank it came from");
        // A sound bridge onward from the same place keeps the first one in use.
        let mut fork = bridge(BridgeType::Bailey, 6.0);
        (fork.segment_id, fork.a, fork.b) = (2, at(20.0), Vec2::new(20.0, 11.5));
        book.bridges.push(fork);
        book.update_standing(&|id| id == 1, &river(2.0));
        assert_eq!(first(&book), Some(BridgeEdgeState::Open));
        book.bridges.pop();
        book.update_standing(&|_| false, &river(2.0));
        assert_eq!(first(&book), Some(BridgeEdgeState::Open), "both stand");
        book.bridges[1].sections[0].fallen = true;
        book.update_standing(&|_| false, &river(2.0));
        assert_eq!(first(&book), Some(BridgeEdgeState::Closed), "the next one fell");
    }

    /// Dam runs of 2026-12-23: trucks held where the two bridges meet were swept away one after the
    /// other with "no deck", though they stood on the end of the finished one.
    #[test]
    fn a_truck_held_at_the_end_of_a_deck_still_stands_on_it() {
        let mut book = two_bridges_over_one_river();
        book.update_standing(&|id| id == 1, &|_| 2.0);
        let (end, next) = (Vec2::new(20.0, 5.5), Vec2::new(26.7, 3.5));
        assert!(book.deck_under(end, end, next).is_some_and(|d| !d.fallen));
        assert_eq!(book.deck_under(end.lerp(next, 0.1), end, next), None, "past the end there is no deck");
    }

    #[test]
    fn a_long_bridge_is_built_in_pier_sections() {
        // 160 m concrete beam bridge: 35 m spans -> 5 sections; a Bailey 50 m: one span.
        assert_eq!(bridge(BridgeType::PrestressedConcrete, 10.0).sections.len(), 5);
        assert_eq!(bridge(BridgeType::Bailey, 50.0 / TILE_METRES_GAMEPLAY).sections.len(), 1);
    }

    #[test]
    fn a_missile_drops_the_span_it_hits_not_the_whole_bridge() {
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::TimberTrestle, 10.0)); // 160 m, 27 spans of 6 m
        let hit = Vec2::new(15.0, 5.5);
        apply_blast_to_bridges(&mut book, hit, 24.0, 55.0); // small warhead, direct hit
        let b = &book.bridges[0];
        let fallen = b.fallen_sections();
        assert!(fallen >= 1 && fallen < b.sections.len() / 2, "{fallen} of {}", b.sections.len());
        assert!(b.closed(), "a gap closes the road");
        // Far end untouched.
        assert_eq!(b.sections.last().unwrap().integrity, 1.0);

        // The same hit leaves a concrete beam bridge standing but damaged where it struck.
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::PrestressedConcrete, 10.0));
        apply_blast_to_bridges(&mut book, hit, 24.0, 55.0);
        let b = &book.bridges[0];
        assert_eq!(b.fallen_sections(), 0);
        assert!(b.integrity() < 1.0 && b.sections.iter().any(|s| !s.hits.is_empty()));
        // A large warhead on the same spot drops that span.
        apply_blast_to_bridges(&mut book, hit, 64.0, 220.0);
        assert!(book.bridges[0].fallen_sections() >= 1);
    }

    #[test]
    fn a_big_flood_scours_concrete_slowly_only_a_far_bigger_one_drops_it_fast() {
        let s = BridgeType::PrestressedConcrete.spec().strength;
        // Twice the design load for a minute: scarred, standing.
        let scoured = flood_integrity_after(BridgeType::PrestressedConcrete, 1.0, 2.0 * s, 0.0, 60.0);
        assert!(scoured < 1.0 && scoured > 0.8, "{scoured}");
        // Five times the design load: down within half a minute.
        assert_eq!(flood_integrity_after(BridgeType::PrestressedConcrete, 1.0, 5.0 * s, 0.0, 30.0), 0.0);
    }

    #[test]
    fn a_flood_washes_out_timber_spans_a_concrete_bridge_stands() {
        let depth = |_: IVec2| 12.0;
        let flow = |_: IVec2| Vec2::new(0.0, 5.0);
        let surface = |_: IVec2| Some(103.0); // under both decks
        let trestle = bridge(BridgeType::TimberTrestle, 10.0);
        let (load, over, v) = section_water_load(&trestle, 0.4, 0.5, &depth, &surface, &flow);
        assert!(!over && load > 250.0);
        let mut weak = 1.0;
        let mut strong = 1.0;
        for _ in 0..120 {
            weak = flood_integrity_after(BridgeType::TimberTrestle, weak, load, v, 1.0);
            strong = flood_integrity_after(BridgeType::PrestressedConcrete, strong, load, v, 1.0);
        }
        assert_eq!(weak, 0.0);
        assert_eq!(strong, 1.0);
        // Pontoons fail in fast current regardless of depth.
        assert!(flood_integrity_after(BridgeType::Pontoon, 1.0, 0.0, 5.0, 30.0) < 1.0);
        assert_eq!(flood_integrity_after(BridgeType::Pontoon, 1.0, 0.0, 1.0, 3600.0), 1.0);
    }

    #[test]
    fn timber_burns_concrete_does_not_rain_slows_it() {
        let timber = BridgeType::TimberTrestle.spec().burns;
        let concrete = BridgeType::PrestressedConcrete.spec().burns;
        assert!(fire_integrity_after(timber, 1.0, 0.8, 0.0, 60.0) < 1.0);
        assert_eq!(fire_integrity_after(concrete, 1.0, 0.8, 0.0, 60.0), 1.0);
        let dry = fire_integrity_after(timber, 1.0, 0.8, 0.0, 60.0);
        let wet = fire_integrity_after(timber, 1.0, 0.8, 20.0, 60.0);
        assert!(wet > dry, "rain slows the burn");
    }

    #[test]
    fn a_dam_break_current_is_capped_at_a_physical_speed() {
        assert!(structural_current_mps(45.0, 0.05) < 1.1, "thin film reads fast, carries little");
        assert!(structural_current_mps(45.0, 12.0) <= FLOOD_MAX_SPEED_MPS);
        assert_eq!(structural_current_mps(2.0, 3.0), 2.0);
    }

    #[test]
    fn routing_sees_open_and_closed_bridges() {
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        let (p, q) = (Vec2::new(8.5, 5.5), Vec2::new(22.5, 5.5));
        assert_eq!(book.edge_state(p, q), Some(BridgeEdgeState::Open));
        assert_eq!(book.edge_state(Vec2::new(8.5, 30.5), Vec2::new(22.5, 30.5)), None);
        book.bridges[0].sections[0].fallen = true;
        assert_eq!(book.edge_state(p, q), Some(BridgeEdgeState::Closed));
    }

    /// Road lab, 2026-12-22: a 120 m lake bridge on three road pieces. The outer two end on a water
    /// tile and counted as flooded road, so nobody could ever cross.
    #[test]
    fn every_road_piece_under_a_deck_is_on_the_bridge() {
        let mut book = BridgeBook::default();
        let mut b = bridge(BridgeType::Bailey, 7.5);
        (b.a, b.b) = (Vec2::new(120.5, 203.5), Vec2::new(120.5, 211.0));
        book.bridges.push(b);
        let at = |z0: f32, z1: f32| book.edge_state(Vec2::new(120.5, z0), Vec2::new(120.5, z1));
        for (z0, z1) in [(198.5, 204.5), (204.5, 210.5), (210.5, 216.5), (216.5, 210.5)] {
            assert_eq!(at(z0, z1), Some(BridgeEdgeState::Open), "{z0}..{z1}");
        }
        assert_eq!(at(192.5, 198.5), None, "road before the bridge");
        assert_eq!(at(198.5, 203.5), None, "ends where the deck starts");
        assert_eq!(book.edge_state(Vec2::new(116.5, 207.5), Vec2::new(124.5, 207.5)), None, "crossing under it");
        assert_eq!(book.edge_state(Vec2::new(123.5, 204.5), Vec2::new(123.5, 210.5)), None, "beside it");
    }

    /// Room for a ramp: the straight road past the deck, up to the first bend or side road.
    #[test]
    fn a_deck_end_knows_the_straight_road_past_it() {
        let at = |x: f32| Vec2::new(x, 5.5);
        let mut book = BridgeBook::default();
        book.bridges.push(bridge(BridgeType::Bailey, 10.0));
        let mut pieces = vec![(at(4.5), at(8.5)), (at(8.5), at(14.5)), (at(14.5), at(22.5)), (at(22.5), Vec2::new(24.5, 9.5))];
        let [a, b] = book.deck_ends(0, &pieces, 4.0);
        assert_eq!(a, DeckEnd::Road { room: 4.0 }, "over two pieces");
        assert_eq!(b, DeckEnd::Road { room: 2.5 }, "to the bend");
        pieces.push((at(8.5), Vec2::new(8.5, 12.5)));
        assert_eq!(book.deck_ends(0, &pieces, 4.0)[0], DeckEnd::Road { room: 1.5 }, "to the side road");
        let two = two_bridges_over_one_river();
        let joint = DeckEnd::Deck { top_m: two.bridges[0].deck_m.min(two.bridges[1].deck_m) };
        assert_eq!((two.deck_ends(0, &[], 4.0)[1], two.deck_ends(1, &[], 4.0)[0]), (joint, joint));
    }

    #[test]
    fn a_truck_on_a_broken_bridge_backs_off_only_over_standing_sections() {
        let mut b = bridge(BridgeType::PrestressedConcrete, 10.0);
        assert_eq!(b.sections.len(), 5);
        let at = |x: f32| Vec2::new(x, 5.5);
        assert_eq!(b.way_off(at(13.0), &|_| false), Some(at(9.0)), "whole bridge: the nearer bank");
        b.sections[0].fallen = true;
        assert_eq!(b.way_off(at(13.0), &|_| false), Some(at(21.0)), "the near side is down");
        b.sections[4].fallen = true;
        assert_eq!(b.way_off(at(13.0), &|_| false), None, "cut off on both sides");
        assert_eq!(b.way_off(Vec2::new(13.0, 9.0), &|_| false), None, "not on the deck");
        let mut book = BridgeBook::default();
        book.bridges.push(b.clone());
        let deck = |x: f32| book.deck_under(at(x), at(8.0), at(22.0));
        assert_eq!(deck(10.5).map(|d| d.fallen), Some(true));
        assert_eq!(deck(15.0), Some(DeckUnder { fallen: false, top_m: Some(b.deck_m) }));
        assert_eq!(deck(8.5), None, "still on the bank");
        assert_eq!(book.deck_under(at(15.0), Vec2::new(15.0, 0.0), Vec2::new(15.0, 11.0)), None, "driving under it");
        b.sections.iter_mut().for_each(|s| s.fallen = false);
        b.overtopped = true;
        assert_eq!(b.way_off(at(13.0), &|_| false), None, "water over the deck");
    }

    #[test]
    fn overpass_deck_sits_above_ground_at_a_motorway_crossing() {
        let op = overpass_for_crossing(
            3,
            &CorridorKind::Road {
                tier: RoadTier::Gravel,
                lanes: 2,
            },
            Vec2::new(20.0, 0.0),
            Vec2::new(20.0, 40.0),
            0.5,
            100.0,
        );
        assert!(op.is_overpass);
        assert!((op.deck_m - (100.0 + OVERPASS_CLEARANCE_M)).abs() < 1e-3);
        assert!(op.a.distance(op.b) > 2.0);
    }

    #[test]
    fn b3_repair_restores_fallen_sections() {
        let mut b = bridge(BridgeType::Bailey, 10.0);
        b.sections[0].fallen = true;
        b.sections[0].integrity = 0.0;
        b.sections[0].dropped_by = Some(BridgeDamageCause::Blast);
        assert_eq!(repair_bridge_record(&mut b), 1);
        assert!(!b.sections[0].fallen);
        assert_eq!(b.sections[0].integrity, 1.0);
        assert!(b.sections[0].dropped_by.is_none());
        assert!(!b.closed());
    }

    #[test]
    fn only_a_line_laid_over_a_fallen_bridge_rebuilds_it() {
        let paved = || CorridorKind::Road { tier: RoadTier::Paved, lanes: 2 };
        let t = |x, z| crate::strategic::BuildSiteTile { x, z };
        let mut net = CorridorNetwork::default();
        let own = net.add_segment(paved(), t(5, 5), t(25, 5)).unwrap();
        let mut fallen = bridge(BridgeType::Bailey, 10.0);
        fallen.segment_id = own;
        fallen.sections[0].fallen = true;
        let mut app = App::new();
        app.insert_resource(net)
            .insert_resource(BridgeBook { bridges: vec![fallen], ..Default::default() })
            .init_resource::<BridgeRepairQueue>()
            .add_systems(Update, enqueue_bridge_repair_on_corridor_revision_system);
        app.update();

        let other = {
            let mut net = app.world_mut().resource_mut::<CorridorNetwork>();
            let id = net.add_segment(paved(), t(5, 40), t(25, 40)).unwrap();
            net.mark_charged(id, 0);
            id
        };
        app.update();
        app.world_mut().resource_mut::<CorridorNetwork>().finish_works(other);
        app.update();
        assert!(app.world().resource::<BridgeRepairQueue>().segment_ids.is_empty(), "an unrelated road");

        let again = {
            let mut net = app.world_mut().resource_mut::<CorridorNetwork>();
            let id = net.add_segment(paved(), t(5, 5), t(25, 5)).unwrap();
            net.mark_charged(id, 0);
            id
        };
        app.update();
        assert!(app.world().resource::<BridgeRepairQueue>().segment_ids.is_empty(), "material not there yet");
        app.world_mut().resource_mut::<CorridorNetwork>().finish_works(again);
        app.update();
        assert_eq!(app.world().resource::<BridgeRepairQueue>().segment_ids, vec![own]);
    }

    #[test]
    fn a_washed_out_bridge_is_not_rebuilt_while_still_overtopped() {
        let mut book = BridgeBook::default();
        let mut b = bridge(BridgeType::Bailey, 10.0);
        b.sections[0].fallen = true;
        b.sections[0].integrity = 0.0;
        b.overtopped = true;
        book.bridges.push(b.clone());
        let seg = b.segment_id;
        assert!(repair_waits_for_water(&book, seg), "flood still over the deck");
        book.bridges[0].overtopped = false;
        assert!(!repair_waits_for_water(&book, seg), "water gone: crews may rebuild");
    }
}
