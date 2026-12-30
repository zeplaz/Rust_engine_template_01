//! Diagnostic measures for PixelWorld site drawing.
//!
//! These counters separate CPU frame time from GPU pass time, record cached-mesh copies,
//! and count architectural instances hidden by another site volume. Presentation only.

use bevy::prelude::*;

use super::site_gpu::GpuSiteInstance;
use super::terrain::MeshBuf;

/// Camera motion smaller than this does not change site submission.
pub(crate) const VISIBILITY_MOVE_M: f32 = 0.001;

/// Hide site meshes and instances while leaving the cached geometry in place.
#[must_use]
pub(crate) fn site_draw_disabled() -> bool {
    crate::dev::test_run_instrumentation::env_flag("RUST_ENGINE_NO_SITE_DRAW")
}

/// Cull instances whose centre is behind another site volume. Off unless requested.
#[must_use]
pub(crate) fn site_occlusion_cull() -> bool {
    crate::dev::test_run_instrumentation::env_flag("RUST_ENGINE_SITE_OCCLUSION")
}

/// Turn sun shadow maps off so a second run can price the shadow pass.
#[must_use]
pub(crate) fn shadows_disabled() -> bool {
    crate::dev::test_run_instrumentation::env_flag("RUST_ENGINE_NO_SHADOWS")
}

/// Vertices, triangles, and upward roof triangles in one cached mesh.
#[must_use]
pub(crate) fn mesh_triangle_counts(buf: &MeshBuf) -> (u32, u32, u32) {
    let mut roof = 0u32;
    for tri in buf.indices.chunks_exact(3) {
        let normal = buf.normals.get(tri[0] as usize).copied().unwrap_or([0.0, 1.0, 0.0]);
        if normal[1] > 0.65 {
            roof += 1;
        }
    }
    (buf.positions.len() as u32, (buf.indices.len() / 3) as u32, roof)
}

/// Triangles drawn by one window quad or equipment box.
#[must_use]
pub(crate) fn instance_triangles(row: &GpuSiteInstance) -> u32 {
    if row.origin_kind[3] < 0.5 {
        2
    } else {
        10
    }
}

/// First hit of the segment `origin -> target` against an axis-aligned box, as a fraction of the segment.
#[must_use]
pub(crate) fn segment_hit_aabb(origin: Vec3, target: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let dir = target - origin;
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    for axis in 0..3 {
        let start = origin[axis];
        let delta = dir[axis];
        let lo = min[axis];
        let hi = max[axis];
        if delta.abs() < 1e-8 {
            if start < lo || start > hi {
                return None;
            }
            continue;
        }
        let mut t0 = (lo - start) / delta;
        let mut t1 = (hi - start) / delta;
        if t0 > t1 {
            std::mem::swap(&mut t0, &mut t1);
        }
        tmin = tmin.max(t0);
        tmax = tmax.min(t1);
        if tmin > tmax {
            return None;
        }
    }
    Some(tmin)
}

/// True when another site volume lies on the camera ray before this instance centre.
#[must_use]
pub(crate) fn instance_occluded(
    eye: Vec3,
    center: Vec3,
    own_site: Entity,
    own_chunk: IVec2,
    volumes: &[(Entity, IVec2, Vec3, Vec3)],
) -> bool {
    for (site, chunk, min, max) in volumes {
        if *site == own_site && *chunk == own_chunk {
            continue;
        }
        let Some(hit) = segment_hit_aabb(eye, center, *min, *max) else {
            continue;
        };
        if hit > 1e-4 && hit < 0.98 {
            return true;
        }
    }
    false
}

/// True when the camera pose is close enough that the previous submission still stands.
#[must_use]
pub(crate) fn visibility_pose_unchanged(eye: Vec3, rotation: Quat, focus: Vec2, px_per_tile: f32, prev_eye: Vec3, prev_rotation: Quat, prev_focus: Vec2, prev_px: f32) -> bool {
    eye.distance(prev_eye) <= VISIBILITY_MOVE_M
        && rotation.dot(prev_rotation).abs() >= 1.0 - 1e-5
        && focus.distance(prev_focus) <= VISIBILITY_MOVE_M
        && (px_per_tile - prev_px).abs() <= 1e-4
}

/// Pixel count used for overdraw. A missing or tiny window falls back to the map image.
#[must_use]
pub(crate) fn overdraw_pixels(window: Option<(u32, u32)>, map: Option<(u32, u32)>) -> Option<f32> {
    let pick = |size: (u32, u32)| (size.0 >= 320 && size.1 >= 240).then_some((size.0 * size.1) as f32);
    map.and_then(pick).or_else(|| window.and_then(pick))
}

/// One GPU pass sample read from the render diagnostics store.
#[derive(Clone, Debug, Default)]
pub(crate) struct GpuPassSample {
    pub gpu_exec_ms: f32,
    pub shadow_gpu_ms: f32,
    pub fragment_invocations: f64,
    pub vertex_invocations: f64,
    pub passes: Vec<(String, f32)>,
}

/// Classify render diagnostic paths. `gpu_exec_ms` is the longest pass, because nested
/// timestamps include their children. Shadow cost is the longest shadow pass.
#[must_use]
pub(crate) fn classify_gpu_passes<'a>(rows: impl IntoIterator<Item = (&'a str, f64)>) -> GpuPassSample {
    let mut sample = GpuPassSample::default();
    for (path, value) in rows {
        if path.ends_with("/elapsed_gpu") {
            let ms = value as f32;
            sample.gpu_exec_ms = sample.gpu_exec_ms.max(ms);
            if path.contains("shadow") {
                sample.shadow_gpu_ms = sample.shadow_gpu_ms.max(ms);
            }
            let name = path.trim_start_matches("render/").trim_end_matches("/elapsed_gpu");
            sample.passes.push((name.to_string(), ms));
        } else if path.ends_with("/fragment_shader_invocations") {
            sample.fragment_invocations += value;
        } else if path.ends_with("/vertex_shader_invocations") {
            sample.vertex_invocations += value;
        }
    }
    sample.passes.sort_by(|a, b| b.1.total_cmp(&a.1));
    sample.passes.truncate(12);
    sample
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wall_in_front_of_a_window_occludes_it() {
        let eye = Vec3::new(0.0, 2.0, 10.0);
        let window = Vec3::new(0.0, 2.0, 0.0);
        let volumes = [
            (Entity::from_bits(1), IVec2::ZERO, Vec3::new(-2.0, 0.0, -1.0), Vec3::new(2.0, 4.0, 1.0)),
            (Entity::from_bits(2), IVec2::ZERO, Vec3::new(-2.0, 0.0, 3.0), Vec3::new(2.0, 4.0, 5.0)),
        ];
        assert!(instance_occluded(eye, window, Entity::from_bits(1), IVec2::ZERO, &volumes));
        assert!(!instance_occluded(eye, Vec3::new(0.0, 2.0, 8.0), Entity::from_bits(2), IVec2::ZERO, &volumes));
    }

    #[test]
    fn nested_gpu_passes_keep_the_longest_span() {
        let sample = classify_gpu_passes([
            ("render/main/elapsed_gpu", 8.0),
            ("render/main/shadow/elapsed_gpu", 3.0),
            ("render/main/fragment_shader_invocations", 1000.0),
        ]);
        assert!((sample.gpu_exec_ms - 8.0).abs() < f32::EPSILON);
        assert!((sample.shadow_gpu_ms - 3.0).abs() < f32::EPSILON);
        assert!((sample.fragment_invocations - 1000.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_still_camera_keeps_the_previous_submission() {
        let eye = Vec3::new(4.0, 8.0, 2.0);
        let rotation = Quat::IDENTITY;
        assert!(visibility_pose_unchanged(eye, rotation, Vec2::ZERO, 9.4, eye, rotation, Vec2::ZERO, 9.4));
        assert!(!visibility_pose_unchanged(eye + Vec3::X, rotation, Vec2::ZERO, 9.4, eye, rotation, Vec2::ZERO, 9.4));
    }

    #[test]
    fn overdraw_uses_the_map_image_when_the_window_is_empty() {
        assert_eq!(overdraw_pixels(Some((0, 0)), Some((1280, 720))), Some(921_600.0));
        assert_eq!(overdraw_pixels(Some((1280, 720)), None), Some(921_600.0));
    }

    #[test]
    fn an_upward_triangle_counts_as_roof() {
        let buf = MeshBuf {
            positions: vec![[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 1.0]],
            normals: vec![[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            uvs: vec![[0.0, 0.0]; 3],
            colors: vec![[1.0, 1.0, 1.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            tiles: Vec::new(),
        };
        assert_eq!(mesh_triangle_counts(&buf), (3, 1, 1));
    }
}
