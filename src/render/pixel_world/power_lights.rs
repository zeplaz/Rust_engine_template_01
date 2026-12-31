//! Power-state lights in the voxel view: a lamp on each power-consumer building (warm when
//! powered, **blinking red warning** when cut off or on an island short of supply) and optional
//! street lights along committed roads and at building entrances (warm when fed by the nearest
//! grid point, **dark** when that point is dead or out of reach). In an outage only the buildings'
//! red warning lamps stay on.
//!
//! Presentation only — reads the power domain's published state, never writes it:
//!
//! ```text
//! PowerFlowBook (served/shed) + UtilityConnection fallback ──▶ BuildingPowerLights
//! PixelWorldRoadSurface + StreetLampCorridorBook + paint / residual / styles
//!   + UtilityGraph + PowerAttachBook + BuildingPowerLights + StreetLightSettings
//!                                                     ──▶ StreetPowerLights     (publish_street_power_lights)
//! BuildingPowerLights + StreetPowerLights             ──▶ posts / bulbs / glow / warning meshes
//!                                                         + PowerLampAnchors (sync_pixel_world_power_lights)
//! PowerLampAnchors + night factor                     ──▶ pooled point and spot lights near the camera
//!                                                         (sync_power_lamp_point_lights)
//! ```
//!
//! Street lights are a **derived presentation of roads**, not construction: they have no cost,
//! no sim effect and nothing to demolish, so routing them through the construction execute funnel
//! would add a gameplay entity with no gameplay. They follow the drawn road surface
//! ([`PixelWorldRoadSurface`]) like the trucks do, and they read washout, flood, fallen decks,
//! paint strokes and burnt-out residue after a repair.
//!
//! Lamps are four batched meshes (lit posts that cast sun shadows, unlit bulbs, additive halos +
//! light pools, additive blinking warning glow), rebuilt only when a lamp, road, shell or the
//! ground changes. Night strength and the blink run through the two additive materials, so they
//! never remesh. The voxel view is display-referred SDR with no bloom (LGT-06), so the glow is
//! geometry, and real light on the surroundings comes from a pool of 24 lights at the lit
//! lamps nearest the camera, the nearest 2 with shadows. All off by day.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::yard_lights::{animate_yard_beacons, beacon_tint, sync_yard_lights, YardBeaconMaterials, YardLampAnchors, YardLightPlaces};
use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, p3, pixel_world_on};
use super::motion_still;
use super::roads::{PixelWorldRoadSurface, RoadSurfaceSeg};
use super::instance_cull::GroundCullRect;
use super::street_lamps::{
    apply_street_lamp_residuals, drain_street_lamp_strokes, fixture_for_lamp, hour_from_clock,
    lamp_forced_dark, load_street_lamp_styles, publish_street_lamp_corridors, spacing_tiles,
    street_lamp_publish_key, StreetLampCorridor, StreetLampCorridorBook, StreetLampFixture, StreetLampPaintBook,
    StreetLampResidualBook, StreetLampResidualOps, StreetLampStrokeQueue, StreetLampStyleBook,
};
use super::studio_package::{StudioPackage, StudioPackageBook};
use super::terrain::MeshBuf;
use crate::economy::logistics::orders::model::MachineKind;
use crate::economy::logistics::orders::snapshot::{MachineRow, MachineState};
use crate::economy::logistics::orders::fire_station::{HallKind, StationHall};
use crate::economy::logistics::orders::{LogisticsOrderSiteId, LogisticsOrdersSnapshotRes};
use crate::construction::SiteStageProgress;
use crate::economy::facility_inputs::{FacilityInputs, PowerState};
use crate::gui::{ReducedMotionSettings, StreetLightSettings, WorldPresentationMode};
use crate::infrastructure::utility::utility_node_cell;
use crate::entities::production::power::flow::{BuildingPowerState, PowerFlowBook};
use crate::infrastructure::{PowerAttachBook, UtilityConnection, UtilityGraph, UtilityNetworkKind};
use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase, SiteFootprint, SitePackagePin};
use crate::render::weather_vfx::cloud_sheets::soft_puff_image;
use crate::systems::sim_control::SimVisualTime;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Supply ratio (capacity / load, [`FacilityInputs::power`]) below which an overloaded island
/// reads as short of supply (red) rather than powered.
pub const SHORT_SUPPLY_RATIO: f32 = 0.95;
/// A street light is fed by the nearest grid point within this distance (m); past it, dark.
pub const STREET_LIGHT_GRID_REACH_M: f32 = 96.0;
/// Most street lights drawn (keeps a large procedural road net cheap).
pub const STREET_LIGHT_CAP: usize = 6000;
/// Fewest frames between re-drapes when only the ground moved (craters during a strike).
const GROUND_REDRAPE_FRAMES: u32 = 30;

/// What a lamp shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PowerLightState {
    /// On a live grid with enough supply — yellow.
    Powered,
    /// Cut off from every plant — red.
    Unpowered,
    /// Connected, but its island's load exceeds capacity — red.
    Short,
    /// Street light with no grid within reach — dark.
    Dark,
}

impl PowerLightState {
    /// Relative night-time window output. The separate warning lamp still flashes red.
    pub(super) fn window_output(self) -> f32 {
        match self {
            Self::Powered => 1.0,
            Self::Short => 0.35,
            Self::Unpowered | Self::Dark => 0.0,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Powered => "powered",
            Self::Unpowered => "unpowered",
            Self::Short => "short",
            Self::Dark => "dark",
        }
    }

    /// Lamp colour (linear-ish vertex colour on an unlit material).
    #[must_use]
    pub fn colour(self) -> [f32; 4] {
        match self {
            Self::Powered => [1.0, 0.86, 0.22, 1.0],
            Self::Unpowered | Self::Short => [1.0, 0.16, 0.10, 1.0],
            Self::Dark => [0.16, 0.16, 0.18, 1.0],
        }
    }
}

/// Lamp state for a power-consumer building from the power domain's published state.
#[must_use]
pub fn building_light_state(connected: bool, supply: Option<(PowerState, f32)>) -> PowerLightState {
    if !connected {
        return PowerLightState::Unpowered;
    }
    match supply {
        Some((PowerState::Disconnected, _)) => PowerLightState::Unpowered,
        Some((PowerState::Overloaded | PowerState::Backup, ratio)) if ratio < SHORT_SUPPLY_RATIO => PowerLightState::Short,
        _ => PowerLightState::Powered,
    }
}

/// PG-17 — lamp from [`PowerFlowBook`] served share (shed / dark / rationed).
#[must_use]
pub fn building_light_from_flow(state: &BuildingPowerState) -> PowerLightState {
    if state.source {
        return if state.island.is_some() {
            PowerLightState::Powered
        } else {
            PowerLightState::Unpowered
        };
    }
    if state.demand_mw <= f32::EPSILON {
        return if state.island.is_some() {
            PowerLightState::Powered
        } else {
            PowerLightState::Dark
        };
    }
    if state.shed || state.served_mw <= f32::EPSILON {
        return PowerLightState::Unpowered;
    }
    if state.served_ratio() < SHORT_SUPPLY_RATIO {
        return PowerLightState::Short;
    }
    PowerLightState::Powered
}

/// Lamp state for a street light from its nearest grid point `(distance m, supply)`.
#[must_use]
pub fn street_light_state(nearest: Option<(f32, FeedSupply)>) -> PowerLightState {
    match nearest {
        Some((d, FeedSupply::Live)) if d <= STREET_LIGHT_GRID_REACH_M => PowerLightState::Powered,
        Some((d, FeedSupply::Short)) if d <= STREET_LIGHT_GRID_REACH_M => PowerLightState::Short,
        Some((d, FeedSupply::Dead)) if d <= STREET_LIGHT_GRID_REACH_M => PowerLightState::Unpowered,
        _ => PowerLightState::Dark,
    }
}

/// Road pieces whose ends meet, as one line. `pieces[i]` is the piece between points `i` and `i + 1`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JoinedRoad {
    pub points: Vec<Vec2>,
    pub pieces: Vec<usize>,
}

/// Road pieces whose ends meet become one line, so lamp spacing runs on across a split.
/// A junction of three or more pieces stays a break: spacing starts again on each arm.
#[must_use]
pub fn join_road_pieces(segs: &[(Vec2, Vec2)]) -> Vec<JoinedRoad> {
    let key = |p: Vec2| ((p.x * 10_000.0).round() as i32, (p.y * 10_000.0).round() as i32);
    let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let mut used: Vec<bool> = segs.iter().map(|(a, b)| (*a - *b).length_squared() <= 1e-8).collect();
    for (i, (a, b)) in segs.iter().enumerate().filter(|(i, _)| !used[*i]) {
        at.entry(key(*a)).or_default().push(i);
        at.entry(key(*b)).or_default().push(i);
    }
    let mut out = Vec::new();
    for (first, &(a, b)) in segs.iter().enumerate() {
        if std::mem::replace(&mut used[first], true) {
            continue;
        }
        let mut run = |mut end: Vec2| {
            let mut found = Vec::new();
            while let Some(&next) = at.get(&key(end)).filter(|here| here.len() == 2).and_then(|here| here.iter().find(|i| !used[**i])) {
                used[next] = true;
                let (p, q) = segs[next];
                end = if key(p) == key(end) { q } else { p };
                found.push((end, next));
            }
            found
        };
        let (after, before) = (run(b), run(a));
        let mut road = JoinedRoad::default();
        for &(p, piece) in before.iter().rev() {
            road.points.push(p);
            road.pieces.push(piece);
        }
        road.points.extend([a, b]);
        road.pieces.push(first);
        for (p, piece) in after {
            road.points.push(p);
            road.pieces.push(piece);
        }
        out.push(road);
    }
    out
}

/// Where the lamps of `rows` stand: row, place and number on its road, in the order of the rows.
/// Rows that share style, spacing and hours are spaced as one road where they join. The number
/// counts along the road's own rows, so a lamp the player took away stays that lamp.
fn place_road_lamps(rows: &[StreetLampCorridor], run_of: impl Fn(&StreetLampCorridor) -> LampRun) -> Vec<(usize, Vec2, u16)> {
    let mut groups: Vec<(LampRun, Vec<usize>)> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let run = run_of(row);
        match groups.iter_mut().find(|(r, _)| *r == run) {
            Some((_, members)) => members.push(i),
            None => groups.push((run, vec![i])),
        }
    }
    let mut lamps: Vec<(usize, f32, Vec2)> = Vec::new();
    for (run, members) in &groups {
        let pieces: Vec<(Vec2, Vec2)> = members.iter().map(|&i| (rows[i].seg.a, rows[i].seg.b)).collect();
        for road in join_road_pieces(&pieces) {
            for (p, span) in stations_along(&road.points, run.spacing).into_iter().map(|(p, _, span)| (p, span)) {
                let row = members[road.pieces[span]];
                lamps.push((row, p.distance(rows[row].seg.a), p));
            }
        }
    }
    lamps.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut count: HashMap<u64, u16> = HashMap::new();
    lamps
        .into_iter()
        .map(|(row, _, p)| {
            let next = count.entry(rows[row].edge).or_default();
            let index = *next;
            *next = next.saturating_add(1);
            (row, p, index)
        })
        .collect()
}

/// What joined roads must share to be lit as one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LampRun {
    spacing: f32,
    colour: [f32; 4],
    on_from_night: f32,
    hours: Option<(u8, u8)>,
}

/// Buildings drawing power (not the plants / dams that make it, nor works still going up).
#[must_use]
pub fn shows_building_light(archetype: SiteArchetype, phase: SiteConstructionPhase) -> bool {
    !matches!(archetype, SiteArchetype::PowerPlant | SiteArchetype::Dam)
        && matches!(
            phase,
            SiteConstructionPhase::Provisioning
                | SiteConstructionPhase::Operational
                | SiteConstructionPhase::Offline
                | SiteConstructionPhase::Damaged
        )
}

/// Points every `spacing` along a polyline, the first half a spacing in (so joined roads don't
/// double up at their ends); the spacing carries across vertices. Each point comes with the unit
/// direction of the stretch it lies on.
#[must_use]
pub fn points_along_polyline(pts: &[Vec2], spacing: f32) -> Vec<(Vec2, Vec2)> {
    stations_along(pts, spacing).into_iter().map(|(p, dir, _)| (p, dir)).collect()
}

/// As [`points_along_polyline`], with the span each point stands on.
fn stations_along(pts: &[Vec2], spacing: f32) -> Vec<(Vec2, Vec2, usize)> {
    let mut out = Vec::new();
    if pts.len() < 2 || !(spacing > 1e-4) || !spacing.is_finite() {
        return out;
    }
    let mut next = spacing * 0.5;
    let mut walked = 0.0_f32;
    for (span, w) in pts.windows(2).enumerate() {
        let d = w[1] - w[0];
        let len = d.length();
        if len < 1e-6 {
            continue;
        }
        let dir = d / len;
        while next <= walked + len {
            out.push((w[0] + dir * (next - walked), dir, span));
            next += spacing;
        }
        walked += len;
    }
    out
}

/// Consecutive road segments whose ends meet become one polyline (a road split at a bridge deck
/// stays one street for lamp spacing).
#[must_use]
pub fn chain_road_segments(segs: &[RoadSurfaceSeg]) -> Vec<Vec<Vec2>> {
    let mut out: Vec<Vec<Vec2>> = Vec::new();
    for s in segs {
        match out.last_mut() {
            Some(line) if line.last().is_some_and(|p| (*p - s.a).length_squared() < 1e-4) => line.push(s.b),
            _ => out.push(vec![s.a, s.b]),
        }
    }
    out
}

/// How well a feed supplies a street lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FeedSupply {
    Dead,
    Short,
    Live,
}

impl FeedSupply {
    fn of_building(state: PowerLightState) -> Self {
        match state {
            PowerLightState::Powered => Self::Live,
            PowerLightState::Short => Self::Short,
            PowerLightState::Unpowered | PowerLightState::Dark => Self::Dead,
        }
    }
}

/// Grid points (tile XY + supply) bucketed for the nearest-feed lookup.
#[derive(Default)]
pub struct GridFeedIndex {
    buckets: HashMap<IVec2, Vec<(Vec2, FeedSupply)>>,
}

impl GridFeedIndex {
    const BUCKET_TILES: f32 = 8.0;

    fn bucket(p: Vec2) -> IVec2 {
        (p / Self::BUCKET_TILES).floor().as_ivec2()
    }

    pub fn push(&mut self, tile: Vec2, supply: FeedSupply) {
        self.buckets.entry(Self::bucket(tile)).or_default().push((tile, supply));
    }

    /// Nearest grid point to `tile`: `(distance m, supply)`, within reach only.
    #[must_use]
    pub fn nearest(&self, tile: Vec2) -> Option<(f32, FeedSupply)> {
        let b = Self::bucket(tile);
        let mut best: Option<(f32, FeedSupply)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &(p, supply) in self.buckets.get(&(b + IVec2::new(dx, dy))).into_iter().flatten() {
                    let d = (p - tile).length() * TILE_METRES_GAMEPLAY;
                    // Ties go to the stronger feed (a lamp between two feeds stays as lit as it can).
                    if best.is_none_or(|(bd, bs)| d < bd - 1e-3 || (d < bd + 1e-3 && supply > bs)) {
                        best = Some((d, supply));
                    }
                }
            }
        }
        best.filter(|(d, _)| *d <= STREET_LIGHT_GRID_REACH_M)
    }
}

/// Entrance lamp spot: the footprint edge facing the nearest road (south edge without one).
#[must_use]
pub fn entrance_spot(lo: Vec2, hi: Vec2, nearest_road: Option<Vec2>) -> Vec2 {
    let centre = (lo + hi) * 0.5;
    let pad = 0.18;
    match nearest_road {
        Some(r) => {
            let d = r - centre;
            let half = (hi - lo) * 0.5;
            // Scale the direction out to the footprint box, then a little past it.
            let k = (half.x / d.x.abs().max(1e-6)).min(half.y / d.y.abs().max(1e-6));
            centre + d * k.min(1.0) + d.normalize_or_zero() * pad
        }
        None => Vec2::new(centre.x, lo.y - pad),
    }
}

fn nearest_road_point(segs: &[RoadSurfaceSeg], p: Vec2, max_tiles: f32) -> Option<Vec2> {
    let mut best: Option<(f32, Vec2)> = None;
    for s in segs {
        let d = s.b - s.a;
        let len2 = d.length_squared();
        let q = if len2 < 1e-8 { s.a } else { s.a + d * ((p - s.a).dot(d) / len2).clamp(0.0, 1.0) };
        let dist = (q - p).length();
        if dist <= max_tiles && best.is_none_or(|(bd, _)| dist < bd) {
            best = Some((dist, q));
        }
    }
    best.map(|(_, q)| q)
}

/// One power-consumer building's lamp (tile XY).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildingPowerLight {
    pub entity: Entity,
    pub centre: Vec2,
    pub lo: Vec2,
    pub hi: Vec2,
    pub state: PowerLightState,
    /// Shell height bucket (phase + 5 % build steps) so the lamp follows the roof.
    pub shell_key: u64,
    pub package_revision: Option<u32>,
    /// Engines based here are out on a call.
    pub on_call: bool,
    /// The hall of a fire station.
    pub hall: Option<StationHall>,
    /// World tiles without an intact roof. Changes invalidate glow and pooled lights.
    pub broken_roof: Vec<IVec2>,
}

/// Building lamps (sole writer: [`publish_building_power_lights`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct BuildingPowerLights {
    pub lights: Vec<BuildingPowerLight>,
    pub revision: u64,
}

impl BuildingPowerLights {
    pub(super) fn supply(&self, entity: Entity) -> Option<PowerLightState> {
        // The publisher sorts by entity at the point of publication.
        let index = self.lights.binary_search_by_key(&entity, |lamp| lamp.entity).ok()?;
        Some(self.lights[index].state)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StreetLightKind {
    Road,
    Entrance,
}

/// One street / entrance lamp (tile XY on the road centreline / at the entrance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreetPowerLight {
    pub at: Vec2,
    pub kind: StreetLightKind,
    pub state: PowerLightState,
    pub fixture: StreetLampFixture,
    pub edge: u64,
    pub index: u16,
    pub pole_h_m: f32,
    pub bulb_half: f32,
    /// Style colour of a powered lamp.
    pub colour: [f32; 4],
}

/// Street + entrance lamps (sole writer: [`publish_street_power_lights`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetPowerLights {
    pub lights: Vec<StreetPowerLight>,
    pub revision: u64,
}

// Follow the facade's carve-first, damage-stage fallback. A razed site has
// no consumer fixture, even when an authored lamp is set to Always or Warning.
pub(crate) fn broken_roof_tiles(
    tiles: &[IVec2],
    columns: Option<&crate::construction::SiteColumnIntegrity>,
    damage: Option<&crate::construction::DestructibleDamage>,
    mask: Option<&super::DestructionMaskBook>,
) -> Option<Vec<IVec2>> {
    if damage.is_some_and(|d| d.stage.is_terminal()) {
        return None;
    }
    let fallback;
    let fractions = if let Some(c) = columns.filter(|c| c.columns.len() == tiles.len()) {
        Some(c.columns.as_slice())
    } else {
        fallback = damage.and_then(|d| super::layers::damage_stage_column_fracs(d.stage, tiles));
        fallback.as_deref()
    };
    let broken: Vec<_> = tiles.iter().enumerate().filter_map(|(i, &tile)| {
        let gone = mask.is_some_and(|m| m.cell(tile.x, tile.y) >= super::MASK_DESTROYED);
        (gone || fractions.is_some_and(|f| f[i] < 0.999)).then_some(tile)
    }).collect();
    (broken.len() < tiles.len()).then_some(broken)
}

pub(crate) fn publish_building_power_lights(
    sites: Query<(
        Entity,
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        &UtilityConnection,
        Option<&FacilityInputs>,
        Option<&SiteStageProgress>,
        Option<&crate::construction::SiteColumnIntegrity>,
        Option<&crate::construction::DestructibleDamage>,
        Option<&SitePackagePin>,
        Option<&LogisticsOrderSiteId>,
        Option<&StationHall>,
    )>,
    orders: Option<Res<LogisticsOrdersSnapshotRes>>,
    mask: Option<Res<super::DestructionMaskBook>>,
    flow: Option<Res<PowerFlowBook>>,
    mut out: ResMut<BuildingPowerLights>,
) {
    let mut lights = Vec::new();
    let engine_out = |home: &LogisticsOrderSiteId| {
        let out = |m: &MachineRow| {
            m.kind == MachineKind::FireEngine && m.home == home.0 && matches!(m.state, MachineState::Outbound | MachineState::OnSite)
        };
        orders.as_ref().is_some_and(|o| o.0.machines.iter().any(out))
    };
    for (entity, planned, site, fp, conn, inputs, stage, columns, damage, pin, home, station) in &sites {
        if conn.kind != UtilityNetworkKind::Power
            || fp.tiles.is_empty()
            || !shows_building_light(planned.archetype, site.phase)
        {
            continue;
        }
        let Some(broken_roof) = broken_roof_tiles(&fp.tiles, columns, damage, mask.as_deref()) else {
            continue;
        };
        let lo = fp.tiles.iter().copied().reduce(IVec2::min).unwrap_or_default().as_vec2();
        let hi = fp.tiles.iter().copied().reduce(IVec2::max).unwrap_or_default().as_vec2() + Vec2::ONE;
        let mut acc = Vec2::ZERO;
        for t in &fp.tiles {
            acc += t.as_vec2() + Vec2::splat(0.5);
        }
        // Prefer flow served/shed (PG-17); fall back to UtilityConnection + FacilityInputs.
        // A plant on its own backup units is lit whatever the grid says.
        let supply = inputs.map(|i| (i.power_state, i.power));
        let on_backup = supply.is_some_and(|(state, _)| state == PowerState::Backup);
        let state = flow
            .as_ref()
            .filter(|_| !on_backup)
            .and_then(|f| f.buildings.get(&entity))
            .map(building_light_from_flow)
            .unwrap_or_else(|| {
                building_light_state(conn.connected || on_backup, supply)
            });
        let built = stage.map_or(0, |s| (s.progress.clamp(0.0, 1.0) * 20.0) as u64);
        lights.push(BuildingPowerLight {
            on_call: home.is_some_and(engine_out),
            hall: station.copied(),
            broken_roof,
            entity,
            centre: station.map_or(acc / fp.tiles.len() as f32, |h| h.min.midpoint(h.max)),
            lo,
            hi,
            state,
            package_revision: pin.map(|pin| pin.package_revision),
            shell_key: (site.phase as u64) << 8
                | u64::from(planned.rotation_quarter_turns() % 4) << 6
                | u64::from(planned.placement.as_ref().is_some_and(|p| p.mirror_x)) << 5
                | built,
        });
    }
    lights.sort_by_key(|l| l.entity);
    if out.lights != lights {
        out.lights = lights;
        out.revision = out.revision.wrapping_add(1);
    }
}

/// Order-independent content key of the energised node set (the book is rewritten every pass).
fn powered_key(book: Option<&PowerAttachBook>, graph: Option<&UtilityGraph>) -> u64 {
    let powered = book.map_or(0u64, |b| b.powered.iter().fold(0u64, |h, id| h.wrapping_add(mix64(*id))));
    let nodes = graph.map_or(0u64, |g| g.nodes.iter().fold(0u64, |h, n| h.wrapping_add(mix64(n.id ^ 0x6e6f))));
    mix64(powered ^ nodes.rotate_left(17))
}

/// Street-lamp presentation inputs (one domain: road lamps).
#[derive(SystemParam)]
pub(crate) struct StreetLampPublishReads<'w> {
    settings: Option<Res<'w, StreetLightSettings>>,
    corridors: Res<'w, StreetLampCorridorBook>,
    paint: Res<'w, StreetLampPaintBook>,
    residual: Res<'w, StreetLampResidualBook>,
    styles: Res<'w, StreetLampStyleBook>,
    clock: Option<Res<'w, crate::systems::sim_control::SimDayClock>>,
    night: Option<Res<'w, crate::render::PowerNightDistrictPresentation>>,
}

pub(crate) fn publish_street_power_lights(
    reads: StreetLampPublishReads,
    road: Res<PixelWorldRoadSurface>,
    graph: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    buildings: Res<BuildingPowerLights>,
    mut out: ResMut<StreetPowerLights>,
    mut last_key: Local<Option<u64>>,
) {
    let settings = reads.settings.as_deref().cloned().unwrap_or_default();
    let night = reads.night.as_deref().map_or(0.0, |n| n.night_factor);
    let hour = hour_from_clock(reads.clock.as_deref());
    let night_step = (night * 20.0).round() as u8;
    let key = mix64(
        powered_key(attach.as_deref(), graph.as_deref())
            ^ buildings.revision.rotate_left(7)
            ^ u64::from(settings.enabled) << 1
            ^ u64::from(settings.at_entrances) << 2
            ^ u64::from(settings.own_spacing_m.map_or(0, f32::to_bits)) << 3
            ^ street_lamp_publish_key(
                reads.corridors.revision,
                reads.paint.revision,
                reads.residual.revision,
                night_step,
                hour,
            ),
    );
    if *last_key == Some(key) && !road.is_changed() && !reads.corridors.is_changed() {
        return;
    }
    *last_key = Some(key);

    let mut lights: Vec<StreetPowerLight> = Vec::new();
    if settings.enabled {
        let mut feeds = GridFeedIndex::default();
        if let (Some(g), Some(b)) = (graph.as_deref(), attach.as_deref()) {
            for n in &g.nodes {
                if let Some(cell) = utility_node_cell(&n.key) {
                    let tile = (cell.as_vec2() + Vec2::splat(0.5)) / TILE_METRES_GAMEPLAY;
                    feeds.push(tile, if b.powered.contains(&n.id) { FeedSupply::Live } else { FeedSupply::Dead });
                }
            }
        }
        // A connected consumer is itself on the grid; a short one dims the street, a cut-off one
        // marks a dead feed.
        for l in &buildings.lights {
            feeds.push(l.centre, FeedSupply::of_building(l.state));
        }
        let run_of = |corridor: &StreetLampCorridor| {
            let paint = reads.paint.by_edge.get(&corridor.edge);
            let style = reads.styles.style(paint.and_then(|p| p.style.as_deref()).unwrap_or(""), corridor.seg.tier);
            LampRun {
                spacing: spacing_tiles(&style, paint, settings.own_spacing_m),
                colour: style.colour,
                on_from_night: paint.and_then(|p| p.on_from_night).unwrap_or(style.on_from_night),
                hours: paint.and_then(|p| p.hours),
            }
        };
        for (row, p, index) in place_road_lamps(&reads.corridors.rows, run_of) {
            if lights.len() >= STREET_LIGHT_CAP {
                break;
            }
            let corridor = &reads.corridors.rows[row];
            let paint = reads.paint.by_edge.get(&corridor.edge);
            let style = reads.styles.style(paint.and_then(|p| p.style.as_deref()).unwrap_or(""), corridor.seg.tier);
            let burnt = reads.residual.burnt.get(&corridor.edge).copied().unwrap_or(false)
                && !corridor.washed_out
                && !corridor.seg.fallen;
            let fixture = fixture_for_lamp(corridor, paint, burnt, index);
            if !fixture.drawn() {
                continue;
            }
            let run = run_of(corridor);
            let mut state = street_light_state(feeds.nearest(p));
            if lamp_forced_dark(corridor, fixture, index, night, hour, run.on_from_night, run.hours) {
                state = PowerLightState::Dark;
            }
            lights.push(StreetPowerLight {
                at: p,
                kind: StreetLightKind::Road,
                state,
                fixture,
                edge: corridor.edge,
                index,
                pole_h_m: if fixture == StreetLampFixture::Stub { style.pole_h_m * 0.35 } else { style.pole_h_m },
                bulb_half: style.bulb_half,
                colour: style.colour,
            });
        }
        if settings.at_entrances {
            for b in &buildings.lights {
                let road_pt = nearest_road_point(&road.0, b.centre, 6.0);
                lights.push(StreetPowerLight {
                    at: entrance_spot(b.lo, b.hi, road_pt),
                    kind: StreetLightKind::Entrance,
                    state: match b.state {
                        PowerLightState::Powered => PowerLightState::Powered,
                        PowerLightState::Short => PowerLightState::Short,
                        _ => PowerLightState::Unpowered,
                    },
                    fixture: StreetLampFixture::Standing,
                    edge: 0,
                    index: 0,
                    pole_h_m: 3.6,
                    bulb_half: 0.06,
                    colour: LAMP_WARM,
                });
            }
        }
    }
    if out.lights != lights {
        out.lights = lights;
        out.revision = out.revision.wrapping_add(1);
    }
}

/// Bulb colours. The voxel view is display-referred SDR (LGT-06: no HDR target, no bloom), so
/// the glow comes from additive halo + light-pool meshes and real point lights near the camera.
pub const LAMP_WARM: [f32; 4] = [1.0, 0.84, 0.46, 1.0];
pub const LAMP_WARNING: [f32; 4] = [1.0, 0.10, 0.05, 1.0];
pub const LAMP_OFF: [f32; 4] = [0.15, 0.15, 0.17, 1.0];
/// Red warning lamps blink with this period (s), lit for the first half.
pub const WARNING_BLINK_PERIOD_S: f32 = 1.2;
/// Real point lights (pooled, nearest lit lamps to the camera focus).
pub const LAMP_LIGHT_POOL: usize = 24;
const SPOT_BUDGET: usize = 4;
/// Of those, the nearest ones also cast shadows (cube shadow maps are the costly part).
pub const LAMP_SHADOWED_LIGHTS: usize = 2;

/// How a lamp is drawn: bulb colour, glow colour when it shines, and whether it blinks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampLook {
    pub bulb: [f32; 4],
    pub glow: Option<[f32; 4]>,
    pub blink: bool,
}

/// Lamp look from its kind and state. Powered lamps shine warm. When power is out, street and
/// entrance lamps go dark and only buildings keep a blinking red warning lamp.
#[must_use]
pub fn lamp_look(building: bool, state: PowerLightState) -> LampLook {
    street_lamp_look(building, state, LAMP_WARM)
}

/// Street look: the style's colour when powered, dimmed when supply is short, dark when cut off.
#[must_use]
pub fn street_lamp_look(building: bool, state: PowerLightState, colour: [f32; 4]) -> LampLook {
    match (building, state) {
        (true, PowerLightState::Powered) => LampLook { bulb: LAMP_WARM, glow: Some(LAMP_WARM), blink: false },
        (false, PowerLightState::Powered) => LampLook { bulb: colour, glow: Some(colour), blink: false },
        (true, PowerLightState::Unpowered | PowerLightState::Short) => {
            LampLook { bulb: LAMP_WARNING, glow: Some(LAMP_WARNING), blink: true }
        }
        (false, PowerLightState::Short) => {
            let dim = [colour[0] * 0.35, colour[1] * 0.35, colour[2] * 0.35, colour[3]];
            LampLook { bulb: dim, glow: Some(dim), blink: false }
        }
        _ => LampLook { bulb: LAMP_OFF, glow: None, blink: false },
    }
}

/// Blink phase of the red warning lamps at real time `t` (s).
#[must_use]
pub fn warning_blink_on(t: f32) -> bool {
    (t / WARNING_BLINK_PERIOD_S).rem_euclid(1.0) < 0.5
}

/// Whether the red warning lamps are lit at `t`; under Reduced motion they stay lit.
fn warning_lit(t: f32, still: bool) -> bool {
    still || warning_blink_on(t)
}

/// Glow / point-light strength from the night factor: faint by day, full after dusk.
#[must_use]
pub fn lamp_night_strength(night_factor: f32) -> f32 {
    0.18 + 0.82 * lamp_dusk(night_factor)
}

/// 0 by day, 1 after dusk: for lamps that are off by day.
#[must_use]
pub(super) fn lamp_dusk(night_factor: f32) -> f32 {
    let t = ((night_factor - 0.25) / 0.45).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How big a lamp is and how much light it throws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum LampSize {
    /// Glows only: it takes none of the [`LAMP_LIGHT_POOL`] lights.
    Marker,
    /// Signs, wall lamps and other fittings.
    Small,
    /// Street and entrance lamps.
    Normal,
    /// Roof lamps, windows and turning beams.
    Large,
    /// Lights a whole yard.
    Flood,
}

/// Measures of one [`LampSize`]: lengths in tiles, `range` in display units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampMeasures {
    pub bulb_half: f32,
    pub halo_r: f32,
    /// Light pool on the ground.
    pub pool_r: f32,
    pub lumens: f32,
    pub range: f32,
}

impl LampSize {
    #[must_use]
    pub const fn measures(self) -> LampMeasures {
        let (bulb_half, halo_r, pool_r, lumens, range) = match self {
            Self::Marker => (0.015, 0.09, 0.2, 0.0, 0.0),
            Self::Small => (0.04, 0.24, 0.55, 1_800.0, 1.6),
            Self::Normal => (0.06, 0.36, 1.0, 3_000.0, 2.2),
            Self::Large => (0.12, 0.72, 1.4, 3_500.0, 2.6),
            Self::Flood => (0.18, 1.08, 2.2, 6_000.0, 3.6),
        };
        LampMeasures { bulb_half, halo_r, pool_r, lumens, range }
    }

    /// Whether it gets one of the lights that shine on their surroundings.
    #[must_use]
    pub fn throws_light(self) -> bool {
        self.measures().lumens > 0.0
    }

    /// Size of a Studio light that does not say: an aimed one throws a beam.
    fn authored_default(aimed: bool) -> Self {
        if aimed { Self::Large } else { Self::Small }
    }
}

/// Light pool of a roof lamp: it stays on the roof.
const ROOF_POOL_R: f32 = 0.55;

/// One lit lamp's light anchor (world 3D), published by the mesh pass for the point-light pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampAnchor {
    pub pos: Vec3,
    pub building: bool,
    pub warning: bool,
    pub size: LampSize,
    /// Share of full output (a brownout window is dim, so it throws less light too).
    pub level: f32,
    /// Way out of the wall for a window or wall lamp: it lights that side only, never the room.
    facing: Option<Vec3>,
    authored: Option<AuthoredLight>,
    /// Style colour of a street lamp's real light.
    tint: Option<[f32; 4]>,
}

/// Bays are a quarter tile, so a wall stands this far (tiles) from its bay centre.
const HALF_BAY: f32 = 0.125;
/// How far a wall fixture or window light stands proud of the wall (tiles).
const WALL_GAP: f32 = 0.02;

/// Light direction off a wall whose outward side is `out` (tile XY): forward and a little down.
fn off_wall(out: Vec2) -> Vec3 {
    (p3(out.x, out.y, 0.0) - Vec3::Y * 0.5).normalize_or_zero()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct AuthoredLight {
    colour: Color,
    /// Its colour runs with the working yards' beacons ([`beacon_tint`]) instead.
    yard_beacon: bool,
    state: PowerLightState,
    active_when: LightWhen,
    behaviour: LightBehaviour,
    hz: f32,
    irregularity: f32,
    seed: u64,
    aim: Option<LightAim>,
    trim: LightTrim,
}

/// What the artist sets on top of a light's [`LampSize`]: factors on its halo, lumens and range.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LightTrim {
    glow: f32,
    brightness: f32,
    reach: f32,
}

impl LightTrim {
    const PLAIN: Self = Self { glow: 1.0, brightness: 1.0, reach: 1.0 };
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
enum LightWhen {
    Powered,
    Running,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
enum LightBehaviour {
    Steady,
    Blink,
    Pulse,
    Flicker,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
enum LightSwivel {
    Fixed,
    Sweep,
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LightAim {
    radians: f32,
    swivel: LightSwivel,
    arc: f32,
    turns_per_second: f32,
}

#[derive(serde::Deserialize)]
pub(super) struct AuthoredLightRow {
    /// Bay centre; [`wall_mount`] hangs wall fixtures on their wall.
    local_m: [f32; 2],
    height_m: f32,
    #[serde(default)]
    kind: String,
    colour: String,
    active_when: LightWhen,
    behaviour: LightBehaviour,
    pulse_hz: f32,
    irregularity: f32,
    aim_deg: Option<f32>,
    swivel: Option<LightSwivel>,
    sweep_arc_deg: Option<f32>,
    turn_rpm: Option<f32>,
    #[serde(default)]
    size: Option<LampSize>,
    #[serde(default = "plain_factor")]
    glow: f32,
    #[serde(default = "plain_factor")]
    brightness: f32,
    #[serde(default = "plain_factor")]
    reach: f32,
}

fn plain_factor() -> f32 {
    1.0
}

impl AuthoredLightRow {
    pub(super) fn valid(&self, size: UVec2) -> bool {
        let p = Vec2::from_array(self.local_m);
        p.cmpge(Vec2::ZERO).all() && p.cmplt(size.as_vec2() * 4.).all()
            && (0.0..=40.0).contains(&self.height_m)
            && (0.0..=5.0).contains(&self.pulse_hz)
            && (0.0..=1.0).contains(&self.irregularity)
            // A range holds no NaN.
            && (0.0..=3.0).contains(&self.glow)
            && (0.0..=3.0).contains(&self.brightness)
            && (0.25..=3.0).contains(&self.reach)
            && Srgba::hex(&self.colour).is_ok()
    }
}

fn authored_lamp_on(
    state: PowerLightState,
    active_when: LightWhen,
    behaviour: LightBehaviour,
    t: f32,
) -> f32 {
    use PowerLightState::*;
    let supply = match (active_when, state) {
        (LightWhen::Warning, Short | Unpowered) => 1.0,
        (LightWhen::Powered | LightWhen::Running, Powered | Short) => state.window_output(),
        _ => return 0.0,
    };
    supply * match behaviour {
        LightBehaviour::Steady | LightBehaviour::Flicker => 1.0,
        LightBehaviour::Blink => u8::from(t.rem_euclid(1.0) < 0.5) as f32,
        LightBehaviour::Pulse => 0.5 + 0.5 * (t * std::f32::consts::TAU).cos(),
    }
}

impl AuthoredLight {
    /// Output share at `seconds`. A resting lamp holds its full supplied output: no blink, pulse
    /// or flicker, while off, short and powered still read apart.
    fn level(self, seconds: f32, still: bool) -> f32 {
        if still {
            return authored_lamp_on(self.state, self.active_when, LightBehaviour::Steady, 0.0);
        }
        let cycle = seconds * self.hz;
        let sample = |step: f32, salt: u64| {
            (mix64(self.seed ^ step as u64 ^ salt) >> 40) as f32 / 16_777_215.0
        };
        let jitter = self.irregularity;
        let (phase, peak) = match self.behaviour {
            LightBehaviour::Steady | LightBehaviour::Flicker => {
                let step = (seconds * 12.0).floor();
                let amount = if self.behaviour == LightBehaviour::Flicker { jitter.max(0.5) } else { jitter };
                let dip = sample(step, 0) < 0.25 * amount;
                (cycle, 1.0 - f32::from(u8::from(dip)) * 0.7 * amount * sample(step, 7))
            }
            _ => (
                cycle + 0.5 * jitter * (sample(cycle.floor(), 0) - 0.5),
                1.0 - 0.6 * jitter * sample(cycle.floor(), 3),
            ),
        };
        peak * authored_lamp_on(self.state, self.active_when, self.behaviour, phase)
    }
}

impl LightAim {
    fn direction(self, seconds: f32) -> Vec3 {
        let phase = seconds * self.turns_per_second * std::f32::consts::TAU;
        let movement = match self.swivel {
            LightSwivel::Fixed => 0.0,
            LightSwivel::Sweep => phase.sin() * self.arc * 0.5,
            LightSwivel::Rotate => phase,
        };
        let (s, c) = (self.radians + movement).sin_cos();
        Vec3::new(-s, -0.15, -c)
    }
}

#[derive(Component)]
struct AuthoredLightGlow {
    light: AuthoredLight,
    at: Vec3,
}

impl LampAnchor {
    /// The lamps on a yard's lighting mast: their own generator, so no town power needed.
    pub(super) fn yard_mast(pos: Vec3) -> Self {
        Self { pos, building: false, warning: false, size: LampSize::Flood, level: 1.0, facing: None, authored: None, tint: None }
    }

    /// The light a working yard's beacon throws as it turns.
    pub(super) fn yard_beacon(pos: Vec3) -> Self {
        let light = AuthoredLight {
            colour: Color::WHITE,
            yard_beacon: true,
            state: PowerLightState::Powered,
            active_when: LightWhen::Powered,
            behaviour: LightBehaviour::Steady,
            hz: 0.0,
            irregularity: 0.0,
            seed: 0,
            aim: Some(BEACON_AIM),
            trim: LightTrim::PLAIN,
        };
        Self { size: LampSize::Large, authored: Some(light), ..Self::yard_mast(pos) }
    }

    /// Lumens and range at full output.
    fn thrown(&self) -> (f32, f32) {
        let m = self.size.measures();
        let trim = self.authored.map_or(LightTrim::PLAIN, |light| light.trim);
        (m.lumens * trim.brightness, m.range * trim.reach)
    }

    /// Body of a Studio light against the one it has when its row gives no size.
    fn body_scale(&self) -> f32 {
        let aimed = self.authored.is_some_and(|light| light.aim.is_some());
        self.size.measures().bulb_half / LampSize::authored_default(aimed).measures().bulb_half
    }
}

/// How far a glow stands toward the camera from its bulb, so the roof or wall behind never cuts it.
const GLOW_LIFT: f32 = 0.25;

/// Lit lamp anchors (sole writer: [`sync_pixel_world_power_lights`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct PowerLampAnchors {
    pub lit: Vec<LampAnchor>,
}

/// Materials of the lamp layer: lit posts, unlit bulbs, additive glow, additive blinking warning.
#[derive(Resource, Clone)]
pub struct PowerLampMaterials {
    pub post: Handle<StandardMaterial>,
    pub bulb: Handle<StandardMaterial>,
    pub glow: Handle<StandardMaterial>,
    pub warning: Handle<StandardMaterial>,
}

impl FromWorld for PowerLampMaterials {
    fn from_world(world: &mut World) -> Self {
        let puff = world.get_resource_mut::<Assets<Image>>().map(|mut images| images.add(soft_puff_image()));
        let mut mats = world.resource_mut::<Assets<StandardMaterial>>();
        let additive = |m: &mut Assets<StandardMaterial>| {
            m.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: puff.clone(),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })
        };
        Self {
            post: mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.6, metallic: 0.3, ..default() }),
            bulb: mats.add(StandardMaterial { base_color: Color::WHITE, unlit: true, ..default() }),
            glow: additive(&mut mats),
            warning: additive(&mut mats),
        }
    }
}

/// Voxel-view gate (one domain: the PixelWorld view itself).
/// Street lamps are built again when the view has moved on by this many tiles.
const LAMP_VIEW_STEP: f32 = 8.0;

#[derive(SystemParam)]
pub(crate) struct PowerLightView<'w> {
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    road: Res<'w, PixelWorldRoadSurface>,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelWorldPowerLightPass {
    Posts,
    Bulbs,
    Glow,
    Warning,
}

const PASSES: [PixelWorldPowerLightPass; 4] = [
    PixelWorldPowerLightPass::Posts,
    PixelWorldPowerLightPass::Bulbs,
    PixelWorldPowerLightPass::Glow,
    PixelWorldPowerLightPass::Warning,
];

#[derive(Default)]
pub(crate) struct PowerLightLayerState {
    key: Option<u64>,
    ground_rev: u64,
    frames_since_drape: u32,
    mesh: [Option<Handle<Mesh>>; 4],
    entity: [Option<Entity>; 4],
    authored_glow: Vec<Entity>,
}

/// Soft round glow in the plane of `a` x `b`, drawn with the glow materials' puff texture.
pub(super) fn push_glow_disc(buf: &mut MeshBuf, centre: Vec3, a: Vec3, b: Vec3, radius: f32, col: [f32; 4]) {
    let (a, b) = (a * radius, b * radius);
    let n = a.cross(b).normalize_or_zero();
    buf.quad([centre - a - b, centre + a - b, centre + a + b, centre - a + b], n, [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO], col);
}

/// Light pool the lamp throws on the surface under it.
fn push_pool(buf: &mut MeshBuf, at: Vec2, ground: f32, radius: f32, col: [f32; 4]) {
    push_glow_disc(buf, p3(at.x, at.y, ground + 0.03), Vec3::X, Vec3::Z, radius, col);
}

/// Halo level with the bulb and light pool under it (a standing disc would show as a bright line
/// edge-on).
fn push_shine(buf: &mut MeshBuf, centre: Vec3, ground: f32, halo_r: f32, pool_r: f32, [r, g, b]: [f32; 3]) {
    push_glow_disc(buf, centre, Vec3::X, Vec3::Z, halo_r, [r, g, b, 0.8]);
    push_pool(buf, Vec2::new(centre.x, -centre.z), ground, pool_r, [r, g, b, 0.30]);
}

/// A [`LampSize::Marker`] at `centre` over `ground`.
pub(super) fn push_marker(bulbs: &mut MeshBuf, glow: &mut MeshBuf, centre: Vec3, ground: f32) {
    let m = LampSize::Marker.measures();
    let [r, g, b, _] = LAMP_WARM;
    bulbs.open_box(centre - Vec3::splat(m.bulb_half), centre + Vec3::splat(m.bulb_half), LAMP_WARM, LAMP_WARM);
    push_shine(glow, centre, ground, m.halo_r, m.pool_r, [r, g, b]);
}

struct LampBufs {
    posts: MeshBuf,
    bulbs: MeshBuf,
    glow: MeshBuf,
    warning: MeshBuf,
}

/// One lamp: post (lit, casts sun shadow), bulb (unlit), halo + pool when it shines.
#[allow(clippy::too_many_arguments)]
fn push_lamp(
    bufs: &mut LampBufs,
    anchors: &mut Vec<LampAnchor>,
    at: Vec2,
    base: f32,
    stalk: f32,
    half: f32,
    look: LampLook,
    size: LampSize,
    building: bool,
    pole: [f32; 4],
    level: f32,
) {
    let w = (half * 0.3).max(0.02);
    if stalk > 0.0 {
        let a = p3(at.x - w, at.y - w, base);
        let b = p3(at.x + w, at.y + w, base + stalk);
        bufs.posts.open_box(a.min(b), a.max(b), pole, pole);
    }
    let top = base + stalk;
    let lo = p3(at.x - half, at.y - half, top);
    let hi = p3(at.x + half, at.y + half, top + 2.0 * half);
    bufs.bulbs.open_box(lo.min(hi), lo.max(hi), look.bulb, look.bulb);
    let Some(g) = look.glow else {
        return;
    };
    let centre = p3(at.x, at.y, top + half);
    let out = if look.blink { &mut bufs.warning } else { &mut bufs.glow };
    let m = size.measures();
    let pool_r = if building { ROOF_POOL_R } else { m.pool_r };
    // Street styles set the bulb, and the halo goes with it.
    push_shine(out, centre, base, half * (m.halo_r / m.bulb_half), pool_r, [g[0], g[1], g[2]]);
    if size.throws_light() {
        anchors.push(LampAnchor { pos: centre, building, warning: look.blink, size, level, facing: None, authored: None, tint: look.glow });
    }
}

/// The body of a Studio-placed lamp: a small bulb, on a short stalk unless it hangs on a wall.
fn push_fixture(bufs: &mut LampBufs, lamp: &LampAnchor, bulb: [f32; 4], units_per_metre: f32) {
    let half = Vec3::new(0.022, 0.2 * units_per_metre, 0.022) * lamp.body_scale();
    bufs.bulbs.open_box(lamp.pos - half, lamp.pos + half, bulb, bulb);
    if lamp.facing.is_none() {
        let foot = lamp.pos - Vec3::Y * 0.55 * units_per_metre;
        let (lo, hi) = (foot - Vec3::new(0.008, 0.0, 0.008), lamp.pos + Vec3::new(0.008, -half.y, 0.008));
        bufs.posts.open_box(lo, hi, [0.30, 0.30, 0.32, 1.0], [0.30, 0.30, 0.32, 1.0]);
    }
}

/// Halo and wall light of a building's lit symbols while it has power: red flames, an amber road.
fn push_station_signs(bufs: &mut LampBufs, lit: &mut Vec<LampAnchor>, l: &BuildingPowerLight, ground: f32, units_per_metre: f32) {
    let share = l.state.window_output();
    let Some(hall) = l.hall.filter(|_| share > 0.0) else { return };
    let [r, g, b] = match hall.kind {
        HallKind::FireStation => [1.0, 0.07, 0.035],
        HallKind::RoadDepot => [1.0, 0.45, 0.06],
    };
    for (at, height_m, out) in super::layers::fire_station_look::sign_places(hall) {
        let tile = at.clamp(l.lo, l.hi - Vec2::splat(0.01)).floor().as_ivec2();
        if l.broken_roof.contains(&tile) {
            continue;
        }
        let pos = p3(at.x, at.y, ground + height_m * units_per_metre);
        let along = p3(-out.y, out.x, 0.0);
        // Upright, clear of the wall. Taller than wide, as the view looks down on it.
        push_glow_disc(&mut bufs.glow, pos + p3(out.x, out.y, 0.0) * 0.05, along, Vec3::Y * 1.5, 0.5, [r, g, b, 0.42 * share]);
        let light = AuthoredLight {
            colour: Color::srgb(r, g + 0.09, b + 0.045),
            yard_beacon: false,
            state: l.state,
            active_when: LightWhen::Powered,
            behaviour: LightBehaviour::Steady,
            hz: 0.0,
            irregularity: 0.0,
            seed: 0,
            aim: None,
            trim: LightTrim::PLAIN,
        };
        lit.push(LampAnchor { pos: pos + p3(out.x, out.y, 0.0) * 0.25, building: true, warning: false, size: LampSize::Small, level: share, facing: None, authored: Some(light), tint: None });
    }
}

/// A turning lamp: on a fire station's tower while engines are out on a call, on a yard's hut while
/// a truck is handled there.
#[derive(Component)]
pub(super) struct BeaconTurn {
    pub(super) turning: bool,
}

const BEACON_TURNS_PER_SECOND: f32 = 0.6;
/// The beams lie along the lamp's z axis, as this light does at rest.
const BEACON_AIM: LightAim = LightAim { radians: 0.0, swivel: LightSwivel::Rotate, arc: 0.0, turns_per_second: BEACON_TURNS_PER_SECOND };
const BEACON_RED: [f32; 3] = [1.0, 0.07, 0.035];
/// Length of a beam and its half width at the far end (tiles).
const BEAM_REACH: f32 = 1.7;
const BEAM_HALF: f32 = 0.34;

/// Corner lights and halo on the tower, with the beacon's place and the light it throws when it turns.
fn push_tower_lights(bufs: &mut LampBufs, l: &BuildingPowerLight, ground: f32, units_per_metre: f32) -> Option<(Vec3, LampAnchor)> {
    let share = l.state.window_output();
    let (middle, corners, top_m) = super::layers::fire_station_look::tower_lights(l.hall.filter(|h| h.kind == HallKind::FireStation)?);
    let tile = middle.clamp(l.lo, l.hi - Vec2::splat(0.01)).floor().as_ivec2();
    if share <= 0.0 || l.broken_roof.contains(&tile) {
        return None;
    }
    let top = ground + top_m * units_per_metre;
    let [r, g, b] = BEACON_RED;
    let bulb = [r * share, g * share, b * share, 1.0];
    let mut halo = |at: Vec3, radius: f32| push_glow_disc(&mut bufs.glow, at, Vec3::X, Vec3::Z, radius, [r, g, b, 0.7 * share]);
    for c in corners {
        let (at, half) = (p3(c.x, c.y, top + 0.02), Vec3::splat(0.022));
        bufs.bulbs.open_box(at - half, at + half, bulb, bulb);
        halo(at + Vec3::Y * 0.03, 0.11);
    }
    let at = p3(middle.x, middle.y, top + 0.05);
    halo(at + Vec3::Y * 0.07, if l.on_call { 0.42 } else { 0.2 });
    let light = AuthoredLight {
        colour: Color::srgb(1.0, 0.16, 0.08),
        yard_beacon: false,
        state: l.state,
        active_when: LightWhen::Powered,
        behaviour: LightBehaviour::Steady,
        hz: 0.0,
        irregularity: 0.0,
        seed: 0,
        aim: Some(BEACON_AIM),
        trim: LightTrim::PLAIN,
    };
    Some((at, LampAnchor { pos: at, building: true, warning: false, size: LampSize::Large, level: share, facing: None, authored: Some(light), tint: None }))
}

/// The lamp itself: two bright faces and two dark ones, so its turning shows by day as well.
pub(super) fn beacon_lamp(bright: [f32; 4], dark: [f32; 4]) -> MeshBuf {
    let mut buf = MeshBuf::default();
    buf.open_box(Vec3::splat(-0.05), Vec3::splat(0.05), dark, dark);
    for z in [-0.075, 0.05] {
        buf.open_box(Vec3::new(-0.04, -0.03, z), Vec3::new(0.04, 0.06, z + 0.025), bright, bright);
    }
    buf
}

/// Two flat beams, opposite each other, fading out along their length.
/// `near`: colour at the lamp; `size`: length against a fire station's.
pub(super) fn beacon_beams(near: [f32; 4], size: f32) -> MeshBuf {
    let mut buf = MeshBuf::default();
    let far = [0.0; 4];
    for z in [-1.0, 1.0] {
        let end = |x: f32| Vec3::new(x * size, 0.03, z * BEAM_REACH * size);
        let start = |x: f32| Vec3::new(x, 0.03, z * 0.07);
        buf.quad_colors([start(-0.03), start(0.03), end(BEAM_HALF), end(-BEAM_HALF)], Vec3::Y, [near, near, far, far]);
    }
    // Middle of the soft disc: the texture leaves the colours as they are.
    buf.uvs.fill([0.5, 0.5]);
    buf
}

/// Seconds the turning and blinking lamps have run: real time that stops with the game. Game speed must not
/// speed them up, or they would flash at a rate that can harm. Sole writer [`advance_lamp_clock`].
#[derive(Resource, Debug, Default)]
pub(crate) struct LampClock {
    pub(super) secs: f32,
    /// [`SimVisualTime`] last seen; it stands still while the game is paused.
    seen: f32,
}

fn advance_lamp_clock(time: Res<Time>, visual: Option<Res<SimVisualTime>>, mut clock: ResMut<LampClock>) {
    let Some(visual) = visual.filter(|v| v.secs != clock.seen) else { return };
    clock.seen = visual.secs;
    clock.secs = (clock.secs + time.delta_secs().min(0.25)) % crate::systems::sim_control::SIM_VISUAL_WRAP_S;
}

fn turn_beacons(
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut lamps: Query<(&BeaconTurn, &mut Transform)>,
) {
    let still = motion_still(motion.as_deref());
    for (lamp, mut at) in &mut lamps {
        let turns = if lamp.turning && !still { (clock.secs * BEACON_TURNS_PER_SECOND).fract() } else { 0.0 };
        let rotation = Quat::from_rotation_y(turns * std::f32::consts::TAU);
        if at.rotation != rotation {
            at.rotation = rotation;
        }
    }
}

/// Edge of the road at `side` from its middle `at`, or the far edge where that is a station's drive.
fn road_lamp_place(at: Vec2, side: Vec2, drive_at: impl Fn(Vec2) -> Option<StationHall>) -> Vec2 {
    if drive_at(at + side).is_some_and(|h| h.out.dot(side) < 0.0) { at - side } else { at + side }
}

/// The two lamp books (one domain: power-light presentation).
#[derive(SystemParam)]
pub(crate) struct PowerLampBooks<'w> {
    buildings: Res<'w, BuildingPowerLights>,
    street: Res<'w, StreetPowerLights>,
    packages: Option<Res<'w, StudioPackageBook>>,
}

/// Wall side (local bays) and height (m) of a wall lamp or sign. Same rule as the Studio
/// (`study_preview.wall_light_face`): the street side, or the east side when a building stands
/// there; a lamp hangs on the ground floor and a sign on the top one.
fn wall_mount(package: &StudioPackage, row: &AuthoredLightRow) -> Option<(Vec2, f32)> {
    if row.kind != "Wall lamp" && row.kind != "Sign" {
        return None;
    }
    let bay = (Vec2::from_array(row.local_m) / 4.0).floor().as_uvec2();
    let floors = |x, y| package.cells.iter().find(|b| (b.x, b.y) == (x, y)).map_or(0, |b| b.floors);
    let east = floors(bay.x, bay.y + 1) > 0 && floors(bay.x + 1, bay.y) == 0;
    let storeys_below = if row.kind == "Sign" { floors(bay.x, bay.y).saturating_sub(1) } else { 0 };
    Some((if east { Vec2::X } else { Vec2::Y }, row.height_m + 3.0 * storeys_below as f32))
}

fn package_lamps(
    package: &StudioPackage,
    building: &BuildingPowerLight,
    origin: Vec2,
    turns: u8,
    mirror: bool,
    ground: f32,
    units_per_metre: f32,
) -> Vec<LampAnchor> {
    package.bays["lights"].as_array().into_iter().flatten().enumerate()
        .filter_map(|(index, value)| {
            let row: AuthoredLightRow = serde_json::from_value(value.clone()).ok()?;
            let [x, y] = row.local_m;
            let tile = origin + package.local_point(x / 4.0, y / 4.0, turns, mirror);
            if building.broken_roof.contains(&tile.floor().as_ivec2()) {
                return None;
            }
            let step = |d: Vec2| package.local_point(d.x, d.y, turns, mirror) - package.local_point(0.0, 0.0, turns, mirror);
            let wall = wall_mount(package, &row).map(|(side, height_m)| (step(side).normalize_or_zero(), height_m));
            let (at, height_m) = wall.map_or((tile, row.height_m), |(out, height_m)| (tile + out * (HALF_BAY + WALL_GAP), height_m));
            let aim = row.aim_deg.map(|degrees| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let direction = package.local_point(-sin, cos, turns, mirror)
                    - package.local_point(0.0, 0.0, turns, mirror);
                LightAim {
                    radians: (-direction.x).atan2(direction.y),
                    swivel: row.swivel.unwrap_or(LightSwivel::Fixed),
                    arc: row.sweep_arc_deg.unwrap_or(0.0).to_radians(),
                    turns_per_second: row.turn_rpm.unwrap_or(0.0) / 60.0 * if mirror { -1.0 } else { 1.0 },
                }
            });
            let colour = Color::from(Srgba::hex(&row.colour).ok()?);
            Some(LampAnchor {
                pos: p3(at.x, at.y, ground + height_m * units_per_metre),
                building: true,
                warning: row.active_when == LightWhen::Warning,
                size: row.size.unwrap_or(LampSize::authored_default(aim.is_some())),
                level: authored_lamp_on(building.state, row.active_when, LightBehaviour::Steady, 0.0),
                facing: wall.map(|(out, _)| off_wall(out)),
                authored: Some(AuthoredLight {
                    colour,
                    yard_beacon: false,
                    state: building.state,
                    active_when: row.active_when,
                    behaviour: row.behaviour,
                    hz: row.pulse_hz,
                    irregularity: row.irregularity,
                    seed: mix64(building.entity.to_bits() ^ index as u64),
                    aim,
                    trim: LightTrim { glow: row.glow, brightness: row.brightness, reach: row.reach },
                }),
                tint: None,
            })
        }).collect()
}

/// Window / entrance light anchors read from the Studio emission mask for the building's supply
/// state. The facade draws the window glow; these anchors drive the shared point-light pool so the
/// lit windows throw real light near the camera. The red channel is a window, the blue channel the
/// entrance glazing; the roof-lamp (green) row is already covered by the authored `lights` rows, so
/// it is not re-read here. Off / unpowered windows emit nothing (the off mask is black, and the
/// facade goes dark), and `Short` windows read the dimmer brownout mask.
fn package_window_lights(
    package: &StudioPackage,
    building: &BuildingPowerLight,
    origin: Vec2,
    turns: u8,
    mirror: bool,
    ground: f32,
    units_per_metre: f32,
) -> Vec<LampAnchor> {
    let state = building.state;
    if state.window_output() <= 0.0 {
        return Vec::new();
    }
    let mask = &package.masks[match state {
        PowerLightState::Powered => 0,
        PowerLightState::Short => 1,
        _ => 2,
    }];
    let storey = 3.0 * units_per_metre;
    let point = |x: f32, y: f32| origin + package.local_point(x, y, turns, mirror);
    let floors_at: HashMap<IVec2, u32> = package.cells.iter().map(|b| (IVec2::new(b.x as i32, b.y as i32), b.floors)).collect();
    let mut out = Vec::new();
    for b in &package.cells {
        if b.column >= mask.width() {
            continue;
        }
        let corners = [
            point(b.x as f32, b.y as f32),
            point(b.x as f32 + 1.0, b.y as f32),
            point(b.x as f32 + 1.0, b.y as f32 + 1.0),
            point(b.x as f32, b.y as f32 + 1.0),
        ];
        let centre = (corners[0] + corners[1] + corners[2] + corners[3]) * 0.25;
        // A bay without an intact roof draws a column stub, not windows (same as the facade).
        if building.broken_roof.contains(&centre.floor().as_ivec2()) {
            continue;
        }
        for floor in 0..b.floors {
            let h = ground + (floor as f32 + 0.55) * storey;
            for face in 0..4u32 {
                let row = 4 * floor + face;
                if row >= mask.height() {
                    continue;
                }
                let px = mask.get_pixel(b.column, row);
                if px[0] == 0 && px[2] == 0 {
                    continue;
                }
                let fi = face as usize;
                let a = corners[(fi + 1) % 4];
                let z = corners[(fi + 2) % 4];
                let outward = ((a + z) * 0.5 - centre).normalize_or_zero();
                // A wall another bay stands against has no window to shine from.
                let beside = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y][fi] + IVec2::new(b.x as i32, b.y as i32);
                if floors_at.get(&beside).is_some_and(|f| *f > floor) {
                    continue;
                }
                let at = centre + outward * (HALF_BAY + WALL_GAP);
                out.push(LampAnchor {
                    pos: p3(at.x, at.y, h),
                    facing: Some(off_wall(outward)),
                    building: true,
                    warning: false,
                    size: LampSize::Large,
                    level: state.window_output(),
                    authored: None,
                    tint: None,
                });
            }
        }
    }
    out
}

fn clear_authored_glow(commands: &mut Commands, entities: &mut Vec<Entity>) {
    for entity in entities.drain(..) {
        commands.entity(entity).despawn();
    }
}

pub(crate) fn sync_pixel_world_power_lights(
    mut commands: Commands,
    view: PowerLightView,
    books: PowerLampBooks,
    sites: Query<(&PlannedSite, &ConstructionSite, &SiteFootprint, Option<&SiteStageProgress>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<PowerLampMaterials>,
    mut anchors: ResMut<PowerLampAnchors>,
    mut state: Local<PowerLightLayerState>,
) {
    if !pixel_world_on(&view.mode, &view.cam, &view.field) {
        for e in state.entity.iter().flatten() {
            commands.entity(*e).try_insert(Visibility::Hidden);
        }
        if !anchors.lit.is_empty() {
            anchors.lit.clear();
        }
        state.key = None;
        clear_authored_glow(&mut commands, &mut state.authored_glow);
        return;
    }
    let field = view.field.as_ref();
    state.frames_since_drape = state.frames_since_drape.saturating_add(1);
    if state.key.is_none() || field.ground_revision != state.ground_rev && state.frames_since_drape >= GROUND_REDRAPE_FRAMES {
        state.ground_rev = field.ground_revision;
        state.frames_since_drape = 0;
    }
    // Street lamps are built for the part of the map in view.
    let cull = GroundCullRect::from_camera_stepped(&view.cam, 4.0, LAMP_VIEW_STEP);
    let seen = if books.street.lights.is_empty() || !view.cam.active {
        0
    } else {
        [cull.min, cull.max].into_iter().flat_map(|p| p.to_array()).fold(0, |k, v| mix64(k ^ v as i64 as u64))
    };
    let key = mix64(seen ^ state.ground_rev ^ books.buildings.revision.rotate_left(21) ^ books.street.revision.rotate_left(42));
    if state.key == Some(key) && !books.packages.as_ref().is_some_and(|p| p.is_changed()) {
        return;
    }
    state.key = Some(key);
    clear_authored_glow(&mut commands, &mut state.authored_glow);

    let mut bufs = LampBufs {
        posts: MeshBuf::default(),
        bulbs: MeshBuf::default(),
        glow: MeshBuf::default(),
        warning: MeshBuf::default(),
    };
    let mut lit = Vec::new();
    for l in &books.buildings.lights {
        let Ok((planned, site, fp, stage)) = sites.get(l.entity) else {
            continue;
        };
        let progress = stage.map_or(0.0, |s| s.progress);
        let Some((_, mut roof)) = super::layers::site_vertical_extent(planned, site, progress, fp.tiles.iter(), field) else {
            continue;
        };
        if let Some((package, origin)) = planned.catalog_id.as_deref().and_then(|id| {
            books.packages.as_ref()?.site_package(
                id, l.package_revision, (l.lo.as_ivec2(), (l.hi - l.lo).as_uvec2()),
                (IVec2::new(planned.origin.x as i32, planned.origin.z as i32),
                 UVec2::new(planned.footprint.width, planned.footprint.depth)),
                planned.rotation_quarter_turns(),
            )
        }) {
            let ground = fp.tiles.iter()
                .filter_map(|t| field.index(t.x, t.y).map(|i| field.ground[i]))
                .fold(f32::NEG_INFINITY, f32::max);
            roof = ground + package.cells.iter().map(|b| b.floors).max().unwrap_or(1) as f32 * 3.0 * field.units_per_metre;
            let fixtures = package_lamps(
                package,
                l,
                origin,
                planned.rotation_quarter_turns(),
                planned.placement.as_ref().is_some_and(|p| p.mirror_x),
                ground,
                field.units_per_metre,
            );
            let warning = matches!(l.state, PowerLightState::Short | PowerLightState::Unpowered);
            let authored = package.bays["lights"].as_array().is_some_and(|rows| !rows.is_empty());
            let keep_default = !authored || warning && !fixtures.is_empty() && !fixtures.iter().any(|a| a.warning);
            for fixture in fixtures {
                let Some(authored) = fixture.authored else { continue };
                let rgb = authored.colour.to_linear();
                let lit_now = authored_lamp_on(authored.state, authored.active_when, LightBehaviour::Steady, 0.0) > 0.0;
                push_fixture(&mut bufs, &fixture, if lit_now { [rgb.red, rgb.green, rgb.blue, 1.0] } else { LAMP_OFF }, field.units_per_metre);
                let mut glow = MeshBuf::default();
                push_glow_disc(&mut glow, Vec3::ZERO, Vec3::X, Vec3::Y, LampSize::Small.measures().halo_r * fixture.body_scale() * authored.trim.glow, [rgb.red, rgb.green, rgb.blue, 0.9]);
                state.authored_glow.push(commands.spawn((
                    AuthoredLightGlow { light: authored, at: fixture.pos },
                    Mesh3d(meshes.add(glow.into_mesh())),
                    MeshMaterial3d(materials.glow.clone()),
                    Transform::from_translation(fixture.pos),
                    Visibility::Hidden,
                    bevy::light::NotShadowCaster,
                    layer(),
                    Pickable::IGNORE,
                )).id());
                if lit_now && fixture.size.throws_light() {
                    lit.push(fixture);
                }
            }
            // Window / entrance masks feed the same pool; the facade already draws their glow.
            lit.extend(package_window_lights(
                package,
                l,
                origin,
                planned.rotation_quarter_turns(),
                planned.placement.as_ref().is_some_and(|p| p.mirror_x),
                ground,
                field.units_per_metre,
            ));
            if !keep_default {
                continue;
            }
        }
        if let Some(kind) = HallKind::of(planned).filter(|_| site.phase == SiteConstructionPhase::Operational) {
            let storeys = 3.0 * f32::from(super::layers::fire_station_look::floors(kind)) * field.units_per_metre;
            push_station_signs(&mut bufs, &mut lit, l, roof - storeys, field.units_per_metre);
            if let Some((at, light)) = push_tower_lights(&mut bufs, l, roof - storeys, field.units_per_metre) {
                let mut spawn = |mesh: MeshBuf, material: &Handle<StandardMaterial>| {
                    commands.spawn((
                        BeaconTurn { turning: l.on_call },
                        Mesh3d(meshes.add(mesh.into_mesh())),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(at),
                        bevy::light::NotShadowCaster,
                        layer(),
                        Pickable::IGNORE,
                    )).id()
                };
                state.authored_glow.push(spawn(beacon_lamp([1.0, 0.16, 0.08, 1.0], [0.22, 0.01, 0.01, 1.0]), &materials.bulb));
                if l.on_call {
                    state.authored_glow.push(spawn(beacon_beams([1.0, 0.12, 0.06, 0.85 * l.state.window_output()], 1.0), &materials.glow));
                    lit.push(light);
                }
            }
            // The sign shows that it has power; the roof lamp only warns.
            if l.state == PowerLightState::Powered {
                continue;
            }
        }
        if l.broken_roof.contains(&l.centre.floor().as_ivec2()) {
            continue;
        }
        push_lamp(&mut bufs, &mut lit, l.centre, roof, 0.18, LampSize::Large.measures().bulb_half, lamp_look(true, l.state), LampSize::Large, true, [0.30, 0.30, 0.32, 1.0], 1.0);
    }
    for l in &books.street.lights {
        if !l.fixture.drawn() {
            continue;
        }
        // Road lamps stand at the road edge (left of travel), on a deck over water.
        let drive_at = |p: Vec2| books.buildings.lights.iter().filter_map(|b| b.hall).find(|h| h.in_drive(p));
        let at = match l.kind {
            StreetLightKind::Road => view
                .road
                .0
                .iter()
                .find(|s| {
                    let d = s.b - s.a;
                    let len2 = d.length_squared();
                    len2 > 1e-8 && (l.at - (s.a + d * ((l.at - s.a).dot(d) / len2).clamp(0.0, 1.0))).length_squared() < 1e-3
                })
                .map_or(l.at, |s| {
                    let dir = (s.b - s.a).normalize_or_zero();
                    road_lamp_place(l.at, Vec2::new(-dir.y, dir.x) * (s.half_width + 0.08), drive_at)
                }),
            StreetLightKind::Entrance if drive_at(l.at).is_some() => continue,
            StreetLightKind::Entrance => l.at,
        };
        if view.cam.active && !cull.contains_point(at) {
            continue;
        }
        let base = view.road.deck_height_at(l.at).unwrap_or_else(|| field.surface_max_around(at));
        let pole_h = (l.pole_h_m * field.units_per_metre).clamp(0.22, 1.4);
        let (h, half, pole) = match (l.kind, l.fixture) {
            (StreetLightKind::Road, StreetLampFixture::BurntOut) => {
                (pole_h * 0.72, l.bulb_half * 0.7, [0.16, 0.13, 0.11, 1.0])
            }
            (StreetLightKind::Road, StreetLampFixture::Stub) => (pole_h, l.bulb_half, [0.22, 0.20, 0.18, 1.0]),
            (StreetLightKind::Road, _) => (pole_h, l.bulb_half, [0.30, 0.30, 0.32, 1.0]),
            (StreetLightKind::Entrance, _) => (pole_h * 0.6, LampSize::Normal.measures().bulb_half, [0.30, 0.30, 0.32, 1.0]),
        };
        let look = if l.fixture.can_light() { street_lamp_look(false, l.state, l.colour) } else { lamp_look(false, PowerLightState::Dark) };
        let level = if l.state == PowerLightState::Short { 0.35 } else { 1.0 };
        push_lamp(&mut bufs, &mut lit, at, base, h, half, look, LampSize::Normal, false, pole, level);
    }
    anchors.lit = lit;

    let LampBufs { posts, bulbs, glow, warning } = bufs;
    for (i, (pass, buf)) in PASSES.into_iter().zip([posts, bulbs, glow, warning]).enumerate() {
        let material = match pass {
            PixelWorldPowerLightPass::Posts => materials.post.clone(),
            PixelWorldPowerLightPass::Bulbs => materials.bulb.clone(),
            PixelWorldPowerLightPass::Glow => materials.glow.clone(),
            PixelWorldPowerLightPass::Warning => materials.warning.clone(),
        };
        let before = state.mesh[i].as_ref().map(Handle::id);
        let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(&mut meshes, &mut state.mesh[i], buf.into_mesh());
        let vis = if drawable { Visibility::Inherited } else { Visibility::Hidden };
        let Some(mesh) = state.mesh[i].clone() else {
            continue;
        };
        match state.entity[i] {
            Some(e) if before == Some(mesh.id()) => {
                commands.entity(e).try_insert(vis);
            }
            Some(e) => {
                commands.entity(e).try_insert((Mesh3d(mesh), vis));
            }
            None => {
                let mut ec = commands.spawn((pass, Mesh3d(mesh), MeshMaterial3d(material), Transform::IDENTITY, vis, layer(), Pickable::IGNORE));
                // Only posts throw shadows: a bulb or halo round a point light would black it out.
                if pass != PixelWorldPowerLightPass::Posts {
                    ec.insert(bevy::light::NotShadowCaster);
                }
                state.entity[i] = Some(ec.id());
            }
        }
    }
}

/// Night glow strength and the warning blink, driven through the two additive materials (no
/// remesh: the lamp meshes only rebuild when a lamp changes).
pub(crate) fn animate_power_lamp_materials(
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    materials: Res<PowerLampMaterials>,
    mut assets: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<(u8, bool)>>,
) {
    let strength = lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor));
    let step = (strength * 20.0).round() as u8;
    let blink = warning_lit(clock.secs, motion_still(motion.as_deref()));
    if *last == Some((step, blink)) {
        return;
    }
    *last = Some((step, blink));
    let k = f32::from(step) / 20.0;
    if let Some(mut m) = assets.get_mut(&materials.glow) {
        m.base_color = Color::linear_rgba(k, k, k, 1.0);
    }
    if let Some(mut m) = assets.get_mut(&materials.warning) {
        let w = if blink { k.max(0.6) } else { 0.0 };
        m.base_color = Color::linear_rgba(w, w, w, 1.0);
    }
}

fn animate_authored_light_glow(
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    cam: Res<PixelWorldCameraFrame>,
    mut fixtures: Query<(&AuthoredLightGlow, &mut Transform, &mut Visibility)>,
) {
    let seconds = clock.secs;
    let still = motion_still(motion.as_deref());
    for (fixture, mut transform, mut visible) in &mut fixtures {
        let level = fixture.light.level(seconds, still);
        let visibility = if level > 0.01 { Visibility::Inherited } else { Visibility::Hidden };
        visible.set_if_neq(visibility);
        transform.set_if_neq(Transform {
            translation: fixture.at + (cam.eye - fixture.at).normalize_or_zero() * GLOW_LIFT,
            rotation: cam.rotation,
            scale: Vec3::splat(level.sqrt()),
        });
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerLampLightSlot(pub u8);

/// A fixed pool on the voxel layer, given to the lit lamps nearest the camera
/// focus (re-picked every few frames), dimmed by day and off when the voxel view is.
///
/// Own pool rather than `pipelines::light::LocalLightPlugin`: that pool lives in map-plane space
/// on the default layer, scores against the top-down camera and is fed by fire; voxel-space
/// lamps would light the wrong place there.
pub(crate) fn sync_power_lamp_point_lights(
    mut commands: Commands,
    cam: Res<PixelWorldCameraFrame>,
    anchors: Res<PowerLampAnchors>,
    yards: Res<YardLampAnchors>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    clock: Res<LampClock>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut slots: Query<(
        Entity,
        &PowerLampLightSlot,
        Option<&mut PointLight>,
        Option<&mut SpotLight>,
        &mut Transform,
        &mut Visibility,
    )>,
    mut picked: Local<(u32, Vec<LampAnchor>)>,
) {
    if slots.is_empty() {
        for i in 0..LAMP_LIGHT_POOL {
            commands.spawn((
                PowerLampLightSlot(i as u8),
                PointLight {
                    intensity: 0.0,
                    range: 2.5,
                    radius: 0.05,
                    shadow_maps_enabled: i < LAMP_SHADOWED_LIGHTS,
                    ..default()
                },
                Transform::default(),
                Visibility::Hidden,
                layer(),
            ));
        }
        return;
    }
    let night_k = lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor));
    // By day the sun drowns the lamps: no lights, no cluster or shadow cost.
    let on = cam.active && night_k > 0.4 && !(anchors.lit.is_empty() && yards.0.is_empty());
    picked.0 = picked.0.wrapping_add(1);
    if on && (picked.0.is_multiple_of(10) || picked.1.is_empty() || anchors.is_changed() || yards.is_changed()) {
        let focus = p3(cam.focus.x, cam.focus.y, cam.focus_height);
        let lit = [anchors.lit.as_slice(), &yards.0].concat();
        picked.1 = nearest_lit_lamps(&lit, focus, LAMP_LIGHT_POOL);
    }
    let seconds = clock.secs;
    let still = motion_still(motion.as_deref());
    // A resting lamp's light rests with it.
    let turned = if still { 0.0 } else { seconds };
    let blink = warning_lit(seconds, still);
    for (entity, slot, point, spot, mut tf, mut vis) in &mut slots {
        let Some(a) = picked.1.get(slot.0 as usize).filter(|_| on) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        let (lumens, range) = a.thrown();
        let (colour, lumens, range) = match (a.authored, a.warning, a.building) {
            (Some(light), ..) => {
                let colour = if light.yard_beacon { beacon_tint(turned, still).into() } else { light.colour };
                (colour, lumens * light.level(seconds, still), range)
            }
            (None, true, _) => (Color::srgb(1.0, 0.12, 0.06), if blink { 2_500.0 } else { 0.0 }, 2.0),
            (None, false, true) => (Color::srgb(1.0, 0.80, 0.50), lumens, range),
            (None, false, false) => {
                let colour = a.tint.map_or(Color::srgb(1.0, 0.82, 0.55), |c| Color::linear_rgba(c[0], c[1], c[2], 1.0));
                (colour, lumens, range)
            }
        };
        // Many windows light one yard together, so each throws little.
        let lumens = if a.facing.is_some() && a.authored.is_none() { lumens * 0.35 } else { lumens };
        let lumens = if a.authored.is_some() { lumens } else { lumens * a.level };
        let pos = a.pos - Vec3::Y * 0.02;
        if tf.translation != pos {
            tf.translation = pos;
        }
        let intensity = lumens * night_k;
        let shadows = usize::from(slot.0) < LAMP_SHADOWED_LIGHTS;
        let beam = a.authored.and_then(|light| light.aim).map(|aim| aim.direction(turned));
        if let Some(direction) = beam.or(a.facing) {
            let (inner_angle, outer_angle) = if beam.is_some() { (0.0, std::f32::consts::FRAC_PI_4) } else { (0.5, 1.3) };
            let rotation = Transform::IDENTITY.looking_to(direction, Vec3::Y).rotation;
            if tf.rotation != rotation {
                tf.rotation = rotation;
            }
            if let Some(mut light) = spot {
                if light.intensity != intensity || light.color != colour || light.range != range || light.outer_angle != outer_angle {
                    light.inner_angle = inner_angle;
                    light.outer_angle = outer_angle;
                    light.intensity = intensity;
                    light.color = colour;
                    light.range = range;
                }
            } else {
                commands.entity(entity).remove::<PointLight>().insert(SpotLight {
                    intensity, color: colour, range, inner_angle, outer_angle, shadow_maps_enabled: shadows, ..default()
                });
            }
        } else if let Some(mut light) = point {
            if light.intensity != intensity || light.color != colour || light.range != range {
                light.intensity = intensity;
                light.color = colour;
                light.range = range;
            }
        } else {
            commands.entity(entity).remove::<SpotLight>().insert(PointLight {
                intensity, color: colour, range, radius: 0.05, shadow_maps_enabled: shadows, ..default()
            });
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }
}

/// The `n` lit lamps nearest `focus`, nearest first (slot 0.. get shadows). A dim lamp counts as
/// farther away, so a brownout never takes a light from a bright building at the same distance.
#[must_use]
pub fn nearest_lit_lamps(lit: &[LampAnchor], focus: Vec3, n: usize) -> Vec<LampAnchor> {
    let aimed = |a: &LampAnchor| a.authored.is_some_and(|light| light.aim.is_some());
    let (mut spots, mut points): (Vec<_>, Vec<_>) = lit.iter().copied().partition(aimed);
    let distance = |a: &LampAnchor| a.pos.distance_squared(focus) / a.level.max(0.01);
    let nearest = |rows: &mut Vec<LampAnchor>, limit: usize| {
        if rows.len() > limit {
            rows.select_nth_unstable_by(limit, |a, b| distance(a).total_cmp(&distance(b)));
            rows.truncate(limit);
        }
        rows.sort_by(|a,b|distance(a).total_cmp(&distance(b)));
    };
    nearest(&mut spots, SPOT_BUDGET.min(n));
    nearest(&mut points, n - spots.len());
    // The first two selected slots own the shared shadow budget.
    spots.extend(points);
    spots
}

/// Registers the lamp books, publishers and the voxel lamp layer.
pub(crate) struct PowerLightsPlugin;

impl Plugin for PowerLightsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BuildingPowerLights>()
            .init_resource::<StreetPowerLights>()
            .init_resource::<PowerLampAnchors>()
            .init_resource::<PowerLampMaterials>()
            .init_resource::<LampClock>()
            .init_resource::<YardLightPlaces>()
            .init_resource::<YardLampAnchors>()
            .init_resource::<YardBeaconMaterials>()
            .init_resource::<StreetLampCorridorBook>()
            .init_resource::<StreetLampPaintBook>()
            .init_resource::<StreetLampResidualBook>()
            .init_resource::<StreetLampResidualOps>()
            .init_resource::<StreetLampStrokeQueue>()
            .init_resource::<StreetLampStyleBook>()
            .add_systems(Startup, load_street_lamp_styles)
            .add_systems(
                PostUpdate,
                (
                    publish_building_power_lights.in_set(super::PixelWorldViewSet::BuildingSupply),
                    drain_street_lamp_strokes,
                    publish_street_lamp_corridors.after(super::roads::publish_pixel_world_road_surface),
                    apply_street_lamp_residuals.after(publish_street_lamp_corridors).after(drain_street_lamp_strokes),
                    publish_street_power_lights.after(apply_street_lamp_residuals),
                    sync_pixel_world_power_lights,
                    advance_lamp_clock,
                    sync_yard_lights.after(super::yards::sync_pixel_world_yard_stock),
                    (animate_power_lamp_materials, animate_yard_beacons, animate_authored_light_glow, turn_beacons, sync_power_lamp_point_lights),
                )
                    .chain()
                    .in_set(super::PixelWorldViewSet::Layers)
                    .run_if(crate::gui::in_simulation_or_editor_map),
            );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_street_lamp_stands_in_a_stations_drive() {
        let road = Vec2::new(11.5, 22.5);
        let hall = StationHall::on_plot(Vec2::new(10.0, 23.0), Vec2::new(13.0, 25.0), Some(road));
        // A lamp at the road's edge on the station's side goes over the road; one further on stays.
        let side = Vec2::new(0.0, 0.3);
        let place = |at: Vec2| road_lamp_place(at, side, |p| Some(hall).filter(|h| h.in_drive(p)));
        assert_eq!(place(road), road - side);
        assert_eq!(road_lamp_place(road, -side, |p| Some(hall).filter(|h| h.in_drive(p))), road - side, "far side already");
        assert_eq!(place(Vec2::new(16.0, 22.5)), Vec2::new(16.0, 22.8));
        assert!(hall.in_drive(road + side) && !hall.in_drive(hall.min.midpoint(hall.max)));
    }

    #[test]
    fn the_station_beacon_throws_its_light_where_its_beams_point() {
        let station = |state, on_call| BuildingPowerLight {
            entity: Entity::PLACEHOLDER, centre: Vec2::new(1.5, 1.0), lo: Vec2::ZERO, hi: Vec2::new(3.0, 2.0),
            state, shell_key: 0, package_revision: None, on_call, hall: Some(StationHall::on_plot(Vec2::ZERO, Vec2::new(3.0, 2.0), None)), broken_roof: vec![],
        };
        let mut bufs = LampBufs { posts: MeshBuf::default(), bulbs: MeshBuf::default(), glow: MeshBuf::default(), warning: MeshBuf::default() };
        assert!(push_tower_lights(&mut bufs, &station(PowerLightState::Unpowered, true), 0.0, 0.0625).is_none());
        assert!(bufs.glow.is_empty() && bufs.bulbs.is_empty(), "dark without power");
        let (at, light) = push_tower_lights(&mut bufs, &station(PowerLightState::Powered, true), 0.0, 0.0625).expect("lit");
        assert!(at.y > 1.6 && !bufs.bulbs.is_empty());
        let aim = light.authored.and_then(|a| a.aim).expect("a turning light");
        for seconds in [0.0, 0.3, 1.1] {
            let turned = Quat::from_rotation_y(seconds * BEACON_TURNS_PER_SECOND * std::f32::consts::TAU) * Vec3::NEG_Z;
            let thrown = aim.direction(seconds);
            assert!(turned.dot(Vec3::new(thrown.x, 0.0, thrown.z).normalize()) > 0.999);
        }
    }

    #[test]
    fn turning_lamps_keep_real_time_at_any_game_speed_and_stop_on_pause() {
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        app.insert_resource(time).init_resource::<LampClock>().add_systems(Update, advance_lamp_clock);
        for visual in [1.2, 2.4, 2.4, 2.4] {
            app.insert_resource(SimVisualTime { secs: visual });
            app.update();
        }
        let secs = app.world().resource::<LampClock>().secs;
        assert!((secs - 0.2).abs() < 1e-4, "two frames at x12, then paused: {secs}");
    }

    #[test]
    fn authored_behaviours_and_supply_gates_follow_studio() {
        use LightBehaviour::*;
        use LightWhen::{Running, Warning};
        use PowerLightState::*;
        assert_eq!(authored_lamp_on(Powered, Running, Steady, 0.25), 1.0);
        assert_eq!(authored_lamp_on(Dark, Running, Steady, 0.25), 0.0);
        assert_eq!(authored_lamp_on(Short, Running, Steady, 0.25), 0.35);
        assert_eq!(authored_lamp_on(Unpowered, Running, Steady, 0.25), 0.0);
        for supply in [Short, Unpowered] {
            assert_eq!(authored_lamp_on(supply, Warning, Blink, 0.25), 1.0);
            assert_eq!(authored_lamp_on(supply, Warning, Blink, 0.75), 0.0);
        }
        assert_eq!(authored_lamp_on(Powered, Warning, Blink, 0.25), 0.0);
        assert_eq!(authored_lamp_on(Powered, Running, Pulse, 0.0), 1.0);
        assert_eq!(authored_lamp_on(Powered, Running, Pulse, 0.5), 0.0);
        let flicker = AuthoredLight {
            colour: Color::WHITE, yard_beacon: false, state: Powered, active_when: Running,
            behaviour: Flicker, hz: 1.0, irregularity: 1.0, seed: 5, aim: None, trim: LightTrim::PLAIN,
        };
        assert!((0..120).any(|step| flicker.level(step as f32 / 12.0, false) < 1.0));
    }

    #[test]
    fn reduced_motion_holds_the_warning_lamps_lit() {
        let mut app = App::new();
        app.init_resource::<Assets<StandardMaterial>>()
            .init_resource::<PowerLampMaterials>()
            // A moment in the dark half of the blink.
            .insert_resource(LampClock { secs: WARNING_BLINK_PERIOD_S * 0.75, seen: 0.0 })
            .add_systems(Update, animate_power_lamp_materials);
        let shine = |app: &mut App, enabled| {
            app.insert_resource(ReducedMotionSettings { enabled });
            app.update();
            let handle = app.world().resource::<PowerLampMaterials>().warning.clone();
            app.world().resource::<Assets<StandardMaterial>>().get(&handle).map(|m| m.base_color.to_linear().red)
        };
        assert!(shine(&mut app, true).is_some_and(|r| r > 0.5), "lit at rest");
        assert_eq!(shine(&mut app, false), Some(0.0), "blinking again with the option off");
    }

    #[test]
    fn reduced_motion_holds_authored_lamps_at_their_supplied_output() {
        use LightBehaviour::*;
        use PowerLightState::*;
        for behaviour in [Blink, Pulse, Flicker] {
            let lamp = |state| AuthoredLight {
                colour: Color::WHITE, yard_beacon: false, state, active_when: LightWhen::Running,
                behaviour, hz: 1.0, irregularity: 1.0, seed: 5, aim: None, trim: LightTrim::PLAIN,
            };
            for step in 0..120 {
                let t = step as f32 / 12.0;
                assert_eq!(lamp(Powered).level(t, true), 1.0);
                assert_eq!(lamp(Short).level(t, true), 0.35);
                assert_eq!(lamp(Unpowered).level(t, true), 0.0);
            }
        }
    }

    #[test]
    fn authored_anchor_and_beam_follow_each_quarter_turn() {
        let package = StudioPackage {
            bays: serde_json::json!({"lights": [{
                "local_m": [2.0, 6.0], "height_m": 4.0, "colour": "#fedcba",
                "active_when": "Running", "behaviour": "Steady", "pulse_hz": 1.0,
                "irregularity": 0.0, "aim_deg": 0.0, "swivel": "Fixed"
            }]}),
            cells: Vec::new(),
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::new(4, 8), vec![]),
            size: UVec2::new(4, 8),
            masks: std::array::from_fn(|_| image::RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: Default::default(),
        };
        let mut building = BuildingPowerLight {
            broken_roof: vec![],
            entity: Entity::PLACEHOLDER, centre: Vec2::ZERO, lo: Vec2::new(10.0, 20.0),
            hi: Vec2::new(11.0, 22.0), state: PowerLightState::Powered, shell_key: 0,
            package_revision: None, on_call: false, hall: None,
        };
        let expected = [
            (Vec2::new(0.125, 0.375), Vec3::NEG_Z),
            (Vec2::new(1.625, 0.125), Vec3::NEG_X),
            (Vec2::new(0.875, 1.625), Vec3::Z),
            (Vec2::new(0.375, 0.875), Vec3::X),
        ];
        for (turns, (offset, facing)) in expected.into_iter().enumerate() {
            let fixtures = package_lamps(&package, &building, building.lo, turns as u8, false, 3.0, 0.25);
            let fixture = fixtures[0];
            assert_eq!(nearest_lit_lamps(&[fixture; 7], Vec3::ZERO, LAMP_LIGHT_POOL).len(), SPOT_BUDGET);
            let tile = building.lo + offset;
            assert_eq!(fixture.pos, p3(tile.x, tile.y, 4.0));
            building.broken_roof.push(tile.floor().as_ivec2());
            assert!(package_lamps(&package, &building, building.lo, turns as u8, false, 3.0, 0.25).is_empty());
            building.broken_roof.clear();
            let aim = fixture.authored.unwrap().aim.unwrap();
            let actual = aim.direction(0.0);
            assert!((Vec3::new(actual.x, 0.0, actual.z) - facing).length() < 1e-5);
        }
    }

    #[test]
    fn wall_fixtures_hang_outside_their_wall() {
        use super::super::studio_package::Bay;
        let bay = |x: u32, y: u32, floors: u32| -> Bay {
            serde_json::from_value(serde_json::json!({
                "x": x, "y": y, "column": 0, "floors": floors, "bay_in_tile": [x, y],
                "entrance_face": null, "door_hint": null
            })).unwrap()
        };
        let lamp = |kind: &str, height_m: f32| serde_json::json!({
            "local_m": [6.0, 6.0], "height_m": height_m, "kind": kind, "colour": "#ffc878",
            "active_when": "Powered", "behaviour": "Steady", "pulse_hz": 1.0, "irregularity": 0.0
        });
        let mut package = StudioPackage {
            bays: serde_json::json!({"lights": [lamp("Wall lamp", 2.2), lamp("Sign", 2.2), lamp("Roof lamp", 6.55)]}),
            cells: vec![bay(1, 1, 2)],
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::new(4, 4), vec![]),
            size: UVec2::new(4, 4),
            masks: std::array::from_fn(|_| image::RgbImage::new(1, 9)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: Default::default(),
        };
        let building = BuildingPowerLight {
            broken_roof: vec![],
            entity: Entity::PLACEHOLDER, centre: Vec2::ZERO, lo: Vec2::ZERO, hi: Vec2::ONE,
            state: PowerLightState::Powered, shell_key: 0, package_revision: None, on_call: false, hall: None,
        };
        let near = |a: Vec3, b: Vec3| assert!((a - b).length() < 1e-4, "{a} vs {b}");
        let lamps = package_lamps(&package, &building, Vec2::ZERO, 0, false, 0.0, 1.0);
        near(lamps[0].pos, p3(0.375, 0.375 + 0.145, 2.2));
        near(lamps[1].pos, p3(0.375, 0.375 + 0.145, 5.2));
        near(lamps[2].pos, p3(0.375, 0.375, 6.55));
        assert!(lamps[0].facing.is_some() && lamps[2].facing.is_none());
        // A building on the street side moves the lamp round to the east wall.
        package.cells.push(bay(1, 2, 1));
        let lamps = package_lamps(&package, &building, Vec2::ZERO, 0, false, 0.0, 1.0);
        near(lamps[0].pos, p3(0.375 + 0.145, 0.375, 2.2));
        // And the shared wall between two bays lights nothing.
        for y in 0..4 {
            package.masks[0].put_pixel(0, y, image::Rgb([255, 0, 0]));
        }
        package.cells = vec![bay(1, 1, 1), bay(1, 2, 1)];
        assert_eq!(package_window_lights(&package, &building, Vec2::ZERO, 0, false, 0.0, 1.0).len(), 6);
    }

    #[test]
    fn window_masks_gate_on_supply_and_follow_rotation() {
        use super::super::studio_package::Bay;
        // One bay, one floor: the emission mask is one column wide and 4 + 1 rows tall.
        let mut masks: [image::RgbImage; 3] = std::array::from_fn(|_| image::RgbImage::new(1, 5));
        // floor 0, face 1 (south): a window (red) in powered + brownout, black in off.
        masks[0].put_pixel(0, 1, image::Rgb([255, 0, 0]));
        masks[1].put_pixel(0, 1, image::Rgb([75, 0, 0]));
        let bay: Bay = serde_json::from_value(serde_json::json!({
            "x": 0, "y": 0, "column": 0, "floors": 1, "bay_in_tile": [0, 0],
            "entrance_face": null, "door_hint": null
        }))
        .unwrap();
        let package = StudioPackage {
            bays: serde_json::json!({"lights": []}),
            cells: vec![bay],
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::new(4, 4), vec![]),
            size: UVec2::new(4, 4),
            masks,
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: Default::default(),
        };
        let building = BuildingPowerLight {
            broken_roof: vec![],
            entity: Entity::PLACEHOLDER,
            centre: Vec2::ZERO,
            lo: Vec2::new(10.0, 20.0),
            hi: Vec2::new(11.0, 21.0),
            state: PowerLightState::Powered,
            shell_key: 0,
            package_revision: None, on_call: false, hall: None,
        };
        let ground = 3.0;
        let upm = 0.25;
        let h = ground + 0.55 * 3.0 * upm;
        // The south face outward direction rotates with the bay across quarter turns.
        let outwards = [Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X];
        let centres = [
            Vec2::new(10.125, 20.125),
            Vec2::new(10.875, 20.125),
            Vec2::new(10.875, 20.875),
            Vec2::new(10.125, 20.875),
        ];
        for (turns, (centre, outward)) in centres.into_iter().zip(outwards).enumerate() {
            let anchors = package_window_lights(
                &package,
                &building,
                Vec2::new(10.0, 20.0),
                turns as u8,
                false,
                ground,
                upm,
            );
            assert_eq!(anchors.len(), 1, "one lit window per state at turn {turns}");
            let a = anchors[0];
            assert!(a.building && !a.warning && a.authored.is_none());
            let expected = p3(centre.x + outward.x * 0.145, centre.y + outward.y * 0.145, h);
            let facing = a.facing.unwrap();
            assert!(facing.dot(p3(outward.x, outward.y, 0.0)) > 0.8 && facing.y < 0.0, "shines out of the wall, not into the room");
            assert!((a.pos - expected).length() < 1e-4, "{a:?} vs {expected}");
        }
        // Brownout keeps windows lit (dimmer mask); unpowered and dark read black.
        let mut b = building.clone();
        b.state = PowerLightState::Short;
        let short = package_window_lights(&package, &b, Vec2::new(10.0, 20.0), 0, false, ground, upm);
        assert_eq!(short.len(), 1);
        assert_eq!(short[0].level, PowerLightState::Short.window_output(), "a dim window throws dim light");
        for state in [PowerLightState::Unpowered, PowerLightState::Dark] {
            b.state = state;
            assert!(package_window_lights(&package, &b, Vec2::new(10.0, 20.0), 0, false, ground, upm).is_empty());
        }
    }

    #[test]
    fn entrance_glazing_and_window_share_one_anchor_per_face() {
        use super::super::studio_package::Bay;
        let mut masks: [image::RgbImage; 3] = std::array::from_fn(|_| image::RgbImage::new(1, 5));
        // Floor 0, face 2 (west): both window (red) and entrance (blue) are lit.
        masks[0].put_pixel(0, 2, image::Rgb([255, 0, 200]));
        let bay: Bay = serde_json::from_value(serde_json::json!({
            "x": 0, "y": 0, "column": 0, "floors": 1, "bay_in_tile": [0, 0],
            "entrance_face": null, "door_hint": null
        }))
        .unwrap();
        let package = StudioPackage {
            bays: serde_json::json!({"lights": []}),
            cells: vec![bay],
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::new(4, 4), vec![]),
            size: UVec2::new(4, 4),
            masks,
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: Default::default(),
        };
        let building = BuildingPowerLight {
            broken_roof: vec![],
            entity: Entity::PLACEHOLDER,
            centre: Vec2::ZERO,
            lo: Vec2::new(10.0, 20.0),
            hi: Vec2::new(11.0, 21.0),
            state: PowerLightState::Powered,
            shell_key: 0,
            package_revision: None, on_call: false, hall: None,
        };
        let anchors = package_window_lights(&package, &building, Vec2::new(10.0, 20.0), 0, false, 3.0, 0.25);
        assert_eq!(anchors.len(), 1, "window and entrance on one face are one light");
        let a = anchors[0];
        // West face: outward -X from the bay centre (10.125, 20.125) at window height.
        let h = 3.0 + 0.55 * 3.0 * 0.25;
        let expected = p3(10.125 - 0.145, 20.125, h);
        assert!((a.pos - expected).length() < 1e-4, "{a:?} vs {expected}");
    }

    #[test]
    fn light_clock_freezes_on_pause() {
        use crate::systems::sim_control::{advance_sim_visual_time, SimControlState};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(SimControlState { paused: true, steps_remaining: 0, speed: 1.0, ..default() })
            .init_resource::<SimVisualTime>()
            .add_systems(Update, advance_sim_visual_time);
        app.update();
        let elapsed_a = app.world().resource::<Time>().elapsed_secs_f64();
        assert_eq!(app.world().resource::<SimVisualTime>().secs, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(25));
        app.update();
        let elapsed_b = app.world().resource::<Time>().elapsed_secs_f64();
        assert!(elapsed_b > elapsed_a, "Bevy Time keeps advancing while paused (DBG-06)");
        assert_eq!(
            app.world().resource::<SimVisualTime>().secs,
            0.0,
            "the light clock stays frozen while the sim is paused"
        );
    }

    #[test]
    fn ruined_sites_drop_all_lamps_and_repairs_restore_support() {
        use crate::construction::{DestructibleDamage, DestructibleDamageStage, SiteColumnIntegrity};
        let tiles = [IVec2::ZERO, IVec2::X];
        let mut columns = SiteColumnIntegrity { columns: vec![0.0, 0.4] };
        assert_eq!(broken_roof_tiles(&tiles, Some(&columns), None, None), None);
        columns.columns[1] = 1.0;
        assert_eq!(broken_roof_tiles(&tiles, Some(&columns), None, None), Some(vec![tiles[0]]));
        let mut mask = super::super::DestructionMaskBook::default();
        mask.ensure_size(2, 1);
        mask.mark_tile(1, 0, super::super::MASK_DESTROYED);
        assert_eq!(broken_roof_tiles(&tiles, Some(&columns), None, Some(&mask)), None);
        let collapsed = DestructibleDamage { stage: DestructibleDamageStage::Collapsed, ..default() };
        assert_eq!(broken_roof_tiles(&tiles, Some(&columns), Some(&collapsed), None), None);
        columns.columns.fill(1.0);
        assert_eq!(broken_roof_tiles(&tiles, Some(&columns), None, None), Some(vec![]));
    }

    #[test]
    fn window_output_tracks_building_supply() {
        use super::PowerLightState::*;
        assert_eq!(Powered.window_output(), 1.0);
        assert_eq!(Short.window_output(), 0.35);
        assert_eq!(Unpowered.window_output(), 0.0);
        assert_eq!(Dark.window_output(), 0.0);
    }

    use super::*;

    #[test]
    fn building_light_follows_power_state() {
        use PowerLightState::*;
        assert_eq!(building_light_state(true, None), Powered);
        assert_eq!(building_light_state(false, None), Unpowered);
        assert_eq!(building_light_state(true, Some((PowerState::Connected, 1.0))), Powered);
        assert_eq!(building_light_state(true, Some((PowerState::Unmodelled, 1.0))), Powered);
        assert_eq!(building_light_state(true, Some((PowerState::Disconnected, 0.0))), Unpowered);
        // Islanded and short of supply reads red; a marginal overload stays yellow.
        assert_eq!(building_light_state(true, Some((PowerState::Overloaded, 0.6))), Short);
        assert_eq!(building_light_state(true, Some((PowerState::Overloaded, 0.97))), Powered);
        // Backup units light the plant, and one too small for it shows red.
        assert_eq!(building_light_state(true, Some((PowerState::Backup, 1.0))), Powered);
        assert_eq!(building_light_state(true, Some((PowerState::Backup, 0.4))), Short);
        // A cut connection wins over any supply ratio.
        assert_eq!(building_light_state(false, Some((PowerState::Connected, 1.0))), Unpowered);
        assert_eq!(Short.colour(), Unpowered.colour(), "short and unpowered both read red");
        assert_ne!(Powered.colour(), Unpowered.colour());
    }

    #[test]
    fn building_light_follows_flow_served_share() {
        use PowerLightState::*;
        let mut s = BuildingPowerState {
            island: Some(0),
            demand_mw: 2.0,
            served_mw: 2.0,
            ..Default::default()
        };
        assert_eq!(building_light_from_flow(&s), Powered);
        s.served_mw = 1.0;
        assert_eq!(building_light_from_flow(&s), Short);
        s.served_mw = 0.0;
        assert_eq!(building_light_from_flow(&s), Unpowered);
        s.shed = true;
        s.served_mw = 0.5;
        assert_eq!(building_light_from_flow(&s), Unpowered);
    }

    #[test]
    fn plants_and_unbuilt_sites_carry_no_lamp() {
        assert!(shows_building_light(SiteArchetype::Factory, SiteConstructionPhase::Operational));
        assert!(shows_building_light(SiteArchetype::CivilHousing, SiteConstructionPhase::Damaged));
        assert!(!shows_building_light(SiteArchetype::PowerPlant, SiteConstructionPhase::Operational));
        assert!(!shows_building_light(SiteArchetype::Dam, SiteConstructionPhase::Operational));
        assert!(!shows_building_light(SiteArchetype::Factory, SiteConstructionPhase::UnderConstruction));
    }

    #[test]
    fn street_light_state_from_nearest_feed() {
        use PowerLightState::*;
        assert_eq!(street_light_state(Some((10.0, FeedSupply::Live))), Powered);
        assert_eq!(street_light_state(Some((10.0, FeedSupply::Short))), Short);
        assert_eq!(street_light_state(Some((10.0, FeedSupply::Dead))), Unpowered);
        assert_eq!(street_light_state(Some((STREET_LIGHT_GRID_REACH_M + 1.0, FeedSupply::Live))), Dark);
        assert_eq!(street_light_state(None), Dark);
    }

    #[test]
    fn spacing_along_polyline_carries_across_vertices() {
        // L-shaped 10 + 10 = 20 long, spacing 4: points at 2, 6, 10, 14, 18.
        let pts = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)];
        let got = points_along_polyline(&pts, 4.0);
        assert_eq!(got.len(), 5);
        let expect = [
            Vec2::new(2.0, 0.0),
            Vec2::new(6.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 4.0),
            Vec2::new(10.0, 8.0),
        ];
        for ((p, _), e) in got.iter().zip(expect) {
            assert!((*p - e).length() < 1e-4, "{p} vs {e}");
        }
        // Consecutive lamps are exactly one spacing apart along the line.
        let along: Vec<f32> = got.iter().map(|(p, _)| p.x + p.y).collect();
        for w in along.windows(2) {
            assert!((w[1] - w[0] - 4.0).abs() < 1e-4);
        }
        assert_eq!(got[4].1, Vec2::Y, "direction of the stretch the point lies on");
        // Degenerate input never panics or loops.
        assert!(points_along_polyline(&pts, 0.0).is_empty());
        assert!(points_along_polyline(&pts, f32::NAN).is_empty());
        assert!(points_along_polyline(&[Vec2::ZERO], 1.0).is_empty());
        assert!(points_along_polyline(&[Vec2::ZERO, Vec2::ZERO, Vec2::X * 3.0], 1.0).len() == 3);
    }

    #[test]
    fn spacing_in_tiles_gives_one_lamp_per_30_m() {
        // A 300 m straight road at 30 m spacing: 10 lamps.
        let len_tiles = 300.0 / TILE_METRES_GAMEPLAY;
        let pts = [Vec2::ZERO, Vec2::new(len_tiles, 0.0)];
        let got = points_along_polyline(&pts, 30.0 / TILE_METRES_GAMEPLAY);
        assert_eq!(got.len(), 10);
    }

    #[test]
    fn road_segments_chain_where_they_meet() {
        let seg = |a: Vec2, b: Vec2| RoadSurfaceSeg {
            a,
            b,
            half_width: 0.2,
            deck: None,
            lit: true,
            tier: crate::infrastructure::RoadTier::Paved,
            tile_a: a.floor().as_ivec2(),
            tile_b: b.floor().as_ivec2(),
            fallen: false,
        };
        let segs = [
            seg(Vec2::ZERO, Vec2::X),
            seg(Vec2::X, Vec2::new(2.0, 0.0)),
            seg(Vec2::new(5.0, 5.0), Vec2::new(6.0, 5.0)),
        ];
        let lines = chain_road_segments(&segs);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 3);
    }

    #[test]
    fn nearest_feed_prefers_closest_and_respects_reach() {
        let mut idx = GridFeedIndex::default();
        idx.push(Vec2::new(10.0, 10.0), FeedSupply::Dead);
        idx.push(Vec2::new(12.0, 10.0), FeedSupply::Live);
        assert_eq!(idx.nearest(Vec2::new(10.5, 10.0)).map(|n| n.1), Some(FeedSupply::Dead));
        assert_eq!(idx.nearest(Vec2::new(11.8, 10.0)).map(|n| n.1), Some(FeedSupply::Live));
        // 20 tiles = 320 m: out of reach.
        assert!(idx.nearest(Vec2::new(32.0, 10.0)).is_none());
    }

    #[test]
    fn entrance_faces_the_road() {
        let lo = Vec2::new(0.0, 0.0);
        let hi = Vec2::new(2.0, 2.0);
        let e = entrance_spot(lo, hi, Some(Vec2::new(1.0, 6.0)));
        assert!((e.x - 1.0).abs() < 1e-4 && e.y > 2.0 && e.y < 2.5, "{e}");
        let s = entrance_spot(lo, hi, None);
        assert!(s.y < 0.0);
    }

    #[test]
    fn outage_leaves_only_blinking_red_building_lamps() {
        use PowerLightState::*;
        // Powered: every lamp shines warm and steady.
        for building in [true, false] {
            let l = lamp_look(building, Powered);
            assert_eq!(l.glow, Some(LAMP_WARM));
            assert!(!l.blink);
        }
        // Out (cut off, or island short of supply): buildings blink red ...
        for s in [Unpowered, Short] {
            let l = lamp_look(true, s);
            assert_eq!(l.bulb, LAMP_WARNING);
            assert_eq!(l.glow, Some(LAMP_WARNING));
            assert!(l.blink);
        }
        // ... a short street dims and keeps its colour, a cut-off one goes dark, never red.
        let short = street_lamp_look(false, Short, [0.2, 0.6, 1.0, 1.0]);
        assert!(short.glow.is_some_and(|g| g[2] > g[0] && g[2] < 1.0));
        assert!(!short.blink);
        for s in [Unpowered, Dark] {
            let l = lamp_look(false, s);
            assert_eq!(l.glow, None);
            assert_eq!(l.bulb, LAMP_OFF);
            assert!(!l.blink);
        }
        let cool = street_lamp_look(false, Powered, [0.7, 0.85, 1.0, 1.0]);
        let warm = street_lamp_look(false, Powered, [1.0, 0.82, 0.48, 1.0]);
        assert_ne!(cool.bulb, warm.bulb);
    }

    #[test]
    fn joined_road_pieces_keep_even_lamp_gaps() {
        // The second piece is drawn the other way round.
        let (a, b, c) = (Vec2::ZERO, Vec2::new(20.0, 0.0), Vec2::new(40.0, 0.0));
        let roads = join_road_pieces(&[(a, b), (c, b)]);
        assert_eq!(roads, [JoinedRoad { points: vec![a, b, c], pieces: vec![0, 1] }]);
        let lamps: Vec<f32> = points_along_polyline(&roads[0].points, 16.0).iter().map(|l| l.0.x).collect();
        assert_eq!(lamps, [8.0, 24.0, 40.0]);
        // A side road makes the join a junction: every arm starts again.
        assert_eq!(join_road_pieces(&[(a, b), (c, b), (b, Vec2::new(20.0, 9.0))]).len(), 3);
        // A ring is walked once.
        assert_eq!(join_road_pieces(&[(a, b), (b, c), (c, a)])[0].pieces.len(), 3);
    }

    #[test]
    fn lamps_are_numbered_along_their_own_road_whatever_it_joins() {
        let row = |a: f32, b: f32, edge: u64| StreetLampCorridor {
            seg: RoadSurfaceSeg {
                a: Vec2::new(a, 0.0),
                b: Vec2::new(b, 0.0),
                half_width: 0.2,
                deck: None,
                lit: true,
                tier: crate::infrastructure::RoadTier::Paved,
                tile_a: IVec2::ZERO,
                tile_b: IVec2::ZERO,
                fallen: false,
            },
            edge,
            damage: 0.0,
            washed_out: false,
            flooded: false,
            blocked: false,
        };
        let run = |_: &StreetLampCorridor| LampRun { spacing: 4.0, colour: LAMP_WARM, on_from_night: 0.5, hours: None };
        let lamps = place_road_lamps(&[row(0.0, 12.0, 7), row(24.0, 12.0, 8)], run);
        let of = |edge: usize| lamps.iter().filter(|l| l.0 == edge).map(|l| (l.1.x, l.2)).collect::<Vec<_>>();
        assert_eq!(of(0), [(2.0, 0), (6.0, 1), (10.0, 2)]);
        assert_eq!(of(1), [(22.0, 0), (18.0, 1), (14.0, 2)]);
    }

    #[test]
    fn warning_blinks_half_the_period() {
        let p = WARNING_BLINK_PERIOD_S;
        assert!(warning_blink_on(0.0));
        assert!(warning_blink_on(p * 0.25));
        assert!(!warning_blink_on(p * 0.75));
        assert!(warning_blink_on(p * 3.1));
        let on = (0..1200).filter(|i| warning_blink_on(*i as f32 * p / 100.0)).count();
        assert!((590..=610).contains(&on), "duty {on}/1200");
    }

    #[test]
    fn glow_is_faint_by_day_full_at_night() {
        assert!(lamp_night_strength(0.0) < 0.25);
        assert!((lamp_night_strength(1.0) - 1.0).abs() < 1e-5);
        assert!(lamp_night_strength(0.5) > lamp_night_strength(0.3));
    }

    #[test]
    fn point_lights_go_to_nearest_lamps_nearest_first() {
        let a = |x: f32| LampAnchor { pos: Vec3::new(x, 0.0, 0.0), building: false, warning: false, size: LampSize::Normal, level: 1.0, facing: None, authored: None, tint: None };
        let lit: Vec<_> = [9.0, 1.0, 5.0, 3.0, 7.0].map(a).to_vec();
        let got = nearest_lit_lamps(&lit, Vec3::ZERO, 3);
        let xs: Vec<f32> = got.iter().map(|l| l.pos.x).collect();
        assert_eq!(xs, vec![1.0, 3.0, 5.0]);
        assert!(nearest_lit_lamps(&lit, Vec3::ZERO, 0).is_empty());
        assert_eq!(nearest_lit_lamps(&lit, Vec3::ZERO, 50).len(), 5);
        let overflow: Vec<_> = (0..LAMP_LIGHT_POOL + 1).map(|x| a(x as f32)).collect();
        let picked = nearest_lit_lamps(&overflow, Vec3::ZERO, LAMP_LIGHT_POOL);
        assert_eq!(picked.len(), LAMP_LIGHT_POOL);
        assert_eq!(picked.last(), overflow.get(LAMP_LIGHT_POOL - 1));
        let dim = LampAnchor { level: 0.35, ..a(1.0) };
        assert_eq!(nearest_lit_lamps(&[dim, a(1.2)], Vec3::ZERO, 1), vec![a(1.2)], "the brighter lamp keeps the light");
    }

    #[test]
    fn lamp_sizes_grow_and_normal_is_the_street_lamp() {
        use LampSize::*;
        let all = [Marker, Small, Normal, Large, Flood].map(LampSize::measures);
        for w in all.windows(2) {
            let grows = |of: fn(&LampMeasures) -> f32| of(&w[0]) < of(&w[1]);
            assert!(grows(|m| m.bulb_half) && grows(|m| m.halo_r) && grows(|m| m.pool_r), "{w:?}");
            assert!(grows(|m| m.lumens) && grows(|m| m.range), "{w:?}");
        }
        assert_eq!(Normal.measures(), LampMeasures { bulb_half: 0.06, halo_r: 0.36, pool_r: 1.0, lumens: 3_000.0, range: 2.2 });
        assert_eq!((Large.measures().lumens, Large.measures().range), (3_500.0, 2.6));
        assert_eq!((Small.measures().lumens, Small.measures().range), (1_800.0, 1.6));
    }

    #[test]
    fn a_marker_glows_without_taking_a_light() {
        let lamp = |size: LampSize| {
            let mut bufs = LampBufs { posts: MeshBuf::default(), bulbs: MeshBuf::default(), glow: MeshBuf::default(), warning: MeshBuf::default() };
            let mut lit = Vec::new();
            let half = size.measures().bulb_half;
            push_lamp(&mut bufs, &mut lit, Vec2::ONE, 0.0, 0.1, half, lamp_look(false, PowerLightState::Powered), size, false, LAMP_OFF, 1.0);
            assert!(!bufs.glow.is_empty());
            lit
        };
        assert!(lamp(LampSize::Marker).is_empty());
        assert_eq!(lamp(LampSize::Normal).first().map(|a| a.size), Some(LampSize::Normal));
    }

    fn light_json() -> serde_json::Value {
        serde_json::json!({
            "local_m": [2.0, 2.0], "height_m": 3.0, "colour": "#ffc878", "active_when": "Powered",
            "behaviour": "Steady", "pulse_hz": 1.0, "irregularity": 0.0
        })
    }

    fn lamp_of(extra: serde_json::Value) -> LampAnchor {
        let mut row = light_json();
        row.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let package = StudioPackage {
            bays: serde_json::json!({ "lights": [row] }),
            cells: Vec::new(),
            yard: Vec::new(),
            yard_seed: 0,
            doors: crate::construction::studio_entrance::DoorLayout::new(UVec2::splat(4), vec![]),
            size: UVec2::splat(4),
            masks: std::array::from_fn(|_| image::RgbImage::new(1, 1)),
            uv: [Vec2::ZERO; 4],
            outlets: None,
            equipment_rows: Vec::new(),
            equipment: Vec::new(),
            wall_sections: Default::default(),
        };
        let building = BuildingPowerLight {
            broken_roof: vec![],
            entity: Entity::PLACEHOLDER, centre: Vec2::ZERO, lo: Vec2::ZERO, hi: Vec2::ONE,
            state: PowerLightState::Powered, shell_key: 0, package_revision: None, on_call: false, hall: None,
        };
        package_lamps(&package, &building, Vec2::ZERO, 0, false, 0.0, 1.0)[0]
    }

    #[test]
    fn a_studio_light_without_a_size_keeps_its_look() {
        let lamp = lamp_of(serde_json::json!({}));
        assert_eq!((lamp.size, lamp.thrown(), lamp.body_scale()), (LampSize::Small, (1_800.0, 1.6), 1.0));
        assert_eq!(lamp.authored.unwrap().trim, LightTrim::PLAIN);
        // Turning and aimed lights threw more all along.
        let aimed = lamp_of(serde_json::json!({"aim_deg": 0.0}));
        assert_eq!((aimed.size, aimed.thrown(), aimed.body_scale()), (LampSize::Large, (3_500.0, 2.6), 1.0));
    }

    #[test]
    fn a_studio_light_takes_its_size_and_factors() {
        let lamp = lamp_of(serde_json::json!({"size": "Normal", "glow": 0.5, "brightness": 2.0, "reach": 0.5}));
        assert_eq!((lamp.size, lamp.thrown()), (LampSize::Normal, (6_000.0, 1.1)));
        assert!((lamp.body_scale() - 1.5).abs() < 1e-5);
        assert_eq!(lamp.authored.unwrap().trim.glow, 0.5);
        let row = || serde_json::from_value::<AuthoredLightRow>(light_json()).unwrap();
        let ok = |row: AuthoredLightRow| row.valid(UVec2::ONE);
        assert!(ok(row()));
        assert!(!ok(AuthoredLightRow { glow: 3.1, ..row() }));
        assert!(!ok(AuthoredLightRow { brightness: -0.1, ..row() }));
        assert!(!ok(AuthoredLightRow { reach: 0.2, ..row() }));
        assert!(!ok(AuthoredLightRow { glow: f32::NAN, ..row() }));
    }
}
