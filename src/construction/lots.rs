//! Truck lot paint tool (PLAN-TRUCK-YARDS TY-2): with [`BuildTool::Lot`] armed, drag a box on the
//! map; the ghost shows the lot (bays, kerb) and whether it fits; release lays it through
//! [`LotPlanQueue`] (the yard owner in `site_staging` decides: grow a depot yard, or a standalone
//! lot with its own driveway). Right-click cancels the drag.
//!
//! Writes only the plan queue and the preview ghost — preview never mutates gameplay.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::corridor_network::CorridorNetwork;
use super::roads::cursor_world_on_map;
use super::site_staging::{lot_plan_problem, road_and_verge_tiles, LotPlan, LotPlanQueue, LotProblem, SiteStagingArea};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::{MapCameraDesiredRes, SimulationMapViewport};
use crate::strategic::SiteFootprint;
use crate::systems::water::WaterTileProbe;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// The lot being dragged (preview only): its plan and what is wrong with it.
#[derive(Resource, Debug, Default, Clone)]
pub struct LotPaintGhost {
    pub plan: Option<LotPlan>,
    pub problem: Option<LotProblem>,
    /// Drag start tile.
    anchor: Option<IVec2>,
}

impl LotPaintGhost {
    /// A plan with nothing in its way.
    #[must_use]
    pub fn fits(&self) -> bool {
        self.plan.is_some() && self.problem.is_none()
    }
}

/// Pointer and map reads of the lot tool (tool input domain).
#[derive(SystemParam)]
pub struct LotPaintPointer<'w, 's> {
    buttons: Res<'w, ButtonInput<MouseButton>>,
    win: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    gate: Option<Res<'w, SimulationMapPointerGate>>,
    authority: Option<Res<'w, crate::render::view_runtime::ViewProjectionAuthority>>,
    desired: Res<'w, MapCameraDesiredRes>,
    map_vp: Res<'w, SimulationMapViewport>,
    params: Res<'w, WorldGenParams>,
}

impl LotPaintPointer<'_, '_> {
    fn tile(&self) -> Option<IVec2> {
        if simulation_tool_pointer(self.gate.as_deref()) != SimulationToolPointer::Free {
            return None;
        }
        let window = self.win.single().ok()?;
        let w = cursor_world_on_map(
            window,
            self.gate.as_deref(),
            self.authority.as_deref(),
            self.desired.as_ref(),
            self.map_vp.as_ref(),
            self.params.as_ref(),
        )?;
        Some(IVec2::new(w.x.floor() as i32, w.z.floor() as i32))
    }
}

/// Drag a lot box: press sets the corner, the ghost follows the cursor, release queues the plan
/// when the ghost fits. Right button drops the drag.
pub fn lot_paint_input_system(
    tool: Res<ActiveBuildTool>,
    pointer: LotPaintPointer,
    mut ghost: ResMut<LotPaintGhost>,
    mut queue: ResMut<LotPlanQueue>,
) {
    if tool.tool != BuildTool::Lot {
        if ghost.plan.is_some() || ghost.anchor.is_some() {
            *ghost = LotPaintGhost::default();
        }
        return;
    }
    if pointer.buttons.just_pressed(MouseButton::Right) {
        *ghost = LotPaintGhost::default();
        return;
    }
    let Some(tile) = pointer.tile() else {
        return;
    };
    if pointer.buttons.just_pressed(MouseButton::Left) {
        ghost.anchor = Some(tile);
    }
    let corner = ghost.anchor.unwrap_or(tile);
    let plan = LotPlan::between(corner, tile, 0);
    if ghost.plan != Some(plan) {
        ghost.plan = Some(plan);
    }
    if pointer.buttons.just_released(MouseButton::Left) && ghost.anchor.is_some() {
        if ghost.fits() {
            queue.pending.push(plan);
        }
        *ghost = LotPaintGhost::default();
    }
}

/// What stands in the ghost's way: water, a road or its verge, a building, a yard or pad.
pub fn check_lot_ghost_system(
    mut ghost: ResMut<LotPaintGhost>,
    water: WaterTileProbe,
    network: Option<Res<CorridorNetwork>>,
    footprints: Query<&SiteFootprint>,
    pads: Query<&SiteStagingArea>,
) {
    let Some(plan) = ghost.plan else {
        return;
    };
    let roads = road_and_verge_tiles(network.as_deref());
    let tiles = plan.tiles();
    let taken = |t: IVec2| {
        footprints.iter().any(|f| f.tiles.contains(&t)) || pads.iter().any(|p| p.tiles.contains(&t))
    };
    let problem = if tiles.len() > 400 {
        lot_plan_problem(&plan, |_| false)
    } else {
        lot_plan_problem(&plan, |t| t.x < 0 || t.y < 0 || (water.ready() && water.is_water(t.x, t.y)) || roads.contains(&t) || taken(t))
    };
    if ghost.problem != problem {
        ghost.problem = problem;
    }
}
