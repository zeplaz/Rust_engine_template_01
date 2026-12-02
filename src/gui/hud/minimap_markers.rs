//! Minimap markers (play UI): built roads / rail, sites, formations and trucks drawn as small UI
//! nodes over the painted map. They live under [`MinimapMarkerLayer`] (a child of the map image),
//! so they mirror and rotate with it.
//!
//! Two narrow systems: [`collect_minimap_markers_system`] reads the sim snapshots it shows (sites,
//! formations, truck proxies, the corridor network) into [`MinimapMarkers`] in world tiles; the
//! UI system [`sync_minimap_marker_nodes_system`] maps them to minimap pixels and drives a pooled
//! set of nodes. Read-only: nothing here writes back to the sim.

use bevy::prelude::*;

use crate::construction::CorridorNetwork;
use crate::gui::hud::minimap_bevy_interaction::minimap_sample_uv;
use crate::gui::minimap_viewport_frame::world_tile_to_minimap_screen;
use crate::gui::{MapViewInstances, MinimapShellState};
use crate::render::minimap_compositor::{MinimapCompositorState, MinimapRenderTargetRegistry};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// Parent node of the marker pool (full image rect).
#[derive(Component)]
pub struct MinimapMarkerLayer;

/// One pooled marker node.
#[derive(Component)]
pub struct MinimapMarkerNode;

/// Most marker nodes kept alive (roads first, then sites, units, trucks).
const MARKER_POOL_CAP: usize = 768;
/// Collect cadence (seconds): markers move slowly at minimap scale.
const COLLECT_EVERY_S: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MinimapMarkerKind {
    Road,
    Rail,
    /// Site footprint; `dam` draws darker.
    Site { dam: bool, built: bool },
    Formation { faction: u8 },
    Truck,
    /// AD-11 air layer — EW / FC coverage radius (a = centre, b.x = radius tiles).
    AirRadar { ew: bool },
    /// AD-11 air layer — live track point.
    AirTrack,
}

/// One marker in world tiles: a line `a → b` (roads, rail) or a box from `a` of size `b - a`
/// (sites) or a point `a` (units, trucks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinimapMarker {
    pub kind: MinimapMarkerKind,
    pub a: Vec2,
    pub b: Vec2,
}

/// What the minimap shows this frame (world tiles), in draw order.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct MinimapMarkers(pub Vec<MinimapMarker>);

/// AD-11 air layer markers (separate resource so collect stays ≤8 params).
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct MinimapAirMarkers(pub Vec<MinimapMarker>);

pub struct MinimapMarkersPlugin;

impl Plugin for MinimapMarkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinimapMarkers>()
            .init_resource::<MinimapAirMarkers>()
            .add_systems(
                Update,
                (
                    collect_minimap_markers_system,
                    collect_minimap_air_markers_system,
                )
                    .run_if(in_state(crate::engine::states::BaseState::Simulation)),
            );
    }
}

/// Gather roads, sites, formations and trucks (world tiles).
pub fn collect_minimap_markers_system(
    time: Res<Time>,
    network: Option<Res<CorridorNetwork>>,
    sites: Query<(&crate::strategic::PlannedSite, Option<&crate::strategic::ConstructionSite>)>,
    formations: Query<&crate::combat::Formation>,
    trucks: Query<&Transform, With<crate::presentation::TruckPresentation>>,
    mut out: ResMut<MinimapMarkers>,
    mut since: Local<f32>,
) {
    *since += time.delta_secs();
    if *since < COLLECT_EVERY_S && !out.0.is_empty() {
        return;
    }
    *since = 0.0;
    let centre = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
    let mut m = Vec::new();
    if let Some(net) = network.as_deref() {
        m.extend(net.road_spans().map(|(_, a, b)| MinimapMarker { kind: MinimapMarkerKind::Road, a: centre(a), b: centre(b) }));
        m.extend(net.rail_spans().map(|(_, a, b)| MinimapMarker { kind: MinimapMarkerKind::Rail, a: centre(a), b: centre(b) }));
    }
    for (site, build) in &sites {
        let a = Vec2::new(site.origin.x as f32, site.origin.z as f32);
        let size = Vec2::new(site.footprint.width.max(1) as f32, site.footprint.depth.max(1) as f32);
        let dam = site.archetype == crate::strategic::SiteArchetype::Dam;
        let built = build.is_none_or(|c| {
            !matches!(
                c.phase,
                crate::strategic::SiteConstructionPhase::Planned
                    | crate::strategic::SiteConstructionPhase::Surveying
                    | crate::strategic::SiteConstructionPhase::Clearing
                    | crate::strategic::SiteConstructionPhase::Foundation
                    | crate::strategic::SiteConstructionPhase::UnderConstruction
                    | crate::strategic::SiteConstructionPhase::Provisioning
            )
        });
        m.push(MinimapMarker { kind: MinimapMarkerKind::Site { dam, built }, a, b: a + size });
    }
    for f in &formations {
        let p = f.tile.as_vec2() + Vec2::splat(0.5);
        m.push(MinimapMarker { kind: MinimapMarkerKind::Formation { faction: f.faction_slot }, a: p, b: p });
    }
    let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY.max(1e-3);
    for t in &trucks {
        let p = t.translation.truncate() / tm;
        m.push(MinimapMarker { kind: MinimapMarkerKind::Truck, a: p, b: p });
    }
    if out.0 != m {
        out.0 = m;
    }
}

/// AD-11 — EW cones / FC rings / tracks when air lenses are on.
pub fn collect_minimap_air_markers_system(
    air: Option<Res<crate::combat::AirPictureSnapshot>>,
    lenses: Option<Res<super::air_defense_hud::AirLensState>>,
    mut out: ResMut<MinimapAirMarkers>,
) {
    let air_on = lenses.as_deref().is_some_and(|l| l.minimap_air || l.coverage);
    if !air_on {
        if !out.0.is_empty() {
            out.0.clear();
        }
        return;
    }
    let Some(pic) = air.as_deref() else {
        return;
    };
    let tm = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY.max(1e-3);
    let mut m = Vec::with_capacity(pic.sites.len() + pic.tracks.len());
    for s in &pic.sites {
        let r_tiles = (s.range_m / tm).max(1.0);
        m.push(MinimapMarker {
            kind: MinimapMarkerKind::AirRadar { ew: s.role_ew },
            a: s.tile,
            b: Vec2::new(r_tiles, 0.0),
        });
    }
    for t in &pic.tracks {
        m.push(MinimapMarker {
            kind: MinimapMarkerKind::AirTrack,
            a: t.tile,
            b: t.tile,
        });
    }
    if out.0 != m {
        out.0 = m;
    }
}

/// Pixel box (left, top, width, height, rotation) of one marker in image-local px, or `None` when
/// it is off the shown part of the map.
fn marker_box(mk: &MinimapMarker, to_px: &impl Fn(Vec2) -> Option<Vec2>, px_per_tile: f32) -> Option<(Vec2, Vec2, f32)> {
    match mk.kind {
        MinimapMarkerKind::Road | MinimapMarkerKind::Rail => {
            let (a, b) = (to_px(mk.a)?, to_px(mk.b)?);
            let d = b - a;
            let len = d.length();
            if len < 0.5 {
                return None;
            }
            let thick = if mk.kind == MinimapMarkerKind::Rail { 1.5 } else { 2.0 };
            let mid = (a + b) * 0.5;
            Some((mid - Vec2::new(len * 0.5, thick * 0.5), Vec2::new(len, thick), d.y.atan2(d.x)))
        }
        MinimapMarkerKind::Site { .. } => {
            let (a, b) = (to_px(mk.a)?, to_px(mk.b)?);
            let lo = a.min(b);
            let size = (a.max(b) - lo).max(Vec2::splat(3.0));
            Some((lo, size, 0.0))
        }
        MinimapMarkerKind::Formation { .. } | MinimapMarkerKind::Truck | MinimapMarkerKind::AirTrack => {
            let p = to_px(mk.a)?;
            let s = match mk.kind {
                MinimapMarkerKind::Truck => 3.0,
                MinimapMarkerKind::AirTrack => (px_per_tile * 1.5).clamp(3.0, 6.0),
                _ => (px_per_tile * 2.0).clamp(4.0, 7.0),
            };
            Some((p - Vec2::splat(s * 0.5), Vec2::splat(s), 0.0))
        }
        MinimapMarkerKind::AirRadar { .. } => {
            let p = to_px(mk.a)?;
            // Approximate ring as a square footprint scaled by radius tiles.
            let r_px = (mk.b.x * px_per_tile).clamp(6.0, 48.0);
            Some((p - Vec2::splat(r_px * 0.5), Vec2::splat(r_px), 0.0))
        }
    }
}

fn marker_colour(kind: MinimapMarkerKind) -> Color {
    match kind {
        MinimapMarkerKind::Road => Color::srgb(0.80, 0.74, 0.62),
        MinimapMarkerKind::Rail => Color::srgb(0.30, 0.28, 0.30),
        MinimapMarkerKind::Site { dam: true, .. } => Color::srgb(0.45, 0.45, 0.48),
        MinimapMarkerKind::Site { built: true, .. } => Color::srgb(0.88, 0.86, 0.80),
        MinimapMarkerKind::Site { .. } => Color::srgba(0.95, 0.70, 0.25, 0.85),
        MinimapMarkerKind::Formation { faction: 0 } => Color::srgb(0.25, 0.60, 1.0),
        MinimapMarkerKind::Formation { .. } => Color::srgb(0.95, 0.25, 0.20),
        MinimapMarkerKind::Truck => Color::srgb(1.0, 0.85, 0.25),
        MinimapMarkerKind::AirRadar { ew: true } => Color::srgba(0.20, 0.75, 0.95, 0.22),
        MinimapMarkerKind::AirRadar { ew: false } => Color::srgba(0.35, 0.95, 0.45, 0.28),
        MinimapMarkerKind::AirTrack => Color::srgb(1.0, 0.35, 0.20),
    }
}

/// Place the pooled marker nodes from [`MinimapMarkers`] (image-local px; the layer mirrors and
/// rotates with the image).
#[allow(clippy::too_many_arguments)]
pub fn sync_minimap_marker_nodes_system(
    mut commands: Commands,
    markers: Res<MinimapMarkers>,
    air_markers: Res<MinimapAirMarkers>,
    shell: Res<MinimapShellState>,
    map_views: Res<MapViewInstances>,
    view: (Res<MinimapRenderTargetRegistry>, Res<MinimapCompositorState>, Res<WorldGenParams>),
    layer: Query<(Entity, Option<&Children>), With<MinimapMarkerLayer>>,
    mut nodes: Query<(&mut Node, &mut BackgroundColor, &mut Visibility, &mut UiTransform), With<MinimapMarkerNode>>,
) {
    let (registry, compositor, params) = view;
    let Ok((layer_e, children)) = layer.single() else {
        return;
    };
    let pool: Vec<Entity> = children.map(|c| c.iter().filter(|e| nodes.contains(*e)).collect()).unwrap_or_default();
    let Some(image_rect) = shell.last_image_rect.filter(|_| shell.visible && !shell.minimized) else {
        for e in pool {
            if let Ok((_, _, mut vis, _)) = nodes.get_mut(e) {
                *vis = Visibility::Hidden;
            }
        }
        return;
    };
    let (ww, wh) = (params.width.max(1) as f32, params.height.max(1) as f32);
    let uv = minimap_sample_uv(&shell, &map_views, &registry, &compositor, &params);
    let to_px = |w: Vec2| {
        let u = Vec2::new(w.x / ww, w.y / wh);
        let inside = uv.contains(u);
        inside.then(|| world_tile_to_minimap_screen(w, ww, wh, image_rect, uv) - image_rect.min)
    };
    let px_per_tile = image_rect.width() / (uv.width().max(1e-6) * ww);
    let boxes: Vec<_> = markers
        .0
        .iter()
        .chain(air_markers.0.iter())
        .filter_map(|mk| marker_box(mk, &to_px, px_per_tile).map(|b| (b, marker_colour(mk.kind))))
        .take(MARKER_POOL_CAP)
        .collect();
    // Grow the pool once; extra nodes hide.
    for _ in pool.len()..boxes.len() {
        let e = commands
            .spawn((
                Node { position_type: PositionType::Absolute, ..default() },
                BackgroundColor(Color::NONE),
                Visibility::Hidden,
                UiTransform::default(),
                bevy::ui::FocusPolicy::Pass,
                MinimapMarkerNode,
            ))
            .id();
        commands.entity(layer_e).add_child(e);
    }
    for (i, e) in pool.iter().enumerate() {
        let Ok((mut node, mut bg, mut vis, mut xf)) = nodes.get_mut(*e) else {
            continue;
        };
        let Some(&((lo, size, rot), col)) = boxes.get(i) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        node.left = Val::Px(lo.x);
        node.top = Val::Px(lo.y);
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        if bg.0 != col {
            bg.0 = col;
        }
        let want = UiTransform::from_rotation(Rot2::radians(rot));
        if *xf != want {
            *xf = want;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn road_marker_is_a_rotated_line_between_its_ends() {
        let to_px = |w: Vec2| Some(w * 2.0);
        let mk = MinimapMarker { kind: MinimapMarkerKind::Road, a: Vec2::new(0.0, 0.0), b: Vec2::new(10.0, 10.0) };
        let (lo, size, rot) = marker_box(&mk, &to_px, 2.0).expect("on map");
        assert!((size.x - (800.0_f32).sqrt()).abs() < 1e-3, "{size:?}");
        assert!((rot - std::f32::consts::FRAC_PI_4).abs() < 1e-4, "{rot}");
        assert!(((lo + size * 0.5) - Vec2::new(10.0, 10.0)).length() < 1e-3, "centred on the midpoint");
    }

    #[test]
    fn off_map_marker_is_skipped() {
        let to_px = |_w: Vec2| None;
        let mk = MinimapMarker { kind: MinimapMarkerKind::Truck, a: Vec2::ZERO, b: Vec2::ZERO };
        assert!(marker_box(&mk, &to_px, 1.0).is_none());
    }
}
