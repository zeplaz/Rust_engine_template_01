//! Voxel-view road surface: the committed roads as drawn (ribbons on the ground, decks over
//! water), published once by the path layer. Readers: the pointer gate (a click on a bridge deck
//! hits the deck, not the riverbed behind it) and the truck layer (trucks sit on the road
//! surface, on the deck height over water).

use std::collections::HashMap;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::field::PixelWorldTerrainField;
use super::instance_cull::GroundCullRect;
use super::layers::{layer, mix64, p3, pixel_world_on, road_height_at, shade};
use super::terrain::MeshBuf;
use crate::construction::ConstructionVisualRequests;
use crate::gui::WorldPresentationMode;
use crate::presentation::wreck_view::WreckPresentation;
use crate::presentation::vehicle_roles::{VehicleRole, VehicleRoleTable};
use crate::presentation::vehicle_voxel_mesher::DamageLook;
use crate::presentation::{
    InDepotShed, ParkedHeading, TruckPresentation, TruckVoxelDraw, VehicleMeshState, VehicleVoxelMesh,
    VehicleVoxelMeshCatalog,
};
use crate::systems::navigation::RoadVehicleKinematics;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

#[path = "truck_animation.rs"]
mod truck_animation;
pub(super) use truck_animation::register_truck_animation;

/// Pixel-world truck draw domain (keeps the sync system ≤8 params).
#[derive(SystemParam)]
pub(crate) struct PixelWorldTruckCtx<'w, 's> {
    mode: Option<Res<'w, WorldPresentationMode>>,
    cam: Res<'w, PixelWorldCameraFrame>,
    field: Res<'w, PixelWorldTerrainField>,
    road: Res<'w, PixelWorldRoadSurface>,
    catalog: Res<'w, VehicleVoxelMeshCatalog>,
    roles: Res<'w, VehicleRoleTable>,
    wrecks: Query<'w, 's, (&'static WreckPresentation, &'static TruckVoxelDraw, &'static Transform)>,
}

/// One drawn committed road segment (tactical tile XY).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadSurfaceSeg {
    pub a: Vec2,
    pub b: Vec2,
    pub half_width: f32,
    /// Deck height profile along `a → b` when the segment is a bridge deck (incl. its ramps).
    pub deck: Option<super::layers::DeckProfile>,
    /// Gets street lights: a built road of gravel tier or better. Worn tracks and dirt roads are
    /// unlit (lamps along every worn track read as a street grid in the woods), and so are rails
    /// and detail overlay lines.
    pub lit: bool,
    /// Road tier of the committed stretch. Track when the line has no road profile.
    pub tier: crate::infrastructure::RoadTier,
    /// Original stretch tiles, kept when a bridge split shortens `a`/`b`.
    pub tile_a: IVec2,
    pub tile_b: IVec2,
    /// A failed bridge on this stretch. Street lamps leave a fallen deck.
    pub fallen: bool,
}

/// Committed roads as drawn in the voxel view (the path layer publishes, others read).
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PixelWorldRoadSurface(pub Vec<RoadSurfaceSeg>);

impl PixelWorldRoadSurface {
    /// Half the drawn width of the road whose centre line runs through `p` (tile units); 0 without one.
    #[must_use]
    pub fn half_width_at(&self, p: Vec2) -> f32 {
        let off = |s: &RoadSurfaceSeg| {
            let d = s.b - s.a;
            p.distance(s.a + d * ((p - s.a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0))
        };
        self.0.iter().filter(|s| off(s) <= 0.5).map(|s| s.half_width).fold(0.0, f32::max)
    }

    /// Deck top height under `p` when it lies on a bridge deck.
    #[must_use]
    pub fn deck_height_at(&self, p: Vec2) -> Option<f32> {
        self.0.iter().find_map(|s| {
            let prof = s.deck?;
            let d = s.b - s.a;
            let len2 = d.length_squared();
            if len2 < 1e-6 {
                return None;
            }
            let t = (p - s.a).dot(d) / len2;
            let lateral = (p - (s.a + d * t.clamp(0.0, 1.0))).length();
            // Pieces of one deck meet at a slight angle: no gap on the outer side of the joint.
            let slack = 0.05 / len2.sqrt();
            ((-slack..=1.0 + slack).contains(&t) && lateral <= s.half_width + 0.1).then(|| prof.height(t))
        })
    }

    /// Deck a vehicle driving along `along` stands on at `p`: top height and gradient (rise per
    /// tile). Where roads cross, the deck of the road it drives on, never the one passing over it.
    /// Without a direction any deck under `p` counts. Past a deck's end the road on the ground
    /// that carries on takes over.
    #[must_use]
    fn deck_under_vehicle(&self, p: Vec2, along: Option<Vec2>) -> Option<(f32, Vec2)> {
        /// A deck this far across the driving direction (cosine) belongs to another road.
        const ACROSS: f32 = 0.35;
        /// A road on the ground must follow the driving direction better by this much (cosine):
        /// detail lines drawn along a bridge do not take the vehicle off its deck.
        const CLEARLY_BETTER: f32 = 0.03;
        /// Half a wheelbase (tiles): the body tilts over a slope break instead of snapping.
        const HALF_BASE: f32 = 0.2;
        /// Tiles past a stretch's end that still count as on it (rounding).
        const END_SLACK: f32 = 0.01;
        let mut deck: Option<(f32, f32, bool, f32, Vec2)> = None;
        let mut ground_fit = f32::NEG_INFINITY;
        // Best fit of a ground road with `p` between its ends, not just near one of them.
        let mut abreast_fit = f32::NEG_INFINITY;
        for s in &self.0 {
            let d = s.b - s.a;
            let len = d.length();
            if len < 1e-3 {
                continue;
            }
            let along_t = (p - s.a).dot(d) / (len * len);
            let t = along_t.clamp(0.0, 1.0);
            let past = (along_t - t).abs() * len > END_SLACK;
            // Measured to the stretch's end too, so the outer lane of a bend keeps its deck.
            let dist = p.distance(s.a + d * t);
            if dist > s.half_width + 0.1 {
                continue;
            }
            let fit = along.map_or(1.0, |h| (h.dot(d) / len).abs());
            let Some(prof) = s.deck else {
                ground_fit = ground_fit.max(fit);
                if !past {
                    abreast_fit = abreast_fit.max(fit);
                }
                continue;
            };
            let score = dist + 4.0 * (1.0 - fit);
            if fit < ACROSS || deck.is_some_and(|(best, ..)| best <= score) {
                continue;
            }
            let step = HALF_BASE / len;
            let rise = (prof.height(t + step) - prof.height(t - step)) / (2.0 * HALF_BASE);
            deck = Some((score, fit, past, prof.height(t), d / len * rise));
        }
        deck.filter(|(_, fit, ..)| along.is_none() || ground_fit <= fit + CLEARLY_BETTER)
            .filter(|&(_, fit, past, ..)| !past || abreast_fit < fit - CLEARLY_BETTER)
            .map(|(.., height, gradient)| (height, gradient))
    }
}

/// Nearest ray entry into a bridge deck: `(t, tactical xy on the road centreline)`. `slack` widens
/// the deck sideways (tiles) so a thin road stays clickable.
#[must_use]
pub fn ray_hit_road_decks(road: &PixelWorldRoadSurface, origin: Vec3, dir: Vec3, slack: f32) -> Option<(f32, Vec2)> {
    let mut best: Option<(f32, Vec2)> = None;
    for s in &road.0 {
        let Some(prof) = s.deck else { continue };
        let full = s.b - s.a;
        if full.length() < 1e-3 {
            continue;
        }
        // The deck is planar between its slope breaks (ramp up, level span, ramp down).
        let k = prof.knots();
        for w in k.windows(2) {
            if w[1] - w[0] < 1e-4 {
                continue;
            }
            let (pa, pb) = (s.a + full * w[0], s.a + full * w[1]);
            let (ha, hb) = (prof.height(w[0]), prof.height(w[1]));
            let d = pb - pa;
            let len = d.length();
            if len < 1e-3 {
                continue;
            }
            let perp = Vec2::new(-d.y, d.x) / len;
            // World: x = tile x, y = height, z = -tile y.
            let a_w = Vec3::new(pa.x, ha, -pa.y);
            let u_w = Vec3::new(d.x, hb - ha, -d.y);
            let v_w = Vec3::new(perp.x, 0.0, -perp.y);
            let n = u_w.cross(v_w);
            let denom = dir.dot(n);
            if denom.abs() < 1e-8 {
                continue;
            }
            let t = (a_w - origin).dot(n) / denom;
            if t <= 0.0 || best.is_some_and(|(bt, _)| bt <= t) {
                continue;
            }
            let rel = origin + dir * t - a_w;
            let along = rel.dot(u_w) / u_w.length_squared();
            let lateral = rel.dot(v_w);
            if (0.0..=1.0).contains(&along) && lateral.abs() <= s.half_width + slack {
                best = Some((t, pa + d * along));
            }
        }
    }
    best
}

/// Publish every committed road as drawn (same segments and bridge test as the path layer).
pub(crate) fn publish_pixel_world_road_surface(
    mode: Option<Res<WorldPresentationMode>>,
    cam: Res<PixelWorldCameraFrame>,
    field: Res<PixelWorldTerrainField>,
    requests: Option<Res<ConstructionVisualRequests>>,
    bridges: Option<Res<crate::construction::bridges::BridgeBook>>,
    mut out: ResMut<PixelWorldRoadSurface>,
) {
    let mut segs = Vec::new();
    if let (true, Some(req)) = (pixel_world_on(&mode, &cam, &field), requests) {
        let mut heights = super::layers::RoadHeights::new(&field, false);
        let pieces = super::layers::committed_pieces(&req);
        let decks = super::layers::bridge_decks(&field, bridges.as_deref(), &pieces, &mut heights);
        for p in req.paths.iter().filter(|p| p.committed) {
            let a = crate::gui::tactical::map_camera::map_plane_horizontal_xy(p.start);
            let b = crate::gui::tactical::map_camera::map_plane_horizontal_xy(p.end);
            if (b - a).length_squared() < 1e-6 {
                continue;
            }
            let half_width = super::road_mesh::drawn_half_width(p);
            let lit = !p.look.overlay
                && p.look.road.is_some_and(|r| {
                    !matches!(r.tier, crate::infrastructure::RoadTier::Track | crate::infrastructure::RoadTier::Dirt)
                });
            let tier = p.look.road.map(|r| r.tier).unwrap_or(crate::infrastructure::RoadTier::Track);
            let tile_a = IVec2::new(a.x.floor() as i32, a.y.floor() as i32);
            let tile_b = IVec2::new(b.x.floor() as i32, b.y.floor() as i32);
            // Same decks the path layer draws (road either side of them); a failed bridge has no
            // deck to stand on.
            let on = super::layers::committed_decks(&field, bridges.as_deref(), &decks, a, b);
            let down = |i: Option<usize>| {
                i.and_then(|i| bridges.as_deref()?.bridges.get(i)).is_some_and(|r| r.fallen_sections() > 0)
            };
            let any_down = on.iter().any(|d| down(d.bridge));
            let seg = |a, b, deck, fallen| RoadSurfaceSeg { a, b, half_width, deck, lit, tier, tile_a, tile_b, fallen };
            let mut from = a;
            for d in &on {
                if (d.span.a - from).length_squared() >= 1e-4 {
                    segs.push(seg(from, d.span.a, None, any_down));
                }
                let fallen = down(d.bridge);
                segs.push(seg(d.span.a, d.span.b, (!fallen).then_some(d.span.profile), fallen));
                from = d.span.b;
            }
            if (b - from).length_squared() >= 1e-4 {
                segs.push(seg(from, b, None, any_down));
            }
        }
    }
    if out.0 != segs {
        out.0 = segs;
    }
}

#[derive(Component)]
pub struct PixelWorldTruckLayer;

#[derive(Default)]
struct TruckBucketGpu {
    key: Option<u64>,
    mesh: Option<Handle<Mesh>>,
    entity: Option<Entity>,
}

/// Family × mesh state × visible damage.
type TruckLookKey = (String, VehicleMeshState, DamageLook);

#[derive(Default)]
pub(crate) struct TruckLayerState {
    gpu: truck_animation::TruckInstances,
    // Last visible pose only. Never infer travel after culling or a depot visit.
    rolling: HashMap<Entity, (Vec2, Vec2, f32, f32)>,
    /// One draw entity per look (U-2), kept while no truck has that look.
    buckets: HashMap<TruckLookKey, TruckBucketGpu>,
    /// Vehicle meshes with their lost parts shown, made once. Only looks that change the shape are
    /// keys, so there are at most a few per family and state.
    damaged: HashMap<TruckLookKey, VehicleVoxelMesh>,
    material: Option<Handle<StandardMaterial>>,
    /// Legacy single greybox entity (fallback when a family mesh is missing).
    greybox_key: Option<u64>,
    greybox_mesh: Option<Handle<Mesh>>,
    greybox_entity: Option<Entity>,
}

/// Stretch of a driven route a vehicle is on.
#[derive(Clone, Copy)]
struct RouteStretch {
    index: usize,
    /// Tiles from the stretch's start.
    along: f32,
    /// Tiles from the route's centre line.
    dist: f32,
    dir: Vec2,
}

/// Nearest stretch of `route` to `pos` (the truck sits a lane offset beside it). `facing` settles
/// which one where the route crosses itself or doubles back.
fn route_stretch_at(route: &[Vec2], pos: Vec2, facing: Option<Vec2>) -> Option<RouteStretch> {
    /// Tiles a stretch at right angles to `facing` counts as farther away: just over a lane offset.
    const TURNED_AWAY: f32 = 0.2;
    let mut best: Option<(f32, RouteStretch)> = None;
    for (index, w) in route.windows(2).enumerate() {
        let d = w[1] - w[0];
        let len = d.length();
        if len < 1e-3 {
            continue;
        }
        let dir = d / len;
        let along = (pos - w[0]).dot(dir).clamp(0.0, len);
        let dist = (w[0] + dir * along).distance(pos);
        let score = dist + facing.map_or(0.0, |f| TURNED_AWAY * (1.0 - f.dot(dir)));
        if best.is_none_or(|(b, _)| score < b) {
            best = Some((score, RouteStretch { index, along, dist, dir }));
        }
    }
    best.map(|(_, s)| s)
}

/// Heading at `pos` turned smoothly through the bends of `route` next to stretch `on`: the mean
/// direction of the road within [`BEND_REACH`], nearer parts counting more. Only road joined to
/// `on` counts, not another part of the route crossing over or under it.
fn heading_through_bend(route: &[Vec2], pos: Vec2, on: RouteStretch) -> Vec2 {
    /// Tiles either side of the vehicle: one truck length.
    const BEND_REACH: f32 = 0.5;
    let reach2 = BEND_REACH * BEND_REACH;
    // Stretch direction times the integral of `reach2 - distance squared` over its part in reach.
    let pull = |i: usize| -> Vec2 {
        let d = route[i + 1] - route[i];
        let len = d.length();
        if len < 1e-6 {
            return Vec2::ZERO;
        }
        let dir = d / len;
        let foot = (pos - route[i]).dot(dir);
        let half2 = reach2 - (route[i] + dir * foot).distance_squared(pos);
        if half2 <= 0.0 {
            return Vec2::ZERO;
        }
        let half = half2.sqrt();
        let (from, to) = ((-foot).max(-half), (len - foot).min(half));
        if to <= from {
            return Vec2::ZERO;
        }
        let sum = |u: f32| half2 * u - u * u * u / 3.0;
        dir * (sum(to) - sum(from))
    };
    let near = |i: usize| route[i].distance_squared(pos) < reach2;
    let mut total = pull(on.index);
    let mut i = on.index;
    while i > 0 && near(i) {
        i -= 1;
        total += pull(i);
    }
    let mut i = on.index + 1;
    while i + 1 < route.len() && near(i) {
        total += pull(i);
        i += 1;
    }
    // Beside the road, or a hairpin whose two sides cancel out: the stretch itself.
    if total.length() < 0.05 * reach2 * BEND_REACH {
        return on.dir;
    }
    total.normalize()
}

/// Heading for a voxel truck/train box: along the route where the vehicle is, turning through
/// bends; else kinematics (set once per leg); rail idle → north (DamFlood west-bank yard rail is
/// N–S). Never use Transform.rotation — iso sprites force identity.
#[must_use]
pub(crate) fn vehicle_draw_heading(
    kin: Option<&RoadVehicleKinematics>,
    route: &[Vec2],
    pos: Vec2,
    is_rail: bool,
) -> Vec2 {
    let facing = kin.and_then(|k| k.heading.try_normalize());
    if let Some(on) = route_stretch_at(route, pos, facing).filter(|on| on.dist < 2.0) {
        return heading_through_bend(route, pos, on);
    }
    if let Some(k) = kin {
        if k.heading.length_squared() > 1e-4 {
            return k.heading.normalize_or_zero();
        }
    }
    if route.len() >= 2 {
        let d = route[1] - route[0];
        if d.length_squared() > 1e-4 {
            return d.normalize_or_zero();
        }
    }
    if is_rail {
        Vec2::Y
    } else {
        Vec2::X
    }
}

/// Points `back` tile units behind `pos` along `points` (the route driven, tile units), each with
/// its heading; falls back to straight behind along `dir` when there is no route (RD-7 wagons
/// follow the track round curves).
#[must_use]
pub fn trail_along(points: &[Vec2], pos: Vec2, dir: Vec2, back: &[f32]) -> Vec<(Vec2, Vec2)> {
    let straight = || back.iter().map(|b| (pos - dir * *b, dir)).collect();
    if points.len() < 2 {
        return straight();
    }
    // The stretch the engine is on, and how far along it the engine is.
    let Some(on) = route_stretch_at(points, pos, Some(dir)).filter(|on| on.dist <= 2.0) else {
        return straight();
    };
    back.iter()
        .map(|b| {
            let (mut i, mut along, mut left) = (on.index, on.along, *b);
            loop {
                let (a, c) = (points[i], points[i + 1]);
                let seg = a.distance(c).max(1e-6);
                if left <= along || i == 0 {
                    let s = (along - left).max(0.0);
                    let h = (c - a) / seg;
                    return (a + h * s, h);
                }
                left -= along;
                i -= 1;
                along = points[i].distance(points[i + 1]);
            }
        })
        .collect()
}

/// Stamp one U-1 voxel mesh into `buf` at a tactical tile pose (PLAN-3D-UNITS **U-2**).
/// Stamp one vehicle mesh (local metres: x forward, y up, z right) at `tile_xz`, facing `heading`.
/// Ground plane: metres → tiles (`1 / tm`); height: metres → display units (`upm`, the same
/// units-per-metre as ground and buildings). Height was once added in raw metres, which drew a
/// 3 m truck 48 m tall on a half-tile footprint and pushed clicks on it tiles past the truck.
fn stamp_vehicle_voxel(
    buf: &mut MeshBuf,
    mesh: &VehicleVoxelMesh,
    tile_xz: Vec2,
    heading: Vec2,
    base_h: f32,
    tm: f32,
    upm: f32,
    travel: (f32, f32),
) {
    let inv = 1.0 / tm.max(1e-3);
    let forward = heading.normalize_or_zero();
    let right = Vec2::new(forward.y, -forward.x);
    let base = buf.positions.len() as u32;
    let mut wheels = mesh.groups.iter().filter_map(|g| {
        if !matches!(g.part, crate::presentation::MovingPart::Wheel { .. }) { return None; }
        let radius = (g.pivot.y - mesh.ground_contact_y).max(0.01);
        let roll = -(travel.0 - g.pivot.z * travel.1) / radius;
        Some((g, Quat::from_rotation_z(roll)))
    });
    let mut wheel = wheels.next();
    for (i, pos) in mesh.positions.iter().enumerate() {
        if wheel.is_some_and(|(g, _)| i >= g.vertices.end) { wheel = wheels.next(); }
        let mut pos = Vec3::from_array(*pos);
        let mut normal = Vec3::from_array(mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]));
        if let Some((g, rotation)) = wheel.filter(|(g, _)| g.vertices.contains(&i)) {
            pos = g.pivot + rotation * (pos - g.pivot);
            normal = rotation * normal;
        }
        let lx = pos[0];
        let ly = pos[1];
        let lz = pos[2];
        let tile = tile_xz + forward * (lx * inv) + right * (lz * inv);
        let h = base_h + (ly - mesh.ground_contact_y) * upm;
        buf.positions.push(p3(tile.x, tile.y, h).to_array());
        let n = normal;
        // Rotate Y-up local normal into world (x right-handed with z = -tile_y).
        let n_tile = forward * n[0] + right * n[2];
        let n_w = Vec3::new(n_tile.x, n[1], -n_tile.y).normalize_or_zero();
        buf.normals.push(if n_w.length_squared() > 1e-8 {
            n_w.to_array()
        } else {
            [0.0, 1.0, 0.0]
        });
        buf.uvs.push([0.0, 0.0]);
        buf.colors
            .push(mesh.colors.get(i).copied().unwrap_or([0.7, 0.55, 0.25, 1.0]));
    }
    buf.indices
        .extend(mesh.indices.iter().map(|i| base + *i));
}

/// Tilt the vertices stamped since `from` about `p` by `gradient` (rise per tile), so a vehicle on
/// a bridge ramp keeps both ends on the deck.
fn tilt_with_road(buf: &mut MeshBuf, from: usize, p: Vec2, gradient: Vec2) {
    if gradient == Vec2::ZERO {
        return;
    }
    for v in &mut buf.positions[from..] {
        // World z is minus tile y.
        v[1] += gradient.dot(Vec2::new(v[0], -v[2]) - p);
    }
}

fn push_greybox_box(buf: &mut MeshBuf, p: Vec2, dir: Vec2, half_len: f32, base: f32, tall: f32, top: [f32; 4], side: [f32; 4]) {
    let half_w = 0.22;
    let (f, s) = (dir * half_len, Vec2::new(-dir.y, dir.x) * half_w);
    let (lo, hi) = (base + 0.02, base + tall);
    let c = [p - f - s, p + f - s, p + f + s, p - f + s];
    buf.quad(
        [p3(c[0].x, c[0].y, hi), p3(c[1].x, c[1].y, hi), p3(c[2].x, c[2].y, hi), p3(c[3].x, c[3].y, hi)],
        Vec3::Y,
        [Vec2::ZERO; 4],
        top,
    );
    for k in 0..4 {
        let (u, v) = (c[k], c[(k + 1) % 4]);
        let n = Vec2::new(v.y - u.y, u.x - v.x).normalize_or_zero();
        buf.quad(
            [p3(u.x, u.y, lo), p3(v.x, v.y, lo), p3(v.x, v.y, hi), p3(u.x, u.y, hi)],
            Vec3::new(n.x, 0.0, -n.y),
            [Vec2::ZERO; 4],
            side,
        );
    }
}

/// The vehicle mesh of `key`, made from `whole` the first time that damage is seen.
fn damaged_mesh<'a>(
    made: &'a mut HashMap<TruckLookKey, VehicleVoxelMesh>,
    whole: &VehicleVoxelMesh,
    key: &TruckLookKey,
) -> &'a VehicleVoxelMesh {
    made.entry(key.clone()).or_insert_with(|| whole.damaged(key.2))
}

/// Looks no truck has this frame draw one triangle without area. Their entities stay in view, so
/// a truck that changes its look moves between meshes and is never missing for a frame, as it
/// could be when one entity was despawned and another spawned.
fn blank_unused_buckets(known: &HashMap<TruckLookKey, TruckBucketGpu>, stamped: &mut HashMap<TruckLookKey, MeshBuf>) {
    for key in known.keys() {
        if !stamped.contains_key(key) {
            stamped.insert(
                key.clone(),
                MeshBuf {
                    positions: vec![[0.0; 3]; 3],
                    normals: vec![[0.0, 1.0, 0.0]; 3],
                    uvs: vec![[0.0; 2]; 3],
                    colors: vec![[1.0; 4]; 3],
                    indices: vec![0, 1, 2],
                    tiles: Vec::new(),
                },
            );
        }
    }
}

fn upload_truck_bucket(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    bucket: &mut TruckBucketGpu,
    buf: MeshBuf,
) {
    let q = |v: f32| (v * 1024.0).round() as i64 as u64;
    let mut key = mix64(buf.positions.len() as u64);
    for p in buf.positions.iter().step_by(8.max(1)) {
        key = mix64(key ^ q(p[0]) ^ q(p[1]) << 20 ^ q(p[2]) << 40);
    }
    if bucket.key == Some(key) {
        return;
    }
    bucket.key = Some(key);
    let before = bucket.mesh.as_ref().map(Handle::id);
    let drawable = !buf.is_empty() && crate::render::upload_layer_mesh(meshes, &mut bucket.mesh, buf.into_mesh());
    let vis = if drawable {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let Some(mesh) = bucket.mesh.clone() else {
        return;
    };
    match bucket.entity {
        Some(e) => {
            if before != Some(mesh.id()) {
                commands.entity(e).try_insert((Mesh3d(mesh), vis));
            } else {
                commands.entity(e).try_insert(vis);
            }
        }
        None => {
            bucket.entity = Some(
                commands
                    .spawn((
                        PixelWorldTruckLayer,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        vis,
                        layer(),
                        Pickable::IGNORE,
                        // Trucks out of view are not stamped. Bounds left from where the last
                        // truck with this look stood would hide the next one for a frame.
                        NoFrustumCulling,
                    ))
                    .id(),
            );
        }
    }
}

/// Order-sim trucks in PixelWorld (PLAN-3D-UNITS **U-2**): stamp U-1 voxel meshes, one draw
/// per family × mesh state; greybox only when a family has no voxel mesh.
///
/// Atlas billboards in `presentation/truck_view` are the **2D map** read only: they are not
/// drawn in the 3D view, so every truck is stamped here whatever its atlas art (12-08 skipped
/// own-art families "because billboards carry the look" and no truck showed in 3D at all).
pub(crate) fn sync_pixel_world_trucks(
    mut commands: Commands,
    ctx: PixelWorldTruckCtx,
    trucks: Query<(
        Entity,
        &Transform,
        &TruckPresentation,
        Option<&TruckVoxelDraw>,
        Option<&crate::entities::components::Waypoints>,
        Option<&RoadVehicleKinematics>,
        Option<&ParkedHeading>,
    ), Without<InDepotShed>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: Local<TruckLayerState>,
    mut animated: Option<ResMut<Assets<truck_animation::TruckMaterial>>>,
    mut buffers: Option<ResMut<Assets<bevy::render::storage::ShaderBuffer>>>,
) {
    if !pixel_world_on(&ctx.mode, &ctx.cam, &ctx.field) {
        state.gpu.hide(&mut commands);
        state.rolling.clear();
        for b in state.buckets.values_mut() {
            if let Some(e) = b.entity {
                commands.entity(e).try_insert(Visibility::Hidden);
            }
            b.key = None;
        }
        if let Some(e) = state.greybox_entity {
            commands.entity(e).try_insert(Visibility::Hidden);
        }
        state.greybox_key = None;
        return;
    }
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let upm = ctx.field.units_per_metre.max(1e-4);
    let cull = GroundCullRect::from_camera(&ctx.cam, 4.0);
    const CAR_GAP: f32 = 0.95;

    // family × state → stamped mesh; greybox leftovers when catalog miss.
    let mut buckets: HashMap<TruckLookKey, MeshBuf> = HashMap::new();
    if ctx.catalog.is_changed() {
        state.damaged.clear();
        state.gpu.invalidate();
    }
    let previous = std::mem::take(&mut state.rolling);
    let state = &mut *state;
    let damaged = &mut state.damaged;
    let use_gpu = animated.is_some() && buffers.is_some();
    let gpu = &mut state.gpu;
    let mut greybox = MeshBuf::default();
    let colours = [
        (shade([0.78, 0.58, 0.22], 1.0, 1.0), shade([0.42, 0.32, 0.14], 1.0, 1.0)),
        (shade([0.62, 0.16, 0.12], 1.0, 1.0), shade([0.42, 0.10, 0.08], 1.0, 1.0)),
        (shade([0.45, 0.40, 0.34], 1.0, 1.0), shade([0.30, 0.27, 0.23], 1.0, 1.0)),
    ];

    for (entity, t, tp, voxel, wp, kin, parked) in &trucks {
        let pos = t.translation.truncate() / tm;
        if !cull.contains_point(pos) {
            continue;
        }
        let route: Vec<Vec2> = wp
            .map(|w| w.points.iter().map(|p| *p / tm).collect())
            .unwrap_or_default();
        // Parked in a yard bay: nose along the bay, not along the last leg driven.
        let dir = parked.map_or_else(|| vehicle_draw_heading(kin, &route, pos, tp.wagons > 0), |h| h.0);
        // Direction of the road under it, which tells its deck from one it passes under.
        let facing = kin.and_then(|k| k.heading.try_normalize());
        let on_road = route_stretch_at(&route, pos, facing)
            .filter(|on| parked.is_none() && on.dist < 2.0)
            .map(|on| on.dir);
        let family = voxel
            .map(|v| v.family_id.as_str())
            .unwrap_or("civ_truck_01");
        let mesh_state = voxel.map(|v| v.state).unwrap_or(VehicleMeshState::Empty);

        let damage = voxel.map(|v| v.damage).unwrap_or_default();
        let mut travel = (0., 0.);
        if tp.wagons == 0 && mesh_state != VehicleMeshState::Wreck {
            if let Some(&(last, facing, meters, turn)) = previous.get(&entity) {
                travel = (meters, turn);
                let delta = pos - last;
                if parked.is_none() && delta.length_squared() < 4. && delta.length_squared() > 0. {
                    travel.0 += delta.dot((dir + facing).normalize_or_zero()) * tm;
                    travel.1 += dir.perp_dot(facing).atan2(dir.dot(facing));
                }
            }
            state.rolling.insert(entity, (pos, dir, travel.0, travel.1));
        }

        let mut place = |family: &str, state: VehicleMeshState, damage: DamageLook, p: Vec2, heading: Vec2, along: Option<Vec2>, grey_idx: u8, half_len: f32, tall: f32| {
            let (base_h, gradient) = ctx
                .road
                .deck_under_vehicle(p, along)
                .unwrap_or_else(|| (road_height_at(&ctx.field, p), Vec2::ZERO));
            if let Some(mesh) = ctx.catalog.get(family, state) {
                let key: TruckLookKey = (family.to_string(), state, damage.mesh_key());
                let mesh = if key.2.any() { damaged_mesh(damaged, mesh, &key) } else { mesh };
                if use_gpu && tp.wagons == 0 && mesh_state != VehicleMeshState::Wreck {
                    let pose = truck_animation::TruckPose::new(
                        p, heading, base_h, mesh.ground_contact_y, tm, upm, travel, gradient,
                    );
                    gpu.push(&mut meshes, key, mesh, pose);
                    return;
                }
                let buf = buckets.entry(key).or_default();
                let from = buf.positions.len();
                stamp_vehicle_voxel(buf, mesh, p, heading, base_h, tm, upm, travel);
                tilt_with_road(buf, from, p, gradient);
            } else {
                let (top, side) = colours[usize::from(grey_idx)];
                let from = greybox.positions.len();
                push_greybox_box(&mut greybox, p, heading, half_len, base_h, tall, top, side);
                tilt_with_road(&mut greybox, from, p, gradient);
            }
        };

        if tp.wagons == 0 {
            place(family, mesh_state, damage, pos, dir, on_road, 0, 0.42, 0.55);
            continue;
        }
        let wagons = if route.len() >= 2 { tp.wagons } else { 0 };
        place(
            voxel.map(|v| v.family_id.as_str()).unwrap_or("train_engine_01"),
            mesh_state,
            damage,
            pos,
            dir,
            on_road,
            1,
            0.48,
            0.42,
        );
        if wagons > 0 {
            let backs: Vec<f32> = (1..=wagons).map(|k| CAR_GAP * f32::from(k)).collect();
            for (p, h) in trail_along(&route, pos, dir, &backs) {
                // The damage is the engine's own; what it pulls is whole.
                let turned = route_stretch_at(&route, p, Some(h)).map_or(h, |on| heading_through_bend(&route, p, on));
                place(ctx.roles.family(VehicleRole::RailWagon), mesh_state, DamageLook::default(), p, turned, Some(h), 2, 0.42, 0.42);
            }
        }
    }

    // Husks lie still and have nothing that moves.
    for (wreck, draw, at) in &ctx.wrecks {
        let p = at.translation.truncate() / tm;
        let Some(mesh) = ctx.catalog.get(&draw.family_id, draw.state).filter(|_| cull.contains_point(p)) else { continue };
        let along = Some(wreck.heading);
        let (base_h, gradient) =
            ctx.road.deck_under_vehicle(p, along).unwrap_or_else(|| (road_height_at(&ctx.field, p), Vec2::ZERO));
        let buf = buckets.entry((draw.family_id.clone(), draw.state, draw.damage.mesh_key())).or_default();
        let from = buf.positions.len();
        stamp_vehicle_voxel(buf, mesh, p, wreck.heading, base_h, tm, upm, (0.0, 0.0));
        tilt_with_road(buf, from, p, gradient);
    }

    if let (Some(animated), Some(buffers)) = (animated.as_deref_mut(), buffers.as_deref_mut()) {
        gpu.publish(&mut commands, animated, buffers);
    }
    let material = state
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .clone();

    blank_unused_buckets(&state.buckets, &mut buckets);
    for (key, buf) in buckets {
        let bucket = state.buckets.entry(key).or_default();
        upload_truck_bucket(&mut commands, &mut meshes, material.clone(), bucket, buf);
    }

    // Greybox fallback bucket.
    let q = |v: f32| (v * 16.0).round() as i64 as u64;
    let mut gkey = mix64(greybox.positions.len() as u64);
    for p in greybox.positions.iter().step_by(12.max(1)) {
        gkey = mix64(gkey ^ q(p[0]) ^ q(p[1]) << 20);
    }
    if state.greybox_key != Some(gkey) {
        state.greybox_key = Some(gkey);
        let before = state.greybox_mesh.as_ref().map(Handle::id);
        let drawable = !greybox.is_empty()
            && crate::render::upload_layer_mesh(&mut meshes, &mut state.greybox_mesh, greybox.into_mesh());
        let vis = if drawable {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(mesh) = state.greybox_mesh.clone() {
            match state.greybox_entity {
                Some(e) => {
                    if before != Some(mesh.id()) {
                        commands.entity(e).try_insert((Mesh3d(mesh), vis));
                    } else {
                        commands.entity(e).try_insert(vis);
                    }
                }
                None => {
                    state.greybox_entity = Some(
                        commands
                            .spawn((
                                PixelWorldTruckLayer,
                                Mesh3d(mesh),
                                MeshMaterial3d(material),
                                Transform::IDENTITY,
                                vis,
                                layer(),
                                Pickable::IGNORE,
                            ))
                            .id(),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wagons_trail_along_the_track_round_a_bend() {
        // An L-shaped track: east along y = 0, then north along x = 10. Engine at (10, 3).
        let route = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)];
        let cars = trail_along(&route, Vec2::new(10.0, 3.0), Vec2::Y, &[1.0, 5.0]);
        assert!((cars[0].0 - Vec2::new(10.0, 2.0)).length() < 1e-3, "{cars:?}");
        assert!((cars[1].0 - Vec2::new(8.0, 0.0)).length() < 1e-3, "round the bend: {cars:?}");
        assert!((cars[1].1 - Vec2::X).length() < 1e-3, "heading of the first stretch");
        // No route: straight behind.
        let straight = trail_along(&[], Vec2::ZERO, Vec2::X, &[2.0]);
        assert_eq!(straight[0].0, Vec2::new(-2.0, 0.0));
    }

    #[test]
    fn draw_heading_prefers_kinematics_not_identity_rotation() {
        let kin = RoadVehicleKinematics {
            heading: Vec2::new(0.0, -1.0),
            ..Default::default()
        };
        let h = vehicle_draw_heading(Some(&kin), &[], Vec2::ZERO, true);
        assert!((h - Vec2::NEG_Y).length() < 1e-4, "{h:?}");
        let from_route = vehicle_draw_heading(None, &[Vec2::ZERO, Vec2::new(3.0, 0.0)], Vec2::ZERO, false);
        assert!((from_route - Vec2::X).length() < 1e-4, "{from_route:?}");
        let rail_idle = vehicle_draw_heading(None, &[], Vec2::ZERO, true);
        assert!((rail_idle - Vec2::Y).length() < 1e-4, "{rail_idle:?}");
    }

    /// A truck past a bend faces along the stretch it is on, not the leg's first stretch.
    #[test]
    fn draw_heading_follows_route_bends() {
        let kin = RoadVehicleKinematics { heading: Vec2::X, ..Default::default() };
        let route = [Vec2::ZERO, Vec2::new(5.0, 0.0), Vec2::new(5.0, 5.0)];
        let h = vehicle_draw_heading(Some(&kin), &route, Vec2::new(5.1, 3.0), false);
        assert!((h - Vec2::Y).length() < 1e-4, "{h:?}");
    }

    /// Driving a right-angle turn in its lane, a truck turns a little each step and ends up along
    /// the new road.
    #[test]
    fn draw_heading_turns_through_a_right_angle_without_a_snap() {
        let route = [Vec2::ZERO, Vec2::new(5.0, 0.0), Vec2::new(5.0, 5.0)];
        for lane in [0.0, 0.1] {
            // Inside lane of the left turn: the two lane lines meet at (5 - lane, lane).
            let place = |s: f32| {
                if s < 5.0 - lane { Vec2::new(s, lane) } else { Vec2::new(5.0 - lane, lane + s - (5.0 - lane)) }
            };
            let mut last = vehicle_draw_heading(None, &route, place(3.0), false);
            assert!(last.distance(Vec2::X) < 1e-4);
            for i in 1..=80 {
                let h = vehicle_draw_heading(None, &route, place(3.0 + i as f32 * 0.05), false);
                assert!((h.length() - 1.0).abs() < 1e-3);
                assert!(last.angle_to(h).abs() < 0.2, "lane {lane}: snapped at step {i}: {last} to {h}");
                last = h;
            }
            assert!(last.distance(Vec2::Y) < 1e-4);
        }
    }

    /// One road passes over another: each truck keeps to its own, all the way across.
    #[test]
    fn a_truck_keeps_its_own_deck_height_at_a_stacked_crossing() {
        let seg = |a, b, deck| RoadSurfaceSeg {
            a,
            b,
            half_width: 0.4,
            deck,
            lit: false,
            tier: crate::infrastructure::RoadTier::Gravel,
            tile_a: IVec2::ZERO,
            tile_b: IVec2::ZERO,
            fallen: false,
        };
        let deck = super::super::layers::DeckProfile { ha: 1.0, top: 2.0, hb: 1.0, t0: 0.4, t1: 0.6, u0: 0.0, u1: 1.0 };
        let over = seg(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), Some(deck));
        let under = seg(Vec2::new(5.0, 0.0), Vec2::new(5.0, 10.0), None);
        for road in [PixelWorldRoadSurface(vec![over, under]), PixelWorldRoadSurface(vec![under, over])] {
            for i in 0..=20 {
                let off = i as f32 * 0.1 - 1.0;
                let below = road.deck_under_vehicle(Vec2::new(5.1, 5.0 + off), Some(Vec2::Y));
                assert_eq!(below, None, "lifted onto the deck above at {off}");
                let (h, _) = road.deck_under_vehicle(Vec2::new(5.0 + off, 4.9), Some(Vec2::X)).expect("on the deck");
                assert!((h - 2.0).abs() < 1e-4, "fell off its deck at {off}: {h}");
            }
            // On the ramp the body follows the slope: one unit up over four tiles.
            let (h, up) = road.deck_under_vehicle(Vec2::new(2.0, 5.0), Some(Vec2::X)).expect("on the ramp");
            assert!((h - 1.5).abs() < 1e-4 && up.distance(Vec2::new(0.25, 0.0)) < 1e-4, "{h} {up}");
        }
    }

    /// Off the foot of a ramp the truck stands on the ground road, not on the ramp's end height.
    #[test]
    fn a_truck_past_the_foot_of_a_ramp_leaves_the_deck() {
        let seg = |a, b, deck| RoadSurfaceSeg {
            a,
            b,
            half_width: 0.4,
            deck,
            lit: false,
            tier: crate::infrastructure::RoadTier::Gravel,
            tile_a: IVec2::ZERO,
            tile_b: IVec2::ZERO,
            fallen: false,
        };
        let prof = super::super::layers::DeckProfile { ha: 1.0, top: 2.0, hb: 1.0, t0: 0.25, t1: 0.75, u0: 0.0, u1: 1.0 };
        let deck = seg(Vec2::new(4.0, 0.0), Vec2::new(8.0, 0.0), Some(prof));
        let before = seg(Vec2::ZERO, Vec2::new(4.0, 0.0), None);
        let after = seg(Vec2::new(8.0, 0.0), Vec2::new(12.0, 0.0), None);
        let road = PixelWorldRoadSurface(vec![before, deck, after]);
        for along in [Some(Vec2::X), Some(Vec2::NEG_X), None] {
            for x in [3.7, 8.3] {
                assert_eq!(road.deck_under_vehicle(Vec2::new(x, 0.1), along), None, "at {x}");
            }
            for x in [4.0, 4.2, 7.8, 8.0] {
                assert!(road.deck_under_vehicle(Vec2::new(x, 0.1), along).is_some(), "at {x}");
            }
        }
        // No road carrying on: the deck's end still holds the truck.
        let alone = PixelWorldRoadSurface(vec![deck]);
        assert!(alone.deck_under_vehicle(Vec2::new(8.3, 0.0), Some(Vec2::X)).is_some());
    }

    fn vehicle(seed: u64) -> VehicleVoxelMesh {
        VehicleVoxelMesh {
            family_id: "t".into(),
            tracks: None,
            state: VehicleMeshState::Empty,
            seed,
            positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 2.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            colors: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            sockets: vec![],
            groups: vec![],
            ground_contact_y: 0.0,
            mesh_hash: 0,
        }
    }

    #[test]
    fn a_damaged_mesh_is_made_once_per_look() {
        let mut made = HashMap::new();
        let look = |left, right| DamageLook { left, right, ..Default::default() };
        let key = ("t".to_string(), VehicleMeshState::Empty, look(true, false));
        assert_eq!(damaged_mesh(&mut made, &vehicle(1), &key).seed, 1);
        // Another source mesh shows which one is returned.
        assert_eq!(damaged_mesh(&mut made, &vehicle(2), &key).seed, 1, "reused");
        let other = ("t".to_string(), VehicleMeshState::Empty, look(false, true));
        assert_eq!(damaged_mesh(&mut made, &vehicle(2), &other).seed, 2);
        assert_eq!(made.len(), 2);
    }

    /// The only truck of a look changes to another: the entity it was drawn with stays, in view.
    #[test]
    fn a_look_no_truck_has_keeps_its_entity() {
        let key: TruckLookKey = ("t".into(), VehicleMeshState::Empty, DamageLook::default());
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut known: HashMap<TruckLookKey, TruckBucketGpu> = HashMap::new();
        let mut buf = MeshBuf::default();
        stamp_vehicle_voxel(&mut buf, &vehicle(1), Vec2::new(5.0, 5.0), Vec2::X, 0.0, 16.0, 1.0 / 16.0, (0., 0.));
        let bucket = known.entry(key.clone()).or_default();
        upload_truck_bucket(&mut world.commands(), &mut meshes, Handle::default(), bucket, buf);
        world.flush();
        let drawn = known[&key].entity.expect("drawn");

        let mut stamped = HashMap::new();
        blank_unused_buckets(&known, &mut stamped);
        for (k, buf) in stamped {
            let bucket = known.entry(k).or_default();
            upload_truck_bucket(&mut world.commands(), &mut meshes, Handle::default(), bucket, buf);
        }
        world.flush();
        assert_eq!(known[&key].entity, Some(drawn));
        assert_eq!(world.get::<Visibility>(drawn), Some(&Visibility::Inherited));
        let mesh = meshes.get(known[&key].mesh.as_ref().expect("mesh")).expect("asset");
        let shown = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()).expect("positions");
        assert!(shown.iter().all(|p| *p == [0.0; 3]), "the old truck is no longer in it");
    }

    #[test]
    fn truck_wheels_rotate_in_the_road_bucket_without_moving_the_cab() {
        use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;
        use crate::presentation::vehicle_voxel_mesher::bake_vehicle_voxel_meshes;
        let catalog = bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry());
        for (id, count) in [("ural_01", 6), ("civ_truck_01", 4)] {
            let mesh = catalog.get(id, VehicleMeshState::Empty).unwrap();
            let stamp = |distance| {
                let mut buf = MeshBuf::default();
                stamp_vehicle_voxel(&mut buf, mesh, Vec2::ZERO, Vec2::X, 0., 1., 1., (distance, 0.));
                buf.positions
            };
            let rest = stamp(0.);
            let rolled = stamp(0.31);
            let wheels: Vec<_> = mesh.groups.iter().filter(|g| matches!(g.part, crate::presentation::MovingPart::Wheel { .. })).collect();
            assert_eq!(wheels.len(), count);
            assert_eq!(rest[0], rolled[0]);
            for g in wheels {
                let i = g.vertices.start;
                let r = g.pivot.y - mesh.ground_contact_y;
                let expected = g.pivot + Quat::from_rotation_z(-0.31 / r) * (Vec3::from(rest[i]) - g.pivot);
                assert!(expected.distance(Vec3::from(rolled[i])) < 1e-5);
            }
        }
    }

    #[test]
    fn stamp_vehicle_voxel_places_ground_contact_on_base() {
        let mesh = VehicleVoxelMesh {
            family_id: "t".into(),
            tracks: None,
            state: VehicleMeshState::Empty,
            seed: 1,
            positions: vec![[0.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 1.0, 2.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            colors: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            sockets: vec![],
            groups: vec![],
            ground_contact_y: 1.0,
            mesh_hash: 0,
        };
        let mut buf = MeshBuf::default();
        stamp_vehicle_voxel(&mut buf, &mesh, Vec2::new(10.0, 20.0), Vec2::X, 5.0, 16.0, 1.0 / 16.0, (0., 0.));
        assert_eq!(buf.indices, vec![0, 1, 2]);
        // Ground contact y → height 5.0; +2 m along heading → +2/16 tiles in x.
        assert!((buf.positions[0][1] - 5.0).abs() < 1e-4);
        assert!((buf.positions[1][0] - (10.0 + 2.0 / 16.0)).abs() < 1e-4);
    }

    #[test]
    fn stamp_vehicle_voxel_height_uses_display_units_not_metres() {
        // A 3 m tall box must stand 3 m in display units (3/16 tile), not 3 tiles.
        let mesh = VehicleVoxelMesh {
            family_id: "t".into(),
            tracks: None,
            state: VehicleMeshState::Empty,
            seed: 1,
            positions: vec![[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 3.0, 2.5]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            colors: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            sockets: vec![],
            groups: vec![],
            ground_contact_y: 0.0,
            mesh_hash: 0,
        };
        let mut buf = MeshBuf::default();
        stamp_vehicle_voxel(&mut buf, &mesh, Vec2::ZERO, Vec2::X, 1.0, 16.0, 1.0 / 16.0, (0., 0.));
        let top = buf.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top - (1.0 + 3.0 / 16.0)).abs() < 1e-4, "top {top}");
        // Length 8 m → 0.5 tile: height stays well under length, like a truck.
        let len = buf.positions[1][0] - buf.positions[0][0];
        assert!(top - 1.0 < len, "height {} vs length {len}", top - 1.0);
        // Normals stay unit length.
        for n in &buf.normals {
            assert!((Vec3::from_array(*n).length() - 1.0).abs() < 1e-3);
        }
    }
}
