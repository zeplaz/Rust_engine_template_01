//! `construction_sites` dump section (debug only, counts no verdicts) for
//! `tools/sim_review/construction_chart.py`: one row per construction site — centre tile, phase,
//! stage progress, per-material bill (required / delivered / consumed), damage stage, and sim
//! ticks spent in each phase so far. `site_id` joins `logistics_legs` / `logistics` rows.
//! `walls` is the water touching the building from outside (now and the run's peak); `destroyed`
//! lists removed sites with the demolish funnel's cause and their wall peak.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;
use serde_json::json;

use crate::construction::{CollapsePending, DestroyCause, DestructibleDamage, SiteDestroyed, SiteStageProgress};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::logistics::orders::construction_demand::{manifest_consumed, manifest_material, CONSTRUCTION_MATERIALS};
use crate::economy::logistics::orders::LogisticsOrderSiteId;
use crate::strategic::{ConstructionSite, PlannedSite, SiteFootprint, SiteResourceManifest};

/// Phase clock of one site: current phase, tick it was entered, ticks per phase so far.
#[derive(Default)]
pub struct PhaseClock {
    phase: String,
    since_tick: u64,
    ticks_by_phase: BTreeMap<String, u64>,
}

/// Sim ticks between wall-water samples.
const WALL_SAMPLE_TICKS: u64 = 10;
/// Destroyed sites kept (oldest dropped).
const DESTROYED_KEPT: usize = 256;

/// Deepest water (m) and fastest current (m/s); the two need not be from the same tile or tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct WallWater {
    depth_m: f32,
    speed_mps: f32,
}

impl WallWater {
    fn max(self, o: Self) -> Self {
        Self { depth_m: self.depth_m.max(o.depth_m), speed_mps: self.speed_mps.max(o.speed_mps) }
    }
}

/// Water on the tiles that touch the footprint's walls from outside (4-neighbours).
fn wall_water(tiles: &[IVec2], sample: impl Fn(IVec2) -> (f32, f32)) -> WallWater {
    let set: std::collections::HashSet<IVec2> = tiles.iter().copied().collect();
    tiles
        .iter()
        .flat_map(|t| [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y].map(|d| *t + d))
        .filter(|n| !set.contains(n))
        .fold(WallWater::default(), |w, n| {
            let (depth_m, speed_mps) = sample(n);
            w.max(WallWater { depth_m, speed_mps })
        })
}

fn cause_label(cause: DestroyCause) -> &'static str {
    match cause {
        DestroyCause::Blast { .. } => "blast",
        DestroyCause::Fire => "fire",
        DestroyCause::Structural => "structural",
        DestroyCause::PlayerDemolish => "player_demolish",
    }
}

/// Run-long wall-water peaks per standing site, and the removed sites.
#[derive(Default)]
pub struct WallBook {
    last_sample: Option<u64>,
    peaks: HashMap<Entity, WallWater>,
    destroyed: std::collections::VecDeque<serde_json::Value>,
    destroyed_total: u64,
}

impl WallBook {
    fn removed(&mut self, tick: u64, ev: &SiteDestroyed, now: WallWater) {
        let peak = self.peaks.remove(&ev.entity).unwrap_or_default().max(now);
        self.destroyed_total += 1;
        if self.destroyed.len() >= DESTROYED_KEPT {
            self.destroyed.pop_front();
        }
        self.destroyed.push_back(json!({
            "tick": tick,
            "origin": [ev.origin.x, ev.origin.z],
            "cause": cause_label(ev.cause),
            "wall_depth_peak_m": peak.depth_m,
            "wall_speed_peak_mps": peak.speed_mps,
        }));
    }
}

type SiteRow<'a> = (
    Entity,
    &'a ConstructionSite,
    Option<&'a PlannedSite>,
    Option<&'a SiteStageProgress>,
    Option<&'a SiteResourceManifest>,
    Option<&'a DestructibleDamage>,
    Option<&'a SiteFootprint>,
    Option<&'a LogisticsOrderSiteId>,
    Has<crate::construction::SiteStructuralRoles>,
    Option<&'a CollapsePending>,
    Option<&'a crate::systems::fire::SiteFireState>,
);

/// Writes the `construction_sites` section.
pub fn dump_construction_sites_section(
    arm: Res<SimDumpArm>,
    sites: Query<SiteRow>,
    water: crate::systems::water::WaterTileProbe,
    mut clocks: Local<HashMap<u64, PhaseClock>>,
    mut walls: Local<WallBook>,
    destroyed: Option<MessageReader<SiteDestroyed>>,
    mut dump: ResMut<SimRunDump>,
) {
    let now = arm.tick;
    for (_, site, ..) in &sites {
        let phase = format!("{:?}", site.phase);
        let c = clocks.entry(site.site_id).or_insert_with(|| PhaseClock { phase: phase.clone(), since_tick: now, ..default() });
        if c.phase != phase {
            *c.ticks_by_phase.entry(std::mem::replace(&mut c.phase, phase)).or_default() += now.saturating_sub(c.since_tick);
            c.since_tick = now;
        }
    }
    let sample = |t: IVec2| (water.depth_m(t), water.flow(t).length());
    if let Some(mut destroyed) = destroyed {
        for ev in destroyed.read() {
            walls.removed(now, ev, wall_water(&ev.tiles, sample));
        }
    }
    if arm.due || walls.last_sample.is_none_or(|t| now >= t + WALL_SAMPLE_TICKS) {
        walls.last_sample = Some(now);
        for (e, _, _, _, _, _, fp, ..) in &sites {
            if let Some(f) = fp {
                let w = wall_water(&f.tiles, sample);
                let peak = walls.peaks.entry(e).or_default();
                *peak = peak.max(w);
            }
        }
    }
    if !arm.due {
        return;
    }
    let rows: Vec<_> = sites
        .iter()
        .map(|(e, site, planned, stage, manifest, damage, fp, sid, roles, collapsing, fire)| {
            // Flood on the footprint: deepest water (m) and fastest current (m/s) over its tiles,
            // and whether the site is wired to the flood damage check (structural roles).
            // (against its walls too: the sim flows round a standing building).
            let (depth, speed) = fp.map_or((0.0_f32, 0.0_f32), |f| {
                let set: std::collections::HashSet<IVec2> = f.tiles.iter().copied().collect();
                f.tiles.iter().fold((0.0_f32, 0.0_f32), |(d, v), t| {
                    let (td, tv) = crate::construction::disaster_proxy::flood_at_footprint_tile(&water, *t, &set);
                    (d.max(td), v.max(tv))
                })
            });
            let centre = fp.filter(|f| !f.tiles.is_empty()).map(|f| {
                let s = f.tiles.iter().fold(Vec2::ZERO, |a, t| a + t.as_vec2());
                let c = s / f.tiles.len() as f32 + Vec2::splat(0.5);
                [c.x, c.y]
            });
            let materials: Vec<_> = manifest
                .map(|m| {
                    CONSTRUCTION_MATERIALS
                        .iter()
                        .filter_map(|&tag| {
                            let (required, delivered) = manifest_material(m, tag);
                            (required > 0.0).then(|| {
                                json!({ "cargo": tag, "required": required, "delivered": delivered, "consumed": manifest_consumed(m, tag) })
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let clock = clocks.get(&site.site_id);
            let mut ticks_by_phase = clock.map(|c| c.ticks_by_phase.clone()).unwrap_or_default();
            if let Some(c) = clock {
                *ticks_by_phase.entry(c.phase.clone()).or_default() += now.saturating_sub(c.since_tick);
            }
            let wall = fp.map_or_else(WallWater::default, |f| wall_water(&f.tiles, sample));
            let peak = walls.peaks.get(&e).copied().unwrap_or_default().max(wall);
            json!({
                "construction_id": site.site_id,
                "site_id": sid.map(|s| s.0 .0),
                "archetype": format!("{:?}", site.archetype),
                "catalog_id": planned.and_then(|p| p.catalog_id.clone()),
                "phase": format!("{:?}", site.phase),
                "progress": stage.map(|s| s.progress),
                "readiness": site.operational_readiness,
                "damage_stage": damage.map(|d| format!("{:?}", d.stage)),
                "damage_causes": damage.filter(|d| !d.causes.is_empty()).map(|d| {
                    d.causes
                        .ranked()
                        .into_iter()
                        .map(|c| json!({ "cause": format!("{c:?}"), "share": d.causes.amount(c) }))
                        .collect::<Vec<_>>()
                }),
                "tile": centre,
                "footprint_tiles": fp.map_or(0, |f| f.tiles.len()),
                "materials": materials,
                "ticks_in_phase": clock.map(|c| now.saturating_sub(c.since_tick)),
                "ticks_by_phase": ticks_by_phase,
                "flood": { "depth_max_m": depth, "speed_max_mps": speed, "planned": planned.is_some(), "roles": roles },
                "walls": {
                    "depth_m": wall.depth_m, "speed_mps": wall.speed_mps,
                    "depth_peak_m": peak.depth_m, "speed_peak_mps": peak.speed_mps,
                },
                "collapse_cause": collapsing.map(|c| cause_label(c.cause)),
                // Fire's own record. Blast and flood publish no cause for a site still standing.
                "fire": fire.map(|f| json!({ "stage": format!("{:?}", f.stage), "integrity": f.integrity })),
            })
        })
        .collect();
    dump.put_value(
        "construction_sites",
        json!({ "tick": now, "sites": rows, "destroyed_total": walls.destroyed_total, "destroyed": walls.destroyed }),
    );
}

/// Writes the `site_repairs` section: repairs under way, their bills and how far they are.
pub fn dump_site_repairs_section(
    arm: Res<SimDumpArm>,
    book: Option<Res<crate::construction::SiteRepairBook>>,
    mut changes: Local<super::sim_run_dump_reporters::DumpChanges>,
    mut dump: ResMut<SimRunDump>,
) {
    let Some(book) = book.filter(|_| arm.due) else {
        return;
    };
    // Delivered stock is not necessarily consumed. Keep the observed bill through closure
    // so the final dump can still show the course of a job removed from the live book.
    let mut current = json!({
        "under_way": book.jobs.len(),
        "finished": book.finished_total,
        "rows": book.jobs.iter().take(16).map(|(id, j)| json!({
            "site_id": id,
            "owner": j.owner.0,
            "state": j.state.label(),
            "closing": j.closing,
            "planned_tiles": j.planned,
            "restored_tiles": j.restored,
            "progress": j.progress(),
            "delivered_ratio": j.delivered_ratio(),
            "bill": j.bill.iter().map(|m| json!({"cargo": m.cargo, "needed": m.needed, "delivered": m.delivered})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    changes.observe(arm.tick, current.clone());
    current["changes"] = json!(changes.rows);
    dump.put_value("site_repairs", current);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_water_reads_only_the_tiles_outside_the_walls() {
        let tiles = [IVec2::new(1, 1), IVec2::new(2, 1)];
        let w = wall_water(&tiles, |t| match (t.x, t.y) {
            (1, 1) | (2, 1) => (9.0, 9.0), // own floor
            (0, 1) => (0.4, 1.0),
            (2, 2) => (0.1, 4.0),
            (0, 0) => (7.0, 7.0), // diagonal: touches no wall
            _ => (0.0, 0.0),
        });
        assert_eq!(w, WallWater { depth_m: 0.4, speed_mps: 4.0 });
    }

    #[test]
    fn a_removed_site_keeps_its_cause_and_wall_peak() {
        let mut book = WallBook::default();
        let entity = Entity::PLACEHOLDER;
        book.peaks.insert(entity, WallWater { depth_m: 2.0, speed_mps: 3.0 });
        let ev = SiteDestroyed {
            entity,
            origin: crate::strategic::BuildSiteTile { x: 4, z: 5 },
            tiles: vec![IVec2::new(4, 5)],
            height_m: 6.0,
            material: crate::construction::SiteMaterial::Timber,
            cause: DestroyCause::Structural,
            phase: crate::strategic::SiteConstructionPhase::default(),
        };
        book.removed(40, &ev, WallWater::default());
        assert_eq!(book.destroyed[0]["cause"], "structural");
        assert_eq!(book.destroyed[0]["wall_depth_peak_m"], 2.0);
        assert_eq!(book.destroyed_total, 1);
        assert!(book.peaks.is_empty());
    }
}
