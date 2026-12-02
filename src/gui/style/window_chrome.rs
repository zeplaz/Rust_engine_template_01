//! UI-6 — one floating-window chrome: title bar + subtle frame + focused accent rule.
//!
//! Callers still own drag / resize / content. This module owns the **look** and shared metrics
//! so minimap, Fire Control, cards, and future Air console match.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::ui_widgets::Button;

use super::palette::UiPalette;
use super::widgets::{FONT_BODY, FONT_TITLE};
use super::UiSpacing;

/// Canonical title-bar height (logical px) — aliases [`UiSpacing::BAR_TITLE`].
pub const WINDOW_TITLE_BAR_H_PX: f32 = UiSpacing::BAR_TITLE;

/// Control button size inside the title bar.
pub const WINDOW_TITLE_BTN_PX: f32 = 20.0;

/// Marker on a floating window root that uses shared chrome metrics / focus paint.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FloatingWindowRoot {
    pub focused: bool,
}

/// Title-bar strip (drag grab target for [`crate::gui::hud::panel_drag`]).
#[derive(Component, Debug, Default)]
pub struct FloatingWindowTitleBar;

/// Optional title text node.
#[derive(Component, Debug, Default)]
pub struct FloatingWindowTitleText;

/// Standard title-bar control.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingWindowTitleAction {
    Minimize,
    Close,
    /// Caller-specific (e.g. minimap Fit).
    Custom,
}

/// Outer frame for a floating window (1 px subtle; focused → accent rim).
#[must_use]
pub fn floating_window_frame(palette: &UiPalette, focused: bool) -> BorderColor {
    if focused {
        BorderColor::all(palette.bevy_accent_terminal())
    } else {
        BorderColor::all(palette.bevy_border_subtle())
    }
}

/// Title-bar node style (height + bottom accent rule when focused).
#[must_use]
pub fn title_bar_node(focused: bool) -> Node {
    Node {
        width: Val::Percent(100.0),
        height: Val::Px(WINDOW_TITLE_BAR_H_PX),
        min_height: Val::Px(WINDOW_TITLE_BAR_H_PX),
        max_height: Val::Px(WINDOW_TITLE_BAR_H_PX),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        padding: UiRect::axes(Val::Px(UiSpacing::SPACE_SM), Val::Px(UiSpacing::SPACE_XS)),
        border: UiRect::bottom(Val::Px(if focused {
            UiSpacing::ACCENT_UNDERLINE
        } else {
            UiSpacing::FRAME_BORDER
        })),
        flex_shrink: 0.0,
        overflow: Overflow::clip(),
        ..default()
    }
}

#[must_use]
pub fn title_bar_border(palette: &UiPalette, focused: bool) -> BorderColor {
    BorderColor {
        bottom: if focused {
            palette.bevy_accent_terminal()
        } else {
            palette.bevy_border_subtle()
        },
        ..BorderColor::all(Color::NONE)
    }
}

/// Spawn a shared title bar: title text + trailing action buttons.
///
/// `actions` are `(action, label)` — typical `Minimize`/`Close` use `–` / `×`.
pub fn spawn_window_title_bar(
    parent: &mut ChildSpawnerCommands<'_>,
    palette: &UiPalette,
    font: &Handle<Font>,
    title: &str,
    focused: bool,
    actions: &[(FloatingWindowTitleAction, &'static str)],
) {
    parent
        .spawn((
            title_bar_node(focused),
            BackgroundColor(palette.bevy_bg_vellum()),
            title_bar_border(palette, focused),
            FloatingWindowTitleBar,
            FocusPolicy::Block,
            Name::new("floating_window_title_bar"),
        ))
        .with_children(|bar| {
            bar.spawn((
                Text::new(title),
                TextFont::from_font_size(FONT_TITLE).with_font(font.clone()),
                TextColor(palette.bevy_primary_text()),
                FloatingWindowTitleText,
            ));
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(UiSpacing::SPACE_XS),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                for &(action, label) in actions {
                    row.spawn((
                        Button,
                        Node {
                            width: Val::Px(WINDOW_TITLE_BTN_PX),
                            height: Val::Px(WINDOW_TITLE_BTN_PX),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border_radius: BorderRadius::all(Val::Px(UiSpacing::FRAME_RADIUS)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(Color::NONE),
                        action,
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new(label),
                            TextFont::from_font_size(FONT_BODY).with_font(font.clone()),
                            TextColor(palette.bevy_text_muted()),
                        ));
                    });
                }
            });
        });
}

/// Paint focused accent on roots tagged [`FloatingWindowRoot`].
pub fn sync_floating_window_focus_chrome_system(
    palette: Res<UiPalette>,
    mut roots: Query<(&FloatingWindowRoot, &mut BorderColor), Changed<FloatingWindowRoot>>,
    mut bars: Query<
        (&ChildOf, &mut Node, &mut BorderColor),
        (With<FloatingWindowTitleBar>, Without<FloatingWindowRoot>),
    >,
    roots_lookup: Query<&FloatingWindowRoot>,
) {
    for (root, mut border) in &mut roots {
        *border = floating_window_frame(&palette, root.focused);
    }
    for (child_of, mut node, mut border) in &mut bars {
        let Ok(root) = roots_lookup.get(child_of.parent()) else {
            continue;
        };
        node.border = UiRect::bottom(Val::Px(if root.focused {
            UiSpacing::ACCENT_UNDERLINE
        } else {
            UiSpacing::FRAME_BORDER
        }));
        *border = title_bar_border(&palette, root.focused);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bar_matches_spacing_token() {
        assert_eq!(WINDOW_TITLE_BAR_H_PX, UiSpacing::BAR_TITLE);
        let n = title_bar_node(false);
        assert_eq!(n.height, Val::Px(WINDOW_TITLE_BAR_H_PX));
    }

    #[test]
    fn focused_frame_uses_accent() {
        let p = UiPalette::default();
        let idle = floating_window_frame(&p, false);
        let hot = floating_window_frame(&p, true);
        assert_ne!(idle.left, hot.left);
        assert_eq!(hot.left, p.bevy_accent_terminal());
        assert_eq!(idle.left, p.bevy_border_subtle());
    }
}
