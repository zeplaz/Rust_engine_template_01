//! GRID-VOLT: the line tool says what voltage the far end will have before the line is built.
//!
//! The supply end is the end with the better voltage now: a plant, or a point on a live line. The
//! load is the building at the other end, else the dark grid there, else all the line can carry,
//! and the text always names it. Read-only; the numbers are those of the flow pass.

use bevy::prelude::*;

use crate::construction::{node_metres_from_key, ActiveBuildTool, ActivePowerLinePlacement, BuildTool};
use crate::entities::production::power::voltage::VoltageRules;
use crate::entities::production::power::{PowerFlowBook, PowerRatings};
use crate::infrastructure::{PowerAttachBook, UtilityGraph, VoltageClass};
use crate::strategic::SiteFootprint;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// How near a line an end must be to join it (tiles).
const ON_LINE_TILES: f32 = 0.75;

/// Value text of the "Far end" row.
#[derive(Component)]
pub struct SimPowerFarEndText;

/// What stands at one end of the drawn line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LineEnd {
    /// Voltage there now; `None` without power.
    share: Option<f32>,
    /// What waits for power there (MW).
    wants_mw: f32,
}

/// The end on the grid: the nearest line within reach of `p` (tiles).
fn end_on_grid(graph: &UtilityGraph, flow: &PowerFlowBook, p: Vec2) -> LineEnd {
    let at: std::collections::HashMap<u64, Vec2> = graph
        .nodes
        .iter()
        .filter_map(|n| Some((n.id, node_metres_from_key(&n.key)? / TILE_METRES_GAMEPLAY)))
        .collect();
    let near = graph
        .power_edges
        .iter()
        .filter_map(|e| {
            let (a, b) = (*at.get(&e.from)?, *at.get(&e.to)?);
            let along = b - a;
            let t = ((p - a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
            Some((p.distance(a + along * t), t, e))
        })
        .filter(|(d, ..)| *d <= ON_LINE_TILES)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, t, e)) = near else { return LineEnd::default() };
    let volts = |id: u64| flow.node_voltage.get(&id).map(|v| v.share);
    let share = match (volts(e.from), volts(e.to)) {
        (Some(a), Some(b)) => Some(a + (b - a) * t),
        (a, b) => a.or(b),
    };
    let dark = flow.island_of_node.get(&e.from).and_then(|id| flow.island(*id)).filter(|_| share.is_none());
    LineEnd { share, wants_mw: dark.map_or(0.0, |i| i.demand_mw) }
}

/// The end inside a building's footprint; `None` when the building has no part in the grid.
fn end_at_building(flow: &PowerFlowBook, attach: &PowerAttachBook, building: Entity) -> Option<LineEnd> {
    let state = flow.building(building);
    if state.is_some_and(|s| s.source) {
        return Some(LineEnd { share: Some(1.0), wants_mw: 0.0 });
    }
    let nodes = attach.attach.get(&building);
    if state.is_none() && nodes.is_none() {
        return None;
    }
    let volts = nodes.into_iter().flatten().filter_map(|n| flow.node_voltage.get(n));
    Some(LineEnd {
        share: volts.map(|v| v.share).reduce(f32::max),
        wants_mw: state.map_or(0.0, |s| s.demand_mw),
    })
}

/// Load and voltage at the far end of a line of this class and length (m).
fn far_end(rules: &VoltageRules, rating_mw: f32, class: VoltageClass, length_m: f32, ends: [LineEnd; 2]) -> (f32, f32) {
    let [a, b] = ends;
    let (near, far) = if b.share > a.share { (b, a) } else { (a, b) };
    let mw = if far.wants_mw > 0.0 { far.wants_mw } else { rating_mw };
    let share = near.share.unwrap_or(1.0) - rules.line_drop(class, mw, length_m / 1000.0);
    (mw, share.max(0.0))
}

fn far_end_text(rules: &VoltageRules, class: VoltageClass, (mw, share): (f32, f32)) -> String {
    let value = format!("{:.0} % at {mw:.0} MW", share * 100.0);
    if share >= rules.brownout {
        return value;
    }
    match class {
        VoltageClass::High => format!("{value}. Add a second line"),
        _ => format!("{value}. Use a higher voltage"),
    }
}

/// Sole writer of the "Far end" row.
pub fn sync_power_far_end_system(
    tool: Res<ActiveBuildTool>,
    placement: Res<ActivePowerLinePlacement>,
    graph: Option<Res<UtilityGraph>>,
    flow: Option<Res<PowerFlowBook>>,
    attach: Option<Res<PowerAttachBook>>,
    ratings: Option<Res<PowerRatings>>,
    sites: Query<(Entity, &SiteFootprint)>,
    mut texts: Query<&mut Text, With<SimPowerFarEndText>>,
) {
    let BuildTool::PowerLine(class) = tool.tool else { return };
    let drawn = placement.generated_segments.first().zip(placement.generated_segments.last());
    let text = match (drawn, &graph, &flow, &attach, &ratings) {
        (Some((first, last)), Some(graph), Some(flow), Some(attach), Some(ratings)) => {
            let end = |p: Vec3| {
                let p = Vec2::new(p.x, p.z);
                let tile = p.floor().as_ivec2();
                let here = sites.iter().filter(|(_, foot)| foot.tiles.contains(&tile));
                here.filter_map(|(e, _)| end_at_building(flow, attach, e))
                    .next()
                    .unwrap_or_else(|| end_on_grid(graph, flow, p))
            };
            let ends = [end(first.start), end(last.end)];
            let length_m = placement.path_summary().length_m;
            far_end_text(&ratings.voltage, class, far_end(&ratings.voltage, ratings.line_mw(class), class, length_m, ends))
        }
        _ => "-".to_owned(),
    };
    for mut t in &mut texts {
        if t.0 != text {
            t.0.clone_from(&text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::production::power::{compute_power_flow, FlowLoad, FlowSource, PowerPlantType};
    use crate::infrastructure::utility::graph::test_power_graph;
    use crate::infrastructure::utility::{powered_utility_node_ids_with_buses, PowerBus, PowerBusRole};
    use VoltageClass::{Low, Medium};

    #[test]
    fn the_tool_shows_the_voltage_the_built_line_will_have() {
        let rules = VoltageRules::default();
        let plant = LineEnd { share: Some(1.0), wants_mw: 0.0 };
        let homes = LineEnd { share: None, wants_mw: 10.0 };
        let told = far_end(&rules, 20.0, Low, 8000.0, [plant, homes]);
        assert_eq!(told, far_end(&rules, 20.0, Low, 8000.0, [homes, plant]), "drawn from either end");
        assert_eq!(far_end_text(&rules, Low, told), "86 % at 10 MW. Use a higher voltage");
        let medium = far_end(&rules, 120.0, Medium, 8000.0, [plant, homes]);
        assert_eq!(far_end_text(&rules, Medium, medium), "99 % at 10 MW");
        let open = far_end(&rules, 20.0, Low, 1000.0, [plant, LineEnd::default()]);
        assert_eq!(far_end_text(&rules, Low, open), "96 % at 20 MW", "nothing there yet: all it can carry");

        // Built, the same line gives the same voltage.
        let g = test_power_graph(&[("plant_0_0", "pwr_8000_0", Low)]);
        let id = |key: &str| g.nodes.iter().find(|n| n.key == key).unwrap().id;
        let (station, load) = (Entity::from_bits(1), Entity::from_bits(2));
        let mut attach = PowerAttachBook::default();
        attach.attach.insert(station, vec![id("plant_0_0")]);
        attach.attach.insert(load, vec![id("pwr_8000_0")]);
        attach.buses = vec![PowerBus::new(PowerBusRole::Plant, vec![id("plant_0_0")])];
        attach.powered = powered_utility_node_ids_with_buses(&g, &attach.blocked_links, &attach.buses);
        let source = FlowSource { entity: station, kind: PowerPlantType::Gas, available_mw: 50.0 };
        let homes = FlowLoad { entity: load, demand_mw: 10.0, shed_rank: None, motors: false };
        let flow = compute_power_flow(&g, &attach, &[source], &[homes]);
        assert!((flow.site_voltage[&load].share - told.1).abs() < 1e-4);

        let wired = end_at_building(&flow, &attach, load).unwrap();
        assert_eq!((wired.share, wired.wants_mw), (Some(flow.site_voltage[&load].share), 10.0));
        assert_eq!(end_at_building(&flow, &attach, station).unwrap(), plant);
        assert!(end_at_building(&flow, &attach, Entity::from_bits(9)).is_none());

        // A new line that starts half way along it starts from the voltage there.
        let half = end_on_grid(&g, &flow, Vec2::new(4000.0, 0.5) / TILE_METRES_GAMEPLAY);
        assert!((half.share.unwrap() - (1.0 + told.1) / 2.0).abs() < 1e-3);
        assert_eq!(end_on_grid(&g, &flow, Vec2::new(4000.0, 400.0) / TILE_METRES_GAMEPLAY), LineEnd::default());
    }
}
