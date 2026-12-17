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
//! PixelWorldRoadSurface + UtilityGraph + PowerAttachBook
//!   + BuildingPowerLights + StreetLightSettings       ──▶ StreetPowerLights     (publish_street_power_lights)
//! BuildingPowerLights + StreetPowerLights             ──▶ posts / bulbs / glow / warning meshes
//!                                                         + PowerLampAnchors (sync_pixel_world_power_lights)
//! PowerLampAnchors + night factor                     ──▶ pooled PointLights near the camera
//!                                                         (sync_power_lamp_point_lights)
//! ```
//!
//! Street lights are a **derived presentation of roads**, not construction: they have no cost,
//! no sim effect and nothing to demolish, so routing them through the construction execute funnel
//! would add a gameplay entity with no gameplay. They follow the drawn road surface
//! ([`PixelWorldRoadSurface`]) like the trucks do.
//!
//! Lamps are four batched meshes (lit posts that cast sun shadows, unlit bulbs, additive halos +
//! light pools, additive blinking warning glow), rebuilt only when a lamp, road, shell or the
//! ground changes. Night strength and the blink run through the two additive materials, so they
//! never remesh. The voxel view is display-referred SDR with no bloom (LGT-06), so the glow is
//! geometry, and real light on the surroundings comes from a pool of 24 point lights at the lit
//! lamps nearest the camera, the nearest 2 with shadows. All off by day.

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::layers::{layer, mix64, p3, pixel_world_on};
use super::roads::{PixelWorldRoadSurface, RoadSurfaceSeg};
use super::terrain::MeshBuf;
use crate::construction::SiteStageProgress;
use crate::economy::facility_inputs::{FacilityInputs, PowerState};
use crate::gui::{StreetLightSettings, WorldPresentationMode};
use crate::infrastructure::utility::utility_node_cell;
use crate::entities::production::power::flow::{BuildingPowerState, PowerFlowBook};
use crate::infrastructure::{PowerAttachBook, UtilityConnection, UtilityGraph, UtilityNetworkKind};
use crate::strategic::{ConstructionSite, PlannedSite, SiteArchetype, SiteConstructionPhase, SiteFootprint};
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
        Some((PowerState::Overloaded, ratio)) if ratio < SHORT_SUPPLY_RATIO => PowerLightState::Short,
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

/// Lamp state for a street light from its nearest grid point `(distance m, energised)`.
#[must_use]
pub fn street_light_state(nearest: Option<(f32, bool)>) -> PowerLightState {
    match nearest {
        Some((d, true)) if d <= STREET_LIGHT_GRID_REACH_M => PowerLightState::Powered,
        Some((d, false)) if d <= STREET_LIGHT_GRID_REACH_M => PowerLightState::Unpowered,
        _ => PowerLightState::Dark,
    }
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
    let mut out = Vec::new();
    if pts.len() < 2 || !(spacing > 1e-4) || !spacing.is_finite() {
        return out;
    }
    let mut next = spacing * 0.5;
    let mut walked = 0.0_f32;
    for w in pts.windows(2) {
        let d = w[1] - w[0];
        let len = d.length();
        if len < 1e-6 {
            continue;
        }
        let dir = d / len;
        while next <= walked + len {
            out.push((w[0] + dir * (next - walked), dir));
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

/// Grid points (tile XY + energised) bucketed for the nearest-feed lookup.
#[derive(Default)]
pub struct GridFeedIndex {
    buckets: HashMap<IVec2, Vec<(Vec2, bool)>>,
}

impl GridFeedIndex {
    const BUCKET_TILES: f32 = 8.0;

    fn bucket(p: Vec2) -> IVec2 {
        (p / Self::BUCKET_TILES).floor().as_ivec2()
    }

    pub fn push(&mut self, tile: Vec2, energised: bool) {
        self.buckets.entry(Self::bucket(tile)).or_default().push((tile, energised));
    }

    /// Nearest grid point to `tile`: `(distance m, energised)`, within reach only.
    #[must_use]
    pub fn nearest(&self, tile: Vec2) -> Option<(f32, bool)> {
        let b = Self::bucket(tile);
        let mut best: Option<(f32, bool)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &(p, on) in self.buckets.get(&(b + IVec2::new(dx, dy))).into_iter().flatten() {
                    let d = (p - tile).length() * TILE_METRES_GAMEPLAY;
                    // Ties go to the energised point (a lamp between two feeds stays lit).
                    if best.is_none_or(|(bd, bon)| d < bd - 1e-3 || (d < bd + 1e-3 && on && !bon)) {
                        best = Some((d, on));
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
}

/// Street + entrance lamps (sole writer: [`publish_street_power_lights`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct StreetPowerLights {
    pub lights: Vec<StreetPowerLight>,
    pub revision: u64,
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
    )>,
    flow: Option<Res<PowerFlowBook>>,
    mut out: ResMut<BuildingPowerLights>,
) {
    let mut lights = Vec::new();
    for (entity, planned, site, fp, conn, inputs, stage) in &sites {
        if conn.kind != UtilityNetworkKind::Power
            || fp.tiles.is_empty()
            || !shows_building_light(planned.archetype, site.phase)
        {
            continue;
        }
        let lo = fp.tiles.iter().copied().reduce(IVec2::min).unwrap_or_default().as_vec2();
        let hi = fp.tiles.iter().copied().reduce(IVec2::max).unwrap_or_default().as_vec2() + Vec2::ONE;
        let mut acc = Vec2::ZERO;
        for t in &fp.tiles {
            acc += t.as_vec2() + Vec2::splat(0.5);
        }
        // Prefer flow served/shed (PG-17); fall back to UtilityConnection + FacilityInputs.
        let state = flow
            .as_ref()
            .and_then(|f| f.buildings.get(&entity))
            .map(building_light_from_flow)
            .unwrap_or_else(|| {
                building_light_state(conn.connected, inputs.map(|i| (i.power_state, i.power)))
            });
        let built = stage.map_or(0, |s| (s.progress.clamp(0.0, 1.0) * 20.0) as u64);
        lights.push(BuildingPowerLight {
            entity,
            centre: acc / fp.tiles.len() as f32,
            lo,
            hi,
            state,
            shell_key: (site.phase as u64) << 8 | built,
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

pub(crate) fn publish_street_power_lights(
    settings: Option<Res<StreetLightSettings>>,
    road: Res<PixelWorldRoadSurface>,
    graph: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    buildings: Res<BuildingPowerLights>,
    mut out: ResMut<StreetPowerLights>,
    mut last_key: Local<Option<u64>>,
) {
    let settings = settings.as_deref().cloned().unwrap_or_default();
    let key = mix64(
        powered_key(attach.as_deref(), graph.as_deref())
            ^ buildings.revision.rotate_left(7)
            ^ u64::from(settings.enabled) << 1
            ^ u64::from(settings.at_entrances) << 2
            ^ (settings.spacing_m.to_bits() as u64) << 3
            ^ road.0.len() as u64,
    );
    if *last_key == Some(key) && !road.is_changed() {
        return;
    }
    *last_key = Some(key);

    let mut lights = Vec::new();
    if settings.enabled {
        let mut feeds = GridFeedIndex::default();
        if let (Some(g), Some(b)) = (graph.as_deref(), attach.as_deref()) {
            for n in &g.nodes {
                if let Some(cell) = utility_node_cell(&n.key) {
                    let tile = (cell.as_vec2() + Vec2::splat(0.5)) / TILE_METRES_GAMEPLAY;
                    feeds.push(tile, b.powered.contains(&n.id));
                }
            }
        }
        // A connected consumer is itself on the grid; a cut-off one marks a dead feed.
        for l in &buildings.lights {
            feeds.push(l.centre, l.state == PowerLightState::Powered);
        }
        let spacing_tiles = settings.spacing_m.max(1.0) / TILE_METRES_GAMEPLAY;
        let lit: Vec<RoadSurfaceSeg> = road.0.iter().filter(|s| s.lit).cloned().collect();
        'roads: for line in chain_road_segments(&lit) {
            for (p, _) in points_along_polyline(&line, spacing_tiles) {
                if lights.len() >= STREET_LIGHT_CAP {
                    break 'roads;
                }
                lights.push(StreetPowerLight {
                    at: p,
                    kind: StreetLightKind::Road,
                    state: street_light_state(feeds.nearest(p)),
                });
            }
        }
        if settings.at_entrances {
            for b in &buildings.lights {
                let road_pt = nearest_road_point(&road.0, b.centre, 6.0);
                lights.push(StreetPowerLight {
                    at: entrance_spot(b.lo, b.hi, road_pt),
                    kind: StreetLightKind::Entrance,
                    state: if b.state == PowerLightState::Powered {
                        PowerLightState::Powered
                    } else {
                        PowerLightState::Unpowered
                    },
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
    match (building, state) {
        (_, PowerLightState::Powered) => LampLook { bulb: LAMP_WARM, glow: Some(LAMP_WARM), blink: false },
        (true, PowerLightState::Unpowered | PowerLightState::Short) => {
            LampLook { bulb: LAMP_WARNING, glow: Some(LAMP_WARNING), blink: true }
        }
        _ => LampLook { bulb: LAMP_OFF, glow: None, blink: false },
    }
}

/// Blink phase of the red warning lamps at real time `t` (s).
#[must_use]
pub fn warning_blink_on(t: f32) -> bool {
    (t / WARNING_BLINK_PERIOD_S).rem_euclid(1.0) < 0.5
}

/// Glow / point-light strength from the night factor: faint by day, full after dusk.
#[must_use]
pub fn lamp_night_strength(night_factor: f32) -> f32 {
    let t = ((night_factor - 0.25) / 0.45).clamp(0.0, 1.0);
    0.18 + 0.82 * t * t * (3.0 - 2.0 * t)
}

/// One lit lamp's light anchor (world 3D), published by the mesh pass for the point-light pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampAnchor {
    pub pos: Vec3,
    pub building: bool,
    pub warning: bool,
}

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
        let mut mats = world.resource_mut::<Assets<StandardMaterial>>();
        let additive = |m: &mut Assets<StandardMaterial>| {
            m.add(StandardMaterial {
                base_color: Color::WHITE,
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
}

/// Soft disc (bright centre, clear rim) in the plane of `a` x `b`: one glow slice.
fn push_glow_disc(buf: &mut MeshBuf, centre: Vec3, a: Vec3, b: Vec3, radius: f32, col: [f32; 4]) {
    const N: usize = 8;
    let rim = [col[0], col[1], col[2], 0.0];
    let n = a.cross(b).normalize_or_zero();
    let at = |i: usize| {
        let t = i as f32 / N as f32 * std::f32::consts::TAU;
        centre + (a * t.cos() + b * t.sin()) * radius
    };
    for i in 0..N {
        buf.quad_colors([centre, at(i), at(i + 1), centre], n, [col, rim, rim, col]);
    }
}

/// Halo round a bulb: three crossed discs so it reads from any camera angle.
fn push_halo(buf: &mut MeshBuf, c: Vec3, radius: f32, col: [f32; 4]) {
    push_glow_disc(buf, c, Vec3::X, Vec3::Z, radius, col);
    push_glow_disc(buf, c, Vec3::X, Vec3::Y, radius, col);
    push_glow_disc(buf, c, Vec3::Z, Vec3::Y, radius, col);
}

/// Light pool the lamp throws on the surface under it.
fn push_pool(buf: &mut MeshBuf, at: Vec2, ground: f32, radius: f32, col: [f32; 4]) {
    push_glow_disc(buf, p3(at.x, at.y, ground + 0.03), Vec3::X, Vec3::Z, radius, col);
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
    building: bool,
) {
    let pole = [0.30, 0.30, 0.32, 1.0];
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
    push_halo(out, centre, half * 5.0, [g[0], g[1], g[2], 0.55]);
    let pool_r = if building { 0.55 } else { 1.0 };
    push_pool(out, at, base, pool_r, [g[0], g[1], g[2], 0.30]);
    anchors.push(LampAnchor { pos: centre, building, warning: look.blink });
}

/// The two lamp books (one domain: power-light presentation).
#[derive(SystemParam)]
pub(crate) struct PowerLampBooks<'w> {
    buildings: Res<'w, BuildingPowerLights>,
    street: Res<'w, StreetPowerLights>,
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
        return;
    }
    let field = view.field.as_ref();
    state.frames_since_drape = state.frames_since_drape.saturating_add(1);
    if state.key.is_none() || field.ground_revision != state.ground_rev && state.frames_since_drape >= GROUND_REDRAPE_FRAMES {
        state.ground_rev = field.ground_revision;
        state.frames_since_drape = 0;
    }
    let key = mix64(state.ground_rev ^ books.buildings.revision.rotate_left(21) ^ books.street.revision.rotate_left(42));
    if state.key == Some(key) {
        return;
    }
    state.key = Some(key);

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
        let Some((_, roof)) = super::layers::site_vertical_extent(planned, site, progress, fp.tiles.iter(), field) else {
            continue;
        };
        push_lamp(&mut bufs, &mut lit, l.centre, roof, 0.18, 0.12, lamp_look(true, l.state), true);
    }
    let pole_h = (6.0 * field.units_per_metre).clamp(0.35, 1.2);
    for l in &books.street.lights {
        // Road lamps stand at the road edge (left of travel), on a deck over water.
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
                    l.at + Vec2::new(-dir.y, dir.x) * (s.half_width + 0.08)
                }),
            StreetLightKind::Entrance => l.at,
        };
        let base = view.road.deck_height_at(l.at).unwrap_or_else(|| field.surface_max_around(at));
        let (h, half) = match l.kind {
            StreetLightKind::Road => (pole_h, 0.07),
            StreetLightKind::Entrance => (pole_h * 0.6, 0.06),
        };
        push_lamp(&mut bufs, &mut lit, at, base, h, half, lamp_look(false, l.state), false);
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
    time: Res<Time<Real>>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    materials: Res<PowerLampMaterials>,
    mut assets: ResMut<Assets<StandardMaterial>>,
    mut last: Local<Option<(u8, bool)>>,
) {
    let strength = lamp_night_strength(night.as_deref().map_or(0.0, |n| n.night_factor));
    let step = (strength * 20.0).round() as u8;
    let blink = warning_blink_on(time.elapsed_secs());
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

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerLampLightSlot(pub u8);

/// Lamp point lights: a fixed pool on the voxel layer, given to the lit lamps nearest the camera
/// focus (re-picked every few frames), dimmed by day and off when the voxel view is.
///
/// Own pool rather than `pipelines::light::LocalLightPlugin`: that pool lives in map-plane space
/// on the default layer, scores against the top-down camera and is fed by fire; voxel-space
/// lamps would light the wrong place there.
pub(crate) fn sync_power_lamp_point_lights(
    mut commands: Commands,
    cam: Res<PixelWorldCameraFrame>,
    anchors: Res<PowerLampAnchors>,
    night: Option<Res<crate::render::PowerNightDistrictPresentation>>,
    time: Res<Time<Real>>,
    mut slots: Query<(&PowerLampLightSlot, &mut PointLight, &mut Transform, &mut Visibility)>,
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
    let on = cam.active && night_k > 0.4 && !anchors.lit.is_empty();
    picked.0 = picked.0.wrapping_add(1);
    if on && (picked.0.is_multiple_of(10) || picked.1.is_empty() || anchors.is_changed()) {
        let focus = p3(cam.focus.x, cam.focus.y, cam.focus_height);
        picked.1 = nearest_lit_lamps(&anchors.lit, focus, LAMP_LIGHT_POOL);
    }
    let blink = warning_blink_on(time.elapsed_secs());
    for (slot, mut light, mut tf, mut vis) in &mut slots {
        let Some(a) = picked.1.get(slot.0 as usize).filter(|_| on) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        let (colour, lumens, range) = match (a.warning, a.building) {
            (true, _) => (Color::srgb(1.0, 0.12, 0.06), if blink { 2_500.0 } else { 0.0 }, 2.0),
            (false, true) => (Color::srgb(1.0, 0.80, 0.50), 3_500.0, 2.6),
            (false, false) => (Color::srgb(1.0, 0.82, 0.55), 3_000.0, 2.2),
        };
        let pos = a.pos - Vec3::Y * 0.02;
        if tf.translation != pos {
            tf.translation = pos;
        }
        let intensity = lumens * night_k;
        if light.intensity != intensity || light.color != colour || light.range != range {
            light.intensity = intensity;
            light.color = colour;
            light.range = range;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }
}

/// The `n` lit lamps nearest `focus`, nearest first (slot 0.. get shadows).
#[must_use]
pub fn nearest_lit_lamps(lit: &[LampAnchor], focus: Vec3, n: usize) -> Vec<LampAnchor> {
    let mut out = lit.to_vec();
    let d = |a: &LampAnchor| a.pos.distance_squared(focus);
    let n = n.min(out.len());
    if n == 0 {
        return Vec::new();
    }
    if out.len() > n {
        out.select_nth_unstable_by(n - 1, |a, b| d(a).total_cmp(&d(b)));
        out.truncate(n);
    }
    out.sort_by(|a, b| d(a).total_cmp(&d(b)));
    out
}

/// Registers the lamp books, publishers and the voxel lamp layer.
pub(crate) struct PowerLightsPlugin;

impl Plugin for PowerLightsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BuildingPowerLights>()
            .init_resource::<StreetPowerLights>()
            .init_resource::<PowerLampAnchors>()
            .init_resource::<PowerLampMaterials>()
            .add_systems(
                PostUpdate,
                (
                    publish_building_power_lights.in_set(super::PixelWorldViewSet::BuildingSupply),
                    publish_street_power_lights.after(super::roads::publish_pixel_world_road_surface),
                    sync_pixel_world_power_lights,
                    (animate_power_lamp_materials, sync_power_lamp_point_lights),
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
        assert_eq!(street_light_state(Some((10.0, true))), Powered);
        assert_eq!(street_light_state(Some((10.0, false))), Unpowered);
        assert_eq!(street_light_state(Some((STREET_LIGHT_GRID_REACH_M + 1.0, true))), Dark);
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
    fn default_spacing_in_tiles_gives_one_lamp_per_30_m() {
        // A 300 m straight road at 30 m spacing: 10 lamps.
        let len_tiles = 300.0 / TILE_METRES_GAMEPLAY;
        let pts = [Vec2::ZERO, Vec2::new(len_tiles, 0.0)];
        let got = points_along_polyline(&pts, StreetLightSettings::default().spacing_m / TILE_METRES_GAMEPLAY);
        assert_eq!(got.len(), 10);
    }

    #[test]
    fn road_segments_chain_where_they_meet() {
        let seg = |a: Vec2, b: Vec2| RoadSurfaceSeg { a, b, half_width: 0.2, deck: None, lit: true };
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
        idx.push(Vec2::new(10.0, 10.0), false);
        idx.push(Vec2::new(12.0, 10.0), true);
        assert_eq!(idx.nearest(Vec2::new(10.5, 10.0)).map(|n| n.1), Some(false));
        assert_eq!(idx.nearest(Vec2::new(11.8, 10.0)).map(|n| n.1), Some(true));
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
        // ... and street / entrance lamps go dark, never red.
        for s in [Unpowered, Short, Dark] {
            let l = lamp_look(false, s);
            assert_eq!(l.glow, None);
            assert_eq!(l.bulb, LAMP_OFF);
            assert!(!l.blink);
        }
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
        let a = |x: f32| LampAnchor { pos: Vec3::new(x, 0.0, 0.0), building: false, warning: false };
        let lit: Vec<_> = [9.0, 1.0, 5.0, 3.0, 7.0].map(a).to_vec();
        let got = nearest_lit_lamps(&lit, Vec3::ZERO, 3);
        let xs: Vec<f32> = got.iter().map(|l| l.pos.x).collect();
        assert_eq!(xs, vec![1.0, 3.0, 5.0]);
        assert!(nearest_lit_lamps(&lit, Vec3::ZERO, 0).is_empty());
        assert_eq!(nearest_lit_lamps(&lit, Vec3::ZERO, 50).len(), 5);
    }
}
