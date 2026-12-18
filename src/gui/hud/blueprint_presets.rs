//! Build tray controls for session and imported blueprints.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use crate::construction::{
    BlueprintPresetSelection, ConstructionQueueIntent, PendingBuildBlueprint,
    PendingConstructionQueue, PendingEntryKind, SessionBlueprintPresets,
};
use crate::engine::states::BaseState;
use crate::gui::style::widgets::{spawn_button, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::io::save::WaveSImportedBlueprints;

use super::context_tray::{ContextTrayBodyRoot, ContextTrayState, ContextTrayTab};
use super::panel_state::HudPanelState;

pub(super) struct BlueprintPresetsPlugin;

impl Plugin for BlueprintPresetsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PresetBrowser>()
            .add_observer(activate_preset_control)
            .add_systems(Update, sync_preset_controls.run_if(in_simulation_or_editor));
    }
}

#[derive(Resource, Default)]
struct PresetBrowser {
    cursor: Option<usize>,
}

#[derive(Component, PartialEq, Eq)]
struct PresetControls {
    capture: Option<PendingBuildBlueprint>,
    viewed: Option<BlueprintPresetSelection>,
    cursor: Option<usize>,
    count: usize,
}

#[derive(Component)]
enum PresetAction {
    Capture,
    Browse,
    Previous,
    Next,
    Queue,
    Cancel,
}

fn tray_open(tray: &ContextTrayState) -> bool {
    tray.active_tab == ContextTrayTab::Build
        && matches!(
            tray.panel_state,
            HudPanelState::Expanded | HudPanelState::Pinned
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::{
        apply_construction_queue_intents, ActiveBuildTool, BuildGhostState, BuildStripState,
    };
    use crate::strategic::{BuildSiteTile, FootprintTiles, LayerType, SiteArchetype};

    #[test]
    fn blueprint_preset_cancel_and_single_apply_through_queue_owner() {
        let original = PendingBuildBlueprint {
            kind: PendingEntryKind::BuildSite,
            label: "Warehouse".into(),
            archetype: SiteArchetype::Factory,
            origin: BuildSiteTile { x: 8, z: 3 },
            footprint: FootprintTiles { width: 2, depth: 4 },
            layer: LayerType::Surface,
            rotation_quarter_turns: 3,
            mirror_x: true,
            approved: true,
            catalog_id: Some("warehouse".into()),
        };
        let mut app = App::new();
        app.insert_resource(State::new(BaseState::Simulation))
            .insert_resource(ContextTrayState {
                active_tab: ContextTrayTab::Build,
                panel_state: HudPanelState::Expanded,
                ..default()
            })
            .insert_resource(PendingConstructionQueue {
                entries: vec![original.clone()],
            })
            .init_resource::<SessionBlueprintPresets>()
            .init_resource::<PresetBrowser>()
            .init_resource::<BuildGhostState>()
            .init_resource::<ActiveBuildTool>()
            .init_resource::<BuildStripState>()
            .add_message::<ConstructionQueueIntent>()
            .add_observer(activate_preset_control)
            .add_systems(Update, apply_construction_queue_intents);
        let world = app.world_mut();
        let root = world
            .spawn(PresetControls {
                capture: Some(original.clone()),
                viewed: None,
                cursor: None,
                count: 0,
            })
            .id();
        let capture = world.spawn((PresetAction::Capture, ChildOf(root))).id();
        world.trigger(Activate { entity: capture });
        world.trigger(Activate { entity: capture });
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world.resource::<PendingConstructionQueue>().entries,
            vec![original.clone()]
        );
        let mut saved = original;
        saved.approved = false;
        assert_eq!(
            world.resource::<SessionBlueprintPresets>().entries(),
            &[saved.clone()]
        );
        world.resource_mut::<PendingConstructionQueue>().clear();
        world.entity_mut(root).insert(PresetControls {
            capture: None,
            viewed: Some(BlueprintPresetSelection::Session(saved.clone())),
            cursor: Some(0),
            count: 1,
        });
        let cancel = world.spawn((PresetAction::Cancel, ChildOf(root))).id();
        let apply = world.spawn((PresetAction::Queue, ChildOf(root))).id();
        world.resource_mut::<PresetBrowser>().cursor = Some(0);
        world.trigger(Activate { entity: cancel });
        world.trigger(Activate { entity: apply });
        app.update();
        let world = app.world_mut();
        assert!(world
            .resource::<PendingConstructionQueue>()
            .entries
            .is_empty());
        assert_eq!(
            world.resource::<SessionBlueprintPresets>().entries(),
            &[saved.clone()]
        );
        world.resource_mut::<PresetBrowser>().cursor = Some(0);
        world.trigger(Activate { entity: apply });
        world.trigger(Activate { entity: apply });
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<PendingConstructionQueue>().entries,
            vec![saved]
        );
    }
}

fn activate_preset_control(
    event: On<Activate>,
    actions: Query<(&PresetAction, &ChildOf)>,
    controls: Query<&PresetControls>,
    state: Res<State<BaseState>>,
    tray: Res<ContextTrayState>,
    mut browser: ResMut<PresetBrowser>,
    mut intents: MessageWriter<ConstructionQueueIntent>,
) {
    if !in_simulation_or_editor(state) || !tray_open(&tray) {
        return;
    }
    let Ok((action, parent)) = actions.get(event.entity) else {
        return;
    };
    let Ok(controls) = controls.get(parent.parent()) else {
        return;
    };
    match action {
        PresetAction::Capture => {
            if let Some(entry) = controls.capture.clone() {
                intents.write(ConstructionQueueIntent::CaptureBlueprintPreset(entry));
            }
        }
        PresetAction::Browse if controls.count > 0 => browser.cursor = Some(0),
        PresetAction::Previous => {
            browser.cursor = browser.cursor.map(|index| index.saturating_sub(1));
        }
        PresetAction::Next if controls.count > 0 => {
            browser.cursor = browser
                .cursor
                .map(|index| (index + 1).min(controls.count - 1));
        }
        PresetAction::Queue if browser.cursor == controls.cursor => {
            if let Some(selection) = controls.viewed.clone() {
                browser.cursor = None;
                intents.write(ConstructionQueueIntent::QueueBlueprintPreset(selection));
            }
        }
        PresetAction::Cancel => browser.cursor = None,
        _ => {}
    }
}

fn sync_preset_controls(
    mut commands: Commands,
    tray: Res<ContextTrayState>,
    parents: Query<Entity, With<ContextTrayBodyRoot>>,
    mut browser: ResMut<PresetBrowser>,
    pending: Option<Res<PendingConstructionQueue>>,
    stores: (
        Res<SessionBlueprintPresets>,
        Option<Res<WaveSImportedBlueprints>>,
    ),
    roots: Query<(Entity, &PresetControls)>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
) {
    let parent = parents.iter().next().filter(|_| tray_open(&tray));
    let (Some(parent), (Some(palette), Some(mono)), Some(pending)) = (parent, style, pending)
    else {
        browser.cursor = None;
        for (entity, _) in &roots {
            commands.entity(entity).despawn();
        }
        return;
    };
    let (local, imported) = stores;
    let local = local.entries();
    let imported = imported
        .as_ref()
        .and_then(|store| store.collection.as_ref())
        .map_or(&[][..], |collection| collection.presets.as_slice());
    let count = local.len() + imported.len();
    let cursor = browser
        .cursor
        .filter(|_| count > 0)
        .map(|index| index.min(count - 1));
    browser.cursor = cursor;
    let viewed = cursor.and_then(|index| {
        if let Some(entry) = local.get(index) {
            Some(BlueprintPresetSelection::Session(entry.clone()))
        } else {
            imported
                .get(index - local.len())
                .cloned()
                .map(BlueprintPresetSelection::Imported)
        }
    });
    let capture = pending
        .entries
        .iter()
        .rev()
        .find(|entry| entry.kind == PendingEntryKind::BuildSite)
        .cloned();
    let model = PresetControls {
        capture,
        viewed,
        cursor,
        count,
    };
    for (entity, current) in &roots {
        if current == &model {
            return;
        }
        commands.entity(entity).despawn();
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    let detail = model.viewed.as_ref().map(|entry| match entry {
        BlueprintPresetSelection::Session(entry) => format!(
            "{:?} · {},{} · {}×{}",
            entry.archetype,
            entry.origin.x,
            entry.origin.z,
            entry.footprint.width,
            entry.footprint.depth
        ),
        BlueprintPresetSelection::Imported(entry) => format!(
            "{} · {},{} · {}×{}",
            entry.label,
            entry.origin_x,
            entry.origin_z,
            entry.footprint_width,
            entry.footprint_depth
        ),
    });
    let capture_label = model.capture.as_ref().map(|entry| {
        format!(
            "Capture {:?} at {},{}",
            entry.archetype, entry.origin.x, entry.origin.z
        )
    });
    commands
        .spawn((
            model,
            ChildOf(parent),
            Node {
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(GAP),
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|row| {
            let button = UiButton::new(UiButtonVariant::Normal);
            if let (Some(index), Some(detail)) = (cursor, detail) {
                spawn_button(
                    row,
                    &kit,
                    "Previous",
                    button.disabled(index == 0),
                    PresetAction::Previous,
                );
                spawn_button(
                    row,
                    &kit,
                    "Next",
                    button.disabled(index + 1 == count),
                    PresetAction::Next,
                );
                row.spawn((
                    Text::new(detail),
                    kit.text_font(FONT_SMALL),
                    TextColor(palette.bevy_primary_text()),
                ));
                spawn_button(row, &kit, "Add to queue", button, PresetAction::Queue);
                spawn_button(row, &kit, "Cancel", button, PresetAction::Cancel);
            } else {
                if let Some(label) = capture_label {
                    spawn_button(row, &kit, &label, button, PresetAction::Capture);
                }
                spawn_button(
                    row,
                    &kit,
                    &format!("Blueprints ({count})"),
                    button.disabled(count == 0),
                    PresetAction::Browse,
                );
            }
        });
}
