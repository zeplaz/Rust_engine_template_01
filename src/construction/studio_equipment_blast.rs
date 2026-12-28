//! Blast craters -> Studio equipment damage requests (PK-7 ingress).
//!
//! Reads [`BlastCraterBook::recent`] with a seq cursor and pushes
//! [`StudioEquipmentRequestKind::Damage`]; never writes [`StudioEquipmentState`]
//! (the `StudioEquipmentSet::Apply` system is the only writer).
//!
//! A site's equipment bay `(x, y)` maps to world metres (X east, Y = tile Z) with the same
//! convention as `StudioPackage::local_point` (render): mirror in X about the package width, then
//! `rotation_quarter_turns` clockwise about the package footprint, then `origin_tile * 16 m`.
//! `PlannedSite::footprint` holds the rotated tile dims, so the unrotated package size is
//! recovered by swapping them on odd turns. Assumption: the package fills whole tiles (rear pad
//! of `rear_pad_bays` is not known here and is taken as 0).

use bevy::prelude::*;

use super::blast::BlastCraterBook;
use super::building_definitions::BuildingDefinitionRegistry;
use super::studio_entrance::EquipmentSpecBook;
use super::studio_equipment_state::{
    EquipmentHitMark, StudioEquipmentRequest, StudioEquipmentRequestKind, StudioEquipmentRequestQueue,
    StudioEquipmentState,
};
use crate::strategic::PlannedSite;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const BAY_M: f32 = 4.0;
const FULL_HEALTH: f32 = 1000.0;

/// Damage permille for a crater against a world-metre rectangle; `None` when not overlapped
/// or the falloff yields zero. Direct hit (centre inside) at full damage destroys (1000).
#[must_use]
pub fn crater_damage_permille(
    center: Vec2,
    radius: f32,
    damage: f32,
    rect_min: Vec2,
    rect_max: Vec2,
) -> Option<u16> {
    if radius <= 0.0 || damage <= 0.0 {
        return None;
    }
    let nearest = center.clamp(rect_min, rect_max);
    let dist = center.distance(nearest);
    if dist >= radius {
        return None;
    }
    let scaled = (damage.min(1.0) * FULL_HEALTH * (1.0 - dist / radius)).round();
    let amount = scaled.clamp(0.0, FULL_HEALTH) as u16;
    (amount > 0).then_some(amount)
}

/// World-metre rectangle (relative to the site origin) of a bay rect `(x, y, w, d)` given in
/// unrotated package bays, after the placement mirror and quarter turns. `pkg_bays` is the
/// unrotated package size in bays. Same maths as `StudioPackage::local_point`.
#[must_use]
pub fn placed_bay_rect(pkg_bays: Vec2, turns: u8, mirror: bool, x: f32, y: f32, w: f32, d: f32) -> (Vec2, Vec2) {
    let map = |px: f32, py: f32| {
        let px = if mirror { pkg_bays.x - px } else { px };
        match turns % 4 {
            0 => Vec2::new(px, py),
            1 => Vec2::new(pkg_bays.y - py, px),
            2 => Vec2::new(pkg_bays.x - px, pkg_bays.y - py),
            _ => Vec2::new(py, pkg_bays.x - px),
        }
    };
    let a = map(x, y);
    let b = map(x + w, y + d);
    (a.min(b) * BAY_M, a.max(b) * BAY_M)
}

/// World-metre rect of every equipment unit on a placed site:
/// `(instance_id, piece_id, min, max)`, sorted by instance id.
#[must_use]
pub(crate) fn site_unit_rects(
    site: &PlannedSite,
    registry: &BuildingDefinitionRegistry,
    specs: &EquipmentSpecBook,
) -> Vec<(String, String, Vec2, Vec2)> {
    let Some(catalog_id) = site.catalog_id.as_deref() else { return Vec::new() };
    let origin = Vec2::new(site.origin.x as f32, site.origin.z as f32) * TILE_METRES_GAMEPLAY;
    let turns = site.rotation_quarter_turns();
    let mirror = site.placement.as_ref().is_some_and(|p| p.mirror_x);
    let (fw, fd) = (site.footprint.width as f32, site.footprint.depth as f32);
    let pkg_bays = if turns % 2 == 1 { Vec2::new(fd, fw) } else { Vec2::new(fw, fd) } * 4.0;
    let mut instances: Vec<_> = registry.equipment_instances(catalog_id).iter().collect();
    instances.sort_by(|a, b| a.instance_id.cmp(&b.instance_id));
    let mut out = Vec::new();
    for inst in instances {
        let Some(spec) = specs.pieces.get(&inst.piece_id) else { continue };
        let (w, d) = spec.footprint(inst.turn);
        let (lo, hi) = placed_bay_rect(pkg_bays, turns, mirror, inst.x as f32, inst.y as f32, w as f32, d as f32);
        out.push((inst.instance_id.clone(), inst.piece_id.clone(), origin + lo, origin + hi));
    }
    out
}

/// Package-bay point before mirror and quarter turns, from a placed metre point relative to the site origin.
#[must_use]
pub fn unplaced_bay_point(pkg_bays: Vec2, turns: u8, mirror: bool, placed_m: Vec2) -> Vec2 {
    let p = placed_m / BAY_M;
    let (mut px, py) = match turns % 4 {
        0 => (p.x, p.y),
        1 => (p.y, pkg_bays.y - p.x),
        2 => (pkg_bays.x - p.x, pkg_bays.y - p.y),
        _ => (pkg_bays.x - p.y, p.x),
    };
    if mirror {
        px = pkg_bays.x - px;
    }
    Vec2::new(px, py)
}

/// Hit mark on a piece: metres from the piece corner in the unrotated package, after clamping the
/// crater centre onto the piece rectangle.
#[must_use]
pub fn hit_mark_on_piece(
    center: Vec2,
    radius: f32,
    strength: u16,
    blast: u64,
    origin: Vec2,
    pkg_bays: Vec2,
    turns: u8,
    mirror: bool,
    piece_x: f32,
    piece_y: f32,
    rect_min: Vec2,
    rect_max: Vec2,
) -> EquipmentHitMark {
    let hit = center.clamp(rect_min, rect_max);
    let local = unplaced_bay_point(pkg_bays, turns, mirror, hit - origin) - Vec2::new(piece_x, piece_y);
    EquipmentHitMark {
        x_m: (local.x * BAY_M).max(0.0),
        y_m: (local.y * BAY_M).max(0.0),
        radius_m: radius.max(0.0),
        strength,
        blast,
        component: String::new(),
    }
}

/// Pure lookup: first rect `(id, min, max)` containing `point` (inclusive edges).
#[must_use]
pub(crate) fn unit_at_point<'a>(
    point: Vec2,
    rects: impl IntoIterator<Item = (&'a str, Vec2, Vec2)>,
) -> Option<&'a str> {
    rects
        .into_iter()
        .find(|(_, lo, hi)| point.cmpge(*lo).all() && point.cmple(*hi).all())
        .map(|(id, _, _)| id)
}

pub fn enqueue_studio_equipment_blast_damage_system(
    craters: Res<BlastCraterBook>,
    registry: Res<BuildingDefinitionRegistry>,
    specs: Res<EquipmentSpecBook>,
    sites: Query<(Entity, &PlannedSite), With<StudioEquipmentState>>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut last_seq: Local<u64>,
) {
    let fresh: Vec<_> = craters.recent.iter().filter(|c| c.0 > *last_seq).copied().collect();
    let Some(max_seq) = fresh.iter().map(|c| c.0).max() else {
        return;
    };
    *last_seq = max_seq;
    let mut ordered: Vec<_> = sites.iter().collect();
    ordered.sort_by_key(|(entity, _)| *entity);
    for (seq, center, radius, damage) in fresh {
        for (entity, site) in &ordered {
            let Some(catalog_id) = site.catalog_id.as_deref() else { continue };
            let origin = Vec2::new(site.origin.x as f32, site.origin.z as f32) * TILE_METRES_GAMEPLAY;
            let turns = site.rotation_quarter_turns();
            let mirror = site.placement.as_ref().is_some_and(|p| p.mirror_x);
            let (fw, fd) = (site.footprint.width as f32, site.footprint.depth as f32);
            let pkg_bays = if turns % 2 == 1 { Vec2::new(fd, fw) } else { Vec2::new(fw, fd) } * 4.0;
            let mut instances: Vec<_> = registry.equipment_instances(catalog_id).iter().collect();
            instances.sort_by(|a, b| a.instance_id.cmp(&b.instance_id));
            for inst in instances {
                let Some(spec) = specs.pieces.get(&inst.piece_id) else { continue };
                let (w, d) = spec.footprint(inst.turn);
                let (lo, hi) =
                    placed_bay_rect(pkg_bays, turns, mirror, inst.x as f32, inst.y as f32, w as f32, d as f32);
                let (min, max) = (origin + lo, origin + hi);
                if let Some(amount) = crater_damage_permille(center, radius, damage, min, max) {
                    let mark = hit_mark_on_piece(
                        center, radius, amount, seq, origin, pkg_bays, turns, mirror,
                        inst.x as f32, inst.y as f32, min, max,
                    );
                    queue.push(StudioEquipmentRequest {
                        site: *entity,
                        instance_id: inst.instance_id.clone(),
                        kind: StudioEquipmentRequestKind::Damage(amount),
                        mark: Some(mark),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_hit_destroys() {
        let r = crater_damage_permille(Vec2::new(2.0, 2.0), 10.0, 1.0, Vec2::ZERO, Vec2::splat(4.0));
        assert_eq!(r, Some(1000));
    }

    #[test]
    fn edge_is_zero_and_outside_none() {
        let (lo, hi) = (Vec2::ZERO, Vec2::splat(4.0));
        assert_eq!(crater_damage_permille(Vec2::new(14.0, 2.0), 10.0, 1.0, lo, hi), None);
        assert_eq!(crater_damage_permille(Vec2::new(30.0, 2.0), 10.0, 1.0, lo, hi), None);
        let mid = crater_damage_permille(Vec2::new(9.0, 2.0), 10.0, 1.0, lo, hi).unwrap();
        assert!(mid > 0 && mid < 1000);
    }

    #[test]
    fn quarter_turn_moves_bay_rect() {
        // 8x4-bay package, piece at (0,0) 2x1. One turn maps (x,y) -> (4-y, x):
        // corners (0,0)->(4,0), (2,1)->(3,2) => bays (3,0)-(4,2) => metres (12,0)-(16,8).
        let (lo, hi) = placed_bay_rect(Vec2::new(8.0, 4.0), 1, false, 0.0, 0.0, 2.0, 1.0);
        assert_eq!((lo, hi), (Vec2::new(12.0, 0.0), Vec2::new(16.0, 8.0)));
    }

    #[test]
    fn mirrored_site_flips_x() {
        let (lo, hi) = placed_bay_rect(Vec2::new(8.0, 4.0), 0, true, 0.0, 0.0, 2.0, 1.0);
        assert_eq!((lo, hi), (Vec2::new(24.0, 0.0), Vec2::new(32.0, 4.0)));
        let (lo, hi) = placed_bay_rect(Vec2::new(8.0, 4.0), 0, false, 0.0, 0.0, 2.0, 1.0);
        assert_eq!((lo, hi), (Vec2::ZERO, Vec2::new(8.0, 4.0)));
    }

    #[test]
    fn unit_lookup_rotated_inside_and_outside() {
        let (lo, hi) = placed_bay_rect(Vec2::new(8.0, 4.0), 1, false, 0.0, 0.0, 2.0, 1.0);
        let (lo2, hi2) = placed_bay_rect(Vec2::new(8.0, 4.0), 1, false, 4.0, 0.0, 2.0, 1.0);
        let rects = [("a", lo, hi), ("b", lo2, hi2)];
        assert_eq!(unit_at_point(Vec2::new(14.0, 4.0), rects), Some("a"));
        assert_eq!(unit_at_point(Vec2::new(2.0, 4.0), rects), None);
    }

    #[test]
    fn mark_stays_on_the_piece_corner_for_every_turn_and_mirror() {
        let pkg = Vec2::new(8.0, 4.0);
        let origin = Vec2::ZERO;
        for turns in 0..4 {
            for mirror in [false, true] {
                let (lo, hi) = placed_bay_rect(pkg, turns, mirror, 0.0, 0.0, 2.0, 1.0);
                let (corner, _) = placed_bay_rect(pkg, turns, mirror, 0.0, 0.0, 0.0, 0.0);
                let amount = crater_damage_permille(corner, 4.0, 1.0, lo, hi).expect("hit lowers health");
                let mark = hit_mark_on_piece(corner, 4.0, amount, 1, origin, pkg, turns, mirror, 0.0, 0.0, lo, hi);
                assert!(amount > 0);
                assert!(mark.x_m < 0.05 && mark.y_m < 0.05, "turns {turns} mirror {mirror}: {mark:?}");
                assert!(crater_damage_permille(Vec2::new(80.0, 80.0), 2.0, 1.0, lo, hi).is_none());
            }
        }
    }

    #[test]
    fn rotated_two_by_one_piece() {
        // 2x1 bays turned once -> 1 wide, 2 deep: rect (0,0)-(4,8).
        let (lo, hi) = (Vec2::ZERO, Vec2::new(4.0, 8.0));
        assert_eq!(crater_damage_permille(Vec2::new(2.0, 6.0), 5.0, 1.0, lo, hi), Some(1000));
        assert_eq!(crater_damage_permille(Vec2::new(8.0, 2.0), 3.0, 1.0, lo, hi), None);
    }
}
