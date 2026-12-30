//! Token colors for Bevy UI (post egui drop).
//! Style card: `src/dev/plan_fire_tray_style_card_v1.md` (CRAFT RECOVERY — hybrid).

use bevy::prelude::*;

use crate::gui::ui_types::UiRgba;

/// Authoritative dark-theme palette — original primary chrome + magenta/phosphor sub-accents.
#[derive(Resource, Debug, Clone)]
pub struct UiPalette {
    pub bg_app: UiRgba,
    pub bg_elevated: UiRgba,
    pub bg_deep: UiRgba,
    pub bg_interactive: UiRgba,
    pub fg_primary: UiRgba,
    pub fg_muted: UiRgba,
    pub accent_terminal: UiRgba,
    pub accent_action: UiRgba,
    pub accent_hot: UiRgba,
    pub fg_on_accent: UiRgba,
    pub selection_bg: UiRgba,
    pub warn: UiRgba,
    pub danger: UiRgba,
    /// Primary purple wire `#D946EF`.
    pub wire_magenta: UiRgba,
    pub wire_red: UiRgba,
    pub accent_gold: UiRgba,
    pub fg_data: UiRgba,
    pub bg_vellum: UiRgba,
    pub bg_paper: UiRgba,
    /// Grab / column headers (deep chassis, not gray slate).
    pub bg_header: UiRgba,
    /// Sub-panel magenta `#E11D74`.
    pub sub_magenta: UiRgba,
    /// Sub-panel phosphor `#10B981`.
    pub sub_phosphor: UiRgba,
    /// Recessed chassis rim (panels / idle buttons) — not magenta wire.
    pub border_subtle: UiRgba,
}

impl Default for UiPalette {
    fn default() -> Self {
        Self {
            // Original deep chassis — no gray slate / no brown
            bg_app: UiRgba::BLACK,
            bg_deep: UiRgba::BLACK,
            bg_elevated: UiRgba::from_rgb(0x06, 0x08, 0x08),
            bg_paper: UiRgba::from_rgb(0x0a, 0x0c, 0x0a),
            bg_interactive: UiRgba::from_rgb(0x10, 0x1e, 0x20),
            bg_vellum: UiRgba::from_rgb(0x08, 0x10, 0x10),
            bg_header: UiRgba::from_rgb(0x0a, 0x10, 0x10),
            // Cyan ink (primary readouts)
            fg_primary: UiRgba::from_rgb(0x5e, 0xe0, 0xdc),
            fg_muted: UiRgba::from_rgb(0x72, 0xa4, 0xa4),
            // Terminal green (ACT / Targeting / READY)
            accent_terminal: UiRgba::from_rgb(0x5d, 0xca, 0x31),
            fg_data: UiRgba::from_rgb(0x5d, 0xca, 0x31),
            // Primary purple wire
            wire_magenta: UiRgba::from_rgb(0xd9, 0x46, 0xef),
            // Hot / action
            accent_hot: UiRgba::from_rgb(0xdc, 0x38, 0xb8),
            accent_action: UiRgba::from_rgb(0xf0, 0xa8, 0x28),
            danger: UiRgba::from_rgb(0xff, 0x44, 0x44),
            wire_red: UiRgba::from_rgb(0xff, 0x3d, 0x3d),
            warn: UiRgba::from_rgb(0xe9, 0xc4, 0x6a),
            accent_gold: UiRgba::from_rgb(0xe8, 0xc0, 0x3a),
            fg_on_accent: UiRgba::from_rgb(0x06, 0x08, 0x08),
            selection_bg: UiRgba::from_rgba_unmultiplied(0xd9, 0x46, 0xef, 0x40),
            // Sub-panel accents (combine new)
            sub_magenta: UiRgba::from_rgb(0xe1, 0x1d, 0x74),
            sub_phosphor: UiRgba::from_rgb(0x10, 0xb9, 0x81),
            // ≈ srgba(0.06, 0.12, 0.12) — deep teal-black rim
            border_subtle: UiRgba::from_rgb(0x0f, 0x1f, 0x1f),
        }
    }
}

impl UiPalette {
    #[must_use]
    pub fn bevy_bg_elevated(&self) -> Color {
        self.ui_to_bevy(self.bg_elevated)
    }

    #[must_use]
    pub fn bevy_bg_deep(&self) -> Color {
        self.ui_to_bevy(self.bg_deep)
    }

    #[must_use]
    pub fn bevy_accent_terminal(&self) -> Color {
        self.ui_to_bevy(self.accent_terminal)
    }

    #[must_use]
    pub fn bevy_fg_on_accent(&self) -> Color {
        self.ui_to_bevy(self.fg_on_accent)
    }

    #[must_use]
    pub fn bevy_accent_action(&self) -> Color {
        self.ui_to_bevy(self.accent_action)
    }

    #[must_use]
    pub fn bevy_wire_magenta(&self) -> Color {
        self.ui_to_bevy(self.wire_magenta)
    }

    /// Sub-panel magenta wire (inner Fire cues).
    #[must_use]
    pub fn bevy_sub_magenta(&self) -> Color {
        self.ui_to_bevy(self.sub_magenta)
    }

    /// Sub-panel phosphor green.
    #[must_use]
    pub fn bevy_sub_phosphor(&self) -> Color {
        self.ui_to_bevy(self.sub_phosphor)
    }

    #[must_use]
    pub fn bevy_accent_hot(&self) -> Color {
        self.ui_to_bevy(self.accent_hot)
    }

    #[must_use]
    pub fn bevy_border_subtle(&self) -> Color {
        self.ui_to_bevy(self.border_subtle)
    }

    /// Magenta accent stroke only — active tab underline, focused window title rule, alerts.
    /// Not for every panel edge (those use [`Self::bevy_border_subtle`]).
    #[must_use]
    pub fn bevy_accent_rule(&self) -> Color {
        self.bevy_wire_magenta()
    }

    /// Button fill — idle (interactive chassis).
    #[must_use]
    pub fn bevy_button_state_idle_bg(&self) -> Color {
        self.bevy_button_idle()
    }

    /// Outline of an idle button: brighter than a panel edge, so buttons stand out from panels.
    #[must_use]
    pub fn bevy_button_border(&self) -> Color {
        Color::srgb_u8(0x34, 0x60, 0x62)
    }

    /// Button fill — disabled.
    #[must_use]
    pub fn bevy_button_state_disabled_bg(&self) -> Color {
        self.bevy_bg_elevated()
    }

    /// Button label — disabled.
    #[must_use]
    pub fn bevy_button_state_disabled_fg(&self) -> Color {
        let m = self.fg_muted;
        Color::srgba_u8(
            ((m.r as u16 * 65) / 100) as u8,
            ((m.g as u16 * 65) / 100) as u8,
            ((m.b as u16 * 65) / 100) as u8,
            255,
        )
    }

    /// Selection wash behind selected tabs / chrome.
    #[must_use]
    pub fn bevy_selection_wash(&self) -> Color {
        let c = self.selection_bg;
        Color::srgba_u8(c.r, c.g, c.b, c.a)
    }

    #[must_use]
    pub fn bevy_hud_panel_fill(&self) -> Color {
        let c = self.bg_elevated;
        Color::srgba(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            0.96,
        )
    }

    #[must_use]
    pub fn bevy_header_bar(&self) -> Color {
        self.ui_to_bevy(self.bg_header)
    }

    #[must_use]
    pub fn bevy_wx_hold(&self) -> Color {
        self.ui_to_bevy(self.warn)
    }

    #[must_use]
    pub fn bevy_friendly_queued(&self) -> Color {
        self.ui_to_bevy(self.accent_action)
    }

    #[must_use]
    pub fn bevy_backdrop(&self) -> Color {
        self.ui_to_bevy(self.bg_app)
    }

    #[must_use]
    pub fn bevy_primary_text(&self) -> Color {
        self.ui_to_bevy(self.fg_primary)
    }

    #[must_use]
    pub fn bevy_button_idle(&self) -> Color {
        self.ui_to_bevy(self.bg_interactive)
    }

    /// Jewel unlit — smoked recessed glass.
    #[must_use]
    pub fn bevy_jewel_unlit(&self) -> Color {
        Color::srgba(0.04, 0.06, 0.06, 1.0)
    }

    /// Jewel unlit rim (shadowed-off).
    #[must_use]
    pub fn bevy_jewel_unlit_rim(&self) -> Color {
        Color::srgba(0.08, 0.14, 0.14, 1.0)
    }

    /// Filament blend: `t=0` unlit → `t=1` full lit color.
    #[must_use]
    pub fn bevy_filament_mix(&self, lit: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let a = self.bevy_jewel_unlit().to_srgba();
        let b = lit.to_srgba();
        Color::srgba(
            a.red + (b.red - a.red) * t,
            a.green + (b.green - a.green) * t,
            a.blue + (b.blue - a.blue) * t,
            a.alpha + (b.alpha - a.alpha) * t,
        )
    }

    #[must_use]
    pub fn bevy_text_muted(&self) -> Color {
        self.ui_to_bevy(self.fg_muted)
    }

    #[must_use]
    pub fn bevy_secondary_text(&self) -> Color {
        let p = self.fg_primary;
        let m = self.fg_muted;
        Color::srgba_u8(
            ((p.r as u16 + m.r as u16) / 2) as u8,
            ((p.g as u16 + m.g as u16) / 2) as u8,
            ((p.b as u16 + m.b as u16) / 2) as u8,
            255,
        )
    }

    pub fn bevy_paper_fill(&self) -> Color {
        let c = self.bg_paper;
        Color::srgba(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            0.94,
        )
    }

    #[must_use]
    pub fn bevy_sim_map_field_clear(&self) -> Color {
        self.bevy_sim_map_field_clear_for_daylight(1.0)
    }

    #[must_use]
    pub fn bevy_sim_map_field_clear_day(&self) -> Color {
        Color::srgb(0.48, 0.54, 0.64)
    }

    #[must_use]
    pub fn bevy_sim_map_field_clear_night(&self) -> Color {
        Color::srgb(0.06, 0.09, 0.14)
    }

    #[must_use]
    pub fn bevy_sim_map_field_clear_for_daylight(&self, daylight: f32) -> Color {
        let d = daylight.clamp(0.0, 1.0);
        let day = self.bevy_sim_map_field_clear_day().to_srgba();
        let night = self.bevy_sim_map_field_clear_night().to_srgba();
        Color::srgb(
            day.red * d + night.red * (1.0 - d),
            day.green * d + night.green * (1.0 - d),
            day.blue * d + night.blue * (1.0 - d),
        )
    }

    #[must_use]
    pub fn bevy_fg_data(&self) -> Color {
        self.ui_to_bevy(self.fg_data)
    }

    #[must_use]
    pub fn bevy_bg_vellum(&self) -> Color {
        let c = self.bg_vellum;
        Color::srgba(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            0.96,
        )
    }

    #[must_use]
    pub fn bevy_accent_gold(&self) -> Color {
        self.ui_to_bevy(self.accent_gold)
    }

    fn ui_to_bevy(&self, c: UiRgba) -> Color {
        Color::srgba_u8(c.r, c.g, c.b, 255)
    }
}
