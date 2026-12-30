//! Finite spill fire from accepted contents releases.
//!
//! Fire reads [`AcceptedReleaseInbox`] and never debits plant stock. A positive
//! release becomes a local pool that spreads, runs downhill and throws splashes.
//! The liquid catches once the flames that broke its tank have warmed it to its flash point:
//! gasoline at once, crude after some seconds, all of them sooner on burning ground.
//! The fire starts at one edge and crosses the pool at the fuel's own pace. Burning
//! spends the pool. Pause leaves the balance unchanged. Heavy rain puts it out.
//! Ground around the pool is heated from the following tick on, farther downwind.
//!
//! [`ContentsSpill::patches`] is the one description of where the liquid lies and burns:
//! the heat here and the drawing in the voxel view both read it.

use std::collections::BTreeSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::cell_spread::rain_mm_h_blocks_neighbor_spread;
use super::ember_physics::hash01;
use super::fire_department::{FireHoses, FireTargetKind};
use super::entity_exposure::{tile_center_world_m, xz_to_world_tile};
use super::types::ChunkFireOverlay;
use crate::economy::resource_flow::{slot_feeds_fire, AcceptedReleaseInbox, CanonicalSlot, Escape, EscapeCause, IncidentId};
use crate::entities::types::p_enumz::ResourceType;
use crate::systems::sim_control::FixedSimSteps;
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{tile_to_chunk_coord, Chunk, ChunkCellMatrix};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Head start of the spreading pool: a burst tank empties at once.
const SPURT_SECS: f32 = 0.15;
/// Outdoor temperature of stored liquids and equipment (degrees C).
pub const AMBIENT_C: f32 = 20.0;
/// How fast flames at its edge warm a spilled liquid (degrees C per second).
const FLAME_WARMS_C_PER_SEC: f32 = 15.0;
/// Extra warming on ground that already burns, as a multiple per unit of heat.
const HOT_GROUND_WARMS: f32 = 4.0;
const SPILL_IGNITION_HEAT: f32 = 0.8;
const SPILL_NEIGHBOUR_HEAT: f32 = 0.25;
const SPILL_FUEL: f32 = 1.0;
const SPLASH_FUEL: f32 = 0.15;
/// Heat reaches this far past the edge of a burning patch, in metres.
const SPILL_HEAT_REACH_M: f32 = 12.0;
/// The liquid level holds the pool's width until this share is left; then the pool shrinks.
const SHRINK_BELOW_SHARE: f32 = 0.3;
/// Less than this share is a film that burns off at once.
const BURNT_OUT_SHARE: f32 = 0.01;
/// Even a first lick of fire burns this share of the full rate, so every fire ends.
const MIN_LIT_SHARE: f32 = 0.06;
const RUNNEL_PATCHES: u32 = 6;
/// Pieces of the jet that shoots from a torn shell.
const JET_PATCHES: u32 = 4;
const THROWN_PATCHES_MAX: f32 = 11.0;
/// How far wind carries thrown liquid while it is in the air, in metres per m/s.
const WIND_CARRIES: f32 = 0.7;

/// How a spilled material lies and burns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpillFuel {
    Gasoline,
    JetFuel,
    #[default]
    Diesel,
    Crude,
    /// Coal and wood: a heap that glows where it fell.
    Solid,
}

/// Game balance numbers per material. A bigger spill is wider, not longer burning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpillLaw {
    /// Pool radius in metres per square root of a spilled unit: thin liquids lie wider.
    pub spread_m: f32,
    /// Seconds until the pool has reached its full width.
    pub spread_secs: f32,
    /// Length of the stream running downhill, in pool radii.
    pub runnel: f32,
    /// Speed of the fire across the liquid, metres per second.
    pub front_mps: f32,
    /// Seconds a fully lit pool burns.
    pub burn_secs: f32,
    /// Flame height in burning-patch radii.
    pub flame_height: f32,
    /// Extra flame height in the first seconds, from vapour.
    pub flash: f32,
    /// Smoke density, 0..1.
    pub smoke: f32,
    /// Heat on the ground around the pool. Heavy soot hides part of the flame.
    pub radiant: f32,
    /// Catches fire beside a flame once it is this warm (degrees C).
    pub flash_point_c: f32,
}

impl SpillFuel {
    #[must_use]
    pub fn from_slot(slot: &CanonicalSlot) -> Self {
        match slot {
            CanonicalSlot::Typed(ResourceType::Gasoline) => Self::Gasoline,
            CanonicalSlot::Typed(ResourceType::JetFuel) => Self::JetFuel,
            CanonicalSlot::Typed(ResourceType::Oil) => Self::Crude,
            CanonicalSlot::Typed(ResourceType::Coal | ResourceType::Wood) => Self::Solid,
            CanonicalSlot::Tag(tag) => match tag.as_str() {
                "Gasoline" => Self::Gasoline,
                "JetFuel" => Self::JetFuel,
                // Residue is heavy fuel oil: as thick and slow as crude.
                "Oil" | "Residue" => Self::Crude,
                "Coal" | "Wood" => Self::Solid,
                _ => Self::Diesel,
            },
            _ => Self::Diesel,
        }
    }

    #[must_use]
    pub const fn law(self) -> SpillLaw {
        match self {
            Self::Gasoline => SpillLaw {
                spread_m: 1.45, spread_secs: 5.0, runnel: 2.6, front_mps: 9.0, burn_secs: 90.0,
                flame_height: 2.6, flash: 1.2, smoke: 0.45, radiant: 1.3, flash_point_c: -40.0,
            },
            Self::JetFuel => SpillLaw {
                spread_m: 1.25, spread_secs: 8.0, runnel: 2.2, front_mps: 2.4, burn_secs: 150.0,
                flame_height: 2.1, flash: 0.6, smoke: 0.65, radiant: 1.1, flash_point_c: 38.0,
            },
            Self::Diesel => SpillLaw {
                spread_m: 1.1, spread_secs: 12.0, runnel: 1.8, front_mps: 1.4, burn_secs: 210.0,
                flame_height: 1.8, flash: 0.3, smoke: 0.8, radiant: 1.0, flash_point_c: 55.0,
            },
            Self::Crude => SpillLaw {
                spread_m: 0.85, spread_secs: 26.0, runnel: 1.1, front_mps: 0.8, burn_secs: 360.0,
                flame_height: 1.5, flash: 0.1, smoke: 1.0, radiant: 0.85, flash_point_c: 80.0,
            },
            Self::Solid => SpillLaw {
                spread_m: 0.7, spread_secs: 1.0, runnel: 0.0, front_mps: 0.5, burn_secs: 420.0,
                flame_height: 0.9, flash: 0.0, smoke: 0.5, radiant: 0.7, flash_point_c: 120.0,
            },
        }
    }
}

/// Pool area one stream covers with foam per second.
const FOAM_M2_PER_S: f32 = 22.0;
/// Share of the blanket that burns away per second when nobody renews it.
const FOAM_LOST_PER_S: f32 = 0.01;
/// Seconds to clear away what is left under a full blanket.
const CLEAN_UP_SECS: f32 = 240.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContentsSpill {
    pub incident: IncidentId,
    pub site_id: u64,
    pub tile: IVec2,
    pub remaining: f32,
    pub flashed: bool,
    pub consumed: f32,
    /// Neighbour exposure starts on the next advancing tick.
    #[serde(default)]
    pub neighbour_exposed: bool,
    /// Last advancing tick left the spill unburned because rain suppressed it.
    #[serde(default)]
    pub suppressed: bool,
    #[serde(default)]
    pub fuel: SpillFuel,
    /// Unit direction the liquid runs. Zero in older saves: a fixed direction per incident.
    #[serde(default)]
    pub flow: Vec2,
    /// Seconds since the liquid escaped.
    #[serde(default)]
    pub age_secs: f32,
    /// Seconds the present fire has burned. Below zero the liquid is still warming up and catches
    /// at zero. Rain sets it back.
    #[serde(default)]
    pub fire_secs: f32,
    /// Where in the tile the liquid escaped, in metres from the tile's centre.
    #[serde(default)]
    pub place_m: Vec2,
    #[serde(default)]
    pub escape: Escape,
    /// Wind when the liquid escaped.
    #[serde(default)]
    pub wind_mps: Vec2,
    /// Share of the pool under foam, 0..1. Fully covered, it is out for good.
    #[serde(default)]
    pub foam: f32,
}

/// One round piece of a spill, in metres from the centre of the spill's tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpillPatch {
    pub offset_m: Vec2,
    /// Present radius of the wet area.
    pub radius_m: f32,
    /// Share of the patch the fire has crossed, 0..1.
    pub lit: f32,
    /// Thrown clear of the pool; burns by itself.
    pub splash: bool,
}

impl ContentsSpill {
    #[must_use]
    pub fn new(incident: IncidentId, site_id: u64, tile: IVec2, fuel: SpillFuel, amount: f32) -> Self {
        Self {
            incident,
            site_id,
            tile,
            remaining: amount,
            flashed: false,
            consumed: 0.0,
            neighbour_exposed: false,
            suppressed: false,
            fuel,
            flow: Vec2::ZERO,
            age_secs: 0.0,
            fire_secs: 0.0,
            place_m: Vec2::ZERO,
            escape: Escape::default(),
            wind_mps: Vec2::ZERO,
            foam: 0.0,
        }
    }

    /// `jets` engines lay foam for `dt` seconds. Without them the blanket burns away again, until
    /// it covers everything.
    pub fn take_foam(&mut self, jets: usize, dt: f32) {
        if self.foam >= 1.0 {
            return;
        }
        let area: f32 = self.settled_patches().iter().filter(|p| !p.3).map(|p| std::f32::consts::PI * p.1 * p.1).sum();
        let laid = FOAM_M2_PER_S * jets as f32 / area.max(1.0);
        let lost = if jets > 0 { 0.0 } else { FOAM_LOST_PER_S };
        self.foam = (self.foam + (laid - lost) * dt).clamp(0.0, 1.0);
    }

    /// Fixed for one spill, and different for another hit on the same tank.
    #[must_use]
    pub fn seed(&self) -> u32 {
        let bits = |v: Vec2| v.x.to_bits().rotate_left(7) ^ v.y.to_bits();
        (self.incident.owner as u32).wrapping_mul(73_856_093)
            ^ (self.incident.sequence as u32).wrapping_mul(19_349_663)
            ^ self.incident.instance_generation
            ^ (self.tile.x as u32).wrapping_mul(83_492_791)
            ^ (self.tile.y as u32).wrapping_mul(2_971_215_073)
            ^ bits(self.escape.toward)
            ^ bits(self.wind_mps).rotate_left(3)
            ^ self.escape.force.to_bits().rotate_left(13)
    }

    /// Seconds until the liquid is warm enough to catch, on ground with this `heat` (0..1).
    #[must_use]
    pub fn catches_after_secs(&self, heat: f32) -> f32 {
        let missing = (self.fuel.law().flash_point_c - AMBIENT_C).max(0.0);
        let rate = FLAME_WARMS_C_PER_SEC * (1.0 + HOT_GROUND_WARMS * heat.clamp(0.0, 1.0));
        missing / rate * (0.7 + 0.6 * hash01(self.seed(), 3))
    }

    /// This spill `secs` later, for drawing between two steps. Amounts stay as they are.
    #[must_use]
    pub fn drawn_ahead(&self, secs: f32) -> Self {
        let mut ahead = self.clone();
        ahead.age_secs += secs;
        if !ahead.suppressed {
            ahead.fire_secs += secs;
        }
        ahead
    }

    /// Liquid is still arriving somewhere.
    #[must_use]
    pub fn still_spreading(&self) -> bool {
        self.age_secs < self.spread_secs() * 2.6
    }

    /// A tank smashed open empties at once; one that split pours, longer with little left in it.
    fn spread_secs(&self) -> f32 {
        let pace = match self.escape.cause {
            EscapeCause::Struck => 1.25 - 0.5 * self.escape.force,
            EscapeCause::Split => 2.2 - 0.9 * self.escape.force,
        };
        self.fuel.law().spread_secs * pace
    }

    /// Reach of the jet from a split shell, in metres.
    #[must_use]
    pub fn jet_m(&self) -> f32 {
        self.pool_radius_m() * (0.9 + 1.5 * self.escape.force)
    }

    /// Middle of the main pool, from where the liquid escaped.
    fn main_offset_m(&self) -> Vec2 {
        let share = match self.escape.cause {
            EscapeCause::Struck => 0.3 * self.escape.force,
            EscapeCause::Split => 0.35 + 0.35 * self.escape.force,
        };
        self.escape.toward * self.pool_radius_m() * share
    }

    /// Seconds until nothing is left, if no rain falls. Rain puts it off.
    #[must_use]
    pub fn burns_out_in_secs(&self) -> f32 {
        let step = self.fuel.law().burn_secs / 40.0;
        let mut ahead = self.clone();
        let mut secs = (-ahead.fire_secs).max(0.0);
        (ahead.age_secs, ahead.fire_secs) = (ahead.age_secs + secs, ahead.fire_secs.max(0.0));
        let done = ahead.released() * BURNT_OUT_SHARE;
        for _ in 0..400 {
            if ahead.remaining <= done {
                break;
            }
            let burned = ahead.remaining.min(ahead.burn_per_sec() * step);
            ahead.remaining -= burned;
            ahead.consumed += burned;
            ahead.age_secs += step;
            ahead.fire_secs += step;
            secs += step;
        }
        secs
    }

    #[must_use]
    pub fn released(&self) -> f32 {
        self.remaining + self.consumed
    }

    /// Radius of the settled main pool.
    #[must_use]
    pub fn pool_radius_m(&self) -> f32 {
        self.fuel.law().spread_m * self.released().max(0.0).sqrt()
    }

    fn flow_dir(&self) -> Vec2 {
        self.flow
            .try_normalize()
            .unwrap_or_else(|| Vec2::from_angle(hash01(self.seed(), 1) * std::f32::consts::TAU))
    }

    /// Where the fire starts: the uphill edge, so it chases the liquid downhill.
    #[must_use]
    pub fn ignition_m(&self) -> Vec2 {
        self.place_m + self.main_offset_m() - self.flow_dir() * self.pool_radius_m() * 0.8
    }

    /// How far the fire has run from [`Self::ignition_m`].
    #[must_use]
    pub fn front_m(&self) -> f32 {
        self.fire_secs * self.fuel.law().front_mps
    }

    /// Main pool, the stream running from it, and the splashes thrown by the burst.
    #[must_use]
    pub fn patches(&self) -> Vec<SpillPatch> {
        self.settled_patches()
            .into_iter()
            .filter_map(|(offset_m, full_m, arrives, splash)| {
                let offset_m = self.place_m + offset_m;
                let radius_m = full_m * self.width_share(arrives, splash);
                if radius_m < 0.05 {
                    return None;
                }
                let lit = if self.fire_secs <= 0.0 {
                    0.0
                } else if splash {
                    1.0
                } else {
                    let near = self.ignition_m().distance(offset_m) - radius_m;
                    ((self.front_m() - near) / (2.0 * radius_m)).clamp(0.0, 1.0) * (1.0 - self.foam)
                };
                Some(SpillPatch { offset_m, radius_m, lit, splash })
            })
            .collect()
    }

    /// `(offset, full radius, seconds until liquid arrives, splash)`.
    fn settled_patches(&self) -> Vec<(Vec2, f32, f32, bool)> {
        let law = self.fuel.law();
        let (r, seed, flow) = (self.pool_radius_m(), self.seed(), self.flow_dir());
        let main = self.main_offset_m();
        let mut out = vec![(main, r, 0.0, false)];
        if law.runnel > 0.0 {
            for i in 1..=RUNNEL_PATCHES {
                let along = i as f32 / RUNNEL_PATCHES as f32;
                let bend = (hash01(seed, 20 + i) - 0.5) * 0.45 * r;
                let reach = law.runnel * (0.7 + 0.6 * hash01(seed, 4));
                let offset = main + flow * r * (0.8 + reach * along) + flow.perp() * bend;
                out.push((offset, r * (0.42 - 0.2 * along), self.spread_secs() * (0.3 + 1.2 * along), false));
            }
            match self.escape.cause {
                EscapeCause::Struck => self.throw_out(r, seed, &mut out),
                EscapeCause::Split => self.pour_out(r, seed, &mut out),
            }
        }
        out
    }

    /// A hit: ragged lobes and drops thrown to its far side, farther the harder it struck. Wind
    /// carries the small ones.
    fn throw_out(&self, r: f32, seed: u32, out: &mut Vec<(Vec2, f32, f32, bool)>) {
        let force = self.escape.force;
        let way = |k: u32, all_round: bool| {
            let turn = hash01(seed, k);
            if all_round || self.escape.toward == Vec2::ZERO {
                return Vec2::from_angle(turn * std::f32::consts::TAU);
            }
            Vec2::from_angle((turn - 0.5) * (3.2 - 1.4 * force)).rotate(self.escape.toward)
        };
        for i in 0..2 + (hash01(seed, 5) * 3.0) as u32 {
            let offset = self.main_offset_m() + way(40 + i, false) * r * (0.6 + 0.4 * hash01(seed, 45 + i));
            out.push((offset, r * (0.28 + 0.3 * hash01(seed, 50 + i)), self.spread_secs() * 0.1, false));
        }
        let thrown = 2 + (THROWN_PATCHES_MAX * force * (0.6 + 0.4 * hash01(seed, 6))) as u32;
        for i in 0..thrown {
            let small = hash01(seed, 80 + i);
            // Some of it always falls back the other way.
            let reach = r * (1.15 + (0.4 + 1.6 * force) * hash01(seed, 70 + i));
            let drift = self.wind_mps * WIND_CARRIES * (0.5 + small);
            out.push((way(60 + i, i % 4 == 3) * reach + drift, r * (0.17 - 0.12 * small), 0.0, true));
        }
    }

    /// A split shell: one jet through the tear that the pool then follows, and a few drips.
    fn pour_out(&self, r: f32, seed: u32, out: &mut Vec<(Vec2, f32, f32, bool)>) {
        let toward = self.escape.toward.try_normalize().unwrap_or_else(|| self.flow_dir());
        let bend = hash01(seed, 41) - 0.5;
        for i in 1..=JET_PATCHES {
            let along = i as f32 / JET_PATCHES as f32;
            let offset = toward * self.jet_m() * along + toward.perp() * r * 0.7 * bend * along * along;
            let wide = r * (0.36 - 0.17 * along) * (0.8 + 0.4 * hash01(seed, 50 + i));
            out.push((offset, wide, self.spread_secs() * 0.1 * i as f32, false));
        }
        for i in 0..(hash01(seed, 5) * 3.0) as u32 {
            let turn = Vec2::from_angle((hash01(seed, 60 + i) - 0.5) * 1.2);
            let offset = turn.rotate(toward) * self.jet_m() * (0.7 + 0.5 * hash01(seed, 70 + i));
            out.push((offset + self.wind_mps * WIND_CARRIES * 0.5, r * (0.05 + 0.05 * hash01(seed, 80 + i)), 0.0, true));
        }
    }

    /// Present width of a patch as a share of its settled width.
    fn width_share(&self, arrives: f32, splash: bool) -> f32 {
        let left = self.remaining / self.released().max(1e-4);
        if splash {
            // Thrown out in the first moment, and gone long before the pool.
            let landed = (self.age_secs / 0.6).clamp(0.0, 1.0).sqrt();
            return landed * (1.0 - self.consumed / self.released().max(1e-4) * 4.0).clamp(0.0, 1.0).sqrt();
        }
        let grown = ((self.age_secs - arrives + SPURT_SECS) / self.spread_secs()).clamp(0.0, 1.0).sqrt();
        grown * (left / SHRINK_BELOW_SHARE).clamp(0.0, 1.0).sqrt()
    }

    /// Units burned per second: the settled rate times the share of the pool now on fire.
    #[must_use]
    pub fn burn_per_sec(&self) -> f32 {
        let area = |r: f32| r * r;
        let full: f32 = self.settled_patches().iter().map(|p| area(p.1)).sum();
        let lit: f32 = self.patches().iter().map(|p| area(p.radius_m) * p.lit).sum();
        self.released() / self.fuel.law().burn_secs * (lit / full.max(1e-4)).clamp(MIN_LIT_SHARE, 1.0)
    }
}

/// Fire-owned spill balances and consumed incident IDs.
#[derive(Resource, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentsSpillBook {
    pub spills: Vec<ContentsSpill>,
    pub consumed_ids: BTreeSet<(u64, u32, u64)>,
}

impl ContentsSpillBook {
    #[must_use]
    pub fn remaining_for(&self, incident: IncidentId) -> f32 {
        self.spills
            .iter()
            .find(|spill| spill.incident == incident)
            .map(|spill| spill.remaining)
            .unwrap_or(0.0)
    }
}

fn incident_key(id: IncidentId) -> (u64, u32, u64) {
    (id.owner, id.instance_generation, id.sequence)
}

/// Sole writer of [`ContentsSpillBook`]. Applies paved heat after the overlay tick.
pub fn consume_accepted_releases_system(
    steps: FixedSimSteps,
    mut inbox: ResMut<AcceptedReleaseInbox>,
    mut book: ResMut<ContentsSpillBook>,
    mut chunks: FireChunks,
    hoses: Option<Res<FireHoses>>,
) {
    let due = steps.whole_steps().map(|(_, dt)| dt);
    if due.is_none() && inbox.pending.is_empty() {
        return;
    }
    // A spill starts the moment it escapes, not at the next step: its ages count from there.
    let born = -(steps.part_secs() + due.unwrap_or(0.0));
    for event in inbox.pending.drain(..) {
        if event.receipt.accepted <= 0.0 || !slot_feeds_fire(&event.slot) {
            continue;
        }
        let key = incident_key(event.receipt.incident);
        if !book.consumed_ids.insert(key) {
            continue;
        }
        let mut spill = ContentsSpill::new(
            event.receipt.incident,
            event.site_id,
            event.tile,
            SpillFuel::from_slot(&event.slot),
            event.receipt.accepted,
        );
        spill.flow = downhill(&chunks, event.tile);
        spill.place_m = event.place_m;
        spill.escape = event.escape;
        let (rain_mm_h, wind_mps) = weather_at(&chunks, event.tile);
        spill.wind_mps = wind_mps;
        spill.suppressed = rain_mm_h_blocks_neighbor_spread(rain_mm_h);
        let wait = spill.catches_after_secs(heat_at(&chunks, event.tile));
        (spill.age_secs, spill.fire_secs) = (born, if spill.suppressed { -wait } else { born - wait });
        book.spills.push(spill);
    }
    let Some(dt) = due else {
        return;
    };
    let mut hot = HotTiles::new();
    for spill in &mut book.spills {
        if spill.remaining <= 0.0 {
            continue;
        }
        spill.age_secs += dt;
        let (rain_mm_h, wind_mps) = weather_at(&chunks, spill.tile);
        spill.take_foam(hoses.as_deref().map_or(0, |h| jets_on(h, spill)), dt);
        spill.suppressed = spill.foam >= 1.0 || rain_mm_h_blocks_neighbor_spread(rain_mm_h);
        if spill.suppressed {
            spill.fire_secs = -spill.catches_after_secs(0.0);
            if spill.foam >= 1.0 {
                // Pumped up and carted off.
                let gone = spill.remaining.min(spill.released() / CLEAN_UP_SECS * dt);
                spill.remaining -= gone;
                spill.consumed += gone;
            }
            continue;
        }
        spill.fire_secs += dt;
        if spill.fire_secs < 0.0 {
            continue;
        }
        add_hot_tiles(&mut hot, spill, wind_mps);
        spill.neighbour_exposed = spill.flashed;
        spill.flashed = true;
        let burned = spill.remaining.min(spill.burn_per_sec() * dt);
        spill.remaining -= burned;
        spill.consumed += burned;
        if spill.remaining < spill.released() * BURNT_OUT_SHARE {
            spill.consumed += spill.remaining;
            spill.remaining = 0.0;
        }
    }
    book.spills.retain(|spill| spill.remaining > 1e-4);
    heat_ground(&mut chunks, &hot);
}

/// Streams that land on a spill.
fn jets_on(hoses: &FireHoses, spill: &ContentsSpill) -> usize {
    let origin = tile_center_world_m(spill.tile);
    let patches = spill.patches();
    let on = |at: Vec2| patches.iter().any(|p| !p.splash && at.distance(origin + p.offset_m) <= p.radius_m + 3.0);
    hoses.0.iter().filter(|j| j.kind == FireTargetKind::Pool && on(j.hits_m)).count()
}

/// Heat of a tile, and the fuel lying on it where it is wet.
type HotTiles = std::collections::BTreeMap<(i32, i32), (f32, Option<f32>)>;

type FireChunks<'w, 's> = Query<
    'w,
    's,
    (&'static Chunk, &'static ChunkCellMatrix, &'static mut ChunkFireOverlay, Option<&'static ChunkWeather>),
>;

/// Index of `tile` in the chunk that holds it.
pub(super) fn cell_in(chunk: &Chunk, matrix: &ChunkCellMatrix, tile: IVec2) -> Option<usize> {
    let t = UVec2::new(u32::try_from(tile.x).ok()?, u32::try_from(tile.y).ok()?);
    if tile_to_chunk_coord(t.x, t.y, matrix.size) != chunk.coord {
        return None;
    }
    let size = matrix.size.max(UVec2::ONE);
    Some(((t.y % size.y) * size.x + t.x % size.x) as usize)
}

/// Rain in mm/h and wind in m/s over a tile.
fn weather_at(chunks: &FireChunks, tile: IVec2) -> (f32, Vec2) {
    chunks
        .iter()
        .find(|(chunk, matrix, ..)| cell_in(chunk, matrix, tile).is_some())
        .and_then(|(.., weather)| weather.map(|w| (w.rain_mm_h, w.wind_mps)))
        .unwrap_or_default()
}

/// Heat of the ground, 0..1.
fn heat_at(chunks: &FireChunks, tile: IVec2) -> f32 {
    chunks
        .iter()
        .find_map(|(chunk, matrix, overlay, _)| cell_in(chunk, matrix, tile).and_then(|i| overlay.heat.get(i).copied()))
        .unwrap_or_default()
}

/// Unit downhill direction from the four neighbours, or zero on level ground.
fn downhill(chunks: &FireChunks, tile: IVec2) -> Vec2 {
    let height = |t: IVec2| {
        chunks.iter().find_map(|(chunk, matrix, ..)| {
            cell_in(chunk, matrix, t).and_then(|i| matrix.elevation.get(i).copied())
        })
    };
    let Some(here) = height(tile) else {
        return Vec2::ZERO;
    };
    let at = |d: IVec2| height(tile + d).unwrap_or(here);
    Vec2::new(at(IVec2::NEG_X) - at(IVec2::X), at(IVec2::NEG_Y) - at(IVec2::Y)).normalize_or_zero()
}

/// Burning liquid ignites the tiles it covers. After the first tick its radiant heat also
/// reaches tiles around it, leaning downwind. That adds heat only: bare ground does not burn.
fn add_hot_tiles(tiles: &mut HotTiles, spill: &ContentsSpill, wind_mps: Vec2) {
    let left = SPILL_FUEL * spill.remaining / spill.released().max(1e-4);
    let lean = (wind_mps * 1.5).clamp_length_max(SPILL_HEAT_REACH_M);
    let origin = tile_center_world_m(spill.tile);
    let mut add = |tile: IVec2, heat: f32, wet: Option<f32>| {
        let at = tiles.entry((tile.x, tile.y)).or_default();
        *at = (at.0.max(heat), wet.map_or(at.1, |w| Some(at.1.unwrap_or(0.0).max(w))));
    };
    // The struck tile always burns; the fire starts there.
    add(spill.tile, SPILL_IGNITION_HEAT, Some(left));
    if spill.flashed {
        for patch in spill.patches().iter().filter(|p| p.lit > 0.0) {
            let at = origin + patch.offset_m;
            // A splash wets a small part of its tile.
            let (heat, wet) = if patch.splash { (0.4, SPLASH_FUEL * left) } else { (SPILL_IGNITION_HEAT, left) };
            add(xz_to_world_tile(at), heat, Some(wet));
            let radius = patch.radius_m * patch.lit.sqrt();
            let reach = if patch.splash { radius } else { radius + SPILL_HEAT_REACH_M };
            let centre = at + if patch.splash { Vec2::ZERO } else { lean };
            let span = (reach / TILE_METRES_GAMEPLAY).ceil() as i32;
            let middle = xz_to_world_tile(centre);
            for dy in -span..=span {
                for dx in -span..=span {
                    let tile = middle + IVec2::new(dx, dy);
                    let gap = tile_center_world_m(tile).distance(centre) - radius;
                    if gap <= 0.0 && !patch.splash {
                        add(tile, SPILL_IGNITION_HEAT, (tile_center_world_m(tile).distance(at) <= radius).then_some(left));
                    } else if gap < reach - radius {
                        let near = 1.0 - gap / SPILL_HEAT_REACH_M;
                        add(tile, SPILL_NEIGHBOUR_HEAT * spill.fuel.law().radiant * near, None);
                    }
                }
            }
        }
    }
}

/// One write per tile and step. The ground's fuel follows the liquid on it, so it runs out with
/// the spill and nothing burns on afterwards.
fn heat_ground(chunks: &mut FireChunks, tiles: &HotTiles) {
    if tiles.is_empty() {
        return;
    }
    for (chunk, matrix, mut overlay, _) in chunks.iter_mut() {
        for (&(x, y), &(heat, wet)) in tiles {
            let Some(i) = cell_in(chunk, matrix, IVec2::new(x, y)) else {
                continue;
            };
            if i >= overlay.heat.len() || i >= overlay.fuel.len() {
                continue;
            }
            if let Some(fuel) = wet {
                overlay.fuel[i] = fuel;
            }
            overlay.heat[i] = overlay.heat[i].max(heat).min(1.0);
        }
    }
}

/// Place a spill on the first footprint tile of a site, or the world origin tile.
#[must_use]
pub fn spill_tile_for_site(tiles: &[IVec2], fallback_xz: Option<Vec2>) -> IVec2 {
    tiles
        .first()
        .copied()
        .or_else(|| fallback_xz.map(xz_to_world_tile))
        .unwrap_or(IVec2::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foam_from_enough_engines_puts_a_pool_out_for_good_and_too_little_only_holds_it() {
        let secs = |jets| {
            let mut s = spill(SpillFuel::Gasoline, 200.0);
            (1..600).find(|_| {
                s.take_foam(jets, 1.0);
                s.foam >= 1.0
            })
        };
        assert_eq!(secs(0), None);
        let (one, four) = (secs(1).unwrap(), secs(4).unwrap());
        assert!(four < 60 && one > 3 * four, "{one} {four}");
        let mut s = spill(SpillFuel::Gasoline, 200.0);
        s.take_foam(4, 5.0);
        let held = s.foam;
        s.take_foam(0, 5.0);
        assert!(s.foam < held && held < 1.0, "it burns through when they leave");
    }
    use crate::economy::resource_flow::{
        CanonicalSlot, CompartmentId, ReleaseReceipt,
    };
    use crate::entities::types::p_enumz::ResourceType;
    use crate::systems::sim_control::SimStepClock;
    use bevy::ecs::system::RunSystemOnce;

    fn receipt(accepted: f32, sequence: u64) -> ReleaseReceipt {
        ReleaseReceipt {
            incident: IncidentId { owner: 1, instance_generation: 1, sequence },
            compartment: CompartmentId("A".into()),
            requested: accepted,
            accepted,
            physical_after: 70.0,
            compartment_after: 30.0,
        }
    }

    fn app_with_paved_cell() -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(SimStepClock { due: 1, steps: 1, ..SimStepClock::default() })
            .init_resource::<AcceptedReleaseInbox>()
            .init_resource::<ContentsSpillBook>();
        let size = UVec2::new(4, 4);
        let n = 16;
        let entity = app
            .world_mut()
            .spawn((
                Chunk { coord: IVec2::ZERO },
                ChunkCellMatrix::new(size),
                ChunkFireOverlay {
                    heat: vec![0.0; n],
                    fuel: vec![0.0; n],
                    smoke: vec![0.0; n],
                    toxic: vec![0.0; n],
                    burn_hold: vec![0; n],
                },
            ))
            .id();
        (app, entity)
    }

    fn push(app: &mut App, accepted: f32, sequence: u64) {
        app.world_mut().resource_mut::<AcceptedReleaseInbox>().pending.push(
            crate::economy::resource_flow::AcceptedReleaseEvent {
                receipt: receipt(accepted, sequence),
                site_id: 1,
                slot: CanonicalSlot::Typed(ResourceType::Diesel),
                tile: IVec2::new(1, 1),
                place_m: Vec2::ZERO,
                escape: Escape::default(),
            },
        );
    }

    #[test]
    fn empty_release_does_not_ignite() {
        let (mut app, chunk) = app_with_paved_cell();
        push(&mut app, 0.0, 1);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        assert!(app.world().resource::<ContentsSpillBook>().spills.is_empty());
        assert_eq!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[5], 0.0);
    }

    fn spill(fuel: SpillFuel, amount: f32) -> ContentsSpill {
        ContentsSpill::new(IncidentId { owner: 7, instance_generation: 1, sequence: 1 }, 7, IVec2::ZERO, fuel, amount)
    }

    /// Seconds a spill burns when it is never rained on.
    fn burn_time(fuel: SpillFuel, amount: f32) -> u32 {
        let mut s = spill(fuel, amount);
        let mut secs = 0;
        while s.remaining > amount * 0.01 && secs < 5000 {
            s.age_secs += 1.0;
            s.fire_secs += 1.0;
            let burned = s.remaining.min(s.burn_per_sec());
            s.remaining -= burned;
            s.consumed += burned;
            secs += 1;
        }
        secs
    }

    #[test]
    fn paved_spill_heats_its_tile_first_then_the_ground_around_it() {
        let (mut app, chunk) = app_with_paved_cell();
        push(&mut app, 200.0, 2);
        let mut waited = 0;
        while app.world().resource::<ContentsSpillBook>().spills.first().is_none_or(|s| !s.flashed) {
            app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
            waited += 1;
        }
        assert!((2..6).contains(&waited), "diesel has to warm up first: {waited} s");
        let first = app.world().resource::<ContentsSpillBook>().spills[0].clone();
        assert!(first.flashed && first.consumed > 0.0);
        assert!((first.released() - 200.0).abs() < 1e-3);
        let overlay = app.world().get::<ChunkFireOverlay>(chunk).unwrap();
        assert!(overlay.heat[5] >= SPILL_IGNITION_HEAT && overlay.fuel[5] >= SPILL_FUEL);
        assert_eq!(overlay.heat[6], 0.0, "neighbour waits for the next tick");
        push(&mut app, 200.0, 2);
        for _ in 0..40 {
            app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        }
        let book = app.world().resource::<ContentsSpillBook>();
        assert_eq!(book.spills.len(), 1, "the same incident never spills twice");
        assert!((book.spills[0].released() - 200.0).abs() < 1e-2);
        assert!(book.spills[0].neighbour_exposed);
        let heat = &app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat;
        for i in [1, 4, 6, 9] {
            assert!(heat[i] > 0.0, "tile {i} beside a big pool fire is heated");
        }
    }

    #[test]
    fn a_spill_begins_when_it_escapes_and_is_drawn_from_its_first_moment() {
        let (mut app, _) = app_with_paved_cell();
        app.insert_resource(SimStepClock { due: 0, part_micros: 600_000, ..SimStepClock::default() });
        push(&mut app, 200.0, 3);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let s = app.world().resource::<ContentsSpillBook>().spills[0].clone();
        assert_eq!((s.consumed, s.remaining), (0.0, 200.0), "nothing burns between steps");
        assert!(s.drawn_ahead(0.6).age_secs.abs() < 1e-5);
        app.insert_resource(SimStepClock { due: 1, steps: 1, ..SimStepClock::default() });
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let s = &app.world().resource::<ContentsSpillBook>().spills[0];
        assert!((s.age_secs - 0.4).abs() < 1e-5, "0.4 s old at the next step: {}", s.age_secs);
    }

    #[test]
    fn each_substance_catches_at_its_own_temperature() {
        use SpillFuel::{Crude, Diesel, Gasoline, JetFuel};
        let wait = |fuel, heat| spill(fuel, 100.0).catches_after_secs(heat);
        assert_eq!(wait(Gasoline, 0.0), 0.0, "its vapour burns at any outdoor temperature");
        assert!(wait(JetFuel, 0.0) > 0.0 && wait(JetFuel, 0.0) < wait(Diesel, 0.0));
        assert!(wait(Diesel, 0.0) < wait(Crude, 0.0));
        assert!(wait(Crude, 0.8) < 0.3 * wait(Crude, 0.0), "flames nearby bring it on");
    }

    #[test]
    fn each_liquid_spreads_and_burns_at_its_own_pace() {
        use SpillFuel::{Crude, Diesel, Gasoline};
        let [gasoline, diesel, crude] = [Gasoline, Diesel, Crude].map(|f| (spill(f, 200.0), burn_time(f, 200.0)));
        assert!(gasoline.0.pool_radius_m() > diesel.0.pool_radius_m());
        assert!(diesel.0.pool_radius_m() > crude.0.pool_radius_m());
        assert!(gasoline.1 * 2 < diesel.1 && diesel.1 < crude.1, "{} {} {}", gasoline.1, diesel.1, crude.1);
        let width_after = |f: SpillFuel| {
            let mut s = spill(f, 200.0);
            s.age_secs = 4.0;
            s.patches()[0].radius_m / s.pool_radius_m()
        };
        assert!(width_after(Gasoline) > width_after(Diesel) && width_after(Diesel) > width_after(Crude));
    }

    #[test]
    fn the_fire_runs_across_the_pool_and_down_the_stream() {
        let mut s = spill(SpillFuel::Diesel, 200.0);
        s.flow = Vec2::X;
        s.age_secs = 60.0;
        s.fire_secs = 3.0;
        let early = s.patches();
        assert!(early[0].lit > 0.0 && early[0].lit < 0.5, "only the edge is alight: {}", early[0].lit);
        assert_eq!(early[RUNNEL_PATCHES as usize].lit, 0.0, "the end of the stream is still wet");
        assert!(early[RUNNEL_PATCHES as usize].offset_m.x > s.pool_radius_m(), "it runs downhill");
        s.fire_secs = 120.0;
        assert!(s.patches().iter().all(|p| p.lit >= 1.0));
        s.consumed = 180.0;
        s.remaining = 20.0;
        let late = s.patches();
        assert!(late[0].radius_m < early[0].radius_m, "a pool running dry shrinks");
        assert!(late.iter().all(|p| !p.splash), "splashes are long gone");
    }

    #[test]
    fn a_hit_throws_liquid_far_and_a_split_tank_pours_one_way() {
        let of = |cause, toward, force, wind_mps| {
            let mut s = spill(SpillFuel::Diesel, 200.0);
            (s.escape, s.wind_mps) = (Escape { cause, toward, force }, wind_mps);
            s
        };
        let settled = |s: &ContentsSpill| {
            let mut s = s.clone();
            s.age_secs = 90.0;
            s.patches()
        };
        let thrown = |s: &ContentsSpill| settled(s).iter().filter(|p| p.splash).count();
        let far = |s: &ContentsSpill| settled(s).iter().filter(|p| p.splash).map(|p| p.offset_m.length()).fold(0.0, f32::max);
        let hard = of(EscapeCause::Struck, Vec2::X, 1.0, Vec2::ZERO);
        let soft = of(EscapeCause::Struck, Vec2::X, 0.1, Vec2::ZERO);
        let split = of(EscapeCause::Split, Vec2::X, 0.8, Vec2::ZERO);
        assert!(thrown(&hard) > thrown(&soft) && far(&hard) > far(&soft));
        assert!(thrown(&hard) > thrown(&split) + 3);
        let ahead = settled(&hard).iter().filter(|p| p.splash && p.offset_m.x > 0.0).count();
        assert!(ahead * 2 > thrown(&hard), "most of it lands beyond the hit");
        let share = |s: &ContentsSpill| {
            let mut s = s.clone();
            s.age_secs = 6.0;
            s.patches()[0].radius_m / s.pool_radius_m()
        };
        assert!(share(&hard) > share(&split), "a smashed tank empties faster than a torn one");
        let windy = of(EscapeCause::Struck, Vec2::ZERO, 1.0, Vec2::Y * 12.0);
        let mean = |s: &ContentsSpill| {
            let drops: Vec<f32> = settled(s).iter().filter(|p| p.splash).map(|p| p.offset_m.y).collect();
            drops.iter().sum::<f32>() / drops.len() as f32
        };
        assert!(mean(&windy) > 0.0, "drops drift downwind: {}", mean(&windy));
        let other = of(EscapeCause::Struck, Vec2::Y, 1.0, Vec2::ZERO);
        assert_ne!(settled(&hard), settled(&other));
        assert_eq!(settled(&hard), settled(&hard.clone()), "the same spill never changes shape");
    }

    #[test]
    fn the_time_left_is_the_time_it_takes_and_nothing_burns_on() {
        let (mut app, chunk) = app_with_paved_cell();
        push(&mut app, 200.0, 5);
        let step = |app: &mut App| app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        for _ in 0..30 {
            step(&mut app);
        }
        let expected = app.world().resource::<ContentsSpillBook>().spills[0].burns_out_in_secs();
        let mut secs = 0.0;
        while !app.world().resource::<ContentsSpillBook>().spills.is_empty() && secs < 5000.0 {
            step(&mut app);
            secs += 1.0;
        }
        assert!((secs - expected).abs() < expected * 0.1 + 2.0, "{secs} s, foretold {expected} s");
        assert!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().fuel[5] < 0.05, "the ground is burnt out too");
    }

    #[test]
    fn pause_does_not_burn_a_waiting_spill() {
        let (mut app, _) = app_with_paved_cell();
        app.insert_resource(SimStepClock { due: 0, steps: 1, ..SimStepClock::default() });
        app.world_mut().resource_mut::<ContentsSpillBook>().spills.push(ContentsSpill {
            flashed: true,
            consumed: 12.0,
            ..ContentsSpill::new(IncidentId { owner: 1, instance_generation: 1, sequence: 3 }, 1, IVec2::new(1, 1), SpillFuel::Diesel, 18.0)
        });
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        assert!((app.world().resource::<ContentsSpillBook>().spills[0].remaining - 18.0).abs() < 1e-4);
    }

    #[test]
    fn rain_suppresses_burn_and_reload_keeps_one_flash() {
        let (mut app, chunk) = app_with_paved_cell();
        app.world_mut().entity_mut(chunk).insert(ChunkWeather {
            rain_intensity: 1.0,
            rain_mm_h: 8.0,
            fog_density: 0.0,
            snow_depth: 0.0,
            wind_speed: 0.0,
            wind_mps: Vec2::ZERO,
            gust_mps: 0.0,
            cloud: 0.0,
            lightning_risk: 0.0,
            visibility_factor: 1.0,
            soil_moisture: 0.0,
        });
        push(&mut app, 30.0, 4);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!((book.spills[0].remaining - 30.0).abs() < 1e-4);
        assert!(book.spills[0].suppressed);
        assert!(!book.spills[0].flashed);
        assert_eq!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[5], 0.0);

        app.world_mut().entity_mut(chunk).remove::<ChunkWeather>();
        let saved = app.world().resource::<ContentsSpillBook>().clone();
        let text = ron::to_string(&saved).unwrap();
        let restored: ContentsSpillBook = ron::from_str(&text).unwrap();
        app.insert_resource(restored);
        for _ in 0..6 {
            app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        }
        let book = app.world().resource::<ContentsSpillBook>();
        assert!(book.spills[0].flashed);
        assert!(book.spills[0].remaining < 30.0);
        let flashed = book.spills[0].flashed;
        for _ in 0..1000 {
            app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        }
        let book = app.world().resource::<ContentsSpillBook>();
        assert!(book.spills.is_empty(), "exhausted contents leave no spill");
        assert!(flashed);
        assert!(book.consumed_ids.contains(&(1, 1, 4)));
    }
}
