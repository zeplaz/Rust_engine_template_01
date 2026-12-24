//! Operational plants as draw-demand consumers (closes the loop: finished building -> its
//! inputs become demands the supply advisor can serve).
//!
//! The plant's physical consumption stays in `ResourceFlowNode` (the buffer is mirrored into order
//! stock by `bridge_plant_stock`). Each demand publishes the plant's nominal draw of that input
//! (`rate_per_tick` at the order sim's one-tick-per-simulated-second convention) so lines are
//! sized for steady flow and an empty buffer reads Starving; the order sim does not draw it a
//! second time (`ConsumerKind::drawn_by_order_sim`).

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::economy::resource_flow::ResourceFlowNode;

use super::construction_demand::ConstructionDemandBook;
use super::model::{CargoKind, ConsumerKind, Priority, SiteId};
use super::plugin::{
    LogisticsOrderRequest, LogisticsOrderSimRes, LogisticsOrderSite, LogisticsOrderSiteId, LogisticsSiteRegistry,
};
use super::sim::LogisticsOrderCommand;
use super::snapshot::SiteRole;

/// Units of each input a plant asks logistics to keep on hand.
pub const PLANT_INPUT_BUFFER_UNITS: u32 = crate::economy::resource_flow::INPUT_BUFFER_TARGET as u32;
/// Reorder at a quarter of the buffer.
pub const PLANT_INPUT_REORDER_UNITS: u32 = 12;

/// Consumption tags that are not hauled cargo.
#[must_use]
pub fn is_cargo_tag(tag: &str) -> bool {
    !crate::economy::facility_inputs::is_supply_input_tag(tag)
}

/// What this system last published per plant (`(input tag, draw per minute)`), so it only sends
/// changes.
#[derive(Resource, Debug, Default)]
pub struct PlantDemandBook {
    pub published: BTreeMap<SiteId, Vec<(String, u32)>>,
}

/// Nominal draw per hauled input of a flow node, in units per simulated minute. Inputs listed
/// twice add up.
#[must_use]
pub fn plant_input_draw_per_min(node: &ResourceFlowNode, ticks_per_minute: u32) -> Vec<(String, u32)> {
    let mut by_tag: BTreeMap<String, f32> = BTreeMap::new();
    for r in node.consumption.iter().filter(|r| is_cargo_tag(&r.tag)) {
        *by_tag.entry(r.tag.clone()).or_default() += r.rate_per_tick.max(0.0);
    }
    by_tag
        .into_iter()
        .map(|(tag, per_tick)| (tag, (per_tick * ticks_per_minute as f32).ceil() as u32))
        .collect()
}

/// Publish one demand per hauled input of every plant endpoint.
pub fn sync_plant_input_demands_system(
    mut book: ResMut<PlantDemandBook>,
    construction: Res<ConstructionDemandBook>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    plants: Query<(&LogisticsOrderSiteId, &LogisticsOrderSite, &ResourceFlowNode, Option<&crate::construction::DamBody>)>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let ticks_per_minute = sim.as_ref().map_or(60, |s| s.sim.config.ticks_per_minute.max(1));
    let mut live: Vec<SiteId> = Vec::new();
    for (sid, site, node, dam) in &plants {
        // Still being built: the construction demands own this site's demand slots.
        if site.role != SiteRole::Plant || construction.published.contains_key(&sid.0) {
            continue;
        }
        // A collapsed dam runs nothing: it takes back what it asked for.
        if dam.is_some_and(|d| d.damage_stage.is_terminal()) {
            for (tag, _) in book.published.remove(&sid.0).unwrap_or_default() {
                requests.write(LogisticsOrderRequest(LogisticsOrderCommand::RetractDemand {
                    site: sid.0,
                    cargo: CargoKind::new(tag),
                }));
            }
            continue;
        }
        live.push(sid.0);
        let inputs = plant_input_draw_per_min(node, ticks_per_minute);
        if book.published.get(&sid.0) == Some(&inputs) {
            continue;
        }
        for (tag, draw_rate_per_min) in &inputs {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::PublishDemand {
                site: sid.0,
                cargo: CargoKind::new(tag.clone()),
                consumer: ConsumerKind::Plant,
                buffer_target: PLANT_INPUT_BUFFER_UNITS,
                reorder_point: PLANT_INPUT_REORDER_UNITS,
                draw_rate_per_min: *draw_rate_per_min,
                priority: Priority::Normal,
            }));
        }
        book.published.insert(sid.0, inputs);
    }
    book.published.retain(|id, _| live.contains(id));
}

/// Stock level a faction depot asks for of each cargo its plants make.
pub const DEPOT_STOCKPILE_TARGET: u32 = 2000;
/// The depot reorders from its plants below this.
pub const DEPOT_STOCKPILE_REORDER: u32 = 1500;

/// Placeholder civil-market draw (units per simulated minute) a depot burns for each cargo whose
/// registry consumers include `"Market"`. Sized near one refinery's per-product output per minute
/// so a single refinery cannot fill the depot and stall; replace with real town / air-ops demand.
pub const MARKET_DRAW_PER_MIN: u32 = 30;

/// Draw a depot publishes for `tag`: the market placeholder when the registry lists a `Market`
/// consumer, otherwise 0 (pure stockpile).
#[must_use]
pub fn depot_draw_rate_per_min(reg: Option<&super::cargo_registry::CargoKindRegistry>, tag: &str) -> u32 {
    if reg.is_some_and(|r| r.has_consumer(tag, "Market")) {
        MARKET_DRAW_PER_MIN
    } else {
        0
    }
}

/// Depot stockpile demands this system published, `(depot, cargo)`.
#[derive(Resource, Debug, Default)]
pub struct DepotStockDemandBook {
    pub published: std::collections::BTreeSet<(SiteId, String)>,
}

/// A plant's output goes to its owner's nearest depot: that depot publishes a stockpile demand
/// (`ConsumerKind::Depot`, no draw) for every hauled cargo the plant makes, so the auto-supply /
/// AI lines carry product out of the plant buffer. Without a sink a plant fills its
/// `ResourceFlowNode::output_buffer_cap` and stands idle for good. Cargo the plant also consumes is skipped (no
/// plant <-> depot loop).
pub fn sync_depot_stock_demands_system(
    snapshot: Res<super::plugin::LogisticsOrdersSnapshotRes>,
    construction: Res<ConstructionDemandBook>,
    mut book: ResMut<DepotStockDemandBook>,
    cargo_reg: Option<Res<super::cargo_registry::CargoKindRegistry>>,
    plants: Query<(&LogisticsOrderSiteId, &LogisticsOrderSite, &ResourceFlowNode)>,
    sim: Option<Res<LogisticsOrderSimRes>>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let snap = &snapshot.0;
    let mut want: std::collections::BTreeSet<(SiteId, String)> = std::collections::BTreeSet::new();
    for (sid, site, node) in &plants {
        if site.role != SiteRole::Plant || construction.published.contains_key(&sid.0) {
            continue;
        }
        let Some(plant) = snap.site(sid.0) else { continue };
        let depot = snap
            .sites_of(plant.owner, SiteRole::Depot)
            .map(|d| {
                let (dx, dz) = (d.world_xz[0] - plant.world_xz[0], d.world_xz[1] - plant.world_xz[1]);
                (dx * dx + dz * dz, d.id)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id);
        let Some(depot) = depot else { continue };
        for r in node.production.iter().filter(|r| is_cargo_tag(&r.tag)) {
            if node.consumption.iter().any(|c| c.tag == r.tag) {
                continue;
            }
            want.insert((depot, r.tag.clone()));
        }
    }
    for (depot, tag) in want.difference(&book.published) {
        requests.write(LogisticsOrderRequest(LogisticsOrderCommand::PublishDemand {
            site: *depot,
            cargo: CargoKind::new(tag.clone()),
            consumer: ConsumerKind::Depot,
            buffer_target: DEPOT_STOCKPILE_TARGET,
            reorder_point: DEPOT_STOCKPILE_REORDER,
            draw_rate_per_min: depot_draw_rate_per_min(cargo_reg.as_deref(), tag),
            priority: Priority::Low,
        }));
    }
    // A load empties the book but keeps the saved demands. Once every saved site is back (or given
    // up), take over the stockpile demands no plant asks for, so they are retracted below. The
    // levels and priority tell them apart from demands the player or a haul published.
    if let (Some(sim), Some(registry)) = (sim.as_deref(), registry.as_deref()) {
        if registry.pending_rebind.is_empty() {
            for (key, d) in &sim.sim.demands {
                if d.consumer == ConsumerKind::Depot
                    && d.priority == Priority::Low
                    && d.buffer_target == DEPOT_STOCKPILE_TARGET
                    && d.reorder_point == DEPOT_STOCKPILE_REORDER
                {
                    let key = (key.0, key.1 .0.clone());
                    if !want.contains(&key) {
                        book.published.insert(key);
                    }
                }
            }
        }
    }
    for (depot, tag) in book.published.difference(&want) {
        if snap.site(*depot).is_some() {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::RetractDemand {
                site: *depot,
                cargo: CargoKind::new(tag.clone()),
            }));
        }
    }
    book.published = want;
}

#[cfg(test)]
mod depot_market_tests {
    use super::*;
    use crate::economy::logistics::orders::cargo_registry::CargoKindRegistry;

    #[test]
    fn market_tags_draw_and_others_do_not() {
        let reg = CargoKindRegistry::default();
        for tag in ["Gasoline", "JetFuel", "Residue"] {
            assert_eq!(depot_draw_rate_per_min(Some(&reg), tag), MARKET_DRAW_PER_MIN, "{tag}");
        }
        assert_eq!(depot_draw_rate_per_min(Some(&reg), "Diesel"), 0);
        assert_eq!(depot_draw_rate_per_min(None, "Gasoline"), 0);
    }
}

#[cfg(test)]
mod collapsed_dam_tests {
    use super::*;
    use crate::construction::{DamBody, DestructibleDamageStage};
    use crate::economy::resource_flow::ResourceRate;

    /// A wrecked dam went on ordering water, and trucks went on bringing it.
    #[test]
    fn a_collapsed_dam_takes_back_its_orders() {
        let mut app = App::new();
        app.init_resource::<PlantDemandBook>()
            .init_resource::<ConstructionDemandBook>()
            .add_message::<LogisticsOrderRequest>()
            .add_systems(Update, sync_plant_input_demands_system);
        let dam = app
            .world_mut()
            .spawn((
                LogisticsOrderSiteId(SiteId(7)),
                LogisticsOrderSite {
                    name: "dam".into(),
                    owner: super::super::model::OwnerId(0),
                    role: SiteRole::Plant,
                    position_m: None,
                },
                ResourceFlowNode {
                    catalog_id: "dam".into(),
                    inventory: Default::default(),
                    buffer_by_tag: Default::default(),
                    throughput_limit: 1.0,
                    production: Vec::new(),
                    consumption: vec![ResourceRate { tag: "Water".into(), resource: None, rate_per_tick: 1.0 }],
                    output_buffer_cap: crate::economy::resource_flow::OUTPUT_BUFFER_CAP,
                },
                DamBody::default(),
            ))
            .id();
        let mut sent = |app: &mut App| -> Vec<LogisticsOrderCommand> {
            app.update();
            app.world_mut().resource_mut::<Messages<LogisticsOrderRequest>>().drain().map(|r| r.0).collect()
        };
        assert!(matches!(sent(&mut app)[..], [LogisticsOrderCommand::PublishDemand { site: SiteId(7), .. }]));
        app.world_mut().get_mut::<DamBody>(dam).unwrap().damage_stage = DestructibleDamageStage::Collapsed;
        assert!(matches!(sent(&mut app)[..], [LogisticsOrderCommand::RetractDemand { site: SiteId(7), .. }]));
        assert!(sent(&mut app).is_empty(), "said once");
    }
}
