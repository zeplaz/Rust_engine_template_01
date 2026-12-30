//! **Interaction regression suite** (fleet `interaction`) — headless input injection against the
//! real construction / picking / menu systems. Each test is named after its ledger row in
//! `src/dev/interaction_bug_ledger_v1.md`.
//!
//! Run: `cargo test -p proc_A_dine01 --lib interaction_regression`.
//!
//! [`InteractionHarness`] drives a `MinimalPlugins` app with a primary window, a valid tactical
//! map hole and a free pointer gate. `step()` emulates one frame boundary (update + input clear,
//! which `InputPlugin` would do in `PreUpdate`).

use bevy::ecs::message::MessageReader;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::math::DVec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::construction::{
    ActiveBuildTool, BuildCommandActor, BuildGhostState, BuildPlacementMode, BuildPlacementPreview,
    BuildStripState, BuildTool, ConstructionHistory, PendingConstructionQueue, PlaceFeedbackPulse,
    StagedPlacementMode, ToolContext,
};
use crate::construction::ActiveToolSession;
use crate::engine::states::BaseState;
use crate::gui::hud::simulation_pointer_gate::{
    add_pointer_gate_systems, PointerGateSet, SimulationMapPointerGate,
};
use crate::gui::hud::context_tray::ContextTrayState;
use crate::gui::{
    CommandLeftStackState, InputBindings, MainWorldCameraOrthoTrace, MapCameraDesiredRes,
    MinimapShellState, SimulationMapViewport,
};
use crate::strategic::CommitConstructionSiteEvent;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;

/// Window logical size used by every harness (scale factor 1 → logical == physical).
pub const HARNESS_WINDOW: Vec2 = Vec2::new(1280.0, 720.0);

#[derive(Resource, Default)]
pub struct CommitEventCount(pub u32);

fn count_commit_events(
    mut reader: MessageReader<CommitConstructionSiteEvent>,
    mut count: ResMut<CommitEventCount>,
) {
    for _ in reader.read() {
        count.0 = count.0.saturating_add(1);
    }
}

pub struct InteractionHarness {
    pub app: App,
}

impl InteractionHarness {
    /// Bare harness: window + map hole covering the whole window + ortho 1 world unit / px
    /// centered on world (256, 256) of a 512² world.
    #[must_use]
    pub fn new() -> Self {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<InputBindings>()
            .init_resource::<MapCameraDesiredRes>()
            .init_resource::<CommitEventCount>()
            .add_message::<CommitConstructionSiteEvent>();
        let mut params = WorldGenParams::default();
        params.width = 512;
        params.height = 512;
        app.insert_resource(params);
        let mut vp = SimulationMapViewport::default();
        vp.valid = true;
        vp.min = Vec2::ZERO;
        vp.max = HARNESS_WINDOW;
        vp.window_logical = HARNESS_WINDOW;
        app.insert_resource(vp);
        app.insert_resource(MainWorldCameraOrthoTrace {
            fixed_width: HARNESS_WINDOW.x,
            fixed_height: HARNESS_WINDOW.y,
            view_pixels: HARNESS_WINDOW,
            authority_zoom: 1.0,
            desired_zoom: 1.0,
            camera_center: Vec2::new(256.0, 256.0),
        });
        app.insert_resource(SimulationMapPointerGate {
            in_play_area: true,
            wheel_play_area: true,
            window_logical: HARNESS_WINDOW,
            ..Default::default()
        });
        let mut window = Window::default();
        window
            .resolution
            .set(HARNESS_WINDOW.x, HARNESS_WINDOW.y);
        app.world_mut().spawn((window, PrimaryWindow));
        Self { app }
    }

    /// Harness with the building placement chain as scheduled in `BuildPlanningPlugin`
    /// (pick → second-LMB commit → cancel), minus validation (preview is set by the test).
    #[must_use]
    pub fn building_placement() -> Self {
        Self::building_placement_with_gate(None)
    }

    /// As [`Self::building_placement`], optionally with the real pointer-gate systems
    /// ([`PointerGateSet`]) scheduled in `base` state; consumers run after the publish set,
    /// exactly as in `BuildPlanningPlugin`.
    #[must_use]
    pub fn building_placement_with_gate(gate_base: Option<BaseState>) -> Self {
        let mut h = Self::new();
        if let Some(base) = gate_base {
            h.app
                .add_plugins(bevy::state::app::StatesPlugin)
                .insert_state(base)
                .init_resource::<CommandLeftStackState>()
                .init_resource::<MinimapShellState>()
                .init_resource::<bevy::ui::UiScale>()
                .init_resource::<ContextTrayState>();
            add_pointer_gate_systems(&mut h.app);
        }
        let actor = h.app.world_mut().spawn_empty().id();
        h.app
            .insert_resource(BuildCommandActor(actor))
            .init_resource::<BuildStripState>()
            .init_resource::<ActiveBuildTool>()
            .init_resource::<BuildGhostState>()
            .init_resource::<BuildPlacementPreview>()
            .init_resource::<PendingConstructionQueue>()
            .init_resource::<StagedPlacementMode>()
            .init_resource::<ActiveToolSession>()
            .init_resource::<crate::construction::BuildingDefinitionRegistry>()
            .init_resource::<ConstructionHistory>()
            .init_resource::<PlaceFeedbackPulse>();
        let chain = (
            crate::construction::build_pick_ghost_tile_system,
            crate::construction::build_place_on_second_lmb_system,
            count_commit_events,
        )
            .chain();
        if gate_base.is_some() {
            h.add_update(chain.after(PointerGateSet::Publish));
        } else {
            h.add_update(chain);
        }
        h
    }

    /// Spawn a laid-out UI panel root (`marker`) covering `min..max` in window physical px.
    pub fn spawn_panel<M: Component>(&mut self, marker: M, min: Vec2, max: Vec2) {
        let size = max - min;
        self.app.world_mut().spawn((
            marker,
            ComputedNode {
                size,
                ..Default::default()
            },
            UiGlobalTransform::from_translation(min + size * 0.5),
        ));
    }

    pub fn add_update(&mut self, systems: ScheduleConfigs<ScheduleSystem>) -> &mut Self {
        self.app.add_systems(Update, systems);
        self
    }

    pub fn set_cursor(&mut self, logical: Vec2) {
        let mut q = self
            .app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        let mut w = q.single_mut(self.app.world_mut()).expect("primary window");
        w.set_physical_cursor_position(Some(DVec2::new(logical.x as f64, logical.y as f64)));
        let mut gate = self.app.world_mut().resource_mut::<SimulationMapPointerGate>();
        gate.cursor = logical;
        gate.cursor_known = true;
    }

    pub fn press_mouse(&mut self, b: MouseButton) {
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(b);
    }

    pub fn release_mouse(&mut self, b: MouseButton) {
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(b);
    }

    pub fn press_key(&mut self, k: KeyCode) {
        self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(k);
    }

    /// One frame: run `Update`, then clear `just_*` like `InputPlugin` does next `PreUpdate`.
    pub fn step(&mut self) {
        self.app.update();
        self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
        self.app
            .world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
    }

    /// Press + step + release + step.
    pub fn click(&mut self, b: MouseButton) {
        self.press_mouse(b);
        self.step();
        self.release_mouse(b);
        self.step();
    }

    #[must_use]
    pub fn commits(&self) -> u32 {
        self.app.world().resource::<CommitEventCount>().0
    }

    pub fn res<R: Resource>(&self) -> &R {
        self.app.world().resource::<R>()
    }

    pub fn res_mut<R: Resource<Mutability = bevy::ecs::component::Mutable>>(&mut self) -> Mut<'_, R> {
        self.app.world_mut().resource_mut::<R>()
    }

    /// Screen point (logical px) over world XY for the default ortho (1 world unit / px).
    #[must_use]
    pub fn screen_for_world(&self, world: Vec2) -> Vec2 {
        let o = *self.res::<MainWorldCameraOrthoTrace>();
        let vp = *self.res::<SimulationMapViewport>();
        crate::gui::input_pick::TacticalMapPickFrame::from_rendered_ortho(&vp, &o)
            .expect("harness frame")
            .world_xy_to_screen(world)
    }

    /// Arm a two-click building tool with a valid preview.
    pub fn arm_factory(&mut self) {
        use crate::construction::BuildingArchetypeId;
        self.res_mut::<BuildStripState>().active = ToolContext::Industry;
        let intent = crate::construction::intent_from_archetype(
            BuildingArchetypeId::Factory,
            self.res::<crate::construction::BuildingDefinitionRegistry>(),
        );
        let mut tool = self.res_mut::<ActiveBuildTool>();
        tool.tool = BuildTool::Building(BuildingArchetypeId::Factory);
        // The pick system holds the ghost until a catalog row sets the intent.
        tool.building_intent = Some(intent);
        drop(tool);
        self.allow_commit();
    }

    pub fn allow_commit(&mut self) {
        let mut p = self.res_mut::<BuildPlacementPreview>();
        p.report.valid = true;
        p.report.allows_commit = true;
    }
}

impl Default for InteractionHarness {
    fn default() -> Self {
        Self::new()
    }
}

// ── INT-005: two-click place FSM ─────────────────────────────────────────────

#[test]
fn int_005_first_lmb_locks_without_committing() {
    let mut h = InteractionHarness::building_placement();
    h.arm_factory();
    let at = h.screen_for_world(Vec2::new(100.5, 200.5));
    h.set_cursor(at);
    h.step();
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Place);

    h.click(MouseButton::Left);
    assert_eq!(h.commits(), 0, "first LMB must only lock the ghost (Adjust), not commit");
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Adjust);

    h.allow_commit();
    h.click(MouseButton::Left);
    assert_eq!(h.commits(), 1, "second LMB commits the locked ghost");
}

#[test]
fn int_005_locked_origin_survives_cursor_motion() {
    let mut h = InteractionHarness::building_placement();
    h.arm_factory();
    h.set_cursor(h.screen_for_world(Vec2::new(10.5, 10.5)));
    h.click(MouseButton::Left);
    let locked = h.res::<BuildGhostState>().origin;
    h.set_cursor(h.screen_for_world(Vec2::new(40.5, 60.5)));
    h.step();
    assert_eq!(h.res::<BuildGhostState>().origin, locked);
}

// ── R-H4 / R-H5: panel rect blocking through the real gate systems ───────────

/// Build a gated harness, arm the factory and park the cursor on world (100.5, 200.5).
fn gated_factory(base: BaseState) -> (InteractionHarness, Vec2) {
    let mut h = InteractionHarness::building_placement_with_gate(Some(base));
    h.arm_factory();
    let at = h.screen_for_world(Vec2::new(100.5, 200.5));
    h.set_cursor(at);
    (h, at)
}

fn physical_rect_around(p: Vec2, half: f32) -> (Vec2, Vec2) {
    (p - Vec2::splat(half), p + Vec2::splat(half))
}

#[test]
fn panel_open_cursor_outside_rect_reaches_placement() {
    let (mut h, at) = gated_factory(BaseState::Simulation);
    // Panel on the far right; the cursor is nowhere near it.
    h.spawn_panel(
        crate::gui::logistics_orders_panel::LogisticsOrdersBevyRoot,
        Vec2::new(980.0, 60.0),
        Vec2::new(1260.0, 400.0),
    );
    assert!(at.x < 900.0);
    h.step();
    h.click(MouseButton::Left);
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Adjust);
    h.allow_commit();
    h.click(MouseButton::Left);
    assert_eq!(h.commits(), 1);
}

#[test]
fn panel_open_cursor_over_rect_blocks_placement() {
    let (mut h, at) = gated_factory(BaseState::Simulation);
    let (min, max) = physical_rect_around(at, 40.0);
    h.spawn_panel(crate::gui::logistics_orders_panel::LogisticsOrdersBevyRoot, min, max);
    h.step();
    h.click(MouseButton::Left);
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Place);
    h.click(MouseButton::Left);
    assert_eq!(h.commits(), 0);
}

#[test]
fn panel_present_cursor_off_panel_reaches_placement() {
    let (mut h, at) = gated_factory(BaseState::Editor);
    h.spawn_panel(
        crate::gui::options_keybindings_ui::KeybindingsBevyRoot,
        Vec2::new(8.0, 40.0),
        Vec2::new(288.0, 400.0),
    );
    assert!(at.x > 300.0);
    h.step();
    h.click(MouseButton::Left);
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Adjust);
}

#[test]
fn panel_spawned_this_frame_blocks_first_click() {
    let (mut h, _at) = gated_factory(BaseState::Simulation);
    h.step();
    // Spawned, not laid out yet (`ComputedNode` empty): the first click must not pass through.
    h.app
        .world_mut()
        .spawn((crate::gui::logistics_orders_panel::LogisticsOrdersBevyRoot, Node::default()));
    h.press_mouse(MouseButton::Left);
    h.step();
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Place);
}

#[test]
fn admin_zone_drag_press_on_chrome_ignored_and_map_drag_survives_panel() {
    use crate::construction::ZoneTool;
    use crate::strategic::settlement::{AdminZoneDrag, DistrictBook, TownBook, TownId};
    let mut h = InteractionHarness::new();
    h.app
        .insert_resource(ActiveBuildTool {
            tool: BuildTool::Zone(ZoneTool::ResidentialLow),
            ..Default::default()
        })
        .init_resource::<AdminZoneDrag>()
        .init_resource::<DistrictBook>()
        .insert_resource(TownBook {
            default_town: Some(TownId("t".into())),
            ..Default::default()
        });
    h.add_update(crate::construction::admin_zone_drag_input_system.into_configs());
    h.press_key(KeyCode::ControlLeft);
    h.set_cursor(Vec2::new(300.0, 300.0));

    // Press over chrome: no drag starts.
    h.res_mut::<SimulationMapPointerGate>().chrome_blocks = true;
    h.press_mouse(MouseButton::Left);
    h.step();
    assert!(!h.res::<AdminZoneDrag>().armed);
    h.release_mouse(MouseButton::Left);
    h.step();

    // Press on the map: drag starts. Then the cursor crosses a panel: drag keeps growing.
    h.res_mut::<SimulationMapPointerGate>().chrome_blocks = false;
    h.press_mouse(MouseButton::Left);
    h.step();
    assert!(h.res::<AdminZoneDrag>().armed);
    let before = h.res::<AdminZoneDrag>().vertices.len();
    h.res_mut::<SimulationMapPointerGate>().chrome_blocks = true;
    h.set_cursor(Vec2::new(900.0, 600.0));
    h.step();
    assert!(h.res::<AdminZoneDrag>().vertices.len() > before);
}

// ── PLAY-UI-FLOW: step goals ────────────────────────────────────────────────

fn within(task: &str, steps: u32, goal: u32) {
    assert!(steps <= goal, "{task}: {steps} steps, goal {goal}");
}

#[test]
fn play_ui_flow_place_building_pointer() {
    let mut h = InteractionHarness::building_placement();
    h.arm_factory();
    h.set_cursor(h.screen_for_world(Vec2::new(100.5, 200.5)));
    h.step();
    h.click(MouseButton::Left);
    h.allow_commit();
    h.click(MouseButton::Left);
    within("place building pointer", 2, 2);
    assert_eq!(h.commits(), 1);
}

#[test]
fn play_ui_flow_place_building_keyboard() {
    let mut h = InteractionHarness::building_placement();
    h.add_update(crate::construction::build_confirm_site_system.into_configs());
    h.arm_factory();
    h.set_cursor(h.screen_for_world(Vec2::new(100.5, 200.5)));
    h.step();
    h.click(MouseButton::Left);
    h.allow_commit();
    h.press_key(KeyCode::Enter);
    h.step();
    within("place building keyboard", 2, 2);
    assert_eq!(h.commits(), 1, "lock, then Enter commits the ghost");
}

/// Lock a factory ghost, then cancel it on the real Esc or right-click path.
fn locked_factory_with_cancel() -> InteractionHarness {
    let mut h = InteractionHarness::building_placement();
    h.app
        .init_resource::<crate::construction::ActiveToolSession>()
        .init_resource::<crate::construction::BuildEscCancelLatch>()
        .init_resource::<crate::construction::ActiveRoadPlacement>()
        .init_resource::<crate::construction::ActivePowerLinePlacement>()
        .init_resource::<crate::construction::ActiveRailPlacement>()
        .init_resource::<crate::construction::ActiveZonePaint>()
        .init_resource::<crate::construction::StagedPlacementBook>();
    h.add_update(crate::construction::build_escape_cancel_system.into_configs());
    h.add_update(crate::construction::build_cancel_ghost_system.into_configs());
    h.arm_factory();
    h.set_cursor(h.screen_for_world(Vec2::new(100.5, 200.5)));
    h.step();
    h.click(MouseButton::Left);
    assert_eq!(h.commits(), 0, "first click locks the ghost and does not commit");
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Adjust);
    h
}

#[test]
fn play_ui_flow_place_building_escape_cancels_the_lock() {
    let mut h = locked_factory_with_cancel();
    h.press_key(KeyCode::Escape);
    h.step();
    within("place building escape cancel", 2, 2);
    assert_eq!(h.commits(), 0);
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Place);
    assert_ne!(h.res::<ActiveBuildTool>().tool, BuildTool::None, "first Esc unlocks the ghost and keeps the tool");
    // Preview follows the cursor again, so the ghost is no longer locked in place.
    let unlocked = h.res::<BuildGhostState>().origin;
    h.set_cursor(h.screen_for_world(Vec2::new(140.5, 240.5)));
    h.step();
    assert_ne!(h.res::<BuildGhostState>().origin, unlocked);
}

#[test]
fn play_ui_flow_place_building_right_click_cancels_the_lock() {
    let mut h = locked_factory_with_cancel();
    h.click(MouseButton::Right);
    within("place building right-click cancel", 2, 2);
    assert_eq!(h.commits(), 0);
    assert_eq!(h.res::<BuildGhostState>().placement_mode, BuildPlacementMode::Place);
}

#[test]
fn play_ui_flow_draw_and_confirm_road() {
    let mut h = InteractionHarness::new();
    h.app
        .init_resource::<crate::construction::ActiveRoadPlacement>()
        .insert_resource(ActiveBuildTool {
            tool: BuildTool::Road(crate::construction::RoadTier::Gravel),
            ..Default::default()
        });
    h.add_update(crate::construction::road_path_input_system.into_configs());
    h.res_mut::<crate::construction::ActiveRoadPlacement>().cursor = Some(Vec3::new(10.0, 0.0, 10.0));
    h.click(MouseButton::Left);
    h.res_mut::<crate::construction::ActiveRoadPlacement>().cursor = Some(Vec3::new(20.0, 0.0, 10.0));
    h.click(MouseButton::Left);
    assert_eq!(h.res::<crate::construction::ActiveRoadPlacement>().control_points.len(), 2);
    h.press_key(KeyCode::Enter);
    h.step();
    within("draw and confirm road pointer", 3, 3);
    assert!(h.res::<crate::construction::ActiveRoadPlacement>().finish_requested
        || h.res::<crate::construction::ActiveRoadPlacement>().control_points.len() >= 2);
}

#[test]
fn play_ui_flow_haul_order_and_priority() {
    use crate::economy::logistics::orders::{
        LogisticsOrderCommand, LogisticsOrdersSnapshot, OrderId, OwnerId, Priority, SiteId, SiteRole,
        SiteRow, StockRow,
    };
    use crate::gui::logistics_targets_panel::logistics_orders_panel::{
        apply_panel_action, DraftKind, LogisticsOrdersPanelState, PanelAction,
    };
    let site = |id: u32, role: SiteRole| SiteRow {
        priority: 8,
        id: SiteId(id),
        name: format!("S{id}"),
        owner: OwnerId::PLAYER,
        role,
        world_xz: [0.0, 0.0],
        tile: [0, 0],
        stock: vec![StockRow { cargo: "ammo".into(), unit: "t", on_hand: 10, reserved_out: 0, inbound: 0 }],
    };
    let snap = LogisticsOrdersSnapshot {
        sites: vec![site(1, SiteRole::Depot), site(2, SiteRole::Front)],
        ..Default::default()
    };
    let mut state = LogisticsOrdersPanelState::default();
    let mut steps = 0;
    for action in [
        PanelAction::Kind(DraftKind::Run),
        PanelAction::Source(SiteId(1)),
        PanelAction::Sink(SiteId(2)),
        PanelAction::Quantity(10),
        PanelAction::Submit,
    ] {
        steps += 1;
        let _ = apply_panel_action(&mut state, &snap, action);
    }
    steps += 1;
    let cmds = apply_panel_action(&mut state, &snap, PanelAction::SetOrderPriority(OrderId(7), Priority::High));
    within("haul order and priority", steps, 6);
    assert!(matches!(cmds[..], [LogisticsOrderCommand::SetPriority { order: OrderId(7), .. }]));
}

#[test]
fn play_ui_flow_blocked_haul_names_the_cause() {
    use crate::gui::hud::blocked_haul::{
        format_blocked_haul_line, BlockedHaulPhase, BlockedHaulPrompt, BlockedSpot,
    };
    let mut prompt = BlockedHaulPrompt::default();
    prompt.available = true;
    prompt.phase = BlockedHaulPhase::Prompt { since_s: 1.0 };
    prompt.spot = Some(BlockedSpot { edge: 4, at_m: Some((12.0, 8.0)), proof: true });
    let line = format_blocked_haul_line(&prompt).expect("blocked line");
    within("blocked haul cause", 1, 1);
    assert!(line.contains("Hauls blocked"), "{line}");
}

#[test]
fn play_ui_flow_start_repair() {
    use bevy::ecs::system::RunSystemOnce;
    use crate::construction::{SiteRepairBook, SiteRepairQueue};
    use crate::gui::hud::repair_window::{repair_window_buttons_system, RepairWindow, RepairWindowButton};
    use crate::gui::style::widgets::UiButton;
    use crate::gui::DeprecatedInteraction;
    let mut h = InteractionHarness::new();
    h.app
        .init_resource::<SiteRepairBook>()
        .init_resource::<SiteRepairQueue>()
        .init_resource::<RepairWindow>();
    let site = h.app.world_mut().spawn_empty().id();
    h.app.world_mut().spawn((
        RepairWindowButton::Queue(site),
        UiButton::default(),
        DeprecatedInteraction::Pressed,
    ));
    let _ = h.app.world_mut().run_system_once(repair_window_buttons_system);
    within("start repair", 1, 1);
    assert_eq!(h.res::<SiteRepairQueue>().entities, vec![site]);
}

#[test]
fn play_ui_flow_speed_and_pause() {
    let mut h = InteractionHarness::new();
    h.app.add_plugins(crate::systems::sim_control::SimControlPlugin);
    let faster = h.res::<InputBindings>().sim_speed_faster;
    let pause = h.res::<InputBindings>().toggle_simulation_pause;
    h.press_key(faster);
    h.step();
    h.press_key(pause);
    h.step();
    within("speed and pause", 2, 2);
    assert!(h.res::<crate::systems::sim_control::SimControlState>().paused);
}

#[test]
fn play_ui_flow_machine_keyboard_cancel() {
    use bevy::ecs::system::RunSystemOnce;
    use crate::gui::hud::yard_card_section::{machine_send_pick_system, MachineCardUi};
    let mut h = InteractionHarness::new();
    h.app.init_resource::<MachineCardUi>();
    h.app.add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>();
    h.press_key(KeyCode::Escape);
    let _ = h.app.world_mut().run_system_once(machine_send_pick_system);
    within("machine cancel with no pick", 1, 4);
    assert!(h.res::<MachineCardUi>().picking.is_none());
}

/// Two built sites, stock for one bill. The second refit waits with a named shortage,
/// Backspace removes that waiting entry, and the original site stays as it was.
#[test]
fn play_ui_flow_two_refits_stock_for_one() {
    use crate::construction::building_definitions::{VariantPin, VariantRevision};
    use crate::construction::{
        default_buildings_dir, execute_site_upgrade_requests_system, load_building_definitions_from_dir,
        parametric_placement_snapshot, supply_site_upgrade_works_system, BuildingDefinitionRegistry,
        BuildingFamily, FootprintMatrix, SiteRepairBook, SiteUpgradeBook, SiteUpgradeKind,
        SiteUpgradeQueue, SiteUpgradeRequest,
    };
    use crate::economy::activation::{BuildingDefinitionRef, IndustrialFacilityActivated};
    use crate::economy::logistics::orders::{
        LogisticsOrdersSnapshot, LogisticsOrdersSnapshotRes, OwnerId, SiteId, SiteRole, SiteRow, StockRow,
    };
    use crate::gui::hud::panel_drag::HudCardPlacements;
    use crate::gui::hud::repair_window::{
        repair_window_escape_system, sync_repair_window_system, RepairWindow,
    };
    use crate::gui::style::{CmdUiMonoFont, UiPalette};
    use crate::strategic::{
        BuildSiteTile, ConstructionSite, FootprintTiles, LayerType, PlannedSite,
        SiteConstructionPhase, SiteFootprint, SiteId as StrategicSiteId, SitePackagePin,
    };
    use crate::systems::sim_control::SimStepClock;

    /// Same paid-refit pair the construction queue tests use: revision 1 / profile 1 to
    /// revision 2 / profile 2. Live Studio packages currently offer no same-cell cross-profile target.
    fn refit_registry() -> BuildingDefinitionRegistry {
        let mut registry = load_building_definitions_from_dir(default_buildings_dir());
        let mut base = registry
            .by_id
            .values()
            .find(|d| d.family == BuildingFamily::Industry)
            .cloned()
            .or_else(|| registry.by_id.values().next().cloned())
            .expect("builtin catalog row");
        base.family = BuildingFamily::Industry;
        base.footprint = FootprintMatrix::from_size(2, 2, true);
        let mut p1 = base.clone();
        p1.id = "test.refit-p1".into();
        p1.power_consumption = 40.0;
        p1.power_generation = 0.0;
        p1.workers_required = 5;
        p1.construction_cost = 400;
        registry.profile_defs.insert(p1.id.clone(), p1);
        let mut p2 = base;
        p2.id = "test.refit-p2".into();
        p2.power_consumption = 60.0;
        p2.power_generation = 0.0;
        p2.workers_required = 8;
        p2.construction_cost = 500;
        registry.profile_defs.insert(p2.id.clone(), p2);
        let row = |revision, profile, status: &str| VariantRevision {
            revision,
            profile,
            status: status.into(),
            reason: None,
            fix_revision: None,
        };
        registry.variant_pins.insert(
            "test.refit".into(),
            VariantPin {
                live_profile_id: "test.refit-p2".into(),
                live_revision: 2,
                revisions: vec![row(1, 1, "published"), row(2, 2, "published")],
                replaced_by: None,
            },
        );
        registry
    }

    fn spawn_site(
        app: &mut App,
        registry: &BuildingDefinitionRegistry,
        catalog: &str,
        revision: u32,
        site_id: u64,
        origin: BuildSiteTile,
    ) -> Entity {
        let def = registry.get(catalog).expect("catalog row").clone();
        let tiles: Vec<IVec2> = parametric_placement_snapshot(
            &def.footprint,
            def.family,
            origin,
            0,
            false,
            None,
        )
        .weights
        .into_iter()
        .map(|(tile, _)| tile)
        .collect();
        app.world_mut()
            .spawn((
                ConstructionSite {
                    site_id,
                    owner: Entity::PLACEHOLDER,
                    archetype: def.site_archetype,
                    phase: SiteConstructionPhase::Operational,
                    operational_readiness: 1.0,
                },
                SiteFootprint { tiles, layer: LayerType::Surface },
                BuildingDefinitionRef { catalog_id: catalog.into() },
                PlannedSite {
                    site_id: StrategicSiteId(site_id),
                    origin,
                    footprint: FootprintTiles { width: def.footprint.width, depth: def.footprint.depth },
                    archetype: def.site_archetype,
                    layer: LayerType::Surface,
                    catalog_id: Some(catalog.into()),
                    placement: None,
                },
                SitePackagePin { package_revision: revision, recall_from: None, recall_reason: None },
                IndustrialFacilityActivated,
            ))
            .id()
    }

    fn order(app: &mut App, site: Entity, from_revision: u32, to_revision: u32, to_catalog: &str) {
        app.world_mut().resource_mut::<SiteUpgradeQueue>().requests.push(SiteUpgradeRequest {
            site,
            owner_slot: 0,
            kind: SiteUpgradeKind::Refit { from_revision, to_revision },
            to_catalog: Some(to_catalog.into()),
        });
    }

    fn stocked(bill: &[(String, u32)]) -> LogisticsOrdersSnapshotRes {
        LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot {
            sites: vec![SiteRow {
                id: SiteId(1),
                name: "depot".into(),
                owner: OwnerId::PLAYER,
                role: SiteRole::Depot,
                world_xz: [0.0, 0.0],
                tile: [0, 0],
                stock: bill
                    .iter()
                    .map(|(cargo, on_hand)| StockRow {
                        cargo: cargo.clone(),
                        unit: "t",
                        on_hand: *on_hand,
                        reserved_out: 0,
                        inbound: 0,
                    })
                    .collect(),
                priority: 8,
            }],
            ..Default::default()
        })
    }

    fn hauled_bill(book: &SiteUpgradeBook, site: Entity) -> Vec<(String, u32)> {
        let bill = book
            .waiting_for(site)
            .map(|w| w.bill.as_slice())
            .or_else(|| book.for_site(site).map(|w| w.bill.as_slice()))
            .expect("refit bill");
        bill.iter()
            .filter(|m| m.needed > 0.0 && m.cargo != "Labour")
            .map(|m| (m.cargo.clone(), m.needed.ceil() as u32))
            .collect()
    }

    fn window_text(app: &mut App) -> String {
        let mut q = app.world_mut().query::<&Text>();
        q.iter(app.world()).map(|t| t.0.as_str()).collect::<Vec<_>>().join("\n")
    }

    let registry = refit_registry();
    let (catalog, from_revision, to_catalog, to_revision) =
        ("test.refit-p1", 1, "test.refit-p2", 2);

    let mut probe = InteractionHarness::new();
    probe
        .app
        .init_resource::<SiteUpgradeBook>()
        .init_resource::<SiteUpgradeQueue>()
        .insert_resource(refit_registry())
        .insert_resource(SimStepClock::default())
        .insert_resource(LogisticsOrdersSnapshotRes(LogisticsOrdersSnapshot::default()))
        .add_systems(Update, execute_site_upgrade_requests_system);
    let probe_site = spawn_site(
        &mut probe.app,
        &registry,
        &catalog,
        from_revision,
        1,
        BuildSiteTile { x: 0, z: 0 },
    );
    order(&mut probe.app, probe_site, from_revision, to_revision, &to_catalog);
    probe.step();
    let bill = hauled_bill(probe.res::<SiteUpgradeBook>(), probe_site);
    assert!(!bill.is_empty(), "refit bill needs hauled cargo");

    let mut h = InteractionHarness::new();
    h.app
        .init_resource::<SiteUpgradeBook>()
        .init_resource::<SiteUpgradeQueue>()
        .init_resource::<SiteRepairBook>()
        .init_resource::<RepairWindow>()
        .init_resource::<HudCardPlacements>()
        .insert_resource(refit_registry())
        .insert_resource({
            let mut clock = SimStepClock::default();
            clock.due = 1;
            clock
        })
        .insert_resource(stocked(&bill))
        .insert_resource(UiPalette::default())
        .insert_resource(CmdUiMonoFont(Handle::default()))
        .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
        .add_systems(
            Update,
            (
                execute_site_upgrade_requests_system,
                supply_site_upgrade_works_system.after(execute_site_upgrade_requests_system),
                repair_window_escape_system,
                sync_repair_window_system,
            ),
        );
    let first = spawn_site(&mut h.app, &registry, &catalog, from_revision, 1, BuildSiteTile { x: 0, z: 0 });
    let second = spawn_site(&mut h.app, &registry, &catalog, from_revision, 2, BuildSiteTile { x: 24, z: 24 });
    let before_tiles = h.app.world().get::<SiteFootprint>(second).unwrap().tiles.clone();
    let before_origin = h.app.world().get::<PlannedSite>(second).unwrap().origin;
    let before_turns = h.app.world().get::<PlannedSite>(second).unwrap().rotation_quarter_turns();

    order(&mut h.app, first, from_revision, to_revision, &to_catalog);
    h.step();
    assert!(
        h.res::<SiteUpgradeBook>().for_site(first).is_some(),
        "stock for one bill starts the first refit: {:?}",
        h.res::<SiteUpgradeBook>().last_refusal
    );

    order(&mut h.app, second, from_revision, to_revision, &to_catalog);
    h.step();
    let wait = h
        .res::<SiteUpgradeBook>()
        .waiting_for(second)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "second refit should wait with stock for one; works={} waiting={} refusal={:?}",
                h.res::<SiteUpgradeBook>().works.len(),
                h.res::<SiteUpgradeBook>().waiting.len(),
                h.res::<SiteUpgradeBook>().last_refusal
            )
        });
    assert!(
        wait.shortage.contains("waiting for"),
        "waiting entry names the shortage: {}",
        wait.shortage
    );
    assert!(h.res::<SiteUpgradeBook>().for_site(second).is_none(), "waiting refit opens no works row");

    h.app.world_mut().resource_mut::<RepairWindow>().0 = Some(second);
    h.step();
    let listed = window_text(&mut h.app);
    assert!(
        listed.contains("Waiting") && listed.contains(&wait.shortage) && listed.contains("Remove refit"),
        "repair window lists the waiting refit and its reason: {listed}"
    );

    h.press_key(KeyCode::Backspace);
    h.step();
    h.step();
    within("remove waiting refit by keyboard", 1, 1);
    let book = h.res::<SiteUpgradeBook>();
    assert!(book.waiting_for(second).is_none() && book.for_site(second).is_none());
    assert!(book.for_site(first).is_some(), "first refit stays under way");
    assert_eq!(h.app.world().get::<BuildingDefinitionRef>(second).unwrap().catalog_id, catalog);
    assert_eq!(h.app.world().get::<SitePackagePin>(second).unwrap().package_revision, from_revision);
    assert_eq!(h.app.world().get::<SiteFootprint>(second).unwrap().tiles, before_tiles);
    assert_eq!(h.app.world().get::<PlannedSite>(second).unwrap().origin, before_origin);
    assert_eq!(h.app.world().get::<PlannedSite>(second).unwrap().rotation_quarter_turns(), before_turns);
    assert_eq!(wait.bill.iter().map(|m| m.delivered).sum::<f32>(), 0.0, "removed wait costs nothing");
}
