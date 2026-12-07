//! Depot personnel. Fronts publish a `personnel` demand from the TOE deficit, and
//! nothing in the building catalog outputs that tag, so each depot grows a capped
//! pool the troop trucks can haul.

use bevy::prelude::*;

use super::model::CargoKind;
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::sim::LogisticsOrderCommand;
use super::snapshot::SiteRole;

pub const PERSONNEL_CARGO: &str = "personnel";
/// Persons added to a depot each simulated minute, until [`DEPOT_PERSONNEL_CAP`].
pub const DEPOT_PERSONNEL_PER_MIN: u32 = 6;
pub const DEPOT_PERSONNEL_CAP: u32 = 120;

/// How many persons to add when a depot already holds `on_hand`.
#[must_use]
pub fn personnel_drip(on_hand: u32) -> u32 {
    DEPOT_PERSONNEL_PER_MIN.min(DEPOT_PERSONNEL_CAP.saturating_sub(on_hand))
}

/// Once per simulated minute, top up every depot's personnel pool.
pub fn replenish_depot_personnel_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    mut last_minute: Local<u64>,
) {
    let tpm = u64::from(sim.sim.config.ticks_per_minute.max(1));
    let minute = sim.sim.tick / tpm;
    if minute == 0 || minute == *last_minute {
        return;
    }
    *last_minute = minute;
    let cargo = CargoKind::new(PERSONNEL_CARGO);
    let depots: Vec<_> = registry
        .meta
        .iter()
        .filter(|(_, meta)| meta.role == SiteRole::Depot)
        .map(|(id, _)| *id)
        .collect();
    for site in depots {
        let have = sim.sim.stock.get(site, &cargo).on_hand;
        let add = personnel_drip(have);
        if add == 0 {
            continue;
        }
        sim.sim.apply(LogisticsOrderCommand::AddStock {
            site,
            cargo: cargo.clone(),
            amount: add,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drip_fills_toward_the_cap_and_then_stops() {
        assert_eq!(personnel_drip(0), DEPOT_PERSONNEL_PER_MIN);
        assert_eq!(personnel_drip(DEPOT_PERSONNEL_CAP - 2), 2);
        assert_eq!(personnel_drip(DEPOT_PERSONNEL_CAP), 0);
        assert_eq!(personnel_drip(DEPOT_PERSONNEL_CAP + 10), 0);
    }
}
