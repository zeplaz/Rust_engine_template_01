//! VD-5 â€” repair damaged sites + clear rubble so pads can be rebuilt.
//!
//! Standing sites: restore column integrity / damage stage / dam columns and clear the
//! destruction mask on the footprint. Rubble pads: grade positive ground deltas back to flat
//! (and drop debris route blocks) so the construction funnel can commit again.
//!
//! Bridge / power repair stays in their own modules; this is the building / dam path.

use bevy::prelude::*;

use super::dam_barrier::DamBody;
use super::demolish::{
    DestructibleDamage, DestructibleDamageStage, SiteColumnIntegrity,
};
use crate::economy::logistics::DebrisRouteBlockBook;
use crate::render::pixel_world::DestructionMaskBook;
use crate::strategic::{ConstructionSite, SiteFootprint};
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue, GroundDeltaBook};

/// Requests to repair a still-standing damaged site (entity id).
#[derive(Resource, Debug, Default, Clone)]
pub struct SiteRepairQueue {
    pub entities: Vec<Entity>,
}

impl SiteRepairQueue {
    pub fn enqueue(&mut self, e: Entity) {
        if !self.entities.contains(&e) {
            self.entities.push(e);
        }
    }
}

/// Requests to clear rubble / crater heaps under footprint tiles (rebuild prep).
#[derive(Resource, Debug, Default, Clone)]
pub struct ClearRubbleQueue {
    pub tiles: Vec<IVec2>,
}

impl ClearRubbleQueue {
    pub fn enqueue_tiles(&mut self, tiles: impl IntoIterator<Item = IVec2>) {
        for t in tiles {
            if !self.tiles.contains(&t) {
                self.tiles.push(t);
            }
        }
    }
}

/// Restore a site's structural damage to intact (columns + ladder + dam body).
///
/// Returns how many columns were restored (0 if already intact / missing).
#[must_use]
pub fn repair_site_columns(
    columns: Option<&mut SiteColumnIntegrity>,
    damage: Option<&mut DestructibleDamage>,
    dam: Option<&mut DamBody>,
) -> u32 {
    let mut n = 0u32;
    if let Some(cols) = columns {
        for c in &mut cols.columns {
            if *c < 0.999 {
                *c = 1.0;
                n = n.saturating_add(1);
            }
        }
    }
    if let Some(dmg) = damage {
        if dmg.stage != DestructibleDamageStage::Intact {
            *dmg = DestructibleDamage::default();
            n = n.saturating_add(1);
        } else {
            // Columns can be worn with the ladder still Intact: forget that cause too.
            dmg.causes = Default::default();
        }
    }
    if let Some(body) = dam {
        let mut touched = false;
        for c in &mut body.column_integrity {
            if *c < 0.999 {
                *c = 1.0;
                touched = true;
            }
        }
        if body.integrity_01 < 0.999
            || body.damage_stage != DestructibleDamageStage::Intact
        {
            body.integrity_01 = 1.0;
            body.damage_stage = DestructibleDamageStage::Intact;
            touched = true;
        }
        if body.powerhouse_integrity_01 < 0.999 {
            body.powerhouse_integrity_01 = 1.0;
            touched = true;
        }
        body.powerhouse_causes = Default::default();
        if touched {
            n = n.saturating_add(1);
        }
    }
    n
}

/// Build a Grade op that flattens positive rubble heaps under `tiles` (and a 1-tile halo).
#[must_use]
pub fn clear_rubble_grade_cells(
    book: &GroundDeltaBook,
    tiles: &[IVec2],
) -> Vec<(IVec2, f32)> {
    if tiles.is_empty() || book.width == 0 {
        return Vec::new();
    }
    let mut cells = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &t in tiles {
        for dz in -1..=1 {
            for dx in -1..=1 {
                let p = IVec2::new(t.x + dx, t.y + dz);
                if !seen.insert(p) {
                    continue;
                }
                // Loose heap only: graded fill under the site is its foundation, not rubble.
                let d = book.loose_at(p.x, p.y);
                if d > 0.05 {
                    // Negative grade cancels the heap (sole writer still drains via queue).
                    cells.push((p, -d));
                }
            }
        }
    }
    cells
}

/// Drain [`SiteRepairQueue`]: restore damage + clear mask on the footprint.
pub fn apply_site_repairs_system(
    mut queue: ResMut<SiteRepairQueue>,
    mut mask: Option<ResMut<DestructionMaskBook>>,
    mut log: Option<ResMut<crate::sim::effects::PlayerEventLog>>,
    tick: Option<Res<crate::systems::sim_control::SimTick>>,
    mut sites: Query<(
        Entity,
        &SiteFootprint,
        Option<&mut SiteColumnIntegrity>,
        Option<&mut DestructibleDamage>,
        Option<&mut DamBody>,
        Option<&ConstructionSite>,
    )>,
) {
    if queue.entities.is_empty() {
        return;
    }
    let ids = std::mem::take(&mut queue.entities);
    for e in ids {
        let Ok((_, fp, mut cols, mut dmg, mut dam, _)) = sites.get_mut(e) else {
            continue;
        };
        let n = repair_site_columns(cols.as_deref_mut(), dmg.as_deref_mut(), dam.as_deref_mut());
        if n == 0 {
            continue;
        }
        if let Some(mask) = mask.as_mut() {
            mask.clear_tiles(fp.tiles.iter().copied());
        }
        if let (Some(log), true) = (log.as_deref_mut(), dam.is_some()) {
            use crate::sim::effects::{player_event_site_ref, push_recovery_row, PlayerEventCategory, DAM_REPAIRED_LABEL};
            let at = player_event_site_ref("dam", Some(fp)).unwrap_or_else(|| format!("dam({e})"));
            push_recovery_row(log, tick.as_ref().map_or(0, |t| t.0), PlayerEventCategory::Build, at, DAM_REPAIRED_LABEL);
        }
        bevy::log::info!(
            target: "construction::site_repair",
            entity = ?e,
            columns = n,
            "site structure repaired"
        );
    }
}

/// Drain [`ClearRubbleQueue`]: flatten heaps and drop debris route blocks on those tiles.
pub fn apply_clear_rubble_system(
    mut queue: ResMut<ClearRubbleQueue>,
    book: Option<Res<GroundDeltaBook>>,
    mut deform: Option<ResMut<GroundDeformQueue>>,
    mut debris: Option<ResMut<DebrisRouteBlockBook>>,
) {
    if queue.tiles.is_empty() {
        return;
    }
    let tiles = std::mem::take(&mut queue.tiles);
    if let (Some(book), Some(deform)) = (book.as_ref(), deform.as_mut()) {
        let cells = clear_rubble_grade_cells(book, &tiles);
        if !cells.is_empty() {
            deform.push(GroundDeformOp::Grade { cells });
        }
    }
    if let Some(debris) = debris.as_mut() {
        for t in &tiles {
            if debris.blocked.remove(&format!("t{}_{}", t.x, t.y)) {
                debris.revision = debris.revision.saturating_add(1);
            }
        }
    }
}

/// Convenience: enqueue repair for a site and clear rubble under its footprint in one call.
pub fn enqueue_repair_and_clear_rubble(
    repair: &mut SiteRepairQueue,
    clear: &mut ClearRubbleQueue,
    entity: Entity,
    footprint: &SiteFootprint,
) {
    repair.enqueue(entity);
    clear.enqueue_tiles(footprint.tiles.iter().copied());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::demolish::DESTRUCTIBLE_COLLAPSE_INTEGRITY;

    #[test]
    fn repair_restores_a_flooded_powerhouse_and_forgets_its_cause() {
        use crate::construction::destruction::DamageCause;
        let mut dam = DamBody { powerhouse: true, powerhouse_integrity_01: 1.0, ..Default::default() };
        let house = std::slice::from_mut(&mut dam.powerhouse_integrity_01);
        dam.powerhouse_causes.set(DamageCause::Flood, house, 0, 0.0);
        assert!(!dam.powerhouse_causes.is_empty());
        assert_eq!(repair_site_columns(None, None, Some(&mut dam)), 1);
        assert_eq!(dam.powerhouse_integrity_01, 1.0);
        assert!(dam.powerhouse_causes.is_empty());
    }

    #[test]
    fn repair_restores_columns_and_damage_stage() {
        let mut cols = SiteColumnIntegrity {
            columns: vec![0.2, 1.0, 0.4],
        };
        let mut dmg = DestructibleDamage {
            stage: DestructibleDamageStage::Compromised,
            held_micros: 0,
            ..Default::default()
        };
        let n = repair_site_columns(Some(&mut cols), Some(&mut dmg), None);
        assert!(n >= 2);
        assert!(cols.columns.iter().all(|&c| c >= 0.999));
        assert_eq!(dmg.stage, DestructibleDamageStage::Intact);
        let _ = DESTRUCTIBLE_COLLAPSE_INTEGRITY;
    }

    #[test]
    fn clear_rubble_grades_down_positive_heaps() {
        let mut book = GroundDeltaBook::default();
        book.width = 8;
        book.height = 8;
        book.delta_m = vec![0.0; 64];
        let i = 3 * 8 + 3;
        book.delta_m[i] = 2.5;
        let cells = clear_rubble_grade_cells(&book, &[IVec2::new(3, 3)]);
        assert!(cells.iter().any(|(t, d)| *t == IVec2::new(3, 3) && *d < -2.0));
    }

    #[test]
    fn apply_site_repair_clears_mask() {
        let mut app = App::new();
        app.init_resource::<SiteRepairQueue>();
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(16, 16);
        mask.mark_tile(2, 2, 2);
        app.insert_resource(mask);
        let e = app
            .world_mut()
            .spawn((
                SiteFootprint {
                    tiles: vec![IVec2::new(2, 2)],
                    layer: crate::strategic::LayerType::Surface,
                },
                SiteColumnIntegrity {
                    columns: vec![0.3],
                },
                DestructibleDamage {
                    stage: DestructibleDamageStage::Scarred,
                    held_micros: 0,
                    ..Default::default()
                },
            ))
            .id();
        app.world_mut().resource_mut::<SiteRepairQueue>().enqueue(e);
        app.add_systems(Update, apply_site_repairs_system);
        app.update();
        assert_eq!(app.world().resource::<DestructionMaskBook>().cell(2, 2), 0);
        assert!(
            app.world()
                .get::<SiteColumnIntegrity>(e)
                .unwrap()
                .columns[0]
                >= 0.999
        );
    }
}
