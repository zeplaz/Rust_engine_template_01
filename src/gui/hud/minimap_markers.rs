//! Minimap markers (play UI): built roads / rail, sites, formations and trucks drawn as small UI
//! nodes over the painted map (ruins too). They live under [`MinimapMarkerLayer`] (a child of the map image),
//! so they mirror and rotate with it.
//!
//! Two narrow systems: [`collect_minimap_markers_system`] reads the sim snapshots it shows (sites,
//! formations, truck proxies, the corridor network) into [`MinimapMarkers`] in world tiles; the
//! UI system [`sync_minimap_marker_nodes_system`] maps them to minimap pixels and drives a pooled
//! set of nodes. Read-only: nothing here writes back to the sim.

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::construction::ruin::RuinBook;
use crate::construction::CorridorNetwork;
use crate::gui::construction_growth_inspector::{GrowthLensState, GrowthUsage};
use crate::gui::hud::minimap_bevy_interaction::minimap_sample_uv;
use crate::gui::minimap_viewport_frame::world_tile_to_minimap_screen;
use crate::gui::{MapViewInstances, MinimapShellState};
use crate::render::minimap_compositor::{MinimapCompositorState, MinimapRenderTargetRegistry};
use crate::strategic::settlement::{ring_bounds, DevelopmentPressureBook, DistrictBook};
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
    /// Rubble of a destroyed building that still blocks its tiles.
    Ruin,
    Formation { faction: u8 },
    Truck,
    /// AD-11 air layer — EW / FC coverage radius (a = centre, b.x = radius tiles).
    AirRadar { ew: bool },
    /// AD-11 air layer — live track point.
    AirTrack,
    /// District growth pressure band; `level` 0..=255 sets the strength.
    Pressure { usage: GrowthUsage, level: u8 },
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

/// Growth pressure bands, drawn under roads and sites. The main map washes the same bands
/// (`render::world_map_front_mesh`), so both maps always agree.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct MinimapPressureMarkers(pub Vec<MinimapMarker>);

pub struct MinimapMarkersPlugin;

impl Plugin for MinimapMarkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinimapMarkers>()
            .init_resource::<MinimapAirMarkers>()
            .init_resource::<MinimapPressureMarkers>()
            .init_resource::<GrowthLensState>()
            .add_systems(
                Update,
                (
                    collect_minimap_markers_system,
                    collect_minimap_air_markers_system,
                    collect_minimap_pressure_markers_system,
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
    ruins: Option<Res<RuinBook>>,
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
    // One box per ruin; keyed by entity so the draw order is stable.
    let mut boxes = BTreeMap::<Entity, (IVec2, IVec2)>::new();
    for (&tile, &ruin) in ruins.iter().flat_map(|book| book.tiles.iter()) {
        let b = boxes.entry(ruin).or_insert((tile, tile));
        *b = (b.0.min(tile), b.1.max(tile));
    }
    m.extend(boxes.values().map(|&(lo, hi)| MinimapMarker {
        kind: MinimapMarkerKind::Ruin,
        a: lo.as_vec2(),
        b: (hi + IVec2::ONE).as_vec2(),
    }));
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
    let Some(pic) = air.as_deref().filter(|_| air_on) else {
        if !out.0.is_empty() {
            out.0.clear();
        }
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

/// One band per switched-on pressure and district. Each district is split into three columns so
/// combined layers sit side by side instead of mixing colours.
pub fn collect_minimap_pressure_markers_system(
    lens: Res<GrowthLensState>,
    districts: Option<Res<DistrictBook>>,
    pressure: Option<Res<DevelopmentPressureBook>>,
    mut out: ResMut<MinimapPressureMarkers>,
) {
    if !GrowthUsage::ALL.iter().any(|u| lens.shows(*u)) {
        if !out.0.is_empty() {
            out.0.clear();
        }
        return;
    }
    let mut m = Vec::new();
    if let (Some(districts), Some(pressure)) = (districts, pressure) {
        let mut ids: Vec<_> = districts.districts.keys().collect();
        ids.sort_by(|a, b| a.0.cmp(&b.0));
        for id in ids {
            let (Some(district), Some(p)) = (districts.districts.get(id), pressure.by_district.get(id)) else {
                continue;
            };
            let rect = Some(&district.ring)
                .filter(|ring| ring.len() >= 3)
                .and_then(|ring| ring_bounds(ring))
                .unwrap_or(district.tile_rect);
            let (min, max) = (rect.min.as_vec2(), rect.max.as_vec2());
            let third = (max.x - min.x) / 3.0;
            for (column, usage) in GrowthUsage::ALL.into_iter().enumerate() {
                if !lens.shows(usage) {
                    continue;
                }
                let value = match usage {
                    GrowthUsage::Homes => p.residential,
                    GrowthUsage::Shops => p.commercial,
                    GrowthUsage::Industry => p.industrial,
                };
                let a = Vec2::new(min.x + third * column as f32, min.y);
                let level = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                m.push(MinimapMarker {
                    kind: MinimapMarkerKind::Pressure { usage, level },
                    a,
                    b: Vec2::new(a.x + third, max.y),
                });
            }
        }
    }
    if out.0 != m {
        out.0 = m;
    }
}

/// Trim an area marker to the shown world rect, so a district that runs past the view still draws.
fn clip_area_marker(mk: &MinimapMarker, shown: Rect) -> Option<MinimapMarker> {
    let a = mk.a.max(shown.min);
    let b = mk.b.min(shown.max);
    (a.x < b.x && a.y < b.y).then_some(MinimapMarker { kind: mk.kind, a, b })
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
        MinimapMarkerKind::Site { .. } | MinimapMarkerKind::Ruin | MinimapMarkerKind::Pressure { .. } => {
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

pub(crate) fn marker_colour(kind: MinimapMarkerKind) -> Color {
    match kind {
        MinimapMarkerKind::Road => Color::srgb(0.80, 0.74, 0.62),
        MinimapMarkerKind::Rail => Color::srgb(0.30, 0.28, 0.30),
        MinimapMarkerKind::Site { dam: true, .. } => Color::srgb(0.45, 0.45, 0.48),
        MinimapMarkerKind::Site { built: true, .. } => Color::srgb(0.88, 0.86, 0.80),
        MinimapMarkerKind::Site { .. } => Color::srgba(0.95, 0.70, 0.25, 0.85),
        MinimapMarkerKind::Ruin => Color::srgb(0.58, 0.36, 0.26),
        MinimapMarkerKind::Formation { faction: 0 } => Color::srgb(0.25, 0.60, 1.0),
        MinimapMarkerKind::Formation { .. } => Color::srgb(0.95, 0.25, 0.20),
        MinimapMarkerKind::Truck => Color::srgb(1.0, 0.85, 0.25),
        MinimapMarkerKind::AirRadar { ew: true } => Color::srgba(0.20, 0.75, 0.95, 0.22),
        MinimapMarkerKind::AirRadar { ew: false } => Color::srgba(0.35, 0.95, 0.45, 0.28),
        MinimapMarkerKind::AirTrack => Color::srgb(1.0, 0.35, 0.20),
        MinimapMarkerKind::Pressure { usage, level } => {
            // Translucent even at full pressure so the painted streets show through.
            let alpha = 0.12 + 0.43 * f32::from(level) / 255.0;
            match usage {
                GrowthUsage::Homes => Color::srgba(0.30, 0.85, 0.35, alpha),
                GrowthUsage::Shops => Color::srgba(0.30, 0.55, 1.0, alpha),
                GrowthUsage::Industry => Color::srgba(1.0, 0.65, 0.10, alpha),
            }
        }
    }
}

/// Place the pooled marker nodes from [`MinimapMarkers`] (image-local px; the layer mirrors and
/// rotates with the image).
#[allow(clippy::too_many_arguments)]
pub fn sync_minimap_marker_nodes_system(
    mut commands: Commands,
    markers: Res<MinimapMarkers>,
    overlays: (Res<MinimapAirMarkers>, Res<MinimapPressureMarkers>),
    shell: Res<MinimapShellState>,
    map_views: Res<MapViewInstances>,
    view: (Res<MinimapRenderTargetRegistry>, Res<MinimapCompositorState>, Res<WorldGenParams>),
    layer: Query<(Entity, Option<&Children>), With<MinimapMarkerLayer>>,
    mut nodes: Query<(&mut Node, &mut BackgroundColor, &mut Visibility, &mut UiTransform), With<MinimapMarkerNode>>,
) {
    let (registry, compositor, params) = view;
    let (air_markers, pressure_markers) = overlays;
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
    // Inset a hair so a clipped corner still passes the inclusive `uv.contains` after rounding.
    let shown = Rect::from_corners(uv.min * Vec2::new(ww, wh), uv.max * Vec2::new(ww, wh)).inflate(-0.01);
    let bands: Vec<_> = pressure_markers.0.iter().filter_map(|mk| clip_area_marker(mk, shown)).collect();
    let boxes: Vec<_> = bands
        .iter()
        .chain(markers.0.iter())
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
    fn an_empty_world_has_no_markers() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<MinimapMarkers>()
            .init_resource::<MinimapAirMarkers>()
            .insert_resource(super::super::air_defense_hud::AirLensState { minimap_air: true, ..Default::default() })
            .add_systems(Update, (collect_minimap_markers_system, collect_minimap_air_markers_system));
        app.update();
        assert!(app.world().resource::<MinimapMarkers>().0.is_empty());
        assert!(app.world().resource::<MinimapAirMarkers>().0.is_empty());
    }

    #[test]
    fn air_markers_go_when_the_air_picture_does() {
        let mut app = App::new();
        app.insert_resource(super::super::air_defense_hud::AirLensState { minimap_air: true, ..Default::default() })
            .insert_resource(MinimapAirMarkers(vec![MinimapMarker {
                kind: MinimapMarkerKind::AirTrack,
                a: Vec2::ONE,
                b: Vec2::ONE,
            }]))
            .add_systems(Update, collect_minimap_air_markers_system);
        app.update();
        assert!(app.world().resource::<MinimapAirMarkers>().0.is_empty());
    }

    #[test]
    fn pressure_bands_follow_the_switches_and_reset() {
        use crate::strategic::settlement::{DevelopmentPressure, DistrictId, DistrictRecord, TownId, ZoningClass};
        let id = DistrictId("d".into());
        let mut districts = DistrictBook::default();
        districts.districts.insert(
            id.clone(),
            DistrictRecord {
                id: id.clone(),
                town_id: TownId("t".into()),
                name: "d".into(),
                tile_rect: IRect::from_corners(IVec2::ZERO, IVec2::new(30, 30)),
                zoning_default: ZoningClass::Residential,
                ring: Vec::new(),
                style_rules: Default::default(),
                site_ids: Vec::new(),
            },
        );
        let mut pressure = DevelopmentPressureBook::default();
        pressure.by_district.insert(id, DevelopmentPressure { residential: 1.0, commercial: 0.5, industrial: 0.0 });
        let mut app = App::new();
        app.insert_resource(districts)
            .insert_resource(pressure)
            .init_resource::<GrowthLensState>()
            .init_resource::<MinimapPressureMarkers>()
            .add_systems(Update, collect_minimap_pressure_markers_system);
        app.update();
        assert!(app.world().resource::<MinimapPressureMarkers>().0.is_empty());

        app.world_mut().resource_mut::<GrowthLensState>().industry = true;
        app.update();
        let alone = app.world().resource::<MinimapPressureMarkers>().0.clone();
        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].a, Vec2::new(20.0, 0.0));

        app.world_mut().resource_mut::<GrowthLensState>().homes = true;
        app.update();
        assert_eq!(app.world().resource::<MinimapPressureMarkers>().0.len(), 2);

        *app.world_mut().resource_mut::<GrowthLensState>() = GrowthLensState::default();
        app.update();
        assert!(app.world().resource::<MinimapPressureMarkers>().0.is_empty());
    }

    #[test]
    fn district_past_the_view_edge_is_trimmed_not_dropped() {
        let kind = MinimapMarkerKind::Pressure { usage: GrowthUsage::Homes, level: 255 };
        let mk = MinimapMarker { kind, a: Vec2::splat(-10.0), b: Vec2::splat(10.0) };
        let shown = Rect::from_corners(Vec2::ZERO, Vec2::splat(100.0));
        let cut = clip_area_marker(&mk, shown).expect("overlaps");
        assert_eq!((cut.a, cut.b), (Vec2::ZERO, Vec2::splat(10.0)));
        assert!(clip_area_marker(&mk, Rect::from_corners(Vec2::splat(20.0), Vec2::splat(30.0))).is_none());
    }

    #[test]
    fn a_ruin_gives_one_marker_and_a_cleared_one_none() {
        let mut book = RuinBook::default();
        for tile in [IVec2::new(4, 4), IVec2::new(5, 4)] {
            book.tiles.insert(tile, Entity::PLACEHOLDER);
        }
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<MinimapMarkers>()
            .insert_resource(book)
            .add_systems(Update, collect_minimap_markers_system);
        app.update();
        assert_eq!(
            app.world().resource::<MinimapMarkers>().0,
            vec![MinimapMarker { kind: MinimapMarkerKind::Ruin, a: Vec2::new(4.0, 4.0), b: Vec2::new(6.0, 5.0) }]
        );

        app.world_mut().resource_mut::<RuinBook>().tiles.clear();
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
        app.update();
        assert!(app.world().resource::<MinimapMarkers>().0.is_empty());
    }

    #[test]
    fn off_map_marker_is_skipped() {
        let to_px = |_w: Vec2| None;
        let mk = MinimapMarker { kind: MinimapMarkerKind::Truck, a: Vec2::ZERO, b: Vec2::ZERO };
        assert!(marker_box(&mk, &to_px, 1.0).is_none());
    }
}
