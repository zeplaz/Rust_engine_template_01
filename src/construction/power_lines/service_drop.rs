//! Auto LV service drop: a committed building asks for a low-voltage line from the nearest LV
//! source to its footprint edge, so it is wired when it opens (the power twin of
//! [`crate::construction::driveway`]).
//!
//! The voltage rule holds: voltage changes only at a substation or transformer (PG-0). A drop is
//! LV, so it starts only at a distribution transformer yard, an LV pole, or mid-span on an LV
//! line — never on an MV/HV line, however close (that join "needs a transformer",
//! [`super::snap::snap_voltage_conflict`]).
//!
//! [`queue_service_drops_for_new_sites_system`] reads committed sites and the graph and writes only
//! a [`PowerServiceDropCommand`]. [`drain_power_service_drops_system`] commits each through the
//! power-line commit funnel ([`super::commit::commit_power_line_for_owner`]): same snapshot,
//! graph, tee split and works bill as a line the player draws. The line conducts once its works
//! are supplied.
//!
//! Units: node keys and drop points are metres (the [`PowerAttachBook`] convention, 1 m cells);
//! site footprints are 16 m map tiles.
//!
//! [`PowerAttachBook`]: crate::infrastructure::utility::PowerAttachBook

use bevy::prelude::*;

use crate::construction::driveway::{archetype_takes_driveway, footprint_box};
use crate::construction::{BuildingDefinitionRegistry, UtilityInfrastructureRole};
use crate::economy::logistics::orders::model::OwnerId;
use crate::economy::logistics::orders::FactionSlot;
use crate::infrastructure::utility::graph::UtilityNetworkSnapshotResource;
use crate::infrastructure::utility::{
    utility_node_cell, AttachRect, NodeCellIndex, UtilityGraph, POWER_ATTACH_SNAP_M,
};
use crate::infrastructure::VoltageClass;
use crate::strategic::{
    BuildSiteTile, ConstructionSite, FootprintTiles, PlannedSite, SiteConstructionPhase,
};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::commit::{commit_power_line_for_owner, PowerCommitOwner};
use super::placement::{ActivePowerLinePlacement, PowerLineSegmentPreview};
use super::snap::{snap_voltage_conflict, PowerSnapTarget};
use super::works::PowerLineWorksBook;

/// Farthest LV source (m from the footprint) a drop is run from. Past this a building needs a
/// real LV feeder or its own transformer (a player / AI decision), not a service drop.
pub const SERVICE_DROP_MAX_M: f32 = 500.0;
/// Service drop voltage.
pub const SERVICE_DROP_VOLTAGE: VoltageClass = VoltageClass::Low;

/// Where a drop starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceDropSource {
    /// A distribution transformer yard node (steps MV down to LV).
    Transformer,
    /// A pole whose lines are all LV.
    LvPole,
    /// Mid-span on an LV line (the commit splits it there).
    LvTee,
}

/// What a site needs to reach the LV network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServiceDropPlan {
    /// A line end already sits in or beside the footprint (the attach book wires it).
    Attached,
    /// No LV source within [`SERVICE_DROP_MAX_M`].
    NoLvSource,
    /// Run an LV line from `from` (source, m) to `to` (the 1 m cell beside the footprint edge
    /// facing the source, m).
    Route { from: Vec2, to: Vec2, source: ServiceDropSource },
}

/// A committed building's service drop. Drained by [`drain_power_service_drops_system`].
#[derive(Message, Clone, Debug, PartialEq)]
pub struct PowerServiceDropCommand {
    pub owner_slot: u8,
    pub site_id: u64,
    /// LV source point (m).
    pub from_m: Vec2,
    /// Building end (m), in the cell beside the footprint edge.
    pub to_m: Vec2,
}

/// Footprint box `[lo, hi]` in metres.
#[must_use]
pub fn footprint_box_m(origin: BuildSiteTile, fp: FootprintTiles) -> (Vec2, Vec2) {
    let (lo, hi) = footprint_box(origin, fp);
    (lo * TILE_METRES_GAMEPLAY, hi * TILE_METRES_GAMEPLAY)
}

fn box_distance(p: Vec2, lo: Vec2, hi: Vec2) -> f32 {
    (lo - p).max(p - hi).max(Vec2::ZERO).length()
}

fn cell_centre(key: &str) -> Option<Vec2> {
    utility_node_cell(key).map(|c| c.as_vec2() + Vec2::splat(0.5))
}

/// Every LV source in the graph with its point (m): transformer yards, all-LV poles, and the
/// point on each LV span nearest the box (mid-span only; the ends are poles).
#[must_use]
pub fn lv_sources(graph: &UtilityGraph, lo: Vec2, hi: Vec2) -> Vec<(Vec2, ServiceDropSource)> {
    let mut out = Vec::new();
    for n in &graph.nodes {
        let Some(p) = cell_centre(&n.key) else { continue };
        if n.key.starts_with("xfmr_") {
            out.push((p, ServiceDropSource::Transformer));
        } else if n.key.starts_with("pwr_") {
            let mut on = graph.power_edges.iter().filter(|e| e.from == n.id || e.to == n.id).peekable();
            if on.peek().is_some() && on.all(|e| e.voltage == SERVICE_DROP_VOLTAGE) {
                out.push((p, ServiceDropSource::LvPole));
            }
        }
    }
    let pos = |id: u64| graph.nodes.iter().find(|n| n.id == id).and_then(|n| cell_centre(&n.key));
    for e in graph.power_edges.iter().filter(|e| e.voltage == SERVICE_DROP_VOLTAGE) {
        let (Some(a), Some(b)) = (pos(e.from), pos(e.to)) else { continue };
        let steps = (a.distance(b).ceil() as u32).clamp(1, 4096);
        let best = (1..steps)
            .map(|i| i as f32 / steps as f32)
            .filter(|t| (0.05..=0.95).contains(t))
            .map(|t| a.lerp(b, t))
            .min_by(|x, y| box_distance(*x, lo, hi).total_cmp(&box_distance(*y, lo, hi)));
        if let Some(p) = best {
            out.push((p, ServiceDropSource::LvTee));
        }
    }
    out
}

/// The 1 m cell centre just outside the box edge facing `source` (attaches: 0.5 m out).
#[must_use]
pub fn drop_end_cell(lo: Vec2, hi: Vec2, source: Vec2) -> Vec2 {
    let edge = source.clamp(lo, hi);
    let out = (source - edge).normalize_or_zero();
    (edge + out * 0.5).floor() + Vec2::splat(0.5)
}

/// Plan the service drop for a footprint box `[lo, hi]` (m).
#[must_use]
pub fn plan_service_drop(lo: Vec2, hi: Vec2, graph: &UtilityGraph) -> ServiceDropPlan {
    if !NodeCellIndex::build(graph).attach(&[AttachRect { lo, hi }], POWER_ATTACH_SNAP_M).is_empty() {
        return ServiceDropPlan::Attached;
    }
    let mut sources = lv_sources(graph, lo, hi);
    sources.retain(|(p, _)| box_distance(*p, lo, hi) > POWER_ATTACH_SNAP_M);
    sources.sort_by(|x, y| box_distance(x.0, lo, hi).total_cmp(&box_distance(y.0, lo, hi)));
    for (from, source) in sources {
        if box_distance(from, lo, hi) > SERVICE_DROP_MAX_M {
            break;
        }
        // Belt and braces: the join itself must not change voltage.
        let target = match source {
            ServiceDropSource::LvTee => PowerSnapTarget::Grid(Vec3::new(from.x, 0.0, from.y)),
            _ => graph
                .nodes
                .iter()
                .find(|n| cell_centre(&n.key) == Some(from))
                .map_or(PowerSnapTarget::Grid(Vec3::ZERO), |n| PowerSnapTarget::Node {
                    key: n.key.clone(),
                    position: Vec3::new(from.x, 0.0, from.y),
                }),
        };
        if snap_voltage_conflict(&target, graph, SERVICE_DROP_VOLTAGE).is_some() {
            continue;
        }
        return ServiceDropPlan::Route { from, to: drop_end_cell(lo, hi, from), source };
    }
    ServiceDropPlan::NoLvSource
}

/// Utility yards (plants, substations, transformers) are sources and bridges, not LV loads.
fn site_takes_service_drop(planned: &PlannedSite, registry: Option<&BuildingDefinitionRegistry>) -> bool {
    if !archetype_takes_driveway(planned.archetype) {
        return false;
    }
    let Some(id) = planned.catalog_id.as_deref() else { return true };
    let role = registry
        .and_then(|r| r.get(id))
        .map_or_else(|| UtilityInfrastructureRole::resolve(id, None), |d| {
            UtilityInfrastructureRole::resolve(d.base_catalog_id.as_str(), d.utility_role)
        });
    role.is_none()
}

/// On commit (a new `PlannedSite`), queue the site's LV service drop — player and AI alike. A site
/// with no LV source in reach waits in `pending` and is re-checked when the graph changes.
/// Structures standing at map start (`Operational` on commit) keep the map's own wiring.
pub fn queue_service_drops_for_new_sites_system(
    added: Query<Entity, Added<PlannedSite>>,
    sites: Query<(&PlannedSite, &ConstructionSite)>,
    slots: Query<&FactionSlot>,
    graph: Option<Res<UtilityGraph>>,
    registry: Option<Res<BuildingDefinitionRegistry>>,
    mut out: MessageWriter<PowerServiceDropCommand>,
    mut pending: Local<Vec<Entity>>,
) {
    let Some(graph) = graph else { return };
    let before = pending.len();
    for e in &added {
        let Ok((planned, site)) = sites.get(e) else { continue };
        if site.phase != SiteConstructionPhase::Operational && site_takes_service_drop(planned, registry.as_deref()) {
            pending.push(e);
        }
    }
    if pending.len() == before && !graph.is_changed() {
        return;
    }
    pending.retain(|&e| {
        let Ok((planned, site)) = sites.get(e) else {
            return false; // demolished / gone
        };
        let (lo, hi) = footprint_box_m(planned.origin, planned.footprint);
        match plan_service_drop(lo, hi, &graph) {
            ServiceDropPlan::NoLvSource => true,
            ServiceDropPlan::Attached => false,
            ServiceDropPlan::Route { from, to, .. } => {
                out.write(PowerServiceDropCommand {
                    owner_slot: slots.get(site.owner).map_or(0, |s| s.0),
                    site_id: planned.site_id.0,
                    from_m: from,
                    to_m: to,
                });
                false
            }
        }
    });
}

/// Commit queued service drops through the power-line commit funnel (LV, owner-charged works).
pub fn drain_power_service_drops_system(
    mut commands: MessageReader<PowerServiceDropCommand>,
    snap: Option<ResMut<UtilityNetworkSnapshotResource>>,
    graph: Option<ResMut<UtilityGraph>>,
    blockers: Option<Res<super::routing::PowerLineBlockers>>,
    mut works: Option<ResMut<PowerLineWorksBook>>,
) {
    let (Some(mut snap), Some(mut graph)) = (snap, graph) else {
        commands.clear();
        return;
    };
    let empty = Vec::new();
    let blocked = blockers.as_ref().map(|b| b.metres.as_slice()).unwrap_or(&empty);
    for cmd in commands.read() {
        let points = super::routing::route_power_xz(cmd.from_m, cmd.to_m, blocked, 1.0);
        let mut placement = ActivePowerLinePlacement::default();
        for w in points.windows(2) {
            placement.generated_segments.push(PowerLineSegmentPreview {
                start: Vec3::new(w[0].x, 0.0, w[0].y),
                end: Vec3::new(w[1].x, 0.0, w[1].y),
                valid: true,
            });
        }
        let who = PowerCommitOwner { owner: OwnerId(cmd.owner_slot), metres_per_unit: 1.0 };
        commit_power_line_for_owner(
            &mut placement,
            &mut snap.0,
            &mut graph,
            works.as_deref_mut(),
            SERVICE_DROP_VOLTAGE,
            who,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::utility::{hydrate_utility_graph_from_snapshot, PowerLine, UtilityLink};
    use crate::infrastructure::{UtilityNetworkSnapshot, UTILITY_NETWORK_SCHEMA_V1};
    use crate::strategic::{LayerType, SiteArchetype, SiteId};

    /// Factory at tiles (50, 50) 4×3 → metres x 800..864, z 800..848.
    const FP: FootprintTiles = FootprintTiles { width: 4, depth: 3 };
    const ORIGIN: BuildSiteTile = BuildSiteTile { x: 50, z: 50 };

    fn snapshot(lines: &[(&str, &str, VoltageClass)], extra: &[&str]) -> UtilityNetworkSnapshot {
        let mut s = UtilityNetworkSnapshot {
            schema_version: UTILITY_NETWORK_SCHEMA_V1,
            nodes: extra.iter().map(|k| (*k).to_string()).collect(),
            edges: vec![],
            power_lines: vec![],
            water_pipes: vec![],
        };
        for (i, (a, b, v)) in lines.iter().enumerate() {
            for k in [a, b] {
                if !s.nodes.iter().any(|n| n == *k) {
                    s.nodes.push((*k).to_string());
                }
            }
            let id = 100 + i as u64;
            s.edges.push(UtilityLink { id, head: (*a).into(), tail: (*b).into(), utility_type: "power".into() });
            s.power_lines.push(PowerLine { link_id: id, voltage: *v, owner_slot: 0 });
        }
        s
    }

    /// An MV feeder passes 40 m south of the factory; a transformer stands 150 m east, with
    /// its MV feed and an LV line running away from the factory.
    fn town() -> UtilityNetworkSnapshot {
        snapshot(
            &[
                ("pwr_600_888", "pwr_1100_888", VoltageClass::Medium), // 40 m south, MV
                ("pwr_1014_888", "xfmr_1014_820", VoltageClass::Medium), // xfmr MV feed (tee'd later)
                ("xfmr_1014_820", "pwr_1200_820", VoltageClass::Low),
            ],
            &[],
        )
    }

    fn graph_of(s: &UtilityNetworkSnapshot) -> UtilityGraph {
        hydrate_utility_graph_from_snapshot(s)
    }

    #[test]
    fn drop_skips_the_closer_mv_line_and_starts_at_the_transformer() {
        let g = graph_of(&town());
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        let ServiceDropPlan::Route { from, to, source } = plan_service_drop(lo, hi, &g) else {
            panic!("expected a drop");
        };
        assert_eq!(source, ServiceDropSource::Transformer, "MV line 40 m away is not an LV source");
        assert_eq!(from, Vec2::new(1014.5, 820.5));
        // Building end: the cell beside the east edge (x = 864), level with the transformer.
        assert_eq!(to, Vec2::new(864.5, 820.5));
        let attach = NodeCellIndex::build(&graph_of(&snapshot(&[], &["pwr_864_820"])));
        assert!(!attach.attach(&[AttachRect { lo, hi }], POWER_ATTACH_SNAP_M).is_empty(), "end cell attaches");
    }

    #[test]
    fn lv_span_beside_the_site_is_teed_mid_span() {
        let g = graph_of(&snapshot(&[("pwr_700_900", "pwr_1000_900", VoltageClass::Low)], &[]));
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        let ServiceDropPlan::Route { from, to, source } = plan_service_drop(lo, hi, &g) else {
            panic!("expected a drop");
        };
        assert_eq!(source, ServiceDropSource::LvTee);
        assert!((800.0..=864.0).contains(&from.x) && (from.y - 900.5).abs() < 1e-3, "{from}");
        assert!((to.y - 848.5).abs() < 1e-3 && (800.0..864.0).contains(&to.x), "south edge: {to}");
    }

    #[test]
    fn no_lv_source_or_too_far_or_already_attached() {
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        let mv_only = graph_of(&snapshot(&[("pwr_600_888", "pwr_1100_888", VoltageClass::Medium)], &[]));
        assert_eq!(plan_service_drop(lo, hi, &mv_only), ServiceDropPlan::NoLvSource);
        let far = graph_of(&snapshot(&[("xfmr_2000_820", "pwr_2100_820", VoltageClass::Low)], &[]));
        assert_eq!(plan_service_drop(lo, hi, &far), ServiceDropPlan::NoLvSource);
        let beside = graph_of(&snapshot(&[("pwr_864_820", "xfmr_1014_820", VoltageClass::Low)], &[]));
        assert_eq!(plan_service_drop(lo, hi, &beside), ServiceDropPlan::Attached);
        // A pole carrying both MV and LV (a bad join) is not an LV source.
        let mixed = graph_of(&snapshot(
            &[("pwr_900_820", "pwr_1300_820", VoltageClass::Medium), ("pwr_900_820", "pwr_900_600", VoltageClass::Low)],
            &[],
        ));
        let plan = plan_service_drop(lo, hi, &mixed);
        assert!(
            !matches!(plan, ServiceDropPlan::Route { from, .. } if from == Vec2::new(900.5, 820.5)),
            "{plan:?}"
        );
    }

    #[test]
    fn committed_site_gets_an_lv_drop_through_the_commit_funnel() {
        let mut app = App::new();
        let snap = town();
        app.add_message::<PowerServiceDropCommand>()
            .insert_resource(graph_of(&snap))
            .insert_resource(UtilityNetworkSnapshotResource(snap))
            .init_resource::<PowerLineWorksBook>()
            .add_systems(
                Update,
                (queue_service_drops_for_new_sites_system, drain_power_service_drops_system).chain(),
            );
        let owner = app.world_mut().spawn(FactionSlot(2)).id();
        let planned = |id: u64, archetype, origin| PlannedSite {
            site_id: SiteId(id),
            origin,
            footprint: FP,
            archetype,
            layer: LayerType::Surface,
            catalog_id: None,
            placement: None,
        };
        let site = |id: u64, archetype, phase| ConstructionSite {
            site_id: id,
            owner,
            archetype,
            phase,
            operational_readiness: 0.0,
        };
        app.world_mut().spawn((
            planned(42, SiteArchetype::Factory, ORIGIN),
            site(42, SiteArchetype::Factory, SiteConstructionPhase::Planned),
        ));
        // Controls: a map-start building and a trench line get no drop.
        app.world_mut().spawn((
            planned(43, SiteArchetype::Factory, BuildSiteTile { x: 50, z: 40 }),
            site(43, SiteArchetype::Factory, SiteConstructionPhase::Operational),
        ));
        app.world_mut().spawn((
            planned(44, SiteArchetype::TrenchLine, BuildSiteTile { x: 50, z: 60 }),
            site(44, SiteArchetype::TrenchLine, SiteConstructionPhase::Planned),
        ));
        let edges_before = app.world().resource::<UtilityNetworkSnapshotResource>().0.edges.len();
        app.update();

        let snap = &app.world().resource::<UtilityNetworkSnapshotResource>().0;
        assert_eq!(snap.edges.len(), edges_before + 1, "exactly one drop: {:?}", snap.edges);
        let drop = snap.edges.last().unwrap();
        assert_eq!((drop.head.as_str(), drop.tail.as_str()), ("xfmr_1014_820", "pwr_864_820"));
        let v = snap.power_lines.iter().find(|p| p.link_id == drop.id).unwrap().voltage;
        assert_eq!(v, VoltageClass::Low);

        // Voltage rule on the whole graph: every pole carries one voltage; only yards mix.
        let graph = app.world().resource::<UtilityGraph>();
        for n in graph.nodes.iter().filter(|n| n.key.starts_with("pwr_")) {
            let mut vs: Vec<_> =
                graph.power_edges.iter().filter(|e| e.from == n.id || e.to == n.id).map(|e| e.voltage).collect();
            vs.dedup();
            assert!(vs.len() <= 1, "{} mixes voltages {vs:?}", n.key);
        }
        // The building attaches to the drop's end.
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        let attached = NodeCellIndex::build(graph).attach(&[AttachRect { lo, hi }], POWER_ATTACH_SNAP_M);
        let end = graph.nodes.iter().find(|n| n.key == "pwr_864_820").unwrap().id;
        assert_eq!(attached, vec![end]);

        // Works: an LV bill charged to the site's faction, sized by the drop's metres.
        let works = app.world().resource::<PowerLineWorksBook>();
        let w = works.works.get(&drop.id).expect("works bill");
        assert_eq!(w.owner, OwnerId(2));
        assert_eq!(w.voltage, VoltageClass::Low);
        assert!((w.length_m - 150.0).abs() < 0.5, "length {} m", w.length_m);
        assert!(!works.link_conducts(drop.id), "drop conducts only once supplied");

        // Asked once only.
        app.world_mut().resource_mut::<UtilityGraph>().set_changed();
        app.update();
        let n = app.world().resource::<UtilityNetworkSnapshotResource>().0.edges.len();
        assert_eq!(n, edges_before + 1);
    }

    #[test]
    fn site_waits_for_an_lv_source_then_gets_its_drop() {
        let mut app = App::new();
        let snap = snapshot(&[("pwr_600_888", "pwr_1100_888", VoltageClass::Medium)], &[]);
        app.add_message::<PowerServiceDropCommand>()
            .insert_resource(graph_of(&snap))
            .insert_resource(UtilityNetworkSnapshotResource(snap))
            .add_systems(Update, queue_service_drops_for_new_sites_system);
        let owner = app.world_mut().spawn_empty().id();
        app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId(7),
                origin: ORIGIN,
                footprint: FP,
                archetype: SiteArchetype::FuelDepot,
                layer: LayerType::Surface,
                catalog_id: None,
                placement: None,
            },
            ConstructionSite {
                site_id: 7,
                owner,
                archetype: SiteArchetype::FuelDepot,
                phase: SiteConstructionPhase::Planned,
                operational_readiness: 0.0,
            },
        ));
        let sent = |app: &mut App| {
            app.world_mut().resource_mut::<Messages<PowerServiceDropCommand>>().drain().collect::<Vec<_>>()
        };
        app.update();
        assert!(sent(&mut app).is_empty(), "only MV nearby: wait");
        *app.world_mut().resource_mut::<UtilityGraph>() = graph_of(&town());
        app.update();
        let got = sent(&mut app);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].owner_slot, 0);
        assert_eq!(got[0].from_m, Vec2::new(1014.5, 820.5));
    }

    #[test]
    fn utility_yards_take_no_drop() {
        let mut p = PlannedSite {
            site_id: SiteId(1),
            origin: ORIGIN,
            footprint: FP,
            archetype: SiteArchetype::Factory,
            layer: LayerType::Surface,
            catalog_id: Some("grid_distribution_transformer".into()),
            placement: None,
        };
        assert!(!site_takes_service_drop(&p, None));
        p.catalog_id = Some("grid_substation".into());
        assert!(!site_takes_service_drop(&p, None));
        p.catalog_id = None;
        assert!(site_takes_service_drop(&p, None));
    }

    /// The plan for the factory with a lone transformer yard in the metre cell `key` names.
    fn plan_to_yard(key: &str) -> ServiceDropPlan {
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        plan_service_drop(lo, hi, &graph_of(&snapshot(&[], &[key])))
    }

    #[test]
    fn cutoff_is_500_m_from_the_footprint_edge_on_one_axis() {
        // East edge x = 864: cell centres 1363.5 / 1364.5 are 499.5 / 500.5 m out.
        assert_eq!(
            plan_to_yard("xfmr_1363_820"),
            ServiceDropPlan::Route {
                from: Vec2::new(1363.5, 820.5),
                to: Vec2::new(864.5, 820.5),
                source: ServiceDropSource::Transformer,
            }
        );
        assert_eq!(plan_to_yard("xfmr_1364_820"), ServiceDropPlan::NoLvSource);
    }

    #[test]
    fn cutoff_is_euclidean_from_the_footprint_corner() {
        // Corner (864, 848). 353.5 m on both axes is 499.92 m straight (707 m summed, 539 m
        // from the box centre); 354.5 m on both is 501.34 m, though each axis is under 500.
        assert_eq!(
            plan_to_yard("xfmr_1217_1201"),
            ServiceDropPlan::Route {
                from: Vec2::new(1217.5, 1201.5),
                to: Vec2::new(864.5, 848.5),
                source: ServiceDropSource::Transformer,
            }
        );
        assert_eq!(plan_to_yard("xfmr_1218_1202"), ServiceDropPlan::NoLvSource);
    }

    #[test]
    fn cutoff_applies_to_the_nearest_mid_span_point() {
        // A north-south LV line east of the factory. Its end poles are over 500 m away
        // (537 m and more), so only the span beside the footprint can be in reach.
        let (lo, hi) = footprint_box_m(ORIGIN, FP);
        let near = graph_of(&snapshot(&[("pwr_1363_600", "pwr_1363_1100", VoltageClass::Low)], &[]));
        let ServiceDropPlan::Route { from, to, source } = plan_service_drop(lo, hi, &near) else {
            panic!("expected a tee at 499.5 m");
        };
        assert_eq!(source, ServiceDropSource::LvTee);
        assert!((from.x - 1363.5).abs() < 1e-3 && (800.0..=848.0).contains(&from.y), "{from}");
        assert!((to.x - 864.5).abs() < 1e-3 && (800.0..=848.0).contains(&to.y), "east edge: {to}");
        let far = graph_of(&snapshot(&[("pwr_1364_600", "pwr_1364_1100", VoltageClass::Low)], &[]));
        assert_eq!(plan_service_drop(lo, hi, &far), ServiceDropPlan::NoLvSource);
    }

    #[test]
    fn cutoff_holds_for_a_line_committed_in_map_tiles() {
        // The draw tool commits tile points; the planner reads metre keys.
        let plan_after_commit = |pole_x_m: f32| {
            let tile = |x_m: f32| Vec3::new(x_m / TILE_METRES_GAMEPLAY, 0.0, 820.5 / TILE_METRES_GAMEPLAY);
            let mut placement = ActivePowerLinePlacement::default();
            placement.generated_segments.push(PowerLineSegmentPreview {
                start: tile(pole_x_m),
                end: tile(1500.5),
                valid: true,
            });
            let mut snap = snapshot(&[], &[]);
            let mut graph = graph_of(&snap);
            super::super::commit::commit_power_line_to_utility_graph(
                &mut placement,
                &mut snap,
                &mut graph,
                VoltageClass::Low,
            );
            assert_eq!(snap.edges.len(), 1, "{:?}", snap.edges);
            let (lo, hi) = footprint_box_m(ORIGIN, FP);
            plan_service_drop(lo, hi, &graph)
        };
        assert_eq!(
            plan_after_commit(1363.5),
            ServiceDropPlan::Route {
                from: Vec2::new(1363.5, 820.5),
                to: Vec2::new(864.5, 820.5),
                source: ServiceDropSource::LvPole,
            }
        );
        assert_eq!(plan_after_commit(1364.5), ServiceDropPlan::NoLvSource);
    }
}
