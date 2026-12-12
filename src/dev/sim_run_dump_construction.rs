//! `construction_sites` dump section (debug only, counts no verdicts) for
//! `tools/sim_review/construction_chart.py`: one row per construction site — centre tile, phase,
//! stage progress, per-material bill (required / delivered / consumed), damage stage, and sim
//! ticks spent in each phase so far. `site_id` joins `logistics_legs` / `logistics` rows.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;
use serde_json::json;

use crate::construction::{DestructibleDamage, SiteStageProgress};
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

type SiteRow<'a> = (
    &'a ConstructionSite,
    Option<&'a PlannedSite>,
    Option<&'a SiteStageProgress>,
    Option<&'a SiteResourceManifest>,
    Option<&'a DestructibleDamage>,
    Option<&'a SiteFootprint>,
    Option<&'a LogisticsOrderSiteId>,
    Has<crate::construction::SiteStructuralRoles>,
);

/// Writes the `construction_sites` section.
pub fn dump_construction_sites_section(
    arm: Res<SimDumpArm>,
    sites: Query<SiteRow>,
    water: crate::systems::water::WaterTileProbe,
    mut clocks: Local<HashMap<u64, PhaseClock>>,
    mut dump: ResMut<SimRunDump>,
) {
    let now = arm.tick;
    for (site, ..) in &sites {
        let phase = format!("{:?}", site.phase);
        let c = clocks.entry(site.site_id).or_insert_with(|| PhaseClock { phase: phase.clone(), since_tick: now, ..default() });
        if c.phase != phase {
            *c.ticks_by_phase.entry(std::mem::replace(&mut c.phase, phase)).or_default() += now.saturating_sub(c.since_tick);
            c.since_tick = now;
        }
    }
    if !arm.due {
        return;
    }
    let rows: Vec<_> = sites
        .iter()
        .map(|(site, planned, stage, manifest, damage, fp, sid, roles)| {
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
            json!({
                "construction_id": site.site_id,
                "site_id": sid.map(|s| s.0 .0),
                "archetype": format!("{:?}", site.archetype),
                "catalog_id": planned.and_then(|p| p.catalog_id.clone()),
                "phase": format!("{:?}", site.phase),
                "progress": stage.map(|s| s.progress),
                "readiness": site.operational_readiness,
                "damage_stage": damage.map(|d| format!("{:?}", d.stage)),
                "tile": centre,
                "footprint_tiles": fp.map_or(0, |f| f.tiles.len()),
                "materials": materials,
                "ticks_in_phase": clock.map(|c| now.saturating_sub(c.since_tick)),
                "ticks_by_phase": ticks_by_phase,
                "flood": { "depth_max_m": depth, "speed_max_mps": speed, "planned": planned.is_some(), "roles": roles },
            })
        })
        .collect();
    dump.put_value("construction_sites", json!({ "tick": now, "sites": rows }));
}
