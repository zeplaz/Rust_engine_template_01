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
use super::studio_entrance::{EquipmentSpec, EquipmentSpecBook};
use super::studio_equipment_parts::{ComponentBox, EquipmentComponentsTable};
use super::studio_equipment_state::{
    EquipmentHitMark, StudioEquipmentRequest, StudioEquipmentRequestKind, StudioEquipmentRequestQueue,
    StudioEquipmentState,
};
use crate::strategic::PlannedSite;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const BAY_M: f32 = 4.0;
const FULL_HEALTH: f32 = 1000.0;

/// Share of a unit's short side that a blast beside it tears open.
const SIDE_TEAR_SHARE: f32 = 0.3;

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

/// How wide a blast tears a unit on `lo..hi` open. One that goes off beside it dents the near side,
/// however far the shock is felt; one on top of it takes out all it covers.
fn tear_radius_m(center: Vec2, radius: f32, lo: Vec2, hi: Vec2) -> f32 {
    if center.distance(center.clamp(lo, hi)) > 0.01 { radius.min((hi - lo).min_element() * SIDE_TEAR_SHARE) } else { radius }
}

/// A glancing hit does more or less by chance: fragments and the unit's own cover. A direct hit
/// does not depend on luck. Same blast and unit, same result.
fn with_luck(raw: u16, seq: u64, id: &str) -> u16 {
    if raw >= 1000 {
        return raw;
    }
    let unit = id.bytes().fold(seq as u32, |h, b| h.wrapping_mul(16_777_619) ^ u32::from(b));
    let share = 0.7 + 0.6 * crate::systems::fire::ember_physics::hash01(unit, 1);
    (f32::from(raw) * share).round().clamp(1.0, 999.0) as u16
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
    added: Option<&crate::construction::SiteEquipmentAdditions>,
) -> Vec<(String, String, Vec2, Vec2)> {
    let Some(catalog_id) = site.catalog_id.as_deref() else { return Vec::new() };
    let origin = Vec2::new(site.origin.x as f32, site.origin.z as f32) * TILE_METRES_GAMEPLAY;
    let turns = site.rotation_quarter_turns();
    let mirror = site.placement.as_ref().is_some_and(|p| p.mirror_x);
    let (fw, fd) = (site.footprint.width as f32, site.footprint.depth as f32);
    let pkg_bays = if turns % 2 == 1 { Vec2::new(fd, fw) } else { Vec2::new(fw, fd) } * 4.0;
    let owned = crate::construction::site_instances(registry.equipment_instances(catalog_id), added);
    let mut instances: Vec<_> = owned.iter().collect();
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

/// Where a mark on a piece at bay `(x, y)` lies, in world metres. Undoes [`hit_mark_on_piece`].
#[must_use]
pub(crate) fn mark_place_m(site: &PlannedSite, x: u32, y: u32, mark: &EquipmentHitMark) -> Vec2 {
    let origin = Vec2::new(site.origin.x as f32, site.origin.z as f32) * TILE_METRES_GAMEPLAY;
    let turns = site.rotation_quarter_turns();
    let mirror = site.placement.as_ref().is_some_and(|p| p.mirror_x);
    let (fw, fd) = (site.footprint.width as f32, site.footprint.depth as f32);
    let pkg_bays = if turns % 2 == 1 { Vec2::new(fd, fw) } else { Vec2::new(fw, fd) } * 4.0;
    let (x, y) = (x as f32 + mark.x_m / BAY_M, y as f32 + mark.y_m / BAY_M);
    origin + placed_bay_rect(pkg_bays, turns, mirror, x, y, 0.0, 0.0).0
}

/// World-metre rectangle of one component box after the piece turn and the site placement.
#[must_use]
pub fn placed_component_rect(
    spec: &EquipmentSpec,
    pkg_bays: Vec2,
    turns: u8,
    mirror: bool,
    piece_x: f32,
    piece_y: f32,
    piece_turn: u8,
    box_m: ComponentBox,
) -> (Vec2, Vec2) {
    let corners = [
        (box_m.min.0, box_m.min.1),
        (box_m.min.0, box_m.max.1),
        (box_m.max.0, box_m.min.1),
        (box_m.max.0, box_m.max.1),
    ];
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for (x, y) in corners {
        let (rx, ry) = spec.rotate_local(x, y, piece_turn);
        let bay = Vec2::new(piece_x + rx / BAY_M, piece_y + ry / BAY_M);
        min = min.min(bay);
        max = max.max(bay);
    }
    placed_bay_rect(
        pkg_bays,
        turns,
        mirror,
        min.x,
        min.y,
        (max.x - min.x).max(0.01),
        (max.y - min.y).max(0.01),
    )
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
    table: Option<Res<EquipmentComponentsTable>>,
    sites: Query<(Entity, &PlannedSite, Option<&crate::construction::SiteEquipmentAdditions>), With<StudioEquipmentState>>,
    mut queue: ResMut<StudioEquipmentRequestQueue>,
    mut last_seq: Local<u64>,
) {
    let fresh: Vec<_> = craters.recent.iter().filter(|c| c.0 > *last_seq).copied().collect();
    let Some(max_seq) = fresh.iter().map(|c| c.0).max() else {
        return;
    };
    *last_seq = max_seq;
    let mut ordered: Vec<_> = sites.iter().collect();
    ordered.sort_by_key(|(entity, _, _)| *entity);
    let strike = EquipmentStrike { registry: &registry, specs: &specs, table: table.as_deref() };
    for (seq, center, radius, damage) in fresh {
        for (entity, site, added) in &ordered {
            strike.site(&mut queue, *entity, site, *added, (seq, center, radius, damage), &|_, _| true);
        }
    }
}

/// What one blast does to the equipment of a site.
pub(crate) struct EquipmentStrike<'a> {
    pub registry: &'a BuildingDefinitionRegistry,
    pub specs: &'a EquipmentSpecBook,
    pub table: Option<&'a EquipmentComponentsTable>,
}

impl EquipmentStrike<'_> {
    /// Queues the damage of a blast `(id, centre, radius, damage 0..1)` to the units `takes` lets
    /// through, by the rectangle they stand on.
    pub fn site(
        &self,
        queue: &mut StudioEquipmentRequestQueue,
        entity: Entity,
        site: &PlannedSite,
        added: Option<&crate::construction::SiteEquipmentAdditions>,
        (seq, center, radius, damage): (u64, Vec2, f32, f32),
        takes: &dyn Fn(Vec2, Vec2) -> bool,
    ) {
        let Some(catalog_id) = site.catalog_id.as_deref() else { return };
        let origin = Vec2::new(site.origin.x as f32, site.origin.z as f32) * TILE_METRES_GAMEPLAY;
        let turns = site.rotation_quarter_turns();
        let mirror = site.placement.as_ref().is_some_and(|p| p.mirror_x);
        let (fw, fd) = (site.footprint.width as f32, site.footprint.depth as f32);
        let pkg_bays = if turns % 2 == 1 { Vec2::new(fd, fw) } else { Vec2::new(fw, fd) } * 4.0;
        let owned = crate::construction::site_instances(self.registry.equipment_instances(catalog_id), added);
        let mut instances: Vec<_> = owned.iter().collect();
        instances.sort_by(|a, b| a.instance_id.cmp(&b.instance_id));
        for inst in instances {
            let Some(spec) = self.specs.pieces.get(&inst.piece_id) else { continue };
            let (w, d) = spec.footprint(inst.turn);
            let (lo, hi) =
                placed_bay_rect(pkg_bays, turns, mirror, inst.x as f32, inst.y as f32, w as f32, d as f32);
            let (min, max) = (origin + lo, origin + hi);
            if !takes(min, max) {
                continue;
            }
            let tear = tear_radius_m(center, radius, min, max);
            let rules = self.table.and_then(|table| table.piece(&inst.piece_id));
            if let Some(rules) = rules {
                for rule in &rules.components {
                    let (clo, chi) = placed_component_rect(
                        spec, pkg_bays, turns, mirror, inst.x as f32, inst.y as f32, inst.turn, rule.box_m,
                    );
                    let (cmin, cmax) = (origin + clo, origin + chi);
                    let Some(raw) = crater_damage_permille(center, radius, damage, cmin, cmax) else {
                        continue;
                    };
                    let raw = with_luck(raw, seq, &inst.instance_id);
                    let amount = ((f32::from(raw) / rule.toughness.max(0.01)).round().clamp(1.0, FULL_HEALTH)) as u16;
                    let mut mark = hit_mark_on_piece(
                        center, tear, amount, seq, origin, pkg_bays, turns, mirror,
                        inst.x as f32, inst.y as f32, cmin, cmax,
                    );
                    mark.component = rule.label().to_owned();
                    queue.push(StudioEquipmentRequest {
                        site: entity,
                        instance_id: inst.instance_id.clone(),
                        kind: StudioEquipmentRequestKind::DamageComponent {
                            component: rule.label().to_owned(),
                            amount,
                        },
                        mark: Some(mark),
                    });
                }
            } else if let Some(amount) = crater_damage_permille(center, radius, damage, min, max) {
                let amount = with_luck(amount, seq, &inst.instance_id);
                let mark = hit_mark_on_piece(
                    center, tear, amount, seq, origin, pkg_bays, turns, mirror,
                    inst.x as f32, inst.y as f32, min, max,
                );
                queue.push(StudioEquipmentRequest {
                    site: entity,
                    instance_id: inst.instance_id.clone(),
                    kind: StudioEquipmentRequestKind::Damage(amount),
                    mark: Some(mark),
                });
            }
        }
    }
}

#[cfg(test)]
mod refinery_attack;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blast_beside_a_tank_never_tears_all_of_it_away() {
        let (lo, hi) = (Vec2::ZERO, Vec2::splat(12.0));
        assert!(tear_radius_m(Vec2::new(-16.0, 6.0), 40.0, lo, hi) < 4.0);
        assert_eq!(tear_radius_m(Vec2::new(-1.0, 6.0), 2.0, lo, hi), 2.0, "a small blast stays small");
        assert_eq!(tear_radius_m(Vec2::splat(6.0), 9.0, lo, hi), 9.0);
    }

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

    fn tank_spec() -> EquipmentSpec {
        EquipmentSpec {
            piece_id: "product_tank_pen".into(),
            footprint_bays: (3, 3),
            mount: crate::construction::studio_entrance::EquipmentMount::Ground,
            ports: Vec::new(),
        }
    }

    #[test]
    fn blast_beside_controls_hits_controls_harder_in_every_pose() {
        let table = EquipmentComponentsTable::default();
        let rules = table.piece("product_tank_pen").unwrap();
        let controls = rules.components.iter().find(|rule| rule.label() == "Controls").unwrap();
        let body = rules.components.iter().find(|rule| rule.label() == "Body").unwrap();
        let spec = tank_spec();
        let pkg = Vec2::new(8.0, 8.0);
        for turns in 0..4 {
            for mirror in [false, true] {
                let (clo, chi) = placed_component_rect(&spec, pkg, turns, mirror, 0.0, 0.0, 0, controls.box_m);
                let (blo, bhi) = placed_component_rect(&spec, pkg, turns, mirror, 0.0, 0.0, 0, body.box_m);
                let aim = (clo + chi) * 0.5;
                let control_hit = crater_damage_permille(aim, 3.0, 0.4, clo, chi).unwrap_or(0);
                let body_hit = crater_damage_permille(aim, 3.0, 0.4, blo, bhi).unwrap_or(0);
                assert!(control_hit > body_hit, "turns {turns} mirror {mirror}: {control_hit} <= {body_hit}");
            }
        }
    }

    #[test]
    fn unmapped_piece_keeps_whole_piece_damage() {
        let amount = crater_damage_permille(Vec2::new(2.0, 2.0), 10.0, 1.0, Vec2::ZERO, Vec2::splat(4.0));
        assert_eq!(amount, Some(1000));
        assert!(EquipmentComponentsTable::default().piece("no_such_piece").is_none());
    }

    #[test]
    fn centred_blast_stays_near_whole_piece_health() {
        let table = EquipmentComponentsTable::default();
        let rules = table.piece("product_tank_pen").unwrap();
        let spec = tank_spec();
        let pkg = Vec2::new(8.0, 8.0);
        let (lo, hi) = placed_bay_rect(pkg, 0, false, 0.0, 0.0, 3.0, 3.0);
        let centre = (lo + hi) * 0.5;
        let whole = crater_damage_permille(centre, 8.0, 0.5, lo, hi).unwrap();
        let mut state = crate::construction::studio_equipment_state::StudioEquipmentState::new(&[
            crate::construction::studio_equipment_state::StudioEquipmentInstance {
                instance_id: "t".into(),
                piece_id: "product_tank_pen".into(),
                x: 0,
                y: 0,
                turn: 0,
            },
        ]);
        for rule in &rules.components {
            let (clo, chi) = placed_component_rect(&spec, pkg, 0, false, 0.0, 0.0, 0, rule.box_m);
            if let Some(raw) = crater_damage_permille(centre, 8.0, 0.5, clo, chi) {
                let amount = ((f32::from(raw) / rule.toughness.max(0.01)).round().clamp(1.0, FULL_HEALTH)) as u16;
                state.apply_component_damage("t", rule.label(), amount, rules);
            }
        }
        let piece = state.health("t").unwrap();
        let today = 1000u16.saturating_sub(whole);
        let margin = piece.abs_diff(today);
        eprintln!("centred tank blast: today {today}, components {piece}, margin {margin}");
        assert!(margin <= 250, "piece {piece} vs today {today}");
        let mut shares = 0.0f32;
        for rule in &rules.components {
            shares += rule.share;
        }
        assert!((shares - 1.0).abs() < 1e-3);
    }

    #[test]
    fn five_refinery_strikes_record_piece_health_before_and_after() {
        let table = EquipmentComponentsTable::default();
        let spec = EquipmentSpec {
            piece_id: "cdu_column".into(),
            footprint_bays: (2, 2),
            mount: crate::construction::studio_entrance::EquipmentMount::Ground,
            ports: Vec::new(),
        };
        let rules = table.piece("cdu_column").unwrap();
        let pkg = Vec2::new(8.0, 8.0);
        let (lo, hi) = placed_bay_rect(pkg, 0, false, 0.0, 0.0, 2.0, 2.0);
        let centre = (lo + hi) * 0.5;
        let aims = [
            ("centre", centre),
            ("body", {
                let body = rules.components.iter().find(|rule| rule.label() == "Body").unwrap();
                let (clo, chi) = placed_component_rect(&spec, pkg, 0, false, 0.0, 0.0, 0, body.box_m);
                (clo + chi) * 0.5
            }),
            ("drive", {
                let drive = rules.components.iter().find(|rule| rule.label() == "Drive").unwrap();
                let (clo, chi) = placed_component_rect(&spec, pkg, 0, false, 0.0, 0.0, 0, drive.box_m);
                (clo + chi) * 0.5
            }),
            ("controls", {
                let controls = rules.components.iter().find(|rule| rule.label() == "Controls").unwrap();
                let (clo, chi) = placed_component_rect(&spec, pkg, 0, false, 0.0, 0.0, 0, controls.box_m);
                (clo + chi) * 0.5
            }),
            ("edge", lo),
        ];
        let mut recorded = Vec::new();
        for (name, aim) in aims {
            let whole = crater_damage_permille(aim, 6.0, 0.45, lo, hi).unwrap_or(0);
            let today = 1000u16.saturating_sub(whole);
            let mut state = crate::construction::studio_equipment_state::StudioEquipmentState::new(&[
                crate::construction::studio_equipment_state::StudioEquipmentInstance {
                    instance_id: "cdu".into(),
                    piece_id: "cdu_column".into(),
                    x: 0,
                    y: 0,
                    turn: 0,
                },
            ]);
            for rule in &rules.components {
                let (clo, chi) = placed_component_rect(&spec, pkg, 0, false, 0.0, 0.0, 0, rule.box_m);
                if let Some(raw) = crater_damage_permille(aim, 6.0, 0.45, clo, chi) {
                    let amount = ((f32::from(raw) / rule.toughness.max(0.01)).round().clamp(1.0, FULL_HEALTH)) as u16;
                    state.apply_component_damage("cdu", rule.label(), amount, rules);
                }
            }
            let after = state.health("cdu").unwrap();
            recorded.push((name, today, after));
            assert!(after <= 1000, "{name} after {after}");
        }
        eprintln!("cdu five strikes today/after: {recorded:?}");
        assert_eq!(recorded.len(), 5);
        assert!(recorded.iter().any(|(_, today, after)| today != after || *today < 1000));
    }

    #[test]
    fn rotated_two_by_one_piece() {
        // 2x1 bays turned once -> 1 wide, 2 deep: rect (0,0)-(4,8).
        let (lo, hi) = (Vec2::ZERO, Vec2::new(4.0, 8.0));
        assert_eq!(crater_damage_permille(Vec2::new(2.0, 6.0), 5.0, 1.0, lo, hi), Some(1000));
        assert_eq!(crater_damage_permille(Vec2::new(8.0, 2.0), 3.0, 1.0, lo, hi), None);
    }
}
