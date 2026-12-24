// Canonical Bevy native UI: splash screen and the loading cover of a starting play session.
// Uses Node + required components pattern (Bevy 0.15+).
// No egui here — this is in-game rendering, not tooling.
// Backdrop: [`crate::gui::UiPalette::bevy_bg_deep`] (`ui_design_language_plan_v1.md`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bevy::prelude::*;

use bevy::ecs::message::Messages;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseWheel};
use bevy::input::InputSystems;
use bevy::input_focus::InputFocusSystems;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::ui::widget::ImageNode;
use bevy::ui::{FocusPolicy, UiSystems};

use crate::engine::states::{BaseState, WorldGenFlowState};
use crate::engine::test_harness::TestWorldHarness;
use crate::engine::{ActiveTestScene, DebugManeuver, EngineLaunchArgs};
use crate::gui::gui_assets::SplashMenuAssets;
use crate::gui::hud::sim_build_picker_panel::sim_library_keyboard;
use crate::gui::{UiPalette, WorldPresentationMode};
use crate::io::save::{
    apply_play_hydrate_reset_b_system, drain_play_load_pending_system, PlayHydrateResetRequested,
};
use crate::render::pixel_world::PixelWorldMeasure;
use crate::render::probes::vfx_capture_env::vfx_capture_enabled;

// Tag component marking entities spawned for the splash screen.
#[derive(Component)]
pub struct OnSplashScreen;

#[derive(Resource, Deref, DerefMut)]
struct SplashTimer(Timer);

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SplashMenuAssets>()
            .init_state::<AppStartState>()
            .add_systems(OnEnter(AppStartState::Splash), splash_setup)
            .add_systems(Update, countdown.run_if(in_state(AppStartState::Splash)))
            .add_systems(OnExit(AppStartState::Splash), despawn_splash);
        // Captures see the world as it is.
        if !vfx_capture_enabled() {
            add_loading_cover(app);
        }
    }
}

/// Longest the cover stays, so a missed signal never locks the player out (s).
const COVER_MAX_SECS: f32 = 10.0;
/// The world must stay built this long, and this many frames, before the cover lifts.
const COVER_CALM_SECS: f32 = 0.75;
const COVER_CALM_FRAMES: u32 = 5;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoadingCoverSet;

/// Full-window cover over the map and HUD while a play session builds its first picture.
#[derive(Component)]
pub struct LoadingCover;

/// `Some` while a session start is covered.
#[derive(Resource, Default)]
struct LoadingCoverState(Option<CoverClock>);

#[derive(Default)]
struct CoverClock {
    age: f32,
    calm: f32,
    calm_frames: u32,
    world_built: bool,
}

impl CoverClock {
    /// Advance one frame; true when the cover should lift.
    fn tick(&mut self, dt: f32) -> bool {
        self.age += dt;
        if self.world_built {
            self.calm += dt;
            self.calm_frames += 1;
        } else {
            self.calm = 0.0;
            self.calm_frames = 0;
        }
        self.age >= COVER_MAX_SECS || (self.calm >= COVER_CALM_SECS && self.calm_frames >= COVER_CALM_FRAMES)
    }
}

/// Render pipelines still compiling: meshes drawn by them are not on screen yet.
#[derive(Resource, Clone, Default)]
struct PipelinesWaiting(Arc<AtomicUsize>);

fn add_loading_cover(app: &mut App) {
    let waiting = PipelinesWaiting::default();
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .insert_resource(waiting.clone())
            .add_systems(Render, count_waiting_pipelines.in_set(RenderSystems::Cleanup));
    }
    app.insert_resource(waiting)
        .init_resource::<LoadingCoverState>()
        .add_systems(Startup, cover_direct_start)
        .add_systems(OnEnter(BaseState::Simulation), cover_session_start)
        .add_systems(OnExit(BaseState::Simulation), end_loading_cover)
        .add_systems(
            Update,
            (
                // The load flag is up between these two.
                cover_play_load
                    .after(drain_play_load_pending_system)
                    .before(apply_play_hydrate_reset_b_system),
                read_world_built,
                drive_loading_cover,
            )
                .chain()
                .in_set(LoadingCoverSet),
        );
    add_input_hold(app);
}

/// Keys and mouse are emptied before anything in the game reads them.
fn add_input_hold(app: &mut App) {
    app.add_systems(
        PreUpdate,
        (
            // Before focused widgets and the windows that take keys first.
            hold_keys_under_cover
                .after(InputSystems)
                .before(InputFocusSystems::Dispatch)
                .before(sim_library_keyboard),
            // Before UI focus, so it sees the button let go and frees its node.
            hold_mouse_under_cover
                .after(InputSystems)
                .before(UiSystems::Focus),
        )
            .in_set(LoadingCoverSet),
    );
}

fn count_waiting_pipelines(cache: Option<Res<PipelineCache>>, waiting: Res<PipelinesWaiting>) {
    let n = cache.map_or(0, |c| c.waiting_pipelines().count());
    waiting.0.store(n, Ordering::Relaxed);
}

/// A scene started from the command line is covered from the first frame.
fn cover_direct_start(launch: Option<Res<EngineLaunchArgs>>, mut cover: ResMut<LoadingCoverState>) {
    // The frame-screen check wants the generator visible.
    if launch.is_some_and(|l| l.test_mode() && l.maneuver != DebugManeuver::FrameScreen) {
        cover.0 = Some(CoverClock::default());
    }
}

fn cover_session_start(mut cover: ResMut<LoadingCoverState>) {
    // A cover already up keeps its time limit running.
    cover.0.get_or_insert_with(CoverClock::default);
}

/// A save loaded while already in play never re-enters the state, so cover it from the load flag.
/// From a menu the state entry covers it.
fn cover_play_load(
    base: Option<Res<State<BaseState>>>,
    loaded: Option<Res<PlayHydrateResetRequested>>,
    mut cover: ResMut<LoadingCoverState>,
) {
    if loaded.is_some_and(|f| f.0) && base.is_some_and(|b| *b.get() == BaseState::Simulation) {
        // The new world gets the whole time limit.
        cover.0 = Some(CoverClock::default());
    }
}

/// Game shortcuts do nothing under the cover.
fn hold_keys_under_cover(
    cover: Res<LoadingCoverState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: ResMut<Messages<KeyboardInput>>,
) {
    if cover.0.is_some() {
        keys.reset_all();
        typed.clear();
    }
}

/// The camera does not move under the cover. A button held through it stays let go
/// until it is pressed again, so an old drag cannot jump the view afterwards.
fn hold_mouse_under_cover(
    cover: Res<LoadingCoverState>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut wheel: ResMut<Messages<MouseWheel>>,
) {
    if cover.0.is_some() {
        buttons.release_all();
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            buttons.clear_just_pressed(button);
        }
        *scroll = default();
        *motion = default();
        wheel.clear();
    }
}

fn end_loading_cover(
    mut commands: Commands,
    mut cover: ResMut<LoadingCoverState>,
    shown: Query<Entity, With<LoadingCover>>,
) {
    cover.0 = None;
    for entity in &shown {
        commands.entity(entity).try_despawn();
    }
}

/// Is the world on screen the final one? Read-only; the simulation is not held back.
#[allow(clippy::too_many_arguments)]
fn read_world_built(
    base: Option<Res<State<BaseState>>>,
    launch: Option<Res<EngineLaunchArgs>>,
    harness: Option<Res<TestWorldHarness>>,
    scene: Option<Res<ActiveTestScene>>,
    mode: Option<Res<WorldPresentationMode>>,
    measure: Option<Res<PixelWorldMeasure>>,
    waiting: Res<PipelinesWaiting>,
    mut cover: ResMut<LoadingCoverState>,
) {
    let Some(clock) = cover.0.as_mut() else {
        return;
    };
    let in_sim = base.is_some_and(|b| *b.get() == BaseState::Simulation);
    // A test scene authors its world over the first frames after entry.
    let scene_pending = harness.is_some_and(|h| {
        (launch.is_some_and(|l| l.test_mode()) && !h.finished)
            || scene.is_some_and(|s| !h.defaults_applied || (s.0.is_dam_flood() && !h.dam_flood_play_props))
    });
    // The top-down view has no chunk builds to wait for: the calm time covers its first raster.
    let view_built = !mode.is_some_and(|m| m.is_pixel_world())
        || measure.is_some_and(|m| m.visible_world_built());
    clock.world_built = in_sim && !scene_pending && view_built && waiting.0.load(Ordering::Relaxed) == 0;
}

fn drive_loading_cover(
    mut commands: Commands,
    mut cover: ResMut<LoadingCoverState>,
    shown: Query<Entity, With<LoadingCover>>,
    time: Res<Time<Real>>,
    palette: Res<UiPalette>,
) {
    let Some(clock) = cover.0.as_mut() else {
        return;
    };
    if clock.tick(time.delta_secs()) {
        cover.0 = None;
        for entity in &shown {
            commands.entity(entity).try_despawn();
        }
        return;
    }
    if !shown.is_empty() {
        return;
    }
    commands
        .spawn((
            LoadingCover,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(palette.bevy_bg_deep().with_alpha(1.0)),
            GlobalZIndex(3000),
            // Clicks stop here; map picks are held by the pointer gate.
            FocusPolicy::Block,
        ))
        .with_child((
            Text::new("Loading"),
            TextFont::from_font_size(20.0),
            TextColor(palette.bevy_accent_terminal()),
        ));
}

/// Game-start state enum used only by the splash flow.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash, States)]
pub enum AppStartState {
    #[default]
    Splash,
    Menu,
}

fn splash_setup(mut commands: Commands, images: Res<SplashMenuAssets>, palette: Res<UiPalette>) {
    let icon = images.splash.clone();

    // Full-bleed color so the splash is visible even before `splash_01.png` finishes loading (or if the file is absent).
    commands.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(palette.bevy_bg_deep()),
        OnSplashScreen,
    ))
    .with_children(|parent| {
        // Logo image — UiImage + Node (required components; no legacy image bundle type).
        parent.spawn((
            Node {
                width: Val::Px(200.0),
                height: Val::Auto,
                ..default()
            },
            ImageNode::from(icon),
        ));
    });

    commands.insert_resource(SplashTimer(Timer::from_seconds(1.0, TimerMode::Once)));
}

fn countdown(
    launch: Option<Res<crate::engine::EngineLaunchArgs>>,
    mut next_state: ResMut<NextState<AppStartState>>,
    time: Res<Time>,
    mut timer: ResMut<SplashTimer>,
) {
    if launch.is_some_and(|l| l.test_mode()) {
        NextState::set_if_different(&mut *next_state, AppStartState::Menu);
        return;
    }
    if timer.tick(time.delta()).is_finished() {
        NextState::set_if_different(&mut *next_state, AppStartState::Menu);
    }
}

fn despawn_splash(
    mut commands: Commands,
    splash_query: Query<Entity, With<OnSplashScreen>>,
) {
    for entity in &splash_query {
        commands.entity(entity).try_despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(clock: &mut CoverClock, secs: f32) -> bool {
        (0..(secs * 20.0) as u32).any(|_| clock.tick(0.05))
    }

    #[test]
    fn cover_lifts_only_after_the_world_stays_built() {
        let mut clock = CoverClock::default();
        assert!(!run(&mut clock, 3.0));
        clock.world_built = true;
        assert!(!run(&mut clock, 0.5));
        clock.world_built = false;
        assert!(!clock.tick(0.05));
        clock.world_built = true;
        assert!(!run(&mut clock, 0.5));
        assert!(run(&mut clock, 0.5));
    }

    #[test]
    fn one_long_frame_does_not_lift_the_cover() {
        let mut clock = CoverClock { world_built: true, ..default() };
        assert!(!clock.tick(2.0));
    }

    #[test]
    fn keys_are_held_back_only_under_the_cover() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Messages<KeyboardInput>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(LoadingCoverState(Some(CoverClock::default())));
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Space);
        world.run_system_once(hold_keys_under_cover).expect("hold");
        assert!(!world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Space));

        world.resource_mut::<LoadingCoverState>().0 = None;
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Space);
        world.run_system_once(hold_keys_under_cover).expect("hold");
        assert!(world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Space));
    }

    #[test]
    fn the_camera_gets_no_drag_or_wheel_under_the_cover() {
        use crate::gui::{InputFrame, InputFramePlugin};

        let mut app = App::new();
        app.add_plugins(InputFramePlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Messages<MouseWheel>>()
            .init_resource::<Messages<KeyboardInput>>()
            .insert_resource(LoadingCoverState(Some(CoverClock::default())));
        add_input_hold(&mut app);

        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
        app.world_mut().resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(40.0, 10.0);
        app.world_mut().resource_mut::<AccumulatedMouseScroll>().delta = Vec2::new(0.0, 2.0);
        app.update();
        let frame = *app.world().resource::<InputFrame>();
        assert_eq!((frame.pointer_delta, frame.scroll_delta), (Vec2::ZERO, 0.0));
        assert_eq!(app.world().resource::<AccumulatedMouseScroll>().delta, Vec2::ZERO);
        let buttons = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(buttons.just_released(MouseButton::Right) && !buttons.just_pressed(MouseButton::Right));

        // The button is still down on the desk, but no new press arrives.
        app.world_mut().resource_mut::<LoadingCoverState>().0 = None;
        app.world_mut().resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(5.0, 0.0);
        app.update();
        assert!(!app.world().resource::<ButtonInput<MouseButton>>().pressed(MouseButton::Right));
        assert_eq!(app.world().resource::<InputFrame>().pointer_delta, Vec2::new(5.0, 0.0));
    }

    #[test]
    fn a_save_loaded_in_play_is_covered() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<LoadingCoverState>();
        world.insert_resource(PlayHydrateResetRequested(true));
        world.insert_resource(State::new(BaseState::Simulation));
        world.run_system_once(cover_play_load).expect("cover");
        assert!(world.resource::<LoadingCoverState>().0.is_some());
    }

    #[test]
    fn cover_lifts_at_the_time_limit_without_a_signal() {
        let mut clock = CoverClock::default();
        assert!(!run(&mut clock, COVER_MAX_SECS - 0.5));
        assert!(run(&mut clock, 1.0));
    }
}
