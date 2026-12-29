//! Lost equipment support leaves wreck on the piece footprint through the existing rubble heap.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::building_definitions::BuildingDefinitionRegistry;
use super::destruction::SiteMaterial;
use super::rubble::rubble_heap_op;
use super::studio_entrance::EquipmentSpecBook;
use super::studio_equipment_blast::site_unit_rects;
use super::studio_equipment_state::StudioEquipmentState;
use crate::strategic::PlannedSite;
use crate::terrain::ground_deform::GroundDeformQueue;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Pieces whose lost support has already requested a heap. Cleared only by the rubble path.
#[derive(Resource, Debug, Default)]
pub struct EquipmentSupportHeapBook {
    pub issued: BTreeSet<(u64, String)>,
}

/// Request one rubble heap when a piece loses support. Does not write equipment condition.
pub fn request_support_rubble_system(
    registry: Res<BuildingDefinitionRegistry>,
    specs: Res<EquipmentSpecBook>,
    mut queue: ResMut<GroundDeformQueue>,
    mut issued: ResMut<EquipmentSupportHeapBook>,
    sites: Query<(
        &PlannedSite,
        &StudioEquipmentState,
        Option<&crate::construction::SiteEquipmentAdditions>,
        &crate::strategic::ConstructionSite,
    )>,
) {
    for (site, equipment, added, construction) in &sites {
        let site_id = construction.site_id;
        for (instance_id, _piece, min, max) in site_unit_rects(site, &registry, &specs, added) {
            if !equipment.support_blocks_bay(&instance_id) {
                continue;
            }
            if !issued.issued.insert((site_id, instance_id)) {
                continue;
            }
            let tiles = footprint_tiles(min, max);
            if let Some(op) = rubble_heap_op(&tiles, 1.5, SiteMaterial::Concrete) {
                queue.push(op);
            }
        }
    }
}

fn footprint_tiles(min: Vec2, max: Vec2) -> Vec<IVec2> {
    let x0 = (min.x / TILE_METRES_GAMEPLAY).floor() as i32;
    let z0 = (min.y / TILE_METRES_GAMEPLAY).floor() as i32;
    let x1 = ((max.x - 0.01) / TILE_METRES_GAMEPLAY).floor() as i32;
    let z1 = ((max.y - 0.01) / TILE_METRES_GAMEPLAY).floor() as i32;
    let mut tiles = Vec::new();
    for z in z0..=z1.max(z0) {
        for x in x0..=x1.max(x0) {
            tiles.push(IVec2::new(x, z));
        }
    }
    tiles
}
