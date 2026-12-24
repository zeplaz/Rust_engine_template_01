//! Per-faction auto-supply: turns unserved draw demands into standing lines.
//!
//! The advisor ([`suggest_lines_for_unserved`]) only proposes; this system sends its proposals
//! as ordinary [`LogisticsOrderRequest`]s for every faction whose policy is on. AI factions and
//! headless runs default to on; the player's default is off in a windowed game (the orders panel
//! has the toggle and a one-shot "Auto-supply" button) and on without a UI.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::advisor::{best_source_for, suggest_lines_for_unserved};
use super::model::{OrderId, OrderStatus, OwnerId, WaitReason};
use super::sim::LogisticsOrderCommand;
use super::plugin::{LogisticsOrderRequest, LogisticsOrdersSnapshotRes};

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

/// Send the advisor's lines for every enabled faction that has unserved demands, and re-source
/// lines stuck on an empty or hostile source.
pub fn auto_supply_unserved_system(
    policy: Res<AutoSupplyPolicy>,
    snapshot: Res<LogisticsOrdersSnapshotRes>,
    attention: Option<Res<crate::systems::sim_attention::SimAttentionFrame>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
    mut last_pass: Local<u64>,
    mut blocked_since: Local<std::collections::BTreeMap<OrderId, u64>>,
) {
    let snap = &snapshot.0;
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
    for o in snap.standing_lines().filter(|o| policy.enabled(o.owner)) {
        let hostile = o.status == OrderStatus::Waiting(WaitReason::HostileSite);
        if !hostile && o.status != OrderStatus::Waiting(WaitReason::SourceEmpty) {
            blocked_since.remove(&o.id);
            continue;
        }
        let since = *blocked_since.entry(o.id).or_insert(snap.tick);
        if snap.tick < since + RESOURCE_AFTER_TICKS {
            continue;
        }
        let Some(demand) = snap.demands.iter().find(|d| d.site == o.sink && d.cargo == o.cargo) else {
            continue;
        };
        // A new source cannot open a hostile destination, and the replacement line belongs to the
        // demand's owner: never hand another faction's sink (help for a town) over that way.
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
            requests.write(LogisticsOrderRequest(cmd));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::logistics::orders::access::SiteAccess;
    use crate::economy::logistics::orders::model::{CargoKind, ConsumerKind, Priority, SiteId};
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

    #[test]
    fn a_line_from_a_source_turned_hostile_moves_to_an_allowed_one() {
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
        sim.apply(LogisticsOrderCommand::CreateStandingLine {
            owner: OwnerId::PLAYER,
            source: ALLY,
            sink: FRONT,
            cargo,
            priority: Priority::Normal,
            vehicle_cap: None,
        });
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
        assert!(sent(&mut app, &sim, &meta, 100).is_empty(), "waits before giving up on the source");
        let cancel = sent(&mut app, &sim, &meta, 100 + RESOURCE_AFTER_TICKS);
        assert!(matches!(cancel[..], [LogisticsOrderCommand::Cancel { .. }]), "{cancel:?}");

        sim.apply(cancel[0].clone());
        let next = sent(&mut app, &sim, &meta, 200);
        assert!(
            matches!(next[..], [LogisticsOrderCommand::CreateStandingLine { source: OWN, sink: FRONT, .. }]),
            "{next:?}"
        );
    }
}
