//! Plain-language report of one site or plant for the info panel (presentation reads, never writes).
//!
//! Building sites report stage progress, the material bill and why they are held. Operational
//! plants report production rate, workforce and power (with the town / grid they come from), input
//! and output buffers, and every reason output is below capacity.

use crate::economy::backup_power::BackupFuel;
use crate::economy::facility_inputs::{is_supply_input_tag, FacilityInputs, PowerState};
use crate::economy::resource_flow::{
    resource_type_from_tag, FacilityFlowState, ResourceFlowNode, INPUT_BUFFER_TARGET,
};
use crate::construction::SiteStageProgress;
use crate::strategic::{ConstructionSite, SiteMaterialStarved, SiteResourceManifest};
use crate::strategic::SiteConstructionPhase;

/// What a power plant sends to the grid.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridFeed {
    pub connected: bool,
    /// Taken by the grid now.
    pub sent_mw: f32,
    /// What the plant could send now.
    pub available_mw: f32,
    pub rated_mw: f32,
}

impl GridFeed {
    fn line(&self) -> String {
        let Self { connected, sent_mw, available_mw, rated_mw } = *self;
        if available_mw < 0.05 {
            let grid = if connected { "" } else { ", and no line to the grid" };
            return format!("Power to the grid: none, not generating (rated {rated_mw:.0} MW){grid}");
        }
        if !connected {
            return format!("Power to the grid: none, no line to the grid ({available_mw:.1} MW ready)");
        }
        format!("Power to the grid: {sent_mw:.1} MW sent, {available_mw:.1} MW available (rated {rated_mw:.0} MW)")
    }
}

/// Units of `tag` on the node (typed resources live in `inventory`, designer tags in `buffer_by_tag`).
#[must_use]
pub fn node_amount(node: &ResourceFlowNode, tag: &str) -> f32 {
    match resource_type_from_tag(tag) {
        Some(rt) => node.inventory.get(&rt).copied().unwrap_or(0.0),
        None => node.buffer_by_tag.get(tag).copied().unwrap_or(0.0),
    }
}

/// Units produced per sim tick right now: throughput cap scaled by workforce / power and by input
/// starvation, zero while every output buffer is full.
#[must_use]
pub fn production_rate_per_tick(
    node: &ResourceFlowNode,
    state: &FacilityFlowState,
    inputs: Option<&FacilityInputs>,
) -> f32 {
    if state.output_full {
        return 0.0;
    }
    let supply = inputs.map_or(1.0, FacilityInputs::factor);
    let nominal: f32 = node.production.iter().map(|r| r.rate_per_tick).sum();
    nominal.min(node.throughput_limit * state.output_scale * supply)
}

fn pct(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// The running backup units and their megawatts, e.g. `solar 3 MW, diesel 10 MW`.
fn backup_mix(i: &FacilityInputs) -> String {
    let running: Vec<String> = BackupFuel::ORDER
        .iter()
        .zip(i.backup_mw)
        .filter(|(_, mw)| *mw > 0.05)
        .map(|(fuel, mw)| format!("{} {mw:.0} MW", fuel.label()))
        .collect();
    running.join(", ")
}

/// Everything wrong with a plant's output, most blocking first.
#[must_use]
pub fn stall_reasons(
    node: &ResourceFlowNode,
    state: &FacilityFlowState,
    inputs: Option<&FacilityInputs>,
) -> Vec<String> {
    let mut out = Vec::new();
    if state.output_full {
        out.push("output full: logistics must haul product away (production paused)".to_string());
    }
    if let Some(i) = inputs {
        match i.power_state {
            PowerState::Disconnected => out.push("no power: not connected to a power plant".to_string()),
            PowerState::Overloaded => out.push(format!("grid overloaded: power at {}%", pct(i.power))),
            PowerState::Backup if i.power < 1.0 => {
                out.push(format!("backup units too small: power at {}%", pct(i.power)));
            }
            _ => {}
        }
        if i.backup_dry {
            out.push("backup generator out of diesel".to_string());
        }
        if i.workforce <= 0.0 {
            out.push(match &i.town {
                Some((town, _)) => format!("no workers available from {town}"),
                None => "no workers: no town within commute range".to_string(),
            });
        } else if i.workforce < 1.0 {
            out.push(format!("short of workers: {}% staffed", pct(i.workforce)));
        }
    }
    let short: Vec<&str> = node
        .consumption
        .iter()
        .filter(|r| !is_supply_input_tag(&r.tag))
        .filter(|r| node_amount(node, &r.tag) < r.rate_per_tick)
        .map(|r| r.tag.as_str())
        .collect();
    if !short.is_empty() {
        out.push(format!("inputs short: {} (request a supply line)", short.join(", ")));
    }
    out
}

/// Panel lines for one site entity. Returns an empty list for a site with nothing to report.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn facility_report_lines(
    catalog_id: &str,
    site: &ConstructionSite,
    stage: Option<&SiteStageProgress>,
    manifest: Option<&SiteResourceManifest>,
    starved: Option<&SiteMaterialStarved>,
    node: Option<&ResourceFlowNode>,
    state: Option<&FacilityFlowState>,
    inputs: Option<&FacilityInputs>,
    grid: Option<&GridFeed>,
) -> Vec<String> {
    let mut lines = Vec::new();
    match (site.phase, node, state) {
        (SiteConstructionPhase::Operational, Some(node), Some(state)) => {
            lines.push(format!("{catalog_id} - operational"));
            let feeds_grid = node.feeds_grid();
            lines.extend(grid.filter(|_| feeds_grid).map(GridFeed::line));
            let rate = production_rate_per_tick(node, state, inputs);
            let outputs: Vec<&str> = node.production.iter().map(|r| r.tag.as_str()).collect();
            if !outputs.is_empty() && !feeds_grid {
                let nominal: f32 = node.production.iter().map(|r| r.rate_per_tick).sum();
                let of = if nominal > 0.0 { rate / nominal } else { 0.0 };
                lines.push(format!("Output: {rate:.2} /tick of {} ({}% of nominal)", outputs.join(", "), pct(of)));
            }
            // A power plant needs no feed of its own; its workers only show when a town supplies them.
            if let Some(i) = inputs.filter(|i| !feeds_grid || i.town.is_some() || i.workforce < 1.0) {
                lines.push(match &i.town {
                    Some((town, metres)) => {
                        format!("Workforce: {}% from {town} ({:.1} km)", pct(i.workforce), metres / 1000.0)
                    }
                    None if i.workforce >= 1.0 => "Workforce: not modelled".to_string(),
                    None => format!("Workforce: {}% (no town in commute range)", pct(i.workforce)),
                });
                if !feeds_grid {
                    lines.push(match i.power_state {
                        PowerState::Unmodelled => "Power: not modelled".to_string(),
                        PowerState::Disconnected => "Power: 0% (not connected to a power plant)".to_string(),
                        PowerState::Connected => "Power: 100% (grid connected)".to_string(),
                        PowerState::Overloaded => format!("Power: {}% (grid overloaded)", pct(i.power)),
                        PowerState::Backup => format!("Power: {}% (on backup: {})", pct(i.power), backup_mix(i)),
                    });
                }
            }
            let ins: Vec<String> = node
                .consumption
                .iter()
                .filter(|r| !is_supply_input_tag(&r.tag))
                .map(|r| format!("{} {:.0}/{:.0}", r.tag, node_amount(node, &r.tag), INPUT_BUFFER_TARGET))
                .collect();
            if !ins.is_empty() {
                lines.push(format!("Inputs: {}", ins.join(", ")));
            }
            let outs: Vec<String> = node
                .production
                .iter()
                .map(|r| {
                    let have = node_amount(node, &r.tag);
                    let cap = node.output_buffer_cap;
                    let full = if have >= cap - f32::EPSILON { " FULL" } else { "" };
                    format!("{} {have:.0}/{cap:.0}{full}", r.tag)
                })
                .collect();
            if !outs.is_empty() && !feeds_grid {
                lines.push(format!("Stored output: {}", outs.join(", ")));
            }
            let reasons = stall_reasons(node, state, inputs);
            if !reasons.is_empty() {
                lines.push(format!("Held back: {}", reasons.join("; ")));
                lines.push(format!("Next: {}", reasons[0]));
            } else if rate <= 0.0 && !outputs.is_empty() && !feeds_grid {
                lines.push("Next: check feed, power and workers before expanding the plant".into());
            }
        }
        _ => {
            let progress = stage.map_or(0.0, |s| s.progress);
            if site.phase.is_built() {
                // A standing building: its state, not a build percentage.
                lines.push(format!("{catalog_id} - {}", format!("{:?}", site.phase).to_ascii_lowercase()));
            } else {
                lines.push(format!("{catalog_id} - {:?} {}%", site.phase, pct(progress)));
            }
            if let Some(m) = manifest.filter(|_| !site.phase.is_built()) {
                let bill: Vec<String> = [
                    ("Concrete", m.concrete_required, m.delivered_concrete),
                    ("Steel", m.steel_required, m.delivered_steel),
                    ("Diesel", m.fuel_required, m.delivered_fuel),
                    ("Machinery", m.machinery_required, m.delivered_machinery),
                ]
                .into_iter()
                .filter(|(_, required, _)| *required > 0.0)
                .map(|(tag, required, delivered)| format!("{tag} {delivered:.0}/{required:.0}"))
                .collect();
                if !bill.is_empty() {
                    lines.push(format!("Materials delivered: {}", bill.join(", ")));
                }
            }
            if let Some(s) = starved {
                let missing: Vec<String> = s.missing.iter().map(|(tag, n)| format!("{tag} x{n}")).collect();
                lines.push(format!("STALLED: waiting for {}", missing.join(", ")));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::building_definitions::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::economy::resource_flow::flow_node_from_definition;

    #[test]
    fn a_power_plant_reports_megawatts_and_nothing_to_haul() {
        let reg = load_building_definitions_from_dir(default_buildings_dir());
        let id = "dam_embankment_hydro_v1";
        let site = ConstructionSite {
            site_id: 1,
            owner: bevy::prelude::Entity::PLACEHOLDER,
            archetype: crate::strategic::SiteArchetype::Factory,
            phase: SiteConstructionPhase::Operational,
            operational_readiness: 1.0,
        };
        let node = flow_node_from_definition(reg.get(id).unwrap());
        let state = FacilityFlowState { output_scale: 1.0, ..Default::default() };
        let report = |feed: GridFeed| {
            let inputs = FacilityInputs::default();
            facility_report_lines(id, &site, None, None, None, Some(&node), Some(&state), Some(&inputs), Some(&feed)).join("\n")
        };
        let running = report(GridFeed { connected: true, sent_mw: 60.0, available_mw: 120.0, rated_mw: 210.0 });
        assert!(running.contains("60.0 MW sent, 120.0 MW available (rated 210 MW)"), "{running}");
        for old in ["Stored", "haul", "Held back", "/tick", "Water", "not modelled"] {
            assert!(!running.contains(old), "{old}: {running}");
        }
        assert!(report(GridFeed { connected: true, rated_mw: 210.0, ..Default::default() }).contains("not generating"));
        assert!(report(GridFeed { available_mw: 9.0, ..Default::default() }).contains("no line to the grid (9.0 MW ready)"));
    }
}
