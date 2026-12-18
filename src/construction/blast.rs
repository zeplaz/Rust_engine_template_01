//! Blast / crater execute funnel — sole construction-side damage path.
//!
//! **Dual-cite (V4-PHYS07 / PHYS-07):**
//! - NEW: gea4v2 14.5.3.2 Bullet Traces · 14.5.3.3 Grenades · 14.5.3.4 Explosions
//! - LEGACY: `physics_integration` (gea_v2_e4 §14.5 p423) — game-specific responses without a
//!   rigid-body world; we bookkeep radius + falloff instead of middleware contacts.
//!
//! Combat ballistics **enqueue** [`BlastIntent`] only; only [`execute_blast_intents_system`]
//! mutates sites / [`BlastCraterBook`] (construction invariants). Local hits carve
//! [`SiteColumnIntegrity`] (broken columns / voxels). Whole-site collapse only when mean
//! integrity bottoms out or a large share of the footprint takes ≥ gate damage — then the site
//! is staged `Collapsed` with a [`CollapsePending`] and
//! [`super::drain_collapse_pending_system`] runs [`execute_demolish_at_tile`] (the sole despawn,
//! voxel occupation included) after [`super::BLAST_COLLAPSE_MICROS`] of sim time.
//!
//! Thresholds: [`BlastProfile`] (RON) · instance yield: intent / [`crate::combat::WarheadCatalog`].

use bevy::prelude::*;
use serde::Deserialize;

use crate::economy::activation::BuildingDefinitionRef;
use crate::strategic::{ConstructionSite, FootprintTiles, PlannedSite, SiteFootprint};
use crate::substrate::hydrology::{HydrologyConstructionCouplingStats, HydrologyEventQueue};
use crate::systems::sim_control::SimControlSystemSet;

use super::dam_barrier::DamBody;
use super::demolish::{
    destructible_catastrophic_collapse, destructible_stage_from_integrity, DestructibleDamage,
    DestructibleDamageStage, SiteColumnIntegrity, DESTRUCTIBLE_COLLAPSE_INTEGRITY,
};

/// Share of footprint tiles that must sit in the blast disk *and* take ≥ demolish-gate mean
/// damage before a peak-capable warhead collapses the whole site (else: carve columns only).
pub const BLAST_SITE_COLLAPSE_HIT_FRAC: f32 = 0.45;
/// Column integrity at/below which that footprint tile is treated as broken off (mask destroyed).
const SITE_COLUMN_GONE: f32 = 0.05;
use super::destruction::{CollapsePending, DestroyCause, SiteDestroyed};
use super::hydro_coupling::{emit_dam_breach_hydro_dirty, emit_site_execute_hydro_dirty};
use crate::systems::water::{BarrierBreachRequest, BarrierBreachSpec};

/// Compiled-in demolish gate (matches [`BlastProfile::default`]); tripwires / tests.
pub const BLAST_DEMOLISH_DAMAGE: f32 = 50.0;

pub const BLAST_PROFILE_RON: &str = "assets/configs/construction/blast_profile_v1.ron";

/// Construction-side blast execute thresholds (not warhead yield).
#[derive(Resource, Clone, Debug, Deserialize, PartialEq)]
pub struct BlastProfile {
    /// Effective damage at epicenter (after falloff) required to demolish overlapping sites.
    pub demolish_damage: f32,
    /// Dam pen multiplier: `1 + penetration_m * scale`, clamped to [min, max].
    pub penetration_scale: f32,
    pub penetration_mult_min: f32,
    pub penetration_mult_max: f32,
    /// Peak column loss scale vs demolish gate (`peak / gate * scale`).
    pub dam_peak_loss_scale: f32,
    /// Partial leak when mean integrity drops below this (and/or Compromised).
    pub dam_leak_integrity: f32,
    pub breach_flow_per_damage: f32,
    pub breach_flow_min: f32,
    pub breach_flow_max: f32,
    pub leak_flow_scale: f32,
    pub leak_flow_min: f32,
    pub leak_flow_max: f32,
}

impl Default for BlastProfile {
    fn default() -> Self {
        Self {
            demolish_damage: BLAST_DEMOLISH_DAMAGE,
            penetration_scale: 0.12,
            penetration_mult_min: 1.0,
            penetration_mult_max: 3.0,
            dam_peak_loss_scale: 0.85,
            dam_leak_integrity: 0.72,
            breach_flow_per_damage: 8.0,
            breach_flow_min: 50.0,
            breach_flow_max: 5000.0,
            leak_flow_scale: 400.0,
            leak_flow_min: 10.0,
            leak_flow_max: 800.0,
        }
    }
}

impl BlastProfile {
    #[must_use]
    pub fn penetration_mult(&self, penetration_m: f32) -> f32 {
        (1.0 + penetration_m * self.penetration_scale).clamp(
            self.penetration_mult_min,
            self.penetration_mult_max,
        )
    }
}

#[must_use]
pub fn parse_blast_profile(text: &str) -> Result<BlastProfile, String> {
    ron::from_str(text).map_err(|e| e.to_string())
}

#[must_use]
pub fn load_blast_profile() -> (BlastProfile, Option<String>) {
    match std::fs::read_to_string(BLAST_PROFILE_RON) {
        Ok(text) => match parse_blast_profile(&text) {
            Ok(p) => (p, None),
            Err(e) => (BlastProfile::default(), Some(e)),
        },
        Err(e) => (BlastProfile::default(), Some(e.to_string())),
    }
}

/// One blast to apply this tick (ingress from combat / tools).
#[derive(Clone, Debug)]
pub struct BlastIntent {
    pub center_xz: Vec2,
    /// World metres (instance / warhead).
    pub radius_m: f32,
    /// Peak damage at epicenter; after [`blast_radius_falloff`], ≥ profile demolish gate
    /// demolishes overlapping sites; lower / edge falloff = crater only.
    pub damage: f32,
    /// Penetration depth (metres) — scales dam integrity loss (DF-8).
    pub penetration_m: f32,
    pub source_flight: u64,
}

/// Linear radial falloff in `[0, 1]`: 1 at epicenter, 0 at/beyond radius (gea4v2 14.5.3.4).
#[must_use]
pub fn blast_radius_falloff(distance_m: f32, radius_m: f32) -> f32 {
    let r = radius_m.max(1e-3);
    (1.0 - (distance_m.max(0.0) / r)).clamp(0.0, 1.0)
}

/// Peak damage attenuated by distance from blast center.
#[must_use]
pub fn blast_damage_at_distance(base_damage: f32, distance_m: f32, radius_m: f32) -> f32 {
    base_damage * blast_radius_falloff(distance_m, radius_m)
}

/// DF-8: sphere carve over dam columns (metres). Returns mean integrity after carve.
/// Deterministic 0..1 hash for VD-D2 ragged notch (tile + blast centre).
#[must_use]
fn ragged_unit(tile: IVec2, blast_center_xz_m: Vec2) -> f32 {
    let mut h = (tile.x as u32).wrapping_mul(0x9E37_79B1)
        ^ (tile.y as u32).wrapping_mul(0x85EB_CA77)
        ^ ((blast_center_xz_m.x * 100.0) as i32 as u32).wrapping_mul(0xC2B2_AE3D)
        ^ ((blast_center_xz_m.y * 100.0) as i32 as u32);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    (h as f32) * (1.0 / u32::MAX as f32)
}

/// Max crest step a column may stand above its neighbours before the lip crumbles (VD-D2).
pub const DAM_OVERHANG_STEP: f32 = 0.22;

/// SEI-8: share of its pre-strike integrity a fully Reinforced column keeps through one strike.
///
/// A site collapses when integrity is at/below [`DESTRUCTIBLE_COLLAPSE_INTEGRITY`] (0.25, the
/// `destructible_stage_from_integrity` ladder) and a column breaks off at [`SITE_COLUMN_GONE`]
/// (0.05). 0.5 keeps an intact, fully Reinforced column at 0.5 after a centre hit from any
/// warhead — twice the collapse bar — while a second strike may take it to 0.25 (collapsed) and
/// further strikes break it off, so repeated fire still wears it down.
pub const REINFORCED_FLOOR_MAX: f32 = 0.5;

/// Per-strike column floor for a catalog row's Reinforced share (0..1, sanitized at load).
#[must_use]
pub fn reinforced_column_floor(reinforced_share: f32) -> f32 {
    let share = if reinforced_share.is_finite() { reinforced_share.clamp(0.0, 1.0) } else { 0.0 };
    REINFORCED_FLOOR_MAX * share
}

/// Carve a **ragged V/U notch** into dam/building columns (VD-D2).
///
/// - Disk falloff digs deepest at the blast centre (U/V bowl).
/// - Per-tile noise breaks clean vertical faces into a ragged lip.
/// - A thin spall ring outside the disk chips the notch rim.
/// - Overhang settle: a column cannot stand much taller than both neighbours.
/// - Reinforced floor (SEI-8): every column keeps at least `old × floor` of its pre-strike value
///   (`floor` from [`reinforced_column_floor`]; `0.0` = ordinary construction).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn carve_dam_columns(
    columns: &mut [f32],
    tiles: &[IVec2],
    blast_center_xz_m: Vec2,
    radius_m: f32,
    penetration_m: f32,
    peak_loss: f32,
    profile: &BlastProfile,
    floor: f32,
) -> f32 {
    let n = columns.len().min(tiles.len());
    if n == 0 {
        return 1.0;
    }
    let floor = if floor.is_finite() { floor.clamp(0.0, 1.0) } else { 0.0 };
    let before: Vec<f32> = if floor > 0.0 { columns[..n].to_vec() } else { Vec::new() };
    let pen = profile.penetration_mult(penetration_m);
    let r = radius_m.max(0.5);
    let spall_r = r * 1.35;
    for i in 0..n {
        let t = tiles[i];
        let c = tile_center_xz(t);
        let dist = c.distance(blast_center_xz_m);
        let fall = blast_radius_falloff(dist, r);
        let ragged = 0.72 + 0.56 * ragged_unit(t, blast_center_xz_m); // ~0.72..1.28
        if fall > 0.0 {
            // Soft V: emphasise centre loss so the notch reads as a bowl, not a slot.
            let bowl = fall.powf(0.85);
            let loss = (peak_loss * bowl * pen * ragged).clamp(0.0, 1.0);
            columns[i] = (columns[i] - loss).clamp(0.0, 1.0);
        } else if dist <= spall_r {
            // Spall lip outside the primary disk — chips the rim without a second crater.
            let edge = (1.0 - ((dist - r) / (spall_r - r).max(0.25)).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let loss = (peak_loss * 0.22 * edge * pen * ragged).clamp(0.0, 0.45);
            columns[i] = (columns[i] - loss).clamp(0.0, 1.0);
        }
    }
    // Overhang settle along the footprint order — only on columns already touched by the
    // blast/spall, so a local notch does not march abutment-to-abutment.
    for _ in 0..2 {
        for i in 0..n {
            if columns[i] >= 0.999 {
                continue;
            }
            let left = if i > 0 { columns[i - 1] } else { columns[i] };
            let right = if i + 1 < n { columns[i + 1] } else { columns[i] };
            let support = left.min(right);
            let cap = (support + DAM_OVERHANG_STEP).clamp(0.0, 1.0);
            if columns[i] > cap {
                columns[i] = cap;
            }
        }
    }
    for (col, old) in columns.iter_mut().zip(before.iter()) {
        *col = col.max(old * floor);
    }
    columns.iter().copied().sum::<f32>() / n as f32
}

/// True when a world-XZ sample lies inside the blast disk (radius query).
#[must_use]
pub fn blast_disk_contains(center_xz: Vec2, radius_m: f32, sample_xz: Vec2) -> bool {
    let r = radius_m.max(0.0);
    sample_xz.distance_squared(center_xz) <= r * r
}

#[derive(Resource, Default, Debug)]
pub struct BlastIntentQueue {
    pub pending: Vec<BlastIntent>,
}

impl BlastIntentQueue {
    pub fn enqueue(&mut self, intent: BlastIntent) {
        self.pending.push(intent);
    }
}

/// Crater / scorched tiles for presentation (sim truth for “blast happened here”).
#[derive(Resource, Default, Debug, Clone)]
pub struct BlastCraterBook {
    pub tiles: std::collections::BTreeSet<(i32, i32)>,
    pub blasts_applied: u64,
    pub sites_demolished: u64,
    /// Recent blasts `(seq, centre m, radius m, peak damage)` for consumers that react to every
    /// detonation, hit or miss (fire ignition, effects). Bounded; read with a seq cursor.
    pub recent: Vec<(u64, Vec2, f32, f32)>,
}

impl BlastCraterBook {
    /// VD-2: restore the persisted crater record (save hydrate; construction owns the book).
    ///
    /// `tiles` replace the live set. `blasts_applied` never moves backwards: every `recent`
    /// consumer follows a seq cursor, so a lower value after a same-session load would silence
    /// the next detonations. `recent` is deliberately **not** restored — replaying old
    /// detonations would re-ignite fires, kill vehicles and re-damage bridges.
    pub fn restore_saved(
        &mut self,
        tiles: impl IntoIterator<Item = (i32, i32)>,
        blasts_applied: u64,
        sites_demolished: u64,
    ) {
        self.tiles = tiles.into_iter().collect();
        self.blasts_applied = self.blasts_applied.max(blasts_applied);
        self.sites_demolished = sites_demolished;
    }
}

const METRES_PER_TILE: f32 = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

fn tile_of_xz(xz: Vec2) -> IVec2 {
    IVec2::new(
        (xz.x / METRES_PER_TILE).floor() as i32,
        (xz.y / METRES_PER_TILE).floor() as i32,
    )
}

fn tile_center_xz(tile: IVec2) -> Vec2 {
    Vec2::new(
        (tile.x as f32 + 0.5) * METRES_PER_TILE,
        (tile.y as f32 + 0.5) * METRES_PER_TILE,
    )
}

/// Sole writer of [`BlastCraterBook`] + blast demolish side-effects.
pub fn execute_blast_intents_system(
    mut commands: Commands,
    mut queue: ResMut<BlastIntentQueue>,
    mut craters: ResMut<BlastCraterBook>,
    profile: Res<BlastProfile>,
    mut hydro_q: Option<ResMut<HydrologyEventQueue>>,
    mut hydro_stats: Option<ResMut<HydrologyConstructionCouplingStats>>,
    mut destruction_mask: Option<ResMut<crate::render::pixel_world::DestructionMaskBook>>,
    sites: Query<(
        Entity,
        &ConstructionSite,
        &PlannedSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
    )>,
    mut damage: Query<&mut DestructibleDamage>,
    mut columns: Query<&mut SiteColumnIntegrity>,
    mut dams: Query<&mut DamBody>,
    mut breach: Option<ResMut<BarrierBreachRequest>>,
    collapsing: Query<(), With<CollapsePending>>,
    buildings: Option<Res<super::BuildingDefinitionRegistry>>,
) {
    if queue.pending.is_empty() {
        return;
    }
    let gate = profile.demolish_damage.max(1e-3);
    // Sites already collapsing; grows as this frame's intents stage more (commands apply later).
    let mut pending_now: std::collections::HashSet<Entity> = sites
        .iter()
        .filter_map(|(e, ..)| collapsing.contains(e).then_some(e))
        .collect();
    let intents = std::mem::take(&mut queue.pending);
    for intent in intents {
        let center = intent.center_xz;
        let r = intent.radius_m.max(0.5);
        let r2 = r * r;
        let center_tile = tile_of_xz(center);

        let tile_r = (r / METRES_PER_TILE).ceil() as i32;
        for dz in -tile_r..=tile_r {
            for dx in -tile_r..=tile_r {
                let t = IVec2::new(center_tile.x + dx, center_tile.y + dz);
                let c = tile_center_xz(t);
                if c.distance_squared(center) <= r2 {
                    craters.tiles.insert((t.x, t.y));
                    // A crater is damaged ground, not a destroyed column: MASK_DESTROYED dropped
                    // the voxel ground to the skirt floor (a pit to the world bottom) for every
                    // open-ground hit. Sites destroyed by the blast still mark their footprint
                    // destroyed through the demolish funnel.
                    if let Some(mask) = destruction_mask.as_mut() {
                        if mask.cell(t.x, t.y) < crate::render::pixel_world::MASK_DAMAGED {
                            mask.mark_tile(t.x, t.y, crate::render::pixel_world::MASK_DAMAGED);
                        }
                    }
                }
            }
        }
        craters.blasts_applied = craters.blasts_applied.saturating_add(1);
        let seq = craters.blasts_applied;
        craters.recent.push((seq, center, r, intent.damage));
        if craters.recent.len() > 32 {
            craters.recent.remove(0);
        }

        // PHYS-08: carve per-tile columns (buildings + dams). Collapse the *whole* site only
        // when mean integrity is gone or a large share of the footprint takes ≥ gate damage —
        // a corner missile must break modules off, not wipe the factory.
        let mut hits: Vec<(Entity, f32, usize)> = Vec::new();
        for (entity, _site, _planned, footprint, _) in sites.iter() {
            let mut sum = 0.0f32;
            let mut hit = 0usize;
            for t in &footprint.tiles {
                let c = tile_center_xz(*t);
                if !blast_disk_contains(center, r, c) {
                    continue;
                }
                let d = blast_damage_at_distance(intent.damage, c.distance(center), r);
                sum += d;
                hit += 1;
            }
            if hit == 0 {
                continue;
            }
            hits.push((entity, sum / hit as f32, hit));
        }
        for (entity, mean_dmg, hit) in &hits {
            let Ok((_, _, planned, footprint, def_ref)) = sites.get(*entity) else {
                continue;
            };
            // SEI-8: Reinforced catalog rows keep a per-strike column floor (read-only lookup).
            let floor = buildings.as_deref().map_or(0.0, |reg| {
                def_ref
                    .map(|r| r.catalog_id.as_str())
                    .or(planned.catalog_id.as_deref())
                    .and_then(|id| reg.get(id))
                    .map_or(0.0, |d| reinforced_column_floor(d.reinforced_share))
            });
            // PK-7: equipment damage is enqueued by studio_equipment_blast::enqueue_studio_equipment_blast_damage_system.
            let n = footprint.tiles.len().max(1);
            let hit_frac = *hit as f32 / n as f32;
            let peak_loss = ((*mean_dmg / gate) * profile.dam_peak_loss_scale).clamp(0.0, 1.0);

            // Building columns (non-dam sites get SiteColumnIntegrity; dams keep DamBody).
            let is_dam = dams.get(*entity).is_ok();
            let mean_integrity = if is_dam {
                if let Ok(mut body) = dams.get_mut(*entity) {
                    body.ensure_columns(footprint.tiles.len());
                    let mean = carve_dam_columns(
                        &mut body.column_integrity,
                        &footprint.tiles,
                        center,
                        r,
                        intent.penetration_m,
                        peak_loss,
                        &profile,
                        floor,
                    );
                    body.integrity_01 = mean;
                    body.damage_stage = destructible_stage_from_integrity(
                        body.integrity_01,
                        DESTRUCTIBLE_COLLAPSE_INTEGRITY,
                    );
                    if body.damage_stage.is_terminal()
                        || body.integrity_01 <= DESTRUCTIBLE_COLLAPSE_INTEGRITY
                    {
                        body.damage_stage = DestructibleDamageStage::Collapsed;
                        if let Some(req) = breach.as_mut() {
                            req.push(BarrierBreachSpec {
                                dam: Some(*entity),
                                clear_crest: true,
                                breach_flow_m3s: (intent.damage * profile.breach_flow_per_damage)
                                    .clamp(profile.breach_flow_min, profile.breach_flow_max),
                            });
                        }
                        if let (Some(q), Some(stats)) = (hydro_q.as_mut(), hydro_stats.as_mut()) {
                            if let Some(mid) = footprint.tiles.get(footprint.tiles.len() / 2) {
                                emit_dam_breach_hydro_dirty(
                                    q,
                                    stats,
                                    entity.to_bits(),
                                    *mid,
                                    UVec2::new(32, 32),
                                );
                            }
                        }
                    }
                    mean
                } else {
                    1.0
                }
            } else if let Ok(mut cols) = columns.get_mut(*entity) {
                cols.ensure_len(footprint.tiles.len());
                let mean = carve_dam_columns(
                    &mut cols.columns,
                    &footprint.tiles,
                    center,
                    r,
                    intent.penetration_m,
                    peak_loss,
                    &profile,
                    floor,
                );
                if let Some(mask) = destruction_mask.as_mut() {
                    for (t, integ) in footprint.tiles.iter().zip(cols.columns.iter()) {
                        if *integ <= SITE_COLUMN_GONE {
                            mask.mark_tile(t.x, t.y, crate::render::pixel_world::MASK_DESTROYED);
                        } else if *integ < 0.999
                            && mask.cell(t.x, t.y) < crate::render::pixel_world::MASK_DAMAGED
                        {
                            mask.mark_tile(t.x, t.y, crate::render::pixel_world::MASK_DAMAGED);
                        }
                    }
                }
                mean
            } else {
                let mut fresh = SiteColumnIntegrity::full(footprint.tiles.len());
                let mean = carve_dam_columns(
                    &mut fresh.columns,
                    &footprint.tiles,
                    center,
                    r,
                    intent.penetration_m,
                    peak_loss,
                    &profile,
                    floor,
                );
                if let Some(mask) = destruction_mask.as_mut() {
                    for (t, integ) in footprint.tiles.iter().zip(fresh.columns.iter()) {
                        if *integ <= SITE_COLUMN_GONE {
                            mask.mark_tile(t.x, t.y, crate::render::pixel_world::MASK_DESTROYED);
                        } else if *integ < 0.999
                            && mask.cell(t.x, t.y) < crate::render::pixel_world::MASK_DAMAGED
                        {
                            mask.mark_tile(t.x, t.y, crate::render::pixel_world::MASK_DAMAGED);
                        }
                    }
                }
                commands.entity(*entity).insert(fresh);
                mean
            };

            let ladder = destructible_stage_from_integrity(
                mean_integrity,
                DESTRUCTIBLE_COLLAPSE_INTEGRITY,
            );
            // Whole-site wipe only when the structure is mostly gone, or a large share of tiles
            // took gate-level damage (tiny sheds still fall to a direct hit). SEI-8: a row whose
            // Reinforced floor reaches the collapse integrity (share >= 0.5) skips that shortcut and
            // falls only once its columns are actually worn down.
            let collapse = ladder.is_terminal()
                || mean_integrity <= DESTRUCTIBLE_COLLAPSE_INTEGRITY
                || (floor < DESTRUCTIBLE_COLLAPSE_INTEGRITY
                    && hit_frac >= BLAST_SITE_COLLAPSE_HIT_FRAC
                    && destructible_catastrophic_collapse(*mean_dmg, gate));

            if let Ok(mut dmg) = damage.get_mut(*entity) {
                dmg.stage = dmg.stage.escalate(ladder);
                if collapse {
                    dmg.stage = DestructibleDamageStage::Collapsed;
                }
            } else {
                commands.entity(*entity).insert(DestructibleDamage {
                    stage: if collapse {
                        DestructibleDamageStage::Collapsed
                    } else {
                        ladder
                    },
                    held_micros: 0,
                });
            }
            if collapse && pending_now.insert(*entity) {
                commands
                    .entity(*entity)
                    .insert_if_new(CollapsePending::blast(intent.source_flight));
                craters.sites_demolished = craters.sites_demolished.saturating_add(1);
            }
        }
    }
}

/// Hydrology learns of a blast-demolished site when the funnel announces it (after the visible
/// collapse): the dirty emit the executor used to do inline.
pub fn hydro_dirty_from_blast_collapse_system(
    mut destroyed: MessageReader<SiteDestroyed>,
    mut hydro_q: Option<ResMut<HydrologyEventQueue>>,
    mut hydro_stats: Option<ResMut<HydrologyConstructionCouplingStats>>,
) {
    for ev in destroyed.read() {
        let DestroyCause::Blast { source_flight } = ev.cause else {
            continue;
        };
        if let (Some(q), Some(stats)) = (hydro_q.as_mut(), hydro_stats.as_mut()) {
            emit_site_execute_hydro_dirty(
                q,
                stats,
                source_flight,
                ev.origin,
                FootprintTiles { width: 1, depth: 1 },
                // Terrain chunks are 32×32 (DF-7 units fix vs stale 16).
                UVec2::new(32, 32),
            );
        }
    }
}

/// Every detonation, hit or miss, sets the ground in its disk alight through the fire spine
/// (`SimEffectKind::IgniteCells`, same path as scripted ignition) — the operator expects an
/// explosion + burning ground even when a strike misses. Narrow: reads the crater book, writes
/// the effect queue only.
pub fn ignite_ground_from_blasts_system(
    craters: Res<BlastCraterBook>,
    raster: Option<Res<crate::strategic::StrategicRasterConfig>>,
    mut effects: Option<ResMut<crate::sim::effects::SimEffectQueue>>,
    mut cursor: Local<u64>,
) {
    let Some(effects) = effects.as_mut() else {
        return;
    };
    let cells_per_chunk = raster
        .as_ref()
        .map(|r| r.cells_per_chunk)
        .unwrap_or_else(|| crate::strategic::StrategicRasterConfig::default().cells_per_chunk);
    let from = *cursor;
    for &(seq, center, r, damage) in craters.recent.iter().filter(|(seq, ..)| *seq > from) {
        *cursor = (*cursor).max(seq);
        let spark = (0.35 + damage / 200.0).clamp(0.35, 0.95);
        let center_tile = tile_of_xz(center);
        let tile_r = (r / METRES_PER_TILE).ceil() as i32;
        let mut cells = Vec::new();
        for dz in -tile_r..=tile_r {
            for dx in -tile_r..=tile_r {
                let t = IVec2::new(center_tile.x + dx, center_tile.y + dz);
                if t.x < 0 || t.y < 0 || tile_center_xz(t).distance(center) > r {
                    continue;
                }
                cells.push(crate::scenario::ignite::ignite_cell_from_world_tile(
                    crate::scenario::scenario_steps::ScenarioWorldTile { tile_x: t.x as u32, tile_z: t.y as u32 },
                    cells_per_chunk,
                    spark,
                ));
            }
        }
        crate::scenario::ignite::enqueue_scenario_ignite_sim_effect(
            effects,
            crate::sim::effects::SimEffectSource::Construction,
            format!("blast-{seq}"),
            None,
            cells,
        );
    }
}

/// DW-1: every detonation, hit or miss, digs a crater bowl and throws its spoil into an ejecta rim.
/// Narrow: reads the crater book (seq cursor), writes the terrain request queue only -- the terrain
/// owner (`drain_ground_deform_system`) applies it, so blast never touches ground height itself.
pub fn blast_ground_deform_system(
    craters: Res<BlastCraterBook>,
    mut queue: ResMut<crate::terrain::ground_deform::GroundDeformQueue>,
    mut cursor: Local<u64>,
) {
    let from = *cursor;
    for &(seq, centre_m, radius_m, damage) in craters.recent.iter().filter(|(seq, ..)| *seq > from) {
        *cursor = (*cursor).max(seq);
        let depth_m = crate::terrain::ground_deform::crater_depth_m(damage, radius_m);
        if depth_m <= 0.0 {
            continue;
        }
        queue.push(crate::terrain::ground_deform::GroundDeformOp::Crater {
            centre_m,
            radius_m,
            depth_m,
        });
    }
}

pub struct ConstructionBlastPlugin;

impl Plugin for ConstructionBlastPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<BlastProfile>() {
            let (profile, err) = load_blast_profile();
            if let Some(e) = err {
                warn!("blast profile: using compiled-in default ({e})");
            }
            app.insert_resource(profile);
        }
        app.init_resource::<BlastIntentQueue>()
            .init_resource::<BlastCraterBook>()
            .init_resource::<crate::terrain::ground_deform::GroundDeformQueue>()
            .init_resource::<super::blast_present::BlastCraterDump>()
            .add_systems(
                Update,
                (
                    execute_blast_intents_system
                        .after(SimControlSystemSet::AdvanceSimTick)
                        .after(crate::combat::ballistics::step_ballistic_flights),
                    super::blast_present::publish_blast_crater_dump
                        .after(execute_blast_intents_system),
                    // Same-frame: enqueue IgniteCells before SimEffect drain (else heat waits a tick
                    // and can miss Fire apply / dump sampling windows).
                    ignite_ground_from_blasts_system
                        .after(execute_blast_intents_system)
                        .before(crate::sim::effects::SimEffectSystemSet::Drain),
                    hydro_dirty_from_blast_collapse_system,
                    blast_ground_deform_system
                        .after(execute_blast_intents_system)
                        .before(crate::terrain::ground_deform::GroundDeformSet::Drain),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::{
        BuildSiteTile, FootprintTiles, LayerType, SiteArchetype, SiteConstructionPhase, SiteId,
    };

    fn blast_test_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<BlastIntentQueue>()
            .init_resource::<BlastCraterBook>()
            .insert_resource(BlastProfile::default())
            .add_systems(Update, execute_blast_intents_system);
        app
    }

    fn spawn_site(app: &mut App, tile: IVec2, site_id: u64) {
        spawn_site_tiles(app, vec![tile], site_id);
    }

    fn spawn_site_tiles(app: &mut App, tiles: Vec<IVec2>, site_id: u64) {
        let origin = tiles.first().copied().unwrap_or(IVec2::ZERO);
        let w = tiles
            .iter()
            .map(|t| t.x)
            .max()
            .unwrap_or(origin.x)
            .saturating_sub(origin.x)
            + 1;
        let d = tiles
            .iter()
            .map(|t| t.y)
            .max()
            .unwrap_or(origin.y)
            .saturating_sub(origin.y)
            + 1;
        app.world_mut().spawn((
            ConstructionSite {
                site_id,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            PlannedSite {
                site_id: SiteId(site_id),
                origin: BuildSiteTile {
                    x: origin.x.max(0) as u32,
                    z: origin.y.max(0) as u32,
                },
                footprint: FootprintTiles {
                    width: w as u32,
                    depth: d as u32,
                },
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
            SiteFootprint {
                tiles,
                layer: LayerType::Surface,
            },
        ));
    }

    fn count_sites(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut q = world.query::<&ConstructionSite>();
        q.iter(world).count()
    }

    #[test]
    fn crater_disk_marks_center_tile() {
        let mut book = BlastCraterBook::default();
        let center = Vec2::new(8.0, 8.0);
        let t = tile_of_xz(center);
        book.tiles.insert((t.x, t.y));
        assert!(book.tiles.contains(&(t.x, t.y)));
    }

    #[test]
    fn phys07_falloff_and_disk_query() {
        assert!((blast_radius_falloff(0.0, 10.0) - 1.0).abs() < 1e-5);
        assert!((blast_radius_falloff(5.0, 10.0) - 0.5).abs() < 1e-5);
        assert!((blast_radius_falloff(10.0, 10.0)).abs() < 1e-5);
        assert!((blast_radius_falloff(20.0, 10.0)).abs() < 1e-5);
        assert!((blast_damage_at_distance(100.0, 5.0, 10.0) - 50.0).abs() < 1e-5);
        let c = Vec2::new(0.0, 0.0);
        assert!(blast_disk_contains(c, 4.0, Vec2::new(3.0, 0.0)));
        assert!(!blast_disk_contains(c, 4.0, Vec2::new(5.0, 0.0)));
    }

    #[test]
    fn blast_profile_ron_matches_compiled_default() {
        assert_eq!(
            BlastProfile::default().demolish_damage,
            BLAST_DEMOLISH_DAMAGE
        );
        let text = std::fs::read_to_string(BLAST_PROFILE_RON).expect("blast profile on disk");
        let loaded = parse_blast_profile(&text).expect("parse");
        assert_eq!(loaded, BlastProfile::default());
    }

    #[test]
    fn phys07_enqueue_then_execute_writes_craters_only_for_low_damage() {
        let mut app = blast_test_app();
        let center = Vec2::new(8.0, 8.0);
        let tile = tile_of_xz(center);
        spawn_site(&mut app, tile, 1);
        app.world_mut()
            .resource_mut::<BlastIntentQueue>()
            .enqueue(BlastIntent {
                center_xz: center,
                radius_m: 16.0,
                damage: 15.0, // grenade / ember — crater, no demolish
                penetration_m: 0.0,
                source_flight: 9,
            });
        app.update();
        let book = app.world().resource::<BlastCraterBook>();
        assert_eq!(book.blasts_applied, 1);
        assert!(book.tiles.contains(&(tile.x, tile.y)));
        assert_eq!(book.sites_demolished, 0);
        assert_eq!(
            count_sites(&mut app),
            1,
            "low-damage blast must not despawn sites"
        );
        assert!(
            app.world()
                .resource::<BlastIntentQueue>()
                .pending
                .is_empty()
        );
    }

    #[test]
    fn phys07_high_damage_stages_collapse_for_the_construction_funnel() {
        let mut app = blast_test_app();
        let center = Vec2::new(8.0, 8.0);
        let tile = tile_of_xz(center);
        spawn_site(&mut app, tile, 2);
        app.world_mut()
            .resource_mut::<BlastIntentQueue>()
            .enqueue(BlastIntent {
                center_xz: center,
                radius_m: 16.0,
                damage: 120.0, // missile peak
                penetration_m: 4.0,
                source_flight: 11,
            });
        app.update();
        let book = app.world().resource::<BlastCraterBook>();
        assert_eq!(book.blasts_applied, 1);
        assert!(book.sites_demolished >= 1);
        // The executor only stages the collapse; `drain_collapse_pending_system` demolishes it
        // through the funnel after the visible window (see `destruction::tests`).
        assert_eq!(count_sites(&mut app), 1, "site stands through its collapse window");
        let world = app.world_mut();
        let mut q = world.query::<&CollapsePending>();
        assert_eq!(q.iter(world).count(), 1);
    }

    #[test]
    fn phys07_edge_falloff_blocks_demolish_when_peak_would_pass() {
        // Peak 80 (≥ gate) but site near radius edge → effective < BLAST_DEMOLISH_DAMAGE.
        let mut app = blast_test_app();
        let center = Vec2::new(0.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE);
        let radius = 32.0;
        let edge = Vec2::new(center.x + radius * 0.9, center.y);
        let tile = tile_of_xz(edge);
        spawn_site(&mut app, tile, 3);
        let eff = blast_damage_at_distance(80.0, edge.distance(center), radius);
        assert!(
            eff < BLAST_DEMOLISH_DAMAGE,
            "fixture must sit in falloff shade (eff={eff})"
        );
        app.world_mut()
            .resource_mut::<BlastIntentQueue>()
            .enqueue(BlastIntent {
                center_xz: center,
                radius_m: radius,
                damage: 80.0,
                penetration_m: 0.0,
                source_flight: 12,
            });
        app.update();
        assert_eq!(
            app.world().resource::<BlastCraterBook>().sites_demolished,
            0
        );
        assert_eq!(count_sites(&mut app), 1);
    }

    #[test]
    fn phys07_corner_hit_carves_columns_without_wiping_large_site() {
        // 3×3 factory: small warhead on one corner must break local columns, not CollapsePending.
        let mut app = blast_test_app();
        let tiles: Vec<IVec2> = (0..3)
            .flat_map(|y| (0..3).map(move |x| IVec2::new(x, y)))
            .collect();
        spawn_site_tiles(&mut app, tiles, 4);
        let corner = tile_center_xz(IVec2::new(0, 0));
        app.world_mut()
            .resource_mut::<BlastIntentQueue>()
            .enqueue(BlastIntent {
                center_xz: corner,
                radius_m: 12.0,
                damage: 55.0, // small warhead — historically wiped whole sites via peak≥gate
                penetration_m: 2.0,
                source_flight: 13,
            });
        app.update();
        assert_eq!(
            app.world().resource::<BlastCraterBook>().sites_demolished,
            0,
            "corner strike must not stage whole-site demolish"
        );
        assert_eq!(count_sites(&mut app), 1);
        // Commands apply at end of update — flush once more so insert lands.
        app.update();
        let world = app.world_mut();
        let mut q = world.query::<&SiteColumnIntegrity>();
        let cols = q.iter(world).next().expect("carved columns");
        assert_eq!(cols.columns.len(), 9);
        assert!(
            cols.columns.iter().any(|c| *c < 0.999),
            "at least one column must be carved"
        );
        assert!(
            cols.mean() > DESTRUCTIBLE_COLLAPSE_INTEGRITY,
            "mean integrity must remain above collapse floor (mean={})",
            cols.mean()
        );
        let mut dmg_q = world.query::<&DestructibleDamage>();
        let dmg = dmg_q.iter(world).next().expect("damage ladder stamped");
        assert!(!dmg.stage.is_terminal());
    }

    #[test]
    fn blast_units_metres_radius_not_tiles() {
        // 2.5 m radius must not be treated as 2.5 tiles (40 m).
        let r_m = 2.5_f32;
        assert!(r_m < METRES_PER_TILE);
        let tiles = [IVec2::new(0, 0), IVec2::new(1, 0), IVec2::new(2, 0)];
        let mut cols = vec![1.0; 3];
        let profile = BlastProfile::default();
        let mean = carve_dam_columns(
            &mut cols,
            &tiles,
            Vec2::new(0.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE),
            r_m,
            4.0,
            1.0,
            &profile,
            0.0,
        );
        assert!(cols[0] < 1.0, "near column should carve");
        assert!((cols[2] - 1.0).abs() < 1e-4, "2 tiles away outside 2.5 m");
        assert!(mean < 1.0);
    }

    #[test]
    fn blast_carves_voxels_by_yield_penetration() {
        let tiles = [IVec2::ZERO, IVec2::new(1, 0)];
        let mut small = vec![1.0; 2];
        let mut large = vec![1.0; 2];
        let c = Vec2::new(0.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE);
        let profile = BlastProfile::default();
        let _ = carve_dam_columns(&mut small, &tiles, c, 24.0, 2.0, 0.5, &profile, 0.0);
        let _ = carve_dam_columns(&mut large, &tiles, c, 64.0, 8.0, 0.5, &profile, 0.0);
        assert!(large[0] < small[0], "larger yield+pen must carve deeper");
    }

    #[test]
    fn vd_d2_mid_hit_forms_ragged_v_notch() {
        // 9-column dam span; blast at centre → deepest at mid, rising toward abutments.
        let tiles: Vec<IVec2> = (0..9).map(|x| IVec2::new(x, 0)).collect();
        let mut cols = vec![1.0; tiles.len()];
        let profile = BlastProfile::default();
        let mid = Vec2::new(4.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE);
        let _ = carve_dam_columns(&mut cols, &tiles, mid, 28.0, 6.0, 0.85, &profile, 0.0);
        assert!(cols[4] < cols[2], "centre deeper than near-mid: {cols:?}");
        assert!(cols[2] < cols[0] + 0.05, "walls rise toward abutment: {cols:?}");
        assert!(cols[0] > cols[4], "abutment higher than notch floor: {cols:?}");
        // Ragged: neighbouring columns are not a perfectly flat shelf.
        let lip_delta = (cols[3] - cols[5]).abs();
        assert!(lip_delta > 1e-4 || (cols[3] - cols[4]).abs() > 1e-4, "lip should not be a perfect slot");
    }

    #[test]
    fn crest_small_yield_no_collapse() {
        let tiles = [
            IVec2::new(0, 0),
            IVec2::new(1, 0),
            IVec2::new(2, 0),
            IVec2::new(3, 0),
            IVec2::new(4, 0),
        ];
        let mut cols = vec![1.0; tiles.len()];
        let profile = BlastProfile::default();
        // Small crest hit: 4 m radius, low pen — far columns stay near intact.
        let mean = carve_dam_columns(
            &mut cols,
            &tiles,
            Vec2::new(0.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE),
            4.0,
            1.0,
            0.35,
            &profile,
            0.0,
        );
        assert!(mean > DESTRUCTIBLE_COLLAPSE_INTEGRITY + 0.15);
        assert!(cols.iter().all(|&c| c > DESTRUCTIBLE_COLLAPSE_INTEGRITY));
        let stage = destructible_stage_from_integrity(mean, DESTRUCTIBLE_COLLAPSE_INTEGRITY);
        assert!(!stage.is_terminal());
    }

    /// One standard centre strike: full peak loss, deep penetration (loss clamps to 1).
    fn centre_strike(cols: &mut [f32], floor: f32) {
        let tiles = [IVec2::ZERO];
        let c = Vec2::new(0.5 * METRES_PER_TILE, 0.5 * METRES_PER_TILE);
        let _ = carve_dam_columns(cols, &tiles, c, 12.0, 10.0, 1.0, &BlastProfile::default(), floor);
    }

    #[test]
    fn sei8_same_warhead_leaves_reinforced_column_standing_and_breaks_ordinary() {
        let mut ordinary = vec![1.0];
        let mut reinforced = vec![1.0];
        centre_strike(&mut ordinary, 0.0);
        centre_strike(&mut reinforced, reinforced_column_floor(1.0));
        assert!(ordinary[0] <= SITE_COLUMN_GONE, "ordinary column breaks: {ordinary:?}");
        assert!(
            reinforced[0] > DESTRUCTIBLE_COLLAPSE_INTEGRITY,
            "reinforced column stands above collapse: {reinforced:?}"
        );
        assert!(reinforced[0] >= REINFORCED_FLOOR_MAX - 1e-6);
    }

    #[test]
    fn sei8_repeated_strikes_still_break_reinforced_column() {
        let floor = reinforced_column_floor(1.0);
        let mut cols = vec![1.0];
        for _ in 0..3 {
            centre_strike(&mut cols, floor);
        }
        assert!(cols[0] < DESTRUCTIBLE_COLLAPSE_INTEGRITY, "three strikes collapse it: {cols:?}");
        for _ in 0..2 {
            centre_strike(&mut cols, floor);
        }
        assert!(cols[0] <= SITE_COLUMN_GONE, "five strikes break it off: {cols:?}");
    }

    #[test]
    fn sei8_floor_scales_with_share_and_ignores_bad_input() {
        assert_eq!(reinforced_column_floor(0.0), 0.0);
        assert!((reinforced_column_floor(0.5) - 0.5 * REINFORCED_FLOOR_MAX).abs() < 1e-6);
        assert_eq!(reinforced_column_floor(f32::NAN), 0.0);
        assert_eq!(reinforced_column_floor(3.0), REINFORCED_FLOOR_MAX);
    }

    /// Combat / presentation must not mutate crater book or sites — enqueue / dump only.
    #[test]
    fn phys07_ballistics_and_present_hold_no_sim_write_surface() {
        let ballistics = include_str!("../combat/ballistics.rs");
        let ball_prod = ballistics
            .split_once("#[cfg(test)]")
            .map_or(ballistics, |(p, _)| p);
        assert!(
            ball_prod.contains("BlastIntent") && ball_prod.contains("enqueue"),
            "ballistics must enqueue BlastIntent"
        );
        // Read-only occupation / materials for mid-flight solid hits (CQ-55) is allowed;
        // mutation of construction books / demolish / despawn is not.
        for forbidden in [
            "BlastCraterBook",
            "execute_demolish",
            "ResMut<TileOccupationBook>",
            "ResMut<VoxelOccupationBook>",
            "ConstructionSite",
            ".despawn(",
        ] {
            assert!(
                !ball_prod.contains(forbidden),
                "ballistics must stay intent-only (found `{forbidden}`)"
            );
        }

        let present = include_str!("blast_present.rs");
        let present_prod = present
            .split_once("#[cfg(test)]")
            .map_or(present, |(p, _)| p);
        assert!(
            present_prod.contains("Res<BlastCraterBook>")
                || present_prod.contains("book: Res<BlastCraterBook>"),
            "present must read BlastCraterBook"
        );
        assert!(
            !present_prod.contains("ResMut<BlastCraterBook>"),
            "present must not write BlastCraterBook"
        );
        assert!(
            !present_prod.contains("BlastIntentQueue"),
            "present must not enqueue blasts"
        );
    }

    #[test]
    fn phys07_execute_is_sole_crater_book_writer() {
        let blast = include_str!("blast.rs");
        let prod = blast.split_once("#[cfg(test)]").map_or(blast, |(p, _)| p);
        assert!(
            prod.contains("mut craters: ResMut<BlastCraterBook>"),
            "execute_blast_intents_system must be the BlastCraterBook writer"
        );
        // No other construction/combat module takes ResMut<BlastCraterBook>.
        for (name, src) in [
            ("blast_present.rs", include_str!("blast_present.rs")),
            ("demolish.rs", include_str!("demolish.rs")),
            ("ballistics.rs", include_str!("../combat/ballistics.rs")),
        ] {
            let p = src.split_once("#[cfg(test)]").map_or(src, |(a, _)| a);
            assert!(
                !p.contains("ResMut<BlastCraterBook>"),
                "{name} must not write BlastCraterBook"
            );
        }
    }

    #[test]
    fn phys07_execute_routes_voxel_occupation_through_demolish() {
        let prod = include_str!("blast.rs")
            .split_once("#[cfg(test)]")
            .map(|(p, _)| p)
            .unwrap_or(include_str!("blast.rs"));
        assert!(prod.contains("CollapsePending"), "blast stages the collapse");
        assert!(
            !prod.contains("voxel.remove_site") && !prod.contains("voxel_occupation.insert"),
            "blast must not write voxel book outside demolish funnel"
        );
        let drain = include_str!("destruction.rs")
            .split_once("#[cfg(test)]")
            .map_or("", |(p, _)| p);
        assert!(drain.contains("execute_demolish_at_tile"), "the drain runs the funnel");
    }
}

#[cfg(test)]
mod blast_ignite_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A detonation on open ground (no site in range) still ignites the ground in its disk, once.
    #[test]
    fn open_ground_blast_ignites_its_disk_once() {
        let mut world = World::new();
        let mut book = BlastCraterBook::default();
        book.blasts_applied = 1;
        book.recent.push((1, Vec2::new(100.0 * 16.0, 100.0 * 16.0), 40.0, 120.0));
        world.insert_resource(book);
        world.init_resource::<crate::sim::effects::SimEffectQueue>();
        world.run_system_once(ignite_ground_from_blasts_system).unwrap();
        let n = world.resource::<crate::sim::effects::SimEffectQueue>().pending.len();
        assert_eq!(n, 1, "one ignite effect per blast");
        match &world.resource::<crate::sim::effects::SimEffectQueue>().pending[0].kind {
            crate::sim::effects::SimEffectKind::IgniteCells { cells } => assert!(cells.len() >= 9, "{}", cells.len()),
            k => panic!("unexpected {k:?}"),
        }
    }
}

#[cfg(test)]
mod blast_deform_tests {
    use super::*;
    use crate::render::pixel_world::PixelWorldTerrainField;
    use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
    use crate::terrain::generation::{WaterClass, WorldGenDenseTerrainCache, WorldWaterGrid};
    use crate::terrain::ground_deform::{GroundDeformPlugin, GroundDeformQueue};

    /// DW-1: a strike (hit or miss) digs the voxel field ground at its centre and raises a rim,
    /// the queue drains, and only the touched chunks are queued for remesh (no full-map rebuild).
    #[test]
    fn dw1_blast_digs_field_ground_and_patches_only_touched_chunks() {
        let (w, h) = (192u32, 192u32);
        let n = (w * h) as usize;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<WorldGenParams>()
            .init_resource::<BlastIntentQueue>()
            .init_resource::<BlastCraterBook>()
            .insert_resource(BlastProfile::default())
            .insert_resource(crate::gui::WorldPresentationMode {
                kind: crate::gui::WorldPresentationKind::PixelWorld3D,
            })
            .insert_resource(WorldGenDenseTerrainCache {
                width: w,
                height: h,
                elevation: vec![0.5; n],
                moisture: vec![0.3; n],
                temperature: vec![0.3; n],
                family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
                region_index: vec![0; n],
            })
            .insert_resource(WorldWaterGrid { width: w, height: h, classes: vec![WaterClass::Dry; n], stamp: 1 })
            .init_resource::<PixelWorldTerrainField>()
            .add_plugins(GroundDeformPlugin)
            .add_systems(
                Update,
                (
                    execute_blast_intents_system,
                    blast_ground_deform_system
                        .after(execute_blast_intents_system)
                        .before(crate::terrain::ground_deform::GroundDeformSet::Drain),
                    crate::render::pixel_world::sync_pixel_world_terrain_field
                        .after(crate::terrain::ground_deform::GroundDeformSet::Drain),
                ),
            );
        app.update(); // first sight: full build
        let before = app.world().resource::<PixelWorldTerrainField>();
        assert!(before.is_ready());
        let (full_rev, ground_rev) = (before.ground_full_revision, before.ground_revision);
        let at = IVec2::new(100, 100);
        let i = (at.y as u32 * w + at.x as u32) as usize;
        let ground0 = before.ground[i];

        app.world_mut().resource_mut::<BlastIntentQueue>().enqueue(BlastIntent {
            center_xz: tile_center_xz(at),
            radius_m: 40.0,
            damage: 120.0,
            penetration_m: 0.0,
            source_flight: 1,
        });
        app.update();

        assert!(app.world().resource::<GroundDeformQueue>().is_empty(), "queue drained");
        let f = app.world().resource::<PixelWorldTerrainField>();
        assert!(f.ground[i] < ground0 - 2.0 / 16.0, "centre dug: {} -> {}", ground0, f.ground[i]);
        assert!(f.ground.iter().any(|g| *g > ground0), "rim raised");
        assert_eq!(f.ground_full_revision, full_rev, "no full-map remesh");
        assert_ne!(f.ground_revision, ground_rev);
        assert!(!f.ground_patches.is_empty());
        assert!(f.ground_patches.len() <= 4, "bounded patch: {} chunks", f.ground_patches.len());
        // Terrain truth carries it too (what fire / ecology / a fresh water seed read).
        let dense = app.world().resource::<WorldGenDenseTerrainCache>();
        assert!(dense.elevation[i] < 0.5);
    }
}
