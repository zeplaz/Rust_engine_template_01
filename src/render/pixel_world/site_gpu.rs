//! GPU instance rows for repeated site windows and untextured equipment boxes.
//!
//! Presentation only. The CPU site mesh stays complete until [`PixelWorldSiteGpuReady`].
//! After that, [`sync_pixel_world_sites`] publishes these rows and leaves the repeated
//! quads out of the baked mesh.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::prelude::*;
use bevy::render::extract_resource::ExtractResource;
use bytemuck::{Pod, Zeroable};

/// One repeated window quad or equipment box.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuSiteInstance {
    /// World origin xyz, kind (0 quad, 1 box).
    pub origin_kind: [f32; 4],
    /// Quad edge U or box size xyz. Publication writes the light table index to w.
    pub extent: [f32; 4],
    /// Quad edge V, or box side colour rgb.
    pub edge_or_side: [f32; 4],
    /// Quad colour, or box top colour.
    pub color: [f32; 4],
}

impl GpuSiteInstance {
    /// Moving boxes are opaque. Their two alpha lanes carry signed travel and lift.
    /// Even kinds travel on X, odd on Z. See pixel_world_site.wgsl.
    pub(super) fn moving_box(lo: Vec3, hi: Vec3, rgb: [f32; 3], drive: super::equipment_kits::Drive, travel: Vec2, lift: f32) -> Self {
        use super::equipment_kits::Drive;
        let mut row = Self::open_box(lo, hi, [rgb[0], rgb[1], rgb[2], lift],
            [rgb[0] * 0.76, rgb[1] * 0.76, rgb[2] * 0.76, 0.0]);
        let along_z = travel.y.abs() > travel.x.abs();
        row.origin_kind[3] = match drive {
            Drive::Bridge => 2.0, Drive::Rope => 4.0, Drive::Suspended => 6.0, Drive::Belt => 8.0,
        } + if along_z { 1.0 } else { 0.0 };
        row.edge_or_side[3] = if along_z { -travel.y } else { travel.x };
        row
    }

    pub(super) fn excursion(&self) -> Vec3 {
        let kind = self.origin_kind[3] as u32;
        if kind < 2 { return Vec3::ZERO; }
        let axis = if kind % 2 == 0 { Vec3::X } else { Vec3::Z };
        axis * self.edge_or_side[3] + Vec3::Y * self.color[3]
    }

    pub fn quad(corners: [Vec3; 4], color: [f32; 4]) -> Self {
        let u = corners[1] - corners[0];
        let v = corners[3] - corners[0];
        Self {
            origin_kind: [corners[0].x, corners[0].y, corners[0].z, 0.0],
            extent: [u.x, u.y, u.z, 0.0],
            edge_or_side: [v.x, v.y, v.z, 0.0],
            color,
        }
    }

    pub fn open_box(lo: Vec3, hi: Vec3, top: [f32; 4], side: [f32; 4]) -> Self {
        let size = hi - lo;
        Self {
            origin_kind: [lo.x, lo.y, lo.z, 1.0],
            extent: [size.x, size.y, size.z, 0.0],
            edge_or_side: [side[0], side[1], side[2], side[3]],
            color: top,
        }
    }
}

/// Main-world publish of unlit geometry and independently versioned lighting.
/// submit_site_visibility owns geometry and light masks. advance_kit_motion
/// fills just the working-time lane after those masks are published.
#[derive(Resource, Clone, Debug, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct PixelWorldSiteGpuFrame {
    pub rows: Arc<Vec<GpuSiteInstance>>,
    pub revision: u64,
    /// One [powered, glow eligible, working seconds, reserved] per section in draw-book order.
    pub lights: Arc<Vec<[f32; 4]>>,
    pub light_revision: u64,
    /// [unpowered dim, powered window glow, reserved, reserved] per frame.
    pub daylight: [f32; 4],
    pub active: bool,
}

#[derive(Default)]
pub(crate) struct KitClocks {
    layout: Option<u64>,
    last: Option<f32>,
    sites: std::collections::HashMap<Entity, (f32, Vec<usize>)>,
}

/// Only sections carrying a drive need a clock. No instance geometry is rewritten.
pub(crate) fn advance_kit_motion(
    book: Res<super::site_submit::PixelWorldSiteDrawBook>,
    operating: Option<Res<crate::presentation::SiteOperatingFrame>>,
    time: Option<Res<crate::systems::sim_control::SimVisualTime>>,
    motion: Option<Res<crate::gui::ReducedMotionSettings>>,
    mut frame: ResMut<PixelWorldSiteGpuFrame>,
    mut clocks: Local<KitClocks>,
) {
    let now = time.as_deref().map_or(0.0, |t| t.secs);
    let dt = clocks.last.replace(now).map_or(0.0, |last| {
        (now - last).rem_euclid(crate::systems::sim_control::SIM_VISUAL_WRAP_S)
    });
    if !frame.active || frame.lights.len() != book.live.len() {
        clocks.layout = None;
        return;
    }
    if clocks.layout != Some(book.revision) {
        for (_, indices) in clocks.sites.values_mut() {
            indices.clear();
        }
        for (i, section) in book.live.iter().enumerate() {
            if section.rows.iter().any(|r| r.origin_kind[3] >= 2.0) {
                clocks.sites.entry(section.site).or_default().1.push(i);
            }
        }
        clocks.sites.retain(|_, (_, indices)| !indices.is_empty());
        clocks.layout = Some(book.revision);
    }
    if clocks.sites.is_empty() { return; }
    if !super::motion_still(motion.as_deref()) && dt > 0.0 {
        for row in operating.iter().flat_map(|f| &f.rows) {
            let Some((secs, indices)) = clocks.sites.get_mut(&row.entity) else { continue };
            if row.built && !row.incident && row.phase == crate::presentation::VisualActionPhase::Work
                && frame.lights[indices[0]][0] > 0.0
            {
                if let Some(load) = row.load.filter(|v| v.is_finite() && *v > 0.0) {
                    *secs = (*secs + dt * load.min(1.0)) % 24.0;
                }
            }
        }
    }
    let mut changed = false;
    for (secs, indices) in clocks.sites.values() {
        for &i in indices {
            if frame.lights[i][2] != *secs {
                Arc::make_mut(&mut frame.lights)[i][2] = *secs;
                changed = true;
            }
        }
    }
    if changed { frame.light_revision = frame.light_revision.wrapping_add(1); }
}

impl Default for PixelWorldSiteGpuFrame {
    fn default() -> Self {
        Self {
            rows: Arc::new(Vec::new()),
            revision: 0,
            lights: Arc::new(Vec::new()),
            light_revision: 0,
            daylight: [1.0, 0.0, 0.0, 0.0],
            active: false,
        }
    }
}

impl PixelWorldSiteGpuFrame {
    pub(super) fn publish_rows(&mut self, rows: Vec<GpuSiteInstance>) -> bool {
        if self.rows.as_slice() == rows.as_slice() {
            return false;
        }
        self.active = !rows.is_empty();
        self.rows = Arc::new(rows);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub(super) fn publish_lights(&mut self, lights: Vec<[f32; 4]>) {
        if self.lights.as_slice() != lights.as_slice() {
            self.lights = Arc::new(lights);
            self.light_revision = self.light_revision.wrapping_add(1);
        }
    }
}

/// Render world sets this when the site instance pipeline is ready.
#[derive(Resource, Clone, Default)]
pub struct PixelWorldSiteGpuReady(pub Arc<AtomicBool>);

impl PixelWorldSiteGpuReady {
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub fn set(&self, ready: bool) {
        self.0.store(ready, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_instance_is_four_vec4_lanes() {
        assert_eq!(std::mem::size_of::<GpuSiteInstance>(), 64);
    }

    #[test]
    fn kit_parts_move_only_while_the_plant_is_powered_and_working() {
        use crate::presentation::{SiteOperatingFrame, SiteOperatingRow, VisualActionPhase};
        use crate::systems::sim_control::SimVisualTime;
        use super::super::site_submit::{PixelWorldSiteDrawBook, SiteLiveChunk};
        let mut app = App::new();
        let site = app.world_mut().spawn_empty().id();
        let belt = GpuSiteInstance::moving_box(
            Vec3::ZERO, Vec3::ONE, [0.5; 3], super::super::equipment_kits::Drive::Belt, Vec2::X, 0.0,
        );
        let section = SiteLiveChunk {
            site,
            chunk: IVec2::ZERO,
            min: Vec3::ZERO,
            max: Vec3::ONE,
            rows: vec![belt].into(),
            phase: crate::strategic::SiteConstructionPhase::Operational,
            light_center: Vec2::ZERO,
            vertices: 0,
            triangles: 0,
            roof_triangles: 0,
        };
        let row = SiteOperatingRow {
            entity: site,
            catalog_id: None,
            package_revision: None,
            planned_bounds: (IVec2::ZERO, UVec2::ONE),
            phase: VisualActionPhase::Work,
            load: Some(0.5),
            incident: false,
            built: true,
            quarter_turns: 0,
            mirror_x: false,
            origin: Vec2::ZERO,
            look_origin: Vec2::ZERO,
            tiles: Vec::new(),
            roof_m: 0.0,
            powerhouse: false,
            downstream: IVec2::ZERO,
            broken: Vec::new(),
            backup: default(),
        };
        app.insert_resource(PixelWorldSiteDrawBook { live: vec![section], ..default() })
            .insert_resource(PixelWorldSiteGpuFrame { lights: Arc::new(vec![[1.0, 1.0, 0.0, 0.0]]), active: true, ..default() })
            .insert_resource(SiteOperatingFrame { rows: vec![row], revision: 1 })
            .init_resource::<SimVisualTime>()
            .init_resource::<crate::gui::ReducedMotionSettings>()
            .add_systems(Update, advance_kit_motion);
        app.update();
        // Seconds the parts moved over one step of the presentation clock.
        let step = |app: &mut App| {
            let secs = |app: &App| app.world().resource::<PixelWorldSiteGpuFrame>().lights[0][2];
            let before = secs(app);
            app.world_mut().resource_mut::<SimVisualTime>().secs += 2.0;
            app.update();
            secs(app) - before
        };
        assert_eq!(step(&mut app), 1.0, "half load runs at half speed");
        app.update();
        assert_eq!(app.world().resource::<PixelWorldSiteGpuFrame>().lights[0][2], 1.0, "a paused clock holds it");
        app.world_mut().resource_mut::<SiteOperatingFrame>().rows[0].incident = true;
        assert_eq!(step(&mut app), 0.0, "an incident stops it");
        app.world_mut().resource_mut::<SiteOperatingFrame>().rows[0].incident = false;
        app.world_mut().resource_mut::<PixelWorldSiteGpuFrame>().lights = Arc::new(vec![[0.0, 0.0, 1.0, 0.0]]);
        assert_eq!(step(&mut app), 0.0, "without power it stands where it was");
        app.world_mut().resource_mut::<PixelWorldSiteGpuFrame>().lights = Arc::new(vec![[1.0, 1.0, 1.0, 0.0]]);
        app.world_mut().resource_mut::<crate::gui::ReducedMotionSettings>().enabled = true;
        assert_eq!(step(&mut app), 0.0, "reduced motion holds it");
        app.world_mut().resource_mut::<crate::gui::ReducedMotionSettings>().enabled = false;
        assert_eq!(step(&mut app), 1.0, "and it goes on from there");
    }

    #[test]
    fn a_quad_keeps_its_first_three_corners() {
        let corners = [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(2.0, 2.0, 3.0),
            Vec3::new(2.0, 4.0, 3.0),
            Vec3::new(1.0, 4.0, 3.0),
        ];
        let row = GpuSiteInstance::quad(corners, [1.0, 0.5, 0.25, 1.0]);
        let origin = Vec3::from_slice(&row.origin_kind[..3]);
        let u = Vec3::from_slice(&row.extent[..3]);
        let v = Vec3::from_slice(&row.edge_or_side[..3]);
        assert_eq!(origin, corners[0]);
        assert_eq!(origin + u, corners[1]);
        assert_eq!(origin + v, corners[3]);
        assert_eq!(origin + u + v, corners[2]);
    }
}
