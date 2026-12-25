//! A dam where the player asks for one: the plan under the build ghost, and the earthworks it orders.
//!
//! 1. While a dam is being placed, [`plan_dam_under_ghost_system`] works out [`plan_dam_site`] for the ghost's
//!    tiles away from the main thread. [`DamPlanView`] holds the result; nothing in the world changes.
//! 2. The map shows the land that would flood, the banks to raise and the river bed to dig out
//!    ([`sync_dam_works_visual_requests`]), the placement report says it in words, and refuses a place that
//!    cannot hold water. The player moves, turns or stretches the ghost, or sets the water level.
//! 3. The committed dam gets the plan as [`DamWorks`]. Crews move the earth in sim time
//!    ([`dig_dam_works_system`]), tile after tile outward from the dam. Terrain applies it
//!    ([`GroundDeformOp::Grade`]).
//! 4. The dam holds water once its earthworks are done ([`DamWorks::done`]).
//!
//! Dams that are not placed with the ghost (scenarios, the AI) have no plan and stand on the ground as it is.

#[path = "dam_tour_tmp.rs"]
mod dam_tour_tmp; // DBG-TOUR

use std::collections::{HashSet, VecDeque};

use bevy::prelude::*;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use serde::{Deserialize, Serialize};

use super::build_interaction::placement_snapshot_for_building;
use super::build_state::{BuildGhostState, BuildPlacementPreview};
use super::build_tool_authority::ActiveBuildTool;
use super::building_definitions::BuildingDefinitionRegistry;
use super::dam_barrier::{default_crest_m_for_kind, dam_kind_from_catalog_id, DamBody};
use super::dam_site_plan::{plan_dam_site, DamSitePlan, DamSiteProblem, DamWish, PoolLimit, REACH_TILES};
use super::preview_commit_guard::{placement_tiles, site_bounds};
use super::site_staging::GroundHeights;
use super::visual_authority::{ConstructionVisualRequests, FootprintTileColorKind, FootprintTileRequest};
use crate::gui::{in_simulation_or_editor, UiRgba};
use crate::strategic::{SiteFootprint, SitePlacementValidation, TileOccupationBook};
use crate::systems::sim_control::SimStepClock;
use crate::systems::water::{WaterTileProbe, WET_DEPTH_M};
use crate::terrain::ground_deform::{GroundDeformOp, GroundDeformQueue};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

const TILE_AREA_M2: f32 = TILE_METRES_GAMEPLAY * TILE_METRES_GAMEPLAY;
/// Earth (m3) the crews of one dam move in a second of sim time.
const EARTH_M3_PER_S: f32 = 120.0;
/// The ground changes in steps of this height (m), so that a bank grows instead of popping up.
const LIFT_M: f32 = 1.0;
/// Change (m) of the asked water level for each key press.
const LEVEL_KEY_M: f32 = 1.0;
/// Finished plans kept until the dam they belong to is committed.
const PLANS_KEPT: usize = 6;

const FLOOD_RGBA: UiRgba = UiRgba { r: 60, g: 130, b: 230, a: 130 };
const RAISE_RGBA: UiRgba = UiRgba { r: 226, g: 160, b: 60, a: 190 };
const DIG_RGBA: UiRgba = UiRgba { r: 190, g: 80, b: 60, a: 190 };

type PlanResult = Result<DamSitePlan, DamSiteProblem>;

/// What a plan is asked for.
#[derive(Clone, Debug, Default, PartialEq)]
struct DamQuestion {
    tiles: Vec<IVec2>,
    tallest_m: f32,
    wish: DamWish,
}

/// The plan for the dam under the build ghost (preview only).
#[derive(Resource, Default)]
pub struct DamPlanView {
    /// The dam being placed; `None` while the ghost is no dam.
    question: Option<DamQuestion>,
    /// The latest finished plan and what it was asked for.
    answer: Option<(DamQuestion, PlanResult)>,
    /// Good plans for tiles of dams that may be committed soon.
    recent: VecDeque<(Vec<IVec2>, DamSitePlan)>,
    running: Option<(DamQuestion, Task<PlanResult>)>,
}

impl DamPlanView {
    /// The latest plan while a dam is being placed; it may trail the ghost by a moment.
    #[must_use]
    pub fn shown(&self) -> Option<&PlanResult> {
        self.question.as_ref()?;
        self.answer.as_ref().map(|a| &a.1)
    }

    /// The plan for exactly the dam under the ghost.
    fn current(&self) -> Option<&PlanResult> {
        self.answer.as_ref().filter(|a| Some(&a.0) == self.question.as_ref()).map(|a| &a.1)
    }

    fn finish(&mut self, question: DamQuestion, plan: PlanResult) {
        if let Ok(plan) = &plan {
            self.recent.retain(|r| r.0 != question.tiles);
            self.recent.push_back((question.tiles.clone(), plan.clone()));
            if self.recent.len() > PLANS_KEPT {
                self.recent.pop_front();
            }
        }
        self.answer = Some((question, plan));
    }
}

/// Ground and water around a dam site, copied so a plan can be worked out beside the game.
struct SiteSurvey {
    lo: IVec2,
    side: IVec2,
    ground: Vec<Option<f32>>,
    water: Vec<Option<f32>>,
}

impl SiteSurvey {
    fn take(
        tiles: &[IVec2],
        ground: impl Fn(IVec2) -> Option<f32>,
        water: impl Fn(IVec2) -> Option<f32>,
    ) -> Option<Self> {
        let first = *tiles.first()?;
        let (lo, hi) = tiles.iter().fold((first, first), |(lo, hi), t| (lo.min(*t), hi.max(*t)));
        let (lo, hi) = (lo - IVec2::splat(REACH_TILES + 1), hi + IVec2::splat(REACH_TILES + 1));
        let all = || (lo.y..=hi.y).flat_map(move |y| (lo.x..=hi.x).map(move |x| IVec2::new(x, y)));
        Some(Self { lo, side: hi - lo + IVec2::ONE, ground: all().map(ground).collect(), water: all().map(water).collect() })
    }

    fn read(&self, layer: &[Option<f32>], t: IVec2) -> Option<f32> {
        let at = t - self.lo;
        let inside = at.min_element() >= 0 && at.x < self.side.x && at.y < self.side.y;
        inside.then(|| layer[(at.y * self.side.x + at.x) as usize])?
    }

    fn plan(&self, question: &DamQuestion) -> PlanResult {
        plan_dam_site(
            &question.tiles,
            question.tallest_m,
            question.wish,
            |t| self.read(&self.ground, t),
            |t| self.read(&self.water, t),
        )
    }
}

/// The dam under the build ghost: its tiles and how tall its kind can be.
fn dam_under_ghost(
    tool: &ActiveBuildTool,
    registry: &BuildingDefinitionRegistry,
    ghost: &BuildGhostState,
) -> Option<(Vec<IVec2>, f32)> {
    let origin = ghost.origin?;
    let id = tool.building_intent.as_ref()?.catalog_id.as_deref()?;
    let def = registry.get(id)?;
    let kind = dam_kind_from_catalog_id(Some(def.dam_kind.as_deref()?));
    let snapshot = placement_snapshot_for_building(tool, registry, ghost, origin);
    let mut tiles =
        placement_tiles(origin, site_bounds(ghost.footprint, ghost.rotation_quarter_turns), snapshot.as_ref());
    tiles.sort_by_key(|t| (t.y, t.x));
    Some((tiles, def.crest_m.unwrap_or_else(|| default_crest_m_for_kind(kind))))
}

/// Work out the plan for the dam under the ghost whenever it moves, turns or gets another level.
pub fn plan_dam_under_ghost_system(
    tool: Res<ActiveBuildTool>,
    registry: Res<BuildingDefinitionRegistry>,
    ghost: Res<BuildGhostState>,
    ground: GroundHeights,
    water: WaterTileProbe,
    mut view: ResMut<DamPlanView>,
) {
    let next = dam_under_ghost(&tool, &registry, &ghost).map(|(tiles, tallest_m)| DamQuestion {
        tiles,
        tallest_m,
        // The asked level stays while the player shifts the dam about.
        wish: view.question.as_ref().map(|q| q.wish).unwrap_or_default(),
    });
    if view.question != next {
        view.question = next;
    }
    if let Some((question, mut task)) = view.bypass_change_detection().running.take() {
        match check_ready(&mut task) {
            Some(plan) => view.finish(question, plan),
            None => view.bypass_change_detection().running = Some((question, task)),
        }
    }
    if view.running.is_some() || view.current().is_some() || !ground.live() || !water.ready() {
        return;
    }
    let Some(question) = view.question.clone() else { return };
    // A river is a river where it runs shallow, too: no bank may close it.
    let wet = |t: IVec2| {
        (water.channel_depth_m(t) >= WET_DEPTH_M)
            .then(|| water.surface_m(t).or_else(|| Some(ground.at(t)? + water.depth_m(t))))?
    };
    let Some(survey) = SiteSurvey::take(&question.tiles, |t| ground.at(t), wet) else { return };
    let asked = question.clone();
    let task = AsyncComputeTaskPool::get().spawn(async move { survey.plan(&asked) });
    view.running = Some((question, task));
}

/// Page up and page down set the water level of the dam being placed; Home gives it back to the plan.
pub fn set_dam_level_input_system(keys: Res<ButtonInput<KeyCode>>, mut view: ResMut<DamPlanView>) {
    let up = f32::from(u8::from(keys.just_pressed(KeyCode::PageUp)));
    let down = f32::from(u8::from(keys.just_pressed(KeyCode::PageDown)));
    let reset = keys.just_pressed(KeyCode::Home);
    if view.question.is_none() || (up == down && !reset) {
        return;
    }
    let Some(Ok(plan)) = view.shown() else { return };
    let (bed, most) = (plan.bed_m, plan.highest_pool_m);
    let from = view.question.as_ref().and_then(|q| q.wish.rise_m).unwrap_or(plan.pool_m - bed);
    let least = plan.river_m - bed;
    let rise = (from + (up - down) * LEVEL_KEY_M).clamp(least, (most - bed).max(least));
    if let Some(question) = &mut view.question {
        question.wish.rise_m = (!reset).then_some(rise);
    }
}

fn problem_text(problem: DamSiteProblem) -> &'static str {
    match problem {
        DamSiteProblem::NoFall => "the river does not fall here, so a dam holds nothing back",
        DamSiteProblem::NotAcross => "the dam must cross the river: turn it, move it or make it longer",
        DamSiteProblem::TooFlat => "the land is too low to hold a reservoir here",
        DamSiteProblem::TooSteep => "the river drops more here than this dam is tall",
    }
}

/// The plan in one line.
#[must_use]
pub fn plan_text(plan: &DamSitePlan) -> String {
    let (fill, cut) = plan.earth_m3();
    let limit = match plan.limit {
        PoolLimit::Dam => "as tall as this dam gets",
        PoolLimit::Banks => "as high as the land allows",
    };
    let hectares = plan.flooded.len() as f32 * TILE_AREA_M2 / 10_000.0;
    format!(
        "water {:.0} m above the river (up to {:.0} m, {limit}), floods {hectares:.1} ha; raise {fill:.0} m3 of banks, \
         dig {cut:.0} m3; PgUp / PgDn set the level",
        plan.pool_m - plan.river_m,
        plan.highest_pool_m - plan.river_m,
    )
}

/// Put the plan into the placement report. `built` = something stands on the tile, `road` = a road runs over it.
fn report_plan(
    report: &mut SitePlacementValidation,
    plan: Option<&PlanResult>,
    built: impl Fn(IVec2) -> bool,
    road: impl Fn(IVec2) -> bool,
) {
    let mut refuse = |why: &str| {
        report.valid = false;
        report.allows_commit = false;
        if !report.errors.iter().any(|e| e == why) {
            report.errors.push(why.to_string());
        }
    };
    match plan {
        None => refuse("still working out the reservoir"),
        Some(Err(problem)) => refuse(problem_text(*problem)),
        Some(Ok(plan)) => {
            if plan.works.iter().any(|w| built(w.0)) {
                refuse("its earth banks would bury a building: move the dam or lower the water");
            }
            let houses = plan.flooded.iter().filter(|f| built(f.0)).count();
            let roads = plan.flooded.iter().filter(|f| !built(f.0) && road(f.0)).count();
            let mut say = |line: String| {
                if !report.warnings.contains(&line) {
                    report.warnings.insert(0, line);
                }
            };
            say(plan_text(plan));
            let lost: Vec<String> = [(houses, "buildings"), (roads, "roads")]
                .into_iter()
                .filter(|(tiles, _)| *tiles > 0)
                .map(|(tiles, what)| format!("{what} on {tiles} tile{}", if tiles == 1 { "" } else { "s" }))
                .collect();
            if !lost.is_empty() {
                say(format!("the reservoir floods {}: move them or lower the water", lost.join(" and ")));
            }
        }
    }
}

/// Plans the dam under the ghost and writes its figures into the placement report. Readers of the report run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DamPlanSet;

/// Say what the dam takes, and refuse places that cannot hold water.
pub fn report_dam_plan_system(
    view: Res<DamPlanView>,
    occupation: Option<Res<TileOccupationBook>>,
    network: Option<Res<super::corridor_network::CorridorNetwork>>,
    mut roads: Local<HashSet<IVec2>>,
    mut preview: ResMut<BuildPlacementPreview>,
) {
    if view.question.is_some() {
        if let Some(network) = network.as_ref().filter(|n| n.is_changed() || roads.is_empty()) {
            *roads = super::site_staging::road_tiles(network);
        }
        let built = |t: IVec2| occupation.as_ref().is_some_and(|o| o.weight_at(t) > 0.0);
        report_plan(&mut preview.report, view.current(), built, |t| roads.contains(&t));
    }
}

/// Earthworks a dam was ordered with. Stays with the dam: it also keeps the crest it was planned for.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DamWorks {
    /// Height (m) of the dam above the river bed.
    pub crest_m: f32,
    /// Change of ground (m) still to be made; crews work on the last entry.
    pub left: Vec<(IVec2, f32)>,
    /// Earth (m3) of the whole order.
    pub total_m3: f32,
    /// Earth (m3) moved but not yet part of the ground.
    pub moved_m3: f32,
}

impl DamWorks {
    #[must_use]
    pub fn new(plan: &DamSitePlan, tiles: &[IVec2]) -> Self {
        let mut left = plan.works.clone();
        let away = |t: IVec2| tiles.iter().map(|d| d.distance_squared(t)).min().unwrap_or(0);
        left.sort_by_key(|(t, _)| std::cmp::Reverse((away(*t), t.y, t.x)));
        let (fill, cut) = plan.earth_m3();
        Self { crest_m: plan.crest_m(), left, total_m3: fill + cut, moved_m3: 0.0 }
    }

    #[must_use]
    pub fn done(&self) -> bool {
        self.left.is_empty()
    }

    /// Share of the earth that is in place.
    #[must_use]
    pub fn progress_01(&self) -> f32 {
        let left: f32 = self.left.iter().map(|w| w.1.abs() * TILE_AREA_M2).sum();
        if self.total_m3 <= 0.0 { 1.0 } else { (1.0 - left / self.total_m3).clamp(0.0, 1.0) }
    }

    /// Move earth for `secs`; returns the height changes (m) that are finished.
    fn work(&mut self, secs: f32) -> Vec<(IVec2, f32)> {
        let mut cells: Vec<(IVec2, f32)> = Vec::new();
        self.moved_m3 += secs * EARTH_M3_PER_S;
        while let Some((tile, left)) = self.left.last_mut() {
            let lift = left.clamp(-LIFT_M, LIFT_M);
            let earth = lift.abs() * TILE_AREA_M2;
            if self.moved_m3 < earth {
                return cells;
            }
            self.moved_m3 -= earth;
            *left -= lift;
            match cells.last_mut().filter(|c| c.0 == *tile) {
                Some(cell) => cell.1 += lift,
                None => cells.push((*tile, lift)),
            }
            if left.abs() < 1e-3 {
                self.left.pop();
            }
        }
        self.moved_m3 = 0.0;
        cells
    }
}

/// A dam committed from the ghost takes over the plan the player saw.
pub fn order_dam_works_system(
    mut commands: Commands,
    mut view: ResMut<DamPlanView>,
    dams: Query<(Entity, &SiteFootprint), (Added<DamBody>, Without<DamWorks>)>,
) {
    for (dam, footprint) in &dams {
        let mut tiles = footprint.tiles.clone();
        tiles.sort_by_key(|t| (t.y, t.x));
        let Some(at) = view.recent.iter().position(|r| r.0 == tiles) else { continue };
        let Some((tiles, plan)) = view.recent.remove(at) else { continue };
        info!(target: "construction::dam", tiles = plan.works.len(), crest_m = plan.crest_m(), "dam earthworks ordered");
        commands.entity(dam).try_insert(DamWorks::new(&plan, &tiles));
    }
}

/// The dam is as tall as its plan says, also after a load.
pub fn set_planned_dam_crest_system(
    mut dams: Query<(&DamWorks, &mut DamBody), Or<(Added<DamWorks>, Added<DamBody>)>>,
) {
    for (works, mut body) in &mut dams {
        if works.crest_m > 0.0 && body.crest_m != works.crest_m {
            body.crest_m = works.crest_m;
            // A wall of another height was put up before the plan was known.
            body.barrier_installed = false;
        }
    }
}

/// Crews move earth in sim time.
pub fn dig_dam_works_system(
    clock: Option<Res<SimStepClock>>,
    mut dams: Query<&mut DamWorks>,
    mut ground: ResMut<GroundDeformQueue>,
) {
    let Some(secs) = clock.map(|c| c.due as f32 * c.step_secs()).filter(|s| *s > 0.0) else { return };
    for mut works in &mut dams {
        if works.done() {
            continue;
        }
        let cells = works.work(secs);
        if !cells.is_empty() {
            ground.push(GroundDeformOp::Grade { cells });
        }
    }
}

/// Marks the land that would flood and the earth to move, for the dam being placed and for open works.
pub fn sync_dam_works_visual_requests(
    view: Res<DamPlanView>,
    dams: Query<&DamWorks>,
    mut requests: ResMut<ConstructionVisualRequests>,
) {
    let mut mark = |tile: IVec2, weight: f32, colour: UiRgba| {
        requests.footprint_tiles.push(FootprintTileRequest {
            tile,
            color_kind: FootprintTileColorKind::Valid,
            weight,
            fill_override: Some(UiRgba { a: (f32::from(colour.a) * weight) as u8, ..colour }),
        });
    };
    let work = |change: f32| if change > 0.0 { RAISE_RGBA } else { DIG_RGBA };
    if let Some(Ok(plan)) = view.shown() {
        for (tile, depth) in &plan.flooded {
            // Deeper water is drawn stronger.
            mark(*tile, 0.45 + 0.55 * (depth / 12.0).clamp(0.0, 1.0), FLOOD_RGBA);
        }
        for (tile, change) in &plan.works {
            mark(*tile, 1.0, work(*change));
        }
    }
    for (tile, change) in dams.iter().flat_map(|d| &d.left) {
        mark(*tile, 0.6, work(*change));
    }
}

/// The dam plan under the ghost and the earthworks of committed dams.
pub struct DamWorksPlugin;

impl Plugin for DamWorksPlugin {
    fn build(&self, app: &mut App) {
        dam_tour_tmp::add(app); // DBG-TOUR
        app.init_resource::<DamPlanView>()
            .add_systems(
                Update,
                (set_dam_level_input_system, plan_dam_under_ghost_system, report_dam_plan_system)
                    .chain()
                    .in_set(DamPlanSet)
                    .after(super::build_interaction::build_apply_material_gates_system)
                    .before(super::staged_ghost_panel::stage_active_ghost_on_lmb_system)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                sync_dam_works_visual_requests
                    .after(super::place_feedback::sync_place_feedback_visual_requests)
                    .before(super::footprint_tile_instances::push_footprint_tile_instances)
                    .run_if(in_simulation_or_editor),
            )
            .add_systems(
                Update,
                (order_dam_works_system, set_planned_dam_crest_system, dig_dam_works_system)
                    .chain()
                    .after(super::dam_barrier::attach_dam_body_on_commit_system)
                    .before(super::dam_barrier::install_barrier_from_operational_dam_system)
                    .before(crate::terrain::ground_deform::GroundDeformSet::Drain)
                    .run_if(in_simulation_or_editor),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dam() -> Vec<IVec2> {
        (30..32).flat_map(|y| (14..26).map(move |x| IVec2::new(x, y))).collect()
    }

    /// A river along x = 20 that falls toward low y, between low banks.
    fn ground(t: IVec2) -> Option<f32> {
        let inside = t.min_element() >= 0 && t.max_element() < 120;
        inside.then(|| 100.0 + t.y as f32 * 0.4 + ((t.x - 20).abs() as f32 * 0.8).min(8.0))
    }

    fn water(t: IVec2) -> Option<f32> {
        ground(t).filter(|_| t.x == 20).map(|m| m + 1.0)
    }

    fn plan(rise_m: f32) -> DamSitePlan {
        let survey = SiteSurvey::take(&dam(), ground, water).unwrap();
        survey.plan(&DamQuestion { tiles: dam(), tallest_m: 45.0, wish: DamWish { rise_m: Some(rise_m) } }).unwrap()
    }

    #[test]
    fn crews_build_exactly_the_planned_ground() {
        let plan = plan(9.0);
        assert!(!plan.works.is_empty());
        let mut works = DamWorks::new(&plan, &dam());
        let need_s = works.total_m3 / EARTH_M3_PER_S;
        let mut made: std::collections::HashMap<IVec2, f32> = Default::default();
        let mut secs = 0.0;
        while !works.done() {
            assert!(secs < need_s * 1.1 + 10.0, "never finishes");
            for (t, m) in works.work(0.5) {
                *made.entry(t).or_default() += m;
            }
            secs += 0.5;
        }
        assert!(secs > need_s * 0.9, "{secs} s for {need_s} s of work");
        assert_eq!(made.len(), plan.works.len());
        assert!(plan.works.iter().all(|(t, m)| (made[t] - m).abs() < 0.01));
        assert_eq!(works.progress_01(), 1.0);
    }

    #[test]
    fn the_report_tells_the_plan_and_refuses_what_cannot_work() {
        let good: PlanResult = Ok(plan(9.0));
        let open = || SitePlacementValidation { valid: true, allows_commit: true, ..default() };
        let mut report = open();
        report_plan(&mut report, Some(&good), |_| false, |_| false);
        assert!(report.allows_commit && report.warnings[0].contains("floods"));
        let wet = good.as_ref().unwrap().flooded[0].0;
        let mut report = open();
        report_plan(&mut report, Some(&good), |_| false, |t| t == wet);
        assert!(report.allows_commit && report.warnings[0].contains("roads on 1 tile:"));
        let bank = good.as_ref().unwrap().works[0].0;
        let mut report = open();
        report_plan(&mut report, Some(&good), |t| t == bank, |_| false);
        assert!(!report.allows_commit);
        for plan in [None, Some(&Err(DamSiteProblem::TooFlat))] {
            let mut report = open();
            report_plan(&mut report, plan, |_| false, |_| false);
            assert!(!report.allows_commit && report.errors.len() == 1);
        }
    }

    #[test]
    fn a_dam_holds_water_only_once_its_banks_stand() {
        use crate::strategic::{ConstructionSite, SiteArchetype, SiteConstructionPhase};
        use crate::systems::water::{BarrierInstallRequest, SurfaceWaterField};
        let mut app = App::new();
        let mut field = SurfaceWaterField::default();
        field.wired = true;
        app.insert_resource(field)
            .init_resource::<BarrierInstallRequest>()
            .add_systems(Update, super::super::dam_barrier::install_barrier_from_operational_dam_system);
        let site = ConstructionSite {
            site_id: 1,
            archetype: SiteArchetype::Dam,
            phase: SiteConstructionPhase::Operational,
            owner: Entity::PLACEHOLDER,
            operational_readiness: 1.0,
        };
        let works = DamWorks::new(&plan(9.0), &dam());
        let body = DamBody { crest_m: works.crest_m, ..default() };
        let e = app.world_mut().spawn((site, SiteFootprint { tiles: dam(), layer: default() }, body, works)).id();
        app.update();
        assert!(app.world().resource::<BarrierInstallRequest>().pending.is_none(), "banks are open");
        app.world_mut().get_mut::<DamWorks>(e).unwrap().work(1.0e6);
        app.update();
        let request = app.world().resource::<BarrierInstallRequest>().pending.clone().expect("dam goes up");
        assert_eq!(request.crest_m, plan(9.0).crest_m());
    }

    #[test]
    fn a_committed_dam_takes_the_plan_the_player_saw() {
        let mut app = App::new();
        let mut view = DamPlanView::default();
        view.finish(DamQuestion { tiles: dam(), ..default() }, Ok(plan(9.0)));
        app.insert_resource(view)
            .add_systems(Update, (order_dam_works_system, set_planned_dam_crest_system).chain());
        let footprint = |tiles: Vec<IVec2>| SiteFootprint { tiles, layer: default() };
        let planned = app.world_mut().spawn((DamBody::default(), footprint(dam()))).id();
        let elsewhere: Vec<IVec2> = dam().iter().map(|t| *t + IVec2::Y * 20).collect();
        let other = app.world_mut().spawn((DamBody::default(), footprint(elsewhere))).id();
        app.update();
        let crest = plan(9.0).crest_m();
        assert_eq!(app.world().get::<DamWorks>(planned).unwrap().crest_m, crest);
        assert_eq!(app.world().get::<DamBody>(planned).unwrap().crest_m, crest);
        assert!(app.world().get::<DamWorks>(other).is_none());
        assert_eq!(app.world().get::<DamBody>(other).unwrap().crest_m, DamBody::default().crest_m);
    }
}
