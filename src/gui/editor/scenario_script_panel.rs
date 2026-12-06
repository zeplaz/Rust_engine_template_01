//! **Wave 2–4** — scenario script panel (Editor / map-editor chrome).
//!
//! Bevy body lives on [`crate::gui::editor::map_editor::MapEditorBevyShell`]
//! (palette | minimap | scenario). Hotkey: [`InputBindings::toggle_scenario_script_panel`] (F10).
//! Spec: `prompts/guides/scenario_campaign_scripted_tools_runbook_v1.md`.

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::gui::InputBindings;
use crate::scenario::script_host::{EngineScriptHost, ScenarioExecutionState};
use crate::scenario::ScenarioFileV1;

const RUNBOOK_PATH: &str = "prompts/guides/scenario_campaign_scripted_tools_runbook_v1.md";

#[derive(Resource, Debug, Clone)]
pub struct ScenarioScriptPanelState {
    /// Path relative to crate root or absolute (e.g. `assets/scenarios/tests/minimal_wave1.scenario.ron`).
    pub file_path: String,
    pub status_line: String,
    pub autoscroll_log: bool,
    /// Window visibility: hotkey + palette can reopen.
    pub window_open: bool,
    /// **Editor — Scenario tools** anchor (map-editor session only).
    pub tools_entry_visible: bool,
    /// Wave 4+: camera / overlay focus for selected objective id.
    pub inspector_focus_id: Option<String>,
}

impl Default for ScenarioScriptPanelState {
    fn default() -> Self {
        Self {
            file_path: "assets/scenarios/tests/minimal_wave1.scenario.ron".into(),
            status_line: String::new(),
            autoscroll_log: true,
            window_open: false,
            tools_entry_visible: true,
            inspector_focus_id: None,
        }
    }
}

pub fn toggle_scenario_script_panel_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<InputBindings>,
    mut panel: ResMut<ScenarioScriptPanelState>,
) {
    if keys.just_pressed(bindings.toggle_scenario_script_panel) {
        panel.window_open = !panel.window_open;
        if panel.window_open && panel.status_line.is_empty() {
            panel.status_line = format!("runbook: {RUNBOOK_PATH}");
        }
    }
}

/// Folder the **Next file** button cycles through (crate-root relative).
const SCENARIO_DIR: &str = "assets/scenarios/tests";
const SCENARIO_SUFFIX: &str = ".scenario.ron";

/// Request from the scenario panel buttons; drained by [`scenario_script_panel_apply_requests`],
/// the only system that drives [`EngineScriptHost`] from the panel.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenarioScriptPanelRequest {
    /// Cycle [`ScenarioScriptPanelState::file_path`] to the next `*.scenario.ron` in [`SCENARIO_DIR`].
    NextFile,
    /// Parse the file and hand it to the host, paused (Run starts it).
    Load,
    /// Start / resume the loaded scenario; re-queues all steps after it completed.
    Run,
    Stop,
}

fn resolve_scenario_path(path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(p)
    }
}

/// Next path after `current` in sorted `paths` (wraps); first entry when `current` is not listed.
pub(crate) fn next_scenario_path(paths: &[String], current: &str) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let next = paths
        .iter()
        .position(|p| p == current)
        .map_or(0, |i| (i + 1) % paths.len());
    Some(paths[next].clone())
}

fn list_scenario_files() -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(resolve_scenario_path(SCENARIO_DIR)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = dir
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(SCENARIO_SUFFIX))
        .map(|name| format!("{SCENARIO_DIR}/{name}"))
        .collect();
    out.sort();
    out
}

fn read_scenario_file(path: &str) -> std::result::Result<ScenarioFileV1, String> {
    let full = resolve_scenario_path(path);
    let text = std::fs::read_to_string(&full).map_err(|e| format!("read {}: {e}", full.display()))?;
    ron::from_str::<ScenarioFileV1>(&text).map_err(|e| format!("parse {path}: {e}"))
}

/// One status line for the panel, from the host's state.
pub(crate) fn scenario_host_status_line(host: &EngineScriptHost) -> String {
    if let Some(err) = &host.last_error {
        return format!("failed: {}", err.lines().next().unwrap_or_default());
    }
    let Some(script) = &host.active_script else {
        return "no scenario loaded".into();
    };
    let total = script.steps.len();
    let done = total.saturating_sub(host.pending_steps.len());
    let state = if host.running {
        "running"
    } else if host.current_state == ScenarioExecutionState::Completed {
        "completed"
    } else if done == 0 {
        "loaded"
    } else {
        "stopped"
    };
    format!("{state} '{}' · step {done}/{total}", script.metadata.display_name)
}

/// Drain panel requests into [`EngineScriptHost`]. Read / parse errors go to the status line;
/// host-derived status comes from [`sync_scenario_panel_status_from_host`].
pub fn scenario_script_panel_apply_requests(
    mut requests: MessageReader<ScenarioScriptPanelRequest>,
    mut panel: ResMut<ScenarioScriptPanelState>,
    mut host: ResMut<EngineScriptHost>,
) {
    for req in requests.read() {
        match req {
            ScenarioScriptPanelRequest::NextFile => {
                match next_scenario_path(&list_scenario_files(), &panel.file_path) {
                    Some(path) => {
                        panel.file_path = path;
                        panel.status_line = "file picked — Load to read it".into();
                    }
                    None => panel.status_line = format!("no {SCENARIO_SUFFIX} files in {SCENARIO_DIR}"),
                }
            }
            ScenarioScriptPanelRequest::Load => match read_scenario_file(&panel.file_path) {
                Ok(file) => {
                    host.load_script(file);
                    host.stop();
                }
                Err(e) => panel.status_line = format!("load failed: {e}"),
            },
            ScenarioScriptPanelRequest::Run => {
                if host.active_script.is_none() {
                    panel.status_line = "no scenario loaded — Load first".into();
                } else if host.pending_steps.is_empty() {
                    host.restart_from_active();
                } else {
                    host.resume();
                }
            }
            ScenarioScriptPanelRequest::Stop => {
                if host.running {
                    host.stop();
                }
            }
        }
    }
}

/// Shell button → [`ScenarioScriptPanelRequest`].
#[derive(Component, Clone, Copy)]
pub struct ScenarioScriptPanelPick(pub ScenarioScriptPanelRequest);

pub fn scenario_script_panel_pick_system(
    q: Query<
        (&crate::gui::DeprecatedInteraction, &ScenarioScriptPanelPick),
        Changed<crate::gui::DeprecatedInteraction>,
    >,
    mut requests: MessageWriter<ScenarioScriptPanelRequest>,
) {
    for (interaction, pick) in &q {
        if *interaction == crate::gui::DeprecatedInteraction::Pressed {
            requests.write(pick.0);
        }
    }
}

/// Mirror host state into the panel status line when the host changes.
pub fn sync_scenario_panel_status_from_host(
    host: Res<EngineScriptHost>,
    mut panel: ResMut<ScenarioScriptPanelState>,
) {
    let line = scenario_host_status_line(&host);
    if panel.status_line != line {
        panel.status_line = line;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = "assets/scenarios/tests/minimal_wave1.scenario.ron";

    fn panel_app() -> App {
        let mut app = App::new();
        app.add_message::<ScenarioScriptPanelRequest>()
            .init_resource::<EngineScriptHost>()
            .insert_resource(ScenarioScriptPanelState {
                file_path: MINIMAL.into(),
                ..default()
            })
            .add_systems(
                Update,
                (
                    scenario_script_panel_apply_requests,
                    sync_scenario_panel_status_from_host
                        .run_if(resource_changed::<EngineScriptHost>),
                )
                    .chain(),
            );
        app.update();
        app
    }

    fn send(app: &mut App, req: ScenarioScriptPanelRequest) {
        app.world_mut().write_message(req);
        app.update();
    }

    fn host(app: &App) -> &EngineScriptHost {
        app.world().resource::<EngineScriptHost>()
    }

    fn status(app: &App) -> String {
        app.world().resource::<ScenarioScriptPanelState>().status_line.clone()
    }

    #[test]
    fn load_parks_scenario_then_run_and_stop_drive_the_host() {
        let mut app = panel_app();
        send(&mut app, ScenarioScriptPanelRequest::Load);
        assert!(host(&app).active_script.is_some(), "status: {}", status(&app));
        assert!(!host(&app).running, "Load must not start the scenario");
        assert!(!host(&app).pending_steps.is_empty());
        assert!(status(&app).starts_with("loaded"), "{}", status(&app));

        send(&mut app, ScenarioScriptPanelRequest::Run);
        assert!(host(&app).running);
        assert!(status(&app).starts_with("running"), "{}", status(&app));

        send(&mut app, ScenarioScriptPanelRequest::Stop);
        assert!(!host(&app).running);
        assert_eq!(host(&app).current_state, ScenarioExecutionState::Idle);
    }

    #[test]
    fn run_without_load_reports_and_leaves_host_idle() {
        let mut app = panel_app();
        send(&mut app, ScenarioScriptPanelRequest::Run);
        assert!(!host(&app).running);
        assert!(status(&app).contains("Load first"), "{}", status(&app));
    }

    #[test]
    fn run_after_completion_requeues_all_steps() {
        let mut app = panel_app();
        send(&mut app, ScenarioScriptPanelRequest::Load);
        let total = host(&app).active_script.as_ref().unwrap().steps.len();
        {
            let mut h = app.world_mut().resource_mut::<EngineScriptHost>();
            h.pending_steps.clear();
            h.current_state = ScenarioExecutionState::Completed;
        }
        send(&mut app, ScenarioScriptPanelRequest::Run);
        assert!(host(&app).running);
        assert_eq!(host(&app).pending_steps.len(), total);
    }

    #[test]
    fn load_missing_file_reports_error_without_touching_host() {
        let mut app = panel_app();
        app.world_mut()
            .resource_mut::<ScenarioScriptPanelState>()
            .file_path = "assets/scenarios/tests/does_not_exist.scenario.ron".into();
        send(&mut app, ScenarioScriptPanelRequest::Load);
        assert!(host(&app).active_script.is_none());
        assert!(status(&app).starts_with("load failed"), "{}", status(&app));
    }

    #[test]
    fn next_file_cycles_and_wraps() {
        let paths = vec!["a".to_string(), "b".to_string()];
        assert_eq!(next_scenario_path(&paths, "a").as_deref(), Some("b"));
        assert_eq!(next_scenario_path(&paths, "b").as_deref(), Some("a"));
        assert_eq!(next_scenario_path(&paths, "zzz").as_deref(), Some("a"));
        assert_eq!(next_scenario_path(&[], "a"), None);
        assert!(list_scenario_files().iter().any(|p| p == MINIMAL));
    }
}
