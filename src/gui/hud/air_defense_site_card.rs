//! AD-8 — air-defence section on the focused site card (channels / mag / hold / leak why).
//! Reads [`AirPictureSnapshot`] + [`AirLeakEventLog`]; writes only [`AirDefenseSiteCommandQueue`].

use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::combat::{
    AirDefenseSiteCommand, AirDefenseSiteCommandQueue, AirLeakEventLog, AirPictureSnapshot,
    InterceptorSite, RadarSite,
};
use crate::construction::DamBody;
use crate::entities::production::power::PowerPlant;
use crate::gui::DeprecatedInteraction;
use crate::gui::logistics_focus::HudLogisticsFocus;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::ui_gates::in_simulation_or_editor;

use super::plant_info_card::{FacilityInfoCardRoot, FacilityInfoCardText};

#[derive(Component)]
pub struct AdSiteCardSection;

#[derive(Component)]
pub struct AdSiteHoldButton {
    pub site: Entity,
}

#[derive(Component)]
pub struct AdSiteHoldLabel;

#[derive(Component)]
pub struct AdSitePriorityButton {
    pub site: Entity,
}

#[derive(Component)]
pub struct AdSitePriorityLabel;

pub struct AirDefenseSiteCardPlugin;

impl Plugin for AirDefenseSiteCardPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                sync_ad_site_card_section_system
                    .after(super::plant_info_card::sync_facility_info_card_system),
                ad_site_hold_button_click_system,
                sync_ad_site_hold_label_system,
                ad_site_priority_button_click_system,
                sync_ad_site_priority_label_system,
            )
                .run_if(in_simulation_or_editor),
        );
    }
}

#[must_use]
pub fn format_ad_site_card_section(
    site: Entity,
    snap: &AirPictureSnapshot,
    leaks: &AirLeakEventLog,
) -> String {
    let row = snap.sites.iter().find(|s| s.entity == site);
    let mut lines = vec!["— air defence —".into()];
    if let Some(s) = row {
        let hold = if s.weapons_hold { "HOLD" } else { "weapons free" };
        lines.push(format!(
            "{} · ch {}/{} · mag {} · {}",
            s.kind_label, s.channels_used, s.channels_max, s.magazine, hold
        ));
        lines.push(format!(
            "pwr {} · link {} · range {:.0} km · priority {}",
            if s.powered { "on" } else { "off" },
            if s.linked { "yes" } else { "cut" },
            s.range_m / 1000.0,
            if s.priority_set { "set" } else { "none" },
        ));
    } else {
        lines.push("AD site (awaiting picture)".into());
    }
    let assigned = snap
        .tracks
        .iter()
        .filter(|t| t.assigned_site == Some(site))
        .count();
    let nearby = snap.tracks.len();
    lines.push(format!("tracks engaged here {assigned} · picture {nearby}"));
    let recent = leaks.recent_for_site(site, 4);
    if recent.is_empty() {
        lines.push("leaks: none recent".into());
    } else {
        lines.push("leaks / skips:".into());
        for e in recent {
            lines.push(format!(
                "  T{} · {} @{}",
                e.track_or_flight_id,
                e.reason.player_line(),
                e.step
            ));
        }
    }
    lines.join("\n")
}

fn sync_ad_site_card_section_system(
    mut commands: Commands,
    focus: Res<HudLogisticsFocus>,
    snap: Option<Res<AirPictureSnapshot>>,
    leaks: Option<Res<AirLeakEventLog>>,
    ad_sites: Query<(Entity, Option<&InterceptorSite>, Option<&RadarSite>)>,
    card: Query<Entity, With<FacilityInfoCardRoot>>,
    existing: Query<Entity, With<AdSiteCardSection>>,
    mut texts: Query<&mut Text, With<FacilityInfoCardText>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
    mut last_focus: Local<Option<Entity>>,
) {
    let Some(focus_e) = focus.tracked_entity else {
        for e in &existing {
            commands.entity(e).despawn();
        }
        *last_focus = None;
        return;
    };
    let Ok((_, ix, radar)) = ad_sites.get(focus_e) else {
        for e in &existing {
            commands.entity(e).despawn();
        }
        *last_focus = None;
        return;
    };
    if ix.is_none() && radar.is_none() {
        for e in &existing {
            commands.entity(e).despawn();
        }
        *last_focus = None;
        return;
    }
    let Ok(card_e) = card.single() else {
        return;
    };
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let body = match (snap.as_deref(), leaks.as_deref()) {
        (Some(s), Some(l)) => format_ad_site_card_section(focus_e, s, l),
        _ => "— air defence —\n(waiting)".into(),
    };

    // Append AD block onto the main card text (single body line + controls as children).
    if let Some(mut text) = texts.iter_mut().next() {
        let marker = "\n— air defence —";
        let base = text
            .0
            .split(marker)
            .next()
            .unwrap_or(text.0.as_str())
            .trim_end();
        let next = format!("{base}\n{body}");
        if text.0 != next {
            text.0 = next;
        }
    }

    if ix.is_none() {
        for e in &existing {
            commands.entity(e).despawn();
        }
        *last_focus = Some(focus_e);
        return;
    }

    let need_spawn = *last_focus != Some(focus_e) || existing.is_empty();
    if need_spawn {
        for e in &existing {
            commands.entity(e).despawn();
        }
        let hold = ix.map(|s| s.weapons_hold).unwrap_or(false);
        let label = if hold { "Weapons: HOLD" } else { "Weapons: FREE" };
        // Kind (dam / plant) is filled by `sync_ad_site_priority_label_system` the same frame.
        let prio_label = if ix.and_then(|s| s.priority_asset).is_some() {
            "Priority: set"
        } else {
            priority_label(None)
        };
        let child = commands
            .spawn((
                AdSiteCardSection,
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(6.0),
                    margin: UiRect::top(Val::Px(6.0)),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
            ))
            .with_children(|row| {
                row.spawn((
                    Button,
                    AdSiteHoldButton { site: focus_e },
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                        border_radius: BorderRadius::all(Val::Px(
                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                        )),
                        ..default()
                    },
                    BackgroundColor(palette.bevy_paper_fill()),
                    BorderColor::all(palette.bevy_border_subtle()),
                ))
                .with_children(|b| {
                    b.spawn((
                        AdSiteHoldLabel,
                        Text::new(label),
                        TextFont::from_font_size(11.0).with_font(mono.0.clone()),
                        TextColor(palette.bevy_fg_data()),
                    ));
                });
                row.spawn((
                    Button,
                    AdSitePriorityButton { site: focus_e },
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                        border_radius: BorderRadius::all(Val::Px(
                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                        )),
                        ..default()
                    },
                    BackgroundColor(palette.bevy_paper_fill()),
                    BorderColor::all(palette.bevy_border_subtle()),
                ))
                .with_children(|b| {
                    b.spawn((
                        AdSitePriorityLabel,
                        Text::new(prio_label),
                        TextFont::from_font_size(11.0).with_font(mono.0.clone()),
                        TextColor(palette.bevy_fg_data()),
                    ));
                });
            })
            .id();
        commands.entity(card_e).add_child(child);
        *last_focus = Some(focus_e);
    }
}

fn ad_site_hold_button_click_system(
    q: Query<(&DeprecatedInteraction, &AdSiteHoldButton), Changed<DeprecatedInteraction>>,
    mut cmds: ResMut<AirDefenseSiteCommandQueue>,
) {
    for (interaction, btn) in &q {
        if *interaction == DeprecatedInteraction::Pressed {
            cmds.enqueue(AirDefenseSiteCommand::ToggleWeaponsHold { site: btn.site });
        }
    }
}

fn sync_ad_site_hold_label_system(
    sites: Query<&InterceptorSite>,
    buttons: Query<&AdSiteHoldButton>,
    mut labels: Query<(&ChildOf, &mut Text), With<AdSiteHoldLabel>>,
) {
    for (parent, mut text) in &mut labels {
        let Ok(btn) = buttons.get(parent.parent()) else {
            continue;
        };
        let Ok(site) = sites.get(btn.site) else {
            continue;
        };
        let want = if site.weapons_hold {
            "Weapons: HOLD"
        } else {
            "Weapons: FREE"
        };
        crate::gui::style::widgets::set_text_if_changed(&mut text, want);
    }
}

/// AD-8 picker: how many nearest power plants join the dams as priority candidates.
const PRIORITY_PLANT_CANDIDATES: usize = 6;

/// AD-8 picker candidates: every dam (stable order), then the nearest power plants to the site.
#[must_use]
pub fn priority_candidates(
    site_xz: Vec2,
    dams: &[(Entity, Vec2)],
    plants: &[(Entity, Vec2)],
) -> Vec<Entity> {
    let mut d: Vec<(Entity, Vec2)> = dams.to_vec();
    d.sort_by_key(|(e, _)| e.to_bits());
    let mut p: Vec<(Entity, Vec2)> = plants.to_vec();
    p.sort_by(|(ea, a), (eb, b)| {
        a.distance_squared(site_xz)
            .total_cmp(&b.distance_squared(site_xz))
            .then_with(|| ea.to_bits().cmp(&eb.to_bits()))
    });
    d.into_iter()
        .chain(p.into_iter().take(PRIORITY_PLANT_CANDIDATES))
        .map(|(e, _)| e)
        .collect()
}

/// Next pick in the cycle none → c0 → c1 → … → none. A current asset no longer listed restarts at c0.
#[must_use]
pub fn next_priority(current: Option<Entity>, candidates: &[Entity]) -> Option<Entity> {
    match current {
        None => candidates.first().copied(),
        Some(cur) => match candidates.iter().position(|e| *e == cur) {
            Some(i) => candidates.get(i + 1).copied(),
            None => candidates.first().copied(),
        },
    }
}

/// `None` = no priority; `Some(true)` = a dam; `Some(false)` = a power plant.
#[must_use]
pub fn priority_label(asset_is_dam: Option<bool>) -> &'static str {
    match asset_is_dam {
        None => "Priority: none",
        Some(true) => "Priority: dam",
        Some(false) => "Priority: power plant",
    }
}

fn xz(t: &Transform) -> Vec2 {
    Vec2::new(t.translation.x, t.translation.z)
}

fn ad_site_priority_button_click_system(
    q: Query<(&DeprecatedInteraction, &AdSitePriorityButton), Changed<DeprecatedInteraction>>,
    sites: Query<(&InterceptorSite, Option<&Transform>)>,
    dams: Query<(Entity, &Transform), With<DamBody>>,
    plants: Query<(Entity, &Transform), With<PowerPlant>>,
    mut cmds: ResMut<AirDefenseSiteCommandQueue>,
) {
    for (interaction, btn) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        let Ok((site, site_t)) = sites.get(btn.site) else {
            continue;
        };
        let site_xz = site_t.map(xz).unwrap_or(Vec2::ZERO);
        let dam_rows: Vec<(Entity, Vec2)> = dams.iter().map(|(e, t)| (e, xz(t))).collect();
        let plant_rows: Vec<(Entity, Vec2)> = plants.iter().map(|(e, t)| (e, xz(t))).collect();
        let candidates = priority_candidates(site_xz, &dam_rows, &plant_rows);
        cmds.enqueue(AirDefenseSiteCommand::SetPriorityAsset {
            site: btn.site,
            asset: next_priority(site.priority_asset, &candidates),
        });
    }
}

fn sync_ad_site_priority_label_system(
    sites: Query<&InterceptorSite>,
    buttons: Query<&AdSitePriorityButton>,
    dams: Query<(), With<DamBody>>,
    mut labels: Query<(&ChildOf, &mut Text), With<AdSitePriorityLabel>>,
) {
    for (parent, mut text) in &mut labels {
        let Ok(btn) = buttons.get(parent.parent()) else {
            continue;
        };
        let Ok(site) = sites.get(btn.site) else {
            continue;
        };
        let want = priority_label(site.priority_asset.map(|a| dams.contains(a)));
        crate::gui::style::widgets::set_text_if_changed(&mut text, want);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{AirLeakEvent, AirLeakReason, AirPictureSiteRow, AirPictureSummary};

    #[test]
    fn priority_picker_cycles_dams_then_nearest_plants_then_none() {
        let dam = Entity::from_bits(50);
        let near = Entity::from_bits(60);
        let far = Entity::from_bits(61);
        let c = priority_candidates(
            Vec2::ZERO,
            &[(dam, Vec2::new(9_000.0, 0.0))],
            &[(far, Vec2::new(5_000.0, 0.0)), (near, Vec2::new(100.0, 0.0))],
        );
        assert_eq!(c, vec![dam, near, far]);
        assert_eq!(next_priority(None, &c), Some(dam));
        assert_eq!(next_priority(Some(dam), &c), Some(near));
        assert_eq!(next_priority(Some(near), &c), Some(far));
        assert_eq!(next_priority(Some(far), &c), None);
        // A stale pick (asset gone) restarts the cycle.
        assert_eq!(next_priority(Some(Entity::from_bits(99)), &c), Some(dam));
        assert_eq!(next_priority(None, &[]), None);
        assert_eq!(priority_label(Some(false)), "Priority: power plant");
    }

    #[test]
    fn priority_picker_caps_plant_candidates() {
        let plants: Vec<(Entity, Vec2)> = (0..10)
            .map(|i| (Entity::from_bits(100 + i), Vec2::new(i as f32 * 10.0, 0.0)))
            .collect();
        let c = priority_candidates(Vec2::ZERO, &[], &plants);
        assert_eq!(c.len(), PRIORITY_PLANT_CANDIDATES);
        assert_eq!(c[0], Entity::from_bits(100));
    }

    #[test]
    fn ad_section_lists_hold_and_leaks() {
        let site = Entity::from_bits(3);
        let snap = AirPictureSnapshot {
            sites: vec![AirPictureSiteRow {
                entity: site,
                kind_label: "sam_medium",
                role_ew: false,
                role_fc: true,
                role_launcher: true,
                powered: true,
                linked: true,
                channels_used: 1,
                channels_max: 4,
                magazine: 10,
                interceptor: None,
                weapons_hold: true,
                priority_set: false,
                tile: Vec2::ZERO,
                range_m: 40_000.0,
            }],
            summary: AirPictureSummary::default(),
            tracks: vec![],
            recent_leak_lines: vec![],
            revision: 1,
        };
        let mut leaks = AirLeakEventLog::default();
        leaks.push(AirLeakEvent {
            step: 9,
            track_or_flight_id: 2,
            site: Some(site),
            reason: AirLeakReason::WeaponsHold,
            pos_m: None,
        });
        let body = format_ad_site_card_section(site, &snap, &leaks);
        assert!(body.contains("HOLD"));
        assert!(body.contains("weapons hold"));
        assert!(body.contains("set weapons free"));
        assert!(body.contains("sam_medium"));
    }
}
