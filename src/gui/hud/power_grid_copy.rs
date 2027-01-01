//! Locked power grid HUD copy — [`src/dev/design_power_grid_copy_v1.md`] §hover.

use crate::entities::production::power::frequency::Restart;
use crate::entities::production::power::protection::starters;
use crate::entities::production::power::IslandFlow;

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
    format!("#{}  {:.2} Hz {}  Reserve {:.1} MW{cut}{waits}", island.id, f.hz, f.label(), f.reserve_mw)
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
}
