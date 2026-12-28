//! Shared UI tokens (`UiPalette`, `UiSpacing`, widgets) — Bevy-only after egui dep drop.
//! Spec: `src/dev/plan_play_ui_polish_v1.md` UI-1 · fire tray style card.
//!
//! **One module every play surface reads** — type sizes, 4 px spacing grid, bar heights,
//! frame / accent rules, and button state colours live here. Do not add a second style crate
//! or hard-code strip / tray / rail px outside these tokens (UI-2 / UI-3 rebuilds consume them).

mod density;
mod color_guard;
pub mod heatmap_ramp;
mod fonts;
pub mod jewel;
mod palette;
mod scroll;
mod theme;
pub mod widgets;
pub mod window_chrome;

use bevy::prelude::Color;
use bevy::prelude::Resource;

pub use density::{
    apply_density_to_egui_style, apply_hud_density_profile, bevy_logical_to_egui_pos,
    bevy_logical_vec_to_egui, native_ui_pixels_per_point, resolve_ui_scale,
    resolved_hud_pixels_per_point, reset_ui_scale_application_gate, spacing_for_density,
    sync_egui_context_scale_factor, HudDensityProfile, UiScaleApplicationGate,
    DEFAULT_UI_GLOBAL_SCALE, UI_GLOBAL_SCALE_MAX, UI_GLOBAL_SCALE_MIN, UI_GLOBAL_SCALE_STEP,
    UI_TEXT_SIZE_PRESETS,
};
pub use color_guard::forbid_raw_colors;
pub use heatmap_ramp::{
    blend_heatmap_linear, default_heatmap_ramp_linear, linear_rgb_to_lightness,
    sample_heatmap_ramp_linear, HEATMAP_RAMP_STOPS,
};
pub use fonts::CmdUiMonoFont;
pub use jewel::{
    spawn_jewel_button, spawn_status_jewel, JewelKind, JewelLabel, JewelLamp, JewelPlugin,
    JEWEL_FILAMENT_SEC,
};
pub use palette::UiPalette;
pub use scroll::{
    apply_scroll_style, widget_scroll_both, widget_scroll_vertical, widget_scroll_vertical_capped,
    widget_scroll_vertical_fill,
};
pub use theme::UiThemePlugin;
pub use widgets::{
    button_colors, FONT_BODY, FONT_SMALL, FONT_TITLE, GAP, PANEL_PAD, ROW_H, SECTION_GAP,
};
pub use window_chrome::{
    floating_window_frame, spawn_window_title_bar, title_bar_border, title_bar_node,
    FloatingWindowRoot, FloatingWindowTitleAction, FloatingWindowTitleBar,
    FloatingWindowTitleText, WINDOW_TITLE_BAR_H_PX, WINDOW_TITLE_BTN_PX,
};

use crate::gui::ui_types::UiRgba;

/// **PLAN-UI-THEME-MERGE-001** — default tokens wired (egui visuals retired).
#[must_use]
pub fn ui_theme_merge_contract_ok() -> bool {
    let palette = UiPalette::default();
    let spacing = UiSpacing::default();
    palette.fg_primary != palette.bg_app
        && palette.bevy_hud_panel_fill() != Color::NONE
        && spacing.bar_ops_strip == UiSpacing::BAR_OPS_STRIP
        && spacing.type_title == UiSpacing::TYPE_TITLE
}

/// Play UI metrics — PLAN-PLAY-UI-POLISH-v1 **UI-1**.
///
/// Associated consts are the const-context source of truth (spawn sites, module-level
/// `pub const` aliases). Fields mirror them for `Res<UiSpacing>` / runtime reads.
#[derive(Debug, Clone, Resource)]
pub struct UiSpacing {
    // --- 4 px grid ---
    pub xs: f32,
    /// Legacy half-step (6). Prefer [`Self::SPACE_XS`] / [`Self::SPACE_SM`] for new chrome.
    pub inter: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    // --- type (title / body / small) ---
    pub type_title: f32,
    pub type_body: f32,
    pub type_small: f32,
    // --- bar heights ---
    pub bar_ops_strip: f32,
    pub bar_tray_tab: f32,
    pub bar_tray_peek: f32,
    pub bar_tray_body: f32,
    pub bar_row: f32,
    /// Shared floating-window title bar (UI-6 chrome).
    pub bar_title: f32,
    // --- frame / accent ---
    pub frame_border: f32,
    pub frame_radius: f32,
    /// Active tab underline / focused window title rule thickness.
    pub accent_underline: f32,
    pub panel_pad: f32,
}

impl UiSpacing {
    // 4 px grid
    pub const SPACE_XS: f32 = 4.0;
    pub const SPACE_INTER: f32 = 6.0;
    pub const SPACE_SM: f32 = 8.0;
    pub const SPACE_MD: f32 = 12.0;
    pub const SPACE_LG: f32 = 16.0;
    pub const SPACE_XL: f32 = 24.0;

    // Type sizes — one UI/mono family, three sizes
    pub const TYPE_TITLE: f32 = 14.0;
    pub const TYPE_BODY: f32 = 12.0;
    pub const TYPE_SMALL: f32 = 10.0;

    // Bar heights (plan §1)
    pub const BAR_OPS_STRIP: f32 = 32.0;
    pub const BAR_TRAY_TAB: f32 = 28.0;
    pub const BAR_TRAY_PEEK: f32 = 64.0;
    pub const BAR_TRAY_BODY: f32 = 136.0;
    pub const BAR_ROW: f32 = 26.0;
    pub const BAR_TITLE: f32 = 28.0;

    // Frame / accent rules — 1 px subtle rim; magenta accent only (not every edge)
    pub const FRAME_BORDER: f32 = 1.0;
    pub const FRAME_RADIUS: f32 = 2.0;
    pub const ACCENT_UNDERLINE: f32 = 2.0;
    pub const PANEL_PAD: f32 = Self::SPACE_SM;
}

impl Default for UiSpacing {
    fn default() -> Self {
        Self {
            xs: Self::SPACE_XS,
            inter: Self::SPACE_INTER,
            sm: Self::SPACE_SM,
            md: Self::SPACE_MD,
            lg: Self::SPACE_LG,
            xl: Self::SPACE_XL,
            type_title: Self::TYPE_TITLE,
            type_body: Self::TYPE_BODY,
            type_small: Self::TYPE_SMALL,
            bar_ops_strip: Self::BAR_OPS_STRIP,
            bar_tray_tab: Self::BAR_TRAY_TAB,
            bar_tray_peek: Self::BAR_TRAY_PEEK,
            bar_tray_body: Self::BAR_TRAY_BODY,
            bar_row: Self::BAR_ROW,
            bar_title: Self::BAR_TITLE,
            frame_border: Self::FRAME_BORDER,
            frame_radius: Self::FRAME_RADIUS,
            accent_underline: Self::ACCENT_UNDERLINE,
            panel_pad: Self::PANEL_PAD,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertSpace {
    Xs,
    Inter,
    Sm,
    Md,
    Lg,
    Xl,
}

impl VertSpace {
    #[inline]
    pub fn px(self, s: &UiSpacing) -> f32 {
        match self {
            VertSpace::Xs => s.xs,
            VertSpace::Inter => s.inter,
            VertSpace::Sm => s.sm,
            VertSpace::Md => s.md,
            VertSpace::Lg => s.lg,
            VertSpace::Xl => s.xl,
        }
    }
}

/// Retired egui spacer — no-op.
#[inline]
pub fn v_space(_spacing: &UiSpacing, _step: VertSpace) {}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CmdHeadingStyle {
    #[default]
    None,
    Gt,
    Tilde,
}

#[must_use]
pub fn gameplay_color_swatch_egui(color: Color) -> UiRgba {
    let s = color.to_srgba();
    UiRgba::from_rgba_unmultiplied(
        (s.red * 255.0) as u8,
        (s.green * 255.0) as u8,
        (s.blue * 255.0) as u8,
        (s.alpha * 255.0) as u8,
    )
}

#[inline]
pub fn neutral_image_tint() -> UiRgba {
    UiRgba::WHITE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeverityTone {
    Routine,
    Advisory,
    Urgent,
    Emergency,
}

#[inline]
pub fn severity_tone_color(palette: &UiPalette, tone: SeverityTone) -> UiRgba {
    match tone {
        SeverityTone::Routine => palette.fg_muted,
        SeverityTone::Advisory => palette.fg_primary,
        SeverityTone::Urgent => palette.warn,
        SeverityTone::Emergency => palette.danger,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Success,
    Warning,
    Danger,
    Info,
    Muted,
}

// Retired egui text helpers — kept as no-ops so call sites in stubbed panels compile out.
pub fn primary_label(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn muted_label(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn weak_body(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn strong_body(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn section_heading(_palette: &UiPalette, _style: CmdHeadingStyle, _title: impl AsRef<str>) {}
pub fn path_hint(_palette: &UiPalette, _path: impl AsRef<str>) {}
pub fn warning_text(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn error_text(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn success_text(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn muted_text(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn primary_text(_palette: &UiPalette, _text: impl AsRef<str>) {}
pub fn status_badge(_palette: &UiPalette, _tone: StatusTone, _text: impl AsRef<str>) {}
pub fn framed_group<R>(_palette: &UiPalette, add_contents: impl FnOnce() -> R) -> R {
    add_contents()
}

use crate::scenario::script_host::ScenarioExecutionState;

pub fn scenario_execution_badge(_palette: &UiPalette, _state: ScenarioExecutionState) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_ui_polish_ui1_tokens() {
        assert_eq!(UiSpacing::SPACE_XS, 4.0);
        assert_eq!(UiSpacing::SPACE_SM, 8.0);
        assert_eq!(UiSpacing::SPACE_MD, 12.0);
        assert_eq!(UiSpacing::SPACE_LG, 16.0);
        assert_eq!(UiSpacing::TYPE_TITLE, 14.0);
        assert_eq!(UiSpacing::TYPE_BODY, 12.0);
        assert_eq!(UiSpacing::TYPE_SMALL, 10.0);
        assert_eq!(UiSpacing::BAR_OPS_STRIP, 32.0);
        assert_eq!(UiSpacing::BAR_TRAY_TAB, 28.0);
        assert_eq!(UiSpacing::FRAME_BORDER, 1.0);
        assert_eq!(UiSpacing::FRAME_RADIUS, 2.0);
        assert_eq!(UiSpacing::ACCENT_UNDERLINE, 2.0);
        assert_eq!(FONT_TITLE, UiSpacing::TYPE_TITLE);
        assert_eq!(FONT_BODY, UiSpacing::TYPE_BODY);
        assert_eq!(FONT_SMALL, UiSpacing::TYPE_SMALL);
        assert_eq!(ROW_H, UiSpacing::BAR_ROW);
        assert_eq!(PANEL_PAD, UiSpacing::PANEL_PAD);
        assert_eq!(GAP, UiSpacing::SPACE_XS);
        assert_eq!(SECTION_GAP, UiSpacing::SPACE_SM);
        let pal = UiPalette::default();
        let idle = button_colors(&pal, &widgets::UiButton::default(), crate::gui::DeprecatedInteraction::None);
        let hover = button_colors(
            &pal,
            &widgets::UiButton::default(),
            crate::gui::DeprecatedInteraction::Hovered,
        );
        let dis = button_colors(
            &pal,
            &widgets::UiButton::default().disabled(true),
            crate::gui::DeprecatedInteraction::None,
        );
        assert_ne!(idle.0, hover.0);
        assert_ne!(idle.2, dis.2);
        assert_eq!(
            pal.bevy_border_subtle(),
            Color::srgba_u8(pal.border_subtle.r, pal.border_subtle.g, pal.border_subtle.b, 255)
        );
        assert_eq!(pal.bevy_accent_rule(), pal.bevy_wire_magenta());
        assert!(ui_theme_merge_contract_ok());
    }
}
