//! STRUCT-CASCADE — foundation loss → span-local load-bearing mask collapse (VD-3).
//!
//! A destroyed Foundation only takes the **Columns it supports** (contiguous Column walk from
//! that foundation through the footprint). It does **not** wipe every load-bearing tile on the
//! site — one burnt corner drops that corner's span, not the opposite wall.

use bevy::prelude::*;

use super::structural_role::{SiteStructuralRoles, StructuralRole};
use crate::render::pixel_world::{DestructionMaskBook, MASK_DESTROYED};
use crate::strategic::SiteFootprint;

/// From each destroyed Foundation, mark contiguous Column tiles in the footprint destroyed.
///
/// Returns how many tiles were newly marked. Other Foundations and Facades are left alone;
/// Facades fall when their supporting columns go (presentation) without a second authority.
#[must_use]
pub fn cascade_destroyed_load_bearing(
    mask: &mut DestructionMaskBook,
    footprint: &SiteFootprint,
    roles: &SiteStructuralRoles,
) -> u32 {
    if footprint.tiles.is_empty() || roles.roles.is_empty() {
        return 0;
    }
    let n = footprint.tiles.len().min(roles.roles.len());
    let mut seeds = Vec::new();
    for i in 0..n {
        if roles.roles[i] == StructuralRole::Foundation
            && mask.cell(footprint.tiles[i].x, footprint.tiles[i].y) >= MASK_DESTROYED
        {
            seeds.push(i);
        }
    }
    if seeds.is_empty() {
        return 0;
    }
    let mut index_of: std::collections::HashMap<IVec2, usize> = std::collections::HashMap::new();
    for i in 0..n {
        index_of.insert(footprint.tiles[i], i);
    }

    let mut marked = 0u32;
    let mut visited = vec![false; n];
    let mut stack = seeds;
    while let Some(i) = stack.pop() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let role = roles.roles[i];
        // Seeds are Foundations already destroyed; Columns in the connected walk get marked.
        if role == StructuralRole::Column {
            let t = footprint.tiles[i];
            if mask.cell(t.x, t.y) < MASK_DESTROYED {
                mask.mark_tile(t.x, t.y, MASK_DESTROYED);
                marked = marked.saturating_add(1);
            }
        } else if role != StructuralRole::Foundation {
            continue;
        }
        let t = footprint.tiles[i];
        for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let Some(&j) = index_of.get(&(t + d)) else {
                continue;
            };
            // Span = Columns only. Stop at another Foundation (next abutment / corner).
            if roles.roles[j] == StructuralRole::Column && !visited[j] {
                stack.push(j);
            }
        }
    }
    marked
}

/// Run-total load-bearing tiles the cascade has newly marked destroyed (dump counter; sole
/// writer: [`cascade_mask_from_roles_system`]).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct StructuralCascadeDump {
    pub tiles_marked: u64,
}

#[derive(Default)]
pub struct CascadeScanCache {
    ready: bool,
    mask_revision: u64,
    site_count: usize,
    tile_total: usize,
}

/// Presentation cascade — runs when mask + dam/site roles are present.
pub fn cascade_mask_from_roles_system(
    mask: Option<ResMut<DestructionMaskBook>>,
    q: Query<(Ref<SiteFootprint>, Ref<SiteStructuralRoles>)>,
    mut dump: ResMut<StructuralCascadeDump>,
    mut cache: Local<CascadeScanCache>,
) {
    let Some(mut mask) = mask else {
        return;
    };
    if mask.width == 0 {
        return;
    }
    let mut site_count = 0usize;
    let mut tile_total = 0usize;
    let mut sites_dirty = !cache.ready;
    for (fp, roles) in &q {
        site_count += 1;
        tile_total = tile_total.saturating_add(fp.tiles.len());
        if fp.is_changed() || roles.is_changed() {
            sites_dirty = true;
        }
    }
    if cache.ready
        && !sites_dirty
        && cache.mask_revision == mask.revision
        && cache.site_count == site_count
        && cache.tile_total == tile_total
    {
        return;
    }
    for (fp, roles) in &q {
        let marked = cascade_destroyed_load_bearing(&mut mask, &fp, &roles);
        dump.tiles_marked = dump.tiles_marked.saturating_add(u64::from(marked));
    }
    cache.ready = true;
    cache.mask_revision = mask.revision;
    cache.site_count = site_count;
    cache.tile_total = tile_total;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::pixel_world::MASK_INTACT;
    use bevy::math::IVec2;

    fn line_span() -> (SiteFootprint, SiteStructuralRoles) {
        let fp = SiteFootprint {
            tiles: vec![
                IVec2::new(1, 1),
                IVec2::new(2, 1),
                IVec2::new(3, 1),
            ],
            layer: crate::strategic::LayerType::Surface,
        };
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_dam_span(3);
        (fp, roles)
    }

    #[test]
    fn struct_cascade_foundation_hit_marks_span_columns() {
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(16, 16);
        let (fp, roles) = line_span();
        mask.mark_tile(1, 1, MASK_DESTROYED); // left foundation
        let n = cascade_destroyed_load_bearing(&mut mask, &fp, &roles);
        assert!(n >= 1);
        assert_eq!(mask.cell(2, 1), MASK_DESTROYED); // middle column
        // Far foundation stays standing until it fails on its own.
        assert_eq!(mask.cell(3, 1), MASK_INTACT);
    }

    #[test]
    fn vd3_one_corner_does_not_drop_opposite_wall() {
        // 3×3 building: corners Foundation, edges Column, centre Facade.
        let tiles: Vec<IVec2> = (0..3)
            .flat_map(|y| (0..3).map(move |x| IVec2::new(x, y)))
            .collect();
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_building_default(&tiles);
        let fp = SiteFootprint {
            tiles: tiles.clone(),
            layer: crate::strategic::LayerType::Surface,
        };
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(8, 8);
        // SW corner foundation only.
        mask.mark_tile(0, 0, MASK_DESTROYED);
        let _ = cascade_destroyed_load_bearing(&mut mask, &fp, &roles);
        // Adjacent edge columns drop.
        assert_eq!(mask.cell(1, 0), MASK_DESTROYED);
        assert_eq!(mask.cell(0, 1), MASK_DESTROYED);
        // Opposite corner foundation + its edges stay up.
        assert_eq!(mask.cell(2, 2), MASK_INTACT);
        assert_eq!(mask.cell(2, 1), MASK_INTACT);
        assert_eq!(mask.cell(1, 2), MASK_INTACT);
    }

    #[test]
    fn undamaged_footprint_marks_nothing() {
        let tiles: Vec<IVec2> = (0..32)
            .flat_map(|y| (0..32).map(move |x| IVec2::new(x, y)))
            .collect();
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_building_default(&tiles);
        let fp = SiteFootprint {
            tiles,
            layer: crate::strategic::LayerType::Surface,
        };
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(32, 32);
        let revision = mask.revision;
        assert_eq!(cascade_destroyed_load_bearing(&mut mask, &fp, &roles), 0);
        assert_eq!(mask.revision, revision);
    }
}
