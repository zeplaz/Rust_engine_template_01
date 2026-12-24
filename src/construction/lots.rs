//! Truck lot paint tool (PLAN-TRUCK-YARDS TY-2): with [`BuildTool::Lot`] armed, drag a box on the
//! map; the ghost shows the lot (bays, kerb) and whether it fits; release lays it through
//! [`LotPlanQueue`] (the yard owner in `site_staging` decides: grow a depot yard, or a standalone
//! lot with its own driveway). Right-click cancels the drag. A label beside the cursor gives the
//! price; the lot is laid once that material has been hauled.
//!
//! Writes only the plan queue and the preview ghost — preview never mutates gameplay.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::roads::cursor_world_on_map;
use super::site_staging::{
    bill_text, FirstYard, grow_target, lot_bill, lot_plan_problem, DepotYard, LotGround, LotPlan, LotPlanQueue, LotProblem, YardTier,
};
use crate::gui::hud::simulation_pointer_gate::{simulation_tool_pointer, SimulationMapPointerGate, SimulationToolPointer};
use crate::gui::{MapCameraDesiredRes, SimulationMapViewport};
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// The lot being dragged (preview only): its plan and what is wrong with it.
#[derive(Resource, Debug, Default, Clone)]
pub struct LotPaintGhost {
    pub plan: Option<LotPlan>,
    pub problem: Option<LotProblem>,
    /// Surface it would get: that of the yard it extends, else gravel.
    pub tier: YardTier,
    /// Drag start tile.
    anchor: Option<IVec2>,
    /// Window cursor (logical px), where the price label sits.
    cursor: Vec2,
}

/// The price label beside the lot ghost.
#[derive(Component)]
pub struct LotPriceLabel;

/// Label offset from the cursor (px), clear of the pointer.
const LABEL_OFFSET_PX: f32 = 18.0;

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
    if let Some(cursor) = pointer.win.single().ok().and_then(Window::cursor_position) {
        if ghost.cursor != cursor {
            ghost.cursor = cursor;
        }
    }
    if pointer.buttons.just_released(MouseButton::Left) && ghost.anchor.is_some() {
        if ghost.fits() {
            queue.pending.push(plan);
        }
        *ghost = LotPaintGhost::default();
    }
}

/// The price beside the cursor.
#[must_use]
pub fn lot_price_text(plan: &LotPlan, tier: YardTier, first_yard: FirstYard) -> String {
    let billed = || format!("Truck lot, {}: {}", tier.label(), bill_text(&lot_bill(plan, tier)));
    match first_yard {
        FirstYard::Of(_) => "First truck yard: free\nLaid at once; your trucks arrive when it stands".to_owned(),
        FirstYard::TooFar => format!("{}\nToo far from your HQ to be its free first yard", billed()),
        FirstYard::NotNeeded => format!("{}\nLaid once trucked in from your stock", billed()),
    }
}

/// What stands in the ghost's way: water, a road or its verge, a building, a yard, a pad or a lot
/// still waiting for material; and the surface the lot would get.
pub fn check_lot_ghost_system(
    mut ghost: ResMut<LotPaintGhost>,
    ground: LotGround,
    yards: Query<(Entity, &DepotYard, Option<&YardTier>)>,
    queue: Res<LotPlanQueue>,
    mut commands: Commands,
    mut labels: Query<(Entity, &mut Text, &mut Node), With<LotPriceLabel>>,
) {
    let Some(plan) = ghost.plan else {
        for (label, ..) in &labels {
            commands.entity(label).despawn();
        }
        return;
    };
    let problem = if plan.tile_count() > 400 {
        lot_plan_problem(&plan, |_| false)
    } else {
        let mut taken = ground.taken(&[]);
        taken.extend(queue.waiting_tiles());
        ground.problem(&plan, &taken)
    };
    if ghost.problem != problem {
        ghost.problem = problem;
    }
    let tier = grow_target(&plan, yards.iter()).map_or(YardTier::default(), |(_, _, tier)| tier);
    if ghost.tier != tier {
        ghost.tier = tier;
    }

    let text = lot_price_text(&plan, tier, ground.first_yard(&plan, &[]));
    let (left, top) = (Val::Px(ghost.cursor.x + LABEL_OFFSET_PX), Val::Px(ghost.cursor.y + LABEL_OFFSET_PX));
    if let Ok((_, mut shown, mut node)) = labels.single_mut() {
        if shown.0 != text {
            shown.0 = text;
        }
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
    } else {
        commands.spawn((
            LotPriceLabel,
            Text::new(text),
            Node { position_type: PositionType::Absolute, left, top, padding: UiRect::all(Val::Px(4.0)), ..default() },
            BackgroundColor(Color::srgba(0.06, 0.09, 0.11, 0.85)),
            TextFont::from_font_size(13.0),
            Pickable::IGNORE,
            GlobalZIndex(1300),
        ));
    }
}
