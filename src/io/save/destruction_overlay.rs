//! VD-2 — destruction save overlay (PLAN-VOXEL-DAMAGE-v2 · #8 play save).
//!
//! One RON artifact (`overlays/destruction.ron`) carries every persisted slice of voxel damage:
//!
//! | Slice | Owner that applies it on hydrate |
//! |---|---|
//! | [`BlastCraterBook`] tiles + counters | construction (`BlastCraterBook::restore_saved`) |
//! | [`GroundDeltaBook`] rubble / crater height deltas and their compacted-fill share | terrain (`GroundDeformOp::Restore` through the queue; `drain_ground_deform_system` stays the sole height writer) |
//! | [`SiteColumnIntegrity`] / [`DestructibleDamage`] / [`DamBody`] damage | construction (components on the re-committed site entity, matched by `site_id`) |
//! | [`DestructionMaskBook`] non-intact cells | render mask owner (`DestructionMaskBook::restore_sparse`) |
//! | [`Ruin`] entities (RUIN-1) and whether each is being cleared | construction (`ruin::spawn_ruin`) |
//!
//! Hydrate reads the file once per bundle dir ([`load_destruction_overlay_on_bundle_dir`]) and
//! each slice system consumes only its own slice, so no system touches two domains.
//!
//! Ordering notes:
//! * Sites are re-committed by the construction-sites overlay, which spawns entities a few frames
//!   later; the site slice waits for them (bounded by [`SITE_SLICE_MAX_WAIT_TICKS`]).
//! * `clear_destruction_mask_on_site_commit_system` clears the mask on every freshly spawned site
//!   footprint (VD-0), so the mask slice applies only after the site slice resolved plus
//!   [`MASK_SETTLE_TICKS`].
//! * `BlastCraterBook::recent` is not saved (replaying detonations would re-fire effects).
//! * A site mid-collapse (`DestructibleDamageStage::Collapsed` on a non-dam) is not saved — it is
//!   about to leave the world through the demolish funnel.

use std::collections::BTreeMap;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::construction::rubble::DamColumnsRestored;
use crate::construction::dam_works::DamWorks;
use crate::construction::land_clearing::LandClearing;
use crate::construction::ruin::{
    archetype_from_save_key, archetype_save_key, spawn_ruin, Ruin, RuinClearing,
};
use crate::construction::destruction::SiteMaterial;
use crate::economy::logistics::orders::persistence::read_logistics_orders_overlay;
use crate::economy::logistics::orders::OwnerId;
use crate::construction::destruction::DamageRecord;
use crate::strategic::{BuildSiteTile, SiteArchetype};
use crate::construction::{
    BlastCraterBook, DamBody, DestructibleDamage, DestructibleDamageStage, SiteColumnIntegrity,
};
use crate::io::save::manifest::OverlaySnapshotRef;
use crate::io::save::ConstructionSitesHydrateState;
use crate::render::pixel_world::DestructionMaskBook;
use crate::strategic::ConstructionSite;
use crate::terrain::generation::WorldGenDenseTerrainCache;
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue, GroundDeltaBook};

pub const DESTRUCTION_OVERLAY_NAME: &str = "destruction";
pub const DESTRUCTION_OVERLAY_REL_PATH: &str = "overlays/destruction.ron";
/// V2 added [`SavedGroundCell::compacted_m`]; other versions are skipped with a warning.
pub const DESTRUCTION_OVERLAY_SCHEMA_V2: u32 = 2;

/// Ground deltas below this (metres) are treated as zero (capture and restore diff).
const GROUND_EPS_M: f32 = 1e-5;
/// Columns at/above this are intact for capture purposes.
const COLUMN_INTACT: f32 = 0.999;
/// Ticks the site slice waits for re-committed site entities (counted once the construction
/// overlay has emitted its commits) before dropping the rows it could not match.
pub const SITE_SLICE_MAX_WAIT_TICKS: u32 = 1800;
/// Ticks between the site slice resolving and the mask slice applying, so the footprint clear of
/// the freshly spawned sites (VD-0) has already run.
pub const MASK_SETTLE_TICKS: u64 = 3;

// ── DTOs ────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SavedBlastCraters {
    pub tiles: Vec<(i32, i32)>,
    pub blasts_applied: u64,
    pub sites_demolished: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedGroundCell {
    pub x: i32,
    pub y: i32,
    pub delta_m: f32,
    /// Engineered fill (> 0) or planned cut (< 0) ([`GroundDeltaBook::compacted_m`]).
    #[serde(default)]
    pub compacted_m: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SavedGroundDelta {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<SavedGroundCell>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SavedDestructionMask {
    pub width: u32,
    pub height: u32,
    /// Non-intact cells only: `(x, y, state)` with state 1 = damaged, 2 = destroyed.
    pub cells: Vec<(i32, i32, u8)>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedDamageStage {
    /// [`DestructibleDamageStage::rank`].
    pub stage: u8,
    pub held_micros: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedDamBody {
    pub integrity_01: f32,
    /// [`DestructibleDamageStage::rank`].
    pub damage_stage: u8,
    pub column_integrity: Vec<f32>,
    /// [`DamBody::powerhouse_integrity_01`]; saves without it load an intact powerhouse.
    #[serde(default = "intact_01")]
    pub powerhouse_integrity_01: f32,
    #[serde(default)]
    pub powerhouse_causes: DamageRecord,
}

fn intact_01() -> f32 {
    1.0
}

/// Damage of one construction site, keyed by `site_id` (entities do not survive a load).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedSiteDestruction {
    pub site_id: u64,
    pub damage: Option<SavedDamageStage>,
    pub columns: Option<Vec<f32>>,
    pub dam: Option<SavedDamBody>,
    #[serde(default)]
    pub causes: DamageRecord,
    /// Repair under way; its material is in the saved order book.
    #[serde(default)]
    pub repair: Option<crate::construction::SavedSiteRepair>,
    /// Earthworks and planned height of a dam the player placed.
    #[serde(default)]
    pub dam_works: Option<DamWorks>,
}

/// One ruin (RUIN-1): footprint, what it was, rubble left, and who was clearing it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedRuin {
    pub tiles: Vec<(i32, i32)>,
    pub origin: (u32, u32),
    /// [`archetype_save_key`].
    pub former: String,
    #[serde(default)]
    pub catalog_id: Option<String>,
    /// [`SiteMaterial::tint_id`].
    pub material: u8,
    pub pile_height_m: f32,
    pub rubble_total: u32,
    pub rubble_left: u32,
    /// Owner slot of the trucks clearing it, when a clear was ordered.
    #[serde(default)]
    pub clearing_owner: Option<u8>,
}

/// One area being cleared: what is left to fell and the wood not yet stacked at its site (the
/// stack itself is saved with the order sim).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedClearing {
    pub owner: u8,
    /// Felling order; the first `felled` are done.
    pub tiles: Vec<(i32, i32)>,
    pub felled: usize,
    pub timber_cut: u32,
    pub unstacked_t: f32,
    /// [`LandClearing::stacking_t`] and [`LandClearing::stacking_seq`].
    #[serde(default)]
    pub stacking_t: u32,
    #[serde(default)]
    pub stacking_seq: u64,
}

/// Clearing jobs sorted by their loading tile.
#[must_use]
pub fn capture_clearings<'a>(jobs: impl Iterator<Item = &'a LandClearing>) -> Vec<SavedClearing> {
    let mut out: Vec<SavedClearing> = jobs
        .map(|j| SavedClearing {
            owner: j.owner.0,
            tiles: j.tiles.iter().map(|t| (t.x, t.y)).collect(),
            felled: j.felled,
            timber_cut: j.timber_cut,
            unstacked_t: j.unstacked_t,
            stacking_t: j.stacking_t,
            stacking_seq: j.stacking_seq,
        })
        .collect();
    out.sort_by_key(|j| j.tiles.first().copied());
    out
}

#[must_use]
pub fn clearing_from_saved(saved: &SavedClearing) -> LandClearing {
    let tiles: Vec<IVec2> = saved.tiles.iter().map(|&(x, y)| IVec2::new(x, y)).collect();
    LandClearing {
        felled: saved.felled.min(tiles.len()),
        timber_cut: saved.timber_cut,
        unstacked_t: saved.unstacked_t,
        // The order sim takes its saved stock back first.
        settle: 30,
        ..LandClearing::new(OwnerId(saved.owner), tiles)
    }
}

/// Ruins sorted by origin (stable file across saves).
#[must_use]
pub fn capture_ruins<'a>(ruins: impl Iterator<Item = (&'a Ruin, Option<&'a RuinClearing>)>) -> Vec<SavedRuin> {
    let mut out: Vec<SavedRuin> = ruins
        .map(|(r, c)| SavedRuin {
            tiles: r.tiles.iter().map(|t| (t.x, t.y)).collect(),
            origin: (r.origin.x, r.origin.z),
            former: archetype_save_key(r.former),
            catalog_id: r.former_catalog_id.clone(),
            material: r.material.tint_id(),
            pile_height_m: r.pile_height_m,
            rubble_total: r.rubble_total,
            rubble_left: r.rubble_left,
            clearing_owner: c.map(|c| c.owner.0),
        })
        .collect();
    out.sort_by_key(|r| (r.origin.1, r.origin.0));
    out
}

/// The ruin a saved row describes (unknown archetype / material fall back to housing / brick).
#[must_use]
pub fn ruin_from_saved(saved: &SavedRuin) -> Ruin {
    Ruin {
        tiles: saved.tiles.iter().map(|&(x, y)| IVec2::new(x, y)).collect(),
        origin: BuildSiteTile { x: saved.origin.0, z: saved.origin.1 },
        former: archetype_from_save_key(&saved.former).unwrap_or(SiteArchetype::CivilHousing),
        former_catalog_id: saved.catalog_id.clone(),
        material: SiteMaterial::from_tint_id(saved.material).unwrap_or(SiteMaterial::Brick),
        pile_height_m: saved.pile_height_m,
        rubble_total: saved.rubble_total,
        rubble_left: saved.rubble_left.min(saved.rubble_total),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DestructionOverlaySnapshot {
    pub schema_version: u32,
    #[serde(default)]
    pub craters: SavedBlastCraters,
    #[serde(default)]
    pub ground: SavedGroundDelta,
    #[serde(default)]
    pub mask: SavedDestructionMask,
    #[serde(default)]
    pub sites: Vec<SavedSiteDestruction>,
    #[serde(default)]
    pub ruins: Vec<SavedRuin>,
    #[serde(default)]
    pub clearings: Vec<SavedClearing>,
}

#[must_use]
pub fn stage_from_rank(rank: u8) -> DestructibleDamageStage {
    match rank {
        0 => DestructibleDamageStage::Intact,
        1 => DestructibleDamageStage::Scarred,
        2 => DestructibleDamageStage::Compromised,
        _ => DestructibleDamageStage::Collapsed,
    }
}

// ── Capture (pure over the owners' data) ────────────────────────────────────────────────────

#[must_use]
pub fn capture_blast_craters(book: &BlastCraterBook) -> SavedBlastCraters {
    SavedBlastCraters {
        tiles: book.tiles.iter().copied().collect(),
        blasts_applied: book.blasts_applied,
        sites_demolished: book.sites_demolished,
    }
}

#[must_use]
pub fn capture_ground_delta(book: &GroundDeltaBook) -> SavedGroundDelta {
    let w = book.width as usize;
    let cells = if w == 0 {
        Vec::new()
    } else {
        book.delta_m
            .iter()
            .enumerate()
            .map(|(i, d)| SavedGroundCell {
                x: (i % w) as i32,
                y: (i / w) as i32,
                delta_m: *d,
                compacted_m: book.compacted_m.get(i).copied().unwrap_or(0.0),
            })
            .filter(|c| c.delta_m.abs() > GROUND_EPS_M || c.compacted_m.abs() > GROUND_EPS_M)
            .collect()
    };
    SavedGroundDelta {
        width: book.width,
        height: book.height,
        cells,
    }
}

#[must_use]
pub fn capture_destruction_mask(book: &DestructionMaskBook) -> SavedDestructionMask {
    SavedDestructionMask {
        width: book.width,
        height: book.height,
        cells: book.sparse_non_intact(),
    }
}

fn columns_damaged(cols: &[f32]) -> bool {
    cols.iter().any(|c| *c < COLUMN_INTACT)
}

#[must_use]
pub fn capture_site_destruction(
    sites: &Query<(
        &ConstructionSite,
        Option<&DestructibleDamage>,
        Option<&SiteColumnIntegrity>,
        Option<&DamBody>,
        Option<&DamWorks>,
    )>,
    repairs: Option<&crate::construction::SiteRepairBook>,
) -> Vec<SavedSiteDestruction> {
    let mut rows: Vec<SavedSiteDestruction> = Vec::new();
    for (site, damage, columns, dam, works) in sites.iter() {
        let causes = damage.map(|d| d.causes).unwrap_or_default();
        let damage = damage
            .filter(|d| d.stage != DestructibleDamageStage::Intact)
            // Mid-collapse sites leave through the demolish funnel; do not persist the zombie.
            .filter(|d| dam.is_some() || !d.stage.is_terminal())
            .map(|d| SavedDamageStage {
                stage: d.stage.rank(),
                held_micros: d.held_micros,
            });
        let columns = columns
            .filter(|c| columns_damaged(&c.columns))
            .map(|c| c.columns.clone());
        let dam = dam
            .filter(|b| {
                b.integrity_01 < COLUMN_INTACT
                    || b.damage_stage != DestructibleDamageStage::Intact
                    || columns_damaged(&b.column_integrity)
                    || b.powerhouse_integrity_01 < COLUMN_INTACT
                    || !b.powerhouse_causes.is_empty()
            })
            .map(|b| SavedDamBody {
                integrity_01: b.integrity_01,
                damage_stage: b.damage_stage.rank(),
                column_integrity: b.column_integrity.clone(),
                powerhouse_integrity_01: b.powerhouse_integrity_01,
                powerhouse_causes: b.powerhouse_causes,
            });
        if damage.is_none() && columns.is_none() && dam.is_none() && works.is_none() {
            continue;
        }
        rows.push(SavedSiteDestruction {
            site_id: site.site_id,
            damage,
            columns,
            dam,
            causes,
            repair: repairs.and_then(|b| b.to_save(site.site_id)),
            dam_works: works.cloned(),
        });
    }
    rows.sort_by_key(|r| r.site_id);
    rows
}

// ── Restore math (pure) ─────────────────────────────────────────────────────────────────────

/// `(tile, delta_m, compacted_m)` targets for every tile where `book` differs from `saved` in
/// height or in split. Absolute targets: a same-session reload converges instead of stacking.
#[must_use]
pub fn ground_restore_cells(saved: &SavedGroundDelta, book: &GroundDeltaBook) -> Vec<(IVec2, f32, f32)> {
    let target: BTreeMap<(i32, i32), (f32, f32)> = saved
        .cells
        .iter()
        .map(|c| ((c.x, c.y), (c.delta_m, c.compacted_m)))
        .collect();
    let differs = |x: i32, y: i32, delta: f32, compacted: f32| {
        (delta - book.delta_at(x, y)).abs() > GROUND_EPS_M
            || (compacted - book.engineered_at(x, y)).abs() > GROUND_EPS_M
    };
    let mut out: BTreeMap<(i32, i32), (f32, f32)> = target
        .iter()
        .filter(|&(&(x, y), &(delta, compacted))| differs(x, y, delta, compacted))
        .map(|(&k, &v)| (k, v))
        .collect();
    let w = book.width as usize;
    if w > 0 {
        for i in 0..book.delta_m.len() {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            if !target.contains_key(&(x, y)) && differs(x, y, 0.0, 0.0) {
                out.insert((x, y), (0.0, 0.0));
            }
        }
    }
    out.into_iter()
        .map(|((x, y), (delta, compacted))| (IVec2::new(x, y), delta, compacted))
        .collect()
}

// ── Refs / file IO ──────────────────────────────────────────────────────────────────────────

#[must_use]
pub fn default_destruction_overlay_ref() -> OverlaySnapshotRef {
    OverlaySnapshotRef {
        overlay_name: DESTRUCTION_OVERLAY_NAME.into(),
        artifact_path: DESTRUCTION_OVERLAY_REL_PATH.into(),
    }
}

#[must_use]
pub fn build_destruction_overlay_refs() -> Vec<OverlaySnapshotRef> {
    vec![default_destruction_overlay_ref()]
}

pub fn write_destruction_overlay_ron(path: impl AsRef<Path>, snap: &DestructionOverlaySnapshot) -> std::io::Result<()> {
    crate::io::save::write_ron_file(path, snap)
}

pub fn read_destruction_overlay_ron(
    path: impl AsRef<Path>,
) -> std::io::Result<DestructionOverlaySnapshot> {
    crate::io::save::read_ron_file(path)
}

// ── Write (save flush) ──────────────────────────────────────────────────────────────────────

/// Write the destruction overlay when a save flush is armed. Always written (even empty) so a
/// stale file in a reused slot cannot resurrect craters the player no longer has.
pub fn write_destruction_overlay_on_save_flush(
    flush: Res<crate::io::save::SaveFlushRequested>,
    settings: Res<crate::io::save::WorldSaveBundleSettings>,
    craters: Option<Res<BlastCraterBook>>,
    ground: Option<Res<GroundDeltaBook>>,
    mask: Option<Res<DestructionMaskBook>>,
    sites: Query<(
        &ConstructionSite,
        Option<&DestructibleDamage>,
        Option<&SiteColumnIntegrity>,
        Option<&DamBody>,
        Option<&DamWorks>,
    )>,
    ruins: Query<(&Ruin, Option<&RuinClearing>)>,
    clearings: Query<&LandClearing>,
    repairs: Option<Res<crate::construction::SiteRepairBook>>,
) {
    if !flush.0 {
        return;
    }
    let snap = DestructionOverlaySnapshot {
        schema_version: DESTRUCTION_OVERLAY_SCHEMA_V2,
        craters: craters.map(|b| capture_blast_craters(&b)).unwrap_or_default(),
        ground: ground.map(|b| capture_ground_delta(&b)).unwrap_or_default(),
        mask: mask.map(|b| capture_destruction_mask(&b)).unwrap_or_default(),
        sites: capture_site_destruction(&sites, repairs.as_deref()),
        ruins: capture_ruins(ruins.iter()),
        clearings: capture_clearings(clearings.iter()),
    };
    let path = settings.bundle_dir.join(DESTRUCTION_OVERLAY_REL_PATH);
    if let Err(e) = write_destruction_overlay_ron(&path, &snap) {
        bevy::log::warn!(target: "save::destruction", "write {}: {e}", path.display());
    }
}

// ── Hydrate ─────────────────────────────────────────────────────────────────────────────────

/// Staged slices of the loaded overlay; each hydrate system takes only its own slice.
#[derive(Resource, Debug, Default)]
pub struct DestructionOverlayHydrateState {
    pub last_bundle_dir: Option<std::path::PathBuf>,
    pub hydrate_attempted: bool,
    /// Frames since the loader armed (drives the settle / wait bounds).
    pub ticks: u64,
    craters: Option<SavedBlastCraters>,
    ground: Option<SavedGroundDelta>,
    mask: Option<SavedDestructionMask>,
    sites: Option<Vec<SavedSiteDestruction>>,
    ruins: Option<Vec<SavedRuin>>,
    clearings: Option<Vec<SavedClearing>>,
    site_wait_ticks: u32,
    sites_resolved_tick: Option<u64>,
}

impl DestructionOverlayHydrateState {
    /// True once every staged slice has been applied (or dropped with a warning).
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.hydrate_attempted
            && self.craters.is_none()
            && self.ground.is_none()
            && self.mask.is_none()
            && self.sites.is_none()
            && self.ruins.is_none()
            && self.clearings.is_none()
    }
}

/// Read the overlay once per bundle dir and stage its slices.
pub fn load_destruction_overlay_on_bundle_dir(
    settings: Option<Res<crate::io::save::WorldSaveBundleSettings>>,
    mut state: ResMut<DestructionOverlayHydrateState>,
) {
    state.ticks = state.ticks.saturating_add(1);
    let Some(settings) = settings else {
        return;
    };
    let bundle = settings.bundle_dir.clone();
    if state.last_bundle_dir.as_ref() == Some(&bundle) && state.hydrate_attempted {
        return;
    }
    *state = DestructionOverlayHydrateState {
        last_bundle_dir: Some(bundle.clone()),
        hydrate_attempted: true,
        ticks: state.ticks,
        ..Default::default()
    };
    let path = bundle.join(DESTRUCTION_OVERLAY_REL_PATH);
    if !path.is_file() {
        return;
    }
    let snap = match read_destruction_overlay_ron(&path) {
        Ok(s) => s,
        Err(e) => {
            bevy::log::warn!(target: "save::destruction", "bad overlay {}: {e}", path.display());
            return;
        }
    };
    if snap.schema_version != DESTRUCTION_OVERLAY_SCHEMA_V2 {
        bevy::log::warn!(
            target: "save::destruction",
            "overlay {} schema {} != {}; skipped",
            path.display(),
            snap.schema_version,
            DESTRUCTION_OVERLAY_SCHEMA_V2
        );
        return;
    }
    state.craters = Some(snap.craters);
    state.ground = Some(snap.ground);
    state.mask = Some(snap.mask);
    state.sites = Some(snap.sites);
    state.ruins = Some(snap.ruins);
    state.clearings = Some(snap.clearings);
}

/// Construction slice (RUIN-1): the saved ruins replace whatever ruins the world has, each still
/// being cleared if it was (its logistics site rebinds to the saved stock and orders).
pub fn hydrate_ruins_from_destruction_overlay(
    mut commands: Commands,
    mut state: ResMut<DestructionOverlayHydrateState>,
    existing: Query<Entity, With<Ruin>>,
) {
    let Some(saved) = state.ruins.take() else {
        return;
    };
    for e in &existing {
        commands.entity(e).despawn();
    }
    for row in &saved {
        spawn_ruin(&mut commands, ruin_from_saved(row), row.clearing_owner.map(OwnerId));
    }
}

/// Construction slice: the saved clearing jobs replace whatever jobs the world has. Wood whose
/// stacking request the saved order sim had not applied goes back to the job.
pub fn hydrate_clearings_from_destruction_overlay(
    mut commands: Commands,
    mut state: ResMut<DestructionOverlayHydrateState>,
    existing: Query<Entity, With<LandClearing>>,
) {
    let Some(saved) = state.clearings.take() else {
        return;
    };
    for e in &existing {
        commands.entity(e).despawn();
    }
    // Read from the bundle itself: the order sim may not be installed yet.
    let saved_seq = state
        .last_bundle_dir
        .as_deref()
        .and_then(|dir| read_logistics_orders_overlay(dir).ok().flatten())
        .map(|orders| orders.sim.command_seq);
    for row in saved.iter().filter(|r| !r.tiles.is_empty()) {
        let mut job = clearing_from_saved(row);
        if saved_seq.is_some_and(|seq| seq <= row.stacking_seq) {
            let lost = row.stacking_t.min(job.timber_cut);
            job.timber_cut -= lost;
            job.unstacked_t += lost as f32;
        }
        commands.spawn(job.bundle());
    }
}

/// Construction slice: crater tiles + counters.
pub fn hydrate_blast_craters_from_destruction_overlay(
    mut state: ResMut<DestructionOverlayHydrateState>,
    craters: Option<ResMut<BlastCraterBook>>,
) {
    if state.craters.is_none() {
        return;
    }
    let Some(mut craters) = craters else {
        return;
    };
    let Some(saved) = state.craters.take() else {
        return;
    };
    craters.restore_saved(saved.tiles, saved.blasts_applied, saved.sites_demolished);
}

/// Terrain slice: rubble / crater height deltas and their split, applied as a `Restore` op so
/// `drain_ground_deform_system` (sole height writer) updates terrain truth, book and journal.
/// Runs `.before(GroundDeformSet::Drain)`.
pub fn hydrate_ground_delta_from_destruction_overlay(
    mut state: ResMut<DestructionOverlayHydrateState>,
    book: Option<Res<GroundDeltaBook>>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    queue: Option<ResMut<GroundDeformQueue>>,
) {
    if state.ground.is_none() {
        return;
    }
    let (Some(book), Some(dense), Some(mut queue)) = (book, dense, queue) else {
        return;
    };
    // Wait for the drain to have sized/reset the book for this (re)generated terrain.
    if dense.is_added()
        || !dense.is_live_height_grid()
        || book.width != dense.width
        || book.height != dense.height
    {
        return;
    }
    let Some(saved) = state.ground.take() else {
        return;
    };
    if saved.width != book.width || saved.height != book.height {
        if !saved.cells.is_empty() {
            bevy::log::warn!(
                target: "save::destruction",
                "ground delta grid {}x{} != world {}x{}; rubble not restored",
                saved.width,
                saved.height,
                book.width,
                book.height
            );
        }
        return;
    }
    let cells = ground_restore_cells(&saved, &book);
    if !cells.is_empty() {
        // One op holds every cell, so the queue's oldest-first drop cannot split a restore.
        queue.push(GroundDeformOp::Restore { cells });
    }
}

/// Construction slice: per-site damage ladder / column integrity / dam body, matched by `site_id`.
pub fn hydrate_site_destruction_from_destruction_overlay(
    mut state: ResMut<DestructionOverlayHydrateState>,
    sites_state: Res<ConstructionSitesHydrateState>,
    mut commands: Commands,
    mut sites: Query<(Entity, &ConstructionSite, Option<&mut DamBody>)>,
    mut repairs: Option<ResMut<crate::construction::SiteRepairQueue>>,
) {
    if state.sites.is_none() || state.sites_resolved_tick.is_some() {
        return;
    }
    // The construction overlay must have run for this bundle (it spawns the site entities).
    if !sites_state.hydrate_attempted || sites_state.last_bundle_dir != state.last_bundle_dir {
        return;
    }
    let tick = state.ticks;
    let mut pending = state.sites.take().unwrap_or_default();
    for (entity, site, dam_body) in &mut sites {
        let Some(pos) = pending.iter().position(|r| r.site_id == site.site_id) else {
            continue;
        };
        let row = &pending[pos];
        // A dam's `DamBody` is attached a frame after commit: keep the row until it exists.
        let dam_ready = row.dam.is_none() || dam_body.is_some();
        if !dam_ready {
            continue;
        }
        if let (Some(saved), Some(mut body)) = (&row.dam, dam_body) {
            body.integrity_01 = saved.integrity_01;
            body.damage_stage = stage_from_rank(saved.damage_stage);
            body.column_integrity = saved.column_integrity.clone();
            body.powerhouse_integrity_01 = saved.powerhouse_integrity_01;
            body.powerhouse_causes = saved.powerhouse_causes;
            commands.entity(entity).try_insert(DamColumnsRestored);
        }
        if let Some(cols) = &row.columns {
            commands
                .entity(entity)
                .try_insert(SiteColumnIntegrity { columns: cols.clone() });
        }
        if row.damage.is_some() || !row.causes.is_empty() {
            let mut restored = row.damage.as_ref().map_or_else(DestructibleDamage::default, |d| {
                DestructibleDamage {
                    stage: stage_from_rank(d.stage),
                    held_micros: d.held_micros,
                    ..Default::default()
                }
            });
            restored.causes = row.causes;
            commands.entity(entity).try_insert(restored);
        }
        if let Some(works) = &row.dam_works {
            commands.entity(entity).try_insert(works.clone());
        }
        if let (Some(repairs), Some(saved)) = (repairs.as_deref_mut(), row.repair) {
            repairs.restore.push((entity, saved));
        }
        pending.swap_remove(pos);
    }
    if pending.is_empty() {
        state.sites_resolved_tick = Some(tick);
        return;
    }
    if sites_state.hydrated {
        state.site_wait_ticks += 1;
        if state.site_wait_ticks > SITE_SLICE_MAX_WAIT_TICKS {
            bevy::log::warn!(
                target: "save::destruction",
                "{} saved site damage row(s) had no matching site after {} ticks; dropped (ids {:?})",
                pending.len(),
                SITE_SLICE_MAX_WAIT_TICKS,
                pending.iter().map(|r| r.site_id).collect::<Vec<_>>()
            );
            state.sites_resolved_tick = Some(tick);
            return;
        }
    }
    state.sites = Some(pending);
}

/// Render-mask slice: non-intact cells. Applies after sites resolved + settle so the VD-0
/// footprint clear on freshly spawned sites cannot wipe it.
pub fn hydrate_destruction_mask_from_destruction_overlay(
    mut state: ResMut<DestructionOverlayHydrateState>,
    mask: Option<ResMut<DestructionMaskBook>>,
) {
    if state.mask.is_none() {
        return;
    }
    // Resolved (vacuously for a save with no damaged sites) once the sites overlay has run.
    let Some(resolved) = state.sites_resolved_tick else {
        return;
    };
    if state.ticks < resolved.saturating_add(MASK_SETTLE_TICKS) {
        return;
    }
    let Some(mut mask) = mask else {
        return;
    };
    if mask.width == 0 || mask.height == 0 {
        return; // not sized yet (ensure_destruction_mask_size owns sizing)
    }
    let Some(saved) = state.mask.take() else {
        return;
    };
    if saved.width != mask.width || saved.height != mask.height {
        if !saved.cells.is_empty() {
            bevy::log::warn!(
                target: "save::destruction",
                "destruction mask grid {}x{} != world {}x{}; mask not restored",
                saved.width,
                saved.height,
                mask.width,
                mask.height
            );
        }
        return;
    }
    mask.restore_sparse(&saved.cells);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::destruction::DamageCause;
    use crate::render::pixel_world::{MASK_DAMAGED, MASK_DESTROYED};
    use crate::strategic::{
        ConstructionSite, SiteArchetype, SiteConstructionPhase, SiteFootprint,
    };
    use crate::terrain::generation::{Chunk, ChunkCellMatrix};
    use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
    use crate::terrain::ground_deform::{GroundDeformPlugin, GroundDeformSet};

    fn site(id: u64) -> ConstructionSite {
        ConstructionSite {
            site_id: id,
            owner: Entity::PLACEHOLDER,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        }
    }

    fn footprint(n: i32) -> SiteFootprint {
        SiteFootprint {
            tiles: (0..n).map(|x| IVec2::new(20 + x, 20)).collect(),
            layer: crate::strategic::LayerType::Surface,
        }
    }

    fn dense(w: u32, h: u32) -> WorldGenDenseTerrainCache {
        let n = (w * h) as usize;
        WorldGenDenseTerrainCache {
            width: w,
            height: h,
            elevation: vec![0.5; n],
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        }
    }

    fn temp_bundle(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vd2_destruction_overlay_{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tmpdir");
        dir
    }

    #[test]
    fn a_half_felled_area_carries_on_after_a_load() {
        let mut job = LandClearing::new(OwnerId::PLAYER, vec![IVec2::new(3, 4), IVec2::new(4, 4)]);
        (job.felled, job.timber_cut, job.unstacked_t) = (1, 5, 0.4);
        let saved = capture_clearings([&job].into_iter());
        let back: SavedClearing = ron::from_str(&ron::to_string(&saved[0]).unwrap()).unwrap();
        let loaded = clearing_from_saved(&back);
        assert_eq!(loaded.remaining(), &[IVec2::new(4, 4)]);
        assert_eq!((loaded.owner, loaded.timber_cut, loaded.unstacked_t), (job.owner, 5, 0.4));
    }

    #[test]
    fn ruins_round_trip_through_the_overlay() {
        let ruin = Ruin {
            tiles: vec![IVec2::new(3, 4), IVec2::new(4, 4)],
            origin: BuildSiteTile { x: 3, z: 4 },
            former: SiteArchetype::PowerPlant,
            former_catalog_id: Some("coal_plant".into()),
            material: SiteMaterial::Concrete,
            pile_height_m: 4.2,
            rubble_total: 300,
            rubble_left: 120,
        };
        let clearing = RuinClearing::new(OwnerId::PLAYER);
        let saved = capture_ruins([(&ruin, Some(&clearing)), (&ruin, None)].into_iter());
        assert_eq!(saved[0].clearing_owner, Some(0));
        assert_eq!(ruin_from_saved(&saved[0]), ruin);
        let text = ron::to_string(&saved[0]).unwrap();
        let back: SavedRuin = ron::from_str(&text).unwrap();
        assert_eq!(ruin_from_saved(&back), ruin);
        // Missing slices take their defaults (the version check is the loader's).
        let old = "(schema_version: 1)";
        let snap: DestructionOverlaySnapshot = ron::from_str(old).unwrap();
        assert!(snap.ruins.is_empty());
    }

    #[test]
    fn stage_rank_round_trips() {
        for s in [
            DestructibleDamageStage::Intact,
            DestructibleDamageStage::Scarred,
            DestructibleDamageStage::Compromised,
            DestructibleDamageStage::Collapsed,
        ] {
            assert_eq!(stage_from_rank(s.rank()), s);
        }
    }

    #[test]
    fn ground_restore_cells_is_a_pure_diff() {
        let mut book = GroundDeltaBook::default();
        book.width = 4;
        book.height = 4;
        book.delta_m = vec![0.0; 16];
        book.delta_m[5] = -1.0; // (1,1) stale crater not in the save
        book.delta_m[6] = 0.5; // (2,1) already matches
        book.compacted_m = vec![0.0; 16];
        let saved = SavedGroundDelta {
            width: 4,
            height: 4,
            cells: vec![
                SavedGroundCell { x: 2, y: 1, delta_m: 0.5, compacted_m: 0.0 },
                SavedGroundCell { x: 3, y: 3, delta_m: -2.0, compacted_m: 0.0 },
            ],
        };
        let cells = ground_restore_cells(&saved, &book);
        assert_eq!(cells.len(), 2);
        assert!(cells.contains(&(IVec2::new(1, 1), 0.0, 0.0)));
        assert!(cells.contains(&(IVec2::new(3, 3), -2.0, 0.0)));
    }

    #[test]
    fn mask_sparse_round_trip_clears_stale_and_queues_remesh() {
        let mut a = DestructionMaskBook::default();
        a.ensure_size(128, 128);
        a.mark_tile(3, 4, MASK_DAMAGED);
        a.mark_tile(70, 10, MASK_DESTROYED);
        let rows = a.sparse_non_intact();
        assert_eq!(rows.len(), 2);

        let mut b = DestructionMaskBook::default();
        b.ensure_size(128, 128);
        b.mark_tile(9, 9, MASK_DESTROYED); // stale: must be cleared
        b.remesh_priority.clear();
        b.restore_sparse(&rows);
        assert_eq!(b.cell(3, 4), MASK_DAMAGED);
        assert_eq!(b.cell(70, 10), MASK_DESTROYED);
        assert_eq!(b.cell(9, 9), 0);
        assert!(b.remesh_priority.contains(&(1, 0)));
    }

    #[test]
    fn blast_crater_restore_keeps_seq_monotonic_and_does_not_replay_recent() {
        let mut live = BlastCraterBook::default();
        live.blasts_applied = 50;
        live.recent.push((50, Vec2::ZERO, 1.0, 1.0));
        live.restore_saved([(1, 2), (3, 4)], 7, 2);
        assert_eq!(live.blasts_applied, 50, "seq never moves backwards");
        assert_eq!(live.tiles.len(), 2);
        assert_eq!(live.sites_demolished, 2);
        assert_eq!(live.recent.len(), 1, "recent untouched (no replay)");

        let mut fresh = BlastCraterBook::default();
        fresh.restore_saved([(1, 2)], 7, 0);
        assert_eq!(fresh.blasts_applied, 7);
        assert!(fresh.recent.is_empty());
    }

    #[test]
    fn snapshot_ron_round_trips_through_bundle_file() {
        let dir = temp_bundle("ron");
        let snap = DestructionOverlaySnapshot {
            schema_version: DESTRUCTION_OVERLAY_SCHEMA_V2,
            craters: SavedBlastCraters {
                tiles: vec![(1, 2), (3, 4)],
                blasts_applied: 5,
                sites_demolished: 1,
            },
            ground: SavedGroundDelta {
                width: 8,
                height: 8,
                cells: vec![SavedGroundCell { x: 2, y: 3, delta_m: -1.25, compacted_m: 0.0 }],
            },
            mask: SavedDestructionMask {
                width: 8,
                height: 8,
                cells: vec![(2, 3, 1), (4, 4, 2)],
            },
            sites: vec![SavedSiteDestruction {
                site_id: 9,
                damage: Some(SavedDamageStage { stage: 2, held_micros: 77 }),
                columns: Some(vec![1.0, 0.25]),
                dam: None,
                causes: DamageRecord::default(),
                repair: Some(crate::construction::SavedSiteRepair { owner_slot: 0, planned: 3.0, restored: 1.5, closing: false, at: None }),
                dam_works: Some(DamWorks { crest_m: 12.5, left: vec![(IVec2::new(4, 5), 2.5)], total_m3: 900.0, moved_m3: 7.0 }),
            }],
            ruins: Vec::new(),
            clearings: Vec::new(),
        };
        let path = dir.join(DESTRUCTION_OVERLAY_REL_PATH);
        write_destruction_overlay_ron(&path, &snap).expect("write");
        assert_eq!(read_destruction_overlay_ron(&path).expect("read"), snap);
        assert_eq!(default_destruction_overlay_ref().artifact_path, DESTRUCTION_OVERLAY_REL_PATH);
    }

    /// Full save → load across two apps: write system on app A, hydrate systems on app B.
    #[test]
    fn destruction_write_then_hydrate_round_trip_across_apps() {
        let dir = temp_bundle("e2e");

        // ── App A: damaged world → save flush ──────────────────────────────────────────────
        let mut a = App::new();
        a.init_resource::<WorldGenParams>();
        a.add_plugins(GroundDeformPlugin);
        a.insert_resource(dense(64, 64));
        a.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        a.insert_resource(crate::io::save::SaveFlushRequested(true));
        let mut craters = BlastCraterBook::default();
        craters.tiles.insert((10, 10));
        craters.tiles.insert((11, 10));
        craters.blasts_applied = 3;
        craters.sites_demolished = 1;
        a.insert_resource(craters);
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(64, 64);
        mask.mark_tile(10, 10, MASK_DAMAGED);
        mask.mark_tile(21, 20, MASK_DESTROYED);
        a.insert_resource(mask);
        a.world_mut().spawn((Chunk { coord: IVec2::ZERO }, {
            let mut m = ChunkCellMatrix::new(UVec2::new(32, 32));
            m.elevation.iter_mut().for_each(|e| *e = 0.5);
            m
        }));
        a.world_mut()
            .resource_mut::<GroundDeformQueue>()
            .push(GroundDeformOp::Crater {
                centre_m: Vec2::new(10.5 * 16.0, 10.5 * 16.0),
                radius_m: 40.0,
                depth_m: 6.0,
            });
        // Dam with a failed column + staged damage; plain site with broken columns.
        a.world_mut().spawn((
            site(1),
            footprint(3),
            DamBody {
                integrity_01: 0.4,
                damage_stage: DestructibleDamageStage::Compromised,
                column_integrity: vec![1.0, 0.1, 0.0],
                barrier_installed: true,
                ..default()
            },
            DestructibleDamage {
                stage: DestructibleDamageStage::Compromised,
                held_micros: 1234,
                ..Default::default()
            },
        ));
        a.world_mut().spawn((
            ConstructionSite { archetype: SiteArchetype::Factory, ..site(2) },
            footprint(2),
            SiteColumnIntegrity { columns: vec![0.5, 1.0] },
            DestructibleDamage { stage: DestructibleDamageStage::Scarred, held_micros: 5, ..Default::default() },
        ));
        // Mid-collapse site (non-dam Collapsed) and an undamaged site must NOT be saved.
        a.world_mut().spawn((
            ConstructionSite { archetype: SiteArchetype::Factory, ..site(3) },
            footprint(1),
            DestructibleDamage { stage: DestructibleDamageStage::Collapsed, held_micros: 0, ..Default::default() },
        ));
        a.world_mut().spawn((ConstructionSite { archetype: SiteArchetype::Factory, ..site(4) }, footprint(1)));
        // A ruin half cleared by the player's trucks (RUIN-1).
        let ruin = Ruin {
            tiles: vec![IVec2::new(30, 30), IVec2::new(31, 30)],
            origin: BuildSiteTile { x: 30, z: 30 },
            former: SiteArchetype::Factory,
            former_catalog_id: Some("cement_kiln".into()),
            material: SiteMaterial::Brick,
            pile_height_m: 2.4,
            rubble_total: 280,
            rubble_left: 140,
        };
        a.world_mut().spawn((ruin.clone(), RuinClearing::new(OwnerId::PLAYER)));
        a.add_systems(
            Update,
            write_destruction_overlay_on_save_flush.after(GroundDeformSet::Drain),
        );
        a.update();

        let saved = read_destruction_overlay_ron(dir.join(DESTRUCTION_OVERLAY_REL_PATH))
            .expect("overlay written on flush");
        assert_eq!(saved.craters.tiles, vec![(10, 10), (11, 10)]);
        assert!(saved.ground.cells.iter().any(|c| c.x == 10 && c.y == 10 && c.delta_m < -3.0));
        assert_eq!(
            saved.sites.iter().map(|r| r.site_id).collect::<Vec<_>>(),
            vec![1, 2],
            "intact and mid-collapse sites are not persisted"
        );
        let want_book = {
            let b = a.world().resource::<GroundDeltaBook>();
            (b.delta_m.clone(), b.net_volume_m3())
        };
        let want_dense = a.world().resource::<WorldGenDenseTerrainCache>().elevation.clone();

        // ── App B: fresh world, same bundle → hydrate ──────────────────────────────────────
        let mut b = App::new();
        b.init_resource::<WorldGenParams>();
        b.add_plugins(GroundDeformPlugin);
        b.insert_resource(dense(64, 64));
        b.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        b.init_resource::<DestructionOverlayHydrateState>();
        b.init_resource::<BlastCraterBook>();
        let mut fresh_mask = DestructionMaskBook::default();
        fresh_mask.ensure_size(64, 64);
        b.insert_resource(fresh_mask);
        // Construction overlay already re-committed its sites for this bundle.
        b.insert_resource(ConstructionSitesHydrateState {
            last_bundle_dir: Some(dir.clone()),
            hydrate_attempted: true,
            hydrated: true,
            pending_additions: Vec::new(),
        });
        b.world_mut().spawn((Chunk { coord: IVec2::ZERO }, {
            let mut m = ChunkCellMatrix::new(UVec2::new(32, 32));
            m.elevation.iter_mut().for_each(|e| *e = 0.5);
            m
        }));
        // Pristine re-committed sites (site 1 gets its DamBody a frame late).
        let dam = b.world_mut().spawn((site(1), footprint(3))).id();
        let plant = b
            .world_mut()
            .spawn((ConstructionSite { archetype: SiteArchetype::Factory, ..site(2) }, footprint(2)))
            .id();
        b.add_systems(
            Update,
            (
                load_destruction_overlay_on_bundle_dir,
                hydrate_blast_craters_from_destruction_overlay,
                hydrate_ground_delta_from_destruction_overlay
                    .before(GroundDeformSet::Drain),
                hydrate_site_destruction_from_destruction_overlay,
                hydrate_ruins_from_destruction_overlay,
                hydrate_clearings_from_destruction_overlay,
                hydrate_destruction_mask_from_destruction_overlay,
            )
                .chain(),
        );
        b.update();
        b.world_mut().entity_mut(dam).insert(DamBody {
            barrier_installed: true,
            ..default()
        });
        for _ in 0..12 {
            b.update();
        }

        assert!(b.world().resource::<DestructionOverlayHydrateState>().is_complete());

        let mut ruins = b.world_mut().query::<(&Ruin, Option<&RuinClearing>)>();
        let back: Vec<(Ruin, bool)> = ruins.iter(b.world()).map(|(r, c)| (r.clone(), c.is_some())).collect();
        assert_eq!(back, vec![(ruin, true)], "the ruin and its clear order come back");

        let book = b.world().resource::<BlastCraterBook>();
        assert_eq!(book.tiles.iter().copied().collect::<Vec<_>>(), vec![(10, 10), (11, 10)]);
        assert_eq!(book.blasts_applied, 3);
        assert_eq!(book.sites_demolished, 1);

        let gb = b.world().resource::<GroundDeltaBook>();
        assert_eq!(gb.delta_m.len(), want_book.0.len());
        for (i, (got, want)) in gb.delta_m.iter().zip(&want_book.0).enumerate() {
            assert!((got - want).abs() < 1e-3, "delta[{i}] {got} != {want}");
        }
        assert!((gb.net_volume_m3() - want_book.1).abs() < 1.0);
        let got_dense = &b.world().resource::<WorldGenDenseTerrainCache>().elevation;
        for (i, (got, want)) in got_dense.iter().zip(&want_dense).enumerate() {
            assert!((got - want).abs() < 1e-5, "elevation[{i}] {got} != {want}");
        }

        let mask = b.world().resource::<DestructionMaskBook>();
        assert_eq!(mask.cell(10, 10), MASK_DAMAGED);
        assert_eq!(mask.cell(21, 20), MASK_DESTROYED);

        let body = b.world().get::<DamBody>(dam).expect("dam body");
        assert!((body.integrity_01 - 0.4).abs() < 1e-6);
        assert_eq!(body.damage_stage, DestructibleDamageStage::Compromised);
        assert_eq!(body.column_integrity, vec![1.0, 0.1, 0.0]);
        let dmg = b.world().get::<DestructibleDamage>(dam).expect("dam stage");
        assert_eq!(dmg.stage, DestructibleDamageStage::Compromised);
        assert_eq!(dmg.held_micros, 1234);
        assert!(b.world().get::<DamColumnsRestored>(dam).is_some());
        let cols = b.world().get::<SiteColumnIntegrity>(plant).expect("columns");
        assert_eq!(cols.columns, vec![0.5, 1.0]);
        assert_eq!(
            b.world().get::<DestructibleDamage>(plant).expect("stage").stage,
            DestructibleDamageStage::Scarred
        );
    }

    #[test]
    fn a_wrecked_powerhouse_stays_wrecked_after_a_load() {
        let dir = temp_bundle("powerhouse");
        let mut hurt = DamBody { powerhouse: true, ..default() };
        let house = std::slice::from_mut(&mut hurt.powerhouse_integrity_01);
        hurt.powerhouse_causes.set(DamageCause::Flood, house, 0, 0.3);

        // Only the powerhouse is damaged: the dam still gets a row.
        let mut a = App::new();
        a.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        a.insert_resource(crate::io::save::SaveFlushRequested(true));
        // Its earth banks are half raised, too.
        let works = DamWorks { crest_m: 12.5, left: vec![(IVec2::new(4, 5), 2.5)], total_m3: 1280.0, moved_m3: 7.0 };
        a.world_mut().spawn((site(1), footprint(3), hurt.clone(), works.clone()));
        a.add_systems(Update, write_destruction_overlay_on_save_flush);
        a.update();

        let mut b = App::new();
        b.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        b.init_resource::<DestructionOverlayHydrateState>();
        b.insert_resource(ConstructionSitesHydrateState {
            last_bundle_dir: Some(dir),
            hydrate_attempted: true,
            hydrated: true,
            pending_additions: Vec::new(),
        });
        let dam = b
            .world_mut()
            .spawn((site(1), footprint(3), DamBody { powerhouse: true, ..default() }))
            .id();
        b.add_systems(
            Update,
            (load_destruction_overlay_on_bundle_dir, hydrate_site_destruction_from_destruction_overlay)
                .chain(),
        );
        b.update();

        let body = b.world().get::<DamBody>(dam).expect("dam body");
        assert!((body.powerhouse_integrity_01 - 0.3).abs() < 1e-6);
        assert_eq!(body.powerhouse_causes, hurt.powerhouse_causes);
        assert_eq!(b.world().get::<DamWorks>(dam), Some(&works));
    }

    #[test]
    fn a_dam_row_saved_without_a_powerhouse_loads_it_intact() {
        let old = "(integrity_01: 0.4, damage_stage: 2, column_integrity: [1.0, 0.1])";
        let dam: SavedDamBody = ron::from_str(old).unwrap();
        assert_eq!(dam.powerhouse_integrity_01, 1.0);
        assert!(dam.powerhouse_causes.is_empty());
        assert_eq!((dam.integrity_01, dam.damage_stage), (0.4, 2));
    }

    #[test]
    fn ground_hydrate_is_idempotent_on_same_session_reload() {
        let dir = temp_bundle("idem");
        let mut app = App::new();
        app.init_resource::<WorldGenParams>();
        app.add_plugins(GroundDeformPlugin);
        app.insert_resource(dense(64, 64));
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir.clone() });
        app.init_resource::<DestructionOverlayHydrateState>();
        app.world_mut()
            .resource_mut::<GroundDeformQueue>()
            .push(GroundDeformOp::Bowl {
                centre_m: Vec2::new(10.5 * 16.0, 10.5 * 16.0),
                radius_m: 32.0,
                depth_m: 4.0,
            });
        app.add_systems(
            Update,
            (
                load_destruction_overlay_on_bundle_dir,
                hydrate_ground_delta_from_destruction_overlay.before(GroundDeformSet::Drain),
            )
                .chain(),
        );
        app.update();
        app.update();
        let live = app.world().resource::<GroundDeltaBook>().delta_m.clone();
        let snap = DestructionOverlaySnapshot {
            schema_version: DESTRUCTION_OVERLAY_SCHEMA_V2,
            craters: SavedBlastCraters::default(),
            ground: capture_ground_delta(app.world().resource::<GroundDeltaBook>()),
            mask: SavedDestructionMask::default(),
            sites: Vec::new(),
            ruins: Vec::new(),
            clearings: Vec::new(),
        };
        write_destruction_overlay_ron(dir.join(DESTRUCTION_OVERLAY_REL_PATH), &snap).unwrap();
        // Same-session reload: reset the latch, hydrate again onto the already-deformed ground.
        *app.world_mut().resource_mut::<DestructionOverlayHydrateState>() =
            DestructionOverlayHydrateState::default();
        for _ in 0..4 {
            app.update();
        }
        let after = &app.world().resource::<GroundDeltaBook>().delta_m;
        for (i, (got, want)) in after.iter().zip(&live).enumerate() {
            assert!((got - want).abs() < 1e-3, "delta[{i}] {got} != {want} (double-applied?)");
        }
    }

    fn ground_app() -> App {
        let mut app = App::new();
        app.init_resource::<WorldGenParams>();
        app.add_plugins(GroundDeformPlugin);
        app.insert_resource(dense(64, 64));
        app
    }

    fn push_ground(app: &mut App, op: GroundDeformOp) {
        app.world_mut().resource_mut::<GroundDeformQueue>().push(op);
        app.update();
    }

    /// Fill, loose cover on fill, a hole, plain fill: one tile each on row 10.
    fn mixed_ground_app() -> App {
        let mut app = ground_app();
        app.update();
        let at = |x| IVec2::new(x, 10);
        push_ground(&mut app, GroundDeformOp::Grade { cells: vec![(at(10), 4.0), (at(11), 2.0), (at(12), -3.0)] });
        push_ground(&mut app, GroundDeformOp::Loose { cells: vec![(at(10), 1.5)] });
        app
    }

    fn save_ground(app: &App, dir: &std::path::Path) {
        let snap = DestructionOverlaySnapshot {
            schema_version: DESTRUCTION_OVERLAY_SCHEMA_V2,
            craters: SavedBlastCraters::default(),
            ground: capture_ground_delta(app.world().resource::<GroundDeltaBook>()),
            mask: SavedDestructionMask::default(),
            sites: Vec::new(),
            ruins: Vec::new(),
            clearings: Vec::new(),
        };
        write_destruction_overlay_ron(dir.join(DESTRUCTION_OVERLAY_REL_PATH), &snap).unwrap();
    }

    fn add_ground_hydrate(app: &mut App, dir: std::path::PathBuf) {
        app.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir });
        app.init_resource::<DestructionOverlayHydrateState>();
        app.add_systems(
            Update,
            (
                load_destruction_overlay_on_bundle_dir,
                hydrate_ground_delta_from_destruction_overlay.before(GroundDeformSet::Drain),
            )
                .chain(),
        );
    }

    fn assert_split(app: &App, x: i32, delta: f32, compacted: f32) {
        let b = app.world().resource::<GroundDeltaBook>();
        assert!((b.delta_at(x, 10) - delta).abs() < 1e-3, "delta at {x}: {} != {delta}", b.delta_at(x, 10));
        assert!(
            (b.compacted_at(x, 10) - compacted).abs() < 1e-3,
            "compacted at {x}: {} != {compacted}",
            b.compacted_at(x, 10)
        );
    }

    #[test]
    fn mixed_column_and_hole_reload_with_their_split() {
        let dir = temp_bundle("mixed");
        save_ground(&mixed_ground_app(), &dir);
        let mut b = ground_app();
        add_ground_hydrate(&mut b, dir);
        for _ in 0..5 {
            b.update();
        }
        assert_split(&b, 10, 5.5, 4.0);
        assert_split(&b, 12, -3.0, 0.0);
    }

    #[test]
    fn engineered_fill_reloads_engineered() {
        let dir = temp_bundle("engineered");
        save_ground(&mixed_ground_app(), &dir);
        let mut b = ground_app();
        add_ground_hydrate(&mut b, dir);
        for _ in 0..5 {
            b.update();
        }
        assert_split(&b, 11, 2.0, 2.0);
        assert_eq!(b.world().resource::<GroundDeltaBook>().debris_at(11, 10), 0.0);
    }

    #[test]
    fn same_session_reload_corrects_a_wrong_split_at_matching_height() {
        let dir = temp_bundle("resplit");
        let mut app = mixed_ground_app();
        save_ground(&app, &dir);
        // Same heights, wrong split, plus a stale heap the save does not have.
        {
            let mut book = app.world_mut().resource_mut::<GroundDeltaBook>();
            book.compacted_m[10 * 64 + 10] = 0.0;
            book.compacted_m[10 * 64 + 11] = 0.5;
        }
        push_ground(&mut app, GroundDeformOp::Loose { cells: vec![(IVec2::new(20, 10), 1.0)] });
        let before = app.world().resource::<GroundDeltaBook>().revision;
        let elevation = app.world().resource::<WorldGenDenseTerrainCache>().elevation[10 * 64 + 10];
        add_ground_hydrate(&mut app, dir);
        for _ in 0..3 {
            app.update();
        }
        assert_split(&app, 10, 5.5, 4.0);
        assert_split(&app, 11, 2.0, 2.0);
        assert_split(&app, 12, -3.0, 0.0);
        assert_split(&app, 20, 0.0, 0.0);
        assert_eq!(app.world().resource::<WorldGenDenseTerrainCache>().elevation[10 * 64 + 10], elevation);
        let restored = app.world().resource::<GroundDeltaBook>().revision;
        assert!(restored > before, "a split change bumps the revision");
        // Restoring again changes nothing.
        *app.world_mut().resource_mut::<DestructionOverlayHydrateState>() =
            DestructionOverlayHydrateState::default();
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(app.world().resource::<GroundDeltaBook>().revision, restored);
    }

    /// WATER-LAB: a loose heap must still be loose after a reload into a fresh world.
    #[test]
    fn loose_rubble_stays_loose_after_reload() {
        let dir = temp_bundle("loose");
        let mut a = ground_app();
        a.update();
        a.world_mut().resource_mut::<GroundDeformQueue>().push(GroundDeformOp::Loose {
            cells: vec![(IVec2::new(10, 10), 3.0)],
        });
        a.update();
        let before = a.world().resource::<GroundDeltaBook>();
        assert!((before.loose_at(10, 10) - 3.0).abs() < 1e-3);
        assert_eq!(before.compacted_at(10, 10), 0.0);
        let snap = DestructionOverlaySnapshot {
            schema_version: DESTRUCTION_OVERLAY_SCHEMA_V2,
            craters: SavedBlastCraters::default(),
            ground: capture_ground_delta(before),
            mask: SavedDestructionMask::default(),
            sites: Vec::new(),
            ruins: Vec::new(),
            clearings: Vec::new(),
        };
        write_destruction_overlay_ron(dir.join(DESTRUCTION_OVERLAY_REL_PATH), &snap).unwrap();

        let mut b = ground_app();
        b.insert_resource(crate::io::save::WorldSaveBundleSettings { bundle_dir: dir });
        b.init_resource::<DestructionOverlayHydrateState>();
        b.add_systems(
            Update,
            (
                load_destruction_overlay_on_bundle_dir,
                hydrate_ground_delta_from_destruction_overlay.before(GroundDeformSet::Drain),
            )
                .chain(),
        );
        for _ in 0..5 {
            b.update();
        }
        let after = b.world().resource::<GroundDeltaBook>();
        assert!((after.delta_at(10, 10) - 3.0).abs() < 1e-3, "height restored");
        assert!((after.loose_at(10, 10) - 3.0).abs() < 1e-3, "loose {}", after.loose_at(10, 10));
    }
}
