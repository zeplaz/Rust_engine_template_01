//! World placement for construction sites — grid + logistics need `Transform`.

use bevy::prelude::*;

use crate::strategic::{BuildSiteTile, FootprintTiles, PlannedSite};

/// Designer tile origin (SW corner) → world XZ (metres). Prefer [`site_world_centre`] for
/// logistics / truck targets so hauls aim at the footprint, not a corner.
#[must_use]
pub fn site_world_position(origin: BuildSiteTile) -> Vec3 {
    site_world_centre(origin, FootprintTiles { width: 1, depth: 1 })
}

/// Footprint centre in world XZ (metres); Y flat until terrain conform lands on sites.
#[must_use]
pub fn site_world_centre(origin: BuildSiteTile, footprint: FootprintTiles) -> Vec3 {
    const METRES_PER_TILE: f32 = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
    let w = footprint.width.max(1) as f32;
    let d = footprint.depth.max(1) as f32;
    Vec3::new(
        (origin.x as f32 + w * 0.5) * METRES_PER_TILE,
        0.0,
        (origin.z as f32 + d * 0.5) * METRES_PER_TILE,
    )
}

#[derive(Component, Clone, Copy, Debug)]
pub struct SiteWorldTransformApplied;

pub fn ensure_site_world_transform_system(
    mut commands: Commands,
    q: Query<(Entity, &PlannedSite), Without<SiteWorldTransformApplied>>,
) {
    for (entity, planned) in &q {
        commands.entity(entity).insert((
            Transform::from_translation(site_world_centre(planned.origin, planned.footprint)),
            GlobalTransform::default(),
            SiteWorldTransformApplied,
        ));
    }
}
