//! Military / demolish tool — cut nearest power segment (DES-POWER-TARGETING-001 wire).

use std::collections::HashSet;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::gui::hud::simulation_pointer_gate::{
    simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer,
};
use crate::gui::{MapCameraDesiredRes, SimulationMapViewport};
use crate::infrastructure::utility::{powered_utility_node_ids_with_buses, UtilityGraph};
use crate::infrastructure::{PowerAttachBook, PowerBusRole};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

use super::damage::{cut_power_line_segment, preview_island_offline_from_cut, PowerLineDamageBook};
use super::node_damage::{
    knockout_power_node, knockout_preview_message, nearest_knockout_node, outage_preview_tail,
    preview_island_offline_from_node_knockout, PowerNodeDamageBook, PowerNodeKind,
};
use crate::construction::map_pick_params::ConstructionMapPick;
use crate::construction::build_tool_authority::{ActiveBuildTool, BuildTool};
use crate::construction::roads::cursor_world_on_map;
use crate::infrastructure::utility::graph::UtilityNetworkSnapshotResource;

const CUT_PICK_RADIUS_M: f32 = 2.5;
const NODE_PICK_RADIUS_M: f32 = 2.0;

#[derive(Resource, Debug, Default, Clone)]
pub struct PowerLineCutToast {
    pub last_message: String,
    pub cuts_total: u32,
}

/// What a click with the cut tool would hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerCutTarget {
    Node(u64, PowerNodeKind),
    Line(u64),
}

/// Transformer / substation pad first, else the nearest line. Shared by hover and click.
#[must_use]
fn pick_cut_target(
    utility: &UtilityGraph,
    nodes: &PowerNodeDamageBook,
    cursor: Vec2,
) -> Option<PowerCutTarget> {
    if let Some((node_id, kind, _)) =
        nearest_knockout_node(utility, nodes, cursor, NODE_PICK_RADIUS_M)
    {
        return Some(PowerCutTarget::Node(node_id, kind));
    }
    let node_pos: std::collections::HashMap<u64, Vec2> =
        utility.nodes.iter().map(|n| (n.id, n.position)).collect();
    let mut best: Option<(u64, f32)> = None;
    for edge in &utility.power_edges {
        let (Some(from), Some(to)) = (node_pos.get(&edge.from), node_pos.get(&edge.to)) else {
            continue;
        };
        let dist = dist_point_to_segment(cursor, *from, *to);
        if dist <= CUT_PICK_RADIUS_M && best.map(|(_, d)| dist < d).unwrap_or(true) {
            best = Some((edge.link_id, dist));
        }
    }
    best.map(|(link_id, _)| PowerCutTarget::Line(link_id))
}

/// Loads powered now that the cut would leave without any live attachment. Replays the
/// attach book's bus-aware reachability; the book itself is not touched.
#[must_use]
fn loads_newly_dark(
    utility: &UtilityGraph,
    attach: &PowerAttachBook,
    target: PowerCutTarget,
) -> u32 {
    let mut blocked = attach.blocked_links.clone();
    let mut buses = attach.buses.clone();
    match target {
        PowerCutTarget::Line(link_id) => {
            blocked.insert(link_id);
        }
        PowerCutTarget::Node(node_id, _) => {
            blocked.extend(
                utility
                    .power_edges
                    .iter()
                    .filter(|e| e.from == node_id || e.to == node_id)
                    .map(|e| e.link_id),
            );
            buses.retain(|b| b.role != PowerBusRole::Bridge || !b.node_ids.contains(&node_id));
        }
    }
    let after = powered_utility_node_ids_with_buses(utility, &blocked, &buses);
    // Grid yards and plants are not loads.
    let yards: HashSet<Entity> = attach.buses.iter().filter_map(|b| b.owner).collect();
    attach
        .attach
        .iter()
        .filter(|(entity, ids)| {
            !yards.contains(*entity)
                && attach.building_powered(**entity)
                && !ids.iter().any(|id| after.contains(id))
        })
        .count() as u32
}

/// Outage warning for the hovered cut target; `line` is `None` with nothing under the tool.
#[derive(Resource, Debug, Default)]
pub struct PowerCutPreview {
    pub line: Option<String>,
    /// Hovered target and grid revision `line` was worked out for.
    key: Option<(PowerCutTarget, u64)>,
}

impl PowerCutPreview {
    /// Recompute only for a new target or grid revision. Returns true when it did.
    fn refresh(
        &mut self,
        utility: &UtilityGraph,
        attach: &PowerAttachBook,
        target: PowerCutTarget,
    ) -> bool {
        let key = Some((target, attach.revision));
        if self.key == key {
            return false;
        }
        let loads = loads_newly_dark(utility, attach, target);
        self.line = Some(match target {
            PowerCutTarget::Node(_, kind) => knockout_preview_message(kind, loads),
            PowerCutTarget::Line(_) => format!("Cut line → {}", outage_preview_tail(loads)),
        });
        self.key = key;
        true
    }

    fn clear(&mut self) {
        self.line = None;
        self.key = None;
    }
}

/// Publish the outage warning while the cut tool hovers a line or pad. Reads the grid only.
pub fn preview_power_cut_hover_system(
    tool: Res<ActiveBuildTool>,
    map: ConstructionMapPick,
    utility: Option<Res<UtilityGraph>>,
    attach: Option<Res<PowerAttachBook>>,
    nodes: Res<PowerNodeDamageBook>,
    mut preview: ResMut<PowerCutPreview>,
) {
    let hovering = tool.tool == BuildTool::Demolish
        && simulation_tool_pointer(map.gate.as_deref()) == SimulationToolPointer::Free;
    let target = utility.as_deref().filter(|_| hovering).and_then(|u| {
        let c = map.cursor_world()?;
        pick_cut_target(u, &nodes, Vec2::new(c.x, c.z))
    });
    let (Some(utility), Some(target)) = (utility.as_deref(), target) else {
        preview.clear();
        return;
    };
    let Some(attach) = attach.as_deref() else {
        preview.clear();
        preview.line = Some("Outage preview unavailable".into());
        return;
    };
    preview.refresh(utility, attach, target);
}

pub fn power_line_demolish_cut_system(
    buttons: Res<ButtonInput<MouseButton>>,
    tool: Res<ActiveBuildTool>,
    win: Query<&Window, With<PrimaryWindow>>,
    authority: Option<Res<crate::render::view_runtime::ViewProjectionAuthority>>,
    desired: Res<MapCameraDesiredRes>,
    map_vp: Res<SimulationMapViewport>,
    params: Res<WorldGenParams>,
    utility: Option<Res<UtilityGraph>>,
    snap: Option<Res<UtilityNetworkSnapshotResource>>,
    mut book: ResMut<PowerLineDamageBook>,
    mut nodes: ResMut<PowerNodeDamageBook>,
    mut toast: ResMut<PowerLineCutToast>,
    pointer_gate: Option<Res<SimulationMapPointerGate>>,
) {
    if tool.tool != BuildTool::Demolish {
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    if simulation_tool_pointer(pointer_gate.as_deref()) != SimulationToolPointer::Free {
        return;
    }
    let Ok(window) = win.single() else {
        return;
    };
    let Some(cursor) = cursor_world_on_map(
        window,
        pointer_gate.as_deref(),
        authority.as_deref(),
        desired.as_ref(),
        map_vp.as_ref(),
        params.as_ref(),
    ) else {
        return;
    };
    let Some(utility) = utility else {
        return;
    };
    let cursor2 = Vec2::new(cursor.x, cursor.z);

    // Prefer transformer / substation knockout when the cursor is on the pad.
    let link_id = match pick_cut_target(&utility, &nodes, cursor2) {
        Some(PowerCutTarget::Node(node_id, kind)) => {
            let offline = snap
                .as_deref()
                .map(|s| {
                    preview_island_offline_from_node_knockout(
                        &utility, &s.0, &book, &nodes, node_id,
                    )
                })
                .unwrap_or(0);
            if knockout_power_node(&mut nodes, node_id) {
                toast.cuts_total = toast.cuts_total.saturating_add(1);
                toast.last_message = if offline == 0 {
                    format!("✓ {kind:?} destroyed — no consumers lost")
                } else {
                    format!("✓ {kind:?} destroyed — {offline} offline")
                };
            }
            return;
        }
        Some(PowerCutTarget::Line(link_id)) => link_id,
        None => {
            toast.last_message = "○ No power target here".into();
            return;
        }
    };

    let offline = snap
        .as_deref()
        .map(|s| preview_island_offline_from_cut(&utility, &s.0, &book, link_id))
        .unwrap_or(0);

    if cut_power_line_segment(&mut book, link_id) {
        toast.cuts_total = toast.cuts_total.saturating_add(1);
        toast.last_message = if offline > 0 {
            format!("✓ Line cut — {offline} offline")
        } else {
            "✓ Line cut — no consumers lost".into()
        };
    }
}

fn dist_point_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

#[must_use]
pub fn power_line_cut_input_wired() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dist_point_to_segment_midpoint() {
        let d = dist_point_to_segment(Vec2::new(2.0, 0.0), Vec2::ZERO, Vec2::new(4.0, 0.0));
        assert!(d < 0.01);
    }

    use crate::infrastructure::utility::hydrate_utility_graph_from_snapshot;
    use crate::infrastructure::{
        PowerBus, PowerLine, UtilityLink, UtilityNetworkSnapshot, VoltageClass,
        UTILITY_NETWORK_SCHEMA_V1,
    };

    fn graph(links: &[(u64, &str, &str)]) -> UtilityGraph {
        let mut nodes: Vec<String> = Vec::new();
        for (_, a, b) in links {
            for k in [*a, *b] {
                if !nodes.iter().any(|n| n == k) {
                    nodes.push(k.into());
                }
            }
        }
        hydrate_utility_graph_from_snapshot(&UtilityNetworkSnapshot {
            schema_version: UTILITY_NETWORK_SCHEMA_V1,
            nodes,
            edges: links
                .iter()
                .map(|(id, a, b)| UtilityLink {
                    id: *id,
                    head: (*a).into(),
                    tail: (*b).into(),
                    utility_type: "power".into(),
                })
                .collect(),
            power_lines: links
                .iter()
                .map(|(id, _, _)| PowerLine {
                    link_id: *id,
                    voltage: VoltageClass::Low,
                    owner_slot: 0,
                })
                .collect(),
            water_pipes: vec![],
        })
    }

    fn id(g: &UtilityGraph, key: &str) -> u64 {
        g.nodes.iter().find(|n| n.key == key).unwrap().id
    }

    /// One load per entry, attached to the named nodes; `open` links already do not conduct.
    fn attach_book(g: &UtilityGraph, loads: &[&[&str]], open: &[u64]) -> PowerAttachBook {
        let mut world = World::new();
        let mut book = PowerAttachBook::default();
        for keys in loads {
            let ids = keys.iter().map(|k| id(g, k)).collect();
            book.attach.insert(world.spawn_empty().id(), ids);
        }
        book.blocked_links = open.iter().copied().collect();
        book.powered = powered_utility_node_ids_with_buses(g, &book.blocked_links, &[]);
        book
    }

    #[test]
    fn preview_counts_no_load_with_another_feed_and_each_load_once() {
        let radial = graph(&[(1, "plant_0_0", "pwr_5_0"), (2, "pwr_5_0", "pwr_10_0")]);
        let load: &[&str] = &["pwr_5_0", "pwr_10_0"];
        let book = attach_book(&radial, &[load], &[]);
        assert_eq!(loads_newly_dark(&radial, &book, PowerCutTarget::Line(1)), 1);
        // Still fed through its other end.
        assert_eq!(loads_newly_dark(&radial, &book, PowerCutTarget::Line(2)), 0);

        let ring = graph(&[
            (1, "plant_0_0", "pwr_5_0"),
            (2, "pwr_5_0", "pwr_10_0"),
            (3, "plant_0_0", "pwr_10_0"),
        ]);
        let book = attach_book(&ring, &[&["pwr_10_0"]], &[]);
        assert_eq!(loads_newly_dark(&ring, &book, PowerCutTarget::Line(2)), 0);
    }

    #[test]
    fn preview_ignores_loads_already_dark() {
        let g = graph(&[(1, "plant_0_0", "pwr_5_0"), (2, "pwr_5_0", "pwr_10_0")]);
        let book = attach_book(&g, &[&["pwr_5_0"], &["pwr_10_0"]], &[2]);
        assert_eq!(loads_newly_dark(&g, &book, PowerCutTarget::Line(1)), 1);
    }

    #[test]
    fn knockout_preview_counts_loads_but_not_the_yard_itself() {
        let g = graph(&[(1, "plant_0_0", "xfmr_5_0"), (2, "xfmr_5_0", "pwr_10_0")]);
        let mut book = attach_book(&g, &[&["xfmr_5_0"], &["pwr_10_0"]], &[]);
        let yard = *book
            .attach
            .iter()
            .find(|(_, ids)| ids.contains(&id(&g, "xfmr_5_0")))
            .unwrap()
            .0;
        book.buses
            .push(PowerBus::new(PowerBusRole::Bridge, vec![id(&g, "xfmr_5_0")]).owned(yard, 0.0));
        let target = PowerCutTarget::Node(id(&g, "xfmr_5_0"), PowerNodeKind::Transformer);
        assert_eq!(loads_newly_dark(&g, &book, target), 1);
    }

    #[test]
    fn hover_preview_leaves_the_grid_alone_and_waits_for_a_change() {
        let g = graph(&[(1, "plant_0_0", "pwr_5_0"), (2, "pwr_5_0", "pwr_10_0")]);
        let mut book = attach_book(&g, &[&["pwr_10_0"]], &[]);
        let (powered, blocked, attach) =
            (book.powered.clone(), book.blocked_links.clone(), book.attach.clone());
        let mut preview = PowerCutPreview::default();

        assert!(preview.refresh(&g, &book, PowerCutTarget::Line(2)));
        assert_eq!(preview.line.as_deref(), Some("Cut line → 1 load would lose power"));
        assert!(!preview.refresh(&g, &book, PowerCutTarget::Line(2)));
        assert_eq!(book.powered, powered);
        assert_eq!(book.blocked_links, blocked);
        assert_eq!(book.attach, attach);

        assert!(preview.refresh(&g, &book, PowerCutTarget::Line(1)));
        book.revision += 1;
        assert!(preview.refresh(&g, &book, PowerCutTarget::Line(1)));
        preview.clear();
        assert!(preview.line.is_none());
        assert!(preview.refresh(&g, &book, PowerCutTarget::Line(1)));
    }
}
