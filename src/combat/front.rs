//! **Cell-level front derivation** (PLAN-FRONT-COMBAT-v1 FC-1). Pure and deterministic.
//!
//! Input: per-tile faction control (the `ChunkStrategicOverlay.faction_control` slab, gathered into a
//! sparse [`ControlGrid`]) plus a [`Hostility`] matrix. Output: per hostile pair, the front cells
//! (contested cells + owned cells touching the enemy) and the ownership boundary as oriented
//! polylines in **tile-corner** coordinates, the lower slot always on the left of travel so a
//! renderer can put FLOT teeth on the right (toward the higher slot) without re-deriving sides.
//!
//! **TAC-02** (aig3 6.2.6 *Map Flooding*): [`flood_ownership_regions`] expands clear ownership
//! seeds across weak tiles before [`derive_fronts`] walks hostile contacts. Voronoi sites
//! (`terrain/voronoi`) remain optional seed sources; flood owns contiguous regions.
//! **TAC-09** (aig3 6.1.5 *Condensation*): [`condense_front_cells`] thins dense front
//! candidate sets to spaced representatives without changing boundary polylines.

use std::collections::{BTreeMap, HashMap, VecDeque};

use bevy::prelude::IVec2;

use crate::strategic::MAX_STRATEGIC_FACTION_SLOTS;

pub type SlotControl = [f32; MAX_STRATEGIC_FACTION_SLOTS];

/// Which slot pairs fight. Symmetric, irreflexive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hostility {
    mask: [u16; MAX_STRATEGIC_FACTION_SLOTS],
}

impl Hostility {
    #[must_use]
    pub fn from_fn(mut hostile: impl FnMut(u8, u8) -> bool) -> Self {
        let mut h = Self::default();
        for a in 0..MAX_STRATEGIC_FACTION_SLOTS as u8 {
            for b in (a + 1)..MAX_STRATEGIC_FACTION_SLOTS as u8 {
                if hostile(a, b) || hostile(b, a) {
                    h.set(a, b);
                }
            }
        }
        h
    }

    /// Explicit war pair for tests / seeded fronts (replaces deleted `legacy_pair`).
    #[must_use]
    pub fn pair(a: u8, b: u8) -> Self {
        let mut h = Self::default();
        h.set(a, b);
        h
    }

    pub fn set(&mut self, a: u8, b: u8) {
        let (a, b) = (a as usize, b as usize);
        if a == b || a >= MAX_STRATEGIC_FACTION_SLOTS || b >= MAX_STRATEGIC_FACTION_SLOTS {
            return;
        }
        self.mask[a] |= 1 << b;
        self.mask[b] |= 1 << a;
    }

    #[inline]
    #[must_use]
    pub fn hostile(&self, a: u8, b: u8) -> bool {
        let (a, b) = (a as usize, b as usize);
        a < MAX_STRATEGIC_FACTION_SLOTS && b < MAX_STRATEGIC_FACTION_SLOTS && self.mask[a] & (1 << b) != 0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.mask.iter().all(|m| *m == 0)
    }
}

/// Sparse tile → control. Only tiles where some slot reaches the ownership floor are kept.
#[derive(Clone, Debug, Default)]
pub struct ControlGrid {
    cells: HashMap<(i32, i32), SlotControl>,
}

impl ControlGrid {
    pub fn insert(&mut self, tile: IVec2, control: SlotControl) {
        self.cells.insert((tile.x, tile.y), control);
    }

    #[must_use]
    pub fn get(&self, tile: IVec2) -> Option<&SlotControl> {
        self.cells.get(&(tile.x, tile.y))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// True when this slab would absorb to the same floored cells already stored.
    #[must_use]
    pub fn slab_matches(&self, origin: IVec2, size: bevy::prelude::UVec2, slab: &[SlotControl], floor: f32) -> bool {
        let w = size.x.max(1) as usize;
        for y in 0..size.y as i32 {
            for x in 0..size.x as i32 {
                let tile = origin + IVec2::new(x, y);
                let ci = y as usize * w + x as usize;
                let Some(row) = slab.get(ci) else {
                    return false;
                };
                let keep = row.iter().any(|v| *v >= floor);
                match (keep, self.cells.get(&(tile.x, tile.y))) {
                    (false, None) => {}
                    (true, Some(stored)) if stored == row => {}
                    _ => return false,
                }
            }
        }
        true
    }

    pub fn clear(&mut self) {
        self.cells.clear();
    }

    /// Drop every cell of one chunk slab so a dirty chunk can be absorbed again.
    pub fn remove_slab(&mut self, origin: IVec2, size: bevy::prelude::UVec2) {
        for y in 0..size.y as i32 {
            for x in 0..size.x as i32 {
                self.cells.remove(&(origin.x + x, origin.y + y));
            }
        }
    }

    /// Gather one chunk slab (row-major cells, `size.x` wide) at `origin` tile, keeping cells ≥ `floor`.
    pub fn absorb_slab(&mut self, origin: IVec2, size_x: u32, slab: &[SlotControl], floor: f32) {
        let w = size_x.max(1) as usize;
        for (ci, row) in slab.iter().enumerate() {
            if row.iter().any(|v| *v >= floor) {
                let tile = origin + IVec2::new((ci % w) as i32, (ci / w) as i32);
                self.insert(tile, *row);
            }
        }
    }
}

/// Ownership read of one tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellOwnership {
    pub owner: u8,
    pub owner_control: f32,
    /// Strongest slot hostile to `owner` that also clears the floor.
    pub rival: Option<(u8, f32)>,
    pub contested: bool,
}

/// Owner = strongest slot (ties → lower slot) at or above `own_min`.
#[must_use]
pub fn classify_cell(control: &SlotControl, hostility: &Hostility, own_min: f32, contest_band: f32) -> Option<CellOwnership> {
    let mut owner: Option<(u8, f32)> = None;
    for (slot, v) in control.iter().enumerate() {
        if *v >= own_min && owner.is_none_or(|(_, best)| *v > best) {
            owner = Some((slot as u8, *v));
        }
    }
    let (owner, owner_control) = owner?;
    let mut rival: Option<(u8, f32)> = None;
    for (slot, v) in control.iter().enumerate() {
        let slot = slot as u8;
        if slot != owner && *v >= own_min && hostility.hostile(owner, slot) && rival.is_none_or(|(_, best)| *v > best) {
            rival = Some((slot, *v));
        }
    }
    let contested = rival.is_some_and(|(_, rv)| owner_control - rv < contest_band);
    Some(CellOwnership { owner, owner_control, rival, contested })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrontCell {
    pub tile: IVec2,
    pub owner: u8,
    /// Hostile slot this cell faces (the other member of the segment pair).
    pub facing: u8,
    pub contested: bool,
    /// `owner_control − facing_control` (≥ 0 means owner leads).
    pub margin: f32,
}

/// Oriented boundary chain in tile-corner coordinates. `left_slot` is on the left of travel.
#[derive(Clone, Debug, PartialEq)]
pub struct FrontPolyline {
    pub points: Vec<IVec2>,
    pub left_slot: u8,
    pub right_slot: u8,
    pub closed: bool,
    /// Unit edges walked (before collinear compression).
    pub edge_count: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrontSegment {
    /// `(lower, higher)` hostile slots.
    pub pair: (u8, u8),
    /// Sorted by `(y, x)`.
    pub cells: Vec<FrontCell>,
    pub polylines: Vec<FrontPolyline>,
    pub contested_cells: u32,
    pub length_m: f32,
}


impl FrontSegment {
    /// TAC-09: AI/HUD candidate thinning; polylines stay full-resolution.
    #[must_use]
    pub fn condensed_cells(&self, min_spacing: i32) -> Vec<FrontCell> {
        condense_front_cells(&self.cells, min_spacing)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontDerivation {
    /// Sorted by pair.
    pub segments: Vec<FrontSegment>,
    /// Soft territory paint: every classified / flooded ownership cell, sorted by `(y, x)`.
    pub ownership: Vec<(IVec2, CellOwnership)>,
}

impl FrontDerivation {
    #[must_use]
    pub fn total_front_cells(&self) -> usize {
        self.segments.iter().map(|s| s.cells.len()).sum()
    }

    #[must_use]
    pub fn total_length_m(&self) -> f32 {
        self.segments.iter().map(|s| s.length_m).sum()
    }
}

const NEIGHBORS4: [IVec2; 4] = [IVec2::new(1, 0), IVec2::new(-1, 0), IVec2::new(0, 1), IVec2::new(0, -1)];

/// Directed unit edge with the cell at `tile` on its left, for the side toward `dir`.
fn boundary_edge(tile: IVec2, dir: IVec2) -> (IVec2, IVec2) {
    let (x, y) = (tile.x, tile.y);
    match (dir.x, dir.y) {
        (1, 0) => (IVec2::new(x + 1, y), IVec2::new(x + 1, y + 1)),
        (-1, 0) => (IVec2::new(x, y + 1), IVec2::new(x, y)),
        (0, 1) => (IVec2::new(x + 1, y + 1), IVec2::new(x, y + 1)),
        _ => (IVec2::new(x, y), IVec2::new(x + 1, y)),
    }
}

fn turn_rank(incoming: IVec2, candidate: IVec2) -> u8 {
    let left = IVec2::new(-incoming.y, incoming.x);
    if candidate == left {
        0
    } else if candidate == incoming {
        1
    } else {
        2
    }
}

fn compress_collinear(points: Vec<IVec2>) -> Vec<IVec2> {
    if points.len() <= 2 {
        return points;
    }
    let mut out = Vec::with_capacity(points.len());
    out.push(points[0]);
    for i in 1..points.len() - 1 {
        let a = points[i] - *out.last().unwrap();
        let b = points[i + 1] - points[i];
        if a.x * b.y - a.y * b.x != 0 {
            out.push(points[i]);
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// Chain directed unit edges into polylines. Deterministic: heads (no incoming edge) first in
/// sorted order, then remaining cycles; at forks prefer left turn, then straight, then right.
#[must_use]
pub fn chain_edges(mut edges: Vec<(IVec2, IVec2)>, left_slot: u8, right_slot: u8) -> Vec<FrontPolyline> {
    let key = |p: IVec2| (p.y, p.x);
    edges.sort_by_key(|(s, e)| (key(*s), key(*e)));
    edges.dedup();
    let mut out_edges: HashMap<IVec2, Vec<usize>> = HashMap::new();
    let mut in_deg: HashMap<IVec2, u32> = HashMap::new();
    for (i, (s, e)) in edges.iter().enumerate() {
        out_edges.entry(*s).or_default().push(i);
        *in_deg.entry(*e).or_default() += 1;
    }
    let mut used = vec![false; edges.len()];
    let mut lines = Vec::new();
    let walk = |start: usize, used: &mut Vec<bool>| -> FrontPolyline {
        let (s, e) = edges[start];
        used[start] = true;
        let mut pts = vec![s, e];
        let mut dir = e - s;
        let mut cur = e;
        let mut n = 1u32;
        loop {
            let Some(cands) = out_edges.get(&cur) else { break };
            let next = cands
                .iter()
                .copied()
                .filter(|i| !used[*i])
                .min_by_key(|i| turn_rank(dir, edges[*i].1 - edges[*i].0));
            let Some(i) = next else { break };
            used[i] = true;
            n += 1;
            dir = edges[i].1 - edges[i].0;
            cur = edges[i].1;
            pts.push(cur);
        }
        let closed = pts.len() > 2 && pts.first() == pts.last();
        FrontPolyline { points: compress_collinear(pts), left_slot, right_slot, closed, edge_count: n }
    };
    for i in 0..edges.len() {
        if !used[i] && in_deg.get(&edges[i].0).copied().unwrap_or(0) == 0 {
            lines.push(walk(i, &mut used));
        }
    }
    for i in 0..edges.len() {
        if !used[i] {
            lines.push(walk(i, &mut used));
        }
    }
    lines
}



/// TAC-09: thin dense front candidates to representatives ≥ `min_spacing` Chebyshev tiles apart.
/// Deterministic: walk cells already sorted by `(y, x)` (as produced by [`derive_fronts`]).
#[must_use]
pub fn condense_front_cells(cells: &[FrontCell], min_spacing: i32) -> Vec<FrontCell> {
    if min_spacing <= 1 || cells.len() <= 1 {
        return cells.to_vec();
    }
    let mut kept: Vec<FrontCell> = Vec::with_capacity(cells.len());
    for c in cells {
        let far = kept.iter().all(|k| {
            let dx = (c.tile.x - k.tile.x).abs();
            let dy = (c.tile.y - k.tile.y).abs();
            dx.max(dy) >= min_spacing
        });
        if far {
            kept.push(*c);
        }
    }
    kept
}

/// TAC-02: multi-source BFS ownership regions from clear (non-contested) seeds.
/// Weak tiles present in `grid` inherit the nearest clear owner's region. Contested cells and
/// clear rival owners block expansion. Deterministic: seeds sorted `(y, x)`, then FIFO.
#[must_use]
pub fn flood_ownership_regions(
    grid: &ControlGrid,
    hostility: &Hostility,
    own_min: f32,
    contest_band: f32,
) -> HashMap<(i32, i32), u8> {
    let mut classified = HashMap::with_capacity(grid.len());
    for (k, c) in &grid.cells {
        if let Some(o) = classify_cell(c, hostility, own_min, contest_band) {
            classified.insert(*k, o);
        }
    }
    flood_from_classified(grid, &classified)
}

fn flood_from_classified(
    grid: &ControlGrid,
    classified: &HashMap<(i32, i32), CellOwnership>,
) -> HashMap<(i32, i32), u8> {
    let mut region: HashMap<(i32, i32), u8> = HashMap::new();
    let mut queue: VecDeque<(i32, i32)> = VecDeque::new();
    let mut seeds: Vec<(i32, i32, u8)> = Vec::new();
    for (k, o) in classified {
        if !o.contested {
            seeds.push((k.0, k.1, o.owner));
        }
    }
    seeds.sort_by_key(|(x, y, _)| (*y, *x));
    for (x, y, owner) in seeds {
        let key = (x, y);
        if region.contains_key(&key) {
            continue;
        }
        region.insert(key, owner);
        queue.push_back(key);
    }
    while let Some(t) = queue.pop_front() {
        let owner = region[&t];
        for d in NEIGHBORS4 {
            let nt = (t.0 + d.x, t.1 + d.y);
            if !grid.cells.contains_key(&nt) || region.contains_key(&nt) {
                continue;
            }
            if let Some(o) = classified.get(&nt) {
                if o.contested || o.owner != owner {
                    continue;
                }
            }
            region.insert(nt, owner);
            queue.push_back(nt);
        }
    }
    region
}

fn same_class(a: &CellOwnership, b: &CellOwnership) -> bool {
    a.owner == b.owner && a.contested == b.contested && a.rival.map(|r| r.0) == b.rival.map(|r| r.0)
}

fn ownership_of(grid: &ControlGrid, tile: (i32, i32), classified: Option<&CellOwnership>, flooded: Option<u8>) -> Option<CellOwnership> {
    if let Some(o) = classified {
        return Some(*o);
    }
    let owner = flooded?;
    let control = grid.cells.get(&tile).map_or(0.0, |c| c[owner as usize]);
    Some(CellOwnership {
        owner,
        owner_control: control,
        rival: None,
        contested: false,
    })
}

fn refresh_cell_values(grid: &ControlGrid, tile: (i32, i32), owner: &mut CellOwnership, hostility: &Hostility, own_min: f32, contest_band: f32) {
    if let Some(control) = grid.cells.get(&tile) {
        if let Some(next) = classify_cell(control, hostility, own_min, contest_band) {
            *owner = next;
            return;
        }
        owner.owner_control = control[owner.owner as usize];
        owner.rival = None;
        owner.contested = false;
    }
}

/// Dense control window reused across front derivations.
#[derive(Clone, Debug, Default)]
struct DenseFront {
    min_x: i32,
    min_y: i32,
    width: usize,
    height: usize,
    present: Vec<bool>,
    control: Vec<SlotControl>,
    classified: Vec<Option<CellOwnership>>,
    region: Vec<Option<u8>>,
}

impl DenseFront {
    fn covers(&self, x: i32, y: i32) -> bool {
        x >= self.min_x
            && y >= self.min_y
            && x < self.min_x + self.width as i32
            && y < self.min_y + self.height as i32
    }

    fn index(&self, x: i32, y: i32) -> usize {
        (y - self.min_y) as usize * self.width + (x - self.min_x) as usize
    }

    fn rebuild(&mut self, grid: &ControlGrid, hostility: &Hostility, own_min: f32, contest_band: f32) -> bool {
        let Some((min_x, min_y, max_x, max_y)) = grid_bounds(grid) else {
            *self = Self::default();
            return true;
        };
        let width = (max_x - min_x + 1) as usize;
        let height = (max_y - min_y + 1) as usize;
        let span = width.saturating_mul(height);
        if span == 0 || span > 1_048_576 {
            return false;
        }
        self.min_x = min_x;
        self.min_y = min_y;
        self.width = width;
        self.height = height;
        self.present.clear();
        self.present.resize(span, false);
        self.control.clear();
        self.control.resize(span, [0.0; MAX_STRATEGIC_FACTION_SLOTS]);
        self.classified.clear();
        self.classified.resize(span, None);
        for (&(x, y), slot) in &grid.cells {
            let i = self.index(x, y);
            self.present[i] = true;
            self.control[i] = *slot;
            self.classified[i] = classify_cell(slot, hostility, own_min, contest_band);
        }
        self.flood();
        true
    }

    fn flood(&mut self) {
        self.region.clear();
        self.region.resize(self.present.len(), None);
        let mut queue = VecDeque::new();
        for y in self.min_y..self.min_y + self.height as i32 {
            for x in self.min_x..self.min_x + self.width as i32 {
                let i = self.index(x, y);
                if let Some(owner) = self.classified[i] {
                    if !owner.contested {
                        self.region[i] = Some(owner.owner);
                        queue.push_back((x, y));
                    }
                }
            }
        }
        while let Some((x, y)) = queue.pop_front() {
            let owner = self.region[self.index(x, y)].expect("queued cell has a region");
            for d in NEIGHBORS4 {
                let (nx, ny) = (x + d.x, y + d.y);
                if !self.covers(nx, ny) {
                    continue;
                }
                let ni = self.index(nx, ny);
                if !self.present[ni] || self.region[ni].is_some() {
                    continue;
                }
                if let Some(next) = self.classified[ni] {
                    if next.contested || next.owner != owner {
                        continue;
                    }
                }
                self.region[ni] = Some(owner);
                queue.push_back((nx, ny));
            }
        }
    }

    fn ownership_at(&self, x: i32, y: i32) -> Option<CellOwnership> {
        if !self.covers(x, y) {
            return None;
        }
        let i = self.index(x, y);
        if let Some(owner) = self.classified[i] {
            return Some(owner);
        }
        let slot = self.region[i]?;
        Some(CellOwnership {
            owner: slot,
            owner_control: self.control[i][slot as usize],
            rival: None,
            contested: false,
        })
    }
}

/// Last full front derivation, reused while ownership classes stay put.
#[derive(Clone, Debug, Default)]
pub struct FrontDeriveCache {
    ready: bool,
    hostility: Hostility,
    own_min: f32,
    contest_band: f32,
    tile_size_m: f32,
    owners: HashMap<(i32, i32), CellOwnership>,
    dense: DenseFront,
    derived: FrontDerivation,
}

impl FrontDeriveCache {
    /// Re-derive fronts. `dirty_tiles` are cells whose control changed since the last call.
    /// When those cells keep the same owner, contest flag and rival slot, margins and ownership
    /// control are refreshed and the boundary walk is skipped.
    pub fn derive(
        &mut self,
        grid: &ControlGrid,
        dirty_tiles: &[(i32, i32)],
        hostility: &Hostility,
        own_min: f32,
        contest_band: f32,
        tile_size_m: f32,
        force_full: bool,
    ) -> &FrontDerivation {
        let params_same = self.ready
            && self.hostility == *hostility
            && self.own_min == own_min
            && self.contest_band == contest_band
            && self.tile_size_m == tile_size_m;
        if !force_full && params_same && self.dense.width > 0 {
            let mut class_changed = false;
            let mut outside = false;
            for &tile in dirty_tiles {
                if !self.dense.covers(tile.0, tile.1) {
                    outside = grid.cells.contains_key(&tile);
                    if outside {
                        break;
                    }
                    continue;
                }
                let i = self.dense.index(tile.0, tile.1);
                let now = grid.cells.get(&tile).copied();
                let was_present = self.dense.present[i];
                let was_class = self.dense.classified[i];
                match now {
                    Some(slot) => {
                        self.dense.present[i] = true;
                        self.dense.control[i] = slot;
                        self.dense.classified[i] = classify_cell(&slot, hostility, own_min, contest_band);
                    }
                    None => {
                        self.dense.present[i] = false;
                        self.dense.control[i] = [0.0; MAX_STRATEGIC_FACTION_SLOTS];
                        self.dense.classified[i] = None;
                    }
                }
                let class_same = match (was_class, self.dense.classified[i]) {
                    (None, None) => true,
                    (Some(a), Some(b)) => same_class(&a, &b),
                    _ => false,
                };
                if was_present != self.dense.present[i] || !class_same {
                    class_changed = true;
                }
            }
            if !outside {
                if class_changed {
                    self.dense.flood();
                    let (derived, owners) = emit_dense(&self.dense, hostility, tile_size_m);
                    self.owners = owners;
                    self.derived = derived;
                } else {
                    self.refresh_dirty(grid, dirty_tiles, hostility, own_min, contest_band);
                }
                return &self.derived;
            }
        }
        let (derived, owners) = derive_fronts_owned(grid, hostility, own_min, contest_band, tile_size_m);
        self.ready = true;
        self.hostility = *hostility;
        self.own_min = own_min;
        self.contest_band = contest_band;
        self.tile_size_m = tile_size_m;
        let _ = self.dense.rebuild(grid, hostility, own_min, contest_band);
        self.owners = owners;
        self.derived = derived;
        &self.derived
    }

    fn refresh_dirty(
        &mut self,
        grid: &ControlGrid,
        dirty_tiles: &[(i32, i32)],
        hostility: &Hostility,
        own_min: f32,
        contest_band: f32,
    ) {
        let dirty: std::collections::HashSet<(i32, i32)> = dirty_tiles.iter().copied().collect();
        for &tile in &dirty {
            if let Some(owner) = self.owners.get_mut(&tile) {
                refresh_cell_values(grid, tile, owner, hostility, own_min, contest_band);
            }
        }
        for &tile in &dirty {
            let key = (tile.1, tile.0);
            if let Ok(i) = self.derived.ownership.binary_search_by_key(&key, |(t, _)| (t.y, t.x)) {
                if let Some(next) = self.owners.get(&tile) {
                    self.derived.ownership[i].1 = *next;
                }
            }
        }
        for segment in &mut self.derived.segments {
            for cell in &mut segment.cells {
                if !dirty.contains(&(cell.tile.x, cell.tile.y)) {
                    continue;
                }
                let owner_control = grid.cells.get(&(cell.tile.x, cell.tile.y)).map_or(0.0, |c| c[cell.owner as usize]);
                let facing = grid.cells.get(&(cell.tile.x, cell.tile.y)).map_or(0.0, |c| c[cell.facing as usize]);
                cell.margin = owner_control - facing;
            }
        }
    }
}

/// Derive fronts for every hostile pair present in `grid`.
#[must_use]
pub fn derive_fronts(grid: &ControlGrid, hostility: &Hostility, own_min: f32, contest_band: f32, tile_size_m: f32) -> FrontDerivation {
    derive_fronts_owned(grid, hostility, own_min, contest_band, tile_size_m).0
}

fn grid_bounds(grid: &ControlGrid) -> Option<(i32, i32, i32, i32)> {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for &(x, y) in grid.cells.keys() {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    (min_x <= max_x).then_some((min_x, min_y, max_x, max_y))
}

fn emit_dense(
    dense: &DenseFront,
    hostility: &Hostility,
    tile_size_m: f32,
) -> (FrontDerivation, HashMap<(i32, i32), CellOwnership>) {
    let mut owners = HashMap::new();
    let mut tiles = Vec::new();
    if dense.width == 0 {
        return (FrontDerivation::default(), owners);
    }
    for y in dense.min_y..dense.min_y + dense.height as i32 {
        for x in dense.min_x..dense.min_x + dense.width as i32 {
            if let Some(owner) = dense.ownership_at(x, y) {
                owners.insert((x, y), owner);
                tiles.push((x, y));
            }
        }
    }
    let mut cells_by_pair: BTreeMap<(u8, u8), BTreeMap<(i32, i32), FrontCell>> = BTreeMap::new();
    let mut edges_by_pair: BTreeMap<(u8, u8), Vec<(IVec2, IVec2)>> = BTreeMap::new();
    let pair_of = |a: u8, b: u8| if a < b { (a, b) } else { (b, a) };
    for t in &tiles {
        let o = owners[t];
        let tile = IVec2::new(t.0, t.1);
        if o.contested {
            let (rival, rv) = o.rival.expect("contested implies rival");
            cells_by_pair.entry(pair_of(o.owner, rival)).or_default().insert(
                (t.1, t.0),
                FrontCell { tile, owner: o.owner, facing: rival, contested: true, margin: o.owner_control - rv },
            );
        }
        for d in NEIGHBORS4 {
            let nt = (t.0 + d.x, t.1 + d.y);
            let Some(no) = owners.get(&nt) else { continue };
            if no.owner == o.owner || !hostility.hostile(o.owner, no.owner) {
                continue;
            }
            let pair = pair_of(o.owner, no.owner);
            let facing = if dense.covers(t.0, t.1) {
                let i = dense.index(t.0, t.1);
                if dense.present[i] { dense.control[i][no.owner as usize] } else { 0.0 }
            } else {
                0.0
            };
            cells_by_pair.entry(pair).or_default().entry((t.1, t.0)).or_insert(FrontCell {
                tile,
                owner: o.owner,
                facing: no.owner,
                contested: o.contested,
                margin: o.owner_control - facing,
            });
            if o.owner == pair.0 {
                edges_by_pair.entry(pair).or_default().push(boundary_edge(tile, d));
            }
        }
    }
    let mut segments = Vec::with_capacity(cells_by_pair.len());
    for (pair, cells) in cells_by_pair {
        let cells: Vec<FrontCell> = cells.into_values().collect();
        let contested_cells = cells.iter().filter(|c| c.contested).count() as u32;
        let polylines = chain_edges(edges_by_pair.remove(&pair).unwrap_or_default(), pair.0, pair.1);
        let edges: u32 = polylines.iter().map(|p| p.edge_count).sum();
        segments.push(FrontSegment {
            pair,
            cells,
            polylines,
            contested_cells,
            length_m: edges as f32 * tile_size_m,
        });
    }
    let ownership = tiles
        .iter()
        .map(|t| (IVec2::new(t.0, t.1), owners[t]))
        .collect();
    (FrontDerivation { segments, ownership }, owners)
}

fn derive_fronts_owned(
    grid: &ControlGrid,
    hostility: &Hostility,
    own_min: f32,
    contest_band: f32,
    tile_size_m: f32,
) -> (FrontDerivation, HashMap<(i32, i32), CellOwnership>) {
    let Some((min_x, min_y, max_x, max_y)) = grid_bounds(grid) else {
        return (FrontDerivation::default(), HashMap::new());
    };
    let width = (max_x - min_x + 1) as usize;
    let height = (max_y - min_y + 1) as usize;
    let span = width.saturating_mul(height);
    if span == 0 || span > 1_048_576 {
        return derive_fronts_sparse(grid, hostility, own_min, contest_band, tile_size_m);
    }
    let index = |x: i32, y: i32| (y - min_y) as usize * width + (x - min_x) as usize;
    let mut present = vec![false; span];
    let mut control = vec![[0.0; MAX_STRATEGIC_FACTION_SLOTS]; span];
    for (&(x, y), slot) in &grid.cells {
        let i = index(x, y);
        present[i] = true;
        control[i] = *slot;
    }
    let mut classified = vec![None; span];
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let i = index(x, y);
            if present[i] {
                classified[i] = classify_cell(&control[i], hostility, own_min, contest_band);
            }
        }
    }
    let mut region = vec![None; span];
    let mut queue = VecDeque::new();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let i = index(x, y);
            if let Some(owner) = classified[i] {
                if !owner.contested {
                    region[i] = Some(owner.owner);
                    queue.push_back((x, y));
                }
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let owner = region[index(x, y)].expect("queued cell has a region");
        for d in NEIGHBORS4 {
            let (nx, ny) = (x + d.x, y + d.y);
            if nx < min_x || ny < min_y || nx > max_x || ny > max_y {
                continue;
            }
            let ni = index(nx, ny);
            if !present[ni] || region[ni].is_some() {
                continue;
            }
            if let Some(next) = classified[ni] {
                if next.contested || next.owner != owner {
                    continue;
                }
            }
            region[ni] = Some(owner);
            queue.push_back((nx, ny));
        }
    }

    let mut owners: HashMap<(i32, i32), CellOwnership> = HashMap::with_capacity(grid.len());
    let mut tiles = Vec::new();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let i = index(x, y);
            let owned = if let Some(owner) = classified[i] {
                Some(owner)
            } else if let Some(slot) = region[i] {
                Some(CellOwnership {
                    owner: slot,
                    owner_control: control[i][slot as usize],
                    rival: None,
                    contested: false,
                })
            } else {
                None
            };
            if let Some(owner) = owned {
                owners.insert((x, y), owner);
                tiles.push((x, y));
            }
        }
    }

    let mut cells_by_pair: BTreeMap<(u8, u8), BTreeMap<(i32, i32), FrontCell>> = BTreeMap::new();
    let mut edges_by_pair: BTreeMap<(u8, u8), Vec<(IVec2, IVec2)>> = BTreeMap::new();
    let pair_of = |a: u8, b: u8| if a < b { (a, b) } else { (b, a) };
    let control_of = |x: i32, y: i32, slot: u8| {
        if x < min_x || y < min_y || x > max_x || y > max_y {
            0.0
        } else {
            let i = index(x, y);
            if present[i] { control[i][slot as usize] } else { 0.0 }
        }
    };

    for t in &tiles {
        let o = owners[t];
        let tile = IVec2::new(t.0, t.1);
        if o.contested {
            let (rival, rv) = o.rival.expect("contested implies rival");
            cells_by_pair.entry(pair_of(o.owner, rival)).or_default().insert(
                (t.1, t.0),
                FrontCell { tile, owner: o.owner, facing: rival, contested: true, margin: o.owner_control - rv },
            );
        }
        for d in NEIGHBORS4 {
            let nt = (t.0 + d.x, t.1 + d.y);
            let Some(no) = owners.get(&nt) else { continue };
            if no.owner == o.owner || !hostility.hostile(o.owner, no.owner) {
                continue;
            }
            let pair = pair_of(o.owner, no.owner);
            let margin = o.owner_control - control_of(t.0, t.1, no.owner);
            cells_by_pair.entry(pair).or_default().entry((t.1, t.0)).or_insert(FrontCell {
                tile,
                owner: o.owner,
                facing: no.owner,
                contested: o.contested,
                margin,
            });
            if o.owner == pair.0 {
                edges_by_pair.entry(pair).or_default().push(boundary_edge(tile, d));
            }
        }
    }

    let mut segments = Vec::with_capacity(cells_by_pair.len());
    for (pair, cells) in cells_by_pair {
        let cells: Vec<FrontCell> = cells.into_values().collect();
        let contested_cells = cells.iter().filter(|c| c.contested).count() as u32;
        let polylines = chain_edges(edges_by_pair.remove(&pair).unwrap_or_default(), pair.0, pair.1);
        let edges: u32 = polylines.iter().map(|p| p.edge_count).sum();
        segments.push(FrontSegment {
            pair,
            cells,
            polylines,
            contested_cells,
            length_m: edges as f32 * tile_size_m,
        });
    }
    let mut ownership: Vec<(IVec2, CellOwnership)> = owners
        .iter()
        .map(|(k, o)| (IVec2::new(k.0, k.1), *o))
        .collect();
    ownership.sort_by_key(|(t, _)| (t.y, t.x));
    (FrontDerivation { segments, ownership }, owners)
}

fn derive_fronts_sparse(
    grid: &ControlGrid,
    hostility: &Hostility,
    own_min: f32,
    contest_band: f32,
    tile_size_m: f32,
) -> (FrontDerivation, HashMap<(i32, i32), CellOwnership>) {
    let mut classified: HashMap<(i32, i32), CellOwnership> = HashMap::with_capacity(grid.len());
    for (k, c) in &grid.cells {
        if let Some(o) = classify_cell(c, hostility, own_min, contest_band) {
            classified.insert(*k, o);
        }
    }
    let flooded = flood_from_classified(grid, &classified);
    let mut owners: HashMap<(i32, i32), CellOwnership> = HashMap::with_capacity(grid.len());
    for (k, o) in &classified {
        owners.insert(*k, *o);
    }
    for (k, owner) in &flooded {
        owners.entry(*k).or_insert_with(|| {
            ownership_of(grid, *k, None, Some(*owner)).expect("flooded cell has an owner")
        });
    }
    let mut tiles: Vec<(i32, i32)> = owners.keys().copied().collect();
    tiles.sort_by_key(|(x, y)| (*y, *x));

    let mut cells_by_pair: BTreeMap<(u8, u8), BTreeMap<(i32, i32), FrontCell>> = BTreeMap::new();
    let mut edges_by_pair: BTreeMap<(u8, u8), Vec<(IVec2, IVec2)>> = BTreeMap::new();
    let pair_of = |a: u8, b: u8| if a < b { (a, b) } else { (b, a) };
    let control_of = |t: (i32, i32), slot: u8| grid.cells.get(&t).map_or(0.0, |c| c[slot as usize]);

    for t in &tiles {
        let o = owners[t];
        let tile = IVec2::new(t.0, t.1);
        if o.contested {
            let (rival, rv) = o.rival.expect("contested implies rival");
            cells_by_pair.entry(pair_of(o.owner, rival)).or_default().insert(
                (t.1, t.0),
                FrontCell { tile, owner: o.owner, facing: rival, contested: true, margin: o.owner_control - rv },
            );
        }
        for d in NEIGHBORS4 {
            let nt = (t.0 + d.x, t.1 + d.y);
            let Some(no) = owners.get(&nt) else { continue };
            if no.owner == o.owner || !hostility.hostile(o.owner, no.owner) {
                continue;
            }
            let pair = pair_of(o.owner, no.owner);
            let margin = o.owner_control - control_of(*t, no.owner);
            cells_by_pair.entry(pair).or_default().entry((t.1, t.0)).or_insert(FrontCell {
                tile,
                owner: o.owner,
                facing: no.owner,
                contested: o.contested,
                margin,
            });
            if o.owner == pair.0 {
                edges_by_pair.entry(pair).or_default().push(boundary_edge(tile, d));
            }
        }
    }

    let mut segments = Vec::with_capacity(cells_by_pair.len());
    for (pair, cells) in cells_by_pair {
        let cells: Vec<FrontCell> = cells.into_values().collect();
        let contested_cells = cells.iter().filter(|c| c.contested).count() as u32;
        let polylines = chain_edges(edges_by_pair.remove(&pair).unwrap_or_default(), pair.0, pair.1);
        let edges: u32 = polylines.iter().map(|p| p.edge_count).sum();
        segments.push(FrontSegment {
            pair,
            cells,
            polylines,
            contested_cells,
            length_m: edges as f32 * tile_size_m,
        });
    }
    let mut ownership: Vec<(IVec2, CellOwnership)> = owners
        .iter()
        .map(|(k, o)| (IVec2::new(k.0, k.1), *o))
        .collect();
    ownership.sort_by_key(|(t, _)| (t.y, t.x));
    (FrontDerivation { segments, ownership }, owners)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctl(slot: usize, v: f32) -> SlotControl {
        let mut c = [0.0; MAX_STRATEGIC_FACTION_SLOTS];
        c[slot] = v;
        c
    }

    /// `w × h` map, slot 0 on x < split, slot 1 on x ≥ split.
    fn split_grid(w: i32, h: i32, split: i32) -> ControlGrid {
        let mut g = ControlGrid::default();
        for y in 0..h {
            for x in 0..w {
                g.insert(IVec2::new(x, y), ctl(usize::from(x >= split), 0.8));
            }
        }
        g
    }

    #[test]
    fn straight_front_between_two_blocks() {
        let g = split_grid(6, 4, 3);
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        assert_eq!(d.segments.len(), 1);
        let s = &d.segments[0];
        assert_eq!(s.pair, (0, 1));
        // Columns 2 (slot 0) and 3 (slot 1), 4 rows each.
        assert_eq!(s.cells.len(), 8);
        assert!(s.cells.iter().all(|c| c.tile.x == 2 || c.tile.x == 3));
        assert_eq!(s.polylines.len(), 1);
        let p = &s.polylines[0];
        assert_eq!(p.points, vec![IVec2::new(3, 0), IVec2::new(3, 4)]);
        assert_eq!((p.left_slot, p.right_slot), (0, 1));
        assert!(!p.closed);
        assert!((s.length_m - 100.0).abs() < 1e-4);
    }

    #[test]
    fn non_hostile_pair_has_no_front() {
        let g = split_grid(6, 4, 3);
        let d = derive_fronts(&g, &Hostility::default(), 0.25, 0.3, 25.0);
        assert!(d.segments.is_empty());
        assert_eq!(d.ownership.len(), 24, "ownership still paints without hostility");
        assert!(d.ownership.windows(2).all(|w| (w[0].0.y, w[0].0.x) <= (w[1].0.y, w[1].0.x)));
    }

    #[test]
    fn ownership_covers_split_blocks() {
        let g = split_grid(6, 4, 3);
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        assert_eq!(d.ownership.len(), 24);
        let left = d.ownership.iter().filter(|(t, o)| t.x < 3 && o.owner == 0 && !o.contested).count();
        let right = d.ownership.iter().filter(|(t, o)| t.x >= 3 && o.owner == 1 && !o.contested).count();
        assert_eq!(left, 12);
        assert_eq!(right, 12);
    }

    #[test]
    fn enclave_is_closed_ring() {
        let mut g = ControlGrid::default();
        for y in 0..5 {
            for x in 0..5 {
                let slot = usize::from(x == 2 && y == 2);
                g.insert(IVec2::new(x, y), ctl(slot, 0.9));
            }
        }
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        let s = &d.segments[0];
        assert_eq!(s.cells.len(), 5, "enclave + 4 neighbours");
        assert_eq!(s.polylines.len(), 1);
        let p = &s.polylines[0];
        assert!(p.closed);
        assert_eq!(p.edge_count, 4);
        // Slot 0 surrounds the enclave and must be on the left: clockwise around the slot-1 cell.
        assert_eq!(p.left_slot, 0);
        assert!((s.length_m - 100.0).abs() < 1e-4);
    }

    #[test]
    fn contested_cell_is_front_even_without_neighbour() {
        let mut g = ControlGrid::default();
        let mut c = ctl(0, 0.6);
        c[1] = 0.5;
        g.insert(IVec2::new(10, 10), c);
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        let s = &d.segments[0];
        assert_eq!(s.contested_cells, 1);
        assert_eq!(s.cells[0].owner, 0);
        assert_eq!(s.cells[0].facing, 1);
        assert!((s.cells[0].margin - 0.1).abs() < 1e-5);
        assert!(s.polylines.is_empty());
    }

    #[test]
    fn below_floor_is_unowned() {
        let o = classify_cell(&ctl(3, 0.1), &Hostility::pair(0, 1), 0.25, 0.3);
        assert!(o.is_none());
    }

    #[test]
    fn three_way_fronts_split_by_pair() {
        // 0 | 1 | 2 columns; 0-1 and 1-2 hostile, 0-2 allied.
        let mut g = ControlGrid::default();
        for y in 0..3 {
            for x in 0..9 {
                g.insert(IVec2::new(x, y), ctl((x / 3) as usize, 0.7));
            }
        }
        let mut h = Hostility::default();
        h.set(0, 1);
        h.set(1, 2);
        let d = derive_fronts(&g, &h, 0.25, 0.3, 25.0);
        let pairs: Vec<_> = d.segments.iter().map(|s| s.pair).collect();
        assert_eq!(pairs, vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn derivation_is_deterministic() {
        let mut g = ControlGrid::default();
        for y in 0..12 {
            for x in 0..12 {
                let slot = usize::from((x * 7 + y * 3) % 5 < 2);
                g.insert(IVec2::new(x, y), ctl(slot, 0.5 + ((x + y) % 3) as f32 * 0.1));
            }
        }
        let a = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        let b = derive_fronts(&g.clone(), &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        assert_eq!(a, b);
        // Every unit boundary edge is walked exactly once.
        let edges: u32 = a.segments[0].polylines.iter().map(|p| p.edge_count).sum();
        let mut expected = 0;
        for y in 0..12 {
            for x in 0..12 {
                let me = g.get(IVec2::new(x, y)).unwrap();
                if me[0] < me[1] {
                    continue;
                }
                for d in NEIGHBORS4 {
                    if let Some(n) = g.get(IVec2::new(x, y) + d) {
                        if n[1] > n[0] {
                            expected += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(edges, expected);
    }

    #[test]
    fn slab_matches_ignores_cells_below_the_floor() {
        let mut grid = ControlGrid::default();
        let slab = [ctl(0, 0.8), ctl(0, 0.1)];
        grid.absorb_slab(IVec2::ZERO, 2, &slab, 0.25);
        assert!(grid.slab_matches(IVec2::ZERO, bevy::prelude::UVec2::new(2, 1), &slab, 0.25));
        let changed = [ctl(0, 0.7), ctl(0, 0.1)];
        assert!(!grid.slab_matches(IVec2::ZERO, bevy::prelude::UVec2::new(2, 1), &changed, 0.25));
    }

    #[test]
    fn stable_control_drift_matches_a_full_derive() {
        let mut grid = split_grid(8, 4, 4);
        let hostility = Hostility::pair(0, 1);
        let mut cache = FrontDeriveCache::default();
        let first = cache.derive(&grid, &[], &hostility, 0.25, 0.3, 25.0, true).clone();
        assert_eq!(first, derive_fronts(&grid, &hostility, 0.25, 0.3, 25.0));
        grid.insert(IVec2::new(1, 1), ctl(0, 0.86));
        let dirty = [(1, 1)];
        let refreshed = cache.derive(&grid, &dirty, &hostility, 0.25, 0.3, 25.0, false).clone();
        assert_eq!(refreshed, derive_fronts(&grid, &hostility, 0.25, 0.3, 25.0));
        grid.insert(IVec2::new(4, 1), ctl(0, 0.9));
        let moved = cache.derive(&grid, &[(4, 1)], &hostility, 0.25, 0.3, 25.0, false).clone();
        assert_eq!(moved, derive_fronts(&grid, &hostility, 0.25, 0.3, 25.0));
        grid.insert(IVec2::new(1, 1), ctl(0, 0.86));
        let drifted = cache.derive(&grid, &[(1, 1)], &hostility, 0.25, 0.3, 25.0, false).clone();
        assert_eq!(drifted, derive_fronts(&grid, &hostility, 0.25, 0.3, 25.0));
        assert_ne!(moved.segments[0].polylines, first.segments[0].polylines);
    }

    #[test]
    fn absorb_slab_keeps_only_owned_cells() {
        let mut g = ControlGrid::default();
        let slab = vec![ctl(0, 0.9), ctl(0, 0.1), ctl(1, 0.3), ctl(1, 0.0)];
        g.absorb_slab(IVec2::new(32, 64), 2, &slab, 0.25);
        assert_eq!(g.len(), 2);
        assert!(g.get(IVec2::new(32, 64)).is_some());
        assert!(g.get(IVec2::new(32, 65)).is_some());
    }
    #[test]
    fn tac02_flood_claims_weak_gap_between_clear_seeds() {
        let mut g = ControlGrid::default();
        g.insert(IVec2::new(0, 0), ctl(0, 0.9));
        g.insert(IVec2::new(1, 0), [0.05; MAX_STRATEGIC_FACTION_SLOTS]);
        g.insert(IVec2::new(2, 0), ctl(1, 0.9));
        let regions = flood_ownership_regions(&g, &Hostility::pair(0, 1), 0.25, 0.3);
        assert_eq!(regions.get(&(0, 0)), Some(&0));
        assert_eq!(regions.get(&(2, 0)), Some(&1));
        assert_eq!(
            regions.get(&(1, 0)),
            Some(&0),
            "weak gap claimed by first processed clear seed (slot 0)"
        );
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        assert_eq!(d.segments.len(), 1);
        assert!(
            d.segments[0]
                .cells
                .iter()
                .any(|c| c.tile == IVec2::new(1, 0) || c.tile == IVec2::new(0, 0)),
            "flooded ownership must surface a hostile contact"
        );
    }

    #[test]
    fn tac09_condensation_thins_dense_front_candidates() {
        let g = split_grid(8, 4, 4);
        let d = derive_fronts(&g, &Hostility::pair(0, 1), 0.25, 0.3, 25.0);
        let full = &d.segments[0].cells;
        assert!(full.len() >= 8);
        let thin = condense_front_cells(full, 2);
        assert!(thin.len() < full.len(), "condensation must drop neighbours");
        assert_eq!(thin, d.segments[0].condensed_cells(2));
        for i in 0..thin.len() {
            for j in i + 1..thin.len() {
                let dx = (thin[i].tile.x - thin[j].tile.x).abs();
                let dy = (thin[i].tile.y - thin[j].tile.y).abs();
                assert!(dx.max(dy) >= 2);
            }
        }
    }

}
