//! Construction receives only frontage geometry. The render package and masks stay in PixelWorld.
extern crate studio_package as studio_pkg;
use crate::strategic::{BuildSiteTile, FootprintTiles};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

// Pure frontage DTOs live in the Bevy-free `studio_package` leaf (PAR-PKG); the private `Frontage`
// and `Cell` definitions are gone. `DoorLayout` below keeps only the Bevy-side placement adapter.
pub use studio_pkg::frontage::{Cell, Frontage};

#[derive(Clone, Debug, Deserialize)]
struct AuthoredAccess {
    version: u32,
    lot: [i32; 4],
    doors: Vec<AuthoredDoor>,
    ties: Vec<AuthoredTie>,
    routes: Vec<AuthoredRoute>,
    pads: Vec<AuthoredPad>,
    reserved_open: Vec<[i32; 2]>,
    #[serde(default)]
    soft_open: Vec<[i32; 2]>,
    #[serde(skip)]
    occupied: HashSet<IVec2>,
}

#[derive(Clone, Debug, Deserialize)]
struct AuthoredDoor {
    id: String,
    x: i32,
    y: i32,
    face: usize,
    span: i32,
    #[serde(default)]
    primary: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct AuthoredTie {
    id: String,
    x: i32,
    y: i32,
    face: usize,
    service: AccessService,
    #[serde(default)]
    primary: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct AuthoredRoute {
    id: String,
    tie_id: String,
    target_id: String,
    cells: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Deserialize)]
struct AuthoredPad {
    id: String,
    kind: AccessPadKind,
    cells: Vec<[i32; 2]>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccessService {
    Pedestrian,
    Vehicle,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccessPadKind {
    Parking,
    Loading,
}

const NORMALS: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

fn span_tangent(face: usize) -> IVec2 {
    if face.is_multiple_of(2) {
        IVec2::Y
    } else {
        IVec2::X
    }
}

impl AuthoredDoor {
    fn bays(&self) -> impl Iterator<Item = IVec2> + '_ {
        let first = IVec2::new(self.x, self.y);
        (0..self.span).map(move |i| first + span_tangent(self.face) * i)
    }
}

impl AuthoredAccess {
    fn validate(&mut self, size: UVec2, frontage: &HashSet<(u32, u32)>) -> Result<(), String> {
        let [x, y, w, h] = self.lot;
        let lot_min = IVec2::new(x, y);
        let lot_max = x
            .checked_add(w)
            .zip(y.checked_add(h))
            .map(|(x, y)| IVec2::new(x, y));
        let Some(lot_max) = lot_max.filter(|_| w > 0 && h > 0) else {
            return Err("invalid access lot".into());
        };
        if self.version != 1 {
            return Err(format!("unsupported access version {}", self.version));
        }
        let in_lot = |p: IVec2| p.cmpge(lot_min).all() && p.cmplt(lot_max).all();
        let in_package = |p: IVec2| p.cmpge(IVec2::ZERO).all() && p.cmplt(size.as_ivec2()).all();
        let occupied = |p: IVec2| frontage.contains(&(p.x as u32, p.y as u32));
        let open = |p| in_lot(p) && in_package(p) && !occupied(p);

        let mut ids = HashSet::new();
        for id in self
            .doors
            .iter()
            .map(|row| row.id.as_str())
            .chain(self.ties.iter().map(|row| row.id.as_str()))
            .chain(self.routes.iter().map(|row| row.id.as_str()))
            .chain(self.pads.iter().map(|row| row.id.as_str()))
        {
            if id.trim().is_empty() || !ids.insert(id) {
                return Err(format!("empty or duplicate access id {id:?}"));
            }
        }
        let mut door_edges = HashSet::new();
        for door in &self.doors {
            let Some(&normal) = NORMALS.get(door.face) else {
                return Err(format!("invalid face for access door {}", door.id));
            };
            if !(1..=size.max_element() as i32).contains(&door.span)
                || !in_package(IVec2::new(door.x, door.y))
                || !door.bays().all(|bay| {
                    in_package(bay)
                        && in_lot(bay)
                        && occupied(bay)
                        && !occupied(bay + normal)
                        && door_edges.insert((bay, door.face))
                })
            {
                return Err(format!(
                    "blocked, overlapping or out-of-bounds access door {}",
                    door.id
                ));
            }
        }
        let doors: HashMap<_, _> = self
            .doors
            .iter()
            .map(|row| (row.id.as_str(), row))
            .collect();
        let mut tie_edges = HashSet::new();
        for tie in &self.ties {
            let Some(&normal) = NORMALS.get(tie.face) else {
                return Err(format!("invalid face for access tie {}", tie.id));
            };
            let bay = IVec2::new(tie.x, tie.y);
            if !in_package(bay)
                || !in_lot(bay)
                || in_lot(bay + normal)
                || !tie_edges.insert((bay, tie.face))
                || (occupied(bay) && !door_edges.contains(&(bay, tie.face)))
            {
                return Err(format!(
                    "blocked, overlapping or off-edge access tie {}",
                    tie.id
                ));
            }
        }
        let ties: HashMap<_, _> = self.ties.iter().map(|row| (row.id.as_str(), row)).collect();
        let mut pad_bays = HashSet::new();
        let mut pads = HashMap::new();
        for pad in &self.pads {
            let cells: HashSet<_> = pad.cells.iter().copied().map(IVec2::from_array).collect();
            if cells.len() != pad.cells.len()
                || !cells.iter().all(|&bay| open(bay) && pad_bays.insert(bay))
                || !connected_bays(&cells)
            {
                return Err(format!(
                    "blocked, overlapping or disconnected access pad {}",
                    pad.id
                ));
            }
            pads.insert(pad.id.as_str(), cells);
        }
        for route in &self.routes {
            let Some(tie) = ties.get(route.tie_id.as_str()) else {
                return Err(format!(
                    "unknown tie {} for access route {}",
                    route.tie_id, route.id
                ));
            };
            let tie_bay = IVec2::new(tie.x, tie.y);
            let door = doors.get(route.target_id.as_str());
            let pad = pads.get(route.target_id.as_str());
            let at_target = |bay| {
                door.is_some_and(|door| door.bays().any(|b| b + NORMALS[door.face] == bay))
                    || pad.is_some_and(|pad| NORMALS.iter().any(|&n| pad.contains(&(bay + n))))
            };
            let mut visited = HashSet::new();
            let mut previous = tie_bay;
            let valid = if route.cells.is_empty() {
                door.is_some_and(|door| door.face == tie.face && door.bays().any(|b| b == tie_bay))
            } else {
                route.cells[0] == tie_bay.to_array()
                    && route
                        .cells
                        .iter()
                        .copied()
                        .map(IVec2::from_array)
                        .all(|bay| {
                            let valid = open(bay)
                                && !pad_bays.contains(&bay)
                                && visited.insert(bay)
                                && (bay == previous || NORMALS.contains(&(bay - previous)));
                            previous = bay;
                            valid
                        })
                    && at_target(previous)
            };
            if !valid {
                return Err(format!("blocked or disconnected access route {}", route.id));
            }
        }
        let mut reserved_bays = HashSet::new();
        if !self
            .reserved_open
            .iter()
            .copied()
            .map(IVec2::from_array)
            .all(|bay| open(bay) && reserved_bays.insert(bay))
        {
            return Err("blocked or duplicate reserved access bay".into());
        }
        if !self.soft_open.iter().copied().map(IVec2::from_array)
            .all(|bay| open(bay) && reserved_bays.insert(bay))
        {
            return Err("blocked or duplicate soft access bay".into());
        }
        self.doors
            .sort_by(|a, b| (!a.primary, &a.id).cmp(&(!b.primary, &b.id)));
        self.ties
            .sort_by(|a, b| (!a.primary, &a.id).cmp(&(!b.primary, &b.id)));
        self.occupied = frontage
            .iter()
            .map(|&(x, y)| IVec2::new(x as i32, y as i32))
            .collect();
        Ok(())
    }

    fn placed(&self, pose: AccessPose) -> PlacedAccess {
        let doors = self
            .doors
            .iter()
            .map(|door| {
                let normal = NORMALS[door.face];
                let first = IVec2::new(door.x, door.y) + normal.max(IVec2::ZERO);
                let last = first + span_tangent(door.face) * door.span;
                PlacedDoor {
                    id: door.id.clone(),
                    span: [pose.edge(first), pose.edge(last)],
                    facing: pose.normal(normal),
                    primary: door.primary,
                }
            })
            .collect();
        let ties = self
            .ties
            .iter()
            .map(|tie| {
                let normal = NORMALS[tie.face];
                let first = IVec2::new(tie.x, tie.y) + normal.max(IVec2::ZERO);
                PlacedTie {
                    id: tie.id.clone(),
                    point: (pose.edge(first) + pose.edge(first + span_tangent(tie.face))) * 0.5,
                    facing: pose.normal(normal),
                    service: tie.service,
                    primary: tie.primary,
                }
            })
            .collect();
        let routes = self
            .routes
            .iter()
            .map(|route| PlacedRoute {
                id: route.id.clone(),
                tie_id: route.tie_id.clone(),
                target_id: route.target_id.clone(),
                cells: route.cells.iter().map(|&bay| pose.center(bay)).collect(),
            })
            .collect();
        let pads = self
            .pads
            .iter()
            .map(|pad| PlacedPad {
                id: pad.id.clone(),
                kind: pad.kind,
                cells: pad.cells.iter().map(|&bay| pose.center(bay)).collect(),
            })
            .collect();
        let occupied_tiles: HashSet<_> = self.occupied.iter().map(|&bay| pose.tile(bay)).collect();
        let mut reserved_open_tiles: Vec<_> = self
            .reserved_open
            .iter()
            .chain(self.routes.iter().flat_map(|route| &route.cells))
            .chain(self.pads.iter().flat_map(|pad| &pad.cells))
            .map(|&bay| pose.tile(IVec2::from_array(bay)))
            .filter(|tile| !occupied_tiles.contains(tile))
            .collect();
        reserved_open_tiles.sort_unstable_by_key(|tile| (tile.y, tile.x));
        reserved_open_tiles.dedup();
        PlacedAccess {
            doors,
            ties,
            routes,
            pads,
            reserved_open_tiles,
        }
    }
}

#[derive(Clone, Copy)]
struct AccessPose {
    origin: IVec2,
    padded: IVec2,
    turns: u8,
    mirror: bool,
}

impl AccessPose {
    fn bay(self, mut bay: IVec2, corner: i32) -> IVec2 {
        let mut size = self.padded;
        if self.mirror {
            bay.x = size.x - corner - bay.x;
        }
        for _ in 0..self.turns % 4 {
            bay = IVec2::new(size.y - corner - bay.y, bay.x);
            size = IVec2::new(size.y, size.x);
        }
        bay
    }

    fn edge(self, bay: IVec2) -> Vec2 {
        self.origin.as_vec2() + self.bay(bay, 0).as_vec2() / 4.
    }

    fn center(self, bay: [i32; 2]) -> Vec2 {
        self.origin.as_vec2()
            + (self.bay(IVec2::from_array(bay), 1).as_vec2() + Vec2::splat(0.5)) / 4.
    }

    fn tile(self, bay: IVec2) -> IVec2 {
        self.origin + self.bay(bay, 1) / 4
    }

    fn normal(self, mut normal: IVec2) -> Vec2 {
        if self.mirror {
            normal.x = -normal.x;
        }
        for _ in 0..self.turns % 4 {
            normal = IVec2::new(-normal.y, normal.x);
        }
        normal.as_vec2()
    }
}

fn connected_bays(cells: &HashSet<IVec2>) -> bool {
    let Some(&start) = cells.iter().next() else {
        return false;
    };
    let mut remaining = cells.clone();
    remaining.remove(&start);
    let mut pending = vec![start];
    while let Some(bay) = pending.pop() {
        pending.extend(
            NORMALS
                .iter()
                .map(|&n| bay + n)
                .filter(|p| remaining.remove(p)),
        );
    }
    remaining.is_empty()
}

#[derive(Clone, Debug)]
pub(crate) struct DoorLayout {
    pub size: UVec2,
    // Anchor bay -> first reserved bay and contiguous width, in unrotated street coordinates.
    pub spans: Vec<(u32, u32, u32)>,
    authored: Option<AuthoredAccess>,
}
impl DoorLayout {
    pub(crate) fn new(size: UVec2, spans: Vec<(u32, u32, u32)>) -> Self {
        Self { size, spans, authored: None }
    }

    pub fn parse(value: serde_json::Value) -> Result<Self, String> {
        let mut authored = value
            .get("access")
            .cloned()
            .map(serde_json::from_value::<AuthoredAccess>)
            .transpose()
            .map_err(|e| format!("invalid access object: {e}"))?;
        let Frontage {
            width,
            depth,
            cells,
            span,
        } = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if width < 2 || depth < 2 {
            return Err("invalid frontage dimensions".into());
        }
        let mut occupied = HashSet::new();
        for c in &cells {
            if c.x >= width || c.y >= depth || !occupied.insert((c.x, c.y)) {
                return Err("invalid frontage cell".into());
            }
        }
        let size = UVec2::new(width, depth);
        if let Some(access) = &mut authored {
            access.validate(size, &occupied)?;
            return Ok(Self {
                size,
                spans: Vec::new(),
                authored,
            });
        }
        let mut doors: Vec<_> = cells
            .iter()
            .filter(|c| c.entrance_face == Some(1) && c.y + 1 == depth)
            .collect();
        doors.sort_by_key(|c| (!c.primary, (2 * c.x + 1).abs_diff(width), c.x));
        let anchors: HashSet<_> = doors.iter().map(|c| c.x).collect();
        let mut reserved = HashSet::new();
        let mut spans = Vec::new();
        for c in doors {
            let n = span
                .filter(|s| (1..=width).contains(s))
                .ok_or("missing or invalid door span")?;
            let first = (c.x.saturating_sub(n - 1)..=c.x.min(width - n))
                .filter(|&i| {
                    (i..i + n).all(|x| {
                        occupied.contains(&(x, depth - 1))
                            && !reserved.contains(&x)
                            && (x == c.x || !anchors.contains(&x))
                    })
                })
                .min_by_key(|i| ((2 * i + n).abs_diff(2 * c.x + 1), *i))
                .ok_or_else(|| format!("blocked or overlapping street entrance at bay {}", c.x))?;
            reserved.extend(first..first + n);
            spans.push((c.x, first, n));
        }
        Ok(Self {
            size,
            spans,
            authored: None,
        })
    }
    pub(crate) fn has_authored_access(&self) -> bool {
        self.authored.is_some()
    }
    pub(crate) fn authored_doors(
        &self,
    ) -> Option<impl Iterator<Item = (&str, IVec2, usize, i32, bool)>> {
        self.authored.as_ref().map(|access| {
            access.doors.iter().map(|door| {
                (
                    door.id.as_str(),
                    IVec2::new(door.x, door.y),
                    door.face,
                    door.span,
                    door.primary,
                )
            })
        })
    }
    pub fn placed(
        &self,
        origin: BuildSiteTile,
        fp: FootprintTiles,
        turns: u8,
        mirror: bool,
    ) -> Option<SiteEntrances> {
        let dims = (self.size + UVec2::splat(3)) / 4;
        let (w, d) = (fp.width, fp.depth);
        if dims
            != if turns % 2 == 0 {
                UVec2::new(w, d)
            } else {
                UVec2::new(d, w)
            }
        {
            return None;
        }
        if let Some(access) = &self.authored {
            let pose = AccessPose {
                origin: IVec2::new(origin.x as i32, origin.z as i32),
                padded: dims.as_ivec2() * 4,
                turns,
                mirror,
            };
            let soft_open_tiles = access.soft_open.iter()
                .map(|&bay| pose.tile(IVec2::from_array(bay)))
                .collect();
            let access = access.placed(pose);
            return Some(SiteEntrances {
                spans: access.doors.iter().map(|door| door.span).collect(),
                facing: access.doors.first().map_or(Vec2::ZERO, |door| door.facing),
                soft_open_tiles,
                authored: Some(access),
            });
        }
        if self.spans.is_empty() {
            return None;
        }
        let start = Vec2::new(origin.x as f32, origin.z as f32);
        let spans = self
            .spans
            .iter()
            .map(|&(_, first, n)| {
                let edge = |i: u32| {
                    let width = self.size.x.div_ceil(4) * 4;
                    let x = if mirror { width - i } else { i };
                    let r = (width - x) as f32 / 4.;
                    let x = x as f32 / 4.;
                    start
                        + match turns % 4 {
                            0 => Vec2::new(x, d as f32),
                            1 => Vec2::new(0., x),
                            2 => Vec2::new(r, 0.),
                            _ => Vec2::new(w as f32, r),
                        }
                };
                [edge(first), edge(first + n)]
            })
            .collect();
        Some(SiteEntrances {
            spans,
            facing: [Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X][turns as usize % 4],
            authored: None,
            soft_open_tiles: Vec::new(),
        })
    }
}
#[derive(Component)]
pub struct SiteEntrances {
    pub spans: Vec<[Vec2; 2]>,
    pub facing: Vec2,
    authored: Option<PlacedAccess>,
    soft_open_tiles: Vec<IVec2>,
}

#[derive(Debug)]
pub struct PlacedAccess {
    pub doors: Vec<PlacedDoor>,
    pub ties: Vec<PlacedTie>,
    pub routes: Vec<PlacedRoute>,
    pub pads: Vec<PlacedPad>,
    /// Open geometry touches these tiles. The placement owner excludes tiles occupied by
    /// the final transformed footprint, including equipment.
    pub reserved_open_tiles: Vec<IVec2>,
}

#[derive(Debug)]
pub struct PlacedDoor {
    pub id: String,
    pub span: [Vec2; 2],
    pub facing: Vec2,
    pub primary: bool,
}

#[derive(Debug)]
pub struct PlacedTie {
    pub id: String,
    pub point: Vec2,
    pub facing: Vec2,
    pub service: AccessService,
    pub primary: bool,
}

impl PlacedTie {
    /// Center of the tile containing the bay immediately outside the lot edge.
    pub fn approach(&self) -> Vec2 {
        access_tile_center(self.point, self.facing)
    }

    pub(crate) fn road_endpoint(&self, access: &PlacedAccess) -> Vec2 {
        let endpoint = self.approach();
        if (endpoint - self.point).dot(self.facing) < 0.0
            || access.reserved_open_tiles.contains(&endpoint.floor().as_ivec2())
        {
            endpoint + self.facing
        } else {
            endpoint
        }
    }
}

#[derive(Debug)]
pub struct PlacedRoute {
    pub id: String,
    pub tie_id: String,
    pub target_id: String,
    /// Ordered bay centers in world tile units.
    pub cells: Vec<Vec2>,
}

#[derive(Debug)]
pub struct PlacedPad {
    pub id: String,
    pub kind: AccessPadKind,
    /// Bay centers in world tile units.
    pub cells: Vec<Vec2>,
}

fn access_tile_center(edge: Vec2, facing: Vec2) -> Vec2 {
    (edge + facing * 0.125).floor() + Vec2::splat(0.5)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessClaim {
    Hard,
    Soft,
    Connection {
        tie_id: String,
        service: AccessService,
        facing: IVec2,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedAccessClaim {
    pub owner: u64,
    pub claim: AccessClaim,
}

/// Open access tiles kept clear for Studio sites. Sole writers: site commit and demolish.
#[derive(Resource, Default, Debug)]
pub struct DoorApproachBook {
    by_site: HashMap<u64, Vec<IVec2>>,
    tiles: HashMap<IVec2, OwnedAccessClaim>,
}
impl DoorApproachBook {
    #[must_use]
    pub fn reserved_by(&self, tile: IVec2) -> Option<u64> {
        self.claim_at(tile).map(|claim| claim.owner)
    }

    #[must_use]
    pub fn claim_at(&self, tile: IVec2) -> Option<&OwnedAccessClaim> {
        self.tiles.get(&tile)
    }
    pub fn footprint_hits_other(&self, tiles: &[IVec2], site_id: u64) -> bool {
        tiles
            .iter()
            .any(|&t| self.reserved_by(t).is_some_and(|owner| owner != site_id))
    }

    #[cfg(test)]
    pub fn reserve(&mut self, site_id: u64, tiles: Vec<IVec2>) {
        let claims = tiles.into_iter().map(|tile| (tile, AccessClaim::Hard)).collect();
        self.replace_claims(site_id, claims).expect("conflicting fixture reservation");
    }

    pub(crate) fn replace_claims(
        &mut self,
        site_id: u64,
        claims: Vec<(IVec2, AccessClaim)>,
    ) -> Result<(), IVec2> {
        let mut seen = HashSet::new();
        for &(tile, _) in &claims {
            if !seen.insert(tile) || self.reserved_by(tile).is_some_and(|owner| owner != site_id) {
                return Err(tile);
            }
        }
        self.release(site_id);
        let mut tiles = Vec::with_capacity(claims.len());
        for (tile, claim) in claims {
            self.tiles.insert(tile, OwnedAccessClaim { owner: site_id, claim });
            tiles.push(tile);
        }
        if !tiles.is_empty() {
            self.by_site.insert(site_id, tiles);
        }
        Ok(())
    }
    pub fn release(&mut self, site_id: u64) {
        if let Some(tiles) = self.by_site.remove(&site_id) {
            for tile in tiles {
                if self.reserved_by(tile) == Some(site_id) {
                    self.tiles.remove(&tile);
                }
            }
        }
    }
    /// First tile where the new footprint covers another site's reservation or the new
    /// reservation covers a reserved or occupied tile.
    pub fn first_placement_conflict(
        &self,
        footprint: &[IVec2],
        site_id: u64,
        own_approaches: &[IVec2],
        occupied: impl Fn(IVec2) -> bool,
    ) -> Option<IVec2> {
        let reserved = |tile| self.reserved_by(tile).is_some_and(|owner| owner != site_id);
        footprint.iter().copied().find(|&tile| reserved(tile)).or_else(|| {
            own_approaches.iter().copied().find(|&tile| reserved(tile) || occupied(tile))
        })
    }

    pub fn placement_blocked(
        &self,
        footprint: &[IVec2],
        site_id: u64,
        own_approaches: &[IVec2],
        occupied: impl Fn(IVec2) -> bool,
    ) -> bool {
        self.first_placement_conflict(footprint, site_id, own_approaches, occupied).is_some()
    }
}

/// Tiles covered by a site footprint rectangle (test fixture; production reads
/// `preview_commit_guard::placement_tiles`, which keeps mask holes).
#[cfg(test)]
#[must_use]
pub fn footprint_tiles(origin: BuildSiteTile, fp: FootprintTiles) -> Vec<IVec2> {
    let ox = origin.x as i32;
    let oz = origin.z as i32;
    let mut tiles = Vec::with_capacity((fp.width * fp.depth) as usize);
    for dz in 0..fp.depth {
        for dx in 0..fp.width {
            tiles.push(IVec2::new(ox + dx as i32, oz + dz as i32));
        }
    }
    tiles
}
impl SiteEntrances {
    pub(crate) fn reservation_claims(
        &self,
        hard_tiles: &[IVec2],
        occupied_tiles: &[IVec2],
    ) -> Vec<(IVec2, AccessClaim)> {
        let mut claims: HashMap<_, _> = hard_tiles.iter().copied()
            .map(|tile| (tile, AccessClaim::Hard)).collect();
        for &tile in &self.soft_open_tiles {
            if !occupied_tiles.contains(&tile) {
                claims.entry(tile).or_insert(AccessClaim::Soft);
            }
        }
        if let Some(access) = &self.authored {
            for tie in &access.ties {
                let tile = tie.road_endpoint(access).floor().as_ivec2();
                // A sub-tile tie may project to the same grid tile as the footprint.
                // Multiple claims in the same tile are ambiguous and remain protected.
                if !occupied_tiles.contains(&tile) {
                    claims.entry(tile).and_modify(|claim| *claim = AccessClaim::Hard)
                        .or_insert_with(|| AccessClaim::Connection {
                            tie_id: tie.id.clone(),
                            service: tie.service,
                            facing: tie.facing.as_ivec2(),
                        });
                }
            }
        }
        let mut result: Vec<_> = claims.into_iter().collect();
        result.sort_unstable_by_key(|(tile, _)| (tile.y, tile.x));
        result
    }

    pub fn authored_access(&self) -> Option<&PlacedAccess> {
        self.authored.as_ref()
    }
    /// Tile just outside the primary door span, when the site has a door.
    pub fn approach(&self) -> Option<Vec2> {
        self.approaches().into_iter().next()
    }
    /// World tiles just outside each painted door span, primary first.
    pub fn approach_tiles(&self) -> Vec<IVec2> {
        self.approaches()
            .into_iter()
            .map(|p| IVec2::new(p.x.floor() as i32, p.y.floor() as i32))
            .collect()
    }
    /// Tile just outside each door span, primary first (the order `DoorLayout::parse` resolved).
    /// A blocked primary driveway retries from these, never from a wall without a door.
    pub fn approaches(&self) -> Vec<Vec2> {
        if let Some(access) = self.authored_access() {
            let mut out = Vec::new();
            for door in &access.doors {
                let [a, b] = door.span;
                let bay_count = ((b - a).length() * 4.) as usize;
                for i in 0..bay_count {
                    let edge = a.lerp(b, (i as f32 + 0.5) / bay_count as f32);
                    let point = access_tile_center(edge, door.facing);
                    if !out.contains(&point) {
                        out.push(point);
                    }
                }
            }
            return out;
        }
        let mut out: Vec<Vec2> = Vec::with_capacity(self.spans.len());
        for &[a, b] in &self.spans {
            let p = ((a + b) * 0.5 + self.facing * 0.5).floor() + Vec2::splat(0.5);
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }
}

#[derive(Resource, Default)]
/// Layouts and placement verdicts keyed by Studio package id.
pub struct StudioEntrances(
    pub(crate) HashMap<String, DoorLayout>,
    StudioPlacementVerdicts,
);

#[derive(Default)]
struct StudioPlacementVerdicts {
    access: HashMap<String, String>,
    equipment: HashMap<String, String>,
}

impl StudioEntrances {
    /// Register canonical access for the isolated StudioPlot run.
    pub(crate) fn register_draft_access(
        &mut self,
        catalog_id: &str,
        bays: &serde_json::Value,
    ) -> Result<(), String> {
        if bays.get("access").is_none() {
            return Ok(());
        }
        let id = super::building_definitions::studio_package_id(catalog_id);
        match DoorLayout::parse(bays.clone()) {
            Ok(layout) => {
                self.1.access.remove(id);
                self.0.insert(id.to_owned(), layout);
                Ok(())
            }
            Err(reason) => {
                self.0.remove(id);
                self.1.access.insert(id.to_owned(), reason.clone());
                Err(reason)
            }
        }
    }

    pub fn load(ids: impl Iterator<Item = String>) -> Self {
        let mut entrances = Self::default();
        for id in ids {
            if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                continue;
            }
            let path = std::path::Path::new("assets/buildings/studio")
                .join(&id)
                .join("frontage.json");
            if !path.is_file() {
                continue;
            }
            let value: serde_json::Value = match std::fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_slice(&s).map_err(|e| e.to_string()))
            {
                Ok(value) => value,
                Err(e) => {
                    warn!("Studio frontage {id}: {e}");
                    entrances.1.access.insert(id, e);
                    continue;
                }
            };
            let has_access = value.get("access").is_some();
            match DoorLayout::parse(value) {
                Ok(layout) => {
                    entrances.0.insert(id, layout);
                }
                Err(e) => {
                    warn!("Studio frontage {id}: {e}");
                    if has_access {
                        entrances.1.access.insert(id, e);
                    }
                }
            }
        }
        entrances
    }
    /// Add the equipment verdicts (one check at registry load; preview and commit read it).
    #[must_use]
    pub fn with_equipment_verdicts(mut self, verdicts: StudioEquipmentVerdicts) -> Self {
        self.1.equipment = verdicts.0;
        self
    }
    /// Skipped equipment rows (with reasons) for a catalog or profile id (`-p<k>` maps to its
    /// package); a warning, never a reject.
    #[must_use]
    pub fn equipment_problem(&self, catalog_id: &str) -> Option<&str> {
        self.1
            .equipment
            .get(super::building_definitions::studio_package_id(catalog_id))
            .map(String::as_str)
    }
    /// Hard placement failure for a malformed authored access object.
    #[must_use]
    pub fn access_problem(&self, catalog_id: &str) -> Option<&str> {
        self.1
            .access
            .get(super::building_definitions::studio_package_id(catalog_id))
            .map(String::as_str)
    }
}

// ---------------------------------------------------------------------------------------------
// PK-0 / ART-PLACE G1: equipment placement check. Pure package data: the render package
// (`StudioPackage::resolve_equipment`) and the construction gates (preview + commit funnel) call
// the same function, so construction never reads render code and both agree on every row.
// ---------------------------------------------------------------------------------------------

/// Bay size in metres (Studio `bay_m`).
const EQUIPMENT_BAY_M: f32 = 4.0;

/// Where a kit piece may stand (kit `mount`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentMount {
    Ground,
    Roof,
    Either,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipmentPortKind {
    #[default]
    Unspecified,
    Pipe,
    Conveyor,
    Power,
    Rail,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipmentPortFacing {
    #[default]
    Unspecified,
    North,
    East,
    South,
    West,
    Up,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentPortDirection {
    #[default]
    Unspecified,
    Input,
    Output,
    Bidirectional,
}

/// One kit port: kit-local metres `(x, y, z)`; `x`/`y` are plan, `z` height.
/// Semantic metadata is optional and never implies an operational connection.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct EquipmentPortSpec {
    #[serde(default)]
    pub id: String,
    pub local_m: (f32, f32, f32),
    #[serde(default)]
    pub kind: EquipmentPortKind,
    #[serde(default)]
    pub facing: EquipmentPortFacing,
    #[serde(default)]
    pub direction: EquipmentPortDirection,
    #[serde(default)]
    pub resource_id: Option<String>,
    #[serde(default)]
    pub capacity_per_tick: Option<f32>,
    #[serde(default)]
    pub clearance_m: Option<f32>,
}

fn port_id_valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

impl EquipmentPortSpec {
    #[must_use]
    pub fn metadata_problem(&self) -> Option<&'static str> {
        let (x, y, z) = self.local_m;
        if [x, y, z].iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Some("local coordinates must be finite and nonnegative");
        }
        let typed = self.kind != EquipmentPortKind::Unspecified
            || self.facing != EquipmentPortFacing::Unspecified
            || self.direction != EquipmentPortDirection::Unspecified
            || self.resource_id.is_some() || self.capacity_per_tick.is_some() || self.clearance_m.is_some();
        // Older anonymous geometric ports remain valid, but cannot be pinned.
        if (typed || !self.id.is_empty()) && !port_id_valid(&self.id) {
            return Some("invalid port ID");
        }
        if self.resource_id.as_deref().is_some_and(|id| !port_id_valid(id)) {
            return Some("invalid resource ID");
        }
        if self.capacity_per_tick.is_some_and(|v| !v.is_finite() || v <= 0.0) {
            return Some("capacity must be finite and positive");
        }
        if self.clearance_m.is_some_and(|v| !v.is_finite() || v < 0.0) {
            return Some("clearance must be finite and nonnegative");
        }
        None
    }

    /// Ordered endpoint compatibility only. No flow or network registration.
    #[must_use]
    pub fn pair_problem(&self, end: &Self) -> Option<&'static str> {
        if let Some(reason) = self.metadata_problem().or_else(|| end.metadata_problem()) {
            return Some(reason);
        }
        if self.kind == EquipmentPortKind::Unspecified || self.kind != end.kind {
            return Some("port kinds are incompatible");
        }
        if self.direction == EquipmentPortDirection::Input || end.direction == EquipmentPortDirection::Output {
            return Some("port directions are incompatible");
        }
        if matches!((&self.resource_id, &end.resource_id), (Some(a), Some(b)) if a != b) {
            return Some("port resources are incompatible");
        }
        None
    }
}

/// Validate visual endpoint pins through the kit geometry shared by package consumers.
/// The consumer supplies only placements it has accepted.
pub(crate) fn validate_connector_pins(
    layout: &serde_json::Value,
    size: UVec2,
    mut resolve: impl FnMut(&studio_pkg::ConnectorPin) -> Option<(u32, u32, u8, EquipmentSpec)>,
) -> Result<(), String> {
    use studio_pkg::{ConnectorKind, ConnectorPin, ConnectorRow};

    const PIN_SNAP_EPSILON: f32 = 1e-4;
    if let Some(v) = studio_pkg::connector_pin_verdicts(layout, size.x, size.y).into_iter().next() {
        return Err(format!("{}: {}", v.id, v.reason));
    }
    let Some(rows) = layout.get("connectors").and_then(serde_json::Value::as_array) else { return Ok(()) };
    for (index, value) in rows.iter().enumerate().filter(|(_, value)| value.get("pins").is_some()) {
        let fail = |reason: &str| format!("connector.pins: connector {}: {reason}", index + 1);
        let row: ConnectorRow = serde_json::from_value(value.clone()).map_err(|err| fail(&err.to_string()))?;
        let Some([start, end]) = row.pins else { return Err(fail("missing pins")) };
        let want = match ConnectorKind::from_str(&row.kind) {
            Some(ConnectorKind::PipeRun | ConnectorKind::PipeRack) => EquipmentPortKind::Pipe,
            Some(ConnectorKind::Conveyor) => EquipmentPortKind::Conveyor,
            Some(ConnectorKind::RailSpur) => EquipmentPortKind::Rail,
            Some(ConnectorKind::Cable) => EquipmentPortKind::Power,
            None => return Err(fail("unknown connector kind")),
        };
        let mut port_at = |pin: ConnectorPin, [px, py]: [f32; 2]| {
            let (x, y, turn, spec) = resolve(&pin)
                .ok_or_else(|| fail(&format!("instance {:?} has no accepted equipment placement", pin.instance_id)))?;
            let mut ports = spec.ports.iter().filter(|port| port.id == pin.port_id);
            let port = ports.next().filter(|_| ports.next().is_none())
                .ok_or_else(|| fail(&format!("stale or ambiguous port {:?}", pin.port_id)))?;
            if port.kind != want {
                return Err(fail("pinned port kind is incompatible with the run"));
            }
            let (lx, ly) = spec.rotate_local(port.local_m.0, port.local_m.1, turn);
            let anchor = Vec2::new(x as f32 + lx / EQUIPMENT_BAY_M, y as f32 + ly / EQUIPMENT_BAY_M);
            if anchor.distance(Vec2::new(px, py)) > PIN_SNAP_EPSILON {
                return Err(fail("run endpoint is no longer snapped to its pinned port"));
            }
            Ok(port.clone())
        };
        let start = port_at(start, row.points[0])?;
        let end = port_at(end, row.points[row.points.len() - 1])?;
        if let Some(problem) = start.pair_problem(&end) {
            return Err(fail(problem));
        }
    }
    Ok(())
}

#[cfg(test)]
mod port_semantics_tests {
    use super::*;

    #[test]
    fn legacy_and_semantic_port_records_deserialize_and_compare() {
        let legacy: EquipmentPortSpec = ron::from_str(
            r#"(id:"feed",local_m:(1.0,2.0,3.0),kind:Pipe,facing:West)"#,
        ).unwrap();
        assert_eq!(legacy.direction, EquipmentPortDirection::Unspecified);
        assert_eq!(legacy.capacity_per_tick, None);
        let start: EquipmentPortSpec = ron::from_str(
            r#"(id:"out",local_m:(1.0,2.0,3.0),kind:Pipe,facing:East,direction:output,resource_id:Some("oil"),capacity_per_tick:Some(2.0),clearance_m:Some(0.5))"#,
        ).unwrap();
        let end: EquipmentPortSpec = ron::from_str(
            r#"(id:"in",local_m:(0.0,2.0,3.0),kind:Pipe,facing:West,direction:input,resource_id:Some("oil"))"#,
        ).unwrap();
        assert_eq!(start.pair_problem(&end), None);
        assert_eq!(end.pair_problem(&start), Some("port directions are incompatible"));
        assert_eq!(start.pair_problem(&legacy), None);
        assert_eq!(start.pair_problem(&EquipmentPortSpec {
            resource_id: Some("water".into()), ..end.clone()
        }), Some("port resources are incompatible"));
        assert_eq!(EquipmentPortSpec { capacity_per_tick: Some(f32::NAN), ..start.clone() }.metadata_problem(),
            Some("capacity must be finite and positive"));
        assert_eq!(EquipmentPortSpec { clearance_m: Some(-1.0), ..start.clone() }.metadata_problem(),
            Some("clearance must be finite and nonnegative"));
        let duplicate = EquipmentSpec {
            piece_id: "test".into(), footprint_bays: (1, 1), mount: EquipmentMount::Ground,
            ports: vec![start.clone(), start],
        };
        assert!(duplicate.ports_problem(Some(4.0)).unwrap().contains("duplicate"));
    }
}

/// The placement-relevant part of a kit piece (footprint, mount, ports). Read from the same
/// `process_kits/*.ron` files as the render-side kit book; other fields are ignored.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct EquipmentSpec {
    pub piece_id: String,
    pub footprint_bays: (u32, u32),
    pub mount: EquipmentMount,
    #[serde(default)]
    pub ports: Vec<EquipmentPortSpec>,
}

impl EquipmentSpec {
    /// Validate per-piece IDs, local positions and semantic metadata for every reader.
    #[must_use]
    pub fn ports_problem(&self, height_m: Option<f32>) -> Option<String> {
        let mut ids = HashSet::new();
        let (w, d) = self.footprint_bays;
        for port in &self.ports {
            if let Some(reason) = port.metadata_problem() {
                return Some(format!("port {}: {reason}", port.id));
            }
            if !port.id.is_empty() && !ids.insert(port.id.as_str()) {
                return Some(format!("duplicate port ID {}", port.id));
            }
            let (x, y, z) = port.local_m;
            if x > w as f32 * EQUIPMENT_BAY_M + 1e-3 || y > d as f32 * EQUIPMENT_BAY_M + 1e-3
                || height_m.is_some_and(|h| z > h + 1e-3)
            {
                return Some(format!("port {} leaves the piece", port.id));
            }
        }
        None
    }
    /// Rotated footprint in bays for `turn` clockwise quarter turns.
    #[must_use]
    pub fn footprint(&self, turn: u8) -> (u32, u32) {
        let (w, d) = self.footprint_bays;
        if turn % 2 == 1 { (d, w) } else { (w, d) }
    }
    /// Kit-local plan metres -> rotated local metres inside the rotated footprint (Studio
    /// `rotate_point`, clockwise turns).
    #[must_use]
    pub fn rotate_local(&self, x: f32, y: f32, turn: u8) -> (f32, f32) {
        let d0 = self.footprint_bays.1 as f32 * EQUIPMENT_BAY_M;
        let w0 = self.footprint_bays.0 as f32 * EQUIPMENT_BAY_M;
        let (mut x, mut y, mut d, mut w) = (x, y, d0, w0);
        for _ in 0..turn % 4 {
            (x, y) = (d - y, x);
            (w, d) = (d, w);
        }
        let _ = w;
        (x, y)
    }
}

#[derive(Deserialize)]
struct EquipmentSpecFile {
    pieces: Vec<KitPlacement>,
    #[serde(default)]
    recipes: Vec<KitRecipe>,
}

// Kit metadata stays with the construction reader. Render geometry has no say in clearance.
#[derive(Deserialize)]
struct KitPlacement {
    piece_id: String,
    footprint_bays: (u32, u32),
    mount: EquipmentMount,
    #[serde(default)]
    ports: Vec<EquipmentPortSpec>,
    #[serde(default)]
    studio_variant_of: String,
    #[serde(default)]
    studio_clearance_bays: u32,
    #[serde(default, deserialize_with = "explicit_radius")]
    studio_variant_clearance_bays: Option<u32>,
    #[serde(default)]
    workers_required: u32,
    #[serde(default)]
    power_draw: f32,
    #[serde(default)]
    rated_capacity_per_tick: Option<f32>,
    #[serde(default)]
    install_cost: u32,
    #[serde(default)]
    install_labour: u32,
    #[serde(default)]
    backup: Option<crate::economy::backup_power::BackupRating>,
}

/// Per-unit equipment numbers from the kit (game design values; Studio reads the same file).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EquipmentNumbers {
    pub workers_required: u32,
    /// Same units as `BuildingDefinition.power_consumption`.
    pub power_draw: f32,
    /// Resource units per sim tick; `None` means the unit has no rate.
    pub rated_capacity_per_tick: Option<f32>,
    pub install_cost: u32,
    pub install_labour: u32,
    /// A generator that carries the plant when the grid does not.
    pub backup: Option<crate::economy::backup_power::BackupRating>,
}

fn explicit_radius<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct KitRecipe {
    target: RecipeTarget,
    #[serde(default)]
    keep_out: Vec<KeepOut>,
    #[serde(default)]
    required: Vec<KitStage>,
    #[serde(default)]
    optional: Vec<KitStage>,
}

#[derive(Deserialize)]
struct KitStage {
    name: String,
    pieces: Vec<String>,
}

/// Process stages a kit recipe names for one catalog id: stage name and the piece ids that
/// provide it. Read by the economy (sim side); never from the render-side kit book.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KitStages {
    pub required: Vec<(String, Vec<String>)>,
    pub optional: Vec<(String, Vec<String>)>,
}

impl KitStages {
    /// Stage name that `piece_id` provides, if any.
    #[must_use]
    pub fn stage_of(&self, piece_id: &str) -> Option<&str> {
        self.required.iter().chain(&self.optional)
            .find(|(_, pieces)| pieces.iter().any(|p| p == piece_id))
            .map(|(name, _)| name.as_str())
    }
}

#[derive(Deserialize)]
enum RecipeTarget {
    Catalog(String),
    Subcategory(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct KeepOut {
    piece_id: String,
    radius_bays: u32,
}

#[derive(Debug)]
struct Clearance {
    source: String,
    default: u32,
    override_bays: Option<u32>,
}

/// Piece placement specs by id (construction side). A file that fails to parse is reported and
/// leaves the other families working (PK-0 failure rule).
#[derive(Resource, Default, Debug)]
pub struct EquipmentSpecBook {
    pub pieces: HashMap<String, EquipmentSpec>,
    clearances: HashMap<String, Clearance>,
    recipes: HashMap<String, HashMap<String, u32>>,
    kit_stages: HashMap<String, KitStages>,
    numbers: HashMap<String, EquipmentNumbers>,
    pub errors: Vec<String>,
}

impl EquipmentSpecBook {
    /// Required and optional process stages of the kit recipe for a base catalog id.
    #[must_use]
    pub fn kit_stages(&self, catalog_id: &str) -> Option<&KitStages> {
        self.kit_stages.get(catalog_id)
    }

    /// Backup generator rating of a piece, if it is one.
    #[must_use]
    pub fn backup(&self, piece_id: &str) -> Option<crate::economy::backup_power::BackupRating> {
        self.numbers.get(piece_id)?.backup
    }

    /// Install cost and labour summed over placed piece ids (unknown ids add nothing).
    #[must_use]
    pub fn install_totals<'a>(&self, piece_ids: impl IntoIterator<Item = &'a str>) -> (u32, u32) {
        piece_ids.into_iter().filter_map(|id| self.numbers.get(id)).fold((0, 0), |(c, l), n| {
            (c.saturating_add(n.install_cost), l.saturating_add(n.install_labour))
        })
    }

    pub fn load_dir(dir: &std::path::Path) -> Self {
        let mut book = Self::default();
        let Ok(entries) = std::fs::read_dir(dir) else {
            book.errors.push(format!("{} not found", dir.display()));
            return book;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ron"))
            .collect();
        files.sort();
        for path in files {
            match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| ron::from_str::<EquipmentSpecFile>(&t).map_err(|e| e.to_string()))
            {
                Ok(file) => {
                    for recipe in file.recipes {
                        if let RecipeTarget::Catalog(id) = recipe.target {
                            if !recipe.required.is_empty() || !recipe.optional.is_empty() {
                                let conv = |v: Vec<KitStage>| v.into_iter().map(|s| (s.name, s.pieces)).collect();
                                book.kit_stages.insert(id.clone(), KitStages {
                                    required: conv(recipe.required),
                                    optional: conv(recipe.optional),
                                });
                            }
                            book.recipes.insert(id, recipe.keep_out.into_iter()
                                .map(|rule| (rule.piece_id, rule.radius_bays)).collect());
                        }
                    }
                    for piece in file.pieces {
                        let (w, d) = piece.footprint_bays;
                        if (1..=24).contains(&w) && (1..=24).contains(&d) {
                            let spec = EquipmentSpec {
                                piece_id: piece.piece_id.clone(), footprint_bays: (w, d),
                                mount: piece.mount, ports: piece.ports,
                            };
                            if let Some(reason) = spec.ports_problem(None) {
                                book.errors.push(format!("{}: {}: {reason}", path.display(), piece.piece_id));
                                continue;
                            }
                            let id = piece.piece_id;
                            book.numbers.insert(id.clone(), EquipmentNumbers {
                                workers_required: piece.workers_required,
                                power_draw: piece.power_draw,
                                rated_capacity_per_tick: piece.rated_capacity_per_tick,
                                install_cost: piece.install_cost,
                                install_labour: piece.install_labour,
                                backup: piece.backup,
                            });
                            book.clearances.insert(id.clone(), Clearance {
                                source: if piece.studio_variant_of.is_empty() { id.clone() } else { piece.studio_variant_of },
                                default: piece.studio_clearance_bays,
                                override_bays: piece.studio_variant_clearance_bays,
                            });
                            book.pieces.insert(id, spec);
                        }
                    }
                }
                Err(e) => book.errors.push(format!("{}: {e}", path.display())),
            }
        }
        // A custom copy of a piece does the same job as the piece it was made from (Studio
        // `study_equipment._library` applies the same rule).
        let mut copies: Vec<_> = book.clearances.iter()
            .filter(|(id, c)| **id != c.source)
            .map(|(id, c)| (id.clone(), c.source.clone()))
            .collect();
        copies.sort();
        for stages in book.kit_stages.values_mut() {
            for (_, pieces) in stages.required.iter_mut().chain(&mut stages.optional) {
                pieces.extend(copies.iter().filter(|(_, source)| pieces.contains(source)).map(|(id, _)| id.clone()).collect::<Vec<_>>());
            }
        }
        book
    }
    pub fn load_default() -> Self {
        Self::load_dir(std::path::Path::new("assets/configs/buildings/process_kits"))
    }
}

/// One placed row in package bay coordinates (corner of the rotated footprint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentRowRef<'a> {
    pub piece_id: &'a str,
    pub x: u32,
    pub y: u32,
    pub turn: u8,
}

/// The package a row is checked against (unrotated package space).
pub struct EquipmentPlot<'a> {
    /// Package size in bays.
    pub size: UVec2,
    /// Built bays and their floors (absent = open ground).
    pub floors: &'a HashMap<(u32, u32), u32>,
    /// Open bay in front of each hinted entrance; ground equipment never stands there.
    pub approaches: &'a HashSet<(u32, u32)>,
    /// Authored variant tile mask (library footprint). `Some` = every covered bay and port must
    /// lie on an occupied tile; `None` = the plot rectangle only (draft packages).
    pub tile_mask: Option<&'a super::building_catalog::FootprintMatrix>,
}

/// Approach bay per hinted entrance (`entrance_face` 0..3 = +x, +y, -x, -y; Studio `SIDES`).
#[must_use]
pub fn door_approach_bays(doors: impl IntoIterator<Item = (u32, u32, u32)>) -> HashSet<(u32, u32)> {
    const SIDES: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    doors
        .into_iter()
        .filter_map(|(x, y, face)| {
            let (dx, dy) = SIDES.get(face as usize)?;
            let ax = u32::try_from(x as i32 + dx).ok()?;
            let ay = u32::try_from(y as i32 + dy).ok()?;
            Some((ax, ay))
        })
        .collect()
}

/// Rows a draft package lacks to fill whole tiles. Readers pad at the rear (-y) so the street
/// row stays on the front tile edge, like the canonical export.
#[must_use]
pub fn rear_pad_bays(depth_bays: u32) -> u32 {
    depth_bays.div_ceil(4) * 4 - depth_bays
}

fn tile_occupied(mask: &super::building_catalog::FootprintMatrix, bay: (u32, u32), pad: u32) -> bool {
    let (tx, ty) = (bay.0 / 4, (bay.1 + pad) / 4);
    tx < mask.width && ty < mask.depth && mask.cells.get((ty * mask.width + tx) as usize).is_some_and(|&c| c != 0)
}

/// Why each row cannot stand where it is (`None` = valid), in row order. Mirrors the Studio's
/// `study_equipment.placement_problem` (off plot, overlap, mount, flat roof, door approach) and
/// adds the engine checks: every covered bay and every rotated port on an occupied tile of the
/// variant mask. An overlap fails the later row. Reasons name the piece and bay coordinates.
#[must_use]
pub fn equipment_row_problems(
    plot: &EquipmentPlot<'_>,
    rows: &[EquipmentRowRef<'_>],
    specs: &HashMap<String, EquipmentSpec>,
) -> Vec<Option<String>> {
    let mut taken: HashMap<(u32, u32), &str> = HashMap::new();
    let pad = rear_pad_bays(plot.size.y);
    rows.iter()
        .map(|row| {
            let at = format!("{} at bay ({},{}) turn {}", row.piece_id, row.x, row.y, row.turn);
            let Some(spec) = specs.get(row.piece_id) else {
                return Some(format!("{at}: piece is not in the kit library"));
            };
            if let Some(reason) = spec.ports_problem(None) {
                return Some(format!("{at}: {reason}"));
            }
            let (w, d) = spec.footprint(row.turn);
            if row.turn > 3 || row.x.saturating_add(w) > plot.size.x || row.y.saturating_add(d) > plot.size.y {
                return Some(format!(
                    "{at}: needs {w}x{d} bays and runs off the {}x{} plot",
                    plot.size.x, plot.size.y
                ));
            }
            let covered: Vec<(u32, u32)> = (row.y..row.y + d)
                .flat_map(|y| (row.x..row.x + w).map(move |x| (x, y)))
                .collect();
            if let Some(mask) = plot.tile_mask {
                if let Some(&(bx, by)) = covered.iter().find(|&&b| !tile_occupied(mask, b, pad)) {
                    return Some(format!("{at}: bay ({bx},{by}) lies on empty tile ({},{})", bx / 4, (by + pad) / 4));
                }
            }
            if let Some((bay, other)) = covered.iter().find_map(|b| taken.get(b).map(|o| (*b, *o))) {
                return Some(format!("{at}: overlaps {other} at bay ({},{})", bay.0, bay.1));
            }
            let built: Vec<u32> = covered.iter().map(|b| plot.floors.get(b).copied().unwrap_or(0)).collect();
            let on_roof = built.iter().all(|&f| f > 0);
            let on_ground = built.iter().all(|&f| f == 0);
            match spec.mount {
                EquipmentMount::Ground if !on_ground => return Some(format!("{at}: stands on open ground only")),
                EquipmentMount::Roof if !on_roof => return Some(format!("{at}: needs floors under every bay")),
                EquipmentMount::Either if !(on_roof || on_ground) => {
                    return Some(format!("{at}: straddles a roof edge"));
                }
                _ => {}
            }
            if on_roof && built.iter().any(|&f| f != built[0]) {
                return Some(format!("{at}: needs a flat roof"));
            }
            if on_ground {
                if let Some(b) = covered.iter().find(|b| plot.approaches.contains(b)) {
                    return Some(format!("{at}: blocks the door approach at bay ({},{})", b.0, b.1));
                }
            }
            for port in &spec.ports {
                let (px, py) = spec.rotate_local(port.local_m.0, port.local_m.1, row.turn);
                let (wm, dm) = (w as f32 * EQUIPMENT_BAY_M, d as f32 * EQUIPMENT_BAY_M);
                if !(px.is_finite() && py.is_finite()) || px < -1e-3 || py < -1e-3 || px > wm + 1e-3 || py > dm + 1e-3 {
                    return Some(format!("{at}: port {} leaves the piece", port.id));
                }
                let bay = (
                    row.x + ((px / EQUIPMENT_BAY_M) as u32).min(w - 1),
                    row.y + ((py / EQUIPMENT_BAY_M) as u32).min(d - 1),
                );
                if plot.tile_mask.is_some_and(|m| !tile_occupied(m, bay, pad)) {
                    return Some(format!("{at}: port {} at bay ({},{}) lies on an empty tile", port.id, bay.0, bay.1));
                }
            }
            for b in covered {
                taken.insert(b, row.piece_id);
            }
            None
        })
        .collect()
}

/// Minimal package view for the construction-side verdict (`building_bays.json`).
#[derive(Deserialize)]
struct BaysForEquipment {
    width: u32,
    depth: u32,
    cells: Vec<BayForEquipment>,
    #[serde(default)]
    equipment: Vec<RowForEquipment>,
}
#[derive(Deserialize)]
struct BayForEquipment {
    x: u32,
    y: u32,
    floors: u32,
    #[serde(default)]
    entrance_face: Option<u32>,
    #[serde(default)]
    door_hint: Option<String>,
}
#[derive(Deserialize)]
struct RowForEquipment {
    piece_id: String,
    x: u32,
    y: u32,
    turn: u8,
    #[serde(default)]
    instance_id: Option<String>,
}

impl EquipmentSpecBook {
    /// Validate the immutable design once, before registering any playable revision.
    /// All quarter turns and reflections preserve this square distance in bay space.
    pub(super) fn validate_clearance(
        &self, layout: &serde_json::Value, role: &str, recipe_id: Option<&str>,
        mask: &super::building_catalog::FootprintMatrix,
    ) -> Result<(), String> {
        if layout.get("equipment").is_none()
            && !layout["connectors"].as_array().is_some_and(|rows| rows.iter().any(|row| row.get("pins").is_some())) {
            return Ok(());
        }
        let plan = BaysForEquipment::deserialize(layout).map_err(|e| e.to_string())?;
        let rules = self.recipes.get(recipe_id.unwrap_or(role));
        if recipe_id.is_some() && rules.is_none() {
            return Err(format!("unknown equipment recipe for {role}"));
        }
        let floors: HashMap<_, _> = plan.cells.iter().map(|c| ((c.x, c.y), c.floors)).collect();
        let approaches = door_approach_bays(plan.cells.iter().filter_map(|c| {
            c.entrance_face.map(|face| (c.x, c.y, face))
        }));
        let plot = EquipmentPlot {
            size: UVec2::new(plan.width, plan.depth),
            floors: &floors,
            approaches: &approaches,
            tile_mask: Some(mask),
        };
        let rows: Vec<_> = plan.equipment.iter().map(|r| EquipmentRowRef {
            piece_id: &r.piece_id, x: r.x, y: r.y, turn: r.turn,
        }).collect();
        if let Some(reason) = equipment_row_problems(&plot, &rows, &self.pieces).into_iter().flatten().next() {
            return Err(reason);
        }
        validate_connector_pins(layout, plot.size, |pin| {
            let row = plan.equipment.iter().find(|row| row.instance_id.as_deref() == Some(pin.instance_id.as_str())
                && row.piece_id == pin.piece_id)?;
            Some((row.x, row.y, row.turn, self.pieces.get(&row.piece_id)?.clone()))
        })?;
        let mut occupied = HashMap::<(u32, u32, u32), &str>::new();
        let mut reserved = HashMap::<(u32, u32, u32), (&str, u32)>::new();
        for r in &plan.equipment {
            let id = r.piece_id.as_str();
            let Some(spec) = self.pieces.get(id) else {
                return Err(format!("cannot resolve clearance for unknown piece {id}"));
            };
            let rule = &self.clearances[id];
            let radius = rule.override_bays
                .or_else(|| rules.and_then(|m| m.get(&rule.source).copied()))
                .unwrap_or(rule.default);
            let (w, d) = spec.footprint(r.turn);
            if radius > 12 || r.turn > 3 || r.x.saturating_add(w) > plan.width
                || r.y.saturating_add(d) > plan.depth {
                return Err(format!("invalid clearance or placement for {id} at ({},{})", r.x, r.y));
            }
            let level = floors.get(&(r.x, r.y)).copied().unwrap_or(0);
            for y in r.y..r.y + d {
                for x in r.x..r.x + w {
                    if let Some((other, gap)) = reserved.get(&(x, y, level)) {
                        return Err(format!("{id} at ({x},{y}) enters {other} clearance ({gap} bays)"));
                    }
                }
            }
            for y in r.y.saturating_sub(radius)..(r.y + d + radius).min(plan.depth) {
                for x in r.x.saturating_sub(radius)..(r.x + w + radius).min(plan.width) {
                    let key = (x, y, level);
                    if (r.x..r.x + w).contains(&x) && (r.y..r.y + d).contains(&y) {
                        occupied.insert(key, id);
                        continue;
                    }
                    if level == 0 && floors.get(&(x, y)).copied().unwrap_or(0) > 0 {
                        return Err(format!("{id} needs {radius} clear bays, building at ({x},{y})"));
                    }
                    if let Some(other) = occupied.get(&key) {
                        return Err(format!("{other} at ({x},{y}) enters {id} clearance ({radius} bays)"));
                    }
                    reserved.insert(key, (id, radius));
                }
            }
        }
        Ok(())
    }
}

/// Package-level verdict from raw `building_bays.json`: the first equipment problem against
/// the variant mask, or `None`. Errors in the package itself are left to the package readers.
#[cfg(test)]
#[must_use]
pub fn package_equipment_problem(
    bays: &serde_json::Value,
    tile_mask: Option<&super::building_catalog::FootprintMatrix>,
    specs: &HashMap<String, EquipmentSpec>,
) -> Option<String> {
    package_equipment_problems(bays, tile_mask, specs).into_iter().next()
}

/// Every rejected row of a package, in row order (PK-0: each is skipped, never the variant).
#[must_use]
pub fn package_equipment_problems(
    bays: &serde_json::Value,
    tile_mask: Option<&super::building_catalog::FootprintMatrix>,
    specs: &HashMap<String, EquipmentSpec>,
) -> Vec<String> {
    let Ok(parsed) = serde_json::from_value::<BaysForEquipment>(bays.clone()) else {
        return Vec::new();
    };
    let floors: HashMap<(u32, u32), u32> = parsed.cells.iter().map(|c| ((c.x, c.y), c.floors)).collect();
    let approaches = door_approach_bays(parsed.cells.iter().filter_map(|c| {
        c.door_hint.as_ref().and(c.entrance_face).map(|f| (c.x, c.y, f))
    }));
    let rows: Vec<EquipmentRowRef<'_>> = parsed
        .equipment
        .iter()
        .map(|r| EquipmentRowRef { piece_id: &r.piece_id, x: r.x, y: r.y, turn: r.turn })
        .collect();
    let plot = EquipmentPlot {
        size: UVec2::new(parsed.width, parsed.depth),
        floors: &floors,
        approaches: &approaches,
        tile_mask,
    };
    equipment_row_problems(&plot, &rows, specs).into_iter().flatten().collect()
}

/// Skipped equipment rows per Studio package id (PK-0: a bad row is skipped, logged once at
/// registry load and reported; the variant still places). Folded into [`StudioEntrances`];
/// preview shows it as a non-blocking warning. Footprint-level problems (mask mismatch,
/// frontage, reserved space) stay hard rejects elsewhere.
#[derive(Default, Debug)]
pub struct StudioEquipmentVerdicts(pub HashMap<String, String>);

impl StudioEquipmentVerdicts {
    /// Check the live floor plan of each Studio variant against its registry mask.
    pub fn load(registry: &super::BuildingDefinitionRegistry, specs: &EquipmentSpecBook) -> Self {
        let mut out = HashMap::new();
        for (id, def) in &registry.by_id {
            if super::building_definitions::studio_variant_base_id(id).is_none() {
                continue;
            }
            let package = std::path::Path::new("assets/buildings/studio").join(id);
            let path = super::building_definitions::live_layout_path(registry, &package, id);
            let Some(bays) = std::fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            else {
                continue;
            };
            let mask = def.footprint.is_non_rectangular().then_some(&def.footprint);
            let skipped = package_equipment_problems(&bays, mask, &specs.pieces);
            if !skipped.is_empty() {
                let reason = skipped.join("; ");
                warn!("Studio variant {id}: equipment rows skipped: {reason}");
                out.insert(id.clone(), reason);
            }
        }
        Self(out)
    }
}

/// Preview warning prefix when some of a Studio package's equipment rows are skipped.
pub const EQUIPMENT_PLACEMENT_WARNING: &str = "equipment_placement";

/// Frontage as `studio_promote.write_frontage` emits it for a refinery: 16 x 12 bays (4 x 3
/// tiles), a full street row, doors at bays 5 and 11, span 2. Without a `primary` flag the
/// door nearest the facade centre (bay 5) leads.
#[cfg(test)]
pub(crate) fn promoted_refinery_frontage() -> serde_json::Value {
    let mut cells: Vec<_> = (0..16u32)
        .map(|x| {
            let face = (x == 5 || x == 11).then_some(1u32);
            serde_json::json!({"x": x, "y": 11, "entrance_face": face})
        })
        .collect();
    cells.extend((0..16u32).map(|x| serde_json::json!({"x": x, "y": 0, "entrance_face": null})));
    serde_json::json!({"width": 16, "depth": 12, "span": 2, "cells": cells})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_reservation_replacement_rejects_other_owner_atomically() {
        let hard = IVec2::new(4, 5);
        let soft = IVec2::new(5, 5);
        let tie = IVec2::new(6, 5);
        let conflict = IVec2::new(7, 5);
        let connection = AccessClaim::Connection {
            tie_id: "loading".into(),
            service: AccessService::Vehicle,
            facing: IVec2::X,
        };
        let mut book = DoorApproachBook::default();
        book.reserve(8, vec![conflict]);
        book.replace_claims(7, vec![
            (hard, AccessClaim::Hard),
            (soft, AccessClaim::Soft),
            (tie, connection.clone()),
        ]).unwrap();
        assert_eq!(
            book.replace_claims(7, vec![(tie, AccessClaim::Hard), (conflict, AccessClaim::Soft)]),
            Err(conflict),
        );
        assert_eq!(book.claim_at(hard).unwrap().claim, AccessClaim::Hard);
        assert_eq!(book.claim_at(soft).unwrap().claim, AccessClaim::Soft);
        assert_eq!(book.claim_at(tie).unwrap().claim, connection);
        assert_eq!(book.reserved_by(conflict), Some(8));
        book.release(7);
        assert!([hard, soft, tie].iter().all(|&tile| book.claim_at(tile).is_none()));
        assert_eq!(book.reserved_by(conflict), Some(8));
    }
    #[test]
    fn studio_promoted_refinery_leads_with_the_central_door_unless_flagged_primary() {
        let doors = DoorLayout::parse(promoted_refinery_frontage()).unwrap();
        assert_eq!(doors.size, UVec2::new(16, 12));
        assert_eq!(doors.spans, vec![(5, 4, 2), (11, 10, 2)]);
        let mut flagged = promoted_refinery_frontage();
        flagged["cells"][11]["primary"] = serde_json::json!(true);
        assert_eq!(DoorLayout::parse(flagged).unwrap().spans[0], (11, 10, 2));
    }
    fn layout(span: u32) -> serde_json::Value {
        serde_json::json!({"width":8,"depth":4,"span":span,"cells":[{"x":2,"y":3},{"x":3,"y":3,"entrance_face":1},{"x":4,"y":3},{"x":5,"y":3,"entrance_face":1}]})
    }
    #[test]
    fn studio_doors_reserve_whole_spans_and_follow_rotation() {
        let doors = DoorLayout::parse(layout(2)).unwrap();
        assert_eq!(doors.spans, vec![(3, 2, 2), (5, 4, 2)]);
        for turns in 0..4 {
            let (width, depth) = if turns % 2 == 0 { (2, 1) } else { (1, 2) };
            let site = doors
                .placed(
                    BuildSiteTile { x: 5, z: 6 },
                    FootprintTiles { width, depth },
                    turns,
                    false,
                )
                .unwrap();
            assert_eq!(site.spans[0][0].distance(site.spans[0][1]), 0.5);
            assert_eq!(
                site.approach().unwrap(),
                [
                    Vec2::new(5.5, 7.5),
                    Vec2::new(4.5, 6.5),
                    Vec2::new(6.5, 5.5),
                    Vec2::new(6.5, 7.5)
                ][turns as usize]
            );
        }
        assert!(DoorLayout::parse(layout(3)).is_err());
    }
    #[test]
    fn door_approach_book_keeps_the_frontage_clear_until_release() {
        let doors = DoorLayout::parse(promoted_refinery_frontage())
            .unwrap()
            .placed(
                BuildSiteTile { x: 50, z: 50 },
                crate::strategic::FootprintTiles { width: 4, depth: 3 },
                0,
                false,
            )
            .unwrap();
        let tiles = doors.approach_tiles();
        assert_eq!(tiles.len(), 2);
        let mut book = DoorApproachBook::default();
        book.reserve(7, tiles.clone());
        assert!(book.footprint_hits_other(&[tiles[0]], 8));
        assert!(!book.footprint_hits_other(&[tiles[0]], 7));
        book.release(7);
        assert!(book.reserved_by(tiles[0]).is_none());
    }

    fn authored_layout() -> serde_json::Value {
        serde_json::json!({
            "width": 7, "depth": 9,
            "cells": [
                {"x": 2, "y": 3}, {"x": 2, "y": 4},
                {"x": 4, "y": 8}, {"x": 5, "y": 8}
            ],
            "access": {
                "version": 1,
                "lot": [-1, 0, 8, 9],
                "doors": [
                    {"id": "edge", "x": 4, "y": 8, "face": 1, "span": 2},
                    {"id": "court", "x": 2, "y": 3, "face": 0, "span": 2, "primary": true}
                ],
                "ties": [
                    {"id": "service", "x": 6, "y": 4, "face": 0, "service": "vehicle"},
                    {"id": "street", "x": 4, "y": 0, "face": 3, "service": "pedestrian", "primary": true},
                    {"id": "direct", "x": 4, "y": 8, "face": 1, "service": "pedestrian"}
                ],
                "routes": [
                    {"id": "walk", "tie_id": "street", "target_id": "court", "cells": [[4,0],[4,1],[4,2],[4,3],[3,3]]},
                    {"id": "turn", "tie_id": "service", "target_id": "loading", "cells": [[6,4],[6,5]]},
                    {"id": "threshold", "tie_id": "direct", "target_id": "edge", "cells": []}
                ],
                "pads": [{"id": "loading", "kind": "loading", "cells": [[6,6],[6,7]]}],
                "reserved_open": [[0,1],[4,0]]
            }
        })
    }

    #[test]
    fn authored_doors_ties_and_open_geometry_follow_all_eight_padded_poses() {
        let layout = DoorLayout::parse(authored_layout()).unwrap();
        let door_starts = [
            (3., 3.),
            (9., 3.),
            (5., 9.),
            (3., 5.),
            (5., 3.),
            (9., 5.),
            (3., 9.),
            (3., 3.),
        ];
        let tie_points = [
            (4.5, 0.),
            (12., 4.5),
            (3.5, 12.),
            (0., 3.5),
            (3.5, 0.),
            (12., 3.5),
            (4.5, 12.),
            (0., 4.5),
        ];
        let door_normals = [
            Vec2::X,
            Vec2::Y,
            Vec2::NEG_X,
            Vec2::NEG_Y,
            Vec2::NEG_X,
            Vec2::NEG_Y,
            Vec2::X,
            Vec2::Y,
        ];
        let reserved_tiles = [
            [(1, 0), (1, 1)],
            [(1, 1), (2, 1)],
            [(0, 1), (0, 2)],
            [(0, 0), (1, 0)],
            [(0, 0), (0, 1)],
            [(1, 0), (2, 0)],
            [(1, 1), (1, 2)],
            [(0, 1), (1, 1)],
        ];
        let origin = BuildSiteTile { x: 11, z: 20 };
        let offset = Vec2::new(11., 20.);
        for i in 0..8 {
            let turns = i % 4;
            let (width, depth) = if turns % 2 == 0 { (2, 3) } else { (3, 2) };
            let site = layout
                .placed(origin, FootprintTiles { width, depth }, turns as u8, i >= 4)
                .unwrap();
            let access = site.authored_access().unwrap();
            let door = &access.doors[0];
            assert_eq!(door.id, "court");
            assert_eq!(door.facing, door_normals[i]);
            assert_eq!(door.span[0], offset + Vec2::from(door_starts[i]) / 4.);
            assert_eq!(door.span[0].distance(door.span[1]), 0.5);
            let tie = &access.ties[0];
            assert_eq!(tie.id, "street");
            assert_eq!(tie.point, offset + Vec2::from(tie_points[i]) / 4.);
            assert_eq!(access.routes[0].cells[0], tie.point - tie.facing * 0.125);
            assert_eq!(access.pads[0].cells.len(), 2);
            assert_eq!(
                access.reserved_open_tiles,
                reserved_tiles[i].map(|(x, y)| IVec2::new(11 + x, 20 + y)),
                "pose {i}",
            );
        }
    }

    #[test]
    fn authored_access_rejects_invalid_spans_ties_and_connectivity() {
        for (pointer, replacement) in [
            ("/access", serde_json::Value::Null),
            ("/access/version", serde_json::json!(2)),
            ("/access/doors/1/span", serde_json::json!(3)),
            ("/access/ties/0/x", serde_json::json!(5)),
            ("/access/ties/0/id", serde_json::json!("court")),
            ("/access/routes/0/cells/2", serde_json::json!([5, 2])),
            ("/access/routes/1/target_id", serde_json::json!("court")),
            ("/access/routes/0/cells", serde_json::json!([])),
            ("/access/pads/0/cells/1", serde_json::json!([6, 8])),
            ("/access/reserved_open/0", serde_json::json!([2, 3])),
        ] {
            let mut invalid = authored_layout();
            *invalid.pointer_mut(pointer).unwrap() = replacement;
            assert!(DoorLayout::parse(invalid).is_err(), "accepted {pointer}");
        }
    }

    #[test]
    fn authored_empty_access_differs_from_a_legacy_layout_without_doors() {
        let legacy = serde_json::json!({"width": 4, "depth": 4, "cells": []});
        let mut authored = legacy.clone();
        authored["access"] = serde_json::json!({
            "version": 1, "lot": [0, 0, 4, 4], "doors": [], "ties": [], "routes": [],
            "pads": [], "reserved_open": []
        });
        let origin = BuildSiteTile { x: 0, z: 0 };
        let footprint = FootprintTiles { width: 1, depth: 1 };
        assert!(
            DoorLayout::parse(legacy)
                .unwrap()
                .placed(origin, footprint, 0, false)
                .is_none()
        );
        let site = DoorLayout::parse(authored)
            .unwrap()
            .placed(origin, footprint, 0, false)
            .unwrap();
        assert!(site.authored_access().unwrap().ties.is_empty());
        assert_eq!(site.approach(), None);
    }
    #[test]
    fn neighbour_footprint_or_blocked_approach_fails_the_shared_placement_check() {
        let origin = BuildSiteTile { x: 50, z: 50 };
        let fp = crate::strategic::FootprintTiles { width: 4, depth: 3 };
        let doors = DoorLayout::parse(promoted_refinery_frontage())
            .unwrap()
            .placed(origin, fp, 0, false)
            .unwrap();
        let tiles = doors.approach_tiles();
        let mut book = DoorApproachBook::default();
        book.reserve(7, tiles.clone());
        let neighbour = footprint_tiles(
            BuildSiteTile {
                x: tiles[0].x as u32,
                z: tiles[0].y as u32,
            },
            crate::strategic::FootprintTiles {
                width: 1,
                depth: 1,
            },
        );
        assert!(book.placement_blocked(&neighbour, 0, &[], |_| false));
        let own = footprint_tiles(origin, fp);
        assert!(book.placement_blocked(&own, 0, &tiles, |tile| tile == tiles[0]));
        assert!(!book.placement_blocked(&own, 7, &tiles, |_| false));
    }

    // ---- D4 / G1: shared equipment placement check ----

    fn spec(id: &str, w: u32, d: u32, mount: EquipmentMount, ports: &[(f32, f32)]) -> EquipmentSpec {
        EquipmentSpec {
            piece_id: id.into(),
            footprint_bays: (w, d),
            mount,
            ports: ports
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| EquipmentPortSpec { id: format!("p{i}"), local_m: (x, y, 1.0), ..Default::default() })
                .collect(),
        }
    }

    fn specs() -> HashMap<String, EquipmentSpec> {
        [
            // 1x3 ground tank, port on the south end (kit-local (2, 0)).
            spec("tank", 1, 3, EquipmentMount::Ground, &[(2.0, 0.0)]),
            spec("vent", 1, 1, EquipmentMount::Roof, &[]),
            spec("pump", 1, 1, EquipmentMount::Either, &[]),
            spec("wide", 2, 1, EquipmentMount::Either, &[]),
            spec("bad_port", 1, 1, EquipmentMount::Ground, &[(9.0, 0.0)]),
        ]
        .into_iter()
        .map(|s| (s.piece_id.clone(), s))
        .collect()
    }

    fn row(piece_id: &str, x: u32, y: u32, turn: u8) -> EquipmentRowRef<'_> {
        EquipmentRowRef { piece_id, x, y, turn }
    }

    #[test]
    fn equipment_check_rejects_rotated_bounds_overlap_mount_roof_and_door_approach() {
        // 8x8 bays; a 2-floor block at x 0..4, y 0..4 and one 3-floor bay at (3, 0).
        let mut floors: HashMap<(u32, u32), u32> =
            (0..4).flat_map(|y| (0..4).map(move |x| ((x, y), 2))).collect();
        floors.insert((3, 0), 3);
        let approaches = door_approach_bays([(1, 3, 1)]); // door on (1,3) facing +y -> (1,4)
        assert_eq!(approaches, HashSet::from([(1, 4)]));
        let plot = EquipmentPlot { size: UVec2::new(8, 8), floors: &floors, approaches: &approaches, tile_mask: None };
        let specs = specs();
        let check = |rows: &[EquipmentRowRef<'_>]| equipment_row_problems(&plot, rows, &specs);

        // Tank 1x3 turned once = 3x1: fits at (5, 7), runs off at (6, 7); turn 0 fits at (7, 5).
        assert_eq!(check(&[row("tank", 5, 7, 1)]), vec![None]);
        assert!(check(&[row("tank", 6, 7, 1)])[0].as_deref().unwrap().contains("runs off the 8x8 plot"));
        assert_eq!(check(&[row("tank", 7, 5, 0)]), vec![None]);
        // Rotated multibay exclusion: a turned tank across (5..8, 6) and an upright one at (6, 5..8).
        let both = check(&[row("tank", 5, 6, 1), row("tank", 6, 5, 0)]);
        assert_eq!(both[0], None);
        assert!(both[1].as_deref().unwrap().contains("overlaps tank at bay (6,6)"), "{both:?}");
        // Mounts.
        assert!(check(&[row("tank", 0, 0, 0)])[0].as_deref().unwrap().contains("open ground"));
        assert!(check(&[row("vent", 6, 6, 0)])[0].as_deref().unwrap().contains("needs floors"));
        assert_eq!(check(&[row("vent", 1, 1, 0)]), vec![None]);
        assert!(check(&[row("wide", 3, 5, 0)]).iter().all(Option::is_none), "all ground");
        assert!(check(&[row("wide", 3, 3, 0)])[0].as_deref().unwrap().contains("straddles"));
        assert!(check(&[row("wide", 2, 0, 0)])[0].as_deref().unwrap().contains("flat roof"));
        // Door approach.
        assert!(check(&[row("pump", 1, 4, 0)])[0].as_deref().unwrap().contains("door approach at bay (1,4)"));
        // Unknown piece and a port outside its piece.
        assert!(check(&[row("nope", 6, 6, 0)])[0].as_deref().unwrap().contains("not in the kit library"));
        assert!(check(&[row("bad_port", 6, 6, 0)])[0].as_deref().unwrap().contains("port p0 leaves the piece"));
    }

    #[test]
    fn equipment_check_keeps_bounds_and_ports_on_occupied_tiles_of_the_variant_mask() {
        // 2x2 tiles (8x8 bays), tile (1, 0) empty.
        let mask = crate::construction::FootprintMatrix { width: 2, depth: 2, cells: vec![1, 0, 1, 1] };
        let floors = HashMap::new();
        let approaches = HashSet::new();
        let plot = EquipmentPlot { size: UVec2::new(8, 8), floors: &floors, approaches: &approaches, tile_mask: Some(&mask) };
        let specs = specs();
        // Upright tank at (5, 4): bays (5, 4..7), tile (1, 1): fine.
        assert_eq!(equipment_row_problems(&plot, &[row("tank", 5, 4, 0)], &specs), vec![None]);
        // Upright tank at (5, 2) reaches into empty tile (1, 0).
        let p = equipment_row_problems(&plot, &[row("tank", 5, 2, 0)], &specs);
        assert!(p[0].as_deref().unwrap().contains("bay (5,2) lies on empty tile (1,0)"), "{p:?}");
        // Tank turned twice: the kit-south port (2, 0) moves to the far end (2, 12) -> last bay.
        let tank = &specs["tank"];
        assert_eq!(tank.rotate_local(2.0, 0.0, 0), (2.0, 0.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 1), (12.0, 2.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 2), (2.0, 12.0));
        assert_eq!(tank.rotate_local(2.0, 0.0, 3), (0.0, 2.0));
        // Turned once at (2, 3): bays (2..5, 3) -> tile (0,0) and (1,0)=empty for bays 4..5.
        let p = equipment_row_problems(&plot, &[row("tank", 2, 3, 1)], &specs);
        assert!(p[0].as_deref().unwrap().contains("empty tile (1,0)"), "{p:?}");
        // Without a mask (draft package) the same row passes.
        let draft = EquipmentPlot { tile_mask: None, ..plot };
        assert_eq!(equipment_row_problems(&draft, &[row("tank", 2, 3, 1)], &specs), vec![None]);
    }

    #[test]
    fn a_custom_flare_still_counts_as_the_refinery_flare() {
        let book = EquipmentSpecBook::load_default();
        let stages = book.kit_stages("industrial_fuel_refinery").expect("refinery recipe");
        assert_eq!(stages.stage_of("flare_stack__flare_stack"), stages.stage_of("flare_stack"));
        assert!(stages.stage_of("flare_stack").is_some());
        assert_eq!(stages.stage_of("flare_stack__deleted"), None, "a deleted copy stays missing");
    }

    #[test]
    fn shipped_kit_ports_stay_inside_their_rotated_piece_at_every_turn() {
        let book = EquipmentSpecBook::load_default();
        assert!(book.errors.is_empty(), "{:?}", book.errors);
        assert!(book.pieces.len() > 10);
        let mut ports = 0;
        for spec in book.pieces.values() {
            for turn in 0..4u8 {
                let (w, d) = spec.footprint(turn);
                for port in &spec.ports {
                    let (x, y) = spec.rotate_local(port.local_m.0, port.local_m.1, turn);
                    assert!(
                        (-1e-3..=w as f32 * 4.0 + 1e-3).contains(&x) && (-1e-3..=d as f32 * 4.0 + 1e-3).contains(&y),
                        "{} port {} turn {turn}: ({x}, {y}) outside {w}x{d}",
                        spec.piece_id,
                        port.id
                    );
                    ports += 1;
                }
            }
        }
        assert!(ports > 0);
    }

    #[test]
    fn package_report_names_the_first_skipped_row_and_entrances_expose_it_by_profile_id() {
        let bays = serde_json::json!({
            "width": 8, "depth": 8,
            "cells": [{"x": 0, "y": 0, "floors": 2}],
            "equipment": [
                {"piece_id": "tank", "x": 2, "y": 2, "turn": 0},
                {"piece_id": "tank", "x": 0, "y": 0, "turn": 0}
            ]
        });
        // PK-0: only the bad row is reported (and skipped); the good tank stays.
        assert_eq!(package_equipment_problems(&bays, None, &specs()).len(), 1);
        assert_eq!(rear_pad_bays(5), 3);
        assert_eq!(rear_pad_bays(8), 0);
        let reason = package_equipment_problem(&bays, None, &specs()).unwrap();
        assert!(reason.starts_with("tank at bay (0,0) turn 0"), "{reason}");
        let entrances = StudioEntrances::default().with_equipment_verdicts(StudioEquipmentVerdicts(
            HashMap::from([("refinery.v1".to_owned(), reason.clone())]),
        ));
        assert_eq!(entrances.equipment_problem("refinery.v1-p2"), Some(reason.as_str()));
        assert_eq!(entrances.equipment_problem("other"), None);
    }
}
