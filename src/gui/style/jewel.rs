//! 1950s–80s annunciator jewels — unlit shadow → lit glow with ~80ms filament fade.
//! Style card: `src/dev/plan_fire_tray_style_card_v1.md`.

use bevy::ecs::hierarchy::ChildSpawnerCommands;
use bevy::prelude::*;
use bevy::ui_widgets::Button;

use super::UiPalette;

/// Filament rise/fall time (seconds).
pub const JEWEL_FILAMENT_SEC: f32 = 0.08;

/// WX mechanical flasher rate (Hz).
pub const WX_FLASH_HZ: f32 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum JewelKind {
    #[default]
    Idle,
    /// Terminal green — ACT / Targeting / READY.
    Terminal,
    /// Primary purple — selection / FIRE outline.
    Wire,
    /// Sub-panel magenta.
    SubMagenta,
    /// Sub-panel phosphor.
    SubPhosphor,
    /// Amber WX.
    Warn,
    /// Hot / abort.
    Hot,
}

#[derive(Component, Clone, Debug)]
pub struct JewelLamp {
    pub kind: JewelKind,
    pub lit: bool,
    /// 0..1 filament progress toward `lit`.
    pub filament_t: f32,
    /// When true, blink at [`WX_FLASH_HZ`] while `lit`.
    pub flash: bool,
}

impl JewelLamp {
    #[must_use]
    pub fn new(kind: JewelKind, lit: bool) -> Self {
        Self {
            kind,
            lit,
            filament_t: if lit { 1.0 } else { 0.0 },
            flash: false,
        }
    }

    #[must_use]
    pub fn flashing(mut self) -> Self {
        self.flash = true;
        self
    }
}

#[derive(Component)]
pub struct JewelLabel;

/// Spawn a hard-corner jewel button with label. Caller attaches action components after.
pub fn spawn_jewel_button<B: Bundle>(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    text: &str,
    kind: JewelKind,
    lit: bool,
    extras: B,
) -> Entity {
    let lamp = JewelLamp::new(kind, lit);
    let (bg, border, fg) = jewel_colors(look, &lamp, 1.0);
    parent
        .spawn((
            Button,
            lamp,
            extras,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(Val::Px(super::UiSpacing::FRAME_RADIUS)),
                min_height: Val::Px(22.0),
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            let mut tf = TextFont::from_font_size(11.0);
            if let Some(f) = font {
                tf = tf.with_font(f.clone());
            }
            b.spawn((Text::new(text), tf, TextColor(fg), JewelLabel));
        })
        .id()
}

/// Status marker jewel (compact glyph + code).
pub fn spawn_status_jewel(
    parent: &mut ChildSpawnerCommands<'_>,
    look: &UiPalette,
    font: Option<&Handle<Font>>,
    glyph_code: &str,
    kind: JewelKind,
    lit: bool,
    flash: bool,
) {
    let mut lamp = JewelLamp::new(kind, lit);
    if flash {
        lamp = lamp.flashing();
    }
    let (bg, border, fg) = jewel_colors(look, &lamp, 1.0);
    parent
        .spawn((
            lamp,
            Node {
                padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::ZERO,
                ..default()
            },
            BackgroundColor(bg),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            let mut tf = TextFont::from_font_size(10.0);
            if let Some(f) = font {
                tf = tf.with_font(f.clone());
            }
            b.spawn((Text::new(glyph_code), tf, TextColor(fg), JewelLabel));
        });
}

fn lit_color(look: &UiPalette, kind: JewelKind) -> Color {
    match kind {
        JewelKind::Idle => look.bevy_button_idle(),
        JewelKind::Terminal => look.bevy_accent_terminal(),
        JewelKind::Wire => look.bevy_wire_magenta(),
        JewelKind::SubMagenta => look.bevy_sub_magenta(),
        JewelKind::SubPhosphor => look.bevy_sub_phosphor(),
        JewelKind::Warn => look.bevy_wx_hold(),
        JewelKind::Hot => look.bevy_accent_hot(),
    }
}

fn jewel_colors(look: &UiPalette, lamp: &JewelLamp, flash_gate: f32) -> (Color, Color, Color) {
    let target = if lamp.lit { 1.0 } else { 0.0 };
    let t = (lamp.filament_t * flash_gate).clamp(0.0, 1.0);
    let lit = lit_color(look, lamp.kind);
    let bg = look.bevy_filament_mix(lit, t);
    let border = if t > 0.45 {
        lit
    } else {
        look.bevy_button_border()
    };
    let fg = if t > 0.55 {
        look.bevy_fg_on_accent()
    } else {
        look.bevy_text_muted()
    };
    let _ = target;
    (bg, border, fg)
}

/// Advance filament + paint BackgroundColor / BorderColor / label TextColor.
pub fn tick_jewel_lamps(
    time: Res<Time>,
    look: Res<UiPalette>,
    mut lamps: Query<(
        Entity,
        &mut JewelLamp,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut labels: Query<&mut TextColor, With<JewelLabel>>,
) {
    let dt = time.delta_secs();
    let rate = 1.0 / JEWEL_FILAMENT_SEC;
    let flash_phase = (time.elapsed_secs() * WX_FLASH_HZ).fract();
    let flash_on = flash_phase < 0.65;

    for (_e, mut lamp, mut bg, mut border, children) in &mut lamps {
        let target = if lamp.lit { 1.0 } else { 0.0 };
        if (lamp.filament_t - target).abs() > 0.001 {
            if lamp.filament_t < target {
                lamp.filament_t = (lamp.filament_t + dt * rate).min(target);
            } else {
                lamp.filament_t = (lamp.filament_t - dt * rate).max(target);
            }
        } else {
            lamp.filament_t = target;
        }
        let gate = if lamp.flash && lamp.lit {
            if flash_on {
                1.0
            } else {
                0.25
            }
        } else {
            1.0
        };
        let (c_bg, c_border, c_fg) = jewel_colors(&look, &lamp, gate);
        *bg = BackgroundColor(c_bg);
        *border = BorderColor::all(c_border);
        for child in children.iter() {
            if let Ok(mut tc) = labels.get_mut(child) {
                *tc = TextColor(c_fg);
            }
        }
    }
}

pub struct JewelPlugin;

impl Plugin for JewelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, tick_jewel_lamps);
    }
}
