//! Emergent **frontline** metrics from control-field competition (not a placed object).
//!
//! Two layers, one writer ([`derive_frontline_from_control_system`]):
//! - **Chunk layer** (every frame, legacy contract): `contested_chunks`, `stability`, `flux` — slots 0/1.
//! - **Cell layer** (PLAN-FRONT-COMBAT-v1 FC-1, when [`FrontBalance`] is present): per hostile pair
//!   front cells + oriented boundary polylines from [`crate::combat::derive_fronts`].

use bevy::prelude::*;

use crate::combat::{CellOwnership, ControlGrid, FrontBalance, FrontDeriveCache, FrontSegment, Hostility};
use crate::strategic::relations::{hostility_from_relations, FactionRelationBook};
use crate::strategic::ChunkStrategicOverlay;
use crate::systems::sim_control::SimTick;

/// Derived tactical contour: contested chunks where two faction slots both hold meaningful control.
#[derive(Resource, Clone, Debug, Default)]
pub struct FrontlineState {
    pub stability: f32,
    pub flux: f32,
    pub contested_chunks: Vec<IVec2>,
    /// Cell-level fronts per hostile pair (empty until the combat balance resource exists).
    pub segments: Vec<FrontSegment>,
    /// Soft territory ownership cells (presentation; empty until balance derivation runs).
    pub ownership: Vec<(IVec2, CellOwnership)>,
    /// Bumped whenever `segments` or `ownership` is recomputed.
    pub revision: u64,
    /// Sim tick of the last cell-level derivation.
    pub derived_at_tick: u64,
}

impl FrontlineState {
    /// All front tiles across segments (a tile facing two enemies appears twice).
    pub fn front_tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.segments.iter().flat_map(|s| s.cells.iter().map(|c| c.tile))
    }

    #[must_use]
    pub fn total_length_m(&self) -> f32 {
        self.segments.iter().map(|s| s.length_m).sum()
    }
}

/// Gather overlays into a sparse control grid (cells below `floor` dropped).
#[must_use]
#[cfg(test)]
pub fn control_grid_from_overlays<'a>(overlays: impl Iterator<Item = &'a ChunkStrategicOverlay>, floor: f32) -> ControlGrid {
    let mut grid = ControlGrid::default();
    for ov in overlays {
        let origin = IVec2::new(
            ov.chunk_coord.x.saturating_mul(ov.size.x as i32),
            ov.chunk_coord.y.saturating_mul(ov.size.y as i32),
        );
        grid.absorb_slab(origin, ov.size.x, &ov.faction_control, floor);
    }
    grid
}

#[derive(Default)]
pub struct FrontGridCache {
    grid: ControlGrid,
    dirty: std::collections::BTreeSet<(i32, i32)>,
    dirty_tiles: Vec<(i32, i32)>,
    derived: FrontDeriveCache,
    built: bool,
    floor: f32,
    layout: std::collections::HashMap<IVec2, UVec2>,
    contest_band: f32,
    hostility: Hostility,
}

fn mark_slab_tiles(out: &mut Vec<(i32, i32)>, origin: IVec2, size: UVec2) {
    for y in 0..size.y as i32 {
        for x in 0..size.x as i32 {
            out.push((origin.x + x, origin.y + y));
        }
    }
}

fn overlay_origin(ov: &ChunkStrategicOverlay) -> IVec2 {
    IVec2::new(
        ov.chunk_coord.x.saturating_mul(ov.size.x as i32),
        ov.chunk_coord.y.saturating_mul(ov.size.y as i32),
    )
}

/// Marks chunks where `faction_control[slot0]` and `faction_control[slot1]` are both significant and close;
/// on the balance cadence also derives cell-level fronts for every hostile pair.
pub fn derive_frontline_from_control_system(
    changes: Query<Ref<ChunkStrategicOverlay>>,
    mut front: ResMut<FrontlineState>,
    balance: Option<Res<FrontBalance>>,
    relations: Option<Res<FactionRelationBook>>,
    tick: Option<Res<SimTick>>,
    mut last_derive: Local<Option<u64>>,
    mut contested: Local<std::collections::BTreeSet<(i32, i32)>>,
    mut grid_cache: Local<FrontGridCache>,
) {
    // Contested chunks (z, x) are kept from frame to frame; only chunks written since are looked at.
    // Coordinate and size both define a slab's world extent. Replacing a chunk
    // between ticks can leave the count unchanged but orphan its old tiles.
    let all = grid_cache.layout.len() != changes.iter().len()
        || changes.iter().any(|ov| {
            ov.is_changed() && grid_cache.layout.get(&ov.chunk_coord) != Some(&ov.size)
        });
    if all {
        // Keep the rebuild pending even if cell derivation is not due yet.
        grid_cache.built = false;
        grid_cache.layout.clear();
        grid_cache.dirty.clear();
        contested.clear();
    }
    const TIE_LOW: f32 = 0.25;
    const TIE_BAND: f32 = 0.3;

    for ov in changes.iter().filter(|o| all || o.is_changed()) {
        if all {
            grid_cache.layout.insert(ov.chunk_coord, ov.size);
        }
        let mut chunk_contested = false;
        let n = ov.len_cells();
        for ci in 0..n {
            let c0 = ov.faction_control[ci][0];
            let c1 = ov.faction_control[ci][1];
            if c0 > TIE_LOW && c1 > TIE_LOW && (c0 - c1).abs() < TIE_BAND {
                chunk_contested = true;
                break;
            }
        }
        let at = (ov.chunk_coord.y, ov.chunk_coord.x);
        if chunk_contested {
            contested.insert(at);
        } else {
            contested.remove(&at);
        }
        // Record the chunk now; compare its control slab only on the derive cadence.
        grid_cache.dirty.insert((ov.chunk_coord.x, ov.chunk_coord.y));
    }

    let k = contested.len() as f32;
    front.contested_chunks = contested.iter().map(|(y, x)| IVec2::new(*x, *y)).collect();
    front.flux = (k * 0.04).min(1.0);
    front.stability = (1.0 - k * 0.02).max(0.0);

    let Some(balance) = balance else {
        return;
    };
    let now = tick.map_or(0, |t| t.0);
    let due = match *last_derive {
        None => true,
        Some(prev) => now < prev || now - prev >= balance.front.derive_every_ticks,
    };
    if !due {
        return;
    }
    *last_derive = Some(now);
    let hostility = hostility_from_relations(relations.as_deref());
    let floor = balance.front.own_min;
    let rebuild = !grid_cache.built || grid_cache.floor != floor;
    let rules_changed = grid_cache.hostility != hostility || grid_cache.contest_band != balance.front.contest_band;
    grid_cache.dirty_tiles.clear();
    if rebuild {
        grid_cache.grid.clear();
        for ov in &changes {
            grid_cache
                .grid
                .absorb_slab(overlay_origin(&ov), ov.size.x, &ov.faction_control, floor);
        }
        grid_cache.dirty.clear();
    } else if !grid_cache.dirty.is_empty() || rules_changed {
        if !grid_cache.dirty.is_empty() {
            for ov in &changes {
                let key = (ov.chunk_coord.x, ov.chunk_coord.y);
                if !grid_cache.dirty.contains(&key) {
                    continue;
                }
                let origin = overlay_origin(&ov);
                if grid_cache.grid.slab_matches(origin, ov.size, &ov.faction_control, floor) {
                    continue;
                }
                grid_cache.grid.remove_slab(origin, ov.size);
                grid_cache.grid.absorb_slab(origin, ov.size.x, &ov.faction_control, floor);
                mark_slab_tiles(&mut grid_cache.dirty_tiles, origin, ov.size);
            }
            grid_cache.dirty.clear();
        }
    } else {
        return;
    }
    let force_full = rebuild || rules_changed;
    grid_cache.built = true;
    grid_cache.floor = floor;
    grid_cache.contest_band = balance.front.contest_band;
    grid_cache.hostility = hostility;
    {
        let FrontGridCache { grid, dirty_tiles, derived, .. } = &mut *grid_cache;
        let derived = derived.derive(
            grid,
            dirty_tiles,
            &hostility,
            floor,
            balance.front.contest_band,
            balance.tile_size_m(),
            force_full,
        );
        // Ownership is presentation (territory tint): publish control in visible steps, so the
        // relaxation's per-tick drift does not bump `revision` (and re-mesh the overlay) every derive.
        let mut ownership = derived.ownership.clone();
        for (_, o) in &mut ownership {
            o.owner_control = quantize_control(o.owner_control);
            if let Some((_, v)) = o.rival.as_mut() {
                *v = quantize_control(*v);
            }
        }
        if derived.segments != front.segments || ownership != front.ownership {
            front.segments = derived.segments.clone();
            front.ownership = ownership;
            front.revision = front.revision.wrapping_add(1);
        }
    }
    front.derived_at_tick = now;
}

/// Published control step for territory ownership (1/32: tint alpha moves < 0.6 % per step).
const OWNERSHIP_CONTROL_STEP: f32 = 1.0 / 32.0;

fn quantize_control(v: f32) -> f32 {
    (v / OWNERSHIP_CONTROL_STEP).round() * OWNERSHIP_CONTROL_STEP
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategic::relations::{
        hostility_from_relations, EngagementPosture, FactionRelationBook,
    };

    fn app_with_overlay(ov: ChunkStrategicOverlay, with_balance: bool) -> App {
        let mut app = App::new();
        app.init_resource::<FrontlineState>()
            .init_resource::<FactionRelationBook>()
            .add_systems(Update, derive_frontline_from_control_system);
        if with_balance {
            app.insert_resource(FrontBalance::default());
        }
        app.world_mut().spawn(ov);
        app
    }

    fn split_overlay() -> ChunkStrategicOverlay {
        let mut ov = ChunkStrategicOverlay::new(IVec2::new(1, 0), UVec2::new(4, 2));
        for ci in 0..8 {
            let x = ci % 4;
            ov.faction_control[ci][usize::from(x >= 2)] = 0.8;
        }
        ov
    }

    #[test]
    fn legacy_chunk_layer_unchanged_without_balance() {
        let mut app = app_with_overlay(split_overlay(), false);
        app.update();
        let f = app.world().resource::<FrontlineState>();
        assert!(f.contested_chunks.is_empty());
        assert!(f.segments.is_empty());
        assert_eq!(f.revision, 0);
    }

    #[test]
    fn cell_layer_derives_world_tile_front() {
        let mut app = app_with_overlay(split_overlay(), true);
        app.update();
        let grid = control_grid_from_overlays(std::iter::once(&split_overlay()), 0.0);
        assert!(!grid.is_empty());
        let f = app.world().resource::<FrontlineState>();
        assert_eq!(f.segments.len(), 1);
        assert_eq!(f.revision, 1);
        assert_eq!(f.ownership.len(), 8, "chunk slab ownership for territory tint");
        // Chunk (1,0) of width 4 ⇒ world x 4..8; boundary at x = 6.
        let p = &f.segments[0].polylines[0];
        assert_eq!(p.points, vec![IVec2::new(6, 0), IVec2::new(6, 2)]);
        assert!((f.total_length_m() - 2.0 * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY).abs() < 1e-4);
        // Same input → revision stays.
        app.update();
        assert_eq!(app.world().resource::<FrontlineState>().revision, 1);
    }

    #[test]
    fn replacing_a_chunk_between_derives_retires_its_extent_and_contested_key() {
        let mut old = split_overlay();
        old.faction_control[0][1] = 0.7;
        let mut app = app_with_overlay(old, true);
        app.insert_resource(SimTick(0));
        app.world_mut().resource_mut::<FrontBalance>().front.derive_every_ticks = 3;
        app.update();
        assert_eq!(app.world().resource::<FrontlineState>().contested_chunks, [IVec2::X]);

        let world = app.world_mut();
        let prior = world.query_filtered::<Entity, With<ChunkStrategicOverlay>>().single(world).unwrap();
        world.despawn(prior);
        let mut replacement = split_overlay();
        replacement.chunk_coord = IVec2::new(2, 0);
        world.spawn(replacement);
        world.resource_mut::<SimTick>().0 = 1;
        app.update();
        let front = app.world().resource::<FrontlineState>();
        assert!(front.contested_chunks.is_empty());
        assert_eq!(front.derived_at_tick, 0);

        app.world_mut().resource_mut::<SimTick>().0 = 3;
        app.update();
        let front = app.world().resource::<FrontlineState>();
        assert_eq!(front.ownership.len(), 8);
        assert!(front.ownership.iter().all(|(tile, _)| (8..12).contains(&tile.x)));
        assert_eq!(front.segments[0].polylines[0].points, [IVec2::new(10, 0), IVec2::new(10, 2)]);
    }

    #[test]
    fn changing_contest_band_reclassifies_clean_control_at_next_derive() {
        let mut ov = ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::ONE);
        ov.faction_control[0][0] = 0.6;
        ov.faction_control[0][1] = 0.4;
        let mut app = app_with_overlay(ov, true);
        app.insert_resource(SimTick(0));
        {
            let mut balance = app.world_mut().resource_mut::<FrontBalance>();
            balance.front.own_min = 0.25;
            balance.front.contest_band = 0.1;
            balance.front.derive_every_ticks = 2;
        }
        app.update();
        let front = app.world().resource::<FrontlineState>();
        assert!(!front.ownership[0].1.contested);
        let first = front.revision;
        app.world_mut().resource_mut::<FrontBalance>().front.contest_band = 0.3;
        app.world_mut().resource_mut::<SimTick>().0 = 2;
        app.update();
        let front = app.world().resource::<FrontlineState>();
        assert!(front.ownership[0].1.contested);
        assert_eq!(front.revision, first + 1);
    }

    #[test]
    fn relation_book_drives_hostility() {
        let mut book = FactionRelationBook::empty();
        assert!(hostility_from_relations(Some(&book)).is_empty());
        book.set_posture(2, 5, EngagementPosture::Contest);
        book.set_posture(5, 2, EngagementPosture::Contest);
        let h = hostility_from_relations(Some(&book));
        assert!(h.hostile(5, 2));
        assert!(!h.hostile(0, 1));
    }

    #[test]
    fn unchanged_control_skips_a_second_derive_until_relations_move() {
        let mut app = app_with_overlay(split_overlay(), true);
        app.insert_resource(SimTick(1));
        app.update();
        let first = app.world().resource::<FrontlineState>().revision;
        assert_eq!(first, 1);
        app.world_mut().resource_mut::<SimTick>().0 = 1 + FrontBalance::default().front.derive_every_ticks;
        app.update();
        assert_eq!(app.world().resource::<FrontlineState>().revision, first);
        {
            let mut book = app.world_mut().resource_mut::<FactionRelationBook>();
            book.set_posture(0, 1, crate::strategic::relations::EngagementPosture::Ignore);
            book.set_posture(1, 0, crate::strategic::relations::EngagementPosture::Ignore);
        }
        app.world_mut().resource_mut::<SimTick>().0 += FrontBalance::default().front.derive_every_ticks;
        app.update();
        let front = app.world().resource::<FrontlineState>();
        assert!(front.segments.is_empty(), "ending hostility must drop the front");
        assert_ne!(front.revision, first);
    }
}
