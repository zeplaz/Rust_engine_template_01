//! Voxel-view truck yards: each depot's yard ([`DepotYard`]) as a paved lot on the ground with
//! painted bay lines and a kerb, a gravel storage strip at the back, and the depot's stock stood
//! on it as piles by kind (aggregate heaps, cement pallets, steel beams, fuel drums, crates),
//! sized by amount. Building sites and road works get the same marked lot in gravel for as long as
//! they last, with their crew and material bins ([`super::yard_look`]). The selected yard's kerb is lit. Presentation only: the construction
//! domain owns the layout, the order sim the stock.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{drape, layer, mix64, pixel_world_on, road_height_at, LayerAssets};
use super::road_mesh::FlatTris;
use super::yard_gate_look::{dressed_driveway_tris, gate_spots, push_gate, GateSign};
use super::yard_lights::{YardLightPlace, YardLightPlaces};
use super::yard_look::{beacon_at, mast_at, push_bins, push_boards, push_crew, push_mast, push_truck_service, StripLayout};
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::construction::corridor_works::{is_local_works_cargo, merged_bill, CorridorWorksBook, CorridorWorksSite};
use crate::construction::CorridorNetwork;
use crate::construction::lots::LotPaintGhost;
use crate::construction::site_staging::{
    pad_and_exit, yard_driveways, yard_way_out, DepotYard, DrivewayLeg, LotPlan, SiteAccessTrack, SiteStagingArea, TruckLot, YardTier, YARD_BAY_L, YARD_BAY_W,
};
use crate::economy::logistics::orders::fire_station::{StationBays, StationHall, APRON};
use crate::economy::logistics::orders::{LogisticsOrderSite, LogisticsOrderSiteId, SiteId};
use crate::strategic::SiteFootprint;
use crate::gui::WorldPresentationMode;

/// Gravel lot: loose stone, bays marked in lime instead of paint.
/// Graded earth, and the wheel marks on it.
const EARTH_RGBA: [f32; 4] = [0.40, 0.33, 0.25, 1.0];
const RUT_RGBA: [f32; 4] = [0.31, 0.25, 0.19, 1.0];
const GRAVEL_LOT_RGBA: [f32; 4] = [0.52, 0.49, 0.43, 1.0];
pub(super) const GRAVEL_MARK_RGBA: [f32; 4] = [0.72, 0.70, 0.63, 1.0];
/// Paved lot surface, bay paint and kerb colours.
pub(super) const LOT_RGBA: [f32; 4] = [0.30, 0.31, 0.33, 1.0];
/// Fire station apron: the same dark surface as a road.
const ASPHALT_RGBA: [f32; 4] = [0.13, 0.14, 0.15, 1.0];
pub(super) const PAINT_RGBA: [f32; 4] = [0.92, 0.92, 0.86, 1.0];
pub(super) const KERB_RGBA: [f32; 4] = [0.55, 0.55, 0.52, 1.0];
/// Kerb of the selected depot's yard.
const KERB_SELECTED_RGBA: [f32; 4] = [0.98, 0.82, 0.22, 1.0];
/// Lot ghost that does not fit (blocked tiles / too big).
const GHOST_BAD_RGBA: [f32; 4] = [0.78, 0.22, 0.18, 1.0];
/// The way into a works yard: compacted gravel.
pub(super) const TRACK_RGBA: [f32; 4] = [0.47, 0.44, 0.39, 1.0];
/// Storage strip ground (compacted gravel) and its edge line.
const STORE_RGBA: [f32; 4] = [0.44, 0.41, 0.36, 1.0];
/// Paint line width and kerb width (tile units: ~0.4 m and ~0.5 m).
const PAINT_W: f32 = 0.025;
pub(super) const KERB_W: f32 = 0.03;
/// Draw lift over the ground (flat-tri z above 1.0 lifts by ×4 in `drape`): lot, paint on top.
const LOT_Z: f32 = 1.0005;
const PAINT_Z: f32 = 1.0015;
/// Driveways lie over the kerb they cross.
pub(super) const DRIVE_Z: f32 = 1.002;
/// Kerbs and lines of a driveway, on top of it.
pub(super) const DRIVE_MARK_Z: f32 = 1.003;

#[derive(Component)]
pub struct PixelWorldYardLayer;

#[derive(Default)]
pub(crate) struct YardLayerState {
    key: Option<u64>,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

fn quad(flat: &mut FlatTris, lo: Vec2, hi: Vec2, z: f32, col: [f32; 4]) {
    let base = flat.positions.len() as u32;
    for v in [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)] {
        flat.positions.push([v.x, v.y, z]);
        flat.colors.push(col);
    }
    flat.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Flat triangles for one yard: slab in its surface, storage strip, kerb round it (lit when `selected`), a line
/// either side of every bay.
pub(crate) fn yard_tris(lot: &DepotYard, tier: YardTier, selected: bool, flat: &mut FlatTris) {
    let (ground, paint) = match tier {
        YardTier::Gravel => (GRAVEL_LOT_RGBA, GRAVEL_MARK_RGBA),
        YardTier::Paved => (LOT_RGBA, PAINT_RGBA),
    };
    quad(flat, lot.lo, lot.hi, LOT_Z, ground);
    if lot.store_hi.y > lot.store_lo.y {
        quad(flat, lot.store_lo, lot.store_hi, PAINT_Z, STORE_RGBA);
        quad(flat, lot.store_lo, Vec2::new(lot.store_hi.x, lot.store_lo.y + PAINT_W), PAINT_Z, paint);
    }
    let (lo, hi) = (lot.lo, lot.hi);
    let kerb = if selected { KERB_SELECTED_RGBA } else { KERB_RGBA };
    let kw = if selected { KERB_W * 2.0 } else { KERB_W };
    quad(flat, lo, Vec2::new(hi.x, lo.y + kw), PAINT_Z, kerb);
    quad(flat, Vec2::new(lo.x, hi.y - kw), hi, PAINT_Z, kerb);
    quad(flat, lo, Vec2::new(lo.x + kw, hi.y), PAINT_Z, kerb);
    quad(flat, Vec2::new(hi.x - kw, lo.y), hi, PAINT_Z, kerb);
    for b in &lot.bays {
        let (y0, y1) = (b.y - YARD_BAY_L * 0.5, b.y + YARD_BAY_L * 0.5);
        for x in [b.x - YARD_BAY_W * 0.5, b.x + YARD_BAY_W * 0.5] {
            let x = x.clamp(lo.x + PAINT_W * 0.5, hi.x - PAINT_W * 0.5);
            quad(flat, Vec2::new(x - PAINT_W * 0.5, y0), Vec2::new(x + PAINT_W * 0.5, y1), PAINT_Z, paint);
        }
        // Stop line at the bay head (aisle side).
        quad(flat, Vec2::new(b.x - YARD_BAY_W * 0.5, y1 - PAINT_W), Vec2::new(b.x + YARD_BAY_W * 0.5, y1), PAINT_Z, paint);
    }
}

/// A yard of graded earth: no slab, no kerb, no paint. Darker ruts where trucks stand.
fn bare_yard_tris(lot: &DepotYard, selected: bool, flat: &mut FlatTris) {
    let edge = if selected { KERB_SELECTED_RGBA } else { TRACK_RGBA };
    quad(flat, lot.lo, lot.hi, LOT_Z, edge);
    quad(flat, lot.lo + KERB_W * 2.0, lot.hi - KERB_W * 2.0, PAINT_Z, EARTH_RGBA);
    for b in &lot.bays {
        for x in [-0.25, 0.25] {
            let rut = Vec2::new(b.x + YARD_BAY_W * x, b.y);
            let half = Vec2::new(PAINT_W, YARD_BAY_L * 0.5);
            quad(flat, rut - half, rut + half, PAINT_Z * 1.2, RUT_RGBA);
        }
    }
}

/// The lot tool's ghost: the lot it would lay (lit kerb, bays) when it fits, a red slab when not.
pub(crate) fn ghost_tris(plan: &LotPlan, tier: YardTier, fits: bool, flat: &mut FlatTris) {
    let Some(lot) = DepotYard::over(&plan.tiles()) else { return };
    if fits {
        yard_tris(&lot, tier, true, flat);
    } else {
        quad(flat, lot.lo, lot.hi, PAINT_Z, GHOST_BAD_RGBA);
    }
}

/// Half width of the gravel way into a works yard (tile units): 8 m across.
const TRACK_HALF_W: f32 = 0.25;

/// The cleared way from the road's edge to a works yard: bare gravel, square into the pad.
/// `road_half`: half the drawn width of the road (tile units).
pub(crate) fn track_tris(track: &SiteAccessTrack, road_half: f32, flat: &mut FlatTris) {
    let [road, inside, ..] = track.waypoints[..] else { return };
    let Some(way) = (inside - road).try_normalize() else { return };
    // The way comes in at the middle of an edge tile of the pad.
    let edge = inside - way * (0.5 / way.abs().max_element());
    let (from, side) = (road + way * road_half, way.perp() * TRACK_HALF_W);
    if (edge - from).dot(way) > 0.0 {
        slab(flat, [from - side, edge - side, edge + side, from + side], TRACK_RGBA);
    }
}

/// Half width of a driveway (tile units): 6 m across, and 10 m where it meets the road.
pub(super) const DRIVE_HALF_W: f32 = 0.19;
const DRIVE_FLARE_HALF_W: f32 = 0.32;
/// Length of the wider end at the road (tile units).
pub(super) const DRIVE_FLARE_L: f32 = 0.2;

/// A driveway leg as drawn.
pub(super) struct DriveRun {
    pub from: Vec2,
    pub to: Vec2,
    pub way: Vec2,
    /// Length of the wider end at the road; 0 away from it.
    pub flare: f32,
}

impl DriveRun {
    /// From the edge of the road to over the yard's kerb. `None` when the road reaches that far.
    pub fn of(leg: &DrivewayLeg, road_half: impl Fn(Vec2) -> f32) -> Option<Self> {
        let way = (leg.to - leg.from).try_normalize()?;
        let to = leg.to + way * if leg.at_yard { KERB_W * 2.0 } else { DRIVE_HALF_W };
        let from = leg.from + way * if leg.at_road { road_half(leg.from) } else { -DRIVE_HALF_W };
        let long = (to - from).dot(way);
        let flare = if leg.at_road { DRIVE_FLARE_L.min(long) } else { 0.0 };
        (long > 0.0).then_some(Self { from, to, way, flare })
    }

    /// The straight part and the wider end, side by side.
    pub fn pieces(&self) -> [[Vec2; 4]; 2] {
        let side = self.way.perp();
        let neck = self.from + self.way * self.flare;
        let piece = |a: Vec2, wa: f32, b: Vec2, wb: f32| [a - side * wa, b - side * wb, b + side * wb, a + side * wa];
        [piece(neck, DRIVE_HALF_W, self.to, DRIVE_HALF_W), piece(self.from, DRIVE_FLARE_HALF_W, neck, DRIVE_HALF_W)]
    }
}

pub(super) fn drive_ground(tier: YardTier) -> [f32; 4] {
    match tier {
        YardTier::Gravel => TRACK_RGBA,
        YardTier::Paved => LOT_RGBA,
    }
}

/// The driveways between a yard and its road, in the yard's own surface: from the edge of the road,
/// where they widen, over the kerb. `road_half`: half the drawn width of the road at a point.
pub(crate) fn driveway_tris(legs: &[DrivewayLeg], tier: YardTier, road_half: impl Fn(Vec2) -> f32, flat: &mut FlatTris) {
    let col = drive_ground(tier);
    for run in legs.iter().filter_map(|leg| DriveRun::of(leg, &road_half)) {
        let [straight, flare] = run.pieces();
        slab_at(flat, straight, DRIVE_Z, col);
        if run.flare > 0.0 {
            slab_at(flat, flare, DRIVE_Z, col);
        }
    }
}

/// Paving round a fire station (tile units).
const STATION_SKIRT: f32 = 0.22;

/// A fire station's paving: a strip round the plot, asphalt from the doors to the edge of the road
/// (`road_half` from its middle, tile units) and a painted lane for every door.
pub(crate) fn forecourt_tris(station: &StationBays, road_half: f32, flat: &mut FlatTris) {
    let StationHall { min, max, out, .. } = station.hall;
    let right = station.hall.right();
    let front = station.hall.front_left();
    let wide = (max - min).dot(right.abs());
    let deep = (max - min).dot(out.abs());
    let at = |a: f32, o: f32| front + right * a + out * o;
    let mut patch = |a: [f32; 2], o: [f32; 2], z: f32, col: [f32; 4]| {
        let (p, q) = (at(a[0], o[0]), at(a[1], o[1]));
        quad(flat, p.min(q), p.max(q), z, col);
    };
    let reach = station.road.map_or(APRON, |r| ((r - front).dot(out) - road_half).max(APRON));
    let skirt = STATION_SKIRT;
    patch([-skirt, 0.0], [-deep - skirt, reach], LOT_Z, LOT_RGBA);
    patch([wide, wide + skirt], [-deep - skirt, reach], LOT_Z, LOT_RGBA);
    patch([0.0, wide], [-deep - skirt, 0.0], LOT_Z, LOT_RGBA);
    patch([0.0, wide], [0.0, reach], LOT_Z, ASPHALT_RGBA);
    let (_, parts) = station.hall.front();
    for k in 1..parts {
        let a = wide * k as f32 / parts as f32;
        patch([a - PAINT_W * 0.5, a + PAINT_W * 0.5], [0.16, reach - 0.06], PAINT_Z, PAINT_RGBA);
    }
}

fn slab(flat: &mut FlatTris, corners: [Vec2; 4], col: [f32; 4]) {
    slab_at(flat, corners, LOT_Z, col);
}

pub(super) fn slab_at(flat: &mut FlatTris, corners: [Vec2; 4], z: f32, col: [f32; 4]) {
    let base = flat.positions.len() as u32;
    for v in corners {
        flat.positions.push([v.x, v.y, z]);
        flat.colors.push(col);
    }
    flat.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// What the yard layer draws (truck-yard presentation reads only).
#[derive(SystemParam)]
pub(crate) struct YardLayerReads<'w, 's> {
    yards: Query<'w, 's, (Entity, &'static DepotYard, Option<&'static YardTier>, Option<&'static DepotSize>)>,
    /// Works sites' laydown pads, drawn only while the site is still being built, and the drop-off
    /// yards of roads and railways under construction.
    pads: Query<
        'w,
        's,
        (
            Entity,
            &'static SiteStagingArea,
            Option<&'static crate::strategic::ConstructionSite>,
            Option<&'static SiteAccessTrack>,
            Option<&'static SiteFootprint>,
            Has<CorridorWorksSite>,
        ),
        (Or<(With<SiteFootprint>, With<CorridorWorksSite>)>, Without<DepotYard>),
    >,
    /// Paved once the building stands (it is an order site from then on).
    stations: Query<'w, 's, &'static StationBays, With<LogisticsOrderSite>>,
    roads: Res<'w, super::roads::PixelWorldRoadSurface>,
    network: Option<Res<'w, CorridorNetwork>>,
    ghost: Option<Res<'w, LotPaintGhost>>,
    focus: Option<Res<'w, crate::gui::HudLogisticsFocus>>,
}

/// Rebuilds the yard mesh when a yard, a pad, the lot ghost or the ground under them changes.
pub(crate) fn sync_pixel_world_yards(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    reads: YardLayerReads,
    mut assets: LayerAssets,
    mut state: Local<YardLayerState>,
) {
    let YardLayerReads { yards, pads, stations, roads, network, ghost, focus } = reads;
    let network = network.as_deref();
    if !pixel_world_on(&mode, &cam, &field) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
        return;
    }
    let q = |v: f32| (v * 64.0).round() as i64 as u64;
    let selected = focus.as_deref().and_then(|f| f.tracked_entity);
    let mut key = mix64(field.ground_revision ^ network.map_or(0, |n| n.revision) << 32);
    for s in &roads.0 {
        key = mix64(key ^ u64::from(s.half_width.to_bits()));
    }
    let mut lots: Vec<(bool, &DepotYard, YardTier, bool)> = yards
        .iter()
        .map(|(e, l, tier, size)| (Some(e) == selected, l, tier.copied().unwrap_or_default(), size == Some(&DepotSize::Yard)))
        .collect();
    lots.sort_by(|a, b| a.1.lo.x.total_cmp(&b.1.lo.x).then(a.1.lo.y.total_cmp(&b.1.lo.y)));
    for (sel, l, tier, _) in &lots {
        key = mix64(key ^ q(l.lo.x) ^ q(l.lo.y) << 16 ^ q(l.hi.x) << 32 ^ q(l.hi.y) << 48 ^ u64::from(*sel) << 63);
        key = mix64(key ^ *tier as u64);
    }
    let ghost_now = ghost.as_deref().and_then(|g| g.plan.map(|p| (p, g.fits(), g.tier)));
    if let Some((p, fits, tier)) = ghost_now {
        key = mix64(key ^ 0x6057 ^ (p.lo.x as u64) << 8 ^ (p.lo.y as u64) << 20 ^ (p.hi.x as u64) << 32 ^ (p.hi.y as u64) << 44 ^ u64::from(fits) << 60 ^ (tier as u64) << 61);
    }
    // A finished building's pad is gone (built over / tidied); only works in progress show one.
    let pads: Vec<(bool, &SiteStagingArea, Option<&SiteAccessTrack>, Option<&SiteFootprint>)> = pads
        .iter()
        .filter(|(_, _, site, ..)| !site.is_some_and(|s| s.phase.is_built()))
        .map(|(e, pad, _, track, own, works)| (Some(e) == selected, pad, track.filter(|_| works), own))
        .collect();
    for (sel, pad, track, _) in &pads {
        key = mix64(key ^ q(pad.centre.x) << 4 ^ q(pad.centre.y) << 28 ^ pad.tiles.len() as u64 ^ u64::from(*sel) << 60);
        for w in track.iter().flat_map(|t| &t.waypoints) {
            key = mix64(key ^ q(w.x) << 32 ^ q(w.y) ^ q(roads.half_width_at(*w)) << 16);
        }
    }
    let mut forecourts: Vec<(&StationBays, f32)> =
        stations.iter().map(|s| (s, s.road.map_or(0.0, |r| roads.half_width_at(r)))).collect();
    forecourts.sort_by(|a, b| a.0.hall.min.x.total_cmp(&b.0.hall.min.x).then(a.0.hall.min.y.total_cmp(&b.0.hall.min.y)));
    for (station, half) in &forecourts {
        let (hall, r) = (station.hall, station.road.unwrap_or_default());
        key = mix64(key ^ q(hall.min.x) ^ q(hall.min.y) << 12 ^ q(hall.max.x) << 24 ^ q(hall.max.y) << 36);
        key = mix64(key ^ q(r.x) ^ q(r.y) << 20 ^ q(*half) << 40);
    }
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);
    let mut flat = FlatTris::default();
    let road_half = |p: Vec2| roads.half_width_at(p);
    for (sel, pad, track, own) in pads {
        if let Some(track) = track {
            track_tris(track, track.waypoints.first().map_or(0.0, |w| roads.half_width_at(*w)), &mut flat);
        }
        if let Some((lot, exit)) = pad_and_exit(pad, track, own, network) {
            yard_tris(&lot, YardTier::Gravel, sel, &mut flat);
            let legs = exit.map(|x| yard_driveways(&lot, &x)).unwrap_or_default();
            driveway_tris(&legs, YardTier::Gravel, road_half, &mut flat);
        }
    }
    for (station, half) in forecourts {
        forecourt_tris(station, half, &mut flat);
    }
    for (sel, l, tier, bare) in lots {
        if bare {
            bare_yard_tris(l, sel, &mut flat);
        } else {
            yard_tris(l, tier, sel, &mut flat);
        }
        if let Some(exit) = yard_way_out(l.lo, l.hi, &[], network) {
            dressed_driveway_tris(l, &exit, tier, road_half, &mut flat);
        }
    }
    if let Some((p, fits, tier)) = ghost_now {
        ghost_tris(&p, tier, fits, &mut flat);
    }
    let buf = drape(&flat.positions, &flat.colors, &flat.indices, |p| road_height_at(field.as_ref(), p));
    let material = state
        .material
        .get_or_insert_with(|| {
            assets.materials.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.95,
                double_sided: true,
                cull_mode: None,
                // Small: a large bias drew the lot over the trucks standing on it.
                depth_bias: 2.0,
                ..default()
            })
        })
        .clone();
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(&mut assets.meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), MeshMaterial3d(material), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((PixelWorldYardLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

// ─────────────────────────── stock piles on the storage strip ───────────────────────────

/// How a kind of cargo is stored in the yard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PileKind {
    /// Loose bulk (gravel, sand, aggregate, coal, ore, earth): a stepped heap.
    Heap,
    /// Bagged / palletised (cement, concrete, bricks): pallets in rows.
    Pallets,
    /// Long stock (steel, rebar, pipe, timber): beams stacked in layers.
    Beams,
    /// Liquids (fuel, oil, diesel): drums.
    Drums,
    /// Everything else: crates.
    Crates,
}

impl PileKind {
    #[must_use]
    pub(crate) fn of(cargo: &str) -> Self {
        let c = cargo.to_ascii_lowercase();
        let has = |w: &[&str]| w.iter().any(|k| c.contains(k));
        if has(&["gravel", "sand", "aggregate", "coal", "ore", "earth", "stone", "soil"]) {
            Self::Heap
        } else if has(&["cement", "concrete", "brick", "bag"]) {
            Self::Pallets
        } else if has(&["steel", "iron", "rebar", "pipe", "timber", "wood", "lumber", "beam", "rail"]) {
            Self::Beams
        } else if has(&["fuel", "oil", "diesel", "petrol", "gasoline", "residue", "lng", "chemical"]) {
            Self::Drums
        } else {
            Self::Crates
        }
    }

    /// Top and side colours.
    fn look(self) -> ([f32; 4], [f32; 4]) {
        let c = |r: f32, g: f32, b: f32| ([r, g, b, 1.0], [r * 0.7, g * 0.7, b * 0.7, 1.0]);
        match self {
            Self::Heap => c(0.52, 0.48, 0.42),
            Self::Pallets => c(0.74, 0.74, 0.72),
            Self::Beams => c(0.40, 0.46, 0.56),
            Self::Drums => c(0.62, 0.20, 0.16),
            Self::Crates => c(0.58, 0.44, 0.26),
        }
    }

    /// One item (m): length, width, height; heaps use the slot instead.
    fn item_m(self) -> Vec3 {
        match self {
            Self::Heap => Vec3::ZERO,
            Self::Pallets => Vec3::new(1.2, 1.2, 1.0),
            Self::Beams => Vec3::new(6.0, 0.35, 0.35),
            Self::Drums => Vec3::new(0.6, 0.6, 0.9),
            Self::Crates => Vec3::new(1.6, 1.6, 1.3),
        }
    }
}

/// Most kinds shown on one storage strip (the biggest stocks; the card lists them all).
pub(crate) const MAX_PILES: usize = 6;
/// Units one drawn item stands for (a pallet, a beam, a drum, a crate).
const UNITS_PER_ITEM: u32 = 5;
/// Layers an item stack may reach.
const MAX_LAYERS: usize = 4;

/// One pile: its kind, slot centre and half size (tile units), items to draw (0 for a heap),
/// heap height (m).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pile {
    pub kind: PileKind,
    pub centre: Vec2,
    pub half: Vec2,
    pub items: usize,
    pub heap_m: f32,
}

/// Lay the biggest stocks out along the storage strip, one slot each.
#[must_use]
pub(crate) fn stock_piles(lot: &DepotYard, stock: &[(String, u32)]) -> Vec<Pile> {
    let mut rows: Vec<&(String, u32)> = stock.iter().filter(|(_, n)| *n > 0).collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    rows.truncate(MAX_PILES);
    let (lo, hi) = (lot.store_lo, lot.store_hi);
    if rows.is_empty() || hi.y <= lo.y {
        return Vec::new();
    }
    let slot_w = (hi.x - lo.x) / rows.len() as f32;
    rows.into_iter()
        .enumerate()
        .map(|(k, (cargo, n))| {
            let centre = Vec2::new(lo.x + (k as f32 + 0.5) * slot_w, (lo.y + hi.y) * 0.5);
            Pile::of(cargo, *n, centre, Vec2::new(slot_w * 0.5 - 0.06, (hi.y - lo.y) * 0.5 - 0.12))
        })
        .collect()
}

impl Pile {
    fn of(cargo: &str, n: u32, centre: Vec2, half: Vec2) -> Self {
        let kind = PileKind::of(cargo);
        Self {
            kind,
            centre,
            half,
            items: if kind == PileKind::Heap { 0 } else { n.div_ceil(UNITS_PER_ITEM) as usize },
            heap_m: (1.0 + 1.6 * (n as f32).max(1.0).log10()).clamp(1.0, 7.0),
        }
    }
}

/// Highest heap that stays in its bin (m).
const BIN_HEAP_M: f32 = 2.6;

/// A temporary yard with its crew: a road works drop-off or a building site's pad.
struct CrewYard {
    lot: DepotYard,
    strip: StripLayout,
    /// Where trucks cross its edge.
    gates: Vec<Vec2>,
    /// `(cargo, units there)`, one bin each; nothing there yet is an empty bin.
    bins: Vec<(String, u32)>,
    road_crew: bool,
    /// Where its trucks call in the order sim.
    site: Option<SiteId>,
}

impl CrewYard {
    fn new(
        area: &SiteStagingArea,
        track: Option<&SiteAccessTrack>,
        own: Option<&SiteFootprint>,
        network: Option<&CorridorNetwork>,
        bins: Vec<(String, u32)>,
        road_crew: bool,
    ) -> Option<Self> {
        let (lot, exit) = pad_and_exit(area, track, own, network)?;
        let gate = track.and_then(|t| t.waypoints.get(1).copied());
        let legs = exit.map(|x| yard_driveways(&lot, &x)).unwrap_or_default();
        let gates = legs.iter().filter(|l| l.at_yard).map(|l| l.to).chain(gate).collect();
        Some(Self { strip: StripLayout::of(&lot, gate)?, lot, gates, bins, road_crew, site: None })
    }

    fn at_site(self, site: Option<SiteId>) -> Self {
        Self { site, ..self }
    }

    fn piles(&self) -> Vec<Pile> {
        let slots = self.strip.bin_slots(&self.lot, self.bins.len());
        let full = self.bins.iter().zip(slots).filter(|((_, n), _)| *n > 0);
        full.map(|((cargo, n), (centre, half))| {
            let pile = Pile::of(cargo, *n, centre, half - 0.01);
            Pile { heap_m: pile.heap_m.min(BIN_HEAP_M), ..pile }
        })
        .collect()
    }
}

/// What a works yard takes, most first, and how much of it lies there unused.
fn works_bins(book: &CorridorWorksBook, site: CorridorWorksSite) -> Vec<(String, u32)> {
    let there = book.waiting_at(site);
    let mut bill = merged_bill(None, book.open_at(site));
    bill.retain(|m| !is_local_works_cargo(&m.cargo));
    bill.sort_by(|a, b| b.needed.total_cmp(&a.needed).then(a.cargo.cmp(&b.cargo)));
    let have = |cargo: &str| there.iter().filter(|(c, _)| c == cargo).map(|(_, n)| *n).sum();
    bill.into_iter().take(MAX_PILES).map(|m| (m.cargo.clone(), have(&m.cargo))).collect()
}

/// Boxes for one pile on ground `base` (display units); `upm` = display units per metre.
fn push_pile(buf: &mut super::terrain::MeshBuf, p: &Pile, base: f32, upm: f32) {
    let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let (top, side) = p.kind.look();
    let p3 = |x: f32, y: f32, h: f32| Vec3::new(x, h, -y);
    let boxed = |buf: &mut super::terrain::MeshBuf, c: Vec2, h: Vec2, lo: f32, hi: f32| {
        let (a, b) = (p3(c.x - h.x, c.y - h.y, lo), p3(c.x + h.x, c.y + h.y, hi));
        buf.open_box(a.min(b), a.max(b), top, side);
    };
    if p.kind == PileKind::Heap {
        // Three steps, each narrower and a third of the height.
        let step = p.heap_m * upm / 3.0;
        for k in 0..3 {
            let f = 1.0 - k as f32 * 0.3;
            boxed(buf, p.centre, p.half * f, base + step * k as f32, base + step * (k + 1) as f32);
        }
        return;
    }
    let item = p.kind.item_m() / tm; // tile units across; height below via upm
    let gap = 0.4 / tm;
    let cols = (((p.half.x * 2.0) + gap) / (item.x + gap)).floor().max(1.0) as usize;
    let rows = (((p.half.y * 2.0) + gap) / (item.y + gap)).floor().max(1.0) as usize;
    let per_layer = cols * rows;
    let shown = p.items.min(per_layer * MAX_LAYERS);
    let h = item.z * tm * upm;
    let start = p.centre - p.half + Vec2::new(item.x, item.y) * 0.5;
    for i in 0..shown {
        let (layer, in_layer) = (i / per_layer, i % per_layer);
        let (r, c) = (in_layer / cols, in_layer % cols);
        let at = start + Vec2::new(c as f32 * (item.x + gap), r as f32 * (item.y + gap));
        let lo = base + layer as f32 * h;
        boxed(buf, at, Vec2::new(item.x, item.y) * 0.5, lo, lo + h * 0.95);
    }
}

#[derive(Default)]
pub(crate) struct YardStockLayerState {
    key: Option<u64>,
    /// Counts changes of the drawn roads: gates stand clear of them.
    roads_seen: u32,
    material: Option<Handle<StandardMaterial>>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

#[derive(Component)]
pub struct PixelWorldYardStockLayer;

/// What stands on the yards (truck-yard presentation reads only): depots' stock, and the material
/// waiting at road works yards.
#[derive(SystemParam)]
pub(crate) struct YardStockReads<'w, 's> {
    yards: Query<'w, 's, (&'static DepotYard, &'static LogisticsOrderSiteId, Option<&'static YardTier>), Without<TruckLot>>,
    snapshot: Option<Res<'w, crate::economy::logistics::orders::LogisticsOrdersSnapshotRes>>,
    works_yards: Query<
        'w,
        's,
        (&'static SiteStagingArea, &'static CorridorWorksSite, Option<&'static SiteAccessTrack>, Option<&'static LogisticsOrderSiteId>),
    >,
    /// Pads of buildings going up.
    site_pads: Query<
        'w,
        's,
        (
            &'static SiteStagingArea,
            &'static crate::strategic::ConstructionSite,
            &'static LogisticsOrderSiteId,
            &'static SiteFootprint,
        ),
        (Without<DepotYard>, Without<CorridorWorksSite>),
    >,
    network: Option<Res<'w, CorridorNetwork>>,
    roads: Res<'w, super::roads::PixelWorldRoadSurface>,
    truck_lots: Query<'w, 's, (&'static DepotYard, Option<&'static YardTier>), With<TruckLot>>,
    works: Option<Res<'w, CorridorWorksBook>>,
}

/// Stock piles on each depot yard's storage strip, from the order sim snapshot; bins, crew and
/// barriers on road works yards (from the works book) and building sites; tyres and fuel in truck
/// lots; a sign and lamps at the gates of depots and truck lots. Sole writer of
/// [`YardLightPlaces`]; reads the game only.
pub(crate) fn sync_pixel_world_yard_stock(
    mut commands: Commands,
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    reads: YardStockReads,
    mut lights: ResMut<YardLightPlaces>,
    mut assets: LayerAssets,
    mut state: Local<YardStockLayerState>,
) {
    if !pixel_world_on(&mode, &cam, &field) {
        if let Some(e) = state.entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.key = None;
        if !lights.is_empty() {
            *lights = YardLightPlaces::default();
        }
        return;
    }
    let YardStockReads { yards, snapshot, works_yards, works, site_pads, network, roads, truck_lots } = reads;
    let network = network.as_deref();
    let Some(snapshot) = snapshot else { return };
    let stock_at = |id: SiteId| -> Vec<(String, u32)> {
        let site = snapshot.0.site(id);
        site.map(|s| s.stock.iter().map(|r| (r.cargo.clone(), r.on_hand)).collect()).unwrap_or_default()
    };
    let mut piles: Vec<Pile> = Vec::new();
    // Yards with a gate of their own, and its sign.
    let mut gated: Vec<(&DepotYard, YardTier, GateSign)> = Vec::new();
    for (lot, id, tier) in &yards {
        piles.extend(stock_piles(lot, &stock_at(id.0)));
        gated.push((lot, tier.copied().unwrap_or_default(), GateSign::Material));
    }
    let mut crews: Vec<CrewYard> = Vec::new();
    if let Some(works) = works {
        crews.extend(
            works_yards.iter().filter_map(|(pad, site, track, id)| {
                Some(CrewYard::new(pad, track, None, network, works_bins(&works, *site), true)?.at_site(id.map(|id| id.0)))
            }),
        );
    }
    crews.extend(site_pads.iter().filter(|(_, site, ..)| !site.phase.is_built()).filter_map(|(pad, _, id, own)| {
        let mut bins = stock_at(id.0);
        bins.sort();
        bins.truncate(MAX_PILES);
        Some(CrewYard::new(pad, None, Some(own), network, bins, false)?.at_site(Some(id.0)))
    }));
    let order = |a: Vec2, b: Vec2| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y));
    crews.sort_by(|a, b| order(a.lot.lo, b.lot.lo));
    piles.extend(crews.iter().flat_map(CrewYard::piles));
    let mut lots: Vec<&DepotYard> = Vec::new();
    for (lot, tier) in &truck_lots {
        lots.push(lot);
        gated.push((lot, tier.copied().unwrap_or_default(), GateSign::Trucks));
    }
    lots.sort_by(|a, b| order(a.lo, b.lo));
    gated.sort_by(|a, b| order(a.0.lo, b.0.lo));
    piles.sort_by(|a, b| a.centre.x.total_cmp(&b.centre.x).then(a.centre.y.total_cmp(&b.centre.y)));
    let q = |v: f32| (v * 64.0).round() as i64 as u64;
    let mut key = mix64(field.ground_revision);
    for p in &piles {
        key = mix64(key ^ q(p.centre.x) ^ q(p.centre.y) << 20 ^ (p.items as u64) << 40 ^ q(p.heap_m) << 52 ^ p.kind as u64);
    }
    let box_key = |l: &DepotYard| q(l.lo.x) ^ q(l.lo.y) << 16 ^ q(l.hi.x) << 32 ^ q(l.hi.y) << 48;
    for c in &crews {
        key = mix64(key ^ box_key(&c.lot));
        for gate in &c.gates {
            key = mix64(key ^ q(gate.x) ^ q(gate.y) << 24);
        }
        key = mix64(key ^ (c.bins.len() as u64) << 48 ^ u64::from(c.road_crew) << 60);
        key = mix64(key ^ c.site.map_or(u64::MAX, |s| u64::from(s.0)));
    }
    for l in &lots {
        key = mix64(key ^ 0x10f ^ box_key(l));
    }
    if roads.is_changed() {
        state.roads_seen = state.roads_seen.wrapping_add(1);
    }
    key = mix64(key ^ u64::from(state.roads_seen) << 32 ^ network.map_or(0, |n| n.revision));
    for (l, tier, sign) in &gated {
        key = mix64(key ^ box_key(l));
        key = mix64(key ^ *tier as u64 ^ (*sign as u64) << 8);
    }
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);
    let upm = field.units_per_metre.max(1e-4);
    let mut buf = super::terrain::MeshBuf::default();
    for p in &piles {
        push_pile(&mut buf, p, road_height_at(field.as_ref(), p.centre), upm);
    }
    let ground = |l: &DepotYard| road_height_at(field.as_ref(), (l.lo + l.hi) * 0.5);
    *lights = YardLightPlaces::default();
    for c in &crews {
        let base = ground(&c.lot);
        if let Some(mast) = mast_at(&c.lot, Some(&c.strip)) {
            push_mast(&mut buf, mast, base, upm);
            let beacon = beacon_at(&c.lot, &c.strip).map(|(at, m)| Vec3::new(at.x, base + m * upm, -at.y));
            lights.yards.push(YardLightPlace { site: c.site, mast, yard: [c.lot.lo, c.lot.hi], base, upm, beacon });
        }
        push_bins(&mut buf, &c.lot, &c.strip, c.bins.len(), base, upm);
        push_crew(&mut buf, &c.lot, &c.strip, c.road_crew, base, upm);
        push_boards(&mut buf, &c.lot, &c.gates, base, upm);
    }
    for l in lots {
        let base = ground(l);
        push_truck_service(&mut buf, l, base, upm);
        if let Some(mast) = mast_at(l, None) {
            push_mast(&mut buf, mast, base, upm);
            lights.yards.push(YardLightPlace { site: None, mast, yard: [l.lo, l.hi], base, upm, beacon: None });
        }
    }
    for (l, tier, sign) in gated {
        let Some(exit) = yard_way_out(l.lo, l.hi, &[], network) else { continue };
        let spots = gate_spots(l, &exit, |p| roads.half_width_at(p) > 0.0);
        lights.gate_lamps.extend(push_gate(&mut buf, &spots, tier, sign, |p| road_height_at(field.as_ref(), p), upm));
    }
    let material = state
        .material
        .get_or_insert_with(|| assets.materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.9, ..default() }))
        .clone();
    let before = state.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(&mut assets.meshes, &mut state.mesh, buf.into_mesh());
    let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
    let Some(mesh) = state.mesh.clone() else {
        return;
    };
    match state.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), MeshMaterial3d(material), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            state.entity = Some(
                commands
                    .spawn((PixelWorldYardStockLayer, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE))
                    .id(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::site_staging::YardExit;

    #[test]
    fn yard_draws_slab_kerb_and_two_lines_and_a_stop_line_per_bay() {
        let tiles: Vec<IVec2> = (0..3).flat_map(|z| (0..3).map(move |x| IVec2::new(10 + x, 20 + z))).collect();
        let lot = DepotYard::over(&tiles).unwrap();
        let mut flat = FlatTris::default();
        yard_tris(&lot, YardTier::Gravel, false, &mut flat);
        let quads = flat.indices.len() / 6;
        assert_eq!(quads, 1 + 2 + 4 + lot.bays.len() * 3, "slab, storage strip + its line, kerb, bays");
        // Everything stays inside the yard box.
        assert!(flat.positions.iter().all(|p| p[0] >= lot.lo.x - 1e-4 && p[0] <= lot.hi.x + 1e-4 && p[1] >= lot.lo.y - 1e-4 && p[1] <= lot.hi.y + 1e-4));
    }

    /// Operator, 2026-12-31: trucks crossed bare ground between the road and the yard.
    #[test]
    fn a_driveway_leads_from_the_road_to_every_way_into_the_yard() {
        let tiles: Vec<IVec2> = (0..3).flat_map(|z| (0..5).map(move |x| IVec2::new(x, 10 + z))).collect();
        let lot = DepotYard::over(&tiles).unwrap();
        let v = Vec2::new;
        let half = 0.25;
        for (gate, road) in [(v(2.5, 10.0), [v(-9.0, 9.0), v(20.0, 9.0)]), (v(0.0, 11.5), [v(-1.0, 0.0), v(-1.0, 30.0)])] {
            let front = gate.y == lot.lo.y;
            let exit = YardExit { way: vec![gate, if front { v(2.5, 9.0) } else { v(-1.0, 11.5) }], along: Some((road[0], road[1])), laid: false };
            let legs = yard_driveways(&lot, &exit);
            assert_eq!(legs.len(), 2, "one in, one out: {legs:?}");
            assert!(legs[0].to.distance(legs[1].to) > 0.6, "apart: {legs:?}");
            let mut flat = FlatTris::default();
            driveway_tris(&legs, YardTier::Gravel, |_| half, &mut flat);
            // From the edge of the road, not on it, to over the kerb.
            let depth = |p: &[f32; 3]| if front { p[1] - 9.0 } else { p[0] + 1.0 };
            let (near, far) = flat.positions.iter().map(depth).fold((9.0_f32, 0.0_f32), |(a, b), d| (a.min(d), b.max(d)));
            assert!((near - half).abs() < 1e-3 && far > 1.0 && far < 1.1, "{near} {far}");
        }
        // A driveway that stands is a road and drawn as one.
        let laid = YardExit { way: vec![v(5.0, 11.5), v(9.0, 11.5)], along: None, laid: true };
        assert!(yard_driveways(&lot, &laid).iter().all(|l| l.from.x < 6.0 && !l.at_road));
    }

    #[test]
    fn stock_stands_on_the_storage_strip_by_kind_biggest_first() {
        let tiles: Vec<IVec2> = (0..3).flat_map(|z| (0..3).map(move |x| IVec2::new(x, z))).collect();
        let lot = DepotYard::over(&tiles).unwrap();
        let stock = vec![("Steel".to_owned(), 40), ("Gravel".to_owned(), 300), ("Cement".to_owned(), 80), ("Food".to_owned(), 0)];
        let piles = stock_piles(&lot, &stock);
        let kinds: Vec<PileKind> = piles.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, vec![PileKind::Heap, PileKind::Pallets, PileKind::Beams], "empty stock not shown");
        for p in &piles {
            assert!(p.centre.y > lot.store_lo.y && p.centre.y < lot.store_hi.y, "on the strip");
            assert!(p.centre.x - p.half.x >= lot.lo.x && p.centre.x + p.half.x <= lot.hi.x);
        }
        assert_eq!(piles[1].items, 16, "80 cement = 16 pallets");
        let mut buf = crate::render::pixel_world::terrain::MeshBuf::default();
        for p in &piles {
            push_pile(&mut buf, p, 0.0, 1.0 / 16.0);
        }
        assert!(!buf.is_empty());
    }

    #[test]
    fn cargo_names_pick_their_pile() {
        assert_eq!(PileKind::of("Gravel"), PileKind::Heap);
        assert_eq!(PileKind::of("Cement"), PileKind::Pallets);
        assert_eq!(PileKind::of("Steel"), PileKind::Beams);
        assert_eq!(PileKind::of("Diesel"), PileKind::Drums);
        assert_eq!(PileKind::of("Machinery"), PileKind::Crates);
    }
}
