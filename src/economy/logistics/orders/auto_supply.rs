//! Per-faction auto-supply: turns unserved draw demands into standing lines.
//!
//! The advisor ([`suggest_lines_for_unserved`]) only proposes; this system sends its proposals
//! as ordinary [`LogisticsOrderRequest`]s for every faction whose policy is on. AI factions and
//! headless runs default to on; the player's default is off in a windowed game (the orders panel
//! has the toggle and a one-shot "Auto-supply" button) and on without a UI.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::advisor::{best_source_for, suggest_lines_for_unserved};
use super::model::{CargoKind, OrderId, OrderStatus, OwnerId, Priority, SiteId, WaitReason};
use super::sim::LogisticsOrderCommand;
use super::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};
use super::snapshot::OrderRow;

/// Which factions get standing lines created for their unserved demands automatically.
#[derive(Resource, Clone, Debug)]
pub struct AutoSupplyPolicy {
    /// Default for [`OwnerId::PLAYER`] when it has no explicit entry (the panel plugin turns
    /// this off in a windowed game).
    pub player_default: bool,
    /// Explicit per-faction choice (panel toggle, scenario scripts).
    pub per_owner: BTreeMap<OwnerId, bool>,
    /// Order-sim ticks between passes.
    pub interval_ticks: u64,
}

impl Default for AutoSupplyPolicy {
    fn default() -> Self {
        Self {
            player_default: true,
            per_owner: BTreeMap::new(),
            interval_ticks: 5,
        }
    }
}

impl AutoSupplyPolicy {
    #[must_use]
    pub fn enabled(&self, owner: OwnerId) -> bool {
        self.per_owner
            .get(&owner)
            .copied()
            .unwrap_or(owner != OwnerId::PLAYER || self.player_default)
    }

    pub fn set(&mut self, owner: OwnerId, on: bool) {
        self.per_owner.insert(owner, on);
    }
}

/// An unattended full-capture run (`--test visual`: auto world-gen, proof capture, auto exit) has
/// nobody at the orders panel, so the player's slot is supplied like a headless run. Applied once,
/// and only when nothing (panel toggle, scenario script) has chosen for the player explicitly.
pub fn unattended_player_auto_supply_system(
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut policy: ResMut<AutoSupplyPolicy>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Some(launch) = launch else { return };
    *done = true;
    if launch.full_capture_active() && !policy.per_owner.contains_key(&OwnerId::PLAYER) {
        policy.set(OwnerId::PLAYER, true);
    }
}

/// A standing line whose source has been empty or hostile this long is re-sourced when another
/// allowed site holds the cargo. The old source comes back only if the normal pick chooses it.
pub const RESOURCE_AFTER_TICKS: u64 = 30;

/// A line let go because its receiver turned hostile, remembered so it can come back.
pub struct ReleasedLine {
    owner: OwnerId,
    source: SiteId,
    sink: SiteId,
    cargo: String,
    priority: Priority,
    vehicle_cap: Option<u32>,
}

/// Send the advisor's lines for every enabled faction that has unserved demands, re-source
/// lines stuck on an empty or hostile source, and release lines to a hostile receiver until
/// relations recover. Lines the player made by hand are never changed: they stay and show
/// their reason.
pub fn auto_supply_unserved_system(
    policy: Res<AutoSupplyPolicy>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    attention: Option<Res<crate::systems::sim_attention::SimAttentionFrame>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut last_pass: Local<u64>,
    mut blocked_since: Local<std::collections::BTreeMap<OrderId, u64>>,
    mut released: Local<Vec<ReleasedLine>>,
) {
    let snap = &snapshot.0;
    // An earlier save or a new world: what was remembered belongs to the other timeline.
    if snap.tick < *last_pass {
        *last_pass = 0;
        blocked_since.clear();
        released.clear();
    }
    // FIDELITY-1 B6: stretch auto-supply cadence when player theater is Aggregate.
    let interval_mul: u64 = attention.as_ref().map_or(1, |a| {
        if a.player_theater_active {
            1
        } else {
            2
        }
    });
    if snap.tick < *last_pass + policy.interval_ticks.max(1).saturating_mul(interval_mul) {
        return;
    }
    *last_pass = snap.tick;
    blocked_since.retain(|id, _| snap.orders.iter().any(|o| o.id == *id));
    released.retain(|l| {
        let (Some(source), Some(sink)) = (snap.site(l.source), snap.site(l.sink)) else {
            return false;
        };
        let hostile = |holder: OwnerId| snap.hostile.contains(&(l.owner, holder));
        if hostile(source.owner) || hostile(sink.owner) || !policy.enabled(l.owner) {
            return true;
        }
        // Someone may have set up the same haul again in the meantime.
        let replaced = snap.standing_lines().any(|o| {
            o.owner == l.owner
                && o.sink == l.sink
                && o.cargo == l.cargo
                && !o.status.is_terminal()
                && o.status != OrderStatus::Cancelling
        });
        if !replaced {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::automatic(
                LogisticsOrderCommand::CreateStandingLine {
                    owner: l.owner,
                    source: l.source,
                    sink: l.sink,
                    cargo: CargoKind::new(l.cargo.clone()),
                    priority: l.priority,
                    vehicle_cap: l.vehicle_cap,
                },
            )));
        }
        false
    });
    // Other factions have no hand-made lines to protect.
    let ours = |o: &&OrderRow| o.owner != OwnerId::PLAYER || snap.auto_made.contains(&o.id);
    for o in snap.standing_lines().filter(|o| policy.enabled(o.owner)).filter(ours) {
        let hostile = o.status == OrderStatus::Waiting(WaitReason::HostileSite);
        if !hostile && o.status != OrderStatus::Waiting(WaitReason::SourceEmpty) {
            blocked_since.remove(&o.id);
            continue;
        }
        let since = *blocked_since.entry(o.id).or_insert(snap.tick);
        if snap.tick < since + RESOURCE_AFTER_TICKS {
            continue;
        }
        if snap.site(o.sink).is_some_and(|s| snap.hostile.contains(&(o.owner, s.owner))) {
            // No other site has this demand, so there is nothing to re-aim at. Cancelling lets
            // loads already on board finish their trip.
            released.push(ReleasedLine {
                owner: o.owner,
                source: o.source,
                sink: o.sink,
                cargo: o.cargo.clone(),
                priority: o.priority,
                vehicle_cap: o.vehicle_cap,
            });
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
            blocked_since.remove(&o.id);
            continue;
        }
        let Some(demand) = snap.demands.iter().find(|d| d.site == o.sink && d.cargo == o.cargo) else {
            continue;
        };
        // The replacement line belongs to the demand's owner: never hand another faction's sink (help for a town) over that way.
        if hostile && demand.owner != o.owner {
            continue;
        }
        if best_source_for(snap, demand).is_some_and(|better| better != o.source) {
            // The replacement line is created by the pass below once this one is gone.
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::Cancel { order: o.id }));
            blocked_since.remove(&o.id);
        }
    }
    let mut owners: Vec<OwnerId> = snap.demands.iter().map(|d| d.owner).collect();
    owners.sort();
    owners.dedup();
    for owner in owners.into_iter().filter(|o| policy.enabled(*o)) {
        for cmd in suggest_lines_for_unserved(snap, owner).commands {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::automatic(cmd)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::access::SiteAccess;
    use crate::economy::logistics::orders::model::ConsumerKind;
    use crate::economy::logistics::orders::sim::{LogisticsOrderSim, SimConfig, TravelModel};
    use crate::economy::logistics::orders::snapshot::{build_snapshot, SiteMeta, SiteRole};

    const ALLY: SiteId = SiteId(1);
    const OWN: SiteId = SiteId(2);
    const FRONT: SiteId = SiteId(3);

    struct Flat;
    impl TravelModel for Flat {
        fn travel_ticks(&self, _: SiteId, _: SiteId, _: f32) -> Option<u32> {
            Some(10)
        }
    }

    fn sent(app: &mut App, sim: &LogisticsOrderSim, meta: &BTreeMap<SiteId, SiteMeta>, tick: u64) -> Vec<LogisticsOrderCommand> {
        let mut snap = build_snapshot(sim, meta, &Flat);
        snap.tick = tick;
        app.insert_resource(LogisticsOrdersSnapshotRes(snap));
        app.update();
        app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().map(|r| r.0).collect()
    }

    /// `owner`'s depot supplies a friend's front, then the two fall out.
    fn line_to_a_receiver_turned_hostile(owner: OwnerId, by_hand: bool) -> (App, LogisticsOrderSim, BTreeMap<SiteId, SiteMeta>) {
        let cargo = CargoKind::new("ammo");
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let mut meta = BTreeMap::new();
        for (id, holder, role) in [(OWN, owner, SiteRole::Depot), (FRONT, OwnerId(2), SiteRole::Front)] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site: id, name: format!("site {}", id.0) });
            meta.insert(id, SiteMeta { owner: holder, role, ..Default::default() });
        }
        sim.apply(LogisticsOrderCommand::SetStock { site: OWN, cargo: cargo.clone(), on_hand: 100 });
        sim.apply(LogisticsOrderCommand::PublishDemand {
            site: FRONT,
            cargo: cargo.clone(),
            consumer: ConsumerKind::Unit,
            buffer_target: 20,
            reorder_point: 10,
            draw_rate_per_min: 0,
            priority: Priority::Normal,
        });
        let line = LogisticsOrderCommand::CreateStandingLine {
            owner,
            source: OWN,
            sink: FRONT,
            cargo,
            priority: Priority::High,
            vehicle_cap: Some(2),
        };
        sim.apply(if by_hand { line } else { LogisticsOrderCommand::automatic(line) });
        sim.set_site_access(SiteAccess {
            holders: [(OWN, owner), (FRONT, OwnerId(2))].into(),
            hostile: [(owner, OwnerId(2))].into(),
            ..Default::default()
        });
        sim.tick(&Flat);

        let mut app = App::new();
        app.add_message::<LogisticsOrderRequest>()
            .init_resource::<AutoSupplyPolicy>()
            .add_systems(Update, auto_supply_unserved_system);
        (app, sim, meta)
    }

    #[test]
    fn a_line_to_a_hostile_receiver_is_released_and_returns_when_relations_recover() {
        let owner = OwnerId(1);
        let (mut app, mut sim, meta) = line_to_a_receiver_turned_hostile(owner, true);
        assert!(sent(&mut app, &sim, &meta, 100).is_empty(), "waits before letting go");
        let cancel = sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS);
        assert!(matches!(cancel[..], [LogisticsOrderCommand::Cancel { .. }]), "{cancel:?}");
        sim.apply(cancel[0].clone());
        let snap = build_snapshot(&sim, &meta, &Flat);
        assert!(snap.standing_lines().all(|o| o.status == OrderStatus::Cancelled));
        assert!(snap.site(OWN).expect("own depot").stock.iter().all(|r| r.reserved_out == 0));
        assert!(sent(&mut app, &sim, &meta, 200).is_empty(), "stays released while hostile");

        sim.set_site_access(SiteAccess::default());
        let back = sent(&mut app, &sim, &meta, 300);
        let [LogisticsOrderCommand::Automatic(line)] = &back[..] else { panic!("{back:?}") };
        assert!(
            matches!(
                **line,
                LogisticsOrderCommand::CreateStandingLine {
                    owner: OwnerId(1),
                    source: OWN,
                    sink: FRONT,
                    priority: Priority::High,
                    vehicle_cap: Some(2),
                    ..
                }
            ),
            "{back:?}"
        );
    }

    #[test]
    fn a_player_line_to_a_hostile_receiver_is_left_alone() {
        let (mut app, sim, meta) = line_to_a_receiver_turned_hostile(OwnerId::PLAYER, true);
        assert!(sent(&mut app, &sim, &meta, 100).is_empty());
        assert!(sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS).is_empty());
    }

    #[test]
    fn an_order_from_an_old_save_loads_as_made_by_hand() {
        let (_, sim, _) = line_to_a_receiver_turned_hostile(OwnerId::PLAYER, false);
        let order = sim.orders.values().next().expect("the line");
        assert!(order.auto_made);
        let mut saved = serde_json::to_value(order).expect("serializes");
        saved.as_object_mut().expect("a map").remove("auto_made");
        let loaded: crate::economy::logistics::orders::model::Order =
            serde_json::from_value(saved).expect("old save loads");
        assert!(!loaded.auto_made);
    }

    #[test]
    fn an_auto_player_line_to_a_hostile_receiver_is_released() {
        let (mut app, sim, meta) = line_to_a_receiver_turned_hostile(OwnerId::PLAYER, false);
        assert!(sent(&mut app, &sim, &meta, 100).is_empty());
        let cancel = sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS);
        assert!(matches!(cancel[..], [LogisticsOrderCommand::Cancel { .. }]), "{cancel:?}");
    }

    /// The player's depot line to their front, drawing on an ally who has turned hostile.
    fn player_line_from_a_source_turned_hostile(by_hand: bool) -> (App, LogisticsOrderSim, BTreeMap<SiteId, SiteMeta>) {
        let cargo = CargoKind::new("ammo");
        let mut sim = LogisticsOrderSim::new(SimConfig::default());
        let mut meta = BTreeMap::new();
        for (id, owner, role) in [(ALLY, 2, SiteRole::Depot), (OWN, 0, SiteRole::Depot), (FRONT, 0, SiteRole::Front)] {
            sim.apply(LogisticsOrderCommand::RegisterSite { site: id, name: format!("site {}", id.0) });
            meta.insert(id, SiteMeta { owner: OwnerId(owner), role, ..Default::default() });
        }
        for site in [ALLY, OWN] {
            sim.apply(LogisticsOrderCommand::SetStock { site, cargo: cargo.clone(), on_hand: 100 });
        }
        sim.apply(LogisticsOrderCommand::PublishDemand {
            site: FRONT,
            cargo: cargo.clone(),
            consumer: ConsumerKind::Unit,
            buffer_target: 20,
            reorder_point: 10,
            draw_rate_per_min: 0,
            priority: Priority::Normal,
        });
        let line = LogisticsOrderCommand::CreateStandingLine {
            owner: OwnerId::PLAYER,
            source: ALLY,
            sink: FRONT,
            cargo,
            priority: Priority::Normal,
            vehicle_cap: None,
        };
        sim.apply(if by_hand { line } else { LogisticsOrderCommand::automatic(line) });
        sim.set_site_access(SiteAccess {
            holders: [(ALLY, OwnerId(2))].into(),
            hostile: [(OwnerId::PLAYER, OwnerId(2))].into(),
            ..Default::default()
        });
        sim.tick(&Flat);

        let mut app = App::new();
        app.add_message::<LogisticsOrderRequest>()
            .init_resource::<AutoSupplyPolicy>()
            .add_systems(Update, auto_supply_unserved_system);
        (app, sim, meta)
    }

    #[test]
    fn a_hand_line_on_a_hostile_source_stays() {
        let (mut app, sim, meta) = player_line_from_a_source_turned_hostile(true);
        assert!(sent(&mut app, &sim, &meta, 100).is_empty());
        assert!(sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS).is_empty());
    }

    #[test]
    fn an_auto_line_from_a_source_turned_hostile_moves_to_an_allowed_one() {
        let (mut app, mut sim, meta) = player_line_from_a_source_turned_hostile(false);
        assert!(sent(&mut app, &sim, &meta, 100).is_empty(), "waits before giving up on the source");
        let cancel = sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS);
        assert!(matches!(cancel[..], [LogisticsOrderCommand::Cancel { .. }]), "{cancel:?}");

        sim.apply(cancel[0].clone());
        let next = sent(&mut app, &sim, &meta, 200);
        let [LogisticsOrderCommand::Automatic(line)] = &next[..] else { panic!("{next:?}") };
        assert!(
            matches!(**line, LogisticsOrderCommand::CreateStandingLine { source: OWN, sink: FRONT, .. }),
            "{next:?}"
        );
    }
}
