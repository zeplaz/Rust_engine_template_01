//! CLI / process launch configuration inserted before [`crate::engine::EnginePlugin`] runs.

use bevy::prelude::Resource;

use super::debug_maneuver::{DebugManeuver, FULL_CAPTURE_MIN_FRAMES_DEFAULT};

/// Product spectator / fire proof entry path (VSS-T2-001 witness `entry_path` field).
///
/// `Harness` is **debug fallback only** — not sole ship proof per `TRIP_VSS_TEST_HARNESS.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpectatorEntryPath {
    /// CLI/menu `--test` harness (`apply_test_scene_fire_seeds`) — diagnostic scaffold.
    Harness,
    /// Scenario script / `play_scenario` ignite path.
    Scenario,
    /// Save-game hydrate + sim resume.
    Save,
    /// Operator interactive session (SimEffect / ECS ignition).
    Interactive,
}

impl SpectatorEntryPath {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Harness => "harness",
            Self::Scenario => "scenario",
            Self::Save => "save",
            Self::Interactive => "interactive",
        }
    }
}

/// `--test weather|fire|atmosphere|visual`: generated world + sim debug defaults for VFX / systems checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TestScene {
    #[default]
    None,
    Weather,
    Fire,
    /// Strong wind + hot chunks for atmosphere field / advection smoke tests.
    Atmosphere,
    /// **Recommended** smoke / fire / GPU field / precip demo: combines wind, fire, weather, and fuel cues.
    /// Uses FullCapture proof path when invoked as `--test visual` (not `--test vfx`).
    Visual,
    /// Operator sandbox — fire + weather + atmosphere; stays open; **no** full-capture auto-proof (`DemoOpen`).
    /// CLI: `--test sandbox` / `--test fireweather`. `--test vfx` is fire-only ([`Self::Vfx`]).
    VfxSandbox,
    /// Generated towns on the play map. Stay-open. Does not seed fire, weather, or atmosphere.
    City,
    /// Catalog pilot footprints + presentation massing (BUILD-READABILITY). Stay-open.
    /// No fire / weather / towns — seeds construction ghost from `_pilot_catalog.ron`.
    BuildReadability,
    /// Fire / fire-VFX only. Stay-open. No weather, atmosphere, or towns.
    /// Fire overlay uses the same heat/fuel/count as [`Self::Fire`].
    Vfx,
    /// Weather + atmosphere (wind / precip). Stay-open. No fire overlay and no towns.
    /// CLI name is `subfx`.
    SubFx,
    /// PLAYTEST-QUADRANT-WORLD-001: one Standard (512²) world, four spatial quadrants ([`crate::engine::playquad`],
    /// +Y north). Stay-open `DemoOpen`. NW fire seeds only · NE catalog-pilot sites via the construction commit
    /// funnel · SW river-attached lake basin · SE marsh belt (world-gen hydrology). Rain is a global dry→wet
    /// weather preset (not a quadrant). CLI: `--test playquad`. Not buildread: buildread stays free of fire / weather chrome.
    PlayQuad,
    /// PLAN-DAM-FLOOD-BENCHMARK-v1: authored valley fixture + dam-flood timeline. Stay-open `DemoOpen`.
    /// CLI: `--test dam` / `--test damflood`. DF-1 harness; water solver arrives in DF-2.
    DamFlood,
    /// Water lab: eight authored rivers (straight, meandering, S-bend, diagonal, L-shaped; N/S/E/W)
    /// with embankments placed and breached on a timeline ([`crate::scenario::water_lab`]). Stay-open.
    /// CLI: `--test waterlab`.
    WaterLab,
    /// Road lab: hard road shapes drawn with the player's tool and driven by real trucks
    /// ([`crate::scenario::road_lab_scene`]). Stay-open. CLI: `--test roads`.
    RoadLab,
    /// WS-0 / PH-0: **1248²** (~400 km² @ 16 m/tile, base tier) stress map. Stay-open. Multi-front content residual.
    /// CLI: `--test bigmap`.
    BigMap,
    /// WS-0: **3424²** (~3,000 km², large tier) sparse hugemap. Stay-open. Paging content residual.
    /// CLI: `--test hugemap`.
    HugeMap,
    /// Artist Studio test plot: a flat 64² pad with one design, no world features, towns, armies,
    /// fire or weather ([`crate::scenario::studio_plot`]). CLI: `--test studio`. Stay-open.
    StudioPlot,
}

impl TestScene {
    #[must_use]
    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::None => "—",
            Self::Weather => "Weather sim",
            Self::Fire => "Fire sim",
            Self::Atmosphere => "Atmosphere / wind",
            Self::Visual => "Full capture visual",
            Self::VfxSandbox => "Fire + weather + atmosphere",
            Self::City => "Generated cities",
            Self::BuildReadability => "Build readability / pilots",
            Self::Vfx => "Fire VFX",
            Self::SubFx => "Weather + atmosphere",
            Self::PlayQuad => "Play-test quadrant world",
            Self::DamFlood => "Dam-flood benchmark valley",
            Self::WaterLab => "Water lab rivers + barriers",
            Self::RoadLab => "Road lab shapes + traffic",
            Self::BigMap => "Big-map stress 1248²",
            Self::HugeMap => "Huge-map stress 3424²",
            Self::StudioPlot => "Studio test plot",
        }
    }

    /// Fixed tile extent (width = height) when this scene forces one: WS-0 stress maps, the water lab.
    #[must_use]
    pub fn stress_map_tiles(self) -> Option<u32> {
        match self {
            Self::WaterLab => Some(crate::scenario::water_lab::LAB_SIDE),
            Self::RoadLab => Some(crate::scenario::road_lab_scene::ROAD_LAB_SIDE),
            Self::StudioPlot => Some(crate::scenario::studio_plot::plot_side()),
            Self::BigMap => Some(1248),
            Self::HugeMap => Some(3424),
            _ => None,
        }
    }

    #[must_use]
    pub const fn seeds_fire_overlay(self) -> bool {
        matches!(
            self,
            Self::Fire
                | Self::Atmosphere
                | Self::Visual
                | Self::VfxSandbox
                | Self::Vfx
                | Self::PlayQuad
        )
    }

    /// Rain / fog / soil weather seed ([`crate::engine::test_harness`] weather arm).
    #[must_use]
    pub const fn seeds_weather(self) -> bool {
        matches!(
            self,
            Self::Weather
                | Self::Visual
                | Self::VfxSandbox
                | Self::SubFx
                | Self::PlayQuad
                | Self::DamFlood
        )
    }

    /// Quadrant world entry ([`crate::engine::playquad`]): spatial seeds + Standard extent.
    #[must_use]
    pub const fn is_playquad(self) -> bool {
        matches!(self, Self::PlayQuad)
    }

    /// Dam-flood benchmark valley ([`crate::scenario::dam_flood`]).
    #[must_use]
    pub const fn is_dam_flood(self) -> bool {
        matches!(self, Self::DamFlood)
    }

    /// Fire seeds confined to a quadrant AABB (NW) instead of world center.
    #[must_use]
    pub const fn fire_seeds_in_quadrant(self) -> bool {
        matches!(self, Self::PlayQuad)
    }

    /// Harness one-shot camera focus onto the seeded burn cluster ([`crate::engine::vfx_fire_test_focus::VfxFireTestRegion`]).
    /// PlayQuad keeps its whole-map fit so all four quadrants stay visible on entry.
    #[must_use]
    pub const fn arms_fire_camera_focus(self) -> bool {
        self.seeds_fire_overlay() && !self.is_playquad()
    }

    /// Fixed world seed for the quadrant world. **Scored**, not guessed: chosen by the `#[ignore]`d
    /// `water_class::tests::playquad_seed_sweep` (1..=64; criteria PQ-H2/H3 + land/ocean guards) and pinned by
    /// `playquad_world_seed_satisfies_hydrology_criteria`; re-run the sweep before changing this.
    pub const PLAYQUAD_WORLD_SEED: u64 = 50;

    /// Global wind + chunk wind field ([`crate::engine::test_harness`] atmosphere arm).
    #[must_use]
    pub const fn seeds_atmosphere(self) -> bool {
        matches!(
            self,
            Self::Atmosphere | Self::Visual | Self::VfxSandbox | Self::SubFx
        )
    }

    /// Empty town book + settlement count so city generation can run.
    #[must_use]
    pub const fn seeds_towns(self) -> bool {
        matches!(self, Self::City)
    }

    /// Construction ghost + pilot catalog seed ([`crate::construction::build_readability_harness`]).
    #[must_use]
    pub const fn seeds_build_readability(self) -> bool {
        matches!(self, Self::BuildReadability)
    }

    /// Fire-only and subordinate-field play must not call [`crate::strategic::settlement::seed_settlement_books_if_empty`].
    #[must_use]
    pub const fn suppresses_town_book_seed(self) -> bool {
        matches!(
            self,
            Self::Vfx
                | Self::SubFx
                | Self::PlayQuad
                | Self::DamFlood
                | Self::WaterLab
                | Self::RoadLab
                | Self::BigMap
                | Self::HugeMap
                | Self::StudioPlot
        )
    }

    /// Scenes that exercise combat or multi-front content get the default faction start (HQs and
    /// starting formations). Isolation scenes for buildings, towns, fire, weather and water do not:
    /// troops there only add noise. A scenario that inserts its own start config still gets it.
    #[must_use]
    pub const fn seeds_faction_forces(self) -> bool {
        matches!(
            self,
            Self::None | Self::Visual | Self::VfxSandbox | Self::PlayQuad | Self::DamFlood | Self::BigMap | Self::HugeMap
        )
    }

    /// Fixed world-gen seed for the dam-flood valley (topology from fixture; seed = noise only).
    pub const DAM_FLOOD_WORLD_SEED: u64 = 77;

    /// Fixed world-gen seed for an isolation play entry. `None` leaves the harness default.
    #[must_use]
    pub const fn isolation_world_seed(self) -> Option<u64> {
        match self {
            Self::City => Some(crate::strategic::settlement::DEFAULT_WORLD_SEED),
            // Same number as [`super::debug_maneuver::UnittestWorldFixture`] default seed.
            Self::Vfx => Some(42),
            // Distinct from the city book seed and the fire fixture seed so this world is not the city map.
            Self::SubFx => Some(1_603),
            Self::PlayQuad => Some(Self::PLAYQUAD_WORLD_SEED),
            Self::DamFlood => Some(Self::DAM_FLOOD_WORLD_SEED),
            _ => None,
        }
    }

    #[must_use]
    pub const fn menu_vfx_bootstrap(self) -> bool {
        !matches!(self, Self::None | Self::City | Self::BuildReadability | Self::StudioPlot)
    }
}

/// Effective launch flags (from `main`, environment wrappers, etc.).
#[derive(Clone, Debug, Resource)]
pub struct EngineLaunchArgs {
    pub test_scene: TestScene,
    pub maneuver: DebugManeuver,
    /// When false, full-capture still runs harness/proof but does not `AppExit` after proof.
    pub visual_auto_exit: bool,
    /// Mode ②: minimum sim frames before proof JSON commit.
    pub min_capture_frames: u32,
    /// Optional override for [`super::debug_maneuver::UnittestWorldFixture`].
    pub unittest_fixture_path: Option<String>,
    /// Optional scenario RON path (`--scenario`); `--test dam` aliases to the DF-1 timeline.
    pub scenario_path: Option<String>,
}

impl Default for EngineLaunchArgs {
    fn default() -> Self {
        Self {
            test_scene: TestScene::None,
            maneuver: DebugManeuver::None,
            visual_auto_exit: true,
            min_capture_frames: FULL_CAPTURE_MIN_FRAMES_DEFAULT,
            unittest_fixture_path: None,
            scenario_path: None,
        }
    }
}

impl EngineLaunchArgs {
    #[must_use]
    pub fn from_cli(
        test_raw: Option<String>,
        stay_open: bool,
        unittest_fixture: Option<String>,
    ) -> Self {
        Self::from_cli_with_scenario(test_raw, stay_open, unittest_fixture, None)
    }

    /// Like [`Self::from_cli`], with optional `--scenario <path>` (overrides dam alias default).
    #[must_use]
    pub fn from_cli_with_scenario(
        test_raw: Option<String>,
        stay_open: bool,
        unittest_fixture: Option<String>,
        scenario: Option<String>,
    ) -> Self {
        let mut args = Self::default();
        args.unittest_fixture_path = unittest_fixture;

        if let Some(raw) = test_raw {
        match raw.to_lowercase().as_str() {
            "weather" => {
                args.test_scene = TestScene::Weather;
            }
            "fire" => {
                args.test_scene = TestScene::Fire;
            }
            "atmosphere" => {
                args.test_scene = TestScene::Atmosphere;
            }
            // ② Full capture — auto world-gen, min frames, proof, graceful exit (unless --stay-open).
            "visual" | "capture" | "full" => {
                args.test_scene = TestScene::Visual;
                args.maneuver = DebugManeuver::FullCapture;
                args.visual_auto_exit = !stay_open;
            }
            // ① Frame / layout screen test — small world, layout debug, stay open.
            "frame" | "layout" | "framescreen" => {
                args.test_scene = TestScene::Visual;
                args.maneuver = DebugManeuver::FrameScreen;
                args.visual_auto_exit = false;
            }
            // Saved unittest fixture → same capture path as visual, fixed params.
            "unittest" | "unit" => {
                args.test_scene = TestScene::Visual;
                args.maneuver = DebugManeuver::UnittestWorld;
                args.visual_auto_exit = !stay_open;
            }
            // ③ Demo from CLI (mirrors menu stay-open path).
            "demo" | "open" => {
                args.test_scene = TestScene::Visual;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // Fire / fire-VFX only. Combined sandbox stays on `sandbox` / `fireweather`.
            "vfx" => {
                args.test_scene = TestScene::Vfx;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            "sandbox" | "fireweather" => {
                args.test_scene = TestScene::VfxSandbox;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // Settlements and town growth. Empty town book may still be seeded. No VFX menu bootstrap.
            "city" => {
                args.test_scene = TestScene::City;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // Catalog pilots + massing silhouette (BUILD-READABILITY / studio bridge).
            "buildread" | "build_readability" | "readability" => {
                args.test_scene = TestScene::BuildReadability;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // Artist Studio "Run game test": one design on a small flat plot, nothing else.
            "studio" | "studio_plot" | "plot" => {
                args.test_scene = TestScene::StudioPlot;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // PLAYTEST-QUADRANT-WORLD-001: Standard 512² world; NW fire · NE build order · SE rain · SW reserved.
            "playquad" | "quadrant" | "quad" => {
                args.test_scene = TestScene::PlayQuad;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // PLAN-DAM-FLOOD-BENCHMARK-v1 DF-1 harness (`--scene dam` / `--scenario` alias).
            "dam" | "damflood" => {
                args.test_scene = TestScene::DamFlood;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
                args.scenario_path =
                    Some("assets/scenarios/tests/dam_flood_df1.scenario.ron".into());
            }
            // Water lab: eight rivers + barrier timeline (`tools/sim_review/water_lab.py` analyses the headless twin).
            "waterlab" | "water_lab" | "water" => {
                args.test_scene = TestScene::WaterLab;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
                args.scenario_path = Some("assets/scenarios/tests/water_lab.scenario.ron".into());
            }
            // Road lab: complex roads and traffic in the real game (`tools/sim_review/road_lab_game.py`).
            "roads" | "roadlab" | "road_lab" => {
                args.test_scene = TestScene::RoadLab;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
                args.scenario_path = Some("assets/scenarios/tests/road_lab.scenario.ron".into());
            }
            // WS-0 / PH-0: 1248² (~400 km², base tier) stress map — measure + multi-front content residual.
            "bigmap" | "big_map" => {
                args.test_scene = TestScene::BigMap;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // WS-0: 3424² (~3,000 km², large tier) sparse hugemap — paging content residual.
            "hugemap" | "huge_map" => {
                args.test_scene = TestScene::HugeMap;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            // Weather + atmosphere only. CLI name `subfx` (menu label: Weather + atmosphere).
            "subfx" => {
                args.test_scene = TestScene::SubFx;
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = false;
            }
            other => {
                bevy::log::warn!(
                    "Unknown --test mode {other:?}; isolation commands: \
                     `city`, `buildread`, `studio`, `vfx`, `subfx`, `playquad`, `dam`, `bigmap`, `hugemap`. \
                     Combined sandbox: `sandbox`/`fireweather`. \
                     Capture: `visual`. Also `frame`, `demo`, `unittest`, `weather`, `fire`, `atmosphere`."
                );
            }
        }
        }

        if let Some(path) = scenario {
            args.scenario_path = Some(path.clone());
            // `--scenario` alone boots the file session (DamFlood alias when path matches).
            if args.test_scene == TestScene::None {
                args.maneuver = DebugManeuver::DemoOpen;
                args.visual_auto_exit = !stay_open;
                if path.contains("dam_flood") || path.contains("dam_valley") {
                    args.test_scene = TestScene::DamFlood;
                } else {
                    args.test_scene = TestScene::Visual;
                }
            }
        }

        args
    }

    /// Legacy helper — prefer [`Self::from_cli`].
    #[must_use]
    pub fn from_test_cli_flag(raw: Option<String>, stay_open: bool) -> Self {
        Self::from_cli(raw, stay_open, None)
    }

    #[must_use]
    pub fn test_mode(&self) -> bool {
        self.test_scene != TestScene::None
    }

    /// True when CLI/menu `--test` would seed fire via harness (`apply_test_scene_fire_seeds`).
    ///
    /// **Debug fallback only** — forbidden as sole product fire proof (VSS-T2-001).
    /// Product paths: [`SpectatorEntryPath::Scenario`], [`SpectatorEntryPath::Save`],
    /// [`SpectatorEntryPath::Interactive`].
    #[must_use]
    pub fn harness_fire_is_debug_fallback(&self) -> bool {
        self.test_scene.seeds_fire_overlay()
    }

    /// Entry path when the active session is a CLI/menu test harness world.
    #[must_use]
    pub fn test_harness_entry_path(&self) -> Option<SpectatorEntryPath> {
        if self.test_mode() {
            Some(SpectatorEntryPath::Harness)
        } else {
            None
        }
    }

    #[must_use]
    pub fn full_capture_active(&self) -> bool {
        self.maneuver.writes_full_capture_proof() && self.test_scene == TestScene::Visual
    }

    /// P2-VFX-VISUAL-001 — tactical zoom + fire visibility loosened for visual proof / VfxSandbox.
    #[must_use]
    pub fn visual_tactical_vfx_proof(&self) -> bool {
        self.full_capture_active()
            || matches!(self.test_scene, TestScene::Visual | TestScene::VfxSandbox)
    }

    /// Tactical zoom on sim enter — proof capture / VfxSandbox only; interactive `--test demo` stays world-fit.
    #[must_use]
    pub fn sim_enter_uses_tactical_camera_zoom(&self) -> bool {
        match self.test_scene {
            TestScene::VfxSandbox => true,
            TestScene::Visual => self.full_capture_active(),
            _ => false,
        }
    }

    /// Disk analytics + stall spans + ECS inventory for `--test` harness runs.
    #[must_use]
    pub fn test_instrumentation_profile(&self) -> TestInstrumentationProfile {
        if !self.test_mode() {
            return TestInstrumentationProfile::default();
        }
        let frame_jsonl = matches!(
            self.test_scene,
            TestScene::Weather
                | TestScene::Fire
                | TestScene::Atmosphere
                | TestScene::Visual
                | TestScene::VfxSandbox
                | TestScene::City
                | TestScene::BuildReadability
                | TestScene::StudioPlot
                | TestScene::Vfx
                | TestScene::SubFx
                | TestScene::PlayQuad
                | TestScene::DamFlood
                | TestScene::WaterLab
                | TestScene::RoadLab
                | TestScene::BigMap
                | TestScene::HugeMap
        ) || self.full_capture_active();
        let flush_secs = if self.full_capture_active() { 2.0 } else { 5.0 };
        let frame_jsonl_stride = match self.test_scene {
            TestScene::Visual => 30,
            TestScene::VfxSandbox
            | TestScene::City
            | TestScene::BuildReadability
            | TestScene::StudioPlot
            | TestScene::Vfx
            | TestScene::SubFx
            | TestScene::PlayQuad
            | TestScene::DamFlood
            | TestScene::WaterLab
                | TestScene::RoadLab
            | TestScene::BigMap
            | TestScene::HugeMap => 10,
            TestScene::Weather | TestScene::Fire | TestScene::Atmosphere => 15,
            TestScene::None => 1,
        };
        let stall_spans = matches!(
            self.test_scene,
            TestScene::VfxSandbox
                | TestScene::City
                | TestScene::BuildReadability
                | TestScene::StudioPlot
                | TestScene::Vfx
                | TestScene::SubFx
                | TestScene::PlayQuad
                | TestScene::DamFlood
                | TestScene::WaterLab
                | TestScene::RoadLab
                | TestScene::BigMap
                | TestScene::HugeMap
                | TestScene::Weather
                | TestScene::Fire
                | TestScene::Atmosphere
        ) || self.full_capture_active();
        TestInstrumentationProfile {
            active: true,
            quiet_terminal: true,
            frame_jsonl,
            stall_spans,
            flush_secs,
            frame_jsonl_stride,
        }
    }
}

/// Auto instrumentation profile published when [`EngineLaunchArgs::test_mode`] is true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestInstrumentationProfile {
    pub active: bool,
    pub quiet_terminal: bool,
    pub frame_jsonl: bool,
    pub stall_spans: bool,
    pub flush_secs: f32,
    pub frame_jsonl_stride: u32,
}

impl Default for TestInstrumentationProfile {
    fn default() -> Self {
        Self {
            active: false,
            quiet_terminal: false,
            frame_jsonl: false,
            stall_spans: false,
            flush_secs: 5.0,
            frame_jsonl_stride: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::debug_maneuver::DebugManeuver;

    #[test]
    fn demo_open_uses_world_fit_camera_not_tactical_proof() {
        let a = EngineLaunchArgs::from_cli(Some("demo".into()), false, None);
        assert_eq!(a.maneuver, DebugManeuver::DemoOpen);
        assert_eq!(a.test_scene, TestScene::Visual);
        assert!(!a.full_capture_active());
        assert!(!a.sim_enter_uses_tactical_camera_zoom());
        let capture = EngineLaunchArgs::from_cli(Some("visual".into()), false, None);
        assert!(capture.sim_enter_uses_tactical_camera_zoom());
    }

    #[test]
    fn cli_scenario_overrides_dam_alias_path() {
        let dam = EngineLaunchArgs::from_cli(Some("dam".into()), false, None);
        assert_eq!(dam.test_scene, TestScene::DamFlood);
        assert!(dam.scenario_path.as_deref().is_some_and(|p| p.contains("dam_flood")));
        let override_path = "assets/scenarios/tests/custom.scenario.ron";
        let a = EngineLaunchArgs::from_cli_with_scenario(
            Some("dam".into()),
            false,
            None,
            Some(override_path.into()),
        );
        assert_eq!(a.test_scene, TestScene::DamFlood);
        assert_eq!(a.scenario_path.as_deref(), Some(override_path));
        let solo = EngineLaunchArgs::from_cli_with_scenario(
            None,
            false,
            None,
            Some("assets/scenarios/tests/dam_flood_df1.scenario.ron".into()),
        );
        assert_eq!(solo.test_scene, TestScene::DamFlood);
        assert!(solo.scenario_path.as_deref().is_some_and(|p| p.contains("dam_flood")));
    }

    #[test]
    fn cli_visual_maps_full_capture() {
        let a = EngineLaunchArgs::from_cli(Some("visual".into()), false, None);
        assert_eq!(a.test_scene, TestScene::Visual);
        assert_eq!(a.maneuver, DebugManeuver::FullCapture);
        assert!(a.visual_auto_exit);
        let b = EngineLaunchArgs::from_cli(Some("capture".into()), true, None);
        assert_eq!(b.maneuver, DebugManeuver::FullCapture);
        assert!(b.full_capture_active());
        assert!(!b.visual_auto_exit);
    }

    #[test]
    fn cli_frame_stays_open() {
        let a = EngineLaunchArgs::from_cli(Some("frame".into()), false, None);
        assert_eq!(a.maneuver, DebugManeuver::FrameScreen);
        assert!(!a.visual_auto_exit);
    }

    #[test]
    fn cli_unittest_fixture_path() {
        let a = EngineLaunchArgs::from_cli(
            Some("unittest".into()),
            false,
            Some("assets/fixtures/custom.ron".into()),
        );
        assert_eq!(a.maneuver, DebugManeuver::UnittestWorld);
        assert_eq!(
            a.unittest_fixture_path.as_deref(),
            Some("assets/fixtures/custom.ron")
        );
    }

    #[test]
    fn test_scene_menu_labels() {
        assert_eq!(TestScene::VfxSandbox.menu_label(), "Fire + weather + atmosphere");
        assert!(TestScene::VfxSandbox.seeds_fire_overlay());
        assert!(!TestScene::Weather.seeds_fire_overlay());
    }

    #[test]
    fn cli_vfx_sandbox_stays_open() {
        let vfx = EngineLaunchArgs::from_cli(Some("vfx".into()), false, None);
        assert_eq!(vfx.test_scene, TestScene::Vfx);
        assert_eq!(vfx.maneuver, DebugManeuver::DemoOpen);
        assert!(!vfx.visual_auto_exit);
        let sandbox = EngineLaunchArgs::from_cli(Some("sandbox".into()), false, None);
        let fireweather = EngineLaunchArgs::from_cli(Some("fireweather".into()), false, None);
        assert_eq!(sandbox.test_scene, TestScene::VfxSandbox);
        assert_eq!(fireweather.test_scene, TestScene::VfxSandbox);
        assert_eq!(sandbox.maneuver, DebugManeuver::DemoOpen);
        assert!(!sandbox.visual_auto_exit);
    }

    #[test]
    fn cli_buildread_maps_build_readability() {
        let br = EngineLaunchArgs::from_cli(Some("buildread".into()), false, None);
        assert_eq!(br.test_scene, TestScene::BuildReadability);
        assert_eq!(br.maneuver, DebugManeuver::DemoOpen);
        assert!(!br.visual_auto_exit);
        assert!(br.test_scene.seeds_build_readability());
        assert!(!br.test_scene.seeds_towns());
        assert!(!br.test_scene.seeds_fire_overlay());
        assert!(!br.test_scene.seeds_weather());
        assert!(!br.test_scene.seeds_atmosphere());
        assert!(!br.test_scene.menu_vfx_bootstrap());
        let alias = EngineLaunchArgs::from_cli(Some("readability".into()), false, None);
        assert_eq!(alias.test_scene, TestScene::BuildReadability);
    }

    #[test]
    fn cli_bigmap_and_hugemap_map_stress_scenes() {
        let big = EngineLaunchArgs::from_cli(Some("bigmap".into()), false, None);
        assert_eq!(big.test_scene, TestScene::BigMap);
        assert_eq!(big.maneuver, DebugManeuver::DemoOpen);
        assert!(!big.visual_auto_exit);
        assert_eq!(big.test_scene.stress_map_tiles(), Some(1248));
        assert!(big.test_scene.suppresses_town_book_seed());
        assert!(!big.test_scene.seeds_fire_overlay());
        let alias = EngineLaunchArgs::from_cli(Some("big_map".into()), false, None);
        assert_eq!(alias.test_scene, TestScene::BigMap);

        let huge = EngineLaunchArgs::from_cli(Some("hugemap".into()), false, None);
        assert_eq!(huge.test_scene, TestScene::HugeMap);
        assert_eq!(huge.test_scene.stress_map_tiles(), Some(3424));
        assert!(huge.test_instrumentation_profile().stall_spans);
        assert_eq!(huge.test_instrumentation_profile().frame_jsonl_stride, 10);
        let alias_h = EngineLaunchArgs::from_cli(Some("huge_map".into()), false, None);
        assert_eq!(alias_h.test_scene, TestScene::HugeMap);
    }

    #[test]
    fn cli_playquad_maps_quadrant_world() {
        for name in ["playquad", "quadrant", "quad", "PlayQuad"] {
            let a = EngineLaunchArgs::from_cli(Some(name.into()), false, None);
            assert_eq!(a.test_scene, TestScene::PlayQuad, "{name}");
            assert_eq!(a.maneuver, DebugManeuver::DemoOpen);
            assert!(!a.visual_auto_exit);
            assert!(!a.full_capture_active());
            assert!(!a.sim_enter_uses_tactical_camera_zoom());
        }
        let pq = TestScene::PlayQuad;
        assert!(pq.is_playquad());
        assert!(pq.seeds_fire_overlay() && pq.fire_seeds_in_quadrant());
        assert!(!pq.arms_fire_camera_focus(), "playquad keeps whole-map fit");
        assert!(TestScene::Fire.arms_fire_camera_focus() && TestScene::Visual.arms_fire_camera_focus());
        assert!(pq.seeds_weather());
        assert!(!pq.seeds_atmosphere());
        assert!(!pq.seeds_towns());
        assert!(pq.suppresses_town_book_seed());
        assert!(!pq.seeds_build_readability());
        assert_eq!(pq.isolation_world_seed(), Some(TestScene::PLAYQUAD_WORLD_SEED));
        assert!(pq.menu_vfx_bootstrap());
        assert_eq!(pq.menu_label(), "Play-test quadrant world");
    }

    #[test]
    fn isolation_scenes_start_without_faction_forces() {
        for scene in [
            TestScene::BuildReadability,
            TestScene::StudioPlot,
            TestScene::City,
            TestScene::Vfx,
            TestScene::SubFx,
            TestScene::Weather,
            TestScene::Fire,
            TestScene::Atmosphere,
            TestScene::WaterLab,
            TestScene::RoadLab,
        ] {
            assert!(!scene.seeds_faction_forces(), "{scene:?} must not spawn armies");
        }
        // Normal play and the multi-front / combat scenes keep them.
        for scene in [TestScene::None, TestScene::PlayQuad, TestScene::BigMap, TestScene::HugeMap] {
            assert!(scene.seeds_faction_forces(), "{scene:?} keeps the faction start");
        }
    }

    #[test]
    fn playquad_does_not_leak_into_buildread_or_other_scenes() {
        let br = TestScene::BuildReadability;
        assert!(!br.is_playquad() && !br.fire_seeds_in_quadrant());
        assert!(!br.seeds_fire_overlay());
        assert!(!br.seeds_weather());
        for scene in [
            TestScene::Fire,
            TestScene::Visual,
            TestScene::VfxSandbox,
            TestScene::Vfx,
            TestScene::SubFx,
            TestScene::City,
        ] {
            assert!(!scene.is_playquad());
            assert!(!scene.fire_seeds_in_quadrant());
        }
        // Frame layout test keeps its own tiny world (not playquad).
        let frame = EngineLaunchArgs::from_cli(Some("frame".into()), false, None);
        assert_eq!(frame.maneuver, DebugManeuver::FrameScreen);
        assert!(!frame.test_scene.is_playquad());
    }

    #[test]
    fn play_isolation_scenes_seed_only_their_stack() {
        let city = EngineLaunchArgs::from_cli(Some("city".into()), false, None);
        let vfx = EngineLaunchArgs::from_cli(Some("vfx".into()), false, None);
        let subfx = EngineLaunchArgs::from_cli(Some("subfx".into()), false, None);
        let sandbox = EngineLaunchArgs::from_cli(Some("sandbox".into()), false, None);

        assert_eq!(city.test_scene, TestScene::City);
        assert_eq!(city.maneuver, DebugManeuver::DemoOpen);
        assert!(!city.visual_auto_exit);
        assert!(!city.test_scene.seeds_fire_overlay());
        assert!(!city.test_scene.seeds_weather());
        assert!(!city.test_scene.seeds_atmosphere());
        assert!(city.test_scene.seeds_towns());
        assert!(!city.test_scene.suppresses_town_book_seed());
        assert!(!city.test_scene.menu_vfx_bootstrap());

        assert_eq!(vfx.test_scene, TestScene::Vfx);
        assert_eq!(vfx.maneuver, DebugManeuver::DemoOpen);
        assert!(!vfx.visual_auto_exit);
        assert!(vfx.test_scene.seeds_fire_overlay());
        assert!(!vfx.test_scene.seeds_weather());
        assert!(!vfx.test_scene.seeds_atmosphere());
        assert!(!vfx.test_scene.seeds_towns());
        assert!(vfx.test_scene.suppresses_town_book_seed());

        assert_eq!(subfx.test_scene, TestScene::SubFx);
        assert_eq!(subfx.test_scene.menu_label(), "Weather + atmosphere");
        assert_eq!(subfx.maneuver, DebugManeuver::DemoOpen);
        assert!(!subfx.visual_auto_exit);
        assert!(subfx.test_scene.seeds_weather());
        assert!(subfx.test_scene.seeds_atmosphere());
        assert!(!subfx.test_scene.seeds_fire_overlay());
        assert!(!subfx.test_scene.seeds_towns());
        assert!(subfx.test_scene.suppresses_town_book_seed());

        assert_eq!(sandbox.test_scene, TestScene::VfxSandbox);
        assert!(sandbox.test_scene.seeds_fire_overlay());
        assert!(sandbox.test_scene.seeds_weather());
        assert!(sandbox.test_scene.seeds_atmosphere());

        let city_seed = city.test_scene.isolation_world_seed();
        let vfx_seed = vfx.test_scene.isolation_world_seed();
        let subfx_seed = subfx.test_scene.isolation_world_seed();
        assert!(city_seed.is_some() && vfx_seed.is_some() && subfx_seed.is_some());
        assert_ne!(city_seed, vfx_seed);
        assert_ne!(vfx_seed, subfx_seed);
        assert_ne!(city_seed, subfx_seed);
    }

    #[test]
    fn cli_city_stays_open_like_vfx() {
        let city = EngineLaunchArgs::from_cli(Some("city".into()), false, None);
        let vfx = EngineLaunchArgs::from_cli(Some("vfx".into()), false, None);
        assert_eq!(city.test_scene, TestScene::City);
        assert_eq!(city.maneuver, DebugManeuver::DemoOpen);
        assert_eq!(city.maneuver, vfx.maneuver);
        assert!(!city.visual_auto_exit);
        assert_eq!(city.visual_auto_exit, vfx.visual_auto_exit);
        assert!(city.test_mode());
        assert!(!city.test_scene.seeds_fire_overlay());
        assert!(!city.sim_enter_uses_tactical_camera_zoom());
    }

    #[test]
    fn cli_atmosphere_maps() {
        let a = EngineLaunchArgs::from_cli(Some("atmosphere".into()), false, None);
        assert_eq!(a.test_scene, TestScene::Atmosphere);
        assert!(a.test_mode());
    }

    #[test]
    fn harness_fire_seeds_are_debug_fallback_not_product_proof() {
        let fire = EngineLaunchArgs::from_cli(Some("fire".into()), false, None);
        assert!(fire.harness_fire_is_debug_fallback());
        assert_eq!(
            fire.test_harness_entry_path(),
            Some(SpectatorEntryPath::Harness)
        );
        let weather = EngineLaunchArgs::from_cli(Some("weather".into()), false, None);
        assert!(!weather.harness_fire_is_debug_fallback());
        assert_eq!(weather.test_harness_entry_path(), Some(SpectatorEntryPath::Harness));
        let default = EngineLaunchArgs::default();
        assert!(!default.harness_fire_is_debug_fallback());
        assert_eq!(default.test_harness_entry_path(), None);
    }

    #[test]
    fn test_instrumentation_profile_demo_no_stall_spans() {
        let a = EngineLaunchArgs::from_cli(Some("demo".into()), false, None);
        let p = a.test_instrumentation_profile();
        assert!(p.active);
        assert!(p.quiet_terminal);
        assert!(!p.stall_spans, "P3-C: demo uses disk witness only — no implicit STALL spans");
    }

    #[test]
    fn test_instrumentation_profile_visual_full_capture_stall_spans() {
        let a = EngineLaunchArgs::from_cli(Some("visual".into()), false, None);
        assert!(a.full_capture_active());
        assert!(a.test_instrumentation_profile().stall_spans);
    }

    #[test]
    fn test_instrumentation_profile_vfx() {
        let a = EngineLaunchArgs::from_cli(Some("vfx".into()), false, None);
        let p = a.test_instrumentation_profile();
        assert!(p.active);
        assert!(p.quiet_terminal);
        assert!(p.frame_jsonl);
        assert!(p.stall_spans);
    }

    #[test]
    fn test_instrumentation_profile_visual_flush() {
        let a = EngineLaunchArgs::from_cli(Some("visual".into()), false, None);
        assert!((a.test_instrumentation_profile().flush_secs - 2.0).abs() < f32::EPSILON);
    }
}
