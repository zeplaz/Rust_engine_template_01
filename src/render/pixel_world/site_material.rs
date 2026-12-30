//! Material and zoom detail of the voxel site layer.
//!
//! Every building samples one shared Studio atlas, so one material draws them all. That material
//! is the site layer's own: its shader repeats each finish every 4 m on a single quad per face and
//! fades the finish in from its mean colour as the view zooms in. The fade travels in [`MeshTag`],
//! so zooming rewrites neither the mesh nor the material.

use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::camera::PixelWorldCameraFrame;
use super::layers::PixelWorldSiteLayer;
use super::site_submit::{site_light_tag, PixelWorldSiteChunk};

const SITE_FINISH: &str = "shaders/pixel_world/site_finish.wesl";

/// Pixels per tile from which equipment and connectors draw their full shape.
pub(super) const SHAPE_PX: f32 = 6.0;
/// Pixels per tile at which finishes show their full texture.
pub(super) const FINISH_PX: f32 = 14.0;
/// Pixels per tile from which hit damage is carved out of each piece.
pub(super) const CARVE_PX: f32 = 24.0;
/// Share below a threshold at which a detail level is dropped again, so a zoom resting on the
/// threshold does not rebuild back and forth.
const HYSTERESIS: f32 = 0.9;
/// Fixed-point scale of the fade in the mesh tag.
const TAG_STEPS: f32 = 1024.0;

/// How much of each site the mesh holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum SiteDetail {
    /// One volume per piece and connector.
    #[default]
    Far,
    /// Full shapes with finishes.
    Shaped,
    /// Full shapes with carved damage.
    Carved,
}

impl SiteDetail {
    /// The level for `px` pixels per tile, given the level shown now.
    #[must_use]
    pub fn next(self, px: f32) -> Self {
        let holds = |level: Self, at: f32| px >= if self >= level { at * HYSTERESIS } else { at };
        if holds(Self::Carved, CARVE_PX) {
            Self::Carved
        } else if holds(Self::Shaped, SHAPE_PX) {
            Self::Shaped
        } else {
            Self::Far
        }
    }

    #[must_use]
    pub fn coarse(self) -> bool {
        self == Self::Far
    }
}

/// Share of the full finish texture shown at `px` pixels per tile (0 = mean colour, 1 = texture).
#[must_use]
pub(super) fn finish_fade(px: f32) -> f32 {
    let t = ((px - SHAPE_PX) / (FINISH_PX - SHAPE_PX)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fade_tag(px: f32) -> u32 {
    (finish_fade(px) * TAG_STEPS).round() as u32
}

/// Site extension: the mean colour of every atlas slot.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct SiteFinishExt {
    #[texture(100)]
    pub slot_means: Handle<Image>,
}

impl MaterialExtension for SiteFinishExt {
    fn fragment_shader() -> ShaderRef {
        SITE_FINISH.into()
    }
}

pub type SiteMaterial = ExtendedMaterial<StandardMaterial, SiteFinishExt>;

#[must_use]
pub(super) fn site_material() -> SiteMaterial {
    SiteMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.8,
            reflectance: 0.15,
            ..default()
        },
        extension: SiteFinishExt::default(),
    }
}

/// Hand the site layer the fade for the current zoom.
pub(super) fn sync_site_finish_fade(
    mut commands: Commands,
    cam: Res<PixelWorldCameraFrame>,
    sites: Query<(Entity, Option<&MeshTag>, Option<&SiteChunkLight>), Or<(With<PixelWorldSiteLayer>, With<PixelWorldSiteChunk>)>>,
) {
    let fade = fade_tag(cam.px_per_tile);
    for (e, shown, light) in &sites {
        let (dim, glow) = light.map_or((1.0, 0.0), |light| (light.dim, light.glow));
        let tag = site_light_tag(fade, dim, glow);
        if shown.is_none_or(|t| t.value != tag) {
            commands.entity(e).try_insert(MeshTag::new(tag));
        }
    }
}

/// Night dim and window glow for one site section. Lighting writes this; the mesh stays cached.
#[derive(Component, Clone, Copy, Debug)]
pub struct SiteChunkLight {
    pub dim: f32,
    pub glow: f32,
}

pub struct SiteMaterialPlugin;

impl Plugin for SiteMaterialPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<SiteMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_arrive_before_finishes_and_finishes_fade_in_evenly() {
        assert_eq!(SiteDetail::Far.next(SHAPE_PX - 0.1), SiteDetail::Far);
        assert_eq!(SiteDetail::Far.next(SHAPE_PX), SiteDetail::Shaped);
        assert_eq!(SiteDetail::Shaped.next(CARVE_PX), SiteDetail::Carved);
        assert_eq!(finish_fade(SHAPE_PX), 0.0, "the shape swap shows the mean colour on both sides");
        assert_eq!(finish_fade(FINISH_PX), 1.0);
        let mut last = 0.0;
        for i in 0..=200 {
            let now = finish_fade(SHAPE_PX + (FINISH_PX - SHAPE_PX) * i as f32 / 200.0);
            assert!(now >= last && now - last < 0.02);
            last = now;
        }
    }

    #[test]
    fn a_zoom_resting_on_a_threshold_keeps_its_level() {
        let level = SiteDetail::Far.next(SHAPE_PX);
        assert_eq!(level.next(SHAPE_PX * 0.95), SiteDetail::Shaped);
        assert_eq!(level.next(SHAPE_PX * 0.85), SiteDetail::Far);
        assert_eq!(SiteDetail::Carved.next(CARVE_PX * 0.95), SiteDetail::Carved);
        assert_eq!(SiteDetail::Carved.next(CARVE_PX * 0.85), SiteDetail::Shaped);
    }

    #[test]
    fn the_shader_reads_the_same_tag_scale() {
        let src = std::fs::read_to_string(format!("assets/{SITE_FINISH}")).unwrap();
        assert!(src.contains(&format!("TAG_STEPS: f32 = {TAG_STEPS:?};")));
        assert_eq!(fade_tag(FINISH_PX), TAG_STEPS as u32);
        assert!(src.contains("night_dim"));
        assert!(src.contains("1023u"));
    }
}
