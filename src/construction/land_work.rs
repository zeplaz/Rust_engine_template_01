//! LAND-WORK - the player marks a box of land and a bulldozer or front loader works it (Ecology menu).
//!
//! 1. With [`BuildTool::LandWork`] armed, a drag sets the box ([`LandWorkGhost`], preview only). Page up and
//!    page down set how far a fill raises the ground.
//! 2. [`plan_land_work_system`] works out the earth to move on every free tile. Roads, rails, buildings,
//!    yards, ruins and water are left out.
//! 3. Letting go orders it: [`GroundJobRequest::OrderLand`]. The ground jobs own it from there; this module
//!    never changes the ground.
//!
//! Pointing at open work with a tool armed shows how far it is; Delete stops it.

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::build_tool_authority::{ActiveBuildTool, BuildTool};
use super::corridor_network::CorridorNetwork;
use super::dam_works::{DIG_RGBA, RAISE_RGBA};
use super::land_clearing::{box_tiles, drag_box};
use super::ruin::RuinBook;
use super::site_staging::{track_tiles, DepotYard, GroundHeights};
use super::visual_authority::ConstructionVisualRequests;
use super::way_in::ground_jobs::{
    land_order_problem, land_work_secs, GroundJobRequest, GroundJobStatus, GroundJobsFrame, LandTile, MachineWorkRates,
    LAND_MAX_TILES,
};
use crate::economy::logistics::orders::model::MachineKind;
use crate::economy::logistics::orders::{LogisticsOrdersSnapshotRes, OwnerId};
use crate::gui::front_controls::FrontMapCursor;
use crate::gui::hud::simulation_pointer_gate::PointerGateSet;
use crate::gui::UiRgba;
use crate::strategic::TileOccupationBook;
use crate::systems::water::{WaterTileProbe, WET_DEPTH_M};
use crate::terrain::ground_deform::GroundDeltaBook;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// Longest side of one box (tiles): a full box is one order ([`LAND_MAX_TILES`]).
pub const LAND_SIDE_TILES: i32 = LAND_MAX_TILES.isqrt() as i32;
/// Smaller changes (m) than this are left alone.
const LEAST_M: f32 = 0.1;
/// Height (m) a fill raises the ground by: first choice, step of the keys, limits.
const RAISE_M: (f32, f32, f32, f32) = (1.0, 0.5, 0.5, 5.0);
const PLAIN_RGBA: UiRgba = UiRgba { r: 200, g: 200, b: 200, a: 50 };

/// What a machine of the Ecology menu does with the marked land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandTool {
    DozerLevel,
    DozerRubble,
    DozerCraters,
    LoaderRubble,
    LoaderFill,
}

impl LandTool {
    pub const ALL: [Self; 5] =
        [Self::DozerLevel, Self::DozerRubble, Self::DozerCraters, Self::LoaderRubble, Self::LoaderFill];

    #[must_use]
    pub const fn machine(self) -> MachineKind {
        match self {
            Self::DozerLevel | Self::DozerRubble | Self::DozerCraters => MachineKind::Dozer,
            Self::LoaderRubble | Self::LoaderFill => MachineKind::Loader,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::DozerLevel => "Level ground",
            Self::DozerRubble => "Clear rubble",
            Self::DozerCraters => "Fill craters",
            Self::LoaderRubble => "Move loose rubble",
            Self::LoaderFill => "Raise ground",
        }
    }

    #[must_use]
    pub const fn caption(self) -> &'static str {
        match self {
            Self::DozerLevel => "drag a box; high ground fills the low",
            Self::DozerRubble => "drag a box; pushes heaps off the land",
            Self::DozerCraters => "drag a box; fills holes back to the old ground",
            Self::LoaderRubble => "drag a box; faster on the road, slower at the heap",
            Self::LoaderFill => "drag a box; PgUp / PgDn set the height",
        }
    }
}

/// What the planner reads about one free tile (m).
#[derive(Clone, Copy, Debug)]
pub struct LandGround {
    pub height_m: f32,
    /// Loose heap (> 0) or hole (< 0) on it.
    pub debris_m: f32,
}

/// Earth to move on the free tiles of a box.
#[must_use]
pub fn plan_land_work(tool: LandTool, free: &[(IVec2, LandGround)], raise_m: f32) -> Vec<LandTile> {
    let level = free.iter().map(|(_, g)| g.height_m).sum::<f32>() / free.len().max(1) as f32;
    free.iter()
        .map(|(t, g)| {
            let heap = g.debris_m.max(0.0);
            let (rubble_m, cut_m, fill_m) = match tool {
                LandTool::DozerLevel => {
                    let down = (g.height_m - level).max(0.0);
                    (heap.min(down), down - heap.min(down), (level - g.height_m).max(0.0))
                }
                LandTool::DozerRubble | LandTool::LoaderRubble => (heap, 0.0, 0.0),
                LandTool::DozerCraters => (0.0, 0.0, (-g.debris_m).max(0.0)),
                LandTool::LoaderFill => (0.0, 0.0, raise_m),
            };
            LandTile { tile: t.to_array(), rubble_m, cut_m, fill_m }
        })
        .filter(|t| t.rubble_m + t.cut_m + t.fill_m >= LEAST_M)
        .collect()
}

/// Open work under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandJobSeen {
    pub job: u32,
    pub progress_01: f32,
    pub by_hand: bool,
}

/// The box being dragged (preview only) and what working it takes.
#[derive(Resource, Clone, Debug)]
pub struct LandWorkGhost {
    /// Corner tiles, inclusive.
    pub area: Option<(IVec2, IVec2)>,
    pub raise_m: f32,
    pub tiles: Vec<LandTile>,
    /// Tiles of the box that something stands on or that lie under water.
    pub taken: usize,
    /// Why this cannot be ordered.
    pub problem: Option<String>,
    /// Time (sim s) with the machine and with a hand crew.
    pub secs: (f32, f32),
    pub has_machine: bool,
    pub seen: Option<LandJobSeen>,
    /// Why the last order was turned down.
    pub refused: Option<String>,
    anchor: Option<IVec2>,
    /// The box was let go: order it once it is planned.
    let_go: bool,
    /// What `tiles` was planned for.
    planned: Option<(LandTool, (IVec2, IVec2), f32)>,
}

impl Default for LandWorkGhost {
    fn default() -> Self {
        Self {
            area: None,
            raise_m: RAISE_M.0,
            tiles: Vec::new(),
            taken: 0,
            problem: None,
            secs: (0.0, 0.0),
            has_machine: false,
            seen: None,
            refused: None,
            anchor: None,
            let_go: false,
            planned: None,
        }
    }
}

impl LandWorkGhost {
    /// Earth (m3) dug (rubble included) and filled.
    #[must_use]
    pub fn earth_m3(&self) -> (f32, f32) {
        let tile_m2 = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;
        self.tiles.iter().fold((0.0, 0.0), |(dug, fill), t| {
            (dug + (t.rubble_m + t.cut_m) * tile_m2, fill + t.fill_m * tile_m2)
        })
    }

    #[must_use]
    pub fn dragging(&self) -> bool {
        self.anchor.is_some()
    }

    fn drop_box(&mut self) {
        *self = Self { raise_m: self.raise_m, has_machine: self.has_machine, ..Self::default() };
    }
}

const fn armed(tool: &ActiveBuildTool) -> Option<LandTool> {
    match tool.tool {
        BuildTool::LandWork(t) => Some(t),
        _ => None,
    }
}

/// Drag a box: press sets the corner, release orders the work. Right button drops the drag.
pub fn land_work_input_system(
    tool: Res<ActiveBuildTool>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cursor: Res<FrontMapCursor>,
    mut ghost: ResMut<LandWorkGhost>,
) {
    let Some(land) = armed(&tool) else {
        if ghost.area.is_some() || ghost.seen.is_some() {
            ghost.drop_box();
        }
        return;
    };
    if buttons.just_pressed(MouseButton::Right) {
        ghost.drop_box();
        return;
    }
    if land == LandTool::LoaderFill {
        let steps = i32::from(keys.just_pressed(KeyCode::PageUp)) - i32::from(keys.just_pressed(KeyCode::PageDown));
        if steps != 0 {
            ghost.raise_m = (ghost.raise_m + steps as f32 * RAISE_M.1).clamp(RAISE_M.2, RAISE_M.3);
        }
    }
    let ghost = &mut *ghost;
    if let Some(area) = drag_box(LAND_SIDE_TILES, &mut ghost.anchor, &mut ghost.area, &buttons, &cursor) {
        ghost.area = Some(area);
        ghost.let_go = true;
    }
}

/// What stands on the land.
#[derive(SystemParam)]
pub struct TakenLand<'w, 's> {
    occupation: Option<Res<'w, TileOccupationBook>>,
    yards: Query<'w, 's, &'static DepotYard>,
    ruins: Option<Res<'w, RuinBook>>,
    network: Option<Res<'w, CorridorNetwork>>,
}

impl TakenLand<'_, '_> {
    /// Tiles under roads and rails.
    fn tracks(&self) -> HashSet<IVec2> {
        let centre = |t: crate::strategic::BuildSiteTile| Vec2::new(t.x as f32 + 0.5, t.z as f32 + 0.5);
        let segments = self.network.iter().flat_map(|n| &n.segments);
        segments.flat_map(|s| s.spans()).flat_map(|(a, b)| track_tiles(centre(a), centre(b))).collect()
    }

    fn at(&self, t: IVec2) -> bool {
        self.occupation.as_ref().is_some_and(|o| o.weight_at(t) > 0.0)
            || self.ruins.as_ref().is_some_and(|r| r.tiles.contains_key(&t))
            || self.yards.iter().any(|y| t.cmpge(y.lo.as_ivec2()).all() && t.cmplt(y.hi.as_ivec2()).all())
    }
}

/// Plans the box, and orders it once the player has let go.
pub fn plan_land_work_system(
    tool: Res<ActiveBuildTool>,
    mut ghost: ResMut<LandWorkGhost>,
    heights: GroundHeights,
    deltas: Option<Res<GroundDeltaBook>>,
    water: WaterTileProbe,
    land: TakenLand,
    rates: Res<MachineWorkRates>,
    mut orders: MessageWriter<GroundJobRequest>,
) {
    let (Some(tool), Some(area)) = (armed(&tool), ghost.area) else {
        return;
    };
    let question = Some((tool, area, ghost.raise_m));
    if ghost.planned != question || ghost.let_go {
        ghost.planned = question;
        let tracks = land.tracks();
        let all: Vec<(IVec2, f32)> = box_tiles(area).filter_map(|t| Some((t, heights.at(t)?))).collect();
        let free: Vec<(IVec2, LandGround)> = all
            .iter()
            .filter(|(t, _)| !tracks.contains(t) && !land.at(*t) && water.depth_m(*t) < WET_DEPTH_M)
            .map(|&(t, height_m)| {
                let debris_m = deltas.as_deref().map_or(0.0, |b| b.debris_at(t.x, t.y));
                (t, LandGround { height_m, debris_m })
            })
            .collect();
        ghost.taken = all.len() - free.len();
        ghost.tiles = plan_land_work(tool, &free, ghost.raise_m);
        ghost.problem = land_order_problem(&ghost.tiles, heights.size()).map(|p| p.label().to_string());
        ghost.secs = (
            land_work_secs(&ghost.tiles, Some(tool.machine()), &rates),
            land_work_secs(&ghost.tiles, None, &rates),
        );
    }
    if ghost.let_go {
        if ghost.problem.is_none() && !ghost.tiles.is_empty() {
            let tiles = ghost.tiles.clone();
            orders.write(GroundJobRequest::OrderLand { owner: OwnerId::PLAYER, kind: tool.machine(), tiles });
        }
        ghost.drop_box();
    }
}

/// Whether the player owns the machine, why the last order was refused, and the open work under the pointer; Delete stops that.
pub fn watch_land_work_system(
    tool: Res<ActiveBuildTool>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    frame: Res<GroundJobsFrame>,
    cursor: Res<FrontMapCursor>,
    keys: Res<ButtonInput<KeyCode>>,
    mut ghost: ResMut<LandWorkGhost>,
    mut orders: MessageWriter<GroundJobRequest>,
) {
    let Some(tool) = armed(&tool) else { return };
    let has = snapshot.is_some_and(|s| {
        s.0.machines.iter().any(|m| m.owner == OwnerId::PLAYER && m.kind == tool.machine())
    });
    let tile = cursor.xy.filter(|_| cursor.free && !ghost.dragging()).map(|xy| xy.floor().as_ivec2().to_array());
    let seen = tile.and_then(|t| {
        let mine = frame.jobs.iter().filter(|j| j.owner == OwnerId::PLAYER);
        mine.filter(|j| j.way.contains(&t)).find_map(|j| {
            let by_hand = matches!(j.status, GroundJobStatus::Working { by_hand: true });
            Some(LandJobSeen { job: j.land?, progress_01: j.progress_01, by_hand })
        })
    });
    let refused = frame.refused.get(&OwnerId::PLAYER).map(|r| r.problem.label().to_string());
    if ghost.has_machine != has || ghost.seen != seen || ghost.refused != refused {
        (ghost.has_machine, ghost.seen, ghost.refused) = (has, seen, refused);
    }
    if let Some(seen) = seen.filter(|_| keys.just_pressed(KeyCode::Delete)) {
        orders.write(GroundJobRequest::CancelLand { job: seen.job });
    }
}

/// Marks the box, the earth to move in it, and the land of open work.
pub fn sync_land_work_visual_requests(
    ghost: Res<LandWorkGhost>,
    frame: Res<GroundJobsFrame>,
    mut requests: ResMut<ConstructionVisualRequests>,
) {
    let worked: HashSet<[i32; 2]> = ghost.tiles.iter().map(|t| t.tile).collect();
    for tile in ghost.area.into_iter().flat_map(box_tiles).filter(|t| !worked.contains(&t.to_array())) {
        requests.mark(tile, 1.0, PLAIN_RGBA);
    }
    for t in ghost.tiles.iter().filter(|_| ghost.area.is_some()) {
        let change = t.fill_m - t.cut_m - t.rubble_m;
        let colour = if change > 0.0 { RAISE_RGBA } else { DIG_RGBA };
        requests.mark(IVec2::from_array(t.tile), 0.4 + 0.6 * (change.abs() / 4.0).min(1.0), colour);
    }
    for job in frame.jobs.iter().filter(|j| j.land.is_some()) {
        for tile in &job.way {
            requests.mark(IVec2::from_array(*tile), 0.35, RAISE_RGBA);
        }
    }
}

/// The land tools of the Ecology menu.
pub struct LandWorkPlugin;

impl Plugin for LandWorkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LandWorkGhost>()
            .add_message::<GroundJobRequest>()
            .add_systems(
                Update,
                (land_work_input_system, watch_land_work_system, plan_land_work_system)
                    .chain()
                    .after(PointerGateSet::Publish)
                    .run_if(super::in_simulation_or_editor),
            )
            .add_systems(
                Update,
                sync_land_work_visual_requests
                    .after(plan_land_work_system)
                    .after(super::place_feedback::sync_place_feedback_visual_requests)
                    .before(super::footprint_tile_instances::push_footprint_tile_instances)
                    .run_if(super::in_simulation_or_editor),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope(debris: impl Fn(i32) -> f32) -> Vec<(IVec2, LandGround)> {
        (0..8)
            .map(|x| (IVec2::new(x, 3), LandGround { height_m: 100.0 + x as f32 * 0.5, debris_m: debris(x) }))
            .collect()
    }

    #[test]
    fn levelling_fills_the_low_side_with_what_the_high_side_gives() {
        let land = slope(|x| if x == 7 { 1.0 } else { 0.0 });
        let plan = plan_land_work(LandTool::DozerLevel, &land, 0.0);
        let dug: f32 = plan.iter().map(|t| t.cut_m + t.rubble_m).sum();
        let fill: f32 = plan.iter().map(|t| t.fill_m).sum();
        assert!(dug > 1.0 && (dug - fill).abs() < 1e-3, "dug {dug} fill {fill}");
        let heap = plan.iter().find(|t| t.tile == [7, 3]).unwrap();
        assert!((heap.rubble_m - 1.0).abs() < 1e-4, "the heap goes first: {heap:?}");
        for (t, g) in &land {
            let c = plan.iter().find(|p| p.tile == t.to_array()).map_or(0.0, |p| p.fill_m - p.cut_m - p.rubble_m);
            assert!((g.height_m + c - 101.75).abs() <= LEAST_M, "{t}: {}", g.height_m + c);
        }
    }

    #[test]
    fn rubble_and_crater_tools_touch_only_damage() {
        let land = slope(|x| [0.0, 2.0, -1.5, 0.05][x as usize % 4]);
        for (tool, at) in [(LandTool::DozerRubble, 1), (LandTool::LoaderRubble, 1), (LandTool::DozerCraters, 2)] {
            let plan = plan_land_work(tool, &land, 3.0);
            assert_eq!(plan.iter().map(|t| t.tile[0]).collect::<Vec<_>>(), [at, at + 4], "{tool:?}");
            assert!(plan.iter().all(|t| t.cut_m == 0.0), "natural ground stays");
        }
        assert!(plan_land_work(LandTool::DozerRubble, &slope(|_| 0.0), 1.0).is_empty());
    }

    #[test]
    fn a_fill_raises_every_tile_by_the_height_set() {
        let plan = plan_land_work(LandTool::LoaderFill, &slope(|_| 0.0), 1.5);
        assert!(plan.len() == 8 && plan.iter().all(|t| t.fill_m == 1.5));
    }
}
