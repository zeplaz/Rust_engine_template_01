//! RD-10 road condition (PLAN-ROADS-v1): weather, water and blasts wear the roads short of
//! closing them (closing is the flood / debris books' job, D-4; bridge decks fall in `bridges`).
//!
//! - **Mud**: an unpaved road (track, dirt, gravel) in a chunk whose soil is wet past
//!   `offroad.mud_from_moisture` runs at its tier's `wet_speed_mul`, scaled by how wet it is.
//! - **Flood erosion**: water standing on a road washes it out (`damage` grows per flooded
//!   minute, faster on lower tiers, slowest on concrete). At [`WASHED_OUT_DAMAGE`] it is broken
//!   through and routes go round it until it is rebuilt.
//! - **Blast damage**: a blast near a road breaks its surface (`damage` by the blast's falloff at
//!   the road; paved roads take half). Craters deep enough to close it stay with the debris book.
//! - A damaged road is slower (`1 + damage_slow × damage`) until it is mended: a repair order
//!   (`construction::corridor_works::road_repair`) hauls the material and hands the finished stretch
//!   in as a [`RoadMend`]. An upgrade order changes the edge's profile and the damage resets.
//!
//! Sole writer of [`RoadConditionBook`]: [`publish_road_condition_system`]. The road traffic
//! publisher folds [`RoadConditionBook::time_mul`] into each edge's travel time.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::bridges::BridgeBook;
use crate::infrastructure::RoadTier;
use crate::systems::transport::{TransportEdgeDirectory, TransportEdgeId};
use crate::terrain::world_scale_contract::{CHUNK_TILES_SIM, TILE_METRES_GAMEPLAY};

/// Condition of one road edge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoadCondition {
    /// Profile the condition belongs to; a new profile (rebuilt / upgraded) starts fresh.
    pub profile: String,
    /// Travel-time multiplier from mud (1 = dry).
    pub mud_mul: f32,
    /// Surface damage 0..1 (erosion + blasts).
    pub damage: f32,
}

/// Road condition by edge. Sole writer: [`publish_road_condition_system`].
#[derive(Resource, Debug, Default, Clone)]
pub struct RoadConditionBook {
    pub by_edge: BTreeMap<u64, RoadCondition>,
    /// Bumps when some edge's time multiplier moves by a tenth (routes re-plan on real changes).
    pub revision: u64,
    buckets: BTreeMap<u64, u16>,
    blast_seq: u64,
    last_step: u64,
    /// Damage from a loaded save, until the loaded roads are there to carry it.
    loaded: Vec<SavedRoadDamage>,
    /// Node tiles each `by_edge` row lies between: edge ids are given out anew on every rebuild.
    ends: BTreeMap<u64, Ends>,
}

/// Node tiles at the two ends of a road stretch.
type Ends = (IVec2, IVec2);

fn ends_of(meta: &crate::systems::transport::TransportEdgeMeta) -> Option<Ends> {
    Some((parse_tile(&meta.head_key)?, parse_tile(&meta.tail_key)?))
}

/// Whether one road stretch runs along the other: a piece left by a split, or a longer stretch it
/// became part of. A junction tile may sit a little off a slanting line.
pub(crate) fn lies_along(a: (IVec2, IVec2), b: (IVec2, IVec2)) -> bool {
    const OFF_LINE_TILES: f32 = 0.75;
    let on = |s: Ends, t: Ends| {
        [s.0, s.1].iter().all(|p| dist_to_segment(t.0.as_vec2(), t.1.as_vec2(), p.as_vec2()) <= OFF_LINE_TILES)
    };
    on(a, b) || on(b, a)
}

/// Damage of one road edge in a play save. By its ends: edge ids are given out anew on a load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedRoadDamage {
    pub head_key: String,
    pub tail_key: String,
    pub profile: String,
    pub damage: f32,
}

/// A repaired stretch: this much damage comes off the edge between the two tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadMend {
    pub head_key: String,
    pub tail_key: String,
    pub damage: f32,
}

/// Finished repairs on their way into the [`RoadConditionBook`], which its writer drains.
#[derive(Resource, Debug, Default)]
pub struct RoadMendQueue {
    pub mends: Vec<RoadMend>,
}

fn same_ends(meta: &crate::systems::transport::TransportEdgeMeta, head: &str, tail: &str) -> bool {
    (meta.head_key == head && meta.tail_key == tail) || (meta.head_key == tail && meta.tail_key == head)
}

impl RoadConditionBook {
    /// Every damaged edge, for a play save.
    #[must_use]
    pub fn to_save(&self, directory: &TransportEdgeDirectory) -> Vec<SavedRoadDamage> {
        self.by_edge
            .iter()
            .filter(|(_, c)| c.damage > 0.0)
            .filter_map(|(id, c)| {
                let meta = directory.by_edge.get(&TransportEdgeId(*id))?;
                Some(SavedRoadDamage {
                    head_key: meta.head_key.clone(),
                    tail_key: meta.tail_key.clone(),
                    profile: c.profile.clone(),
                    damage: c.damage,
                })
            })
            .chain(self.loaded.iter().cloned())
            .collect()
    }

    /// Every damaged stretch: its node tiles and damage.
    pub fn damaged<'a>(
        &'a self,
        directory: &'a TransportEdgeDirectory,
    ) -> impl Iterator<Item = ((IVec2, IVec2), f32)> + 'a {
        self.by_edge.iter().filter(|(_, c)| c.damage > 0.0).filter_map(|(id, c)| {
            let ends = self.ends.get(id).copied().or_else(|| directory.by_edge.get(&TransportEdgeId(*id)).and_then(ends_of));
            Some((ends?, c.damage))
        })
    }

    /// After a rebuild of the road graph, moves each row to the edges now lying where it was. A
    /// split road keeps it on both pieces, a merged one takes the worst; a new surface starts
    /// fresh. `true` when rows moved.
    fn follow_roads(&mut self, directory: &TransportEdgeDirectory) -> bool {
        let here = |id: &u64| directory.by_edge.get(&TransportEdgeId(*id)).and_then(ends_of);
        if directory.by_edge.is_empty() || self.ends.iter().all(|(id, at)| here(id) == Some(*at)) {
            return false;
        }
        let by_edge = &mut self.by_edge;
        let old: Vec<(Ends, RoadCondition)> = std::mem::take(&mut self.ends)
            .into_iter()
            .filter_map(|(id, at)| Some((at, by_edge.remove(&id)?)))
            .collect();
        for (id, meta) in &directory.by_edge {
            let Some(at) = ends_of(meta) else {
                continue;
            };
            let along = old.iter().filter(|(was, c)| c.profile == meta.profile && lies_along(at, *was));
            let same = along.clone().find(|(was, _)| *was == at || *was == (at.1, at.0));
            if let Some((_, c)) = same.or_else(|| along.max_by(|a, b| a.1.damage.total_cmp(&b.1.damage))) {
                self.by_edge.insert(id.0, c.clone());
                self.ends.insert(id.0, at);
            }
        }
        true
    }

    /// Drops the replaced world's condition and takes a loaded save's damage. The next publish only
    /// notes the time, so the loaded roads are in place before the damage is laid on them.
    pub fn restore(&mut self, saved: Vec<SavedRoadDamage>) {
        *self = Self {
            revision: self.revision.wrapping_add(1),
            blast_seq: self.blast_seq,
            last_step: u64::MAX,
            loaded: saved,
            ..Self::default()
        };
    }

    /// Whether the damage of a loaded save is on its roads (always, without a load).
    #[must_use]
    pub fn settled(&self) -> bool {
        self.loaded.is_empty()
    }

    /// Travel-time multiplier on `id` from mud and damage (1 = good road, dry).
    #[must_use]
    pub fn time_mul(&self, id: TransportEdgeId) -> f32 {
        let t = &crate::infrastructure::road_tier_table().condition;
        self.by_edge.get(&id.0).map_or(1.0, |c| {
            let damage = if c.damage >= WASHED_OUT_DAMAGE { WASHED_OUT_TIME_MUL } else { 1.0 + t.damage_slow * c.damage };
            c.mud_mul * damage
        })
    }

    /// The road on `id` is washed out ([`WASHED_OUT_DAMAGE`]).
    #[must_use]
    pub fn washed_out(&self, id: TransportEdgeId) -> bool {
        self.damage(id) >= WASHED_OUT_DAMAGE
    }

    #[must_use]
    pub fn damage(&self, id: TransportEdgeId) -> f32 {
        self.by_edge.get(&id.0).map_or(0.0, |c| c.damage)
    }

    #[must_use]
    pub fn muddy(&self, id: TransportEdgeId) -> bool {
        self.by_edge.get(&id.0).is_some_and(|c| c.mud_mul > 1.01)
    }
}

/// Time multiplier from mud on `tier` at soil `moisture` (0..1).
#[must_use]
pub fn mud_time_mul(tier: RoadTier, moisture: f32) -> f32 {
    if !tier.is_unpaved() {
        return 1.0;
    }
    let from = crate::infrastructure::road_tier_table().offroad.mud_from_moisture;
    if moisture <= from {
        return 1.0;
    }
    let share = ((moisture - from) / (1.0 - from).max(1e-3)).clamp(0.0, 1.0);
    let speed = 1.0 - (1.0 - tier.spec().wet_speed_mul.clamp(0.05, 1.0)) * share;
    1.0 / speed
}

/// Damage per flooded minute on `tier`: lower tiers wash out faster, but a flood standing on
/// tarmac or concrete undermines it too (scoured base, lifted slabs), only more slowly.
#[must_use]
pub fn erosion_per_min(tier: RoadTier) -> f32 {
    let base = crate::infrastructure::road_tier_table().condition.flood_erosion_per_min;
    match tier {
        RoadTier::Track => base * 2.0,
        RoadTier::Dirt => base * 1.5,
        RoadTier::Gravel => base,
        RoadTier::Paved => base * 0.5,
        RoadTier::Concrete | RoadTier::Motorway => base * 0.35,
    }
}

/// Damage at which a road is washed out: broken through, not just rough. Trucks treat it as
/// all but closed (routes go round) until it is rebuilt.
pub const WASHED_OUT_DAMAGE: f32 = 0.8;

/// Travel-time multiplier of a washed-out road (routes go round it).
const WASHED_OUT_TIME_MUL: f32 = 25.0;

/// Damage a blast does to a road of `tier` whose nearest point is `dist_m` from the centre.
#[must_use]
pub fn blast_road_damage(tier: RoadTier, dist_m: f32, radius_m: f32, peak: f32) -> f32 {
    let t = &crate::infrastructure::road_tier_table().condition;
    let reach = radius_m * t.blast_reach_mul;
    if dist_m >= reach || reach <= 0.0 {
        return 0.0;
    }
    let falloff = 1.0 - dist_m / reach;
    let hardness = if tier.is_unpaved() { 1.0 } else { 0.5 };
    (falloff * (peak / t.blast_full_damage).min(1.0) * hardness).clamp(0.0, 1.0)
}

pub(crate) fn parse_tile(key: &str) -> Option<IVec2> {
    let (x, z) = key.strip_prefix('t')?.split_once('_')?;
    Some(IVec2::new(x.parse().ok()?, z.parse().ok()?))
}

fn dist_to_segment(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (a + d * t).distance(p)
}

/// Whether a bridge carries the road at `tile` above the water: the river under a deck does no harm
/// to the road on it, a flood over the deck does.
fn deck_keeps_dry(book: &BridgeBook, tile: IVec2) -> bool {
    let p = tile.as_vec2() + 0.5;
    book.bridges.iter().any(|b| !b.is_overpass && !b.overtopped && b.distance_to(p) < 0.75)
}

/// Weather the publisher reads (soil moisture per chunk).
type ChunkMoisture<'w, 's> = Query<'w, 's, (&'static crate::terrain::generation::Chunk, &'static crate::systems::weather::ChunkWeather)>;

/// Recompute mud, erosion, blast damage and finished repairs per road edge every
/// `condition.interval_steps` sim steps.
pub fn publish_road_condition_system(
    clock: Option<Res<crate::systems::sim_control::SimStepClock>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    flood: Option<Res<crate::systems::water::FloodRouteBlockBook>>,
    blasts: Option<Res<crate::construction::BlastCraterBook>>,
    weather: ChunkMoisture,
    bridges: Option<Res<BridgeBook>>,
    mends: Option<ResMut<RoadMendQueue>>,
    mut book: ResMut<RoadConditionBook>,
) {
    let (Some(clock), Some(directory)) = (clock, directory) else {
        return;
    };
    let t = &crate::infrastructure::road_tier_table().condition;
    // At once, paused or not: until then the rows sit on other roads' ids.
    if directory.is_changed() && book.bypass_change_detection().follow_roads(&directory) {
        book.revision = book.revision.wrapping_add(1);
    }
    if clock.steps < book.last_step {
        book.last_step = clock.steps;
        return;
    }
    if clock.steps < book.last_step.saturating_add(t.interval_steps) {
        return;
    }
    let minutes = (clock.steps - book.last_step) as f32 * clock.step_micros as f32 / 60e6;
    book.last_step = clock.steps;
    let moisture: BTreeMap<(i32, i32), f32> = weather.iter().map(|(c, w)| ((c.coord.x, c.coord.y), w.soil_moisture)).collect();
    let new_blasts: Vec<(Vec2, f32, f32)> = blasts
        .as_deref()
        .map(|b| b.recent.iter().filter(|(seq, ..)| *seq > book.blast_seq).map(|(_, c, r, d)| (*c, *r, *d)).collect())
        .unwrap_or_default();
    if let Some(b) = blasts.as_deref() {
        book.blast_seq = b.recent.iter().map(|(s, ..)| *s).max().unwrap_or(book.blast_seq).max(book.blast_seq);
    }
    let mended = mends.filter(|m| !m.mends.is_empty()).map(|mut m| std::mem::take(&mut m.mends)).unwrap_or_default();
    // No roads yet: the loaded damage waits for them.
    let loaded = if directory.by_edge.is_empty() { Vec::new() } else { std::mem::take(&mut book.loaded) };
    let mut edges: Vec<(&TransportEdgeId, &_)> = directory.by_edge.iter().collect();
    edges.sort_by_key(|(id, _)| id.0);
    let mut next: BTreeMap<u64, RoadCondition> = BTreeMap::new();
    let mut ends = BTreeMap::new();
    for (id, meta) in edges {
        let (Some(tier), Some(a), Some(b)) = (RoadTier::from_profile_id(&meta.profile), parse_tile(&meta.head_key), parse_tile(&meta.tail_key)) else {
            continue;
        };
        let mut c = match book.by_edge.get(&id.0) {
            Some(old) if old.profile == meta.profile => old.clone(),
            _ => {
                let saved = loaded.iter().find(|s| s.profile == meta.profile && same_ends(meta, &s.head_key, &s.tail_key));
                RoadCondition { profile: meta.profile.clone(), mud_mul: 1.0, damage: saved.map_or(0.0, |s| s.damage) }
            }
        };
        let mid = (a + b) / 2;
        let chunk = mid.div_euclid(IVec2::splat(CHUNK_TILES_SIM as i32));
        c.mud_mul = mud_time_mul(tier, moisture.get(&(chunk.x, chunk.y)).copied().unwrap_or(0.0));
        // A repair takes off what it was billed for: damage done since then stays.
        // The stretch may have been split or joined since it was billed.
        let billed = |m: &&RoadMend| {
            parse_tile(&m.head_key).zip(parse_tile(&m.tail_key)).is_some_and(|at| lies_along((a, b), at))
        };
        for m in mended.iter().filter(billed) {
            c.damage = (c.damage - m.damage).max(0.0);
        }
        // Deep water on the tile reaches the road only where no bridge holds it up out of the river.
        let wet = |key: &str, tile: IVec2| {
            flood.as_deref().is_some_and(|f| f.blocks_key(key))
                && !bridges.as_deref().is_some_and(|book| deck_keeps_dry(book, tile))
        };
        let flooded = wet(&meta.head_key, a) || wet(&meta.tail_key, b);
        if flooded {
            c.damage += erosion_per_min(tier) * minutes;
        }
        let (pa, pb) = ((a.as_vec2() + 0.5) * TILE_METRES_GAMEPLAY, (b.as_vec2() + 0.5) * TILE_METRES_GAMEPLAY);
        for (centre, radius, peak) in &new_blasts {
            c.damage += blast_road_damage(tier, dist_to_segment(pa, pb, *centre), *radius, *peak);
        }
        c.damage = c.damage.clamp(0.0, 1.0);
        if c.mud_mul > 1.0 || c.damage > 0.0 {
            next.insert(id.0, c);
            ends.insert(id.0, (a, b));
        }
    }
    let buckets: BTreeMap<u64, u16> = next
        .iter()
        .map(|(id, c)| {
            let damage = if c.damage >= WASHED_OUT_DAMAGE { WASHED_OUT_TIME_MUL } else { 1.0 + t.damage_slow * c.damage };
            (*id, ((c.mud_mul * damage) * 10.0).round().min(f32::from(u16::MAX)) as u16)
        })
        .filter(|(_, b)| *b > 10)
        .collect();
    if buckets != book.buckets {
        book.buckets = buckets;
        book.revision = book.revision.wrapping_add(1);
    }
    book.by_edge = next;
    book.ends = ends;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mud_slows_unpaved_roads_only_and_more_when_wetter() {
        let from = crate::infrastructure::road_tier_table().offroad.mud_from_moisture;
        assert_eq!(mud_time_mul(RoadTier::Dirt, from * 0.5), 1.0, "dry");
        let damp = mud_time_mul(RoadTier::Dirt, (from + 1.0) * 0.5);
        let soaked = mud_time_mul(RoadTier::Dirt, 1.0);
        assert!(damp > 1.0 && soaked > damp, "{damp} {soaked}");
        assert!((soaked - 1.0 / RoadTier::Dirt.spec().wet_speed_mul).abs() < 1e-3, "full mud = the tier's wet speed");
        assert_eq!(mud_time_mul(RoadTier::Paved, 1.0), 1.0, "paved stays fast");
    }

    #[test]
    fn floods_wash_out_every_road_lower_tiers_faster_and_blasts_break_paved_less() {
        assert!(erosion_per_min(RoadTier::Track) > erosion_per_min(RoadTier::Gravel));
        assert!(erosion_per_min(RoadTier::Gravel) > erosion_per_min(RoadTier::Paved));
        assert!(erosion_per_min(RoadTier::Paved) > erosion_per_min(RoadTier::Concrete));
        assert!(erosion_per_min(RoadTier::Concrete) > 0.0, "a flood undermines concrete too");
        let full = crate::infrastructure::road_tier_table().condition.blast_full_damage;
        let near = blast_road_damage(RoadTier::Gravel, 0.0, 20.0, full);
        assert!((near - 1.0).abs() < 1e-3);
        assert!((blast_road_damage(RoadTier::Paved, 0.0, 20.0, full) - 0.5).abs() < 1e-3);
        assert_eq!(blast_road_damage(RoadTier::Gravel, 1000.0, 20.0, full), 0.0, "out of reach");
    }

    #[test]
    fn a_repair_takes_off_its_share_and_damage_comes_back_from_a_save() {
        use crate::systems::transport::TransportEdgeMeta;
        let road = |id: u64| {
            let mut dir = TransportEdgeDirectory::default();
            dir.by_edge.insert(
                TransportEdgeId(id),
                TransportEdgeMeta { profile: RoadTier::Paved.profile_id().into(), head_key: "t0_0".into(), tail_key: "t8_0".into(), ..Default::default() },
            );
            dir
        };
        let mut old = RoadConditionBook::default();
        old.by_edge.insert(7, RoadCondition { profile: RoadTier::Paved.profile_id().into(), mud_mul: 1.0, damage: 0.9 });
        let saved = old.to_save(&road(7));

        let mut app = App::new();
        let mut book = RoadConditionBook::default();
        book.restore(saved);
        app.insert_resource(road(3))
            .insert_resource(book)
            .init_resource::<RoadMendQueue>()
            .insert_resource(crate::systems::sim_control::SimStepClock::default())
            .add_systems(Update, publish_road_condition_system);
        let step = |app: &mut App, steps: u64| {
            app.world_mut().resource_mut::<crate::systems::sim_control::SimStepClock>().steps = steps;
            app.update();
            app.world().resource::<RoadConditionBook>().damage(TransportEdgeId(3))
        };
        step(&mut app, 100);
        assert!(!app.world().resource::<RoadConditionBook>().settled());
        assert_eq!(step(&mut app, 10_000), 0.9, "on the road's new id");
        let mend = |damage| RoadMend { head_key: "t8_0".into(), tail_key: "t0_0".into(), damage };
        app.world_mut().resource_mut::<RoadMendQueue>().mends.push(mend(0.6));
        assert!((step(&mut app, 20_000) - 0.3).abs() < 1e-5, "what came after the bill stays");
        app.world_mut().resource_mut::<RoadMendQueue>().mends.push(mend(0.6));
        assert_eq!(step(&mut app, 30_000), 0.0);
        assert!(app.world().resource::<RoadMendQueue>().mends.is_empty());
    }

    #[test]
    fn damage_stays_on_its_road_when_the_graph_is_rebuilt() {
        use crate::systems::transport::TransportEdgeMeta;
        let roads = |rows: &[(u64, &str, &str)]| {
            let mut dir = TransportEdgeDirectory::default();
            for (id, head, tail) in rows {
                let meta = TransportEdgeMeta {
                    profile: RoadTier::Paved.profile_id().into(),
                    head_key: (*head).into(),
                    tail_key: (*tail).into(),
                    ..Default::default()
                };
                dir.by_edge.insert(TransportEdgeId(*id), meta);
            }
            dir
        };
        let mut book = RoadConditionBook::default();
        book.by_edge.insert(0, RoadCondition { profile: RoadTier::Paved.profile_id().into(), mud_mul: 1.0, damage: 0.6 });
        let mut app = App::new();
        app.insert_resource(roads(&[(0, "t0_0", "t8_0"), (1, "t0_5", "t8_5")]))
            .insert_resource(book)
            .insert_resource(crate::systems::sim_control::SimStepClock { steps: 100_000, ..Default::default() })
            .add_systems(Update, publish_road_condition_system);
        app.update();
        // Split in two, and its old id handed to the other road.
        app.insert_resource(roads(&[(0, "t0_5", "t8_5"), (1, "t0_0", "t4_0"), (2, "t4_0", "t8_0")]));
        app.update();
        let book = app.world().resource::<RoadConditionBook>();
        assert_eq!(book.damage(TransportEdgeId(0)), 0.0, "not on the other road");
        assert_eq!(book.damage(TransportEdgeId(1)), 0.6);
        assert_eq!(book.damage(TransportEdgeId(2)), 0.6);
    }

    #[test]
    fn the_river_under_a_deck_leaves_the_road_alone_and_a_flood_over_it_does_not() {
        let mut book = BridgeBook::default();
        book.bridges.push(crate::construction::bridges::BridgeRecord {
            segment_id: 1,
            a: Vec2::new(4.5, 2.5),
            b: Vec2::new(9.5, 2.5),
            bridge_type: crate::infrastructure::bridge_types::BridgeType::SteelGirder,
            deck_m: 10.0,
            sections: Vec::new(),
            overtopped: false,
            peak_load: 0.0,
            rail: false,
            is_overpass: false,
        });
        assert!(deck_keeps_dry(&book, IVec2::new(7, 2)), "mid-river, on the deck");
        assert!(!deck_keeps_dry(&book, IVec2::new(12, 2)), "past the bridge");
        book.bridges[0].overtopped = true;
        assert!(!deck_keeps_dry(&book, IVec2::new(7, 2)), "water over the deck");
    }

    #[test]
    fn a_flooded_dirt_road_erodes_and_an_upgrade_rebuilds_it() {
        use crate::systems::transport::TransportEdgeMeta;
        let mut app = App::new();
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(7),
            TransportEdgeMeta { profile: RoadTier::Dirt.profile_id().into(), head_key: "t0_0".into(), tail_key: "t4_0".into(), ..Default::default() },
        );
        let mut flood = crate::systems::water::FloodRouteBlockBook::default();
        flood.blocked.insert("t0_0".into());
        app.insert_resource(dir)
            .insert_resource(flood)
            .init_resource::<RoadConditionBook>()
            .insert_resource(crate::systems::sim_control::SimStepClock::default())
            .add_systems(Update, publish_road_condition_system);
        let step_to = |app: &mut App, steps: u64| {
            app.world_mut().resource_mut::<crate::systems::sim_control::SimStepClock>().steps = steps;
            app.update();
        };
        let per_min = 60e6 / crate::systems::sim_control::SimStepClock::default().step_micros as f64;
        step_to(&mut app, (per_min * 10.0) as u64);
        let book = app.world().resource::<RoadConditionBook>();
        let d = book.damage(TransportEdgeId(7));
        assert!(d > 0.0, "ten flooded minutes erode: {d}");
        // Long enough under water: washed out, and routes all but close it.
        step_to(&mut app, (per_min * 600.0) as u64);
        let book = app.world().resource::<RoadConditionBook>();
        assert!(book.washed_out(TransportEdgeId(7)), "{}", book.damage(TransportEdgeId(7)));
        assert!(book.time_mul(TransportEdgeId(7)) >= 20.0);
        assert!(book.time_mul(TransportEdgeId(7)) > 1.0);
        // Upgraded to gravel: a new road, no damage; and the water has gone.
        {
            let mut dir = app.world_mut().resource_mut::<TransportEdgeDirectory>();
            dir.by_edge.get_mut(&TransportEdgeId(7)).unwrap().profile = RoadTier::Gravel.profile_id().into();
        }
        app.world_mut().resource_mut::<crate::systems::water::FloodRouteBlockBook>().blocked.clear();
        step_to(&mut app, (per_min * 620.0) as u64);
        assert_eq!(app.world().resource::<RoadConditionBook>().damage(TransportEdgeId(7)), 0.0);
    }
}
