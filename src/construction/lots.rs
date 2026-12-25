//! Truck lot paint tool (PLAN-TRUCK-YARDS TY-2): with [`BuildTool::Lot`] armed, drag a box on the
//! map; the ghost shows the lot (bays, kerb) and whether it fits; release lays it through
//! [`LotPlanQueue`] (the yard owner in `site_staging` decides: grow a depot yard, or a standalone
//! lot with its own driveway). Right-click cancels the drag. A label beside the cursor gives the
//! price; the lot is laid once that material has been hauled.
//!
//! The yard card offers the free sides of a yard as ready-made lots ([`YardExtensions`]); pointing at
//! one shows it with the same ghost.
//!
//! Writes only the plan queue and the preview ghost — preview never mutates gameplay.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::roads::cursor_world_on_map;
use super::site_staging::{
    bill_text, FirstYard, grow_target, lot_bill, lot_plan_problem, yard_box, DepotYard, LotGround, LotPlan, LotPlanQueue,
    LotProblem, YardTier,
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
    /// Shown for the yard card, which has the price on its button.
    from_card: bool,
    /// One marked tile, not ground for a lot: nothing can be in its way.
    marks_tile: bool,
}

/// Deepest strip (tiles) offered on one side of a yard.
const EXTENSION_MAX_DEPTH: i32 = 3;
/// Frames between two looks at the free ground round the shown yard.
const EXTENSION_CHECK_FRAMES: u32 = 30;

/// One side a yard can grow to.
#[derive(Clone, Debug, PartialEq)]
pub struct YardExtension {
    pub side: &'static str,
    pub plan: LotPlan,
    pub bill: Vec<(String, u32)>,
    pub extra_bays: usize,
}

/// Free sides of the yard whose card is open. `yard` and `hovered` are set by the card; the sides
/// are written by [`find_yard_extensions_system`] only.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct YardExtensions {
    pub yard: Option<Entity>,
    /// The strip the player points at.
    pub hovered: Option<LotPlan>,
    /// The tile marked for a construction machine; shown instead of a strip.
    pub marked: Option<IVec2>,
    /// The yard `sides` were found for.
    found_for: Option<Entity>,
    sides: Vec<YardExtension>,
}

impl YardExtensions {
    /// Free sides of `yard`; none while they are still being looked up.
    #[must_use]
    pub fn of(&self, yard: Entity) -> &[YardExtension] {
        if self.found_for == Some(yard) { &self.sides } else { &[] }
    }
}

/// The strips that would grow the yard box `[lo, hi)`: on each side the shallowest one that adds a
/// bay and has nothing in its way.
#[must_use]
pub fn yard_extensions(
    (lo, hi): (IVec2, IVec2),
    owner_slot: u8,
    tier: YardTier,
    free: impl Fn(&LotPlan) -> bool,
) -> Vec<YardExtension> {
    let bays = |lo, hi| DepotYard::over(&LotPlan { lo, hi, owner_slot }.tiles()).map_or(0, |y| y.capacity());
    let now = bays(lo, hi);
    let strip = |side: &str, d: i32| match side {
        // Rows grow northward (up on the map).
        "north" => (IVec2::new(lo.x, hi.y), IVec2::new(hi.x, hi.y + d)),
        "south" => (IVec2::new(lo.x, lo.y - d), IVec2::new(hi.x, lo.y)),
        "west" => (IVec2::new(lo.x - d, lo.y), IVec2::new(lo.x, hi.y)),
        _ => (IVec2::new(hi.x, lo.y), IVec2::new(hi.x + d, hi.y)),
    };
    ["north", "south", "west", "east"]
        .into_iter()
        .filter_map(|side| {
            (1..=EXTENSION_MAX_DEPTH).find_map(|d| {
                let (a, b) = strip(side, d);
                let plan = LotPlan { lo: a, hi: b, owner_slot };
                let extra_bays = bays(lo.min(a), hi.max(b)).saturating_sub(now);
                (extra_bays > 0 && free(&plan))
                    .then(|| YardExtension { side, bill: lot_bill(&plan, tier), plan, extra_bays })
            })
        })
        .collect()
}

/// Sides `yard` can grow to now, on the same terms as the lot tool. None while something is being
/// built onto it or it is being paved: its box is about to change.
#[must_use]
pub(crate) fn free_yard_extensions(
    yard: &DepotYard,
    owner_slot: u8,
    tier: YardTier,
    ground: &LotGround,
    queue: &LotPlanQueue,
) -> Vec<YardExtension> {
    let at = yard_box(yard);
    if queue.building_onto(at) || queue.paving(at) {
        return Vec::new();
    }
    let mut taken = ground.taken(&[]);
    taken.extend(queue.waiting_tiles());
    yard_extensions(at, owner_slot, tier, |plan| ground.problem(plan, &taken).is_none())
}

/// Looks up the free sides of the yard whose card is open.
pub fn find_yard_extensions_system(
    mut offers: ResMut<YardExtensions>,
    yards: Query<(&DepotYard, Option<&YardTier>)>,
    ground: LotGround,
    queue: Res<LotPlanQueue>,
    mut frames: Local<u32>,
) {
    let Some((e, (yard, tier))) = offers.yard.and_then(|e| Some((e, yards.get(e).ok()?))) else {
        if offers.found_for.is_some() {
            offers.found_for = None;
            offers.sides.clear();
        }
        return;
    };
    *frames += 1;
    if offers.found_for == Some(e) && *frames < EXTENSION_CHECK_FRAMES && !queue.is_changed() {
        return;
    }
    *frames = 0;
    let tier = tier.copied().unwrap_or_default();
    let sides = free_yard_extensions(yard, crate::economy::logistics::orders::OwnerId::PLAYER.0, tier, &ground, &queue);
    if offers.found_for != Some(e) || offers.sides != sides {
        offers.found_for = Some(e);
        offers.sides = sides;
    }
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
    offers: Res<YardExtensions>,
) {
    if tool.tool != BuildTool::Lot {
        let marks_tile = offers.marked.is_some();
        let shown = offers.marked.map(|t| LotPlan::between(t, t, 0)).or(offers.hovered);
        if shown.is_some() {
            if ghost.plan != shown || !ghost.from_card || ghost.marks_tile != marks_tile {
                *ghost = LotPaintGhost { plan: shown, from_card: true, marks_tile, ..default() };
            }
        } else if ghost.plan.is_some() || ghost.anchor.is_some() {
            *ghost = LotPaintGhost::default();
        }
        return;
    }
    if ghost.from_card {
        *ghost = LotPaintGhost::default();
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
    let problem = if ghost.marks_tile {
        None
    } else if plan.tile_count() > 400 {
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

    if ghost.from_card {
        for (label, ..) in &labels {
            commands.entity(label).despawn();
        }
        return;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5 x 3 yard with a road along its south side and a building one tile east.
    #[test]
    fn a_yard_is_offered_the_free_sides_that_add_bays() {
        let (lo, hi) = (IVec2::new(10, 10), IVec2::new(15, 13));
        let blocked = |t: IVec2| t.y == 8 || t.x >= 16;
        let found = yard_extensions((lo, hi), 0, YardTier::Gravel, |p| p.tiles().into_iter().all(|t| !blocked(t)));
        let sides: Vec<_> = found.iter().map(|e| (e.side, e.plan.size(), e.extra_bays)).collect();
        assert!(sides.contains(&("south", IVec2::new(5, 1), 13)), "one row up to the road: {sides:?}");
        assert!(sides.iter().any(|(s, size, bays)| *s == "west" && size.y == 3 && *bays > 0));
        for e in &found {
            assert_eq!(e.bill, lot_bill(&e.plan, YardTier::Gravel));
            assert!(crate::construction::site_staging::grown_box((lo, hi), &e.plan).is_some(), "squares off the yard");
        }
        let none = yard_extensions((lo, hi), 0, YardTier::Gravel, |_| false);
        assert!(none.is_empty());
    }
}
