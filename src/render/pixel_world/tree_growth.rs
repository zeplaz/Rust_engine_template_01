//! Smooth voxel trees under zoom. A chunk mesh is built for a range of zooms ([`GrowBand`]): it holds
//! every plant any zoom in the range shows, at the largest size the range draws. The vertex shader
//! sizes each plant for the exact zoom, so nothing jumps while zooming, and the mesh is swapped only
//! where both meshes look the same. The zoom travels in [`MeshTag`]: shadow passes bind no material.

use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::terrain::MeshBuf;
use crate::render::world_map_vegetation_mesh::thin_keep_fraction;

const TREE_GROW: &str = "shaders/pixel_world/tree_grow.wesl";
const TREE_GROW_PREPASS: &str = "shaders/pixel_world/tree_grow_prepass.wesl";

/// How fast the drawn density follows the zoom (octaves a second): a plant takes about 0.2 s to grow
/// in or shrink away, however sharp the wheel click.
const GROW_OCTAVES_PER_S: f32 = 3.0;
/// Most the density may lag a fast zoom out (octaves): the wide view must not draw a close view's plants.
const MAX_DENSE_LAG: f32 = 1.0;
/// Fixed-point steps per octave of keep fraction in the mesh tag, and the octave it starts at.
const TAG_STEPS: f32 = 4096.0;
const TAG_OFFSET: f32 = 8.0;

/// Crown / trunk scale for a kept share of sites: fewer plants, bigger ones, so a far forest keeps
/// its cover (1 at full density, ~1.7 at 1/4, ~3 at 1/16, ~5.3 at 1/64).
#[must_use]
pub(crate) fn crown_scale(keep: f32) -> f32 {
    keep.clamp(1e-3, 1.0).powf(-0.4)
}

/// Range of keep fractions one chunk mesh serves: half an octave, with a quarter to spare each side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrowBand(pub i32);

impl GrowBand {
    #[must_use]
    pub fn of(keep: f32) -> Self {
        Self((keep.log2() * 2.0).floor() as i32)
    }

    /// Fewest plants of the range: the mesh is built at the size they have here.
    #[must_use]
    pub fn lo(self) -> f32 {
        (self.0 as f32 * 0.5 - 0.25).exp2()
    }

    /// Most plants of the range: the mesh holds every site ranked below this.
    #[must_use]
    pub fn hi(self) -> f32 {
        (self.0 as f32 * 0.5 + 0.75).exp2()
    }

    /// What the shader reads: the keep fraction shown and the one the mesh was built at.
    #[must_use]
    pub fn tag(self, keep: f32) -> u32 {
        let fixed = |k: f32| ((k.log2() + TAG_OFFSET) * TAG_STEPS).round().clamp(0.0, 65_535.0) as u32;
        fixed(keep) | fixed(self.lo()) << 16
    }
}

/// The density on screen: eases toward the zoom, and keeps its band until it leaves it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShownGrowth(Option<(f32, GrowBand)>);

impl ShownGrowth {
    /// Follow the zoom for `dt` seconds (the first call goes straight there).
    pub fn follow(&mut self, px_per_tile: f32, dt: f32) -> (f32, GrowBand) {
        let target = thin_keep_fraction(px_per_tile);
        let next = match self.0 {
            None => (target, GrowBand::of(target)),
            Some((shown, band)) => {
                let (from, to) = (shown.log2(), target.log2());
                let step = GROW_OCTAVES_PER_S * dt.clamp(0.0, 0.1);
                let keep = if (to - from).abs() <= step {
                    target
                } else {
                    (from + (to - from).signum() * step).min(to + MAX_DENSE_LAG).exp2()
                };
                let fits = (band.lo()..=band.hi()).contains(&keep);
                (keep, if fits { band } else { GrowBand::of(keep) })
            }
        };
        self.0 = Some(next);
        next
    }
}

/// One chunk's plants plus, per vertex, what the shader needs to size its plant.
#[derive(Default)]
pub(crate) struct TreeMesh {
    pub buf: MeshBuf,
    /// Foot height and thinning rank (the foot's x and z go in the unused texture coordinates).
    foot: Vec<[f32; 2]>,
}

impl std::ops::Deref for TreeMesh {
    type Target = MeshBuf;
    fn deref(&self) -> &MeshBuf {
        &self.buf
    }
}

impl TreeMesh {
    /// Mark every vertex added since the last call as one plant.
    pub fn end_plant(&mut self, at: Vec2, base: f32, rank: f32) {
        let from = self.foot.len();
        for uv in &mut self.buf.uvs[from..] {
            *uv = [at.x, -at.y];
        }
        self.foot.resize(self.buf.positions.len(), [base, rank]);
    }

    pub fn into_mesh(self) -> Mesh {
        self.buf.into_mesh().with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.foot)
    }
}

/// Lit standard surface whose plants are sized in the vertex shader. No bindings of its own.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct TreeGrowExt {}

impl MaterialExtension for TreeGrowExt {
    fn vertex_shader() -> ShaderRef {
        TREE_GROW.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        TREE_GROW_PREPASS.into()
    }
}

pub type TreeMaterial = ExtendedMaterial<StandardMaterial, TreeGrowExt>;

#[must_use]
pub(crate) fn tree_material() -> TreeMaterial {
    TreeMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.9,
            reflectance: 0.05,
            ..default()
        },
        extension: TreeGrowExt {},
    }
}

pub struct TreeGrowthPlugin;

impl Plugin for TreeGrowthPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TreeMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::world_map_vegetation_mesh::{thin_fade, THIN_FADE_BAND, THIN_KEEP_MAX, THIN_KEEP_MIN};

    /// Size of a plant on screen, as the shader works it out from the tag.
    fn drawn(tag: u32, rank: f32) -> f32 {
        let part = |bits: u32| (bits as f32 / TAG_STEPS - TAG_OFFSET).exp2();
        let (keep, built) = (part(tag & 0xFFFF), part(tag >> 16));
        crown_scale(built) * thin_fade(rank, keep).unwrap_or(0.0) * crown_scale(keep) / crown_scale(built)
    }

    #[test]
    fn swapping_the_mesh_changes_no_plant_on_screen() {
        for step in 0..60 {
            let keep = THIN_KEEP_MIN * (THIN_KEEP_MAX / THIN_KEEP_MIN).powf(step as f32 / 59.0);
            let band = GrowBand::of(keep);
            for near in [GrowBand(band.0 - 1), band, GrowBand(band.0 + 1)] {
                if !(near.lo()..=near.hi()).contains(&keep) {
                    continue;
                }
                assert!(crown_scale(keep) <= crown_scale(near.lo()) * 1.0001, "never larger than its mesh");
                for r in 0..100 {
                    let rank = r as f32 / 100.0;
                    let size = drawn(near.tag(keep), rank);
                    assert!((size - drawn(band.tag(keep), rank)).abs() < 1e-3);
                    assert!(rank < near.hi() || size == 0.0, "a plant the mesh lacks would show");
                }
            }
        }
    }

    #[test]
    fn a_wheel_click_glides_without_a_jump() {
        let mut shown = ShownGrowth::default();
        let mut last = shown.follow(12.0, 0.0);
        let mut swaps = 0;
        for _ in 0..60 {
            let now = shown.follow(9.0, 1.0 / 60.0);
            assert!(now.0 <= last.0, "only ever thins out");
            for r in 0..100 {
                let rank = r as f32 / 100.0;
                let (a, b) = (drawn(last.1.tag(last.0), rank), drawn(now.1.tag(now.0), rank));
                assert!((a - b).abs() < 0.25, "plant {rank} went {a} -> {b}");
            }
            swaps += u32::from(now.1 != last.1);
            last = now;
        }
        assert_eq!(last.0, thin_keep_fraction(9.0), "arrives");
        assert!(swaps <= 2, "{swaps} rebuilds");
        // A long, fast zoom out never keeps the close view's plants on the wide one.
        let (keep, _) = shown.follow(1.5, 1.0 / 60.0);
        assert!(keep <= thin_keep_fraction(1.5) * 2.001, "{keep}");
    }

    #[test]
    fn the_shaders_use_the_same_numbers() {
        for path in [TREE_GROW, TREE_GROW_PREPASS] {
            let src = std::fs::read_to_string(format!("assets/{path}")).unwrap();
            assert!(src.contains(&format!("FADE_BAND: f32 = {THIN_FADE_BAND:?};")), "{path}");
            assert!(src.contains("CROWN_EXPONENT: f32 = -0.4;"), "{path}");
            assert!(src.contains(&format!("/ {TAG_STEPS:?} - {TAG_OFFSET:?}")), "{path}");
        }
    }

    #[test]
    fn every_vertex_knows_its_plant() {
        let mut m = TreeMesh::default();
        for (x, rank) in [(1.0, 0.2), (5.0, 0.7)] {
            m.buf.open_box(Vec3::ZERO, Vec3::ONE, [1.0; 4], [1.0; 4]);
            m.end_plant(Vec2::new(x, 2.0), 3.0, rank);
        }
        let n = m.positions.len();
        assert_eq!((m.uvs[0], m.foot[0]), ([1.0, -2.0], [3.0, 0.2]));
        assert_eq!((m.uvs[n - 1], m.foot[n - 1]), ([5.0, -2.0], [3.0, 0.7]));
        assert_eq!(m.foot.len(), n);
    }
}
