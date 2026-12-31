//! Power-grid dump (data only — no verdicts): utility graph nodes / edges with world XZ (m)
//! and every power-attached building with its footprint box and graph attachment.
//! One narrow reader per section (`power`, `power_flow`, `power_stages`). Charts:
//! `tools/sim_review/power_network_chart.py`, `power_town_stages_chart.py`.

use bevy::prelude::*;
use bevy::ecs::system::SystemParam;
use serde_json::{json, Value};

use crate::ai::faction::power::{PowerSource, SourceChoice};
use crate::construction::{PowerLineWorksBook, SUBSTATION_CATALOG, TRANSFORMER_CATALOG};
use crate::dev::sim_run_dump::{SimDumpArm, SimRunDump};
use crate::economy::activation::BuildingDefinitionRef;
use crate::economy::logistics::orders::FactionSlot;
use crate::entities::production::power::{PowerFlowBook, PowerPlant};
use crate::infrastructure::{
    footprint_attach_rects, PowerAttachBook, PowerBusRole, UtilityConnection, UtilityGraph,
    UtilityNetworkKind,
};
use crate::scenario::ScenarioStageMarked;
use crate::strategic::{ConstructionSite, SiteFootprint};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

pub type PowerDumpPlace = (
    Entity, &'static Transform, Option<&'static PowerPlant>,
    Option<&'static BuildingDefinitionRef>, Option<&'static ConstructionSite>,
);

/// Read-only power-grid records (protection and line works) shared by the two grid reporters.
#[derive(SystemParam)]
pub struct PowerGridRecordReads<'w> {
    switches: Option<Res<'w, crate::entities::production::power::PowerSwitchBook>>,
    events: Option<Res<'w, crate::entities::production::power::PowerEventBook>>,
    trips: Option<Res<'w, crate::entities::production::power::PowerTripBook>>,
    works: Option<Res<'w, PowerLineWorksBook>>,
}

/// Zero demand alone cannot establish an operator's intent. Likewise an attached,
/// unserved load is not necessarily shed (e.g. a temporary protection trip).
fn load_service_status(demand: f32, served: f32, shed: bool, island: Option<u32>) -> &'static str {
    if demand <= f32::EPSILON { "no_demand" }
    else if island.is_none() { "disconnected" }
    else if shed { "shed" }
    else if served + f32::EPSILON < demand { "unserved" }
    else { "served" }
}

/// Why each plant-less island is cut off, read from its boundary links, so a temporary
/// protection trip is told apart from a deliberately opened switch. An island that also
/// borders damage or works gets no entry: the cause is then not established.
fn island_isolation(
    utility: &UtilityGraph,
    flow: &PowerFlowBook,
    attach: &PowerAttachBook,
    switches: Option<&crate::entities::production::power::PowerSwitchBook>,
    trips: Option<&crate::entities::production::power::PowerTripBook>,
) -> std::collections::HashMap<u32, &'static str> {
    use crate::entities::production::power::{GridElement, PowerSwitchState};
    let dead: std::collections::HashSet<u32> =
        flow.islands.iter().filter(|i| i.plants == 0).map(|i| i.id).collect();
    let (mut tripped, mut opened, mut damaged) =
        (std::collections::HashSet::new(), std::collections::HashSet::new(), std::collections::HashSet::new());
    for e in &utility.power_edges {
        let state = switches.and_then(|b| b.by_link.get(&e.link_id)).map(|s| s.state);
        let trip = matches!(state, Some(PowerSwitchState::Tripped | PowerSwitchState::LockedOut))
            || trips.is_some_and(|t| {
                t.tripped.keys().any(|el| match el {
                    GridElement::Line(id) => *id == e.link_id,
                    GridElement::Yard(yard) => attach
                        .attach
                        .get(yard)
                        .is_some_and(|ns| ns.contains(&e.from) || ns.contains(&e.to)),
                })
            });
        let set = if trip {
            &mut tripped
        } else if state == Some(PowerSwitchState::Open) {
            &mut opened
        } else if attach.blocked_links.contains(&e.link_id) && !attach.tripped_links.contains(&e.link_id) {
            &mut damaged
        } else {
            continue;
        };
        for node in [e.from, e.to] {
            if let Some(isl) = flow.island_of_node.get(&node).filter(|i| dead.contains(*i)) {
                set.insert(*isl);
            }
        }
    }
    dead.into_iter()
        .filter(|i| !damaged.contains(i))
        .filter_map(|i| {
            if tripped.contains(&i) {
                Some((i, "protection_trip"))
            } else {
                opened.contains(&i).then_some((i, "open_switch"))
            }
        })
        .collect()
}

/// Most buildings / nodes / edges written (keeps a big procedural world's dump small).
const POWER_DUMP_CAP: usize = 4000;
/// Named scenario stages kept for the town stage-grid chart (oldest dropped).
const POWER_STAGE_CAP: usize = 12;

/// Compact `power_flow` snapshots taken on each [`ScenarioStageMarked`] (PG-11 / R1).
#[derive(Resource, Debug, Default)]
pub struct PowerStageSnapBook {
    pub stages: Vec<Value>,
}

/// `<kind>_<x>_<z>` keys carry their 1 m cell; other keys keep the graph position.
fn node_xz(key: &str, fallback: Vec2) -> Vec2 {
    let mut parts = key.rsplit('_');
    match (parts.next().map(str::parse::<i32>), parts.next().map(str::parse::<i32>)) {
        (Some(Ok(z)), Some(Ok(x))) => Vec2::new(x as f32 + 0.5, z as f32 + 0.5),
        _ => fallback,
    }
}

/// Writes the `power` section.
pub fn dump_power_section(
    arm: Res<SimDumpArm>,
    utility: Option<Res<UtilityGraph>>,
    book: Option<Res<PowerAttachBook>>,
    buildings: Query<(
        Entity,
        &Transform,
        &UtilityConnection,
        Option<&SiteFootprint>,
        Option<&BuildingDefinitionRef>,
    )>,
    build: Option<Res<crate::construction::PowerGridBuildLog>>,
    starts: Option<Res<crate::entities::production::power::PlantStartBook>>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let empty = UtilityGraph::default();
    let graph = utility.as_deref().unwrap_or(&empty);
    let empty_book = PowerAttachBook::default();
    let book = book.as_deref().unwrap_or(&empty_book);
    let powered = &book.powered;
    let nodes: Vec<_> = graph
        .nodes
        .iter()
        .take(POWER_DUMP_CAP)
        .map(|n| {
            let p = node_xz(&n.key, n.position);
            json!([n.key, p.x, p.y, powered.contains(&n.id), book.knocked_out_nodes.contains(&n.id)])
        })
        .collect();
    let pos_of = |id: u64| {
        graph
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| node_xz(&n.key, n.position))
    };
    let edges: Vec<_> = graph
        .power_edges
        .iter()
        .take(POWER_DUMP_CAP)
        .filter_map(|e| {
            let (a, b) = (pos_of(e.from)?, pos_of(e.to)?);
            Some(json!([a.x, a.y, b.x, b.y, format!("{:?}", e.voltage)]))
        })
        .collect();
    let mut connected = 0_usize;
    let mut attached = 0_usize;
    let mut rows = Vec::new();
    for (entity, tf, conn, footprint, def) in &buildings {
        if conn.kind != UtilityNetworkKind::Power {
            continue;
        }
        let attach = book.attach.get(&entity).map_or(&[][..], Vec::as_slice);
        connected += usize::from(conn.connected);
        attached += usize::from(!attach.is_empty());
        if rows.len() >= POWER_DUMP_CAP {
            continue;
        }
        // Same metre rectangles the power domain attaches with (map tiles -> m).
        let rects = footprint_attach_rects(footprint, tf);
        let lo = rects.iter().map(|r| r.lo).reduce(Vec2::min).unwrap_or_default();
        let hi = rects.iter().map(|r| r.hi).reduce(Vec2::max).unwrap_or_default();
        let tiles = footprint.map_or(0, |f| f.tiles.len());
        rows.push(json!({
            "entity": entity.to_bits(),
            "catalog": def.map(|d| d.catalog_id.as_str()).unwrap_or(""),
            "x": tf.translation.x,
            "z": tf.translation.z,
            "box_m": [lo.x, lo.y, hi.x, hi.y],
            "tiles": tiles,
            "connected": conn.connected,
            "attach_nodes": attach.len(),
        }));
    }
    dump.put_value(
        "power",
        json!({
            "graph_present": utility.is_some(),
            "node_count": graph.nodes.len(),
            "edge_count": graph.power_edges.len(),
            "powered_node_count": powered.len(),
            "building_count": rows.len(),
            "buildings_connected": connected,
            "buildings_attached": attached,
            "nodes_key_x_z_powered_out": nodes,
            "edges_ax_az_bx_bz_v": edges,
            "buildings": rows,
            // Who laid the grid (requests through the line commit) and plants brought online.
            "build": build.as_deref().map(|b| json!({
                "requests": b.requests,
                "links_ai": b.links_ai,
                "links_scenario": b.links_scenario,
                "links_prebuilt": b.links_prebuilt,
                "links_player": b.links_player,
                "length_m_lv_mv_hv": b.length_m,
            })),
            "plants_starting": starts.as_deref().map(|s| s.starting.len()),
            "plants_started_total": starts.as_deref().map(|s| s.started_total),
        }),
    );
}

fn yard_kind(catalog: &str) -> &'static str {
    if catalog == TRANSFORMER_CATALOG || catalog.contains("transformer") {
        "xfmr"
    } else if catalog == SUBSTATION_CATALOG || catalog.contains("substation") {
        "sub"
    } else {
        "yard"
    }
}

/// Compact `power_flow` value shared by the end dump and stage snaps (PG-11 / R1).
#[must_use]
pub fn power_flow_value(
    utility: &UtilityGraph,
    flow: &PowerFlowBook,
    attach: &PowerAttachBook,
    switches: Option<&crate::entities::production::power::PowerSwitchBook>,
    power_events: Option<&crate::entities::production::power::PowerEventBook>,
    trips: Option<&crate::entities::production::power::PowerTripBook>,
    works: Option<&PowerLineWorksBook>,
    places: &Query<PowerDumpPlace>,
    factions: &Query<&FactionSlot>,
) -> Value {
    use crate::entities::production::power::PowerSwitchState;
    let pos: std::collections::HashMap<u64, Vec2> = utility
        .nodes
        .iter()
        .map(|n| (n.id, node_xz(&n.key, n.position)))
        .collect();
    let island = |id: u64| flow.island_of_node.get(&id).copied();
    let mut island_owners: std::collections::BTreeMap<u32, std::collections::BTreeSet<u8>> =
        Default::default();
    let links: Vec<_> = utility
        .power_edges
        .iter()
        .take(POWER_DUMP_CAP)
        .filter_map(|e| {
            let (a, b) = (pos.get(&e.from)?, pos.get(&e.to)?);
            let mw = flow.link_mw.get(&e.link_id).copied().unwrap_or(0.0);
            let rating = crate::entities::production::power::line_rating_mw(e.voltage);
            if let Some(isl) = island(e.from) {
                island_owners.entry(isl).or_default().insert(e.owner_slot);
            }
            if let Some(isl) = island(e.to) {
                island_owners.entry(isl).or_default().insert(e.owner_slot);
            }
            Some(json!([
                a.x, a.y, b.x, b.y, mw, island(e.from), format!("{:?}", e.voltage), rating, e.owner_slot
            ]))
        })
        .collect();
    // Switch midpoints for chart glyphs (open / tripped / locked / NO).
    let mut switch_rows = Vec::new();
    if let Some(book) = switches {
        for e in utility.power_edges.iter().take(POWER_DUMP_CAP) {
            let Some(sw) = book.by_link.get(&e.link_id) else {
                continue;
            };
            let (Some(a), Some(b)) = (pos.get(&e.from), pos.get(&e.to)) else {
                continue;
            };
            switch_rows.push(json!({
                "link_id": e.link_id,
                "x": (a.x + b.x) * 0.5,
                "z": (a.y + b.y) * 0.5,
                "state": format!("{:?}", sw.state),
                "normally_open": sw.normally_open,
                "island": island(e.from),
                "voltage": format!("{:?}", e.voltage),
                "owner_slot": e.owner_slot,
            }));
            if switch_rows.len() >= POWER_DUMP_CAP {
                break;
            }
        }
    }
    // Mixed-owner HV carrying MW = interconnect across factions on one island.
    let mut interconnect_mw = 0.0_f32;
    for e in &utility.power_edges {
        let Some(isl_a) = island(e.from) else { continue };
        let Some(isl_b) = island(e.to) else { continue };
        if isl_a != isl_b {
            continue;
        }
        let owners = island_owners.get(&isl_a);
        if owners.map_or(true, |o| o.len() < 2) {
            continue;
        }
        if format!("{:?}", e.voltage) != "High" {
            continue;
        }
        interconnect_mw += flow.link_mw.get(&e.link_id).copied().unwrap_or(0.0).abs();
    }
    let nodes: Vec<_> = utility
        .nodes
        .iter()
        .take(POWER_DUMP_CAP)
        .map(|n| {
            let p = node_xz(&n.key, n.position);
            json!([n.key, p.x, p.y, island(n.id)])
        })
        .collect();
    let isolation = island_isolation(utility, flow, attach, switches, trips);
    // Committed links still waiting for material: the service the works book says is on its way.
    let open_works = works.map(|book| book.works.values().filter(|w| !w.closed && !w.supplied()));
    let open_ids: std::collections::HashSet<u64> =
        open_works.clone().into_iter().flatten().map(|w| w.link_id).collect();
    let open_ends: Vec<(u64, u64, u64)> = utility
        .power_edges
        .iter()
        .filter(|e| open_ids.contains(&e.link_id))
        .map(|e| (e.link_id, e.from, e.to))
        .collect();
    let pending_service = open_works.map(|open| {
        open.take(POWER_DUMP_CAP)
            .map(|w| {
                let mid = w.mid * TILE_METRES_GAMEPLAY;
                json!({
                    "link_id": w.link_id, "owner_slot": w.owner.0, "x": mid.x, "z": mid.y,
                    "length_m": w.length_m, "voltage": format!("{:?}", w.voltage),
                    "stage": format!("{:?}", w.stage()), "delivered_ratio": w.delivered_ratio(),
                })
            })
            .collect::<Vec<_>>()
    });
    let mut plants = Vec::new();
    let mut loads = Vec::new();
    let mut entities: Vec<_> = flow.buildings.iter().collect();
    entities.sort_by_key(|(e, _)| e.to_bits());
    for (entity, state) in entities.into_iter().take(POWER_DUMP_CAP) {
        let Ok((_, tf, plant, def, site)) = places.get(*entity) else {
            continue;
        };
        let (x, z) = (tf.translation.x, tf.translation.z);
        match (state.source, plant) {
            (true, Some(p)) => plants.push(json!({
                "x": x, "z": z, "type": format!("{:?}", p.plant_type),
                "available_mw": p.current_output, "dispatched_mw": state.dispatched_mw,
                "fuel_cover": p.fuel_cover,
                "island": state.island,
            })),
            (true, None) => continue,
            (false, _) => {
                let node_ids = attach.attach.get(entity).cloned().unwrap_or_default();
                // Only works ending at the load's own nodes; anything else stays unknown.
                let pending: Vec<u64> = open_ends
                    .iter()
                    .filter(|(_, a, b)| node_ids.contains(a) || node_ids.contains(b))
                    .map(|(link, ..)| *link)
                    .collect();
                loads.push(json!({
                    "entity": entity.to_bits(),
                    "site_id": site.map(|s| s.site_id),
                    "owner_entity": site.map(|s| s.owner.to_bits()),
                    "owner_slot": site.and_then(|s| factions.get(s.owner).ok()).map(|f| f.0),
                    "phase": site.map(|s| format!("{:?}", s.phase)),
                    "catalog": def.map(|d| d.catalog_id.as_str()),
                    "eligible": true,
                    "attach_node_ids": node_ids,
                    "energized": attach.attach.get(entity).is_some_and(|ns| ns.iter().any(|n| attach.powered.contains(n))),
                    "service_status": load_service_status(state.demand_mw, state.served_mw, state.shed, state.island),
                    "isolated_by": state.island.and_then(|i| isolation.get(&i).copied()),
                    "intentional_idle": Value::Null,
                    "pending": (!pending.is_empty()).then_some(pending),
                    "x": x, "z": z, "demand_mw": state.demand_mw, "served_mw": state.served_mw,
                    "shed": state.shed, "island": state.island,
                }));
            }
        }
    }
    let mut yards = Vec::new();
    for bus in &attach.buses {
        if bus.role != PowerBusRole::Bridge {
            continue;
        }
        let Some(owner) = bus.owner else {
            continue;
        };
        let Ok((_, tf, _, def, _)) = places.get(owner) else {
            continue;
        };
        let catalog = def.map(|d| d.catalog_id.as_str()).unwrap_or("");
        let loading = flow.yard_loading.get(&owner);
        let node_island = bus.node_ids.first().and_then(|id| island(*id));
        yards.push(json!({
            "x": tf.translation.x,
            "z": tf.translation.z,
            "kind": yard_kind(catalog),
            "catalog": catalog,
            "mw": loading.map(|l| l.mw).unwrap_or(0.0),
            "rating_mw": loading.map(|l| l.rating_mw).unwrap_or(bus.rating_mw),
            "island": node_island,
        }));
        if yards.len() >= POWER_DUMP_CAP {
            break;
        }
    }
    let mut supply_by_type: std::collections::BTreeMap<String, f32> = Default::default();
    let mut dispatched_by_type: std::collections::BTreeMap<String, f32> = Default::default();
    for isl in &flow.islands {
        for (k, v) in &isl.supply_mw {
            *supply_by_type.entry(k.clone()).or_insert(0.0) += v;
        }
        for (k, v) in &isl.dispatch_mw {
            *dispatched_by_type.entry(k.clone()).or_insert(0.0) += v;
        }
    }
    // Island indices can be reassigned after a split. Follow the lowest node across samples.
    let mut anchors = std::collections::BTreeMap::<u32, u64>::new();
    for (&node, &id) in &flow.island_of_node {
        anchors.entry(id).and_modify(|key| *key = (*key).min(node)).or_insert(node);
    }
    let islands: Vec<_> = flow
        .islands
        .iter()
        .map(|i| {
            let owners: Vec<u8> = island_owners
                .get(&i.id)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            json!({
                "id": i.id, "nodes": i.node_count, "supply_mw": i.supply_mw,
                "anchor_node": anchors.get(&i.id).map(u64::to_string),
                "frequency_hz": i.frequency.hz, "frequency_state": i.frequency.label(),
                "reserve_mw": i.frequency.reserve_mw, "generation_mw": i.frequency.generation_mw,
                "stored_mw_s": i.frequency.stored_mw_s,
                "dispatch_mw": i.dispatch_mw, "demand_mw": i.demand_mw, "served_mw": i.served_mw,
                "served_share": i.served_share(), "shed_mw": i.shed_mw, "shed_loads": i.shed_loads,
                "plants": i.plants, "loads": i.loads, "owners": owners,
            })
        })
        .collect();
    let switches_tripped = switches.map_or(0, |b| {
        b.by_link
            .values()
            .filter(|s| {
                matches!(
                    s.state,
                    PowerSwitchState::Tripped | PowerSwitchState::LockedOut
                )
            })
            .count()
    });
    let trips_total = trips.map(|t| t.trips_total).unwrap_or(0);
    let yards_tripped = trips
        .map(|t| {
            t.tripped
                .keys()
                .filter(|e| matches!(e, crate::entities::production::power::GridElement::Yard(_)))
                .count()
        })
        .unwrap_or(0);
    // Prefer protection book (yards + lines); fall back to switch Tripped glyphs.
    let tripped = (trips_total as usize).max(switches_tripped).max(yards_tripped);
    let event_rows: Vec<_> = power_events
        .map(|book| {
            book.events
                .iter()
                .rev()
                .take(32)
                .map(|e| json!({ "kind": e.kind.as_str(), "detail": e.detail }))
                .collect()
        })
        .unwrap_or_default();
    let demand_total: f32 = flow.islands.iter().map(|i| i.demand_mw).sum();
    let served_total: f32 = flow.islands.iter().map(|i| i.served_mw).sum();
    let served_share = if demand_total > f32::EPSILON {
        (served_total / demand_total).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let switches_open = switch_rows
        .iter()
        .filter(|s| {
            matches!(
                s.get("state").and_then(|v| v.as_str()),
                Some("Open" | "Tripped" | "LockedOut")
            )
        })
        .count();
    json!({
        "present": true,
        // Island dispatch is deliberately retained. These totals also include
        // authoritative load states with no island and are computed before row caps.
        "eligible_load_count": flow.buildings.values().filter(|s| !s.source).count(),
        "eligibility_source": "PowerFlowBook.buildings non-source states (ElectricalComponent + power UtilityConnection)",
        "attached_load_count": flow.buildings.iter().filter(|(e, s)| !s.source && attach.attach.get(*e).is_some_and(|ns| !ns.is_empty())).count(),
        "energized_load_count": flow.buildings.iter().filter(|(e, s)| !s.source && attach.attach.get(*e).is_some_and(|ns| ns.iter().any(|n| attach.powered.contains(n)))).count(),
        "disconnected_load_count": flow.buildings.values().filter(|s| !s.source && s.demand_mw > f32::EPSILON && s.island.is_none()).count(),
        "shed_load_count": flow.buildings.values().filter(|s| !s.source && s.shed).count(),
        "unserved_load_count": flow.buildings.values().filter(|s| !s.source && s.served_mw + f32::EPSILON < s.demand_mw).count(),
        "no_demand_load_count": flow.buildings.values().filter(|s| !s.source && s.demand_mw <= f32::EPSILON).count(),
        "intentional_idle_load_count": Value::Null,
        "pending_service": pending_service,
        "eligible_demand_mw": flow.buildings.values().filter(|s| !s.source).map(|s| s.demand_mw).sum::<f32>(),
        "eligible_served_mw": flow.buildings.values().filter(|s| !s.source).map(|s| s.served_mw).sum::<f32>(),
        "disconnected_demand_mw": flow.buildings.values().filter(|s| !s.source && s.island.is_none()).map(|s| s.demand_mw).sum::<f32>() + 0.0,
        "load_rows_complete": flow.buildings.values().filter(|s| !s.source).count() == loads.len(),
        "island_count": flow.islands.len(),
        // Serving islands (loads or served MW). Plant-only orphans inflate a separate counter.
        "live_islands": flow
            .islands
            .iter()
            .filter(|i| i.loads > 0 || i.served_mw > f32::EPSILON)
            .count(),
        "plant_only_islands": flow
            .islands
            .iter()
            .filter(|i| i.plants > 0 && i.loads == 0 && i.served_mw <= f32::EPSILON)
            .count(),
        "demand_mw": flow.islands.iter().map(|i| i.demand_mw).sum::<f32>(),
        "served_mw": flow.islands.iter().map(|i| i.served_mw).sum::<f32>(),
        "served_share": served_share,
        "supply_by_type_mw": supply_by_type,
        "dispatched_by_type_mw": dispatched_by_type,
        "islands": islands,
        "overloaded_links": flow.link_loading.values().filter(|l| l.overloaded()).count(),
        "overloaded_yards": flow.yard_loading.values().filter(|l| l.overloaded()).count(),
        "tripped": tripped,
        "trips_total": trips_total,
        "yards_tripped": yards_tripped,
        "switches": switch_rows,
        "switches_open": switches_open,
        "interconnect_mw": interconnect_mw,
        "power_events": event_rows,
        "links_ax_az_bx_bz_mw_island_v_rating": links,
        "nodes_key_x_z_island": nodes,
        "plants": plants,
        "loads": loads,
        "yards": yards,
    })
}

/// Writes the `power_flow` section (PG-9 / R1 yards): islands, line MW, plants, loads, yard loading.
pub fn dump_power_flow_section(
    arm: Res<SimDumpArm>,
    utility: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
    attach: Option<Res<PowerAttachBook>>,
    records: PowerGridRecordReads,
    places: Query<PowerDumpPlace>,
    factions: Query<&FactionSlot>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    let (Some(utility), Some(flow), Some(attach)) = (utility, flow, attach) else {
        dump.put_value("power_flow", json!({ "present": false }));
        return;
    };
    dump.put_value(
        "power_flow",
        power_flow_value(
            &utility,
            &flow,
            &attach,
            records.switches.as_deref(),
            records.events.as_deref(),
            records.trips.as_deref(),
            records.works.as_deref(),
            &places,
            &factions,
        ),
    );
}

/// On each scenario `MarkStage`, keep a compact `power_flow` snap for the stage-grid chart.
pub fn snap_power_stages_on_mark_system(
    mut marks: MessageReader<ScenarioStageMarked>,
    utility: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
    attach: Option<Res<PowerAttachBook>>,
    records: PowerGridRecordReads,
    places: Query<PowerDumpPlace>,
    factions: Query<&FactionSlot>,
    mut book: ResMut<PowerStageSnapBook>,
) {
    let (Some(utility), Some(flow), Some(attach)) = (utility, flow, attach) else {
        return;
    };
    for mark in marks.read() {
        let mut snap = power_flow_value(
            &utility,
            &flow,
            &attach,
            records.switches.as_deref(),
            records.events.as_deref(),
            records.trips.as_deref(),
            records.works.as_deref(),
            &places,
            &factions,
        );
        if let Some(obj) = snap.as_object_mut() {
            obj.insert("stage".into(), json!(mark.name));
            obj.insert("tick".into(), json!(mark.tick));
        }
        book.stages.push(snap);
        if book.stages.len() > POWER_STAGE_CAP {
            book.stages.remove(0);
        }
    }
}

/// Writes the `ai_plant_spots` section (SETTLE-SPOT): how often each AI plant spot was sent and
/// held back, so repeated refusals can be measured. The commit funnel publishes no refusal.
pub fn dump_ai_plant_spots_section(
    arm: Res<SimDumpArm>,
    spots: Option<Res<crate::ai::faction::power::PlantSpotMemory>>,
    mut dump: ResMut<SimRunDump>,
) {
    let Some(spots) = spots.filter(|_| arm.due) else {
        return;
    };
    let tiles: Vec<_> = spots
        .sent
        .iter()
        .map(|(&(slot, x, z), &sent)| {
            let held = spots.held.get(&(slot, x, z)).copied().unwrap_or(0);
            json!({ "slot": slot, "tile": [x, z], "sent": sent, "held": held })
        })
        .collect();
    let blocked: Vec<_> = spots
        .blocked
        .iter()
        .map(|(&(slot, reason), &passes)| json!({ "slot": slot, "reason": reason, "passes": passes }))
        .collect();
    let choices = ai_power_choice_rows(&spots.choice, &spots.choice_step);
    dump.put_value("ai_plant_spots", json!({ "tiles": tiles, "blocked": blocked, "choices": choices }));
}

/// Each faction slot's latest power source: plant kind (none for a line from its own grid) and reason.
fn ai_power_choice_rows(
    choice: &std::collections::BTreeMap<u8, SourceChoice>,
    step: &std::collections::BTreeMap<u8, u64>,
) -> Vec<Value> {
    choice
        .iter()
        .map(|(&slot, c)| {
            let plant = match &c.source {
                PowerSource::Plant { catalog_id, .. } => Some(catalog_id.as_str()),
                PowerSource::OwnGrid { .. } => None,
            };
            let reason = format!("{:?}", c.reason);
            json!({ "slot": slot, "plant": plant, "reason": reason, "mw": c.mw, "tick": step.get(&slot) })
        })
        .collect()
}

/// Writes the `power_stages` section (named snaps collected during the run).
pub fn dump_power_stages_section(
    arm: Res<SimDumpArm>,
    book: Res<PowerStageSnapBook>,
    mut dump: ResMut<SimRunDump>,
) {
    if !arm.due {
        return;
    }
    dump.put_value(
        "power_stages",
        json!({
            "present": true,
            "count": book.stages.len(),
            "stages": book.stages,
        }),
    );
}

#[cfg(test)]
mod tests {
    //! Power-attach fixture at game scale: 16 m map-tile footprints, sites at footprint centres,
    //! every line end in the 1 m cell just outside a footprint edge (how placement commits them
    //! since 12-02). Runs the production register → attach → sync → dump systems.
    //!
    //! `RUST_ENGINE_POWER_FIXTURE_OUT=<dir>` keeps `fixture_after.json` (the dump section) and
    //! `fixture_before.json` (same layout, connectivity by the pre-PG-7 exact-metre rule) for
    //! `tools/sim_review/power_graph_chart.py`.

    use std::collections::HashSet;

    use super::*;

    #[test]
    fn ai_power_choice_rows_name_the_plant_and_reason_per_slot() {
        use crate::ai::faction::power::SourceReason;
        let choice = SourceChoice {
            source: PowerSource::Plant { catalog_id: "coal".into(), origin_tile: UVec2::ZERO, tiles: UVec2::ONE },
            mw: 40.0,
            units: 100.0,
            reason: SourceReason::FuelByRoad,
            ruled_out: Vec::new(),
        };
        let rows = ai_power_choice_rows(&[(2, choice)].into(), &[(2, 90)].into());
        assert_eq!(rows, vec![json!({ "slot": 2, "plant": "coal", "reason": "FuelByRoad", "mw": 40.0, "tick": 90 })]);
    }

    #[test]
    fn service_status_preserves_missing_demand_and_trip_distinctions() {
        assert_eq!(load_service_status(17.5, 0.0, false, None), "disconnected");
        assert_eq!(load_service_status(2.0, 0.0, true, Some(1)), "shed");
        assert_eq!(load_service_status(2.0, 0.0, false, Some(1)), "unserved");
        assert_eq!(load_service_status(0.0, 0.0, false, None), "no_demand");
        assert_eq!(load_service_status(9.0, 9.0, false, Some(1)), "served");
    }

    #[test]
    fn isolation_tells_trip_from_opened_switch_and_leaves_damage_unknown() {
        use crate::entities::production::power::flow::IslandFlow;
        use crate::entities::production::power::{GridElement, PowerSwitchBook, PowerTripBook};

        let graph = hydrate_utility_graph_from_snapshot(&line_snapshot());
        let feeder = graph.power_edges.iter().find(|e| e.link_id == 3).expect("drop link");
        let mut flow = PowerFlowBook::default();
        flow.island_of_node.insert(feeder.to, 7);
        flow.islands.push(IslandFlow { id: 7, loads: 1, ..Default::default() });
        let mut attach = PowerAttachBook::default();
        let mut trips = PowerTripBook::default();
        trips.tripped.insert(GridElement::Line(3), 5.0);
        let tripped = island_isolation(&graph, &flow, &attach, None, Some(&trips));
        assert_eq!(tripped.get(&7), Some(&"protection_trip"));
        let mut switches = PowerSwitchBook::default();
        switches.ensure(3, true);
        let opened = island_isolation(&graph, &flow, &attach, Some(&switches), None);
        assert_eq!(opened.get(&7), Some(&"open_switch"));
        // A second, damaged boundary link leaves the cause unestablished.
        flow.island_of_node.insert(feeder.from, 7);
        attach.blocked_links.insert(2);
        flow.island_of_node.extend(
            graph.power_edges.iter().filter(|e| e.link_id == 2).map(|e| (e.to, 7)),
        );
        assert!(island_isolation(&graph, &flow, &attach, Some(&switches), None).is_empty());
    }

    #[test]
    fn flow_dump_counts_disconnected_site_without_changing_dispatch_denominator() {
        use crate::entities::production::power::flow::{BuildingPowerState, IslandFlow};
        use crate::strategic::{SiteArchetype, SiteConstructionPhase};

        let mut app = App::new();
        let owner = app.world_mut().spawn(FactionSlot(1)).id();
        let served = app.world_mut().spawn(Transform::default()).id();
        let terminal = app.world_mut().spawn((
            Transform::from_xyz(3384.0, 0.0, 3312.0),
            ConstructionSite { site_id: 5, owner, archetype: SiteArchetype::Factory,
                phase: SiteConstructionPhase::Operational, operational_readiness: 1.0 },
        )).id();
        let mut flow = PowerFlowBook::default();
        flow.islands.push(IslandFlow { id: 1, demand_mw: 9.0, served_mw: 9.0, loads: 1, ..Default::default() });
        flow.island_of_node.extend([(77, 1), (1, 1)]);
        flow.islands[0].frequency.hz = 49.25;
        flow.islands[0].frequency.reserve_mw = 4.5;
        flow.buildings.insert(served, BuildingPowerState { island: Some(1), demand_mw: 9.0, served_mw: 9.0, ..Default::default() });
        flow.buildings.insert(terminal, BuildingPowerState { demand_mw: 17.5, ..Default::default() });
        let mut attach = PowerAttachBook::default();
        attach.attach.insert(served, vec![1]);
        attach.powered.insert(1);
        app.insert_resource(flow)
            .insert_resource(attach)
            .init_resource::<UtilityGraph>()
            .insert_resource(SimDumpArm { due: true, exiting: false, tick: 1 })
            .init_resource::<SimRunDump>()
            .add_systems(Update, dump_power_flow_section);
        app.update();
        let dump = &app.world().resource::<SimRunDump>().sections["power_flow"];
        assert_eq!(dump["demand_mw"].as_f64(), Some(9.0));
        assert_eq!(dump["served_mw"].as_f64(), Some(9.0));
        assert_eq!(dump["eligible_demand_mw"].as_f64(), Some(26.5));
        let island = &dump["islands"][0];
        assert_eq!(island["anchor_node"], "1");
        assert_eq!(island["frequency_hz"], 49.25);
        assert_eq!(island["frequency_state"], "Low");
        assert_eq!(island["reserve_mw"], 4.5);
        assert_eq!(dump["eligible_served_mw"].as_f64(), Some(9.0));
        assert_eq!(dump["disconnected_demand_mw"].as_f64(), Some(17.5));
        assert_eq!(dump["load_rows_complete"], json!(true));
        let row = dump["loads"].as_array().unwrap().iter().find(|row| row["site_id"] == json!(5)).unwrap();
        assert_eq!(row["owner_entity"], json!(owner.to_bits()));
        assert_eq!(row["owner_slot"], json!(1));
        assert_eq!(row["service_status"], json!("disconnected"));
        assert!(row["pending"].is_null());
    }
    #[test]
    fn flow_dump_reports_open_line_works_as_pending_service() {
        use crate::entities::production::power::flow::BuildingPowerState;

        let graph = hydrate_utility_graph_from_snapshot(&line_snapshot());
        let end = graph.power_edges.iter().find(|e| e.link_id == 3).expect("drop link").to;
        // Link 3 waits for cable; link 2 is fully supplied and must not be listed.
        let works: PowerLineWorksBook = serde_json::from_str(
            r#"{"works":{
                "2":{"link_id":2,"owner":1,"mid":[1.0,2.0],"length_m":64.0,"voltage":"Low",
                     "bill":[{"cargo":"Metal","needed":4.0,"delivered":4.0}]},
                "3":{"link_id":3,"owner":1,"mid":[1.0,2.0],"length_m":47.0,"voltage":"Low",
                     "bill":[{"cargo":"Metal","needed":4.0,"delivered":1.0}]}}}"#,
        )
        .expect("works book");
        let mut app = App::new();
        let load = app.world_mut().spawn(Transform::default()).id();
        let mut flow = PowerFlowBook::default();
        flow.buildings.insert(load, BuildingPowerState { demand_mw: 2.0, ..Default::default() });
        let mut attach = PowerAttachBook::default();
        attach.attach.insert(load, vec![end]);
        app.insert_resource(flow)
            .insert_resource(attach)
            .insert_resource(graph)
            .insert_resource(works)
            .insert_resource(SimDumpArm { due: true, exiting: false, tick: 1 })
            .init_resource::<SimRunDump>()
            .add_systems(Update, dump_power_flow_section);
        app.update();
        let dump = &app.world().resource::<SimRunDump>().sections["power_flow"];
        let pending = dump["pending_service"].as_array().expect("works book present");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["link_id"], json!(3));
        assert_eq!(pending[0]["owner_slot"], json!(1));
        assert_eq!(pending[0]["delivered_ratio"], json!(0.25));
        assert_eq!(dump["loads"][0]["pending"], json!([3]));
    }
    use crate::construction::{default_buildings_dir, load_building_definitions_from_dir};
    use crate::economy::activation::IndustrialFacilityActivated;
    use crate::infrastructure::utility::graph::{
        hydrate_utility_graph_from_snapshot, UtilityNetworkSnapshotResource,
    };
    use crate::infrastructure::{
        powered_utility_node_ids, PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass,
    };
    use crate::strategic::{LayerType, SiteFootprint};

    /// Map tiles x0..=x1, z0..=z1 (16 m each).
    fn tiles(x0: i32, z0: i32, x1: i32, z1: i32) -> SiteFootprint {
        let tiles = (z0..=z1).flat_map(|z| (x0..=x1).map(move |x| IVec2::new(x, z))).collect();
        SiteFootprint { tiles, layer: LayerType::Surface }
    }

    fn line_snapshot() -> UtilityNetworkSnapshot {
        let links = [
            (1, "pwr_192_176", "pwr_319_176", VoltageClass::High), // plant east edge -> sub west edge
            (2, "pwr_336_176", "pwr_400_176", VoltageClass::Low),  // sub east edge -> tee
            (3, "pwr_400_176", "pwr_400_223", VoltageClass::Low),  // tee -> 0.5 m below factory A
            (4, "pwr_400_176", "pwr_431_176", VoltageClass::Low),  // tee -> 0.5 m west of factory B
            (5, "pwr_400_176", "pwr_400_104", VoltageClass::Low),  // tee -> depot D centre metre
            (6, "pwr_400_176", "pwr_462_215", VoltageClass::Low),  // tee -> 1.5 m short of house E
        ];
        let mut nodes: Vec<String> = Vec::new();
        for (_, a, b, _) in links {
            for k in [a, b] {
                if !nodes.iter().any(|n| n == k) {
                    nodes.push(k.into());
                }
            }
        }
        UtilityNetworkSnapshot {
            schema_version: crate::infrastructure::UTILITY_NETWORK_SCHEMA_V1,
            nodes,
            edges: links
                .iter()
                .map(|(id, a, b, _)| UtilityLink {
                    id: *id,
                    head: (*a).into(),
                    tail: (*b).into(),
                    utility_type: "power".into(),
                })
                .collect(),
            power_lines: links
                .iter()
                .map(|(id, _, _, v)| PowerLine { link_id: *id, voltage: *v, owner_slot: 0 })
                .collect(),
            water_pipes: vec![],
        }
    }

    /// (name, catalog, footprint, centre x m, centre z m) — centres as `site_world_centre` puts them.
    fn sites() -> Vec<(&'static str, &'static str, SiteFootprint, f32, f32)> {
        vec![
            ("plant", "utilities_coal_plant", tiles(10, 10, 11, 11), 176.0, 176.0),
            ("substation", "grid_substation", tiles(20, 10, 20, 11), 328.0, 176.0),
            ("factory_a", "", tiles(24, 14, 25, 14), 400.0, 232.0),
            ("factory_b", "", tiles(27, 10, 28, 11), 448.0, 176.0),
            ("depot_d", "", tiles(24, 6, 25, 6), 400.0, 104.0),
            ("house_c", "", tiles(30, 14, 31, 15), 496.0, 240.0),
            ("house_e", "", tiles(29, 13, 29, 13), 472.0, 216.0),
        ]
    }

    fn run_fixture() -> (App, Vec<(&'static str, Entity)>) {
        let snap = line_snapshot();
        let mut app = App::new();
        app.insert_resource(hydrate_utility_graph_from_snapshot(&snap))
            .insert_resource(UtilityNetworkSnapshotResource(snap))
            .insert_resource(load_building_definitions_from_dir(default_buildings_dir()))
            .insert_resource(SimDumpArm { due: true, exiting: false, tick: 1 })
            .init_resource::<SimRunDump>()
            .init_resource::<PowerAttachBook>();
        app.add_systems(
            Update,
            (
                crate::construction::register_utility_buildings_on_graph_system,
                crate::infrastructure::publish_power_attach_book_system,
                crate::infrastructure::sync_utility_connection_power_system,
                dump_power_section,
            )
                .chain(),
        );
        let mut ids = Vec::new();
        for (name, catalog, footprint, x, z) in sites() {
            let e = app
                .world_mut()
                .spawn((
                    Transform::from_xyz(x, 0.0, z),
                    footprint,
                    UtilityConnection::power(1, 1.0, false),
                    BuildingDefinitionRef { catalog_id: catalog.into() },
                    IndustrialFacilityActivated,
                ))
                .id();
            ids.push((name, e));
        }
        app.update();
        app.update();
        (app, ids)
    }

    /// The pre-PG-7 rule, kept only to draw the "before" panel: a node keyed on the exact
    /// floored metre under the site centre, powered from plant-key nodes without yard buses.
    fn legacy_connected(graph: &UtilityGraph, tf: &Transform, powered: &HashSet<u64>) -> bool {
        let (x, z) = (tf.translation.x.floor() as i32, tf.translation.z.floor() as i32);
        ["plant", "sub", "xfmr", "pwr"].iter().any(|p| {
            let key = format!("{p}_{x}_{z}");
            graph.nodes.iter().any(|n| n.key == key && powered.contains(&n.id))
        })
    }

    #[test]
    fn power_fixture_footprint_attach_end_to_end() {
        let (app, ids) = run_fixture();
        let world = app.world();
        let connected: Vec<&str> = ids
            .iter()
            .filter(|(_, e)| world.get::<UtilityConnection>(*e).unwrap().connected)
            .map(|(n, _)| *n)
            .collect();
        // Every line end sits beside a footprint; house_c has no line, house_e's stops 1.5 m out.
        assert_eq!(connected, ["plant", "substation", "factory_a", "factory_b", "depot_d"]);

        let graph = world.resource::<UtilityGraph>();
        let legacy_powered = powered_utility_node_ids(graph, &HashSet::new());
        let legacy: Vec<&str> = ids
            .iter()
            .filter(|(_, e)| {
                legacy_connected(graph, world.get::<Transform>(*e).unwrap(), &legacy_powered)
            })
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(legacy, ["plant"], "old rule: only the plant's own node");

        let after = world.resource::<SimRunDump>().get("power").cloned().expect("power section");
        let Ok(dir) = std::env::var("RUST_ENGINE_POWER_FIXTURE_OUT") else {
            return;
        };
        let mut before = after.clone();
        let mut n_conn = 0;
        for (row, (name, _)) in before["buildings"].as_array_mut().unwrap().iter_mut().zip(&ids) {
            let c = legacy.contains(name);
            n_conn += usize::from(c);
            row["connected"] = c.into();
            row["attach_nodes"] = usize::from(c).into();
        }
        for node in before["nodes_key_x_z_powered"].as_array_mut().unwrap() {
            let key = node[0].as_str().unwrap().to_string();
            let on = graph.nodes.iter().any(|n| n.key == key && legacy_powered.contains(&n.id));
            node[3] = on.into();
        }
        before["buildings_connected"] = n_conn.into();
        before["buildings_attached"] = n_conn.into();
        before["powered_node_count"] = legacy_powered.len().into();
        let dir = std::path::PathBuf::from(dir);
        for (name, v) in [("fixture_before.json", &before), ("fixture_after.json", &after)] {
            std::fs::write(dir.join(name), serde_json::to_string_pretty(v).unwrap()).unwrap();
        }
    }
}
