//! AD-11 — off-screen threat edge pills (class + ETA) with click-to-pan.

use bevy::prelude::*;
use bevy::ui_widgets::Button;

use crate::combat::{flight_class_short, AirPictureSnapshot, AirTrackLifecycle};
use crate::gui::DeprecatedInteraction;
use crate::gui::minimap_shell::MinimapShellState;
use crate::gui::style::{CmdUiMonoFont, UiPalette};
use crate::gui::tactical::map_camera::MapCameraDesiredRes;
use crate::gui::ui_gates::in_simulation_or_editor;

const MAX_PILLS: usize = 4;
/// Half-extent (tiles) around camera before a track counts as off-screen (zoom-scaled).
const BASE_HALF_EXTENT_TILES: f32 = 28.0;

#[derive(Component)]
pub struct AirThreatEdgePillRoot;

#[derive(Component)]
pub struct AirThreatEdgePill {
    pub track_id: u64,
    pub tile: Vec2,
}

#[derive(Component)]
pub struct AirThreatEdgePillLabel;

/// Which screen edge a track projects onto (unit bias for layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenEdge {
    N,
    S,
    E,
    W,
}

/// Classify an off-screen track relative to the camera. `None` = on-screen.
#[must_use]
pub fn classify_offscreen_edge(
    track_tile: Vec2,
    camera_tile: Vec2,
    half_extent: Vec2,
) -> Option<ScreenEdge> {
    let d = track_tile - camera_tile;
    let inside_x = d.x.abs() <= half_extent.x;
    let inside_z = d.y.abs() <= half_extent.y;
    if inside_x && inside_z {
        return None;
    }
    // Dominant axis for edge placement.
    if d.x.abs() * half_extent.y >= d.y.abs() * half_extent.x {
        if d.x >= 0.0 {
            Some(ScreenEdge::E)
        } else {
            Some(ScreenEdge::W)
        }
    } else if d.y >= 0.0 {
        Some(ScreenEdge::N)
    } else {
        Some(ScreenEdge::S)
    }
}

#[must_use]
pub fn eta_seconds(speed_mps: f32, dist_m: f32) -> u32 {
    if speed_mps < 1.0 {
        return 999;
    }
    (dist_m / speed_mps).ceil().clamp(0.0, 999.0) as u32
}

pub struct AirThreatEdgePillsPlugin;

impl Plugin for AirThreatEdgePillsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                ensure_edge_pill_root_system,
                sync_air_threat_edge_pills_system,
                air_threat_edge_pill_click_system,
            )
                .chain()
                .run_if(in_simulation_or_editor),
        );
    }
}

fn ensure_edge_pill_root_system(
    mut commands: Commands,
    roots: Query<Entity, With<AirThreatEdgePillRoot>>,
) {
    if roots.iter().next().is_some() {
        return;
    }
    commands.spawn((
        AirThreatEdgePillRoot,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        ZIndex(40),
    ));
}

fn sync_air_threat_edge_pills_system(
    mut commands: Commands,
    snap: Option<Res<AirPictureSnapshot>>,
    desired: Option<Res<MapCameraDesiredRes>>,
    roots: Query<Entity, With<AirThreatEdgePillRoot>>,
    mut existing: Query<(Entity, &mut AirThreatEdgePill, &mut Node)>,
    mut labels: Query<(&ChildOf, &mut Text), With<AirThreatEdgePillLabel>>,
    style: (Option<Res<UiPalette>>, Option<Res<CmdUiMonoFont>>),
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let (Some(palette), Some(mono)) = style else {
        return;
    };
    let Some(snap) = snap.as_deref() else {
        for (e, _, _) in &existing {
            commands.entity(e).try_despawn();
        }
        return;
    };
    let cam = desired
        .as_deref()
        .map(|d| Vec2::new(d.translation.x, d.translation.z))
        .unwrap_or(Vec2::ZERO);
    // Ortho scale: larger scale ⇒ more world visible ⇒ larger half-extent.
    let scale = desired
        .as_deref()
        .map(|d| d.scale.x.max(0.25))
        .unwrap_or(1.0);
    let half = Vec2::splat(BASE_HALF_EXTENT_TILES * scale.sqrt());

    let mut wanted: Vec<(u64, Vec2, ScreenEdge, String)> = Vec::new();
    for t in &snap.tracks {
        let Some(edge) = classify_offscreen_edge(t.tile, cam, half) else {
            continue;
        };
        let dist_m = (t.tile - cam).length()
            * crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
        let eta = eta_seconds(t.speed_mps, dist_m);
        let eng = if t.lifecycle == AirTrackLifecycle::Engaged {
            "ENG"
        } else {
            "IN"
        };
        let label = format!(
            "{} {} · {}s · {}",
            edge_glyph(edge),
            flight_class_short(t.class_guess),
            eta,
            eng
        );
        wanted.push((t.id, t.tile, edge, label));
        if wanted.len() >= MAX_PILLS {
            break;
        }
    }

    let stale: Vec<Entity> = existing
        .iter()
        .filter(|(_, pill, _)| !wanted.iter().any(|(id, _, _, _)| *id == pill.track_id))
        .map(|(e, _, _)| e)
        .collect();
    for e in stale {
        commands.entity(e).try_despawn();
    }

    for (id, tile, edge, label) in &wanted {
        let existing_e = existing
            .iter()
            .find(|(_, p, _)| p.track_id == *id)
            .map(|(e, _, _)| e);
        if let Some(e) = existing_e {
            if let Ok((_, mut pill, mut node)) = existing.get_mut(e) {
                pill.tile = *tile;
                let (left, top) = edge_anchor(*edge);
                node.left = left;
                node.top = top;
            }
            for (parent, mut text) in &mut labels {
                if parent.parent() == e {
                    crate::gui::style::widgets::set_text_if_changed(&mut text, label.clone());
                }
            }
            continue;
        }
        let (left, top) = edge_anchor(*edge);
        let mono_font = mono.0.clone();
        let label_owned = label.clone();
        let pill = AirThreatEdgePill {
            track_id: *id,
            tile: *tile,
        };
        let paper = palette.bevy_paper_fill();
        let border = palette.bevy_border_subtle();
        let fg = palette.bevy_fg_data();
        commands.entity(root).with_children(|parent| {
            parent
                .spawn((
                    Button,
                    pill,
                    Node {
                        position_type: PositionType::Absolute,
                        left,
                        top,
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(crate::gui::style::UiSpacing::FRAME_BORDER)),
                        border_radius: BorderRadius::all(Val::Px(
                            crate::gui::style::UiSpacing::FRAME_RADIUS,
                        )),
                        ..default()
                    },
                    BackgroundColor(paper),
                    BorderColor::all(border),
                ))
                .with_children(|b| {
                    b.spawn((
                        AirThreatEdgePillLabel,
                        Text::new(label_owned),
                        TextFont::from_font_size(11.0).with_font(mono_font),
                        TextColor(fg),
                    ));
                });
        });
    }
}

fn air_threat_edge_pill_click_system(
    q: Query<(&DeprecatedInteraction, &AirThreatEdgePill), Changed<DeprecatedInteraction>>,
    mut shell: ResMut<MinimapShellState>,
    mut lenses: ResMut<super::air_defense_hud::AirLensState>,
) {
    for (interaction, pill) in &q {
        if *interaction != DeprecatedInteraction::Pressed {
            continue;
        }
        shell.pending_camera_focus_world = Some(pill.tile);
        // Same pill again drops the pick.
        lenses.selected_track_id =
            (lenses.selected_track_id != Some(pill.track_id)).then_some(pill.track_id);
        lenses.minimap_air = true;
    }
}

fn edge_glyph(edge: ScreenEdge) -> &'static str {
    match edge {
        ScreenEdge::N => "^",
        ScreenEdge::S => "v",
        ScreenEdge::E => ">",
        ScreenEdge::W => "<",
    }
}

fn edge_anchor(edge: ScreenEdge) -> (Val, Val) {
    match edge {
        ScreenEdge::N => (Val::Percent(42.0), Val::Px(56.0)),
        ScreenEdge::S => (Val::Percent(42.0), Val::Percent(88.0)),
        ScreenEdge::E => (Val::Percent(88.0), Val::Percent(48.0)),
        ScreenEdge::W => (Val::Px(12.0), Val::Percent(48.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onscreen_is_none() {
        assert_eq!(
            classify_offscreen_edge(Vec2::new(10.0, 10.0), Vec2::new(12.0, 11.0), Vec2::splat(20.0)),
            None
        );
    }

    #[test]
    fn east_edge_when_far_right() {
        assert_eq!(
            classify_offscreen_edge(Vec2::new(100.0, 0.0), Vec2::ZERO, Vec2::splat(20.0)),
            Some(ScreenEdge::E)
        );
    }

    #[test]
    fn clicking_the_same_pill_again_clears_the_picked_track() {
        let mut app = App::new();
        app.init_resource::<MinimapShellState>()
            .init_resource::<super::super::air_defense_hud::AirLensState>()
            .add_systems(Update, air_threat_edge_pill_click_system);
        let pill = app
            .world_mut()
            .spawn((AirThreatEdgePill { track_id: 7, tile: Vec2::ZERO }, DeprecatedInteraction::Pressed))
            .id();
        let click = |app: &mut App| {
            app.world_mut().entity_mut(pill).insert(DeprecatedInteraction::Pressed);
            app.update();
            app.world().resource::<super::super::air_defense_hud::AirLensState>().selected_track_id
        };
        assert_eq!(click(&mut app), Some(7));
        assert_eq!(click(&mut app), None);
        assert_eq!(click(&mut app), Some(7));
    }

    #[test]
    fn eta_clamps() {
        assert_eq!(eta_seconds(0.0, 1000.0), 999);
        assert_eq!(eta_seconds(100.0, 250.0), 3);
    }
}
