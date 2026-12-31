//! Power-light dump (data only — no verdicts): every building / street / entrance lamp the voxel
//! view derives, at world XZ (m), with its state. One narrow reader, one section
//! (`power_lights`). Chart: `tools/sim_review/power_lights_chart.py`.

use bevy::prelude::*;
use serde_json::json;

use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::gui::StreetLightSettings;
use crate::render::pixel_world::power_lights::{BuildingPowerLights, StreetLightKind, StreetPowerLights};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Most lamps of each kind written.
const POWER_LIGHTS_DUMP_CAP: usize = 6000;

/// Writes the `power_lights` section.
pub fn dump_power_lights_section(
    arm: Res<SimDumpArm>,
    buildings: Option<Res<BuildingPowerLights>>,
    street: Option<Res<StreetPowerLights>>,
    settings: Option<Res<StreetLightSettings>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let m = TILE_METRES_GAMEPLAY;
    let mut counts = std::collections::BTreeMap::<String, u32>::new();
    let building_rows: Vec<_> = buildings
        .as_deref()
        .map(|b| b.lights.as_slice())
        .unwrap_or_default()
        .iter()
        .inspect(|l| *counts.entry(format!("building_{}", l.state.label())).or_default() += 1)
        .take(POWER_LIGHTS_DUMP_CAP)
        .map(|l| json!([l.centre.x * m, l.centre.y * m, l.state.label(), [l.lo.x * m, l.lo.y * m, l.hi.x * m, l.hi.y * m]]))
        .collect();
    let street_rows: Vec<_> = street
        .as_deref()
        .map(|s| s.lights.as_slice())
        .unwrap_or_default()
        .iter()
        .inspect(|l| {
            let kind = match l.kind {
                StreetLightKind::Road => "street",
                StreetLightKind::Entrance => "entrance",
            };
            *counts.entry(format!("{kind}_{}", l.state.label())).or_default() += 1;
        })
        .take(POWER_LIGHTS_DUMP_CAP)
        .map(|l| {
            let kind = match l.kind {
                StreetLightKind::Road => "street",
                StreetLightKind::Entrance => "entrance",
            };
            json!([l.at.x * m, l.at.y * m, l.state.label(), kind])
        })
        .collect();
    let s = settings.as_deref().cloned().unwrap_or_default();
    dump.put_value(
        "power_lights",
        json!({
            "settings": {"enabled": s.enabled, "spacing_m": s.own_spacing_m, "at_entrances": s.at_entrances},
            "counts": counts,
            "buildings_x_z_state_box_m": building_rows,
            "street_x_z_state_kind": street_rows,
        }),
    );
}
