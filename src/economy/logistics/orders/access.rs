//! Who may receive an order: a haul may not start or end at a site held by a hostile faction.
//!
//! The order sim stays pure: [`publish_order_site_access_system`] hands it who holds each site and
//! which owners may not deal with them. `create_order` is the one place that reads it, so player,
//! AI and scenario orders are all judged the same way. When the picture changes, the sim also
//! rechecks accepted orders: no new trips, and loads bound for a hostile site come back.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use super::model::{OwnerId, SiteId};
use super::plugin::{LogisticsOrderSimRes, LogisticsSiteRegistry};
use super::snapshot::SiteRole;
use crate::strategic::{FactionRelationBook, MAX_STRATEGIC_FACTION_SLOTS};

/// Published site ownership. Empty (nothing refused) until the adapter fills it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteAccess {
    /// Faction holding each site.
    pub holders: BTreeMap<SiteId, OwnerId>,
    /// `(order owner, site holder)` pairs that are hostile to each other.
    pub hostile: BTreeSet<(OwnerId, OwnerId)>,
    /// Depot sites (truck repair).
    pub depots: BTreeSet<SiteId>,
}

/// Which end of the order was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderEnd {
    Source,
    Destination,
}

/// Why an order was not accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderRefusal {
    HostileSite { end: OrderEnd, site: SiteId, name: String, holder: OwnerId },
}

impl std::fmt::Display for OrderRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostileSite { end, name, holder, .. } => {
                let end = match end {
                    OrderEnd::Source => "source",
                    OrderEnd::Destination => "destination",
                };
                write!(f, "order refused: {end} {name} is held by hostile faction {}", holder.0)
            }
        }
    }
}

impl SiteAccess {
    /// Holder of `site` when `owner` is hostile to it.
    #[must_use]
    pub fn hostile_holder(&self, owner: OwnerId, site: SiteId) -> Option<OwnerId> {
        self.holders.get(&site).copied().filter(|h| self.hostile.contains(&(owner, *h)))
    }
}

/// Site holders from the registry, hostile pairs from the relation book (read only).
#[must_use]
pub fn site_access(registry: &LogisticsSiteRegistry, relations: Option<&FactionRelationBook>) -> SiteAccess {
    // Sites still waiting to rebind after a load keep their saved holder.
    let holders: BTreeMap<SiteId, OwnerId> = registry
        .pending_rebind
        .iter()
        .map(|s| (s.id, s.owner))
        .chain(registry.meta.iter().map(|(&id, m)| (id, m.owner)))
        .collect();
    let mut hostile = BTreeSet::new();
    if let Some(book) = relations {
        for holder in holders.values().copied().collect::<BTreeSet<_>>() {
            for slot in 0..MAX_STRATEGIC_FACTION_SLOTS as u8 {
                if book.hostile_pair(slot, holder.0) {
                    hostile.insert((OwnerId(slot), holder));
                }
            }
        }
    }
    let depots = registry
        .pending_rebind
        .iter()
        .map(|s| (s.id, s.role))
        .chain(registry.meta.iter().map(|(&id, m)| (id, m.role)))
        .filter(|(_, role)| *role == SiteRole::Depot)
        .map(|(id, _)| id)
        .collect();
    SiteAccess { holders, hostile, depots }
}

/// Runs between site registration and the order requests of the same frame.
pub fn publish_order_site_access_system(
    mut sim: ResMut<LogisticsOrderSimRes>,
    registry: Res<LogisticsSiteRegistry>,
    relations: Option<Res<FactionRelationBook>>,
) {
    let access = site_access(&registry, relations.as_deref());
    if sim.sim.site_access != access {
        sim.sim.set_site_access(access);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::economy::logistics::orders::model::{CargoKind, Priority};
    use crate::economy::logistics::orders::sim::{CommandOutcome, LogisticsOrderCommand, LogisticsOrderSim, SimConfig};
    use crate::economy::logistics::orders::snapshot::SiteMeta;
    use crate::strategic::EngagementPosture;

    const HOME: SiteId = SiteId(1);
    const OWN: SiteId = SiteId(2);
    const ENEMY: SiteId = SiteId(3);
    const FRIEND: SiteId = SiteId(4);
    const NEUTRAL: SiteId = SiteId(5);

    fn world() -> World {
        let mut world = World::new();
        let mut res = LogisticsOrderSimRes { sim: LogisticsOrderSim::new(SimConfig::default()), last_outcomes: Vec::new() };
        let mut registry = LogisticsSiteRegistry::default();
        for (id, owner, name) in [(HOME, 0, "home"), (OWN, 0, "own"), (ENEMY, 1, "enemy depot"), (FRIEND, 2, "friend"), (NEUTRAL, 3, "neutral")] {
            res.sim.sites.insert(id, name.into());
            registry.meta.insert(id, SiteMeta { name: name.into(), owner: OwnerId(owner), ..Default::default() });
        }
        let mut book = FactionRelationBook::default();
        book.set_posture(0, 2, EngagementPosture::DefendZone);
        world.insert_resource(res);
        world.insert_resource(registry);
        world.insert_resource(book);
        world.run_system_once(publish_order_site_access_system).unwrap();
        world
    }

    fn line(world: &mut World, owner: u8, source: SiteId, sink: SiteId) -> CommandOutcome {
        world.resource_mut::<LogisticsOrderSimRes>().sim.apply(LogisticsOrderCommand::CreateStandingLine {
            owner: OwnerId(owner),
            source,
            sink,
            cargo: CargoKind::new("steel"),
            priority: Priority::Normal,
            vehicle_cap: None,
        })
    }

    #[test]
    fn a_hostile_site_is_refused_at_either_end_for_player_and_ai() {
        let mut w = world();
        for (owner, source, sink, end) in [
            (0, HOME, ENEMY, OrderEnd::Destination),
            (0, ENEMY, HOME, OrderEnd::Source),
            (1, ENEMY, HOME, OrderEnd::Destination),
        ] {
            match line(&mut w, owner, source, sink) {
                CommandOutcome::Refused(OrderRefusal::HostileSite { end: e, .. }) => assert_eq!(e, end),
                other => panic!("{other:?}"),
            }
        }
        let sim = &w.resource::<LogisticsOrderSimRes>().sim;
        assert!(sim.orders.is_empty());
        assert_eq!(sim.rejected[0].1, "order refused: destination enemy depot is held by hostile faction 1");
    }

    #[test]
    fn own_friendly_and_neutral_hauls_are_accepted() {
        let mut w = world();
        for sink in [OWN, FRIEND, NEUTRAL] {
            assert!(matches!(line(&mut w, 0, HOME, sink), CommandOutcome::CreatedOrder(_)), "{sink:?}");
        }
    }

    #[test]
    fn a_site_awaiting_rebind_keeps_its_holder_and_no_book_refuses_nothing() {
        let mut registry = LogisticsSiteRegistry::default();
        registry.pending_rebind.push(crate::economy::logistics::orders::persistence::SavedSite::from_meta(
            ENEMY,
            &SiteMeta { owner: OwnerId(1), ..Default::default() },
        ));
        let book = FactionRelationBook::default();
        assert_eq!(site_access(&registry, Some(&book)).hostile_holder(OwnerId::PLAYER, ENEMY), Some(OwnerId(1)));
        assert_eq!(site_access(&registry, None).hostile_holder(OwnerId::PLAYER, ENEMY), None);
    }
}
