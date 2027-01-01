//! Locked power grid HUD copy — [`src/dev/design_power_grid_copy_v1.md`] §hover.

use crate::entities::production::power::frequency::Restart;
use crate::entities::production::power::protection::starters;
use crate::entities::production::power::{IslandFlow, NodeVoltage};
use crate::infrastructure::VoltageClass;

pub const POWER_HOVER_TRANSFORMER_TITLE: &str = "Distribution transformer";
pub const POWER_HOVER_SUBSTATION_TITLE: &str = "Grid substation";

pub const POWER_HOVER_STATUS_ONLINE: &str = "● Online";
pub const POWER_HOVER_STATUS_OFFLINE: &str = "○ Offline";
pub const POWER_HOVER_STATUS_DAMAGED: &str = "◆ Damaged";
pub const POWER_HOVER_STATUS_DESTROYED: &str = "× Destroyed";
pub const POWER_HOVER_STATUS_OVERLOAD: &str = "▲ Overload";

pub const POWER_HOVER_LOAD: &str = "Load";
pub const POWER_HOVER_CAPACITY: &str = "Capacity";
pub const POWER_HOVER_FEEDS: &str = "Feeds";
pub const POWER_HOVER_LINKS: &str = "Links";
pub const POWER_HOVER_VOLTAGE_MIXED: &str = "Mixed voltage";

pub const POWER_HOVER_YARD_BUS: &str = "bus + breakers";

/// Voltage of the focused site, for its card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteSupply {
    pub voltage: NodeVoltage,
    /// Gets less use out of its power than it was sent.
    pub low: bool,
    /// Stands still although power arrives.
    pub stopped: bool,
    /// Also cut because the grid is short, which the card then says itself.
    pub shed: bool,
}

/// Where the voltage is lost and what helps, in plain words.
fn voltage_cure(voltage: &NodeVoltage) -> String {
    let Some((class, km)) = voltage.cause() else {
        return "Place a plant or substation nearer.".to_owned();
    };
    let (name, higher) = match class {
        VoltageClass::Low => ("low", "Use a medium or high voltage line, add"),
        VoltageClass::Medium => ("medium", "Use a high voltage line, add"),
        VoltageClass::High => ("high", "Add"),
    };
    format!("{km:.1} km of {name} voltage line. {higher} a second line, or place a substation nearer.")
}

/// Add the site's voltage to its card, and name low voltage where the report blames the grid.
pub(super) fn add_site_voltage(lines: &mut Vec<String>, supply: &SiteSupply) {
    let share = supply.voltage.share * 100.0;
    if !supply.low {
        lines.push(format!("Voltage: {share:.0} %"));
        return;
    }
    if !supply.shed {
        for line in lines.iter_mut() {
            *line = line
                .replace("grid overloaded", "low voltage")
                .replace("no power: not connected to a power plant", "no power: voltage too low")
                .replace("not connected to a power plant", "voltage too low");
        }
    }
    let effect = if supply.stopped { "Too low to run anything" } else { "Lamps dim and work slows" };
    lines.push(format!("Low voltage: {share:.0} %. {effect}"));
    lines.push(format!("Cause: {}", voltage_cure(&supply.voltage)));
}

/// Voltage at both ends of a line; empty without power.
pub(super) fn line_voltage(from: Option<&NodeVoltage>, to: Option<&NodeVoltage>, brownout: f32) -> Vec<String> {
    let (Some(a), Some(b)) = (from, to) else { return Vec::new() };
    let (high, low) = if b.share > a.share { (b, a) } else { (a, b) };
    let mut lines = vec![format!("Voltage: {:.0} % to {:.0} %", high.share * 100.0, low.share * 100.0)];
    if low.share < brownout {
        lines.push(format!("Low voltage: {}", voltage_cure(low)));
    }
    lines
}

/// What a dark grid waits for, in plain words. `None` while it runs.
fn island_waits_for(island: &IslandFlow) -> Option<String> {
    if island.frequency.hz > 0.0 {
        return None;
    }
    Some(match island.frequency.restart {
        Some(Restart::In(s)) => format!("Starts again in {:.0} s", s.ceil()),
        Some(Restart::NeedsStarter) => {
            let kinds: Vec<String> = starters().iter().map(|k| format!("{k:?}").to_lowercase()).collect();
            format!("Waits for a working {} plant, or a line to a live grid", kinds.join(" or "))
        }
        None if island.plants == 0 => "Waits for a plant, or a line to a live grid".to_owned(),
        None => "Waits for its plants to give power".to_owned(),
    })
}

/// Shared readout for the power dropdown and the selected line's endpoints.
pub(super) fn island_readout(island: &IslandFlow) -> String {
    let f = island.frequency;
    let cut = if island.shed_mw > 0.0 { format!("  Cut {:.1} MW", island.shed_mw) } else { String::new() };
    let waits = island_waits_for(island).map_or_else(String::new, |w| format!("  {w}"));
    let low = island.lowest.map_or_else(String::new, |v| {
        let sites = if island.low_sites == 1 { "site" } else { "sites" };
        format!("  Low voltage at {} {sites}, worst {:.0} %: {}", island.low_sites, v.share * 100.0, voltage_cure(&v))
    });
    format!("#{}  {:.2} Hz {}  Reserve {:.1} MW{cut}{waits}{low}", island.id, f.hz, f.label(), f.reserve_mw)
}

#[must_use]
pub fn power_hover_feeds_fmt(n: u32) -> String {
    format!("{n} consumers")
}

#[must_use]
pub fn power_hover_links_fmt(lines: u32, upstream: u32) -> String {
    format!("{lines} lines · {upstream} upstream")
}

#[must_use]
pub fn power_hover_capacity_fmt(used: f32, max: f32) -> String {
    format!("{used:.1} / {max:.1} MVA")
}

#[must_use]
pub fn power_hover_yard_fmt(width: u32, depth: u32) -> String {
    format!("{width}×{depth} · {POWER_HOVER_YARD_BUS}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_grid_says_what_it_waits_for() {
        let mut island = IslandFlow { plants: 1, ..Default::default() };
        assert!(!island_readout(&island).contains("Waits"));
        island.frequency.hz = 0.0;
        island.frequency.restart = Some(Restart::NeedsStarter);
        assert!(island_readout(&island).ends_with("Waits for a working hydro or gas plant, or a line to a live grid"));
        island.frequency.restart = Some(Restart::In(11.2));
        assert!(island_readout(&island).ends_with("Starts again in 12 s"));
        island.frequency.restart = None;
        assert!(island_readout(&island).ends_with("Waits for its plants to give power"));
        island.plants = 0;
        assert!(island_readout(&island).ends_with("Waits for a plant, or a line to a live grid"));
    }

    #[test]
    fn low_voltage_names_the_line_and_the_cure() {
        let far = NodeVoltage::after(VoltageClass::Low, 9.0, 0.19);
        let island = IslandFlow { plants: 1, low_sites: 2, lowest: Some(far), ..Default::default() };
        assert!(island_readout(&island).ends_with(
            "Low voltage at 2 sites, worst 81 %: 9.0 km of low voltage line. \
             Use a medium or high voltage line, add a second line, or place a substation nearer."
        ));

        let report = || vec!["Power: 55% (grid overloaded)".to_owned()];
        let mut supply = SiteSupply { voltage: far, low: true, stopped: false, shed: false };
        let mut lines = report();
        add_site_voltage(&mut lines, &supply);
        assert_eq!(lines[..2], ["Power: 55% (low voltage)", "Low voltage: 81 %. Lamps dim and work slows"]);
        assert!(lines[2].starts_with("Cause: 9.0 km of low voltage line."));

        supply.stopped = true;
        let mut lines = vec!["Power: 0% (not connected to a power plant)".to_owned()];
        add_site_voltage(&mut lines, &supply);
        assert_eq!(lines[..2], ["Power: 0% (voltage too low)", "Low voltage: 81 %. Too low to run anything"]);

        // A grid that is also short keeps its own line.
        supply.shed = true;
        let mut lines = report();
        add_site_voltage(&mut lines, &supply);
        assert_eq!(lines[0], "Power: 55% (grid overloaded)");

        let near = NodeVoltage::after(VoltageClass::Low, 1.0, 0.02);
        assert_eq!(line_voltage(Some(&near), Some(&near), 0.9), ["Voltage: 98 % to 98 %"]);
        assert_eq!(line_voltage(Some(&far), Some(&near), 0.9)[0], "Voltage: 98 % to 81 %");
        assert!(line_voltage(None, Some(&near), 0.9).is_empty());
    }
}
