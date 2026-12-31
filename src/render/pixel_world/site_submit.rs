//! Independent site-chunk submission, camera visibility, and instance culling.
//!
//! Geometry stays cached per chunk. This module publishes those chunks, hides the ones the
//! camera cannot see, and leaves individual window and equipment culling to GPU compute.
//! Vertical bounds come from the chunk mesh and its instances, so a tall stack stays submitted
//! when its ground footprint is off screen.

use bevy::prelude::*;

use super::camera::PixelWorldCameraFrame;
use super::site_gpu::GpuSiteInstance;
use super::terrain::MeshBuf;
use crate::render::culling::FrustumPlanes;
use crate::strategic::SiteConstructionPhase;

/// One cached site section ready to draw. `chunk` `(i32::MIN, i32::MIN)` is the site extras mesh.
#[derive(Clone)]
pub(crate) struct SiteLiveChunk {
    pub site: Entity,
    pub chunk: IVec2,
    pub min: Vec3,
    pub max: Vec3,
    pub rows: std::sync::Arc<Vec<GpuSiteInstance>>,
    pub phase: SiteConstructionPhase,
    /// Footprint centre used when the power book has no supply row.
    pub light_center: Vec2,
    pub vertices: u32,
    pub triangles: u32,
    pub roof_triangles: u32,
}

/// Mesh upload for one section. Written by site sync, consumed by the mesh publisher.
#[derive(Clone)]
pub(crate) struct SiteChunkUpload {
    pub site: Entity,
    pub chunk: IVec2,
    pub mesh: MeshBuf,
    pub mesh_rev: u64,
}

/// Main-world publish of live site sections. Single writer: site mesh sync.
#[derive(Resource, Default)]
pub(crate) struct PixelWorldSiteDrawBook {
    pub revision: u64,
    pub clear: bool,
    pub live: Vec<SiteLiveChunk>,
    pub uploads: Vec<SiteChunkUpload>,
}

/// Marker on one submitted site section.
#[derive(Component, Clone, Copy, Debug)]
pub struct PixelWorldSiteChunk {
    pub site: Entity,
    pub chunk: IVec2,
}

/// Window mask stored beside an unlit glass colour. The shader applies night glow.
pub(crate) const WINDOW_MARK_Y: f32 = -2.0;
/// Roof-light mask. The shader scales the baked lamp colour by night glow.
pub(crate) const ROOF_LIGHT_MARK_Y: f32 = -3.0;
/// Marks an illuminated sign; the other coordinate is its share of power.
pub(crate) const SIGN_MARK_Y: f32 = -4.0;

/// Pack zoom fade with night dim and window glow. Fade stays in the low 10 bits.
#[must_use]
pub(crate) fn site_light_tag(fade: u32, dim: f32, glow: f32) -> u32 {
    let dim = (dim.clamp(0.0, 1.0) * 255.0).round() as u32;
    let glow = (glow.clamp(0.0, 1.0) * 255.0).round() as u32;
    (fade & 1023) | (dim << 10) | (glow << 18)
}

/// World frustum of the recorded PixelWorld camera, including near and far.
#[must_use]
pub(crate) fn camera_frustum(cam: &PixelWorldCameraFrame) -> Option<FrustumPlanes> {
    if !cam.active || cam.tan_half_fov <= 0.0 || cam.aspect <= 0.0 {
        return None;
    }
    let focus = Vec3::new(cam.focus.x, cam.focus_height, -cam.focus.y);
    let distance = cam.eye.distance(focus).max(1.0);
    let near = (distance * 0.01).clamp(0.2, 5.0);
    let far = distance * 6.0 + 600.0;
    let fov = 2.0 * cam.tan_half_fov.atan();
    let view = Mat4::from_rotation_translation(cam.rotation, cam.eye).inverse();
    let proj = bevy::math::proj::perspective(fov, cam.aspect.max(1e-3), near, far);
    Some(FrustumPlanes::from_view_proj(proj * view))
}

/// Conservative visibility of a world AABB. `pad` keeps a grazing face submitted.
#[must_use]
pub(crate) fn aabb_visible(frustum: FrustumPlanes, min: Vec3, max: Vec3, pad: f32) -> bool {
    let pad = Vec3::splat(pad.max(0.0));
    frustum.contains_aabb(min - pad, max + pad)
}

/// Bounds of a mesh, or `None` when it has no vertices.
#[must_use]
pub(crate) fn mesh_bounds(buf: &MeshBuf) -> Option<(Vec3, Vec3)> {
    let mut iter = buf.positions.iter();
    let first = iter.next()?;
    let mut min = Vec3::from_array(*first);
    let mut max = min;
    for p in iter {
        let p = Vec3::from_array(*p);
        min = min.min(p);
        max = max.max(p);
    }
    Some((min, max))
}

/// Bounds of one window quad or equipment box.
#[must_use]
pub(crate) fn instance_bounds(row: &GpuSiteInstance) -> (Vec3, Vec3) {
    let origin = Vec3::from_array([row.origin_kind[0], row.origin_kind[1], row.origin_kind[2]]);
    if row.origin_kind[3] < 0.5 {
        let u = Vec3::from_array([row.extent[0], row.extent[1], row.extent[2]]);
        let v = Vec3::from_array([row.edge_or_side[0], row.edge_or_side[1], row.edge_or_side[2]]);
        let corners = [origin, origin + u, origin + v, origin + u + v];
        let mut min = corners[0];
        let mut max = corners[0];
        for p in corners {
            min = min.min(p);
            max = max.max(p);
        }
        (min, max)
    } else {
        let size = Vec3::from_array([row.extent[0], row.extent[1], row.extent[2]]);
        let sweep = row.excursion();
        (origin + sweep.min(Vec3::ZERO), origin + size + sweep.max(Vec3::ZERO))
    }
}

/// Union bounds of a section mesh and its instances.
#[must_use]
pub(crate) fn section_bounds(buf: &MeshBuf, rows: &[GpuSiteInstance]) -> (Vec3, Vec3) {
    let mut bounds = mesh_bounds(buf);
    for row in rows {
        let (min, max) = instance_bounds(row);
        bounds = Some(match bounds {
            Some((lo, hi)) => (lo.min(min), hi.max(max)),
            None => (min, max),
        });
    }
    bounds.unwrap_or((Vec3::ZERO, Vec3::ZERO))
}

/// Reference for shader lighting tests.
#[cfg(test)]
#[must_use]
pub(crate) fn lit_instance(mut row: GpuSiteInstance, dim: f32, glow: f32) -> GpuSiteInstance {
    if row.origin_kind[3] < 0.5 {
        let mask = row.color[3].clamp(0.0, 1.0);
        let glass = Vec3::new(0.12, 0.2, 0.26) * dim + Vec3::new(1.0, 0.75, 0.34) * mask * glow;
        row.color = [glass.x, glass.y, glass.z, 1.0];
    } else {
        for c in row.color.iter_mut().take(3) {
            *c *= dim;
        }
        for c in row.edge_or_side.iter_mut().take(3) {
            *c *= dim;
        }
    }
    row
}

/// Instances whose own bounds meet the frustum.
#[cfg(test)]
pub(crate) fn visible_instances(
    rows: &[GpuSiteInstance],
    frustum: Option<FrustumPlanes>,
    dim: f32,
    glow: f32,
    out: &mut Vec<GpuSiteInstance>,
) -> u32 {
    let mut culled = 0;
    for row in rows {
        let (min, max) = instance_bounds(row);
        if frustum.is_some_and(|f| !aabb_visible(f, min, max, 0.15)) {
            culled += 1;
            continue;
        }
        out.push(lit_instance(*row, dim, glow));
    }
    culled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_looking_at(focus: Vec2) -> PixelWorldCameraFrame {
        let eye = Vec3::new(focus.x, 40.0, -focus.y + 40.0);
        let target = Vec3::new(focus.x, 0.0, -focus.y);
        let rotation = Transform::from_translation(eye).looking_at(target, Vec3::Y).rotation;
        PixelWorldCameraFrame {
            active: true,
            eye,
            rotation,
            tan_half_fov: (32.0_f32.to_radians() * 0.5).tan(),
            aspect: 1.6,
            px_per_tile: 8.0,
            focus,
            focus_height: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn resident_rows_survive_pan_and_relight_then_clear_on_removal() {
        use super::super::{
            layers::submit_site_visibility, measure::PixelWorldMeasure,
            power_lights::BuildingPowerLights, site_gpu::PixelWorldSiteGpuFrame,
        };
        use crate::render::PowerNightDistrictPresentation;
        let mut app = App::new();
        let site = app.world_mut().spawn_empty().id();
        let section = |x| SiteLiveChunk {
            site,
            chunk: IVec2::new(x, 0),
            min: Vec3::ZERO,
            max: Vec3::ONE,
            rows: vec![GpuSiteInstance::open_box(
                Vec3::ZERO, Vec3::ONE, [1.0; 4], [0.5; 4],
            )].into(),
            phase: SiteConstructionPhase::Operational,
            light_center: Vec2::ZERO,
            vertices: 0,
            triangles: 0,
            roof_triangles: 0,
        };
        app.insert_resource(PixelWorldSiteDrawBook {
            live: vec![section(0), section(1)],
            ..default()
        })
        .insert_resource(frame_looking_at(Vec2::ZERO))
        .init_resource::<PixelWorldSiteGpuFrame>()
        .init_resource::<PixelWorldMeasure>()
        .init_resource::<BuildingPowerLights>()
        .init_resource::<PowerNightDistrictPresentation>()
        .add_systems(Update, submit_site_visibility);
        app.update();
        let before = app.world().resource::<PixelWorldSiteGpuFrame>().clone();
        assert_eq!(before.rows.len(), 2);
        assert_eq!(before.rows[1].extent[3], 1.0);
        assert_eq!(before.lights.len(), 2);
        app.insert_resource(frame_looking_at(Vec2::splat(500.0)));
        app.update();
        assert_eq!(app.world().resource::<PixelWorldMeasure>().site_row_copies_frame, 0);
        app.world_mut().resource_mut::<PowerNightDistrictPresentation>().night_factor = 1.0;
        app.update();
        let after = app.world().resource::<PixelWorldSiteGpuFrame>();
        assert!(std::sync::Arc::ptr_eq(&before.rows, &after.rows));
        assert_eq!(before.revision, after.revision);
        assert_eq!(before.light_revision, after.light_revision);
        assert!(std::sync::Arc::ptr_eq(&before.lights, &after.lights));
        assert_eq!(after.lights[1], [1.0, 1.0, 0.0, 0.0]);
        assert!(after.daylight[1] > before.daylight[1]);
        assert_eq!(app.world().resource::<PixelWorldMeasure>().site_row_copies_frame, 0);
        {
            let mut district = app.world_mut().resource_mut::<PowerNightDistrictPresentation>();
            district.dark_world_xy.push(Vec2::ZERO);
            district.revision += 1;
        }
        app.update();
        let outage = app.world().resource::<PixelWorldSiteGpuFrame>();
        assert_ne!(outage.light_revision, before.light_revision);
        assert_eq!(outage.lights[1], [0.0; 4]);
        assert!(std::sync::Arc::ptr_eq(&before.rows, &outage.rows));
        app.insert_resource(PixelWorldSiteDrawBook { revision: 1, ..default() });
        app.update();
        let cleared = app.world().resource::<PixelWorldSiteGpuFrame>();
        assert!(!cleared.active && cleared.rows.is_empty() && cleared.lights.is_empty());
    }

    #[test]
    fn vertical_bounds_decide_visibility() {
        let cam = frame_looking_at(Vec2::ZERO);
        let frustum = camera_frustum(&cam).expect("active camera");
        let focus = Vec3::new(0.0, 1.0, 0.0);
        assert!(aabb_visible(frustum, focus - Vec3::splat(2.0), focus + Vec3::splat(2.0), 0.0));
        let behind = Vec3::new(0.0, 0.0, 90.0);
        assert!(!aabb_visible(frustum, behind, behind + Vec3::splat(4.0), 0.0));
        // The centre ray from (0, 40, 40) crosses z=20 at y=20.
        // The base is below the bottom edge, but the stack spans that ray.
        let min = Vec3::new(-1.0, 0.0, 19.0);
        let low = Vec3::new(1.0, 0.3, 21.0);
        let tall = Vec3::new(1.0, 28.0, 21.0);
        assert!(!aabb_visible(frustum, min, low, 0.0));
        assert!(aabb_visible(frustum, min, tall, 0.0));
    }

    #[test]
    fn an_instance_behind_the_camera_is_not_submitted() {
        let cam = frame_looking_at(Vec2::ZERO);
        let frustum = camera_frustum(&cam).expect("active camera");
        let behind = GpuSiteInstance::open_box(
            Vec3::new(-2.0, 0.0, 80.0),
            Vec3::new(2.0, 4.0, 84.0),
            [1.0, 1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5, 1.0],
        );
        let mut out = Vec::new();
        let culled = visible_instances(&[behind], Some(frustum), 1.0, 0.0, &mut out);
        assert_eq!(culled, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn night_glow_lights_a_cached_window_without_changing_its_corners() {
        let row = GpuSiteInstance {
            origin_kind: [0.0, 1.0, 0.0, 0.0],
            extent: [1.0, 0.0, 0.0, 0.0],
            edge_or_side: [0.0, 1.0, 0.0, 0.0],
            color: [0.12, 0.2, 0.26, 1.0],
        };
        let lit = lit_instance(row, 1.0, 0.8);
        assert_eq!(lit.origin_kind, row.origin_kind);
        assert!(lit.color[0] > row.color[0]);
    }
}
