//! Play growth approve panel (PROC-OG-3): Approve / Reject waiting proposals and cycle
//! per-district AutoBuildPolicy from the Build tray surface.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::construction::PendingConstructionQueue;
use crate::gui::style::widgets::{spawn_button, UiButton, UiButtonVariant, UiKit, FONT_SMALL, GAP};
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;
use crate::gui::DeprecatedInteraction;
use crate::strategic::settlement::{
    approve_top_waiting_growth_proposal, cycle_district_auto_build_policy,
    reject_top_waiting_growth_proposal, AutoBuildPolicy, AutoBuildPolicyBook, DistrictBook,
    GrowthProposalQueue, TownBook,
};

use super::context_tray::{ContextTrayState, ContextTrayTab};
use super::panel_state::HudPanelState;

pub struct GrowthApprovePanelPlugin;

impl Plugin for GrowthApprovePanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                sync_growth_approve_panel_system,
                growth_approve_button_click_system,
                growth_reject_button_click_system,
                growth_policy_button_click_system,
            )
                .run_if(in_simulation_or_editor),
        );
    }
}

#[derive(Component)]
pub struct GrowthApprovePanelRoot;

#[derive(Component)]
pub struct GrowthApprovePanelText;

#[derive(Component)]
pub struct GrowthApproveButton;

#[derive(Component)]
pub struct GrowthRejectButton;

#[derive(Component)]
pub struct GrowthPolicyCycleButton;

fn panel_should_show(
    tray: &ContextTrayState,
    queue: &GrowthProposalQueue,
    policy: &AutoBuildPolicyBook,
) -> bool {
    if tray.active_tab != ContextTrayTab::Build {
        return false;
    }
    if matches!(tray.panel_state, HudPanelState::Collapsed) {
        return false;
    }
    if !queue.proposals.is_empty() {
        return true;
    }
    policy
        .by_district
        .values()
        .any(|p| *p == AutoBuildPolicy::Manual)
}

fn focus_district_id(
    towns: &TownBook,
    districts: &DistrictBook,
    queue: &GrowthProposalQueue,
) -> Option<crate::strategic::settlement::DistrictId> {
    if let Some(p) = queue
        .proposals
        .iter()
        .max_by(|a, b| {
            a.priority
                .partial_cmp(&b.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    {
        return Some(p.district_id.clone());
    }
    let town_id = towns.default_town.as_ref()?;
    districts
        .districts
        .values()
        .filter(|d| d.town_id == *town_id)
        .map(|d| d.id.clone())
        .min_by(|a, b| a.0.cmp(&b.0))
}

fn panel_body(
    queue: &GrowthProposalQueue,
    policy: &AutoBuildPolicyBook,
    district: Option<&crate::strategic::settlement::DistrictId>,
) -> String {
    let waiting = queue.proposals.len();
    let top = queue
        .proposals
        .iter()
        .max_by(|a, b| {
            a.priority
                .partial_cmp(&b.priority)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|p| format!("{} @ {},{}", p.archetype_id.0, p.anchor_tile.x, p.anchor_tile.y))
        .unwrap_or_else(|| "—".into());
    let policy_label = district
        .and_then(|id| policy.by_district.get(id).copied())
        .unwrap_or(AutoBuildPolicy::AutoAll)
        .label();
    format!("GROWTH  ·  waiting {waiting}\nnext {top}\npolicy {policy_label}")
}

#[allow(clippy::too_many_arguments)]
fn sync_growth_approve_panel_system(
    mut commands: Commands,
    tray: Res<ContextTrayState>,
    queue: Option<Res<GrowthProposalQueue>>,
    policy: Option<Res<AutoBuildPolicyBook>>,
    towns: Option<Res<TownBook>>,
    districts: Option<Res<DistrictBook>>,
    roots: Query<Entity, With<GrowthApprovePanelRoot>>,
    mut texts: Query<&mut Text, With<GrowthApprovePanelText>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
) {
    let (Some(queue), Some(policy), Some(towns), Some(districts), (Some(palette), Some(mono))) =
        (queue, policy, towns, districts, style)
    else {
        return;
    };
    let show = panel_should_show(&tray, &queue, &policy);
    if !show {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    let district = focus_district_id(&towns, &districts, &queue);
    let body = panel_body(&queue, &policy, district.as_ref());
    if roots.iter().next().is_some() {
        for mut text in &mut texts {
            if text.0 != body {
                text.0.clone_from(&body);
            }
        }
        return;
    }
    let kit = UiKit::new(&palette, mono.0.clone());
    commands
        .spawn((
            GrowthApprovePanelRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(180.0),
                width: Val::Px(280.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(palette.bevy_hud_panel_fill()),
            BorderColor::all(palette.bevy_border_subtle()),
            FocusPolicy::Block,
            ZIndex(40),
        ))
        .with_children(|root| {
            root.spawn((
                GrowthApprovePanelText,
                Text::new(body),
                kit.text_font(FONT_SMALL),
                TextColor(palette.bevy_primary_text()),
            ));
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(GAP),
                ..default()
            })
            .with_children(|row| {
                spawn_button(
                    row,
                    &kit,
                    "Approve",
                    UiButton::new(UiButtonVariant::Primary),
                    GrowthApproveButton,
                );
                spawn_button(
                    row,
                    &kit,
                    "Reject",
                    UiButton::new(UiButtonVariant::Normal),
                    GrowthRejectButton,
                );
                spawn_button(
                    row,
                    &kit,
                    "Policy",
                    UiButton::new(UiButtonVariant::Normal),
                    GrowthPolicyCycleButton,
                );
            });
        });
}

fn growth_approve_button_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<GrowthApproveButton>)>,
    mut queue: Option<ResMut<GrowthProposalQueue>>,
    mut pending: Option<ResMut<PendingConstructionQueue>>,
) {
    if !q.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    let (Some(queue), Some(pending)) = (queue.as_mut(), pending.as_mut()) else {
        return;
    };
    let _ = approve_top_waiting_growth_proposal(queue, pending);
}

fn growth_reject_button_click_system(
    q: Query<&DeprecatedInteraction, (Changed<DeprecatedInteraction>, With<GrowthRejectButton>)>,
    mut queue: Option<ResMut<GrowthProposalQueue>>,
) {
    if !q.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    let Some(queue) = queue.as_mut() else {
        return;
    };
    let _ = reject_top_waiting_growth_proposal(queue);
}

fn growth_policy_button_click_system(
    q: Query<
        &DeprecatedInteraction,
        (Changed<DeprecatedInteraction>, With<GrowthPolicyCycleButton>),
    >,
    towns: Option<Res<TownBook>>,
    districts: Option<Res<DistrictBook>>,
    queue: Option<Res<GrowthProposalQueue>>,
    mut policy: Option<ResMut<AutoBuildPolicyBook>>,
) {
    if !q.iter().any(|i| *i == DeprecatedInteraction::Pressed) {
        return;
    }
    let (Some(towns), Some(districts), Some(queue), Some(policy)) =
        (towns, districts, queue, policy.as_mut())
    else {
        return;
    };
    let Some(district) = focus_district_id(&towns, &districts, &queue) else {
        return;
    };
    let _ = cycle_district_auto_build_policy(policy, &district);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_hidden_when_build_collapsed() {
        let tray = ContextTrayState {
            panel_state: HudPanelState::Collapsed,
            active_tab: ContextTrayTab::Build,
        };
        let queue = GrowthProposalQueue::default();
        let policy = AutoBuildPolicyBook::default();
        assert!(!panel_should_show(&tray, &queue, &policy));
    }
}
