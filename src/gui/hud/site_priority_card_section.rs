//! Delivery-priority section of the site card: a 15-segment bar (click a segment to set it) with
//! − / + steps, the priority's name, and the share of trucks it draws among sites waiting for
//! deliveries. Presentation only: reads the order snapshot, writes one
//! [`LogisticsOrderCommand::SetSitePriority`] request per click; the order sim owns the value.

use bevy::prelude::*;

use crate::economy::logistics::orders::model::{SiteId, SITE_PRIORITY_DEFAULT, SITE_PRIORITY_MAX, SITE_PRIORITY_MIN};
use crate::economy::logistics::orders::plugin::{LogisticsOrderRequest, LogisticsOrderSiteId, LogisticsOrdersSnapshotRes};
use crate::economy::logistics::orders::sim::LogisticsOrderCommand;
use crate::economy::logistics::orders::snapshot::LogisticsOrdersSnapshot;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::logistics_orders_panel::{priority_share_fraction, receiving_sites};
use crate::gui::style::widgets::{spawn_button, spawn_section_header, UiButton, UiButtonVariant, UiKit, UiTooltip, FONT_SMALL, GAP};
use crate::gui::DeprecatedInteraction;

#[derive(Component)]
pub struct SitePrioritySection(pub SiteId);

#[derive(Component)]
pub struct SitePriorityText;

/// A priority control: a bar segment (`Set`) or a step button.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SitePriorityButton {
    Set(u8),
    Step(i8),
}

/// Player word for a priority value.
#[must_use]
pub fn site_priority_name(p: u8) -> &'static str {
    match p {
        0..=3 => "last",
        4..=6 => "low",
        7..=9 => "normal",
        10..=12 => "high",
        _ => "first",
    }
}

/// Readout under the bar.
#[must_use]
pub fn site_priority_line(snap: &LogisticsOrdersSnapshot, site: SiteId) -> String {
    let Some(row) = snap.site(site) else {
        return "Delivery priority unavailable".to_owned();
    };
    let p = row.priority;
    let waiting = receiving_sites(snap, row.owner);
    let tail = if waiting.iter().any(|s| s.id == site) {
        format!(
            "about {:.0}% of trucks among {} waiting",
            priority_share_fraction(&waiting, site) * 100.0,
            crate::gui::style::widgets::counted(waiting.len(), "site")
        )
    } else {
        "applies when this site waits for deliveries".to_owned()
    };
    format!("Priority {p} / {SITE_PRIORITY_MAX} · {} · {tail}", site_priority_name(p))
}

fn focused_site(focus: &HudLogisticsFocus, ids: &Query<&LogisticsOrderSiteId>, snap: &LogisticsOrdersSnapshot) -> Option<SiteId> {
    let id = ids.get(focus.tracked_entity?).ok()?.0;
    snap.site(id).map(|s| s.id)
}

/// Spawn / remove / refresh the priority section inside the site card.
#[allow(clippy::too_many_arguments)]
pub fn sync_site_priority_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    ids: Query<&LogisticsOrderSiteId>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    card: Query<Entity, With<crate::gui::hud::plant_info_card::FacilityInfoCardRoot>>,
    sections: Query<(Entity, &SitePrioritySection)>,
    mut parts: ParamSet<(Query<&mut Text, With<SitePriorityText>>, Query<(&SitePriorityButton, &mut UiButton)>)>,
    style: (Option<Res<crate::gui::style::UiPalette>>, Option<Res<crate::gui::style::CmdUiMonoFont>>),
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let focused = focused_site(&focus, &ids, &snapshot.0);
    for (e, s) in &sections {
        if Some(s.0) != focused {
            commands.entity(e).despawn();
        }
    }
    let Some(site) = focused else {
        return;
    };
    let p = snapshot.0.site(site).map_or(SITE_PRIORITY_DEFAULT, |s| s.priority);
    let body = site_priority_line(&snapshot.0, site);
    if sections.iter().any(|(_, s)| s.0 == site) {
        for mut t in &mut parts.p0() {
            if t.0 != body {
                t.0.clone_from(&body);
            }
        }
        for (which, mut button) in &mut parts.p1() {
            let (selected, disabled) = match *which {
                SitePriorityButton::Set(v) => (v <= p, false),
                SitePriorityButton::Step(d) => (false, (d < 0 && p <= SITE_PRIORITY_MIN) || (d > 0 && p >= SITE_PRIORITY_MAX)),
            };
            button.set(selected, disabled);
        }
        return;
    }
    let (Ok(card), (Some(palette), Some(mono))) = (card.single(), style) else {
        return;
    };
    let kit = UiKit::new(&palette, mono.0.clone());
    commands.entity(card).with_children(|root| {
        root.spawn((
            SitePrioritySection(site),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(GAP),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|sec| {
            spawn_section_header(sec, &kit, "DELIVERY PRIORITY");
            sec.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            })
            .with_children(|row| {
                spawn_button(row, &kit, "-", UiButton::new(UiButtonVariant::Normal).disabled(p <= SITE_PRIORITY_MIN), SitePriorityButton::Step(-1))
                    .insert(UiTooltip("Lower priority".into()));
                for v in SITE_PRIORITY_MIN..=SITE_PRIORITY_MAX {
                    // Segments grow taller towards 15 so the bar reads as a ramp.
                    let h = 8.0 + f32::from(v) * 0.9;
                    row.spawn((
                        bevy::ui_widgets::Button,
                        UiButton::new(UiButtonVariant::Tab).selected(v <= p),
                        SitePriorityButton::Set(v),
                        UiTooltip(format!("Priority {v} ({})", site_priority_name(v))),
                        Node {
                            width: Val::Px(11.0),
                            height: Val::Px(h),
                            align_self: AlignSelf::FlexEnd,
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                    ));
                }
                spawn_button(row, &kit, "+", UiButton::new(UiButtonVariant::Normal).disabled(p >= SITE_PRIORITY_MAX), SitePriorityButton::Step(1))
                    .insert(UiTooltip("Raise priority".into()));
            });
            sec.spawn((SitePriorityText, Text::new(body), kit.text_font(FONT_SMALL), TextColor(palette.bevy_primary_text())));
        });
    });
}

/// One request per click on a segment or step.
pub fn site_priority_button_system(
    buttons: Query<(&DeprecatedInteraction, &SitePriorityButton, &UiButton), Changed<DeprecatedInteraction>>,
    sections: Query<&SitePrioritySection>,
    snapshot: Option<Res<LogisticsOrdersSnapshotRes>>,
    mut requests: MessageWriter<LogisticsOrderRequest>,
) {
    let (Some(snapshot), Ok(section)) = (snapshot, sections.single()) else {
        return;
    };
    let current = snapshot.0.site(section.0).map_or(SITE_PRIORITY_DEFAULT, |s| s.priority);
    for (interaction, which, state) in &buttons {
        if !crate::gui::style::widgets::ui_button_fired(interaction, state) {
            continue;
        }
        let next = match *which {
            SitePriorityButton::Set(v) => v,
            SitePriorityButton::Step(d) => current.saturating_add_signed(d),
        }
        .clamp(SITE_PRIORITY_MIN, SITE_PRIORITY_MAX);
        if next != current {
            requests.write(LogisticsOrderRequest(LogisticsOrderCommand::SetSitePriority { site: section.0, priority: next }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_names_cover_the_scale() {
        assert_eq!(site_priority_name(1), "last");
        assert_eq!(site_priority_name(SITE_PRIORITY_DEFAULT), "normal");
        assert_eq!(site_priority_name(15), "first");
    }
}
