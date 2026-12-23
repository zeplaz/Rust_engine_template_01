//! DF-9 — flood → logistics block book + site readiness requests (water publishes only).

use std::collections::HashSet;

use bevy::prelude::*;
use rayon::prelude::*;

use crate::economy::logistics::types::{BlockFlipLog, LogisticsRouteDirtyTiles};
use crate::systems::transport::TransportEdgeDirectory;

use super::surface_water::SurfaceWaterField;

/// Depth (m) at which roads/rail become impassable.
pub const FLOOD_ROUTE_DEPTH_M: f32 = 0.5;
/// Depth-averaged speed proxy (m/s) that also blocks routes.
pub const FLOOD_ROUTE_SPEED_MPS: f32 = 2.0;

/// Water-domain publish: tile keys (`t{x}_{z}`) impassable due to flood.
#[derive(Resource, Clone, Debug, Default)]
pub struct FloodRouteBlockBook {
    pub blocked: HashSet<String>,
    pub revision: u64,
    /// Recent flips (the reservoir and river edges flip tiles on most solver steps). Cleared on a
    /// full reset, so callers re-plan everything.
    pub flips: BlockFlipLog,
}

impl FloodRouteBlockBook {
    /// Tiles newly blocked since `since`, and whether any reopened; `None` when `since` is older
    /// than the kept flips (re-plan everything).
    #[must_use]
    pub fn flips_since(&self, since: u64) -> Option<(Vec<IVec2>, bool)> {
        self.flips.since(self.revision, since)
    }

    fn record_flip(&mut self, closed: Vec<IVec2>, opened: bool) {
        self.revision = self.revision.wrapping_add(1);
        self.flips.push(self.revision, closed, opened);
    }

    fn reset_flips(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.flips.clear();
    }

    #[must_use]
    pub fn blocks_key(&self, key: &str) -> bool {
        self.blocked.contains(key)
    }

    #[must_use]
    pub fn blocks_tile(&self, x: i32, z: i32) -> bool {
        self.blocked.contains(&format!("t{x}_{z}"))
    }
}

/// Water-domain publish: max flood depth under world tiles (site owner applies readiness).
#[derive(Resource, Clone, Debug, Default)]
pub struct FloodSiteReadinessBook {
    /// Published depth per tile of the water field (m, 0 = dry), row by row.
    depth: Vec<f32>,
    origin: IVec2,
    width: u32,
    /// Tiles with any depth.
    wet: u32,
    pub revision: u64,
}

impl FloodSiteReadinessBook {
    /// No tile is under water.
    #[must_use]
    pub fn is_dry(&self) -> bool {
        self.wet == 0
    }

    /// Flood depth on tile `(x, z)` (m, 0 = dry or off the map).
    #[must_use]
    pub fn depth_at(&self, x: i32, z: i32) -> f32 {
        let (lx, lz) = (x - self.origin.x, z - self.origin.y);
        if lx < 0 || lz < 0 || lx >= self.width as i32 {
            return 0.0;
        }
        self.depth.get(lz as usize * self.width as usize + lx as usize).copied().unwrap_or(0.0)
    }

    /// An all-dry book over `width` x `height` tiles from `origin`.
    #[must_use]
    pub fn dry(origin: IVec2, width: u32, height: u32) -> Self {
        Self { depth: vec![0.0; width as usize * height as usize], origin, width, ..Default::default() }
    }

    /// Set the depth of the tile at index `i` (row by row).
    pub fn set(&mut self, i: usize, depth_m: f32) {
        let Some(d) = self.depth.get_mut(i) else { return };
        match (*d > 0.0, depth_m > 0.0) {
            (false, true) => self.wet += 1,
            (true, false) => self.wet -= 1,
            _ => {}
        }
        *d = depth_m;
    }

    #[must_use]
    pub fn max_depth_on_tiles(&self, tiles: &[(i32, i32)]) -> f32 {
        tiles
            .iter()
            .map(|t| self.depth_at(t.0, t.1))
            .fold(0.0_f32, f32::max)
    }
}

#[must_use]
pub fn tile_flood_impassable(depth_m: f32, speed_mps: f32) -> bool {
    depth_m >= FLOOD_ROUTE_DEPTH_M || speed_mps >= FLOOD_ROUTE_SPEED_MPS
}

/// Clear-again fraction of the block thresholds: a blocked cell reopens only once depth and speed
/// both fall below this share of [`FLOOD_ROUTE_DEPTH_M`] / [`FLOOD_ROUTE_SPEED_MPS`].
pub const FLOOD_ROUTE_REOPEN_FRAC: f32 = 0.75;

/// Block state with hysteresis. River-edge cells whose speed jitters around the threshold flipped
/// every solver step; each flip bumps [`FloodRouteBlockBook::revision`], which re-plans every
/// truck leg on the map.
#[must_use]
pub fn tile_flood_blocked_next(was_blocked: bool, depth_m: f32, speed_mps: f32) -> bool {
    if was_blocked {
        depth_m >= FLOOD_ROUTE_DEPTH_M * FLOOD_ROUTE_REOPEN_FRAC
            || speed_mps >= FLOOD_ROUTE_SPEED_MPS * FLOOD_ROUTE_REOPEN_FRAC
    } else {
        tile_flood_impassable(depth_m, speed_mps)
    }
}

/// Depth-averaged speed proxy from cell flux and depth (m/s).
#[must_use]
pub fn cell_speed_mps(qx_m3s: f32, qy_m3s: f32, depth_m: f32, dx_m: f32) -> f32 {
    let h = depth_m.max(1e-3);
    let q = qx_m3s.abs().max(qy_m3s.abs());
    // q is m³/s across a face ≈ (speed · depth · dx); invert with tile width.
    (q / (h * dx_m.max(1.0))).clamp(0.0, 50.0)
}

/// What the publisher already put in the books, per cell, so a step only touches the cells of the
/// tiles the solver moved water in. System-local state: the books stay plain published data.
#[derive(Default)]
pub struct FloodPublishTrack {
    shape: (i32, i32, u32, u32),
    /// Depth published into [`FloodSiteReadinessBook`] per cell (0 = no entry).
    depth: Vec<f32>,
    /// Cell currently in [`FloodRouteBlockBook`].
    blocked: Vec<bool>,
    /// Published cells per activity tile; tiles with any stay candidates until they drain.
    live_cells: Vec<u32>,
    live_tiles: Vec<u32>,
    /// Scratch: tile already queued this run.
    queued: Vec<bool>,
    candidates: Vec<u32>,
}

impl FloodPublishTrack {
    fn reset_for(&mut self, field: &SurfaceWaterField) {
        let n = field.cell_count();
        let nt = field.water_tile_count();
        self.shape = (field.origin_x, field.origin_z, field.width, field.height);
        self.depth = vec![0.0; n];
        self.blocked = vec![false; n];
        self.live_cells = vec![0; nt];
        self.live_tiles.clear();
        self.queued = vec![false; nt];
        self.candidates.clear();
    }

    fn matches(&self, field: &SurfaceWaterField) -> bool {
        self.shape == (field.origin_x, field.origin_z, field.width, field.height)
            && self.depth.len() == field.cell_count()
            && self.live_cells.len() == field.water_tile_count()
    }

    fn queue(&mut self, t: u32) {
        if let Some(q) = self.queued.get_mut(t as usize) {
            if !*q {
                *q = true;
                self.candidates.push(t);
            }
        }
    }
}

/// One cell whose published state moves.
struct FloodCellChange {
    tile: u32,
    cell: usize,
    depth: Option<f32>,
    blocked: Option<bool>,
}

/// Published depth follows the water in steps of this (m), and at once when a cell floods or dries.
const PUBLISHED_DEPTH_STEP_M: f32 = 0.01;

fn depth_worth_publishing(published: f32, now: f32) -> bool {
    (now - published).abs() >= PUBLISHED_DEPTH_STEP_M || (now > 0.0) != (published > 0.0)
}

fn tile_key(wx: i32, wz: i32) -> String {
    format!("t{wx}_{wz}")
}

/// Publish flood block + readiness books from [`SurfaceWaterField`]. Incremental: only the tiles the
/// last solver step touched (plus tiles that still hold published cells, so a drained tile
/// clears) are rescanned; String keys are built only when a cell flips. Dirties logistics tiles
/// on change.
pub fn publish_flood_consequences_system(
    field: Option<Res<SurfaceWaterField>>,
    mut blocks: ResMut<FloodRouteBlockBook>,
    mut readiness: ResMut<FloodSiteReadinessBook>,
    mut dirty: Option<ResMut<LogisticsRouteDirtyTiles>>,
    directory: Option<Res<TransportEdgeDirectory>>,
    mut track: Local<FloodPublishTrack>,
) {
    // No water moved since the last run: the books stand.
    if field.as_ref().is_some_and(|f| f.wired && !f.is_changed() && track.matches(f)) {
        return;
    }
    let Some(field) = field.filter(|f| f.wired) else {
        if !blocks.blocked.is_empty() || !readiness.is_dry() {
            if let Some(ref mut dirty) = dirty {
                for key in blocks.blocked.drain() {
                    dirty.keys.insert(key);
                }
            } else {
                blocks.blocked.clear();
            }
            *readiness = FloodSiteReadinessBook { revision: readiness.revision.wrapping_add(1), ..Default::default() };
            blocks.reset_flips();
        }
        *track = FloodPublishTrack::default();
        return;
    };

    // Candidate tiles: everything on the first run / a new field shape, else the tiles the solver
    // stepped last plus the tiles still holding published cells.
    if !track.matches(&field) {
        if !blocks.blocked.is_empty() || !readiness.is_dry() {
            if let Some(ref mut dirty) = dirty {
                dirty.keys.extend(blocks.blocked.iter().cloned());
            }
            blocks.blocked.clear();
            blocks.reset_flips();
        }
        *readiness = FloodSiteReadinessBook {
            revision: readiness.revision.wrapping_add(1),
            ..FloodSiteReadinessBook::dry(IVec2::new(field.origin_x, field.origin_z), field.width, field.height)
        };
        track.reset_for(&field);
        for t in 0..field.water_tile_count() as u32 {
            track.queue(t);
        }
    } else {
        for &t in field.stepped_water_tiles() {
            track.queue(t);
        }
        for k in 0..track.live_tiles.len() {
            let t = track.live_tiles[k];
            track.queue(t);
        }
    }

    let dx = field.dx_m.max(1.0);
    let w = field.width as usize;
    let mut flipped: Vec<(i32, i32, bool)> = Vec::new();
    let candidates = std::mem::take(&mut track.candidates);
    for &t in &candidates {
        track.queued[t as usize] = false;
    }
    // The scan reads on all cores and lists what changed, in tile order; the books are written after.
    let (seen, field) = (&*track, &*field);
    let changes: Vec<FloodCellChange> = candidates
        .par_iter()
        .with_min_len(32)
        .flat_map_iter(|&t| {
            let (x0, z0, x1, z1) = field.water_tile_rect(t as usize);
            (z0..z1).flat_map(move |lz| (x0..x1).map(move |lx| lz * w + lx)).filter_map(move |i| {
                let d = field.depth_m.get(i).copied().unwrap_or(0.0);
                let (mut want_depth, mut want_block) = (0.0_f32, false);
                if d >= FLOOD_ROUTE_DEPTH_M * 0.25 {
                    if d > 0.05 {
                        want_depth = d;
                    }
                    let qx = field.qx_m3s.get(i).copied().unwrap_or(0.0);
                    let qy = field.qy_m3s.get(i).copied().unwrap_or(0.0);
                    want_block = tile_flood_blocked_next(seen.blocked[i], d, cell_speed_mps(qx, qy, d, dx));
                }
                let depth = depth_worth_publishing(seen.depth[i], want_depth).then_some(want_depth);
                let blocked = (want_block != seen.blocked[i]).then_some(want_block);
                (depth.is_some() || blocked.is_some()).then_some(FloodCellChange { tile: t, cell: i, depth, blocked })
            })
        })
        .collect();
    let depth_changed = changes.iter().any(|c| c.depth.is_some());
    for c in changes {
        if let Some(depth) = c.depth {
            match (track.depth[c.cell] > 0.0, depth > 0.0) {
                (false, true) => track.live_cells[c.tile as usize] += 1,
                (true, false) => track.live_cells[c.tile as usize] -= 1,
                _ => {}
            }
            track.depth[c.cell] = depth;
            readiness.set(c.cell, depth);
        }
        if let Some(blocked) = c.blocked {
            let (wx, wz) = (field.origin_x + (c.cell % w) as i32, field.origin_z + (c.cell / w) as i32);
            track.blocked[c.cell] = blocked;
            if blocked {
                blocks.blocked.insert(tile_key(wx, wz));
            } else {
                blocks.blocked.remove(&tile_key(wx, wz));
            }
            flipped.push((wx, wz, blocked));
        }
    }
    track.candidates = candidates;
    track.candidates.clear();
    // A tile stays a candidate while it still publishes depth (a drained tile clears next step).
    track.live_tiles.clear();
    for t in 0..track.live_cells.len() {
        if track.live_cells[t] > 0 {
            track.live_tiles.push(t as u32);
        }
    }

    if depth_changed {
        readiness.revision = readiness.revision.wrapping_add(1);
    }
    if flipped.is_empty() {
        return;
    }
    let closed: Vec<IVec2> = flipped.iter().filter(|f| f.2).map(|f| IVec2::new(f.0, f.1)).collect();
    let opened = flipped.iter().any(|f| !f.2);
    blocks.record_flip(closed, opened);
    if let Some(ref mut dirty) = dirty {
        let changed: HashSet<String> = flipped.iter().map(|(x, z, _)| tile_key(*x, *z)).collect();
        dirty.keys.extend(changed.iter().cloned());
        // Also the far endpoints of edges that touch a changed tile (directory keys).
        if let Some(dir) = directory.as_ref() {
            for meta in dir.by_edge.values() {
                if changed.contains(&meta.head_key) || changed.contains(&meta.tail_key) {
                    dirty.keys.insert(meta.head_key.clone());
                    dirty.keys.insert(meta.tail_key.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flooded_road_blocks_route_thresholds() {
        assert!(!tile_flood_impassable(0.2, 0.5));
        assert!(tile_flood_impassable(0.5, 0.0));
        assert!(tile_flood_impassable(0.1, 2.0));
        let mut book = FloodRouteBlockBook::default();
        book.blocked.insert("t3_7".into());
        assert!(book.blocks_tile(3, 7));
        assert!(!book.blocks_tile(4, 7));
    }

    fn flood_app(field: SurfaceWaterField) -> App {
        use crate::systems::transport::{TransportEdgeId, TransportEdgeMeta};
        let mut dir = TransportEdgeDirectory::default();
        dir.by_edge.insert(
            TransportEdgeId(1),
            TransportEdgeMeta {
                profile: "default_road".into(),
                head_key: "t4_3".into(),
                tail_key: "t5_3".into(),
                ..Default::default()
            },
        );
        let mut app = App::new();
        app.insert_resource(field)
            .insert_resource(dir)
            .init_resource::<FloodRouteBlockBook>()
            .init_resource::<FloodSiteReadinessBook>()
            .init_resource::<LogisticsRouteDirtyTiles>()
            .add_systems(Update, publish_flood_consequences_system);
        app
    }

    fn road_blocked(app: &App) -> bool {
        use crate::systems::transport::TransportEdgeId;
        crate::economy::logistics::routes::flood_blocks_route_edge(
            app.world().get_resource::<FloodRouteBlockBook>(),
            app.world().get_resource::<TransportEdgeDirectory>(),
            TransportEdgeId(1),
        )
    }

    /// A static river is in the one field now: where it is deep it blocks the road that fords it,
    /// and when it dries the block lifts. Only changed tiles are dirtied (incremental).
    #[test]
    fn static_river_cell_in_field_blocks_the_road_until_dry() {
        let stamp = super::super::WorldStaticWaterDepth {
            width: 32,
            height: 32,
            depth_m: (0..32 * 32).map(|i| if i % 32 == 5 { 2.5 } else { 0.0 }).collect(),
            stamp: 0,
        };
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 32, 32, vec![0.0; 32 * 32], 0.0);
        assert!(field.seed_from_static_depth(&stamp) > 0);
        let mut app = flood_app(field);
        app.update();
        assert!(road_blocked(&app), "road onto the river cell t5_3 is blocked");
        assert!(app.world().resource::<FloodRouteBlockBook>().blocks_tile(5, 3));
        assert!(!app.world().resource::<FloodRouteBlockBook>().blocks_tile(4, 3), "dry bank open");
        assert!(app.world().resource::<LogisticsRouteDirtyTiles>().keys.contains("t5_3"));

        // Nothing moved: no new dirtying, same blocks.
        app.world_mut().resource_mut::<LogisticsRouteDirtyTiles>().keys.clear();
        let rev = app.world().resource::<FloodRouteBlockBook>().revision;
        app.update();
        assert!(app.world().resource::<LogisticsRouteDirtyTiles>().keys.is_empty());
        assert_eq!(app.world().resource::<FloodRouteBlockBook>().revision, rev);

        // The river dries: the cell leaves the book even though no solver step listed its tile.
        app.world_mut().resource_mut::<SurfaceWaterField>().depth_m.fill(0.0);
        app.update();
        assert!(!road_blocked(&app));
        assert!(app.world().resource::<FloodRouteBlockBook>().blocked.is_empty());
        assert!(app.world().resource::<FloodSiteReadinessBook>().is_dry());
    }

    /// Depth under the block threshold is readiness data only; fast shallow water still blocks.
    #[test]
    fn shallow_slow_water_does_not_block_but_is_published_as_depth() {
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 16, 16, vec![0.0; 256], 0.0);
        let i = field.idx(3, 3);
        field.depth_m[i] = 0.2;
        let mut app = flood_app(field);
        app.update();
        assert!(app.world().resource::<FloodRouteBlockBook>().blocked.is_empty());
        let book = app.world().resource::<FloodSiteReadinessBook>();
        assert_eq!((book.depth_at(3, 3), book.depth_at(4, 3), book.depth_at(-1, 3)), (0.2, 0.0, 0.0));
        assert!(!book.is_dry());
    }

    #[test]
    fn published_depth_ignores_ripples_but_not_flooding_or_drying() {
        assert!(!depth_worth_publishing(1.0, 1.005) && depth_worth_publishing(1.0, 1.02));
        assert!(depth_worth_publishing(0.0, 0.001) && depth_worth_publishing(0.001, 0.0));
        assert!(!depth_worth_publishing(0.0, 0.0));
    }

    #[test]
    fn flood_block_has_hysteresis() {
        let s = FLOOD_ROUTE_SPEED_MPS;
        assert!(!tile_flood_blocked_next(false, 0.2, s * 0.9), "under the threshold stays open");
        assert!(tile_flood_blocked_next(false, 0.2, s * 1.05), "over it blocks");
        assert!(tile_flood_blocked_next(true, 0.2, s * 0.9), "jitter just under keeps it blocked");
        assert!(!tile_flood_blocked_next(true, 0.2, s * 0.5), "well under reopens");
        assert!(tile_flood_blocked_next(true, FLOOD_ROUTE_DEPTH_M * 0.8, 0.0), "deep enough stays blocked");
    }


    #[test]
    fn flips_since_reports_new_blocks_and_openings_within_the_kept_window() {
        let mut b = FloodRouteBlockBook::default();
        b.record_flip(vec![IVec2::new(1, 1)], false);
        b.record_flip(vec![IVec2::new(2, 2)], true);
        let r = b.revision;
        assert_eq!(b.flips_since(r), Some((vec![], false)));
        assert_eq!(b.flips_since(r - 1), Some((vec![IVec2::new(2, 2)], true)));
        assert_eq!(b.flips_since(r - 2), Some((vec![IVec2::new(1, 1), IVec2::new(2, 2)], true)));
        for _ in 0..BlockFlipLog::KEPT {
            b.record_flip(vec![], false);
        }
        assert_eq!(b.flips_since(r - 2), None, "older than the kept flips");
        b.reset_flips();
        assert_eq!(b.flips_since(r + 1), None, "a reset forgets the flips");
    }

}
