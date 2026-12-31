//! **PixelWorld3D** — the voxel world view (`WorldPresentationKind::PixelWorld3D`, V toggles).
//!
//! Charter: `src/dev/plan_dual_view_pixel_world_v1.md` (consumer under `PIXEL_WORLD_VIEW_SCAFFOLD`).
//!
//! ```text
//! WorldPresentationMode ──▶ which camera renders the map RTT (MainWorldCamera 2D | PixelWorldCamera)
//! ViewProjectionAuthority (WorldMain) ──▶ MapCameraDesiredRes ──▶ PixelWorldCamera (+ Q/E yaw rig)
//! WorldGenDenseTerrainCache + WorldWaterGrid ──▶ PixelWorldTerrainField ──▶ voxel ground / water
//! TileWorldFallbackState.image (the top-down terrain raster) ──▶ ground texture
//! VegetationExtractFrame ──▶ voxel trees     sites ──▶ columns
//! ConstructionVisualRequests ──▶ ghost footprint / massing, draped road + rail ribbons
//! FrontOverlaySources (top-down front builders) ──▶ draped fronts
//! CameraLocalWeatherSample (RO cloud cover + wind) ──▶ cloud deck sheets
//! WeatherPrecipFrame (RO; streaks scattered over the voxel ground footprint) ──▶ rain / snow streaks
//! PixelWorldCameraFrame + field ──▶ SimulationMapPointerGate::world_pick (PointerGateSet::WorldPick)
//! ```
//!
//! One RTT, one camera active per frame, one pose authority, one pick resource (the pointer gate).
//! Nothing here writes sim state or `RepresentationResult`; every layer reads an existing
//! representation. All geometry lives on [`PIXEL_WORLD_RENDER_LAYER`], seen only by
//! [`PixelWorldCamera`].

use bevy::prelude::*;

mod ballistics;
mod dam_look;
mod call_ring;
mod camera;
mod destruction_mask;
mod field;
mod clouds;
mod ground_material;
mod ground_scar;
mod yard_gate_look;
mod yard_lights;
mod yard_look;
mod yards;
mod measure;
mod layers;
mod military;
pub(crate) use military::ShownLook;
pub(crate) mod studio_package;
pub(crate) mod equipment_kits;
mod fire;
mod plant_motion;
mod power;
pub mod power_lights;
pub mod street_lamps;
mod rain;
mod spill_pool;
mod road_mesh;
mod rubble;
mod ruin;
pub(crate) use road_mesh::drawn_half_width;
mod instance_cull;
mod roads;
mod selection_halo;
pub(crate) mod site_gpu;
mod site_material;
pub(crate) mod site_diag;
pub(crate) mod site_submit;
mod terrain;
mod tree_growth;
pub(crate) mod tree_gpu;
mod water_gpu;
pub(crate) use water_gpu::{
    probe_water_sheet, PixelWorldGpuWater, PixelWorldWaterBed, PixelWorldWaterSheet,
};

/// The player's Reduced motion option, read by every view effect that rests under it.
pub(crate) fn motion_still(motion: Option<&crate::gui::ReducedMotionSettings>) -> bool {
    motion.is_some_and(|m| m.enabled)
}

pub use destruction_mask::{
    DestructionMaskBook, DestructionMaskGpu, PresentationUploadRing, MASK_DAMAGED, MASK_DESTROYED,
    MASK_INTACT, PRESENTATION_TIER2_BYTES_BUDGET,
};
pub use ground_material::{PixelWorldGroundMaterial, PixelWorldGroundMaterialHandle};
pub use ground_scar::{pack_scar_u8, GroundScarGpu, GROUND_SCAR_FULL_M};
pub use measure::PixelWorldMeasure;

pub use camera::{
    clamp_pixel_world_zoom, pixel_world_pan_axes, PixelWorldCamera, PixelWorldCameraFrame,
    PixelWorldCameraRig, PIXEL_WORLD_ZOOM_RANGE,
};
pub use field::PixelWorldTerrainField;
#[cfg(test)]
pub(crate) use field::sync_pixel_world_terrain_field;
pub use layers::{ray_hit_site_boxes, DeckProfile, PixelWorldSitePickBoxes, SitePickBox};
pub use instance_cull::GroundCullRect;
pub(crate) use roads::vehicle_draw_heading;
pub use roads::{ray_hit_road_decks, PixelWorldRoadSurface, RoadSurfaceSeg};

/// Render layer of every voxel-view entity (camera, sun, meshes).
pub const PIXEL_WORLD_RENDER_LAYER: usize = 9;

/// Camera culling for the voxel view's trees and fire (**DX-2**: on by default).
/// Force off with `PIXEL_WORLD_CULL=0` / `off` / `false`; per layer: `trees` / `fire`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelWorldCulling {
    pub trees: bool,
    pub fire: bool,
}

impl Default for PixelWorldCulling {
    fn default() -> Self {
        Self {
            trees: true,
            fire: true,
        }
    }
}

impl PixelWorldCulling {
    #[must_use]
    pub fn from_env() -> Self {
        Self::parse(std::env::var("PIXEL_WORLD_CULL").ok().as_deref())
    }

    #[must_use]
    pub fn parse(v: Option<&str>) -> Self {
        match v.map(str::trim) {
            None => Self::default(),
            Some("0" | "false" | "off" | "none") => Self {
                trees: false,
                fire: false,
            },
            Some("1" | "true" | "on" | "all") => Self {
                trees: true,
                fire: true,
            },
            Some("trees") => Self {
                trees: true,
                fire: false,
            },
            Some("fire") => Self {
                trees: false,
                fire: true,
            },
            _ => Self::default(),
        }
    }
}

/// Tactical XY (x = column, y = row, +Y north) at height `h` → 3D (`+Y` up, north = `-Z`).
#[inline]
#[must_use]
pub fn tile_to_world3(xy: Vec2, h: f32) -> Vec3 {
    Vec3::new(xy.x, h, -xy.y)
}

/// Update / PostUpdate stages of the voxel view.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum PixelWorldViewSet {
    /// Field rebuild from the terrain grids (Update).
    Field,
    /// Camera fit + [`PixelWorldCameraFrame`] (PostUpdate, `ApplyCameraProjection`).
    Camera,
    /// Publish entity-specific power before building windows and local lights read it.
    BuildingSupply,
    /// Terrain / trees / sites / ghost / fronts meshes (PostUpdate, after the camera fit).
    Layers,
}

pub struct PixelWorldViewPlugin;

impl Plugin for PixelWorldViewPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PixelWorldCulling::from_env());
        crate::render::pipelines::gpu_pixel_world_trees::register_pixel_world_tree_gpu(app);
        crate::render::pipelines::gpu_pixel_world_sites::register_pixel_world_site_gpu(app);
        app.init_resource::<layers::PixelWorldSitePickBoxes>();
        app.init_resource::<site_submit::PixelWorldSiteDrawBook>();
        app.add_systems(
            Last,
            measure::publish_frame_split_system
                .after(crate::render::probes::frame_hitch::detect_frame_hitches),
        );
        app.init_resource::<roads::PixelWorldRoadSurface>();
        roads::register_truck_animation(app);
        app.insert_resource(equipment_kits::EquipmentKitBook::load_default());
        app.init_resource::<studio_package::StudioPackageBook>()
            .add_systems(PostUpdate, studio_package::refresh_packages
                .before(PixelWorldViewSet::BuildingSupply)
                .before(PixelWorldViewSet::Layers))
            .add_plugins(power_lights::PowerLightsPlugin);
        app.add_plugins((
            water_gpu::PixelWorldWaterGpuPlugin,
            ground_material::PixelWorldGroundMaterialPlugin,
            tree_growth::TreeGrowthPlugin,
            site_material::SiteMaterialPlugin,
        ))
            .init_resource::<PixelWorldTerrainField>()
            .init_resource::<PixelWorldCameraRig>()
            .init_resource::<PixelWorldCameraFrame>()
            .init_resource::<DestructionMaskBook>()
            .init_resource::<DestructionMaskGpu>()
            .init_resource::<GroundScarGpu>()
            .init_resource::<PixelWorldMeasure>()
            .init_resource::<PresentationUploadRing>()
            .init_resource::<PixelWorldGroundMaterialHandle>()
            .configure_sets(
                PostUpdate,
                (
                    PixelWorldViewSet::Camera
                        .in_set(crate::gui::SimulationViewportSyncSet::ApplyCameraProjection),
                    PixelWorldViewSet::Layers.after(PixelWorldViewSet::Camera),
                ),
            )
            .add_systems(
                Update,
                (
                    camera::spawn_pixel_world_camera.run_if(crate::gui::in_simulation_or_editor_map),
                    field::sync_pixel_world_terrain_field
                        .in_set(PixelWorldViewSet::Field)
                        .after(crate::terrain::ground_deform::GroundDeformSet::Drain)
                        // WM-5: patch water[] from the chunks the field moved this frame.
                        .after(crate::systems::water::publish_water_dirty_feed_system),
                    destruction_mask::begin_presentation_upload_frame
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    destruction_mask::ensure_destruction_mask_size
                        .after(field::sync_pixel_world_terrain_field)
                        .after(destruction_mask::begin_presentation_upload_frame)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    crate::construction::cascade_mask_from_roles_system
                        .after(destruction_mask::ensure_destruction_mask_size)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    destruction_mask::upload_destruction_mask_gpu
                        .after(crate::construction::cascade_mask_from_roles_system)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    ground_scar::sync_ground_scar_field
                        .after(crate::terrain::ground_deform::GroundDeformSet::Drain)
                        .after(destruction_mask::upload_destruction_mask_gpu)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    camera::pixel_world_rotate_input_system
                        .before(crate::gui::MapCameraSystemSet::ApplyInput)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                    camera::pixel_world_mmb_orbit_system
                        .before(crate::gui::MapCameraSystemSet::ApplyInput)
                        .run_if(crate::gui::in_simulation_or_editor_map),
                ),
            )
            .add_systems(PostUpdate, camera::sync_pixel_world_camera.in_set(PixelWorldViewSet::Camera))
            .add_systems(
                Update,
                (
                    camera::sync_pixel_world_day_cycle,
                    ground_material::sync_ground_scorch_texture,
                    ground_material::sync_ground_scar_texture,
                )
                    .run_if(crate::gui::in_simulation_or_editor_map),
            )
            .add_systems(
                PostUpdate,
                (
                    (
                        terrain::sync_pixel_world_terrain,
                        water_gpu::sync_pixel_world_gpu_water,
                    )
                        .chain(),
                    layers::sync_pixel_world_trees,
                    (
                        layers::sync_pixel_world_sites,
                        layers::apply_site_mesh,
                        layers::submit_site_visibility,
                        site_gpu::advance_kit_motion,
                        site_material::sync_site_finish_fade,
                    )
                        .chain()
                        .after(PixelWorldViewSet::BuildingSupply),
                    dam_look::sync_pixel_world_dam_jets,
                    layers::publish_pixel_world_site_pick_boxes,
                    (layers::sync_studio_equipment_glbs, layers::fire_station_doors::sync_fire_station_doors),
                    layers::sync_pixel_world_units,
                    layers::sync_pixel_world_ghost,
                    layers::sync_pixel_world_fronts,
                    ballistics::sync_pixel_world_ballistics,
                    layers::sync_pixel_world_paths,
                    (yards::sync_pixel_world_yards, yards::sync_pixel_world_yard_stock, rubble::sync_pixel_world_rubble, ruin::sync_pixel_world_ruins),
                    power::sync_pixel_world_power,
                    roads::publish_pixel_world_road_surface,
                    (roads::sync_pixel_world_trucks, military::sync_pixel_world_military)
                        .after(roads::publish_pixel_world_road_surface),
                    selection_halo::sync_pixel_world_selection_halo,
                    rain::sync_pixel_world_precip,
                    (fire::sync_pixel_world_fire, spill_pool::sync_spill_pools, call_ring::sync_area_rings, plant_motion::sync_plant_fans, plant_motion::sync_flare_lights),
                    clouds::sync_pixel_world_clouds,
                    (
                        measure::publish_pixel_world_measure_system,
                        measure::measure_site_geometry_system,
                        measure::measure_water_view_system,
                        layers::measure_studio_drawn_heights,
                    ),
                )
                    .in_set(PixelWorldViewSet::Layers),
            );
    }
}

#[cfg(test)]
mod culling_tests {
    use super::PixelWorldCulling;

    #[test]
    fn culling_defaults_off_and_parses_per_layer() {
        assert_eq!(
            PixelWorldCulling::parse(None),
            PixelWorldCulling {
                trees: true,
                fire: true
            }
        );
        assert_eq!(
            PixelWorldCulling::parse(Some("0")),
            PixelWorldCulling {
                trees: false,
                fire: false
            }
        );
        assert_eq!(
            PixelWorldCulling::parse(Some("1")),
            PixelWorldCulling {
                trees: true,
                fire: true
            }
        );
        assert_eq!(
            PixelWorldCulling::parse(Some("trees")),
            PixelWorldCulling {
                trees: true,
                fire: false
            }
        );
        assert_eq!(
            PixelWorldCulling::parse(Some("fire")),
            PixelWorldCulling {
                trees: false,
                fire: true
            }
        );
    }
}
